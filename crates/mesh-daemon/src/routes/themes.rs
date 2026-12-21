use crate::state::DaemonState;
use axum::{
    extract::{Query, State},
    response::Json,
};
use mesh_core::MeshDatabase;
use mesh_protocol::rest::ApiResponse;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub(crate) const TIDE_THEME_ID: &str = "tide";
pub(crate) const TIDE_DEFAULT_CONFIG: &str = r#"{"version":1,"folderIcons":[]}"#;

#[derive(Debug, Deserialize)]
pub struct ThemeConfigQuery {
    pub theme_id: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct ThemeConfigPayload {
    pub theme_id: String,
    pub config_json: String,
    pub is_active: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct ActiveThemeResponse {
    pub theme_id: String,
    pub config_json: String,
}

pub async fn ping_handler() -> &'static str {
    "pong"
}

pub async fn get_theme_config(
    State(state): State<Arc<DaemonState>>,
    Query(query): Query<ThemeConfigQuery>,
) -> Json<ApiResponse<Option<String>>> {
    let theme_id = query.theme_id.unwrap_or_else(|| "default_nature_green".to_string());
    let conn = state.read_conn.lock().unwrap();
    match MeshDatabase::get_theme_config(&conn, &theme_id) {
        Ok(cfg) => Json(ApiResponse::ok(cfg)),
        Err(e) => Json(ApiResponse::err(500, e.to_string())),
    }
}

pub async fn set_theme_config(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<ThemeConfigPayload>,
) -> Json<ApiResponse<bool>> {
    let is_active = if payload.theme_id == TIDE_THEME_ID {
        let Ok(config) = serde_json::from_str::<serde_json::Value>(&payload.config_json) else {
            return Json(ApiResponse::err(400, "主题配置必须是有效的 JSON 对象".to_string()));
        };
        if !config.is_object() || config.get("folderIcons").is_some_and(|value| !value.is_array()) {
            return Json(ApiResponse::err(400, "主题配置必须是 JSON 对象，目录图标绑定必须是数组".to_string()));
        }
        payload.is_active
    } else {
        Some(payload.is_active.unwrap_or(true))
    };
    let conn = state.conn.lock().unwrap();
    match MeshDatabase::set_theme_config(&conn, &payload.theme_id, &payload.config_json, is_active) {
        Ok(_) => Json(ApiResponse::ok(true)),
        Err(e) => Json(ApiResponse::err(500, e.to_string())),
    }
}

pub async fn get_active_theme(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<Option<ActiveThemeResponse>>> {
    let conn = state.read_conn.lock().unwrap();
    match MeshDatabase::get_active_theme_config(&conn) {
        Ok(Some((theme_id, config_json))) => {
            Json(ApiResponse::ok(Some(ActiveThemeResponse { theme_id, config_json })))
        }
        Ok(None) => Json(ApiResponse::ok(None)),
        Err(e) => Json(ApiResponse::err(500, e.to_string())),
    }
}
