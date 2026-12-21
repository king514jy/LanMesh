use anyhow::Result;
use arboard::{Clipboard, ImageData};
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;
use tracing::{debug, info};

#[derive(Debug, Clone)]
pub struct ClipboardMessage {
    pub content_type: String, // "text/plain", "image/png"
    pub data: String,         // UTF-8 text or Base64 data
    pub source_node_id: String,
}

pub struct MeshClipboard {
    sender: broadcast::Sender<ClipboardMessage>,
    running: Arc<AtomicBool>,
}

impl MeshClipboard {
    pub fn new() -> (Self, broadcast::Receiver<ClipboardMessage>) {
        let (sender, receiver) = broadcast::channel(100);
        let running = Arc::new(AtomicBool::new(false));
        (Self { sender, running }, receiver)
    }

    pub fn sender(&self) -> broadcast::Sender<ClipboardMessage> {
        self.sender.clone()
    }

    pub fn write_text(&self, text: &str) -> Result<()> {
        let mut cb = Clipboard::new()?;
        cb.set_text(text)?;
        Ok(())
    }

    /// 读取剪贴板中复制的文件列表 (支持 Windows Explorer 右键复制文件、macOS/Linux 智能解析)
    pub fn read_files(&self) -> Result<Vec<String>> {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::HWND;
            use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
            use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

            unsafe {
                if OpenClipboard(HWND(std::ptr::null_mut())).is_ok() {
                    struct ClipboardGuard;
                    impl Drop for ClipboardGuard {
                        fn drop(&mut self) {
                            unsafe {
                                let _ = CloseClipboard();
                            }
                        }
                    }
                    let _guard = ClipboardGuard;

                    // CF_HDROP 格式代号固定为 15
                    const CF_HDROP_ID: u32 = 15;
                    if let Ok(handle) = GetClipboardData(CF_HDROP_ID) {
                        if !handle.is_invalid() {
                            let hdrop = HDROP(handle.0);
                            let count = DragQueryFileW(hdrop, 0xFFFFFFFF, None);
                            if count > 0 {
                                let mut files = Vec::with_capacity(count as usize);
                                for i in 0..count {
                                    let len = DragQueryFileW(hdrop, i, None);
                                    if len > 0 {
                                        let mut buf = vec![0u16; (len + 1) as usize];
                                        let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
                                        if copied > 0 {
                                            let path_str = String::from_utf16_lossy(&buf[..copied as usize]);
                                            let clean = path_str.trim();
                                            if !clean.is_empty() && std::path::Path::new(clean).exists() {
                                                files.push(clean.to_string());
                                            }
                                        }
                                    }
                                }
                                if !files.is_empty() {
                                    return Ok(files);
                                }
                            }
                        }
                    }
                }
            }
        }

        // 兜底智能探测：如果剪贴板文本是一行或多行真实存在的本地文件绝对路径
        if let Ok(Some(text)) = self.read_text() {
            let lines: Vec<&str> = text.lines().map(|l| l.trim().trim_matches('"')).filter(|l| !l.is_empty()).collect();
            if !lines.is_empty() {
                let all_exist = lines.iter().all(|l| {
                    let p = std::path::Path::new(l);
                    p.is_absolute() && p.exists()
                });
                if all_exist {
                    return Ok(lines.into_iter().map(|s| s.to_string()).collect());
                }
            }
        }

        Ok(Vec::new())
    }

    pub fn read_text(&self) -> Result<Option<String>> {
        let mut cb = Clipboard::new()?;
        match cb.get_text() {
            Ok(t) if !t.trim().is_empty() => Ok(Some(t)),
            _ => Ok(None),
        }
    }

    pub fn read_image_png(&self) -> Result<Option<Vec<u8>>> {
        let mut cb = Clipboard::new()?;
        if let Ok(img_data) = cb.get_image() {
            let width = img_data.width as u32;
            let height = img_data.height as u32;
            if width > 0 && height > 0 {
                if let Some(img) = image::RgbaImage::from_raw(width, height, img_data.bytes.into_owned()) {
                    let mut png_bytes = Vec::new();
                    let mut cursor = std::io::Cursor::new(&mut png_bytes);
                    img.write_to(&mut cursor, image::ImageFormat::Png)?;
                    return Ok(Some(png_bytes));
                }
            }
        }
        Ok(None)
    }

    pub fn write_image_png_base64(&self, base64_png: &str) -> Result<()> {
        let png_bytes = base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            base64_png,
        )?;
        let img = image::load_from_memory(&png_bytes)?.to_rgba8();
        let (width, height) = img.dimensions();
        let raw = img.into_raw();

        let image_data = ImageData {
            width: width as usize,
            height: height as usize,
            bytes: Cow::Owned(raw),
        };

        let mut cb = Clipboard::new()?;
        cb.set_image(image_data)?;
        Ok(())
    }

    /// Spawns a background thread polling the clipboard for changes and broadcasting them
    pub fn start_polling(&self, local_node_id: String) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }

        let sender = self.sender.clone();
        let running = self.running.clone();

        std::thread::spawn(move || {
            info!("Clipboard listener thread started.");
            let mut last_text = String::new();

            while running.load(Ordering::SeqCst) {
                if let Ok(mut cb) = Clipboard::new() {
                    if let Ok(text) = cb.get_text() {
                        if !text.is_empty() && text != last_text {
                            last_text = text.clone();
                            debug!("Local clipboard text changed (len: {})", text.len());
                            let _ = sender.send(ClipboardMessage {
                                content_type: "text/plain".to_string(),
                                data: text,
                                source_node_id: local_node_id.clone(),
                            });
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(500));
            }
            info!("Clipboard listener thread stopped.");
        });
    }

    pub fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
    }
}
