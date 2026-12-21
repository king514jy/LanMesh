use anyhow::Result;
use arboard::{Clipboard, ImageData};
use std::borrow::Cow;

use crate::core::geometry::Rect;
use crate::pal::traits::{PlatformClipboardDriver, ScreenBuffer};

pub struct WindowsClipboard;

impl PlatformClipboardDriver for WindowsClipboard {
    fn copy_image(buffer: &ScreenBuffer, rect: Rect) -> Result<()> {
        let w = rect.width as usize;
        let h = rect.height as usize;
        let mut rgba_data = Vec::with_capacity(w * h * 4);

        let buf_stride = buffer.width as usize;

        for y in rect.y..rect.bottom() {
            let ly = y;
            for x in rect.x..rect.right() {
                let lx = x;
                if lx >= 0 && ly >= 0 && (lx as u32) < buffer.width && (ly as u32) < buffer.height {
                    let idx = ((ly as usize) * buf_stride + (lx as usize)) * 4;
                    // buffer 是 BGRA，转成 RGBA
                    let b = buffer.data[idx];
                    let g = buffer.data[idx + 1];
                    let r = buffer.data[idx + 2];
                    rgba_data.push(r);
                    rgba_data.push(g);
                    rgba_data.push(b);
                    rgba_data.push(255);
                } else {
                    rgba_data.extend_from_slice(&[0, 0, 0, 255]);
                }
            }
        }

        let image_data = ImageData {
            width: w,
            height: h,
            bytes: Cow::Owned(rgba_data),
        };

        let mut clip = Clipboard::new()?;
        clip.set_image(image_data)?;
        Ok(())
    }

    fn copy_text(text: &str) -> Result<()> {
        let mut clip = Clipboard::new()?;
        clip.set_text(text)?;
        Ok(())
    }
}

impl WindowsClipboard {
    /// 将物理文件作为 CF_HDROP 塞入 Windows 剪贴板，支持直接在微信、QQ、浏览器、文件夹中 Ctrl+V 粘贴
    pub fn copy_file(path: &std::path::Path) -> Result<()> {
        use windows::Win32::Foundation::{BOOL, HANDLE, HWND, GlobalFree};
        use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
        use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GHND};

        #[repr(C)]
        struct DROPFILES {
            p_files: u32,
            pt: (i32, i32),
            f_nc: BOOL,
            f_wide: BOOL,
        }

        let abs_path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let path_str = abs_path.to_string_lossy().to_string();
        // 关键：彻底去除 Windows UNC 前缀 "\\?\" 并统一替换反斜杠，保证微信、QQ、浏览器等第三方软件 100% 识别
        let clean_path = path_str.strip_prefix(r"\\?\").unwrap_or(&path_str).replace('/', "\\");
        let mut wide: Vec<u16> = clean_path.encode_utf16().collect();
        wide.push(0);
        wide.push(0); // 双重 null 结尾

        let dropfiles_size = std::mem::size_of::<DROPFILES>();
        let total_bytes = dropfiles_size + wide.len() * 2;

        unsafe {
            let h_global = GlobalAlloc(GHND, total_bytes)?;
            let ptr = GlobalLock(h_global) as *mut u8;
            if ptr.is_null() {
                anyhow::bail!("GlobalAlloc failed");
            }

            let df = ptr as *mut DROPFILES;
            (*df).p_files = dropfiles_size as u32;
            (*df).pt = (0, 0);
            (*df).f_nc = BOOL(0);
            (*df).f_wide = BOOL(1);

            std::ptr::copy_nonoverlapping(
                wide.as_ptr() as *const u8,
                ptr.add(dropfiles_size),
                wide.len() * 2,
            );
            let _ = GlobalUnlock(h_global);

            let mut opened = false;
            for _ in 0..10 {
                if OpenClipboard(HWND(0 as _)).is_ok() {
                    opened = true;
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }

            if !opened {
                let _ = GlobalFree(h_global);
                anyhow::bail!("Failed to open Windows clipboard");
            }

            let _ = EmptyClipboard();
            if SetClipboardData(15, HANDLE(h_global.0 as _)).is_err() {
                let _ = GlobalFree(h_global);
                let _ = CloseClipboard();
                anyhow::bail!("Failed to set clipboard data");
            }
            let _ = CloseClipboard();
        }
        Ok(())
    }
}
