use crate::state::{DaemonState, StreamArchiveSession};
use axum::{
    body::Body,
    extract::{Path as AxumPath, State},
    http::{header, HeaderMap, StatusCode},
    response::Json,
};
use futures_util::TryStreamExt;
use mesh_core::{
    pack_folder_to_stream, scan_folder_for_stream, unpack_stream_to_folder, MeshDatabase,
};
use mesh_protocol::rest::{
    ActiveTaskInfo, ApiResponse, PullFolderStreamRequest, PullFolderStreamResponse,
    SendFolderStreamRequest, SendFolderStreamResponse, StreamArchiveInitRequest,
    StreamArchiveInitResponse, TransferRecordDto,
};
use mesh_protocol::ws::WsServerMessage;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use tokio_util::io::{ReaderStream, StreamReader, SyncIoBridge};
use tracing::{info, warn};

/// 将任意 UTF-8 字符串安全编码为纯 ASCII HTTP Header 值（保留字母数字与 `-_.~`，其余字节 `%XX` 编码）
fn encode_header_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// 解码由 `encode_header_value` 编码的 HTTP Header 值，兼容旧版纯 ASCII 明文
fn decode_header_value(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// 仅提取目标目录自身名称并清理非法路径字符（兼容 Windows 末尾点/空格）
fn sanitize_folder_name(raw: &str) -> String {
    let trimmed = raw.trim();
    let base = Path::new(trimmed)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "project_archive".to_string());
    let sanitized = base
        .replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_")
        .trim_end_matches(['.', ' '])
        .to_string();
    if sanitized.is_empty() {
        "project_archive".to_string()
    } else {
        sanitized
    }
}

fn format_http_host(ip: &str) -> String {
    let trimmed = ip.trim();
    if trimmed.contains(':') && !trimmed.starts_with('[') {
        format!("[{}]", trimmed)
    } else {
        trimmed.to_string()
    }
}

async fn rename_with_retry(src: &Path, dst: &Path) -> std::io::Result<()> {
    let mut last_err = None;
    for attempt in 0..5 {
        match tokio::fs::rename(src, dst).await {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                if attempt < 4 {
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| std::io::Error::new(std::io::ErrorKind::Other, "rename failed")))
}

fn get_unique_folderpath(target_dir: &Path, folder_name: &str) -> PathBuf {
    let dest = target_dir.join(folder_name);
    if !dest.exists() {
        return dest;
    }

    let mut counter = 1;
    loop {
        let candidate = target_dir.join(format!("{}_{}", folder_name, counter));
        if !candidate.exists() {
            return candidate;
        }
        counter += 1;
    }
}

/// 接收端接口 1：流式归档任务握手初始化
pub async fn stream_archive_init(
    State(state): State<Arc<DaemonState>>,
    headers: HeaderMap,
    Json(payload): Json<StreamArchiveInitRequest>,
) -> (StatusCode, Json<ApiResponse<StreamArchiveInitResponse>>) {
    let header_mac = headers
        .get("X-Client-MAC")
        .or_else(|| headers.get("x-client-mac"))
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    let effective_mac = header_mac
        .as_ref()
        .or(payload.client_mac.as_ref())
        .map(|s| s.as_str());

    let clean_folder_name = sanitize_folder_name(&payload.folder_name);

    let (effective_dir, is_inbox) = match &payload.target_dir {
        Some(dir) if !dir.trim().is_empty() => (dir.clone(), false),
        _ => {
            let conn = state.core_read_conn.lock().unwrap();
            let inbox = MeshDatabase::get_inbox_directory(&conn);
            (inbox.to_string_lossy().to_string(), true)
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
        let _ = tokio::fs::create_dir_all(target_dir_path).await;
    }

    // 磁盘剩余容量预检
    #[cfg(windows)]
    {
        if let Ok(space) = crate::routes::files::get_available_disk_space(target_dir_path) {
            if payload.uncompressed_bytes > space {
                return (
                    StatusCode::PAYLOAD_TOO_LARGE,
                    Json(ApiResponse::err(
                        413,
                        format!(
                            "目标存储空间不足 (可用: {} MB, 需要: {} MB)",
                            space / (1024 * 1024),
                            payload.uncompressed_bytes / (1024 * 1024)
                        ),
                    )),
                );
            }
        }
    }

    let stream_id = uuid::Uuid::new_v4().to_string();
    let temp_staging_dir = target_dir_path.join(format!(".{}.{}.streaming", clean_folder_name, &stream_id[..8]));
    let _ = tokio::fs::create_dir_all(&temp_staging_dir).await;

    let sender_name = payload
        .client_name
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "局域网设备".to_string());

    {
        let mut sessions = state.stream_archives.lock().unwrap();
        sessions.insert(
            stream_id.clone(),
            StreamArchiveSession {
                stream_id: stream_id.clone(),
                clean_folder_name: clean_folder_name.clone(),
                target_dir: target_dir_path.to_path_buf(),
                temp_staging_dir: temp_staging_dir.clone(),
                sender_name,
                created_at: chrono::Utc::now().timestamp(),
            },
        );
    }

    info!(
        "初始化高速工程流式传输: stream_id={}, 预估文件数={}, 解压体积={} MB, 暂存目录={:?}",
        stream_id,
        payload.total_files,
        payload.uncompressed_bytes / (1024 * 1024),
        temp_staging_dir
    );

    (
        StatusCode::OK,
        Json(ApiResponse::ok(StreamArchiveInitResponse {
            stream_id,
            target_path: temp_staging_dir.to_string_lossy().to_string(),
        })),
    )
}

/// 接收端接口 2：接收流式压缩包并边收边解压落盘
pub async fn stream_archive_upload(
    State(state): State<Arc<DaemonState>>,
    AxumPath(stream_id): AxumPath<String>,
    headers: HeaderMap,
    body: Body,
) -> (StatusCode, Json<ApiResponse<bool>>) {
    let session = {
        let mut sessions = state.stream_archives.lock().unwrap();
        sessions.remove(&stream_id)
    };

    let (folder_name, target_dir_path, temp_staging_dir, sender_name) = if let Some(s) = session {
        (
            s.clean_folder_name,
            s.target_dir,
            s.temp_staging_dir,
            s.sender_name,
        )
    } else {
        let raw_folder = headers
            .get("X-Folder-Name")
            .and_then(|v| v.to_str().ok())
            .map(decode_header_value)
            .unwrap_or_else(|| "project_archive".to_string());
        let clean_folder = sanitize_folder_name(&raw_folder);

        let target_dir_header = headers
            .get("X-Target-Dir")
            .and_then(|v| v.to_str().ok())
            .map(decode_header_value);

        let effective_dir = match target_dir_header {
            Some(dir) if !dir.trim().is_empty() => dir,
            _ => {
                let conn = state.core_read_conn.lock().unwrap();
                let inbox = MeshDatabase::get_inbox_directory(&conn);
                inbox.to_string_lossy().to_string()
            }
        };

        let target_path = PathBuf::from(&effective_dir);
        let staging = target_path.join(format!(
            ".{}.{}.streaming",
            clean_folder,
            &stream_id[..8.min(stream_id.len())]
        ));

        let sender = headers
            .get("X-Client-Name")
            .and_then(|v| v.to_str().ok())
            .map(decode_header_value)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "局域网设备".to_string());

        (clean_folder, target_path, staging, sender)
    };

    if !temp_staging_dir.exists() {
        let _ = tokio::fs::create_dir_all(&temp_staging_dir).await;
    }

    let stream_id_clone = stream_id.clone();
    let ws_tx = state.ws_sender.clone();
    let temp_dir_clone = temp_staging_dir.clone();

    // 将 Axum 的 Body 转换为异步 Read 流，再桥接为同步 Read 给解压管道消费
    let body_stream = body.into_data_stream().map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e));
    let async_reader = StreamReader::new(body_stream);
    let sync_reader = SyncIoBridge::new(async_reader);

    let unpack_result = tokio::task::spawn_blocking(move || {
        let sid = stream_id_clone.clone();
        let unpack_cb = move |files_done: usize, bytes_done: u64| {
            if files_done % 50 == 0 {
                let _ = ws_tx.send(WsServerMessage::FileTransferProgress {
                    transfer_id: sid.clone(),
                    bytes_transferred: bytes_done,
                    total_bytes: bytes_done.max(1),
                    speed_bytes_sec: 0,
                    file_name: Some(format!("正在高速还原: {} 项", files_done)),
                    group_id: None,
                });
            }
        };

        unpack_stream_to_folder(sync_reader, &temp_dir_clone, Some(unpack_cb))
    })
    .await;

    match unpack_result {
        Ok(Ok((total_unpacked_files, total_unpacked_bytes))) => {
            let final_dest = get_unique_folderpath(&target_dir_path, &folder_name);
            if let Err(e) = rename_with_retry(&temp_staging_dir, &final_dest).await {
                warn!("流式归档落盘重命名失败 {:?} -> {:?}: {}", temp_staging_dir, final_dest, e);
                let _ = tokio::fs::remove_dir_all(&temp_staging_dir).await;
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::err(500, format!("目录落盘重命名失败: {}", e))),
                );
            }

            let final_path_str = final_dest.to_string_lossy().to_string();
            info!(
                "流式工程归档解压完毕并已成功落盘: {:?} (共计 {} 个文件, {} MB)",
                final_dest,
                total_unpacked_files,
                total_unpacked_bytes / (1024 * 1024)
            );

            // 写入本地接收记录
            let now = chrono::Utc::now().timestamp();
            {
                let conn = state.conn.lock().unwrap();
                let _ = MeshDatabase::insert_transfer_record(
                    &conn,
                    &TransferRecordDto {
                        id: stream_id.clone(),
                        direction: "receive".to_string(),
                        peer_id: None,
                        peer_name: sender_name.clone(),
                        peer_ip: None,
                        file_name: folder_name.clone(),
                        file_size: total_unpacked_bytes,
                        local_path: final_path_str.clone(),
                        status: "completed".to_string(),
                        error_msg: None,
                        created_at: now,
                        completed_at: Some(now),
                        group_id: None,
                        item_type: Some("folder_stream".to_string()),
                        text_content: None,
                    },
                );
            }

            // 广播传输完成通知
            mesh_core::send_file_received_notification(
                "LanMesh 文件夹接收完成",
                &format!("来自「{}」: {} (共 {} 项)", sender_name, folder_name, total_unpacked_files),
                Some(final_dest.clone()),
            );
            let _ = state.ws_sender.send(WsServerMessage::FileReceived {
                transfer_id: stream_id,
                file_name: format!("{} (工程文件夹 · {}项)", folder_name, total_unpacked_files),
                saved_path: final_path_str,
                file_size: total_unpacked_bytes,
                sender_name,
                sender_ip: None,
                received_at: now,
            });

            (StatusCode::OK, Json(ApiResponse::ok(true)))
        }
        Ok(Err(e)) => {
            warn!("流式归档解包失败: {}", e);
            let _ = tokio::fs::remove_dir_all(&temp_staging_dir).await;
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::err(500, format!("流式还原失败: {}", e))),
            )
        }
        Err(e) => {
            warn!("后台解包协程崩溃: {}", e);
            let _ = tokio::fs::remove_dir_all(&temp_staging_dir).await;
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::err(500, format!("后台解压任务异常: {}", e))),
            )
        }
    }
}

/// 发送端核心调度接口：启动无物理临时文件落地的流式打包直传
pub async fn send_folder_stream_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<SendFolderStreamRequest>,
) -> (StatusCode, Json<ApiResponse<SendFolderStreamResponse>>) {
    let source_path = PathBuf::from(&payload.folder_path);
    if !source_path.exists() || !source_path.is_dir() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::err(400, format!("指定源目录不存在或不是文件夹: {}", payload.folder_path))),
        );
    }

    // 1. 毫秒级元数据扫描
    let meta = match scan_folder_for_stream(&source_path) {
        Ok(m) => m,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::err(500, format!("扫描目录结构失败: {}", e))),
            );
        }
    };

    let client = reqwest::Client::builder()
        .no_proxy()
        .pool_idle_timeout(std::time::Duration::from_secs(60))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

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

    // 2. 握手协商
    let init_payload = StreamArchiveInitRequest {
        folder_name: meta.folder_name.clone(),
        total_files: meta.total_files,
        total_dirs: meta.total_dirs,
        uncompressed_bytes: meta.uncompressed_bytes,
        target_dir: payload.target_dir.clone(),
        client_mac: payload.client_mac.clone(),
        client_name: payload.client_name.clone(),
    };

    let mut working_base_url = None;
    let mut stream_id = None;
    let mut last_error = String::new();

    for base_url in candidate_urls {
        let init_url = format!("{}/api/v1/files/stream-archive/init", base_url);
        let mut req = client
            .post(&init_url)
            .json(&init_payload)
            .timeout(std::time::Duration::from_secs(5));

        if let Some(ref mac) = payload.client_mac {
            req = req.header("X-Client-MAC", mac);
        }

        match req.send().await {
            Ok(res) if res.status().is_success() => {
                if let Ok(api_res) = res.json::<ApiResponse<StreamArchiveInitResponse>>().await {
                    if let Some(data) = api_res.data {
                        working_base_url = Some(base_url);
                        stream_id = Some(data.stream_id);
                        break;
                    }
                }
            }
            Ok(res) => {
                last_error = format!("HTTP {}", res.status());
            }
            Err(e) => {
                last_error = e.to_string();
            }
        }
    }

    let (base_url, sid) = match (working_base_url, stream_id) {
        (Some(u), Some(s)) => (u, s),
        _ => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(ApiResponse::err(502, format!("无法与对端建立流式归档传输通道: {}", last_error))),
            );
        }
    };

    info!("成功建立工程流式直传通道: {} (stream_id: {})", base_url, sid);

    // 注册可协作取消 Token
    let cancel_token = tokio_util::sync::CancellationToken::new();
    {
        let mut tokens = state.transfer_tokens.lock().unwrap();
        tokens.insert(sid.clone(), cancel_token.clone());
    }

    // 记录发送端 SQLite 历史任务
    let now = chrono::Utc::now().timestamp();
    {
        let conn = state.conn.lock().unwrap();
        let _ = MeshDatabase::insert_transfer_record(
            &conn,
            &TransferRecordDto {
                id: sid.clone(),
                direction: "send".to_string(),
                peer_id: None,
                peer_name: payload.peer_name.clone().unwrap_or(payload.target_ip.clone()),
                peer_ip: Some(payload.target_ip.clone()),
                file_name: meta.folder_name.clone(),
                file_size: meta.uncompressed_bytes,
                local_path: source_path.to_string_lossy().to_string(),
                status: "running".to_string(),
                error_msg: None,
                created_at: now,
                completed_at: None,
                group_id: None,
                item_type: Some("folder_stream".to_string()),
                text_content: None,
            },
        );
    }

    // 3. 核心流水线：建立带背压的 128KB 异步读写通道 (零物理临时文件)
    let (duplex_read, duplex_write) = tokio::io::duplex(128 * 1024);
    let src_path_clone = source_path.clone();
    let ws_tx = state.ws_sender.clone();
    let sid_clone = sid.clone();

    // 在后台阻塞线程中执行边读磁盘边打包 Zstd 输出到管道
    let pack_task = tokio::task::spawn_blocking(move || {
        let sync_writer = SyncIoBridge::new(duplex_write);
        let sid_inner = sid_clone.clone();
        let progress_cb = move |files_done: usize, bytes_done: u64| {
            if files_done % 100 == 0 {
                let _ = ws_tx.send(WsServerMessage::FileTransferProgress {
                    transfer_id: sid_inner.clone(),
                    bytes_transferred: bytes_done,
                    total_bytes: bytes_done.max(1),
                    speed_bytes_sec: 0,
                    file_name: Some(format!("正在流式压缩打包: {} 项", files_done)),
                    group_id: None,
                });
            }
        };

        pack_folder_to_stream(&src_path_clone, sync_writer, Some(progress_cb))
    });

    // 主协程将 duplex_read 直接包装为 reqwest 流式请求体发送至对端
    let upload_url = format!("{}/api/v1/files/stream-archive/upload/{}", base_url, sid);
    let reader_stream = ReaderStream::new(duplex_read);
    let reqwest_body = reqwest::Body::wrap_stream(reader_stream);

    let mut upload_req = client
        .post(&upload_url)
        .header("X-Folder-Name", encode_header_value(&meta.folder_name))
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(reqwest_body);

    if let Some(ref mac) = payload.client_mac {
        upload_req = upload_req.header("X-Client-MAC", mac);
    }
    if let Some(ref name) = payload.client_name {
        upload_req = upload_req.header("X-Client-Name", encode_header_value(name));
    }
    if let Some(ref td) = payload.target_dir {
        upload_req = upload_req.header("X-Target-Dir", encode_header_value(td));
    }

    let upload_res = upload_req.send().await;
    let pack_res = pack_task.await;

    let success = match (upload_res, pack_res) {
        (Ok(res), Ok(Ok(_))) if res.status().is_success() => true,
        (Ok(res), Ok(Ok(_))) => {
            let status = res.status();
            let err_body = res.text().await.unwrap_or_default();
            warn!("流式目录上传对端返回异常 HTTP {}: {}", status, err_body);
            false
        }
        (Err(e), _) => {
            warn!("流式目录上传网络请求失败: {}", e);
            false
        }
        (_, Ok(Err(e))) => {
            warn!("流式目录打包失败: {}", e);
            false
        }
        (_, Err(e)) => {
            warn!("流式目录打包任务异常: {}", e);
            false
        }
    };

    {
        let mut tokens = state.transfer_tokens.lock().unwrap();
        tokens.remove(&sid);
    }

    let finish_time = chrono::Utc::now().timestamp();
    {
        let conn = state.conn.lock().unwrap();
        let _ = MeshDatabase::update_transfer_status(
            &conn,
            &sid,
            if success { "completed" } else { "failed" },
            if success { None } else { Some("流式网络传输或打包异常") },
            Some(finish_time),
        );
    }

    if success {
        info!("流式工程传输全链路圆满完成: {}", meta.folder_name);
        (
            StatusCode::OK,
            Json(ApiResponse::ok(SendFolderStreamResponse {
                stream_id: sid,
                folder_name: meta.folder_name,
                total_files: meta.total_files,
                uncompressed_bytes: meta.uncompressed_bytes,
                success: true,
                message: "工程目录流式高速投送完成".to_string(),
            })),
        )
    } else {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(500, "流式网络传输或打包中断")),
        )
    }
}


#[derive(Debug, serde::Deserialize)]
pub struct StreamArchiveDownloadQuery {
    pub path: String,
}

/// 接收端/拉取端接口：对指定目录执行即时流式打包并直接以 application/octet-stream 吐出
pub async fn stream_archive_download(
    State(_state): State<Arc<DaemonState>>,
    axum::extract::Query(query): axum::extract::Query<StreamArchiveDownloadQuery>,
) -> Result<(HeaderMap, Body), (StatusCode, Json<ApiResponse<()>>)> {
    let source_path = PathBuf::from(&query.path);
    if !source_path.exists() || !source_path.is_dir() {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ApiResponse::err(404, format!("指定目录不存在: {}", query.path))),
        ));
    }

    let meta = match scan_folder_for_stream(&source_path) {
        Ok(m) => m,
        Err(e) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::err(500, format!("扫描目录结构失败: {}", e))),
            ));
        }
    };

    let (duplex_read, duplex_write) = tokio::io::duplex(128 * 1024);
    let src_clone = source_path.clone();

    tokio::task::spawn_blocking(move || {
        let sync_writer = SyncIoBridge::new(duplex_write);
        if let Err(e) = pack_folder_to_stream(&src_clone, sync_writer, None::<fn(usize, u64)>) {
            warn!("流式打包中断: {}", e);
        }
    });

    let reader_stream = ReaderStream::new(duplex_read);
    let body = Body::from_stream(reader_stream);

    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, "application/octet-stream".parse().unwrap());
    let encoded_folder_name = encode_header_value(&meta.folder_name);
    if let Ok(v) = encoded_folder_name.parse() {
        headers.insert("X-Folder-Name", v);
    }
    headers.insert("X-Total-Files", meta.total_files.to_string().parse().unwrap());
    headers.insert("X-Total-Dirs", meta.total_dirs.to_string().parse().unwrap());
    headers.insert("X-Uncompressed-Bytes", meta.uncompressed_bytes.to_string().parse().unwrap());
    let disp_val = format!(
        "attachment; filename=\"archive.tar.zst\"; filename*=UTF-8''{}.tar.zst",
        encoded_folder_name
    );
    if let Ok(v) = disp_val.parse() {
        headers.insert(header::CONTENT_DISPOSITION, v);
    }

    Ok((headers, body))
}

/// 拉取端接口：发起从对端节点拉取文件夹的流式归档并自动在本地解包落盘
pub async fn pull_folder_stream_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<PullFolderStreamRequest>,
) -> (StatusCode, Json<ApiResponse<PullFolderStreamResponse>>) {
    use futures_util::StreamExt;
    use tokio::io::AsyncWriteExt;

    let target_dir = match &payload.target_dir {
        Some(d) if !d.trim().is_empty() => PathBuf::from(d.trim()),
        _ => {
            let conn = state.core_read_conn.lock().unwrap();
            MeshDatabase::get_inbox_directory(&conn)
        }
    };

    if !target_dir.exists() {
        let _ = std::fs::create_dir_all(&target_dir);
    }

    let sid = uuid::Uuid::new_v4().to_string();
    let fg_task_id = format!("transfer_pull_{}", &sid[..8]);
    let initial_name = payload
        .folder_name
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(sanitize_folder_name)
        .unwrap_or_else(|| sanitize_folder_name(&payload.remote_folder_path));

    state.set_foreground_task(Some(ActiveTaskInfo {
        task_id: fg_task_id.clone(),
        title: format!("正在下载: {}", initial_name),
        progress: 0.0,
        completed: 0,
        total: 0,
        status: "running".to_string(),
        updated_at: chrono::Utc::now().timestamp_millis(),
    }));

    let client = reqwest::Client::builder()
        .no_proxy()
        .pool_idle_timeout(std::time::Duration::from_secs(60))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    let mut candidate_urls = Vec::new();
    candidate_urls.push(format!("http://{}:{}", format_http_host(&payload.remote_ip), payload.remote_port));
    if let Some(ref candidates) = payload.candidate_ips {
        for ip in candidates {
            let trimmed = ip.trim();
            if !trimmed.is_empty() && trimmed != payload.remote_ip {
                candidate_urls.push(format!("http://{}:{}", format_http_host(trimmed), payload.remote_port));
            }
        }
    }

    let mut active_response = None;
    let mut last_error = String::new();

    for base in candidate_urls {
        let url = format!("{}/api/v1/files/stream-archive/download", base);
        match client.get(&url).query(&[("path", &payload.remote_folder_path)]).send().await {
            Ok(res) if res.status().is_success() => {
                active_response = Some(res);
                break;
            }
            Ok(res) => {
                last_error = format!("HTTP {}", res.status());
            }
            Err(e) => {
                last_error = e.to_string();
            }
        }
    }

    let res = match active_response {
        Some(r) => r,
        None => {
            state.clear_foreground_task_if_id(&fg_task_id);
            return (
                StatusCode::BAD_GATEWAY,
                Json(ApiResponse::err(502, format!("无法从对端获取流式下载: {}", last_error))),
            );
        }
    };

    let raw_folder_name = res.headers()
        .get("X-Folder-Name")
        .and_then(|v| v.to_str().ok())
        .map(decode_header_value)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| payload.folder_name.clone().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| {
            Path::new(&payload.remote_folder_path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("downloaded_folder")
                .to_string()
        });
    let folder_name = sanitize_folder_name(&raw_folder_name);

    let total_files: usize = res.headers()
        .get("X-Total-Files")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    let uncompressed_bytes: u64 = res.headers()
        .get("X-Uncompressed-Bytes")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);

    // 磁盘空间预校验
    if uncompressed_bytes > 0 {
        if let Ok(space) = crate::routes::files::get_available_disk_space(&target_dir) {
            if uncompressed_bytes > space {
                state.clear_foreground_task_if_id(&fg_task_id);
                return (
                    StatusCode::PAYLOAD_TOO_LARGE,
                    Json(ApiResponse::err(
                        413,
                        format!(
                            "本地存储空间不足 (剩余: {} MB, 需要: {} MB)",
                            space / (1024 * 1024),
                            uncompressed_bytes / (1024 * 1024)
                        ),
                    )),
                );
            }
        }
    }

    state.set_foreground_task(Some(ActiveTaskInfo {
        task_id: fg_task_id.clone(),
        title: format!("正在下载: {}", folder_name),
        progress: 0.0,
        completed: 0,
        total: total_files,
        status: "running".to_string(),
        updated_at: chrono::Utc::now().timestamp_millis(),
    }));

    let dest_folder_path = get_unique_folderpath(&target_dir, &folder_name);
    let temp_pull_dir = target_dir.join(format!(".{}.{}.pulling", folder_name, &sid[..8]));

    let cancel_token = tokio_util::sync::CancellationToken::new();
    {
        let mut tokens = state.transfer_tokens.lock().unwrap();
        tokens.insert(sid.clone(), cancel_token.clone());
    }

    let now = chrono::Utc::now().timestamp();
    {
        let conn = state.conn.lock().unwrap();
        let _ = MeshDatabase::insert_transfer_record(
            &conn,
            &TransferRecordDto {
                id: sid.clone(),
                direction: "receive".to_string(),
                peer_id: None,
                peer_name: payload.peer_name.clone().unwrap_or(payload.remote_ip.clone()),
                peer_ip: Some(payload.remote_ip.clone()),
                file_name: folder_name.clone(),
                file_size: uncompressed_bytes,
                local_path: dest_folder_path.to_string_lossy().to_string(),
                status: "running".to_string(),
                error_msg: None,
                created_at: now,
                completed_at: None,
                group_id: None,
                item_type: Some("folder_stream".to_string()),
                text_content: None,
            },
        );
    }

    let (duplex_read, mut duplex_write) = tokio::io::duplex(128 * 1024);
    let temp_pull_clone = temp_pull_dir.clone();
    let ws_tx = state.ws_sender.clone();
    let sid_clone = sid.clone();
    let fname_clone = folder_name.clone();
    let state_unpack = state.clone();
    let fg_task_id_unpack = fg_task_id.clone();
    let last_emit_ms = Arc::new(AtomicI64::new(0));
    let last_emit_unpack = last_emit_ms.clone();
    let unpacked_files_atomic = Arc::new(AtomicUsize::new(0));
    let unpacked_bytes_atomic = Arc::new(AtomicU64::new(0));
    let unpacked_files_cb = unpacked_files_atomic.clone();
    let unpacked_bytes_cb = unpacked_bytes_atomic.clone();

    let unpack_task = tokio::task::spawn_blocking(move || {
        let sync_reader = SyncIoBridge::new(duplex_read);
        let sid_inner = sid_clone.clone();
        let fn_inner = fname_clone.clone();
        let progress_cb = move |items_unpacked: usize, bytes_unpacked: u64| {
            unpacked_files_cb.store(items_unpacked, Ordering::Relaxed);
            unpacked_bytes_cb.store(bytes_unpacked, Ordering::Relaxed);

            let now_ms = chrono::Utc::now().timestamp_millis();
            let prev_ms = last_emit_unpack.load(Ordering::Relaxed);
            let is_boundary = items_unpacked == 1 || (total_files > 0 && items_unpacked >= total_files);
            if is_boundary || now_ms.saturating_sub(prev_ms) >= 120 {
                last_emit_unpack.store(now_ms, Ordering::Relaxed);
                let progress = if uncompressed_bytes > 0 {
                    (bytes_unpacked as f32 / uncompressed_bytes as f32).clamp(0.01, 0.99)
                } else if total_files > 0 {
                    (items_unpacked as f32 / total_files as f32).clamp(0.01, 0.99)
                } else {
                    0.5
                };
                state_unpack.set_foreground_task(Some(ActiveTaskInfo {
                    task_id: fg_task_id_unpack.clone(),
                    title: format!("正在下载: {}", fn_inner),
                    progress,
                    completed: items_unpacked,
                    total: total_files.max(items_unpacked),
                    status: "running".to_string(),
                    updated_at: now_ms,
                }));
                let _ = ws_tx.send(WsServerMessage::FileTransferProgress {
                    transfer_id: sid_inner.clone(),
                    bytes_transferred: bytes_unpacked,
                    total_bytes: uncompressed_bytes.max(bytes_unpacked),
                    speed_bytes_sec: 0,
                    file_name: Some(format!("正在还原【{}】: {} 项", fn_inner, items_unpacked)),
                    group_id: None,
                });
            }
        };
        unpack_stream_to_folder(sync_reader, &temp_pull_clone, Some(progress_cb))
    });

    let mut byte_stream = res.bytes_stream();
    let mut is_cancelled = false;
    let mut net_bytes: u64 = 0;

    while let Some(item) = byte_stream.next().await {
        if cancel_token.is_cancelled() {
            is_cancelled = true;
            break;
        }
        match item {
            Ok(chunk) => {
                net_bytes += chunk.len() as u64;
                if let Err(e) = duplex_write.write_all(&chunk).await {
                    warn!("向解包管道写入失败: {}", e);
                    break;
                }
                if uncompressed_bytes > 0 {
                    let now_ms = chrono::Utc::now().timestamp_millis();
                    let prev_ms = last_emit_ms.load(Ordering::Relaxed);
                    if now_ms.saturating_sub(prev_ms) >= 400 {
                        last_emit_ms.store(now_ms, Ordering::Relaxed);
                        let cur_files = unpacked_files_atomic.load(Ordering::Relaxed);
                        let cur_bytes = unpacked_bytes_atomic.load(Ordering::Relaxed);
                        let est_progress = (cur_bytes.max(net_bytes) as f32 / uncompressed_bytes as f32).clamp(0.02, 0.95);
                        state.set_foreground_task(Some(ActiveTaskInfo {
                            task_id: fg_task_id.clone(),
                            title: format!("正在下载: {}", folder_name),
                            progress: est_progress,
                            completed: cur_files,
                            total: total_files.max(cur_files),
                            status: "running".to_string(),
                            updated_at: now_ms,
                        }));
                    }
                }
            }
            Err(e) => {
                warn!("从网络流读取失败: {}", e);
                break;
            }
        }
    }
    let _ = duplex_write.flush().await;
    drop(duplex_write);

    let unpack_res = unpack_task.await;

    {
        let mut tokens = state.transfer_tokens.lock().unwrap();
        tokens.remove(&sid);
    }

    let (mut success, final_files) = if is_cancelled {
        (false, 0)
    } else {
        match unpack_res {
            Ok(Ok((files, _bytes))) => (true, files),
            _ => (false, 0),
        }
    };

    let final_dest_folder = get_unique_folderpath(&target_dir, &folder_name);
    if success {
        if let Err(e) = rename_with_retry(&temp_pull_dir, &final_dest_folder).await {
            warn!("拉取文件夹落盘重命名失败 {:?} -> {:?}: {}", temp_pull_dir, final_dest_folder, e);
            success = false;
        }
    }

    if success {
        let display_total = total_files.max(final_files);
        state.set_foreground_task(Some(ActiveTaskInfo {
            task_id: fg_task_id.clone(),
            title: format!("下载完成: {}", folder_name),
            progress: 1.0,
            completed: display_total,
            total: display_total,
            status: "completed".to_string(),
            updated_at: chrono::Utc::now().timestamp_millis(),
        }));
    } else {
        state.clear_foreground_task_if_id(&fg_task_id);
    }

    let finish_time = chrono::Utc::now().timestamp();
    {
        let conn = state.conn.lock().unwrap();
        let _ = MeshDatabase::update_transfer_status(
            &conn,
            &sid,
            if success { "completed" } else if is_cancelled { "canceled" } else { "failed" },
            if success { None } else if is_cancelled { Some("用户主动取消") } else { Some("流式接收或解压异常") },
            Some(finish_time),
        );
    }

    if success {
        let sender_display = payload.peer_name.clone().unwrap_or_else(|| payload.remote_ip.clone());
        mesh_core::send_file_received_notification(
            "LanMesh 文件夹同步完成",
            &format!("来自「{}」: {}", sender_display, folder_name),
            Some(final_dest_folder.clone()),
        );
        let _ = state.ws_sender.send(WsServerMessage::FileReceived {
            transfer_id: sid.clone(),
            file_name: folder_name.clone(),
            file_size: uncompressed_bytes,
            saved_path: final_dest_folder.to_string_lossy().to_string(),
            sender_name: payload.peer_name.clone().unwrap_or(payload.remote_ip.clone()),
            sender_ip: Some(payload.remote_ip.clone()),
            received_at: finish_time,
        });

        (
            StatusCode::OK,
            Json(ApiResponse::ok(PullFolderStreamResponse {
                stream_id: sid,
                folder_name,
                saved_to: final_dest_folder.to_string_lossy().to_string(),
                total_files,
                uncompressed_bytes,
                success: true,
                message: "文件夹整包流式拉取完成".to_string(),
            })),
        )
    } else if is_cancelled {
        if temp_pull_dir.exists() {
            let _ = std::fs::remove_dir_all(&temp_pull_dir);
        }
        (
            StatusCode::OK,
            Json(ApiResponse::err(499, "任务已被用户主动取消")),
        )
    } else {
        if temp_pull_dir.exists() {
            let _ = std::fs::remove_dir_all(&temp_pull_dir);
        }
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(500, "流式网络传输或解压中断")),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_header_value_roundtrip_and_validity() {
        let samples = [
            "simple_folder",
            "我的项目资料 (2026)",
            "D:\\测试目录\\中文子文件夹",
            "Desktop-张三",
        ];
        for sample in samples {
            let encoded = encode_header_value(sample);
            assert!(encoded.is_ascii());
            assert!(encoded.parse::<axum::http::HeaderValue>().is_ok());
            assert!(reqwest::header::HeaderValue::from_str(&encoded).is_ok());
            assert_eq!(decode_header_value(&encoded), sample);
        }
        assert_eq!(decode_header_value("plain_ascii-1.0"), "plain_ascii-1.0");
    }

    #[test]
    fn test_sanitize_folder_name_preserves_own_name_only() {
        assert_eq!(sanitize_folder_name("D:\\parent\\my_folder"), "my_folder");
        assert_eq!(sanitize_folder_name("/Users/test/中文目录"), "中文目录");
        assert_eq!(sanitize_folder_name("folder*name?test|1"), "folder_name_test_1");
        assert_eq!(sanitize_folder_name(""), "project_archive");
    }
}
