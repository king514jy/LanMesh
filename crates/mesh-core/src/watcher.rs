use crate::db::MeshDatabase;
use crate::hash::compute_fast_hash;
use anyhow::Result;
use notify::{Event, EventKind, RecursiveMode, Watcher};
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tracing::{debug, error, info, warn};
use walkdir::WalkDir;

pub struct DirectoryScanner;

impl DirectoryScanner {
    /// 检查是否为应该忽略的系统文件、临时文件、数据库自身、缓存或开发编译目录
    pub fn is_ignored_path<P: AsRef<Path>>(path: P) -> bool {
        let p = path.as_ref();

        // 0. 数据存储目录与应用私有目录（强制跳过，绝不把自身数据库/缩略图/剪贴板当作用户共享文件索引）
        let eff_data = crate::config::resolve_effective_data_dir();
        let def_data = crate::config::resolve_default_data_dir();
        if p.starts_with(&eff_data) || p.starts_with(&def_data) {
            return true;
        }

        // 1. 工业级全局标准 Ignore 规则匹配（覆盖 GitHub 官方全量日志、构建锁、编译中间产物、临时文件等）
        if crate::ignore_engine::GlobalIgnoreEngine::is_ignored_path(p) {
            return true;
        }

        // 2. 检查路径各层级目录名（针对 Windows 盘符根目录、隐藏属性、chkdsk 碎片等）
        for comp in p.components() {
            let s = comp.as_os_str().to_string_lossy();
            let lower = s.to_lowercase();
            if Self::is_system_or_hidden(&lower) {
                return true;
            }
        }

        // 3. 检查文件名
        if let Some(file_name) = p.file_name().and_then(|n| n.to_str()) {
            let lower = file_name.to_lowercase();
            if Self::is_system_or_hidden(&lower) {
                return true;
            }
        }

        false
    }

    /// 检查是否为操作系统保护/隐藏/恢复目录或垃圾文件
    pub fn is_system_or_hidden(name: &str) -> bool {
        let lower = name.to_lowercase();
        if lower.starts_with('.') || lower.starts_with('$') || lower.starts_with("~$") {
            return true;
        }
        if lower == "system volume information"
            || lower == "$recycle.bin"
            || lower == "recovery"
            || lower == "desktop.ini"
            || lower == "thumbs.db"
            || lower == "dumpstack.log"
            || lower == "pagefile.sys"
            || lower == "hiberfil.sys"
            || lower == "swapfile.sys"
            || lower == "mesh.sqlite"
            || lower.starts_with("mesh.sqlite")
            || lower.ends_with(".sqlite")
            || lower.ends_with(".sqlite-wal")
            || lower.ends_with(".sqlite-shm")
            || lower.ends_with(".db-wal")
            || lower.ends_with(".db-shm")
            || lower == "ntuser.dat"
            || lower == "ntuser.ini"
            || lower.starts_with("ntuser.dat.")
            || lower == "bootmgr"
            || lower == "bootnxt"
        {
            return true;
        }
        if lower.starts_with("found.") {
            if let Some(suffix) = lower.strip_prefix("found.") {
                if suffix.chars().all(|c| c.is_ascii_digit()) {
                    return true;
                }
            }
        }
        false
    }

    /// Scans a directory recursively and indexes all new or modified files into the SQLite database in fast batches.
    pub fn scan_and_index<P: AsRef<Path>>(
        dir: P,
        conn: &Arc<Mutex<Connection>>,
    ) -> Result<usize> {
        Self::scan_and_index_with_progress(dir, conn, None)
    }

    pub fn scan_and_index_with_progress<P: AsRef<Path>>(
        dir: P,
        conn: &Arc<Mutex<Connection>>,
        on_progress: Option<&dyn Fn(usize, usize)>,
    ) -> Result<usize> {
        Self::scan_and_index_cooperative(dir, conn, on_progress, None, None)
    }

    /// 协作式微批增量扫描：支持前台活跃让步（on_yield）与单文件增量派发回调（on_file_indexed），
    /// 严禁一口气霸占磁盘 I/O 或数据库写锁。
    pub fn scan_and_index_cooperative<P: AsRef<Path>>(
        dir: P,
        conn: &Arc<Mutex<Connection>>,
        on_progress: Option<&dyn Fn(usize, usize)>,
        on_yield: Option<&dyn Fn()>,
        on_file_indexed: Option<&dyn Fn(&Path)>,
    ) -> Result<usize> {
        let dir_path = dir.as_ref();
        let dir_str = dir_path.to_string_lossy().to_string();

        // 若整个共享目录在磁盘上已不存在，直接级联清理其数据库记录
        if !dir_path.exists() || !dir_path.is_dir() {
            warn!("Directory does not exist or is not a folder: {:?}", dir_path);
            if let Ok(guard) = conn.lock() {
                let _ = MeshDatabase::remove_directory_tree(&guard, &dir_str);
            }
            return Ok(0);
        }

        info!("Starting incremental scan of directory: {:?}", dir_path);
        if let Some(y) = on_yield {
            y();
        }

        // 1. 裁剪客户端关闭期间已被整目录删除的子目录树，并预加载目录 mtime 与已知文件元数据
        // 严禁在持有数据库锁期间执行磁盘 stat，先短时读出路径，锁外校验，再短时批量裁剪
        let known_subdirs = {
            if let Ok(guard) = conn.lock() {
                MeshDatabase::get_known_subdirectories_under(&guard, &dir_str).unwrap_or_default()
            } else {
                Vec::new()
            }
        };

        let mut missing_subdirs = Vec::new();
        for (idx, sub) in known_subdirs.into_iter().enumerate() {
            if idx % 200 == 0 {
                if let Some(y) = on_yield {
                    y();
                }
            }
            let native_sub = MeshDatabase::dir_path_to_native(&sub);
            if !Path::new(&native_sub).exists() {
                missing_subdirs.push(sub);
            }
        }

        if !missing_subdirs.is_empty() {
            for chunk in missing_subdirs.chunks(30) {
                if let Some(y) = on_yield {
                    y();
                }
                if let Ok(guard) = conn.lock() {
                    for sub in chunk {
                        if let Ok(removed) = MeshDatabase::remove_directory_tree(&guard, sub) {
                            if removed > 0 {
                                info!("Pruned offline-deleted directory tree {:?} ({} files removed)", sub, removed);
                            }
                        }
                    }
                }
            }
        }

        let (existing_meta, known_dir_mtimes) = {
            if let Ok(guard) = conn.lock() {
                let meta = MeshDatabase::get_existing_files_meta(&guard, &dir_str).unwrap_or_default();
                let dir_mtimes = MeshDatabase::get_known_directories_mtime(&guard, &dir_str).unwrap_or_default();
                (meta, dir_mtimes)
            } else {
                (std::collections::HashMap::new(), std::collections::HashMap::new())
            }
        };

        // 预查该共享目录的专属过滤配置（含子目录勾选、常规枚举、Syncthing 规则）
        let filter_config = {
            if let Ok(guard) = conn.lock() {
                MeshDatabase::get_all_shared_directories(&guard)
                    .ok()
                    .and_then(|dirs| {
                        let norm = MeshDatabase::normalize_dir_path(&dir_str);
                        dirs.into_iter().find(|d| MeshDatabase::normalize_dir_path(&d.path) == norm).map(|d| d.filter)
                    })
                    .unwrap_or_default()
            } else {
                mesh_protocol::rest::ShareFilterConfig::default()
            }
        };

        let mut to_index: Vec<(PathBuf, String, String, u64, i64)> = Vec::new();
        let mut changed_dirs: Vec<(String, i64)> = Vec::new();

        // 若挂载的是整盘根目录（如 E:\），限制后台静默扫描深度为 8 层（配合 is_ignored_path 过滤系统与开发构建目录），
        // 既避免百万级深层构建产物阻塞，又确保深层相册与音乐目录在后台自动完成索引与元数据入库
        let is_drive_root = dir_path.parent().is_none();
        let walker = if is_drive_root {
            WalkDir::new(dir_path).max_depth(8)
        } else {
            WalkDir::new(dir_path)
        };

        let mut walked_entries: usize = 0;
        for entry in walker
            .into_iter()
            .filter_entry(|e| {
                let p = e.path();
                let is_dir = e.file_type().is_dir();
                if DirectoryScanner::is_ignored_path(p) {
                    return false;
                }
                !crate::filter::PathFilterMatcher::is_ignored(dir_path, p, is_dir, &filter_config)
            })
            .filter_map(|e| e.ok())
        {
            walked_entries += 1;
            if walked_entries % 200 == 0 {
                if let Some(y) = on_yield {
                    y();
                }
            }
            if entry.file_type().is_dir() {
                let d_path = entry.path();
                let norm_d = MeshDatabase::normalize_dir_path(&d_path.to_string_lossy());
                let cur_mtime = entry
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);

                // 目录 mtime 变化检测：仅当目录自身的修改时间变化时，才需要检查该目录下是否有直属文件在离线期间被删除
                if known_dir_mtimes.get(&norm_d).copied() != Some(cur_mtime) {
                    changed_dirs.push((norm_d, cur_mtime));
                }
                continue;
            }

            if entry.file_type().is_file() {
                let path = entry.path();
                if crate::filter::PathFilterMatcher::is_ignored(dir_path, path, false, &filter_config) {
                    continue;
                }
                let Ok(metadata) = entry.metadata() else {
                    continue;
                };
                let size = metadata.len();
                let modified_at = metadata
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);

                let path_str = path.to_string_lossy().to_string();
                if let Some(&(old_size, old_mod, _)) = existing_meta.get(&path_str) {
                    if old_size == size && old_mod == modified_at {
                        continue;
                    }
                }

                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("unknown")
                    .to_string();

                to_index.push((path.to_path_buf(), path_str, name, size, modified_at));
            }
        }

        // 2. 对 mtime 发生变化的目录执行离线删除差集清理，并持久化最新 dir_mtime
        // 同样严禁在持锁期间调用 Path::exists()，分批短持锁读取、锁外校验、短持锁写入
        if !changed_dirs.is_empty() {
            let mut db_candidate_paths: Vec<String> = Vec::new();
            for chunk in changed_dirs.chunks(100) {
                if let Ok(guard) = conn.lock() {
                    for (norm_d, _) in chunk {
                        if let Ok(db_direct) = MeshDatabase::get_direct_files_in_dir(&guard, norm_d) {
                            db_candidate_paths.extend(db_direct.into_keys());
                        }
                    }
                }
            }

            let deleted_files: Vec<String> = db_candidate_paths
                .into_iter()
                .filter(|db_file_path| !Path::new(db_file_path).exists())
                .collect();

            {
                let guard = crate::lock_conn_safe(conn);
                if !deleted_files.is_empty() {
                    if let Ok(removed) = MeshDatabase::remove_files_by_paths(&guard, &deleted_files) {
                        info!("Removed {} offline-deleted files under {:?}", removed, dir_path);
                    }
                }
                if let Ok(tx) = guard.unchecked_transaction() {
                    for (norm_d, cur_mtime) in &changed_dirs {
                        let _ = MeshDatabase::upsert_directory_mtime(&tx, norm_d, *cur_mtime);
                    }
                    let _ = tx.commit();
                };
            }
        }

        if to_index.is_empty() {
            info!("Finished scanning {:?}. All files already up-to-date.", dir_path);
            return Ok(0);
        }

        let total_new = to_index.len();
        info!("Found {} new/modified files to index in {:?}", total_new, dir_path);

        let indexed_count = Self::batch_index_files_cooperative(
            &to_index,
            conn,
            on_progress,
            on_yield,
            on_file_indexed,
        );
        info!("Finished scanning {:?}. Newly indexed {} files.", dir_path, indexed_count);
        Ok(indexed_count)
    }

    /// 针对用户当前打开的目录执行非递归直属文件双向秒级对齐（Level 1 Browse-Time Lazy Diff）：
    /// 1. 若该目录在磁盘上已被删除，立即级联移除数据库记录；
    /// 2. 对比数据库 `WHERE parent_dir = ?` 与磁盘真实直属文件，当场剔除离线删除的文件；
    /// 3. 若发现当前目录有尚未入库或已修改的直属文件，立即同步入库前 `sync_limit` 个，剩余返回供后台继续入库。
    pub fn ensure_direct_files_indexed(
        dir_path: &Path,
        conn: &Arc<Mutex<Connection>>,
        sync_limit: usize,
    ) -> Vec<(PathBuf, String, String, u64, i64)> {
        let dir_str = dir_path.to_string_lossy().to_string();
        if !dir_path.exists() || !dir_path.is_dir() {
            let guard = crate::lock_conn_safe(conn);
            let _ = MeshDatabase::remove_directory_tree(&guard, &dir_str);
            return Vec::new();
        }

        let existing_direct = {
            let guard = crate::lock_conn_safe(conn);
            MeshDatabase::get_direct_files_in_dir(&guard, &dir_str).unwrap_or_default()
        };

        let Ok(entries) = std::fs::read_dir(dir_path) else {
            return Vec::new();
        };

        let mut seen_on_disk = std::collections::HashSet::new();
        let mut missing: Vec<(PathBuf, String, String, u64, i64)> = Vec::new();

        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() || Self::is_ignored_path(&path) {
                continue;
            }
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            let size = metadata.len();
            let modified_at = metadata
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);

            let path_str = path.to_string_lossy().to_string();
            seen_on_disk.insert(path_str.clone());

            if let Some(&(old_size, old_mod, _)) = existing_direct.get(&path_str) {
                if old_size == size && old_mod == modified_at {
                    continue;
                }
            }

            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("unknown")
                .to_string();

            missing.push((path, path_str, name, size, modified_at));
        }

        // 差集删除：在数据库中属于该目录直属文件、但磁盘上已不存在的文件，当场移除
        let deleted_paths: Vec<String> = existing_direct
            .keys()
            .filter(|db_path| !seen_on_disk.contains(*db_path))
            .cloned()
            .collect();

        let dir_mtime = dir_path
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);

        if !deleted_paths.is_empty() {
            if let Ok(guard) = conn.lock() {
                let _ = MeshDatabase::remove_files_by_paths(&guard, &deleted_paths);
            }
        }

        if missing.is_empty() {
            if let Ok(guard) = conn.lock() {
                let _ = MeshDatabase::upsert_directory_mtime(&guard, &dir_str, dir_mtime);
            }
            return Vec::new();
        }

        // 按修改时间倒序排列，优先同步用户首屏最先看到的文件
        missing.sort_by(|a, b| b.4.cmp(&a.4));

        let split_at = missing.len().min(sync_limit);
        let sync_part = &missing[..split_at];
        let _ = Self::batch_index_files(sync_part, conn);

        let remainder: Vec<_> = missing.into_iter().skip(split_at).collect();
        if remainder.is_empty() {
            let guard = crate::lock_conn_safe(conn);
            let _ = MeshDatabase::upsert_directory_mtime(&guard, &dir_str, dir_mtime);
        }
        remainder
    }

    /// 锁外计算文件快速哈希，锁内按 100 个一批执行事务入库，彻底消除单文件事务锁竞争
    pub fn batch_index_files(
        items: &[(PathBuf, String, String, u64, i64)],
        conn: &Arc<Mutex<Connection>>,
    ) -> usize {
        Self::batch_index_files_with_progress(items, conn, None)
    }

    pub fn batch_index_files_with_progress(
        items: &[(PathBuf, String, String, u64, i64)],
        conn: &Arc<Mutex<Connection>>,
        on_progress: Option<&dyn Fn(usize, usize)>,
    ) -> usize {
        Self::batch_index_files_cooperative(items, conn, on_progress, None, None)
    }

    pub fn batch_index_files_cooperative(
        items: &[(PathBuf, String, String, u64, i64)],
        conn: &Arc<Mutex<Connection>>,
        on_progress: Option<&dyn Fn(usize, usize)>,
        on_yield: Option<&dyn Fn()>,
        on_file_indexed: Option<&dyn Fn(&Path)>,
    ) -> usize {
        let mut indexed_count = 0;
        let total = items.len();

        // 微批 25 条一组，缩短单次写事务持锁时长，每批间隙向主交互让步并平滑磁盘读取速率
        for chunk in items.chunks(25) {
            if let Some(y) = on_yield {
                y();
            }
            if let Some(cb) = on_progress {
                cb(indexed_count, total);
            }

            // 1. 在数据库锁之外并发友好地计算每个文件的快速头尾哈希与基础宽高（完整 EXIF/GPS/缩略图统一交由后台多线程 Worker 池自动异步补齐）
            let mut prepared: Vec<(
                String,
                &str,
                &str,
                u64,
                String,
                i64,
                Option<(u32, u32)>,
            )> = Vec::with_capacity(chunk.len());
            for (path, path_str, name, size, modified_at) in chunk {
                if let Ok(hash) = compute_fast_hash(path) {
                    let mime_type = crate::detect_file_mime(path, *size);
                    let img_dims = if mime_type.starts_with("image/") {
                        image::image_dimensions(path).ok().filter(|&(w, h)| w > 0 && h > 0)
                    } else {
                        None
                    };
                    prepared.push((
                        hash,
                        path_str.as_str(),
                        name.as_str(),
                        *size,
                        mime_type,
                        *modified_at,
                        img_dims,
                    ));
                }
            }

            if prepared.is_empty() {
                continue;
            }

            // 2. 批量在单次 SQLite 极速事务内写入文件记录（事务尽量紧凑，消除死锁风险）
            let mut audio_to_process: Vec<(PathBuf, String, String, String)> = Vec::new();
            let mut thumb_dir: Option<PathBuf> = None;

            {
                let conn_guard = crate::lock_conn_safe(conn);
                if let Ok(tx) = conn_guard.unchecked_transaction() {
                    for (hash, path_str, name, size, mime_type, modified_at, img_dims) in &prepared {
                        if MeshDatabase::upsert_file_with_dims(
                            &tx,
                            hash,
                            path_str,
                            name,
                            *size,
                            mime_type,
                            *modified_at,
                            None,
                            *img_dims,
                        )
                        .is_ok()
                        {
                            indexed_count += 1;
                            if let Some(cb) = on_file_indexed {
                                cb(Path::new(path_str));
                            }
                            if mime_type.starts_with("audio/") || crate::music::is_audio_file(Path::new(path_str)) {
                                audio_to_process.push((
                                    Path::new(path_str).to_path_buf(),
                                    path_str.to_string(),
                                    name.to_string(),
                                    hash.to_string(),
                                ));
                            }
                        }
                    }
                    let _ = tx.commit();
                }

                if !audio_to_process.is_empty() {
                    thumb_dir = crate::music::resolve_thumbnail_dir(&conn_guard);
                }
            }

            // 3. 事务与数据库锁均已释放，在锁外执行音频文件的元数据与封面提取，严禁在持有锁期间执行慢速磁盘 I/O 或第三方解码
            if !audio_to_process.is_empty() {
                let td_ref = thumb_dir.as_deref();
                for (audio_p, audio_str, audio_name, audio_hash) in &audio_to_process {
                    let meta = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        crate::music::extract_music_metadata(audio_p)
                    }));
                    let Ok(meta) = meta else {
                        continue;
                    };
                    let mut has_cover = false;
                    let mut cover_thumb_name: Option<String> = None;
                    if let (Some(bytes), Some(td)) = (&meta.embedded_cover_bytes, td_ref) {
                        if let Ok(Ok(thumb_name)) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            crate::music::save_cover_as_thumbnail(bytes, audio_hash, td)
                        })) {
                            cover_thumb_name = Some(thumb_name);
                            has_cover = true;
                        }
                    }
                    let has_lyrics = crate::music::find_adjacent_lrc(audio_p).is_some();

                    let conn_guard = crate::lock_conn_safe(conn);
                    if let Some(ref thumb_name) = cover_thumb_name {
                        let _ = conn_guard.execute(
                            "UPDATE files SET thumbnail_file = ?1 WHERE file_path = ?2",
                            rusqlite::params![thumb_name, audio_str],
                        );
                    }
                    if !(has_cover && has_lyrics) {
                        let _ = crate::MeshDatabase::enqueue_music_enrich_task(
                            &conn_guard,
                            audio_str,
                            audio_hash,
                            audio_name,
                            &meta.artist,
                            &meta.title,
                            !has_cover,
                            !has_lyrics,
                            0,
                        );
                    }
                }
            }

            // 大批量后台扫描时每批间隔 25ms，避免短时间密集打开文件触发安全软件启发式规则
            if total > 50 {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        }

        if let Some(cb) = on_progress {
            cb(indexed_count, total);
        }

        indexed_count
    }

    pub fn index_single_file(path: &Path, conn: &Arc<Mutex<Connection>>) -> Result<()> {
        if Self::is_ignored_path(path) {
            return Ok(());
        }
        let metadata = path.metadata()?;
        let size = metadata.len();
        let modified_at = metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);

        let hash = compute_fast_hash(path)?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_string();
        let path_str = path.to_string_lossy().to_string();

        // 采用精准特征推导库解析文件标准 MIME 类型（严格防范 TypeScript 等代码文件误判为视频）
        let mime_type = crate::detect_file_mime(path, size);

        let photo_meta = if mime_type.starts_with("image/") {
            crate::photo::extract_photo_metadata(path)
        } else {
            None
        };

        let img_dims = photo_meta
            .as_ref()
            .and_then(|m| match (m.width, m.height) {
                (Some(w), Some(h)) if w > 0 && h > 0 => Some((w, h)),
                _ => None,
            })
            .or_else(|| {
                if mime_type.starts_with("image/") {
                    image::image_dimensions(path).ok().filter(|&(w, h)| w > 0 && h > 0)
                } else {
                    None
                }
            });

        let conn_guard = crate::lock_conn_safe(conn);
        MeshDatabase::upsert_file_with_dims(
            &conn_guard,
            &hash,
            &path_str,
            &name,
            size,
            &mime_type,
            modified_at,
            None,
            img_dims,
        )?;
        if let Some(ref pm) = photo_meta {
            let _ = MeshDatabase::upsert_photo_metadata(&conn_guard, &hash, pm);
        }

        if mime_type.starts_with("audio/") || crate::music::is_audio_file(path) {
            let thumb_dir = crate::music::resolve_thumbnail_dir(&conn_guard);
            crate::music::process_audio_file_on_index(
                &conn_guard,
                path,
                &path_str,
                &name,
                &hash,
                thumb_dir.as_deref(),
            );
        }

        Ok(())
    }
}

pub struct MeshWatcher {
    _watcher: notify::RecommendedWatcher,
    watched_paths: Arc<Mutex<Vec<PathBuf>>>,
}

impl MeshWatcher {
    pub fn new(conn: Arc<Mutex<Connection>>, tg: Option<crate::thumbnail::ThumbnailGenerator>) -> Result<Self> {
        Self::new_with_callback(conn, tg, None)
    }

    pub fn new_with_callback(
        conn: Arc<Mutex<Connection>>,
        tg: Option<crate::thumbnail::ThumbnailGenerator>,
        on_file_indexed: Option<Arc<dyn Fn(PathBuf) + Send + Sync>>,
    ) -> Result<Self> {
        let watched_paths = Arc::new(Mutex::new(Vec::new()));
        let watched_paths_clone = watched_paths.clone();

        let watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                match res {
                    Ok(event) => match event.kind {
                        EventKind::Create(_) | EventKind::Modify(_) => {
                            for path in event.paths {
                                if DirectoryScanner::is_ignored_path(&path) {
                                    continue;
                                }
                                if !path.exists() {
                                    // 重命名或移走事件的旧路径已不存在，从数据库移除旧路径并登记孤儿检查
                                    let path_str = path.to_string_lossy().to_string();
                                    let conn_guard = crate::lock_conn_safe(&conn);
                                    let _ = MeshDatabase::remove_file_by_path(&conn_guard, &path_str);
                                    continue;
                                }
                                if path.is_file() {
                                    if let Err(e) = DirectoryScanner::index_single_file(&path, &conn) {
                                        let is_locked = e
                                            .downcast_ref::<std::io::Error>()
                                            .map(|io| io.raw_os_error() == Some(32))
                                            .unwrap_or(false);
                                        if is_locked {
                                            debug!("File temporarily locked by another writer, skipping: {:?}", path);
                                        } else {
                                            warn!("Watcher index error on {:?}: {}", path, e);
                                        }
                                    } else {
                                        if let Some(ref generator) = tg {
                                            // 唤醒单队列缩略图池处理新增媒体文件
                                            generator.wake_feeder();
                                        }
                                        if let Some(ref cb) = on_file_indexed {
                                            cb(path.clone());
                                        }
                                    }
                                }
                            }
                        }
                        EventKind::Remove(_) => {
                            for path in event.paths {
                                if DirectoryScanner::is_ignored_path(&path) {
                                    continue;
                                }
                                let path_str = path.to_string_lossy().to_string();
                                let conn_guard = crate::lock_conn_safe(&conn);
                                if let Err(e) = MeshDatabase::remove_file_by_path(&conn_guard, &path_str) {
                                    error!("Watcher remove error on {}: {}", path_str, e);
                                }
                            }
                        }
                        _ => {}
                    },
                    Err(e) => {
                        error!("Filesystem watch error: {}", e);
                    }
                }
            }));

            if let Err(err) = result {
                error!("Filesystem watcher callback panicked: {:?}", err);
            }
        })?;

        Ok(Self {
            _watcher: watcher,
            watched_paths: watched_paths_clone,
        })
    }

    pub fn watch_dir<P: AsRef<Path>>(&mut self, path: P) -> Result<()> {
        let p = path.as_ref().to_path_buf();
        self._watcher.watch(&p, RecursiveMode::Recursive)?;
        let mut paths = self.watched_paths.lock().unwrap_or_else(|e| e.into_inner());
        paths.push(p);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    #[test]
    fn test_offline_add_move_delete_and_ai_gc() -> Result<()> {
        let temp_root = std::env::temp_dir().join(format!("lanmesh_sync_test_{}", uuid::Uuid::new_v4()));
        let share_dir = temp_root.join("share");
        let thumb_dir = temp_root.join("thumbnails");
        let sub_a = share_dir.join("folder_a");
        let sub_b = share_dir.join("folder_b");
        std::fs::create_dir_all(&sub_a)?;
        std::fs::create_dir_all(&sub_b)?;
        std::fs::create_dir_all(&thumb_dir)?;

        let conn = Arc::new(Mutex::new(MeshDatabase::open_in_memory()?));

        // 1. 创建 2 个初始文件：pic_move.jpg（稍后离线移动到 folder_b）与 pic_delete.jpg（稍后离线彻底删除）
        let file_move_old = sub_a.join("pic_move.jpg");
        let file_del = sub_a.join("pic_delete.jpg");
        std::fs::write(&file_move_old, b"unique-image-content-to-move-123456")?;
        std::fs::write(&file_del, b"unique-image-content-to-delete-999999")?;

        DirectoryScanner::scan_and_index(&share_dir, &conn)?;

        let (hash_move, hash_del): (String, String) = {
            let guard = conn.lock().unwrap();
            let hm: String = guard.query_row(
                "SELECT file_hash FROM files WHERE file_path = ?1",
                params![file_move_old.to_string_lossy().to_string()],
                |r| r.get(0),
            )?;
            let hd: String = guard.query_row(
                "SELECT file_hash FROM files WHERE file_path = ?1",
                params![file_del.to_string_lossy().to_string()],
                |r| r.get(0),
            )?;

            // 模拟这两个文件都已生成 AI 分析数据与本地 .webp 缩略图
            guard.execute(
                "INSERT INTO file_ai_metadata (file_hash, summary, updated_at) VALUES (?1, 'AI summary for moved pic', 1000)",
                params![hm],
            )?;
            guard.execute(
                "INSERT INTO file_ai_metadata (file_hash, summary, updated_at) VALUES (?1, 'AI summary for deleted pic', 1000)",
                params![hd],
            )?;
            (hm, hd)
        };

        let thumb_move_path = thumb_dir.join(format!("{}.webp", hash_move));
        let thumb_del_path = thumb_dir.join(format!("{}.webp", hash_del));
        std::fs::write(&thumb_move_path, b"webp-move")?;
        std::fs::write(&thumb_del_path, b"webp-del")?;

        // 2. 模拟客户端关闭期间的操作：
        // - pic_move.jpg 从 folder_a 移动到 folder_b
        // - pic_delete.jpg 被彻底删除
        // - 新增 pic_added.png
        let file_move_new = sub_b.join("pic_move_renamed.jpg");
        std::fs::rename(&file_move_old, &file_move_new)?;
        std::fs::remove_file(&file_del)?;
        let file_added = sub_a.join("pic_added.png");
        std::fs::write(&file_added, b"brand-new-offline-added-image")?;

        // 强制更新 sub_a 的 mtime 以防同一毫秒内文件系统时间戳未跳变
        let _ = DirectoryScanner::ensure_direct_files_indexed(&sub_a, &conn, 100);
        DirectoryScanner::scan_and_index(&share_dir, &conn)?;

        // 3. 执行孤儿资产 GC
        {
            let guard = conn.lock().unwrap();
            let swept = MeshDatabase::sweep_orphan_assets(&guard, Some(&thumb_dir), 0)?;
            assert_eq!(swept, 1, "Only the truly deleted file's assets should be swept");

            // 验证旧路径与已删文件路径已从 files 表消失
            let count_old: i64 = guard.query_row(
                "SELECT COUNT(*) FROM files WHERE file_path = ?1 OR file_path = ?2",
                params![
                    file_move_old.to_string_lossy().to_string(),
                    file_del.to_string_lossy().to_string()
                ],
                |r| r.get(0),
            )?;
            assert_eq!(count_old, 0);

            // 验证移动后的新路径与新增文件路径已在 files 表中
            let count_new: i64 = guard.query_row(
                "SELECT COUNT(*) FROM files WHERE file_path = ?1 OR file_path = ?2",
                params![
                    file_move_new.to_string_lossy().to_string(),
                    file_added.to_string_lossy().to_string()
                ],
                |r| r.get(0),
            )?;
            assert_eq!(count_new, 2);

            // 验证移动文件的 AI 分析数据 100% 保留，而彻底删除文件的 AI 分析数据已被清除
            let ai_move_exists: bool = guard
                .query_row(
                    "SELECT 1 FROM file_ai_metadata WHERE file_hash = ?1",
                    params![hash_move],
                    |_| Ok(true),
                )
                .unwrap_or(false);
            let ai_del_exists: bool = guard
                .query_row(
                    "SELECT 1 FROM file_ai_metadata WHERE file_hash = ?1",
                    params![hash_del],
                    |_| Ok(true),
                )
                .unwrap_or(false);
            assert!(ai_move_exists, "Moved file must retain its AI metadata");
            assert!(!ai_del_exists, "Deleted file's AI metadata must be garbage-collected");
        }

        // 验证磁盘缩略图文件：移动文件的缩略图保留，删除文件的缩略图已被物理删除
        assert!(thumb_move_path.exists(), "Moved file's thumbnail must be kept");
        assert!(!thumb_del_path.exists(), "Deleted file's thumbnail must be removed from disk");

        let _ = std::fs::remove_dir_all(&temp_root);
        Ok(())
    }
}
