use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::Json,
};
use mesh_core::MeshDatabase;
use mesh_protocol::rest::{
    ApiResponse, ClaimTaskRequest, ClaimTaskResponse, HeartbeatTaskRequest,
    OffloadedTaskDto, PublishTaskRequest, SubmitTaskResultRequest,
};
use std::sync::Arc;
use tracing::{info, warn};

use crate::state::DaemonState;

/// POST /api/v1/compute/tasks/publish - 发布待代工外溢任务
pub async fn publish_task_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<PublishTaskRequest>,
) -> Json<ApiResponse<OffloadedTaskDto>> {
    let conn = state.conn.lock().unwrap();
    match MeshDatabase::publish_offloaded_task(
        &conn,
        payload.task_id,
        payload.file_hash,
        &payload.task_type,
        &payload.required_capabilities,
        &payload.payload,
    ) {
        Ok(task) => {
            info!(
                "[COMPUTE_OFFLOAD] 本地 AI 调度器发布待代工任务 [{}] ({}) -> 所需能力: {:?}",
                task.task_id, task.task_type, task.required_capabilities
            );
            Json(ApiResponse::ok(task))
        }
        Err(e) => {
            tracing::error!("[LAN_INTERACTION] COMPUTE_PUBLISH_ERR: Failed to publish task: {}", e);
            Json(ApiResponse::err(500, format!("Failed to publish task: {}", e)))
        }
    }
}

/// GET /api/v1/compute/tasks/unclaimed - 局域网对等节点查询待认领任务列表
pub async fn list_unclaimed_tasks_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<Vec<OffloadedTaskDto>>> {
    let conn = state.read_conn.lock().unwrap();
    match MeshDatabase::list_unclaimed_tasks(&conn) {
        Ok(list) => {
            info!("[LAN_INTERACTION] COMPUTE_QUERY_UNCLAIMED: Returning {} unclaimed tasks to requester", list.len());
            Json(ApiResponse::ok(list))
        }
        Err(e) => Json(ApiResponse::err(500, format!("Failed to list unclaimed tasks: {}", e))),
    }
}

/// GET /api/v1/compute/tasks - 查看本机所有外溢任务
pub async fn list_all_tasks_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<Vec<OffloadedTaskDto>>> {
    let conn = state.read_conn.lock().unwrap();
    match MeshDatabase::list_all_offloaded_tasks(&conn) {
        Ok(list) => Json(ApiResponse::ok(list)),
        Err(e) => Json(ApiResponse::err(500, format!("Failed to list all tasks: {}", e))),
    }
}

/// GET /api/v1/compute/tasks/:id - 查询特定任务详情
pub async fn get_task_handler(
    State(state): State<Arc<DaemonState>>,
    Path(id): Path<String>,
) -> (StatusCode, Json<ApiResponse<Option<OffloadedTaskDto>>>) {
    let conn = state.read_conn.lock().unwrap();
    match MeshDatabase::get_offloaded_task(&conn, &id) {
        Ok(Some(task)) => (StatusCode::OK, Json(ApiResponse::ok(Some(task)))),
        Ok(None) => (StatusCode::NOT_FOUND, Json(ApiResponse::err(404, "Task not found"))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::err(500, e.to_string())),
        ),
    }
}

/// POST /api/v1/compute/tasks/claim - 原子条件抢单 (CAS)
pub async fn claim_task_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<ClaimTaskRequest>,
) -> (StatusCode, Json<ApiResponse<Option<ClaimTaskResponse>>>) {
    let conn = state.conn.lock().unwrap();
    let lease_sec = payload.lease_seconds.unwrap_or(120);

    match MeshDatabase::atomic_claim_task(
        &conn,
        &payload.task_id,
        &payload.claimant_node_id,
        &payload.claimant_name,
        lease_sec,
    ) {
        Ok(Some(task)) => {
            let timeout = task.lease_timeout.unwrap_or_else(|| {
                chrono::Utc::now().timestamp() + lease_sec
            });
            info!(
                "[LAN_INTERACTION] COMPUTE_CLAIM_SUCCESS: Worker [{}] ({}) claimed task [{}], lease={}s",
                payload.claimant_name, payload.claimant_node_id, payload.task_id, lease_sec
            );
            let resp = ClaimTaskResponse {
                task_id: task.task_id,
                lease_timeout: timeout,
                payload: task.payload,
            };
            (StatusCode::OK, Json(ApiResponse::ok(Some(resp))))
        }
        Ok(None) => {
            // 已被他人先一步认领，返回 409 Conflict
            warn!(
                "[LAN_INTERACTION] COMPUTE_CLAIM_CONFLICT: Task [{}] already claimed by another node, rejected candidate [{}] ({})",
                payload.task_id, payload.claimant_name, payload.claimant_node_id
            );
            (
                StatusCode::CONFLICT,
                Json(ApiResponse::err(409, "TASK_ALREADY_CLAIMED")),
            )
        }
        Err(e) => {
            tracing::error!("[LAN_INTERACTION] COMPUTE_CLAIM_ERR: Failed to claim task [{}]: {}", payload.task_id, e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::err(500, e.to_string())),
            )
        }
    }
}

/// POST /api/v1/compute/tasks/heartbeat - 认领节点发送心跳续约
pub async fn heartbeat_task_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<HeartbeatTaskRequest>,
) -> Json<ApiResponse<bool>> {
    let conn = state.conn.lock().unwrap();
    let extend = payload.extend_seconds.unwrap_or(60);

    match MeshDatabase::heartbeat_offloaded_task(
        &conn,
        &payload.task_id,
        &payload.claimant_node_id,
        extend,
    ) {
        Ok(success) => {
            info!(
                "[LAN_INTERACTION] COMPUTE_HEARTBEAT: Worker [{}] extended lease for task [{}] (+{}s)",
                payload.claimant_node_id, payload.task_id, extend
            );
            Json(ApiResponse::ok(success))
        }
        Err(e) => {
            warn!("[LAN_INTERACTION] COMPUTE_HEARTBEAT_FAILED: Task [{}] by [{}]: {}", payload.task_id, payload.claimant_node_id, e);
            Json(ApiResponse::err(500, e.to_string()))
        }
    }
}

/// POST /api/v1/compute/tasks/submit_result - 认领节点提交计算成果
pub async fn submit_task_result_handler(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<SubmitTaskResultRequest>,
) -> (StatusCode, Json<ApiResponse<bool>>) {
    let conn = state.conn.lock().unwrap();
    match MeshDatabase::submit_task_result(
        &conn,
        &payload.task_id,
        &payload.claimant_node_id,
        &payload.result,
    ) {
        Ok(_) => {
            info!(
                "[COMPUTE_OFFLOAD] ★ 收到代工节点 [{}] 交付的任务 [{}] 成果，已成功闭环写入系统！",
                payload.claimant_node_id, payload.task_id
            );
            (StatusCode::OK, Json(ApiResponse::ok(true)))
        }
        Err(e) => {
            warn!(
                "[LAN_INTERACTION] COMPUTE_SUBMIT_REJECTED: Task [{}] from [{}]: {}",
                payload.task_id, payload.claimant_node_id, e
            );
            (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::err(400, format!("Failed to submit result: {}", e))),
            )
        }
    }
}

/// POST /api/v1/compute/tasks/watchdog/trigger - 手动触发一次超时租约看门狗回滚
pub async fn trigger_watchdog_handler(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<usize>> {
    let conn = state.conn.lock().unwrap();
    match MeshDatabase::watchdog_rollback_expired_tasks(&conn) {
        Ok(count) => {
            if count > 0 {
                warn!("[LAN_INTERACTION] COMPUTE_WATCHDOG: Rolled back {} expired tasks to 'pending'", count);
            }
            Json(ApiResponse::ok(count))
        }
        Err(e) => Json(ApiResponse::err(500, e.to_string())),
    }
}
