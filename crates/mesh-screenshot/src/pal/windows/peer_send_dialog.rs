use anyhow::Result;
use std::path::{Path, PathBuf};
use tracing::{error, info};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    FillRect, InvalidateRect, RoundRect, SelectObject, SetBkMode, SetTextColor, BACKGROUND_MODE,
    DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HFONT, PAINTSTRUCT, PS_SOLID,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
    GetMessageW, GetSystemMetrics, GetWindowLongPtrW, PostQuitMessage, RegisterClassW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
    CS_HREDRAW, CS_VREDRAW, GWLP_USERDATA, HMENU, HWND_TOPMOST, IDC_ARROW, MSG, SM_CXSCREEN,
    SM_CYSCREEN, SW_SHOW, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, WM_DESTROY, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_PAINT, WNDCLASSW, WS_CLIPCHILDREN, WS_EX_TOPMOST,
    WS_OVERLAPPEDWINDOW,
};

use crate::pal::windows::clipboard::WindowsClipboard;

const DIALOG_WIDTH: i32 = 460;
const DIALOG_HEIGHT: i32 = 380;

#[derive(serde::Deserialize, Clone, Debug)]
pub struct PeerItem {
    pub node_id: String,
    pub device_name: String,
    pub ip: String,
    pub port: u16,
    #[serde(default)]
    pub system: String,
}

#[derive(serde::Deserialize, Debug)]
struct ApiResponse<T> {
    #[allow(dead_code)]
    code: i32,
    data: Option<T>,
    #[allow(dead_code)]
    message: String,
}

struct DialogState {
    #[allow(dead_code)]
    parent_hwnd: HWND,
    file_path: PathBuf,
    peers: Vec<PeerItem>,
    is_scanning: bool,
    status_text: String,
    send_buttons: Vec<RECT>,
    btn_refresh: RECT,
    btn_copy_path: RECT,
    btn_close: RECT,
    hover_index: Option<usize>, // 0..n: send peer i, 100: refresh, 101: copy_path, 102: close
    font_title: HFONT,
    font_bold: HFONT,
    font_normal: HFONT,
    font_small: HFONT,
}

pub struct PeerSendDialog;

impl PeerSendDialog {
    /// 模态弹出设备选择与快传小窗
    pub fn show(parent: HWND, file_path: PathBuf) -> Result<()> {
        info!("呼出 LanMesh 局域网设备快传小窗: {:?}", file_path);

        unsafe {
            // 暂时禁用父窗口输入（模拟模态）
            let _ = EnableWindow(parent, false);

            let class_name = w!("LanMesh_Peer_Send_Dialog");
            let wnd_class = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(Self::wnd_proc),
                lpszClassName: class_name,
                hCursor: windows::Win32::UI::WindowsAndMessaging::LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
                hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(0 as _),
                ..Default::default()
            };

            RegisterClassW(&wnd_class);

            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let screen_h = GetSystemMetrics(SM_CYSCREEN);
            let x = (screen_w - DIALOG_WIDTH) / 2;
            let y = (screen_h - DIALOG_HEIGHT) / 2;

            let title = w!("发送录屏到设备 - LanMesh 局域网快传");
            let style = WS_OVERLAPPEDWINDOW
                & !windows::Win32::UI::WindowsAndMessaging::WS_MAXIMIZEBOX
                & !windows::Win32::UI::WindowsAndMessaging::WS_THICKFRAME
                | WS_CLIPCHILDREN;

            let hwnd = match CreateWindowExW(
                WS_EX_TOPMOST,
                class_name,
                title,
                style,
                x,
                y,
                DIALOG_WIDTH,
                DIALOG_HEIGHT,
                parent,
                HMENU(0 as _),
                GetModuleHandleW(None).unwrap_or_default(),
                None,
            ) {
                Ok(h) => h,
                Err(e) => {
                    error!("创建快传小窗失败: {:?}", e);
                    let _ = EnableWindow(parent, true);
                    return Err(anyhow::anyhow!("创建快传小窗失败: {:?}", e));
                }
            };

            let font_title = CreateFontW(
                -16, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0,
                w!("Microsoft YaHei UI"),
            );
            let font_bold = CreateFontW(
                -14, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0,
                w!("Microsoft YaHei UI"),
            );
            let font_normal = CreateFontW(
                -13, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0,
                w!("Microsoft YaHei UI"),
            );
            let font_small = CreateFontW(
                -11, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0,
                w!("Microsoft YaHei UI"),
            );

            let mut state = Box::new(DialogState {
                parent_hwnd: parent,
                file_path: file_path.clone(),
                peers: Vec::new(),
                is_scanning: true,
                status_text: "正在嗅探局域网内在线的 LanMesh 节点...".to_string(),
                send_buttons: Vec::new(),
                btn_refresh: RECT::default(),
                btn_copy_path: RECT::default(),
                btn_close: RECT::default(),
                hover_index: None,
                font_title,
                font_bold,
                font_normal,
                font_small,
            });

            // 首次探测在线设备
            state.peers = Self::fetch_peers();
            state.is_scanning = false;
            if state.peers.is_empty() {
                state.status_text = "📡 局域网暂无其它在线设备（请确认对端设备已开启 LanMesh）".to_string();
            } else {
                state.status_text = format!("✓ 发现 {} 台局域网在线设备，点击即可直连推送", state.peers.len());
            }

            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);

            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0, 0, 0, 0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND(0 as _), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            // 恢复父窗口可用状态
            let _ = EnableWindow(parent, true);
            let _ = SetForegroundWindow(parent);
        }

        Ok(())
    }

    pub fn fetch_peers() -> Vec<PeerItem> {
        let ports = [3928, 3929, 3930, 3931];
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_millis(600))
            .build()
            .ok();

        if let Some(cli) = client {
            for port in ports {
                let url = format!("http://127.0.0.1:{}/api/v1/peers", port);
                if let Ok(resp) = cli.get(&url).send() {
                    if let Ok(api_res) = resp.json::<ApiResponse<Vec<PeerItem>>>() {
                        if let Some(peers) = api_res.data {
                            if !peers.is_empty() {
                                return peers;
                            }
                        }
                    }
                }
            }
        }
        Vec::new()
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DialogState;

        match msg {
            WM_PAINT => {
                if !state_ptr.is_null() {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &mut ps);
                    let state = &mut *state_ptr;

                    let mut client = RECT::default();
                    let _ = GetClientRect(hwnd, &mut client);

                    // 1. 背景浅米白/浅灰 (#FAF9F6 / #F8FAFC)
                    let bg_brush = CreateSolidBrush(COLORREF(0x00FCFAF8));
                    FillRect(hdc, &client, bg_brush);
                    let _ = DeleteObject(bg_brush);

                    let _ = SetBkMode(hdc, BACKGROUND_MODE(1)); // TRANSPARENT

                    // 2. 头部标题区
                    let old_font = SelectObject(hdc, state.font_title);
                    SetTextColor(hdc, COLORREF(0x001E293B));
                    let mut title_r = RECT { left: 24, top: 18, right: client.right - 24, bottom: 42 };
                    let mut title_w: Vec<u16> = "🚀 发送录屏到设备 (LanMesh 快传)"
                        .encode_utf16().chain(std::iter::once(0)).collect();
                    let _ = DrawTextW(hdc, &mut title_w, &mut title_r, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);

                    // 3. 文件名与大小卡片
                    SelectObject(hdc, state.font_normal);
                    SetTextColor(hdc, COLORREF(0x0064748B));
                    let file_name = state.file_path.file_name().and_then(|n| n.to_str()).unwrap_or("recording.mp4");
                    let file_size_str = if let Ok(m) = std::fs::metadata(&state.file_path) {
                        format!("{:.2} MB", (m.len() as f64) / (1024.0 * 1024.0))
                    } else {
                        "未知大小".to_string()
                    };
                    let file_info = format!("待发送文件：{}  ({})", file_name, file_size_str);
                    let mut info_r = RECT { left: 24, top: 46, right: client.right - 24, bottom: 68 };
                    let mut info_w: Vec<u16> = file_info.encode_utf16().chain(std::iter::once(0)).collect();
                    let _ = DrawTextW(hdc, &mut info_w, &mut info_r, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);

                    // 4. 设备列表卡片区（y: 78 ~ 260）
                    state.send_buttons.clear();
                    if state.peers.is_empty() {
                        // 无设备占位卡片
                        let card_r = RECT { left: 24, top: 78, right: client.right - 24, bottom: 250 };
                        let card_brush = CreateSolidBrush(COLORREF(0x00FFFFFF));
                        let card_pen = CreatePen(PS_SOLID, 1, COLORREF(0x00E2E8F0));
                        let old_b = SelectObject(hdc, card_brush);
                        let old_p = SelectObject(hdc, card_pen);
                        let _ = RoundRect(hdc, card_r.left, card_r.top, card_r.right, card_r.bottom, 8, 8);
                        SelectObject(hdc, old_b);
                        SelectObject(hdc, old_p);
                        let _ = DeleteObject(card_brush);
                        let _ = DeleteObject(card_pen);

                        SelectObject(hdc, state.font_bold);
                        SetTextColor(hdc, COLORREF(0x00475569));
                        let mut empty_title_r = RECT { left: 32, top: 110, right: client.right - 32, bottom: 136 };
                        let mut empty_title_w: Vec<u16> = "📡 未检测到局域网其它在线设备"
                            .encode_utf16().chain(std::iter::once(0)).collect();
                        let _ = DrawTextW(hdc, &mut empty_title_w, &mut empty_title_r, DT_CENTER | DT_VCENTER | DT_NOPREFIX);

                        SelectObject(hdc, state.font_normal);
                        SetTextColor(hdc, COLORREF(0x0094A3B8));
                        let mut empty_hint_r = RECT { left: 32, top: 144, right: client.right - 32, bottom: 190 };
                        let mut empty_hint_w: Vec<u16> = "请确保接收端手机/电脑已连接同一局域网 WiFi，\n并已启动 LanMesh。点击下方【重新扫描】即可刷新。"
                            .encode_utf16().chain(std::iter::once(0)).collect();
                        let _ = DrawTextW(hdc, &mut empty_hint_w, &mut empty_hint_r, DT_CENTER | DT_NOPREFIX);

                        // 重新扫描按钮
                        state.btn_refresh = RECT { left: (client.right - 120) / 2, top: 200, right: (client.right + 120) / 2, bottom: 236 };
                        Self::draw_btn(hdc, state.btn_refresh, "🔄 重新扫描", state.hover_index == Some(100), true, state.font_normal);
                    } else {
                        // 绘制各设备卡片（最多展示 3 个）
                        state.btn_refresh = RECT::default();
                        for (idx, peer) in state.peers.iter().enumerate().take(3) {
                            let card_y = 78 + (idx as i32 * 56);
                            let card_r = RECT { left: 24, top: card_y, right: client.right - 24, bottom: card_y + 50 };

                            let is_hover = state.hover_index == Some(idx);
                            let card_bg = if is_hover { COLORREF(0x00F8FAFC) } else { COLORREF(0x00FFFFFF) };
                            let card_border = if is_hover { COLORREF(0x0094A3B8) } else { COLORREF(0x00E2E8F0) };

                            let card_brush = CreateSolidBrush(card_bg);
                            let card_pen = CreatePen(PS_SOLID, 1, card_border);
                            let old_b = SelectObject(hdc, card_brush);
                            let old_p = SelectObject(hdc, card_pen);
                            let _ = RoundRect(hdc, card_r.left, card_r.top, card_r.right, card_r.bottom, 8, 8);
                            SelectObject(hdc, old_b);
                            SelectObject(hdc, old_p);
                            let _ = DeleteObject(card_brush);
                            let _ = DeleteObject(card_pen);

                            // 设备图标 + 名称
                            SelectObject(hdc, state.font_bold);
                            SetTextColor(hdc, COLORREF(0x001E293B));
                            let icon = if peer.system.to_lowercase().contains("android") || peer.system.to_lowercase().contains("ios") {
                                "📱 "
                            } else {
                                "💻 "
                            };
                            let peer_title = format!("{}{}", icon, peer.device_name);
                            let mut pt_r = RECT { left: 36, top: card_y + 8, right: card_r.right - 90, bottom: card_y + 28 };
                            let mut pt_w: Vec<u16> = peer_title.encode_utf16().chain(std::iter::once(0)).collect();
                            let _ = DrawTextW(hdc, &mut pt_w, &mut pt_r, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);

                            // IP 端口
                            SelectObject(hdc, state.font_small);
                            SetTextColor(hdc, COLORREF(0x0094A3B8));
                            let ip_info = format!("{}:{}", peer.ip, peer.port);
                            let mut ip_r = RECT { left: 36, top: card_y + 28, right: card_r.right - 90, bottom: card_y + 44 };
                            let mut ip_w: Vec<u16> = ip_info.encode_utf16().chain(std::iter::once(0)).collect();
                            let _ = DrawTextW(hdc, &mut ip_w, &mut ip_r, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);

                            // 发送按钮
                            let send_btn_r = RECT { left: card_r.right - 80, top: card_y + 10, right: card_r.right - 12, bottom: card_y + 40 };
                            Self::draw_btn(hdc, send_btn_r, "发送", is_hover, true, state.font_normal);
                            state.send_buttons.push(send_btn_r);
                        }
                    }

                    // 5. 状态提示栏
                    SelectObject(hdc, state.font_normal);
                    SetTextColor(hdc, COLORREF(0x0016A34A));
                    let mut st_r = RECT { left: 24, top: 270, right: client.right - 24, bottom: 294 };
                    let mut st_w: Vec<u16> = state.status_text.encode_utf16().chain(std::iter::once(0)).collect();
                    let _ = DrawTextW(hdc, &mut st_w, &mut st_r, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);

                    // 6. 底部关闭与辅助按钮栏
                    let btn_y = client.bottom - 46;
                    state.btn_copy_path = RECT { left: 24, top: btn_y, right: 24 + 120, bottom: btn_y + 34 };
                    Self::draw_btn(hdc, state.btn_copy_path, "📋 复制文件路径", state.hover_index == Some(101), false, state.font_normal);

                    state.btn_close = RECT { left: client.right - 24 - 80, top: btn_y, right: client.right - 24, bottom: btn_y + 34 };
                    Self::draw_btn(hdc, state.btn_close, "关闭", state.hover_index == Some(102), false, state.font_normal);

                    SelectObject(hdc, old_font);
                    let _ = EndPaint(hwnd, &ps);
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if !state_ptr.is_null() {
                    let state = &mut *state_ptr;
                    let x = (lparam.0 & 0xFFFF) as i32;
                    let y = ((lparam.0 >> 16) & 0xFFFF) as i32;

                    let mut new_hover = None;
                    for (idx, btn) in state.send_buttons.iter().enumerate() {
                        if Self::pt_in_rect(btn, x, y) {
                            new_hover = Some(idx);
                            break;
                        }
                    }
                    if new_hover.is_none() {
                        if Self::pt_in_rect(&state.btn_refresh, x, y) {
                            new_hover = Some(100);
                        } else if Self::pt_in_rect(&state.btn_copy_path, x, y) {
                            new_hover = Some(101);
                        } else if Self::pt_in_rect(&state.btn_close, x, y) {
                            new_hover = Some(102);
                        }
                    }

                    if new_hover != state.hover_index {
                        state.hover_index = new_hover;
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                if !state_ptr.is_null() {
                    let state = &mut *state_ptr;
                    let x = (lparam.0 & 0xFFFF) as i32;
                    let y = ((lparam.0 >> 16) & 0xFFFF) as i32;

                    // 检查点击哪台设备的发送按钮
                    for (idx, btn) in state.send_buttons.iter().enumerate() {
                        if Self::pt_in_rect(btn, x, y) {
                            if let Some(target) = state.peers.get(idx).cloned() {
                                state.status_text = format!("正在直连推送给设备 [{}]...", target.device_name);
                                let _ = InvalidateRect(hwnd, None, false);

                                let file_path = state.file_path.clone();
                                let peer_name = target.device_name.clone();
                                let peer_ip = target.ip.clone();
                                let peer_port = target.port;

                                let res = std::thread::spawn(move || {
                                    Self::execute_transfer(&file_path, &peer_ip, peer_port)
                                }).join();

                                match res {
                                    Ok(Ok(())) => {
                                        state.status_text = format!("✓ 已成功推送给 [{}]！文件已投递完成。", peer_name);
                                    }
                                    Ok(Err(e)) => {
                                        state.status_text = format!("推送失败: {:?}", e);
                                    }
                                    Err(_) => {
                                        state.status_text = "推送线程异常".to_string();
                                    }
                                }
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                            return LRESULT(0);
                        }
                    }

                    // 刷新按钮
                    if Self::pt_in_rect(&state.btn_refresh, x, y) {
                        state.status_text = "正在重新扫描局域网节点...".to_string();
                        let _ = InvalidateRect(hwnd, None, false);
                        state.peers = Self::fetch_peers();
                        if state.peers.is_empty() {
                            state.status_text = "未发现新设备，请确保局域网开启了 LanMesh".to_string();
                        } else {
                            state.status_text = format!("✓ 发现 {} 台局域网在线设备！", state.peers.len());
                        }
                        let _ = InvalidateRect(hwnd, None, false);
                    } else if Self::pt_in_rect(&state.btn_copy_path, x, y) {
                        let _ = WindowsClipboard::copy_file(&state.file_path);
                        state.status_text = "✓ 文件已写入剪贴板，可直接在微信/QQ等应用中粘贴。".to_string();
                        let _ = InvalidateRect(hwnd, None, false);
                    } else if Self::pt_in_rect(&state.btn_close, x, y) {
                        let _ = DestroyWindow(hwnd);
                    }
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
                    let state = Box::from_raw(state_ptr);
                    let _ = DeleteObject(state.font_title);
                    let _ = DeleteObject(state.font_bold);
                    let _ = DeleteObject(state.font_normal);
                    let _ = DeleteObject(state.font_small);
                }
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    fn pt_in_rect(r: &RECT, x: i32, y: i32) -> bool {
        x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
    }

    /// 执行传输
    fn execute_transfer(file_path: &Path, target_ip: &str, target_port: u16) -> Result<()> {
        let ports = [3928, 3929, 3930, 3931];
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()?;

        for port in ports {
            let url = format!("http://127.0.0.1:{}/api/v1/transfers/send", port);
            let payload = serde_json::json!({
                "source_path": file_path.to_string_lossy().to_string(),
                "target_ips": [target_ip],
                "target_port": target_port,
                "relative_path": null
            });

            if let Ok(resp) = client.post(&url).json(&payload).send() {
                if resp.status().is_success() {
                    return Ok(());
                }
            }
        }

        Err(anyhow::anyhow!("未能连接到本地守护进程发送文件"))
    }

    unsafe fn draw_btn(
        hdc: windows::Win32::Graphics::Gdi::HDC,
        r: RECT,
        text: &str,
        is_hover: bool,
        is_primary: bool,
        font: HFONT,
    ) {
        let (bg_color, border_color, text_color) = if is_primary {
            if is_hover {
                (COLORREF(0x0015803D), COLORREF(0x00166534), COLORREF(0x00FFFFFF))
            } else {
                (COLORREF(0x0016A34A), COLORREF(0x0015803D), COLORREF(0x00FFFFFF))
            }
        } else if is_hover {
            (COLORREF(0x00F1F5F9), COLORREF(0x0094A3B8), COLORREF(0x000F172A))
        } else {
            (COLORREF(0x00FFFFFF), COLORREF(0x00CBD5E1), COLORREF(0x00334155))
        };

        let brush = CreateSolidBrush(bg_color);
        let pen = CreatePen(PS_SOLID, 1, border_color);
        let old_brush = SelectObject(hdc, brush);
        let old_pen = SelectObject(hdc, pen);

        let _ = RoundRect(hdc, r.left, r.top, r.right, r.bottom, 6, 6);

        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(brush);
        let _ = DeleteObject(pen);

        let old_font = SelectObject(hdc, font);
        SetBkMode(hdc, BACKGROUND_MODE(1));
        SetTextColor(hdc, text_color);
        let mut btn_r = r;
        let mut wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = DrawTextW(hdc, &mut wide, &mut btn_r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(hdc, old_font);
    }
}
