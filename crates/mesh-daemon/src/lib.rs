pub mod ai_dispatcher;
pub mod plugin_manager;
mod music_worker;
pub mod mount_worker;
pub mod mount_crawler;
pub mod movie_worker;
pub mod compute_worker;
pub mod kb_worker;
pub mod agentic_kb_worker;
pub mod maintenance_scheduler;
pub mod quick_index_worker;
mod routes;
mod state;

use music_worker::MusicEnrichmentWorker;

use anyhow::Result;
use axum::{
    extract::DefaultBodyLimit,
    http::{header, StatusCode, Uri},
    response::{IntoResponse, Response},
    Router,
};
use mesh_core::{
    MeshClipboard, MeshConfig, MeshDatabase, MeshWatcher, PeerRegistry,
    ThumbnailGenerator,
};
use rust_embed::RustEmbed;
use state::DaemonState;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;
use tracing::{info, warn};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

static EMBEDDED_MODE: AtomicBool = AtomicBool::new(false);

pub fn is_embedded_mode() -> bool {
    EMBEDDED_MODE.load(Ordering::Relaxed)
}

#[derive(Debug, Clone)]
pub struct DaemonOptions {
    pub port: u16,
    pub host: String,
    pub data_dir: Option<PathBuf>,
    pub shares: Vec<String>,
    pub name: Option<String>,
    pub enable_compute: bool,
    pub no_clipboard: bool,
    pub embedded: bool,
}

impl Default for DaemonOptions {
    fn default() -> Self {
        Self {
            port: 16850,
            host: "0.0.0.0".to_string(),
            data_dir: None,
            shares: Vec::new(),
            name: None,
            enable_compute: false,
            no_clipboard: false,
            embedded: false,
        }
    }
}

pub struct EmbeddedDaemonHandle {
    pub port: u16,
    pub shutdown_tx: tokio::sync::broadcast::Sender<()>,
}

pub async fn run_mcp_stdio_bridge(port: u16) -> Result<()> {
    routes::mcp::run_mcp_stdio_bridge(port).await
}

#[derive(RustEmbed)]
#[folder = "static/"]
#[exclude = "file-viewer/*"]
#[exclude = ".gitkeep"]
struct Assets;

fn is_static_asset_path(path: &str) -> bool {
    if path.starts_with("assets/") || path.starts_with("icons/") {
        return true;
    }
    let last_segment = path.rsplit('/').next().unwrap_or(path);
    match last_segment.rsplit_once('.') {
        Some((_stem, ext)) if !ext.is_empty() => !ext.eq_ignore_ascii_case("html"),
        _ => false,
    }
}

async fn static_handler(uri: Uri) -> Response {
    let mut path = uri.path().trim_start_matches('/').to_string();
    if path.is_empty() {
        path = "index.html".to_string();
    }

    // 1. file-viewer/* 体积巨大（180MB+），不再内嵌进 daemon 二进制，改为直接从磁盘目录按需读取
    if path.starts_with("file-viewer/") {
        let rel = path.trim_start_matches("file-viewer/");
        if !rel.is_empty() && !rel.split('/').any(|seg| seg == ".." || seg == ".") {
            let mut candidate_roots = vec![
                mesh_core::config::resolve_effective_data_dir().join("file-viewer"),
            ];
            if let Ok(exe_path) = std::env::current_exe() {
                if let Some(parent) = exe_path.parent() {
                    candidate_roots.push(parent.join("file-viewer"));
                    candidate_roots.push(parent.join("resources").join("file-viewer"));
                    if let Some(grandparent) = parent.parent() {
                        candidate_roots.push(grandparent.join("Resources").join("file-viewer"));
                    }
                }
            }
            #[cfg(debug_assertions)]
            {
                if let Ok(cwd) = std::env::current_dir() {
                    candidate_roots.push(cwd.join("apps/tauri/public/file-viewer"));
                    candidate_roots.push(cwd.join("crates/mesh-daemon/static/file-viewer"));
                }
            }

            for root in candidate_roots {
                let target = root.join(rel);
                if target.is_file() {
                    if let Ok(bytes) = tokio::fs::read(&target).await {
                        let mime = mime_guess::from_path(&path)
                            .first_or_octet_stream()
                            .to_string();
                        return ([(header::CONTENT_TYPE, mime)], bytes).into_response();
                    }
                }
            }
        }
        return (StatusCode::NOT_FOUND, "404 File Viewer Asset Not Found").into_response();
    }

    #[cfg(debug_assertions)]
    {
        if !path.split('/').any(|seg| seg == ".." || seg == ".") {
            if let Ok(cwd) = std::env::current_dir() {
                let dist_root = cwd.join("apps/tauri/dist");
                if dist_root.is_dir() {
                    let candidate = dist_root.join(&path);
                    let target = if candidate.is_file() {
                        Some((candidate, path.clone()))
                    } else if is_static_asset_path(&path) {
                        return (StatusCode::NOT_FOUND, "404 Asset Not Found").into_response();
                    } else {
                        let fallback = dist_root.join("index.html");
                        if fallback.is_file() {
                            Some((fallback, "index.html".to_string()))
                        } else {
                            None
                        }
                    };
                    if let Some((file_path, served_name)) = target {
                        if let Ok(bytes) = tokio::fs::read(&file_path).await {
                            let mime = mime_guess::from_path(&served_name)
                                .first_or_octet_stream()
                                .to_string();
                            if served_name == "index.html" {
                                return (
                                    [
                                        (header::CONTENT_TYPE, mime),
                                        (header::CACHE_CONTROL, "no-cache".to_string()),
                                    ],
                                    bytes,
                                )
                                    .into_response();
                            }
                            return ([(header::CONTENT_TYPE, mime)], bytes).into_response();
                        }
                    }
                }
            }
        }
    }

    match Assets::get(&path) {
        Some(content) => {
            if path == "index.html" {
                return (
                    [
                        (header::CONTENT_TYPE, "text/html; charset=utf-8".to_string()),
                        (header::CACHE_CONTROL, "no-cache".to_string()),
                    ],
                    content.data,
                )
                    .into_response();
            }
            let mime = mime_guess::from_path(&path)
                .first_or_octet_stream()
                .to_string();
            ([(header::CONTENT_TYPE, mime)], content.data).into_response()
        }
        None => {
            if is_static_asset_path(&path) {
                return (StatusCode::NOT_FOUND, "404 Asset Not Found").into_response();
            }
            match Assets::get("index.html") {
                Some(content) => (
                    [
                        (header::CONTENT_TYPE, "text/html; charset=utf-8".to_string()),
                        (header::CACHE_CONTROL, "no-cache".to_string()),
                    ],
                    content.data,
                )
                    .into_response(),
                None => (StatusCode::NOT_FOUND, "404 Not Found").into_response(),
            }
        }
    }
}

async fn lan_interaction_middleware(
    axum::extract::State(state): axum::extract::State<Arc<DaemonState>>,
    axum::extract::ConnectInfo(addr): axum::extract::ConnectInfo<SocketAddr>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let start = std::time::Instant::now();
    let method = req.method().clone();
    let path = req.uri().path().to_string();

    // 若为本机前台用户主动交互类请求（浏览、搜索、知识库、挂载、设置），刷新前台活跃时间戳，让后台巡检自动让路
    let is_loopback = addr.ip().is_loopback();
    let is_foreground_interactive = is_loopback
        && (path.starts_with("/api/v1/files/browse")
            || path.starts_with("/api/v1/files/inspect")
            || path.starts_with("/api/v1/search")
            || path.starts_with("/api/v1/kb/")
            || path.starts_with("/api/v1/mounts")
            || path.starts_with("/api/v1/media/"));
    if is_foreground_interactive && path != "/api/v1/kb/agentic_status" {
        state.mark_foreground_activity();
    }

    let response = next.run(req).await;
    let duration = start.elapsed();
    let status = response.status();

    // 过滤掉高频本地回环 ping、常规文件传输切片、缩略图等高频 IO 以防无意义刷屏，其余跨机交互和 REST API 100% 记录到本地持久化日志
    let is_high_frequency_io = path == "/api/v1/ping"
        || path.starts_with("/static")
        || path == "/favicon.ico"
        || path == "/api/v1/files/upload_chunk"
        || path == "/api/v1/files/download"
        || path == "/api/v1/files/thumbnail"
        || path == "/api/v1/files/status"
        || path == "/api/v1/tasks/active"
        || path == "/api/v1/player/status"
        || path.starts_with("/api/v1/files/archive_stream");

    if !(is_loopback && is_high_frequency_io) {
        if is_high_frequency_io {
            tracing::debug!(
                "[LAN_INTERACTION] HTTP {} {} from {} -> status={} (took {}ms)",
                method,
                path,
                addr,
                status.as_u16(),
                duration.as_millis()
            );
        } else {
            tracing::info!(
                "[LAN_INTERACTION] HTTP {} {} from {} -> status={} (took {}ms)",
                method,
                path,
                addr,
                status.as_u16(),
                duration.as_millis()
            );
        }
    }

    response
}

pub async fn run_daemon(
    args: DaemonOptions,
    ready_tx: Option<tokio::sync::oneshot::Sender<EmbeddedDaemonHandle>>,
) -> Result<()> {
    EMBEDDED_MODE.store(args.embedded, Ordering::Relaxed);

    // Resolve data_dir: default to system-allocated application storage directory (AppData / Application Support)
    let data_dir = match args.data_dir {
        Some(mut dir) => {
            if dir.is_relative() {
                if let Ok(exe) = std::env::current_exe() {
                    if let Some(parent) = exe.parent() {
                        dir = parent.join(dir);
                    }
                }
            }
            dir
        }
        None => mesh_core::resolve_effective_data_dir(),
    };

    // 确保数据目录与日志目录存在
    let log_dir = data_dir.join("logs");
    let _ = std::fs::create_dir_all(&log_dir);
    let log_file_path = log_dir.join("daemon.log");
    let log_file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_file_path);

    let file_layer = if let Ok(f) = log_file {
        Some(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(std::sync::Mutex::new(f)),
        )
    } else {
        None
    };

    let stdout_layer = tracing_subscriber::fmt::layer();

    let _ = tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,mesh_daemon=debug,mesh_core=debug".into()),
        )
        .with(stdout_layer)
        .with(file_layer)
        .try_init();

    // 全局捕获线程 panic 并持久化写入 daemon.log，防止静默崩溃或锁中毒原因丢失
    std::panic::set_hook(Box::new(|info| {
        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("unnamed");
        let location = info
            .location()
            .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
            .unwrap_or_else(|| "unknown".to_string());
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_string()
        };
        let bt = std::backtrace::Backtrace::capture();
        tracing::error!(
            "[PANIC] thread='{}' at {}: {} | backtrace:\n{}",
            thread_name,
            location,
            payload,
            bt
        );
    }));

    info!("Starting LanMesh Daemon v{}...", env!("CARGO_PKG_VERSION"));
    info!("Persistent logs are saved to: {:?}", log_file_path);

    // Ensure data directory exists
    std::fs::create_dir_all(&data_dir)?;

    // 自动检测并无损迁移旧单库至双库物理隔离架构 (lanmesh_core.db + lanmesh_content.db)
    MeshDatabase::migrate_legacy_db_if_needed(&data_dir)?;

    let core_db_path = data_dir.join(MeshDatabase::CORE_DB_NAME);
    let content_db_path = data_dir.join(MeshDatabase::CONTENT_DB_NAME);
    let quick_db_path = data_dir.join(mesh_core::QUICK_INDEX_DB_NAME);

    let conn = MeshDatabase::open_core(&core_db_path)?;
    MeshDatabase::ensure_theme_config(
        &conn,
        routes::themes::TIDE_THEME_ID,
        routes::themes::TIDE_DEFAULT_CONFIG,
    )?;
    info!("Core SQLite database initialized at {:?}", core_db_path);

    let content_conn = MeshDatabase::open_content(&content_db_path)?;
    info!("Content SQLite database initialized at {:?}", content_db_path);

    let quick_conn = mesh_core::QuickIndexDb::open_writer(&quick_db_path)?;
    info!("Quick filename index SQLite database initialized at {:?}", quick_db_path);

    // 确保默认接收收件箱目录在物理磁盘上真实存在，杜绝 Windows 资源管理器降级打开文档目录的异常
    let default_inbox = MeshDatabase::resolve_default_inbox_directory();
    if !default_inbox.exists() {
        let _ = std::fs::create_dir_all(&default_inbox);
    }

    // Initialize default autostart setting on first run
    routes::system::init_default_autostart(&conn);

    // Read persisted configuration from SQLite if available
    let saved_port: Option<u16> = MeshDatabase::get_setting(&conn, "server_port")
        .ok()
        .flatten()
        .and_then(|p| p.parse::<u16>().ok());

    let saved_name: Option<String> = MeshDatabase::get_setting(&conn, "node_name")
        .ok()
        .flatten();

    let saved_node_id: Option<String> = MeshDatabase::get_setting(&conn, "node_id")
        .ok()
        .flatten();

    // Determine target initial port:
    // If user explicitly passed `--port` on CLI (and it's not the default 16850), prioritize CLI.
    // Otherwise, if SQLite has a saved_port, prioritize SQLite saved_port.
    // Otherwise, use default 16850.
    let target_port = if args.port != 16850 {
        args.port
    } else if let Some(sp) = saved_port {
        info!("Loaded custom port {} from SQLite settings", sp);
        sp
    } else {
        16850
    };

    // 1. Port Binding Strategy:
    //    Priority 1: target_port (from CLI or SQLite saved_port or default 16850)
    //    Priority 2: 16849 (if target is 16850 and occupied)
    //    Priority 3: Dynamic port 0 (if fixed ports occupied, or custom port fails)
    let requested_addr: SocketAddr = format!("{}:{}", args.host, target_port).parse()?;
    let listener = match tokio::net::TcpListener::bind(requested_addr).await {
        Ok(l) => l,
        Err(err) => {
            if target_port == 16850 {
                warn!("Default port 16850 is occupied ({}), trying fallback port 16849...", err);
                let fallback_addr1: SocketAddr = format!("{}:16849", args.host).parse()?;
                match tokio::net::TcpListener::bind(fallback_addr1).await {
                    Ok(l) => {
                        info!("Successfully bound to fallback port 16849");
                        l
                    }
                    Err(err2) => {
                        warn!("Fallback port 16849 is also occupied ({}), requesting dynamic port from OS...", err2);
                        let fallback_dyn: SocketAddr = format!("{}:0", args.host).parse()?;
                        tokio::net::TcpListener::bind(fallback_dyn).await?
                    }
                }
            } else if target_port != 0 {
                warn!("Configured port {} unavailable ({}), requesting dynamic port from OS...", target_port, err);
                let fallback_addr: SocketAddr = format!("{}:0", args.host).parse()?;
                tokio::net::TcpListener::bind(fallback_addr).await?
            } else {
                return Err(err.into());
            }
        }
    };

    let actual_port = listener.local_addr()?.port();
    if actual_port == 16850 || actual_port == 16849 || Some(actual_port) == saved_port {
        info!(">>> Web Console & Core API ready at: http://127.0.0.1:{} <<<", actual_port);
    } else {
        warn!("==========================================================================");
        warn!(">>> NOTICE: Preferred port occupied. Bound to dynamic port: {} <<<", actual_port);
        warn!(">>> Browser URL: http://127.0.0.1:{} (Or use LanMesh App to scan & modify) <<<", actual_port);
        warn!("==========================================================================");
    }

    // Load shared directories from CLI or persistent SQLite storage
    let initial_shares: Vec<String> = if !args.shares.is_empty() {
        for s in &args.shares {
            let name = std::path::Path::new(s)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "share".to_string());
            let _ = MeshDatabase::add_shared_directory(&conn, s, &name);
        }
        args.shares.clone()
    } else {
        MeshDatabase::get_shared_directories(&conn).unwrap_or_default()
    };

    // Build configuration with actual port and resolved shares
    let mut config = MeshConfig::default();
    if let Some(nid) = saved_node_id.filter(|s| !s.is_empty()) {
        config.node_id = nid;
    } else {
        let _ = MeshDatabase::set_setting(&conn, "node_id", &config.node_id);
    }
    config.port = actual_port;
    config.host = args.host.clone();
    config.data_dir = data_dir.clone();
    config.shared_directories = initial_shares.clone();
    // 读取算力代工设置：优先读取 SQLite settings 表中的用户自定义开关，未配置时回退到 CLI 参数或默认策略
    let saved_enable_compute = MeshDatabase::get_setting(&conn, "enable_compute")
        .ok()
        .flatten()
        .map(|v| v == "true" || v == "1");
    if let Some(ec) = saved_enable_compute {
        config.enable_compute = ec;
    } else {
        config.enable_compute = args.enable_compute;
    }
    config.enable_lan_tools = !args.no_clipboard;

    if let Some(custom_name) = args.name {
        let _ = MeshDatabase::set_setting(&conn, "node_name_auto", "0");
        config.node_name = custom_name;
    } else if let Some(sn) = saved_name.filter(|s| !s.is_empty() && !s.contains('\u{FFFD}') && !s.contains("???")) {
        config.node_name = sn;
    } else {
        // 首次运行或旧名称存在编码损坏：按已保存的界面语言或系统语言生成趣味自然昵称并持久化至 SQLite
        let saved_locale = MeshDatabase::get_setting(&conn, "ui_locale")
            .ok()
            .flatten()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let effective_locale = saved_locale.unwrap_or_else(mesh_core::detect_system_locale);
        let initial_name = mesh_core::generate_random_nickname_for_locale(&effective_locale);
        let _ = MeshDatabase::set_setting(&conn, "node_name", &initial_name);
        let _ = MeshDatabase::set_setting(&conn, "node_name_auto", "1");
        config.node_name = initial_name;
    }

    let node_info = config.to_node_info();
    info!("Node ID: {} ({})", node_info.node_id, node_info.name);
    info!("Physical MAC: {}", node_info.mac_address);

    if config.enable_compute {
        tokio::task::spawn_blocking(|| {
            let probe = mesh_core::hardware_probe::HardwareProbe::probe();
            info!(
                "[COMPUTE_MESH] ★ 本机算力代工已启用 (GPU: {:?}, VRAM: {:?}MB, 就绪模型: {:?})",
                probe.hardware.gpu_name.unwrap_or_else(|| "集成显卡/CPU".to_string()),
                probe.hardware.vram_mb.unwrap_or(0),
                probe.installed_models
            );
        });
    } else {
        info!("[COMPUTE_MESH] 本机算力代工当前处于关闭状态 (可通过客户端系统设置随时开启)");
    }

    // 彻底清除 SQLite 数据库 peers 表中历史残留的本机旧记录（避免重启后发现旧状态的自己）
    let _ = conn.execute(
        "DELETE FROM peers WHERE node_id = ?1 OR (mac_address != '' AND mac_address != '00:00:00:00:00:00' AND mac_address = ?2 AND port = ?3)",
        rusqlite::params![node_info.node_id, node_info.mac_address, node_info.port],
    );

    // Save actual port and node info to data directory for local clients/scripts
    let port_file = data_dir.join("daemon.port");
    let _ = std::fs::write(&port_file, actual_port.to_string());
    let info_file = data_dir.join("daemon_info.json");
    let _ = std::fs::write(&info_file, serde_json::to_string_pretty(&node_info).unwrap_or_default());
    info!("Written active daemon port to {:?}", port_file);

    // 同步将端口信息持久化至系统默认 AppData 目录，保证前端轻量客户端（无论数据迁往何处）始终秒级探测到活跃端口
    let default_appdata_dir = mesh_core::resolve_default_data_dir();
    if default_appdata_dir != data_dir {
        let _ = std::fs::create_dir_all(&default_appdata_dir);
        let _ = std::fs::write(default_appdata_dir.join("daemon.port"), actual_port.to_string());
        let _ = std::fs::write(
            default_appdata_dir.join("daemon_info.json"),
            serde_json::to_string_pretty(&node_info).unwrap_or_default(),
        );
    }

    // 2. Peer discovery registry with SQLite persistence (Core DB)
    let conn_arc = Arc::new(Mutex::new(conn));
    let read_conn_arc = match MeshDatabase::open_core_reader(&core_db_path) {
        Ok(rc) => {
            info!("Dedicated Core SQLite WAL reader connection opened successfully");
            Arc::new(Mutex::new(rc))
        }
        Err(e) => {
            warn!("Failed to open dedicated Core read-only SQLite connection: {}, using shared connection", e);
            conn_arc.clone()
        }
    };

    let content_conn_arc = Arc::new(Mutex::new(content_conn));
    let content_read_conn_arc = match MeshDatabase::open_content_reader(&content_db_path) {
        Ok(rc) => {
            info!("Dedicated Content SQLite WAL reader connection opened successfully");
            Arc::new(Mutex::new(rc))
        }
        Err(e) => {
            warn!("Failed to open dedicated Content read-only SQLite connection: {}, using shared connection", e);
            content_conn_arc.clone()
        }
    };

    let quick_conn_arc = Arc::new(Mutex::new(quick_conn));
    let quick_read_conn_arc = match mesh_core::QuickIndexDb::open_reader(&quick_db_path) {
        Ok(rc) => {
            info!("Dedicated Quick Index SQLite WAL reader connection opened successfully");
            Arc::new(Mutex::new(rc))
        }
        Err(e) => {
            warn!("Failed to open dedicated Quick Index read-only SQLite connection: {}, using shared connection", e);
            quick_conn_arc.clone()
        }
    };

    let peers = PeerRegistry::with_db(conn_arc.clone());
    match peers.restart_mdns(&node_info) {
        Ok(()) => {
            info!("mDNS discovery service started on _lanmesh._tcp.local. (port: {})", actual_port);
        }
        Err(e) => {
            warn!("mDNS discovery failed to start: {}", e);
        }
    }

    // 后台异步检查 Windows 防火墙入站放行状态（不阻塞冷启动端口就绪）
    tokio::task::spawn_blocking(|| {
        let fw_status = mesh_core::FirewallManager::check_status();
        if fw_status.is_windows {
            if !fw_status.allowed {
                warn!("[FIREWALL_WARNING] Windows 防火墙未放行专用网络入站规则: {}。局域网对端可能无法发现或连接本机！", fw_status.reason);
            } else {
                info!("[FIREWALL_OK] Windows 防火墙已正确允许专用网络入站");
            }
        }
    });

    // 3. Clipboard sync service (Disabled by default to protect LAN privacy)
    let (clipboard, _clip_rx) = MeshClipboard::new();
    // Clipboard polling completely disabled per design decision

    // 4. Thumbnail generation engine
    let saved_thumb_dir: Option<PathBuf> = {
        let conn_guard = conn_arc.lock().unwrap();
        MeshDatabase::get_setting(&conn_guard, "thumbnail_dir")
            .ok()
            .flatten()
            .map(PathBuf::from)
    };
    let thumbnail_generator = Arc::new(match saved_thumb_dir {
        Some(dir) => {
            info!("Loaded custom thumbnail storage directory from SQLite: {:?}", dir);
            ThumbnailGenerator::from_dir(dir)
        }
        None => ThumbnailGenerator::new(&data_dir),
    });

    // 5. App state (with Triple-Database connections)
    let clipboard_arc = Arc::new(clipboard);
    let (state, _) = DaemonState::with_triple_db(
        config,
        conn_arc.clone(),
        read_conn_arc.clone(),
        content_conn_arc.clone(),
        content_read_conn_arc.clone(),
        quick_conn_arc.clone(),
        quick_read_conn_arc.clone(),
        peers,
        clipboard_arc,
        thumbnail_generator.clone(),
    );
    let state_arc = Arc::new(state);

    // 启动音乐媒体增强单 Worker (串行限速、防封禁 Jitter、VIP 插队优先、AiDispatcher 协同)
    let _music_worker_handle = MusicEnrichmentWorker::start(
        state_arc.content_conn.clone(),
        state_arc.thumbnails.clone(),
        state_arc.ai_dispatcher.clone(),
    );

    // 启动远程挂载存储元数据与缩略图调度器（严格多 Worker、单总队列，保证进度单调递增）
    let mount_worker = mount_worker::MountMetaWorker::start(state_arc.clone(), 4);
    let _ = state_arc.mount_worker.set(mount_worker);

    // 启动远程挂载目录树全量递归爬取调度器（常驻单 Worker、单总队列，平滑节流入库）
    let mount_crawler = mount_crawler::MountCrawlWorker::start(state_arc.clone());
    let _ = state_arc.mount_crawler.set(mount_crawler);

    // 启动电影海报与元数据全自动匹配调度器（常驻单 Worker，单总队列）
    let movie_worker = movie_worker::MovieEnrichWorker::start(state_arc.clone());
    let _ = state_arc.movie_worker.set(movie_worker);

    // 启动分布式算力自主代工调度器（自动监测并认领局域网外溢 AI 任务）
    compute_worker::ComputeWorker::start(state_arc.clone());

    // 启动全自动静默知识库建库调度器（自适应多核常驻 Worker，纯确定性抽取 Markdown 与构建 FTS5 索引）
    let cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let kb_workers = (cpus / 2).clamp(2, 6);
    let kb_worker = kb_worker::KbIndexingWorker::start(state_arc.clone(), kb_workers);
    let _ = state_arc.kb_worker.set(kb_worker.clone());

    // [架构演进] 复杂 AI 自动阅读与摘要整理已全面迁移至外部 AI 插件（WorkBuddy / MCP），
    // LanMesh 底座不再在后台自主触发大模型推理，专注纯确定性索引与内部 Harness 供给。
    info!("[KB_ARCH] 后台自动 AI 阅读已下线，知识库检索与深度阅读现由标准 MCP 网关与外部插件接管");

    // 启动全局单轨常驻后台维护调度器（冷启动零全盘扫描，20 秒后错峰、微批、前台让步执行对账与 SQL 差集补齐）
    maintenance_scheduler::MaintenanceScheduler::start(state_arc.clone());

    // 启动本机轻量文件名快搜对账器（零常驻监听 + 启动闲时对账 + 跑完即休眠）
    let quick_worker = quick_index_worker::QuickReconcileWorker::start(state_arc.clone());
    let _ = state_arc.quick_index_worker.set(quick_worker);

    // 启动 3 秒后后台静默预热“知识大厅”概览快照，确保用户随时点开知识大厅都能 0 延迟秒开
    {
        let state_kb_prewarm = state_arc.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            routes::kb::spawn_background_overview_refresh(state_kb_prewarm);
        });
    }



    // 延迟后台低优先级一次性净化：清理可能被历史扫描误收录的应用自身数据目录文件，绝不阻塞冷启动
    {
        let content_conn_clean = state_arc.content_conn.clone();
        let _ = std::thread::Builder::new()
            .name("mesh-startup-sanitize".to_string())
            .spawn(move || {
                mesh_core::set_current_thread_priority_below_normal();
                std::thread::sleep(std::time::Duration::from_secs(30));
                let already_cleaned = content_conn_clean
                    .lock()
                    .ok()
                    .and_then(|c| MeshDatabase::get_setting(&c, "app_self_dir_cleaned_v1").ok().flatten())
                    .as_deref()
                    == Some("1");
                if !already_cleaned {
                    let eff_data = mesh_core::config::resolve_effective_data_dir();
                    let def_data = mesh_core::config::resolve_default_data_dir();
                    let eff_prefix = format!("{}%", eff_data.to_string_lossy());
                    let def_prefix = format!("{}%", def_data.to_string_lossy());
                    if let Ok(c) = content_conn_clean.lock() {
                        let _ = c.execute(
                            "DELETE FROM files WHERE file_path LIKE ?1 OR file_path LIKE ?2 OR file_path LIKE '%\\thumbnails\\%' OR file_path LIKE '%\\LanMesh\\%'",
                            rusqlite::params![eff_prefix, def_prefix],
                        );
                        let _ = c.execute(
                            "DELETE FROM files_fts WHERE file_path LIKE ?1 OR file_path LIKE ?2 OR file_path LIKE '%\\thumbnails\\%' OR file_path LIKE '%\\LanMesh\\%'",
                            rusqlite::params![eff_prefix, def_prefix],
                        );
                        let _ = MeshDatabase::set_setting(&c, "app_self_dir_cleaned_v1", "1");
                    }
                }
            });
    }

    // 启动已收录文件数内存缓存自适应更新协程（纯后台 WAL 非阻塞嗅探，100% 杜绝前台 UI 轮询触碰数据库）
    let state_file_counter = state_arc.clone();
    tokio::spawn(async move {
        let mut first = true;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(if first { 1 } else { 10 })).await;
            first = false;
            let state_clone = state_file_counter.clone();
            let _ = tokio::task::spawn_blocking(move || {
                if let Ok(conn) = state_clone.content_read_conn.try_lock() {
                    if let Ok(cnt) = mesh_core::MeshDatabase::count_files(&conn) {
                        state_clone.indexed_files_cache.store(cnt, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            })
            .await;
        }
    });

    // 初始化并启动全局原生截图热键服务 (默认 Ctrl+Alt+A)
    let hotkey_setting = {
        let conn = state_arc.conn.lock().unwrap();
        MeshDatabase::get_setting(&conn, "screenshot_hotkey")
            .ok()
            .flatten()
            .unwrap_or_else(|| "Ctrl+Alt+A".to_string())
    };
    match mesh_screenshot::start_global_hotkey(Some(&hotkey_setting)) {
        Ok(listener) => {
            info!("Native screenshot subsystem initialized with hotkey [{}]", hotkey_setting);
            *state_arc.screenshot_listener.lock().unwrap() = Some(listener);
        }
        Err(e) => {
            warn!("Failed to initialize native screenshot hotkey: {}", e);
        }
    }

    // 启动「对等节点主动健康探活、IP 漂移自愈与局域网主动嗅探」后台协程
    let state_peer_prober = state_arc.clone();
    tokio::spawn(async move {
        let build_probe_client = || {
            reqwest::Client::builder()
                .no_proxy()
                .pool_max_idle_per_host(0)
                .connect_timeout(std::time::Duration::from_millis(800))
                .timeout(std::time::Duration::from_millis(1800))
                .build()
                .unwrap_or_default()
        };
        let mut client = build_probe_client();

        // 启动后稍等 100 毫秒让后台协程就绪，随后立即并发执行局域网全网快速嗅探与外部挂载探活
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        // 1. 立即并发启动局域网 WebDAV 外部存储探活，毫秒级完成，杜绝阻塞在全网嗅探后面
        let sp_mount_init = state_peer_prober.clone();
        tokio::spawn(async move {
            routes::mounts::probe_active_mounts(&sp_mount_init).await;
        });

        // 2. 同时执行局域网全网快速嗅探与 IP 刷新
        let _ = routes::peers::scan_local_subnet(&state_peer_prober).await;

        let mut interval = tokio::time::interval(std::time::Duration::from_secs(6));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last_local_sig: Option<(String, Vec<String>)> = None;
        let mut last_subnet_scan = std::time::Instant::now();
        let mut last_mdns_refresh = std::time::Instant::now();
        let mut last_mount_probe = std::time::Instant::now();
        let mut last_wall_clock_ms: i64 = chrono::Utc::now().timestamp_millis();
        let mut tick_count: u64 = 0;

        loop {
            interval.tick().await;
            tick_count = tick_count.wrapping_add(1);

            let now = chrono::Utc::now().timestamp_millis();
            let wall_gap_ms = now.saturating_sub(last_wall_clock_ms);
            let woke_from_sleep = wall_gap_ms > 30_000;
            last_wall_clock_ms = now;

            if woke_from_sleep {
                tracing::info!(
                    "[LAN_INTERACTION] System sleep/wake detected (wall-clock gap {}s), rebuilding HTTP client, restarting mDNS & scheduling post-wake discovery",
                    wall_gap_ms / 1000
                );
                client = build_probe_client();
                last_subnet_scan = std::time::Instant::now();
                last_mdns_refresh = std::time::Instant::now();
                let sp_wake = state_peer_prober.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                    let fresh_ni = {
                        let cfg = sp_wake.config.lock().unwrap();
                        cfg.to_node_info()
                    };
                    let peers_reg = sp_wake.peers.clone();
                    if let Ok(Err(e)) = tokio::task::spawn_blocking(move || peers_reg.restart_mdns(&fresh_ni)).await {
                        tracing::warn!("[LAN_INTERACTION] Failed to restart mDNS after wake: {}", e);
                    }
                    let found = routes::peers::scan_local_subnet(&sp_wake).await;
                    if found.is_empty() {
                        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                        let retry_ni = {
                            let cfg = sp_wake.config.lock().unwrap();
                            cfg.to_node_info()
                        };
                        let peers_reg_retry = sp_wake.peers.clone();
                        if let Ok(Err(e)) = tokio::task::spawn_blocking(move || peers_reg_retry.restart_mdns(&retry_ni)).await {
                            tracing::warn!("[LAN_INTERACTION] Failed to restart mDNS on post-wake retry: {}", e);
                        }
                        let _ = routes::peers::scan_local_subnet(&sp_wake).await;
                    }
                });
            }

            let local_ni = {
                let cfg = state_peer_prober.config.lock().unwrap();
                cfg.to_node_info()
            };
            let local_id = local_ni.node_id.clone();
            let local_port = local_ni.port;
            let local_mac = local_ni.mac_address.clone();
            let local_ip = local_ni.ip.clone();
            let local_candidates = local_ni.candidate_ips.clone();

            let mut v4_cands: Vec<String> = local_candidates
                .iter()
                .filter(|ip| !ip.contains(':') && mesh_core::NetworkResolver::is_routable_http_ip(ip))
                .cloned()
                .collect();
            v4_cands.sort();
            v4_cands.dedup();
            let current_sig = (local_ip.clone(), v4_cands);

            // 1. 检测本机物理局域网 IP 或网卡列表是否发生漂移/休眠重连
            if let Some(ref prev_sig) = last_local_sig {
                if &current_sig != prev_sig && local_ip != "127.0.0.1" && !woke_from_sleep {
                    tracing::info!(
                        "[LAN_INTERACTION] Local network signature changed ({:?} -> {:?}), restarting mDNS & initiating subnet rescan",
                        prev_sig,
                        current_sig
                    );
                    client = build_probe_client();
                    let peers_reg = state_peer_prober.peers.clone();
                    let ni_clone = local_ni.clone();
                    if let Ok(Err(e)) = tokio::task::spawn_blocking(move || peers_reg.restart_mdns(&ni_clone)).await {
                        tracing::warn!("[LAN_INTERACTION] Failed to restart mDNS after network change: {}", e);
                    }
                    let sp_clone = state_peer_prober.clone();
                    tokio::spawn(async move {
                        let _ = routes::peers::scan_local_subnet(&sp_clone).await;
                    });
                    last_subnet_scan = std::time::Instant::now();
                    last_mdns_refresh = std::time::Instant::now();
                }
            }
            last_local_sig = Some(current_sig);

            let peers = state_peer_prober.peers.get_peers();
            let mut has_unreachable_known_peers = false;
            let mut any_online_peer = false;

            let local_v4_count = local_candidates
                .iter()
                .filter(|ip| !ip.contains(':') && mesh_core::NetworkResolver::is_routable_http_ip(ip))
                .count();
            let wired_bound_client = if local_v4_count > 1 {
                local_ip
                    .parse::<std::net::IpAddr>()
                    .ok()
                    .filter(|ip| ip.is_ipv4())
                    .and_then(|v4| {
                        reqwest::Client::builder()
                            .no_proxy()
                            .pool_max_idle_per_host(0)
                            .local_address(Some(v4))
                            .connect_timeout(std::time::Duration::from_millis(800))
                            .timeout(std::time::Duration::from_millis(1800))
                            .build()
                            .ok()
                    })
            } else {
                None
            };

            let format_reqwest_err = |e: &reqwest::Error| -> String {
                use std::error::Error as _;
                let mut msg = e.to_string();
                let mut src = e.source();
                while let Some(s) = src {
                    msg.push_str(&format!(" | caused by: {}", s));
                    src = s.source();
                }
                msg
            };

            for mut peer in peers {
                let is_self = peer.node_id == local_id
                    || (!local_mac.is_empty() && local_mac != "00:00:00:00:00:00" && peer.mac_address == local_mac && peer.port == local_port)
                    || (peer.port == local_port && peer.ip == local_ip && peer.candidate_ips.iter().all(|cip| cip == &local_ip || local_candidates.contains(cip)));
                if is_self {
                    continue;
                }

                let needs_hydrate = peer.capabilities.storage_provider.is_none()
                    && peer.capabilities.lan_tools.is_none();
                let was_offline = (now - peer.last_seen_unix_ms) >= 60_000;
                let needs_full_sync = needs_hydrate || was_offline || (tick_count % 10 == 0);

                let mut reachable = false;
                let mut identity_changed = false;
                let mut first_probe_error: Option<String> = None;
                let probe_endpoint = if needs_full_sync { "/api/v1/node" } else { "/api/v1/ping" };

                let apply_hydrated_node = |peer: &mut mesh_protocol::capability::NodeInfo, ni: mesh_protocol::capability::NodeInfo, registry: &PeerRegistry| -> bool {
                    let changed = ni.node_id != peer.node_id || ni.name != peer.name;
                    if ni.node_id != peer.node_id {
                        registry.remove_peer(&peer.node_id);
                        peer.node_id = ni.node_id;
                    }
                    peer.name = ni.name;
                    peer.version = ni.version;
                    peer.os = ni.os;
                    if !ni.mac_address.is_empty() && ni.mac_address != "00:00:00:00:00:00" {
                        peer.mac_address = ni.mac_address;
                    }
                    peer.capabilities = ni.capabilities;
                    for cip in ni.candidate_ips {
                        if !peer.candidate_ips.contains(&cip) {
                            peer.candidate_ips.push(cip);
                        }
                    }
                    changed
                };

                // Build ordered routable probe IPs: primary IP first, then routable IPv4, then routable global IPv6 (skipping fe80::)
                let mut probe_ips: Vec<String> = Vec::new();
                if mesh_core::NetworkResolver::is_routable_http_ip(&peer.ip) {
                    probe_ips.push(peer.ip.clone());
                }
                for cand_ip in &peer.candidate_ips {
                    if !cand_ip.contains(':')
                        && mesh_core::NetworkResolver::is_routable_http_ip(cand_ip)
                        && !probe_ips.contains(cand_ip)
                    {
                        probe_ips.push(cand_ip.clone());
                    }
                }
                for cand_ip in &peer.candidate_ips {
                    if cand_ip.contains(':')
                        && mesh_core::NetworkResolver::is_routable_http_ip(cand_ip)
                        && !probe_ips.contains(cand_ip)
                    {
                        probe_ips.push(cand_ip.clone());
                    }
                }

                for probe_ip in probe_ips {
                    let host_str = if probe_ip.contains(':') && !probe_ip.starts_with('[') {
                        format!("[{}]", probe_ip)
                    } else {
                        probe_ip.clone()
                    };
                    let url = format!("http://{}:{}{}", host_str, peer.port, probe_endpoint);
                    let mut attempt = client.get(&url).send().await;
                    if attempt.is_err() && !probe_ip.contains(':') {
                        if let Some(ref bound_client) = wired_bound_client {
                            attempt = bound_client.get(&url).send().await;
                        }
                    }
                    match attempt {
                        Ok(resp) if resp.status().is_success() => {
                            if needs_full_sync {
                                if let Ok(api_res) = resp.json::<mesh_protocol::rest::ApiResponse<mesh_protocol::capability::NodeInfo>>().await {
                                    if let Some(ni) = api_res.data {
                                        if apply_hydrated_node(&mut peer, ni, &state_peer_prober.peers) {
                                            identity_changed = true;
                                        }
                                    }
                                }
                            }
                            if probe_ip != peer.ip {
                                tracing::info!(
                                    "Peer [{}] multi-path resolved: seamlessly switched from {} to active {}",
                                    peer.name,
                                    peer.ip,
                                    probe_ip
                                );
                                peer.ip = probe_ip;
                            }
                            reachable = true;
                            break;
                        }
                        Ok(resp) => {
                            if first_probe_error.is_none() {
                                first_probe_error = Some(format!("{} -> HTTP {}", url, resp.status()));
                            }
                        }
                        Err(e) => {
                            if first_probe_error.is_none() {
                                first_probe_error = Some(format!("{} -> {}", url, format_reqwest_err(&e)));
                            }
                        }
                    }
                }

                if reachable {
                    any_online_peer = true;
                    peer.last_seen_unix_ms = chrono::Utc::now().timestamp_millis();
                    state_peer_prober.peers.upsert_peer(peer.clone());
                    if needs_hydrate || was_offline || identity_changed {
                        let _ = state_peer_prober
                            .ws_sender
                            .send(mesh_protocol::ws::WsServerMessage::PeerDiscovered(peer.clone()));
                        routes::peers::send_reciprocal_announce(
                            peer.ip.clone(),
                            peer.port,
                            local_ip.clone(),
                            local_port,
                            local_candidates.clone(),
                        );
                    }
                } else {
                    // 仅当该节点在最近 5 分钟内曾在线、但现在突然失联时，才判定为潜在 IP 漂移失联节点并触发子网嗅探自愈
                    // 超过 5 分钟的历史离线节点属于常规离线状态（如关机/下班/历史测试节点），绝不能高频触发全网风暴扫描
                    let was_recently_active = (now - peer.last_seen_unix_ms) < 5 * 60 * 1000;
                    if let Some(err_msg) = first_probe_error {
                        if was_recently_active {
                            tracing::warn!("[LAN_INTERACTION] Probe failed for recently active peer [{}]: {}", peer.name, err_msg);
                        } else {
                            tracing::debug!("[LAN_INTERACTION] Probe failed for offline peer [{}]: {}", peer.name, err_msg);
                        }
                    }
                    if was_recently_active {
                        has_unreachable_known_peers = true;
                    }
                }
            }

            // 3. 若存在近期在线但当前在原 IP 上离线的对端节点，或当前无任何在线节点（兜底路由器拦截组播的场景），且距上次扫描超过 60 秒，自动触发 C 段扫描
            if (has_unreachable_known_peers || !any_online_peer) && last_subnet_scan.elapsed() >= std::time::Duration::from_secs(60) {
                last_subnet_scan = std::time::Instant::now();
                client = build_probe_client();
                if !any_online_peer && last_mdns_refresh.elapsed() >= std::time::Duration::from_secs(300) {
                    last_mdns_refresh = std::time::Instant::now();
                    let peers_reg = state_peer_prober.peers.clone();
                    let ni_clone = local_ni.clone();
                    tokio::task::spawn_blocking(move || {
                        if let Err(e) = peers_reg.restart_mdns(&ni_clone) {
                            tracing::warn!("[LAN_INTERACTION] Periodic mDNS refresh failed: {}", e);
                        }
                    });
                }
                tracing::info!("[LAN_INTERACTION] Triggering automatic subnet discovery sweep (unreachable_known={}, any_online={})...", has_unreachable_known_peers, any_online_peer);
                let sp_clone = state_peer_prober.clone();
                tokio::spawn(async move {
                    let _ = routes::peers::scan_local_subnet(&sp_clone).await;
                });
            }

            // 4. 定时每 30 秒执行一次局域网 WebDAV 外部挂载探活，及时感知局域网设备在线/离线状态
            if last_mount_probe.elapsed() >= std::time::Duration::from_secs(30) {
                last_mount_probe = std::time::Instant::now();
                let sp_clone = state_peer_prober.clone();
                tokio::spawn(async move {
                    routes::mounts::probe_active_mounts(&sp_clone).await;
                });
            }
        }
    });

    // 启动「单队列 + 多并发 Worker 池」缩略图引擎（空闲 Worker 自动从唯一队列取任务，根据 CPU 核心动态适配并发数）
    // 给后台 Feeder 分配专属的内容库 SQLite Reader 连接，绝不与前端 HTTP 实时请求（state_arc.read_conn）抢锁争用
    let feeder_read_conn = match MeshDatabase::open_content_reader(&content_db_path) {
        Ok(c) => Arc::new(Mutex::new(c)),
        Err(_) => state_arc.content_read_conn.clone(),
    };
    let worker_count = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .saturating_sub(2)
        .clamp(4, 8);
    thumbnail_generator.start_worker_pool(state_arc.content_conn.clone(), feeder_read_conn, worker_count);

    // 启动实时文件系统监听（毫秒级注册，零冷启动全盘扫描；新增/变更文档实时增量投递至知识库队列）
    if !initial_shares.is_empty() {
        let kb_watch_ref = state_arc.kb_worker.get().cloned();
        let on_file_indexed: Option<Arc<dyn Fn(PathBuf) + Send + Sync>> = kb_watch_ref.map(|kb| {
            Arc::new(move |p: PathBuf| {
                kb.enqueue_file(p);
            }) as Arc<dyn Fn(PathBuf) + Send + Sync>
        });
        if let Ok(mut watcher) = MeshWatcher::new_with_callback(
            state_arc.content_conn.clone(),
            Some((*thumbnail_generator).clone()),
            on_file_indexed,
        ) {
            for share in &initial_shares {
                let _ = watcher.watch_dir(share);
            }
            Box::leak(Box::new(watcher));
        }
    }

    // 启动分布式算力任务租约看门狗 (Watchdog: 定期检查租约超时并回滚为 pending)
    {
        let conn_watchdog = state_arc.conn.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(5));
            loop {
                interval.tick().await;
                if let Ok(guard) = conn_watchdog.lock() {
                    let _ = MeshDatabase::watchdog_rollback_expired_tasks(&guard);
                }
            }
        });
    }

    // Build Axum application
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any)
        .expose_headers([axum::http::HeaderName::from_static("mcp-session-id")]);

    let api_router = routes::create_api_router(state_arc.clone());
    let app = Router::new()
        .merge(api_router)
        .fallback(static_handler)
        .layer(DefaultBodyLimit::disable())
        .layer(cors)
        .layer(TraceLayer::new_for_http())
        .layer(axum::middleware::from_fn_with_state(
            state_arc.clone(),
            lan_interaction_middleware,
        ));

    info!("LanMesh Web & API server running at http://127.0.0.1:{}", actual_port);
    info!("Embedded Web Console available at http://127.0.0.1:{}", actual_port);

    let mut shutdown_rx = state_arc.shutdown_tx.subscribe();
    let shutdown_signal_tx = state_arc.shutdown_tx.clone();
    if let Some(tx) = ready_tx {
        let _ = tx.send(EmbeddedDaemonHandle {
            port: actual_port,
            shutdown_tx: shutdown_signal_tx.clone(),
        });
    }
    if !args.embedded {
        tokio::spawn(async move {
            #[cfg(windows)]
            {
                let mut ctrl_close = tokio::signal::windows::ctrl_close().ok();
                let mut ctrl_shutdown = tokio::signal::windows::ctrl_shutdown().ok();
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {
                        info!("Received shutdown signal (Ctrl+C), preparing graceful exit...");
                    }
                    _ = async {
                        if let Some(ref mut c) = ctrl_close {
                            c.recv().await;
                        } else {
                            std::future::pending::<()>().await;
                        }
                    } => {
                        info!("Received console close event (CTRL_CLOSE), preparing graceful exit...");
                    }
                    _ = async {
                        if let Some(ref mut s) = ctrl_shutdown {
                            s.recv().await;
                        } else {
                            std::future::pending::<()>().await;
                        }
                    } => {
                        info!("Received system shutdown event, preparing graceful exit...");
                    }
                }
            }
            #[cfg(not(windows))]
            {
                let _ = tokio::signal::ctrl_c().await;
                info!("Received shutdown signal (Ctrl+C), preparing graceful exit...");
            }
            let _ = shutdown_signal_tx.send(());
        });
    }

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        let _ = shutdown_rx.recv().await;
    })
        .await?;

    let shutdown_node_info = state_arc.config.lock().unwrap().to_node_info();
    state_arc.peers.shutdown_mdns(&shutdown_node_info);

    info!("LanMesh Daemon exited cleanly.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use serde_json::json;
    use tower::ServiceExt;

    #[tokio::test]
    async fn test_file_write_permissions_and_interception() {
        let temp_dir = std::env::temp_dir().join(format!("mesh_test_{}", uuid::Uuid::new_v4()));
        let _ = std::fs::create_dir_all(&temp_dir);
        let temp_dir_str = temp_dir.to_string_lossy().to_string();

        let conn = Arc::new(Mutex::new(MeshDatabase::open_in_memory().unwrap()));
        // Add temp_dir as shared directory
        {
            let c = conn.lock().unwrap();
            MeshDatabase::add_shared_directory(&c, &temp_dir_str, "test_share").unwrap();
        }

        let config = MeshConfig {
            shared_directories: vec![temp_dir_str.clone()],
            ..Default::default()
        };
        let peers = PeerRegistry::new();
        let (clip, _) = MeshClipboard::new();
        let clipboard = Arc::new(clip);
        let thumbnails = Arc::new(ThumbnailGenerator::new(&temp_dir));
        let (state, _) = DaemonState::new(config, conn.clone(), peers, clipboard, thumbnails);
        let state_arc = Arc::new(state);

        let app = routes::create_api_router(state_arc);

        // 1. Direct write with default permissions (allowed)
        let write_req = Request::builder()
            .method("POST")
            .uri("/api/v1/files/write")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "file_name": "hello.txt",
                    "content_text": "Hello, LanMesh!",
                    "target_dir": temp_dir_str
                })
                .to_string(),
            ))
            .unwrap();

        let resp = app.clone().oneshot(write_req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(temp_dir.join("hello.txt").exists());

        // 2. Change permission to readonly
        let perm_req = Request::builder()
            .method("POST")
            .uri("/api/v1/files/shares/permissions")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "path": temp_dir_str,
                    "is_writable": false,
                    "write_mode": "readonly",
                    "allowed_macs": []
                })
                .to_string(),
            ))
            .unwrap();

        let perm_resp = app.clone().oneshot(perm_req).await.unwrap();
        assert_eq!(perm_resp.status(), StatusCode::OK);

        // 3. Direct write to readonly share -> Forbidden 403
        let write_ro_req = Request::builder()
            .method("POST")
            .uri("/api/v1/files/write")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "file_name": "denied.txt",
                    "content_text": "Should not write",
                    "target_dir": temp_dir_str
                })
                .to_string(),
            ))
            .unwrap();

        let resp_ro = app.clone().oneshot(write_ro_req).await.unwrap();
        assert_eq!(resp_ro.status(), StatusCode::FORBIDDEN);
        assert!(!temp_dir.join("denied.txt").exists());

        // 4. Change permission to whitelist
        let allowed_mac = "AA:BB:CC:DD:EE:FF";
        let wl_perm_req = Request::builder()
            .method("POST")
            .uri("/api/v1/files/shares/permissions")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "path": temp_dir_str,
                    "is_writable": true,
                    "write_mode": "whitelist",
                    "allowed_macs": [allowed_mac]
                })
                .to_string(),
            ))
            .unwrap();
        let _ = app.clone().oneshot(wl_perm_req).await.unwrap();

        // 4a. Write with wrong MAC -> 403
        let write_wl_denied = Request::builder()
            .method("POST")
            .uri("/api/v1/files/write")
            .header(header::CONTENT_TYPE, "application/json")
            .header("X-Client-MAC", "11:22:33:44:55:66")
            .body(Body::from(
                json!({
                    "file_name": "wl_denied.txt",
                    "content_text": "Bad MAC",
                    "target_dir": temp_dir_str
                })
                .to_string(),
            ))
            .unwrap();
        let resp_wl_denied = app.clone().oneshot(write_wl_denied).await.unwrap();
        assert_eq!(resp_wl_denied.status(), StatusCode::FORBIDDEN);

        // 4b. Write with allowed MAC -> 200 OK
        let write_wl_ok = Request::builder()
            .method("POST")
            .uri("/api/v1/files/write")
            .header(header::CONTENT_TYPE, "application/json")
            .header("X-Client-MAC", allowed_mac)
            .body(Body::from(
                json!({
                    "file_name": "wl_success.txt",
                    "content_text": "Good MAC",
                    "target_dir": temp_dir_str
                })
                .to_string(),
            ))
            .unwrap();
        let resp_wl_ok = app.clone().oneshot(write_wl_ok).await.unwrap();
        assert_eq!(resp_wl_ok.status(), StatusCode::OK);
        assert!(temp_dir.join("wl_success.txt").exists());

        // 5. Test 10MB chunked upload pipeline
        let init_req = Request::builder()
            .method("POST")
            .uri("/api/v1/files/upload/init")
            .header(header::CONTENT_TYPE, "application/json")
            .header("X-Client-MAC", allowed_mac)
            .body(Body::from(
                json!({
                    "file_name": "chunked_test.bin",
                    "total_size": 25,
                    "total_chunks": 2,
                    "chunk_size": 20,
                    "target_dir": temp_dir_str,
                    "client_name": "TestSender"
                })
                .to_string(),
            ))
            .unwrap();
        let init_resp = app.clone().oneshot(init_req).await.unwrap();
        assert_eq!(init_resp.status(), StatusCode::OK);
        let init_body = axum::body::to_bytes(init_resp.into_body(), 1024 * 64).await.unwrap();
        let init_json: serde_json::Value = serde_json::from_slice(&init_body).unwrap();
        let transfer_id = init_json["data"]["transfer_id"].as_str().unwrap().to_string();

        // 5b. Upload chunk 1 (20 bytes)
        let chunk1_data = vec![0x41u8; 20];
        let chunk1_req = Request::builder()
            .method("POST")
            .uri("/api/v1/files/upload/chunk")
            .header("X-Transfer-ID", &transfer_id)
            .header("X-Chunk-Index", "0")
            .header("X-Chunk-Offset", "0")
            .body(Body::from(chunk1_data))
            .unwrap();
        let chunk1_resp = app.clone().oneshot(chunk1_req).await.unwrap();
        assert_eq!(chunk1_resp.status(), StatusCode::OK);

        // 5c. Upload chunk 2 (5 bytes)
        let chunk2_data = vec![0x42u8; 5];
        let chunk2_req = Request::builder()
            .method("POST")
            .uri("/api/v1/files/upload/chunk")
            .header("X-Transfer-ID", &transfer_id)
            .header("X-Chunk-Index", "1")
            .header("X-Chunk-Offset", "20")
            .body(Body::from(chunk2_data))
            .unwrap();
        let chunk2_resp = app.clone().oneshot(chunk2_req).await.unwrap();
        assert_eq!(chunk2_resp.status(), StatusCode::OK);

        // 5d. Finish upload
        let finish_req = Request::builder()
            .method("POST")
            .uri("/api/v1/files/upload/finish")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "transfer_id": transfer_id
                })
                .to_string(),
            ))
            .unwrap();
        let finish_resp = app.clone().oneshot(finish_req).await.unwrap();
        assert_eq!(finish_resp.status(), StatusCode::OK);

        let final_file = temp_dir.join("chunked_test.bin");
        assert!(final_file.exists());
        assert_eq!(std::fs::metadata(&final_file).unwrap().len(), 25);

        // 5e. Verify transfer history was recorded in SQLite
        let history_req = Request::builder()
            .method("GET")
            .uri("/api/v1/transfers/history?limit=10")
            .body(Body::empty())
            .unwrap();
        let history_resp = app.clone().oneshot(history_req).await.unwrap();
        assert_eq!(history_resp.status(), StatusCode::OK);
        let history_body = axum::body::to_bytes(history_resp.into_body(), 1024 * 64).await.unwrap();
        let history_json: serde_json::Value = serde_json::from_slice(&history_body).unwrap();
        assert!(history_json["data"].as_array().unwrap().len() >= 1);

        // 6. Test Breakpoint Resumption (断点续传)
        // 6a. Init upload for a 30-byte file (chunk_size: 10)
        let resume_init1 = Request::builder()
            .method("POST")
            .uri("/api/v1/files/upload/init")
            .header(header::CONTENT_TYPE, "application/json")
            .header("X-Client-MAC", allowed_mac)
            .body(Body::from(
                json!({
                    "file_name": "resume_test.bin",
                    "total_size": 30,
                    "total_chunks": 3,
                    "chunk_size": 10,
                    "target_dir": temp_dir_str,
                    "client_name": "Resumer"
                })
                .to_string(),
            ))
            .unwrap();
        let r_resp1 = app.clone().oneshot(resume_init1).await.unwrap();
        assert_eq!(r_resp1.status(), StatusCode::OK);
        let r_body1 = axum::body::to_bytes(r_resp1.into_body(), 1024 * 64).await.unwrap();
        let r_json1: serde_json::Value = serde_json::from_slice(&r_body1).unwrap();
        let r_tid1 = r_json1["data"]["transfer_id"].as_str().unwrap().to_string();
        assert_eq!(r_json1["data"]["resumed_offset"].as_u64().unwrap(), 0);

        // 6b. Upload chunk 0 only (10 bytes), then simulate network disconnect (no finish)
        let r_chunk0 = Request::builder()
            .method("POST")
            .uri("/api/v1/files/upload/chunk")
            .header("X-Transfer-ID", &r_tid1)
            .header("X-Chunk-Index", "0")
            .header("X-Chunk-Offset", "0")
            .body(Body::from(vec![0x31u8; 10]))
            .unwrap();
        let r_c0_resp = app.clone().oneshot(r_chunk0).await.unwrap();
        assert_eq!(r_c0_resp.status(), StatusCode::OK);

        // 6c. Client reconnects and calls upload/init again with the same file
        let resume_init2 = Request::builder()
            .method("POST")
            .uri("/api/v1/files/upload/init")
            .header(header::CONTENT_TYPE, "application/json")
            .header("X-Client-MAC", allowed_mac)
            .body(Body::from(
                json!({
                    "file_name": "resume_test.bin",
                    "total_size": 30,
                    "total_chunks": 3,
                    "chunk_size": 10,
                    "target_dir": temp_dir_str,
                    "client_name": "Resumer"
                })
                .to_string(),
            ))
            .unwrap();
        let r_resp2 = app.clone().oneshot(resume_init2).await.unwrap();
        assert_eq!(r_resp2.status(), StatusCode::OK);
        let r_body2 = axum::body::to_bytes(r_resp2.into_body(), 1024 * 64).await.unwrap();
        let r_json2: serde_json::Value = serde_json::from_slice(&r_body2).unwrap();
        let r_tid2 = r_json2["data"]["transfer_id"].as_str().unwrap().to_string();
        // 关键断言：接收端感知到临时分片，准确返回已接收 offset 为 10 字节！
        assert_eq!(r_json2["data"]["resumed_offset"].as_u64().unwrap(), 10);

        // 6d. Client skips chunk 0 and uploads chunk 1 (offset 10) and chunk 2 (offset 20)
        let r_chunk1 = Request::builder()
            .method("POST")
            .uri("/api/v1/files/upload/chunk")
            .header("X-Transfer-ID", &r_tid2)
            .header("X-Chunk-Index", "1")
            .header("X-Chunk-Offset", "10")
            .body(Body::from(vec![0x32u8; 10]))
            .unwrap();
        assert_eq!(app.clone().oneshot(r_chunk1).await.unwrap().status(), StatusCode::OK);

        let r_chunk2 = Request::builder()
            .method("POST")
            .uri("/api/v1/files/upload/chunk")
            .header("X-Transfer-ID", &r_tid2)
            .header("X-Chunk-Index", "2")
            .header("X-Chunk-Offset", "20")
            .body(Body::from(vec![0x33u8; 10]))
            .unwrap();
        assert_eq!(app.clone().oneshot(r_chunk2).await.unwrap().status(), StatusCode::OK);

        // 6e. Finish resume upload
        let r_finish = Request::builder()
            .method("POST")
            .uri("/api/v1/files/upload/finish")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({ "transfer_id": r_tid2 }).to_string()))
            .unwrap();
        assert_eq!(app.clone().oneshot(r_finish).await.unwrap().status(), StatusCode::OK);

        let final_resumed = temp_dir.join("resume_test.bin");
        assert!(final_resumed.exists());
        assert_eq!(std::fs::metadata(&final_resumed).unwrap().len(), 30);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_is_static_asset_path() {
        assert!(is_static_asset_path("assets/index-Dmz2TfE8.js"));
        assert!(is_static_asset_path("assets/index-DYlfq8aU.css"));
        assert!(is_static_asset_path("assets/worker.wasm"));
        assert!(is_static_asset_path("icons/Icon-192.png"));
        assert!(is_static_asset_path("favicon.ico"));
        assert!(!is_static_asset_path("index.html"));
        assert!(!is_static_asset_path("mobile"));
        assert!(!is_static_asset_path("share/abc123"));
    }

    #[tokio::test]
    async fn test_static_asset_missing_returns_404_not_html() {
        let resp = static_handler(Uri::from_static("/assets/nonexistent-module-check.js")).await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        let ct = resp
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(!ct.contains("text/html"));
    }
}
