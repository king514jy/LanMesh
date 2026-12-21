use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use bytes::Bytes;
use futures_util::TryStreamExt;
use reqwest::header::{HeaderMap, HeaderValue, AUTHORIZATION, RANGE, REFERER, USER_AGENT};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncRead;
use tokio::sync::RwLock;
use tokio_util::io::StreamReader;
use base64::Engine;

use crate::db_storage::{extract_mounted_parent, normalize_mounted_path};
use crate::storage_provider::{RemoteBrowseResult, RemoteEntry, StorageError, StorageProvider};
use mesh_protocol::rest::AliyunTokenDto;

/// 官方客户端通用 User-Agent
const ALIYUN_PASSPORT_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
const ALIYUN_PASSPORT_REFERER: &str = "https://passport.aliyundrive.com/";

/// 阿里云盘官方 Passport 二维码登录端点 (免企业/开发者认证，纯原生直连)
pub const ALIYUN_PASSPORT_QRCODE_GENERATE_URL: &str =
    "https://passport.aliyundrive.com/newlogin/qrcode/generate.do";
pub const ALIYUN_PASSPORT_QRCODE_QUERY_URL: &str =
    "https://passport.aliyundrive.com/newlogin/qrcode/query.do";

/// 官方 Auth 凭证刷新端点
pub const ALIYUN_AUTH_TOKEN_URL: &str = "https://auth.aliyundrive.com/v2/account/token";

/// 兼容常量：历史 OAuth 网页端点
pub const ALIYUN_OAUTH_AUTHORIZE_URL: &str = "https://openapi.alipan.com/oauth/authorize";

/// 官方用户信息端点
pub const ALIYUN_USER_INFO_URL: &str = "https://user.aliyundrive.com/v2/user/get";

/// 官方文件列表与下载直链端点
pub const ALIYUN_FILE_LIST_URL: &str = "https://api.aliyundrive.com/adrive/v3/file/list";
pub const ALIYUN_FILE_DOWNLOAD_URL: &str = "https://api.aliyundrive.com/v2/file/get_download_url";

/// 阿里云盘扫码二维码响应结构
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AliyunQrCodeResponse {
    pub sid: Option<String>,
    #[serde(rename = "qrCodeUrl")]
    pub qr_code_url: Option<String>,
    pub code_content: Option<String>,
    pub code: Option<String>,
    pub message: Option<String>,
}

/// 阿里云盘扫码状态响应结构
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AliyunQrCodeStatusResponse {
    pub status: Option<String>, // "pending" | "scan_wait_confirm" | "success" | "expired" | "error"
    pub auth_code: Option<String>,
    pub message: Option<String>,
    pub tokens: Option<AliyunTokenDto>,
    pub user_info: Option<mesh_protocol::rest::AliyunUserInfoDto>,
}

// ================= Passport 内部请求与响应数据模型 =================

#[derive(Debug, Deserialize)]
struct PassportGenerateResponse {
    content: Option<PassportGenerateContent>,
    #[serde(rename = "hasError")]
    has_error: Option<bool>,
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PassportGenerateContent {
    data: Option<PassportGenerateData>,
    status: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct PassportGenerateData {
    #[serde(rename = "codeContent")]
    code_content: Option<String>,
    #[serde(rename = "ckCode")]
    ck_code: Option<String>,
    t: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct PassportQueryResponse {
    content: Option<PassportQueryContent>,
    #[serde(rename = "hasError")]
    has_error: Option<bool>,
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PassportQueryContent {
    data: Option<PassportQueryData>,
    status: Option<i64>,
}

#[derive(Debug, Deserialize)]
struct PassportQueryData {
    #[serde(rename = "qrCodeStatus")]
    qr_code_status: Option<String>, // "WAITING" | "SCANED" | "CONFIRMED" | "EXPIRED" | "CANCELED"
    #[serde(rename = "bizExt")]
    biz_ext: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BizExtWrapper {
    pds_login_result: Option<PdsLoginResult>,
    #[serde(rename = "accessToken")]
    access_token: Option<String>,
    #[serde(rename = "refreshToken")]
    refresh_token: Option<String>,
    #[serde(rename = "defaultDriveId")]
    default_drive_id: Option<String>,
    #[serde(rename = "userId")]
    user_id: Option<String>,
    #[serde(rename = "nickName")]
    nick_name: Option<String>,
    avatar: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PdsLoginResult {
    #[serde(rename = "accessToken")]
    access_token: Option<String>,
    #[serde(rename = "refreshToken")]
    refresh_token: Option<String>,
    #[serde(rename = "expiresIn")]
    expires_in: Option<u64>,
    #[serde(rename = "tokenType")]
    token_type: Option<String>,
    #[serde(rename = "userId")]
    user_id: Option<String>,
    #[serde(rename = "userName")]
    user_name: Option<String>,
    #[serde(rename = "nickName")]
    nick_name: Option<String>,
    avatar: Option<String>,
    #[serde(rename = "defaultDriveId")]
    default_drive_id: Option<String>,
}

impl AliyunPanProvider {
    /// 步骤 1（官方原生扫码启动）：请求阿里云 Passport 登录二维码并本地生成 SVG Data URL
    pub async fn start_qrcode(
        client: &reqwest::Client,
        _client_id: &str,
        _client_secret: &str,
        _scopes: &str,
    ) -> Result<AliyunQrCodeResponse, StorageError> {
        let resp = client
            .get(ALIYUN_PASSPORT_QRCODE_GENERATE_URL)
            .header(USER_AGENT, ALIYUN_PASSPORT_UA)
            .header(REFERER, ALIYUN_PASSPORT_REFERER)
            .query(&[
                ("appName", "aliyun_drive"),
                ("fromSite", "52"),
                ("appEntryPoint", "tb"),
                ("isMobile", "false"),
                ("lang", "zh_CN"),
                ("_bx-v", "2.5.2"),
            ])
            .send()
            .await
            .map_err(|e| StorageError::ConnectionFailed(e.to_string()))?;

        if !resp.status().is_success() {
            let err_text = resp.text().await.unwrap_or_default();
            return Err(StorageError::ConnectionFailed(format!(
                "Failed to request passport qrcode: {}",
                err_text
            )));
        }

        let gen_resp: PassportGenerateResponse = resp
            .json()
            .await
            .map_err(|e| StorageError::Other(format!("Failed to parse passport qrcode json: {}", e)))?;

        if gen_resp.has_error.unwrap_or(false) {
            return Err(StorageError::ConnectionFailed(
                gen_resp.message.unwrap_or_else(|| "Passport qrcode error".into()),
            ));
        }

        let content = gen_resp
            .content
            .and_then(|c| c.data)
            .ok_or_else(|| StorageError::Other("Empty data in passport qrcode response".into()))?;

        let code_content = content
            .code_content
            .ok_or_else(|| StorageError::Other("Missing codeContent in response".into()))?;
        let ck_code = content.ck_code.unwrap_or_default();
        let t = content.t.unwrap_or(0);

        // 使用本地 qrcode crate 生成清晰的 SVG 二维码 Data URL
        let qr_svg = qrcode::QrCode::new(code_content.as_bytes())
            .map_err(|e| StorageError::Other(format!("Failed to generate qrcode svg: {}", e)))?
            .render::<qrcode::render::svg::Color>()
            .build();

        let svg_b64 = base64::engine::general_purpose::STANDARD.encode(qr_svg.as_bytes());
        let qr_data_url = format!("data:image/svg+xml;base64,{}", svg_b64);

        // sid 编码存放 ck_code 与 t，便于状态轮询传递
        let sid = format!("{}|{}", t, ck_code);

        Ok(AliyunQrCodeResponse {
            sid: Some(sid),
            qr_code_url: Some(qr_data_url),
            code_content: Some(code_content),
            code: None,
            message: None,
        })
    }

    /// 步骤 2（官方原生扫码轮询）：轮询 passport 检查用户是否在手机阿里云盘 App 上确认登录
    pub async fn poll_qrcode_status(
        client: &reqwest::Client,
        sid: &str,
    ) -> Result<AliyunQrCodeStatusResponse, StorageError> {
        let parts: Vec<&str> = sid.split('|').collect();
        if parts.len() < 2 {
            return Err(StorageError::Other("Invalid sid format (expected t|ckCode)".into()));
        }
        let t = parts[0];
        let ck_code = parts[1];

        let mut form_params = HashMap::new();
        form_params.insert("appName", "aliyun_drive");
        form_params.insert("fromSite", "52");
        form_params.insert("appEntryPoint", "tb");
        form_params.insert("_bx-v", "2.5.2");
        form_params.insert("ckCode", ck_code);
        form_params.insert("t", t);

        let resp = client
            .post(ALIYUN_PASSPORT_QRCODE_QUERY_URL)
            .header(USER_AGENT, ALIYUN_PASSPORT_UA)
            .header(REFERER, ALIYUN_PASSPORT_REFERER)
            .form(&form_params)
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        if !resp.status().is_success() {
            return Err(StorageError::Network(format!("Query failed: HTTP {}", resp.status())));
        }

        let query_resp: PassportQueryResponse = resp
            .json()
            .await
            .map_err(|e| StorageError::Other(format!("Failed to parse query response: {}", e)))?;

        let data = query_resp
            .content
            .and_then(|c| c.data)
            .ok_or_else(|| StorageError::Other("Missing data in passport query response".into()))?;

        let raw_status = data.qr_code_status.unwrap_or_else(|| "WAITING".into());

        match raw_status.as_str() {
            "WAITING" => Ok(AliyunQrCodeStatusResponse {
                status: Some("pending".into()),
                auth_code: None,
                message: Some("等待手机扫码...".into()),
                tokens: None,
                user_info: None,
            }),
            "SCANED" => Ok(AliyunQrCodeStatusResponse {
                status: Some("scan_wait_confirm".into()),
                auth_code: None,
                message: Some("已扫码，请在手机上点击确认登录".into()),
                tokens: None,
                user_info: None,
            }),
            "EXPIRED" => Ok(AliyunQrCodeStatusResponse {
                status: Some("expired".into()),
                auth_code: None,
                message: Some("二维码已过期，请重新生成".into()),
                tokens: None,
                user_info: None,
            }),
            "CANCELED" => Ok(AliyunQrCodeStatusResponse {
                status: Some("error".into()),
                auth_code: None,
                message: Some("用户取消了扫码授权".into()),
                tokens: None,
                user_info: None,
            }),
            "CONFIRMED" => {
                // 扫码确认成功，从 bizExt 中提取直出的 Token 与用户信息
                let biz_ext = data.biz_ext.ok_or_else(|| {
                    StorageError::Other("Confirmed but missing bizExt".into())
                })?;

                let decoded_bytes = base64::engine::general_purpose::STANDARD
                    .decode(biz_ext.as_bytes())
                    .map_err(|e| StorageError::Other(format!("Failed to base64 decode bizExt: {}", e)))?;

                let wrapper: BizExtWrapper = serde_json::from_slice(&decoded_bytes)
                    .map_err(|e| StorageError::Other(format!("Failed to parse bizExt json: {}", e)))?;

                let (access_token, refresh_token, exp_in, token_type, user_id, nick_name, avatar, default_drive_id) =
                    if let Some(pds) = wrapper.pds_login_result {
                        (
                            pds.access_token.unwrap_or_default(),
                            pds.refresh_token.unwrap_or_default(),
                            pds.expires_in.unwrap_or(7200),
                            pds.token_type,
                            pds.user_id.unwrap_or_default(),
                            pds.nick_name.or(pds.user_name).unwrap_or_else(|| "阿里云盘用户".into()),
                            pds.avatar,
                            pds.default_drive_id,
                        )
                    } else {
                        (
                            wrapper.access_token.unwrap_or_default(),
                            wrapper.refresh_token.unwrap_or_default(),
                            7200,
                            Some("Bearer".to_string()),
                            wrapper.user_id.unwrap_or_default(),
                            wrapper.nick_name.unwrap_or_else(|| "阿里云盘用户".into()),
                            wrapper.avatar,
                            wrapper.default_drive_id,
                        )
                    };

                if access_token.is_empty() || refresh_token.is_empty() {
                    return Err(StorageError::AuthFailed("Missing token in confirmed response".into()));
                }

                let tokens = AliyunTokenDto {
                    access_token: access_token.clone(),
                    refresh_token,
                    expires_in: exp_in,
                    token_type,
                    default_drive_id: default_drive_id.clone(),
                    user_id: Some(user_id.clone()),
                };

                let user_info = mesh_protocol::rest::AliyunUserInfoDto {
                    user_id,
                    name: nick_name,
                    avatar,
                    default_drive_id,
                    resource_drive_id: None,
                    backup_drive_id: None,
                };

                Ok(AliyunQrCodeStatusResponse {
                    status: Some("success".into()),
                    auth_code: None,
                    message: Some("授权成功".into()),
                    tokens: Some(tokens),
                    user_info: Some(user_info),
                })
            }
            other => Ok(AliyunQrCodeStatusResponse {
                status: Some("pending".into()),
                auth_code: None,
                message: Some(format!("扫码状态: {}", other)),
                tokens: None,
                user_info: None,
            }),
        }
    }

    /// 兼容历史接口：换取 Token（开放平台已关闭个人入驻，推荐扫码登录）
    pub async fn exchange_code_for_token(
        _client: &reqwest::Client,
        _client_id: &str,
        _client_secret: &str,
        _code: &str,
    ) -> Result<AliyunTokenDto, StorageError> {
        Err(StorageError::AuthFailed(
            "开放平台已停止个人开发者接入，请直接使用手机阿里云盘 App 扫码登录".into(),
        ))
    }

    /// 刷新官方 Token（纯原生直连，零 client_secret）
    pub async fn refresh_token_raw(
        client: &reqwest::Client,
        refresh_token: &str,
    ) -> Result<AliyunOAuthTokenResponse, StorageError> {
        let body = serde_json::json!({
            "grant_type": "refresh_token",
            "refresh_token": refresh_token,
        });

        let resp = client
            .post(ALIYUN_AUTH_TOKEN_URL)
            .json(&body)
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let token_resp: AliyunOAuthTokenResponse = resp
            .json()
            .await
            .map_err(|e| StorageError::Other(format!("Failed to parse token json: {}", e)))?;

        Ok(token_resp)
    }

    /// 获取用户信息及 Drive ID
    pub async fn fetch_user_drive_info(
        client: &reqwest::Client,
        access_token: &str,
    ) -> Result<mesh_protocol::rest::AliyunUserInfoDto, StorageError> {
        let resp = client
            .post(ALIYUN_USER_INFO_URL)
            .header(AUTHORIZATION, format!("Bearer {}", access_token))
            .json(&serde_json::json!({}))
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let drive_resp: AliyunDriveInfoResponse = resp
            .json()
            .await
            .map_err(|e| StorageError::Other(format!("Failed to parse drive info: {}", e)))?;

        let default_did = drive_resp
            .default_drive_id
            .clone()
            .or_else(|| drive_resp.resource_drive_id.clone())
            .or_else(|| drive_resp.backup_drive_id.clone());

        Ok(mesh_protocol::rest::AliyunUserInfoDto {
            user_id: drive_resp.user_id.unwrap_or_default(),
            name: drive_resp.name.unwrap_or_else(|| "阿里云盘用户".into()),
            avatar: drive_resp.avatar,
            default_drive_id: default_did,
            resource_drive_id: drive_resp.resource_drive_id,
            backup_drive_id: drive_resp.backup_drive_id,
        })
    }
}

// ================= 文件模型与响应模型 =================

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AliyunFileItem {
    pub drive_id: Option<String>,
    pub file_id: String,
    pub parent_file_id: Option<String>,
    pub name: String,
    pub size: Option<u64>,
    pub file_extension: Option<String>,
    pub content_hash: Option<String>,
    pub category: Option<String>,
    #[serde(rename = "type")]
    pub item_type: String, // "file" | "folder"
    pub thumbnail: Option<String>,
    pub url: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

impl AliyunFileItem {
    pub fn is_dir(&self) -> bool {
        self.item_type == "folder"
    }

    pub fn size_u64(&self) -> u64 {
        self.size.unwrap_or(0)
    }
}

/// 阿里云盘文件列表响应结构
#[derive(Debug, Deserialize)]
pub struct AliyunFileListResponse {
    #[serde(default)]
    pub items: Vec<AliyunFileItem>,
    pub next_marker: Option<String>,
}

/// 阿里云盘用户 Drive 信息响应结构
#[derive(Debug, Deserialize)]
pub struct AliyunDriveInfoResponse {
    pub user_id: Option<String>,
    #[serde(alias = "nick_name")]
    pub name: Option<String>,
    pub avatar: Option<String>,
    pub default_drive_id: Option<String>,
    pub resource_drive_id: Option<String>,
    pub backup_drive_id: Option<String>,
}

/// 阿里云盘 Token 响应
#[derive(Debug, Clone, Deserialize)]
pub struct AliyunOAuthTokenResponse {
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub expires_in: Option<u64>,
    pub token_type: Option<String>,
    pub default_drive_id: Option<String>,
    pub user_id: Option<String>,
    pub code: Option<String>,
    pub message: Option<String>,
}

/// 阿里云盘下载地址响应结构
#[derive(Debug, Deserialize)]
pub struct AliyunDownloadUrlResponse {
    pub url: Option<String>,
    pub expiration: Option<String>,
    pub method: Option<String>,
    pub size: Option<u64>,
}

/// 下载直链缓存项（有效时长通常在 15 分钟到几小时不等）
#[derive(Debug, Clone)]
struct CachedDownloadUrl {
    url: String,
    cached_at: Instant,
}

/// 阿里云盘存储驱动 Provider
pub struct AliyunPanProvider {
    pub mount_id: String,
    pub endpoint_url: String,
    pub root_path: String,
    pub client_id: String,
    pub client_secret: String,
    pub drive_id: String,
    pub access_token: Arc<RwLock<String>>,
    pub refresh_token: Arc<RwLock<String>>,
    pub token_expires_at: Arc<RwLock<Instant>>,
    client: reqwest::Client,
    /// 路径到 file_id 的映射缓存
    path_file_id_cache: Arc<RwLock<HashMap<String, String>>>,
    /// file_id 对应的下载直链缓存
    download_url_cache: Arc<RwLock<HashMap<String, CachedDownloadUrl>>>,
}

impl AliyunPanProvider {
    pub fn new(
        mount_id: String,
        endpoint_url: String,
        root_path: String,
        client_id: String,
        client_secret: String,
        drive_id: String,
        access_token: String,
        refresh_token: String,
        expires_in_secs: u64,
    ) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_default();

        let expires_at = Instant::now() + Duration::from_secs(expires_in_secs.saturating_sub(120));

        let mut path_cache = HashMap::new();
        path_cache.insert("/".to_string(), "root".to_string());
        path_cache.insert("".to_string(), "root".to_string());

        Self {
            mount_id,
            endpoint_url,
            root_path,
            client_id,
            client_secret,
            drive_id,
            access_token: Arc::new(RwLock::new(access_token)),
            refresh_token: Arc::new(RwLock::new(refresh_token)),
            token_expires_at: Arc::new(RwLock::new(expires_at)),
            client,
            path_file_id_cache: Arc::new(RwLock::new(path_cache)),
            download_url_cache: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// 获取有效的 access_token（并在临近过期时自动使用 refresh_token 刷新）
    pub async fn get_access_token(&self) -> String {
        {
            let expires_at = *self.token_expires_at.read().await;
            if Instant::now() < expires_at {
                return self.access_token.read().await.clone();
            }
        }

        if let Ok(new_token) = self.refresh_access_token().await {
            return new_token;
        }

        self.access_token.read().await.clone()
    }

    /// 刷新 access_token (官方原生端点，无需 client_secret)
    pub async fn refresh_access_token(&self) -> Result<String, StorageError> {
        let refresh_tok = self.refresh_token.read().await.clone();
        if refresh_tok.is_empty() {
            return Err(StorageError::AuthFailed("Missing refresh_token".into()));
        }

        let token_resp = Self::refresh_token_raw(&self.client, &refresh_tok).await?;

        if let Some(new_access) = token_resp.access_token {
            let mut access_guard = self.access_token.write().await;
            *access_guard = new_access.clone();

            if let Some(new_refresh) = token_resp.refresh_token {
                let mut refresh_guard = self.refresh_token.write().await;
                *refresh_guard = new_refresh;
            }

            let exp_secs = token_resp.expires_in.unwrap_or(7200);
            let mut exp_guard = self.token_expires_at.write().await;
            *exp_guard = Instant::now() + Duration::from_secs(exp_secs.saturating_sub(180));

            return Ok(new_access);
        }

        Err(StorageError::AuthFailed(
            token_resp.message.unwrap_or_else(|| "Failed to refresh token".into()),
        ))
    }

    /// 获取用户驱动 drive_id
    pub async fn fetch_drive_id(&self) -> Result<String, StorageError> {
        if !self.drive_id.is_empty() {
            return Ok(self.drive_id.clone());
        }

        let token = self.get_access_token().await;
        let info = Self::fetch_user_drive_info(&self.client, &token).await?;

        if let Some(did) = info.default_drive_id.or(info.resource_drive_id).or(info.backup_drive_id) {
            return Ok(did);
        }

        Err(StorageError::NotFound("No valid drive_id found".into()))
    }

    /// 解析路径对应的 file_id（根目录为 "root"）
    pub async fn resolve_file_id(&self, normalized_path: &str) -> Result<String, StorageError> {
        let norm = normalize_mounted_path(normalized_path);
        if norm.is_empty() || norm == "/" {
            return Ok("root".to_string());
        }

        {
            let cache = self.path_file_id_cache.read().await;
            if let Some(fid) = cache.get(&norm) {
                return Ok(fid.clone());
            }
        }

        let parent_path = extract_mounted_parent(&norm);
        let parent_fid = Box::pin(self.resolve_file_id(&parent_path)).await?;

        // 在父目录中检索
        let entries = self.list_directory_items(&parent_fid, &parent_path).await?;
        let target_name = norm.rsplit('/').next().unwrap_or(&norm);

        for entry in entries {
            if entry.name == target_name {
                let fid = entry.file_id.clone();
                let mut cache = self.path_file_id_cache.write().await;
                cache.insert(norm.clone(), fid.clone());
                return Ok(fid);
            }
        }

        Err(StorageError::NotFound(format!("Path not found: {}", norm)))
    }

    /// 查询某个 parent_file_id 下的直属项
    pub async fn list_directory_items(
        &self,
        parent_file_id: &str,
        parent_path: &str,
    ) -> Result<Vec<AliyunFileItem>, StorageError> {
        let token = self.get_access_token().await;
        let drive_id = self.fetch_drive_id().await?;

        let mut all_items = Vec::new();
        let mut marker: Option<String> = None;

        loop {
            let mut body = serde_json::json!({
                "drive_id": drive_id,
                "parent_file_id": parent_file_id,
                "limit": 100,
                "all": false,
                "fields": "*",
                "order_by": "name",
                "order_direction": "ASC"
            });

            if let Some(m) = &marker {
                body["marker"] = serde_json::Value::String(m.clone());
            }

            let resp = self
                .client
                .post(ALIYUN_FILE_LIST_URL)
                .header(AUTHORIZATION, format!("Bearer {}", token))
                .json(&body)
                .send()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?;

            if !resp.status().is_success() {
                let err_text = resp.text().await.unwrap_or_default();
                return Err(StorageError::Other(format!("Aliyun list error: {}", err_text)));
            }

            let list_resp: AliyunFileListResponse = resp
                .json()
                .await
                .map_err(|e| StorageError::Other(format!("Failed to parse list response: {}", e)))?;

            // 写入 path_file_id 缓存
            {
                let mut cache = self.path_file_id_cache.write().await;
                for item in &list_resp.items {
                    let sub_path = if parent_path == "/" {
                        format!("/{}", item.name)
                    } else {
                        format!("{}/{}", parent_path, item.name)
                    };
                    cache.insert(sub_path, item.file_id.clone());
                }
            }

            all_items.extend(list_resp.items);

            if let Some(next) = list_resp.next_marker.filter(|s| !s.is_empty()) {
                marker = Some(next);
            } else {
                break;
            }
        }

        Ok(all_items)
    }

    /// 获取文件的公网限时下载直链
    pub async fn get_download_url(&self, file_id: &str) -> Result<String, StorageError> {
        {
            let cache = self.download_url_cache.read().await;
            if let Some(cached) = cache.get(file_id) {
                // 缓存 10 分钟
                if cached.cached_at.elapsed() < Duration::from_secs(600) {
                    return Ok(cached.url.clone());
                }
            }
        }

        let token = self.get_access_token().await;
        let drive_id = self.fetch_drive_id().await?;

        let body = serde_json::json!({
            "drive_id": drive_id,
            "file_id": file_id,
            "expire_sec": 14400, // 4小时有效期
        });

        let resp = self
            .client
            .post(ALIYUN_FILE_DOWNLOAD_URL)
            .header(AUTHORIZATION, format!("Bearer {}", token))
            .json(&body)
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let dl_resp: AliyunDownloadUrlResponse = resp
            .json()
            .await
            .map_err(|e| StorageError::Other(format!("Failed to parse download url: {}", e)))?;

        if let Some(url) = dl_resp.url {
            let mut cache = self.download_url_cache.write().await;
            cache.insert(
                file_id.to_string(),
                CachedDownloadUrl {
                    url: url.clone(),
                    cached_at: Instant::now(),
                },
            );
            return Ok(url);
        }

        Err(StorageError::NotFound(format!("Download URL not available for file_id: {}", file_id)))
    }

    /// 打开远程文件流（支持 HTTP Range 视频流与断点下载）
    pub async fn open_stream_with_range(
        &self,
        relative_path: &str,
        range_header: Option<&str>,
    ) -> Result<
        (
            Box<dyn AsyncRead + Unpin + Send>,
            reqwest::StatusCode,
            HeaderMap,
        ),
        StorageError,
    > {
        let file_id = self.resolve_file_id(relative_path).await?;
        let download_url = self.get_download_url(&file_id).await?;

        let mut req = self.client.get(&download_url);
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
        let async_reader = Box::new(StreamReader::new(stream));

        Ok((async_reader, status, headers))
    }
}

#[async_trait::async_trait]
impl StorageProvider for AliyunPanProvider {
    async fn test_connection(&self) -> Result<(), StorageError> {
        let token = self.get_access_token().await;
        if token.is_empty() {
            return Err(StorageError::AuthFailed("Access token is empty".into()));
        }

        let _ = self.fetch_drive_id().await?;
        let _ = self.list_directory_items("root", "/").await?;
        Ok(())
    }

    async fn browse(&self, relative_path: &str) -> Result<RemoteBrowseResult, StorageError> {
        let norm = normalize_mounted_path(relative_path);
        let file_id = self.resolve_file_id(&norm).await?;
        let items = self.list_directory_items(&file_id, &norm).await?;

        let mut entries = Vec::with_capacity(items.len());

        for item in items {
            let is_dir = item.is_dir();
            let size = item.size_u64();
            let name = item.name;
            let item_path = if norm == "/" {
                format!("/{}", name)
            } else {
                format!("{}/{}", norm, name)
            };

            let mime_type = if is_dir {
                "inode/directory".to_string()
            } else {
                mime_guess::from_path(&name)
                    .first_or_octet_stream()
                    .to_string()
            };

            let etag_val = item
                .content_hash
                .unwrap_or_else(|| format!("aliyun_fid_{}", item.file_id));

            entries.push(RemoteEntry {
                path: item_path,
                name,
                is_dir,
                size,
                modified_at: 0,
                etag: Some(etag_val),
                mime_type,
            });
        }

        let parent_path = if norm == "/" {
            None
        } else {
            Some(extract_mounted_parent(&norm))
        };

        Ok(RemoteBrowseResult {
            current_path: norm,
            parent_path,
            entries,
        })
    }

    async fn read_range(&self, relative_path: &str, offset: u64, length: usize) -> Result<Bytes, StorageError> {
        let file_id = self.resolve_file_id(relative_path).await?;
        let download_url = self.get_download_url(&file_id).await?;

        let end_offset = offset + (length as u64) - 1;
        let range_header = format!("bytes={}-{}", offset, end_offset);

        let resp = self
            .client
            .get(&download_url)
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

    async fn open_stream(&self, relative_path: &str) -> Result<Box<dyn AsyncRead + Unpin + Send>, StorageError> {
        let file_id = self.resolve_file_id(relative_path).await?;
        let download_url = self.get_download_url(&file_id).await?;

        let resp = self
            .client
            .get(&download_url)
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

    async fn write_file(&self, _relative_path: &str, _data: Box<dyn AsyncRead + Unpin + Send>) -> Result<(), StorageError> {
        Err(StorageError::Other(
            "Direct write_file is not supported on AliyunDrive yet. Use multipart upload.".into(),
        ))
    }

    async fn delete_file(&self, _relative_path: &str) -> Result<(), StorageError> {
        Err(StorageError::Other("AliyunPanProvider delete not implemented yet".into()))
    }
}
