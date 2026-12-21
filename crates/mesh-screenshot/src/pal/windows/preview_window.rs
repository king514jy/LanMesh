use anyhow::Result;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use tracing::{error, info};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HMODULE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    FillRect, GetTextExtentPoint32W, InvalidateRect, MoveToEx, LineTo, RoundRect, ScreenToClient,
    SelectObject, SetBkMode, SetDIBitsToDevice, SetTextAlign, SetTextColor, TextOutW,
    BACKGROUND_MODE, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, DT_CENTER,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HFONT, PAINTSTRUCT, PS_SOLID, TEXT_ALIGN_OPTIONS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::UI::Controls::Dialogs::{
    GetSaveFileNameW, OFN_EXPLORER, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, SetFocus, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, BringWindowToTop, CallNextHookEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyMenu, DestroyWindow, DispatchMessageW, GetAncestor, GetClientRect, GetCursorPos, GetMessageW,
    GetParent, GetSystemMetrics, GetWindowLongPtrW, KillTimer, LoadCursorW, MoveWindow,
    PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow, SetTimer,
    SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, ShowWindow, TrackPopupMenuEx, TranslateMessage,
    UnhookWindowsHookEx, WindowFromPoint, CS_HREDRAW, CS_VREDRAW, GA_ROOT, GWLP_USERDATA, HHOOK, HMENU,
    HWND_TOPMOST, IDC_ARROW, MF_SEPARATOR, MF_STRING, MSG, MSLLHOOKSTRUCT, SM_CXSCREEN,
    SM_CYSCREEN, SW_HIDE, SW_SHOW, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, TPM_LEFTALIGN, TPM_RETURNCMD,
    TPM_TOPALIGN, WH_MOUSE_LL, WM_APP, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SIZE, WM_TIMER, WNDCLASSW,
    WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_CHILD, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

use crate::core::geometry::Rect;
use crate::core::recorder::{
    export_animation, find_ffmpeg, probe_video_duration, AnimationFormat, ExportQuality,
};
use crate::core::renderer::SoftwareRenderer;
use crate::pal::traits::Color;
use crate::pal::windows::clipboard::WindowsClipboard;
use crate::pal::windows::drag_drop::WindowsDragDrop;
use crate::pal::windows::peer_send_dialog::PeerSendDialog;
use crate::pal::windows::toast::WindowsToast;

const WINDOW_WIDTH: i32 = 840;
const WINDOW_HEIGHT: i32 = 560;
const PROGRESS_BAR_HEIGHT: i32 = 28;
const BOTTOM_BAR_HEIGHT: i32 = 54;
const TIMER_PROGRESS_ID: usize = 1001;

const WM_APP_START_DRAG: u32 = WM_APP + 1;
const WM_APP_TOGGLE_PAUSE: u32 = WM_APP + 2;
const WM_APP_CONVERT_DONE: u32 = WM_APP + 3;

// 全局单例：用于低级鼠标钩子捕获视频区域拖拽与暂停
static ACTIVE_WINDOW_HWND: AtomicIsize = AtomicIsize::new(0);
static DRAG_ORIGIN: Mutex<Option<(i32, i32)>> = Mutex::new(None);

struct PreviewState {
    current_path: PathBuf,
    is_animation: bool,
    is_converting: bool,
    status_tip: Option<(String, std::time::Instant)>,
    player_hwnd: HWND,
    player_child: Option<std::process::Child>,
    mouse_hook: Option<HHOOK>,
    is_paused: Arc<AtomicBool>,
    duration_secs: f64,
    current_secs: f64,
    is_hovering_progress: bool,
    progress_bar_rect: RECT,
    // 底栏按钮：发送、保存、转GIF、复制、取消
    btn_send_peer: RECT,
    btn_save: RECT,
    btn_gif: RECT,
    btn_copy: RECT,
    btn_close: RECT,
    hover_index: Option<usize>, // 0: send_peer, 1: save, 2: gif, 3: copy, 4: close
    font_bold: HFONT,
    font_normal: HFONT,
    font_mono: HFONT,
}

pub struct WindowsRecordPreviewWindow;

impl WindowsRecordPreviewWindow {
    /// 弹出仿 QQ 录屏的高清即时回放与裁剪/导出工作台窗口（阻塞直到用户关闭窗体）
    pub fn show_modal(file_path: PathBuf, is_animation: bool, actual_duration: Option<f64>) -> Result<()> {
        info!("呼出录屏即时预览与导出窗口: {:?}, is_animation={}, actual_dur={:?}", file_path, is_animation, actual_duration);

        let handle = std::thread::spawn(move || {
            unsafe {
                let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                let _ = OleInitialize(None);

                // 1. 注册主窗口类
                let main_class_name = w!("LanMesh_Record_Preview_Window");
                let main_wnd_class = WNDCLASSW {
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(Self::main_wnd_proc),
                    lpszClassName: main_class_name,
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
                    hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(0 as _),
                    ..Default::default()
                };
                RegisterClassW(&main_wnd_class);

                let screen_w = GetSystemMetrics(SM_CXSCREEN);
                let screen_h = GetSystemMetrics(SM_CYSCREEN);
                let x = (screen_w - WINDOW_WIDTH) / 2;
                let y = (screen_h - WINDOW_HEIGHT) / 2;

                let title = w!("LanMesh 录屏完成 - 即时回放与导出");
                let window_style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;

                let hwnd = match CreateWindowExW(
                    WS_EX_TOPMOST,
                    main_class_name,
                    title,
                    window_style,
                    x,
                    y,
                    WINDOW_WIDTH,
                    WINDOW_HEIGHT,
                    HWND(0 as _),
                    HMENU(0 as _),
                    GetModuleHandleW(None).unwrap_or_default(),
                    None,
                ) {
                    Ok(h) => h,
                    Err(e) => {
                        error!("创建录屏预览主窗口失败: {:?}", e);
                        return;
                    }
                };

                let mut client = RECT::default();
                let _ = GetClientRect(hwnd, &mut client);

                // 顶格视频区域：从 (0, 0) 开始，占满整个上部
                let total_bottom_area = PROGRESS_BAR_HEIGHT + BOTTOM_BAR_HEIGHT;
                let video_w = client.right;
                let video_h = (client.bottom - total_bottom_area).max(100);

                let is_paused = Arc::new(AtomicBool::new(false));

                // 创建 MPV 专用挂载子窗口（无任何遮罩挡板，100% 原始透亮渲染）
                let player_hwnd = CreateWindowExW(
                    windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    windows::core::PCWSTR::null(),
                    WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                    0,
                    0,
                    video_w,
                    video_h,
                    hwnd,
                    HMENU(2001 as _),
                    GetModuleHandleW(None).unwrap_or_default(),
                    None,
                ).unwrap_or_default();

                // 启动内嵌硬件加速 MPV 播放器
                let player_child = Self::start_embedded_player(player_hwnd, &file_path);

                let font_bold = CreateFontW(
                    -14, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0,
                    w!("Microsoft YaHei UI"),
                );
                let font_normal = CreateFontW(
                    -14, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0,
                    w!("Microsoft YaHei UI"),
                );
                let font_mono = CreateFontW(
                    -12, 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0,
                    w!("Segoe UI"),
                );

                // 真实精准总时长计算：优先使用实测录制时长，其次用 FFmpeg 解析原子元数据
                let duration_secs = if let Some(d) = actual_duration.filter(|&d| d > 0.05) {
                    d
                } else if let Some(d) = probe_video_duration(&file_path) {
                    d
                } else {
                    Self::estimate_duration(&file_path)
                };
                info!("录屏即时预览确定播放真实总时长: {:.2}s", duration_secs);

                // 注册全局低级鼠标钩子，直接在 OS 层捕获视频区域的拖拽手势，完全无需上层遮罩挡板！
                ACTIVE_WINDOW_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
                *DRAG_ORIGIN.lock().unwrap() = None;

                let hook = SetWindowsHookExW(
                    WH_MOUSE_LL,
                    Some(Self::low_level_mouse_proc),
                    HMODULE(0 as _),
                    0,
                ).ok();

                let state = Box::new(PreviewState {
                    current_path: file_path,
                    is_animation,
                    is_converting: false,
                    status_tip: Some((
                        "✓ 录屏已就绪并已自动写入剪贴板".to_string(),
                        std::time::Instant::now() + std::time::Duration::from_secs(3),
                    )),
                    player_hwnd,
                    player_child,
                    mouse_hook: hook,
                    is_paused,
                    duration_secs,
                    current_secs: 0.0,
                    is_hovering_progress: false,
                    progress_bar_rect: RECT::default(),
                    btn_send_peer: RECT::default(),
                    btn_save: RECT::default(),
                    btn_gif: RECT::default(),
                    btn_copy: RECT::default(),
                    btn_close: RECT::default(),
                    hover_index: None,
                    font_bold,
                    font_normal,
                    font_mono,
                });

                SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);

                // 启动 100ms 刷新定时器
                let _ = SetTimer(hwnd, TIMER_PROGRESS_ID, 100, None);

                // 强制置顶并激活到最前台
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0, 0, 0, 0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = BringWindowToTop(hwnd);
                let _ = SetForegroundWindow(hwnd);
                let _ = SetFocus(hwnd);

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, HWND(0 as _), 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        });

        let _ = handle.join();
        Ok(())
    }

    /// 兼容旧接口异步呼出
    pub fn show(file_path: PathBuf, is_animation: bool) -> Result<()> {
        Self::show_modal(file_path, is_animation, None)
    }

    /// 预估视频时长保底
    fn estimate_duration(file_path: &Path) -> f64 {
        if let Ok(meta) = std::fs::metadata(file_path) {
            let bytes = meta.len() as f64;
            let est = (bytes / (2.0 * 1024.0 * 1024.0)).clamp(3.0, 120.0);
            return est;
        }
        8.0
    }

    /// 启动内嵌硬件加速 MPV 播放器
    fn start_embedded_player(player_hwnd: HWND, file_path: &Path) -> Option<std::process::Child> {
        if player_hwnd.0.is_null() {
            return None;
        }

        let mpv = Self::find_mpv()?;
        let wid_arg = format!("--wid={}", player_hwnd.0 as usize);

        let mut cmd = std::process::Command::new(mpv);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        cmd.arg(&wid_arg)
            .arg("--loop-file=inf")
            .arg("--hwdec=auto-safe")
            .arg("--osc=no")
            .arg("--osd-level=0")
            .arg("--input-default-bindings=no")
            .arg("--keep-open=yes")
            .arg("--force-window=yes")
            .arg(file_path);

        match cmd.spawn() {
            Ok(child) => {
                info!("成功启动内嵌 MPV 循环播放: pid={}", child.id());
                Some(child)
            }
            Err(e) => {
                error!("启动内嵌 MPV 失败: {:?}", e);
                None
            }
        }
    }

    pub fn find_mpv() -> Option<PathBuf> {
        let mut candidates = Vec::new();
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(parent) = exe_path.parent() {
                candidates.push(parent.join("bin").join("mpv").join("mpv.exe"));
                candidates.push(parent.join("bin").join("mpv.exe"));
                candidates.push(parent.join("mpv.exe"));
                candidates.push(parent.join("..").join("bin").join("mpv").join("mpv.exe"));
                candidates.push(parent.join("..").join("bin").join("mpv.exe"));
                candidates.push(parent.join("..").join("..").join("bin").join("mpv").join("mpv.exe"));
                candidates.push(parent.join("..").join("..").join("bin").join("mpv.exe"));
            }
        }
        candidates.push(PathBuf::from("bin/mpv/mpv.exe"));
        candidates.push(PathBuf::from("bin/mpv.exe"));
        candidates.push(PathBuf::from("../bin/mpv/mpv.exe"));
        candidates.push(PathBuf::from("../../bin/mpv/mpv.exe"));

        candidates.into_iter().find(|p| p.exists()).map(|p| {
            if p.is_relative() {
                std::env::current_dir().map(|d| d.join(&p)).unwrap_or(p)
            } else {
                p
            }
        })
    }

    /// 全局低级鼠标钩子过程：监听鼠标在录屏预览窗口视频区域的按下、拖拽与点击手势
    /// 优势：直接由 OS 级调度，无需在 MPV 上方覆盖任何窗口（彻底根除 Direct3D/DWM 白屏遮挡），
    /// 同时在检测到拖拽位移 > 4px 时，立即向主窗口 PostMessageW 派发启动原生 OLE DoDragDrop 拖拽。
    unsafe extern "system" fn low_level_mouse_proc(
        ncode: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if ncode >= 0 {
            let target_hwnd = HWND(ACTIVE_WINDOW_HWND.load(Ordering::SeqCst) as _);
            if !target_hwnd.0.is_null() {
                let hook_struct = &*(lparam.0 as *const MSLLHOOKSTRUCT);
                let screen_pt = hook_struct.pt;

                // 检查鼠标下方的窗口是否归属于预览主窗口（包括 MPV 宿主子窗口）
                let hit_hwnd = WindowFromPoint(screen_pt);
                let is_our_window = hit_hwnd == target_hwnd
                    || GetAncestor(hit_hwnd, GA_ROOT) == target_hwnd
                    || GetParent(hit_hwnd).unwrap_or_default() == target_hwnd;

                if is_our_window {
                    let state_ptr = GetWindowLongPtrW(target_hwnd, GWLP_USERDATA) as *mut PreviewState;
                    if !state_ptr.is_null() && (*state_ptr).is_converting {
                        return CallNextHookEx(None, ncode, wparam, lparam);
                    }

                    let mut client_pt = screen_pt;
                    let _ = ScreenToClient(target_hwnd, &mut client_pt);

                    let mut client_rect = RECT::default();
                    let _ = GetClientRect(target_hwnd, &mut client_rect);
                    let total_bottom_area = PROGRESS_BAR_HEIGHT + BOTTOM_BAR_HEIGHT;
                    let video_h = (client_rect.bottom - total_bottom_area).max(100);

                    let in_video = client_pt.x >= 0
                        && client_pt.x < client_rect.right
                        && client_pt.y >= 0
                        && client_pt.y < video_h;

                    let in_bottom_hint = client_pt.y >= (client_rect.bottom - BOTTOM_BAR_HEIGHT)
                        && client_pt.x < (client_rect.right - 440);

                    let msg = wparam.0 as u32;
                    match msg {
                        WM_LBUTTONDOWN => {
                            if in_video || in_bottom_hint {
                                *DRAG_ORIGIN.lock().unwrap() = Some((screen_pt.x, screen_pt.y));
                            }
                        }
                        WM_MOUSEMOVE => {
                            let is_lbutton_down = (GetAsyncKeyState(0x01) as u16 & 0x8000) != 0;
                            if is_lbutton_down {
                                let mut start_drag = false;
                                {
                                    let mut origin = DRAG_ORIGIN.lock().unwrap();
                                    if let Some((ox, oy)) = *origin {
                                        let dx = (screen_pt.x - ox).abs();
                                        let dy = (screen_pt.y - oy).abs();
                                        if dx > 4 || dy > 4 {
                                            *origin = None;
                                            start_drag = true;
                                        }
                                    }
                                }
                                if start_drag {
                                    info!("低级鼠标钩子检测到视频区域/底栏拖拽手势，派发 WM_APP_START_DRAG");
                                    let _ = PostMessageW(target_hwnd, WM_APP_START_DRAG, WPARAM(0), LPARAM(0));
                                }
                            } else {
                                *DRAG_ORIGIN.lock().unwrap() = None;
                            }
                        }
                        WM_LBUTTONUP => {
                            let had_click = DRAG_ORIGIN.lock().unwrap().take().is_some();
                            if had_click && in_video {
                                info!("低级鼠标钩子检测到视频区域单击手势，派发 WM_APP_TOGGLE_PAUSE");
                                let _ = PostMessageW(target_hwnd, WM_APP_TOGGLE_PAUSE, WPARAM(0), LPARAM(0));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        CallNextHookEx(None, ncode, wparam, lparam)
    }

    /// 主工作台窗口过程
    unsafe extern "system" fn main_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PreviewState;

        match msg {
            WM_APP_START_DRAG => {
                if !state_ptr.is_null() {
                    let state = &*state_ptr;
                    info!("主窗口收到 WM_APP_START_DRAG，在 UI 线程同步启动原生 OLE DoDragDrop: {:?}", state.current_path);
                    let _ = ReleaseCapture();
                    let _ = WindowsDragDrop::start_file_drag(&state.current_path);
                }
                LRESULT(0)
            }
            WM_APP_TOGGLE_PAUSE => {
                if !state_ptr.is_null() {
                    let state = &mut *state_ptr;
                    let cur = state.is_paused.load(Ordering::SeqCst);
                    state.is_paused.store(!cur, Ordering::SeqCst);
                    let _ = InvalidateRect(hwnd, Some(&state.progress_bar_rect), false);
                }
                LRESULT(0)
            }
            WM_APP_CONVERT_DONE => {
                if !state_ptr.is_null() {
                    let state = &mut *state_ptr;
                    state.is_converting = false;
                    let ptr = lparam.0 as *mut (PathBuf, bool, Option<String>);
                    if !ptr.is_null() {
                        let (out_dst, success, err_msg) = *Box::from_raw(ptr);
                        if success {
                            info!("动图格式转换并导出成功: {:?}", out_dst);
                            state.current_path = out_dst.clone();
                            state.is_animation = true;
                            let _ = WindowsClipboard::copy_file(&state.current_path);

                            let fname = out_dst.file_name().unwrap_or_default().to_string_lossy().to_string();
                            state.status_tip = Some((
                                format!("✓ 动图已成功生成至 {}，并已写入剪贴板", fname),
                                std::time::Instant::now() + std::time::Duration::from_secs(4),
                            ));
                            let _ = WindowsToast::show(&format!("✓ 动图已生成并保存至 {}", fname), Color::rgb(34, 197, 94));

                            // 重启 MPV 播放器回放新生成的动图
                            if let Some(mut old_child) = state.player_child.take() {
                                let _ = old_child.kill();
                                let _ = old_child.wait();
                            }
                            state.player_child = Self::start_embedded_player(state.player_hwnd, &state.current_path);
                        } else {
                            let reason = err_msg.unwrap_or_else(|| "未知错误".to_string());
                            error!("动图转换失败: {:?}, 详细错误: {}", out_dst, reason);
                            let tip = if reason.len() > 60 {
                                "⚠ 动图转换失败，详情请查看控制台日志".to_string()
                            } else {
                                format!("⚠ 动图转换失败: {}", reason)
                            };
                            state.status_tip = Some((
                                tip.clone(),
                                std::time::Instant::now() + std::time::Duration::from_secs(4),
                            ));
                            let _ = WindowsToast::show(&tip, Color::rgb(240, 92, 106));
                        }
                    }
                    let _ = ShowWindow(state.player_hwnd, SW_SHOW);
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_SIZE => {
                let width = (lparam.0 & 0xFFFF) as i32;
                let height = ((lparam.0 >> 16) & 0xFFFF) as i32;
                if !state_ptr.is_null() {
                    let state = &*state_ptr;
                    let total_bottom_area = PROGRESS_BAR_HEIGHT + BOTTOM_BAR_HEIGHT;
                    let video_h = (height - total_bottom_area).max(100);
                    if !state.player_hwnd.0.is_null() {
                        let _ = MoveWindow(state.player_hwnd, 0, 0, width, video_h, true);
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_TIMER => {
                if wparam.0 == TIMER_PROGRESS_ID && !state_ptr.is_null() {
                    let state = &mut *state_ptr;
                    if !state.is_paused.load(Ordering::SeqCst) {
                        state.current_secs += 0.1;
                        if state.current_secs >= state.duration_secs {
                            state.current_secs = 0.0;
                        }
                        let _ = InvalidateRect(hwnd, Some(&state.progress_bar_rect), false);
                    }
                    if let Some((_, expire)) = state.status_tip {
                        if std::time::Instant::now() >= expire {
                            state.status_tip = None;
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_PAINT => {
                if !state_ptr.is_null() {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &mut ps);
                    let state = &mut *state_ptr;

                    let mut client = RECT::default();
                    let _ = GetClientRect(hwnd, &mut client);

                    let total_bottom = PROGRESS_BAR_HEIGHT + BOTTOM_BAR_HEIGHT;
                    let progress_top = client.bottom - total_bottom;
                    let bar_top = client.bottom - BOTTOM_BAR_HEIGHT;

                    state.progress_bar_rect = RECT {
                        left: 0,
                        top: progress_top,
                        right: client.right,
                        bottom: bar_top,
                    };

                    if state.is_converting {
                        // 1. 顶格暗色背景遮罩（由于 MPV 子窗口被隐藏，此处平铺墨黑背景）
                        let top_rect = RECT { left: 0, top: 0, right: client.right, bottom: progress_top };
                        let top_brush = CreateSolidBrush(COLORREF(0x00190F0B)); // #0B0F19
                        FillRect(hdc, &top_rect, top_brush);
                        let _ = DeleteObject(top_brush);

                        // 2. 居中绘制高质感毛玻璃圆角 Loading 胶囊
                        let hud_w = 340;
                        let hud_h = 80;
                        let hud_x = (client.right - hud_w) / 2;
                        let hud_y = (progress_top - hud_h) / 2;

                        let mut hud_buf = vec![0u8; (hud_w * hud_h * 4) as usize];
                        let hud_bg = Color::rgba(15, 23, 42, 245); // Slate 900
                        let hud_border = Color::rgba(255, 255, 255, 50);
                        let hud_rect = Rect::new(0, 0, hud_w, hud_h);
                        SoftwareRenderer::draw_rounded_rect(&mut hud_buf, hud_w as u32, hud_h as u32, hud_rect, 12, hud_bg);
                        SoftwareRenderer::draw_rounded_rect_outline(&mut hud_buf, hud_w as u32, hud_h as u32, hud_rect, 12, hud_border);

                        let bmi = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: hud_w,
                                biHeight: -(hud_h as i32),
                                biPlanes: 1,
                                biBitCount: 32,
                                biCompression: BI_RGB.0,
                                ..Default::default()
                            },
                            ..Default::default()
                        };
                        let _ = SetDIBitsToDevice(
                            hdc,
                            hud_x,
                            hud_y,
                            hud_w as u32,
                            hud_h as u32,
                            0,
                            0,
                            0,
                            hud_h as u32,
                            hud_buf.as_ptr() as _,
                            &bmi,
                            DIB_RGB_COLORS,
                        );

                        // 3. 居中渲染 Loading 提示文字
                        SelectObject(hdc, state.font_bold);
                        SetBkMode(hdc, BACKGROUND_MODE(1));
                        SetTextColor(hdc, COLORREF(0x00FFFFFF));
                        let mut title_r = RECT { left: hud_x, top: hud_y + 16, right: hud_x + hud_w, bottom: hud_y + 42 };
                        let mut title_w: Vec<u16> = "⏳ 正在生成动图，请稍候...".encode_utf16().chain(std::iter::once(0)).collect();
                        let _ = DrawTextW(hdc, &mut title_w, &mut title_r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

                        SelectObject(hdc, state.font_normal);
                        SetTextColor(hdc, COLORREF(0x0094A3B8)); // Slate 400
                        let mut sub_r = RECT { left: hud_x, top: hud_y + 44, right: hud_x + hud_w, bottom: hud_y + 68 };
                        let mut sub_w: Vec<u16> = "FFmpeg 调色板高质量采样与压制中".encode_utf16().chain(std::iter::once(0)).collect();
                        let _ = DrawTextW(hdc, &mut sub_w, &mut sub_r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                    }

                    // ================= 1. 发光播放进度条 (高度 28px) =================
                    let prog_brush = CreateSolidBrush(COLORREF(0x00190F0B)); // #0B0F19 墨色
                    FillRect(hdc, &state.progress_bar_rect, prog_brush);
                    let _ = DeleteObject(prog_brush);

                    let _ = SetBkMode(hdc, BACKGROUND_MODE(1));

                    // 1.1 播放 / 暂停按钮图标
                    SelectObject(hdc, state.font_mono);
                    SetTextColor(hdc, COLORREF(0x00FFFFFF));
                    let is_paused = state.is_paused.load(Ordering::SeqCst);
                    let icon_text = if is_paused { "▶" } else { "⏸" };
                    let mut icon_r = RECT { left: 14, top: progress_top, right: 36, bottom: bar_top };
                    let mut icon_w: Vec<u16> = icon_text.encode_utf16().chain(std::iter::once(0)).collect();
                    let _ = DrawTextW(hdc, &mut icon_w, &mut icon_r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

                    // 1.2 当前时间文本
                    let cur_str = format!("{:02}:{:02}", (state.current_secs as i32) / 60, (state.current_secs as i32) % 60);
                    let mut cur_r = RECT { left: 40, top: progress_top, right: 84, bottom: bar_top };
                    let mut cur_w: Vec<u16> = cur_str.encode_utf16().chain(std::iter::once(0)).collect();
                    SetTextColor(hdc, COLORREF(0x0022C55E));
                    let _ = DrawTextW(hdc, &mut cur_w, &mut cur_r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

                    // 1.3 总时间文本
                    let dur_str = format!("{:02}:{:02}", (state.duration_secs as i32) / 60, (state.duration_secs as i32) % 60);
                    let dur_left = client.right - 58;
                    let mut dur_r = RECT { left: dur_left, top: progress_top, right: client.right - 12, bottom: bar_top };
                    let mut dur_w: Vec<u16> = dur_str.encode_utf16().chain(std::iter::once(0)).collect();
                    SetTextColor(hdc, COLORREF(0x0094A3B8));
                    let _ = DrawTextW(hdc, &mut dur_w, &mut dur_r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

                    // 1.4 中部进度滑槽
                    let track_x1 = 92;
                    let track_x2 = dur_left - 12;
                    let track_y = progress_top + 12;
                    let track_h = if state.is_hovering_progress { 6 } else { 4 };

                    let track_bg_r = RECT { left: track_x1, top: track_y, right: track_x2, bottom: track_y + track_h };
                    let track_brush = CreateSolidBrush(COLORREF(0x00334155));
                    let _ = RoundRect(hdc, track_bg_r.left, track_bg_r.top, track_bg_r.right, track_bg_r.bottom, 4, 4);
                    let _ = DeleteObject(track_brush);

                    let pct = (state.current_secs / state.duration_secs.max(0.1)).clamp(0.0, 1.0);
                    let fill_w = ((track_x2 - track_x1) as f64 * pct) as i32;
                    let fill_r = RECT { left: track_x1, top: track_y, right: track_x1 + fill_w, bottom: track_y + track_h };
                    let fill_brush = CreateSolidBrush(COLORREF(0x0022C55E));
                    let _ = RoundRect(hdc, fill_r.left, fill_r.top, fill_r.right, fill_r.bottom, 4, 4);
                    let _ = DeleteObject(fill_brush);

                    let thumb_x = track_x1 + fill_w;
                    let thumb_r = RECT { left: thumb_x - 5, top: track_y - 3, right: thumb_x + 5, bottom: track_y + track_h + 3 };
                    let thumb_brush = CreateSolidBrush(COLORREF(0x00FFFFFF));
                    let _ = RoundRect(hdc, thumb_r.left, thumb_r.top, thumb_r.right, thumb_r.bottom, 6, 6);
                    let _ = DeleteObject(thumb_brush);

                    // ================= 2. 底部操作工具栏 (高度 54px) =================
                    let bar_rect = RECT { left: 0, top: bar_top, right: client.right, bottom: client.bottom };
                    let bar_brush = CreateSolidBrush(COLORREF(0x00FCFAF8)); // #F8FAFC
                    FillRect(hdc, &bar_rect, bar_brush);
                    let _ = DeleteObject(bar_brush);

                    // 分割线
                    let line_pen = CreatePen(PS_SOLID, 1, COLORREF(0x00E2E8F0));
                    let old_pen = SelectObject(hdc, line_pen);
                    let _ = MoveToEx(hdc, 0, bar_top, None);
                    let _ = LineTo(hdc, client.right, bar_top);
                    SelectObject(hdc, old_pen);
                    let _ = DeleteObject(line_pen);

                    // 2.1 左侧提示信息（优先展示操作成功反馈，过期后恢复拖拽说明）
                    SelectObject(hdc, state.font_normal);
                    let mut hint_r = RECT { left: 20, top: bar_top, right: client.right - 440, bottom: client.bottom };
                    let hint_text = if let Some((ref tip, expire)) = state.status_tip {
                        if std::time::Instant::now() < expire {
                            SetTextColor(hdc, COLORREF(0x0016A34A)); // 高亮活力草木绿
                            tip.clone()
                        } else {
                            SetTextColor(hdc, COLORREF(0x0064748B)); // Slate 灰
                            "💡 按住画面可直接拖拽至微信/QQ/桌面".to_string()
                        }
                    } else {
                        SetTextColor(hdc, COLORREF(0x0064748B)); // Slate 灰
                        "💡 按住画面可直接拖拽至微信/QQ/桌面".to_string()
                    };
                    let mut hint_w: Vec<u16> = hint_text.encode_utf16().chain(std::iter::once(0)).collect();
                    let _ = DrawTextW(hdc, &mut hint_w, &mut hint_r, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);

                    // 2.2 右侧 5 个精简按钮：发送、保存、转GIF、复制、取消
                    let btn_y = bar_top + 9;
                    let btn_h = 36;
                    let btn_w = 76; // 统一规范宽度，保证文字绝对居中

                    // 从右往左排列（圆角无锯齿平滑渲染，文字绝对水平居中）
                    // 按钮 4: 取消 (靠最右侧，宽 76)
                    let close_r = client.right - 18;
                    let close_l = close_r - btn_w;
                    state.btn_close = RECT { left: close_l, top: btn_y, right: close_r, bottom: btn_y + btn_h };
                    Self::draw_button(hdc, state.btn_close, "取消", state.hover_index == Some(4), false, state.font_normal, None);

                    // 按钮 3: 复制 (主行动按钮，宽 76，高亮经典草木绿白字加粗)
                    let copy_r = close_l - 12;
                    let copy_l = copy_r - btn_w;
                    state.btn_copy = RECT { left: copy_l, top: btn_y, right: copy_r, bottom: btn_y + btn_h };
                    Self::draw_button(hdc, state.btn_copy, "复制", state.hover_index == Some(3), true, state.font_bold, None);

                    // 按钮 2: 转GIF (宽 76)
                    let gif_r = copy_l - 12;
                    let gif_l = gif_r - btn_w;
                    state.btn_gif = RECT { left: gif_l, top: btn_y, right: gif_r, bottom: btn_y + btn_h };
                    Self::draw_button(hdc, state.btn_gif, "转GIF", state.hover_index == Some(2), false, state.font_normal, None);

                    // 按钮 1: 保存 (宽 76)
                    let save_r = gif_l - 12;
                    let save_l = save_r - btn_w;
                    state.btn_save = RECT { left: save_l, top: btn_y, right: save_r, bottom: btn_y + btn_h };
                    Self::draw_button(hdc, state.btn_save, "保存", state.hover_index == Some(1), false, state.font_normal, None);

                    // 按钮 0: 发送 (宽 76)
                    let send_r = save_l - 12;
                    let send_l = send_r - btn_w;
                    state.btn_send_peer = RECT { left: send_l, top: btn_y, right: send_r, bottom: btn_y + btn_h };
                    Self::draw_button(hdc, state.btn_send_peer, "发送", state.hover_index == Some(0), false, state.font_normal, Some(Color::rgb(79, 70, 229)));

                    let _ = EndPaint(hwnd, &ps);
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if !state_ptr.is_null() {
                    let state = &mut *state_ptr;
                    if state.is_converting {
                        return LRESULT(0);
                    }
                    let x = (lparam.0 & 0xFFFF) as i32;
                    let y = ((lparam.0 >> 16) & 0xFFFF) as i32;

                    let hover_prog = Self::pt_in_rect(&state.progress_bar_rect, x, y);
                    if hover_prog != state.is_hovering_progress {
                        state.is_hovering_progress = hover_prog;
                        let _ = InvalidateRect(hwnd, Some(&state.progress_bar_rect), false);
                    }

                    let mut new_hover = None;
                    if Self::pt_in_rect(&state.btn_send_peer, x, y) {
                        new_hover = Some(0);
                    } else if Self::pt_in_rect(&state.btn_save, x, y) {
                        new_hover = Some(1);
                    } else if Self::pt_in_rect(&state.btn_gif, x, y) {
                        new_hover = Some(2);
                    } else if Self::pt_in_rect(&state.btn_copy, x, y) {
                        new_hover = Some(3);
                    } else if Self::pt_in_rect(&state.btn_close, x, y) {
                        new_hover = Some(4);
                    }

                    if new_hover != state.hover_index {
                        state.hover_index = new_hover;
                        let _ = InvalidateRect(hwnd, None, false);
                    }

                    // 底栏提示区支持直接拖出
                    if (wparam.0 & 0x0001) != 0 {
                        let mut drag_to_start = None;
                        {
                            let mut origin_lock = DRAG_ORIGIN.lock().unwrap();
                            if let Some((start_x, start_y)) = *origin_lock {
                                let dx = (x - start_x).abs();
                                let dy = (y - start_y).abs();
                                if dx > 4 || dy > 4 {
                                    *origin_lock = None;
                                    drag_to_start = Some(state.current_path.clone());
                                }
                            }
                        }
                        if let Some(file_path) = drag_to_start {
                            info!("底栏提示区捕获拖拽，在 UI 线程同步启动原生 OLE DoDragDrop 拖放: {:?}", file_path);
                            let _ = ReleaseCapture();
                            let _ = WindowsDragDrop::start_file_drag(&file_path);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                if !state_ptr.is_null() {
                    let state = &mut *state_ptr;
                    if state.is_converting {
                        return LRESULT(0);
                    }
                    let x = (lparam.0 & 0xFFFF) as i32;
                    let y = ((lparam.0 >> 16) & 0xFFFF) as i32;

                    // 1. 点击进度条区域：支持点击跳跃进度与点击暂停
                    if Self::pt_in_rect(&state.progress_bar_rect, x, y) {
                        if x < 40 {
                            let cur = state.is_paused.load(Ordering::SeqCst);
                            state.is_paused.store(!cur, Ordering::SeqCst);
                        } else if x >= 92 && x <= (state.progress_bar_rect.right - 70) {
                            let track_w = ((state.progress_bar_rect.right - 70) - 92).max(1) as f64;
                            let click_offset = (x - 92).max(0) as f64;
                            let pct = (click_offset / track_w).clamp(0.0, 1.0);
                            state.current_secs = state.duration_secs * pct;
                        }
                        let _ = InvalidateRect(hwnd, Some(&state.progress_bar_rect), false);
                        return LRESULT(0);
                    }

                    // 2. 底栏 5 个精简按钮
                    if Self::pt_in_rect(&state.btn_send_peer, x, y) {
                        let path = state.current_path.clone();
                        let _ = PeerSendDialog::show(hwnd, path);
                    } else if Self::pt_in_rect(&state.btn_save, x, y) {
                        if let Some(target) = Self::prompt_save_file(hwnd, &state.current_path, state.is_animation) {
                            if std::fs::copy(&state.current_path, &target).is_ok() {
                                let fname = target.file_name().unwrap_or_default().to_string_lossy().to_string();
                                info!("保存文件成功: {:?}", target);
                                state.status_tip = Some((
                                    format!("✓ 已成功保存至 {}", fname),
                                    std::time::Instant::now() + std::time::Duration::from_secs(4),
                                ));
                                let _ = WindowsToast::show("✓ 视频已成功保存", Color::rgb(34, 197, 94));
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        }
                    } else if Self::pt_in_rect(&state.btn_gif, x, y) {
                        Self::show_convert_menu(hwnd, state);
                    } else if Self::pt_in_rect(&state.btn_copy, x, y) {
                        match WindowsClipboard::copy_file(&state.current_path) {
                            Ok(()) => {
                                info!("复制按钮点击成功，已成功写入剪贴板: {:?}", state.current_path);
                                state.status_tip = Some((
                                    "✓ 已成功复制到剪贴板，可直接在微信/QQ中 Ctrl+V 粘贴".to_string(),
                                    std::time::Instant::now() + std::time::Duration::from_secs(4),
                                ));
                                let _ = WindowsToast::show("✓ 视频已成功复制到剪贴板", Color::rgb(34, 197, 94));
                            }
                            Err(e) => {
                                error!("复制到剪贴板失败: {:?}", e);
                                state.status_tip = Some((
                                    "⚠ 复制到剪贴板失败，请重试".to_string(),
                                    std::time::Instant::now() + std::time::Duration::from_secs(4),
                                ));
                                let _ = WindowsToast::show("⚠ 复制到剪贴板失败", Color::rgb(240, 92, 106));
                            }
                        }
                        let _ = InvalidateRect(hwnd, None, false);
                    } else if Self::pt_in_rect(&state.btn_close, x, y) {
                        let _ = DestroyWindow(hwnd);
                    } else {
                        // 3. 点击底栏说明区或空白区域：准备拖拽
                        let mut client = RECT::default();
                        let _ = GetClientRect(hwnd, &mut client);
                        if y >= (client.bottom - BOTTOM_BAR_HEIGHT) && x < (client.right - 440) {
                            SetCapture(hwnd);
                            *DRAG_ORIGIN.lock().unwrap() = Some((x, y));
                        }
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                *DRAG_ORIGIN.lock().unwrap() = None;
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
                let _ = KillTimer(hwnd, TIMER_PROGRESS_ID);
                *DRAG_ORIGIN.lock().unwrap() = None;
                ACTIVE_WINDOW_HWND.store(0, Ordering::SeqCst);

                if !state_ptr.is_null() {
                    let mut state = Box::from_raw(state_ptr);
                    if let Some(hook) = state.mouse_hook.take() {
                        let _ = UnhookWindowsHookEx(hook);
                    }
                    if let Some(mut child) = state.player_child.take() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                    let _ = DeleteObject(state.font_bold);
                    let _ = DeleteObject(state.font_normal);
                    let _ = DeleteObject(state.font_mono);
                }
                OleUninitialize();
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    /// 弹出动图格式与质量选择菜单（GIF 高清/紧凑 + WebP 动图 高清/紧凑）
    unsafe fn show_convert_menu(hwnd: HWND, state: &mut PreviewState) {
        let ffmpeg = match find_ffmpeg() {
            Some(f) => f,
            None => {
                error!("未检测到 FFmpeg 二进制，无法执行动图转换");
                return;
            }
        };

        let hmenu = match CreatePopupMenu() {
            Ok(m) => m,
            Err(_) => return,
        };

        let _ = AppendMenuW(hmenu, MF_STRING, 1, w!("🎞 高清 GIF (15fps · 调色板渲染)"));
        let _ = AppendMenuW(hmenu, MF_STRING, 2, w!("⚡ 紧凑 GIF (10fps · 表情包低体积)"));
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, windows::core::PCWSTR::null());
        let _ = AppendMenuW(hmenu, MF_STRING, 3, w!("🚀 超清 WebP 动图 (体积减半 · 画质无损)"));
        let _ = AppendMenuW(hmenu, MF_STRING, 4, w!("🎯 紧凑 WebP 动图 (极低体积 · 秒传)"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);

        let selected = TrackPopupMenuEx(
            hmenu,
            (TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD).0,
            pt.x,
            pt.y - 120,
            hwnd,
            None,
        );
        let _ = DestroyMenu(hmenu);

        if selected.0 > 0 {
            let (target_ext, format, quality) = match selected.0 {
                1 => ("gif", AnimationFormat::Gif, ExportQuality::High),
                2 => ("gif", AnimationFormat::Gif, ExportQuality::Compact),
                3 => ("webp", AnimationFormat::Webp, ExportQuality::High),
                4 => ("webp", AnimationFormat::Webp, ExportQuality::Compact),
                _ => return,
            };

            // 1. 弹出另存为对话框，让用户自由选择动图保存路径与文件名
            let out_dst = match Self::prompt_save_animation_file(hwnd, &state.current_path, target_ext) {
                Some(dst) => dst,
                None => {
                    info!("用户取消了动图保存目录选择");
                    return;
                }
            };

            // 2. 切换进入正在转换状态：隐藏播放器子窗口，触发 Loading HUD 居中展示
            state.is_converting = true;
            let _ = ShowWindow(state.player_hwnd, SW_HIDE);
            let _ = InvalidateRect(hwnd, None, false);

            // 3. 在后台独立工作线程异步执行 FFmpeg 压制，绝不卡死 UI 界面
            let hwnd_raw = hwnd.0 as isize;
            let src = state.current_path.clone();
            let ffmpeg = ffmpeg.clone();
            std::thread::spawn(move || {
                let res = export_animation(&ffmpeg, &src, format, quality, &out_dst);
                let (success, err_msg) = match res {
                    Ok(_) => (true, None),
                    Err(e) => {
                        error!("动图导出任务在工作线程中执行失败: {:#}", e);
                        (false, Some(format!("{:#}", e)))
                    }
                };
                let lparam = Box::into_raw(Box::new((out_dst, success, err_msg))) as isize;
                let _ = PostMessageW(HWND(hwnd_raw as _), WM_APP_CONVERT_DONE, WPARAM(0), LPARAM(lparam));
            });
        }
    }

    fn pt_in_rect(r: &RECT, x: i32, y: i32) -> bool {
        x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
    }

    /// 绘制现代极简圆角按钮（基于精确 SDF 亚像素无锯齿抗锯齿渲染，彻底消除锯齿，文字严格基线水平居中）
    unsafe fn draw_button(
        hdc: windows::Win32::Graphics::Gdi::HDC,
        r: RECT,
        text: &str,
        is_hover: bool,
        is_primary: bool,
        font: HFONT,
        accent_color: Option<Color>,
    ) {
        let btn_w = (r.right - r.left).max(1);
        let btn_h = (r.bottom - r.top).max(1);

        let (bg_color, border_color, text_color) = if is_primary {
            if is_hover {
                (Color::rgb(21, 128, 61), Color::rgb(22, 101, 52), COLORREF(0x00FFFFFF))
            } else {
                (Color::rgb(22, 163, 74), Color::rgb(21, 128, 61), COLORREF(0x00FFFFFF))
            }
        } else if let Some(accent) = accent_color {
            let accent_gdi = COLORREF(accent.r as u32 | ((accent.g as u32) << 8) | ((accent.b as u32) << 16));
            if is_hover {
                (Color::rgb(241, 245, 249), accent, accent_gdi)
            } else {
                (Color::WHITE, Color::rgb(203, 213, 225), accent_gdi)
            }
        } else if is_hover {
            (Color::rgb(241, 245, 249), Color::rgb(148, 163, 184), COLORREF(0x000F172A))
        } else {
            (Color::WHITE, Color::rgb(203, 213, 225), COLORREF(0x00334155))
        };

        // 1. 初始化底栏背景 (#F8FAFC) 的 32 位 RGBA 缓冲区
        let mut buf = vec![0u8; (btn_w * btn_h * 4) as usize];
        let bg_fill = [252u8, 250u8, 248u8, 255u8]; // #F8FAFC (BGRA: B=252, G=250, R=248, A=255)
        for chunk in buf.chunks_exact_mut(4) {
            chunk.copy_from_slice(&bg_fill);
        }

        // 2. 利用超高精度 SDF 算法绘制平滑抗锯齿圆角填充与描边（圆角 8px，彻底消除锯齿边缘）
        let btn_rect = Rect::new(0, 0, btn_w, btn_h);
        let radius = 8;
        SoftwareRenderer::draw_rounded_rect(&mut buf, btn_w as u32, btn_h as u32, btn_rect, radius, bg_color);
        SoftwareRenderer::draw_rounded_rect_outline(&mut buf, btn_w as u32, btn_h as u32, btn_rect, radius, border_color);

        // 3. 将抗锯齿位图推送到 GDI 设备上下文
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: btn_w,
                biHeight: -(btn_h as i32), // Top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let _ = SetDIBitsToDevice(
            hdc,
            r.left,
            r.top,
            btn_w as u32,
            btn_h as u32,
            0,
            0,
            0,
            btn_h as u32,
            buf.as_ptr() as _,
            &bmi,
            DIB_RGB_COLORS,
        );

        // 4. 在抗锯齿按钮之上绘制绝对居中文本
        let old_font = SelectObject(hdc, font);
        SetBkMode(hdc, BACKGROUND_MODE(1)); // TRANSPARENT
        SetTextColor(hdc, text_color);
        let _ = SetTextAlign(hdc, TEXT_ALIGN_OPTIONS(0));

        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut text_size = SIZE::default();
        let _ = GetTextExtentPoint32W(hdc, &wide, &mut text_size);

        let tx = r.left + (btn_w - text_size.cx) / 2;
        let ty = r.top + (btn_h - text_size.cy) / 2;
        let _ = TextOutW(hdc, tx, ty, &wide);
        SelectObject(hdc, old_font);
    }

    /// 弹出另存为对话框
    unsafe fn prompt_save_file(hwnd: HWND, _src: &Path, is_animation: bool) -> Option<PathBuf> {
        let mut file_buf = [0u16; 1024];
        let default_name = if is_animation { "lanmesh_recording.gif" } else { "lanmesh_recording.mp4" };
        let default_name_w: Vec<u16> = default_name.encode_utf16().chain(std::iter::once(0)).collect();
        file_buf[..default_name_w.len()].copy_from_slice(&default_name_w);

        let filter = if is_animation {
            w!("动图文件 (*.gif;*.webp)\0*.gif;*.webp\0GIF 动图 (*.gif)\0*.gif\0WebP 动图 (*.webp)\0*.webp\0所有文件 (*.*)\0*.*\0\0")
        } else {
            w!("MP4 视频文件 (*.mp4)\0*.mp4\0所有文件 (*.*)\0*.*\0\0")
        };
        let default_ext = if is_animation { w!("gif") } else { w!("mp4") };

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: hwnd,
            lpstrFilter: filter,
            lpstrFile: windows::core::PWSTR(file_buf.as_mut_ptr()),
            nMaxFile: file_buf.len() as u32,
            lpstrDefExt: default_ext,
            Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOCHANGEDIR,
            ..Default::default()
        };

        if GetSaveFileNameW(&mut ofn).as_bool() {
            let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
            let path_str = String::from_utf16_lossy(&file_buf[..len]);
            Some(PathBuf::from(path_str))
        } else {
            None
        }
    }

    /// 弹出动图导出另存为对话框，允许用户自由挑选存储目录与文件名
    unsafe fn prompt_save_animation_file(hwnd: HWND, src: &Path, target_ext: &str) -> Option<PathBuf> {
        let mut file_buf = [0u16; 1024];
        let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("lanmesh_recording");
        let default_name = format!("{}.{}", stem, target_ext);
        let default_name_w: Vec<u16> = default_name.encode_utf16().chain(std::iter::once(0)).collect();
        if default_name_w.len() <= file_buf.len() {
            file_buf[..default_name_w.len()].copy_from_slice(&default_name_w);
        }

        let filter = if target_ext == "gif" {
            w!("GIF 动图 (*.gif)\0*.gif\0所有文件 (*.*)\0*.*\0\0")
        } else {
            w!("WebP 动图 (*.webp)\0*.webp\0所有文件 (*.*)\0*.*\0\0")
        };
        let default_ext_w: Vec<u16> = target_ext.encode_utf16().chain(std::iter::once(0)).collect();

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: hwnd,
            lpstrFilter: filter,
            lpstrFile: windows::core::PWSTR(file_buf.as_mut_ptr()),
            nMaxFile: file_buf.len() as u32,
            lpstrDefExt: windows::core::PCWSTR(default_ext_w.as_ptr()),
            Flags: OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOCHANGEDIR,
            ..Default::default()
        };

        if GetSaveFileNameW(&mut ofn).as_bool() {
            let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
            let path_str = String::from_utf16_lossy(&file_buf[..len]);
            Some(PathBuf::from(path_str))
        } else {
            None
        }
    }
}
