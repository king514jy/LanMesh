use crate::state::DaemonState;
use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Json, Response,
    },
};
use futures_util::stream;
use mesh_core::{
    chunk_document_markdown, inspect_document_with_options, read_chunks_with_budget,
    read_lines_with_budget, search_in_document, DocChunk, KbDigestDto, KbDocumentCardDto,
    MeshDatabase,
};
use mesh_protocol::rest::ApiResponse;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tracing::{info, warn};

/// Streamable HTTP 会话表（记录 Mcp-Session-Id 及最近活跃时间）
static MCP_SESSIONS: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();

/// Legacy HTTP+SSE (2024-11-05) 会话表：sessionId -> SSE 响应发送端
static LEGACY_SSE_SESSIONS: OnceLock<Mutex<HashMap<String, mpsc::UnboundedSender<String>>>> =
    OnceLock::new();

struct LegacySseSessionGuard {
    session_id: String,
}

impl Drop for LegacySseSessionGuard {
    fn drop(&mut self) {
        if let Some(map) = LEGACY_SSE_SESSIONS.get() {
            if let Ok(mut guard) = map.lock() {
                guard.remove(&self.session_id);
            }
        }
    }
}

fn register_mcp_session() -> String {
    let session_id = uuid::Uuid::new_v4().to_string();
    let map = MCP_SESSIONS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut guard) = map.lock() {
        let now = Instant::now();
        if guard.len() > 1024 {
            guard.retain(|_, ts| now.duration_since(*ts) < Duration::from_secs(3600));
            if guard.len() > 1024 {
                guard.clear();
            }
        }
        guard.insert(session_id.clone(), now);
    }
    session_id
}

fn touch_mcp_session(session_id: &str) {
    if let Some(map) = MCP_SESSIONS.get() {
        if let Ok(mut guard) = map.lock() {
            if let Some(ts) = guard.get_mut(session_id) {
                *ts = Instant::now();
            }
        }
    }
}

/// 大文档切片内存缓存（按 file_hash 缓存，避免 WorkBuddy 连续翻页时重复全量切片）
static CHUNK_CACHE: OnceLock<Mutex<HashMap<String, Vec<DocChunk>>>> = OnceLock::new();

/// 按需懒加载本地人脸识别引擎（仅当 registered_faces 非空时才初始化，未注册时零内存/CPU 开销）
static FACE_ENGINE: OnceLock<Mutex<Option<mesh_core::FaceEngine>>> = OnceLock::new();

fn run_face_match_on_image(
    state: &DaemonState,
    visual_path: &std::path::Path,
) -> Vec<String> {
    let registered: Vec<(String, Vec<f32>)> = {
        let conn = state.content_read_conn.lock().unwrap();
        match MeshDatabase::list_registered_faces(&conn) {
            Ok(list) if !list.is_empty() => list
                .into_iter()
                .map(|(_, name, role, emb, _, _)| {
                    let label = match role.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                        Some(r) => format!("{}（{}）", name, r),
                        None => name,
                    };
                    (label, emb)
                })
                .collect(),
            _ => return Vec::new(),
        }
    };

    let engine_mutex = FACE_ENGINE.get_or_init(|| Mutex::new(None));
    let Ok(mut guard) = engine_mutex.lock() else {
        return Vec::new();
    };
    if guard.is_none() {
        if let Ok(env) = mesh_ocr::engine::get_shared_ort_environment() {
            mesh_core::face::set_shared_ort_environment(env);
        }
        match mesh_core::FaceEngine::try_init() {
            Ok(eng) => *guard = Some(eng),
            Err(e) => {
                warn!("[MCP_FACE] FaceEngine 暂不可用（跳过人脸识别）: {}", e);
                return Vec::new();
            }
        }
    }
    if let Some(ref mut engine) = *guard {
        engine.match_registered_names_in_file(visual_path, &registered, 0.45)
    } else {
        Vec::new()
    }
}

fn get_cached_chunks(file_hash: &str, markdown: &str) -> Vec<DocChunk> {
    let cache_mutex = CHUNK_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache_mutex.lock() {
        if let Some(cached) = guard.get(file_hash) {
            return cached.clone();
        }
    }
    let chunks = chunk_document_markdown(markdown, 1800, 150);
    if let Ok(mut guard) = cache_mutex.lock() {
        if guard.len() > 64 {
            guard.clear();
        }
        guard.insert(file_hash.to_string(), chunks.clone());
    }
    chunks
}

#[derive(Debug, Deserialize)]
pub struct JsonRpcRequest {
    #[allow(dead_code)]
    pub jsonrpc: Option<String>,
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Serialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Value>,
}

impl JsonRpcResponse {
    fn ok(id: Option<Value>, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    fn err(id: Option<Value>, code: i64, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(json!({
                "code": code,
                "message": message.into(),
            })),
        }
    }
}

/// 内部 Harness 权限护栏：严格校验目标路径是否位于用户已授权共享的目录内（防路径穿越）
fn validate_shared_path(state: &DaemonState, raw_path: &str) -> Result<PathBuf, String> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() {
        return Err("路径不能为空".to_string());
    }
    if trimmed.contains("..") {
        return Err("安全策略拦截：禁止包含上级目录穿越路径 (..)".to_string());
    }
    let target = PathBuf::from(trimmed);
    let canon_target = std::fs::canonicalize(&target).unwrap_or_else(|_| target.clone());

    let shared_dirs = {
        let conn = state.core_read_conn.lock().unwrap();
        MeshDatabase::get_shared_directories(&conn).unwrap_or_default()
    };

    for dir_path in shared_dirs {
        let root = PathBuf::from(&dir_path);
        let canon_root = std::fs::canonicalize(&root).unwrap_or(root);
        if canon_target.starts_with(&canon_root) {
            return Ok(canon_target);
        }
    }

    Err(format!(
        "安全策略拦截：路径 '{}' 不在已授权共享目录范围内，拒绝访问",
        raw_path
    ))
}

/// 跨设备透明路由：如果请求指定了非本机的 device_id，将 MCP tool call 转发到对端节点的 /mcp
async fn maybe_proxy_to_peer(
    state: &DaemonState,
    tool_name: &str,
    args: &Value,
) -> Option<Result<Value, String>> {
    let target_device = args
        .get("device_id")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("local") && !s.eq_ignore_ascii_case("all"))?;

    let local_id = {
        let cfg = state.config.lock().unwrap();
        cfg.node_id.clone()
    };
    if target_device == local_id {
        return None;
    }

    let peers = state.peers.get_peers();
    let peer = peers
        .into_iter()
        .find(|p| p.node_id == target_device || p.name.eq_ignore_ascii_case(target_device));

    let Some(peer) = peer else {
        return Some(Err(format!("未找到在线的局域网设备: {}", target_device)));
    };

    let host = if peer.ip.contains(':') && !peer.ip.starts_with('[') {
        format!("[{}]", peer.ip)
    } else {
        peer.ip.clone()
    };
    let url = format!("http://{}:{}/mcp", host, peer.port);

    // 转发给对端时清除 device_id，避免递归转发；若为视觉准备工具，请求对端本地抽帧后回传轻量 JPEG base64
    let mut forwarded_args = args.clone();
    if let Some(obj) = forwarded_args.as_object_mut() {
        obj.remove("device_id");
        if tool_name == "lanmesh_prepare_media_visual" {
            obj.insert("return_base64".to_string(), json!(true));
        }
    }

    let rpc_body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": tool_name,
            "arguments": forwarded_args,
        }
    });

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .unwrap_or_default();

    match client.post(&url).json(&rpc_body).send().await {
        Ok(resp) if resp.status().is_success() => match resp.text().await {
            Ok(body_text) => {
                let trimmed = body_text.trim_start();
                if trimmed.starts_with('<') {
                    return Some(Err(format!(
                        "局域网设备 [{}] 当前运行的 LanMesh 版本较旧，暂不支持远程文档精读或工单操作，请升级该设备上的 LanMesh 客户端后重试。",
                        peer.name
                    )));
                }
                match serde_json::from_str::<Value>(trimmed) {
                    Ok(val) => {
                        if let Some(text) = val
                            .pointer("/result/content/0/text")
                            .and_then(|v| v.as_str())
                        {
                            if let Ok(mut parsed) = serde_json::from_str::<Value>(text) {
                                // 若对端回传了轻量视觉图 base64，落地到本机独立临时目录并替换为本机可读 visual_path
                                if tool_name == "lanmesh_prepare_media_visual" {
                                    if let Some(b64) = parsed.get("visual_base64").and_then(|v| v.as_str()).map(|s| s.to_string()) {
                                        use base64::Engine;
                                        if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(&b64) {
                                            let fhash = parsed
                                                .get("file_hash")
                                                .and_then(|v| v.as_str())
                                                .unwrap_or("peer_media");
                                            let cache_dir = mesh_core::resolve_ai_visual_cache_dir();
                                            let local_path = cache_dir.join(format!("{}_peer.jpg", fhash));
                                            if std::fs::write(&local_path, bytes).is_ok() {
                                                mesh_core::prune_visual_cache_if_needed(&cache_dir, 200);
                                                if let Some(obj) = parsed.as_object_mut() {
                                                    obj.remove("visual_base64");
                                                    obj.insert(
                                                        "visual_path".to_string(),
                                                        json!(local_path.to_string_lossy().to_string()),
                                                    );
                                                }
                                            }
                                        }
                                    }
                                }
                                return Some(Ok(parsed));
                            }
                            return Some(Ok(json!({ "text": text })));
                        }
                        if let Some(err) = val.get("error") {
                            return Some(Err(format!("对端节点返回错误: {}", err)));
                        }
                        Some(Ok(val))
                    }
                    Err(e) => Some(Err(format!("解析对端节点 [{}] 响应失败: {}", peer.name, e))),
                }
            }
            Err(e) => Some(Err(format!("读取对端节点 [{}] 响应失败: {}", peer.name, e))),
        },
        Ok(resp) => Some(Err(format!("对端节点 [{}] 返回状态码: {}", peer.name, resp.status()))),
        Err(e) => Some(Err(format!("无法连接到局域网设备 [{}]: {}", peer.name, e))),
    }
}

/// POST /mcp - 标准 MCP JSON-RPC 2.0 Streamable HTTP 网关端点
fn negotiate_protocol_version(params: &Value) -> &'static str {
    match params.get("protocolVersion").and_then(|v| v.as_str()) {
        Some("2025-06-18") => "2025-06-18",
        Some("2025-03-26") => "2025-03-26",
        Some("2024-11-05") => "2024-11-05",
        _ => "2025-03-26",
    }
}

async fn process_single_jsonrpc(
    state: Arc<DaemonState>,
    req: JsonRpcRequest,
) -> (Option<JsonRpcResponse>, bool) {
    let is_initialize = req.method == "initialize";
    // JSON-RPC 2.0 规范：无 id 字段视为 Notification，不返回响应体
    if req.id.is_none() {
        return (None, false);
    }

    let resp = match req.method.as_str() {
        "initialize" => {
            let protocol_version = negotiate_protocol_version(&req.params);
            let res = json!({
                "protocolVersion": protocol_version,
                "capabilities": {
                    "tools": { "listChanged": false }
                },
                "serverInfo": {
                    "name": "lanmesh-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                }
            });
            JsonRpcResponse::ok(req.id, res)
        }
        "notifications/initialized" | "ping" | "logging/setLevel" => {
            JsonRpcResponse::ok(req.id, json!({}))
        }
        "tools/list" => {
            let res = json!({ "tools": mcp_tool_definitions() });
            JsonRpcResponse::ok(req.id, res)
        }
        "resources/list" => JsonRpcResponse::ok(req.id, json!({ "resources": [] })),
        "resources/templates/list" => {
            JsonRpcResponse::ok(req.id, json!({ "resourceTemplates": [] }))
        }
        "prompts/list" => JsonRpcResponse::ok(req.id, json!({ "prompts": [] })),
        "tools/call" => {
            let tool_name = req
                .params
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            let arguments = req
                .params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));

            if tool_name.is_empty() {
                JsonRpcResponse::err(req.id, -32602, "Missing tool name")
            } else {
                info!("[MCP_HARNESS] tools/call -> {}", tool_name);
                let outcome = dispatch_mcp_tool(state, tool_name, arguments).await;
                let payload = match outcome {
                    Ok(data) => json!({
                        "content": [{
                            "type": "text",
                            "text": serde_json::to_string_pretty(&data).unwrap_or_else(|_| data.to_string())
                        }],
                        "isError": false
                    }),
                    Err(err_msg) => json!({
                        "content": [{
                            "type": "text",
                            "text": err_msg
                        }],
                        "isError": true
                    }),
                };
                JsonRpcResponse::ok(req.id, payload)
            }
        }
        other => JsonRpcResponse::err(
            req.id,
            -32601,
            format!("Method not found: {}", other),
        ),
    };

    (Some(resp), is_initialize)
}

async fn process_jsonrpc_payload(
    state: Arc<DaemonState>,
    body: Value,
) -> (Option<Value>, Option<String>) {
    let mut new_session_id: Option<String> = None;

    match body {
        Value::Object(_) => match serde_json::from_value::<JsonRpcRequest>(body) {
            Ok(req) => {
                let (resp_opt, is_init) = process_single_jsonrpc(state, req).await;
                if is_init {
                    new_session_id = Some(register_mcp_session());
                }
                let val = resp_opt.map(|r| serde_json::to_value(r).unwrap_or(Value::Null));
                (val, new_session_id)
            }
            Err(e) => (
                Some(
                    serde_json::to_value(JsonRpcResponse::err(
                        None,
                        -32600,
                        format!("Invalid Request: {}", e),
                    ))
                    .unwrap_or(Value::Null),
                ),
                None,
            ),
        },
        Value::Array(items) => {
            if items.is_empty() {
                return (
                    Some(
                        serde_json::to_value(JsonRpcResponse::err(
                            None,
                            -32600,
                            "Invalid Request: empty batch",
                        ))
                        .unwrap_or(Value::Null),
                    ),
                    None,
                );
            }
            let mut responses = Vec::new();
            for item in items {
                match serde_json::from_value::<JsonRpcRequest>(item) {
                    Ok(req) => {
                        let (resp_opt, is_init) =
                            process_single_jsonrpc(state.clone(), req).await;
                        if is_init && new_session_id.is_none() {
                            new_session_id = Some(register_mcp_session());
                        }
                        if let Some(resp) = resp_opt {
                            responses.push(serde_json::to_value(resp).unwrap_or(Value::Null));
                        }
                    }
                    Err(e) => {
                        responses.push(
                            serde_json::to_value(JsonRpcResponse::err(
                                None,
                                -32600,
                                format!("Invalid Request: {}", e),
                            ))
                            .unwrap_or(Value::Null),
                        );
                    }
                }
            }
            if responses.is_empty() {
                (None, new_session_id)
            } else {
                (Some(Value::Array(responses)), new_session_id)
            }
        }
        _ => (
            Some(
                serde_json::to_value(JsonRpcResponse::err(
                    None,
                    -32600,
                    "Invalid Request",
                ))
                .unwrap_or(Value::Null),
            ),
            None,
        ),
    }
}

fn attach_session_header(resp: &mut Response, session_id: Option<&str>) {
    if let Some(sid) = session_id {
        if let Ok(val) = HeaderValue::from_str(sid) {
            resp.headers_mut()
                .insert(HeaderName::from_static("mcp-session-id"), val);
        }
    }
}

pub async fn mcp_rpc_handler(
    State(state): State<Arc<DaemonState>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if let Some(sid) = headers
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
    {
        touch_mcp_session(sid);
    }

    let (response_opt, new_session_id) = process_jsonrpc_payload(state, body).await;

    let Some(response_val) = response_opt else {
        let mut resp = StatusCode::ACCEPTED.into_response();
        attach_session_header(&mut resp, new_session_id.as_deref());
        return resp;
    };

    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let wants_sse_only = accept.contains("text/event-stream")
        && !accept.contains("application/json")
        && !accept.contains("*/*");

    let mut resp = if wants_sse_only {
        let json_text = serde_json::to_string(&response_val).unwrap_or_else(|_| "{}".to_string());
        let event = Event::default().event("message").data(json_text);
        Sse::new(stream::once(async move { Ok::<Event, Infallible>(event) })).into_response()
    } else {
        (StatusCode::OK, Json(response_val)).into_response()
    };

    attach_session_header(&mut resp, new_session_id.as_deref());
    resp
}

/// Streamable HTTP GET /mcp：保持 SSE 长连接通道（15s 心跳保活）
pub async fn mcp_sse_stream_handler(headers: HeaderMap) -> Response {
    if let Some(accept_raw) = headers.get(header::ACCEPT).and_then(|v| v.to_str().ok()) {
        let accept = accept_raw.trim().to_ascii_lowercase();
        if !accept.is_empty() && !accept.contains("text/event-stream") && !accept.contains("*/*") {
            return StatusCode::NOT_ACCEPTABLE.into_response();
        }
    }

    Sse::new(stream::pending::<Result<Event, Infallible>>())
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)).text("ping"))
        .into_response()
}

/// Streamable HTTP DELETE /mcp：显式关闭并清理会话
pub async fn mcp_delete_session_handler(headers: HeaderMap) -> StatusCode {
    if let Some(sid) = headers
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
    {
        if let Some(map) = MCP_SESSIONS.get() {
            if let Ok(mut guard) = map.lock() {
                guard.remove(sid);
            }
        }
    }
    StatusCode::NO_CONTENT
}

/// Legacy HTTP+SSE (2024-11-05) GET /mcp/sse：建立 SSE 流并推送 endpoint 事件
pub async fn mcp_legacy_sse_handler() -> impl IntoResponse {
    let session_id = uuid::Uuid::new_v4().to_string();
    let (tx, rx) = mpsc::unbounded_channel::<String>();

    let map = LEGACY_SSE_SESSIONS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut guard) = map.lock() {
        guard.insert(session_id.clone(), tx);
    }

    let guard = LegacySseSessionGuard { session_id };
    let sse_stream = stream::unfold((rx, guard, false), |(mut rx, guard, sent_endpoint)| async move {
        if !sent_endpoint {
            let endpoint = format!("/mcp/messages?sessionId={}", guard.session_id);
            let event = Event::default().event("endpoint").data(endpoint);
            return Some((Ok::<Event, Infallible>(event), (rx, guard, true)));
        }

        rx.recv().await.map(|msg| {
            let event = Event::default().event("message").data(msg);
            (Ok::<Event, Infallible>(event), (rx, guard, true))
        })
    });

    Sse::new(sse_stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)).text("ping"))
}

/// Legacy HTTP+SSE (2024-11-05) POST /mcp/messages?sessionId=...：接收 JSON-RPC 并通过 SSE 推送结果
pub async fn mcp_legacy_messages_handler(
    State(state): State<Arc<DaemonState>>,
    Query(params): Query<HashMap<String, String>>,
    Json(body): Json<Value>,
) -> StatusCode {
    let Some(session_id) = params.get("sessionId").or_else(|| params.get("session_id")) else {
        return StatusCode::BAD_REQUEST;
    };

    let tx = {
        let Some(map) = LEGACY_SSE_SESSIONS.get() else {
            return StatusCode::NOT_FOUND;
        };
        let Ok(guard) = map.lock() else {
            return StatusCode::INTERNAL_SERVER_ERROR;
        };
        guard.get(session_id).cloned()
    };

    let Some(tx) = tx else {
        return StatusCode::NOT_FOUND;
    };

    let (response_opt, _) = process_jsonrpc_payload(state, body).await;
    if let Some(response_val) = response_opt {
        if let Ok(payload) = serde_json::to_string(&response_val) {
            let _ = tx.send(payload);
        }
    }

    StatusCode::ACCEPTED
}

/// 声明全部 15 个 LanMesh 标准 MCP 工具的 JSON Schema
fn mcp_tool_definitions() -> Value {
    let mut tools = json!([
        {
            "name": "lanmesh_list_devices",
            "description": "列出本机及局域网中所有已发现的 LanMesh 设备（含设备 ID、名称、在线状态和共享目录概览）。",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "required": []
            }
        },
        {
            "name": "lanmesh_browse_dir",
            "description": "浏览指定设备已授权共享目录下的真实子目录与直属文件（受安全共享权限保护，默认只读）。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "device_id": { "type": "string", "description": "可选，目标设备 ID 或名称，省略表示本机" },
                    "path": { "type": "string", "description": "可选，共享目录路径；为空时返回该设备所有共享根目录" }
                },
                "required": []
            }
        },
        {
            "name": "lanmesh_get_manifest",
            "description": "批量获取指定目录下的文件轻量全景清单（最多 50 篇，含格式、大小与前 200 字预览），适用于批量价值初判与目录整理。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "device_id": { "type": "string", "description": "可选，目标设备 ID" },
                    "dir_path": { "type": "string", "description": "可选，按路径前缀筛选目录" },
                    "limit": { "type": "integer", "description": "返回数量上限，默认 30，最大 50" }
                },
                "required": []
            }
        },
        {
            "name": "lanmesh_search_kb",
            "description": "在 LanMesh 全屋知识库中执行毫秒级全文检索（SAG2 段落级证据 + 知识卡片 + 超边联想），同时覆盖文档、已整理图片与视频，默认自动聚合搜索本机及局域网所有在线设备。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "搜索关键词或完整自然语言问题（若已传 date_from/date_to/person/topic_id 或 burst_filter='burst_best_only'，可省略或传 '*'）" },
                    "device_id": { "type": "string", "description": "可选，默认 'all'（聚合搜索本机与局域网所有在线设备）；传 'local' 仅搜本机，或指定某台设备的 device_id" },
                    "media_type": { "type": "string", "enum": ["all", "doc", "image", "video"], "description": "可选，按媒体类型筛选，默认 'all'（文档+图片+视频一起搜）" },
                    "burst_filter": { "type": "string", "enum": ["curated", "burst_best_only", "all"], "description": "可选，连拍组过滤模式：'curated'（默认，返回连拍代表+独立单张，折叠备选）、'burst_best_only'（仅返回连拍组内唯一「精选」代表帧）、'all'（展开全部帧并附带组关系）" },
                    "collapse_bursts": { "type": "boolean", "description": "可选，是否将命中的连拍备选帧自动折叠归并到其代表卡（curated/burst_best_only 默认 true，all 默认 false）" },
                    "date_from": { "type": "string", "description": "可选，起始拍摄/修改日期（如 '2026-11-01' 或 Unix 秒/毫秒时间戳）" },
                    "date_to": { "type": "string", "description": "可选，截止拍摄/修改日期（含当天，如 '2026-11-30' 或 Unix 秒/毫秒时间戳）" },
                    "person": { "type": "string", "description": "可选，按人物姓名/标签精确过滤（如 '秦逍悦'、'陈媚'）" },
                    "topic_id": { "type": "string", "description": "可选，限定主题 ID 或主题名称关键词" },
                    "limit": { "type": "integer", "description": "最多返回条数，默认 15，最大 50" }
                },
                "required": []
            }
        },
        {
            "name": "lanmesh_inspect_doc",
            "description": "透视文档结构全景地图：返回标题、格式、总字数、层级大纲（含每节对应的 chunk_start..chunk_end 块号映射）、Excel Sheet 表头概览、是否需 OCR 及防爆阅读建议。阅读大文件前必须先调用此工具。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file_hash": { "type": "string", "description": "文档的 file_hash（来自 search_kb 或 get_manifest）" },
                    "device_id": { "type": "string", "description": "可选，目标设备 ID" },
                    "expand_section_id": { "type": "string", "description": "可选，当大纲过长被裁剪时，传入某章节 section_id 展开其子目录" }
                },
                "required": ["file_hash"]
            }
        },
        {
            "name": "lanmesh_search_in_doc",
            "description": "在单篇大文档内部执行精准关键词定位，直接返回命中的 chunk_index 块号、原始行号、标题面包屑与上下文预览，方便跳读大文件。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file_hash": { "type": "string", "description": "文档的 file_hash" },
                    "query": { "type": "string", "description": "要在该文档内定位的关键词" },
                    "device_id": { "type": "string", "description": "可选，目标设备 ID" },
                    "context_lines": { "type": "integer", "description": "上下文行数，默认 1，最大 4" },
                    "limit": { "type": "integer", "description": "最多命中条数，默认 10" }
                },
                "required": ["file_hash", "query"]
            }
        },
        {
            "name": "lanmesh_read_chunk",
            "description": "按自然章节/块号或行号区间精准读取文档正文切片。支持连读 1~3 个相邻块、日志 tail 倒序读取、Excel 自动续补表头，并强制实施上下文预算硬上限保护。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file_hash": { "type": "string", "description": "文档的 file_hash" },
                    "device_id": { "type": "string", "description": "可选，目标设备 ID" },
                    "chunk_start": { "type": "integer", "description": "起始块号（1-based），默认 1" },
                    "chunk_end": { "type": "integer", "description": "可选，结束块号（最多比 chunk_start 多 2 块）" },
                    "line_start": { "type": "integer", "description": "可选，按物理行号区间读取的起始行（适用于代码/日志大文件）" },
                    "line_end": { "type": "integer", "description": "可选，按物理行号区间读取的结束行" },
                    "tail_lines": { "type": "integer", "description": "可选，倒序读取文档末尾 N 行（适用于日志文件）" },
                    "max_chars": { "type": "integer", "description": "单次返回最大字符数预算，默认 4500，硬上限 6000" }
                },
                "required": ["file_hash"]
            }
        },
        {
            "name": "lanmesh_get_kb_card",
            "description": "查询指定文档是否已有沉淀过的权威知识卡片（总结、要点、实体标签）。长文档深读前建议先查此工具，命中可直接复用省 Token。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file_hash": { "type": "string", "description": "文档的 file_hash" },
                    "device_id": { "type": "string", "description": "可选，目标设备 ID" }
                },
                "required": ["file_hash"]
            }
        },
        {
            "name": "lanmesh_save_kb_card",
            "description": "知识回流：将 AI 深度阅读后提炼出的权威总结、核心要点与实体标签保存回 LanMesh 主库，供全屋设备和后续对话共享。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file_hash": { "type": "string", "description": "关联的文档 file_hash" },
                    "title": { "type": "string", "description": "文档标题" },
                    "summary": { "type": "string", "description": "融会贯通后的核心总结" },
                    "key_takeaways": { "type": "array", "items": { "type": "string" }, "description": "关键结论要点列表" },
                    "entities": { "type": "array", "items": { "type": "string" }, "description": "核心实体/标签列表" },
                    "triage_intent": { "type": "string", "description": "可选，文档意图分类" },
                    "model_used": { "type": "string", "description": "可选，生成该卡片的模型或宿主标识（如 workbuddy）" },
                    "device_id": { "type": "string", "description": "可选，目标设备 ID" }
                },
                "required": ["file_hash", "summary"]
            }
        },
        {
            "name": "lanmesh_transfer_file",
            "description": "触发局域网高速 P2P 文件传输，将本机授权共享目录下的文件发送到局域网另一台在线设备的收件箱。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file_path": { "type": "string", "description": "本机已授权共享目录内的源文件路径" },
                    "target_device_id": { "type": "string", "description": "目标接收设备的 device_id 或名称" }
                },
                "required": ["file_path", "target_device_id"]
            }
        },
        {
            "name": "lanmesh_ocr_image",
            "description": "对指定设备授权共享目录内的图片执行本地确定性 OCR 文字识别（纯本地离线，不发送云端）。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file_path": { "type": "string", "description": "图片文件路径（须在共享目录内）" },
                    "device_id": { "type": "string", "description": "可选，目标设备 ID" }
                },
                "required": ["file_path"]
            }
        },
        {
            "name": "lanmesh_list_ollama_endpoints",
            "description": "发现本机及局域网内所有已开启的 Ollama 本地模型服务端点与已安装模型清单，供 WorkBuddy 插件在隐私或离线场景下自主调用。",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "required": []
            }
        }
    ]).as_array().cloned().unwrap_or_default();
    tools.extend([
        json!({
            "name": "lanmesh_next_organize_batch",
            "description": "服务端发工单：精准返回下一批尚未整理（无知识卡片）的文档/图片/视频清单、整体整理进度以及现有主题列表，自动过滤系统噪音与小图标，天然支持去重与断点续传。图片工单按真实拍摄时间排序，并将同目录相近时间的疑似连拍预先聚为 candidate_groups 且整组不拆包派发，方便 AI 组内择优。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "device_id": { "type": "string", "description": "可选，目标设备 ID，省略表示本机" },
                    "mount_id": { "type": "string", "description": "可选，指定远程挂载 ID（WebDAV / 百度网盘 / 阿里云盘）领取该挂载点的未整理图片或视频" },
                    "media_type": { "type": "string", "enum": ["doc", "image", "video", "media", "all"], "description": "可选，领取哪类待整理工单：'doc'（默认，仅文档）、'image'（仅图片）、'video'（仅视频）、'media'（图片+视频）、'all'（文档+图片+视频全媒体）" },
                    "batch_size": { "type": "integer", "description": "本批领取的数量，默认 15（图片/视频建议 5~10），范围 1~30" },
                    "dir_path": { "type": "string", "description": "可选，仅整理指定完整路径前缀下的资产" },
                    "path_filter": { "type": "string", "description": "可选，按目录名或路径关键词模糊筛选待整理资产（不区分大小写与斜杠方向，例如 '2025印'、'年会照片'、'合同'）" }
                },
                "required": []
            }
        }),
        json!({
            "name": "lanmesh_prepare_media_visual",
            "description": "为指定图片或视频按需准备 AI 可直接读取的标准 .jpg/.png 轻量视觉文件（图片复用缓存或缩放至 1024px，视频按 5 档时长自适应抽帧拼成 1x1/2x3/3x3/4x3/4x4 故事板）。支持传 file_hashes 数组（2~9 张）一次拼成带 01..0N 角标的对比图（Contact Sheet）供同屏连拍择优；也支持传单个 file_hash，或 session_id / plugin_id 读取当前已打开的插件窗口图片。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file_hash": { "type": "string", "description": "可选：单张图片或视频的 file_hash（来自 lanmesh_next_organize_batch 或 lanmesh_search_kb）" },
                    "file_hashes": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "可选：传入 2~9 张图片的 file_hash，服务端自动拼成一张带 01..0N 左上角标号的 2x2/2x3/3x3 对比图（Contact Sheet），供同屏连拍择优或相似图核验"
                    },
                    "session_id": { "type": "string", "description": "可选：已打开的插件窗口会话 ID（来自 lanmesh_list_plugins 的 active_sessions），可直接读取当前编辑窗图片" },
                    "plugin_id": { "type": "string", "description": "可选：插件 ID（如 'com.lanmesh.image-editor'），自动读取该插件最新打开窗口的当前图片" },
                    "with_grid": { "type": "boolean", "description": "可选：是否在临时预览图上叠加 10%~90% 构图刻度线与数字标尺（仅对单张图片生效，裁剪构图时建议设为 true）" },
                    "device_id": { "type": "string", "description": "可选，目标设备 ID；远端设备会在对端本地抽帧并仅回传轻量图" }
                },
                "required": []
            }
        }),
        json!({
            "name": "lanmesh_submit_organize_result",
            "description": "强 Schema 收作业：批量提交 AI 整理结果（支持文档、图片、视频：跳过噪音或提交精读卡片、主题归属、实体标签与连拍择优组）。对于同机位/同姿势连拍组，AI 只需对唯一最佳代表帧填写完整 title/summary/key_takeaways/entities 并附带 burst_alternates（或在备选帧填 burst_primary_hash），服务端将在单一原子事务内自动复用文案、生成「（备选N）」标题、派生「精选/连拍代表/连拍备选/连拍」标签并保证单张照片绝不误标「精选」。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "device_id": { "type": "string", "description": "可选，目标设备 ID，省略表示本机" },
                    "model_used": { "type": "string", "description": "可选，执行整理的宿主/模型标识，默认 'workbuddy'" },
                    "digest_summary": { "type": "string", "description": "可选，更新全局知识库宏观简报摘要" },
                    "items": {
                        "type": "array",
                        "description": "本批处理结果列表",
                        "items": {
                            "type": "object",
                            "properties": {
                                "file_hash": { "type": "string", "description": "资产唯一标识" },
                                "action": { "type": "string", "enum": ["card", "skip"], "description": "'card' 表示写入知识卡片，'skip' 表示标记为非核心噪音跳过" },
                                "media_type": { "type": "string", "enum": ["doc", "image", "video"], "description": "可选，资产类型（图片填 'image'，视频填 'video'，文档省略或填 'doc'）" },
                                "taken_at_display": { "type": "string", "description": "可选，图片/视频的真实拍摄时间（来自 lanmesh_prepare_media_visual）" },
                                "title": { "type": "string", "description": "资产标题（代表卡或独立卡片推荐填写；连拍备选帧可省略由服务端自动拼接「（备选N）」）" },
                                "summary": { "type": "string", "description": "融会贯通后的核心总结或画面/视频纪实描述（代表卡或独立卡片必填；连拍备选帧可省略由服务端自动复用）" },
                                "key_takeaways": { "type": "array", "items": { "type": "string" }, "description": "关键结论要点或画面细节列表" },
                                "entities": { "type": "array", "items": { "type": "string" }, "description": "核心实体/场景/人物标签列表（无需手填 精选/连拍代表/连拍备选，服务端按组角色自动派生）" },
                                "triage_intent": { "type": "string", "description": "可选，资产意图/类型（如 方案设计、现场照片、产品演示视频）" },
                                "topic_id": { "type": "string", "description": "可选，复用现有主题 ID" },
                                "topic_name": { "type": "string", "description": "可选，归属主题名称（如不存在将自动创建）" },
                                "topic_category": { "type": "string", "description": "可选，主题分类（如 业务方案、研发技术、活动素材、日常资料）" },
                                "topic_summary": { "type": "string", "description": "可选，主题一句话简介" },
                                "related_hashes": { "type": "array", "items": { "type": "string" }, "description": "可选，与本篇强关联的其他资产 file_hash 列表" },
                                "burst_alternates": {
                                    "type": "array",
                                    "description": "可选，仅用于连拍组唯一最佳代表帧（精选）：列出同组其余备选帧，服务端将自动复用代表卡描述并编号「（备选N）」",
                                    "items": {
                                        "type": "object",
                                        "properties": {
                                            "file_hash": { "type": "string", "description": "备选帧 file_hash" },
                                            "diff_note": { "type": "string", "description": "可选，备选帧简短差异备注（如 轻微闭眼、边缘略糊）" }
                                        },
                                        "required": ["file_hash"]
                                    }
                                },
                                "burst_primary_hash": { "type": "string", "description": "可选，若按平铺条提交备选帧，填写所属代表卡的 file_hash，服务端将自动归组并复用代表卡描述" },
                                "diff_note": { "type": "string", "description": "可选，配合 burst_primary_hash 使用的备选帧差异备注" },
                                "skip_reason": { "type": "string", "description": "action='skip' 时的跳过原因（如 临时日志、软件小图标）" }
                            },
                            "required": ["file_hash", "action"]
                        }
                    }
                },
                "required": ["items"]
            }
        }),
        json!({
            "name": "lanmesh_set_burst_primary",
            "description": "切换指定连拍内容组的唯一最佳代表帧（「精选」/「连拍代表」），服务端原子互换角色、重排其余帧的「（备选N）」标题并同步知识卡片与检索索引。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "new_primary_hash": { "type": "string", "description": "要设为组内唯一最佳代表帧的 file_hash" },
                    "group_id": { "type": "string", "description": "可选，连拍组 group_id；省略时自动根据 new_primary_hash 反查所属组" },
                    "device_id": { "type": "string", "description": "可选，目标设备 ID" }
                },
                "required": ["new_primary_hash"]
            }
        }),
        json!({
            "name": "lanmesh_register_person",
            "description": "注册重点人物/领导人脸特征：传入一张清晰的正面人像照片路径与姓名/职务，离线提取 512 维 ArcFace 特征入库；后续整理照片和视频时会自动识别该人物并打上姓名标签。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "人物真实姓名（如 张总、欧健）" },
                    "role": { "type": "string", "description": "可选，职务或备注（如 总经理、党委书记）" },
                    "image_path": { "type": "string", "description": "包含该人物清晰正脸的共享目录图片绝对路径" }
                },
                "required": ["name", "image_path"]
            }
        }),
        json!({
            "name": "lanmesh_list_persons",
            "description": "列出所有已注册的重点人物/领导清单，并检查本地人脸识别模型是否就绪。",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "required": []
            }
        }),
        json!({
            "name": "lanmesh_open_in_app",
            "description": "唤起本机 LanMesh 桌面端窗口置顶并直接跳转到指定文档/照片/视频的详情预览，或在系统文件夹中定位原文件。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "file_hash": { "type": "string", "description": "要打开的资产 file_hash" },
                    "mode": { "type": "string", "enum": ["preview", "reveal"], "description": "'preview'（默认，唤起 LanMesh 窗口并打开预览）或 'reveal'（在系统文件夹中高亮定位原文件）" }
                },
                "required": ["file_hash"]
            }
        }),
        json!({
            "name": "lanmesh_reorganize_topics",
            "description": "全局目录树归并整理与资产分流工具：action='inspect' 返回所有主题与层级；action='inspect_topic' 轻量返回某大主题下所有资产的极简清单(file_hash/title/intent/tags)；action='apply' 原子执行碎片合并(merges)、新建/调整 ≤3 级树节点(tree) 以及批量迁移资产归属(reassigns，不改动原卡片摘要与标签)。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["inspect", "inspect_topic", "apply"], "description": "'inspect' 查看全部主题；'inspect_topic' 列出指定 topic_id 下的资产极简清单用于拆分分流；'apply' 提交合并、树结构与资产分流" },
                    "topic_id": { "type": "string", "description": "仅 action='inspect_topic' 时必填：要拆分的主题 ID" },
                    "offset": { "type": "integer", "description": "仅 action='inspect_topic' 时可选：分页偏移量（默认 0）" },
                    "limit": { "type": "integer", "description": "仅 action='inspect_topic' 时可选：每页条数（默认 300，最大 600）" },
                    "merges": {
                        "type": "array",
                        "description": "仅 action='apply' 时使用：将同义碎片主题合并到目标主题",
                        "items": {
                            "type": "object",
                            "properties": {
                                "from_topic_id": { "type": "string" },
                                "to_topic_id": { "type": "string" }
                            },
                            "required": ["from_topic_id", "to_topic_id"]
                        }
                    },
                    "tree": {
                        "type": "array",
                        "description": "仅 action='apply' 时使用：新建或更新任意 1~3 级主题节点的父子层级与排序（最大深度严格 ≤3 级）",
                        "items": {
                            "type": "object",
                            "properties": {
                                "topic_id": { "type": "string", "description": "已有 topic_id 或任意新主题 ID（支持直接新建 1~3 级节点）" },
                                "name": { "type": "string", "description": "显示名称" },
                                "category": { "type": "string", "description": "所属领域大类名称（可选）" },
                                "summary": { "type": "string", "description": "一句话简介（可选）" },
                                "parent_topic_id": { "type": ["string", "null"], "description": "父节点 topic_id，null 或省略表示 1 级根节点" },
                                "sort_order": { "type": "integer", "description": "同级排序权重，越小越靠前" }
                            },
                            "required": ["topic_id", "name"]
                        }
                    },
                    "reassigns": {
                        "type": "array",
                        "description": "仅 action='apply' 时使用：批量将指定 file_hash 迁移到目标子主题（仅调整归属关系与计数，绝不改动原卡片摘要与标签）",
                        "items": {
                            "type": "object",
                            "properties": {
                                "from_topic_id": { "type": "string", "description": "可选：原主题 ID（填了则只从该主题移出；省略则将该资产的所有旧主题替换为 to_topic_id）" },
                                "to_topic_id": { "type": "string", "description": "目标主题 ID（可以是本次 tree 中刚新建的子主题）" },
                                "file_hashes": {
                                    "type": "array",
                                    "items": { "type": "string" },
                                    "description": "要迁移到该目标主题的 file_hash 列表"
                                }
                            },
                            "required": ["to_topic_id", "file_hashes"]
                        }
                    }
                },
                "required": ["action"]
            }
        }),
        json!({
            "name": "lanmesh_list_plugins",
            "description": "列出本机已安装且支持 AI 自动化调度的 LanMesh 原生插件清单（如蓝脉·图片编辑），返回插件 ID、中文名称、简介、可用动作列表、玩法说明、快捷键以及当前已打开窗口正在处理的图片会话（active_sessions）。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "category": { "type": "string", "description": "可选：按分类关键词筛选" }
                },
                "required": []
            }
        }),
        json!({
            "name": "lanmesh_get_plugin_manual",
            "description": "读取指定已安装 LanMesh 插件的完整能力说明与参数规范手册 (AGENT_MANUAL.md)。调用 lanmesh_invoke_plugin 前请先读一次该手册以确保参数精准。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "plugin_id": { "type": "string", "description": "插件唯一 ID，例如 'com.lanmesh.image-editor'" }
                },
                "required": ["plugin_id"]
            }
        }),
        json!({
            "name": "lanmesh_invoke_plugin",
            "description": "通过 LanMesh 内部安全护栏调度已安装的原生插件执行动作（具体动作 ID 与参数以 lanmesh_get_plugin_manual 返回的手册为准）。当目标插件已有打开窗口时，可省略 file_path 与 file_hash 自动作用于当前活跃窗口。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "plugin_id": { "type": "string", "description": "目标插件 ID（来自 lanmesh_list_plugins）" },
                    "action": { "type": "string", "description": "要执行的插件动作 ID（以该插件 AGENT_MANUAL.md 声明为准）" },
                    "file_path": { "type": "string", "description": "可选：本机共享文件绝对路径；若作用于当前已打开插件窗口可省略" },
                    "file_hash": { "type": "string", "description": "可选：文件 file_hash（与 file_path 二选一）；若作用于当前已打开插件窗口可省略" },
                    "session_id": { "type": "string", "description": "可选：指定已打开的插件窗口会话 ID（来自 lanmesh_list_plugins 的 active_sessions），多窗口时用于精准定位" },
                    "output_suffix": { "type": "string", "description": "可选：副本文件名后缀标签，仅 create_copy 安全级别动作生效" },
                    "params": { "type": "object", "description": "传给插件动作的业务参数 JSON（须符合该插件 AGENT_MANUAL.md 中的字段规范）" }
                },
                "required": ["plugin_id", "action"]
            }
        }),
        json!({
            "name": "lanmesh_update_plugin_hotkey",
            "description": "启用、禁用或修改指定已安装 LanMesh 插件的快捷键配置，并自动持久化保存（修改前建议先通过 lanmesh_list_plugins 确认 plugin_id 与 hotkey_id 并征得用户同意）。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "plugin_id": { "type": "string", "description": "目标插件唯一 ID，例如 'com.lanmesh.screenshot'" },
                    "hotkey_id": { "type": "string", "description": "快捷键条目 ID（来自 lanmesh_list_plugins 的 hotkeys[].id）" },
                    "enabled": { "type": "boolean", "description": "是否启用该快捷键；传 false 将禁用" },
                    "key": { "type": "string", "description": "可选：新的快捷键组合，例如 'Ctrl+Shift+A'；enabled 为 true 时建议传入" }
                },
                "required": ["plugin_id", "hotkey_id", "enabled"]
            }
        }),
    ]);
    Value::Array(tools)
}

/// 统一分发执行 23 个 MCP 工具
async fn dispatch_mcp_tool(
    state: Arc<DaemonState>,
    tool_name: &str,
    args: Value,
) -> Result<Value, String> {
    // 1. 若指定了远端单台设备，透明代理转发
    if tool_name != "lanmesh_list_devices"
        && tool_name != "lanmesh_list_ollama_endpoints"
        && tool_name != "lanmesh_transfer_file"
    {
        if let Some(proxied) = maybe_proxy_to_peer(&state, tool_name, &args).await {
            return proxied;
        }
    }

    match tool_name {
        "lanmesh_list_devices" => tool_list_devices(&state),
        "lanmesh_browse_dir" => tool_browse_dir(&state, &args),
        "lanmesh_get_manifest" => tool_get_manifest(&state, &args),
        "lanmesh_search_kb" => tool_search_kb(&state, &args).await,
        "lanmesh_inspect_doc" => tool_inspect_doc(&state, &args),
        "lanmesh_search_in_doc" => tool_search_in_doc(&state, &args),
        "lanmesh_read_chunk" => tool_read_chunk(&state, &args),
        "lanmesh_get_kb_card" => tool_get_kb_card(&state, &args),
        "lanmesh_save_kb_card" => tool_save_kb_card(state, &args),
        "lanmesh_transfer_file" => tool_transfer_file(&state, &args).await,
        "lanmesh_ocr_image" => tool_ocr_image(&state, &args).await,
        "lanmesh_list_ollama_endpoints" => tool_list_ollama_endpoints(&state).await,
        "lanmesh_next_organize_batch" => tool_next_organize_batch(&state, &args),
        "lanmesh_prepare_media_visual" => tool_prepare_media_visual(state, &args).await,
        "lanmesh_submit_organize_result" => tool_submit_organize_result(state, &args),
        "lanmesh_set_burst_primary" => tool_set_burst_primary(state, &args),
        "lanmesh_register_person" => tool_register_person(state, &args).await,
        "lanmesh_list_persons" => tool_list_persons(&state),
        "lanmesh_open_in_app" => tool_open_in_app(&state, &args),
        "lanmesh_reorganize_topics" => tool_reorganize_topics(state, &args),
        "lanmesh_list_plugins" => tool_list_plugins(&state, &args).await,
        "lanmesh_get_plugin_manual" => tool_get_plugin_manual(&state, &args),
        "lanmesh_invoke_plugin" => tool_invoke_plugin(&state, &args).await,
        "lanmesh_update_plugin_hotkey" => tool_update_plugin_hotkey(&state, &args),
        other => Err(format!("未知工具: {}", other)),
    }
}

fn tool_list_devices(state: &DaemonState) -> Result<Value, String> {
    let local_node = {
        let cfg = state.config.lock().unwrap();
        cfg.to_node_info()
    };
    let (local_shares, mcp_mounts) = {
        let conn = state.core_read_conn.lock().unwrap();
        let shares = MeshDatabase::get_shared_directories(&conn).unwrap_or_default();
        let mounts: Vec<Value> = MeshDatabase::list_storage_mounts(&conn)
            .unwrap_or_default()
            .into_iter()
            .filter(|m| m.is_enabled && m.allow_mcp_read)
            .map(|m| {
                json!({
                    "mount_id": m.mount_id,
                    "name": m.name,
                    "protocol": m.protocol,
                    "root_path": m.root_path,
                    "status": m.status,
                    "allow_index_search": m.allow_index_search,
                    "allow_mcp_read": m.allow_mcp_read,
                })
            })
            .collect();
        (shares, mounts)
    };
    let peers = state.peers.get_peers();
    let now_ms = chrono::Utc::now().timestamp_millis();

    let mut devices = vec![json!({
        "device_id": local_node.node_id,
        "name": local_node.name,
        "is_local": true,
        "online": true,
        "ip": "127.0.0.1",
        "port": local_node.port,
        "shared_dirs_count": local_shares.len(),
        "shared_dirs": local_shares.iter().map(|s| {
            let name = std::path::Path::new(s)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| s.clone());
            json!({ "name": name, "path": s })
        }).collect::<Vec<_>>(),
        "storage_mounts": mcp_mounts,
    })];

    for p in peers {
        if p.node_id == local_node.node_id {
            continue;
        }
        let online = (now_ms - p.last_seen_unix_ms).abs() < 120_000;
        devices.push(json!({
            "device_id": p.node_id,
            "name": p.name,
            "is_local": false,
            "online": online,
            "ip": p.ip,
            "port": p.port,
            "os": p.os,
        }));
    }

    Ok(json!({
        "total": devices.len(),
        "devices": devices
    }))
}

fn tool_browse_dir(state: &DaemonState, args: &Value) -> Result<Value, String> {
    let path_opt = args.get("path").and_then(|v| v.as_str()).map(|s| s.trim()).filter(|s| !s.is_empty());

    if path_opt.is_none() {
        let (shares, mcp_mounts) = {
            let conn = state.core_read_conn.lock().unwrap();
            let shares = MeshDatabase::get_shared_directories(&conn).unwrap_or_default();
            let mounts: Vec<Value> = MeshDatabase::list_storage_mounts(&conn)
                .unwrap_or_default()
                .into_iter()
                .filter(|m| m.is_enabled && m.allow_mcp_read)
                .map(|m| {
                    json!({
                        "mount_id": m.mount_id,
                        "name": m.name,
                        "protocol": m.protocol,
                        "root_path": m.root_path,
                        "status": m.status,
                    })
                })
                .collect();
            (shares, mounts)
        };
        return Ok(json!({
            "level": "roots",
            "shared_directories": shares.iter().map(|s| {
                let name = std::path::Path::new(s)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| s.clone());
                json!({
                    "name": name,
                    "path": s,
                    "is_writable": false
                })
            }).collect::<Vec<_>>(),
            "storage_mounts": mcp_mounts
        }));
    }

    let valid_path = validate_shared_path(state, path_opt.unwrap())?;
    let mut subdirs = Vec::new();
    let mut files = Vec::new();

    let entries = std::fs::read_dir(&valid_path)
        .map_err(|e| format!("读取目录失败: {}", e))?;

    for entry in entries.flatten() {
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if meta.is_dir() {
                subdirs.push(json!({
                    "name": name,
                    "path": p.to_string_lossy().to_string()
                }));
            } else if meta.is_file() {
                files.push(json!({
                    "name": name,
                    "path": p.to_string_lossy().to_string(),
                    "size_bytes": meta.len()
                }));
            }
        }
        if subdirs.len() + files.len() >= 200 {
            break;
        }
    }

    Ok(json!({
        "current_path": valid_path.to_string_lossy().to_string(),
        "subdirectories": subdirs,
        "files": files
    }))
}

/// 将秒级或毫秒级 Unix 时间戳格式化为可读本地时间字符串
fn format_timestamp_iso(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    let dt = if ts > 1_000_000_000_000 {
        chrono::DateTime::from_timestamp_millis(ts)
    } else {
        chrono::DateTime::from_timestamp(ts, 0)
    };
    dt.map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}

/// 批量从内容库 (lanmesh_content.db) 的 files 表补齐路径、大小与修改时间
fn lookup_file_meta_map(
    state: &DaemonState,
    hashes: &[String],
) -> HashMap<String, (String, i64, i64)> {
    let mut map = HashMap::new();
    if hashes.is_empty() {
        return map;
    }
    let conn = state.content_read_conn.lock().unwrap();
    let mut stmt = match conn.prepare(
        "SELECT file_path, file_size, modified_at FROM files WHERE file_hash = ?1 ORDER BY modified_at DESC LIMIT 1",
    ) {
        Ok(s) => s,
        Err(_) => return map,
    };
    for h in hashes {
        if map.contains_key(h) {
            continue;
        }
        if let Ok((path, size, mtime)) = stmt.query_row(rusqlite::params![h], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        }) {
            map.insert(h.clone(), (path, size, mtime));
        }
    }
    map
}

fn path_matches_prefix(path: &str, prefix: &str) -> bool {
    let p_norm = path.replace('/', "\\").to_lowercase();
    let pre_norm = prefix.replace('/', "\\").to_lowercase();
    p_norm.starts_with(&pre_norm)
}

fn tool_get_manifest(state: &DaemonState, args: &Value) -> Result<Value, String> {
    let dir_prefix = args
        .get("dir_path")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let path_filter = args
        .get("path_filter")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().replace('\\', "/").to_lowercase())
        .filter(|s| !s.is_empty());
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(30)
        .clamp(1, 50) as usize;

    // 当按目录筛选时多取一批候选再过滤，确保不漏项
    let fetch_limit = if dir_prefix.is_some() || path_filter.is_some() {
        500i64
    } else {
        limit as i64
    };
    let raw_rows: Vec<(String, String, String, String, i64, i64, bool)> = {
        let conn = state.content_read_conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                r#"
                SELECT c.file_hash, c.title, c.format, c.preview, c.char_count, c.extracted_at,
                       CASE WHEN k.file_hash IS NOT NULL THEN 1 ELSE 0 END AS has_card
                FROM kb_document_contents c
                LEFT JOIN kb_document_cards k ON c.file_hash = k.file_hash
                ORDER BY c.extracted_at DESC
                LIMIT ?1
                "#,
            )
            .map_err(|e| format!("查询清单失败: {}", e))?;

        let rows = stmt
            .query_map(rusqlite::params![fetch_limit], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?.chars().take(200).collect::<String>(),
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)? != 0,
                ))
            })
            .map_err(|e| e.to_string())?;
        rows.flatten().collect()
    };

    let hashes: Vec<String> = raw_rows.iter().map(|r| r.0.clone()).collect();
    let meta_map = lookup_file_meta_map(state, &hashes);

    let mut enriched: Vec<(i64, Value)> = Vec::new();
    for (file_hash, title, format, preview, char_count, extracted_at, has_card) in raw_rows {
        let (path, size_bytes, modified_at) = meta_map
            .get(&file_hash)
            .cloned()
            .unwrap_or_else(|| (String::new(), 0, 0));

        if let Some(ref prefix) = dir_prefix {
            if path.is_empty() || !path_matches_prefix(&path, prefix) {
                continue;
            }
        }
        if let Some(ref kw) = path_filter {
            let norm = path.replace('\\', "/").to_lowercase();
            if path.is_empty() || !norm.contains(kw) {
                continue;
            }
        }

        let sort_ts = if modified_at > 0 { modified_at } else { extracted_at };
        enriched.push((
            sort_ts,
            json!({
                "file_hash": file_hash,
                "title": title,
                "format": format,
                "preview": preview,
                "char_count": char_count,
                "path": path,
                "size_bytes": size_bytes,
                "modified_at": modified_at,
                "modified_at_iso": format_timestamp_iso(modified_at),
                "has_card": has_card,
            }),
        ));
    }

    enriched.sort_by(|a, b| b.0.cmp(&a.0));
    let items: Vec<Value> = enriched.into_iter().take(limit).map(|(_, v)| v).collect();

    Ok(json!({
        "total": items.len(),
        "items": items
    }))
}

fn parse_date_bound(raw: &str, is_end: bool) -> Option<i64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(num) = s.parse::<i64>() {
        return Some(if num > 1_000_000_000_000 { num / 1000 } else { num });
    }
    let date_part = s.get(..10).unwrap_or(s);
    if let Ok(d) = chrono::NaiveDate::parse_from_str(date_part, "%Y-%m-%d") {
        let naive = if is_end {
            d.and_hms_opt(23, 59, 59)?
        } else {
            d.and_hms_opt(0, 0, 0)?
        };
        use chrono::TimeZone;
        return chrono::Local
            .from_local_datetime(&naive)
            .single()
            .or_else(|| chrono::Local.from_local_datetime(&naive).earliest())
            .map(|dt| dt.timestamp());
    }
    None
}

fn is_raw_photo_ext(ext: &str) -> bool {
    matches!(
        ext,
        "dng" | "cr2" | "cr3" | "nef" | "arw" | "raf" | "orf" | "rw2" | "pef" | "srw"
    )
}

fn is_standard_photo_ext(ext: &str) -> bool {
    matches!(ext, "jpg" | "jpeg" | "heic" | "heif" | "png" | "webp")
}

fn extract_dir_and_stem(path: &str) -> (String, String, String) {
    let p = std::path::Path::new(path);
    let dir = p
        .parent()
        .map(|d| d.to_string_lossy().replace('\\', "/").to_lowercase())
        .unwrap_or_default();
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    (dir, stem, ext)
}

async fn tool_search_kb(state: &DaemonState, args: &Value) -> Result<Value, String> {
    let raw_query = args
        .get("query")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .unwrap_or("");
    let date_from_raw = args.get("date_from").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let date_to_raw = args.get("date_to").and_then(|v| v.as_str()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let date_from_ts = date_from_raw.as_deref().and_then(|s| parse_date_bound(s, false));
    let date_to_ts = date_to_raw.as_deref().and_then(|s| parse_date_bound(s, true));
    let person_filter = args
        .get("person")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());
    let topic_filter = args
        .get("topic_id")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(10)
        .clamp(1, 30) as usize;
    let media_type_filter = args
        .get("media_type")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "all".to_string());
    let burst_filter = args
        .get("burst_filter")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_lowercase())
        .filter(|s| matches!(s.as_str(), "curated" | "burst_best_only" | "all"))
        .unwrap_or_else(|| "curated".to_string());
    let collapse_bursts = args
        .get("collapse_bursts")
        .and_then(|v| v.as_bool())
        .unwrap_or_else(|| burst_filter != "all");
    let has_structured_filter = date_from_ts.is_some()
        || date_to_ts.is_some()
        || person_filter.is_some()
        || topic_filter.is_some()
        || burst_filter == "burst_best_only";
    if (raw_query.is_empty() || raw_query == "*") && !has_structured_filter {
        return Err("query 不能为空（或至少提供一个 date_from/date_to/person/topic_id/burst_filter 结构化筛选条件）".to_string());
    }
    let query = if raw_query.is_empty() { "*".to_string() } else { raw_query.to_string() };
    let is_wildcard_query = raw_query.is_empty() || raw_query == "*";
    let fetch_limit = if has_structured_filter {
        (limit * 4).clamp(40, 120)
    } else if collapse_bursts || burst_filter != "all" {
        (limit * 3).clamp(30, 90)
    } else {
        limit
    };
    // 默认搜全屋（本机 + 局域网所有在线设备）；仅当显式传 "local" 时才只搜本机
    let search_all = !is_wildcard_query
        && args
            .get("device_id")
            .and_then(|v| v.as_str())
            .map(|s| {
                let t = s.trim();
                t.is_empty() || t.eq_ignore_ascii_case("all")
            })
            .unwrap_or(true);

    let (local_id, local_name) = {
        let cfg = state.config.lock().unwrap();
        (cfg.node_id.clone(), cfg.node_name.clone())
    };

    let conn_ref = state.content_read_conn.clone();
    let q_clone = query.clone();
    // 优先走 SAG2 段落级 FTS5 检索（覆盖全篇大文档、无长度稀释、直接返回精确段落与行号）；纯结构化筛选（query 为空或 '*'）直接按拍摄/修改时间倒序取候选
    let (raw_local_hits, mut chunk_evidence_map): (Vec<mesh_core::KbSearchResult>, HashMap<String, Vec<Value>>) =
        tokio::task::spawn_blocking(move || -> Result<_, String> {
            let conn = conn_ref.lock().unwrap();
            if is_wildcard_query {
                let mut stmt = conn
                    .prepare(
                        r#"
                        SELECT c.file_hash, c.title, c.format, c.preview
                        FROM kb_document_contents c
                        LEFT JOIN photo_metadata pm ON pm.file_hash = c.file_hash
                        LEFT JOIN files f ON f.file_hash = c.file_hash
                        GROUP BY c.file_hash
                        ORDER BY COALESCE(pm.taken_at, f.modified_at, c.extracted_at) DESC
                        LIMIT 150
                        "#,
                    )
                    .map_err(|e| format!("结构化查询失败: {}", e))?;
                let docs = stmt
                    .query_map([], |r| {
                        Ok(mesh_core::KbSearchResult {
                            file_hash: r.get(0)?,
                            title: r.get(1)?,
                            format: r.get(2)?,
                            preview: r.get(3)?,
                            snippet: String::new(),
                            score: 1.0,
                            matched_hyperedges: Vec::new(),
                        })
                    })
                    .map_err(|e| format!("结构化查询迭代失败: {}", e))?
                    .flatten()
                    .collect();
                return Ok((docs, HashMap::new()));
            }
            let chunk_hits = MeshDatabase::search_kb_chunks(&conn, &q_clone, fetch_limit)
                .map_err(|e| format!("段落检索失败: {}", e))?;
            if !chunk_hits.is_empty() {
                let mut ev_map = HashMap::new();
                let mut docs = Vec::with_capacity(chunk_hits.len());
                for ch in chunk_hits {
                    let evs: Vec<Value> = ch
                        .evidence_passages
                        .into_iter()
                        .map(|p| {
                            json!({
                                "chunk_index": p.chunk_index,
                                "line_start": p.line_start,
                                "line_end": p.line_end,
                                "heading_path": p.heading_path,
                                "excerpt": p.excerpt.chars().take(240).collect::<String>(),
                                "score": p.score,
                            })
                        })
                        .collect();
                    ev_map.insert(ch.file_hash.clone(), evs);
                    docs.push(mesh_core::KbSearchResult {
                        file_hash: ch.file_hash,
                        title: ch.title,
                        format: ch.format,
                        preview: ch.preview,
                        snippet: ch.snippet,
                        score: ch.score,
                        matched_hyperedges: Vec::new(),
                    });
                }
                return Ok((docs, ev_map));
            }
            let fallback = MeshDatabase::search_kb_documents(&conn, &q_clone, fetch_limit)
                .map_err(|e| format!("数据库检索失败: {}", e))?;
            Ok((fallback, HashMap::new()))
        })
        .await
        .map_err(|e| format!("检索任务失败: {}", e))??;

    // 连拍组结构化折叠 + 多维结构化过滤（时间段/人物/主题/media_type）
    let (local_hits, burst_groups_map) = {
        let conn = state.content_read_conn.lock().unwrap();
        let raw_hashes: Vec<String> = raw_local_hits.iter().map(|h| h.file_hash.clone()).collect();
        let mut gmap = MeshDatabase::get_media_groups_map_for_hashes(&conn, &raw_hashes)
            .unwrap_or_default();
        let mut seen_hashes: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut collapsed: Vec<mesh_core::KbSearchResult> = Vec::with_capacity(raw_local_hits.len());

        for h in raw_local_hits {
            if let Some((grp, member)) = gmap.get(&h.file_hash).cloned() {
                if member.role == "alternate" && (collapse_bursts || burst_filter != "all") {
                    let ph = grp.primary_hash.clone();
                    if seen_hashes.insert(ph.clone()) {
                        if let Ok(Some(pdoc)) = MeshDatabase::get_kb_document(&conn, &ph) {
                            collapsed.push(mesh_core::KbSearchResult {
                                file_hash: ph,
                                title: pdoc.title,
                                format: pdoc.format,
                                preview: pdoc.preview,
                                snippet: h.snippet,
                                score: h.score,
                                matched_hyperedges: Vec::new(),
                            });
                        }
                    }
                } else if seen_hashes.insert(h.file_hash.clone()) {
                    collapsed.push(h);
                }
            } else {
                if burst_filter == "burst_best_only" {
                    continue;
                }
                if seen_hashes.insert(h.file_hash.clone()) {
                    collapsed.push(h);
                }
            }
        }

        let topic_like = topic_filter.as_ref().map(|t| format!("%{}%", t.to_lowercase()));
        let mut filtered: Vec<mesh_core::KbSearchResult> = Vec::with_capacity(collapsed.len());
        for h in collapsed {
            if media_type_filter != "all" {
                let fmt = h.format.to_lowercase();
                let ok_mt = match media_type_filter.as_str() {
                    "image" => fmt == "image",
                    "video" => fmt == "video",
                    "doc" => fmt != "image" && fmt != "video",
                    _ => true,
                };
                if !ok_mt {
                    continue;
                }
            }

            if date_from_ts.is_some() || date_to_ts.is_some() {
                let ts_opt: Option<i64> = conn
                    .query_row(
                        r#"
                        SELECT COALESCE(
                            (SELECT taken_at FROM photo_metadata WHERE file_hash = ?1),
                            (SELECT modified_at FROM files WHERE file_hash = ?1 LIMIT 1),
                            (SELECT extracted_at FROM kb_document_contents WHERE file_hash = ?1)
                        )
                        "#,
                        rusqlite::params![&h.file_hash],
                        |r| r.get(0),
                    )
                    .ok()
                    .flatten();
                let Some(raw_ts) = ts_opt else {
                    continue;
                };
                let ts_sec = if raw_ts > 1_000_000_000_000 { raw_ts / 1000 } else { raw_ts };
                if let Some(df) = date_from_ts {
                    if ts_sec < df {
                        continue;
                    }
                }
                if let Some(dt) = date_to_ts {
                    if ts_sec > dt {
                        continue;
                    }
                }
            }

            if let Some(ref person_kw) = person_filter {
                let card_match = MeshDatabase::get_document_card(&conn, &h.file_hash)
                    .ok()
                    .flatten()
                    .map(|c| {
                        c.entities
                            .iter()
                            .any(|e| e.to_lowercase().contains(person_kw))
                            || c.title.to_lowercase().contains(person_kw)
                    })
                    .unwrap_or(false);
                if !card_match && !h.title.to_lowercase().contains(person_kw) {
                    continue;
                }
            }

            if let (Some(ref tid), Some(ref tlike)) = (&topic_filter, &topic_like) {
                let in_topic: bool = conn
                    .query_row(
                        "SELECT 1 FROM kb_topic_members tm JOIN kb_topics t ON tm.topic_id = t.topic_id WHERE tm.file_hash = ?1 AND (tm.topic_id = ?2 OR LOWER(t.name) LIKE ?3) LIMIT 1",
                        rusqlite::params![&h.file_hash, tid, tlike],
                        |_| Ok(true),
                    )
                    .unwrap_or(false);
                if !in_topic {
                    continue;
                }
            }

            filtered.push(h);
            if filtered.len() >= limit {
                break;
            }
        }

        // 补齐可能因折叠引入的 primary_hash 组信息
        let missing_hashes: Vec<String> = filtered
            .iter()
            .map(|h| h.file_hash.clone())
            .filter(|fh| !gmap.contains_key(fh))
            .collect();
        if !missing_hashes.is_empty() {
            if let Ok(extra) = MeshDatabase::get_media_groups_map_for_hashes(&conn, &missing_hashes) {
                gmap.extend(extra);
            }
        }
        (filtered, gmap)
    };

    let local_hashes: Vec<String> = local_hits.iter().map(|h| h.file_hash.clone()).collect();
    let local_meta = lookup_file_meta_map(state, &local_hashes);

    // 批量补齐：1) 段落级精准证据（若降级模式则用 search_in_document 补齐）；2) 已沉淀知识卡片与归属主题；3) SAG 1-Hop 超边关联文档
    let (evidence_map, card_map, topic_map, related_docs) = {
        let conn = state.content_read_conn.lock().unwrap();
        let mut ev_map: HashMap<String, Vec<Value>> = std::mem::take(&mut chunk_evidence_map);
        let mut c_map: HashMap<String, Value> = HashMap::new();
        let mut t_map: HashMap<String, Vec<String>> = HashMap::new();

        let query_terms: Vec<String> = query
            .split(|c: char| c.is_whitespace() || "，。？！、；：\"'()（）[]【】".contains(c))
            .map(|s| s.trim().to_string())
            .filter(|s| s.chars().count() >= 2)
            .collect();

        for (idx, h) in local_hits.iter().enumerate() {
            if idx < 8 && !ev_map.contains_key(&h.file_hash) {
                if let Ok(Some(doc)) = MeshDatabase::get_kb_document(&conn, &h.file_hash) {
                    let mut passages = search_in_document(&doc.markdown_content, &query, 1, 2);
                    if passages.is_empty() {
                        for term in &query_terms {
                            let sub = search_in_document(&doc.markdown_content, term, 1, 2);
                            if !sub.is_empty() {
                                passages = sub;
                                break;
                            }
                        }
                    }
                    if !passages.is_empty() {
                        let vals: Vec<Value> = passages
                            .into_iter()
                            .map(|p| {
                                json!({
                                    "chunk_index": p.chunk_index,
                                    "line_number": p.line_number,
                                    "heading_path": p.heading_path,
                                    "excerpt": p.snippet,
                                })
                            })
                            .collect();
                        ev_map.insert(h.file_hash.clone(), vals);
                    }
                }
            }

            if let Ok(Some(card)) = MeshDatabase::get_document_card(&conn, &h.file_hash) {
                if card.reading_level != "skipped" {
                    c_map.insert(
                        h.file_hash.clone(),
                        json!({
                            "summary": card.executive_summary,
                            "tags": card.entities,
                            "triage_intent": card.triage_intent,
                            "key_takeaways": card.key_takeaways.into_iter().take(4).collect::<Vec<_>>(),
                        }),
                    );
                }
            }

            if let Ok(mut stmt) = conn.prepare(
                "SELECT t.name FROM kb_topic_members tm JOIN kb_topics t ON tm.topic_id = t.topic_id WHERE tm.file_hash = ?1",
            ) {
                if let Ok(rows) = stmt.query_map(rusqlite::params![&h.file_hash], |r| r.get::<_, String>(0)) {
                    let names: Vec<String> = rows.flatten().collect();
                    if !names.is_empty() {
                        t_map.insert(h.file_hash.clone(), names);
                    }
                }
            }
        }

        // SAG 1-Hop 动态超边关联召回：查找与命中文档共享核心实体或显式关联的跨文档邻居
        let seed_set: std::collections::HashSet<&str> = local_hashes.iter().map(|s| s.as_str()).collect();
        let mut neighbor_edges: HashMap<String, Vec<String>> = HashMap::new();
        if !seed_set.is_empty() {
            if let Ok(mut stmt) = conn.prepare(
                "SELECT edge_type, edge_name, member_hashes_json FROM kb_hyperedges WHERE edge_type IN ('entity', 'relation')",
            ) {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                }) {
                    for (edge_type, edge_name, members_json) in rows.flatten() {
                        if let Ok(members) = serde_json::from_str::<Vec<String>>(&members_json) {
                            // 过滤单文件孤立边与过于宽泛的超频边
                            if members.len() < 2 || members.len() > 50 {
                                continue;
                            }
                            if members.iter().any(|m| seed_set.contains(m.as_str())) {
                                let label = if edge_type == "relation" {
                                    format!("关联:{}", edge_name)
                                } else {
                                    edge_name
                                };
                                for m in members {
                                    if !seed_set.contains(m.as_str()) {
                                        let entry = neighbor_edges.entry(m).or_default();
                                        if !entry.contains(&label) {
                                            entry.push(label.clone());
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        let mut ranked_neighbors: Vec<(String, Vec<String>)> = neighbor_edges.into_iter().collect();
        ranked_neighbors.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
        ranked_neighbors.truncate(6);

        let neighbor_hashes: Vec<String> = ranked_neighbors.iter().map(|(h, _)| h.clone()).collect();
        let mut rel_docs: Vec<Value> = Vec::new();
        for (nhash, shared_edges) in ranked_neighbors {
            let doc_info: Option<(String, String, String)> = conn
                .query_row(
                    "SELECT title, format, preview FROM kb_document_contents WHERE file_hash = ?1",
                    rusqlite::params![&nhash],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .ok();
            let Some((ntitle, nformat, npreview)) = doc_info else {
                continue;
            };
            let ncard = MeshDatabase::get_document_card(&conn, &nhash).ok().flatten();
            let (card_summary, card_tags) = match ncard {
                Some(c) if c.reading_level != "skipped" => (Some(c.executive_summary), c.entities),
                _ => (None, Vec::new()),
            };
            let mut rel_obj = json!({
                "device_id": local_id,
                "device_name": local_name,
                "file_hash": nhash,
                "title": ntitle,
                "format": nformat,
                "shared_edges": shared_edges,
                "card_summary": card_summary,
                "card_tags": card_tags,
            });
            if card_summary.is_none() {
                if let Some(m) = rel_obj.as_object_mut() {
                    m.insert("preview".to_string(), json!(npreview.chars().take(100).collect::<String>()));
                }
            }
            rel_docs.push(rel_obj);
        }

        // 释放 content_read_conn 后再补齐邻居路径，避免锁重入
        (ev_map, c_map, t_map, (neighbor_hashes, rel_docs))
    };

    let (neighbor_hashes, mut related_docs_vec) = related_docs;
    let neighbor_meta = lookup_file_meta_map(state, &neighbor_hashes);
    for item in &mut related_docs_vec {
        if let Some(h) = item.get("file_hash").and_then(|v| v.as_str()) {
            if let Some((path, _, mtime)) = neighbor_meta.get(h) {
                if let Some(obj) = item.as_object_mut() {
                    obj.insert("path".to_string(), json!(path));
                    obj.insert("modified_at".to_string(), json!(mtime));
                    obj.insert("modified_at_iso".to_string(), json!(format_timestamp_iso(*mtime)));
                }
            }
        }
    }

    let local_port = state.config.lock().unwrap().port;
    let base_http = format!("http://127.0.0.1:{}", local_port);

    // 精简输出体积：仅前 6 条高分命中附带完整 evidence_passages，有 card 或 evidence 时省去冗余 preview，单次检索稳定控制在 ~10-15KB 防终端截断
    let mut aggregated: Vec<Value> = local_hits
        .into_iter()
        .enumerate()
        .map(|(idx, h)| {
            let (path, size_bytes, modified_at) = local_meta
                .get(&h.file_hash)
                .cloned()
                .unwrap_or_else(|| (String::new(), 0, 0));
            let card_val = card_map.get(&h.file_hash).cloned().unwrap_or(Value::Null);
            let topics_val = topic_map.get(&h.file_hash).cloned().unwrap_or_default();
            let ev_val = if idx < 6 {
                evidence_map.get(&h.file_hash).cloned().unwrap_or_default()
            } else {
                Vec::new()
            };
            let has_rich_summary = !card_val.is_null() || !ev_val.is_empty();
            let encoded_hash = crate::routes::kb_bridge::encode_uri_component(&h.file_hash);
            let mut obj = json!({
                "device_id": local_id,
                "device_name": local_name,
                "file_hash": h.file_hash,
                "title": h.title,
                "format": h.format,
                "path": path,
                "size_bytes": size_bytes,
                "modified_at": modified_at,
                "modified_at_iso": format_timestamp_iso(modified_at),
                "score": h.score,
                "topics": topics_val,
                "open_url": format!("{}/open?hash={}", base_http, encoded_hash),
                "reveal_url": format!("{}/open?hash={}&mode=reveal", base_http, encoded_hash),
            });
            if let Some(m) = obj.as_object_mut() {
                if h.format == "image" || h.format == "video" {
                    m.insert(
                        "thumbnail_url".to_string(),
                        json!(format!("{}/api/v1/files/{}/thumbnail", base_http, encoded_hash)),
                    );
                }
                if let Some((grp, member)) = burst_groups_map.get(&h.file_hash) {
                    if member.role == "primary" {
                        let alt_hashes: Vec<&str> = grp
                            .members
                            .iter()
                            .filter(|gm| gm.role == "alternate")
                            .map(|gm| gm.file_hash.as_str())
                            .collect();
                        m.insert(
                            "burst_group".to_string(),
                            json!({
                                "group_id": grp.group_id,
                                "role": "primary",
                                "is_burst_best": true,
                                "alternates_count": alt_hashes.len(),
                                "alternate_hashes": alt_hashes,
                            }),
                        );
                    } else {
                        m.insert(
                            "burst_group".to_string(),
                            json!({
                                "group_id": grp.group_id,
                                "role": "alternate",
                                "is_burst_best": false,
                                "alt_index": member.alt_index,
                                "primary_hash": grp.primary_hash,
                                "diff_note": member.diff_note,
                            }),
                        );
                    }
                }
                if !card_val.is_null() {
                    m.insert("card".to_string(), card_val);
                }
                if !ev_val.is_empty() {
                    m.insert("evidence_passages".to_string(), json!(ev_val));
                }
                if !has_rich_summary {
                    m.insert("snippet".to_string(), json!(h.snippet.chars().take(120).collect::<String>()));
                    m.insert("preview".to_string(), json!(h.preview.chars().take(100).collect::<String>()));
                }
            }
            obj
        })
        .collect();

    // 若指定 device_id = "all"，并发聚合局域网在线节点检索结果
    if search_all {
        let peers = state.peers.get_peers();
        let now_ms = chrono::Utc::now().timestamp_millis();
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .unwrap_or_default();

        for peer in peers {
            if peer.node_id == local_id || (now_ms - peer.last_seen_unix_ms).abs() >= 120_000 {
                continue;
            }
            let host = if peer.ip.contains(':') && !peer.ip.starts_with('[') {
                format!("[{}]", peer.ip)
            } else {
                peer.ip.clone()
            };
            let peer_base = format!("http://{}:{}", host, peer.port);
            let url = format!("{}/api/v1/kb/search", peer_base);
            if let Ok(resp) = client
                .post(&url)
                .json(&json!({ "query": query, "limit": limit, "media_type": media_type_filter }))
                .send()
                .await
            {
                if let Ok(val) = resp.json::<Value>().await {
                    if let Some(hits) = val.pointer("/data/hits").and_then(|v| v.as_array()) {
                        for h in hits {
                            let mtime = h.get("modified_at").and_then(|v| v.as_i64()).unwrap_or(0);
                            let hash_str = h.get("file_hash").and_then(|v| v.as_str()).unwrap_or("");
                            let fmt_str = h.get("format").and_then(|v| v.as_str()).unwrap_or("");
                            let snippet_short: String = h
                                .get("snippet")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .chars()
                                .take(120)
                                .collect();
                            let preview_short: String = h
                                .get("preview")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .chars()
                                .take(100)
                                .collect();
                            let encoded_h = crate::routes::kb_bridge::encode_uri_component(hash_str);
                            let mut peer_obj = json!({
                                "device_id": peer.node_id,
                                "device_name": peer.name,
                                "file_hash": hash_str,
                                "title": h.get("title").cloned().unwrap_or(Value::Null),
                                "format": fmt_str,
                                "path": h.get("path").cloned().unwrap_or(Value::Null),
                                "modified_at": mtime,
                                "modified_at_iso": format_timestamp_iso(mtime),
                                "score": h.get("score").cloned().unwrap_or(json!(0.0)),
                                "snippet": snippet_short,
                                "preview": preview_short,
                            });
                            if !hash_str.is_empty() {
                                if let Some(m) = peer_obj.as_object_mut() {
                                    m.insert("open_url".to_string(), json!(format!("{}/open?hash={}", peer_base, encoded_h)));
                                    m.insert("reveal_url".to_string(), json!(format!("{}/open?hash={}&mode=reveal", peer_base, encoded_h)));
                                    if fmt_str == "image" || fmt_str == "video" {
                                        m.insert("thumbnail_url".to_string(), json!(format!("{}/api/v1/files/{}/thumbnail", peer_base, encoded_h)));
                                    }
                                }
                            }
                            aggregated.push(peer_obj);
                        }
                    }
                }
            }
        }
    }

    if media_type_filter != "all" {
        aggregated.retain(|item| {
            let fmt = item
                .get("format")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            match media_type_filter.as_str() {
                "image" => fmt == "image",
                "video" => fmt == "video",
                "doc" => fmt != "image" && fmt != "video",
                _ => true,
            }
        });
    }

    // 跨设备聚合后统一按相关度降序重排并严格截断至 limit，避免多设备累加触发客户端 stdout 截断
    aggregated.sort_by(|a, b| {
        let sa = a.get("score").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let sb = b.get("score").and_then(|v| v.as_f64()).unwrap_or(0.0);
        sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal)
    });
    aggregated.truncate(limit);

    let preview_gallery_url = format!(
        "{}/kb-preview?q={}&media_type={}",
        base_http,
        crate::routes::kb_bridge::encode_uri_component(&query),
        crate::routes::kb_bridge::encode_uri_component(&media_type_filter)
    );

    let (unorg_docs, unorg_images, unorg_videos) = {
        let conn = state.content_read_conn.lock().unwrap();
        MeshDatabase::get_unorganized_counts(&conn)
    };
    let unorg_total = unorg_docs + unorg_images + unorg_videos;

    Ok(json!({
        "query": query,
        "media_type": media_type_filter,
        "burst_filter": burst_filter,
        "collapse_bursts": collapse_bursts,
        "filters": {
            "date_from": date_from_raw,
            "date_to": date_to_raw,
            "person": person_filter,
            "topic_id": topic_filter,
        },
        "total": aggregated.len(),
        "preview_gallery_url": preview_gallery_url,
        "unorganized_hint": {
            "docs_remaining": unorg_docs,
            "images_remaining": unorg_images,
            "videos_remaining": unorg_videos,
            "total_remaining": unorg_total
        },
        "hits": aggregated,
        "related_docs": related_docs_vec
    }))
}

fn tool_open_in_app(state: &DaemonState, args: &Value) -> Result<Value, String> {
    let file_hash = args
        .get("file_hash")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少必需参数 file_hash".to_string())?;
    let mode = args
        .get("mode")
        .and_then(|v| v.as_str())
        .unwrap_or("preview");
    crate::routes::kb_bridge::trigger_open_in_app(state, file_hash, mode)
}

async fn tool_list_plugins(state: &DaemonState, args: &Value) -> Result<Value, String> {
    let cat_filter = args
        .get("category")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let active_sessions = state.plugin_manager.get_active_hosted_sessions(None).await;

    let items: Vec<Value> = state
        .plugin_manager
        .list_agent_plugins()
        .into_iter()
        .filter(|p| {
            if let Some(ref cf) = cat_filter {
                p.category.to_ascii_lowercase().contains(cf)
                    || p.name.to_ascii_lowercase().contains(cf)
            } else {
                true
            }
        })
        .map(|p| {
            let actions: Vec<Value> = p
                .agent
                .as_ref()
                .map(|a| {
                    a.actions
                        .iter()
                        .map(|act| {
                            json!({
                                "id": act.id,
                                "label": act.label,
                                "description": act.description,
                                "mode": act.mode,
                                "safety": act.safety,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let user_guide = p
                .agent
                .as_ref()
                .and_then(|a| a.user_guide.as_ref())
                .map(|ug| {
                    json!({
                        "summary": ug.summary,
                        "examples": ug.examples,
                        "note": ug.note,
                    })
                });
            let hotkeys: Vec<Value> = p
                .hotkeys
                .iter()
                .map(|hk| {
                    json!({
                        "id": hk.id,
                        "label": hk.name,
                        "key": hk.current_key.clone().unwrap_or_else(|| hk.default_key.clone()),
                        "enabled": hk.enabled,
                    })
                })
                .collect();
            let plugin_sessions: Vec<Value> = active_sessions
                .iter()
                .filter(|s| s.get("plugin_id").and_then(|v| v.as_str()) == Some(p.id.as_str()))
                .cloned()
                .collect();
            json!({
                "plugin_id": p.id,
                "name": p.name,
                "version": p.version,
                "category": p.category,
                "description": p.description,
                "accept_extensions": p.accept_extensions,
                "actions": actions,
                "user_guide": user_guide,
                "hotkeys": hotkeys,
                "active_sessions": plugin_sessions,
            })
        })
        .collect();

    Ok(json!({
        "total": items.len(),
        "plugins": items,
        "hint": "调用 lanmesh_invoke_plugin 前，请先使用 lanmesh_get_plugin_manual(plugin_id) 阅读该插件的完整参数说明书。"
    }))
}

fn tool_get_plugin_manual(state: &DaemonState, args: &Value) -> Result<Value, String> {
    let plugin_id = args
        .get("plugin_id")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少必需参数 plugin_id".to_string())?;

    let (plugin, manual) = state
        .plugin_manager
        .read_plugin_agent_manual(plugin_id)
        .map_err(|e| e.to_string())?;

    Ok(json!({
        "plugin_id": plugin.id,
        "name": plugin.name,
        "version": plugin.version,
        "manual": manual,
    }))
}

fn build_safe_copy_output_path(input_path: &std::path::Path, suffix_opt: Option<&str>) -> PathBuf {
    let raw_suffix = suffix_opt
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("edited");
    let clean_suffix: String = raw_suffix
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || (*c as u32) >= 0x4E00)
        .take(24)
        .collect();
    let suffix = if clean_suffix.is_empty() {
        "edited".to_string()
    } else {
        clean_suffix
    };

    let parent = input_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(std::env::temp_dir);
    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let ext = input_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png");

    let mut candidate = parent.join(format!("{}_{}.{}", stem, suffix, ext));
    let mut seq = 1u32;
    while candidate.exists() && seq < 999 {
        candidate = parent.join(format!("{}_{}_{:02}.{}", stem, suffix, seq, ext));
        seq += 1;
    }
    candidate
}

async fn tool_invoke_plugin(state: &DaemonState, args: &Value) -> Result<Value, String> {
    let plugin_id = args
        .get("plugin_id")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少必需参数 plugin_id".to_string())?;
    let action_id = args
        .get("action")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少必需参数 action".to_string())?;
    let session_id = args
        .get("session_id")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let params = args
        .get("params")
        .cloned()
        .unwrap_or_else(|| Value::Object(Default::default()));

    // 0. 实时联动动作：兼容旧版 apply_to_active_window，或由插件 manifest.toml 通用声明 live_endpoint 直连活跃窗口
    if action_id == "apply_to_active_window" {
        return state
            .plugin_manager
            .push_recipe_to_active_session(plugin_id, session_id, &params)
            .await
            .map_err(|e| e.to_string());
    }
    let live_action_meta = state
        .plugin_manager
        .list_agent_plugins()
        .into_iter()
        .find(|p| p.id == plugin_id)
        .and_then(|p| p.agent)
        .and_then(|a| a.actions.into_iter().find(|act| act.id == action_id));
    if let Some(ep) = live_action_meta
        .as_ref()
        .and_then(|act| act.live_endpoint.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !ep.starts_with('/') || ep.contains("..") || ep.contains("://") {
            return Err(format!("安全策略拦截：非法的插件 live_endpoint '{}'", ep));
        }
        let method = live_action_meta
            .as_ref()
            .and_then(|act| act.live_method.as_deref())
            .unwrap_or("POST");
        let body_opt = if method.eq_ignore_ascii_case("GET") {
            None
        } else {
            Some(&params)
        };
        return state
            .plugin_manager
            .invoke_active_session_endpoint(plugin_id, session_id, method, ep, body_opt)
            .await
            .map_err(|e| e.to_string());
    }

    // 1. 解析输入文件路径（支持 file_path、file_hash，或自动读取当前已打开的活跃插件窗口图片）
    let valid_input = if let Some(fp) = args
        .get("file_path")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        validate_shared_path(state, fp)?
    } else if let Some(fh) = args
        .get("file_hash")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        let resolved_fp = {
            let conn = state.content_read_conn.lock().unwrap();
            conn.query_row(
                "SELECT file_path FROM files WHERE file_hash = ?1 ORDER BY modified_at DESC LIMIT 1",
                rusqlite::params![fh],
                |r| r.get::<_, String>(0),
            )
            .map_err(|_| format!("未在本机找到 file_hash='{}' 对应的本地文件", fh))?
        };
        validate_shared_path(state, &resolved_fp)?
    } else {
        let sessions = state
            .plugin_manager
            .get_active_hosted_sessions(Some(plugin_id))
            .await;
        let matched = if let Some(sid) = session_id {
            sessions
                .into_iter()
                .find(|s| s.get("session_id").and_then(|v| v.as_str()) == Some(sid))
        } else {
            sessions
                .into_iter()
                .find(|s| s.get("has_image").and_then(|v| v.as_bool()).unwrap_or(false))
        };
        let active_fp = matched
            .and_then(|s| s.get("file_path").and_then(|v| v.as_str()).map(|p| p.trim().to_string()))
            .filter(|p| !p.is_empty())
            .ok_or_else(|| {
                "必须提供 file_path 或 file_hash，或先在蓝脉插件窗口中打开一张图片".to_string()
            })?;
        if active_fp.contains("..") {
            return Err("安全策略拦截：活跃窗口文件路径包含非法上级目录引用 (..)".to_string());
        }
        PathBuf::from(active_fp)
    };

    if !valid_input.is_file() {
        return Err(format!("目标文件不存在或不可读取: {}", valid_input.display()));
    }

    // 2. 查询动作安全级别，若为 create_copy 则强制由 Harness 分配不覆写原图的副本路径
    let need_copy_output = state
        .plugin_manager
        .list_agent_plugins()
        .into_iter()
        .find(|p| p.id == plugin_id)
        .and_then(|p| p.agent)
        .and_then(|a| a.actions.into_iter().find(|act| act.id == action_id))
        .map(|act| act.safety == "create_copy")
        .unwrap_or(false);

    let resolved_output = if need_copy_output {
        let suffix = args.get("output_suffix").and_then(|v| v.as_str());
        Some(build_safe_copy_output_path(&valid_input, suffix))
    } else {
        None
    };

    let daemon_port = {
        let cfg = state.config.lock().unwrap();
        cfg.port
    };

    let res = state
        .plugin_manager
        .invoke_plugin_agent_action(
            plugin_id,
            action_id,
            daemon_port,
            &valid_input,
            resolved_output.as_deref(),
            &params,
        )
        .await
        .map_err(|e| e.to_string())?;

    // 若为 hosted_window 类型的 GUI 动作，立即广播给主软件 Tauri 弹出宿主托管窗口
    if let Some(hw_val) = res.get("hosted_window") {
        if let Ok(info) = serde_json::from_value::<crate::plugin_manager::HostedWindowLaunchInfo>(hw_val.clone()) {
            let _ = state.ws_sender.send(info.to_ws_message());
        }
    }

    Ok(res)
}

fn tool_update_plugin_hotkey(state: &DaemonState, args: &Value) -> Result<Value, String> {
    let plugin_id = args
        .get("plugin_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少必需参数 plugin_id".to_string())?;
    let hotkey_id = args
        .get("hotkey_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少必需参数 hotkey_id".to_string())?;
    let enabled = args
        .get("enabled")
        .and_then(|v| v.as_bool())
        .ok_or_else(|| "缺少必需布尔参数 enabled".to_string())?;
    let key_val = args
        .get("key")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|k| !k.is_empty() && k != "禁用");

    state
        .plugin_manager
        .update_hotkey(plugin_id, hotkey_id, enabled, key_val.clone())
        .map_err(|e| format!("更新插件快捷键失败: {}", e))?;

    let save_val = if enabled {
        key_val.clone().unwrap_or_else(|| "禁用".to_string())
    } else {
        "禁用".to_string()
    };

    if let Ok(conn) = state.conn.lock() {
        let db_key = format!("plugin_hotkey:{}:{}", plugin_id, hotkey_id);
        let _ = MeshDatabase::set_setting(&conn, &db_key, &save_val);

        if plugin_id == "com.lanmesh.screenshot" && hotkey_id == "screen_capture" {
            let _ = MeshDatabase::set_setting(&conn, "screenshot_hotkey", &save_val);
            if let Ok(mut guard) = state.screenshot_listener.lock() {
                if let Some(ref listener) = *guard {
                    let _ = listener.update_hotkey(&save_val);
                } else if save_val != "禁用" {
                    if let Ok(listener) = mesh_screenshot::start_global_hotkey(Some(&save_val)) {
                        *guard = Some(listener);
                    }
                }
            }
        }
    }

    Ok(json!({
        "ok": true,
        "plugin_id": plugin_id,
        "hotkey_id": hotkey_id,
        "enabled": enabled,
        "key": if enabled { key_val } else { None },
        "saved_value": save_val,
    }))
}

fn tool_reorganize_topics(state: Arc<DaemonState>, args: &Value) -> Result<Value, String> {
    let action = args
        .get("action")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_lowercase())
        .unwrap_or_else(|| "inspect".to_string());

    if action == "inspect" {
        let topics = {
            let conn = state.content_read_conn.lock().unwrap();
            MeshDatabase::list_topics(&conn).map_err(|e| format!("读取主题列表失败: {}", e))?
        };
        let list: Vec<Value> = topics
            .into_iter()
            .map(|t| {
                json!({
                    "topic_id": t.topic_id,
                    "name": t.name,
                    "category": t.category,
                    "summary": t.summary,
                    "doc_count": t.doc_count,
                    "parent_topic_id": t.parent_topic_id,
                    "sort_order": t.sort_order,
                })
            })
            .collect();
        return Ok(json!({
            "action": "inspect",
            "total_topics": list.len(),
            "max_depth_allowed": 3,
            "topics": list,
            "hint": "可将同义碎片主题通过 merges 合并，并通过 tree 归纳为最多 3 级目录树（1 级大类建议 4~7 个，能 2 级说清不强拆 3 级）。"
        }));
    }

    if action == "inspect_topic" {
        let topic_id = args
            .get("topic_id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "action='inspect_topic' 缺少必需参数 topic_id".to_string())?;
        let offset = args.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
        let limit = args
            .get("limit")
            .and_then(|v| v.as_u64())
            .unwrap_or(300)
            .clamp(1, 600) as usize;
        let (total, items) = {
            let conn = state.content_read_conn.lock().unwrap();
            MeshDatabase::list_topic_items_compact(&conn, topic_id, limit, offset)
                .map_err(|e| format!("读取主题资产清单失败: {}", e))?
        };
        return Ok(json!({
            "action": "inspect_topic",
            "topic_id": topic_id,
            "total": total,
            "offset": offset,
            "returned": items.len(),
            "has_more": offset + items.len() < total,
            "items": items,
            "hint": "可根据 title/intent/tags 将这些 file_hash 按子类分组，并在 action='apply' 时通过 tree + reassigns 一次性建好子目录并完成资产分流。"
        }));
    }

    if action != "apply" {
        return Err(format!("不支持的 action: {}（仅支持 inspect、inspect_topic 或 apply）", action));
    }

    let mut merges: Vec<(String, String)> = Vec::new();
    if let Some(arr) = args.get("merges").and_then(|v| v.as_array()) {
        for m in arr {
            let from = m.get("from_topic_id").and_then(|v| v.as_str()).unwrap_or("").trim();
            let to = m.get("to_topic_id").and_then(|v| v.as_str()).unwrap_or("").trim();
            if !from.is_empty() && !to.is_empty() && from != to {
                merges.push((from.to_string(), to.to_string()));
            }
        }
    }

    let mut tree_nodes: Vec<(String, String, Option<String>, Option<String>, Option<String>, i32)> = Vec::new();
    if let Some(arr) = args.get("tree").and_then(|v| v.as_array()) {
        for (idx, n) in arr.iter().enumerate() {
            let tid = n.get("topic_id").and_then(|v| v.as_str()).unwrap_or("").trim();
            let name = n.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
            if tid.is_empty() || name.is_empty() {
                continue;
            }
            let category = n.get("category").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            let summary = n.get("summary").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            let parent_id = n.get("parent_topic_id").and_then(|v| v.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            let sort_order = n.get("sort_order").and_then(|v| v.as_i64()).unwrap_or(idx as i64) as i32;
            tree_nodes.push((tid.to_string(), name.to_string(), category, summary, parent_id, sort_order));
        }
    }

    let mut reassigns: Vec<(Option<String>, String, Vec<String>)> = Vec::new();
    if let Some(arr) = args.get("reassigns").and_then(|v| v.as_array()) {
        for r in arr {
            let to = r.get("to_topic_id").and_then(|v| v.as_str()).unwrap_or("").trim();
            if to.is_empty() {
                continue;
            }
            let from = r
                .get("from_topic_id")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let hashes: Vec<String> = r
                .get("file_hashes")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            if !hashes.is_empty() {
                reassigns.push((from, to.to_string(), hashes));
            }
        }
    }

    let (merged_count, updated_nodes, reassigned_items) = {
        let mut conn = mesh_core::lock_conn_safe(&state.content_conn);
        MeshDatabase::reorganize_topics_atomic(&mut conn, &merges, &tree_nodes, &reassigns)
            .map_err(|e| format!("目录树归并失败: {}", e))?
    };

    // 异步刷新知识库全景缓存并通知前端实时刷新
    crate::routes::kb::notify_kb_updated(state.clone(), "mcp_reorganize_topics");

    let final_topics = {
        let conn = state.content_read_conn.lock().unwrap();
        MeshDatabase::list_topics(&conn).unwrap_or_default()
    };

    Ok(json!({
        "action": "apply",
        "committed": true,
        "merged_topics": merged_count,
        "updated_nodes": updated_nodes,
        "reassigned_items": reassigned_items,
        "total_topics_after": final_topics.len(),
    }))
}

fn tool_inspect_doc(state: &DaemonState, args: &Value) -> Result<Value, String> {
    let file_hash = args
        .get("file_hash")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少必需参数 file_hash".to_string())?;
    let expand_section_id = args
        .get("expand_section_id")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());

    let (doc_opt, card_opt, file_path_opt) = {
        let conn = state.content_read_conn.lock().unwrap();
        let doc = MeshDatabase::get_kb_document(&conn, file_hash).map_err(|e| e.to_string())?;
        let card = MeshDatabase::get_document_card(&conn, file_hash).ok().flatten();
        let fpath: Option<String> = conn
            .query_row(
                "SELECT file_path FROM files WHERE file_hash = ?1 LIMIT 1",
                rusqlite::params![file_hash],
                |r| r.get(0),
            )
            .ok();
        (doc, card, fpath)
    };

    // 冷大文件防超时处理：若 files 表里有该文件但尚未完成正文提取，立刻插队后台索引并返回 indexing_in_progress
    let Some(doc) = doc_opt else {
        if let Some(fpath) = file_path_opt {
            if let Some(kb) = state.kb_worker.get() {
                kb.enqueue_file(PathBuf::from(&fpath));
            }
            return Ok(json!({
                "status": "indexing_in_progress",
                "file_hash": file_hash,
                "file_path": fpath,
                "message": "该文件尚未完成文本解析，已自动插队至高优先级后台索引队列，请稍后重试。"
            }));
        }
        return Err(format!("未找到对应文档 (file_hash={})", file_hash));
    };

    let inspection = inspect_document_with_options(
        &doc.title,
        &doc.format,
        &doc.markdown_content,
        expand_section_id,
    );

    Ok(json!({
        "status": "ready",
        "file_hash": doc.file_hash,
        "has_saved_card": card_opt.is_some(),
        "saved_card_updated_at": card_opt.map(|c| c.updated_at),
        "inspection": inspection
    }))
}

fn tool_search_in_doc(state: &DaemonState, args: &Value) -> Result<Value, String> {
    let file_hash = args
        .get("file_hash")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少必需参数 file_hash".to_string())?;
    let query = args
        .get("query")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少必需参数 query".to_string())?;
    let context_lines = args.get("context_lines").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
    let limit = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(10) as usize;

    let doc = {
        let conn = state.content_read_conn.lock().unwrap();
        MeshDatabase::get_kb_document(&conn, file_hash)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("未找到文档 (file_hash={})", file_hash))?
    };

    let hits = search_in_document(&doc.markdown_content, query, context_lines, limit);
    Ok(json!({
        "file_hash": doc.file_hash,
        "title": doc.title,
        "query": query,
        "total_hits": hits.len(),
        "hits": hits
    }))
}

fn tool_read_chunk(state: &DaemonState, args: &Value) -> Result<Value, String> {
    let file_hash = args
        .get("file_hash")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少必需参数 file_hash".to_string())?;
    let max_chars = args
        .get("max_chars")
        .and_then(|v| v.as_u64())
        .unwrap_or(4500) as usize;

    let doc = {
        let conn = state.content_read_conn.lock().unwrap();
        MeshDatabase::get_kb_document(&conn, file_hash)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| format!("未找到文档 (file_hash={})，可能原文件已变更，请重新检索并 inspect_doc", file_hash))?
    };

    // 模式 A：按物理行区间或日志 tail 倒序读取
    let line_start = args.get("line_start").and_then(|v| v.as_u64()).map(|n| n as usize);
    let line_end = args.get("line_end").and_then(|v| v.as_u64()).map(|n| n as usize);
    let tail_lines = args.get("tail_lines").and_then(|v| v.as_u64()).map(|n| n as usize);

    if line_start.is_some() || line_end.is_some() || tail_lines.is_some() {
        let (s, e, total_lines, content, truncated) =
            read_lines_with_budget(&doc.markdown_content, line_start, line_end, tail_lines, max_chars);
        return Ok(json!({
            "mode": "lines",
            "file_hash": doc.file_hash,
            "title": doc.title,
            "line_start": s,
            "line_end": e,
            "total_lines": total_lines,
            "truncated_by_budget": truncated,
            "content": content
        }));
    }

    // 模式 B：按语义结构块读取（带 LRU 缓存与单次硬预算保护）
    let chunk_start = args
        .get("chunk_start")
        .and_then(|v| v.as_u64())
        .unwrap_or(1) as usize;
    let chunk_end = args
        .get("chunk_end")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize);

    let chunks = get_cached_chunks(&doc.file_hash, &doc.markdown_content);
    let result = read_chunks_with_budget(&chunks, chunk_start, chunk_end, max_chars);

    Ok(json!({
        "mode": "chunks",
        "file_hash": doc.file_hash,
        "title": doc.title,
        "format": doc.format,
        "result": result
    }))
}

fn tool_get_kb_card(state: &DaemonState, args: &Value) -> Result<Value, String> {
    let file_hash = args
        .get("file_hash")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少必需参数 file_hash".to_string())?;

    let conn = state.content_read_conn.lock().unwrap();
    let card = MeshDatabase::get_document_card(&conn, file_hash).map_err(|e| e.to_string())?;
    Ok(json!({
        "found": card.is_some(),
        "card": card
    }))
}

fn tool_save_kb_card(state: Arc<DaemonState>, args: &Value) -> Result<Value, String> {
    let file_hash = args
        .get("file_hash")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少必需参数 file_hash".to_string())?
        .to_string();
    let summary = args
        .get("summary")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少必需参数 summary".to_string())?
        .to_string();
    let title = args
        .get("title")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "知识沉淀卡片".to_string());
    let key_takeaways: Vec<String> = args
        .get("key_takeaways")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let entities: Vec<String> = args
        .get("entities")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let triage_intent = args
        .get("triage_intent")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let model_used = args
        .get("model_used")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .or_else(|| Some("workbuddy-plugin".to_string()));

    let now = chrono::Utc::now().timestamp();
    let card = KbDocumentCardDto {
        file_hash: file_hash.clone(),
        title,
        executive_summary: summary,
        key_takeaways,
        entities,
        triage_intent,
        reading_level: "deep".to_string(),
        model_used,
        created_at: now,
        updated_at: now,
    };

    {
        let conn = mesh_core::lock_conn_safe(&state.content_conn);
        MeshDatabase::upsert_document_card(&conn, &card).map_err(|e| format!("写入知识卡片失败: {}", e))?;
    }

    crate::routes::kb::notify_kb_updated(state, "mcp_save_card");

    Ok(json!({
        "saved": true,
        "file_hash": file_hash,
        "updated_at": now
    }))
}

/// 生成稳定的主题 ID（优先基于主题名计算简短哈希，避免中英文 slug 冲突）
fn make_stable_topic_id(name: &str) -> String {
    let mut hash: u64 = 14695981039346656037;
    for b in name.trim().to_lowercase().as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(1099511628211);
    }
    format!("topic_{:012x}", hash & 0x0000_ffff_ffff_ffff)
}

fn is_noisy_media_path(path: &str) -> bool {
    let lower = path.replace('/', "\\").to_lowercase();
    let noisy_segments = [
        "\\node_modules\\",
        "\\.git\\",
        "\\dist\\",
        "\\build\\",
        "\\target\\",
        "\\__macosx\\",
        "\\thumbnails\\",
        "\\icons\\",
        "\\icon\\",
        "\\sprites\\",
        "\\favicon",
    ];
    noisy_segments.iter().any(|seg| lower.contains(seg))
}

/// 服务端发工单：精准返回下一批待整理文档/图片/视频清单、整体进度与已有主题列表
fn tool_next_organize_batch(state: &DaemonState, args: &Value) -> Result<Value, String> {
    let batch_size = args
        .get("batch_size")
        .and_then(|v| v.as_u64())
        .unwrap_or(15)
        .clamp(1, 30) as usize;
    let dir_prefix = args
        .get("dir_path")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let path_filter = args
        .get("path_filter")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().replace('\\', "/").to_lowercase())
        .filter(|s| !s.is_empty());
    let path_filter_sql_like = path_filter.as_ref().map(|s| format!("%{}%", s));
    let dir_prefix_sql_like = dir_prefix
        .as_ref()
        .map(|s| format!("{}%", s.replace('\\', "/").trim_end_matches('/').to_lowercase()));
    let mount_id_opt = args
        .get("mount_id")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let media_type = args
        .get("media_type")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| if mount_id_opt.is_some() { "media".to_string() } else { "doc".to_string() });

    // Phase A.5：若指定了远程挂载 mount_id（WebDAV / 百度网盘 / 阿里云盘），直接从 mounted_files 派发未整理媒体工单
    if let Some(ref target_mount_id) = mount_id_opt {
        let target_mount_ok = {
            let conn = state.read_conn.lock().unwrap();
            MeshDatabase::get_storage_mount(&conn, target_mount_id)
                .ok()
                .flatten()
                .map(|m| m.is_enabled && m.allow_mcp_read)
                .unwrap_or(false)
        };
        if !target_mount_ok {
            return Err("该外部挂载点未开启 MCP 读取权限，请在 LanMesh 设置 -> 索引与搜索 中开启「允许 MCP / AI 读取」".to_string());
        }

        let existing_cards: std::collections::HashSet<String> = {
            let conn = state.content_read_conn.lock().unwrap();
            let mut set = std::collections::HashSet::new();
            if let Ok(mut stmt) = conn.prepare("SELECT file_hash FROM kb_document_cards") {
                if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                    for h in rows.flatten() {
                        set.insert(h);
                    }
                }
            }
            set
        };
        let existing_topics = {
            let conn = state.content_read_conn.lock().unwrap();
            MeshDatabase::list_topics(&conn).unwrap_or_default()
        };
        let mut images_remaining: usize = 0;
        let mut videos_remaining: usize = 0;
        let mut items = Vec::new();
        {
            let conn = state.read_conn.lock().unwrap();
            let mime_cond = match media_type.as_str() {
                "image" => "mime_type LIKE 'image/%' AND file_size >= 15360",
                "video" => "mime_type LIKE 'video/%' AND file_size > 0",
                _ => "(mime_type LIKE 'image/%' AND file_size >= 15360) OR (mime_type LIKE 'video/%' AND file_size > 0)",
            };
            let sql = format!(
                "SELECT virtual_hash, file_name, relative_path, mime_type, file_size, modified_at FROM mounted_files WHERE mount_id = ?1 AND is_dir = 0 AND ({}) AND (?2 IS NULL OR LOWER(REPLACE(relative_path, '\\', '/')) LIKE ?2) AND (?3 IS NULL OR LOWER(REPLACE(relative_path, '\\', '/')) LIKE ?3) ORDER BY modified_at DESC, relative_path ASC",
                mime_cond
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(rows) = stmt.query_map(
                    rusqlite::params![target_mount_id, path_filter_sql_like, dir_prefix_sql_like],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, i64>(4)?,
                            r.get::<_, i64>(5)?,
                        ))
                    },
                ) {
                    for row in rows.flatten() {
                        let (vhash, file_name, rel_path, mime_type, size_bytes, modified_at) = row;
                        if existing_cards.contains(&vhash) || is_noisy_media_path(&rel_path) {
                            continue;
                        }
                        if let Some(ref prefix) = dir_prefix {
                            if !path_matches_prefix(&rel_path, prefix) {
                                continue;
                            }
                        }
                        let mtype = if mime_type.starts_with("video/") {
                            videos_remaining += 1;
                            "video"
                        } else {
                            images_remaining += 1;
                            "image"
                        };
                        if items.len() < batch_size {
                            let taken_at_display = mesh_core::resolve_real_taken_date(
                                std::path::Path::new(&rel_path),
                                None,
                                modified_at,
                            );
                            items.push(json!({
                                "file_hash": vhash,
                                "source": "mount",
                                "mount_id": target_mount_id,
                                "media_type": mtype,
                                "title": file_name,
                                "format": mtype,
                                "mime_type": mime_type,
                                "path": rel_path,
                                "size_bytes": size_bytes,
                                "modified_at": modified_at,
                                "modified_at_iso": format_timestamp_iso(modified_at),
                                "taken_at_display": taken_at_display,
                            }));
                        }
                    }
                }
            };
        }

        let total_remaining = images_remaining + videos_remaining;
        let topics_json: Vec<Value> = existing_topics
            .into_iter()
            .take(50)
            .map(|t| json!({ "topic_id": t.topic_id, "name": t.name, "category": t.category, "doc_count": t.doc_count }))
            .collect();

        return Ok(json!({
            "source": "mount",
            "mount_id": target_mount_id,
            "media_type": media_type,
            "progress": {
                "images_remaining": images_remaining,
                "videos_remaining": videos_remaining,
                "remaining_count": total_remaining,
            },
            "existing_topics": topics_json,
            "batch_size": items.len(),
            "has_more": total_remaining > items.len(),
            "items": items,
        }));
    }

    let want_docs = matches!(media_type.as_str(), "doc" | "all");
    let want_images = matches!(media_type.as_str(), "image" | "media" | "all");
    let want_videos = matches!(media_type.as_str(), "video" | "media" | "all");

    let fetch_limit = if dir_prefix.is_some() || path_filter.is_some() {
        500usize
    } else {
        (batch_size * 3).clamp(30, 120)
    };

    let (
        total_indexed,
        organized_count,
        skipped_count,
        remaining_count,
        mut images_remaining,
        mut videos_remaining,
        raw_docs,
        raw_media,
        existing_topics,
        existing_card_hashes,
    ) = {
        let conn = state.content_read_conn.lock().unwrap();
        let total_indexed: i64 = conn
            .query_row("SELECT COUNT(*) FROM kb_document_contents", [], |r| r.get(0))
            .unwrap_or(0);
        let organized_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM kb_document_contents c INNER JOIN kb_document_cards k ON c.file_hash = k.file_hash",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let skipped_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM kb_document_contents c INNER JOIN kb_document_cards k ON c.file_hash = k.file_hash WHERE k.reading_level = 'skipped'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let remaining_count = (total_indexed - organized_count).max(0);

        let images_remaining: i64 = conn
            .query_row(
                "SELECT COUNT(DISTINCT f.file_hash) FROM files f WHERE f.mime_type LIKE 'image/%' AND f.file_size >= 15360 AND NOT EXISTS (SELECT 1 FROM kb_document_cards k WHERE k.file_hash = f.file_hash)",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let videos_remaining: i64 = conn
            .query_row(
                "SELECT COUNT(DISTINCT f.file_hash) FROM files f WHERE f.mime_type LIKE 'video/%' AND f.file_size > 0 AND NOT EXISTS (SELECT 1 FROM kb_document_cards k WHERE k.file_hash = f.file_hash)",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        let raw_docs = if want_docs {
            MeshDatabase::list_uncarded_document_summaries(&conn, fetch_limit)
                .map_err(|e| format!("查询待整理文档队列失败: {}", e))?
        } else {
            Vec::new()
        };

        let mut raw_media: Vec<(String, String, String, String, i64, i64, Option<i64>, Option<f64>, Option<f64>, Option<i64>)> = Vec::new();
        if want_images || want_videos {
            let mime_cond = match (want_images, want_videos) {
                (true, true) => "(f.mime_type LIKE 'image/%' AND f.file_size >= 15360) OR (f.mime_type LIKE 'video/%' AND f.file_size > 0)",
                (true, false) => "f.mime_type LIKE 'image/%' AND f.file_size >= 15360",
                (false, true) => "f.mime_type LIKE 'video/%' AND f.file_size > 0",
                (false, false) => "1 = 0",
            };
            let sql = format!(
                r#"
                SELECT f.file_hash, f.file_name, f.file_path, f.mime_type, f.file_size, f.modified_at, pm.taken_at, pm.latitude, pm.longitude, pm.dhash
                FROM files f
                LEFT JOIN photo_metadata pm ON pm.file_hash = f.file_hash
                WHERE ({})
                  AND (?2 IS NULL OR LOWER(REPLACE(f.file_path, '\', '/')) LIKE ?2)
                  AND (?3 IS NULL OR LOWER(REPLACE(f.file_path, '\', '/')) LIKE ?3)
                  AND NOT EXISTS (SELECT 1 FROM kb_document_cards k WHERE k.file_hash = f.file_hash)
                GROUP BY f.file_hash
                ORDER BY COALESCE(pm.taken_at, f.modified_at) DESC, f.file_name ASC
                LIMIT ?1
                "#,
                mime_cond
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                if let Ok(rows) = stmt.query_map(
                    rusqlite::params![fetch_limit as i64, path_filter_sql_like, dir_prefix_sql_like],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, i64>(4)?,
                            r.get::<_, i64>(5)?,
                            r.get::<_, Option<i64>>(6)?,
                            r.get::<_, Option<f64>>(7)?,
                            r.get::<_, Option<f64>>(8)?,
                            r.get::<_, Option<i64>>(9)?,
                        ))
                    },
                ) {
                    raw_media = rows.flatten().collect();
                }
            }
        }

        let topics = MeshDatabase::list_topics(&conn).unwrap_or_default();

        let mut existing_card_hashes = std::collections::HashSet::new();
        if want_images || want_videos {
            if let Ok(mut stmt) = conn.prepare("SELECT file_hash FROM kb_document_cards") {
                if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                    for h in rows.flatten() {
                        existing_card_hashes.insert(h);
                    }
                }
            }
        }

        (
            total_indexed,
            organized_count,
            skipped_count,
            remaining_count,
            images_remaining,
            videos_remaining,
            raw_docs,
            raw_media,
            topics,
            existing_card_hashes,
        )
    };

    // 同时统计并补充开启了「允许 MCP / AI 读取」的远程挂载（WebDAV / 网盘）中的未整理媒体
    let mut mounted_media_candidates: Vec<(String, String, String, String, String, String, String, i64, i64)> = Vec::new();
    if (want_images || want_videos) && dir_prefix.is_none() {
        let core_conn = state.core_read_conn.lock().unwrap();
        let mount_mime_cond = match (want_images, want_videos) {
            (true, true) => "(mf.mime_type LIKE 'image/%' AND mf.file_size >= 15360) OR (mf.mime_type LIKE 'video/%' AND mf.file_size > 0)",
            (true, false) => "mf.mime_type LIKE 'image/%' AND mf.file_size >= 15360",
            (false, true) => "mf.mime_type LIKE 'video/%' AND mf.file_size > 0",
            (false, false) => "1 = 0",
        };
        let count_sql = r#"
            SELECT mf.virtual_hash, mf.mime_type
            FROM mounted_files mf
            JOIN storage_mounts sm ON mf.mount_id = sm.mount_id
            WHERE sm.is_enabled = 1 AND sm.allow_mcp_read = 1 AND mf.is_dir = 0
              AND ((mf.mime_type LIKE 'image/%' AND mf.file_size >= 15360) OR (mf.mime_type LIKE 'video/%' AND mf.file_size > 0))
        "#;
        if let Ok(mut stmt) = core_conn.prepare(count_sql) {
            if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
                for (vh, mime) in rows.flatten() {
                    if !existing_card_hashes.contains(&vh) {
                        if mime.starts_with("video/") {
                            videos_remaining += 1;
                        } else if mime.starts_with("image/") {
                            images_remaining += 1;
                        }
                    }
                }
            }
        }

        let mount_sql = format!(
            r#"
            SELECT mf.virtual_hash, mf.mount_id, sm.name, sm.protocol, mf.file_name, mf.relative_path, mf.mime_type, mf.file_size, mf.modified_at
            FROM mounted_files mf
            JOIN storage_mounts sm ON mf.mount_id = sm.mount_id
            WHERE sm.is_enabled = 1 AND sm.allow_mcp_read = 1 AND mf.is_dir = 0
              AND ({})
              AND (?1 IS NULL OR LOWER(REPLACE(mf.relative_path, '\', '/')) LIKE ?1)
            ORDER BY mf.modified_at DESC, mf.relative_path ASC
            "#,
            mount_mime_cond
        );
        if let Ok(mut stmt) = core_conn.prepare(&mount_sql) {
            if let Ok(rows) = stmt.query_map(rusqlite::params![path_filter_sql_like], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, i64>(7)?,
                    r.get::<_, i64>(8)?,
                ))
            }) {
                for row in rows.flatten() {
                    if existing_card_hashes.contains(&row.0) || is_noisy_media_path(&row.5) {
                        continue;
                    }
                    mounted_media_candidates.push(row);
                    if mounted_media_candidates.len() >= batch_size {
                        break;
                    }
                }
            }
        };
    }

    let doc_hashes: Vec<String> = raw_docs.iter().map(|r| r.0.clone()).collect();
    let meta_map = lookup_file_meta_map(state, &doc_hashes);

    let mut items = Vec::new();
    let doc_quota = if media_type == "all" && (want_images || want_videos) {
        (batch_size / 2).max(1)
    } else {
        batch_size
    };

    for (file_hash, title, format, preview, char_count) in raw_docs {
        let (path, size_bytes, modified_at) = meta_map
            .get(&file_hash)
            .cloned()
            .unwrap_or_else(|| (String::new(), 0, 0));

        if let Some(ref prefix) = dir_prefix {
            if path.is_empty() || !path_matches_prefix(&path, prefix) {
                continue;
            }
        }
        if let Some(ref kw) = path_filter {
            let norm = path.replace('\\', "/").to_lowercase();
            if path.is_empty() || !norm.contains(kw) {
                continue;
            }
        }

        items.push(json!({
            "file_hash": file_hash,
            "media_type": "doc",
            "title": title,
            "format": format,
            "char_count": char_count,
            "path": path,
            "size_bytes": size_bytes,
            "modified_at": modified_at,
            "modified_at_iso": format_timestamp_iso(modified_at),
            "preview": preview.chars().take(200).collect::<String>(),
        }));

        if items.len() >= doc_quota {
            break;
        }
    }

    // 轻量预聚类：先过滤噪音并自动配对 Live Photo（同目录同名 <=20MB 短视频）与 RAW+JPG，再按拍摄时间+同目录（<=10秒）或 dHash 视觉相似度（<=10）聚成候选连拍组
    let raw_filtered_media: Vec<(String, String, String, String, i64, i64, Option<i64>, Option<f64>, Option<f64>, Option<i64>)> = raw_media
        .into_iter()
        .filter(|(_, _, path, _, _, _, _, _, _, _)| {
            if is_noisy_media_path(path) {
                return false;
            }
            if let Some(ref prefix) = dir_prefix {
                if !path_matches_prefix(path, prefix) {
                    return false;
                }
            }
            true
        })
        .collect();

    let mut standard_photo_keys: std::collections::HashSet<(String, String)> =
        std::collections::HashSet::new();
    for (_, _, path, mime_type, _, _, _, _, _, _) in &raw_filtered_media {
        if mime_type.starts_with("image/") {
            let (dir, stem, ext) = extract_dir_and_stem(path);
            if !stem.is_empty() && is_standard_photo_ext(&ext) {
                standard_photo_keys.insert((dir, stem));
            }
        }
    }

    let mut paired_companions_map: HashMap<(String, String), Vec<Value>> = HashMap::new();
    let mut filtered_media: Vec<(String, String, String, String, i64, i64, Option<i64>, Option<f64>, Option<f64>, Option<i64>)> =
        Vec::with_capacity(raw_filtered_media.len());
    for mut item_tuple in raw_filtered_media {
        let (ref fh, ref fname, ref path, ref mime_type, size_bytes, _, _, _, _, ref mut dhash_opt) = item_tuple;
        let (dir, stem, ext) = extract_dir_and_stem(path);
        let key = (dir, stem);
        if standard_photo_keys.contains(&key) {
            if mime_type.starts_with("video/") && size_bytes <= 20_971_520 {
                paired_companions_map
                    .entry(key)
                    .or_default()
                    .push(json!({
                        "file_hash": fh,
                        "file_name": fname,
                        "kind": "live_photo_video",
                        "size_bytes": size_bytes,
                    }));
                continue;
            }
            if mime_type.starts_with("image/") && is_raw_photo_ext(&ext) {
                paired_companions_map
                    .entry(key)
                    .or_default()
                    .push(json!({
                        "file_hash": fh,
                        "file_name": fname,
                        "kind": "raw_companion",
                        "size_bytes": size_bytes,
                    }));
                continue;
            }
        }
        // 若尚无 dHash 且已有缩略图缓存，顺手计算 64-bit dHash 并懒回填
        if mime_type.starts_with("image/") && dhash_opt.is_none() {
            let thumb_p = state.thumbnails.get_thumbnail_path(fh);
            let hd_p = state.thumbnails.get_hd_thumbnail_path(fh);
            let src_p = if thumb_p.exists() {
                Some(thumb_p)
            } else if hd_p.exists() {
                Some(hd_p)
            } else {
                None
            };
            if let Some(p) = src_p {
                if let Some(dh) = mesh_core::compute_dhash_from_path(&p) {
                    *dhash_opt = Some(dh);
                    if let Ok(conn) = state.content_conn.try_lock() {
                        let _ = MeshDatabase::update_photo_dhash(&conn, fh, dh);
                    }
                }
            }
        }
        filtered_media.push(item_tuple);
    }

    let norm_ts_sec = |ts: i64| -> i64 {
        if ts > 1_000_000_000_000 { ts / 1000 } else { ts }
    };
    let norm_parent_dir = |p: &str| -> String {
        std::path::Path::new(p)
            .parent()
            .map(|d| d.to_string_lossy().replace('\\', "/").to_lowercase())
            .unwrap_or_default()
    };

    let mut media_clusters: Vec<Vec<usize>> = Vec::new();
    for (idx, (_, _, path, mime_type, _, modified_at, taken_at, _, _, cur_dhash)) in filtered_media.iter().enumerate() {
        let is_image = !mime_type.starts_with("video/");
        let cur_ts = norm_ts_sec(taken_at.unwrap_or(*modified_at));
        let cur_dir = norm_parent_dir(path);

        let join_prev = if is_image {
            if let Some(last_cluster) = media_clusters.last() {
                if let Some(&prev_idx) = last_cluster.last() {
                    let (_, _, prev_path, prev_mime, _, prev_mod, prev_taken, _, _, prev_dhash) = &filtered_media[prev_idx];
                    if !prev_mime.starts_with("video/") {
                        let prev_ts = norm_ts_sec(prev_taken.unwrap_or(*prev_mod));
                        let prev_dir = norm_parent_dir(prev_path);
                        let time_close = (prev_ts - cur_ts).abs() <= 10;
                        let visual_close = match (prev_dhash, cur_dhash) {
                            (Some(d1), Some(d2)) => mesh_core::dhash_hamming_distance(*d1, *d2) <= 10,
                            _ => false,
                        };
                        cur_dir == prev_dir && (time_close || visual_close)
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            false
        };

        if join_prev {
            if let Some(last_cluster) = media_clusters.last_mut() {
                last_cluster.push(idx);
            }
        } else {
            media_clusters.push(vec![idx]);
        }
    }

    let soft_cap = (batch_size + 8).min(38);
    let mut candidate_groups_json: Vec<Value> = Vec::new();
    let mut cand_seq = 0usize;

    for cluster in media_clusters {
        if items.len() >= batch_size {
            break;
        }
        if cluster.len() > 1 && items.len() + cluster.len() > soft_cap && !items.is_empty() {
            // 避免拆散候选连拍组：留待下一批整组下发
            break;
        }

        let cand_group_id = if cluster.len() >= 2 {
            cand_seq += 1;
            let gid = format!("cand_{}", cand_seq);
            let mut min_ts = i64::MAX;
            let mut max_ts = i64::MIN;
            let mut member_hashes: Vec<String> = Vec::with_capacity(cluster.len());
            for &idx in &cluster {
                let (fh, _, _, _, _, mod_at, taken_at, _, _, _) = &filtered_media[idx];
                let ts = norm_ts_sec(taken_at.unwrap_or(*mod_at));
                min_ts = min_ts.min(ts);
                max_ts = max_ts.max(ts);
                member_hashes.push(fh.clone());
            }
            candidate_groups_json.push(json!({
                "candidate_group_id": gid,
                "count": cluster.len(),
                "time_span_secs": (max_ts - min_ts).max(0),
                "member_hashes": member_hashes,
            }));
            Some(gid)
        } else {
            None
        };

        for idx in cluster {
            let (file_hash, file_name, path, mime_type, size_bytes, modified_at, taken_at, lat_opt, lon_opt, _) =
                &filtered_media[idx];
            let mtype = if mime_type.starts_with("video/") { "video" } else { "image" };
            let taken_at_display = mesh_core::resolve_real_taken_date(
                std::path::Path::new(path),
                *taken_at,
                *modified_at,
            );
            let location_hint = match (lat_opt, lon_opt) {
                (Some(lat), Some(lon)) => mesh_core::resolve_offline_location_hint(*lat, *lon),
                _ => None,
            };
            let mut item_obj = json!({
                "file_hash": file_hash,
                "media_type": mtype,
                "title": file_name,
                "format": mtype,
                "mime_type": mime_type,
                "path": path,
                "size_bytes": size_bytes,
                "modified_at": modified_at,
                "modified_at_iso": format_timestamp_iso(*modified_at),
                "taken_at": taken_at,
                "taken_at_display": taken_at_display,
            });
            if let (Some(ref loc), Some(obj)) = (&location_hint, item_obj.as_object_mut()) {
                obj.insert("location_hint".to_string(), json!(loc));
            }
            if let (Some(ref gid), Some(obj)) = (&cand_group_id, item_obj.as_object_mut()) {
                obj.insert("candidate_group_id".to_string(), json!(gid));
            }
            if mtype == "image" {
                let (dir, stem, _) = extract_dir_and_stem(path);
                if let Some(companions) = paired_companions_map.get(&(dir, stem)) {
                    if let Some(obj) = item_obj.as_object_mut() {
                        obj.insert("paired_companions".to_string(), json!(companions));
                    }
                }
            }
            items.push(item_obj);
        }
    }

    for (vhash, mid, mname, proto, file_name, rel_path, mime_type, size_bytes, modified_at) in mounted_media_candidates {
        if items.len() >= batch_size {
            break;
        }
        if is_noisy_media_path(&rel_path) {
            continue;
        }
        let mtype = if mime_type.starts_with("video/") { "video" } else { "image" };
        let taken_at_display = mesh_core::resolve_real_taken_date(
            std::path::Path::new(&rel_path),
            None,
            modified_at,
        );
        items.push(json!({
            "file_hash": vhash,
            "source": "mount",
            "mount_id": mid,
            "mount_name": mname,
            "protocol": proto,
            "media_type": mtype,
            "title": file_name,
            "format": mtype,
            "mime_type": mime_type,
            "path": rel_path,
            "size_bytes": size_bytes,
            "modified_at": modified_at,
            "modified_at_iso": format_timestamp_iso(modified_at),
            "taken_at_display": taken_at_display,
        }));
    }

    let percent = if total_indexed > 0 {
        ((organized_count as f64 / total_indexed as f64) * 1000.0).round() / 10.0
    } else {
        100.0
    };

    let topics_json: Vec<Value> = existing_topics
        .into_iter()
        .take(50)
        .map(|t| {
            json!({
                "topic_id": t.topic_id,
                "name": t.name,
                "category": t.category,
                "doc_count": t.doc_count,
            })
        })
        .collect();

    let has_more = match media_type.as_str() {
        "image" => images_remaining as usize > items.len(),
        "video" => videos_remaining as usize > items.len(),
        "media" => (images_remaining + videos_remaining) as usize > items.len(),
        "all" => (remaining_count + images_remaining + videos_remaining) as usize > items.len(),
        _ => remaining_count as usize > items.len(),
    };

    Ok(json!({
        "media_type": media_type,
        "progress": {
            "total_indexed": total_indexed,
            "organized_count": organized_count,
            "deep_cards_count": (organized_count - skipped_count).max(0),
            "skipped_count": skipped_count,
            "remaining_count": remaining_count,
            "percent": percent,
            "images_remaining": images_remaining,
            "videos_remaining": videos_remaining,
        },
        "existing_topics": topics_json,
        "candidate_groups": candidate_groups_json,
        "batch_size": items.len(),
        "has_more": has_more,
        "items": items,
    }))
}

/// 按需为图片/视频准备 AI 可直接读取的标准 .jpg/.png 轻量视觉文件（不污染 CoverFlow 缩略图目录）
async fn tool_prepare_media_visual(state: Arc<DaemonState>, args: &Value) -> Result<Value, String> {
    let return_base64 = args
        .get("return_base64")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let with_grid = args
        .get("with_grid")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let session_id = args
        .get("session_id")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let plugin_id = args
        .get("plugin_id")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let file_hash_opt = args
        .get("file_hash")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    // 批量拼图对比模式（Contact Sheet）：传入 2~9 个 file_hashes，服务端拼出带 01..0N 角标的单张对比图
    if let Some(raw_arr) = args.get("file_hashes").and_then(|v| v.as_array()) {
        let mut target_hashes: Vec<String> = Vec::new();
        for v in raw_arr {
            if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                if !target_hashes.iter().any(|x| x == s) {
                    target_hashes.push(s.to_string());
                    if target_hashes.len() >= 9 {
                        break;
                    }
                }
            }
        }
        if target_hashes.len() >= 2 {
            let records: Vec<(String, String, String, String, i64, i64, Option<i64>, Option<u32>, Option<u32>, Option<PathBuf>)> = {
                let conn = state.content_read_conn.lock().unwrap();
                let mut out = Vec::with_capacity(target_hashes.len());
                for fh in &target_hashes {
                    if let Ok(row) = conn.query_row(
                        r#"
                        SELECT f.file_path, f.file_name, f.mime_type, f.file_size, f.modified_at, pm.taken_at, pm.width, pm.height
                        FROM files f
                        LEFT JOIN photo_metadata pm ON pm.file_hash = f.file_hash
                        WHERE f.file_hash = ?1 AND f.mime_type LIKE 'image/%'
                        LIMIT 1
                        "#,
                        rusqlite::params![fh],
                        |r| {
                            Ok((
                                fh.clone(),
                                r.get::<_, String>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, String>(2)?,
                                r.get::<_, i64>(3)?,
                                r.get::<_, i64>(4)?,
                                r.get::<_, Option<i64>>(5)?,
                                r.get::<_, Option<u32>>(6)?,
                                r.get::<_, Option<u32>>(7)?,
                            ))
                        },
                    ) {
                        let hd_path = state.thumbnails.get_hd_thumbnail_path(fh);
                        let hd_opt = if hd_path.exists() { Some(hd_path) } else { None };
                        out.push((
                            row.0, row.1, row.2, row.3, row.4, row.5, row.6, row.7, row.8, hd_opt,
                        ));
                    }
                }
                out
            };

            if records.len() < 2 {
                return Err("批量拼图对比至少需要 2 张有效的本地图片（file_hashes）".to_string());
            }

            let cache_key: String = records
                .iter()
                .map(|r| &r.0[..r.0.len().min(6)])
                .collect::<Vec<_>>()
                .join("_");

            let (sheet, slots_json) = tokio::task::spawn_blocking(move || -> Result<_, String> {
                let mut prep_inputs: Vec<(PathBuf, u8)> = Vec::with_capacity(records.len());
                let mut slots: Vec<Value> = Vec::with_capacity(records.len());
                for (idx, (fh, fpath, fname, mime_type, size_bytes, modified_at, taken_at, w, h, hd_opt)) in
                    records.into_iter().enumerate()
                {
                    let slot_num = (idx + 1) as u8;
                    let p = PathBuf::from(&fpath);
                    let prep = mesh_core::prepare_image_visual(
                        &p,
                        &fh,
                        &mime_type,
                        hd_opt.as_deref(),
                        modified_at,
                    )
                    .map_err(|e| format!("准备成员图 {} 失败: {}", fname, e))?;
                    let taken_display =
                        mesh_core::resolve_real_taken_date(&p, taken_at, modified_at);
                    slots.push(json!({
                        "slot": slot_num,
                        "badge": format!("{:02}", slot_num),
                        "file_hash": fh,
                        "file_name": fname,
                        "size_bytes": size_bytes,
                        "width": w.unwrap_or(prep.width),
                        "height": h.unwrap_or(prep.height),
                        "taken_at": taken_at,
                        "taken_at_display": taken_display,
                    }));
                    prep_inputs.push((prep.visual_path, slot_num));
                }
                let sheet = mesh_core::prepare_contact_sheet(&prep_inputs, &cache_key)
                    .map_err(|e| format!("生成拼图对比卡失败: {}", e))?;
                Ok((sheet, slots))
            })
            .await
            .map_err(|e| format!("拼图任务失败: {}", e))??;

            let mut out = json!({
                "mode": "contact_sheet",
                "grid_layout": sheet.grid_layout,
                "slot_count": sheet.slot_count,
                "visual_path": sheet.visual_path.to_string_lossy().to_string(),
                "width": sheet.width,
                "height": sheet.height,
                "slots": slots_json,
                "hint": "拼图每格左上角编号 01..0N 对应 slots 顺序；同屏比对选出唯一最佳帧后，调用 lanmesh_submit_organize_result 对最佳帧写完整描述并附带 burst_alternates 即可完成归组。",
            });
            if return_base64 {
                if let Ok(bytes) = std::fs::read(&sheet.visual_path) {
                    use base64::Engine;
                    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
                    if let Some(obj) = out.as_object_mut() {
                        obj.insert("visual_base64".to_string(), json!(b64));
                    }
                }
            }
            return Ok(out);
        }
    }

    // 优先支持通过 session_id / plugin_id 直接读取当前已打开的插件窗口图片
    if session_id.is_some() || plugin_id.is_some() || file_hash_opt.is_none() {
        let sessions = state
            .plugin_manager
            .get_active_hosted_sessions(plugin_id)
            .await;
        let matched = if let Some(sid) = session_id {
            sessions
                .into_iter()
                .find(|s| s.get("session_id").and_then(|v| v.as_str()) == Some(sid))
        } else {
            sessions
                .into_iter()
                .find(|s| s.get("has_image").and_then(|v| v.as_bool()).unwrap_or(false))
        };
        if let Some(sess_fp) = matched
            .and_then(|s| s.get("file_path").and_then(|v| v.as_str()).map(|p| p.trim().to_string()))
            .filter(|p| !p.is_empty())
        {
            if sess_fp.contains("..") {
                return Err("安全策略拦截：活跃窗口文件路径包含非法上级目录引用 (..)".to_string());
            }
            let path = PathBuf::from(&sess_fp);
            if !path.is_file() {
                return Err(format!("活跃窗口图片文件不存在: {}", sess_fp));
            }
            let fname = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("active_image.jpg")
                .to_string();
            let modified_at = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            let cache_key = format!(
                "active_{}_{}",
                session_id.unwrap_or("latest"),
                modified_at
            );
            let path_clone = path.clone();
            let cache_clone = cache_key.clone();
            let prep = tokio::task::spawn_blocking(move || {
                mesh_core::prepare_image_visual(&path_clone, &cache_clone, "image/jpeg", None, modified_at)
            })
            .await
            .map_err(|e| format!("视觉预处理线程异常: {}", e))?
            .map_err(|e| format!("生成活跃窗口视觉预览失败: {}", e))?;

            let mut final_visual_path = prep.visual_path.clone();
            if with_grid {
                let src_for_grid = prep.visual_path.clone();
                let stem = src_for_grid
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("active");
                let grid_dst = src_for_grid.with_file_name(format!("{}_grid.jpg", stem));
                let dst_clone = grid_dst.clone();
                tokio::task::spawn_blocking(move || {
                    mesh_core::overlay_composition_grid_on_image(&src_for_grid, &dst_clone)
                })
                .await
                .map_err(|e| format!("构图网格线程异常: {}", e))?
                .map_err(|e| format!("叠加构图网格失败: {}", e))?;
                final_visual_path = grid_dst;
            }

            let mut out = json!({
                "ok": true,
                "file_name": fname,
                "file_path": sess_fp,
                "visual_path": final_visual_path,
                "media_type": "image",
                "width": prep.width,
                "height": prep.height,
                "with_grid": with_grid,
                "taken_at_display": prep.taken_at_display,
            });
            if return_base64 {
                if let Ok(bytes) = std::fs::read(&final_visual_path) {
                    use base64::Engine;
                    if let Some(obj) = out.as_object_mut() {
                        obj.insert("visual_base64".to_string(), json!(base64::engine::general_purpose::STANDARD.encode(bytes)));
                    }
                }
            }
            return Ok(out);
        } else if file_hash_opt.is_none() {
            return Err("请提供 file_hash，或先在蓝脉插件窗口中打开一张图片并传入 session_id / plugin_id".to_string());
        }
    }

    let file_hash = file_hash_opt.unwrap();

    let local_file_opt: Option<(String, String, String, i64)> = {
        let conn = state.content_read_conn.lock().unwrap();
        conn.query_row(
            "SELECT file_path, file_name, mime_type, modified_at FROM files WHERE file_hash = ?1 ORDER BY modified_at DESC LIMIT 1",
            rusqlite::params![&file_hash],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .ok()
    };

    // Phase A.5：若本地 files 未命中，尝试从远程挂载 mounted_files（WebDAV / 百度网盘 / 阿里云盘）按分级策略获取轻量视觉文件
    let (file_name, source_path_display, prepared) = if let Some((file_path, fname, mime_type, modified_at)) = local_file_opt {
        let valid_path = validate_shared_path(&state, &file_path)?;
        if !valid_path.is_file() {
            return Err(format!("源文件不存在或不可读取: {}", file_path));
        }

        let is_video = mime_type.starts_with("video/");
        let is_image = mime_type.starts_with("image/")
            || mesh_core::psd_helper::is_psd_file(&valid_path, Some(&mime_type));
        if !is_video && !is_image {
            return Err(format!("文件 '{}' 不是图片或视频 (mime={})", fname, mime_type));
        }

        let existing_hd_path = state.thumbnails.get_hd_thumbnail_path(&file_hash);
        let fhash_clone = file_hash.clone();
        let mime_clone = mime_type.clone();
        let path_clone = valid_path.clone();

        let prep = tokio::task::spawn_blocking(move || {
            if is_video {
                mesh_core::prepare_video_storyboard(&path_clone, &fhash_clone, modified_at)
            } else {
                let hd_opt = if existing_hd_path.exists() {
                    Some(existing_hd_path.as_path())
                } else {
                    None
                };
                mesh_core::prepare_image_visual(
                    &path_clone,
                    &fhash_clone,
                    &mime_clone,
                    hd_opt,
                    modified_at,
                )
            }
        })
        .await
        .map_err(|e| format!("视觉预处理线程异常: {}", e))?
        .map_err(|e| format!("生成视觉预览失败: {}", e))?;

        (fname, valid_path.to_string_lossy().to_string(), prep)
    } else {
        let mounted = {
            let conn = state.read_conn.lock().unwrap();
            MeshDatabase::get_mounted_file_by_vhash(&conn, &file_hash).ok().flatten()
        }
        .ok_or_else(|| format!("未在本地或远程挂载索引库中找到对应图片或视频 (file_hash={})", file_hash))?;

        let mount = {
            let conn = state.read_conn.lock().unwrap();
            MeshDatabase::get_storage_mount(&conn, &mounted.mount_id).ok().flatten()
        }
        .ok_or_else(|| format!("未找到远程挂载配置: {}", mounted.mount_id))?;

        if !mount.is_enabled || !mount.allow_mcp_read {
            return Err(format!(
                "远程挂载 '{}' 未开启 MCP 读取权限，请在 LanMesh「设置 -> 索引与搜索」中开启后再试。",
                mount.name
            ));
        }

        let is_video = mounted.mime_type.starts_with("video/");
        let norm_rel = mesh_core::normalize_mounted_path(&mounted.relative_path);
        let thumb_dir = state.thumbnails.get_thumb_dir();
        let existing_mount_thumb = thumb_dir.join(format!("{}.webp", mounted.virtual_hash));

        let prep = if mount.protocol == "webdav" {
            let provider = mesh_core::WebDavProvider::new(
                mount.mount_id.clone(),
                mount.endpoint_url.clone(),
                mount.root_path.clone(),
                mount.username.as_deref(),
                mount.password.as_deref(),
                &mount.bind_interface,
            )
            .map_err(|e| format!("初始化 WebDAV 失败: {}", e))?;

            if is_video {
                let video_url = provider.build_full_url(&norm_rel);
                let auth_header = provider.auth_header().map(|s| s.to_string());
                let vh = mounted.virtual_hash.clone();
                let rel_clone = norm_rel.clone();
                let mtime = mounted.modified_at;
                tokio::task::spawn_blocking(move || {
                    mesh_core::prepare_remote_video_storyboard(
                        &video_url,
                        auth_header.as_deref(),
                        &vh,
                        &rel_clone,
                        mtime,
                        None, // WebDAV 局域网 NAS 走完整 5 档自适应故事板
                    )
                })
                .await
                .map_err(|e| format!("远程视频抽帧线程异常: {}", e))?
                .map_err(|e| format!("WebDAV 视频抽帧失败: {}", e))?
            } else if existing_mount_thumb.exists() {
                let bytes = tokio::fs::read(&existing_mount_thumb)
                    .await
                    .map_err(|e| format!("读取挂载缩略图失败: {}", e))?;
                mesh_core::prepare_image_visual_from_bytes(
                    &bytes,
                    &mounted.virtual_hash,
                    &norm_rel,
                    mounted.modified_at,
                )
                .map_err(|e| format!("转换挂载图片失败: {}", e))?
            } else {
                use mesh_core::StorageProvider;
                let max_bytes = (mounted.file_size as usize).min(15 * 1024 * 1024);
                let bytes = provider
                    .read_range(&norm_rel, 0, max_bytes)
                    .await
                    .map_err(|e| format!("读取 WebDAV 图片失败: {}", e))?;
                mesh_core::prepare_image_visual_from_bytes(
                    &bytes,
                    &mounted.virtual_hash,
                    &norm_rel,
                    mounted.modified_at,
                )
                .map_err(|e| format!("处理 WebDAV 图片失败: {}", e))?
            }
        } else {
            // 百度网盘 / 阿里云盘：防限速风控策略——优先复用本地已缓存的云端封面/缩略图，避免高频 Range 并发抽帧
            if existing_mount_thumb.exists() {
                let bytes = tokio::fs::read(&existing_mount_thumb)
                    .await
                    .map_err(|e| format!("读取网盘本地缓存缩略图失败: {}", e))?;
                let mut p = mesh_core::prepare_image_visual_from_bytes(
                    &bytes,
                    &mounted.virtual_hash,
                    &norm_rel,
                    mounted.modified_at,
                )
                .map_err(|e| format!("转换网盘封面失败: {}", e))?;
                if is_video {
                    p.media_type = "video".to_string();
                }
                p
            } else {
                return Err(format!(
                    "网盘文件 '{}'（协议：{}）尚未缓存本地封面图。为避免触发公网网盘风控限速，请先在 LanMesh 中浏览一次该目录生成云端缩略图后再试。",
                    mounted.file_name, mount.protocol
                ));
            }
        };

        (
            mounted.file_name,
            format!("{}://{}", mount.protocol, mounted.relative_path),
            prep,
        )
    };

    // Phase B：按需零开销人脸识别（仅当 registered_faces 非空时才懒加载 FaceEngine）
    let state_for_face = state.clone();
    let visual_for_face = prepared.visual_path.clone();
    let matched_persons = tokio::task::spawn_blocking(move || {
        run_face_match_on_image(&state_for_face, &visual_for_face)
    })
    .await
    .unwrap_or_default();

    let mut prepared = prepared;
    if with_grid && prepared.media_type == "image" {
        let src_for_grid = prepared.visual_path.clone();
        let stem = src_for_grid
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("visual");
        let grid_dst = src_for_grid.with_file_name(format!("{}_grid.jpg", stem));
        let dst_clone = grid_dst.clone();
        tokio::task::spawn_blocking(move || {
            mesh_core::overlay_composition_grid_on_image(&src_for_grid, &dst_clone)
        })
        .await
        .map_err(|e| format!("构图网格线程异常: {}", e))?
        .map_err(|e| format!("叠加构图网格失败: {}", e))?;
        prepared.visual_path = grid_dst;
    }

    let person_note = if !matched_persons.is_empty() {
        format!(
            "【已识别重点人物：{}】请在画面描述中直接使用真实姓名作为主语，并将姓名写入 entities 标签。",
            matched_persons.join("、")
        )
    } else {
        String::new()
    };

    let base_hint = if prepared.media_type == "video" {
        if prepared.frame_count <= 1 {
            "这是一段 10 秒以内短视频的关键画面，请结合画面主体、动作场景与文件路径概括核心内容。"
        } else {
            "这是一份按时间先后顺序（从左到右、从上到下）抽取的连续关键帧故事板。请串联时间线连贯概括完整事件脉络、场景切换与核心内容，切勿逐张机械列举“图1…图2…”。"
        }
    } else {
        "请用清晰自然的中文描述画面主体、人物/物体、场景环境以及图中可见的重要文字信息。"
    };
    let reading_hint = if person_note.is_empty() {
        base_hint.to_string()
    } else {
        format!("{} {}", person_note, base_hint)
    };

    let mut result = json!({
        "file_hash": file_hash,
        "file_name": file_name,
        "source_path": source_path_display,
        "visual_path": prepared.visual_path.to_string_lossy().to_string(),
        "media_type": prepared.media_type,
        "width": prepared.width,
        "height": prepared.height,
        "duration_secs": prepared.duration_secs,
        "frame_count": prepared.frame_count,
        "grid": prepared.grid,
        "timestamps": prepared.timestamps,
        "taken_at_display": prepared.taken_at_display,
        "matched_persons": matched_persons,
        "transcript_excerpt": Value::Null,
        "reading_hint": reading_hint,
    });

    if return_base64 {
        if let Ok(bytes) = std::fs::read(&prepared.visual_path) {
            use base64::Engine;
            let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
            if let Some(obj) = result.as_object_mut() {
                obj.insert("visual_base64".to_string(), json!(encoded));
            }
        }
    }

    Ok(result)
}

/// 强 Schema 收作业：原子事务落库知识卡片、全媒体全文索引、主题归属、SAG 超边与全局简报
fn tool_submit_organize_result(state: Arc<DaemonState>, args: &Value) -> Result<Value, String> {
    let items = args
        .get("items")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "缺少必需参数 items（必须为数组）".to_string())?;
    let model_used = args
        .get("model_used")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "workbuddy".to_string());
    let digest_summary = args
        .get("digest_summary")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let now_sec = chrono::Utc::now().timestamp();
    let now_ms = chrono::Utc::now().timestamp_millis();

    let mut saved_cards = 0usize;
    let mut skipped_count = 0usize;
    let mut burst_groups_committed = 0usize;
    let mut burst_alternates_expanded = 0usize;
    let mut paired_companions_archived = 0usize;
    let mut touched_topics: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut hyperedges_updated = 0usize;

    // 预扫描平铺提交的备选帧（burst_primary_hash），统一归并到对应代表卡事务中处理
    let mut flat_alts_by_primary: HashMap<String, Vec<(String, Option<String>)>> = HashMap::new();
    let mut flat_alt_hashes: std::collections::HashSet<String> = std::collections::HashSet::new();
    for item in items {
        let Some(fh) = item
            .get("file_hash")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let action = item
            .get("action")
            .and_then(|v| v.as_str())
            .unwrap_or("card")
            .trim()
            .to_lowercase();
        if action == "skip" {
            continue;
        }
        if let Some(ph) = item
            .get("burst_primary_hash")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != fh)
        {
            let diff_note = item
                .get("diff_note")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            flat_alts_by_primary
                .entry(ph.to_string())
                .or_default()
                .push((fh.to_string(), diff_note));
            flat_alt_hashes.insert(fh.to_string());
        }
    }

    let remaining_count: i64 = {
        let mut conn = mesh_core::lock_conn_safe(&state.content_conn);
        let tx = conn
            .transaction()
            .map_err(|e| format!("开启事务失败: {}", e))?;

        let lookup_media_sort_meta = |tx: &rusqlite::Transaction<'_>, fh: &str| -> (Option<i64>, String) {
            let taken_at: Option<i64> = tx
                .query_row(
                    "SELECT taken_at FROM photo_metadata WHERE file_hash = ?1",
                    rusqlite::params![fh],
                    |r| r.get(0),
                )
                .ok()
                .flatten();
            let file_name: String = tx
                .query_row(
                    "SELECT file_name FROM files WHERE file_hash = ?1 LIMIT 1",
                    rusqlite::params![fh],
                    |r| r.get(0),
                )
                .unwrap_or_default();
            (taken_at, file_name)
        };

        let persist_card_and_index = |tx: &rusqlite::Transaction<'_>,
                                      fh: &str,
                                      card_title: &str,
                                      summary: &str,
                                      key_takeaways: &[String],
                                      final_entities: &[String],
                                      base_entities: &[String],
                                      triage_intent: Option<&str>,
                                      media_type_hint: Option<&str>,
                                      taken_str: &str,
                                      burst_primary_ref: Option<&str>,
                                      diff_note: Option<&str>,
                                      topic_id_opt: Option<&str>,
                                      topic_name_opt: Option<&str>,
                                      topic_category: &str,
                                      topic_summary_opt: Option<&str>,
                                      touched_topics: &mut std::collections::HashSet<String>,
                                      hyperedges_updated: &mut usize|
         -> Result<(), String> {
            let card = KbDocumentCardDto {
                file_hash: fh.to_string(),
                title: card_title.to_string(),
                executive_summary: summary.to_string(),
                key_takeaways: key_takeaways.to_vec(),
                entities: final_entities.to_vec(),
                triage_intent: triage_intent.map(str::to_string),
                reading_level: "deep".to_string(),
                model_used: Some(model_used.clone()),
                created_at: now_sec,
                updated_at: now_sec,
            };
            MeshDatabase::upsert_document_card(tx, &card)
                .map_err(|e| format!("写入知识卡片失败: {}", e))?;

            let exists_in_kb: bool = tx
                .query_row(
                    "SELECT 1 FROM kb_document_contents WHERE file_hash = ?1 LIMIT 1",
                    rusqlite::params![fh],
                    |_| Ok(true),
                )
                .unwrap_or(false);
            let file_info: Option<(String, String)> = tx
                .query_row(
                    "SELECT file_path, mime_type FROM files WHERE file_hash = ?1 LIMIT 1",
                    rusqlite::params![fh],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .ok();
            let inferred_fmt = media_type_hint
                .map(|s| s.trim().to_lowercase())
                .filter(|s| matches!(s.as_str(), "image" | "video" | "doc"))
                .unwrap_or_else(|| {
                    if let Some((_, ref mime)) = file_info {
                        if mime.starts_with("video/") {
                            "video".to_string()
                        } else if mime.starts_with("image/") {
                            "image".to_string()
                        } else {
                            "media".to_string()
                        }
                    } else {
                        "media".to_string()
                    }
                });

            let is_media_fmt = inferred_fmt == "image" || inferred_fmt == "video";
            if !exists_in_kb || is_media_fmt {
                let mut md = format!("# {}\n\n", card_title);
                md.push_str(&format!(
                    "- 类型：{}\n",
                    if inferred_fmt == "video" {
                        "视频"
                    } else if inferred_fmt == "image" {
                        "图片"
                    } else {
                        "文件"
                    }
                ));
                if !taken_str.is_empty() {
                    md.push_str(&format!("- 拍摄/记录时间：{}\n", taken_str));
                }
                if let Some((ref fpath, _)) = file_info {
                    md.push_str(&format!("- 路径：{}\n", fpath));
                }
                if let Some(pref) = burst_primary_ref {
                    let primary_display: String = tx
                        .query_row(
                            "SELECT title FROM kb_document_cards WHERE file_hash = ?1 LIMIT 1",
                            rusqlite::params![pref],
                            |r| r.get::<_, String>(0),
                        )
                        .ok()
                        .or_else(|| {
                            tx.query_row(
                                "SELECT title FROM kb_document_contents WHERE file_hash = ?1 LIMIT 1",
                                rusqlite::params![pref],
                                |r| r.get::<_, String>(0),
                            )
                            .ok()
                        })
                        .or_else(|| {
                            tx.query_row(
                                "SELECT file_name FROM files WHERE file_hash = ?1 LIMIT 1",
                                rusqlite::params![pref],
                                |r| r.get::<_, String>(0),
                            )
                            .ok()
                        })
                        .unwrap_or_else(|| pref.to_string());
                    md.push_str(&format!("- 所属代表卡：{}\n", primary_display));
                }
                if let Some(note) = diff_note {
                    md.push_str(&format!("- 备选差异：{}\n", note));
                }
                if !final_entities.is_empty() {
                    md.push_str(&format!("- 标签：{}\n", final_entities.join("、")));
                }
                md.push_str(&format!("\n## 内容总结\n{}\n", summary));
                if !key_takeaways.is_empty() {
                    md.push_str("\n## 关键要点\n");
                    for pt in key_takeaways {
                        md.push_str(&format!("- {}\n", pt));
                    }
                }
                let tags_str = final_entities.join(" ");
                let preview: String = summary.chars().take(200).collect();
                let char_count = md.chars().count();
                let fts_content = mesh_core::db_kb::build_kb_fts_content(card_title, &md, &tags_str);
                let chunks = mesh_core::db_kb::prepare_kb_chunks_for_fts(card_title, &md);
                let _ = MeshDatabase::upsert_kb_document_with_fts(
                    tx,
                    fh,
                    card_title,
                    &inferred_fmt,
                    &md,
                    &preview,
                    char_count,
                    char_count,
                    &tags_str,
                    &fts_content,
                );
                let _ = MeshDatabase::upsert_kb_chunks(tx, fh, card_title, &chunks);
            }

            if topic_name_opt.is_some() || topic_id_opt.is_some() {
                let resolved_name = topic_name_opt
                    .map(str::to_string)
                    .unwrap_or_else(|| topic_id_opt.unwrap_or_default().to_string());
                let resolved_id = topic_id_opt
                    .map(str::to_string)
                    .unwrap_or_else(|| make_stable_topic_id(&resolved_name));
                let topic_summary = topic_summary_opt
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("围绕「{}」归档的相关文档集合", resolved_name));

                MeshDatabase::add_document_to_topic(tx, &resolved_id, fh, 1.0)
                    .map_err(|e| format!("关联文档到主题失败: {}", e))?;
                let doc_count: i64 = tx
                    .query_row(
                        "SELECT COUNT(*) FROM kb_topic_members WHERE topic_id = ?1",
                        rusqlite::params![&resolved_id],
                        |r| r.get(0),
                    )
                    .unwrap_or(1);
                MeshDatabase::upsert_topic(
                    tx,
                    &resolved_id,
                    &resolved_name,
                    topic_category,
                    &topic_summary,
                    "folder",
                    doc_count as usize,
                )
                .map_err(|e| format!("更新主题失败: {}", e))?;
                touched_topics.insert(resolved_id);
            }

            for entity in base_entities.iter().take(12) {
                let edge_id = format!("entity:{}", entity);
                let existing_json: Option<String> = tx
                    .query_row(
                        "SELECT member_hashes_json FROM kb_hyperedges WHERE edge_id = ?1",
                        rusqlite::params![&edge_id],
                        |r| r.get(0),
                    )
                    .ok();
                let mut members: Vec<String> = existing_json
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default();
                if !members.iter().any(|m| m == fh) {
                    members.push(fh.to_string());
                    let _ = MeshDatabase::upsert_hyperedge(tx, "entity", entity, &members, None);
                    *hyperedges_updated += 1;
                }
            }
            Ok(())
        };

        let archive_paired_companions =
            |tx: &rusqlite::Transaction<'_>, primary_image_hash: &str, explicit_hashes: &[String]| -> usize {
                let mut comp_hashes: std::collections::HashSet<String> =
                    explicit_hashes.iter().cloned().collect();
                if let Ok((fpath, mime)) = tx.query_row(
                    "SELECT file_path, mime_type FROM files WHERE file_hash = ?1 LIMIT 1",
                    rusqlite::params![primary_image_hash],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                ) {
                    if mime.starts_with("image/") {
                        let (dir, stem, ext) = extract_dir_and_stem(&fpath);
                        if !stem.is_empty() && is_standard_photo_ext(&ext) {
                            if let Ok(mut stmt) = tx.prepare(
                                "SELECT f.file_hash, f.file_path, f.mime_type, f.file_size FROM files f WHERE NOT EXISTS (SELECT 1 FROM kb_document_cards k WHERE k.file_hash = f.file_hash) AND f.file_hash != ?1 AND LOWER(f.file_name) LIKE ?2",
                            ) {
                                let stem_like = format!("{}.%", stem);
                                if let Ok(rows) = stmt.query_map(rusqlite::params![primary_image_hash, stem_like], |r| {
                                    Ok((
                                        r.get::<_, String>(0)?,
                                        r.get::<_, String>(1)?,
                                        r.get::<_, String>(2)?,
                                        r.get::<_, i64>(3)?,
                                    ))
                                }) {
                                    for (ch, cp, cmime, csize) in rows.flatten() {
                                        let (cdir, cstem, cext) = extract_dir_and_stem(&cp);
                                        if cdir == dir && cstem == stem {
                                            let is_live = cmime.starts_with("video/") && csize <= 20_971_520;
                                            let is_raw = cmime.starts_with("image/") && is_raw_photo_ext(&cext);
                                            if is_live || is_raw {
                                                comp_hashes.insert(ch);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                let mut count = 0usize;
                for ch in comp_hashes {
                    let cname: String = tx
                        .query_row(
                            "SELECT file_name FROM files WHERE file_hash = ?1 LIMIT 1",
                            rusqlite::params![&ch],
                            |r| r.get(0),
                        )
                        .unwrap_or_else(|_| "配对伴生文件".to_string());
                    let skip_card = KbDocumentCardDto {
                        file_hash: ch,
                        title: cname,
                        executive_summary: format!("实况伴生视频/RAW配对文件，已随主图 {} 归档", primary_image_hash),
                        key_takeaways: Vec::new(),
                        entities: Vec::new(),
                        triage_intent: Some("paired_companion".to_string()),
                        reading_level: "skipped".to_string(),
                        model_used: Some(model_used.clone()),
                        created_at: now_sec,
                        updated_at: now_sec,
                    };
                    if MeshDatabase::upsert_document_card(tx, &skip_card).is_ok() {
                        count += 1;
                    }
                }
                count
            };

        for item in items {
            let Some(file_hash) = item
                .get("file_hash")
                .and_then(|v| v.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
            else {
                continue;
            };

            if flat_alt_hashes.contains(file_hash) {
                continue;
            }

            let action = item
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("card")
                .trim()
                .to_lowercase();

            // 若未传标题，尝试从 kb_document_contents 或 files 补齐原标题
            let db_title: String = tx
                .query_row(
                    "SELECT title FROM kb_document_contents WHERE file_hash = ?1",
                    rusqlite::params![file_hash],
                    |r| r.get(0),
                )
                .or_else(|_| {
                    tx.query_row(
                        "SELECT file_name FROM files WHERE file_hash = ?1 LIMIT 1",
                        rusqlite::params![file_hash],
                        |r| r.get(0),
                    )
                })
                .unwrap_or_else(|_| "未命名文档".to_string());

            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or(db_title);

            if action == "skip" {
                let skip_reason = item
                    .get("skip_reason")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "已判定为非核心临时文件".to_string());

                let card = KbDocumentCardDto {
                    file_hash: file_hash.to_string(),
                    title,
                    executive_summary: skip_reason,
                    key_takeaways: Vec::new(),
                    entities: Vec::new(),
                    triage_intent: Some("skip".to_string()),
                    reading_level: "skipped".to_string(),
                    model_used: Some(model_used.clone()),
                    created_at: now_sec,
                    updated_at: now_sec,
                };
                MeshDatabase::upsert_document_card(&tx, &card)
                    .map_err(|e| format!("写入跳过标记失败: {}", e))?;
                skipped_count += 1;
                continue;
            }

            // action == "card"
            let summary = item
                .get("summary")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "已完成结构化整理".to_string());

            let key_takeaways: Vec<String> = item
                .get("key_takeaways")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();

            let entities: Vec<String> = item
                .get("entities")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let base_entities = mesh_core::strip_burst_system_tags(&entities);

            let triage_intent = item
                .get("triage_intent")
                .and_then(|v| v.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty());
            let media_type_hint = item
                .get("media_type")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let taken_str = item
                .get("taken_at_display")
                .and_then(|v| v.as_str())
                .map(|s| s.trim())
                .unwrap_or("");
            let topic_name_opt = item
                .get("topic_name")
                .and_then(|v| v.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty());
            let topic_id_opt = item
                .get("topic_id")
                .and_then(|v| v.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty());
            let topic_category = item
                .get("topic_category")
                .and_then(|v| v.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .unwrap_or("综合资料");
            let topic_summary_opt = item
                .get("topic_summary")
                .and_then(|v| v.as_str())
                .map(|s| s.trim())
                .filter(|s| !s.is_empty());

            // 收集本代表卡名下的全部备选帧（内联 burst_alternates + 平铺 burst_primary_hash）
            let mut raw_alts: Vec<(String, Option<String>)> = Vec::new();
            let mut seen_alt: std::collections::HashSet<String> = std::collections::HashSet::new();
            seen_alt.insert(file_hash.to_string());

            if let Some(alt_arr) = item.get("burst_alternates").and_then(|v| v.as_array()) {
                for entry in alt_arr {
                    let (ah_opt, note_opt) = if let Some(s) = entry.as_str() {
                        (Some(s.trim().to_string()), None)
                    } else if let Some(obj) = entry.as_object() {
                        let ah = obj
                            .get("file_hash")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                        let note = obj
                            .get("diff_note")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                        (ah, note)
                    } else {
                        (None, None)
                    };
                    if let Some(ah) = ah_opt {
                        if seen_alt.insert(ah.clone()) {
                            raw_alts.push((ah, note_opt));
                        }
                    }
                }
            }
            if let Some(flat_list) = flat_alts_by_primary.remove(file_hash) {
                for (ah, note_opt) in flat_list {
                    if seen_alt.insert(ah.clone()) {
                        raw_alts.push((ah, note_opt));
                    }
                }
            }

            let explicit_companions: Vec<String> = item
                .get("paired_companion_hashes")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();

            if raw_alts.is_empty() {
                // 独立单张（L3）/ 文档：绝不带「精选 / 连拍代表 / 连拍备选」
                let clean_title = mesh_core::strip_alternate_title_suffix(&title);
                persist_card_and_index(
                    &tx,
                    file_hash,
                    &clean_title,
                    &summary,
                    &key_takeaways,
                    &base_entities,
                    &base_entities,
                    triage_intent,
                    media_type_hint,
                    taken_str,
                    None,
                    None,
                    topic_id_opt,
                    topic_name_opt,
                    topic_category,
                    topic_summary_opt,
                    &mut touched_topics,
                    &mut hyperedges_updated,
                )?;
                saved_cards += 1;
                paired_companions_archived += archive_paired_companions(&tx, file_hash, &explicit_companions);

                if let Some(rel_arr) = item.get("related_hashes").and_then(|v| v.as_array()) {
                    let mut rel_members: Vec<String> = vec![file_hash.to_string()];
                    for r in rel_arr {
                        if let Some(rh) = r.as_str().map(|s| s.trim()).filter(|s| !s.is_empty()) {
                            if !rel_members.iter().any(|m| m == rh) {
                                rel_members.push(rh.to_string());
                            }
                        }
                    }
                    if rel_members.len() > 1 {
                        let _ = MeshDatabase::upsert_hyperedge(
                            &tx,
                            "relation",
                            &clean_title,
                            &rel_members,
                            None,
                        );
                        hyperedges_updated += 1;
                    }
                }
            } else {
                // 连拍内容组（L1）：1 张「精选 / 连拍代表」+ N 张「（备选N）」
                let clean_primary_title = mesh_core::strip_alternate_title_suffix(&title);
                let (primary_taken_at, _) = lookup_media_sort_meta(&tx, file_hash);

                let mut alt_records: Vec<(String, Option<i64>, String, Option<String>)> = raw_alts
                    .into_iter()
                    .map(|(ah, note)| {
                        let (taken_at, fname) = lookup_media_sort_meta(&tx, &ah);
                        (ah, taken_at, fname, note)
                    })
                    .collect();
                alt_records.sort_by(|a, b| {
                    a.1.unwrap_or(i64::MAX)
                        .cmp(&b.1.unwrap_or(i64::MAX))
                        .then_with(|| a.2.cmp(&b.2))
                        .then_with(|| a.0.cmp(&b.0))
                });

                let alt_inputs: Vec<mesh_core::MediaGroupMemberInput> = alt_records
                    .iter()
                    .map(|(ah, taken_at, _, note)| mesh_core::MediaGroupMemberInput {
                        file_hash: ah.clone(),
                        taken_at: *taken_at,
                        hamming_dist: None,
                        diff_note: note.clone(),
                    })
                    .collect();

                MeshDatabase::upsert_media_group(
                    &tx,
                    None,
                    "burst",
                    file_hash,
                    primary_taken_at,
                    &alt_inputs,
                    "ai_confirmed",
                )
                .map_err(|e| format!("写入连拍内容组失败: {}", e))?;

                let primary_entities = mesh_core::derive_burst_entities(&base_entities, Some("primary"));
                persist_card_and_index(
                    &tx,
                    file_hash,
                    &clean_primary_title,
                    &summary,
                    &key_takeaways,
                    &primary_entities,
                    &base_entities,
                    triage_intent,
                    media_type_hint.or(Some("image")),
                    taken_str,
                    None,
                    None,
                    topic_id_opt,
                    topic_name_opt,
                    topic_category,
                    topic_summary_opt,
                    &mut touched_topics,
                    &mut hyperedges_updated,
                )?;
                saved_cards += 1;
                paired_companions_archived += archive_paired_companions(&tx, file_hash, &explicit_companions);

                let alt_entities = mesh_core::derive_burst_entities(&base_entities, Some("alternate"));
                let mut rel_members: Vec<String> = vec![file_hash.to_string()];

                for (idx, (ah, _, _, diff_note)) in alt_records.iter().enumerate() {
                    let alt_title = format!("{}（备选{}）", clean_primary_title, idx + 1);
                    persist_card_and_index(
                        &tx,
                        ah,
                        &alt_title,
                        &summary,
                        &key_takeaways,
                        &alt_entities,
                        &base_entities,
                        triage_intent,
                        media_type_hint.or(Some("image")),
                        taken_str,
                        Some(file_hash),
                        diff_note.as_deref(),
                        topic_id_opt,
                        topic_name_opt,
                        topic_category,
                        topic_summary_opt,
                        &mut touched_topics,
                        &mut hyperedges_updated,
                    )?;
                    saved_cards += 1;
                    burst_alternates_expanded += 1;
                    paired_companions_archived += archive_paired_companions(&tx, ah, &[]);
                    rel_members.push(ah.clone());
                }

                let _ = MeshDatabase::upsert_hyperedge(
                    &tx,
                    "relation",
                    &clean_primary_title,
                    &rel_members,
                    None,
                );
                hyperedges_updated += 1;
                burst_groups_committed += 1;
            }
        }

        // 若有跨批次追加到既有代表卡的备选帧，自动合并进已有连拍组并复用代表卡描述
        for (ph, extra_alts) in flat_alts_by_primary {
            let Ok(Some(primary_card)) = MeshDatabase::get_document_card(&tx, &ph) else {
                continue;
            };
            let clean_primary_title = mesh_core::strip_alternate_title_suffix(&primary_card.title);
            let base_entities = mesh_core::strip_burst_system_tags(&primary_card.entities);
            let (primary_taken_at, _) = lookup_media_sort_meta(&tx, &ph);

            let mut merged_alts: Vec<mesh_core::MediaGroupMemberInput> = Vec::new();
            let mut seen_h: std::collections::HashSet<String> = std::collections::HashSet::new();
            seen_h.insert(ph.clone());
            if let Ok(Some(existing_grp)) = MeshDatabase::get_media_group_by_hash(&tx, &ph) {
                for m in existing_grp.members {
                    if m.file_hash != ph && seen_h.insert(m.file_hash.clone()) {
                        merged_alts.push(mesh_core::MediaGroupMemberInput {
                            file_hash: m.file_hash,
                            taken_at: m.taken_at,
                            hamming_dist: m.hamming_dist,
                            diff_note: m.diff_note,
                        });
                    }
                }
            }
            for (ah, note) in extra_alts {
                if seen_h.insert(ah.clone()) {
                    let (taken_at, _) = lookup_media_sort_meta(&tx, &ah);
                    merged_alts.push(mesh_core::MediaGroupMemberInput {
                        file_hash: ah,
                        taken_at,
                        hamming_dist: None,
                        diff_note: note,
                    });
                }
            }

            if !merged_alts.is_empty() {
                if let Ok(grp) = MeshDatabase::upsert_media_group(
                    &tx,
                    None,
                    "burst",
                    &ph,
                    primary_taken_at,
                    &merged_alts,
                    "ai_confirmed",
                ) {
                    let primary_entities = mesh_core::derive_burst_entities(&base_entities, Some("primary"));
                    let _ = persist_card_and_index(
                        &tx,
                        &ph,
                        &clean_primary_title,
                        &primary_card.executive_summary,
                        &primary_card.key_takeaways,
                        &primary_entities,
                        &base_entities,
                        primary_card.triage_intent.as_deref(),
                        Some("image"),
                        "",
                        None,
                        None,
                        None,
                        None,
                        "综合资料",
                        None,
                        &mut touched_topics,
                        &mut hyperedges_updated,
                    );
                    let alt_entities = mesh_core::derive_burst_entities(&base_entities, Some("alternate"));
                    for m in grp.members.iter().filter(|m| m.role == "alternate") {
                        let alt_title = format!("{}（备选{}）", clean_primary_title, m.alt_index);
                        let _ = persist_card_and_index(
                            &tx,
                            &m.file_hash,
                            &alt_title,
                            &primary_card.executive_summary,
                            &primary_card.key_takeaways,
                            &alt_entities,
                            &base_entities,
                            primary_card.triage_intent.as_deref(),
                            Some("image"),
                            "",
                            Some(&ph),
                            m.diff_note.as_deref(),
                            None,
                            None,
                            "综合资料",
                            None,
                            &mut touched_topics,
                            &mut hyperedges_updated,
                        );
                        saved_cards += 1;
                        burst_alternates_expanded += 1;
                    }
                    burst_groups_committed += 1;
                }
            }
        }

        // 可选：更新全局知识简报
        if let Some(summary_text) = digest_summary {
            let stats = MeshDatabase::get_kb_stats(&tx).unwrap_or(mesh_core::KbStatsDto {
                total_documents: 0,
                total_chars: 0,
                total_hyperedges: 0,
                indexed_percentage: 1.0,
                unorganized_docs: 0,
                unorganized_images: 0,
                unorganized_videos: 0,
            });
            let top_topics: Vec<String> = MeshDatabase::list_topics(&tx)
                .unwrap_or_default()
                .into_iter()
                .take(8)
                .map(|t| t.name)
                .collect();
            let top_entities: Vec<String> = MeshDatabase::get_top_hyperedges(&tx, 12)
                .unwrap_or_default()
                .into_iter()
                .map(|e| e.edge_name)
                .collect();
            let digest = KbDigestDto {
                summary_text,
                total_docs: stats.total_documents,
                total_chars: stats.total_chars,
                top_topics,
                top_entities,
                generated_at: now_ms,
                is_ai_refined: true,
                refinement_model: Some(model_used.clone()),
                has_available_model: true,
            };
            let _ = MeshDatabase::save_digest(&tx, &digest);
        }

        let remaining: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM kb_document_contents c LEFT JOIN kb_document_cards k ON c.file_hash = k.file_hash WHERE k.file_hash IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);

        tx.commit().map_err(|e| format!("提交整理事务失败: {}", e))?;
        remaining
    };

    // 异步刷新知识大厅 SWR 缓存并通知前端实时刷新
    crate::routes::kb::notify_kb_updated(state, "mcp_organize");

    Ok(json!({
        "committed": true,
        "saved_cards": saved_cards,
        "skipped_count": skipped_count,
        "burst_groups_committed": burst_groups_committed,
        "burst_alternates_expanded": burst_alternates_expanded,
        "paired_companions_archived": paired_companions_archived,
        "topics_updated": touched_topics.len(),
        "hyperedges_updated": hyperedges_updated,
        "remaining_count": remaining_count,
        "updated_at": now_sec,
    }))
}

/// 切换连拍内容组的唯一最佳代表帧（「精选」/「连拍代表」），并原子同步卡片与索引
fn tool_set_burst_primary(state: Arc<DaemonState>, args: &Value) -> Result<Value, String> {
    let new_primary_hash = args
        .get("new_primary_hash")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少必需参数 new_primary_hash".to_string())?;
    let group_id_or_hash = args
        .get("group_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(new_primary_hash);

    let updated_group = {
        let mut conn = mesh_core::lock_conn_safe(&state.content_conn);
        let tx = conn
            .transaction()
            .map_err(|e| format!("开启事务失败: {}", e))?;
        let grp = MeshDatabase::set_media_group_primary(&tx, group_id_or_hash, new_primary_hash)
            .map_err(|e| format!("切换连拍代表帧失败: {}", e))?;
        tx.commit().map_err(|e| format!("提交切换事务失败: {}", e))?;
        grp
    };

    crate::routes::kb::notify_kb_updated(state, "mcp_burst_primary");

    Ok(json!({
        "updated": true,
        "group": updated_group,
    }))
}

/// Phase B：注册重点人物/领导人脸特征（离线提取 512 维 ArcFace 向量写入 registered_faces）
async fn tool_register_person(state: Arc<DaemonState>, args: &Value) -> Result<Value, String> {
    let name = args
        .get("name")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少必需参数 name（人物姓名）".to_string())?;
    let role = args
        .get("role")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let image_path = args
        .get("image_path")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "缺少必需参数 image_path（清晰正脸图片路径）".to_string())?;

    let valid_path = validate_shared_path(&state, image_path)?;
    if !valid_path.is_file() {
        return Err(format!("图片不存在或不可读取: {}", image_path));
    }

    let path_clone = valid_path.clone();
    let embedding = tokio::task::spawn_blocking(move || -> Result<Vec<f32>, String> {
        let engine_mutex = FACE_ENGINE.get_or_init(|| Mutex::new(None));
        let mut guard = engine_mutex.lock().unwrap();
        if guard.is_none() {
            if let Ok(env) = mesh_ocr::engine::get_shared_ort_environment() {
                mesh_core::face::set_shared_ort_environment(env);
            }
            let eng = mesh_core::FaceEngine::try_init()
                .map_err(|e| format!("本地人脸识别引擎初始化失败: {}", e))?;
            *guard = Some(eng);
        }
        let engine = guard.as_mut().unwrap();
        let faces = engine
            .process_image_file(&path_clone)
            .map_err(|e| format!("人脸检测与特征提取失败: {}", e))?;
        if faces.is_empty() {
            return Err("未在图片中检测到清晰人脸，请换一张正面清晰人像照片".to_string());
        }
        // 选取画面中面积最大（主人物）的人脸
        let best = faces
            .into_iter()
            .max_by(|a, b| {
                let area_a = (a.bbox[2] - a.bbox[0]).max(0) * (a.bbox[3] - a.bbox[1]).max(0);
                let area_b = (b.bbox[2] - b.bbox[0]).max(0) * (b.bbox[3] - b.bbox[1]).max(0);
                area_a.cmp(&area_b)
            })
            .unwrap();
        Ok(best.embedding)
    })
    .await
    .map_err(|e| format!("特征提取线程异常: {}", e))??;

    let path_str = valid_path.to_string_lossy().to_string();
    let row_id = {
        let conn = mesh_core::lock_conn_safe(&state.content_conn);
        MeshDatabase::register_face(&conn, &name, role.as_deref(), &embedding, Some(&path_str))
            .map_err(|e| format!("写入重点人物表失败: {}", e))?
    };

    Ok(json!({
        "registered": true,
        "id": row_id,
        "name": name,
        "role": role,
        "source_image_path": path_str,
        "embedding_dim": embedding.len(),
        "message": format!("已成功注册重点人物「{}」，后续整理照片与视频时将自动识别并标记姓名。", name)
    }))
}

/// Phase B：列出已注册的重点人物清单与本地人脸引擎就绪状态
fn tool_list_persons(state: &DaemonState) -> Result<Value, String> {
    let (engine_ready, dll_path, models_dir) = mesh_core::check_face_engine_ready();
    let conn = state.content_read_conn.lock().unwrap();
    let list = MeshDatabase::list_registered_faces(&conn).unwrap_or_default();

    let persons: Vec<Value> = list
        .into_iter()
        .map(|(id, name, role, _, src, created_at)| {
            json!({
                "id": id,
                "name": name,
                "role": role,
                "source_image_path": src,
                "created_at_iso": format_timestamp_iso(created_at),
            })
        })
        .collect();

    Ok(json!({
        "face_engine_ready": engine_ready,
        "onnx_dll": dll_path.map(|p| p.to_string_lossy().to_string()),
        "models_dir": models_dir.map(|p| p.to_string_lossy().to_string()),
        "total": persons.len(),
        "persons": persons,
    }))
}

async fn tool_transfer_file(state: &DaemonState, args: &Value) -> Result<Value, String> {
    let file_path = args
        .get("file_path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "缺少必需参数 file_path".to_string())?;
    let target_device = args
        .get("target_device_id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "缺少必需参数 target_device_id".to_string())?;

    let valid_path = validate_shared_path(state, file_path)?;
    if !valid_path.is_file() {
        return Err("目标路径不是有效文件".to_string());
    }

    let peers = state.peers.get_peers();
    let peer = peers
        .into_iter()
        .find(|p| p.node_id == target_device || p.name.eq_ignore_ascii_case(target_device))
        .ok_or_else(|| format!("未找到目标局域网设备: {}", target_device))?;

    let local_port = {
        let cfg = state.config.lock().unwrap();
        cfg.port
    };
    let send_url = format!("http://127.0.0.1:{}/api/v1/transfers/send", local_port);
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .unwrap_or_default();

    let resp = client
        .post(&send_url)
        .json(&json!({
            "file_path": valid_path.to_string_lossy().to_string(),
            "target_ip": peer.ip,
            "target_port": peer.port,
            "target_name": peer.name,
        }))
        .send()
        .await
        .map_err(|e| format!("触发传输请求失败: {}", e))?;

    let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    Ok(json!({
        "triggered": true,
        "target_device": peer.name,
        "response": body
    }))
}

async fn tool_ocr_image(state: &DaemonState, args: &Value) -> Result<Value, String> {
    let file_path = args
        .get("file_path")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "缺少必需参数 file_path".to_string())?;
    let valid_path = validate_shared_path(state, file_path)?;
    if !valid_path.is_file() {
        return Err("目标路径不是有效的图片文件".to_string());
    }

    let path_buf = valid_path.clone();
    let result = tokio::task::spawn_blocking(move || mesh_ocr::recognize_file(&path_buf))
        .await
        .map_err(|e| format!("OCR 线程异常: {}", e))?
        .map_err(|e| format!("本地 OCR 识别失败: {}", e))?;

    Ok(json!({
        "file_path": valid_path.to_string_lossy().to_string(),
        "text": result.full_text,
        "blocks_count": result.blocks.len()
    }))
}

async fn tool_list_ollama_endpoints(state: &DaemonState) -> Result<Value, String> {
    let local_node = {
        let cfg = state.config.lock().unwrap();
        cfg.to_node_info()
    };

    // 读取本机已配置的 Ollama 地址（默认 http://127.0.0.1:11434）
    let local_ollama_url = {
        let conn = state.core_read_conn.lock().unwrap();
        MeshDatabase::list_ai_providers(&conn)
            .unwrap_or_default()
            .into_iter()
            .find(|p| p.driver_type == "ollama" && p.enabled)
            .and_then(|p| p.base_url)
            .unwrap_or_else(|| "http://127.0.0.1:11434".to_string())
    };

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_millis(1800))
        .build()
        .unwrap_or_default();

    let mut endpoints = Vec::new();

    // 1. 探测本机 Ollama
    let tags_url = format!("{}/api/tags", local_ollama_url.trim_end_matches('/'));
    if let Ok(resp) = client.get(&tags_url).send().await {
        if let Ok(val) = resp.json::<Value>().await {
            let models: Vec<String> = val
                .get("models")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|m| m.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            endpoints.push(json!({
                "device_id": local_node.node_id,
                "device_name": local_node.name,
                "is_local": true,
                "base_url": local_ollama_url,
                "openai_compatible_url": format!("{}/v1", local_ollama_url.trim_end_matches('/')),
                "models": models,
                "online": true,
            }));
        }
    }

    // 2. 汇总局域网其他在线节点上报的 Ollama 能力
    let now_ms = chrono::Utc::now().timestamp_millis();
    for peer in state.peers.get_peers() {
        if peer.node_id == local_node.node_id || (now_ms - peer.last_seen_unix_ms).abs() >= 120_000 {
            continue;
        }
        if let Some(cw) = peer.capabilities.compute_worker {
            if !cw.installed_models.is_empty() {
                let peer_ollama_url = format!("http://{}:11434", peer.ip);
                endpoints.push(json!({
                    "device_id": peer.node_id,
                    "device_name": peer.name,
                    "is_local": false,
                    "base_url": peer_ollama_url,
                    "openai_compatible_url": format!("{}/v1", peer_ollama_url),
                    "has_gpu": cw.hardware.has_gpu,
                    "models": cw.installed_models,
                    "online": true,
                }));
            }
        }
    }

    Ok(json!({
        "total": endpoints.len(),
        "endpoints": endpoints
    }))
}

// ============================================================================
// 面向 Tauri 前端的「一键连接 WorkBuddy 助手」状态探测与自动安装接口
// ============================================================================

#[derive(Debug, Serialize)]
pub struct WorkBuddyStatusDto {
    pub installed: bool,
    pub config_dir: String,
    pub mcp_configured: bool,
    pub skills_installed: bool,
    pub mcp_endpoint_url: String,
    pub recommended_mcp_json: String,
}

fn resolve_workbuddy_config_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("CODEBUDDY_CONFIG_DIR") {
        if !custom.trim().is_empty() {
            return PathBuf::from(custom.trim());
        }
    }
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let wb_dir = home.join(".workbuddy");
    if wb_dir.exists() {
        return wb_dir;
    }
    home.join(".codebuddy")
}

/// GET /api/v1/mcp/workbuddy/status
pub async fn get_workbuddy_status_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<WorkBuddyStatusDto>> {
    let port = {
        let cfg = state.config.lock().unwrap();
        cfg.port
    };
    let mcp_url = format!("http://127.0.0.1:{}/mcp", port);
    let config_dir = resolve_workbuddy_config_dir();
    let installed = config_dir.exists();
    let mcp_json_path = config_dir.join(".mcp.json");
    let mcp_configured = std::fs::read_to_string(&mcp_json_path)
        .map(|s| s.contains("\"lanmesh\""))
        .unwrap_or(false);
    let skills_dir = config_dir.join("skills");
    let skills_installed = skills_dir
        .join("lanmesh-kb-research")
        .join("SKILL.md")
        .exists()
        && skills_dir
            .join("lanmesh-plugin-dispatch")
            .join("SKILL.md")
            .exists();

    let recommended_mcp_json = serde_json::to_string_pretty(&json!({
        "mcpServers": {
            "lanmesh": {
                "type": "streamable-http",
                "url": mcp_url
            }
        }
    }))
    .unwrap_or_default();

    Json(ApiResponse::ok(WorkBuddyStatusDto {
        installed,
        config_dir: config_dir.to_string_lossy().to_string(),
        mcp_configured,
        skills_installed,
        mcp_endpoint_url: mcp_url,
        recommended_mcp_json,
    }))
}

/// POST /api/v1/mcp/workbuddy/install - 一键为 WorkBuddy 写入 MCP 连接器配置与三大知识库技能包
pub async fn install_workbuddy_plugin_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<WorkBuddyStatusDto>> {
    let port = {
        let cfg = state.config.lock().unwrap();
        cfg.port
    };
    let config_dir = resolve_workbuddy_config_dir();
    if let Err(e) = std::fs::create_dir_all(&config_dir) {
        return Json(ApiResponse::err(500, format!("创建配置目录失败: {}", e)));
    }

    let mcp_url = format!("http://127.0.0.1:{}/mcp", port);

    // 1. 合并写入 .mcp.json（保留用户已有的其他 MCP 配置，采用 HTTP 直连模式，不依赖客户端安装路径）
    let mcp_json_path = config_dir.join(".mcp.json");
    let mut root_val: Value = std::fs::read_to_string(&mcp_json_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}));

    if !root_val.is_object() {
        root_val = json!({});
    }
    let servers = root_val
        .as_object_mut()
        .unwrap()
        .entry("mcpServers")
        .or_insert_with(|| json!({}));
    if let Some(map) = servers.as_object_mut() {
        map.insert(
            "lanmesh".to_string(),
            json!({
                "type": "streamable-http",
                "url": mcp_url
            }),
        );
    }

    if let Err(e) = std::fs::write(
        &mcp_json_path,
        serde_json::to_string_pretty(&root_val).unwrap_or_default(),
    ) {
        return Json(ApiResponse::err(500, format!("写入 .mcp.json 失败: {}", e)));
    }

    // 2. 写入四大核心 SKILL.md 技能包（含原生插件调度与配置）
    let skills_root = config_dir.join("skills");
    let skills_to_write: &[(&str, &str)] = &[
        ("lanmesh-kb-research", SKILL_KB_RESEARCH_MD),
        ("lanmesh-batch-triage", SKILL_BATCH_TRIAGE_MD),
        ("lanmesh-local-ollama", SKILL_LOCAL_OLLAMA_MD),
        ("lanmesh-plugin-dispatch", SKILL_PLUGIN_DISPATCH_MD),
    ];

    for (name, content) in skills_to_write {
        let dir = skills_root.join(name);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            warn!("Failed to create skill dir {:?}: {}", dir, e);
            continue;
        }
        let _ = std::fs::write(dir.join("SKILL.md"), content);
    }

    info!("[WORKBUDDY_INSTALL] 已成功将 LanMesh MCP 配置与四大技能写入 {:?}", config_dir);
    get_workbuddy_status_handler(State(state)).await
}

/// 本地 STDIO -> 本机 HTTP /mcp 极简透传桥（供 WorkBuddy `.mcp.json` 直接通过 command 启动）
pub async fn run_mcp_stdio_bridge(port: u16) -> anyhow::Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let endpoint = format!("http://127.0.0.1:{}/mcp", port);
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(60))
        .build()?;

    let stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    let mut reader = BufReader::new(stdin).lines();

    while let Some(line) = reader.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let req_val: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let is_notification = req_val.get("id").is_none();

        let resp_val = match client.post(&endpoint).json(&req_val).send().await {
            Ok(r) if is_notification || r.status() == reqwest::StatusCode::ACCEPTED => {
                continue;
            }
            Ok(r) if r.status().is_success() => r.json::<Value>().await.unwrap_or_else(|e| {
                json!({
                    "jsonrpc": "2.0",
                    "id": req_val.get("id").cloned().unwrap_or(Value::Null),
                    "error": { "code": -32603, "message": format!("Invalid response from LanMesh daemon: {}", e) }
                })
            }),
            Ok(r) => json!({
                "jsonrpc": "2.0",
                "id": req_val.get("id").cloned().unwrap_or(Value::Null),
                "error": { "code": -32603, "message": format!("LanMesh daemon HTTP error: {}", r.status()) }
            }),
            Err(e) => json!({
                "jsonrpc": "2.0",
                "id": req_val.get("id").cloned().unwrap_or(Value::Null),
                "error": { "code": -32000, "message": format!("请先启动 LanMesh 客户端再使用插件 (连接 {} 失败: {})", endpoint, e) }
            }),
        };

        if !is_notification {
            let mut out = serde_json::to_string(&resp_val)?;
            out.push('\n');
            stdout.write_all(out.as_bytes()).await?;
            stdout.flush().await?;
        }
    }

    Ok(())
}

const SKILL_KB_RESEARCH_MD: &str = r#"---
name: lanmesh-kb-research
display_name: 蓝脉·全屋文件精读
display_name_en: LanMesh Cross-Device Document Research
description: 当用户需要搜索、阅读、总结或对比本机及局域网其他电脑上的共享文档、合同、PDF、Excel 表格、照片视频或笔记时自动调用。
description_zh: 搜索并精读本机与局域网共享的文档、合同、PDF、Excel 表格、照片视频和笔记，支持大文件跳读与总结回流。
description_en: Search and deep-read shared documents, contracts, PDFs, Excel sheets, photos, videos, and notes across local and LAN PCs with chunked reading.
version: 1.6.0
author: "LanMesh"
---

# LanMesh 跨设备知识库深读技能

## 核心工作流 (SOP)
1. **确认范围并精准检索**：先调用 `lanmesh_list_devices` 确认局域网在线设备及已开启 MCP 读取的 WebDAV / 网盘挂载点，再调用 `lanmesh_search_kb`（全屋检索传 `device_id: "all"`）定位候选文档的 `file_hash`、原文证据段落 `evidence_passages` 与 `preview_gallery_url`。
2. **优先复用已沉淀卡片**：命中长文档时，先调用 `lanmesh_get_kb_card`，若已有总结卡片或证据已够用，直接作答。
3. **先看地图再跳读大文件（严禁盲目全量拉取）**：
   - 调用 `lanmesh_inspect_doc` 获取文档大纲、每节对应的 `chunk_start..chunk_end`、Excel Sheet 表头和 `reading_hint`。
   - 若文档超过 20 块或只需回答特定问题，优先调用 `lanmesh_search_in_doc` 精准定位命中块号，再用 `lanmesh_read_chunk` 跳读目标切片。
   - 若返回 `indexing_in_progress` 或 `needs_ocr`，友好告知用户后台正在加速解析，稍后重试。
4. **融会贯通与精确溯源**：综合所有阅读片段输出连贯结论，并在结论中注明来源设备名、文档标题和行号/章节，优先附上 `open_url` 与 `reveal_url`。
5. **知识回流**：完成高价值长文档深读后，主动调用 `lanmesh_save_kb_card` 将总结与关键结论保存回 LanMesh，供全屋设备共享。
"#;

const SKILL_BATCH_TRIAGE_MD: &str = r#"---
name: lanmesh-batch-triage
display_name: 蓝脉·目录盘点与批量整理
display_name_en: LanMesh Folder Triage & Library Organization
description: 当用户需要梳理共享文件夹、区分核心业务文档与临时垃圾文件、或批量整理建库局域网目录中的文档、照片与视频时自动调用。
description_zh: 盘点共享文件夹并批量整理未读文档、照片与视频，自动过滤噪音、生成分类卡片并梳理 3 级以内清晰目录树。
description_en: Triage shared folders and batch-organize unread documents, photos, and videos into clean topic trees while filtering out build noise.
version: 1.6.0
author: "LanMesh"
---

# LanMesh 批量文件初判与知识库整理技能

## 场景 A：共享目录盘点
1. 调用 `lanmesh_browse_dir` 与 `lanmesh_get_manifest` 批量获取目标目录的文件清单（一次最多 50 篇，含格式、大小与前 200 字预览）。
2. 将文件划分为三类：**重要资料**（方案、合同、规范、财报、重要笔记）、**常规参考**（会议记录、日常素材）、**临时/可忽略噪音**（构建产物、依赖锁文件、临时副本），输出清晰的整理建议表。

## 场景 B：全媒体批量整理建库
1. 严格遵守单批上限（图片 <= 8 张、视频 <= 5 个、文档 <= 15 份），调用 `lanmesh_next_organize_batch` 领取工单（已开启「允许 MCP / AI 读取」的 WebDAV / 网盘照片视频会自动纳入派发，也可通过 `mount_id` 指定挂载点），跳过源码与配置噪音。
2. 文档走 `lanmesh_inspect_doc` + `lanmesh_read_chunk`；图片与视频先调 `lanmesh_prepare_media_visual` 获取轻量图或故事板后看图总结，再用 `lanmesh_submit_organize_result` 批量提交。
3. 整理结束后按需调用 `lanmesh_reorganize_topics`（`inspect` -> `inspect_topic` -> `apply`）归并为 <= 3 级的清晰目录树。
"#;

const SKILL_LOCAL_OLLAMA_MD: &str = r#"---
name: lanmesh-local-ollama
display_name: 蓝脉·局域网本地模型发现
display_name_en: LanMesh LAN Local Ollama Discovery
description: 当用户强调文档涉密不出内网、断网离线环境、或希望优先利用局域网内带显卡电脑的本地 Ollama 算力时调用。
description_zh: 自动发现本机及局域网其他电脑上已启动的本地 Ollama 模型服务与可用模型列表，满足涉密或离线本地处理需求。
description_en: Discover local and LAN Ollama endpoints and available models for private, offline, or in-house AI processing.
version: 1.6.0
author: "LanMesh"
---

# LanMesh 局域网本地 Ollama 发现技能

## 核心工作流 (SOP)
1. 调用 `lanmesh_list_ollama_endpoints` 发现本机及局域网其他电脑上已启动的 Ollama 地址（含 OpenAI 兼容端点 `/v1`）与已安装模型列表。
2. 向用户展示可用的本地/局域网模型端点，或直接引导当前工作流切换至该局域网 Ollama 节点执行本地推理，确保敏感数据不出局域网。
"#;

const SKILL_PLUGIN_DISPATCH_MD: &str = r#"---
name: lanmesh-plugin-dispatch
display_name: 蓝脉·本地插件调度与配置
display_name_en: LanMesh Local Plugin Dispatch & Config
description: 当用户希望用已安装的蓝脉（LanMesh）桌面插件处理本机或局域网文件（如图片编辑、文档处理、媒体转换等），或查看与调整插件快捷键配置时自动调用。
description_zh: 动态发现本机已安装的蓝脉（LanMesh）原生插件、阅读插件说明书并安全调用执行，支持感知当前活跃插件窗口与调整快捷键配置。
description_en: Discover installed LanMesh native plugins, read their manuals on demand, safely invoke headless or active-window actions, and manage plugin hotkeys.
version: 1.6.0
author: "LanMesh"
---

# 蓝脉（LanMesh）已安装插件通用调度与配置 SOP

1. **发现插件与活跃窗口**：调用 `lanmesh_list_plugins` 获取本机已安装插件的 `plugin_id`、动作列表、`user_guide`、`hotkeys` 与 `active_sessions`。若作用于当前已打开插件窗口，直接记住 `session_id`（后续调用可省略文件路径）；若处理离线共享文件，先用 `lanmesh_search_kb` 或 `lanmesh_browse_dir` 定位 `file_hash` 或本机共享路径。
2. **先读说明书再调用**：调用 `lanmesh_get_plugin_manual(plugin_id)` 阅读该插件的 `AGENT_MANUAL.md`，严格遵守其声明的动作 ID、参数字段名与推荐流程。
3. **按需看图并按手册执行**：若手册要求先看画面，作用于当前已打开窗口时直接调用 `lanmesh_prepare_media_visual(session_id)` 看轻量图（**严禁再用 `search_kb` 或全盘 `glob` 反查原图**），作用于离线文件时调用 `lanmesh_prepare_media_visual(file_hash)`；随后严格按 `AGENT_MANUAL.md` 调用 `lanmesh_invoke_plugin`（默认另存副本或实时同步到活跃窗口，绝不覆盖原文件）。
4. **插件快捷键配置**：当用户要求开启、禁用或修改快捷键时，核对 `plugin_id` 与 `hotkey_id` 并经用户确认后调用 `lanmesh_update_plugin_hotkey`。
"#;

#[cfg(test)]
mod tests {
    use crate::routes::create_api_router;
    use crate::state::DaemonState;
    use axum::body::{to_bytes, Body};
    use axum::http::{header, Request, StatusCode};
    use futures_util::StreamExt;
    use mesh_core::{
        MeshClipboard, MeshConfig, MeshDatabase, PeerRegistry, ThumbnailGenerator,
    };
    use serde_json::{json, Value};
    use std::sync::{Arc, Mutex};
    use tower::ServiceExt;

    fn build_test_router() -> axum::Router {
        let temp_dir = std::env::temp_dir().join(format!("mesh_mcp_test_{}", uuid::Uuid::new_v4()));
        let _ = std::fs::create_dir_all(&temp_dir);
        let conn = Arc::new(Mutex::new(MeshDatabase::open_in_memory().unwrap()));
        let config = MeshConfig::default();
        let peers = PeerRegistry::new();
        let (clip, _) = MeshClipboard::new();
        let clipboard = Arc::new(clip);
        let thumbnails = Arc::new(ThumbnailGenerator::new(&temp_dir));
        let (state, _) = DaemonState::new(config, conn, peers, clipboard, thumbnails);
        create_api_router(Arc::new(state))
    }

    #[tokio::test]
    async fn test_mcp_initialize_negotiates_version_and_session() {
        let app = build_test_router();

        for (requested, expected) in [("2025-03-26", "2025-03-26"), ("2024-11-05", "2024-11-05")] {
            let req = Request::builder()
                .method("POST")
                .uri("/mcp")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "method": "initialize",
                        "params": { "protocolVersion": requested }
                    })
                    .to_string(),
                ))
                .unwrap();

            let resp = app.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
            let sid = resp
                .headers()
                .get("mcp-session-id")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            assert!(!sid.is_empty(), "Mcp-Session-Id header must be present");

            let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
            let val: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(val["result"]["protocolVersion"], expected);
        }
    }

    #[tokio::test]
    async fn test_mcp_notification_returns_202_empty() {
        let app = build_test_router();
        let req = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "jsonrpc": "2.0",
                    "method": "notifications/initialized"
                })
                .to_string(),
            ))
            .unwrap();

        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::ACCEPTED);
        let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        assert!(body.is_empty());
    }

    #[tokio::test]
    async fn test_mcp_batch_and_standard_list_methods() {
        let app = build_test_router();
        let req = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!([
                    { "jsonrpc": "2.0", "id": 1, "method": "ping" },
                    { "jsonrpc": "2.0", "id": 2, "method": "resources/list" },
                    { "jsonrpc": "2.0", "id": 3, "method": "prompts/list" }
                ])
                .to_string(),
            ))
            .unwrap();

        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let val: Value = serde_json::from_slice(&body).unwrap();
        let arr = val.as_array().unwrap();
        assert_eq!(arr.len(), 3);
        assert_eq!(arr[0]["id"], 1);
        assert!(arr[1]["result"]["resources"].is_array());
        assert!(arr[2]["result"]["prompts"].is_array());
    }

    #[tokio::test]
    async fn test_mcp_post_sse_content_negotiation() {
        let app = build_test_router();
        let req = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "text/event-stream")
            .body(Body::from(
                json!({
                    "jsonrpc": "2.0",
                    "id": 42,
                    "method": "ping"
                })
                .to_string(),
            ))
            .unwrap();

        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let ct = resp
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(ct.contains("text/event-stream"));
        let body = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("event: message"));
        assert!(text.contains("\"id\":42"));
    }

    #[tokio::test]
    async fn test_mcp_get_sse_and_delete_session() {
        let app = build_test_router();
        let get_req = Request::builder()
            .method("GET")
            .uri("/mcp")
            .header(header::ACCEPT, "text/event-stream")
            .body(Body::empty())
            .unwrap();
        let get_resp = app.clone().oneshot(get_req).await.unwrap();
        assert_eq!(get_resp.status(), StatusCode::OK);
        let ct = get_resp
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(ct.contains("text/event-stream"));

        let del_req = Request::builder()
            .method("DELETE")
            .uri("/mcp")
            .header("mcp-session-id", "non-existent-session")
            .body(Body::empty())
            .unwrap();
        let del_resp = app.oneshot(del_req).await.unwrap();
        assert_eq!(del_resp.status(), StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn test_mcp_legacy_sse_and_messages_flow() {
        let app = build_test_router();
        let sse_req = Request::builder()
            .method("GET")
            .uri("/mcp/sse")
            .body(Body::empty())
            .unwrap();
        let sse_resp = app.clone().oneshot(sse_req).await.unwrap();
        assert_eq!(sse_resp.status(), StatusCode::OK);

        let mut body_stream = sse_resp.into_body().into_data_stream();
        let first_chunk = body_stream.next().await.unwrap().unwrap();
        let first_text = String::from_utf8_lossy(&first_chunk);
        assert!(first_text.contains("event: endpoint"));

        let marker = "/mcp/messages?sessionId=";
        let idx = first_text.find(marker).expect("endpoint URI missing");
        let rest = &first_text[idx + marker.len()..];
        let session_id = rest.lines().next().unwrap().trim();

        let msg_req = Request::builder()
            .method("POST")
            .uri(format!("/mcp/messages?sessionId={}", session_id))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "jsonrpc": "2.0",
                    "id": 99,
                    "method": "ping"
                })
                .to_string(),
            ))
            .unwrap();
        let msg_resp = app.oneshot(msg_req).await.unwrap();
        assert_eq!(msg_resp.status(), StatusCode::ACCEPTED);

        let second_chunk = body_stream.next().await.unwrap().unwrap();
        let second_text = String::from_utf8_lossy(&second_chunk);
        assert!(second_text.contains("event: message"));
        assert!(second_text.contains("\"id\":99"));
    }

    #[tokio::test]
    async fn test_mcp_next_organize_batch_mount_skips_over_300_carded_items() {
        let temp_dir = std::env::temp_dir().join(format!("mesh_mcp_mount_test_{}", uuid::Uuid::new_v4()));
        let _ = std::fs::create_dir_all(&temp_dir);
        let conn = Arc::new(Mutex::new(MeshDatabase::open_in_memory().unwrap()));
        {
            let db = conn.lock().unwrap();
            db.execute(
                "INSERT INTO storage_mounts (mount_id, name, protocol, endpoint_url, root_path, is_enabled, allow_mcp_read, created_at, updated_at) VALUES (?1, ?2, 'webdav', 'http://127.0.0.1:5005', '/', 1, 1, 1000, 1000)",
                rusqlite::params!["mount_test_1", "我的 WebDAV 存储"],
            )
            .unwrap();

            for i in 1..=310i64 {
                let vhash = format!("vhash_{:04}", i);
                let rel_path = format!("/我的相册/2026/IMG_{:04}.jpg", i);
                let file_name = format!("IMG_{:04}.jpg", i);
                db.execute(
                    "INSERT INTO mounted_files (mount_id, relative_path, parent_dir, file_name, file_size, mime_type, modified_at, virtual_hash, is_dir, indexed_at) VALUES (?1, ?2, '/我的相册/2026', ?3, 50000, 'image/jpeg', ?4, ?5, 0, 1000)",
                    rusqlite::params!["mount_test_1", rel_path, file_name, 1000 + i, vhash],
                )
                .unwrap();

                // 最新的 305 张（i = 6..=310）都已建卡，最旧的 5 张（i = 1..=5）未整理
                if i > 5 {
                    db.execute(
                        "INSERT INTO kb_document_cards (file_hash, title, executive_summary, key_takeaways_json, entities_json, reading_level, created_at, updated_at) VALUES (?1, ?2, 'summary', '[]', '[]', 'deep', 1000, 1000)",
                        rusqlite::params![vhash, file_name],
                    )
                    .unwrap();
                }
            }
        }

        let config = MeshConfig::default();
        let peers = PeerRegistry::new();
        let (clip, _) = MeshClipboard::new();
        let clipboard = Arc::new(clip);
        let thumbnails = Arc::new(ThumbnailGenerator::new(&temp_dir));
        let (state, _) = DaemonState::new(config, conn, peers, clipboard, thumbnails);
        let app = create_api_router(Arc::new(state));

        // 1. 指定 mount_id 领取：应跳过前 305 张已建卡图片，精准返回剩余 5 张
        let req_mount = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "method": "tools/call",
                    "params": {
                        "name": "lanmesh_next_organize_batch",
                        "arguments": {
                            "mount_id": "mount_test_1",
                            "media_type": "image",
                            "batch_size": 8
                        }
                    }
                })
                .to_string(),
            ))
            .unwrap();

        let resp_mount = app.clone().oneshot(req_mount).await.unwrap();
        assert_eq!(resp_mount.status(), StatusCode::OK);
        let body_mount = to_bytes(resp_mount.into_body(), usize::MAX).await.unwrap();
        let val_mount: Value = serde_json::from_slice(&body_mount).unwrap();
        let text_mount = val_mount["result"]["content"][0]["text"].as_str().unwrap();
        let payload_mount: Value = serde_json::from_str(text_mount).unwrap();
        assert_eq!(payload_mount["items"].as_array().unwrap().len(), 5);
        assert_eq!(payload_mount["has_more"], false);
        assert_eq!(payload_mount["progress"]["images_remaining"], 5);

        // 2. 不传 mount_id 的全局混合派发：也应跳过前 305 张已建卡图片，返回剩余 5 张
        let req_global = Request::builder()
            .method("POST")
            .uri("/mcp")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "method": "tools/call",
                    "params": {
                        "name": "lanmesh_next_organize_batch",
                        "arguments": {
                            "media_type": "image",
                            "batch_size": 8
                        }
                    }
                })
                .to_string(),
            ))
            .unwrap();

        let resp_global = app.oneshot(req_global).await.unwrap();
        assert_eq!(resp_global.status(), StatusCode::OK);
        let body_global = to_bytes(resp_global.into_body(), usize::MAX).await.unwrap();
        let val_global: Value = serde_json::from_slice(&body_global).unwrap();
        let text_global = val_global["result"]["content"][0]["text"].as_str().unwrap();
        let payload_global: Value = serde_json::from_str(text_global).unwrap();
        assert_eq!(payload_global["items"].as_array().unwrap().len(), 5);
    }
}
