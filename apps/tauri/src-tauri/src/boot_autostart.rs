//! 将本程序开机自启动状态与后端 SQLite 设置同步（Windows 注册表 Run / macOS LaunchAgent / Linux XDG）

use tauri::{App, Manager};

#[cfg(desktop)]
fn fetch_daemon_autostart_setting(daemon_port: u16) -> Option<bool> {
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;

    let addr = SocketAddr::from(([127, 0, 0, 1], daemon_port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(1500)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(1500)));

    let req = format!(
        "GET /api/v1/system/config HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
        daemon_port
    );
    stream.write_all(req.as_bytes()).ok()?;
    stream.flush().ok()?;

    let mut raw = String::new();
    stream.read_to_string(&mut raw).ok()?;

    let body = raw.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or(&raw);
    let start = body.find('{')?;
    let end = body.rfind('}')?;
    if end < start {
        return None;
    }

    let json_slice = &body[start..=end];
    let val: serde_json::Value = serde_json::from_str(json_slice).ok()?;
    val.get("data")
        .and_then(|d| d.get("autostart"))
        .and_then(|a| a.as_bool())
}

/// 应用启动时从 Daemon 读取用户设置并同步系统自启动项（仅在 release 构建中生效）
pub fn sync_with_daemon(app: &App, daemon_port: u16) {
    #[cfg(not(desktop))]
    {
        let _ = (app, daemon_port);
        return;
    }

    #[cfg(desktop)]
    {
        if cfg!(debug_assertions) {
            return;
        }

        let handle = app.app_handle().clone();
        std::thread::spawn(move || {
            use tauri_plugin_autostart::ManagerExt;

            let mut desired_opt = None;
            for _ in 0..15 {
                if let Some(val) = fetch_daemon_autostart_setting(daemon_port) {
                    desired_opt = Some(val);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(400));
            }

            let Some(desired) = desired_opt else {
                log::warn!(
                    "未能从 Daemon (port {}) 获取 autostart 设置，保持现有系统自启状态",
                    daemon_port
                );
                return;
            };

            let mgr = handle.autolaunch();
            let current = mgr.is_enabled().unwrap_or(false);

            if desired {
                // 即使当前已启用，也刷新为当前可执行文件路径，避免重装或更换目录后路径过期
                match mgr.enable() {
                    Ok(()) => {
                        if !current {
                            log::info!("已根据用户设置开启开机自启动");
                        }
                    }
                    Err(e) => log::warn!("开启开机自启动失败: {}", e),
                }
            } else if current {
                match mgr.disable() {
                    Ok(()) => log::info!("已根据用户设置关闭开机自启动"),
                    Err(e) => log::warn!("关闭开机自启动失败: {}", e),
                }
            }
        });
    }
}

#[tauri::command]
pub fn get_autostart_enabled(app: tauri::AppHandle) -> Result<bool, String> {
    #[cfg(desktop)]
    {
        use tauri_plugin_autostart::ManagerExt;
        app.autolaunch().is_enabled().map_err(|e| e.to_string())
    }
    #[cfg(not(desktop))]
    {
        let _ = app;
        Ok(false)
    }
}

#[tauri::command]
pub fn set_autostart_enabled(app: tauri::AppHandle, enabled: bool) -> Result<bool, String> {
    #[cfg(desktop)]
    {
        if cfg!(debug_assertions) {
            return Ok(enabled);
        }

        use tauri_plugin_autostart::ManagerExt;
        let mgr = app.autolaunch();
        if enabled {
            mgr.enable().map_err(|e| e.to_string())?;
        } else {
            mgr.disable().map_err(|e| e.to_string())?;
        }
        mgr.is_enabled().map_err(|e| e.to_string())
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, enabled);
        Ok(false)
    }
}
