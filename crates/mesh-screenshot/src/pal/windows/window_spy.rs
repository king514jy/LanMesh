use crate::core::geometry::Rect;
use crate::pal::traits::PlatformWindowSpy;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetWindowLongW, GetWindowRect, IsIconic, IsWindowVisible,
    WindowFromPoint, GA_ROOT, GWL_EXSTYLE, WS_EX_TOOLWINDOW,
};

pub struct WindowsWindowSpy;

impl PlatformWindowSpy for WindowsWindowSpy {
    fn detect_window_rect(x: i32, y: i32) -> Option<Rect> {
        unsafe {
            let pt = POINT { x, y };
            let hit_hwnd = WindowFromPoint(pt);
            if hit_hwnd.0.is_null() {
                return None;
            }

            let root_hwnd = GetAncestor(hit_hwnd, GA_ROOT);
            let target_hwnd = if !root_hwnd.0.is_null() {
                root_hwnd
            } else {
                hit_hwnd
            };

            let mut win_rect = RECT::default();
            let hr = DwmGetWindowAttribute(
                target_hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut win_rect as *mut _ as *mut _,
                std::mem::size_of::<RECT>() as u32,
            );

            if hr.is_ok() {
                let w = win_rect.right - win_rect.left;
                let h = win_rect.bottom - win_rect.top;
                if w > 20 && h > 20 {
                    return Some(Rect::new(win_rect.left, win_rect.top, w, h));
                }
            }

            None
        }
    }
}

impl WindowsWindowSpy {
    /// 在截图初始化瞬间，按 Z 轴从前到后枚举所有桌面可见窗口真实可视边界
    pub fn enumerate_desktop_windows(screen_offset_x: i32, screen_offset_y: i32) -> Vec<Rect> {
        let mut list: Vec<Rect> = Vec::new();
        let list_ptr = &mut list as *mut Vec<Rect> as isize;

        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return BOOL(1);
            }

            // 过滤 Windows 10/11 挂起或处于其他虚拟桌面的 Cloaked 窗口
            let mut cloaked: u32 = 0;
            let _ = DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut _ as *mut _,
                std::mem::size_of::<u32>() as u32,
            );
            if cloaked != 0 {
                return BOOL(1);
            }

            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
            // 忽略纯 ToolWindow 类型的浮动条
            if (ex_style & WS_EX_TOOLWINDOW.0 as i32) != 0 {
                return BOOL(1);
            }

            let mut win_rect = RECT::default();
            let hr = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut win_rect as *mut _ as *mut _,
                std::mem::size_of::<RECT>() as u32,
            );

            let rect = if hr.is_ok() {
                let w = win_rect.right - win_rect.left;
                let h = win_rect.bottom - win_rect.top;
                if w > 30 && h > 30 {
                    Some(Rect::new(win_rect.left, win_rect.top, w, h))
                } else {
                    None
                }
            } else {
                let _ = GetWindowRect(hwnd, &mut win_rect);
                let w = win_rect.right - win_rect.left;
                let h = win_rect.bottom - win_rect.top;
                if w > 30 && h > 30 {
                    Some(Rect::new(win_rect.left, win_rect.top, w, h))
                } else {
                    None
                }
            };

            if let Some(r) = rect {
                let list = &mut *(lparam.0 as *mut Vec<Rect>);
                list.push(r);
            }

            BOOL(1)
        }

        unsafe {
            let _ = EnumWindows(Some(enum_proc), LPARAM(list_ptr));
        }

        // 转换为相对于当前虚拟屏幕原点的局部像素坐标
        list.into_iter()
            .map(|r| Rect::new(r.x - screen_offset_x, r.y - screen_offset_y, r.width, r.height))
            .collect()
    }
}
