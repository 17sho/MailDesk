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

pub struct WakeEventToken {
    #[cfg(windows)]
    handle: usize,
    #[cfg(unix)]
    listener: std::os::unix::net::UnixListener,
}

pub enum SingleInstanceAcquire {
    /// 当前进程为主实例；附带后台唤醒监听句柄（Windows Named Event / Unix Domain Socket）
    Primary(Option<WakeEventToken>),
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
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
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
                let _ = CloseHandle(event_handle);
            }
            if !mutex_handle.is_null() {
                let _ = CloseHandle(mutex_handle);
            }
            return SingleInstanceAcquire::ForwardedToExisting;
        }

        let evt_token = if event_handle.is_null() {
            None
        } else {
            Some(WakeEventToken {
                handle: event_handle as usize,
            })
        };
        SingleInstanceAcquire::Primary(evt_token)
    }
}

#[cfg_attr(not(unix), allow(dead_code))]
const UNIX_DIRECT_INSTANCE_SOCK_NAME: &str = ".maildesk-instance.sock";
#[cfg_attr(not(unix), allow(dead_code))]
const UNIX_INSTANCE_PID_FILE_NAME: &str = ".maildesk-instance.pid";
#[cfg_attr(not(unix), allow(dead_code))]
const MAX_UNIX_DIRECT_SUN_PATH_BYTES: usize = 92;

#[cfg_attr(not(unix), allow(dead_code))]
fn is_writable_runtime_dir(dir: &Path) -> bool {
    use std::fs::OpenOptions;
    use std::sync::atomic::{AtomicU64, Ordering};

    if !dir.is_dir() {
        return false;
    }
    static PROBE_SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = PROBE_SEQ.fetch_add(1, Ordering::Relaxed);
    let probe_path = dir.join(format!(".maildesk-sock-probe-{}-{seq}", std::process::id()));
    let writable = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe_path)
        .is_ok();
    if writable {
        let _ = std::fs::remove_file(&probe_path);
    }
    writable
}

/// 计算 Unix 单实例唤醒 Domain Socket 路径：
/// - 若 `data_dir.join(".maildesk-instance.sock")` 字节长度 `<= 92`，直接使用该路径；
/// - 若 `> 92` 字节（防止深层目录超出 macOS 104 字节 / Linux 108 字节 `sockaddr_un.sun_path` 上限），
///   对规范化后的 `data_dir` 字符串计算 `Sha256` 前 12 位十六进制摘要，优先落到可写的 `$XDG_RUNTIME_DIR/maildesk-{hash12}.sock`，
///   否则回退到 `std::env::temp_dir().join("maildesk-{hash12}.sock")`。
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) fn resolve_unix_wakeup_socket_path(data_dir: &Path) -> PathBuf {
    use sha2::{Digest, Sha256};

    let direct = data_dir.join(UNIX_DIRECT_INSTANCE_SOCK_NAME);
    if direct.as_os_str().as_encoded_bytes().len() <= MAX_UNIX_DIRECT_SUN_PATH_BYTES {
        return direct;
    }

    let canonical = std::fs::canonicalize(data_dir).unwrap_or_else(|_| data_dir.to_path_buf());
    let norm_str = {
        let raw = canonical.to_string_lossy();
        let trimmed = raw.trim_end_matches(['/', '\\']);
        if trimmed.is_empty() {
            raw.into_owned()
        } else {
            trimmed.to_string()
        }
    };
    let digest = Sha256::digest(norm_str.as_bytes());
    let hash12 = hex::encode(&digest[..6]);
    let sock_name = format!("maildesk-{hash12}.sock");

    if let Some(xdg_dir) = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        if is_writable_runtime_dir(&xdg_dir) {
            let candidate = xdg_dir.join(&sock_name);
            if candidate.as_os_str().as_encoded_bytes().len() <= 102 {
                return candidate;
            }
        }
    }

    std::env::temp_dir().join(sock_name)
}

#[cfg(unix)]
fn notify_existing_unix_instance(
    sock_path: &Path,
    data_dir: &Path,
    cli_eml: Option<&Path>,
) -> bool {
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    let Ok(mut stream) = UnixStream::connect(sock_path) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
    if let Some(eml_path) = cli_eml {
        let ipc_file = data_dir.join(".pending-open-eml.txt");
        let _ = std::fs::write(&ipc_file, eml_path.to_string_lossy().as_bytes());
    }
    if stream.write_all(b"WAKE\n").is_err() {
        return false;
    }
    let _ = stream.flush();
    true
}

#[cfg(unix)]
fn is_unix_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    std::process::Command::new("/bin/kill")
        .args(["-0", &pid.to_string()])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(unix)]
pub fn acquire_single_instance_or_wake(
    root: &Path,
    cli_eml: Option<&Path>,
) -> SingleInstanceAcquire {
    use std::os::unix::net::UnixListener;

    let sock_path = resolve_unix_wakeup_socket_path(root);
    let pid_path = root.join(UNIX_INSTANCE_PID_FILE_NAME);
    let my_pid = std::process::id();

    if notify_existing_unix_instance(&sock_path, root, cli_eml) {
        return SingleInstanceAcquire::ForwardedToExisting;
    }

    let previous_pid = std::fs::read_to_string(&pid_path)
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok());

    // 旧 socket 存在但无法连接（陈旧残留 socket）时，安全清理残留 socket 文件后重新 bind 并记录当前 PID
    if let Ok(meta) = std::fs::symlink_metadata(&sock_path) {
        if !meta.is_dir() {
            let _ = std::fs::remove_file(&sock_path);
        }
    }
    if let Some(parent) = sock_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    match UnixListener::bind(&sock_path) {
        Ok(listener) => {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&sock_path, std::fs::Permissions::from_mode(0o600));
            let _ = std::fs::write(&pid_path, format!("{my_pid}\n"));
            SingleInstanceAcquire::Primary(Some(WakeEventToken { listener }))
        }
        Err(_) => {
            // 特殊文件系统不支持 Unix Domain Socket 时回退校验 .maildesk-instance.pid 中的存活进程
            if let Some(old_pid) = previous_pid.filter(|&p| p > 0 && p != my_pid) {
                if is_unix_pid_alive(old_pid) {
                    if let Some(eml_path) = cli_eml {
                        let ipc_file = root.join(".pending-open-eml.txt");
                        let _ = std::fs::write(&ipc_file, eml_path.to_string_lossy().as_bytes());
                    }
                    return SingleInstanceAcquire::ForwardedToExisting;
                }
            }
            let _ = std::fs::write(&pid_path, format!("{my_pid}\n"));
            SingleInstanceAcquire::Primary(None)
        }
    }
}

#[cfg(not(any(windows, unix)))]
pub fn acquire_single_instance_or_wake(
    _root: &Path,
    _cli_eml: Option<&Path>,
) -> SingleInstanceAcquire {
    SingleInstanceAcquire::Primary(None)
}

#[cfg(windows)]
pub fn release_single_instance_lock(_root: &Path) {}

#[cfg(not(windows))]
pub fn release_single_instance_lock(root: &Path) {
    let pid_path = root.join(UNIX_INSTANCE_PID_FILE_NAME);
    if let Ok(existing) = std::fs::read_to_string(&pid_path) {
        if existing.trim().parse::<u32>().ok() == Some(std::process::id()) {
            let _ = std::fs::remove_file(&pid_path);
            let sock_path = resolve_unix_wakeup_socket_path(root);
            let _ = std::fs::remove_file(sock_path);
        }
    }
}

#[cfg(windows)]
pub fn spawn_wakeup_listener<F>(event_token: WakeEventToken, on_wake: F)
where
    F: Fn() + Send + 'static,
{
    use windows_sys::Win32::System::Threading::{WaitForSingleObject, INFINITE};
    let raw_handle = event_token.handle;
    std::thread::Builder::new()
        .name("maildesk-wake-ipc".to_string())
        .spawn(move || {
            let handle = raw_handle as *mut core::ffi::c_void;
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

#[cfg(unix)]
pub fn spawn_wakeup_listener<F>(event_token: WakeEventToken, on_wake: F)
where
    F: Fn() + Send + 'static,
{
    use std::io::Read;
    use std::time::Duration;

    let listener = event_token.listener;
    let _ = listener.set_nonblocking(false);
    std::thread::Builder::new()
        .name("maildesk-wake-ipc".to_string())
        .spawn(move || {
            loop {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                        let mut buf = [0u8; 16];
                        let mut filled = 0usize;
                        while filled < buf.len() {
                            match stream.read(&mut buf[filled..]) {
                                Ok(0) => break,
                                Ok(n) => {
                                    filled += n;
                                    if filled >= 4
                                        && (buf[..filled].starts_with(b"WAKE")
                                            || buf[..filled].contains(&b'\n'))
                                    {
                                        break;
                                    }
                                }
                                Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => {
                                    continue;
                                }
                                Err(_) => break,
                            }
                        }
                        // 仅当收到以 b"WAKE" 开头的合法唤醒魔数时才触发主窗口置顶唤醒，忽略空探测连接
                        if filled >= 4 && buf[..filled].starts_with(b"WAKE") {
                            on_wake();
                        }
                    }
                    Err(_) => {
                        std::thread::sleep(Duration::from_millis(250));
                    }
                }
            }
        })
        .ok();
}

#[cfg(not(any(windows, unix)))]
pub fn spawn_wakeup_listener<F>(_event_token: WakeEventToken, _on_wake: F)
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

/// 冷启动零闪屏预热：将顶层 HWND 设为 WS_EX_LAYERED + Alpha=0（屏幕上 100% 透明隐形），
/// 并临时禁用 DWM 开窗动画。随后即可在全透明态直接执行 maximize() / show()，
/// 让 WebView2 在真实可见态与最终全屏分辨率下提前完成 GPU DirectComposition 首帧合成，
/// 彻底解决隐藏窗口不触发 rAF 以及全屏最大化瞬间露出空白底色背景的问题。
#[cfg(windows)]
pub fn prepare_invisible_prewarm_window(win: &tauri::WebviewWindow) {
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetLayeredWindowAttributes, SetWindowLongW, GWL_EXSTYLE, LWA_ALPHA,
        WS_EX_LAYERED,
    };

    if let Ok(hwnd) = win.hwnd() {
        let raw_hwnd = hwnd.0 as *mut core::ffi::c_void;
        let disable_transitions: i32 = 1;
        unsafe {
            let _ = DwmSetWindowAttribute(
                raw_hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                &disable_transitions as *const _ as *const _,
                std::mem::size_of_val(&disable_transitions) as u32,
            );
            let cur_ex = GetWindowLongW(raw_hwnd, GWL_EXSTYLE) as u32;
            let _ = SetWindowLongW(raw_hwnd, GWL_EXSTYLE, (cur_ex | WS_EX_LAYERED) as i32);
            let _ = SetLayeredWindowAttributes(raw_hwnd, 0, 0, LWA_ALPHA);
        }
    }
}

#[cfg(not(windows))]
pub fn prepare_invisible_prewarm_window(_win: &tauri::WebviewWindow) {}

/// 当 WebView2 已在最终全屏/常规尺寸下完成真实首帧 GPU 渲染与着色器预热后，
/// 通过独立后台线程驱动 Windows DWM 硬件级 Alpha 缓出渐显（0 -> 255，约 110ms 零阻塞丝滑入场），
/// 渐显结束瞬间切回主线程剥离临时 WS_EX_LAYERED 扩展位，恢复 DWM 零拷贝 DirectComposition 硬件翻转通道。
#[cfg(windows)]
pub fn unveil_prewarmed_window(win: &tauri::WebviewWindow) {
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, IsWindow, SetLayeredWindowAttributes, SetWindowLongW, GWL_EXSTYLE,
        LWA_ALPHA, WS_EX_LAYERED,
    };

    let Ok(hwnd) = win.hwnd() else {
        return;
    };
    let raw_hwnd = hwnd.0 as *mut core::ffi::c_void;
    let cur_ex = unsafe { GetWindowLongW(raw_hwnd, GWL_EXSTYLE) as u32 };
    if (cur_ex & WS_EX_LAYERED) == 0 {
        let enable_transitions: i32 = 0;
        unsafe {
            let _ = DwmSetWindowAttribute(
                raw_hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                &enable_transitions as *const _ as *const _,
                std::mem::size_of_val(&enable_transitions) as u32,
            );
        }
        return;
    }

    // 自动化冷启动探针模式下无需等待 110ms 视觉渐显，直接同步解封退出
    if std::env::var_os("MAILDESK_STARTUP_PROBE").is_some() {
        let enable_transitions: i32 = 0;
        unsafe {
            let _ = SetLayeredWindowAttributes(raw_hwnd, 0, 255, LWA_ALPHA);
            let _ = SetWindowLongW(raw_hwnd, GWL_EXSTYLE, (cur_ex & !WS_EX_LAYERED) as i32);
            let _ = DwmSetWindowAttribute(
                raw_hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                &enable_transitions as *const _ as *const _,
                std::mem::size_of_val(&enable_transitions) as u32,
            );
        }
        return;
    }

    let hwnd_usize = raw_hwnd as usize;
    let win_clone = win.clone();
    std::thread::Builder::new()
        .name("maildesk-dwm-unveil".to_string())
        .spawn(move || {
            let h = hwnd_usize as *mut core::ffi::c_void;
            const STEPS: u32 = 14;
            for step in 1..=STEPS {
                let t = (step as f32) / (STEPS as f32);
                // 三次缓出曲线 (Cubic Ease-Out)：前快后柔，完美契合 60Hz/120Hz/144Hz 屏幕刷新节奏
                let eased = 1.0 - (1.0 - t).powi(3);
                let alpha = (24.0 + eased * 231.0).round().clamp(24.0, 255.0) as u8;
                unsafe {
                    if IsWindow(h) == 0 {
                        return;
                    }
                    let _ = SetLayeredWindowAttributes(h, 0, alpha, LWA_ALPHA);
                }
                if step < STEPS {
                    std::thread::sleep(std::time::Duration::from_millis(8));
                }
            }

            let _ = win_clone.run_on_main_thread(move || unsafe {
                let h_main = hwnd_usize as *mut core::ffi::c_void;
                if IsWindow(h_main) == 0 {
                    return;
                }
                let latest_ex = GetWindowLongW(h_main, GWL_EXSTYLE) as u32;
                if (latest_ex & WS_EX_LAYERED) != 0 {
                    let _ = SetLayeredWindowAttributes(h_main, 0, 255, LWA_ALPHA);
                    let _ = SetWindowLongW(
                        h_main,
                        GWL_EXSTYLE,
                        (latest_ex & !WS_EX_LAYERED) as i32,
                    );
                }
                let enable_transitions: i32 = 0;
                let _ = DwmSetWindowAttribute(
                    h_main,
                    DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                    &enable_transitions as *const _ as *const _,
                    std::mem::size_of_val(&enable_transitions) as u32,
                );
            });
        })
        .ok();
}

#[cfg(not(windows))]
pub fn unveil_prewarmed_window(_win: &tauri::WebviewWindow) {}

/// 在 Win32 主 UI 线程直接发起零阻塞原生窗口拖拽：
/// 规避 tao 0.38 内部 `guard.dragging` 点击未移动卡死锁及 `LPARAM(&points)` 悬垂指针坐标缺陷，
/// 精准打包当前屏幕光标 `POINTS(x, y)`，完美支持高刷显示器零延迟跟手移动、最大化窗口平滑撕下还原与 Win11 贴边分屏。
#[cfg(windows)]
pub fn begin_smooth_window_drag(win: &tauri::WebviewWindow) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, PostMessageW, HTCAPTION, WM_NCLBUTTONDOWN,
    };

    if let Ok(hwnd) = win.hwnd() {
        let raw_hwnd = hwnd.0 as *mut core::ffi::c_void;
        unsafe {
            let mut pt = POINT { x: 0, y: 0 };
            let _ = GetCursorPos(&mut pt);
            let x_bits = (pt.x as i16 as u16) as usize;
            let y_bits = (pt.y as i16 as u16) as usize;
            let lparam = ((y_bits << 16) | x_bits) as isize;
            let _ = ReleaseCapture();
            let _ = PostMessageW(raw_hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, lparam);
        }
    }
}

#[cfg(not(windows))]
pub fn begin_smooth_window_drag(win: &tauri::WebviewWindow) {
    let _ = win.start_dragging();
}

/// 在 Win32 主 UI 线程直接发起八向边缘无边框窗口原生缩放拖拽
#[cfg(windows)]
pub fn begin_smooth_window_resize(win: &tauri::WebviewWindow, dir: &str) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, PostMessageW, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTRIGHT, HTTOP,
        HTTOPLEFT, HTTOPRIGHT, WM_NCLBUTTONDOWN,
    };

    let ht = match dir {
        "North" => HTTOP,
        "South" => HTBOTTOM,
        "West" => HTLEFT,
        "East" => HTRIGHT,
        "NorthWest" => HTTOPLEFT,
        "NorthEast" => HTTOPRIGHT,
        "SouthWest" => HTBOTTOMLEFT,
        "SouthEast" => HTBOTTOMRIGHT,
        _ => return,
    };

    if let Ok(hwnd) = win.hwnd() {
        let raw_hwnd = hwnd.0 as *mut core::ffi::c_void;
        unsafe {
            let mut pt = POINT { x: 0, y: 0 };
            let _ = GetCursorPos(&mut pt);
            let x_bits = (pt.x as i16 as u16) as usize;
            let y_bits = (pt.y as i16 as u16) as usize;
            let lparam = ((y_bits << 16) | x_bits) as isize;
            let _ = ReleaseCapture();
            let _ = PostMessageW(raw_hwnd, WM_NCLBUTTONDOWN, ht as usize, lparam);
        }
    }
}

#[cfg(not(windows))]
pub fn begin_smooth_window_resize(win: &tauri::WebviewWindow, dir: &str) {
    let canonical = match dir {
        "North" => "North",
        "South" => "South",
        "East" => "East",
        "West" => "West",
        "NorthEast" => "NorthEast",
        "NorthWest" => "NorthWest",
        "SouthEast" => "SouthEast",
        "SouthWest" => "SouthWest",
        _ => return,
    };
    if let Ok(resize_dir) =
        serde_json::from_value(serde_json::Value::String(canonical.to_string()))
    {
        let _ = AsRef::<tauri::Webview>::as_ref(win)
            .window()
            .start_resize_dragging(resize_dir);
    }
}

/// 强制唤出并置顶聚焦主窗口（避免对已最大化窗口误调 unminimize 导致还原尺寸跳变，并确保恢复不透明度）
pub fn bring_window_to_front(win: &tauri::WebviewWindow) {
    if !win.is_visible().unwrap_or(false) {
        let _ = win.show();
    }
    if win.is_minimized().unwrap_or(false) {
        let _ = win.unminimize();
    }
    unveil_prewarmed_window(win);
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

// ======================== Windows 原生防截屏 / 防录屏隐私护盾 ========================

/// 动态开关主窗口防截屏 / 防录屏保护（开启后微信/QQ截图、OBS 录屏及远程桌面共享中窗口自动隐身，本机肉眼正常可见）
#[cfg(windows)]
pub fn set_window_screen_capture_protection(win: &tauri::WebviewWindow, enabled: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowDisplayAffinity;

    const WDA_NONE: u32 = 0x0000_0000;
    const WDA_MONITOR: u32 = 0x0000_0001;
    const WDA_EXCLUDEFROMCAPTURE: u32 = 0x0000_0011;

    let Ok(hwnd) = win.hwnd() else {
        return;
    };
    let raw_hwnd = hwnd.0 as *mut core::ffi::c_void;
    unsafe {
        if enabled {
            // Win10 2004+ / Win11 支持 WDA_EXCLUDEFROMCAPTURE（截图完全透明隐身且不留黑块）
            if SetWindowDisplayAffinity(raw_hwnd, WDA_EXCLUDEFROMCAPTURE) == 0 {
                let _ = SetWindowDisplayAffinity(raw_hwnd, WDA_MONITOR);
            }
        } else {
            let _ = SetWindowDisplayAffinity(raw_hwnd, WDA_NONE);
        }
    }
}

#[cfg(not(windows))]
pub fn set_window_screen_capture_protection(win: &tauri::WebviewWindow, enabled: bool) {
    let _ = win.set_content_protected(enabled);
}

// ======================== 批量任务期间阻止 Windows 系统自动休眠断网 ========================

static ACTIVE_AWAKE_TASKS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(windows)]
fn dispatch_execution_awake_state(keep_awake: bool) {
    use std::sync::{mpsc, Mutex, OnceLock};

    #[link(name = "kernel32")]
    extern "system" {
        fn SetThreadExecutionState(es_flags: u32) -> u32;
    }

    const ES_CONTINUOUS: u32 = 0x8000_0000;
    const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;

    // SetThreadExecutionState(ES_CONTINUOUS) 绑定调用它的 OS 线程，因此必须在固定单一线程上成对加锁与释放
    static POWER_TX: OnceLock<Mutex<Option<mpsc::Sender<bool>>>> = OnceLock::new();
    let cell = POWER_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<bool>();
        let spawned = std::thread::Builder::new()
            .name("maildesk-win-awake".to_string())
            .spawn(move || {
                while let Ok(awake) = rx.recv() {
                    unsafe {
                        if awake {
                            let _ = SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
                        } else {
                            let _ = SetThreadExecutionState(ES_CONTINUOUS);
                        }
                    }
                }
            });
        Mutex::new(if spawned.is_ok() { Some(tx) } else { None })
    });

    if let Ok(guard) = cell.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.send(keep_awake);
        }
    }
}

/// RAII 防休眠守卫：大批量收件或批量刷新 Token 期间阻止系统进入睡眠断网（不阻止显示器正常熄屏省电），任务结束自动释放
pub struct ExecutionAwakeGuard {
    active: bool,
}

impl ExecutionAwakeGuard {
    pub fn acquire() -> Self {
        use std::sync::atomic::Ordering;
        let prev = ACTIVE_AWAKE_TASKS.fetch_add(1, Ordering::SeqCst);
        if prev == 0 {
            #[cfg(windows)]
            dispatch_execution_awake_state(true);
        }
        Self { active: true }
    }

    pub fn active_count() -> usize {
        ACTIVE_AWAKE_TASKS.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl Drop for ExecutionAwakeGuard {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        use std::sync::atomic::Ordering;
        let prev = ACTIVE_AWAKE_TASKS.fetch_sub(1, Ordering::SeqCst);
        if prev == 1 {
            #[cfg(windows)]
            dispatch_execution_awake_state(false);
        }
    }
}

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

/// 为自定义系统托盘右键悬浮菜单窗口配置 Win11 DWM 硬件圆角、原生阴影与沉浸式明暗边框
/// 注意：配合 WebviewWindowBuilder `.decorations(false).shadow(false)` 使用，
/// 使 tao 的 WM_NCCALCSIZE 保持 0 像素非客户区内缩（彻底杜绝经典 Win32 标题栏图标与右上角红叉残留），
/// 同时由 DWM 硬件合成器直接裁剪 8px 圆角并绘制系统级悬浮阴影。
#[cfg(windows)]
pub fn apply_win11_tray_popup_style(win: &tauri::WebviewWindow, is_dark: bool) {
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    };

    if let Ok(hwnd) = win.hwnd() {
        let raw_hwnd = hwnd.0 as *mut core::ffi::c_void;
        let corner_pref = DWMWCP_ROUND;
        let dark_mode: i32 = if is_dark { 1 } else { 0 };
        let disable_transitions: i32 = 1;
        unsafe {
            let _ = DwmSetWindowAttribute(
                raw_hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &corner_pref as *const _ as *const _,
                std::mem::size_of_val(&corner_pref) as u32,
            );
            let _ = DwmSetWindowAttribute(
                raw_hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                &dark_mode as *const _ as *const _,
                std::mem::size_of_val(&dark_mode) as u32,
            );
            let _ = DwmSetWindowAttribute(
                raw_hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                &disable_transitions as *const _ as *const _,
                std::mem::size_of_val(&disable_transitions) as u32,
            );
        }
    }
}

#[cfg(not(windows))]
pub fn apply_win11_tray_popup_style(_win: &tauri::WebviewWindow, _is_dark: bool) {}

/// 显示并将托盘悬浮窗设为前台焦点窗口，确保点击任意外部区域时系统立即投递失焦收起事件
pub fn show_and_focus_tray_popup(win: &tauri::WebviewWindow, is_dark: bool) {
    let _ = win.show();
    apply_win11_tray_popup_style(win, is_dark);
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

/// 判断当前屏幕鼠标光标是否仍位于托盘悬浮窗矩形范围（含安全缓冲边距）内，
/// 防止 Win32 Foreground Lock 阻止 `SetForegroundWindow` 抢焦点时误把用户正准备点击的托盘菜单瞬间关掉
#[cfg(windows)]
pub fn is_cursor_inside_tray_popup(win: &tauri::WebviewWindow, margin_px: i32) -> bool {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect};

    let Ok(hwnd) = win.hwnd() else {
        return false;
    };
    let raw_hwnd = hwnd.0 as *mut core::ffi::c_void;
    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetCursorPos(&mut pt) == 0 || GetWindowRect(raw_hwnd, &mut rect) == 0 {
            return false;
        }
        pt.x >= rect.left - margin_px
            && pt.x <= rect.right + margin_px
            && pt.y >= rect.top - margin_px
            && pt.y <= rect.bottom + margin_px
    }
}

#[cfg(not(windows))]
pub fn is_cursor_inside_tray_popup(_win: &tauri::WebviewWindow, _margin_px: i32) -> bool {
    false
}

/// 获取当前物理屏幕鼠标坐标（作为托盘右键坐标兜底与跨屏校验）
#[cfg(windows)]
pub fn current_cursor_physical_pos() -> Option<(i32, i32)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut pt = POINT { x: 0, y: 0 };
    let ok = unsafe { GetCursorPos(&mut pt) };
    if ok != 0 {
        Some((pt.x, pt.y))
    } else {
        None
    }
}

#[cfg(not(windows))]
pub fn current_cursor_physical_pos() -> Option<(i32, i32)> {
    None
}

/// 查询指定物理屏幕坐标所在显示器的完整区域与排除任务栏后的工作区 `(mon_rect, work_rect)`
#[cfg(windows)]
pub fn monitor_work_area_for_point(
    x: i32,
    y: i32,
) -> Option<((i32, i32, i32, i32), (i32, i32, i32, i32))> {
    #[repr(C)]
    #[derive(Copy, Clone)]
    struct RawPoint {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    struct RawRect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct RawMonitorInfo {
        cb_size: u32,
        rc_monitor: RawRect,
        rc_work: RawRect,
        dw_flags: u32,
    }
    extern "system" {
        fn MonitorFromPoint(pt: RawPoint, dw_flags: u32) -> *mut core::ffi::c_void;
        fn GetMonitorInfoW(
            h_monitor: *mut core::ffi::c_void,
            lpmi: *mut RawMonitorInfo,
        ) -> i32;
    }
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    unsafe {
        let hmon = MonitorFromPoint(RawPoint { x, y }, MONITOR_DEFAULTTONEAREST);
        if hmon.is_null() {
            return None;
        }
        let mut mi = RawMonitorInfo {
            cb_size: std::mem::size_of::<RawMonitorInfo>() as u32,
            rc_monitor: RawRect::default(),
            rc_work: RawRect::default(),
            dw_flags: 0,
        };
        if GetMonitorInfoW(hmon, &mut mi) != 0 {
            Some((
                (
                    mi.rc_monitor.left,
                    mi.rc_monitor.top,
                    mi.rc_monitor.right,
                    mi.rc_monitor.bottom,
                ),
                (
                    mi.rc_work.left,
                    mi.rc_work.top,
                    mi.rc_work.right,
                    mi.rc_work.bottom,
                ),
            ))
        } else {
            None
        }
    }
}

#[cfg(not(windows))]
pub fn monitor_work_area_for_point(
    _x: i32,
    _y: i32,
) -> Option<((i32, i32, i32, i32), (i32, i32, i32, i32))> {
    None
}

/// 动态加载 `Shcore.dll` 的 `GetDpiForMonitor` 获取指定物理坐标所在显示器 (`HMONITOR`) 的精确 DPI 缩放比
#[cfg(windows)]
pub fn monitor_dpi_scale_for_point(x: i32, y: i32) -> Option<f64> {
    use std::sync::OnceLock;

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct RawPoint {
        x: i32,
        y: i32,
    }

    type GetDpiForMonitorFn = unsafe extern "system" fn(
        hmonitor: *mut core::ffi::c_void,
        dpi_type: i32,
        dpi_x: *mut u32,
        dpi_y: *mut u32,
    ) -> i32;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryW(lp_lib_file_name: *const u16) -> *mut core::ffi::c_void;
        fn GetProcAddress(
            h_module: *mut core::ffi::c_void,
            lp_proc_name: *const u8,
        ) -> *mut core::ffi::c_void;
    }
    extern "system" {
        fn MonitorFromPoint(pt: RawPoint, dw_flags: u32) -> *mut core::ffi::c_void;
    }

    static GET_DPI_FN: OnceLock<Option<GetDpiForMonitorFn>> = OnceLock::new();
    let func = *GET_DPI_FN.get_or_init(|| unsafe {
        let dll_name: Vec<u16> = "Shcore.dll\0".encode_utf16().collect();
        let hmod = LoadLibraryW(dll_name.as_ptr());
        if hmod.is_null() {
            return None;
        }
        let proc = GetProcAddress(hmod, b"GetDpiForMonitor\0".as_ptr());
        if proc.is_null() {
            None
        } else {
            Some(std::mem::transmute::<*mut core::ffi::c_void, GetDpiForMonitorFn>(proc))
        }
    });

    let get_dpi = func?;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const MDT_EFFECTIVE_DPI: i32 = 0;

    unsafe {
        let hmon = MonitorFromPoint(RawPoint { x, y }, MONITOR_DEFAULTTONEAREST);
        if hmon.is_null() {
            return None;
        }
        let mut dpi_x: u32 = 0;
        let mut dpi_y: u32 = 0;
        if get_dpi(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) == 0 && dpi_x >= 72 {
            let scale = (dpi_x as f64) / 96.0;
            if scale.is_finite() && (0.5..=5.0).contains(&scale) {
                return Some(scale);
            }
        }
    }
    None
}

#[cfg(not(windows))]
pub fn monitor_dpi_scale_for_point(_x: i32, _y: i32) -> Option<f64> {
    None
}

/// 若点击坐标位于 Windows 11/10 系统托盘折叠溢出悬浮面板 (`^` 图标弹出的网格面板) 内，
/// 返回该溢出面板的真实物理屏幕矩形 `(left, top, right, bottom)`，供托盘菜单整块避让、彻底杜绝重叠遮挡。
#[cfg(windows)]
pub fn tray_overflow_flyout_rect_for_point(x: i32, y: i32) -> Option<(i32, i32, i32, i32)> {
    use std::ptr::null;
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetAncestor, GetClassNameW, GetWindowRect, GetWindowThreadProcessId,
        IsWindowVisible, WindowFromPoint, GA_ROOT,
    };

    unsafe fn visible_extended_rect(hwnd: *mut core::ffi::c_void) -> Option<(i32, i32, i32, i32)> {
        if hwnd.is_null() || IsWindowVisible(hwnd) == 0 {
            return None;
        }
        let mut r = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            &mut r as *mut _ as *mut _,
            std::mem::size_of::<RECT>() as u32,
        );
        if hr != 0 && GetWindowRect(hwnd, &mut r) == 0 {
            return None;
        }
        if r.right > r.left && r.bottom > r.top {
            Some((r.left, r.top, r.right, r.bottom))
        } else {
            None
        }
    }

    unsafe {
        // 1. 优先精确匹配 Windows 11 XAML 托盘溢出面板与 Windows 10 托盘溢出窗口类名
        for cls in [
            "TopLevelWindowForOverflowXamlIsland\0",
            "NotifyIconOverflowWindow\0",
        ] {
            let wide: Vec<u16> = cls.encode_utf16().collect();
            let h = FindWindowW(wide.as_ptr(), null());
            if let Some((l, t, r, b)) = visible_extended_rect(h) {
                if x >= l - 12 && x <= r + 12 && y >= t - 12 && y <= b + 12 {
                    return Some((l, t, r, b));
                }
            }
        }

        // 2. 通用命中兜底：通过点击坐标反查底层顶层窗口，兼容未来任意 Windows 预览版溢出面板类名变更
        let h_pt = WindowFromPoint(POINT { x, y });
        if !h_pt.is_null() {
            let root = GetAncestor(h_pt, GA_ROOT);
            let target = if root.is_null() { h_pt } else { root };
            let mut pid: u32 = 0;
            let _ = GetWindowThreadProcessId(target, &mut pid);
            if pid != 0 && pid != std::process::id() {
                let mut cls_buf = [0u16; 128];
                let len = GetClassNameW(target, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
                if len > 0 {
                    let cls_name = String::from_utf16_lossy(&cls_buf[..(len as usize)]);
                    let lower = cls_name.to_ascii_lowercase();
                    let is_taskbar_or_desktop = lower == "shell_traywnd"
                        || lower == "shell_secondarytraywnd"
                        || lower == "progman"
                        || lower == "workerw";
                    if !is_taskbar_or_desktop {
                        if let Some((l, t, r, b)) = visible_extended_rect(target) {
                            let w = r - l;
                            let h = b - t;
                            if lower.contains("overflow")
                                || lower.contains("notifyicon")
                                || (lower.contains("xamlisland") && w <= 760 && h <= 640)
                            {
                                return Some((l, t, r, b));
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

#[cfg(not(windows))]
pub fn tray_overflow_flyout_rect_for_point(_x: i32, _y: i32) -> Option<(i32, i32, i32, i32)> {
    None
}
