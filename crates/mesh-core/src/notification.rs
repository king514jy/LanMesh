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
                            if action == "open" || action == "default" || action == "打开目录" {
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

/// 将收到的文本格式化为适合系统通知正文展示的预览（安全按字符截断）
pub fn format_notification_text_preview(text: &str, max_chars: usize) -> String {
    let normalized = text.replace("\r\n", "\n");
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return "(空文本)".to_string();
    }
    let mut iter = trimmed.chars();
    let preview: String = iter.by_ref().take(max_chars).collect();
    if iter.next().is_some() {
        format!("{}...", preview)
    } else {
        preview
    }
}

/// 触发文本接收通知：正文直接展示收到的文本内容，并提供“复制文本”按钮（点击通知或按钮均写入系统剪贴板）
pub fn send_text_received_notification(
    summary: &str,
    text: &str,
    clipboard: std::sync::Arc<crate::MeshClipboard>,
) {
    let summary = summary.to_string();
    let full_text = text.to_string();
    let body = format_notification_text_preview(&full_text, 180);

    std::thread::spawn(move || {
        let mut notif = Notification::new();
        notif
            .appname("LanMesh")
            .summary(&summary)
            .body(&body)
            .action("copy", "复制文本");

        #[cfg(windows)]
        {
            match notif.show() {
                Ok(handle) => {
                    info!("Text received notification shown: {}", summary);
                    let _ = handle.wait_for_response(move |response: &notify_rust::NotificationResponse| {
                        match response {
                            notify_rust::NotificationResponse::Default
                            | notify_rust::NotificationResponse::Action(_) => {
                                let _ = clipboard.write_text(&full_text);
                                info!(
                                    "User clicked text notification or copy button, copied {} chars to clipboard",
                                    full_text.chars().count()
                                );
                            }
                            _ => {}
                        }
                    });
                }
                Err(e) => {
                    tracing::warn!("Failed to show text notification: {}", e);
                }
            }
        }

        #[cfg(not(windows))]
        {
            match notif.show() {
                Ok(mut handle) => {
                    info!("Text received notification shown: {}", summary);
                    handle.wait_for_action(move |action| {
                        if action == "copy" || action == "default" || action == "复制文本" {
                            let _ = clipboard.write_text(&full_text);
                            info!(
                                "User clicked text notification or copy button, copied {} chars to clipboard",
                                full_text.chars().count()
                            );
                        }
                    });
                }
                Err(e) => {
                    tracing::warn!("Failed to show text notification: {}", e);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::format_notification_text_preview;

    #[test]
    fn test_format_notification_text_preview() {
        assert_eq!(format_notification_text_preview("   \r\n  ", 180), "(空文本)");
        assert_eq!(
            format_notification_text_preview("  你好 LanMesh\r\n第二行  ", 180),
            "你好 LanMesh\n第二行"
        );
        let long_cn: String = "汉".repeat(200);
        let preview = format_notification_text_preview(&long_cn, 180);
        assert_eq!(preview.chars().count(), 183);
        assert!(preview.ends_with("..."));
    }
}
