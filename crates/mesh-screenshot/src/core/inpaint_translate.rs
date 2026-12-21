use crate::pal::traits::ScreenBuffer;
use mesh_ocr::OcrTextBlock;

#[cfg(windows)]
use windows::Win32::Foundation::{COLORREF, RECT};
#[cfg(windows)]
use windows::Win32::Graphics::Gdi::*;

/// 原地涂抹擦除原文字并在原位精确绘制翻译后的译文
pub fn generate_translated_screen_buffer(
    original: &ScreenBuffer,
    blocks: &[OcrTextBlock],
    translations: &[String],
) -> ScreenBuffer {
    let mut canvas = original.clone();
    let w = canvas.width as i32;
    let h = canvas.height as i32;

    if w <= 0 || h <= 0 || blocks.is_empty() {
        return canvas;
    }

    for (block, trans) in blocks.iter().zip(translations.iter()) {
        let text_to_draw = trans.trim();
        if text_to_draw.is_empty() {
            continue;
        }

        // 1. 计算文本包围盒 (加 1~2px 边距安全覆盖)
        let min_x = (block.box_points.iter().map(|p| p.x).fold(f32::INFINITY, f32::min) - 1.0).max(0.0) as i32;
        let min_y = (block.box_points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min) - 1.0).max(0.0) as i32;
        let max_x = (block.box_points.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max) + 1.0).min(w as f32 - 1.0) as i32;
        let max_y = (block.box_points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max) + 1.0).min(h as f32 - 1.0) as i32;

        let box_w = (max_x - min_x + 1).max(6);
        let box_h = (max_y - min_y + 1).max(6);

        // 2. 环绕采样背景底色（取外围 1~2px 像素的均值）
        let mut r_sum = 0u64;
        let mut g_sum = 0u64;
        let mut b_sum = 0u64;
        let mut count = 0u64;

        // 采样上下边缘
        for x in min_x..=max_x {
            for y in [min_y.saturating_sub(2), (max_y + 2).min(h - 1)] {
                let idx = ((y as usize) * (w as usize) + (x as usize)) * 4;
                if idx + 3 < canvas.data.len() {
                    b_sum += canvas.data[idx] as u64;
                    g_sum += canvas.data[idx + 1] as u64;
                    r_sum += canvas.data[idx + 2] as u64;
                    count += 1;
                }
            }
        }
        // 采样左右边缘
        for y in min_y..=max_y {
            for x in [min_x.saturating_sub(2), (max_x + 2).min(w - 1)] {
                let idx = ((y as usize) * (w as usize) + (x as usize)) * 4;
                if idx + 3 < canvas.data.len() {
                    b_sum += canvas.data[idx] as u64;
                    g_sum += canvas.data[idx + 1] as u64;
                    r_sum += canvas.data[idx + 2] as u64;
                    count += 1;
                }
            }
        }

        let (bg_r, bg_g, bg_b) = if count > 0 {
            ((r_sum / count) as u8, (g_sum / count) as u8, (b_sum / count) as u8)
        } else {
            (250, 250, 250)
        };

        // 3. 执行纯内存快速 Inpaint（抹除原文字，填充采样背景色）
        for y in min_y..=max_y {
            let row_start = (y as usize) * (w as usize) * 4;
            for x in min_x..=max_x {
                let idx = row_start + (x as usize) * 4;
                if idx + 3 < canvas.data.len() {
                    canvas.data[idx] = bg_b;
                    canvas.data[idx + 1] = bg_g;
                    canvas.data[idx + 2] = bg_r;
                    canvas.data[idx + 3] = 255;
                }
            }
        }

        // 4. Windows GDI 高质量平滑文本渲染至原位
        #[cfg(windows)]
        unsafe {
            let mem_dc = CreateCompatibleDC(None);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: box_w,
                    biHeight: -box_h, // 顶向下
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                bmiColors: [windows::Win32::Graphics::Gdi::RGBQUAD::default()],
            };

            let mut dib_bits: *mut std::ffi::c_void = std::ptr::null_mut();
            if let Ok(hbm) = CreateDIBSection(
                mem_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut dib_bits,
                None,
                0,
            ) {
                let old_bm = SelectObject(mem_dc, hbm);

                // 将 DIB 初态以背景色填平
                let dib_slice = std::slice::from_raw_parts_mut(
                    dib_bits as *mut u8,
                    (box_w * box_h * 4) as usize,
                );
                for pixel in dib_slice.chunks_exact_mut(4) {
                    pixel[0] = bg_b;
                    pixel[1] = bg_g;
                    pixel[2] = bg_r;
                    pixel[3] = 255;
                }

                // 自适应字号预估：根据文本长度与框高自动调整
                let char_count = text_to_draw.chars().count().max(1);
                let fs = ((box_h as f32 * 0.75).min((box_w as f32 / char_count as f32) * 1.8) as i32)
                    .clamp(11, 40);

                let hfont = CreateFontW(
                    -(fs), 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0,
                    windows::core::w!("Microsoft YaHei"),
                );
                let old_font = SelectObject(mem_dc, hfont);

                // 根据背景明度自适应文字颜色（白底黑字 / 黑底白字）
                let lum = (bg_r as f32 * 0.299 + bg_g as f32 * 0.587 + bg_b as f32 * 0.114) as u8;
                let text_color = if lum > 135 {
                    COLORREF(0x001A1A1A)
                } else {
                    COLORREF(0x00F8F8F8)
                };
                let _ = SetTextColor(mem_dc, text_color);
                let _ = SetBkMode(mem_dc, BACKGROUND_MODE(1)); // TRANSPARENT

                let mut wide: Vec<u16> = text_to_draw.encode_utf16().chain(std::iter::once(0)).collect();
                let text_len = wide.len().saturating_sub(1);
                let mut text_rect = RECT {
                    left: 0,
                    top: 0,
                    right: box_w,
                    bottom: box_h,
                };
                let _ = DrawTextW(
                    mem_dc,
                    &mut wide[..text_len],
                    &mut text_rect,
                    DT_CENTER | DT_VCENTER | DT_WORDBREAK | DT_NOPREFIX,
                );

                // 将排版绘制完的 DIB 像素回写至 canvas.data
                for dy in 0..box_h {
                    let ty = min_y + dy;
                    if ty < 0 || ty >= h {
                        continue;
                    }
                    for dx in 0..box_w {
                        let tx = min_x + dx;
                        if tx < 0 || tx >= w {
                            continue;
                        }
                        let target_idx = ((ty as usize) * (w as usize) + (tx as usize)) * 4;
                        let dib_idx = ((dy as usize) * (box_w as usize) + (dx as usize)) * 4;
                        canvas.data[target_idx..target_idx + 4]
                            .copy_from_slice(&dib_slice[dib_idx..dib_idx + 4]);
                    }
                }

                SelectObject(mem_dc, old_font);
                let _ = DeleteObject(hfont);
                SelectObject(mem_dc, old_bm);
                let _ = DeleteObject(hbm);
            }
            let _ = DeleteDC(mem_dc);
        }
    }

    canvas
}
