use anyhow::Result;
use crate::music::MusicEnrichTask;
use mesh_protocol::rest::{PhotoGeoPointDto, SearchResultItem, TransferRecordDto};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// 安全获取数据库连接互斥锁：若锁因其他线程 panic 而中毒，自动清除中毒标记并回滚未提交事务，防止级联雪崩
pub fn lock_conn_safe(mutex: &std::sync::Mutex<Connection>) -> std::sync::MutexGuard<'_, Connection> {
    let guard = match mutex.lock() {
        Ok(g) => g,
        Err(poisoned) => {
            tracing::warn!("Database connection mutex was poisoned; recovering and clearing poison flag");
            mutex.clear_poison();
            poisoned.into_inner()
        }
    };
    if !guard.is_autocommit() {
        tracing::warn!("Database connection was stuck in an uncommitted transaction; rolling back to restore clean state");
        let _ = guard.execute_batch("ROLLBACK;");
    }
    guard
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FavoriteTrackRecord {
    pub id: String,
    pub file_path: String,
    #[serde(default)]
    pub file_hash: String,
    pub file_name: String,
    #[serde(default)]
    pub file_size: u64,
    #[serde(default)]
    pub mime_type: String,
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub device_mac: String,
    #[serde(default)]
    pub device_name: String,
    #[serde(default)]
    pub device_ip: String,
    #[serde(default)]
    pub device_port: u16,
    #[serde(default)]
    pub device_endpoint: String,
    #[serde(default)]
    pub is_local: bool,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    pub thumbnail_url: Option<String>,
    pub associated_lrc: Option<String>,
    #[serde(default)]
    pub has_lyrics: bool,
    #[serde(default)]
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredMediaDirRecord {
    pub id: String,
    pub dir_path: String,
    pub dir_name: String,
    #[serde(default)]
    pub media_type: String,
    #[serde(default)]
    pub device_id: String,
    #[serde(default)]
    pub device_mac: String,
    #[serde(default)]
    pub device_name: String,
    #[serde(default)]
    pub device_ip: String,
    #[serde(default)]
    pub device_port: u16,
    #[serde(default)]
    pub device_endpoint: String,
    #[serde(default)]
    pub is_local: bool,
    #[serde(default)]
    pub item_count: u64,
    pub cover_url: Option<String>,
    #[serde(default)]
    pub is_excluded: bool,
    #[serde(default)]
    pub updated_at: i64,
    #[serde(default)]
    pub mount_id: Option<String>,
    #[serde(default)]
    pub is_movie: bool,
}

pub struct MeshDatabase;

impl MeshDatabase {
    pub const CORE_DB_NAME: &'static str = "lanmesh_core.db";
    pub const CONTENT_DB_NAME: &'static str = "lanmesh_content.db";
    pub const LEGACY_DB_NAME: &'static str = "mesh.sqlite";

    pub fn apply_pragmas(conn: &Connection) -> Result<()> {
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        let _ = conn.pragma_update(None, "synchronous", "NORMAL");
        let _ = conn.pragma_update(None, "busy_timeout", 5000);
        let _ = conn.pragma_update(None, "cache_size", -64000);
        let _ = conn.pragma_update(None, "temp_store", "MEMORY");
        let _ = conn.pragma_update(None, "mmap_size", 268435456);
        Ok(())
    }

    pub fn apply_read_pragmas(conn: &Connection) -> Result<()> {
        let _ = conn.pragma_update(None, "busy_timeout", 5000);
        let _ = conn.pragma_update(None, "cache_size", -64000);
        let _ = conn.pragma_update(None, "mmap_size", 268435456);
        Ok(())
    }

    /// 打开核心运行控制数据库（lanmesh_core.db）
    pub fn open_core<P: AsRef<Path>>(path: P) -> Result<Connection> {
        let conn = Connection::open(path)?;
        Self::apply_pragmas(&conn)?;
        Self::init_core(&conn)?;
        Ok(conn)
    }

    /// 打开核心运行控制数据库的并发只读连接 (WAL)
    pub fn open_core_reader<P: AsRef<Path>>(path: P) -> Result<Connection> {
        let conn = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        Self::apply_read_pragmas(&conn)?;
        Ok(conn)
    }

    /// 打开内容与 AI 资产数据库（lanmesh_content.db）
    pub fn open_content<P: AsRef<Path>>(path: P) -> Result<Connection> {
        let conn = Connection::open(path)?;
        Self::apply_pragmas(&conn)?;
        Self::init_content(&conn)?;
        Ok(conn)
    }

    /// 打开内容与 AI 资产数据库的并发只读连接 (WAL)
    pub fn open_content_reader<P: AsRef<Path>>(path: P) -> Result<Connection> {
        let conn = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        Self::apply_read_pragmas(&conn)?;
        Ok(conn)
    }

    /// 自动检测旧版单库 mesh.sqlite 并执行无损双库拆分迁移
    pub fn migrate_legacy_db_if_needed<P: AsRef<Path>>(data_dir: P) -> Result<()> {
        let data_dir = data_dir.as_ref();
        let legacy_db_path = data_dir.join(Self::LEGACY_DB_NAME);
        let core_db_path = data_dir.join(Self::CORE_DB_NAME);
        let content_db_path = data_dir.join(Self::CONTENT_DB_NAME);

        if legacy_db_path.exists() && !core_db_path.exists() {
            tracing::info!(
                "[DB_MIGRATION] 检测到旧单库 {:?}，自动无损迁移至双库架构 ({} + {})...",
                legacy_db_path,
                Self::CORE_DB_NAME,
                Self::CONTENT_DB_NAME
            );

            // 1. 初始化全新的核心库
            let _ = Self::open_core(&core_db_path)?;

            // 2. 连接旧库执行 WAL checkpoint 并跨库复制核心表
            {
                if let Ok(legacy_conn) = Connection::open(&legacy_db_path) {
                    let _ = Self::apply_pragmas(&legacy_conn);
                    let _ = legacy_conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");

                    let attach_sql = format!(
                        "ATTACH DATABASE '{}' AS target_core;",
                        core_db_path.to_string_lossy().replace('\\', "/")
                    );
                    if let Err(e) = legacy_conn.execute_batch(&attach_sql) {
                        tracing::warn!("[DB_MIGRATION] ATTACH 核心库失败: {}, 尝试直接启动", e);
                    } else {
                        let copy_tables = [
                            "kv_settings",
                            "shared_dirs",
                            "peers",
                            "peer_remarks",
                            "theme_configs",
                            "transfer_history",
                            "storage_mounts",
                            "ai_providers",
                            "ai_slot_bindings",
                            "mesh_offline_tasks",
                        ];
                        for table in &copy_tables {
                            let exists: bool = legacy_conn
                                .query_row(
                                    "SELECT count(*) FROM sqlite_master WHERE type='table' AND name = ?1",
                                    rusqlite::params![table],
                                    |r| r.get::<_, i64>(0),
                                )
                                .map(|cnt| cnt > 0)
                                .unwrap_or(false);

                            if exists {
                                let copy_sql = format!(
                                    "INSERT OR IGNORE INTO target_core.{} SELECT * FROM main.{};",
                                    table, table
                                );
                                if let Err(err) = legacy_conn.execute_batch(&copy_sql) {
                                    tracing::warn!("[DB_MIGRATION] 迁移表 {} 提示: {}", table, err);
                                } else {
                                    tracing::info!("[DB_MIGRATION] 表 {} 已成功复制到核心库", table);
                                }
                            }
                        }
                        let _ = legacy_conn.execute_batch("DETACH DATABASE target_core;");
                    }
                }
            } // legacy_conn closed here

            // 3. 将原 mesh.sqlite 直接重命名为 lanmesh_content.db（文件索引、FTS5、缩略图等 100% 原样保留）
            if !content_db_path.exists() {
                if let Err(e) = std::fs::rename(&legacy_db_path, &content_db_path) {
                    tracing::error!("[DB_MIGRATION] 重命名旧库至内容库失败: {}", e);
                } else {
                    let legacy_wal = data_dir.join(format!("{}-wal", Self::LEGACY_DB_NAME));
                    let content_wal = data_dir.join(format!("{}-wal", Self::CONTENT_DB_NAME));
                    if legacy_wal.exists() {
                        let _ = std::fs::rename(&legacy_wal, &content_wal);
                    }
                    let legacy_shm = data_dir.join(format!("{}-shm", Self::LEGACY_DB_NAME));
                    let content_shm = data_dir.join(format!("{}-shm", Self::CONTENT_DB_NAME));
                    if legacy_shm.exists() {
                        let _ = std::fs::rename(&legacy_shm, &content_shm);
                    }
                    tracing::info!("[DB_MIGRATION] 旧库已成功无损重命名为内容资产库 {:?}", content_db_path);
                }
            }

            // 4. 打开内容库确保表结构一致性
            let _ = Self::open_content(&content_db_path)?;

            tracing::info!("[DB_MIGRATION] ★ 双库物理架构自动无损迁移全部完成！");
        }

        Ok(())
    }

    pub fn open<P: AsRef<Path>>(path: P) -> Result<Connection> {
        let conn = Connection::open(path)?;
        Self::init(&conn)?;
        Ok(conn)
    }

    /// 为高频并发读操作（如 API 目录浏览、搜索、分页读取）打开专属只读连接
    /// 在 SQLite WAL 模式下，读连接与写连接完全互不阻塞，实现 0 毫秒锁竞争的真正并发
    pub fn open_reader<P: AsRef<Path>>(path: P) -> Result<Connection> {
        let conn = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        Self::apply_read_pragmas(&conn)?;
        Ok(conn)
    }

    pub fn open_in_memory() -> Result<Connection> {
        let conn = Connection::open_in_memory()?;
        Self::init(&conn)?;
        Ok(conn)
    }

    /// 初始化核心运行控制库结构
    pub fn init_core(conn: &Connection) -> Result<()> {
        Self::apply_pragmas(conn)?;
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS shared_dirs (
                path TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                watch INTEGER NOT NULL DEFAULT 1,
                is_shared INTEGER NOT NULL DEFAULT 1,
                is_writable INTEGER NOT NULL DEFAULT 1,
                write_mode TEXT NOT NULL DEFAULT 'all',
                allowed_macs TEXT NOT NULL DEFAULT '[]'
            );

            CREATE TABLE IF NOT EXISTS peers (
                mac_address TEXT NOT NULL,
                node_id TEXT NOT NULL,
                name TEXT NOT NULL,
                ip TEXT NOT NULL,
                port INTEGER NOT NULL,
                os TEXT NOT NULL,
                capabilities_json TEXT,
                candidate_ips_json TEXT DEFAULT '[]',
                last_seen_at INTEGER NOT NULL,
                PRIMARY KEY (mac_address, node_id)
            );

            CREATE TABLE IF NOT EXISTS kv_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS theme_configs (
                theme_id TEXT PRIMARY KEY,
                config_json TEXT NOT NULL DEFAULT '{}',
                is_active INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_theme_configs_active ON theme_configs (is_active);

            CREATE TABLE IF NOT EXISTS peer_remarks (
                peer_id TEXT PRIMARY KEY,
                remark TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS transfer_history (
                id TEXT PRIMARY KEY,
                direction TEXT NOT NULL,
                peer_id TEXT,
                peer_name TEXT NOT NULL,
                peer_ip TEXT,
                file_name TEXT NOT NULL,
                file_size INTEGER NOT NULL,
                local_path TEXT NOT NULL,
                status TEXT NOT NULL,
                error_msg TEXT,
                created_at INTEGER NOT NULL,
                completed_at INTEGER
            );
            CREATE INDEX IF NOT EXISTS idx_transfer_created ON transfer_history (created_at DESC);
            "#,
        )?;

        let _ = conn.execute("ALTER TABLE peers ADD COLUMN candidate_ips_json TEXT DEFAULT '[]'", []);
        let _ = conn.execute("ALTER TABLE shared_dirs ADD COLUMN is_shared INTEGER NOT NULL DEFAULT 1", []);
        let _ = conn.execute("ALTER TABLE shared_dirs ADD COLUMN is_writable INTEGER NOT NULL DEFAULT 1", []);
        let _ = conn.execute("ALTER TABLE shared_dirs ADD COLUMN write_mode TEXT NOT NULL DEFAULT 'all'", []);
        let _ = conn.execute("ALTER TABLE shared_dirs ADD COLUMN allowed_macs TEXT NOT NULL DEFAULT '[]'", []);
        let _ = conn.execute("ALTER TABLE shared_dirs ADD COLUMN filter_config TEXT NOT NULL DEFAULT '{}'", []);

        let _ = conn.execute("ALTER TABLE transfer_history ADD COLUMN group_id TEXT;", []);
        let _ = conn.execute("ALTER TABLE transfer_history ADD COLUMN item_type TEXT DEFAULT 'file';", []);
        let _ = conn.execute("ALTER TABLE transfer_history ADD COLUMN text_content TEXT;", []);
        let _ = conn.execute("CREATE INDEX IF NOT EXISTS idx_transfer_group ON transfer_history (group_id);", []);

        Self::init_ai_tables(conn)?;
        Self::init_storage_mount_tables(conn)?;
        Self::init_compute_tables(conn)?;

        Ok(())
    }

    /// 初始化内容与 AI 资产库结构
    pub fn init_content(conn: &Connection) -> Result<()> {
        Self::apply_pragmas(conn)?;
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS kv_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS files (
                file_path TEXT PRIMARY KEY,
                file_hash TEXT NOT NULL,
                file_name TEXT NOT NULL,
                file_size INTEGER NOT NULL,
                mime_type TEXT NOT NULL,
                modified_at INTEGER NOT NULL,
                indexed_at INTEGER NOT NULL,
                thumbnail_file TEXT
            );

            CREATE INDEX IF NOT EXISTS idx_files_path ON files(file_path);
            CREATE INDEX IF NOT EXISTS idx_files_hash ON files(file_hash);
            CREATE INDEX IF NOT EXISTS idx_files_modified ON files(modified_at);

            CREATE VIRTUAL TABLE IF NOT EXISTS files_fts USING fts5(
                file_hash UNINDEXED,
                file_name,
                file_path,
                tokenize = 'unicode61'
            );
            "#,
        )?;

        let _ = conn.execute("ALTER TABLE files ADD COLUMN thumbnail_file TEXT;", []);
        let _ = conn.execute("CREATE INDEX IF NOT EXISTS idx_files_thumb ON files(thumbnail_file);", []);
        let _ = conn.execute("CREATE INDEX IF NOT EXISTS idx_files_hash ON files(file_hash);", []);

        let is_hash_pk: bool = conn
            .query_row(
                "SELECT pk FROM pragma_table_info('files') WHERE name = 'file_hash'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|pk| pk > 0)
            .unwrap_or(false);

        if is_hash_pk {
            let _ = conn.execute_batch(
                r#"
                BEGIN IMMEDIATE;
                CREATE TABLE files_new (
                    file_path TEXT PRIMARY KEY,
                    file_hash TEXT NOT NULL,
                    file_name TEXT NOT NULL,
                    file_size INTEGER NOT NULL,
                    mime_type TEXT NOT NULL,
                    modified_at INTEGER NOT NULL,
                    indexed_at INTEGER NOT NULL,
                    thumbnail_file TEXT
                );
                INSERT OR IGNORE INTO files_new (file_path, file_hash, file_name, file_size, mime_type, modified_at, indexed_at, thumbnail_file)
                SELECT file_path, file_hash, file_name, file_size, mime_type, modified_at, indexed_at,
                       CASE WHEN thumbnail_file = 'FAILED' THEN NULL ELSE thumbnail_file END
                FROM files
                WHERE file_path NOT LIKE '%\thumbnails\%'
                  AND file_path NOT LIKE '%$RECYCLE.BIN%'
                  AND file_path NOT LIKE '%\System Volume Information\%';
                DROP TABLE files;
                ALTER TABLE files_new RENAME TO files;
                CREATE INDEX IF NOT EXISTS idx_files_path ON files(file_path);
                CREATE INDEX IF NOT EXISTS idx_files_hash ON files(file_hash);
                CREATE INDEX IF NOT EXISTS idx_files_modified ON files(modified_at);
                CREATE INDEX IF NOT EXISTS idx_files_thumb ON files(thumbnail_file);
                COMMIT;
                "#,
            );
        } else if Self::get_setting(conn, "db_cleaned_v2").ok().flatten().as_deref() != Some("1") {
            let _ = conn.execute(
                "DELETE FROM files WHERE file_path LIKE '%\\thumbnails\\%' OR file_path LIKE '%$RECYCLE.BIN%' OR file_path LIKE '%\\System Volume Information\\%'",
                [],
            );
            let _ = conn.execute(
                "UPDATE files SET mime_type = 'text/plain', thumbnail_file = 'none' WHERE mime_type = 'video/mp2t' AND file_size < 10485760",
                [],
            );
            let _ = Self::set_setting(conn, "db_cleaned_v2", "1");
        }

        if Self::get_setting(conn, "db_cleaned_v3").ok().flatten().as_deref() != Some("1") {
            // 彻底清理历史误判为 video/mp2t 的代码文件（.ts, .d.ts, .tsx 等）
            let _ = conn.execute(
                "UPDATE files SET mime_type = 'application/typescript', thumbnail_file = 'none' 
                 WHERE mime_type = 'video/mp2t' AND (file_name LIKE '%.ts' OR file_name LIKE '%.d.ts' OR file_name LIKE '%.tsx')",
                [],
            );
            // 视频解读失败让其回归：此前被标记为视频但截帧/解析失败（thumbnail_file = 'FAILED'）的文件，若小于 5MB 或文本，回归普通文件
            let _ = conn.execute(
                "UPDATE files SET mime_type = 'text/plain', thumbnail_file = 'none' 
                 WHERE mime_type LIKE 'video/%' AND thumbnail_file = 'FAILED' AND file_size < 5242880",
                [],
            );
            let _ = conn.execute(
                "UPDATE files SET mime_type = 'application/octet-stream', thumbnail_file = 'none' 
                 WHERE mime_type LIKE 'video/%' AND thumbnail_file = 'FAILED'",
                [],
            );
            // 清理因代码文件误判而被自动登记进 discovered_media_dirs 的目录（如 src / apps 目录）
            let _ = conn.execute(
                "DELETE FROM discovered_media_dirs WHERE media_type = 'video' AND (dir_path LIKE '%\\src' OR dir_path LIKE '%/src' OR dir_path LIKE '%\\apps\\%' OR dir_path LIKE '%/apps/%')",
                [],
            );
            let _ = Self::set_setting(conn, "db_cleaned_v3", "1");
        }

        let _ = conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_files_media_all ON files(mime_type) WHERE mime_type LIKE 'image/%' OR mime_type LIKE 'video/%'",
            [],
        );
        let _ = conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_files_media_pending ON files(modified_at DESC) WHERE (mime_type LIKE 'image/%' OR mime_type LIKE 'video/%') AND (thumbnail_file IS NULL OR thumbnail_file = '')",
            [],
        );

        let _ = conn.execute("ALTER TABLE files ADD COLUMN parent_dir TEXT NOT NULL DEFAULT '';", []);
        let _ = conn.execute("ALTER TABLE files ADD COLUMN image_width INTEGER;", []);
        let _ = conn.execute("ALTER TABLE files ADD COLUMN image_height INTEGER;", []);
        let _ = conn.execute("CREATE INDEX IF NOT EXISTS idx_files_parent_dir ON files(parent_dir);", []);
        let _ = conn.execute("CREATE INDEX IF NOT EXISTS idx_files_parent_modified ON files(parent_dir, modified_at DESC);", []);

        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS directories (
                dir_path       TEXT PRIMARY KEY,
                parent_dir     TEXT NOT NULL DEFAULT '',
                dir_mtime      INTEGER NOT NULL,
                last_synced_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_directories_parent ON directories(parent_dir);

            CREATE TABLE IF NOT EXISTS file_ai_metadata (
                file_hash      TEXT PRIMARY KEY,
                summary        TEXT,
                ocr_text       TEXT,
                tags_json      TEXT DEFAULT '[]',
                embedding_blob BLOB,
                model_name     TEXT,
                updated_at     INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS orphan_hashes (
                file_hash   TEXT PRIMARY KEY,
                orphaned_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS music_enrich_tasks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                file_path TEXT NOT NULL UNIQUE,
                file_hash TEXT NOT NULL,
                file_name TEXT NOT NULL,
                artist TEXT NOT NULL DEFAULT '',
                title TEXT NOT NULL DEFAULT '',
                needs_cover INTEGER NOT NULL DEFAULT 1,
                needs_lyrics INTEGER NOT NULL DEFAULT 1,
                priority INTEGER NOT NULL DEFAULT 0,
                status TEXT NOT NULL DEFAULT 'pending',
                retry_count INTEGER NOT NULL DEFAULT 0,
                last_error TEXT,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_music_enrich_status_priority 
            ON music_enrich_tasks(status, priority DESC, id ASC);
            CREATE INDEX IF NOT EXISTS idx_music_enrich_file_hash 
            ON music_enrich_tasks(file_hash);

            CREATE TABLE IF NOT EXISTS favorite_tracks (
                id TEXT PRIMARY KEY,
                file_path TEXT NOT NULL,
                file_hash TEXT NOT NULL DEFAULT '',
                file_name TEXT NOT NULL,
                file_size INTEGER NOT NULL DEFAULT 0,
                mime_type TEXT NOT NULL DEFAULT 'audio/mpeg',
                device_id TEXT NOT NULL DEFAULT 'local',
                device_mac TEXT NOT NULL DEFAULT '',
                device_name TEXT NOT NULL DEFAULT '本机存储',
                device_ip TEXT NOT NULL DEFAULT '127.0.0.1',
                device_port INTEGER NOT NULL DEFAULT 4545,
                device_endpoint TEXT NOT NULL DEFAULT '',
                is_local INTEGER NOT NULL DEFAULT 1,
                title TEXT NOT NULL DEFAULT '',
                artist TEXT NOT NULL DEFAULT '',
                album TEXT NOT NULL DEFAULT '',
                thumbnail_url TEXT,
                associated_lrc TEXT,
                has_lyrics INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_favorite_tracks_created ON favorite_tracks(created_at DESC);

            CREATE TABLE IF NOT EXISTS discovered_media_dirs (
                id TEXT PRIMARY KEY,
                dir_path TEXT NOT NULL,
                dir_name TEXT NOT NULL,
                media_type TEXT NOT NULL DEFAULT 'music',
                device_id TEXT NOT NULL DEFAULT 'local',
                device_mac TEXT NOT NULL DEFAULT '',
                device_name TEXT NOT NULL DEFAULT '本机存储',
                device_ip TEXT NOT NULL DEFAULT '127.0.0.1',
                device_port INTEGER NOT NULL DEFAULT 4545,
                device_endpoint TEXT NOT NULL DEFAULT '',
                is_local INTEGER NOT NULL DEFAULT 1,
                item_count INTEGER NOT NULL DEFAULT 0,
                cover_url TEXT,
                is_excluded INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL,
                mount_id TEXT,
                is_movie INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_discovered_media_type ON discovered_media_dirs(media_type, updated_at DESC);
            CREATE INDEX IF NOT EXISTS idx_discovered_media_dir_path ON discovered_media_dirs(dir_path);

            CREATE TABLE IF NOT EXISTS photo_metadata (
                file_hash        TEXT PRIMARY KEY,
                width            INTEGER,
                height           INTEGER,
                orientation      INTEGER NOT NULL DEFAULT 1,
                taken_at         INTEGER,
                latitude         REAL,
                longitude        REAL,
                altitude         REAL,
                camera_make      TEXT,
                camera_model     TEXT,
                lens_model       TEXT,
                focal_length     TEXT,
                aperture         TEXT,
                shutter_speed    TEXT,
                iso              INTEGER,
                hd_thumb_file    TEXT,
                last_accessed_at INTEGER NOT NULL DEFAULT 0,
                updated_at       INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_photo_meta_taken_at ON photo_metadata(taken_at DESC);
            CREATE INDEX IF NOT EXISTS idx_photo_meta_gps ON photo_metadata(latitude, longitude) WHERE latitude IS NOT NULL AND longitude IS NOT NULL;
            "#,
        )?;
        let _ = conn.execute("ALTER TABLE photo_metadata ADD COLUMN hd_thumb_file TEXT;", []);
        let _ = conn.execute("ALTER TABLE photo_metadata ADD COLUMN last_accessed_at INTEGER NOT NULL DEFAULT 0;", []);
        let _ = conn.execute("ALTER TABLE photo_metadata ADD COLUMN dhash INTEGER;", []);
        let _ = conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_photo_meta_hd_lru ON photo_metadata(last_accessed_at ASC) WHERE hd_thumb_file IS NOT NULL AND hd_thumb_file != '';",
            [],
        );
        let _ = conn.execute("ALTER TABLE favorite_tracks ADD COLUMN device_mac TEXT NOT NULL DEFAULT '';", []);
        let _ = conn.execute("ALTER TABLE favorite_tracks ADD COLUMN device_endpoint TEXT NOT NULL DEFAULT '';", []);
        let _ = conn.execute("ALTER TABLE favorite_tracks ADD COLUMN associated_lrc TEXT;", []);
        let _ = conn.execute("ALTER TABLE discovered_media_dirs ADD COLUMN device_mac TEXT NOT NULL DEFAULT '';", []);
        let _ = conn.execute("ALTER TABLE discovered_media_dirs ADD COLUMN device_endpoint TEXT NOT NULL DEFAULT '';", []);
        let _ = conn.execute("ALTER TABLE discovered_media_dirs ADD COLUMN cover_url TEXT;", []);
        let _ = conn.execute("ALTER TABLE discovered_media_dirs ADD COLUMN is_excluded INTEGER NOT NULL DEFAULT 0;", []);
        let _ = conn.execute("ALTER TABLE discovered_media_dirs ADD COLUMN mount_id TEXT;", []);
        let _ = conn.execute("ALTER TABLE discovered_media_dirs ADD COLUMN is_movie INTEGER NOT NULL DEFAULT 0;", []);

        let _ = conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS movie_metadata (
                file_hash        TEXT PRIMARY KEY,
                tmdb_id          INTEGER,
                title            TEXT NOT NULL,
                original_title   TEXT,
                release_year     TEXT,
                release_date     TEXT,
                overview         TEXT,
                vote_average     REAL,
                vote_count       INTEGER,
                directors        TEXT,
                actors           TEXT,
                genres           TEXT,
                runtime_minutes  INTEGER,
                poster_file      TEXT,
                backdrop_file    TEXT,
                updated_at       INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_movie_meta_title ON movie_metadata(title);
            "#,
        );

        if Self::get_setting(conn, "db_parent_dir_v1").ok().flatten().as_deref() != Some("1") {
            let paths_to_backfill: Vec<String> = {
                let mut stmt = conn.prepare("SELECT file_path FROM files WHERE parent_dir = ''")?;
                let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
                rows.flatten().collect()
            };
            if !paths_to_backfill.is_empty() {
                let _ = conn.execute_batch("BEGIN IMMEDIATE;");
                if let Ok(mut update_stmt) = conn.prepare("UPDATE files SET parent_dir = ?1 WHERE file_path = ?2") {
                    for p in &paths_to_backfill {
                        let parent = Self::extract_parent_dir(p);
                        let _ = update_stmt.execute(params![parent, p]);
                    }
                }
                let _ = conn.execute_batch("COMMIT;");
            }
            let _ = Self::set_setting(conn, "db_parent_dir_v1", "1");
        }

        Self::init_kb_tables(conn)?;

        Ok(())
    }

    pub fn init(conn: &Connection) -> Result<()> {
        Self::apply_pragmas(conn)?;
        Self::init_core(conn)?;
        Self::init_content(conn)?;
        Ok(())
    }

    /// 标准化目录路径（统一使用反斜杠并去除末尾斜杠，例如 "E:\\LedfinAssets" 或 "E:"）
    pub fn normalize_dir_path(path: &str) -> String {
        let p = path.replace('/', "\\");
        let stripped = if let Some(unc) = p.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{}", unc)
        } else if let Some(s) = p.strip_prefix(r"\\?\") {
            s.to_string()
        } else {
            p
        };
        stripped.trim_end_matches('\\').to_string()
    }

    /// 从完整文件路径中提取标准化父目录路径
    pub fn extract_parent_dir(file_path: &str) -> String {
        let norm = file_path.replace('/', "\\");
        match norm.rfind('\\') {
            Some(idx) => norm[..idx].trim_end_matches('\\').to_string(),
            None => String::new(),
        }
    }

    /// 将标准化目录路径还原为当前操作系统的原生路径格式（Unix/macOS 下将 `\` 转为 `/`）
    pub fn dir_path_to_native(norm_dir: &str) -> String {
        #[cfg(unix)]
        {
            if norm_dir.is_empty() {
                "/".to_string()
            } else {
                norm_dir.replace('\\', "/")
            }
        }
        #[cfg(not(unix))]
        {
            norm_dir.to_string()
        }
    }

    /// 批量读取指定目录前缀下已索引文件的 (file_size, modified_at, thumbnail_file)，用于增量秒级扫描跳过未变更文件
    pub fn get_existing_files_meta(
        conn: &Connection,
        dir_prefix: &str,
    ) -> Result<std::collections::HashMap<String, (u64, i64, Option<String>)>> {
        let norm_bs = Self::normalize_dir_path(dir_prefix);
        let like_bs = format!("{}\\%", norm_bs);
        let norm_fs = dir_prefix.replace('\\', "/").trim_end_matches('/').to_string();
        let like_fs = format!("{}/%", norm_fs);
        let mut stmt = conn.prepare(
            "SELECT file_path, file_size, modified_at, thumbnail_file FROM files WHERE file_path LIKE ?1 OR file_path = ?2 OR file_path LIKE ?3 OR file_path = ?4",
        )?;
        let rows = stmt.query_map(params![like_bs, norm_bs, like_fs, norm_fs], |row| {
            let path: String = row.get(0)?;
            let size: i64 = row.get(1)?;
            let modified: i64 = row.get(2)?;
            let thumb: Option<String> = row.get(3)?;
            Ok((path, (size as u64, modified, thumb)))
        })?;
        let mut map = std::collections::HashMap::new();
        for r in rows.flatten() {
            map.insert(r.0, r.1);
        }
        Ok(map)
    }

    /// 利用 idx_files_parent_dir 亚毫秒级查询单个目录直属文件集合 (file_path -> (file_size, modified_at, file_hash))
    pub fn get_direct_files_in_dir(
        conn: &Connection,
        dir_path: &str,
    ) -> Result<std::collections::HashMap<String, (u64, i64, String)>> {
        let norm_dir = Self::normalize_dir_path(dir_path);
        let mut stmt = conn.prepare(
            "SELECT file_path, file_size, modified_at, file_hash FROM files WHERE parent_dir = ?1",
        )?;
        let rows = stmt.query_map(params![norm_dir], |row| {
            let path: String = row.get(0)?;
            let size: i64 = row.get(1)?;
            let modified: i64 = row.get(2)?;
            let hash: String = row.get(3)?;
            Ok((path, (size as u64, modified, hash)))
        })?;
        let mut map = std::collections::HashMap::new();
        for r in rows.flatten() {
            map.insert(r.0, r.1);
        }
        Ok(map)
    }

    /// 利用 idx_files_parent_dir 亚毫秒级统计指定目录下的直属文件总数
    pub fn count_direct_files(conn: &Connection, dir_path: &str) -> Result<usize> {
        let norm_dir = Self::normalize_dir_path(dir_path);
        let count: i64 = conn.query_row(
            "SELECT count(*) FROM files WHERE parent_dir = ?1",
            params![norm_dir],
            |r| r.get(0),
        )?;
        Ok(count as usize)
    }

    /// 利用 idx_files_parent_modified 亚毫秒级分页读取指定目录直属文件
    pub fn get_direct_files_page(
        conn: &Connection,
        dir_path: &str,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<(String, String, String, u64, String, i64, Option<String>, Option<u32>, Option<u32>, Option<String>)>> {
        let norm_dir = Self::normalize_dir_path(dir_path);
        let mut stmt = conn.prepare(
            r#"
            SELECT f.file_hash, f.file_name, f.file_path, f.file_size, f.mime_type,
                   f.modified_at, f.thumbnail_file, f.image_width, f.image_height,
                   COALESCE(NULLIF(TRIM(mm.title), ''), NULLIF(TRIM(mm.original_title), ''))
            FROM files f
            LEFT JOIN movie_metadata mm ON mm.file_hash = f.file_hash
            WHERE f.parent_dir = ?1
            ORDER BY f.modified_at DESC
            LIMIT ?2 OFFSET ?3
            "#,
        )?;
        let rows = stmt.query_map(params![norm_dir, limit as i64, offset as i64], |row| {
            let hash: String = row.get(0)?;
            let name: String = row.get(1)?;
            let path: String = row.get(2)?;
            let size: i64 = row.get(3)?;
            let mime: String = row.get(4)?;
            let modified: i64 = row.get(5)?;
            let thumb: Option<String> = row.get(6)?;
            let width: Option<u32> = row.get::<_, Option<i64>>(7).ok().flatten().filter(|&w| w > 0).map(|w| w as u32);
            let height: Option<u32> = row.get::<_, Option<i64>>(8).ok().flatten().filter(|&h| h > 0).map(|h| h as u32);
            Ok((hash, name, path, size as u64, mime, modified, thumb, width, height, row.get(9)?))
        })?;
        let mut items = Vec::new();
        for r in rows.flatten() {
            items.push(r);
        }
        Ok(items)
    }

    /// 查询本地指定目录下所有具备有效 GPS 坐标的照片点阵（全量轻量读取，亚毫秒级响应）
    pub fn list_local_album_geo_points(
        conn: &Connection,
        dir_path: &str,
    ) -> Result<Vec<PhotoGeoPointDto>> {
        let norm_dir = Self::normalize_dir_path(dir_path);
        let mut stmt = conn.prepare(
            r#"
            SELECT 
                f.file_hash,
                f.file_name,
                f.file_path,
                f.file_size,
                pm.latitude,
                pm.longitude,
                pm.taken_at,
                f.thumbnail_file,
                f.image_width,
                f.image_height
            FROM files f
            JOIN photo_metadata pm ON f.file_hash = pm.file_hash
            WHERE f.parent_dir = ?1
              AND pm.latitude IS NOT NULL AND pm.longitude IS NOT NULL
              AND (abs(pm.latitude) > 0.00001 OR abs(pm.longitude) > 0.00001)
            ORDER BY pm.taken_at DESC, f.modified_at DESC
            "#,
        )?;

        let rows = stmt.query_map(params![norm_dir], |row| {
            let width: Option<u32> = row.get::<_, Option<i64>>(8).ok().flatten().filter(|&w| w > 0).map(|w| w as u32);
            let height: Option<u32> = row.get::<_, Option<i64>>(9).ok().flatten().filter(|&h| h > 0).map(|h| h as u32);
            Ok(PhotoGeoPointDto {
                hash: row.get(0)?,
                name: row.get(1)?,
                path: row.get(2)?,
                size: row.get::<_, i64>(3)? as u64,
                latitude: row.get(4)?,
                longitude: row.get(5)?,
                taken_at: row.get(6)?,
                thumbnail_file: row.get(7)?,
                width,
                height,
            })
        })?;

        let mut points = Vec::new();
        for r in rows.flatten() {
            points.push(r);
        }
        Ok(points)
    }

    /// 读取目录上次同步时的修改时间 (dir_mtime)
    pub fn get_directory_mtime(conn: &Connection, dir_path: &str) -> Option<i64> {
        let norm_dir = Self::normalize_dir_path(dir_path);
        conn.query_row(
            "SELECT dir_mtime FROM directories WHERE dir_path = ?1",
            params![norm_dir],
            |r| r.get(0),
        )
        .ok()
    }

    /// 批量预加载某共享根目录下所有已记录目录的 dir_mtime 映射
    pub fn get_known_directories_mtime(
        conn: &Connection,
        root_prefix: &str,
    ) -> Result<std::collections::HashMap<String, i64>> {
        let norm = Self::normalize_dir_path(root_prefix);
        let like_pattern = format!("{}\\%", norm);
        let mut stmt = conn.prepare(
            "SELECT dir_path, dir_mtime FROM directories WHERE dir_path = ?1 OR dir_path LIKE ?2",
        )?;
        let rows = stmt.query_map(params![norm, like_pattern], |row| {
            let p: String = row.get(0)?;
            let m: i64 = row.get(1)?;
            Ok((p, m))
        })?;
        let mut map = std::collections::HashMap::new();
        for r in rows.flatten() {
            map.insert(r.0, r.1);
        }
        Ok(map)
    }

    /// 查询某共享根目录下已知的所有父目录路径（涵盖 directories 表与 files.parent_dir）
    pub fn get_known_subdirectories_under(
        conn: &Connection,
        root_prefix: &str,
    ) -> Result<Vec<String>> {
        let norm = Self::normalize_dir_path(root_prefix);
        let like_pattern = format!("{}\\%", norm);
        let mut stmt = conn.prepare(
            r#"
            SELECT DISTINCT parent_dir FROM files WHERE parent_dir = ?1 OR parent_dir LIKE ?2
            UNION
            SELECT dir_path FROM directories WHERE dir_path = ?1 OR dir_path LIKE ?2
            "#,
        )?;
        let rows = stmt.query_map(params![norm, like_pattern], |r| r.get::<_, String>(0))?;
        Ok(rows.flatten().filter(|s| !s.is_empty()).collect())
    }

    /// 记录或更新目录的 dir_mtime 与同步时间
    pub fn upsert_directory_mtime(conn: &Connection, dir_path: &str, dir_mtime: i64) -> Result<()> {
        let norm_dir = Self::normalize_dir_path(dir_path);
        let parent = Self::extract_parent_dir(&norm_dir);
        let now = chrono::Utc::now().timestamp_millis();
        conn.execute(
            r#"
            INSERT INTO directories (dir_path, parent_dir, dir_mtime, last_synced_at)
            VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT(dir_path) DO UPDATE SET
                parent_dir = excluded.parent_dir,
                dir_mtime = excluded.dir_mtime,
                last_synced_at = excluded.last_synced_at
            "#,
            params![norm_dir, parent, dir_mtime, now],
        )?;
        Ok(())
    }

    pub fn upsert_file(
        conn: &Connection,
        hash: &str,
        path: &str,
        name: &str,
        size: u64,
        mime_type: &str,
        modified_at: i64,
        thumbnail_file: Option<&str>,
    ) -> Result<()> {
        Self::upsert_file_with_dims(conn, hash, path, name, size, mime_type, modified_at, thumbnail_file, None)
    }

    pub fn upsert_file_with_dims(
        conn: &Connection,
        hash: &str,
        path: &str,
        name: &str,
        size: u64,
        mime_type: &str,
        modified_at: i64,
        thumbnail_file: Option<&str>,
        image_dims: Option<(u32, u32)>,
    ) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        let parent_dir = Self::extract_parent_dir(path);

        // 若未显式传入缩略图文件名，自动检查同内容哈希的其他文件是否已生成缩略图
        let resolved_thumb: Option<String> = match thumbnail_file {
            Some(t) if !t.is_empty() => Some(t.to_string()),
            _ => conn
                .query_row(
                    "SELECT thumbnail_file FROM files WHERE file_hash = ?1 AND thumbnail_file IS NOT NULL AND thumbnail_file != '' AND thumbnail_file != 'FAILED' AND thumbnail_file != 'none' LIMIT 1",
                    params![hash],
                    |r| r.get(0),
                )
                .ok(),
        };

        // 若该路径原本指向另一个旧 file_hash（文件被原地修改），记录旧 hash 以便后续检查是否沦为孤儿
        let prev_hash: Option<String> = conn
            .query_row(
                "SELECT file_hash FROM files WHERE file_path = ?1",
                params![path],
                |r| r.get(0),
            )
            .ok();
        let exists_in_files = prev_hash.is_some();

        let img_w = image_dims.map(|(w, _)| w as i64);
        let img_h = image_dims.map(|(_, h)| h as i64);

        conn.execute(
            r#"
            INSERT INTO files (file_path, parent_dir, file_hash, file_name, file_size, mime_type, modified_at, indexed_at, thumbnail_file, image_width, image_height)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
            ON CONFLICT(file_path) DO UPDATE SET
                parent_dir = excluded.parent_dir,
                file_hash = excluded.file_hash,
                file_name = excluded.file_name,
                file_size = excluded.file_size,
                mime_type = excluded.mime_type,
                modified_at = excluded.modified_at,
                indexed_at = excluded.indexed_at,
                thumbnail_file = COALESCE(excluded.thumbnail_file, files.thumbnail_file),
                image_width = COALESCE(excluded.image_width, files.image_width),
                image_height = COALESCE(excluded.image_height, files.image_height)
            "#,
            params![path, parent_dir, hash, name, size as i64, mime_type, modified_at, now, resolved_thumb.as_deref(), img_w, img_h],
        )?;

        // 新路径或移动过来的文件命中该 hash，立即从孤儿墓碑表移除（复活，无缝保留 AI 分析与缩略图）
        let _ = conn.execute("DELETE FROM orphan_hashes WHERE file_hash = ?1", params![hash]);

        // 若原地修改导致旧 hash 变更，检查旧 hash 是否已无任何路径引用
        if let Some(old_h) = prev_hash {
            if old_h != hash {
                Self::mark_hash_if_orphaned(conn, &old_h);
            }
        }

        // 仅在新文件入库时插入 FTS5 索引，避免重复文件扫描产生高频 FTS 写放大
        if !exists_in_files {
            let _ = conn.execute(
                "INSERT INTO files_fts (file_hash, file_name, file_path) VALUES (?1, ?2, ?3)",
                params![hash, name, path],
            );
        }

        Ok(())
    }

    pub fn upsert_photo_metadata(
        conn: &Connection,
        file_hash: &str,
        meta: &mesh_protocol::rest::PhotoMetaItem,
    ) -> Result<()> {
        if file_hash.is_empty() {
            return Ok(());
        }
        let now = chrono::Utc::now().timestamp_millis();
        conn.execute(
            r#"
            INSERT INTO photo_metadata (
                file_hash, width, height, orientation, taken_at,
                latitude, longitude, altitude,
                camera_make, camera_model, lens_model,
                focal_length, aperture, shutter_speed, iso, last_accessed_at, updated_at
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?16)
            ON CONFLICT(file_hash) DO UPDATE SET
                width = COALESCE(excluded.width, photo_metadata.width),
                height = COALESCE(excluded.height, photo_metadata.height),
                orientation = CASE WHEN excluded.orientation > 1 THEN excluded.orientation ELSE photo_metadata.orientation END,
                taken_at = COALESCE(excluded.taken_at, photo_metadata.taken_at),
                latitude = COALESCE(excluded.latitude, photo_metadata.latitude),
                longitude = COALESCE(excluded.longitude, photo_metadata.longitude),
                altitude = COALESCE(excluded.altitude, photo_metadata.altitude),
                camera_make = COALESCE(excluded.camera_make, photo_metadata.camera_make),
                camera_model = COALESCE(excluded.camera_model, photo_metadata.camera_model),
                lens_model = COALESCE(excluded.lens_model, photo_metadata.lens_model),
                focal_length = COALESCE(excluded.focal_length, photo_metadata.focal_length),
                aperture = COALESCE(excluded.aperture, photo_metadata.aperture),
                shutter_speed = COALESCE(excluded.shutter_speed, photo_metadata.shutter_speed),
                iso = COALESCE(excluded.iso, photo_metadata.iso),
                last_accessed_at = CASE WHEN photo_metadata.last_accessed_at > 0 THEN photo_metadata.last_accessed_at ELSE excluded.last_accessed_at END,
                updated_at = excluded.updated_at
            "#,
            params![
                file_hash,
                meta.width.map(|v| v as i64),
                meta.height.map(|v| v as i64),
                meta.orientation.max(1) as i64,
                meta.taken_at,
                meta.latitude,
                meta.longitude,
                meta.altitude,
                meta.camera_make.as_deref(),
                meta.camera_model.as_deref(),
                meta.lens_model.as_deref(),
                meta.focal_length.as_deref(),
                meta.aperture.as_deref(),
                meta.shutter_speed.as_deref(),
                meta.iso.map(|v| v as i64),
                now,
            ],
        )?;
        Ok(())
    }

    /// 增量写入或更新照片的 64-bit 差异感知哈希 (dHash)
    pub fn update_photo_dhash(conn: &Connection, file_hash: &str, dhash: i64) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        conn.execute(
            r#"
            INSERT INTO photo_metadata (file_hash, orientation, dhash, last_accessed_at, updated_at)
            VALUES (?1, 1, ?2, 0, ?3)
            ON CONFLICT(file_hash) DO UPDATE SET
                dhash = excluded.dhash,
                updated_at = excluded.updated_at
            "#,
            params![file_hash, dhash, now],
        )?;
        Ok(())
    }

    pub fn get_photo_metadata_batch(
        conn: &Connection,
        hashes: &[String],
    ) -> std::collections::HashMap<String, mesh_protocol::rest::PhotoMetaItem> {
        let mut map = std::collections::HashMap::new();
        if hashes.is_empty() {
            return map;
        }
        for chunk in hashes.chunks(50) {
            let placeholders = chunk.iter().map(|_| "?").collect::<Vec<_>>().join(",");
            let sql = format!(
                r#"
                SELECT file_hash, width, height, orientation, taken_at,
                       latitude, longitude, altitude,
                       camera_make, camera_model, lens_model,
                       focal_length, aperture, shutter_speed, iso
                FROM photo_metadata
                WHERE file_hash IN ({})
                "#,
                placeholders
            );
            if let Ok(mut stmt) = conn.prepare(&sql) {
                let params: Vec<&dyn rusqlite::ToSql> =
                    chunk.iter().map(|h| h as &dyn rusqlite::ToSql).collect();
                if let Ok(rows) = stmt.query_map(&params[..], |row| {
                    let hash: String = row.get(0)?;
                    let item = mesh_protocol::rest::PhotoMetaItem {
                        width: row.get::<_, Option<i64>>(1).ok().flatten().filter(|&v| v > 0).map(|v| v as u32),
                        height: row.get::<_, Option<i64>>(2).ok().flatten().filter(|&v| v > 0).map(|v| v as u32),
                        orientation: row.get::<_, Option<i64>>(3).ok().flatten().unwrap_or(1) as u16,
                        taken_at: row.get::<_, Option<i64>>(4).ok().flatten(),
                        latitude: row.get::<_, Option<f64>>(5).ok().flatten(),
                        longitude: row.get::<_, Option<f64>>(6).ok().flatten(),
                        altitude: row.get::<_, Option<f64>>(7).ok().flatten(),
                        camera_make: row.get::<_, Option<String>>(8).ok().flatten(),
                        camera_model: row.get::<_, Option<String>>(9).ok().flatten(),
                        lens_model: row.get::<_, Option<String>>(10).ok().flatten(),
                        focal_length: row.get::<_, Option<String>>(11).ok().flatten(),
                        aperture: row.get::<_, Option<String>>(12).ok().flatten(),
                        shutter_speed: row.get::<_, Option<String>>(13).ok().flatten(),
                        iso: row.get::<_, Option<i64>>(14).ok().flatten().filter(|&v| v > 0).map(|v| v as u32),
                    };
                    Ok((hash, item))
                }) {
                    for r in rows.flatten() {
                        map.insert(r.0, r.1);
                    }
                }
            }
        }
        map
    }

    pub fn upsert_movie_metadata(
        conn: &Connection,
        meta: &mesh_protocol::rest::MovieMetadataDto,
    ) -> Result<()> {
        if meta.file_hash.is_empty() {
            return Ok(());
        }
        let now = chrono::Utc::now().timestamp_millis();
        conn.execute(
            r#"
            INSERT INTO movie_metadata (
                file_hash, tmdb_id, title, original_title, release_year, release_date,
                overview, vote_average, directors, actors, genres, runtime_minutes,
                poster_file, updated_at
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
            ON CONFLICT(file_hash) DO UPDATE SET
                tmdb_id = COALESCE(excluded.tmdb_id, movie_metadata.tmdb_id),
                title = COALESCE(excluded.title, movie_metadata.title),
                original_title = COALESCE(excluded.original_title, movie_metadata.original_title),
                release_year = COALESCE(excluded.release_year, movie_metadata.release_year),
                release_date = COALESCE(excluded.release_date, movie_metadata.release_date),
                overview = COALESCE(excluded.overview, movie_metadata.overview),
                vote_average = COALESCE(excluded.vote_average, movie_metadata.vote_average),
                directors = COALESCE(excluded.directors, movie_metadata.directors),
                actors = COALESCE(excluded.actors, movie_metadata.actors),
                genres = COALESCE(excluded.genres, movie_metadata.genres),
                runtime_minutes = COALESCE(excluded.runtime_minutes, movie_metadata.runtime_minutes),
                poster_file = COALESCE(excluded.poster_file, movie_metadata.poster_file),
                updated_at = excluded.updated_at
            "#,
            rusqlite::params![
                meta.file_hash,
                meta.tmdb_id,
                meta.title,
                meta.original_title,
                meta.release_year,
                meta.release_date,
                meta.overview,
                meta.vote_average,
                meta.directors,
                meta.actors,
                meta.genres,
                meta.runtime_minutes,
                meta.poster_file,
                now,
            ],
        )?;
        Ok(())
    }

    pub fn get_movie_metadata(
        conn: &Connection,
        file_hash: &str,
    ) -> Result<Option<mesh_protocol::rest::MovieMetadataDto>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT file_hash, tmdb_id, title, original_title, release_year, release_date,
                   overview, vote_average, directors, actors, genres, runtime_minutes,
                   poster_file, updated_at
            FROM movie_metadata
            WHERE file_hash = ?1
            LIMIT 1
            "#,
        )?;
        let mut rows = stmt.query([file_hash])?;
        if let Some(row) = rows.next()? {
            let poster_file: Option<String> = row.get(12)?;
            let poster_url = poster_file.as_ref().map(|f| format!("/static/thumbnails/{}", f));
            Ok(Some(mesh_protocol::rest::MovieMetadataDto {
                file_hash: row.get(0)?,
                tmdb_id: row.get(1)?,
                title: row.get(2)?,
                original_title: row.get(3)?,
                release_year: row.get(4)?,
                release_date: row.get(5)?,
                overview: row.get(6)?,
                vote_average: row.get(7)?,
                directors: row.get(8)?,
                actors: row.get(9)?,
                genres: row.get(10)?,
                runtime_minutes: row.get(11)?,
                poster_file,
                poster_url,
                updated_at: row.get(13)?,
            }))
        } else {
            Ok(None)
        }
    }

    pub fn set_photo_hd_thumbnail(
        conn: &Connection,
        file_hash: &str,
        hd_filename: Option<&str>,
    ) -> Result<()> {
        if file_hash.is_empty() {
            return Ok(());
        }
        let now = chrono::Utc::now().timestamp_millis();
        let updated = conn.execute(
            "UPDATE photo_metadata SET hd_thumb_file = ?1, last_accessed_at = ?2, updated_at = ?2 WHERE file_hash = ?3",
            params![hd_filename, now, file_hash],
        )?;
        if updated == 0 {
            conn.execute(
                "INSERT INTO photo_metadata (file_hash, orientation, hd_thumb_file, last_accessed_at, updated_at) VALUES (?1, 1, ?2, ?3, ?3)",
                params![file_hash, hd_filename, now],
            )?;
        }
        Ok(())
    }

    /// 记录用户打开某相册/目录的时间（更新该目录下所有图片的 last_accessed_at）
    pub fn touch_directory_photos_access(conn: &Connection, dir_path: &str) {
        let norm_dir = Self::normalize_dir_path(dir_path);
        if norm_dir.is_empty() {
            return;
        }
        let now = chrono::Utc::now().timestamp_millis();
        let _ = conn.execute(
            "UPDATE photo_metadata SET last_accessed_at = ?1 WHERE file_hash IN (SELECT file_hash FROM files WHERE parent_dir = ?2)",
            params![now, norm_dir],
        );
    }

    /// 记录单张图片的最近访问时间
    pub fn touch_photo_access(conn: &Connection, file_hash: &str) {
        if file_hash.is_empty() {
            return;
        }
        let now = chrono::Utc::now().timestamp_millis();
        let _ = conn.execute(
            "UPDATE photo_metadata SET last_accessed_at = ?1 WHERE file_hash = ?2",
            params![now, file_hash],
        );
    }

    /// 当用户磁盘空间吃紧时，按 last_accessed_at 从早到晚（最久未打开）淘汰一批旧的 1024px 高清缩略图（保留 256px 基础缩略图与 EXIF 元数据）
    pub fn evict_oldest_hd_thumbnails(
        conn: &Connection,
        thumb_dir: &Path,
        exclude_dir: Option<&str>,
        limit: usize,
    ) -> usize {
        let exclude_norm = exclude_dir.map(Self::normalize_dir_path).unwrap_or_default();
        let to_evict: Vec<(String, String)> = {
            let sql = r#"
                SELECT pm.file_hash, pm.hd_thumb_file
                FROM photo_metadata pm
                WHERE pm.hd_thumb_file IS NOT NULL
                  AND pm.hd_thumb_file != ''
                  AND pm.hd_thumb_file != 'FAILED'
                  AND (?1 = '' OR NOT EXISTS (
                      SELECT 1 FROM files f WHERE f.file_hash = pm.file_hash AND f.parent_dir = ?1
                  ))
                ORDER BY pm.last_accessed_at ASC
                LIMIT ?2
            "#;
            if let Ok(mut stmt) = conn.prepare(sql) {
                if let Ok(rows) = stmt.query_map(params![exclude_norm, limit as i64], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                }) {
                    rows.flatten().collect()
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            }
        };

        if to_evict.is_empty() {
            return 0;
        }

        let mut evicted = 0usize;
        let _ = conn.execute_batch("BEGIN IMMEDIATE;");
        for (hash, hd_file) in to_evict {
            let p = thumb_dir.join(&hd_file);
            if p.exists() {
                let _ = std::fs::remove_file(&p);
            }
            if conn
                .execute(
                    "UPDATE photo_metadata SET hd_thumb_file = NULL WHERE file_hash = ?1",
                    params![hash],
                )
                .is_ok()
            {
                evicted += 1;
            }
        }
        let _ = conn.execute_batch("COMMIT;");
        evicted
    }

    pub fn update_file_thumbnail(conn: &Connection, file_hash: &str, thumbnail_file: &str) -> Result<()> {
        conn.execute(
            "UPDATE files SET thumbnail_file = ?1 WHERE file_hash = ?2",
            params![thumbnail_file, file_hash],
        )?;
        Ok(())
    }

    /// 检查某个 file_hash 在 files 表中的路径引用数；若归零则记入 orphan_hashes 等待延迟 GC
    pub fn mark_hash_if_orphaned(conn: &Connection, file_hash: &str) {
        let still_referenced: bool = conn
            .query_row(
                "SELECT 1 FROM files WHERE file_hash = ?1 LIMIT 1",
                params![file_hash],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if !still_referenced {
            let now = chrono::Utc::now().timestamp_millis();
            let _ = conn.execute(
                "INSERT OR IGNORE INTO orphan_hashes (file_hash, orphaned_at) VALUES (?1, ?2)",
                params![file_hash, now],
            );
        }
    }

    /// 删除单个文件或目录路径记录（若为目录则自动级联清理其子树，并登记孤儿 file_hash）
    pub fn remove_file_by_path(conn: &Connection, path: &str) -> Result<()> {
        let old_hash: Option<String> = conn
            .query_row(
                "SELECT file_hash FROM files WHERE file_path = ?1",
                params![path],
                |r| r.get(0),
            )
            .ok();

        if let Some(h) = old_hash {
            conn.execute("DELETE FROM files WHERE file_path = ?1", params![path])?;
            conn.execute("DELETE FROM files_fts WHERE file_path = ?1", params![path])?;
            Self::mark_hash_if_orphaned(conn, &h);
        } else {
            // 若传入的是被删除的文件夹路径，级联清理整个目录树
            let _ = Self::remove_directory_tree(conn, path);
        }
        Ok(())
    }

    /// 批量删除多个失效文件路径（单事务执行，自动登记孤儿 file_hash）
    pub fn remove_files_by_paths(conn: &Connection, paths: &[String]) -> Result<usize> {
        if paths.is_empty() {
            return Ok(0);
        }
        let mut affected_hashes = std::collections::HashSet::new();
        let mut removed = 0usize;

        let _ = conn.execute_batch("BEGIN IMMEDIATE;");
        for path in paths {
            if let Ok(h) = conn.query_row(
                "SELECT file_hash FROM files WHERE file_path = ?1",
                params![path],
                |r| r.get::<_, String>(0),
            ) {
                affected_hashes.insert(h);
            }
            if let Ok(cnt) = conn.execute("DELETE FROM files WHERE file_path = ?1", params![path]) {
                removed += cnt;
            }
            let _ = conn.execute("DELETE FROM files_fts WHERE file_path = ?1", params![path]);
        }
        for h in affected_hashes {
            Self::mark_hash_if_orphaned(conn, &h);
        }
        let _ = conn.execute_batch("COMMIT;");
        Ok(removed)
    }

    /// 当整个目录被删除时，一次性级联移除该目录及其子目录下的所有文件与目录状态，并登记孤儿 file_hash
    pub fn remove_directory_tree(conn: &Connection, dir_path: &str) -> Result<usize> {
        let norm = Self::normalize_dir_path(dir_path);
        if norm.is_empty() {
            return Ok(0);
        }
        let like_bs = format!("{}\\%", norm);
        let norm_fs = norm.replace('\\', "/");
        let like_fs = format!("{}/%", norm_fs);

        let hashes: Vec<String> = {
            let mut stmt = conn.prepare(
                "SELECT DISTINCT file_hash FROM files WHERE parent_dir = ?1 OR parent_dir LIKE ?2 OR file_path LIKE ?2 OR file_path = ?1 OR file_path LIKE ?3 OR file_path = ?4",
            )?;
            let rows = stmt.query_map(params![norm, like_bs, like_fs, norm_fs], |r| r.get::<_, String>(0))?;
            rows.flatten().collect()
        };

        let _ = conn.execute_batch("BEGIN IMMEDIATE;");
        let removed = conn
            .execute(
                "DELETE FROM files WHERE parent_dir = ?1 OR parent_dir LIKE ?2 OR file_path LIKE ?2 OR file_path = ?1 OR file_path LIKE ?3 OR file_path = ?4",
                params![norm, like_bs, like_fs, norm_fs],
            )
            .unwrap_or(0);
        let _ = conn.execute(
            "DELETE FROM files_fts WHERE file_path LIKE ?1 OR file_path = ?2 OR file_path LIKE ?3 OR file_path = ?4",
            params![like_bs, norm, like_fs, norm_fs],
        );
        let _ = conn.execute(
            "DELETE FROM directories WHERE dir_path = ?1 OR dir_path LIKE ?2",
            params![norm, like_bs],
        );
        for h in hashes {
            Self::mark_hash_if_orphaned(conn, &h);
        }
        let _ = conn.execute_batch("COMMIT;");
        Ok(removed)
    }

    /// 孤儿内容资产统一垃圾回收（Mark & Sweep GC）：
    /// 清理不再被任何 file_path 引用的 AI 分析数据（file_ai_metadata）、全文索引残留以及本地 .webp 缩略图文件
    pub fn sweep_orphan_assets(
        conn: &Connection,
        thumb_dir: Option<&Path>,
        min_age_ms: i64,
    ) -> Result<usize> {
        let cutoff = chrono::Utc::now().timestamp_millis() - min_age_ms.max(0);
        let candidates: Vec<String> = {
            let mut stmt = conn.prepare(
                "SELECT file_hash FROM orphan_hashes WHERE orphaned_at <= ?1 LIMIT 2000",
            )?;
            let rows = stmt.query_map(params![cutoff], |r| r.get::<_, String>(0))?;
            rows.flatten().collect()
        };

        if candidates.is_empty() {
            return Ok(0);
        }

        let mut swept_count = 0usize;
        let mut swept_hashes: Vec<String> = Vec::new();
        let _ = conn.execute_batch("BEGIN IMMEDIATE;");
        for hash in candidates {
            let still_used: bool = conn
                .query_row(
                    "SELECT 1 FROM files WHERE file_hash = ?1 LIMIT 1",
                    params![hash],
                    |_| Ok(true),
                )
                .unwrap_or(false);

            if still_used {
                // 已被新路径复活引用，仅清除墓碑记录
                let _ = conn.execute("DELETE FROM orphan_hashes WHERE file_hash = ?1", params![hash]);
                continue;
            }

            // 确认无任何路径引用：级联清理 AI 分析表、媒体元数据、FTS 残留与磁盘缩略图文件
            let _ = conn.execute("DELETE FROM file_ai_metadata WHERE file_hash = ?1", params![hash]);
            let _ = conn.execute("DELETE FROM photo_metadata WHERE file_hash = ?1", params![hash]);
            let _ = conn.execute("DELETE FROM movie_metadata WHERE file_hash = ?1", params![hash]);
            let _ = conn.execute("DELETE FROM files_fts WHERE file_hash = ?1", params![hash]);
            let _ = conn.execute("DELETE FROM orphan_hashes WHERE file_hash = ?1", params![hash]);

            if let Some(dir) = thumb_dir {
                let thumb_path = dir.join(format!("{}.webp", hash));
                if thumb_path.exists() {
                    let _ = std::fs::remove_file(thumb_path);
                }
                let hd_thumb_path = dir.join(format!("{}_1024.webp", hash));
                if hd_thumb_path.exists() {
                    let _ = std::fs::remove_file(hd_thumb_path);
                }
            }
            swept_hashes.push(hash);
            swept_count += 1;
        }
        // 同步级联清理知识库资产（正文、FTS、卡片、主题成员、空主题及超边成员）
        if !swept_hashes.is_empty() {
            let _ = Self::purge_kb_assets_for_hashes(conn, &swept_hashes);
        }
        let _ = conn.execute_batch("COMMIT;");
        Ok(swept_count)
    }

    pub fn search_files(
        conn: &Connection,
        query: &str,
        directory: Option<&str>,
        node_id: &str,
        node_name: &str,
        limit: usize,
    ) -> Result<Vec<SearchResultItem>> {
        let clean_query = query.trim();
        let mut results = Vec::new();

        // 统一格式化目录前缀（支持 Windows 反斜杠与统一斜杠）
        let norm_dir = directory
            .map(|d| d.replace('/', "\\"))
            .filter(|d| !d.trim().is_empty());

        if clean_query.is_empty() {
            // 场景 1：无搜索关键词，按指定目录过滤（仅查询当前目录直属文件与一级子目录文件，避免全盘 20 万行大排序阻塞锁）
            if let Some(ref dir) = norm_dir {
                let trimmed = dir.trim_end_matches('\\');
                let prefix_with_slash = format!("{}\\", trimmed);
                let like_pattern = format!("{}%", prefix_with_slash);
                let nested_like = format!("{}%\\%\\%", prefix_with_slash);
                let start_char_idx = (prefix_with_slash.chars().count() + 1) as i64;
                let mut stmt = conn.prepare(
                    r#"
                    SELECT file_hash, file_name, file_path, file_size, mime_type, modified_at, 1.0 as rank, thumbnail_file
                    FROM files
                    WHERE (file_path LIKE ?1 AND file_path NOT LIKE ?5) OR file_path = ?2
                    ORDER BY CASE WHEN instr(substr(file_path, ?4), '\') = 0 THEN 0 ELSE 1 END ASC, modified_at DESC
                    LIMIT ?3
                    "#,
                )?;
                let rows = stmt.query_map(
                    params![like_pattern, trimmed, limit as i64, start_char_idx, nested_like],
                    |row| Self::map_search_result_row(row, node_id, node_name),
                )?;
                for r in rows.flatten() {
                    results.push(r);
                }
            } else {
                let mut stmt = conn.prepare(
                    r#"
                    SELECT file_hash, file_name, file_path, file_size, mime_type, modified_at, 1.0 as rank, thumbnail_file
                    FROM files
                    ORDER BY modified_at DESC
                    LIMIT ?1
                    "#,
                )?;
                let rows = stmt.query_map(params![limit as i64], |row| {
                    Self::map_search_result_row(row, node_id, node_name)
                })?;
                for r in rows.flatten() {
                    results.push(r);
                }
            }
            return Ok(results);
        }

        // 场景 2：有搜索关键词，执行全文检索与目录联动
        let fts_query = format!("{}*", clean_query.replace('"', "").replace('*', ""));
        let stmt_res = if let Some(ref dir) = norm_dir {
            let trimmed = dir.trim_end_matches('\\');
            let like_pattern = format!("{}\\%", trimmed);
            conn.prepare(
                r#"
                SELECT f.file_hash, f.file_name, f.file_path, f.file_size, f.mime_type, f.modified_at,
                       bm25(files_fts) as rank, f.thumbnail_file
                FROM files_fts
                JOIN files f ON f.file_path = files_fts.file_path
                WHERE files_fts MATCH ?1 AND (f.file_path LIKE ?2 OR f.file_path = ?3)
                ORDER BY rank
                LIMIT ?4
                "#,
            )
            .map(|s| (s, Some((like_pattern, trimmed.to_string()))))
        } else {
            conn.prepare(
                r#"
                SELECT f.file_hash, f.file_name, f.file_path, f.file_size, f.mime_type, f.modified_at,
                       bm25(files_fts) as rank, f.thumbnail_file
                FROM files_fts
                JOIN files f ON f.file_path = files_fts.file_path
                WHERE files_fts MATCH ?1
                ORDER BY rank
                LIMIT ?2
                "#,
            )
            .map(|s| (s, None))
        };

        let mut fts_success = false;
        if let Ok((mut s, maybe_dir)) = stmt_res {
            if let Some((ref pat, ref exact)) = maybe_dir {
                if let Ok(rows) = s.query_map(params![fts_query, pat, exact, limit as i64], |row| {
                    Self::map_search_result_row(row, node_id, node_name)
                }) {
                    for r in rows.flatten() {
                        results.push(r);
                    }
                    if !results.is_empty() {
                        fts_success = true;
                    }
                }
            } else {
                if let Ok(rows) = s.query_map(params![fts_query, limit as i64], |row| {
                    Self::map_search_result_row(row, node_id, node_name)
                }) {
                    for r in rows.flatten() {
                        results.push(r);
                    }
                    if !results.is_empty() {
                        fts_success = true;
                    }
                }
            }
        }

        if !fts_success {
            // Fallback to LIKE
            let like_query = format!("%{}%", clean_query);
            if let Some(ref dir) = norm_dir {
                let trimmed = dir.trim_end_matches('\\');
                let like_dir = format!("{}\\%", trimmed);
                let mut fallback = conn.prepare(
                    r#"
                    SELECT file_hash, file_name, file_path, file_size, mime_type, modified_at, 1.0 as rank, thumbnail_file
                    FROM files
                    WHERE (file_name LIKE ?1 OR file_path LIKE ?1)
                      AND (file_path LIKE ?2 OR file_path = ?3)
                    LIMIT ?4
                    "#,
                )?;
                let rows = fallback.query_map(params![like_query, like_dir, trimmed, limit as i64], |row| {
                    Self::map_search_result_row(row, node_id, node_name)
                })?;
                for r in rows.flatten() {
                    results.push(r);
                }
            } else {
                let mut fallback = conn.prepare(
                    r#"
                    SELECT file_hash, file_name, file_path, file_size, mime_type, modified_at, 1.0 as rank, thumbnail_file
                    FROM files
                    WHERE file_name LIKE ?1 OR file_path LIKE ?1
                    LIMIT ?2
                    "#,
                )?;
                let rows = fallback.query_map(params![like_query, limit as i64], |row| {
                    Self::map_search_result_row(row, node_id, node_name)
                })?;
                for r in rows.flatten() {
                    results.push(r);
                }
            }
        }

        results.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
        results.truncate(limit);

        Ok(results)
    }

    /// 联合检索所有已启用的外部挂载存储（WebDAV / 百度网盘 / 阿里云盘）中的文件记录
    pub fn search_mounted_files_internal(
        conn: &Connection,
        query: &str,
        limit: usize,
    ) -> Result<Vec<SearchResultItem>> {
        let clean_query = query.trim();
        if clean_query.is_empty() {
            return Ok(Vec::new());
        }

        let like_query = format!("%{}%", clean_query);
        let mut stmt = conn.prepare(
            r#"
            SELECT 
                mf.virtual_hash,
                mf.file_name,
                mf.relative_path,
                mf.file_size,
                mf.mime_type,
                mf.modified_at,
                mf.thumbnail_file,
                sm.mount_id,
                sm.name,
                sm.protocol
            FROM mounted_files mf
            JOIN storage_mounts sm ON mf.mount_id = sm.mount_id
            WHERE mf.is_dir = 0 AND sm.is_enabled = 1 AND sm.allow_index_search = 1
              AND (mf.file_name LIKE ?1 OR mf.relative_path LIKE ?1)
            ORDER BY mf.modified_at DESC
            LIMIT ?2
            "#,
        )?;

        let rows = stmt.query_map(params![like_query, limit as i64], |row| {
            let vhash: String = row.get(0)?;
            let file_name: String = row.get(1)?;
            let rel_path: String = row.get(2)?;
            let file_size: i64 = row.get(3)?;
            let mime_type: String = row.get(4)?;
            let modified_at: i64 = row.get(5)?;
            let thumb_file: Option<String> = row.get(6)?;
            let mount_id: String = row.get(7)?;
            let mount_name: String = row.get(8)?;
            let protocol: String = row.get(9)?;

            let is_media = mime_type.starts_with("image/") || mime_type.starts_with("video/") || mime_type.starts_with("audio/");
            let encoded_path: String = url::form_urlencoded::byte_serialize(rel_path.as_bytes()).collect();

            let thumbnail_url = if is_media {
                match &thumb_file {
                    Some(t) if !t.is_empty() && t != "FAILED" && t != "none" => Some(format!("/static/thumbnails/{}", t)),
                    _ => Some(format!("/api/v1/mounts/{}/thumbnail?path={}", mount_id, encoded_path)),
                }
            } else {
                None
            };

            let download_url = Some(format!("/api/v1/mounts/{}/raw?path={}", mount_id, encoded_path));
            let source_node_id = format!("mount:{}", mount_id);
            let proto_display = match protocol.as_str() {
                "webdav" => "WebDAV",
                "baidu" => "百度网盘",
                "aliyun" | "aliyundrive" | "alipan" => "阿里云盘",
                _ => "云存储",
            };
            let source_node_name = format!("{} ({})", mount_name, proto_display);

            let score = if file_name.eq_ignore_ascii_case(clean_query) {
                1.0
            } else if file_name.to_lowercase().contains(&clean_query.to_lowercase()) {
                0.85
            } else {
                0.6
            };

            Ok(SearchResultItem {
                file_hash: vhash,
                file_name,
                file_path: format!("mount://{}/{}", mount_id, rel_path.trim_start_matches('/')),
                file_size: file_size as u64,
                mime_type,
                source_node_id,
                source_node_name,
                score,
                snippet: None,
                created_at: Some(
                    chrono::DateTime::from_timestamp_millis(modified_at)
                        .map(|d| d.to_rfc3339())
                        .unwrap_or_default(),
                ),
                thumbnail_url,
                download_url,
                music_meta: None,
                movie_title: None,
                has_lyrics: None,
                image_width: None,
                image_height: None,
                photo_meta: None,
                source_kind: Some("mounted".to_string()),
                is_dir: Some(false),
            })
        })?;

        let mut list = Vec::new();
        for r in rows.flatten() {
            list.push(r);
        }
        Ok(list)
    }

    fn map_search_result_row(
        row: &rusqlite::Row,
        node_id: &str,
        node_name: &str,
    ) -> rusqlite::Result<SearchResultItem> {
        let hash: String = row.get(0)?;
        let name: String = row.get(1)?;
        let path: String = row.get(2)?;
        let size: i64 = row.get(3)?;
        let mime: String = row.get(4)?;
        let modified: i64 = row.get(5)?;
        let rank: f64 = row.get(6)?;
        let thumb_file: Option<String> = row.get(7)?;

        // 图片、视频、音频拥有缩略图/专辑封面通道；非多媒体文件坚决返回 None 走主题图标契约
        let is_media = mime.starts_with("image/") || mime.starts_with("video/") || mime.starts_with("audio/");
        let thumbnail_url = if is_media {
            match &thumb_file {
                Some(t) if !t.is_empty() && t != "FAILED" && t != "none" => Some(format!("/static/thumbnails/{}", t)),
                Some(t) if t == "FAILED" || t == "none" => None,
                _ => Some(format!("/api/v1/files/{}/thumbnail", hash)),
            }
        } else {
            None
        };

        Ok(SearchResultItem {
            file_hash: hash.clone(),
            file_name: name,
            file_path: path,
            file_size: size as u64,
            mime_type: mime,
            source_node_id: node_id.to_string(),
            source_node_name: node_name.to_string(),
            score: (-rank) as f32,
            snippet: None,
            created_at: Some(
                chrono::DateTime::from_timestamp_millis(modified)
                    .map(|d| d.to_rfc3339())
                    .unwrap_or_default(),
            ),
            thumbnail_url,
            download_url: Some(format!("/api/v1/files/{}/download", hash)),
            music_meta: None,
            movie_title: None,
            has_lyrics: None,
            image_width: None,
            image_height: None,
            photo_meta: None,
            source_kind: Some("deep_indexed".to_string()),
            is_dir: Some(false),
        })
    }

    pub fn count_files(conn: &Connection) -> Result<u64> {
        let mut stmt = conn.prepare("SELECT COUNT(*) FROM files")?;
        let count: i64 = stmt.query_row([], |r| r.get(0))?;
        Ok(count as u64)
    }

    pub fn upsert_peer(conn: &Connection, peer: &mesh_protocol::capability::NodeInfo) -> Result<()> {
        let caps_json = serde_json::to_string(&peer.capabilities).unwrap_or_default();
        let ips_json = serde_json::to_string(&peer.candidate_ips).unwrap_or_default();
        // 确保无论网卡/MAC地址是否变动，同一 node_id 的历史过期记录都被彻底清理替换
        let _ = conn.execute("DELETE FROM peers WHERE node_id = ?1", params![peer.node_id]);
        conn.execute(
            r#"
            INSERT INTO peers (mac_address, node_id, name, ip, port, os, capabilities_json, candidate_ips_json, last_seen_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            ON CONFLICT(mac_address, node_id) DO UPDATE SET
                name = excluded.name,
                ip = excluded.ip,
                port = excluded.port,
                os = excluded.os,
                capabilities_json = excluded.capabilities_json,
                candidate_ips_json = excluded.candidate_ips_json,
                last_seen_at = excluded.last_seen_at
            "#,
            params![
                peer.mac_address,
                peer.node_id,
                peer.name,
                peer.ip,
                peer.port as i64,
                peer.os,
                caps_json,
                ips_json,
                peer.last_seen_unix_ms,
            ],
        )?;
        Ok(())
    }

    pub fn delete_peer(conn: &Connection, node_id: &str) -> Result<()> {
        conn.execute("DELETE FROM peers WHERE node_id = ?1", rusqlite::params![node_id])?;
        Ok(())
    }

    pub fn list_persistent_peers(conn: &Connection) -> Result<Vec<mesh_protocol::capability::NodeInfo>> {
        let mut stmt = conn.prepare(
            "SELECT mac_address, node_id, name, ip, port, os, capabilities_json, candidate_ips_json, last_seen_at FROM peers ORDER BY last_seen_at DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            let mac: String = row.get(0)?;
            let node_id: String = row.get(1)?;
            let name: String = row.get(2)?;
            let ip: String = row.get(3)?;
            let port: i64 = row.get(4)?;
            let os: String = row.get(5)?;
            let caps_json: String = row.get(6)?;
            let ips_json: Option<String> = row.get(7).ok();
            let last_seen: i64 = row.get(8)?;

            let caps = serde_json::from_str(&caps_json).unwrap_or_default();
            let candidate_ips = ips_json
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();

            Ok(mesh_protocol::capability::NodeInfo {
                node_id,
                name,
                ip,
                candidate_ips,
                port: port as u16,
                mac_address: mac,
                version: env!("CARGO_PKG_VERSION").to_string(),
                os,
                capabilities: caps,
                last_seen_unix_ms: last_seen,
            })
        })?;

        let mut list = Vec::new();
        for r in rows.flatten() {
            list.push(r);
        }
        Ok(list)
    }

    pub fn get_setting(conn: &Connection, key: &str) -> Result<Option<String>> {
        let mut stmt = conn.prepare("SELECT value FROM kv_settings WHERE key = ?1")?;
        let mut rows = stmt.query(params![key])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row.get(0)?))
        } else {
            Ok(None)
        }
    }

    pub fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<()> {
        conn.execute(
            r#"
            INSERT INTO kv_settings (key, value) VALUES (?1, ?2)
            ON CONFLICT(key) DO UPDATE SET value = excluded.value
            "#,
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_theme_config(conn: &Connection, theme_id: &str) -> Result<Option<String>> {
        let mut stmt = conn.prepare("SELECT config_json FROM theme_configs WHERE theme_id = ?1")?;
        let mut rows = stmt.query(params![theme_id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(row.get(0)?))
        } else {
            Ok(None)
        }
    }

    pub fn ensure_theme_config(
        conn: &Connection,
        theme_id: &str,
        config_json: &str,
    ) -> Result<()> {
        conn.execute(
            "INSERT INTO theme_configs (theme_id, config_json, updated_at)
             VALUES (?1, ?2, ?3) ON CONFLICT(theme_id) DO NOTHING",
            params![theme_id, config_json, chrono::Utc::now().timestamp_millis()],
        )?;
        Ok(())
    }

    pub fn set_theme_config(
        conn: &Connection,
        theme_id: &str,
        config_json: &str,
        is_active: Option<bool>,
    ) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        let transaction = conn.unchecked_transaction()?;
        if is_active == Some(true) {
            transaction.execute("UPDATE theme_configs SET is_active = 0 WHERE is_active = 1", [])?;
        }
        transaction.execute(
            r#"
            INSERT INTO theme_configs (theme_id, config_json, is_active, updated_at)
            VALUES (?1, ?2, COALESCE(?3, 0), ?4)
            ON CONFLICT(theme_id) DO UPDATE SET
                config_json = excluded.config_json,
                is_active = COALESCE(?3, theme_configs.is_active),
                updated_at = excluded.updated_at
            "#,
            params![theme_id, config_json, is_active, now],
        )?;
        transaction.commit()?;
        Ok(())
    }

    pub fn get_active_theme_config(conn: &Connection) -> Result<Option<(String, String)>> {
        let mut stmt = conn.prepare("SELECT theme_id, config_json FROM theme_configs WHERE is_active = 1 LIMIT 1")?;
        let mut rows = stmt.query([])?;
        if let Some(row) = rows.next()? {
            Ok(Some((row.get(0)?, row.get(1)?)))
        } else {
            Ok(None)
        }
    }

    pub fn set_peer_remark(conn: &Connection, peer_id: &str, remark: &str) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        let trimmed = remark.trim();
        if trimmed.is_empty() {
            conn.execute("DELETE FROM peer_remarks WHERE peer_id = ?1", params![peer_id])?;
        } else {
            conn.execute(
                r#"
                INSERT INTO peer_remarks (peer_id, remark, updated_at)
                VALUES (?1, ?2, ?3)
                ON CONFLICT(peer_id) DO UPDATE SET
                    remark = excluded.remark,
                    updated_at = excluded.updated_at
                "#,
                params![peer_id, trimmed, now],
            )?;
        }
        Ok(())
    }

    pub fn get_peer_remarks(conn: &Connection) -> Result<std::collections::HashMap<String, String>> {
        let mut stmt = conn.prepare("SELECT peer_id, remark FROM peer_remarks")?;
        let rows = stmt.query_map([], |row| {
            let id: String = row.get(0)?;
            let rem: String = row.get(1)?;
            Ok((id, rem))
        })?;
        let mut map = std::collections::HashMap::new();
        for r in rows {
            if let Ok((id, rem)) = r {
                map.insert(id, rem);
            }
        }
        Ok(map)
    }

    pub fn get_shared_directories(conn: &Connection) -> Result<Vec<String>> {
        let mut stmt = conn.prepare("SELECT path FROM shared_dirs WHERE enabled = 1 ORDER BY path ASC")?;
        let rows = stmt.query_map([], |row| row.get(0))?;
        let mut dirs = Vec::new();
        for r in rows.flatten() {
            dirs.push(r);
        }
        Ok(dirs)
    }

    /// 统一路径规范化：斜杠替换为 \\，去除末尾斜杠，转为全小写（Windows）
    pub fn normalize_path_for_compare(path: &str) -> String {
        Self::normalize_dir_path(path).to_lowercase()
    }

    /// 判定 child 是否为 parent 的子路径（严格包含，parent != child）
    pub fn is_subpath(parent: &str, child: &str) -> bool {
        let norm_parent = Self::normalize_path_for_compare(parent);
        let norm_child = Self::normalize_path_for_compare(child);
        if norm_parent.is_empty() || norm_child.is_empty() || norm_parent == norm_child {
            return false;
        }
        let prefix = format!("{}\\", norm_parent);
        norm_child.starts_with(&prefix)
    }

    pub fn add_shared_directory(conn: &Connection, path: &str, name: &str) -> Result<Vec<String>> {
        Self::add_managed_directory(conn, path, name, true)
    }

    /// Add a managed root directory (either LAN-shared when `is_shared=true` or private local-indexed when `is_shared=false`).
    pub fn add_managed_directory(
        conn: &Connection,
        path: &str,
        name: &str,
        is_shared: bool,
    ) -> Result<Vec<String>> {
        // 1. 获取现有受管目录，进行同路径与父子包含关系校验
        let existing_dirs = Self::get_all_shared_directories(conn).unwrap_or_default();
        let norm_new = Self::normalize_path_for_compare(path);

        // 同路径校验：防止将已共享目录误降级为仅本机解析，或重复添加
        for dir in &existing_dirs {
            if Self::normalize_path_for_compare(&dir.path) == norm_new {
                if !is_shared && dir.is_shared {
                    anyhow::bail!(
                        "该目录【{}】已开启局域网共享（自动包含深度解析），无需重复添加",
                        dir.name
                    );
                }
                if !is_shared && !dir.is_shared {
                    anyhow::bail!(
                        "该目录【{}】已在深度解析目录中，无需重复添加",
                        dir.name
                    );
                }
                if is_shared && dir.is_shared {
                    anyhow::bail!(
                        "该目录【{}】已在局域网共享目录中，无需重复添加",
                        dir.name
                    );
                }
                // 仅允许：原本是仅本机深度解析 -> 平滑升级为局域网共享
                conn.execute(
                    "UPDATE shared_dirs SET enabled = 1, name = ?1, is_shared = 1 WHERE path = ?2",
                    params![name, dir.path],
                )?;
                return Ok(Vec::new());
            }
        }

        // 漏洞修复 A：新路径是否已被现有的某个受管目录所包含
        for dir in &existing_dirs {
            if Self::is_subpath(&dir.path, path) {
                if dir.is_shared {
                    anyhow::bail!(
                        "添加失败：该路径已被现有的共享目录【{}】所包含（自动包含深度解析），无需重复添加",
                        dir.name
                    );
                } else {
                    anyhow::bail!(
                        "添加失败：该路径已被现有的深度解析目录【{}】所包含，无需重复添加",
                        dir.name
                    );
                }
            }
        }

        // 漏洞修复 B：新路径是否包含了现有的某些子受管目录
        // 若当前要添加的是仅本机深度解析目录，绝不允许吞掉下面已开启局域网共享的子目录
        if !is_shared {
            for dir in &existing_dirs {
                if dir.is_shared && Self::is_subpath(path, &dir.path) {
                    anyhow::bail!(
                        "添加失败：该目录下包含已开启局域网共享的子目录【{}】，无法作为仅本机深度解析目录覆盖",
                        dir.name
                    );
                }
            }
        }

        let mut absorbed_paths = Vec::new();
        for dir in &existing_dirs {
            if Self::is_subpath(path, &dir.path) {
                let _ = Self::remove_shared_directory(conn, &dir.path);
                absorbed_paths.push(dir.path.clone());
            }
        }

        conn.execute(
            r#"
            INSERT INTO shared_dirs (path, name, enabled, watch, is_shared)
            VALUES (?1, ?2, 1, 1, ?3)
            ON CONFLICT(path) DO UPDATE SET enabled = 1, name = ?2, is_shared = ?3
            "#,
            params![path, name, if is_shared { 1 } else { 0 }],
        )?;
        Ok(absorbed_paths)
    }

    pub fn update_shared_directory_visibility(
        conn: &Connection,
        path: &str,
        is_shared: bool,
    ) -> Result<bool> {
        let target_norm = Self::normalize_path_for_compare(path);
        let existing_dirs = Self::get_all_shared_directories(conn).unwrap_or_default();
        let val = if is_shared { 1 } else { 0 };

        for dir in existing_dirs {
            if dir.path == path || Self::normalize_path_for_compare(&dir.path) == target_norm {
                let rows = conn.execute(
                    "UPDATE shared_dirs SET is_shared = ?1 WHERE path = ?2",
                    params![val, dir.path],
                )?;
                return Ok(rows > 0);
            }
        }

        let rows = conn.execute(
            "UPDATE shared_dirs SET is_shared = ?1 WHERE path = ?2",
            params![val, path],
        )?;
        Ok(rows > 0)
    }

    pub fn remove_shared_directory(conn: &Connection, path: &str) -> Result<()> {
        conn.execute("DELETE FROM shared_dirs WHERE path = ?1", params![path])?;
        Ok(())
    }

    /// 清理指定共享目录对应的全部索引记录（files / FTS / 知识库 / 媒体元数据）及磁盘缩略图文件。
    /// 会自动保留仍被其它共享目录引用的相同 file_hash，避免误删跨目录复用的缩略图与文档索引。
    pub fn purge_directory_index_and_thumbnails(
        content_conn: &Connection,
        dir_path: &str,
        thumb_dir: &Path,
    ) -> Result<(usize, usize)> {
        let trimmed = dir_path.trim().trim_end_matches(['\\', '/']);
        if trimmed.is_empty() {
            return Ok((0, 0));
        }
        let like_backslash = format!("{}\\%", trimmed);
        let like_slash = format!("{}/%", trimmed);

        content_conn.execute_batch(
            "CREATE TEMP TABLE IF NOT EXISTS _purge_candidates (file_hash TEXT, thumbnail_file TEXT);
             DELETE FROM _purge_candidates;",
        )?;

        content_conn.execute(
            "INSERT INTO _purge_candidates (file_hash, thumbnail_file)
             SELECT DISTINCT file_hash, thumbnail_file FROM files
             WHERE file_path LIKE ?1 OR file_path LIKE ?2 OR file_path = ?3",
            params![like_backslash, like_slash, trimmed],
        )?;

        let deleted_files = content_conn.execute(
            "DELETE FROM files WHERE file_path LIKE ?1 OR file_path LIKE ?2 OR file_path = ?3",
            params![like_backslash, like_slash, trimmed],
        )?;
        let _ = content_conn.execute(
            "DELETE FROM files_fts WHERE file_path LIKE ?1 OR file_path LIKE ?2 OR file_path = ?3",
            params![like_backslash, like_slash, trimmed],
        );
        let _ = content_conn.execute(
            "DELETE FROM directories WHERE dir_path LIKE ?1 OR dir_path LIKE ?2 OR dir_path = ?3",
            params![like_backslash, like_slash, trimmed],
        );
        let _ = content_conn.execute(
            "DELETE FROM discovered_media_dirs WHERE dir_path LIKE ?1 OR dir_path LIKE ?2 OR dir_path = ?3",
            params![like_backslash, like_slash, trimmed],
        );
        let _ = content_conn.execute(
            "DELETE FROM music_enrich_tasks WHERE file_path LIKE ?1 OR file_path LIKE ?2 OR file_path = ?3",
            params![like_backslash, like_slash, trimmed],
        );

        // 剔除仍在其它共享目录中被引用的 file_hash，确保跨目录去重安全
        let _ = content_conn.execute(
            "DELETE FROM _purge_candidates WHERE file_hash IN (SELECT file_hash FROM files)",
            [],
        );

        // 收集待删除的孤立哈希及物理缩略图文件名
        let mut thumb_targets: Vec<(String, Option<String>)> = Vec::new();
        let mut orphan_hashes: Vec<String> = Vec::new();
        {
            let mut stmt = content_conn.prepare(
                "SELECT DISTINCT file_hash, thumbnail_file FROM _purge_candidates",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })?;
            for (h, tf) in rows.flatten() {
                orphan_hashes.push(h.clone());
                thumb_targets.push((h, tf));
            }
        }

        // 清理孤立的知识库资产（正文、FTS、卡片、主题成员、空主题及 SAG 超边）与媒体元数据
        let _ = Self::purge_kb_assets_for_hashes(content_conn, &orphan_hashes);
        let _ = content_conn.execute(
            "DELETE FROM file_ai_metadata WHERE file_hash IN (SELECT file_hash FROM _purge_candidates)",
            [],
        );
        let _ = content_conn.execute(
            "DELETE FROM photo_metadata WHERE file_hash IN (SELECT file_hash FROM _purge_candidates)",
            [],
        );
        let _ = content_conn.execute(
            "DELETE FROM movie_metadata WHERE file_hash IN (SELECT file_hash FROM _purge_candidates)",
            [],
        );

        let _ = content_conn.execute("DROP TABLE IF EXISTS _purge_candidates", []);

        // 清理磁盘上的缩略图文件
        let mut deleted_thumbs = 0usize;
        for (hash, thumb_file) in thumb_targets {
            if let Some(tf) = thumb_file {
                let tf_trim = tf.trim();
                if !tf_trim.is_empty() && tf_trim != "none" && tf_trim != "FAILED" {
                    let p = thumb_dir.join(tf_trim);
                    if p.exists() && std::fs::remove_file(&p).is_ok() {
                        deleted_thumbs += 1;
                    }
                }
            }
            for suffix in [".jpg", ".webp", "_hd.jpg", "_hd.webp"] {
                let p = thumb_dir.join(format!("{}{}", hash, suffix));
                if p.exists() && std::fs::remove_file(&p).is_ok() {
                    deleted_thumbs += 1;
                }
            }
        }

        Ok((deleted_files, deleted_thumbs))
    }

    pub fn get_all_shared_directories(
        conn: &Connection,
    ) -> Result<Vec<mesh_protocol::rest::SharedDirectoryConfig>> {
        let mut stmt = conn.prepare(
            "SELECT path, name, enabled, watch, is_writable, write_mode, allowed_macs, COALESCE(filter_config, '{}'), COALESCE(is_shared, 1) FROM shared_dirs ORDER BY path ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let path: String = row.get(0)?;
            let name: String = row.get(1)?;
            let enabled: bool = row.get::<_, i64>(2)? == 1;
            let watch: bool = row.get::<_, i64>(3)? == 1;
            let is_writable: bool = row.get::<_, i64>(4)? == 1;
            let write_mode: String = row.get(5)?;
            let allowed_macs_json: String = row.get(6)?;
            let filter_config_json: String = row.get(7)?;
            let is_shared: bool = row.get::<_, i64>(8)? == 1;
            let allowed_macs: Vec<String> =
                serde_json::from_str(&allowed_macs_json).unwrap_or_default();
            let filter: mesh_protocol::rest::ShareFilterConfig =
                serde_json::from_str(&filter_config_json).unwrap_or_default();

            Ok(mesh_protocol::rest::SharedDirectoryConfig {
                path,
                name,
                enabled,
                watch,
                is_shared,
                is_read_only: !is_writable,
                is_writable,
                write_mode,
                allowed_macs,
                filter,
            })
        })?;

        let mut raw_list = Vec::new();
        for r in rows.flatten() {
            raw_list.push(r);
        }

        // 历史数据与多重防护：过滤掉任何被其它共享目录所包含的子条目（保留最小根集）
        let mut list: Vec<mesh_protocol::rest::SharedDirectoryConfig> = Vec::new();
        for item in raw_list {
            let is_sub = list.iter().any(|existing| Self::is_subpath(&existing.path, &item.path));
            if !is_sub {
                // 如果当前项是已有项的父级，替换已有项
                list.retain(|existing| !Self::is_subpath(&item.path, &existing.path));
                list.push(item);
            }
        }

        Ok(list)
    }

    pub fn update_shared_directory_filter(
        conn: &Connection,
        path: &str,
        filter: &mesh_protocol::rest::ShareFilterConfig,
    ) -> Result<bool> {
        let filter_json = serde_json::to_string(filter)?;
        let rows_affected = conn.execute(
            r#"
            UPDATE shared_dirs
            SET filter_config = ?1
            WHERE path = ?2
            "#,
            params![filter_json, path],
        )?;
        Ok(rows_affected > 0)
    }

    pub fn clean_filtered_files_in_share(
        conn: &Connection,
        share_path: &str,
        filter: &mesh_protocol::rest::ShareFilterConfig,
    ) -> Result<usize> {
        use crate::filter::PathFilterMatcher;
        use std::path::Path;

        let norm_share = Self::normalize_dir_path(share_path);
        let share_prefix = format!("{}\\", norm_share);
        let share_root = Path::new(share_path);

        let _ = conn.execute_batch("BEGIN IMMEDIATE;");

        let tx_res: Result<usize> = (|| {
            let mut total_deleted = 0usize;

            // 1. 针对通过 TreeSelect 勾选的排除子目录，直接执行毫秒级前缀 SQL 批量删除
            for sub in &filter.ignored_subdirs {
                let clean_sub = sub.trim().replace('/', "\\").trim_matches('\\').to_string();
                if clean_sub.is_empty() {
                    continue;
                }
                let full_sub = format!("{}\\{}", norm_share, clean_sub);
                let prefix_like = format!("{}\\%", full_sub);
                if let Ok(d1) = conn.execute(
                    "DELETE FROM files WHERE file_path = ?1 OR file_path LIKE ?2",
                    params![full_sub, prefix_like],
                ) {
                    total_deleted += d1;
                }
                let _ = conn.execute(
                    "DELETE FROM files_fts WHERE file_path = ?1 OR file_path LIKE ?2",
                    params![full_sub, prefix_like],
                );
            }

            // 2. 针对常规枚举与自定义 Syncthing 规则过滤项进行匹配并批量清理
            let mut stmt = conn.prepare(
                "SELECT file_path FROM files WHERE file_path = ?1 OR file_path LIKE ?2",
            )?;
            let rows = stmt.query_map(params![norm_share, format!("{}%", share_prefix)], |row| {
                row.get::<_, String>(0)
            })?;

            let mut to_delete = Vec::new();
            for path_str in rows.flatten() {
                let p = Path::new(&path_str);
                if PathFilterMatcher::is_ignored(share_root, p, false, filter) {
                    to_delete.push(path_str);
                }
            }

            if !to_delete.is_empty() {
                if let (Ok(mut del_file_stmt), Ok(mut del_fts_stmt)) = (
                    conn.prepare("DELETE FROM files WHERE file_path = ?1"),
                    conn.prepare("DELETE FROM files_fts WHERE file_path = ?1"),
                ) {
                    for del_path in &to_delete {
                        let _ = del_file_stmt.execute(params![del_path]);
                        let _ = del_fts_stmt.execute(params![del_path]);
                    }
                }
                total_deleted += to_delete.len();
            }

            Ok(total_deleted)
        })();

        match tx_res {
            Ok(total_deleted) => {
                let _ = conn.execute_batch("COMMIT;");
                Ok(total_deleted)
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK;");
                Err(e)
            }
        }
    }

    pub fn update_shared_directory_permission(
        conn: &Connection,
        path: &str,
        is_writable: bool,
        write_mode: &str,
        allowed_macs: &[String],
    ) -> Result<bool> {
        let allowed_macs_json = serde_json::to_string(allowed_macs)?;
        let rows_affected = conn.execute(
            r#"
            UPDATE shared_dirs
            SET is_writable = ?1, write_mode = ?2, allowed_macs = ?3
            WHERE path = ?4
            "#,
            params![
                if is_writable { 1 } else { 0 },
                write_mode,
                allowed_macs_json,
                path
            ],
        )?;
        Ok(rows_affected > 0)
    }

    /// Check if a client MAC has write access to the target directory.
    /// Finds the closest matching shared directory that contains target_path.
    pub fn check_directory_write_permission(
        conn: &Connection,
        target_path: &str,
        client_mac: Option<&str>,
    ) -> Result<Result<String, String>> {
        let dirs = Self::get_all_shared_directories(conn)?;
        let target_norm = std::path::Path::new(target_path)
            .canonicalize()
            .unwrap_or_else(|_| std::path::PathBuf::from(target_path));

        // Find the matching shared directory root
        let mut matched_share = None;
        for dir in &dirs {
            let share_norm = std::path::Path::new(&dir.path)
                .canonicalize()
                .unwrap_or_else(|_| std::path::PathBuf::from(&dir.path));

            if target_norm.starts_with(&share_norm) || target_path == dir.path {
                matched_share = Some(dir.clone());
                break;
            }
        }

        let share = match matched_share {
            Some(s) => s,
            None => {
                // If not specifically in a registered share, but there is at least one writable share, or path is invalid
                return Ok(Err(format!(
                    "Path '{}' is not within any registered shared directory",
                    target_path
                )));
            }
        };

        if !share.is_writable || share.write_mode == "readonly" {
            return Ok(Err(format!(
                "Shared directory '{}' is set to read-only",
                share.name
            )));
        }

        if share.write_mode == "whitelist" {
            let client_mac_cleaned = client_mac
                .map(|m| m.trim().to_uppercase())
                .unwrap_or_default();

            if client_mac_cleaned.is_empty() {
                return Ok(Err(
                    "Client MAC address required for whitelist-protected directory".to_string(),
                ));
            }

            let is_allowed = share
                .allowed_macs
                .iter()
                .any(|m| m.trim().to_uppercase() == client_mac_cleaned);

            if !is_allowed {
                return Ok(Err(format!(
                    "Device MAC '{}' is not authorized to write to '{}'",
                    client_mac_cleaned, share.name
                )));
            }
        }

        Ok(Ok(share.path))
    }

    pub fn insert_transfer_record(conn: &Connection, record: &TransferRecordDto) -> Result<()> {
        conn.execute(
            r#"
            INSERT OR REPLACE INTO transfer_history (
                id, direction, peer_id, peer_name, peer_ip, file_name, file_size, local_path, status, error_msg, created_at, completed_at, group_id, item_type, text_content
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
            "#,
            params![
                record.id,
                record.direction,
                record.peer_id,
                record.peer_name,
                record.peer_ip,
                record.file_name,
                record.file_size as i64,
                record.local_path,
                record.status,
                record.error_msg,
                record.created_at,
                record.completed_at,
                record.group_id,
                record.item_type.clone().unwrap_or_else(|| "file".to_string()),
                record.text_content,
            ],
        )?;
        Ok(())
    }

    pub fn update_transfer_status(
        conn: &Connection,
        id: &str,
        status: &str,
        error_msg: Option<&str>,
        completed_at: Option<i64>,
    ) -> Result<()> {
        conn.execute(
            r#"
            UPDATE transfer_history
            SET status = ?2, error_msg = ?3, completed_at = COALESCE(?4, completed_at)
            WHERE id = ?1
            "#,
            params![id, status, error_msg, completed_at],
        )?;
        Ok(())
    }

    pub fn get_transfer_history(
        conn: &Connection,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<TransferRecordDto>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, direction, peer_id, peer_name, peer_ip, file_name, file_size, local_path, status, error_msg, created_at, completed_at, group_id, item_type, text_content
            FROM transfer_history
            ORDER BY created_at DESC
            LIMIT ?1 OFFSET ?2
            "#,
        )?;

        let rows = stmt.query_map(params![limit as i64, offset as i64], |row| {
            Ok(TransferRecordDto {
                id: row.get(0)?,
                direction: row.get(1)?,
                peer_id: row.get(2)?,
                peer_name: row.get(3)?,
                peer_ip: row.get(4)?,
                file_name: row.get(5)?,
                file_size: row.get::<_, i64>(6)? as u64,
                local_path: row.get(7)?,
                status: row.get(8)?,
                error_msg: row.get(9)?,
                created_at: row.get(10)?,
                completed_at: row.get(11)?,
                group_id: row.get(12)?,
                item_type: row.get(13)?,
                text_content: row.get(14)?,
            })
        })?;

        let mut list = Vec::new();
        for r in rows {
            list.push(r?);
        }
        Ok(list)
    }

    pub fn delete_transfer_history(conn: &Connection, id: &str) -> Result<()> {
        conn.execute("DELETE FROM transfer_history WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn clear_transfer_history(conn: &Connection) -> Result<()> {
        conn.execute("DELETE FROM transfer_history", [])?;
        Ok(())
    }

    /// 获取当前即时文件接收收件箱目录
    /// 1. 优先读取 SQLite settings 表的 inbox_dir；
    /// 2. 若未设置，自动迁移兼容旧的 data/inbox_config.json；
    /// 3. 若均未设置，动态获取操作系统原生下载目录并追加 LanMesh 子目录。
    pub fn get_inbox_directory(conn: &rusqlite::Connection) -> std::path::PathBuf {
        if let Ok(Some(saved)) = Self::get_setting(conn, "inbox_dir") {
            let trimmed = saved.trim();
            if !trimmed.is_empty() {
                return std::path::PathBuf::from(trimmed);
            }
        }

        let candidates = [
            std::path::PathBuf::from("data/inbox_config.json"),
            std::path::PathBuf::from("../data/inbox_config.json"),
            std::path::PathBuf::from("../../data/inbox_config.json"),
        ];

        for cfg in candidates {
            if cfg.exists() {
                if let Ok(content) = std::fs::read_to_string(&cfg) {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                        if let Some(dir_str) = val.get("inbox_dir").and_then(|v| v.as_str()) {
                            let p = std::path::PathBuf::from(dir_str.trim());
                            if !dir_str.trim().is_empty() {
                                let _ = Self::set_setting(conn, "inbox_dir", dir_str.trim());
                                return p;
                            }
                        }
                    }
                }
            }
        }

        Self::resolve_default_inbox_directory()
    }

    /// 解析系统默认的下载目录
    pub fn resolve_default_download_directory() -> std::path::PathBuf {
        dirs::download_dir()
            .or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
            .unwrap_or_else(|| {
                if cfg!(windows) {
                    std::path::PathBuf::from("C:\\Users\\Default\\Downloads")
                } else {
                    std::path::PathBuf::from("/tmp")
                }
            })
    }

    /// 解析系统默认的即时接收收件箱目录（回退到操作系统原生标准 Downloads/LanMesh，非死路径）
    pub fn resolve_default_inbox_directory() -> std::path::PathBuf {
        Self::resolve_default_download_directory().join("LanMesh")
    }


    // =========================================================================
    // 音乐媒体增强任务队列 (Music Enrichment Tasks)
    // =========================================================================

    /// 将音频入队待处理表 (支持防重与非破坏性增量更新)
    pub fn enqueue_music_enrich_task(
        conn: &Connection,
        file_path: &str,
        file_hash: &str,
        file_name: &str,
        artist: &str,
        title: &str,
        needs_cover: bool,
        needs_lyrics: bool,
        priority: i32,
    ) -> Result<bool> {
        let now = chrono::Utc::now().timestamp_millis();
        let rows = conn.execute(
            r#"
            INSERT INTO music_enrich_tasks 
                (file_path, file_hash, file_name, artist, title, needs_cover, needs_lyrics, priority, status, retry_count, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending', 0, ?9, ?9)
            ON CONFLICT(file_path) DO UPDATE SET
                file_hash = excluded.file_hash,
                artist = CASE WHEN excluded.artist != '' THEN excluded.artist ELSE music_enrich_tasks.artist END,
                title = CASE WHEN excluded.title != '' THEN excluded.title ELSE music_enrich_tasks.title END,
                needs_cover = CASE WHEN music_enrich_tasks.status = 'done' AND music_enrich_tasks.needs_cover = 0 THEN 0 ELSE excluded.needs_cover END,
                needs_lyrics = CASE WHEN music_enrich_tasks.status = 'done' AND music_enrich_tasks.needs_lyrics = 0 THEN 0 ELSE excluded.needs_lyrics END,
                priority = MAX(music_enrich_tasks.priority, excluded.priority),
                status = CASE
                    WHEN music_enrich_tasks.status = 'failed' THEN 'pending'
                    WHEN music_enrich_tasks.status = 'done' AND (
                        (excluded.needs_cover = 1 AND music_enrich_tasks.needs_cover = 1) OR
                        (excluded.needs_lyrics = 1 AND music_enrich_tasks.needs_lyrics = 1)
                    ) THEN 'pending'
                    ELSE music_enrich_tasks.status
                END,
                updated_at = excluded.updated_at
            WHERE music_enrich_tasks.status != 'processing'
            "#,
            params![
                file_path,
                file_hash,
                file_name,
                artist,
                title,
                if needs_cover { 1 } else { 0 },
                if needs_lyrics { 1 } else { 0 },
                priority,
                now
            ],
        )?;
        Ok(rows > 0)
    }

    /// 提高指定音频的优先级至 10 (用于当前播放或用户手动点击插队 VIP 消费)
    pub fn boost_music_enrich_task_priority(conn: &Connection, path_or_hash: &str) -> Result<bool> {
        let now = chrono::Utc::now().timestamp_millis();
        let rows = conn.execute(
            r#"
            UPDATE music_enrich_tasks
            SET priority = 10,
                status = CASE WHEN status = 'failed' THEN 'pending' ELSE status END,
                updated_at = ?2
            WHERE (file_path = ?1 OR file_hash = ?1) AND status != 'done'
            "#,
            params![path_or_hash, now],
        )?;
        Ok(rows > 0)
    }

    /// 提取队首待处理任务 (严格单并发消费)
    pub fn fetch_next_pending_music_task(conn: &Connection) -> Result<Option<MusicEnrichTask>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, file_path, file_hash, file_name, artist, title, needs_cover, needs_lyrics, priority, status, retry_count, last_error, created_at, updated_at
            FROM music_enrich_tasks
            WHERE status = 'pending'
            ORDER BY priority DESC, id ASC
            LIMIT 1
            "#,
        )?;

        let mut rows = stmt.query([])?;
        if let Some(row) = rows.next()? {
            Ok(Some(MusicEnrichTask {
                id: row.get(0)?,
                file_path: row.get(1)?,
                file_hash: row.get(2)?,
                file_name: row.get(3)?,
                artist: row.get(4)?,
                title: row.get(5)?,
                needs_cover: row.get::<_, i32>(6)? == 1,
                needs_lyrics: row.get::<_, i32>(7)? == 1,
                priority: row.get(8)?,
                status: row.get(9)?,
                retry_count: row.get(10)?,
                last_error: row.get(11)?,
                created_at: row.get(12)?,
                updated_at: row.get(13)?,
            }))
        } else {
            Ok(None)
        }
    }

    /// 更新任务运行态状态或失败日志
    pub fn update_music_task_status(
        conn: &Connection,
        id: i64,
        status: &str,
        last_error: Option<&str>,
    ) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        if status == "failed" {
            conn.execute(
                r#"
                UPDATE music_enrich_tasks
                SET status = 'failed',
                    retry_count = retry_count + 1,
                    last_error = ?2,
                    updated_at = ?3
                WHERE id = ?1
                "#,
                params![id, last_error, now],
            )?;
        } else {
            conn.execute(
                r#"
                UPDATE music_enrich_tasks
                SET status = ?2,
                    last_error = ?3,
                    updated_at = ?4
                WHERE id = ?1
                "#,
                params![id, status, last_error, now],
            )?;
        }
        Ok(())
    }

    /// 标记任务成功执行完毕
    pub fn mark_music_task_done(conn: &Connection, id: i64) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        conn.execute(
            r#"
            UPDATE music_enrich_tasks
            SET status = 'done',
                last_error = NULL,
                updated_at = ?2
            WHERE id = ?1
            "#,
            params![id, now],
        )?;
        Ok(())
    }

    pub fn list_favorite_tracks(conn: &Connection) -> Result<Vec<FavoriteTrackRecord>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT id, file_path, file_hash, file_name, file_size, mime_type,
                   device_id, device_mac, device_name, device_ip, device_port, device_endpoint, is_local,
                   title, artist, album, thumbnail_url, associated_lrc, has_lyrics, created_at
            FROM favorite_tracks
            ORDER BY created_at DESC
            "#,
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(FavoriteTrackRecord {
                id: r.get(0)?,
                file_path: r.get(1)?,
                file_hash: r.get(2)?,
                file_name: r.get(3)?,
                file_size: r.get::<_, i64>(4)? as u64,
                mime_type: r.get(5)?,
                device_id: r.get(6)?,
                device_mac: r.get(7).unwrap_or_default(),
                device_name: r.get(8)?,
                device_ip: r.get(9)?,
                device_port: r.get::<_, i64>(10)? as u16,
                device_endpoint: r.get(11).unwrap_or_default(),
                is_local: r.get::<_, i64>(12)? != 0,
                title: r.get(13)?,
                artist: r.get(14)?,
                album: r.get(15)?,
                thumbnail_url: r.get(16)?,
                associated_lrc: r.get(17).ok().flatten(),
                has_lyrics: r.get::<_, i64>(18)? != 0,
                created_at: r.get(19)?,
            })
        })?;
        Ok(rows.flatten().collect())
    }

    pub fn upsert_favorite_track(conn: &Connection, rec: &FavoriteTrackRecord) -> Result<()> {
        conn.execute(
            r#"
            INSERT INTO favorite_tracks (
                id, file_path, file_hash, file_name, file_size, mime_type,
                device_id, device_mac, device_name, device_ip, device_port, device_endpoint, is_local,
                title, artist, album, thumbnail_url, associated_lrc, has_lyrics, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)
            ON CONFLICT(id) DO UPDATE SET
                file_hash = excluded.file_hash,
                file_name = excluded.file_name,
                file_size = excluded.file_size,
                device_id = excluded.device_id,
                device_mac = excluded.device_mac,
                device_name = excluded.device_name,
                device_ip = excluded.device_ip,
                device_port = excluded.device_port,
                device_endpoint = excluded.device_endpoint,
                title = excluded.title,
                artist = excluded.artist,
                album = excluded.album,
                thumbnail_url = excluded.thumbnail_url,
                associated_lrc = excluded.associated_lrc,
                has_lyrics = excluded.has_lyrics
            "#,
            params![
                rec.id,
                rec.file_path,
                rec.file_hash,
                rec.file_name,
                rec.file_size as i64,
                rec.mime_type,
                rec.device_id,
                rec.device_mac,
                rec.device_name,
                rec.device_ip,
                rec.device_port as i64,
                rec.device_endpoint,
                if rec.is_local { 1 } else { 0 },
                rec.title,
                rec.artist,
                rec.album,
                rec.thumbnail_url,
                rec.associated_lrc,
                if rec.has_lyrics { 1 } else { 0 },
                rec.created_at,
            ],
        )?;
        Ok(())
    }

    pub fn remove_favorite_track(conn: &Connection, id: &str) -> Result<()> {
        conn.execute("DELETE FROM favorite_tracks WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn list_discovered_media_dirs(
        conn: &Connection,
        media_type: Option<&str>,
    ) -> Result<Vec<DiscoveredMediaDirRecord>> {
        let mut result = Vec::new();
        if let Some(mtype) = media_type {
            let mut stmt = conn.prepare(
                r#"
                SELECT id, dir_path, dir_name, media_type, device_id, device_mac, device_name,
                       device_ip, device_port, device_endpoint, is_local, item_count, cover_url, is_excluded, updated_at, mount_id, is_movie
                FROM discovered_media_dirs
                WHERE media_type = ?1
                ORDER BY updated_at DESC
                "#,
            )?;
            let rows = stmt.query_map(params![mtype], |r| {
                Ok(DiscoveredMediaDirRecord {
                    id: r.get(0)?,
                    dir_path: r.get(1)?,
                    dir_name: r.get(2)?,
                    media_type: r.get(3)?,
                    device_id: r.get(4)?,
                    device_mac: r.get(5).unwrap_or_default(),
                    device_name: r.get(6)?,
                    device_ip: r.get(7)?,
                    device_port: r.get::<_, i64>(8)? as u16,
                    device_endpoint: r.get(9).unwrap_or_default(),
                    is_local: r.get::<_, i64>(10)? != 0,
                    item_count: r.get::<_, i64>(11)? as u64,
                    cover_url: r.get(12).ok().flatten(),
                    is_excluded: r.get::<_, i64>(13).unwrap_or(0) != 0,
                    updated_at: r.get(14)?,
                    mount_id: r.get(15).ok().flatten(),
                    is_movie: r.get::<_, i64>(16).unwrap_or(0) != 0,
                })
            })?;
            result.extend(rows.flatten());
        } else {
            let mut stmt = conn.prepare(
                r#"
                SELECT id, dir_path, dir_name, media_type, device_id, device_mac, device_name,
                       device_ip, device_port, device_endpoint, is_local, item_count, cover_url, is_excluded, updated_at, mount_id, is_movie
                FROM discovered_media_dirs
                ORDER BY updated_at DESC
                "#,
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(DiscoveredMediaDirRecord {
                    id: r.get(0)?,
                    dir_path: r.get(1)?,
                    dir_name: r.get(2)?,
                    media_type: r.get(3)?,
                    device_id: r.get(4)?,
                    device_mac: r.get(5).unwrap_or_default(),
                    device_name: r.get(6)?,
                    device_ip: r.get(7)?,
                    device_port: r.get::<_, i64>(8)? as u16,
                    device_endpoint: r.get(9).unwrap_or_default(),
                    is_local: r.get::<_, i64>(10)? != 0,
                    item_count: r.get::<_, i64>(11)? as u64,
                    cover_url: r.get(12).ok().flatten(),
                    is_excluded: r.get::<_, i64>(13).unwrap_or(0) != 0,
                    updated_at: r.get(14)?,
                    mount_id: r.get(15).ok().flatten(),
                    is_movie: r.get::<_, i64>(16).unwrap_or(0) != 0,
                })
            })?;
            result.extend(rows.flatten());
        }
        Ok(result)
    }

    pub fn upsert_discovered_media_dir(
        conn: &Connection,
        rec: &DiscoveredMediaDirRecord,
    ) -> Result<()> {
        conn.execute(
            r#"
            INSERT INTO discovered_media_dirs (
                id, dir_path, dir_name, media_type, device_id, device_mac, device_name,
                device_ip, device_port, device_endpoint, is_local, item_count, cover_url, is_excluded, updated_at, mount_id, is_movie
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
            ON CONFLICT(id) DO UPDATE SET
                dir_name = excluded.dir_name,
                media_type = excluded.media_type,
                device_id = excluded.device_id,
                device_mac = excluded.device_mac,
                device_name = excluded.device_name,
                device_ip = excluded.device_ip,
                device_port = excluded.device_port,
                device_endpoint = excluded.device_endpoint,
                item_count = CASE WHEN excluded.item_count > 0 THEN excluded.item_count ELSE discovered_media_dirs.item_count END,
                cover_url = COALESCE(excluded.cover_url, discovered_media_dirs.cover_url),
                is_excluded = excluded.is_excluded,
                updated_at = excluded.updated_at,
                mount_id = COALESCE(excluded.mount_id, discovered_media_dirs.mount_id),
                is_movie = excluded.is_movie
            "#,
            params![
                rec.id,
                rec.dir_path,
                rec.dir_name,
                rec.media_type,
                rec.device_id,
                rec.device_mac,
                rec.device_name,
                rec.device_ip,
                rec.device_port as i64,
                rec.device_endpoint,
                if rec.is_local { 1 } else { 0 },
                rec.item_count as i64,
                rec.cover_url,
                if rec.is_excluded { 1 } else { 0 },
                rec.updated_at,
                rec.mount_id,
                if rec.is_movie { 1 } else { 0 },
            ],
        )?;
        Ok(())
    }

    pub fn remove_discovered_media_dir(conn: &Connection, id: &str) -> Result<()> {
        conn.execute("DELETE FROM discovered_media_dirs WHERE id = ?1", params![id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shared_dirs_permissions_and_whitelist() {
        let conn = MeshDatabase::open_in_memory().unwrap();
        let share_path = "E:/files/test_share";

        // 1. Add shared directory
        MeshDatabase::add_shared_directory(&conn, share_path, "test_share").unwrap();

        // Check defaults: writable, mode all
        let res = MeshDatabase::check_directory_write_permission(&conn, share_path, None).unwrap();
        assert!(res.is_ok());

        // 2. Set to read-only
        MeshDatabase::update_shared_directory_permission(
            &conn,
            share_path,
            false,
            "readonly",
            &[],
        ).unwrap();

        let res_ro = MeshDatabase::check_directory_write_permission(&conn, share_path, None).unwrap();
        assert!(res_ro.is_err());
        assert!(res_ro.unwrap_err().contains("read-only"));

        // 3. Set to whitelist
        let allowed_mac = "AA:BB:CC:DD:EE:FF".to_string();
        MeshDatabase::update_shared_directory_permission(
            &conn,
            share_path,
            true,
            "whitelist",
            &[allowed_mac.clone()],
        ).unwrap();

        // 3a. No MAC passed -> Denied
        let res_no_mac = MeshDatabase::check_directory_write_permission(&conn, share_path, None).unwrap();
        assert!(res_no_mac.is_err());

        // 3b. Wrong MAC passed -> Denied
        let res_wrong_mac = MeshDatabase::check_directory_write_permission(&conn, share_path, Some("11:22:33:44:55:66")).unwrap();
        assert!(res_wrong_mac.is_err());

        // 3c. Correct MAC passed (case-insensitive) -> Allowed
        let res_allowed = MeshDatabase::check_directory_write_permission(&conn, share_path, Some("aa:bb:cc:dd:ee:ff")).unwrap();
        assert!(res_allowed.is_ok());

        // 4. Test subpath prevention & parent absorption
        // 4a. is_subpath tests
        assert!(MeshDatabase::is_subpath("E:\\files\\test_share", "E:\\files\\test_share\\sub"));
        assert!(MeshDatabase::is_subpath("e:/files/test_share", "E:\\files\\test_share\\sub\\deep"));
        assert!(!MeshDatabase::is_subpath("E:\\files\\test_share", "E:\\files\\test_share"));
        assert!(!MeshDatabase::is_subpath("E:\\files\\test_share", "E:\\files\\other"));
        assert_eq!(MeshDatabase::normalize_dir_path(r"\\?\E:\视频照片\"), r"E:\视频照片");

        // 4b. Adding subpath when parent exists -> Should fail
        let sub_err = MeshDatabase::add_shared_directory(&conn, "E:/files/test_share/child", "child");
        assert!(sub_err.is_err());
        assert!(sub_err.unwrap_err().to_string().contains("已被现有的共享目录"));

        // 4c. Adding parent when subpath exists -> Should absorb child
        let _ = MeshDatabase::add_shared_directory(&conn, "D:/projects/sub1", "sub1").unwrap();
        let dirs_before = MeshDatabase::get_all_shared_directories(&conn).unwrap();
        assert!(dirs_before.iter().any(|d| d.path == "D:/projects/sub1"));

        let absorbed = MeshDatabase::add_shared_directory(&conn, "D:/projects", "projects").unwrap();
        assert_eq!(absorbed, vec!["D:/projects/sub1"]);
        let dirs_after = MeshDatabase::get_all_shared_directories(&conn).unwrap();
        assert!(dirs_after.iter().any(|d| d.path == "D:/projects"));
        assert!(!dirs_after.iter().any(|d| d.path == "D:/projects/sub1"));
    }

    #[test]
    fn test_managed_directory_visibility_and_private_index() {
        let conn = MeshDatabase::open_in_memory().unwrap();
        let private_path = "E:/Photos/Private";
        let shared_path = "E:/Public/Docs";

        MeshDatabase::add_managed_directory(&conn, private_path, "Private", false).unwrap();
        MeshDatabase::add_shared_directory(&conn, shared_path, "Docs").unwrap();

        let dirs = MeshDatabase::get_all_shared_directories(&conn).unwrap();
        let priv_dir = dirs.iter().find(|d| d.path == private_path).unwrap();
        let pub_dir = dirs.iter().find(|d| d.path == shared_path).unwrap();
        assert!(!priv_dir.is_shared);
        assert!(pub_dir.is_shared);

        // Flip private -> shared
        let updated = MeshDatabase::update_shared_directory_visibility(&conn, private_path, true).unwrap();
        assert!(updated);
        let dirs_after = MeshDatabase::get_all_shared_directories(&conn).unwrap();
        assert!(dirs_after.iter().find(|d| d.path == private_path).unwrap().is_shared);

        // Flip back shared -> private
        let updated2 = MeshDatabase::update_shared_directory_visibility(&conn, private_path, false).unwrap();
        assert!(updated2);
        let dirs_final = MeshDatabase::get_all_shared_directories(&conn).unwrap();
        assert!(!dirs_final.iter().find(|d| d.path == private_path).unwrap().is_shared);

        // Attempting to add an already-shared directory as private must fail and keep it shared
        let err_same = MeshDatabase::add_managed_directory(&conn, shared_path, "Docs", false);
        assert!(err_same.is_err());
        assert!(MeshDatabase::get_all_shared_directories(&conn)
            .unwrap()
            .iter()
            .find(|d| d.path == shared_path)
            .unwrap()
            .is_shared);

        // Attempting to add a child of a shared directory as private must fail
        let err_child = MeshDatabase::add_managed_directory(&conn, "E:/Public/Docs/Sub", "Sub", false);
        assert!(err_child.is_err());

        // Attempting to add a parent of a shared directory as private must fail and keep the shared child intact
        let err_parent = MeshDatabase::add_managed_directory(&conn, "E:/Public", "Public", false);
        assert!(err_parent.is_err());
        assert!(MeshDatabase::get_all_shared_directories(&conn)
            .unwrap()
            .iter()
            .any(|d| d.path == shared_path && d.is_shared));
    }

    #[test]
    fn test_dual_database_initialization_and_migration() {
        let temp_dir = std::env::temp_dir().join(format!("lanmesh_dualdb_test_{}", uuid::Uuid::new_v4()));
        let _ = std::fs::create_dir_all(&temp_dir);
        let data_dir = &temp_dir;

        // 1. 创建模拟旧单库 mesh.sqlite 并写入配置
        let legacy_path = data_dir.join(MeshDatabase::LEGACY_DB_NAME);
        {
            let conn = Connection::open(&legacy_path).unwrap();
            MeshDatabase::init(&conn).unwrap();
            MeshDatabase::set_setting(&conn, "node_name", "TestNode").unwrap();
            MeshDatabase::add_shared_directory(&conn, "E:/test_share", "TestShare").unwrap();
        }

        // 2. 执行自动无损迁移
        MeshDatabase::migrate_legacy_db_if_needed(data_dir).unwrap();

        let core_path = data_dir.join(MeshDatabase::CORE_DB_NAME);
        let content_path = data_dir.join(MeshDatabase::CONTENT_DB_NAME);

        assert!(core_path.exists(), "Core DB must exist after migration");
        assert!(content_path.exists(), "Content DB must exist after migration");

        // 3. 验证核心库中的数据正确承接
        let core_conn = MeshDatabase::open_core(&core_path).unwrap();
        let name = MeshDatabase::get_setting(&core_conn, "node_name").unwrap();
        assert_eq!(name, Some("TestNode".to_string()));

        let shares = MeshDatabase::get_all_shared_directories(&core_conn).unwrap();
        assert!(shares.iter().any(|s| s.path == "E:/test_share"));

        // 4. 验证内容库可独立连接并在 WAL 只读模式下并发查询
        let content_reader = MeshDatabase::open_content_reader(&content_path).unwrap();
        let files_count = MeshDatabase::count_direct_files(&content_reader, "E:\\test_share").unwrap();
        assert_eq!(files_count, 0);

        // 5. 清理临时测试目录
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_lock_conn_safe_recovers_poison_and_uncommitted_tx() {
        let conn = Connection::open_in_memory().unwrap();
        let mutex = std::sync::Arc::new(std::sync::Mutex::new(conn));

        let m_clone = mutex.clone();
        let handle = std::thread::spawn(move || {
            let guard = m_clone.lock().unwrap();
            guard.execute_batch("BEGIN IMMEDIATE;").unwrap();
            panic!("simulated panic while holding uncommitted transaction");
        });
        assert!(handle.join().is_err());
        assert!(mutex.is_poisoned());

        // lock_conn_safe must recover, clear poison, and roll back the uncommitted transaction
        {
            let guard = lock_conn_safe(&mutex);
            assert!(guard.is_autocommit());
        }
        assert!(!mutex.is_poisoned());
        // Subsequent normal lock should succeed without Err(PoisonError)
        assert!(mutex.lock().is_ok());
    }

    #[test]
    fn test_unix_paths_existing_meta_and_remove_directory_tree() {
        let conn = MeshDatabase::open_in_memory().unwrap();

        MeshDatabase::upsert_file(
            &conn,
            "hash_a",
            "/Users/hamburger/Documents/a.txt",
            "a.txt",
            128,
            "text/plain",
            1700000000000,
            None,
        )
        .unwrap();
        MeshDatabase::upsert_file(
            &conn,
            "hash_b",
            "/Users/hamburger/Documents/sub/b.txt",
            "b.txt",
            256,
            "text/plain",
            1700000000001,
            None,
        )
        .unwrap();

        let meta = MeshDatabase::get_existing_files_meta(&conn, "/Users/hamburger/Documents").unwrap();
        assert_eq!(meta.len(), 2);
        assert!(meta.contains_key("/Users/hamburger/Documents/a.txt"));
        assert!(meta.contains_key("/Users/hamburger/Documents/sub/b.txt"));

        // Removing with either forward-slash or normalized backslash path should remove the subtree
        let removed = MeshDatabase::remove_directory_tree(&conn, "\\Users\\hamburger\\Documents\\sub").unwrap();
        assert_eq!(removed, 1);

        let meta_after = MeshDatabase::get_existing_files_meta(&conn, "/Users/hamburger/Documents").unwrap();
        assert_eq!(meta_after.len(), 1);
        assert!(meta_after.contains_key("/Users/hamburger/Documents/a.txt"));
    }
}
