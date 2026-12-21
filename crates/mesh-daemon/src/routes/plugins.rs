use axum::{
    body::{to_bytes, Body},
    extract::{Path, Request, State},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::plugin_manager::PluginTriggerContext;
use crate::state::DaemonState;

#[derive(Debug, Deserialize)]
pub struct TriggerPluginRequest {
    pub plugin_id: Option<String>,
    pub keyword: Option<String>,
    #[serde(default)]
    pub action_id: Option<String>,
    #[serde(default)]
    pub file_path: Option<String>,
    #[serde(default)]
    pub file_paths: Vec<String>,
    #[serde(default)]
    pub file_url: Option<String>,
    #[serde(default)]
    pub source_endpoint: Option<String>,
    #[serde(default)]
    pub surface: Option<String>,
    #[serde(default)]
    pub accent_color: Option<String>,
    #[serde(default)]
    pub theme_mode: Option<String>,
    #[serde(default)]
    pub is_remote: bool,
    #[serde(default)]
    pub is_readonly: bool,
    #[serde(default)]
    pub remote_file_path: Option<String>,
    /// 额外传入需要浏览的目录（插件左侧缩略图条）
    #[serde(default)]
    pub dir_path: Option<String>,
    /// 若来自外部存储挂载点（WebDAV/网盘），传入挂载点 ID
    #[serde(default)]
    pub mount_id: Option<String>,
    #[serde(default)]
    pub locale: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SyncPluginThemeRequest {
    pub accent_color: String,
    #[serde(default)]
    pub theme_mode: Option<String>,
    #[serde(default)]
    pub locale: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct MatchFileActionsRequest {
    pub file_name: String,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(default)]
    pub surface: Option<String>,
    #[serde(default = "default_is_local")]
    pub is_local: bool,
}

fn default_is_local() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub struct MatchPluginRequest {
    pub query: String,
}

#[derive(Debug, Serialize)]
pub struct PluginApiResponse<T> {
    pub code: i32,
    pub message: String,
    pub data: Option<T>,
}

/// GET /api/v1/plugins - 获取所有已安装与内置插件列表
pub async fn list_plugins(State(state): State<Arc<DaemonState>>) -> impl IntoResponse {
    let items = state.plugin_manager.list_plugins();
    Json(PluginApiResponse {
        code: 0,
        message: "ok".to_string(),
        data: Some(items),
    })
}

/// GET /api/v1/plugins/:id - 获取指定插件详情
pub async fn get_plugin(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    if let Some(item) = state.plugin_manager.get_plugin(&id) {
        Json(PluginApiResponse {
            code: 0,
            message: "ok".to_string(),
            data: Some(item),
        })
    } else {
        Json(PluginApiResponse {
            code: 404,
            message: format!("Plugin '{}' not found", id),
            data: None,
        })
    }
}

/// POST /api/v1/plugins/match - 模糊匹配插件（用于快捷搜索框实时联想）
pub async fn match_plugins(
    State(state): State<Arc<DaemonState>>,
    Json(req): Json<MatchPluginRequest>,
) -> impl IntoResponse {
    let items = state.plugin_manager.match_plugins(&req.query);
    Json(PluginApiResponse {
        code: 0,
        message: "ok".to_string(),
        data: Some(items),
    })
}

/// POST /api/v1/plugins/file-actions - 根据文件扩展名/MIME/挂载位置返回匹配的插件动作
pub async fn match_file_actions(
    State(state): State<Arc<DaemonState>>,
    Json(req): Json<MatchFileActionsRequest>,
) -> impl IntoResponse {
    let items = state.plugin_manager.match_file_actions(
        &req.file_name,
        req.mime_type.as_deref(),
        req.surface.as_deref(),
        req.is_local,
    );
    Json(PluginApiResponse {
        code: 0,
        message: "ok".to_string(),
        data: Some(items),
    })
}

/// POST /api/v1/plugins/theme-sync - 同步客户端当前主题强调色与深浅模式到 SQLite（供任意插件启动统一读取）
pub async fn sync_plugin_theme(
    State(state): State<Arc<DaemonState>>,
    Json(req): Json<SyncPluginThemeRequest>,
) -> impl IntoResponse {
    let accent = req.accent_color.trim().to_string();
    if accent.is_empty() {
        return Json(PluginApiResponse {
            code: 400,
            message: "accent_color must not be empty".to_string(),
            data: None,
        });
    }

    let mode = req
        .theme_mode
        .as_deref()
        .map(str::trim)
        .filter(|m| matches!(*m, "dark" | "light"))
        .unwrap_or("dark")
        .to_string();

    let locale = req
        .locale
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut updated_node_name: Option<String> = None;
    if let Ok(conn) = state.conn.lock() {
        let _ = mesh_core::MeshDatabase::set_setting(&conn, "theme_accent_color", &accent);
        let _ = mesh_core::MeshDatabase::set_setting(&conn, "theme_mode", &mode);
        if let Some(ref loc) = locale {
            let _ = mesh_core::MeshDatabase::set_setting(&conn, "ui_locale", loc);

            let cur_name = mesh_core::MeshDatabase::get_setting(&conn, "node_name")
                .ok()
                .flatten()
                .unwrap_or_default();
            let auto_flag = mesh_core::MeshDatabase::get_setting(&conn, "node_name_auto")
                .ok()
                .flatten();
            let is_auto = match auto_flag.as_deref() {
                Some("1") => true,
                Some("0") => false,
                _ => {
                    mesh_core::is_auto_generated_zh_nickname(&cur_name)
                        || mesh_core::is_auto_generated_en_nickname(&cur_name)
                }
            };

            if is_auto {
                let want_zh = mesh_core::is_chinese_locale(loc);
                let mismatch = (!want_zh && mesh_core::is_auto_generated_zh_nickname(&cur_name))
                    || (want_zh && mesh_core::is_auto_generated_en_nickname(&cur_name));
                if mismatch {
                    let new_name = mesh_core::generate_random_nickname_for_locale(loc);
                    let _ = mesh_core::MeshDatabase::set_setting(&conn, "node_name", &new_name);
                    let _ = mesh_core::MeshDatabase::set_setting(&conn, "node_name_auto", "1");
                    updated_node_name = Some(new_name);
                }
            }
        }
    }

    if let Some(ref new_name) = updated_node_name {
        if let Ok(mut cfg) = state.config.lock() {
            cfg.node_name = new_name.clone();
        }
    }

    Json(PluginApiResponse {
        code: 0,
        message: "ok".to_string(),
        data: Some(serde_json::json!({
            "accent_color": accent,
            "theme_mode": mode,
            "locale": locale,
        })),
    })
}

/// POST /api/v1/plugins/trigger - 唤醒/触发指定插件（支持传入目标文件列表、动作标识与全局强调色）
pub async fn trigger_plugin(
    State(state): State<Arc<DaemonState>>,
    Json(req): Json<TriggerPluginRequest>,
) -> impl IntoResponse {
    let target = req
        .plugin_id
        .or(req.keyword)
        .unwrap_or_default();

    if target.trim().is_empty() {
        return Json(PluginApiResponse {
            code: 400,
            message: "plugin_id or keyword must be provided".to_string(),
            data: None,
        });
    }

    let mut file_paths = req.file_paths;
    if let Some(single) = req.file_path {
        let trimmed = single.trim();
        if !trimmed.is_empty() && !file_paths.iter().any(|p| p == trimmed) {
            file_paths.insert(0, trimmed.to_string());
        }
    }

    // 优先使用本次请求携带的强调色与明暗模式，缺失时自动回退至 SQLite 中持久化的宿主主题色
    let (saved_accent, saved_mode, saved_locale) = state
        .read_conn
        .lock()
        .ok()
        .map(|conn| {
            let a = mesh_core::MeshDatabase::get_setting(&conn, "theme_accent_color")
                .ok()
                .flatten();
            let m = mesh_core::MeshDatabase::get_setting(&conn, "theme_mode")
                .ok()
                .flatten();
            let l = mesh_core::MeshDatabase::get_setting(&conn, "ui_locale")
                .ok()
                .flatten();
            (a, m, l)
        })
        .unwrap_or((None, None, None));

    let (daemon_port, data_dir, local_mac, local_node_name) = state
        .config
        .lock()
        .map(|c| {
            let ni = c.to_node_info();
            (
                c.port,
                c.data_dir.clone(),
                Some(ni.mac_address).filter(|s| !s.is_empty() && s != "00:00:00:00:00:00"),
                Some(c.node_name.clone()).filter(|s| !s.is_empty()),
            )
        })
        .unwrap_or_else(|_| (4545, mesh_core::resolve_effective_data_dir(), None, None));

    let ctx = PluginTriggerContext {
        action_id: req.action_id,
        file_paths,
        file_url: req.file_url,
        source_endpoint: req.source_endpoint,
        surface: req.surface,
        accent_color: req
            .accent_color
            .filter(|s| !s.trim().is_empty())
            .or(saved_accent),
        theme_mode: req
            .theme_mode
            .filter(|s| !s.trim().is_empty())
            .or(saved_mode),
        is_remote: req.is_remote,
        is_readonly: req.is_readonly,
        remote_file_path: req.remote_file_path,
        local_mac,
        local_node_name,
        dir_path: req.dir_path.filter(|s| !s.trim().is_empty()),
        mount_id: req.mount_id.filter(|s| !s.trim().is_empty()),
        locale: req
            .locale
            .filter(|s| !s.trim().is_empty())
            .or(saved_locale),
    };

    // 若插件声明为 hosted_window（主应用托管 WebView 窗口模式），拉起插件 Rust 核心并通过 WS 通知主应用开窗
    if state.plugin_manager.is_hosted_window_plugin(&target) {
        let launch_res = if ctx.is_remote
            && ctx
                .file_url
                .as_deref()
                .map(|u| !u.trim().is_empty())
                .unwrap_or(false)
        {
            state
                .plugin_manager
                .launch_remote_hosted_session(&target, &ctx, daemon_port, data_dir)
                .await
        } else {
            state
                .plugin_manager
                .launch_hosted_window_session(&target, &ctx, daemon_port, None, None)
                .await
        };

        return match launch_res {
            Ok(info) => {
                let _ = state.ws_sender.send(info.to_ws_message());
                Json(PluginApiResponse {
                    code: 0,
                    message: format!("Hosted plugin window [{}] opened", info.window_label),
                    data: Some(serde_json::json!({
                        "success": true,
                        "mode": "hosted_window",
                        "target": target,
                        "action_id": ctx.action_id,
                        "file_count": ctx.file_paths.len(),
                        "is_remote": ctx.is_remote,
                        "is_readonly": ctx.is_readonly,
                        "hosted_window": info,
                    })),
                })
            }
            Err(e) => Json(PluginApiResponse {
                code: 500,
                message: format!("Trigger hosted window failed: {}", e),
                data: None,
            }),
        };
    }

    let launch_res = if ctx.is_remote
        && ctx
            .file_url
            .as_deref()
            .map(|u| !u.trim().is_empty())
            .unwrap_or(false)
    {
        state
            .plugin_manager
            .trigger_remote_plugin_session(&target, &ctx, daemon_port, data_dir)
            .await
    } else {
        state
            .plugin_manager
            .trigger_plugin_with_context(&target, &ctx, daemon_port)
    };

    match launch_res {
        Ok(msg) => Json(PluginApiResponse {
            code: 0,
            message: msg,
            data: Some(serde_json::json!({
                "success": true,
                "target": target,
                "action_id": ctx.action_id,
                "file_count": ctx.file_paths.len(),
                "is_remote": ctx.is_remote,
                "is_readonly": ctx.is_readonly,
            })),
        }),
        Err(e) => Json(PluginApiResponse {
            code: 500,
            message: format!("Trigger failed: {}", e),
            data: None,
        }),
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdatePluginHotkeyRequest {
    pub hotkey_id: String,
    pub enabled: bool,
    pub key: Option<String>,
}

/// POST /api/v1/plugins/:id/hotkeys - 更新特定插件的快捷键配置
pub async fn update_plugin_hotkey(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
    Json(req): Json<UpdatePluginHotkeyRequest>,
) -> impl IntoResponse {
    let key_val = req
        .key
        .clone()
        .filter(|k| !k.trim().is_empty() && k != "禁用");

    // 1. 更新内存状态
    if let Err(e) = state
        .plugin_manager
        .update_hotkey(&id, &req.hotkey_id, req.enabled, key_val.clone())
    {
        return Json(PluginApiResponse {
            code: 400,
            message: e.to_string(),
            data: None,
        });
    }

    // 2. 持久化存储到数据库 (settings 表)
    if let Ok(conn) = state.conn.lock() {
        let db_key = format!("plugin_hotkey:{}:{}", id, req.hotkey_id);
        let save_val = if req.enabled {
            key_val.clone().unwrap_or_else(|| "禁用".to_string())
        } else {
            "禁用".to_string()
        };
        let _ = mesh_core::MeshDatabase::set_setting(&conn, &db_key, &save_val);

        // 如果是内置截图插件，同步更新原生热键监听
        if id == "com.lanmesh.screenshot" && req.hotkey_id == "screen_capture" {
            let _ = mesh_core::MeshDatabase::set_setting(&conn, "screenshot_hotkey", &save_val);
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

    Json(PluginApiResponse {
        code: 0,
        message: "Hotkey updated successfully".to_string(),
        data: Some(serde_json::json!({ "plugin_id": id, "hotkey_id": req.hotkey_id, "key": key_val })),
    })
}

#[derive(Debug, Deserialize)]
pub struct OpenPluginWindowRequest {
    pub plugin_id: String,
    #[serde(default)]
    pub action_id: Option<String>,
    #[serde(default)]
    pub file_path: Option<String>,
    #[serde(default)]
    pub file_paths: Vec<String>,
    /// 额外传入需要浏览的目录（插件左侧缩略图条）
    #[serde(default)]
    pub dir_path: Option<String>,
    #[serde(default)]
    pub accent_color: Option<String>,
    #[serde(default)]
    pub theme_mode: Option<String>,
    #[serde(default)]
    pub locale: Option<String>,
}

/// POST /api/v1/plugins/windows/open - 面向插件与宿主的统一开窗接口
pub async fn open_plugin_window(
    State(state): State<Arc<DaemonState>>,
    Json(req): Json<OpenPluginWindowRequest>,
) -> impl IntoResponse {
    if req.plugin_id.trim().is_empty() {
        return Json(PluginApiResponse {
            code: 400,
            message: "plugin_id must be provided".to_string(),
            data: None,
        });
    }

    let mut file_paths = req.file_paths;
    if let Some(single) = req.file_path {
        let trimmed = single.trim();
        if !trimmed.is_empty() && !file_paths.iter().any(|p| p == trimmed) {
            file_paths.insert(0, trimmed.to_string());
        }
    }

    let (saved_accent, saved_mode, saved_locale) = state
        .read_conn
        .lock()
        .ok()
        .map(|conn| {
            let a = mesh_core::MeshDatabase::get_setting(&conn, "theme_accent_color")
                .ok()
                .flatten();
            let m = mesh_core::MeshDatabase::get_setting(&conn, "theme_mode")
                .ok()
                .flatten();
            let l = mesh_core::MeshDatabase::get_setting(&conn, "ui_locale")
                .ok()
                .flatten();
            (a, m, l)
        })
        .unwrap_or((None, None, None));

    let daemon_port = state.config.lock().map(|c| c.port).unwrap_or(16850);

    let ctx = PluginTriggerContext {
        action_id: req.action_id,
        file_paths,
        dir_path: req.dir_path.filter(|s| !s.trim().is_empty()),
        accent_color: req
            .accent_color
            .filter(|s| !s.trim().is_empty())
            .or(saved_accent),
        theme_mode: req
            .theme_mode
            .filter(|s| !s.trim().is_empty())
            .or(saved_mode),
        locale: req
            .locale
            .filter(|s| !s.trim().is_empty())
            .or(saved_locale),
        ..Default::default()
    };

    match state
        .plugin_manager
        .launch_hosted_window_session(&req.plugin_id, &ctx, daemon_port, None, None)
        .await
    {
        Ok(info) => {
            let _ = state.ws_sender.send(info.to_ws_message());
            Json(PluginApiResponse {
                code: 0,
                message: "ok".to_string(),
                data: Some(serde_json::to_value(&info).unwrap_or_default()),
            })
        }
        Err(e) => Json(PluginApiResponse {
            code: 500,
            message: e.to_string(),
            data: None,
        }),
    }
}

#[derive(Debug, Deserialize)]
pub struct ClosePluginWindowRequest {
    #[serde(default)]
    pub window_label: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
}

/// POST /api/v1/plugins/windows/closed - 宿主窗口销毁回调，回收对应插件后端会话进程
pub async fn close_plugin_window(
    State(state): State<Arc<DaemonState>>,
    Json(req): Json<ClosePluginWindowRequest>,
) -> impl IntoResponse {
    let mut closed = false;
    if let Some(ref sid) = req.session_id {
        if state.plugin_manager.close_hosted_session(sid) {
            closed = true;
        }
    }
    if !closed {
        if let Some(ref label) = req.window_label {
            if state.plugin_manager.close_hosted_session(label) {
                closed = true;
            }
        }
    }

    Json(PluginApiResponse {
        code: 0,
        message: if closed {
            "session closed".to_string()
        } else {
            "session already closed or not found".to_string()
        },
        data: Some(serde_json::json!({ "closed": closed })),
    })
}

/// GET /api/v1/plugins/:id/ui - 默认返回插件前端入口 HTML
pub async fn serve_plugin_ui_index(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
) -> Response {
    serve_plugin_ui_file_inner(&state, &id, "").await
}

/// GET /api/v1/plugins/:id/ui/*path - 托管插件目录内的静态前端资源（HTML/JS/CSS/字体/图标）
pub async fn serve_plugin_ui_asset(
    State(state): State<Arc<DaemonState>>,
    Path((id, path)): Path<(String, String)>,
) -> Response {
    serve_plugin_ui_file_inner(&state, &id, &path).await
}

async fn serve_plugin_ui_file_inner(state: &Arc<DaemonState>, id: &str, rel_path: &str) -> Response {
    let file_path = match state.plugin_manager.resolve_plugin_ui_file(id, rel_path) {
        Ok(p) => p,
        Err(e) => {
            return (StatusCode::NOT_FOUND, format!("Plugin UI asset error: {}", e)).into_response();
        }
    };

    let bytes = match tokio::fs::read(&file_path).await {
        Ok(b) => b,
        Err(e) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to read UI file: {}", e))
                .into_response();
        }
    };

    let content_type = match file_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") | Some("htm") => "text/html; charset=utf-8".to_string(),
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8".to_string(),
        Some("css") => "text/css; charset=utf-8".to_string(),
        Some("json") => "application/json; charset=utf-8".to_string(),
        Some("svg") => "image/svg+xml".to_string(),
        _ => mime_guess::from_path(&file_path)
            .first_or_octet_stream()
            .essence_str()
            .to_string(),
    };

    let mut resp = Response::new(Body::from(bytes));
    *resp.status_mut() = StatusCode::OK;
    if let Ok(hv) = HeaderValue::from_str(&content_type) {
        resp.headers_mut().insert(header::CONTENT_TYPE, hv);
    }
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp
}

/// ANY /api/v1/plugins/:id/rpc/:session_id/*path - 透明反向代理至插件本地 Rust 服务（免 CORS、自动附带 Token）
pub async fn proxy_plugin_rpc(
    State(state): State<Arc<DaemonState>>,
    Path((id, session_id, path)): Path<(String, String, String)>,
    req: Request,
) -> Response {
    let (port, token) = match state
        .plugin_manager
        .resolve_hosted_session_target(&id, &session_id)
    {
        Some(target) => target,
        None => {
            return (
                StatusCode::GONE,
                Json(serde_json::json!({
                    "ok": false,
                    "error": "插件后端会话已关闭或不存在"
                })),
            )
                .into_response();
        }
    };

    let method = req.method().clone();
    let query = req
        .uri()
        .query()
        .map(|q| format!("?{}", q))
        .unwrap_or_default();
    let content_type = req.headers().get(header::CONTENT_TYPE).cloned();

    let body_bytes = match to_bytes(req.into_body(), 128 * 1024 * 1024).await {
        Ok(b) => b,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                format!("Failed to read proxy request body: {}", e),
            )
                .into_response();
        }
    };

    let clean_path = path.trim_start_matches('/');
    let upstream_url = format!("http://127.0.0.1:{}/{}{}", port, clean_path, query);

    let client = match reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(180))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to build proxy client: {}", e),
            )
                .into_response();
        }
    };

    let reqwest_method = match reqwest::Method::from_bytes(method.as_str().as_bytes()) {
        Ok(m) => m,
        Err(_) => return (StatusCode::METHOD_NOT_ALLOWED, "Unsupported method").into_response(),
    };

    let mut upstream_req = client
        .request(reqwest_method, &upstream_url)
        .header("X-Plugin-Token", &token);
    if let Some(ct) = content_type {
        if let Ok(ct_str) = ct.to_str() {
            upstream_req = upstream_req.header(header::CONTENT_TYPE, ct_str);
        }
    }
    if !body_bytes.is_empty() {
        upstream_req = upstream_req.body(body_bytes);
    }

    let upstream_resp = match upstream_req.send().await {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(serde_json::json!({
                    "ok": false,
                    "error": format!("连接插件核心服务失败: {}", e)
                })),
            )
                .into_response();
        }
    };

    let status = StatusCode::from_u16(upstream_resp.status().as_u16())
        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let resp_ct = upstream_resp.headers().get(header::CONTENT_TYPE).cloned();
    let resp_extra_headers: Vec<(header::HeaderName, HeaderValue)> = upstream_resp
        .headers()
        .iter()
        .filter(|(k, _)| k.as_str().starts_with("x-"))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();

    let resp_bytes = match upstream_resp.bytes().await {
        Ok(b) => b,
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                format!("读取插件服务响应失败: {}", e),
            )
                .into_response();
        }
    };

    let mut resp = Response::new(Body::from(resp_bytes));
    *resp.status_mut() = status;
    if let Some(ct) = resp_ct {
        resp.headers_mut().insert(header::CONTENT_TYPE, ct);
    }
    for (k, v) in resp_extra_headers {
        resp.headers_mut().insert(k, v);
    }
    resp
}

