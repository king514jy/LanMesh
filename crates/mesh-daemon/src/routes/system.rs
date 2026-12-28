use crate::state::DaemonState;
use axum::{extract::State, response::Json};
use mesh_core::MeshDatabase;
use mesh_protocol::rest::{ApiResponse, SystemConfigResponse, SystemConfigUpdateReq};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tracing::{info, warn};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowStateDto {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub is_maximized: bool,
    #[serde(default)]
    pub mini_x: Option<f64>,
    #[serde(default)]
    pub mini_y: Option<f64>,
    #[serde(default)]
    pub close_action: Option<String>,
}

pub async fn get_window_state(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<Option<WindowStateDto>>> {
    let conn = state.read_conn.lock().unwrap();
    let val = MeshDatabase::get_setting(&conn, "window_state").ok().flatten();
    let dto = val.and_then(|v| serde_json::from_str::<WindowStateDto>(&v).ok());
    Json(ApiResponse::ok(dto))
}

pub async fn set_window_state(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<WindowStateDto>,
) -> Json<ApiResponse<bool>> {
    let json_str = match serde_json::to_string(&payload) {
        Ok(s) => s,
        Err(_) => return Json(ApiResponse::err(400, "Invalid JSON payload")),
    };

    let conn = state.conn.lock().unwrap();
    if let Err(e) = MeshDatabase::set_setting(&conn, "window_state", &json_str) {
        warn!("Failed to save window state to SQLite: {}", e);
        return Json(ApiResponse::err(500, format!("Failed to save: {}", e)));
    }

    Json(ApiResponse::ok(true))
}

pub async fn shutdown_daemon(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<bool>> {
    info!("Received client shutdown request, initiating graceful shutdown...");
    let _ = state.shutdown_tx.send(());
    if !crate::is_embedded_mode() {
        tokio::spawn(async {
            tokio::time::sleep(Duration::from_millis(400)).await;
            std::process::exit(0);
        });
    }
    Json(ApiResponse::ok(true))
}

#[derive(Debug, Deserialize)]
pub struct OpenExplorerRequest {
    pub path: String,
}

/// 跨平台在系统文件资源管理器中打开指定物理路径（若目录不存在则自动创建，杜绝 Windows 降级打开文档目录的异常）
pub async fn open_explorer_handler(
    Json(payload): Json<OpenExplorerRequest>,
) -> Json<ApiResponse<bool>> {
    let p = std::path::PathBuf::from(&payload.path);
    if !p.exists() {
        let _ = std::fs::create_dir_all(&p);
    }

    mesh_core::activate_or_open_folder(&p);
    Json(ApiResponse::ok(true))
}

pub async fn get_system_config(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<SystemConfigResponse>> {
    let (node_info, current_port) = {
        let cfg = state.config.lock().unwrap();
        (cfg.to_node_info(), cfg.port)
    };

    let (saved_port, autostart, screenshot_hotkey, inbox_dir, receive_mode, tray_click_action, mini_window_hotkey, drag_sensing_enabled, enable_compute) = {
        let conn = state.read_conn.lock().unwrap();
        let sp = MeshDatabase::get_setting(&conn, "server_port")
            .ok()
            .flatten()
            .and_then(|p| p.parse::<u16>().ok());
        let auto = get_autostart_status(&conn);
        let hotkey = MeshDatabase::get_setting(&conn, "screenshot_hotkey")
            .ok()
            .flatten()
            .unwrap_or_else(|| "Ctrl+Alt+A".to_string());
        let inbox = MeshDatabase::get_inbox_directory(&conn).to_string_lossy().to_string();
        let mode = MeshDatabase::get_setting(&conn, "receive_mode")
            .ok()
            .flatten()
            .unwrap_or_else(|| "auto".to_string());
        let tray_click_action = MeshDatabase::get_setting(&conn, "tray_click_action")
            .ok()
            .flatten()
            .unwrap_or_else(|| "main".to_string());
        let mini_window_hotkey = MeshDatabase::get_setting(&conn, "mini_window_hotkey")
            .ok()
            .flatten()
            .unwrap_or_else(|| "Ctrl+`".to_string());
        let drag_sensing_enabled = MeshDatabase::get_setting(&conn, "drag_sensing_enabled")
            .ok()
            .flatten()
            .map(|v| v == "true" || v == "1")
            .unwrap_or(true);
        let compute = MeshDatabase::get_setting(&conn, "enable_compute")
            .ok()
            .flatten()
            .map(|v| v == "true" || v == "1")
            .unwrap_or_else(|| {
                state.config.lock().unwrap().enable_compute
            });
        (sp, auto, hotkey, inbox, mode, tray_click_action, mini_window_hotkey, drag_sensing_enabled, compute)
    };

    let default_inbox_dir = Some(MeshDatabase::resolve_default_inbox_directory().to_string_lossy().to_string());
    let download_dir = Some(MeshDatabase::resolve_default_download_directory().to_string_lossy().to_string());

    let thumbnail_dir = state.thumbnails.get_thumb_dir().to_string_lossy().to_string();

    // 统一复用全局硬件探测单例与缓存，绝不二次重复探测 (Single Source of Truth)
    let hw_info = crate::routes::ai::detect_hardware(false);
    let hardware_gpu = {
        if hw_info.is_dedicated_gpu || (!hw_info.gpu_name.is_empty() && !hw_info.gpu_name.contains("CPU") && !hw_info.gpu_name.contains("通用")) {
            if hw_info.vram_mb >= 1024 {
                let gb = (hw_info.vram_mb as f64 / 1024.0).round() as u64;
                Some(format!("{} ({} GB 显存)", hw_info.gpu_name, gb))
            } else if hw_info.vram_mb > 0 {
                Some(format!("{} ({} MB 显存)", hw_info.gpu_name, hw_info.vram_mb))
            } else {
                Some(hw_info.gpu_name.clone())
            }
        } else {
            None
        }
    };

    // 检查是否配置了外部云端 AI 接口 (已启用且配置了 API Key 或外部 Endpoint)
    let has_external_ai = {
        let conn = state.read_conn.lock().unwrap();
        if let Ok(providers) = MeshDatabase::list_ai_providers(&conn) {
            providers.iter().any(|p| {
                p.enabled
                    && (!p.api_key.as_deref().unwrap_or("").trim().is_empty()
                        || p.driver_type == "custom"
                        || !p.base_url.as_deref().unwrap_or("").trim().is_empty())
            })
        } else {
            false
        }
    };

    // 检查是否具备本地强大算力 (有独立显卡且显存 >= 3GB，或包含 Apple 芯片)
    let has_local_ai = (hw_info.is_dedicated_gpu && hw_info.vram_mb >= 3000)
        || hw_info.gpu_name.to_lowercase().contains("apple");

    // 智能推导帮忙加速能力 (Compute Assist Status)
    let (can_compute_assist, compute_assist_mode, compute_assist_reason) = if has_local_ai {
        (
            true,
            "local".to_string(),
            "设备性能充足，可使用本机硬件协同加速".to_string(),
        )
    } else if has_external_ai {
        (
            true,
            "cloud".to_string(),
            "本机硬件性能较低，但已配置云端 AI 服务。开启后将使用云端服务协助，可能会消耗您的云端 API 额度。".to_string(),
        )
    } else {
        (
            false,
            "none".to_string(),
            "当前设备性能较低且未配置云端 AI 接口，暂时无法为其他设备加速。可在“AI 模型”中配置云端 API。".to_string(),
        )
    };

    let effective_enable_compute = if can_compute_assist {
        enable_compute
    } else {
        false
    };

    let hardware_summary = {
        let mem_gb = (hw_info.total_ram_mb as f64 / 1024.0).round() as u64;
        let gpu_str = hardware_gpu.clone().unwrap_or_else(|| "多核处理器 / 集成显卡".to_string());
        Some(format!("显卡配置：{}\n系统运行内存：{} GB", gpu_str, mem_gb))
    };

    let res = SystemConfigResponse {
        current_port,
        saved_port,
        node_name: node_info.name,
        node_id: node_info.node_id,
        mac_address: node_info.mac_address,
        ip: node_info.ip,
        thumbnail_dir,
        inbox_dir,
        default_inbox_dir,
        download_dir,
        autostart,
        screenshot_hotkey,
        receive_mode,
        tray_click_action,
        mini_window_hotkey,
        drag_sensing_enabled,
        enable_compute: effective_enable_compute,
        hardware_gpu,
        can_compute_assist,
        compute_assist_mode,
        compute_assist_reason,
        has_external_ai,
        hardware_summary,
    };

    Json(ApiResponse::ok(res))
}

pub async fn trigger_screenshot_api(
    State(_state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<bool>> {
    tokio::task::spawn_blocking(|| {
        if let Err(e) = mesh_screenshot::trigger_screenshot() {
            tracing::error!("API screenshot trigger failed: {}", e);
        }
    });
    Json(ApiResponse::ok(true))
}

pub async fn update_system_config(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<SystemConfigUpdateReq>,
) -> Json<ApiResponse<serde_json::Value>> {
    let mut updated_port = None;
    let mut updated_name = None;
    let mut updated_autostart = None;
    let mut updated_screenshot_hotkey = None;

    {
        let conn = state.conn.lock().unwrap();
        if let Some(port) = payload.port {
            if let Err(e) = MeshDatabase::set_setting(&conn, "server_port", &port.to_string()) {
                warn!("Failed to persist server_port to SQLite: {}", e);
                return Json(ApiResponse::err(500, format!("保存端口失败: {}", e)));
            }
            updated_port = Some(port);
            info!("Persisted new server_port {} to SQLite database", port);
        }

        if let Some(ref name) = payload.node_name {
            if let Err(e) = MeshDatabase::set_setting(&conn, "node_name", name) {
                warn!("Failed to persist node_name to SQLite: {}", e);
                return Json(ApiResponse::err(500, format!("保存节点名称失败: {}", e)));
            }
            let _ = MeshDatabase::set_setting(&conn, "node_name_auto", "0");
            updated_name = Some(name.clone());
            info!("Persisted new node_name {} to SQLite database", name);
        }

        if let Some(autostart_val) = payload.autostart {
            if let Err(e) = set_autostart_status(&conn, autostart_val) {
                warn!("Failed to update autostart status: {}", e);
                return Json(ApiResponse::err(500, format!("设置开机自启动失败: {}", e)));
            }
            updated_autostart = Some(autostart_val);
            info!("Updated autostart status to {}", autostart_val);
        }

        if let Some(ref hotkey) = payload.screenshot_hotkey {
            let norm = mesh_screenshot::normalize_hotkey(hotkey);
            if let Err(e) = MeshDatabase::set_setting(&conn, "screenshot_hotkey", &norm) {
                warn!("Failed to persist screenshot_hotkey to SQLite: {}", e);
                return Json(ApiResponse::err(500, format!("保存截图快捷键失败: {}", e)));
            }
            updated_screenshot_hotkey = Some(norm);
            info!("Persisted screenshot_hotkey to SQLite database");
        }

        if let Some(ref action) = payload.tray_click_action {
            if let Err(e) = MeshDatabase::set_setting(&conn, "tray_click_action", action) {
                warn!("Failed to persist tray_click_action to SQLite: {}", e);
            } else {
                info!("Persisted tray_click_action {} to SQLite database", action);
            }
        }

        if let Some(ref hotkey) = payload.mini_window_hotkey {
            let trimmed = hotkey.trim();
            if let Err(e) = MeshDatabase::set_setting(&conn, "mini_window_hotkey", trimmed) {
                warn!("Failed to persist mini_window_hotkey to SQLite: {}", e);
                return Json(ApiResponse::err(500, format!("保存小窗快捷键失败: {}", e)));
            }
            info!("Persisted mini_window_hotkey '{}' to SQLite database", trimmed);
        }

        if let Some(ref inbox) = payload.inbox_dir {
            let trimmed = inbox.trim();
            if !trimmed.is_empty() {
                if let Err(e) = MeshDatabase::set_setting(&conn, "inbox_dir", trimmed) {
                    warn!("Failed to persist inbox_dir to SQLite: {}", e);
                    return Json(ApiResponse::err(500, format!("保存收件箱目录失败: {}", e)));
                }
                let p = std::path::Path::new(trimmed);
                let _ = std::fs::create_dir_all(p);
                info!("Persisted inbox_dir {:?} to SQLite database", trimmed);
            }
        }

        if let Some(compute_val) = payload.enable_compute {
            let val_str = if compute_val { "true" } else { "false" };
            if let Err(e) = MeshDatabase::set_setting(&conn, "enable_compute", val_str) {
                warn!("Failed to persist enable_compute to SQLite: {}", e);
            } else {
                info!("[COMPUTE_MESH] 用户更新算力代工设置: enable_compute={}", compute_val);
            }
        }

        if let Some(sensing_val) = payload.drag_sensing_enabled {
            let val_str = if sensing_val { "true" } else { "false" };
            if let Err(e) = MeshDatabase::set_setting(&conn, "drag_sensing_enabled", val_str) {
                warn!("Failed to persist drag_sensing_enabled to SQLite: {}", e);
            } else {
                info!("Persisted drag_sensing_enabled {} to SQLite database", sensing_val);
            }
        }
    }

    if let Some(compute_val) = payload.enable_compute {
        state.config.lock().unwrap().enable_compute = compute_val;
    }

    if let Some(ref hotkey) = updated_screenshot_hotkey {
        if let Some(ref listener) = *state.screenshot_listener.lock().unwrap() {
            let _ = listener.update_hotkey(hotkey);
        }
        info!("Updated live screenshot hotkey to: {}", hotkey);
    }

    if let Some(ref new_thumb_dir) = payload.thumbnail_dir {
        let p = std::path::Path::new(new_thumb_dir);
        match state.thumbnails.set_and_migrate_thumbnail_dir(p, &state.conn) {
            Ok(count) => {
                info!("Updated and migrated thumbnail storage directory to {:?} (copied {} items)", p, count);
            }
            Err(e) => {
                warn!("Failed to migrate thumbnail directory to {:?}: {}", p, e);
                return Json(ApiResponse::err(500, format!("迁移缩略图目录失败: {}", e)));
            }
        }
    }

    if let Some(ref name) = updated_name {
        let mut cfg = state.config.lock().unwrap();
        cfg.node_name = name.clone();
    }

    if payload.restart {
        info!("Restart requested. Scheduling daemon process restart in 1 second...");
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1000)).await;
            if let Err(e) = do_restart() {
                warn!("Failed to auto-restart daemon: {}", e);
            }
        });
    }

    Json(ApiResponse::ok(serde_json::json!({
        "saved_port": updated_port,
        "saved_name": updated_name,
        "autostart": updated_autostart,
        "screenshot_hotkey": updated_screenshot_hotkey,
        "tray_click_action": payload.tray_click_action,
        "mini_window_hotkey": payload.mini_window_hotkey,
        "will_restart": payload.restart,
        "message": if payload.restart {
            "配置已保存至 SQLite，服务将在 1 秒后自动重启生效。"
        } else {
            "配置已成功保存至 SQLite。"
        }
    })))
}

/// 探测定位 LanMesh.exe 主运行程序路径
pub fn find_lanmesh_exe() -> Option<std::path::PathBuf> {
    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(dir) = cur_exe.parent() {
            // 1. 同级目录 (打包发行版: dist/windows/ 或 Program Files/LanMesh/)
            let candidate1 = dir.join("LanMesh.exe");
            if candidate1.exists() {
                return Some(candidate1);
            }
            // 2. target/release 或 target/debug 开发路径
            let candidate2 = dir.join("../../../apps/flutter-client/build/windows/x64/runner/Release/LanMesh.exe");
            if candidate2.exists() {
                return candidate2.canonicalize().ok();
            }
        }
    }
    // 3. 常见安装路径 fallback
    let default_pf = std::path::PathBuf::from(r"C:\Program Files\LanMesh\LanMesh.exe");
    if default_pf.exists() {
        return Some(default_pf);
    }
    None
}

/// 获取开机自启动状态（优先 SQLite，其次检查 Windows 注册表）
pub fn get_autostart_status(conn: &rusqlite::Connection) -> bool {
    if let Ok(Some(val)) = MeshDatabase::get_setting(conn, "autostart") {
        return val == "true" || val == "1";
    }

    #[cfg(windows)]
    {
        use std::process::Command;
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let output = Command::new("reg")
            .args(["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "LanMesh"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        if let Ok(out) = output {
            if out.status.success() {
                return true;
            }
        }
    }

    // 默认开启
    true
}

/// 设置开机自启动状态（持久化到 SQLite 并同步更新 Windows 注册表）
pub fn set_autostart_status(conn: &rusqlite::Connection, enabled: bool) -> anyhow::Result<()> {
    MeshDatabase::set_setting(conn, "autostart", if enabled { "true" } else { "false" })?;

    #[cfg(windows)]
    {
        use std::process::Command;
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;

        if enabled {
            if let Some(exe_path) = find_lanmesh_exe() {
                let path_str = exe_path.to_string_lossy().to_string();
                let formatted = format!("\"{}\"", path_str);
                let _ = Command::new("reg")
                    .args([
                        "add",
                        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                        "/v",
                        "LanMesh",
                        "/t",
                        "REG_SZ",
                        "/d",
                        &formatted,
                        "/f",
                    ])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output();
                info!("Registered Windows HKCU Run autostart: {}", formatted);
            } else {
                warn!("Could not locate LanMesh.exe for autostart registration");
            }
        } else {
            let _ = Command::new("reg")
                .args([
                    "delete",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                    "/v",
                    "LanMesh",
                    "/f",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            info!("Removed Windows HKCU Run autostart entry");
        }
    }

    Ok(())
}

/// Daemon 首次运行初始化默认开机自启
pub fn init_default_autostart(conn: &rusqlite::Connection) {
    let setting = MeshDatabase::get_setting(conn, "autostart").ok().flatten();
    if setting.is_none() {
        info!("Initial run detected, setting autostart to true by default...");
        let _ = set_autostart_status(conn, true);
    }
}

fn do_restart() -> anyhow::Result<()> {
    let current_exe = std::env::current_exe()?;
    let args: Vec<String> = std::env::args().skip(1).collect();

    // 过滤掉旧的 --port 参数，使重启后自动优先读取 SQLite 中的 saved_port
    let mut new_args = Vec::new();
    let mut skip_next = false;
    for arg in args {
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg == "--port" || arg == "-p" {
            skip_next = true;
            continue;
        }
        if arg.starts_with("--port=") {
            continue;
        }
        new_args.push(arg);
    }

    info!("Spawning restart process: {:?} with args {:?}", current_exe, new_args);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x00000200;
        let mut cmd = std::process::Command::new(current_exe);
        cmd.args(&new_args);
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
        cmd.spawn()?;
    }

    #[cfg(not(windows))]
    {
        std::process::Command::new(current_exe)
            .args(&new_args)
            .spawn()?;
    }

    std::process::exit(0);
}

#[derive(Debug, Deserialize)]
pub struct LogsQuery {
    pub limit: Option<usize>,
    pub filter: Option<String>,
}

/// GET /api/v1/system/logs - 查询本地持久化运行与局域网交互日志
pub async fn get_system_logs(
    State(state): State<Arc<DaemonState>>,
    axum::extract::Query(query): axum::extract::Query<LogsQuery>,
) -> Json<ApiResponse<Vec<String>>> {
    let limit = query.limit.unwrap_or(200).min(2000);
    let filter = query.filter.map(|f| f.to_lowercase());

    let data_dir = {
        let cfg = state.config.lock().unwrap();
        cfg.data_dir.clone()
    };
    let log_path = data_dir.join("logs").join("daemon.log");
    if !log_path.exists() {
        return Json(ApiResponse::ok(Vec::new()));
    }

    match std::fs::read_to_string(&log_path) {
        Ok(content) => {
            let mut lines: Vec<String> = content
                .lines()
                .filter(|line| {
                    if let Some(ref f) = filter {
                        line.to_lowercase().contains(f)
                    } else {
                        true
                    }
                })
                .map(|s| s.to_string())
                .collect();

            if lines.len() > limit {
                lines = lines.split_off(lines.len() - limit);
            }
            Json(ApiResponse::ok(lines))
        }
        Err(e) => Json(ApiResponse::err(500, format!("Failed to read logs: {}", e))),
    }
}

/// 获取 Windows 防火墙当前放行状态（是否允许局域网专用网络入站）
pub async fn get_firewall_status_handler() -> Json<ApiResponse<mesh_core::FirewallStatus>> {
    let status = mesh_core::FirewallManager::check_status();
    Json(ApiResponse::ok(status))
}

/// 唤起 Windows UAC 管理员提权一键写入 profile=any 防火墙入站规则
pub async fn authorize_firewall_handler() -> Json<ApiResponse<mesh_core::FirewallStatus>> {
    let _ = mesh_core::FirewallManager::request_authorization();
    let status = mesh_core::FirewallManager::check_status();
    Json(ApiResponse::ok(status))
}

// =========================================================================
// 数据目录存储统计、容量安全预检与热点安全迁移
// =========================================================================

fn format_human_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.2} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

fn copy_dir_all(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<u64> {
    std::fs::create_dir_all(dst)?;
    let mut total_bytes = 0u64;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if ty.is_dir() {
            total_bytes += copy_dir_all(&from, &to)?;
        } else {
            total_bytes += std::fs::copy(&from, &to)?;
        }
    }
    Ok(total_bytes)
}

/// GET /api/v1/system/storage/stats - 查询当前数据存储目录及空间占用细分
pub async fn get_storage_stats_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<mesh_core::StorageStatsDto>> {
    let data_dir = {
        let cfg = state.config.lock().unwrap();
        cfg.data_dir.clone()
    };
    let stats = mesh_core::calculate_storage_stats(&data_dir);
    Json(ApiResponse::ok(stats))
}

#[derive(Debug, Deserialize)]
pub struct StoragePreflightReq {
    pub target_dir: String,
}

#[derive(Debug, Serialize)]
pub struct StoragePreflightResp {
    pub target_dir: String,
    pub is_same_as_current: bool,
    pub is_writable: bool,
    pub current_used_bytes: u64,
    pub required_bytes: u64,
    pub target_disk_free_bytes: u64,
    pub target_disk_total_bytes: u64,
    pub can_migrate: bool,
    pub reason: Option<String>,
}

/// POST /api/v1/system/storage/preflight - 迁移前预检目标磁盘可用容量与写入权限
pub async fn storage_preflight_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<StoragePreflightReq>,
) -> Json<ApiResponse<StoragePreflightResp>> {
    let target_raw = payload.target_dir.trim();
    if target_raw.is_empty() {
        return Json(ApiResponse::err(400, "目标路径不能为空"));
    }

    let raw_path = std::path::PathBuf::from(target_raw);
    let target_path = mesh_core::normalize_storage_data_dir(&raw_path);

    let current_data_dir = {
        let cfg = state.config.lock().unwrap();
        cfg.data_dir.clone()
    };

    let target_canonical = target_path
        .canonicalize()
        .unwrap_or_else(|_| target_path.clone());
    let current_canonical = current_data_dir
        .canonicalize()
        .unwrap_or_else(|_| current_data_dir.clone());

    let is_same = target_canonical == current_canonical;

    // 计算当前数据目录已用空间
    let stats = mesh_core::calculate_storage_stats(&current_data_dir);
    // 预留 20% 安全余量
    let required_bytes = ((stats.total_used_bytes as f64) * 1.2).ceil() as u64;

    // 测试目标目录写入权限
    let mut is_writable = false;
    let mut reason = None;

    if is_same {
        reason = Some("所选目录与当前数据目录相同，无需迁移。".to_string());
    } else if target_canonical.starts_with(&current_canonical) && !mesh_core::is_disk_root(&current_data_dir) {
        reason = Some("目标目录不能为当前数据目录的子目录。".to_string());
    } else if current_canonical.starts_with(&target_canonical) && !mesh_core::is_disk_root(&target_path) {
        reason = Some("目标目录不能为当前数据目录的父级目录。".to_string());
    }

    if reason.is_none() {
        // 尝试创建目录并测试写入权限
        if let Err(e) = std::fs::create_dir_all(&target_path) {
            reason = Some(format!("无法创建目标目录: {}", e));
        } else {
            let test_file = target_path.join(format!(".lanmesh_write_test_{}", uuid::Uuid::new_v4()));
            match std::fs::write(&test_file, b"test") {
                Ok(_) => {
                    let _ = std::fs::remove_file(&test_file);
                    is_writable = true;
                }
                Err(e) => {
                    reason = Some(format!("目标目录不可写或无写入权限: {}", e));
                }
            }
        }
    }

    let (target_disk_free, target_disk_total) = mesh_core::get_disk_space(&target_path);

    let mut can_migrate = false;
    if is_writable && !is_same && reason.is_none() {
        if target_disk_free < required_bytes {
            reason = Some(format!(
                "目标磁盘剩余空间不足！至少需要 {}（含 20% 安全余量），当前剩余 {}",
                format_human_size(required_bytes),
                format_human_size(target_disk_free)
            ));
        } else {
            can_migrate = true;
        }
    }

    Json(ApiResponse::ok(StoragePreflightResp {
        target_dir: target_path.to_string_lossy().to_string(),
        is_same_as_current: is_same,
        is_writable,
        current_used_bytes: stats.total_used_bytes,
        required_bytes,
        target_disk_free_bytes: target_disk_free,
        target_disk_total_bytes: target_disk_total,
        can_migrate,
        reason,
    }))
}

#[derive(Debug, Deserialize)]
pub struct StorageMigrateReq {
    pub target_dir: String,
    #[serde(default = "default_migrate_cleanup")]
    pub cleanup_source: bool,
}
fn default_migrate_cleanup() -> bool {
    true
}

#[derive(Debug, Serialize)]
pub struct StorageMigrateResp {
    pub success: bool,
    pub new_data_dir: String,
    pub moved_bytes: u64,
    pub message: String,
}

/// POST /api/v1/system/storage/migrate - 安全迁移数据目录并无缝切换
pub async fn storage_migrate_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<StorageMigrateReq>,
) -> Json<ApiResponse<StorageMigrateResp>> {
    let target_raw = payload.target_dir.trim();
    if target_raw.is_empty() {
        return Json(ApiResponse::err(400, "目标路径不能为空"));
    }

    let raw_path = std::path::PathBuf::from(target_raw);
    let target_path = mesh_core::normalize_storage_data_dir(&raw_path);
    let current_data_dir = {
        let cfg = state.config.lock().unwrap();
        cfg.data_dir.clone()
    };

    let target_canonical = target_path
        .canonicalize()
        .unwrap_or_else(|_| target_path.clone());
    let current_canonical = current_data_dir
        .canonicalize()
        .unwrap_or_else(|_| current_data_dir.clone());

    if target_canonical == current_canonical {
        return Json(ApiResponse::err(400, "所选目录与当前数据目录相同，无需迁移"));
    }

    info!(
        "Initiating safe data migration from {:?} to {:?}",
        current_data_dir, target_path
    );

    // 1. 确保目标目录已创建
    if let Err(e) = std::fs::create_dir_all(&target_path) {
        return Json(ApiResponse::err(
            500,
            format!("无法创建目标目录 {:?}: {}", target_path, e),
        ));
    }

    // 2. 刷新核心库与内容库 WAL 缓存到主库文件中 (TRUNCATE checkpoint)
    {
        let core = state.core_conn.lock().unwrap();
        let _ = core.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }
    {
        let content = state.content_conn.lock().unwrap();
        let _ = content.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }
    {
        let quick = state.quick_conn.lock().unwrap();
        let _ = quick.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }

    // 3. 上锁防止并发写入，执行物理文件复制
    let mut moved_bytes = 0u64;
    {
        let _core_guard = state.core_conn.lock().unwrap();
        let _content_guard = state.content_conn.lock().unwrap();
        let _quick_guard = state.quick_conn.lock().unwrap();

        // 复制数据库文件及 WAL/SHM (若存在)
        for db_name in &[
            mesh_core::MeshDatabase::CORE_DB_NAME,
            mesh_core::MeshDatabase::CONTENT_DB_NAME,
            mesh_core::QUICK_INDEX_DB_NAME,
        ] {
            let src_file = current_data_dir.join(db_name);
            let dst_file = target_path.join(db_name);
            if src_file.exists() {
                match std::fs::copy(&src_file, &dst_file) {
                    Ok(b) => moved_bytes += b,
                    Err(e) => {
                        return Json(ApiResponse::err(
                            500,
                            format!("复制数据库文件 {} 失败: {}", db_name, e),
                        ));
                    }
                }
            }
            // WAL & SHM
            for suffix in &["-wal", "-shm"] {
                let sf = current_data_dir.join(format!("{}{}", db_name, suffix));
                let df = target_path.join(format!("{}{}", db_name, suffix));
                if sf.exists() {
                    if let Ok(b) = std::fs::copy(&sf, &df) {
                        moved_bytes += b;
                    }
                }
            }
        }

        // 复制 thumbnails 目录
        let src_thumbs = current_data_dir.join("thumbnails");
        let dst_thumbs = target_path.join("thumbnails");
        if src_thumbs.exists() {
            if let Ok(b) = copy_dir_all(&src_thumbs, &dst_thumbs) {
                moved_bytes += b;
            }
        }

        // 复制 logs 目录
        let src_logs = current_data_dir.join("logs");
        let dst_logs = target_path.join("logs");
        if src_logs.exists() {
            if let Ok(b) = copy_dir_all(&src_logs, &dst_logs) {
                moved_bytes += b;
            }
        }

        // 复制 clipboard 目录 (若存在)
        let src_clip = current_data_dir.join("clipboard");
        let dst_clip = target_path.join("clipboard");
        if src_clip.exists() {
            if let Ok(b) = copy_dir_all(&src_clip, &dst_clip) {
                moved_bytes += b;
            }
        }

        // 复制 window_state.json (若存在)
        let src_ws = current_data_dir.join("window_state.json");
        let dst_ws = target_path.join("window_state.json");
        if src_ws.exists() {
            if let Ok(b) = std::fs::copy(&src_ws, &dst_ws) {
                moved_bytes += b;
            }
        }

        // 复制/写入 daemon.port 与 daemon_info.json
        let src_port = current_data_dir.join("daemon.port");
        let dst_port = target_path.join("daemon.port");
        if src_port.exists() {
            let _ = std::fs::copy(&src_port, &dst_port);
        }

        let src_info = current_data_dir.join("daemon_info.json");
        let dst_info = target_path.join("daemon_info.json");
        if src_info.exists() {
            let _ = std::fs::copy(&src_info, &dst_info);
        }

        // 4. 持久化新的存储指针至默认系统 AppData/LanMesh/storage_location.json
        if let Err(e) = mesh_core::save_storage_location(&target_path) {
            return Json(ApiResponse::err(
                500,
                format!("写入 storage_location.json 指针配置失败: {}", e),
            ));
        }

        // 立即更新内存中的活跃数据目录，确保重启前的即时查询返回新路径
        {
            let mut cfg = state.config.lock().unwrap();
            cfg.data_dir = target_path.clone();
        }

        // 5. 若请求清理原目录
        if payload.cleanup_source {
            let default_dir = mesh_core::resolve_default_data_dir();
            let is_default = current_canonical
                == default_dir
                    .canonicalize()
                    .unwrap_or_else(|_| default_dir.clone());
            // 清理旧数据库文件
            for db_name in &[
                mesh_core::MeshDatabase::CORE_DB_NAME,
                mesh_core::MeshDatabase::CONTENT_DB_NAME,
                mesh_core::QUICK_INDEX_DB_NAME,
                "lanmesh.db",
            ] {
                let _ = std::fs::remove_file(current_data_dir.join(db_name));
                let _ = std::fs::remove_file(current_data_dir.join(format!("{}-wal", db_name)));
                let _ = std::fs::remove_file(current_data_dir.join(format!("{}-shm", db_name)));
            }
            let _ = std::fs::remove_dir_all(current_data_dir.join("thumbnails"));
            let _ = std::fs::remove_dir_all(current_data_dir.join("logs"));
            let _ = std::fs::remove_dir_all(current_data_dir.join("clipboard"));
            let _ = std::fs::remove_file(current_data_dir.join("daemon.port"));
            let _ = std::fs::remove_file(current_data_dir.join("daemon_info.json"));
            let _ = std::fs::remove_file(current_data_dir.join("window_state.json"));

            // 严禁对磁盘根目录调用 remove_dir
            if !is_default && !mesh_core::is_disk_root(&current_data_dir) {
                let _ = std::fs::remove_dir(&current_data_dir);
            }
        }
    }

    info!(
        "Data migration completed successfully. Total moved: {} bytes. Restarting daemon in 1 second...",
        moved_bytes
    );

    // 6. 安排 1 秒后自动重启 daemon，使所有连接重新加载新目录
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1000)).await;
        if let Err(e) = do_restart() {
            warn!("Failed to auto-restart daemon after migration: {}", e);
        }
    });

    Json(ApiResponse::ok(StorageMigrateResp {
        success: true,
        new_data_dir: target_path.to_string_lossy().to_string(),
        moved_bytes,
        message: "数据已安全迁移至新目录，后台服务将在 1 秒后自动重启。".to_string(),
    }))
}

#[derive(Debug, Deserialize)]
pub struct AuxToolDownloadReq {
    pub custom_url: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct AuxToolImportReq {
    pub archive_path: String,
}

pub async fn get_aux_tools_status_handler() -> Json<ApiResponse<Vec<mesh_core::AuxToolItemDto>>> {
    let items = mesh_core::get_tools_manager().list_status();
    Json(ApiResponse::ok(items))
}

pub async fn start_aux_tool_download_handler(
    axum::extract::Path(id): axum::extract::Path<String>,
    req: Option<Json<AuxToolDownloadReq>>,
) -> Json<ApiResponse<Vec<mesh_core::AuxToolItemDto>>> {
    let custom_url = req.and_then(|Json(body)| body.custom_url);
    match mesh_core::get_tools_manager().start_download(&id, custom_url).await {
        Ok(_) => Json(ApiResponse::ok(mesh_core::get_tools_manager().list_status())),
        Err(e) => Json(ApiResponse::err(400, e.to_string())),
    }
}

pub async fn import_aux_tool_archive_handler(
    axum::extract::Path(id): axum::extract::Path<String>,
    Json(body): Json<AuxToolImportReq>,
) -> Json<ApiResponse<Vec<mesh_core::AuxToolItemDto>>> {
    let path = std::path::Path::new(body.archive_path.trim());
    match mesh_core::get_tools_manager().import_local_archive(&id, path).await {
        Ok(_) => Json(ApiResponse::ok(mesh_core::get_tools_manager().list_status())),
        Err(e) => Json(ApiResponse::err(400, e.to_string())),
    }
}

pub async fn cancel_aux_tool_download_handler(
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Json<ApiResponse<Vec<mesh_core::AuxToolItemDto>>> {
    match mesh_core::get_tools_manager().cancel_download(&id) {
        Ok(_) => Json(ApiResponse::ok(mesh_core::get_tools_manager().list_status())),
        Err(e) => Json(ApiResponse::err(400, e.to_string())),
    }
}

pub async fn uninstall_aux_tool_handler(
    axum::extract::Path(id): axum::extract::Path<String>,
) -> Json<ApiResponse<Vec<mesh_core::AuxToolItemDto>>> {
    match mesh_core::get_tools_manager().uninstall_tool(&id) {
        Ok(_) => Json(ApiResponse::ok(mesh_core::get_tools_manager().list_status())),
        Err(e) => Json(ApiResponse::err(400, e.to_string())),
    }
}


