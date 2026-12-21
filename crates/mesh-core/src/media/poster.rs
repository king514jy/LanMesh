use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::path::Path;
use tracing::info;

/// 将海报字节保存为缩略图库中的 WebP 缓存，并可选回写同级目录下的标准海报文件
pub fn save_poster_as_thumbnail(
    poster_bytes: &[u8],
    file_path: &Path,
    existing_hash: Option<&str>,
    thumb_dir: &Path,
    save_to_folder: bool,
) -> Result<String> {
    // 1. 确定文件 hash
    let hash = if let Some(h) = existing_hash {
        h.to_string()
    } else {
        let mut hasher = Sha256::new();
        hasher.update(file_path.to_string_lossy().as_bytes());
        hex::encode(hasher.finalize())
    };

    let out_name = format!("{}_poster.webp", hash);
    let out_path = thumb_dir.join(&out_name);
    let fallback_path = thumb_dir.join(format!("{}.webp", hash));

    let _ = std::fs::create_dir_all(thumb_dir);

    // 2. 解码并转码为高质量 WebP
    let img = image::load_from_memory(poster_bytes)
        .context("Failed to load poster image from memory")?;
    let (w, h) = (img.width(), img.height());

    // 保持纵向海报比例缩放至最大宽 480px，高度自适应
    let thumb = if w > 480 {
        let target_h = (h as f32 * 480.0 / w as f32) as u32;
        img.resize(480, target_h, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };

    thumb
        .save_with_format(&out_path, image::ImageFormat::WebP)
        .context("Failed to save WebP poster thumbnail")?;

    // 同时兼顾写入基础缩略图路径，确保兼容性
    let _ = thumb.save_with_format(&fallback_path, image::ImageFormat::WebP);

    // 3. 若允许且是本地物理路径，回写视频同级目录的 {stem}.poster.jpg
    if save_to_folder && file_path.is_file() {
        if let Some(parent) = file_path.parent() {
            let stem = file_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("poster");
            let local_poster = parent.join(format!("{}.poster.jpg", stem));
            if let Err(e) = std::fs::write(&local_poster, poster_bytes) {
                tracing::warn!("Failed to save local poster {:?}: {}", local_poster, e);
            } else {
                info!("Saved local video poster to {:?}", local_poster);
            }
        }
    }

    Ok(out_name)
}
