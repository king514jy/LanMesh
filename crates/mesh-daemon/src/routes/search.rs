use crate::routes::files::is_path_allowed_for_remote;
use crate::state::DaemonState;
use axum::{
    extract::{ConnectInfo, State},
    response::Json,
};
use mesh_core::{DirectoryScanner, MeshDatabase};
use mesh_protocol::rest::{ActiveTaskInfo, ApiResponse, SearchRequest, SearchResponse, SearchResultItem};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use tracing::warn;

pub async fn search_files(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
    Json(req): Json<SearchRequest>,
) -> Json<ApiResponse<SearchResponse>> {
    let is_loopback = addr.ip().is_loopback();
    let start_time = Instant::now();
    let is_federated = req.federated.unwrap_or(true);

    // 0. 将当前用户正在浏览的目录设为缩略图生成引擎的最优先目录，并对齐直属文件索引
    if let Some(ref dir_str) = req.directory {
        if !dir_str.trim().is_empty() && (is_loopback || is_path_allowed_for_remote(&state, Path::new(dir_str))) {
            state.thumbnails.set_priority_dir(Some(dir_str.clone()));
            if req.query.trim().is_empty() {
                let dir_path = PathBuf::from(dir_str);
                let conn_ref = state.content_conn.clone();
                let state_bg = state.clone();
                if let Ok(remaining) = tokio::task::spawn_blocking(move || {
                    DirectoryScanner::ensure_direct_files_indexed(&dir_path, &conn_ref, 300)
                })
                .await
                {
                    state.thumbnails.wake_feeder();
                    if !remaining.is_empty() {
                        let conn_bg = state.content_conn.clone();
                        tokio::task::spawn_blocking(move || {
                            let total = remaining.len() + 300;
                            let mut done = 300;
                            for chunk in remaining.chunks(200) {
                                state_bg.set_active_task(Some(ActiveTaskInfo {
                                    task_id: "dir_index".to_string(),
                                    title: "正在索引当前目录文件".to_string(),
                                    progress: (done as f32 / total as f32).clamp(0.0, 1.0),
                                    completed: done,
                                    total,
                                    status: "running".to_string(),
                                    updated_at: chrono::Utc::now().timestamp_millis(),
                                }));
                                done += DirectoryScanner::batch_index_files(chunk, &conn_bg);
                                state_bg.thumbnails.wake_feeder();
                            }
                            state_bg.set_active_task(None);
                        });
                    }
                }
            }
        }
    }

    let (local_id, local_name) = {
        let cfg = state.config.lock().unwrap();
        (cfg.node_id.clone(), cfg.node_name.clone())
    };

    // 1. Local Search (从专属的内容资产只读库并发查询，0 毫秒锁等待)
    let mut all_hits: Vec<SearchResultItem> = {
        let conn = state.content_read_conn.lock().unwrap();
        MeshDatabase::search_files(
            &conn,
            &req.query,
            req.directory.as_deref(),
            &local_id,
            &local_name,
            req.limit,
        )
        .unwrap_or_default()
    };

    if !is_loopback {
        all_hits.retain(|hit| is_path_allowed_for_remote(&state, Path::new(&hit.file_path)));
    }

    // 1.5 联合检索已挂载的外部存储（WebDAV / 百度网盘 / 阿里云盘，位于核心库 core_read_conn；仅本机可见）
    let is_global_search = req
        .directory
        .as_deref()
        .map(|d| d.trim().is_empty())
        .unwrap_or(true);
    if is_loopback && is_global_search && !req.query.trim().is_empty() {
        let mounted_hits = {
            let core_conn = state.core_read_conn.lock().unwrap();
            MeshDatabase::search_mounted_files_internal(&core_conn, &req.query, req.limit)
                .unwrap_or_default()
        };
        if !mounted_hits.is_empty() {
            all_hits.extend(mounted_hits);
            all_hits.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
            all_hits.truncate(req.limit);
        }
    }

    // 1.8 联合检索本机轻量文件名快搜库（lanmesh_quick_index.db；严格仅 Loopback 可见，按路径去重 + 幽灵自愈）
    let quick_enabled = state
        .quick_index_worker
        .get()
        .map(|w| w.get_config().enabled)
        .unwrap_or(false);
    if is_loopback && quick_enabled && !req.query.trim().is_empty() {
        let quick_candidates = {
            let qconn = state.quick_read_conn.lock().unwrap();
            mesh_core::QuickIndexDb::search(
                &qconn,
                &req.query,
                req.directory.as_deref(),
                req.limit.clamp(1, 100),
            )
            .unwrap_or_default()
        };

        if !quick_candidates.is_empty() {
            let mut existing_paths: std::collections::HashSet<String> = all_hits
                .iter()
                .map(|h| mesh_core::QuickIndexDb::normalize_compare_str(&h.file_path))
                .collect();
            let mut missing_ghost_paths: Vec<String> = Vec::new();

            for qh in quick_candidates {
                let cmp = mesh_core::QuickIndexDb::normalize_compare_str(&qh.path);
                if existing_paths.contains(&cmp) {
                    continue;
                }
                if !Path::new(&qh.path).exists() {
                    missing_ghost_paths.push(qh.path);
                    continue;
                }
                existing_paths.insert(cmp);

                let mime_type = if qh.is_dir {
                    "inode/directory".to_string()
                } else {
                    mesh_core::detect_file_mime(Path::new(&qh.path), qh.size)
                };
                let is_thumb_eligible = !qh.is_dir
                    && (mime_type.starts_with("image/")
                        || mime_type.starts_with("video/")
                        || mesh_core::psd_helper::is_psd_file(Path::new(&qh.path), Some(&mime_type)));
                let thumbnail_url = if is_thumb_eligible {
                    let encoded: String =
                        url::form_urlencoded::byte_serialize(qh.path.as_bytes()).collect();
                    Some(format!("/api/v1/local/thumbnail?path={}", encoded))
                } else {
                    None
                };
                let created_at = chrono::DateTime::from_timestamp_millis(qh.mtime)
                    .map(|d| d.to_rfc3339());

                all_hits.push(SearchResultItem {
                    file_hash: String::new(),
                    file_name: qh.name,
                    file_path: qh.path,
                    file_size: qh.size,
                    mime_type,
                    source_node_id: local_id.clone(),
                    source_node_name: local_name.clone(),
                    score: qh.score,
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
                    source_kind: Some("quick_index".to_string()),
                    is_dir: Some(qh.is_dir),
                });
            }

            // 幽灵文件异步清理：发现磁盘已不存在的记录，后台从 quick_index 删除
            if !missing_ghost_paths.is_empty() {
                let q_conn = state.quick_conn.clone();
                tokio::task::spawn_blocking(move || {
                    if let Ok(guard) = q_conn.lock() {
                        let _ = mesh_core::QuickIndexDb::remove_paths(&guard, &missing_ghost_paths);
                    }
                });
            }
        }
    }

    let mut responding_nodes = vec![local_name.clone()];

    // 2. Federated Search across peers if enabled
    if is_federated {
        let peers = state.peers.get_peers();
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_millis(1500))
            .build()
            .unwrap_or_default();

        let mut peer_futures = Vec::new();
        for peer in peers {
            if peer.node_id == local_id {
                continue;
            }

            let client_clone = client.clone();
            let peer_url = format!("http://{}:{}/api/v1/search", peer.ip, peer.port);
            let peer_name = peer.name.clone();
            let sub_req = SearchRequest {
                query: req.query.clone(),
                limit: req.limit,
                federated: Some(false), // Disable recursion!
                file_types: req.file_types.clone(),
                date_from: req.date_from.clone(),
                date_to: req.date_to.clone(),
                directory: None,
            };

            peer_futures.push(async move {
                match client_clone.post(&peer_url).json(&sub_req).send().await {
                    Ok(resp) => {
                        if let Ok(api_res) = resp.json::<ApiResponse<SearchResponse>>().await {
                            if let Some(data) = api_res.data {
                                return Some((peer_name, data.hits));
                            }
                        }
                    }
                    Err(e) => {
                        warn!("Federated search to peer {} failed: {}", peer_url, e);
                    }
                }
                None
            });
        }

        let peer_results = futures_util::future::join_all(peer_futures).await;
        for result in peer_results.into_iter().flatten() {
            let (peer_name, hits) = result;
            responding_nodes.push(peer_name);
            all_hits.extend(hits);
        }
    }

    // Sort by score descending
    all_hits.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    all_hits.truncate(req.limit);

    let response = SearchResponse {
        query: req.query,
        total_hits: all_hits.len(),
        hits: all_hits,
        responding_nodes,
        elapsed_ms: start_time.elapsed().as_millis() as u64,
    };

    Json(ApiResponse::ok(response))
}
