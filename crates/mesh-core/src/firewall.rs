use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FirewallStatus {
    pub is_windows: bool,
    pub allowed: bool,
    pub has_private: bool,
    pub has_public: bool,
    pub reason: String,
}

pub struct FirewallManager;

impl FirewallManager {
    #[cfg(windows)]
    pub fn check_status() -> FirewallStatus {
        use winreg::enums::*;
        use winreg::RegKey;

        let exe_path = match std::env::current_exe() {
            Ok(p) => p.to_string_lossy().to_string(),
            Err(_) => "lan-mesh-daemon.exe".to_string(),
        };
        let exe_lower = exe_path.to_lowercase().replace('/', "\\");
        let exe_filename = std::path::Path::new(&exe_path)
            .file_name()
            .map(|f| f.to_string_lossy().to_lowercase())
            .unwrap_or_else(|| "lan-mesh-daemon.exe".to_string());

        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        let path = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";
        let rules_key = match hklm.open_subkey_with_flags(path, KEY_READ) {
            Ok(k) => k,
            Err(e) => {
                // 若读取受限则放行，避免误报
                return FirewallStatus {
                    is_windows: true,
                    allowed: true,
                    has_private: true,
                    has_public: true,
                    reason: format!("无法读取防火墙注册表: {}", e),
                };
            }
        };

        let mut has_private = false;
        let mut has_public = false;
        let mut found_any_rule = false;

        for val in rules_key.enum_values().flatten() {
            let data = val.1.to_string();
            let data_lower = data.to_lowercase();

            // 匹配入站 + 允许 + 激活规则
            if !data.contains("|Dir=In|") || !data.contains("|Action=Allow|") || !data.contains("|Active=TRUE|") {
                continue;
            }

            // 匹配程序路径或程序名或 LanMesh
            let matches_app = data_lower.contains(&exe_lower)
                || data_lower.contains(&exe_filename)
                || (data.contains("|Name=LanMesh") || data.contains("|Name=lan-mesh"));

            if matches_app {
                found_any_rule = true;

                // Windows 防火墙规则 Profile 解析:
                // 若未指定 Profile=，代表默认作用于所有 Profile（Any）
                let has_profile_spec = data.contains("|Profile=");
                let p_private = data.contains("|Profile=Private|") || !has_profile_spec;
                let p_public = data.contains("|Profile=Public|") || !has_profile_spec;

                if p_private {
                    has_private = true;
                }
                if p_public {
                    has_public = true;
                }
            }
        }

        if !found_any_rule {
            FirewallStatus {
                is_windows: true,
                allowed: false,
                has_private: false,
                has_public: false,
                reason: "未找到 Windows 防火墙入站规则，局域网对端可能无法发现或连接本机".to_string(),
            }
        } else if !has_private {
            FirewallStatus {
                is_windows: true,
                allowed: false,
                has_private: false,
                has_public,
                reason: "Windows 防火墙仅放行了公用网络，未放行专用网络(局域网)，导致局域网设备无法连接".to_string(),
            }
        } else {
            FirewallStatus {
                is_windows: true,
                allowed: true,
                has_private: true,
                has_public,
                reason: "防火墙已正确允许专用网络入站".to_string(),
            }
        }
    }

    #[cfg(not(windows))]
    pub fn check_status() -> FirewallStatus {
        FirewallStatus {
            is_windows: false,
            allowed: true,
            has_private: true,
            has_public: true,
            reason: "非 Windows 平台，无需此项检查".to_string(),
        }
    }

    #[cfg(windows)]
    pub fn request_authorization() -> anyhow::Result<()> {
        let exe_path = std::env::current_exe()?;
        let exe_str = exe_path.to_string_lossy().replace('/', "\\");

        // 拼接 PowerShell 命令：清理旧规则并添加 profile=any 的全新规则
        let mut netsh_commands = format!(
            "netsh advfirewall firewall delete rule name=\"LanMesh Daemon\"; netsh advfirewall firewall add rule name=\"LanMesh Daemon\" dir=in action=allow program=\"{}\" profile=any enable=yes",
            exe_str
        );

        if let Some(parent) = exe_path.parent() {
            let desktop_exe = parent.join("LanMesh.exe");
            if desktop_exe.exists() {
                let desktop_str = desktop_exe.to_string_lossy().replace('/', "\\");
                netsh_commands.push_str(&format!(
                    "; netsh advfirewall firewall delete rule name=\"LanMesh Desktop\"; netsh advfirewall firewall add rule name=\"LanMesh Desktop\" dir=in action=allow program=\"{}\" profile=any enable=yes",
                    desktop_str
                ));
            }
        }

        // 通过 powershell 唤起 UAC 提权执行 netsh
        let ps_script = format!(
            "Start-Process cmd -ArgumentList '/c \"{}\"' -Verb RunAs -WindowStyle Hidden -Wait",
            netsh_commands.replace('"', "\\\"")
        );

        let status = std::process::Command::new("powershell")
            .args(&["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps_script])
            .status()?;

        if status.success() {
            Ok(())
        } else {
            anyhow::bail!("防火墙提权授权未完成或被取消")
        }
    }

    #[cfg(not(windows))]
    pub fn request_authorization() -> anyhow::Result<()> {
        Ok(())
    }
}
