use anyhow::Result;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateRoundRectRgn, CreateSolidBrush, DeleteObject,
    EndPaint, FillRect, FrameRgn, GetDeviceCaps, SelectObject, SetBkMode, SetTextColor,
    SetWindowRgn, TextOutW, UpdateWindow, BACKGROUND_MODE, CLEARTYPE_QUALITY, DEFAULT_CHARSET,
    FW_MEDIUM, LOGPIXELSY, OUT_TT_PRECIS, PS_SOLID,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetSystemMetrics, KillTimer, LoadCursorW, PostQuitMessage, RegisterClassW, SetTimer,
    SetWindowLongPtrW, ShowWindow, TranslateMessage, CS_DROPSHADOW, CS_HREDRAW, CS_VREDRAW,
    GWLP_USERDATA, IDC_ARROW, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WM_DESTROY, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::pal::traits::Color;

pub struct ToastInfo {
    pub text: String,
    pub color: Color,
}

pub struct WindowsToast;

impl WindowsToast {
    /// 异步弹出 Toast 气泡（非阻塞，在独立线程运行自身消息泵，彻底杜绝 UI 线程阻塞与 Mutex 重入死锁）
    pub fn show(text: &str, color: Color) -> Result<()> {
        let text_owned = text.to_string();
        std::thread::Builder::new()
            .name("lanmesh-toast".into())
            .spawn(move || {
                let _ = Self::show_modal(&text_owned, color);
            })?;
        Ok(())
    }

    fn show_modal(text: &str, color: Color) -> Result<()> {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

            let class_name = w!("LanMesh_Toast_Notification");
            let wnd_class = WNDCLASSW {
                style: CS_DROPSHADOW | CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(Self::wnd_proc),
                lpszClassName: class_name,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };

            // 若类已被注册则忽略错误
            let _ = RegisterClassW(&wnd_class);

            let toast_w = 260;
            let toast_h = 50;
            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let screen_h = GetSystemMetrics(SM_CYSCREEN);
            let x = (screen_w - toast_w) / 2;
            let y = (screen_h - toast_h) / 2;

            let info = Box::new(ToastInfo {
                text: text.to_string(),
                color,
            });
            let info_ptr = Box::into_raw(info) as isize;

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class_name,
                w!("LanMesh Toast"),
                WS_POPUP,
                x,
                y,
                toast_w,
                toast_h,
                None,
                None,
                None,
                None,
            )?;

            SetWindowLongPtrW(hwnd, GWLP_USERDATA, info_ptr);

            // 圆角窗口剪裁 (14px 平滑圆角)
            let rgn = CreateRoundRectRgn(0, 0, toast_w + 1, toast_h + 1, 14, 14);
            let _ = SetWindowRgn(hwnd, rgn, true);

            // 2 秒后自动清理并销毁
            let _ = SetTimer(hwnd, 1, 2000, None);

            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = UpdateWindow(hwnd);

            // 独立线程的消息泵，定时器或鼠标点击后销毁窗口并安全退出
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            Ok(())
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_PAINT => {
                let info_ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const ToastInfo;
                let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);

                if !info_ptr.is_null() {
                    let info = &*info_ptr;

                    // 1. 填充乳白色底色 (#FAF9F6)
                    let bg_brush = CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x00F6F9FA)); // 0x00BBGGRR
                    let rect = windows::Win32::Foundation::RECT {
                        left: 0,
                        top: 0,
                        right: 260,
                        bottom: 50,
                    };
                    FillRect(hdc, &rect, bg_brush);
                    let _ = DeleteObject(bg_brush);

                    // 2. 绘制 1px 浅灰色圆角外边框
                    let border_rgn = CreateRoundRectRgn(0, 0, 261, 51, 14, 14);
                    let border_brush = CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x00E8E4DF));
                    let _ = FrameRgn(hdc, border_rgn, border_brush, 1, 1);
                    let _ = DeleteObject(border_brush);
                    let _ = DeleteObject(border_rgn);

                    // 3. 绘制平滑抗锯齿颜色色块圆点 (半径 7px，直径 14px)
                    let dot_brush = CreateSolidBrush(windows::Win32::Foundation::COLORREF(
                        (info.color.r as u32) | ((info.color.g as u32) << 8) | ((info.color.b as u32) << 16),
                    ));
                    let old_brush = SelectObject(hdc, dot_brush);
                    let dot_pen = CreatePen(PS_SOLID, 1, windows::Win32::Foundation::COLORREF(0x00C0C0C0));
                    let old_pen = SelectObject(hdc, dot_pen);
                    let _ = windows::Win32::Graphics::Gdi::Ellipse(hdc, 22, 17, 38, 33);
                    SelectObject(hdc, old_brush);
                    SelectObject(hdc, old_pen);
                    let _ = DeleteObject(dot_brush);
                    let _ = DeleteObject(dot_pen);

                    // 4. 绘制高质量 Cleartype 文字
                    let dpi = GetDeviceCaps(hdc, LOGPIXELSY);
                    let font_size = -((11 * dpi) / 72);
                    let font_name = w!("Microsoft YaHei UI");
                    let font = CreateFontW(
                        font_size,
                        0,
                        0,
                        0,
                        FW_MEDIUM.0 as i32,
                        0,
                        0,
                        0,
                        DEFAULT_CHARSET.0 as u32,
                        OUT_TT_PRECIS.0 as u32,
                        0,
                        CLEARTYPE_QUALITY.0 as u32,
                        0,
                        font_name,
                    );
                    let old_font = SelectObject(hdc, font);
                    let _ = SetBkMode(hdc, BACKGROUND_MODE(1)); // TRANSPARENT
                    let _ = SetTextColor(hdc, windows::Win32::Foundation::COLORREF(0x00403C34)); // 深石墨色 #343C40

                    let wide_text: Vec<u16> = info.text.encode_utf16().collect();
                    let _ = TextOutW(hdc, 48, 16, &wide_text);

                    SelectObject(hdc, old_font);
                    let _ = DeleteObject(font);
                }

                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_TIMER => {
                let _ = KillTimer(hwnd, 1);
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_LBUTTONDOWN | WM_KEYDOWN => {
                let _ = KillTimer(hwnd, 1);
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                let info_ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ToastInfo;
                if !info_ptr.is_null() {
                    let _ = Box::from_raw(info_ptr);
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                }
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
