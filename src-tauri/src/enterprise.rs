use crate::config::{redact_text, AppLogger};
use crate::crypto::{decrypt_portable_backup, encrypt_portable_backup};
use crate::db::Database;
use crate::domain::{
    AdvancedFilterRequest, AutomationRule, BackupRestoreOutcome, BatchAttachmentExportOutcome,
    BatchLinkVisitItem, BatchLinkVisitOutcome, ContentFilterHit, DeviceCodeChallenge, EmailAccount,
    EnterpriseSettings, FilterConditionItem, Group, MailMessageSummary, ParsedMailMessage,
    ProxyConfig, SecurityAuditOutcome, SecurityFinding, Tag, TotpLivePreview, UiPreferences,
    UpdateCheckOutcome, WebhookConfig,
};
use crate::mail_parser::{extract_matches, validate_custom_regex};
use crate::net_proxy::{build_http_client, build_http_client_pinned};
/// 自动化规则邮件转发（兼容 `save_eml = false` 免落盘模式与 `Graph ⇄ SMTP` 双栈自动投递）
async fn forward_parsed_automation_message(
    account: &EmailAccount,
    forward_to: &str,
    msg: &ParsedMailMessage,
    proxy: Option<&ProxyConfig>,
) -> (crate::domain::SendStatus, String) {
    use crate::domain::{OutgoingAttachment, OutgoingDraft, ProtocolType, SendStatus};
    use crate::graph_client::send_via_graph;
    use crate::mail_parser::{ MAX_RAW_MESSAGE_SIZE};
    use crate::protocols_mail::send_via_smtp;

    let targets: Vec<String> = forward_to
        .split([',', ';'])
        .map(str::trim)
        .filter(|s| s.contains('@'))
        .map(|s| s.to_lowercase())
        .collect();
    if targets.is_empty() {
        return (
            SendStatus::ValidationError,
            "自动转发目标邮箱地址格式无效".to_string(),
        );
    }

    let orig_subj = msg.subject.trim();
    let fwd_subject = if orig_subj.is_empty() {
        "Fwd: （无主题）".to_string()
    } else if orig_subj.to_ascii_lowercase().starts_with("fwd:")
        || orig_subj.to_ascii_lowercase().starts_with("fw:")
    {
        orig_subj.to_string()
    } else {
        format!("Fwd: {orig_subj}")
    };

    let header_note = format!(
        "---------- MailDesk 自动转发邮件 ----------\n收件账号: {}\n原发件人: {}\n原主　题: {}\n时间: {}\n\n",
        account.email,
        if msg.sender_name.trim().is_empty() {
            msg.sender.clone()
        } else {
            format!("{} <{}>", msg.sender_name.trim(), msg.sender)
        },
        if orig_subj.is_empty() { "（无主题）" } else { orig_subj },
        msg.received_at.as_deref().unwrap_or("刚刚")
    );
    let text_body = format!("{header_note}{}", msg.text_body);
    let html_body = if !msg.html_body.trim().is_empty() {
        format!(
            "<div style=\"font-family:system-ui,sans-serif;font-size:12.5px;color:#475569;background:#f8fafc;border:1px solid #e2e8f0;border-radius:10px;padding:10px 14px;margin-bottom:14px;white-space:pre-wrap;\">{}</div>{}",
            escape_html_min(header_note.trim()),
            msg.html_body
        )
    } else {
        String::new()
    };

    // 若开启了落盘或携带了原始字节，额外附上原始 original-message.eml 供归档；
    // 注意：Graph 直接发信 JSON 载荷存在 3 MiB 硬限制，因此 Graph 通道当 `raw_eml.len() > 2_800_000` 时自动跳过附加 `.eml` 原件！
    const GRAPH_AUTO_FORWARD_MAX_EML_BYTES: usize = 2_800_000;
    let max_eml_for_primary = if account.protocol == ProtocolType::Graph {
        GRAPH_AUTO_FORWARD_MAX_EML_BYTES
    } else {
        MAX_RAW_MESSAGE_SIZE
    };
    let mut attachments = Vec::new();
    let eml_opt = if !msg.raw_eml.is_empty() && msg.raw_eml.len() <= max_eml_for_primary {
        Some(msg.raw_eml.clone())
    } else if !msg.eml_path.is_empty() && Path::new(&msg.eml_path).is_file() {
        fs::read(&msg.eml_path)
            .ok()
            .filter(|b| !b.is_empty() && b.len() <= max_eml_for_primary)
    } else {
        None
    };
    let attached_eml_len = eml_opt.as_ref().map(|b| b.len()).unwrap_or(0);
    if let Some(raw_bytes) = eml_opt {
        attachments.push(OutgoingAttachment {
            filename: "original-message.eml".to_string(),
            content_type: "message/rfc822".to_string(),
            path: String::new(),
            content_base64: BASE64_STD.encode(&raw_bytes),
            size: raw_bytes.len(),
        });
    }

    let draft = OutgoingDraft {
        to: targets,
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: String::new(),
        importance: "normal".to_string(),
        subject: fwd_subject,
        text_body,
        html_body,
        attachments,
    };

    if account.protocol == ProtocolType::Graph {
        let (g_st, g_det) = send_via_graph(account, &draft, proxy).await;
        if g_st.is_success() || !account.is_microsoft_oauth() {
            return (g_st, g_det);
        }
        let smtp_acc = account.with_outlook_imap_defaults(None);
        let (s_st, s_det) = send_via_smtp(&smtp_acc, &draft, proxy).await;
        if s_st.is_success() {
            (s_st, s_det)
        } else {
            (g_st, format!("Graph ({g_det}) / SMTP ({s_det})"))
        }
    } else {
        let (s_st, s_det) = send_via_smtp(account, &draft, proxy).await;
        if s_st.is_success() || !account.is_microsoft_oauth() {
            return (s_st, s_det);
        }
        let graph_acc = account.with_outlook_graph_defaults();
        let mut graph_draft = draft;
        if attached_eml_len > GRAPH_AUTO_FORWARD_MAX_EML_BYTES {
            graph_draft.attachments.clear();
        }
        let (g_st, g_det) = send_via_graph(&graph_acc, &graph_draft, proxy).await;
        if g_st.is_success() {
            (g_st, g_det)
        } else {
            (s_st, s_det)
        }
    }
}
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use chrono::Utc;
use data_encoding::BASE32_NOPAD;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use hmac::{Hmac, Mac};
use lru::LruCache;
use regex::Regex;
use serde_json::{json, Value};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::net::{IpAddr, ToSocketAddrs};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use url::Url;

type HmacSha256 = Hmac<Sha256>;
type HmacSha1 = Hmac<Sha1>;

// ======================== EML 原子存储 ========================

pub fn save_eml_atomic(
    eml_root: &Path,
    account_id: i64,
    folder: &str,
    provider_message_id: &str,
    raw_eml: &[u8],
) -> Result<String, String> {
    if raw_eml.is_empty() {
        return Ok(String::new());
    }
    let dir = eml_root.join(account_id.to_string());
    fs::create_dir_all(&dir).map_err(|e| format!("无法创建 EML 目录: {e}"))?;
    let mut hasher = Sha256::new();
    hasher.update(folder.as_bytes());
    hasher.update(b"\0");
    hasher.update(provider_message_id.as_bytes());
    let hex_name = hex::encode(hasher.finalize());
    let target = dir.join(format!("{hex_name}.eml"));
    let tmp = dir.join(format!("{hex_name}.eml.tmp"));
    fs::write(&tmp, raw_eml).map_err(|e| format!("写入临时 EML 失败: {e}"))?;
    fs::rename(&tmp, &target).map_err(|e| format!("保存 EML 文件失败: {e}"))?;
    Ok(target.to_string_lossy().into_owned())
}

// ======================== TOTP 动态码与剪贴板安全清理 ========================

pub fn generate_totp_preview(raw_secret: &str) -> Result<TotpLivePreview, String> {
    let cleaned: String = raw_secret
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .flat_map(|c| c.to_uppercase())
        .collect();
    let unpadded = cleaned.trim_end_matches('=');
    if unpadded.is_empty() || unpadded.len() > 256 {
        return Err("TOTP 密钥为空或超出长度限制".to_string());
    }
    let key_bytes = BASE32_NOPAD
        .decode(unpadded.as_bytes())
        .map_err(|_| "TOTP Base32 密钥格式无效".to_string())?;
    if key_bytes.is_empty() {
        return Err("TOTP 密钥解码后为空".to_string());
    }

    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let counter = secs / 30;
    let remaining_seconds = (30 - (secs % 30)) as u8;
    let mut mac =
        HmacSha1::new_from_slice(&key_bytes).map_err(|_| "TOTP HMAC 初始化失败".to_string())?;
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = (digest[19] & 0x0f) as usize;
    let binary = (((digest[offset] & 0x7f) as u32) << 24)
        | ((digest[offset + 1] as u32) << 16)
        | ((digest[offset + 2] as u32) << 8)
        | (digest[offset + 3] as u32);
    let code = binary % 1_000_000;
    Ok(TotpLivePreview {
        code: format!("{code:06}"),
        remaining_seconds,
        period: 30,
    })
}

pub fn generate_totp_code(raw_secret: &str) -> Result<String, String> {
    generate_totp_preview(raw_secret).map(|p| p.code)
}

fn constant_time_eq_ascii_hex(a: &str, b: &str) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (ba, bb) in a.bytes().zip(b.bytes()) {
        diff |= ba.to_ascii_lowercase() ^ bb.to_ascii_lowercase();
    }
    diff == 0
}

pub fn hash_app_lock_pin(pin: &str) -> String {
    let clean = pin.trim();
    if clean.is_empty() {
        return String::new();
    }
    let mut salt = [0u8; 16];
    rand::RngCore::fill_bytes(&mut rand::thread_rng(), &mut salt);
    let salt_hex = hex::encode(salt);
    let mut hasher = Sha256::new();
    hasher.update(b"maildesk-app-lock-pin-v2:");
    hasher.update(salt_hex.as_bytes());
    hasher.update(b":");
    hasher.update(clean.as_bytes());
    let digest_hex = hex::encode(hasher.finalize());
    format!("v2${salt_hex}${digest_hex}")
}

pub fn verify_app_lock_pin(pin: &str, expected_hash: &str) -> bool {
    let expected = expected_hash.trim();
    if expected.is_empty() {
        return true;
    }
    let clean = pin.trim();
    if clean.is_empty() {
        return false;
    }
    if let Some(rest) = expected.strip_prefix("v2$") {
        let Some((salt_hex, expected_digest)) = rest.split_once('$') else {
            return false;
        };
        if salt_hex.is_empty() || expected_digest.len() != 64 {
            return false;
        }
        let mut hasher = Sha256::new();
        hasher.update(b"maildesk-app-lock-pin-v2:");
        hasher.update(salt_hex.as_bytes());
        hasher.update(b":");
        hasher.update(clean.as_bytes());
        let actual_digest = hex::encode(hasher.finalize());
        constant_time_eq_ascii_hex(&actual_digest, expected_digest)
    } else {
        // 无缝兼容已存库的旧版 v1 无盐 PIN 哈希
        let mut hasher = Sha256::new();
        hasher.update(b"maildesk-app-lock-pin-v1:");
        hasher.update(clean.as_bytes());
        let actual_v1 = hex::encode(hasher.finalize());
        constant_time_eq_ascii_hex(&actual_v1, expected)
    }
}

static GLOBAL_CLIPBOARD: std::sync::OnceLock<std::sync::Mutex<Option<arboard::Clipboard>>> =
    std::sync::OnceLock::new();

static CLIPBOARD_BURN_SEQ: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

/// 读取系统剪贴板纯文本（复用进程生命周期常驻 `arboard::Clipboard` 单例；剪贴板为空或非文本内容时返回空串）
pub fn read_system_clipboard_text() -> Result<String, String> {
    let mutex = GLOBAL_CLIPBOARD.get_or_init(|| std::sync::Mutex::new(None));
    let mut guard = mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if guard.is_none() {
        *guard = Some(
            arboard::Clipboard::new().map_err(|e| format!("无法访问系统剪贴板: {e}"))?,
        );
    }
    match guard.as_mut().expect("clipboard initialized").get_text() {
        Ok(text) => Ok(text),
        Err(arboard::Error::ContentNotAvailable) => Ok(String::new()),
        Err(first_err) => match arboard::Clipboard::new() {
            Ok(mut fresh) => {
                let retry_res = fresh.get_text();
                *guard = Some(fresh);
                match retry_res {
                    Ok(text) => Ok(text),
                    Err(arboard::Error::ContentNotAvailable) => Ok(String::new()),
                    Err(e) => Err(format!("读取剪贴板失败: {e}")),
                }
            }
            Err(_) => {
                *guard = None;
                Err(format!("无法访问系统剪贴板: {first_err}"))
            }
        },
    }
}

/// 写入纯文本至系统剪贴板（复用进程生命周期常驻 `arboard::Clipboard` 单例，杜绝 Linux X11/Wayland 局部实例 Drop 导致复制内容丢失）
pub fn write_system_clipboard_text(text: &str) -> Result<(), String> {
    let mutex = GLOBAL_CLIPBOARD.get_or_init(|| std::sync::Mutex::new(None));
    let mut guard = mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if guard.is_none() {
        *guard = Some(
            arboard::Clipboard::new().map_err(|e| format!("无法访问系统剪贴板: {e}"))?,
        );
    }
    if let Err(first_err) = guard
        .as_mut()
        .expect("clipboard initialized")
        .set_text(text.to_owned())
    {
        match arboard::Clipboard::new() {
            Ok(mut fresh) => {
                let retry_res = fresh.set_text(text.to_owned());
                *guard = Some(fresh);
                retry_res.map_err(|e| format!("写入剪贴板失败: {e}"))?;
            }
            Err(_) => {
                *guard = None;
                return Err(format!("写入剪贴板失败: {first_err}"));
            }
        }
    }
    Ok(())
}

fn clear_global_clipboard_if_hash_matches(expected_hash: [u8; 32]) {
    let mutex = GLOBAL_CLIPBOARD.get_or_init(|| std::sync::Mutex::new(None));
    let mut guard = mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if guard.is_none() {
        *guard = arboard::Clipboard::new().ok();
    }
    if let Some(cb) = guard.as_mut() {
        if let Ok(current) = cb.get_text() {
            let cur_hash: [u8; 32] = Sha256::digest(current.as_bytes()).into();
            if cur_hash == expected_hash {
                let _ = cb.clear();
            }
        }
    }
}

/// 写入纯文本至系统剪贴板，并在 `burn_seconds > 0` 时基于 SHA-256 指纹启动不留明文的阅后即焚定时器
pub fn copy_text_with_optional_burn(text: &str, burn_seconds: u32) -> Result<(), String> {
    if text.is_empty() {
        return Ok(());
    }
    write_system_clipboard_text(text)?;

    if burn_seconds > 0 {
        let seq = CLIPBOARD_BURN_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let expected_hash: [u8; 32] = Sha256::digest(text.as_bytes()).into();
        let secs = u64::from(burn_seconds.clamp(5, 600));
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(secs)).await;
            if CLIPBOARD_BURN_SEQ.load(std::sync::atomic::Ordering::SeqCst) != seq {
                return;
            }
            let _ = tokio::task::spawn_blocking(move || {
                clear_global_clipboard_if_hash_matches(expected_hash);
            })
            .await;
        });
    }
    Ok(())
}

pub fn copy_totp_with_auto_clear(totp_secret: &str) -> Result<String, String> {
    let code = generate_totp_code(totp_secret)?;
    copy_text_with_optional_burn(&code, 30)?;
    Ok(code)
}

// ======================== 公网 IP 校验（SSRF 防护） ========================

pub fn is_public_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            !v4.is_private()
                && !v4.is_loopback()
                && !v4.is_link_local()
                && !v4.is_broadcast()
                && !v4.is_documentation()
                && !v4.is_unspecified()
                && !v4.is_multicast()
                // Carrier-grade NAT 100.64.0.0/10
                && !(v4.octets()[0] == 100 && (64..=127).contains(&v4.octets()[1]))
                // RFC 2544 基准测试与 Fake-IP 保留网段 198.18.0.0/15
                && !(v4.octets()[0] == 198 && (v4.octets()[1] == 18 || v4.octets()[1] == 19))
                // AWS/Cloud metadata 169.254.x.x covered by link_local
                && v4.octets()[0] != 0
        }
        IpAddr::V6(v6) => {
            if let Some(mapped_v4) = v6.to_ipv4_mapped() {
                return is_public_ip(&IpAddr::V4(mapped_v4));
            }
            !v6.is_loopback()
                && !v6.is_unspecified()
                && !v6.is_multicast()
                // Unique local fc00::/7 & link-local fe80::/10
                && (v6.segments()[0] & 0xfe00) != 0xfc00
                && (v6.segments()[0] & 0xffc0) != 0xfe80
        }
    }
}

/// 判断主机名是否属于本地回环、内网保留后缀或知名通配 DNS Rebinding 反射域名
pub fn is_blocked_local_or_rebinding_host(low_host: &str) -> bool {
    let low = low_host
        .trim()
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase();
    low.is_empty()
        || low == "localhost"
        || low.ends_with(".localhost")
        || low.ends_with(".local")
        || low.ends_with(".internal")
        || low == "nip.io"
        || low.ends_with(".nip.io")
        || low == "sslip.io"
        || low.ends_with(".sslip.io")
        || low == "localtest.me"
        || low.ends_with(".localtest.me")
        || low == "lvh.me"
        || low.ends_with(".lvh.me")
}

/// 判断是否为本机透明 TUN 虚拟网卡常用的 Fake-IP 段 (`198.18.0.0/15`)
fn is_tun_fake_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.octets()[0] == 198 && (v4.octets()[1] == 18 || v4.octets()[1] == 19),
        IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .map(|v4| v4.octets()[0] == 198 && (v4.octets()[1] == 18 || v4.octets()[1] == 19))
            .unwrap_or(false),
    }
}

/// 判断域名 DNS 解析出的目标 IP 是否安全（允许公网 IP 及透明 TUN `198.18.0.0/15`，严格拦截其余一切私网/回环/链路本地/元数据地址）
pub fn is_allowed_resolved_outbound_ip(ip: &IpAddr) -> bool {
    is_public_ip(ip) || is_tun_fake_ip(ip)
}

pub fn verify_host_resolves_public(host: &str, port: u16) -> Result<(), String> {
    let _ = resolve_verified_outbound_addrs(host, port, false)?;
    Ok(())
}

/// 解析并校验出站目标主机，在直连模式下返回已通过安全校验的 `SocketAddr` 列表供 `resolve_to_addrs` 绑定以防御 DNS Rebinding
pub fn resolve_verified_outbound_addrs(
    host: &str,
    port: u16,
    via_proxy: bool,
) -> Result<Vec<std::net::SocketAddr>, String> {
    let low = host
        .trim()
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if is_blocked_local_or_rebinding_host(&low) {
        return Err("安全策略禁止访问本地回环、内网保留或 DNS 反射重绑定主机".to_string());
    }
    if let Ok(ip) = low.parse::<IpAddr>() {
        if !is_public_ip(&ip) {
            return Err("安全策略禁止访问私网或保留 IP 地址".to_string());
        }
        return Ok(vec![std::net::SocketAddr::new(ip, port)]);
    }
    if via_proxy {
        return Ok(Vec::new());
    }
    let addrs: Vec<_> = (low.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| format!("DNS 解析主机 {host} 失败: {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("主机 {host} 未解析到任何 IP 地址"));
    }
    for sa in &addrs {
        if !is_allowed_resolved_outbound_ip(&sa.ip()) {
            return Err(format!("主机 {host} 解析到私网或回环地址，已阻断 SSRF 风险"));
        }
    }
    Ok(addrs)
}

/// 代理感知的出站 SSRF 主机安全校验：
/// - 任何情况下均严禁访问 localhost/.local/.internal、.nip.io/.sslip.io/localtest.me/lvh.me 及字面量私网/保留段 IP；
/// - 直连模式下拦截所有非 `198.18.0.0/15` 的私网/回环解析结果；
/// - 当流量实际经由代理/全局前置代理隧道转发时，交由代理端解析域名。
pub fn verify_host_safe_for_outbound(host: &str, port: u16, via_proxy: bool) -> Result<(), String> {
    let _ = resolve_verified_outbound_addrs(host, port, via_proxy)?;
    Ok(())
}

// ======================== 远程图片安全下载与魔数嗅探 ========================

const MAX_REMOTE_IMAGES: usize = 20;
const MAX_REMOTE_IMAGE_BYTES: usize = 3 * 1024 * 1024;
const MAX_REMOTE_TOTAL_BYTES: usize = 12 * 1024 * 1024;
const CACHE_MAX_BYTES: usize = 24 * 1024 * 1024;

pub struct RemoteImageCache {
    lru: Mutex<(LruCache<String, (String, Vec<u8>)>, usize)>,
    failed: Mutex<HashMap<String, std::time::Instant>>,
}

impl RemoteImageCache {
    pub fn new() -> Self {
        Self {
            lru: Mutex::new((LruCache::new(NonZeroUsize::new(96).unwrap()), 0)),
            failed: Mutex::new(HashMap::new()),
        }
    }

    pub fn get(&self, url: &str) -> Option<(String, Vec<u8>)> {
        let mut guard = self.lru.lock().ok()?;
        guard.0.get(url).cloned()
    }

    /// 零网络纯内存命中提取：在 <0.05ms 内返回当前已缓存的远程图片，供点信首屏瞬时直出
    pub fn cached_map(&self, urls: &[String]) -> HashMap<String, (String, Vec<u8>)> {
        let mut out = HashMap::new();
        let mut total_bytes = 0usize;
        for u in urls.iter().take(MAX_REMOTE_IMAGES) {
            if let Some((mime, bytes)) = self.get(u) {
                if total_bytes + bytes.len() <= MAX_REMOTE_TOTAL_BYTES {
                    total_bytes += bytes.len();
                    out.insert(u.clone(), (mime, bytes));
                }
            }
        }
        out
    }

    pub fn is_recently_failed(&self, url: &str) -> bool {
        let Ok(mut guard) = self.failed.lock() else {
            return false;
        };
        if let Some(&ts) = guard.get(url) {
            if ts.elapsed() < Duration::from_secs(120) {
                return true;
            }
            guard.remove(url);
        }
        false
    }

    pub fn mark_failed(&self, url: String) {
        if let Ok(mut guard) = self.failed.lock() {
            if guard.len() > 512 {
                guard.clear();
            }
            guard.insert(url, std::time::Instant::now());
        }
    }

    pub fn clear_failed_for(&self, urls: &[String]) {
        if let Ok(mut guard) = self.failed.lock() {
            for u in urls {
                guard.remove(u);
            }
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.lru.lock() {
            guard.0.clear();
            guard.1 = 0;
        }
        if let Ok(mut guard) = self.failed.lock() {
            guard.clear();
        }
    }

    pub fn insert(&self, url: String, mime: String, data: Vec<u8>) {
        if let Ok(mut f) = self.failed.lock() {
            f.remove(&url);
        }
        if let Ok(mut guard) = self.lru.lock() {
            let new_len = data.len();
            if new_len > MAX_REMOTE_IMAGE_BYTES {
                return;
            }
            if let Some((_, old)) = guard.0.pop(&url) {
                guard.1 = guard.1.saturating_sub(old.len());
            }
            while guard.1 + new_len > CACHE_MAX_BYTES || guard.0.len() >= 96 {
                if let Some((_, (_, evicted))) = guard.0.pop_lru() {
                    guard.1 = guard.1.saturating_sub(evicted.len());
                } else {
                    break;
                }
            }
            guard.1 += new_len;
            guard.0.put(url, (mime, data));
        }
    }
}

pub fn sniff_image_magic(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

async fn validate_safe_image_url_async(
    raw_url: &str,
    via_proxy: bool,
) -> Result<(Url, String, Vec<std::net::SocketAddr>), String> {
    if raw_url.len() > 4096 || raw_url.chars().any(|c| c.is_control()) {
        return Err("图片 URL 超长或含控制字符".to_string());
    }
    let parsed = Url::parse(raw_url).map_err(|_| "无效的图片 URL".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("仅允许 http/https 图片协议".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("禁止包含凭据的图片 URL".to_string());
    }
    let host_raw = parsed.host_str().ok_or_else(|| "图片 URL 缺少主机名".to_string())?;
    let host = host_raw.trim_matches(['[', ']']).trim_end_matches('.').to_ascii_lowercase();
    if is_blocked_local_or_rebinding_host(&host) {
        return Err("禁止访问本地、内网保留或 DNS 反射重绑定主机名".to_string());
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        if !is_public_ip(&ip) {
            return Err("禁止加载私网或保留网段 IP 图片".to_string());
        }
        let port = parsed.port_or_known_default().unwrap_or(80);
        return Ok((parsed, host, vec![std::net::SocketAddr::new(ip, port)]));
    }

    // 直连模式下使用异步非阻塞 DNS 解析校验并锁定 IP（防 DNS Rebinding）；代理模式下由远端代理解析
    let mut resolved = Vec::new();
    if !via_proxy {
        let port = parsed.port_or_known_default().unwrap_or(80);
        let addrs = tokio::time::timeout(
            Duration::from_millis(2200),
            tokio::net::lookup_host((host.as_str(), port)),
        )
        .await
        .map_err(|_| "图片域名 DNS 解析超时".to_string())?
        .map_err(|e| format!("图片域名 DNS 解析失败: {e}"))?;
        for sa in addrs {
            if !is_allowed_resolved_outbound_ip(&sa.ip()) {
                return Err("图片域名解析结果包含私网或回环 IP".to_string());
            }
            resolved.push(sa);
        }
        if resolved.is_empty() {
            return Err("图片域名未返回可用 IP".to_string());
        }
    }
    Ok((parsed, host, resolved))
}

async fn download_one_remote_image(
    proxy_client: &reqwest::Client,
    proxy: Option<&ProxyConfig>,
    initial_url: &str,
    via_proxy: bool,
) -> Option<(String, Vec<u8>)> {
    let (mut current, mut cur_host, mut pinned_addrs) =
        validate_safe_image_url_async(initial_url, via_proxy).await.ok()?;
    for _hop in 0..=3 {
        let hop_client = if via_proxy || pinned_addrs.is_empty() {
            proxy_client.clone()
        } else {
            build_http_client_pinned(proxy, 5, Some((&cur_host, &pinned_addrs))).ok()?
        };
        let mut resp = hop_client
            .get(current.as_str())
            .header("User-Agent", "MailDesk/1.0 (email image viewer)")
            .send()
            .await
            .ok()?;
        let code = resp.status().as_u16();
        if matches!(code, 301 | 302 | 303 | 307 | 308) {
            let loc = resp.headers().get("location")?.to_str().ok()?;
            let next_url = current.join(loc).ok()?;
            let (next_parsed, next_host, next_addrs) =
                validate_safe_image_url_async(next_url.as_str(), via_proxy).await.ok()?;
            current = next_parsed;
            cur_host = next_host;
            pinned_addrs = next_addrs;
            continue;
        }
        if !(200..300).contains(&code) {
            return None;
        }
        if let Some(cl) = resp.content_length() {
            if cl as usize > MAX_REMOTE_IMAGE_BYTES {
                return None;
            }
        }
        let mut buf = Vec::new();
        while let Ok(Some(chunk)) = resp.chunk().await {
            if buf.len() + chunk.len() > MAX_REMOTE_IMAGE_BYTES {
                return None;
            }
            buf.extend_from_slice(&chunk);
        }
        let mime = sniff_image_magic(&buf)?;
        return Some((mime.to_string(), buf));
    }
    None
}

pub async fn download_remote_images_for_html(
    urls: &[String],
    cache: &Arc<RemoteImageCache>,
    proxy: Option<&ProxyConfig>,
) -> HashMap<String, (String, Vec<u8>)> {
    let mut result = HashMap::new();
    let mut pending = Vec::new();
    let mut total_bytes = 0usize;

    for u in urls.iter().take(MAX_REMOTE_IMAGES) {
        if let Some((mime, bytes)) = cache.get(u) {
            if total_bytes + bytes.len() <= MAX_REMOTE_TOTAL_BYTES {
                total_bytes += bytes.len();
                result.insert(u.clone(), (mime, bytes));
            }
        } else if !cache.is_recently_failed(u) {
            pending.push(u.clone());
        }
    }
    if pending.is_empty() {
        return result;
    }

    let via_proxy = proxy.is_some() || crate::net_proxy::current_upstream_proxy().is_some();
    let Ok(client) = build_http_client(proxy, 5) else {
        return result;
    };

    // 每批 8 个并发请求（5 秒快速超时 + 失败负缓存，绝不拖累其它操作）
    for chunk in pending.chunks(8) {
        let mut handles = Vec::new();
        for url in chunk {
            let c = client.clone();
            let px = proxy.cloned();
            let u = url.clone();
            handles.push(tokio::spawn(async move {
                let got = download_one_remote_image(&c, px.as_ref(), &u, via_proxy).await;
                (u, got)
            }));
        }
        for h in handles {
            if let Ok((u, outcome)) = h.await {
                match outcome {
                    Some((mime, bytes)) => {
                        if total_bytes + bytes.len() <= MAX_REMOTE_TOTAL_BYTES {
                            total_bytes += bytes.len();
                            cache.insert(u.clone(), mime.clone(), bytes.clone());
                            result.insert(u, (mime, bytes));
                        }
                    }
                    None => {
                        cache.mark_failed(u);
                    }
                }
            }
        }
    }
    result
}

// ======================== 多平台强提醒推送模板与自动化规则 ========================

/// 内置免手动配置白名单的官方即时通讯与手机强提醒网关主机（仍强制执行 HTTPS + 公网 DNS 防 SSRF 校验）
pub const BUILTIN_TRUSTED_WEBHOOK_HOSTS: &[&str] = &[
    "api.telegram.org",
    "api.day.app",
    "open.feishu.cn",
    "open.larksuite.com",
    "oapi.dingtalk.com",
    "qyapi.weixin.qq.com",
    "discord.com",
    "discordapp.com",
];

#[derive(Debug, Clone)]
pub struct WebhookPushMessage {
    pub account_email: String,
    pub sender: String,
    pub subject: String,
    pub primary_code: String,
    pub all_matches: Vec<String>,
    pub primary_link: Option<String>,
    pub is_test: bool,
}

/// 根据平台类型将用户填写的简写 Token / Bark Key 自动展开为完整官方 HTTPS 接口地址
pub fn normalize_webhook_target_url(webhook: &WebhookConfig) -> String {
    let raw = webhook.url.trim();
    if raw.is_empty() {
        return String::new();
    }
    let plat = webhook.platform.trim().to_ascii_lowercase();
    if !raw.starts_with("http://") && !raw.starts_with("https://") {
        if plat == "telegram" {
            let tok = raw.trim_start_matches("bot");
            return format!("https://api.telegram.org/bot{tok}/sendMessage");
        }
        if plat == "bark" {
            let key = raw.trim_matches('/');
            return format!("https://api.day.app/{key}");
        }
    }
    if plat == "telegram" && raw.starts_with("https://api.telegram.org/bot") && !raw.ends_with("/sendMessage") {
        return format!("{}/sendMessage", raw.trim_end_matches('/'));
    }
    raw.to_string()
}

pub fn validate_webhook_url(raw_url: &str, allowed_hosts: &[String]) -> Result<Url, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err("推送接口 URL 不能为空且长度不超过 2048 字符".to_string());
    }
    let parsed = Url::parse(trimmed).map_err(|_| "推送接口 URL 格式无效（必须为完整 https:// 地址或对应平台的 Token/Key）".to_string())?;
    if parsed.scheme() != "https" {
        return Err("安全策略仅允许 HTTPS 协议的推送地址".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() || parsed.fragment().is_some() {
        return Err("推送 URL 严禁包含用户名、密码或 # 片段".to_string());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "推送 URL 缺少主机名".to_string())?
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let mut allow_set: HashSet<String> = allowed_hosts
        .iter()
        .map(|h| h.trim().trim_end_matches('.').to_ascii_lowercase())
        .filter(|h| !h.is_empty())
        .collect();
    for &trusted in BUILTIN_TRUSTED_WEBHOOK_HOSTS {
        allow_set.insert(trusted.to_string());
    }
    if !allow_set.contains(&host) {
        return Err(format!(
            "主机 {host} 不在允许白名单中，请先在“Webhook 允许主机”中添加"
        ));
    }
    let via_upstream = crate::net_proxy::current_upstream_proxy().is_some();
    verify_host_safe_for_outbound(&host, parsed.port().unwrap_or(443), via_upstream)?;
    Ok(parsed)
}

fn validate_webhook_url_with_proxy(
    raw_url: &str,
    allowed_hosts: &[String],
    proxy: Option<&ProxyConfig>,
) -> Result<(Url, String, Vec<std::net::SocketAddr>), String> {
    if raw_url.len() > 2048 || raw_url.chars().any(|c| c.is_control()) {
        return Err("Webhook URL 长度超限或包含非法字符".to_string());
    }
    let parsed = Url::parse(raw_url).map_err(|_| "Webhook URL 格式无效".to_string())?;
    if parsed.scheme() != "https" {
        return Err("安全策略要求 Webhook 必须使用 HTTPS 协议".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("Webhook URL 禁止内嵌用户名或密码".to_string());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "Webhook URL 缺少主机名".to_string())?
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let mut allow_set: HashSet<String> = allowed_hosts
        .iter()
        .map(|h| h.trim().trim_end_matches('.').to_ascii_lowercase())
        .filter(|h| !h.is_empty())
        .collect();
    for &trusted in BUILTIN_TRUSTED_WEBHOOK_HOSTS {
        allow_set.insert(trusted.to_string());
    }
    if !allow_set.contains(&host) {
        return Err(format!(
            "主机 {host} 不在允许白名单中，请先在“Webhook 允许主机”中添加"
        ));
    }
    let via_proxy = proxy.is_some() || crate::net_proxy::current_upstream_proxy().is_some();
    let pinned_addrs =
        resolve_verified_outbound_addrs(&host, parsed.port().unwrap_or(443), via_proxy)?;
    Ok((parsed, host, pinned_addrs))
}

fn escape_html_min(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub async fn push_webhook(
    webhook: &WebhookConfig,
    allowed_hosts: &[String],
    payload: &Value,
) -> Result<(), String> {
    let normalized = normalize_webhook_target_url(webhook);
    let (valid_url, host, pinned_addrs) =
        validate_webhook_url_with_proxy(&normalized, allowed_hosts, None)?;
    let body_bytes = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
    if body_bytes.len() > 64 * 1024 {
        return Err("Webhook 载荷超过 64 KiB 上限".to_string());
    }
    let client = build_http_client_pinned(None, 12, Some((&host, &pinned_addrs)))?;
    let mut req = client
        .post(valid_url.as_str())
        .header("Content-Type", "application/json")
        .header("User-Agent", "MailDesk/1.5");

    if !webhook.secret.is_empty() {
        let mut mac = HmacSha256::new_from_slice(webhook.secret.as_bytes())
            .map_err(|_| "Webhook HMAC 初始化失败".to_string())?;
        mac.update(&body_bytes);
        let sig = hex::encode(mac.finalize().into_bytes());
        req = req.header("X-MailDesk-Signature", format!("sha256={sig}"));
    }

    let resp = req
        .body(body_bytes)
        .send()
        .await
        .map_err(|e| format!("Webhook 推送请求失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Webhook 服务返回非成功状态: HTTP {}", resp.status()));
    }
    Ok(())
}

/// 按所选平台（Telegram / iOS Bark / 飞书 / 钉钉 / 企业微信 / 通用 JSON）构造原生消息卡片并推送
pub async fn push_formatted_webhook(
    webhook: &WebhookConfig,
    allowed_hosts: &[String],
    msg: &WebhookPushMessage,
) -> Result<String, String> {
    push_formatted_webhook_with_proxy(webhook, allowed_hosts, msg, None).await
}

/// 支持透传账号/全局代理路由且在直连模式下绑定已校验 IP 的多平台推送
pub async fn push_formatted_webhook_with_proxy(
    webhook: &WebhookConfig,
    allowed_hosts: &[String],
    msg: &WebhookPushMessage,
    proxy: Option<&ProxyConfig>,
) -> Result<String, String> {
    let plat = webhook.platform.trim().to_ascii_lowercase();
    let normalized = normalize_webhook_target_url(webhook);
    let (mut target_url, target_host, pinned_addrs) =
        validate_webhook_url_with_proxy(&normalized, allowed_hosts, proxy)?;
    let has_code = !msg.primary_code.trim().is_empty();
    let has_link = msg
        .primary_link
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    let headline = if msg.is_test {
        "MailDesk 通道连通性测试"
    } else if has_code {
        "MailDesk 新验证码到达"
    } else if has_link {
        "MailDesk 新验证链接到达"
    } else {
        "MailDesk 规则命中新邮件"
    };
    let display_code = if has_code {
        msg.primary_code.as_str()
    } else if has_link {
        "点击下方链接完成验证"
    } else {
        "规则命中提醒（无验证码）"
    };

    let (payload, add_custom_hmac) = match plat.as_str() {
        "telegram" => {
            let cid = webhook.chat_id.trim();
            if cid.is_empty() {
                return Err("Telegram 推送必须填写目标 Chat ID（个人或群组数字 ID / @频道名）".to_string());
            }
            let mut lines = vec![
                format!("📬 <b>{}</b>", escape_html_min(headline)),
                "━━━━━━━━━━━━━━".to_string(),
            ];
            if has_code {
                lines.push(format!("🔑 验证码：<code>{}</code>", escape_html_min(&msg.primary_code)));
            }
            lines.push(format!("📧 收件箱：<code>{}</code>", escape_html_min(&msg.account_email)));
            if !msg.subject.trim().is_empty() {
                lines.push(format!("📝 主　题：{}", escape_html_min(&msg.subject)));
            }
            if !msg.sender.trim().is_empty() {
                lines.push(format!("👤 发件人：{}", escape_html_min(&msg.sender)));
            }
            if let Some(link) = msg.primary_link.as_deref().filter(|s| !s.is_empty()) {
                lines.push(format!(
                    "🔗 直达链接：<a href=\"{}\">点击打开验证链接</a>",
                    link.replace('"', "%22")
                ));
            }
            (
                json!({
                    "chat_id": cid,
                    "text": lines.join("\n"),
                    "parse_mode": "HTML",
                    "disable_web_page_preview": true
                }),
                false,
            )
        }
        "bark" => {
            let title = if has_code {
                format!("验证码 {} · MailDesk", msg.primary_code)
            } else {
                headline.to_string()
            };
            let mut body_parts = Vec::new();
            if !msg.subject.trim().is_empty() {
                body_parts.push(format!("主题：{}", msg.subject.trim()));
            }
            if !msg.sender.trim().is_empty() {
                body_parts.push(format!("发件人：{}", msg.sender.trim()));
            }
            if has_code {
                body_parts.push("下拉或长按通知可直接复制验证码".to_string());
            }
            let mut obj = json!({
                "title": title,
                "subtitle": msg.account_email,
                "body": body_parts.join("\n"),
                "group": if webhook.chat_id.trim().is_empty() { "MailDesk" } else { webhook.chat_id.trim() },
                "level": "timeSensitive",
                "isArchive": 1
            });
            if has_code {
                obj["copy"] = json!(msg.primary_code);
                obj["autoCopy"] = json!("1");
            }
            if let Some(link) = msg.primary_link.as_deref().filter(|s| !s.is_empty()) {
                obj["url"] = json!(link);
            }
            (obj, false)
        }
        "feishu" => {
            let mut elements = Vec::new();
            let mut md = format!(
                "**🔑 提取结果**：`{}`\n**📧 收件邮箱**：`{}`",
                display_code, msg.account_email
            );
            if !msg.subject.trim().is_empty() {
                md.push_str(&format!("\n**📝 邮件主题**：{}", msg.subject.trim()));
            }
            if !msg.sender.trim().is_empty() {
                md.push_str(&format!("\n**👤 发件来源**：{}", msg.sender.trim()));
            }
            elements.push(json!({
                "tag": "div",
                "text": { "tag": "lark_md", "content": md }
            }));
            if let Some(link) = msg.primary_link.as_deref().filter(|s| !s.is_empty()) {
                elements.push(json!({
                    "tag": "action",
                    "actions": [{
                        "tag": "button",
                        "text": { "tag": "plain_text", "content": "打开验证 / 激活链接" },
                        "type": "primary",
                        "url": link
                    }]
                }));
            }
            let mut root = json!({
                "msg_type": "interactive",
                "card": {
                    "header": {
                        "template": "blue",
                        "title": { "tag": "plain_text", "content": format!("📬 {headline}") }
                    },
                    "elements": elements
                }
            });
            // 飞书官方机器人签名校验规范：key = "${timestamp}\n${secret}", msg = ""
            if !webhook.secret.trim().is_empty() {
                let ts = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs()
                    .to_string();
                let sign_key = format!("{ts}\n{}", webhook.secret.trim());
                let mut mac = HmacSha256::new_from_slice(sign_key.as_bytes())
                    .map_err(|_| "飞书签名密钥初始化失败".to_string())?;
                mac.update(&[]);
                let sign_b64 = BASE64_STD.encode(mac.finalize().into_bytes());
                root["timestamp"] = json!(ts);
                root["sign"] = json!(sign_b64);
            }
            (root, false)
        }
        "dingtalk" => {
            // 钉钉官方机器人加签规范：URL 追加 &timestamp=...&sign=...
            if !webhook.secret.trim().is_empty() {
                let ts = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis()
                    .to_string();
                let string_to_sign = format!("{ts}\n{}", webhook.secret.trim());
                let mut mac = HmacSha256::new_from_slice(webhook.secret.trim().as_bytes())
                    .map_err(|_| "钉钉加签密钥初始化失败".to_string())?;
                mac.update(string_to_sign.as_bytes());
                let sign_b64 = BASE64_STD.encode(mac.finalize().into_bytes());
                target_url
                    .query_pairs_mut()
                    .append_pair("timestamp", &ts)
                    .append_pair("sign", &sign_b64);
            }
            let mut md = format!(
                "### 📬 {headline}\n- **验证码**：`{display_code}`\n- **收件箱**：`{}`",
                msg.account_email
            );
            if !msg.subject.trim().is_empty() {
                md.push_str(&format!("\n- **主　题**：{}", msg.subject.trim()));
            }
            if !msg.sender.trim().is_empty() {
                md.push_str(&format!("\n- **发件人**：{}", msg.sender.trim()));
            }
            if let Some(link) = msg.primary_link.as_deref().filter(|s| !s.is_empty()) {
                md.push_str(&format!("\n- **验证链接**：[点击直达]({link})"));
            }
            (
                json!({
                    "msgtype": "markdown",
                    "markdown": {
                        "title": if has_code {
                            format!("MailDesk 验证码 {}", msg.primary_code)
                        } else {
                            headline.to_string()
                        },
                        "text": md
                    }
                }),
                false,
            )
        }
        "wecom" => {
            let mut md = format!(
                "### 📬 {headline}\n> 验证码：<font color=\"info\">**{display_code}**</font>\n> 收件箱：`{}`",
                msg.account_email
            );
            if !msg.subject.trim().is_empty() {
                md.push_str(&format!("\n> 主　题：<font color=\"comment\">{}</font>", msg.subject.trim()));
            }
            if !msg.sender.trim().is_empty() {
                md.push_str(&format!("\n> 发件人：<font color=\"comment\">{}</font>", msg.sender.trim()));
            }
            if let Some(link) = msg.primary_link.as_deref().filter(|s| !s.is_empty()) {
                md.push_str(&format!("\n> 直达链接：[点击打开验证页面]({link})"));
            }
            (
                json!({
                    "msgtype": "markdown",
                    "markdown": { "content": md }
                }),
                false,
            )
        }
        _ => (
            json!({
                "event": if msg.is_test { "webhook.test" } else { "mail.code_extracted" },
                "account": msg.account_email,
                "sender": msg.sender,
                "subject": msg.subject,
                "code": msg.primary_code,
                "matches": msg.all_matches,
                "actionLink": msg.primary_link,
                "extractedAt": Utc::now().to_rfc3339(),
            }),
            true,
        ),
    };

    let body_bytes = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
    if body_bytes.len() > 64 * 1024 {
        return Err("推送载荷超过 64 KiB 上限".to_string());
    }
    let client = build_http_client_pinned(proxy, 12, Some((&target_host, &pinned_addrs)))?;
    let mut req = client
        .post(target_url.as_str())
        .header("Content-Type", "application/json")
        .header("User-Agent", "MailDesk/1.5");

    if add_custom_hmac && !webhook.secret.is_empty() {
        let mut mac = HmacSha256::new_from_slice(webhook.secret.as_bytes())
            .map_err(|_| "Webhook HMAC 初始化失败".to_string())?;
        mac.update(&body_bytes);
        let sig = hex::encode(mac.finalize().into_bytes());
        req = req.header("X-MailDesk-Signature", format!("sha256={sig}"));
    }

    let resp = req
        .body(body_bytes)
        .send()
        .await
        .map_err(|e| format!("推送请求失败: {e}"))?;
    let status = resp.status();
    let resp_text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let brief: String = resp_text.chars().take(160).collect();
        return Err(format!("服务端返回 HTTP {status}: {brief}"));
    }
    // 校验各家 IM 网关在 HTTP 200 下返回的业务错误码（如钉钉/企微 errcode != 0、飞书 code != 0、TG ok == false）
    if let Ok(v) = serde_json::from_str::<Value>(&resp_text) {
        if v.get("ok").and_then(|b| b.as_bool()) == Some(false) {
            let desc = v
                .get("description")
                .or_else(|| v.get("message"))
                .and_then(|s| s.as_str())
                .unwrap_or("接口返回 ok=false");
            return Err(format!("推送被拒绝: {desc}"));
        }
        if let Some(ec) = v.get("errcode").and_then(|n| n.as_i64()) {
            if ec != 0 {
                let em = v.get("errmsg").and_then(|s| s.as_str()).unwrap_or("未知错误");
                return Err(format!("平台返回错误 ({ec}): {em}"));
            }
        }
        if matches!(plat.as_str(), "feishu" | "bark") {
            if let Some(code_num) = v.get("code").and_then(|n| n.as_i64()) {
                if code_num != 0 && code_num != 200 {
                    let msg_str = v
                        .get("msg")
                        .or_else(|| v.get("message"))
                        .and_then(|s| s.as_str())
                        .unwrap_or("未知错误");
                    return Err(format!("平台返回错误 ({code_num}): {msg_str}"));
                }
            }
        }
    }
    Ok("推送成功".to_string())
}

/// 零正则门槛「前特征词 + 后特征词」夹逼截取器（支持大小写不敏感匹配与 `\n` 行尾标记）
pub fn extract_between_delimiters(text: &str, before: &str, after: &str) -> Vec<String> {
    let b = before.trim();
    let a = if after == "\\n" { "\n" } else { after.trim() };
    if b.is_empty() && a.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut seen = HashSet::new();

    if !b.is_empty() {
        let re_str = if !a.is_empty() && a != "\n" {
            format!("(?is){}\\s*(.+?)\\s*{}", regex::escape(b), regex::escape(a))
        } else {
            format!("(?im){}[ \\t]*([^\\r\\n]+)", regex::escape(b))
        };
        if let Ok(re) = Regex::new(&re_str) {
            for cap in re.captures_iter(text).take(20) {
                if let Some(m) = cap.get(1) {
                    let val: String = m
                        .as_str()
                        .trim()
                        .chars()
                        .take(320)
                        .collect();
                    if !val.is_empty() && seen.insert(val.to_lowercase()) {
                        out.push(val);
                    }
                }
            }
        }
    } else if !a.is_empty() {
        let re_str = format!("(?im)([^\\r\\n]+?)[ \\t]*{}", regex::escape(a));
        if let Ok(re) = Regex::new(&re_str) {
            for cap in re.captures_iter(text).take(20) {
                if let Some(m) = cap.get(1) {
                    let val: String = m
                        .as_str()
                        .trim()
                        .chars()
                        .take(320)
                        .collect();
                    if !val.is_empty() && seen.insert(val.to_lowercase()) {
                        out.push(val);
                    }
                }
            }
        }
    }
    out
}

/// 受控 SSRF 防护的验证/激活链接静默访问（最多 6 跳重定向追踪、沿途保持轻量会话 Cookie、每跳阻断内网/本机/云元数据 IP，仅最终落地页 2xx 判定成功）
pub async fn visit_activation_link_safely(
    url_str: &str,
    proxy: Option<&ProxyConfig>,
) -> BatchLinkVisitItem {
    const MAX_REDIRECT_HOPS: usize = 6;

    let trimmed = url_str.trim();
    let mut current_url = match Url::parse(trimmed) {
        Ok(u) if matches!(u.scheme(), "http" | "https") => u,
        _ => {
            return BatchLinkVisitItem {
                url: trimmed.to_string(),
                ok: false,
                status_code: 0,
                detail: "仅支持 http:// 或 https:// 协议链接".to_string(),
            };
        }
    };

    let via_proxy = proxy.is_some() || crate::net_proxy::current_upstream_proxy().is_some();
    let mut cookie_map: HashMap<String, String> = HashMap::new();

    for hop in 0..=MAX_REDIRECT_HOPS {
        if !matches!(current_url.scheme(), "http" | "https") {
            return BatchLinkVisitItem {
                url: trimmed.to_string(),
                ok: false,
                status_code: 0,
                detail: "安全阻断: 仅允许 http:// 或 https:// 协议链接".to_string(),
            };
        }
        let Some(host_str) = current_url.host_str() else {
            return BatchLinkVisitItem {
                url: trimmed.to_string(),
                ok: false,
                status_code: 0,
                detail: "链接缺少有效域名".to_string(),
            };
        };
        let host = host_str.to_string();
        let port = current_url
            .port_or_known_default()
            .unwrap_or(if current_url.scheme() == "http" { 80 } else { 443 });
        let pinned_addrs = match resolve_verified_outbound_addrs(&host, port, via_proxy) {
            Ok(addrs) => addrs,
            Err(e) => {
                return BatchLinkVisitItem {
                    url: trimmed.to_string(),
                    ok: false,
                    status_code: 0,
                    detail: format!("安全阻断: {e}"),
                };
            }
        };
        let client = match build_http_client_pinned(proxy, 15, Some((&host, &pinned_addrs))) {
            Ok(c) => c,
            Err(e) => {
                return BatchLinkVisitItem {
                    url: trimmed.to_string(),
                    ok: false,
                    status_code: 0,
                    detail: e,
                };
            }
        };

        let mut req = client
            .get(current_url.as_str())
            .header("User-Agent", BROWSER_TRANSLATE_UA)
            .header(
                "Accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            );
        if !cookie_map.is_empty() {
            let mut pairs: Vec<String> = cookie_map
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            pairs.sort();
            req = req.header("Cookie", pairs.join("; "));
        }

        match req.send().await {
            Ok(resp) => {
                for val in resp.headers().get_all(reqwest::header::SET_COOKIE) {
                    if let Ok(raw_cookie) = val.to_str() {
                        let first_seg = raw_cookie.split(';').next().unwrap_or("").trim();
                        if let Some((ck_name, ck_val)) = first_seg.split_once('=') {
                            let clean_name = ck_name.trim();
                            let clean_val = ck_val.trim();
                            if !clean_name.is_empty() {
                                if clean_val.is_empty() {
                                    cookie_map.remove(clean_name);
                                } else {
                                    cookie_map
                                        .insert(clean_name.to_string(), clean_val.to_string());
                                }
                            }
                        }
                    }
                }

                let status = resp.status();
                let code = status.as_u16();
                if matches!(code, 301 | 302 | 303 | 307 | 308) {
                    if hop >= MAX_REDIRECT_HOPS {
                        return BatchLinkVisitItem {
                            url: trimmed.to_string(),
                            ok: false,
                            status_code: code,
                            detail: "验证链接重定向次数过多 (>6 跳)".to_string(),
                        };
                    }
                    let Some(loc) = resp
                        .headers()
                        .get(reqwest::header::LOCATION)
                        .and_then(|h| h.to_str().ok())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    else {
                        return BatchLinkVisitItem {
                            url: trimmed.to_string(),
                            ok: false,
                            status_code: code,
                            detail: format!("HTTP {code} 重定向缺少 Location 响应头"),
                        };
                    };
                    let next_url = match current_url.join(loc) {
                        Ok(u) if matches!(u.scheme(), "http" | "https") => u,
                        Ok(_) => {
                            return BatchLinkVisitItem {
                                url: trimmed.to_string(),
                                ok: false,
                                status_code: code,
                                detail: "安全阻断: 重定向目标仅允许 http:// 或 https:// 协议"
                                    .to_string(),
                            };
                        }
                        Err(e) => {
                            return BatchLinkVisitItem {
                                url: trimmed.to_string(),
                                ok: false,
                                status_code: code,
                                detail: format!("重定向地址解析失败: {e}"),
                            };
                        }
                    };
                    current_url = next_url;
                    continue;
                }

                let ok = status.is_success();
                let detail = if hop > 0 {
                    format!("HTTP {code}（经 {hop} 次跳转）")
                } else {
                    format!("HTTP {code}")
                };
                return BatchLinkVisitItem {
                    url: trimmed.to_string(),
                    ok,
                    status_code: code,
                    detail,
                };
            }
            Err(e) => {
                return BatchLinkVisitItem {
                    url: trimmed.to_string(),
                    ok: false,
                    status_code: 0,
                    detail: format!("请求失败: {e}"),
                };
            }
        }
    }

    BatchLinkVisitItem {
        url: trimmed.to_string(),
        ok: false,
        status_code: 0,
        detail: "验证链接重定向次数过多 (>6 跳)".to_string(),
    }
}

pub async fn batch_visit_action_links(
    urls: &[String],
    proxy: Option<&ProxyConfig>,
) -> BatchLinkVisitOutcome {
    let mut unique_urls = Vec::new();
    let mut seen = HashSet::new();
    for u in urls {
        let t = u.trim();
        if !t.is_empty() && seen.insert(t.to_string()) {
            unique_urls.push(t.to_string());
            if unique_urls.len() >= 100 {
                break;
            }
        }
    }

    let sem = Arc::new(tokio::sync::Semaphore::new(6));
    let mut handles = Vec::with_capacity(unique_urls.len());
    for u in unique_urls {
        let sem_c = sem.clone();
        let proxy_c = proxy.cloned();
        handles.push(tokio::spawn(async move {
            let _p = sem_c.acquire_owned().await.ok();
            visit_activation_link_safely(&u, proxy_c.as_ref()).await
        }));
    }

    let mut items = Vec::with_capacity(handles.len());
    let mut succeeded = 0usize;
    let mut failed = 0usize;
    for h in handles {
        if let Ok(item) = h.await {
            if item.ok {
                succeeded += 1;
            } else {
                failed += 1;
            }
            items.push(item);
        }
    }
    BatchLinkVisitOutcome {
        total: items.len(),
        succeeded,
        failed,
        items,
    }
}

pub async fn run_automation_for_messages(
    db: &Database,
    account: &EmailAccount,
    messages: &[ParsedMailMessage],
    proxy: Option<&ProxyConfig>,
) {
    let rules = db.list_automation_rules().unwrap_or_default();
    let active_rules: Vec<_> = rules.into_iter().filter(|r| r.enabled).collect();
    let webhooks = db.list_webhooks().unwrap_or_default();
    let auto_push_webhooks: Vec<_> = webhooks
        .iter()
        .filter(|w| w.enabled && w.push_all_codes)
        .collect();
    if active_rules.is_empty() && auto_push_webhooks.is_empty() {
        return;
    }
    let settings = db.load_enterprise_settings();

    for msg in messages {
        let mut pushed_webhook_ids: HashSet<i64> = HashSet::new();
        let text = format!("{}\n{}", msg.subject, msg.text_body);
        let sender_low = format!("{} {}", msg.sender, msg.sender_name).to_lowercase();
        let subject_low = msg.subject.to_lowercase();

        for rule in &active_rules {
            if !rule.sender_filter.trim().is_empty()
                && !sender_low.contains(&rule.sender_filter.trim().to_lowercase())
            {
                continue;
            }
            if !rule.subject_filter.trim().is_empty()
                && !subject_low.contains(&rule.subject_filter.trim().to_lowercase())
            {
                continue;
            }

            let mut matches = if !rule.extract_before.trim().is_empty()
                || !rule.extract_after.trim().is_empty()
            {
                extract_between_delimiters(&text, &rule.extract_before, &rule.extract_after)
            } else {
                Vec::new()
            };

            if matches.is_empty() {
                let pat = rule.pattern.trim();
                if !pat.is_empty() && pat != ".*" {
                    let Ok(re_hits) = extract_matches(&text, &[], pat) else {
                        continue;
                    };
                    if re_hits.is_empty() {
                        continue;
                    }
                    matches = re_hits;
                } else if !rule.extract_before.trim().is_empty()
                    || !rule.extract_after.trim().is_empty()
                {
                    // 配置了前后截取词但未截取到结果，视为未命中
                    continue;
                } else {
                    matches = msg.matched_values.clone();
                }
            }

            let mut rule_ok = true;
            let mut detail_notes = Vec::new();

            if !rule.set_message_note.trim().is_empty() {
                if let Some(aid) = account.account_id {
                    db.apply_automation_note_if_empty(
                        aid,
                        &msg.provider_message_id,
                        &msg.folder,
                        &rule.set_message_note,
                    );
                    detail_notes.push("note=stamped".to_string());
                }
            }

            if rule.auto_visit_links {
                if let Some(first_link) = msg.action_links.first() {
                    let visit_res = visit_activation_link_safely(first_link, proxy).await;
                    if !visit_res.ok {
                        rule_ok = false;
                    }
                    detail_notes.push(format!("auto_visit={}", visit_res.detail));
                }
            }

            if let Some(wh_id) = rule.webhook_id {
                if let Some(wh) = webhooks.iter().find(|w| w.webhook_id == Some(wh_id) && w.enabled)
                {
                    let code = matches
                        .iter()
                        .find(|m| m.chars().all(|c| c.is_ascii_digit()))
                        .or_else(|| matches.first())
                        .cloned()
                        .unwrap_or_default();
                    let push_msg = WebhookPushMessage {
                        account_email: account.email.clone(),
                        sender: msg.sender.clone(),
                        subject: msg.subject.clone(),
                        primary_code: code,
                        all_matches: matches.clone(),
                        primary_link: msg.action_links.first().cloned(),
                        is_test: false,
                    };
                    if let Err(e) =
                        push_formatted_webhook_with_proxy(wh, &settings.webhook_hosts, &push_msg, proxy)
                            .await
                    {
                        rule_ok = false;
                        detail_notes.push(format!("webhook={e}"));
                    } else {
                        pushed_webhook_ids.insert(wh_id);
                        detail_notes.push("webhook=ok".to_string());
                    }
                }
            }

            if !rule.forward_to.trim().is_empty() {
                if !settings.confirm_actions {
                    rule_ok = false;
                    detail_notes.push("forward=未勾选动作确认".to_string());
                } else {
                    let (st, det) = forward_parsed_automation_message(
                        account,
                        &rule.forward_to,
                        msg,
                        proxy,
                    )
                    .await;
                    if !st.is_success() {
                        rule_ok = false;
                    }
                    detail_notes.push(format!("forward={}({det})", st.as_str()));
                }
            }

            db.record_audit(
                "automation_rule",
                if rule_ok { "success" } else { "failed" },
                &format!("rule={} {}", rule.name, detail_notes.join(" ")),
                account.account_id,
            );
        }

        // 对于开启了“自动推送全部验证码/验证链接”的通道，无需手写正则规则即可自动推送提取结果
        if !msg.matched_values.is_empty() || !msg.action_links.is_empty() {
            let code = msg
                .matched_values
                .iter()
                .find(|m| m.chars().all(|c| c.is_ascii_digit()))
                .or_else(|| msg.matched_values.first())
                .cloned()
                .unwrap_or_default();
            let push_msg = WebhookPushMessage {
                account_email: account.email.clone(),
                sender: msg.sender.clone(),
                subject: msg.subject.clone(),
                primary_code: code,
                all_matches: msg.matched_values.clone(),
                primary_link: msg.action_links.first().cloned(),
                is_test: false,
            };
            for wh in &auto_push_webhooks {
                if let Some(id) = wh.webhook_id {
                    if pushed_webhook_ids.contains(&id) {
                        continue;
                    }
                }
                let res =
                    push_formatted_webhook_with_proxy(wh, &settings.webhook_hosts, &push_msg, proxy)
                        .await;
                db.record_audit(
                    "webhook_auto_push",
                    if res.is_ok() { "success" } else { "failed" },
                    &format!(
                        "webhook={} platform={} {}",
                        wh.name,
                        wh.platform,
                        res.err().unwrap_or_else(|| "ok".to_string())
                    ),
                    account.account_id,
                );
            }
        }
    }
}

// ======================== Outlook 只读安全检查与设备码授权 ========================

const SECURITY_CONSENT_SCOPES: &str =
    "offline_access https://graph.microsoft.com/Mail.ReadWrite https://graph.microsoft.com/Mail.Send https://graph.microsoft.com/MailboxSettings.ReadWrite";

pub async fn audit_outlook_security_rules(
    account: &EmailAccount,
    proxy: Option<&ProxyConfig>,
) -> SecurityAuditOutcome {
    let account_mutex = crate::oauth::get_account_oauth_mutex(account.account_id, &account.email);
    let _oauth_guard = account_mutex.lock().await;
    let (cid, rt, tenant_raw) = crate::oauth::resolve_effective_oauth_credentials(account);

    if cid.trim().is_empty() || rt.trim().is_empty() {
        return SecurityAuditOutcome {
            kind: "error".to_string(),
            findings: Vec::new(),
            message: "当前账号未配置 Microsoft OAuth2 令牌，无法执行 Graph 规则安全检查".to_string(),
        };
    }
    let Ok(client) = build_http_client(proxy, 20) else {
        return SecurityAuditOutcome {
            kind: "error".to_string(),
            findings: Vec::new(),
            message: "初始化网络客户端失败".to_string(),
        };
    };

    let tenant = if tenant_raw.trim().is_empty() {
        "common"
    } else {
        tenant_raw.trim()
    };
    let encoded_tenant: String =
        url::form_urlencoded::byte_serialize(tenant.as_bytes()).collect();
    let token_url = format!("https://login.microsoftonline.com/{encoded_tenant}/oauth2/v2.0/token");

    let token_resp = match client
        .post(&token_url)
        .form(&[
            ("client_id", cid.as_str()),
            ("refresh_token", rt.as_str()),
            ("grant_type", "refresh_token"),
            (
                "scope",
                "https://graph.microsoft.com/MailboxSettings.Read offline_access",
            ),
        ])
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return SecurityAuditOutcome {
                kind: "error".to_string(),
                findings: Vec::new(),
                message: format!("连接 Microsoft 授权服务失败: {e}"),
            }
        }
    };

    let status = token_resp.status();
    let payload: Value = token_resp.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        let err = payload
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        let desc = payload
            .get("error_description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        if matches!(
            err.as_str(),
            "invalid_scope" | "consent_required" | "interaction_required"
        ) || desc.contains("aadsts65001")
            || desc.contains("consent")
            || desc.contains("permission")
        {
            return SecurityAuditOutcome {
                kind: "permission_required".to_string(),
                findings: Vec::new(),
                message: "当前令牌缺少 MailboxSettings.Read 只读权限，可点击“重新授权”通过设备码补充授权".to_string(),
            };
        }
        if matches!(
            err.as_str(),
            "invalid_grant" | "invalid_client" | "unauthorized_client"
        ) {
            return SecurityAuditOutcome {
                kind: "auth_failed".to_string(),
                findings: Vec::new(),
                message: format!("Microsoft 令牌已失效 ({err})，请重新授权"),
            };
        }
        return SecurityAuditOutcome {
            kind: "error".to_string(),
            findings: Vec::new(),
            message: format!("获取安全检查令牌失败: {err}"),
        };
    }

    let Some(access_token) = payload.get("access_token").and_then(|v| v.as_str()) else {
        return SecurityAuditOutcome {
            kind: "auth_failed".to_string(),
            findings: Vec::new(),
            message: "未返回有效的 access_token".to_string(),
        };
    };
    let rotated_rt = payload
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    crate::oauth::notify_token_rotation_hook_raw(
        account.account_id,
        rotated_rt,
        "microsoft_security_audit",
    );

    let rules_resp = match client
        .get("https://graph.microsoft.com/v1.0/me/mailFolders/inbox/messageRules")
        .bearer_auth(access_token)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return SecurityAuditOutcome {
                kind: "error".to_string(),
                findings: Vec::new(),
                message: format!("读取收件箱规则失败: {e}"),
            }
        }
    };

    match rules_resp.status().as_u16() {
        403 => {
            return SecurityAuditOutcome {
                kind: "permission_required".to_string(),
                findings: Vec::new(),
                message: "Microsoft Graph 拒绝读取收件箱规则 (403)，缺少 MailboxSettings.Read 权限"
                    .to_string(),
            }
        }
        401 => {
            return SecurityAuditOutcome {
                kind: "auth_failed".to_string(),
                findings: Vec::new(),
                message: "Microsoft Graph 认证失败 (401)".to_string(),
            }
        }
        c if !(200..300).contains(&c) => {
            return SecurityAuditOutcome {
                kind: "error".to_string(),
                findings: Vec::new(),
                message: format!("读取收件箱规则返回 HTTP {c}"),
            }
        }
        _ => {}
    }

    let rules_json: Value = rules_resp.json().await.unwrap_or_else(|_| json!({}));
    let mut findings = Vec::new();
    if let Some(arr) = rules_json.get("value").and_then(|v| v.as_array()) {
        for rule in arr {
            let rule_id = rule
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let rule_name = rule
                .get("displayName")
                .and_then(|v| v.as_str())
                .unwrap_or("未命名规则")
                .to_string();
            let Some(actions) = rule.get("actions") else {
                continue;
            };

            let extract_targets = |key: &str| -> Vec<String> {
                actions
                    .get(key)
                    .and_then(|v| v.as_array())
                    .map(|list| {
                        list.iter()
                            .map(|t| {
                                t.get("emailAddress")
                                    .and_then(|e| e.get("address"))
                                    .and_then(|v| v.as_str())
                                    .map(|s| s.to_lowercase())
                                    .unwrap_or_else(|| "未知目标".to_string())
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };

            let fwd = extract_targets("forwardTo");
            if !fwd.is_empty() {
                findings.push(SecurityFinding {
                    rule_id: rule_id.clone(),
                    rule_name: rule_name.clone(),
                    finding_type: "forward".to_string(),
                    detail: format!("自动转发至: {}", fwd.join(", ")),
                });
            }
            let redir = extract_targets("redirectTo");
            if !redir.is_empty() {
                findings.push(SecurityFinding {
                    rule_id: rule_id.clone(),
                    rule_name: rule_name.clone(),
                    finding_type: "redirect".to_string(),
                    detail: format!("自动重定向至: {}", redir.join(", ")),
                });
            }
            if actions.get("delete").and_then(|v| v.as_bool()) == Some(true) {
                findings.push(SecurityFinding {
                    rule_id,
                    rule_name,
                    finding_type: "delete".to_string(),
                    detail: "规则会自动删除收件箱邮件".to_string(),
                });
            }
        }
    }

    let message = if findings.is_empty() {
        "只读安全检查完成：未发现自动转发、重定向或静默删除规则".to_string()
    } else {
        format!(
            "发现 {} 条高风险收件箱规则（只读报告，请前往 Outlook 官方设置核查）",
            findings.len()
        )
    };
    SecurityAuditOutcome {
        kind: "ok".to_string(),
        findings,
        message,
    }
}

pub async fn start_microsoft_device_code(
    account: &EmailAccount,
    proxy: Option<&ProxyConfig>,
) -> Result<DeviceCodeChallenge, String> {
    if account.client_id.trim().is_empty() {
        return Err("当前账号缺少 Microsoft Client ID".to_string());
    }
    let client = build_http_client(proxy, 20)?;
    let tenant = if account.tenant.trim().is_empty() {
        "common"
    } else {
        account.tenant.trim()
    };
    let encoded_tenant: String =
        url::form_urlencoded::byte_serialize(tenant.as_bytes()).collect();
    let url =
        format!("https://login.microsoftonline.com/{encoded_tenant}/oauth2/v2.0/devicecode");

    let resp = client
        .post(&url)
        .form(&[
            ("client_id", account.client_id.as_str()),
            ("scope", SECURITY_CONSENT_SCOPES),
        ])
        .send()
        .await
        .map_err(|e| format!("请求 Microsoft 设备码失败: {e}"))?;
    let status = resp.status();
    let payload: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        let desc = payload
            .get("error_description")
            .or_else(|| payload.get("error"))
            .and_then(|v| v.as_str())
            .unwrap_or("设备码请求被拒绝");
        return Err(format!("启动设备码授权失败: {desc}"));
    }

    let device_code = payload
        .get("device_code")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "响应缺少 device_code".to_string())?
        .to_string();
    let user_code = payload
        .get("user_code")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "响应缺少 user_code".to_string())?
        .to_string();
    let verification_uri = payload
        .get("verification_uri")
        .and_then(|v| v.as_str())
        .unwrap_or("https://microsoft.com/devicelogin")
        .to_string();
    let verification_uri_complete = payload
        .get("verification_uri_complete")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let expires_in = payload
        .get("expires_in")
        .and_then(|v| v.as_u64())
        .unwrap_or(900)
        .clamp(60, 1800);
    let interval = payload
        .get("interval")
        .and_then(|v| v.as_u64())
        .unwrap_or(5)
        .clamp(1, 30);
    let message = payload
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let _ = write_system_clipboard_text(&user_code);
    let open_target = verification_uri_complete
        .as_deref()
        .unwrap_or(&verification_uri);
    let _ = open::that(open_target);

    Ok(DeviceCodeChallenge {
        device_code,
        user_code,
        verification_uri,
        verification_uri_complete,
        expires_in,
        interval,
        message,
    })
}

pub async fn poll_microsoft_device_code_once(
    account: &EmailAccount,
    device_code: &str,
    proxy: Option<&ProxyConfig>,
) -> Result<Option<String>, String> {
    let client = build_http_client(proxy, 20)?;
    let tenant = if account.tenant.trim().is_empty() {
        "common"
    } else {
        account.tenant.trim()
    };
    let encoded_tenant: String =
        url::form_urlencoded::byte_serialize(tenant.as_bytes()).collect();
    let url = format!("https://login.microsoftonline.com/{encoded_tenant}/oauth2/v2.0/token");

    let resp = client
        .post(&url)
        .form(&[
            ("client_id", account.client_id.as_str()),
            (
                "grant_type",
                "urn:ietf:params:oauth:grant-type:device_code",
            ),
            ("device_code", device_code),
        ])
        .send()
        .await
        .map_err(|e| format!("轮询授权状态失败: {e}"))?;

    let status = resp.status();
    let payload: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if status.is_success() {
        let rt = payload
            .get("refresh_token")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "授权成功但未返回 refresh_token".to_string())?;
        return Ok(Some(rt.to_string()));
    }

    let err = payload
        .get("error")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown_error");
    match err {
        "authorization_pending" | "slow_down" => Ok(None),
        "authorization_declined" => Err("用户拒绝了 Microsoft 授权".to_string()),
        "expired_token" | "bad_verification_code" => Err("设备验证码已过期，请重新发起授权".to_string()),
        "invalid_client" | "unauthorized_client" => {
            Err("当前 Client ID 未启用公共客户端设备码流程".to_string())
        }
        _ => Err(format!("设备码授权失败: {err}")),
    }
}

// ======================== 多源防限流邮件批量分段翻译服务（含 LRU 内存缓存） ========================

const MAX_TRANSLATION_CHARS: usize = 100_000;
const MAX_TRANSLATION_CHUNK: usize = 3_500;
const MAX_BATCH_SEGMENTS_PER_REQ: usize = 45;
const MAX_BATCH_CHARS_PER_REQ: usize = 3_800;
const BROWSER_TRANSLATE_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

fn translation_cache() -> &'static Mutex<LruCache<(String, String), String>> {
    static CACHE: std::sync::OnceLock<Mutex<LruCache<(String, String), String>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(LruCache::new(NonZeroUsize::new(4096).unwrap())))
}

fn cache_get_segment(lang: &str, seg: &str) -> Option<String> {
    let mut guard = translation_cache().lock().ok()?;
    guard.get(&(lang.to_string(), seg.to_string())).cloned()
}

fn cache_put_segment(lang: &str, seg: &str, translated: &str) {
    if seg.chars().count() > 4000 {
        return;
    }
    if let Ok(mut guard) = translation_cache().lock() {
        guard.put(
            (lang.to_string(), seg.to_string()),
            translated.to_string(),
        );
    }
}

fn looks_like_translate_lang_tag(s: &str) -> bool {
    let t = s.trim();
    (2..=8).contains(&t.len())
        && !t.starts_with('-')
        && !t.ends_with('-')
        && t.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
}

pub fn parse_batch_translate_t_json(payload: &Value, expected_len: usize) -> Option<Vec<String>> {
    if expected_len == 0 {
        return Some(Vec::new());
    }
    let arr = payload.as_array()?;
    // 标准多段返回: [["译文1","en"], ["译文2","en"]] 或指定源语言返回 ["译文1", "译文2"]
    if arr.len() == expected_len {
        // 防御 expected_len == 2 时 Google 单条扁平响应 ["译文", "en"] 将源语言代码误作第 2 段译文污染缓存
        if expected_len >= 2
            && arr.iter().all(Value::is_string)
            && expected_len == 2
            && arr[1]
                .as_str()
                .map(looks_like_translate_lang_tag)
                .unwrap_or(false)
        {
            return None;
        }
        let mut out = Vec::with_capacity(expected_len);
        for item in arr {
            if let Some(s) = item.as_str() {
                out.push(s.to_string());
            } else if let Some(s) = item.get(0).and_then(|v| v.as_str()) {
                out.push(s.to_string());
            } else {
                return None;
            }
        }
        return Some(out);
    }
    // 兼容单段扁平返回: ["译文1", "en"]
    if expected_len == 1 && arr.len() == 2 && arr[0].is_string() && arr[1].is_string() {
        if let Some(s) = arr[0].as_str() {
            return Some(vec![s.to_string()]);
        }
    }
    None
}

async fn request_single_chunk_multi_source(
    client: &reqwest::Client,
    chunk: &str,
    target_lang: &str,
) -> Result<String, String> {
    if let Some(cached) = cache_get_segment(target_lang, chunk) {
        return Ok(cached);
    }

    // 通道 1 & 2: /translate_a/t (dict-chrome-ex 与 gtx)
    let batch_endpoints = [
        (
            "https://clients5.google.com/translate_a/t",
            "dict-chrome-ex",
        ),
        (
            "https://translate.googleapis.com/translate_a/t",
            "gtx",
        ),
    ];
    let mut last_err = String::new();

    for (url, client_id) in batch_endpoints {
        match client
            .post(url)
            .query(&[("client", client_id), ("sl", "auto"), ("tl", target_lang)])
            .header("User-Agent", BROWSER_TRANSLATE_UA)
            .form(&[("q", chunk)])
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(payload) = resp.json::<Value>().await {
                    if let Some(mut parsed) = parse_batch_translate_t_json(&payload, 1) {
                        if let Some(first) = parsed.pop() {
                            cache_put_segment(target_lang, chunk, &first);
                            return Ok(first);
                        }
                    }
                }
            }
            Ok(resp) => {
                last_err = format!("HTTP {}", resp.status().as_u16());
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
    }

    // 通道 3 & 4: /translate_a/single (tw-ob 与 gtx)
    for client_id in ["tw-ob", "gtx"] {
        match client
            .post("https://translate.googleapis.com/translate_a/single")
            .query(&[
                ("client", client_id),
                ("sl", "auto"),
                ("tl", target_lang),
                ("dt", "t"),
            ])
            .header("User-Agent", BROWSER_TRANSLATE_UA)
            .form(&[("q", chunk)])
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(payload) = resp.json::<Value>().await {
                    let mut seg_out = String::new();
                    if let Some(arr) = payload.get(0).and_then(|v| v.as_array()) {
                        for seg in arr {
                            if let Some(s) = seg.get(0).and_then(|v| v.as_str()) {
                                seg_out.push_str(s);
                            }
                        }
                    }
                    if !seg_out.is_empty() {
                        cache_put_segment(target_lang, chunk, &seg_out);
                        return Ok(seg_out);
                    }
                }
            }
            Ok(resp) => {
                last_err = format!("HTTP {}", resp.status().as_u16());
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
    }

    Err(format!("多源翻译通道均暂时不可用 ({last_err})，请检查网络或代理节点"))
}

async fn request_batch_segments_multi_source(
    client: &reqwest::Client,
    batch: &[String],
    target_lang: &str,
) -> Result<Vec<String>, String> {
    if batch.is_empty() {
        return Ok(Vec::new());
    }
    let form_body = {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        for seg in batch {
            ser.append_pair("q", seg);
        }
        ser.finish()
    };

    let batch_endpoints = [
        (
            "https://clients5.google.com/translate_a/t",
            "dict-chrome-ex",
        ),
        (
            "https://translate.googleapis.com/translate_a/t",
            "gtx",
        ),
    ];

    for (url, client_id) in batch_endpoints {
        if let Ok(resp) = client
            .post(url)
            .query(&[("client", client_id), ("sl", "auto"), ("tl", target_lang)])
            .header("User-Agent", BROWSER_TRANSLATE_UA)
            .header(
                "Content-Type",
                "application/x-www-form-urlencoded; charset=utf-8",
            )
            .body(form_body.clone())
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(payload) = resp.json::<Value>().await {
                    if let Some(parsed) = parse_batch_translate_t_json(&payload, batch.len()) {
                        for (src, dst) in batch.iter().zip(parsed.iter()) {
                            cache_put_segment(target_lang, src, dst);
                        }
                        return Ok(parsed);
                    }
                }
            }
        }
    }

    // 若批量接口异常，降级为使用安全锚点拼接走 tw-ob / gtx 单段通道，仍保持 1 次请求完成
    const SEP: &str = "\n⟦948271⟧\n";
    let joined = batch.join(SEP);
    if let Ok(joined_out) = request_single_chunk_multi_source(client, &joined, target_lang).await {
        let parts: Vec<String> = joined_out
            .split("⟦948271⟧")
            .map(|s| s.trim_matches('\n').to_string())
            .collect();
        if parts.len() == batch.len() {
            for (src, dst) in batch.iter().zip(parts.iter()) {
                cache_put_segment(target_lang, src, dst);
            }
            return Ok(parts);
        }
    }

    // 最终兜底：逐段请求
    let mut fallback_out = Vec::with_capacity(batch.len());
    for seg in batch {
        let tr = request_single_chunk_multi_source(client, seg, target_lang).await?;
        fallback_out.push(tr);
    }
    Ok(fallback_out)
}

pub async fn translate_email_segments_batch(
    segments: &[String],
    target_lang: &str,
    proxy: Option<&ProxyConfig>,
) -> Result<Vec<String>, String> {
    if segments.is_empty() {
        return Ok(Vec::new());
    }
    if segments.len() > 1500 {
        return Err("邮件文本节点过多，请先筛选内容".to_string());
    }
    let total_chars: usize = segments.iter().map(|s| s.chars().count()).sum();
    if total_chars > MAX_TRANSLATION_CHARS {
        return Err("邮件正文超过 10 万字符，请先筛选需要翻译的内容".to_string());
    }

    let mut results: Vec<Option<String>> = vec![None; segments.len()];
    let mut missing_indices: Vec<usize> = Vec::new();

    for (idx, seg) in segments.iter().enumerate() {
        let trimmed = seg.trim();
        if trimmed.is_empty() {
            results[idx] = Some(seg.clone());
        } else if let Some(hit) = cache_get_segment(target_lang, seg) {
            results[idx] = Some(hit);
        } else {
            missing_indices.push(idx);
        }
    }

    if missing_indices.is_empty() {
        return Ok(results
            .into_iter()
            .map(|o| o.unwrap_or_default())
            .collect());
    }

    let client = build_http_client(proxy, 20)?;
    let mut cur_batch_idxs: Vec<usize> = Vec::new();
    let mut cur_batch_texts: Vec<String> = Vec::new();
    let mut cur_chars = 0usize;

    for idx in missing_indices {
        let seg = &segments[idx];
        let seg_chars = seg.chars().count();
        if seg_chars > MAX_TRANSLATION_CHUNK {
            if !cur_batch_texts.is_empty() {
                let outs =
                    request_batch_segments_multi_source(&client, &cur_batch_texts, target_lang)
                        .await?;
                for (b_idx, tr) in cur_batch_idxs.drain(..).zip(outs) {
                    results[b_idx] = Some(tr);
                }
                cur_batch_texts.clear();
                cur_chars = 0;
            }
            let long_tr = translate_email_text(seg, target_lang, proxy).await?;
            results[idx] = Some(long_tr);
            continue;
        }

        if !cur_batch_texts.is_empty()
            && (cur_batch_texts.len() >= MAX_BATCH_SEGMENTS_PER_REQ
                || cur_chars + seg_chars > MAX_BATCH_CHARS_PER_REQ)
        {
            let outs =
                request_batch_segments_multi_source(&client, &cur_batch_texts, target_lang).await?;
            for (b_idx, tr) in cur_batch_idxs.drain(..).zip(outs) {
                results[b_idx] = Some(tr);
            }
            cur_batch_texts.clear();
            cur_chars = 0;
        }

        cur_batch_idxs.push(idx);
        cur_batch_texts.push(seg.clone());
        cur_chars += seg_chars;
    }

    if !cur_batch_texts.is_empty() {
        let outs =
            request_batch_segments_multi_source(&client, &cur_batch_texts, target_lang).await?;
        for (b_idx, tr) in cur_batch_idxs.drain(..).zip(outs) {
            results[b_idx] = Some(tr);
        }
    }

    Ok(results
        .into_iter()
        .enumerate()
        .map(|(i, o)| o.unwrap_or_else(|| segments[i].clone()))
        .collect())
}

pub async fn translate_email_text(
    text: &str,
    target_lang: &str,
    proxy: Option<&ProxyConfig>,
) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if let Some(hit) = cache_get_segment(target_lang, trimmed) {
        return Ok(hit);
    }
    let char_vec: Vec<char> = trimmed.chars().collect();
    if char_vec.len() > MAX_TRANSLATION_CHARS {
        return Err("邮件正文超过 10 万字符，请先筛选需要翻译的内容".to_string());
    }

    let client = build_http_client(proxy, 20)?;
    let mut chunks = Vec::new();
    let mut start = 0usize;
    while start < char_vec.len() {
        let end = (start + MAX_TRANSLATION_CHUNK).min(char_vec.len());
        if end == char_vec.len() {
            chunks.push(char_vec[start..end].iter().collect::<String>());
            break;
        }
        let window: Vec<char> = char_vec[start..end].to_vec();
        let half = MAX_TRANSLATION_CHUNK / 2;
        let mut split_idx = window.len();
        for idx in (half..window.len()).rev() {
            let ch = window[idx];
            if matches!(ch, '\n' | '。' | '！' | '？' | '.' | '!' | '?' | ' ') {
                split_idx = idx + 1;
                break;
            }
        }
        chunks.push(window[..split_idx].iter().collect::<String>());
        start += split_idx;
    }

    let mut translated_parts = Vec::with_capacity(chunks.len());
    for chunk in chunks {
        let seg_out = request_single_chunk_multi_source(&client, &chunk, target_lang).await?;
        translated_parts.push(seg_out);
    }

    let final_out = translated_parts.join("");
    cache_put_segment(target_lang, trimmed, &final_out);
    Ok(final_out)
}

// ======================== 内容筛选与安全导出、脱敏审计报告 ZIP ========================

pub fn sanitize_csv_cell(val: &str) -> String {
    let trimmed = val.replace(['\r', '\n'], " ");
    if let Some(first) = trimmed.chars().next() {
        if matches!(first, '=' | '+' | '-' | '@' | '\t') {
            return format!("'{trimmed}");
        }
    }
    trimmed
}

fn eval_single_filter_condition(
    cond: &FilterConditionItem,
    summary: &MailMessageSummary,
    text_body: &str,
) -> Result<bool, String> {
    let val = cond.value.trim();
    if val.is_empty() {
        return Ok(true);
    }
    let val_low = val.to_lowercase();
    let recips_joined = format!(
        "{} {} {}",
        summary.account_email,
        summary.catch_all_recipient,
        summary.recipients.join(" ")
    );
    let target = match cond.field.as_str() {
        "sender" => format!("{} {}", summary.sender, summary.sender_name),
        "recipient" => recips_joined,
        "subject" => summary.subject.clone(),
        "body" => text_body.to_string(),
        "note" => summary.note.clone(),
        _ => format!(
            "{} {} {} {} {} {}",
            summary.account_email,
            summary.catch_all_recipient,
            summary.sender,
            summary.subject,
            summary.note,
            text_body
        ),
    };
    let target_low = target.to_lowercase();

    match cond.op.as_str() {
        "not_contains" => Ok(!target_low.contains(&val_low)),
        "equals" => Ok(target_low.trim() == val_low),
        "starts_with" => Ok(target_low.trim_start().starts_with(&val_low)),
        "regex" => {
            let re = validate_custom_regex(val)?
                .ok_or_else(|| "正则条件不能为空".to_string())?;
            Ok(re.is_match(&target))
        }
        _ => Ok(target_low.contains(&val_low)),
    }
}

/// 多条件组合筛选 + 前后特征词傻瓜截取 + 泛解析子邮箱与最近 N 天过滤
pub fn filter_messages_advanced(
    db: &Database,
    req: &AdvancedFilterRequest,
) -> Result<Vec<ContentFilterHit>, String> {
    let active_conds: Vec<&FilterConditionItem> = req
        .conditions
        .iter()
        .filter(|c| !c.value.trim().is_empty())
        .collect();
    let q = req.query.trim();
    let has_between =
        !req.extract_before.trim().is_empty() || !req.extract_after.trim().is_empty();

    if q.is_empty() && active_conds.is_empty() && !has_between {
        return Err("请至少输入筛选关键词、添加一条过滤条件，或填写前后截取特征词".to_string());
    }
    if q.chars().count() > 500 {
        return Err("筛选关键词长度不能超过 500 字符".to_string());
    }

    let mode = if req.mode.trim().is_empty() {
        "literal"
    } else {
        req.mode.trim()
    };
    let compiled_re_opt = if !q.is_empty() {
        Some(match mode {
            "literal" => {
                Regex::new(&format!("(?i){}", regex::escape(q))).map_err(|e| e.to_string())?
            }
            "wildcard" => {
                if q.chars().all(|c| c == '*' || c == '?') {
                    return Err("通配符查询不能仅包含 * 或 ?".to_string());
                }
                let escaped = regex::escape(q)
                    .replace(r"\*", ".*?")
                    .replace(r"\?", ".");
                Regex::new(&format!("(?i){escaped}")).map_err(|e| e.to_string())?
            }
            "regex" => validate_custom_regex(q)?
                .ok_or_else(|| "正则表达式不能为空".to_string())?,
            _ => return Err("不支持的匹配模式".to_string()),
        })
    } else {
        None
    };

    let q_trim_low = q.trim().to_ascii_lowercase();
    let stripped_q_low: String = q_trim_low.chars().filter(|&c| c != '*' && c != '?').collect();
    // 仅当查询词显式带有 http://、https://、www. 或 :// URL 特征时才进入纯链接提取模式，避免裸域名（如 openai.com）或文件名（如 invoice.pdf）屏蔽正文匹配
    let is_link_mode = !q_trim_low.is_empty()
        && (q_trim_low.starts_with("http://")
            || q_trim_low.starts_with("https://")
            || q_trim_low.starts_with("www.")
            || q_trim_low.contains("://")
            || stripped_q_low.starts_with("http://")
            || stripped_q_low.starts_with("https://")
            || stripped_q_low.starts_with("www.")
            || stripped_q_low.contains("://"));
    let url_re = Regex::new(r#"https?://[^\s<>"']+"#).unwrap();
    let href_re = Regex::new(r#"(?i)href\s*=\s*["'](https?://[^"']+)["']"#).unwrap();

    let cutoff_opt = if req.recent_days > 0 {
        Some(Utc::now() - chrono::Duration::days(i64::from(req.recent_days.clamp(1, 3650))))
    } else {
        None
    };
    let catch_all_filter = req
        .catch_all_recipient
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_lowercase());
    let use_or_logic = req.logic.trim().eq_ignore_ascii_case("or");

    let rows = db.iter_messages_for_filter(req.account_id, 8000)?;
    let scope = req
        .folder_scope
        .as_deref()
        .unwrap_or("all")
        .trim()
        .to_ascii_lowercase();
    let mut seen = HashSet::new();
    let mut hits = Vec::new();

    for (summary, text_body, html_body) in rows {
        if !scope.is_empty() && scope != "all" {
            let fkind = crate::domain::classify_folder_kind(&summary.folder);
            if fkind != scope {
                continue;
            }
        }
        if let Some(ref sub_addr) = catch_all_filter {
            let matched_sub = summary.catch_all_recipient.to_lowercase() == *sub_addr
                || summary
                    .recipients
                    .iter()
                    .any(|r| r.to_lowercase() == *sub_addr);
            if !matched_sub {
                continue;
            }
        }
        let received = summary
            .received_at
            .clone()
            .unwrap_or_else(|| summary.created_at.clone());
        if let Some(cutoff) = cutoff_opt {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&received) {
                if dt.with_timezone(&Utc) < cutoff {
                    continue;
                }
            }
        }

        if !active_conds.is_empty() {
            let mut cond_passed = if use_or_logic { false } else { true };
            for c in &active_conds {
                let ok = eval_single_filter_condition(c, &summary, &text_body)?;
                if use_or_logic {
                    if ok {
                        cond_passed = true;
                        break;
                    }
                } else if !ok {
                    cond_passed = false;
                    break;
                }
            }
            if !cond_passed {
                continue;
            }
        }

        let primary_link = summary.action_links.first().cloned().unwrap_or_default();
        let make_hit = |matched: String,
                        groups: Vec<String>,
                        link_override: Option<String>| ContentFilterHit {
            message_id: summary.message_id,
            account_email: summary.account_email.clone(),
            catch_all_recipient: summary.catch_all_recipient.clone(),
            folder: summary.folder.clone(),
            subject: summary.subject.clone(),
            sender: summary.sender.clone(),
            matched_content: matched,
            capture_groups: groups,
            note: summary.note.clone(),
            action_link: link_override.unwrap_or_else(|| primary_link.clone()),
            attachment_count: summary.attachment_count,
            received_at: received.clone(),
        };

        // 1. 若填写了前后特征词夹逼截取器（支持 `||` 分隔多组前后词实现免正则多列同时截取！）
        if has_between {
            let full_text = format!("{}\n{}", summary.subject, text_body);
            if let Some(ref re) = compiled_re_opt {
                if !re.is_match(&full_text) {
                    continue;
                }
            }
            if req.extract_before.contains("||") || req.extract_after.contains("||") {
                let befores: Vec<&str> = req.extract_before.split("||").collect();
                let afters: Vec<&str> = req.extract_after.split("||").collect();
                let pair_cnt = befores.len().max(afters.len()).min(12);
                let mut cols = Vec::with_capacity(pair_cnt);
                let mut any_non_empty = false;
                for idx in 0..pair_cnt {
                    let b = befores.get(idx).copied().unwrap_or("");
                    let a = afters
                        .get(idx)
                        .copied()
                        .or_else(|| afters.last().copied())
                        .unwrap_or("");
                    let val = extract_between_delimiters(&full_text, b, a)
                        .into_iter()
                        .next()
                        .unwrap_or_default();
                    if !val.is_empty() {
                        any_non_empty = true;
                    }
                    cols.push(val);
                }
                if any_non_empty {
                    let joined = cols.join(" | ");
                    if seen.insert((summary.message_id, joined.to_lowercase())) {
                        hits.push(make_hit(joined, cols, None));
                        if hits.len() >= 2000 {
                            return Ok(hits);
                        }
                    }
                }
            } else {
                let extracted =
                    extract_between_delimiters(&full_text, &req.extract_before, &req.extract_after);
                for item in extracted {
                    if seen.insert((summary.message_id, item.to_lowercase())) {
                        hits.push(make_hit(item, Vec::new(), None));
                        if hits.len() >= 2000 {
                            return Ok(hits);
                        }
                    }
                }
            }
            continue;
        }

        // 2. 若仅设置了多维组合条件但未填搜索词，则输出提取到的验证码/激活链接或邮件摘要
        let Some(ref compiled_re) = compiled_re_opt else {
            let fallback_match = summary
                .matched_values
                .first()
                .cloned()
                .or_else(|| summary.action_links.first().cloned())
                .unwrap_or_else(|| {
                    text_body
                        .lines()
                        .map(str::trim)
                        .find(|l| !l.is_empty())
                        .unwrap_or(summary.subject.as_str())
                        .chars()
                        .take(180)
                        .collect()
                });
            if seen.insert((summary.message_id, fallback_match.to_lowercase())) {
                hits.push(make_hit(fallback_match, Vec::new(), None));
                if hits.len() >= 2000 {
                    return Ok(hits);
                }
            }
            continue;
        };

        // 3. 域名 / URL 完整链接提取模式与常规关键词/正则（含多捕获组 $1..$N）扫描模式
        if is_link_mode {
            let mut candidate_urls = Vec::new();
            for c in href_re.captures_iter(&html_body) {
                candidate_urls.push(c[1].to_string());
            }
            let text_blob = format!("{}\n{}", summary.subject, text_body);
            for m in url_re.find_iter(&text_blob) {
                let u = m
                    .as_str()
                    .trim_end_matches(&['.', ',', ';', ':', '!', '?', ')', '）', ']', '}'][..]);
                candidate_urls.push(u.to_string());
            }
            for u in candidate_urls {
                if compiled_re.is_match(&u) {
                    let clipped: String = u.chars().take(1000).collect();
                    if seen.insert((summary.message_id, clipped.to_lowercase())) {
                        hits.push(make_hit(clipped.clone(), Vec::new(), Some(clipped)));
                        if hits.len() >= 2000 {
                            return Ok(hits);
                        }
                    }
                }
            }
        } else if mode == "regex" && compiled_re.captures_len() > 1 {
            // 多括号捕获组模式：同时支持跨行与单行多字段拆列提取（$1, $2, $3...）
            let full_blob: String = format!("{}\n{}", summary.subject, text_body)
                .chars()
                .take(40_000)
                .collect();
            let group_cnt = (compiled_re.captures_len() - 1).min(12);
            for caps in compiled_re.captures_iter(&full_blob).take(15) {
                let whole = caps
                    .get(0)
                    .map(|m| m.as_str().chars().take(280).collect::<String>())
                    .unwrap_or_default();
                let mut groups = Vec::with_capacity(group_cnt);
                for g_idx in 1..=group_cnt {
                    groups.push(
                        caps.get(g_idx)
                            .map(|m| m.as_str().trim().chars().take(240).collect::<String>())
                            .unwrap_or_default(),
                    );
                }
                let dedup_key = if groups.iter().any(|g| !g.is_empty()) {
                    groups.join("\x1f").to_lowercase()
                } else {
                    whole.to_lowercase()
                };
                if !whole.is_empty() && seen.insert((summary.message_id, dedup_key)) {
                    hits.push(make_hit(whole, groups, None));
                    if hits.len() >= 2000 {
                        return Ok(hits);
                    }
                }
            }
        } else {
            let mut lines_to_scan = vec![
                summary.account_email.as_str(),
                summary.catch_all_recipient.as_str(),
                summary.subject.as_str(),
                summary.sender.as_str(),
                summary.note.as_str(),
            ];
            for r in &summary.recipients {
                lines_to_scan.push(r.as_str());
            }
            for l in text_body.lines() {
                lines_to_scan.push(l);
            }

            for line in lines_to_scan {
                if line.trim().is_empty() {
                    continue;
                }
                let sample: String = line.chars().take(10_000).collect();
                for m in compiled_re.find_iter(&sample).take(10) {
                    let snippet = if mode == "regex" {
                        m.as_str().chars().take(280).collect::<String>()
                    } else {
                        build_context_snippet(&sample, m.start(), m.end())
                    };
                    if !snippet.is_empty()
                        && seen.insert((summary.message_id, snippet.to_lowercase()))
                    {
                        hits.push(make_hit(snippet, Vec::new(), None));
                        if hits.len() >= 2000 {
                            return Ok(hits);
                        }
                    }
                }
            }
        }
    }
    Ok(hits)
}

pub fn filter_messages_content(
    db: &Database,
    query: &str,
    mode: &str,
    account_id: Option<i64>,
    folder_scope: Option<&str>,
) -> Result<Vec<ContentFilterHit>, String> {
    filter_messages_advanced(
        db,
        &AdvancedFilterRequest {
            logic: "and".to_string(),
            conditions: Vec::new(),
            query: query.to_string(),
            mode: mode.to_string(),
            extract_before: String::new(),
            extract_after: String::new(),
            recent_days: 0,
            account_id,
            folder_scope: folder_scope.map(|s| s.to_string()),
            catch_all_recipient: None,
        },
    )
}

/// 一键批量导出指定邮件集合内的全部附件到本地目标文件夹（自动安全清洗文件名并处理重名编号）
pub fn export_matched_attachments_to_dir(
    db: &Database,
    message_ids: &[i64],
    target_dir: &Path,
) -> Result<BatchAttachmentExportOutcome, String> {
    fs::create_dir_all(target_dir)
        .map_err(|e| format!("无法创建目标附件导出目录 {}: {e}", target_dir.display()))?;
    let rows = db.list_attachments_blobs_for_messages(message_ids)?;
    let mut exported_files = 0usize;
    let mut total_bytes = 0usize;
    let mut used_names: HashSet<String> = HashSet::new();

    for (_mid, acc_email, raw_name, bytes) in rows {
        let safe_name = crate::mail_parser::safe_attachment_filename(&raw_name, &mut HashSet::new());
        let acc_prefix: String = acc_email
            .split('@')
            .next()
            .unwrap_or("mail")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .take(20)
            .collect();
        let base_candidate = if acc_prefix.is_empty() {
            safe_name.clone()
        } else {
            format!("{acc_prefix}_{safe_name}")
        };

        let final_name = if used_names.insert(base_candidate.to_lowercase())
            && !target_dir.join(&base_candidate).exists()
        {
            base_candidate
        } else {
            let (stem, ext) = match base_candidate.rsplit_once('.') {
                Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
                _ => (base_candidate.clone(), String::new()),
            };
            let mut n = 2usize;
            loop {
                let cand = format!("{stem} ({n}){ext}");
                if used_names.insert(cand.to_lowercase()) && !target_dir.join(&cand).exists() {
                    break cand;
                }
                n += 1;
            }
        };

        fs::write(target_dir.join(&final_name), &bytes)
            .map_err(|e| format!("写入附件文件 {final_name} 失败: {e}"))?;
        exported_files += 1;
        total_bytes += bytes.len();
    }

    Ok(BatchAttachmentExportOutcome {
        exported_files,
        total_bytes,
        target_dir: target_dir.to_string_lossy().into_owned(),
    })
}

fn build_context_snippet(line: &str, byte_start: usize, byte_end: usize) -> String {
    let prefix_chars: Vec<char> = line[..byte_start].chars().collect();
    let match_chars: Vec<char> = line[byte_start..byte_end].chars().collect();
    let suffix_chars: Vec<char> = line[byte_end..].chars().collect();

    let ctx = ((280usize.saturating_sub(match_chars.len())) / 2).max(30);
    let mut out = String::new();
    if prefix_chars.len() > ctx {
        out.push('…');
        out.extend(&prefix_chars[prefix_chars.len() - ctx..]);
    } else {
        out.extend(&prefix_chars);
    }
    out.extend(&match_chars);
    if suffix_chars.len() > ctx {
        out.extend(&suffix_chars[..ctx]);
        out.push('…');
    } else {
        out.extend(&suffix_chars);
    }
    out.chars().take(280).collect()
}

/// 批量将指定邮件集合导出为可打印 / 可转存 PDF 的独立归档 `.html` 文件
pub fn export_messages_html_archive_to_dir(
    db: &Database,
    message_ids: &[i64],
    target_dir: &Path,
) -> Result<BatchAttachmentExportOutcome, String> {
    fs::create_dir_all(target_dir)
        .map_err(|e| format!("无法创建邮件归档导出目录 {}: {e}", target_dir.display()))?;
    let mut exported_files = 0usize;
    let mut total_bytes = 0usize;
    let mut used_names: HashSet<String> = HashSet::new();
    let empty_remote = HashMap::new();

    for &mid in message_ids {
        let Some(detail) = db.get_message_detail(mid, &empty_remote)? else {
            continue;
        };
        let s = &detail.summary;
        let esc = |raw: &str| {
            raw.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
        };
        let body_html = if detail.uses_html && !detail.sanitized_web_html.trim().is_empty() {
            detail.sanitized_web_html.clone()
        } else {
            format!(
                "<pre style=\"white-space:pre-wrap;word-break:break-word;font-family:system-ui,sans-serif;font-size:13.5px;line-height:1.65;margin:0;\">{}</pre>",
                esc(&detail.text_body)
            )
        };
        let note_row = if !s.note.trim().is_empty() {
            format!(
                "<tr><td style=\"color:#64748b;width:82px;padding:3px 0;\">备注：</td><td style=\"color:#b45309;font-weight:600;\">{}</td></tr>",
                esc(&s.note)
            )
        } else {
            String::new()
        };
        let full_doc = format!(
            "<!DOCTYPE html>\n<html lang=\"zh-CN\"><head><meta charset=\"UTF-8\"><title>{}</title>\
<style>body{{margin:0;padding:24px;background:#f8fafc;color:#0f172a;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI','Microsoft YaHei UI',sans-serif;}}\
.card{{max-width:860px;margin:0 auto;background:#fff;border:1px solid #e2e8f0;border-radius:14px;padding:24px;box-shadow:0 1px 3px rgba(0,0,0,.04);}}\
@media print{{body{{background:#fff;padding:0;}}.card{{border:none;box-shadow:none;max-width:100%;padding:8px;}}}}</style></head>\
<body><div class=\"card\">\
<h1 style=\"font-size:18px;margin:0 0 12px 0;line-height:1.4;\">{}</h1>\
<table style=\"width:100%;font-size:12.5px;border-collapse:collapse;border-bottom:1px solid #e2e8f0;padding-bottom:12px;margin-bottom:16px;\">\
<tr><td style=\"color:#64748b;width:82px;padding:3px 0;\">发件人：</td><td>{}</td></tr>\
<tr><td style=\"color:#64748b;padding:3px 0;\">所属邮箱：</td><td>{}</td></tr>\
<tr><td style=\"color:#64748b;padding:3px 0;\">收件时间：</td><td>{}</td></tr>\
{}</table>\
<div>{}</div>\
</div></body></html>",
            esc(&s.subject),
            esc(if s.subject.trim().is_empty() { "(无主题)" } else { &s.subject }),
            esc(&s.sender_display),
            esc(&s.account_email),
            esc(s.received_at.as_deref().unwrap_or(&s.created_at)),
            note_row,
            body_html,
        );

        let subj_slug: String = s
            .subject
            .chars()
            .map(|c| {
                if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                    '_'
                } else {
                    c
                }
            })
            .collect::<String>()
            .trim()
            .chars()
            .take(48)
            .collect();
        let base_stem = if subj_slug.is_empty() {
            format!("mail_{mid}")
        } else {
            format!("{mid}_{subj_slug}")
        };
        let mut final_name = format!("{base_stem}.html");
        let mut seq = 2usize;
        while !used_names.insert(final_name.to_lowercase()) || target_dir.join(&final_name).exists() {
            final_name = format!("{base_stem}_{seq}.html");
            seq += 1;
        }
        let bytes = full_doc.into_bytes();
        fs::write(target_dir.join(&final_name), &bytes)
            .map_err(|e| format!("写入 HTML 归档 {final_name} 失败: {e}"))?;
        exported_files += 1;
        total_bytes += bytes.len();
    }

    Ok(BatchAttachmentExportOutcome {
        exported_files,
        total_bytes,
        target_dir: target_dir.to_string_lossy().into_owned(),
    })
}

pub fn format_filter_hits_tsv(hits: &[ContentFilterHit]) -> String {
    let max_groups = hits
        .iter()
        .map(|h| h.capture_groups.len())
        .max()
        .unwrap_or(0);
    let has_notes = hits.iter().any(|h| !h.note.trim().is_empty());

    let mut headers = vec![
        "邮箱账号".to_string(),
        "文件夹".to_string(),
        "邮件主题".to_string(),
        "发件人".to_string(),
        "匹配内容".to_string(),
    ];
    for idx in 1..=max_groups {
        headers.push(format!("提取分组{idx} (${idx})"));
    }
    if has_notes {
        headers.push("邮件备注".to_string());
    }
    headers.push("收件时间".to_string());

    let mut out = format!("{}\n", headers.join("\t"));
    let clean = |s: &str| s.replace(['\t', '\r', '\n'], " ");
    for h in hits {
        let mut cols = vec![
            clean(&h.account_email),
            clean(&h.folder),
            clean(&h.subject),
            clean(&h.sender),
            clean(&h.matched_content),
        ];
        for idx in 0..max_groups {
            cols.push(clean(h.capture_groups.get(idx).map(String::as_str).unwrap_or("")));
        }
        if has_notes {
            cols.push(clean(&h.note));
        }
        cols.push(clean(&h.received_at));
        out.push_str(&cols.join("\t"));
        out.push('\n');
    }
    out
}

pub fn write_filter_hits_csv(path: &Path, hits: &[ContentFilterHit]) -> Result<(), String> {
    let max_groups = hits
        .iter()
        .map(|h| h.capture_groups.len())
        .max()
        .unwrap_or(0);
    let has_notes = hits.iter().any(|h| !h.note.trim().is_empty());

    let mut buf = vec![0xEF, 0xBB, 0xBF];
    {
        let mut wtr = csv::Writer::from_writer(&mut buf);
        let mut headers = vec![
            "邮箱账号".to_string(),
            "文件夹".to_string(),
            "邮件主题".to_string(),
            "发件人".to_string(),
            "匹配内容".to_string(),
        ];
        for idx in 1..=max_groups {
            headers.push(format!("提取分组{idx} (${idx})"));
        }
        if has_notes {
            headers.push("邮件备注".to_string());
        }
        headers.push("收件时间".to_string());
        wtr.write_record(&headers).map_err(|e| e.to_string())?;

        for h in hits {
            let mut rec = vec![
                sanitize_csv_cell(&h.account_email),
                sanitize_csv_cell(&h.folder),
                sanitize_csv_cell(&h.subject),
                sanitize_csv_cell(&h.sender),
                sanitize_csv_cell(&h.matched_content),
            ];
            for idx in 0..max_groups {
                rec.push(sanitize_csv_cell(
                    h.capture_groups.get(idx).map(String::as_str).unwrap_or(""),
                ));
            }
            if has_notes {
                rec.push(sanitize_csv_cell(&h.note));
            }
            rec.push(sanitize_csv_cell(&h.received_at));
            wtr.write_record(&rec).map_err(|e| e.to_string())?;
        }
        wtr.flush().map_err(|e| e.to_string())?;
    }
    fs::write(path, buf).map_err(|e| format!("写入 CSV 文件失败: {e}"))
}

fn strip_totp_tag_prefix(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.len() > 4 && trimmed[..4].eq_ignore_ascii_case("2fa:") {
        trimmed[4..].trim()
    } else if trimmed.len() > 5 && trimmed[..5].eq_ignore_ascii_case("totp:") {
        trimmed[5..].trim()
    } else {
        trimmed
    }
}

/// 组装单个账号的标准 `----` 明文凭据串（可直接再次导入本软件或通用批量工具）
pub fn format_account_credential_line(a: &EmailAccount) -> String {
    if crate::icloud_hme::is_icloud_hme_alias_account(a)
        || crate::cf_temp_mail::is_cf_temp_mail_account(a)
    {
        return a.email.trim().to_string();
    }
    let mut cols = vec![a.email.trim().to_string()];
    let has_oauth = !a.client_id.trim().is_empty() && !a.refresh_token.trim().is_empty();
    let clean_totp = strip_totp_tag_prefix(&a.totp_secret);
    if has_oauth {
        if !a.secret.trim().is_empty() {
            cols.push(a.secret.trim().to_string());
        }
        cols.push(a.client_id.trim().to_string());
        cols.push(a.refresh_token.trim().to_string());
        if !clean_totp.is_empty() {
            cols.push(format!("2FA:{clean_totp}"));
        }
    } else if !a.secret.trim().is_empty() || !clean_totp.is_empty() {
        cols.push(a.secret.trim().to_string());
        if a.provider == "custom" && !a.host.trim().is_empty() && a.port > 0 {
            cols.push(a.host.trim().to_string());
            cols.push(a.port.to_string());
        }
        if !clean_totp.is_empty() {
            if cols.len() == 2 && !a.host.trim().is_empty() && a.port > 0 {
                cols.push(a.host.trim().to_string());
                cols.push(a.port.to_string());
                cols.push(clean_totp.to_string());
            } else if cols.len() == 2 {
                cols.push(format!("2FA:{clean_totp}"));
            } else {
                cols.push(clean_totp.to_string());
            }
        }
    }
    cols.join("----")
}

pub fn export_accounts_csv_file(path: &Path, accounts: &[EmailAccount]) -> Result<(), String> {
    let mut buf = vec![0xEF, 0xBB, 0xBF];
    {
        let mut wtr = csv::Writer::from_writer(&mut buf);
        wtr.write_record([
            "email",
            "password",
            "client_id",
            "refresh_token",
            "totp_secret",
            "note",
            "provider",
            "protocol",
            "host",
            "port",
            "smtp_host",
            "smtp_port",
            "status",
            "last_fetch_at",
        ])
        .map_err(|e| e.to_string())?;
        for a in accounts {
            let is_virtual = crate::icloud_hme::is_icloud_hme_alias_account(a)
                || crate::cf_temp_mail::is_cf_temp_mail_account(a);
            let safe_client_id = if is_virtual { "" } else { a.client_id.as_str() };
            wtr.write_record([
                sanitize_csv_cell(&a.email),
                sanitize_csv_cell(&a.secret),
                sanitize_csv_cell(safe_client_id),
                sanitize_csv_cell(&a.refresh_token),
                sanitize_csv_cell(&a.totp_secret),
                sanitize_csv_cell(&a.note),
                sanitize_csv_cell(&a.provider),
                a.protocol.as_str().to_string(),
                sanitize_csv_cell(&a.host),
                a.port.to_string(),
                sanitize_csv_cell(&a.smtp_host),
                a.smtp_port.to_string(),
                a.status.as_str().to_string(),
                a.last_fetch_at.clone().unwrap_or_default(),
            ])
            .map_err(|e| e.to_string())?;
        }
        wtr.flush().map_err(|e| e.to_string())?;
    }
    fs::write(path, buf).map_err(|e| format!("导出账号 CSV 失败: {e}"))
}

pub fn export_accounts_txt_file(path: &Path, accounts: &[EmailAccount]) -> Result<(), String> {
    let mut out = String::new();
    for a in accounts {
        out.push_str(&format_account_credential_line(a));
        out.push('\n');
    }
    fs::write(path, out.as_bytes()).map_err(|e| format!("导出账号 TXT 失败: {e}"))
}

pub fn export_messages_csv_file(
    path: &Path,
    messages: &[MailMessageSummary],
) -> Result<(), String> {
    let mut buf = vec![0xEF, 0xBB, 0xBF];
    {
        let mut wtr = csv::Writer::from_writer(&mut buf);
        wtr.write_record([
            "folder",
            "subject",
            "sender",
            "recipients",
            "catch_all_recipient",
            "received_at",
            "matches",
        ])
        .map_err(|e| e.to_string())?;
        for m in messages {
            wtr.write_record([
                sanitize_csv_cell(&m.folder),
                sanitize_csv_cell(&m.subject),
                sanitize_csv_cell(&m.sender),
                sanitize_csv_cell(&m.recipients.join(";")),
                sanitize_csv_cell(&m.catch_all_recipient),
                m.received_at.clone().unwrap_or_default(),
                sanitize_csv_cell(&m.matched_values.join(";")),
            ])
            .map_err(|e| e.to_string())?;
        }
        wtr.flush().map_err(|e| e.to_string())?;
    }
    fs::write(path, buf).map_err(|e| format!("导出邮件 CSV 失败: {e}"))
}

pub fn export_audit_report_zip(
    path: &Path,
    db: &Database,
    logger: &AppLogger,
) -> Result<(), String> {
    let events = db.list_audit_events(5000)?;
    let file = fs::File::create(path).map_err(|e| format!("创建审计报告 ZIP 失败: {e}"))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    // 1. audit.csv (UTF-8 BOM)
    let mut csv_buf = vec![0xEF, 0xBB, 0xBF];
    {
        let mut wtr = csv::Writer::from_writer(&mut csv_buf);
        wtr.write_record(["occurred_at", "action", "account_id", "outcome", "detail"])
            .map_err(|e| e.to_string())?;
        for ev in events {
            wtr.write_record([
                ev.occurred_at,
                ev.action,
                ev.account_id.map(|i| i.to_string()).unwrap_or_default(),
                ev.outcome,
                sanitize_csv_cell(&redact_text(&ev.detail_redacted)),
            ])
            .map_err(|e| e.to_string())?;
        }
        wtr.flush().map_err(|e| e.to_string())?;
    }
    zip.start_file("audit.csv", opts)
        .map_err(|e| e.to_string())?;
    zip.write_all(&csv_buf).map_err(|e| e.to_string())?;

    // 2. diagnostics.json
    let diag = json!({
        "platform": std::env::consts::OS,
        "architecture": std::env::consts::ARCH,
        "runtime": "Tauri v2 / Rust",
        "version": env!("CARGO_PKG_VERSION"),
        "note": "Credentials and message bodies are intentionally excluded."
    });
    zip.start_file("diagnostics.json", opts)
        .map_err(|e| e.to_string())?;
    zip.write_all(serde_json::to_string_pretty(&diag).unwrap().as_bytes())
        .map_err(|e| e.to_string())?;

    // 3. app.log (脱敏)
    if let Some(redacted_log) = logger.read_redacted_log_file() {
        zip.start_file("app.log", opts).map_err(|e| e.to_string())?;
        zip.write_all(redacted_log.as_bytes())
            .map_err(|e| e.to_string())?;
    }

    zip.finish().map_err(|e| format!("完成审计报告打包失败: {e}"))?;
    Ok(())
}

// ======================== Ed25519 签名校验在线更新服务 ========================

const DEFAULT_REPO: &str = "17sho/MailDesk";
const MANIFEST_ASSET: &str = "MailDesk-update-manifest-v1.json";
const SIGNATURE_ASSET: &str = "MailDesk-update-manifest-v1.sig";
const MAX_UPDATE_BYTES: u64 = 250 * 1024 * 1024;
const TRUSTED_PUBKEYS_B64: &[&str] = &[
    "xZ00QQ7CYhZo/w9O1qn4cjW1kHTPKMKwssndumoNpQo=",
    "/mMJmCQYNZ58XMog58hjXRNZWEHCQjT+nnuISeotU4c=",
    "ZGx6G4ac2jh9UG+/NIEKLKKYTM8MdNt52IfHuNoiRts=",
];
const TRUSTED_GITHUB_CDN_HOSTS: &[&str] = &[
    "github-releases.githubusercontent.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

fn parse_clean_https_update_url(raw_url: &str) -> Result<Url, String> {
    let trimmed = raw_url.trim();
    if trimmed.contains("..") {
        return Err("更新链接包含非法路径穿越片段".to_string());
    }
    let parsed = Url::parse(trimmed).map_err(|_| "无效的更新下载链接".to_string())?;
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
    {
        return Err("更新链接必须为无凭据、默认端口的 HTTPS 地址".to_string());
    }
    if parsed.path().split('/').any(|seg| seg == "..") {
        return Err("更新链接包含非法路径穿越片段".to_string());
    }
    Ok(parsed)
}

/// 校验起始 GitHub API 地址（严格锁定 `https://api.github.com/repos/17sho/MailDesk/` 前缀）
fn verify_trusted_github_api_url(raw_url: &str) -> Result<Url, String> {
    let parsed = parse_clean_https_update_url(raw_url)?;
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    let expected_prefix = format!("/repos/{DEFAULT_REPO}/");
    if host != "api.github.com" || !parsed.path().starts_with(&expected_prefix) {
        return Err(format!(
            "不受信任的更新 API 地址（必须归属 https://api.github.com/repos/{DEFAULT_REPO}/）"
        ));
    }
    Ok(parsed)
}

/// 校验起始 GitHub Release 资产下载地址（严格锁定 `https://github.com/17sho/MailDesk/releases/download/` 前缀）
fn verify_trusted_github_asset_url(raw_url: &str) -> Result<Url, String> {
    let parsed = parse_clean_https_update_url(raw_url)?;
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    let expected_prefix = format!("/{DEFAULT_REPO}/releases/download/");
    if host != "github.com"
        || !parsed.path().starts_with(&expected_prefix)
        || parsed.path().len() <= expected_prefix.len()
    {
        return Err(format!(
            "不受信任的更新下载地址（必须归属 https://github.com/{DEFAULT_REPO}/releases/download/）"
        ));
    }
    Ok(parsed)
}

/// 校验重定向跳转目标：API 仅允许同仓库 API 路径；资产下载允许本仓库 Release 路径或 GitHub 官方资产 CDN
fn verify_trusted_github_redirect_url(raw_url: &str, is_api: bool) -> Result<Url, String> {
    if is_api {
        return verify_trusted_github_api_url(raw_url);
    }
    let parsed = parse_clean_https_update_url(raw_url)?;
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if host == "github.com" {
        return verify_trusted_github_asset_url(raw_url);
    }
    if !TRUSTED_GITHUB_CDN_HOSTS.contains(&host.as_str()) {
        return Err(format!("不受信任的更新重定向 CDN 域名: {host}"));
    }
    Ok(parsed)
}

fn validate_update_integrity_meta(
    expected_size: u64,
    expected_sha256: &str,
) -> Result<String, String> {
    if expected_size == 0 {
        return Err("签名清单声明的更新包体积无效（不能为 0 字节）".to_string());
    }
    if expected_size > MAX_UPDATE_BYTES {
        return Err(format!(
            "更新包声明体积超出安全上限（{expected_size} > {MAX_UPDATE_BYTES} 字节）"
        ));
    }
    let clean_sha = expected_sha256.trim().to_ascii_lowercase();
    if clean_sha.len() != 64 || !clean_sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("更新包 SHA-256 摘要格式无效（必须为 64 位合法十六进制字符串）".to_string());
    }
    Ok(clean_sha)
}

async fn fetch_trusted_bytes(
    raw_url: &str,
    max_bytes: usize,
    is_api: bool,
    proxy: Option<&ProxyConfig>,
) -> Result<Vec<u8>, String> {
    let client = build_http_client(proxy, 30)?;
    let mut current = if is_api {
        verify_trusted_github_api_url(raw_url)?
    } else {
        verify_trusted_github_asset_url(raw_url)?
    };
    for _ in 0..=4 {
        let mut resp = client
            .get(current.as_str())
            .header("User-Agent", "MailDesk-Updater/1.0")
            .send()
            .await
            .map_err(|e| format!("下载更新资源失败: {e}"))?;
        let code = resp.status().as_u16();
        if matches!(code, 301 | 302 | 303 | 307 | 308) {
            let loc = resp
                .headers()
                .get("location")
                .and_then(|h| h.to_str().ok())
                .ok_or_else(|| "更新重定向缺少 Location".to_string())?;
            let next = current.join(loc).map_err(|_| "重定向地址无效".to_string())?;
            current = verify_trusted_github_redirect_url(next.as_str(), is_api)?;
            continue;
        }
        if !(200..300).contains(&code) {
            return Err(format!("更新服务器返回 HTTP {code}"));
        }
        let mut out = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("读取更新流失败: {e}"))?
        {
            if out.len() + chunk.len() > max_bytes {
                return Err("下载体积超过安全上限".to_string());
            }
            out.extend_from_slice(&chunk);
        }
        return Ok(out);
    }
    Err("更新重定向次数过多".to_string())
}

pub fn compare_semver(a: &str, b: &str) -> std::cmp::Ordering {
    let parse_parts = |s: &str| -> (u64, u64, u64) {
        let clean = s.trim().trim_start_matches('v').split('-').next().unwrap_or("0.0.0");
        let mut it = clean.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
        (
            it.next().unwrap_or(0),
            it.next().unwrap_or(0),
            it.next().unwrap_or(0),
        )
    };
    parse_parts(a).cmp(&parse_parts(b))
}

pub fn verify_manifest_ed25519(manifest_bytes: &[u8], sig_bytes: &[u8]) -> Result<(), String> {
    let raw_sig: Vec<u8> = if sig_bytes.len() == 64 {
        sig_bytes.to_vec()
    } else if let Ok(text) = std::str::from_utf8(sig_bytes) {
        let trimmed = text.trim();
        if trimmed.len() == 128 {
            hex::decode(trimmed).map_err(|_| "Ed25519 十六进制签名解析失败".to_string())?
        } else {
            BASE64_STD
                .decode(trimmed)
                .map_err(|_| "Ed25519 Base64 签名解析失败".to_string())?
        }
    } else {
        return Err("Ed25519 签名文件长度无效".to_string());
    };

    if raw_sig.len() != 64 {
        return Err("Ed25519 签名字节长度必须为 64".to_string());
    }
    let signature = Signature::from_slice(&raw_sig).map_err(|_| "签名结构损坏".to_string())?;
    for key_b64 in TRUSTED_PUBKEYS_B64 {
        if let Ok(raw_key) = BASE64_STD.decode(key_b64) {
            if let Ok(arr) = <[u8; 32]>::try_from(raw_key.as_slice()) {
                if let Ok(vk) = VerifyingKey::from_bytes(&arr) {
                    if vk.verify(manifest_bytes, &signature).is_ok() {
                        return Ok(());
                    }
                }
            }
        }
    }
    Err("更新清单 Ed25519 签名校验未通过，已拒绝不安全的更新".to_string())
}

pub async fn check_github_update(is_packaged: bool) -> Result<UpdateCheckOutcome, String> {
    check_github_update_with_proxy(is_packaged, None).await
}

pub async fn check_github_update_with_proxy(
    is_packaged: bool,
    proxy: Option<&ProxyConfig>,
) -> Result<UpdateCheckOutcome, String> {
    let current_ver = env!("CARGO_PKG_VERSION").to_string();
    let api_url = format!("https://api.github.com/repos/{DEFAULT_REPO}/releases/latest");
    let raw = fetch_trusted_bytes(&api_url, 2 * 1024 * 1024, true, proxy).await?;
    let rel: Value =
        serde_json::from_slice(&raw).map_err(|e| format!("解析 GitHub Release JSON 失败: {e}"))?;

    if rel.get("draft").and_then(|v| v.as_bool()) == Some(true)
        || rel.get("prerelease").and_then(|v| v.as_bool()) == Some(true)
    {
        return Ok(UpdateCheckOutcome {
            has_update: false,
            current_version: current_ver.clone(),
            latest_version: current_ver,
            release_name: String::new(),
            release_notes: String::new(),
            asset_name: String::new(),
            asset_url: String::new(),
            asset_size: 0,
            expected_sha256: String::new(),
            is_portable_or_installed: is_packaged,
        });
    }

    let tag = rel
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("0.0.0");
    let latest_ver = tag.trim_start_matches('v').to_string();
    let has_update = compare_semver(&latest_ver, &current_ver) == std::cmp::Ordering::Greater;
    if !has_update {
        return Ok(UpdateCheckOutcome {
            has_update: false,
            current_version: current_ver,
            latest_version: latest_ver,
            release_name: rel
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            release_notes: rel
                .get("body")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            asset_name: String::new(),
            asset_url: String::new(),
            asset_size: 0,
            expected_sha256: String::new(),
            is_portable_or_installed: is_packaged,
        });
    }

    let assets = rel
        .get("assets")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Release 缺少资产列表".to_string())?;

    let find_asset_url = |name: &str| -> Option<String> {
        assets.iter().find_map(|a| {
            if a.get("name").and_then(|v| v.as_str()) == Some(name) {
                a.get("browser_download_url")
                    .and_then(|v| v.as_str())
                    .map(ToString::to_string)
            } else {
                None
            }
        })
    };

    let manifest_url = find_asset_url(MANIFEST_ASSET)
        .ok_or_else(|| "Release 缺少 Ed25519 签名清单".to_string())?;
    let sig_url =
        find_asset_url(SIGNATURE_ASSET).ok_or_else(|| "Release 缺少 Ed25519 签名文件".to_string())?;

    let manifest_bytes = fetch_trusted_bytes(&manifest_url, 256 * 1024, false, proxy).await?;
    let sig_bytes = fetch_trusted_bytes(&sig_url, 1024, false, proxy).await?;
    verify_manifest_ed25519(&manifest_bytes, &sig_bytes)?;

    let manifest: Value =
        serde_json::from_slice(&manifest_bytes).map_err(|_| "签名清单 JSON 无效".to_string())?;
    if manifest.get("version").and_then(|v| v.as_str()) != Some(latest_ver.as_str()) {
        return Err("签名清单版本号与 Release 标签不一致".to_string());
    }

    // 根据当前操作系统与 CPU 架构自动匹配对应的受信任签名发行包（Windows x64/arm64 与 macOS arm64/x64/universal）
    let chosen_asset = select_platform_release_asset(assets, std::env::consts::OS, std::env::consts::ARCH)
        .ok_or_else(|| {
            format!(
                "未找到适用于当前系统 ({}/{}) 的签名发行包",
                std::env::consts::OS,
                std::env::consts::ARCH
            )
        })?;

    let asset_name = chosen_asset
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let asset_url = chosen_asset
        .get("browser_download_url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let _ = verify_trusted_github_asset_url(&asset_url)?;

    let meta = manifest
        .get("assets")
        .and_then(|m| m.get(&asset_name))
        .ok_or_else(|| "发行包未记录在受信任的 Ed25519 签名清单中".to_string())?;
    let raw_sha256 = meta
        .get("sha256")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let expected_size = meta.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
    let expected_sha256 = validate_update_integrity_meta(expected_size, raw_sha256)?;

    let resolved_notes = manifest
        .get("releaseNotes")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| rel.get("body").and_then(|v| v.as_str()))
        .unwrap_or("")
        .to_string();

    Ok(UpdateCheckOutcome {
        has_update: true,
        current_version: current_ver,
        latest_version: latest_ver,
        release_name: rel
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(&asset_name)
            .to_string(),
        release_notes: resolved_notes,
        asset_name,
        asset_url,
        asset_size: expected_size,
        expected_sha256,
        is_portable_or_installed: is_packaged,
    })
}

/// 清理 `updates_dir` 下的历史残留更新包与临时脚本（可通过 `keep_file` 保留当前待安装的安装包/压缩包）
#[cfg_attr(not(any(windows, target_os = "macos", target_os = "linux")), allow(dead_code))]
pub(crate) fn cleanup_stale_updates_dir(updates_dir: &Path, keep_file: Option<&Path>) {
    let Ok(entries) = fs::read_dir(updates_dir) else {
        return;
    };
    let keep_canon = keep_file.and_then(|p| fs::canonicalize(p).ok());
    let keep_name = keep_file.and_then(|p| p.file_name());
    for entry in entries.flatten() {
        let p = entry.path();
        if let Some(ref kc) = keep_canon {
            if fs::canonicalize(&p).ok().as_ref() == Some(kc) {
                continue;
            }
        } else if let Some(kn) = keep_name {
            if p.file_name() == Some(kn) {
                continue;
            }
        }
        if let Ok(meta) = fs::symlink_metadata(&p) {
            if meta.file_type().is_symlink() || meta.is_file() {
                let _ = fs::remove_file(&p);
            } else if meta.is_dir() {
                let _ = fs::remove_dir_all(&p);
            }
        }
    }
}

pub async fn download_verified_update<F>(
    updates_dir: &Path,
    asset_name: &str,
    asset_url: &str,
    expected_size: u64,
    expected_sha256: &str,
    on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(u64, u64),
{
    download_verified_update_with_proxy(
        updates_dir,
        asset_name,
        asset_url,
        expected_size,
        expected_sha256,
        None,
        on_progress,
    )
    .await
}

pub async fn download_verified_update_with_proxy<F>(
    updates_dir: &Path,
    asset_name: &str,
    asset_url: &str,
    expected_size: u64,
    expected_sha256: &str,
    proxy: Option<&ProxyConfig>,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(u64, u64),
{
    let verified_sha256 = validate_update_integrity_meta(expected_size, expected_sha256)?;
    let mut current = verify_trusted_github_asset_url(asset_url)?;

    fs::create_dir_all(updates_dir).map_err(|e| format!("无法创建更新目录: {e}"))?;
    cleanup_stale_updates_dir(updates_dir, None);
    let safe_name = asset_name
        .rsplit(['/', '\\'])
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "." && *s != "..")
        .unwrap_or("update.pkg");
    let target = updates_dir.join(safe_name);
    let tmp = updates_dir.join(format!("{safe_name}.part"));

    let client = build_http_client(proxy, 300)?;
    let mut resp_opt = None;
    for _ in 0..=4 {
        let r = client
            .get(current.as_str())
            .header("User-Agent", "MailDesk-Updater/1.0")
            .send()
            .await
            .map_err(|e| format!("连接下载服务器失败: {e}"))?;
        let code = r.status().as_u16();
        if matches!(code, 301 | 302 | 303 | 307 | 308) {
            let loc = r
                .headers()
                .get("location")
                .and_then(|h| h.to_str().ok())
                .ok_or_else(|| "下载重定向无效".to_string())?;
            let next = current.join(loc).map_err(|_| "重定向 URL 无效".to_string())?;
            current = verify_trusted_github_redirect_url(next.as_str(), false)?;
            continue;
        }
        if !(200..300).contains(&code) {
            return Err(format!("下载失败: HTTP {code}"));
        }
        resp_opt = Some(r);
        break;
    }
    let mut resp = resp_opt.ok_or_else(|| "更新下载重定向过多".to_string())?;

    let mut file = fs::File::create(&tmp).map_err(|e| format!("创建临时更新包失败: {e}"))?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0u64;

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("下载中断: {e}"))?
    {
        downloaded += chunk.len() as u64;
        if downloaded > expected_size || downloaded > MAX_UPDATE_BYTES {
            let _ = fs::remove_file(&tmp);
            return Err("下载字节数超出签名清单声明体积，已中止".to_string());
        }
        hasher.update(&chunk);
        file.write_all(&chunk)
            .map_err(|e| format!("写入更新包失败: {e}"))?;
        on_progress(downloaded, expected_size);
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);

    if downloaded != expected_size {
        let _ = fs::remove_file(&tmp);
        return Err("下载文件大小与签名清单不一致".to_string());
    }
    let actual_sha = hex::encode(hasher.finalize());
    if actual_sha != verified_sha256 {
        let _ = fs::remove_file(&tmp);
        return Err("更新包 SHA-256 完整性校验失败，文件可能已损坏".to_string());
    }

    fs::rename(&tmp, &target).map_err(|e| format!("保存已验证更新包失败: {e}"))?;
    Ok(target)
}

/// 将提取到的验证码直接写入系统剪贴板（支持后台最小化托盘时的秒级自动复制）
pub fn copy_plain_text_to_clipboard(text: &str) -> Result<(), String> {
    let clean = text.trim();
    if clean.is_empty() {
        return Ok(());
    }
    write_system_clipboard_text(clean)
}

/// Linux 运行与发行版形态：决定在线更新优先匹配 `.AppImage`、`.deb` 或 `.rpm`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxPackageFlavor {
    AppImage,
    Deb,
    Rpm,
}

/// 纯函数判定当前 Linux 环境首选安装包格式（支持跨平台单元测试注入）
pub fn detect_linux_package_flavor_from(
    appimage_env: Option<&str>,
    has_debian_version: bool,
    has_redhat_or_fedora_release: bool,
) -> LinuxPackageFlavor {
    if appimage_env.map(|s| !s.trim().is_empty()).unwrap_or(false) {
        LinuxPackageFlavor::AppImage
    } else if has_debian_version {
        LinuxPackageFlavor::Deb
    } else if has_redhat_or_fedora_release {
        LinuxPackageFlavor::Rpm
    } else {
        LinuxPackageFlavor::AppImage
    }
}

/// 自动探测当前 Linux 宿主机的最佳更新包形态
pub fn detect_linux_package_flavor() -> LinuxPackageFlavor {
    let appimage_env = std::env::var("APPIMAGE").ok();
    let has_debian = Path::new("/etc/debian_version").exists();
    let has_rpm = Path::new("/etc/redhat-release").exists()
        || Path::new("/etc/fedora-release").exists();
    detect_linux_package_flavor_from(appimage_env.as_deref(), has_debian, has_rpm)
}

/// 按操作系统、CPU 架构与安装形态自动挑选最适合应用内无缝自更新的发行包
pub fn select_platform_release_asset<'a>(
    assets: &'a [Value],
    os: &str,
    arch: &str,
) -> Option<&'a Value> {
    select_platform_release_asset_with_linux_flavor(assets, os, arch, detect_linux_package_flavor())
}

/// 支持显式传入 `LinuxPackageFlavor` 的跨平台发行资产选择器（可在任意 OS 下通过单元测试 100% 覆盖 Linux 多发行版选包逻辑）
pub fn select_platform_release_asset_with_linux_flavor<'a>(
    assets: &'a [Value],
    os: &str,
    arch: &str,
    linux_flavor: LinuxPackageFlavor,
) -> Option<&'a Value> {
    let os_lower = os.to_ascii_lowercase();
    let arch_lower = arch.to_ascii_lowercase();
    let asset_name = |a: &'a Value| -> String {
        a.get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase()
    };

    if os_lower == "linux" {
        let arch_tokens: &[&str] = match arch_lower.as_str() {
            "x86_64" | "x64" | "amd64" => &["x64", "amd64", "x86_64"],
            "aarch64" | "arm64" => &["arm64", "aarch64"],
            _ => &[],
        };
        let ext_priority: &[&str] = match linux_flavor {
            LinuxPackageFlavor::AppImage => &[".appimage", ".deb", ".rpm"],
            LinuxPackageFlavor::Deb => &[".deb", ".appimage", ".rpm"],
            LinuxPackageFlavor::Rpm => &[".rpm", ".appimage", ".deb"],
        };
        for ext in ext_priority {
            if let Some(found) = assets.iter().find(|a| {
                let n = asset_name(a);
                n.ends_with(ext)
                    && !n.contains("windows")
                    && !n.contains("macos")
                    && !n.contains("darwin")
                    && arch_tokens.iter().any(|tok| n.contains(tok))
            }) {
                return Some(found);
            }
        }
        return None;
    }

    if os_lower == "macos" || os_lower == "darwin" {
        let primary_archs: &[&str] = match arch_lower.as_str() {
            "aarch64" | "arm64" => &["arm64", "aarch64"],
            "x86_64" | "x64" => &["x64", "x86_64"],
            _ => &[],
        };
        let is_mac_tag = |n: &str| n.contains("macos") || n.contains("darwin");
        // 1. 优先匹配当前架构 .zip（支持后台静默解压并原子替换 MailDesk.app 后自动重启）
        if let Some(found) = assets.iter().find(|a| {
            let n = asset_name(a);
            is_mac_tag(&n) && n.ends_with(".zip") && primary_archs.iter().any(|t| n.contains(t))
        }) {
            return Some(found);
        }
        // 2. 次选 universal .zip
        if let Some(found) = assets.iter().find(|a| {
            let n = asset_name(a);
            is_mac_tag(&n) && n.ends_with(".zip") && n.contains("universal")
        }) {
            return Some(found);
        }
        // 3. 回退匹配当前架构 .dmg 或 universal .dmg
        if let Some(found) = assets.iter().find(|a| {
            let n = asset_name(a);
            (is_mac_tag(&n) || n.ends_with(".dmg"))
                && n.ends_with(".dmg")
                && primary_archs.iter().any(|t| n.contains(t))
        }) {
            return Some(found);
        }
        return assets.iter().find(|a| {
            let n = asset_name(a);
            (is_mac_tag(&n) || n.ends_with(".dmg")) && n.ends_with(".dmg") && n.contains("universal")
        });
    }

    let win_arch = if arch_lower == "aarch64" || arch_lower == "arm64" {
        "arm64"
    } else {
        "x64"
    };
    // 无论用户最初是绿色解压还是通过 NSIS 安装包安装，应用内在线更新一律优先选用 .zip 进行 0 弹窗后台静默原子替换（彻底免除手动卸载/下一步向导，并同步刷新注册表版本号）
    if let Some(found) = assets.iter().find(|a| {
        let n = asset_name(a);
        n.contains("windows") && n.contains(win_arch) && n.ends_with(".zip")
    }) {
        return Some(found);
    }

    assets.iter().find(|a| {
        let n = asset_name(a);
        n.contains("windows")
            && n.contains(win_arch)
            && (n.ends_with(".exe") || n.ends_with(".zip") || n.ends_with(".7z"))
    })
}

/// 按 FreeDesktop Desktop Entry 规范生成 Linux 免 `sudo` 用户级开机自启文件（`~/.config/autostart/maildesk.desktop`）
pub fn build_linux_autostart_desktop_entry(exec_path: &str, start_minimized: bool) -> String {
    let trimmed = exec_path.trim().replace(['\r', '\n'], "");
    // FreeDesktop Exec 字段规范：单个 `%` 表示字段占位符，路径中的字面量 `%` 须转义为 `%%`
    let pct_escaped = trimmed.replace('%', "%%");
    let needs_quoting = pct_escaped.chars().any(|c| {
        matches!(
            c,
            ' ' | '\t'
                | '"'
                | '\''
                | '\\'
                | '>'
                | '<'
                | '~'
                | '|'
                | '&'
                | ';'
                | '$'
                | '*'
                | '?'
                | '#'
                | '('
                | ')'
                | '`'
        )
    });
    let formatted_exec = if needs_quoting {
        let mut quoted = String::with_capacity(pct_escaped.len() + 4);
        quoted.push('"');
        for ch in pct_escaped.chars() {
            if matches!(ch, '"' | '`' | '$' | '\\') {
                quoted.push('\\');
            }
            quoted.push(ch);
        }
        quoted.push('"');
        quoted
    } else {
        pct_escaped
    };
    let exec_line = if start_minimized {
        format!("{formatted_exec} --minimized")
    } else {
        formatted_exec
    };

    format!(
        "[Desktop Entry]\nType=Application\nVersion=1.0\nName=MailDesk\nComment=MailDesk Multi-Account Email Workbench\nExec={exec_line}\nIcon=maildesk\nTerminal=false\nCategories=Office;Email;Network;\nStartupNotify=false\nStartupWMClass=maildesk\nX-GNOME-Autostart-enabled=true\n"
    )
}

pub fn build_macos_launch_agent_plist(exe_str: &str, start_minimized: bool) -> String {
    let escape_xml = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    };
    let escaped_exe = escape_xml(exe_str);
    let minimized_arg = if start_minimized {
        "\n    <string>--minimized</string>"
    } else {
        ""
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>com.maildesk.app</string>
  <key>ProgramArguments</key>
  <array>
    <string>{escaped_exe}</string>{minimized_arg}
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>ProcessType</key>
  <string>Interactive</string>
</dict>
</plist>
"#
    )
}

/// 同步配置当前用户开机自启（Windows 注册表 HKCU\Run / macOS ~/Library/LaunchAgents / Linux ~/.config/autostart，均无需管理员权限）
pub fn sync_windows_autostart(enabled: bool, start_minimized: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

        if enabled {
            let exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}"))?;
            let value = if start_minimized {
                format!("\"{}\" --minimized", exe.display())
            } else {
                format!("\"{}\"", exe.display())
            };
            let status = std::process::Command::new("reg")
                .args([
                    "add",
                    RUN_KEY,
                    "/v",
                    "MailDesk",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &value,
                    "/f",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| format!("写入开机自启注册表失败: {e}"))?;
            if !status.success() {
                return Err("写入开机自启注册表项返回非零状态".to_string());
            }
        } else {
            let _ = std::process::Command::new("reg")
                .args(["delete", RUN_KEY, "/v", "MailDesk", "/f"])
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var("HOME")
            .map(PathBuf::from)
            .map_err(|_| "无法获取 macOS 用户主目录 HOME".to_string())?;
        let agents_dir = home.join("Library").join("LaunchAgents");
        let plist_path = agents_dir.join("com.maildesk.app.plist");
        if enabled {
            fs::create_dir_all(&agents_dir)
                .map_err(|e| format!("无法创建 LaunchAgents 目录: {e}"))?;
            let exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}"))?;
            let plist = build_macos_launch_agent_plist(&exe.to_string_lossy(), start_minimized);
            fs::write(&plist_path, plist)
                .map_err(|e| format!("写入 macOS 开机自启配置失败: {e}"))?;
        } else if plist_path.exists() {
            let _ = fs::remove_file(&plist_path);
        }
        Ok(())
    }
    #[cfg(target_os = "linux")]
    {
        let config_root = std::env::var("XDG_CONFIG_HOME")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var("HOME")
                    .ok()
                    .map(|h| PathBuf::from(h).join(".config"))
            })
            .ok_or_else(|| "无法获取 Linux 用户配置目录 XDG_CONFIG_HOME / HOME".to_string())?;
        let autostart_dir = config_root.join("autostart");
        let desktop_path = autostart_dir.join("maildesk.desktop");
        if enabled {
            fs::create_dir_all(&autostart_dir)
                .map_err(|e| format!("无法创建 Linux autostart 目录: {e}"))?;
            // AppImage 运行时 current_exe() 指向临时 FUSE 挂载点，自启项须写入外部真实 .AppImage 路径
            let exec_target = std::env::var("APPIMAGE")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty() && !s.starts_with("/tmp/.mount_"))
                .map(PathBuf::from)
                .map_or_else(
                    || std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}")),
                    Ok,
                )?;
            let desktop_content =
                build_linux_autostart_desktop_entry(&exec_target.to_string_lossy(), start_minimized);
            fs::write(&desktop_path, desktop_content)
                .map_err(|e| format!("写入 Linux 开机自启配置失败: {e}"))?;
        } else if desktop_path.exists() {
            let _ = fs::remove_file(&desktop_path);
        }
        Ok(())
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = (enabled, start_minimized);
        Ok(())
    }
}

// ======================== 跨设备全量主密码加密备份与无损恢复 (.mdbak) ========================

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct PortableGroupSchedule {
    #[serde(default)]
    group_id: Option<i64>,
    #[serde(default)]
    group_name: Option<String>,
    #[serde(default)]
    group_path: Option<String>,
    interval_minutes: u32,
    enabled: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct PortableBackupArchive {
    version: String,
    exported_at: String,
    enterprise_settings: EnterpriseSettings,
    ui_preferences: UiPreferences,
    hidden_columns: Vec<String>,
    groups: Vec<Group>,
    tags: Vec<Tag>,
    proxies: Vec<ProxyConfig>,
    accounts: Vec<EmailAccount>,
    #[serde(default)]
    pub recovery_emails: HashMap<String, String>,
    webhooks: Vec<WebhookConfig>,
    automation_rules: Vec<AutomationRule>,
    #[serde(default)]
    group_schedules: Vec<PortableGroupSchedule>,
    #[serde(default)]
    icloud_hme_portable_json: Option<String>,
    #[serde(default)]
    pub cf_temp_mail_portable_json: Option<String>,
    #[serde(default)]
    plugin_manager_portable_json: Option<String>,
    #[serde(default)]
    plugin_bundles: Vec<crate::plugins::PortablePluginBundle>,
}

/// 构造每个分组的完整层级路径（形如 `"Parent\u{1f}Child"`），防止同名子分组在跨库恢复时发生扁平重名覆盖
fn build_group_full_paths(groups: &[Group]) -> HashMap<i64, String> {
    let by_id: HashMap<i64, (&str, Option<i64>)> = groups
        .iter()
        .filter_map(|g| g.group_id.map(|id| (id, (g.name.trim(), g.parent_id))))
        .collect();
    let mut paths = HashMap::with_capacity(by_id.len());
    for &gid in by_id.keys() {
        let mut chain: Vec<&str> = Vec::new();
        let mut visited: HashSet<i64> = HashSet::new();
        let mut cur = Some(gid);
        while let Some(cid) = cur {
            if !visited.insert(cid) || chain.len() >= 32 {
                break;
            }
            if let Some(&(name, pid)) = by_id.get(&cid) {
                chain.push(name);
                cur = pid;
            } else {
                break;
            }
        }
        chain.reverse();
        if !chain.is_empty() {
            paths.insert(gid, chain.join("\u{1f}"));
        }
    }
    paths
}

pub fn export_encrypted_backup_file(
    target_path: &Path,
    passphrase: &str,
    db: &Database,
) -> Result<usize, String> {
    export_encrypted_backup_file_with_paths(target_path, passphrase, db, None)
}

pub fn export_encrypted_backup_file_with_paths(
    target_path: &Path,
    passphrase: &str,
    db: &Database,
    paths: Option<&crate::config::AppPaths>,
) -> Result<usize, String> {
    let accounts = db.list_accounts()?;
    let groups = db.list_groups()?;
    let group_name_by_id: HashMap<i64, String> = groups
        .iter()
        .filter_map(|g| g.group_id.map(|id| (id, g.name.clone())))
        .collect();
    let group_path_by_id = build_group_full_paths(&groups);
    let group_schedules: Vec<PortableGroupSchedule> = db
        .list_schedules()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|s| {
            let gid = s.group_id?;
            Some(PortableGroupSchedule {
                group_id: Some(gid),
                group_name: group_name_by_id.get(&gid).cloned(),
                group_path: group_path_by_id.get(&gid).cloned(),
                interval_minutes: s.interval_minutes,
                enabled: s.enabled,
            })
        })
        .collect();
    let icloud_hme_portable_json = crate::icloud_hme::export_portable_state_json(db)?;
    let cf_temp_mail_portable_json = crate::cf_temp_mail::export_portable_state_json(db)?;
    let (plugin_manager_portable_json, plugin_bundles) =
        crate::plugins::export_portable_plugin_state(db, paths)?;
    let archive = PortableBackupArchive {
        version: "1.5.0".to_string(),
        exported_at: Utc::now().to_rfc3339(),
        enterprise_settings: db.load_enterprise_settings(),
        ui_preferences: db.load_ui_preferences(),
        hidden_columns: db
            .get_setting::<Vec<String>>("hidden_account_columns")?
            .unwrap_or_default(),
        groups,
        tags: db.list_tags()?,
        proxies: db.list_proxies()?,
        accounts: accounts.clone(),
        recovery_emails: db.load_account_recovery_emails(),
        webhooks: db.list_webhooks()?,
        automation_rules: db.list_automation_rules()?,
        group_schedules,
        icloud_hme_portable_json,
        cf_temp_mail_portable_json,
        plugin_manager_portable_json,
        plugin_bundles,
    };
    let json_bytes = serde_json::to_vec(&archive)
        .map_err(|e| format!("序列化加密备份数据失败: {e}"))?;
    let encrypted = encrypt_portable_backup(&json_bytes, passphrase)?;

    let tmp = target_path.with_extension("mdbak.tmp");
    fs::write(&tmp, &encrypted).map_err(|e| format!("写入加密备份临时文件失败: {e}"))?;
    fs::rename(&tmp, target_path).map_err(|e| format!("保存加密备份文件失败: {e}"))?;
    Ok(accounts.len())
}

pub fn import_encrypted_backup_file(
    source_path: &Path,
    passphrase: &str,
    db: &Database,
) -> Result<BackupRestoreOutcome, String> {
    import_encrypted_backup_file_with_paths(source_path, passphrase, db, None)
}

pub fn import_encrypted_backup_file_with_paths(
    source_path: &Path,
    passphrase: &str,
    db: &Database,
    paths: Option<&crate::config::AppPaths>,
) -> Result<BackupRestoreOutcome, String> {
    let blob = fs::read(source_path).map_err(|e| format!("读取加密备份文件失败: {e}"))?;
    let plain = decrypt_portable_backup(&blob, passphrase)?;
    let archive: PortableBackupArchive = serde_json::from_slice(&plain)
        .map_err(|e| format!("解析加密备份包结构失败: {e}"))?;
    crate::oauth::clear_all_cached_oauth_tokens();

    // 1. 恢复分组树并建立旧 ID -> 新 ID 映射
    let mut group_id_map: HashMap<i64, i64> = HashMap::new();
    let mut pending_groups = archive.groups.clone();
    for _ in 0..=pending_groups.len() {
        if pending_groups.is_empty() {
            break;
        }
        let mut next_round = Vec::new();
        let current_groups = db.list_groups().unwrap_or_default();
        for g in pending_groups {
            let Some(old_gid) = g.group_id else {
                continue;
            };
            let mapped_parent = match g.parent_id {
                None => Some(None),
                Some(pid) => group_id_map.get(&pid).copied().map(Some),
            };
            let Some(new_parent) = mapped_parent else {
                next_round.push(g);
                continue;
            };
            if let Some(found) = current_groups
                .iter()
                .find(|cg| cg.parent_id == new_parent && cg.name == g.name)
                .and_then(|cg| cg.group_id)
            {
                group_id_map.insert(old_gid, found);
            } else if let Ok(created_id) = db.create_group(&g.name, new_parent) {
                group_id_map.insert(old_gid, created_id);
            }
        }
        pending_groups = next_round;
    }

    // 2. 恢复标签池并建立标签名 -> 新 ID 映射
    let mut tag_name_map: HashMap<String, i64> = HashMap::new();
    for t in db.list_tags().unwrap_or_default() {
        if let Some(tid) = t.tag_id {
            tag_name_map.insert(t.name, tid);
        }
    }
    for t in &archive.tags {
        if !tag_name_map.contains_key(&t.name) {
            if let Ok(tid) = db.create_tag(&t.name, &t.color) {
                tag_name_map.insert(t.name.clone(), tid);
            }
        }
    }

    // 3. 恢复代理池（使用当前机器的新 DPAPI 密钥重新加密保存）
    let mut proxy_id_map: HashMap<i64, i64> = HashMap::new();
    for p in &archive.proxies {
        let _ = db.add_proxy(p);
    }
    let all_proxies = db.list_proxies().unwrap_or_default();
    for p in &archive.proxies {
        if let Some(old_pid) = p.proxy_id {
            if let Some(found) = all_proxies.iter().find(|np| {
                np.proxy_type == p.proxy_type
                    && np.host.eq_ignore_ascii_case(&p.host)
                    && np.port == p.port
                    && np.username == p.username
            }) {
                if let Some(new_pid) = found.proxy_id {
                    proxy_id_map.insert(old_pid, new_pid);
                }
            }
        }
    }

    // 4. 恢复全部邮箱账号（包含密码、OAuth Refresh Token、2FA TOTP 与分组/代理/标签绑定）
    let mut remapped_accounts = Vec::with_capacity(archive.accounts.len());
    for mut acc in archive.accounts.clone() {
        acc.account_id = None;
        acc.group_id = acc.group_id.and_then(|gid| group_id_map.get(&gid).copied());
        acc.proxy_id = acc.proxy_id.and_then(|pid| proxy_id_map.get(&pid).copied());
        remapped_accounts.push(acc);
    }
    let _ = db.add_accounts(&remapped_accounts)?;

    // 同步恢复账号标签关联
    let saved_accounts = db.list_accounts().unwrap_or_default();
    for orig in &archive.accounts {
        if orig.tags.is_empty() {
            continue;
        }
        if let Some(target_aid) = saved_accounts
            .iter()
            .find(|sa| {
                sa.email.eq_ignore_ascii_case(&orig.email) && sa.protocol == orig.protocol
            })
            .and_then(|sa| sa.account_id)
        {
            for tg in &orig.tags {
                if let Some(&tid) = tag_name_map.get(&tg.name) {
                    let _ = db.assign_tag(&[target_aid], tid, true);
                }
            }
        }
    }

    // 5. 恢复辅助邮箱绑定表、系统设置、外观偏好、全局与分组定时计划、Webhook 及自动化规则
    if !archive.recovery_emails.is_empty() {
        let mut merged_recovery = db.load_account_recovery_emails();
        for (email, rec) in &archive.recovery_emails {
            let key = email.trim().to_ascii_lowercase();
            let val = rec.trim();
            if !key.is_empty() && !val.is_empty() {
                merged_recovery.insert(key, val.to_string());
            }
        }
        db.save_account_recovery_emails(&merged_recovery)?;
    }

    let _ = db.save_enterprise_settings(&archive.enterprise_settings);
    let _ = db.save_ui_preferences(&archive.ui_preferences);
    let _ = db.set_setting("hidden_account_columns", &archive.hidden_columns);
    let _ = db.upsert_schedule(
        None,
        archive.enterprise_settings.schedule_interval,
        archive.enterprise_settings.schedule_enabled,
    );

    let restored_groups = db.list_groups().unwrap_or_default();
    let new_paths_by_id = build_group_full_paths(&restored_groups);
    let group_path_map: HashMap<String, i64> = new_paths_by_id
        .into_iter()
        .map(|(gid, path)| (path, gid))
        .collect();
    let archive_paths_by_old_id = build_group_full_paths(&archive.groups);
    let mut unique_leaf_name_map: HashMap<String, Option<i64>> = HashMap::new();
    for g in &restored_groups {
        if let Some(gid) = g.group_id {
            unique_leaf_name_map
                .entry(g.name.trim().to_string())
                .and_modify(|slot| *slot = None)
                .or_insert(Some(gid));
        }
    }
    for gs in &archive.group_schedules {
        let resolved_by_id = gs
            .group_id
            .and_then(|old_id| group_id_map.get(&old_id).copied());
        let resolved_by_path = gs
            .group_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|p| group_path_map.get(p).copied())
            .or_else(|| {
                gs.group_id
                    .and_then(|old_id| archive_paths_by_old_id.get(&old_id))
                    .and_then(|p| group_path_map.get(p).copied())
            });
        let resolved_by_name = gs
            .group_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|gname| {
                group_path_map
                    .get(gname)
                    .copied()
                    .or_else(|| unique_leaf_name_map.get(gname).and_then(|v| *v))
            });
        let target_gid = resolved_by_id.or(resolved_by_path).or(resolved_by_name);
        if let Some(new_gid) = target_gid {
            let _ = db.upsert_schedule(Some(new_gid), gs.interval_minutes, gs.enabled);
        }
    }

    let mut webhook_id_map: HashMap<i64, i64> = HashMap::new();
    for mut wh in archive.webhooks {
        let old_wid = wh.webhook_id;
        wh.webhook_id = None;
        if wh.secret.trim().is_empty() && !wh.has_secret {
            wh.secret = "__CLEAR__".to_string();
        }
        if let Ok(new_wid) = db.upsert_webhook(&wh) {
            if let Some(oid) = old_wid {
                webhook_id_map.insert(oid, new_wid);
            }
        }
    }
    let mut rules_restored = 0usize;
    for mut rule in archive.automation_rules {
        rule.rule_id = None;
        rule.webhook_id = rule
            .webhook_id
            .and_then(|wid| webhook_id_map.get(&wid).copied());
        if db.upsert_automation_rule(&rule).is_ok() {
            rules_restored += 1;
        }
    }

    // 6. 恢复 iCloud HME 母号状态与插件状态；若备份包为纯净无 HME / 无插件备份则清空目标机旧残留状态
    let archive_emails: HashSet<String> = remapped_accounts
        .iter()
        .map(|a| a.email.trim().to_ascii_lowercase())
        .collect();
    match archive
        .icloud_hme_portable_json
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(hme_json) => {
            crate::icloud_hme::import_portable_state_json(db, hme_json)?;
        }
        None => {
            crate::icloud_hme::clear_all_hme_state(db, paths, &archive_emails)?;
        }
    }

    match archive
        .cf_temp_mail_portable_json
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(cf_json) => {
            crate::cf_temp_mail::import_portable_state_json(db, cf_json, &proxy_id_map)?;
        }
        None => {
            crate::cf_temp_mail::clear_all_cf_temp_mail_state(db, paths, &archive_emails)?;
        }
    }

    let has_plugin_state = archive
        .plugin_manager_portable_json
        .as_deref()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
        || !archive.plugin_bundles.is_empty();
    if has_plugin_state {
        crate::plugins::import_portable_plugin_state(
            db,
            paths,
            archive.plugin_manager_portable_json.as_deref(),
            &archive.plugin_bundles,
        )?;
    } else {
        crate::plugins::clear_all_plugin_state(db, paths)?;
    }
    if let Some(p) = paths {
        let _ = crate::icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(db, p);
        let _ = crate::cf_temp_mail::reconcile_cf_temp_mail_to_maildesk_accounts(db, p);
    }

    Ok(BackupRestoreOutcome {
        accounts_restored: remapped_accounts.len(),
        proxies_restored: archive.proxies.len(),
        groups_restored: archive.groups.len(),
        rules_restored,
    })
}
