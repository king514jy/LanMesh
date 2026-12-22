use std::net::IpAddr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedNetwork {
    pub primary_ip: String,
    pub candidate_ips: Vec<String>,
    pub physical_mac: String,
    pub interface_name: String,
}

pub struct NetworkResolver;

impl NetworkResolver {
    /// Determines whether an interface name suggests it is a virtual or tunnel adapter.
    pub fn is_virtual_interface(name: &str) -> bool {
        let lower = name.to_lowercase();
        const VIRTUAL_KEYWORDS: &[&str] = &[
            "vethernet",
            "virtual",
            "vbox",
            "vmnet",
            "vmware",
            "hyper-v",
            "docker",
            "podman",
            "br-",
            "cni",
            "flannel",
            "wintun",
            "tun",
            "tap",
            "mihomo",
            "clash",
            "sing-box",
            "singbox",
            "meta",
            "dae",
            "tailscale",
            "zerotier",
            "wireguard",
            "openvpn",
            "vpn",
            "cisco",
            "anyconnect",
            "globalprotect",
            "fortinet",
            "sangfor",
            "easyconnect",
            "npcap",
            "pcap",
            "bluetooth",
            "蓝牙",
            "loopback",
            "pseudo",
            "teredo",
            "isatap",
            "6to4",
            "wsldataproxy",
            "bridge",
            "wan miniport",
            "miniport",
            "wifi direct",
            "wi-fi direct",
            "p2p",
            "packet scheduler",
        ];

        VIRTUAL_KEYWORDS.iter().any(|&kw| lower.contains(kw))
    }

    /// Determines whether an IP address is unsuitable for LAN communication.
    pub fn is_blacklisted_ip(ip: &IpAddr) -> bool {
        if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() {
            return true;
        }

        match ip {
            IpAddr::V4(v4) => {
                let octets = v4.octets();
                // 169.254.0.0/16 (APIPA link-local auto-ip)
                if octets[0] == 169 && octets[1] == 254 {
                    return true;
                }
                // 198.18.0.0/15 (Network benchmark / TUN fake-ip used by Clash / Mihomo / Sing-box)
                if octets[0] == 198 && (octets[1] == 18 || octets[1] == 19) {
                    return true;
                }
                // 100.64.0.0/10 (Carrier-Grade NAT / Tailscale virtual IP range RFC 6598: 100.64.0.0 - 100.127.255.255)
                if octets[0] == 100 && (octets[1] >= 64 && octets[1] <= 127) {
                    return true;
                }
                // 192.168.56.0/24 (VirtualBox default Host-Only network)
                if octets[0] == 192 && octets[1] == 168 && octets[2] == 56 {
                    return true;
                }
                false
            }
            IpAddr::V6(v6) => {
                let segments = v6.segments();
                // Discard IPv6 discard prefix 100::/64
                if segments[0] == 0x0100 {
                    return true;
                }
                false
            }
        }
    }

    /// Calculates a priority score for an interface + IP combination.
    /// Higher score = more likely to be a genuine physical LAN endpoint.
    pub fn score_candidate(name: &str, ip: &IpAddr) -> i32 {
        let mut score = 0;

        let is_virtual = Self::is_virtual_interface(name);
        if is_virtual {
            score -= 500;
        }

        let lower = name.to_lowercase();
        if lower.contains("以太网")
            || lower.contains("ethernet")
            || lower.contains("wlan")
            || lower.contains("wi-fi")
            || lower.contains("wifi")
            || lower.contains("eth")
            || lower.contains("en0")
            || lower.contains("wlan0")
        {
            score += 50;
        }

        match ip {
            IpAddr::V4(v4) => {
                score += 50; // IPv4 preferred for local consumer LAN discovery
                let octets = v4.octets();
                if octets[0] == 192 && octets[1] == 168 {
                    score += 40; // 192.168.0.0/16 is primary home/office LAN
                } else if octets[0] == 10 {
                    score += 30; // 10.0.0.0/8
                } else if octets[0] == 172 && (16..=31).contains(&octets[1]) {
                    // 172.16.0.0/12 is often used by WSL2/Docker default NAT switches
                    if is_virtual {
                        score -= 200;
                    } else {
                        score += 20;
                    }
                }
            }
            IpAddr::V6(v6) => {
                // IPv6 link-local (fe80::)
                if v6.octets()[0] == 0xfe && (v6.octets()[1] & 0xc0) == 0x80 {
                    score += 5;
                } else {
                    score += 20; // Global / ULA IPv6
                }
            }
        }

        score
    }

    /// Intelligently resolves the optimal physical network interface, primary LAN IP,
    /// prioritized candidate IPs, and matching hardware MAC address.
    pub fn resolve() -> ResolvedNetwork {
        let mut candidates: Vec<(String, IpAddr, i32)> = Vec::new();

        if let Ok(interfaces) = local_ip_address::list_afinet_netifas() {
            for (name, ip) in interfaces {
                if Self::is_blacklisted_ip(&ip) {
                    continue;
                }
                let score = Self::score_candidate(&name, &ip);
                candidates.push((name, ip, score));
            }
        }

        // Sort descending by score
        candidates.sort_by(|a, b| b.2.cmp(&a.2));

        // Separate physical candidates (score >= 0) from virtual/VPN candidates
        let physical_candidates: Vec<&(String, IpAddr, i32)> = candidates.iter().filter(|c| c.2 >= 0).collect();

        if let Some(best) = physical_candidates.first() {
            let (best_name, best_ip, best_score) = *best;
            tracing::debug!(
                "NetworkResolver selected physical primary interface [{}] ({}) with score {}",
                best_name,
                best_ip,
                best_score
            );

            let primary_ip = best_ip.to_string();

            // Collect unique candidate IPs from physical adapters only
            let mut candidate_ips = Vec::new();
            for c in &physical_candidates {
                let ip_str = c.1.to_string();
                if !candidate_ips.contains(&ip_str) {
                    candidate_ips.push(ip_str);
                }
            }

            // Find physical MAC matching the primary interface
            let physical_mac = Self::resolve_mac_for_interface(best_name);

            ResolvedNetwork {
                primary_ip,
                candidate_ips,
                physical_mac,
                interface_name: best_name.clone(),
            }
        } else if let Some((best_name, best_ip, best_score)) = candidates.first() {
            // Fallback when no purely physical interfaces are available (e.g. strict VM or test sandbox)
            tracing::debug!(
                "NetworkResolver falling back to virtual interface [{}] ({}) with score {}",
                best_name,
                best_ip,
                best_score
            );

            let primary_ip = best_ip.to_string();
            let mut candidate_ips = Vec::new();
            for (_, ip, _) in &candidates {
                let ip_str = ip.to_string();
                if !candidate_ips.contains(&ip_str) {
                    candidate_ips.push(ip_str);
                }
            }

            let physical_mac = Self::resolve_mac_for_interface(best_name);

            ResolvedNetwork {
                primary_ip,
                candidate_ips,
                physical_mac,
                interface_name: best_name.clone(),
            }
        } else {
            // Absolute fallback when no interfaces are detected (e.g. offline/loopback only)
            let fallback_mac = mac_address::get_mac_address()
                .ok()
                .flatten()
                .map(|m| m.to_string())
                .unwrap_or_else(|| "00:00:00:00:00:00".to_string());

            ResolvedNetwork {
                primary_ip: "127.0.0.1".to_string(),
                candidate_ips: vec!["127.0.0.1".to_string()],
                physical_mac: fallback_mac,
                interface_name: "loopback".to_string(),
            }
        }
    }

    /// Resolves the MAC address for a specific network interface,
    /// falling back to general MAC detection if not directly queryable.
    pub fn resolve_mac_for_interface(interface_name: &str) -> String {
        if let Ok(Some(mac)) = mac_address::mac_address_by_name(interface_name) {
            let bytes = mac.bytes();
            if bytes != [0, 0, 0, 0, 0, 0] && bytes != [0xff, 0xff, 0xff, 0xff, 0xff, 0xff] {
                return mac.to_string();
            }
        }

        // Fallback to general MAC
        mac_address::get_mac_address()
            .ok()
            .flatten()
            .map(|m| m.to_string())
            .unwrap_or_else(|| "00:00:00:00:00:00".to_string())
    }

    /// 解析局域网内指定 IPv4 地址对应的物理 MAC 地址 (通过 ARP 查询)
    pub fn resolve_remote_mac(ip: std::net::Ipv4Addr) -> Option<String> {
        #[cfg(windows)]
        {
            #[link(name = "iphlpapi")]
            extern "system" {
                fn SendARP(
                    dest_ip: u32,
                    src_ip: u32,
                    p_mac_addr: *mut u8,
                    phy_addr_len: *mut u32,
                ) -> u32;
            }

            let mut mac: [u8; 6] = [0; 6];
            let mut len: u32 = 6;
            let dest_ip = u32::from_ne_bytes(ip.octets());
            let ret = unsafe {
                SendARP(dest_ip, 0, mac.as_mut_ptr(), &mut len)
            };

            if ret == 0 && len == 6 {
                if mac != [0, 0, 0, 0, 0, 0] && mac != [0xff, 0xff, 0xff, 0xff, 0xff, 0xff] {
                    return Some(format!(
                        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                        mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
                    ));
                }
            }
            None
        }
        #[cfg(not(windows))]
        {
            #[cfg(target_os = "linux")]
            {
                if let Ok(content) = std::fs::read_to_string("/proc/net/arp") {
                    let ip_str = ip.to_string();
                    for line in content.lines().skip(1) {
                        let parts: Vec<&str> = line.split_whitespace().collect();
                        if parts.len() >= 4 && parts[0] == ip_str {
                            let mac = parts[3].to_uppercase();
                            if mac != "00:00:00:00:00:00" && mac != "FF:FF:FF:FF:FF:FF" {
                                return Some(mac);
                            }
                        }
                    }
                }
            }
            None
        }
    }

    /// Returns true if the IP string is suitable for direct HTTP probing (excludes loopback,
    /// blacklisted virtual/TUN ranges, and IPv6 link-local `fe80::/10` which lack scope IDs in URLs).
    pub fn is_routable_http_ip(ip_str: &str) -> bool {
        let Ok(ip) = ip_str.trim().parse::<IpAddr>() else {
            return false;
        };
        if Self::is_blacklisted_ip(&ip) {
            return false;
        }
        if let IpAddr::V6(v6) = ip {
            if (v6.segments()[0] & 0xffc0) == 0xfe80 {
                return false;
            }
        }
        true
    }

    /// Sorts and filters remote IPs received via mDNS to find the optimal contact IP.
    pub fn prioritize_remote_ips(remote_ips: &[String]) -> Vec<String> {
        let mut parsed: Vec<(IpAddr, i32)> = Vec::new();
        for s in remote_ips {
            if let Ok(ip) = s.parse::<IpAddr>() {
                if Self::is_blacklisted_ip(&ip) {
                    continue;
                }
                // When we don't know the remote interface name, score based purely on IP subnet
                let score = Self::score_candidate("", &ip);
                parsed.push((ip, score));
            }
        }

        parsed.sort_by(|a, b| b.1.cmp(&a.1));
        parsed.into_iter().map(|(ip, _)| ip.to_string()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_virtual_interface_detection() {
        assert!(NetworkResolver::is_virtual_interface("vEthernet (Default Switch)"));
        assert!(NetworkResolver::is_virtual_interface("Mihomo"));
        assert!(NetworkResolver::is_virtual_interface("VMware Network Adapter VMnet1"));
        assert!(NetworkResolver::is_virtual_interface("VirtualBox Host-Only Network"));
        assert!(NetworkResolver::is_virtual_interface("Loopback Pseudo-Interface 1"));
        assert!(NetworkResolver::is_virtual_interface("蓝牙网络连接"));

        assert!(!NetworkResolver::is_virtual_interface("以太网"));
        assert!(!NetworkResolver::is_virtual_interface("WLAN"));
        assert!(!NetworkResolver::is_virtual_interface("Ethernet"));
        assert!(!NetworkResolver::is_virtual_interface("en0"));
        assert!(!NetworkResolver::is_virtual_interface("eth0"));
    }

    #[test]
    fn test_blacklisted_ip() {
        assert!(NetworkResolver::is_blacklisted_ip(&"127.0.0.1".parse().unwrap()));
        assert!(NetworkResolver::is_blacklisted_ip(&"169.254.1.2".parse().unwrap()));
        assert!(NetworkResolver::is_blacklisted_ip(&"198.18.0.1".parse().unwrap()));
        assert!(NetworkResolver::is_blacklisted_ip(&"198.19.10.5".parse().unwrap()));
        assert!(NetworkResolver::is_blacklisted_ip(&"100.64.0.1".parse().unwrap()));
        assert!(NetworkResolver::is_blacklisted_ip(&"100.100.5.20".parse().unwrap()));
        assert!(NetworkResolver::is_blacklisted_ip(&"192.168.56.1".parse().unwrap()));

        assert!(!NetworkResolver::is_blacklisted_ip(&"192.168.1.9".parse().unwrap()));
        assert!(!NetworkResolver::is_blacklisted_ip(&"10.0.0.2".parse().unwrap()));
        assert!(!NetworkResolver::is_blacklisted_ip(&"172.20.1.1".parse().unwrap()));
    }

    #[test]
    fn test_is_routable_http_ip() {
        assert!(NetworkResolver::is_routable_http_ip("192.168.1.8"));
        assert!(NetworkResolver::is_routable_http_ip("10.0.0.5"));
        assert!(NetworkResolver::is_routable_http_ip("240e:39c:e32:7aa0::1"));

        assert!(!NetworkResolver::is_routable_http_ip("127.0.0.1"));
        assert!(!NetworkResolver::is_routable_http_ip("198.18.0.1"));
        assert!(!NetworkResolver::is_routable_http_ip("fe80::1"));
        assert!(!NetworkResolver::is_routable_http_ip("fe80::91e9:e9b0:c8ff:c98b"));
        assert!(!NetworkResolver::is_routable_http_ip("not-an-ip"));
    }

    #[test]
    fn test_real_system_resolution() {
        let res = NetworkResolver::resolve();
        println!("Resolved Primary IP: {}", res.primary_ip);
        println!("Resolved Candidate IPs: {:?}", res.candidate_ips);
        println!("Resolved Interface: {}", res.interface_name);
        println!("Resolved Physical MAC: {}", res.physical_mac);

        // On this real host, it should resolve to 192.168.1.9 and NOT Mihomo 198.18.0.1!
        assert_ne!(res.primary_ip, "198.18.0.1");
        assert_ne!(res.primary_ip, "127.0.0.1");
        assert!(!res.physical_mac.is_empty());
        assert_ne!(res.physical_mac, "00:00:00:00:00:00");
    }
}
