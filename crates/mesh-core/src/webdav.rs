use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use bytes::Bytes;
use futures_util::TryStreamExt;
use quick_xml::events::Event;
use quick_xml::reader::Reader;
use reqwest::header::{HeaderValue, AUTHORIZATION, CONTENT_TYPE, RANGE};
use reqwest::Method;
use tokio::io::AsyncRead;
use tokio_util::io::StreamReader;

use crate::db_storage::{extract_mounted_parent, normalize_mounted_path};
use crate::storage_provider::{RemoteBrowseResult, RemoteEntry, StorageError, StorageProvider};

/// WebDAV 外部存储驱动实现
#[derive(Clone)]
pub struct WebDavProvider {
    pub mount_id: String,
    pub endpoint_url: String, // e.g. "http://192.168.1.100:5005"
    pub root_path: String,    // e.g. "/dav" or "/"
    pub server_base_path: String, // URL-decoded combined base path on server, e.g. "/dav/king514jy"
    pub auth_header: Option<String>,
    client: reqwest::Client,
}

impl WebDavProvider {
    /// 构造 WebDAV 驱动实例，自动处理物理源 IP 绑定及切断代理拦截
    pub fn new(
        mount_id: String,
        endpoint_url: String,
        root_path: String,
        username: Option<&str>,
        password: Option<&str>,
        bind_interface: &str,
    ) -> Result<Self, StorageError> {
        let mut builder = reqwest::Client::builder()
            .no_proxy() // 强制切断本地 Clash/代理劫持
            .connect_timeout(Duration::from_secs(10))
            .pool_max_idle_per_host(4)
            .pool_idle_timeout(Duration::from_secs(60));

        // 显式绑定本地物理源 IP（穿透 TUN 虚拟网卡路由）
        if let Some(ip) = crate::storage_provider::resolve_bind_ip(bind_interface) {
            tracing::info!(
                "WebDavProvider [{}] binding local physical source IP: {}",
                mount_id,
                ip
            );
            builder = builder.local_address(Some(ip));
        }

        let client = builder
            .build()
            .map_err(|e| StorageError::ConnectionFailed(e.to_string()))?;

        let auth_header = match (username, password) {
            (Some(u), Some(p)) if !u.is_empty() => {
                use base64::Engine;
                let credentials = format!("{}:{}", u, p);
                Some(format!(
                    "Basic {}",
                    base64::engine::general_purpose::STANDARD.encode(credentials)
                ))
            }
            _ => None,
        };

        let trimmed_endpoint = endpoint_url.trim_end_matches('/').to_string();
        let endpoint_path = if let Ok(parsed) = url::Url::parse(&trimmed_endpoint) {
            let p = urlencoding_decode(parsed.path());
            let trimmed = p.trim_end_matches('/');
            if trimmed == "/" || trimmed.is_empty() {
                String::new()
            } else {
                trimmed.to_string()
            }
        } else {
            String::new()
        };

        let norm_root = normalize_mounted_path(&root_path);
        let server_base_path = if norm_root == "/" {
            endpoint_path
        } else {
            format!("{}{}", endpoint_path, norm_root.trim_end_matches('/'))
        };

        Ok(Self {
            mount_id,
            endpoint_url: trimmed_endpoint,
            root_path: norm_root,
            server_base_path,
            auth_header,
            client,
        })
    }

    /// 获取通用鉴权 Header 字符串 (如 "Basic xxx")
    pub fn auth_header(&self) -> Option<&str> {
        self.auth_header.as_deref()
    }

    /// 为 WebDAV 探测生成按概率启发式排序的候选 IPv4 列表
    pub fn generate_candidate_webdav_ips(
        old_endpoint_url: &str,
        excluded_ips: &[IpAddr],
    ) -> Option<(Vec<Ipv4Addr>, u16, url::Url)> {
        let parsed = url::Url::parse(old_endpoint_url).ok()?;
        let host_str = parsed.host_str()?;
        let old_ip: Ipv4Addr = host_str.parse().ok()?;
        let port = parsed.port().unwrap_or(if parsed.scheme() == "https" { 443 } else { 80 });
        let [a, b, c, old_d] = old_ip.octets();

        let mut candidate_d_list = Vec::with_capacity(254);
        let mut seen_d = std::collections::HashSet::new();

        let add_candidate = |d: u8, list: &mut Vec<u8>, seen: &mut std::collections::HashSet<u8>| {
            if d == 0 || d == 255 || d == old_d {
                return;
            }
            let candidate_ip = IpAddr::V4(Ipv4Addr::new(a, b, c, d));
            if excluded_ips.contains(&candidate_ip) {
                return;
            }
            if crate::net::NetworkResolver::is_blacklisted_ip(&candidate_ip) {
                return;
            }
            if seen.insert(d) {
                list.push(d);
            }
        };

        // 1. 优先级 1: 常见网关/路由器地址 (1, 254)
        add_candidate(1, &mut candidate_d_list, &mut seen_d);
        add_candidate(254, &mut candidate_d_list, &mut seen_d);

        // 2. 优先级 2: 原 IP 临近区间 (±15)，DHCP 续租或重启漂移通常就近分配
        for offset in 1..=15 {
            if (old_d as i16 - offset) >= 1 {
                add_candidate((old_d as i16 - offset) as u8, &mut candidate_d_list, &mut seen_d);
            }
            if (old_d as i16 + offset) <= 254 {
                add_candidate((old_d as i16 + offset) as u8, &mut candidate_d_list, &mut seen_d);
            }
        }

        // 3. 优先级 3: 常见 DHCP 池起始与集中段 (100..=125, 2..=15, 50..=65)
        for d in 100..=125 {
            add_candidate(d, &mut candidate_d_list, &mut seen_d);
        }
        for d in 2..=15 {
            add_candidate(d, &mut candidate_d_list, &mut seen_d);
        }
        for d in 50..=65 {
            add_candidate(d, &mut candidate_d_list, &mut seen_d);
        }

        // 4. 优先级 4: 网段内其余全部可用 IP
        for d in 1..=254 {
            add_candidate(d, &mut candidate_d_list, &mut seen_d);
        }

        let candidate_ips = candidate_d_list
            .into_iter()
            .map(|d| Ipv4Addr::new(a, b, c, d))
            .collect();

        Some((candidate_ips, port, parsed))
    }

    /// 自动探测并恢复 WebDAV 端点（在路由器/服务器内网 IP 变动时按网段启发式搜索，并以物理硬件 MAC 地址为锚点鉴权）
    pub async fn probe_alternate_webdav_ip(
        mount_id: &str,
        endpoint_url: &str,
        root_path: &str,
        username: Option<&str>,
        password: Option<&str>,
        bind_interface: &str,
        expected_mac: Option<&str>,
        excluded_ips: &[IpAddr],
    ) -> Option<(String, Option<String>)> {
        let (candidate_ips, port, parsed_url) = Self::generate_candidate_webdav_ips(endpoint_url, excluded_ips)?;
        if candidate_ips.is_empty() {
            return None;
        }

        tracing::info!(
            "[WEBDAV_PROBE] Starting subnet probe for WebDAV [{}] across {} candidate IPs on port {} (expected MAC: {:?})",
            mount_id,
            candidate_ips.len(),
            port,
            expected_mac
        );

        let bind_ip = crate::storage_provider::resolve_bind_ip(bind_interface);
        let result_found = Arc::new(tokio::sync::Mutex::new(None::<(String, Option<String>)>));
        let cancel_token = tokio_util::sync::CancellationToken::new();

        // 限制最大并发 Worker 为 16，兼顾毫秒级探测与路由器防 SYN 泛洪保护
        let semaphore = Arc::new(tokio::sync::Semaphore::new(16));
        let mut tasks = Vec::new();
        let expected_mac_owned = expected_mac.map(|s| s.to_string());

        for candidate_ip in candidate_ips {
            if cancel_token.is_cancelled() {
                break;
            }

            let permit = match semaphore.clone().acquire_owned().await {
                Ok(p) => p,
                Err(_) => break,
            };

            if cancel_token.is_cancelled() {
                break;
            }

            let socket_addr = SocketAddr::new(IpAddr::V4(candidate_ip), port);
            let cancel = cancel_token.clone();
            let res_arc = result_found.clone();
            let mut test_url = parsed_url.clone();
            if test_url.set_host(Some(&candidate_ip.to_string())).is_err() {
                continue;
            }
            let candidate_endpoint = test_url.to_string().trim_end_matches('/').to_string();
            let mount_id_str = mount_id.to_string();
            let root_path_str = root_path.to_string();
            let username_str = username.map(|s| s.to_string());
            let password_str = password.map(|s| s.to_string());
            let bind_interface_str = bind_interface.to_string();
            let exp_mac_clone = expected_mac_owned.clone();

            tasks.push(tokio::spawn(async move {
                let _permit = permit;
                if cancel.is_cancelled() {
                    return;
                }

                // 阶段一：极速 TCP 端口预筛（350ms 超时）
                let tcp_ok = match bind_ip {
                    Some(IpAddr::V4(bind_v4)) => {
                        if let Ok(socket) = tokio::net::TcpSocket::new_v4() {
                            let _ = socket.bind(SocketAddr::new(IpAddr::V4(bind_v4), 0));
                            matches!(
                                tokio::time::timeout(
                                    Duration::from_millis(350),
                                    socket.connect(socket_addr),
                                )
                                .await,
                                Ok(Ok(_))
                            )
                        } else {
                            matches!(
                                tokio::time::timeout(
                                    Duration::from_millis(350),
                                    tokio::net::TcpStream::connect(socket_addr),
                                )
                                .await,
                                Ok(Ok(_))
                            )
                        }
                    }
                    _ => {
                        matches!(
                            tokio::time::timeout(
                                Duration::from_millis(350),
                                tokio::net::TcpStream::connect(socket_addr),
                            )
                            .await,
                            Ok(Ok(_))
                        )
                    }
                };

                if !tcp_ok || cancel.is_cancelled() {
                    return;
                }

                // 物理硬件 MAC 校验（通过内核 ARP 缓存快速解析目标物理硬件 MAC 地址）
                let cand_mac = crate::net::NetworkResolver::resolve_remote_mac(candidate_ip);
                if let Some(ref exp_mac) = exp_mac_clone {
                    if let Some(ref actual_mac) = cand_mac {
                        if !actual_mac.eq_ignore_ascii_case(exp_mac) {
                            tracing::warn!(
                                "[WEBDAV_PROBE] Candidate {} port {} is open, but MAC [{}] != expected [{}] (skipping mismatch)",
                                candidate_ip,
                                port,
                                actual_mac,
                                exp_mac
                            );
                            return;
                        }
                        tracing::info!(
                            "[WEBDAV_PROBE] Candidate {} MAC [{}] MATCHES expected physical hardware [{}]!",
                            candidate_ip,
                            actual_mac,
                            exp_mac
                        );
                    }
                }

                tracing::info!(
                    "[WEBDAV_PROBE] Port {} is OPEN on {}. Testing WebDAV credentials against {}...",
                    port,
                    candidate_ip,
                    candidate_endpoint
                );

                // 阶段二：WebDAV 真实凭据与协议握手校验（1500ms 超时）
                if let Ok(candidate_provider) = WebDavProvider::new(
                    mount_id_str,
                    candidate_endpoint.clone(),
                    root_path_str,
                    username_str.as_deref(),
                    password_str.as_deref(),
                    &bind_interface_str,
                ) {
                    if let Ok(Ok(())) = tokio::time::timeout(
                        Duration::from_millis(1500),
                        candidate_provider.test_connection(),
                    )
                    .await
                    {
                        tracing::info!(
                            "[WEBDAV_PROBE] Match verified! WebDAV responded successfully at: {} (MAC: {:?})",
                            candidate_endpoint,
                            cand_mac
                        );
                        let mut guard = res_arc.lock().await;
                        if guard.is_none() {
                            *guard = Some((candidate_endpoint, cand_mac));
                            cancel.cancel();
                        }
                    }
                }
            }));
        }

        for task in tasks {
            let _ = task.await;
        }

        let final_res = result_found.lock().await.clone();
        final_res
    }

    /// 根据相对路径构造完整的 WebDAV HTTP URL
    pub fn build_full_url(&self, relative_path: &str) -> String {
        let norm_rel = normalize_mounted_path(relative_path);
        let full_path = if norm_rel == "/" {
            if self.server_base_path.is_empty() {
                "/".to_string()
            } else {
                format!("{}/", self.server_base_path)
            }
        } else {
            format!("{}{}", self.server_base_path, norm_rel)
        };

        if let Ok(mut parsed) = url::Url::parse(&self.endpoint_url) {
            parsed.set_path(&full_path);
            parsed.to_string()
        } else {
            format!("{}{}", self.endpoint_url, full_path)
        }
    }

    /// 注入通用的鉴权与基础 Header
    fn apply_auth(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(auth) = &self.auth_header {
            req.header(AUTHORIZATION, auth)
        } else {
            req
        }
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
        let target_url = self.build_full_url(relative_path);
        let mut req = self.client.get(&target_url);

        if let Some(range) = range_header {
            if let Ok(val) = HeaderValue::from_str(range) {
                req = req.header(RANGE, val);
            }
        }

        let resp = self
            .apply_auth(req)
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

    /// 解析 WebDAV PROPFIND 返回的 Multi-Status XML 响应
    pub fn parse_multistatus_xml(
        xml_content: &str,
        requested_full_server_path: &str,
        server_base_path: &str,
    ) -> Result<Vec<RemoteEntry>, StorageError> {
        let mut reader = Reader::from_str(xml_content);
        reader.config_mut().trim_text(true);

        let mut entries = Vec::new();
        let mut in_response = false;
        let mut current_href = String::new();
        let mut current_name = String::new();
        let mut current_size: u64 = 0;
        let mut current_is_dir = false;
        let mut current_mtime: i64 = 0;
        let mut current_etag: Option<String> = None;
        let mut current_mime = String::new();

        let mut current_tag = String::new();

        let norm_requested_path = requested_full_server_path.trim_end_matches('/');
        let norm_server_base = server_base_path.trim_end_matches('/');

        loop {
            match reader.read_event() {
                Ok(Event::Start(e)) => {
                    let local_name = e.local_name().as_ref().to_ascii_lowercase();
                    match local_name.as_str() {
                        "response" => {
                            in_response = true;
                            current_href.clear();
                            current_name.clear();
                            current_size = 0;
                            current_is_dir = false;
                            current_mtime = 0;
                            current_etag = None;
                            current_mime.clear();
                        }
                        "collection" => {
                            if in_response {
                                current_is_dir = true;
                            }
                        }
                        _ => {}
                    }
                    current_tag = local_name;
                }
                Ok(Event::Empty(e)) => {
                    let local_name = e.local_name().as_ref().to_ascii_lowercase();
                    if local_name == "collection" && in_response {
                        current_is_dir = true;
                    }
                }
                Ok(Event::Text(e)) => {
                    if in_response {
                        let text = e.as_ref().trim().to_string();
                        if !text.is_empty() {
                            match current_tag.as_str() {
                                "href" => current_href = text,
                                "displayname" => current_name = text,
                                "getcontentlength" => {
                                    current_size = text.parse::<u64>().unwrap_or(0);
                                }
                                "getcontenttype" => current_mime = text,
                                "getetag" => {
                                    let clean_etag = text.trim_matches('"').to_string();
                                    current_etag = Some(clean_etag);
                                }
                                "getlastmodified" => {
                                    if let Ok(dt) = chrono::DateTime::parse_from_rfc2822(&text) {
                                        current_mtime = dt.timestamp();
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                Ok(Event::End(e)) => {
                    let local_name = e.local_name().as_ref().to_ascii_lowercase();
                    if local_name == "response" && in_response {
                        in_response = false;

                        // 解码 href（通常是 URL 编码的，如 /dav/Photos/My%20Trip/1.jpg）
                        let raw_path = if let Ok(parsed_url) = url::Url::parse(&current_href) {
                            parsed_url.path().to_string()
                        } else {
                            current_href.clone()
                        };
                        let decoded_path = urlencoding_decode(&raw_path);
                        let clean_path = decoded_path.trim_end_matches('/');

                        // 1. 如果该条目就是请求的父目录本身，跳过
                        if clean_path == norm_requested_path
                            || clean_path.is_empty()
                            || (norm_requested_path.is_empty() && clean_path == "/")
                        {
                            continue;
                        }

                        // 2. 计算相对于本挂载点的相对路径（剥除服务基础路径与根路径前缀）
                        let rel_path = if !norm_server_base.is_empty() && clean_path.starts_with(norm_server_base) {
                            let sub = &clean_path[norm_server_base.len()..];
                            normalize_mounted_path(sub)
                        } else {
                            normalize_mounted_path(clean_path)
                        };

                        // 提取显示名
                        let name = if !current_name.is_empty() {
                            current_name.clone()
                        } else {
                            clean_path.rsplit('/').next().unwrap_or(clean_path).to_string()
                        };

                        if name.is_empty() {
                            continue;
                        }

                        // 若没有 mime_type 且是文件，根据后缀推导
                        let mime = if current_is_dir {
                            "inode/directory".to_string()
                        } else if !current_mime.is_empty() {
                            current_mime.clone()
                        } else {
                            mime_guess::from_path(&name)
                                .first_or_octet_stream()
                                .to_string()
                        };

                        entries.push(RemoteEntry {
                            path: rel_path,
                            name,
                            is_dir: current_is_dir,
                            size: current_size,
                            modified_at: current_mtime,
                            etag: current_etag.take(),
                            mime_type: mime,
                        });
                    }
                    current_tag.clear();
                }
                Ok(Event::Eof) => break,
                Err(e) => {
                    return Err(StorageError::Other(format!(
                        "Failed to parse WebDAV PROPFIND XML: {}",
                        e
                    )));
                }
                _ => {}
            }
        }

        // 默认按 目录优先、名称升序排序
        entries.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });

        Ok(entries)
    }
}

/// 快速 URL 解码辅助函数
fn urlencoding_decode(s: &str) -> String {
    let mut result = Vec::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(val) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                result.push(val);
                i += 3;
                continue;
            }
        }
        result.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&result).to_string()
}

#[async_trait::async_trait]
impl StorageProvider for WebDavProvider {
    /// 测试连接与凭据是否有效（发送 Depth: 0 PROPFIND 请求）
    async fn test_connection(&self) -> Result<(), StorageError> {
        let target_url = self.build_full_url("/");
        let method = Method::from_bytes(b"PROPFIND")
            .map_err(|e| StorageError::Other(e.to_string()))?;

        let req = self
            .client
            .request(method, &target_url)
            .header("Depth", "0")
            .header(CONTENT_TYPE, "application/xml; charset=utf-8");

        let resp = self
            .apply_auth(req)
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let status = resp.status();
        if status.as_u16() == 207 || status.is_success() {
            Ok(())
        } else if status.as_u16() == 401 || status.as_u16() == 403 {
            Err(StorageError::AuthFailed(format!(
                "HTTP {} Unauthorized",
                status.as_u16()
            )))
        } else if status.as_u16() == 404 {
            Err(StorageError::NotFound(format!(
                "Root path not found on server: {}",
                self.root_path
            )))
        } else {
            Err(StorageError::ConnectionFailed(format!(
                "Server returned status {}",
                status
            )))
        }
    }

    /// 浏览指定目录下的直接子项（发送 Depth: 1 PROPFIND 请求）
    async fn browse(&self, relative_path: &str) -> Result<RemoteBrowseResult, StorageError> {
        let norm_rel = normalize_mounted_path(relative_path);
        let target_url = self.build_full_url(&norm_rel);

        let method = Method::from_bytes(b"PROPFIND")
            .map_err(|e| StorageError::Other(e.to_string()))?;

        let propfind_body = r#"<?xml version="1.0" encoding="utf-8" ?>
<D:propfind xmlns:D="DAV:">
  <D:prop>
    <D:displayname/>
    <D:resourcetype/>
    <D:getcontentlength/>
    <D:getcontenttype/>
    <D:getlastmodified/>
    <D:getetag/>
  </D:prop>
</D:propfind>"#;

        let req = self
            .client
            .request(method, &target_url)
            .header("Depth", "1")
            .header(CONTENT_TYPE, "application/xml; charset=utf-8")
            .body(propfind_body);

        let resp = self
            .apply_auth(req)
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let status = resp.status();
        if status.as_u16() == 401 || status.as_u16() == 403 {
            return Err(StorageError::AuthFailed(format!("HTTP {}", status.as_u16())));
        } else if status.as_u16() == 404 {
            return Err(StorageError::NotFound(norm_rel));
        } else if !status.is_success() && status.as_u16() != 207 {
            return Err(StorageError::Other(format!("HTTP {}", status)));
        }

        let xml_text = resp
            .text()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let requested_url_path = if let Ok(parsed_url) = url::Url::parse(&target_url) {
            urlencoding_decode(parsed_url.path())
        } else {
            norm_rel.clone()
        };

        let entries = Self::parse_multistatus_xml(&xml_text, &requested_url_path, &self.server_base_path)?;

        let parent_path = if norm_rel == "/" {
            None
        } else {
            Some(extract_mounted_parent(&norm_rel))
        };

        Ok(RemoteBrowseResult {
            current_path: norm_rel,
            parent_path,
            entries,
        })
    }

    /// 精确读取远程文件的指定字节范围（利用 HTTP Range 头部）
    async fn read_range(
        &self,
        relative_path: &str,
        offset: u64,
        length: usize,
    ) -> Result<Bytes, StorageError> {
        let target_url = self.build_full_url(relative_path);
        let end = offset + (length as u64).saturating_sub(1);
        let range_val = format!("bytes={}-{}", offset, end);

        let req = self
            .client
            .get(&target_url)
            .header(RANGE, HeaderValue::from_str(&range_val).unwrap());

        let resp = self
            .apply_auth(req)
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        let status = resp.status();
        if status.is_success() || status.as_u16() == 206 {
            let bytes = resp
                .bytes()
                .await
                .map_err(|e| StorageError::Network(e.to_string()))?;
            Ok(bytes)
        } else if status.as_u16() == 416 {
            Err(StorageError::InvalidRange(format!(
                "Requested range not satisfiable: {}",
                range_val
            )))
        } else if status.as_u16() == 404 {
            Err(StorageError::NotFound(relative_path.to_string()))
        } else {
            Err(StorageError::Other(format!("Range request failed: HTTP {}", status)))
        }
    }

    /// 获取远程文件的完整流（用于大文件传输或播放）
    async fn open_stream(
        &self,
        relative_path: &str,
    ) -> Result<Box<dyn AsyncRead + Unpin + Send>, StorageError> {
        let (reader, _, _) = self.open_stream_with_range(relative_path, None).await?;
        Ok(reader)
    }

    /// 写入文件（PUT 请求）
    async fn write_file(
        &self,
        relative_path: &str,
        data: Box<dyn AsyncRead + Unpin + Send>,
    ) -> Result<(), StorageError> {
        let target_url = self.build_full_url(relative_path);
        let body = reqwest::Body::wrap_stream(tokio_util::io::ReaderStream::new(data));

        let req = self.client.put(&target_url).body(body);
        let resp = self
            .apply_auth(req)
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        if resp.status().is_success() || resp.status().as_u16() == 201 || resp.status().as_u16() == 204 {
            Ok(())
        } else {
            Err(StorageError::Other(format!("PUT failed: HTTP {}", resp.status())))
        }
    }

    /// 删除远程文件（DELETE 请求）
    async fn delete_file(&self, relative_path: &str) -> Result<(), StorageError> {
        let target_url = self.build_full_url(relative_path);
        let req = self.client.delete(&target_url);
        let resp = self
            .apply_auth(req)
            .send()
            .await
            .map_err(|e| StorageError::Network(e.to_string()))?;

        if resp.status().is_success() || resp.status().as_u16() == 204 || resp.status().as_u16() == 404 {
            Ok(())
        } else {
            Err(StorageError::Other(format!("DELETE failed: HTTP {}", resp.status())))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_multistatus_xml() {
        let sample_xml = r#"<?xml version="1.0" encoding="utf-8" ?>
<D:multistatus xmlns:D="DAV:">
  <D:response>
    <D:href>/dav/photos/</D:href>
    <D:propstat>
      <D:prop>
        <D:resourcetype><D:collection/></D:resourcetype>
      </D:prop>
      <D:status>HTTP/1.1 200 OK</D:status>
    </D:propstat>
  </D:response>
  <D:response>
    <D:href>/dav/photos/2026/</D:href>
    <D:propstat>
      <D:prop>
        <D:displayname>2026</D:displayname>
        <D:resourcetype><D:collection/></D:resourcetype>
        <D:getlastmodified>Sun, 08 Nov 2026 12:00:00 GMT</D:getlastmodified>
      </D:prop>
      <D:status>HTTP/1.1 200 OK</D:status>
    </D:propstat>
  </D:response>
  <D:response>
    <D:href>/dav/photos/IMG_9999.JPG</D:href>
    <D:propstat>
      <D:prop>
        <D:displayname>IMG_9999.JPG</D:displayname>
        <D:getcontentlength>5242880</D:getcontentlength>
        <D:getcontenttype>image/jpeg</D:getcontenttype>
        <D:getetag>"abcd-1234"</D:getetag>
        <D:getlastmodified>Sun, 08 Nov 2026 12:30:00 GMT</D:getlastmodified>
      </D:prop>
      <D:status>HTTP/1.1 200 OK</D:status>
    </D:propstat>
  </D:response>
</D:multistatus>"#;

        let entries = WebDavProvider::parse_multistatus_xml(sample_xml, "/dav/photos", "/dav/photos")
            .expect("parse xml");

        assert_eq!(entries.len(), 2);
        // Folder first
        assert_eq!(entries[0].name, "2026");
        assert!(entries[0].is_dir);
        assert_eq!(entries[0].path, "/2026");

        // File second
        assert_eq!(entries[1].name, "IMG_9999.JPG");
        assert!(!entries[1].is_dir);
        assert_eq!(entries[1].size, 5242880);
        assert_eq!(entries[1].etag.as_deref(), Some("abcd-1234"));
        assert_eq!(entries[1].mime_type, "image/jpeg");
        assert_eq!(entries[1].path, "/IMG_9999.JPG");
    }

    #[test]
    fn test_parse_multistatus_xml_with_endpoint_path_and_chinese() {
        let sample_xml = r#"<?xml version="1.0" encoding="utf-8" ?>
<D:multistatus xmlns:D="DAV:">
  <D:response>
    <D:href>/dav/king514jy/%E6%88%91%E7%9A%84%E7%9B%B8%E5%86%8C/2025/</D:href>
    <D:propstat>
      <D:prop>
        <D:resourcetype><D:collection/></D:resourcetype>
      </D:prop>
      <D:status>HTTP/1.1 200 OK</D:status>
    </D:propstat>
  </D:response>
  <D:response>
    <D:href>/dav/king514jy/%E6%88%91%E7%9A%84%E7%9B%B8%E5%86%8C/2025/IMG_001.JPG</D:href>
    <D:propstat>
      <D:prop>
        <D:displayname>IMG_001.JPG</D:displayname>
        <D:getcontentlength>1024</D:getcontentlength>
        <D:getcontenttype>image/jpeg</D:getcontenttype>
      </D:prop>
      <D:status>HTTP/1.1 200 OK</D:status>
    </D:propstat>
  </D:response>
</D:multistatus>"#;

        let entries = WebDavProvider::parse_multistatus_xml(
            sample_xml,
            "/dav/king514jy/我的相册/2025",
            "/dav/king514jy",
        ).expect("parse xml");

        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "IMG_001.JPG");
        assert_eq!(entries[0].path, "/我的相册/2025/IMG_001.JPG");
    }

    #[test]
    fn test_build_full_url_with_spaces_and_chinese() {
        let provider = WebDavProvider::new(
            "test_mount".to_string(),
            "http://192.168.1.5:5081/dav/king514jy".to_string(),
            "/".to_string(),
            Some("admin"),
            Some("pass"),
            "auto",
        ).expect("provider init");

        let url = provider.build_full_url("/我的相册/2025/IMG 20251209 075910.jpg");
        println!("Built URL: {}", url);
        assert!(url.contains("192.168.1.5:5081"));
        assert!(url.contains("/dav/king514jy/"));
        assert!(url.contains("IMG%2020251209%20075910.jpg") || url.contains("IMG 20251209 075910.jpg"));
    }

    #[test]
    fn test_generate_candidate_webdav_ips() {
        let excluded = vec![
            "192.168.1.50".parse::<IpAddr>().unwrap(),
            "192.168.1.1".parse::<IpAddr>().unwrap(),
        ];
        let (candidates, port, parsed) = WebDavProvider::generate_candidate_webdav_ips(
            "http://192.168.1.105:5005/dav",
            &excluded,
        )
        .expect("candidates generated");

        assert_eq!(port, 5005);
        assert_eq!(parsed.path(), "/dav");

        // 192.168.1.105 (old_d) must be excluded
        assert!(!candidates.contains(&"192.168.1.105".parse::<Ipv4Addr>().unwrap()));

        // 192.168.1.1 and 192.168.1.50 are in excluded list, must be excluded
        assert!(!candidates.contains(&"192.168.1.1".parse::<Ipv4Addr>().unwrap()));
        assert!(!candidates.contains(&"192.168.1.50".parse::<Ipv4Addr>().unwrap()));

        // 192.168.1.254 (other gateway candidate) should be first
        assert_eq!(candidates[0], "192.168.1.254".parse::<Ipv4Addr>().unwrap());

        // Neighbors 104 and 106 should appear early
        let pos_104 = candidates.iter().position(|ip| *ip == "192.168.1.104".parse::<Ipv4Addr>().unwrap());
        let pos_106 = candidates.iter().position(|ip| *ip == "192.168.1.106".parse::<Ipv4Addr>().unwrap());
        assert!(pos_104.is_some() && pos_104.unwrap() < 10);
        assert!(pos_106.is_some() && pos_106.unwrap() < 10);

        // URL host replacement check
        let mut test_url = parsed.clone();
        test_url.set_host(Some(&candidates[0].to_string())).unwrap();
        assert_eq!(test_url.to_string(), "http://192.168.1.254:5005/dav");
    }

    #[test]
    fn test_generate_candidate_domain_returns_none() {
        let candidates_opt = WebDavProvider::generate_candidate_webdav_ips(
            "http://router.asus.com:5005/dav",
            &[],
        );
        assert!(candidates_opt.is_none());
    }
}
