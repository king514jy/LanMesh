use std::sync::Arc;
use std::time::{Duration, Instant};
use anyhow::Result;
use mesh_protocol::rest::{
    ActiveTaskInfo, ApiResponse, ClaimTaskRequest, ClaimTaskResponse, HeartbeatTaskRequest,
    OffloadedTaskDto, SubmitTaskResultRequest,
};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn, error};

use crate::state::DaemonState;

pub struct ComputeWorker;

impl ComputeWorker {
    pub fn start(state: Arc<DaemonState>) {
        info!("[COMPUTE_WORKER] 局域网分布式算力代工巡检协程已常驻启动，持续监听局域网对端任务...");

        tokio::spawn(async move {
            let client = reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(10))
                .build()
                .unwrap_or_default();

            let mut last_status_log = Instant::now() - Duration::from_secs(60);

            // 主轮询循环
            loop {
                // 0. 检查用户设置：是否允许本机为局域网提供算力代工
                let enable_compute = {
                    let cfg = state.config.lock().unwrap();
                    cfg.enable_compute
                };

                if !enable_compute {
                    if last_status_log.elapsed() > Duration::from_secs(60) {
                        tracing::debug!("[COMPUTE_WORKER] 本机算力代工处于关闭待命状态 (可在客户端系统设置中随时开启)");
                        last_status_log = Instant::now();
                    }
                    tokio::time::sleep(Duration::from_secs(4)).await;
                    continue;
                }

                // 1. 智能空闲感知与本机负载自检：若本机 AI 队列已被打满，休眠等待，绝不在重载时抢占资源
                let (is_overloaded, active_c, max_c) = {
                    let queue_status = state.ai_dispatcher.get_queue_status();
                    let max_c = state.ai_dispatcher.get_max_concurrency();
                    (queue_status.active_tasks_count >= max_c, queue_status.active_tasks_count, max_c)
                };

                if is_overloaded {
                    info!(
                        "[COMPUTE_WORKER] 智能空闲守护: 本机当前正在执行繁重 AI 任务 (并发 {}/{})，智能避让暂不认领局域网代工",
                        active_c, max_c
                    );
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    continue;
                }

                // 2. 获取局域网对等节点列表
                let peers = state.peers.get_peers();
                let (local_id, local_port) = {
                    let cfg = state.config.lock().unwrap();
                    (cfg.node_id.clone(), cfg.port)
                };

                let mut claimed_any = false;

                for peer in peers {
                    // 跳过完全相同的本机自身
                    if peer.node_id == local_id && peer.port == local_port {
                        continue;
                    }

                    // 3. 轮询对端未认领任务池
                    let unclaimed_url = format!("http://{}:{}/api/v1/compute/tasks/unclaimed", peer.ip, peer.port);
                    let resp = match client.get(&unclaimed_url).timeout(Duration::from_millis(2000)).send().await {
                        Ok(r) if r.status().is_success() => r,
                        _ => continue,
                    };

                    let api_res: ApiResponse<Vec<OffloadedTaskDto>> = match resp.json().await {
                        Ok(res) => res,
                        Err(_) => continue,
                    };

                    let Some(tasks) = api_res.data else { continue; };
                    if tasks.is_empty() {
                        continue;
                    }

                    info!(
                        "[COMPUTE_WORKER] 发现局域网对端节点 [{}] ({}:{}) 存在 {} 个待代工任务，正在匹配算力需求...",
                        peer.name, peer.ip, peer.port, tasks.len()
                    );

                    // 4. 资格检查与选单
                    for task in tasks {
                        if !Self::check_capability_match(&state, &task) {
                            info!(
                                "[COMPUTE_WORKER] 任务 [{}] ({}) 算力需求不符 (要求: {:?})，跳过",
                                task.task_id, task.task_type, task.required_capabilities
                            );
                            continue;
                        }

                        info!(
                            "[COMPUTE_WORKER] 任务 [{}] ({}) 算力需求匹配通过 (要求: {:?})，准备发起原子 CAS 抢单...",
                            task.task_id, task.task_type, task.required_capabilities
                        );

                        // 5. 发起原子 CAS 抢单
                        let (node_id, node_name) = {
                            let cfg = state.config.lock().unwrap();
                            (cfg.node_id.clone(), cfg.node_name.clone())
                        };

                        let claim_req = ClaimTaskRequest {
                            task_id: task.task_id.clone(),
                            claimant_node_id: node_id.clone(),
                            claimant_name: node_name.clone(),
                            lease_seconds: Some(60),
                        };

                        let claim_url = format!("http://{}:{}/api/v1/compute/tasks/claim", peer.ip, peer.port);
                        let claim_resp = match client.post(&claim_url).json(&claim_req).send().await {
                            Ok(r) => r,
                            Err(e) => {
                                warn!("[COMPUTE_WORKER] 向节点 [{}] ({}) 抢单 [{}] 失败: {}", peer.name, peer.ip, task.task_id, e);
                                continue;
                            }
                        };

                        if claim_resp.status() == reqwest::StatusCode::CONFLICT {
                            info!("[COMPUTE_WORKER] 任务 [{}] 已被局域网其他节点认领，放弃本次竞争", task.task_id);
                            continue;
                        }

                        if !claim_resp.status().is_success() {
                            continue;
                        }

                        let claim_res: ApiResponse<Option<ClaimTaskResponse>> = match claim_resp.json().await {
                            Ok(res) => res,
                            Err(_) => continue,
                        };

                        if let Some(claimed_info) = claim_res.data.flatten() {
                            info!(
                                "[COMPUTE_WORKER] ★ 抢单成功！已认领来自节点 [{}] ({}:{}) 的代工任务 [{}] ({})，租约 60s，开始本地计算流水线",
                                peer.name, peer.ip, peer.port, task.task_id, task.task_type
                            );

                            claimed_any = true;

                            // 6. 执行计算任务与心跳保障
                            Self::process_task_pipeline(
                                state.clone(),
                                client.clone(),
                                peer.ip.clone(),
                                peer.port,
                                peer.name.clone(),
                                task.task_id.clone(),
                                task.task_type.clone(),
                                claimed_info.payload,
                                node_id.clone(),
                            ).await;

                            break; // 处理完一个外溢任务后重新评估全局负载
                        }
                    }

                    if claimed_any {
                        break;
                    }
                }

                // 若刚刚成功代工了一个任务，稍作休整 1 秒；若全网无任务，休眠 4 秒
                if claimed_any {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                } else {
                    tokio::time::sleep(Duration::from_secs(4)).await;
                }
            }
        });
    }

    /// 硬件与能力匹配检查：检查代工节点是否具备该任务所要求的算力与模型
    fn check_capability_match(state: &Arc<DaemonState>, task: &OffloadedTaskDto) -> bool {
        // 如果任务未要求特定 capability，则默认通用算力可接
        if task.required_capabilities.is_empty() {
            return true;
        }

        // 获取本机实时硬件与模型标牌
        let (installed_models, has_gpu) = {
            let cfg = state.config.lock().unwrap();
            let cw = cfg.to_node_info().capabilities.compute_worker;
            match cw {
                Some(probe) => (probe.installed_models, probe.hardware.has_gpu),
                None => (Vec::new(), false),
            }
        };

        for req in &task.required_capabilities {
            let req_lower = req.to_lowercase();
            if req_lower == "gpu" && !has_gpu {
                return false;
            }
            if req_lower.starts_with("model:") {
                let model_prefix = req_lower.strip_prefix("model:").unwrap_or_default();
                let matched = installed_models.iter().any(|m| m.to_lowercase().contains(model_prefix));
                if !matched {
                    return false;
                }
            }
        }

        true
    }

    /// 真实执行流水线：开启租约续期心跳 -> 驱动 AI / OCR / 算子运算 -> 交付成果给委托方
    async fn process_task_pipeline(
        state: Arc<DaemonState>,
        client: reqwest::Client,
        target_ip: String,
        target_port: u16,
        target_node_name: String,
        task_id: String,
        task_type: String,
        payload: Value,
        worker_node_id: String,
    ) {
        let cancel_token = CancellationToken::new();
        let heartbeat_token = cancel_token.clone();

        // A. 启动后台异步心跳续期协程（每 15 秒续约一次，租约 60 秒）
        let hb_client = client.clone();
        let hb_url = format!("http://{}:{}/api/v1/compute/tasks/heartbeat", target_ip, target_port);
        let hb_task_id = task_id.clone();
        let hb_worker_id = worker_node_id.clone();

        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(15));
            loop {
                tokio::select! {
                    _ = heartbeat_token.cancelled() => {
                        break;
                    }
                    _ = interval.tick() => {
                        let hb_req = HeartbeatTaskRequest {
                            task_id: hb_task_id.clone(),
                            claimant_node_id: hb_worker_id.clone(),
                            extend_seconds: Some(60),
                        };
                        let _ = hb_client.post(&hb_url).json(&hb_req).send().await;
                    }
                }
            }
        });

        // B. 驱动确定性索引与解析算子执行
        let start_time = Instant::now();
        info!(
            "[COMPUTE_EXEC] 开始协助节点 [{}] 处理索引任务 [{}] ({})",
            target_node_name, task_id, task_type
        );
        state.set_active_task(Some(ActiveTaskInfo {
            task_id: task_id.clone(),
            title: format!("正在协助处理索引任务: {}", task_type),
            progress: 0.5,
            completed: 0,
            total: 1,
            status: "running".to_string(),
            updated_at: chrono::Utc::now().timestamp_millis(),
        }));

        let exec_result = Self::execute_operator(state.clone(), &task_type, &payload).await;
        cancel_token.cancel(); // 任务完成，停止心跳

        let elapsed_ms = start_time.elapsed().as_millis() as u64;

        // C. 将计算成果提交回委托节点
        let (status, result_payload) = match exec_result {
            Ok(res) => {
                state.set_active_task(Some(ActiveTaskInfo {
                    task_id: task_id.clone(),
                    title: format!("索引任务处理完成: {}", task_type),
                    progress: 1.0,
                    completed: 1,
                    total: 1,
                    status: "completed".to_string(),
                    updated_at: chrono::Utc::now().timestamp_millis(),
                }));
                info!(
                    "[COMPUTE_EXEC] 任务 [{}] 本地处理成功 (耗时: {}ms)，准备交付给节点 [{}] ({}:{})",
                    task_id, elapsed_ms, target_node_name, target_ip, target_port
                );
                ("completed", res)
            }
            Err(e) => {
                state.set_active_task(None);
                error!("[COMPUTE_EXEC] 任务 [{}] 执行失败: {}", task_id, e);
                ("failed", json!({ "error": e.to_string() }))
            }
        };

        let submit_req = SubmitTaskResultRequest {
            task_id: task_id.clone(),
            claimant_node_id: worker_node_id,
            result: result_payload,
            consumed_ms: Some(elapsed_ms),
        };

        let submit_url = format!("http://{}:{}/api/v1/compute/tasks/submit_result", target_ip, target_port);
        match client.post(&submit_url).json(&submit_req).send().await {
            Ok(resp) if resp.status().is_success() => {
                info!(
                    "[COMPUTE_EXEC] ★ 任务 [{}] 计算成果已成功交付给委托节点 [{}] ({}:{})！(状态: {}, 耗时: {}ms)",
                    task_id, target_node_name, target_ip, target_port, status, elapsed_ms
                );
            }
            Ok(resp) => {
                warn!("[COMPUTE_EXEC] 任务 [{}] 交付返回非预期状态码: {}", task_id, resp.status());
            }
            Err(e) => {
                error!("[COMPUTE_EXEC] 任务 [{}] 成果交付网络错误: {}", task_id, e);
            }
        }
    }

    /// 确定性索引与解析算子路由：仅承接文档清洗、OCR、哈希/基准等非 LLM 重计算任务
    async fn execute_operator(
        _state: Arc<DaemonState>,
        task_type: &str,
        payload: &Value,
    ) -> Result<Value> {
        match task_type {
            // [架构收敛] LLM 推理与摘要不再由 LanMesh 局域网算力池代跑，交由外部 WorkBuddy 插件自主控制 Ollama/云端模型
            "llm_generate" | "llm_summary" | "llm_extract" | "ai_query" => {
                Err(anyhow::anyhow!(
                    "LLM compute offload has been retired; use WorkBuddy plugin with lanmesh_list_ollama_endpoints instead."
                ))
            }

            // 确定性文档正文清洗与提取（anydoc）
            "doc_extract" => {
                let file_path = payload
                    .get("file_path")
                    .and_then(|p| p.as_str())
                    .ok_or_else(|| anyhow::anyhow!("Missing file_path in doc_extract payload"))?
                    .to_string();

                let extracted = tokio::task::spawn_blocking(move || {
                    let path = std::path::Path::new(&file_path);
                    mesh_core::document::parse_document_to_markdown(path)
                })
                .await
                .map_err(|e| anyhow::anyhow!("doc_extract join error: {}", e))??;

                Ok(json!({
                    "success": true,
                    "title": extracted.title,
                    "format": extracted.format,
                    "char_count": extracted.char_count,
                    "word_count": extracted.word_count,
                    "preview": extracted.preview,
                    "markdown": extracted.markdown,
                }))
            }

            // 轻量文本反转（Mock 算子与快速基准通路）
            "mock_text_reverse" => {
                let text = payload
                    .get("text")
                    .and_then(|t| t.as_str())
                    .unwrap_or_default();
                let reversed: String = text.chars().rev().collect();
                tokio::time::sleep(Duration::from_millis(50)).await;
                Ok(json!({
                    "processed": true,
                    "reversed_text": reversed,
                }))
            }

            unknown => {
                Err(anyhow::anyhow!("Unsupported deterministic compute task_type: {}", unknown))
            }
        }
    }
}
