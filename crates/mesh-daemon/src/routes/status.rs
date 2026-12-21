use crate::state::DaemonState;
use axum::{extract::State, response::Json};
use mesh_protocol::capability::NodeInfo;
use mesh_protocol::rest::{ApiResponse, DaemonStatusResponse};
use std::sync::Arc;

pub async fn get_status(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<DaemonStatusResponse>> {
    let node_info = {
        let cfg = state.config.lock().unwrap();
        cfg.to_node_info()
    };

    let indexed_files = state.indexed_files_cache.load(std::sync::atomic::Ordering::Relaxed);
    let peers_count = state.peers.get_peers().len();

    let response = DaemonStatusResponse {
        node: node_info,
        uptime_secs: state.uptime_secs(),
        online_peers_count: peers_count,
        indexed_files_count: indexed_files,
        pending_tasks_count: 0,
        active_task: state.get_active_task(),
    };

    Json(ApiResponse::ok(response))
}

pub async fn get_active_task(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<Option<mesh_protocol::rest::ActiveTaskInfo>>> {
    Json(ApiResponse::ok(state.get_active_task()))
}

pub async fn get_tasks_snapshot(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<mesh_protocol::rest::ActiveTasksSnapshot>> {
    Json(ApiResponse::ok(state.get_tasks_snapshot()))
}

pub async fn get_node_info(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<NodeInfo>> {
    let cfg = state.config.lock().unwrap();
    Json(ApiResponse::ok(cfg.to_node_info()))
}
