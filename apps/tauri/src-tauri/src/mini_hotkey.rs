//! 极简快传小窗全局快捷键管理（Windows RegisterHotKey / 跨平台兜底）

use std::sync::Mutex;

pub const DEFAULT_MINI_HOTKEY: &str = "Ctrl+`";

/// 标准化快捷键字符串格式，禁用/空值返回空字符串 ""
pub fn normalize_hotkey_string(s: &str) -> String {
    let clean = s.trim();
    if clean.is_empty()
        || clean.eq_ignore_ascii_case("none")
        || clean.eq_ignore_ascii_case("disabled")
        || clean == "禁用"
    {
        return String::new();
    }

    let mut has_ctrl = false;
    let mut has_alt = false;
    let mut has_shift = false;
    let mut has_win = false;
    let mut key_part: Option<String> = None;

    for part in clean.split('+').map(|p| p.trim()).filter(|p| !p.is_empty()) {
        let lower = part.to_ascii_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => has_ctrl = true,
            "alt" => has_alt = true,
            "shift" => has_shift = true,
            "win" | "windows" | "super" | "meta" => has_win = true,
            "`" | "~" | "·" | "backquote" | "grave" | "tilde" => {
                key_part = Some("`".to_string());
            }
            "space" => key_part = Some("Space".to_string()),
            "esc" | "escape" => key_part = Some("Esc".to_string()),
            "tab" => key_part = Some("Tab".to_string()),
            "insert" | "ins" => key_part = Some("Insert".to_string()),
            "delete" | "del" => key_part = Some("Delete".to_string()),
            "home" => key_part = Some("Home".to_string()),
            "end" => key_part = Some("End".to_string()),
            "pageup" | "pgup" => key_part = Some("PageUp".to_string()),
            "pagedown" | "pgdn" => key_part = Some("PageDown".to_string()),
            "printscreen" | "prtscn" | "snapshot" => key_part = Some("PrintScreen".to_string()),
            "-" | "=" | "[" | "]" | "\\" | ";" | "'" | "," | "." | "/" => {
                key_part = Some(part.to_string());
            }
            _ => {
                let upper = part.to_ascii_uppercase();
                if upper.len() == 1 && upper.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
                {
                    key_part = Some(upper);
                } else if upper.starts_with('F')
                    && upper.len() <= 3
                    && upper[1..].parse::<u32>().is_ok_and(|n| (1..=24).contains(&n))
                {
                    key_part = Some(upper);
                }
            }
        }
    }

    let Some(k) = key_part else {
        return String::new();
    };

    let mut out = Vec::new();
    if has_ctrl {
        out.push("Ctrl".to_string());
    }
    if has_alt {
        out.push("Alt".to_string());
    }
    if has_shift {
        out.push("Shift".to_string());
    }
    if has_win {
        out.push("Win".to_string());
    }
    out.push(k);
    out.join("+")
}

/// 从 Daemon 读取已保存的 mini_window_hotkey 配置
pub fn fetch_daemon_mini_hotkey(daemon_port: u16) -> Option<String> {
    use std::io::{Read, Write};
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;

    let addr = SocketAddr::from(([127, 0, 0, 1], daemon_port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(1500)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(1500)));

    let req = format!(
        "GET /api/v1/system/config HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
        daemon_port
    );
    stream.write_all(req.as_bytes()).ok()?;
    stream.flush().ok()?;

    let mut raw = String::new();
    stream.read_to_string(&mut raw).ok()?;

    let body = raw.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or(&raw);
    let start = body.find('{')?;
    let end = body.rfind('}')?;
    if end < start {
        return None;
    }

    let val: serde_json::Value = serde_json::from_str(&body[start..=end]).ok()?;
    val.get("data")
        .and_then(|d| d.get("mini_window_hotkey"))
        .and_then(|v| v.as_str())
        .map(|s| normalize_hotkey_string(s))
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::mpsc::{self, SyncSender};
    use std::sync::Arc;
    use std::time::Duration;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
        MOD_SHIFT, MOD_WIN,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW, TranslateMessage, MSG,
        PM_NOREMOVE, WM_HOTKEY, WM_QUIT, WM_USER,
    };

    const MINI_HOTKEY_ID: i32 = 0x8849;
    const WM_UPDATE_MINI_HOTKEY: u32 = WM_USER + 102;

    /// 解析快捷键字符串为 Win32 (modifiers, vk_code)
    pub fn parse_hotkey(s: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
        let norm = normalize_hotkey_string(s);
        if norm.is_empty() {
            return None;
        }

        let mut modifiers = 0u32;
        let mut vk_code = None;

        for part in norm.split('+').map(|p| p.trim()) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => modifiers |= MOD_CONTROL.0,
                "alt" => modifiers |= MOD_ALT.0,
                "shift" => modifiers |= MOD_SHIFT.0,
                "win" | "windows" | "super" | "meta" => modifiers |= MOD_WIN.0,
                "`" | "backquote" | "grave" | "tilde" => vk_code = Some(0xC0), // VK_OEM_3
                _ => {
                    let key_upper = part.to_ascii_uppercase();
                    match key_upper.as_str() {
                        s if s.len() == 1 => {
                            let ch = s.chars().next().unwrap();
                            if ch.is_ascii_alphanumeric() {
                                vk_code = Some(ch as u32);
                            } else {
                                vk_code = match ch {
                                    '-' => Some(0xBD),
                                    '=' => Some(0xBB),
                                    '[' => Some(0xDB),
                                    ']' => Some(0xDD),
                                    '\\' => Some(0xDC),
                                    ';' => Some(0xBA),
                                    '\'' => Some(0xDE),
                                    ',' => Some(0xBC),
                                    '.' => Some(0xBE),
                                    '/' => Some(0xBF),
                                    _ => None,
                                };
                            }
                        }
                        s if s.starts_with('F') && s.len() <= 3 => {
                            if let Ok(num) = s[1..].parse::<u32>() {
                                if (1..=24).contains(&num) {
                                    vk_code = Some(0x70 + (num - 1));
                                }
                            }
                        }
                        "SPACE" => vk_code = Some(0x20),
                        "ESC" | "ESCAPE" => vk_code = Some(0x1B),
                        "TAB" => vk_code = Some(0x09),
                        "INSERT" | "INS" => vk_code = Some(0x2D),
                        "DELETE" | "DEL" => vk_code = Some(0x2E),
                        "HOME" => vk_code = Some(0x24),
                        "END" => vk_code = Some(0x23),
                        "PAGEUP" | "PGUP" => vk_code = Some(0x21),
                        "PAGEDOWN" | "PGDN" => vk_code = Some(0x22),
                        "PRINTSCREEN" | "PRTSCN" | "SNAPSHOT" => vk_code = Some(0x2C),
                        _ => {}
                    }
                }
            }
        }

        vk_code.map(|vk| (HOT_KEY_MODIFIERS(modifiers | MOD_NOREPEAT.0), vk))
    }

    type PendingUpdate = (String, SyncSender<Result<String, String>>);

    pub struct MiniHotkeyManager {
        running: Arc<AtomicBool>,
        thread_id: Arc<AtomicU32>,
        current_hotkey: Arc<Mutex<String>>,
        pending_update: Arc<Mutex<Option<PendingUpdate>>>,
    }

    impl MiniHotkeyManager {
        pub fn new() -> Self {
            Self {
                running: Arc::new(AtomicBool::new(false)),
                thread_id: Arc::new(AtomicU32::new(0)),
                current_hotkey: Arc::new(Mutex::new(DEFAULT_MINI_HOTKEY.to_string())),
                pending_update: Arc::new(Mutex::new(None)),
            }
        }

        pub fn start(&self, app: tauri::AppHandle, initial_hotkey: String) {
            if self.running.swap(true, Ordering::SeqCst) {
                return;
            }

            let norm_initial = normalize_hotkey_string(&initial_hotkey);
            *self.current_hotkey.lock().unwrap() = norm_initial;

            let running = self.running.clone();
            let thread_id_cell = self.thread_id.clone();
            let current_hotkey_cell = self.current_hotkey.clone();
            let pending_update_cell = self.pending_update.clone();

            std::thread::Builder::new()
                .name("mini-hotkey-listener".to_string())
                .spawn(move || unsafe {
                    let tid = windows::Win32::System::Threading::GetCurrentThreadId();
                    let mut msg = MSG::default();
                    let _ = PeekMessageW(&mut msg, HWND(std::ptr::null_mut()), 0, 0, PM_NOREMOVE);
                    thread_id_cell.store(tid, Ordering::SeqCst);

                    let mut registered = false;
                    let init_hk = current_hotkey_cell.lock().unwrap().clone();
                    if let Some((mods, vk)) = parse_hotkey(&init_hk) {
                        if RegisterHotKey(HWND(std::ptr::null_mut()), MINI_HOTKEY_ID, mods, vk)
                            .is_ok()
                        {
                            log::info!("Global mini window hotkey registered: [{}]", init_hk);
                            registered = true;
                        } else {
                            log::warn!(
                                "Failed to register initial mini window hotkey [{}]",
                                init_hk
                            );
                        }
                    }

                    while running.load(Ordering::SeqCst) {
                        let res = GetMessageW(&mut msg, HWND(std::ptr::null_mut()), 0, 0);
                        if !res.as_bool() {
                            break;
                        }

                        if msg.message == WM_HOTKEY
                            && msg.wParam == WPARAM(MINI_HOTKEY_ID as usize)
                        {
                            crate::toggle_mini_window_inner(&app);
                        } else if msg.message == WM_UPDATE_MINI_HOTKEY {
                            let update_opt = pending_update_cell.lock().unwrap().take();
                            if let Some((desired_norm, reply_tx)) = update_opt {
                                if registered {
                                    let _ = UnregisterHotKey(
                                        HWND(std::ptr::null_mut()),
                                        MINI_HOTKEY_ID,
                                    );
                                    registered = false;
                                }

                                if desired_norm.is_empty() {
                                    *current_hotkey_cell.lock().unwrap() = String::new();
                                    let _ = reply_tx.send(Ok(String::new()));
                                } else if let Some((mods, vk)) = parse_hotkey(&desired_norm) {
                                    if RegisterHotKey(
                                        HWND(std::ptr::null_mut()),
                                        MINI_HOTKEY_ID,
                                        mods,
                                        vk,
                                    )
                                    .is_ok()
                                    {
                                        registered = true;
                                        *current_hotkey_cell.lock().unwrap() = desired_norm.clone();
                                        log::info!(
                                            "Updated global mini window hotkey to: [{}]",
                                            desired_norm
                                        );
                                        let _ = reply_tx.send(Ok(desired_norm));
                                    } else {
                                        // 注册失败时回滚旧热键，避免用户丢失原有可用快捷键
                                        let prev_hk = current_hotkey_cell.lock().unwrap().clone();
                                        if let Some((p_mods, p_vk)) = parse_hotkey(&prev_hk) {
                                            if RegisterHotKey(
                                                HWND(std::ptr::null_mut()),
                                                MINI_HOTKEY_ID,
                                                p_mods,
                                                p_vk,
                                            )
                                            .is_ok()
                                            {
                                                registered = true;
                                            }
                                        }
                                        let _ = reply_tx.send(Err(format!(
                                            "Failed to register hotkey: {}",
                                            desired_norm
                                        )));
                                    }
                                } else {
                                    let _ = reply_tx
                                        .send(Err(format!("Unsupported hotkey: {}", desired_norm)));
                                }
                            }
                        }

                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }

                    if registered {
                        let _ = UnregisterHotKey(HWND(std::ptr::null_mut()), MINI_HOTKEY_ID);
                    }
                    thread_id_cell.store(0, Ordering::SeqCst);
                })
                .ok();
        }

        pub fn update_hotkey(&self, new_hotkey: &str) -> Result<String, String> {
            let norm = normalize_hotkey_string(new_hotkey);
            if !norm.is_empty() && parse_hotkey(&norm).is_none() {
                return Err(format!("Unsupported hotkey: {}", new_hotkey));
            }

            let tid = self.thread_id.load(Ordering::SeqCst);
            if tid == 0 {
                *self.current_hotkey.lock().unwrap() = norm.clone();
                return Ok(norm);
            }

            let (tx, rx) = mpsc::sync_channel(1);
            *self.pending_update.lock().unwrap() = Some((norm, tx));
            unsafe {
                if PostThreadMessageW(tid, WM_UPDATE_MINI_HOTKEY, WPARAM(0), LPARAM(0)).is_err() {
                    let _ = self.pending_update.lock().unwrap().take();
                    return Err("Failed to dispatch hotkey update".to_string());
                }
            }

            rx.recv_timeout(Duration::from_millis(800))
                .map_err(|_| "Timed out waiting for hotkey update".to_string())?
        }

        pub fn get_hotkey(&self) -> String {
            self.current_hotkey.lock().unwrap().clone()
        }

        pub fn stop(&self) {
            self.running.store(false, Ordering::SeqCst);
            let tid = self.thread_id.load(Ordering::SeqCst);
            if tid > 0 {
                unsafe {
                    let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;

    pub struct MiniHotkeyManager {
        current_hotkey: Mutex<String>,
    }

    impl MiniHotkeyManager {
        pub fn new() -> Self {
            Self {
                current_hotkey: Mutex::new(DEFAULT_MINI_HOTKEY.to_string()),
            }
        }

        pub fn start(&self, _app: tauri::AppHandle, initial_hotkey: String) {
            *self.current_hotkey.lock().unwrap() = normalize_hotkey_string(&initial_hotkey);
        }

        pub fn update_hotkey(&self, new_hotkey: &str) -> Result<String, String> {
            let norm = normalize_hotkey_string(new_hotkey);
            *self.current_hotkey.lock().unwrap() = norm.clone();
            Ok(norm)
        }

        pub fn get_hotkey(&self) -> String {
            self.current_hotkey.lock().unwrap().clone()
        }

        pub fn stop(&self) {}
    }
}

pub use platform::MiniHotkeyManager;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_mini_hotkey_string() {
        assert_eq!(normalize_hotkey_string("ctrl+`"), "Ctrl+`");
        assert_eq!(normalize_hotkey_string("Ctrl + Backquote"), "Ctrl+`");
        assert_eq!(normalize_hotkey_string("ctrl+alt+m"), "Ctrl+Alt+M");
        assert_eq!(normalize_hotkey_string(""), "");
        assert_eq!(normalize_hotkey_string("禁用"), "");
    }

    #[cfg(windows)]
    #[test]
    fn test_parse_mini_hotkey_windows() {
        use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_CONTROL, MOD_NOREPEAT};

        let parsed = platform::parse_hotkey("Ctrl+`");
        assert!(parsed.is_some());
        let (mods, vk) = parsed.unwrap();
        assert_eq!(vk, 0xC0);
        assert!((mods.0 & MOD_CONTROL.0) != 0);
        assert!((mods.0 & MOD_NOREPEAT.0) != 0);

        assert!(platform::parse_hotkey("").is_none());
        assert!(platform::parse_hotkey("禁用").is_none());
    }
}
