use crate::state::{ChunkUploadSession, DaemonState};
use axum::{
    body::Body,
    extract::{ConnectInfo, Multipart, Path as AxumPath, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Json, Response},
};
use mesh_core::{DirectoryScanner, MeshDatabase};
use mesh_protocol::rest::{
    ActiveTaskInfo, ApiResponse, BrowseRequest, BrowseResponse, ChunkUploadFinishRequest, ChunkUploadInitRequest,
    ChunkUploadInitResponse, FileUploadResult, FolderEntryDto, GeoFootprintsRequest, LocalDriveDto,
    MusicFolderSummary, MusicMetaItem, PhotoGeoPointDto, SearchResultItem, SharedDirectoryConfig,
    SubdirTreeNode, SubdirTreeNodeRequest, TransferRecordDto, UpdateShareFilterRequest,
    UpdateSharePermissionRequest, UpdateShareVisibilityRequest,
};
use mesh_protocol::ws::WsServerMessage;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
use tokio_util::io::ReaderStream;
use tracing::warn;
use walkdir::WalkDir;

#[derive(Debug, Deserialize)]
pub struct AddShareRequest {
    pub path: String,
    #[serde(default = "default_add_share_is_shared")]
    pub is_shared: bool,
}

fn default_add_share_is_shared() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub struct RemoveShareRequest {
    pub path: String,
    #[serde(default)]
    pub purge_data: bool,
}

#[derive(Debug, Deserialize)]
pub struct DirectWriteRequest {
    pub file_name: String,
    pub content_base64: Option<String>,
    pub content_text: Option<String>,
    pub target_dir: Option<String>,
    pub client_mac: Option<String>,
    pub client_name: Option<String>,
    pub group_id: Option<String>,
    #[serde(default)]
    pub overwrite: bool,
}

fn sanitize_filename(filename: &str) -> String {
    let clean = Path::new(filename)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "unnamed_file".to_string());

    clean.replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_")
}

fn get_unique_filepath(target_dir: &Path, filename: &str) -> PathBuf {
    let dest = target_dir.join(filename);
    if !dest.exists() {
        return dest;
    }

    let p = Path::new(filename);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e))
        .unwrap_or_default();

    let mut counter = 1;
    loop {
        let candidate = target_dir.join(format!("{}_{}{}", stem, counter, ext));
        if !candidate.exists() {
            return candidate;
        }
        counter += 1;
    }
}


#[cfg(windows)]
pub fn get_available_disk_space<P: AsRef<std::path::Path>>(path: P) -> std::io::Result<u64> {
    use std::os::windows::ffi::OsStrExt;
    let mut wide: Vec<u16> = path.as_ref().as_os_str().encode_wide().collect();
    wide.push(0);
    let mut free_bytes_available: u64 = 0;
    let mut total_number_of_bytes: u64 = 0;
    let mut total_number_of_free_bytes: u64 = 0;

    extern "system" {
        fn GetDiskFreeSpaceExW(
            lpDirectoryName: *const u16,
            lpFreeBytesAvailableToCaller: *mut u64,
            lpTotalNumberOfBytes: *mut u64,
            lpTotalNumberOfFreeBytes: *mut u64,
        ) -> i32;
    }

    let ret = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_bytes_available,
            &mut total_number_of_bytes,
            &mut total_number_of_free_bytes,
        )
    };

    if ret != 0 {
        Ok(free_bytes_available)
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(windows))]
pub fn get_available_disk_space<P: AsRef<std::path::Path>>(_path: P) -> std::io::Result<u64> {
    Ok(u64::MAX)
}

fn canonical_clean_string(path: &Path) -> String {
    mesh_core::thumbnail::normalize_dir_path(path)
        .to_string_lossy()
        .to_string()
}

fn normalize_drive_root(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    if s.len() == 2 && s.ends_with(':') {
        s.push('\\');
    } else if s.len() == 3 && s.ends_with('/') {
        s.pop();
        s.push('\\');
    }
    s
}

/// Check whether a target path resides inside an explicitly allowed mobile QR drive.
pub fn is_path_inside_allowed_mobile_drives(state: &DaemonState, raw_path: &Path) -> bool {
    let norm_target = MeshDatabase::normalize_path_for_compare(&canonical_clean_string(raw_path));
    if norm_target.is_empty() {
        return false;
    }

    let allowed = state.mobile_qr_access.read().unwrap().allowed_drives.clone();
    allowed.iter().any(|d| {
        let norm_d = MeshDatabase::normalize_path_for_compare(&canonical_clean_string(Path::new(&normalize_drive_root(d))));
        let trimmed = norm_d.trim_end_matches('\\');
        !trimmed.is_empty() && (norm_target == norm_d || norm_target == trimmed || norm_target.starts_with(&format!("{}\\", trimmed)))
    })
}

/// Check whether a target path is allowed for remote LAN requests (must reside within an enabled `is_shared=true` directory, inbox, or allowed mobile drive).
pub fn is_path_allowed_for_remote(state: &DaemonState, raw_path: &Path) -> bool {
    if is_path_inside_allowed_mobile_drives(state, raw_path) {
        return true;
    }

    let norm_target = MeshDatabase::normalize_path_for_compare(&canonical_clean_string(raw_path));
    if norm_target.is_empty() {
        return false;
    }

    let (shared_dirs, inbox_dir) = {
        let conn = state.read_conn.lock().unwrap();
        let dirs = MeshDatabase::get_all_shared_directories(&conn).unwrap_or_default();
        let inbox = MeshDatabase::get_inbox_directory(&conn);
        (dirs, inbox)
    };

    let norm_inbox = MeshDatabase::normalize_path_for_compare(&canonical_clean_string(&inbox_dir));
    if !norm_inbox.is_empty()
        && (norm_target == norm_inbox || norm_target.starts_with(&format!("{}\\", norm_inbox)))
    {
        return true;
    }

    shared_dirs.iter().filter(|d| d.enabled && d.is_shared).any(|d| {
        let norm_s = MeshDatabase::normalize_path_for_compare(&canonical_clean_string(Path::new(&d.path)));
        !norm_s.is_empty() && (norm_target == norm_s || norm_target.starts_with(&format!("{}\\", norm_s)))
    })
}

pub async fn get_mobile_access_config(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<crate::state::MobileQrAccessConfig>> {
    let cfg = state.mobile_qr_access.read().unwrap().clone();
    Json(ApiResponse::ok(cfg))
}

pub async fn update_mobile_access_config(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<crate::state::MobileQrAccessConfig>,
) -> (StatusCode, Json<ApiResponse<crate::state::MobileQrAccessConfig>>) {
    if !addr.ip().is_loopback() {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::err(403, "Forbidden: mobile access config can only be changed locally")),
        );
    }

    let mut normalized = Vec::new();
    for raw in payload.allowed_drives {
        let d = normalize_drive_root(&raw);
        if d.is_empty() {
            continue;
        }
        let cmp = MeshDatabase::normalize_path_for_compare(&d);
        if !normalized.iter().any(|existing: &String| MeshDatabase::normalize_path_for_compare(existing) == cmp) {
            normalized.push(d);
        }
    }

    let updated = crate::state::MobileQrAccessConfig {
        allowed_drives: normalized,
    };
    *state.mobile_qr_access.write().unwrap() = updated.clone();
    (StatusCode::OK, Json(ApiResponse::ok(updated)))
}

pub async fn list_local_drives(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
) -> (StatusCode, Json<ApiResponse<Vec<LocalDriveDto>>>) {
    let is_loopback = addr.ip().is_loopback();
    let allowed_drives = if is_loopback {
        Vec::new()
    } else {
        state.mobile_qr_access.read().unwrap().allowed_drives.clone()
    };

    if !is_loopback && allowed_drives.is_empty() {
        return (StatusCode::OK, Json(ApiResponse::ok(Vec::new())));
    }

    let drives = tokio::task::spawn_blocking(|| {
        let mut list = Vec::new();
        #[cfg(windows)]
        {
            for letter in b'A'..=b'Z' {
                let ch = letter as char;
                let root = format!("{}:\\", ch);
                let p = Path::new(&root);
                if p.exists() && p.is_dir() {
                    let available_bytes = get_available_disk_space(p).unwrap_or(0);
                    list.push(LocalDriveDto {
                        path: root,
                        name: format!("本地磁盘 ({}:)", ch),
                        available_bytes,
                        drive_type: "fixed".to_string(),
                    });
                }
            }
        }
        #[cfg(not(windows))]
        {
            let root = PathBuf::from("/");
            if root.exists() {
                list.push(LocalDriveDto {
                    path: "/".to_string(),
                    name: "Root (/)".to_string(),
                    available_bytes: 0,
                    drive_type: "fixed".to_string(),
                });
            }
            if let Some(home) = dirs::home_dir() {
                if home.exists() {
                    list.push(LocalDriveDto {
                        path: home.to_string_lossy().to_string(),
                        name: "Home".to_string(),
                        available_bytes: 0,
                        drive_type: "shortcut".to_string(),
                    });
                }
            }
            #[cfg(target_os = "macos")]
            if let Ok(entries) = std::fs::read_dir("/Volumes") {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        let name = p
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| "Volume".to_string());
                        list.push(LocalDriveDto {
                            path: p.to_string_lossy().to_string(),
                            name,
                            available_bytes: 0,
                            drive_type: "fixed".to_string(),
                        });
                    }
                }
            }
        }
        list
    })
    .await
    .unwrap_or_default();

    let drives = if is_loopback {
        drives
    } else {
        drives
            .into_iter()
            .filter(|drive| {
                let cmp_drive = MeshDatabase::normalize_path_for_compare(&canonical_clean_string(Path::new(&drive.path)));
                allowed_drives.iter().any(|d| {
                    let cmp_d = MeshDatabase::normalize_path_for_compare(&canonical_clean_string(Path::new(&normalize_drive_root(d))));
                    !cmp_d.is_empty() && cmp_drive == cmp_d
                })
            })
            .collect()
    };

    (StatusCode::OK, Json(ApiResponse::ok(drives)))
}

pub async fn list_shares(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<Vec<SharedDirectoryConfig>>> {
    let is_loopback = addr.ip().is_loopback();
    let cached_shares = {
        let conn = state.read_conn.lock().unwrap();
        MeshDatabase::get_all_shared_directories(&conn).unwrap_or_default()
    };
    if !cached_shares.is_empty() {
        let filtered = if is_loopback {
            cached_shares
        } else {
            cached_shares.into_iter().filter(|s| s.enabled && s.is_shared).collect()
        };
        return Json(ApiResponse::ok(filtered));
    }

    let conn = state.core_read_conn.lock().unwrap();
    match MeshDatabase::get_all_shared_directories(&conn) {
        Ok(shares) if !shares.is_empty() => {
            let filtered = if is_loopback {
                shares
            } else {
                shares.into_iter().filter(|s| s.enabled && s.is_shared).collect()
            };
            Json(ApiResponse::ok(filtered))
        }
        _ => {
            let cfg = state.config.lock().unwrap();
            let mut result = Vec::new();
            for path in &cfg.shared_directories {
                let name = Path::new(path)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "share".to_string());
                let _ = MeshDatabase::add_shared_directory(&conn, path, &name);
                result.push(SharedDirectoryConfig {
                    path: path.clone(),
                    name,
                    enabled: true,
                    watch: true,
                    is_shared: true,
                    is_read_only: false,
                    is_writable: true,
                    write_mode: "all".to_string(),
                    allowed_macs: Vec::new(),
                    filter: Default::default(),
                });
            }
            Json(ApiResponse::ok(result))
        }
    }
}

pub async fn update_share_permissions(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<UpdateSharePermissionRequest>,
) -> (StatusCode, Json<ApiResponse<bool>>) {
    if !addr.ip().is_loopback() {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::err(403, "Forbidden: local only")),
        );
    }
    let conn = state.conn.lock().unwrap();
    match MeshDatabase::update_shared_directory_permission(
        &conn,
        &payload.path,
        payload.is_writable,
        &payload.write_mode,
        &payload.allowed_macs,
    ) {
        Ok(true) => (StatusCode::OK, Json(ApiResponse::ok(true))),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::err(404, "Shared directory not found")),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(500, format!("Database error: {}", e))),
        ),
    }
}

pub async fn update_share_visibility(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<UpdateShareVisibilityRequest>,
) -> (StatusCode, Json<ApiResponse<bool>>) {
    if !addr.ip().is_loopback() {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::err(403, "Forbidden: local only")),
        );
    }
    let conn = state.conn.lock().unwrap();
    match MeshDatabase::update_shared_directory_visibility(&conn, &payload.path, payload.is_shared) {
        Ok(true) => (StatusCode::OK, Json(ApiResponse::ok(true))),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::err(404, "Managed directory not found")),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(500, format!("Database error: {}", e))),
        ),
    }
}

pub async fn upload_file(
    State(state): State<Arc<DaemonState>>,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> (StatusCode, Json<ApiResponse<FileUploadResult>>) {
    let header_mac = headers
        .get("X-Client-MAC")
        .or_else(|| headers.get("x-client-mac"))
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    let mut target_dir_param: Option<String> = None;
    let mut field_mac_param: Option<String> = None;
    let mut uploaded_result: Option<FileUploadResult> = None;

    while let Ok(Some(mut field)) = multipart.next_field().await {
        let name = field.name().unwrap_or_default().to_string();
        if name == "target_dir" || name == "target_path" {
            if let Ok(text) = field.text().await {
                if !text.trim().is_empty() {
                    target_dir_param = Some(text.trim().to_string());
                }
            }
        } else if name == "client_mac" {
            if let Ok(text) = field.text().await {
                if !text.trim().is_empty() {
                    field_mac_param = Some(text.trim().to_string());
                }
            }
        } else if name == "file" {
            let original_filename = field
                .file_name()
                .map(|s| s.to_string())
                .unwrap_or_else(|| "unnamed_upload.bin".to_string());
            let safe_filename = sanitize_filename(&original_filename);

            let effective_mac = header_mac
                .as_ref()
                .or(field_mac_param.as_ref())
                .map(|s| s.as_str());

            // 确定目标目录：如果未指定，优先使用用户配置的收件箱或系统的 Downloads/LanMesh
            let (effective_dir, is_inbox) = match &target_dir_param {
                Some(dir) if !dir.trim().is_empty() => (dir.clone(), false),
                _ => {
                    let conn = state.core_read_conn.lock().unwrap();
                    let default_inbox = MeshDatabase::get_inbox_directory(&conn);
                    (default_inbox.to_string_lossy().to_string(), true)
                }
            };

            // 鉴权校验（系统默认收件箱免于白名单拦截）
            if !is_inbox {
                let conn = state.core_read_conn.lock().unwrap();
                match MeshDatabase::check_directory_write_permission(
                    &conn,
                    &effective_dir,
                    effective_mac,
                ) {
                    Ok(Ok(_)) => {}
                    Ok(Err(denial_msg)) => {
                        return (StatusCode::FORBIDDEN, Json(ApiResponse::err(403, denial_msg)));
                    }
                    Err(e) => {
                        return (
                            StatusCode::INTERNAL_SERVER_ERROR,
                            Json(ApiResponse::err(
                                500,
                                format!("Database error during auth: {}", e),
                            )),
                        );
                    }
                }
            }

            let target_dir_path = Path::new(&effective_dir);
            if !target_dir_path.exists() {
                let _ = tokio::fs::create_dir_all(target_dir_path).await;
            }

            let dest_path = get_unique_filepath(target_dir_path, &safe_filename);
            let mut file = match tokio::fs::File::create(&dest_path).await {
                Ok(f) => f,
                Err(e) => {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(ApiResponse::err(
                            500,
                            format!("Failed to create destination file: {}", e),
                        )),
                    );
                }
            };

            let mut total_bytes = 0u64;
            while let Ok(Some(chunk)) = field.chunk().await {
                if let Err(e) = file.write_all(&chunk).await {
                    let _ = tokio::fs::remove_file(&dest_path).await;
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(ApiResponse::err(500, format!("Failed to write chunk: {}", e))),
                    );
                }
                total_bytes += chunk.len() as u64;
            }
            let _ = file.flush().await;
            drop(file);

            // 触发本地索引与缩略图生成
            let dest_path_clone = dest_path.clone();
            let conn_ref = state.conn.clone();
            let tg_ref = state.thumbnails.clone();
            tokio::task::spawn_blocking(move || {
                let _ = DirectoryScanner::index_single_file(&dest_path_clone, &conn_ref);
                let _ = tg_ref.process_pending_thumbnails(&conn_ref);
            });

            // 获取计算后的 hash
            let hash_str = match mesh_core::hash::compute_fast_hash(&dest_path) {
                Ok(h) => h,
                Err(_) => "unknown".to_string(),
            };

            let transfer_id = uuid::Uuid::new_v4().to_string();
            let sender_display = effective_mac.unwrap_or("局域网设备").to_string();
            let now = chrono::Utc::now().timestamp();

            // 记录传输历史到 SQLite
            {
                let conn = state.conn.lock().unwrap();
                let _ = MeshDatabase::insert_transfer_record(
                    &conn,
                    &TransferRecordDto {
                        id: transfer_id.clone(),
                        direction: "receive".to_string(),
                        peer_id: None,
                        peer_name: sender_display.clone(),
                        peer_ip: None,
                        file_name: safe_filename.clone(),
                        file_size: total_bytes,
                        local_path: dest_path.to_string_lossy().to_string(),
                        status: "success".to_string(),
                        error_msg: None,
                        created_at: now,
                        completed_at: Some(now),
                        group_id: None,
                        item_type: Some("file".to_string()),
                        text_content: None,
                    },
                );
            }

            // WebSocket 广播：收到文件通知
            let _ = state.ws_sender.send(WsServerMessage::FileReceived {
                transfer_id: transfer_id.clone(),
                file_name: safe_filename.clone(),
                file_size: total_bytes,
                sender_name: sender_display,
                sender_ip: None,
                saved_path: dest_path.to_string_lossy().to_string(),
                received_at: now,
            });

            uploaded_result = Some(FileUploadResult {
                file_name: dest_path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_string(),
                file_path: dest_path.to_string_lossy().to_string(),
                file_size: total_bytes,
                file_hash: hash_str,
            });
            break;
        }
    }

    match uploaded_result {
        Some(res) => (StatusCode::OK, Json(ApiResponse::ok(res))),
        None => (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::err(
                400,
                "No 'file' field found in multipart form",
            )),
        ),
    }
}

pub async fn write_file_direct(
    State(state): State<Arc<DaemonState>>,
    headers: HeaderMap,
    Json(payload): Json<DirectWriteRequest>,
) -> (StatusCode, Json<ApiResponse<FileUploadResult>>) {
    let header_mac = headers
        .get("X-Client-MAC")
        .or_else(|| headers.get("x-client-mac"))
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    let effective_mac = header_mac
        .as_ref()
        .or(payload.client_mac.as_ref())
        .map(|s| s.as_str());

    let safe_filename = sanitize_filename(&payload.file_name);

    // 确定目标目录：如果未指定，优先使用用户配置的收件箱或系统的 Downloads/LanMesh
    let (effective_dir, is_inbox) = match &payload.target_dir {
        Some(dir) if !dir.trim().is_empty() => (dir.clone(), false),
        _ => {
            let conn = state.core_read_conn.lock().unwrap();
            let default_inbox = MeshDatabase::get_inbox_directory(&conn);
            (default_inbox.to_string_lossy().to_string(), true)
        }
    };

    // 鉴权校验（系统默认收件箱免于白名单拦截）
    if !is_inbox {
        let conn = state.core_read_conn.lock().unwrap();
        match MeshDatabase::check_directory_write_permission(&conn, &effective_dir, effective_mac) {
            Ok(Ok(_)) => {}
            Ok(Err(denial_msg)) => {
                return (StatusCode::FORBIDDEN, Json(ApiResponse::err(403, denial_msg)));
            }
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::err(
                        500,
                        format!("Database error during auth: {}", e),
                    )),
                );
            }
        }
    }

    let target_dir_path = Path::new(&effective_dir);
    if !target_dir_path.exists() {
        let _ = std::fs::create_dir_all(target_dir_path);
    }



    let bytes = if let Some(b64) = payload.content_base64 {
        use base64::Engine;
        match base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
            Ok(b) => b,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ApiResponse::err(400, format!("Invalid base64 payload: {}", e))),
                );
            }
        }
    } else if let Some(ref text) = payload.content_text {
        text.as_bytes().to_vec()
    } else {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::err(
                400,
                "Neither content_base64 nor content_text was provided",
            )),
        );
    };

    let dest_path = if payload.overwrite {
        target_dir_path.join(&safe_filename)
    } else {
        get_unique_filepath(target_dir_path, &safe_filename)
    };
    if let Err(e) = std::fs::write(&dest_path, &bytes) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(
                500,
                format!("Failed to write file to disk: {}", e),
            )),
        );
    }

    let total_bytes = bytes.len() as u64;

    // 触发本地索引与缩略图生成
    let dest_path_clone = dest_path.clone();
    let conn_ref = state.conn.clone();
    let tg_ref = state.thumbnails.clone();
    tokio::task::spawn_blocking(move || {
        let _ = DirectoryScanner::index_single_file(&dest_path_clone, &conn_ref);
        let _ = tg_ref.process_pending_thumbnails(&conn_ref);
    });

    let hash_str = match mesh_core::hash::compute_fast_hash(&dest_path) {
        Ok(h) => h,
        Err(_) => "unknown".to_string(),
    };

    let transfer_id = uuid::Uuid::new_v4().to_string();
    let sender_display = payload
        .client_name
        .clone()
        .unwrap_or_else(|| effective_mac.unwrap_or("局域网设备").to_string());
    let now = chrono::Utc::now().timestamp();

    let (item_type, text_content, display_name) = if let Some(ref text) = payload.content_text {
        let _ = state.clipboard.write_text(text);
        mesh_core::send_text_received_notification(
            &format!("来自「{}」的文本", sender_display),
            text,
            state.clipboard.clone(),
        );
        ("text".to_string(), Some(text.clone()), "文本留言".to_string())
    } else {
        mesh_core::send_file_received_notification(
            "LanMesh 收到文件",
            &format!("来自「{}」: {}", sender_display, safe_filename),
            Some(dest_path.clone()),
        );
        ("file".to_string(), None, safe_filename.clone())
    };

    // 记录传输历史到 SQLite
    {
        let conn = state.conn.lock().unwrap();
        let _ = MeshDatabase::insert_transfer_record(
            &conn,
            &TransferRecordDto {
                id: transfer_id.clone(),
                direction: "receive".to_string(),
                peer_id: None,
                peer_name: sender_display.clone(),
                peer_ip: None,
                file_name: display_name.clone(),
                file_size: total_bytes,
                local_path: dest_path.to_string_lossy().to_string(),
                status: "success".to_string(),
                error_msg: None,
                created_at: now,
                completed_at: Some(now),
                group_id: payload.group_id.clone(),
                item_type: Some(item_type),
                text_content,
            },
        );
    }

    // WebSocket 广播：收到文件通知
    let _ = state.ws_sender.send(WsServerMessage::FileReceived {
        transfer_id: transfer_id.clone(),
        file_name: safe_filename.clone(),
        file_size: total_bytes,
        sender_name: sender_display,
        sender_ip: None,
        saved_path: dest_path.to_string_lossy().to_string(),
        received_at: now,
    });

    (
        StatusCode::OK,
        Json(ApiResponse::ok(FileUploadResult {
            file_name: dest_path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_string(),
            file_path: dest_path.to_string_lossy().to_string(),
            file_size: total_bytes,
            file_hash: hash_str,
        })),
    )
}

/// 10MB 分片流式上传：初始化上传会话
pub async fn chunk_upload_init(
    State(state): State<Arc<DaemonState>>,
    headers: HeaderMap,
    Json(payload): Json<ChunkUploadInitRequest>,
) -> (StatusCode, Json<ApiResponse<ChunkUploadInitResponse>>) {
    let header_mac = headers
        .get("X-Client-MAC")
        .or_else(|| headers.get("x-client-mac"))
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    let effective_mac = header_mac
        .as_ref()
        .or(payload.client_mac.as_ref())
        .map(|s| s.as_str());

    let safe_filename = sanitize_filename(&payload.file_name);

    let (effective_dir, is_inbox) = match &payload.target_dir {
        Some(dir) if !dir.trim().is_empty() => (dir.clone(), false),
        _ => {
            let conn = state.core_read_conn.lock().unwrap();
            let default_inbox = MeshDatabase::get_inbox_directory(&conn);
            (default_inbox.to_string_lossy().to_string(), true)
        }
    };

    if !is_inbox {
        let conn = state.core_read_conn.lock().unwrap();
        match MeshDatabase::check_directory_write_permission(
            &conn,
            &effective_dir,
            effective_mac,
        ) {
            Ok(Ok(_)) => {}
            Ok(Err(denial_msg)) => {
                return (StatusCode::FORBIDDEN, Json(ApiResponse::err(403, denial_msg)));
            }
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::err(
                        500,
                        format!("Database error during auth: {}", e),
                    )),
                );
            }
        }
    }

    let target_dir_path = Path::new(&effective_dir);
    if !target_dir_path.exists() {
        let _ = std::fs::create_dir_all(target_dir_path);
    }

    if let Ok(space) = get_available_disk_space(target_dir_path) {
        if payload.total_size > space {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                Json(ApiResponse::err(
                    413,
                    format!(
                        "目标存储空间不足 (可用剩余: {} MB, 所需: {} MB)",
                        space / (1024 * 1024),
                        payload.total_size / (1024 * 1024)
                    ),
                )),
            );
        }
    }

    // 支持保留相对目录结构（例如从文件夹选取的 sub/child/file.txt）
    let (final_dest_dir, clean_filename) = if let Some(rel) = &payload.relative_path {
        let clean_rel = rel.replace('\\', "/");
        let rel_path = Path::new(&clean_rel);
        let mut safe_sub = PathBuf::new();
        for component in rel_path.components() {
            if let std::path::Component::Normal(c) = component {
                let s = c.to_string_lossy();
                let sanitized = s.replace([':', '*', '?', '"', '<', '>', '|'], "_");
                safe_sub.push(sanitized);
            }
        }
        if let Some(parent) = safe_sub.parent() {
            let actual_dir = target_dir_path.join(parent);
            let file_name = safe_sub.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(safe_filename.clone());
            (actual_dir, file_name)
        } else {
            (target_dir_path.to_path_buf(), safe_filename.clone())
        }
    } else {
        (target_dir_path.to_path_buf(), safe_filename.clone())
    };

    if !final_dest_dir.exists() {
        let _ = std::fs::create_dir_all(&final_dest_dir);
    }

    let dest_path = get_unique_filepath(&final_dest_dir, &clean_filename);
    let transfer_id = uuid::Uuid::new_v4().to_string();
    let part_path = final_dest_dir.join(format!(".{}.lanmesh.part", clean_filename));

    // 智能断点探测：检测是否存在未完成的同名 .lanmesh.part 分片缓存
    let mut resumed_offset = 0u64;
    if part_path.exists() {
        if let Ok(meta) = std::fs::metadata(&part_path) {
            let existing_len = meta.len();
            if existing_len > 0 && existing_len < payload.total_size && payload.chunk_size > 0 {
                // 按分片大小（如 10MB）向下整块对齐，丢弃未完整传完的碎尾
                resumed_offset = (existing_len / payload.chunk_size) * payload.chunk_size;
            }
        }
    }

    if resumed_offset == 0 {
        // 全新开始：创建或截断临时分片文件 (微秒级 OS 直调，杜绝 Tokio 线程池排队)
        if let Err(e) = std::fs::File::create(&part_path) {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::err(500, format!("Failed to create staging file: {}", e))),
            );
        }
    }

    let sender_name = payload
        .client_name
        .clone()
        .unwrap_or_else(|| effective_mac.unwrap_or("局域网设备").to_string());

    let now = chrono::Utc::now().timestamp();

    // 预埋记录至 SQLite 传输历史
    {
        let conn = state.conn.lock().unwrap();
        let display_name = if let Some(rel) = &payload.relative_path {
            rel.clone()
        } else {
            clean_filename.clone()
        };

        let _ = MeshDatabase::insert_transfer_record(
            &conn,
            &TransferRecordDto {
                id: transfer_id.clone(),
                direction: "receive".to_string(),
                peer_id: None,
                peer_name: sender_name.clone(),
                peer_ip: None,
                file_name: display_name,
                file_size: payload.total_size,
                local_path: dest_path.to_string_lossy().to_string(),
                status: "running".to_string(),
                error_msg: None,
                created_at: now,
                completed_at: None,
                group_id: payload.group_id.clone(),
                item_type: Some("file".to_string()),
                text_content: None,
            },
        );
    }

    let session = ChunkUploadSession {
        transfer_id: transfer_id.clone(),
        file_name: clean_filename,
        total_size: payload.total_size,
        chunk_size: payload.chunk_size,
        total_chunks: payload.total_chunks,
        received_bytes: resumed_offset,
        part_path,
        final_path: dest_path.clone(),
        sender_name,
        sender_mac: effective_mac.map(|s| s.to_string()),
        created_at: now,
    };

    {
        let mut map = state.chunk_uploads.lock().unwrap();
        map.insert(transfer_id.clone(), session);
    }

    (
        StatusCode::OK,
        Json(ApiResponse::ok(ChunkUploadInitResponse {
            transfer_id,
            chunk_size: payload.chunk_size,
            total_chunks: payload.total_chunks,
            target_path: dest_path.to_string_lossy().to_string(),
            resumed_offset,
        })),
    )
}

/// 10MB 分片流式上传：写入单块数据
pub async fn chunk_upload_chunk(
    State(state): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> (StatusCode, Json<ApiResponse<u64>>) {
    let transfer_id = match headers
        .get("X-Transfer-ID")
        .or_else(|| headers.get("x-transfer-id"))
        .and_then(|v| v.to_str().ok())
    {
        Some(id) => id.to_string(),
        None => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::err(400, "Missing X-Transfer-ID header")),
            );
        }
    };

    let offset: u64 = headers
        .get("X-Chunk-Offset")
        .or_else(|| headers.get("x-chunk-offset"))
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    let part_path = {
        let map = state.chunk_uploads.lock().unwrap();
        match map.get(&transfer_id) {
            Some(s) => s.part_path.clone(),
            None => {
                return (
                    StatusCode::NOT_FOUND,
                    Json(ApiResponse::err(404, "Upload session not found or expired")),
                );
            }
        }
    };

    let chunk_len = body.len() as u64;

    // 写入分片：微秒级 OS 同步直调，杜绝 tokio::fs 在阻塞线程池中排队
    let write_res = (|| -> std::io::Result<()> {
        use std::io::{Seek, SeekFrom, Write};
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .open(&part_path)?;
        file.seek(SeekFrom::Start(offset))?;
        file.write_all(&body)?;
        file.flush()?;
        Ok(())
    })();

    if let Err(e) = write_res {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(500, format!("Failed to write chunk: {}", e))),
        );
    }

    let total_received = {
        let mut map = state.chunk_uploads.lock().unwrap();
        if let Some(s) = map.get_mut(&transfer_id) {
            s.received_bytes += chunk_len;
            s.received_bytes
        } else {
            chunk_len
        }
    };

    (StatusCode::OK, Json(ApiResponse::ok(total_received)))
}

/// 10MB 分片流式上传：完成并校验重命名
pub async fn chunk_upload_finish(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<ChunkUploadFinishRequest>,
) -> (StatusCode, Json<ApiResponse<FileUploadResult>>) {
    let session = {
        let mut map = state.chunk_uploads.lock().unwrap();
        map.remove(&payload.transfer_id)
    };

    let session = match session {
        Some(s) => s,
        None => {
            return (
                StatusCode::NOT_FOUND,
                Json(ApiResponse::err(404, "Upload session not found")),
            );
        }
    };

    // 重命名临时分片文件至最终完整文件名 (微秒级原子重命名)
    if let Err(e) = std::fs::rename(&session.part_path, &session.final_path) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(500, format!("Failed to finalize file: {}", e))),
        );
    }

    // 触发索引与缩略图
    let dest_path_clone = session.final_path.clone();
    let conn_ref = state.conn.clone();
    let tg_ref = state.thumbnails.clone();
    tokio::task::spawn_blocking(move || {
        let _ = DirectoryScanner::index_single_file(&dest_path_clone, &conn_ref);
        let _ = tg_ref.process_pending_thumbnails(&conn_ref);
    });

    let hash_str = match mesh_core::hash::compute_fast_hash(&session.final_path) {
        Ok(h) => h,
        Err(_) => "unknown".to_string(),
    };

    let file_size = match std::fs::metadata(&session.final_path) {
        Ok(m) => m.len(),
        Err(_) => session.total_size,
    };

    let now = chrono::Utc::now().timestamp();

    // 更新 SQLite 传输历史记录为成功
    {
        let conn = state.conn.lock().unwrap();
        let _ = MeshDatabase::update_transfer_status(
            &conn,
            &session.transfer_id,
            "success",
            None,
            Some(now),
        );
    }

    // WebSocket 广播：收到文件通知
    let _ = state.ws_sender.send(WsServerMessage::FileReceived {
        transfer_id: session.transfer_id.clone(),
        file_name: session.file_name.clone(),
        file_size,
        sender_name: session.sender_name.clone(),
        sender_ip: None,
        saved_path: session.final_path.to_string_lossy().to_string(),
        received_at: now,
    });

    mesh_core::send_file_received_notification(
        "LanMesh 文件接收完成",
        &format!("来自「{}」: {}", session.sender_name, session.file_name),
        Some(session.final_path.clone()),
    );

    (
        StatusCode::OK,
        Json(ApiResponse::ok(FileUploadResult {
            file_name: session.file_name,
            file_path: session.final_path.to_string_lossy().to_string(),
            file_size,
            file_hash: hash_str,
        })),
    )
}

/// 记录或更新一条传输历史记录（供前端主动上报发送任务）
pub async fn record_transfer_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<TransferRecordDto>,
) -> (StatusCode, Json<ApiResponse<bool>>) {
    let conn = state.conn.lock().unwrap();
    match MeshDatabase::insert_transfer_record(&conn, &payload) {
        Ok(_) => (StatusCode::OK, Json(ApiResponse::ok(true))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(500, format!("Failed to insert transfer record: {}", e))),
        ),
    }
}

#[derive(Debug, Deserialize)]
pub struct TransferHistoryQuery {
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

/// 查询本地传输历史记录
/// 取消指定文件传输或流式传输任务
pub async fn cancel_transfer_handler(
    State(state): State<Arc<DaemonState>>,
    axum::extract::Path(transfer_id): axum::extract::Path<String>,
) -> (StatusCode, Json<ApiResponse<bool>>) {
    // 1. 触发协作式取消 Token（中止流式管道）
    {
        let tokens = state.transfer_tokens.lock().unwrap();
        if let Some(token) = tokens.get(&transfer_id) {
            token.cancel();
        }
    }

    // 2. 如果是分块上传会话，清理会话并移除临时 .part 文件
    {
        let mut uploads = state.chunk_uploads.lock().unwrap();
        if let Some(session) = uploads.remove(&transfer_id) {
            if session.part_path.exists() {
                let _ = std::fs::remove_file(&session.part_path);
            }
        }
    }

    // 3. 更新 SQLite 记录为 canceled
    {
        let now = chrono::Utc::now().timestamp();
        let conn = state.conn.lock().unwrap();
        let _ = conn.execute(
            "UPDATE transfers SET status = 'canceled', completed_at = ?1 WHERE id = ?2",
            rusqlite::params![now, transfer_id],
        );
    }

    // 4. 清理活动任务展示
    {
        let mut task_guard = state.active_task.write().unwrap();
        if let Some(ref t) = *task_guard {
            if t.task_id == transfer_id {
                *task_guard = None;
            }
        }
    }

    // 5. 发送 WebSocket 广播通知
    let _ = state.ws_sender.send(WsServerMessage::FileTransferProgress {
        transfer_id: transfer_id.clone(),
        bytes_transferred: 0,
        total_bytes: 0,
        speed_bytes_sec: 0,
        file_name: Some("已取消".to_string()),
        group_id: None,
    });

    (StatusCode::OK, Json(ApiResponse::ok(true)))
}

pub async fn get_transfer_history_handler(
    State(state): State<Arc<DaemonState>>,
    Query(query): Query<TransferHistoryQuery>,
) -> (StatusCode, Json<ApiResponse<Vec<TransferRecordDto>>>) {
    let limit = query.limit.unwrap_or(50);
    let offset = query.offset.unwrap_or(0);
    let conn = state.read_conn.lock().unwrap();
    match MeshDatabase::get_transfer_history(&conn, limit, offset) {
        Ok(list) => (StatusCode::OK, Json(ApiResponse::ok(list))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(500, format!("Failed to query transfer history: {}", e))),
        ),
    }
}

pub async fn delete_transfer_history_handler(
    State(state): State<Arc<DaemonState>>,
    axum::extract::Path(id): axum::extract::Path<String>,
) -> (StatusCode, Json<ApiResponse<bool>>) {
    let conn = state.conn.lock().unwrap();
    match MeshDatabase::delete_transfer_history(&conn, &id) {
        Ok(_) => (StatusCode::OK, Json(ApiResponse::ok(true))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(500, format!("Failed to delete transfer record: {}", e))),
        ),
    }
}

pub async fn clear_transfer_history_handler(
    State(state): State<Arc<DaemonState>>,
) -> (StatusCode, Json<ApiResponse<bool>>) {
    let conn = state.conn.lock().unwrap();
    match MeshDatabase::clear_transfer_history(&conn) {
        Ok(_) => (StatusCode::OK, Json(ApiResponse::ok(true))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(500, format!("Failed to clear transfer history: {}", e))),
        ),
    }
}

#[derive(Debug, Deserialize)]
pub struct SendTransferRequest {
    pub target_ip: String,
    pub target_port: u16,
    pub candidate_ips: Option<Vec<String>>,
    pub file_path: String,
    pub relative_path: Option<String>,
    pub target_dir: Option<String>,
    pub client_mac: Option<String>,
    pub client_name: Option<String>,
    pub peer_name: Option<String>,
    pub group_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SendTransferItemResult {
    pub transfer_id: String,
    pub file_name: String,
    pub file_size: u64,
    pub success: bool,
    pub error: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SendTransferResponse {
    pub success: bool,
    pub total_files: usize,
    pub total_bytes: u64,
    pub items: Vec<SendTransferItemResult>,
    pub message: String,
}

/// 核心标准任务接口：由本机 Rust 调度将本地物理文件或整个目录流式投送至局域网对端
pub async fn send_transfer_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<SendTransferRequest>,
) -> (StatusCode, Json<ApiResponse<SendTransferResponse>>) {
    let source_path = PathBuf::from(&payload.file_path);
    if !source_path.exists() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::err(400, format!("指定文件或目录不存在: {}", payload.file_path))),
        );
    }

    let mut candidate_urls = Vec::new();
    let target_host = if payload.target_ip.contains(':') && !payload.target_ip.starts_with('[') {
        format!("[{}]", payload.target_ip)
    } else {
        payload.target_ip.clone()
    };
    candidate_urls.push(format!("http://{}:{}", target_host, payload.target_port));
    if let Some(ref candidates) = payload.candidate_ips {
        for ip in candidates {
            let trimmed = ip.trim();
            if !trimmed.is_empty() && trimmed != payload.target_ip {
                let cand_host = if trimmed.contains(':') && !trimmed.starts_with('[') {
                    format!("[{}]", trimmed)
                } else {
                    trimmed.to_string()
                };
                candidate_urls.push(format!("http://{}:{}", cand_host, payload.target_port));
            }
        }
    }

    let client = reqwest::Client::builder()
        .no_proxy()
        .pool_idle_timeout(std::time::Duration::from_secs(30))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let mut files_to_send: Vec<(PathBuf, String, Option<String>)> = Vec::new();
    tracing::info!(
        "[TRANSFER_SEND] Starting send_transfer: file_path={:?}, target={}:{}, candidate_urls={:?}",
        payload.file_path,
        payload.target_ip,
        payload.target_port,
        candidate_urls
    );

    if source_path.is_dir() {
        // 优先尝试零临时落地的 Tar+Zstd 极速工程流式打包管道 (尤其针对 node_modules 与海量碎文件)
        let stream_req = mesh_protocol::rest::SendFolderStreamRequest {
            folder_path: payload.file_path.clone(),
            target_ip: payload.target_ip.clone(),
            target_port: payload.target_port,
            candidate_ips: payload.candidate_ips.clone(),
            target_dir: payload.target_dir.clone(),
            client_mac: payload.client_mac.clone(),
            client_name: payload.client_name.clone(),
            peer_name: payload.peer_name.clone(),
        };

        let (stream_status, stream_res) = crate::routes::archive_stream::send_folder_stream_handler(
            State(state.clone()),
            Json(stream_req),
        ).await;

        if stream_status.is_success() && stream_res.0.success {
            let data = stream_res.0.data.unwrap();
            return (
                StatusCode::OK,
                Json(ApiResponse::ok(SendTransferResponse {
                    success: true,
                    total_files: data.total_files,
                    total_bytes: data.uncompressed_bytes,
                    items: vec![SendTransferItemResult {
                        transfer_id: data.stream_id,
                        file_name: data.folder_name,
                        file_size: data.uncompressed_bytes,
                        success: true,
                        error: None,
                    }],
                    message: format!("已通过极速流式管道完成传输 (共 {} 项)", data.total_files),
                })),
            );
        } else {
            tracing::warn!("极速流式打包通道协商未果，平滑回退至常规逐项分片传输...");
        }

        let root_dir_name = source_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "folder".to_string());

        for entry in WalkDir::new(&source_path).into_iter().filter_map(|e| e.ok()) {
            if entry.file_type().is_file() {
                let p = entry.into_path();
                let sub_rel = p
                    .strip_prefix(&source_path)
                    .unwrap_or(&p)
                    .to_string_lossy()
                    .replace('\\', "/");
                let clean_sub = if sub_rel.starts_with('/') {
                    &sub_rel[1..]
                } else {
                    &sub_rel
                };
                let relative = format!("{}/{}", root_dir_name, clean_sub);
                let display = relative.clone();
                files_to_send.push((p, display, Some(relative)));
            }
        }
    } else {
        let display_name = payload
            .relative_path
            .clone()
            .unwrap_or_else(|| {
                source_path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "unnamed_file".to_string())
            });
        files_to_send.push((source_path.clone(), display_name, payload.relative_path.clone()));
    }

    if files_to_send.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::err(400, "待投送目录中未发现可传输的物理文件")),
        );
    }

    let mut results = Vec::new();
    let mut total_bytes = 0u64;
    let mut all_success = true;

    for (file_p, display_name, rel_path) in files_to_send {
        match execute_send_single_file(
            &state,
            &client,
            &candidate_urls,
            &file_p,
            &display_name,
            rel_path.as_deref(),
            payload.target_dir.as_deref(),
            payload.client_mac.as_deref(),
            payload.client_name.as_deref(),
            payload.peer_name.as_deref(),
            &payload.target_ip,
            payload.group_id.as_deref(),
        )
        .await
        {
            Ok(item) => {
                total_bytes += item.file_size;
                results.push(item);
            }
            Err(e) => {
                all_success = false;
                results.push(SendTransferItemResult {
                    transfer_id: String::new(),
                    file_name: display_name,
                    file_size: 0,
                    success: false,
                    error: Some(e),
                });
            }
        }
    }

    let total_files = results.len();
    let status_code = if all_success { StatusCode::OK } else { StatusCode::MULTI_STATUS };
    let msg = if all_success {
        format!("已成功投送 {} 个文件", total_files)
    } else {
        format!("投送完成但存在部分失败 (总数: {})", total_files)
    };

    (
        status_code,
        Json(ApiResponse::ok(SendTransferResponse {
            success: all_success,
            total_files,
            total_bytes,
            items: results,
            message: msg,
        })),
    )
}

async fn execute_send_single_file(
    state: &Arc<DaemonState>,
    client: &reqwest::Client,
    candidate_urls: &[String],
    file_path: &Path,
    display_name: &str,
    relative_path: Option<&str>,
    target_dir: Option<&str>,
    client_mac: Option<&str>,
    client_name: Option<&str>,
    peer_name: Option<&str>,
    peer_ip: &str,
    group_id: Option<&str>,
) -> Result<SendTransferItemResult, String> {
    state.active_transfers.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    struct TransferGuard(Arc<DaemonState>);
    impl Drop for TransferGuard {
        fn drop(&mut self) {
            self.0.active_transfers.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        }
    }
    let _transfer_guard = TransferGuard(state.clone());

    tracing::info!("[TRANSFER_SEND] Entering execute_send_single_file for: {:?}", file_path);
    let meta = std::fs::metadata(file_path)
        .map_err(|e| format!("无法读取文件元数据: {}", e))?;
    let total_size = meta.len();
    let file_name = file_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "unnamed_file".to_string());
    tracing::info!("[TRANSFER_SEND] File meta read: size={}, name={}", total_size, file_name);

    let chunk_size: u64 = 10 * 1024 * 1024; // 10MB 标准规范分片（Axum 层已解除 BodyLimit 限制）
    let total_chunks = if total_size == 0 { 1 } else { (total_size + chunk_size - 1) / chunk_size };

    let mut init_res: Option<(String, ChunkUploadInitResponse)> = None;
    let mut last_error = String::new();

    let init_payload = ChunkUploadInitRequest {
        file_name: file_name.clone(),
        total_size,
        total_chunks: total_chunks as usize,
        chunk_size,
        file_hash: None,
        target_dir: target_dir.map(|s| s.to_string()),
        relative_path: relative_path.map(|s| s.to_string()),
        client_mac: client_mac.map(|s| s.to_string()),
        client_name: client_name.map(|s| s.to_string()),
        group_id: group_id.map(|s| s.to_string()),
    };

    for base_url in candidate_urls {
        let init_url = format!("{}/api/v1/files/upload/init", base_url);
        tracing::info!("[TRANSFER_SEND] Attempting upload/init at: {}", init_url);
        let mut req = client
            .post(&init_url)
            .json(&init_payload)
            .timeout(std::time::Duration::from_secs(5));
        if let Some(mac) = client_mac {
            req = req.header("X-Client-MAC", mac);
        }
        tracing::info!("[TRANSFER_SEND] Awaiting req.send()...");
        match req.send().await {
            Ok(res) if res.status().is_success() => {
                tracing::info!("[TRANSFER_SEND] upload/init returned 200, parsing JSON response...");
                if let Ok(api_res) = res.json::<ApiResponse<ChunkUploadInitResponse>>().await {
                    if let Some(data) = api_res.data {
                        tracing::info!("[TRANSFER_SEND] upload/init parsed successfully: transfer_id={}", data.transfer_id);
                        init_res = Some((base_url.clone(), data));
                        break;
                    } else {
                        tracing::warn!("[TRANSFER_SEND] api_res.data is None: {:?}", api_res.message);
                    }
                } else {
                    tracing::warn!("[TRANSFER_SEND] Failed to parse ApiResponse<ChunkUploadInitResponse>");
                }
            }
            Ok(res) => {
                tracing::warn!("[TRANSFER_SEND] upload/init returned non-success status: {}", res.status());
                last_error = format!("HTTP {}", res.status());
            }
            Err(e) => {
                tracing::warn!("[TRANSFER_SEND] upload/init send failed: {}", e);
                last_error = e.to_string();
            }
        }
    }

    let (working_base_url, init_data) = match init_res {
        Some(pair) => pair,
        None => {
            tracing::error!("[TRANSFER_SEND] Failed to connect to peer for upload/init: {}", last_error);
            return Err(format!("无法连接对端建立投送握手通道: {}", last_error));
        }
    };

    let transfer_id = init_data.transfer_id;
    let resumed_offset = init_data.resumed_offset;
    let now = chrono::Utc::now().timestamp();
    tracing::info!(
        "[TRANSFER_SEND] upload/init success: transfer_id={}, resumed_offset={}, working_url={}",
        transfer_id,
        resumed_offset,
        working_base_url
    );

    // 在本机 SQLite 记录发送任务
    {
        let conn = state.conn.lock().unwrap();
        let _ = MeshDatabase::insert_transfer_record(
            &conn,
            &TransferRecordDto {
                id: transfer_id.clone(),
                direction: "send".to_string(),
                peer_id: None,
                peer_name: peer_name.unwrap_or(peer_ip).to_string(),
                peer_ip: Some(peer_ip.to_string()),
                file_name: display_name.to_string(),
                file_size: total_size,
                local_path: file_path.to_string_lossy().to_string(),
                status: "running".to_string(),
                error_msg: None,
                created_at: now,
                completed_at: None,
                group_id: group_id.map(|s| s.to_string()),
                item_type: Some("file".to_string()),
                text_content: None,
            },
        );
    }

    let mut file = std::fs::File::open(file_path)
        .map_err(|e| format!("打开物理文件失败: {}", e))?;

    let start_chunk = if chunk_size > 0 { resumed_offset / chunk_size } else { 0 };
    let mut sent_bytes = resumed_offset;
    let start_time = std::time::Instant::now();
    let chunk_url = format!("{}/api/v1/files/upload/chunk", working_base_url);
    tracing::info!(
        "[TRANSFER_SEND] Starting chunk loop: start_chunk={}, total_chunks={}, chunk_size={}",
        start_chunk,
        total_chunks,
        chunk_size
    );

    for i in start_chunk..total_chunks {
        let offset = i * chunk_size;
        tracing::info!("[TRANSFER_SEND] Processing chunk {}/{} (offset={})", i, total_chunks, offset);
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| format!("分片定位失败: {}", e))?;

        let bytes_to_read = if total_size > offset {
            std::cmp::min(chunk_size, total_size - offset) as usize
        } else {
            0
        };

        let mut buffer = vec![0u8; bytes_to_read];
        if bytes_to_read > 0 {
            file.read_exact(&mut buffer)
                .map_err(|e| format!("读取分片数据失败: {}", e))?;
        }

        let mut retries = 0;
        let mut chunk_ok = false;
        while !chunk_ok && retries <= 2 {
            let chunk_req = client
                .post(&chunk_url)
                .header("X-Transfer-ID", &transfer_id)
                .header("X-Chunk-Index", i.to_string())
                .header("X-Chunk-Offset", offset.to_string())
                .header("Content-Type", "application/octet-stream")
                .body(buffer.clone())
                .timeout(std::time::Duration::from_secs(120));

            tracing::info!("[TRANSFER_SEND] Sending chunk {} (bytes: {})...", i, buffer.len());
            match chunk_req.send().await {
                Ok(res) if res.status().is_success() => {
                    tracing::info!("[TRANSFER_SEND] Chunk {} sent successfully", i);
                    chunk_ok = true;
                }
                Ok(res) => {
                    retries += 1;
                    tracing::warn!("[TRANSFER_SEND] Chunk {} returned non-success HTTP {}: retries={}", i, res.status(), retries);
                    if retries > 2 {
                        let err_msg = format!("分片 {} 发送失败: HTTP {}", i, res.status());
                        let conn = state.conn.lock().unwrap();
                        let _ = MeshDatabase::update_transfer_status(
                            &conn,
                            &transfer_id,
                            "failed",
                            Some(&err_msg),
                            Some(chrono::Utc::now().timestamp()),
                        );
                        return Err(err_msg);
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                }
                Err(e) => {
                    retries += 1;
                    tracing::warn!("[TRANSFER_SEND] Chunk {} network error {}: retries={}", i, e, retries);
                    if retries > 2 {
                        let err_msg = format!("分片 {} 发送网络异常: {}", i, e);
                        let conn = state.conn.lock().unwrap();
                        let _ = MeshDatabase::update_transfer_status(
                            &conn,
                            &transfer_id,
                            "failed",
                            Some(&err_msg),
                            Some(chrono::Utc::now().timestamp()),
                        );
                        return Err(err_msg);
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                }
            }
        }

        sent_bytes += buffer.len() as u64;
        let elapsed = start_time.elapsed().as_secs_f64();
        let speed = if elapsed > 0.0 {
            ((sent_bytes - resumed_offset) as f64 / elapsed) as u64
        } else {
            0
        };

        // 通过 WebSocket 广播传输进度
        let _ = state.ws_sender.send(WsServerMessage::FileTransferProgress {
            transfer_id: transfer_id.clone(),
            bytes_transferred: sent_bytes,
            total_bytes: total_size,
            speed_bytes_sec: speed,
            file_name: Some(display_name.to_string()),
            group_id: group_id.map(|s| s.to_string()),
        });
    }

    // 结束分片校验
    let finish_url = format!("{}/api/v1/files/upload/finish", working_base_url);
    let finish_payload = serde_json::json!({ "transfer_id": transfer_id });
    let finish_res = client
        .post(&finish_url)
        .json(&finish_payload)
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await;

    let success = match finish_res {
        Ok(r) if r.status().is_success() => true,
        _ => false,
    };

    let complete_time = chrono::Utc::now().timestamp();
    {
        let conn = state.conn.lock().unwrap();
        if success {
            let _ = MeshDatabase::update_transfer_status(
                &conn,
                &transfer_id,
                "success",
                None,
                Some(complete_time),
            );
        } else {
            let _ = MeshDatabase::update_transfer_status(
                &conn,
                &transfer_id,
                "failed",
                Some("结束分片上传校验失败"),
                Some(complete_time),
            );
        }
    }

    if success {
        Ok(SendTransferItemResult {
            transfer_id,
            file_name: display_name.to_string(),
            file_size: total_size,
            success: true,
            error: None,
        })
    } else {
        Err("对端未能完成文件合并与校验".to_string())
    }
}

pub async fn add_share(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<AddShareRequest>,
) -> Json<ApiResponse<bool>> {
    if !addr.ip().is_loopback() {
        return Json(ApiResponse::err(403, "Forbidden: local only"));
    }
    // 规范化路径：处理 Windows 根盘符（如 "E:" -> "E:\"，"E:/" -> "E:\"）
    let mut norm_path = payload.path.trim().to_string();
    if norm_path.len() == 2 && norm_path.ends_with(':') {
        norm_path.push('\\');
    } else if norm_path.len() == 3 && norm_path.ends_with('/') {
        norm_path.pop();
        norm_path.push('\\');
    }

    let p = std::path::Path::new(&norm_path);
    if !p.exists() || !p.is_dir() {
        return Json(ApiResponse::err(400, "Directory does not exist or is not a folder"));
    }

    let dir_name = if let Some(n) = p.file_name() {
        n.to_string_lossy().to_string()
    } else {
        // Windows 根盘符（如 "E:\"）file_name 为空，使用盘符名作为名称
        norm_path.trim_end_matches(['\\', '/']).to_string()
    };

    // 1. Persist to SQLite shared_dirs table with child-subpath prevention & parent absorption
    let absorbed_paths = {
        let conn = state.conn.lock().unwrap();
        match MeshDatabase::add_managed_directory(&conn, &norm_path, &dir_name, payload.is_shared) {
            Ok(absorbed) => absorbed,
            Err(e) => {
                warn!("Failed to add managed directory: {}", e);
                return Json(ApiResponse::err(400, format!("{}", e)));
            }
        }
    };

    // 2. Update in-memory configuration (最小化持锁区间，绝不在持锁状态下执行任何磁盘遍历)
    let should_scan = {
        let mut cfg = state.config.lock().unwrap();
        // 移除已被父级吸收合并的子共享目录
        for abs in &absorbed_paths {
            cfg.shared_directories.retain(|x| x != abs);
        }

        if !cfg.shared_directories.contains(&norm_path) {
            cfg.shared_directories.push(norm_path.clone());
            true
        } else {
            false
        }
    };

    if should_scan {
        // 后台低优先级独立 OS 线程执行目录扫描、缩略图预热与知识库文档入队，确保 HTTP 响应毫秒级返回，并实时同步底部状态栏
        let state_bg = state.clone();
        let content_conn_ref = state.content_conn.clone();
        let path_clone = norm_path.clone();
        let dir_name_clone = dir_name.clone();
        let tg_ref = state.thumbnails.clone();
        let kb_ref = state.kb_worker.get().cloned();

        let _ = std::thread::Builder::new()
            .name("mesh-share-init".to_string())
            .spawn(move || {
                mesh_core::set_current_thread_priority_below_normal();
                let state_for_panic = state_bg.clone();
                let dir_for_panic = dir_name_clone.clone();
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                    state_bg.set_active_task(Some(ActiveTaskInfo {
                        task_id: "dir_scan".to_string(),
                        title: format!("正在扫描目录: {}", dir_name_clone),
                        progress: 0.0,
                        completed: 0,
                        total: 0,
                        status: "running".to_string(),
                        updated_at: chrono::Utc::now().timestamp_millis(),
                    }));

                    let scanned = DirectoryScanner::scan_and_index(&path_clone, &content_conn_ref).unwrap_or(0);
                    {
                        let guard = content_conn_ref.lock().unwrap_or_else(|e| e.into_inner());
                        if let Ok(cnt) = MeshDatabase::count_files(&guard) {
                            state_bg
                                .indexed_files_cache
                                .store(cnt, std::sync::atomic::Ordering::Relaxed);
                        }
                    }

                    state_bg.set_active_task(Some(ActiveTaskInfo {
                        task_id: "dir_scan".to_string(),
                        title: format!("正在入队深度解析与缩略图: {}", dir_name_clone),
                        progress: 0.5,
                        completed: scanned,
                        total: scanned,
                        status: "running".to_string(),
                        updated_at: chrono::Utc::now().timestamp_millis(),
                    }));

                    let _ = tg_ref.process_pending_thumbnails(&state_bg.content_read_conn);
                    if let Some(kb) = kb_ref {
                        kb.enqueue_directory(std::path::Path::new(&path_clone));
                    }

                    state_bg.set_active_task(Some(ActiveTaskInfo {
                        task_id: "dir_scan".to_string(),
                        title: format!("目录扫描完成: {}（{} 个文件）", dir_name_clone, scanned),
                        progress: 1.0,
                        completed: scanned,
                        total: scanned,
                        status: "completed".to_string(),
                        updated_at: chrono::Utc::now().timestamp_millis(),
                    }));
                }));

                if let Err(panic_err) = res {
                    tracing::error!(
                        "mesh-share-init panicked while initializing {}: {:?}",
                        dir_for_panic,
                        panic_err
                    );
                    state_for_panic.set_active_task(Some(ActiveTaskInfo {
                        task_id: "dir_scan".to_string(),
                        title: format!("目录扫描异常中断: {}", dir_for_panic),
                        progress: 1.0,
                        completed: 0,
                        total: 0,
                        status: "failed".to_string(),
                        updated_at: chrono::Utc::now().timestamp_millis(),
                    }));
                }
            });
    }
    Json(ApiResponse::ok(true))
}

pub async fn remove_share(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<RemoveShareRequest>,
) -> Json<ApiResponse<bool>> {
    if !addr.ip().is_loopback() {
        return Json(ApiResponse::err(403, "Forbidden: local only"));
    }
    let target_norm = MeshDatabase::normalize_path_for_compare(&payload.path);
    let mut removed_from_mem = false;
    {
        let mut cfg = state.config.lock().unwrap();
        if let Some(pos) = cfg.shared_directories.iter().position(|x| {
            x == &payload.path || MeshDatabase::normalize_path_for_compare(x) == target_norm
        }) {
            cfg.shared_directories.remove(pos);
            removed_from_mem = true;
        }
    }

    // 同步从 SQLite shared_dirs 移除（兼容路径大小写或尾斜杠差异）
    let removed_from_db = {
        let conn = state.conn.lock().unwrap();
        let existing = MeshDatabase::get_all_shared_directories(&conn).unwrap_or_default();
        let mut hit = false;
        for dir in existing {
            if dir.path == payload.path
                || MeshDatabase::normalize_path_for_compare(&dir.path) == target_norm
            {
                let _ = MeshDatabase::remove_shared_directory(&conn, &dir.path);
                hit = true;
            }
        }
        if !hit {
            let _ = MeshDatabase::remove_shared_directory(&conn, &payload.path);
        }
        hit
    };

    if removed_from_mem || removed_from_db {
        if payload.purge_data {
            let content_conn_ref = state.content_conn.clone();
            let thumb_dir = state.thumbnails.get_thumb_dir();
            let path_to_purge = payload.path.clone();
            let indexed_cache = state.indexed_files_cache.clone();

            let purge_res = tokio::task::spawn_blocking(move || {
                let conn = content_conn_ref.lock().unwrap();
                let res = MeshDatabase::purge_directory_index_and_thumbnails(
                    &conn,
                    &path_to_purge,
                    &thumb_dir,
                );
                if let Ok(cnt) = MeshDatabase::count_files(&conn) {
                    indexed_cache.store(cnt, std::sync::atomic::Ordering::Relaxed);
                }
                res
            })
            .await;

            match purge_res {
                Ok(Ok((files_cnt, thumbs_cnt))) => {
                    tracing::info!(
                        "Purged share data for [{}]: {} index records, {} thumbnail files removed",
                        payload.path, files_cnt, thumbs_cnt
                    );
                    // 异步刷新知识大厅缓存，立即移除被清理共享目录的主题与文档计数
                    crate::routes::kb::spawn_background_overview_refresh(state.clone());
                }
                Ok(Err(e)) => {
                    warn!("Failed to purge share data for [{}]: {}", payload.path, e);
                }
                Err(e) => {
                    warn!("Purge task join error for [{}]: {}", payload.path, e);
                }
            }
        }
        return Json(ApiResponse::ok(true));
    }
    Json(ApiResponse::err(404, "Shared directory not found"))
}

pub async fn trigger_scan(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<usize>> {
    let shares = {
        let cfg = state.config.lock().unwrap();
        cfg.shared_directories.clone()
    };

    let conn = state.content_conn.clone();
    let tg = state.thumbnails.clone();
    let mut total_indexed = 0;

    for share in shares {
        match DirectoryScanner::scan_and_index(&share, &conn) {
            Ok(count) => total_indexed += count,
            Err(e) => warn!("Failed scanning share {}: {}", share, e),
        }
    }

    // Process thumbnails for newly scanned files
    let conn_clone = conn.clone();
    tokio::task::spawn_blocking(move || {
        let _ = tg.process_pending_thumbnails(&conn_clone);
    });

    Json(ApiResponse::ok(total_indexed))
}

#[derive(Debug, Deserialize, Default)]
pub struct FileDownloadQuery {
    pub inline: Option<bool>,
}

pub async fn download_file_by_hash(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
    AxumPath(hash): AxumPath<String>,
    Query(query): Query<FileDownloadQuery>,
    headers: HeaderMap,
) -> Response {
    serve_file_by_hash(state, hash, query.inline.unwrap_or(false), headers, addr.ip().is_loopback()).await
}

pub async fn stream_file_by_hash(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
    AxumPath(hash): AxumPath<String>,
    headers: HeaderMap,
) -> Response {
    serve_file_by_hash(state, hash, true, headers, addr.ip().is_loopback()).await
}

fn parse_byte_range(range_header: &str, file_size: u64) -> Option<(u64, u64)> {
    let range_str = range_header.strip_prefix("bytes=")?;
    let first_range = range_str.split(',').next()?.trim();
    let (start_str, end_str) = first_range.split_once('-')?;

    if file_size == 0 {
        return None;
    }

    if start_str.is_empty() {
        // Suffix byte range: bytes=-500
        let suffix_len: u64 = end_str.parse().ok()?;
        if suffix_len == 0 {
            return None;
        }
        let start = file_size.saturating_sub(suffix_len);
        Some((start, file_size - 1))
    } else {
        let start: u64 = start_str.parse().ok()?;
        if start >= file_size {
            return None;
        }
        let end = if end_str.is_empty() {
            file_size - 1
        } else {
            end_str.parse::<u64>().ok()?.min(file_size - 1)
        };
        if start > end {
            return None;
        }
        Some((start, end))
    }
}

#[derive(Debug, Deserialize)]
pub struct UnifiedStreamQuery {
    pub path: Option<String>,
    pub hash: Option<String>,
    pub inline: Option<bool>,
}

pub async fn stream_file_unified(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
    Query(query): Query<UnifiedStreamQuery>,
    headers: HeaderMap,
) -> Response {
    let is_loopback = addr.ip().is_loopback();
    let inline = query.inline.unwrap_or(true);
    if let Some(hash) = query.hash {
        if !hash.trim().is_empty() {
            return serve_file_by_hash(state, hash, inline, headers, is_loopback).await;
        }
    }
    if let Some(path_str) = query.path {
        if !path_str.trim().is_empty() {
            let file_path = PathBuf::from(&path_str);
            if !is_loopback && !is_path_allowed_for_remote(&state, &file_path) {
                return StatusCode::FORBIDDEN.into_response();
            }
            let file_name = file_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "file".to_string());
            return serve_file_stream(file_path, file_name, inline, headers).await;
        }
    }
    StatusCode::BAD_REQUEST.into_response()
}

pub async fn serve_file_stream(
    file_path: PathBuf,
    file_name: String,
    inline: bool,
    headers: HeaderMap,
) -> Response {
    if !file_path.exists() {
        return StatusCode::NOT_FOUND.into_response();
    }

    let mut file = match tokio::fs::File::open(&file_path).await {
        Ok(f) => f,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };

    let file_size = match file.metadata().await {
        Ok(m) => m.len(),
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };

    let mime = mesh_core::detect_file_mime(&file_path, file_size);

    let safe_ascii_name: String = file_name
        .chars()
        .map(|c| if c.is_ascii_graphic() && c != '"' && c != '\\' { c } else { '_' })
        .collect();
    let disposition_type = if inline { "inline" } else { "attachment" };
    let disposition = format!("{}; filename=\"{}\"", disposition_type, safe_ascii_name);

    // 若为 PSD/PSB 且请求内嵌预览 (inline=true)，自动提取合并复合层为原尺寸高清 PNG 流
    if inline && mesh_core::is_psd_file(&file_path, Some(&mime)) {
        let render_path = file_path.clone();
        match tokio::task::spawn_blocking(move || mesh_core::render_psd_to_png(&render_path)).await {
            Ok(Ok(png_bytes)) => {
                let png_name = format!("{}.png", file_path.file_stem().and_then(|s| s.to_str()).unwrap_or("preview"));
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "image/png")
                    .header(header::CONTENT_LENGTH, png_bytes.len().to_string())
                    .header(header::CACHE_CONTROL, "public, max-age=86400")
                    .header(header::CONTENT_DISPOSITION, format!("inline; filename=\"{}\"", png_name))
                    .body(Body::from(png_bytes))
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            }
            Ok(Err(e)) => {
                tracing::warn!("Failed to render PSD composite to PNG: {:?}", e);
            }
            Err(e) => {
                tracing::warn!("PSD render task join error: {:?}", e);
            }
        }
    }

    if let Some(range_val) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        if let Some((start, end)) = parse_byte_range(range_val, file_size) {
            if file.seek(SeekFrom::Start(start)).await.is_err() {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
            let length = end - start + 1;
            let limited = file.take(length);
            let stream = ReaderStream::new(limited);
            let body = Body::from_stream(stream);

            return Response::builder()
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_TYPE, mime)
                .header(header::ACCEPT_RANGES, "bytes")
                .header(
                    header::CONTENT_RANGE,
                    format!("bytes {}-{}/{}", start, end, file_size),
                )
                .header(header::CONTENT_LENGTH, length.to_string())
                .header(header::CONTENT_DISPOSITION, disposition)
                .body(body)
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
        } else {
            return Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{}", file_size))
                .body(Body::empty())
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
        }
    }

    let stream = ReaderStream::new(file);
    let body = Body::from_stream(stream);

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, file_size.to_string())
        .header(header::CONTENT_DISPOSITION, disposition)
        .body(body)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn serve_file_by_hash(
    state: Arc<DaemonState>,
    hash: String,
    inline: bool,
    headers: HeaderMap,
    is_loopback: bool,
) -> Response {
    let file_info: Option<(String, String)> = {
        let conn = state.content_read_conn.lock().unwrap();
        let mut stmt = match conn.prepare("SELECT file_path, file_name FROM files WHERE file_hash = ?1") {
            Ok(s) => s,
            Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        };

        stmt.query_row(params![hash], |row| {
            let path: String = row.get(0)?;
            let name: String = row.get(1)?;
            Ok((path, name))
        })
        .ok()
    };

    let (path_str, file_name) = match file_info {
        Some(info) => info,
        None => {
            // 若本地 files 表未命中，回退查询远程挂载 mounted_files（支持 WebDAV/网盘照片在知识库“点击看原图”）
            let mounted_opt: Option<(String, String)> = {
                let core_conn = state.core_read_conn.lock().unwrap();
                core_conn
                    .query_row(
                        "SELECT mount_id, relative_path FROM mounted_files WHERE virtual_hash = ?1 LIMIT 1",
                        params![&hash],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .ok()
            };
            if let Some((mount_id, relative_path)) = mounted_opt {
                return crate::routes::mounts::get_mount_raw_file(
                    State(state),
                    AxumPath(mount_id),
                    Query(crate::routes::mounts::MountFileQuery {
                        path: relative_path,
                    }),
                    headers,
                )
                .await;
            }
            return StatusCode::NOT_FOUND.into_response();
        }
    };

    let file_path = PathBuf::from(path_str);
    if !is_loopback && !is_path_allowed_for_remote(&state, &file_path) {
        return StatusCode::FORBIDDEN.into_response();
    }
    serve_file_stream(file_path, file_name, inline, headers).await
}

#[derive(Debug, Deserialize, Default)]
pub struct ThumbnailQuery {
    pub size: Option<u32>,
}

pub async fn serve_static_thumbnail(
    State(state): State<Arc<DaemonState>>,
    AxumPath(filename): AxumPath<String>,
    Query(query): Query<ThumbnailQuery>,
) -> Response {
    if filename.contains('/') || filename.contains('\\') || filename.contains("..") {
        return StatusCode::BAD_REQUEST.into_response();
    }

    let filename = if query.size.unwrap_or(256) >= 512
        && filename.ends_with(".webp")
        && !filename.ends_with("_1024.webp")
    {
        format!("{}_1024.webp", filename.trim_end_matches(".webp"))
    } else {
        filename
    };

    let file_path = state.thumbnails.get_thumb_dir().join(&filename);
    if file_path.exists() {
        if let Ok(file) = tokio::fs::File::open(&file_path).await {
            let stream = ReaderStream::new(file);
            let body = Body::from_stream(stream);
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "image/webp")
                .header(header::CACHE_CONTROL, "public, max-age=604800, immutable")
                .body(body)
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
        }
    }

    // 若请求的是 1024x1024 高清相册缩略图且尚不存在，按需生成并落库
    if let Some(hash) = filename.strip_suffix("_1024.webp") {
        return generate_and_serve_hd_thumbnail(&state, hash).await;
    }

    // 若静态目录中尚未存在该 256x256 WebP，从文件名中反解 hash 进行按需补全生成
    if let Some(hash) = filename.strip_suffix(".webp") {
        return generate_and_serve_thumbnail(&state, hash).await;
    }

    StatusCode::NOT_FOUND.into_response()
}

#[derive(Debug, Deserialize)]
pub struct LocalTempThumbQuery {
    pub path: String,
    pub size: Option<u32>,
    pub gen: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct LocalThumbWindowRequest {
    pub gen: u64,
    pub paths: Vec<String>,
    pub size: Option<u32>,
}

pub async fn get_local_temp_thumbnail(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
    Query(query): Query<LocalTempThumbQuery>,
) -> Response {
    if !addr.ip().is_loopback() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let size = query.size.unwrap_or(256);
    if let Some(req_gen) = query.gen {
        if req_gen != state.thumbnails.current_temp_gen() {
            return (
                StatusCode::CONFLICT,
                [(header::CACHE_CONTROL, "no-store")],
            )
                .into_response();
        }
    }

    let file_path = PathBuf::from(&query.path);
    if !file_path.exists() || !file_path.is_file() {
        return StatusCode::NOT_FOUND.into_response();
    }

    if let Some(cached) = state.thumbnails.resolve_temp_thumbnail_path(&file_path, size) {
        if cached.exists() {
            if let Ok(file) = tokio::fs::File::open(&cached).await {
                let stream = ReaderStream::new(file);
                let body = Body::from_stream(stream);
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "image/webp")
                    .header(header::CACHE_CONTROL, "public, max-age=3600")
                    .body(body)
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            }
        }
    }

    let tg = state.thumbnails.clone();
    let req_gen = query.gen;
    let gen_res = tokio::task::spawn_blocking(move || {
        if let Some(g) = req_gen {
            if g != tg.current_temp_gen() {
                return Ok(None);
            }
        }
        tg.generate_temp_thumbnail(&file_path, size).map(Some)
    })
    .await;

    match gen_res {
        Ok(Ok(Some(out_path))) => {
            if let Ok(file) = tokio::fs::File::open(&out_path).await {
                let stream = ReaderStream::new(file);
                let body = Body::from_stream(stream);
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "image/webp")
                    .header(header::CACHE_CONTROL, "public, max-age=3600")
                    .body(body)
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            }
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
        Ok(Ok(None)) => (
            StatusCode::CONFLICT,
            [(header::CACHE_CONTROL, "no-store")],
        )
            .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

pub async fn prewarm_local_thumbnail_window(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
    Json(req): Json<LocalThumbWindowRequest>,
) -> (StatusCode, Json<ApiResponse<bool>>) {
    if !addr.ip().is_loopback() {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::err(403, "Forbidden: local only")),
        );
    }
    state.thumbnails.set_temp_gen(req.gen);
    let tg = state.thumbnails.clone();
    let size = req.size.unwrap_or(1024);
    let target_gen = req.gen;
    let paths: Vec<String> = req.paths.into_iter().take(16).collect();

    tokio::task::spawn_blocking(move || {
        for p in paths {
            if tg.current_temp_gen() != target_gen {
                break;
            }
            let _ = tg.generate_temp_thumbnail(Path::new(&p), size);
        }
    });

    (StatusCode::OK, Json(ApiResponse::ok(true)))
}

pub async fn get_file_thumbnail(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
    AxumPath(hash): AxumPath<String>,
    Query(query): Query<ThumbnailQuery>,
) -> Response {
    if !addr.ip().is_loopback() {
        let allowed = {
            let conn = state.content_read_conn.lock().unwrap();
            let mut stmt = conn.prepare("SELECT file_path FROM files WHERE file_hash = ?1").ok();
            let paths: Vec<String> = stmt
                .as_mut()
                .and_then(|s| {
                    s.query_map(params![&hash], |r| r.get::<_, String>(0))
                        .ok()
                        .map(|rows| rows.filter_map(|r| r.ok()).collect())
                })
                .unwrap_or_default();
            paths.iter().any(|p| is_path_allowed_for_remote(&state, Path::new(p)))
        };
        if !allowed {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    if query.size.unwrap_or(256) >= 512 {
        let hd_path = state.thumbnails.get_hd_thumbnail_path(&hash);
        if hd_path.exists() {
            if let Ok(file) = tokio::fs::File::open(&hd_path).await {
                let stream = ReaderStream::new(file);
                let body = Body::from_stream(stream);
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "image/webp")
                    .header(header::CACHE_CONTROL, "public, max-age=604800, immutable")
                    .body(body)
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            }
        }
        return generate_and_serve_hd_thumbnail(&state, &hash).await;
    }

    let thumb_path = state.thumbnails.get_thumbnail_path(&hash);
    if thumb_path.exists() {
        if let Ok(file) = tokio::fs::File::open(&thumb_path).await {
            let stream = ReaderStream::new(file);
            let body = Body::from_stream(stream);
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "image/webp")
                .header(header::CACHE_CONTROL, "public, max-age=604800, immutable")
                .body(body)
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
        }
    }

    generate_and_serve_thumbnail(&state, &hash).await
}

async fn generate_and_serve_hd_thumbnail(
    state: &Arc<DaemonState>,
    hash: &str,
) -> Response {
    let file_info: Option<(String, String)> = {
        let conn = state.content_read_conn.lock().unwrap();
        let mut stmt = match conn.prepare("SELECT file_path, mime_type FROM files WHERE file_hash = ?1") {
            Ok(s) => s,
            Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        };

        stmt.query_row(params![hash], |row| {
            let path: String = row.get(0)?;
            let mime: String = row.get(1)?;
            Ok((path, mime))
        })
        .ok()
    };

    if let Some((path_str, mime)) = file_info {
        let input_path = PathBuf::from(&path_str);
        if input_path.exists() && mime.starts_with("image/") {
            let tg = state.thumbnails.clone();
            let h = hash.to_string();
            let conn_ref = state.content_conn.clone();
            let in_path = input_path.clone();
            let in_mime = mime.clone();
            let res = tokio::task::spawn_blocking(move || {
                let gen_res = tg.generate_hd_thumbnail(&in_path, &h, &in_mime, Some(&conn_ref));
                if let Ok(ref hd_filename) = gen_res {
                    if let Ok(conn_guard) = conn_ref.lock() {
                        let _ = MeshDatabase::set_photo_hd_thumbnail(&conn_guard, &h, Some(hd_filename));
                    }
                }
                gen_res
            })
            .await;

            if let Ok(Ok(hd_filename)) = res {
                let out_path = state.thumbnails.get_thumb_dir().join(&hd_filename);
                if let Ok(file) = tokio::fs::File::open(&out_path).await {
                    let stream = ReaderStream::new(file);
                    let body = Body::from_stream(stream);
                    return Response::builder()
                        .status(StatusCode::OK)
                        .header(header::CONTENT_TYPE, "image/webp")
                        .header(header::CACHE_CONTROL, "public, max-age=604800, immutable")
                        .body(body)
                        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
                }
            }
        }
    }

    // 降级回 256x256 缩略图
    generate_and_serve_thumbnail(state, hash).await
}

async fn generate_and_serve_thumbnail(
    state: &Arc<DaemonState>,
    hash: &str,
) -> Response {
    let file_info: Option<(String, String)> = {
        let conn = state.content_read_conn.lock().unwrap();
        let mut stmt = match conn.prepare("SELECT file_path, mime_type FROM files WHERE file_hash = ?1") {
            Ok(s) => s,
            Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        };

        stmt.query_row(params![hash], |row| {
            let path: String = row.get(0)?;
            let mime: String = row.get(1)?;
            Ok((path, mime))
        })
        .ok()
    };

    if let Some((path_str, mime)) = file_info {
        let input_path = PathBuf::from(&path_str);
        if input_path.exists() && (mime.starts_with("image/") || mime.starts_with("video/") || mime.starts_with("audio/") || mesh_core::is_audio_file(&input_path)) {
            let tg = state.thumbnails.clone();
            let h = hash.to_string();
            let conn_ref = state.content_conn.clone();
            let in_path = input_path.clone();
            let in_mime = mime.clone();
            let res = tokio::task::spawn_blocking(move || {
                let gen_res = tg.generate_thumbnail(&in_path, &h, &in_mime);
                if let Ok(ref thumb_filename) = gen_res {
                    if let Ok(conn_guard) = conn_ref.lock() {
                        let _ = conn_guard.execute(
                            "UPDATE files SET thumbnail_file = ?1 WHERE file_hash = ?2",
                            params![thumb_filename, h],
                        );
                    }
                }
                gen_res
            })
            .await;

            if let Ok(Ok(thumb_filename)) = res {
                let out_path = state.thumbnails.get_thumb_dir().join(&thumb_filename);
                if let Ok(file) = tokio::fs::File::open(&out_path).await {
                    let stream = ReaderStream::new(file);
                    let body = Body::from_stream(stream);
                    return Response::builder()
                        .status(StatusCode::OK)
                        .header(header::CONTENT_TYPE, "image/webp")
                        .header(header::CACHE_CONTROL, "public, max-age=604800, immutable")
                        .body(body)
                        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
                }
            } else if mime.starts_with("video/") {
                // 视频解读失败：异步落盘回归为普通文件，绝不在 Tokio 异步线程等待内容库写锁
                let conn_fb = state.content_conn.clone();
                let h_fb = hash.to_string();
                let path_fb = input_path.clone();
                tokio::task::spawn_blocking(move || {
                    let fallback_mime = if mesh_core::is_probably_text_file(&path_fb) {
                        "text/plain"
                    } else {
                        "application/octet-stream"
                    };
                    if let Ok(guard) = conn_fb.lock() {
                        let _ = guard.execute(
                            "UPDATE files SET mime_type = ?1, thumbnail_file = 'none' WHERE file_hash = ?2",
                            params![fallback_mime, h_fb],
                        );
                    }
                });
            } else if mime.starts_with("audio/") || mesh_core::is_audio_file(&input_path) {
                // 若音频无本地内嵌封面导致即时生成失败，异步唤醒后台 Worker 重新获取封面
                let conn_fb = state.content_conn.clone();
                let h_fb = hash.to_string();
                tokio::task::spawn_blocking(move || {
                    if let Ok(guard) = conn_fb.lock() {
                        let _ = guard.execute(
                            "UPDATE music_enrich_tasks SET needs_cover = 1, status = 'pending', priority = 10 WHERE file_hash = ?1",
                            params![h_fb],
                        );
                        let _ = guard.execute(
                            "UPDATE files SET thumbnail_file = NULL WHERE file_hash = ?1",
                            params![h_fb],
                        );
                    }
                });
            }
        }
    }

    StatusCode::NOT_FOUND.into_response()
}

pub async fn browse_directory(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
    headers: HeaderMap,
    Json(req): Json<BrowseRequest>,
) -> (StatusCode, Json<ApiResponse<BrowseResponse>>) {
    let is_loopback = addr.ip().is_loopback();
    let header_mac = headers
        .get("X-Client-MAC")
        .or_else(|| headers.get("x-client-mac"))
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    let t_start = std::time::Instant::now();
    // 1. 获取所有受管目录列表
    let shared_dirs = {
        let conn = state.read_conn.lock().unwrap();
        match MeshDatabase::get_all_shared_directories(&conn) {
            Ok(dirs) if !dirs.is_empty() => dirs,
            _ => {
                let cfg = state.config.lock().unwrap();
                cfg.shared_directories
                    .iter()
                    .map(|p| {
                        let name = Path::new(p)
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| "share".to_string());
                        SharedDirectoryConfig {
                            path: p.clone(),
                            name,
                            enabled: true,
                            watch: true,
                            is_shared: true,
                            is_read_only: false,
                            is_writable: true,
                            write_mode: "all".to_string(),
                            allowed_macs: Vec::new(),
                            filter: Default::default(),
                        }
                    })
                    .collect()
            }
        }
    };

    let default_inbox = {
        let conn = state.read_conn.lock().unwrap();
        MeshDatabase::get_inbox_directory(&conn)
    };
    let default_inbox_str = default_inbox.to_string_lossy().to_string();

    // 2. 确定请求的目标路径
    let target_dir_str = match req.directory {
        Some(ref d) if !d.trim().is_empty() => d.trim().to_string(),
        _ => {
            // 如果未指定目录，优先取第一个启用的共享目录，若无则使用默认收件箱
            if let Some(first) = shared_dirs.iter().find(|d| d.enabled && (is_loopback || d.is_shared)) {
                first.path.clone()
            } else {
                default_inbox_str.clone()
            }
        }
    };

    let target_path = PathBuf::from(&target_dir_str);
    if !target_path.exists() || !target_path.is_dir() {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::err(404, format!("Directory not found: {}", target_dir_str))),
        );
    }

    let clean_target = canonical_clean_string(&target_path);
    let norm_target = MeshDatabase::normalize_dir_path(&clean_target);
    let cmp_target = MeshDatabase::normalize_path_for_compare(&clean_target);

    // 3. 安全检查：远端请求必须位于某个 is_shared=true 的共享目录或系统收件箱之下；本机可浏览全盘任意合法目录
    let clean_inbox = canonical_clean_string(&default_inbox);
    let norm_inbox = MeshDatabase::normalize_dir_path(&clean_inbox);
    let cmp_inbox = MeshDatabase::normalize_path_for_compare(&clean_inbox);
    let is_inbox_path = !cmp_inbox.is_empty()
        && (cmp_target == cmp_inbox || cmp_target.starts_with(&format!("{}\\", cmp_inbox)));
    let matching_share = shared_dirs
        .iter()
        .filter(|s| s.enabled && (is_loopback || s.is_shared))
        .find(|s| {
            let cmp_s = MeshDatabase::normalize_path_for_compare(&canonical_clean_string(Path::new(&s.path)));
            !cmp_s.is_empty() && (cmp_target == cmp_s || cmp_target.starts_with(&format!("{}\\", cmp_s)))
        });

    let is_mobile_allowed_drive = !is_loopback && is_path_inside_allowed_mobile_drives(&state, &target_path);

    if !is_loopback && !is_mobile_allowed_drive && !is_inbox_path && matching_share.is_none() {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::err(403, "Access denied: Directory is outside shared boundaries")),
        );
    }

    // 3.5 L1 本机免索引实时直读分支（Loopback 或手机端已授权盘符，且不在受管索引目录/收件箱内）
    if (is_loopback || is_mobile_allowed_drive) && !is_inbox_path && matching_share.is_none() {
        let include_files = req.include_files.unwrap_or(true);
        let offset = req.offset.unwrap_or(0);
        let limit = req.limit.unwrap_or(200).clamp(1, 1000);
        let (node_id, node_name) = {
            let cfg = state.config.lock().unwrap();
            (cfg.node_id.clone(), cfg.node_name.clone())
        };

        let mut subdirectories = Vec::new();
        let mut raw_files: Vec<(String, PathBuf, u64, Option<String>)> = Vec::new();

        if let Ok(entries) = std::fs::read_dir(&target_path) {
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(file_type) = entry.file_type() else {
                    continue;
                };
                let name_str = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if name_str.is_empty() || DirectoryScanner::is_ignored_path(&path) {
                    continue;
                }

                if file_type.is_dir() {
                    let modified_at = entry
                        .metadata()
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_millis() as i64)
                        .unwrap_or(0);
                    let (item_count, is_empty) = match std::fs::read_dir(&path) {
                        Ok(mut sub_entries) => {
                            let has_item = sub_entries.any(|e| {
                                e.ok()
                                    .map(|en| !DirectoryScanner::is_system_or_hidden(&en.file_name().to_string_lossy()))
                                    .unwrap_or(false)
                            });
                            if has_item { (1, false) } else { (0, true) }
                        }
                        Err(_) => (0, true),
                    };
                    subdirectories.push(FolderEntryDto {
                        name: name_str.to_string(),
                        path: path.to_string_lossy().to_string(),
                        modified_at,
                        item_count,
                        is_empty,
                    });
                } else if file_type.is_file() && include_files {
                    let meta = entry.metadata().ok();
                    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                    let created_at = meta
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .and_then(|d| chrono::DateTime::from_timestamp_millis(d.as_millis() as i64))
                        .map(|dt| dt.to_rfc3339());
                    raw_files.push((name_str.to_string(), path, size, created_at));
                }
            }
        }

        subdirectories.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        raw_files.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));

        // 零成本顺带同步 L1 当前层直属条目到快搜库（仅首屏且非根盘高噪目录时异步写入）
        if offset == 0 && include_files {
            let mut sync_entries: Vec<mesh_core::QuickDirEntryInput> =
                Vec::with_capacity(subdirectories.len() + raw_files.len());
            for sub in &subdirectories {
                let is_ignored_dir = sub
                    .name
                    .chars()
                    .next()
                    .map(|c| c == '.' || c == '$')
                    .unwrap_or(false)
                    || mesh_core::QuickIndexDb::is_quick_ignored_dir_name(&sub.name);
                if !is_ignored_dir {
                    sync_entries.push(mesh_core::QuickDirEntryInput {
                        path: sub.path.clone(),
                        name: sub.name.clone(),
                        ext: String::new(),
                        is_dir: true,
                        size: 0,
                        mtime: sub.modified_at,
                    });
                }
            }
            for (fname, fpath, fsize, fcreated) in &raw_files {
                if !mesh_core::QuickIndexDb::is_quick_ignored_file(fpath, fname) {
                    let ext = fpath
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_lowercase();
                    let mtime = fcreated
                        .as_deref()
                        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                        .map(|d| d.timestamp_millis())
                        .unwrap_or(0);
                    sync_entries.push(mesh_core::QuickDirEntryInput {
                        path: fpath.to_string_lossy().to_string(),
                        name: fname.clone(),
                        ext,
                        is_dir: false,
                        size: *fsize,
                        mtime,
                    });
                }
            }
            let dir_mtime = target_path
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            let dir_sync_str = target_dir_str.clone();
            let qconn = state.quick_conn.clone();
            tokio::task::spawn_blocking(move || {
                if let Ok(guard) = qconn.lock() {
                    let _ = mesh_core::QuickIndexDb::sync_dir_entries(
                        &guard,
                        &dir_sync_str,
                        &sync_entries,
                        dir_mtime,
                    );
                }
            });
        }

        let total_subdirectories = subdirectories.len();
        let total_files = raw_files.len();
        let has_more = offset.saturating_add(limit) < total_files;

        let files: Vec<SearchResultItem> = raw_files
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|(file_name, path, file_size, created_at)| {
                let mime_type = mesh_core::detect_file_mime(&path, file_size);
                let file_path = path.to_string_lossy().to_string();
                let is_thumb_eligible = mime_type.starts_with("image/")
                    || mime_type.starts_with("video/")
                    || mesh_core::psd_helper::is_psd_file(&path, Some(&mime_type));
                let thumbnail_url = if is_thumb_eligible {
                    let encoded: String = url::form_urlencoded::byte_serialize(file_path.as_bytes()).collect();
                    Some(format!("/api/v1/local/thumbnail?path={}", encoded))
                } else {
                    None
                };
                SearchResultItem {
                    file_hash: String::new(),
                    file_name,
                    file_path,
                    file_size,
                    mime_type,
                    source_node_id: node_id.clone(),
                    source_node_name: node_name.clone(),
                    score: 1.0,
                    snippet: None,
                    created_at,
                    thumbnail_url,
                    download_url: None,
                    movie_title: None,
                    music_meta: None,
                    has_lyrics: None,
                    image_width: None,
                    image_height: None,
                    photo_meta: None,
                    source_kind: None,
                    is_dir: Some(false),
                }
            })
            .collect();

        let parent_path = target_path
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .filter(|s| !s.is_empty());

        return (
            StatusCode::OK,
            Json(ApiResponse::ok(BrowseResponse {
                current_path: target_dir_str,
                parent_path: parent_path.clone(),
                is_share_root: parent_path.is_none(),
                is_writable: true,
                subdirectories,
                files,
                total_files,
                total_subdirectories,
                has_more,
                music_summary: None,
                index_status: Some("unindexed".to_string()),
                managed_root: None,
            })),
        );
    }

    // 4. 判定是否为共享根目录及计算父级目录
    let (is_share_root, parent_path) = if is_inbox_path {
        if cmp_target == cmp_inbox {
            (true, None)
        } else {
            let parent = target_path.parent().map(|p| p.to_string_lossy().to_string());
            (false, parent)
        }
    } else if let Some(share) = matching_share {
        let cmp_s = MeshDatabase::normalize_path_for_compare(&canonical_clean_string(Path::new(&share.path)));
        if cmp_target == cmp_s {
            (true, None)
        } else {
            let parent = target_path.parent().map(|p| p.to_string_lossy().to_string());
            (false, parent)
        }
    } else {
        (false, None)
    };

    let compiled_filter = matching_share.as_ref().map(|s| mesh_core::CompiledPathFilter::new(&s.filter));
    let share_root_p = matching_share.as_ref().map(|s| Path::new(&s.path));

    // 检查目标目录是否命中共享过滤规则（第一关：共享根目录本身绝不拦截过滤）
    if !is_share_root {
        if let (Some(root), Some(filter)) = (share_root_p, &compiled_filter) {
            if filter.is_current_dir_excluded(root, &target_path) {
                return (
                    StatusCode::FORBIDDEN,
                    Json(ApiResponse::err(403, "Access denied: Directory is filtered out by share filter rules")),
                );
            }
        }
    }

    // 为当前打开目录创建作用域剪枝上下文（第二关：推断父级并锁定当前层级直属排除规则）
    let dir_filter_ctx = if let (Some(root), Some(filter)) = (share_root_p, &compiled_filter) {
        Some(filter.create_dir_context(root, &target_path))
    } else {
        None
    };

    // 5. 鉴权：当前目录是否可写
    let is_writable = if is_inbox_path {
        true
    } else {
        let conn = state.read_conn.lock().unwrap();
        MeshDatabase::check_directory_write_permission(
            &conn,
            &target_dir_str,
            header_mac.as_deref(),
        )
        .map(|res| res.is_ok())
        .unwrap_or(false)
    };

    // 6. 物理直读当前目录下的子文件夹（轻量级，绝不进入嵌套深读）
    let mut subdirectories = Vec::new();
    let mut physical_has_files = false;

    if let Ok(entries) = std::fs::read_dir(&target_path) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };

            let is_dir = file_type.is_dir();
            let file_name_os = path.file_name();
            let name_str = file_name_os.and_then(|n| n.to_str()).unwrap_or("");
            if name_str.is_empty() {
                continue;
            }

            let is_ignored = if let Some(ref ctx) = dir_filter_ctx {
                ctx.is_child_ignored(name_str, is_dir)
            } else {
                DirectoryScanner::is_ignored_path(&path)
            };
            if is_ignored {
                continue;
            }

            if is_dir {
                let name = name_str.to_string();
                let modified_at = entry
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);

                // 毫秒级探测该子目录是否为空：一旦找到首个有效非隐藏项即刻退出（O(1) 绝不深遍历）
                let (item_count, is_empty) = match std::fs::read_dir(&path) {
                    Ok(mut sub_entries) => {
                        let has_item = sub_entries.any(|e| {
                            if let Ok(entry) = e {
                                !DirectoryScanner::is_system_or_hidden(&entry.file_name().to_string_lossy())
                            } else {
                                false
                            }
                        });
                        if has_item {
                            (1, false)
                        } else {
                            (0, true)
                        }
                    }
                    Err(_) => (0, true),
                };

                subdirectories.push(FolderEntryDto {
                    name,
                    path: path.to_string_lossy().to_string(),
                    modified_at,
                    item_count,
                    is_empty,
                });
            } else if file_type.is_file() {
                physical_has_files = true;
            }
        }
    }

    // 子文件夹按名称字母自然排序（不区分大小写）
    subdirectories.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    let total_subdirectories = subdirectories.len();
    let t_after_subdirs = t_start.elapsed();

    // 7. 处理直属文件列表并结合数据库分页读取
    let include_files = req.include_files.unwrap_or(true);
    let offset = req.offset.unwrap_or(0);
    let limit = req.limit.unwrap_or(200).clamp(1, 1000);

    let t_point0 = std::time::Instant::now();
    let (node_id, node_name) = {
        let cfg = state.config.lock().unwrap();
        (cfg.node_id.clone(), cfg.node_name.clone())
    };
    let t_point1 = std::time::Instant::now();

    let mut files = Vec::new();
    let mut total_files = 0usize;
    let mut t_after_sync = t_after_subdirs;

    if include_files {
        // 将当前浏览目录设为后台缩略图与图片元数据提取队列的最高优先级目录
        state.thumbnails.set_priority_dir(Some(norm_target.clone()));
        let t_point2 = std::time::Instant::now();

        // 检查当前目录在数据库中的同步状态 (dir_mtime)
        let disk_mtime = target_path
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let t_point3 = std::time::Instant::now();

        let (db_mtime, db_count) = {
            let conn = state.content_read_conn.lock().unwrap();
            let m = MeshDatabase::get_directory_mtime(&conn, &norm_target);
            let c = MeshDatabase::count_direct_files(&conn, &norm_target).unwrap_or(0);
            (m, c)
        };
        let t_point4 = std::time::Instant::now();

        tracing::debug!(
            "time breakdown: cfg={:?}, prio={:?}, disk_mtime={:?}, read_conn_and_queries={:?}",
            t_point1.duration_since(t_point0),
            t_point2.duration_since(t_point1),
            t_point3.duration_since(t_point2),
            t_point4.duration_since(t_point3)
        );

        // 若磁盘 mtime 变化或库中尚无记录且磁盘有文件，执行增量对齐
        let need_sync = (db_mtime != Some(disk_mtime) || (db_count == 0 && physical_has_files)) && disk_mtime > 0;
        tracing::debug!(
            "browse sync check: need_sync={}, db_mtime={:?}, disk_mtime={}, db_count={}, physical_has_files={}",
            need_sync,
            db_mtime,
            disk_mtime,
            db_count,
            physical_has_files
        );

        if need_sync {
            let conn_ref = state.content_conn.clone();
            let target_clone = target_path.clone();
            let dir_str = target_dir_str.clone();
            let sync_batch = limit.min(60);

            // 首屏请求仅同步对齐前 60 个文件（毫秒级返回），并设置 2000ms 超时保护，杜绝任何磁盘 I/O 阻塞主交互
            let remainder = match tokio::time::timeout(
                std::time::Duration::from_millis(2000),
                tokio::task::spawn_blocking(move || {
                    DirectoryScanner::ensure_direct_files_indexed(&target_clone, &conn_ref, sync_batch)
                }),
            )
            .await
            {
                Ok(Ok(rem)) => rem,
                _ => Vec::new(),
            };

            if !remainder.is_empty() {
                let conn_bg = state.content_conn.clone();
                let tg_bg = state.thumbnails.clone();
                tokio::task::spawn_blocking(move || {
                    let _ = DirectoryScanner::batch_index_files(&remainder, &conn_bg);
                    if let Ok(guard) = conn_bg.lock() {
                        let _ = MeshDatabase::upsert_directory_mtime(&guard, &dir_str, disk_mtime);
                    }
                    tg_bg.wake_feeder();
                });
            } else if let Ok(guard) = state.content_conn.try_lock() {
                let _ = MeshDatabase::upsert_directory_mtime(&guard, &dir_str, disk_mtime);
            }
        }
        t_after_sync = t_start.elapsed();

        // 异步更新相册访问时间戳，绝不阻塞直读查询
        if offset == 0 {
            let conn_bg = state.content_conn.clone();
            let norm_bg = norm_target.clone();
            tokio::task::spawn_blocking(move || {
                if let Ok(guard) = conn_bg.lock() {
                    MeshDatabase::touch_directory_photos_access(&guard, &norm_bg);
                }
            });
        }

        // 从独立只读连接亚毫秒级聚合读取当前页、总数、音频元数据与图片 EXIF，WAL 零等待
        let (db_total, db_page, enriched_map, photo_meta_map) = {
            let conn = state.content_read_conn.lock().unwrap();
            let total = if db_count > 0 && !need_sync {
                db_count
            } else {
                MeshDatabase::count_direct_files(&conn, &norm_target).unwrap_or(0)
            };
            let page = MeshDatabase::get_direct_files_page(&conn, &norm_target, limit, offset).unwrap_or_default();

            // 预查本页音频任务表中已识别并清洗的元数据 (歌手与歌名)
            let audio_hashes: Vec<String> = page
                .iter()
                .filter(|(_, name, _, _, mime, _, _, _, _, _)| mime.starts_with("audio/") || mesh_core::is_audio_file(Path::new(name)))
                .map(|(hash, _, _, _, _, _, _, _, _, _)| hash.clone())
                .collect();

            let mut en_map = std::collections::HashMap::new();
            if !audio_hashes.is_empty() {
                for chunk in audio_hashes.chunks(50) {
                    let placeholders = chunk.iter().map(|_| "?").collect::<Vec<_>>().join(",");
                    let sql = format!("SELECT file_hash, artist, title FROM music_enrich_tasks WHERE file_hash IN ({})", placeholders);
                    if let Ok(mut stmt) = conn.prepare(&sql) {
                        let params: Vec<&dyn rusqlite::ToSql> = chunk.iter().map(|h| h as &dyn rusqlite::ToSql).collect();
                        if let Ok(rows) = stmt.query_map(&params[..], |row| {
                            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))
                        }) {
                            for r in rows.flatten() {
                                if !r.1.is_empty() || !r.2.is_empty() {
                                    en_map.insert(r.0, (r.1, r.2));
                                }
                            }
                        }
                    }
                }
            }

            // 预查本页图片 EXIF / GPS / 相机参数元数据
            let image_hashes: Vec<String> = page
                .iter()
                .filter(|(_, _, _, _, mime, _, _, _, _, _)| mime.starts_with("image/"))
                .map(|(hash, _, _, _, _, _, _, _, _, _)| hash.clone())
                .collect();

            let p_map = if !image_hashes.is_empty() {
                MeshDatabase::get_photo_metadata_batch(&conn, &image_hashes)
            } else {
                std::collections::HashMap::new()
            };

            (total, page, en_map, p_map)
        };

        total_files = db_total;
        let mut photo_meta_map = photo_meta_map;

        let mut has_pending_media = false;
        let thumb_dir = state.thumbnails.get_thumb_dir();

        for (hash, name, path, size, mut mime, modified, thumb, db_w, db_h, movie_title) in db_page {
            let p = Path::new(&path);
            let is_file_ignored = if let Some(ref ctx) = dir_filter_ctx {
                ctx.is_child_ignored(&name, false)
            } else {
                DirectoryScanner::is_ignored_path(p)
            };
            if is_file_ignored {
                continue;
            }

            let is_psd = mesh_core::is_psd_file(Path::new(&name), Some(&mime));
            if is_psd && !mime.starts_with("image/") {
                mime = "image/vnd.adobe.photoshop".to_string();
            }

            // 纠正误判的 TypeScript/代码文件与已失败视频回归
            if (name.ends_with(".d.ts") || name.ends_with(".ts") || name.ends_with(".tsx")) && mime == "video/mp2t" {
                if !mesh_core::is_mpeg_ts_file(p) {
                    mime = "application/typescript".to_string();
                }
            }
            if mime.starts_with("video/") && thumb.as_deref() == Some("FAILED") {
                // 存量库中已截帧/解读失败的视频，自动在浏览流中回归为普通文件
                mime = if mesh_core::is_probably_text_file(p) {
                    "text/plain".to_string()
                } else {
                    "application/octet-stream".to_string()
                };
            }
            let is_audio = mime.starts_with("audio/") || mesh_core::is_audio_file(Path::new(&name));
            let is_image = mime.starts_with("image/") || is_psd;
            let is_visual = is_image || mime.starts_with("video/");
            let is_media = is_visual || is_audio;
            let thumb_url = if is_media {
                match &thumb {
                    Some(t) if !t.is_empty() && t != "FAILED" && t != "none" => {
                        let tp = thumb_dir.join(t);
                        if tp.exists() {
                            Some(format!("/static/thumbnails/{}", t))
                        } else {
                            // 物理文件不存在（被用户删除或清理），自动降级到动态生成接口触发平滑自愈
                            Some(format!("/api/v1/files/{}/thumbnail", hash))
                        }
                    }
                    Some(t) if t == "FAILED" || t == "none" => None,
                    _ => {
                        if is_visual {
                            has_pending_media = true;
                        }
                        Some(format!("/api/v1/files/{}/thumbnail", hash))
                    }
                }
            } else {
                None
            };

            // 100% 从 SQLite 现成表读取图片 EXIF 元数据与真实宽高，绝不在 HTTP 请求中同步打开图片文件读盘
            let photo_meta = if is_image {
                let pm = photo_meta_map.remove(&hash);
                if pm.is_none() {
                    has_pending_media = true;
                }
                pm
            } else {
                None
            };

            let (mut image_width, mut image_height) = if let Some(ref pm) = photo_meta {
                match (pm.width, pm.height) {
                    (Some(w), Some(h)) if w > 0 && h > 0 => (Some(w), Some(h)),
                    _ => (db_w.filter(|&w| w > 0), db_h.filter(|&h| h > 0)),
                }
            } else {
                let w_opt = db_w.filter(|&w| w > 0);
                let h_opt = db_h.filter(|&h| h > 0);
                if is_visual && (w_opt.is_none() || h_opt.is_none()) {
                    has_pending_media = true;
                }
                (w_opt, h_opt)
            };

            // 针对 PSD 文件尺寸的防御性自愈：如果历史记录里的尺寸异常偏小 (<= 256)，微秒级探测原图真实尺寸修正
            if is_psd && (image_width.unwrap_or(0) <= 256 || image_height.unwrap_or(0) <= 256) {
                if let Some((real_w, real_h)) = mesh_core::probe_psd_dimensions(&path) {
                    image_width = Some(real_w);
                    image_height = Some(real_h);
                }
            }

            let dl_url = format!("/api/v1/files/{}/download", hash);
            let created_at_str = chrono::DateTime::from_timestamp_millis(modified)
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_default();

            let (music_meta, has_lyrics) = if is_audio {
                let lrc_exists = mesh_core::find_adjacent_lrc(Path::new(&path)).is_some();
                let (final_artist, final_title) = if let Some((db_art, db_tit)) = enriched_map.get(&hash) {
                    let mut art_str = db_art.trim().to_string();
                    let mut tit_str = db_tit.trim().to_string();
                    if tit_str.contains('-') || tit_str.contains('—') || tit_str == "母带" || art_str.is_empty() {
                        let (c_art, c_tit) = mesh_core::sanitize_music_title(&name);
                        if !c_tit.is_empty() {
                            tit_str = c_tit;
                        }
                        if art_str.is_empty() && !c_art.is_empty() {
                            art_str = c_art;
                        }
                    }
                    let a = if !art_str.is_empty() { Some(art_str) } else { None };
                    let t = if !tit_str.is_empty() { Some(tit_str) } else { None };
                    (a, t)
                } else {
                    let (artist_guess, title_guess) = mesh_core::sanitize_music_title(&name);
                    let a = if !artist_guess.is_empty() { Some(artist_guess) } else { None };
                    let t = if !title_guess.is_empty() { Some(title_guess) } else { None };
                    (a, t)
                };
                let meta_item = MusicMetaItem {
                    title: final_title,
                    artist: final_artist,
                    album: None,
                    has_lyrics: lrc_exists,
                };
                (Some(meta_item), Some(lrc_exists))
            } else {
                (None, None)
            };

            files.push(SearchResultItem {
                file_hash: hash,
                file_name: name,
                file_path: path,
                file_size: size,
                mime_type: mime,
                source_node_id: node_id.clone(),
                source_node_name: node_name.clone(),
                score: 1.0,
                snippet: None,
                created_at: Some(created_at_str),
                thumbnail_url: thumb_url,
                download_url: Some(dl_url),
                music_meta,
                movie_title,
                has_lyrics,
                image_width,
                image_height,
                photo_meta,
                source_kind: Some("deep_indexed".to_string()),
                is_dir: Some(false),
            });
        }

        if has_pending_media || need_sync {
            state.thumbnails.wake_feeder();
        }
    }

    let has_more = (offset + files.len()) < total_files;

    let music_summary = if total_files == 0 {
        None
    } else {
        let (audio_total, dir_pending_tasks, unindexed_cnt) = {
            if let Ok(guard) = state.content_read_conn.lock() {
                let aud_cnt: usize = guard.query_row(
                    "SELECT COUNT(*) FROM files WHERE parent_dir = ?1 AND (mime_type LIKE 'audio/%' OR file_name LIKE '%.flac' OR file_name LIKE '%.mp3' OR file_name LIKE '%.wav' OR file_name LIKE '%.m4a')",
                    params![norm_target],
                    |row| row.get(0),
                ).unwrap_or(0);

                if aud_cnt >= 3 {
                    // 本目录下仍在排队或处理中的任务数
                    let pend_cnt: usize = guard.query_row(
                        "SELECT COUNT(*) FROM files f
                         JOIN music_enrich_tasks m ON m.file_path = f.file_path
                         WHERE f.parent_dir = ?1 AND m.status IN ('pending', 'processing')",
                        params![norm_target],
                        |row| row.get(0),
                    ).unwrap_or(0);

                    // 本目录下尚未入队检查且无缩略图的音频文件数
                    let unidx_cnt: usize = guard.query_row(
                        "SELECT COUNT(*) FROM files f
                         WHERE f.parent_dir = ?1
                           AND (f.mime_type LIKE 'audio/%' OR f.file_name LIKE '%.flac' OR f.file_name LIKE '%.mp3' OR f.file_name LIKE '%.wav' OR f.file_name LIKE '%.m4a')
                           AND (f.thumbnail_file IS NULL OR f.thumbnail_file = '')
                           AND NOT EXISTS (SELECT 1 FROM music_enrich_tasks m WHERE m.file_path = f.file_path)",
                        params![norm_target],
                        |row| row.get(0),
                    ).unwrap_or(0);

                    (aud_cnt, pend_cnt, unidx_cnt)
                } else {
                    (aud_cnt, 0, 0)
                }
            } else {
                (0, 0, 0)
            }
        };

        if audio_total >= 3 || (audio_total > 0 && audio_total == total_files) {
            // 在后台异步触发自愈唤醒与补齐入队，绝不阻塞直读查询（严格操作 content_conn）
            let conn_heal = state.content_conn.clone();
            let norm_heal = norm_target.clone();
            let thumb_dir_heal = Some(state.thumbnails.get_thumb_dir());
            tokio::task::spawn_blocking(move || {
                if let Ok(guard) = conn_heal.lock() {
                    let online_cover = mesh_core::MeshDatabase::get_setting(&guard, "music_online_cover")
                        .unwrap_or(None)
                        .map(|v| v != "false")
                        .unwrap_or(true);
                    let online_lyrics = mesh_core::MeshDatabase::get_setting(&guard, "music_online_lyrics")
                        .unwrap_or(None)
                        .map(|v| v != "false")
                        .unwrap_or(true);

                    // 自愈唤醒：仅在对应在线匹配开关开启时唤醒需要补齐封面或歌词的任务
                    if online_cover {
                        let _ = guard.execute(
                            "UPDATE music_enrich_tasks
                             SET status = 'pending'
                             WHERE status = 'done' AND needs_cover = 1
                               AND file_path IN (SELECT file_path FROM files WHERE parent_dir = ?1)",
                            params![norm_heal],
                        );
                    }
                    if online_lyrics {
                        let _ = guard.execute(
                            "UPDATE music_enrich_tasks
                             SET status = 'pending'
                             WHERE status = 'done' AND needs_lyrics = 1
                               AND file_path IN (SELECT file_path FROM files WHERE parent_dir = ?1)",
                            params![norm_heal],
                        );
                    }

                    if unindexed_cnt > 0 {
                        let thumb_dir = thumb_dir_heal;
                        if let Ok(mut stmt) = guard.prepare(
                            "SELECT f.file_path, f.file_name, f.file_hash FROM files f
                             WHERE f.parent_dir = ?1
                               AND (f.mime_type LIKE 'audio/%' OR f.file_name LIKE '%.flac' OR f.file_name LIKE '%.mp3' OR f.file_name LIKE '%.wav' OR f.file_name LIKE '%.m4a')
                               AND NOT EXISTS (SELECT 1 FROM music_enrich_tasks m WHERE m.file_path = f.file_path)
                             LIMIT 200",
                        ) {
                            let rows: Vec<(String, String, String)> = stmt
                                .query_map(params![norm_heal], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                                .map(|it| it.filter_map(|r| r.ok()).collect())
                                .unwrap_or_default();

                            for (p_str, fname, fhash) in rows {
                                let p = Path::new(&p_str);
                                mesh_core::process_audio_file_on_index(&guard, p, &p_str, &fname, &fhash, thumb_dir.as_deref());
                            }
                        }
                    }
                }
            });

            let remaining = dir_pending_tasks + unindexed_cnt;
            let completed_tracks = audio_total.saturating_sub(remaining);

            Some(MusicFolderSummary {
                total_tracks: audio_total,
                completed_tracks,
                pending_tasks: remaining,
                is_processing: remaining > 0,
            })
        } else {
            None
        }
    };

    let index_status = if is_inbox_path || matching_share.map(|s| s.is_shared).unwrap_or(false) {
        Some("shared".to_string())
    } else {
        Some("local_indexed".to_string())
    };
    let managed_root = matching_share.map(|s| s.path.clone());

    let response = BrowseResponse {
        current_path: target_dir_str.clone(),
        parent_path,
        is_share_root,
        is_writable,
        subdirectories,
        files,
        total_files,
        total_subdirectories,
        has_more,
        music_summary,
        index_status,
        managed_root,
    };

    let total_elapsed = t_start.elapsed();
    tracing::debug!(
        "browse_directory timing [{:?}]: total={:?}, subdirs={:?}, after_sync={:?}",
        target_dir_str,
        total_elapsed,
        t_after_subdirs,
        t_after_sync,
    );

    (StatusCode::OK, Json(ApiResponse::ok(response)))
}


#[derive(Debug, serde::Deserialize)]
pub struct BoostMusicPriorityRequest {
    pub path: Option<String>,
    pub hash: Option<String>,
}

pub async fn boost_music_enrich_priority(
    axum::extract::State(state): axum::extract::State<Arc<DaemonState>>,
    axum::Json(payload): axum::Json<BoostMusicPriorityRequest>,
) -> axum::Json<mesh_protocol::rest::ApiResponse<bool>> {
    let target = payload.path.or(payload.hash).unwrap_or_default();
    if target.is_empty() {
        return axum::Json(mesh_protocol::rest::ApiResponse::err(400, "Missing path or hash"));
    }
    let conn_ref = state.content_conn.clone();
    let boosted = tokio::task::spawn_blocking(move || {
        let conn = conn_ref.lock().unwrap();
        MeshDatabase::boost_music_enrich_task_priority(&conn, &target).unwrap_or(false)
    })
    .await
    .unwrap_or(false);
    axum::Json(mesh_protocol::rest::ApiResponse::ok(boosted))
}

#[derive(Debug, serde::Deserialize)]
pub struct RemoveByIdQuery {
    pub id: String,
}

#[derive(Debug, serde::Deserialize)]
pub struct MediaDirQuery {
    pub media_type: Option<String>,
}

pub async fn list_favorite_tracks_handler(
    axum::extract::State(state): axum::extract::State<Arc<DaemonState>>,
) -> axum::Json<mesh_protocol::rest::ApiResponse<Vec<mesh_core::db::FavoriteTrackRecord>>> {
    let conn = state.content_read_conn.lock().unwrap();
    let list = MeshDatabase::list_favorite_tracks(&conn).unwrap_or_default();
    axum::Json(mesh_protocol::rest::ApiResponse::ok(list))
}

pub async fn upsert_favorite_track_handler(
    axum::extract::State(state): axum::extract::State<Arc<DaemonState>>,
    axum::Json(payload): axum::Json<mesh_core::db::FavoriteTrackRecord>,
) -> axum::Json<mesh_protocol::rest::ApiResponse<bool>> {
    let conn_ref = state.content_conn.clone();
    let ok = tokio::task::spawn_blocking(move || {
        let conn = conn_ref.lock().unwrap();
        MeshDatabase::upsert_favorite_track(&conn, &payload).is_ok()
    })
    .await
    .unwrap_or(false);
    axum::Json(mesh_protocol::rest::ApiResponse::ok(ok))
}

pub async fn remove_favorite_track_handler(
    axum::extract::State(state): axum::extract::State<Arc<DaemonState>>,
    axum::extract::Query(query): axum::extract::Query<RemoveByIdQuery>,
) -> axum::Json<mesh_protocol::rest::ApiResponse<bool>> {
    let conn_ref = state.content_conn.clone();
    let id = query.id;
    let ok = tokio::task::spawn_blocking(move || {
        let conn = conn_ref.lock().unwrap();
        MeshDatabase::remove_favorite_track(&conn, &id).is_ok()
    })
    .await
    .unwrap_or(false);
    axum::Json(mesh_protocol::rest::ApiResponse::ok(ok))
}

pub async fn list_discovered_media_dirs_handler(
    axum::extract::State(state): axum::extract::State<Arc<DaemonState>>,
    axum::extract::Query(query): axum::extract::Query<MediaDirQuery>,
) -> axum::Json<mesh_protocol::rest::ApiResponse<Vec<mesh_core::db::DiscoveredMediaDirRecord>>> {
    let conn = state.content_read_conn.lock().unwrap();
    let list = MeshDatabase::list_discovered_media_dirs(&conn, query.media_type.as_deref()).unwrap_or_default();
    axum::Json(mesh_protocol::rest::ApiResponse::ok(list))
}

pub async fn upsert_discovered_media_dir_handler(
    axum::extract::State(state): axum::extract::State<Arc<DaemonState>>,
    axum::Json(payload): axum::Json<mesh_core::db::DiscoveredMediaDirRecord>,
) -> axum::Json<mesh_protocol::rest::ApiResponse<bool>> {
    let conn_ref = state.content_conn.clone();
    let ok = tokio::task::spawn_blocking(move || {
        let conn = conn_ref.lock().unwrap();
        MeshDatabase::upsert_discovered_media_dir(&conn, &payload).is_ok()
    })
    .await
    .unwrap_or(false);
    axum::Json(mesh_protocol::rest::ApiResponse::ok(ok))
}

pub async fn remove_discovered_media_dir_handler(
    axum::extract::State(state): axum::extract::State<Arc<DaemonState>>,
    axum::extract::Query(query): axum::extract::Query<RemoveByIdQuery>,
) -> axum::Json<mesh_protocol::rest::ApiResponse<bool>> {
    let conn_ref = state.content_conn.clone();
    let id = query.id;
    let ok = tokio::task::spawn_blocking(move || {
        let conn = conn_ref.lock().unwrap();
        MeshDatabase::remove_discovered_media_dir(&conn, &id).is_ok()
    })
    .await
    .unwrap_or(false);
    axum::Json(mesh_protocol::rest::ApiResponse::ok(ok))
}

/// 获取指定本地共享目录下所有照片的 GPS 空间点阵（供地图视图全量展示，不受分页限制）
pub async fn get_geo_footprints_handler(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    axum::extract::State(state): axum::extract::State<Arc<DaemonState>>,
    axum::Json(body): axum::Json<GeoFootprintsRequest>,
) -> axum::Json<ApiResponse<Vec<PhotoGeoPointDto>>> {
    if !addr.ip().is_loopback() && !is_path_allowed_for_remote(&state, Path::new(&body.directory)) {
        return axum::Json(ApiResponse::ok(Vec::new()));
    }
    let conn = state.content_read_conn.lock().unwrap();
    match MeshDatabase::list_local_album_geo_points(&conn, &body.directory) {
        Ok(points) => axum::Json(ApiResponse::ok(points)),
        Err(e) => axum::Json(ApiResponse::err(500, format!("Failed to query geo footprints: {}", e))),
    }
}

/// 更新共享目录的过滤配置（子目录、常规枚举、Syncthing 规则）并触发存量脏索引自动清理
pub async fn update_share_filter(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<UpdateShareFilterRequest>,
) -> Json<ApiResponse<bool>> {
    if !addr.ip().is_loopback() {
        return Json(ApiResponse::err(403, "Forbidden: local only"));
    }
    let conn = state.core_conn.lock().unwrap();
    match MeshDatabase::update_shared_directory_filter(&conn, &payload.path, &payload.filter) {
        Ok(true) => {
            // 异步清理已索引的被过滤文件（files 表属于内容库 content_conn）
            let conn_ref = state.content_conn.clone();
            let share_path = payload.path.clone();
            let filter_copy = payload.filter.clone();
            tokio::task::spawn_blocking(move || {
                if let Ok(guard) = conn_ref.lock() {
                    let _ = MeshDatabase::clean_filtered_files_in_share(&guard, &share_path, &filter_copy);
                }
            });
            Json(ApiResponse::ok(true))
        }
        Ok(false) => Json(ApiResponse::err(404, "Shared directory not found")),
        Err(e) => Json(ApiResponse::err(500, format!("Database error: {}", e))),
    }
}

/// 获取共享目录下的子目录树节点，用于 PrimeVue TreeSelect 树形展示与勾选
pub async fn get_subdirs_tree(
    State(_state): State<Arc<DaemonState>>,
    Json(req): Json<SubdirTreeNodeRequest>,
) -> Json<ApiResponse<Vec<SubdirTreeNode>>> {
    let base_path = PathBuf::from(&req.path);
    if !base_path.exists() || !base_path.is_dir() {
        return Json(ApiResponse::err(404, "Shared directory not found"));
    }

    let target_dir = match &req.relative_path {
        Some(rel) if !rel.trim().is_empty() => base_path.join(rel.trim().trim_matches(['/', '\\'])),
        _ => base_path.clone(),
    };

    if !target_dir.exists() || !target_dir.is_dir() {
        return Json(ApiResponse::ok(Vec::new()));
    }

    let mut nodes = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&target_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if DirectoryScanner::is_ignored_path(&path) {
                continue;
            }
            if let Ok(file_type) = entry.file_type() {
                if file_type.is_dir() {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_string();
                    if name.is_empty() {
                        continue;
                    }

                    let rel_key = match path.strip_prefix(&base_path) {
                        Ok(p) => p.to_string_lossy().replace('\\', "/"),
                        Err(_) => name.clone(),
                    };

                    let mut has_child_dirs = false;
                    if let Ok(sub_entries) = std::fs::read_dir(&path) {
                        for sub_e in sub_entries.flatten() {
                            let sp = sub_e.path();
                            if DirectoryScanner::is_ignored_path(&sp) {
                                continue;
                            }
                            if let Ok(sub_ft) = sub_e.file_type() {
                                if sub_ft.is_dir() {
                                    has_child_dirs = true;
                                    break;
                                }
                            }
                        }
                    }

                    nodes.push(SubdirTreeNode {
                        key: rel_key.clone(),
                        label: name,
                        data: rel_key,
                        leaf: !has_child_dirs,
                        children: Vec::new(),
                    });
                }
            }
        }
    }

    nodes.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
    Json(ApiResponse::ok(nodes))
}

#[derive(Debug, serde::Deserialize)]
pub struct RevealPathPayload {
    pub path: String,
}

/// 唤醒或打开文件所在文件夹（若已打开则激活到前台，避免重复新开）
pub async fn reveal_path_handler(
    Json(payload): Json<RevealPathPayload>,
) -> (StatusCode, Json<ApiResponse<bool>>) {
    let p = std::path::PathBuf::from(payload.path);
    mesh_core::activate_or_open_folder(&p);
    (StatusCode::OK, Json(ApiResponse::ok(true)))
}

/// 批量探测操作系统物理文件/目录元数据（大小、类型、存在性）
pub async fn inspect_paths(
    Json(payload): Json<mesh_protocol::rest::InspectPathsRequest>,
) -> (StatusCode, Json<ApiResponse<mesh_protocol::rest::InspectPathsResponse>>) {
    let mut items = Vec::with_capacity(payload.paths.len());

    for path_str in payload.paths {
        let p = std::path::PathBuf::from(&path_str);
        if !p.exists() {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    path_str
                        .trim_end_matches(['/', '\\'])
                        .split(['/', '\\'])
                        .filter(|s| !s.is_empty())
                        .last()
                        .unwrap_or(&path_str)
                        .to_string()
                });

            items.push(mesh_protocol::rest::InspectedPathItem {
                path: path_str,
                name,
                size: 0,
                is_dir: false,
                exists: false,
                modified_at: None,
            });
            continue;
        }

        let metadata = std::fs::metadata(&p).ok();
        let is_dir = metadata.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let size = if is_dir {
            0
        } else {
            metadata.as_ref().map(|m| m.len()).unwrap_or(0)
        };
        let modified_at = metadata.as_ref().and_then(|m| {
            m.modified().ok().and_then(|time| {
                time.duration_since(std::time::UNIX_EPOCH)
                    .ok()
                    .map(|d| d.as_millis() as i64)
            })
        });

        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                path_str
                    .trim_end_matches(['/', '\\'])
                    .split(['/', '\\'])
                    .filter(|s| !s.is_empty())
                    .last()
                    .unwrap_or(&path_str)
                    .to_string()
            });

        items.push(mesh_protocol::rest::InspectedPathItem {
            path: path_str,
            name,
            size,
            is_dir,
            exists: true,
            modified_at,
        });
    }

    (
        StatusCode::OK,
        Json(ApiResponse::ok(mesh_protocol::rest::InspectPathsResponse { items })),
    )
}
