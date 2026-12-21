use crate::state::DaemonState;
use axum::{
    extract::{ConnectInfo, State},
    http::StatusCode,
    response::Json,
};
use mesh_protocol::rest::{ApiResponse, QuickIndexConfig, QuickIndexStatusResponse};
use std::net::SocketAddr;
use std::sync::Arc;

pub async fn get_quick_index_status(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
) -> (StatusCode, Json<ApiResponse<QuickIndexStatusResponse>>) {
    if !addr.ip().is_loopback() {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::err(403, "Forbidden: quick index is local-only")),
        );
    }
    let Some(worker) = state.quick_index_worker.get() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ApiResponse::err(503, "Quick index worker not initialized")),
        );
    };
    let res = worker.get_status();
    (StatusCode::OK, Json(ApiResponse::ok(res)))
}

pub async fn update_quick_index_config(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
    Json(cfg): Json<QuickIndexConfig>,
) -> (StatusCode, Json<ApiResponse<QuickIndexStatusResponse>>) {
    if !addr.ip().is_loopback() {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::err(403, "Forbidden: quick index is local-only")),
        );
    }
    let Some(worker) = state.quick_index_worker.get() else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ApiResponse::err(503, "Quick index worker not initialized")),
        );
    };
    if let Err(e) = worker.update_config(cfg) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(500, format!("Failed to update config: {}", e))),
        );
    }
    let res = worker.get_status();
    (StatusCode::OK, Json(ApiResponse::ok(res)))
}

pub async fn trigger_quick_index_refresh(
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    State(state): State<Arc<DaemonState>>,
) -> (StatusCode, Json<ApiResponse<serde_json::Value>>) {
    if !addr.ip().is_loopback() {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::err(403, "Forbidden: quick index is local-only")),
        );
    }
    if let Some(worker) = state.quick_index_worker.get() {
        worker.trigger_reconcile();
    }
    (
        StatusCode::OK,
        Json(ApiResponse::ok(serde_json::json!({ "triggered": true }))),
    )
}
