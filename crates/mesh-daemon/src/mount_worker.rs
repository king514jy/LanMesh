use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::{Mutex, Notify};
use tracing::{debug, info};

use mesh_core::{
    extract_embedded_jpeg_thumbnail, extract_photo_metadata_from_bytes, MeshDatabase,
    StorageProvider, WebDavProvider,
};
use mesh_protocol::rest::ActiveTaskInfo;
use rusqlite::params;

use crate::state::DaemonState;

/// 单个远程挂载嗅探作业项
#[derive(Clone, Debug)]
pub struct MountSniffJob {
    pub mount_id: String,
    pub relative_path: String,
    pub virtual_hash: String,
    pub mime_type: String,
    pub file_size: u64,
    pub is_front_batch: bool,
}

/// 全局单队列共享状态（严格多 Worker、单总队列）
struct MountQueueInner {
    queue: VecDeque<MountSniffJob>,
    enqueued_hashes: HashSet<String>,
    total_jobs: AtomicUsize,
    completed_jobs: AtomicUsize,
    in_flight: AtomicUsize,
}

#[derive(Clone)]
pub struct MountMetaWorker {
    inner: Arc<Mutex<MountQueueInner>>,
    notify: Arc<Notify>,
    state: Arc<DaemonState>,
    providers: Arc<tokio::sync::RwLock<std::collections::HashMap<String, (String, Arc<WebDavProvider>)>>>,
}

impl MountMetaWorker {
    /// 初始化并启动常驻的多 Worker 单队列消费者调度器（4 个 Worker 并发从同一个总队列消费）
    pub fn start(state: Arc<DaemonState>, num_workers: usize) -> Self {
        let inner = Arc::new(Mutex::new(MountQueueInner {
            queue: VecDeque::new(),
            enqueued_hashes: HashSet::new(),
            total_jobs: AtomicUsize::new(0),
            completed_jobs: AtomicUsize::new(0),
            in_flight: AtomicUsize::new(0),
        }));
        let notify = Arc::new(Notify::new());

        let worker = Self {
            inner,
            notify,
            state: state.clone(),
            providers: Arc::new(tokio::sync::RwLock::new(std::collections::HashMap::new())),
        };

        // 启动常驻多 Worker 池
        for worker_id in 0..num_workers {
            let worker_clone = worker.clone();
            tokio::spawn(async move {
                worker_clone.run_worker_loop(worker_id).await;
            });
        }

        info!("MountMetaWorker started with {} concurrent workers on a single shared queue.", num_workers);
        worker
    }

    /// 生产者入口：将一批新文件追加到全局单队列中（自动去重并平滑增加总数）
    pub async fn enqueue_jobs(&self, jobs: Vec<MountSniffJob>) {
        if jobs.is_empty() {
            return;
        }

        let mut newly_added = 0;
        {
            let mut q = self.inner.lock().await;
            for job in jobs {
                if q.enqueued_hashes.insert(job.virtual_hash.clone()) {
                    q.queue.push_back(job);
                    newly_added += 1;
                }
            }
            if newly_added > 0 {
                q.total_jobs.fetch_add(newly_added, Ordering::SeqCst);
            }
        }

        if newly_added > 0 {
            self.sync_active_task().await;
            // 唤醒所有在等待任务的 Worker
            self.notify.notify_waiters();
        }
    }

    /// 若前台正在进行目录浏览，后台嗅探/缩略图 Worker 自动短暂让步，确保主窗浏览零阻塞
    async fn wait_for_foreground_browse(&self) {
        while self.state.is_mount_browse_active() {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
    }

    /// 复用或按配置指纹重建 WebDavProvider（保持 HTTP Keep-Alive 连接池复用，避免频繁新建 Client）
    async fn get_or_create_provider(
        &self,
        mount: &mesh_protocol::rest::StorageMountDto,
    ) -> Result<Arc<WebDavProvider>, mesh_core::StorageError> {
        let fingerprint = format!(
            "{}|{}|{:?}|{:?}|{}",
            mount.endpoint_url,
            mount.root_path,
            mount.username,
            mount.password,
            mount.bind_interface
        );
        {
            let guard = self.providers.read().await;
            if let Some((fp, provider)) = guard.get(&mount.mount_id) {
                if fp == &fingerprint {
                    return Ok(provider.clone());
                }
            }
        }
        let provider = Arc::new(WebDavProvider::new(
            mount.mount_id.clone(),
            mount.endpoint_url.clone(),
            mount.root_path.clone(),
            mount.username.as_deref(),
            mount.password.as_deref(),
            &mount.bind_interface,
        )?);
        {
            let mut guard = self.providers.write().await;
            guard.insert(mount.mount_id.clone(), (fingerprint, provider.clone()));
        }
        Ok(provider)
    }

    /// 单个 Worker 的消费循环（从同一个全局总队列消费）
    async fn run_worker_loop(&self, worker_id: usize) {
        loop {
            // 前台目录浏览优先：取任务前先检查是否有前台浏览正在进行
            self.wait_for_foreground_browse().await;

            // 1. 从唯一的全局单队列获取任务
            let job_opt = {
                let mut q = self.inner.lock().await;
                if let Some(job) = q.queue.pop_front() {
                    q.in_flight.fetch_add(1, Ordering::SeqCst);
                    Some(job)
                } else {
                    None
                }
            };

            // 2. 若队列为空，等待唤醒通知
            let job = match job_opt {
                Some(j) => j,
                None => {
                    self.notify.notified().await;
                    continue;
                }
            };

            // 3. 执行嗅探与缩略图处理
            self.process_job(&job).await;

            // 4. 完成任务计数推进并同步到全局任务系统
            {
                let q = self.inner.lock().await;
                q.in_flight.fetch_sub(1, Ordering::SeqCst);
                q.completed_jobs.fetch_add(1, Ordering::SeqCst);
            }

            self.sync_active_task().await;
            debug!("Worker #{} finished job: {:?}", worker_id, job.relative_path);
        }
    }

    /// 执行具体的头部 128KB 嗅探与缩略图本地存储
    async fn process_job(&self, job: &MountSniffJob) {
        // 先查数据库获取 mount 配置
        let mount_opt = {
            if let Ok(conn) = self.state.read_conn.lock() {
                MeshDatabase::get_storage_mount(&conn, &job.mount_id).unwrap_or(None)
            } else {
                None
            }
        };

        let mount = match mount_opt {
            Some(m) => m,
            None => return,
        };

        let provider = match self.get_or_create_provider(&mount).await {
            Ok(p) => p,
            Err(_) => return,
        };

        if job.mime_type.starts_with("image/") {
            // 优先拉取前 512KB 头部（足够覆盖专业单反相机 RAW 与手机 64MB/108MB 高像素图的完整 EXIF 与 IFD1 内嵌微缩图）
            if let Ok(Ok(head_bytes)) = tokio::time::timeout(
                std::time::Duration::from_secs(30),
                provider.read_range(&job.relative_path, 0, 524_288),
            )
            .await
            {
                // A. 提取 EXIF 与 GPS 并持久化（photo_metadata 属于内容库 content_conn）
                if let Some(photo_meta) = extract_photo_metadata_from_bytes(&head_bytes) {
                    if let Ok(conn) = self.state.content_conn.lock() {
                        let now = chrono::Utc::now().timestamp_millis();
                        let _ = conn.execute(
                            r#"
                            INSERT INTO photo_metadata (
                                file_hash, width, height, orientation, taken_at,
                                latitude, longitude, altitude, camera_make, camera_model,
                                lens_model, focal_length, aperture, shutter_speed, iso, updated_at
                            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                            ON CONFLICT(file_hash) DO UPDATE SET
                                width = COALESCE(excluded.width, photo_metadata.width),
                                height = COALESCE(excluded.height, photo_metadata.height),
                                latitude = COALESCE(excluded.latitude, photo_metadata.latitude),
                                longitude = COALESCE(excluded.longitude, photo_metadata.longitude),
                                taken_at = COALESCE(excluded.taken_at, photo_metadata.taken_at),
                                updated_at = excluded.updated_at
                            "#,
                            params![
                                job.virtual_hash,
                                photo_meta.width.map(|v| v as i64),
                                photo_meta.height.map(|v| v as i64),
                                photo_meta.orientation as i64,
                                photo_meta.taken_at,
                                photo_meta.latitude,
                                photo_meta.longitude,
                                photo_meta.altitude,
                                photo_meta.camera_make,
                                photo_meta.camera_model,
                                photo_meta.lens_model,
                                photo_meta.focal_length,
                                photo_meta.aperture,
                                photo_meta.shutter_speed,
                                photo_meta.iso.map(|v| v as i64),
                                now
                            ],
                        );
                    }
                } else {
                    // 若无 EXIF 摄影参数（如截屏/网络图片），也记录一条基础占位，标明该文件已完成扫描，防止下次进目录反复入队
                    if let Ok(conn) = self.state.content_conn.lock() {
                        let now = chrono::Utc::now().timestamp_millis();
                        let _ = conn.execute(
                            "INSERT OR IGNORE INTO photo_metadata (file_hash, orientation, updated_at) VALUES (?1, 1, ?2)",
                            params![job.virtual_hash, now],
                        );
                    }
                }

                // B. 若为目录前 4 张照片（首屏卡片），拉取全量直接生成 1024 高清缩略图（同时自动下采样生成 256 基础图）
                let mut thumb_saved = false;
                if job.is_front_batch
                    && !self.state.thumbnails.has_hd_thumbnail(&job.virtual_hash)
                    && job.file_size <= 200 * 1024 * 1024
                    && job.file_size > 0
                {
                    self.wait_for_foreground_browse().await;
                    if let Ok(Ok(full_bytes)) = tokio::time::timeout(
                        std::time::Duration::from_secs(30),
                        provider.read_range(&job.relative_path, 0, job.file_size as usize),
                    )
                    .await
                    {
                        let orientation: Option<u16> = {
                            if let Ok(conn) = self.state.content_read_conn.lock() {
                                conn.query_row(
                                    "SELECT orientation FROM photo_metadata WHERE file_hash = ?1",
                                    params![job.virtual_hash],
                                    |r| r.get(0),
                                ).ok()
                            } else {
                                None
                            }
                        };
                        let tg = self.state.thumbnails.clone();
                        let vhash = job.virtual_hash.clone();
                        let gen_res = tokio::task::spawn_blocking(move || {
                            tg.generate_hd_thumbnail_from_bytes(&full_bytes, &vhash, orientation)
                        }).await;

                        if gen_res.is_ok() {
                            let thumb_name = format!("{}.webp", job.virtual_hash);
                            if let Ok(conn) = self.state.conn.lock() {
                                let _ = MeshDatabase::update_mounted_file_thumbnail(
                                    &conn,
                                    &job.mount_id,
                                    &job.relative_path,
                                    &thumb_name,
                                );
                            }
                            thumb_saved = true;
                        }
                    }
                }

                // C. 普通批次：尝试提取 EXIF IFD1 内嵌微缩图（CPU 缩放/编码下沉至 blocking 线程池，严禁阻塞 Tokio 异步线程）
                if !thumb_saved {
                    if let Some(embedded_jpeg) = extract_embedded_jpeg_thumbnail(&head_bytes) {
                        let thumb_dir = self.state.thumbnails.get_thumb_dir();
                        let vhash = job.virtual_hash.clone();
                        let save_res = tokio::task::spawn_blocking(move || {
                            mesh_core::music::save_cover_as_thumbnail(
                                &embedded_jpeg,
                                &vhash,
                                &thumb_dir,
                            )
                        })
                        .await;
                        if let Ok(Ok(saved_name)) = save_res {
                            if let Ok(conn) = self.state.conn.lock() {
                                let _ = MeshDatabase::update_mounted_file_thumbnail(
                                    &conn,
                                    &job.mount_id,
                                    &job.relative_path,
                                    &saved_name,
                                );
                            }
                            thumb_saved = true;
                        }
                    }
                }

                // D. 若无内嵌缩略图且文件在 200MB 内，拉取全量转为本地 WebP 缩略图（完美覆盖手机 64MB/108MB 与单反 RAW）
                if !thumb_saved
                    && !self.state.thumbnails.has_thumbnail(&job.virtual_hash)
                    && job.file_size <= 200 * 1024 * 1024
                    && job.file_size > 0
                {
                    self.wait_for_foreground_browse().await;
                    if let Ok(Ok(full_bytes)) = tokio::time::timeout(
                        std::time::Duration::from_secs(30),
                        provider.read_range(&job.relative_path, 0, job.file_size as usize),
                    )
                    .await
                    {
                        let thumb_dir = self.state.thumbnails.get_thumb_dir();
                        let vhash = job.virtual_hash.clone();
                        let save_res = tokio::task::spawn_blocking(move || {
                            mesh_core::music::save_cover_as_thumbnail(
                                &full_bytes,
                                &vhash,
                                &thumb_dir,
                            )
                        })
                        .await;
                        if let Ok(Ok(saved_name)) = save_res {
                            if let Ok(conn) = self.state.conn.lock() {
                                let _ = MeshDatabase::update_mounted_file_thumbnail(
                                    &conn,
                                    &job.mount_id,
                                    &job.relative_path,
                                    &saved_name,
                                );
                            }
                        }
                    }
                }
            }
        } else if job.mime_type.starts_with("video/") {
            // D. 视频文件：通过 FFmpeg / MPV 远程 Range 抓取首关键帧转为 WebP 缩略图（若失败走切片兜底）
            let thumb_dir = self.state.thumbnails.get_thumb_dir();
            let thumb_filename = format!("{}.webp", job.virtual_hash);
            let out_path = thumb_dir.join(&thumb_filename);

            if !out_path.exists() {
                self.wait_for_foreground_browse().await;
                let video_url = provider.build_full_url(&job.relative_path);
                let auth_header = provider.auth_header().map(|s| s.to_string());
                let out_clone = out_path.clone();

                let ok = tokio::task::spawn_blocking(move || {
                    run_remote_ffmpeg_thumbnail(&video_url, auth_header.as_deref(), &out_clone)
                })
                .await
                .unwrap_or(false);

                // 若 FFmpeg / MPV 远程截帧失败，拉取视频中段切片（大文件避开前10MB广告片头）到临时文件交由系统原生引擎生成
                if !ok {
                    self.wait_for_foreground_browse().await;
                    let offset = if job.file_size > 30 * 1024 * 1024 {
                        10 * 1024 * 1024 // 避开前 10MB 广告与片头黑场
                    } else {
                        0
                    };
                    if let Ok(Ok(slice_bytes)) = tokio::time::timeout(
                        std::time::Duration::from_secs(30),
                        provider.read_range(&job.relative_path, offset, 3 * 1024 * 1024),
                    )
                    .await
                    {
                        let temp_file = std::env::temp_dir().join(format!("lanmesh_temp_{}.mp4", job.virtual_hash));
                        if tokio::fs::write(&temp_file, &slice_bytes).await.is_ok() {
                            let thumbnails = self.state.thumbnails.clone();
                            let temp_clone = temp_file.clone();
                            let out_clone = out_path.clone();
                            let _ = tokio::task::spawn_blocking(move || {
                                thumbnails.generate_video_thumbnail(&temp_clone, &out_clone)
                            }).await;
                            let _ = tokio::fs::remove_file(&temp_file).await;
                        }
                    }
                }
            }

            if out_path.exists() {
                if let Ok(conn) = self.state.conn.lock() {
                    let _ = MeshDatabase::update_mounted_file_thumbnail(
                        &conn,
                        &job.mount_id,
                        &job.relative_path,
                        &thumb_filename,
                    );
                }
            }
        }
    }

    /// 同步单总队列的唯一进度到系统 ActiveTask（保证进度永远严格单调递增）
    async fn sync_active_task(&self) {
        let (total, completed, in_flight, queue_len) = {
            let q = self.inner.lock().await;
            (
                q.total_jobs.load(Ordering::SeqCst),
                q.completed_jobs.load(Ordering::SeqCst),
                q.in_flight.load(Ordering::SeqCst),
                q.queue.len(),
            )
        };

        if total == 0 {
            return;
        }

        let is_all_done = queue_len == 0 && in_flight == 0 && completed >= total;
        let progress = if total > 0 {
            (completed as f32 / total as f32).clamp(0.0, 1.0)
        } else {
            1.0
        };

        self.state.set_active_task(Some(ActiveTaskInfo {
            task_id: "webdav_meta_sniff".to_string(),
            title: if is_all_done {
                "照片与视频缩略图处理完毕".to_string()
            } else {
                format!("正在提取照片与视频缩略图 ({}/{})", completed, total)
            },
            progress,
            completed,
            total,
            status: if is_all_done {
                "completed".to_string()
            } else {
                "running".to_string()
            },
            updated_at: chrono::Utc::now().timestamp_millis(),
        }));

        // 全部完成后，延迟重置状态机，保持 3.5 秒展示给用户
        if is_all_done {
            let inner_clone = self.inner.clone();
            let state_clone = self.state.clone();
            tokio::spawn(async move {
                tokio::time::sleep(tokio::time::Duration::from_secs(4)).await;
                let mut q = inner_clone.lock().await;
                if q.queue.is_empty() && q.in_flight.load(Ordering::SeqCst) == 0 {
                    q.total_jobs.store(0, Ordering::SeqCst);
                    q.completed_jobs.store(0, Ordering::SeqCst);
                    q.enqueued_hashes.clear();
                    state_clone.set_active_task(None);
                }
            });
        }
    }
}

/// 调用 FFmpeg 对远程视频流进行 HTTP Range 抽帧并输出 WebP 封面
pub fn run_remote_ffmpeg_thumbnail(
    video_url: &str,
    auth_header: Option<&str>,
    out_path: &std::path::Path,
) -> bool {
    // 1. 优先查找应用内置或系统的 ffmpeg 二进制 (打包在 bin/ffmpeg.exe 或系统 PATH)
    if let Some(ffmpeg_path) = mesh_core::find_binary("ffmpeg") {
        let try_capture = |seek_time: &str| -> bool {
            let mut cmd = std::process::Command::new(&ffmpeg_path);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
            }

            cmd.arg("-y");
            cmd.arg("-ss").arg(seek_time);

            if let Some(auth) = auth_header {
                cmd.arg("-headers").arg(format!("Authorization: {}\r\n", auth));
            }

            cmd.arg("-i").arg(video_url);
            cmd.arg("-vframes").arg("1");
            cmd.arg("-vf").arg("scale='min(480,iw)':-1");
            cmd.arg(out_path.to_str().unwrap_or_default());

            if let Ok(output) = cmd.output() {
                output.status.success() && out_path.exists()
            } else {
                false
            }
        };

        // 阶梯式智能避黑尝试策略：优先截取 3分钟 / 2分钟 / 90秒 黄金正片位跳过片头黑场及压制广告，若短视频失败则回退至 45秒 / 15秒 / 5秒
        let seek_times = [
            "00:03:00",
            "00:02:00",
            "00:01:30",
            "00:00:45",
            "00:00:15",
            "00:00:05",
        ];

        let mut had_fallback = false;
        for time_pos in &seek_times {
            if try_capture(time_pos) {
                if !mesh_core::is_thumbnail_too_dark(out_path) {
                    return true;
                }
                had_fallback = true;
            }
        }
        if had_fallback && out_path.exists() {
            return true;
        }
    }

    // 2. 次选：内置打包的 MPV 播放器内核 (自带完整 libavcodec/FFmpeg 矩阵，支持直接抓取远程流关键帧)
    if let Some(mpv_path) = mesh_core::find_binary("mpv") {
        let temp_dir = std::env::temp_dir().join(format!("lanmesh_rem_mpv_{}", uuid::Uuid::new_v4()));
        let _ = std::fs::create_dir_all(&temp_dir);

        let try_mpv = |seek_time: &str| -> bool {
            let mut cmd = std::process::Command::new(&mpv_path);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
            }
            cmd.args(&[
                "--no-audio",
                &format!("--start={}", seek_time),
                "--frames=1",
                "--vo=image",
                "--vo-image-format=webp",
                &format!("--vo-image-outdir={}", temp_dir.display()),
            ]);

            if let Some(auth) = auth_header {
                cmd.arg(format!("--http-header-fields=Authorization: {}", auth));
            }

            cmd.arg(video_url);

            if let Ok(output) = cmd.output() {
                let generated = temp_dir.join("00000001.webp");
                if output.status.success() && generated.exists() {
                    let _ = std::fs::rename(&generated, out_path);
                    return out_path.exists();
                }
            }
            false
        };

        let seek_times = [
            "00:03:00",
            "00:02:00",
            "00:01:30",
            "00:00:45",
            "00:00:15",
            "00:00:05",
        ];
        let mut had_fallback = false;
        for time_pos in &seek_times {
            if try_mpv(time_pos) {
                if !mesh_core::is_thumbnail_too_dark(out_path) {
                    let _ = std::fs::remove_dir_all(&temp_dir);
                    return true;
                }
                had_fallback = true;
            }
        }
        let _ = std::fs::remove_dir_all(&temp_dir);
        if had_fallback && out_path.exists() {
            return true;
        }
    }

    // 3. 若均不可用，返回 false，调用方将拉取头部切片交由 Windows 原生外壳引擎生成
    false
}
