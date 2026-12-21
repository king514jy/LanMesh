use crate::state::DaemonState;
use mesh_core::{QuickIndexDb, QUICK_INDEX_DB_NAME, QUICK_INDEX_LAST_RECONCILE_KEY};
use mesh_protocol::rest::{
    ActiveTaskInfo, QuickIndexConfig, QuickIndexStats, QuickIndexStatusResponse,
};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tracing::{info, warn};

/// 本机轻量文件名快搜后台对账器（零常驻监听 + 启动闲时对账 + 跑完即休眠）
pub struct QuickReconcileWorker {
    state: Arc<DaemonState>,
    wake_signal: Arc<(Mutex<bool>, Condvar)>,
    is_running: Arc<AtomicBool>,
    progress_completed: Arc<AtomicUsize>,
    progress_total: Arc<AtomicUsize>,
    last_reconciled_at: Arc<AtomicI64>,
    last_duration_ms: Arc<AtomicU64>,
}

impl QuickReconcileWorker {
    pub fn start(state: Arc<DaemonState>) -> Arc<Self> {
        let initial_last_ts = state
            .core_read_conn
            .lock()
            .ok()
            .and_then(|c| {
                mesh_core::MeshDatabase::get_setting(&c, QUICK_INDEX_LAST_RECONCILE_KEY)
                    .ok()
                    .flatten()
            })
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);

        let worker = Arc::new(Self {
            state,
            wake_signal: Arc::new((Mutex::new(false), Condvar::new())),
            is_running: Arc::new(AtomicBool::new(false)),
            progress_completed: Arc::new(AtomicUsize::new(0)),
            progress_total: Arc::new(AtomicUsize::new(0)),
            last_reconciled_at: Arc::new(AtomicI64::new(initial_last_ts)),
            last_duration_ms: Arc::new(AtomicU64::new(0)),
        });

        let w = worker.clone();
        let _ = std::thread::Builder::new()
            .name("mesh-quick-index-reconcile".to_string())
            .spawn(move || {
                mesh_core::set_current_thread_priority_below_normal();
                w.worker_loop();
            });

        worker
    }

    fn worker_loop(&self) {
        // 首次建库延迟 20s，已有索引延迟 40s 再启动对账，冷启动零阻塞
        let is_empty_db = self
            .state
            .quick_read_conn
            .lock()
            .map(|c| {
                let (f, d) = QuickIndexDb::get_counts(&c);
                f == 0 && d == 0
            })
            .unwrap_or(true);
        let initial_delay = if is_empty_db { 20 } else { 40 };

        {
            let (lock, cvar) = &*self.wake_signal;
            let guard = lock.lock().unwrap();
            let _ = cvar.wait_timeout(guard, Duration::from_secs(initial_delay));
        }

        loop {
            {
                let (lock, _) = &*self.wake_signal;
                let mut triggered = lock.lock().unwrap();
                *triggered = false;
            }

            self.run_one_cycle();

            // 跑完即彻底休眠（12 小时兜底一次长时不重启对账，或被手动刷新/改配置唤醒）
            let (lock, cvar) = &*self.wake_signal;
            let mut triggered = lock.lock().unwrap();
            while !*triggered {
                let (new_guard, wait_res) = cvar
                    .wait_timeout(triggered, Duration::from_secs(12 * 3600))
                    .unwrap();
                triggered = new_guard;
                if wait_res.timed_out() {
                    break;
                }
            }
        }
    }

    fn wait_until_idle(&self) {
        // 前台活跃让路 + 局域网大文件传输让路
        for _ in 0..30 {
            self.state.yield_for_foreground(5000);
            let transfers = self.state.active_transfers.load(Ordering::Relaxed);
            if transfers == 0 && !self.state.is_foreground_busy(3000) {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }

    fn run_one_cycle(&self) {
        let cfg = self.get_config();
        if !cfg.enabled {
            if let Ok(guard) = self.state.quick_conn.lock() {
                let _ = QuickIndexDb::clear_all(&guard);
            }
            return;
        }

        self.wait_until_idle();

        if self
            .is_running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }

        let started = Instant::now();
        self.progress_completed.store(0, Ordering::Relaxed);
        self.progress_total.store(0, Ordering::Relaxed);
        let roots = QuickIndexDb::resolve_scan_roots(&cfg);
        let state_ref = self.state.clone();
        let yield_cb = move || {
            state_ref.yield_for_foreground(3000);
            while state_ref.active_transfers.load(Ordering::Relaxed) > 0 {
                std::thread::sleep(Duration::from_millis(500));
            }
        };
        let comp_ref = self.progress_completed.clone();
        let total_ref = self.progress_total.clone();
        let progress_cb = move |completed: usize, total: usize| {
            comp_ref.store(completed, Ordering::Relaxed);
            total_ref.store(total, Ordering::Relaxed);
        };

        info!(
            "[QUICK_INDEX] Starting idle reconciliation across {} root(s)",
            roots.len()
        );

        match QuickIndexDb::reconcile_with_progress(
            &self.state.quick_conn,
            &cfg,
            &roots,
            Some(&yield_cb),
            Some(&progress_cb),
        ) {
            Ok(_) => {
                let now_ms = chrono::Utc::now().timestamp_millis();
                let elapsed = started.elapsed().as_millis() as u64;
                self.last_reconciled_at.store(now_ms, Ordering::Relaxed);
                self.last_duration_ms.store(elapsed, Ordering::Relaxed);
                if let Ok(core_guard) = self.state.core_conn.lock() {
                    let _ = mesh_core::MeshDatabase::set_setting(
                        &core_guard,
                        QUICK_INDEX_LAST_RECONCILE_KEY,
                        &now_ms.to_string(),
                    );
                }
            }
            Err(e) => {
                warn!("[QUICK_INDEX] Reconcile error: {}", e);
            }
        }

        self.is_running.store(false, Ordering::SeqCst);
        self.progress_completed.store(0, Ordering::Relaxed);
        self.progress_total.store(0, Ordering::Relaxed);
    }

    pub fn get_task_snapshot(&self) -> Option<ActiveTaskInfo> {
        if !self.is_running.load(Ordering::Relaxed) {
            return None;
        }
        let completed = self.progress_completed.load(Ordering::Relaxed);
        let total = self.progress_total.load(Ordering::Relaxed);
        let progress = if total > 0 {
            (completed as f32 / total as f32).clamp(0.0, 0.99)
        } else {
            0.0
        };
        Some(ActiveTaskInfo {
            task_id: "quick_index_reconcile".to_string(),
            title: "本地文件索引中...".to_string(),
            progress,
            completed,
            total,
            status: "running".to_string(),
            updated_at: chrono::Utc::now().timestamp_millis(),
        })
    }

    pub fn trigger_reconcile(&self) {
        let (lock, cvar) = &*self.wake_signal;
        if let Ok(mut triggered) = lock.lock() {
            *triggered = true;
            cvar.notify_one();
        }
    }

    pub fn get_config(&self) -> QuickIndexConfig {
        self.state
            .core_read_conn
            .lock()
            .map(|c| QuickIndexDb::load_config(&c))
            .unwrap_or_default()
    }

    pub fn update_config(&self, cfg: QuickIndexConfig) -> anyhow::Result<QuickIndexConfig> {
        {
            let guard = self
                .state
                .core_conn
                .lock()
                .map_err(|_| anyhow::anyhow!("core_conn poisoned"))?;
            QuickIndexDb::save_config(&guard, &cfg)?;
        }
        self.trigger_reconcile();
        Ok(cfg)
    }

    pub fn get_status(&self) -> QuickIndexStatusResponse {
        let config = self.get_config();
        let (total_files, total_dirs) = self
            .state
            .quick_read_conn
            .lock()
            .map(|c| QuickIndexDb::get_counts(&c))
            .unwrap_or((0, 0));

        let db_path = {
            let cfg = self.state.config.lock().unwrap();
            cfg.data_dir.join(QUICK_INDEX_DB_NAME)
        };
        let db_size_bytes = std::fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0);
        let last_ts = self.last_reconciled_at.load(Ordering::Relaxed);

        QuickIndexStatusResponse {
            stats: QuickIndexStats {
                enabled: config.enabled,
                is_running: self.is_running.load(Ordering::Relaxed),
                total_files,
                total_dirs,
                db_size_bytes,
                last_reconciled_at: if last_ts > 0 { Some(last_ts) } else { None },
                last_duration_ms: self.last_duration_ms.load(Ordering::Relaxed),
            },
            config,
            available_drives: QuickIndexDb::list_fixed_data_drives(),
        }
    }
}
