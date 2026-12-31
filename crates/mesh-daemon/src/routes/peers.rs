use crate::state::DaemonState;
use axum::{extract::State, response::Json};
use mesh_protocol::capability::NodeInfo;
use mesh_protocol::rest::ApiResponse;
use std::collections::HashMap;
use std::sync::Arc;

const PEER_ONLINE_WINDOW_MS: i64 = 120_000;

fn stable_peer_identity(peer: &NodeInfo) -> String {
    if !peer.mac_address.is_empty() && peer.mac_address != "00:00:00:00:00:00" {
        format!("{}:{}", peer.mac_address.to_ascii_lowercase(), peer.port)
    } else {
        peer.node_id.clone()
    }
}

fn sort_peers_stably(peers: &mut [NodeInfo], now_ms: i64) {
    peers.sort_by(|a, b| {
        let a_online = now_ms.saturating_sub(a.last_seen_unix_ms) < PEER_ONLINE_WINDOW_MS;
        let b_online = now_ms.saturating_sub(b.last_seen_unix_ms) < PEER_ONLINE_WINDOW_MS;

        b_online
            .cmp(&a_online)
            .then_with(|| a.name.trim().to_lowercase().cmp(&b.name.trim().to_lowercase()))
            .then_with(|| stable_peer_identity(a).cmp(&stable_peer_identity(b)))
            .then_with(|| a.node_id.cmp(&b.node_id))
    });
}

pub fn collect_unique_peers(state: &DaemonState) -> Vec<NodeInfo> {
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

    let mut result: Vec<NodeInfo> = unique_peers.into_values().collect();
    sort_peers_stably(&mut result, chrono::Utc::now().timestamp_millis());
    result
}

pub async fn list_peers(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<Vec<NodeInfo>>> {
    Json(ApiResponse::ok(collect_unique_peers(&state)))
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
    pub candidate_ips: Option<Vec<String>>,
    pub reciprocal: Option<bool>,
}

fn format_http_host(ip: &str) -> String {
    if ip.contains(':') && !ip.starts_with('[') {
        format!("[{}]", ip)
    } else {
        ip.to_string()
    }
}

fn filter_routable_candidates(candidates: &[String]) -> Vec<String> {
    let mut v4 = Vec::new();
    let mut v6 = Vec::new();
    for c in candidates {
        let trimmed = c.trim();
        if trimmed.is_empty() || !mesh_core::NetworkResolver::is_routable_http_ip(trimmed) {
            continue;
        }
        if trimmed.contains(':') {
            if !v6.contains(&trimmed.to_string()) {
                v6.push(trimmed.to_string());
            }
        } else if !v4.contains(&trimmed.to_string()) {
            v4.push(trimmed.to_string());
        }
    }
    v4.extend(v6);
    v4
}

fn purge_stale_peers_at_endpoint(state: &DaemonState, ip: &str, port: u16, active_node_id: &str) {
    for old in state.peers.get_peers() {
        if old.node_id != active_node_id && old.port == port && old.ip == ip {
            state.peers.remove_peer(&old.node_id);
        }
    }
}

/// Sends a dedicated reciprocal announcement to a peer so it immediately discovers this node.
pub fn send_reciprocal_announce(
    target_ip: String,
    target_port: u16,
    local_ip: String,
    local_port: u16,
    local_candidates: Vec<String>,
) {
    let filtered_candidates = filter_routable_candidates(&local_candidates);
    tokio::spawn(async move {
        let client = reqwest::Client::builder()
            .no_proxy()
            .pool_max_idle_per_host(0)
            .connect_timeout(std::time::Duration::from_millis(1200))
            .timeout(std::time::Duration::from_millis(3000))
            .build()
            .unwrap_or_default();
        let target_host = format_http_host(&target_ip);
        let target_url = format!("http://{}:{}/api/v1/peers/connect", target_host, target_port);
        match client
            .post(&target_url)
            .json(&serde_json::json!({
                "ip": local_ip,
                "port": local_port,
                "candidate_ips": filtered_candidates,
                "reciprocal": false
            }))
            .send()
            .await
        {
            Ok(resp) if !resp.status().is_success() => {
                tracing::warn!(
                    "[LAN_INTERACTION] Reciprocal announce to {}:{} failed: HTTP {}",
                    target_ip,
                    target_port,
                    resp.status()
                );
            }
            Err(e) => {
                tracing::warn!(
                    "[LAN_INTERACTION] Reciprocal announce to {}:{} failed: {}",
                    target_ip,
                    target_port,
                    e
                );
            }
            Ok(_) => {}
        }
    });
}

/// 手动通过 IP 与端口连接对端节点（解决 AP 隔离 / 跨网段组播丢失问题）
pub async fn connect_peer(
    State(state): State<Arc<DaemonState>>,
    axum::extract::ConnectInfo(remote_addr): axum::extract::ConnectInfo<std::net::SocketAddr>,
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

    let (ip_str, specified_port) = if raw_target.starts_with('[') {
        if let Some((bracketed, rest)) = raw_target.split_once(']') {
            let port = rest.strip_prefix(':').and_then(|p| p.trim().parse::<u16>().ok());
            (bracketed.trim_start_matches('[').trim().to_string(), port.or(payload.port))
        } else {
            (raw_target, payload.port)
        }
    } else if raw_target.matches(':').count() == 1 {
        if let Some((ip_part, port_part)) = raw_target.split_once(':') {
            (ip_part.trim().to_string(), port_part.trim().parse::<u16>().ok())
        } else {
            (raw_target, payload.port)
        }
    } else {
        (raw_target, payload.port)
    };

    if ip_str.is_empty() {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(ApiResponse::err(400, "请输入有效的 IP 地址")),
        );
    }

    let mut target_ips: Vec<String> = Vec::new();
    if mesh_core::NetworkResolver::is_routable_http_ip(&ip_str) || !ip_str.contains(':') {
        target_ips.push(ip_str.clone());
    }
    let remote_ip = remote_addr.ip();
    if !remote_ip.is_loopback() {
        let remote_ip_str = remote_ip.to_string();
        if mesh_core::NetworkResolver::is_routable_http_ip(&remote_ip_str) && !target_ips.contains(&remote_ip_str) {
            target_ips.push(remote_ip_str);
        }
    }
    if let Some(ref cands) = payload.candidate_ips {
        for cand in filter_routable_candidates(cands) {
            if !target_ips.contains(&cand) {
                target_ips.push(cand);
            }
        }
    }
    if target_ips.is_empty() {
        target_ips.push(ip_str.clone());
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
        .pool_max_idle_per_host(0)
        .connect_timeout(std::time::Duration::from_millis(1200))
        .timeout(std::time::Duration::from_millis(2500))
        .build()
        .unwrap_or_default();

    let (local_id, local_port, local_mac, local_ip, local_candidates) = {
        let cfg = state.config.lock().unwrap();
        let ni = cfg.to_node_info();
        (cfg.node_id.clone(), cfg.port, ni.mac_address, ni.ip, ni.candidate_ips)
    };

    let mut discovered_node: Option<NodeInfo> = None;
    let mut port_errors: Vec<String> = Vec::new();

    'outer: for target_ip in &target_ips {
        let target_host = format_http_host(target_ip);
        for &p in &candidate_ports {
            let url = format!("http://{}:{}/api/v1/node", target_host, p);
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
                            ni.ip = target_ip.clone();
                            ni.port = p;
                            ni.candidate_ips.retain(|c| c != target_ip);
                            ni.candidate_ips.insert(0, target_ip.clone());
                            ni.last_seen_unix_ms = chrono::Utc::now().timestamp_millis();

                            purge_stale_peers_at_endpoint(&state, target_ip, p, &ni.node_id);
                            state.peers.upsert_peer(ni.clone());
                            let _ = state.ws_sender.send(mesh_protocol::ws::WsServerMessage::PeerDiscovered(ni.clone()));
                            discovered_node = Some(ni);
                            break 'outer;
                        }
                    } else {
                        port_errors.push(format!("{}:{} 返回了非预期响应体", target_ip, p));
                    }
                }
                Ok(resp) => {
                    port_errors.push(format!("{}:{} 返回 HTTP {}", target_ip, p, resp.status()));
                }
                Err(e) => {
                    let mut causes = vec![e.to_string()];
                    let mut src = std::error::Error::source(&e);
                    while let Some(cause) = src {
                        causes.push(cause.to_string());
                        src = cause.source();
                    }
                    port_errors.push(format!("{}:{} -> {}", target_ip, p, causes.join(" | caused by: ")));
                }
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
            send_reciprocal_announce(
                node.ip.clone(),
                node.port,
                local_ip,
                local_port,
                local_candidates,
            );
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

/// 并发扫描已知节点与本机所有网卡所在的局域网 /24 C段，自动嗅探在线的 LanMesh 节点并实现 IP 漂移自愈与双向配对
pub async fn scan_local_subnet(state: &Arc<DaemonState>) -> Vec<NodeInfo> {
    static SCAN_LOCK: std::sync::OnceLock<tokio::sync::Mutex<()>> = std::sync::OnceLock::new();
    let _guard = SCAN_LOCK.get_or_init(|| tokio::sync::Mutex::new(())).lock().await;

    let (local_id, local_port, local_mac, local_ip, candidate_ips) = {
        let cfg = state.config.lock().unwrap();
        let ni = cfg.to_node_info();
        (cfg.node_id.clone(), cfg.port, ni.mac_address, ni.ip, ni.candidate_ips)
    };

    let mut discovered: Vec<NodeInfo> = Vec::new();
    // Maps node_id -> (chosen_ip, peer_preferred_ip) so dual-NIC secondary IPs don't overwrite primary IP
    let mut discovered_nodes: HashMap<String, (String, String)> = HashMap::new();

    // Helper to record a discovered peer without letting secondary NICs overwrite its preferred IP
    let mut record_discovered = |old_node_id: Option<String>, target_ip: String, mut node: NodeInfo| {
        let peer_preferred_ip = node.ip.clone();
        if let Some(ref old_id) = old_node_id {
            if &node.node_id != old_id {
                state.peers.remove_peer(old_id);
            }
        }
        purge_stale_peers_at_endpoint(state, &target_ip, node.port, &node.node_id);

        if let Some((prev_ip, prev_preferred)) = discovered_nodes.get(&node.node_id).cloned() {
            let should_upgrade = target_ip == peer_preferred_ip && prev_ip != prev_preferred;
            if let Some(existing) = discovered.iter_mut().find(|p| p.node_id == node.node_id) {
                if !existing.candidate_ips.contains(&target_ip) {
                    existing.candidate_ips.push(target_ip.clone());
                }
                if should_upgrade {
                    existing.ip = target_ip.clone();
                    existing.candidate_ips.retain(|c| c != &target_ip);
                    existing.candidate_ips.insert(0, target_ip.clone());
                    state.peers.upsert_peer(existing.clone());
                    let _ = state.ws_sender.send(mesh_protocol::ws::WsServerMessage::PeerDiscovered(existing.clone()));
                    discovered_nodes.insert(node.node_id.clone(), (target_ip, peer_preferred_ip));
                } else {
                    state.peers.upsert_peer(existing.clone());
                }
            }
            return;
        }

        node.ip = target_ip.clone();
        node.candidate_ips.retain(|c| c != &target_ip);
        node.candidate_ips.insert(0, target_ip.clone());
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
        send_reciprocal_announce(
            node.ip.clone(),
            node.port,
            local_ip.clone(),
            local_port,
            candidate_ips.clone(),
        );
        discovered_nodes.insert(node.node_id.clone(), (target_ip, peer_preferred_ip));
        discovered.push(node);
    };

    // 1. 先直接探活已知缓存节点（使用更充足的超时，确保跨休眠/更换节点ID后立即刷新在线状态）
    let known_probe_client = reqwest::Client::builder()
        .no_proxy()
        .pool_max_idle_per_host(0)
        .connect_timeout(std::time::Duration::from_millis(800))
        .timeout(std::time::Duration::from_millis(1800))
        .build()
        .unwrap_or_default();

    let known_peers: Vec<NodeInfo> = state
        .peers
        .get_peers()
        .into_iter()
        .filter(|p| {
            !(p.node_id == local_id
                || (!local_mac.is_empty() && local_mac != "00:00:00:00:00:00" && p.mac_address == local_mac && p.port == local_port))
        })
        .collect();

    use futures_util::StreamExt;
    let mut known_stream = futures_util::stream::iter(known_peers)
        .map(|cached_peer| {
            let client = known_probe_client.clone();
            async move {
                let mut ips = Vec::new();
                if mesh_core::NetworkResolver::is_routable_http_ip(&cached_peer.ip) {
                    ips.push(cached_peer.ip.clone());
                }
                for cand in filter_routable_candidates(&cached_peer.candidate_ips) {
                    if !cand.contains(':') && !ips.contains(&cand) {
                        ips.push(cand);
                    }
                }
                for target_ip in ips {
                    let host = format_http_host(&target_ip);
                    let url = format!("http://{}:{}/api/v1/node", host, cached_peer.port);
                    if let Ok(resp) = client.get(&url).send().await {
                        if resp.status().is_success() {
                            if let Ok(api_res) = resp.json::<ApiResponse<NodeInfo>>().await {
                                if let Some(mut node) = api_res.data {
                                    node.port = cached_peer.port;
                                    return Some((cached_peer.node_id, target_ip, node));
                                }
                            }
                        }
                    }
                }
                None
            }
        })
        .buffer_unordered(32);

    while let Some(res) = known_stream.next().await {
        if let Some((old_node_id, target_ip, node)) = res {
            let is_self = node.node_id == local_id
                || (!local_mac.is_empty() && local_mac != "00:00:00:00:00:00" && node.mac_address == local_mac && node.port == local_port);
            if is_self {
                continue;
            }
            record_discovered(Some(old_node_id), target_ip, node);
        }
    }

    // 2. 收集本机物理 IPv4 /24 子网前缀，始终把主 IP (`local_ip`) 所在子网排在第一位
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
        return discovered;
    }

    let client = reqwest::Client::builder()
        .no_proxy()
        .pool_max_idle_per_host(0)
        .connect_timeout(std::time::Duration::from_millis(600))
        .timeout(std::time::Duration::from_millis(1200))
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

    let mut stream = futures_util::stream::iter(targets)
        .map(|(ip, port)| {
            let client = client.clone();
            async move {
                let url = format!("http://{}:{}/api/v1/node", ip, port);
                if let Ok(resp) = client.get(&url).send().await {
                    if resp.status().is_success() {
                        if let Ok(api_res) = resp.json::<ApiResponse<NodeInfo>>().await {
                            if let Some(mut node) = api_res.data {
                                node.port = port;
                                return Some((ip, node));
                            }
                        }
                    }
                }
                None
            }
        })
        .buffer_unordered(128);

    while let Some(res) = stream.next().await {
        if let Some((target_ip, node)) = res {
            let is_self = node.node_id == local_id
                || (!local_mac.is_empty() && local_mac != "00:00:00:00:00:00" && node.mac_address == local_mac && node.port == local_port);
            if is_self {
                continue;
            }
            record_discovered(None, target_ip, node);
        }
    }

    tracing::info!(
        "[SUBNET_SCAN] Completed sweep across {:?}, discovered {} active peer(s)",
        prefixes,
        discovered.len()
    );

    discovered
}

/// POST /api/v1/peers/rescan - 手动或前端触发的全局局域网扫描
pub async fn rescan_peers(
    State(state): State<Arc<DaemonState>>,
) -> Json<ApiResponse<Vec<NodeInfo>>> {
    let local_node = {
        let cfg = state.config.lock().unwrap();
        cfg.to_node_info()
    };
    let peers_reg = state.peers.clone();
    if let Ok(Err(e)) = tokio::task::spawn_blocking(move || peers_reg.restart_mdns(&local_node)).await {
        tracing::warn!("[LAN_INTERACTION] Failed to restart mDNS during rescan: {}", e);
    }
    let _ = scan_local_subnet(&state).await;
    Json(ApiResponse::ok(collect_unique_peers(&state)))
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

#[cfg(test)]
mod tests {
    use super::*;
    use mesh_protocol::capability::NodeCapabilities;

    fn make_peer(node_id: &str, name: &str, mac: &str, port: u16, last_seen_unix_ms: i64) -> NodeInfo {
        NodeInfo {
            node_id: node_id.to_string(),
            name: name.to_string(),
            ip: "192.168.1.10".to_string(),
            candidate_ips: vec!["192.168.1.10".to_string()],
            port,
            mac_address: mac.to_string(),
            version: "1.0.0".to_string(),
            os: "windows".to_string(),
            capabilities: NodeCapabilities::default(),
            last_seen_unix_ms,
        }
    }

    #[test]
    fn test_online_peers_keep_stable_order_when_heartbeats_swap() {
        let now_ms = 1_000_000;
        let mut round_one = vec![
            make_peer("node-b", "Beta-PC", "AA:BB:CC:DD:EE:02", 16850, now_ms - 5_000),
            make_peer("node-a", "Alpha-Mac", "AA:BB:CC:DD:EE:01", 16850, now_ms - 10_000),
        ];
        sort_peers_stably(&mut round_one, now_ms);

        let mut round_two = vec![
            make_peer("node-a", "Alpha-Mac", "AA:BB:CC:DD:EE:01", 16850, now_ms - 1_000),
            make_peer("node-b", "Beta-PC", "AA:BB:CC:DD:EE:02", 16850, now_ms - 25_000),
        ];
        sort_peers_stably(&mut round_two, now_ms);

        let ids_one: Vec<&str> = round_one.iter().map(|p| p.node_id.as_str()).collect();
        let ids_two: Vec<&str> = round_two.iter().map(|p| p.node_id.as_str()).collect();
        assert_eq!(ids_one, vec!["node-a", "node-b"]);
        assert_eq!(ids_two, vec!["node-a", "node-b"]);
    }

    #[test]
    fn test_online_peers_sort_before_offline_peers() {
        let now_ms = 1_000_000;
        let mut peers = vec![
            make_peer("offline-a", "AAA-Offline", "AA:BB:CC:DD:EE:01", 16850, now_ms - 180_000),
            make_peer("online-z", "ZZZ-Online", "AA:BB:CC:DD:EE:02", 16850, now_ms - 15_000),
        ];
        sort_peers_stably(&mut peers, now_ms);

        let ids: Vec<&str> = peers.iter().map(|p| p.node_id.as_str()).collect();
        assert_eq!(ids, vec!["online-z", "offline-a"]);
    }

    #[test]
    fn test_identical_names_tie_break_deterministically() {
        let now_ms = 1_000_000;
        let mut peers = vec![
            make_peer("node-2", "Workstation", "AA:BB:CC:DD:EE:FF", 16850, now_ms - 1_000),
            make_peer("node-1", "Workstation", "aa:bb:cc:dd:ee:01", 16850, now_ms - 2_000),
            make_peer("node-3", "Workstation", "", 16850, now_ms - 3_000),
        ];
        sort_peers_stably(&mut peers, now_ms);

        let ids: Vec<&str> = peers.iter().map(|p| p.node_id.as_str()).collect();
        assert_eq!(ids, vec!["node-1", "node-2", "node-3"]);
    }
}
