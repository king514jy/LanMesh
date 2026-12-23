use mesh_core::{MeshClipboard, MeshConfig, PeerRegistry, ThumbnailGenerator};
use mesh_protocol::rest::ActiveTaskInfo;
use mesh_protocol::ws::WsServerMessage;
use rusqlite::Connection;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;
use tokio::sync::broadcast;

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct ChunkUploadSession {
    pub transfer_id: String,
    pub file_name: String,
    pub total_size: u64,
    pub chunk_size: u64,
    pub total_chunks: usize,
    pub received_bytes: u64,
    pub part_path: PathBuf,
    pub final_path: PathBuf,
    pub sender_name: String,
    pub sender_mac: Option<String>,
    pub created_at: i64,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct StreamArchiveSession {
    pub stream_id: String,
    pub clean_folder_name: String,
    pub target_dir: PathBuf,
    pub temp_staging_dir: PathBuf,
    pub sender_name: String,
    pub created_at: i64,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct ActivePlayerSession {
    pub player_name: String,
    pub title: String,
    pub started_at: i64,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
pub struct MobileQrAccessConfig {
    pub allowed_drives: Vec<String>,
}

pub struct DaemonState {
    pub config: Arc<Mutex<MeshConfig>>,
    /// 核心运行库独占写连接 (lanmesh_core.db)
    pub core_conn: Arc<Mutex<Connection>>,
    /// 核心运行库并发只读连接 (lanmesh_core.db WAL)
    pub core_read_conn: Arc<Mutex<Connection>>,
    /// 内容与 AI 资产库独占写连接 (lanmesh_content.db)
    pub content_conn: Arc<Mutex<Connection>>,
    /// 内容与 AI 资产库并发只读连接 (lanmesh_content.db WAL)
    pub content_read_conn: Arc<Mutex<Connection>>,
    /// 轻量文件名快搜库独占写连接 (lanmesh_quick_index.db)
    pub quick_conn: Arc<Mutex<Connection>>,
    /// 轻量文件名快搜库并发只读连接 (lanmesh_quick_index.db WAL)
    pub quick_read_conn: Arc<Mutex<Connection>>,

    /// 向后兼容通道：默认指向 core_conn
    pub conn: Arc<Mutex<Connection>>,
    /// 向后兼容通道：默认指向 core_read_conn
    pub read_conn: Arc<Mutex<Connection>>,

    pub peers: PeerRegistry,
    pub clipboard: Arc<MeshClipboard>,
    pub thumbnails: Arc<ThumbnailGenerator>,
    pub ws_sender: broadcast::Sender<WsServerMessage>,
    pub active_task: Arc<RwLock<Option<ActiveTaskInfo>>>,
    pub foreground_task: Arc<RwLock<Option<ActiveTaskInfo>>>,
    pub active_transfers: Arc<std::sync::atomic::AtomicUsize>,
    pub chunk_uploads: Arc<Mutex<HashMap<String, ChunkUploadSession>>>,
    pub stream_archives: Arc<Mutex<HashMap<String, StreamArchiveSession>>>,
    pub transfer_tokens: Arc<Mutex<HashMap<String, tokio_util::sync::CancellationToken>>>,
    pub screenshot_listener: Arc<Mutex<Option<mesh_screenshot::HotkeyListener>>>,
    pub active_player: Arc<Mutex<Option<ActivePlayerSession>>>,
    pub indexed_files_cache: Arc<std::sync::atomic::AtomicU64>,
    pub ai_dispatcher: Arc<crate::ai_dispatcher::AiDispatcher>,
    pub plugin_manager: Arc<crate::plugin_manager::PluginManager>,
    pub mount_worker: Arc<tokio::sync::OnceCell<crate::mount_worker::MountMetaWorker>>,
    pub mount_crawler: Arc<tokio::sync::OnceCell<crate::mount_crawler::MountCrawlWorker>>,
    pub movie_worker: Arc<tokio::sync::OnceCell<crate::movie_worker::MovieEnrichWorker>>,
    pub kb_worker: Arc<tokio::sync::OnceCell<Arc<crate::kb_worker::KbIndexingWorker>>>,
    pub agentic_kb_worker: Arc<tokio::sync::OnceCell<Arc<crate::agentic_kb_worker::AgenticKbWorker>>>,
    pub quick_index_worker: Arc<tokio::sync::OnceCell<Arc<crate::quick_index_worker::QuickReconcileWorker>>>,
    pub shutdown_tx: broadcast::Sender<()>,
    pub start_time: Instant,
    /// 最近一次前台用户交互请求的毫秒时间戳，供低优先级后台维护任务主动让步
    pub last_foreground_activity_ms: Arc<std::sync::atomic::AtomicI64>,
    /// 当前正在进行的挂载目录前台浏览并发数（用于后台缩略图/爬虫瞬时让步，与缩略图请求隔离）
    pub active_mount_browses: Arc<std::sync::atomic::AtomicUsize>,
    /// 最近一次挂载目录前台浏览开始/结束的毫秒时间戳
    pub last_mount_browse_ms: Arc<std::sync::atomic::AtomicI64>,
    /// 手机扫码额外开放的本机盘符/根目录授权列表
    pub mobile_qr_access: Arc<RwLock<MobileQrAccessConfig>>,
    /// Daemon 主 Tokio 运行时句柄，供纯 OS 后台线程安全派发异步任务
    pub runtime_handle: Option<tokio::runtime::Handle>,
}

/// 前台挂载目录浏览作用域守卫：进入浏览时置位，退出时自动释放并刷新冷却时间戳
pub struct MountBrowseGuard {
    active_count: Arc<std::sync::atomic::AtomicUsize>,
    last_ms: Arc<std::sync::atomic::AtomicI64>,
}

impl Drop for MountBrowseGuard {
    fn drop(&mut self) {
        self.active_count.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        let now = chrono::Utc::now().timestamp_millis();
        self.last_ms.store(now, std::sync::atomic::Ordering::Relaxed);
    }
}

impl DaemonState {
    #[allow(dead_code)]
    pub fn new(
        config: MeshConfig,
        conn: Arc<Mutex<Connection>>,
        peers: PeerRegistry,
        clipboard: Arc<MeshClipboard>,
        thumbnails: Arc<ThumbnailGenerator>,
    ) -> (Self, broadcast::Receiver<WsServerMessage>) {
        Self::with_reader(config, conn.clone(), conn, peers, clipboard, thumbnails)
    }

    pub fn with_reader(
        config: MeshConfig,
        conn: Arc<Mutex<Connection>>,
        read_conn: Arc<Mutex<Connection>>,
        peers: PeerRegistry,
        clipboard: Arc<MeshClipboard>,
        thumbnails: Arc<ThumbnailGenerator>,
    ) -> (Self, broadcast::Receiver<WsServerMessage>) {
        Self::with_dual_db(
            config,
            conn.clone(),
            read_conn.clone(),
            conn,
            read_conn,
            peers,
            clipboard,
            thumbnails,
        )
    }

    pub fn with_dual_db(
        config: MeshConfig,
        core_conn: Arc<Mutex<Connection>>,
        core_read_conn: Arc<Mutex<Connection>>,
        content_conn: Arc<Mutex<Connection>>,
        content_read_conn: Arc<Mutex<Connection>>,
        peers: PeerRegistry,
        clipboard: Arc<MeshClipboard>,
        thumbnails: Arc<ThumbnailGenerator>,
    ) -> (Self, broadcast::Receiver<WsServerMessage>) {
        let fallback_quick = Arc::new(Mutex::new(
            mesh_core::QuickIndexDb::open_in_memory().expect("open fallback quick index db"),
        ));
        Self::with_triple_db(
            config,
            core_conn,
            core_read_conn,
            content_conn,
            content_read_conn,
            fallback_quick.clone(),
            fallback_quick,
            peers,
            clipboard,
            thumbnails,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn with_triple_db(
        config: MeshConfig,
        core_conn: Arc<Mutex<Connection>>,
        core_read_conn: Arc<Mutex<Connection>>,
        content_conn: Arc<Mutex<Connection>>,
        content_read_conn: Arc<Mutex<Connection>>,
        quick_conn: Arc<Mutex<Connection>>,
        quick_read_conn: Arc<Mutex<Connection>>,
        peers: PeerRegistry,
        clipboard: Arc<MeshClipboard>,
        thumbnails: Arc<ThumbnailGenerator>,
    ) -> (Self, broadcast::Receiver<WsServerMessage>) {
        let (ws_sender, ws_receiver) = broadcast::channel(256);
        let (shutdown_tx, _) = broadcast::channel(1);
        let initial_concurrency: usize = if let Ok(guard) = core_read_conn.lock() {
            mesh_core::MeshDatabase::get_setting(&guard, "ai_max_concurrency")
                .unwrap_or(None)
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1)
        } else {
            1
        };
        let ai_dispatcher = crate::ai_dispatcher::AiDispatcher::new(core_read_conn.clone(), initial_concurrency, peers.clone());
        let plugins_dir = dirs::data_dir()
            .map(|d| d.join("LanMesh").join("plugins"))
            .unwrap_or_else(|| PathBuf::from("plugins"));
        crate::plugin_manager::PluginManager::cleanup_stale_sessions(&config.data_dir);
        let plugin_manager = Arc::new(crate::plugin_manager::PluginManager::new(Some(plugins_dir)));
        // 冷启动零阻塞：不在主启动路径上对大库执行同步 COUNT(*)，由后台非阻塞协程在启动后立即刷新
        let indexed_files_cache = Arc::new(std::sync::atomic::AtomicU64::new(0));
        (
            Self {
                config: Arc::new(Mutex::new(config)),
                core_conn: core_conn.clone(),
                core_read_conn: core_read_conn.clone(),
                content_conn,
                content_read_conn,
                quick_conn,
                quick_read_conn,
                conn: core_conn,
                read_conn: core_read_conn,
                peers,
                clipboard,
                thumbnails,
                ws_sender,
                active_task: Arc::new(RwLock::new(None)),
                foreground_task: Arc::new(RwLock::new(None)),
                active_transfers: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
                chunk_uploads: Arc::new(Mutex::new(HashMap::new())),
                stream_archives: Arc::new(Mutex::new(HashMap::new())),
                transfer_tokens: Arc::new(Mutex::new(HashMap::new())),
                screenshot_listener: Arc::new(Mutex::new(None)),
                active_player: Arc::new(Mutex::new(None)),
                indexed_files_cache,
                ai_dispatcher,
                plugin_manager,
                mount_worker: Arc::new(tokio::sync::OnceCell::new()),
                mount_crawler: Arc::new(tokio::sync::OnceCell::new()),
                movie_worker: Arc::new(tokio::sync::OnceCell::new()),
                kb_worker: Arc::new(tokio::sync::OnceCell::new()),
                agentic_kb_worker: Arc::new(tokio::sync::OnceCell::new()),
                quick_index_worker: Arc::new(tokio::sync::OnceCell::new()),
                shutdown_tx,
                start_time: Instant::now(),
                last_foreground_activity_ms: Arc::new(std::sync::atomic::AtomicI64::new(0)),
                active_mount_browses: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
                last_mount_browse_ms: Arc::new(std::sync::atomic::AtomicI64::new(0)),
                mobile_qr_access: Arc::new(RwLock::new(MobileQrAccessConfig::default())),
                runtime_handle: tokio::runtime::Handle::try_current().ok(),
            },
            ws_receiver,
        )
    }

    /// 记录一次前台交互活动，提醒后台低优先级维护线程短暂让路
    pub fn mark_foreground_activity(&self) {
        let now = chrono::Utc::now().timestamp_millis();
        self.last_foreground_activity_ms
            .store(now, std::sync::atomic::Ordering::Relaxed);
    }

    /// 判断前台是否在最近 `window_ms` 毫秒内处于活跃交互状态
    pub fn is_foreground_busy(&self, window_ms: i64) -> bool {
        let last = self
            .last_foreground_activity_ms
            .load(std::sync::atomic::Ordering::Relaxed);
        if last <= 0 {
            return false;
        }
        let now = chrono::Utc::now().timestamp_millis();
        now.saturating_sub(last) < window_ms
    }

    /// 供低优先级后台维护 OS 线程在微批间隙调用：若前台正在交互，主动短暂休眠让路
    pub fn yield_for_foreground(&self, window_ms: i64) {
        let mut waited_ms = 0;
        while self.is_foreground_busy(window_ms) && waited_ms < 2500 {
            std::thread::sleep(std::time::Duration::from_millis(250));
            waited_ms += 250;
        }
    }

    /// 标记进入前台挂载目录浏览，返回一个退出时自动释放的守卫
    pub fn begin_mount_browse(&self) -> MountBrowseGuard {
        self.active_mount_browses
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let now = chrono::Utc::now().timestamp_millis();
        self.last_mount_browse_ms
            .store(now, std::sync::atomic::Ordering::Relaxed);
        MountBrowseGuard {
            active_count: self.active_mount_browses.clone(),
            last_ms: self.last_mount_browse_ms.clone(),
        }
    }

    /// 判断当前是否正在进行挂载目录前台浏览或处于浏览后 2.5s 冷却保护窗口内
    pub fn is_mount_browse_active(&self) -> bool {
        if self
            .active_mount_browses
            .load(std::sync::atomic::Ordering::SeqCst)
            > 0
        {
            return true;
        }
        let last = self
            .last_mount_browse_ms
            .load(std::sync::atomic::Ordering::Relaxed);
        if last <= 0 {
            return false;
        }
        let now = chrono::Utc::now().timestamp_millis();
        now.saturating_sub(last) < 2500
    }

    pub fn is_transfer_in_progress(&self) -> bool {
        self.active_transfers.load(std::sync::atomic::Ordering::Relaxed) > 0
            || self.chunk_uploads.lock().map(|m| !m.is_empty()).unwrap_or(false)
    }

    pub fn set_active_task(&self, task: Option<ActiveTaskInfo>) {
        if let Ok(mut w) = self.active_task.write() {
            *w = task;
        }
    }

    pub fn set_foreground_task(&self, task: Option<ActiveTaskInfo>) {
        if let Ok(mut w) = self.foreground_task.write() {
            *w = task;
        }
    }

    pub fn clear_foreground_task_if_id(&self, task_id: &str) {
        if let Ok(mut w) = self.foreground_task.write() {
            if w.as_ref().map(|t| t.task_id.as_str()) == Some(task_id) {
                *w = None;
            }
        }
    }

    pub fn get_active_task(&self) -> Option<ActiveTaskInfo> {
        if let Some(fg) = self.foreground_task.read().ok().and_then(|r| r.clone()) {
            if fg.status == "running" {
                return Some(fg);
            }
        }

        // 1. 优先检查本地缩略图引擎实时队列进度（正在运行中）
        if let Some(snap) = self.thumbnails.get_queue_snapshot() {
            if !snap.is_completed {
                let progress = if snap.total > 0 {
                    (snap.completed as f32 / snap.total as f32).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                return Some(ActiveTaskInfo {
                    task_id: "thumbnail_gen".to_string(),
                    title: "多媒体缩略图生成中".to_string(),
                    progress,
                    completed: snap.completed,
                    total: snap.total,
                    status: "running".to_string(),
                    updated_at: chrono::Utc::now().timestamp_millis(),
                });
            }
        }

        // 2. 检查知识库静默建库管道进度（正在运行中）
        if let Some(worker) = self.kb_worker.get() {
            if let Some(snap) = worker.get_queue_snapshot() {
                if snap.is_active {
                    let progress = if snap.total > 0 {
                        (snap.completed as f32 / snap.total as f32).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    let title = match snap.current_file {
                        Some(f) => format!("知识库建库中: {}", f),
                        None => "知识库文档索引中".to_string(),
                    };
                    return Some(ActiveTaskInfo {
                        task_id: "kb_indexing".to_string(),
                        title,
                        progress,
                        completed: snap.completed,
                        total: snap.total,
                        status: "running".to_string(),
                        updated_at: snap.updated_at,
                    });
                }
            }
        }

        // 2.5 检查 AI 智能深度阅读与知识整理进度（正在运行中）
        if let Some(agentic) = self.agentic_kb_worker.get() {
            let status = agentic.get_status();
            if status.is_enabled && status.is_active {
                let total = status.total_indexed;
                let completed = status.total_carded;
                let progress = if total > 0 {
                    (completed as f32 / total as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let title = match status.current_file {
                    Some(f) => format!("AI 阅读: {}", f),
                    None => {
                        if status.current_phase == "triage" {
                            "AI 初判筛选文档中".to_string()
                        } else {
                            "AI 智能阅读整理中".to_string()
                        }
                    }
                };
                return Some(ActiveTaskInfo {
                    task_id: "kb_ai_reading".to_string(),
                    title,
                    progress,
                    completed,
                    total,
                    status: "running".to_string(),
                    updated_at: status.updated_at,
                });
            }
        }

        // 2.7 检查全局 AI 调度器正在执行的推理/阅读/问答任务
        let ai_status = self.ai_dispatcher.get_queue_status();
        if ai_status.is_busy {
            let (elapsed_secs, collab_done) = self.ai_dispatcher.get_live_progress_metrics();
            let is_collab_assist = ai_status.active_task_slot.as_deref() == Some("compute_worker");
            if is_collab_assist {
                return Some(ActiveTaskInfo {
                    task_id: "ai_collab_assist".to_string(),
                    title: "正在帮局域网电脑加速".to_string(),
                    progress: 0.0,
                    completed: collab_done as usize,
                    total: 0,
                    status: "running".to_string(),
                    updated_at: chrono::Utc::now().timestamp_millis(),
                });
            }

            let title = match ai_status.active_task_slot.as_deref() {
                Some("doc_reading") => "AI 深度阅读提炼中".to_string(),
                Some("summary") => "AI 协同总结中".to_string(),
                Some("chat") => "AI 智能问答生成中".to_string(),
                Some("music_ner") => "AI 整理音乐信息中".to_string(),
                _ => {
                    if let Some(ref p) = ai_status.provider_in_use {
                        format!("AI 智能处理中 ({})", p)
                    } else {
                        "AI 智能处理中".to_string()
                    }
                }
            };
            let pending = ai_status.pending_tasks_count;
            let active = ai_status.active_tasks_count;
            // 单次大模型推理无原生百分比，按当前任务已耗时平滑推进（15% -> 92%），避免死板停在 50%
            let dynamic_progress =
                (0.15 + 0.77 * (1.0 - (-elapsed_secs / 6.0).exp())).clamp(0.15, 0.92) as f32;
            return Some(ActiveTaskInfo {
                task_id: "ai_dispatching".to_string(),
                title,
                progress: dynamic_progress,
                completed: active,
                total: active + pending,
                status: "running".to_string(),
                updated_at: chrono::Utc::now().timestamp_millis(),
            });
        }

        // 3. 检查自定义后台任务（如 WebDAV 照片元数据与缩略图提取、AI代工计算），且正在运行中
        if let Some(custom) = self.active_task.read().ok().and_then(|r| r.clone()) {
            if custom.status == "running" {
                return Some(custom);
            }
        }

        // 4. 检查知识库建库完成状态（4秒内自动淡出）
        if let Some(worker) = self.kb_worker.get() {
            if let Some(snap) = worker.get_queue_snapshot() {
                if snap.is_completed {
                    return Some(ActiveTaskInfo {
                        task_id: "kb_indexing".to_string(),
                        title: "知识库索引构建完毕".to_string(),
                        progress: 1.0,
                        completed: snap.completed,
                        total: snap.total,
                        status: "completed".to_string(),
                        updated_at: snap.updated_at,
                    });
                }
            }
        }

        // 5. 检查自定义后台任务（刚刚完成状态，4秒内自动淡出）
        if let Some(custom) = self.active_task.read().ok().and_then(|r| r.clone()) {
            if custom.status == "completed" {
                let now = chrono::Utc::now().timestamp_millis();
                if now.saturating_sub(custom.updated_at) < 4000 {
                    return Some(custom);
                } else {
                    drop(custom);
                    self.set_active_task(None);
                }
            }
        }

        // 6. 兜底缩略图引擎的完成状态（4秒内淡出）
        if let Some(snap) = self.thumbnails.get_queue_snapshot() {
            if snap.is_completed {
                return Some(ActiveTaskInfo {
                    task_id: "thumbnail_gen".to_string(),
                    title: "缩略图处理完毕".to_string(),
                    progress: 1.0,
                    completed: snap.completed,
                    total: snap.total,
                    status: "completed".to_string(),
                    updated_at: chrono::Utc::now().timestamp_millis(),
                });
            }
        }

        None
    }

    pub fn get_tasks_snapshot(&self) -> mesh_protocol::rest::ActiveTasksSnapshot {
        let mut foreground: Option<ActiveTaskInfo> = None;
        let mut background: Vec<ActiveTaskInfo> = Vec::new();
        let now_ms = chrono::Utc::now().timestamp_millis();

        // === 后台线程 / 内容数据库长期任务（收敛至底部全局状态栏）===
        // 1. 知识库文档解析与静默建库
        if let Some(worker) = self.kb_worker.get() {
            if let Some(snap) = worker.get_queue_snapshot() {
                if snap.is_active {
                    let progress = if snap.total > 0 {
                        (snap.completed as f32 / snap.total as f32).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    let title = match snap.current_file {
                        Some(f) => format!("正在解析文档: {}", f),
                        None => "正在解析知识库文档".to_string(),
                    };
                    background.push(ActiveTaskInfo {
                        task_id: "kb_indexing".to_string(),
                        title,
                        progress,
                        completed: snap.completed,
                        total: snap.total,
                        status: "running".to_string(),
                        updated_at: snap.updated_at,
                    });
                } else if snap.is_completed {
                    background.push(ActiveTaskInfo {
                        task_id: "kb_indexing".to_string(),
                        title: "文档解析完毕".to_string(),
                        progress: 1.0,
                        completed: snap.completed,
                        total: snap.total,
                        status: "completed".to_string(),
                        updated_at: snap.updated_at,
                    });
                }
            }
        }

        // 2. 本地多媒体缩略图生成队列
        if let Some(snap) = self.thumbnails.get_queue_snapshot() {
            if !snap.is_completed {
                let progress = if snap.total > 0 {
                    (snap.completed as f32 / snap.total as f32).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                background.push(ActiveTaskInfo {
                    task_id: "thumbnail_gen".to_string(),
                    title: "正在生成缩略图".to_string(),
                    progress,
                    completed: snap.completed,
                    total: snap.total,
                    status: "running".to_string(),
                    updated_at: now_ms,
                });
            } else {
                background.push(ActiveTaskInfo {
                    task_id: "thumbnail_gen".to_string(),
                    title: "缩略图处理完毕".to_string(),
                    progress: 1.0,
                    completed: snap.completed,
                    total: snap.total,
                    status: "completed".to_string(),
                    updated_at: now_ms,
                });
            }
        }

        // 3. AI 后台深度阅读整理
        if let Some(agentic) = self.agentic_kb_worker.get() {
            let status = agentic.get_status();
            if status.is_enabled && status.is_active {
                let total = status.total_indexed;
                let completed = status.total_carded;
                let progress = if total > 0 {
                    (completed as f32 / total as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let title = match status.current_file {
                    Some(f) => format!("AI 整理: {}", f),
                    None => {
                        if status.current_phase == "triage" {
                            "AI 正在筛选文档".to_string()
                        } else {
                            "AI 正在整理知识库".to_string()
                        }
                    }
                };
                background.push(ActiveTaskInfo {
                    task_id: "kb_ai_reading".to_string(),
                    title,
                    progress,
                    completed,
                    total,
                    status: "running".to_string(),
                    updated_at: status.updated_at,
                });
            }
        }

        // 3.5 主线程前台任务（如目录流式下载进度）-> 左下角悬浮胶囊
        if let Some(fg) = self.foreground_task.read().ok().and_then(|r| r.clone()) {
            let keep = if fg.status == "completed" {
                if now_ms.saturating_sub(fg.updated_at) < 4000 {
                    true
                } else {
                    self.set_foreground_task(None);
                    false
                }
            } else {
                true
            };
            if keep {
                foreground = Some(fg);
            }
        }

        // 4. 全局 AI 调度器：闲时协助加速归后台状态栏，用户主动发起的短时推理归前台胶囊
        let ai_status = self.ai_dispatcher.get_queue_status();
        if ai_status.is_busy {
            let (elapsed_secs, collab_done) = self.ai_dispatcher.get_live_progress_metrics();
            let slot = ai_status.active_task_slot.as_deref();
            if slot == Some("compute_worker") {
                background.push(ActiveTaskInfo {
                    task_id: "ai_collab_assist".to_string(),
                    title: "闲时帮局域网电脑加速".to_string(),
                    progress: 0.0,
                    completed: collab_done as usize,
                    total: 0,
                    status: "running".to_string(),
                    updated_at: now_ms,
                });
            } else {
                let pending = ai_status.pending_tasks_count;
                let active = ai_status.active_tasks_count;
                let dynamic_progress =
                    (0.15 + 0.77 * (1.0 - (-elapsed_secs / 6.0).exp())).clamp(0.15, 0.92) as f32;
                if slot == Some("music_ner") {
                    background.push(ActiveTaskInfo {
                        task_id: "ai_music_ner".to_string(),
                        title: "正在整理音乐信息".to_string(),
                        progress: dynamic_progress,
                        completed: active,
                        total: active + pending,
                        status: "running".to_string(),
                        updated_at: now_ms,
                    });
                } else if foreground.is_none() {
                    let title = match slot {
                        Some("doc_reading") => "AI 正在提炼内容".to_string(),
                        Some("summary") => "AI 正在生成总结".to_string(),
                        Some("chat") => "AI 正在回复".to_string(),
                        _ => {
                            if let Some(ref p) = ai_status.provider_in_use {
                                format!("AI 正在处理 ({})", p)
                            } else {
                                "AI 正在处理".to_string()
                            }
                        }
                    };
                    foreground = Some(ActiveTaskInfo {
                        task_id: "ai_dispatching".to_string(),
                        title,
                        progress: dynamic_progress,
                        completed: active,
                        total: active + pending,
                        status: "running".to_string(),
                        updated_at: now_ms,
                    });
                }
            }
        }

        // 5. 自定义任务分流（网盘抓取/缩略图/电影刮削/目录扫描/协同加速 -> 后台状态栏；其余交互型任务 -> 前台胶囊）
        if let Some(custom) = self.active_task.read().ok().and_then(|r| r.clone()) {
            let keep = if custom.status == "completed" {
                if now_ms.saturating_sub(custom.updated_at) < 4000 {
                    true
                } else {
                    self.set_active_task(None);
                    false
                }
            } else {
                true
            };
            if keep {
                let is_fg = custom.task_id.starts_with("fg_")
                    || custom.task_id.starts_with("ui_")
                    || custom.task_id.starts_with("core_")
                    || custom.task_id.starts_with("transfer_");
                if is_fg {
                    if foreground.is_none() {
                        foreground = Some(custom);
                    }
                } else {
                    background.push(custom);
                }
            }
        }

        if let Some(worker) = self.quick_index_worker.get() {
            if let Some(task) = worker.get_task_snapshot() {
                background.push(task);
            }
        }

        // 排序：running 在前，completed 在后
        background.sort_by_key(|t| if t.status == "running" { 0 } else { 1 });

        mesh_protocol::rest::ActiveTasksSnapshot {
            foreground,
            background,
            indexed_files_count: self
                .indexed_files_cache
                .load(std::sync::atomic::Ordering::Relaxed),
        }
    }

    pub fn uptime_secs(&self) -> u64 {
        self.start_time.elapsed().as_secs()
    }
}
