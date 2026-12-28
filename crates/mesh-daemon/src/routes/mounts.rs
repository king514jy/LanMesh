use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use axum::{
    body::Body,
    extract::{Path as AxumPath, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Json, Response},
};
use mesh_core::{
    compute_virtual_hash, normalize_mounted_path, AliyunPanProvider, BaiduPanProvider,
    MeshDatabase, StorageError, StorageProvider, WebDavProvider,
};
use mesh_protocol::rest::{
    AliyunAuthCodeRequest, AliyunAuthStartRequest, AliyunAuthStartResponse, AliyunAuthStatusRequest,
    AliyunAuthStatusResponse, AliyunReauthRequest, AliyunTokenDto, AliyunUserInfoDto, ApiResponse,
    BaiduAuthCodeRequest, BaiduAuthStartRequest, BaiduAuthStartResponse, BaiduAuthStatusRequest,
    BaiduAuthStatusResponse, BaiduReauthRequest, BaiduTokenDto, BaiduUserInfoDto, CreateMountRequest,
    ExploreRemoteRequest, ExploreRemoteResponse, GeoFootprintsRequest, MountedBrowseResponse,
    MountedFileDto, PhotoGeoPointDto, StorageMountDto, UpdateMountRequest,
};
use rusqlite::params;
use serde::Deserialize;
use tokio_util::io::ReaderStream;

use crate::state::DaemonState;

pub const DEFAULT_BAIDU_CLIENT_ID: &str = "yeT0iI6G3wN1n3d607aX1rQh";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BaiduMountExtra {
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: Option<i64>,
    pub uk: Option<u64>,
    pub baidu_name: Option<String>,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BaiduAuthSession {
    pub session_id: String,
    pub mode: String, // "device_code" | "web_oauth"
    pub client_id: String,
    pub client_secret: String,
    pub device_code: Option<String>,
    pub status: String, // "pending" | "success" | "expired" | "error"
    pub message: Option<String>,
    pub tokens: Option<BaiduTokenDto>,
    pub user_info: Option<BaiduUserInfoDto>,
    pub created_at: std::time::Instant,
}

static BAIDU_SESSIONS: OnceLock<StdMutex<HashMap<String, BaiduAuthSession>>> = OnceLock::new();

fn get_baidu_sessions() -> &'static StdMutex<HashMap<String, BaiduAuthSession>> {
    BAIDU_SESSIONS.get_or_init(|| StdMutex::new(HashMap::new()))
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AliyunMountExtra {
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: Option<i64>,
    pub drive_id: Option<String>,
    pub user_id: Option<String>,
    pub name: Option<String>,
    pub avatar: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AliyunAuthSession {
    pub session_id: String,
    pub mode: String, // "device_code" | "web_oauth"
    pub client_id: String,
    pub client_secret: String,
    pub sid: Option<String>,
    pub status: String, // "pending" | "scan_wait_confirm" | "success" | "expired" | "error"
    pub message: Option<String>,
    pub tokens: Option<AliyunTokenDto>,
    pub user_info: Option<AliyunUserInfoDto>,
    pub created_at: std::time::Instant,
}

static ALIYUN_SESSIONS: OnceLock<StdMutex<HashMap<String, AliyunAuthSession>>> = OnceLock::new();

fn get_aliyun_sessions() -> &'static StdMutex<HashMap<String, AliyunAuthSession>> {
    ALIYUN_SESSIONS.get_or_init(|| StdMutex::new(HashMap::new()))
}

/// 辅助函数：根据挂载配置实例化 AliyunPanProvider
pub fn create_aliyun_provider(mount: &StorageMountDto) -> Result<AliyunPanProvider, StorageError> {
    let extra_str = mount.extra_json.as_deref().unwrap_or("{}");
    let extra: AliyunMountExtra = serde_json::from_str(extra_str)
        .map_err(|e| StorageError::AuthFailed(format!("Invalid Aliyun extra json: {}", e)))?;

    let client_id = extra.client_id.unwrap_or_default();
    let client_secret = extra.client_secret.unwrap_or_default();
    let drive_id = extra.drive_id.unwrap_or_default();

    Ok(AliyunPanProvider::new(
        mount.mount_id.clone(),
        mount.endpoint_url.clone(),
        mount.root_path.clone(),
        client_id,
        client_secret,
        drive_id,
        extra.access_token,
        extra.refresh_token,
        7200,
    ))
}

pub fn create_baidu_provider(mount: &StorageMountDto) -> Result<BaiduPanProvider, StorageError> {
    let extra_str = mount.extra_json.as_deref().unwrap_or("{}");
    let extra: BaiduMountExtra = serde_json::from_str(extra_str)
        .map_err(|e| StorageError::AuthFailed(format!("Invalid Baidu extra json: {}", e)))?;

    let client_id = extra.client_id.filter(|s| !s.trim().is_empty()).unwrap_or_else(|| DEFAULT_BAIDU_CLIENT_ID.to_string());
    let client_secret = extra.client_secret.unwrap_or_default();

    BaiduPanProvider::new(
        mount.mount_id.clone(),
        client_id,
        client_secret,
        extra.access_token,
        extra.refresh_token,
        mount.root_path.clone(),
    )
}

/// 通用根据挂载配置实例化 StorageProvider
pub fn create_storage_provider(mount: &StorageMountDto) -> Result<Arc<dyn StorageProvider>, StorageError> {
    if mount.protocol == "webdav" {
        let p = WebDavProvider::new(
            mount.mount_id.clone(),
            mount.endpoint_url.clone(),
            mount.root_path.clone(),
            mount.username.as_deref(),
            mount.password.as_deref(),
            &mount.bind_interface,
        )?;
        Ok(Arc::new(p))
    } else if mount.protocol == "baidu" {
        let p = create_baidu_provider(mount)?;
        Ok(Arc::new(p))
    } else if mount.protocol == "aliyun" || mount.protocol == "aliyundrive" || mount.protocol == "alipan" {
        let p = create_aliyun_provider(mount)?;
        Ok(Arc::new(p))
    } else {
        Err(StorageError::Other("Unsupported protocol".to_string()))
    }
}

/// 内部测试挂载连通性（WebDAV 局域网 3 秒快速超时，公网云盘放宽至 10 秒超时）
pub async fn test_mount_internal(mount: &StorageMountDto) -> Result<(), StorageError> {
    let provider = create_storage_provider(mount)?;
    let timeout_ms = if mount.protocol.eq_ignore_ascii_case("webdav") {
        3000
    } else {
        10000
    };
    tokio::time::timeout(std::time::Duration::from_millis(timeout_ms), provider.test_connection())
        .await
        .map_err(|_| StorageError::Network(format!("连接超时 ({}ms)", timeout_ms)))?
}

/// 快速检测挂载端点 TCP 端口是否可达（500ms 超时），用于区分“服务端繁忙超时”与“服务端 IP 离线/漂移”
async fn is_endpoint_tcp_reachable(endpoint_url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(endpoint_url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let Some(port) = parsed.port_or_known_default() else {
        return false;
    };
    let addr = format!("{}:{}", host, port);
    matches!(
        tokio::time::timeout(
            std::time::Duration::from_millis(500),
            tokio::net::TcpStream::connect(&addr),
        )
        .await,
        Ok(Ok(_))
    )
}

/// 收集局域网内已知客户端 IP（本机网卡 IP、局域网对端节点 IP），用于排除自身及其他客户端
pub fn collect_excluded_probe_ips(state: &Arc<DaemonState>) -> Vec<std::net::IpAddr> {
    let mut excluded = Vec::new();
    let net_res = mesh_core::net::NetworkResolver::resolve();
    if let Ok(ip) = net_res.primary_ip.parse::<std::net::IpAddr>() {
        excluded.push(ip);
    }
    for cand in net_res.candidate_ips {
        if let Ok(ip) = cand.parse::<std::net::IpAddr>() {
            excluded.push(ip);
        }
    }
    for peer in state.peers.get_peers() {
        if let Ok(ip) = peer.ip.parse::<std::net::IpAddr>() {
            excluded.push(ip);
        }
        for cand in peer.candidate_ips {
            if let Ok(ip) = cand.parse::<std::net::IpAddr>() {
                excluded.push(ip);
            }
        }
    }
    excluded
}

/// 启动时或定时探活所有已启用的外部局域网 WebDAV 挂载点，并在连通时触发后台目录树爬取入库
pub async fn probe_active_mounts(state: &Arc<DaemonState>) {
    // 自动修复历史误将公网云盘（百度/阿里）加入3秒短超时探活而误标为 offline 的状态，恢复为 active
    {
        if let Ok(conn) = state.conn.lock() {
            let _ = conn.execute(
                "UPDATE storage_mounts SET status = 'active', last_error = NULL WHERE protocol != 'webdav' AND status = 'offline'",
                [],
            );
        }
    }

    let mounts = {
        let conn = state.read_conn.lock().unwrap();
        MeshDatabase::list_storage_mounts_internal(&conn).unwrap_or_default()
    };

    for mount in mounts {
        if !mount.is_enabled {
            continue;
        }

        // 核心铁律：仅针对局域网 WebDAV 执行后台探活与同网段自愈探测！
        // 百度网盘、阿里云盘等公网 OAuth2 云盘使用公网固定域名，绝不属于局域网 IP，严禁加入后台轮询探测，避免误判离线或触发 API 限流
        if !mount.protocol.eq_ignore_ascii_case("webdav") {
            continue;
        }

        let mount_id = mount.mount_id.clone();
        let mount_name = mount.name.clone();
        let state_clone = state.clone();
        tokio::spawn(async move {
            tracing::info!(
                "[MOUNT_PROBE] Starting background health probe for mount [{}] ({})...",
                mount_name,
                mount.endpoint_url
            );
            let res = test_mount_internal(&mount).await;
            let (mut status, mut err_msg, mut updated_endpoint) = match res {
                Ok(_) => {
                    tracing::info!("[MOUNT_PROBE] Mount [{}] ({}) probe SUCCESS -> active", mount_name, mount.endpoint_url);
                    ("active", None, None)
                }
                Err(e) => {
                    let err_str = e.to_string();
                    let st = if err_str.contains("AuthFailed") || err_str.contains("111") {
                        "auth_expired"
                    } else {
                        "offline"
                    };
                    tracing::warn!("[MOUNT_PROBE] Mount [{}] ({}) probe FAILED -> {} ({})", mount_name, mount.endpoint_url, st, err_str);
                    (st, Some(err_str), None)
                }
            };

            // 若 WebDAV 探测成功且尚未记录物理硬件 MAC 地址，立即通过 ARP 解析并固化记录
            if status == "active" && mount.protocol.eq_ignore_ascii_case("webdav") && mount.server_mac.is_none() {
                if let Ok(u) = url::Url::parse(&mount.endpoint_url) {
                    if let Some(h) = u.host_str() {
                        if let Ok(ipv4) = h.parse::<std::net::Ipv4Addr>() {
                            if let Some(mac) = mesh_core::net::NetworkResolver::resolve_remote_mac(ipv4) {
                                let conn = state_clone.conn.lock().unwrap();
                                let _ = MeshDatabase::update_mount_server_mac(&conn, &mount_id, &mac);
                            }
                        }
                    }
                }
            }

            // 若 WebDAV 处于离线状态，启动同网段智能重寻址探测（支持物理硬件 MAC 地址锁定）
            if status == "offline" && mount.protocol.eq_ignore_ascii_case("webdav") {
                tracing::info!(
                    "[MOUNT_PROBE] WebDAV [{}] ({}) unreachable, attempting automatic subnet IP recovery (expected MAC: {:?})...",
                    mount_name,
                    mount.endpoint_url,
                    mount.server_mac
                );
                let excluded = collect_excluded_probe_ips(&state_clone);
                if let Some((new_url, resolved_mac)) = WebDavProvider::probe_alternate_webdav_ip(
                    &mount_id,
                    &mount.endpoint_url,
                    &mount.root_path,
                    mount.username.as_deref(),
                    mount.password.as_deref(),
                    &mount.bind_interface,
                    mount.server_mac.as_deref(),
                    &excluded,
                ).await {
                    tracing::info!(
                        "[MOUNT_PROBE] WebDAV [{}] successfully recovered to new endpoint: {} (MAC: {:?})",
                        mount_name,
                        new_url,
                        resolved_mac
                    );
                    {
                        let conn = state_clone.conn.lock().unwrap();
                        let _ = MeshDatabase::update_mount_endpoint(&conn, &mount_id, &new_url);
                        if let Some(ref mac) = resolved_mac {
                            let _ = MeshDatabase::update_mount_server_mac(&conn, &mount_id, mac);
                        }
                    }
                    status = "active";
                    err_msg = None;
                    updated_endpoint = Some(new_url);
                }
            }

            {
                let conn = state_clone.conn.lock().unwrap();
                let _ = MeshDatabase::update_mount_status(&conn, &mount_id, status, err_msg.as_deref());
            }

            // 实时向前端广播挂载点最新状态，推动前端圆点秒级变绿/更新错误/同步新 IP
            let _ = state_clone.ws_sender.send(mesh_protocol::ws::WsServerMessage::MountStatusChanged {
                mount_id: mount_id.clone(),
                status: status.to_string(),
                last_error: err_msg.clone(),
                endpoint_url: updated_endpoint,
            });

            // 若连接成功且爬虫就绪：仅当开启索引搜索且存在未完成断点或全新挂载点时才进行爬取，已完成的不重复从头爬
            if status == "active" && mount.allow_index_search {
                if let Some(crawler) = state_clone.mount_crawler.get() {
                    let should_crawl = {
                        let conn = state_clone.read_conn.lock().unwrap();
                        let pending = MeshDatabase::count_pending_crawl_dirs(&conn, &mount_id).unwrap_or(0);
                        let is_new = mount.last_synced_at == 0;
                        pending > 0 || is_new
                    };
                    if should_crawl {
                        crawler.resume_or_start_crawl(&mount_id, &mount.root_path).await;
                    }
                }
            }
        });
    }
}

#[derive(Debug, Deserialize)]
pub struct BrowseMountBody {
    pub path: Option<String>,
    pub cached_only: Option<bool>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

#[derive(Debug, Deserialize)]
pub struct MountFileQuery {
    pub path: String,
}

#[derive(Debug, Deserialize)]
pub struct MountThumbnailQuery {
    pub path: String,
    pub size: Option<u32>,
    pub v: Option<String>,
}

/// 列出所有配置的外部挂载点
pub async fn list_mounts(State(state): State<Arc<DaemonState>>) -> Json<ApiResponse<Vec<StorageMountDto>>> {
    let conn = state.read_conn.lock().unwrap();
    match MeshDatabase::list_storage_mounts(&conn) {
        Ok(mounts) => Json(ApiResponse::ok(mounts)),
        Err(e) => Json(ApiResponse::err(500, format!("Failed to list mounts: {}", e))),
    }
}

/// 创建或更新外部存储挂载点（自动预先测试连接）
pub async fn create_mount(
    State(state): State<Arc<DaemonState>>,
    Json(req): Json<CreateMountRequest>,
) -> Json<ApiResponse<StorageMountDto>> {
    let mount_id = format!("mount_{}", uuid::Uuid::new_v4().simple());
    let bind_iface = req.bind_interface.unwrap_or_else(|| "auto".to_string());
    let root_path = req.root_path.unwrap_or_else(|| "/".to_string());
    let auth_type = req.auth_type.unwrap_or_else(|| "basic".to_string());
    let is_readonly = req.is_readonly.unwrap_or(false);
    let allow_index_search = req.allow_index_search.unwrap_or(true);
    let allow_mcp_read = req
        .allow_mcp_read
        .unwrap_or_else(|| req.protocol.eq_ignore_ascii_case("webdav"));

    // 1. 尝试初始化 WebDavProvider 并测试连通性
    if req.protocol.eq_ignore_ascii_case("webdav") {
        let provider_res = WebDavProvider::new(
            mount_id.clone(),
            req.endpoint_url.clone(),
            root_path.clone(),
            req.username.as_deref(),
            req.password.as_deref(),
            &bind_iface,
        );

        let provider = match provider_res {
            Ok(p) => p,
            Err(e) => {
                return Json(ApiResponse::err(400, format!("Invalid mount configuration: {}", e)));
            }
        };

        if let Err(e) = provider.test_connection().await {
            return Json(ApiResponse::err(
                400,
                format!("WebDAV connection test failed: {}", e),
            ));
        }
    } else if req.protocol.eq_ignore_ascii_case("baidu") {
        let temp_dto = StorageMountDto {
            mount_id: mount_id.clone(),
            name: req.name.clone(),
            protocol: "baidu".to_string(),
            endpoint_url: req.endpoint_url.clone(),
            root_path: root_path.clone(),
            auth_type: "oauth2".to_string(),
            username: req.username.clone(),
            password: None,
            is_readonly,
            is_enabled: true,
            bind_interface: bind_iface.clone(),
            status: "active".to_string(),
            last_error: None,
            last_synced_at: 0,
            created_at: 0,
            updated_at: 0,
            extra_json: req.extra_json.clone(),
            server_mac: None,
            allow_index_search,
            allow_mcp_read,
        };

        let provider = match create_baidu_provider(&temp_dto) {
            Ok(p) => p,
            Err(e) => {
                return Json(ApiResponse::err(400, format!("Invalid BaiduNetdisk configuration: {}", e)));
            }
        };

        if let Err(e) = provider.test_connection().await {
            return Json(ApiResponse::err(
                400,
                format!("BaiduNetdisk connection test failed: {}", e),
            ));
        }
    } else if req.protocol.eq_ignore_ascii_case("aliyun")
        || req.protocol.eq_ignore_ascii_case("aliyundrive")
        || req.protocol.eq_ignore_ascii_case("alipan")
    {
        let temp_dto = StorageMountDto {
            mount_id: mount_id.clone(),
            name: req.name.clone(),
            protocol: "aliyun".to_string(),
            endpoint_url: req.endpoint_url.clone(),
            root_path: root_path.clone(),
            auth_type: "oauth2".to_string(),
            username: req.username.clone(),
            password: None,
            is_readonly,
            is_enabled: true,
            bind_interface: bind_iface.clone(),
            status: "active".to_string(),
            last_error: None,
            last_synced_at: 0,
            created_at: 0,
            updated_at: 0,
            extra_json: req.extra_json.clone(),
            server_mac: None,
            allow_index_search,
            allow_mcp_read,
        };

        let provider = match create_aliyun_provider(&temp_dto) {
            Ok(p) => p,
            Err(e) => {
                return Json(ApiResponse::err(400, format!("Invalid AliyunDrive configuration: {}", e)));
            }
        };

        if let Err(e) = provider.test_connection().await {
            return Json(ApiResponse::err(
                400,
                format!("AliyunDrive connection test failed: {}", e),
            ));
        }
    } else if req.protocol.to_ascii_lowercase() == "smb" {
        return Json(ApiResponse::err(
            400,
            "SMB / Samba 协议驱动将在下一阶段支持，当前阶段请先测试 WebDAV",
        ));
    } else {
        return Json(ApiResponse::err(
            400,
            format!("Protocol '{}' is not supported yet", req.protocol),
        ));
    }

    let server_mac = if req.protocol.eq_ignore_ascii_case("webdav") {
        if let Ok(u) = url::Url::parse(&req.endpoint_url) {
            if let Some(h) = u.host_str() {
                if let Ok(ipv4) = h.parse::<std::net::Ipv4Addr>() {
                    mesh_core::net::NetworkResolver::resolve_remote_mac(ipv4)
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    let dto = StorageMountDto {
        mount_id: mount_id.clone(),
        name: req.name,
        protocol: req.protocol.to_ascii_lowercase(),
        endpoint_url: req.endpoint_url,
        root_path,
        auth_type,
        username: req.username,
        password: req.password,
        is_readonly,
        is_enabled: true,
        bind_interface: bind_iface,
        status: "active".to_string(),
        last_error: None,
        last_synced_at: 0,
        created_at: 0,
        updated_at: 0,
        extra_json: req.extra_json,
        server_mac,
        allow_index_search,
        allow_mcp_read,
    };

    let conn = state.conn.lock().unwrap();
    if let Err(e) = MeshDatabase::upsert_storage_mount(&conn, &dto) {
        return Json(ApiResponse::err(500, format!("Failed to save mount: {}", e)));
    }

    // 返回脱敏后的配置
    let mut resp_dto = dto;
    resp_dto.password = None;
    Json(ApiResponse::ok(resp_dto))
}

/// 测试指定挂载点连接性
pub async fn test_mount(
    State(state): State<Arc<DaemonState>>,
    AxumPath(mount_id): AxumPath<String>,
) -> (StatusCode, Json<ApiResponse<String>>) {
    let mount_opt = {
        let conn = state.read_conn.lock().unwrap();
        MeshDatabase::get_storage_mount(&conn, &mount_id).ok().flatten()
    };

    let mount = match mount_opt {
        Some(m) => m,
        None => return (StatusCode::NOT_FOUND, Json(ApiResponse::err(404, "Mount not found"))),
    };

    match test_mount_internal(&mount).await {
        Ok(_) => {
            {
                let conn = state.conn.lock().unwrap();
                let _ = MeshDatabase::update_mount_status(&conn, &mount_id, "active", None);
            }
            // 若 WebDAV 握手成功且未固化 MAC 地址，即刻解析并保存
            if mount.protocol.eq_ignore_ascii_case("webdav") && mount.server_mac.is_none() {
                if let Ok(u) = url::Url::parse(&mount.endpoint_url) {
                    if let Some(h) = u.host_str() {
                        if let Ok(ipv4) = h.parse::<std::net::Ipv4Addr>() {
                            if let Some(mac) = mesh_core::net::NetworkResolver::resolve_remote_mac(ipv4) {
                                let conn = state.conn.lock().unwrap();
                                let _ = MeshDatabase::update_mount_server_mac(&conn, &mount_id, &mac);
                            }
                        }
                    }
                }
            }

            let _ = state.ws_sender.send(mesh_protocol::ws::WsServerMessage::MountStatusChanged {
                mount_id: mount_id.clone(),
                status: "active".to_string(),
                last_error: None,
                endpoint_url: None,
            });
            if mount.allow_index_search {
                if let Some(crawler) = state.mount_crawler.get() {
                    crawler.resume_or_start_crawl(&mount.mount_id, &mount.root_path).await;
                }
            }
            (StatusCode::OK, Json(ApiResponse::ok("Connection successful".to_string())))
        }
        Err(e) => {
            let err_msg = e.to_string();
            // 若 WebDAV 连接失败，尝试局域网内自动重寻址（带 MAC 地址锁定）
            if mount.protocol.eq_ignore_ascii_case("webdav") {
                let excluded = collect_excluded_probe_ips(&state);
                if let Some((new_url, resolved_mac)) = WebDavProvider::probe_alternate_webdav_ip(
                    &mount_id,
                    &mount.endpoint_url,
                    &mount.root_path,
                    mount.username.as_deref(),
                    mount.password.as_deref(),
                    &mount.bind_interface,
                    mount.server_mac.as_deref(),
                    &excluded,
                ).await {
                    {
                        let conn = state.conn.lock().unwrap();
                        let _ = MeshDatabase::update_mount_endpoint(&conn, &mount_id, &new_url);
                        let _ = MeshDatabase::update_mount_status(&conn, &mount_id, "active", None);
                        if let Some(ref mac) = resolved_mac {
                            let _ = MeshDatabase::update_mount_server_mac(&conn, &mount_id, mac);
                        }
                    }
                    let _ = state.ws_sender.send(mesh_protocol::ws::WsServerMessage::MountStatusChanged {
                        mount_id: mount_id.clone(),
                        status: "active".to_string(),
                        last_error: None,
                        endpoint_url: Some(new_url.clone()),
                    });
                    if mount.allow_index_search {
                        if let Some(crawler) = state.mount_crawler.get() {
                            crawler.resume_or_start_crawl(&mount.mount_id, &mount.root_path).await;
                        }
                    }
                    return (
                        StatusCode::OK,
                        Json(ApiResponse::ok(format!("WebDAV IP已自动校准并连接成功: {}", new_url))),
                    );
                }
            }

            let conn = state.conn.lock().unwrap();
            let status_code = if err_msg.contains("AuthFailed") || err_msg.contains("111") {
                "auth_expired"
            } else {
                "offline"
            };
            let _ = MeshDatabase::update_mount_status(&conn, &mount_id, status_code, Some(&err_msg));
            let _ = state.ws_sender.send(mesh_protocol::ws::WsServerMessage::MountStatusChanged {
                mount_id: mount_id.clone(),
                status: status_code.to_string(),
                last_error: Some(err_msg.clone()),
                endpoint_url: None,
            });
            (StatusCode::BAD_REQUEST, Json(ApiResponse::err(400, format!("Connection failed: {}", err_msg))))
        }
    }
}

/// POST /api/v1/mounts/:id/crawl - 手动触发后台目录树全量递归扫描与索引同步
pub async fn crawl_mount_handler(
    State(state): State<Arc<DaemonState>>,
    AxumPath(mount_id): AxumPath<String>,
) -> (StatusCode, Json<ApiResponse<bool>>) {
    let mount_opt = {
        let conn = state.read_conn.lock().unwrap();
        MeshDatabase::get_storage_mount(&conn, &mount_id).ok().flatten()
    };

    let mount = match mount_opt {
        Some(m) => m,
        None => return (StatusCode::NOT_FOUND, Json(ApiResponse::err(404, "Mount not found"))),
    };

    if !mount.is_enabled {
        return (StatusCode::BAD_REQUEST, Json(ApiResponse::err(400, "Mount is disabled")));
    }
    if !mount.allow_index_search {
        return (StatusCode::BAD_REQUEST, Json(ApiResponse::err(400, "该挂载点未开启索引与搜索")));
    }

    if let Some(crawler) = state.mount_crawler.get() {
        crawler.force_fresh_crawl(&mount.mount_id, &mount.root_path).await;
        (StatusCode::OK, Json(ApiResponse::ok(true)))
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, Json(ApiResponse::err(503, "Crawler worker not initialized")))
    }
}

/// 更新已有网络存储挂载点（修改IP/域名、路径、用户名密码等，并重新验证连通性）
pub async fn update_mount(
    State(state): State<Arc<DaemonState>>,
    AxumPath(mount_id): AxumPath<String>,
    Json(req): Json<UpdateMountRequest>,
) -> Json<ApiResponse<StorageMountDto>> {
    let existing = {
        let conn = state.read_conn.lock().unwrap();
        match MeshDatabase::get_storage_mount(&conn, &mount_id) {
            Ok(Some(m)) => m,
            Ok(None) => return Json(ApiResponse::err(404, "Mount not found")),
            Err(e) => return Json(ApiResponse::err(500, format!("Database query error: {}", e))),
        }
    };

    let name = req.name.unwrap_or(existing.name);
    let endpoint_url = req.endpoint_url.unwrap_or(existing.endpoint_url.clone());
    let root_path = req.root_path.unwrap_or(existing.root_path.clone());
    let auth_type = req.auth_type.unwrap_or(existing.auth_type.clone());
    let username = match req.username {
        Some(u) if !u.trim().is_empty() => Some(u.trim().to_string()),
        Some(_) => None,
        None => existing.username.clone(),
    };
    let password_changed = req.password.as_ref().map(|p| !p.is_empty()).unwrap_or(false);
    let password = match req.password {
        Some(p) if !p.is_empty() => Some(p),
        _ => existing.password.clone(),
    };
    let is_readonly = req.is_readonly.unwrap_or(existing.is_readonly);
    let is_enabled = req.is_enabled.unwrap_or(existing.is_enabled);
    let bind_iface = req.bind_interface.unwrap_or(existing.bind_interface.clone());
    let extra_json = req.extra_json.or(existing.extra_json.clone());
    let allow_index_search = req.allow_index_search.unwrap_or(existing.allow_index_search);
    let allow_mcp_read = req.allow_mcp_read.unwrap_or(existing.allow_mcp_read);

    let connection_changed = endpoint_url != existing.endpoint_url
        || root_path != existing.root_path
        || auth_type != existing.auth_type
        || username != existing.username
        || password_changed
        || bind_iface != existing.bind_interface;

    // 仅当连接参数实际变更时才验证 WebDAV 连通性，避免在设置页切换索引/MCP权限开关时因 NAS 离线而阻塞或失败
    if connection_changed && existing.protocol.eq_ignore_ascii_case("webdav") {
        let provider_res = WebDavProvider::new(
            mount_id.clone(),
            endpoint_url.clone(),
            root_path.clone(),
            username.as_deref(),
            password.as_deref(),
            &bind_iface,
        );

        let provider = match provider_res {
            Ok(p) => p,
            Err(e) => {
                return Json(ApiResponse::err(400, format!("Invalid mount configuration: {}", e)));
            }
        };

        if let Err(e) = provider.test_connection().await {
            return Json(ApiResponse::err(
                400,
                format!("WebDAV connection test failed: {}", e),
            ));
        }
    }

    let server_mac = if connection_changed && existing.protocol.eq_ignore_ascii_case("webdav") {
        if let Ok(u) = url::Url::parse(&endpoint_url) {
            if let Some(h) = u.host_str() {
                if let Ok(ipv4) = h.parse::<std::net::Ipv4Addr>() {
                    mesh_core::net::NetworkResolver::resolve_remote_mac(ipv4).or(existing.server_mac)
                } else {
                    existing.server_mac
                }
            } else {
                existing.server_mac
            }
        } else {
            existing.server_mac
        }
    } else {
        existing.server_mac
    };

    let (next_status, next_last_error) = if connection_changed {
        ("active".to_string(), None)
    } else {
        (existing.status.clone(), existing.last_error.clone())
    };

    let dto = StorageMountDto {
        mount_id: mount_id.clone(),
        name,
        protocol: existing.protocol,
        endpoint_url,
        root_path,
        auth_type,
        username,
        password,
        is_readonly,
        is_enabled,
        bind_interface: bind_iface,
        status: next_status,
        last_error: next_last_error,
        last_synced_at: existing.last_synced_at,
        created_at: existing.created_at,
        updated_at: chrono::Utc::now().timestamp_millis(),
        extra_json,
        server_mac,
        allow_index_search,
        allow_mcp_read,
    };

    {
        let conn = state.conn.lock().unwrap();
        if let Err(e) = MeshDatabase::upsert_storage_mount(&conn, &dto) {
            return Json(ApiResponse::err(500, format!("Failed to update mount: {}", e)));
        }
    }

    if !existing.allow_index_search && dto.allow_index_search && dto.is_enabled && dto.status == "active" {
        if let Some(crawler) = state.mount_crawler.get() {
            crawler.resume_or_start_crawl(&dto.mount_id, &dto.root_path).await;
        }
    }

    let mut resp_dto = dto;
    resp_dto.password = None;
    Json(ApiResponse::ok(resp_dto))
}

/// 删除/卸载挂载点
pub async fn delete_mount(
    State(state): State<Arc<DaemonState>>,
    AxumPath(mount_id): AxumPath<String>,
) -> Json<ApiResponse<bool>> {
    let conn = state.conn.lock().unwrap();
    match MeshDatabase::delete_storage_mount(&conn, &mount_id) {
        Ok(_) => Json(ApiResponse::ok(true)),
        Err(e) => Json(ApiResponse::err(500, format!("Failed to delete mount: {}", e))),
    }
}

/// 浏览挂载点目录（触发差异对比、入库并排队头部 128KB EXIF 嗅探）
pub async fn browse_mount(
    State(state): State<Arc<DaemonState>>,
    AxumPath(mount_id): AxumPath<String>,
    Json(body): Json<BrowseMountBody>,
) -> Json<ApiResponse<MountedBrowseResponse>> {
    let req_path = body.path.unwrap_or_else(|| "/".to_string());
    let norm_path = normalize_mounted_path(&req_path);

    // 若前端仅请求本地快照（秒开场景或静默刷新场景：毫秒级直读本地 SQLite，绝不发起 PROPFIND，绝不重置任务进度）
    if body.cached_only.unwrap_or(false) {
        let (mut files, total) = {
            let conn = state.read_conn.lock().unwrap();
            match MeshDatabase::list_mounted_files_in_dir_paged(
                &conn,
                &mount_id,
                &norm_path,
                body.limit,
                body.offset,
            ) {
                Ok(res) => res,
                Err(e) => {
                    tracing::warn!(
                        "[BROWSE_MOUNT] cached_only list_mounted_files_in_dir_paged failed for mount={} path={}: {}",
                        mount_id,
                        norm_path,
                        e
                    );
                    (Vec::new(), 0)
                }
            }
        };
        if !files.is_empty() {
            let content_conn = state.content_read_conn.lock().unwrap();
            MeshDatabase::enrich_mounted_files_metadata(&content_conn, &mut files);
        }
        let subdirs: Vec<String> = {
            let conn = state.read_conn.lock().unwrap();
            MeshDatabase::list_mounted_subdirectories(&conn, &mount_id, &norm_path).unwrap_or_default()
        };
        let parent_path = if norm_path == "/" {
            None
        } else {
            Some(mesh_core::extract_mounted_parent(&norm_path))
        };
        let offset = body.offset.unwrap_or(0);
        let has_more = offset + files.len() < total;
        return Json(ApiResponse::ok(MountedBrowseResponse {
            mount_id,
            current_path: norm_path,
            parent_path,
            directories: subdirs,
            files,
            total_files: total,
            has_more,
        }));
    }

    let mount = {
        let conn = state.read_conn.lock().unwrap();
        match MeshDatabase::get_storage_mount(&conn, &mount_id) {
            Ok(Some(m)) => m,
            _ => return Json(ApiResponse::err(404, "Mount not found")),
        }
    };

    let provider = match create_storage_provider(&mount) {
        Ok(p) => p,
        Err(e) => return Json(ApiResponse::err(500, format!("Failed to initialize provider: {}", e))),
    };

    // 标记进入前台目录浏览优先级窗口，让后台缩略图与爬虫自动瞬时让步
    let _browse_guard = state.begin_mount_browse();

    // 1. 调用远端存储 browse（增加 20 秒超时保护，防止后台高负载或服务端卡死导致无限挂起）
    let browse_attempt = match tokio::time::timeout(
        std::time::Duration::from_secs(20),
        provider.browse(&norm_path),
    )
    .await
    {
        Ok(res) => res,
        Err(_) => Err(StorageError::Network(
            "WebDAV directory browse timed out (20s)".to_string(),
        )),
    };

    let browse_res = match browse_attempt {
        Ok(res) => res,
        Err(e) => {
            let mut recovered_res = None;
            let should_probe_ip = mount.protocol.eq_ignore_ascii_case("webdav")
                && !matches!(
                    e,
                    StorageError::AuthFailed(_)
                        | StorageError::NotFound(_)
                        | StorageError::PermissionDenied(_)
                )
                && !is_endpoint_tcp_reachable(&mount.endpoint_url).await;

            if should_probe_ip {
                let excluded = collect_excluded_probe_ips(&state);
                if let Some((new_url, resolved_mac)) = WebDavProvider::probe_alternate_webdav_ip(
                    &mount_id,
                    &mount.endpoint_url,
                    &mount.root_path,
                    mount.username.as_deref(),
                    mount.password.as_deref(),
                    &mount.bind_interface,
                    mount.server_mac.as_deref(),
                    &excluded,
                ).await {
                    tracing::info!("[BROWSE_MOUNT] WebDAV IP auto-recovered to {} (MAC: {:?}) during browse", new_url, resolved_mac);
                    {
                        let conn = state.conn.lock().unwrap();
                        let _ = MeshDatabase::update_mount_endpoint(&conn, &mount_id, &new_url);
                        let _ = MeshDatabase::update_mount_status(&conn, &mount_id, "active", None);
                        if let Some(ref mac) = resolved_mac {
                            let _ = MeshDatabase::update_mount_server_mac(&conn, &mount_id, mac);
                        }
                    }
                    let _ = state.ws_sender.send(mesh_protocol::ws::WsServerMessage::MountStatusChanged {
                        mount_id: mount_id.clone(),
                        status: "active".to_string(),
                        last_error: None,
                        endpoint_url: Some(new_url.clone()),
                    });
                    let mut updated_mount = mount.clone();
                    updated_mount.endpoint_url = new_url;
                    if let Ok(new_provider) = create_storage_provider(&updated_mount) {
                        if let Ok(Ok(res)) = tokio::time::timeout(
                            std::time::Duration::from_secs(20),
                            new_provider.browse(&norm_path),
                        )
                        .await
                        {
                            recovered_res = Some(res);
                        }
                    }
                }
            }

            if let Some(res) = recovered_res {
                res
            } else {
                let err_str = e.to_string();
                let status = if err_str.contains("AuthFailed") || err_str.contains("111") {
                    "auth_expired"
                } else {
                    "error"
                };
                let conn = state.conn.lock().unwrap();
                let _ = MeshDatabase::update_mount_status(&conn, &mount_id, status, Some(&err_str));
                return Json(ApiResponse::err(500, format!("Browse failed: {}", err_str)));
            }
        }
    };

    // 查询当前目录下已有的缩略图/海报记录，避免重新列举目录时被抹除
    let existing_thumbnails: std::collections::HashMap<String, String> = {
        let conn = state.read_conn.lock().unwrap();
        let stmt = conn
            .prepare(
                "SELECT relative_path, thumbnail_file FROM mounted_files WHERE mount_id = ?1 AND parent_dir = ?2 AND thumbnail_file IS NOT NULL",
            )
            .ok();
        let mut map = std::collections::HashMap::new();
        if let Some(mut s) = stmt {
            if let Ok(rows) = s.query_map(params![mount_id, norm_path], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            }) {
                for r in rows.flatten() {
                    map.insert(r.0, r.1);
                }
            }
        }
        map
    };

    // 2. 将远端条目映射为 MountedFileDto
    let mut files_to_upsert: Vec<MountedFileDto> = Vec::new();
    let mut media_to_sniff: Vec<(String, String, String, u64)> = Vec::new(); // (relative_path, virtual_hash, mime_type, size)
    let mut subdirectories: Vec<String> = Vec::new();

    for entry in browse_res.entries {
        if entry.is_dir {
            subdirectories.push(entry.name.clone());
        }

        let etag_str = entry.etag.clone().unwrap_or_else(|| entry.modified_at.to_string());
        let vhash = compute_virtual_hash(&mount_id, &entry.path, &etag_str, entry.size);

        if !entry.is_dir && (entry.mime_type.starts_with("image/") || entry.mime_type.starts_with("video/")) {
            media_to_sniff.push((entry.path.clone(), vhash.clone(), entry.mime_type.clone(), entry.size));
        }

        let thumb_cached = existing_thumbnails.get(&entry.path).cloned().or_else(|| {
            let poster_name = format!("{}_poster.webp", vhash);
            if state.thumbnails.has_thumbnail(&poster_name) {
                Some(poster_name)
            } else if state.thumbnails.has_thumbnail(&vhash) {
                Some(format!("{}.webp", vhash))
            } else {
                None
            }
        });

        files_to_upsert.push(MountedFileDto {
            mount_id: mount_id.clone(),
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

    // 3. 批量持久化到 SQLite（严格使用原子事务，避免读连接发生中间态脏读导致前端列表闪烁）
    {
        let conn = state.conn.lock().unwrap();
        let _ = conn.execute_batch("BEGIN IMMEDIATE;");
        let _ = conn.execute(
            "DELETE FROM mounted_files WHERE mount_id = ?1 AND parent_dir = ?2",
            params![mount_id, norm_path],
        );
        let _ = MeshDatabase::batch_upsert_mounted_files(&conn, &files_to_upsert);
        let _ = conn.execute_batch("COMMIT;");
        let _ = MeshDatabase::update_mount_synced(&conn, &mount_id, chrono::Utc::now().timestamp_millis());
        let _ = MeshDatabase::update_mount_status(&conn, &mount_id, "active", None);
    }

    // 4. 异步并发嗅探 EXIF/GPS 并生成缩略图（首屏前 4 张图片全量生成 1024 高清图，其余走快速 128KB 嗅探）
    let items_to_process: Vec<(String, String, String, u64, bool)> = {
        let conn = state.content_read_conn.lock().unwrap();
        let mut front_candidates = 0usize;

        media_to_sniff
            .into_iter()
            .filter_map(|(rel_path, vhash, mime, size)| {
                let is_image = mime.starts_with("image/");
                let mut is_front = false;
                if is_image && front_candidates < 4 {
                    front_candidates += 1;
                    is_front = true;
                }

                let has_thumb = state.thumbnails.has_thumbnail(&vhash);
                let has_hd = if is_front {
                    state.thumbnails.has_hd_thumbnail(&vhash)
                } else {
                    false
                };

                let needs_process = if mime.starts_with("video/") {
                    !has_thumb
                } else {
                    let has_meta: bool = conn
                        .query_row(
                            "SELECT 1 FROM photo_metadata WHERE file_hash = ?1",
                            params![vhash],
                            |_| Ok(true),
                        )
                        .unwrap_or(false);
                    !has_meta || !has_thumb || (is_front && !has_hd)
                };

                if needs_process {
                    Some((rel_path, vhash, mime, size, is_front && !has_hd))
                } else {
                    None
                }
            })
            .collect()
    };

    // 4. 将未处理的照片打包为作业，推入全局唯一的常驻多 Worker 单队列（多 Worker 共享单队列，进度严格单调递增）
    if !items_to_process.is_empty() {
        let jobs: Vec<crate::mount_worker::MountSniffJob> = items_to_process
            .into_iter()
            .map(|(rel_path, vhash, mime, size, is_front)| crate::mount_worker::MountSniffJob {
                mount_id: mount_id.clone(),
                relative_path: rel_path,
                virtual_hash: vhash,
                mime_type: mime,
                file_size: size,
                is_front_batch: is_front,
            })
            .collect();

        if let Some(worker) = state.mount_worker.get() {
            worker.enqueue_jobs(jobs).await;
        }
    }

    // 5. 从数据库获取最新带 GPS 状态与缩略图的文件列表（支持分页，首屏快速呈现）
    let (mut final_files, total) = {
        let conn = state.read_conn.lock().unwrap();
        match MeshDatabase::list_mounted_files_in_dir_paged(
            &conn,
            &mount_id,
            &norm_path,
            body.limit,
            body.offset,
        ) {
            Ok(res) => res,
            Err(e) => {
                tracing::warn!(
                    "[BROWSE_MOUNT] list_mounted_files_in_dir_paged failed for mount={} path={}: {}",
                    mount_id,
                    norm_path,
                    e
                );
                (Vec::new(), 0)
            }
        }
    };
    if !final_files.is_empty() {
        let content_conn = state.content_read_conn.lock().unwrap();
        MeshDatabase::enrich_mounted_files_metadata(&content_conn, &mut final_files);
    }
    let offset = body.offset.unwrap_or(0);
    let has_more = offset + final_files.len() < total;

    Json(ApiResponse::ok(MountedBrowseResponse {
        mount_id,
        current_path: norm_path,
        parent_path: browse_res.parent_path,
        directories: subdirectories,
        files: final_files,
        total_files: total,
        has_more,
    }))
}

/// 获取指定挂载目录下所有照片的 GPS 空间点阵（供地图视图全量展示，不受分页限制）
pub async fn get_mount_geo_footprints(
    State(state): State<Arc<DaemonState>>,
    AxumPath(mount_id): AxumPath<String>,
    Json(body): Json<GeoFootprintsRequest>,
) -> Json<ApiResponse<Vec<PhotoGeoPointDto>>> {
    let mut files = {
        let conn = state.read_conn.lock().unwrap();
        match MeshDatabase::list_mounted_files_in_dir(&conn, &mount_id, &body.directory) {
            Ok(f) => f,
            Err(e) => return Json(ApiResponse::err(500, format!("Failed to query mount geo footprints: {}", e))),
        }
    };
    {
        let content_conn = state.content_read_conn.lock().unwrap();
        MeshDatabase::enrich_mounted_files_metadata(&content_conn, &mut files);
    }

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
    Json(ApiResponse::ok(points.into_iter().map(|(_, _, p)| p).collect()))
}

/// 获取远程文件的缩略图（若无本地缓存则按需下载并生成 WebP）
pub async fn get_mount_thumbnail(
    State(state): State<Arc<DaemonState>>,
    AxumPath(mount_id): AxumPath<String>,
    Query(query): Query<MountThumbnailQuery>,
) -> Response {
    let norm_path = normalize_mounted_path(&query.path);

    // 1. 查询该文件的虚拟 Hash 与当前缩略图状态
    let mut mounted_file = {
        let conn = state.read_conn.lock().unwrap();
        match MeshDatabase::get_mounted_file(&conn, &mount_id, &norm_path) {
            Ok(Some(f)) => f,
            _ => return StatusCode::NOT_FOUND.into_response(),
        }
    };
    {
        let content_conn = state.content_read_conn.lock().unwrap();
        MeshDatabase::enrich_mounted_files_metadata(&content_conn, std::slice::from_mut(&mut mounted_file));
    }

    let thumb_dir = state.thumbnails.get_thumb_dir();
    let is_hd = query.size.unwrap_or(256) >= 512;

    // A. 若请求 1024x1024 高清缩略图且是图片文件
    if is_hd && mounted_file.mime_type.starts_with("image/") {
        let hd_path = state.thumbnails.get_hd_thumbnail_path(&mounted_file.virtual_hash);
        if hd_path.exists() {
            if let Ok(file) = tokio::fs::File::open(&hd_path).await {
                let mtime = match tokio::fs::metadata(&hd_path).await {
                    Ok(meta) => meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map(|d| d.as_secs())
                        .unwrap_or(0),
                    Err(_) => 0,
                };
                let etag = format!("\"thumb-hd-{}-{}\"", mounted_file.virtual_hash, mtime);

                let stream = ReaderStream::new(file);
                let body = Body::from_stream(stream);
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "image/webp")
                    .header(header::CACHE_CONTROL, "public, max-age=604800, immutable")
                    .header(header::ETAG, etag)
                    .body(body)
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            }
        }

        // 高清缩略图尚不存在：从 WebDAV 获取原图生成 1024x1024 高清 WebP
        let mount_opt = {
            let conn = state.read_conn.lock().unwrap();
            MeshDatabase::get_storage_mount(&conn, &mount_id).ok().flatten()
        };

        if let Some(mount) = mount_opt {
            if let Ok(provider) = WebDavProvider::new(
                mount.mount_id.clone(),
                mount.endpoint_url,
                mount.root_path,
                mount.username.as_deref(),
                mount.password.as_deref(),
                &mount.bind_interface,
            ) {
                if mounted_file.file_size <= 200 * 1024 * 1024 && mounted_file.file_size > 0 {
                    if let Ok(image_bytes) = provider.read_range(&norm_path, 0, mounted_file.file_size as usize).await {
                        let tg = state.thumbnails.clone();
                        let vhash = mounted_file.virtual_hash.clone();
                        let orient: Option<u16> = {
                            let conn = state.content_read_conn.lock().unwrap();
                            conn.query_row(
                                "SELECT orientation FROM photo_metadata WHERE file_hash = ?1",
                                params![vhash],
                                |r| r.get(0),
                            ).ok()
                        };

                        let res = tokio::task::spawn_blocking(move || {
                            tg.generate_hd_thumbnail_from_bytes(&image_bytes, &vhash, orient)
                        })
                        .await;

                        if let Ok(Ok(hd_filename)) = res {
                            let out_path = thumb_dir.join(&hd_filename);
                            if let Ok(file) = tokio::fs::File::open(&out_path).await {
                                let stream = ReaderStream::new(file);
                                let body = Body::from_stream(stream);
                                return Response::builder()
                                    .status(StatusCode::OK)
                                    .header(header::CONTENT_TYPE, "image/webp")
                                    .header(header::CACHE_CONTROL, "public, max-age=604800, immutable")
                                    .body(body)
                                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
                            }
                        }
                    }
                }
            }
        }
    }

    let preferred_name = mounted_file
        .thumbnail_file
        .clone()
        .unwrap_or_else(|| format!("{}.webp", mounted_file.virtual_hash));
    let thumb_filename = preferred_name.clone();
    let mut thumb_path = thumb_dir.join(&preferred_name);
    if !thumb_path.exists() {
        let fallback_path = thumb_dir.join(format!("{}.webp", mounted_file.virtual_hash));
        if fallback_path.exists() {
            thumb_path = fallback_path;
        }
    }

    // 2. 如果磁盘上已有缩略图文件，秒级流式直出
    if thumb_path.exists() {
        if let Ok(file) = tokio::fs::File::open(&thumb_path).await {
            let mtime = match tokio::fs::metadata(&thumb_path).await {
                Ok(meta) => meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0),
                Err(_) => 0,
            };
            let etag = format!("\"thumb-{}-{}\"", mounted_file.virtual_hash, mtime);

            let stream = ReaderStream::new(file);
            let body = Body::from_stream(stream);
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "image/webp")
                .header(header::CACHE_CONTROL, "public, max-age=86400, must-revalidate")
                .header(header::ETAG, etag)
                .body(body)
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
        }
    }

    // 3. 磁盘尚无缩略图：从 WebDAV 按需拉取并生成
    let mount = {
        let conn = state.read_conn.lock().unwrap();
        match MeshDatabase::get_storage_mount(&conn, &mount_id) {
            Ok(Some(m)) => m,
            _ => return StatusCode::NOT_FOUND.into_response(),
        }
    };

    let provider = match WebDavProvider::new(
        mount.mount_id.clone(),
        mount.endpoint_url,
        mount.root_path,
        mount.username.as_deref(),
        mount.password.as_deref(),
        &mount.bind_interface,
    ) {
        Ok(p) => p,
        Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    };

    // A. 视频文件：通过 FFmpeg / MPV 远程 HTTP Range 抓取首关键帧
    if mounted_file.mime_type.starts_with("video/") {
        let video_url = provider.build_full_url(&norm_path);
        let auth_header = provider.auth_header().map(|s| s.to_string());
        let thumb_clone = thumb_path.clone();
        let ok = tokio::task::spawn_blocking(move || {
            crate::mount_worker::run_remote_ffmpeg_thumbnail(&video_url, auth_header.as_deref(), &thumb_clone)
        })
        .await
        .unwrap_or(false);

        if !ok {
            let offset = if mounted_file.file_size > 30 * 1024 * 1024 {
                10 * 1024 * 1024 // 避开前 10MB 广告与片头黑场
            } else {
                0
            };
            if let Ok(slice_bytes) = provider.read_range(&norm_path, offset, 3 * 1024 * 1024).await {
                let temp_file = std::env::temp_dir().join(format!("lanmesh_temp_{}.mp4", mounted_file.virtual_hash));
                if tokio::fs::write(&temp_file, &slice_bytes).await.is_ok() {
                    let thumbnails = state.thumbnails.clone();
                    let temp_clone = temp_file.clone();
                    let out_clone = thumb_path.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        thumbnails.generate_video_thumbnail(&temp_clone, &out_clone)
                    }).await;
                    let _ = tokio::fs::remove_file(&temp_file).await;
                }
            }
        }

        if thumb_path.exists() {
            {
                let conn = state.conn.lock().unwrap();
                let _ = MeshDatabase::update_mounted_file_thumbnail(&conn, &mount_id, &norm_path, &thumb_filename);
            }
            if let Ok(file) = tokio::fs::File::open(&thumb_path).await {
                let stream = ReaderStream::new(file);
                let body = Body::from_stream(stream);
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "image/webp")
                    .header(header::CACHE_CONTROL, "public, max-age=86400")
                    .body(body)
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            }
        }
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }

    // B. 普通图片与相机大图：优先在 512KB 头部中嗅探相机/手机内嵌 IFD1 微缩图（毫秒级，0 流量）
    let head_len = (mounted_file.file_size as usize).min(524_288);
    if let Ok(head_bytes) = provider.read_range(&norm_path, 0, head_len).await {
        if let Some(embedded_jpeg) = mesh_core::photo::extract_embedded_jpeg_thumbnail(&head_bytes) {
            if let Ok(saved_name) = mesh_core::music::save_cover_as_thumbnail(
                &embedded_jpeg,
                &mounted_file.virtual_hash,
                &thumb_dir,
            ) {
                {
                    let conn = state.conn.lock().unwrap();
                    let _ = MeshDatabase::update_mounted_file_thumbnail(&conn, &mount_id, &norm_path, &saved_name);
                }
                if let Ok(file) = tokio::fs::File::open(thumb_dir.join(&saved_name)).await {
                    let stream = ReaderStream::new(file);
                    let body = Body::from_stream(stream);
                    return Response::builder()
                        .status(StatusCode::OK)
                        .header(header::CONTENT_TYPE, "image/webp")
                        .header(header::CACHE_CONTROL, "public, max-age=86400")
                        .body(body)
                        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
                }
            }
        }
    }

    // 若无内嵌微缩图且文件在 200MB 内，拉取全量转 WebP 存盘（支持手机 64MB/108MB 与单反 RAW）
    if mounted_file.file_size <= 200 * 1024 * 1024 && mounted_file.file_size > 0 {
        let image_bytes = match provider.read_range(&norm_path, 0, mounted_file.file_size as usize).await {
            Ok(b) => b,
            Err(_) => return StatusCode::BAD_GATEWAY.into_response(),
        };

        // 转 WebP 存盘
        if let Ok(saved_name) = mesh_core::music::save_cover_as_thumbnail(
            &image_bytes,
            &mounted_file.virtual_hash,
            &thumb_dir,
        ) {
            {
                let conn = state.conn.lock().unwrap();
                let _ = MeshDatabase::update_mounted_file_thumbnail(&conn, &mount_id, &norm_path, &saved_name);
            }

            if let Ok(file) = tokio::fs::File::open(&thumb_path).await {
                let stream = ReaderStream::new(file);
                let body = Body::from_stream(stream);
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "image/webp")
                    .header(header::CACHE_CONTROL, "public, max-age=86400")
                    .body(body)
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            }
        }
    }

    StatusCode::INTERNAL_SERVER_ERROR.into_response()
}

/// 流式直连读取远程文件（支持 Range 断点续传、音视频流播与下载）
pub async fn get_mount_raw_file(
    State(state): State<Arc<DaemonState>>,
    AxumPath(mount_id): AxumPath<String>,
    Query(query): Query<MountFileQuery>,
    headers: HeaderMap,
) -> Response {
    let norm_path = normalize_mounted_path(&query.path);

    let mount = {
        let conn = state.read_conn.lock().unwrap();
        match MeshDatabase::get_storage_mount(&conn, &mount_id) {
            Ok(Some(m)) => m,
            _ => return StatusCode::NOT_FOUND.into_response(),
        }
    };

    let range_header = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok());

    let (async_reader, status, remote_headers) = if mount.protocol == "webdav" {
        let provider = match WebDavProvider::new(
            mount.mount_id.clone(),
            mount.endpoint_url,
            mount.root_path,
            mount.username.as_deref(),
            mount.password.as_deref(),
            &mount.bind_interface,
        ) {
            Ok(p) => p,
            Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        };

        match provider.open_stream_with_range(&norm_path, range_header).await {
            Ok(res) => res,
            Err(e) => {
                tracing::warn!("Failed to stream WebDAV file [{}] from mount [{}]: {:?}", norm_path, mount_id, e);
                return StatusCode::BAD_GATEWAY.into_response();
            }
        }
    } else if mount.protocol == "baidu" {
        let provider = match create_baidu_provider(&mount) {
            Ok(p) => p,
            Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        };

        match provider.open_stream_with_range(&norm_path, range_header).await {
            Ok(res) => res,
            Err(e) => {
                tracing::warn!("Failed to stream Baidu file [{}] from mount [{}]: {:?}", norm_path, mount_id, e);
                return StatusCode::BAD_GATEWAY.into_response();
            }
        }
    } else if mount.protocol == "aliyun" || mount.protocol == "aliyundrive" || mount.protocol == "alipan" {
        let provider = match create_aliyun_provider(&mount) {
            Ok(p) => p,
            Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        };

        match provider.open_stream_with_range(&norm_path, range_header).await {
            Ok(res) => res,
            Err(e) => {
                tracing::warn!("Failed to stream Aliyun file [{}] from mount [{}]: {:?}", norm_path, mount_id, e);
                return StatusCode::BAD_GATEWAY.into_response();
            }
        }
    } else {
        return StatusCode::BAD_REQUEST.into_response();
    };

    let stream = ReaderStream::new(async_reader);
    let mime = mime_guess::from_path(&norm_path)
        .first_or_octet_stream()
        .to_string();

    let file_name = std::path::Path::new(&norm_path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let safe_ascii_name: String = file_name
        .chars()
        .map(|c| if c.is_ascii_graphic() && c != '"' && c != '\\' { c } else { '_' })
        .collect();
    let disposition = format!("inline; filename=\"{}\"", safe_ascii_name);

    let mut builder = Response::builder()
        .status(if status.as_u16() == 206 {
            StatusCode::PARTIAL_CONTENT
        } else {
            StatusCode::OK
        })
        .header(header::CONTENT_TYPE, mime)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_DISPOSITION, disposition)
        .header(header::CACHE_CONTROL, "public, max-age=604800, immutable");

    if let Some(content_range) = remote_headers.get(header::CONTENT_RANGE) {
        builder = builder.header(header::CONTENT_RANGE, content_range);
    }
    if let Some(content_length) = remote_headers.get(header::CONTENT_LENGTH) {
        builder = builder.header(header::CONTENT_LENGTH, content_length);
    }

    builder
        .body(Body::from_stream(stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// 写入或覆盖远程挂载存储中的原始文件（供图片编辑器等插件在可写挂载点上保存/另存副本）
pub async fn put_mount_raw_file(
    State(state): State<Arc<DaemonState>>,
    AxumPath(mount_id): AxumPath<String>,
    Query(query): Query<MountFileQuery>,
    body: axum::body::Bytes,
) -> Response {
    let norm_path = normalize_mounted_path(&query.path);
    if norm_path == "/" {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<bool>::err(400, "Invalid target file path")),
        )
            .into_response();
    }

    let mount = {
        let conn = state.read_conn.lock().unwrap();
        match MeshDatabase::get_storage_mount(&conn, &mount_id) {
            Ok(Some(m)) => m,
            _ => {
                return (
                    StatusCode::NOT_FOUND,
                    Json(ApiResponse::<bool>::err(404, "Mount not found")),
                )
                    .into_response()
            }
        }
    };

    if mount.is_readonly {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<bool>::err(403, "Mount is read-only")),
        )
            .into_response();
    }

    let provider = match create_storage_provider(&mount) {
        Ok(p) => p,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<bool>::err(
                    500,
                    format!("Failed to initialize provider: {}", e),
                )),
            )
                .into_response()
        }
    };

    let bytes_len = body.len() as u64;
    let cursor = std::io::Cursor::new(body.to_vec());
    if let Err(e) = provider.write_file(&norm_path, Box::new(cursor)).await {
        tracing::warn!(
            "[PUT_MOUNT_RAW] Failed to write [{}] to mount [{}]: {:?}",
            norm_path,
            mount_id,
            e
        );
        return (
            StatusCode::BAD_GATEWAY,
            Json(ApiResponse::<bool>::err(
                502,
                format!("Failed to write file to mount: {}", e),
            )),
        )
            .into_response();
    }

    // 清理旧缩略图缓存并刷新本地目录快照时间戳，使下次浏览自动更新缩略图
    let old_file = {
        let conn = state.read_conn.lock().unwrap();
        MeshDatabase::get_mounted_file(&conn, &mount_id, &norm_path)
            .ok()
            .flatten()
    };
    if let Some(ref f) = old_file {
        let thumb_dir = state.thumbnails.get_thumb_dir();
        let _ = std::fs::remove_file(thumb_dir.join(format!("{}.webp", f.virtual_hash)));
        let _ = std::fs::remove_file(thumb_dir.join(format!("{}_hd.webp", f.virtual_hash)));
        if let Ok(conn) = state.conn.lock() {
            let now_sec = chrono::Utc::now().timestamp();
            let _ = conn.execute(
                "UPDATE mounted_files SET file_size = ?1, modified_at = ?2, thumbnail_file = NULL WHERE mount_id = ?3 AND relative_path = ?4",
                params![bytes_len as i64, now_sec, mount_id, norm_path],
            );
        }
    }

    Json(ApiResponse::ok(true)).into_response()
}

/// 在未保存前，即时探测远端存储目录树（供前端 TreeSelect 懒加载选择根目录）
pub async fn explore_remote(
    Json(req): Json<ExploreRemoteRequest>,
) -> Json<ApiResponse<ExploreRemoteResponse>> {
    let req_path = req.path.unwrap_or_else(|| "/".to_string());
    let norm_path = normalize_mounted_path(&req_path);
    let bind_iface = req.bind_interface.unwrap_or_else(|| "auto".to_string());

    if req.protocol.to_ascii_lowercase() == "webdav" {
        let provider = match WebDavProvider::new(
            "temp_explore".to_string(),
            req.endpoint_url,
            "/".to_string(),
            req.username.as_deref(),
            req.password.as_deref(),
            &bind_iface,
        ) {
            Ok(p) => p,
            Err(e) => return Json(ApiResponse::err(400, format!("Invalid configuration: {}", e))),
        };

        match provider.browse(&norm_path).await {
            Ok(res) => {
                let directories = res.entries.into_iter().filter(|e| e.is_dir).map(|e| e.name).collect();
                Json(ApiResponse::ok(ExploreRemoteResponse {
                    current_path: norm_path,
                    directories,
                }))
            }
            Err(e) => Json(ApiResponse::err(400, format!("Failed to explore directory: {}", e))),
        }
    } else if req.protocol.to_ascii_lowercase() == "smb" {
        Json(ApiResponse::err(400, "SMB 协议驱动将在下一阶段支持，当前阶段请先测试 WebDAV"))
    } else {
        Json(ApiResponse::err(400, "Unsupported protocol"))
    }
}

// ==========================================
// 阿里云盘 OAuth2 认证与重登 Handler
// ==========================================

/// 启动阿里云盘认证（支持 device_code 扫码模式 与 web_oauth 网页模式）
pub async fn aliyun_auth_start(
    Json(req): Json<AliyunAuthStartRequest>,
) -> Json<ApiResponse<AliyunAuthStartResponse>> {
    let session_id = format!("aliss_{}", uuid::Uuid::new_v4().simple());
    let client_id = req.client_id.unwrap_or_default().trim().to_string();
    let client_secret = req.client_secret.unwrap_or_default().trim().to_string();
    let mode = req.mode.to_ascii_lowercase();

    let client = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap_or_default();

    if mode == "device_code" || mode == "qrcode" {
        // 请求官方原生二维码 sid 与 qrCodeUrl
        match AliyunPanProvider::start_qrcode(
            &client,
            &client_id,
            &client_secret,
            "",
        )
        .await
        {
            Ok(qr_resp) => {
                let session = AliyunAuthSession {
                    session_id: session_id.clone(),
                    mode: mode.clone(),
                    client_id: client_id.clone(),
                    client_secret,
                    sid: qr_resp.sid.clone(),
                    status: "pending".to_string(),
                    message: None,
                    tokens: None,
                    user_info: None,
                    created_at: std::time::Instant::now(),
                };
                get_aliyun_sessions().lock().unwrap().insert(session_id.clone(), session);

                Json(ApiResponse::ok(AliyunAuthStartResponse {
                    session_id,
                    mode,
                    sid: qr_resp.sid,
                    qrcode_url: qr_resp.qr_code_url,
                    authorize_url: None,
                    interval: 3,
                    expires_in: 300,
                }))
            }
            Err(e) => Json(ApiResponse::err(400, format!("Failed to initiate Aliyun qrcode: {}", e))),
        }
    } else {
        // 网页授权模式
        let redirect_uri = req
            .redirect_uri
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "https://alist.nn.ci/tool/aliyundrive/callback".to_string());

        let encoded_client_id: String = url::form_urlencoded::byte_serialize(client_id.as_bytes()).collect();
        let encoded_redirect_uri: String = url::form_urlencoded::byte_serialize(redirect_uri.as_bytes()).collect();

        let auth_url = format!(
            "{}?client_id={}&redirect_uri={}&scope=user:base,file:all:read,file:all:write&response_type=code&state={}",
            mesh_core::ALIYUN_OAUTH_AUTHORIZE_URL,
            encoded_client_id,
            encoded_redirect_uri,
            session_id
        );

        let session = AliyunAuthSession {
            session_id: session_id.clone(),
            mode: "web_oauth".to_string(),
            client_id,
            client_secret,
            sid: None,
            status: "pending".to_string(),
            message: None,
            tokens: None,
            user_info: None,
            created_at: std::time::Instant::now(),
        };
        get_aliyun_sessions().lock().unwrap().insert(session_id.clone(), session);

        Json(ApiResponse::ok(AliyunAuthStartResponse {
            session_id,
            mode: "web_oauth".to_string(),
            sid: None,
            qrcode_url: None,
            authorize_url: Some(auth_url),
            interval: 3,
            expires_in: 1800,
        }))
    }
}

/// 轮询或检查阿里云盘授权状态
pub async fn aliyun_auth_status(
    Json(req): Json<AliyunAuthStatusRequest>,
) -> Json<ApiResponse<AliyunAuthStatusResponse>> {
    let mut session = {
        let guard = get_aliyun_sessions().lock().unwrap();
        match guard.get(&req.session_id) {
            Some(s) => s.clone(),
            None => return Json(ApiResponse::err(404, "Aliyun auth session not found or expired")),
        }
    };

    if session.status == "success" {
        return Json(ApiResponse::ok(AliyunAuthStatusResponse {
            status: "success".to_string(),
            message: None,
            tokens: session.tokens.clone(),
            user_info: session.user_info.clone(),
        }));
    }

    if session.created_at.elapsed() > std::time::Duration::from_secs(300) {
        session.status = "expired".to_string();
        session.message = Some("Session expired".to_string());
        get_aliyun_sessions().lock().unwrap().insert(req.session_id.clone(), session.clone());
        return Json(ApiResponse::ok(AliyunAuthStatusResponse {
            status: "expired".to_string(),
            message: Some("二维码已过期，请刷新".to_string()),
            tokens: None,
            user_info: None,
        }));
    }

    if session.mode == "device_code" || session.mode == "qrcode" {
        if let Some(sid) = &session.sid {
            let client = reqwest::Client::builder()
                .no_proxy()
                .connect_timeout(std::time::Duration::from_secs(8))
                .build()
                .unwrap_or_default();

            match AliyunPanProvider::poll_qrcode_status(&client, sid).await {
                Ok(status_resp) => {
                    let st = status_resp.status.as_deref().unwrap_or("pending");
                    match st {
                        "scan_wait_confirm" | "ScanSuccess" => {
                            session.status = "scan_wait_confirm".to_string();
                            get_aliyun_sessions().lock().unwrap().insert(req.session_id.clone(), session.clone());
                            return Json(ApiResponse::ok(AliyunAuthStatusResponse {
                                status: "scan_wait_confirm".to_string(),
                                message: Some("已扫码，请在手机端点击确认".to_string()),
                                tokens: None,
                                user_info: None,
                            }));
                        }
                        "success" | "LoginSuccess" => {
                            if let Some(tokens) = status_resp.tokens {
                                let user_info = status_resp.user_info.clone();

                                session.status = "success".to_string();
                                session.tokens = Some(tokens.clone());
                                session.user_info = user_info.clone();
                                get_aliyun_sessions().lock().unwrap().insert(req.session_id.clone(), session.clone());

                                return Json(ApiResponse::ok(AliyunAuthStatusResponse {
                                    status: "success".to_string(),
                                    message: None,
                                    tokens: Some(tokens),
                                    user_info,
                                }));
                            }
                        }
                        "expired" | "Expired" => {
                            session.status = "expired".to_string();
                            get_aliyun_sessions().lock().unwrap().insert(req.session_id.clone(), session);
                            return Json(ApiResponse::ok(AliyunAuthStatusResponse {
                                status: "expired".to_string(),
                                message: Some("二维码已过期，请刷新".to_string()),
                                tokens: None,
                                user_info: None,
                            }));
                        }
                        "error" => {
                            session.status = "error".to_string();
                            let msg = status_resp.message.unwrap_or_else(|| "扫码已取消".into());
                            session.message = Some(msg.clone());
                            get_aliyun_sessions().lock().unwrap().insert(req.session_id.clone(), session);
                            return Json(ApiResponse::ok(AliyunAuthStatusResponse {
                                status: "error".to_string(),
                                message: Some(msg),
                                tokens: None,
                                user_info: None,
                            }));
                        }
                        _ => {}
                    }
                }
                Err(e) => {
                    tracing::warn!("Failed to poll aliyun qrcode status: {}", e);
                }
            }
        }
    }

    Json(ApiResponse::ok(AliyunAuthStatusResponse {
        status: session.status,
        message: session.message,
        tokens: None,
        user_info: None,
    }))
}

/// 提交网页授权 Code 换取 Token
pub async fn aliyun_auth_code(
    Json(req): Json<AliyunAuthCodeRequest>,
) -> Json<ApiResponse<AliyunAuthStatusResponse>> {
    let session = {
        let guard = get_aliyun_sessions().lock().unwrap();
        guard.get(&req.session_id).cloned()
    };

    let client_id = req
        .client_id
        .or_else(|| session.as_ref().map(|s| s.client_id.clone()))
        .unwrap_or_default();
    let client_secret = req
        .client_secret
        .or_else(|| session.as_ref().map(|s| s.client_secret.clone()))
        .unwrap_or_default();

    let client = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap_or_default();

    match AliyunPanProvider::exchange_code_for_token(
        &client,
        &client_id,
        &client_secret,
        &req.code,
    )
    .await
    {
        Ok(tokens) => {
            let user_info = AliyunPanProvider::fetch_user_drive_info(
                &client,
                &tokens.access_token,
            )
            .await
            .ok();

            if let Some(mut sess) = session {
                sess.status = "success".to_string();
                sess.tokens = Some(tokens.clone());
                sess.user_info = user_info.clone();
                get_aliyun_sessions().lock().unwrap().insert(req.session_id, sess);
            }

            Json(ApiResponse::ok(AliyunAuthStatusResponse {
                status: "success".to_string(),
                message: None,
                tokens: Some(tokens),
                user_info,
            }))
        }
        Err(e) => Json(ApiResponse::err(400, format!("Failed to exchange authorization code: {}", e))),
    }
}

/// 针对失效挂载点重新授权更新 (阿里云盘)
pub async fn aliyun_reauth(
    State(state): State<Arc<DaemonState>>,
    Json(req): Json<AliyunReauthRequest>,
) -> Json<ApiResponse<StorageMountDto>> {
    let mut mount = {
        let conn = state.read_conn.lock().unwrap();
        match MeshDatabase::get_storage_mount(&conn, &req.mount_id) {
            Ok(Some(m)) => m,
            _ => return Json(ApiResponse::err(404, "Mount not found")),
        }
    };

    if mount.protocol != "aliyun" && mount.protocol != "aliyundrive" && mount.protocol != "alipan" {
        return Json(ApiResponse::err(400, "Only AliyunDrive mounts support aliyun re-auth"));
    }

    let provider = match create_aliyun_provider(&mount) {
        Ok(p) => p,
        Err(e) => return Json(ApiResponse::err(400, format!("Failed to create Aliyun provider: {}", e))),
    };

    match provider.test_connection().await {
        Ok(_) => {
            mount.status = "active".to_string();
            mount.last_error = None;
            let conn = state.conn.lock().unwrap();
            let _ = MeshDatabase::upsert_storage_mount(&conn, &mount);
            Json(ApiResponse::ok(mount))
        }
        Err(e) => Json(ApiResponse::err(400, format!("Re-auth test failed: {}", e))),
    }
}


/// 启动百度网盘认证（支持 device_code 扫码模式 与 web_oauth 网页模式）
pub async fn baidu_auth_start(
    Json(req): Json<BaiduAuthStartRequest>,
) -> Json<ApiResponse<BaiduAuthStartResponse>> {
    let session_id = format!("bdsess_{}", uuid::Uuid::new_v4().simple());
    let client_id = req
        .client_id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_BAIDU_CLIENT_ID.to_string());
    let client_secret = req.client_secret.unwrap_or_default();
    let mode = req.mode.to_ascii_lowercase();

    let client = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap_or_default();

    if mode == "device_code" {
        match BaiduPanProvider::start_device_code(&client, &client_id).await {
            Ok(dev_resp) => {
                let session = BaiduAuthSession {
                    session_id: session_id.clone(),
                    mode: "device_code".to_string(),
                    client_id: client_id.clone(),
                    client_secret,
                    device_code: Some(dev_resp.device_code.clone()),
                    status: "pending".to_string(),
                    message: None,
                    tokens: None,
                    user_info: None,
                    created_at: std::time::Instant::now(),
                };
                get_baidu_sessions().lock().unwrap().insert(session_id.clone(), session);

                Json(ApiResponse::ok(BaiduAuthStartResponse {
                    session_id,
                    mode: "device_code".to_string(),
                    device_code: Some(dev_resp.device_code),
                    user_code: Some(dev_resp.user_code),
                    verification_url: Some(dev_resp.verification_url),
                    qrcode_url: Some(dev_resp.qrcode_url),
                    authorize_url: None,
                    interval: dev_resp.interval,
                    expires_in: dev_resp.expires_in,
                }))
            }
            Err(e) => Json(ApiResponse::err(400, format!("Failed to initiate Baidu device code: {}", e))),
        }
    } else {
        // web_oauth 模式
        let redirect_uri = req.redirect_uri.unwrap_or_else(|| "oob".to_string());
        let authorize_url = format!(
            "{}?response_type=code&client_id={}&redirect_uri={}&scope=basic,netdisk&display=popup&qrcode=1",
            mesh_core::BAIDU_OAUTH_AUTHORIZE_URL,
            client_id,
            url::form_urlencoded::byte_serialize(redirect_uri.as_bytes()).collect::<String>()
        );

        let session = BaiduAuthSession {
            session_id: session_id.clone(),
            mode: "web_oauth".to_string(),
            client_id: client_id.clone(),
            client_secret,
            device_code: None,
            status: "pending".to_string(),
            message: None,
            tokens: None,
            user_info: None,
            created_at: std::time::Instant::now(),
        };
        get_baidu_sessions().lock().unwrap().insert(session_id.clone(), session);

        Json(ApiResponse::ok(BaiduAuthStartResponse {
            session_id,
            mode: "web_oauth".to_string(),
            device_code: None,
            user_code: None,
            verification_url: None,
            qrcode_url: None,
            authorize_url: Some(authorize_url),
            interval: 3,
            expires_in: 600,
        }))
    }
}

/// 轮询或检查百度授权状态（在扫码模式下自动发起 token 轮询）
pub async fn baidu_auth_status(
    Json(req): Json<BaiduAuthStatusRequest>,
) -> Json<ApiResponse<BaiduAuthStatusResponse>> {
    let mut session = {
        let guard = get_baidu_sessions().lock().unwrap();
        match guard.get(&req.session_id) {
            Some(s) => s.clone(),
            None => return Json(ApiResponse::err(404, "Auth session not found or expired")),
        }
    };

    if session.status == "success" {
        return Json(ApiResponse::ok(BaiduAuthStatusResponse {
            status: "success".to_string(),
            message: None,
            tokens: session.tokens,
            user_info: session.user_info,
        }));
    }

    if session.status == "expired" || session.status == "error" {
        return Json(ApiResponse::ok(BaiduAuthStatusResponse {
            status: session.status,
            message: session.message,
            tokens: None,
            user_info: None,
        }));
    }

    // 若是 device_code 模式，且处于 pending，向百度发起一次 poll
    if session.mode == "device_code" {
        if let Some(dev_code) = &session.device_code {
            let client = reqwest::Client::builder()
                .no_proxy()
                .connect_timeout(std::time::Duration::from_secs(10))
                .build()
                .unwrap_or_default();

            match BaiduPanProvider::poll_device_token(
                &client,
                &session.client_id,
                &session.client_secret,
                dev_code,
            ).await {
                Ok(token_resp) => {
                    if let Some(acc) = token_resp.access_token {
                        let refresh = token_resp.refresh_token.unwrap_or_default();
                        let expires_in = token_resp.expires_in.unwrap_or(2592000);
                        let tokens = BaiduTokenDto {
                            access_token: acc.clone(),
                            refresh_token: refresh,
                            expires_in,
                            scope: token_resp.scope,
                        };

                        // 抓取用户信息
                        let user_info = BaiduPanProvider::get_user_info(&client, &acc).await.ok();

                        session.status = "success".to_string();
                        session.tokens = Some(tokens.clone());
                        session.user_info = user_info.clone();

                        get_baidu_sessions().lock().unwrap().insert(req.session_id.clone(), session);

                        return Json(ApiResponse::ok(BaiduAuthStatusResponse {
                            status: "success".to_string(),
                            message: None,
                            tokens: Some(tokens),
                            user_info,
                        }));
                    } else if let Some(err) = token_resp.error {
                        if err == "authorization_pending" {
                            return Json(ApiResponse::ok(BaiduAuthStatusResponse {
                                status: "pending".to_string(),
                                message: Some("Waiting for user to scan and authorize...".to_string()),
                                tokens: None,
                                user_info: None,
                            }));
                        } else if err == "expired_token" {
                            let msg = "Device code has expired. Please refresh.".to_string();
                            session.status = "expired".to_string();
                            session.message = Some(msg.clone());
                            get_baidu_sessions().lock().unwrap().insert(req.session_id.clone(), session);
                            return Json(ApiResponse::ok(BaiduAuthStatusResponse {
                                status: "expired".to_string(),
                                message: Some(msg),
                                tokens: None,
                                user_info: None,
                            }));
                        } else {
                            let msg = token_resp.error_description.unwrap_or(err);
                            session.status = "error".to_string();
                            session.message = Some(msg.clone());
                            get_baidu_sessions().lock().unwrap().insert(req.session_id.clone(), session);
                            return Json(ApiResponse::ok(BaiduAuthStatusResponse {
                                status: "error".to_string(),
                                message: Some(msg),
                                tokens: None,
                                user_info: None,
                            }));
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!("Error polling device token: {:?}", e);
                }
            }
        }
    }

    Json(ApiResponse::ok(BaiduAuthStatusResponse {
        status: "pending".to_string(),
        message: None,
        tokens: None,
        user_info: None,
    }))
}

/// 提交网页授权 Code 换取 Token
pub async fn baidu_auth_code(
    Json(req): Json<BaiduAuthCodeRequest>,
) -> Json<ApiResponse<BaiduAuthStatusResponse>> {
    let session = {
        let guard = get_baidu_sessions().lock().unwrap();
        guard.get(&req.session_id).cloned()
    };

    let client_id = req
        .client_id
        .or_else(|| session.as_ref().map(|s| s.client_id.clone()))
        .unwrap_or_else(|| DEFAULT_BAIDU_CLIENT_ID.to_string());
    let client_secret = req
        .client_secret
        .or_else(|| session.as_ref().map(|s| s.client_secret.clone()))
        .unwrap_or_default();
    let redirect_uri = req.redirect_uri.unwrap_or_else(|| "oob".to_string());

    let client = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap_or_default();

    match BaiduPanProvider::exchange_code_for_token(
        &client,
        &client_id,
        &client_secret,
        &req.code,
        &redirect_uri,
    ).await {
        Ok(tokens) => {
            let user_info = BaiduPanProvider::get_user_info(&client, &tokens.access_token).await.ok();
            if let Some(mut s) = session {
                s.status = "success".to_string();
                s.tokens = Some(tokens.clone());
                s.user_info = user_info.clone();
                get_baidu_sessions().lock().unwrap().insert(req.session_id.clone(), s);
            }

            Json(ApiResponse::ok(BaiduAuthStatusResponse {
                status: "success".to_string(),
                message: None,
                tokens: Some(tokens),
                user_info,
            }))
        }
        Err(e) => Json(ApiResponse::err(400, format!("Failed to exchange authorization code: {}", e))),
    }
}

/// 针对失效挂载点重新授权更新
pub async fn baidu_reauth(
    State(state): State<Arc<DaemonState>>,
    Json(req): Json<BaiduReauthRequest>,
) -> Json<ApiResponse<StorageMountDto>> {
    let mut mount = {
        let conn = state.read_conn.lock().unwrap();
        match MeshDatabase::get_storage_mount(&conn, &req.mount_id) {
            Ok(Some(m)) => m,
            _ => return Json(ApiResponse::err(404, "Mount not found")),
        }
    };

    if mount.protocol != "baidu" {
        return Json(ApiResponse::err(400, "Only BaiduNetdisk mounts support re-auth"));
    }

    let provider = match create_baidu_provider(&mount) {
        Ok(p) => p,
        Err(e) => return Json(ApiResponse::err(400, format!("Failed to create Baidu provider: {}", e))),
    };

    match provider.test_connection().await {
        Ok(_) => {
            mount.status = "active".to_string();
            mount.last_error = None;
            let conn = state.conn.lock().unwrap();
            let _ = MeshDatabase::upsert_storage_mount(&conn, &mount);
            Json(ApiResponse::ok(mount))
        }
        Err(e) => Json(ApiResponse::err(400, format!("Re-auth test failed: {}", e))),
    }
}
