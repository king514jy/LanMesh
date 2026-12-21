use anyhow::Result;
use std::sync::{Arc, Mutex};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateRoundRectRgn, CreateSolidBrush, DeleteObject,
    DrawTextW, EndPaint, FillRect, FillRgn, InvalidateRect, SelectObject, SetBkMode,
    SetStretchBltMode, SetTextColor, StretchDIBits, BACKGROUND_MODE, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HALFTONE, HFONT,
    PAINTSTRUCT, PS_SOLID,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, KillTimer, LoadCursorW, MoveWindow,
    PostQuitMessage, RegisterClassW, SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HWND_NOTOPMOST,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_SIZEALL, MSG, SM_CXSCREEN, SM_CYSCREEN,
    SWP_NOMOVE, SWP_NOSIZE, SW_SHOW, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_TIMER, WNDCLASSW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

use crate::pal::traits::{PlatformClipboardDriver, ScreenBuffer};
use crate::pal::windows::clipboard::WindowsClipboard;

const TIMER_COPY_RESET: usize = 3001;
const COPY_BTN_RESET_MS: u32 = 1500;
const HEADER_HEIGHT: i32 = 44;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TwinButtonId {
    PinWindow,
    CopyTranslated,
    Close,
}

struct TwinWindowState {
    translated_buffer: ScreenBuffer,
    translated_text: String,

    is_pinned: bool,
    copied_success: bool,

    is_dragging: bool,
    drag_start: POINT,
    window_rect_start: RECT,

    hover_btn: Option<TwinButtonId>,

    btn_pin_rect: RECT,
    btn_copy_rect: RECT,
    btn_close_rect: RECT,

    font_btn: HFONT,
    bg_brush: windows::Win32::Graphics::Gdi::HBRUSH,
    header_brush: windows::Win32::Graphics::Gdi::HBRUSH,
    divider_pen: windows::Win32::Graphics::Gdi::HPEN,
}

pub struct WindowsTranslateTwinWindow;

impl WindowsTranslateTwinWindow {
    /// 弹出仿微信“原地擦除图文翻译”独立视窗
    /// 默认位置与截图屏幕位置 1:1 精确对齐，支持拖开查看原图与一键置顶悬浮
    pub fn show(
        translated_buffer: ScreenBuffer,
        translated_text: String,
        screen_x: i32,
        screen_y: i32,
    ) -> Result<()> {
        std::thread::spawn(move || {
            unsafe {
                let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

                let class_name = w!("LanMesh_Translate_Window");
                let wnd_class = WNDCLASSW {
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(Self::wnd_proc),
                    lpszClassName: class_name,
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    ..Default::default()
                };

                let _ = RegisterClassW(&wnd_class);

                let screen_w = GetSystemMetrics(SM_CXSCREEN);
                let screen_h = GetSystemMetrics(SM_CYSCREEN);

                let img_w = translated_buffer.width as i32;
                let img_h = translated_buffer.height as i32;

                // 微信同款体验：窗口客户区尺寸与截图原图尺寸 1:1，保证原地无缝对齐
                // 顶部操作栏最小需要约 260px 宽度
                let client_w = (img_w + 24).max(280);
                let client_h = img_h + HEADER_HEIGHT + 20;

                let mut adj_rect = RECT {
                    left: 0,
                    top: 0,
                    right: client_w,
                    bottom: client_h,
                };
                let _ = AdjustWindowRectEx(
                    &mut adj_rect,
                    WS_OVERLAPPEDWINDOW,
                    false,
                    windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0),
                );

                let target_w = adj_rect.right - adj_rect.left;
                let target_h = adj_rect.bottom - adj_rect.top;

                // 图像在 client area 内居中渲染的偏移坐标：
                let area_w = client_w - 24;
                let area_h = client_h - HEADER_HEIGHT - 20;
                let draw_x = 12 + (area_w - img_w) / 2;
                let draw_y = (HEADER_HEIGHT + 10) + (area_h - img_h) / 2;

                // 核心算法：反向推导窗口顶层坐标 (pos_x, pos_y)，使得窗口内部渲染的图片左上角正好落在屏幕 (screen_x, screen_y) 处！
                let ideal_win_x = screen_x - draw_x + adj_rect.left;
                let ideal_win_y = screen_y - draw_y + adj_rect.top;

                // 屏幕边界安全保护，防止窗口标题栏出界
                let pos_x = ideal_win_x.clamp(0, (screen_w - target_w).max(0));
                let pos_y = ideal_win_y.clamp(0, (screen_h - target_h).max(0));

                let font_btn = CreateFontW(
                    -12, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, w!("Microsoft YaHei"),
                );

                let bg_brush = CreateSolidBrush(COLORREF(0x001C1C1C)); // 典雅石墨暗黑
                let header_brush = CreateSolidBrush(COLORREF(0x00242424)); // 顶部操作栏微亮灰
                let divider_pen = CreatePen(PS_SOLID, 1, COLORREF(0x003A3A3A));

                let state = Arc::new(Mutex::new(TwinWindowState {
                    translated_buffer,
                    translated_text,
                    is_pinned: false,
                    copied_success: false,
                    is_dragging: false,
                    drag_start: POINT::default(),
                    window_rect_start: RECT::default(),
                    hover_btn: None,
                    btn_pin_rect: RECT::default(),
                    btn_copy_rect: RECT::default(),
                    btn_close_rect: RECT::default(),
                    font_btn,
                    bg_brush,
                    header_brush,
                    divider_pen,
                }));

                let state_ptr: *mut Mutex<TwinWindowState> = Arc::into_raw(state) as *mut _;

                let hwnd = match CreateWindowExW(
                    windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0),
                    class_name,
                    w!("翻译"),
                    WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                    pos_x,
                    pos_y,
                    target_w,
                    target_h,
                    None,
                    None,
                    None,
                    Some(state_ptr as *mut _),
                ) {
                    Ok(h) => h,
                    Err(e) => {
                        tracing::error!("Failed to create Twin translate window: {:?}", e);
                        return;
                    }
                };

                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                // 退出时安全清理资源
                let state_arc: Arc<Mutex<TwinWindowState>> = Arc::from_raw(state_ptr);
                let state = state_arc.lock().unwrap();
                let _ = DeleteObject(state.font_btn);
                let _ = DeleteObject(state.bg_brush);
                let _ = DeleteObject(state.header_brush);
                let _ = DeleteObject(state.divider_pen);
            }
        });

        Ok(())
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Mutex<TwinWindowState>;

        match msg {
            windows::Win32::UI::WindowsAndMessaging::WM_CREATE => {
                let create_struct = lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW;
                if !create_struct.is_null() {
                    let lp_param = (*create_struct).lpCreateParams;
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp_param as isize);
                }
                LRESULT(0)
            }
            WM_PAINT => {
                if !state_ptr.is_null() {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &mut ps);
                    let mut state = (*state_ptr).lock().unwrap();

                    let mut client_rect = RECT::default();
                    let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut client_rect);
                    let win_w = client_rect.right - client_rect.left;
                    let win_h = client_rect.bottom - client_rect.top;

                    // 1. 铺底色
                    FillRect(hdc, &client_rect, state.bg_brush);

                    // 2. 绘制顶部 Header 控制栏
                    let header_rect = RECT {
                        left: 0,
                        top: 0,
                        right: win_w,
                        bottom: HEADER_HEIGHT,
                    };
                    FillRect(hdc, &header_rect, state.header_brush);

                    // 绘制底部分割线
                    let old_pen = SelectObject(hdc, state.divider_pen);
                    let _ = windows::Win32::Graphics::Gdi::MoveToEx(hdc, 0, HEADER_HEIGHT, None);
                    let _ = windows::Win32::Graphics::Gdi::LineTo(hdc, win_w, HEADER_HEIGHT);
                    SelectObject(hdc, old_pen);

                    let _ = SetBkMode(hdc, BACKGROUND_MODE(1));
                    let old_font = SelectObject(hdc, state.font_btn);

                    let btn_y = 8;
                    let btn_h = 28;

                    // 3.1 左侧胶囊按钮：置顶功能放到了最左侧 [ 📌 置顶 / 📌 已置顶 ]
                    let pin_w = if state.is_pinned { 76 } else { 66 };
                    state.btn_pin_rect = RECT {
                        left: 12,
                        top: btn_y,
                        right: 12 + pin_w,
                        bottom: btn_y + btn_h,
                    };
                    let (pin_text, pin_bg, pin_fg) = if state.is_pinned {
                        ("📌 已置顶", COLORREF(0x00785012), COLORREF(0x00FFFFFF))
                    } else if state.hover_btn == Some(TwinButtonId::PinWindow) {
                        ("📌 置顶", COLORREF(0x004A4A4A), COLORREF(0x00FFFFFF))
                    } else {
                        ("📌 置顶", COLORREF(0x00333333), COLORREF(0x00D0D0D0))
                    };
                    Self::draw_pill_button(hdc, state.btn_pin_rect, pin_text, pin_bg, pin_fg);

                    // 3.2 右侧操作胶囊按钮群
                    let mut right_cursor = win_w - 12;

                    // 关闭按钮 [ ✕ ]
                    let close_w = 30;
                    state.btn_close_rect = RECT {
                        left: right_cursor - close_w,
                        top: btn_y,
                        right: right_cursor,
                        bottom: btn_y + btn_h,
                    };
                    right_cursor -= close_w + 8;
                    let close_bg = if state.hover_btn == Some(TwinButtonId::Close) {
                        COLORREF(0x003333E8)
                    } else {
                        COLORREF(0x00333333)
                    };
                    Self::draw_pill_button(hdc, state.btn_close_rect, "✕", close_bg, COLORREF(0x00FFFFFF));

                    // 复制译文按钮 [ 复制译文 ]
                    let copy_w = 76;
                    state.btn_copy_rect = RECT {
                        left: right_cursor - copy_w,
                        top: btn_y,
                        right: right_cursor,
                        bottom: btn_y + btn_h,
                    };
                    let (copy_text, copy_bg, copy_fg) = if state.copied_success {
                        ("已复制 ✓", COLORREF(0x0045B26B), COLORREF(0x00FFFFFF))
                    } else if state.hover_btn == Some(TwinButtonId::CopyTranslated) {
                        ("复制译文", COLORREF(0x00484848), COLORREF(0x00FFFFFF))
                    } else {
                        ("复制译文", COLORREF(0x00333333), COLORREF(0x00E0E0E0))
                    };
                    Self::draw_pill_button(hdc, state.btn_copy_rect, copy_text, copy_bg, copy_fg);

                    // 4. 图像内容主绘制区域 (Header 下方，纯净展示，不覆盖任何角标文字)
                    let content_top = HEADER_HEIGHT + 1;
                    let content_h = win_h - content_top;
                    let content_w = win_w;

                    Self::draw_scaled_buffer(
                        hdc,
                        &state.translated_buffer,
                        12,
                        content_top + 10,
                        content_w - 24,
                        content_h - 20,
                    );

                    SelectObject(hdc, old_font);
                    let _ = EndPaint(hwnd, &ps);
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                if !state_ptr.is_null() {
                    // 使用 lparam 获取精确的客户区坐标，彻底消除系统标题栏与边框的高度偏移误差
                    let local_x = (lparam.0 & 0xffff) as i16 as i32;
                    let local_y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;

                    let mut clicked_btn: Option<TwinButtonId> = None;
                    {
                        let state = (*state_ptr).lock().unwrap();
                        let contains = |r: &RECT| -> bool {
                            local_x >= r.left && local_x <= r.right && local_y >= r.top && local_y <= r.bottom
                        };
                        if contains(&state.btn_pin_rect) {
                            clicked_btn = Some(TwinButtonId::PinWindow);
                        } else if contains(&state.btn_copy_rect) {
                            clicked_btn = Some(TwinButtonId::CopyTranslated);
                        } else if contains(&state.btn_close_rect) {
                            clicked_btn = Some(TwinButtonId::Close);
                        }
                    }

                    match clicked_btn {
                        Some(TwinButtonId::Close) => {
                            let _ = DestroyWindow(hwnd);
                            return LRESULT(0);
                        }
                        Some(TwinButtonId::CopyTranslated) => {
                            let mut state = (*state_ptr).lock().unwrap();
                            let _ = WindowsClipboard::copy_text(&state.translated_text);
                            state.copied_success = true;
                            let _ = SetTimer(hwnd, TIMER_COPY_RESET, COPY_BTN_RESET_MS, None);
                            drop(state);
                            let _ = InvalidateRect(hwnd, None, false);
                            return LRESULT(0);
                        }
                        Some(TwinButtonId::PinWindow) => {
                            let mut state = (*state_ptr).lock().unwrap();
                            state.is_pinned = !state.is_pinned;
                            let pin_flag = if state.is_pinned { HWND_TOPMOST } else { HWND_NOTOPMOST };
                            drop(state);
                            let _ = SetWindowPos(hwnd, pin_flag, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
                            let _ = InvalidateRect(hwnd, None, false);
                            return LRESULT(0);
                        }
                        None => {
                            // 仅当点击在 Header 栏的非按钮区域时触发拖拽整体窗口
                            if local_y <= HEADER_HEIGHT {
                                let mut pt = POINT::default();
                                let _ = GetCursorPos(&mut pt);
                                let mut w_rect = RECT::default();
                                let _ = GetWindowRect(hwnd, &mut w_rect);

                                let mut state = (*state_ptr).lock().unwrap();
                                state.is_dragging = true;
                                state.drag_start = pt;
                                state.window_rect_start = w_rect;
                                drop(state);
                                SetCapture(hwnd);
                            }
                        }
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if !state_ptr.is_null() {
                    let local_x = (lparam.0 & 0xffff) as i16 as i32;
                    let local_y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;

                    let mut state = (*state_ptr).lock().unwrap();
                    if state.is_dragging {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let dx = pt.x - state.drag_start.x;
                        let dy = pt.y - state.drag_start.y;
                        let orig = state.window_rect_start;
                        let new_x = orig.left + dx;
                        let new_y = orig.top + dy;
                        let w = orig.right - orig.left;
                        let h = orig.bottom - orig.top;
                        let _ = MoveWindow(hwnd, new_x, new_y, w, h, false);
                        return LRESULT(0);
                    }

                    // 悬停检测
                    let contains = |r: &RECT| -> bool {
                        local_x >= r.left && local_x <= r.right && local_y >= r.top && local_y <= r.bottom
                    };
                    let new_hover = if contains(&state.btn_pin_rect) {
                        Some(TwinButtonId::PinWindow)
                    } else if contains(&state.btn_copy_rect) {
                        Some(TwinButtonId::CopyTranslated)
                    } else if contains(&state.btn_close_rect) {
                        Some(TwinButtonId::Close)
                    } else {
                        None
                    };

                    let cursor_icon = if new_hover.is_some() {
                        IDC_HAND
                    } else if local_y <= HEADER_HEIGHT {
                        IDC_SIZEALL
                    } else {
                        IDC_ARROW
                    };
                    let _ = SetCursor(LoadCursorW(None, cursor_icon).unwrap_or_default());

                    if new_hover != state.hover_btn {
                        state.hover_btn = new_hover;
                        drop(state);
                        let _ = InvalidateRect(hwnd, None, false);
                    }

                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                if !state_ptr.is_null() {
                    let mut state = (*state_ptr).lock().unwrap();
                    if state.is_dragging {
                        state.is_dragging = false;
                        let _ = ReleaseCapture();
                    }
                }
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == TIMER_COPY_RESET && !state_ptr.is_null() {
                    let _ = KillTimer(hwnd, TIMER_COPY_RESET);
                    let mut state = (*state_ptr).lock().unwrap();
                    state.copied_success = false;
                    drop(state);
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                if wparam.0 == VK_ESCAPE.0 as usize {
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    /// 辅助绘制优雅圆角胶囊按钮
    unsafe fn draw_pill_button(
        hdc: windows::Win32::Graphics::Gdi::HDC,
        rect: RECT,
        text: &str,
        bg_color: COLORREF,
        fg_color: COLORREF,
    ) {
        let rgn = CreateRoundRectRgn(rect.left, rect.top, rect.right, rect.bottom, 6, 6);
        let brush = CreateSolidBrush(bg_color);
        let _ = FillRgn(hdc, rgn, brush);
        let _ = DeleteObject(brush);
        let _ = DeleteObject(rgn);

        let _ = SetTextColor(hdc, fg_color);
        let mut text_u16: Vec<u16> = text.encode_utf16().collect();
        let mut text_r = rect;
        let _ = DrawTextW(
            hdc,
            &mut text_u16,
            &mut text_r,
            DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX,
        );
    }

    /// 保持宽高比居中缩放绘制像素缓冲区画面（纯净无遮挡）
    unsafe fn draw_scaled_buffer(
        hdc: windows::Win32::Graphics::Gdi::HDC,
        buffer: &ScreenBuffer,
        area_x: i32,
        area_y: i32,
        area_w: i32,
        area_h: i32,
    ) {
        let img_w = buffer.width as i32;
        let img_h = buffer.height as i32;
        if img_w <= 0 || img_h <= 0 || area_w <= 10 || area_h <= 10 {
            return;
        }

        let scale_x = area_w as f32 / img_w as f32;
        let scale_y = area_h as f32 / img_h as f32;
        let scale = scale_x.min(scale_y);

        let draw_w = (img_w as f32 * scale).round() as i32;
        let draw_h = (img_h as f32 * scale).round() as i32;
        let draw_x = area_x + (area_w - draw_w) / 2;
        let draw_y = area_y + (area_h - draw_h) / 2;

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: img_w,
                biHeight: -img_h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            bmiColors: [windows::Win32::Graphics::Gdi::RGBQUAD::default()],
        };

        let _ = SetStretchBltMode(hdc, HALFTONE);
        let _ = StretchDIBits(
            hdc,
            draw_x,
            draw_y,
            draw_w,
            draw_h,
            0,
            0,
            img_w,
            img_h,
            Some(buffer.data.as_ptr() as *const _),
            &bmi,
            DIB_RGB_COLORS,
            windows::Win32::Graphics::Gdi::SRCCOPY,
        );
    }
}
