use anyhow::Result;
use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent, ServiceInfo};
use mesh_protocol::capability::NodeInfo;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use tracing::{info, warn};

pub const MDNS_MESH_SERVICE_TYPE: &str = "_lanmesh._tcp.local.";

/// Truncates a string so that `key_len + 1 + value.len() <= max_entry_bytes`
/// without splitting a multi-byte UTF-8 character.
fn truncate_txt_value(key: &str, value: &str, max_entry_bytes: usize) -> String {
    let max_val_bytes = max_entry_bytes.saturating_sub(key.len() + 1);
    if value.len() <= max_val_bytes {
        return value.to_string();
    }
    let mut end = 0;
    for (idx, ch) in value.char_indices() {
        let next = idx + ch.len_utf8();
        if next > max_val_bytes {
            break;
        }
        end = next;
    }
    value[..end].to_string()
}

/// Builds minimal RFC 6763-compliant mDNS TXT properties (every `key=value` entry <= 255 bytes).
/// Full metadata (`candidate_ips`, `version`, `capabilities`) is exchanged via `/api/v1/node` after matching.
pub fn build_mdns_properties(local_node: &NodeInfo) -> HashMap<String, String> {
    const MAX_TXT_ENTRY_BYTES: usize = 250;
    let mut properties = HashMap::new();

    let mut insert_clamped = |key: &str, val: &str| {
        let clamped = truncate_txt_value(key, val, MAX_TXT_ENTRY_BYTES);
        properties.insert(key.to_string(), clamped);
    };

    insert_clamped("id", &local_node.node_id);
    insert_clamped("name", &local_node.name);
    insert_clamped("ip", &local_node.ip);
    insert_clamped("port", &local_node.port.to_string());
    insert_clamped("mac", &local_node.mac_address);
    insert_clamped("os", &local_node.os);

    properties
}

#[derive(Clone)]
pub struct PeerRegistry {
    peers: Arc<Mutex<HashMap<String, NodeInfo>>>,
    conn: Option<Arc<Mutex<rusqlite::Connection>>>,
    mdns: Arc<Mutex<Option<ServiceDaemon>>>,
}

impl PeerRegistry {
    pub fn new() -> Self {
        Self {
            peers: Arc::new(Mutex::new(HashMap::new())),
            conn: None,
            mdns: Arc::new(Mutex::new(None)),
        }
    }

    pub fn with_db(conn: Arc<Mutex<rusqlite::Connection>>) -> Self {
        let initial_peers = {
            let conn_guard = conn.lock().unwrap();
            crate::db::MeshDatabase::list_persistent_peers(&conn_guard).unwrap_or_default()
        };

        let now = chrono::Utc::now().timestamp_millis();
        let mut map = HashMap::new();
        for p in initial_peers {
            // 保留历史持久化对等设备（最多14天），启动后由后台主动探活巡检器立即验证真实在线状态
            if now - p.last_seen_unix_ms < 14 * 86_400_000 {
                map.insert(p.node_id.clone(), p);
            }
        }

        Self {
            peers: Arc::new(Mutex::new(map)),
            conn: Some(conn),
            mdns: Arc::new(Mutex::new(None)),
        }
    }

    pub fn get_peers(&self) -> Vec<NodeInfo> {
        self.peers.lock().unwrap().values().cloned().collect()
    }

    pub fn get_peer(&self, node_id: &str) -> Option<NodeInfo> {
        self.peers.lock().unwrap().get(node_id).cloned()
    }

    pub fn upsert_peer(&self, mut peer: NodeInfo) {
        // 1. 始终优先立即更新内存状态（无锁/无等待，纳秒级生效，确保局域网心跳实时反映）
        {
            let mut map = self.peers.lock().unwrap();
            // If an older instance from the same host on the same port was restarted with a new UUID,
            // purge the stale node entry so only the active one remains.
            map.retain(|_, old| {
                !(old.mac_address == peer.mac_address && !old.mac_address.is_empty() && old.mac_address != "00:00:00:00:00:00" && old.port == peer.port && old.node_id != peer.node_id)
            });

            // Preserve already-hydrated capabilities/version/candidate_ips if a slim mDNS refresh arrives
            if let Some(existing) = map.get(&peer.node_id) {
                let incoming_caps_empty = peer.capabilities.storage_provider.is_none()
                    && peer.capabilities.compute_worker.is_none()
                    && peer.capabilities.coordinator.is_none()
                    && peer.capabilities.lan_tools.is_none();
                if incoming_caps_empty {
                    peer.capabilities = existing.capabilities.clone();
                }
                if peer.version == "0.1.0" && !existing.version.is_empty() && existing.version != "0.1.0" {
                    peer.version = existing.version.clone();
                }
                for cip in &existing.candidate_ips {
                    if !peer.candidate_ips.contains(cip) {
                        peer.candidate_ips.push(cip.clone());
                    }
                }
            }

            map.insert(peer.node_id.clone(), peer.clone());
        }

        // 2. 异步持久化至 SQLite，非阻塞写入，绝不拖死调用方的探活协程与网络心跳
        if let Some(conn) = &self.conn {
            let conn_clone = conn.clone();
            std::thread::spawn(move || {
                if let Ok(conn_guard) = conn_clone.lock() {
                    // Delete any conflicting older node with same physical mac and port
                    if !peer.mac_address.is_empty() && peer.mac_address != "00:00:00:00:00:00" {
                        let _ = conn_guard.execute(
                            "DELETE FROM peers WHERE mac_address = ?1 AND port = ?2 AND node_id != ?3",
                            rusqlite::params![peer.mac_address, peer.port, peer.node_id],
                        );
                    }
                    let _ = crate::db::MeshDatabase::upsert_peer(&conn_guard, &peer);
                }
            });
        }
    }

    pub fn remove_peer(&self, node_id: &str) -> Option<NodeInfo> {
        if let Some(conn) = &self.conn {
            let conn_guard = conn.lock().unwrap();
            let _ = crate::db::MeshDatabase::delete_peer(&conn_guard, node_id);
        }
        self.peers.lock().unwrap().remove(node_id)
    }

    pub fn start_mdns(
        &self,
        local_node: &NodeInfo,
    ) -> Result<ServiceDaemon> {
        let mdns = ServiceDaemon::new()?;

        // Disable virtual/TUN/blacklisted network interfaces so mDNS only operates on physical LAN adapters
        if let Ok(interfaces) = local_ip_address::list_afinet_netifas() {
            let mut disabled_names = HashSet::new();
            let mut disabled_ips = HashSet::new();
            for (name, ip) in interfaces {
                if crate::net::NetworkResolver::is_virtual_interface(&name) {
                    if disabled_names.insert(name.clone()) {
                        let _ = mdns.disable_interface(IfKind::Name(name));
                    }
                } else if crate::net::NetworkResolver::is_blacklisted_ip(&ip) {
                    if disabled_ips.insert(ip) {
                        let _ = mdns.disable_interface(IfKind::Addr(ip));
                    }
                }
            }
        }

        // 1. Register local service (compact TXT properties; capabilities are fetched via /api/v1/node)
        let instance_name = format!("lanmesh-{}", &local_node.node_id[..8.min(local_node.node_id.len())]);
        let host_name = format!("{}.local.", instance_name);
        let properties = build_mdns_properties(local_node);

        let service_info = ServiceInfo::new(
            MDNS_MESH_SERVICE_TYPE,
            &instance_name,
            &host_name,
            &local_node.ip,
            local_node.port,
            properties,
        )?
        .enable_addr_auto();

        mdns.register(service_info)?;
        info!("mDNS registered local node as {} on port {} (IP: {})", instance_name, local_node.port, local_node.ip);

        // 2. Browse peers
        let receiver = mdns.browse(MDNS_MESH_SERVICE_TYPE)?;
        let self_clone = self.clone();
        let local_id = local_node.node_id.clone();
        let local_mac = local_node.mac_address.clone();
        let local_ip = local_node.ip.clone();
        let local_candidates = local_node.candidate_ips.clone();

        let local_port = local_node.port;

        std::thread::spawn(move || {
            while let Ok(event) = receiver.recv() {
                match event {
                    ServiceEvent::ServiceResolved(info) => {
                        let props = info.get_properties();
                        let peer_id = props.get_property_val_str("id").unwrap_or_default();
                        let peer_port = props
                            .get_property_val_str("port")
                            .and_then(|p| p.parse::<u16>().ok())
                            .unwrap_or(info.get_port());
                        let peer_mac = props
                            .get_property_val_str("mac")
                            .unwrap_or("00:00:00:00:00:00")
                            .to_string();

                        // 过滤无效节点或本机自身（相同 ID）
                        if peer_id.is_empty() || peer_id == local_id {
                            continue;
                        }
                        // 相同物理网卡且相同端口判定为完全相同的本机自身广播，跳过；若端口不同则允许单机自测回环
                        if !local_mac.is_empty() && local_mac != "00:00:00:00:00:00" && peer_mac == local_mac && peer_port == local_port {
                            continue;
                        }

                        let peer_name = props.get_property_val_str("name").unwrap_or("Peer").to_string();
                        let peer_version = props.get_property_val_str("version").unwrap_or("0.1.0").to_string();
                        let peer_os = props.get_property_val_str("os").unwrap_or("unknown").to_string();
                        let caps = props
                            .get_property_val_str("caps")
                            .and_then(|c| serde_json::from_str(&c).ok())
                            .unwrap_or_default();

                        // Collect candidate IPs from both resolved addresses and TXT properties
                        let mut all_candidate_ips: Vec<String> = info
                            .get_addresses()
                            .iter()
                            .map(|ip| ip.to_string())
                            .collect();

                        if let Some(prop_ips) = props.get_property_val_str("ips") {
                            for pip in prop_ips.split(',') {
                                let trimmed = pip.trim().to_string();
                                if !trimmed.is_empty() && !all_candidate_ips.contains(&trimmed) {
                                    all_candidate_ips.push(trimmed);
                                }
                            }
                        }

                        // Intelligently score and prioritize IPs (filtering virtual / blacklisted ones)
                        let sorted_ips = crate::net::NetworkResolver::prioritize_remote_ips(&all_candidate_ips);

                        // If the advertised 'ip' property is a valid non-blacklisted IP, prioritize it
                        let peer_ip = if let Some(adv_ip) = props.get_property_val_str("ip") {
                            if let Ok(parsed) = adv_ip.parse() {
                                if !crate::net::NetworkResolver::is_blacklisted_ip(&parsed) {
                                    adv_ip.to_string()
                                } else {
                                    sorted_ips.first().cloned().unwrap_or_else(|| "127.0.0.1".to_string())
                                }
                            } else {
                                sorted_ips.first().cloned().unwrap_or_else(|| "127.0.0.1".to_string())
                            }
                        } else {
                            sorted_ips.first().cloned().unwrap_or_else(|| "127.0.0.1".to_string())
                        };

                        // 如果 IP 与本机相同且候选 IP 全属于本机网络接口，但端口也完全相同，判定为完全相同的本机自身广播，跳过
                        if (peer_ip == local_ip || local_candidates.contains(&peer_ip))
                            && all_candidate_ips.iter().all(|cip| cip == &local_ip || local_candidates.contains(cip) || cip == "127.0.0.1")
                            && peer_port == local_port
                        {
                            continue;
                        }

                        let peer = NodeInfo {
                            node_id: peer_id.to_string(),
                            name: peer_name,
                            ip: peer_ip,
                            candidate_ips: sorted_ips,
                            port: peer_port,
                            mac_address: peer_mac,
                            version: peer_version,
                            os: peer_os,
                            capabilities: caps,
                            last_seen_unix_ms: chrono::Utc::now().timestamp_millis(),
                        };

                        info!("[LAN_INTERACTION] MDNS_PEER_DISCOVERED: {} [{}] ({}:{}) candidate_ips: {:?}", peer.name, peer.mac_address, peer.ip, peer.port, peer.candidate_ips);
                        if let Some(ref cw) = peer.capabilities.compute_worker {
                            info!(
                                "[COMPUTE_MESH] ★ 局域网探测发现算力代工节点: [{}] ({}:{}) -> GPU: {:?}, VRAM: {:?}MB, 就绪模型: {:?}",
                                peer.name, peer.ip, peer.port, cw.hardware.gpu_name, cw.hardware.vram_mb, cw.installed_models
                            );
                        }
                        self_clone.upsert_peer(peer);
                    }
                    ServiceEvent::ServiceRemoved(_, fullname) => {
                        warn!("[LAN_INTERACTION] MDNS_PEER_REMOVED: {}", fullname);
                    }
                    _ => {}
                }
            }
        });

        Ok(mdns)
    }

    /// Sends a TTL=0 Goodbye packet to gracefully unregister this node from the LAN.
    pub fn unregister_mdns(mdns: &ServiceDaemon, local_node: &NodeInfo) -> Result<()> {
        let instance_name = format!("lanmesh-{}", &local_node.node_id[..8.min(local_node.node_id.len())]);
        let fullname = format!("{}.{}", instance_name, MDNS_MESH_SERVICE_TYPE);
        let _ = mdns.unregister(&fullname);
        info!("mDNS unregister sent goodbye packet for {}", fullname);
        Ok(())
    }

    /// Starts or cleanly restarts the managed mDNS daemon so stale sockets after sleep/wake
    /// or NIC switches are replaced.
    pub fn restart_mdns(&self, local_node: &NodeInfo) -> Result<()> {
        let old = self.mdns.lock().unwrap().take();
        if let Some(old_daemon) = old {
            let _ = Self::unregister_mdns(&old_daemon, local_node);
            let _ = old_daemon.shutdown();
        }
        let daemon = self.start_mdns(local_node)?;
        let raced = self.mdns.lock().unwrap().replace(daemon);
        if let Some(raced_daemon) = raced {
            let _ = Self::unregister_mdns(&raced_daemon, local_node);
            let _ = raced_daemon.shutdown();
        }
        Ok(())
    }

    /// Gracefully unregisters and shuts down the managed mDNS daemon if running.
    pub fn shutdown_mdns(&self, local_node: &NodeInfo) {
        let old = self.mdns.lock().unwrap().take();
        if let Some(old_daemon) = old {
            let _ = Self::unregister_mdns(&old_daemon, local_node);
            let _ = old_daemon.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mesh_protocol::capability::{
        ComputeCapability, HardwareSpec, LanToolsCapability, NodeCapabilities, StorageCapability,
    };

    #[test]
    fn test_mdns_txt_stays_within_rfc6763_255_byte_limit() {
        let node = NodeInfo {
            node_id: "3dfd58c5-567d-4660-9c6f-9b2ec1659c4f".to_string(),
            name: "测试超长中文设备名称用于验证UTF8安全截断边界是否不会触发mDNS长度超限报错".repeat(3),
            ip: "192.168.1.21".to_string(),
            candidate_ips: vec![
                "192.168.1.21".into(),
                "192.168.31.94".into(),
                "10.0.0.5".into(),
                "172.16.0.10".into(),
                "192.168.2.100".into(),
                "192.168.3.100".into(),
                "192.168.4.100".into(),
                "192.168.5.100".into(),
                "192.168.6.100".into(),
                "192.168.7.100".into(),
                "192.168.8.100".into(),
                "240e:39c:e38:7520:1ccd:4218:14ee:9c45".into(),
                "240e:39c:e38:7520:4e4:76d:32d:b1af".into(),
                "fe80::185e:c1c0:4be2:146b".into(),
                "fe80::1".into(),
            ],
            port: 16850,
            mac_address: "1C:F6:4C:5E:7E:6E".to_string(),
            version: "1.0.34".to_string(),
            os: "macos".to_string(),
            capabilities: NodeCapabilities {
                storage_provider: Some(StorageCapability {
                    enabled: true,
                    shares: vec!["/Users/test/Documents".into(), "/Volumes/ExternalDrive/Media".into()],
                    free_space_bytes: Some(500_000_000_000),
                }),
                compute_worker: Some(ComputeCapability {
                    enabled: true,
                    device_type: "metal_gpu".into(),
                    concurrency: 6,
                    battery_saver: false,
                    supported_operators: vec![
                        "pure_text_chunking".into(),
                        "ocr_light".into(),
                        "vlm_doc_parse".into(),
                        "llm_inference".into(),
                    ],
                    hardware: HardwareSpec {
                        cpu_cores: 10,
                        total_memory_mb: 16384,
                        available_memory_mb: 8192,
                        has_gpu: true,
                        gpu_name: Some("Apple M4 (统一内存架构)".into()),
                        vram_mb: Some(16384),
                        os_name: "macOS".into(),
                    },
                    workload_status: "idle_ready".into(),
                    active_jobs: 0,
                    installed_models: vec!["qwen2.5vl:3b".into(), "qwen2.5:7b".into(), "deepseek-r1:8b".into()],
                }),
                coordinator: None,
                lan_tools: Some(LanToolsCapability {
                    clipboard_sync: true,
                    file_transfer: true,
                    kvm_input: true,
                }),
            },
            last_seen_unix_ms: 1797426934723,
        };

        let caps_len = serde_json::to_string(&node.capabilities).unwrap().len();
        assert!(caps_len > 600, "fixture should exceed 255 bytes if serialized");

        let props = build_mdns_properties(&node);
        assert!(!props.contains_key("caps"));
        assert!(!props.contains_key("ips"));
        assert!(!props.contains_key("version"));
        assert_eq!(props.len(), 6);
        for (k, v) in &props {
            assert!(
                k.len() + 1 + v.len() <= 255,
                "TXT entry {}={} exceeds 255 bytes",
                k,
                v
            );
        }

        let service_info = ServiceInfo::new(
            MDNS_MESH_SERVICE_TYPE,
            "lanmesh-3dfd58c5",
            "lanmesh-3dfd58c5.local.",
            &node.ip,
            node.port,
            props,
        );
        assert!(service_info.is_ok(), "ServiceInfo::new failed: {:?}", service_info.err());
    }

    #[test]
    fn test_upsert_peer_preserves_hydrated_capabilities_on_slim_mdns_refresh() {
        let registry = PeerRegistry::new();

        let hydrated = NodeInfo {
            node_id: "peer-1".to_string(),
            name: "MacMini".to_string(),
            ip: "192.168.1.21".to_string(),
            candidate_ips: vec!["192.168.1.21".to_string(), "192.168.31.94".to_string()],
            port: 16850,
            mac_address: "1C:F6:4C:5E:7E:6E".to_string(),
            version: "1.0.34".to_string(),
            os: "macos".to_string(),
            capabilities: NodeCapabilities {
                storage_provider: Some(StorageCapability {
                    enabled: true,
                    shares: vec!["/Users/test/Share".to_string()],
                    free_space_bytes: None,
                }),
                compute_worker: None,
                coordinator: None,
                lan_tools: Some(LanToolsCapability {
                    clipboard_sync: true,
                    file_transfer: true,
                    kvm_input: true,
                }),
            },
            last_seen_unix_ms: 1000,
        };
        registry.upsert_peer(hydrated.clone());

        let slim_mdns = NodeInfo {
            node_id: "peer-1".to_string(),
            name: "MacMini".to_string(),
            ip: "192.168.1.21".to_string(),
            candidate_ips: vec!["192.168.1.21".to_string()],
            port: 16850,
            mac_address: "1C:F6:4C:5E:7E:6E".to_string(),
            version: "0.1.0".to_string(),
            os: "macos".to_string(),
            capabilities: NodeCapabilities::default(),
            last_seen_unix_ms: 2000,
        };
        registry.upsert_peer(slim_mdns);

        let stored = registry.get_peer("peer-1").expect("peer should exist");
        assert_eq!(stored.last_seen_unix_ms, 2000);
        assert_eq!(stored.version, "1.0.34");
        assert_eq!(stored.capabilities, hydrated.capabilities);
        assert!(stored.candidate_ips.contains(&"192.168.31.94".to_string()));
    }
}
