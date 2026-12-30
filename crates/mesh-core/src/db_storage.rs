use anyhow::Result;
use mesh_protocol::rest::{MountedFileDto, PhotoGeoPointDto, StorageMountDto};
use rusqlite::{params, Connection};

use crate::db::MeshDatabase;

/// 标准化挂载点内的逻辑相对路径，始终以 '/' 开头且使用正斜杠
pub fn normalize_mounted_path(path: &str) -> String {
    let norm = path.replace('\\', "/");
    let trimmed = norm.trim();
    if trimmed.is_empty() || trimmed == "/" {
        return "/".to_string();
    }
    let with_prefix = if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{}", trimmed)
    };
    if with_prefix.len() > 1 && with_prefix.ends_with('/') {
        with_prefix.trim_end_matches('/').to_string()
    } else {
        with_prefix
    }
}

/// 提取挂载路径的父目录路径
pub fn extract_mounted_parent(path: &str) -> String {
    let norm = normalize_mounted_path(path);
    if norm == "/" {
        return "/".to_string();
    }
    match norm.rfind('/') {
        Some(0) => "/".to_string(),
        Some(idx) => norm[..idx].to_string(),
        None => "/".to_string(),
    }
}

impl MeshDatabase {
    /// 初始化外部网络存储挂载表结构与索引
    pub fn init_storage_mount_tables(conn: &Connection) -> Result<()> {
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS storage_mounts (
                mount_id             TEXT PRIMARY KEY,
                name                 TEXT NOT NULL,
                protocol             TEXT NOT NULL,
                endpoint_url         TEXT NOT NULL,
                root_path            TEXT NOT NULL DEFAULT '/',
                auth_type            TEXT NOT NULL DEFAULT 'basic',
                username             TEXT,
                password_encrypted   TEXT,
                is_readonly          INTEGER NOT NULL DEFAULT 0,
                is_enabled           INTEGER NOT NULL DEFAULT 1,
                bind_interface       TEXT NOT NULL DEFAULT 'auto',
                status               TEXT NOT NULL DEFAULT 'active',
                last_error           TEXT,
                last_synced_at       INTEGER NOT NULL DEFAULT 0,
                created_at           INTEGER NOT NULL,
                updated_at           INTEGER NOT NULL,
                extra_json           TEXT,
                server_mac           TEXT,
                allow_index_search   INTEGER NOT NULL DEFAULT 1,
                allow_mcp_read       INTEGER NOT NULL DEFAULT 1
            );

            CREATE INDEX IF NOT EXISTS idx_mounts_status ON storage_mounts(is_enabled, status);

            CREATE TABLE IF NOT EXISTS mounted_files (
                mount_id        TEXT NOT NULL,
                relative_path   TEXT NOT NULL,
                parent_dir      TEXT NOT NULL DEFAULT '/',
                file_name       TEXT NOT NULL,
                file_size       INTEGER NOT NULL,
                mime_type       TEXT NOT NULL,
                etag            TEXT,
                modified_at     INTEGER NOT NULL,
                virtual_hash    TEXT NOT NULL,
                thumbnail_file  TEXT,
                is_dir          INTEGER NOT NULL DEFAULT 0,
                indexed_at      INTEGER NOT NULL,
                PRIMARY KEY (mount_id, relative_path)
            );

            CREATE INDEX IF NOT EXISTS idx_mounted_parent ON mounted_files(mount_id, parent_dir, is_dir DESC, modified_at DESC);
            CREATE INDEX IF NOT EXISTS idx_mounted_vhash ON mounted_files(virtual_hash);
            CREATE INDEX IF NOT EXISTS idx_mounted_media ON mounted_files(mount_id, mime_type) 
                WHERE mime_type LIKE 'image/%' OR mime_type LIKE 'video/%';

            -- 外部挂载目录全量树扫描持久化状态表（支持断点续爬，软件重启不丢进度）
            CREATE TABLE IF NOT EXISTS mount_crawl_dirs (
                mount_id        TEXT NOT NULL,
                dir_path        TEXT NOT NULL,
                status          TEXT NOT NULL DEFAULT 'pending', -- 'pending' | 'completed' | 'failed'
                depth           INTEGER NOT NULL DEFAULT 0,
                scanned_at      INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (mount_id, dir_path)
            );
            CREATE INDEX IF NOT EXISTS idx_mount_crawl_dirs ON mount_crawl_dirs(mount_id, status);
            "#,
        )?;

        // 渐进兼容旧数据库，为 storage_mounts 添加 extra_json、server_mac 与索引/MCP 权限字段
        let _ = conn.execute("ALTER TABLE storage_mounts ADD COLUMN extra_json TEXT;", []);
        let _ = conn.execute("ALTER TABLE storage_mounts ADD COLUMN server_mac TEXT;", []);
        let _ = conn.execute("ALTER TABLE storage_mounts ADD COLUMN allow_index_search INTEGER NOT NULL DEFAULT 1;", []);
        let _ = conn.execute("ALTER TABLE storage_mounts ADD COLUMN allow_mcp_read INTEGER NOT NULL DEFAULT 1;", []);

        Ok(())
    }

    /// 创建或全量更新挂载点记录
    pub fn upsert_storage_mount(conn: &Connection, mount: &StorageMountDto) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        let created_at = if mount.created_at > 0 { mount.created_at } else { now };
        let updated_at = now;

        conn.execute(
            r#"
            INSERT INTO storage_mounts (
                mount_id, name, protocol, endpoint_url, root_path, auth_type,
                username, password_encrypted, is_readonly, is_enabled, bind_interface,
                status, last_error, last_synced_at, created_at, updated_at, extra_json,
                server_mac, allow_index_search, allow_mcp_read
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)
            ON CONFLICT(mount_id) DO UPDATE SET
                name = excluded.name,
                protocol = excluded.protocol,
                endpoint_url = excluded.endpoint_url,
                root_path = excluded.root_path,
                auth_type = excluded.auth_type,
                username = excluded.username,
                password_encrypted = COALESCE(excluded.password_encrypted, storage_mounts.password_encrypted),
                is_readonly = excluded.is_readonly,
                is_enabled = excluded.is_enabled,
                bind_interface = excluded.bind_interface,
                status = excluded.status,
                last_error = excluded.last_error,
                last_synced_at = excluded.last_synced_at,
                updated_at = excluded.updated_at,
                extra_json = COALESCE(excluded.extra_json, storage_mounts.extra_json),
                server_mac = COALESCE(excluded.server_mac, storage_mounts.server_mac),
                allow_index_search = excluded.allow_index_search,
                allow_mcp_read = excluded.allow_mcp_read
            "#,
            params![
                mount.mount_id,
                mount.name,
                mount.protocol,
                mount.endpoint_url,
                normalize_mounted_path(&mount.root_path),
                mount.auth_type,
                mount.username,
                mount.password,
                mount.is_readonly as i32,
                mount.is_enabled as i32,
                mount.bind_interface,
                mount.status,
                mount.last_error,
                mount.last_synced_at,
                created_at,
                updated_at,
                mount.extra_json,
                mount.server_mac,
                mount.allow_index_search as i32,
                mount.allow_mcp_read as i32
            ],
        )?;
        Ok(())
    }

    /// 获取单个挂载点
    pub fn get_storage_mount(conn: &Connection, mount_id: &str) -> Result<Option<StorageMountDto>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT 
                mount_id, name, protocol, endpoint_url, root_path, auth_type,
                username, password_encrypted, is_readonly, is_enabled, bind_interface,
                status, last_error, last_synced_at, created_at, updated_at, extra_json,
                server_mac, allow_index_search, allow_mcp_read
            FROM storage_mounts
            WHERE mount_id = ?1
            "#,
        )?;

        let mut rows = stmt.query(params![mount_id])?;
        if let Some(row) = rows.next()? {
            Ok(Some(StorageMountDto {
                mount_id: row.get(0)?,
                name: row.get(1)?,
                protocol: row.get(2)?,
                endpoint_url: row.get(3)?,
                root_path: row.get(4)?,
                auth_type: row.get(5)?,
                username: row.get(6)?,
                password: row.get(7)?,
                is_readonly: row.get::<_, i32>(8)? != 0,
                is_enabled: row.get::<_, i32>(9)? != 0,
                bind_interface: row.get(10)?,
                status: row.get(11)?,
                last_error: row.get(12)?,
                last_synced_at: row.get(13)?,
                created_at: row.get(14)?,
                updated_at: row.get(15)?,
                extra_json: row.get(16)?,
                server_mac: row.get(17)?,
                allow_index_search: row.get::<_, i32>(18)? != 0,
                allow_mcp_read: row.get::<_, i32>(19)? != 0,
            }))
        } else {
            Ok(None)
        }
    }

    /// 获取所有挂载点列表（密码脱敏处理）
    pub fn list_storage_mounts(conn: &Connection) -> Result<Vec<StorageMountDto>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT 
                mount_id, name, protocol, endpoint_url, root_path, auth_type,
                username, is_readonly, is_enabled, bind_interface,
                status, last_error, last_synced_at, created_at, updated_at, extra_json,
                server_mac, allow_index_search, allow_mcp_read
            FROM storage_mounts
            ORDER BY created_at ASC
            "#,
        )?;

        let rows = stmt.query_map([], |row| {
            Ok(StorageMountDto {
                mount_id: row.get(0)?,
                name: row.get(1)?,
                protocol: row.get(2)?,
                endpoint_url: row.get(3)?,
                root_path: row.get(4)?,
                auth_type: row.get(5)?,
                username: row.get(6)?,
                password: None, // 列表展示脱敏
                is_readonly: row.get::<_, i32>(7)? != 0,
                is_enabled: row.get::<_, i32>(8)? != 0,
                bind_interface: row.get(9)?,
                status: row.get(10)?,
                last_error: row.get(11)?,
                last_synced_at: row.get(12)?,
                created_at: row.get(13)?,
                updated_at: row.get(14)?,
                extra_json: row.get(15)?,
                server_mac: row.get(16)?,
                allow_index_search: row.get::<_, i32>(17)? != 0,
                allow_mcp_read: row.get::<_, i32>(18)? != 0,
            })
        })?;

        let mut list = Vec::new();
        for item in rows.flatten() {
            list.push(item);
        }
        Ok(list)
    }

    /// 更新挂载点状态与错误信息
    pub fn update_mount_status(conn: &Connection, mount_id: &str, status: &str, last_error: Option<&str>) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        conn.execute(
            "UPDATE storage_mounts SET status = ?1, last_error = ?2, updated_at = ?3 WHERE mount_id = ?4",
            params![status, last_error, now, mount_id],
        )?;
        Ok(())
    }

    /// 更新挂载点的 Endpoint URL（用于 WebDAV 自动探测到新 IP 后的持久化重定向）
    pub fn update_mount_endpoint(conn: &Connection, mount_id: &str, new_endpoint_url: &str) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        conn.execute(
            "UPDATE storage_mounts SET endpoint_url = ?1, updated_at = ?2 WHERE mount_id = ?3",
            params![new_endpoint_url, now, mount_id],
        )?;
        Ok(())
    }

    /// 更新挂载点的物理硬件 MAC 地址
    pub fn update_mount_server_mac(conn: &Connection, mount_id: &str, server_mac: &str) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        conn.execute(
            "UPDATE storage_mounts SET server_mac = ?1, updated_at = ?2 WHERE mount_id = ?3",
            params![server_mac, now, mount_id],
        )?;
        Ok(())
    }

    /// 更新挂载点最近同步时间
    pub fn update_mount_synced(conn: &Connection, mount_id: &str, synced_at: i64) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        conn.execute(
            "UPDATE storage_mounts SET last_synced_at = ?1, updated_at = ?2 WHERE mount_id = ?3",
            params![synced_at, now, mount_id],
        )?;
        Ok(())
    }

    /// 彻底注销并级联删除挂载点及所有关联文件快照
    pub fn delete_storage_mount(conn: &Connection, mount_id: &str) -> Result<()> {
        conn.execute("DELETE FROM mount_crawl_dirs WHERE mount_id = ?1", params![mount_id])?;
        conn.execute("DELETE FROM mounted_files WHERE mount_id = ?1", params![mount_id])?;
        conn.execute("DELETE FROM storage_mounts WHERE mount_id = ?1", params![mount_id])?;
        Ok(())
    }

    /// 插入待扫描的挂载目录（断点续爬队列）
    pub fn enqueue_crawl_dir(conn: &Connection, mount_id: &str, dir_path: &str, depth: usize) -> Result<()> {
        conn.execute(
            r#"
            INSERT INTO mount_crawl_dirs (mount_id, dir_path, status, depth, scanned_at)
            VALUES (?1, ?2, 'pending', ?3, 0)
            ON CONFLICT(mount_id, dir_path) DO NOTHING
            "#,
            params![mount_id, dir_path, depth as i64],
        )?;
        Ok(())
    }

    /// 标记挂载目录扫描完成
    pub fn mark_crawl_dir_completed(conn: &Connection, mount_id: &str, dir_path: &str) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        conn.execute(
            "UPDATE mount_crawl_dirs SET status = 'completed', scanned_at = ?1 WHERE mount_id = ?2 AND dir_path = ?3",
            params![now, mount_id, dir_path],
        )?;
        Ok(())
    }

    /// 标记挂载目录扫描失败
    pub fn mark_crawl_dir_failed(conn: &Connection, mount_id: &str, dir_path: &str) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        conn.execute(
            "UPDATE mount_crawl_dirs SET status = 'failed', scanned_at = ?1 WHERE mount_id = ?2 AND dir_path = ?3",
            params![now, mount_id, dir_path],
        )?;
        Ok(())
    }

    /// 获取指定挂载点所有待恢复的待扫描目录（断点恢复）
    pub fn get_pending_crawl_dirs(conn: &Connection, mount_id: &str) -> Result<Vec<(String, usize)>> {
        let mut stmt = conn.prepare(
            "SELECT dir_path, depth FROM mount_crawl_dirs WHERE mount_id = ?1 AND status = 'pending' ORDER BY depth ASC, rowid ASC"
        )?;
        let rows = stmt.query_map(params![mount_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? as usize))
        })?;
        let mut list = Vec::new();
        for r in rows.flatten() {
            list.push(r);
        }
        Ok(list)
    }

    /// 检查挂载点是否有未完成的爬取任务
    pub fn count_pending_crawl_dirs(conn: &Connection, mount_id: &str) -> Result<usize> {
        let mut stmt = conn.prepare(
            "SELECT COUNT(*) FROM mount_crawl_dirs WHERE mount_id = ?1 AND status = 'pending'"
        )?;
        let count: i64 = stmt.query_row(params![mount_id], |r| r.get(0))?;
        Ok(count as usize)
    }

    /// 重置/清空指定挂载点的扫描进度（用于全量重新索引）
    pub fn reset_mount_crawl_progress(conn: &Connection, mount_id: &str) -> Result<()> {
        conn.execute("DELETE FROM mount_crawl_dirs WHERE mount_id = ?1", params![mount_id])?;
        Ok(())
    }

    /// 写入单个挂载文件/目录快照
    pub fn upsert_mounted_file(conn: &Connection, file: &MountedFileDto) -> Result<()> {
        let now = chrono::Utc::now().timestamp_millis();
        let rel_path = normalize_mounted_path(&file.relative_path);
        let parent = extract_mounted_parent(&rel_path);

        conn.execute(
            r#"
            INSERT INTO mounted_files (
                mount_id, relative_path, parent_dir, file_name, file_size,
                mime_type, etag, modified_at, virtual_hash, thumbnail_file,
                is_dir, indexed_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
            ON CONFLICT(mount_id, relative_path) DO UPDATE SET
                parent_dir = excluded.parent_dir,
                file_name = excluded.file_name,
                file_size = excluded.file_size,
                mime_type = excluded.mime_type,
                etag = excluded.etag,
                modified_at = excluded.modified_at,
                virtual_hash = excluded.virtual_hash,
                thumbnail_file = COALESCE(excluded.thumbnail_file, mounted_files.thumbnail_file),
                is_dir = excluded.is_dir,
                indexed_at = excluded.indexed_at
            "#,
            params![
                file.mount_id,
                rel_path,
                parent,
                file.file_name,
                file.file_size as i64,
                file.mime_type,
                file.etag,
                file.modified_at,
                file.virtual_hash,
                file.thumbnail_file,
                file.is_dir as i32,
                now
            ],
        )?;
        Ok(())
    }

    /// 批量同步写入指定挂载点目录快照
    pub fn batch_upsert_mounted_files(conn: &Connection, files: &[MountedFileDto]) -> Result<()> {
        if files.is_empty() {
            return Ok(());
        }
        let now = chrono::Utc::now().timestamp_millis();
        let _ = conn.execute_batch("BEGIN IMMEDIATE;");
        {
            let mut stmt = conn.prepare(
                r#"
                INSERT INTO mounted_files (
                    mount_id, relative_path, parent_dir, file_name, file_size,
                    mime_type, etag, modified_at, virtual_hash, thumbnail_file,
                    is_dir, indexed_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                ON CONFLICT(mount_id, relative_path) DO UPDATE SET
                    parent_dir = excluded.parent_dir,
                    file_name = excluded.file_name,
                    file_size = excluded.file_size,
                    mime_type = excluded.mime_type,
                    etag = excluded.etag,
                    modified_at = excluded.modified_at,
                    virtual_hash = excluded.virtual_hash,
                    thumbnail_file = COALESCE(excluded.thumbnail_file, mounted_files.thumbnail_file),
                    is_dir = excluded.is_dir,
                    indexed_at = excluded.indexed_at
                "#,
            )?;

            for file in files {
                let rel_path = normalize_mounted_path(&file.relative_path);
                let parent = extract_mounted_parent(&rel_path);
                let _ = stmt.execute(params![
                    file.mount_id,
                    rel_path,
                    parent,
                    file.file_name,
                    file.file_size as i64,
                    file.mime_type,
                    file.etag,
                    file.modified_at,
                    file.virtual_hash,
                    file.thumbnail_file,
                    file.is_dir as i32,
                    now
                ]);
            }
        }
        let _ = conn.execute_batch("COMMIT;");
        Ok(())
    }

    /// 获取单个挂载文件条目（纯核心库查询，如需 GPS/电影元数据请再调用 enrich_mounted_files_metadata）
    pub fn get_mounted_file(conn: &Connection, mount_id: &str, relative_path: &str) -> Result<Option<MountedFileDto>> {
        let norm_path = normalize_mounted_path(relative_path);
        let mut stmt = conn.prepare(
            r#"
            SELECT 
                mf.mount_id, mf.relative_path, mf.parent_dir, mf.file_name, mf.file_size,
                mf.mime_type, mf.etag, mf.modified_at, mf.virtual_hash,
                mf.thumbnail_file,
                mf.is_dir
            FROM mounted_files mf
            WHERE mf.mount_id = ?1 AND mf.relative_path = ?2
            "#,
        )?;

        let mut rows = stmt.query(params![mount_id, norm_path])?;
        if let Some(row) = rows.next()? {
            Ok(Some(MountedFileDto {
                mount_id: row.get(0)?,
                relative_path: row.get(1)?,
                parent_dir: row.get(2)?,
                file_name: row.get(3)?,
                file_size: row.get::<_, i64>(4)? as u64,
                mime_type: row.get(5)?,
                etag: row.get(6)?,
                modified_at: row.get(7)?,
                virtual_hash: row.get(8)?,
                thumbnail_file: row.get(9)?,
                movie_title: None,
                is_dir: row.get::<_, i32>(10)? != 0,
                has_gps: false,
                latitude: None,
                longitude: None,
                taken_at: None,
                width: None,
                height: None,
            }))
        } else {
            Ok(None)
        }
    }

    /// 查询指定目录下的子目录名称列表（按字母升序）
    pub fn list_mounted_subdirectories(conn: &Connection, mount_id: &str, parent_dir: &str) -> Result<Vec<String>> {
        let norm_parent = normalize_mounted_path(parent_dir);
        let mut stmt = conn.prepare(
            "SELECT file_name FROM mounted_files WHERE mount_id = ?1 AND parent_dir = ?2 AND is_dir = 1 ORDER BY file_name ASC",
        )?;
        let rows = stmt.query_map(params![mount_id, norm_parent], |row| row.get(0))?;
        let mut list = Vec::new();
        for item in rows.flatten() {
            list.push(item);
        }
        Ok(list)
    }

    /// 获取所有挂载点列表（包含认证密码，供后台探活、目录爬虫等内部逻辑使用，绝不暴露给前端 HTTP）
    pub fn list_storage_mounts_internal(conn: &Connection) -> Result<Vec<StorageMountDto>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT 
                mount_id, name, protocol, endpoint_url, root_path, auth_type,
                username, password_encrypted, is_readonly, is_enabled, bind_interface,
                status, last_error, last_synced_at, created_at, updated_at, extra_json,
                server_mac, allow_index_search, allow_mcp_read
            FROM storage_mounts
            ORDER BY created_at ASC
            "#,
        )?;

        let rows = stmt.query_map([], |row| {
            Ok(StorageMountDto {
                mount_id: row.get(0)?,
                name: row.get(1)?,
                protocol: row.get(2)?,
                endpoint_url: row.get(3)?,
                root_path: row.get(4)?,
                auth_type: row.get(5)?,
                username: row.get(6)?,
                password: row.get(7)?,
                is_readonly: row.get::<_, i32>(8)? != 0,
                is_enabled: row.get::<_, i32>(9)? != 0,
                bind_interface: row.get(10)?,
                status: row.get(11)?,
                last_error: row.get(12)?,
                last_synced_at: row.get(13)?,
                created_at: row.get(14)?,
                updated_at: row.get(15)?,
                extra_json: row.get(16)?,
                server_mac: row.get(17)?,
                allow_index_search: row.get::<_, i32>(18)? != 0,
                allow_mcp_read: row.get::<_, i32>(19)? != 0,
            })
        })?;

        let mut list = Vec::new();
        for item in rows.flatten() {
            list.push(item);
        }
        Ok(list)
    }

    /// 查询指定目录下的文件项（仅文件，支持分页），按修改时间倒序排列，返回 (文件列表, 文件总数)
    pub fn list_mounted_files_in_dir_paged(
        conn: &Connection,
        mount_id: &str,
        parent_dir: &str,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> Result<(Vec<MountedFileDto>, usize)> {
        let norm_parent = normalize_mounted_path(parent_dir);
        let total: usize = conn
            .query_row(
                "SELECT COUNT(*) FROM mounted_files WHERE mount_id = ?1 AND parent_dir = ?2 AND is_dir = 0",
                params![mount_id, norm_parent],
                |row| row.get(0),
            )
            .unwrap_or(0);

        let query = if let Some(lim) = limit {
            let off = offset.unwrap_or(0);
            format!(
                r#"
                SELECT 
                    mf.mount_id, mf.relative_path, mf.parent_dir, mf.file_name, mf.file_size,
                    mf.mime_type, mf.etag, mf.modified_at, mf.virtual_hash,
                    mf.thumbnail_file,
                    mf.is_dir
                FROM mounted_files mf
                WHERE mf.mount_id = ?1 AND mf.parent_dir = ?2 AND mf.is_dir = 0
                ORDER BY mf.modified_at DESC
                LIMIT {} OFFSET {}
                "#,
                lim, off
            )
        } else {
            r#"
            SELECT 
                mf.mount_id, mf.relative_path, mf.parent_dir, mf.file_name, mf.file_size,
                mf.mime_type, mf.etag, mf.modified_at, mf.virtual_hash,
                mf.thumbnail_file,
                mf.is_dir
            FROM mounted_files mf
            WHERE mf.mount_id = ?1 AND mf.parent_dir = ?2 AND mf.is_dir = 0
            ORDER BY mf.modified_at DESC
            "#
            .to_string()
        };

        let mut stmt = conn.prepare(&query)?;
        let rows = stmt.query_map(params![mount_id, norm_parent], |row| {
            Ok(MountedFileDto {
                mount_id: row.get(0)?,
                relative_path: row.get(1)?,
                parent_dir: row.get(2)?,
                file_name: row.get(3)?,
                file_size: row.get::<_, i64>(4)? as u64,
                mime_type: row.get(5)?,
                etag: row.get(6)?,
                modified_at: row.get(7)?,
                virtual_hash: row.get(8)?,
                thumbnail_file: row.get(9)?,
                movie_title: None,
                is_dir: row.get::<_, i32>(10)? != 0,
                has_gps: false,
                latitude: None,
                longitude: None,
                taken_at: None,
                width: None,
                height: None,
            })
        })?;

        let mut list = Vec::new();
        for item in rows.flatten() {
            list.push(item);
        }
        Ok((list, total))
    }

    /// 查询指定目录下的所有文件项（不含子目录，修改时间倒序）
    pub fn list_mounted_files_in_dir(conn: &Connection, mount_id: &str, parent_dir: &str) -> Result<Vec<MountedFileDto>> {
        Self::list_mounted_files_in_dir_paged(conn, mount_id, parent_dir, None, None).map(|(files, _)| files)
    }

    /// 批量从内容库 (content_conn) 补齐挂载文件的照片 EXIF/GPS 与影视海报元数据（避免跨物理库 JOIN）
    pub fn enrich_mounted_files_metadata(content_conn: &Connection, files: &mut [MountedFileDto]) {
        if files.is_empty() {
            return;
        }

        let mut unique_hashes: Vec<String> = Vec::with_capacity(files.len());
        let mut seen = std::collections::HashSet::with_capacity(files.len());
        for f in files.iter() {
            if !f.virtual_hash.is_empty() && seen.insert(f.virtual_hash.clone()) {
                unique_hashes.push(f.virtual_hash.clone());
            }
        }
        if unique_hashes.is_empty() {
            return;
        }

        let mut photo_map: std::collections::HashMap<
            String,
            (Option<f64>, Option<f64>, Option<i64>, Option<u32>, Option<u32>),
        > = std::collections::HashMap::new();
        let mut movie_map: std::collections::HashMap<String, (Option<String>, Option<String>)> =
            std::collections::HashMap::new();

        for chunk in unique_hashes.chunks(400) {
            let placeholders: String = (1..=chunk.len())
                .map(|i| format!("?{}", i))
                .collect::<Vec<_>>()
                .join(",");
            let params_refs: Vec<&dyn rusqlite::ToSql> =
                chunk.iter().map(|s| s as &dyn rusqlite::ToSql).collect();

            let photo_sql = format!(
                "SELECT file_hash, latitude, longitude, taken_at, width, height FROM photo_metadata WHERE file_hash IN ({})",
                placeholders
            );
            if let Ok(mut stmt) = content_conn.prepare(&photo_sql) {
                if let Ok(rows) = stmt.query_map(params_refs.as_slice(), |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<f64>>(1)?,
                        row.get::<_, Option<f64>>(2)?,
                        row.get::<_, Option<i64>>(3)?,
                        row.get::<_, Option<u32>>(4)?,
                        row.get::<_, Option<u32>>(5)?,
                    ))
                }) {
                    for r in rows.flatten() {
                        photo_map.insert(r.0, (r.1, r.2, r.3, r.4, r.5));
                    }
                }
            }

            let movie_sql = format!(
                "SELECT file_hash, poster_file, COALESCE(NULLIF(TRIM(title), ''), NULLIF(TRIM(original_title), '')) FROM movie_metadata WHERE file_hash IN ({})",
                placeholders
            );
            if let Ok(mut stmt) = content_conn.prepare(&movie_sql) {
                if let Ok(rows) = stmt.query_map(params_refs.as_slice(), |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, Option<String>>(2)?,
                    ))
                }) {
                    for r in rows.flatten() {
                        movie_map.insert(r.0, (r.1, r.2));
                    }
                }
            }
        }

        for f in files.iter_mut() {
            if let Some((lat, lon, taken_at, w, h)) = photo_map.get(&f.virtual_hash) {
                f.latitude = *lat;
                f.longitude = *lon;
                f.taken_at = *taken_at;
                f.width = *w;
                f.height = *h;
                f.has_gps = lat.is_some() && lon.is_some();
            }
            if let Some((poster_file, title)) = movie_map.get(&f.virtual_hash) {
                if title.is_some() {
                    f.movie_title = title.clone();
                }
                if let Some(p) = poster_file {
                    if !p.is_empty() {
                        f.thumbnail_file = Some(p.clone());
                    }
                }
            }
        }
    }

    /// 查询指定挂载目录下所有具备有效 GPS 坐标的照片点阵（双库安全联合查询）
    pub fn list_mounted_album_geo_points(
        core_conn: &Connection,
        content_conn: &Connection,
        mount_id: &str,
        parent_dir: &str,
    ) -> Result<Vec<PhotoGeoPointDto>> {
        let mut files = Self::list_mounted_files_in_dir(core_conn, mount_id, parent_dir)?;
        Self::enrich_mounted_files_metadata(content_conn, &mut files);

        let mut points: Vec<(i64, i64, PhotoGeoPointDto)> = files
            .into_iter()
            .filter_map(|f| {
                let (Some(lat), Some(lon)) = (f.latitude, f.longitude) else {
                    return None;
                };
                if lat.abs() <= 0.00001 && lon.abs() <= 0.00001 {
                    return None;
                }
                let taken = f.taken_at.unwrap_or(0);
                let modified = f.modified_at;
                Some((
                    taken,
                    modified,
                    PhotoGeoPointDto {
                        hash: f.virtual_hash,
                        name: f.file_name,
                        path: f.relative_path,
                        size: f.file_size,
                        latitude: lat,
                        longitude: lon,
                        taken_at: f.taken_at,
                        thumbnail_file: f.thumbnail_file,
                        width: f.width,
                        height: f.height,
                    },
                ))
            })
            .collect();

        points.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
        Ok(points.into_iter().map(|(_, _, p)| p).collect())
    }

    /// 更新缩略图文件名
    pub fn update_mounted_file_thumbnail(
        conn: &Connection,
        mount_id: &str,
        relative_path: &str,
        thumbnail_file: &str,
    ) -> Result<()> {
        let norm_path = normalize_mounted_path(relative_path);
        conn.execute(
            "UPDATE mounted_files SET thumbnail_file = ?1 WHERE mount_id = ?2 AND relative_path = ?3",
            params![thumbnail_file, mount_id, norm_path],
        )?;
        Ok(())
    }

    /// 根据 virtual_hash 查找对应的挂载文件（纯核心库查询）
    pub fn get_mounted_file_by_vhash(conn: &Connection, virtual_hash: &str) -> Result<Option<MountedFileDto>> {
        let mut stmt = conn.prepare(
            r#"
            SELECT 
                mf.mount_id, mf.relative_path, mf.parent_dir, mf.file_name, mf.file_size,
                mf.mime_type, mf.etag, mf.modified_at, mf.virtual_hash,
                mf.thumbnail_file,
                mf.is_dir
            FROM mounted_files mf
            WHERE mf.virtual_hash = ?1
            LIMIT 1
            "#,
        )?;

        let mut rows = stmt.query(params![virtual_hash])?;
        if let Some(row) = rows.next()? {
            Ok(Some(MountedFileDto {
                mount_id: row.get(0)?,
                relative_path: row.get(1)?,
                parent_dir: row.get(2)?,
                file_name: row.get(3)?,
                file_size: row.get::<_, i64>(4)? as u64,
                mime_type: row.get(5)?,
                etag: row.get(6)?,
                modified_at: row.get(7)?,
                virtual_hash: row.get(8)?,
                thumbnail_file: row.get(9)?,
                movie_title: None,
                is_dir: row.get::<_, i32>(10)? != 0,
                has_gps: false,
                latitude: None,
                longitude: None,
                taken_at: None,
                width: None,
                height: None,
            }))
        } else {
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn setup_test_db() -> Connection {
        MeshDatabase::open_in_memory().unwrap()
    }

    #[test]
    fn test_path_normalization() {
        assert_eq!(normalize_mounted_path(""), "/");
        assert_eq!(normalize_mounted_path("/"), "/");
        assert_eq!(normalize_mounted_path("Photos/2026/01.jpg"), "/Photos/2026/01.jpg");
        assert_eq!(normalize_mounted_path("\\Photos\\2026\\"), "/Photos/2026");
        assert_eq!(extract_mounted_parent("/Photos/2026/01.jpg"), "/Photos/2026");
        assert_eq!(extract_mounted_parent("/Photos"), "/");
        assert_eq!(extract_mounted_parent("/"), "/");
    }

    #[test]
    fn test_storage_mount_crud() {
        let conn = setup_test_db();
        let mount = StorageMountDto {
            mount_id: "mount_test_1".to_string(),
            name: "My NAS".to_string(),
            protocol: "webdav".to_string(),
            endpoint_url: "http://192.168.1.100:5005".to_string(),
            root_path: "/dav".to_string(),
            auth_type: "basic".to_string(),
            username: Some("admin".to_string()),
            password: Some("secret123".to_string()),
            extra_json: None,
            server_mac: Some("AA:BB:CC:DD:EE:FF".to_string()),
            is_readonly: false,
            is_enabled: true,
            allow_index_search: true,
            allow_mcp_read: true,
            bind_interface: "auto".to_string(),
            status: "active".to_string(),
            last_error: None,
            last_synced_at: 0,
            created_at: 0,
            updated_at: 0,
        };

        // Create
        MeshDatabase::upsert_storage_mount(&conn, &mount).unwrap();

        // Get single
        let fetched = MeshDatabase::get_storage_mount(&conn, "mount_test_1").unwrap().expect("mount exists");
        assert_eq!(fetched.name, "My NAS");
        assert_eq!(fetched.password, Some("secret123".to_string()));
        assert_eq!(fetched.bind_interface, "auto");
        assert_eq!(fetched.server_mac.as_deref(), Some("AA:BB:CC:DD:EE:FF"));

        // List mounts (password should be sanitized to None)
        let list = MeshDatabase::list_storage_mounts(&conn).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].password, None);
        assert_eq!(list[0].server_mac.as_deref(), Some("AA:BB:CC:DD:EE:FF"));

        // Update status and server_mac
        MeshDatabase::update_mount_status(&conn, "mount_test_1", "error", Some("Connection refused")).unwrap();
        MeshDatabase::update_mount_server_mac(&conn, "mount_test_1", "11:22:33:44:55:66").unwrap();
        let updated = MeshDatabase::get_storage_mount(&conn, "mount_test_1").unwrap().unwrap();
        assert_eq!(updated.status, "error");
        assert_eq!(updated.last_error.as_deref(), Some("Connection refused"));
        assert_eq!(updated.server_mac.as_deref(), Some("11:22:33:44:55:66"));

        // Delete cascade
        MeshDatabase::delete_storage_mount(&conn, "mount_test_1").unwrap();
        assert!(MeshDatabase::get_storage_mount(&conn, "mount_test_1").unwrap().is_none());
    }

    #[test]
    fn test_mounted_files_operations_and_gps_join() {
        let conn = setup_test_db();
        let vhash = crate::storage_provider::compute_virtual_hash("mount_nas", "/Photos/test.jpg", "etag123", 1024);

        let file = MountedFileDto {
            mount_id: "mount_nas".to_string(),
            relative_path: "/Photos/test.jpg".to_string(),
            parent_dir: "/Photos".to_string(),
            file_name: "test.jpg".to_string(),
            file_size: 1024,
            mime_type: "image/jpeg".to_string(),
            etag: Some("etag123".to_string()),
            modified_at: 1700000000,
            virtual_hash: vhash.clone(),
            thumbnail_file: None,
            movie_title: None,
            is_dir: false,
            has_gps: false,
            latitude: None,
            longitude: None,
            taken_at: None,
            width: None,
            height: None,
        };

        MeshDatabase::upsert_mounted_file(&conn, &file).unwrap();

        // Initially has_gps is false
        let fetched = MeshDatabase::get_mounted_file(&conn, "mount_nas", "/Photos/test.jpg").unwrap().unwrap();
        assert_eq!(fetched.file_name, "test.jpg");
        assert!(!fetched.has_gps);

        // Add GPS record to photo_metadata with same virtual_hash
        conn.execute(
            "INSERT INTO photo_metadata (file_hash, latitude, longitude, updated_at) VALUES (?1, 39.9042, 116.4074, 1000)",
            params![vhash],
        ).unwrap();

        // Query again and enrich from photo_metadata, has_gps should now be true!
        let mut fetched_gps = MeshDatabase::get_mounted_file(&conn, "mount_nas", "/Photos/test.jpg").unwrap().unwrap();
        MeshDatabase::enrich_mounted_files_metadata(&conn, std::slice::from_mut(&mut fetched_gps));
        assert!(fetched_gps.has_gps);

        // Update thumbnail
        MeshDatabase::update_mounted_file_thumbnail(&conn, "mount_nas", "/Photos/test.jpg", "thumb_v1.webp").unwrap();
        let fetched_thumb = MeshDatabase::get_mounted_file(&conn, "mount_nas", "/Photos/test.jpg").unwrap().unwrap();
        assert_eq!(fetched_thumb.thumbnail_file.as_deref(), Some("thumb_v1.webp"));

        // Query by vhash
        let by_vhash = MeshDatabase::get_mounted_file_by_vhash(&conn, &vhash).unwrap().unwrap();
        assert_eq!(by_vhash.relative_path, "/Photos/test.jpg");
    }
}

