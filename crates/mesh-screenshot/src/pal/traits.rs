use anyhow::Result;

/// 通用颜色定义 (RGBA)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub const BLACK: Color = Color::rgb(0, 0, 0);
    pub const WHITE: Color = Color::rgb(255, 255, 255);
    pub const RED: Color = Color::rgb(235, 60, 60);
    pub const GREEN: Color = Color::rgb(46, 204, 113);
    pub const BLUE: Color = Color::rgb(52, 152, 219);
    pub const YELLOW: Color = Color::rgb(241, 196, 15);
    pub const CYAN: Color = Color::rgb(0, 190, 180);

    pub fn to_hex(&self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

/// 屏幕像素缓冲区（统一为 BGRA 32 位格式，与 Windows DIB / macOS Metal/Cocoa 原生显存格式对齐）
#[derive(Clone)]
pub struct ScreenBuffer {
    pub width: u32,
    pub height: u32,
    pub x_offset: i32,
    pub y_offset: i32,
    /// 32-bit BGRA raw data: [B, G, R, A, B, G, R, A, ...]
    pub data: Vec<u8>,
}

impl ScreenBuffer {
    pub fn new(width: u32, height: u32, x_offset: i32, y_offset: i32) -> Self {
        let size = (width * height * 4) as usize;
        Self {
            width,
            height,
            x_offset,
            y_offset,
            data: vec![0; size],
        }
    }

    #[inline(always)]
    pub fn get_pixel(&self, x: i32, y: i32) -> Color {
        let lx = x - self.x_offset;
        let ly = y - self.y_offset;
        if lx < 0 || ly < 0 || lx >= self.width as i32 || ly >= self.height as i32 {
            return Color::BLACK;
        }
        let idx = ((ly as u32 * self.width + lx as u32) * 4) as usize;
        if idx + 3 < self.data.len() {
            let b = self.data[idx];
            let g = self.data[idx + 1];
            let r = self.data[idx + 2];
            let a = self.data[idx + 3];
            Color::rgba(r, g, b, a)
        } else {
            Color::BLACK
        }
    }
}

/// 平台抽象：屏幕捕获驱动
pub trait PlatformCapturer {
    /// 抓取全屏（包含所有外接扩展显示器，返回虚拟屏幕整体像素数据）
    fn capture_all_screens() -> Result<ScreenBuffer>;
}

/// 平台抽象：智能窗口嗅探（用于鼠标滑过时自动吸附）
pub trait PlatformWindowSpy {
    /// 根据全局物理屏幕坐标，探测光标下方的操作系统窗口/控件矩形
    fn detect_window_rect(x: i32, y: i32) -> Option<crate::core::geometry::Rect>;
}

/// 平台抽象：原生系统剪贴板操作
pub trait PlatformClipboardDriver {
    /// 写入位图图像
    fn copy_image(buffer: &ScreenBuffer, rect: crate::core::geometry::Rect) -> Result<()>;
    /// 写入纯文本（如取色器复制 HEX 或 OCR 文本）
    fn copy_text(text: &str) -> Result<()>;
}
