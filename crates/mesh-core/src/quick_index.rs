use crate::db::MeshDatabase;
use crate::watcher::DirectoryScanner;
use anyhow::Result;
use mesh_protocol::rest::QuickIndexConfig;
use rusqlite::{params, Connection, OpenFlags};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};
use tracing::{debug, info};

pub const QUICK_INDEX_DB_NAME: &str = "lanmesh_quick_index.db";
pub const QUICK_INDEX_CONFIG_KEY: &str = "quick_index_config";
pub const QUICK_INDEX_LAST_RECONCILE_KEY: &str = "quick_index_last_reconcile";
/// 触发机器命名抽样检测的直属文件数阈值
pub const MACHINE_DIR_SAMPLE_TRIGGER: usize = 300;
/// 抽样检测样本上限
pub const MACHINE_DIR_SAMPLE_SIZE: usize = 100;
/// 极端防爆兜底上限（即使非哈希命名，单目录超 3 万文件也熔断防卡死）
pub const MAX_FILES_PER_DIR: usize = 30_000;

const QUICK_DIR_BLACKLIST: &[&str] = &[
    "program files",
    "program files (x86)",
    "windowsapps",
    "programdata",
    "wpsystem",
    "msocache",
    "perflogs",
    "steamlibrary",
    "steam",
    "epic games",
    "wegameapps",
    "battle.net",
    "riot games",
    "ubisoft game launcher",
    "origin games",
    "ea games",
    "android",
    "sdk",
    "mingw",
    "llvm",
    "anaconda3",
    "miniconda3",
    "docker",
    "vmware",
    "virtualbox",
    ".gradle",
    ".m2",
    ".cargo",
    ".rustup",
    "cache",
    "caches",
    "code cache",
    "gpucache",
    "temp",
    "tmp",
    "logs",
    "crashdumps",
    "thumbnails",
    "thumbcache",
    "appwebcache",
    "__game_file_cache",
    "nt_data",
    "tencent files",
    "wechat files",
    "xwechat_files",
];

const QUICK_IGNORED_EXTENSIONS: &[&str] = &[
    "dll", "sys", "pdb", "obj", "o", "lib", "a", "so", "dylib", "pyc", "pyo", "class", "tmp",
    "temp", "log", "cache", "bak", "mui", "cat", "etl", "dmp",
];

const APP_MARKER_FILES: &[&str] = &[
    "unins000.exe",
    "uninstall.exe",
    "uninst.exe",
    "app.asar",
    "chrome_100_percent.pak",
    "vcruntime140.dll",
    "qt5core.dll",
    "qt6core.dll",
];

#[derive(Debug, Clone)]
pub struct QuickSearchHit {
    pub path: String,
    pub parent_dir: String,
    pub name: String,
    pub ext: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: i64,
    pub score: f32,
}

#[derive(Debug, Clone)]
pub struct QuickDirEntryInput {
    pub path: String,
    pub name: String,
    pub ext: String,
    pub is_dir: bool,
    pub size: u64,
    pub mtime: i64,
}

#[derive(Debug, Clone, Default)]
pub struct QuickReconcileSummary {
    pub indexed_or_updated: usize,
    pub deleted_entries: usize,
    pub deleted_trees: usize,
    pub scanned_dirs: usize,
}

pub struct QuickIndexDb;

impl QuickIndexDb {
    pub fn open_writer<P: AsRef<Path>>(path: P) -> Result<Connection> {
        let p = path.as_ref();
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(p)?;
        Self::apply_pragmas(&conn, false)?;
        Self::init_schema(&conn)?;
        Ok(conn)
    }

    pub fn open_reader<P: AsRef<Path>>(path: P) -> Result<Connection> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        Self::apply_pragmas(&conn, true)?;
        Ok(conn)
    }

    pub fn open_in_memory() -> Result<Connection> {
        let conn = Connection::open_in_memory()?;
        Self::apply_pragmas(&conn, false)?;
        Self::init_schema(&conn)?;
        Ok(conn)
    }

    fn apply_pragmas(conn: &Connection, read_only: bool) -> Result<()> {
        conn.busy_timeout(Duration::from_millis(5000))?;
        if read_only {
            let _ = conn.pragma_update(None, "query_only", "ON");
            let _ = conn.pragma_update(None, "cache_size", -4096);
            let _ = conn.pragma_update(None, "mmap_size", 0);
            let _ = conn.pragma_update(None, "temp_store", "FILE");
        } else {
            let _ = conn.pragma_update(None, "journal_mode", "WAL");
            let _ = conn.pragma_update(None, "synchronous", "NORMAL");
            let _ = conn.pragma_update(None, "cache_size", -6144);
            let _ = conn.pragma_update(None, "mmap_size", 0);
            let _ = conn.pragma_update(None, "temp_store", "FILE");
        }
        Ok(())
    }

    pub fn init_schema(conn: &Connection) -> Result<()> {
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS quick_entries (
                id          INTEGER PRIMARY KEY AUTOINCREMENT,
                path        TEXT NOT NULL UNIQUE,
                parent_dir  TEXT NOT NULL,
                name        TEXT NOT NULL,
                name_lower  TEXT NOT NULL,
                ext         TEXT NOT NULL DEFAULT '',
                is_dir      INTEGER NOT NULL DEFAULT 0,
                size        INTEGER NOT NULL DEFAULT 0,
                mtime       INTEGER NOT NULL DEFAULT 0
            );

            CREATE INDEX IF NOT EXISTS idx_quick_parent ON quick_entries(parent_dir);
            CREATE INDEX IF NOT EXISTS idx_quick_name_lower ON quick_entries(name_lower);
            CREATE INDEX IF NOT EXISTS idx_quick_ext ON quick_entries(ext);

            CREATE TABLE IF NOT EXISTS quick_dirs (
                dir_path    TEXT PRIMARY KEY,
                mtime       INTEGER NOT NULL DEFAULT 0,
                updated_at  INTEGER NOT NULL DEFAULT 0
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS quick_entries_fts USING fts5(
                name,
                content='quick_entries',
                content_rowid='id',
                tokenize='trigram'
            );

            CREATE TRIGGER IF NOT EXISTS quick_entries_ai AFTER INSERT ON quick_entries BEGIN
                INSERT INTO quick_entries_fts(rowid, name) VALUES (new.id, new.name);
            END;
            CREATE TRIGGER IF NOT EXISTS quick_entries_ad AFTER DELETE ON quick_entries BEGIN
                INSERT INTO quick_entries_fts(quick_entries_fts, rowid, name) VALUES ('delete', old.id, old.name);
            END;
            CREATE TRIGGER IF NOT EXISTS quick_entries_au AFTER UPDATE ON quick_entries BEGIN
                INSERT INTO quick_entries_fts(quick_entries_fts, rowid, name) VALUES ('delete', old.id, old.name);
                INSERT INTO quick_entries_fts(rowid, name) VALUES (new.id, new.name);
            END;
            "#,
        )?;
        Ok(())
    }

    pub fn load_config(core_conn: &Connection) -> QuickIndexConfig {
        MeshDatabase::get_setting(core_conn, QUICK_INDEX_CONFIG_KEY)
            .ok()
            .flatten()
            .and_then(|raw| serde_json::from_str::<QuickIndexConfig>(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save_config(core_conn: &Connection, cfg: &QuickIndexConfig) -> Result<()> {
        let json = serde_json::to_string(cfg)?;
        MeshDatabase::set_setting(core_conn, QUICK_INDEX_CONFIG_KEY, &json)
    }

    pub fn get_counts(conn: &Connection) -> (u64, u64) {
        let files: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM quick_entries WHERE is_dir = 0",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let dirs: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM quick_entries WHERE is_dir = 1",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        (files.max(0) as u64, dirs.max(0) as u64)
    }

    pub fn normalize_path_str(raw: &str) -> String {
        MeshDatabase::normalize_dir_path(raw)
    }

    pub fn normalize_compare_str(raw: &str) -> String {
        MeshDatabase::normalize_path_for_compare(&Self::normalize_path_str(raw))
    }

    pub fn is_under_root(path_cmp: &str, root_cmp: &str) -> bool {
        if root_cmp.is_empty() {
            return false;
        }
        if path_cmp == root_cmp {
            return true;
        }
        if root_cmp.ends_with('\\') || root_cmp.ends_with('/') {
            path_cmp.starts_with(root_cmp)
        } else {
            path_cmp.starts_with(&format!("{}\\", root_cmp))
                || path_cmp.starts_with(&format!("{}/", root_cmp))
        }
    }

    /// 列出非系统固定磁盘（排除可移动磁盘、光驱、网络驱动器与系统盘）
    pub fn list_fixed_data_drives() -> Vec<String> {
        let mut drives = Vec::new();
        #[cfg(windows)]
        {
            use windows::core::PCWSTR;
            use windows::Win32::Storage::FileSystem::GetDriveTypeW;
            const DRIVE_FIXED: u32 = 3;

            let sys_drive = std::env::var("SystemDrive")
                .or_else(|_| std::env::var("SYSTEMDRIVE"))
                .unwrap_or_else(|_| "C:".to_string())
                .trim_end_matches(['\\', '/'])
                .to_lowercase();

            for letter in b'A'..=b'Z' {
                let ch = letter as char;
                let drive_prefix = format!("{}:", ch).to_lowercase();
                if drive_prefix == sys_drive {
                    continue;
                }
                let root = format!("{}:\\", ch);
                let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
                let dtype = unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) };
                if dtype == DRIVE_FIXED && Path::new(&root).exists() {
                    drives.push(root);
                }
            }
        }
        #[cfg(not(windows))]
        {
            #[cfg(target_os = "macos")]
            if let Ok(entries) = std::fs::read_dir("/Volumes") {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        drives.push(p.to_string_lossy().to_string());
                    }
                }
            }
        }
        drives
    }

    /// 解析系统盘白名单路径 + 非系统数据盘根路径（系统盘目录排在前面）
    pub fn resolve_scan_roots(cfg: &QuickIndexConfig) -> Vec<PathBuf> {
        if !cfg.enabled {
            return Vec::new();
        }
        let mut roots: Vec<PathBuf> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();

        let mut push_unique = |p: Option<PathBuf>| {
            if let Some(dir) = p {
                if dir.exists() && dir.is_dir() {
                    let cmp = Self::normalize_compare_str(&dir.to_string_lossy());
                    if seen.insert(cmp) {
                        roots.push(dir);
                    }
                }
            }
        };

        for key in &cfg.system_whitelist {
            match key.trim().to_lowercase().as_str() {
                "desktop" => push_unique(dirs::desktop_dir()),
                "documents" => push_unique(dirs::document_dir()),
                "downloads" => push_unique(dirs::download_dir()),
                "pictures" => push_unique(dirs::picture_dir()),
                "videos" => push_unique(dirs::video_dir()),
                "music" => push_unique(dirs::audio_dir()),
                custom if custom.contains(':') || custom.starts_with('/') => {
                    push_unique(Some(PathBuf::from(key)));
                }
                _ => {}
            }
        }

        let fixed_drives = Self::list_fixed_data_drives();
        let included_set: HashSet<String> = cfg
            .included_drives
            .iter()
            .map(|d| Self::normalize_compare_str(d))
            .collect();

        for drive in fixed_drives {
            let d_cmp = Self::normalize_compare_str(&drive);
            if included_set.contains(&d_cmp) {
                push_unique(Some(PathBuf::from(drive)));
            }
        }

        roots
    }

    pub fn is_quick_ignored_dir_name(name: &str) -> bool {
        let lower = name.to_lowercase();
        if DirectoryScanner::is_system_or_hidden(&lower) {
            return true;
        }
        QUICK_DIR_BLACKLIST.iter().any(|&b| lower == b)
    }

    pub fn is_quick_ignored_file(path: &Path, name: &str) -> bool {
        if DirectoryScanner::is_system_or_hidden(name) {
            return true;
        }
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            let ext_lower = ext.to_lowercase();
            if QUICK_IGNORED_EXTENSIONS.contains(&ext_lower.as_str()) {
                return true;
            }
        }
        false
    }

    /// 程序安装目录启发式判定：轻量单层扫最多 120 项，命中安装/运行特征文件或 .dll >= 5 个则跳过整棵子树
    pub fn is_likely_app_directory(dir_path: &Path) -> bool {
        let Ok(entries) = std::fs::read_dir(dir_path) else {
            return false;
        };
        let mut dll_count = 0usize;
        for (idx, entry) in entries.flatten().enumerate() {
            if idx >= 120 {
                break;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if !ft.is_file() {
                continue;
            }
            let name_lower = entry.file_name().to_string_lossy().to_lowercase();
            if APP_MARKER_FILES.iter().any(|&m| name_lower == m) {
                return true;
            }
            if name_lower.ends_with(".dll") {
                dll_count += 1;
                if dll_count >= 5 {
                    return true;
                }
            }
        }
        false
    }

    fn is_excluded_by_user(path_cmp: &str, exclude_cmps: &[String]) -> bool {
        exclude_cmps
            .iter()
            .any(|ex| Self::is_under_root(path_cmp, ex))
    }

    /// 判断单个文件名是否属于机器生成的无语义命名（MD5/SHA 哈希串及带后缀变体、UUID、纯数字串）
    pub fn is_machine_generated_filename(name: &str) -> bool {
        if !name.is_ascii() {
            return false;
        }
        let stem = Path::new(name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(name)
            .trim();
        if stem.is_empty() {
            return false;
        }

        // 1. 纯数字串（长度 >= 4，允许 _ / - 分隔）
        let non_sep: String = stem.chars().filter(|&c| c != '_' && c != '-').collect();
        if non_sep.len() >= 4 && non_sep.chars().all(|c| c.is_ascii_digit()) {
            return true;
        }

        // 2. 标准 UUID / GUID (8-4-4-4-12)
        let parts: Vec<&str> = stem.split('-').collect();
        if parts.len() == 5
            && parts[0].len() == 8
            && parts[1].len() == 4
            && parts[2].len() == 4
            && parts[3].len() == 4
            && parts[4].len() == 12
            && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_hexdigit()))
        {
            return true;
        }

        // 3. 含长度 >= 16 的连续十六进制串（同时含数字与 a-f，或 >= 16 位连续纯数字如雪花 ID/时间戳变体）
        let mut run_len = 0usize;
        let mut has_digit = false;
        let mut has_hex_alpha = false;
        for ch in stem.chars() {
            if ch.is_ascii_hexdigit() {
                run_len += 1;
                if ch.is_ascii_digit() {
                    has_digit = true;
                } else {
                    has_hex_alpha = true;
                }
                if run_len >= 16 && ((has_digit && has_hex_alpha) || !has_hex_alpha) {
                    return true;
                }
            } else {
                run_len = 0;
                has_digit = false;
                has_hex_alpha = false;
            }
        }

        false
    }

    /// 目录样本判定：>= 75% 命中机器生成命名特征则判定为机器生成目录
    pub fn is_machine_generated_dir_sample(samples: &[String]) -> bool {
        if samples.is_empty() {
            return false;
        }
        let hits = samples
            .iter()
            .filter(|s| Self::is_machine_generated_filename(s))
            .count();
        hits * 4 >= samples.len() * 3
    }

    fn entry_mtime_ms(meta: &std::fs::Metadata) -> i64 {
        meta.modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    }

    /// 级联移除某个目录及其下所有文件/子目录记录（触发器自动同步删除 FTS5）
    pub fn remove_directory_tree(conn: &Connection, dir_path: &str) -> Result<usize> {
        let norm = Self::normalize_path_str(dir_path);
        let trimmed = norm.trim_end_matches(['\\', '/']);
        if trimmed.is_empty() {
            return Ok(0);
        }
        let like_bs = format!("{}\\%", trimmed);
        let like_fs = format!("{}/%", trimmed);

        let removed = conn.execute(
            "DELETE FROM quick_entries WHERE path = ?1 OR path LIKE ?2 OR path LIKE ?3 OR parent_dir = ?1 OR parent_dir LIKE ?2 OR parent_dir LIKE ?3",
            params![trimmed, like_bs, like_fs],
        )?;
        let _ = conn.execute(
            "DELETE FROM quick_dirs WHERE dir_path = ?1 OR dir_path LIKE ?2 OR dir_path LIKE ?3",
            params![trimmed, like_bs, like_fs],
        );
        Ok(removed)
    }

    /// 按精确路径批量移除记录（用于单文件删除或搜索幽灵自愈）
    pub fn remove_paths(conn: &Connection, paths: &[String]) -> Result<usize> {
        if paths.is_empty() {
            return Ok(0);
        }
        let mut total = 0usize;
        conn.execute_batch("BEGIN IMMEDIATE;")?;
        for p in paths {
            let norm = Self::normalize_path_str(p);
            total += conn
                .execute(
                    "DELETE FROM quick_entries WHERE path = ?1 OR path = ?2",
                    params![p, norm],
                )
                .unwrap_or(0);
        }
        conn.execute_batch("COMMIT;")?;
        Ok(total)
    }

    /// 清空全部快搜索引（例如总开关关闭时）
    pub fn clear_all(conn: &Connection) -> Result<()> {
        conn.execute_batch(
            "BEGIN IMMEDIATE;
             DELETE FROM quick_entries;
             DELETE FROM quick_dirs;
             COMMIT;",
        )?;
        Ok(())
    }

    /// 供内部文件操作/L1 实时浏览顺带调用：单条新增或更新
    pub fn upsert_path(conn: &Connection, path: &Path) -> Result<()> {
        if !path.exists() || DirectoryScanner::is_ignored_path(path) {
            return Ok(());
        }
        let meta = std::fs::metadata(path)?;
        let is_dir = meta.is_dir();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            return Ok(());
        }
        if is_dir {
            if Self::is_quick_ignored_dir_name(&name) {
                return Ok(());
            }
        } else if Self::is_quick_ignored_file(path, &name) {
            return Ok(());
        }

        let norm_path = Self::normalize_path_str(&path.to_string_lossy());
        let parent_dir = path
            .parent()
            .map(|p| Self::normalize_path_str(&p.to_string_lossy()))
            .unwrap_or_default();
        let ext = if is_dir {
            String::new()
        } else {
            path.extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase()
        };
        let size = if is_dir { 0 } else { meta.len() as i64 };
        let mtime = Self::entry_mtime_ms(&meta);

        conn.execute(
            r#"
            INSERT INTO quick_entries (path, parent_dir, name, name_lower, ext, is_dir, size, mtime)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ON CONFLICT(path) DO UPDATE SET
                parent_dir = excluded.parent_dir,
                name = excluded.name,
                name_lower = excluded.name_lower,
                ext = excluded.ext,
                is_dir = excluded.is_dir,
                size = excluded.size,
                mtime = excluded.mtime
            "#,
            params![
                norm_path,
                parent_dir,
                name,
                name.to_lowercase(),
                ext,
                if is_dir { 1 } else { 0 },
                size,
                mtime
            ],
        )?;
        Ok(())
    }

    /// 同步单个目录的直属条目（L1 浏览直读时零成本白嫖更新）
    pub fn sync_dir_entries(
        conn: &Connection,
        dir_path: &str,
        entries: &[QuickDirEntryInput],
        dir_mtime: i64,
    ) -> Result<(usize, usize)> {
        let norm_dir = Self::normalize_path_str(dir_path);
        let existing: HashMap<String, (i64, i64, i64)> = {
            let mut stmt = conn.prepare(
                "SELECT path, size, mtime, is_dir FROM quick_entries WHERE parent_dir = ?1",
            )?;
            let rows = stmt.query_map(params![norm_dir], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    (
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                    ),
                ))
            })?;
            rows.flatten().collect()
        };

        let mut seen = HashSet::with_capacity(entries.len());
        let mut to_upsert: Vec<(&QuickDirEntryInput, String)> = Vec::new();

        for item in entries {
            let norm_item = Self::normalize_path_str(&item.path);
            seen.insert(norm_item.clone());
            let is_dir_flag = if item.is_dir { 1 } else { 0 };
            let sz = if item.is_dir { 0 } else { item.size as i64 };
            if let Some(&(old_sz, old_mt, old_dir)) = existing.get(&norm_item) {
                if old_sz == sz && old_mt == item.mtime && old_dir == is_dir_flag {
                    continue;
                }
            }
            to_upsert.push((item, norm_item));
        }

        let deleted_paths: Vec<String> = existing
            .keys()
            .filter(|k| !seen.contains(*k))
            .cloned()
            .collect();

        let deleted_cnt = deleted_paths.len();
        let upserted_cnt = to_upsert.len();

        if deleted_cnt > 0 || upserted_cnt > 0 {
            const BATCH_SIZE: usize = 500;
            for chunk in deleted_paths.chunks(BATCH_SIZE) {
                conn.execute_batch("BEGIN IMMEDIATE;")?;
                for del in chunk {
                    let _ = conn.execute("DELETE FROM quick_entries WHERE path = ?1", params![del]);
                }
                conn.execute_batch("COMMIT;")?;
            }
            for chunk in to_upsert.chunks(BATCH_SIZE) {
                conn.execute_batch("BEGIN IMMEDIATE;")?;
                {
                    let mut stmt = conn.prepare_cached(
                        r#"
                        INSERT INTO quick_entries (path, parent_dir, name, name_lower, ext, is_dir, size, mtime)
                        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                        ON CONFLICT(path) DO UPDATE SET
                            parent_dir = excluded.parent_dir,
                            name = excluded.name,
                            name_lower = excluded.name_lower,
                            ext = excluded.ext,
                            is_dir = excluded.is_dir,
                            size = excluded.size,
                            mtime = excluded.mtime
                        "#,
                    )?;
                    for (item, norm_item) in chunk {
                        let is_dir_flag = if item.is_dir { 1 } else { 0 };
                        let sz = if item.is_dir { 0 } else { item.size as i64 };
                        let _ = stmt.execute(params![
                            norm_item,
                            norm_dir,
                            item.name,
                            item.name.to_lowercase(),
                            item.ext,
                            is_dir_flag,
                            sz,
                            item.mtime
                        ]);
                    }
                }
                conn.execute_batch("COMMIT;")?;
            }
            let now_ms = chrono::Utc::now().timestamp_millis();
            let _ = conn.execute(
                "INSERT INTO quick_dirs (dir_path, mtime, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(dir_path) DO UPDATE SET mtime = excluded.mtime, updated_at = excluded.updated_at",
                params![norm_dir, dir_mtime, now_ms],
            );
        } else {
            let now_ms = chrono::Utc::now().timestamp_millis();
            let _ = conn.execute(
                "INSERT INTO quick_dirs (dir_path, mtime, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(dir_path) DO UPDATE SET mtime = excluded.mtime, updated_at = excluded.updated_at",
                params![norm_dir, dir_mtime, now_ms],
            );
        }

        Ok((upserted_cnt, deleted_cnt))
    }

    /// 协作式分批短持锁目录同步：锁外算差集，每 500 条短拿锁写库后立刻放锁并调用 `on_yield` 让路
    pub fn sync_dir_entries_cooperative(
        writer_conn: &Arc<Mutex<Connection>>,
        dir_path: &str,
        entries: &[QuickDirEntryInput],
        dir_mtime: i64,
        on_yield: Option<&dyn Fn()>,
    ) -> Result<(usize, usize)> {
        let norm_dir = Self::normalize_path_str(dir_path);
        let existing: HashMap<String, (i64, i64, i64)> = {
            let conn = writer_conn
                .lock()
                .map_err(|_| anyhow::anyhow!("quick_conn lock poisoned"))?;
            let mut stmt = conn.prepare(
                "SELECT path, size, mtime, is_dir FROM quick_entries WHERE parent_dir = ?1",
            )?;
            let rows = stmt.query_map(params![norm_dir], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    (
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                    ),
                ))
            })?;
            rows.flatten().collect()
        };

        let mut seen = HashSet::with_capacity(entries.len());
        let mut to_upsert: Vec<(&QuickDirEntryInput, String)> = Vec::new();

        for item in entries {
            let norm_item = Self::normalize_path_str(&item.path);
            seen.insert(norm_item.clone());
            let is_dir_flag = if item.is_dir { 1 } else { 0 };
            let sz = if item.is_dir { 0 } else { item.size as i64 };
            if let Some(&(old_sz, old_mt, old_dir)) = existing.get(&norm_item) {
                if old_sz == sz && old_mt == item.mtime && old_dir == is_dir_flag {
                    continue;
                }
            }
            to_upsert.push((item, norm_item));
        }

        let deleted_paths: Vec<String> = existing
            .keys()
            .filter(|k| !seen.contains(*k))
            .cloned()
            .collect();

        let deleted_cnt = deleted_paths.len();
        let upserted_cnt = to_upsert.len();
        const BATCH_SIZE: usize = 500;

        for chunk in deleted_paths.chunks(BATCH_SIZE) {
            if let Some(y) = on_yield {
                y();
            }
            let conn = writer_conn
                .lock()
                .map_err(|_| anyhow::anyhow!("quick_conn lock poisoned"))?;
            conn.execute_batch("BEGIN IMMEDIATE;")?;
            for del in chunk {
                let _ = conn.execute("DELETE FROM quick_entries WHERE path = ?1", params![del]);
            }
            conn.execute_batch("COMMIT;")?;
        }

        for chunk in to_upsert.chunks(BATCH_SIZE) {
            if let Some(y) = on_yield {
                y();
            }
            let conn = writer_conn
                .lock()
                .map_err(|_| anyhow::anyhow!("quick_conn lock poisoned"))?;
            conn.execute_batch("BEGIN IMMEDIATE;")?;
            {
                let mut stmt = conn.prepare_cached(
                    r#"
                    INSERT INTO quick_entries (path, parent_dir, name, name_lower, ext, is_dir, size, mtime)
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                    ON CONFLICT(path) DO UPDATE SET
                        parent_dir = excluded.parent_dir,
                        name = excluded.name,
                        name_lower = excluded.name_lower,
                        ext = excluded.ext,
                        is_dir = excluded.is_dir,
                        size = excluded.size,
                        mtime = excluded.mtime
                    "#,
                )?;
                for (item, norm_item) in chunk {
                    let is_dir_flag = if item.is_dir { 1 } else { 0 };
                    let sz = if item.is_dir { 0 } else { item.size as i64 };
                    let _ = stmt.execute(params![
                        norm_item,
                        norm_dir,
                        item.name,
                        item.name.to_lowercase(),
                        item.ext,
                        is_dir_flag,
                        sz,
                        item.mtime
                    ]);
                }
            }
            conn.execute_batch("COMMIT;")?;
        }

        {
            let conn = writer_conn
                .lock()
                .map_err(|_| anyhow::anyhow!("quick_conn lock poisoned"))?;
            let now_ms = chrono::Utc::now().timestamp_millis();
            let _ = conn.execute(
                "INSERT INTO quick_dirs (dir_path, mtime, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT(dir_path) DO UPDATE SET mtime = excluded.mtime, updated_at = excluded.updated_at",
                params![norm_dir, dir_mtime, now_ms],
            );
        }

        Ok((upserted_cnt, deleted_cnt))
    }

    /// 完整增量对账（零常驻监听模式）：
    /// 1. 清理磁盘上已删除或被移出扫描范围的目录树；
    /// 2. 遍历所有扫描根目录，依据 `quick_dirs.mtime` 跳过未变更目录，对变更目录执行双向差集（删除已删文件 + 入库新增/修改文件）。
    pub fn reconcile(
        writer_conn: &Arc<Mutex<Connection>>,
        cfg: &QuickIndexConfig,
        roots: &[PathBuf],
        on_yield: Option<&dyn Fn()>,
    ) -> Result<QuickReconcileSummary> {
        Self::reconcile_with_progress(writer_conn, cfg, roots, on_yield, None)
    }

    pub fn reconcile_with_progress(
        writer_conn: &Arc<Mutex<Connection>>,
        cfg: &QuickIndexConfig,
        roots: &[PathBuf],
        on_yield: Option<&dyn Fn()>,
        on_progress: Option<&dyn Fn(usize, usize)>,
    ) -> Result<QuickReconcileSummary> {
        let mut summary = QuickReconcileSummary::default();
        if !cfg.enabled || roots.is_empty() {
            if let Ok(guard) = writer_conn.lock() {
                let _ = Self::clear_all(&guard);
            }
            return Ok(summary);
        }

        let root_cmps: Vec<String> = roots
            .iter()
            .map(|r| Self::normalize_compare_str(&r.to_string_lossy()))
            .collect();
        let exclude_cmps: Vec<String> = cfg
            .exclude_dirs
            .iter()
            .map(|d| Self::normalize_compare_str(d))
            .filter(|s| !s.is_empty())
            .collect();

        // Step 1: 短锁读出已知目录，锁外检验磁盘是否存在或被移出范围，批量级联清理
        let known_dirs: HashMap<String, i64> = {
            let guard = writer_conn.lock().map_err(|_| anyhow::anyhow!("quick_conn lock poisoned"))?;
            let mut stmt = guard.prepare("SELECT dir_path, mtime FROM quick_dirs")?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
            rows.flatten().collect()
        };

        let mut stale_trees: Vec<String> = Vec::new();
        for (idx, dir_str) in known_dirs.keys().enumerate() {
            if idx % 200 == 0 {
                if let Some(y) = on_yield {
                    y();
                }
            }
            let d_cmp = Self::normalize_compare_str(dir_str);
            let in_scope = root_cmps.iter().any(|rc| Self::is_under_root(&d_cmp, rc))
                && !Self::is_excluded_by_user(&d_cmp, &exclude_cmps);
            let hits_blacklist = Path::new(dir_str).components().any(|c| {
                let s = c.as_os_str().to_string_lossy();
                Self::is_quick_ignored_dir_name(&s)
            });
            if !in_scope || hits_blacklist || !Path::new(dir_str).exists() {
                stale_trees.push(dir_str.clone());
            }
        }

        // 只清理顶层失效目录即可（避免重复级联删子路径）
        stale_trees.sort_by_key(|s| s.len());
        let mut pruned_roots: Vec<String> = Vec::new();
        for candidate in stale_trees {
            let c_cmp = Self::normalize_compare_str(&candidate);
            if pruned_roots.iter().any(|p| Self::is_under_root(&c_cmp, p)) {
                continue;
            }
            pruned_roots.push(c_cmp);
            if let Some(y) = on_yield {
                y();
            }
            if let Ok(guard) = writer_conn.lock() {
                if let Ok(removed) = Self::remove_directory_tree(&guard, &candidate) {
                    summary.deleted_trees += 1;
                    summary.deleted_entries += removed;
                }
            }
        }

        // Step 2: BFS 广度优先扫描根目录（先系统盘白名单，再数据盘）
        let max_depth = cfg.max_depth.clamp(1, 24);
        let mut visited_dirs: HashSet<String> = HashSet::new();

        for root in roots {
            if !root.exists() || !root.is_dir() {
                continue;
            }
            let mut queue: VecDeque<(PathBuf, usize)> = VecDeque::new();
            queue.push_back((root.clone(), 0));

            while let Some((dir_path, depth)) = queue.pop_front() {
                if summary.scanned_dirs % 100 == 0 {
                    if let Some(y) = on_yield {
                        y();
                    }
                }
                let dir_str = dir_path.to_string_lossy().to_string();
                let dir_cmp = Self::normalize_compare_str(&dir_str);
                if !visited_dirs.insert(dir_cmp.clone()) {
                    if let Some(cb) = on_progress {
                        let known_total = summary.scanned_dirs + queue.len();
                        cb(summary.scanned_dirs, known_total.max(summary.scanned_dirs));
                    }
                    continue;
                }
                if Self::is_excluded_by_user(&dir_cmp, &exclude_cmps) {
                    if let Some(cb) = on_progress {
                        let known_total = summary.scanned_dirs + queue.len();
                        cb(summary.scanned_dirs, known_total.max(summary.scanned_dirs));
                    }
                    continue;
                }
                if depth > 0 {
                    if DirectoryScanner::is_ignored_path(&dir_path) {
                        if let Some(cb) = on_progress {
                            let known_total = summary.scanned_dirs + queue.len();
                            cb(summary.scanned_dirs, known_total.max(summary.scanned_dirs));
                        }
                        continue;
                    }
                    if let Some(name) = dir_path.file_name().and_then(|n| n.to_str()) {
                        if Self::is_quick_ignored_dir_name(name) {
                            if let Some(cb) = on_progress {
                                let known_total = summary.scanned_dirs + queue.len();
                                cb(summary.scanned_dirs, known_total.max(summary.scanned_dirs));
                            }
                            continue;
                        }
                    }
                    if Self::is_likely_app_directory(&dir_path) {
                        debug!("[QUICK_INDEX] Skipping app directory: {:?}", dir_path);
                        if let Some(cb) = on_progress {
                            let known_total = summary.scanned_dirs + queue.len();
                            cb(summary.scanned_dirs, known_total.max(summary.scanned_dirs));
                        }
                        continue;
                    }
                }

                let Ok(dir_meta) = std::fs::metadata(&dir_path) else {
                    continue;
                };
                let disk_mtime = Self::entry_mtime_ms(&dir_meta);
                let norm_dir = Self::normalize_path_str(&dir_str);
                let need_dir_sync = known_dirs.get(&norm_dir).copied() != Some(disk_mtime);

                let Ok(entries) = std::fs::read_dir(&dir_path) else {
                    continue;
                };

                summary.scanned_dirs += 1;
                let mut direct_inputs: Vec<QuickDirEntryInput> = Vec::new();
                let mut direct_file_count = 0usize;
                let mut name_samples: Vec<String> = Vec::with_capacity(MACHINE_DIR_SAMPLE_SIZE);
                let mut sample_checked = false;
                let mut bulk_aborted = false;

                for (entry_idx, entry) in entries.flatten().enumerate() {
                    if entry_idx > 0 && entry_idx % 500 == 0 {
                        if let Some(y) = on_yield {
                            y();
                        }
                    }
                    let p = entry.path();
                    let Ok(ft) = entry.file_type() else {
                        continue;
                    };
                    // 跳过符号链接/挂载点，防止循环遍历
                    if ft.is_symlink() {
                        continue;
                    }
                    let name = entry.file_name().to_string_lossy().to_string();
                    if name.is_empty() {
                        continue;
                    }
                    let p_cmp = Self::normalize_compare_str(&p.to_string_lossy());
                    if Self::is_excluded_by_user(&p_cmp, &exclude_cmps) {
                        continue;
                    }

                    if ft.is_dir() {
                        if DirectoryScanner::is_ignored_path(&p) || Self::is_quick_ignored_dir_name(&name) {
                            continue;
                        }
                        if depth < max_depth {
                            queue.push_back((p.clone(), depth + 1));
                        }
                        if need_dir_sync {
                            let mtime = entry
                                .metadata()
                                .map(|m| Self::entry_mtime_ms(&m))
                                .unwrap_or(0);
                            direct_inputs.push(QuickDirEntryInput {
                                path: p.to_string_lossy().to_string(),
                                name,
                                ext: String::new(),
                                is_dir: true,
                                size: 0,
                                mtime,
                            });
                        }
                    } else if ft.is_file() && need_dir_sync {
                        if DirectoryScanner::is_ignored_path(&p) || Self::is_quick_ignored_file(&p, &name) {
                            continue;
                        }
                        direct_file_count += 1;
                        if name_samples.len() < MACHINE_DIR_SAMPLE_SIZE {
                            name_samples.push(name.clone());
                        }
                        if !sample_checked && direct_file_count >= MACHINE_DIR_SAMPLE_TRIGGER {
                            sample_checked = true;
                            if Self::is_machine_generated_dir_sample(&name_samples) {
                                bulk_aborted = true;
                                info!(
                                    "[QUICK_INDEX] Skipping machine-generated hash/numeric directory (sampled {}): {:?}",
                                    name_samples.len(),
                                    dir_path
                                );
                                break;
                            }
                        }
                        if direct_file_count > MAX_FILES_PER_DIR {
                            bulk_aborted = true;
                            info!(
                                "[QUICK_INDEX] Skipping oversized directory (> {} files): {:?}",
                                MAX_FILES_PER_DIR, dir_path
                            );
                            break;
                        }
                        let Ok(meta) = entry.metadata() else {
                            continue;
                        };
                        let ext = p
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("")
                            .to_lowercase();
                        direct_inputs.push(QuickDirEntryInput {
                            path: p.to_string_lossy().to_string(),
                            name,
                            ext,
                            is_dir: false,
                            size: meta.len(),
                            mtime: Self::entry_mtime_ms(&meta),
                        });
                    }
                }

                if bulk_aborted {
                    // 仅保留直属子目录，自动清理此前误入库的该目录海量文件，并更新 mtime 避免下次重扫
                    direct_inputs.retain(|item| item.is_dir);
                }

                if need_dir_sync {
                    if let Ok((upserted, deleted)) = Self::sync_dir_entries_cooperative(
                        writer_conn,
                        &norm_dir,
                        &direct_inputs,
                        disk_mtime,
                        on_yield,
                    ) {
                        summary.indexed_or_updated += upserted;
                        summary.deleted_entries += deleted;
                    }
                }

                if let Some(cb) = on_progress {
                    let known_total = summary.scanned_dirs + queue.len();
                    cb(summary.scanned_dirs, known_total.max(summary.scanned_dirs));
                }
            }
        }

        if let Some(cb) = on_progress {
            cb(summary.scanned_dirs, summary.scanned_dirs);
        }

        if let Ok(guard) = writer_conn.lock() {
            let _ = guard.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            if summary.deleted_entries > 20_000 {
                info!(
                    "[QUICK_INDEX] Compacting database after cleaning {} stale entries...",
                    summary.deleted_entries
                );
                let _ = guard.execute_batch("VACUUM;");
            }
            let _ = guard.execute_batch("PRAGMA shrink_memory;");
        }

        if summary.indexed_or_updated > 0 || summary.deleted_entries > 0 {
            info!(
                "[QUICK_INDEX] Reconcile finished: {} dirs scanned, {} upserted, {} deleted ({} stale trees)",
                summary.scanned_dirs,
                summary.indexed_or_updated,
                summary.deleted_entries,
                summary.deleted_trees
            );
        }
        Ok(summary)
    }

    /// 多词 AND 极速检索（>=3 字符走 FTS5 trigram 倒排索引，1~2 字符短词降级窄表 LIKE）
    pub fn search(
        reader_conn: &Connection,
        query: &str,
        directory: Option<&str>,
        limit: usize,
    ) -> Result<Vec<QuickSearchHit>> {
        let tokens: Vec<String> = query
            .split_whitespace()
            .map(|t| t.trim().to_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        if tokens.is_empty() {
            return Ok(Vec::new());
        }

        let norm_dir = directory
            .map(|d| Self::normalize_path_str(d))
            .map(|d| d.trim_end_matches(['\\', '/']).to_string())
            .filter(|d| !d.is_empty());

        let trigram_tokens: Vec<&String> = tokens
            .iter()
            .filter(|t| t.chars().count() >= 3)
            .collect();

        let mut sql = String::new();
        let mut params_vec: Vec<rusqlite::types::Value> = Vec::new();

        if !trigram_tokens.is_empty() {
            let fts_expr = trigram_tokens
                .iter()
                .map(|t| format!("\"{}\"", t.replace('"', "")))
                .collect::<Vec<_>>()
                .join(" AND ");
            sql.push_str(
                "SELECT q.path, q.parent_dir, q.name, q.ext, q.is_dir, q.size, q.mtime \
                 FROM quick_entries_fts f \
                 JOIN quick_entries q ON q.id = f.rowid \
                 WHERE quick_entries_fts MATCH ?1",
            );
            params_vec.push(rusqlite::types::Value::Text(fts_expr));

            for t in tokens.iter().filter(|t| t.chars().count() < 3) {
                let idx = params_vec.len() + 1;
                sql.push_str(&format!(" AND q.name_lower LIKE ?{}", idx));
                params_vec.push(rusqlite::types::Value::Text(format!("%{}%", Self::escape_like(t))));
            }
        } else {
            sql.push_str(
                "SELECT q.path, q.parent_dir, q.name, q.ext, q.is_dir, q.size, q.mtime \
                 FROM quick_entries q WHERE 1=1",
            );
            for t in &tokens {
                let idx = params_vec.len() + 1;
                sql.push_str(&format!(" AND q.name_lower LIKE ?{} ESCAPE '\\'", idx));
                params_vec.push(rusqlite::types::Value::Text(format!("%{}%", Self::escape_like(t))));
            }
        }

        if let Some(ref dir) = norm_dir {
            let idx1 = params_vec.len() + 1;
            let idx2 = params_vec.len() + 2;
            sql.push_str(&format!(
                " AND (q.path LIKE ?{} OR q.path = ?{})",
                idx1, idx2
            ));
            params_vec.push(rusqlite::types::Value::Text(format!("{}\\%", dir)));
            params_vec.push(rusqlite::types::Value::Text(dir.clone()));
        }

        let first_tok = &tokens[0];
        let prefix_idx = params_vec.len() + 1;
        params_vec.push(rusqlite::types::Value::Text(format!(
            "{}%",
            Self::escape_like(first_tok)
        )));
        let limit_idx = params_vec.len() + 1;
        params_vec.push(rusqlite::types::Value::Integer(limit.clamp(1, 500) as i64));

        sql.push_str(&format!(
            " ORDER BY CASE WHEN q.name_lower LIKE ?{} ESCAPE '\\' THEN 0 ELSE 1 END ASC, q.mtime DESC LIMIT ?{}",
            prefix_idx, limit_idx
        ));

        let mut stmt = reader_conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(params_vec.iter()), |r| {
            let path: String = r.get(0)?;
            let parent_dir: String = r.get(1)?;
            let name: String = r.get(2)?;
            let ext: String = r.get(3)?;
            let is_dir: i64 = r.get(4)?;
            let size: i64 = r.get(5)?;
            let mtime: i64 = r.get(6)?;
            let is_prefix = name.to_lowercase().starts_with(first_tok.as_str());
            let score = if is_prefix { 0.85 } else { 0.72 };
            Ok(QuickSearchHit {
                path,
                parent_dir,
                name,
                ext,
                is_dir: is_dir == 1,
                size: size.max(0) as u64,
                mtime,
                score,
            })
        })?;

        Ok(rows.flatten().collect())
    }

    fn escape_like(s: &str) -> String {
        s.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_trigram_and_short_token_search_and_delete_reconcile() -> Result<()> {
        let test_dir = std::env::temp_dir().join(format!("lanmesh_quick_test_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&test_dir)?;
        let root = test_dir.join("MyDocs");
        let app_dir = root.join("SomeApp");
        let work_dir = root.join("Work2026");
        fs::create_dir_all(&app_dir)?;
        fs::create_dir_all(&work_dir)?;

        // 构造程序目录特征（含 uninstall.exe 与多个 dll），应被整目录跳过
        fs::write(app_dir.join("uninstall.exe"), b"")?;
        for i in 0..6 {
            fs::write(app_dir.join(format!("mod_{}.dll", i)), b"")?;
        }
        fs::write(app_dir.join("app_readme.txt"), b"should skip")?;

        // 构造正常用户文件
        let target_pdf = work_dir.join("2026项目合同方案.pdf");
        let target_txt = work_dir.join("备忘录.txt");
        fs::write(&target_pdf, b"hello")?;
        fs::write(&target_txt, b"note")?;

        let db_path = test_dir.join(QUICK_INDEX_DB_NAME);
        let conn = Arc::new(Mutex::new(QuickIndexDb::open_writer(&db_path)?));
        let cfg = QuickIndexConfig {
            enabled: true,
            ..Default::default()
        };

        let sum1 = QuickIndexDb::reconcile(&conn, &cfg, &[root.clone()], None)?;
        assert!(sum1.indexed_or_updated >= 2);

        {
            let reader = QuickIndexDb::open_reader(&db_path)?;
            // 1) >=3 字符 trigram 多词 AND 搜索
            let hits = QuickIndexDb::search(&reader, "2026 合同 pdf", None, 20)?;
            assert_eq!(hits.len(), 1);
            assert!(hits[0].name.contains("2026项目合同方案.pdf"));

            // 2) 1~2 字符短词搜索
            let short_hits = QuickIndexDb::search(&reader, "合同", None, 20)?;
            assert_eq!(short_hits.len(), 1);

            // 3) 程序目录内部文件不应入库
            let app_hits = QuickIndexDb::search(&reader, "app_readme", None, 20)?;
            assert!(app_hits.is_empty());
        }

        // 4) 删除单文件后再次对账，应同步从 quick_entries 与 FTS5 清理
        fs::remove_file(&target_pdf)?;
        // 确保目录 mtime 更新（部分文件系统精度为秒，略微等待或写个新文件触发）
        std::thread::sleep(Duration::from_millis(50));
        let _sum2 = QuickIndexDb::reconcile(&conn, &cfg, &[root.clone()], None)?;
        {
            let reader = QuickIndexDb::open_reader(&db_path)?;
            let hits_after = QuickIndexDb::search(&reader, "2026项目合同方案", None, 20)?;
            assert!(hits_after.is_empty(), "deleted file must be removed from FTS5 index");
        }

        // 5) 删除整目录后再次对账，级联清理目录树
        fs::remove_dir_all(&work_dir)?;
        let _sum3 = QuickIndexDb::reconcile(&conn, &cfg, &[root.clone()], None)?;
        {
            let reader = QuickIndexDb::open_reader(&db_path)?;
            let memo_hits = QuickIndexDb::search(&reader, "备忘录", None, 20)?;
            assert!(memo_hits.is_empty(), "deleted directory tree must be cleaned");
        }

        let _ = fs::remove_dir_all(&test_dir);
        Ok(())
    }

    #[test]
    fn test_machine_dir_sampling_vs_natural_large_dir() -> Result<()> {
        let test_dir = std::env::temp_dir().join(format!("lanmesh_quick_bulk_{}", uuid::Uuid::new_v4()));
        let root = test_dir.join("Data");
        let hash_dir = root.join("MachineHashAudio");
        let natural_dir = root.join("NaturalBooks400");
        fs::create_dir_all(&hash_dir)?;
        fs::create_dir_all(&natural_dir)?;

        // 1) 350 个 MD5+后缀 机器命名文件 -> 应被 300 抽样熔断跳过
        for i in 0..350 {
            fs::write(
                hash_dir.join(format!("{:032x}_uk.mp3", 0x0000939267df8bd4abb2166bbdf7b154u128 + i as u128)),
                b"",
            )?;
        }
        // 2) 400 个正常中文/自然语言命名文件（超过 300 但非机器命名）-> 应全部放行入库
        for i in 0..400 {
            fs::write(natural_dir.join(format!("第{}章_学习资料.pdf", i)), b"")?;
        }

        let db_path = test_dir.join(QUICK_INDEX_DB_NAME);
        let conn = Arc::new(Mutex::new(QuickIndexDb::open_writer(&db_path)?));
        let cfg = QuickIndexConfig {
            enabled: true,
            ..Default::default()
        };

        QuickIndexDb::reconcile(&conn, &cfg, &[root], None)?;

        let reader = QuickIndexDb::open_reader(&db_path)?;
        let hash_file_hits = QuickIndexDb::search(&reader, "_uk.mp3", None, 20)?;
        assert!(hash_file_hits.is_empty(), "machine hash directory files should be skipped");

        let hash_dir_hits = QuickIndexDb::search(&reader, "MachineHashAudio", None, 20)?;
        assert_eq!(hash_dir_hits.len(), 1);
        assert!(hash_dir_hits[0].is_dir);

        let natural_hits = QuickIndexDb::search(&reader, "第399章 学习资料", None, 20)?;
        assert_eq!(natural_hits.len(), 1, "natural large directory must be fully indexed");

        let _ = fs::remove_dir_all(&test_dir);
        Ok(())
    }

    #[test]
    fn test_default_disabled_and_manual_drives() {
        let default_cfg = QuickIndexConfig::default();
        assert!(!default_cfg.enabled);
        assert!(QuickIndexDb::resolve_scan_roots(&default_cfg).is_empty());

        let manual_cfg = QuickIndexConfig {
            enabled: true,
            system_whitelist: Vec::new(),
            included_drives: Vec::new(),
            ..Default::default()
        };
        assert!(
            QuickIndexDb::resolve_scan_roots(&manual_cfg).is_empty(),
            "empty included_drives should not auto-include fixed data drives"
        );
    }
}
