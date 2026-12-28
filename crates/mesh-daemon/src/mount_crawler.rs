use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::{Mutex, Notify};
use tracing::{info, warn};

use mesh_core::{
    compute_virtual_hash, normalize_mounted_path, MeshDatabase,
};
use mesh_protocol::rest::{ActiveTaskInfo, MountedFileDto};
use rusqlite::params;

use crate::mount_worker::MountSniffJob;
use crate::routes::mounts::create_storage_provider;
use crate::state::DaemonState;

/// 单个目录爬取作业
#[derive(Clone, Debug)]
pub struct MountCrawlJob {
    pub mount_id: String,
    pub dir_path: String,
    pub depth: usize,
}

/// 全局单队列共享状态（严格单总队列、持久 Worker）
struct MountCrawlInner {
    queue: VecDeque<MountCrawlJob>,
    enqueued: HashSet<(String, String)>, // (mount_id, dir_path) 去重池
    total_dirs: AtomicUsize,
    completed_dirs: AtomicUsize,
    in_flight: AtomicUsize,
    current_mount_name: Option<String>,
}

#[derive(Clone)]
pub struct MountCrawlWorker {
    inner: Arc<Mutex<MountCrawlInner>>,
    notify: Arc<Notify>,
    state: Arc<DaemonState>,
}

impl MountCrawlWorker {
    /// 启动常驻的单队列爬虫调度器（1 个常驻 Worker 顺序平滑爬取，防网盘或 NAS 产生并发过载与 429）
    pub fn start(state: Arc<DaemonState>) -> Self {
        let inner = Arc::new(Mutex::new(MountCrawlInner {
            queue: VecDeque::new(),
            enqueued: HashSet::new(),
            total_dirs: AtomicUsize::new(0),
            completed_dirs: AtomicUsize::new(0),
            in_flight: AtomicUsize::new(0),
            current_mount_name: None,
        }));
        let notify = Arc::new(Notify::new());

        let worker = Self {
            inner,
            notify,
            state: state.clone(),
        };

        let worker_clone = worker.clone();
        tokio::spawn(async move {
            worker_clone.run_worker_loop().await;
        });

        info!("MountCrawlWorker started with 1 background crawler worker and SQLite checkpoint persistence.");
        worker
    }

    /// 恢复上次未完成的断点爬取，或在首次挂载时启动爬取
    pub async fn resume_or_start_crawl(&self, mount_id: &str, start_dir: &str) {
        let norm_start = normalize_mounted_path(start_dir);

        // 1. 先查数据库检查是否有未完成的 pending 目录（断点恢复）
        let pending_dirs = {
            let conn = self.state.read_conn.lock().unwrap();
            MeshDatabase::get_pending_crawl_dirs(&conn, mount_id).unwrap_or_default()
        };

        let mut added = 0;
        {
            let mut q = self.inner.lock().await;
            if !pending_dirs.is_empty() {
                info!(
                    "[MOUNT_CRAWLER] Resuming {} pending directories from SQLite checkpoint for mount [{}]",
                    pending_dirs.len(),
                    mount_id
                );
                for (dir_path, depth) in pending_dirs {
                    if q.enqueued.insert((mount_id.to_string(), dir_path.clone())) {
                        q.queue.push_back(MountCrawlJob {
                            mount_id: mount_id.to_string(),
                            dir_path,
                            depth,
                        });
                        added += 1;
                    }
                }
            } else {
                // 检查是否已经同步过，且没有未完成任务
                let last_synced = {
                    let conn = self.state.read_conn.lock().unwrap();
                    MeshDatabase::get_storage_mount(&conn, mount_id)
                        .ok()
                        .flatten()
                        .map(|m| m.last_synced_at)
                        .unwrap_or(0)
                };

                if last_synced == 0 {
                    // 全新挂载点，首次建库入队
                    {
                        let conn = self.state.conn.lock().unwrap();
                        let _ = MeshDatabase::enqueue_crawl_dir(&conn, mount_id, &norm_start, 0);
                    }
                    if q.enqueued.insert((mount_id.to_string(), norm_start.clone())) {
                        q.queue.push_back(MountCrawlJob {
                            mount_id: mount_id.to_string(),
                            dir_path: norm_start,
                            depth: 0,
                        });
                        added += 1;
                    }
                }
            }

            if added > 0 {
                q.total_dirs.fetch_add(added, Ordering::SeqCst);
            }
        }

        if added > 0 {
            self.sync_active_task().await;
            self.notify.notify_waiters();
        }
    }

    /// 用户手动触发强制重新完整扫描（重置进度并从头开始）
    pub async fn force_fresh_crawl(&self, mount_id: &str, start_dir: &str) {
        let norm_start = normalize_mounted_path(start_dir);

        {
            let conn = self.state.conn.lock().unwrap();
            let _ = MeshDatabase::reset_mount_crawl_progress(&conn, mount_id);
            let _ = MeshDatabase::enqueue_crawl_dir(&conn, mount_id, &norm_start, 0);
        }

        let mut added = false;
        {
            let mut q = self.inner.lock().await;
            // 清除该 mount 已记录的内存去重
            q.enqueued.retain(|(m, _)| m != mount_id);
            if q.enqueued.insert((mount_id.to_string(), norm_start.clone())) {
                q.queue.push_back(MountCrawlJob {
                    mount_id: mount_id.to_string(),
                    dir_path: norm_start,
                    depth: 0,
                });
                q.total_dirs.fetch_add(1, Ordering::SeqCst);
                added = true;
            }
        }

        if added {
            self.sync_active_task().await;
            self.notify.notify_waiters();
        }
    }

    /// Worker 主循环
    async fn run_worker_loop(&self) {
        loop {
            let job_opt = {
                let mut q = self.inner.lock().await;
                if let Some(job) = q.queue.pop_front() {
                    q.in_flight.fetch_add(1, Ordering::SeqCst);
                    Some(job)
                } else {
                    None
                }
            };

            let job = match job_opt {
                Some(j) => j,
                None => {
                    self.notify.notified().await;
                    continue;
                }
            };

            self.process_job(&job).await;

            {
                let q = self.inner.lock().await;
                q.in_flight.fetch_sub(1, Ordering::SeqCst);
                q.completed_dirs.fetch_add(1, Ordering::SeqCst);
            }

            self.sync_active_task().await;
        }
    }

    /// 处理单个目录爬取与子目录分发
    async fn process_job(&self, job: &MountCrawlJob) {
        let mount_opt = {
            let conn = self.state.read_conn.lock().unwrap();
            MeshDatabase::get_storage_mount(&conn, &job.mount_id).ok().flatten()
        };

        let mount = match mount_opt {
            Some(m) if m.is_enabled && m.allow_index_search && m.status != "offline" && m.status != "auth_expired" => m,
            _ => return,
        };

        {
            let mut q = self.inner.lock().await;
            q.current_mount_name = Some(mount.name.clone());
        }

        let provider = match create_storage_provider(&mount) {
            Ok(p) => p,
            Err(e) => {
                warn!("[MOUNT_CRAWLER] Failed to create provider for mount [{}]: {}", mount.name, e);
                let conn = self.state.conn.lock().unwrap();
                let _ = MeshDatabase::mark_crawl_dir_failed(&conn, &job.mount_id, &job.dir_path);
                return;
            }
        };

        let norm_path = normalize_mounted_path(&job.dir_path);
        // 若前台正在进行目录浏览，后台爬虫主动让步，防止抢占 WebDAV 服务端连接
        while self.state.is_mount_browse_active() {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        let browse_res = match provider.browse(&norm_path).await {
            Ok(res) => res,
            Err(e) => {
                let err_str = e.to_string();
                warn!("[MOUNT_CRAWLER] Failed to browse dir [{}] on mount [{}]: {}", norm_path, mount.name, err_str);
                let conn = self.state.conn.lock().unwrap();
                let _ = MeshDatabase::mark_crawl_dir_failed(&conn, &job.mount_id, &norm_path);
                if err_str.contains("AuthFailed") || err_str.contains("111") {
                    let _ = MeshDatabase::update_mount_status(&conn, &mount.mount_id, "auth_expired", Some(&err_str));
                }
                return;
            }
        };

        // 查询已有缩略图，避免抹除
        let existing_thumbnails: std::collections::HashMap<String, String> = {
            let conn = self.state.read_conn.lock().unwrap();
            let stmt = conn.prepare(
                "SELECT relative_path, thumbnail_file FROM mounted_files WHERE mount_id = ?1 AND parent_dir = ?2 AND thumbnail_file IS NOT NULL"
            ).ok();
            let mut map = std::collections::HashMap::new();
            if let Some(mut s) = stmt {
                if let Ok(rows) = s.query_map(params![mount.mount_id, norm_path], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                }) {
                    for r in rows.flatten() {
                        map.insert(r.0, r.1);
                    }
                }
            }
            map
        };

        let mut files_to_upsert = Vec::new();
        let mut media_to_sniff = Vec::new();
        let mut subdirs_to_crawl = Vec::new();

        for entry in browse_res.entries {
            let etag_str = entry.etag.clone().unwrap_or_else(|| entry.modified_at.to_string());
            let vhash = compute_virtual_hash(&mount.mount_id, &entry.path, &etag_str, entry.size);

            let thumb_cached = existing_thumbnails.get(&entry.path).cloned().or_else(|| {
                let poster_name = format!("{}_poster.webp", vhash);
                if self.state.thumbnails.has_thumbnail(&poster_name) {
                    Some(poster_name)
                } else if self.state.thumbnails.has_thumbnail(&vhash) {
                    Some(format!("{}.webp", vhash))
                } else {
                    None
                }
            });

            if entry.is_dir {
                if job.depth < 20 {
                    subdirs_to_crawl.push(entry.path.clone());
                }
            } else if (entry.mime_type.starts_with("image/") || entry.mime_type.starts_with("video/")) && thumb_cached.is_none() {
                // 仅对尚未生成过缩略图的多媒体排队嗅探，极大降低重复请求与带宽开销
                media_to_sniff.push(MountSniffJob {
                    mount_id: mount.mount_id.clone(),
                    relative_path: entry.path.clone(),
                    virtual_hash: vhash.clone(),
                    mime_type: entry.mime_type.clone(),
                    file_size: entry.size,
                    is_front_batch: false,
                });
            }

            files_to_upsert.push(MountedFileDto {
                mount_id: mount.mount_id.clone(),
                relative_path: entry.path,
                parent_dir: norm_path.clone(),
                file_name: entry.name,
                file_size: entry.size,
                mime_type: entry.mime_type,
                etag: entry.etag,
                modified_at: entry.modified_at,
                virtual_hash: vhash,
                thumbnail_file: thumb_cached,
                movie_title: None,
                is_dir: entry.is_dir,
                has_gps: false,
                latitude: None,
                longitude: None,
                taken_at: None,
                width: None,
                height: None,
            });
        }

        // 原子持久化入库当前目录的文件快照，并持久化断点状态
        {
            let conn = self.state.conn.lock().unwrap();
            let _ = conn.execute_batch("BEGIN IMMEDIATE;");
            let _ = conn.execute(
                "DELETE FROM mounted_files WHERE mount_id = ?1 AND parent_dir = ?2",
                params![mount.mount_id, norm_path],
            );
            let _ = MeshDatabase::batch_upsert_mounted_files(&conn, &files_to_upsert);
            
            // 标记当前目录为 completed
            let _ = MeshDatabase::mark_crawl_dir_completed(&conn, &mount.mount_id, &norm_path);

            // 将发现的子目录持久化入库为 pending，确保断电或重启不丢失
            for sub_dir in &subdirs_to_crawl {
                let norm_sub = normalize_mounted_path(sub_dir);
                let _ = MeshDatabase::enqueue_crawl_dir(&conn, &mount.mount_id, &norm_sub, job.depth + 1);
            }

            let _ = conn.execute_batch("COMMIT;");
        }

        // 多媒体文件投递给多 Worker 进行 EXIF/缩略图/TMDB 海报提取
        if !media_to_sniff.is_empty() {
            if let Some(worker) = self.state.mount_worker.get() {
                worker.enqueue_jobs(media_to_sniff).await;
            }
        }

        // 子目录推入内存任务队列
        if !subdirs_to_crawl.is_empty() {
            let mut newly_added = 0;
            {
                let mut q = self.inner.lock().await;
                for sub_dir in subdirs_to_crawl {
                    let norm_sub = normalize_mounted_path(&sub_dir);
                    if q.enqueued.insert((mount.mount_id.clone(), norm_sub.clone())) {
                        q.queue.push_back(MountCrawlJob {
                            mount_id: mount.mount_id.clone(),
                            dir_path: norm_sub,
                            depth: job.depth + 1,
                        });
                        newly_added += 1;
                    }
                }
                if newly_added > 0 {
                    q.total_dirs.fetch_add(newly_added, Ordering::SeqCst);
                }
            }
            if newly_added > 0 {
                self.sync_active_task().await;
            }
        }

        // 保护性平滑节流：本地 WebDAV 30ms，云端网盘 300ms
        let sleep_ms = match mount.protocol.as_str() {
            "webdav" => 30,
            _ => 300,
        };
        tokio::time::sleep(std::time::Duration::from_millis(sleep_ms)).await;
    }

    /// 同步进度至顶部全局任务栏，并在整棵树遍历彻底完成时标记 last_synced_at
    async fn sync_active_task(&self) {
        let (total, completed, in_flight, queue_len, mount_name) = {
            let q = self.inner.lock().await;
            (
                q.total_dirs.load(Ordering::SeqCst),
                q.completed_dirs.load(Ordering::SeqCst),
                q.in_flight.load(Ordering::SeqCst),
                q.queue.len(),
                q.current_mount_name.clone().unwrap_or_else(|| "网络存储".to_string()),
            )
        };

        if in_flight == 0 && queue_len == 0 {
            if completed > 0 {
                // 检查数据库中是否还有任何 pending 的目录
                let has_pending = {
                    let conn = self.state.read_conn.lock().unwrap();
                    let mounts = MeshDatabase::list_storage_mounts(&conn).unwrap_or_default();
                    mounts.iter().any(|m| {
                        MeshDatabase::count_pending_crawl_dirs(&conn, &m.mount_id).unwrap_or(0) > 0
                    })
                };

                if !has_pending {
                    // 全量同步彻底达成：更新 last_synced_at
                    {
                        let conn = self.state.conn.lock().unwrap();
                        let mounts = MeshDatabase::list_storage_mounts(&conn).unwrap_or_default();
                        for m in mounts {
                            let _ = MeshDatabase::update_mount_synced(&conn, &m.mount_id, chrono::Utc::now().timestamp_millis());
                        }
                    }

                    self.state.set_active_task(Some(ActiveTaskInfo {
                        task_id: "mount_crawl".to_string(),
                        title: format!("已完成网络存储「{}」目录索引", mount_name),
                        progress: 1.0,
                        completed,
                        total,
                        status: "completed".to_string(),
                        updated_at: chrono::Utc::now().timestamp_millis(),
                    }));

                    let state_clone = self.state.clone();
                    let inner_clone = self.inner.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                        let mut q = inner_clone.lock().await;
                        if q.in_flight.load(Ordering::SeqCst) == 0 && q.queue.is_empty() {
                            state_clone.set_active_task(None);
                            q.enqueued.clear();
                            q.total_dirs.store(0, Ordering::SeqCst);
                            q.completed_dirs.store(0, Ordering::SeqCst);
                        }
                    });
                }
            }
        } else {
            let progress = if total > 0 {
                (completed as f32 / total as f32).clamp(0.0, 0.99)
            } else {
                0.0
            };

            self.state.set_active_task(Some(ActiveTaskInfo {
                task_id: "mount_crawl".to_string(),
                title: format!("正在索引网络存储「{}」...", mount_name),
                progress,
                completed,
                total,
                status: "running".to_string(),
                updated_at: chrono::Utc::now().timestamp_millis(),
            }));
        }
    }
}
