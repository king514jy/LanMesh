use anyhow::Result;
use std::sync::{Arc, Mutex};
use tracing::{error, info, warn};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CombineRgn, CreateCompatibleDC, CreateDIBSection, CreateFontW,
    CreateRectRgn, CreateRoundRectRgn, DeleteDC, DeleteObject, DrawTextW, EndPaint, GetStockObject,
    InvalidateRect, SelectObject, SetBkColor, SetBkMode, SetDIBitsToDevice, SetTextColor,
    SetWindowRgn, UpdateWindow, BACKGROUND_MODE, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, DT_CALCRECT, DT_NOPREFIX, HDC, HRGN, PAINTSTRUCT, RGN_DIFF, RGN_OR, WHITE_BRUSH,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::{
    GetSaveFileNameW, OFN_EXPLORER, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetMessageW, GetParent, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, KillTimer,
    LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW, SendMessageW, SetCursor,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
    ES_AUTOVSCROLL, ES_MULTILINE, ES_WANTRETURN, GWLP_USERDATA, GWLP_WNDPROC, HMENU, IDC_ARROW, IDC_CROSS,
    IDC_HAND, IDC_IBEAM, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE,
    MA_ACTIVATE, MSG, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_CHAR, WM_COMMAND, WM_CTLCOLOREDIT, WM_DESTROY, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN, WM_SETFONT,
    WM_SETTEXT, WM_TIMER, WNDCLASSW, WNDPROC, WS_CHILD, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

const VK_BACK: i32 = 0x08;
const VK_ESCAPE: i32 = 0x1B;
const VK_RETURN: i32 = 0x0D;
const VK_CONTROL: i32 = 0x11;
const VK_C: i32 = 0x43;
const VK_Z: i32 = 0x5A;
const VK_DELETE: i32 = 0x2E;
const VK_SPACE: i32 = 0x20;
const EM_SETSEL: u32 = 0x00B1;
const WM_UPDATE_OCR_STATUS: u32 = windows::Win32::UI::WindowsAndMessaging::WM_USER + 201;

const TIMER_RECORD_COUNTDOWN: usize = 1001;
const TIMER_RECORD_PULSE: usize = 1002;

use crate::core::annotation::{AnnotationManager, AnnotationTool, Shape};
use crate::core::editor::{AnnotationEditor, ShapeAction, ShapeHandle};
use crate::core::geometry::{Point, Rect, ResizeHandle};
use crate::core::loupe::Loupe;
use crate::core::recorder::{ActiveRecorder, RecordConfig};
use crate::core::renderer::SoftwareRenderer;
use crate::core::selection::SelectionState;
use crate::core::toolbar::{
    PropertyBar, PropertyBarAction, PropertyBarButton, RecordBarAction, RecordBarButton,
    RecordToolbar, Toolbar, ToolbarAction, ToolbarButton,
};
use crate::pal::traits::{Color, PlatformCapturer, PlatformClipboardDriver, ScreenBuffer};
use crate::pal::windows::capturer::WindowsCapturer;
use crate::pal::windows::clipboard::WindowsClipboard;
use crate::pal::windows::ocr_result::WindowsOcrResultWindow;
use crate::pal::windows::preview_window::WindowsRecordPreviewWindow;
use crate::pal::windows::translate_twin_window::WindowsTranslateTwinWindow;
use crate::pal::windows::pin::WindowsPinnedWindow;
use crate::pal::windows::toast::WindowsToast;
use crate::pal::windows::window_spy::WindowsWindowSpy;

pub struct OverlayContext {
    pub raw_screen: ScreenBuffer,
    pub render_buffer: Vec<u8>,
    pub state: SelectionState,
    pub annotations: AnnotationManager,
    pub toolbar_container: Rect,
    pub toolbar_buttons: Vec<ToolbarButton>,
    pub hover_action: Option<ToolbarAction>,
    pub property_container: Rect,
    pub property_buttons: Vec<PropertyBarButton>,
    pub hover_property_action: Option<PropertyBarAction>,
    pub cursor_point: Point,
    pub is_dragging: bool,
    pub drag_start: Point,
    pub active_handle: Option<ResizeHandle>,
    pub move_rect_start: Rect,
    pub current_pen_points: Vec<Point>,
    pub window_rects: Vec<Rect>,
    pub hover_window_rect: Option<Rect>,
    pub copied_color: Option<(String, Color)>,
    pub text_edit_hwnd: Option<HWND>,
    pub text_edit_pos: Point,
    pub text_edit_size: (i32, i32),
    pub editor: AnnotationEditor,
    pub is_ocr_loading: bool,
    pub ocr_loading_text: &'static str,
    // 录屏扩展状态
    pub record_mic: bool,
    pub record_speaker: bool,
    pub record_is_gif: bool,
    pub record_bar_container: Rect,
    pub record_bar_buttons: Vec<RecordBarButton>,
    pub hover_record_action: Option<RecordBarAction>,
    pub active_recorder: Option<ActiveRecorder>,
    pub record_tick: u64,
}

impl OverlayContext {
    /// 若当前有正在输入的文本框，提交其输入内容并销毁编辑框
    pub fn commit_active_text(&mut self) {
        if let Some(edit_hwnd) = self.text_edit_hwnd.take() {
            self.text_edit_size = (0, 0);
            unsafe {
                let len = GetWindowTextLengthW(edit_hwnd);
                if len > 0 {
                    let mut buf: Vec<u16> = vec![0; (len + 1) as usize];
                    GetWindowTextW(edit_hwnd, &mut buf);
                    let text = String::from_utf16_lossy(&buf[..len as usize]);
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        let font_size = match self.annotations.current_width {
                            0..=3 => 16,
                            4..=6 => 24,
                            _ => 34,
                        };
                        self.annotations.commit_shape(Shape::Text {
                            position: self.text_edit_pos,
                            text: text.to_string(),
                            color: self.annotations.current_color,
                            font_size,
                        });
                    }
                }
                let _ = DestroyWindow(edit_hwnd);
            }
        }
    }

    /// 合成最终导出的完整画面（底图 + 用户绘制的所有标注图形，不包含选区蓝绿外框、手柄与工具条）
    pub fn compose_final_buffer(&self) -> ScreenBuffer {
        let mut final_buf = self.raw_screen.clone();
        let w = final_buf.width;
        let h = final_buf.height;

        for shape in &self.annotations.shapes {
            match shape {
                Shape::Rect { rect, color, line_width, fill } => {
                    if *fill {
                        SoftwareRenderer::draw_filled_rect(&mut final_buf.data, w, h, *rect, *color);
                    } else {
                        SoftwareRenderer::draw_rect_outline(&mut final_buf.data, w, h, *rect, *color, *line_width);
                    }
                }
                Shape::Ellipse { rect, color, line_width, fill } => {
                    if *fill {
                        SoftwareRenderer::draw_filled_ellipse(&mut final_buf.data, w, h, *rect, *color);
                    } else {
                        SoftwareRenderer::draw_ellipse_outline(&mut final_buf.data, w, h, *rect, *color, *line_width);
                    }
                }
                Shape::Arrow { start, end, color, line_width } => {
                    SoftwareRenderer::draw_arrow(&mut final_buf.data, w, h, *start, *end, *color, *line_width);
                }
                Shape::Pen { points, color, line_width } => {
                    for window in points.windows(2) {
                        SoftwareRenderer::draw_line(&mut final_buf.data, w, h, window[0], window[1], *color, *line_width);
                    }
                }
                Shape::Mosaic { rect, block_size } => {
                    SoftwareRenderer::draw_mosaic(&mut final_buf.data, w, h, *rect, *block_size);
                }
                Shape::Text { position, text, color, font_size } => {
                    unsafe {
                        WindowsOverlay::draw_text_on_buffer(
                            &mut final_buf.data,
                            w,
                            h,
                            *position,
                            text,
                            *color,
                            *font_size,
                        );
                    }
                }
            }
        }

        final_buf
    }
}

static mut PREV_EDIT_PROC: WNDPROC = None;

unsafe extern "system" fn edit_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE as usize {
                if let Ok(parent) = GetParent(hwnd) {
                    let _ = PostMessageW(parent, WM_KEYDOWN, wparam, lparam);
                }
                return LRESULT(0);
            }
        }
        WM_KEYUP | WM_CHAR => {
            if let Ok(parent) = GetParent(hwnd) {
                let _ = PostMessageW(parent, WM_COMMAND, WPARAM(0x0300 << 16 | 1001), LPARAM(hwnd.0 as _));
            }
        }
        _ => {}
    }
    let prev_raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
    let prev_proc: WNDPROC = if prev_raw != 0 {
        std::mem::transmute(prev_raw)
    } else {
        PREV_EDIT_PROC
    };
    if prev_proc.is_some() {
        CallWindowProcW(prev_proc, hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

pub struct WindowsOverlay;

impl WindowsOverlay {
    /// 在 32 位 BGRA 缓冲区上使用 Windows 原生 ClearType 微软雅黑绘制高清晰文本（支持多行换行）
    pub unsafe fn draw_text_on_buffer(
        target: &mut [u8],
        width: u32,
        height: u32,
        pos: Point,
        text: &str,
        color: Color,
        font_size: u32,
    ) {
        if text.is_empty() || width == 0 || height == 0 {
            return;
        }

        let mut wide_text: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let text_len = wide_text.len().saturating_sub(1);

        let mem_dc = CreateCompatibleDC(None);
        if mem_dc.0.is_null() {
            return;
        }

        let actual_font_size = match font_size {
            0..=16 => 16,
            17..=26 => 24,
            _ => 34,
        };

        let hfont = CreateFontW(
            -(actual_font_size as i32),
            0,
            0,
            0,
            700,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            w!("Microsoft YaHei"),
        );
        let old_font = SelectObject(mem_dc, hfont);

        let mut calc_rect = RECT {
            left: 0,
            top: 0,
            right: (width as i32 - pos.x).max(10),
            bottom: (height as i32 - pos.y).max(10),
        };

        let _ = DrawTextW(
            mem_dc,
            &mut wide_text[..text_len],
            &mut calc_rect,
            DT_CALCRECT | DT_NOPREFIX,
        );

        let rw = (calc_rect.right - calc_rect.left).max(1);
        let rh = (calc_rect.bottom - calc_rect.top).max(1);

        if pos.x >= width as i32 || pos.y >= height as i32 || pos.x + rw <= 0 || pos.y + rh <= 0 {
            SelectObject(mem_dc, old_font);
            let _ = DeleteObject(hfont);
            let _ = DeleteDC(mem_dc);
            return;
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: rw,
                biHeight: -rh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut p_bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbm = match CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut p_bits, None, 0) {
            Ok(h) if !h.is_invalid() && !p_bits.is_null() => h,
            _ => {
                SelectObject(mem_dc, old_font);
                let _ = DeleteObject(hfont);
                let _ = DeleteDC(mem_dc);
                return;
            }
        };

        let old_bm = SelectObject(mem_dc, hbm);

        let dib_slice = std::slice::from_raw_parts_mut(p_bits as *mut u8, (rw * rh * 4) as usize);
        let stride = width as usize;

        for dy in 0..rh {
            let ty = pos.y + dy;
            if ty < 0 || ty >= height as i32 {
                continue;
            }
            for dx in 0..rw {
                let tx = pos.x + dx;
                if tx < 0 || tx >= width as i32 {
                    continue;
                }
                let target_offset = ((ty as usize) * stride + (tx as usize)) * 4;
                let dib_offset = ((dy as usize) * (rw as usize) + (dx as usize)) * 4;
                dib_slice[dib_offset..dib_offset + 4].copy_from_slice(&target[target_offset..target_offset + 4]);
            }
        }

        let _ = SetBkMode(mem_dc, BACKGROUND_MODE(1));
        let text_color_ref = (color.r as u32) | ((color.g as u32) << 8) | ((color.b as u32) << 16);
        let _ = SetTextColor(mem_dc, COLORREF(text_color_ref));

        let mut draw_rect = RECT {
            left: 0,
            top: 0,
            right: rw,
            bottom: rh,
        };
        let _ = DrawTextW(
            mem_dc,
            &mut wide_text[..text_len],
            &mut draw_rect,
            DT_NOPREFIX,
        );

        for dy in 0..rh {
            let ty = pos.y + dy;
            if ty < 0 || ty >= height as i32 {
                continue;
            }
            for dx in 0..rw {
                let tx = pos.x + dx;
                if tx < 0 || tx >= width as i32 {
                    continue;
                }
                let target_offset = ((ty as usize) * stride + (tx as usize)) * 4;
                let dib_offset = ((dy as usize) * (rw as usize) + (dx as usize)) * 4;
                target[target_offset..target_offset + 3].copy_from_slice(&dib_slice[dib_offset..dib_offset + 3]);
                target[target_offset + 3] = 255;
            }
        }

        SelectObject(mem_dc, old_font);
        let _ = DeleteObject(hfont);
        SelectObject(mem_dc, old_bm);
        let _ = DeleteObject(hbm);
        let _ = DeleteDC(mem_dc);
    }

    /// 测量指定字号文本的实际渲染像素边界（用于文本框自适应撑开宽度，空文本返回 1 个字的初始尺寸）
    pub unsafe fn measure_text_size(text: &str, font_size: u32) -> (i32, i32) {
        let actual_font_size = match font_size {
            0..=16 => 16,
            17..=26 => 24,
            _ => 34,
        };
        let hfont = CreateFontW(
            -(actual_font_size as i32),
            0,
            0,
            0,
            700,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            windows::core::w!("Microsoft YaHei"),
        );
        let mem_dc = CreateCompatibleDC(None);
        let old_font = SelectObject(mem_dc, hfont);

        let sample_text = if text.is_empty() { "测" } else { text };
        let mut wide_text: Vec<u16> = sample_text.encode_utf16().chain(std::iter::once(0)).collect();
        let text_len = wide_text.len().saturating_sub(1);

        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 2000,
            bottom: 2000,
        };
        let _ = DrawTextW(
            mem_dc,
            &mut wide_text[..text_len],
            &mut rect,
            DT_CALCRECT | DT_NOPREFIX,
        );

        SelectObject(mem_dc, old_font);
        let _ = DeleteObject(hfont);
        let _ = DeleteDC(mem_dc);

        let measured_w = (rect.right - rect.left).max(actual_font_size as i32);
        let measured_h = (rect.bottom - rect.top).max(actual_font_size as i32);

        // 预留足够光标插入符与边缘缓冲空间
        (measured_w + 14, measured_h + 6)
    }

    /// 根据当前活动文本编辑框的输入内容动态重新计算尺寸并撑开虚线框
    pub unsafe fn update_text_edit_size(hwnd: HWND, ctx_ptr: *mut Mutex<OverlayContext>) {
        if ctx_ptr.is_null() {
            return;
        }
        let (edit_hwnd, pos, font_size) = {
            if let Ok(ctx) = (*ctx_ptr).try_lock() {
                if let Some(h) = ctx.text_edit_hwnd {
                    let fs = match ctx.annotations.current_width {
                        0..=3 => 16,
                        4..=6 => 24,
                        _ => 34,
                    };
                    (h, ctx.text_edit_pos, fs)
                } else {
                    return;
                }
            } else {
                return;
            }
        };

        let len = GetWindowTextLengthW(edit_hwnd);
        let text = if len > 0 {
            let mut buf: Vec<u16> = vec![0; (len + 1) as usize];
            GetWindowTextW(edit_hwnd, &mut buf);
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        };

        let (calc_w, calc_h) = Self::measure_text_size(&text, font_size);

        let (new_w, new_h) = {
            if let Ok(mut ctx) = (*ctx_ptr).try_lock() {
                let max_w = if let Some(rect) = ctx.state.current_rect() {
                    (rect.right() - pos.x - 4).max(50)
                } else {
                    (ctx.raw_screen.width as i32 - pos.x - 4).max(50)
                };
                let final_w = calc_w.min(max_w);
                let final_h = calc_h;
                ctx.text_edit_size = (final_w, final_h);
                (final_w, final_h)
            } else {
                return;
            }
        };

        let _ = SetWindowPos(
            edit_hwnd,
            HWND(0 as _),
            pos.x,
            pos.y,
            new_w,
            new_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );

        let _ = InvalidateRect(hwnd, None, false);
    }

    pub fn start_session() -> Result<()> {
        unsafe {
            // 启用 PerMonitorV2 高 DPI 绝对感知
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

            // 1. 瞬间截取所有显示器画面作为底图
            info!("Capturing screens for instant freeze...");
            let screen = WindowsCapturer::capture_all_screens()?;
            info!(
                "Screen captured: {}x{} at ({}, {})",
                screen.width, screen.height, screen.x_offset, screen.y_offset
            );

            // 预先枚举当前桌面所有顶层可见窗口真实边界，用于微信同款智能窗口嗅探
            let mut window_rects = WindowsWindowSpy::enumerate_desktop_windows(screen.x_offset, screen.y_offset);
            // 兜底追加整块虚拟屏幕/桌面全屏，确保在桌面壁纸上移动时光标也能选中全屏
            window_rects.push(Rect::new(0, 0, screen.width as i32, screen.height as i32));

            let mut pt = windows::Win32::Foundation::POINT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
            let local_cursor = Point::new(pt.x - screen.x_offset, pt.y - screen.y_offset);
            let initial_hover = window_rects.iter().find(|r| r.contains_point(local_cursor)).copied();

            let _buffer_size = (screen.width * screen.height * 4) as usize;
            let render_buffer = screen.data.clone();

            let context = Arc::new(Mutex::new(OverlayContext {
                raw_screen: screen.clone(),
                render_buffer,
                state: SelectionState::Idle,
                annotations: AnnotationManager::new(),
                toolbar_container: Rect::default(),
                toolbar_buttons: Vec::new(),
                hover_action: None,
                property_container: Rect::default(),
                property_buttons: Vec::new(),
                hover_property_action: None,
                cursor_point: local_cursor,
                is_dragging: false,
                drag_start: Point::new(0, 0),
                active_handle: None,
                move_rect_start: Rect::default(),
                current_pen_points: Vec::new(),
                window_rects,
                hover_window_rect: initial_hover,
                copied_color: None,
                text_edit_hwnd: None,
                text_edit_pos: Point::new(0, 0),
                text_edit_size: (0, 0),
                editor: AnnotationEditor::new(),
                is_ocr_loading: false,
                ocr_loading_text: "正在提取文字...",
                record_mic: false,
                record_speaker: false,
                record_is_gif: false,
                record_bar_container: Rect::default(),
                record_bar_buttons: Vec::new(),
                hover_record_action: None,
                active_recorder: None,
                record_tick: 0,
            }));

            let class_name = w!("LanMesh_Native_Screenshot_Overlay");
            let wnd_class = WNDCLASSW {
                lpfnWndProc: Some(Self::wnd_proc),
                lpszClassName: class_name,
                hCursor: LoadCursorW(None, IDC_CROSS)?,
                ..Default::default()
            };

            let _ = RegisterClassW(&wnd_class);

            let context_ptr = Arc::into_raw(context.clone()) as *mut _;

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class_name,
                w!("LanMesh Screenshot Overlay"),
                WS_POPUP | WS_VISIBLE | WS_CLIPCHILDREN,
                screen.x_offset,
                screen.y_offset,
                screen.width as i32,
                screen.height as i32,
                None,
                None,
                None,
                Some(context_ptr),
            )?;

            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);

            // 消息泵
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let copied_info = {
                let ctx = context.lock().unwrap();
                ctx.copied_color.clone()
            };

            info!("Screenshot overlay session ended.");

            // 若在截图期间通过快捷键复制了颜色，在屏幕正中央弹出乳白色圆角微阴影提示，2秒后自动消失
            if let Some((text, color)) = copied_info {
                let _ = WindowsToast::show(&text, color);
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
        let ctx_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Mutex<OverlayContext>;

        match msg {
            windows::Win32::UI::WindowsAndMessaging::WM_CREATE => {
                let create_struct = lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW;
                if !create_struct.is_null() {
                    let lp_param = (*create_struct).lpCreateParams;
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp_param as isize);
                }
                LRESULT(0)
            }
            WM_MOUSEACTIVATE => {
                LRESULT(MA_ACTIVATE as isize)
            }
            WM_UPDATE_OCR_STATUS => {
                if !ctx_ptr.is_null() {
                    if let Ok(mut ctx) = (*ctx_ptr).lock() {
                        if wparam.0 == 1 {
                            ctx.ocr_loading_text = "正在识别文字...";
                        } else if wparam.0 == 2 {
                            ctx.ocr_loading_text = "正在调用 AI 翻译...";
                        }
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                    let _ = UpdateWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_PAINT => {
                if !ctx_ptr.is_null() {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &mut ps);
                    let mut ctx = (*ctx_ptr).lock().unwrap();

                    let OverlayContext {
                        ref raw_screen,
                        ref mut render_buffer,
                        ref state,
                        ref annotations,
                        ref mut toolbar_container,
                        ref mut toolbar_buttons,
                        hover_action,
                        ref mut property_container,
                        ref mut property_buttons,
                        hover_property_action,
                        ref mut record_bar_container,
                        ref mut record_bar_buttons,
                        hover_record_action,
                        record_mic,
                        record_speaker,
                        record_is_gif,
                        record_tick,
                        cursor_point,
                        hover_window_rect,
                        text_edit_hwnd,
                        text_edit_pos,
                        text_edit_size,
                        ref editor,
                        is_ocr_loading,
                        ocr_loading_text,
                        ..
                    } = *ctx;

                    // 1. 拷贝原始捕获位图
                    render_buffer.copy_from_slice(&raw_screen.data);

                    let w = raw_screen.width;
                    let h = raw_screen.height;
                    let current_rect = state.current_rect();
                    let effective_mask_rect = if *state == SelectionState::Idle {
                        hover_window_rect
                    } else {
                        current_rect
                    };

                    // 2. 覆盖半透明黑蒙版（镂空选区或悬浮嗅探窗口）
                    SoftwareRenderer::render_dimmed_mask(render_buffer, w, h, effective_mask_rect);

                    // 若处于未选区的 Idle 状态，且命中了悬浮窗口，绘制高亮窗口边框
                    if *state == SelectionState::Idle {
                        if let Some(hover_rect) = hover_window_rect {
                            SoftwareRenderer::draw_hover_window_border(render_buffer, w, h, hover_rect);
                        }
                    }

                    // 3. 渲染历史标注 Shapes
                    for shape in &annotations.shapes {
                        match shape {
                            Shape::Rect { rect, color, line_width, fill } => {
                                if *fill {
                                    SoftwareRenderer::draw_filled_rect(render_buffer, w, h, *rect, *color);
                                } else {
                                    SoftwareRenderer::draw_rect_outline(render_buffer, w, h, *rect, *color, *line_width);
                                }
                            }
                            Shape::Ellipse { rect, color, line_width, fill } => {
                                if *fill {
                                    SoftwareRenderer::draw_filled_ellipse(render_buffer, w, h, *rect, *color);
                                } else {
                                    SoftwareRenderer::draw_ellipse_outline(render_buffer, w, h, *rect, *color, *line_width);
                                }
                            }
                            Shape::Arrow { start, end, color, line_width } => {
                                SoftwareRenderer::draw_arrow(render_buffer, w, h, *start, *end, *color, *line_width);
                            }
                            Shape::Pen { points, color, line_width } => {
                                for window in points.windows(2) {
                                    SoftwareRenderer::draw_line(render_buffer, w, h, window[0], window[1], *color, *line_width);
                                }
                            }
                            Shape::Mosaic { rect, block_size } => {
                                SoftwareRenderer::draw_mosaic(render_buffer, w, h, *rect, *block_size);
                            }
                            Shape::Text { position, text, color, font_size } => {
                                Self::draw_text_on_buffer(
                                    render_buffer,
                                    w,
                                    h,
                                    *position,
                                    text,
                                    *color,
                                    *font_size,
                                );
                            }
                        }
                    }

                    // 4. 渲染当前预览标注（若处于正在标注拖拽中）
                    if let Some(ref preview) = annotations.preview_shape {
                        match preview {
                            Shape::Rect { rect, color, line_width, fill } => {
                                if *fill {
                                    SoftwareRenderer::draw_filled_rect(render_buffer, w, h, *rect, *color);
                                } else {
                                    SoftwareRenderer::draw_rect_outline(render_buffer, w, h, *rect, *color, *line_width);
                                }
                            }
                            Shape::Ellipse { rect, color, line_width, fill } => {
                                if *fill {
                                    SoftwareRenderer::draw_filled_ellipse(render_buffer, w, h, *rect, *color);
                                } else {
                                    SoftwareRenderer::draw_ellipse_outline(render_buffer, w, h, *rect, *color, *line_width);
                                }
                            }
                            Shape::Arrow { start, end, color, line_width } => {
                                SoftwareRenderer::draw_arrow(render_buffer, w, h, *start, *end, *color, *line_width);
                            }
                            Shape::Pen { points, color, line_width } => {
                                for window in points.windows(2) {
                                    SoftwareRenderer::draw_line(render_buffer, w, h, window[0], window[1], *color, *line_width);
                                }
                            }
                            Shape::Mosaic { rect, block_size } => {
                                SoftwareRenderer::draw_mosaic(render_buffer, w, h, *rect, *block_size);
                            }
                            Shape::Text { position, text, color, font_size } => {
                                Self::draw_text_on_buffer(
                                    render_buffer,
                                    w,
                                    h,
                                    *position,
                                    text,
                                    *color,
                                    *font_size,
                                );
                            }
                        }
                    }

                    // 4.5 若有图元被选中，绘制微信同款选中虚线外框与拉伸控制手柄
                    if let Some(idx) = editor.selected_index {
                        if let Some(selected_shape) = annotations.shapes.get(idx) {
                            SoftwareRenderer::draw_shape_adorners(
                                render_buffer,
                                w,
                                h,
                                selected_shape,
                                |t, fs| Self::measure_text_size(t, fs),
                            );
                        }
                    }

                    // 5. 若选区已建立，绘制高亮边框、8 点拉伸控制手柄、以及工具栏
                    if let Some(rect) = current_rect {
                        if !matches!(*state, SelectionState::Recording { .. } | SelectionState::RecordCountdown { .. }) {
                            SoftwareRenderer::draw_selection_border(render_buffer, w, h, rect);
                        }

                        match *state {
                            SelectionState::RecordStandby { rect } => {
                                *toolbar_container = Rect::default();
                                toolbar_buttons.clear();
                                *property_container = Rect::default();
                                property_buttons.clear();

                                SoftwareRenderer::draw_handles(render_buffer, w, h, rect);

                                let (container, buttons) = RecordToolbar::layout_standby_bar(
                                    rect,
                                    w as i32,
                                    h as i32,
                                    record_mic,
                                    record_speaker,
                                    record_is_gif,
                                );
                                *record_bar_container = container;
                                *record_bar_buttons = buttons.clone();

                                SoftwareRenderer::render_record_standby_bar(
                                    render_buffer,
                                    w,
                                    h,
                                    container,
                                    &buttons,
                                    hover_record_action,
                                );
                            }
                            SelectionState::RecordCountdown { rect, .. } => {
                                *toolbar_container = Rect::default();
                                toolbar_buttons.clear();
                                *property_container = Rect::default();
                                property_buttons.clear();

                                SoftwareRenderer::draw_recording_border(render_buffer, w, h, rect, true);
                                SoftwareRenderer::render_countdown(render_buffer, w, h, rect);

                                let (container, buttons, timer_rect) = RecordToolbar::layout_recording_hud(
                                    rect,
                                    w as i32,
                                    h as i32,
                                    false,
                                );
                                *record_bar_container = container;
                                *record_bar_buttons = buttons.clone();

                                SoftwareRenderer::render_recording_hud(
                                    render_buffer,
                                    w,
                                    h,
                                    container,
                                    &buttons,
                                    timer_rect,
                                    hover_record_action,
                                );
                            }
                            SelectionState::Recording { rect, is_paused, .. } => {
                                *toolbar_container = Rect::default();
                                toolbar_buttons.clear();
                                *property_container = Rect::default();
                                property_buttons.clear();

                                let is_flash_on = (record_tick % 4) < 2;
                                SoftwareRenderer::draw_recording_border(render_buffer, w, h, rect, is_flash_on);

                                let (container, buttons, timer_rect) = RecordToolbar::layout_recording_hud(
                                    rect,
                                    w as i32,
                                    h as i32,
                                    is_paused,
                                );
                                *record_bar_container = container;
                                *record_bar_buttons = buttons.clone();

                                SoftwareRenderer::render_recording_hud(
                                    render_buffer,
                                    w,
                                    h,
                                    container,
                                    &buttons,
                                    timer_rect,
                                    hover_record_action,
                                );
                            }
                            SelectionState::Selecting { .. } => {
                                *record_bar_container = Rect::default();
                                record_bar_buttons.clear();
                            }
                            _ => {
                                *record_bar_container = Rect::default();
                                record_bar_buttons.clear();

                                SoftwareRenderer::draw_handles(render_buffer, w, h, rect);

                                // 布局并绘制浮动工具条
                                let has_undo = annotations.can_undo();
                                let (container, buttons) = Toolbar::layout_toolbar(rect, w as i32, h as i32, has_undo);
                                *toolbar_container = container;
                                *toolbar_buttons = buttons.clone();

                                SoftwareRenderer::render_toolbar(
                                    render_buffer,
                                    w,
                                    h,
                                    container,
                                    &buttons,
                                    annotations.active_tool,
                                    hover_action,
                                );

                                // 如果激活了矩形、圆形、画笔或箭头工具，联动渲染笔触与颜色属性副工具条
                                if PropertyBar::should_show(annotations.active_tool) {
                                    let (prop_container, prop_buttons) = PropertyBar::layout_property_bar(
                                        container,
                                        w as i32,
                                        h as i32,
                                        annotations.active_tool,
                                    );
                                    *property_container = prop_container;
                                    *property_buttons = prop_buttons.clone();

                                    SoftwareRenderer::render_property_bar(
                                        render_buffer,
                                        w,
                                        h,
                                        prop_container,
                                        &prop_buttons,
                                        annotations.current_width,
                                        annotations.fill_mode,
                                        annotations.current_color,
                                        hover_property_action,
                                    );
                                } else {
                                    *property_container = Rect::default();
                                    property_buttons.clear();
                                }
                            }
                        }
                    } else {
                        *property_container = Rect::default();
                        property_buttons.clear();
                    }

                    let mut loupe_info = None;
                    if *state == SelectionState::Idle {
                        let loupe_rect = Loupe::calculate_loupe_rect(
                            cursor_point,
                            w as i32,
                            h as i32,
                            Loupe::CARD_WIDTH,
                            Loupe::CARD_HEIGHT,
                        );
                        let (center_c, hex) = Loupe::sample_center_color(raw_screen, cursor_point);
                        loupe_info = Some((loupe_rect, cursor_point, center_c, hex));
                        SoftwareRenderer::render_loupe(render_buffer, w, h, loupe_rect, cursor_point, raw_screen);
                    }

                    // 5.5 若当前存在活动的文本编辑框，在其外围绘制自适应虚线矩形边框（4px 虚线 + 3px 空隙）
                    if text_edit_hwnd.is_some() && text_edit_size.0 > 0 && text_edit_size.1 > 0 {
                        let pos = text_edit_pos;
                        let (ew, eh) = text_edit_size;
                        let dashed_rect = Rect::new(pos.x - 3, pos.y - 2, ew + 6, eh + 4);
                        SoftwareRenderer::draw_dashed_rect(
                            render_buffer,
                            w,
                            h,
                            dashed_rect,
                            annotations.current_color,
                            4,
                            3,
                        );
                    }

                    // 6. 将离屏合成的 32 位位图一帧直接呈现至窗口设备上下文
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
                        render_buffer.as_ptr() as *const _,
                        &bmi,
                        DIB_RGB_COLORS,
                    );

                    // 7. 在离屏位图输出后，绘制高清晰平滑文本卡片信息（坐标、颜色值与复制快捷键提示）
                    if let Some((rect, pt, color, hex)) = loupe_info {
                        Self::draw_loupe_text(hdc, rect, pt, color, &hex);
                    }

                    // 7.5 若正处于文字识别或翻译状态，在选区居中绘制微信同款加载浮层
                    if is_ocr_loading {
                        if let Some(rect) = current_rect {
                            Self::draw_ocr_loading_overlay(hdc, rect, ocr_loading_text);
                        }
                    }

                    // 7.6 绘制录屏状态下的 GDI 锐利文本与倒计时
                    match *state {
                        SelectionState::RecordStandby { .. } => {
                            Self::draw_record_standby_text(hdc, &record_bar_buttons);
                        }
                        SelectionState::RecordCountdown { rect, seconds_left } => {
                            Self::draw_countdown_text(hdc, rect, seconds_left);
                        }
                        SelectionState::Recording { is_paused, start_instant, .. } => {
                            let elapsed = if is_paused {
                                "已暂停".to_string()
                            } else {
                                let secs = start_instant.elapsed().as_secs();
                                format!("{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
                            };
                            let timer_rect = Rect::new(record_bar_container.x + RecordToolbar::PADDING, record_bar_container.y + RecordToolbar::PADDING, 80, RecordToolbar::BUTTON_HEIGHT);
                            Self::draw_recording_hud_text(hdc, &record_bar_buttons, timer_rect, &elapsed);
                        }
                        _ => {}
                    }

                    // 8. 若鼠标悬停在工具栏或属性栏按钮上，绘制微信同款功能气泡提示（Tooltip）
                    let mut active_tooltip: Option<(&str, Rect)> = None;
                    if let Some(hover_act) = hover_action {
                        if let Some(btn) = toolbar_buttons.iter().find(|b| b.id == hover_act) {
                            active_tooltip = Some((btn.tooltip, btn.rect));
                        }
                    } else if let Some(hover_prop) = hover_property_action {
                        if let Some(btn) = property_buttons.iter().find(|b| b.id == hover_prop) {
                            active_tooltip = Some((btn.tooltip, btn.rect));
                        }
                    } else if let Some(hover_rec) = hover_record_action {
                        if let Some(btn) = record_bar_buttons.iter().find(|b| b.id == hover_rec) {
                            active_tooltip = Some((btn.tooltip, btn.rect));
                        }
                    }

                    if let Some((tip_text, btn_rect)) = active_tooltip {
                        Self::draw_button_tooltip(hdc, tip_text, btn_rect, w as i32, h as i32);
                    }

                    let _ = EndPaint(hwnd, &ps);
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if !ctx_ptr.is_null() {
                    let mut ctx = (*ctx_ptr).lock().unwrap();
                    let x = (lparam.0 & 0xffff) as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
                    let cursor = Point::new(x, y);

                    // 若正处于 OCR 识别中，屏蔽后续任何点击操作
                    if ctx.is_ocr_loading {
                        return LRESULT(0);
                    }
                    ctx.cursor_point = cursor;

                    // 录屏态与倒计时态下，鼠标光标由桌面应用主导；仅在悬浮 HUD 按钮上显示手形指针，在边框上显示常规指针，严禁显示移动指针 IDC_SIZEALL！
                    if matches!(ctx.state, SelectionState::Recording { .. } | SelectionState::RecordCountdown { .. }) {
                        let prev_rec_hover = ctx.hover_record_action;
                        ctx.hover_record_action = RecordToolbar::hit_test(&ctx.record_bar_buttons, cursor);
                        let hover_changed = ctx.hover_record_action != prev_rec_hover;

                        let cursor_icon = if ctx.hover_record_action.is_some() {
                            IDC_HAND
                        } else {
                            IDC_ARROW
                        };
                        let _ = SetCursor(LoadCursorW(None, cursor_icon).unwrap_or_default());

                        if hover_changed {
                            drop(ctx);
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                        return LRESULT(0);
                    }

                    let prev_hover = ctx.hover_action;
                    let prev_prop_hover = ctx.hover_property_action;
                    let prev_rec_hover = ctx.hover_record_action;

                    // 检测工具条 Hover
                    ctx.hover_action = Toolbar::hit_test(&ctx.toolbar_buttons, cursor);
                    ctx.hover_property_action = PropertyBar::hit_test(&ctx.property_buttons, cursor);
                    ctx.hover_record_action = RecordToolbar::hit_test(&ctx.record_bar_buttons, cursor);

                    let hover_changed = ctx.hover_action != prev_hover
                        || ctx.hover_property_action != prev_prop_hover
                        || ctx.hover_record_action != prev_rec_hover;

                    // 动态更新鼠标光标图案
                    let mut cursor_icon = IDC_CROSS;
                    if ctx.hover_action.is_some() || ctx.hover_property_action.is_some() || ctx.hover_record_action.is_some() {
                        cursor_icon = IDC_HAND;
                    } else if let Some(rect) = ctx.state.current_rect() {
                        if !matches!(ctx.state, SelectionState::Selecting { .. }) {
                            if let Some(handle) = rect.hit_test_handle(cursor, 10) {
                                cursor_icon = match handle {
                                    ResizeHandle::TopLeft | ResizeHandle::BottomRight => IDC_SIZENWSE,
                                    ResizeHandle::TopRight | ResizeHandle::BottomLeft => IDC_SIZENESW,
                                    ResizeHandle::Top | ResizeHandle::Bottom => IDC_SIZENS,
                                    ResizeHandle::Left | ResizeHandle::Right => IDC_SIZEWE,
                                };
                            } else if rect.contains_point(cursor) {
                                // 优先检测当前选中图元的手柄或身体
                                let shape_handle = if ctx.editor.is_selected() {
                                    ctx.editor.hit_test_handle(
                                        &ctx.annotations.shapes,
                                        cursor,
                                        8,
                                        |t, fs| Self::measure_text_size(t, fs),
                                    )
                                } else {
                                    None
                                };

                                if let Some(h) = shape_handle {
                                    cursor_icon = match h {
                                        ShapeHandle::Resize(ResizeHandle::TopLeft | ResizeHandle::BottomRight) => IDC_SIZENWSE,
                                        ShapeHandle::Resize(ResizeHandle::TopRight | ResizeHandle::BottomLeft) => IDC_SIZENESW,
                                        ShapeHandle::Resize(ResizeHandle::Top | ResizeHandle::Bottom) => IDC_SIZENS,
                                        ShapeHandle::Resize(ResizeHandle::Left | ResizeHandle::Right) => IDC_SIZEWE,
                                        ShapeHandle::ArrowStart | ShapeHandle::ArrowEnd => IDC_HAND,
                                        ShapeHandle::Body => IDC_SIZEALL,
                                    };
                                } else if let Some(hit_idx) = AnnotationEditor::find_hit_shape_index(
                                    &ctx.annotations.shapes,
                                    cursor,
                                    |t, fs| Self::measure_text_size(t, fs),
                                ) {
                                    if matches!(ctx.annotations.shapes.get(hit_idx), Some(Shape::Text { .. })) {
                                        cursor_icon = IDC_IBEAM;
                                    } else {
                                        cursor_icon = IDC_HAND;
                                    }
                                } else if ctx.annotations.active_tool == Some(AnnotationTool::Text) {
                                    cursor_icon = IDC_IBEAM;
                                } else if ctx.annotations.active_tool.is_some() {
                                    cursor_icon = IDC_CROSS;
                                } else {
                                    cursor_icon = IDC_SIZEALL;
                                }
                            }
                        }
                    }
                    let _ = SetCursor(LoadCursorW(None, cursor_icon).unwrap_or_default());

                    // 状态机处理拖拽
                    if ctx.is_dragging {
                        if matches!(ctx.editor.action, ShapeAction::Dragging(_)) {
                            if let Some(idx) = ctx.editor.selected_index {
                                let editor_clone = ctx.editor.clone();
                                if let Some(shape) = ctx.annotations.shapes.get_mut(idx) {
                                    editor_clone.apply_drag(cursor, shape, |t, fs| Self::measure_text_size(t, fs));
                                }
                            }
                        }
                        // 若处于 Idle 且按下了鼠标，判断移动距离是否超过阈值（4px）进入拉框模式
                        if ctx.state == SelectionState::Idle {
                            let dx = (cursor.x - ctx.drag_start.x).abs();
                            let dy = (cursor.y - ctx.drag_start.y).abs();
                            if dx > 4 || dy > 4 {
                                ctx.state = SelectionState::Selecting {
                                    start: ctx.drag_start,
                                    current: cursor,
                                };
                                ctx.hover_window_rect = None;
                            }
                        }

                        match ctx.state.clone() {
                            SelectionState::Selecting { start, .. } => {
                                ctx.state = SelectionState::Selecting {
                                    start,
                                    current: cursor,
                                };
                            }
                            SelectionState::Resizing { rect, handle } => {
                                let new_rect = rect.resize_by_handle(handle, cursor);
                                ctx.state = SelectionState::Resizing {
                                    rect: new_rect,
                                    handle,
                                };
                            }
                            SelectionState::Moving { mouse_start, rect_start, .. } => {
                                let dx = cursor.x - mouse_start.x;
                                let dy = cursor.y - mouse_start.y;
                                let moved_rect = Rect::new(rect_start.x + dx, rect_start.y + dy, rect_start.width, rect_start.height);
                                ctx.state = SelectionState::Moving {
                                    rect: moved_rect,
                                    mouse_start,
                                    rect_start,
                                };
                            }
                            SelectionState::Annotating { rect: _, tool, start } => {
                                match tool {
                                    AnnotationTool::Rect => {
                                        let shape_rect = Rect::from_points(start, cursor);
                                        ctx.annotations.preview_shape = Some(Shape::Rect {
                                            rect: shape_rect,
                                            color: ctx.annotations.current_color,
                                            line_width: ctx.annotations.current_width,
                                            fill: ctx.annotations.fill_mode,
                                        });
                                    }
                                    AnnotationTool::Ellipse => {
                                        let shape_rect = Rect::from_points(start, cursor);
                                        ctx.annotations.preview_shape = Some(Shape::Ellipse {
                                            rect: shape_rect,
                                            color: ctx.annotations.current_color,
                                            line_width: ctx.annotations.current_width,
                                            fill: ctx.annotations.fill_mode,
                                        });
                                    }
                                    AnnotationTool::Arrow => {
                                        ctx.annotations.preview_shape = Some(Shape::Arrow {
                                            start,
                                            end: cursor,
                                            color: ctx.annotations.current_color,
                                            line_width: ctx.annotations.current_width,
                                        });
                                    }
                                    AnnotationTool::Pen => {
                                        ctx.current_pen_points.push(cursor);
                                        ctx.annotations.preview_shape = Some(Shape::Pen {
                                            points: ctx.current_pen_points.clone(),
                                            color: ctx.annotations.current_color,
                                            line_width: ctx.annotations.current_width,
                                        });
                                    }
                                    AnnotationTool::Mosaic => {
                                        let shape_rect = Rect::from_points(start, cursor);
                                        ctx.annotations.preview_shape = Some(Shape::Mosaic {
                                            rect: shape_rect,
                                            block_size: 8,
                                        });
                                    }
                                    _ => {}
                                }
                            }
                            _ => {}
                        }
                    }

                    let mut need_redraw = ctx.is_dragging;
                    if ctx.state == SelectionState::Idle {
                        // 未选区时，自动命中鼠标下方的窗口做智能吸附提示
                        let new_hover = ctx.window_rects.iter().find(|r| r.contains_point(cursor)).copied();
                        if new_hover != ctx.hover_window_rect {
                            ctx.hover_window_rect = new_hover;
                        }
                        // 放大镜吸附光标，需要重绘
                        need_redraw = true;
                    } else if hover_changed {
                        need_redraw = true;
                    }

                    drop(ctx);
                    if need_redraw {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
                LRESULT(0)
            }
            WM_CTLCOLOREDIT => {
                let edit_dc = HDC(wparam.0 as _);
                if !ctx_ptr.is_null() {
                    if let Ok(ctx) = (*ctx_ptr).try_lock() {
                        let c = ctx.annotations.current_color;
                        let colorref = (c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16);
                        let _ = SetTextColor(edit_dc, COLORREF(colorref));
                        let _ = SetBkColor(edit_dc, COLORREF(0x00FFFFFF));
                    }
                }
                return LRESULT(GetStockObject(WHITE_BRUSH).0 as isize);
            }
            WM_COMMAND => {
                let notify_code = ((wparam.0 >> 16) & 0xffff) as u32;
                if notify_code == 0x0300 { // EN_CHANGE
                    Self::update_text_edit_size(hwnd, ctx_ptr);
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                if !ctx_ptr.is_null() {
                    let mut ctx = (*ctx_ptr).lock().unwrap();
                    let x = (lparam.0 & 0xffff) as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
                    let cursor = Point::new(x, y);

                    // 若正处于 OCR 识别中，屏蔽后续任何点击操作
                    if ctx.is_ocr_loading {
                        return LRESULT(0);
                    }

                    // 0.5 如果处于录屏进行中 (Recording) 或倒计时态 (RecordCountdown)，严格收敛点击事件至浮动 HUD
                    if matches!(ctx.state, SelectionState::Recording { .. } | SelectionState::RecordCountdown { .. }) {
                        if let Some(rec_action) = RecordToolbar::hit_test(&ctx.record_bar_buttons, cursor) {
                            match rec_action {
                                RecordBarAction::PauseResume => {
                                    if let SelectionState::Recording { ref mut is_paused, .. } = ctx.state {
                                        *is_paused = !*is_paused;
                                    }
                                }
                                RecordBarAction::StopRecord => {
                                    unsafe {
                                        let _ = KillTimer(hwnd, TIMER_RECORD_PULSE);
                                        let _ = ShowWindow(hwnd, SW_HIDE);
                                    }
                                    let is_gif = ctx.record_is_gif;
                                    let recorder = ctx.active_recorder.take();
                                    drop(ctx);
                                    if let Some(rec) = recorder {
                                        match rec.stop_with_duration() {
                                            Ok((path, dur)) => {
                                                info!("录屏已就绪，自动复制到系统剪贴板: {:?}, 时长: {:.2}s", path, dur);
                                                let _ = WindowsClipboard::copy_file(&path);
                                                let _ = WindowsRecordPreviewWindow::show_modal(path, is_gif, Some(dur));
                                            }
                                            Err(e) => {
                                                error!("停止录屏失败: {:?}", e);
                                                let _ = WindowsToast::show(&format!("录屏完成处理失败: {}", e), Color::rgb(240, 92, 106));
                                            }
                                        }
                                    }
                                    unsafe {
                                        let _ = DestroyWindow(hwnd);
                                    }
                                    return LRESULT(0);
                                }
                                RecordBarAction::CancelRecord => {
                                    unsafe {
                                        let _ = KillTimer(hwnd, TIMER_RECORD_PULSE);
                                        let _ = DestroyWindow(hwnd);
                                    }
                                    if let Some(rec) = ctx.active_recorder.take() {
                                        std::thread::spawn(move || {
                                            let _ = rec.cancel();
                                        });
                                    }
                                    drop(ctx);
                                    return LRESULT(0);
                                }
                                _ => {}
                            }
                            drop(ctx);
                            let _ = InvalidateRect(hwnd, None, false);
                            return LRESULT(0);
                        }
                        // 录屏态下点击了其他非 HUD 区域，直接拦截返回，绝不允许改变状态进入选区或移动！
                        return LRESULT(0);
                    }

                    // 1. 优先检测是否点击了笔触与颜色属性副工具条按钮
                    if let Some(prop_action) = PropertyBar::hit_test(&ctx.property_buttons, cursor) {
                        let cur_fill = ctx.annotations.fill_mode;
                        if let Some(selected_idx) = ctx.editor.selected_index {
                            if let Some(shape) = ctx.annotations.shapes.get_mut(selected_idx) {
                                match prop_action {
                                    PropertyBarAction::SetWidth(w) => AnnotationEditor::apply_width(shape, w),
                                    PropertyBarAction::ToggleFill => AnnotationEditor::apply_fill(shape, !cur_fill),
                                    PropertyBarAction::SetColor(c) => AnnotationEditor::apply_color(shape, c),
                                }
                            }
                        }
                        match prop_action {
                            PropertyBarAction::SetWidth(w) => {
                                ctx.annotations.current_width = w;
                                let edit_opt = ctx.text_edit_hwnd;
                                drop(ctx);
                                if let Some(edit_hwnd) = edit_opt {
                                    let font_size = match w {
                                        0..=3 => 16,
                                        4..=6 => 24,
                                        _ => 34,
                                    };
                                    let hfont = CreateFontW(
                                        -(font_size as i32),
                                        0,
                                        0,
                                        0,
                                        700,
                                        0,
                                        0,
                                        0,
                                        1,
                                        0,
                                        0,
                                        5,
                                        0,
                                        windows::core::w!("Microsoft YaHei"),
                                    );
                                    let _ = SendMessageW(edit_hwnd, WM_SETFONT, WPARAM(hfont.0 as usize), LPARAM(1));
                                    Self::update_text_edit_size(hwnd, ctx_ptr);
                                    return LRESULT(0);
                                }
                                let _ = InvalidateRect(hwnd, None, false);
                                return LRESULT(0);
                            }
                            PropertyBarAction::ToggleFill => {
                                ctx.annotations.fill_mode = !ctx.annotations.fill_mode;
                            }
                            PropertyBarAction::SetColor(c) => {
                                ctx.annotations.current_color = c;
                                if let Some(edit_hwnd) = ctx.text_edit_hwnd {
                                    let _ = InvalidateRect(edit_hwnd, None, true);
                                }
                            }
                        }
                        drop(ctx);
                        let _ = InvalidateRect(hwnd, None, false);
                        return LRESULT(0);
                    }

                    // 1.5 检测是否点击了录屏浮条按钮 (Standby 或 Recording 状态下)
                    if let Some(rec_action) = RecordToolbar::hit_test(&ctx.record_bar_buttons, cursor) {
                        match rec_action {
                            RecordBarAction::ToggleMic => {
                                ctx.record_mic = !ctx.record_mic;
                            }
                            RecordBarAction::ToggleSpeaker => {
                                ctx.record_speaker = !ctx.record_speaker;
                            }
                            RecordBarAction::ToggleGif => {
                                ctx.record_is_gif = !ctx.record_is_gif;
                            }
                            RecordBarAction::BackToCapture => {
                                if let Some(rect) = ctx.state.current_rect() {
                                    unsafe {
                                        Self::reset_window_region(hwnd);
                                    }
                                    ctx.state = SelectionState::Selected { rect };
                                }
                            }
                            RecordBarAction::StartRecord => {
                                if let Some(rect) = ctx.state.current_rect() {
                                    ctx.state = SelectionState::RecordCountdown { rect, seconds_left: 3 };
                                    let (hud_rect, _, _) = RecordToolbar::layout_recording_hud(
                                        rect,
                                        ctx.raw_screen.width as i32,
                                        ctx.raw_screen.height as i32,
                                        false,
                                    );
                                    let cx = rect.x + rect.width / 2;
                                    let cy = rect.y + rect.height / 2;
                                    unsafe {
                                        Self::apply_recording_window_region(hwnd, rect, hud_rect, Some((Point::new(cx, cy), 50)));
                                        let _ = SetTimer(hwnd, TIMER_RECORD_COUNTDOWN, 1000, None);
                                    }
                                }
                            }
                            RecordBarAction::PauseResume => {
                                if let SelectionState::Recording { rect: _, ref mut is_paused, .. } = ctx.state {
                                    *is_paused = !*is_paused;
                                }
                            }
                            RecordBarAction::StopRecord => {
                                unsafe {
                                    let _ = KillTimer(hwnd, TIMER_RECORD_PULSE);
                                    let _ = ShowWindow(hwnd, SW_HIDE);
                                }
                                let is_gif = ctx.record_is_gif;
                                let recorder = ctx.active_recorder.take();
                                drop(ctx);
                                if let Some(rec) = recorder {
                                    match rec.stop_with_duration() {
                                        Ok((path, dur)) => {
                                            info!("录屏已就绪，自动复制到系统剪贴板: {:?}, 时长: {:.2}s", path, dur);
                                            let _ = WindowsClipboard::copy_file(&path);
                                            let _ = WindowsRecordPreviewWindow::show_modal(path, is_gif, Some(dur));
                                        }
                                        Err(e) => {
                                            error!("停止录屏失败: {:?}", e);
                                            let _ = WindowsToast::show(&format!("录屏完成处理失败: {}", e), Color::rgb(240, 92, 106));
                                        }
                                    }
                                }
                                unsafe {
                                    let _ = DestroyWindow(hwnd);
                                }
                                return LRESULT(0);
                            }
                            RecordBarAction::CancelRecord => {
                                unsafe {
                                    let _ = KillTimer(hwnd, TIMER_RECORD_PULSE);
                                }
                                if let Some(rec) = ctx.active_recorder.take() {
                                    std::thread::spawn(move || {
                                        let _ = rec.cancel();
                                    });
                                }
                                drop(ctx);
                                unsafe {
                                    let _ = DestroyWindow(hwnd);
                                }
                                return LRESULT(0);
                            }
                        }
                        drop(ctx);
                        let _ = InvalidateRect(hwnd, None, false);
                        return LRESULT(0);
                    }

                    // 2. 检测是否点击了主工具栏按钮
                    if let Some(action) = Toolbar::hit_test(&ctx.toolbar_buttons, cursor) {
                        ctx.commit_active_text();
                        match action {
                            ToolbarAction::Record => {
                                if let Some(rect) = ctx.state.current_rect() {
                                    ctx.state = SelectionState::RecordStandby { rect };
                                }
                            }
                            ToolbarAction::Done => {
                                // 合成完整标注后复制到系统剪贴板并退出
                                if let Some(rect) = ctx.state.current_rect() {
                                    let final_screen = ctx.compose_final_buffer();
                                    let _ = WindowsClipboard::copy_image(&final_screen, rect);
                                    info!("Selection with annotations copied to Windows clipboard!");
                                }
                                drop(ctx);
                                let _ = DestroyWindow(hwnd);
                                return LRESULT(0);
                            }
                            ToolbarAction::Cancel => {
                                drop(ctx);
                                let _ = DestroyWindow(hwnd);
                                return LRESULT(0);
                            }
                            ToolbarAction::Undo => {
                                ctx.annotations.undo();
                            }
                            ToolbarAction::SelectTool(tool) => {
                                ctx.annotations.select_tool(tool);
                            }
                            ToolbarAction::Save => {
                                if let Some(rect) = ctx.state.current_rect() {
                                    let final_screen = ctx.compose_final_buffer();
                                    let default_filename = format!("LanMesh_Capture_{}.png", chrono::Local::now().format("%Y%m%d_%H%M%S"));

                                    // 弹出原生系统保存对话框前，临时隐藏截图全屏蒙版窗口，便于用户直观浏览桌面与其它应用窗口
                                    let _ = ShowWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::SW_HIDE);

                                    let chosen_path = Self::prompt_save_file_dialog(hwnd, &default_filename);

                                    if let Some(target_path) = chosen_path {
                                        let _ = WindowsClipboard::copy_image(&final_screen, rect);
                                        if let Ok(()) = Self::save_image_to_file(&final_screen, rect, &target_path) {
                                            let name = target_path.file_name().unwrap_or_default().to_string_lossy().to_string();
                                            ctx.copied_color = Some((
                                                format!("已保存至 {}", name),
                                                Color::rgb(46, 184, 114),
                                            ));
                                        }
                                        info!("Image manually saved & copied!");
                                        drop(ctx);
                                        let _ = DestroyWindow(hwnd);
                                        return LRESULT(0);
                                    } else {
                                        // 用户取消了保存对话框，重新恢复全屏截图界面
                                        let _ = ShowWindow(hwnd, SW_SHOW);
                                        let _ = SetForegroundWindow(hwnd);
                                        drop(ctx);
                                        let _ = InvalidateRect(hwnd, None, false);
                                        return LRESULT(0);
                                    }
                                }
                                drop(ctx);
                                let _ = DestroyWindow(hwnd);
                                return LRESULT(0);
                            }
                            ToolbarAction::Pin => {
                                // 微信经典“贴图置顶”：合成标注并将当前选区固定悬浮在桌面上，支持拖拽和右键关闭
                                if let Some(rect) = ctx.state.current_rect() {
                                    let final_screen = ctx.compose_final_buffer();
                                    let _ = WindowsClipboard::copy_image(&final_screen, rect);
                                    let cropped = WindowsPinnedWindow::crop_buffer(&final_screen, rect);
                                    let screen_x = ctx.raw_screen.x_offset + rect.x;
                                    let screen_y = ctx.raw_screen.y_offset + rect.y;
                                    let _ = WindowsPinnedWindow::show(cropped, screen_x, screen_y);
                                    info!("Screenshot pinned at ({}, {})!", screen_x, screen_y);
                                }
                                drop(ctx);
                                let _ = DestroyWindow(hwnd);
                                return LRESULT(0);
                            }
                            ToolbarAction::Ocr => {
                                // 1. 提取选区画面（包括 DynamicImage 供 OCR，以及 ScreenBuffer 供结果预览展示）
                                let mut image_to_ocr: Option<image::DynamicImage> = None;
                                let mut crop_screen_buf: Option<ScreenBuffer> = None;
                                if let Some(rect) = ctx.state.current_rect() {
                                    if rect.width > 5 && rect.height > 5 {
                                        let final_screen = ctx.compose_final_buffer();
                                        image_to_ocr = Self::crop_to_dynamic_image(&final_screen, rect);
                                        crop_screen_buf = Some(WindowsPinnedWindow::crop_buffer(&final_screen, rect));
                                    }
                                }

                                if let (Some(dyn_img), Some(screen_buf)) = (image_to_ocr, crop_screen_buf) {
                                    // 2. 微信同款：不关闭截图界面，置于加载态并在图片中央呈现“正在提取文字...”
                                    ctx.is_ocr_loading = true;
                                    ctx.ocr_loading_text = "正在提取文字...";
                                    let _ = InvalidateRect(hwnd, None, false);
                                    drop(ctx);
                                    let _ = UpdateWindow(hwnd);

                                    let target_hwnd_val = hwnd.0 as isize;
                                    std::thread::Builder::new()
                                        .name("mesh-ocr-worker".into())
                                        .spawn(move || {
                                            let target_hwnd = HWND(target_hwnd_val as *mut _);
                                            match mesh_ocr::recognize_image(&dyn_img) {
                                                Ok(result) => {
                                                    let text = result.full_text.trim().to_string();
                                                    // 关闭截图全屏窗口
                                                    let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                                                        target_hwnd,
                                                        windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                                                        WPARAM(0),
                                                        LPARAM(0),
                                                    );

                                                    if text.is_empty() {
                                                        let _ = WindowsToast::show("未检测到有效文字", Color::rgb(245, 166, 35));
                                                    } else {
                                                        // 双保险：后台静默同步写入系统剪贴板
                                                        let _ = WindowsClipboard::copy_text(&text);
                                                        info!("OCR succeeded: {} chars recognized (took {} ms)", text.chars().count(), result.elapsed_ms);

                                                        // 弹出微信同款独立 OCR 对照结果窗口 (左侧原图，右侧等高可编辑文本框)
                                                        let _ = WindowsOcrResultWindow::show(screen_buf, text, None);
                                                    }
                                                }
                                                Err(mesh_ocr::OcrError::NotInitialized) => {
                                                    let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                                                        target_hwnd,
                                                        windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                                                        WPARAM(0),
                                                        LPARAM(0),
                                                    );
                                                    let _ = WindowsToast::show("OCR模型未就绪(请先准备模型文件)", Color::rgb(240, 92, 106));
                                                    warn!("OCR models not found or engine not initialized");
                                                }
                                                Err(e) => {
                                                    let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                                                        target_hwnd,
                                                        windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                                                        WPARAM(0),
                                                        LPARAM(0),
                                                    );
                                                    let _ = WindowsToast::show(&format!("OCR异常: {}", e), Color::rgb(240, 92, 106));
                                                    warn!("OCR recognition error: {:?}", e);
                                                }
                                            }
                                        })
                                        .ok();
                                    return LRESULT(0);
                                }
                                drop(ctx);
                                return LRESULT(0);
                            }
                            ToolbarAction::Translate => {
                                // 1. 提取选区画面（包括 DynamicImage 供 OCR，以及 ScreenBuffer 供结果预览展示）
                                let mut image_to_ocr: Option<image::DynamicImage> = None;
                                let mut crop_screen_buf: Option<ScreenBuffer> = None;
                                let mut crop_screen_pos: Option<(i32, i32)> = None;
                                if let Some(rect) = ctx.state.current_rect() {
                                    if rect.width > 5 && rect.height > 5 {
                                        let final_screen = ctx.compose_final_buffer();
                                        image_to_ocr = Self::crop_to_dynamic_image(&final_screen, rect);
                                        crop_screen_buf = Some(WindowsPinnedWindow::crop_buffer(&final_screen, rect));
                                        let screen_x = ctx.raw_screen.x_offset + rect.x;
                                        let screen_y = ctx.raw_screen.y_offset + rect.y;
                                        crop_screen_pos = Some((screen_x, screen_y));
                                    }
                                }

                                if let (Some(dyn_img), Some(screen_buf)) = (image_to_ocr, crop_screen_buf) {
                                    let (screen_x, screen_y) = crop_screen_pos.unwrap_or((100, 100));
                                    // 2. 微信同款：不关闭截图界面，置于加载态并在图片中央呈现“正在提取文字...”
                                    ctx.is_ocr_loading = true;
                                    ctx.ocr_loading_text = "正在提取文字...";
                                    let _ = InvalidateRect(hwnd, None, false);
                                    drop(ctx);
                                    let _ = UpdateWindow(hwnd);

                                    let target_hwnd_val = hwnd.0 as isize;
                                    std::thread::Builder::new()
                                        .name("mesh-translate-worker".into())
                                        .spawn(move || {
                                            let target_hwnd = HWND(target_hwnd_val as *mut _);
                                            match mesh_ocr::recognize_image(&dyn_img) {
                                                Ok(result) => {
                                                    let text = result.full_text.trim().to_string();

                                                    if text.is_empty() {
                                                        // 识别无文本，关闭截图全屏窗口
                                                        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                                                            target_hwnd,
                                                            windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                                                            WPARAM(0),
                                                            LPARAM(0),
                                                        );
                                                        let _ = WindowsToast::show("未检测到有效文字", Color::rgb(245, 166, 35));
                                                    } else {
                                                        // 写入系统剪贴板
                                                        let _ = WindowsClipboard::copy_text(&text);
                                                        info!("OCR succeeded: {} chars recognized (took {} ms), translating...", text.chars().count(), result.elapsed_ms);

                                                        // 阶段2：通知截图窗口平滑更新提示为“正在调用 AI 翻译...”，截图窗口继续保留展示
                                                        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                                                            target_hwnd,
                                                            WM_UPDATE_OCR_STATUS,
                                                            WPARAM(2),
                                                            LPARAM(0),
                                                        );

                                                        // 核心分级：若配置了外部 Ollama 或大模型 API，走微信同款【原地图文替换 + 孪生自适应对照窗口】；
                                                        // 若无外部模型（仅内置轻量或网络未连接），降级保留经典【双栏文本对照窗口】
                                                        let has_external_ai = crate::core::translate::is_external_ai_configured_and_alive();

                                                        if has_external_ai {
                                                            let blocks_result = crate::core::translate::translate_blocks(&result.blocks);

                                                            // 翻译完成后再关闭截图窗口！
                                                            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                                                                target_hwnd,
                                                                windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                                                                WPARAM(0),
                                                                LPARAM(0),
                                                            );

                                                            match blocks_result {
                                                                Ok(translations) => {
                                                                    let full_translation = translations.join("\r\n");
                                                                    info!("AI twin translation succeeded ({} blocks)", translations.len());

                                                                    // 生成原地擦除重绘后的高质感图片
                                                                    let translated_buf = crate::core::inpaint_translate::generate_translated_screen_buffer(
                                                                        &screen_buf,
                                                                        &result.blocks,
                                                                        &translations,
                                                                    );

                                                                    // 弹出仿微信独立自适应原地翻译窗口（默认位置与截图区域精确对齐，避免跳跃）
                                                                    let _ = WindowsTranslateTwinWindow::show(
                                                                        translated_buf,
                                                                        full_translation,
                                                                        screen_x,
                                                                        screen_y,
                                                                    );
                                                                }
                                                                Err(err_msg) => {
                                                                    warn!("AI twin translation error: {}", err_msg);
                                                                    let _ = WindowsToast::show("AI 翻译未响应，已切换至文本对照", Color::rgb(245, 166, 35));
                                                                    let _ = WindowsOcrResultWindow::show(
                                                                        screen_buf,
                                                                        text,
                                                                        Some(format!("【AI 翻译未能完成】\r\n{}", err_msg)),
                                                                    );
                                                                }
                                                            }
                                                        } else {
                                                            // 无外部大模型/仅内置轻量：执行标准轻量文本翻译并展示经典对照窗口
                                                            let translation_res = crate::core::translate::translate_text(&text);

                                                            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                                                                target_hwnd,
                                                                windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                                                                WPARAM(0),
                                                                LPARAM(0),
                                                            );

                                                            match translation_res {
                                                                Ok(translation) => {
                                                                    let _ = WindowsOcrResultWindow::show(screen_buf, text, Some(translation));
                                                                }
                                                                Err(err_msg) => {
                                                                    let _ = WindowsOcrResultWindow::show(
                                                                        screen_buf,
                                                                        text,
                                                                        Some(format!("【AI 翻译未能完成】\r\n{}", err_msg)),
                                                                    );
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                                Err(mesh_ocr::OcrError::NotInitialized) => {
                                                    let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                                                        target_hwnd,
                                                        windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                                                        WPARAM(0),
                                                        LPARAM(0),
                                                    );
                                                    let _ = WindowsToast::show("OCR模型未就绪(请先准备模型文件)", Color::rgb(240, 92, 106));
                                                    warn!("OCR models not found or engine not initialized");
                                                }
                                                Err(e) => {
                                                    let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                                                        target_hwnd,
                                                        windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                                                        WPARAM(0),
                                                        LPARAM(0),
                                                    );
                                                    let _ = WindowsToast::show(&format!("OCR异常: {}", e), Color::rgb(240, 92, 106));
                                                    warn!("OCR recognition error: {:?}", e);
                                                }
                                            }
                                        })
                                        .ok();
                                    return LRESULT(0);
                                }
                                drop(ctx);
                                return LRESULT(0);
                            }
                        }
                        drop(ctx);
                        let _ = InvalidateRect(hwnd, None, false);
                        return LRESULT(0);
                    }

                    // 3. 检测选区内部点击
                    if let Some(rect) = ctx.state.current_rect() {
                        if let Some(handle) = rect.hit_test_handle(cursor, 10) {
                            ctx.commit_active_text();
                            ctx.is_dragging = true;
                            ctx.drag_start = cursor;
                            ctx.state = SelectionState::Resizing { rect, handle };
                            SetCapture(hwnd);
                            drop(ctx);
                            return LRESULT(0);
                        } else if rect.contains_point(cursor) {
                            // 3.1 优先检测是否命中了当前选中的图元控制手柄或其主体
                            if ctx.editor.is_selected() {
                                let handle_hit = ctx.editor.hit_test_handle(
                                    &ctx.annotations.shapes,
                                    cursor,
                                    8,
                                    |t, fs| Self::measure_text_size(t, fs),
                                );

                                if let Some(handle) = handle_hit {
                                    let selected_idx = ctx.editor.selected_index.unwrap();
                                    let is_text_body = matches!(ctx.annotations.shapes.get(selected_idx), Some(Shape::Text { .. }))
                                        && handle == ShapeHandle::Body;

                                    // 若当前工具为文本工具且双击/单击了文本图元主体，无缝唤出原生文本编辑框再次编辑！
                                    if is_text_body && ctx.annotations.active_tool == Some(AnnotationTool::Text) {
                                        let shape = ctx.annotations.shapes.remove(selected_idx);
                                        ctx.editor.deselect();
                                        if let Shape::Text { position, text, color, font_size } = shape {
                                            ctx.annotations.current_color = color;
                                            ctx.annotations.current_width = match font_size {
                                                0..=16 => 3,
                                                17..=26 => 5,
                                                _ => 8,
                                            };
                                            let max_right = rect.right();
                                            drop(ctx);

                                            let (initial_w, initial_h) = Self::measure_text_size(&text, font_size);
                                            let max_w = (max_right - position.x - 4).max(initial_w);
                                            let edit_w = initial_w.min(max_w);
                                            let edit_h = initial_h;

                                            let edit_res = CreateWindowExW(
                                                WINDOW_EX_STYLE(0),
                                                windows::core::w!("EDIT"),
                                                windows::core::PCWSTR::null(),
                                                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | ES_WANTRETURN as u32),
                                                position.x,
                                                position.y,
                                                edit_w,
                                                edit_h,
                                                hwnd,
                                                HMENU(1001 as *mut _),
                                                GetModuleHandleW(None).unwrap_or_default(),
                                                None,
                                            );

                                            if let Ok(edit_hwnd) = edit_res {
                                                let prev = SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, edit_wnd_proc as *const () as isize);
                                                let _ = SetWindowLongPtrW(edit_hwnd, GWLP_USERDATA, prev);
                                                PREV_EDIT_PROC = std::mem::transmute(prev);

                                                let hfont = CreateFontW(
                                                    -(font_size as i32),
                                                    0,
                                                    0,
                                                    0,
                                                    700,
                                                    0,
                                                    0,
                                                    0,
                                                    1,
                                                    0,
                                                    0,
                                                    5,
                                                    0,
                                                    windows::core::w!("Microsoft YaHei"),
                                                );
                                                let _ = SendMessageW(edit_hwnd, WM_SETFONT, WPARAM(hfont.0 as usize), LPARAM(1));

                                                let wide_text: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
                                                let _ = SendMessageW(edit_hwnd, WM_SETTEXT, WPARAM(0), LPARAM(wide_text.as_ptr() as _));
                                                let text_len = text.encode_utf16().count();
                                                let _ = SendMessageW(edit_hwnd, EM_SETSEL, WPARAM(text_len), LPARAM(text_len as isize));
                                                let _ = SetFocus(edit_hwnd);

                                                if let Ok(mut ctx) = (*ctx_ptr).lock() {
                                                    ctx.text_edit_hwnd = Some(edit_hwnd);
                                                    ctx.text_edit_pos = position;
                                                    ctx.text_edit_size = (edit_w, edit_h);
                                                }
                                            }

                                            let _ = InvalidateRect(hwnd, None, false);
                                            return LRESULT(0);
                                        }
                                    }

                                    // 正常开始手柄拖拽形变或整体平移
                                    let current_shape = ctx.annotations.shapes[selected_idx].clone();
                                    ctx.editor.start_dragging(handle, cursor, current_shape);
                                    ctx.is_dragging = true;
                                    SetCapture(hwnd);
                                    drop(ctx);
                                    let _ = InvalidateRect(hwnd, None, false);
                                    return LRESULT(0);
                                }
                            }

                            // 3.2 检测是否直接单击命中了画布上的任意已有图元
                            let hit_shape_idx = AnnotationEditor::find_hit_shape_index(
                                &ctx.annotations.shapes,
                                cursor,
                                |t, fs| Self::measure_text_size(t, fs),
                            );

                            if let Some(hit_idx) = hit_shape_idx {
                                ctx.commit_active_text();

                                // 若当前选中的是文本工具，且命中了文本图元，直接展开再次编辑！
                                if ctx.annotations.active_tool == Some(AnnotationTool::Text) && matches!(ctx.annotations.shapes.get(hit_idx), Some(Shape::Text { .. })) {
                                    let shape = ctx.annotations.shapes.remove(hit_idx);
                                    ctx.editor.deselect();
                                    if let Shape::Text { position, text, color, font_size } = shape {
                                        ctx.annotations.current_color = color;
                                        ctx.annotations.current_width = match font_size {
                                            0..=16 => 3,
                                            17..=26 => 5,
                                            _ => 8,
                                        };
                                        let max_right = rect.right();
                                        drop(ctx);

                                        let (initial_w, initial_h) = Self::measure_text_size(&text, font_size);
                                        let max_w = (max_right - position.x - 4).max(initial_w);
                                        let edit_w = initial_w.min(max_w);
                                        let edit_h = initial_h;

                                        let edit_res = CreateWindowExW(
                                            WINDOW_EX_STYLE(0),
                                            windows::core::w!("EDIT"),
                                            windows::core::PCWSTR::null(),
                                            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | ES_WANTRETURN as u32),
                                            position.x,
                                            position.y,
                                            edit_w,
                                            edit_h,
                                            hwnd,
                                            HMENU(1001 as *mut _),
                                            GetModuleHandleW(None).unwrap_or_default(),
                                            None,
                                        );

                                        if let Ok(edit_hwnd) = edit_res {
                                            let prev = SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, edit_wnd_proc as *const () as isize);
                                            let _ = SetWindowLongPtrW(edit_hwnd, GWLP_USERDATA, prev);
                                            PREV_EDIT_PROC = std::mem::transmute(prev);

                                            let hfont = CreateFontW(
                                                -(font_size as i32),
                                                0,
                                                0,
                                                0,
                                                700,
                                                0,
                                                0,
                                                0,
                                                1,
                                                0,
                                                0,
                                                5,
                                                0,
                                                windows::core::w!("Microsoft YaHei"),
                                            );
                                            let _ = SendMessageW(edit_hwnd, WM_SETFONT, WPARAM(hfont.0 as usize), LPARAM(1));

                                            let wide_text: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
                                            let _ = SendMessageW(edit_hwnd, WM_SETTEXT, WPARAM(0), LPARAM(wide_text.as_ptr() as _));
                                            let text_len = text.encode_utf16().count();
                                            let _ = SendMessageW(edit_hwnd, EM_SETSEL, WPARAM(text_len), LPARAM(text_len as isize));
                                            let _ = SetFocus(edit_hwnd);

                                            if let Ok(mut ctx) = (*ctx_ptr).lock() {
                                                ctx.text_edit_hwnd = Some(edit_hwnd);
                                                ctx.text_edit_pos = position;
                                                ctx.text_edit_size = (edit_w, edit_h);
                                            }
                                        }

                                        let _ = InvalidateRect(hwnd, None, false);
                                        return LRESULT(0);
                                    }
                                }

                                // 选中该图元，并将属性条同步为该图元的当前属性
                                ctx.editor.select(hit_idx);
                                let (c, w, f) = AnnotationEditor::get_shape_properties(&ctx.annotations.shapes[hit_idx]);
                                ctx.annotations.current_color = c;
                                ctx.annotations.current_width = w;
                                ctx.annotations.fill_mode = f;

                                drop(ctx);
                                let _ = InvalidateRect(hwnd, None, false);
                                return LRESULT(0);
                            }

                            // 3.3 未命中任何图元：点击了空白处
                            ctx.editor.deselect();
                            ctx.commit_active_text();

                            if let Some(tool) = ctx.annotations.active_tool {
                                if tool == AnnotationTool::Text {
                                    // 文本工具：点击空白处激活新文本框
                                    let font_size = match ctx.annotations.current_width {
                                        0..=3 => 16,
                                        4..=6 => 24,
                                        _ => 34,
                                    };
                                    let max_right = rect.right();
                                    drop(ctx);

                                    let (initial_w, initial_h) = Self::measure_text_size("", font_size);
                                    let max_w = (max_right - cursor.x - 4).max(initial_w);
                                    let edit_w = initial_w.min(max_w);
                                    let edit_h = initial_h;

                                    let edit_res = CreateWindowExW(
                                        WINDOW_EX_STYLE(0),
                                        windows::core::w!("EDIT"),
                                        windows::core::PCWSTR::null(),
                                        WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | ES_WANTRETURN as u32),
                                        cursor.x,
                                        cursor.y,
                                        edit_w,
                                        edit_h,
                                        hwnd,
                                        HMENU(1001 as *mut _),
                                        GetModuleHandleW(None).unwrap_or_default(),
                                        None,
                                    );

                                    if let Ok(edit_hwnd) = edit_res {
                                        let prev = SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, edit_wnd_proc as *const () as isize);
                                        let _ = SetWindowLongPtrW(edit_hwnd, GWLP_USERDATA, prev);
                                        PREV_EDIT_PROC = std::mem::transmute(prev);

                                        let hfont = CreateFontW(
                                            -(font_size as i32),
                                            0,
                                            0,
                                            0,
                                            700,
                                            0,
                                            0,
                                            0,
                                            1,
                                            0,
                                            0,
                                            5,
                                            0,
                                            windows::core::w!("Microsoft YaHei"),
                                        );
                                        let _ = SendMessageW(edit_hwnd, WM_SETFONT, WPARAM(hfont.0 as usize), LPARAM(1));
                                        let _ = SetFocus(edit_hwnd);

                                        if let Ok(mut ctx) = (*ctx_ptr).lock() {
                                            ctx.text_edit_hwnd = Some(edit_hwnd);
                                            ctx.text_edit_pos = cursor;
                                            ctx.text_edit_size = (edit_w, edit_h);
                                        }
                                    }

                                    let _ = InvalidateRect(hwnd, None, false);
                                    return LRESULT(0);
                                }

                                // 在选区内绘制标注
                                ctx.is_dragging = true;
                                ctx.drag_start = cursor;
                                ctx.current_pen_points.clear();
                                ctx.current_pen_points.push(cursor);
                                ctx.state = SelectionState::Annotating {
                                    rect,
                                    tool,
                                    start: cursor,
                                };
                            } else {
                                // 整体平移选区
                                ctx.is_dragging = true;
                                ctx.drag_start = cursor;
                                ctx.state = SelectionState::Moving {
                                    rect,
                                    mouse_start: cursor,
                                    rect_start: rect,
                                };
                            }
                            SetCapture(hwnd);
                            drop(ctx);
                            return LRESULT(0);
                        }
                    }

                    // 4. 点击选区外部或初始 Idle 状态：准备单击吸附窗口或拖拽拉框
                    ctx.commit_active_text();
                    ctx.is_dragging = true;
                    ctx.drag_start = cursor;
                    ctx.annotations.clear();
                    ctx.state = SelectionState::Idle;
                    ctx.hover_window_rect = ctx.window_rects.iter().find(|r| r.contains_point(cursor)).copied();
                    SetCapture(hwnd);

                    drop(ctx);
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                if !ctx_ptr.is_null() {
                    let mut ctx = (*ctx_ptr).lock().unwrap();
                    let _ = ReleaseCapture();

                    // 录屏态与倒计时态下直接忽略松开鼠标，严禁进入常规选区确认逻辑
                    if matches!(ctx.state, SelectionState::Recording { .. } | SelectionState::RecordCountdown { .. }) {
                        drop(ctx);
                        return LRESULT(0);
                    }

                    if ctx.is_dragging {
                        ctx.is_dragging = false;
                        ctx.editor.end_dragging();

                        match ctx.state.clone() {
                            SelectionState::Idle => {
                                // 单击鼠标（未触发拖拽），直接选中当前嗅探到的程序窗口！
                                if let Some(win_rect) = ctx.hover_window_rect.take() {
                                    ctx.state = SelectionState::Selected { rect: win_rect };
                                }
                            }
                            SelectionState::Selecting { start, current } => {
                                let rect = Rect::from_points(start, current);
                                if rect.width > 5 && rect.height > 5 {
                                    ctx.state = SelectionState::Selected { rect };
                                    ctx.hover_window_rect = None;
                                } else if let Some(win_rect) = ctx.hover_window_rect.take() {
                                    ctx.state = SelectionState::Selected { rect: win_rect };
                                } else {
                                    ctx.state = SelectionState::Idle;
                                }
                            }
                            SelectionState::Resizing { rect, .. } => {
                                ctx.state = SelectionState::Selected { rect };
                            }
                            SelectionState::Moving { rect, .. } => {
                                ctx.state = SelectionState::Selected { rect };
                            }
                            SelectionState::Annotating { rect, .. } => {
                                if let Some(shape) = ctx.annotations.preview_shape.take() {
                                    ctx.annotations.commit_shape(shape);
                                    let new_idx = ctx.annotations.shapes.len() - 1;
                                    ctx.editor.select(new_idx);
                                }
                                ctx.current_pen_points.clear();
                                ctx.state = SelectionState::Selected { rect };
                            }
                            _ => {}
                        }
                    }

                    drop(ctx);
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_RBUTTONDOWN => {
                // 微信经典体验：右键点击直接取消选区；若无选区则退出截图
                if !ctx_ptr.is_null() {
                    let mut ctx = (*ctx_ptr).lock().unwrap();
                    ctx.commit_active_text();

                    if matches!(ctx.state, SelectionState::RecordStandby { .. }) {
                        if let Some(rect) = ctx.state.current_rect() {
                            ctx.state = SelectionState::Selected { rect };
                            drop(ctx);
                            let _ = InvalidateRect(hwnd, None, false);
                            return LRESULT(0);
                        }
                    } else if matches!(ctx.state, SelectionState::Recording { .. } | SelectionState::RecordCountdown { .. }) {
                        return LRESULT(0);
                    }

                    if ctx.state != SelectionState::Idle {
                        ctx.state = SelectionState::Idle;
                        ctx.annotations.clear();
                        ctx.hover_window_rect = ctx.window_rects.iter().find(|r| r.contains_point(ctx.cursor_point)).copied();
                        drop(ctx);
                        let _ = InvalidateRect(hwnd, None, false);
                    } else {
                        drop(ctx);
                        let _ = DestroyWindow(hwnd);
                    }
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let key = wparam.0 as i32;

                if !ctx_ptr.is_null() {
                    let mut ctx = (*ctx_ptr).lock().unwrap();

                    // 录屏准备态按键拦截
                    if matches!(ctx.state, SelectionState::RecordStandby { .. }) {
                        if key == VK_SPACE || key == VK_RETURN {
                            if let Some(rect) = ctx.state.current_rect() {
                                ctx.state = SelectionState::RecordCountdown { rect, seconds_left: 3 };
                                let (hud_rect, _, _) = RecordToolbar::layout_recording_hud(
                                    rect,
                                    ctx.raw_screen.width as i32,
                                    ctx.raw_screen.height as i32,
                                    false,
                                );
                                let cx = rect.x + rect.width / 2;
                                let cy = rect.y + rect.height / 2;
                                unsafe {
                                    Self::apply_recording_window_region(hwnd, rect, hud_rect, Some((Point::new(cx, cy), 50)));
                                    let _ = SetTimer(hwnd, TIMER_RECORD_COUNTDOWN, 1000, None);
                                }
                                drop(ctx);
                                let _ = InvalidateRect(hwnd, None, false);
                                return LRESULT(0);
                            }
                        } else if key == VK_ESCAPE {
                            if let Some(rect) = ctx.state.current_rect() {
                                unsafe {
                                    Self::reset_window_region(hwnd);
                                }
                                ctx.state = SelectionState::Selected { rect };
                                drop(ctx);
                                let _ = InvalidateRect(hwnd, None, false);
                                return LRESULT(0);
                            }
                        }
                    } else if matches!(ctx.state, SelectionState::RecordCountdown { .. }) {
                        if key == VK_SPACE || key == VK_RETURN {
                            // 空格或回车：立刻跳过倒计时直接开始录制
                            unsafe {
                                let _ = KillTimer(hwnd, TIMER_RECORD_COUNTDOWN);
                            }
                            if let Some(target_rect) = ctx.state.current_rect() {
                                let capture_mic = ctx.record_mic;
                                let capture_speaker = ctx.record_speaker;
                                let is_gif = ctx.record_is_gif;

                                let (hud_rect, _, _) = RecordToolbar::layout_recording_hud(
                                    target_rect,
                                    ctx.raw_screen.width as i32,
                                    ctx.raw_screen.height as i32,
                                    false,
                                );
                                unsafe {
                                    Self::apply_recording_window_region(hwnd, target_rect, hud_rect, None);
                                }

                                match ActiveRecorder::start(RecordConfig {
                                    rect: target_rect,
                                    capture_mic,
                                    capture_speaker,
                                    is_gif,
                                    fps: 30,
                                    ..Default::default()
                                }) {
                                    Ok(rec) => {
                                        ctx.active_recorder = Some(rec);
                                        ctx.state = SelectionState::Recording {
                                            rect: target_rect,
                                            is_paused: false,
                                            start_instant: std::time::Instant::now(),
                                        };
                                        unsafe {
                                            let _ = SetTimer(hwnd, TIMER_RECORD_PULSE, 200, None);
                                        }
                                    }
                                    Err(e) => {
                                        unsafe {
                                            Self::reset_window_region(hwnd);
                                        }
                                        ctx.state = SelectionState::RecordStandby { rect: target_rect };
                                        let _ = WindowsToast::show(&format!("录屏启动失败: {}", e), Color::rgb(240, 92, 106));
                                    }
                                }
                                drop(ctx);
                                let _ = InvalidateRect(hwnd, None, false);
                                return LRESULT(0);
                            }
                        } else if key == VK_ESCAPE {
                            unsafe {
                                let _ = KillTimer(hwnd, TIMER_RECORD_COUNTDOWN);
                                Self::reset_window_region(hwnd);
                            }
                            if let Some(rect) = ctx.state.current_rect() {
                                ctx.state = SelectionState::RecordStandby { rect };
                            }
                            drop(ctx);
                            let _ = InvalidateRect(hwnd, None, false);
                            return LRESULT(0);
                        }
                    } else if matches!(ctx.state, SelectionState::Recording { .. }) {
                        if key == VK_RETURN {
                            unsafe {
                                let _ = KillTimer(hwnd, TIMER_RECORD_PULSE);
                                let _ = ShowWindow(hwnd, SW_HIDE);
                            }
                            let is_gif = ctx.record_is_gif;
                            let recorder = ctx.active_recorder.take();
                            drop(ctx);
                            if let Some(rec) = recorder {
                                match rec.stop_with_duration() {
                                    Ok((path, dur)) => {
                                        info!("录屏已就绪，自动复制到系统剪贴板: {:?}, 时长: {:.2}s", path, dur);
                                        let _ = WindowsClipboard::copy_file(&path);
                                        let _ = WindowsRecordPreviewWindow::show_modal(path, is_gif, Some(dur));
                                    }
                                    Err(e) => {
                                        error!("停止录屏失败: {:?}", e);
                                        let _ = WindowsToast::show(&format!("录屏完成处理失败: {}", e), Color::rgb(240, 92, 106));
                                    }
                                }
                            }
                            unsafe {
                                let _ = DestroyWindow(hwnd);
                            }
                            return LRESULT(0);
                        } else if key == VK_ESCAPE {
                            unsafe {
                                let _ = KillTimer(hwnd, TIMER_RECORD_PULSE);
                                let _ = DestroyWindow(hwnd);
                            }
                            if let Some(rec) = ctx.active_recorder.take() {
                                std::thread::spawn(move || {
                                    let _ = rec.cancel();
                                });
                            }
                            drop(ctx);
                            return LRESULT(0);
                        } else if key == VK_SPACE {
                            if let SelectionState::Recording { ref mut is_paused, .. } = ctx.state {
                                *is_paused = !*is_paused;
                            }
                            drop(ctx);
                            let _ = InvalidateRect(hwnd, None, false);
                            return LRESULT(0);
                        }
                    }
                }

                if key == VK_ESCAPE {
                    // 若处于文本编辑状态，ESC 优先退出当前编辑框
                    if !ctx_ptr.is_null() {
                        let mut ctx = (*ctx_ptr).lock().unwrap();
                        if ctx.text_edit_hwnd.is_some() {
                            ctx.commit_active_text();
                            drop(ctx);
                            let _ = InvalidateRect(hwnd, None, false);
                            return LRESULT(0);
                        }
                    }
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                } else if key == VK_DELETE || key == VK_BACK {
                    if !ctx_ptr.is_null() {
                        let mut ctx = (*ctx_ptr).lock().unwrap();
                        if ctx.text_edit_hwnd.is_none() {
                            if let Some(idx) = ctx.editor.selected_index.take() {
                                if idx < ctx.annotations.shapes.len() {
                                    ctx.annotations.shapes.remove(idx);
                                    ctx.editor.deselect();
                                    drop(ctx);
                                    let _ = InvalidateRect(hwnd, None, false);
                                    return LRESULT(0);
                                }
                            }
                        }
                    }
                } else if key == VK_RETURN {
                    // Enter 快速完成并复制
                    if !ctx_ptr.is_null() {
                        let mut ctx = (*ctx_ptr).lock().unwrap();
                        ctx.commit_active_text();
                        if let Some(rect) = ctx.state.current_rect() {
                            let final_screen = ctx.compose_final_buffer();
                            let _ = WindowsClipboard::copy_image(&final_screen, rect);
                            info!("Copied on Enter with annotations!");
                        }
                    }
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                } else if key == VK_Z {
                    // Ctrl + Z 撤销
                    let ctrl_pressed = (GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
                    if ctrl_pressed && !ctx_ptr.is_null() {
                        let mut ctx = (*ctx_ptr).lock().unwrap();
                        ctx.commit_active_text();
                        ctx.annotations.undo();
                        drop(ctx);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                } else if key == VK_C {
                    // C 键 / Ctrl + C 复制光标下的 HEX 颜色代码并退出截图，随后展示屏幕居中气泡提示
                    if !ctx_ptr.is_null() {
                        let mut ctx = (*ctx_ptr).lock().unwrap();
                        ctx.commit_active_text();
                        let (color, hex) = Loupe::sample_center_color(&ctx.raw_screen, ctx.cursor_point);
                        let _ = WindowsClipboard::copy_text(&hex);
                        info!("Color hex copied: {}", hex);
                        ctx.copied_color = Some((format!("颜色已复制 {}", hex), color));
                        drop(ctx);
                        let _ = DestroyWindow(hwnd);
                        return LRESULT(0);
                    }
                }
                LRESULT(0)
            }
            WM_TIMER => {
                if !ctx_ptr.is_null() {
                    let timer_id = wparam.0;
                    if timer_id == TIMER_RECORD_COUNTDOWN {
                        let mut start_rec = false;
                        let mut target_rect = Rect::default();
                        let mut cfg = RecordConfig::default();

                        if let Ok(mut ctx) = (*ctx_ptr).lock() {
                            if let SelectionState::RecordCountdown { rect, ref mut seconds_left } = ctx.state {
                                if *seconds_left > 1 {
                                    *seconds_left -= 1;
                                } else {
                                    start_rec = true;
                                    target_rect = rect;
                                    cfg.rect = rect;
                                    cfg.capture_mic = ctx.record_mic;
                                    cfg.capture_speaker = ctx.record_speaker;
                                    cfg.is_gif = ctx.record_is_gif;
                                }
                            }
                        }

                        if start_rec {
                            unsafe {
                                let _ = KillTimer(hwnd, TIMER_RECORD_COUNTDOWN);
                            }
                            let screen_w = if let Ok(ctx) = (*ctx_ptr).lock() {
                                ctx.raw_screen.width as i32
                            } else {
                                1920
                            };
                            let screen_h = if let Ok(ctx) = (*ctx_ptr).lock() {
                                ctx.raw_screen.height as i32
                            } else {
                                1080
                            };
                            let (hud_rect, _, _) = RecordToolbar::layout_recording_hud(
                                target_rect,
                                screen_w,
                                screen_h,
                                false,
                            );
                            unsafe {
                                Self::apply_recording_window_region(hwnd, target_rect, hud_rect, None);
                            }

                            match ActiveRecorder::start(cfg) {
                                Ok(rec) => {
                                    if let Ok(mut ctx) = (*ctx_ptr).lock() {
                                        ctx.active_recorder = Some(rec);
                                        ctx.state = SelectionState::Recording {
                                            rect: target_rect,
                                            is_paused: false,
                                            start_instant: std::time::Instant::now(),
                                        };
                                    }
                                    unsafe {
                                        let _ = SetTimer(hwnd, TIMER_RECORD_PULSE, 200, None);
                                    }
                                }
                                Err(e) => {
                                    error!("启动录屏子进程失败: {:?}", e);
                                    unsafe {
                                        Self::reset_window_region(hwnd);
                                    }
                                    if let Ok(mut ctx) = (*ctx_ptr).lock() {
                                        ctx.state = SelectionState::RecordStandby { rect: target_rect };
                                    }
                                    let _ = WindowsToast::show(&format!("录屏启动失败: {}", e), Color::rgb(240, 92, 106));
                                }
                            }
                        }
                        let _ = InvalidateRect(hwnd, None, false);
                    } else if timer_id == TIMER_RECORD_PULSE {
                        if let Ok(mut ctx) = (*ctx_ptr).lock() {
                            ctx.record_tick = ctx.record_tick.wrapping_add(1);
                        }
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
                LRESULT(0)
            }
            windows::Win32::UI::WindowsAndMessaging::WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                if !ctx_ptr.is_null() {
                    let mut ctx = (*ctx_ptr).lock().unwrap();
                    if let Some(edit_hwnd) = ctx.text_edit_hwnd.take() {
                        let _ = DestroyWindow(edit_hwnd);
                    }
                    drop(ctx);
                    let _ = Arc::from_raw(ctx_ptr);
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                }
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe fn draw_loupe_text(
        hdc: windows::Win32::Graphics::Gdi::HDC,
        rect: Rect,
        pt: Point,
        color: crate::pal::traits::Color,
        hex: &str,
    ) {
        use windows::core::w;
        use windows::Win32::Graphics::Gdi::*;

        let _ = SetBkMode(hdc, BACKGROUND_MODE(1)); // TRANSPARENT

        // 字体设置：使用 Windows 原生平滑 ClearType 微软雅黑字体
        let hfont = CreateFontW(
            -12, // 12px
            0,
            0,
            0,
            400, // FW_NORMAL
            0,
            0,
            0,
            1, // DEFAULT_CHARSET
            0,
            0,
            5, // CLEARTYPE_QUALITY
            0,
            w!("Microsoft YaHei"),
        );
        let old_font = SelectObject(hdc, hfont);

        let text_x = rect.x + 12;

        #[inline]
        fn rgb_colorref(r: u8, g: u8, b: u8) -> windows::Win32::Foundation::COLORREF {
            windows::Win32::Foundation::COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
        }

        // 1. 图像下方：放置坐标 (深灰质感 #374151)
        let _ = SetTextColor(hdc, rgb_colorref(55, 65, 81));
        let pos_str = format!("坐标: ({}, {})", pt.x, pt.y);
        let pos_utf16: Vec<u16> = pos_str.encode_utf16().collect();
        let _ = TextOutW(hdc, text_x, rect.y + 112, &pos_utf16);

        // 2. 坐标下方：显示颜色值 (色块在 x+12..x+24，文字在 x+28，深墨色 #111827，宽裕不超出)
        let _ = SetTextColor(hdc, rgb_colorref(17, 24, 39));
        let color_str = format!("{} ({}, {}, {})", hex, color.r, color.g, color.b);
        let color_utf16: Vec<u16> = color_str.encode_utf16().collect();
        let _ = TextOutW(hdc, text_x + 16, rect.y + 133, &color_utf16);

        // 3. 颜色值下方：显示按Ctrl+c复制颜色 (中性辅助灰 #6B7280)
        let _ = SetTextColor(hdc, rgb_colorref(107, 114, 128));
        let hint_str = "按 Ctrl+C 复制颜色";
        let hint_utf16: Vec<u16> = hint_str.encode_utf16().collect();
        let _ = TextOutW(hdc, text_x, rect.y + 155, &hint_utf16);

        SelectObject(hdc, old_font);
        let _ = DeleteObject(hfont);
    }

    /// 在指定按钮上方绘制微信同款功能提示气泡（黑底白字圆角微阴影）
    unsafe fn draw_button_tooltip(
        hdc: windows::Win32::Graphics::Gdi::HDC,
        tip_text: &str,
        btn_rect: Rect,
        screen_w: i32,
        _screen_h: i32,
    ) {
        use windows::Win32::Graphics::Gdi::*;

        let hfont = CreateFontW(
            -12, // 12px
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            windows::core::w!("Microsoft YaHei"),
        );
        let old_font = SelectObject(hdc, hfont);

        let mut wide_text: Vec<u16> = tip_text.encode_utf16().chain(std::iter::once(0)).collect();
        let text_len = wide_text.len().saturating_sub(1);

        let mut calc_r = RECT::default();
        let _ = DrawTextW(hdc, &mut wide_text[..text_len], &mut calc_r, DT_CALCRECT | DT_NOPREFIX);

        let text_w = calc_r.right - calc_r.left;
        let text_h = calc_r.bottom - calc_r.top;

        let pad_h = 7;
        let pad_v = 4;
        let tip_w = text_w + pad_h * 2;
        let tip_h = text_h + pad_v * 2;

        let center_x = btn_rect.x + btn_rect.width / 2;
        let mut tip_x = center_x - tip_w / 2;
        // 优先显示在按钮上方 6px 处，若上方空间不足则显示在按钮下方
        let mut tip_y = btn_rect.y - tip_h - 6;
        if tip_y < 4 {
            tip_y = btn_rect.bottom() + 6;
        }

        if tip_x < 4 {
            tip_x = 4;
        }
        if tip_x + tip_w > screen_w - 4 {
            tip_x = screen_w - tip_w - 4;
        }

        // 绘制圆角暗色背景矩形 (墨黑 #1E2022)
        let rgn = CreateRoundRectRgn(tip_x, tip_y, tip_x + tip_w, tip_y + tip_h, 6, 6);
        let brush = CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x0022201E));
        let border_pen = CreatePen(PS_SOLID, 1, windows::Win32::Foundation::COLORREF(0x003A3836));

        let _ = FillRgn(hdc, rgn, brush);
        let _ = FrameRgn(hdc, rgn, brush, 1, 1);

        let _ = DeleteObject(brush);
        let _ = DeleteObject(border_pen);
        let _ = DeleteObject(rgn);

        // 绘制白色文字
        let _ = SetBkMode(hdc, BACKGROUND_MODE(1)); // TRANSPARENT
        let _ = SetTextColor(hdc, windows::Win32::Foundation::COLORREF(0x00FFFFFF));

        let mut draw_r = RECT {
            left: tip_x + pad_h,
            top: tip_y + pad_v,
            right: tip_x + pad_h + text_w,
            bottom: tip_y + pad_v + text_h,
        };
        let _ = DrawTextW(hdc, &mut wide_text[..text_len], &mut draw_r, DT_NOPREFIX);

        SelectObject(hdc, old_font);
        let _ = DeleteObject(hfont);
    }

    /// 弹出 Windows 原生另存为文件对话框，由用户手动选择保存路径与文件名
    pub fn prompt_save_file_dialog(owner_hwnd: HWND, default_filename: &str) -> Option<std::path::PathBuf> {
        let mut file_buf: [u16; 512] = [0; 512];
        let def_wide: Vec<u16> = default_filename.encode_utf16().collect();
        for (i, &ch) in def_wide.iter().take(file_buf.len() - 1).enumerate() {
            file_buf[i] = ch;
        }

        // 构造过滤器："PNG 图片 (*.png)\0*.png\0所有文件 (*.*)\0*.*\0\0"
        let filter: Vec<u16> = "PNG 图片 (*.png)\0*.png\0所有文件 (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();

        let title: Vec<u16> = "保存截图为\0".encode_utf16().collect();
        let def_ext: Vec<u16> = "png\0".encode_utf16().collect();

        let mut ofn = OPENFILENAMEW::default();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = owner_hwnd;
        ofn.lpstrFilter = windows::core::PCWSTR(filter.as_ptr());
        ofn.nFilterIndex = 1;
        ofn.lpstrFile = windows::core::PWSTR(file_buf.as_mut_ptr());
        ofn.nMaxFile = file_buf.len() as u32;
        ofn.lpstrTitle = windows::core::PCWSTR(title.as_ptr());
        ofn.lpstrDefExt = windows::core::PCWSTR(def_ext.as_ptr());
        ofn.Flags = OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR;

        unsafe {
            if GetSaveFileNameW(&mut ofn).as_bool() {
                let end_pos = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
                let chosen_str = String::from_utf16_lossy(&file_buf[..end_pos]);
                if !chosen_str.is_empty() {
                    return Some(std::path::PathBuf::from(chosen_str));
                }
            }
        }
        None
    }

    /// 将选区合成后的高质量截图存储为用户指定的本地文件
    pub fn save_image_to_file(buffer: &ScreenBuffer, rect: Rect, target_path: &std::path::Path) -> Result<()> {
        let w = rect.width as u32;
        let h = rect.height as u32;
        if w == 0 || h == 0 {
            anyhow::bail!("Invalid rect size");
        }

        let mut rgba_img = image::RgbaImage::new(w, h);
        let buf_stride = buffer.width as usize;

        for y in 0..h {
            let sy = rect.y + y as i32;
            for x in 0..w {
                let sx = rect.x + x as i32;
                if sx >= 0 && sy >= 0 && (sx as u32) < buffer.width && (sy as u32) < buffer.height {
                    let idx = ((sy as usize) * buf_stride + (sx as usize)) * 4;
                    let b = buffer.data[idx];
                    let g = buffer.data[idx + 1];
                    let r = buffer.data[idx + 2];
                    let a = buffer.data[idx + 3];
                    rgba_img.put_pixel(x, y, image::Rgba([r, g, b, a]));
                }
            }
        }

        rgba_img.save(target_path)?;
        info!("Image saved successfully to: {:?}", target_path);
        Ok(())
    }

    /// 将选区转换为 DynamicImage 供 OCR 识别使用
    pub fn crop_to_dynamic_image(buffer: &ScreenBuffer, rect: Rect) -> Option<image::DynamicImage> {
        let w = rect.width as u32;
        let h = rect.height as u32;
        if w == 0 || h == 0 {
            return None;
        }

        let mut rgba_img = image::RgbaImage::new(w, h);
        let buf_stride = buffer.width as usize;

        for y in 0..h {
            let sy = rect.y + y as i32;
            for x in 0..w {
                let sx = rect.x + x as i32;
                if sx >= 0 && sy >= 0 && (sx as u32) < buffer.width && (sy as u32) < buffer.height {
                    let idx = ((sy as usize) * buf_stride + (sx as usize)) * 4;
                    let b = buffer.data[idx];
                    let g = buffer.data[idx + 1];
                    let r = buffer.data[idx + 2];
                    let a = buffer.data[idx + 3];
                    rgba_img.put_pixel(x, y, image::Rgba([r, g, b, a]));
                }
            }
        }

        Some(image::DynamicImage::ImageRgba8(rgba_img))
    }

    /// 在选区中央绘制微信同款圆角加载胶囊浮层（支持“正在提取文字...”与“正在识别与翻译...”）
    unsafe fn draw_ocr_loading_overlay(hdc: windows::Win32::Graphics::Gdi::HDC, rect: Rect, loading_text: &str) {
        use windows::Win32::Foundation::{COLORREF, RECT};
        use windows::Win32::Graphics::Gdi::*;

        let center_x = rect.x + rect.width / 2;
        let center_y = rect.y + rect.height / 2;

        let toast_w = (loading_text.chars().count() as i32 * 14 + 48).max(160);
        let toast_h = 44;
        let left = center_x - toast_w / 2;
        let top = center_y - toast_h / 2;

        let bg_rgn = CreateRoundRectRgn(left, top, left + toast_w, top + toast_h, 12, 12);
        let brush = CreateSolidBrush(COLORREF(0x00181818)); // 高级暗黑底色
        let border_pen = CreatePen(PS_SOLID, 1, COLORREF(0x004A4A4A));

        let _ = FillRgn(hdc, bg_rgn, brush);
        let _ = FrameRgn(hdc, bg_rgn, brush, 1, 1);

        let hfont = CreateFontW(
            -14, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, windows::core::w!("Microsoft YaHei"),
        );
        let old_font = SelectObject(hdc, hfont);
        let _ = SetBkMode(hdc, BACKGROUND_MODE(1));
        let _ = SetTextColor(hdc, COLORREF(0x00FFFFFF));

        let mut text_u16: Vec<u16> = loading_text.encode_utf16().collect();
        let mut text_rect = RECT {
            left,
            top,
            right: left + toast_w,
            bottom: top + toast_h,
        };
        let _ = DrawTextW(
            hdc,
            &mut text_u16,
            &mut text_rect,
            DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_NOPREFIX,
        );

        SelectObject(hdc, old_font);
        let _ = DeleteObject(hfont);
        let _ = DeleteObject(brush);
        let _ = DeleteObject(border_pen);
        let _ = DeleteObject(bg_rgn);
    }

    /// 设置录屏时的高级镂空透明窗口区域：
    /// 仅保留选区外侧 3px 边框与浮动 HUD 工具条（倒计时额外保留中心圆盘），
    /// 选区内部与外部全部镂空透明且鼠标完全穿透（Pass-Through），用户可正常点击交互桌面应用！
    pub unsafe fn apply_recording_window_region(
        hwnd: HWND,
        rect: Rect,
        hud_rect: Rect,
        countdown_circle: Option<(Point, i32)>,
    ) {
        // 1. 选区外侧 3px 边框区域: outer - inner
        let outer_left = (rect.x - 3).max(0);
        let outer_top = (rect.y - 3).max(0);
        let outer_right = rect.right() + 3;
        let outer_bottom = rect.bottom() + 3;

        let rgn_outer = CreateRectRgn(outer_left, outer_top, outer_right, outer_bottom);
        let rgn_inner = CreateRectRgn(rect.x, rect.y, rect.right(), rect.bottom());
        let rgn_border = CreateRectRgn(0, 0, 0, 0);
        let _ = CombineRgn(rgn_border, rgn_outer, rgn_inner, RGN_DIFF);
        let _ = DeleteObject(rgn_outer);
        let _ = DeleteObject(rgn_inner);

        // 2. 录屏 HUD 控制浮条圆角区域
        let rgn_hud = CreateRoundRectRgn(
            hud_rect.x,
            hud_rect.y,
            hud_rect.right() + 1,
            hud_rect.bottom() + 1,
            14,
            14,
        );

        // 3. 组合边框与 HUD
        let rgn_total = CreateRectRgn(0, 0, 0, 0);
        let _ = CombineRgn(rgn_total, rgn_border, rgn_hud, RGN_OR);
        let _ = DeleteObject(rgn_border);
        let _ = DeleteObject(rgn_hud);

        // 4. 若处于倒计时中，叠加中心倒计时圆盘
        if let Some((center, radius)) = countdown_circle {
            let rgn_countdown = CreateRoundRectRgn(
                center.x - radius,
                center.y - radius,
                center.x + radius + 1,
                center.y + radius + 1,
                radius * 2,
                radius * 2,
            );
            let _ = CombineRgn(rgn_total, rgn_total, rgn_countdown, RGN_OR);
            let _ = DeleteObject(rgn_countdown);
        }

        // 5. 应用到当前窗口，系统接管 rgn_total 句柄生命周期
        let _ = SetWindowRgn(hwnd, rgn_total, true);

        // 6. 通知底层桌面刷新被镂空区域
        let _ = InvalidateRect(HWND::default(), None, true);
    }

    /// 重置窗口区域为全屏矩形（用于取消录屏或返回常规截图）
    pub unsafe fn reset_window_region(hwnd: HWND) {
        let _ = SetWindowRgn(hwnd, HRGN(std::ptr::null_mut()), true);
        let _ = InvalidateRect(HWND::default(), None, true);
    }

    /// 绘制录屏准备浮条各按钮文字
    unsafe fn draw_record_standby_text(
        hdc: windows::Win32::Graphics::Gdi::HDC,
        buttons: &[RecordBarButton],
    ) {
        use windows::Win32::Graphics::Gdi::*;
        let hfont = CreateFontW(
            -12, 0, 0, 0, 500, 0, 0, 0, 1, 0, 0, 5, 0,
            windows::core::w!("Microsoft YaHei UI"),
        );
        let old_font = SelectObject(hdc, hfont);
        let _ = SetBkMode(hdc, BACKGROUND_MODE(1));

        for btn in buttons {
            let text_color = if btn.id == RecordBarAction::StartRecord {
                COLORREF(0x00FFFFFF)
            } else if btn.is_active {
                COLORREF(0x002E6F40)
            } else {
                COLORREF(0x003C4043)
            };
            SetTextColor(hdc, text_color);

            let mut r = RECT {
                left: btn.rect.x,
                top: btn.rect.y,
                right: btn.rect.right(),
                bottom: btn.rect.bottom(),
            };
            let mut wide: Vec<u16> = btn.label.encode_utf16().chain(std::iter::once(0)).collect();
            let text_len = wide.len().saturating_sub(1);
            let _ = DrawTextW(hdc, &mut wide[..text_len], &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        }

        SelectObject(hdc, old_font);
        let _ = DeleteObject(hfont);
    }

    /// 绘制倒计时居中数字 (3, 2, 1)
    unsafe fn draw_countdown_text(
        hdc: windows::Win32::Graphics::Gdi::HDC,
        selection: Rect,
        count: u32,
    ) {
        use windows::Win32::Graphics::Gdi::*;
        let hfont = CreateFontW(
            -54, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0,
            windows::core::w!("Microsoft YaHei UI"),
        );
        let old_font = SelectObject(hdc, hfont);
        let _ = SetBkMode(hdc, BACKGROUND_MODE(1));
        SetTextColor(hdc, COLORREF(0x00FFFFFF));

        let cx = selection.x + selection.width / 2;
        let cy = selection.y + selection.height / 2;
        let mut r = RECT {
            left: cx - 40,
            top: cy - 40,
            right: cx + 40,
            bottom: cy + 40,
        };
        let text = count.to_string();
        let mut wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let text_len = wide.len().saturating_sub(1);
        let _ = DrawTextW(hdc, &mut wide[..text_len], &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

        SelectObject(hdc, old_font);
        let _ = DeleteObject(hfont);
    }

    /// 绘制录屏中微型 HUD 计时与按钮文字
    unsafe fn draw_recording_hud_text(
        hdc: windows::Win32::Graphics::Gdi::HDC,
        buttons: &[RecordBarButton],
        timer_rect: Rect,
        elapsed: &str,
    ) {
        use windows::Win32::Graphics::Gdi::*;
        let hfont_timer = CreateFontW(
            -13, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0,
            windows::core::w!("Segoe UI"),
        );
        let hfont_btn = CreateFontW(
            -12, 0, 0, 0, 500, 0, 0, 0, 1, 0, 0, 5, 0,
            windows::core::w!("Microsoft YaHei UI"),
        );

        let _ = SetBkMode(hdc, BACKGROUND_MODE(1));

        // 绘制计时文字
        let old_font = SelectObject(hdc, hfont_timer);
        SetTextColor(hdc, COLORREF(0x00FFFFFF));
        let mut tr = RECT {
            left: timer_rect.x + 18,
            top: timer_rect.y,
            right: timer_rect.right(),
            bottom: timer_rect.bottom(),
        };
        let mut wide_time: Vec<u16> = elapsed.encode_utf16().chain(std::iter::once(0)).collect();
        let time_len = wide_time.len().saturating_sub(1);
        let _ = DrawTextW(hdc, &mut wide_time[..time_len], &mut tr, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);

        // 绘制按钮文字
        SelectObject(hdc, hfont_btn);
        for btn in buttons {
            let text_color = if btn.id == RecordBarAction::StopRecord {
                COLORREF(0x00FFFFFF)
            } else {
                COLORREF(0x00D6D9DE)
            };
            SetTextColor(hdc, text_color);
            let mut r = RECT {
                left: btn.rect.x,
                top: btn.rect.y,
                right: btn.rect.right(),
                bottom: btn.rect.bottom(),
            };
            let mut wide: Vec<u16> = btn.label.encode_utf16().chain(std::iter::once(0)).collect();
            let text_len = wide.len().saturating_sub(1);
            let _ = DrawTextW(hdc, &mut wide[..text_len], &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        }

        SelectObject(hdc, old_font);
        let _ = DeleteObject(hfont_timer);
        let _ = DeleteObject(hfont_btn);
    }
}
