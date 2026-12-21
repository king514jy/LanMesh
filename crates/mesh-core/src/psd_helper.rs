use anyhow::{anyhow, Result};
use std::io::Read;
use std::path::Path;

/// 判断文件是否属于 Adobe Photoshop (.psd / .psb) 格式
pub fn is_psd_file<P: AsRef<Path>>(path: P, mime_type: Option<&str>) -> bool {
    if let Some(mime) = mime_type {
        let m = mime.to_lowercase();
        if m == "image/vnd.adobe.photoshop" || m == "image/x-psd" || m == "application/x-photoshop" {
            return true;
        }
    }
    if let Some(ext) = path.as_ref().extension().and_then(|e| e.to_str()) {
        let ext_lower = ext.to_lowercase();
        return ext_lower == "psd" || ext_lower == "psb";
    }
    false
}

/// 微秒级直接探测 PSD 文件头部 26 字节获取真实像素宽高
pub fn probe_psd_dimensions<P: AsRef<Path>>(path: P) -> Option<(u32, u32)> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut header = [0u8; 26];
    file.read_exact(&mut header).ok()?;

    // 签名必须为 8BPS
    if &header[0..4] != b"8BPS" {
        return None;
    }

    // 第 14..18 字节为 Height (大端 u32)，第 18..22 字节为 Width (大端 u32)
    let height = u32::from_be_bytes([header[14], header[15], header[16], header[17]]);
    let width = u32::from_be_bytes([header[18], header[19], header[20], header[21]]);

    if width > 0 && height > 0 {
        Some((width, height))
    } else {
        None
    }
}

/// 快速扫描 PSD 资源块 (Image Resource Blocks) 提取 Photoshop 官方内嵌的 1036 (0x040C) JPEG 缩略图
pub fn extract_psd_embedded_thumbnail<P: AsRef<Path>>(path: P) -> Result<Option<Vec<u8>>> {
    let mut file = std::fs::File::open(path)?;

    // 1. 读取头部 26 字节
    let mut header = [0u8; 26];
    file.read_exact(&mut header)?;
    if &header[0..4] != b"8BPS" {
        return Ok(None);
    }

    // 2. 读取 Color Mode Data 长度并跳过
    let mut color_mode_len_bytes = [0u8; 4];
    file.read_exact(&mut color_mode_len_bytes)?;
    let color_mode_len = u32::from_be_bytes(color_mode_len_bytes) as u64;
    if color_mode_len > 0 {
        std::io::copy(&mut (&mut file).take(color_mode_len), &mut std::io::sink())?;
    }

    // 3. 读取 Image Resources 长度
    let mut res_len_bytes = [0u8; 4];
    file.read_exact(&mut res_len_bytes)?;
    let res_len = u32::from_be_bytes(res_len_bytes) as usize;
    if res_len == 0 || res_len > 10 * 1024 * 1024 {
        // 资源块过大或为空时回退
        return Ok(None);
    }

    let mut res_data = vec![0u8; res_len];
    file.read_exact(&mut res_data)?;

    let mut cursor = 0;
    while cursor + 12 <= res_len {
        // 资源签名必须为 8BIM
        if &res_data[cursor..cursor + 4] != b"8BIM" {
            break;
        }
        cursor += 4;

        let res_id = u16::from_be_bytes([res_data[cursor], res_data[cursor + 1]]);
        cursor += 2;

        // Pascal 字符串 (名字)：1 字节长度 + 字符串 + 偶数对齐
        let name_len = res_data[cursor] as usize;
        cursor += 1;
        cursor += name_len;
        if (name_len + 1) % 2 != 0 {
            cursor += 1; // 偶数对齐
        }

        if cursor + 4 > res_len {
            break;
        }

        let data_len = u32::from_be_bytes([
            res_data[cursor],
            res_data[cursor + 1],
            res_data[cursor + 2],
            res_data[cursor + 3],
        ]) as usize;
        cursor += 4;

        let data_end = cursor + data_len;
        if data_end > res_len {
            break;
        }

        // 0x040C (1036): Photoshop 5.0+ 缩略图块 (内部包含完整 JFIF/JPEG)
        if res_id == 0x040C && data_len > 28 {
            let thumb_data = &res_data[cursor..data_end];
            // 前 28 字节为元数据头（format, dimensions, etc.），其后为纯 JPEG 码流
            let raw_jpeg = &thumb_data[28..];
            if raw_jpeg.len() > 4 && raw_jpeg[0] == 0xFF && raw_jpeg[1] == 0xD8 {
                return Ok(Some(raw_jpeg.to_vec()));
            }
        }

        cursor = data_end;
        if data_len % 2 != 0 {
            cursor += 1; // 偶数对齐
        }
    }

    Ok(None)
}

/// 解析 PSD 合并复合层 (Composite Image)，在内存中将其原尺寸编码为无损 PNG 字节流
pub fn render_psd_to_png<P: AsRef<Path>>(path: P) -> Result<Vec<u8>> {
    let p = path.as_ref().to_path_buf();
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || -> Result<Vec<u8>> {
        let bytes = std::fs::read(&p)?;
        let psd = psd::Psd::from_bytes(&bytes)
            .map_err(|e| anyhow!("PSD 解码复合层失败: {:?}", e))?;

        let width = psd.width();
        let height = psd.height();
        let rgba = psd.rgba();

        let img: image::RgbaImage = image::ImageBuffer::from_raw(width, height, rgba.to_vec())
            .ok_or_else(|| anyhow!("无法根据 PSD 像素缓冲区构建图像"))?;

        let mut png_bytes = Vec::new();
        let mut cursor = std::io::Cursor::new(&mut png_bytes);
        img.write_to(&mut cursor, image::ImageFormat::Png)?;
        Ok(png_bytes)
    }));

    match res {
        Ok(r) => r,
        Err(_) => anyhow::bail!("PSD 复合层解码发生内部异常 (Panic)"),
    }
}

/// 为 PSD 文件生成标准高清晰度 WebP 缩略图 (默认 256x256，与图片标准一致，杜绝低清 160x90)
pub fn generate_psd_thumbnail<P: AsRef<Path>>(
    input_path: P,
    out_path: P,
    max_w: u32,
    max_h: u32,
) -> Result<()> {
    let input = input_path.as_ref();
    let out = out_path.as_ref();

    // 1. 【极速高兼容优先】优先尝试提取 Photoshop 官方内嵌的 1036 (0x040C) JPEG 缩略图
    // 内嵌缩略图由 Photoshop 官方精准保存，毫秒级读取，杜绝多图层大文件解析器 index out of bounds 或 OOM panic
    if let Ok(Some(jpeg_bytes)) = extract_psd_embedded_thumbnail(input) {
        if let Ok(img) = image::load_from_memory(&jpeg_bytes) {
            let thumb = if img.width() > max_w || img.height() > max_h {
                img.thumbnail(max_w, max_h)
            } else {
                img
            };
            thumb.save_with_format(out, image::ImageFormat::WebP)?;
            return Ok(());
        }
    }

    // 2. 【原画复合层】若未内嵌缩略图，在 catch_unwind 保护下尝试解析 PSD 合并复合层
    let in_p = input.to_path_buf();
    let out_p = out.to_path_buf();
    let decode_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || -> Result<()> {
        let bytes = std::fs::read(&in_p)?;
        let psd = psd::Psd::from_bytes(&bytes)
            .map_err(|e| anyhow!("PSD 缩略图解码失败: {:?}", e))?;

        let width = psd.width();
        let height = psd.height();
        let rgba = psd.rgba();

        let img: image::RgbaImage = image::ImageBuffer::from_raw(width, height, rgba.to_vec())
            .ok_or_else(|| anyhow!("无法根据 PSD 构建缩略图像素矩阵"))?;

        let thumb = if width > max_w || height > max_h {
            image::DynamicImage::ImageRgba8(img).thumbnail(max_w, max_h)
        } else {
            image::DynamicImage::ImageRgba8(img)
        };

        thumb.save_with_format(&out_p, image::ImageFormat::WebP)?;
        Ok(())
    }));

    match decode_result {
        Ok(res) => res,
        Err(_) => anyhow::bail!("PSD 复合层解码发生内部异常 (Panic) 且无可用内嵌缩略图"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_psd_detection() {
        assert!(is_psd_file("test.psd", None));
        assert!(is_psd_file("test.psb", None));
        assert!(!is_psd_file("test.png", None));
    }
}

