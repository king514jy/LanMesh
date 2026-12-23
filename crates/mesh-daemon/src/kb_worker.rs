use mesh_core::{is_document_file, parse_document_to_markdown, MeshDatabase};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use tracing::{error, info, warn};

use crate::state::DaemonState;

#[derive(Debug, Clone)]
pub struct KbWorkerSnapshot {
    pub is_active: bool,
    pub is_completed: bool,
    pub completed: usize,
    pub total: usize,
    pub current_file: Option<String>,
    pub updated_at: i64,
}

/// 全局常驻单总队列静默建库调度器 (独立专属系统线程池 + BelowNormal 优先级 + 局域网传输自动避让)
pub struct KbIndexingWorker {
    state: Arc<DaemonState>,
    queue_state: Arc<(Mutex<VecDeque<PathBuf>>, Condvar)>,
    dedup: Arc<Mutex<HashSet<PathBuf>>>,
    total_enqueued: Arc<AtomicUsize>,
    total_processed: Arc<AtomicUsize>,
    in_flight: Arc<AtomicUsize>,
    current_file: Arc<Mutex<Option<String>>>,
    last_completed_at: Arc<AtomicU64>,
}

impl KbIndexingWorker {
    pub fn start(state: Arc<DaemonState>, num_workers: usize) -> Arc<Self> {
        let worker = Arc::new(Self {
            state,
            queue_state: Arc::new((Mutex::new(VecDeque::new()), Condvar::new())),
            dedup: Arc::new(Mutex::new(HashSet::new())),
            total_enqueued: Arc::new(AtomicUsize::new(0)),
            total_processed: Arc::new(AtomicUsize::new(0)),
            in_flight: Arc::new(AtomicUsize::new(0)),
            current_file: Arc::new(Mutex::new(None)),
            last_completed_at: Arc::new(AtomicU64::new(0)),
        });

        let cpus = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);
        // 后台重度批处理线程数：上限控制在 1~2 个，降低并发读盘尖峰与误报风险
        let concurrency = num_workers.clamp(1, 2).min(cpus);

        for worker_id in 0..concurrency {
            let w = worker.clone();
            let _ = std::thread::Builder::new()
                .name(format!("mesh-kb-worker-{}", worker_id))
                .spawn(move || {
                    w.worker_loop(worker_id);
                });
        }

        // 启动后延迟 6 秒在低优先级独立线程静默为历史已索引文档补齐 SAG2 段落级索引 (kb_chunks)
        {
            let read_ref = worker.state.content_read_conn.clone();
            let write_ref = worker.state.content_conn.clone();
            let _ = std::thread::Builder::new()
                .name("mesh-kb-chunk-backfill".to_string())
                .spawn(move || {
                    mesh_core::set_current_thread_priority_below_normal();
                    std::thread::sleep(std::time::Duration::from_secs(6));
                    loop {
                        match MeshDatabase::backfill_missing_kb_chunks(&read_ref, &write_ref, 50) {
                            Ok(0) => break,
                            Ok(n) => {
                                info!("SAG2 chunk backfill indexed {} legacy documents", n);
                                std::thread::sleep(std::time::Duration::from_millis(200));
                            }
                            Err(e) => {
                                warn!("SAG2 chunk backfill paused: {}", e);
                                break;
                            }
                        }
                    }
                });
        }

        info!(
            "KbIndexingWorker started in DEDICATED OS THREADS (workers: {}, BelowNormal priority).",
            concurrency
        );
        worker
    }

    /// 将文档路径加入全局去重任务队列 (Producer)
    pub fn enqueue_file(&self, path: PathBuf) -> bool {
        if mesh_core::DirectoryScanner::is_ignored_path(&path) {
            return false;
        }

        if !is_document_file(&path) {
            return false;
        }

        let mut dedup_guard = self.dedup.lock().unwrap_or_else(|e| e.into_inner());
        if dedup_guard.contains(&path) {
            return false;
        }

        dedup_guard.insert(path.clone());
        drop(dedup_guard);

        {
            let (lock, cvar) = &*self.queue_state;
            let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
            q.push_back(path);
            cvar.notify_one();
        }

        self.total_enqueued.fetch_add(1, Ordering::SeqCst);
        // 若有新任务入队，平滑清除已完成时间戳，防止过早触发4秒超时淡出
        self.last_completed_at.store(0, Ordering::SeqCst);
        true
    }

    /// 批量将目录中的全部文档追加至建库任务队列 (智能忽略工程缓存与代码依赖黑洞，并预过滤已收录文档避免子目录重复入队)
    pub fn enqueue_directory(&self, dir_path: &Path) -> usize {
        if mesh_core::DirectoryScanner::is_ignored_path(dir_path) {
            return 0;
        }

        // 预先从内容库一次性查询该目录前缀下已完成知识库索引的文件路径，避免子目录切换时将已索引文档重新推入队列
        let already_indexed_paths: HashSet<String> = {
            let mut set = HashSet::new();
            let dir_str = dir_path.to_string_lossy().to_string();
            let prefix = if dir_str.ends_with('\\') || dir_str.ends_with('/') {
                format!("{}%", dir_str)
            } else {
                format!("{}\\%", dir_str)
            };
            if let Ok(conn) = self.state.content_read_conn.lock() {
                if let Ok(mut stmt) = conn.prepare(
                    "SELECT f.file_path FROM files f INNER JOIN kb_document_contents k ON f.file_hash = k.file_hash WHERE f.file_path LIKE ?1",
                ) {
                    if let Ok(rows) = stmt.query_map([&prefix], |r| r.get::<_, String>(0)) {
                        for path in rows.flatten() {
                            set.insert(path.to_lowercase());
                        }
                    }
                }
            }
            set
        };

        let mut count = 0;
        let mut skipped_existing = 0usize;
        let is_drive_root = dir_path.parent().is_none();
        let walker = if is_drive_root {
            walkdir::WalkDir::new(dir_path).max_depth(8)
        } else {
            walkdir::WalkDir::new(dir_path)
        };
        for entry in walker
            .into_iter()
            .filter_entry(|e| {
                let p = e.path();
                if mesh_core::DirectoryScanner::is_ignored_path(p) {
                    return false;
                }
                let name = e.file_name().to_string_lossy();
                !name.starts_with('.') && !name.starts_with('$')
            })
            .flatten()
        {
            if entry.file_type().is_file() {
                let p_lower = entry.path().to_string_lossy().to_lowercase();
                if already_indexed_paths.contains(&p_lower) {
                    skipped_existing += 1;
                    continue;
                }
                if self.enqueue_file(entry.path().to_path_buf()) {
                    count += 1;
                }
            }
        }
        if count > 0 || skipped_existing > 0 {
            info!(
                "Enqueued {} new documents from directory: {:?} (skipped {} already-indexed)",
                count, dir_path, skipped_existing
            );
        }
        count
    }

    /// 获取当前任务队列积压长度
    pub fn get_queue_size(&self) -> usize {
        self.queue_state.0.lock().map(|q| q.len()).unwrap_or(0)
    }

    /// 获取任务队列快照，供全局单进度机汇报与前端实时展示
    pub fn get_queue_snapshot(&self) -> Option<KbWorkerSnapshot> {
        let total = self.total_enqueued.load(Ordering::SeqCst);
        let completed = self.total_processed.load(Ordering::SeqCst);
        let q_len = self.get_queue_size();
        let in_flight = self.in_flight.load(Ordering::SeqCst);

        if total == 0 {
            return None;
        }

        let now = chrono::Utc::now().timestamp_millis() as u64;

        // 1. 若队列中还有待处理任务，或者有 Worker 正在处理，则严格判定为运行中 (is_active)
        if q_len > 0 || in_flight > 0 {
            let current_file = self.current_file.lock().unwrap_or_else(|e| e.into_inner()).clone();
            return Some(KbWorkerSnapshot {
                is_active: true,
                is_completed: false,
                completed: completed.min(total),
                total,
                current_file,
                updated_at: now as i64,
            });
        }

        // 2. 队列完全清空且无在飞作业 (q_len == 0 && in_flight == 0)
        // 按照全局单队列架构铁律：任务处理完毕，平滑对其完成计数并进入 4 秒淡出期
        let mut last_done = self.last_completed_at.load(Ordering::SeqCst);
        if last_done == 0 {
            // 首次判定完成：将已完成数对齐到总数，避免由于去重或跳过导致的小数差未对齐
            self.total_processed.store(total, Ordering::SeqCst);
            self.last_completed_at.store(now, Ordering::SeqCst);
            last_done = now;
            *self.current_file.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }

        if now.saturating_sub(last_done) > 4000 {
            // 超过 4 秒淡出，平滑重置计数器与去重表，等待下次批量入队
            self.total_enqueued.store(0, Ordering::SeqCst);
            self.total_processed.store(0, Ordering::SeqCst);
            self.last_completed_at.store(0, Ordering::SeqCst);
            if let Ok(mut dedup) = self.dedup.lock() {
                dedup.clear();
            }
            return None;
        }

        Some(KbWorkerSnapshot {
            is_active: false,
            is_completed: true,
            completed: total,
            total,
            current_file: None,
            updated_at: now as i64,
        })
    }

    /// 独立操作系统线程中的常驻消费循环 (100% 独立于 Tokio Reactor)
    fn worker_loop(&self, _worker_id: usize) {
        // 强制降低当前后台线程的系统调度优先级，保证前台与用户桌面日常使用绝对流畅
        mesh_core::set_current_thread_priority_below_normal();

        loop {
            let next_file = loop {
                let mut should_notify = false;
                let popped = {
                    let (lock, cvar) = &*self.queue_state;
                    let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        if !q.is_empty() {
                            break q.pop_front();
                        }
                        let in_flight = self.in_flight.load(Ordering::SeqCst);
                        let total = self.total_enqueued.load(Ordering::SeqCst);
                        if in_flight == 0
                            && total > 0
                            && self.last_completed_at.load(Ordering::SeqCst) == 0
                        {
                            self.total_processed.store(total, Ordering::SeqCst);
                            let now = chrono::Utc::now().timestamp_millis() as u64;
                            self.last_completed_at.store(now, Ordering::SeqCst);
                            should_notify = true;
                            break None;
                        }

                        q = cvar.wait(q).unwrap_or_else(|e| e.into_inner());
                    }
                };

                if should_notify {
                    *self.current_file.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    // 批次处理完毕（已释放 queue_state 锁），异步刷新知识大厅缓存并通知前端实时刷新
                    crate::routes::kb::notify_kb_updated(self.state.clone(), "kb_indexed");
                    continue;
                }

                break popped;
            };

            let Some(file_path) = next_file else {
                continue;
            };

            // 局域网存在活跃文件传输时暂缓批量文档解析，避免“批量读本地文档 + 网络持续上传”重叠触发反勒索启发式
            while self.state.is_transfer_in_progress() {
                std::thread::sleep(Duration::from_millis(250));
            }

            self.in_flight.fetch_add(1, Ordering::SeqCst);

            // 物理线程隔离下的文档解析与入库 (在 catch_unwind 保护下执行，永不崩溃 Worker)
            let is_newly_indexed = self.process_document(&file_path);

            // 维护去重表与单调递增的进度计数
            {
                let mut dedup_guard = self.dedup.lock().unwrap_or_else(|e| e.into_inner());
                dedup_guard.remove(&file_path);
            }
            self.total_processed.fetch_add(1, Ordering::SeqCst);
            self.in_flight.fetch_sub(1, Ordering::SeqCst);
            *self.current_file.lock().unwrap_or_else(|e| e.into_inner()) = None;

            // 协同让行与传输抢占策略 (Cooperative Yielding & Preemption)
            if is_newly_indexed {
                if self.state.is_transfer_in_progress() {
                    // 当局域网正在进行大文件高速投送时，后台深度避让，让出磁盘 I/O 与总线
                    std::thread::sleep(Duration::from_millis(150));
                } else {
                    // 常规模式：微休眠 25ms 让行，平滑文件读取频率
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
        }
    }

    /// 执行单个文档的解析、索引与超边关联；成功新入库返回 true，已索引或跳过返回 false
    fn process_document(&self, file_path: &Path) -> bool {
        if !file_path.exists() {
            return false;
        }

        // 保护策略：超过 50MB 的超大文件不盲目做全文字符串展开，避免瞬时内存膨胀
        if let Ok(meta) = std::fs::metadata(file_path) {
            if meta.len() > 50 * 1024 * 1024 {
                return false;
            }
        }

        // 1. 获取文件 Hash (走只读连接 content_read_conn，杜绝抢占全局写锁)
        let file_path_str = file_path.to_string_lossy().to_string();
        let file_hash = {
            let conn = match self.state.content_read_conn.lock() {
                Ok(g) => g,
                Err(_) => return false,
            };
            let stmt = conn.prepare("SELECT file_hash FROM files WHERE file_path = ?1").ok();
            stmt.and_then(|mut s| {
                s.query_row([&file_path_str], |r| r.get::<_, String>(0)).ok()
            })
        };

        let fhash = match file_hash {
            Some(h) => h,
            None => {
                match mesh_core::hash::compute_fast_hash(file_path) {
                    Ok(h) => h,
                    Err(_) => return false,
                }
            }
        };

        // 2. 检查是否已经存在且已索引完毕 (走只读连接 content_read_conn)
        let already_indexed = {
            let conn = match self.state.content_read_conn.lock() {
                Ok(g) => g,
                Err(_) => return false,
            };
            MeshDatabase::get_kb_document(&conn, &fhash).map(|d| d.is_some()).unwrap_or(false)
        };

        if already_indexed {
            return false;
        }

        // 仅确认需要实际解析的新文档后才更新当前处理文件名，避免已索引跳过项在前端闪烁“正在阅读”
        let file_name = file_path.file_name().map(|n| n.to_string_lossy().to_string());
        *self.current_file.lock().unwrap_or_else(|e| e.into_inner()) = file_name;

        // 3. 在 catch_unwind 下同步解析文档 (独立线程执行，无跨运行时调用)
        let file_path_owned = file_path.to_path_buf();
        let parse_result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            parse_document_to_markdown(&file_path_owned)
        })) {
            Ok(Ok(p)) => p,
            Ok(Err(e)) => {
                warn!("Document parse failed for {:?}: {}", file_path, e);
                return false;
            }
            Err(panic_err) => {
                error!("Document parse panicked for {:?}: {:?}", file_path, panic_err);
                return false;
            }
        };

        // 4. 判断是否需要外溢算力 (例如 PDF 扫描件且本地没有 OCR)
        let is_scanned_pdf = parse_result.format == "pdf" && parse_result.markdown.contains("PDF扫描件");
        let has_local_ocr = {
            let cfg = self.state.config.lock().unwrap();
            cfg.enable_compute
        };

        if is_scanned_pdf && !has_local_ocr {
            info!(
                "[LAN_INTERACTION] KB_OFFLOAD: Document {:?} is a scanned PDF, offloading OCR to LAN mesh...",
                file_path.file_name().unwrap_or_default()
            );
            if let Ok(conn) = self.state.core_conn.lock() {
                let _ = MeshDatabase::publish_offloaded_task(
                    &conn,
                    None,
                    Some(fhash.clone()),
                    "ocr_document",
                    &["gpu".to_string(), "ocr".to_string()],
                    &serde_json::json!({
                        "file_path": file_path_str,
                        "file_name": file_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                    }),
                );
            }
        }

        // 5. 写入内容库 (短事务提交，写完立即释放锁)
        let tags_str = parse_result.tags.join(" ");
        // 🌟 核心性能优化：在锁外执行 CPU 密集的 Jieba 分词、CJK N-grams 与 SAG2 段落切片计算，绝不霸占全局数据库写锁！
        let fts_content = mesh_core::db_kb::build_kb_fts_content(
            &parse_result.title,
            &parse_result.markdown,
            &tags_str,
        );
        let prepared_chunks = mesh_core::db_kb::prepare_kb_chunks_for_fts(
            &parse_result.title,
            &parse_result.markdown,
        );

        {
            let conn = mesh_core::lock_conn_safe(&self.state.content_conn);
            if let Err(e) = MeshDatabase::upsert_kb_document_with_fts(
                &conn,
                &fhash,
                &parse_result.title,
                &parse_result.format,
                &parse_result.markdown,
                &parse_result.preview,
                parse_result.word_count,
                parse_result.char_count,
                &tags_str,
                &fts_content,
            ) {
                error!("Failed to upsert KB document {}: {}", fhash, e);
                return false;
            }
            if let Err(e) = MeshDatabase::upsert_kb_chunks(
                &conn,
                &fhash,
                &parse_result.title,
                &prepared_chunks,
            ) {
                warn!("Failed to upsert KB chunks for {}: {}", fhash, e);
            }

            // 高价值 SAG 实体与跨文档关联超边统一由 WorkBuddy 精读工单写入，此处不再写入单文件噪音 format / title_entity 超边
        }

        info!(
            "Indexed KB document: 《{}》({} chars, {})",
            parse_result.title, parse_result.char_count, parse_result.format
        );
        true
    }
}
