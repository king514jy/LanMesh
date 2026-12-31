use axum::{
    extract::{Path, Query, State},
    response::Json,
};
use mesh_core::{
    KbDocumentDto, KbHyperedgeDto, KbOverviewDto, KbSearchResult, KbStatsDto, MeshDatabase,
    JevIntentParser, KbSearchIntent, KbOrganizer,
};
use mesh_protocol::rest::{AiExecuteRequest, ApiResponse};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tracing::{info, warn};

use crate::state::DaemonState;

#[derive(Debug, Deserialize)]
pub struct KbSearchRequest {
    pub query: String,
    pub limit: Option<usize>,
    pub media_type: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct KbSearchResponse {
    pub intent: KbSearchIntent,
    pub total: usize,
    pub hits: Vec<KbSearchResult>,
}

#[derive(Debug, Serialize)]
pub struct KbDocEnriched {
    #[serde(flatten)]
    pub doc: KbDocumentDto,
    pub file_path: Option<String>,
    pub burst_primary_hash: Option<String>,
    pub burst_primary_title: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct KbCardEnriched {
    #[serde(flatten)]
    pub card: mesh_core::KbDocumentCardDto,
    pub format: String,
    pub file_path: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct KbCardsPageResponse {
    pub items: Vec<KbCardEnriched>,
    pub total: usize,
    pub all_total: usize,
    pub limit: usize,
    pub offset: usize,
    pub has_more: bool,
}

fn matches_media_filter(format: &str, media_type: &str) -> bool {
    let f = format.trim().to_lowercase();
    let is_img = f == "image" || matches!(f.as_str(), "jpg" | "jpeg" | "png" | "webp" | "heic" | "gif" | "bmp");
    let is_vid = f == "video" || matches!(f.as_str(), "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v");
    match media_type {
        "image" => is_img,
        "video" => is_vid,
        "doc" => !is_img && !is_vid,
        _ => true,
    }
}

#[derive(Debug, Deserialize)]
pub struct KbHyperedgesQuery {
    pub file_hash: Option<String>,
}

/// POST /api/v1/kb/search - 自然语言与强类型意图全文多跳检索
pub async fn search_kb_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<KbSearchRequest>,
) -> Json<ApiResponse<KbSearchResponse>> {
    let raw_query = payload.query.trim();
    if raw_query.is_empty() {
        return Json(ApiResponse::err(400, "Search query cannot be empty"));
    }

    let limit = payload.limit.unwrap_or(20).clamp(1, 100);
    let media_type = payload
        .media_type
        .as_deref()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "all".to_string());
    let fetch_limit = if media_type == "all" { limit } else { (limit * 4).clamp(60, 200) };

    // 1. Jev 强类型意图毫秒级零幻觉解析
    let intent = JevIntentParser::parse(raw_query);

    // 2. 执行 SQLite FTS5 BM25 检索并关联 SAG 超边（下沉至 spawn_blocking，绝不阻塞 Tokio worker）
    let conn_ref = state.content_read_conn.clone();
    let query_owned = raw_query.to_string();
    let media_filter_owned = media_type.clone();
    let search_res = tokio::task::spawn_blocking(move || {
        let conn = conn_ref.lock().unwrap();
        let mut hits = MeshDatabase::search_kb_documents(&conn, &query_owned, fetch_limit)?;
        if media_filter_owned != "all" {
            hits.retain(|h| matches_media_filter(&h.format, &media_filter_owned));
            hits.truncate(limit);
        }
        Ok::<_, anyhow::Error>(hits)
    })
    .await;

    match search_res {
        Ok(Ok(hits)) => {
            info!(
                "[LAN_INTERACTION] KB_SEARCH: query='{}', intent_keywords={:?}, results_count={}",
                raw_query, intent.keywords, hits.len()
            );
            Json(ApiResponse::ok(KbSearchResponse {
                total: hits.len(),
                intent,
                hits,
            }))
        }
        Ok(Err(e)) => Json(ApiResponse::err(500, format!("KB search failed: {}", e))),
        Err(e) => Json(ApiResponse::err(500, format!("KB search task error: {}", e))),
    }
}

/// GET /api/v1/kb/documents/:file_hash - 获取文档排版 Markdown 正文（附带原文件路径）
pub async fn get_kb_document_handler(
    State(state): State<Arc<DaemonState>>,
    Path(file_hash): Path<String>,
) -> (axum::http::StatusCode, Json<ApiResponse<Option<KbDocEnriched>>>) {
    let conn_ref = state.content_read_conn.clone();
    let doc_res = tokio::task::spawn_blocking(move || {
        let conn = conn_ref.lock().unwrap();
        let doc = MeshDatabase::get_kb_document(&conn, &file_hash)?;
        let file_path: Option<String> = conn
            .query_row(
                "SELECT file_path FROM files WHERE file_hash = ?1 LIMIT 1",
                rusqlite::params![&file_hash],
                |r| r.get(0),
            )
            .ok();
        let enriched = doc.map(|mut d| {
            let (burst_primary_hash, burst_primary_title) =
                MeshDatabase::resolve_burst_primary_info(&conn, &file_hash, &d.markdown_content);
            if let Some(ref title) = burst_primary_title {
                let target_hash = burst_primary_hash.as_deref().unwrap_or("");
                let rewritten = d
                    .markdown_content
                    .lines()
                    .map(|line| {
                        let trimmed = line.trim();
                        if let Some(raw_val) = trimmed
                            .strip_prefix("- 所属代表卡：")
                            .or_else(|| trimmed.strip_prefix("- 所属代表卡:"))
                        {
                            let val = raw_val.trim();
                            let looks_like_hash = (32..=64).contains(&val.len())
                                && val.bytes().all(|b| b.is_ascii_hexdigit());
                            if looks_like_hash || (!target_hash.is_empty() && val == target_hash) {
                                return format!("- 所属代表卡：{}", title);
                            }
                        }
                        line.to_string()
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                d.markdown_content = rewritten;
            }
            KbDocEnriched {
                doc: d,
                file_path,
                burst_primary_hash,
                burst_primary_title,
            }
        });
        Ok::<_, anyhow::Error>(enriched)
    })
    .await;

    match doc_res {
        Ok(Ok(Some(doc))) => (axum::http::StatusCode::OK, Json(ApiResponse::ok(Some(doc)))),
        Ok(Ok(None)) => (
            axum::http::StatusCode::NOT_FOUND,
            Json(ApiResponse::err(404, "Knowledge base document not found")),
        ),
        Ok(Err(e)) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(500, e.to_string())),
        ),
        Err(e) => (
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(500, e.to_string())),
        ),
    }
}

#[derive(Debug, Deserialize, Default)]
pub struct KbSyncRequest {
    pub directory: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct KbStatsResponse {
    #[serde(flatten)]
    pub stats: KbStatsDto,
    pub queue_size: usize,
}

static KB_STATS_CACHE: tokio::sync::RwLock<Option<(std::time::Instant, KbStatsDto)>> =
    tokio::sync::RwLock::const_new(None);

/// GET /api/v1/kb/stats - 获取知识库整体统计（覆盖索引毫秒级查询 + 30 秒缓存 + spawn_blocking）
pub async fn get_kb_stats_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<KbStatsResponse>> {
    let queue_size = state.kb_worker.get().map(|w| w.get_queue_size()).unwrap_or(0);

    if let Some((instant, ref cached)) = *KB_STATS_CACHE.read().await {
        if instant.elapsed() < std::time::Duration::from_secs(30) {
            return Json(ApiResponse::ok(KbStatsResponse {
                stats: cached.clone(),
                queue_size,
            }));
        }
    }

    let conn_ref = state.content_read_conn.clone();
    let stats_res = tokio::task::spawn_blocking(move || {
        let conn = conn_ref.lock().unwrap();
        MeshDatabase::get_kb_stats(&conn)
    })
    .await;

    match stats_res {
        Ok(Ok(stats)) => {
            let mut w = KB_STATS_CACHE.write().await;
            *w = Some((std::time::Instant::now(), stats.clone()));
            Json(ApiResponse::ok(KbStatsResponse { stats, queue_size }))
        }
        Ok(Err(e)) => Json(ApiResponse::err(500, e.to_string())),
        Err(e) => Json(ApiResponse::err(500, e.to_string())),
    }
}

/// POST /api/v1/kb/sync - 触发对指定或所有共享目录的静默建库同步
pub async fn trigger_kb_sync_handler(
    State(state): State<Arc<DaemonState>>,
    payload: Option<Json<KbSyncRequest>>,
) -> Json<ApiResponse<usize>> {
    let mut total_enqueued = 0;
    if let Some(worker) = state.kb_worker.get() {
        if let Some(Json(req)) = payload {
            if let Some(dir) = req.directory {
                let path = std::path::PathBuf::from(dir);
                if path.exists() {
                    total_enqueued += worker.enqueue_directory(&path);
                }
            }
        }

        if total_enqueued == 0 {
            let shares = {
                let cfg = state.config.lock().unwrap();
                cfg.shared_directories.clone()
            };
            for share in shares {
                let path = std::path::PathBuf::from(share);
                if path.exists() {
                    total_enqueued += worker.enqueue_directory(&path);
                }
            }
        }
    }

    info!("[LAN_INTERACTION] KB_SYNC_TRIGGERED: Enqueued {} documents for indexing", total_enqueued);
    Json(ApiResponse::ok(total_enqueued))
}

/// GET /api/v1/kb/hyperedges - 查询知识图谱超边列表
pub async fn get_kb_hyperedges_handler(
    State(state): State<Arc<DaemonState>>,
    Query(query): Query<KbHyperedgesQuery>,
) -> Json<ApiResponse<Vec<KbHyperedgeDto>>> {
    let conn_ref = state.content_read_conn.clone();
    let res = tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<KbHyperedgeDto>> {
        let conn = conn_ref.lock().unwrap();
        if let Some(ref hash) = query.file_hash {
            MeshDatabase::query_hyperedges_for_file(&conn, hash)
        } else {
            let mut stmt = conn.prepare("SELECT edge_id, edge_type, edge_name, weight, member_hashes_json, metadata_json, created_at, updated_at FROM kb_hyperedges ORDER BY updated_at DESC LIMIT 50")?;
            let rows = stmt.query_map([], |row| {
                let hashes_str: String = row.get(4)?;
                let meta_str: Option<String> = row.get(5)?;
                Ok(KbHyperedgeDto {
                    edge_id: row.get(0)?,
                    edge_type: row.get(1)?,
                    edge_name: row.get(2)?,
                    weight: row.get::<_, f64>(3)? as f32,
                    member_hashes: serde_json::from_str(&hashes_str).unwrap_or_default(),
                    metadata: meta_str.and_then(|s| serde_json::from_str(&s).ok()),
                    created_at: row.get(6)?,
                    updated_at: row.get(7)?,
                })
            })?;
            Ok(rows.flatten().collect())
        }
    })
    .await;

    match res {
        Ok(Ok(list)) => Json(ApiResponse::ok(list)),
        Ok(Err(e)) => Json(ApiResponse::err(500, e.to_string())),
        Err(e) => Json(ApiResponse::err(500, e.to_string())),
    }
}

static MODEL_CACHE: tokio::sync::RwLock<Option<(std::time::Instant, Option<(String, String)>)>> =
    tokio::sync::RwLock::const_new(None);
static OVERVIEW_CACHE: tokio::sync::RwLock<Option<(std::time::Instant, KbOverviewDto)>> =
    tokio::sync::RwLock::const_new(None);
static OVERVIEW_REFRESHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 后台静默预热/刷新“知识大厅”全景快照缓存（绝不阻塞前台 HTTP 请求）
pub fn spawn_background_overview_refresh(state: Arc<DaemonState>) {
    if OVERVIEW_REFRESHING
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst,
        )
        .is_err()
    {
        return;
    }

    let handle = tokio::runtime::Handle::try_current()
        .ok()
        .or_else(|| state.runtime_handle.clone());
    let Some(handle) = handle else {
        OVERVIEW_REFRESHING.store(false, std::sync::atomic::Ordering::SeqCst);
        return;
    };

    handle.spawn(async move {
        let conn_arc = state.content_read_conn.clone();
        let res = tokio::task::spawn_blocking(move || {
            let conn = mesh_core::lock_conn_safe(&conn_arc);
            KbOrganizer::build_overview(&conn)
        })
        .await;

        if let Ok(Ok(overview)) = res {
            let mut w = OVERVIEW_CACHE.write().await;
            *w = Some((std::time::Instant::now(), overview));
        }
        OVERVIEW_REFRESHING.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

/// 知识库内容/卡片/分类变更后，立即失效全景缓存、后台重算并广播 WebSocket 事件通知前端自动刷新
pub fn notify_kb_updated(state: Arc<DaemonState>, reason: impl Into<String>) {
    let reason = reason.into();
    let handle = tokio::runtime::Handle::try_current()
        .ok()
        .or_else(|| state.runtime_handle.clone());
    let Some(handle) = handle else {
        let _ = state.ws_sender.send(mesh_protocol::ws::WsServerMessage::KbUpdated { reason });
        return;
    };

    handle.spawn(async move {
        {
            let mut w = OVERVIEW_CACHE.write().await;
            *w = None;
        }
        let conn_arc = state.content_read_conn.clone();
        let res = tokio::task::spawn_blocking(move || {
            let conn = mesh_core::lock_conn_safe(&conn_arc);
            KbOrganizer::build_overview(&conn)
        })
        .await;

        if let Ok(Ok(overview)) = res {
            let mut w = OVERVIEW_CACHE.write().await;
            *w = Some((std::time::Instant::now(), overview));
        }
        let _ = state.ws_sender.send(mesh_protocol::ws::WsServerMessage::KbUpdated { reason });
    });
}

/// 探测当前系统是否有可用的大模型 (本地 Slot、本地 Ollama、第三方 Provider 或局域网算力代工节点)
pub async fn detect_available_ai_model(state: &DaemonState) -> Option<(String, String)> {
    if let Some((instant, ref opt)) = *MODEL_CACHE.read().await {
        if instant.elapsed() < std::time::Duration::from_secs(15) {
            return opt.clone();
        }
    }

    let detected = detect_available_ai_model_inner(state).await;
    let mut w = MODEL_CACHE.write().await;
    *w = Some((std::time::Instant::now(), detected.clone()));
    detected
}

async fn detect_available_ai_model_inner(state: &DaemonState) -> Option<(String, String)> {
    // 1. 🌟 检查局域网协同加速策略：如果本机未开启本地加速计算 (enable_compute == false)，且局域网内有开启了加速的算力节点 (例如对端 RTX 2060 开启了协助)
    // 优先将文档阅读与分析外溢至局域网空闲算力节点计算，保护本机日常流畅与前台性能
    let local_compute_enabled = {
        let cfg = state.config.lock().unwrap();
        cfg.enable_compute
    };

    if !local_compute_enabled {
        for peer in state.peers.get_peers() {
            if let Some(ref cw) = peer.capabilities.compute_worker {
                if cw.enabled {
                    // 优先选用纯文本模型 (如 qwen2.5:3b / qwen2.5:7b)，避免使用多模态视觉模型 (如 qwen2.5vl) 增加不必要的视觉编码器加载开销
                    let model = cw
                        .installed_models
                        .iter()
                        .find(|m| {
                            let lower = m.to_lowercase();
                            !lower.contains("vl")
                                && !lower.contains("vision")
                                && !lower.contains("moondream")
                        })
                        .cloned()
                        .or_else(|| cw.installed_models.first().cloned())
                        .unwrap_or_else(|| "lan_compute_worker".to_string());
                    info!(
                        "[KB_AI] 本机未开启本地加速计算，自动将 AI 阅读调度至局域网算力节点 [{}] ({}:{}, model={}) 协同加速",
                        peer.name, peer.ip, peer.port, model
                    );
                    return Some((format!("peer:{}", peer.node_id), model));
                }
            }
        }
    }

    // 2. 检查槽位绑定 (优先使用 "doc_reading", "summary", "chat", "general")
    // 注意：AI 槽位绑定存储在 lanmesh_core.db 中，必须使用 core_read_conn
    if let Ok(conn) = state.core_read_conn.lock() {
        if let Ok(slots) = MeshDatabase::list_ai_slot_bindings(&conn) {
            for slot_id in &["doc_reading", "summary", "chat", "general"] {
                if let Some(binding) = slots.iter().find(|s| s.slot_id == *slot_id) {
                    if !binding.model_name.trim().is_empty() {
                        return Some((binding.provider_id.clone(), binding.model_name.clone()));
                    }
                }
            }
        }
    }

    // 3. 检查本地是否有已安装的 Ollama 模型
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_millis(800))
        .build()
        .unwrap_or_default();

    if let Ok(resp) = client.get("http://127.0.0.1:11434/api/tags").send().await {
        if resp.status().is_success() {
            if let Ok(json) = resp.json::<serde_json::Value>().await {
                if let Some(arr) = json.get("models").and_then(|m| m.as_array()) {
                    if let Some(first_model) = arr.first().and_then(|m| m.get("name")).and_then(|n| n.as_str()) {
                        return Some(("ollama_local".to_string(), first_model.to_string()));
                    }
                }
            }
        }
    }

    // 4. 检查已配置且启用的第三方 Provider (如 DeepSeek, OpenAI)
    if let Ok(conn) = state.core_read_conn.lock() {
        if let Ok(providers) = MeshDatabase::list_ai_providers(&conn) {
            for p in &providers {
                if p.enabled && p.driver_type == "openai_compatible" {
                    if let Some(ref key) = p.api_key {
                        if !key.trim().is_empty() {
                            let model = if p.name.to_lowercase().contains("deepseek") {
                                "deepseek-chat"
                            } else {
                                "gpt-4o-mini"
                            };
                            return Some((p.id.clone(), model.to_string()));
                        }
                    }
                }
            }
        }
    }

    // 5. 兜底检查局域网内是否有在线且启用的算力协助节点
    for peer in state.peers.get_peers() {
        if let Some(ref cw) = peer.capabilities.compute_worker {
            if cw.enabled {
                let model = cw.installed_models.first().cloned().unwrap_or_else(|| "lan_compute_worker".to_string());
                return Some((format!("peer:{}", peer.node_id), model));
            }
        }
    }

    None
}

/// GET /api/v1/kb/overview - 获取“知识大厅”全景概览（Stale-While-Revalidate：有缓存毫秒级秒返 + 后台静默刷新）
pub async fn get_kb_overview_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<KbOverviewDto>> {
    // 1. 优先命中内存快照缓存（Stale-While-Revalidate）：只要有缓存立刻秒返，若超过 30 秒则在后台静默刷新
    {
        let cache = OVERVIEW_CACHE.read().await;
        if let Some((instant, ref ov)) = *cache {
            let cached = ov.clone();
            if instant.elapsed() >= std::time::Duration::from_secs(30) {
                spawn_background_overview_refresh(state.clone());
            }
            return Json(ApiResponse::ok(cached));
        }
    }

    // 2. 首次无缓存：直接构建并返回，同时写入缓存（不再同步等待耗时的 Ollama 网络探测）
    let conn_arc = state.content_read_conn.clone();
    let res = tokio::task::spawn_blocking(move || {
        let conn = conn_arc.lock().unwrap();
        KbOrganizer::build_overview(&conn)
    }).await;

    match res {
        Ok(Ok(overview)) => {
            let mut w = OVERVIEW_CACHE.write().await;
            *w = Some((std::time::Instant::now(), overview.clone()));
            Json(ApiResponse::ok(overview))
        }
        Ok(Err(e)) => Json(ApiResponse::err(500, format!("Failed to build KB overview: {}", e))),
        Err(e) => Json(ApiResponse::err(500, format!("Task join error: {}", e))),
    }
}

/// GET /api/v1/kb/topics/:topic_id/documents - 获取指定业务主题分类下的所有文档
pub async fn get_topic_documents_handler(
    State(state): State<Arc<DaemonState>>,
    Path(topic_id): Path<String>,
) -> Json<ApiResponse<Vec<KbDocumentDto>>> {
    let conn_ref = state.content_read_conn.clone();
    let res = tokio::task::spawn_blocking(move || {
        let conn = conn_ref.lock().unwrap();
        MeshDatabase::get_topic_documents(&conn, &topic_id)
    })
    .await;

    match res {
        Ok(Ok(docs)) => Json(ApiResponse::ok(docs)),
        Ok(Err(e)) => Json(ApiResponse::err(500, format!("Failed to get topic documents: {}", e))),
        Err(e) => Json(ApiResponse::err(500, format!("Task join error: {}", e))),
    }
}

/// POST /api/v1/kb/overview/refresh - 重新汇总知识库统计与主题概览（不触发旧规则假主题）
pub async fn refresh_kb_overview_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<KbOverviewDto>> {
    let conn_ref = state.content_read_conn.clone();
    let res = tokio::task::spawn_blocking(move || {
        let conn = conn_ref.lock().unwrap();
        KbOrganizer::build_overview(&conn)
    })
    .await;
    match res {
        Ok(Ok(overview)) => {
            let mut w = OVERVIEW_CACHE.write().await;
            *w = Some((std::time::Instant::now(), overview.clone()));
            Json(ApiResponse::ok(overview))
        }
        Ok(Err(e)) => Json(ApiResponse::err(500, format!("Failed to build overview: {}", e))),
        Err(e) => Json(ApiResponse::err(500, format!("Task join error: {}", e))),
    }
}

/// POST /api/v1/kb/overview/refine - 调度大模型对知识库进行全局深度提炼与洞察总结
pub async fn refine_kb_overview_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<KbOverviewDto>> {
    let available_model = detect_available_ai_model(&state).await;
    let (provider_id, model_name) = match available_model {
        Some(m) => m,
        None => {
            return Json(ApiResponse::err(
                400,
                "未检测到可用的本地 Ollama 模型、第三方大模型 API 或局域网算力代工节点。请先配置 AI 服务。"
            ));
        }
    };

    // 提取知识库统计、核心主题与高频实体
    let (stats, topics, top_entities, sample_docs) = {
        let conn = state.content_read_conn.lock().unwrap();
        let stats = match MeshDatabase::get_kb_stats(&conn) {
            Ok(s) => s,
            Err(e) => return Json(ApiResponse::err(500, format!("获取知识库统计失败: {}", e))),
        };
        let topics = MeshDatabase::list_topics(&conn).unwrap_or_default();
        let top_entities = MeshDatabase::get_top_hyperedges(&conn, 8).unwrap_or_default();
        let sample_docs = MeshDatabase::list_all_kb_document_summaries(&conn).unwrap_or_default();
        (stats, topics, top_entities, sample_docs)
    };

    if stats.total_documents == 0 {
        return Json(ApiResponse::err(400, "知识库当前暂无文档，请先添加共享目录并等待扫描完成"));
    }

    // 采样前 6 篇有代表性的文档构建 Prompt 上下文
    let mut docs_context = String::new();
    for (i, (_hash, title, format, preview, char_count)) in sample_docs.iter().take(6).enumerate() {
        let snippet: String = preview.chars().take(120).collect();
        docs_context.push_str(&format!(
            "{}. 《{}》[{}] ({}字符): {}\n",
            i + 1,
            title,
            format,
            char_count,
            snippet
        ));
    }

    let topic_names: Vec<String> = topics.iter().filter(|t| t.doc_count > 0).map(|t| t.name.clone()).collect();
    let entity_names: Vec<String> = top_entities.iter().map(|e| e.edge_name.clone()).collect();

    let prompt = format!(
        "你是一个专业的去中心化知识库智能分析官。以下是当前设备已索引的部分核心知识库文档与实体特征：\n\n\
        【基础指标】共计 {} 篇文档，累计约 {} 字符，核心主题分布：{}\n\
        【高频关联实体/超边】：{}\n\n\
        【文档样本摘要】：\n{}\n\n\
        请结合以上内容，输出一段高水准、通俗易懂的「全局宏观知识全景简报与深度业务洞察」（字数约 150-250 字）。\n\
        要求：\n\
        1. 概述本设备的知识资产结构和核心业务/技术沉淀重心；\n\
        2. 提炼出 2~3 个最具代表性的重点方向或关键价值；\n\
        3. 语言专业、精炼凝练、条理分明，不要包含任何口头禅或寒暄。",
        stats.total_documents,
        stats.total_chars,
        topic_names.join("、"),
        entity_names.join("、"),
        docs_context
    );

    let system_prompt = "你是一个严谨客观的知识工程专家，擅长从非结构化多格式文档库中萃取宏观洞察与领域沉淀。直接输出精炼简报，禁止废话。".to_string();

    let req = AiExecuteRequest {
        slot_id: Some("doc_reading".to_string()),
        provider_id: if provider_id == "ollama_local" { None } else { Some(provider_id.clone()) },
        model_name: Some(model_name.clone()),
        prompt,
        system_prompt: Some(system_prompt),
        priority: 10, // VIP 用户点击优先执行
        temperature: Some(0.3),
        max_tokens: Some(600),
    };

    info!(
        "[KB_AI_REFINE] Launching AI deep refinement with model: {} (provider: {})",
        model_name, provider_id
    );

    let execute_res = state.ai_dispatcher.execute(req).await;
    match execute_res {
        Ok(res) => {
            if !res.success {
                let err_msg = res.error.unwrap_or_else(|| "AI model execution returned unsuccessful".to_string());
                return Json(ApiResponse::err(500, format!("AI 模型深度萃取失败: {}", err_msg)));
            }
            let cleaned = crate::ai_dispatcher::clean_think_tags(&res.output_text);
            let final_summary = if cleaned.is_empty() {
                res.output_text
            } else {
                cleaned
            };
            let actual_model = if res.model_used.is_empty() { model_name } else { res.model_used };

            let now = chrono::Utc::now().timestamp_millis();
            let new_digest = mesh_core::KbDigestDto {
                summary_text: final_summary,
                total_docs: stats.total_documents,
                total_chars: stats.total_chars,
                top_topics: topic_names,
                top_entities: entity_names,
                generated_at: now,
                is_ai_refined: true,
                refinement_model: Some(actual_model),
                has_available_model: true,
            };

            // 持久化保存
            {
                let conn = mesh_core::lock_conn_safe(&state.content_conn);
                if let Err(e) = MeshDatabase::save_digest(&conn, &new_digest) {
                    warn!("[KB_AI_REFINE] Failed to save AI refined digest: {}", e);
                }
            }

            // 重新组装并返回 overview
            let mut overview = {
                let conn = state.content_read_conn.lock().unwrap();
                KbOrganizer::build_overview(&conn).unwrap_or_else(|_| KbOverviewDto {
                    digest: Some(new_digest),
                    topics,
                    top_entities,
                    recent_timeline: Vec::new(),
                    stats,
                })
            };
            if let Some(ref mut d) = overview.digest {
                d.has_available_model = true;
            }
            let mut w = OVERVIEW_CACHE.write().await;
            *w = Some((std::time::Instant::now(), overview.clone()));
            Json(ApiResponse::ok(overview))
        }
        Err(e) => {
            warn!("[KB_AI_REFINE] AI execution failed: {}", e);
            Json(ApiResponse::err(500, format!("AI 模型深度萃取失败: {}", e)))
        }
    }
}

/// GET /api/v1/kb/cards?limit=60&offset=0&topic_id=...&topic_ids=...&media_type=all&include_skipped=false
pub async fn list_kb_cards_handler(
    State(state): State<Arc<DaemonState>>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Json<ApiResponse<KbCardsPageResponse>> {
    let limit = params
        .get("limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(60)
        .clamp(1, 200);
    let offset = params.get("offset").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
    let media_type = params
        .get("media_type")
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "all".to_string());
    let include_skipped = params
        .get("include_skipped")
        .map(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);

    let mut topic_ids: Vec<String> = Vec::new();
    if let Some(raw_ids) = params.get("topic_ids") {
        for part in raw_ids.split(',') {
            let trimmed = part.trim();
            if !trimmed.is_empty() && !topic_ids.iter().any(|x| x == trimmed) {
                topic_ids.push(trimmed.to_string());
            }
        }
    }
    if let Some(single_id) = params.get("topic_id") {
        let trimmed = single_id.trim();
        if !trimmed.is_empty() && !topic_ids.iter().any(|x| x == trimmed) {
            topic_ids.push(trimmed.to_string());
        }
    }

    let conn_ref = state.content_read_conn.clone();
    let res = tokio::task::spawn_blocking(move || {
        let conn = conn_ref.lock().unwrap();
        let (rows, total, all_total) = MeshDatabase::list_document_cards_filtered(
            &conn,
            limit,
            offset,
            &topic_ids,
            &media_type,
            include_skipped,
        )?;
        let items: Vec<KbCardEnriched> = rows
            .into_iter()
            .map(|(card, format, file_path)| KbCardEnriched {
                card,
                format,
                file_path,
            })
            .collect();
        let has_more = offset + items.len() < total;
        Ok::<_, anyhow::Error>(KbCardsPageResponse {
            items,
            total,
            all_total,
            limit,
            offset,
            has_more,
        })
    })
    .await;

    match res {
        Ok(Ok(page)) => Json(ApiResponse::ok(page)),
        Ok(Err(e)) => Json(ApiResponse::err(500, format!("Failed to list KB cards: {}", e))),
        Err(e) => Json(ApiResponse::err(500, format!("Task join error: {}", e))),
    }
}

/// GET /api/v1/kb/card/:hash
pub async fn get_kb_card_handler(
    State(state): State<Arc<DaemonState>>,
    Path(hash): Path<String>,
) -> Json<ApiResponse<Option<mesh_core::KbDocumentCardDto>>> {
    let conn_ref = state.content_read_conn.clone();
    let res = tokio::task::spawn_blocking(move || {
        let conn = conn_ref.lock().unwrap();
        MeshDatabase::get_document_card(&conn, &hash)
    })
    .await;

    match res {
        Ok(Ok(card)) => Json(ApiResponse::ok(card)),
        Ok(Err(e)) => Json(ApiResponse::err(500, format!("Failed to get KB card: {}", e))),
        Err(e) => Json(ApiResponse::err(500, format!("Task join error: {}", e))),
    }
}

/// GET /api/v1/kb/agentic_status
pub async fn get_agentic_kb_status_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<crate::agentic_kb_worker::AgenticKbStatusDto>> {
    if let Some(worker) = state.agentic_kb_worker.get() {
        Json(ApiResponse::ok(worker.get_status()))
    } else {
        Json(ApiResponse::err(503, "Agentic KB Worker not ready".to_string()))
    }
}

/// POST /api/v1/kb/agentic_trigger
pub async fn trigger_agentic_kb_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<String>> {
    if let Some(worker) = state.agentic_kb_worker.get() {
        worker.trigger();
        Json(ApiResponse::ok("Agentic KB Worker triggered".to_string()))
    } else {
        Json(ApiResponse::err(503, "Agentic KB Worker not ready".to_string()))
    }
}

#[derive(Debug, Deserialize)]
pub struct KbAgenticToggleRequest {
    pub enabled: bool,
}

/// POST /api/v1/kb/agentic/toggle - 切换并持久化 AI 智能阅读开关
pub async fn toggle_agentic_kb_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<KbAgenticToggleRequest>,
) -> Json<ApiResponse<crate::agentic_kb_worker::AgenticKbStatusDto>> {
    if let Some(worker) = state.agentic_kb_worker.get() {
        worker.set_enabled(payload.enabled);
        Json(ApiResponse::ok(worker.get_status()))
    } else {
        Json(ApiResponse::err(503, "Agentic KB Worker not ready".to_string()))
    }
}

#[derive(Debug, Deserialize)]
pub struct BurstGroupsQueryRequest {
    pub file_hashes: Vec<String>,
}

/// POST /api/v1/kb/burst-groups/query - 批量查询相册文件的连拍组信息与成员详情
pub async fn query_burst_groups_handler(
    State(state): State<Arc<DaemonState>>,
    Json(req): Json<BurstGroupsQueryRequest>,
) -> Json<ApiResponse<serde_json::Value>> {
    let conn = state.content_read_conn.lock().unwrap();
    let map = match MeshDatabase::get_media_groups_map_for_hashes(&conn, &req.file_hashes) {
        Ok(m) => m,
        Err(e) => return Json(ApiResponse::err(500, format!("查询连拍组失败: {}", e))),
    };

    let mut groups_by_hash = serde_json::Map::new();
    let mut unique_groups: std::collections::HashMap<String, serde_json::Value> =
        std::collections::HashMap::new();

    for (fh, (grp, member)) in &map {
        groups_by_hash.insert(
            fh.clone(),
            serde_json::json!({
                "group_id": grp.group_id,
                "role": member.role,
                "alt_index": member.alt_index,
                "primary_hash": grp.primary_hash,
                "member_count": grp.member_count,
                "diff_note": member.diff_note,
            }),
        );

        if !unique_groups.contains_key(&grp.group_id) {
            let core_conn = state.core_read_conn.lock().unwrap();
            let enriched_members: Vec<serde_json::Value> = grp
                .members
                .iter()
                .map(|m| {
                    let local_meta: Option<(String, String, i64)> = conn
                        .query_row(
                            "SELECT file_name, file_path, file_size FROM files WHERE file_hash = ?1 LIMIT 1",
                            rusqlite::params![&m.file_hash],
                            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                        )
                        .ok();
                    let (file_name, file_path, size_bytes, mount_id) = match local_meta {
                        Some((fnm, fp, sz)) => (fnm, fp, sz, None::<String>),
                        None => {
                            let mounted: Option<(String, String, String, i64)> = core_conn
                                .query_row(
                                    "SELECT mount_id, file_name, relative_path, file_size FROM mounted_files WHERE virtual_hash = ?1 LIMIT 1",
                                    rusqlite::params![&m.file_hash],
                                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                                )
                                .ok();
                            match mounted {
                                Some((mid, fnm, rp, sz)) => (fnm, rp, sz, Some(mid)),
                                None => (String::new(), String::new(), 0, None),
                            }
                        }
                    };
                    let card_title: Option<String> = conn
                        .query_row(
                            "SELECT title FROM kb_document_cards WHERE file_hash = ?1",
                            rusqlite::params![&m.file_hash],
                            |r| r.get(0),
                        )
                        .ok();
                    serde_json::json!({
                        "file_hash": m.file_hash,
                        "role": m.role,
                        "alt_index": m.alt_index,
                        "taken_at": m.taken_at,
                        "diff_note": m.diff_note,
                        "file_name": file_name,
                        "file_path": file_path,
                        "size_bytes": size_bytes,
                        "mount_id": mount_id,
                        "title": card_title,
                    })
                })
                .collect();

            unique_groups.insert(
                grp.group_id.clone(),
                serde_json::json!({
                    "group_id": grp.group_id,
                    "group_type": grp.group_type,
                    "primary_hash": grp.primary_hash,
                    "member_count": grp.member_count,
                    "source": grp.source,
                    "members": enriched_members,
                }),
            );
        }
    }

    Json(ApiResponse::ok(serde_json::json!({
        "groups_by_hash": groups_by_hash,
        "groups": unique_groups,
    })))
}

#[derive(Debug, Deserialize)]
pub struct SetBurstPrimaryRequest {
    pub group_id: Option<String>,
    pub new_primary_hash: String,
}

/// POST /api/v1/kb/burst-groups/set-primary - 桌面相册一键切换连拍组唯一「精选」代表帧
pub async fn set_burst_primary_handler(
    State(state): State<Arc<DaemonState>>,
    Json(req): Json<SetBurstPrimaryRequest>,
) -> Json<ApiResponse<serde_json::Value>> {
    let new_primary = req.new_primary_hash.trim();
    if new_primary.is_empty() {
        return Json(ApiResponse::err(400, "new_primary_hash 不能为空".to_string()));
    }
    let gid_or_hash = req
        .group_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(new_primary);

    let updated = {
        let mut conn = mesh_core::lock_conn_safe(&state.content_conn);
        let tx = match conn.transaction() {
            Ok(t) => t,
            Err(e) => return Json(ApiResponse::err(500, format!("开启事务失败: {}", e))),
        };
        let grp = match MeshDatabase::set_media_group_primary(&tx, gid_or_hash, new_primary) {
            Ok(g) => g,
            Err(e) => return Json(ApiResponse::err(400, format!("切换代表帧失败: {}", e))),
        };
        if let Err(e) = tx.commit() {
            return Json(ApiResponse::err(500, format!("提交事务失败: {}", e)));
        }
        grp
    };

    notify_kb_updated(state, "ui_burst_primary");
    Json(ApiResponse::ok(serde_json::json!({
        "updated": true,
        "group": updated,
    })))
}

#[derive(Debug, Deserialize)]
pub struct CleanBurstAlternatesRequest {
    pub group_id: String,
    #[serde(default)]
    pub file_hashes: Option<Vec<String>>,
}

/// POST /api/v1/kb/burst-groups/clean-alternates - 保留唯一「精选」，安全清理组内备选帧文件与索引
pub async fn clean_burst_alternates_handler(
    State(state): State<Arc<DaemonState>>,
    Json(req): Json<CleanBurstAlternatesRequest>,
) -> Json<ApiResponse<serde_json::Value>> {
    let group_id = req.group_id.trim();
    if group_id.is_empty() {
        return Json(ApiResponse::err(400, "group_id 不能为空".to_string()));
    }

    let shared_dirs = {
        let conn = state.core_read_conn.lock().unwrap();
        MeshDatabase::get_shared_directories(&conn).unwrap_or_default()
    };
    let canon_roots: Vec<std::path::PathBuf> = shared_dirs
        .into_iter()
        .map(|s| {
            let p = std::path::PathBuf::from(&s);
            std::fs::canonicalize(&p).unwrap_or(p)
        })
        .collect();

    let targets: Vec<(String, String, i64)> = {
        let conn = state.content_read_conn.lock().unwrap();
        let grp = match MeshDatabase::get_media_group_by_id(&conn, group_id) {
            Ok(Some(g)) => g,
            Ok(None) => return Json(ApiResponse::err(404, "未找到指定连拍组".to_string())),
            Err(e) => return Json(ApiResponse::err(500, format!("查询连拍组失败: {}", e))),
        };

        let filter_set: Option<std::collections::HashSet<String>> = req
            .file_hashes
            .map(|list| list.into_iter().map(|s| s.trim().to_string()).collect());

        let mut list = Vec::new();
        for m in grp.members {
            // 安全红线：绝不允许删除当前「精选」代表帧
            if m.role != "alternate" {
                continue;
            }
            if let Some(ref fs) = filter_set {
                if !fs.contains(&m.file_hash) {
                    continue;
                }
            }
            if let Ok(mut stmt) = conn.prepare("SELECT file_path, file_size FROM files WHERE file_hash = ?1") {
                if let Ok(rows) = stmt.query_map(rusqlite::params![&m.file_hash], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                }) {
                    for (fp, fsize) in rows.flatten() {
                        list.push((m.file_hash.clone(), fp, fsize));
                    }
                }
            }
        }
        list
    };

    if targets.is_empty() {
        return Json(ApiResponse::err(400, "没有可清理的备选帧文件".to_string()));
    }

    let mut deleted_hashes: Vec<String> = Vec::new();
    let mut freed_bytes: i64 = 0;
    let mut failed: Vec<String> = Vec::new();

    for (fh, raw_path, fsize) in targets {
        if raw_path.contains("..") {
            failed.push(format!("{}: 非法路径", raw_path));
            continue;
        }
        let p = std::path::PathBuf::from(&raw_path);
        let canon = std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
        let in_shared = canon_roots.iter().any(|root| canon.starts_with(root));
        if !in_shared {
            failed.push(format!("{}: 不在已授权共享目录内", raw_path));
            continue;
        }
        if canon.exists() {
            if let Err(e) = std::fs::remove_file(&canon) {
                failed.push(format!("{}: 删除失败 ({})", raw_path, e));
                continue;
            }
        }
        freed_bytes += fsize.max(0);
        if !deleted_hashes.contains(&fh) {
            deleted_hashes.push(fh);
        }
    }

    if !deleted_hashes.is_empty() {
        {
            let mut conn = mesh_core::lock_conn_safe(&state.content_conn);
            if let Ok(tx) = conn.transaction() {
                for fh in &deleted_hashes {
                    let _ = tx.execute("DELETE FROM files WHERE file_hash = ?1", rusqlite::params![fh]);
                    let _ = tx.execute("DELETE FROM photo_metadata WHERE file_hash = ?1", rusqlite::params![fh]);
                }
                let _ = MeshDatabase::purge_kb_assets_for_hashes(&tx, &deleted_hashes);
                let _ = tx.commit();
            };
        }
        notify_kb_updated(state, "ui_burst_clean");
    }

    Json(ApiResponse::ok(serde_json::json!({
        "deleted_count": deleted_hashes.len(),
        "freed_bytes": freed_bytes,
        "deleted_hashes": deleted_hashes,
        "failed": failed,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mesh_core::{MeshClipboard, MeshConfig, MeshDatabase, PeerRegistry, ThumbnailGenerator};
    use std::sync::{Arc, Mutex};

    #[test]
    fn notify_kb_updated_from_plain_os_thread_does_not_panic() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let temp_dir = std::env::temp_dir().join(format!(
            "lanmesh_kb_notify_test_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&temp_dir);

        let (state, mut ws_rx) = rt.block_on(async {
            let conn = Arc::new(Mutex::new(MeshDatabase::open_in_memory().unwrap()));
            let config = MeshConfig {
                data_dir: temp_dir.clone(),
                ..Default::default()
            };
            let peers = PeerRegistry::new();
            let (clip, _) = MeshClipboard::new();
            let clipboard = Arc::new(clip);
            let thumbnails = Arc::new(ThumbnailGenerator::new(&temp_dir));
            DaemonState::new(config, conn, peers, clipboard, thumbnails)
        });
        let state_arc = Arc::new(state);
        assert!(state_arc.runtime_handle.is_some());

        // 从纯 OS 线程（无 Tokio 上下文）调用 notify_kb_updated，验证不会 panic 且能正常发送 WsServerMessage::KbUpdated
        let state_bg = state_arc.clone();
        std::thread::spawn(move || {
            notify_kb_updated(state_bg, "kb_indexed");
        })
        .join()
        .expect("notify_kb_updated from OS thread must not panic");

        let msg = rt
            .block_on(async {
                tokio::time::timeout(std::time::Duration::from_secs(5), ws_rx.recv()).await
            })
            .expect("timed out waiting for KbUpdated")
            .expect("ws channel closed");

        match msg {
            mesh_protocol::ws::WsServerMessage::KbUpdated { reason } => {
                assert_eq!(reason, "kb_indexed");
            }
            other => panic!("unexpected ws message: {:?}", other),
        }

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
