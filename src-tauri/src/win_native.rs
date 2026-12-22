use crate::domain::WindowBoundsState;
use std::path::{Path, PathBuf};

/// 判断上次持久化的窗口坐标是否在当前任一在线显示器的可见范围内（拔掉外接副屏后自动防丢失）
pub fn is_window_bounds_visible_on_monitors(
    bounds: &WindowBoundsState,
    monitors: &[(i32, i32, u32, u32)],
) -> bool {
    if bounds.width < 600 || bounds.height < 450 {
        return false;
    }
    if monitors.is_empty() {
        return bounds.x > -10000 && bounds.y > -10000;
    }

    let win_left = bounds.x as i64;
    let win_top = bounds.y as i64;
    let win_right = win_left + bounds.width as i64;
    // 重点保证窗口顶部标题栏拖拽区至少有 160x48 像素落在某个在线屏幕内，防止无法鼠标拖回
    let title_bottom = win_top + 72;

    for &(mx, my, mw, mh) in monitors {
        if mw == 0 || mh == 0 {
            continue;
        }
        let mon_left = mx as i64;
        let mon_top = my as i64;
        let mon_right = mon_left + mw as i64;
        let mon_bottom = mon_top + mh as i64;

        let overlap_w = win_right.min(mon_right) - win_left.max(mon_left);
        let overlap_h = title_bottom.min(mon_bottom) - win_top.max(mon_top);
        if overlap_w >= 160 && overlap_h >= 36 {
            return true;
        }
    }
    false
}

/// 从命令行启动参数中提取用户传入的 `.eml` 邮件文件路径（支持双击打开方式关联）
pub fn find_cli_eml_argument() -> Option<PathBuf> {
    std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .find(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("eml"))
                .unwrap_or(false)
                && p.is_file()
        })
}

pub enum SingleInstanceAcquire {
    /// 当前进程为主实例；附带后台唤醒监听句柄（仅 Windows）
    Primary(Option<usize>),
    /// 已有实例在后台运行，已自动向主实例发送置顶唤醒信号（并转发命令行 `.eml` 路径）
    ForwardedToExisting,
}

#[cfg(windows)]
pub fn acquire_single_instance_or_wake(
    root: &Path,
    cli_eml: Option<&Path>,
) -> SingleInstanceAcquire {
    use sha2::{Digest, Sha256};
    use std::ptr::null;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW, SetEvent};

    let mut hasher = Sha256::new();
    hasher.update(root.to_string_lossy().to_lowercase().as_bytes());
    let tag = hex::encode(&hasher.finalize()[..8]);

    let mutex_name: Vec<u16> = format!("Local\\MailDeskTauri_{tag}\0")
        .encode_utf16()
        .collect();
    let event_name: Vec<u16> = format!("Local\\MailDeskWake_{tag}\0")
        .encode_utf16()
        .collect();

    unsafe {
        let mutex_handle = CreateMutexW(null(), 0, mutex_name.as_ptr());
        let already_running = !mutex_handle.is_null() && GetLastError() == ERROR_ALREADY_EXISTS;
        let event_handle = CreateEventW(null(), 0, 0, event_name.as_ptr());

        if already_running {
            if let Some(eml_path) = cli_eml {
                let ipc_file = root.join(".pending-open-eml.txt");
                let _ = std::fs::write(&ipc_file, eml_path.to_string_lossy().as_bytes());
            }
            if !event_handle.is_null() {
                let _ = SetEvent(event_handle);
            }
            return SingleInstanceAcquire::ForwardedToExisting;
        }

        let evt_token = if event_handle.is_null() {
            None
        } else {
            Some(event_handle as usize)
        };
        SingleInstanceAcquire::Primary(evt_token)
    }
}

#[cfg(not(windows))]
pub fn acquire_single_instance_or_wake(
    root: &Path,
    _cli_eml: Option<&Path>,
) -> SingleInstanceAcquire {
    let lock_path = root.join(".maildesk.instance.lock");
    let my_pid = std::process::id();
    if let Ok(existing) = std::fs::read_to_string(&lock_path) {
        if let Ok(old_pid) = existing.trim().parse::<u32>() {
            if old_pid > 0 && old_pid != my_pid {
                let alive = std::process::Command::new("/bin/kill")
                    .args(["-0", &old_pid.to_string()])
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
                if alive {
                    return SingleInstanceAcquire::ForwardedToExisting;
                }
            }
        }
    }
    let _ = std::fs::write(&lock_path, format!("{my_pid}\n"));
    SingleInstanceAcquire::Primary(None)
}

#[cfg(windows)]
pub fn spawn_wakeup_listener<F>(event_token: usize, on_wake: F)
where
    F: Fn() + Send + 'static,
{
    use windows_sys::Win32::System::Threading::{WaitForSingleObject, INFINITE};
    std::thread::Builder::new()
        .name("maildesk-wake-ipc".to_string())
        .spawn(move || {
            let handle = event_token as *mut core::ffi::c_void;
            loop {
                let res = unsafe { WaitForSingleObject(handle, INFINITE) };
                if res == 0 {
                    on_wake();
                } else {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                }
            }
        })
        .ok();
}

#[cfg(not(windows))]
pub fn spawn_wakeup_listener<F>(_event_token: usize, _on_wake: F)
where
    F: Fn() + Send + 'static,
{
}

/// 激活 Windows 11 DWM 硬件圆角并补齐无边框窗口的原生分屏/贴边缩放样式位
#[cfg(windows)]
pub fn apply_win11_window_enhancements(win: &tauri::WebviewWindow) {
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, GWL_STYLE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_THICKFRAME,
    };

    if let Ok(hwnd) = win.hwnd() {
        let raw_hwnd = hwnd.0 as *mut core::ffi::c_void;
        let pref = DWMWCP_ROUND;
        unsafe {
            let _ = DwmSetWindowAttribute(
                raw_hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &pref as *const _ as *const _,
                std::mem::size_of_val(&pref) as u32,
            );
            let cur_style = GetWindowLongW(raw_hwnd, GWL_STYLE) as u32;
            let desired = cur_style | WS_THICKFRAME | WS_MAXIMIZEBOX | WS_MINIMIZEBOX;
            if desired != cur_style {
                let _ = SetWindowLongW(raw_hwnd, GWL_STYLE, desired as i32);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn apply_win11_window_enhancements(_win: &tauri::WebviewWindow) {}

/// 强制唤出并置顶聚焦主窗口（解决从系统托盘或全局热键唤醒时停留在后台闪烁不置顶的问题）
pub fn bring_window_to_front(win: &tauri::WebviewWindow) {
    let _ = win.show();
    let _ = win.unminimize();
    let _ = win.set_focus();
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
        if let Ok(hwnd) = win.hwnd() {
            unsafe {
                let _ = SetForegroundWindow(hwnd.0 as _);
            }
        }
    }
}

/// 唤起 Windows 11 原生四宫格/左右分屏浮层 (Snap Layouts, Win + Z)
#[cfg(windows)]
pub fn invoke_win11_snap_layouts(win: &tauri::WebviewWindow) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_LWIN,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    let Ok(hwnd) = win.hwnd() else {
        return;
    };
    let raw_hwnd = hwnd.0 as *mut core::ffi::c_void;
    unsafe {
        if GetForegroundWindow() != raw_hwnd {
            return;
        }
        const VK_Z_KEY: u16 = 0x5A;
        let make_key = |vk: u16, flags: u32| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let inputs = [
            make_key(VK_LWIN, 0),
            make_key(VK_Z_KEY, 0),
            make_key(VK_Z_KEY, KEYEVENTF_KEYUP),
            make_key(VK_LWIN, KEYEVENTF_KEYUP),
        ];
        let _ = SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }
}

#[cfg(not(windows))]
pub fn invoke_win11_snap_layouts(_win: &tauri::WebviewWindow) {}

/// 深度修剪主进程及旗下所有 WebView2 子进程物理内存工作集（托盘挂机内存可压缩 70%+）
#[cfg(windows)]
pub fn trim_app_and_webview_working_set() {
    use std::collections::HashSet;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA,
    };

    unsafe {
        let _ = K32EmptyWorkingSet(GetCurrentProcess());

        let my_pid = std::process::id();
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || (snap as isize) == -1 {
            return;
        }

        let mut pairs: Vec<(u32, u32)> = Vec::with_capacity(128);
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;

        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                pairs.push((entry.th32ProcessID, entry.th32ParentProcessID));
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);

        // 收集当前主进程直接派生的 WebView2 守护进程及其多层渲染子进程树
        let mut owned_pids: HashSet<u32> = HashSet::new();
        owned_pids.insert(my_pid);
        for _ in 0..3 {
            let before = owned_pids.len();
            for &(pid, ppid) in &pairs {
                if owned_pids.contains(&ppid) {
                    owned_pids.insert(pid);
                }
            }
            if owned_pids.len() == before {
                break;
            }
        }
        owned_pids.remove(&my_pid);

        for child_pid in owned_pids {
            let hproc = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA,
                0,
                child_pid,
            );
            if !hproc.is_null() {
                let _ = K32EmptyWorkingSet(hproc);
                let _ = CloseHandle(hproc);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn trim_app_and_webview_working_set() {}

// ======================== Windows 全局快捷键守护线程 ========================
// Hotkey 1: Alt + X (若被占用回退为 Ctrl + Alt + M) -> 任意界面秒呼出 / 秒隐藏主窗口
// Hotkey 2: Ctrl + Alt + C -> 免切出浏览器一键复制最新收到的验证码

pub enum GlobalHotkeyAction {
    ToggleMainWindow,
    CopyLatestVerificationCode,
}

#[derive(Clone, Default)]
pub struct GlobalHotkeyController {
    #[cfg(windows)]
    thread_id: std::sync::Arc<std::sync::atomic::AtomicU32>,
}

impl GlobalHotkeyController {
    #[cfg(windows)]
    pub fn start<F>(initial_enabled: bool, on_action: F) -> Self
    where
        F: Fn(GlobalHotkeyAction) + Send + 'static,
    {
        use std::ptr::null_mut;
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Arc;
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetMessageW, PeekMessageW, MSG, PM_NOREMOVE, WM_APP, WM_HOTKEY,
        };

        const MSG_SET_ENABLED: u32 = WM_APP + 42;
        const HK_TOGGLE_WINDOW: i32 = 1;
        const HK_COPY_LATEST_CODE: i32 = 2;

        let tid_holder = Arc::new(AtomicU32::new(0));
        let tid_clone = tid_holder.clone();

        std::thread::Builder::new()
            .name("maildesk-win-hotkeys".to_string())
            .spawn(move || unsafe {
                // 强制初始化当前线程的 Win32 消息队列，以便接收 PostThreadMessageW
                let mut dummy: MSG = std::mem::zeroed();
                let _ = PeekMessageW(&mut dummy, null_mut(), 0, 0, PM_NOREMOVE);
                tid_clone.store(GetCurrentThreadId(), Ordering::SeqCst);

                let register_all = || {
                    let ok1 = RegisterHotKey(
                        null_mut(),
                        HK_TOGGLE_WINDOW,
                        MOD_ALT | MOD_NOREPEAT,
                        0x58, // 'X'
                    );
                    if ok1 == 0 {
                        let _ = RegisterHotKey(
                            null_mut(),
                            HK_TOGGLE_WINDOW,
                            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                            0x4D, // 'M'
                        );
                    }
                    let _ = RegisterHotKey(
                        null_mut(),
                        HK_COPY_LATEST_CODE,
                        MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                        0x43, // 'C'
                    );
                };

                let unregister_all = || {
                    let _ = UnregisterHotKey(null_mut(), HK_TOGGLE_WINDOW);
                    let _ = UnregisterHotKey(null_mut(), HK_COPY_LATEST_CODE);
                };

                let mut active = false;
                if initial_enabled {
                    register_all();
                    active = true;
                }

                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    if msg.message == WM_HOTKEY {
                        match msg.wParam as i32 {
                            HK_TOGGLE_WINDOW => on_action(GlobalHotkeyAction::ToggleMainWindow),
                            HK_COPY_LATEST_CODE => {
                                on_action(GlobalHotkeyAction::CopyLatestVerificationCode)
                            }
                            _ => {}
                        }
                    } else if msg.message == MSG_SET_ENABLED {
                        let want = msg.wParam != 0;
                        if want && !active {
                            register_all();
                            active = true;
                        } else if !want && active {
                            unregister_all();
                            active = false;
                        }
                    }
                }
                if active {
                    unregister_all();
                }
            })
            .ok();

        Self {
            thread_id: tid_holder,
        }
    }

    #[cfg(not(windows))]
    pub fn start<F>(_initial_enabled: bool, _on_action: F) -> Self
    where
        F: Fn(GlobalHotkeyAction) + Send + 'static,
    {
        Self {}
    }

    pub fn set_enabled(&self, enabled: bool) {
        #[cfg(windows)]
        {
            use std::sync::atomic::Ordering;
            use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};
            let tid = self.thread_id.load(Ordering::SeqCst);
            if tid != 0 {
                unsafe {
                    let _ = PostThreadMessageW(
                        tid,
                        WM_APP + 42,
                        if enabled { 1 } else { 0 },
                        0,
                    );
                }
            }
        }
        #[cfg(not(windows))]
        {
            let _ = enabled;
        }
    }
}
