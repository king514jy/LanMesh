use notify_rust::Notification;
use std::path::PathBuf;
use tracing::info;

/// 触发普通跨平台系统原生通知 (Windows WinRT Toast / macOS Notification Center / Linux D-Bus)
pub fn send_system_notification(summary: &str, body: &str) {
    let summary = summary.to_string();
    let body = body.to_string();

    std::thread::spawn(move || {
        let res = Notification::new()
            .appname("LanMesh")
            .summary(&summary)
            .body(&body)
            .show();

        if let Err(e) = res {
            tracing::warn!("Failed to show system notification: {}", e);
        } else {
            info!("System notification triggered: {} - {}", summary, body);
        }
    });
}

/// 触发文件接收通知，用户点击通知本身或“打开所在目录”按钮时，将直接激活或打开该接收目录（不重复新开）
pub fn send_file_received_notification(
    summary: &str,
    body: &str,
    file_or_dir_path: Option<PathBuf>,
) {
    let summary = summary.to_string();
    let body = body.to_string();

    std::thread::spawn(move || {
        let mut notif = Notification::new();
        notif.appname("LanMesh").summary(&summary).body(&body);

        #[cfg(windows)]
        {
            if file_or_dir_path.is_some() {
                notif.action("open", "打开目录");
            }
            match notif.show() {
                Ok(handle) => {
                    info!("File received notification shown: {} - {}", summary, body);
                    if let Some(target) = file_or_dir_path {
                        let _ = handle.wait_for_response(move |response: &notify_rust::NotificationResponse| {
                            match response {
                                notify_rust::NotificationResponse::Default
                                | notify_rust::NotificationResponse::Action(_) => {
                                    info!(
                                        "User clicked file notification or action button, activating folder for {:?}",
                                        target
                                    );
                                    crate::activate_or_open_folder(&target);
                                }
                                _ => {}
                            }
                        });
                    }
                }
                Err(e) => {
                    tracing::warn!("Failed to show system notification: {}", e);
                }
            }
        }

        #[cfg(not(windows))]
        {
            if file_or_dir_path.is_some() {
                notif.action("open", "打开目录");
            }
            match notif.show() {
                Ok(mut handle) => {
                    info!("System notification triggered: {} - {}", summary, body);
                    if let Some(target) = file_or_dir_path {
                        handle.wait_for_action(move |action| {
                            if action == "open" || action == "default" {
                                crate::activate_or_open_folder(&target);
                            }
                        });
                    }
                }
                Err(e) => {
                    tracing::warn!("Failed to show system notification: {}", e);
                }
            }
        }
    });
}
