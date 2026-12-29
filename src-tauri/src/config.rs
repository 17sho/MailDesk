use chrono::Utc;
use regex::Regex;
use std::collections::VecDeque;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;
const MAX_LOG_BACKUPS: usize = 5;
const MAX_RING_LINES: usize = 2000;

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub root: PathBuf,
    pub database: PathBuf,
    pub key_file: PathBuf,
    pub logs_dir: PathBuf,
    pub log_file: PathBuf,
    pub eml_dir: PathBuf,
    pub updates_dir: PathBuf,
    pub plugins_dir: PathBuf,
    pub plugin_exports_dir: PathBuf,
    pub is_packaged: bool,
}

impl AppPaths {
    pub fn resolve() -> Self {
        if let Ok(explicit) = env::var("MAILDESK_DATA_DIR") {
            let trimmed = explicit.trim();
            if !trimmed.is_empty() {
                let root = PathBuf::from(trimmed);
                return Self::from_root(root.clone(), root.join("updates"), false);
            }
        }

        let exe_path = env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
        let exe_dir = exe_path.parent().unwrap_or_else(|| Path::new("."));
        let dir_str = exe_dir.to_string_lossy().to_ascii_lowercase();
        // 开发模式下 cargo 运行于 target/debug 或 target/release，此时使用系统用户数据目录
        let is_dev_target = dir_str.contains("\\target\\debug")
            || dir_str.contains("\\target\\release")
            || dir_str.contains("/target/debug")
            || dir_str.contains("/target/release");

        if !is_dev_target {
            let container = resolve_application_container(&exe_path);
            let portable_data_dir = container.join("MailDesk Data");
            if should_fallback_to_user_data_dir(&container, &portable_data_dir) {
                let base = system_user_data_dir("MailDesk");
                let updates = base.join("updates");
                Self::from_root(base, updates, true)
            } else {
                let updates = container.join(".maildesk-update");
                Self::from_root(portable_data_dir, updates, true)
            }
        } else {
            let base = system_user_data_dir("MailDesk-Tauri");
            let updates = base.join("updates");
            Self::from_root(base, updates, false)
        }
    }

    pub fn from_root(root: PathBuf, updates_dir: PathBuf, is_packaged: bool) -> Self {
        let logs_dir = root.join("logs");
        let log_file = logs_dir.join("app.log");
        let database = root.join("maildesk.db");
        let key_name = if cfg!(windows) {
            "master.key.dpapi"
        } else if cfg!(target_os = "macos") {
            "master.key.keychain"
        } else {
            "master.key.linux"
        };
        let key_file = root.join(key_name);
        let eml_dir = root.join("eml");
        let plugins_dir = root.join("plugins");
        let plugin_exports_dir = root.join("plugin_exports");
        Self {
            root,
            database,
            key_file,
            logs_dir,
            log_file,
            eml_dir,
            updates_dir,
            plugins_dir,
            plugin_exports_dir,
            is_packaged,
        }
    }

    pub fn ensure(&self) -> Result<(), String> {
        for dir in [
            &self.root,
            &self.logs_dir,
            &self.eml_dir,
            &self.updates_dir,
            &self.plugins_dir,
            &self.plugin_exports_dir,
        ] {
            fs::create_dir_all(dir)
                .map_err(|e| format!("无法创建应用数据目录 {}: {e}", dir.display()))?;
        }
        Ok(())
    }
}

/// 解析当前 MailDesk 可执行文件真实外部路径（Linux `.AppImage` 模式下优先返回 `APPIMAGE` 环境变量路径，供 MCP `stdio` 配置展示）
pub fn resolve_current_executable_display_path() -> String {
    if cfg!(target_os = "linux") {
        if let Ok(appimage) = env::var("APPIMAGE") {
            let trimmed = appimage.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "maildesk".to_string())
}

/// 解析 Linux `.AppImage` 真实外部所在父目录（绕过 `/tmp/.mount_MailDeXXXXXX` FUSE 临时只读挂载点，实现便携目录同级落盘）
pub fn resolve_linux_appimage_outer_path(appimage_env: Option<&str>) -> Option<PathBuf> {
    let raw = appimage_env?.trim();
    if raw.is_empty() {
        return None;
    }
    let norm = raw.replace('\\', "/");
    if norm.starts_with("/tmp/.mount_") || norm.contains("/.mount_") {
        return None;
    }
    let appimage_path = Path::new(raw);
    let parent = appimage_path.parent()?;
    if parent.as_os_str().is_empty() {
        return None;
    }
    Some(parent.to_path_buf())
}

/// 解析应用所在外层容器目录：
/// - macOS `.app` 包内运行时定位到 `MailDesk.app` 同级目录；
/// - Linux `.AppImage` 运行时通过 `APPIMAGE` 环境变量定位到真实 `.AppImage` 文件所在父目录。
pub fn resolve_application_container_for_platform(
    exe_path: &Path,
    is_macos: bool,
    is_linux: bool,
    appimage_env: Option<&str>,
) -> PathBuf {
    if is_linux {
        if let Some(outer_dir) = resolve_linux_appimage_outer_path(appimage_env) {
            return outer_dir;
        }
    }
    resolve_application_container_for_os(exe_path, is_macos)
}

/// 解析应用所在外层容器目录：在 macOS `.app` 包内运行时定位到 `MailDesk.app` 同级目录
pub fn resolve_application_container_for_os(exe_path: &Path, is_macos: bool) -> PathBuf {
    if is_macos {
        for anc in exe_path.ancestors() {
            if let Some(name) = anc.file_name().and_then(|n| n.to_str()) {
                if name.len() > 4 && name.to_ascii_lowercase().ends_with(".app") {
                    if let Some(parent) = anc.parent() {
                        return parent.to_path_buf();
                    }
                }
            }
        }
    }
    exe_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

fn resolve_application_container(exe_path: &Path) -> PathBuf {
    let appimage_env = if cfg!(target_os = "linux") {
        env::var("APPIMAGE").ok()
    } else {
        None
    };
    resolve_application_container_for_platform(
        exe_path,
        cfg!(target_os = "macos"),
        cfg!(target_os = "linux"),
        appimage_env.as_deref(),
    )
}

fn system_user_data_dir(app_folder: &str) -> PathBuf {
    #[cfg(windows)]
    {
        env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| env::temp_dir())
            .join(app_folder)
    }
    #[cfg(target_os = "macos")]
    {
        env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| env::temp_dir())
            .join("Library")
            .join("Application Support")
            .join(app_folder)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        env::var("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|_| env::var("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .unwrap_or_else(|_| env::temp_dir())
            .join(app_folder)
    }
}

fn probe_dir_writable(dir: &Path) -> bool {
    static PROBE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = PROBE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let probe_name = if seq == 0 {
        format!(".md_write_probe_{}", std::process::id())
    } else {
        format!(".md_write_probe_{}_{seq}", std::process::id())
    };
    let probe = dir.join(probe_name);
    match OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(file) => {
            drop(file);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn is_protected_windows_system_dir(exe_dir: &Path) -> bool {
    let norm = exe_dir
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    let with_sep = if norm.ends_with('\\') {
        norm.clone()
    } else {
        format!("{norm}\\")
    };
    for marker in [
        "\\program files\\",
        "\\program files (x86)\\",
        "\\windows\\",
    ] {
        if with_sep.contains(marker) {
            return true;
        }
    }
    for var in [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "SystemRoot",
        "WINDIR",
    ] {
        if let Ok(val) = env::var(var) {
            let v = val.trim().replace('/', "\\").to_ascii_lowercase();
            if !v.is_empty() {
                let v_sep = if v.ends_with('\\') {
                    v.clone()
                } else {
                    format!("{v}\\")
                };
                if norm == v.trim_end_matches('\\') || with_sep.starts_with(&v_sep) {
                    return true;
                }
            }
        }
    }
    false
}

/// 判断目录是否属于 Linux 系统只读安装区或 AppImage FUSE 临时挂载点（如 `/usr/bin`、`/opt`、`/tmp/.mount_...`）
pub fn is_protected_linux_system_dir(dir: &Path) -> bool {
    let norm = dir.to_string_lossy().replace('\\', "/");
    let trimmed = norm.trim();
    if trimmed == "/" {
        return true;
    }
    let clean = trimmed.trim_end_matches('/');
    if clean.starts_with("/tmp/.mount_") || clean.contains("/.mount_") {
        return true;
    }
    for prefix in [
        "/usr",
        "/bin",
        "/sbin",
        "/opt",
        "/lib",
        "/lib32",
        "/lib64",
        "/etc",
        "/snap",
        "/app",
        "/proc",
        "/sys",
        "/dev",
        "/var/lib/flatpak",
    ] {
        if clean == prefix
            || (clean.starts_with(prefix)
                && clean.as_bytes().get(prefix.len()) == Some(&b'/'))
        {
            return true;
        }
    }
    false
}

/// 检测应用安装目录是否只读或受系统保护（如 Windows `Program Files`、macOS 只读 DMG 挂载卷或 Linux `/usr/bin` 系统目录），不可写时自动回退至用户数据目录
pub fn should_fallback_to_user_data_dir(exe_dir: &Path, portable_data_dir: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        let s = exe_dir.to_string_lossy();
        // 只读 DMG 挂载卷或 Gatekeeper App Translocation 沙盒目录无法持久写入同级数据
        if s.starts_with("/Volumes/") || s == "/Volumes" || s.contains("/AppTranslocation/") {
            return true;
        }
        if portable_data_dir.exists() {
            return !portable_data_dir.is_dir() || !probe_dir_writable(portable_data_dir);
        }
        let _ = is_protected_windows_system_dir;
        let _ = is_protected_linux_system_dir;
        !probe_dir_writable(exe_dir)
    }
    #[cfg(not(target_os = "macos"))]
    {
        if is_protected_linux_system_dir(exe_dir) {
            return true;
        }
        if portable_data_dir.exists() {
            if !portable_data_dir.is_dir() {
                return true;
            }
            return !probe_dir_writable(portable_data_dir);
        }
        if is_protected_windows_system_dir(exe_dir) {
            return true;
        }
        !probe_dir_writable(exe_dir)
    }
}

struct RedactionPatterns {
    url_creds: Regex,
    auth_header: Regex,
    bearer: Regex,
    secret_kv: Regex,
    tg_bot_token: Regex,
    mdk_token: Regex,
    apple_webauth: Regex,
    win_user_path: Regex,
    unix_user_path: Regex,
    email: Regex,
}

fn redaction_patterns() -> &'static RedactionPatterns {
    static PATTERNS: OnceLock<RedactionPatterns> = OnceLock::new();
    PATTERNS.get_or_init(|| RedactionPatterns {
        url_creds: Regex::new(r"(?i)\b(https?|socks5h?)://[^/\s:@]+:[^/\s@]+@").unwrap(),
        auth_header: Regex::new(
            r"(?i)\b(authorization\s*:\s*)(?:(?:basic|bearer|digest)\s+[^\s,;'\x22]+|[^\s,;'\x22]+)",
        )
        .unwrap(),
        bearer: Regex::new(r"(?i)\bBearer\s+[A-Za-z0-9._~+/=-]+").unwrap(),
        secret_kv: Regex::new(
            r"(?i)\b((?:password|passwd|secret|client_secret|refresh_token|access_token|id_token|api_key)\s*[:=]\s*)[^\s,;'\x22]+",
        )
        .unwrap(),
        tg_bot_token: Regex::new(r"(?i)/bot\d{5,16}:[A-Za-z0-9_-]{20,}").unwrap(),
        mdk_token: Regex::new(r"\bmdk_[A-Za-z0-9_-]{12,128}\b").unwrap(),
        apple_webauth: Regex::new(
            r"(?i)\b(X-APPLE-(?:WEBAUTH-[A-Z0-9_-]*|DS-WEB-SESSION-TOKEN)\s*[:=]\s*)[^\s,;'\x22]+",
        )
        .unwrap(),
        win_user_path: Regex::new(r"(?i)([A-Z]:\\Users\\)[^\\\s\x22']+").unwrap(),
        unix_user_path: Regex::new(r"(/(?:Users|home)/)[^/\s\x22']+").unwrap(),
        email: Regex::new(r"(?i)\b([A-Z0-9._%+-]{1,64})@([A-Z0-9.-]+\.[A-Z]{2,})\b").unwrap(),
    })
}

/// 严格按多层安全规则脱敏所有日志和审计输出（含 Telegram Bot Token、本地 API Token 与 Apple WebAuth 会话凭据）
pub fn redact_text(input: &str) -> String {
    let p = redaction_patterns();
    let s = p.url_creds.replace_all(input, "$1://<redacted>:<redacted>@");
    let s = p.auth_header.replace_all(&s, "${1}<redacted>");
    let s = p.bearer.replace_all(&s, "Bearer <redacted>");
    let s = p.secret_kv.replace_all(&s, "${1}<redacted>");
    let s = p.tg_bot_token.replace_all(&s, "/bot<redacted>");
    let s = p.mdk_token.replace_all(&s, "mdk_<redacted>");
    let s = p.apple_webauth.replace_all(&s, "${1}<redacted>");
    let s = p.win_user_path.replace_all(&s, "${1}<redacted>");
    let s = p.unix_user_path.replace_all(&s, "${1}<redacted>");
    p.email
        .replace_all(&s, |caps: &regex::Captures| {
            let local = &caps[1];
            let domain = &caps[2];
            let prefix: String = local.chars().take(2).collect();
            format!("{prefix}***@{domain}")
        })
        .into_owned()
}

pub struct AppLogger {
    log_file: PathBuf,
    ring: Mutex<VecDeque<String>>,
    file_lock: Mutex<()>,
}

impl AppLogger {
    pub fn new(log_file: PathBuf) -> Self {
        Self {
            log_file,
            ring: Mutex::new(VecDeque::with_capacity(MAX_RING_LINES)),
            file_lock: Mutex::new(()),
        }
    }

    pub fn log(&self, level: &str, message: &str) -> String {
        let now = Utc::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let clean = redact_text(message);
        let formatted = format!("[{now}] [{level}] {clean}");

        if let Ok(mut guard) = self.ring.lock() {
            if guard.len() >= MAX_RING_LINES {
                guard.pop_front();
            }
            guard.push_back(formatted.clone());
        }

        if let Ok(_fguard) = self.file_lock.lock() {
            self.rotate_if_needed();
            if let Some(parent) = self.log_file.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Ok(mut file) = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.log_file)
            {
                let _ = writeln!(file, "{formatted}");
            }
        }
        formatted
    }

    pub fn info(&self, message: impl AsRef<str>) -> String {
        self.log("INFO", message.as_ref())
    }

    pub fn warn(&self, message: impl AsRef<str>) -> String {
        self.log("WARN", message.as_ref())
    }

    pub fn error(&self, message: impl AsRef<str>) -> String {
        self.log("ERROR", message.as_ref())
    }

    pub fn recent_lines(&self) -> Vec<String> {
        self.ring
            .lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear_ring(&self) {
        if let Ok(mut guard) = self.ring.lock() {
            guard.clear();
        }
    }

    pub fn read_redacted_log_file(&self) -> Option<String> {
        fs::read_to_string(&self.log_file)
            .ok()
            .map(|content| redact_text(&content))
    }

    fn rotate_if_needed(&self) {
        let size = fs::metadata(&self.log_file).map(|m| m.len()).unwrap_or(0);
        if size < MAX_LOG_BYTES {
            return;
        }
        for idx in (1..MAX_LOG_BACKUPS).rev() {
            let src = self.backup_path(idx);
            let dst = self.backup_path(idx + 1);
            if src.exists() {
                let _ = fs::rename(&src, &dst);
            }
        }
        let first_backup = self.backup_path(1);
        let _ = fs::rename(&self.log_file, &first_backup);
    }

    fn backup_path(&self, index: usize) -> PathBuf {
        let mut p = self.log_file.as_os_str().to_os_string();
        p.push(format!(".{index}"));
        PathBuf::from(p)
    }

    /// 按设定的保留天数（0 为永久保留）自动清理过期轮转日志备份与超期日志行
    pub fn prune_old_logs(&self, retention_days: u16) {
        if retention_days == 0 {
            return;
        }
        let Ok(_fguard) = self.file_lock.lock() else {
            return;
        };
        let cutoff = Utc::now() - chrono::Duration::days(i64::from(retention_days));
        let cutoff_date_prefix = cutoff.format("[%Y-%m-%d %H:%M:%S]").to_string();

        for idx in 1..=MAX_LOG_BACKUPS {
            let bp = self.backup_path(idx);
            if let Ok(meta) = fs::metadata(&bp) {
                if let Ok(modified) = meta.modified() {
                    let mod_dt: chrono::DateTime<Utc> = modified.into();
                    if mod_dt < cutoff {
                        let _ = fs::remove_file(&bp);
                    }
                }
            }
        }

        if let Ok(content) = fs::read_to_string(&self.log_file) {
            let total_lines = content.lines().count();
            if total_lines > 0 {
                let kept: Vec<&str> = content
                    .lines()
                    .filter(|line| {
                        if line.starts_with("[20") && line.len() >= 21 {
                            &line[..21] >= cutoff_date_prefix.as_str()
                        } else {
                            true
                        }
                    })
                    .collect();
                if kept.len() < total_lines {
                    let joined = if kept.is_empty() {
                        String::new()
                    } else {
                        format!("{}\n", kept.join("\n"))
                    };
                    let _ = fs::write(&self.log_file, joined);
                }
            }
        }
    }
}
