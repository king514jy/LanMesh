use anyhow::Result;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use tracing::{info, warn};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW, TranslateMessage, MSG,
    PM_NOREMOVE, WM_HOTKEY, WM_QUIT, WM_USER,
};

pub const DEFAULT_HOTKEY_ID: i32 = 0x8848;
pub const DEFAULT_HOTKEY_STR: &str = "Ctrl+Alt+A";
const WM_UPDATE_HOTKEY: u32 = WM_USER + 101;

/// 解析快捷键字符串，返回 (modifiers, vk_code)
pub fn parse_hotkey(s: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let clean = s.trim();
    if clean.is_empty()
        || clean.eq_ignore_ascii_case("none")
        || clean.eq_ignore_ascii_case("disabled")
        || clean == "禁用"
    {
        return None;
    }

    let mut modifiers = 0u32;
    let mut vk_code = None;

    let parts: Vec<&str> = clean.split('+').map(|p| p.trim()).collect();
    for part in parts {
        let lower = part.to_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => modifiers |= MOD_CONTROL.0,
            "alt" => modifiers |= MOD_ALT.0,
            "shift" => modifiers |= MOD_SHIFT.0,
            "win" | "windows" | "super" | "meta" => modifiers |= MOD_WIN.0,
            _ => {
                let key_upper = part.to_ascii_uppercase();
                let key_str = key_upper.as_str();
                if key_str.len() == 1 {
                    let ch = key_str.chars().next().unwrap();
                    if ch.is_ascii_alphanumeric() {
                        vk_code = Some(ch as u32);
                    }
                } else if key_str.starts_with('F') && key_str.len() <= 3 {
                    if let Ok(num) = key_str[1..].parse::<u32>() {
                        if (1..=24).contains(&num) {
                            vk_code = Some(0x70 + (num - 1)); // VK_F1 = 0x70
                        }
                    }
                } else {
                    match key_str {
                        "PRINTSCREEN" | "PRTSCN" | "SNAPSHOT" => vk_code = Some(0x2C),
                        "SPACE" => vk_code = Some(0x20),
                        "ESC" | "ESCAPE" => vk_code = Some(0x1B),
                        "TAB" => vk_code = Some(0x09),
                        "INSERT" | "INS" => vk_code = Some(0x2D),
                        "DELETE" | "DEL" => vk_code = Some(0x2E),
                        "HOME" => vk_code = Some(0x24),
                        "END" => vk_code = Some(0x23),
                        "PAGEUP" | "PGUP" => vk_code = Some(0x21),
                        "PAGEDOWN" | "PGDN" => vk_code = Some(0x22),
                        _ => {}
                    }
                }
            }
        }
    }

    if let Some(vk) = vk_code {
        Some((HOT_KEY_MODIFIERS(modifiers | MOD_NOREPEAT.0), vk))
    } else {
        None
    }
}

/// 标准化快捷键字符串格式
pub fn normalize_hotkey_string(s: &str) -> String {
    let clean = s.trim();
    if clean.is_empty()
        || clean.eq_ignore_ascii_case("none")
        || clean.eq_ignore_ascii_case("disabled")
        || clean == "禁用"
    {
        return "禁用".to_string();
    }

    let mut parts_out = Vec::new();
    let parts: Vec<&str> = clean.split('+').map(|p| p.trim()).collect();
    let mut key_part = None;

    for part in parts {
        let lower = part.to_lowercase();
        match lower.as_str() {
            "ctrl" | "control" => {
                if !parts_out.contains(&"Ctrl") {
                    parts_out.push("Ctrl");
                }
            }
            "alt" => {
                if !parts_out.contains(&"Alt") {
                    parts_out.push("Alt");
                }
            }
            "shift" => {
                if !parts_out.contains(&"Shift") {
                    parts_out.push("Shift");
                }
            }
            "win" | "windows" | "super" | "meta" => {
                if !parts_out.contains(&"Win") {
                    parts_out.push("Win");
                }
            }
            _ => {
                key_part = Some(part.to_ascii_uppercase());
            }
        }
    }

    if let Some(k) = key_part {
        parts_out.push(&k);
        parts_out.join("+")
    } else {
        DEFAULT_HOTKEY_STR.to_string()
    }
}

pub struct WindowsHotkeyListener {
    running: Arc<AtomicBool>,
    thread_id: Arc<AtomicU32>,
    current_hotkey: Arc<Mutex<String>>,
}

impl WindowsHotkeyListener {
    pub fn new(initial_hotkey: Option<&str>) -> Self {
        let hotkey = initial_hotkey
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_HOTKEY_STR.to_string());

        Self {
            running: Arc::new(AtomicBool::new(false)),
            thread_id: Arc::new(AtomicU32::new(0)),
            current_hotkey: Arc::new(Mutex::new(hotkey)),
        }
    }

    /// 获取当前配置的热键字符串
    pub fn get_current_hotkey(&self) -> String {
        self.current_hotkey.lock().unwrap().clone()
    }

    /// 更新注册的热键
    pub fn update_hotkey(&self, new_hotkey: &str) -> Result<bool> {
        let norm = normalize_hotkey_string(new_hotkey);
        {
            let mut l = self.current_hotkey.lock().unwrap();
            *l = norm.clone();
        }

        let tid = self.thread_id.load(Ordering::SeqCst);
        if tid > 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_UPDATE_HOTKEY, WPARAM(0), LPARAM(0));
            }
        }
        Ok(true)
    }

    /// 在独立后台线程中启动热键事件监听
    pub fn start_listener<F>(&self, on_triggered: F) -> Result<()>
    where
        F: Fn() + Send + Sync + 'static,
    {
        let running = self.running.clone();
        running.store(true, Ordering::SeqCst);

        let thread_id_clone = self.thread_id.clone();
        let current_hotkey_clone = self.current_hotkey.clone();
        let callback = Arc::new(on_triggered);

        std::thread::spawn(move || unsafe {
            let thread_id = windows::Win32::System::Threading::GetCurrentThreadId();
            let mut msg = MSG::default();

            // 强制初始化当前线程的 Win32 消息队列
            let _ = PeekMessageW(&mut msg, HWND(std::ptr::null_mut()), 0, 0, PM_NOREMOVE);
            thread_id_clone.store(thread_id, Ordering::SeqCst);

            let mut registered = false;
            let initial = current_hotkey_clone.lock().unwrap().clone();
            if let Some((mods, vk)) = parse_hotkey(&initial) {
                let res = RegisterHotKey(HWND(std::ptr::null_mut()), DEFAULT_HOTKEY_ID, mods, vk);
                if res.is_ok() {
                    info!("Global screenshot hotkey registered: [{}]", initial);
                    registered = true;
                } else {
                    warn!(
                        "Failed to register initial screenshot hotkey [{}] (may already be bound)",
                        initial
                    );
                }
            }

            while running.load(Ordering::SeqCst) {
                let res = GetMessageW(&mut msg, HWND(std::ptr::null_mut()), 0, 0);
                if !res.as_bool() {
                    break;
                }

                if msg.message == WM_HOTKEY && msg.wParam == WPARAM(DEFAULT_HOTKEY_ID as usize) {
                    info!("Screenshot hotkey triggered!");
                    let cb = callback.clone();
                    cb();
                } else if msg.message == WM_UPDATE_HOTKEY {
                    if registered {
                        let _ = UnregisterHotKey(HWND(std::ptr::null_mut()), DEFAULT_HOTKEY_ID);
                        registered = false;
                    }
                    let hotkey_str = current_hotkey_clone.lock().unwrap().clone();
                    if let Some((mods, vk)) = parse_hotkey(&hotkey_str) {
                        let reg_res = RegisterHotKey(HWND(std::ptr::null_mut()), DEFAULT_HOTKEY_ID, mods, vk);
                        if reg_res.is_ok() {
                            info!("Updated global screenshot hotkey to: [{}]", hotkey_str);
                            registered = true;
                        } else {
                            warn!("Failed to register updated screenshot hotkey: [{}]", hotkey_str);
                        }
                    } else {
                        info!("Screenshot hotkey is disabled or unassigned");
                    }
                }

                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            if registered {
                let _ = UnregisterHotKey(HWND(std::ptr::null_mut()), DEFAULT_HOTKEY_ID);
            }
            info!("Global screenshot hotkey thread exited.");
        });

        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_hotkey_valid() {
        let parsed = parse_hotkey("Ctrl+Alt+A");
        assert!(parsed.is_some());
        let (mods, vk) = parsed.unwrap();
        assert_eq!(vk, 0x41);
        assert!((mods.0 & MOD_CONTROL.0) != 0);
        assert!((mods.0 & MOD_ALT.0) != 0);

        let parsed_f1 = parse_hotkey("F1");
        assert!(parsed_f1.is_some());
        let (_, vk_f1) = parsed_f1.unwrap();
        assert_eq!(vk_f1, 0x70);

        let parsed_wechat = parse_hotkey("Alt+A");
        assert!(parsed_wechat.is_some());

        let parsed_disabled = parse_hotkey("禁用");
        assert!(parsed_disabled.is_none());

        let parsed_empty = parse_hotkey("");
        assert!(parsed_empty.is_none());
    }

    #[test]
    fn test_normalize_hotkey_string() {
        assert_eq!(normalize_hotkey_string("ctrl+alt+a"), "Ctrl+Alt+A");
        assert_eq!(normalize_hotkey_string("alt + a"), "Alt+A");
        assert_eq!(normalize_hotkey_string("f1"), "F1");
        assert_eq!(normalize_hotkey_string("禁用"), "禁用");
    }
}
