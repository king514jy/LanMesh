use anyhow::Result;
use std::sync::{Arc, Mutex};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateRoundRectRgn, CreateSolidBrush, DeleteObject,
    DrawTextW, EndPaint, FillRgn, FrameRgn, InvalidateRect, SelectObject, SetBkMode,
    SetDIBitsToDevice, SetTextColor, BACKGROUND_MODE, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, PAINTSTRUCT,
    PS_SOLID,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetWindowLongPtrW, GetWindowRect, KillTimer, LoadCursorW, MoveWindow, PostQuitMessage,
    RegisterClassW, SetCursor, SetForegroundWindow, SetLayeredWindowAttributes, SetTimer,
    SetWindowLongPtrW, ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW,
    GWLP_USERDATA, IDC_HAND, IDC_SIZEALL, LWA_ALPHA, MSG, SW_SHOW,
    WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_NCCALCSIZE, WM_NCHITTEST,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_THICKFRAME, WS_VISIBLE,
};

const WM_MOUSELEAVE: u32 = 0x02A3;

use crate::core::geometry::Rect;
use crate::core::icon::get_icons;
use crate::core::renderer::SoftwareRenderer;
use crate::pal::traits::{Color, ScreenBuffer};

const CLOSE_BTN_SIZE: i32 = 26;
const CLOSE_BTN_MARGIN: i32 = 8;

const TIMER_HOVER_TIP: usize = 1001;
const TIMER_BADGE_DISMISS: usize = 1002;
const HOVER_DELAY_MS: u32 = 2000;
const BADGE_DISMISS_MS: u32 = 900;

struct PinnedState {
    buffer: ScreenBuffer,
    render_buffer: Vec<u8>,
    is_dragging: bool,
    drag_start: POINT,
    window_rect_start: RECT,
    hover_pin_btn: bool,

    // 透明度 (15..=100)
    opacity_percent: u32,

    // 鼠标悬停超过 2 秒的提示状态
    last_mouse_pos: POINT,
    show_hover_tip: bool,
    hover_tip_pos: POINT,

    // 调节透明度时的瞬态反馈徽标 (例如 "透明度: 60%")
    badge_text: Option<String>,
}

pub struct WindowsPinnedWindow;

impl WindowsPinnedWindow {
    /// 计算右上角 pin 图标按钮的相对局部矩形区域
    pub fn get_pin_button_rect(width: u32) -> Rect {
        let x = (width as i32) - CLOSE_BTN_SIZE - CLOSE_BTN_MARGIN;
        let y = CLOSE_BTN_MARGIN;
        Rect::new(x, y, CLOSE_BTN_SIZE, CLOSE_BTN_SIZE)
    }

    /// 在指定屏幕物理坐标处弹出顶层无边框钉图窗口（贴图置顶显示）
    pub fn show(image_buffer: ScreenBuffer, screen_x: i32, screen_y: i32) -> Result<()> {
        let width = image_buffer.width;
        let height = image_buffer.height;
        if width == 0 || height == 0 {
            return Ok(());
        }

        std::thread::spawn(move || {
            unsafe {
                let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

                let class_name = w!("LanMesh_Pinned_Window");
                let wnd_class = WNDCLASSW {
                    style: CS_HREDRAW | CS_VREDRAW, // 移除过于浓重的旧版系统硬黑投影 CS_DROPSHADOW
                    lpfnWndProc: Some(Self::wnd_proc),
                    lpszClassName: class_name,
                    hCursor: LoadCursorW(None, IDC_SIZEALL).unwrap_or_default(),
                    ..Default::default()
                };

                let _ = RegisterClassW(&wnd_class);

                let render_buffer = image_buffer.data.clone();
                let state = Arc::new(Mutex::new(PinnedState {
                    buffer: image_buffer,
                    render_buffer,
                    is_dragging: false,
                    drag_start: POINT::default(),
                    window_rect_start: RECT::default(),
                    hover_pin_btn: false,
                    opacity_percent: 100,
                    last_mouse_pos: POINT::default(),
                    show_hover_tip: false,
                    hover_tip_pos: POINT::default(),
                    badge_text: None,
                }));

                let state_ptr = Arc::into_raw(state) as *mut _;

                let hwnd = match CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                    class_name,
                    w!("LanMesh Pinned Screenshot"),
                    WS_POPUP | WS_VISIBLE | WS_THICKFRAME,
                    screen_x,
                    screen_y,
                    width as i32,
                    height as i32,
                    None,
                    None,
                    None,
                    Some(state_ptr),
                ) {
                    Ok(h) => h,
                    Err(e) => {
                        tracing::error!("Failed to create pinned window: {:?}", e);
                        return;
                    }
                };

                // 借助现代 DWM 框架合成极其轻盈、柔和、自然的系统微阴影
                let margins = MARGINS {
                    cxLeftWidth: 1,
                    cxRightWidth: 1,
                    cyTopHeight: 1,
                    cyBottomHeight: 1,
                };
                let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

                // 初始化窗口透明度为 100% (255)
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);

                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        });

        Ok(())
    }

    /// 从大屏幕底图缓冲区裁切指定矩形区域，生成独立的贴图 ScreenBuffer
    pub fn crop_buffer(source: &ScreenBuffer, rect: Rect) -> ScreenBuffer {
        let w = rect.width as u32;
        let h = rect.height as u32;
        let mut data = vec![0u8; (w * h * 4) as usize];
        let src_stride = source.width as usize;

        for dy in 0..h {
            let sy = rect.y + dy as i32;
            if sy < 0 || sy >= source.height as i32 {
                continue;
            }
            for dx in 0..w {
                let sx = rect.x + dx as i32;
                if sx < 0 || sx >= source.width as i32 {
                    continue;
                }
                let src_offset = ((sy as usize) * src_stride + (sx as usize)) * 4;
                let dst_offset = ((dy as usize) * (w as usize) + (dx as usize)) * 4;
                data[dst_offset..dst_offset + 4]
                    .copy_from_slice(&source.data[src_offset..src_offset + 4]);
            }
        }

        ScreenBuffer {
            data,
            width: w,
            height: h,
            x_offset: rect.x,
            y_offset: rect.y,
        }
    }

    /// 应用透明度并触发瞬态反馈胶囊
    unsafe fn apply_opacity(hwnd: HWND, state: &mut PinnedState, new_opacity: u32) {
        state.opacity_percent = new_opacity;
        state.badge_text = Some(format!("透明度: {}%", new_opacity));
        state.show_hover_tip = false;

        let alpha = ((new_opacity as f32 / 100.0) * 255.0) as u8;
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);

        let _ = SetTimer(hwnd, TIMER_BADGE_DISMISS, BADGE_DISMISS_MS, None);
        let _ = InvalidateRect(hwnd, None, false);
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Mutex<PinnedState>;

        match msg {
            windows::Win32::UI::WindowsAndMessaging::WM_CREATE => {
                let create_struct = lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW;
                if !create_struct.is_null() {
                    let lp_param = (*create_struct).lpCreateParams;
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp_param as isize);
                }
                LRESULT(0)
            }
            WM_NCCALCSIZE => {
                // 拦截非客户区计算，让贴图画面 100% 填满客户区，同时由 DWM 投射现代细腻极淡阴影
                if wparam.0 != 0 {
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_NCHITTEST => {
                // 恒定返回 HTCLIENT (1)，防止 WS_THICKFRAME 在边缘触发鼠标拖拽缩放指针
                LRESULT(1)
            }
            WM_PAINT => {
                if !state_ptr.is_null() {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &mut ps);
                    let mut state = (*state_ptr).lock().unwrap();

                    let w = state.buffer.width;
                    let h = state.buffer.height;

                    // 1. 还原基础画面（100% 纯净原始像素，不添加任何边框，保障找茬对齐 0 误差）
                    let src_data = state.buffer.data.clone();
                    state.render_buffer.copy_from_slice(&src_data);

                    // 2. 在右上角渲染 Pin 悬浮胶囊图钉按钮（支持悬停高亮与点击关闭）
                    let btn_rect = Self::get_pin_button_rect(w);
                    let (bg_color, border_c, icon_tint) = if state.hover_pin_btn {
                        (
                            Color::rgb(240, 78, 90), // 悬停态：警示红，暗示点击即拔针关闭
                            Color::rgba(255, 255, 255, 200),
                            Some(Color::WHITE),
                        )
                    } else {
                        (
                            Color::rgb(255, 255, 255), // 闲置态：纯正纯白底，纯净通透不脏色
                            Color::rgba(0, 0, 0, 35),  // 极细微高质感边界
                            Some(Color::rgb(30, 144, 255)), // 经典天蓝图钉
                        )
                    };

                    let btn_radius = 7;
                    // 按钮背景微阴影 (SDF 完美亚像素软阴影，不渗漏不脏边)
                    let shadow_r = Rect::new(btn_rect.x, btn_rect.y + 1, btn_rect.width, btn_rect.height);
                    SoftwareRenderer::draw_rounded_rect(&mut state.render_buffer, w, h, shadow_r, btn_radius, Color::rgba(0, 0, 0, 20));
                    // 按钮主体与圆角描边
                    SoftwareRenderer::draw_rounded_rect(&mut state.render_buffer, w, h, btn_rect, btn_radius, bg_color);
                    SoftwareRenderer::draw_rounded_rect_outline(&mut state.render_buffer, w, h, btn_rect, btn_radius, border_c);

                    // 居中绘制 Pin 图标
                    let pin_icon = &get_icons().pin;
                    let icon_x = btn_rect.x + (btn_rect.width - pin_icon.width as i32) / 2;
                    let icon_y = btn_rect.y + (btn_rect.height - pin_icon.height as i32) / 2;
                    SoftwareRenderer::draw_rgba_icon(
                        &mut state.render_buffer,
                        w as usize,
                        icon_x,
                        icon_y,
                        pin_icon,
                        icon_tint,
                    );

                    let bmi = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: w as i32,
                            biHeight: -(h as i32),
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB.0,
                            ..Default::default()
                        },
                        bmiColors: [windows::Win32::Graphics::Gdi::RGBQUAD::default()],
                    };

                    let _ = SetDIBitsToDevice(
                        hdc,
                        0,
                        0,
                        w,
                        h,
                        0,
                        0,
                        0,
                        h,
                        state.render_buffer.as_ptr() as *const _,
                        &bmi,
                        DIB_RGB_COLORS,
                    );

                    // 4. 调节透明度时的瞬态反馈徽标（在窗口正中央显示 0.9 秒后自动消失）
                    if let Some(badge_text) = &state.badge_text {
                        let _ = SetBkMode(hdc, BACKGROUND_MODE(1)); // TRANSPARENT
                        let hfont = CreateFontW(
                            -16, 0, 0, 0, 600, // FW_SEMIBOLD
                            0, 0, 0, 1, 0, 0, 5, 0,
                            w!("Microsoft YaHei"),
                        );
                        let old_font = SelectObject(hdc, hfont);

                        let mut wide: Vec<u16> = badge_text.encode_utf16().chain(std::iter::once(0)).collect();
                        let text_len = wide.len().saturating_sub(1);

                        let mut calc_r = RECT::default();
                        let _ = DrawTextW(hdc, &mut wide[..text_len], &mut calc_r, DT_CALCRECT | DT_NOPREFIX);

                        let tw = calc_r.right - calc_r.left;
                        let th = calc_r.bottom - calc_r.top;
                        let pad_x = 16;
                        let pad_y = 8;
                        let badge_w = tw + pad_x * 2;
                        let badge_h = th + pad_y * 2;

                        let bx = (w as i32 - badge_w) / 2;
                        let by = (h as i32 - badge_h) / 2;

                        let rgn = CreateRoundRectRgn(bx, by, bx + badge_w, by + badge_h, 10, 10);
                        let brush = CreateSolidBrush(COLORREF(0x00181614)); // 墨深灰
                        let pen = CreatePen(PS_SOLID, 1, COLORREF(0x00504B46));

                        let _ = FillRgn(hdc, rgn, brush);
                        let _ = FrameRgn(hdc, rgn, brush, 1, 1);

                        let _ = DeleteObject(brush);
                        let _ = DeleteObject(pen);
                        let _ = DeleteObject(rgn);

                        let _ = SetTextColor(hdc, COLORREF(0x00FFFFFF));
                        let mut draw_r = RECT {
                            left: bx,
                            top: by,
                            right: bx + badge_w,
                            bottom: by + badge_h,
                        };
                        let _ = DrawTextW(
                            hdc,
                            &mut wide[..text_len],
                            &mut draw_r,
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                        );

                        SelectObject(hdc, old_font);
                        let _ = DeleteObject(hfont);
                    }

                    // 5. 鼠标悬停超过 2 秒的提示气泡（在鼠标位置附近提示 "Ctrl + 滚轮 调节透明度"）
                    if state.show_hover_tip && state.badge_text.is_none() {
                        let tip_str = "Ctrl + 滚轮 调节透明度";
                        let _ = SetBkMode(hdc, BACKGROUND_MODE(1));
                        let hfont = CreateFontW(
                            -12, 0, 0, 0, 400, // FW_NORMAL
                            0, 0, 0, 1, 0, 0, 5, 0,
                            w!("Microsoft YaHei"),
                        );
                        let old_font = SelectObject(hdc, hfont);

                        let mut wide: Vec<u16> = tip_str.encode_utf16().chain(std::iter::once(0)).collect();
                        let text_len = wide.len().saturating_sub(1);

                        let mut calc_r = RECT::default();
                        let _ = DrawTextW(hdc, &mut wide[..text_len], &mut calc_r, DT_CALCRECT | DT_NOPREFIX);

                        let tw = calc_r.right - calc_r.left;
                        let th = calc_r.bottom - calc_r.top;
                        let pad_x = 9;
                        let pad_y = 5;
                        let tip_w = tw + pad_x * 2;
                        let tip_h = th + pad_y * 2;

                        // 默认出现在鼠标右下方 (+12, +18)
                        let mut tx = state.hover_tip_pos.x + 12;
                        let mut ty = state.hover_tip_pos.y + 18;

                        // 贴合贴图窗口边界，避免跑出窗口边缘被切断
                        if tx + tip_w > w as i32 - 4 {
                            tx = (state.hover_tip_pos.x - tip_w - 6).max(4);
                        }
                        if ty + tip_h > h as i32 - 4 {
                            ty = (state.hover_tip_pos.y - tip_h - 6).max(4);
                        }

                        let rgn = CreateRoundRectRgn(tx, ty, tx + tip_w, ty + tip_h, 6, 6);
                        let brush = CreateSolidBrush(COLORREF(0x0022201E)); // 墨黑
                        let pen = CreatePen(PS_SOLID, 1, COLORREF(0x004A4642));

                        let _ = FillRgn(hdc, rgn, brush);
                        let _ = FrameRgn(hdc, rgn, brush, 1, 1);

                        let _ = DeleteObject(brush);
                        let _ = DeleteObject(pen);
                        let _ = DeleteObject(rgn);

                        let _ = SetTextColor(hdc, COLORREF(0x00FFFFFF));
                        let mut draw_r = RECT {
                            left: tx + pad_x,
                            top: ty + pad_y,
                            right: tx + pad_x + tw,
                            bottom: ty + pad_y + th,
                        };
                        let _ = DrawTextW(hdc, &mut wide[..text_len], &mut draw_r, DT_NOPREFIX);

                        SelectObject(hdc, old_font);
                        let _ = DeleteObject(hfont);
                    }

                    let _ = EndPaint(hwnd, &ps);
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                if !state_ptr.is_null() {
                    let is_on_btn = {
                        let state = (*state_ptr).lock().unwrap();
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        let mut w_rect = RECT::default();
                        let _ = GetWindowRect(hwnd, &mut w_rect);
                        let local_x = pt.x - w_rect.left;
                        let local_y = pt.y - w_rect.top;
                        let btn_rect = Self::get_pin_button_rect(state.buffer.width);
                        btn_rect.contains_point(crate::core::geometry::Point::new(local_x, local_y))
                    };

                    // 点击右上角 Pin 按钮：拔钉销毁贴图窗口！
                    if is_on_btn {
                        let _ = DestroyWindow(hwnd);
                        return LRESULT(0);
                    }

                    // 否则拖拽整体贴图窗口
                    let mut state = (*state_ptr).lock().unwrap();
                    state.is_dragging = true;
                    state.show_hover_tip = false;
                    let _ = KillTimer(hwnd, TIMER_HOVER_TIP);

                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    state.drag_start = pt;

                    let mut w_rect = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut w_rect);
                    state.window_rect_start = w_rect;

                    SetCapture(hwnd);
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if !state_ptr.is_null() {
                    let mut state = (*state_ptr).lock().unwrap();
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);

                    let mut w_rect = RECT::default();
                    let _ = GetWindowRect(hwnd, &mut w_rect);
                    let local_x = pt.x - w_rect.left;
                    let local_y = pt.y - w_rect.top;
                    let btn_rect = Self::get_pin_button_rect(state.buffer.width);
                    let is_hover_btn = btn_rect.contains_point(crate::core::geometry::Point::new(local_x, local_y));

                    let mut cursor_icon = IDC_SIZEALL;
                    if is_hover_btn {
                        cursor_icon = IDC_HAND;
                    }
                    let _ = SetCursor(LoadCursorW(None, cursor_icon).unwrap_or_default());

                    if is_hover_btn != state.hover_pin_btn {
                        state.hover_pin_btn = is_hover_btn;
                        let _ = InvalidateRect(hwnd, None, false);
                    }

                    if state.is_dragging {
                        let dx = pt.x - state.drag_start.x;
                        let dy = pt.y - state.drag_start.y;
                        let orig = state.window_rect_start;
                        let new_x = orig.left + dx;
                        let new_y = orig.top + dy;
                        let w = orig.right - orig.left;
                        let h = orig.bottom - orig.top;
                        let _ = MoveWindow(hwnd, new_x, new_y, w, h, false);
                    } else {
                        // 注册鼠标离开窗口跟踪
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut tme);

                        // 监测鼠标位移，重置 2 秒悬停倒计时
                        let dist = (pt.x - state.last_mouse_pos.x).abs() + (pt.y - state.last_mouse_pos.y).abs();
                        if dist > 2 {
                            state.last_mouse_pos = pt;
                            if state.show_hover_tip {
                                state.show_hover_tip = false;
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            // 重新启动 2 秒悬停定时器
                            let _ = SetTimer(hwnd, TIMER_HOVER_TIP, HOVER_DELAY_MS, None);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                if !state_ptr.is_null() {
                    let mut state = (*state_ptr).lock().unwrap();
                    let _ = KillTimer(hwnd, TIMER_HOVER_TIP);
                    if state.show_hover_tip {
                        state.show_hover_tip = false;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
                LRESULT(0)
            }
            WM_TIMER => {
                if !state_ptr.is_null() {
                    let timer_id = wparam.0;
                    if timer_id == TIMER_HOVER_TIP {
                        let _ = KillTimer(hwnd, TIMER_HOVER_TIP);
                        let mut state = (*state_ptr).lock().unwrap();
                        if !state.is_dragging && !state.hover_pin_btn {
                            let mut w_rect = RECT::default();
                            let _ = GetWindowRect(hwnd, &mut w_rect);
                            state.hover_tip_pos = POINT {
                                x: state.last_mouse_pos.x - w_rect.left,
                                y: state.last_mouse_pos.y - w_rect.top,
                            };
                            state.show_hover_tip = true;
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    } else if timer_id == TIMER_BADGE_DISMISS {
                        let _ = KillTimer(hwnd, TIMER_BADGE_DISMISS);
                        let mut state = (*state_ptr).lock().unwrap();
                        state.badge_text = None;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                if !state_ptr.is_null() {
                    let fw_keys = (wparam.0 & 0xFFFF) as u16;
                    let is_ctrl = (fw_keys & 0x0008) != 0 || (GetKeyState(0x11) < 0);

                    // 只要按住 Ctrl 并滚轮，即可灵敏调节不透明度 (15% ~ 100%)
                    if is_ctrl {
                        let z_delta = ((wparam.0 >> 16) as i16) as i32;
                        let mut state = (*state_ptr).lock().unwrap();
                        let current = state.opacity_percent;
                        let new_val = if z_delta > 0 {
                            (current + 5).min(100)
                        } else {
                            current.saturating_sub(5).max(15)
                        };

                        Self::apply_opacity(hwnd, &mut state, new_val);
                        return LRESULT(0);
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                if !state_ptr.is_null() {
                    let mut state = (*state_ptr).lock().unwrap();
                    if state.is_dragging {
                        state.is_dragging = false;
                        let _ = ReleaseCapture();
                        // 拖拽释放后重新开始悬停计时
                        let _ = SetTimer(hwnd, TIMER_HOVER_TIP, HOVER_DELAY_MS, None);
                    }
                }
                LRESULT(0)
            }
            WM_RBUTTONDOWN => {
                // 经典贴图操作：右键直接关闭/销毁贴图窗口
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let key = wparam.0 as i32;
                if key == 0x1B {
                    // ESC 键关闭贴图
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }

                if !state_ptr.is_null() {
                    // 数字键一键设定透明度：5 为 50%，0 为 100%，1~9 为 10%~90%
                    let target_opacity = match key {
                        0x30 | 0x60 => Some(100), // '0' or NumPad 0
                        0x31 | 0x61 => Some(10),  // '1'
                        0x32 | 0x62 => Some(20),  // '2'
                        0x33 | 0x63 => Some(30),  // '3'
                        0x34 | 0x64 => Some(40),  // '4'
                        0x35 | 0x65 => Some(50),  // '5'
                        0x36 | 0x66 => Some(60),  // '6'
                        0x37 | 0x67 => Some(70),  // '7'
                        0x38 | 0x68 => Some(80),  // '8'
                        0x39 | 0x69 => Some(90),  // '9'
                        0xDB | 0xBD => {          // '[' or '-'
                            let state = (*state_ptr).lock().unwrap();
                            let current = state.opacity_percent;
                            Some(current.saturating_sub(10).max(15))
                        }
                        0xDD | 0xBB => {          // ']' or '+' / '='
                            let state = (*state_ptr).lock().unwrap();
                            let current = state.opacity_percent;
                            Some((current + 10).min(100))
                        }
                        _ => None,
                    };

                    if let Some(opacity) = target_opacity {
                        let mut state = (*state_ptr).lock().unwrap();
                        Self::apply_opacity(hwnd, &mut state, opacity);
                        return LRESULT(0);
                    }
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = KillTimer(hwnd, TIMER_HOVER_TIP);
                let _ = KillTimer(hwnd, TIMER_BADGE_DISMISS);
                if !state_ptr.is_null() {
                    let _ = Arc::from_raw(state_ptr);
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                }
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

