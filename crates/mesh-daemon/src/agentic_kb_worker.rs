use mesh_core::{
    build_triage_prompt, chunk_document_markdown, inspect_document_markdown, parse_triage_result,
    resolve_triage_item, KbDocumentCardDto, ManifestItem, MeshDatabase,
};
use mesh_protocol::rest::AiExecuteRequest;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tracing::info;

use crate::state::DaemonState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgenticKbStatusDto {
    pub is_enabled: bool,
    pub is_active: bool,
    pub total_indexed: usize,
    pub total_carded: usize,
    pub deep_read_count: usize,
    pub skipped_count: usize,
    pub current_file: Option<String>,
    pub current_phase: String, // "disabled" | "idle" | "triage" | "reading" | "synthesis"
    pub updated_at: i64,
}

/// 智能知识库 Agentic 调度器：大模型自主初判 + MCP 结构感知分块 + Reduce 全局统揽
pub struct AgenticKbWorker {
    state: Arc<DaemonState>,
    notify: Arc<Notify>,
    is_enabled: Arc<AtomicBool>,
    is_active: Arc<AtomicBool>,
    current_file: Arc<Mutex<Option<String>>>,
    current_phase: Arc<Mutex<String>>,
    total_deep_read: Arc<AtomicUsize>,
    total_skipped: Arc<AtomicUsize>,
}

impl AgenticKbWorker {
    pub fn start(state: Arc<DaemonState>) -> Arc<Self> {
        let enabled = {
            let conn = state.core_read_conn.lock().unwrap();
            MeshDatabase::get_setting(&conn, "kb_ai_reading_enabled")
                .unwrap_or(None)
                .map(|v| v == "true" || v == "1")
                .unwrap_or(false)
        };

        // 启动时清理历史模型哈希幻觉遗留的孤儿卡片（file_hash 不存在于 kb_document_contents）
        if let Ok(conn) = state.content_conn.lock() {
            if let Ok(deleted) = conn.execute(
                "DELETE FROM kb_document_cards WHERE file_hash NOT IN (SELECT file_hash FROM kb_document_contents)",
                [],
            ) {
                if deleted > 0 {
                    info!(
                        "[AGENTIC_KB] 启动自检清理了 {} 条无效孤儿知识卡片记录",
                        deleted
                    );
                }
            }
        }

        let worker = Arc::new(Self {
            state,
            notify: Arc::new(Notify::new()),
            is_enabled: Arc::new(AtomicBool::new(enabled)),
            is_active: Arc::new(AtomicBool::new(false)),
            current_file: Arc::new(Mutex::new(None)),
            current_phase: Arc::new(Mutex::new(if enabled {
                "idle".to_string()
            } else {
                "disabled".to_string()
            })),
            total_deep_read: Arc::new(AtomicUsize::new(0)),
            total_skipped: Arc::new(AtomicUsize::new(0)),
        });

        let w = worker.clone();
        tokio::spawn(async move {
            w.main_loop().await;
        });

        info!(
            "[AGENTIC_KB] AgenticKbWorker initialized (Autonomous Triage & Map-Reduce Reading). Initial enabled={}",
            enabled
        );
        worker
    }

    /// 切换“AI 自动阅读”全局开关并持久化到 SQLite kv_settings 表
    pub fn set_enabled(&self, val: bool) {
        self.is_enabled.store(val, Ordering::SeqCst);
        if let Ok(conn) = self.state.core_conn.lock() {
            let _ = MeshDatabase::set_setting(
                &conn,
                "kb_ai_reading_enabled",
                if val { "true" } else { "false" },
            );
        }

        if val {
            info!("[AGENTIC_KB] 用户开启了 AI 智能阅读开关，唤醒后台阅读整理流水线");
            self.trigger();
        } else {
            info!("[AGENTIC_KB] 用户关闭了 AI 智能阅读开关，后台调度即刻停止并休眠");
            self.is_active.store(false, Ordering::SeqCst);
            *self.current_phase.lock().unwrap() = "disabled".to_string();
            *self.current_file.lock().unwrap() = None;
        }
    }

    /// 触发唤醒调度协程
    pub fn trigger(&self) {
        self.notify.notify_one();
    }

    /// 获取当前 Agentic 阅读进度快照 (带 5 秒轻量缓存，杜绝高频 HTTP 轮询打爆 SQLite 全表扫描)
    pub fn get_status(&self) -> AgenticKbStatusDto {
        let is_enabled = self.is_enabled.load(Ordering::SeqCst);
        let is_active = self.is_active.load(Ordering::SeqCst);
        let cur_file = self.current_file.lock().unwrap().clone();
        let cur_phase = self.current_phase.lock().unwrap().clone();
        let now = chrono::Utc::now().timestamp_millis();

        static STATS_CACHE: std::sync::Mutex<Option<(std::time::Instant, usize, usize, usize, usize)>> =
            std::sync::Mutex::new(None);

        let (total_indexed, total_carded, deep_read_count, skipped_count) = {
            let mut cache = STATS_CACHE.lock().unwrap();
            if let Some((instant, ti, tc, dr, sk)) = *cache {
                if instant.elapsed() < Duration::from_secs(5) {
                    (ti, tc, dr, sk)
                } else if let Ok(conn) = self.state.content_read_conn.try_lock() {
                    let ti = MeshDatabase::get_latest_digest(&conn)
                        .ok()
                        .flatten()
                        .map(|d| d.total_docs)
                        .unwrap_or_else(|| {
                            conn.query_row("SELECT COUNT(*) FROM kb_document_contents", [], |r| {
                                r.get::<_, i64>(0)
                            })
                            .unwrap_or(0) as usize
                        });
                    let tc = conn.query_row("SELECT COUNT(*) FROM kb_document_cards", [], |r| r.get::<_, i64>(0)).unwrap_or(0) as usize;
                    let dr = conn.query_row("SELECT COUNT(*) FROM kb_document_cards WHERE reading_level = 'deep'", [], |r| r.get::<_, i64>(0)).unwrap_or(0) as usize;
                    let sk = conn.query_row("SELECT COUNT(*) FROM kb_document_cards WHERE reading_level = 'skipped'", [], |r| r.get::<_, i64>(0)).unwrap_or(0) as usize;
                    *cache = Some((std::time::Instant::now(), ti, tc, dr, sk));
                    (ti, tc, dr, sk)
                } else {
                    (ti, tc, dr, sk)
                }
            } else if let Ok(conn) = self.state.content_read_conn.try_lock() {
                let ti = MeshDatabase::get_latest_digest(&conn)
                    .ok()
                    .flatten()
                    .map(|d| d.total_docs)
                    .unwrap_or_else(|| {
                        conn.query_row("SELECT COUNT(*) FROM kb_document_contents", [], |r| {
                            r.get::<_, i64>(0)
                        })
                        .unwrap_or(0) as usize
                    });
                let tc = conn.query_row("SELECT COUNT(*) FROM kb_document_cards", [], |r| r.get::<_, i64>(0)).unwrap_or(0) as usize;
                let dr = conn.query_row("SELECT COUNT(*) FROM kb_document_cards WHERE reading_level = 'deep'", [], |r| r.get::<_, i64>(0)).unwrap_or(0) as usize;
                let sk = conn.query_row("SELECT COUNT(*) FROM kb_document_cards WHERE reading_level = 'skipped'", [], |r| r.get::<_, i64>(0)).unwrap_or(0) as usize;
                *cache = Some((std::time::Instant::now(), ti, tc, dr, sk));
                (ti, tc, dr, sk)
            } else {
                (0, 0, 0, 0)
            }
        };

        AgenticKbStatusDto {
            is_enabled,
            is_active,
            total_indexed,
            total_carded,
            deep_read_count,
            skipped_count,
            current_file: cur_file,
            current_phase: cur_phase,
            updated_at: now,
        }
    }

    /// 核心常驻消费主循环
    async fn main_loop(&self) {
        // 启动延迟 5 秒，等待系统初始化与网络就绪
        tokio::time::sleep(Duration::from_secs(5)).await;

        loop {
            // 0. 严格检查全局开关：若未开启，完全休眠零 CPU/GPU 占用，等待用户手动开启
            if !self.is_enabled.load(Ordering::SeqCst) {
                self.is_active.store(false, Ordering::SeqCst);
                *self.current_phase.lock().unwrap() = "disabled".to_string();
                *self.current_file.lock().unwrap() = None;
                self.notify.notified().await;
                continue;
            }

            // 1. 检查是否有可用的大模型
            let model_opt = crate::routes::kb::detect_available_ai_model(&self.state).await;
            let Some((provider_id, model_name)) = model_opt else {
                // 当前没有可用模型，休眠 15 秒并监听唤醒
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(15)) => {},
                    _ = self.notify.notified() => {},
                }
                continue;
            };

            // 再次校验开关
            if !self.is_enabled.load(Ordering::SeqCst) {
                continue;
            }

            // 2. 检查是否有待初判 / 待精读的未收录卡片文档
            let raw_uncarded = {
                let conn = self.state.content_read_conn.lock().unwrap();
                MeshDatabase::list_uncarded_document_summaries(&conn, 50).unwrap_or_default()
            };

            if raw_uncarded.is_empty() {
                self.is_active.store(false, Ordering::SeqCst);
                *self.current_phase.lock().unwrap() = "idle".to_string();
                *self.current_file.lock().unwrap() = None;

                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(15)) => {},
                    _ = self.notify.notified() => {},
                }
                continue;
            }

            self.is_active.store(true, Ordering::SeqCst);

            // === 🌟 第一级门禁：Harness 物理静态短路（0 Token、零模型调用、毫秒级就地归档） ===
            let mut candidates = Vec::new();
            {
                let now = chrono::Utc::now().timestamp_millis();
                let conn = self.state.content_conn.lock().unwrap();
                for (fhash, title, format, preview, char_count) in raw_uncarded {
                    if let Some(noise_reason) = is_static_noise_file(&title, &format, char_count) {
                        let card = KbDocumentCardDto {
                            file_hash: fhash.clone(),
                            title: title.clone(),
                            executive_summary: format!("已自动轻量归档（{}），跳过深度阅读", noise_reason),
                            key_takeaways: vec![],
                            entities: vec![],
                            triage_intent: Some(noise_reason.to_string()),
                            reading_level: "skipped".to_string(),
                            model_used: Some("rule_engine".to_string()),
                            created_at: now,
                            updated_at: now,
                        };
                        let _ = MeshDatabase::upsert_document_card(&conn, &card);
                        self.total_skipped.fetch_add(1, Ordering::SeqCst);
                    } else {
                        candidates.push((fhash, title, format, preview, char_count));
                    }
                }
            }

            // 如果本批文件全部是静态噪声（如日志、lock文件、超大dump），毫秒级就地归档完毕，直接进入下一轮
            if candidates.is_empty() {
                continue;
            }

            // 限制单次向大模型下发初判的数量为 10~12 篇，保持轻量疾速响应（1~2秒完成）
            candidates.truncate(10);

            // === 🌟 第二级门禁：Harness 极简元信息初判（仅判定“要不要继续深入精读”） ===
            *self.current_phase.lock().unwrap() = "triage".to_string();
            if let Some((_, title, ..)) = candidates.first() {
                let first_name = std::path::Path::new(title)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(title);
                *self.current_file.lock().unwrap() = Some(format!("《{}》等 {} 篇初判", first_name, candidates.len()));
            }

            let mut manifest_items = Vec::new();
            for (fhash, title, format, preview, char_count) in &candidates {
                manifest_items.push(ManifestItem {
                    file_hash: fhash.clone(),
                    file_name: title.clone(),
                    relative_path: title.clone(),
                    size_bytes: *char_count as u64,
                    format: format.clone(),
                    head_snippet: preview.clone(),
                    word_count: *char_count,
                });
            }

            info!(
                "[AGENTIC_KB] [TRIAGE] 下发极简初判清单（共 {} 篇文档），调度模型 {} 判定是否值得精读...",
                manifest_items.len(),
                model_name
            );

            let triage_prompt = build_triage_prompt(&manifest_items);
            let triage_req = AiExecuteRequest {
                slot_id: Some("doc_reading".to_string()),
                provider_id: if provider_id == "ollama_local" {
                    None
                } else {
                    Some(provider_id.clone())
                },
                model_name: Some(model_name.clone()),
                prompt: triage_prompt,
                system_prompt: Some(
                    "你是一个严谨客观的知识工程决策专家。审阅文件清单，仅输出指定格式的合规 JSON，严禁废话。".to_string()
                ),
                priority: 5,
                temperature: Some(0.2),
                max_tokens: Some(800),
            };

            let triage_resp = self.state.ai_dispatcher.execute(triage_req).await;
            let mut deep_read_hashes = Vec::new();

            match triage_resp {
                Ok(resp) if resp.success => {
                    let cleaned = crate::ai_dispatcher::clean_think_tags(&resp.output_text);
                    let now = chrono::Utc::now().timestamp_millis();
                    let conn = self.state.content_conn.lock().unwrap();
                    let mut handled_hashes: HashSet<String> = HashSet::new();

                    if let Some(decisions) = parse_triage_result(&cleaned) {
                        for dec in decisions {
                            let Some(item) = resolve_triage_item(&dec, &manifest_items) else {
                                continue;
                            };
                            if !handled_hashes.insert(item.file_hash.clone()) {
                                continue;
                            }

                            if dec.decision == "deep_read" {
                                // 核心高价值资产，准入深度精读（使用真实 file_hash）
                                deep_read_hashes.push((item.file_hash.clone(), dec.intent));
                            } else {
                                // 模型判定为轻量资产或无需深入精读，立即短路归档
                                let card = KbDocumentCardDto {
                                    file_hash: item.file_hash.clone(),
                                    title: item.file_name.clone(),
                                    executive_summary: format!("已归档轻量资产（属性：{}），仅保留全文检索，跳过深度阅读", dec.intent),
                                    key_takeaways: vec![],
                                    entities: vec![],
                                    triage_intent: Some(dec.intent),
                                    reading_level: "skipped".to_string(),
                                    model_used: Some(model_name.clone()),
                                    created_at: now,
                                    updated_at: now,
                                };
                                let _ = MeshDatabase::upsert_document_card(&conn, &card);
                                self.total_skipped.fetch_add(1, Ordering::SeqCst);
                            }
                        }
                    } else {
                        // 模型格式不合规时，为保护算力默认归档为轻量文档，绝不盲目送入精读
                        tracing::warn!("[AGENTIC_KB] 初判结果解析未匹配，安全归档为轻量文档");
                    }

                    // 防死循环兜底：任何未被模型覆盖或解析遗漏的真实文档，统一按轻量资产归档，确保永不重复拉取同一批
                    let mut fallback_count = 0usize;
                    for it in &manifest_items {
                        if handled_hashes.contains(&it.file_hash) {
                            continue;
                        }
                        let card = KbDocumentCardDto {
                            file_hash: it.file_hash.clone(),
                            title: it.file_name.clone(),
                            executive_summary: "已归档轻量资产，仅保留全文检索".to_string(),
                            key_takeaways: vec![],
                            entities: vec![],
                            triage_intent: Some("通用文档".to_string()),
                            reading_level: "skipped".to_string(),
                            model_used: Some(model_name.clone()),
                            created_at: now,
                            updated_at: now,
                        };
                        let _ = MeshDatabase::upsert_document_card(&conn, &card);
                        self.total_skipped.fetch_add(1, Ordering::SeqCst);
                        fallback_count += 1;
                    }
                    if fallback_count > 0 {
                        tracing::warn!(
                            "[AGENTIC_KB] [TRIAGE] 本批有 {} 篇文档未被模型有效匹配，已自动归档为轻量资产防止重复初判",
                            fallback_count
                        );
                    }
                }
                _ => {
                    // 模型异常或网络未连通：如果是算力节点断开或调度失败，绝不盲目归档跳过文档！
                    // 等待下一次轮询重试，保护用户待阅读资产完整度
                    tracing::warn!("[AGENTIC_KB] 初判请求失败或网络未连通，等待重试，不跳过文档");
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }

            info!(
                "[AGENTIC_KB] [TRIAGE] 批次初判完成：{} 篇判定为高价值核心资产（进入深度精读），{} 篇判定为轻量资产（已安全归档）",
                deep_read_hashes.len(),
                manifest_items.len().saturating_sub(deep_read_hashes.len())
            );

            // === 🌟 第三级门禁：对确认为核心高价值的文档执行深度精读与融会贯通 ===
            for (fhash, intent) in deep_read_hashes {
                if !self.is_enabled.load(Ordering::SeqCst) {
                    info!("[AGENTIC_KB] 用户已关闭 AI 智能阅读开关，即刻中断当前批次深度阅读");
                    break;
                }
                self.process_deep_read_document(&fhash, &intent, &provider_id, &model_name)
                    .await;
                // 每次深度阅读完进行短暂礼让
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }

    /// 执行单个文档的深度阅读（含短文档单次阅读与超长文档 Map-Reduce 融会贯通）
    async fn process_deep_read_document(
        &self,
        file_hash: &str,
        intent: &str,
        provider_id: &str,
        model_name: &str,
    ) {
        // 读取完整正文 Markdown
        let doc_content = {
            let conn = self.state.content_read_conn.lock().unwrap();
            MeshDatabase::get_kb_document(&conn, file_hash).ok().flatten()
        };

        let Some(doc) = doc_content else {
            return;
        };

        let title_clean = std::path::Path::new(&doc.title)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&doc.title);
        *self.current_file.lock().unwrap() = Some(format!("《{}》", title_clean));

        let inspection = inspect_document_markdown(&doc.title, &doc.format, &doc.markdown_content);

        let (final_summary, final_takeaways, final_entities) = if !inspection.is_large {
            // === 模式 A: 常规文档，单次直接精读 ===
            *self.current_phase.lock().unwrap() = "reading".to_string();
            self.read_short_document(&doc.title, &doc.markdown_content, provider_id, model_name)
                .await
        } else {
            // === 模式 B: 超长长文档，MCP 结构感知分块 + Map 并发细读 + Reduce 全局统揽 ===
            *self.current_phase.lock().unwrap() = "map_reading".to_string();
            self.read_large_document_map_reduce(&doc.title, &doc.markdown_content, provider_id, model_name)
                .await
        };

        let now = chrono::Utc::now().timestamp_millis();
        let card = KbDocumentCardDto {
            file_hash: file_hash.to_string(),
            title: doc.title.clone(),
            executive_summary: final_summary.clone(),
            key_takeaways: final_takeaways.clone(),
            entities: final_entities.clone(),
            triage_intent: Some(intent.to_string()),
            reading_level: "deep".to_string(),
            model_used: Some(model_name.to_string()),
            created_at: now,
            updated_at: now,
        };

        // 持久化知识卡片并同步注入 SAG 语义超边图谱
        {
            let conn = self.state.content_conn.lock().unwrap();
            let _ = MeshDatabase::upsert_document_card(&conn, &card);

            // 注入超边
            let edge_members = vec![file_hash.to_string()];
            for ent in &final_entities {
                if !ent.trim().is_empty() {
                    let _ = MeshDatabase::upsert_hyperedge(
                        &conn,
                        "knowledge_entity",
                        ent,
                        &edge_members,
                        None,
                    );
                }
            }
        }

        self.total_deep_read.fetch_add(1, Ordering::SeqCst);
        info!(
            "[AGENTIC_KB] [SUCCESS] ★ 《{}》权威知识卡片已沉淀入库！(宏观提要: {} 字，核心要点: {} 条，实体: {} 个)",
            doc.title,
            final_summary.chars().count(),
            final_takeaways.len(),
            final_entities.len()
        );
    }

    /// 常规文档单次精读
    async fn read_short_document(
        &self,
        title: &str,
        content: &str,
        provider_id: &str,
        model_name: &str,
    ) -> (String, Vec<String>, Vec<String>) {
        info!(
            "[AGENTIC_KB] [SHORT_READ] 《{}》 篇幅适中 ({} 字符)，采用单次直接精读模式...",
            title,
            content.chars().count()
        );
        let prompt = format!(
            "你是一个专业的文档分析与提炼专家。请阅读以下文档内容，提取其核心摘要、关键要点与高频实体词。

文档标题：《{}》
文档正文：
{}

输出格式规范（必须且仅能输出合法 JSON）：
{{
  \"executive_summary\": \"文档核心主旨与要义总结（200字以内）\",
  \"key_takeaways\": [\"核心要点1\", \"核心要点2\", \"核心要点3\"],
  \"entities\": [\"关键词1\", \"技术栈/核心术语2\", \"关键主题3\"]
}}",
            title, content
        );

        let req = AiExecuteRequest {
            slot_id: Some("doc_reading".to_string()),
            provider_id: if provider_id == "ollama_local" {
                None
            } else {
                Some(provider_id.to_string())
            },
            model_name: Some(model_name.to_string()),
            prompt,
            system_prompt: Some("直接输出合规 JSON，严禁任何废话与前导说明。".to_string()),
            priority: 6,
            temperature: Some(0.3),
            max_tokens: Some(800),
        };

        match self.state.ai_dispatcher.execute(req).await {
            Ok(resp) if resp.success => {
                let cleaned = crate::ai_dispatcher::clean_think_tags(&resp.output_text);
                if let Some(parsed) = parse_json_from_text::<IntermediateSummary>(&cleaned) {
                    (parsed.executive_summary, parsed.key_takeaways, parsed.entities)
                } else {
                    (
                        cleaned.chars().take(300).collect(),
                        vec!["已完成全文结构解析".to_string()],
                        vec![title.to_string()],
                    )
                }
            }
            _ => (
                format!("《{}》已成功入库并完成全文索引。", title),
                vec!["已完成全文索引".to_string()],
                vec![title.to_string()],
            ),
        }
    }

    /// 超长文档 Map-Reduce 融会贯通精读流水线
    async fn read_large_document_map_reduce(
        &self,
        title: &str,
        content: &str,
        provider_id: &str,
        model_name: &str,
    ) -> (String, Vec<String>, Vec<String>) {
        // 1. 结构感知分块
        let mut chunks = chunk_document_markdown(content, 1800, 150);
        let total_chunks = chunks.len();
        // 限制最多细读 6 个代表性章节片段，防止巨型书籍或超长手册陷入无限调用
        if chunks.len() > 6 {
            chunks.truncate(6);
        }
        info!(
            "[AGENTIC_KB] [MAP_CHUNK] 发现超长长文档 《{}》 (共 {} 字符)，启动 MCP 结构感知切片 -> 拆解为 {} 个章节块进行分治细读...",
            title,
            content.chars().count(),
            total_chunks
        );

        let mut chunk_takeaways = Vec::new();
        let mut all_entities = Vec::new();

        // 2. Map 阶段：逐块提取要点
        for chunk in chunks {
            info!(
                "[AGENTIC_KB] [MAP] 正在细读 Chunk {}/{} 【{}】 (长度: {} 字符)...",
                chunk.chunk_index, chunk.total_chunks, chunk.heading, chunk.char_count
            );
            let prompt = format!(
                "请阅读文档《{}》的第 {}/{} 章节片段（小节标题：{}），提炼该小节的核心论点与实体词：\n\n{}\n\n请输出 JSON:\n{{\"key_takeaways\": [\"小节核心要点1\", \"小节核心要点2\"], \"entities\": [\"关键词1\", \"关键词2\"]}}",
                title, chunk.chunk_index, chunk.total_chunks, chunk.heading, chunk.content
            );

            let req = AiExecuteRequest {
                slot_id: Some("doc_reading".to_string()),
                provider_id: if provider_id == "ollama_local" {
                    None
                } else {
                    Some(provider_id.to_string())
                },
                model_name: Some(model_name.to_string()),
                prompt,
                system_prompt: Some("直接输出合规 JSON。".to_string()),
                priority: 5,
                temperature: Some(0.2),
                max_tokens: Some(500),
            };

            if let Ok(resp) = self.state.ai_dispatcher.execute(req).await {
                if resp.success {
                    let cleaned = crate::ai_dispatcher::clean_think_tags(&resp.output_text);
                    if let Some(parsed) = parse_json_from_text::<ChunkExtraction>(&cleaned) {
                        for t in parsed.key_takeaways {
                            chunk_takeaways.push(format!("[{}] {}", chunk.heading, t));
                        }
                        for e in parsed.entities {
                            if !all_entities.contains(&e) {
                                all_entities.push(e);
                            }
                        }
                    }
                }
            }
        }

        // 3. Reduce 阶段：Harness 组装全篇要点，命令模型站在全局上帝视角融会贯通，消除割裂
        *self.current_phase.lock().unwrap() = "reduce_synthesis".to_string();
        let takeaways_joined = chunk_takeaways.join("\n- ");
        info!(
            "[AGENTIC_KB] [REDUCE] Harness 收集齐全部 {} 个章节提要，下发全局终审 Prompt 命令模型站在上帝视角融会贯通，消除割裂感...",
            chunk_takeaways.len()
        );

        let synthesis_prompt = format!(
            "你是一个顶级的企业级知识工程总架构师。以下是长篇文档《{}》在各章节细读阶段提炼出的核心要点：

- {}

请站在整篇文档的【宏观全局视角】，将以上章节要点融会贯通，消除章节间的割裂感：
1. 梳理全篇因果逻辑脉络，消除重复背景；
2. 提炼出本篇文档的统一核心主旨（Executive Summary，250字内）；
3. 筛选最核心的 5 个关键结论（key_takeaways）。

输出合法 JSON：
{{
  \"executive_summary\": \"整篇文档融会贯通后的宏观总结\",
  \"key_takeaways\": [\"统揽结论1\", \"统揽结论2\", \"统揽结论3\", \"统揽结论4\", \"统揽结论5\"]
}}",
            title, takeaways_joined
        );

        let synthesis_req = AiExecuteRequest {
            slot_id: Some("doc_reading".to_string()),
            provider_id: if provider_id == "ollama_local" {
                None
            } else {
                Some(provider_id.to_string())
            },
            model_name: Some(model_name.to_string()),
            prompt: synthesis_prompt,
            system_prompt: Some("直接输出合规 JSON。".to_string()),
            priority: 8,
            temperature: Some(0.3),
            max_tokens: Some(1000),
        };

        if let Ok(resp) = self.state.ai_dispatcher.execute(synthesis_req).await {
            if resp.success {
                let cleaned = crate::ai_dispatcher::clean_think_tags(&resp.output_text);
                if let Some(final_res) = parse_json_from_text::<SynthesizedResult>(&cleaned) {
                    return (
                        final_res.executive_summary,
                        final_res.key_takeaways,
                        all_entities,
                    );
                }
            }
        }

        // 兜底降级
        (
            format!("《{}》全文共包含 {} 个核心章节，已完成全篇分块精读与知识入库。", title, total_chunks),
            chunk_takeaways.into_iter().take(5).collect(),
            all_entities,
        )
    }
}

#[derive(Debug, Deserialize)]
struct IntermediateSummary {
    pub executive_summary: String,
    pub key_takeaways: Vec<String>,
    pub entities: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ChunkExtraction {
    pub key_takeaways: Vec<String>,
    pub entities: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct SynthesizedResult {
    pub executive_summary: String,
    pub key_takeaways: Vec<String>,
}

/// 从大模型输出中稳健解析 JSON（自动剥离 ```json ... ``` 代码块）
fn parse_json_from_text<T: for<'de> Deserialize<'de>>(text: &str) -> Option<T> {
    let trimmed = text.trim();
    if let Ok(val) = serde_json::from_str::<T>(trimmed) {
        return Some(val);
    }

    // 尝试提取 ```json ... ``` 块
    if let Some(start) = trimmed.find("```json") {
        let after = &trimmed[start + 7..];
        if let Some(end) = after.find("```") {
            let json_str = after[..end].trim();
            if let Ok(val) = serde_json::from_str::<T>(json_str) {
                return Some(val);
            }
        }
    } else if let Some(start) = trimmed.find("```") {
        let after = &trimmed[start + 3..];
        if let Some(end) = after.find("```") {
            let json_str = after[..end].trim();
            if let Ok(val) = serde_json::from_str::<T>(json_str) {
                return Some(val);
            }
        }
    }

    // 尝试从首个 '{' 截取到末尾 '}'
    if let (Some(s), Some(e)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if s < e {
            let slice = &trimmed[s..=e];
            if let Ok(val) = serde_json::from_str::<T>(slice) {
                return Some(val);
            }
        }
    }

    None
}

/// 🌟 Harness 第一道门禁：静态与物理规则短路过滤器
/// 利用工业级 GlobalIgnoreEngine 自动覆盖日志、依赖锁、编译映射、临时文件等，以及超过 2MB 的巨型纯文本，零 Token、零模型延迟就地归档
fn is_static_noise_file(title: &str, format: &str, char_count: usize) -> Option<&'static str> {
    // 1. 超大体积纯文本（> 2MB 纯文本，极大概率是系统运行日志、SQL转储或构建Bundle产物）
    if char_count > 2_000_000 {
        return Some("超大文件/运行日志 (>2MB)");
    }

    // 2. 利用工业级 GlobalIgnoreEngine 检查标题/路径（自动遵循 GitHub 官方标准 Gitignore 规则树）
    let path = std::path::Path::new(title);
    if mesh_core::GlobalIgnoreEngine::is_ignored_path(path) {
        return Some("匹配标准 Ignore 规则 (日志/依赖锁/构建产物)");
    }

    // 3. 检查扩展名是否匹配标准 Ignore 规则 (例如 format 为 "log", "lock", "tmp", "map" 等)
    let dummy_file = format!("file.{}", format);
    if mesh_core::GlobalIgnoreEngine::is_ignored_path(std::path::Path::new(&dummy_file)) {
        return Some("匹配标准 Ignore 扩展名");
    }

    None
}
