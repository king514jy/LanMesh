use crate::state::DaemonState;
use axum::{extract::State, response::Json};
use mesh_protocol::rest::{ApiResponse, ClipboardPayload};
use mesh_protocol::ws::WsServerMessage;
use std::sync::Arc;
use tracing::warn;

#[derive(Debug, serde::Serialize)]
pub struct ClipboardContentResponse {
    pub content_type: String, // "files", "image", "text", "empty"
    pub file_path: Option<String>,
    pub file_name: Option<String>,
    pub file_size: Option<usize>,
    pub files: Option<Vec<String>>,
    pub text: Option<String>,
}

pub async fn get_clipboard_content(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<ClipboardContentResponse>> {
    // 1. 优先检测系统剪贴板中是否复制了文件 (例如 Windows 资源管理器右键复制文件/夹)
    if let Ok(files) = state.clipboard.read_files() {
        if !files.is_empty() {
            let first_file = files.first().cloned();
            let first_name = first_file.as_ref().and_then(|p| {
                std::path::Path::new(p).file_name().map(|n| n.to_string_lossy().to_string())
            });
            let first_size = first_file.as_ref().and_then(|p| {
                std::fs::metadata(p).ok().map(|m| m.len() as usize)
            });

            return Json(ApiResponse::ok(ClipboardContentResponse {
                content_type: "files".to_string(),
                file_path: first_file,
                file_name: first_name,
                file_size: first_size,
                files: Some(files),
                text: None,
            }));
        }
    }

    // 2. 检测系统剪贴板是否有截图/位图数据
    if let Ok(Some(png_bytes)) = state.clipboard.read_image_png() {
        let now = chrono::Local::now();
        let time_tag = now.format("%Y%m%d_%H%M%S").to_string();
        let file_name = format!("截图_{}.png", time_tag);

        let data_dir = {
            let cfg = state.config.lock().unwrap();
            cfg.data_dir.clone()
        };
        let clip_dir = data_dir.join("clipboard");
        let _ = std::fs::create_dir_all(&clip_dir);
        let target_path = clip_dir.join(&file_name);

        if std::fs::write(&target_path, &png_bytes).is_ok() {
            return Json(ApiResponse::ok(ClipboardContentResponse {
                content_type: "image".to_string(),
                file_path: Some(target_path.to_string_lossy().to_string()),
                file_name: Some(file_name),
                file_size: Some(png_bytes.len()),
                files: Some(vec![target_path.to_string_lossy().to_string()]),
                text: None,
            }));
        }
    }

    // 3. 检测纯文本
    if let Ok(Some(text)) = state.clipboard.read_text() {
        return Json(ApiResponse::ok(ClipboardContentResponse {
            content_type: "text".to_string(),
            file_path: None,
            file_name: None,
            file_size: None,
            files: None,
            text: Some(text),
        }));
    }

    // 4. 剪贴板为空
    Json(ApiResponse::ok(ClipboardContentResponse {
        content_type: "empty".to_string(),
        file_path: None,
        file_name: None,
        file_size: None,
        files: None,
        text: None,
    }))
}

pub async fn set_clipboard(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<ClipboardPayload>,
) -> Json<ApiResponse<bool>> {
    let local_node_id = {
        let cfg = state.config.lock().unwrap();
        cfg.node_id.clone()
    };

    // 1. Write to local OS clipboard
    if payload.content_type == "text/plain" {
        if let Err(e) = state.clipboard.write_text(&payload.data) {
            warn!("Failed to write text to system clipboard: {}", e);
        }
    } else if payload.content_type == "image/png" {
        if let Err(e) = state.clipboard.write_image_png_base64(&payload.data) {
            warn!("Failed to write image to system clipboard: {}", e);
        }
    }

    // 2. Broadcast to mesh via WebSocket
    let _ = state.ws_sender.send(WsServerMessage::ClipboardUpdated {
        source_node_id: payload.source_device.unwrap_or(local_node_id),
        content_type: payload.content_type,
        data: payload.data,
    });

    Json(ApiResponse::ok(true))
}
