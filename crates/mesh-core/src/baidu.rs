use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use bytes::Bytes;
use futures_util::TryStreamExt;
use reqwest::header::{HeaderValue, RANGE, USER_AGENT};
use serde::Deserialize;
use tokio::io::AsyncRead;
use tokio::sync::RwLock;
use tokio_util::io::StreamReader;

use crate::db_storage::{extract_mounted_parent, normalize_mounted_path};
use crate::storage_provider::{RemoteBrowseResult, RemoteEntry, StorageError, StorageProvider};
use mesh_protocol::rest::{BaiduTokenDto, BaiduUserInfoDto};

/// 百度网盘官方开放平台常用 API 端点
pub const BAIDU_OAUTH_DEVICE_CODE_URL: &str = "https://openapi.baidu.com/oauth/2.0/device/code";
pub const BAIDU_OAUTH_TOKEN_URL: &str = "https://openapi.baidu.com/oauth/2.0/token";
pub const BAIDU_OAUTH_AUTHORIZE_URL: &str = "https://openapi.baidu.com/oauth/2.0/authorize";
pub const BAIDU_XPAN_FILE_URL: &str = "https://pan.baidu.com/rest/2.0/xpan/file";
pub const BAIDU_XPAN_MULTIMEDIA_URL: &str = "https://pan.baidu.com/rest/2.0/xpan/multimedia";
pub const BAIDU_XPAN_NAS_URL: &str = "https://pan.baidu.com/rest/2.0/xpan/nas";

/// 百度专用 User-Agent 请求头，请求 dlink 必须携带
pub const BAIDU_PCS_USER_AGENT: &str = "pan.baidu.com";

/// 百度网盘文件元数据项
#[derive(Debug, Clone, Deserialize)]
pub struct BaiduFileItem {
    pub fs_id: u64,
    pub path: String,
    pub server_filename: Option<String>,
    pub filename: Option<String>,
    pub size: u64,
    pub isdir: u32,
    pub server_mtime: i64,
    pub category: Option<u32>,
    pub md5: Option<String>,
    pub thumbs: Option<HashMap<String, String>>,
    pub dlink: Option<String>,
}

impl BaiduFileItem {
    pub fn name(&self) -> &str {
        self.server_filename
            .as_deref()
            .or(self.filename.as_deref())
            .unwrap_or("unknown")
    }

    pub fn is_dir(&self) -> bool {
        self.isdir == 1
    }
}

/// 百度网盘文件列表响应结构
#[derive(Debug, Deserialize)]
struct BaiduFileListResponse {
    pub errno: i32,
    pub errmsg: Option<String>,
    #[serde(default)]
    pub list: Vec<BaiduFileItem>,
}

/// 百度网盘文件元数据响应结构
#[derive(Debug, Deserialize)]
struct BaiduFileMetasResponse {
    pub errno: i32,
    pub errmsg: Option<String>,
    #[serde(default)]
    pub list: Vec<BaiduFileItem>,
}

/// 百度网盘用户信息响应结构
#[derive(Debug, Deserialize)]
struct BaiduNasUinfoResponse {
    pub errno: i32,
    pub errmsg: Option<String>,
    pub baidu_name: Option<String>,
    pub netdisk_name: Option<String>,
    pub uk: Option<u64>,
    pub avatar_url: Option<String>,
    pub vip_type: Option<u32>,
}

/// 百度 OAuth Token 响应
#[derive(Debug, Clone, Deserialize)]
pub struct BaiduOAuthTokenResponse {
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub expires_in: Option<u64>,
    pub scope: Option<String>,
    pub error: Option<String>,
    pub error_description: Option<String>,
}

/// 百度 Device Code 响应
#[derive(Debug, Clone, Deserialize)]
pub struct BaiduDeviceCodeResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_url: String,
    pub qrcode_url: String,
    pub expires_in: u64,
    pub interval: u64,
}

/// 快速 URL 编码辅助函数
fn url_encode(input: &str) -> String {
    url::form_urlencoded::byte_serialize(input.as_bytes()).collect()
}

/// 缓存的 dlink 直链项（附带创建时间戳，用于 2 小时过期淘汰）
#[derive(Clone)]
struct CachedDlink {
    dlink: String,
    cached_at: Instant,
}

/// 百度网盘外部存储驱动实现
#[derive(Clone)]
pub struct BaiduPanProvider {
    pub mount_id: String,
    pub client_id: String,
    pub client_secret: String,
    pub root_path: String,
    access_token: Arc<RwLock<String>>,
    refresh_token: Arc<RwLock<String>>,
    client: reqwest::Client,
    /// 路径到 fs_id 的映射缓存
    path_to_fs_id: Arc<RwLock<HashMap<String, u64>>>,
    /// fs_id 到 dlink 的短期缓存（2 小时）
    dlink_cache: Arc<RwLock<HashMap<u64, CachedDlink>>>,
}

impl BaiduPanProvider {
    /// 构造百度网盘驱动实例
    pub fn new(
        mount_id: String,
        client_id: String,
        client_secret: String,
        access_token: String,
        refresh_token: String,
        root_path: String,
    ) -> Result<Self, StorageError> {
        let client = reqwest::Client::builder()
            .no_proxy() // 切断本地代理劫持
            .connect_timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| StorageError::ConnectionFailed(e.to_string()))?;

        let norm_root = normalize_mounted_path(&root_path);

        Ok(Self {
            mount_id,
            client_id,
            client_secret,
            root_path: norm_root,
            access_token: Arc::new(RwLock::new(access_token)),
            refresh_token: Arc::new(RwLock::new(refresh_token)),
            client,
            path_to_fs_id: Arc::new(RwLock::new(HashMap::new())),
            dlink_cache: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    /// 获取当前 Access Token
    pub async fn get_access_token(&self) -> String {
        self.access_token.read().await.clone()
    }

    /// 获取当前 Refresh Token
    pub async fn get_refresh_token(&self) -> String {
        self.refresh_token.read().await.clone()
    }

    /// 尝试在后台使用 refresh_token 静默刷新 access_token
    pub async fn try_refresh_token(&self) -> Result<BaiduTokenDto, StorageError> {
        let cur_refresh = self.get_refresh_token().await;
        if cur_refresh.is_empty() {
            return Err(StorageError::AuthFailed("No refresh_token available".into()));
        }

        tracing::info!(
            "BaiduPanProvider [{}] attempting silent token refresh...",
            self.mount_id
        );

        let res = Self::refresh_access_token(&self.client, &self.client_id, &self.client_secret, &cur_refresh).await?;

        // 更新内存中的 tokens
        {
            let mut acc = self.access_token.write().await;
            *acc = res.access_token.clone();
        }
        {
            let mut ref_tok = self.refresh_token.write().await;
            *ref_tok = res.refresh_token.clone();
        }

        tracing::info!(
            "BaiduPanProvider [{}] silent token refresh succeeded!",
            self.mount_id
        );

        Ok(res)
    }

    /// 根据相对路径解析出网盘中的绝对物理路径
    pub fn resolve_full_path(&self, relative_path: &str) -> String {
        let norm_rel = normalize_mounted_path(relative_path);
        if self.root_path == "/" {
            norm_rel
        } else if norm_rel == "/" {
            self.root_path.clone()
        } else {
            format!("{}{}", self.root_path.trim_end_matches('/'), norm_rel)
        }
    }

    /// 获取指定路径文件的 fs_id
    pub async fn get_fs_id_for_path(&self, relative_path: &str) -> Result<u64, StorageError> {
        let full_path = self.resolve_full_path(relative_path);

        // 1. 先查内存缓存
        {
            let cache = self.path_to_fs_id.read().await;
            if let Some(&fs_id) = cache.get(&full_path) {
                return Ok(fs_id);
            }
        }

        // 2. 内存未命中，列举其父目录补齐缓存
        let parent_path = extract_mounted_parent(relative_path);
        let _ = self.browse(&parent_path).await?;

        // 3. 再次查询
        let cache = self.path_to_fs_id.read().await;
        if let Some(&fs_id) = cache.get(&full_path) {
            Ok(fs_id)
        } else {
            Err(StorageError::NotFound(format!("File not found on BaiduPan: {}", relative_path)))
        }
    }

    /// 获取指定 fs_id 的下载直链 (dlink)
    pub async fn get_dlink_by_fs_id(&self, fs_id: u64) -> Result<String, StorageError> {
        // 1. 先查缓存（2 小时有效期）
        {
            let cache = self.dlink_cache.read().await;
            if let Some(item) = cache.get(&fs_id) {
                if item.cached_at.elapsed() < Duration::from_secs(7200) {
                    return Ok(item.dlink.clone());
                }
            }
        }

        // 2. 调用 filemetas 换取 dlink
        let token = self.get_access_token().await;
        let url = format!(
            "{}?method=filemetas&fsids=[{}]&dlink=1&access_token={}",
            BAIDU_XPAN_MULTIMEDIA_URL, fs_id, token
        );

        let resp = self
            .client
            .get(&url)
            .header(USER_AGENT, BAIDU_PCS_USER_AGENT)
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let meta_resp: BaiduFileMetasResponse = resp
            .json()
            .await
            .map_err(|e| StorageError::Other(format!("Failed to parse filemetas response: {}", e)))?;

        // 处理 Token 过期自动刷新
        if meta_resp.errno == 111 || meta_resp.errno == -6 {
            let _ = self.try_refresh_token().await?;
            let new_token = self.get_access_token().await;
            let retry_url = format!(
                "{}?method=filemetas&fsids=[{}]&dlink=1&access_token={}",
                BAIDU_XPAN_MULTIMEDIA_URL, fs_id, new_token
            );
            let retry_resp = self
                .client
                .get(&retry_url)
                .header(USER_AGENT, BAIDU_PCS_USER_AGENT)
                .send()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?;
            let retry_meta: BaiduFileMetasResponse = retry_resp
                .json()
                .await
                .map_err(|e| StorageError::Other(e.to_string()))?;
            if let Some(first) = retry_meta.list.first() {
                if let Some(dlink) = &first.dlink {
                    let mut cache = self.dlink_cache.write().await;
                    cache.insert(
                        fs_id,
                        CachedDlink {
                            dlink: dlink.clone(),
                            cached_at: Instant::now(),
                        },
                    );
                    return Ok(dlink.clone());
                }
            }
            return Err(StorageError::NotFound(format!("Failed to obtain dlink for fs_id: {}", fs_id)));
        }

        if let Some(first) = meta_resp.list.first() {
            if let Some(dlink) = &first.dlink {
                let mut cache = self.dlink_cache.write().await;
                cache.insert(
                    fs_id,
                    CachedDlink {
                        dlink: dlink.clone(),
                        cached_at: Instant::now(),
                    },
                );
                return Ok(dlink.clone());
            }
        }

        Err(StorageError::NotFound(format!(
            "No dlink returned for fs_id {}, errno: {}",
            fs_id, meta_resp.errno
        )))
    }

    /// 获取远程文件的流（支持客户端指定的 HTTP Range，支持断点续传与视频流式播放）
    pub async fn open_stream_with_range(
        &self,
        relative_path: &str,
        range_header: Option<&str>,
    ) -> Result<
        (
            Box<dyn AsyncRead + Unpin + Send>,
            reqwest::StatusCode,
            reqwest::header::HeaderMap,
        ),
        StorageError,
    > {
        let fs_id = self.get_fs_id_for_path(relative_path).await?;
        let dlink = self.get_dlink_by_fs_id(fs_id).await?;
        let token = self.get_access_token().await;

        let full_dlink = if dlink.contains('?') {
            format!("{}&access_token={}", dlink, token)
        } else {
            format!("{}?access_token={}", dlink, token)
        };

        let mut req = self
            .client
            .get(&full_dlink)
            .header(USER_AGENT, BAIDU_PCS_USER_AGENT);

        if let Some(range) = range_header {
            if let Ok(val) = HeaderValue::from_str(range) {
                req = req.header(RANGE, val);
            }
        }

        let resp = req
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let status = resp.status();
        if !status.is_success() && status.as_u16() != 206 {
            return Err(StorageError::Other(format!("HTTP {}", status)));
        }

        let headers = resp.headers().clone();
        let stream = resp
            .bytes_stream()
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e));
        let reader = StreamReader::new(stream);
        Ok((Box::new(reader), status, headers))
    }
}

#[async_trait::async_trait]
impl StorageProvider for BaiduPanProvider {
    /// 测试连接与鉴权可用性
    async fn test_connection(&self) -> Result<(), StorageError> {
        let token = self.get_access_token().await;
        if token.is_empty() {
            return Err(StorageError::AuthFailed("Access token is empty".into()));
        }

        let full_root = self.resolve_full_path("/");
        let url = format!(
            "{}?method=list&dir={}&limit=1&access_token={}",
            BAIDU_XPAN_FILE_URL,
            url_encode(&full_root),
            token
        );

        let resp = self
            .client
            .get(&url)
            .header(USER_AGENT, BAIDU_PCS_USER_AGENT)
            .send()
            .await
            .map_err(|e| StorageError::ConnectionFailed(e.to_string()))?;

        let list_resp: BaiduFileListResponse = resp
            .json()
            .await
            .map_err(|e| StorageError::ConnectionFailed(e.to_string()))?;

        if list_resp.errno == 111 || list_resp.errno == -6 {
            // Token 过期，尝试自动刷新
            self.try_refresh_token().await?;
            return Ok(());
        }

        if list_resp.errno != 0 {
            return Err(StorageError::ConnectionFailed(format!(
                "BaiduPan connection test failed: errno={}, errmsg={:?}",
                list_resp.errno, list_resp.errmsg
            )));
        }

        Ok(())
    }

    /// 浏览指定目录下的子目录与文件条目
    async fn browse(&self, relative_path: &str) -> Result<RemoteBrowseResult, StorageError> {
        let norm_path = normalize_mounted_path(relative_path);
        let full_dir = self.resolve_full_path(&norm_path);
        let token = self.get_access_token().await;

        let url = format!(
            "{}?method=list&dir={}&limit=1000&order=name&desc=0&web=web&access_token={}",
            BAIDU_XPAN_FILE_URL,
            url_encode(&full_dir),
            token
        );

        let resp = self
            .client
            .get(&url)
            .header(USER_AGENT, BAIDU_PCS_USER_AGENT)
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let mut list_resp: BaiduFileListResponse = resp
            .json()
            .await
            .map_err(|e| StorageError::Other(format!("Failed to parse list response: {}", e)))?;

        // 检查 Token 过期并自动续期
        if list_resp.errno == 111 || list_resp.errno == -6 {
            self.try_refresh_token().await?;
            let new_token = self.get_access_token().await;
            let retry_url = format!(
                "{}?method=list&dir={}&limit=1000&order=name&desc=0&web=web&access_token={}",
                BAIDU_XPAN_FILE_URL,
                url_encode(&full_dir),
                new_token
            );
            let retry_resp = self
                .client
                .get(&retry_url)
                .header(USER_AGENT, BAIDU_PCS_USER_AGENT)
                .send()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?;
            list_resp = retry_resp
                .json()
                .await
                .map_err(|e| StorageError::Other(e.to_string()))?;
        }

        if list_resp.errno != 0 {
            return Err(StorageError::Other(format!(
                "Failed to list directory {}: errno={}, msg={:?}",
                full_dir, list_resp.errno, list_resp.errmsg
            )));
        }

        let mut entries = Vec::with_capacity(list_resp.list.len());
        let mut path_cache = self.path_to_fs_id.write().await;

        for item in list_resp.list {
            let filename = item.name().to_string();
            // 构造前端识别的相对路径
            let item_rel_path = if norm_path == "/" {
                format!("/{}", filename)
            } else {
                format!("{}/{}", norm_path, filename)
            };

            // 记录路径映射
            path_cache.insert(item.path.clone(), item.fs_id);
            path_cache.insert(self.resolve_full_path(&item_rel_path), item.fs_id);

            // 推断 mime_type
            let mime_type = if item.is_dir() {
                "inode/directory".to_string()
            } else if let Some(cat) = item.category {
                match cat {
                    1 => "video/mp4".to_string(),
                    2 => "audio/mpeg".to_string(),
                    3 => "image/jpeg".to_string(),
                    4 => "application/pdf".to_string(),
                    _ => mime_guess::from_path(&filename)
                        .first_or_octet_stream()
                        .to_string(),
                }
            } else {
                mime_guess::from_path(&filename)
                    .first_or_octet_stream()
                    .to_string()
            };

            // 提取缩略图 URL
            let etag_val = format!("baidu_fs_{}", item.fs_id);

            entries.push(RemoteEntry {
                path: item_rel_path,
                name: filename,
                is_dir: item.is_dir(),
                size: item.size,
                modified_at: item.server_mtime,
                etag: Some(etag_val),
                mime_type,
            });
        }

        let parent_path = if norm_path == "/" {
            None
        } else {
            Some(extract_mounted_parent(&norm_path))
        };

        Ok(RemoteBrowseResult {
            current_path: norm_path,
            parent_path,
            entries,
        })
    }

    /// 精确读取指定范围的字节切片（用于 EXIF / 头部解析）
    async fn read_range(&self, relative_path: &str, offset: u64, length: usize) -> Result<Bytes, StorageError> {
        let fs_id = self.get_fs_id_for_path(relative_path).await?;
        let dlink = self.get_dlink_by_fs_id(fs_id).await?;
        let token = self.get_access_token().await;

        let full_dlink = if dlink.contains('?') {
            format!("{}&access_token={}", dlink, token)
        } else {
            format!("{}?access_token={}", dlink, token)
        };

        let end_offset = offset + (length as u64) - 1;
        let range_header = format!("bytes={}-{}", offset, end_offset);

        let resp = self
            .client
            .get(&full_dlink)
            .header(USER_AGENT, BAIDU_PCS_USER_AGENT)
            .header(RANGE, HeaderValue::from_str(&range_header).unwrap())
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let status = resp.status();
        if !status.is_success() && status != reqwest::StatusCode::PARTIAL_CONTENT {
            return Err(StorageError::Network(format!(
                "Read range failed with HTTP status: {}",
                status
            )));
        }

        let bytes = resp
            .bytes()
            .await
            .map_err(|e| StorageError::Io(e.to_string()))?;

        Ok(bytes)
    }

    /// 获取完整文件流（用于流媒体播放与常规下载）
    async fn open_stream(&self, relative_path: &str) -> Result<Box<dyn AsyncRead + Unpin + Send>, StorageError> {
        let fs_id = self.get_fs_id_for_path(relative_path).await?;
        let dlink = self.get_dlink_by_fs_id(fs_id).await?;
        let token = self.get_access_token().await;

        let full_dlink = if dlink.contains('?') {
            format!("{}&access_token={}", dlink, token)
        } else {
            format!("{}?access_token={}", dlink, token)
        };

        let resp = self
            .client
            .get(&full_dlink)
            .header(USER_AGENT, BAIDU_PCS_USER_AGENT)
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        if !resp.status().is_success() {
            return Err(StorageError::Network(format!(
                "Open stream failed with HTTP status: {}",
                resp.status()
            )));
        }

        let byte_stream = resp
            .bytes_stream()
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e));

        let stream_reader = StreamReader::new(byte_stream);
        Ok(Box::new(stream_reader))
    }

    /// 写入文件（百度网盘需走三阶段分片上传，暂不支持单次直接写入）
    async fn write_file(&self, _relative_path: &str, _data: Box<dyn AsyncRead + Unpin + Send>) -> Result<(), StorageError> {
        Err(StorageError::Other(
            "Direct write_file is not supported on BaiduNetdisk yet. Use multi-part upload.".into(),
        ))
    }

    /// 删除文件
    async fn delete_file(&self, relative_path: &str) -> Result<(), StorageError> {
        let full_path = self.resolve_full_path(relative_path);
        let token = self.get_access_token().await;

        let file_list_json = serde_json::to_string(&vec![full_path.clone()])
            .map_err(|e| StorageError::Other(e.to_string()))?;

        let url = format!(
            "{}?method=filemanager&opera=delete&access_token={}",
            BAIDU_XPAN_FILE_URL, token
        );

        let params = [("filelist", file_list_json)];

        let resp = self
            .client
            .post(&url)
            .header(USER_AGENT, BAIDU_PCS_USER_AGENT)
            .form(&params)
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let res_json: serde_json::Value = resp
            .json()
            .await
            .map_err(|e| StorageError::Other(e.to_string()))?;

        if let Some(errno) = res_json.get("errno").and_then(|v| v.as_i64()) {
            if errno != 0 {
                return Err(StorageError::Other(format!(
                    "Delete failed on BaiduPan: errno={}, info={:?}",
                    errno, res_json
                )));
            }
        }

        Ok(())
    }
}

// ==========================================
// 百度开放平台 OAuth 辅助函数
// ==========================================

impl BaiduPanProvider {
    /// 步骤 1（扫码授权）：申请 Device Code 和二维码
    pub async fn start_device_code(
        client: &reqwest::Client,
        client_id: &str,
    ) -> Result<BaiduDeviceCodeResponse, StorageError> {
        let params = [
            ("response_type", "device_code"),
            ("client_id", client_id),
            ("scope", "basic,netdisk"),
        ];

        let resp = client
            .post(BAIDU_OAUTH_DEVICE_CODE_URL)
            .header(USER_AGENT, BAIDU_PCS_USER_AGENT)
            .form(&params)
            .send()
            .await
            .map_err(|e| StorageError::ConnectionFailed(e.to_string()))?;

        if !resp.status().is_success() {
            return Err(StorageError::ConnectionFailed(format!(
                "Failed to request device_code: HTTP {}",
                resp.status()
            )));
        }

        let device_resp: BaiduDeviceCodeResponse = resp
            .json()
            .await
            .map_err(|e| StorageError::Other(format!("Failed to parse device_code json: {}", e)))?;

        Ok(device_resp)
    }

    /// 步骤 2（扫码授权轮询）：使用 device_code 轮询 Token
    pub async fn poll_device_token(
        client: &reqwest::Client,
        client_id: &str,
        client_secret: &str,
        device_code: &str,
    ) -> Result<BaiduOAuthTokenResponse, StorageError> {
        let params = [
            ("grant_type", "device_token"),
            ("code", device_code),
            ("client_id", client_id),
            ("client_secret", client_secret),
        ];

        let resp = client
            .post(BAIDU_OAUTH_TOKEN_URL)
            .header(USER_AGENT, BAIDU_PCS_USER_AGENT)
            .form(&params)
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let token_resp: BaiduOAuthTokenResponse = resp
            .json()
            .await
            .map_err(|e| StorageError::Other(format!("Failed to parse token response: {}", e)))?;

        Ok(token_resp)
    }

    /// 网页授权：使用 authorization_code 换取 Token
    pub async fn exchange_code_for_token(
        client: &reqwest::Client,
        client_id: &str,
        client_secret: &str,
        code: &str,
        redirect_uri: &str,
    ) -> Result<BaiduTokenDto, StorageError> {
        let params = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("redirect_uri", redirect_uri),
        ];

        let resp = client
            .post(BAIDU_OAUTH_TOKEN_URL)
            .header(USER_AGENT, BAIDU_PCS_USER_AGENT)
            .form(&params)
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let token_resp: BaiduOAuthTokenResponse = resp
            .json()
            .await
            .map_err(|e| StorageError::Other(format!("Failed to parse token json: {}", e)))?;

        if let Some(err) = token_resp.error {
            return Err(StorageError::AuthFailed(format!(
                "Token exchange error: {}, desc: {:?}",
                err, token_resp.error_description
            )));
        }

        let access_token = token_resp
            .access_token
            .ok_or_else(|| StorageError::AuthFailed("No access_token returned".into()))?;
        let refresh_token = token_resp
            .refresh_token
            .unwrap_or_default();
        let expires_in = token_resp.expires_in.unwrap_or(2592000);

        Ok(BaiduTokenDto {
            access_token,
            refresh_token,
            expires_in,
            scope: token_resp.scope,
        })
    }

    /// 使用 refresh_token 刷新 access_token
    pub async fn refresh_access_token(
        client: &reqwest::Client,
        client_id: &str,
        client_secret: &str,
        refresh_token: &str,
    ) -> Result<BaiduTokenDto, StorageError> {
        let params = [
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
            ("client_id", client_id),
            ("client_secret", client_secret),
        ];

        let resp = client
            .post(BAIDU_OAUTH_TOKEN_URL)
            .header(USER_AGENT, BAIDU_PCS_USER_AGENT)
            .form(&params)
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let token_resp: BaiduOAuthTokenResponse = resp
            .json()
            .await
            .map_err(|e| StorageError::Other(format!("Failed to parse refresh token: {}", e)))?;

        if let Some(err) = token_resp.error {
            return Err(StorageError::AuthFailed(format!(
                "Token refresh error: {}, desc: {:?}",
                err, token_resp.error_description
            )));
        }

        let access_token = token_resp
            .access_token
            .ok_or_else(|| StorageError::AuthFailed("No access_token returned from refresh".into()))?;
        let new_refresh_token = token_resp
            .refresh_token
            .unwrap_or_else(|| refresh_token.to_string());
        let expires_in = token_resp.expires_in.unwrap_or(2592000);

        Ok(BaiduTokenDto {
            access_token,
            refresh_token: new_refresh_token,
            expires_in,
            scope: token_resp.scope,
        })
    }

    /// 查询当前用户基础信息与网盘昵称
    pub async fn get_user_info(
        client: &reqwest::Client,
        access_token: &str,
    ) -> Result<BaiduUserInfoDto, StorageError> {
        let url = format!(
            "{}?method=uinfo&access_token={}",
            BAIDU_XPAN_NAS_URL, access_token
        );

        let resp = client
            .get(&url)
            .header(USER_AGENT, BAIDU_PCS_USER_AGENT)
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let uinfo: BaiduNasUinfoResponse = resp
            .json()
            .await
            .map_err(|e| StorageError::Other(format!("Failed to parse uinfo json: {}", e)))?;

        if uinfo.errno != 0 {
            return Err(StorageError::Other(format!(
                "Failed to get user info: errno={}, errmsg={:?}",
                uinfo.errno, uinfo.errmsg
            )));
        }

        let baidu_name = uinfo.baidu_name.unwrap_or_else(|| "BaiduUser".to_string());
        let netdisk_name = uinfo.netdisk_name.unwrap_or_else(|| baidu_name.clone());
        let uk = uinfo.uk.unwrap_or(0);

        Ok(BaiduUserInfoDto {
            baidu_name,
            netdisk_name,
            uk,
            avatar_url: uinfo.avatar_url,
            vip_type: uinfo.vip_type,
        })
    }
}
