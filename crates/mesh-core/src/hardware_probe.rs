use mesh_protocol::capability::{ComputeCapability, HardwareSpec};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use tracing::{debug, info};

static CACHED_PROBE: LazyLock<Mutex<Option<(Instant, ComputeCapability)>>> =
    LazyLock::new(|| Mutex::new(None));

pub struct HardwareProbe;

impl HardwareProbe {
    /// 全面探测本机硬件、操作系统与本地 AI 环境，生成真实的算力标牌 (带 45 秒高频复用缓存)
    pub fn probe() -> ComputeCapability {
        if let Ok(guard) = CACHED_PROBE.lock() {
            if let Some((instant, ref cap)) = *guard {
                if instant.elapsed() < Duration::from_secs(45) {
                    return cap.clone();
                }
            }
        }

        let hardware = Self::probe_hardware();
        let installed_models = Self::probe_ollama_models();

        // 判定设备算力类型与支持的算子能力 (Operators)
        let mut supported_operators = vec!["pure_text_chunking".to_string()];

        let device_type = if hardware.has_gpu {
            let gpu_lower = hardware.gpu_name.as_deref().unwrap_or("").to_lowercase();
            if gpu_lower.contains("nvidia") || gpu_lower.contains("geforce") || gpu_lower.contains("rtx") || gpu_lower.contains("gtx") {
                "cuda_gpu".to_string()
            } else if gpu_lower.contains("amd") || gpu_lower.contains("radeon") {
                "directx_gpu".to_string()
            } else if gpu_lower.contains("apple") || cfg!(target_os = "macos") {
                "metal_gpu".to_string()
            } else {
                "directx_gpu".to_string()
            }
        } else {
            "cpu".to_string()
        };

        // 1. 内存 >= 6GB 支持轻量 OCR
        if hardware.total_memory_mb >= 6000 {
            supported_operators.push("ocr_light".to_string());
        }

        // 2. 具备独显且显存 >= 6GB，或大内存主机，支持多模态文档大模型 (VLM)
        let vram_mb = hardware.vram_mb.unwrap_or(0);
        if (hardware.has_gpu && vram_mb >= 6000) || hardware.total_memory_mb >= 32000 {
            supported_operators.push("vlm_doc_parse".to_string());
        }

        // 3. 如果探测到已安装本地 LLM 模型，或者具备大显存，声明具备大模型推理能力
        if !installed_models.is_empty() || (hardware.has_gpu && vram_mb >= 8000) {
            supported_operators.push("llm_inference".to_string());
        }

        // 并发度建议：CPU 核心数的半数，最少 1，最多 8
        let concurrency = ((hardware.cpu_cores / 2) as u32).clamp(1, 8);

        info!(
            "Hardware probe completed: CPU {} cores, RAM {:.1} GB (avail: {:.1} GB), GPU: {:?} (VRAM: {:?} MB), Models: {:?}",
            hardware.cpu_cores,
            hardware.total_memory_mb as f64 / 1024.0,
            hardware.available_memory_mb as f64 / 1024.0,
            hardware.gpu_name,
            hardware.vram_mb,
            installed_models
        );

        let cap = ComputeCapability {
            enabled: true,
            device_type,
            concurrency,
            battery_saver: false,
            supported_operators,
            hardware,
            workload_status: "idle_ready".to_string(),
            active_jobs: 0,
            installed_models,
        };

        if let Ok(mut guard) = CACHED_PROBE.lock() {
            *guard = Some((Instant::now(), cap.clone()));
        }

        cap
    }

    /// 探测基础物理硬件指标 (CPU / RAM / GPU / OS)
    pub fn probe_hardware() -> HardwareSpec {
        let cpu_cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4);

        let (total_memory_mb, available_memory_mb) = Self::probe_memory();
        let (has_gpu, gpu_name, vram_mb) = Self::probe_gpu();

        let os_name = if cfg!(target_os = "windows") {
            "Windows".to_string()
        } else if cfg!(target_os = "macos") {
            "macOS".to_string()
        } else if cfg!(target_os = "linux") {
            "Linux".to_string()
        } else {
            std::env::consts::OS.to_string()
        };

        HardwareSpec {
            cpu_cores,
            total_memory_mb,
            available_memory_mb,
            has_gpu,
            gpu_name,
            vram_mb,
            os_name,
        }
    }

    /// 探测物理内存大小 (单位: MB)
    pub fn probe_memory() -> (u64, u64) {
        #[cfg(target_os = "windows")]
        {
            #[repr(C)]
            #[allow(non_snake_case)]
            struct MEMORYSTATUSEX {
                dwLength: u32,
                dwMemoryLoad: u32,
                ullTotalPhys: u64,
                ullAvailPhys: u64,
                ullTotalPageFile: u64,
                ullAvailPageFile: u64,
                ullTotalVirtual: u64,
                ullAvailVirtual: u64,
                ullAvailExtendedVirtual: u64,
            }

            extern "system" {
                fn GlobalMemoryStatusEx(lpBuffer: *mut MEMORYSTATUSEX) -> i32;
            }

            let mut mem = MEMORYSTATUSEX {
                dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
                dwMemoryLoad: 0,
                ullTotalPhys: 0,
                ullAvailPhys: 0,
                ullTotalPageFile: 0,
                ullAvailPageFile: 0,
                ullTotalVirtual: 0,
                ullAvailVirtual: 0,
                ullAvailExtendedVirtual: 0,
            };

            unsafe {
                if GlobalMemoryStatusEx(&mut mem) != 0 {
                    let total_mb = mem.ullTotalPhys / (1024 * 1024);
                    let avail_mb = mem.ullAvailPhys / (1024 * 1024);
                    return (total_mb, avail_mb);
                }
            }
        }

        #[cfg(target_os = "linux")]
        {
            if let Ok(content) = std::fs::read_to_string("/proc/meminfo") {
                let mut total = 0u64;
                let mut available = 0u64;
                for line in content.lines() {
                    if line.starts_with("MemTotal:") {
                        total = parse_meminfo_line(line);
                    } else if line.starts_with("MemAvailable:") {
                        available = parse_meminfo_line(line);
                    }
                }
                if total > 0 {
                    return (total / 1024, available / 1024);
                }
            }
        }

        // 兜底回退：返回合理的默认值 (8GB RAM, 4GB 可用)
        (8192, 4096)
    }

    /// 探测 GPU 型号与显存 (单位: MB)
    pub fn probe_gpu() -> (bool, Option<String>, Option<u64>) {
        // 辅助：推导已知独显的标准显存兜底值 (MB)
        fn guess_default_vram(name: &str) -> Option<u64> {
            let lower = name.to_lowercase();
            if lower.contains("4090") {
                Some(24576)
            } else if lower.contains("4080") {
                Some(16384)
            } else if lower.contains("4070") {
                Some(12288)
            } else if lower.contains("4060 ti") {
                Some(8192)
            } else if lower.contains("4060") {
                Some(8192)
            } else if lower.contains("3090") {
                Some(24576)
            } else if lower.contains("3080") {
                Some(10240)
            } else if lower.contains("3070") {
                Some(8192)
            } else if lower.contains("3060") {
                Some(12288)
            } else if lower.contains("3050") {
                Some(8192)
            } else if lower.contains("2080") || lower.contains("2070") {
                Some(8192)
            } else if lower.contains("2060 super") {
                Some(8192)
            } else if lower.contains("2060") {
                Some(6144)
            } else if lower.contains("1660") {
                Some(6144)
            } else if lower.contains("1080") {
                Some(8192)
            } else if lower.contains("1070") {
                Some(8192)
            } else if lower.contains("1060") {
                Some(6144)
            } else if lower.contains("1050 ti") {
                Some(4096)
            } else if lower.contains("1050") {
                Some(2048)
            } else if lower.contains("rx 6600") || lower.contains("rx 580") || lower.contains("rx 570") {
                Some(8192)
            } else if is_dedicated_gpu(name) {
                Some(4096)
            } else {
                None
            }
        }

        fn is_virtual_gpu(name: &str) -> bool {
            let lower = name.to_lowercase();
            lower.contains("virtual")
                || lower.contains("basic render")
                || lower.contains("basic display")
                || lower.contains("microsoft remote")
                || lower.contains("rdp")
                || lower.contains("oray")
                || lower.contains("gameviewer")
                || lower.contains("remote display")
                || lower.contains("idd")
                || lower.contains("loopback")
                || lower.contains("parsec")
                || lower.contains("citrix")
                || lower.contains("vbox")
                || lower.contains("vmware")
        }

        fn is_dedicated_gpu(name: &str) -> bool {
            let lower = name.to_lowercase();
            lower.contains("nvidia")
                || lower.contains("geforce")
                || lower.contains("rtx")
                || lower.contains("gtx")
                || lower.contains("quadro")
                || lower.contains("tesla")
                || lower.contains("titan")
                || lower.contains("radeon")
                || lower.contains("rx ")
                || lower.contains("arc")
        }

        fn gpu_score(name: &str, vram_mb: Option<u64>) -> u64 {
            if is_virtual_gpu(name) {
                return 0;
            }
            let mut score = 100_000u64;
            if is_dedicated_gpu(name) {
                score += 20_000_000;
            } else if name.to_lowercase().contains("intel") || name.to_lowercase().contains("uhd") || name.to_lowercase().contains("iris") {
                score += 1_000_000;
            }
            score += vram_mb.unwrap_or(0);
            score
        }

        #[cfg(target_os = "windows")]
        {
            // 候选显卡结构
            #[derive(Clone, Debug)]
            struct WinGpuCandidate {
                name: String,
                vram_mb: Option<u64>,
                is_dedicated: bool,
                score: u64,
            }
            let mut candidates: Vec<WinGpuCandidate> = Vec::new();

            // 1. 原生 Win32 API EnumDisplayDevicesW 枚举 (100% 绝对可靠，零外部进程，不依赖任何控制台/PATH/权限)
            {
                #[repr(C)]
                struct DISPLAY_DEVICEW {
                    cb: u32,
                    device_name: [u16; 32],
                    device_string: [u16; 128],
                    state_flags: u32,
                    device_id: [u16; 128],
                    device_key: [u16; 128],
                }

                extern "system" {
                    fn EnumDisplayDevicesW(
                        lpDevice: *const u16,
                        iDevNum: u32,
                        lpDisplayDevice: *mut DISPLAY_DEVICEW,
                        dwFlags: u32,
                    ) -> i32;
                }

                let mut dev_idx = 0u32;
                loop {
                    let mut dev = DISPLAY_DEVICEW {
                        cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
                        device_name: [0; 32],
                        device_string: [0; 128],
                        state_flags: 0,
                        device_id: [0; 128],
                        device_key: [0; 128],
                    };
                    let ret = unsafe { EnumDisplayDevicesW(std::ptr::null(), dev_idx, &mut dev, 0) };
                    if ret == 0 || dev_idx >= 32 {
                        break;
                    }
                    dev_idx += 1;

                    let len = dev.device_string.iter().position(|&c| c == 0).unwrap_or(128);
                    let name = String::from_utf16_lossy(&dev.device_string[..len]).trim().to_string();
                    if !name.is_empty() && !is_virtual_gpu(&name) {
                        let is_ded = is_dedicated_gpu(&name);
                        let vram = guess_default_vram(&name);
                        let score = gpu_score(&name, vram);
                        if score > 0 && !candidates.iter().any(|c| c.name == name) {
                            candidates.push(WinGpuCandidate {
                                name,
                                vram_mb: vram,
                                is_dedicated: is_ded,
                                score,
                            });
                        }
                    }
                }
            }

            // 2. 尝试 nvidia-smi 补充更精确的显存与型号 (如果可用)
            {
                let mut smi_paths = vec![
                    std::path::PathBuf::from("nvidia-smi"),
                    std::path::PathBuf::from(r"C:\Windows\System32\nvidia-smi.exe"),
                    std::path::PathBuf::from(r"C:\Program Files\NVIDIA Corporation\NVSMI\nvidia-smi.exe"),
                ];
                if let Ok(windir) = std::env::var("WINDIR") {
                    let p = std::path::PathBuf::from(windir).join("System32").join("nvidia-smi.exe");
                    if !smi_paths.contains(&p) {
                        smi_paths.push(p);
                    }
                }

                for smi in &smi_paths {
                    let mut cmd = std::process::Command::new(smi);
                    cmd.args(["--query-gpu=name,memory.total", "--format=csv,noheader,nounits"]);
                    #[cfg(target_os = "windows")]
                    {
                        use std::os::windows::process::CommandExt;
                        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
                    }
                    if let Ok(out) = cmd.output() {
                        if out.status.success() {
                            let text = String::from_utf8_lossy(&out.stdout);
                            for line in text.lines() {
                                let parts: Vec<&str> = line.split(',').collect();
                                if parts.len() >= 2 {
                                    let name = parts[0].trim().to_string();
                                    if let Ok(ram_mb) = parts[1].trim().parse::<u64>() {
                                        if ram_mb > 0 {
                                            let is_ded = is_dedicated_gpu(&name);
                                            let score = gpu_score(&name, Some(ram_mb));
                                            // 替换或置顶候选
                                            candidates.retain(|c| !c.name.contains(&name) && !name.contains(&c.name));
                                            candidates.push(WinGpuCandidate {
                                                name,
                                                vram_mb: Some(ram_mb),
                                                is_dedicated: is_ded,
                                                score: score + 10_000_000,
                                            });
                                        }
                                    }
                                }
                            }
                            break;
                        }
                    }
                }
            }

            // 3. 读取 Windows 注册表精确补充显存
            {
                use winreg::enums::HKEY_LOCAL_MACHINE;
                use winreg::RegKey;

                let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
                let class_path = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";

                if let Ok(video_class) = hklm.open_subkey(class_path) {
                    for subkey_name in video_class.enum_keys().filter_map(Result::ok) {
                        if subkey_name.chars().all(|c| c.is_ascii_digit()) {
                            if let Ok(sub) = video_class.open_subkey(&subkey_name) {
                                let desc: String = sub.get_value("DriverDesc")
                                    .or_else(|_| sub.get_value("Device Description"))
                                    .unwrap_or_default();
                                if !desc.is_empty() && !is_virtual_gpu(&desc) {
                                    let mut vram_bytes: Option<u64> = None;
                                    if let Ok(qw) = sub.get_value::<u64, _>("HardwareInformation.qwMemorySize") {
                                        if qw > 0 {
                                            vram_bytes = Some(qw);
                                        }
                                    }
                                    if vram_bytes.is_none() {
                                        if let Ok(dw) = sub.get_value::<u32, _>("HardwareInformation.MemorySize") {
                                            if dw > 0 {
                                                vram_bytes = Some(dw as u64);
                                            }
                                        }
                                    }
                                    if let Some(bytes) = vram_bytes {
                                        let mb = bytes / (1024 * 1024);
                                        // 更新匹配候选的显存
                                        for c in &mut candidates {
                                            if c.name == desc || desc.contains(&c.name) || c.name.contains(&desc) {
                                                c.vram_mb = Some(mb);
                                                c.score = gpu_score(&c.name, Some(mb));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // 按照综合权重排序，独显优先、显存大者优先
            candidates.sort_by(|a, b| b.score.cmp(&a.score));

            if let Some(best) = candidates.into_iter().next() {
                let final_vram = best.vram_mb.or_else(|| guess_default_vram(&best.name));
                return (best.is_dedicated, Some(best.name), final_vram);
            }
        }

        #[cfg(target_os = "macos")]
        {
            // 1. 尝试检测 Apple Silicon 芯片 (M1 / M2 / M3 / M4 系列)
            if let Ok(out) = std::process::Command::new("sysctl")
                .args(["-n", "machdep.cpu.brand_string"])
                .output()
            {
                if out.status.success() {
                    let brand = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !brand.is_empty() && brand.to_lowercase().contains("apple") {
                        // Apple Silicon 为统一内存架构 (Unified Memory)
                        let (total_ram, _) = Self::probe_memory();
                        let vram_mb = if total_ram > 0 { Some(total_ram) } else { None };
                        return (true, Some(format!("{} (统一内存架构)", brand)), vram_mb);
                    }
                }
            }

            // 2. 尝试 system_profiler SPDisplaysDataType 获取显卡型号
            if let Ok(out) = std::process::Command::new("system_profiler")
                .args(["SPDisplaysDataType"])
                .output()
            {
                if out.status.success() {
                    let text = String::from_utf8_lossy(&out.stdout);
                    for line in text.lines() {
                        let trimmed = line.trim();
                        if trimmed.starts_with("Chipset Model:") {
                            let name = trimmed.trim_start_matches("Chipset Model:").trim().to_string();
                            if !name.is_empty() {
                                let is_ded = is_dedicated_gpu(&name) || name.to_lowercase().contains("apple");
                                let vram = guess_default_vram(&name);
                                return (is_ded, Some(name), vram);
                            }
                        }
                    }
                }
            }

            return (true, Some("Apple Silicon GPU".to_string()), None);
        }

        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        {
            // 1. Linux: 优先尝试 nvidia-smi
            if let Ok(out) = std::process::Command::new("nvidia-smi")
                .args(["--query-gpu=name,memory.total", "--format=csv,noheader,nounits"])
                .output()
            {
                if out.status.success() {
                    let text = String::from_utf8_lossy(&out.stdout);
                    if let Some(first_line) = text.lines().next() {
                        let parts: Vec<&str> = first_line.split(',').collect();
                        if parts.len() >= 2 {
                            let name = parts[0].trim().to_string();
                            if let Ok(ram_mb) = parts[1].trim().parse::<u64>() {
                                return (true, Some(name), Some(ram_mb));
                            }
                        }
                    }
                }
            }

            // 2. Linux: 兜底使用 lspci 枚举显示控制器
            if let Ok(out) = std::process::Command::new("lspci").output() {
                if out.status.success() {
                    let text = String::from_utf8_lossy(&out.stdout);
                    for line in text.lines() {
                        let lower = line.to_lowercase();
                        if lower.contains("vga compatible controller") || lower.contains("3d controller") || lower.contains("display controller") {
                            // 截取控制器名称
                            let name = if let Some(idx) = line.find(": ") {
                                line[idx + 2..].trim().to_string()
                            } else {
                                line.trim().to_string()
                            };
                            let is_ded = is_dedicated_gpu(&name);
                            let vram = guess_default_vram(&name);
                            return (is_ded, Some(name), vram);
                        }
                    }
                }
            }
        }

        (false, None, None)
    }

    /// 探测本地 Ollama 实例及其已安装的模型标签 (原生轻量 TCP 探测，免异步和客户端开销)
    pub fn probe_ollama_models() -> Vec<String> {
        use std::io::{Read, Write};
        use std::net::{SocketAddr, TcpStream};

        let addr: SocketAddr = match "127.0.0.1:11434".parse() {
            Ok(a) => a,
            Err(_) => return Vec::new(),
        };

        let mut stream = match TcpStream::connect_timeout(&addr, Duration::from_millis(300)) {
            Ok(s) => s,
            Err(_) => {
                debug!("Ollama not running or unreachable on http://127.0.0.1:11434");
                return Vec::new();
            }
        };

        let _ = stream.set_read_timeout(Some(Duration::from_millis(600)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));

        let req = "GET /api/tags HTTP/1.1\r\nHost: 127.0.0.1:11434\r\nConnection: close\r\n\r\n";
        if stream.write_all(req.as_bytes()).is_err() {
            return Vec::new();
        }

        let mut buf = Vec::with_capacity(4096);
        let mut temp = [0u8; 1024];
        while let Ok(n) = stream.read(&mut temp) {
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&temp[..n]);
            if buf.len() > 64 * 1024 {
                break;
            }
        }

        let resp_str = String::from_utf8_lossy(&buf);
        if let Some(pos) = resp_str.find("\r\n\r\n") {
            let body = &resp_str[pos + 4..];
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(body) {
                if let Some(models) = val.get("models").and_then(|m| m.as_array()) {
                    let names: Vec<String> = models
                        .iter()
                        .filter_map(|m| m.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
                        .collect();
                    debug!("Ollama probe succeeded, discovered models: {:?}", names);
                    return names;
                }
            }
        }

        Vec::new()
    }
}

#[cfg(target_os = "linux")]
fn parse_meminfo_line(line: &str) -> u64 {
    line.split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_enum_display_devices() {
        #[repr(C)]
        struct DISPLAY_DEVICEW {
            cb: u32,
            device_name: [u16; 32],
            device_string: [u16; 128],
            state_flags: u32,
            device_id: [u16; 128],
            device_key: [u16; 128],
        }

        extern "system" {
            fn EnumDisplayDevicesW(
                lpDevice: *const u16,
                iDevNum: u32,
                lpDisplayDevice: *mut DISPLAY_DEVICEW,
                dwFlags: u32,
            ) -> i32;
        }

        let mut i = 0u32;
        loop {
            let mut dev = DISPLAY_DEVICEW {
                cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
                device_name: [0; 32],
                device_string: [0; 128],
                state_flags: 0,
                device_id: [0; 128],
                device_key: [0; 128],
            };
            let ret = unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut dev, 0) };
            if ret == 0 {
                break;
            }
            let len = dev.device_string.iter().position(|&c| c == 0).unwrap_or(128);
            let name = String::from_utf16_lossy(&dev.device_string[..len]);
            let id_len = dev.device_id.iter().position(|&c| c == 0).unwrap_or(128);
            let id = String::from_utf16_lossy(&dev.device_id[..id_len]);
            println!("Device {}: Name = {:?}, ID = {:?}, Flags = {:#x}", i, name, id, dev.state_flags);
            i += 1;
        }
    }

    #[test]
    fn test_hardware_probe() {
        let cap = HardwareProbe::probe();
        assert!(cap.hardware.cpu_cores > 0);
        assert!(cap.hardware.total_memory_mb > 0);
        assert!(!cap.device_type.is_empty());
        assert!(!cap.supported_operators.is_empty());
        println!("Probed Hardware: {:?}", cap.hardware);
        println!("Probed Capabilities: {:?}", cap);
    }
}
