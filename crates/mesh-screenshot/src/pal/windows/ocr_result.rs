use anyhow::Result;
use std::sync::{Arc, Mutex};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    FillRect, InvalidateRect, SelectObject, SetBkMode, SetStretchBltMode, SetTextColor,
    StretchDIBits, BACKGROUND_MODE, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HALFTONE, HFONT, PAINTSTRUCT, PS_SOLID,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetClientRect, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, KillTimer, PostQuitMessage,
    RegisterClassW, SendMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, ES_AUTOVSCROLL, ES_MULTILINE,
    ES_WANTRETURN, GWLP_USERDATA, GWLP_WNDPROC, HMENU, IDC_ARROW, MSG, SM_CXSCREEN, SM_CYSCREEN,
    SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOW, WM_CREATE, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_MOUSEMOVE, WM_PAINT, WM_SETFONT, WM_SIZE, WM_TIMER, WNDCLASSW, WNDPROC, WS_CHILD,
    WS_OVERLAPPEDWINDOW, WS_VISIBLE, WS_VSCROLL,
};

use crate::pal::traits::{PlatformClipboardDriver, ScreenBuffer};
use crate::pal::windows::clipboard::WindowsClipboard;

const TIMER_COPY_RESET: usize = 2001;
const COPY_BTN_RESET_MS: u32 = 1500;
const RIGHT_PANEL_WIDTH: i32 = 360;
const TOOLBAR_HEIGHT: i32 = 48;
const FOOTER_HEIGHT: i32 = 32;

static mut PREV_EDIT_PROC: WNDPROC = None;

struct OcrWindowState {
    image_buffer: ScreenBuffer,
    text: String,
    char_count: usize,
    edit_hwnd: Option<HWND>,
    font_bold: HFONT,
    font_normal: HFONT,
    font_edit: HFONT,
    bg_brush_left: windows::Win32::Graphics::Gdi::HBRUSH,
    bg_brush_right: windows::Win32::Graphics::Gdi::HBRUSH,
    border_pen: windows::Win32::Graphics::Gdi::HPEN,
    copy_btn_rect: RECT,
    hover_copy_btn: bool,
    copied_success: bool,
    is_translation: bool,
    _translation: Option<String>,
}

pub struct WindowsOcrResultWindow;

impl WindowsOcrResultWindow {
    /// 弹出仿微信独立的 OCR 识别与双语翻译结果窗口
    pub fn show(image_buffer: ScreenBuffer, text: String, translation: Option<String>) -> Result<()> {
        let raw_text = text.trim().to_string();
        let is_translation = translation.is_some();
        let display_text = if let Some(ref trans) = translation {
            format!("【译文】\r\n{}\r\n\r\n--------------------------------\r\n【原文】\r\n{}", trans.trim(), raw_text)
        } else {
            raw_text.clone()
        };
        let char_count = display_text.chars().count();

        std::thread::spawn(move || {
            unsafe {
                let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

                let class_name = w!("LanMesh_Ocr_Result_Window");
                let wnd_class = WNDCLASSW {
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(Self::wnd_proc),
                    lpszClassName: class_name,
                    hCursor: windows::Win32::UI::WindowsAndMessaging::LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    ..Default::default()
                };

                let _ = RegisterClassW(&wnd_class);

                // 根据屏幕分辨率与图像尺寸计算优雅适中的窗口初态大小
                let screen_w = GetSystemMetrics(SM_CXSCREEN);
                let screen_h = GetSystemMetrics(SM_CYSCREEN);

                let img_w = image_buffer.width as i32;
                let img_h = image_buffer.height as i32;

                // 左侧图片预览区理想宽度，右侧文本区固定约 380px
                let target_left_w = (img_w + 40).clamp(420, (screen_w as f32 * 0.55) as i32);
                let target_h = (img_h + 80).clamp(520, (screen_h as f32 * 0.78) as i32);
                let target_w = (target_left_w + RIGHT_PANEL_WIDTH + 20).min((screen_w as f32 * 0.9) as i32);

                let pos_x = (screen_w - target_w) / 2;
                let pos_y = (screen_h - target_h) / 2;

                let font_bold = CreateFontW(
                    -15, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0, w!("Microsoft YaHei"),
                );
                let font_normal = CreateFontW(
                    -13, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, w!("Microsoft YaHei"),
                );
                let font_edit = CreateFontW(
                    -14, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, w!("Microsoft YaHei"),
                );

                let bg_brush_left = CreateSolidBrush(COLORREF(0x00232220)); // 深灰雅致底色
                let bg_brush_right = CreateSolidBrush(COLORREF(0x00FAFAFA)); // 浅亮质感白底
                let border_pen = CreatePen(PS_SOLID, 1, COLORREF(0x00E2E2E2));

                let state = Arc::new(Mutex::new(OcrWindowState {
                    image_buffer,
                    text: display_text,
                    char_count,
                    edit_hwnd: None,
                    font_bold,
                    font_normal,
                    font_edit,
                    bg_brush_left,
                    bg_brush_right,
                    border_pen,
                    copy_btn_rect: RECT::default(),
                    hover_copy_btn: false,
                    copied_success: false,
                    is_translation,
                    _translation: translation,
                }));

                let state_ptr = Arc::into_raw(state) as *mut _;

                let window_title = if is_translation {
                    w!("划词翻译 - LanMesh")
                } else {
                    w!("提取文字 - LanMesh")
                };
                let hwnd = match CreateWindowExW(
                    windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0),
                    class_name,
                    window_title,
                    WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                    pos_x,
                    pos_y,
                    target_w,
                    target_h,
                    None,
                    None,
                    None,
                    Some(state_ptr),
                ) {
                    Ok(h) => h,
                    Err(e) => {
                        tracing::error!("Failed to create OCR result window: {:?}", e);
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
            }
        });

        Ok(())
    }

    /// 针对 EDIT 控件进行 WndProc 拦截，让在编辑框内按 ESC 键也能直接关闭主窗口
    unsafe extern "system" fn edit_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_KEYDOWN && wparam.0 == VK_ESCAPE.0 as usize {
            if let Ok(parent) = windows::Win32::UI::WindowsAndMessaging::GetParent(hwnd) {
                if !parent.is_invalid() {
                    let _ = DestroyWindow(parent);
                    return LRESULT(0);
                }
            }
        }
        if let Some(prev) = PREV_EDIT_PROC {
            CallWindowProcW(Some(prev), hwnd, msg, wparam, lparam)
        } else {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Mutex<OcrWindowState>;

        match msg {
            WM_CREATE => {
                let create_struct = lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW;
                if !create_struct.is_null() {
                    let lp_param = (*create_struct).lpCreateParams;
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp_param as isize);

                    let state_ptr = lp_param as *mut Mutex<OcrWindowState>;
                    if !state_ptr.is_null() {
                        let mut state = (*state_ptr).lock().unwrap();
                        let initial_text: Vec<u16> = state.text.encode_utf16().chain(std::iter::once(0)).collect();

                        // 创建右侧核心多行富文本/编辑框控件 (EDIT)
                        let edit_res = CreateWindowExW(
                            windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0),
                            w!("EDIT"),
                            PCWSTR(initial_text.as_ptr()),
                            WS_CHILD
                                | WS_VISIBLE
                                | WS_VSCROLL
                                | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                                    ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | ES_WANTRETURN as u32,
                                ),
                            0,
                            0,
                            100,
                            100,
                            hwnd,
                            HMENU(501 as *mut _),
                            GetModuleHandleW(None).unwrap_or_default(),
                            None,
                        );

                        if let Ok(edit_hwnd) = edit_res {
                            SendMessageW(
                                edit_hwnd,
                                WM_SETFONT,
                                WPARAM(state.font_edit.0 as usize),
                                LPARAM(1),
                            );

                            let prev = SetWindowLongPtrW(
                                edit_hwnd,
                                GWLP_WNDPROC,
                                Self::edit_subclass_proc as *const () as isize,
                            );
                            PREV_EDIT_PROC = std::mem::transmute(prev);

                            state.edit_hwnd = Some(edit_hwnd);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_SIZE => {
                if !state_ptr.is_null() {
                    let mut rect = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rect);
                    let win_w = rect.right - rect.left;
                    let win_h = rect.bottom - rect.top;

                    let right_x = (win_w - RIGHT_PANEL_WIDTH).max(0);
                    let edit_y = TOOLBAR_HEIGHT;
                    let edit_w = RIGHT_PANEL_WIDTH - 20;
                    let edit_h = (win_h - TOOLBAR_HEIGHT - FOOTER_HEIGHT).max(100);

                    let mut state = (*state_ptr).lock().unwrap();

                    // 更新“一键复制”按钮的响应矩形范围 (右侧工具条右上角)
                    let btn_w = 90;
                    let btn_h = 30;
                    let btn_x = win_w - btn_w - 16;
                    let btn_y = (TOOLBAR_HEIGHT - btn_h) / 2;
                    state.copy_btn_rect = RECT {
                        left: btn_x,
                        top: btn_y,
                        right: btn_x + btn_w,
                        bottom: btn_y + btn_h,
                    };

                    if let Some(edit_hwnd) = state.edit_hwnd {
                        let _ = SetWindowPos(
                            edit_hwnd,
                            HWND(0 as _),
                            right_x + 10,
                            edit_y,
                            edit_w,
                            edit_h,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                    drop(state);
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_PAINT => {
                if !state_ptr.is_null() {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &mut ps);
                    let state = (*state_ptr).lock().unwrap();

                    let mut client_rect = RECT::default();
                    let _ = GetClientRect(hwnd, &mut client_rect);
                    let win_w = client_rect.right - client_rect.left;
                    let win_h = client_rect.bottom - client_rect.top;

                    let right_panel_x = (win_w - RIGHT_PANEL_WIDTH).max(0);
                    let left_area_w = right_panel_x;
                    let left_area_h = win_h;

                    // 1. 绘制左侧原图展示区深灰底色
                    let left_rect = RECT {
                        left: 0,
                        top: 0,
                        right: left_area_w,
                        bottom: left_area_h,
                    };
                    FillRect(hdc, &left_rect, state.bg_brush_left);

                    // 2. 居中绘制原图截图 (保持宽高比缩放)
                    let img_w = state.image_buffer.width as i32;
                    let img_h = state.image_buffer.height as i32;
                    if img_w > 0 && img_h > 0 && left_area_w > 20 && left_area_h > 20 {
                        let margin = 20;
                        let max_w = (left_area_w - margin * 2).max(1);
                        let max_h = (left_area_h - margin * 2).max(1);

                        let scale_x = max_w as f32 / img_w as f32;
                        let scale_y = max_h as f32 / img_h as f32;
                        let scale = scale_x.min(scale_y).min(1.0); // 最大不放大，保持原汁原味

                        let draw_w = (img_w as f32 * scale).round() as i32;
                        let draw_h = (img_h as f32 * scale).round() as i32;
                        let draw_x = (left_area_w - draw_w) / 2;
                        let draw_y = (left_area_h - draw_h) / 2;

                        let bmi = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: img_w,
                                biHeight: -img_h, // 顶部向下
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
                            Some(state.image_buffer.data.as_ptr() as *const _),
                            &bmi,
                            DIB_RGB_COLORS,
                            windows::Win32::Graphics::Gdi::SRCCOPY,
                        );
                    }

                    // 3. 绘制右侧文本面板背景
                    let right_rect = RECT {
                        left: right_panel_x,
                        top: 0,
                        right: win_w,
                        bottom: win_h,
                    };
                    FillRect(hdc, &right_rect, state.bg_brush_right);

                    // 4. 绘制左右中间精美 1px 分割线
                    let old_pen = SelectObject(hdc, state.border_pen);
                    let _ = windows::Win32::Graphics::Gdi::MoveToEx(hdc, right_panel_x, 0, None);
                    let _ = windows::Win32::Graphics::Gdi::LineTo(hdc, right_panel_x, win_h);

                    // 5. 绘制右侧工具栏顶部标题与字数
                    let _ = SetBkMode(hdc, BACKGROUND_MODE(1));
                    let old_font = SelectObject(hdc, state.font_bold);
                    let _ = SetTextColor(hdc, COLORREF(0x00222222));

                    let title_text = if state.is_translation {
                        "双语翻译结果".to_string()
                    } else {
                        format!("识别文本 ({} 字)", state.char_count)
                    };
                    let mut title_u16: Vec<u16> = title_text.encode_utf16().collect();
                    let mut title_r = RECT {
                        left: right_panel_x + 16,
                        top: 0,
                        right: state.copy_btn_rect.left - 10,
                        bottom: TOOLBAR_HEIGHT,
                    };
                    let _ = DrawTextW(
                        hdc,
                        &mut title_u16,
                        &mut title_r,
                        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                    );

                    // 6. 绘制“复制全部”按钮
                    let default_label = if state.is_translation { "复制内容" } else { "复制全部" };
                    let (btn_bg, btn_fg, btn_label) = if state.copied_success {
                        (
                            CreateSolidBrush(COLORREF(0x006ED046)), // 清新绿已复制
                            COLORREF(0x00FFFFFF),
                            "√ 已复制",
                        )
                    } else if state.hover_copy_btn {
                        (
                            CreateSolidBrush(COLORREF(0x00F0F0F0)), // 悬停淡灰
                            COLORREF(0x002B78E4), // 微信蓝
                            default_label,
                        )
                    } else {
                        (
                            CreateSolidBrush(COLORREF(0x00FFFFFF)), // 闲置白底
                            COLORREF(0x00444444),
                            default_label,
                        )
                    };

                    FillRect(hdc, &state.copy_btn_rect, btn_bg);
                    windows::Win32::Graphics::Gdi::FrameRect(hdc, &state.copy_btn_rect, state.bg_brush_left);
                    let _ = DeleteObject(btn_bg);

                    let _ = SelectObject(hdc, state.font_normal);
                    let _ = SetTextColor(hdc, btn_fg);
                    let mut btn_u16: Vec<u16> = btn_label.encode_utf16().collect();
                    let mut btn_r = state.copy_btn_rect;
                    let _ = DrawTextW(
                        hdc,
                        &mut btn_u16,
                        &mut btn_r,
                        DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX,
                    );

                    // 7. 绘制右下角优雅操作说明
                    let _ = SetTextColor(hdc, COLORREF(0x00999999));
                    let mut tip_u16: Vec<u16> = "按 ESC 或点击右上角关闭"
                        .encode_utf16()
                        .collect();
                    let mut tip_r = RECT {
                        left: right_panel_x + 16,
                        top: win_h - FOOTER_HEIGHT,
                        right: win_w - 16,
                        bottom: win_h,
                    };
                    let _ = DrawTextW(
                        hdc,
                        &mut tip_u16,
                        &mut tip_r,
                        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
                    );

                    SelectObject(hdc, old_font);
                    SelectObject(hdc, old_pen);
                    let _ = EndPaint(hwnd, &ps);
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if !state_ptr.is_null() {
                    let mouse_x = (lparam.0 & 0xFFFF) as i16 as i32;
                    let mouse_y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;

                    let mut state = (*state_ptr).lock().unwrap();
                    let is_hover = mouse_x >= state.copy_btn_rect.left
                        && mouse_x <= state.copy_btn_rect.right
                        && mouse_y >= state.copy_btn_rect.top
                        && mouse_y <= state.copy_btn_rect.bottom;

                    if state.hover_copy_btn != is_hover {
                        state.hover_copy_btn = is_hover;
                        drop(state);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                if !state_ptr.is_null() {
                    let mouse_x = (lparam.0 & 0xFFFF) as i16 as i32;
                    let mouse_y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;

                    let mut state = (*state_ptr).lock().unwrap();
                    let clicked_copy = mouse_x >= state.copy_btn_rect.left
                        && mouse_x <= state.copy_btn_rect.right
                        && mouse_y >= state.copy_btn_rect.top
                        && mouse_y <= state.copy_btn_rect.bottom;

                    if clicked_copy {
                        // 复制当前文本框内的最新实时内容（支持用户修改后复制）
                        if let Some(edit_hwnd) = state.edit_hwnd {
                            let len = windows::Win32::UI::WindowsAndMessaging::GetWindowTextLengthW(edit_hwnd);
                            let text_to_copy = if len > 0 {
                                let mut buf: Vec<u16> = vec![0; (len + 1) as usize];
                                windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(edit_hwnd, &mut buf);
                                String::from_utf16_lossy(&buf[..len as usize])
                            } else {
                                state.text.clone()
                            };

                            let _ = WindowsClipboard::copy_text(&text_to_copy);
                            state.copied_success = true;
                            let _ = SetTimer(hwnd, TIMER_COPY_RESET, COPY_BTN_RESET_MS, None);
                            drop(state);
                            let _ = InvalidateRect(hwnd, None, false);
                            return LRESULT(0);
                        }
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
                if !state_ptr.is_null() {
                    let state = (*state_ptr).lock().unwrap();
                    let _ = DeleteObject(state.font_bold);
                    let _ = DeleteObject(state.font_normal);
                    let _ = DeleteObject(state.font_edit);
                    let _ = DeleteObject(state.bg_brush_left);
                    let _ = DeleteObject(state.bg_brush_right);
                    let _ = DeleteObject(state.border_pen);
                    drop(state);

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
