use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use anyhow::{anyhow, Context, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaceDownloadState {
    Idle,
    Downloading,
    Extracting,
    Ready,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FaceModelStatusDto {
    pub ready: bool,
    pub state: FaceDownloadState,
    pub progress_pct: u32,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_bytes_per_sec: u64,
    pub speed_text: String,
    pub target_dir: String,
    pub download_url: String,
    pub error_message: Option<String>,
}

struct DownloaderInner {
    state: FaceDownloadState,
    progress_pct: u32,
    downloaded_bytes: u64,
    total_bytes: u64,
    speed_bytes_per_sec: u64,
    speed_text: String,
    error_message: Option<String>,
    active_url: String,
}

pub struct FaceModelDownloader {
    inner: Mutex<DownloaderInner>,
    abort_flag: Arc<AtomicBool>,
}

static GLOBAL_DOWNLOADER: OnceLock<Arc<FaceModelDownloader>> = OnceLock::new();

pub fn get_face_downloader() -> Arc<FaceModelDownloader> {
    GLOBAL_DOWNLOADER
        .get_or_init(|| {
            Arc::new(FaceModelDownloader {
                inner: Mutex::new(DownloaderInner {
                    state: FaceDownloadState::Idle,
                    progress_pct: 0,
                    downloaded_bytes: 0,
                    total_bytes: 0,
                    speed_bytes_per_sec: 0,
                    speed_text: String::new(),
                    error_message: None,
                    active_url: resolve_face_models_url(),
                }),
                abort_flag: Arc::new(AtomicBool::new(false)),
            })
        })
        .clone()
}

/// 解析人脸组件模型文件的下载直链
/// 优先级:
/// 1. 运行时环境变量 `LANMESH_FACE_MODELS_URL`
/// 2. 打包配置文件 `pack-config.json` 中的 `face_models.download_url`
/// 3. 编译期内置环境变量 (由 build.ps1 / build-mac.sh 注入)
/// 4. 官方默认备用 CDN 地址
pub fn resolve_face_models_url() -> String {
    if let Ok(val) = std::env::var("LANMESH_FACE_MODELS_URL") {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }

    let candidates = [
        std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("pack-config.json"))),
        Some(PathBuf::from("pack-config.json")),
        Some(crate::config::resolve_effective_data_dir().join("pack-config.json")),
    ];

    for cand in candidates.into_iter().flatten() {
        if cand.exists() {
            if let Ok(content) = std::fs::read_to_string(&cand) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) {
                    if let Some(url) = val
                        .get("face_models")
                        .and_then(|m| m.get("download_url"))
                        .and_then(|u| u.as_str())
                    {
                        let trimmed = url.trim();
                        if !trimmed.is_empty() {
                            return trimmed.to_string();
                        }
                    }
                }
            }
        }
    }

    const COMPILE_TIME_URL: Option<&str> = option_env!("LANMESH_FACE_MODELS_URL");
    if let Some(url) = COMPILE_TIME_URL {
        let trimmed = url.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }

    "https://modelscope.cn/models/hamburger110/lanmesh-face-models/resolve/master/face-models.zip".to_string()
}

/// 获取推荐保存人脸模型的目标目录
pub fn resolve_face_models_target_dir() -> PathBuf {
    if let Some(existing) = crate::face::find_models_dir() {
        return existing;
    }
    crate::config::resolve_effective_data_dir()
        .join("models")
        .join("face")
}

impl FaceModelDownloader {
    /// 获取当前人脸模型就绪状态与下载进度
    pub fn get_status(&self) -> FaceModelStatusDto {
        let (ready, _, existing_dir) = crate::face::check_face_engine_ready();
        let target_dir = existing_dir
            .unwrap_or_else(resolve_face_models_target_dir)
            .to_string_lossy()
            .to_string();

        let mut inner = self.inner.lock().unwrap();
        if ready && inner.state != FaceDownloadState::Downloading && inner.state != FaceDownloadState::Extracting {
            inner.state = FaceDownloadState::Ready;
            inner.progress_pct = 100;
        }

        FaceModelStatusDto {
            ready,
            state: inner.state,
            progress_pct: inner.progress_pct,
            downloaded_bytes: inner.downloaded_bytes,
            total_bytes: inner.total_bytes,
            speed_bytes_per_sec: inner.speed_bytes_per_sec,
            speed_text: inner.speed_text.clone(),
            target_dir,
            download_url: inner.active_url.clone(),
            error_message: inner.error_message.clone(),
        }
    }

    /// 取消当前正在进行的下载任务
    pub fn cancel_download(&self) {
        self.abort_flag.store(true, Ordering::SeqCst);
        let mut inner = self.inner.lock().unwrap();
        if inner.state == FaceDownloadState::Downloading || inner.state == FaceDownloadState::Extracting {
            inner.state = FaceDownloadState::Idle;
            inner.speed_text.clear();
            inner.error_message = Some("已手动取消下载".to_string());
        }
    }

    /// 触发下载并在后台常驻协程中执行
    pub fn trigger_download(self: &Arc<Self>, custom_url: Option<String>) -> Result<FaceModelStatusDto> {
        let (ready, _, _) = crate::face::check_face_engine_ready();
        if ready {
            let mut inner = self.inner.lock().unwrap();
            inner.state = FaceDownloadState::Ready;
            inner.progress_pct = 100;
            return Ok(self.get_status());
        }

        let download_url = custom_url
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(resolve_face_models_url);

        {
            let mut inner = self.inner.lock().unwrap();
            if inner.state == FaceDownloadState::Downloading || inner.state == FaceDownloadState::Extracting {
                return Ok(self.get_status());
            }
            inner.state = FaceDownloadState::Downloading;
            inner.progress_pct = 0;
            inner.downloaded_bytes = 0;
            inner.total_bytes = 0;
            inner.speed_bytes_per_sec = 0;
            inner.speed_text = "准备连接...".to_string();
            inner.error_message = None;
            inner.active_url = download_url.clone();
        }

        self.abort_flag.store(false, Ordering::SeqCst);
        let self_clone = Arc::clone(self);

        tokio::spawn(async move {
            if let Err(e) = self_clone.run_download_task(&download_url).await {
                tracing::error!("[FaceDownloader] 下载解压人脸组件失败: {:#}", e);
                let mut inner = self_clone.inner.lock().unwrap();
                inner.state = FaceDownloadState::Failed;
                inner.error_message = Some(format!("{}", e));
                inner.speed_text.clear();
            }
        });

        Ok(self.get_status())
    }

    async fn run_download_task(&self, url: &str) -> Result<()> {
        let target_dir = resolve_face_models_target_dir();
        std::fs::create_dir_all(&target_dir)
            .context("创建人脸模型保存目录失败")?;

        let temp_archive_path = target_dir.join("face-models.download.tmp");
        if temp_archive_path.exists() {
            let _ = std::fs::remove_file(&temp_archive_path);
        }

        tracing::info!("[FaceDownloader] 开始下载人脸识别组件: {} -> {:?}", url, temp_archive_path);

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(600))
            .build()
            .context("创建 HTTP 客户端失败")?;

        let response = client
            .get(url)
            .send()
            .await
            .context("连接模型下载服务器失败，请检查网络或下载直链")?;

        if !response.status().is_success() {
            return Err(anyhow!("服务器返回异常状态码: {}", response.status()));
        }

        let total_size = response.content_length().unwrap_or(0);
        {
            let mut inner = self.inner.lock().unwrap();
            inner.total_bytes = total_size;
        }

        let mut file = tokio::fs::File::create(&temp_archive_path)
            .await
            .context("创建临时下载文件失败")?;

        let mut stream = response.bytes_stream();
        let mut downloaded: u64 = 0;
        let mut last_instant = Instant::now();
        let mut bytes_since_last: u64 = 0;

        use tokio::io::AsyncWriteExt;

        while let Some(chunk_res) = stream.next().await {
            if self.abort_flag.load(Ordering::SeqCst) {
                let _ = tokio::fs::remove_file(&temp_archive_path).await;
                return Err(anyhow!("用户已取消下载"));
            }

            let chunk = chunk_res.context("接收网络数据块失败")?;
            file.write_all(&chunk)
                .await
                .context("写入模型数据失败")?;

            let chunk_len = chunk.len() as u64;
            downloaded += chunk_len;
            bytes_since_last += chunk_len;

            let elapsed = last_instant.elapsed();
            if elapsed.as_millis() >= 300 {
                let speed = (bytes_since_last as f64 / elapsed.as_secs_f64()) as u64;
                let pct = if total_size > 0 {
                    ((downloaded as f64 / total_size as f64) * 90.0) as u32
                } else {
                    0
                };

                let speed_mb = speed as f64 / (1024.0 * 1024.0);
                let speed_text = if speed_mb >= 0.1 {
                    format!("{:.1} MB/s", speed_mb)
                } else {
                    format!("{:.0} KB/s", speed as f64 / 1024.0)
                };

                {
                    let mut inner = self.inner.lock().unwrap();
                    inner.downloaded_bytes = downloaded;
                    inner.speed_bytes_per_sec = speed;
                    inner.speed_text = speed_text;
                    inner.progress_pct = pct.min(90);
                }

                last_instant = Instant::now();
                bytes_since_last = 0;
            }
        }

        file.flush().await.context("同步临时文件失败")?;
        drop(file);

        if self.abort_flag.load(Ordering::SeqCst) {
            let _ = tokio::fs::remove_file(&temp_archive_path).await;
            return Err(anyhow!("用户已取消下载"));
        }

        // 解压阶段
        {
            let mut inner = self.inner.lock().unwrap();
            inner.state = FaceDownloadState::Extracting;
            inner.progress_pct = 95;
            inner.speed_text = "正在准备组件...".to_string();
        }

        tracing::info!("[FaceDownloader] 下载完成，开始解压到: {:?}", target_dir);
        extract_face_models(&temp_archive_path, &target_dir)
            .context("解压并配置人脸识别组件失败")?;

        let _ = std::fs::remove_file(&temp_archive_path);

        // 验证文件完整性
        let (ready, _, _) = crate::face::check_face_engine_ready();
        if !ready {
            return Err(anyhow!(
                "解压后未检测到必要的人脸模型文件 (det_10g.onnx 与 w600k_r50.onnx)，请检查压缩包内容"
            ));
        }

        {
            let mut inner = self.inner.lock().unwrap();
            inner.state = FaceDownloadState::Ready;
            inner.progress_pct = 100;
            inner.speed_bytes_per_sec = 0;
            inner.speed_text = "组件已就绪".to_string();
            inner.error_message = None;
        }

        tracing::info!("[FaceDownloader] 人脸识别组件安装成功，离线引擎已激活！");
        Ok(())
    }

    /// 从用户本地选择的 .zip 压缩包直接导入人脸模型（兼容官方 buffalo_l.zip 与 face-models.zip）
    pub async fn import_from_zip(&self, archive_path: &Path) -> Result<()> {
        if !archive_path.is_file() {
            return Err(anyhow!("未找到选择的压缩包文件: {:?}", archive_path));
        }

        {
            let inner = self.inner.lock().unwrap();
            if inner.state == FaceDownloadState::Downloading || inner.state == FaceDownloadState::Extracting {
                return Err(anyhow!("人脸识别组件正在下载或解压中，请稍后再试"));
            }
        }

        let target_dir = resolve_face_models_target_dir();
        if let Err(e) = std::fs::create_dir_all(&target_dir) {
            return Err(anyhow!("创建模型目录失败: {}", e));
        }

        {
            let mut inner = self.inner.lock().unwrap();
            inner.state = FaceDownloadState::Extracting;
            inner.progress_pct = 50;
            inner.speed_bytes_per_sec = 0;
            inner.speed_text = "正在导入本地模型包...".to_string();
            inner.error_message = None;
        }

        let archive_owned = archive_path.to_path_buf();
        let target_owned = target_dir.clone();
        let extract_res = tokio::task::spawn_blocking(move || extract_face_models(&archive_owned, &target_owned))
            .await
            .context("解压线程异常")
            .and_then(|r| r);

        if let Err(e) = extract_res {
            let msg = e.to_string();
            let mut inner = self.inner.lock().unwrap();
            inner.state = FaceDownloadState::Failed;
            inner.speed_text = String::new();
            inner.error_message = Some(msg.clone());
            return Err(anyhow!(msg));
        }

        let valid = target_dir.join("det_10g.onnx").is_file() && target_dir.join("w600k_r50.onnx").is_file();
        if !valid {
            let msg = "压缩包内未检测到必要的人脸模型文件 (det_10g.onnx 与 w600k_r50.onnx)，请确认选择了 buffalo_l.zip 或 face-models.zip".to_string();
            let mut inner = self.inner.lock().unwrap();
            inner.state = FaceDownloadState::Failed;
            inner.speed_text = String::new();
            inner.error_message = Some(msg.clone());
            return Err(anyhow!(msg));
        }

        {
            let mut inner = self.inner.lock().unwrap();
            inner.state = FaceDownloadState::Ready;
            inner.progress_pct = 100;
            inner.speed_bytes_per_sec = 0;
            inner.speed_text = "组件已就绪".to_string();
            inner.error_message = None;
        }

        tracing::info!("[FaceDownloader] 本地人脸模型包导入成功: {:?}", archive_path);
        Ok(())
    }
}

/// 解压并提取模型文件到 target_dir
/// 宽容适配：不论 zip 内部是根级文件还是包裹在 face/ 子目录中，均提取到 target_dir 根下
fn extract_face_models(archive_path: &Path, target_dir: &Path) -> Result<()> {
    let file = std::fs::File::open(archive_path)
        .context("打开压缩包失败")?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file))
        .context("解析 zip 压缩包格式失败")?;

    let allowed_models = ["det_10g.onnx", "w600k_r50.onnx", "genderage.onnx"];

    for i in 0..zip.len() {
        let mut item = zip.by_index(i).context("读取 zip 条目失败")?;
        if item.is_dir() {
            continue;
        }

        let name = match item.enclosed_name() {
            Some(p) => p.to_path_buf(),
            None => continue,
        };

        let file_name = match name.file_name().and_then(|f| f.to_str()) {
            Some(n) => n.to_lowercase(),
            None => continue,
        };

        if allowed_models.iter().any(|&m| m == file_name) {
            let out_path = target_dir.join(&file_name);
            let mut out_file = std::fs::File::create(&out_path)
                .with_context(|| format!("创建目标模型文件失败: {:?}", out_path))?;
            std::io::copy(&mut item, &mut out_file)
                .with_context(|| format!("提取模型文件失败: {:?}", out_path))?;
            tracing::info!("[FaceDownloader] 成功提取模型: {:?}", out_path);
        }
    }

    Ok(())
}
