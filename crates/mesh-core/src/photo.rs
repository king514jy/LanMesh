use chrono::{Local, TimeZone};
use image::DynamicImage;
use mesh_protocol::rest::PhotoMetaItem;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// 提取图片的完整视觉尺寸与 EXIF 元数据（微秒级头部解析，不解码完整像素流）
/// - 自动根据 EXIF Orientation (5/6/7/8) 翻转校正真实显示宽高 (width, height)
/// - 提取快门时间 taken_at、GPS 经纬度/海拔、相机品牌/型号/镜头、焦距/光圈/快门/ISO
pub fn extract_photo_metadata(path: &Path) -> Option<PhotoMetaItem> {
    let mut meta = PhotoMetaItem {
        orientation: 1,
        ..Default::default()
    };

    // 1. 读取文件前 256KB 头部数据用于 EXIF / IFD 扫描
    if let Ok(mut file) = File::open(path) {
        let mut buf = vec![0u8; 262_144];
        if let Ok(n) = file.read(&mut buf) {
            buf.truncate(n);
            if let Some(tiff_slice) = locate_tiff_payload(&buf) {
                parse_tiff_exif(tiff_slice, &mut meta);
            }
        }
    }

    // 2. 使用 image::image_dimensions 补齐或校验物理像素宽高（仅读文件头几十字节）
    if let Ok((raw_w, raw_h)) = image::image_dimensions(path) {
        if raw_w > 0 && raw_h > 0 {
            meta.width = Some(raw_w);
            meta.height = Some(raw_h);
        }
    }

    // 3. 若 EXIF Orientation 为 5, 6, 7, 8（顺/逆时针旋转 90°），对调显示宽高以确保瀑布流比例 100% 准确
    if matches!(meta.orientation, 5..=8) {
        if let (Some(w), Some(h)) = (meta.width, meta.height) {
            meta.width = Some(h);
            meta.height = Some(w);
        }
    }

    if meta.width.is_some()
        || meta.taken_at.is_some()
        || meta.latitude.is_some()
        || meta.camera_model.is_some()
        || meta.orientation > 1
    {
        Some(meta)
    } else {
        None
    }
}

/// 直接从内存字节缓冲区（如 WebDAV / SMB Range 拉取的前 128KB 头部）提取 EXIF 与 GPS 元数据
pub fn extract_photo_metadata_from_bytes(buf: &[u8]) -> Option<PhotoMetaItem> {
    let mut meta = PhotoMetaItem {
        orientation: 1,
        ..Default::default()
    };

    if let Some(tiff_slice) = locate_tiff_payload(buf) {
        parse_tiff_exif(tiff_slice, &mut meta);
    }

    if let Ok(reader) = image::ImageReader::new(std::io::Cursor::new(buf)).with_guessed_format() {
        if let Ok((raw_w, raw_h)) = reader.into_dimensions() {
            if raw_w > 0 && raw_h > 0 {
                meta.width = Some(raw_w);
                meta.height = Some(raw_h);
            }
        }
    }

    if matches!(meta.orientation, 5..=8) {
        if let (Some(w), Some(h)) = (meta.width, meta.height) {
            meta.width = Some(h);
            meta.height = Some(w);
        }
    }

    if meta.width.is_some()
        || meta.taken_at.is_some()
        || meta.latitude.is_some()
        || meta.camera_model.is_some()
        || meta.orientation > 1
    {
        Some(meta)
    } else {
        None
    }
}

/// 尝试从 EXIF IFD1 中提取内嵌微缩图（Embedded IFD1 Thumbnail JPEG）
/// 大多数相机和手机在拍摄 JPEG 时会在 EXIF IFD1 中包含约 160x120 的微缩图
pub fn extract_embedded_jpeg_thumbnail(buf: &[u8]) -> Option<Vec<u8>> {
    let tiff = locate_tiff_payload(buf)?;
    let endian = match &tiff[0..2] {
        b"II" => Endian::Little,
        b"MM" => Endian::Big,
        _ => return None,
    };

    let ifd0_offset = endian.u32(tiff, 4)? as usize;
    if ifd0_offset + 2 > tiff.len() {
        return None;
    }
    let ifd0_entries = endian.u16(tiff, ifd0_offset)? as usize;
    let next_ifd_offset_pos = ifd0_offset + 2 + ifd0_entries * 12;
    if next_ifd_offset_pos + 4 > tiff.len() {
        return None;
    }
    let ifd1_offset = endian.u32(tiff, next_ifd_offset_pos)? as usize;
    if ifd1_offset == 0 || ifd1_offset + 2 > tiff.len() {
        return None;
    }

    let ifd1_entries = endian.u16(tiff, ifd1_offset)? as usize;
    let mut thumb_offset: Option<usize> = None;
    let mut thumb_len: Option<usize> = None;

    for i in 0..ifd1_entries {
        let entry_off = ifd1_offset + 2 + i * 12;
        if entry_off + 12 > tiff.len() {
            break;
        }
        let tag = endian.u16(tiff, entry_off)?;
        match tag {
            0x0201 => {
                // JPEGInterchangeFormat
                if let Some(off) = endian.u32(tiff, entry_off + 8) {
                    thumb_offset = Some(off as usize);
                }
            }
            0x0202 => {
                // JPEGInterchangeFormatLength
                if let Some(len) = endian.u32(tiff, entry_off + 8) {
                    thumb_len = Some(len as usize);
                }
            }
            _ => {}
        }
    }

    if let (Some(off), Some(len)) = (thumb_offset, thumb_len) {
        if len > 0 && off + len <= tiff.len() {
            let slice = &tiff[off..off + len];
            // 校验 JPEG SOI 标记
            if slice.len() >= 4 && slice[0] == 0xFF && slice[1] == 0xD8 {
                return Some(slice.to_vec());
            }
        }
    }

    None
}

/// 根据 EXIF Orientation (1~8) 自动旋转校正缩略图方向
pub fn apply_exif_orientation(img: DynamicImage, orientation: u16) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}

/// 在 JPEG / TIFF / PNG / WebP / HEIC 头部字节中定位 TIFF Header ("II\x2A\x00" 或 "MM\x00\x2A")
fn locate_tiff_payload(buf: &[u8]) -> Option<&[u8]> {
    if buf.len() < 12 {
        return None;
    }

    // 1. 直接就是 TIFF / RAW (DNG, CR2, NEF, ARW)
    if is_tiff_magic(buf) {
        return Some(buf);
    }

    // 2. JPEG (0xFF 0xD8): 扫描 APP1 (0xFF 0xE1) 含 "Exif\0\0"
    if buf[0] == 0xFF && buf[1] == 0xD8 {
        let mut pos = 2usize;
        while pos + 4 <= buf.len() {
            if buf[pos] != 0xFF {
                pos += 1;
                continue;
            }
            let marker = buf[pos + 1];
            if marker == 0xDA || marker == 0xD9 {
                break; // SOS 或 EOI，结束头部扫描
            }
            if marker == 0xFF {
                pos += 1;
                continue;
            }
            let seg_len = u16::from_be_bytes([buf[pos + 2], buf[pos + 3]]) as usize;
            if seg_len < 2 || pos + 2 + seg_len > buf.len() {
                break;
            }
            if marker == 0xE1 && seg_len >= 10 {
                let payload = &buf[pos + 4..pos + 2 + seg_len];
                if payload.starts_with(b"Exif\0\0") && payload.len() > 14 {
                    let tiff = &payload[6..];
                    if is_tiff_magic(tiff) {
                        return Some(tiff);
                    }
                }
            }
            pos += 2 + seg_len;
        }
    }

    // 3. 通用扫描兜底 (支持 WebP EXIF chunk、PNG eXIf chunk、HEIC/AVIF Exif box)
    for i in 0..buf.len().saturating_sub(14) {
        if &buf[i..i + 6] == b"Exif\0\0" && is_tiff_magic(&buf[i + 6..]) {
            return Some(&buf[i + 6..]);
        }
    }

    None
}

#[inline]
fn is_tiff_magic(b: &[u8]) -> bool {
    b.len() >= 8 && (&b[0..4] == b"II\x2A\x00" || &b[0..4] == b"MM\x00\x2A")
}

#[derive(Clone, Copy)]
enum Endian {
    Little,
    Big,
}

impl Endian {
    #[inline]
    fn u16(self, b: &[u8], off: usize) -> Option<u16> {
        let slice = b.get(off..off + 2)?;
        Some(match self {
            Endian::Little => u16::from_le_bytes([slice[0], slice[1]]),
            Endian::Big => u16::from_be_bytes([slice[0], slice[1]]),
        })
    }

    #[inline]
    fn u32(self, b: &[u8], off: usize) -> Option<u32> {
        let slice = b.get(off..off + 4)?;
        Some(match self {
            Endian::Little => u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]),
            Endian::Big => u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]),
        })
    }
}

fn parse_tiff_exif(tiff: &[u8], meta: &mut PhotoMetaItem) {
    if tiff.len() < 8 {
        return;
    }
    let endian = if &tiff[0..2] == b"II" {
        Endian::Little
    } else if &tiff[0..2] == b"MM" {
        Endian::Big
    } else {
        return;
    };

    let Some(ifd0_offset) = endian.u32(tiff, 4).map(|v| v as usize) else {
        return;
    };

    let mut exif_ifd_offset: Option<usize> = None;
    let mut gps_ifd_offset: Option<usize> = None;

    // 解析 IFD0
    parse_ifd(
        tiff,
        ifd0_offset,
        endian,
        meta,
        &mut exif_ifd_offset,
        &mut gps_ifd_offset,
    );

    // 解析 Exif SubIFD (0x8769)
    if let Some(off) = exif_ifd_offset {
        let mut dummy1 = None;
        let mut dummy2 = None;
        parse_ifd(tiff, off, endian, meta, &mut dummy1, &mut dummy2);
    }

    // 解析 GPS SubIFD (0x8825)
    if let Some(off) = gps_ifd_offset {
        parse_gps_ifd(tiff, off, endian, meta);
    }
}

fn parse_ifd(
    tiff: &[u8],
    ifd_offset: usize,
    endian: Endian,
    meta: &mut PhotoMetaItem,
    exif_ifd_out: &mut Option<usize>,
    gps_ifd_out: &mut Option<usize>,
) {
    let Some(entry_count) = endian.u16(tiff, ifd_offset).map(|v| v as usize) else {
        return;
    };
    if entry_count > 512 {
        return;
    }

    for i in 0..entry_count {
        let entry_off = ifd_offset + 2 + i * 12;
        if entry_off + 12 > tiff.len() {
            break;
        }
        let Some(tag) = endian.u16(tiff, entry_off) else {
            continue;
        };
        let Some(field_type) = endian.u16(tiff, entry_off + 2) else {
            continue;
        };
        let Some(count) = endian.u32(tiff, entry_off + 4) else {
            continue;
        };

        match tag {
            // ImageWidth / PixelXDimension
            0x0100 | 0xA002 => {
                if let Some(v) = read_int_value(tiff, entry_off, field_type, count, endian) {
                    if v > 0 && meta.width.is_none() {
                        meta.width = Some(v);
                    }
                }
            }
            // ImageLength / PixelYDimension
            0x0101 | 0xA003 => {
                if let Some(v) = read_int_value(tiff, entry_off, field_type, count, endian) {
                    if v > 0 && meta.height.is_none() {
                        meta.height = Some(v);
                    }
                }
            }
            // Orientation
            0x0112 => {
                if let Some(v) = read_int_value(tiff, entry_off, field_type, count, endian) {
                    if (1..=8).contains(&v) {
                        meta.orientation = v as u16;
                    }
                }
            }
            // Make (相机品牌)
            0x010F => {
                if let Some(s) = read_ascii_string(tiff, entry_off, count, endian) {
                    if !s.is_empty() {
                        meta.camera_make = Some(s);
                    }
                }
            }
            // Model (相机型号)
            0x0110 => {
                if let Some(s) = read_ascii_string(tiff, entry_off, count, endian) {
                    if !s.is_empty() {
                        meta.camera_model = Some(s);
                    }
                }
            }
            // LensModel (镜头型号)
            0xA434 => {
                if let Some(s) = read_ascii_string(tiff, entry_off, count, endian) {
                    if !s.is_empty() {
                        meta.lens_model = Some(s);
                    }
                }
            }
            // DateTimeOriginal (0x9003 最高优先) / DateTimeDigitized (0x9004) / DateTime (0x0132)
            0x9003 | 0x9004 | 0x0132 => {
                if tag == 0x9003 || meta.taken_at.is_none() {
                    if let Some(s) = read_ascii_string(tiff, entry_off, count, endian) {
                        if let Some(ts) = parse_exif_datetime(&s) {
                            meta.taken_at = Some(ts);
                        }
                    }
                }
            }
            // ExposureTime (快门速度, 如 1/500s)
            0x829A => {
                if let Some((num, den)) = read_rational(tiff, entry_off, endian) {
                    if num > 0 && den > 0 {
                        let val = num as f64 / den as f64;
                        let formatted = if val < 1.0 && val > 0.0 {
                            let inv = (den as f64 / num as f64).round() as u64;
                            format!("1/{}s", inv.max(1))
                        } else {
                            format!("{:.1}s", val)
                        };
                        meta.shutter_speed = Some(formatted);
                    }
                }
            }
            // FNumber (光圈, 如 f/1.8)
            0x829D => {
                if let Some((num, den)) = read_rational(tiff, entry_off, endian) {
                    if num > 0 && den > 0 {
                        let f_val = num as f64 / den as f64;
                        if f_val > 0.5 && f_val < 128.0 {
                            let formatted = if (f_val * 10.0).fract().abs() < 0.05 {
                                format!("f/{:.1}", f_val)
                            } else {
                                format!("f/{:.2}", f_val)
                            };
                            meta.aperture = Some(formatted);
                        }
                    }
                }
            }
            // ISOSpeedRatings
            0x8827 => {
                if let Some(v) = read_int_value(tiff, entry_off, field_type, count, endian) {
                    if v > 0 && v < 5_000_000 {
                        meta.iso = Some(v);
                    }
                }
            }
            // FocalLength (0x920A) / FocalLengthIn35mmFilm (0xA405)
            0x920A => {
                if let Some((num, den)) = read_rational(tiff, entry_off, endian) {
                    if num > 0 && den > 0 {
                        let mm = num as f64 / den as f64;
                        if mm > 0.5 && mm < 3000.0 {
                            let formatted = if (mm - mm.round()).abs() < 0.05 {
                                format!("{}mm", mm.round() as u32)
                            } else {
                                format!("{:.1}mm", mm)
                            };
                            meta.focal_length = Some(formatted);
                        }
                    }
                }
            }
            0xA405 => {
                if meta.focal_length.is_none() {
                    if let Some(v) = read_int_value(tiff, entry_off, field_type, count, endian) {
                        if v > 0 && v < 3000 {
                            meta.focal_length = Some(format!("{}mm", v));
                        }
                    }
                }
            }
            // ExifSubIFD pointer
            0x8769 => {
                if let Some(v) = read_int_value(tiff, entry_off, field_type, count, endian) {
                    *exif_ifd_out = Some(v as usize);
                }
            }
            // GPSInfoIFD pointer
            0x8825 => {
                if let Some(v) = read_int_value(tiff, entry_off, field_type, count, endian) {
                    *gps_ifd_out = Some(v as usize);
                }
            }
            _ => {}
        }
    }
}

fn parse_gps_ifd(tiff: &[u8], ifd_offset: usize, endian: Endian, meta: &mut PhotoMetaItem) {
    let Some(entry_count) = endian.u16(tiff, ifd_offset).map(|v| v as usize) else {
        return;
    };
    if entry_count > 128 {
        return;
    }

    let mut lat_ref = 'N';
    let mut lon_ref = 'E';
    let mut alt_ref = 0u8;
    let mut raw_lat: Option<f64> = None;
    let mut raw_lon: Option<f64> = None;
    let mut raw_alt: Option<f64> = None;

    for i in 0..entry_count {
        let entry_off = ifd_offset + 2 + i * 12;
        if entry_off + 12 > tiff.len() {
            break;
        }
        let Some(tag) = endian.u16(tiff, entry_off) else {
            continue;
        };
        let Some(count) = endian.u32(tiff, entry_off + 4) else {
            continue;
        };

        match tag {
            // GPSLatitudeRef ("N" or "S")
            0x0001 => {
                if let Some(b) = tiff.get(entry_off + 8) {
                    if *b == b'S' || *b == b's' {
                        lat_ref = 'S';
                    }
                }
            }
            // GPSLatitude (3 RATIONALs: deg, min, sec)
            0x0002 if count == 3 => {
                if let Some(deg) = read_gps_dms(tiff, entry_off, endian) {
                    raw_lat = Some(deg);
                }
            }
            // GPSLongitudeRef ("E" or "W")
            0x0003 => {
                if let Some(b) = tiff.get(entry_off + 8) {
                    if *b == b'W' || *b == b'w' {
                        lon_ref = 'W';
                    }
                }
            }
            // GPSLongitude (3 RATIONALs: deg, min, sec)
            0x0004 if count == 3 => {
                if let Some(deg) = read_gps_dms(tiff, entry_off, endian) {
                    raw_lon = Some(deg);
                }
            }
            // GPSAltitudeRef (0 = above sea level, 1 = below)
            0x0005 => {
                if let Some(b) = tiff.get(entry_off + 8) {
                    alt_ref = *b;
                }
            }
            // GPSAltitude (1 RATIONAL)
            0x0006 => {
                if let Some((num, den)) = read_rational(tiff, entry_off, endian) {
                    if den > 0 {
                        raw_alt = Some(num as f64 / den as f64);
                    }
                }
            }
            _ => {}
        }
    }

    if let (Some(lat), Some(lon)) = (raw_lat, raw_lon) {
        if !(lat.abs() < 1e-6 && lon.abs() < 1e-6) && lat <= 90.0 && lon <= 180.0 {
            let signed_lat = if lat_ref == 'S' { -lat } else { lat };
            let signed_lon = if lon_ref == 'W' { -lon } else { lon };
            meta.latitude = Some((signed_lat * 1_000_000.0).round() / 1_000_000.0);
            meta.longitude = Some((signed_lon * 1_000_000.0).round() / 1_000_000.0);
        }
    }

    if let Some(alt) = raw_alt {
        let signed_alt = if alt_ref == 1 { -alt } else { alt };
        meta.altitude = Some((signed_alt * 10.0).round() / 10.0);
    }
}

fn read_int_value(
    tiff: &[u8],
    entry_off: usize,
    field_type: u16,
    count: u32,
    endian: Endian,
) -> Option<u32> {
    if count == 0 {
        return None;
    }
    match field_type {
        // BYTE (1)
        1 => tiff.get(entry_off + 8).map(|&b| b as u32),
        // SHORT (3)
        3 => endian.u16(tiff, entry_off + 8).map(|v| v as u32),
        // LONG (4)
        4 => endian.u32(tiff, entry_off + 8),
        _ => None,
    }
}

fn read_ascii_string(tiff: &[u8], entry_off: usize, count: u32, endian: Endian) -> Option<String> {
    let len = count as usize;
    if len == 0 || len > 512 {
        return None;
    }
    let slice = if len <= 4 {
        tiff.get(entry_off + 8..entry_off + 8 + len)?
    } else {
        let offset = endian.u32(tiff, entry_off + 8)? as usize;
        tiff.get(offset..offset + len)?
    };

    let trimmed = slice
        .split(|&b| b == 0)
        .next()
        .unwrap_or(slice);
    let s = String::from_utf8_lossy(trimmed).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn read_rational(tiff: &[u8], entry_off: usize, endian: Endian) -> Option<(u32, u32)> {
    let val_offset = endian.u32(tiff, entry_off + 8)? as usize;
    let num = endian.u32(tiff, val_offset)?;
    let den = endian.u32(tiff, val_offset + 4)?;
    Some((num, den))
}

fn read_gps_dms(tiff: &[u8], entry_off: usize, endian: Endian) -> Option<f64> {
    let val_offset = endian.u32(tiff, entry_off + 8)? as usize;
    if val_offset + 24 > tiff.len() {
        return None;
    }
    let d_num = endian.u32(tiff, val_offset)? as f64;
    let d_den = endian.u32(tiff, val_offset + 4)? as f64;
    let m_num = endian.u32(tiff, val_offset + 8)? as f64;
    let m_den = endian.u32(tiff, val_offset + 12)? as f64;
    let s_num = endian.u32(tiff, val_offset + 16)? as f64;
    let s_den = endian.u32(tiff, val_offset + 20)? as f64;

    if d_den <= 0.0 || m_den <= 0.0 || s_den <= 0.0 {
        return None;
    }

    let deg = d_num / d_den;
    let min = m_num / m_den;
    let sec = s_num / s_den;
    Some(deg + min / 60.0 + sec / 3600.0)
}

/// 解析 EXIF 时间字符串 "YYYY:MM:DD HH:MM:SS" 为毫秒级时间戳
fn parse_exif_datetime(s: &str) -> Option<i64> {
    let clean = s.trim();
    if clean.len() < 19 {
        return None;
    }
    let dt = chrono::NaiveDateTime::parse_from_str(&clean[..19], "%Y:%m:%d %H:%M:%S")
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(&clean[..19], "%Y-%m-%d %H:%M:%S"))
        .ok()?;
    let local_dt = Local.from_local_datetime(&dt).earliest()?;
    Some(local_dt.timestamp_millis())
}
