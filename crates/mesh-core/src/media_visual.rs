use anyhow::{anyhow, Context, Result};
use image::{DynamicImage, GenericImageView, ImageFormat, RgbImage, imageops};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

/// 独立 AI 视觉临时缓存上限（自动按修改时间淘汰最旧文件，绝不污染 CoverFlow 缩略图目录）
const MAX_VISUAL_CACHE_FILES: usize = 200;

/// 准备完成的视觉资产元信息（统一交付标准 .jpg/.png，确保全模型兼容）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreparedMediaVisual {
    pub visual_path: PathBuf,
    pub media_type: String, // "image" | "video"
    pub width: u32,
    pub height: u32,
    pub duration_secs: Option<f64>,
    pub frame_count: usize,
    pub grid: String, // "1x1" | "2x3" | "3x3" | "4x3" | "4x4"
    pub timestamps: Vec<f64>,
    pub taken_at_display: String,
    pub reused_source: bool,
}

/// 解析独立 AI 视觉临时缓存目录：%TEMP%/lanmesh_ai_visual
pub fn resolve_ai_visual_cache_dir() -> PathBuf {
    let dir = std::env::temp_dir().join("lanmesh_ai_visual");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// 超过上限时按修改时间淘汰最旧的临时视觉缓存文件
pub fn prune_visual_cache_if_needed(dir: &Path, max_files: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, std::time::SystemTime)> = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            let mtime = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            files.push((p, mtime));
        }
    }
    if files.len() <= max_files {
        return;
    }
    files.sort_by_key(|(_, t)| *t);
    let remove_count = files.len().saturating_sub(max_files);
    for (p, _) in files.into_iter().take(remove_count) {
        let _ = std::fs::remove_file(p);
    }
}

/// 真实拍摄时间三级矫正（继承 phone-nas 实战逻辑）：
/// 1) 优先 EXIF taken_at；2) 其次路径/文件名中的 YYYY-MM-DD 或 YYYYMMDD；3) 兜底文件 modified_at
pub fn resolve_real_taken_date(
    file_path: &Path,
    exif_taken_at: Option<i64>,
    modified_at: i64,
) -> String {
    if let Some(ts) = exif_taken_at {
        if ts > 0 {
            let dt = if ts > 1_000_000_000_000 {
                chrono::DateTime::from_timestamp_millis(ts)
            } else {
                chrono::DateTime::from_timestamp(ts, 0)
            };
            if let Some(d) = dt {
                return d
                    .with_timezone(&chrono::Local)
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string();
            }
        }
    }

    let path_str = file_path.to_string_lossy();
    if let Some(date_from_path) = extract_date_from_path(&path_str) {
        return date_from_path;
    }

    if modified_at > 0 {
        let dt = if modified_at > 1_000_000_000_000 {
            chrono::DateTime::from_timestamp_millis(modified_at)
        } else {
            chrono::DateTime::from_timestamp(modified_at, 0)
        };
        if let Some(d) = dt {
            return d
                .with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string();
        }
    }

    String::new()
}

fn extract_date_from_path(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let len = bytes.len();
    for i in 0..len {
        if i + 4 > len {
            break;
        }
        // 匹配 2000..2039 年份前缀
        if bytes[i] == b'2' && bytes[i + 1] == b'0' && (b'0'..=b'3').contains(&bytes[i + 2]) && bytes[i + 3].is_ascii_digit() {
            // YYYY-MM-DD 或 YYYY_MM_DD 或 YYYY.MM.DD
            if i + 10 <= len
                && matches!(bytes[i + 4], b'-' | b'_' | b'.')
                && bytes[i + 5].is_ascii_digit()
                && bytes[i + 6].is_ascii_digit()
                && matches!(bytes[i + 7], b'-' | b'_' | b'.')
                && bytes[i + 8].is_ascii_digit()
                && bytes[i + 9].is_ascii_digit()
            {
                let y = &raw[i..i + 4];
                let m: u32 = raw[i + 5..i + 7].parse().unwrap_or(0);
                let d: u32 = raw[i + 8..i + 10].parse().unwrap_or(0);
                if (1..=12).contains(&m) && (1..=31).contains(&d) {
                    return Some(format!("{}-{:02}-{:02}", y, m, d));
                }
            }
            // YYYYMMDD
            if i + 8 <= len && bytes[i..i + 8].iter().all(|b| b.is_ascii_digit()) {
                let y = &raw[i..i + 4];
                let m: u32 = raw[i + 4..i + 6].parse().unwrap_or(0);
                let d: u32 = raw[i + 6..i + 8].parse().unwrap_or(0);
                if (1..=12).contains(&m) && (1..=31).contains(&d) {
                    return Some(format!("{}-{:02}-{:02}", y, m, d));
                }
            }
        }
    }
    None
}

/// 为图片准备 AI 可直接读取的标准 .jpg/.png 视觉文件（零污染 CoverFlow 缩略图缓存）
pub fn prepare_image_visual(
    file_path: &Path,
    file_hash: &str,
    mime_type: &str,
    existing_hd_webp: Option<&Path>,
    modified_at: i64,
) -> Result<PreparedMediaVisual> {
    let cache_dir = resolve_ai_visual_cache_dir();
    let out_jpg = cache_dir.join(format!("{}.jpg", file_hash));

    let photo_meta = crate::photo::extract_photo_metadata(file_path);
    let orientation = photo_meta.as_ref().map(|m| m.orientation).unwrap_or(1);
    let exif_taken = photo_meta.as_ref().and_then(|m| m.taken_at);
    let taken_at_display = resolve_real_taken_date(file_path, exif_taken, modified_at);

    // 0. 若临时缓存里已有，直接复用
    if out_jpg.exists() {
        let (w, h) = crate::thumbnail::probe_image_dimensions(&out_jpg).unwrap_or((1024, 768));
        return Ok(PreparedMediaVisual {
            visual_path: out_jpg,
            media_type: "image".to_string(),
            width: w,
            height: h,
            duration_secs: None,
            frame_count: 1,
            grid: "1x1".to_string(),
            timestamps: Vec::new(),
            taken_at_display,
            reused_source: false,
        });
    }

    // 1. 轻量标准 JPG/PNG 原图直出（<= 500KB、<= 1280px 且无需 EXIF 旋转）
    let ext = file_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if matches!(ext.as_str(), "jpg" | "jpeg" | "png") && orientation == 1 {
        if let Ok(meta) = std::fs::metadata(file_path) {
            if meta.len() <= 512 * 1024 {
                if let Some((w, h)) = crate::thumbnail::probe_image_dimensions(file_path) {
                    if w <= 1280 && h <= 1280 {
                        return Ok(PreparedMediaVisual {
                            visual_path: file_path.to_path_buf(),
                            media_type: "image".to_string(),
                            width: w,
                            height: h,
                            duration_secs: None,
                            frame_count: 1,
                            grid: "1x1".to_string(),
                            timestamps: Vec::new(),
                            taken_at_display,
                            reused_source: true,
                        });
                    }
                }
            }
        }
    }

    // 2. 已有 CoverFlow _1024.webp 时快速转存为标准 .jpg（免重解几十 MB 原图）
    if let Some(hd_path) = existing_hd_webp {
        if hd_path.exists() {
            if let Ok(img) = image::open(hd_path) {
                let (w, h) = img.dimensions();
                if img.to_rgb8().save_with_format(&out_jpg, ImageFormat::Jpeg).is_ok() {
                    prune_visual_cache_if_needed(&cache_dir, MAX_VISUAL_CACHE_FILES);
                    return Ok(PreparedMediaVisual {
                        visual_path: out_jpg,
                        media_type: "image".to_string(),
                        width: w,
                        height: h,
                        duration_secs: None,
                        frame_count: 1,
                        grid: "1x1".to_string(),
                        timestamps: Vec::new(),
                        taken_at_display,
                        reused_source: false,
                    });
                }
            }
        }
    }

    // 3. PSD 特殊分支
    if crate::psd_helper::is_psd_file(file_path, Some(mime_type)) {
        crate::psd_helper::generate_psd_thumbnail(file_path, &out_jpg, 1024, 1024)?;
        let (w, h) = crate::thumbnail::probe_image_dimensions(&out_jpg).unwrap_or((1024, 768));
        prune_visual_cache_if_needed(&cache_dir, MAX_VISUAL_CACHE_FILES);
        return Ok(PreparedMediaVisual {
            visual_path: out_jpg,
            media_type: "image".to_string(),
            width: w,
            height: h,
            duration_secs: None,
            frame_count: 1,
            grid: "1x1".to_string(),
            timestamps: Vec::new(),
            taken_at_display,
            reused_source: false,
        });
    }

    // 4. 通用大图解码 + EXIF 旋转校正 + 1024px 边界等比缩放 -> 标准 JPEG
    let reader = image::ImageReader::open(file_path)
        .context("无法打开源图片")?
        .with_guessed_format()
        .context("无法识别图片格式")?;
    let raw_img = reader.decode().context("解码图片失败")?;
    let oriented = crate::photo::apply_exif_orientation(raw_img, orientation);
    let (ow, oh) = oriented.dimensions();
    let resized = if ow > 1024 || oh > 1024 {
        oriented.thumbnail(1024, 1024)
    } else {
        oriented
    };
    let (w, h) = resized.dimensions();
    resized
        .to_rgb8()
        .save_with_format(&out_jpg, ImageFormat::Jpeg)
        .context("保存临时视觉 JPEG 失败")?;
    prune_visual_cache_if_needed(&cache_dir, MAX_VISUAL_CACHE_FILES);

    Ok(PreparedMediaVisual {
        visual_path: out_jpg,
        media_type: "image".to_string(),
        width: w,
        height: h,
        duration_secs: None,
        frame_count: 1,
        grid: "1x1".to_string(),
        timestamps: Vec::new(),
        taken_at_display,
        reused_source: false,
    })
}

fn create_hidden_command(bin: &Path) -> Command {
    let mut cmd = Command::new(bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    cmd
}

/// 探测视频时长（秒）：通过 ffmpeg -hide_banner -i 高速解析视频头部 Duration 元数据
pub fn get_video_duration_secs(video_path: &Path, ffmpeg_path: &Path) -> Result<f64> {
    let clean_str = video_path.to_string_lossy();
    let clean_path = clean_str.strip_prefix(r"\\?\").unwrap_or(&clean_str);

    // 通过 ffmpeg -i 的 stderr 解析 "Duration: HH:MM:SS.xx"
    let out = create_hidden_command(ffmpeg_path)
        .args(["-hide_banner", "-i", clean_path])
        .output()
        .context("执行 ffmpeg 探测时长失败")?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    if let Some(pos) = stderr.find("Duration:") {
        let rest = &stderr[pos + "Duration:".len()..];
        let token = rest.split(',').next().unwrap_or("").trim();
        let parts: Vec<&str> = token.split(':').collect();
        if parts.len() == 3 {
            let h: f64 = parts[0].trim().parse().unwrap_or(0.0);
            let m: f64 = parts[1].trim().parse().unwrap_or(0.0);
            let s: f64 = parts[2].trim().parse().unwrap_or(0.0);
            let total = h * 3600.0 + m * 60.0 + s;
            if total > 0.0 {
                return Ok(total);
            }
        }
    }

    Err(anyhow!("未能通过 ffmpeg 探测到视频时长"))
}

/// 5 档时长自适应视频故事板生成（完整继承 phone-nas 策略 + 竖屏防拉伸黑边适配）
pub fn prepare_video_storyboard(
    video_path: &Path,
    file_hash: &str,
    modified_at: i64,
) -> Result<PreparedMediaVisual> {
    let ffmpeg_path = crate::find_binary("ffmpeg")
        .ok_or_else(|| anyhow!("未找到内置或系统 ffmpeg，无法抽取视频关键帧"))?;
    let cache_dir = resolve_ai_visual_cache_dir();
    let out_jpg = cache_dir.join(format!("{}_storyboard.jpg", file_hash));
    let taken_at_display = resolve_real_taken_date(video_path, None, modified_at);

    let duration = get_video_duration_secs(video_path, &ffmpeg_path)
        .unwrap_or(30.0)
        .max(1.0);

    // 5 档自适应网格与采样比例
    let (rows, cols, cell_w, cell_h, ratios): (u32, u32, u32, u32, Vec<f64>) = if duration < 10.0 {
        (1, 1, 480, 270, vec![0.35])
    } else if duration <= 120.0 {
        (2, 3, 360, 202, vec![0.08, 0.25, 0.42, 0.58, 0.75, 0.92])
    } else if duration <= 600.0 {
        (
            3,
            3,
            320,
            180,
            vec![0.05, 0.15, 0.28, 0.40, 0.50, 0.62, 0.75, 0.85, 0.95],
        )
    } else if duration <= 1800.0 {
        (
            4,
            3,
            320,
            180,
            vec![
                0.04, 0.12, 0.20, 0.28, 0.36, 0.44, 0.52, 0.60, 0.68, 0.76, 0.85, 0.94,
            ],
        )
    } else {
        (
            4,
            4,
            320,
            180,
            vec![
                0.03, 0.09, 0.15, 0.21, 0.27, 0.33, 0.39, 0.45, 0.52, 0.58, 0.64, 0.70, 0.77,
                0.84, 0.90, 0.96,
            ],
        )
    };

    let grid = format!("{}x{}", rows, cols);
    let timestamps: Vec<f64> = ratios
        .iter()
        .map(|&r| ((r * duration).max(0.1) * 10.0).round() / 10.0)
        .collect();

    if out_jpg.exists() {
        let (w, h) = crate::thumbnail::probe_image_dimensions(&out_jpg)
            .unwrap_or((cols * cell_w, rows * cell_h));
        return Ok(PreparedMediaVisual {
            visual_path: out_jpg,
            media_type: "video".to_string(),
            width: w,
            height: h,
            duration_secs: Some((duration * 10.0).round() / 10.0),
            frame_count: timestamps.len(),
            grid,
            timestamps,
            taken_at_display,
            reused_source: false,
        });
    }

    let clean_str = video_path.to_string_lossy();
    let clean_path = clean_str.strip_prefix(r"\\?\").unwrap_or(&clean_str);
    let temp_dir = std::env::temp_dir().join(format!("lm_vstory_{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&temp_dir);

    let grid_w = cols * cell_w;
    let grid_h = rows * cell_h;
    let mut canvas = RgbImage::new(grid_w, grid_h);
    let mut extracted_count = 0usize;

    // 竖屏防拉伸滤镜：等比缩放入格 + 黑边居中填充
    let vf_arg = format!(
        "scale={}:{}:force_original_aspect_ratio=decrease,pad={}:{}:(ow-iw)/2:(oh-ih)/2:black",
        cell_w, cell_h, cell_w, cell_h
    );

    for (idx, &ts) in timestamps.iter().enumerate() {
        let frame_file = temp_dir.join(format!("f_{}.jpg", idx));
        let frame_str = frame_file.to_string_lossy().to_string();

        let res = create_hidden_command(&ffmpeg_path)
            .args([
                "-y",
                "-ss",
                &format!("{:.2}", ts),
                "-i",
                clean_path,
                "-frames:v",
                "1",
                "-vf",
                &vf_arg,
                &frame_str,
            ])
            .output();

        if let Ok(out) = res {
            if out.status.success() && frame_file.exists() {
                if let Ok(dyn_img) = image::open(&frame_file) {
                    let row = (idx as u32) / cols;
                    let col = (idx as u32) % cols;
                    let x = col * cell_w;
                    let y = row * cell_h;
                    let rgb = dyn_img.to_rgb8();
                    imageops::replace(&mut canvas, &rgb, x as i64, y as i64);
                    extracted_count += 1;
                }
            }
        }
        let _ = std::fs::remove_file(&frame_file);
    }

    let _ = std::fs::remove_dir_all(&temp_dir);

    if extracted_count == 0 {
        return Err(anyhow!("FFmpeg 未能从视频中抽取到有效画面帧"));
    }

    DynamicImage::ImageRgb8(canvas)
        .save_with_format(&out_jpg, ImageFormat::Jpeg)
        .context("保存视频故事板 JPEG 失败")?;
    prune_visual_cache_if_needed(&cache_dir, MAX_VISUAL_CACHE_FILES);

    Ok(PreparedMediaVisual {
        visual_path: out_jpg,
        media_type: "video".to_string(),
        width: grid_w,
        height: grid_h,
        duration_secs: Some((duration * 10.0).round() / 10.0),
        frame_count: extracted_count,
        grid,
        timestamps,
        taken_at_display,
        reused_source: false,
    })
}

/// Phase A.5：从远程字节流（WebDAV / 百度网盘 / 阿里云盘缩略图或图片）生成标准 .jpg 临时视觉文件
pub fn prepare_image_visual_from_bytes(
    bytes: &[u8],
    file_hash: &str,
    path_hint: &str,
    modified_at: i64,
) -> Result<PreparedMediaVisual> {
    let cache_dir = resolve_ai_visual_cache_dir();
    let out_jpg = cache_dir.join(format!("{}_remote.jpg", file_hash));
    let taken_at_display = resolve_real_taken_date(Path::new(path_hint), None, modified_at);

    let img = image::load_from_memory(bytes).context("解码远程图片字节流失败")?;
    let (ow, oh) = img.dimensions();
    let resized = if ow > 1024 || oh > 1024 {
        img.thumbnail(1024, 1024)
    } else {
        img
    };
    let (w, h) = resized.dimensions();
    resized
        .to_rgb8()
        .save_with_format(&out_jpg, ImageFormat::Jpeg)
        .context("保存远程临时视觉 JPEG 失败")?;
    prune_visual_cache_if_needed(&cache_dir, MAX_VISUAL_CACHE_FILES);

    Ok(PreparedMediaVisual {
        visual_path: out_jpg,
        media_type: "image".to_string(),
        width: w,
        height: h,
        duration_secs: None,
        frame_count: 1,
        grid: "1x1".to_string(),
        timestamps: Vec::new(),
        taken_at_display,
        reused_source: false,
    })
}

/// Phase A.5：针对 WebDAV / 远程视频流的 HTTP Range 流式抽帧故事板（不下载整部视频）
/// - WebDAV (LAN NAS): `max_frames = None` 走完整 5 档自适应；
/// - 限速云盘（百度/阿里）: `max_frames = Some(3)` 低频 3 帧采样（20%/50%/80%）防风控。
pub fn prepare_remote_video_storyboard(
    video_url: &str,
    auth_header: Option<&str>,
    file_hash: &str,
    path_hint: &str,
    modified_at: i64,
    max_frames: Option<usize>,
) -> Result<PreparedMediaVisual> {
    let ffmpeg_path = crate::find_binary("ffmpeg")
        .ok_or_else(|| anyhow!("未找到内置或系统 ffmpeg，无法对远程视频抽帧"))?;
    let cache_dir = resolve_ai_visual_cache_dir();
    let out_jpg = cache_dir.join(format!("{}_remote_storyboard.jpg", file_hash));
    let taken_at_display = resolve_real_taken_date(Path::new(path_hint), None, modified_at);

    // 探测远程视频时长（通过 ffmpeg -i 头部探测，低流量）
    let mut probe_cmd = create_hidden_command(&ffmpeg_path);
    probe_cmd.arg("-hide_banner");
    if let Some(auth) = auth_header {
        probe_cmd.arg("-headers").arg(format!("Authorization: {}\r\n", auth));
    }
    probe_cmd.arg("-i").arg(video_url);
    let duration = probe_cmd
        .output()
        .ok()
        .and_then(|out| {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let pos = stderr.find("Duration:")?;
            let token = stderr[pos + "Duration:".len()..].split(',').next()?.trim();
            let parts: Vec<&str> = token.split(':').collect();
            if parts.len() == 3 {
                let h: f64 = parts[0].trim().parse().ok()?;
                let m: f64 = parts[1].trim().parse().ok()?;
                let s: f64 = parts[2].trim().parse().ok()?;
                let t = h * 3600.0 + m * 60.0 + s;
                if t > 0.0 { Some(t) } else { None }
            } else {
                None
            }
        })
        .unwrap_or(60.0)
        .max(1.0);

    let (rows, cols, cell_w, cell_h, ratios): (u32, u32, u32, u32, Vec<f64>) = match max_frames {
        Some(3) => (1, 3, 360, 202, vec![0.20, 0.50, 0.80]),
        Some(1) => (1, 1, 480, 270, vec![0.35]),
        _ => {
            if duration < 10.0 {
                (1, 1, 480, 270, vec![0.35])
            } else if duration <= 120.0 {
                (2, 3, 360, 202, vec![0.08, 0.25, 0.42, 0.58, 0.75, 0.92])
            } else if duration <= 600.0 {
                (3, 3, 320, 180, vec![0.05, 0.15, 0.28, 0.40, 0.50, 0.62, 0.75, 0.85, 0.95])
            } else if duration <= 1800.0 {
                (4, 3, 320, 180, vec![0.04, 0.12, 0.20, 0.28, 0.36, 0.44, 0.52, 0.60, 0.68, 0.76, 0.85, 0.94])
            } else {
                (4, 4, 320, 180, vec![0.03, 0.09, 0.15, 0.21, 0.27, 0.33, 0.39, 0.45, 0.52, 0.58, 0.64, 0.70, 0.77, 0.84, 0.90, 0.96])
            }
        }
    };

    let grid = format!("{}x{}", rows, cols);
    let timestamps: Vec<f64> = ratios
        .iter()
        .map(|&r| ((r * duration).max(0.1) * 10.0).round() / 10.0)
        .collect();

    if out_jpg.exists() {
        let (w, h) = crate::thumbnail::probe_image_dimensions(&out_jpg)
            .unwrap_or((cols * cell_w, rows * cell_h));
        return Ok(PreparedMediaVisual {
            visual_path: out_jpg,
            media_type: "video".to_string(),
            width: w,
            height: h,
            duration_secs: Some((duration * 10.0).round() / 10.0),
            frame_count: timestamps.len(),
            grid,
            timestamps,
            taken_at_display,
            reused_source: false,
        });
    }

    let temp_dir = std::env::temp_dir().join(format!("lm_rvstory_{}", uuid::Uuid::new_v4()));
    let _ = std::fs::create_dir_all(&temp_dir);
    let grid_w = cols * cell_w;
    let grid_h = rows * cell_h;
    let mut canvas = RgbImage::new(grid_w, grid_h);
    let mut extracted_count = 0usize;

    let vf_arg = format!(
        "scale={}:{}:force_original_aspect_ratio=decrease,pad={}:{}:(ow-iw)/2:(oh-ih)/2:black",
        cell_w, cell_h, cell_w, cell_h
    );

    for (idx, &ts) in timestamps.iter().enumerate() {
        let frame_file = temp_dir.join(format!("rf_{}.jpg", idx));
        let frame_str = frame_file.to_string_lossy().to_string();
        let mut cmd = create_hidden_command(&ffmpeg_path);
        cmd.args(["-y", "-ss", &format!("{:.2}", ts)]);
        if let Some(auth) = auth_header {
            cmd.arg("-headers").arg(format!("Authorization: {}\r\n", auth));
        }
        cmd.args(["-i", video_url, "-frames:v", "1", "-vf", &vf_arg, &frame_str]);

        if let Ok(out) = cmd.output() {
            if out.status.success() && frame_file.exists() {
                if let Ok(dyn_img) = image::open(&frame_file) {
                    let row = (idx as u32) / cols;
                    let col = (idx as u32) % cols;
                    imageops::replace(
                        &mut canvas,
                        &dyn_img.to_rgb8(),
                        (col * cell_w) as i64,
                        (row * cell_h) as i64,
                    );
                    extracted_count += 1;
                }
            }
        }
        let _ = std::fs::remove_file(&frame_file);
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
    if extracted_count == 0 {
        return Err(anyhow!("远程视频 HTTP Range 抽帧未能获取到有效画面"));
    }

    DynamicImage::ImageRgb8(canvas)
        .save_with_format(&out_jpg, ImageFormat::Jpeg)
        .context("保存远程视频故事板 JPEG 失败")?;
    prune_visual_cache_if_needed(&cache_dir, MAX_VISUAL_CACHE_FILES);

    Ok(PreparedMediaVisual {
        visual_path: out_jpg,
        media_type: "video".to_string(),
        width: grid_w,
        height: grid_h,
        duration_secs: Some((duration * 10.0).round() / 10.0),
        frame_count: extracted_count,
        grid,
        timestamps,
        taken_at_display,
        reused_source: false,
    })
}

/// 5x7 像素数字字模 (0-9)，用于在 AI 构图预览图上绘制 10%..90% 标尺刻度
const DIGIT_FONT_5X7: [[u8; 7]; 10] = [
    [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110], // 0
    [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110], // 1
    [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111], // 2
    [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110], // 3
    [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010], // 4
    [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110], // 5
    [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110], // 6
    [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000], // 7
    [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110], // 8
    [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110], // 9
];

fn blend_pixel(img: &mut RgbImage, x: i32, y: i32, color: [u8; 3], alpha: f32) {
    if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 {
        return;
    }
    let p = img.get_pixel_mut(x as u32, y as u32);
    let inv = 1.0 - alpha;
    p[0] = (p[0] as f32 * inv + color[0] as f32 * alpha).round() as u8;
    p[1] = (p[1] as f32 * inv + color[1] as f32 * alpha).round() as u8;
    p[2] = (p[2] as f32 * inv + color[2] as f32 * alpha).round() as u8;
}

fn draw_two_digit_badge(img: &mut RgbImage, cx: i32, cy: i32, value: u8) {
    let scale = 2i32;
    let d1 = ((value / 10) % 10) as usize;
    let d2 = (value % 10) as usize;
    let badge_w = 2 * 5 * scale + 2 + 6;
    let badge_h = 7 * scale + 6;
    let x0 = (cx - badge_w / 2).clamp(2, (img.width() as i32 - badge_w - 2).max(2));
    let y0 = (cy - badge_h / 2).clamp(2, (img.height() as i32 - badge_h - 2).max(2));

    for dy in 0..badge_h {
        for dx in 0..badge_w {
            blend_pixel(img, x0 + dx, y0 + dy, [15, 20, 18], 0.72);
        }
    }

    for (idx, digit) in [d1, d2].iter().enumerate() {
        let gx = x0 + 3 + (idx as i32) * (5 * scale + 2);
        let gy = y0 + 3;
        let glyph = DIGIT_FONT_5X7[*digit];
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if (bits >> (4 - col)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            blend_pixel(
                                img,
                                gx + col * scale + sx,
                                gy + (row as i32) * scale + sy,
                                [255, 255, 255],
                                0.96,
                            );
                        }
                    }
                }
            }
        }
    }
}

/// 批量拼图对比卡（Contact Sheet）生成结果
#[derive(Debug, Clone)]
pub struct ContactSheetResult {
    pub visual_path: PathBuf,
    pub grid_layout: String,
    pub width: u32,
    pub height: u32,
    pub slot_count: usize,
}

/// 将 2~9 张轻量视觉图按网格拼成单张带 `01..0N` 角标的对比图，供 AI 同屏横比连拍/相似图
pub fn prepare_contact_sheet(
    images: &[(PathBuf, u8)],
    cache_key: &str,
) -> Result<ContactSheetResult> {
    let count = images.len().min(9);
    if count < 2 {
        return Err(anyhow!("生成拼图对比卡至少需要 2 张图片"));
    }

    let (cols, rows): (u32, u32) = match count {
        2 => (2, 1),
        3..=4 => (2, 2),
        5..=6 => (3, 2),
        _ => (3, 3),
    };
    let grid_layout = format!("{}x{}", cols, rows);

    let tile_w = 520u32;
    let tile_h = 390u32;
    let gap = 6u32;
    let canvas_w = cols * tile_w + (cols + 1) * gap;
    let canvas_h = rows * tile_h + (rows + 1) * gap;

    let mut canvas = RgbImage::from_pixel(canvas_w, canvas_h, image::Rgb([24, 24, 28]));

    for (idx, (img_path, slot_num)) in images.iter().take(count).enumerate() {
        let col = (idx as u32) % cols;
        let row = (idx as u32) / cols;
        let tile_x = gap + col * (tile_w + gap);
        let tile_y = gap + row * (tile_h + gap);

        let dyn_img = image::open(img_path)
            .with_context(|| format!("打开拼图成员图失败: {}", img_path.display()))?;
        let resized = dyn_img.resize(tile_w, tile_h, image::imageops::FilterType::Triangle);
        let rgb = resized.to_rgb8();
        let (rw, rh) = rgb.dimensions();
        let off_x = tile_x + (tile_w.saturating_sub(rw)) / 2;
        let off_y = tile_y + (tile_h.saturating_sub(rh)) / 2;

        image::imageops::replace(&mut canvas, &rgb, off_x as i64, off_y as i64);

        // 左上角高对比度编号角标（01..09）
        draw_two_digit_badge(&mut canvas, tile_x as i32 + 24, tile_y as i32 + 18, *slot_num);
    }

    let cache_dir = resolve_ai_visual_cache_dir();
    std::fs::create_dir_all(&cache_dir)?;
    let safe_key: String = cache_key
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
        .take(64)
        .collect();
    let out_jpg = cache_dir.join(format!("sheet_{}.jpg", safe_key));

    let mut out = std::fs::File::create(&out_jpg)?;
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 86);
    encoder.encode_image(&DynamicImage::ImageRgb8(canvas))?;
    prune_visual_cache_if_needed(&cache_dir, MAX_VISUAL_CACHE_FILES);

    Ok(ContactSheetResult {
        visual_path: out_jpg,
        grid_layout,
        width: canvas_w,
        height: canvas_h,
        slot_count: count,
    })
}

/// 在临时 AI 视觉预览图上叠加 10%..90% 高对比度构图刻度线与数字标尺（绝不修改原图）
pub fn overlay_composition_grid_on_image(src_path: &Path, dst_path: &Path) -> Result<()> {
    let dyn_img = image::open(src_path)
        .with_context(|| format!("打开预览图失败: {}", src_path.display()))?;
    let mut rgb = dyn_img.to_rgb8();
    let (w, h) = rgb.dimensions();
    if w < 32 || h < 32 {
        return Err(anyhow!("图片尺寸过小，无法叠加构图网格"));
    }

    for step in 1..=9 {
        let pct = (step * 10) as u8;
        let vx = ((w as f32 * step as f32) / 10.0).round() as i32;
        let hy = ((h as f32 * step as f32) / 10.0).round() as i32;

        // 纵向线（先暗色描边再白线，确保亮暗背景均清晰可读）
        for y in 0..h as i32 {
            blend_pixel(&mut rgb, vx - 1, y, [0, 0, 0], 0.35);
            blend_pixel(&mut rgb, vx + 1, y, [0, 0, 0], 0.35);
            blend_pixel(&mut rgb, vx, y, [255, 255, 255], 0.72);
        }

        // 横向线
        for x in 0..w as i32 {
            blend_pixel(&mut rgb, x, hy - 1, [0, 0, 0], 0.35);
            blend_pixel(&mut rgb, x, hy + 1, [0, 0, 0], 0.35);
            blend_pixel(&mut rgb, x, hy, [255, 255, 255], 0.72);
        }

        // 顶边横向百分比标签（10..90）
        draw_two_digit_badge(&mut rgb, vx, 14, pct);
        // 左边纵向百分比标签（10..90）
        draw_two_digit_badge(&mut rgb, 18, hy, pct);
    }

    if let Some(parent) = dst_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut out = std::fs::File::create(dst_path)?;
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88);
    encoder.encode_image(&DynamicImage::ImageRgb8(rgb))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_ffmpeg_duration() {
        let stderr = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'test.mp4':\n  Duration: 00:01:23.45, start: 0.000000, bitrate: 1250 kb/s\n";
        let pos = stderr.find("Duration:").unwrap();
        let rest = &stderr[pos + "Duration:".len()..];
        let token = rest.split(',').next().unwrap_or("").trim();
        let parts: Vec<&str> = token.split(':').collect();
        assert_eq!(parts.len(), 3);
        let h: f64 = parts[0].trim().parse().unwrap();
        let m: f64 = parts[1].trim().parse().unwrap();
        let s: f64 = parts[2].trim().parse().unwrap();
        let total = h * 3600.0 + m * 60.0 + s;
        assert!((total - 83.45).abs() < 1e-4);
    }

    #[test]
    fn test_prepare_contact_sheet_generates_valid_jpeg() {
        let tmp = std::env::temp_dir().join("lanmesh_contact_sheet_unit_test");
        let _ = std::fs::create_dir_all(&tmp);
        let mut inputs = Vec::new();
        let colors = [[200u8, 60, 60], [60, 200, 60], [60, 60, 200]];
        for (i, c) in colors.iter().enumerate() {
            let p = tmp.join(format!("img_{}.png", i));
            let img = RgbImage::from_pixel(120, 90, image::Rgb(*c));
            DynamicImage::ImageRgb8(img)
                .save_with_format(&p, ImageFormat::Png)
                .unwrap();
            inputs.push((p, (i + 1) as u8));
        }

        let res = prepare_contact_sheet(&inputs, "unit_test_3").unwrap();
        assert_eq!(res.grid_layout, "2x2");
        assert_eq!(res.slot_count, 3);
        assert!(res.visual_path.exists());

        let _ = std::fs::remove_file(&res.visual_path);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
