use crate::state::DaemonState;
use axum::{extract::State, response::Json};
use mesh_protocol::capability::NodeInfo;
use mesh_protocol::rest::ApiResponse;
use std::collections::HashMap;
use std::sync::Arc;

pub async fn list_peers(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<Vec<NodeInfo>>> {
    let (local_id, local_port, local_mac, local_ip, local_candidates) = {
        let cfg = state.config.lock().unwrap();
        let ni = cfg.to_node_info();
        (cfg.node_id.clone(), cfg.port, ni.mac_address, ni.ip, ni.candidate_ips)
    };

    // Filter out self (by node_id, physical MAC with same port, or local IP with same port), and deduplicate keeping latest active
    let mut unique_peers: HashMap<String, NodeInfo> = HashMap::new();
    for p in state.peers.get_peers() {
        let is_self = p.node_id == local_id
            || (!local_mac.is_empty() && local_mac != "00:00:00:00:00:00" && p.mac_address == local_mac && p.port == local_port)
            || (p.port == local_port && (p.ip == local_ip || local_candidates.contains(&p.ip)))
            || (p.port == local_port && p.ip == local_ip && p.candidate_ips.iter().all(|cip| cip == &local_ip || local_candidates.contains(cip)));
        if is_self {
            continue;
        }
        let key = if !p.mac_address.is_empty() && p.mac_address != "00:00:00:00:00:00" {
            format!("{}:{}", p.mac_address, p.port)
        } else {
            format!("{}:{}", p.ip, p.port)
        };
        match unique_peers.get(&key) {
            Some(existing) if existing.last_seen_unix_ms >= p.last_seen_unix_ms => {}
            _ => {
                unique_peers.insert(key, p);
            }
        }
    }

    let peers: Vec<NodeInfo> = unique_peers.into_values().collect();
    Json(ApiResponse::ok(peers))
}

#[derive(Debug, serde::Deserialize)]
pub struct PeerRemarkRequest {
    pub peer_id: String,
    pub remark: String,
}

pub async fn get_peer_remarks(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<HashMap<String, String>>> {
    let conn = state.read_conn.lock().unwrap();
    match mesh_core::MeshDatabase::get_peer_remarks(&conn) {
        Ok(map) => Json(ApiResponse::ok(map)),
        Err(e) => Json(ApiResponse::err(500, e.to_string())),
    }
}

pub async fn set_peer_remark(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<PeerRemarkRequest>,
) -> Json<ApiResponse<bool>> {
    let conn = state.conn.lock().unwrap();
    match mesh_core::MeshDatabase::set_peer_remark(&conn, &payload.peer_id, &payload.remark) {
        Ok(_) => Json(ApiResponse::ok(true)),
        Err(e) => Json(ApiResponse::err(500, e.to_string())),
    }
}

#[derive(Debug, serde::Deserialize)]
pub struct ConnectPeerRequest {
    pub ip: String,
    pub port: Option<u16>,
    pub reciprocal: Option<bool>,
}

/// 手动通过 IP 与端口连接对端节点（解决 AP 隔离 / 跨网段组播丢失问题）
pub async fn connect_peer(
    State(state): State<Arc<DaemonState>>,
    Json(payload): Json<ConnectPeerRequest>,
) -> (axum::http::StatusCode, Json<ApiResponse<NodeInfo>>) {
    let mut raw_target = payload.ip.trim().to_string();
    if raw_target.starts_with("http://") {
        raw_target = raw_target.strip_prefix("http://").unwrap_or(&raw_target).to_string();
    }
    if raw_target.starts_with("https://") {
        raw_target = raw_target.strip_prefix("https://").unwrap_or(&raw_target).to_string();
    }
    let raw_target = raw_target.trim_end_matches('/').to_string();

    let (ip_str, specified_port) = if let Some((ip_part, port_part)) = raw_target.split_once(':') {
        (ip_part.trim().to_string(), port_part.trim().parse::<u16>().ok())
    } else {
        (raw_target, payload.port)
    };

    if ip_str.is_empty() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(ApiResponse::err(400, "请输入有效的 IP 地址")),
        );
    }

    let candidate_ports = match specified_port {
        Some(p) => {
            if p == 4545 {
                vec![4545, 16850, 16849]
            } else if p != 16850 {
                vec![p, 16850, 16849]
            } else {
                vec![16850, 16849]
            }
        }
        None => vec![16850, 16849],
    };

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_millis(2500))
        .build()
        .unwrap_or_default();

    let (local_id, local_port, local_mac, local_ip) = {
        let cfg = state.config.lock().unwrap();
        let ni = cfg.to_node_info();
        (cfg.node_id.clone(), cfg.port, ni.mac_address, ni.ip)
    };

    let mut discovered_node: Option<NodeInfo> = None;
    let mut port_errors: Vec<String> = Vec::new();

    for p in candidate_ports {
        let url = format!("http://{}:{}/api/v1/node", ip_str, p);
        match client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(api_res) = resp.json::<ApiResponse<NodeInfo>>().await {
                    if let Some(mut ni) = api_res.data {
                        // 校验不能添加完全同端口的本机自身
                        let is_exact_self = ni.node_id == local_id
                            || (!local_mac.is_empty() && local_mac != "00:00:00:00:00:00" && ni.mac_address == local_mac && ni.port == local_port);
                        if is_exact_self {
                            return (
                                axum::http::StatusCode::BAD_REQUEST,
                                Json(ApiResponse::err(400, "不能添加本机自身为对端设备")),
                            );
                        }

                        // 确保 IP 和端口记录正确并更新最后在线时间
                        ni.ip = ip_str.clone();
                        ni.port = p;
                        if !ni.candidate_ips.contains(&ip_str) {
                            ni.candidate_ips.insert(0, ip_str.clone());
                        }
                        ni.last_seen_unix_ms = chrono::Utc::now().timestamp_millis();

                        state.peers.upsert_peer(ni.clone());
                        let _ = state.ws_sender.send(mesh_protocol::ws::WsServerMessage::PeerDiscovered(ni.clone()));
                        discovered_node = Some(ni);
                        break;
                    }
                } else {
                    port_errors.push(format!("{}:{} 返回了非预期响应体", ip_str, p));
                }
            }
            Ok(resp) => {
                port_errors.push(format!("{}:{} 返回 HTTP {}", ip_str, p, resp.status()));
            }
            Err(e) => {
                let mut causes = vec![e.to_string()];
                let mut src = std::error::Error::source(&e);
                while let Some(cause) = src {
                    causes.push(cause.to_string());
                    src = cause.source();
                }
                port_errors.push(format!("{}:{} -> {}", ip_str, p, causes.join(" | caused by: ")));
            }
        }
    }

    if let Some(node) = discovered_node {
        tracing::info!(
            "[LAN_INTERACTION] PEER_CONNECT_SUCCESS: Successfully connected to peer [{}] ({}) at {}:{}",
            node.name,
            node.node_id,
            node.ip,
            node.port
        );

        // 若允许反向注册，主动告知对方本机的 IP 与端口，实现一次点击双方自动配对
        if payload.reciprocal.unwrap_or(true) {
            let r_client = client.clone();
            let target_url = format!("http://{}:{}/api/v1/peers/connect", node.ip, node.port);
            let my_ip = local_ip.clone();
            let my_port = local_port;
            tokio::spawn(async move {
                let _ = r_client
                    .post(&target_url)
                    .json(&serde_json::json!({
                        "ip": my_ip,
                        "port": my_port,
                        "reciprocal": false
                    }))
                    .send()
                    .await;
            });
        }

        (axum::http::StatusCode::OK, Json(ApiResponse::ok(node)))
    } else {
        let joined_err = port_errors.join("; ");
        tracing::warn!(
            "[LAN_INTERACTION] PEER_CONNECT_FAILED: Could not connect to {}: {}",
            ip_str,
            joined_err
        );
        (
            axum::http::StatusCode::BAD_REQUEST,
            Json(ApiResponse::err(400, format!("无法连通该 IP: {}", joined_err))),
        )
    }
}

/// 并发扫描本机所有网卡所在的局域网 /24 C段，自动嗅探在线的 LanMesh 节点并实现 IP 漂移自愈与双向配对
pub async fn scan_local_subnet(state: &Arc<DaemonState>) -> Vec<NodeInfo> {
    let (local_id, local_port, local_mac, local_ip, candidate_ips) = {
        let cfg = state.config.lock().unwrap();
        let ni = cfg.to_node_info();
        (cfg.node_id.clone(), cfg.port, ni.mac_address, ni.ip, ni.candidate_ips)
    };

    // 收集本机物理 IPv4 /24 子网前缀，始终把主 IP (`local_ip`) 所在子网排在第一位
    let mut prefixes: Vec<(u8, u8, u8)> = Vec::new();
    let mut local_ips_set: std::collections::HashSet<String> = std::collections::HashSet::new();
    local_ips_set.insert(local_ip.clone());

    if let Ok(parsed) = local_ip.parse::<std::net::Ipv4Addr>() {
        let o = parsed.octets();
        if !mesh_core::NetworkResolver::is_blacklisted_ip(&std::net::IpAddr::V4(parsed)) && o[0] != 0 {
            prefixes.push((o[0], o[1], o[2]));
        }
    }

    for cip in &candidate_ips {
        local_ips_set.insert(cip.clone());
        if let Ok(parsed) = cip.parse::<std::net::Ipv4Addr>() {
            let o = parsed.octets();
            let prefix = (o[0], o[1], o[2]);
            if !mesh_core::NetworkResolver::is_blacklisted_ip(&std::net::IpAddr::V4(parsed))
                && o[0] != 0
                && !prefixes.contains(&prefix)
            {
                prefixes.push(prefix);
            }
        }
    }

    if prefixes.is_empty() {
        return Vec::new();
    }

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_millis(350))
        .build()
        .unwrap_or_default();

    // 优先并发扫描全部子网的默认端口 16850，再对主子网补扫备用端口 16849，避免多网卡下串行超时
    let mut targets: Vec<(String, u16)> = Vec::new();
    for (a, b, c) in &prefixes {
        for i in 1..=254 {
            let ip_str = format!("{}.{}.{}.{}", a, b, c, i);
            if !local_ips_set.contains(&ip_str) {
                targets.push((ip_str, 16850));
            }
        }
    }
    if let Some((a, b, c)) = prefixes.first() {
        for i in 1..=254 {
            let ip_str = format!("{}.{}.{}.{}", a, b, c, i);
            if !local_ips_set.contains(&ip_str) {
                targets.push((ip_str, 16849));
            }
        }
    }

    let mut discovered = Vec::new();
    use futures_util::StreamExt;
    let mut stream = futures_util::stream::iter(targets)
        .map(|(ip, port)| {
            let client = client.clone();
            async move {
                let url = format!("http://{}:{}/api/v1/node", ip, port);
                if let Ok(resp) = client.get(&url).send().await {
                    if resp.status().is_success() {
                        if let Ok(api_res) = resp.json::<ApiResponse<NodeInfo>>().await {
                            if let Some(mut node) = api_res.data {
                                node.ip = ip.clone();
                                node.port = port;
                                return Some((ip, node));
                            }
                        }
                    }
                }
                None
            }
        })
        .buffer_unordered(96);

    while let Some(res) = stream.next().await {
        if let Some((target_ip, mut node)) = res {
            let is_self = node.node_id == local_id
                || (!local_mac.is_empty() && local_mac != "00:00:00:00:00:00" && node.mac_address == local_mac && node.port == local_port);
            if is_self {
                continue;
            }

            node.ip = target_ip.clone();
            if !node.candidate_ips.contains(&target_ip) {
                node.candidate_ips.insert(0, target_ip.clone());
            }
            node.last_seen_unix_ms = chrono::Utc::now().timestamp_millis();

            tracing::info!(
                "[SUBNET_SCAN] Discovered active peer [{}] ({}) at {}:{}",
                node.name,
                node.node_id,
                node.ip,
                node.port
            );
            state.peers.upsert_peer(node.clone());
            let _ = state.ws_sender.send(mesh_protocol::ws::WsServerMessage::PeerDiscovered(node.clone()));

            // 顺便向对端通知本机信息，实现双向自动发现
            let reciprocal_url = format!("http://{}:{}/api/v1/peers/connect", node.ip, node.port);
            let r_client = client.clone();
            let my_ip = local_ip.clone();
            let my_port = local_port;
            tokio::spawn(async move {
                let _ = r_client
                    .post(&reciprocal_url)
                    .json(&serde_json::json!({
                        "ip": my_ip,
                        "port": my_port,
                        "reciprocal": false
                    }))
                    .send()
                    .await;
            });

            discovered.push(node);
        }
    }

    discovered
}

/// POST /api/v1/peers/rescan - 手动或前端触发的全局局域网扫描
pub async fn rescan_peers(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<Vec<NodeInfo>>> {
    let _ = scan_local_subnet(&state).await;
    let peers = state.peers.get_peers();
    Json(ApiResponse::ok(peers))
}

/// 移除/遗忘指定对端节点（同时从内存与 SQLite 中彻底清除）
pub async fn remove_peer_handler(
    State(state): State<Arc<DaemonState>>,
    axum::extract::Path(peer_id): axum::extract::Path<String>,
) -> (axum::http::StatusCode, Json<ApiResponse<bool>>) {
    state.peers.remove_peer(&peer_id);
    let _ = state.ws_sender.send(mesh_protocol::ws::WsServerMessage::PeerLost {
        node_id: peer_id.clone(),
    });
    (axum::http::StatusCode::OK, Json(ApiResponse::ok(true)))
}
