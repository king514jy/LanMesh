use anyhow::Result;
use mesh_core::MeshDatabase;
use mesh_protocol::rest::{
    AiExecuteRequest, AiExecuteResponse, AiProviderConfig, AiQueueStatus,
};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::BinaryHeap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tracing::{info, warn};

/// 剥离 DeepSeek-R1 / Qwen 等深度思考模型输出的 `<think>...</think>` 内容
pub fn clean_think_tags(text: &str) -> String {
    let mut result = text.to_string();
    while let (Some(start), Some(end)) = (result.find("<think>"), result.find("</think>")) {
        if start < end {
            result.replace_range(start..end + 8, "");
        } else {
            break;
        }
    }
    result.trim().to_string()
}

/// 优先队列任务包裹体
struct PrioritizedAiTask {
    id: u64,
    priority: i32,
    submitted_at: Instant,
    req: AiExecuteRequest,
    tx: tokio::sync::oneshot::Sender<AiExecuteResponse>,
}

impl PartialEq for PrioritizedAiTask {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for PrioritizedAiTask {}

impl Ord for PrioritizedAiTask {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // priority 越大越优先；优先级相同时，较早提交的优先 (FIFO)
        self.priority
            .cmp(&other.priority)
            .then_with(|| other.submitted_at.cmp(&self.submitted_at))
    }
}

impl PartialOrd for PrioritizedAiTask {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// 全局统一 AI 任务调度与队列服务 (动态并发控制、防电脑卡顿、优先级插队、超时防护)
pub struct AiDispatcher {
    conn: Arc<Mutex<Connection>>,
    peers: mesh_core::PeerRegistry,
    task_counter: AtomicU64,
    queue: Arc<Mutex<BinaryHeap<PrioritizedAiTask>>>,
    notify: Arc<tokio::sync::Notify>,
    max_concurrency: Arc<AtomicUsize>,
    active_tasks: Arc<AtomicUsize>,
    current_slot: Arc<RwLock<Option<String>>>,
    current_provider: Arc<RwLock<Option<String>>>,
    current_task_started_at: Arc<RwLock<Option<Instant>>>,
    collab_completed_count: Arc<AtomicU64>,
    last_collab_completed_at: Arc<RwLock<Option<Instant>>>,
    http_client: reqwest::Client,
}

impl AiDispatcher {
    pub fn new(conn: Arc<Mutex<Connection>>, initial_concurrency: usize, peers: mesh_core::PeerRegistry) -> Arc<Self> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(300))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let concurrency = initial_concurrency.clamp(1, 8);

        let dispatcher = Arc::new(Self {
            conn,
            peers,
            task_counter: AtomicU64::new(1),
            queue: Arc::new(Mutex::new(BinaryHeap::new())),
            notify: Arc::new(tokio::sync::Notify::new()),
            max_concurrency: Arc::new(AtomicUsize::new(concurrency)),
            active_tasks: Arc::new(AtomicUsize::new(0)),
            current_slot: Arc::new(RwLock::new(None)),
            current_provider: Arc::new(RwLock::new(None)),
            current_task_started_at: Arc::new(RwLock::new(None)),
            collab_completed_count: Arc::new(AtomicU64::new(0)),
            last_collab_completed_at: Arc::new(RwLock::new(None)),
            http_client: client,
        });

        Self::start_worker(dispatcher.clone());
        dispatcher
    }

    /// 获取当前配置的最大并发任务数
    pub fn get_max_concurrency(&self) -> usize {
        self.max_concurrency.load(Ordering::SeqCst)
    }

    /// 动态热调整最大并发数 (零停机生效)
    pub fn set_max_concurrency(&self, val: usize) {
        let clamped = val.clamp(1, 8);
        self.max_concurrency.store(clamped, Ordering::SeqCst);
        info!("AiDispatcher max_concurrency updated to {}", clamped);
        self.notify.notify_waiters();
    }

    /// 向调度器投递一个 AI 执行任务并等待其排队与执行完成
    pub async fn execute(&self, req: AiExecuteRequest) -> Result<AiExecuteResponse, String> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let task_id = self.task_counter.fetch_add(1, Ordering::SeqCst);
        let task = PrioritizedAiTask {
            id: task_id,
            priority: req.priority,
            submitted_at: Instant::now(),
            req,
            tx,
        };

        {
            let mut q = self.queue.lock().unwrap();
            q.push(task);
        }
        self.notify.notify_one();

        match rx.await {
            Ok(resp) => Ok(resp),
            Err(_) => Err("AI 任务处理管道意外中断".to_string()),
        }
    }

    /// 获取当前队列的实时健康状态 (可供前端或监控观察)
    pub fn get_queue_status(&self) -> AiQueueStatus {
        let pending = {
            let q = self.queue.lock().unwrap();
            q.len()
        };
        let active = self.active_tasks.load(Ordering::SeqCst);
        let limit = self.max_concurrency.load(Ordering::SeqCst);
        let slot = self.current_slot.read().unwrap().clone();
        let provider = self.current_provider.read().unwrap().clone();

        AiQueueStatus {
            is_busy: active > 0,
            active_tasks_count: active,
            active_task_slot: slot,
            pending_tasks_count: pending,
            max_concurrency: limit,
            provider_in_use: provider,
        }
    }

    /// 获取当前正在执行任务的耗时（秒）及本轮连续协同已完成次数，用于前端平滑展示实时进展
    pub fn get_live_progress_metrics(&self) -> (f64, u64) {
        let elapsed_secs = self
            .current_task_started_at
            .read()
            .ok()
            .and_then(|g| *g)
            .map(|t| t.elapsed().as_secs_f64())
            .unwrap_or(0.0);
        let collab_done = self.collab_completed_count.load(Ordering::SeqCst);
        (elapsed_secs, collab_done)
    }

    /// 启动动态并发调度主协程
    fn start_worker(self_arc: Arc<Self>) {
        tokio::spawn(async move {
            info!(
                "LanMesh Global AI Dispatcher started (initial concurrency={}).",
                self_arc.get_max_concurrency()
            );

            loop {
                // 1. 检查当前正在执行的任务数是否已达到最大并发上限
                let current_limit = self_arc.max_concurrency.load(Ordering::SeqCst);
                let current_running = self_arc.active_tasks.load(Ordering::SeqCst);

                if current_running >= current_limit {
                    // 已达到当前许可配额，挂起等待任务完成通知
                    self_arc.notify.notified().await;
                    continue;
                }

                // 2. 检查并从优先队列中取出最高优先级的任务
                let task = {
                    let mut q = self_arc.queue.lock().unwrap();
                    q.pop()
                };

                let Some(task) = task else {
                    // 队列为空，挂起等待新任务投递
                    self_arc.notify.notified().await;
                    continue;
                };

                // 3. 占用一个并发槽位，派发独立异步 Worker 协程执行
                self_arc.active_tasks.fetch_add(1, Ordering::SeqCst);

                let worker_self = self_arc.clone();
                tokio::spawn(async move {
                    let start_time = Instant::now();
                    let is_collab = task.req.slot_id.as_deref() == Some("compute_worker");
                    if is_collab {
                        if let Ok(last) = worker_self.last_collab_completed_at.read() {
                            if let Some(t) = *last {
                                if t.elapsed() > Duration::from_secs(30) {
                                    worker_self.collab_completed_count.store(0, Ordering::SeqCst);
                                }
                            }
                        }
                    }
                    if let Ok(mut w) = worker_self.current_task_started_at.write() {
                        *w = Some(start_time);
                    }
                    if let Ok(mut w) = worker_self.current_slot.write() {
                        *w = task.req.slot_id.clone();
                    }

                    // 解析所绑定的 Provider 与模型配置
                    let (provider_cfg, model_to_use, sys_prompt_to_use) =
                        worker_self.resolve_target(&task.req);

                    if let Ok(mut w) = worker_self.current_provider.write() {
                        *w = Some(format!("{}:{}", provider_cfg.name, model_to_use));
                    }

                    // 执行模型调用
                    let resp = worker_self
                        .invoke_model(&provider_cfg, &model_to_use, sys_prompt_to_use.as_deref(), &task.req)
                        .await;

                    let elapsed_ms = start_time.elapsed().as_millis() as u64;

                    let final_res = match resp {
                        Ok(raw_output) => {
                            let clean = clean_think_tags(&raw_output);
                            AiExecuteResponse {
                                success: true,
                                output_text: clean,
                                provider_used: provider_cfg.name,
                                model_used: model_to_use,
                                elapsed_ms,
                                error: None,
                            }
                        }
                        Err(e) => {
                            warn!("AI invocation failed for slot {:?}: {}", task.req.slot_id, e);
                            AiExecuteResponse {
                                success: false,
                                output_text: String::new(),
                                provider_used: provider_cfg.name,
                                model_used: model_to_use,
                                elapsed_ms,
                                error: Some(e.to_string()),
                            }
                        }
                    };

                    // 将结果回送调用方
                    let _ = task.tx.send(final_res);

                    if is_collab {
                        worker_self.collab_completed_count.fetch_add(1, Ordering::SeqCst);
                        if let Ok(mut w) = worker_self.last_collab_completed_at.write() {
                            *w = Some(Instant::now());
                        }
                    }

                    // 任务执行完毕，释放并发槽位，并唤醒调度主循环派发下一任务
                    let remaining = worker_self.active_tasks.fetch_sub(1, Ordering::SeqCst) - 1;
                    if remaining == 0 {
                        if let Ok(mut w) = worker_self.current_slot.write() {
                            *w = None;
                        }
                        if let Ok(mut w) = worker_self.current_provider.write() {
                            *w = None;
                        }
                        if let Ok(mut w) = worker_self.current_task_started_at.write() {
                            *w = None;
                        }
                    }
                    worker_self.notify.notify_one();
                });
            }
        });
    }

    /// 解析具体的 Provider 配置、模型与系统提示词
    fn resolve_target(&self, req: &AiExecuteRequest) -> (AiProviderConfig, String, Option<String>) {
        let conn_guard = self.conn.lock().unwrap();

        // A. 🌟 优先检查显式指定的 provider_id (如调用方明确指定调度至局域网算力节点 "peer:..." 或特定引擎)
        if let Some(ref pid) = req.provider_id {
            if pid.starts_with("peer:") {
                let peer_node_id = pid.trim_start_matches("peer:");
                if let Some(peer) = self.peers.get_peers().into_iter().find(|p| p.node_id == peer_node_id) {
                    return (
                        AiProviderConfig {
                            id: pid.clone(),
                            name: format!("局域网算力节点 ({})", peer.name),
                            driver_type: "peer".to_string(),
                            base_url: Some(format!("http://{}:{}", peer.ip, peer.port)),
                            api_key: None,
                            enabled: true,
                            custom_headers: None,
                            timeout_ms: 120000,
                            tags: vec![],
                            created_at: 0,
                        },
                        req.model_name.clone().unwrap_or_else(|| "lan_compute_worker".to_string()),
                        req.system_prompt.clone(),
                    );
                }
            }
            if let Ok(Some(provider)) = MeshDatabase::get_ai_provider(&conn_guard, pid) {
                let model = req.model_name.clone().unwrap_or_default();
                return (provider, model, req.system_prompt.clone());
            }
        }

        // B. 若未显式指定 provider_id，则检查 slot_id 槽位绑定
        if let Some(ref slot_id) = req.slot_id {
            if let Ok(Some(binding)) = MeshDatabase::get_ai_slot_binding(&conn_guard, slot_id) {
                if binding.provider_id.starts_with("peer:") {
                    let peer_node_id = binding.provider_id.trim_start_matches("peer:");
                    if let Some(peer) = self.peers.get_peers().into_iter().find(|p| p.node_id == peer_node_id) {
                        return (
                            AiProviderConfig {
                                id: binding.provider_id.clone(),
                                name: format!("局域网算力节点 ({})", peer.name),
                                driver_type: "peer".to_string(),
                                base_url: Some(format!("http://{}:{}", peer.ip, peer.port)),
                                api_key: None,
                                enabled: true,
                                custom_headers: None,
                                timeout_ms: 120000,
                                tags: vec![],
                                created_at: 0,
                            },
                            if binding.model_name.is_empty() { "lan_compute_worker".to_string() } else { binding.model_name.clone() },
                            req.system_prompt.clone().or(binding.system_prompt),
                        );
                    }
                }
                if let Ok(Some(provider)) = MeshDatabase::get_ai_provider(&conn_guard, &binding.provider_id) {
                    if provider.enabled {
                        let model = req
                            .model_name
                            .clone()
                            .unwrap_or_else(|| binding.model_name.clone());
                        let sys = req
                            .system_prompt
                            .clone()
                            .or_else(|| binding.system_prompt.clone());
                        return (provider, model, sys);
                    }
                }
            }
        }

        // C. 查找第一个已启用的本地第三方提供商
        if let Ok(list) = MeshDatabase::list_ai_providers(&conn_guard) {
            if let Some(active) = list.into_iter().find(|p| p.enabled && p.id != "provider_embedded_onnx") {
                let model = req.model_name.clone().unwrap_or_default();
                return (active, model, req.system_prompt.clone());
            }
        }

        // D. 检查局域网内是否有在线且已开启帮忙加速的算力节点 (例如配置了 2060 的对端电脑)
        for peer in self.peers.get_peers() {
            if let Some(ref cw) = peer.capabilities.compute_worker {
                if cw.enabled {
                    info!("[AiDispatcher] 本地无可用模型，自动路由至局域网算力节点 [{}] ({}:{}) 协同加速", peer.name, peer.ip, peer.port);
                    return (
                        AiProviderConfig {
                            id: format!("peer:{}", peer.node_id),
                            name: format!("局域网算力节点 ({})", peer.name),
                            driver_type: "peer".to_string(),
                            base_url: Some(format!("http://{}:{}", peer.ip, peer.port)),
                            api_key: None,
                            enabled: true,
                            custom_headers: None,
                            timeout_ms: 120000,
                            tags: vec![],
                            created_at: 0,
                        },
                        req.model_name.clone().unwrap_or_else(|| "lan_compute_worker".to_string()),
                        req.system_prompt.clone(),
                    );
                }
            }
        }

        // E. 默认本地 Ollama 兜底
        (
            AiProviderConfig {
                id: "provider_ollama_fallback".to_string(),
                name: "本地 Ollama (默认)".to_string(),
                driver_type: "ollama".to_string(),
                base_url: Some("http://127.0.0.1:11434".to_string()),
                api_key: None,
                enabled: true,
                custom_headers: None,
                timeout_ms: 45000,
                tags: vec![],
                created_at: 0,
            },
            req.model_name.clone().unwrap_or_default(),
            req.system_prompt.clone(),
        )
    }

    /// 调用具体模型驱动 (Ollama / OpenAI 兼容接口)
    async fn invoke_model(
        &self,
        provider: &AiProviderConfig,
        model: &str,
        system_prompt: Option<&str>,
        req: &AiExecuteRequest,
    ) -> Result<String> {
        info!(
            "[AiDispatcher] Invoking model '{}' via provider '{}' ({})",
            model,
            provider.name,
            provider.base_url.as_deref().unwrap_or("default")
        );
        match provider.driver_type.as_str() {
            "ollama" => {
                let base = provider
                    .base_url
                    .as_deref()
                    .unwrap_or("http://127.0.0.1:11434")
                    .trim_end_matches('/');

                // 如果 model 为空或占位标记，先动态嗅探 Ollama 本地安装的第一个模型
                let mut resolved_model = if model.trim().is_empty() || model == "lan_compute_worker" {
                    self.fetch_first_available_ollama_model(base).await?
                } else {
                    model.to_string()
                };

                let url = format!("{}/api/chat", base);
                let mut messages = Vec::new();
                if let Some(sys) = system_prompt {
                    if !sys.trim().is_empty() {
                        messages.push(json!({ "role": "system", "content": sys }));
                    }
                }
                messages.push(json!({ "role": "user", "content": req.prompt }));

                let mut body = json!({
                    "model": resolved_model,
                    "messages": messages,
                    "stream": false,
                });

                if let Some(temp) = req.temperature {
                    body["options"] = json!({ "temperature": temp });
                }

                let timeout = Duration::from_millis(provider.timeout_ms.max(10000));
                let resp = self
                    .http_client
                    .post(&url)
                    .timeout(timeout)
                    .json(&body)
                    .send()
                    .await?;

                // 容错处理：如果指定的模型在本地 Ollama 未下载 (404 Not Found)，自动探测本地已安装的第一个模型进行重试
                let final_resp = if !resp.status().is_success() && resp.status() == reqwest::StatusCode::NOT_FOUND {
                    let err_txt = resp.text().await.unwrap_or_default();
                    if err_txt.contains("not found") {
                        if let Ok(fallback_model) = self.fetch_first_available_ollama_model(base).await {
                            if fallback_model != resolved_model {
                                tracing::warn!(
                                    "[AiDispatcher] 模型 '{}' 在本地 Ollama 中未找到，自动回退降级到本地已安装的 '{}'",
                                    resolved_model,
                                    fallback_model
                                );
                                resolved_model = fallback_model;
                                body["model"] = json!(resolved_model);
                                let retry_resp = self
                                    .http_client
                                    .post(&url)
                                    .timeout(timeout)
                                    .json(&body)
                                    .send()
                                    .await?;
                                if !retry_resp.status().is_success() {
                                    let status = retry_resp.status();
                                    let retry_err = retry_resp.text().await.unwrap_or_default();
                                    anyhow::bail!("Ollama error ({}): {}", status, retry_err);
                                }
                                retry_resp
                            } else {
                                anyhow::bail!("Ollama error (404): {}", err_txt);
                            }
                        } else {
                            anyhow::bail!("Ollama error (404): {}", err_txt);
                        }
                    } else {
                        anyhow::bail!("Ollama error (404): {}", err_txt);
                    }
                } else if !resp.status().is_success() {
                    let status = resp.status();
                    let err_txt = resp.text().await.unwrap_or_default();
                    anyhow::bail!("Ollama error ({}): {}", status, err_txt);
                } else {
                    resp
                };

                let json_res: Value = final_resp.json().await?;
                let content = json_res["message"]["content"]
                    .as_str()
                    .or_else(|| json_res["response"].as_str())
                    .unwrap_or_default();

                Ok(content.to_string())
            }

            "openai_compatible" => {
                let base = provider
                    .base_url
                    .as_deref()
                    .unwrap_or("https://api.openai.com/v1")
                    .trim_end_matches('/');
                let url = format!("{}/chat/completions", base);

                let mut messages = Vec::new();
                if let Some(sys) = system_prompt {
                    if !sys.trim().is_empty() {
                        messages.push(json!({ "role": "system", "content": sys }));
                    }
                }
                messages.push(json!({ "role": "user", "content": req.prompt }));

                let target_model = if model.trim().is_empty() || model == "lan_compute_worker" {
                    "gpt-3.5-turbo"
                } else {
                    model
                };

                let mut body = json!({
                    "model": target_model,
                    "messages": messages,
                });

                if let Some(temp) = req.temperature {
                    body["temperature"] = json!(temp);
                }
                if let Some(tokens) = req.max_tokens {
                    body["max_tokens"] = json!(tokens);
                }

                let mut req_builder = self
                    .http_client
                    .post(&url)
                    .timeout(Duration::from_millis(provider.timeout_ms.max(10000)))
                    .json(&body);

                if let Some(ref key) = provider.api_key {
                    if !key.trim().is_empty() {
                        req_builder = req_builder.header("Authorization", format!("Bearer {}", key.trim()));
                    }
                }

                let resp = req_builder.send().await?;
                if !resp.status().is_success() {
                    let status = resp.status();
                    let err_txt = resp.text().await.unwrap_or_default();
                    anyhow::bail!("OpenAI API error ({}): {}", status, err_txt);
                }

                let json_res: Value = resp.json().await?;
                let content = json_res["choices"][0]["message"]["content"]
                    .as_str()
                    .unwrap_or_default();

                Ok(content.to_string())
            }

            "peer" => {
                let base = provider
                    .base_url
                    .as_deref()
                    .ok_or_else(|| anyhow::anyhow!("Peer base_url missing"))?;
                let url = format!("{}/api/v1/ai/execute", base.trim_end_matches('/'));

                info!(
                    "[AiDispatcher] 🚀 正在将 AI 任务调度至局域网算力节点 [{}] ({}) 协同加速计算...",
                    provider.name, url
                );

                let remote_req = AiExecuteRequest {
                    slot_id: req.slot_id.clone(),
                    provider_id: None, // 让对端使用其自身最佳算力/模型
                    model_name: if model == "lan_compute_worker" || model.is_empty() { None } else { Some(model.to_string()) },
                    prompt: req.prompt.clone(),
                    system_prompt: system_prompt.map(|s| s.to_string()),
                    priority: req.priority,
                    temperature: req.temperature,
                    max_tokens: req.max_tokens,
                };

                let timeout = Duration::from_millis(provider.timeout_ms.max(180000));
                let resp = self
                    .http_client
                    .post(&url)
                    .timeout(timeout)
                    .json(&remote_req)
                    .send()
                    .await
                    .map_err(|e| anyhow::anyhow!("局域网算力节点通信失败: {}", e))?;

                if !resp.status().is_success() {
                    let status = resp.status();
                    let err_txt = resp.text().await.unwrap_or_default();
                    anyhow::bail!("对端算力节点返回错误 ({}): {}", status, err_txt);
                }

                let api_res: mesh_protocol::rest::ApiResponse<AiExecuteResponse> = resp
                    .json()
                    .await
                    .map_err(|e| anyhow::anyhow!("解析对端算力结果失败: {}", e))?;

                if let Some(data) = api_res.data {
                    if data.success {
                        info!(
                            "[AiDispatcher] ★ 局域网算力节点 [{}] 协同计算成功完成！耗时: {}ms, 使用模型: {}",
                            provider.name, data.elapsed_ms, data.model_used
                        );
                        Ok(data.output_text)
                    } else {
                        anyhow::bail!("对端算力执行失败: {:?}", data.error)
                    }
                } else {
                    anyhow::bail!("对端返回空数据")
                }
            }

            other => {
                anyhow::bail!("Unsupported AI driver type: {}", other);
            }
        }
    }

    /// 嗅探本地 Ollama 的第一个可用模型
    async fn fetch_first_available_ollama_model(&self, base_url: &str) -> Result<String> {
        let url = format!("{}/api/tags", base_url);
        let resp = self
            .http_client
            .get(&url)
            .timeout(Duration::from_secs(3))
            .send()
            .await?;

        if resp.status().is_success() {
            let json: Value = resp.json().await?;
            if let Some(models) = json.get("models").and_then(|m| m.as_array()) {
                if let Some(first) = models.first() {
                    if let Some(name) = first.get("name").and_then(|n| n.as_str()) {
                        return Ok(name.to_string());
                    }
                }
            }
        }

        anyhow::bail!("No available models found in local Ollama ({})", base_url)
    }
}
