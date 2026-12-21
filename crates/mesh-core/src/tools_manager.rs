use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use anyhow::{anyhow, Context, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuxToolState {
    Idle,
    Downloading,
    Extracting,
    Ready,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuxToolItemDto {
    pub id: String,
    pub name: String,
    pub description: String,
    pub size_hint: String,
    pub installed: bool,
    pub can_uninstall: bool,
    pub source: String, // "user_downloaded" | "bundled" | "none"
    pub state: AuxToolState,
    pub progress_pct: u32,
    pub speed_text: String,
    pub target_dir: String,
    pub download_url: String,
    pub mirror_urls: Vec<String>,
    pub configured: bool,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone)]
struct ToolMeta {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    default_size_hint: &'static str,
    env_key: &'static str,
    bin_subdir: &'static str,
}

const MANAGED_BIN_TOOLS: &[ToolMeta] = &[
    ToolMeta {
        id: "mpv",
        name: "高清专业播放器",
        description: "流畅播放 4K HDR、MKV、多音轨及外挂字幕等高规格视频，视频预览时一键调用。",
        default_size_hint: "约 126 MB",
        env_key: "LANMESH_MPV_URL",
        bin_subdir: "mpv",
    },
];

struct ToolDownloadRuntime {
    state: AuxToolState,
    progress_pct: u32,
    speed_text: String,
    error_message: Option<String>,
    abort_flag: Arc<AtomicBool>,
}

impl Default for ToolDownloadRuntime {
    fn default() -> Self {
        Self {
            state: AuxToolState::Idle,
            progress_pct: 0,
            speed_text: String::new(),
            error_message: None,
            abort_flag: Arc::new(AtomicBool::new(false)),
        }
    }
}

pub struct AuxToolsManager {
    runtimes: Mutex<HashMap<String, ToolDownloadRuntime>>,
}

static GLOBAL_TOOLS_MANAGER: OnceLock<Arc<AuxToolsManager>> = OnceLock::new();

pub fn get_tools_manager() -> Arc<AuxToolsManager> {
    GLOBAL_TOOLS_MANAGER
        .get_or_init(|| {
            Arc::new(AuxToolsManager {
                runtimes: Mutex::new(HashMap::new()),
            })
        })
        .clone()
}

fn find_pack_config_value() -> Option<serde_json::Value> {
    let candidates = [
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("pack-config.json"))),
        Some(PathBuf::from("pack-config.json")),
        Some(crate::config::resolve_effective_data_dir().join("pack-config.json")),
    ];

    for cand in candidates.into_iter().flatten() {
        if cand.is_file() {
            if let Ok(content) = std::fs::read_to_string(&cand) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                    return Some(val);
                }
            }
        }
    }
    None
}

fn resolve_tool_config(meta: &ToolMeta) -> (String, Vec<String>, String) {
    let mut primary = String::new();
    let mut mirrors: Vec<String> = Vec::new();
    let mut size_hint = meta.default_size_hint.to_string();

    if let Ok(val) = std::env::var(meta.env_key) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            primary = trimmed.to_string();
        }
    }

    if let Some(root) = find_pack_config_value() {
        if let Some(tool_obj) = root.get("tools").and_then(|t| t.get(meta.id)) {
            if primary.is_empty() {
                if let Some(u) = tool_obj.get("download_url").and_then(|v| v.as_str()) {
                    let trimmed = u.trim();
                    if !trimmed.is_empty() {
                        primary = trimmed.to_string();
                    }
                }
            }
            if let Some(arr) = tool_obj.get("mirror_urls").and_then(|v| v.as_array()) {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        let trimmed = s.trim();
                        if !trimmed.is_empty() && trimmed != primary {
                            mirrors.push(trimmed.to_string());
                        }
                    }
                }
            }
            if let Some(sh) = tool_obj.get("size_hint").and_then(|v| v.as_str()) {
                let trimmed = sh.trim();
                if !trimmed.is_empty() {
                    size_hint = trimmed.to_string();
                }
            }
        }
    }

    (primary, mirrors, size_hint)
}

fn user_tool_dir(bin_subdir: &str) -> PathBuf {
    crate::config::resolve_effective_data_dir()
        .join("bin")
        .join(bin_subdir)
}

fn tool_exe_names(id: &str) -> &'static [&'static str] {
    match id {
        "mpv" => {
            #[cfg(windows)]
            { &["mpv.exe"] }
            #[cfg(not(windows))]
            { &["mpv", "mpv.app/Contents/MacOS/mpv"] }
        }
        _ => &[],
    }
}

fn detect_tool_installation(meta: &ToolMeta) -> (bool, bool, String) {
    let user_dir = user_tool_dir(meta.bin_subdir);
    let exe_names = tool_exe_names(meta.id);

    // 1. 优先检查用户数据目录 (<data_dir>/bin/<subdir>)
    for rel in exe_names {
        if user_dir.join(rel).is_file() {
            return (true, true, "user_downloaded".to_string());
        }
    }

    // 2. 对于 mpv，兼容检查安装目录或系统路径中是否已自带
    if meta.id == "mpv" {
        for bin_dir in crate::config::resolve_bin_dirs() {
            for rel in exe_names {
                if bin_dir.join(meta.bin_subdir).join(rel).is_file() || bin_dir.join(rel).is_file() {
                    return (true, false, "bundled".to_string());
                }
            }
        }
    }

    (false, false, "none".to_string())
}

impl AuxToolsManager {
    pub fn list_status(&self) -> Vec<AuxToolItemDto> {
        let mut items = Vec::with_capacity(MANAGED_BIN_TOOLS.len() + 1);
        let guard = self.runtimes.lock().unwrap();

        for meta in MANAGED_BIN_TOOLS {
            let (installed, can_uninstall, source) = detect_tool_installation(meta);
            let (download_url, mirror_urls, size_hint) = resolve_tool_config(meta);
            let configured = !download_url.is_empty() || !mirror_urls.is_empty();
            let target_dir = user_tool_dir(meta.bin_subdir).to_string_lossy().to_string();

            let (state, progress_pct, speed_text, error_message) = if let Some(rt) = guard.get(meta.id) {
                let effective_state = if installed && rt.state == AuxToolState::Idle {
                    AuxToolState::Ready
                } else {
                    rt.state
                };
                (
                    effective_state,
                    if installed { 100 } else { rt.progress_pct },
                    rt.speed_text.clone(),
                    rt.error_message.clone(),
                )
            } else {
                (
                    if installed { AuxToolState::Ready } else { AuxToolState::Idle },
                    if installed { 100 } else { 0 },
                    String::new(),
                    None,
                )
            };

            items.push(AuxToolItemDto {
                id: meta.id.to_string(),
                name: meta.name.to_string(),
                description: meta.description.to_string(),
                size_hint,
                installed,
                can_uninstall,
                source,
                state,
                progress_pct,
                speed_text,
                target_dir,
                download_url,
                mirror_urls,
                configured,
                error_message,
            });
        }

        // 统一收口人脸识别组件状态（直接复用 face_downloader）
        let face_status = crate::face_downloader::get_face_downloader().get_status();
        let face_state = match face_status.state {
            crate::face_downloader::FaceDownloadState::Idle => {
                if face_status.ready { AuxToolState::Ready } else { AuxToolState::Idle }
            }
            crate::face_downloader::FaceDownloadState::Downloading => AuxToolState::Downloading,
            crate::face_downloader::FaceDownloadState::Extracting => AuxToolState::Extracting,
            crate::face_downloader::FaceDownloadState::Ready => AuxToolState::Ready,
            crate::face_downloader::FaceDownloadState::Failed => AuxToolState::Failed,
        };

        items.push(AuxToolItemDto {
            id: "face_models".to_string(),
            name: "本地人脸识别组件".to_string(),
            description: "本地离线识别相册人物并自动按人像分类，全程在您的电脑内完成，不上传任何照片。".to_string(),
            size_hint: "约 184 MB".to_string(),
            installed: face_status.ready,
            can_uninstall: face_status.ready,
            source: if face_status.ready { "user_downloaded".to_string() } else { "none".to_string() },
            state: face_state,
            progress_pct: if face_status.ready { 100 } else { face_status.progress_pct },
            speed_text: face_status.speed_text,
            target_dir: face_status.target_dir,
            download_url: face_status.download_url.clone(),
            mirror_urls: Vec::new(),
            configured: !face_status.download_url.is_empty(),
            error_message: face_status.error_message,
        });

        items
    }

    pub async fn start_download(&self, id: &str, custom_url: Option<String>) -> Result<()> {
        if id == "face_models" {
            crate::face_downloader::get_face_downloader()
                .trigger_download(custom_url)?;
            return Ok(());
        }

        let meta = MANAGED_BIN_TOOLS
            .iter()
            .find(|m| m.id == id)
            .ok_or_else(|| anyhow!("未知的辅助工具标识: {}", id))?;

        let (primary, mirrors, _) = resolve_tool_config(meta);
        let mut urls: Vec<String> = Vec::new();
        if let Some(u) = custom_url.filter(|s| !s.trim().is_empty()) {
            urls.push(u.trim().to_string());
        }
        if !primary.is_empty() && !urls.contains(&primary) {
            urls.push(primary);
        }
        for m in mirrors {
            if !urls.contains(&m) {
                urls.push(m);
            }
        }

        if urls.is_empty() {
            return Err(anyhow!("尚未配置该组件的下载地址，请先在 pack-config.json 中补充或联系管理员"));
        }

        let abort_flag = {
            let mut guard = self.runtimes.lock().unwrap();
            let rt = guard.entry(id.to_string()).or_default();
            if rt.state == AuxToolState::Downloading || rt.state == AuxToolState::Extracting {
                return Ok(());
            }
            rt.state = AuxToolState::Downloading;
            rt.progress_pct = 0;
            rt.speed_text = "准备连接...".to_string();
            rt.error_message = None;
            rt.abort_flag.store(false, Ordering::SeqCst);
            rt.abort_flag.clone()
        };

        let id_owned = id.to_string();
        let target_dir = user_tool_dir(meta.bin_subdir);
        let bin_subdir = meta.bin_subdir;

        let manager = get_tools_manager();
        tokio::spawn(async move {
            let res = download_and_extract_tool(&manager, &id_owned, &urls, &target_dir, bin_subdir, &abort_flag).await;
            let mut guard = manager.runtimes.lock().unwrap();
            let rt = guard.entry(id_owned).or_default();
            match res {
                Ok(_) => {
                    rt.state = AuxToolState::Ready;
                    rt.progress_pct = 100;
                    rt.speed_text = "已就绪".to_string();
                    rt.error_message = None;
                }
                Err(e) => {
                    if abort_flag.load(Ordering::SeqCst) {
                        rt.state = AuxToolState::Idle;
                        rt.progress_pct = 0;
                        rt.speed_text = String::new();
                        rt.error_message = None;
                    } else {
                        rt.state = AuxToolState::Failed;
                        rt.speed_text = String::new();
                        rt.error_message = Some(e.to_string());
                    }
                }
            }
        });

        Ok(())
    }

    pub fn cancel_download(&self, id: &str) -> Result<()> {
        if id == "face_models" {
            crate::face_downloader::get_face_downloader().cancel_download();
            return Ok(());
        }

        let mut guard = self.runtimes.lock().unwrap();
        if let Some(rt) = guard.get_mut(id) {
            rt.abort_flag.store(true, Ordering::SeqCst);
            rt.state = AuxToolState::Idle;
            rt.progress_pct = 0;
            rt.speed_text = String::new();
            rt.error_message = None;
        }
        Ok(())
    }

    pub fn uninstall_tool(&self, id: &str) -> Result<()> {
        if id == "face_models" {
            let dir = crate::face_downloader::resolve_face_models_target_dir();
            if dir.exists() {
                std::fs::remove_dir_all(&dir).context("清理人脸模型目录失败")?;
            }
            return Ok(());
        }

        let meta = MANAGED_BIN_TOOLS
            .iter()
            .find(|m| m.id == id)
            .ok_or_else(|| anyhow!("未知的辅助工具标识: {}", id))?;

        let target_dir = user_tool_dir(meta.bin_subdir);
        if target_dir.exists() {
            std::fs::remove_dir_all(&target_dir).context("清理辅助工具目录失败")?;
        }

        let mut guard = self.runtimes.lock().unwrap();
        if let Some(rt) = guard.get_mut(id) {
            rt.state = AuxToolState::Idle;
            rt.progress_pct = 0;
            rt.speed_text = String::new();
            rt.error_message = None;
        }
        Ok(())
    }

    pub async fn import_local_archive(&self, id: &str, archive_path: &Path) -> Result<()> {
        if id == "face_models" {
            return crate::face_downloader::get_face_downloader()
                .import_from_zip(archive_path)
                .await;
        }

        let meta = MANAGED_BIN_TOOLS
            .iter()
            .find(|m| m.id == id)
            .ok_or_else(|| anyhow!("未知的辅助工具标识: {}", id))?;

        if !archive_path.is_file() {
            return Err(anyhow!("未找到选择的压缩包文件: {:?}", archive_path));
        }

        {
            let mut guard = self.runtimes.lock().unwrap();
            let rt = guard.entry(id.to_string()).or_default();
            if rt.state == AuxToolState::Downloading || rt.state == AuxToolState::Extracting {
                return Err(anyhow!("该组件正在下载或解压中，请稍后再试"));
            }
            rt.state = AuxToolState::Extracting;
            rt.progress_pct = 50;
            rt.speed_text = "正在导入本地组件包...".to_string();
            rt.error_message = None;
        }

        let target_dir = user_tool_dir(meta.bin_subdir);
        if let Err(e) = std::fs::create_dir_all(&target_dir) {
            let msg = format!("创建目标组件目录失败: {}", e);
            let mut guard = self.runtimes.lock().unwrap();
            let rt = guard.entry(id.to_string()).or_default();
            rt.state = AuxToolState::Failed;
            rt.speed_text = String::new();
            rt.error_message = Some(msg.clone());
            return Err(anyhow!(msg));
        }

        let zip_owned = archive_path.to_path_buf();
        let target_owned = target_dir.clone();
        let exe_names = tool_exe_names(meta.id);

        let extract_res = tokio::task::spawn_blocking(move || extract_tool_zip(&zip_owned, &target_owned, exe_names))
            .await
            .context("解压线程异常")
            .and_then(|r| r);

        let mut guard = self.runtimes.lock().unwrap();
        let rt = guard.entry(id.to_string()).or_default();
        match extract_res {
            Ok(_) => {
                rt.state = AuxToolState::Ready;
                rt.progress_pct = 100;
                rt.speed_text = "已就绪".to_string();
                rt.error_message = None;
                Ok(())
            }
            Err(e) => {
                let msg = e.to_string();
                rt.state = AuxToolState::Failed;
                rt.speed_text = String::new();
                rt.error_message = Some(msg.clone());
                Err(anyhow!(msg))
            }
        }
    }
}

async fn download_and_extract_tool(
    manager: &AuxToolsManager,
    id: &str,
    urls: &[String],
    target_dir: &Path,
    bin_subdir: &str,
    abort_flag: &AtomicBool,
) -> Result<()> {
    tokio::fs::create_dir_all(target_dir)
        .await
        .context("创建辅助工具目录失败")?;

    let temp_zip = target_dir.join(format!(".{}.download.zip", id));
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .context("初始化网络客户端失败")?;

    let mut last_err = anyhow!("下载失败");
    let mut downloaded_ok = false;

    for url in urls {
        if abort_flag.load(Ordering::SeqCst) {
            return Err(anyhow!("已取消下载"));
        }

        let resp = match client.get(url).send().await {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                last_err = anyhow!("下载地址返回异常状态 ({})", r.status());
                continue;
            }
            Err(e) => {
                last_err = anyhow!("连接下载节点失败: {}", e);
                continue;
            }
        };

        let total_size = resp.content_length().unwrap_or(0);
        let mut file = tokio::fs::File::create(&temp_zip)
            .await
            .context("创建临时安装包失败")?;
        let mut stream = resp.bytes_stream();
        let mut downloaded: u64 = 0;
        let mut last_instant = Instant::now();
        let mut bytes_since_last: u64 = 0;
        let mut stream_ok = true;

        while let Some(chunk_res) = stream.next().await {
            if abort_flag.load(Ordering::SeqCst) {
                let _ = tokio::fs::remove_file(&temp_zip).await;
                return Err(anyhow!("已取消下载"));
            }
            match chunk_res {
                Ok(chunk) => {
                    file.write_all(&chunk).await.context("写入下载数据失败")?;
                    let len = chunk.len() as u64;
                    downloaded += len;
                    bytes_since_last += len;

                    let elapsed = last_instant.elapsed();
                    if elapsed.as_millis() >= 300 {
                        let speed = (bytes_since_last as f64 / elapsed.as_secs_f64()) as u64;
                        let pct = if total_size > 0 {
                            ((downloaded as f64 / total_size as f64) * 90.0) as u32
                        } else {
                            15
                        };
                        let speed_mb = speed as f64 / (1024.0 * 1024.0);
                        let speed_text = if speed_mb >= 0.1 {
                            format!("{:.1} MB/s", speed_mb)
                        } else {
                            format!("{:.0} KB/s", speed as f64 / 1024.0)
                        };
                        let mut guard = manager.runtimes.lock().unwrap();
                        let rt = guard.entry(id.to_string()).or_default();
                        rt.progress_pct = pct.min(90);
                        rt.speed_text = speed_text;

                        last_instant = Instant::now();
                        bytes_since_last = 0;
                    }
                }
                Err(e) => {
                    last_err = anyhow!("传输中断: {}", e);
                    stream_ok = false;
                    break;
                }
            }
        }

        if stream_ok {
            file.flush().await.context("保存临时压缩包失败")?;
            downloaded_ok = true;
            break;
        }
    }

    if !downloaded_ok {
        let _ = tokio::fs::remove_file(&temp_zip).await;
        return Err(last_err);
    }

    {
        let mut guard = manager.runtimes.lock().unwrap();
        let rt = guard.entry(id.to_string()).or_default();
        rt.state = AuxToolState::Extracting;
        rt.progress_pct = 95;
        rt.speed_text = "正在解压安装...".to_string();
    }

    let zip_path_clone = temp_zip.clone();
    let target_dir_clone = target_dir.to_path_buf();
    let exe_names = tool_exe_names(id);
    let _ = bin_subdir;

    tokio::task::spawn_blocking(move || extract_tool_zip(&zip_path_clone, &target_dir_clone, exe_names))
        .await
        .context("解压线程异常")??;

    let _ = tokio::fs::remove_file(&temp_zip).await;
    Ok(())
}

fn find_exe_base_prefix(trimmed_path: &str, exe_names: &[&str]) -> Option<String> {
    #[cfg(windows)]
    let path_cmp = trimmed_path.to_ascii_lowercase();
    #[cfg(not(windows))]
    let path_cmp = trimmed_path.to_string();

    for &exe in exe_names {
        #[cfg(windows)]
        let exe_cmp = exe.to_ascii_lowercase();
        #[cfg(not(windows))]
        let exe_cmp = exe.to_string();

        if path_cmp == exe_cmp {
            return Some(String::new());
        }
        let suffix = format!("/{}", exe_cmp);
        if path_cmp.ends_with(&suffix) {
            let prefix_len = trimmed_path.len().saturating_sub(exe.len());
            return Some(trimmed_path[..prefix_len].to_string());
        }
    }
    None
}

fn extract_tool_zip(zip_path: &Path, target_dir: &Path, exe_names: &[&str]) -> Result<()> {
    let file = std::fs::File::open(zip_path).context("打开压缩包失败")?;
    let mut archive = zip::ZipArchive::new(file).context("压缩包格式无效（需为标准 .zip）")?;

    let mut matched_prefix: Option<String> = None;
    for i in 0..archive.len() {
        let entry = archive.by_index(i).context("读取压缩包条目失败")?;
        if entry.is_dir() {
            continue;
        }
        let raw_name = entry.name().replace('\\', "/");
        let trimmed = raw_name.trim_start_matches('/');
        if let Some(prefix) = find_exe_base_prefix(trimmed, exe_names) {
            // 优先选择最浅层级的匹配（更接近包根，避免误选子目录示例）
            if matched_prefix.as_ref().map_or(true, |cur| prefix.len() < cur.len()) {
                matched_prefix = Some(prefix);
            }
        }
    }

    let base_prefix = matched_prefix.ok_or_else(|| {
        anyhow!(
            "压缩包内未找到可执行文件 ({})，请确认选择了正确的组件压缩包",
            exe_names.join(" / ")
        )
    })?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).context("读取压缩包条目失败")?;
        let raw_name = entry.name().replace('\\', "/");
        let trimmed = raw_name.trim_start_matches('/');
        let rel = if base_prefix.is_empty() {
            trimmed
        } else if let Some(stripped) = trimmed.strip_prefix(&base_prefix) {
            stripped
        } else {
            continue;
        };
        if rel.is_empty() || rel.split('/').any(|s| s == ".." || s == ".") {
            continue;
        }

        let out_path = target_dir.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut outfile = std::fs::File::create(&out_path)?;
            std::io::copy(&mut entry, &mut outfile)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if let Some(mode) = entry.unix_mode() {
                    let _ = std::fs::set_permissions(&out_path, std::fs::Permissions::from_mode(mode));
                }
            }
        }
    }

    Ok(())
}
