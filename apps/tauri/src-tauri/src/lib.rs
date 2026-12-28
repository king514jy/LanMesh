mod boot_autostart;
mod mini_hotkey;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

static IS_APP_EXITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

struct EmbeddedDaemonRuntime {
    port: u16,
    shutdown_tx: tokio::sync::broadcast::Sender<()>,
    finished: Arc<std::sync::atomic::AtomicBool>,
}

static EMBEDDED_DAEMON: OnceLock<Mutex<Option<EmbeddedDaemonRuntime>>> = OnceLock::new();
use tauri::{
    menu::{MenuBuilder, MenuItemBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter, LogicalPosition, LogicalSize, Manager, WindowEvent,
};

pub struct WindowStateManager {
    pub mode: Mutex<String>, // "main" or "mini_player"
    pub main_x: Mutex<Option<f64>>,
    pub main_y: Mutex<Option<f64>>,
    pub main_w: Mutex<Option<f64>>,
    pub main_h: Mutex<Option<f64>>,
    pub main_maximized: Mutex<bool>,
    pub tray_click_action: Mutex<String>, // "mini" or "main"
    pub drag_sensing_enabled: std::sync::atomic::AtomicBool,
    pub is_mini_expanded: std::sync::atomic::AtomicBool,
    pub staged_dropped_paths: Mutex<Vec<String>>,
    /// 独立教程窗口首次创建时携带的目标标签页与章节（窗口前端启动后一次性领取）
    pub pending_guide: Mutex<Option<GuideRequestPayload>>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GuideRequestPayload {
    pub tab: String,
    pub section_id: Option<String>,
}

impl Default for WindowStateManager {
    fn default() -> Self {
        Self {
            mode: Mutex::new("main".to_string()),
            main_x: Mutex::new(None),
            main_y: Mutex::new(None),
            main_w: Mutex::new(None),
            main_h: Mutex::new(None),
            main_maximized: Mutex::new(false),
            tray_click_action: Mutex::new("main".to_string()),
            drag_sensing_enabled: std::sync::atomic::AtomicBool::new(true),
            is_mini_expanded: std::sync::atomic::AtomicBool::new(false),
            staged_dropped_paths: Mutex::new(Vec::new()),
            pending_guide: Mutex::new(None),
        }
    }
}

fn is_local_port_open(port: u16) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(120)).is_ok()
}

pub fn resolve_daemon_port() -> u16 {
    if let Some(cell) = EMBEDDED_DAEMON.get() {
        if let Ok(guard) = cell.lock() {
            if let Some(ref rt) = *guard {
                return rt.port;
            }
        }
    }
    let mut candidates = Vec::new();

    // 1. 系统本地 AppData / LanMesh 目录（Windows & Linux 标准路径）
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        candidates.push(PathBuf::from(local_app_data).join("LanMesh").join("daemon.port"));
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        candidates.push(PathBuf::from(&home).join(".lanmesh").join("daemon.port"));
        candidates.push(PathBuf::from(&home).join("AppData").join("Local").join("LanMesh").join("daemon.port"));
    }
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(PathBuf::from(&home).join(".lanmesh").join("daemon.port"));
        candidates.push(PathBuf::from(&home).join("Library").join("Application Support").join("LanMesh").join("daemon.port"));
    }

    // 2. 工作空间与执行程序相对路径
    let current_exe = std::env::current_exe().unwrap_or_default();
    let exe_dir = current_exe.parent().unwrap_or_else(|| Path::new(""));
    candidates.extend(vec![
        PathBuf::from("data/daemon.port"),
        PathBuf::from("../data/daemon.port"),
        PathBuf::from("../../data/daemon.port"),
        PathBuf::from("../../../data/daemon.port"),
        exe_dir.join("data/daemon.port"),
        exe_dir.join("../data/daemon.port"),
        exe_dir.join("../../data/daemon.port"),
        exe_dir.join("../../../data/daemon.port"),
    ]);

    // 收集去重后的候选端口（避免 Windows 上 LOCALAPPDATA 与 USERPROFILE 重复探测同一死端口）
    let mut seen_ports = Vec::new();
    for c in &candidates {
        if c.exists() {
            if let Ok(content) = std::fs::read_to_string(c) {
                if let Ok(port) = content.trim().parse::<u16>() {
                    if !seen_ports.contains(&port) {
                        seen_ports.push(port);
                    }
                }
            }
        }
    }

    for &port in &seen_ports {
        if is_local_port_open(port) {
            return port;
        }
    }

    // 兜底：若文件存在但端口暂未就绪，先返回记录的第一个端口
    if let Some(&first_port) = seen_ports.first() {
        return first_port;
    }

    // 兜底返回 lan-mesh-daemon 默认端口 16850
    16850
}

fn resolve_embedded_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
            let p = PathBuf::from(local_app_data).join("LanMesh");
            let _ = std::fs::create_dir_all(&p);
            return Some(p);
        }
    }
    if Path::new("data").exists() {
        return Some(PathBuf::from("data"));
    }
    None
}

fn start_embedded_daemon() {
    let cell = EMBEDDED_DAEMON.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cell.lock() {
        if let Some(ref rt) = *guard {
            if !rt.finished.load(std::sync::atomic::Ordering::SeqCst) {
                return;
            }
        }
    }

    let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<mesh_daemon::EmbeddedDaemonHandle>();
    let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let finished_clone = finished.clone();
    let data_dir = resolve_embedded_data_dir();

    std::thread::Builder::new()
        .name("lanmesh-daemon".to_string())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    log::error!("Failed to create Tokio runtime for embedded daemon: {}", e);
                    finished_clone.store(true, std::sync::atomic::Ordering::SeqCst);
                    return;
                }
            };

            let opts = mesh_daemon::DaemonOptions {
                data_dir,
                embedded: true,
                ..Default::default()
            };

            if let Err(e) = rt.block_on(mesh_daemon::run_daemon(opts, Some(ready_tx))) {
                log::error!("Embedded daemon exited with error: {}", e);
            }
            finished_clone.store(true, std::sync::atomic::Ordering::SeqCst);
        })
        .expect("failed to spawn embedded daemon thread");

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    let mut ready_rx = ready_rx;
    loop {
        match ready_rx.try_recv() {
            Ok(handle) => {
                log::info!("Embedded daemon ready on port {}", handle.port);
                if let Ok(mut guard) = cell.lock() {
                    *guard = Some(EmbeddedDaemonRuntime {
                        port: handle.port,
                        shutdown_tx: handle.shutdown_tx,
                        finished,
                    });
                }
                break;
            }
            Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
                log::error!("Embedded daemon channel closed before ready");
                break;
            }
            Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {
                if std::time::Instant::now() >= deadline {
                    log::error!("Timed out waiting for embedded daemon readiness");
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
    }
}

fn trigger_embedded_daemon_shutdown() {
    let runtime_opt = EMBEDDED_DAEMON.get().and_then(|cell| {
        cell.lock().ok().and_then(|guard| {
            guard.as_ref().map(|rt| (rt.shutdown_tx.clone(), rt.finished.clone()))
        })
    });

    if let Some((shutdown_tx, finished)) = runtime_opt {
        if finished.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        let _ = shutdown_tx.send(());
        for _ in 0..16 {
            if finished.load(std::sync::atomic::Ordering::SeqCst) {
                log::info!("Embedded daemon exited cleanly.");
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        log::warn!("Embedded daemon did not finish within 800ms shutdown window.");
    }
}

pub fn shutdown_daemon_and_exit(app: tauri::AppHandle) {
    IS_APP_EXITING.store(true, std::sync::atomic::Ordering::SeqCst);
    log::info!("Shutting down embedded daemon before exiting...");
    trigger_embedded_daemon_shutdown();
    app.exit(0);
}

pub fn show_mini_window_inner(app: &tauri::AppHandle) {
    let state = app.state::<WindowStateManager>();
    state.is_mini_expanded.store(true, std::sync::atomic::Ordering::Relaxed);

    if let Some(window) = app.get_webview_window("mini") {
        const MINI_W: f64 = 400.0;
        const MINI_H: f64 = 600.0;
        let mini_size = LogicalSize::new(MINI_W, MINI_H);

        let _ = window.set_always_on_top(false);
        let _ = window.set_skip_taskbar(false);
        #[cfg(target_os = "macos")]
        let _ = window.set_visible_on_all_workspaces(false);
        let _ = window.set_shadow(true);
        let _ = window.set_resizable(false);
        let _ = window.set_min_size(Some(tauri::Size::Logical(mini_size)));
        let _ = window.set_max_size(Some(tauri::Size::Logical(mini_size)));
        let _ = window.set_size(tauri::Size::Logical(mini_size));

        let monitor_opt = window
            .primary_monitor()
            .ok()
            .flatten()
            .or_else(|| window.current_monitor().ok().flatten());

        if let Some(monitor) = monitor_opt {
            let scale = monitor.scale_factor();
            let size = monitor.size();
            let pos = monitor.position();
            let screen_w = (size.width as f64) / scale;
            let screen_h = (size.height as f64) / scale;
            let origin_x = (pos.x as f64) / scale;
            let origin_y = (pos.y as f64) / scale;

            let target_x = origin_x + screen_w - MINI_W - 16.0;
            let target_y = origin_y + screen_h - MINI_H - 64.0;
            let _ = window.set_position(tauri::Position::Logical(LogicalPosition::new(target_x, target_y)));
        }

        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        let _ = app.emit("capsule-mode", "expanded");
    }
}

pub fn show_capsule_window_inner(app: &tauri::AppHandle) {
    let state = app.state::<WindowStateManager>();
    if let Some(window) = app.get_webview_window("mini") {
        let is_visible = window.is_visible().unwrap_or(false);
        // 关键防护 1：只有当小窗【当前真实可见】且【处于 400x600 展开状态】时，才避让不变成胶囊
        if is_visible && state.is_mini_expanded.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }

        // 关键防护 2：若小窗当前已经隐藏关闭，哪怕之前是展开状态，既然关闭了就必须重置标志，允许下次拖拽唤醒胶囊
        if !is_visible {
            state.is_mini_expanded.store(false, std::sync::atomic::Ordering::Relaxed);
        }

        const CAPSULE_W: f64 = 280.0;
        const CAPSULE_H: f64 = 72.0;
        let capsule_size = LogicalSize::new(CAPSULE_W, CAPSULE_H);

        let _ = window.set_always_on_top(true);
        let _ = window.set_skip_taskbar(true);
        #[cfg(target_os = "macos")]
        let _ = window.set_visible_on_all_workspaces(true);
        let _ = window.set_shadow(false);
        let _ = window.set_resizable(false);
        let _ = window.set_min_size(Some(tauri::Size::Logical(capsule_size)));
        let _ = window.set_max_size(Some(tauri::Size::Logical(capsule_size)));
        let _ = window.set_size(tauri::Size::Logical(capsule_size));

        let monitor_opt = window
            .current_monitor()
            .ok()
            .flatten()
            .or_else(|| window.primary_monitor().ok().flatten());

        if let Some(monitor) = monitor_opt {
            let scale = monitor.scale_factor();
            let size = monitor.size();
            let pos = monitor.position();
            let screen_w = (size.width as f64) / scale;
            let screen_h = (size.height as f64) / scale;
            let origin_x = (pos.x as f64) / scale;
            let origin_y = (pos.y as f64) / scale;

            // 任务栏通常 48px，额外垫高 48px（合计 96px）彻底避开任务栏和输入法悬浮条
            let target_x = origin_x + screen_w - CAPSULE_W - 24.0;
            let target_y = origin_y + screen_h - CAPSULE_H - 96.0;
            let _ = window.set_position(tauri::Position::Logical(LogicalPosition::new(target_x, target_y)));
        }

        let _ = window.show();
        let _ = app.emit("capsule-mode", "capsule");
    }
}

pub fn close_mini_window_inner(app: &tauri::AppHandle) {
    let state = app.state::<WindowStateManager>();
    state.is_mini_expanded.store(false, std::sync::atomic::Ordering::Relaxed);
    if let Some(window) = app.get_webview_window("mini") {
        let _ = window.hide();
        let _ = app.emit("capsule-mode", "hidden");
    }
    #[cfg(target_os = "macos")]
    sync_macos_dock_visibility(app, None);
}

pub fn expand_mini_window_inner(app: &tauri::AppHandle) {
    show_mini_window_inner(app);
}

pub fn hide_capsule_window_inner(app: &tauri::AppHandle) {
    let state = app.state::<WindowStateManager>();
    if !state.is_mini_expanded.load(std::sync::atomic::Ordering::Relaxed) {
        if let Some(window) = app.get_webview_window("mini") {
            let _ = window.hide();
            let _ = app.emit("capsule-mode", "hidden");
        }
    }
}

pub fn toggle_mini_window_inner(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("mini") {
        let is_visible = window.is_visible().unwrap_or(false);
        let is_minimized = window.is_minimized().unwrap_or(false);
        if is_visible && !is_minimized {
            close_mini_window_inner(app);
        } else {
            show_mini_window_inner(app);
        }
    }
}

#[cfg(target_os = "macos")]
fn build_macos_template_tray_icon(src: &tauri::image::Image<'_>) -> tauri::image::Image<'static> {
    let width = src.width();
    let height = src.height();
    let src_rgba = src.rgba();
    let mut out = Vec::with_capacity(src_rgba.len());
    for px in src_rgba.chunks_exact(4) {
        let whiteness = px[0].min(px[1]).min(px[2]) as u32;
        let new_a = ((px[3] as u32) * (255 - whiteness) / 255) as u8;
        out.extend_from_slice(&[0, 0, 0, new_a]);
    }
    tauri::image::Image::new_owned(out, width, height)
}

#[cfg(target_os = "macos")]
fn set_macos_dock_visible(app: &tauri::AppHandle, visible: bool) {
    let policy = if visible {
        tauri::ActivationPolicy::Regular
    } else {
        tauri::ActivationPolicy::Accessory
    };
    let _ = app.set_activation_policy(policy);
}

#[cfg(target_os = "macos")]
fn sync_macos_dock_visibility(app: &tauri::AppHandle, excluding_label: Option<&str>) {
    let has_visible_dock_window = app.webview_windows().iter().any(|(label, w)| {
        if excluding_label == Some(label.as_str()) {
            return false;
        }
        let is_dock_eligible =
            label == "main" || label == "guide" || label.starts_with("plugin__");
        is_dock_eligible && w.is_visible().unwrap_or(false)
    });
    set_macos_dock_visible(app, has_visible_dock_window);
}

pub fn show_main_window_inner(app: &tauri::AppHandle) {
    #[cfg(target_os = "macos")]
    set_macos_dock_visible(app, true);

    let state = app.state::<WindowStateManager>();
    let mut mode_lock = state.mode.lock().unwrap();

    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_shadow(true);
        let _ = window.set_always_on_top(false);
        let _ = window.set_skip_taskbar(false);
        let _ = window.set_max_size::<tauri::Size>(None);
        let _ = window.set_min_size(Some(tauri::Size::Logical(LogicalSize::new(960.0, 640.0))));
        let _ = window.set_resizable(true);

        if *mode_lock == "mini_player" {
            let saved_w = *state.main_w.lock().unwrap();
            let saved_h = *state.main_h.lock().unwrap();
            let was_max = *state.main_maximized.lock().unwrap();

            let target_w = saved_w.unwrap_or(1180.0).max(960.0);
            let target_h = saved_h.unwrap_or(780.0).max(640.0);
            let _ = window.set_size(tauri::Size::Logical(LogicalSize::new(target_w, target_h)));

            let saved_x = *state.main_x.lock().unwrap();
            let saved_y = *state.main_y.lock().unwrap();

            if let (Some(x), Some(y)) = (saved_x, saved_y) {
                let _ = window.set_position(tauri::Position::Logical(LogicalPosition::new(x, y)));
            } else {
                let _ = window.center();
            }

            if was_max {
                std::thread::sleep(std::time::Duration::from_millis(50));
                let _ = window.maximize();
            }

            *mode_lock = "main".to_string();
            let _ = app.emit("window-mode-changed", "main");
        }

        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub fn hide_main_window_inner(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
    #[cfg(target_os = "macos")]
    sync_macos_dock_visibility(app, Some("main"));
}

pub fn toggle_main_window_inner(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let is_visible = window.is_visible().unwrap_or(false);
        let is_minimized = window.is_minimized().unwrap_or(false);
        if is_visible && !is_minimized {
            hide_main_window_inner(app);
        } else {
            show_main_window_inner(app);
        }
    }
}

pub fn switch_to_mini_inner(app: &tauri::AppHandle) {
    if let Some(main_window) = app.get_webview_window("main") {
        let _ = main_window.hide();
    }
    #[cfg(target_os = "macos")]
    sync_macos_dock_visibility(app, Some("main"));
    show_mini_window_inner(app);
}

pub fn switch_to_main_inner(app: &tauri::AppHandle) {
    let state = app.state::<WindowStateManager>();
    state.is_mini_expanded.store(false, std::sync::atomic::Ordering::Relaxed);
    if let Some(mini_window) = app.get_webview_window("mini") {
        let _ = mini_window.hide();
        let _ = app.emit("capsule-mode", "hidden");
    }
    show_main_window_inner(app);
}

pub fn switch_to_mini_player_inner(app: &tauri::AppHandle) {
    let state = app.state::<WindowStateManager>();
    let mut mode_lock = state.mode.lock().unwrap();

    if let Some(window) = app.get_webview_window("main") {
        if *mode_lock == "main" {
            let is_max = window.is_maximized().unwrap_or(false);
            *state.main_maximized.lock().unwrap() = is_max;

            if let Ok(pos) = window.outer_position() {
                if let Ok(scale) = window.scale_factor() {
                    let log_pos = pos.to_logical::<f64>(scale);
                    *state.main_x.lock().unwrap() = Some(log_pos.x);
                    *state.main_y.lock().unwrap() = Some(log_pos.y);
                }
            }

            if let Ok(size) = window.inner_size() {
                if let Ok(scale) = window.scale_factor() {
                    let log_size = size.to_logical::<f64>(scale);
                    if !is_max {
                        *state.main_w.lock().unwrap() = Some(log_size.width);
                        *state.main_h.lock().unwrap() = Some(log_size.height);
                    }
                }
            }

            if is_max {
                let _ = window.unmaximize();
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }

        *mode_lock = "mini_player".to_string();

        const PLAYER_W: f64 = 380.0;
        const PLAYER_H: f64 = 42.0;
        let player_size = LogicalSize::new(PLAYER_W, PLAYER_H);

        // 彻底关闭 Windows 11 DWM 原生窗口描边与阴影，避免在任务栏上出现灰框与投影
        let _ = window.set_shadow(false);
        let _ = window.set_resizable(false);
        let _ = window.set_always_on_top(true);
        let _ = window.set_skip_taskbar(true);
        let _ = window.set_min_size(Some(tauri::Size::Logical(player_size)));
        let _ = window.set_max_size(Some(tauri::Size::Logical(player_size)));
        let _ = window.set_size(tauri::Size::Logical(player_size));

        let monitor_opt = window
            .current_monitor()
            .ok()
            .flatten()
            .or_else(|| window.primary_monitor().ok().flatten());

        if let Some(monitor) = monitor_opt {
            let scale = monitor.scale_factor();
            let size = monitor.size();
            let pos = monitor.position();
            let _screen_w = (size.width as f64) / scale;
            let screen_h = (size.height as f64) / scale;
            let origin_x = (pos.x as f64) / scale;
            let origin_y = (pos.y as f64) / scale;

            #[cfg(target_os = "macos")]
            let (target_x, target_y) = (
                origin_x + _screen_w - PLAYER_W - 16.0,
                origin_y + 32.0,
            );

            // Windows / Linux: 高度 42px 略小于 48px 任务栏，左侧留 12px 边距，上下各留 3px 垂直居中叠放在任务栏内部
            #[cfg(not(target_os = "macos"))]
            let (target_x, target_y) = (
                origin_x + 12.0,
                origin_y + screen_h - PLAYER_H - 3.0,
            );

            let _ = window.set_position(tauri::Position::Logical(LogicalPosition::new(target_x, target_y)));
        }

        let _ = window.show();
        let _ = window.set_focus();

        let _ = app.emit("window-mode-changed", "mini_player");
    }
}



#[tauri::command]
fn get_daemon_port() -> u16 {
    resolve_daemon_port()
}

#[tauri::command]
fn get_daemon_endpoint() -> String {
    format!("http://127.0.0.1:{}", resolve_daemon_port())
}

#[tauri::command]
fn get_tray_click_action(state: tauri::State<WindowStateManager>) -> String {
    state.tray_click_action.lock().unwrap().clone()
}

#[tauri::command]
fn set_tray_click_action(state: tauri::State<WindowStateManager>, action: String) {
    *state.tray_click_action.lock().unwrap() = action;
}

#[tauri::command]
fn get_mini_window_hotkey(mgr: tauri::State<mini_hotkey::MiniHotkeyManager>) -> String {
    mgr.get_hotkey()
}

#[tauri::command]
fn set_mini_window_hotkey(
    mgr: tauri::State<mini_hotkey::MiniHotkeyManager>,
    hotkey: String,
) -> Result<String, String> {
    mgr.update_hotkey(&hotkey)
}

#[tauri::command]
fn switch_to_mini(app: tauri::AppHandle) {
    switch_to_mini_inner(&app);
}

#[tauri::command]
fn switch_to_mini_player(app: tauri::AppHandle) {
    switch_to_mini_player_inner(&app);
}

#[tauri::command]
fn switch_to_main(app: tauri::AppHandle) {
    switch_to_main_inner(&app);
}

#[tauri::command]
fn show_mini_window(app: tauri::AppHandle) {
    show_mini_window_inner(&app);
}

#[tauri::command]
fn show_main_window(app: tauri::AppHandle) {
    show_main_window_inner(&app);
}

#[tauri::command]
fn hide_main_window(app: tauri::AppHandle) {
    hide_main_window_inner(&app);
}

#[tauri::command]
fn toggle_mini_window(app: tauri::AppHandle) {
    toggle_mini_window_inner(&app);
}

#[tauri::command]
fn toggle_main_window(app: tauri::AppHandle) {
    toggle_main_window_inner(&app);
}

#[tauri::command]
fn get_drag_sensing_enabled(state: tauri::State<WindowStateManager>) -> bool {
    state.drag_sensing_enabled.load(std::sync::atomic::Ordering::Relaxed)
}

#[tauri::command]
fn set_drag_sensing_enabled(state: tauri::State<WindowStateManager>, enabled: bool) {
    state.drag_sensing_enabled.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

#[tauri::command]
fn show_capsule_window(app: tauri::AppHandle) {
    show_capsule_window_inner(&app);
}

#[tauri::command]
fn expand_mini_window(app: tauri::AppHandle) {
    expand_mini_window_inner(&app);
}

#[tauri::command]
fn hide_capsule_window(app: tauri::AppHandle) {
    hide_capsule_window_inner(&app);
}

#[tauri::command]
fn close_mini_window(app: tauri::AppHandle) {
    close_mini_window_inner(&app);
}

#[tauri::command]
fn get_staged_dropped_paths(state: tauri::State<WindowStateManager>) -> Vec<String> {
    state.staged_dropped_paths.lock().unwrap().clone()
}

#[tauri::command]
fn consume_staged_dropped_paths(state: tauri::State<WindowStateManager>) -> Vec<String> {
    let mut lock = state.staged_dropped_paths.lock().unwrap();
    let paths = lock.clone();
    lock.clear();
    paths
}

#[cfg(windows)]
fn get_window_class_name(hwnd: windows::Win32::Foundation::HWND) -> String {
    use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;
    if hwnd.0.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

/// 判断外部进程名（小写）是否属于已知可提供真实文件拖拽（CF_HDROP）的来源应用。
/// 用于过滤 Photoshop 图层/面板、浏览器文本/链接/标签页、IDE/Office 内部拖拽等非文件 OLE 拖拽。
fn is_allowed_file_drag_exe(exe_lower: &str) -> bool {
    matches!(
        exe_lower,
        // 文件管理器与快速搜索
        "everything.exe"
            | "totalcmd.exe"
            | "totalcmd64.exe"
            | "dopus.exe"
            | "files.exe"
            | "xyplorer.exe"
            | "q-dir.exe"
            | "freecommander.exe"
            | "onecommander.exe"
            | "doublecmd.exe"
            | "multicommander.exe"
            | "listary.exe"
            | "tagspaces.exe"
            // 压缩包管理器
            | "7zfm.exe"
            | "winrar.exe"
            | "bandizip.exe"
            | "peazip.exe"
            | "360zip.exe"
            | "haozip.exe"
            | "kuaizip.exe"
            // 即时通讯工具（支持拖出文件/图片）
            | "wechat.exe"
            | "weixin.exe"
            | "wxwork.exe"
            | "qq.exe"
            | "tim.exe"
            | "dingtalk.exe"
            | "feishu.exe"
            | "lark.exe"
            | "telegram.exe"
            // 素材库 / 看图 / 截图工具
            | "eagle.exe"
            | "billfish.exe"
            | "xnviewmp.exe"
            | "xnview.exe"
            | "honeyview.exe"
            | "bandiview.exe"
            | "irfanview.exe"
            | "i_view64.exe"
            | "i_view32.exe"
            | "fsviewer.exe"
            | "mesh-screenshot.exe"
    )
}

#[cfg(windows)]
fn get_process_exe_name(pid: u32) -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    if pid == 0 {
        return None;
    }

    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
    }
    .is_ok();
    unsafe {
        let _ = CloseHandle(handle);
    }

    if !ok || len == 0 {
        return None;
    }

    let full_path = String::from_utf16_lossy(&buf[..len as usize]);
    let file_name = full_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .trim();
    if file_name.is_empty() {
        None
    } else {
        Some(file_name.to_ascii_lowercase())
    }
}

#[cfg(windows)]
#[derive(Default)]
struct ShellWindowContext {
    is_excluded_shell_ui: bool,
    is_shell_file_view: bool,
    is_explorer_file_root: bool,
}

#[cfg(windows)]
fn is_excluded_shell_ui_class(cls: &str) -> bool {
    cls.eq_ignore_ascii_case("Shell_TrayWnd")
        || cls.eq_ignore_ascii_case("Shell_SecondaryTrayWnd")
        || cls.eq_ignore_ascii_case("NotifyIconOverflowWindow")
        || cls.eq_ignore_ascii_case("Windows.UI.Core.CoreWindow")
        || cls.eq_ignore_ascii_case("TaskListThumbnailWnd")
        || cls.eq_ignore_ascii_case("TopLevelWindowForOverflowXamlIsland")
}

#[cfg(windows)]
fn inspect_shell_window_context(hwnd: windows::Win32::Foundation::HWND) -> ShellWindowContext {
    use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GA_PARENT, GA_ROOT};

    let mut ctx = ShellWindowContext::default();
    if hwnd.0.is_null() {
        return ctx;
    }

    let mut cur = hwnd;
    for _ in 0..16 {
        if cur.0.is_null() {
            break;
        }
        let cls = get_window_class_name(cur);
        if is_excluded_shell_ui_class(&cls) {
            ctx.is_excluded_shell_ui = true;
        }
        if cls.eq_ignore_ascii_case("SHELLDLL_DefView")
            || cls.eq_ignore_ascii_case("DUIViewWndClassName")
            || cls.eq_ignore_ascii_case("NamespaceTreeControl")
        {
            ctx.is_shell_file_view = true;
        }
        let parent = unsafe { GetAncestor(cur, GA_PARENT) };
        if parent == cur {
            break;
        }
        cur = parent;
    }

    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    if !root.0.is_null() {
        let root_cls = get_window_class_name(root);
        if is_excluded_shell_ui_class(&root_cls) {
            ctx.is_excluded_shell_ui = true;
        }
        if root_cls.eq_ignore_ascii_case("CabinetWClass")
            || root_cls.eq_ignore_ascii_case("ExploreWClass")
            || root_cls.eq_ignore_ascii_case("Progman")
            || root_cls.eq_ignore_ascii_case("WorkerW")
        {
            ctx.is_explorer_file_root = true;
        }
    }

    ctx
}

/// 检查 Windows 当前是否真正处于外部进程发起的系统级文件 OLE 拖拽（DoDragDrop）状态。
/// 用于精准过滤窗口移动/缩放、划选文本、拉动滚动条、任务栏拖拽以及 Photoshop 图层/浏览器链接等非文件内部拖拽，
/// 同时完整兼容资源管理器、桌面、系统文件对话框以及第三方文件/IM/素材工具的文件拖出。
#[cfg(windows)]
fn is_system_ole_dragging(
    start_hwnd: windows::Win32::Foundation::HWND,
    start_tid: u32,
    start_pid: u32,
) -> bool {
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId,
        IsWindowVisible, GUITHREADINFO, GUI_INMENUMODE, GUI_INMOVESIZE, GUI_POPUPMENUMODE,
        GUI_SYSTEMMENUMODE,
    };

    let self_pid = std::process::id();

    // 1. 排除从本应用窗口发起或当前本应用处于前台的拖拽
    if start_pid == self_pid {
        return false;
    }
    let fg_hwnd = unsafe { GetForegroundWindow() };
    let mut fg_pid = 0u32;
    let fg_tid = if !fg_hwnd.0.is_null() {
        unsafe { GetWindowThreadProcessId(fg_hwnd, Some(&mut fg_pid)) }
    } else {
        0
    };
    if fg_pid == self_pid {
        return false;
    }

    // 2. 检查前台线程与起始点击线程的 GUI 状态（排除窗口移动/缩放/菜单，并识别 OLE 拖拽捕获窗口）
    let mut tids_to_check = [0u32; 2];
    let mut tid_count = 1usize; // tid = 0 表示当前前台线程
    if start_tid != 0 && start_tid != fg_tid {
        tids_to_check[1] = start_tid;
        tid_count = 2;
    }

    let mut ole_capture_detected = false;
    let mut ole_capture_pid = 0u32;
    for &tid in &tids_to_check[..tid_count] {
        let mut gti = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetGUIThreadInfo(tid, &mut gti) }.is_ok() {
            // 正在拖动窗口标题栏、调整窗口大小或操作菜单，直接排除
            if gti.flags.contains(GUI_INMOVESIZE)
                || gti.flags.contains(GUI_INMENUMODE)
                || gti.flags.contains(GUI_POPUPMENUMODE)
                || gti.flags.contains(GUI_SYSTEMMENUMODE)
            {
                return false;
            }

            if !gti.hwndCapture.0.is_null() {
                let mut capture_pid = 0u32;
                unsafe { GetWindowThreadProcessId(gti.hwndCapture, Some(&mut capture_pid)) };
                if capture_pid == self_pid {
                    return false;
                }

                // Windows 标准 ole32!DoDragDrop 循环会将鼠标捕获切换到 CLIPBRDWNDCLASS 内部隐藏窗口
                let cls = get_window_class_name(gti.hwndCapture);
                if cls.eq_ignore_ascii_case("CLIPBRDWNDCLASS") {
                    ole_capture_detected = true;
                    ole_capture_pid = capture_pid;
                }
            }
        }
    }

    // 3. 兜底检测：Windows Shell 拖拽预览缩略图窗口（SysDragImage）处于可见状态
    let mut drag_img_visible = false;
    let mut drag_img_pid = 0u32;
    if let Ok(drag_img_hwnd) = unsafe { FindWindowW(w!("SysDragImage"), PCWSTR::null()) } {
        if !drag_img_hwnd.0.is_null() && unsafe { IsWindowVisible(drag_img_hwnd) }.as_bool() {
            drag_img_visible = true;
            unsafe { GetWindowThreadProcessId(drag_img_hwnd, Some(&mut drag_img_pid)) };
        }
    }

    if !ole_capture_detected && !drag_img_visible {
        return false;
    }

    // 4. 解析权威拖拽源进程并过滤非文件拖拽来源（如 Photoshop 图层、浏览器链接/文本、任务栏等）
    let source_pid = [ole_capture_pid, drag_img_pid, start_pid, fg_pid]
        .into_iter()
        .find(|&pid| pid != 0)
        .unwrap_or(0);
    if source_pid == 0 || source_pid == self_pid {
        return false;
    }

    let Some(source_exe) = get_process_exe_name(source_pid) else {
        return false;
    };

    if source_exe == "explorer.exe" {
        let explorer_hwnd = if start_pid == source_pid && !start_hwnd.0.is_null() {
            start_hwnd
        } else if fg_pid == source_pid && !fg_hwnd.0.is_null() {
            fg_hwnd
        } else {
            HWND::default()
        };
        if explorer_hwnd.0.is_null() {
            return false;
        }
        let ctx = inspect_shell_window_context(explorer_hwnd);
        return !ctx.is_excluded_shell_ui && (ctx.is_shell_file_view || ctx.is_explorer_file_root);
    }

    if start_pid == source_pid && !start_hwnd.0.is_null() {
        let ctx = inspect_shell_window_context(start_hwnd);
        if !ctx.is_excluded_shell_ui && ctx.is_shell_file_view {
            return true;
        }
    }

    is_allowed_file_drag_exe(&source_exe)
}

pub fn start_drag_sensing_thread(app: tauri::AppHandle) {
    #[cfg(windows)]
    std::thread::spawn(move || {
        use windows::Win32::Foundation::{HWND, POINT};
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        use windows::Win32::UI::WindowsAndMessaging::{
            GetCursorPos, GetWindowThreadProcessId, WindowFromPoint,
        };

        let mut is_down = false;
        let mut is_dragging = false;
        let mut start_pt = POINT { x: 0, y: 0 };
        let mut start_hwnd = HWND::default();
        let mut start_tid = 0u32;
        let mut start_pid = 0u32;

        loop {
            if IS_APP_EXITING.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }

            std::thread::sleep(std::time::Duration::from_millis(
                if is_down { 30 } else { 120 },
            ));

            if IS_APP_EXITING.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }

            let state = app.state::<WindowStateManager>();
            if !state.drag_sensing_enabled.load(std::sync::atomic::Ordering::Relaxed) {
                if is_dragging || is_down {
                    is_dragging = false;
                    is_down = false;
                    start_hwnd = HWND::default();
                    start_tid = 0;
                    start_pid = 0;
                    hide_capsule_window_inner(&app);
                    let _ = app.emit("global-drag-state", false);
                }
                continue;
            }

            let key_state = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) };
            let currently_down = (key_state as u16 & 0x8000) != 0;

            if currently_down {
                let mut cur_pt = POINT { x: 0, y: 0 };
                let _ = unsafe { GetCursorPos(&mut cur_pt) };

                if !is_down {
                    is_down = true;
                    start_pt = cur_pt;
                    start_hwnd = unsafe { WindowFromPoint(cur_pt) };
                    start_pid = 0;
                    start_tid = if !start_hwnd.0.is_null() {
                        unsafe { GetWindowThreadProcessId(start_hwnd, Some(&mut start_pid)) }
                    } else {
                        0
                    };
                } else if !is_dragging {
                    let dx = (cur_pt.x - start_pt.x).abs();
                    let dy = (cur_pt.y - start_pt.y).abs();
                    if dx > 20 || dy > 20 {
                        // 如果主窗口当前处于焦点，不需要弹出胶囊
                        let is_main_focused = if let Some(main_win) = app.get_webview_window("main") {
                            main_win.is_focused().unwrap_or(false)
                        } else {
                            false
                        };

                        if !is_main_focused && is_system_ole_dragging(start_hwnd, start_tid, start_pid) {
                            is_dragging = true;
                            show_capsule_window_inner(&app);
                            let _ = app.emit("global-drag-state", true);
                        }
                    }
                }
            } else {
                if is_down {
                    is_down = false;
                    start_hwnd = HWND::default();
                    start_tid = 0;
                    start_pid = 0;
                }
                if is_dragging {
                    is_dragging = false;
                    let _ = app.emit("global-drag-state", false);
                    // 等待可能正在派发的 WindowEvent::DragDrop(Drop) 完成展开标记，再兜底隐藏胶囊
                    std::thread::sleep(std::time::Duration::from_millis(150));
                    hide_capsule_window_inner(&app);
                }
            }
        }
    });

    #[cfg(target_os = "macos")]
    std::thread::spawn(move || {
        use objc2::rc::autoreleasepool;
        use objc2_app_kit::{NSPasteboard, NSPasteboardNameDrag, NSWorkspace};
        use objc2_core_graphics::{CGEventSource, CGEventSourceStateID, CGMouseButton};

        let self_pid = std::process::id() as i32;
        let mut last_change_count: Option<isize> = None;
        let mut is_dragging = false;

        loop {
            if IS_APP_EXITING.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }

            let left_down =
                CGEventSource::button_state(CGEventSourceStateID::CombinedSessionState, CGMouseButton::Left);

            std::thread::sleep(std::time::Duration::from_millis(
                if left_down || is_dragging { 30 } else { 100 },
            ));

            if IS_APP_EXITING.load(std::sync::atomic::Ordering::SeqCst) {
                break;
            }

            let state = app.state::<WindowStateManager>();
            if !state.drag_sensing_enabled.load(std::sync::atomic::Ordering::Relaxed) {
                if is_dragging {
                    is_dragging = false;
                    let app_handle = app.clone();
                    let _ = app.run_on_main_thread(move || {
                        hide_capsule_window_inner(&app_handle);
                    });
                    let _ = app.emit("global-drag-state", false);
                }
                continue;
            }

            autoreleasepool(|pool| {
                let pb = NSPasteboard::pasteboardWithName(unsafe { NSPasteboardNameDrag });
                let cur_change_count = pb.changeCount();

                if last_change_count.is_none() {
                    last_change_count = Some(cur_change_count);
                    return;
                }

                if !left_down {
                    last_change_count = Some(cur_change_count);
                    if is_dragging {
                        is_dragging = false;
                        let _ = app.emit("global-drag-state", false);
                        std::thread::sleep(std::time::Duration::from_millis(220));
                        let app_handle = app.clone();
                        let _ = app.run_on_main_thread(move || {
                            hide_capsule_window_inner(&app_handle);
                        });
                    }
                    return;
                }

                if !is_dragging && Some(cur_change_count) != last_change_count {
                    let has_file_type = pb
                        .types()
                        .map(|types| {
                            types.iter().any(|t| {
                                let s = unsafe { t.to_str(pool) };
                                s == "public.file-url" || s == "NSFilenamesPboardType"
                            })
                        })
                        .unwrap_or(false);

                    let is_self_frontmost = NSWorkspace::sharedWorkspace()
                        .frontmostApplication()
                        .map(|a| a.processIdentifier() == self_pid)
                        .unwrap_or(false);

                    let is_main_focused = app
                        .get_webview_window("main")
                        .and_then(|w| w.is_focused().ok())
                        .unwrap_or(false);

                    if has_file_type && !is_self_frontmost && !is_main_focused {
                        is_dragging = true;
                        let app_handle = app.clone();
                        let _ = app.run_on_main_thread(move || {
                            show_capsule_window_inner(&app_handle);
                        });
                        let _ = app.emit("global-drag-state", true);
                    } else {
                        last_change_count = Some(cur_change_count);
                    }
                }
            });
        }
    });

    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = app;
    }
}

#[tauri::command]
fn get_window_mode(state: tauri::State<WindowStateManager>) -> String {
    state.mode.lock().unwrap().clone()
}

#[tauri::command]
fn exit_app(app: tauri::AppHandle) {
    shutdown_daemon_and_exit(app);
}

#[derive(serde::Deserialize)]
struct OpenPluginWindowPayload {
    window_label: String,
    title: String,
    url: String,
    #[serde(default = "default_plugin_win_w")]
    width: f64,
    #[serde(default = "default_plugin_win_h")]
    height: f64,
    #[serde(default = "default_plugin_win_min_w")]
    min_width: f64,
    #[serde(default = "default_plugin_win_min_h")]
    min_height: f64,
    #[serde(default = "default_true_flag")]
    decorations: bool,
    #[serde(default)]
    singleton: bool,
    #[serde(default)]
    maximized: bool,
}

fn default_plugin_win_w() -> f64 { 1240.0 }
fn default_plugin_win_h() -> f64 { 800.0 }
fn default_plugin_win_min_w() -> f64 { 920.0 }
fn default_plugin_win_min_h() -> f64 { 580.0 }
fn default_true_flag() -> bool { true }

fn notify_daemon_plugin_window_closed(window_label: String) {
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        let port = resolve_daemon_port();
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let Ok(mut stream) =
            std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(800))
        else {
            return;
        };
        let _ = stream.set_write_timeout(Some(std::time::Duration::from_millis(800)));
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(800)));
        let body = serde_json::json!({ "window_label": window_label }).to_string();
        let req = format!(
            "POST /api/v1/plugins/windows/closed HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            port,
            body.len(),
            body
        );
        let _ = stream.write_all(req.as_bytes());
        let mut sink = [0u8; 256];
        let _ = stream.read(&mut sink);
    });
}

/// 为托管模式插件动态创建/聚焦独立沙箱 WebView 窗口（不授予宿主特权）
/// 必须声明为 `async fn`：在 Windows (WebView2) 上，同步 Tauri Command 运行在主消息循环线程中，
/// 同步调用 `WebviewWindowBuilder::build()` 会阻塞 COM 消息泵，导致窗口纯白无 UI 且无法关闭（死锁）。
#[tauri::command]
async fn open_plugin_window(
    app: tauri::AppHandle,
    payload: OpenPluginWindowPayload,
) -> Result<(), String> {
    let label = payload.window_label.trim();
    if !label.starts_with("plugin__")
        || !label
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(format!("非法的插件窗口标签: {}", label));
    }

    let parsed_url = tauri::Url::parse(payload.url.trim())
        .map_err(|e| format!("无效的插件窗口 URL: {}", e))?;
    if parsed_url.scheme() != "http"
        || parsed_url.host_str() != Some("127.0.0.1")
    {
        return Err("安全拦截：托管插件窗口仅允许加载本机 127.0.0.1 守护进程地址".to_string());
    }

    if let Some(existing) = app.get_webview_window(label) {
        let _ = existing.set_title(&payload.title);
        if payload.singleton {
            let _ = existing.navigate(parsed_url);
        }
        let _ = existing.unminimize();
        if payload.maximized {
            let _ = existing.maximize();
        }
        let _ = existing.show();
        let _ = existing.set_focus();
        return Ok(());
    }

    let builder = tauri::WebviewWindowBuilder::new(
        &app,
        label,
        tauri::WebviewUrl::External(parsed_url),
    )
    .title(&payload.title)
    .inner_size(
        payload.width.clamp(480.0, 2560.0),
        payload.height.clamp(360.0, 1600.0),
    )
    .min_inner_size(
        payload.min_width.clamp(320.0, 1920.0),
        payload.min_height.clamp(240.0, 1200.0),
    )
    .decorations(payload.decorations)
    .maximized(payload.maximized)
    .resizable(true)
    .center();

    let win = builder
        .build()
        .map_err(|e| format!("创建插件窗口失败: {}", e))?;
    let _ = win.show();
    if payload.maximized {
        let _ = win.maximize();
    }
    let _ = win.set_focus();
    Ok(())
}

#[tauri::command]
async fn close_plugin_window(app: tauri::AppHandle, window_label: String) -> Result<(), String> {
    if !window_label.starts_with("plugin__") {
        return Err("仅允许关闭插件托管窗口".to_string());
    }
    if let Some(win) = app.get_webview_window(&window_label) {
        let _ = win.close();
    }
    Ok(())
}

/// 打开（或置顶）全局唯一的「使用教程」独立窗口，并定位到指定教程标签页与章节。
/// 不论从主界面、设置页、托盘还是任意插件触发，都走这一个入口，无需操作主窗口。
/// 必须为 async：避免 Windows WebView2 在主线程同步建窗导致死锁。
#[tauri::command]
async fn open_guide_window(
    app: tauri::AppHandle,
    tab: String,
    section_id: Option<String>,
) -> Result<(), String> {
    let tab_norm = if tab.trim().eq_ignore_ascii_case("dsh") {
        "dsh".to_string()
    } else {
        "workbuddy".to_string()
    };
    let payload = GuideRequestPayload {
        tab: tab_norm,
        section_id: section_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
    };

    // 已存在：直接把导航请求投递给教程窗并置顶
    if let Some(existing) = app.get_webview_window("guide") {
        let _ = app.emit_to("guide", "guide-navigate", payload);
        let _ = existing.unminimize();
        let _ = existing.show();
        let _ = existing.set_focus();
        return Ok(());
    }

    // 首次创建：先暂存目标位置，窗口前端启动后一次性领取
    {
        let state = app.state::<WindowStateManager>();
        *state.pending_guide.lock().unwrap() = Some(payload);
    }

    let win = tauri::WebviewWindowBuilder::new(
        &app,
        "guide",
        tauri::WebviewUrl::App("index.html".into()),
    )
    .title("LanMesh 使用教程")
    .inner_size(1080.0, 760.0)
    .min_inner_size(820.0, 560.0)
    .decorations(true)
    .resizable(true)
    .center()
    .build()
    .map_err(|e| format!("创建教程窗口失败: {}", e))?;
    let _ = win.show();
    let _ = win.set_focus();
    Ok(())
}

/// 教程窗口前端启动后调用：领取创建窗口时暂存的目标标签页与章节（仅返回一次）
#[tauri::command]
fn take_guide_request(state: tauri::State<WindowStateManager>) -> Option<GuideRequestPayload> {
    state.pending_guide.lock().unwrap().take()
}

fn tray_labels_for_locale(locale: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    if locale.starts_with("en") {
        (
            "Quick Transfer",
            "Open Main Window",
            "Quit",
            "LanMesh · LAN Workspace",
        )
    } else {
        (
            "极简快传小窗",
            "打开主界面",
            "退出程序",
            "蓝脉 · 局域网协同空间",
        )
    }
}

fn build_tray_menu(
    app: &tauri::AppHandle,
    locale: &str,
) -> tauri::Result<(tauri::menu::Menu<tauri::Wry>, &'static str)> {
    let (mini_label, main_label, quit_label, tooltip) = tray_labels_for_locale(locale);
    let mini_i = MenuItemBuilder::with_id("mini", mini_label).build(app)?;
    let main_i = MenuItemBuilder::with_id("main", main_label).build(app)?;
    let quit_i = MenuItemBuilder::with_id("quit", quit_label).build(app)?;
    let menu = MenuBuilder::new(app)
        .item(&mini_i)
        .item(&main_i)
        .separator()
        .item(&quit_i)
        .build()?;
    Ok((menu, tooltip))
}

#[tauri::command]
fn update_tray_locale(app: tauri::AppHandle, locale: String) -> Result<(), String> {
    if let Some(tray) = app.tray_by_id("main-tray") {
        let (menu, tooltip) = build_tray_menu(&app, &locale).map_err(|e| e.to_string())?;
        tray.set_menu(Some(menu)).map_err(|e| e.to_string())?;
        tray.set_tooltip(Some(tooltip)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(WindowStateManager::default())
        .manage(mini_hotkey::MiniHotkeyManager::new())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window_inner(app);
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .invoke_handler(tauri::generate_handler![
            get_daemon_port,
            get_daemon_endpoint,
            get_tray_click_action,
            set_tray_click_action,
            get_mini_window_hotkey,
            set_mini_window_hotkey,
            get_drag_sensing_enabled,
            set_drag_sensing_enabled,
            show_capsule_window,
            expand_mini_window,
            hide_capsule_window,
            close_mini_window,
            get_staged_dropped_paths,
            consume_staged_dropped_paths,
            switch_to_mini,
            switch_to_mini_player,
            switch_to_main,
            show_mini_window,
            show_main_window,
            hide_main_window,
            toggle_mini_window,
            toggle_main_window,
            get_window_mode,
            exit_app,
            open_plugin_window,
            close_plugin_window,
            open_guide_window,
            take_guide_request,
            update_tray_locale,
            boot_autostart::get_autostart_enabled,
            boot_autostart::set_autostart_enabled
        ])
        .on_window_event(|window, event| {
            if let WindowEvent::DragDrop(drag_drop_event) = event {
                if window.label() != "mini" {
                    return;
                }
                match drag_drop_event {
                    tauri::DragDropEvent::Drop { paths, .. } => {
                        let valid_paths: Vec<String> = paths
                            .iter()
                            .filter(|p| p.exists() && (p.is_file() || p.is_dir()))
                            .map(|p| p.to_string_lossy().to_string())
                            .collect();

                        let _ = window.app_handle().emit("capsule-hover-state", false);

                        // 非真实物理文件或目录（如纯文本、链接或空拖拽），直接忽略，不展开也不加入列表
                        if valid_paths.is_empty() {
                            return;
                        }

                        let state = window.state::<WindowStateManager>();
                        *state.staged_dropped_paths.lock().unwrap() = valid_paths.clone();

                        expand_mini_window_inner(&window.app_handle());
                        let _ = window.app_handle().emit("os-files-dropped", valid_paths);
                    }
                    tauri::DragDropEvent::Enter { paths, .. } => {
                        let has_valid_file = paths
                            .iter()
                            .any(|p| p.exists() && (p.is_file() || p.is_dir()));
                        if has_valid_file {
                            let _ = window.app_handle().emit("capsule-hover-state", true);
                        }
                    }
                    tauri::DragDropEvent::Leave => {
                        let _ = window.app_handle().emit("capsule-hover-state", false);
                    }
                    _ => {}
                }
            }
        })
        .setup(|app| {
            if cfg!(debug_assertions) {
                let _ = app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                );
            }

            // 1:1 对齐 Flutter 窗口自适应机制：
            // 若屏幕可用分辨率大于 1920x1080（如 2K/4K 宽屏），固定为 1920x1080 并居中；
            // 若小于或等于 1920x1080（如 1080P 或笔记本小屏），直接执行最大化。
            if let Some(window) = app.get_webview_window("main") {
                let monitor_opt = window
                    .primary_monitor()
                    .ok()
                    .flatten()
                    .or_else(|| window.current_monitor().ok().flatten());

                if let Some(monitor) = monitor_opt {
                    let scale = monitor.scale_factor();
                    let size = monitor.size();
                    let logical_w = (size.width as f64) / scale;
                    let logical_h = (size.height as f64) / scale;

                    if logical_w > 1920.0 && logical_h > 1080.0 {
                        let _ = window.set_size(tauri::Size::Logical(tauri::LogicalSize {
                            width: 1920.0,
                            height: 1080.0,
                        }));
                        let _ = window.center();
                    } else {
                        let _ = window.maximize();
                    }
                } else {
                    let _ = window.maximize();
                }
            }

            // 构建系统托盘菜单
            let (tray_menu, tray_tooltip) = build_tray_menu(app.handle(), "zh-CN")?;

            let tray_builder = TrayIconBuilder::with_id("main-tray")
                .menu(&tray_menu)
                .tooltip(tray_tooltip);

            #[cfg(target_os = "macos")]
            let tray_builder = tray_builder
                .icon(build_macos_template_tray_icon(
                    app.default_window_icon().unwrap(),
                ))
                .icon_as_template(true);

            #[cfg(not(target_os = "macos"))]
            let tray_builder = tray_builder.icon(app.default_window_icon().unwrap().clone());

            let _tray = tray_builder
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "mini" => {
                        show_mini_window_inner(app);
                    }
                    "main" => {
                        show_main_window_inner(app);
                    }
                    "quit" => {
                        shutdown_daemon_and_exit(app.clone());
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| match event {
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } => {
                        let app = tray.app_handle();
                        let state = app.state::<WindowStateManager>();
                        let action = state.tray_click_action.lock().unwrap().clone();
                        if action == "main" {
                            toggle_main_window_inner(app);
                        } else {
                            toggle_mini_window_inner(app);
                        }
                    }
                    _ => {}
                })
                .build(app)?;

            // 启动桌面文件拖拽极速感应后台守护线程
            start_drag_sensing_thread(app.handle().clone());

            // 启动内置核心服务（单进程统一承载，确保权限与生命周期完全一致）
            start_embedded_daemon();

            // 注册系统开机自启动（仅 release 模式生效，与后端设置保持一致）
            let daemon_port = resolve_daemon_port();
            boot_autostart::sync_with_daemon(app, daemon_port);

            // 启动极简快传小窗全局快捷键监听
            let initial_mini_hotkey = mini_hotkey::fetch_daemon_mini_hotkey(daemon_port)
                .unwrap_or_else(|| mini_hotkey::DEFAULT_MINI_HOTKEY.to_string());
            app.state::<mini_hotkey::MiniHotkeyManager>()
                .start(app.handle().clone(), initial_mini_hotkey);

            Ok(())
        })
        .on_window_event(|window, event| {
            let label = window.label();
            // 托管插件动态窗口：允许真实关闭销毁，并在关闭/销毁时通知 Daemon 清理后端进程
            if label.starts_with("plugin__") {
                if matches!(event, WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed) {
                    notify_daemon_plugin_window_closed(label.to_string());
                }
                if matches!(event, WindowEvent::Destroyed) {
                    #[cfg(target_os = "macos")]
                    sync_macos_dock_visibility(window.app_handle(), Some(label));
                }
                return;
            }
            // 独立教程窗：点 × 直接真实关闭销毁，不隐藏到托盘
            if label == "guide" {
                if matches!(event, WindowEvent::Destroyed) {
                    #[cfg(target_os = "macos")]
                    sync_macos_dock_visibility(window.app_handle(), Some(label));
                }
                return;
            }
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                if label == "main" {
                    hide_main_window_inner(app);
                } else if label == "mini" {
                    close_mini_window_inner(app);
                } else {
                    let _ = window.hide();
                }
                api.prevent_close();
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app_handle, _event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen {
                has_visible_windows,
                ..
            } = _event
            {
                if !has_visible_windows {
                    show_main_window_inner(_app_handle);
                }
            }
            if let tauri::RunEvent::Exit = _event {
                _app_handle.state::<mini_hotkey::MiniHotkeyManager>().stop();
                if !IS_APP_EXITING.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    trigger_embedded_daemon_shutdown();
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::is_allowed_file_drag_exe;

    #[test]
    fn filters_non_file_drag_applications() {
        for exe in [
            "photoshop.exe",
            "chrome.exe",
            "msedge.exe",
            "winword.exe",
            "code.exe",
            "figma.exe",
            "blender.exe",
            "adobe premiere pro.exe",
            "explorer.exe",
        ] {
            assert!(
                !is_allowed_file_drag_exe(exe),
                "expected {exe} to be filtered out from generic OLE file drag"
            );
        }
    }

    #[test]
    fn allows_known_file_providing_applications() {
        for exe in [
            "everything.exe",
            "totalcmd64.exe",
            "7zfm.exe",
            "winrar.exe",
            "wechat.exe",
            "weixin.exe",
            "qq.exe",
            "feishu.exe",
            "eagle.exe",
        ] {
            assert!(
                is_allowed_file_drag_exe(exe),
                "expected {exe} to be allowed for file drag sensing"
            );
        }
    }
}
