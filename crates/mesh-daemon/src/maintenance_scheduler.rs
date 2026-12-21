use crate::state::DaemonState;
use mesh_core::{DirectoryScanner, MeshDatabase};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tracing::{debug, info, warn};

/// 全局单轨常驻后台维护调度器 (Staggered Single-Track Maintenance Scheduler)
///
/// 设计原则：
/// 1. 启动零全盘扫描：冷启动后延迟 20 秒并等待前台短暂空闲后再低速介入，保障软件秒开与前台交互零卡顿；
/// 2. 单轨错峰排队：将临时碎片清理、共享目录离线增量对账、孤儿资产回收、知识库 SQL 差集补齐统一收拢到单条低优先级线程中依次推进，杜绝多头抢锁；
/// 3. 离散微批 + 前台让步：微批处理期间实时检测 `state.yield_for_foreground(3000)`，用户浏览/搜索/打开知识库时主动让路；
/// 4. 单一发现源增量派发：扫描发现的新增/变更文件直接按需投递给知识库与缩略图队列，彻底消灭重复全盘 WalkDir。
pub struct MaintenanceScheduler;

impl MaintenanceScheduler {
    pub fn start(state: Arc<DaemonState>) {
        let _ = std::thread::Builder::new()
            .name("mesh-maintenance-scheduler".to_string())
            .spawn(move || {
                mesh_core::set_current_thread_priority_below_normal();
                info!("[MAINTENANCE] Single-track background maintenance scheduler started (initial delay: 10s).");

                // 启动冷窗期：前 10 秒让给前台 UI、网络发现与用户交互
                std::thread::sleep(Duration::from_secs(10));

                loop {
                    let backfilled = Self::run_maintenance_cycle(&state);

                    // 若本轮闲时补齐了漏网文档，60 秒后继续下一批（仍受前台让步保护）；否则休眠 30 分钟
                    let sleep_secs = if backfilled > 0 { 60 } else { 30 * 60 };
                    std::thread::sleep(Duration::from_secs(sleep_secs));
                }
            });
    }

    fn run_maintenance_cycle(state: &Arc<DaemonState>) -> usize {
        // 等待前台脱离高频交互窗口再启动本轮维护
        state.yield_for_foreground(3000);

        // 1. 优先执行知识库漏网文档 SQL 差集补齐（纯数据库差集 ~10ms，零磁盘 WalkDir，立即释放空闲算力解析）
        let backfilled = Self::backfill_unindexed_kb_documents(state);
        state.yield_for_foreground(3000);

        // 2. 清理 7 天以上遗留的 .lanmesh.part 临时上传碎片
        Self::clean_expired_part_files(state);
        state.yield_for_foreground(3000);

        // 3. 共享目录微批离线增量对账（新增/变更文档直接增量投递给 KB 队列）
        let newly_indexed = Self::reconcile_shared_directories(state);
        if newly_indexed > 0 {
            state.thumbnails.wake_feeder();
        }
        state.yield_for_foreground(3000);

        // 4. 回收离线删除产生的孤儿缩略图与元数据资产
        Self::sweep_orphan_assets(state);

        backfilled
    }

    fn clean_expired_part_files(state: &Arc<DaemonState>) {
        let mut candidate_dirs = Vec::new();
        candidate_dirs.push(MeshDatabase::resolve_default_inbox_directory());
        if let Ok(guard) = state.core_read_conn.lock() {
            if let Ok(shares) = MeshDatabase::get_all_shared_directories(&guard) {
                for s in shares {
                    candidate_dirs.push(PathBuf::from(s.path));
                }
            }
        }

        let mut cleaned_count = 0;
        let now = std::time::SystemTime::now();
        let max_age = Duration::from_secs(7 * 24 * 3600);

        for dir in candidate_dirs {
            if !dir.exists() {
                continue;
            }
            state.yield_for_foreground(3000);
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file() {
                        if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
                            if file_name.ends_with(".lanmesh.part") {
                                let is_expired = entry
                                    .metadata()
                                    .ok()
                                    .and_then(|m| m.modified().ok())
                                    .and_then(|modified| now.duration_since(modified).ok())
                                    .map(|d| d > max_age)
                                    .unwrap_or(false);

                                if is_expired && std::fs::remove_file(&path).is_ok() {
                                    cleaned_count += 1;
                                    debug!("[MAINTENANCE] Cleaned expired part file: {:?}", path);
                                }
                            }
                        }
                    }
                }
            }
        }

        if cleaned_count > 0 {
            info!(
                "[MAINTENANCE] Cleaned {} orphaned .lanmesh.part temporary staging files",
                cleaned_count
            );
        }
    }

    fn reconcile_shared_directories(state: &Arc<DaemonState>) -> usize {
        let mut shares = {
            if let Ok(cfg) = state.config.lock() {
                cfg.shared_directories.clone()
            } else {
                Vec::new()
            }
        };
        if shares.is_empty() {
            return 0;
        }

        // 优先对账具体子目录，最后对账整盘根目录（如 E:\）
        shares.sort_by_key(|s| std::cmp::Reverse(s.len()));

        let mut total_newly_indexed = 0;
        let conn_ref = state.content_conn.clone();
        let kb_worker_opt = state.kb_worker.get().cloned();

        for share_path in shares {
            state.yield_for_foreground(3000);
            let st_yield = state.clone();
            let yield_cb = move || {
                st_yield.yield_for_foreground(3000);
            };
            let kb_cb_ref = kb_worker_opt.clone();
            let file_cb = move |p: &std::path::Path| {
                if let Some(ref kb) = kb_cb_ref {
                    kb.enqueue_file(p.to_path_buf());
                }
            };

            match DirectoryScanner::scan_and_index_cooperative(
                &share_path,
                &conn_ref,
                None,
                Some(&yield_cb),
                Some(&file_cb),
            ) {
                Ok(cnt) => {
                    total_newly_indexed += cnt;
                }
                Err(e) => {
                    warn!("[MAINTENANCE] Cooperative scan failed for {:?}: {:?}", share_path, e);
                }
            }
        }

        if total_newly_indexed > 0 {
            info!(
                "[MAINTENANCE] Silent directory reconciliation finished: {} new/modified files indexed",
                total_newly_indexed
            );
        }
        total_newly_indexed
    }

    fn sweep_orphan_assets(state: &Arc<DaemonState>) {
        let thumb_dir = state.thumbnails.get_thumb_dir();
        let guard = mesh_core::lock_conn_safe(&state.content_conn);
        if let Ok(swept) = MeshDatabase::sweep_orphan_assets(&guard, Some(&thumb_dir), 0) {
            if swept > 0 {
                info!(
                    "[MAINTENANCE] Swept {} orphaned file assets (AI metadata & thumbnails)",
                    swept
                );
            }
        }
    }

    fn backfill_unindexed_kb_documents(state: &Arc<DaemonState>) -> usize {
        let Some(kb) = state.kb_worker.get() else {
            return 0;
        };

        // 每次巡检最多通过 SQL 差集补齐 500 篇漏网文档，完全不触发磁盘全盘 WalkDir
        let candidate_paths = {
            if let Ok(guard) = state.content_read_conn.lock() {
                match MeshDatabase::list_unindexed_kb_file_paths(&guard, 500) {
                    Ok(list) => list,
                    Err(e) => {
                        warn!("[MAINTENANCE] list_unindexed_kb_file_paths failed: {}", e);
                        Vec::new()
                    }
                }
            } else {
                Vec::new()
            }
        };

        if candidate_paths.is_empty() {
            return 0;
        }

        let mut enqueued = 0usize;
        for (idx, path_str) in candidate_paths.into_iter().enumerate() {
            if idx % 50 == 0 {
                state.yield_for_foreground(3000);
            }
            let p = PathBuf::from(&path_str);
            if p.exists() && kb.enqueue_file(p) {
                enqueued += 1;
            }
        }

        if enqueued > 0 {
            info!(
                "[MAINTENANCE] Backfilled {} unindexed KB documents via SQL diff (zero WalkDir)",
                enqueued
            );
        }
        enqueued
    }
}
