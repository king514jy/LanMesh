use anyhow::{Context, Result};
use rusqlite::params;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};
use tracing::{debug, info, warn};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
use windows::{
    core::{HSTRING, PCWSTR},
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::{
            CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, BITMAPINFO, BITMAPINFOHEADER,
            BI_RGB, DIB_RGB_COLORS, HBITMAP,
        },
        System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED},
        UI::Shell::{
            SHCreateItemFromParsingName, IShellItemImageFactory, SIIGBF_BIGGERSIZEOK,
            SIIGBF_THUMBNAILONLY,
        },
    },
};

/// Standard thumbnail dimension: 256x256 bounding box (compact high-res preview with Lanczos3 anti-aliasing)
pub const THUMBNAIL_MAX_WIDTH: u32 = 256;
pub const THUMBNAIL_MAX_HEIGHT: u32 = 256;

/// High-definition album preview dimension: 1024x1024 bounding box (for CoverFlow / large gallery views)
pub const HD_THUMBNAIL_MAX_WIDTH: u32 = 1024;
pub const HD_THUMBNAIL_MAX_HEIGHT: u32 = 1024;

/// 微秒级读取图片或 WebP/PSD 缩略图文件头尺寸（无需解码像素）
pub fn probe_image_dimensions(path: &Path) -> Option<(u32, u32)> {
    if crate::psd_helper::is_psd_file(path, None) {
        if let Some(dim) = crate::psd_helper::probe_psd_dimensions(path) {
            return Some(dim);
        }
    }
    image::image_dimensions(path).ok().filter(|&(w, h)| w > 0 && h > 0)
}

/// 快速探测文件是否大概率为文本文件（读取前 1024 字节验证 UTF-8 或无 0x00 空字节）
pub fn is_probably_text_file(path: &Path) -> bool {
    use std::io::Read;
    let mut file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut buf = [0u8; 1024];
    let n = match file.read(&mut buf) {
        Ok(n) => n,
        Err(_) => return false,
    };
    if n == 0 {
        return true;
    }
    if std::str::from_utf8(&buf[..n]).is_ok() {
        return true;
    }
    !buf[..n].contains(&0)
}

/// 快速探测 .ts 文件是否为真实 MPEG-2 Transport Stream（检查 188 或 204 字节同步头 0x47）
pub fn is_mpeg_ts_file(path: &Path) -> bool {
    use std::io::Read;
    let mut file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut buf = [0u8; 377];
    let n = match file.read(&mut buf) {
        Ok(n) => n,
        Err(_) => return false,
    };
    if n < 189 {
        return false;
    }
    (buf[0] == 0x47 && buf[188] == 0x47) || (n >= 205 && buf[0] == 0x47 && buf[204] == 0x47)
}

/// 综合路径与内容特征精准推导 MIME 类型（彻底杜绝将 .d.ts / .ts / 代码文件误判为视频）
pub fn detect_file_mime(path: &Path, size: u64) -> String {
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
    let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();

    if file_name.ends_with(".d.ts") || file_name.ends_with(".d.mts") || file_name.ends_with(".d.cts") {
        return "application/typescript".to_string();
    }

    if ext == "ts" {
        if size > 0 && is_mpeg_ts_file(path) {
            return "video/mp2t".to_string();
        } else {
            return "application/typescript".to_string();
        }
    }

    if ["tsx", "mts", "cts"].contains(&ext.as_str()) {
        return "application/typescript".to_string();
    }

    const CODE_OR_TEXT: &[(&str, &str)] = &[
        ("js", "application/javascript"),
        ("jsx", "text/jsx"),
        ("vue", "text/x-vue"),
        ("json", "application/json"),
        ("html", "text/html"),
        ("css", "text/css"),
        ("rs", "text/rust"),
        ("py", "text/x-python"),
        ("md", "text/markdown"),
        ("txt", "text/plain"),
        ("log", "text/plain"),
    ];
    for (e, m) in CODE_OR_TEXT {
        if ext == *e {
            return m.to_string();
        }
    }

    let guessed = mime_guess::from_path(path)
        .first_or_octet_stream()
        .to_string();

    if guessed == "video/mp2t" {
        if size > 0 && is_mpeg_ts_file(path) {
            "video/mp2t".to_string()
        } else {
            "application/typescript".to_string()
        }
    } else {
        guessed
    }
}

/// 单个待处理缩略图任务项
#[derive(Clone, Debug)]
pub struct ThumbnailJob {
    pub hash: String,
    pub path: PathBuf,
    pub mime: String,
    pub row_count: usize,
    pub needs_hd: bool,
}

/// 缩略图队列实时快照（直接由单队列内部状态导出）
#[derive(Clone, Debug)]
pub struct ThumbnailQueueSnapshot {
    pub completed: usize,
    pub total: usize,
    pub in_flight: usize,
    pub queued: usize,
    pub is_completed: bool,
}

#[derive(Default)]
struct ThumbnailTaskQueue {
    /// 全局唯一待处理任务队列（空闲 Worker 自动从队首 pop_front 领取任务）
    queue: VecDeque<ThumbnailJob>,
    /// 已在队列中或正在被 Worker 处理的 hash 集合，防止重复入队
    known_hashes: HashSet<String>,
    /// 当前正在被 Worker 处理的任务数
    in_flight_jobs: usize,
    /// 本轮队列已完成的文件数
    completed_files: usize,
    /// 本轮队列累计入队的总文件数
    total_files: usize,
    /// 队列清空且所有 Worker 归位的时间戳（用于保留 4 秒完成态展示后自动重置）
    finished_at: Option<Instant>,
    /// 本批次中实际成功更新数据库记录的任务数（若为 0 则不立即唤醒 Feeder，防止空转死循环）
    batch_db_updates: usize,
    /// 上一轮入队的 hash 签名（防止同一批任务因任何异常连续重复入队）
    last_batch_signature: Option<Vec<String>>,
}

#[derive(Clone)]
pub struct ThumbnailGenerator {
    thumb_dir: Arc<RwLock<PathBuf>>,
    temp_thumb_dir: Arc<RwLock<PathBuf>>,
    temp_thumb_gen: Arc<std::sync::atomic::AtomicU64>,
    temp_write_count: Arc<std::sync::atomic::AtomicUsize>,
    priority_dir: Arc<RwLock<Option<String>>>,
    queue_state: Arc<(Mutex<ThumbnailTaskQueue>, Condvar)>,
    feeder_notify: Arc<(Mutex<bool>, Condvar)>,
}

/// 规范化目录路径，将其转换为绝对路径并移除 Windows 下长路径 \\?\ 前缀，统一路径分隔符
pub fn normalize_dir_path<P: AsRef<Path>>(p: P) -> PathBuf {
    let p = p.as_ref();
    if let Ok(canon) = std::fs::canonicalize(p) {
        let s = canon.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{}", stripped));
        } else if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(stripped);
        } else {
            return canon;
        }
    }

    let absolute = if p.is_relative() {
        if let Ok(cwd) = std::env::current_dir() {
            cwd.join(p)
        } else {
            p.to_path_buf()
        }
    } else {
        p.to_path_buf()
    };

    #[cfg(windows)]
    {
        let s = absolute.to_string_lossy().replace('/', "\\");
        PathBuf::from(s)
    }
    #[cfg(not(windows))]
    {
        absolute
    }
}

fn cleanup_temp_dir_on_startup(temp_dir: PathBuf) {
    let _ = std::thread::Builder::new()
        .name("mesh-temp-thumb-clean".to_string())
        .spawn(move || {
            if let Ok(entries) = std::fs::read_dir(&temp_dir) {
                let mut removed = 0usize;
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_file() && std::fs::remove_file(&p).is_ok() {
                        removed += 1;
                    }
                }
                if removed > 0 {
                    info!("Cleaned {} stale temporary thumbnails from {:?}", removed, temp_dir);
                }
            }
        });
}

impl ThumbnailGenerator {
    pub fn new<P: AsRef<Path>>(data_dir: P) -> Self {
        let thumb_dir = data_dir.as_ref().join("thumbnails");
        let _ = std::fs::create_dir_all(&thumb_dir);
        let thumb_dir = normalize_dir_path(&thumb_dir);

        let temp_thumb_dir = data_dir.as_ref().join("temp_thumbs");
        let _ = std::fs::create_dir_all(&temp_thumb_dir);
        let temp_thumb_dir = normalize_dir_path(&temp_thumb_dir);
        cleanup_temp_dir_on_startup(temp_thumb_dir.clone());

        Self {
            thumb_dir: Arc::new(RwLock::new(thumb_dir)),
            temp_thumb_dir: Arc::new(RwLock::new(temp_thumb_dir)),
            temp_thumb_gen: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            temp_write_count: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            priority_dir: Arc::new(RwLock::new(None)),
            queue_state: Arc::new((Mutex::new(ThumbnailTaskQueue::default()), Condvar::new())),
            feeder_notify: Arc::new((Mutex::new(false), Condvar::new())),
        }
    }

    pub fn from_dir<P: AsRef<Path>>(dir: P) -> Self {
        let thumb_dir = dir.as_ref().to_path_buf();
        let _ = std::fs::create_dir_all(&thumb_dir);
        let thumb_dir = normalize_dir_path(&thumb_dir);

        let temp_thumb_dir = thumb_dir
            .parent()
            .unwrap_or(&thumb_dir)
            .join("temp_thumbs");
        let _ = std::fs::create_dir_all(&temp_thumb_dir);
        let temp_thumb_dir = normalize_dir_path(&temp_thumb_dir);
        cleanup_temp_dir_on_startup(temp_thumb_dir.clone());

        Self {
            thumb_dir: Arc::new(RwLock::new(thumb_dir)),
            temp_thumb_dir: Arc::new(RwLock::new(temp_thumb_dir)),
            temp_thumb_gen: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            temp_write_count: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            priority_dir: Arc::new(RwLock::new(None)),
            queue_state: Arc::new((Mutex::new(ThumbnailTaskQueue::default()), Condvar::new())),
            feeder_notify: Arc::new((Mutex::new(false), Condvar::new())),
        }
    }

    pub fn current_temp_gen(&self) -> u64 {
        self.temp_thumb_gen.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn set_temp_gen(&self, gen: u64) {
        self.temp_thumb_gen.store(gen, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn get_temp_thumb_dir(&self) -> PathBuf {
        self.temp_thumb_dir.read().unwrap().clone()
    }

    pub fn resolve_temp_thumbnail_path(&self, file_path: &Path, size: u32) -> Option<PathBuf> {
        let meta = std::fs::metadata(file_path).ok()?;
        let len = meta.len();
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        normalize_dir_path(file_path).to_string_lossy().hash(&mut hasher);
        len.hash(&mut hasher);
        mtime_ms.hash(&mut hasher);
        let key = format!("{:016x}", hasher.finish());

        let tier = if size >= 512 { 1024 } else { 256 };
        Some(self.get_temp_thumb_dir().join(format!("{}_{}.webp", key, tier)))
    }

    pub fn generate_temp_thumbnail(&self, file_path: &Path, size: u32) -> Result<PathBuf> {
        let out_path = self
            .resolve_temp_thumbnail_path(file_path, size)
            .context("Failed to stat file for temporary thumbnail")?;
        if out_path.exists() {
            return Ok(out_path);
        }

        let file_size = std::fs::metadata(file_path).map(|m| m.len()).unwrap_or(0);
        let mime_type = detect_file_mime(file_path, file_size);
        let tier = if size >= 512 { 1024 } else { 256 };

        if crate::psd_helper::is_psd_file(file_path, Some(&mime_type)) {
            let (mw, mh) = if tier == 1024 {
                (HD_THUMBNAIL_MAX_WIDTH, HD_THUMBNAIL_MAX_HEIGHT)
            } else {
                (THUMBNAIL_MAX_WIDTH, THUMBNAIL_MAX_HEIGHT)
            };
            crate::psd_helper::generate_psd_thumbnail(file_path, &out_path, mw, mh)?;
        } else if mime_type.starts_with("image/") {
            if tier == 1024 {
                let orientation = crate::photo::extract_photo_metadata(file_path)
                    .map(|m| m.orientation)
                    .unwrap_or(1);
                let reader = image::ImageReader::open(file_path)
                    .context("Failed to open image for temp HD thumbnail")?
                    .with_guessed_format()
                    .context("Failed to detect image format for temp HD thumbnail")?;
                let raw_img = reader.decode().context("Failed to decode image for temp HD thumbnail")?;
                let img = crate::photo::apply_exif_orientation(raw_img, orientation);
                let (w, h) = (img.width(), img.height());
                let hd_img = if w > HD_THUMBNAIL_MAX_WIDTH || h > HD_THUMBNAIL_MAX_HEIGHT {
                    img.thumbnail(HD_THUMBNAIL_MAX_WIDTH, HD_THUMBNAIL_MAX_HEIGHT)
                } else {
                    img
                };
                hd_img
                    .save_with_format(&out_path, image::ImageFormat::WebP)
                    .context("Failed to encode temp 1024 WebP thumbnail")?;

                // 同一次解码顺路生成 256 小图
                if let Some(small_path) = self.resolve_temp_thumbnail_path(file_path, 256) {
                    if !small_path.exists() {
                        let (hw, hh) = (hd_img.width(), hd_img.height());
                        let small_img = if hw > THUMBNAIL_MAX_WIDTH || hh > THUMBNAIL_MAX_HEIGHT {
                            hd_img.thumbnail(THUMBNAIL_MAX_WIDTH, THUMBNAIL_MAX_HEIGHT)
                        } else {
                            hd_img
                        };
                        let _ = small_img.save_with_format(&small_path, image::ImageFormat::WebP);
                    }
                }
            } else {
                self.generate_image_thumbnail(file_path, &out_path)?;
            }
        } else if mime_type.starts_with("video/") {
            self.generate_video_thumbnail(file_path, &out_path)?;
        } else {
            anyhow::bail!("Unsupported mime type for temp thumbnail: {}", mime_type);
        }

        // 会话期上限控制：每写 50 张检查一次，超过 1500 个临时文件时淘汰最旧的 300 个
        let count = self.temp_write_count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if count % 50 == 49 {
            let temp_dir = self.get_temp_thumb_dir();
            if let Ok(entries) = std::fs::read_dir(&temp_dir) {
                let mut files: Vec<(PathBuf, std::time::SystemTime)> = entries
                    .flatten()
                    .filter_map(|e| {
                        let p = e.path();
                        if p.is_file() {
                            let mtime = e
                                .metadata()
                                .ok()
                                .and_then(|m| m.modified().ok())
                                .unwrap_or(std::time::UNIX_EPOCH);
                            Some((p, mtime))
                        } else {
                            None
                        }
                    })
                    .collect();
                if files.len() > 1500 {
                    files.sort_by_key(|(_, t)| *t);
                    for (p, _) in files.into_iter().take(300) {
                        let _ = std::fs::remove_file(p);
                    }
                }
            }
        }

        Ok(out_path)
    }

    /// 设置当前前端正在浏览的优先目录：立即将单队列中属于该目录的任务提至队首，并唤醒 Feeder
    pub fn set_priority_dir(&self, dir: Option<String>) {
        let normalized = dir.map(|d| d.replace('/', "\\").trim_end_matches('\\').to_string());
        if let Ok(mut w) = self.priority_dir.write() {
            *w = normalized.clone();
        }
        if let Some(ref prefix) = normalized {
            if !prefix.is_empty() {
                let prefix_with_sep = format!("{}\\", prefix);
                if let Ok(mut q) = self.queue_state.0.lock() {
                    if q.queue.len() > 1 {
                        let mut prioritized = VecDeque::with_capacity(q.queue.len());
                        let mut others = VecDeque::with_capacity(q.queue.len());
                        while let Some(job) = q.queue.pop_front() {
                            if job.path.to_string_lossy().starts_with(&prefix_with_sep) {
                                prioritized.push_back(job);
                            } else {
                                others.push_back(job);
                            }
                        }
                        prioritized.append(&mut others);
                        q.queue = prioritized;
                    }
                }
            }
        }
        self.wake_feeder();
    }

    /// 唤醒队列投喂器立即检查新入库文件
    pub fn wake_feeder(&self) {
        if let Ok(mut notified) = self.feeder_notify.0.lock() {
            *notified = true;
            self.feeder_notify.1.notify_one();
        }
    }

    pub fn get_priority_dir(&self) -> Option<String> {
        self.priority_dir.read().ok().and_then(|r| r.clone())
    }

    pub fn get_thumb_dir(&self) -> PathBuf {
        self.thumb_dir.read().unwrap().clone()
    }

    pub fn get_thumbnail_path(&self, hash: &str) -> PathBuf {
        let dir = self.get_thumb_dir();
        let poster = dir.join(format!("{}_poster.webp", hash));
        if poster.exists() {
            return poster;
        }
        dir.join(format!("{}.webp", hash))
    }

    pub fn get_thumbnail_filename(&self, hash: &str) -> String {
        format!("{}.webp", hash)
    }

    pub fn get_hd_thumbnail_path(&self, hash: &str) -> PathBuf {
        let dir = self.get_thumb_dir();
        dir.join(format!("{}_1024.webp", hash))
    }

    pub fn get_hd_thumbnail_filename(&self, hash: &str) -> String {
        format!("{}_1024.webp", hash)
    }

    pub fn has_thumbnail(&self, hash: &str) -> bool {
        let p = self.get_thumbnail_path(hash);
        if !p.exists() {
            return false;
        }
        // 校验文件合法性：至少拥有 12 字节且以 RIFF...WEBP 头部签名开头，杜绝脏文件/截断文件
        if let Ok(mut f) = std::fs::File::open(&p) {
            use std::io::Read;
            let mut header = [0u8; 12];
            if f.read_exact(&mut header).is_ok() {
                if header.starts_with(b"RIFF") && &header[8..12] == b"WEBP" {
                    return true;
                }
            }
            // 脏文件直接清理，避免阻断后续重新生成
            let _ = std::fs::remove_file(&p);
        }
        false
    }

    pub fn has_hd_thumbnail(&self, hash: &str) -> bool {
        self.get_hd_thumbnail_path(hash).exists()
    }

    /// 迁移缩略图缓存目录至新路径，复制所有已有缩略图并更新持久化配置
    pub fn set_and_migrate_thumbnail_dir(
        &self,
        new_dir: &Path,
        conn: &Arc<Mutex<rusqlite::Connection>>,
    ) -> Result<usize> {
        let old_dir = self.get_thumb_dir();
        let new_path = normalize_dir_path(new_dir);

        if old_dir == new_path {
            return Ok(0);
        }

        std::fs::create_dir_all(&new_path)
            .context("Failed to create new thumbnail storage directory")?;

        let mut copied_count = 0;
        if old_dir.exists() {
            if let Ok(entries) = std::fs::read_dir(&old_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_file() {
                        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                            if ext.eq_ignore_ascii_case("webp") {
                                if let Some(file_name) = path.file_name() {
                                    let target_file = new_path.join(file_name);
                                    if std::fs::copy(&path, &target_file).is_ok() {
                                        copied_count += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // 1. 持久化至 SQLite kv_settings
        {
            let conn_guard = conn.lock().unwrap();
            let new_dir_str = new_path.to_string_lossy().to_string();
            crate::MeshDatabase::set_setting(&conn_guard, "thumbnail_dir", &new_dir_str)?;
        }

        // 2. 更新内存中活跃路径
        {
            let mut w = self.thumb_dir.write().unwrap();
            *w = new_path;
        }

        info!(
            "Migrated {} thumbnails from {:?} to {:?}",
            copied_count, old_dir, new_dir
        );
        Ok(copied_count)
    }

    /// 为图片或视频生成 WebP 缩略图，成功返回相对文件名（如 "{hash}.webp"）
    pub fn generate_thumbnail(&self, file_path: &Path, hash: &str, mime_type: &str) -> Result<String> {
        let out_path = self.get_thumbnail_path(hash);
        let filename = self.get_thumbnail_filename(hash);

        if out_path.exists() {
            return Ok(filename);
        }

        if crate::psd_helper::is_psd_file(file_path, Some(mime_type)) {
            crate::psd_helper::generate_psd_thumbnail(
                file_path,
                &out_path,
                THUMBNAIL_MAX_WIDTH,
                THUMBNAIL_MAX_HEIGHT,
            )?;
            return Ok(filename);
        }

        if mime_type.starts_with("image/") {
            self.generate_image_thumbnail(file_path, &out_path)?;
            return Ok(filename);
        }

        if mime_type.starts_with("video/") {
            self.generate_video_thumbnail(file_path, &out_path)?;
            return Ok(filename);
        }

        if mime_type.starts_with("audio/") || crate::music::is_audio_file(file_path) {
            let meta = crate::music::extract_music_metadata(file_path);
            if let Some(bytes) = meta.embedded_cover_bytes {
                let saved_name = crate::music::save_cover_as_thumbnail(&bytes, hash, &self.get_thumb_dir())?;
                return Ok(saved_name);
            }
            anyhow::bail!("No embedded cover in audio file");
        }

        anyhow::bail!("Unsupported mime type for thumbnail: {}", mime_type)
    }

    /// 为相册图片生成 1024x1024 高清 WebP 缩略图（若 256x256 小图尚不存在，在同一次解码中顺路一并生成），返回 "{hash}_1024.webp"
    /// 磁盘写入策略：平时不探测用户剩余空间；仅当落盘写入失败（如磁盘已满）时，按「存 1 张、删最早打开的 2 张」策略淘汰后重试一次。
    pub fn generate_hd_thumbnail(
        &self,
        file_path: &Path,
        hash: &str,
        mime_type: &str,
        conn: Option<&Arc<Mutex<rusqlite::Connection>>>,
    ) -> Result<String> {
        let out_hd_path = self.get_hd_thumbnail_path(hash);
        let hd_filename = self.get_hd_thumbnail_filename(hash);

        if out_hd_path.exists() {
            return Ok(hd_filename);
        }

        if crate::psd_helper::is_psd_file(file_path, Some(mime_type)) {
            crate::psd_helper::generate_psd_thumbnail(
                file_path,
                &out_hd_path,
                HD_THUMBNAIL_MAX_WIDTH,
                HD_THUMBNAIL_MAX_HEIGHT,
            )?;
            return Ok(hd_filename);
        }

        if mime_type.starts_with("image/") {
            let orientation = crate::photo::extract_photo_metadata(file_path)
                .map(|m| m.orientation)
                .unwrap_or(1);
            let reader = image::ImageReader::open(file_path)
                .context("Failed to open image file for HD thumbnail")?
                .with_guessed_format()
                .context("Failed to detect image format for HD thumbnail")?;
            let raw_img = reader.decode().context("Failed to decode image for HD thumbnail")?;
            let img = crate::photo::apply_exif_orientation(raw_img, orientation);
            let (w, h) = (img.width(), img.height());

            let hd_img = if w > HD_THUMBNAIL_MAX_WIDTH || h > HD_THUMBNAIL_MAX_HEIGHT {
                img.thumbnail(
                    HD_THUMBNAIL_MAX_WIDTH,
                    HD_THUMBNAIL_MAX_HEIGHT,
                )
            } else {
                img
            };

            if hd_img.save_with_format(&out_hd_path, image::ImageFormat::WebP).is_err() {
                let _ = std::fs::remove_file(&out_hd_path);
                // 落盘失败（磁盘已满）：执行「存 1 张、删上次打开时间最早的 2 张」策略并重试一次
                if let Some(conn_ref) = conn {
                    let thumb_dir = self.get_thumb_dir();
                    let prio_dir = self.get_priority_dir();
                    if let Ok(conn_guard) = conn_ref.lock() {
                        let evicted = crate::MeshDatabase::evict_oldest_hd_thumbnails(
                            &conn_guard,
                            &thumb_dir,
                            prio_dir.as_deref(),
                            2,
                        );
                        if evicted > 0 {
                            info!("Storage full on write: evicted {} oldest 1024x1024 HD thumbnails (save 1, delete 2)", evicted);
                        }
                    }
                }
                hd_img
                    .save_with_format(&out_hd_path, image::ImageFormat::WebP)
                    .context("Failed to encode 1024 WebP HD thumbnail after evicting 2 oldest")?;
            }

            // 若 256x256 基础缩略图尚不存在，直接从已缩放的 1024 图像二次快速下采样保存，免去重复解码原图
            let out_small_path = self.get_thumbnail_path(hash);
            if !out_small_path.exists() {
                let (hw, hh) = (hd_img.width(), hd_img.height());
                let small_img = if hw > THUMBNAIL_MAX_WIDTH || hh > THUMBNAIL_MAX_HEIGHT {
                    hd_img.thumbnail(
                        THUMBNAIL_MAX_WIDTH,
                        THUMBNAIL_MAX_HEIGHT,
                    )
                } else {
                    hd_img
                };
                let _ = small_img.save_with_format(&out_small_path, image::ImageFormat::WebP);
            }

            debug!("Generated 1024x1024 WebP HD thumbnail for {:?}", file_path);
            return Ok(hd_filename);
        }

        anyhow::bail!("Unsupported mime type for HD thumbnail: {}", mime_type)
    }

    /// 直接从图片内存字节流（如 WebDAV / SMB 远程图片）生成 1024x1024 高清 WebP 缩略图
    /// 同时自动下采样生成 256x256 基础缩略图（若尚不存在），返回 "{hash}_1024.webp"
    pub fn generate_hd_thumbnail_from_bytes(
        &self,
        bytes: &[u8],
        hash: &str,
        orientation: Option<u16>,
    ) -> Result<String> {
        let out_hd_path = self.get_hd_thumbnail_path(hash);
        let hd_filename = self.get_hd_thumbnail_filename(hash);

        if out_hd_path.exists() {
            return Ok(hd_filename);
        }

        let orient = orientation.unwrap_or_else(|| {
            crate::photo::extract_photo_metadata_from_bytes(bytes)
                .map(|m| m.orientation)
                .unwrap_or(1)
        });

        let cursor = std::io::Cursor::new(bytes);
        let reader = image::ImageReader::new(cursor)
            .with_guessed_format()
            .context("Failed to detect image format from bytes")?;
        let raw_img = reader.decode().context("Failed to decode image from bytes")?;
        let img = crate::photo::apply_exif_orientation(raw_img, orient);
        let (w, h) = (img.width(), img.height());

        let hd_img = if w > HD_THUMBNAIL_MAX_WIDTH || h > HD_THUMBNAIL_MAX_HEIGHT {
            img.thumbnail(
                HD_THUMBNAIL_MAX_WIDTH,
                HD_THUMBNAIL_MAX_HEIGHT,
            )
        } else {
            img
        };

        let _ = std::fs::create_dir_all(self.get_thumb_dir());
        hd_img
            .save_with_format(&out_hd_path, image::ImageFormat::WebP)
            .context("Failed to encode 1024 WebP HD thumbnail from bytes")?;

        // 顺带生成 256x256 小图（若尚未存在）
        let out_small_path = self.get_thumbnail_path(hash);
        if !out_small_path.exists() {
            let (hw, hh) = (hd_img.width(), hd_img.height());
            let small_img = if hw > THUMBNAIL_MAX_WIDTH || hh > THUMBNAIL_MAX_HEIGHT {
                hd_img.thumbnail(
                    THUMBNAIL_MAX_WIDTH,
                    THUMBNAIL_MAX_HEIGHT,
                )
            } else {
                hd_img
            };
            let _ = small_img.save_with_format(&out_small_path, image::ImageFormat::WebP);
        }

        debug!("Generated 1024x1024 WebP HD thumbnail from bytes for hash {}", hash);
        Ok(hd_filename)
    }

    fn generate_image_thumbnail(&self, input_path: &Path, out_path: &Path) -> Result<()> {
        let orientation = crate::photo::extract_photo_metadata(input_path)
            .map(|m| m.orientation)
            .unwrap_or(1);
        let reader = image::ImageReader::open(input_path)
            .context("Failed to open image file")?
            .with_guessed_format()
            .context("Failed to detect image format")?;
        let raw_img = reader.decode().context("Failed to decode image for thumbnail")?;
        let img = crate::photo::apply_exif_orientation(raw_img, orientation);
        let (w, h) = (img.width(), img.height());
        // 缩略图适当加大（最大 256x256），采用高效高质量 Box+Bilinear 面积下采样抗锯齿插值
        let thumb = if w > THUMBNAIL_MAX_WIDTH || h > THUMBNAIL_MAX_HEIGHT {
            img.thumbnail(
                THUMBNAIL_MAX_WIDTH,
                THUMBNAIL_MAX_HEIGHT,
            )
        } else {
            img
        };
        thumb
            .save_with_format(out_path, image::ImageFormat::WebP)
            .context("Failed to encode WebP thumbnail")?;
        debug!("Generated WebP image thumbnail for {:?}", input_path);
        Ok(())
    }

    /// 探测视频同级目录下是否存在现成的海报文件（按优先级依次查找）
    pub fn find_local_poster(input_path: &Path) -> Option<PathBuf> {
        let parent = input_path.parent()?;
        let stem = input_path.file_stem()?.to_str()?;

        let exts = ["jpg", "jpeg", "png", "webp"];

        // 1. 优先匹配：{stem}.poster.{ext}
        for ext in &exts {
            let p = parent.join(format!("{}.poster.{}", stem, ext));
            if p.is_file() {
                return Some(p);
            }
        }

        // 2. 次优匹配：{stem}.{ext}
        for ext in &exts {
            let p = parent.join(format!("{}.{}", stem, ext));
            if p.is_file() {
                return Some(p);
            }
        }

        // 3. 兜底匹配：目录级 poster.{ext} 或 cover.{ext}
        for name in &["poster", "cover", "folder"] {
            for ext in &exts {
                let p = parent.join(format!("{}.{}", name, ext));
                if p.is_file() {
                    return Some(p);
                }
            }
        }

        None
    }

    pub fn generate_video_thumbnail(&self, input_path: &Path, out_path: &Path) -> Result<()> {
        // 0. 【零开销优先】优先检测视频同级目录是否存在现成的海报文件
        if let Some(poster_path) = Self::find_local_poster(input_path) {
            if let Ok(()) = self.generate_image_thumbnail(&poster_path, out_path) {
                debug!("Generated video thumbnail from local poster {:?} for {:?}", poster_path, input_path);
                return Ok(());
            }
        }

        // 1. 【FFmpeg/MPV 避黑优先】若系统存在 FFmpeg 或 MPV，优先按黄金时间戳（15秒/5秒）避开片头黑屏
        if let Ok(true) = Self::run_ffmpeg_thumbnail(input_path, out_path) {
            debug!("Generated video thumbnail via FFmpeg/MPV smart seek for {:?}", input_path);
            return Ok(());
        }

        // 2. 【系统原生兜底】调用操作系统底层原生硬件加速媒体缩略图 API
        #[cfg(windows)]
        {
            match Self::extract_windows_shell_thumbnail(input_path, THUMBNAIL_MAX_WIDTH) {
                Ok(rgba_img) => {
                    let file = std::fs::File::create(out_path)?;
                    let writer = std::io::BufWriter::new(file);
                    let encoder = image::codecs::webp::WebPEncoder::new_lossless(writer);
                    encoder.encode(
                        rgba_img.as_raw(),
                        rgba_img.width(),
                        rgba_img.height(),
                        image::ExtendedColorType::Rgba8,
                    )?;
                    debug!("Generated native Windows Shell video thumbnail for {:?}", input_path);
                    return Ok(());
                }
                Err(e) => {
                    debug!("Windows Shell thumbnail extraction fallback for {:?}: {}", input_path, e);
                }
            }
        }

        #[cfg(target_os = "macos")]
        {
            match Self::extract_macos_quicklook_thumbnail(input_path, out_path) {
                Ok(()) => {
                    debug!("Generated native macOS QuickLook video thumbnail for {:?}", input_path);
                    return Ok(());
                }
                Err(e) => {
                    debug!("macOS QuickLook thumbnail extraction fallback for {:?}: {}", input_path, e);
                }
            }
        }

        anyhow::bail!("Failed to generate video thumbnail: both ffmpeg and native system engine are unavailable or failed")
    }

#[cfg(windows)]
fn extract_windows_shell_thumbnail(input_path: &Path, max_dim: u32) -> Result<image::RgbaImage> {
    unsafe {
        // Initialize COM on this worker thread if not already initialized
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

        let clean_path = input_path.to_str().ok_or_else(|| anyhow::anyhow!("Invalid unicode path"))?.replace('/', "\\");
        let hstring = HSTRING::from(clean_path.as_str());

        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(
            PCWSTR(hstring.as_ptr()),
            None,
        )?;

        let size = SIZE {
            cx: max_dim as i32,
            cy: max_dim as i32,
        };

        // Try getting thumbnail only first; if not in cache, fallback to bigger size ok
        let hbitmap: HBITMAP = match factory.GetImage(size, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK) {
            Ok(h) => h,
            Err(_) => factory.GetImage(size, SIIGBF_BIGGERSIZEOK)?,
        };

        let res = Self::hbitmap_to_rgba(hbitmap);
        let _ = DeleteObject(hbitmap);
        res
    }
}

#[cfg(windows)]
unsafe fn hbitmap_to_rgba(hbitmap: HBITMAP) -> Result<image::RgbaImage> {
    let hdc = CreateCompatibleDC(None);
    if hdc.is_invalid() {
        anyhow::bail!("Failed to create compatible DC");
    }

    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: 0,
            biHeight: 0,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    // First call to fetch dimensions
    GetDIBits(hdc, hbitmap, 0, 0, None, &mut bmi, DIB_RGB_COLORS);

    let width = bmi.bmiHeader.biWidth.abs() as u32;
    let height = bmi.bmiHeader.biHeight.abs() as u32;

    if width == 0 || height == 0 {
        let _ = DeleteDC(hdc);
        anyhow::bail!("Invalid bitmap dimensions: {}x{}", width, height);
    }

    bmi.bmiHeader.biHeight = -(height as i32); // Top-down
    bmi.bmiHeader.biCompression = BI_RGB.0;

    let buf_len = (width * height * 4) as usize;
    let mut bgra_buf = vec![0u8; buf_len];

    let lines = GetDIBits(
        hdc,
        hbitmap,
        0,
        height,
        Some(bgra_buf.as_mut_ptr() as *mut _),
        &mut bmi,
        DIB_RGB_COLORS,
    );

    let _ = DeleteDC(hdc);

    if lines == 0 {
        anyhow::bail!("GetDIBits failed to copy pixel data");
    }

    let mut has_non_zero_alpha = false;
    for chunk in bgra_buf.chunks_exact(4) {
        if chunk[3] != 0 {
            has_non_zero_alpha = true;
            break;
        }
    }

    let mut rgba_buf = vec![0u8; buf_len];
    for (src, dst) in bgra_buf.chunks_exact(4).zip(rgba_buf.chunks_exact_mut(4)) {
        dst[0] = src[2]; // R
        dst[1] = src[1]; // G
        dst[2] = src[0]; // B
        dst[3] = if has_non_zero_alpha { src[3] } else { 255 }; // A
    }

    image::RgbaImage::from_raw(width, height, rgba_buf)
        .ok_or_else(|| anyhow::anyhow!("Failed to construct RgbaImage from raw buffer"))
}

#[cfg(target_os = "macos")]
fn extract_macos_quicklook_thumbnail(input_path: &Path, out_path: &Path) -> Result<()> {
    let tmp_dir = std::env::temp_dir();
    let status = Command::new("/usr/bin/qlmanage")
        .args(&[
            "-t",
            "-s",
            "480",
            "-o",
            tmp_dir.to_str().unwrap_or("/tmp"),
            input_path.to_str().unwrap_or_default(),
        ])
        .output()?;

    if !status.status.success() {
        anyhow::bail!("qlmanage failed");
    }

    let stem = input_path.file_name().unwrap_or_default().to_str().unwrap_or_default();
    let generated_png = tmp_dir.join(format!("{}.png", stem));
    if generated_png.exists() {
        let img = image::open(&generated_png)?;
        let _ = std::fs::remove_file(&generated_png);
        let file = std::fs::File::create(out_path)?;
        let writer = std::io::BufWriter::new(file);
        let encoder = image::codecs::webp::WebPEncoder::new_lossless(writer);
        encoder.encode(
            img.as_bytes(),
            img.width(),
            img.height(),
            img.color().into(),
        )?;
        return Ok(());
    }
    anyhow::bail!("qlmanage output not found");
}

/// 快速稀疏采样检测图片是否属于纯黑画面或严重偏暗（平均灰度低于 18 则视为片头黑屏/黑场）
pub fn is_thumbnail_too_dark(path: &Path) -> bool {
    if let Ok(img) = image::open(path) {
        let rgb = img.to_rgb8();
        let mut total: u64 = 0;
        let mut count: u64 = 0;
        // 稀疏采样 1/16 像素，耗时不到 1ms
        for p in rgb.pixels().step_by(16) {
            let gray = (p[0] as u64 * 299 + p[1] as u64 * 587 + p[2] as u64 * 114) / 1000;
            total += gray;
            count += 1;
        }
        if count > 0 {
            let avg = total / count;
            return avg < 18;
        }
    }
    false
}

fn run_ffmpeg_thumbnail(input_path: &Path, out_path: &Path) -> Result<bool> {
    // 智能避黑时间戳尝试策略：优先截取 3分钟 / 2分钟 / 90秒 黄金正片位跳过片头黑场及压制广告，若短视频失败则回退至 45秒 / 15秒 / 5秒
    let seek_timestamps = [
        "00:03:00",
        "00:02:00",
        "00:01:30",
        "00:00:45",
        "00:00:15",
        "00:00:05",
    ];

    let mut had_fallback = false;

    // 1. 优先查找应用内置或系统配置的 ffmpeg
    if let Some(ffmpeg_path) = crate::config::find_binary("ffmpeg") {
        for time_pos in &seek_timestamps {
            let mut cmd = Command::new(&ffmpeg_path);
            #[cfg(windows)]
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW

            let output = cmd
                .args(&[
                    "-y",
                    "-ss",
                    time_pos,
                    "-i",
                    input_path.to_str().unwrap_or_default(),
                    "-vframes",
                    "1",
                    "-vf",
                    "scale='min(480,iw)':-1",
                    out_path.to_str().unwrap_or_default(),
                ])
                .output();

            if let Ok(out) = output {
                if out.status.success() && out_path.exists() {
                    if !Self::is_thumbnail_too_dark(out_path) {
                        return Ok(true);
                    }
                    had_fallback = true;
                }
            }
        }
        if had_fallback && out_path.exists() {
            return Ok(true);
        }
    }

    // 2. 次选：内置打包的 MPV 播放器内核 (内置完整的 libavcodec / FFmpeg 解码矩阵)
    if let Some(mpv_path) = crate::config::find_binary("mpv") {
        for time_pos in &seek_timestamps {
            let temp_dir = std::env::temp_dir().join(format!("lanmesh_mpv_{}", uuid::Uuid::new_v4()));
            let _ = std::fs::create_dir_all(&temp_dir);

            let mut cmd = Command::new(&mpv_path);
            #[cfg(windows)]
            cmd.creation_flags(0x08000000);
            cmd.args(&[
                "--no-audio",
                &format!("--start={}", time_pos),
                "--frames=1",
                "--vo=image",
                "--vo-image-format=webp",
                &format!("--vo-image-outdir={}", temp_dir.display()),
                input_path.to_str().unwrap_or_default(),
            ]);
            let _ = cmd.output();

            let generated = temp_dir.join("00000001.webp");
            let ok = if generated.exists() {
                let _ = std::fs::rename(&generated, out_path);
                out_path.exists()
            } else {
                false
            };
            let _ = std::fs::remove_dir_all(&temp_dir);
            if ok {
                if !Self::is_thumbnail_too_dark(out_path) {
                    return Ok(true);
                }
                had_fallback = true;
            }
        }
        if had_fallback && out_path.exists() {
            return Ok(true);
        }
    }

    Ok(false)
}

    /// 将数据库中待生成缩略图或待补齐图片元数据（宽高 / EXIF / GPS / 相机参数）的媒体文件统一投入单队列（去重入队，并支持优先目录插队到队首）
    pub fn enqueue_pending_from_db(&self, conn: &Arc<Mutex<rusqlite::Connection>>) -> usize {
        let priority_dir = self.get_priority_dir().filter(|d| !d.is_empty());

        let pending_rows: Vec<(String, PathBuf, String, usize, bool)> = {
            let conn_guard = match conn.lock() {
                Ok(g) => g,
                Err(_) => return 0,
            };

            let mut jobs = Vec::new();
            let mut seen_hashes = HashSet::new();

            // 1. 最高优先级：优先目录（用户当前正在浏览的目录）中的媒体文件，走精准 parent_dir 索引毫秒级获取
            if let Some(ref prio) = priority_dir {
                let sql_prio = "SELECT f.file_hash, f.file_path, f.mime_type, 1,
                                       CASE WHEN f.mime_type LIKE 'image/%' AND IFNULL(pm.hd_thumb_file, '') = '' THEN 1 ELSE 0 END AS needs_hd
                                FROM files f
                                LEFT JOIN photo_metadata pm ON pm.file_hash = f.file_hash
                                WHERE f.parent_dir = ?1
                                  AND (f.mime_type LIKE 'image/%' OR f.mime_type LIKE 'video/%' OR f.file_path LIKE '%.psd' OR f.file_path LIKE '%.psb')
                                  AND IFNULL(f.thumbnail_file, '') NOT IN ('FAILED', 'none')
                                  AND f.file_path NOT LIKE '%\\thumbnails\\%'
                                  AND f.file_path NOT LIKE '%\\LanMesh\\%'
                                  AND (
                                    f.thumbnail_file IS NULL
                                    OR f.thumbnail_file = ''
                                    OR f.image_width IS NULL
                                    OR f.image_height IS NULL
                                    OR (f.mime_type LIKE 'image/%' AND pm.file_hash IS NULL)
                                    OR (f.mime_type LIKE 'image/%' AND IFNULL(pm.hd_thumb_file, '') = '')
                                  )
                                ORDER BY f.modified_at DESC
                                LIMIT 200";
                if let Ok(mut stmt) = conn_guard.prepare(sql_prio) {
                    if let Ok(rows) = stmt.query_map(params![prio], |row| {
                        let hash: String = row.get(0)?;
                        let path: String = row.get(1)?;
                        let mime: String = row.get(2)?;
                        let cnt: usize = row.get::<_, i64>(3).unwrap_or(1).max(1) as usize;
                        let needs_hd: bool = row.get::<_, i64>(4).unwrap_or(0) != 0;
                        Ok((hash, PathBuf::from(path), mime, cnt, needs_hd))
                    }) {
                        for item in rows.flatten() {
                            if seen_hashes.insert(item.0.clone()) {
                                jobs.push(item);
                            }
                        }
                    }
                }
            }

            // 2. 基础缩略图：全库待生成 256 基础缩略图的文件（直接走单列索引，极速返回）
            if jobs.len() < 500 {
                let limit = 500 - jobs.len();
                let sql_basic = "SELECT f.file_hash, f.file_path, f.mime_type, 1, 0
                                 FROM files f
                                 WHERE (f.mime_type LIKE 'image/%' OR f.mime_type LIKE 'video/%' OR f.file_path LIKE '%.psd' OR f.file_path LIKE '%.psb')
                                   AND IFNULL(f.thumbnail_file, '') NOT IN ('FAILED', 'none')
                                   AND f.file_path NOT LIKE '%\\thumbnails\\%'
                                   AND f.file_path NOT LIKE '%\\LanMesh\\%'
                                   AND (f.thumbnail_file IS NULL OR f.thumbnail_file = '' OR f.image_width IS NULL OR f.image_height IS NULL)
                                 ORDER BY f.modified_at DESC
                                 LIMIT ?1";
                if let Ok(mut stmt) = conn_guard.prepare(sql_basic) {
                    if let Ok(rows) = stmt.query_map(params![limit as i64], |row| {
                        let hash: String = row.get(0)?;
                        let path: String = row.get(1)?;
                        let mime: String = row.get(2)?;
                        let cnt: usize = row.get::<_, i64>(3).unwrap_or(1).max(1) as usize;
                        let needs_hd: bool = row.get::<_, i64>(4).unwrap_or(0) != 0;
                        Ok((hash, PathBuf::from(path), mime, cnt, needs_hd))
                    }) {
                        for item in rows.flatten() {
                            if seen_hashes.insert(item.0.clone()) {
                                jobs.push(item);
                            }
                        }
                    }
                }
            }

            // 3. 相册高清大图预生成（未浏览静默状态）：
            // 每个已识别的本地相册目录仅固定预生成前 6 张 1024 高清预览图（用于封面与相册卡片）。
            // 当该目录已有 6 张时，绝不继续向后盲跑；更多高清图仅在用户真正点进该目录浏览（优先目录 priority_dir）或切换 coverflow 时按需生成。
            if jobs.len() < 500 {
                let album_dirs: Vec<String> = conn_guard
                    .prepare("SELECT dir_path FROM discovered_media_dirs WHERE media_type = 'album' AND is_excluded = 0 AND is_local = 1")
                    .and_then(|mut stmt| {
                        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
                        Ok(rows.flatten().collect())
                    })
                    .unwrap_or_default();

                const ALBUM_PREGEN_LIMIT: usize = 6;

                for album_dir in album_dirs {
                    if jobs.len() >= 500 {
                        break;
                    }

                    // 检查该相册目录下已有多少张有效的 1024 高清图
                    let existing_hd_count: usize = conn_guard
                        .query_row(
                            "SELECT COUNT(DISTINCT f.file_hash)
                             FROM files f
                             JOIN photo_metadata pm ON pm.file_hash = f.file_hash
                             WHERE f.parent_dir = ?1
                               AND pm.hd_thumb_file IS NOT NULL
                               AND pm.hd_thumb_file != ''
                               AND pm.hd_thumb_file != 'FAILED'",
                            params![&album_dir],
                            |r| r.get::<_, i64>(0),
                        )
                        .unwrap_or(0) as usize;

                    if existing_hd_count >= ALBUM_PREGEN_LIMIT {
                        // 该目录已达到固定预生成上限，直接跳过
                        continue;
                    }

                    let needed = (ALBUM_PREGEN_LIMIT - existing_hd_count).min(500 - jobs.len());
                    let sql_dir_hd = "SELECT f.file_hash, f.file_path, f.mime_type, 1, 1
                                      FROM files f
                                      LEFT JOIN photo_metadata pm ON pm.file_hash = f.file_hash
                                      WHERE f.parent_dir = ?1
                                        AND f.mime_type LIKE 'image/%'
                                        AND IFNULL(f.thumbnail_file, '') NOT IN ('FAILED', 'none')
                                        AND f.file_path NOT LIKE '%\\thumbnails\\%'
                                        AND f.file_path NOT LIKE '%\\LanMesh\\%'
                                        AND (IFNULL(pm.hd_thumb_file, '') = '' OR pm.file_hash IS NULL)
                                      ORDER BY f.modified_at DESC
                                      LIMIT ?2";

                    if let Ok(mut stmt) = conn_guard.prepare(sql_dir_hd) {
                        if let Ok(rows) = stmt.query_map(params![&album_dir, needed as i64], |row| {
                            let hash: String = row.get(0)?;
                            let path: String = row.get(1)?;
                            let mime: String = row.get(2)?;
                            let cnt: usize = row.get::<_, i64>(3).unwrap_or(1).max(1) as usize;
                            let needs_hd: bool = row.get::<_, i64>(4).unwrap_or(0) != 0;
                            Ok((hash, PathBuf::from(path), mime, cnt, needs_hd))
                        }) {
                            for item in rows.flatten() {
                                if seen_hashes.insert(item.0.clone()) {
                                    jobs.push(item);
                                }
                            }
                        }
                    }
                }
            }

            jobs
        };

        if pending_rows.is_empty() {
            if let Ok(mut q) = self.queue_state.0.lock() {
                q.last_batch_signature = None;
            }
            return 0;
        }

        let mut batch_sig: Vec<String> = pending_rows.iter().map(|r| r.0.clone()).collect();
        batch_sig.sort();

        let priority_prefix = priority_dir.map(|d| format!("{}\\", d));
        let mut added_jobs = 0usize;

        if let Ok(mut q) = self.queue_state.0.lock() {
            // 若上一轮队列已经完全处理完毕且空闲足够长（>= 6 秒），视作全新一轮大批次重置计数
            // 若处于连续分批投喂中（< 6 秒），严禁归零，保留已完成数并平滑累加总数，保持单调递增
            if q.queue.is_empty() && q.in_flight_jobs == 0 {
                if q.last_batch_signature.as_ref() == Some(&batch_sig) {
                    return 0;
                }
                q.batch_db_updates = 0;
            }
            q.last_batch_signature = Some(batch_sig);
            if q.queue.is_empty() && q.in_flight_jobs == 0 && q.finished_at.is_some() {
                if let Some(fin) = q.finished_at {
                    if fin.elapsed() >= Duration::from_secs(6) {
                        q.completed_files = 0;
                        q.total_files = 0;
                    }
                }
                q.finished_at = None;
            }

            let mut front_batch = Vec::new();
            for (hash, path, mime, row_count, needs_hd) in pending_rows {
                if q.known_hashes.insert(hash.clone()) {
                    q.total_files += row_count;
                    let is_priority = priority_prefix
                        .as_ref()
                        .map(|pfx| path.to_string_lossy().starts_with(pfx))
                        .unwrap_or(false);
                    let job = ThumbnailJob {
                        hash,
                        path,
                        mime,
                        row_count,
                        needs_hd,
                    };
                    if is_priority {
                        front_batch.push(job);
                    } else {
                        q.queue.push_back(job);
                    }
                    added_jobs += 1;
                }
            }

            // 优先目录任务按原顺序插到队首
            for job in front_batch.into_iter().rev() {
                q.queue.push_front(job);
            }
        }

        if added_jobs > 0 {
            self.queue_state.1.notify_all();
        }
        added_jobs
    }

    /// 兼容旧调用入口：触发一次数据库待处理文件扫描入队
    pub fn process_pending_thumbnails(&self, conn: &Arc<Mutex<rusqlite::Connection>>) -> usize {
        self.enqueue_pending_from_db(conn)
    }

    /// 启动「单队列 + 多并发 Worker 池」：
    /// - 1 个后台 Feeder 负责将待处理任务推入唯一队列；
    /// - N 个常驻 Worker 谁空闲就自动从队列头部 `pop_front` 取下一个任务执行，互不阻塞等待；
    /// - 任务进度完全由该单队列的实时状态决定。
    pub fn start_worker_pool(
        &self,
        conn: Arc<Mutex<rusqlite::Connection>>,
        read_conn: Arc<Mutex<rusqlite::Connection>>,
        worker_count: usize,
    ) {
        let workers = worker_count.max(1);
        for idx in 0..workers {
            let tg = self.clone();
            let conn_worker = conn.clone();
            let _ = std::thread::Builder::new()
                .name(format!("mesh-thumb-worker-{}", idx))
                .spawn(move || {
                    tg.worker_loop(conn_worker);
                });
        }

        let tg_feeder = self.clone();
        let conn_feeder_write = conn;
        let conn_feeder_read = read_conn;
        let _ = std::thread::Builder::new()
            .name("mesh-thumb-feeder".to_string())
            .spawn(move || {
                crate::set_current_thread_priority_below_normal();
                loop {
                    // 若当前队列中待处理任务依然较多 (>= 60)，无需频繁查库与抢锁，让已有任务先消化
                    let queue_len = tg_feeder
                        .queue_state
                        .0
                        .lock()
                        .map(|q| q.queue.len())
                        .unwrap_or(0);

                    let added = if queue_len < 60 {
                        tg_feeder.enqueue_pending_from_db(&conn_feeder_read)
                    } else {
                        0
                    };

                    if added == 0 && queue_len == 0 {
                        let thumb_dir = tg_feeder.get_thumb_dir();
                        if let Ok(guard) = conn_feeder_write.lock() {
                            let _ = crate::MeshDatabase::sweep_orphan_assets(&guard, Some(&thumb_dir), 10_000);
                        }
                    }

                    // 调度等待时长：
                    // - 若刚入队了新任务或队内仍有任务待消化：等待 1.5 秒再检查投喂
                    // - 若库中与队内均完全无任务：长休眠等待 wake_feeder() 条件变量唤醒 (最长 15 秒兜底超时)
                    let wait_dur = if queue_len > 0 || added > 0 {
                        Duration::from_millis(1500)
                    } else {
                        Duration::from_secs(15)
                    };

                    if let Ok(guard) = tg_feeder.feeder_notify.0.lock() {
                        if !*guard {
                            let _ = tg_feeder.feeder_notify.1.wait_timeout(guard, wait_dur);
                        }
                    }
                    if let Ok(mut guard) = tg_feeder.feeder_notify.0.lock() {
                        *guard = false;
                    }
                }
            });
    }

    fn worker_loop(&self, conn: Arc<Mutex<rusqlite::Connection>>) {
        crate::set_current_thread_priority_below_normal();
        loop {
            // 1. 空闲 Worker 自动从单队列头部领取 1 个任务
            let job = {
                let (lock, cvar) = &*self.queue_state;
                let mut q = match lock.lock() {
                    Ok(g) => g,
                    Err(_) => return,
                };
                while q.queue.is_empty() {
                    q = match cvar.wait(q) {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                }
                let job = q.queue.pop_front().unwrap();
                q.in_flight_jobs += 1;
                job
            };

            // 2. 锁外独立执行缩略图解码与生成（全程在 catch_unwind 保护下执行，杜绝第三方解码库 panic 导致 Worker 线程暴毙与队列卡死）
            let tg = self.clone();
            let conn_for_job = conn.clone();
            let job_for_worker = job.clone();

            let job_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || -> bool {
                let is_image = job_for_worker.mime.starts_with("image/");
                let is_psd = crate::psd_helper::is_psd_file(&job_for_worker.path, Some(&job_for_worker.mime));
                let thumb_dir = tg.get_thumb_dir();

                let mut hd_result: Option<Result<String>> = None;
                let outcome = if job_for_worker.path.exists() {
                    if job_for_worker.needs_hd && is_image {
                        // 相册图片直接执行 1024x1024 生成（若写入时磁盘满，内部自动按「存 1 张、删最早打开的 2 张」淘汰后重试）
                        let hd_res = tg.generate_hd_thumbnail(&job_for_worker.path, &job_for_worker.hash, &job_for_worker.mime, Some(&conn_for_job));
                        hd_result = Some(hd_res);
                    }
                    Some(tg.generate_thumbnail(&job_for_worker.path, &job_for_worker.hash, &job_for_worker.mime))
                } else {
                    None
                };

                // 3. 单文件落库更新（含存量图片 EXIF / GPS / 相机参数、1024 高清图标记与真实宽高自动补齐入库）
                let conn_guard = crate::lock_conn_safe(&conn_for_job);
                match outcome {
                    Some(Ok(thumb_filename)) => {
                        let thumb_full_path = thumb_dir.join(&thumb_filename);
                        let extracted_meta = if is_image {
                            crate::photo::extract_photo_metadata(&job_for_worker.path)
                        } else {
                            None
                        };
                        let dims = extracted_meta
                            .as_ref()
                            .and_then(|m| match (m.width, m.height) {
                                (Some(w), Some(h)) if w > 0 && h > 0 => Some((w, h)),
                                _ => None,
                            })
                            .or_else(|| {
                                if is_image || is_psd {
                                    probe_image_dimensions(&job_for_worker.path)
                                } else {
                                    None
                                }
                            })
                            .or_else(|| {
                                if !is_image && !is_psd {
                                    probe_image_dimensions(&thumb_full_path)
                                } else {
                                    None
                                }
                            });

                        if is_image {
                            // 确保所有已处理过的图片都在 photo_metadata 表中留有记录（无 EXIF 的普通图片也记录基础宽高与默认方向 1），避免重复入队
                            let meta_to_save = extracted_meta.unwrap_or_else(|| mesh_protocol::rest::PhotoMetaItem {
                                width: dims.map(|d| d.0),
                                height: dims.map(|d| d.1),
                                orientation: 1,
                                ..Default::default()
                            });
                            let _ = crate::MeshDatabase::upsert_photo_metadata(&conn_guard, &job_for_worker.hash, &meta_to_save);

                            if let Some(res) = hd_result {
                                match res {
                                    Ok(hd_fname) => {
                                        let _ = crate::MeshDatabase::set_photo_hd_thumbnail(&conn_guard, &job_for_worker.hash, Some(&hd_fname));
                                    }
                                    Err(_) => {
                                        let _ = crate::MeshDatabase::set_photo_hd_thumbnail(&conn_guard, &job_for_worker.hash, Some("FAILED"));
                                    }
                                }
                            }
                        }
                        let (w_val, h_val) = dims.map(|(w, h)| (w as i64, h as i64)).unwrap_or((0, 0));
                        let mut updated_rows = match conn_guard.execute(
                            "UPDATE files SET thumbnail_file = ?1, image_width = ?2, image_height = ?3 WHERE file_hash = ?4",
                            params![thumb_filename, w_val, h_val, job_for_worker.hash],
                        ) {
                            Ok(n) => n,
                            Err(e) => {
                                warn!("Failed updating files thumbnail_file by hash {}: {}", job_for_worker.hash, e);
                                0
                            }
                        };
                        if updated_rows == 0 {
                            let p_str = job_for_worker.path.to_string_lossy().to_string();
                            updated_rows = conn_guard
                                .execute(
                                    "UPDATE files SET thumbnail_file = ?1, image_width = ?2, image_height = ?3 WHERE file_path = ?4",
                                    params![thumb_filename, w_val, h_val, p_str],
                                )
                                .unwrap_or(0);
                        }
                        updated_rows > 0
                    }
                    Some(Err(e)) => {
                        warn!("Failed generating thumbnail for {:?}: {}", job_for_worker.path, e);
                        let is_video = job_for_worker.mime.starts_with("video/") || {
                            let ext = job_for_worker.path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                            ["mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "rmvb", "3gp", "ts"].contains(&ext.as_str())
                        };
                        let rows = if is_video {
                            // 视频解读失败，让其回归为普通文件（消除伪视频与伪视频画廊）
                            let detected = detect_file_mime(&job_for_worker.path, 0);
                            let fallback_mime = if detected.starts_with("video/") {
                                if is_probably_text_file(&job_for_worker.path) {
                                    "text/plain"
                                } else {
                                    "application/octet-stream"
                                }
                            } else {
                                &detected
                            };
                            conn_guard
                                .execute(
                                    "UPDATE files SET mime_type = ?1, thumbnail_file = 'none' WHERE file_hash = ?2",
                                    params![fallback_mime, job_for_worker.hash],
                                )
                                .unwrap_or(0)
                        } else {
                            conn_guard
                                .execute(
                                    "UPDATE files SET thumbnail_file = 'FAILED' WHERE file_hash = ?1",
                                    params![job_for_worker.hash],
                                )
                                .unwrap_or(0)
                        };
                        rows > 0
                    }
                    None => {
                        let rows = conn_guard
                            .execute(
                                "UPDATE files SET thumbnail_file = 'none' WHERE file_path = ?1",
                                params![job_for_worker.path.to_string_lossy().to_string()],
                            )
                            .unwrap_or(0);
                        rows > 0
                    }
                }
            }));

            let db_updated = match job_result {
                Ok(updated) => updated,
                Err(panic_err) => {
                    tracing::error!("Thumbnail worker caught panic while processing {:?}: {:?}", job.path, panic_err);
                    let conn_guard = conn.lock().unwrap_or_else(|e| e.into_inner());
                    if !conn_guard.is_autocommit() {
                        let _ = conn_guard.execute_batch("ROLLBACK;");
                    }
                    let is_video = job.mime.starts_with("video/") || {
                        let ext = job.path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                        ["mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "rmvb", "3gp", "ts"].contains(&ext.as_str())
                    };
                    let rows = if is_video {
                        let detected = detect_file_mime(&job.path, 0);
                        let fallback_mime = if detected.starts_with("video/") {
                            if is_probably_text_file(&job.path) {
                                "text/plain"
                            } else {
                                "application/octet-stream"
                            }
                        } else {
                            &detected
                        };
                        conn_guard
                            .execute(
                                "UPDATE files SET mime_type = ?1, thumbnail_file = 'none' WHERE file_hash = ?2",
                                params![fallback_mime, job.hash],
                            )
                            .unwrap_or(0)
                    } else {
                        conn_guard
                            .execute(
                                "UPDATE files SET thumbnail_file = 'FAILED' WHERE file_hash = ?1",
                                params![job.hash],
                            )
                            .unwrap_or(0)
                    };
                    rows > 0
                }
            };

            // 4. 更新单队列计数状态，随后立即回到循环顶部继续取下一个任务
            if let Ok(mut q) = self.queue_state.0.lock() {
                q.in_flight_jobs = q.in_flight_jobs.saturating_sub(1);
                q.completed_files = (q.completed_files + job.row_count).min(q.total_files);
                if db_updated {
                    q.batch_db_updates += 1;
                }
                q.known_hashes.remove(&job.hash);
                if q.queue.is_empty() && q.in_flight_jobs == 0 && q.total_files > 0 {
                    q.finished_at = Some(Instant::now());
                    // 仅当本批次确实更新了数据库记录时才立即唤醒 Feeder，否则防止空转死循环
                    if q.batch_db_updates > 0 {
                        self.wake_feeder();
                    }
                }
            }
        }
    }

    /// 直接读取单队列状态以获取实时进度（无需外部回调或双份状态同步）
    pub fn get_queue_snapshot(&self) -> Option<ThumbnailQueueSnapshot> {
        let mut q = self.queue_state.0.lock().ok()?;
        let queued = q.queue.len();
        let in_flight = q.in_flight_jobs;

        if queued > 0 || in_flight > 0 {
            let total = q.total_files.max(1);
            let completed = q.completed_files.min(total);
            return Some(ThumbnailQueueSnapshot {
                completed,
                total,
                in_flight,
                queued,
                is_completed: false,
            });
        }

        if let Some(fin) = q.finished_at {
            if fin.elapsed() < Duration::from_secs(4) && q.total_files > 0 {
                return Some(ThumbnailQueueSnapshot {
                    completed: q.total_files,
                    total: q.total_files,
                    in_flight: 0,
                    queued: 0,
                    is_completed: true,
                });
            } else {
                q.completed_files = 0;
                q.total_files = 0;
                q.finished_at = None;
            }
        }

        None
    }
}

/// 快速稀疏采样检测图片是否属于纯黑画面或严重偏暗（顶层公开导出）
pub fn is_thumbnail_too_dark(path: &Path) -> bool {
    ThumbnailGenerator::is_thumbnail_too_dark(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_temp_thumbnail_generation_token_and_startup_cleanup() {
        let temp_root = std::env::temp_dir().join(format!("lanmesh_temp_thumb_test_{}", uuid::Uuid::new_v4()));
        let stale_dir = temp_root.join("temp_thumbs");
        std::fs::create_dir_all(&stale_dir).unwrap();
        let stale_file = stale_dir.join("stale_old.webp");
        std::fs::write(&stale_file, b"stale").unwrap();
        assert!(stale_file.exists());

        let tg = ThumbnailGenerator::new(&temp_root);
        assert_eq!(tg.current_temp_gen(), 0);
        tg.set_temp_gen(5);
        assert_eq!(tg.current_temp_gen(), 5);
        tg.set_temp_gen(3); // explicit new window gen takes ownership
        assert_eq!(tg.current_temp_gen(), 3);

        // Give the background startup cleanup thread a brief moment to remove the stale file
        for _ in 0..20 {
            if !stale_file.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(!stale_file.exists());
        let _ = std::fs::remove_dir_all(&temp_root);
    }
}
