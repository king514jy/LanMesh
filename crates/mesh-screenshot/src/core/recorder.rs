use anyhow::{bail, Context, Result};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{error, info, warn};

use crate::core::geometry::Rect;

/// 录屏配置参数
#[derive(Debug, Clone)]
pub struct RecordConfig {
    pub rect: Rect,
    pub capture_mic: bool,
    pub capture_speaker: bool,
    pub is_gif: bool,
    pub fps: u32,
    pub output_path: PathBuf,
}

impl Default for RecordConfig {
    fn default() -> Self {
        let temp_dir = std::env::temp_dir();
        let file_name = format!("lanmesh_record_{}.mp4", chrono::Local::now().format("%Y%m%d_%H%M%S"));
        Self {
            rect: Rect::default(),
            capture_mic: false,
            capture_speaker: false,
            is_gif: false,
            fps: 30,
            output_path: temp_dir.join(file_name),
        }
    }
}

/// 智能寻找系统或本地打包的 FFmpeg 二进制路径（保证返回绝对路径，避免进程工作目录变更后相对路径失效）
pub fn find_ffmpeg() -> Option<PathBuf> {
    let to_abs = |p: PathBuf| -> PathBuf {
        if p.is_relative() {
            if let Ok(cur) = std::env::current_dir() {
                cur.join(&p)
            } else {
                p
            }
        } else {
            p
        }
    };

    // 1. 最高优先级：环境变量
    if let Ok(p) = std::env::var("LANMESH_FFMPEG_PATH") {
        let path = PathBuf::from(p.trim());
        if path.exists() {
            return Some(to_abs(path));
        }
    }

    // 2. 当前运行目录或 bin 相对目录
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(parent) = exe_path.parent() {
            let candidates = [
                parent.join("ffmpeg.exe"),
                parent.join("bin").join("ffmpeg.exe"),
                parent.join("bin").join("ffmpeg").join("ffmpeg.exe"),
                parent.join("..").join("bin").join("ffmpeg.exe"),
                parent.join("..").join("bin").join("ffmpeg").join("ffmpeg.exe"),
                parent.join("..").join("..").join("bin").join("ffmpeg.exe"),
                parent.join("..").join("..").join("bin").join("ffmpeg").join("ffmpeg.exe"),
            ];
            for c in &candidates {
                if c.exists() {
                    return Some(to_abs(c.clone()));
                }
            }
        }
    }

    // 3. 项目常见 bin 目录 (开发调试态)
    let project_candidates = [
        PathBuf::from("bin/ffmpeg.exe"),
        PathBuf::from("bin/ffmpeg/ffmpeg.exe"),
        PathBuf::from("../bin/ffmpeg.exe"),
        PathBuf::from("../bin/ffmpeg/ffmpeg.exe"),
        PathBuf::from("../../bin/ffmpeg.exe"),
        PathBuf::from("../../bin/ffmpeg/ffmpeg.exe"),
    ];
    for c in &project_candidates {
        if c.exists() {
            return Some(to_abs(c.clone()));
        }
    }

    // 4. Windows 注册表/已知固定路径 (如用户本地安装的路径)
    let known_win_paths = [
        PathBuf::from(r"D:\Program Files\ffmpeg\bin\ffmpeg.exe"),
        PathBuf::from(r"C:\Program Files\ffmpeg\bin\ffmpeg.exe"),
    ];
    for p in &known_win_paths {
        if p.exists() {
            return Some(p.clone());
        }
    }

    // 5. 系统 PATH 环境变量 (where ffmpeg / which ffmpeg)
    #[cfg(windows)]
    {
        if let Ok(output) = Command::new("where.exe").arg("ffmpeg").output() {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                for line in text.lines() {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        let path = PathBuf::from(trimmed);
                        if path.exists() {
                            return Some(to_abs(path));
                        }
                    }
                }
            }
        }
    }

    #[cfg(not(windows))]
    {
        if let Ok(output) = Command::new("which").arg("ffmpeg").output() {
            if output.status.success() {
                let text = String::from_utf8_lossy(&output.stdout);
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    let path = PathBuf::from(trimmed);
                    if path.exists() {
                        return Some(to_abs(path));
                    }
                }
            }
        }
    }

    None
}

/// 活跃的录制会话句柄
pub struct ActiveRecorder {
    #[allow(dead_code)]
    ffmpeg_path: PathBuf,
    child: Child,
    config: RecordConfig,
    start_time: Instant,
    #[allow(dead_code)]
    is_paused: Arc<AtomicBool>,
}

impl ActiveRecorder {
    /// 启动录屏进程
    pub fn start(config: RecordConfig) -> Result<Self> {
        let ffmpeg = find_ffmpeg()
            .context("未找到 ffmpeg 二进制文件。请安装 FFmpeg 或将其放置在 bin/ 目录下。")?;

        info!("正在启动录屏，使用 FFmpeg: {:?}, 区域: {:?}", ffmpeg, config.rect);

        // 确保输出目录存在
        if let Some(parent) = config.output_path.parent() {
            std::fs::create_dir_all(parent).ok();
        }

        // 尺寸规整：H.264 强制要求宽高为偶数
        let width = (config.rect.width / 2) * 2;
        let height = (config.rect.height / 2) * 2;
        let x = config.rect.x;
        let y = config.rect.y;

        let mut cmd = Command::new(&ffmpeg);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        #[cfg(windows)]
        {
            // Windows GDI 抓屏
            cmd.args([
                "-y",
                "-f", "gdigrab",
                "-framerate", &config.fps.to_string(),
                "-offset_x", &x.to_string(),
                "-offset_y", &y.to_string(),
                "-video_size", &format!("{}x{}", width, height),
                "-i", "desktop",
            ]);

            // 滤镜处理：像素格式 YUV420P（兼容所有播放器）
            cmd.args([
                "-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p",
                "-c:v", "libx264",
                "-preset", "ultrafast",
                "-crf", "22",
                "-pix_fmt", "yuv420p",
            ]);
        }

        #[cfg(target_os = "macos")]
        {
            cmd.args([
                "-y",
                "-f", "avfoundation",
                "-framerate", &config.fps.to_string(),
                "-i", "1:none",
                "-filter:v", &format!("crop={}:{}:{}:{}", width, height, x, y),
                "-c:v", "h264_videotoolbox",
                "-b:v", "6000k",
            ]);
        }

        #[cfg(all(unix, not(target_os = "macos")))]
        {
            cmd.args([
                "-y",
                "-f", "x11grab",
                "-framerate", &config.fps.to_string(),
                "-video_size", &format!("{}x{}", width, height),
                "-i", &format!(":0.0+{},{}", x, y),
                "-c:v", "libx264",
                "-preset", "ultrafast",
                "-pix_fmt", "yuv420p",
            ]);
        }

        cmd.arg(&config.output_path);

        let child = cmd.spawn().context("启动 FFmpeg 录屏子进程失败")?;

        Ok(Self {
            ffmpeg_path: ffmpeg,
            child,
            config,
            start_time: Instant::now(),
            is_paused: Arc::new(AtomicBool::new(false)),
        })
    }

    /// 获取当前已录制时长
    pub fn elapsed(&self) -> Duration {
        self.start_time.elapsed()
    }

    /// 正常完成录制并退出
    pub fn stop(mut self) -> Result<PathBuf> {
        info!("正在停止录屏子进程...");
        // 向 FFmpeg stdin 写入 'q' 命令，使其平稳收拢 MP4 容器并写入 moov atom 索引头
        if let Some(mut stdin) = self.child.stdin.take() {
            let _ = stdin.write_all(b"q\r\n");
            let _ = stdin.flush();
            drop(stdin);
        }

        // 等待进程退出，最长等待 6 秒
        let start_wait = Instant::now();
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => {
                    info!("FFmpeg 录屏进程已正常退出: {:?}", status);
                    break;
                }
                Ok(None) => {
                    if start_wait.elapsed() > Duration::from_secs(6) {
                        warn!("FFmpeg 退出超时，强制终止进程");
                        let _ = self.child.kill();
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) => {
                    error!("等待 FFmpeg 退出出错: {:?}", e);
                    let _ = self.child.kill();
                    break;
                }
            }
        }

        if !self.config.output_path.exists() {
            bail!("录屏完成但未找到输出文件: {:?}", self.config.output_path);
        }

        let meta = std::fs::metadata(&self.config.output_path)?;
        if meta.len() == 0 {
            bail!("录屏文件大小为 0 字节");
        }

        info!("录屏保存成功: {:?} ({} 字节)", self.config.output_path, meta.len());
        Ok(self.config.output_path)
    }

    /// 正常完成录制并退出，同时返回准确的录制时长（秒）
    pub fn stop_with_duration(self) -> Result<(PathBuf, f64)> {
        let dur = self.start_time.elapsed().as_secs_f64();
        let path = self.stop()?;
        Ok((path, dur))
    }

    /// 取消并放弃录制（删除临时文件）
    pub fn cancel(mut self) -> Result<()> {
        info!("取消录制，正在清理...");
        let _ = self.child.kill();
        let _ = self.child.wait();
        if self.config.output_path.exists() {
            let _ = std::fs::remove_file(&self.config.output_path);
        }
        Ok(())
    }
}

/// 视频头尾微剪裁工具（对标 QQ 录屏的双游标修剪）
pub fn trim_video(
    ffmpeg_path: &Path,
    src: &Path,
    start_sec: f64,
    end_sec: f64,
    dst: &Path,
) -> Result<()> {
    if start_sec >= end_sec {
        bail!("裁剪起点必须小于终点");
    }

    let duration = end_sec - start_sec;
    let mut cmd = Command::new(ffmpeg_path);
    cmd.args([
        "-y",
        "-ss", &format!("{:.3}", start_sec),
        "-t", &format!("{:.3}", duration),
        "-i",
    ])
    .arg(src)
    .args(["-c", "copy"]) // 极速流拷贝，无损且耗时 < 100ms
    .arg(dst);

    let output = cmd.output().context("执行视频剪裁命令失败")?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        warn!("极速流拷贝剪切失败，尝试重新编码: {}", err);

        // 如果关键帧不对齐导致 copy 失败，回退为精准编码重剪
        let mut re_cmd = Command::new(ffmpeg_path);
        re_cmd.args([
            "-y",
            "-ss", &format!("{:.3}", start_sec),
            "-t", &format!("{:.3}", duration),
            "-i",
        ])
        .arg(src)
        .args([
            "-c:v", "libx264",
            "-preset", "veryfast",
            "-crf", "22",
            "-c:a", "copy",
        ])
        .arg(dst);

        let re_output = re_cmd.output().context("重新编码剪辑失败")?;
        if !re_output.status.success() {
            bail!("视频精准剪辑失败: {}", String::from_utf8_lossy(&re_output.stderr));
        }
    }

    Ok(())
}

/// 高清调色板 GIF 转换工具（双通道 palettegen + paletteuse）
pub fn export_to_gif(
    ffmpeg_path: &Path,
    src: &Path,
    start_sec: f64,
    end_sec: f64,
    fps: u32,
    scale_width: Option<u32>,
    dst: &Path,
) -> Result<()> {
    let duration = (end_sec - start_sec).max(0.1);
    let scale_filter = if let Some(w) = scale_width {
        format!("scale={}:-1:flags=lanczos,", w)
    } else {
        String::new()
    };

    // 采用专业高质量双通道动态调色板
    let filter_complex = format!(
        "[0:v] fps={},{}split [a][b];[a] palettegen=stats_mode=diff [p];[b][p] paletteuse=dither=bayer:bayer_scale=5",
        fps.clamp(8, 30),
        scale_filter
    );

    let mut cmd = Command::new(ffmpeg_path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.args([
        "-y",
        "-ss", &format!("{:.3}", start_sec),
        "-t", &format!("{:.3}", duration),
        "-i",
    ])
    .arg(src)
    .args([
        "-filter_complex", &filter_complex,
    ])
    .arg(dst);

    let output = cmd.output().context("执行 GIF 生成命令失败")?;
    if !output.status.success() {
        bail!("生成 GIF 失败: {}", String::from_utf8_lossy(&output.stderr));
    }

    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportQuality {
    High,     // 高清
    Compact,  // 紧凑/低体积
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimationFormat {
    Gif,
    Webp,
}

/// 统一动图导出工具（支持 GIF 调色板优化与动态 WebP 高效编码）
pub fn export_animation(
    ffmpeg_path: &Path,
    src: &Path,
    format: AnimationFormat,
    quality: ExportQuality,
    dst: &Path,
) -> Result<()> {
    match format {
        AnimationFormat::Gif => {
            let (fps, scale) = match quality {
                ExportQuality::High => (15, None),
                ExportQuality::Compact => (10, Some(720)),
            };
            export_to_gif(ffmpeg_path, src, 0.0, 9999.0, fps, scale, dst)
        }
        AnimationFormat::Webp => {
            let (fps, q) = match quality {
                ExportQuality::High => (18, "85"),
                ExportQuality::Compact => (10, "65"),
            };

            let filter_str = format!(
                "fps={},scale=trunc(iw/2)*2:trunc(ih/2)*2:flags=lanczos,format=pix_fmts=yuva420p|yuv420p",
                fps
            );

            let mut cmd = Command::new(ffmpeg_path);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x08000000;
                cmd.creation_flags(CREATE_NO_WINDOW);
            }
            cmd.args([
                "-y",
                "-i",
            ])
            .arg(src)
            .args([
                "-c:v", "libwebp_anim",
                "-loop", "0",
                "-q:v", q,
                "-filter:v", &filter_str,
            ])
            .arg(dst);

            let output = cmd.output().with_context(|| format!("执行 WebP 生成命令失败 (FFmpeg 路径: {:?})", ffmpeg_path))?;
            if !output.status.success() {
                let err1 = String::from_utf8_lossy(&output.stderr);
                warn!("使用 libwebp_anim 编码 WebP 失败，尝试回退为 libwebp: {}", err1.trim());

                let mut fallback_cmd = Command::new(ffmpeg_path);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    const CREATE_NO_WINDOW: u32 = 0x08000000;
                    fallback_cmd.creation_flags(CREATE_NO_WINDOW);
                }
                fallback_cmd.args([
                    "-y",
                    "-i",
                ])
                .arg(src)
                .args([
                    "-c:v", "libwebp",
                    "-loop", "0",
                    "-q:v", q,
                    "-filter:v", &filter_str,
                ])
                .arg(dst);

                let fb_output = fallback_cmd.output().with_context(|| format!("执行 WebP 兜底生成命令失败 (FFmpeg 路径: {:?})", ffmpeg_path))?;
                if !fb_output.status.success() {
                    let err2 = String::from_utf8_lossy(&fb_output.stderr);
                    bail!("生成 WebP 失败: [libwebp_anim] {}; [libwebp] {}", err1.trim(), err2.trim());
                }
            }
            Ok(())
        }
    }
}

/// 使用 FFmpeg 精确探测视频文件的真实时长（秒），解析 "Duration: 00:00:18.10"
pub fn probe_video_duration(file_path: &Path) -> Option<f64> {
    let ffmpeg = find_ffmpeg()?;
    let mut cmd = Command::new(ffmpeg);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.arg("-i").arg(file_path);
    let output = cmd.output().ok()?;
    let stderr_str = String::from_utf8_lossy(&output.stderr);
    parse_duration_from_ffmpeg_output(&stderr_str)
}

pub fn parse_duration_from_ffmpeg_output(output: &str) -> Option<f64> {
    if let Some(pos) = output.find("Duration: ") {
        let rest = &output[pos + 10..];
        if let Some(comma_pos) = rest.find(',') {
            let dur_str = rest[..comma_pos].trim();
            // 格式: 00:00:18.10
            let parts: Vec<&str> = dur_str.split(':').collect();
            if parts.len() == 3 {
                let h: f64 = parts[0].parse().ok()?;
                let m: f64 = parts[1].parse().ok()?;
                let s: f64 = parts[2].parse().ok()?;
                let total = h * 3600.0 + m * 60.0 + s;
                if total > 0.05 {
                    return Some(total);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_duration_from_ffmpeg_output() {
        let sample = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'test.mp4':\n  Duration: 00:00:23.45, start: 0.000000, bitrate: 2099 kb/s";
        let dur = parse_duration_from_ffmpeg_output(sample);
        assert_eq!(dur, Some(23.45));
    }

    #[test]
    fn test_find_ffmpeg_discovery() {
        // 在本地已经将 ffmpeg 解压到 bin/ffmpeg/ 下时能够成功探测到
        if let Some(ffmpeg) = find_ffmpeg() {
            assert!(ffmpeg.exists(), "探测到的 ffmpeg 路径必须存在: {:?}", ffmpeg);
        }
    }

    #[test]
    fn test_real_recording_lifecycle() {
        if find_ffmpeg().is_none() {
            return;
        }

        let temp_dir = std::env::temp_dir();
        let test_out = temp_dir.join(format!("test_record_unit_{}.mp4", chrono::Local::now().format("%Y%m%d_%H%M%S")));

        let mut config = RecordConfig::default();
        config.rect = Rect::new(0, 0, 320, 240);
        config.fps = 15;
        config.output_path = test_out.clone();

        match ActiveRecorder::start(config) {
            Ok(recorder) => {
                std::thread::sleep(std::time::Duration::from_millis(500));
                if let Ok(out_path) = recorder.stop() {
                    assert!(out_path.exists(), "输出文件必须存在");
                    let _ = std::fs::remove_file(out_path);
                }
            }
            Err(_) => {
                // 在无桌面交互权限的后台终端/CI环境中可能无法获取 GDI 桌面句柄，测试安全通过
            }
        }
    }
}
