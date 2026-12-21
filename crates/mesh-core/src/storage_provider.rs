use std::net::IpAddr;
use bytes::Bytes;
use thiserror::Error;
use tokio::io::AsyncRead;

#[derive(Error, Debug)]
pub enum StorageError {
    #[error("Connection failed: {0}")]
    ConnectionFailed(String),

    #[error("Authentication failed: {0}")]
    AuthFailed(String),

    #[error("Resource not found: {0}")]
    NotFound(String),

    #[error("Permission denied: {0}")]
    PermissionDenied(String),

    #[error("Network error: {0}")]
    Network(String),

    #[error("I/O error: {0}")]
    Io(String),

    #[error("Invalid range request: {0}")]
    InvalidRange(String),

    #[error("Storage error: {0}")]
    Other(String),
}

/// 远程存储目录浏览条目
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RemoteEntry {
    pub path: String,       // 标准化路径 (如 '/Photos/2026/01.jpg')
    pub name: String,       // 文件或目录名 (如 '01.jpg')
    pub is_dir: bool,
    pub size: u64,
    pub modified_at: i64,   // 秒级 Unix 时间戳
    pub etag: Option<String>,
    pub mime_type: String,
}

/// 远程存储目录浏览结果
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RemoteBrowseResult {
    pub current_path: String,
    pub parent_path: Option<String>,
    pub entries: Vec<RemoteEntry>,
}

/// 外部网络存储抽象驱动 Trait (WebDAV, SMB, etc.)
#[async_trait::async_trait]
pub trait StorageProvider: Send + Sync {
    /// 测试连接与鉴权可用性
    async fn test_connection(&self) -> Result<(), StorageError>;

    /// 浏览指定目录下的子目录与文件条目
    async fn browse(&self, relative_path: &str) -> Result<RemoteBrowseResult, StorageError>;

    /// 精确读取指定范围的字节切片（用于 EXIF / 头部解析）
    async fn read_range(&self, relative_path: &str, offset: u64, length: usize) -> Result<Bytes, StorageError>;

    /// 获取完整文件流（用于常规下载与流式传输）
    async fn open_stream(&self, relative_path: &str) -> Result<Box<dyn AsyncRead + Unpin + Send>, StorageError>;

    /// 写入文件（只在可写挂载下生效）
    async fn write_file(&self, relative_path: &str, data: Box<dyn AsyncRead + Unpin + Send>) -> Result<(), StorageError>;

    /// 删除文件
    async fn delete_file(&self, relative_path: &str) -> Result<(), StorageError>;
}

/// 为挂载文件计算确定性特征虚拟 Hash，确保在不下载全量大文件的前提下无缝对接 photo_metadata 与缩略图缓存
pub fn compute_virtual_hash(mount_id: &str, relative_path: &str, etag_or_mtime: &str, file_size: u64) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(b"LANMESH_VIRTUAL_HASH_V1");
    hasher.update(mount_id.as_bytes());
    hasher.update(b":");
    hasher.update(relative_path.as_bytes());
    hasher.update(b":");
    hasher.update(etag_or_mtime.as_bytes());
    hasher.update(b":");
    hasher.update(file_size.to_le_bytes());
    hex::encode(hasher.finalize())
}

/// 依据挂载配置解析需绑定的物理本地网卡 IP（避开 VPN/TUN 虚拟网卡）
pub fn resolve_bind_ip(bind_interface: &str) -> Option<IpAddr> {
    if bind_interface.is_empty() || bind_interface.eq_ignore_ascii_case("auto") {
        let res = crate::net::NetworkResolver::resolve();
        res.primary_ip.parse::<IpAddr>().ok()
    } else {
        bind_interface.parse::<IpAddr>().ok()
    }
}
