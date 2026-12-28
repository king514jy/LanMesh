use std::path::Path;
use tracing::{info, warn};

/// 激活已打开目标目录的文件资源管理器窗口；若尚未打开，则通过系统命令打开并（若为文件）高亮选中。
pub fn activate_or_open_folder<P: AsRef<Path>>(path: P) {
    let target = path.as_ref().to_path_buf();
    std::thread::spawn(move || {
        #[cfg(windows)]
        {
            if !try_activate_existing_explorer_window(&target) {
                fallback_open_in_explorer(&target);
            }
        }

        #[cfg(not(windows))]
        {
            fallback_open_in_explorer(&target);
        }
    });
}

#[cfg(windows)]
fn try_activate_existing_explorer_window(target: &Path) -> bool {
    use std::fs;
    use windows::core::{Interface, VARIANT};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{IShellWindows, ShellWindows};

    let target_dir = if target.is_dir() {
        target.to_path_buf()
    } else {
        target.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| target.to_path_buf())
    };

    let target_canon = fs::canonicalize(&target_dir).unwrap_or_else(|_| target_dir.clone());
    let target_str = target_canon.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase();

    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

        let result = (|| -> windows::core::Result<bool> {
            let shell_windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
            let count = shell_windows.Count()?;
            for i in 0..count {
                let variant = VARIANT::from(i);
                if let Ok(dispatch) = shell_windows.Item(&variant) {
                    if let Ok(browser) = dispatch.cast::<windows::Win32::UI::Shell::IWebBrowser2>() {
                        if let Ok(url_bstr) = browser.LocationURL() {
                            let url_str = url_bstr.to_string();
                            if let Ok(url) = url::Url::parse(&url_str) {
                                if let Ok(win_path) = url.to_file_path() {
                                    let win_canon = fs::canonicalize(&win_path).unwrap_or(win_path);
                                    let win_str = win_canon.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase();
                                    if win_str == target_str {
                                        if let Ok(hwnd_ptr) = browser.HWND() {
                                            if hwnd_ptr.0 != 0 {
                                                let hwnd = HWND(hwnd_ptr.0 as _);
                                                activate_hwnd(hwnd);
                                                info!("Found existing Explorer window for {:?}, brought to foreground", target_dir);
                                                return Ok(true);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Ok(false)
        })();

        let _ = CoUninitialize();

        match result {
            Ok(activated) => activated,
            Err(e) => {
                warn!("Failed to query IShellWindows: {:?}", e);
                false
            }
        }
    }
}

#[cfg(windows)]
unsafe fn activate_hwnd(hwnd: windows::Win32::Foundation::HWND) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic,
        SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };

    if IsIconic(hwnd).as_bool() {
        let _ = ShowWindow(hwnd, SW_RESTORE);
    } else {
        let _ = ShowWindow(hwnd, SW_SHOW);
    }

    let fore_hwnd = GetForegroundWindow();
    let cur_thread = GetCurrentThreadId();
    let fore_thread_id = GetWindowThreadProcessId(fore_hwnd, None);

    if cur_thread != fore_thread_id && fore_thread_id != 0 {
        let _ = AttachThreadInput(cur_thread, fore_thread_id, true);
        let _ = SetForegroundWindow(hwnd);
        let _ = BringWindowToTop(hwnd);
        let _ = AttachThreadInput(cur_thread, fore_thread_id, false);
    } else {
        let _ = SetForegroundWindow(hwnd);
        let _ = BringWindowToTop(hwnd);
    }
}

fn fallback_open_in_explorer(target: &Path) {
    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("explorer");
        if target.is_file() {
            cmd.arg(format!("/select,\"{}\"", target.display()));
        } else {
            cmd.arg(target);
        }
        if let Err(e) = cmd.spawn() {
            warn!("Failed to spawn explorer for {:?}: {}", target, e);
        }
    }

    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        if target.is_file() {
            cmd.arg("-R").arg(target);
        } else if target.is_dir() {
            cmd.arg(target);
        } else if let Some(parent) = target.parent().filter(|p| p.exists()) {
            cmd.arg(parent);
        } else {
            warn!("Cannot open non-existent path on macOS: {:?}", target);
            return;
        }
        if let Err(e) = cmd.spawn() {
            warn!("Failed to spawn open for {:?}: {}", target, e);
        }
    }

    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let dir = if target.is_file() {
            target.parent().unwrap_or(target)
        } else {
            target
        };
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}
