use mesh_protocol::capability::{LanToolsCapability, NodeCapabilities, NodeInfo, StorageCapability};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshConfig {
    pub node_id: String,
    pub node_name: String,
    pub host: String,
    pub port: u16,
    pub data_dir: PathBuf,
    pub shared_directories: Vec<String>,
    pub enable_storage: bool,
    pub enable_compute: bool,
    pub enable_lan_tools: bool,
    pub max_compute_concurrency: u32,
}

/// 获取当前操作系统的物理主机名/计算机名，作为局域网初始节点名称
pub fn resolve_system_device_name() -> String {
    // 1. 优先使用 hostname crate (调用 OS 核心 API: Windows GetComputerNameExW / Unix gethostname)
    if let Ok(name) = hostname::get() {
        if let Ok(s) = name.into_string() {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    // 2. 检查环境变量 COMPUTERNAME (Windows)
    if let Ok(name) = std::env::var("COMPUTERNAME") {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    // 3. 检查环境变量 HOSTNAME (Linux / macOS)
    if let Ok(name) = std::env::var("HOSTNAME") {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    // 4. 降级方案：使用主 IP 地址标记
    let net_res = crate::net::NetworkResolver::resolve();
    format!("Node-{}", net_res.primary_ip)
}

/// 获取操作系统分配的标准应用数据存储目录
/// Windows: %LOCALAPPDATA%\LanMesh (例如 C:\Users\<user>\AppData\Local\LanMesh)
/// macOS: ~/Library/Application Support/LanMesh
/// Linux: ~/.local/share/lanmesh
pub fn resolve_default_data_dir() -> PathBuf {
    if let Some(mut dir) = dirs::data_local_dir() {
        dir.push("LanMesh");
        dir
    } else if let Some(mut home) = dirs::home_dir() {
        home.push(".lanmesh");
        home
    } else {
        PathBuf::from("./data")
    }
}

/// 解析不同环境下的 bin 目录路径（严格兼容开发调试环境与打包生产环境）
pub fn resolve_bin_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    // 0. 优先支持环境变量显式指定 bin 目录 (方便开发调试或定制化部署)
    if let Ok(custom_bin) = std::env::var("LANMESH_BIN_DIR") {
        let p = PathBuf::from(custom_bin);
        if p.exists() {
            dirs.push(p);
        }
    }

    // 1. 调试环境分支 (Debug Mode): 基于工作区/源码仓库结构定位
    #[cfg(debug_assertions)]
    {
        if let Ok(cwd) = std::env::current_dir() {
            let mut curr = Some(cwd.as_path());
            for _ in 0..6 {
                if let Some(p) = curr {
                    let cand = p.join("bin");
                    if cand.exists() {
                        dirs.push(cand);
                    }
                    curr = p.parent();
                } else {
                    break;
                }
            }
        }
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(parent) = exe_path.parent() {
                dirs.push(parent.join("bin"));
            }
        }
    }

    // 2. 生产打包环境分支 (Release Mode): 基于 Tauri 标准打包资源规范定位
    #[cfg(not(debug_assertions))]
    {
        // 最高优先级：用户本地持久化数据目录 <data_dir>/bin（按需下载的 mpv / 完整版 ffmpeg 优先覆盖内置精简版）
        let user_bin = resolve_effective_data_dir().join("bin");
        dirs.push(user_bin);

        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(parent) = exe_path.parent() {
                // Tauri resources 标准注入路径: <exe_dir>/resources/bin
                dirs.push(parent.join("resources").join("bin"));
                // macOS .app bundle 标准资源路径: LanMesh.app/Contents/Resources/bin
                if let Some(grandparent) = parent.parent() {
                    dirs.push(grandparent.join("Resources").join("bin"));
                }
                // 绿色免安装/安装包同级目录: <exe_dir>/bin
                dirs.push(parent.join("bin"));
            }
        }
    }

    dirs
}

/// 解析随应用一起打包的内置插件目录（兼容 Windows 绿色/安装包与 macOS .app Resources）
pub fn resolve_bundled_plugins_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();

    if let Ok(custom_dir) = std::env::var("LANMESH_BUNDLED_PLUGINS_DIR") {
        let p = PathBuf::from(custom_dir);
        if p.exists() {
            dirs.push(p);
        }
    }

    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(parent) = exe_path.parent() {
            // Tauri resources 标准注入路径: <exe_dir>/resources/plugins
            dirs.push(parent.join("resources").join("plugins"));
            // macOS .app bundle 标准资源路径: LanMesh.app/Contents/Resources/plugins
            if let Some(grandparent) = parent.parent() {
                dirs.push(grandparent.join("Resources").join("plugins"));
            }
            // Windows 绿色包/安装包同级目录: <exe_dir>/plugins
            dirs.push(parent.join("plugins"));
        }
    }

    dirs
}

/// 查找指定可执行文件（优先应用内打包的 bin 目录，次之系统 PATH）
pub fn find_binary(binary_name: &str) -> Option<PathBuf> {
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let full_name = if binary_name.ends_with(".exe") || !cfg!(windows) {
        binary_name.to_string()
    } else {
        format!("{}{}", binary_name, ext)
    };

    // 1. 优先从打包资源与 bin 目录中检索
    let stem = binary_name.trim_end_matches(".exe");
    for bin_dir in resolve_bin_dirs() {
        let direct = bin_dir.join(&full_name);
        if direct.exists() {
            return Some(direct);
        }
        // 支持如 bin/mpv/mpv.exe
        let sub = bin_dir.join(stem).join(&full_name);
        if sub.exists() {
            return Some(sub);
        }
        // 支持 macOS .app bundle 结构: bin/mpv/mpv.app/Contents/MacOS/mpv 或 bin/mpv.app/Contents/MacOS/mpv
        #[cfg(target_os = "macos")]
        {
            let app_sub = bin_dir
                .join(stem)
                .join(format!("{}.app", stem))
                .join("Contents")
                .join("MacOS")
                .join(stem);
            if app_sub.exists() {
                return Some(app_sub);
            }
            let app_direct = bin_dir
                .join(format!("{}.app", stem))
                .join("Contents")
                .join("MacOS")
                .join(stem);
            if app_direct.exists() {
                return Some(app_direct);
            }
        }
    }

    // 2. 查找系统 PATH
    #[cfg(windows)]
    {
        if let Ok(output) = std::process::Command::new("where.exe").arg(&full_name).output() {
            if output.status.success() {
                let stdout = String::from_utf8_lossy(&output.stdout);
                if let Some(first_line) = stdout.lines().next() {
                    let trimmed = first_line.trim();
                    if !trimmed.is_empty() {
                        let p = PathBuf::from(trimmed);
                        if p.exists() {
                            return Some(p);
                        }
                    }
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        if let Ok(output) = std::process::Command::new("which").arg(&full_name).output() {
            if output.status.success() {
                let stdout = String::from_utf8_lossy(&output.stdout);
                if let Some(first_line) = stdout.lines().next() {
                    let trimmed = first_line.trim();
                    if !trimmed.is_empty() {
                        let p = PathBuf::from(trimmed);
                        if p.exists() {
                            return Some(p);
                        }
                    }
                }
            }
        }
        // macOS GUI 启动的 .app 通常不包含 Homebrew 等 PATH，兜底常见安装路径
        #[cfg(target_os = "macos")]
        {
            let mac_candidates = [
                PathBuf::from("/opt/homebrew/bin").join(&full_name),
                PathBuf::from("/usr/local/bin").join(&full_name),
                PathBuf::from("/Applications")
                    .join(format!("{}.app", stem))
                    .join("Contents")
                    .join("MacOS")
                    .join(stem),
            ];
            for p in mac_candidates {
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }

    None
}

impl Default for MeshConfig {
    fn default() -> Self {
        let node_id = uuid::Uuid::new_v4().to_string();
        let hostname = crate::nickname::generate_random_nickname();

        Self {
            node_id,
            node_name: hostname,
            host: "0.0.0.0".to_string(),
            port: 16850,
            data_dir: resolve_default_data_dir(),
            shared_directories: Vec::new(),
            enable_storage: true,
            enable_compute: false, // Off by default on low-end devices
            enable_lan_tools: true,
            max_compute_concurrency: 2,
        }
    }
}

impl MeshConfig {
    pub fn to_node_info(&self) -> NodeInfo {
        let net_res = crate::net::NetworkResolver::resolve();
        let local_ip = if !net_res.primary_ip.is_empty() && net_res.primary_ip != "127.0.0.1" {
            net_res.primary_ip
        } else if self.host != "0.0.0.0" && self.host != "127.0.0.1" && !self.host.is_empty() {
            self.host.clone()
        } else {
            net_res
                .candidate_ips
                .iter()
                .find(|cip| !cip.starts_with("127.") && !cip.contains(':'))
                .cloned()
                .unwrap_or_else(|| "127.0.0.1".to_string())
        };

        let capabilities = NodeCapabilities {
            storage_provider: if self.enable_storage {
                Some(StorageCapability {
                    enabled: true,
                    shares: self.shared_directories.clone(),
                    free_space_bytes: None,
                })
            } else {
                None
            },
            compute_worker: {
                let mut probed = crate::hardware_probe::HardwareProbe::probe();
                if !self.enable_compute {
                    probed.enabled = false;
                    probed.workload_status = "disabled".to_string();
                }
                Some(probed)
            },
            coordinator: None,
            lan_tools: if self.enable_lan_tools {
                Some(LanToolsCapability {
                    clipboard_sync: true,
                    file_transfer: true,
                    kvm_input: true,
                })
            } else {
                None
            },
        };

        NodeInfo {
            node_id: self.node_id.clone(),
            name: self.node_name.clone(),
            ip: local_ip,
            candidate_ips: net_res.candidate_ips,
            port: self.port,
            mac_address: net_res.physical_mac,
            version: env!("CARGO_PKG_VERSION").to_string(),
            os: std::env::consts::OS.to_string(),
            capabilities,
            last_seen_unix_ms: chrono::Utc::now().timestamp_millis(),
        }
    }
}

/// 检查指定路径是否为磁盘根目录 (例如 Windows 的 E:\, E:, C:\, \\?\E:\ 或 Unix 的 /)
pub fn is_disk_root<P: AsRef<std::path::Path>>(path: P) -> bool {
    let p = path.as_ref();
    let s = p.as_os_str().to_string_lossy();
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return false;
    }
    use std::path::Component;
    let mut has_prefix_or_root = false;
    let mut has_normal = false;
    for comp in p.components() {
        match comp {
            Component::Prefix(_) | Component::RootDir => {
                has_prefix_or_root = true;
            }
            Component::Normal(_) => {
                has_normal = true;
            }
            _ => {}
        }
    }
    has_prefix_or_root && !has_normal
}

/// 规范化数据存储目录路径：
/// 1. 若传入盘符根目录（如 E:\ 或 E: 或 /），自动追加子目录 LanMesh（变为 E:\LanMesh）；
/// 2. 避免将系统关键文件直接散落到盘符根目录。
pub fn normalize_storage_data_dir<P: AsRef<std::path::Path>>(path: P) -> std::path::PathBuf {
    let p = path.as_ref();
    let s = p.as_os_str().to_string_lossy();
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return p.to_path_buf();
    }

    if is_disk_root(p) {
        let mut s_str = trimmed.to_string();
        if !s_str.ends_with('\\') && !s_str.ends_with('/') {
            #[cfg(windows)]
            s_str.push('\\');
            #[cfg(not(windows))]
            s_str.push('/');
        }
        return std::path::PathBuf::from(s_str).join("LanMesh");
    }

    p.to_path_buf()
}

/// 数据存储位置指针配置结构 (持久化保存在默认 AppData/LanMesh/storage_location.json 中)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageLocationConfig {
    pub custom_data_dir: String,
    pub migrated_at: i64,
}

/// 解析数据存储位置引导指针文件的路径 (%LOCALAPPDATA%\LanMesh\storage_location.json)
pub fn resolve_storage_pointer_file() -> PathBuf {
    resolve_default_data_dir().join("storage_location.json")
}

/// 解析当前生效的数据存储物理目录
/// 优先检查默认目录下的 storage_location.json 指针配置
pub fn resolve_effective_data_dir() -> PathBuf {
    let pointer = resolve_storage_pointer_file();
    if pointer.exists() {
        if let Ok(content) = std::fs::read_to_string(&pointer) {
            if let Ok(cfg) = serde_json::from_str::<StorageLocationConfig>(&content) {
                let trimmed = cfg.custom_data_dir.trim();
                if !trimmed.is_empty() {
                    let p = PathBuf::from(trimmed);
                    if p.exists() || std::fs::create_dir_all(&p).is_ok() {
                        return p;
                    }
                }
            }
        }
    }
    resolve_default_data_dir()
}

/// 保存或重置存储位置指针
pub fn save_storage_location(target_dir: &std::path::Path) -> anyhow::Result<()> {
    let default_dir = resolve_default_data_dir();
    let pointer = resolve_storage_pointer_file();

    let target_canonical = target_dir
        .canonicalize()
        .unwrap_or_else(|_| target_dir.to_path_buf());
    let default_canonical = default_dir
        .canonicalize()
        .unwrap_or_else(|_| default_dir.clone());

    if target_canonical == default_canonical {
        if pointer.exists() {
            let _ = std::fs::remove_file(&pointer);
        }
        return Ok(());
    }

    if let Some(parent) = pointer.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let cfg = StorageLocationConfig {
        custom_data_dir: target_dir.to_string_lossy().to_string(),
        migrated_at: chrono::Utc::now().timestamp(),
    };
    let json = serde_json::to_string_pretty(&cfg)?;
    std::fs::write(&pointer, json)?;
    Ok(())
}

/// 跨平台获取指定路径所在物理磁盘分区的剩余空间与总空间 (free_bytes, total_bytes)
pub fn get_disk_space(path: &std::path::Path) -> (u64, u64) {
    let mut probe_path = path.to_path_buf();
    while !probe_path.exists() {
        if let Some(parent) = probe_path.parent() {
            if parent == probe_path {
                break;
            }
            probe_path = parent.to_path_buf();
        } else {
            break;
        }
    }

    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let mut path_u16: Vec<u16> = probe_path.as_os_str().encode_wide().collect();
        path_u16.push(0);

        let mut free_bytes_available: u64 = 0;
        let mut total_number_of_bytes: u64 = 0;
        let mut total_number_of_free_bytes: u64 = 0;

        unsafe {
            #[link(name = "kernel32")]
            extern "system" {
                fn GetDiskFreeSpaceExW(
                    lpDirectoryName: *const u16,
                    lpFreeBytesAvailableToCaller: *mut u64,
                    lpTotalNumberOfBytes: *mut u64,
                    lpTotalNumberOfFreeBytes: *mut u64,
                ) -> i32;
            }

            let res = GetDiskFreeSpaceExW(
                path_u16.as_ptr(),
                &mut free_bytes_available,
                &mut total_number_of_bytes,
                &mut total_number_of_free_bytes,
            );
            if res != 0 {
                return (free_bytes_available, total_number_of_bytes);
            }
        }
    }

    (0, 0)
}

/// 数据存储空间占用及磁盘容量统计 DTO
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageStatsDto {
    pub current_data_dir: String,
    pub default_data_dir: String,
    pub is_custom: bool,
    pub total_used_bytes: u64,
    pub core_db_bytes: u64,
    pub content_db_bytes: u64,
    pub wal_bytes: u64,
    pub thumbnails_bytes: u64,
    pub logs_bytes: u64,
    pub other_bytes: u64,
    pub disk_free_bytes: u64,
    pub disk_total_bytes: u64,
}

/// 统计指定数据目录下的各模块空间占用与磁盘可用空间
pub fn calculate_storage_stats(data_dir: &std::path::Path) -> StorageStatsDto {
    let default_dir = resolve_default_data_dir();
    let current_canonical = data_dir
        .canonicalize()
        .unwrap_or_else(|_| data_dir.to_path_buf());
    let default_canonical = default_dir
        .canonicalize()
        .unwrap_or_else(|_| default_dir.clone());
    let is_custom = current_canonical != default_canonical;

    let mut total_used_bytes: u64 = 0;
    let mut core_db_bytes: u64 = 0;
    let mut content_db_bytes: u64 = 0;
    let mut wal_bytes: u64 = 0;
    let mut thumbnails_bytes: u64 = 0;
    let mut logs_bytes: u64 = 0;
    let mut other_bytes: u64 = 0;

    let thumbnails_dir = data_dir.join("thumbnails");
    let logs_dir = data_dir.join("logs");

    if is_disk_root(data_dir) {
        // 安全保护：当数据目录错误地处于磁盘根目录时，严禁遍历整块磁盘！
        // 仅定向统计 LanMesh 所属的数据库文件、缩略图、日志及 daemon 相关文件
        for db_name in &[
            crate::db::MeshDatabase::CORE_DB_NAME,
            crate::db::MeshDatabase::CONTENT_DB_NAME,
            "lanmesh.db",
        ] {
            let p = data_dir.join(db_name);
            if let Ok(meta) = std::fs::metadata(&p) {
                let size = meta.len();
                total_used_bytes += size;
                if *db_name == crate::db::MeshDatabase::CORE_DB_NAME {
                    core_db_bytes += size;
                } else if *db_name == crate::db::MeshDatabase::CONTENT_DB_NAME {
                    content_db_bytes += size;
                }
            }
            for suffix in &["-wal", "-shm"] {
                let sp = data_dir.join(format!("{}{}", db_name, suffix));
                if let Ok(meta) = std::fs::metadata(&sp) {
                    let size = meta.len();
                    total_used_bytes += size;
                    wal_bytes += size;
                }
            }
        }
        for sub in &[&thumbnails_dir, &logs_dir, &data_dir.join("clipboard")] {
            if sub.exists() {
                for entry in walkdir::WalkDir::new(sub).into_iter().filter_map(|e| e.ok()) {
                    if entry.file_type().is_file() {
                        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                        total_used_bytes += size;
                        if entry.path().starts_with(&thumbnails_dir) {
                            thumbnails_bytes += size;
                        } else if entry.path().starts_with(&logs_dir) {
                            logs_bytes += size;
                        } else {
                            other_bytes += size;
                        }
                    }
                }
            }
        }
        for extra in &["daemon.port", "daemon_info.json", "window_state.json"] {
            let p = data_dir.join(extra);
            if let Ok(meta) = std::fs::metadata(&p) {
                let size = meta.len();
                total_used_bytes += size;
                other_bytes += size;
            }
        }
    } else if data_dir.exists() {
        for entry in walkdir::WalkDir::new(data_dir)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if entry.file_type().is_file() {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                total_used_bytes += size;

                let path = entry.path();
                let file_name = path.file_name().and_then(|f| f.to_str()).unwrap_or("");

                if file_name == crate::db::MeshDatabase::CORE_DB_NAME {
                    core_db_bytes += size;
                } else if file_name == crate::db::MeshDatabase::CONTENT_DB_NAME {
                    content_db_bytes += size;
                } else if file_name.ends_with(".db-wal") || file_name.ends_with(".db-shm") {
                    wal_bytes += size;
                } else if path.starts_with(&thumbnails_dir) {
                    thumbnails_bytes += size;
                } else if path.starts_with(&logs_dir) {
                    logs_bytes += size;
                } else {
                    other_bytes += size;
                }
            }
        }
    }

    let (disk_free_bytes, disk_total_bytes) = get_disk_space(data_dir);

    StorageStatsDto {
        current_data_dir: data_dir.to_string_lossy().to_string(),
        default_data_dir: default_dir.to_string_lossy().to_string(),
        is_custom,
        total_used_bytes,
        core_db_bytes,
        content_db_bytes,
        wal_bytes,
        thumbnails_bytes,
        logs_bytes,
        other_bytes,
        disk_free_bytes,
        disk_total_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_calculate_storage_stats_and_disk_space() {
        let temp_dir = std::env::temp_dir().join(format!("lanmesh_stats_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&temp_dir).unwrap();

        // Create mock files
        let core_db = temp_dir.join(crate::db::MeshDatabase::CORE_DB_NAME);
        std::fs::write(&core_db, vec![0u8; 1024]).unwrap();

        let content_db = temp_dir.join(crate::db::MeshDatabase::CONTENT_DB_NAME);
        std::fs::write(&content_db, vec![0u8; 4096]).unwrap();

        let thumbs_dir = temp_dir.join("thumbnails");
        std::fs::create_dir_all(&thumbs_dir).unwrap();
        std::fs::write(thumbs_dir.join("thumb1.jpg"), vec![0u8; 512]).unwrap();

        let stats = calculate_storage_stats(&temp_dir);
        assert_eq!(stats.core_db_bytes, 1024);
        assert_eq!(stats.content_db_bytes, 4096);
        assert_eq!(stats.thumbnails_bytes, 512);
        assert_eq!(stats.total_used_bytes, 1024 + 4096 + 512);

        #[cfg(windows)]
        {
            assert!(stats.disk_total_bytes > 0);
            assert!(stats.disk_free_bytes > 0);
        }

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_is_disk_root_and_normalize() {
        assert!(is_disk_root(std::path::Path::new("E:\\")));
        assert!(is_disk_root(std::path::Path::new("E:")));
        assert!(is_disk_root(std::path::Path::new("C:\\")));
        assert!(is_disk_root(std::path::Path::new("/")));
        assert!(!is_disk_root(std::path::Path::new("E:\\LanMesh")));
        assert!(!is_disk_root(std::path::Path::new("E:\\Data")));
        assert!(!is_disk_root(std::path::Path::new("")));

        let norm_e_slash = normalize_storage_data_dir("E:\\");
        assert_eq!(norm_e_slash, std::path::PathBuf::from("E:\\LanMesh"));

        let norm_e_colon = normalize_storage_data_dir("E:");
        assert_eq!(norm_e_colon, std::path::PathBuf::from("E:\\LanMesh"));

        let norm_already_lanmesh = normalize_storage_data_dir("E:\\LanMesh");
        assert_eq!(norm_already_lanmesh, std::path::PathBuf::from("E:\\LanMesh"));

        let norm_data = normalize_storage_data_dir("E:\\Data");
        assert_eq!(norm_data, std::path::PathBuf::from("E:\\Data"));
    }
}
