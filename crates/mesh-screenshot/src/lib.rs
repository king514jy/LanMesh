pub mod core;
pub mod pal;

use anyhow::Result;
use std::sync::atomic::{AtomicBool, Ordering};

static IS_CAPTURING: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
pub type HotkeyListener = pal::windows::hotkey::WindowsHotkeyListener;

#[cfg(not(windows))]
pub struct DummyHotkeyListener;
#[cfg(not(windows))]
impl DummyHotkeyListener {
    pub fn get_current_hotkey(&self) -> String {
        "禁用".to_string()
    }
    pub fn update_hotkey(&self, _new: &str) -> Result<bool> {
        Ok(false)
    }
    pub fn stop(&self) {}
}
#[cfg(not(windows))]
pub type HotkeyListener = DummyHotkeyListener;

/// 触发一次截图会话
pub fn trigger_screenshot() -> Result<()> {
    #[cfg(windows)]
    {
        if IS_CAPTURING
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            tracing::info!("Screenshot session is already active, ignoring trigger.");
            return Ok(());
        }

        struct ResetGuard;
        impl Drop for ResetGuard {
            fn drop(&mut self) {
                IS_CAPTURING.store(false, Ordering::SeqCst);
            }
        }
        let _guard = ResetGuard;

        pal::windows::overlay::WindowsOverlay::start_session()
    }

    #[cfg(not(windows))]
    {
        anyhow::bail!("Currently desktop screenshot is implemented for Windows; macOS support will arrive in Phase 3.")
    }
}

/// 标准化热键字符串
pub fn normalize_hotkey(s: &str) -> String {
    #[cfg(windows)]
    {
        pal::windows::hotkey::normalize_hotkey_string(s)
    }
    #[cfg(not(windows))]
    {
        s.to_string()
    }
}

/// 注册后台全局快捷键 (支持自定义热键字符串，如 "Ctrl+Alt+A")
pub fn start_global_hotkey(initial_hotkey: Option<&str>) -> Result<HotkeyListener> {
    #[cfg(windows)]
    {
        let listener = pal::windows::hotkey::WindowsHotkeyListener::new(initial_hotkey);
        // 后台异步预热 OCR 引擎，提前完成 Session 构建，消除用户首次点击时的磁盘与内存初始化延迟
        std::thread::Builder::new()
            .name("ocr-prewarm".into())
            .spawn(|| {
                let _ = mesh_ocr::get_global_engine();
            })
            .ok();

        listener.start_listener(|| {
            // 在独立线程中调起截图窗口，避免阻塞热键消息循环
            std::thread::spawn(|| {
                if let Err(e) = trigger_screenshot() {
                    tracing::error!("Screenshot error: {:?}", e);
                }
            });
        })?;
        Ok(listener)
    }

    #[cfg(not(windows))]
    {
        anyhow::bail!("Global hotkey not implemented for this platform yet")
    }
}
