use crate::domain::{AccountStatus, EmailAccount, ImportPreviewRow, ProtocolType, SecurityMode};
use crate::providers::{
    default_server_for_protocol, lookup_provider_by_email, lookup_provider_by_hint,
};
use encoding_rs::GB18030;
use regex::Regex;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;
use uuid::Uuid;

const MAX_FILE_SIZE: u64 = 20 * 1024 * 1024;
const MAX_LINES: usize = 100_000;

struct ImportPatterns {
    email_exact: Regex,
    email_search: Regex,
    proxy_search: Regex,
    token_split: Regex,
}

fn patterns() -> &'static ImportPatterns {
    static PATTERNS: OnceLock<ImportPatterns> = OnceLock::new();
    PATTERNS.get_or_init(|| ImportPatterns {
        email_exact: Regex::new(
            r"(?i)^[^\s@]{1,64}@[^\s@.]{1,253}(?:\.[^\s@.]{1,63})+$",
        )
        .unwrap(),
        email_search: Regex::new(r"(?i)[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}").unwrap(),
        proxy_search: Regex::new(r"(?:\d{1,3}\.){3}\d{1,3}:\d{2,5}(?::[^\s|]+){0,2}").unwrap(),
        token_split: Regex::new(r"[\s|,;]+").unwrap(),
    })
}

pub fn mask_raw_line(line: &str) -> String {
    if let Some(m) = patterns().email_search.find(line) {
        let email = m.as_str();
        if let Some((local, domain)) = email.split_once('@') {
            let prefix: String = local.chars().take(2).collect();
            return format!("{prefix}***@{domain}");
        }
    }
    "<无法识别的导入行>".to_string()
}

fn oauth_provider_for_client_id(value: &str) -> &'static str {
    let trimmed = value.trim();
    if Uuid::parse_str(trimmed).is_ok() {
        "microsoft"
    } else if trimmed.len() <= 255
        && trimmed
            .to_ascii_lowercase()
            .ends_with(".apps.googleusercontent.com")
    {
        "google"
    } else {
        ""
    }
}

fn auth_label_for(acc: &EmailAccount) -> String {
    if acc.protocol == ProtocolType::Graph {
        "Microsoft Graph OAuth2".to_string()
    } else if !acc.refresh_token.is_empty() && !acc.client_id.is_empty() {
        "IMAP OAuth2".to_string()
    } else {
        "密码 / 授权码".to_string()
    }
}

fn build_base_account(email: &str) -> EmailAccount {
    let clean_email = email.trim().to_lowercase();
    EmailAccount {
        account_id: None,
        email: clean_email.clone(),
        provider: "custom".to_string(),
        protocol: ProtocolType::Imap,
        host: String::new(),
        port: 993,
        security: SecurityMode::Ssl,
        username: clean_email,
        secret: String::new(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".to_string(),
        oauth_provider: String::new(),
        smtp_host: String::new(),
        smtp_port: 0,
        smtp_security: SecurityMode::Ssl,
        proxy_id: None,
        web_auth_status: "not_configured".to_string(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: false,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: Vec::new(),
        status: AccountStatus::Disconnected,
        status_label: AccountStatus::Disconnected.label().to_string(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    }
}

/// 解析多行自由粘贴或 `----` 分隔账号文本
pub fn parse_import_text(text: &str) -> Result<Vec<ImportPreviewRow>, String> {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() > MAX_LINES {
        return Err(format!("单次导入最多支持 {MAX_LINES} 行"));
    }
    let mut rows = Vec::new();
    for (idx, raw_line) in lines.into_iter().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let line_no = idx + 1;
        let row = if trimmed.contains("----") {
            parse_delimited_line(line_no, trimmed)
        } else {
            parse_freeform_line(line_no, trimmed)
        };
        rows.push(row);
    }
    Ok(rows)
}

fn strip_2fa_prefix(s: &str) -> Option<&str> {
    let t = s.trim();
    if t.len() > 4 && t[..4].eq_ignore_ascii_case("2fa:") {
        let rest = t[4..].trim();
        if !rest.is_empty() {
            return Some(rest);
        }
    }
    if t.len() > 5 && t[..5].eq_ignore_ascii_case("totp:") {
        let rest = t[5..].trim();
        if !rest.is_empty() {
            return Some(rest);
        }
    }
    None
}

fn normalize_totp_secret(s: &str) -> String {
    strip_2fa_prefix(s)
        .unwrap_or_else(|| s.trim())
        .to_string()
}

fn looks_like_totp_secret(s: &str) -> bool {
    if strip_2fa_prefix(s).is_some() {
        return true;
    }
    let clean: String = s
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    let unpadded = clean.trim_end_matches('=');
    if !(16..=64).contains(&unpadded.len()) {
        return false;
    }
    if !unpadded
        .chars()
        .all(|c| matches!(c.to_ascii_uppercase(), 'A'..='Z' | '2'..='7'))
    {
        return false;
    }
    let upper = unpadded.to_ascii_uppercase();
    data_encoding::BASE32_NOPAD
        .decode(upper.as_bytes())
        .map(|b| b.len() >= 10)
        .unwrap_or(false)
}

fn match_preset_for_email_and_host(
    email: &str,
    host: &str,
) -> Option<&'static crate::providers::ProviderPreset> {
    if let Some(p) = lookup_provider_by_email(email) {
        if p.imap_host.eq_ignore_ascii_case(host) || p.pop_host.eq_ignore_ascii_case(host) {
            return Some(p);
        }
    }
    for p in [
        &crate::providers::EXMAIL_QQ_PRESET,
        &crate::providers::QIYE_ALIYUN_PRESET,
        &crate::providers::QIYE_163_PRESET,
        &crate::providers::FEISHU_PRESET,
    ] {
        if p.imap_host.eq_ignore_ascii_case(host) || p.pop_host.eq_ignore_ascii_case(host) {
            return Some(p);
        }
    }
    crate::providers::PRESET_PROVIDERS
        .iter()
        .find(|p| p.imap_host.eq_ignore_ascii_case(host) || p.pop_host.eq_ignore_ascii_case(host))
}

fn looks_like_inline_proxy_token(tok: &str) -> Option<crate::domain::ProxyConfig> {
    let t = tok.trim();
    if t.is_empty() || t.len() > 160 || t.contains(' ') || strip_2fa_prefix(t).is_some() {
        return None;
    }
    let low = t.to_ascii_lowercase();
    if low.starts_with("socks5://")
        || low.starts_with("socks5h://")
        || low.starts_with("socks://")
        || low.starts_with("http://")
        || low.starts_with("https://")
    {
        return crate::net_proxy::parse_single_proxy_spec(t, crate::domain::ProxyType::Socks5);
    }
    if t.contains('@') || !t.contains(':') || !oauth_provider_for_client_id(t).is_empty() {
        return None;
    }
    let host_part = t.split(':').next().unwrap_or("");
    let is_ipv4 = {
        let segs: Vec<&str> = host_part.split('.').collect();
        segs.len() == 4 && segs.iter().all(|s| s.parse::<u8>().is_ok())
    };
    let is_domain = host_part.contains('.')
        && host_part.len() >= 4
        && host_part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    if is_ipv4 || is_domain {
        return crate::net_proxy::parse_single_proxy_spec(t, crate::domain::ProxyType::Socks5);
    }
    None
}

fn append_account_note(note: &mut String, addition: &str) {
    let clean = addition.trim();
    if clean.is_empty() {
        return;
    }
    if note.is_empty() {
        *note = clean.chars().take(240).collect();
    } else if !note.contains(clean) {
        let merged = format!("{note} | {clean}");
        *note = merged.chars().take(240).collect();
    }
}

fn looks_like_oauth_refresh_token(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() || t.contains(char::is_whitespace) || strip_2fa_prefix(t).is_some() {
        return false;
    }
    t.starts_with("M.C")
        || t.starts_with("0.A")
        || t.starts_with("1//")
        || (t.len() >= 72 && t.is_ascii())
        || (t.len() >= 48
            && t.is_ascii()
            && t.matches('.').count() >= 2
            && !patterns().email_exact.is_match(t))
}

fn is_domestic_auth_code_only_provider(preset_key: &str) -> bool {
    matches!(
        preset_key,
        "163"
            | "126"
            | "yeah"
            | "88"
            | "qiye_163"
            | "qq"
            | "foxmail"
            | "exmail_qq"
            | "sina"
            | "sohu"
            | "139"
            | "189"
            | "21cn"
    )
}

fn provider_uses_app_password(preset_key: &str) -> bool {
    is_domestic_auth_code_only_provider(preset_key)
        || matches!(
            preset_key,
            "aliyun"
                | "qiye_aliyun"
                | "icloud"
                | "yahoo"
                | "yahoo_jp"
                | "aol"
                | "gmail"
                | "mailru"
                | "yandex"
                | "zoho"
                | "zoho_cn"
                | "fastmail"
        )
}

fn looks_like_bare_totp_for_provider(
    seg: &str,
    preset_key: Option<&str>,
    is_only_extra_col: bool,
) -> bool {
    if strip_2fa_prefix(seg).is_some() {
        return true;
    }
    if !looks_like_totp_secret(seg) {
        return false;
    }
    if let Some(pk) = preset_key {
        // 国内授权码邮箱（163/126/yeah/qq/sina/sohu 等）无显式 2FA: 前缀且仅 3 列时，第 3 列优先识别为客户端授权码
        if is_domestic_auth_code_only_provider(pk) && is_only_extra_col {
            return false;
        }
        // Gmail / iCloud / Yahoo 等 16 位小写应用专用密码（含 4x4 空格或连字符形态）不应误判为裸 Base32 TOTP
        if provider_uses_app_password(pk) {
            let compact: String = seg
                .trim()
                .chars()
                .filter(|c| !c.is_whitespace() && *c != '-')
                .collect();
            let has_lowercase = compact.chars().any(|c| c.is_ascii_lowercase());
            if compact.len() == 16 && has_lowercase {
                return false;
            }
        }
    }
    true
}

fn looks_like_app_specific_password(preset_key: &str, seg: &str) -> bool {
    if !provider_uses_app_password(preset_key) {
        return false;
    }
    let t = seg.trim();
    if t.is_empty()
        || !t.is_ascii()
        || t.contains('@')
        || strip_2fa_prefix(t).is_some()
        || patterns().email_exact.is_match(t)
    {
        return false;
    }
    // 兼容 Gmail/Yahoo 4x4 空格分隔应用专用密码（如 abcd efgh ijkl mnop）
    let ws_parts: Vec<&str> = t.split_whitespace().collect();
    if ws_parts.len() == 4
        && ws_parts
            .iter()
            .all(|p| p.len() == 4 && p.chars().all(|c| c.is_ascii_alphanumeric()))
    {
        return true;
    }
    // 排除含多词空格的普通英文备注
    if ws_parts.len() != 1 {
        return false;
    }
    // 兼容 iCloud xxxx-xxxx-xxxx-xxxx 应用专用密码
    let dash_parts: Vec<&str> = t.split('-').collect();
    if dash_parts.len() == 4
        && dash_parts
            .iter()
            .all(|p| p.len() == 4 && p.chars().all(|c| c.is_ascii_alphanumeric()))
    {
        return true;
    }
    // 常规 12~20 位纯字母数字应用专用授权码
    (12..=20).contains(&t.len()) && t.chars().all(|c| c.is_ascii_alphanumeric())
}

fn looks_like_unported_mail_host(seg: &str) -> bool {
    let low = seg.trim().to_ascii_lowercase();
    if low.is_empty()
        || low.contains(char::is_whitespace)
        || low.contains('@')
        || !low.contains('.')
    {
        return false;
    }
    (low.starts_with("imap.")
        || low.starts_with("pop.")
        || low.starts_with("pop3.")
        || low.starts_with("mail.")
        || low.starts_with("mx."))
        && low
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// 从单行文本中先行剥离内联专属代理（支持空白/`|` 分隔及冒号串联的代理 URL 或 `IP:端口[:账号:密码]`）
fn extract_inline_proxy_from_line(line: &str) -> (String, Option<crate::domain::ProxyConfig>) {
    // 1. 优先扫描空白、`|`、`,`、`;` 分隔的独立代理 token（如 socks5://... 或 domain:1080:u:p）
    let mut token_ranges: Vec<(usize, usize)> = Vec::new();
    let mut seg_start: Option<usize> = None;
    for (idx, ch) in line.char_indices() {
        let is_sep = ch.is_whitespace() || matches!(ch, '|' | ',' | ';');
        if is_sep {
            if let Some(st) = seg_start.take() {
                token_ranges.push((st, idx));
            }
        } else if seg_start.is_none() {
            seg_start = Some(idx);
        }
    }
    if let Some(st) = seg_start {
        token_ranges.push((st, line.len()));
    }
    if token_ranges.len() >= 2 {
        for &(st, ed) in token_ranges.iter().skip(1) {
            let candidate = &line[st..ed];
            if let Some(px) = looks_like_inline_proxy_token(candidate) {
                let mut rebuilt = String::with_capacity(line.len());
                rebuilt.push_str(line[..st].trim_end_matches(|c: char| {
                    c.is_whitespace() || matches!(c, '|' | ',' | ';')
                }));
                let right = line[ed..].trim_start_matches(|c: char| {
                    c.is_whitespace() || matches!(c, '|' | ',' | ';')
                });
                if !rebuilt.is_empty() && !right.is_empty() {
                    rebuilt.push(' ');
                }
                rebuilt.push_str(right);
                return (rebuilt.trim().to_string(), Some(px));
            }
        }
    }

    // 2. 检查冒号串联在行尾的协议代理 URL（如 email:pass:socks5://1.2.3.4:1080）
    let low = line.to_ascii_lowercase();
    for scheme_tag in [
        ":socks5h://",
        ":socks5://",
        ":socks://",
        ":https://",
        ":http://",
    ] {
        if let Some(pos) = low.rfind(scheme_tag) {
            let url_part = &line[pos + 1..];
            if !url_part.contains(char::is_whitespace) {
                if let Some(px) = looks_like_inline_proxy_token(url_part) {
                    return (line[..pos].trim().to_string(), Some(px));
                }
            }
        }
    }

    // 3. 检查 IPv4 代理片段（兼容 email:pass:1.2.3.4:1080[:u:p] 及普通内联 IPv4 代理）
    if let Some(pm) = patterns().proxy_search.find(line) {
        let st = pm.start();
        let boundary_ok = st == 0
            || line[..st]
                .chars()
                .next_back()
                .map(|c| c.is_whitespace() || matches!(c, ':' | '|' | ',' | ';'))
                .unwrap_or(false);
        if boundary_ok {
            let matched = pm.as_str();
            let segs: Vec<&str> = matched.split(':').collect();
            // 若第 3/4 段形如 2FA 标签、TOTP 密钥、OAuth ClientID/RefreshToken 或邮箱，说明代理仅为无认证 IP:port
            let extra_looks_non_proxy_auth = segs.len() >= 3
                && segs[2..].iter().any(|s| {
                    s.eq_ignore_ascii_case("2fa")
                        || s.eq_ignore_ascii_case("totp")
                        || *s == "辅助"
                        || *s == "辅助邮箱"
                        || s.eq_ignore_ascii_case("recovery")
                        || s.contains('@')
                        || !oauth_provider_for_client_id(s).is_empty()
                        || looks_like_oauth_refresh_token(s)
                        || looks_like_totp_secret(s)
                });
            let mut candidate_slices: Vec<&str> = Vec::new();
            if !extra_looks_non_proxy_auth {
                candidate_slices.push(matched);
                if segs.len() > 4 {
                    let fourth_end = segs[..4].iter().map(|s| s.len()).sum::<usize>() + 3;
                    if fourth_end <= matched.len() {
                        candidate_slices.push(&matched[..fourth_end]);
                    }
                }
            }
            if segs.len() >= 2 {
                let second_end = segs[0].len() + 1 + segs[1].len();
                if second_end <= matched.len() {
                    candidate_slices.push(&matched[..second_end]);
                }
            }
            for cand in candidate_slices {
                if let Some(px) = looks_like_inline_proxy_token(cand) {
                    let actual_end = st + cand.len();
                    let cut_start = if st > 0 && line.as_bytes()[st - 1] == b':' {
                        st - 1
                    } else {
                        st
                    };
                    let left = line[..cut_start].trim_end();
                    let right = line[actual_end..].trim_start();
                    let joined = if left.is_empty() {
                        right.to_string()
                    } else if right.is_empty() {
                        left.to_string()
                    } else if line.as_bytes().get(cut_start) == Some(&b':')
                        && right.starts_with(':')
                    {
                        format!("{left}{right}")
                    } else {
                        format!("{left} {right}")
                    };
                    return (joined.trim().to_string(), Some(px));
                }
            }
        }
    }

    (line.trim().to_string(), None)
}

fn parse_delimited_line(line_number: usize, line: &str) -> ImportPreviewRow {
    let raw_parts: Vec<&str> = line.split("----").map(|s| s.trim()).collect();
    let masked = mask_raw_line(line);
    if raw_parts.is_empty() || !patterns().email_exact.is_match(raw_parts[0]) {
        return ImportPreviewRow {
            line_number,
            account: None,
            inline_proxy: None,
            confidence: "low".to_string(),
            warnings: Vec::new(),
            error: Some("首字段不是有效的邮箱地址".to_string()),
            raw_masked: masked,
            auth_label: String::new(),
        };
    }

    // 自动剥离同行附带的专属代理字段（如 email----pass----1.2.3.4:1080:u:p 或 socks5://...）
    let mut inline_proxy: Option<crate::domain::ProxyConfig> = None;
    let mut parts: Vec<&str> = Vec::with_capacity(raw_parts.len());
    parts.push(raw_parts[0]);
    for (idx, &seg) in raw_parts.iter().enumerate().skip(1) {
        // 至少保证第 2 段留给密码/ClientID，仅当总段数 >= 3 且 idx >= 2 时识别剥离代理字段
        if raw_parts.len() >= 3 && idx >= 2 && inline_proxy.is_none() {
            if let Some(px) = looks_like_inline_proxy_token(seg) {
                inline_proxy = Some(px);
                continue;
            }
        }
        parts.push(seg);
    }

    parse_structured_segments(line_number, masked, &parts, inline_proxy)
}

fn parse_structured_segments(
    line_number: usize,
    masked: String,
    parts: &[&str],
    inline_proxy: Option<crate::domain::ProxyConfig>,
) -> ImportPreviewRow {
    let email = parts[0].to_lowercase();
    let mut warnings = Vec::new();

    // 1. 显式服务器与端口：email----secret----host----port[----totp]
    if parts.len() >= 4
        && !parts[3].is_empty()
        && parts[3].chars().all(|c| c.is_ascii_digit())
        && !parts[2].contains('@')
        && strip_2fa_prefix(parts[2]).is_none()
        && (parts[2].is_empty() || parts[2].contains('.'))
    {
        let Ok(port) = parts[3].parse::<u16>() else {
            return error_row(line_number, masked, "端口号超出 1-65535 范围");
        };
        if port == 0 {
            return error_row(line_number, masked, "端口号不能为 0");
        }
        let host = parts[2].to_lowercase();
        if host.is_empty() {
            return error_row(line_number, masked, "缺少收件服务器主机名");
        }
        let protocol = if matches!(port, 110 | 995)
            || host.starts_with("pop.")
            || host.starts_with("pop3.")
        {
            ProtocolType::Pop3
        } else {
            ProtocolType::Imap
        };
        let security = if matches!(port, 993 | 995) {
            SecurityMode::Ssl
        } else {
            SecurityMode::Starttls
        };
        let mut acc = build_base_account(&email);
        let mut secret = parts[1].to_string();
        if let Some(preset) = match_preset_for_email_and_host(&email, &host) {
            acc.provider = preset.key.to_string();
            acc.smtp_host = preset.smtp_host.to_string();
            acc.smtp_port = preset.smtp_port;
            acc.smtp_security = preset.smtp_security;
            if matches!(preset.key, "gmail" | "yahoo" | "yahoo_jp" | "aol") {
                secret = secret.chars().filter(|c| !c.is_whitespace()).collect();
            }
        }
        acc.secret = secret;
        acc.host = host;
        acc.port = port;
        acc.protocol = protocol;
        acc.security = security;
        if parts.len() >= 5 {
            for &extra in &parts[4..] {
                if extra.is_empty() {
                    continue;
                }
                if patterns().email_exact.is_match(extra) && !extra.eq_ignore_ascii_case(&email) {
                    append_account_note(&mut acc.note, &format!("辅助邮箱:{extra}"));
                } else if acc.totp_secret.is_empty()
                    && (strip_2fa_prefix(extra).is_some() || looks_like_totp_secret(extra))
                {
                    acc.totp_secret = normalize_totp_secret(extra);
                } else if acc.totp_secret.is_empty() && parts.len() == 5 {
                    acc.totp_secret = normalize_totp_secret(extra);
                } else {
                    append_account_note(&mut acc.note, extra);
                }
            }
        }
        acc.has_totp = !acc.totp_secret.is_empty();
        let auth_label = auth_label_for(&acc);
        return ImportPreviewRow {
            line_number,
            account: Some(acc),
            inline_proxy,
            confidence: "high".to_string(),
            warnings,
            error: None,
            raw_masked: masked,
            auth_label,
        };
    }

    // 2. OAuth Client ID + Refresh Token 识别
    let mut oauth_found: Option<(usize, String, &'static str)> = None;
    for (idx, &val) in parts.iter().enumerate().skip(1) {
        let prov = oauth_provider_for_client_id(val);
        if !prov.is_empty() {
            oauth_found = Some((idx, val.to_string(), prov));
            break;
        }
    }
    if let Some((client_idx, client_id, oauth_prov)) = oauth_found {
        let best_rt = parts
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(i, v)| {
                *i != client_idx
                    && !v.is_empty()
                    && strip_2fa_prefix(v).is_none()
                    && !(patterns().email_exact.is_match(v) && !v.eq_ignore_ascii_case(&email))
            })
            .max_by_key(|(i, v)| {
                let token_like = (v.len() >= 80
                    || v.starts_with("0.")
                    || v.starts_with("1.")
                    || v.starts_with("M.")
                    || v.matches('.').count() >= 2) as i32;
                let adj = ((*i == client_idx + 1) as i32) * 2
                    + ((client_idx > 1 && *i == client_idx - 1) as i32);
                (token_like, adj, v.len())
            });
        let Some((rt_idx, rt)) = best_rt else {
            return error_row(line_number, masked, "OAuth 行缺少 Refresh Token");
        };
        let mut acc = build_base_account(&email);
        // 先剥离可能随附的辅助邮箱写入备注，再区分邮箱登录密码与 TOTP 2FA 密钥
        let mut remaining: Vec<(usize, &str)> = Vec::new();
        for (i, &v) in parts.iter().enumerate().skip(1) {
            if i == client_idx || i == rt_idx || v.is_empty() {
                continue;
            }
            if patterns().email_exact.is_match(v) && !v.eq_ignore_ascii_case(&email) {
                append_account_note(&mut acc.note, &format!("辅助邮箱:{v}"));
            } else {
                remaining.push((i, v));
            }
        }

        if let Some((totp_pos, &(_, totp_raw))) = remaining
            .iter()
            .enumerate()
            .find(|(_, (_, v))| strip_2fa_prefix(v).is_some())
        {
            acc.totp_secret = normalize_totp_secret(totp_raw);
            for (pos, &(_, seg)) in remaining.iter().enumerate() {
                if pos != totp_pos {
                    if acc.secret.is_empty() {
                        acc.secret = seg.to_string();
                    } else {
                        append_account_note(&mut acc.note, seg);
                    }
                }
            }
        } else if remaining.len() >= 2 {
            // 五段式历史导出或号商格式：email----pwd----cid----rt----totp
            if let Some((totp_pos, &(_, totp_raw))) = remaining
                .iter()
                .enumerate()
                .rev()
                .find(|(_, (idx, v))| {
                    (*idx > client_idx && *idx > rt_idx && looks_like_totp_secret(v))
                        || looks_like_totp_secret(v)
                })
            {
                acc.totp_secret = normalize_totp_secret(totp_raw);
                for (pos, &(_, seg)) in remaining.iter().enumerate() {
                    if pos != totp_pos {
                        if acc.secret.is_empty() {
                            acc.secret = seg.to_string();
                        } else {
                            append_account_note(&mut acc.note, seg);
                        }
                    }
                }
            } else {
                acc.secret = remaining[0].1.to_string();
                acc.totp_secret = normalize_totp_secret(remaining[1].1);
                for &(_, extra) in remaining.iter().skip(2) {
                    append_account_note(&mut acc.note, extra);
                }
            }
        } else if let Some(&(idx, single_val)) = remaining.first() {
            if idx > client_idx && idx > rt_idx && looks_like_totp_secret(single_val) {
                acc.totp_secret = normalize_totp_secret(single_val);
            } else {
                acc.secret = single_val.to_string();
            }
        }
        acc.has_totp = !acc.totp_secret.is_empty();
        acc.client_id = client_id;
        acc.refresh_token = (*rt).to_string();
        acc.oauth_provider = oauth_prov.to_string();
        acc.has_oauth = true;
        if oauth_prov == "google" {
            acc.provider = "gmail".to_string();
            acc.protocol = ProtocolType::Imap;
            acc.host = "imap.gmail.com".to_string();
            acc.port = 993;
            acc.security = SecurityMode::Ssl;
            acc.smtp_host = "smtp.gmail.com".to_string();
            acc.smtp_port = 465;
            acc.smtp_security = SecurityMode::Ssl;
        } else {
            acc.provider = "outlook".to_string();
            acc.protocol = ProtocolType::Graph;
            acc.host = "outlook.office365.com".to_string();
            acc.port = 993;
            acc.security = SecurityMode::Ssl;
            acc.smtp_host = "smtp.office365.com".to_string();
            acc.smtp_port = 587;
            acc.smtp_security = SecurityMode::Starttls;
        }
        let auth_label = auth_label_for(&acc);
        return ImportPreviewRow {
            line_number,
            account: Some(acc),
            inline_proxy,
            confidence: "high".to_string(),
            warnings,
            error: None,
            raw_masked: masked,
            auth_label,
        };
    }

    let preset = lookup_provider_by_email(&email);
    let preset_key = preset.map(|p| p.key);

    // 仅当包含类 JWT / 微软长 Refresh Token 却缺少合法 UUID Client ID 时报错，普通带辅助邮箱/2FA/备注的多段卡密正常导入
    if parts.len() >= 3
        && preset_key == Some("outlook")
        && parts
            .iter()
            .skip(1)
            .any(|seg| looks_like_oauth_refresh_token(seg))
    {
        return error_row(
            line_number,
            masked,
            "疑似 Outlook OAuth 行，但未找到有效的 UUID Client ID",
        );
    }

    if parts.len() < 2 || (parts[1].is_empty() && parts.iter().skip(2).all(|s| s.is_empty())) {
        return error_row(line_number, masked, "缺少密码或授权码字段");
    }

    // 3. 遍历 parts[2..] 智能分拣辅助邮箱与 2FA TOTP 密钥（绝不覆盖登录密码 acc.secret）
    let non_empty_extras: Vec<(usize, &str)> = parts
        .iter()
        .enumerate()
        .skip(2)
        .filter(|(_, s)| !s.is_empty())
        .map(|(i, &s)| (i, s))
        .collect();
    let is_only_extra_col = non_empty_extras.len() == 1;

    let mut extracted_totp = String::new();
    let mut note_items: Vec<String> = Vec::new();
    let mut unclassified_extras: Vec<(usize, &str)> = Vec::new();

    for (idx, seg) in non_empty_extras {
        if patterns().email_exact.is_match(seg) && !seg.eq_ignore_ascii_case(&email) {
            note_items.push(format!("辅助邮箱:{seg}"));
        } else if extracted_totp.is_empty()
            && looks_like_bare_totp_for_provider(seg, preset_key, is_only_extra_col)
        {
            extracted_totp = normalize_totp_secret(seg);
        } else {
            unclassified_extras.push((idx, seg));
        }
    }

    if let Some(p) = preset {
        let mut secret = parts[1].to_string();
        let mut confidence = "high";

        for (idx, seg) in unclassified_extras {
            if secret.is_empty() {
                secret = seg.to_string();
            } else if idx == 2 && looks_like_app_specific_password(p.key, seg) {
                // 仅当剩余未分类的第 3 段符合服务商“登录密码 + 应用专用授权码”特征时，才使用应用专用密码
                warnings.push("已按邮箱服务商使用授权码/应用专用密码字段".to_string());
                secret = seg.to_string();
                confidence = "medium";
            } else {
                note_items.push(seg.to_string());
            }
        }

        if secret.is_empty() {
            return error_row(line_number, masked, "缺少密码或授权码字段");
        }
        if matches!(p.key, "gmail" | "yahoo" | "yahoo_jp" | "aol") {
            secret = secret.chars().filter(|c| !c.is_whitespace()).collect();
        }
        let mut acc = build_base_account(&email);
        acc.provider = p.key.to_string();
        acc.host = p.imap_host.to_string();
        acc.port = p.imap_port;
        acc.security = p.imap_security;
        acc.smtp_host = p.smtp_host.to_string();
        acc.smtp_port = p.smtp_port;
        acc.smtp_security = p.smtp_security;
        acc.secret = secret;
        if !extracted_totp.is_empty() {
            acc.totp_secret = extracted_totp;
            acc.has_totp = true;
        }
        for item in note_items {
            append_account_note(&mut acc.note, &item);
        }
        let auth_label = auth_label_for(&acc);
        ImportPreviewRow {
            line_number,
            account: Some(acc),
            inline_proxy,
            confidence: confidence.to_string(),
            warnings,
            error: None,
            raw_masked: masked,
            auth_label,
        }
    } else {
        if unclassified_extras
            .iter()
            .any(|(_, seg)| looks_like_unported_mail_host(seg))
        {
            return error_row(
                line_number,
                masked,
                "自定义域名邮箱需要提供 IMAP 服务器和端口",
            );
        }
        let mut secret = parts[1].to_string();
        for (_, seg) in unclassified_extras {
            if secret.is_empty() {
                secret = seg.to_string();
            } else {
                note_items.push(seg.to_string());
            }
        }
        if secret.is_empty() {
            return error_row(line_number, masked, "缺少密码或授权码字段");
        }
        let domain = email.rsplit_once('@').map(|(_, d)| d).unwrap_or("");
        warnings.push("自定义域名使用自动发现候选配置，连接前请执行探测".to_string());
        let mut acc = build_base_account(&email);
        acc.provider = "custom".to_string();
        acc.host = format!("imap.{domain}");
        acc.port = 993;
        acc.security = SecurityMode::Ssl;
        acc.secret = secret;
        if !extracted_totp.is_empty() {
            acc.totp_secret = extracted_totp;
            acc.has_totp = true;
        }
        for item in note_items {
            append_account_note(&mut acc.note, &item);
        }
        let auth_label = auth_label_for(&acc);
        ImportPreviewRow {
            line_number,
            account: Some(acc),
            inline_proxy,
            confidence: "low".to_string(),
            warnings,
            error: None,
            raw_masked: masked,
            auth_label,
        }
    }
}

/// 识别并切分标准冒号 `:` 分隔卡密格式（如 `email:pass`、`email:pass:recovery`、`email:pass:recovery:totp`、`email:pass:uuid:rt`）
fn try_split_colon_delimited_segments(clean_line: &str) -> Option<Vec<String>> {
    let trimmed = clean_line.trim();
    if trimmed.contains(['|', ';', '\t']) {
        return None;
    }
    let (head, tail) = trimmed.split_once(':')?;
    if !patterns().email_exact.is_match(head)
        || tail.is_empty()
        || tail.contains(char::is_whitespace)
    {
        return None;
    }
    let raw_segs: Vec<&str> = tail.split(':').collect();
    let mut out = Vec::with_capacity(raw_segs.len() + 1);
    out.push(head.to_string());
    let mut idx = 0usize;
    while idx < raw_segs.len() {
        let cur = raw_segs[idx];
        if idx >= 1
            && (cur.eq_ignore_ascii_case("2fa") || cur.eq_ignore_ascii_case("totp"))
            && idx + 1 < raw_segs.len()
            && !raw_segs[idx + 1].is_empty()
        {
            out.push(format!("2FA:{}", raw_segs[idx + 1]));
            idx += 2;
            continue;
        }
        if idx >= 1
            && (cur == "辅助邮箱" || cur == "辅助" || cur.eq_ignore_ascii_case("recovery"))
            && idx + 1 < raw_segs.len()
            && patterns().email_exact.is_match(raw_segs[idx + 1])
        {
            out.push(raw_segs[idx + 1].to_string());
            idx += 2;
            continue;
        }
        out.push(cur.to_string());
        idx += 1;
    }
    Some(out)
}

/// 清理自由文本中的单个候选字段：仅剥离外层成对引号或前导键名分隔符，100% 保留末尾 `=`、`)`、`]`、`}`、`>` 等强密码字符
fn clean_freeform_token(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"'))
            || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s = &s[1..s.len() - 1];
    }
    let trimmed_sep = s.trim_matches([':', '：', '=']);
    if trimmed_sep.is_empty() {
        return None;
    }
    const FIELD_LABELS: &[&str] = &[
        "password",
        "passwd",
        "pwd",
        "pass",
        "secret",
        "authcode",
        "apppassword",
        "密码",
        "授权码",
        "应用专用密码",
        "应用密码",
        "客户端密码",
    ];
    for &label in FIELD_LABELS {
        if trimmed_sep.eq_ignore_ascii_case(label) {
            return None;
        }
        if s.len() > label.len()
            && s.is_char_boundary(label.len())
            && s[..label.len()].eq_ignore_ascii_case(label)
        {
            let rest = &s[label.len()..];
            if let Some(val) = rest
                .strip_prefix(':')
                .or_else(|| rest.strip_prefix('：'))
                .or_else(|| rest.strip_prefix('='))
            {
                let val = val.trim();
                if !val.is_empty() {
                    return Some(val.to_string());
                }
                return None;
            }
        }
    }
    // 仅剥离紧贴在字段开头的前导冒号（例如 `email :Pass(2026)`），绝不触碰末尾字符
    let cleaned = s.trim_start_matches([':', '：']);
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned.to_string())
    }
}

fn parse_freeform_line(line_number: usize, line: &str) -> ImportPreviewRow {
    let masked = mask_raw_line(line);
    let (cleaned_line, inline_proxy) = extract_inline_proxy_from_line(line);

    // 优先识别标准冒号 `:` 分隔单段/多段卡密格式
    if let Some(colon_segs) = try_split_colon_delimited_segments(&cleaned_line) {
        let seg_refs: Vec<&str> = colon_segs.iter().map(String::as_str).collect();
        return parse_structured_segments(line_number, masked, &seg_refs, inline_proxy);
    }

    let Some(m) = patterns().email_search.find(&cleaned_line) else {
        return error_row(line_number, masked, "未识别到有效的邮箱地址");
    };
    let email = m.as_str().to_lowercase();
    let mut warnings = Vec::new();

    let remainder = &cleaned_line[m.end()..];
    let tokens: Vec<String> = patterns()
        .token_split
        .split(remainder)
        .filter_map(clean_freeform_token)
        .filter(|t| {
            !patterns()
                .proxy_search
                .find(t)
                .map(|pm| pm.as_str().len() == t.len())
                .unwrap_or(false)
                && looks_like_inline_proxy_token(t).is_none()
        })
        .collect();

    if tokens.is_empty() {
        return error_row(line_number, masked, "邮箱附近未找到密码或授权码");
    }

    // 检查是否包含 OAuth Client ID
    if let Some((cid_idx, cid, oauth_prov)) = tokens.iter().enumerate().find_map(|(i, t)| {
        let p = oauth_provider_for_client_id(t);
        if p.is_empty() {
            None
        } else {
            Some((i, t.clone(), p))
        }
    }) {
        let best_rt = tokens
            .iter()
            .enumerate()
            .filter(|(i, v)| {
                *i != cid_idx
                    && strip_2fa_prefix(v).is_none()
                    && !(patterns().email_exact.is_match(v) && !v.eq_ignore_ascii_case(&email))
            })
            .max_by_key(|(i, v)| {
                let token_like = looks_like_oauth_refresh_token(v) as i32;
                let adj = (*i == cid_idx + 1) as i32;
                (token_like, adj, v.len())
            });
        let Some((rt_idx, rt)) = best_rt else {
            return error_row(line_number, masked, "OAuth 行缺少 Refresh Token");
        };
        let mut acc = build_base_account(&email);
        for (i, tok) in tokens.iter().enumerate() {
            if i == cid_idx || i == rt_idx {
                continue;
            }
            if patterns().email_exact.is_match(tok) && !tok.eq_ignore_ascii_case(&email) {
                append_account_note(&mut acc.note, &format!("辅助邮箱:{tok}"));
            } else if acc.totp_secret.is_empty()
                && (strip_2fa_prefix(tok).is_some()
                    || (i > cid_idx && i > rt_idx && looks_like_totp_secret(tok)))
            {
                acc.totp_secret = normalize_totp_secret(tok);
            } else if acc.secret.is_empty() {
                acc.secret = tok.clone();
            }
        }
        acc.has_totp = !acc.totp_secret.is_empty();
        acc.client_id = cid;
        acc.refresh_token = rt.clone();
        acc.oauth_provider = oauth_prov.to_string();
        acc.has_oauth = true;
        if oauth_prov == "google" {
            acc.provider = "gmail".to_string();
            acc.protocol = ProtocolType::Imap;
            acc.host = "imap.gmail.com".to_string();
            acc.port = 993;
            acc.smtp_host = "smtp.gmail.com".to_string();
            acc.smtp_port = 465;
        } else {
            acc.provider = "outlook".to_string();
            acc.protocol = ProtocolType::Graph;
            acc.host = "outlook.office365.com".to_string();
            acc.port = 993;
            acc.security = SecurityMode::Ssl;
            acc.smtp_host = "smtp.office365.com".to_string();
            acc.smtp_port = 587;
            acc.smtp_security = SecurityMode::Starttls;
        }
        let auth_label = auth_label_for(&acc);
        return ImportPreviewRow {
            line_number,
            account: Some(acc),
            inline_proxy,
            confidence: "medium".to_string(),
            warnings,
            error: None,
            raw_masked: masked,
            auth_label,
        };
    }

    // Gmail 4x4 应用专用密码自动拼接（如 abcd efgh ijkl mnop）
    let (secret, consumed_idx) = if tokens.len() >= 4
        && tokens[..4]
            .iter()
            .all(|t| t.len() == 4 && t.chars().all(|c| c.is_ascii_alphanumeric()))
    {
        (tokens[..4].concat(), 4usize)
    } else {
        (tokens[0].clone(), 1usize)
    };

    let mut acc = build_base_account(&email);
    acc.secret = secret;
    for extra in tokens.iter().skip(consumed_idx) {
        if patterns().email_exact.is_match(extra) && !extra.eq_ignore_ascii_case(&email) {
            append_account_note(&mut acc.note, &format!("辅助邮箱:{extra}"));
        } else if acc.totp_secret.is_empty()
            && (strip_2fa_prefix(extra).is_some() || looks_like_totp_secret(extra))
        {
            acc.totp_secret = normalize_totp_secret(extra);
            acc.has_totp = !acc.totp_secret.is_empty();
        }
    }
    let confidence = if let Some(p) = lookup_provider_by_email(&email) {
        acc.provider = p.key.to_string();
        acc.host = p.imap_host.to_string();
        acc.port = p.imap_port;
        acc.security = p.imap_security;
        acc.smtp_host = p.smtp_host.to_string();
        acc.smtp_port = p.smtp_port;
        acc.smtp_security = p.smtp_security;
        warnings.push("自由文本启发式识别，请确认提取的授权码正确".to_string());
        "medium"
    } else {
        let domain = email.rsplit_once('@').map(|(_, d)| d).unwrap_or("");
        acc.provider = "custom".to_string();
        acc.host = format!("imap.{domain}");
        acc.port = 993;
        acc.security = SecurityMode::Ssl;
        warnings.push("自定义域名使用自动发现候选配置，连接前请执行探测".to_string());
        "low"
    };
    let auth_label = auth_label_for(&acc);
    ImportPreviewRow {
        line_number,
        account: Some(acc),
        inline_proxy,
        confidence: confidence.to_string(),
        warnings,
        error: None,
        raw_masked: masked,
        auth_label,
    }
}

fn error_row(line_number: usize, raw_masked: String, msg: &str) -> ImportPreviewRow {
    ImportPreviewRow {
        line_number,
        account: None,
        inline_proxy: None,
        confidence: "low".to_string(),
        warnings: Vec::new(),
        error: Some(msg.to_string()),
        raw_masked,
        auth_label: String::new(),
    }
}

fn normalize_key(k: &str) -> String {
    k.trim()
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '_' | '.' | '/' | '\\' | '-'))
        .collect()
}

fn canonical_field(raw_key: &str) -> Option<&'static str> {
    match normalize_key(raw_key).as_str() {
        "email" | "emailaddress" | "mail" | "account" | "账号" | "邮箱" | "邮箱账号" | "邮箱地址" => {
            Some("email")
        }
        "username" | "用户名" | "登录名" => Some("username"),
        "password" | "passwd" | "pwd" | "secret" | "authcode" | "authorizationcode"
        | "apppassword" | "密码" | "授权码" | "应用专用密码" | "应用密码" | "客户端密码" => {
            Some("password")
        }
        "host" | "server" | "imapserver" | "imaphost" | "收件服务器" | "imap服务器" | "服务器" => {
            Some("host")
        }
        "pophost" | "popserver" | "pop3host" | "pop3server" | "pop服务器" | "pop3服务器" => {
            Some("pop_host")
        }
        "port" | "imapport" | "popport" | "pop3port" | "端口" => Some("port"),
        "protocol" | "协议" | "收件协议" => Some("protocol"),
        "security" | "encryption" | "连接加密" | "加密" | "加密方式" => Some("security"),
        "refreshtoken" | "刷新令牌" | "rt" => Some("refresh_token"),
        "clientid" | "客户端id" | "应用id" => Some("client_id"),
        "oauthprovider" | "oauth提供商" | "oauth类型" => Some("oauth_provider"),
        "tenant" | "租户" => Some("tenant"),
        "smtphost" | "smtpserver" | "smtp服务器" | "发件服务器" => Some("smtp_host"),
        "smtpport" | "smtp端口" | "发件端口" => Some("smtp_port"),
        "smtpsecurity" | "smtp加密" | "发件加密" => Some("smtp_security"),
        "totp" | "totpsecret" | "2fa" | "2fa密钥" => Some("totp_secret"),
        "provider" | "mailboxtype" | "emailtype" | "邮箱类型" | "服务商" | "邮箱服务商" => {
            Some("provider")
        }
        "note" | "notes" | "remark" | "memo" | "备注" | "说明" | "用途" => Some("note"),
        "proxy" | "proxyip" | "proxyurl" | "代理" | "代理ip" | "专属代理" => Some("proxy"),
        _ => None,
    }
}

fn parse_record_map(line_number: usize, map: &HashMap<String, String>) -> ImportPreviewRow {
    let email = map.get("email").map(|s| s.trim().to_lowercase()).unwrap_or_default();
    let masked = mask_raw_line(&email);
    if !patterns().email_exact.is_match(&email) {
        return error_row(line_number, masked, "缺少有效邮箱地址字段");
    }

    let mut acc = build_base_account(&email);
    if let Some(u) = map.get("username").filter(|s| !s.trim().is_empty()) {
        acc.username = u.trim().to_string();
    }
    if let Some(pw) = map.get("password") {
        acc.secret = pw.trim().to_string();
    }
    if let Some(rt) = map.get("refresh_token") {
        acc.refresh_token = rt.trim().to_string();
    }
    if let Some(cid) = map.get("client_id") {
        acc.client_id = cid.trim().to_string();
    }
    if let Some(t) = map.get("tenant").filter(|s| !s.trim().is_empty()) {
        acc.tenant = t.trim().to_string();
    }
    if let Some(totp) = map.get("totp_secret") {
        acc.totp_secret = normalize_totp_secret(totp);
        acc.has_totp = !acc.totp_secret.is_empty();
    }
    if let Some(note_val) = map.get("note").filter(|s| !s.trim().is_empty()) {
        acc.note = note_val.trim().chars().take(240).collect();
    }

    let hint_preset = map
        .get("provider")
        .and_then(|h| lookup_provider_by_hint(h))
        .or_else(|| lookup_provider_by_email(&email));

    let oauth_prov = map
        .get("oauth_provider")
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| oauth_provider_for_client_id(&acc.client_id).to_string());
    acc.oauth_provider = oauth_prov.clone();
    acc.has_oauth = !acc.refresh_token.is_empty() && !acc.client_id.is_empty();

    let raw_proto = map.get("protocol").map(|s| s.trim().to_lowercase()).unwrap_or_default();
    let pop_host = map.get("pop_host").map(|s| s.trim()).unwrap_or("");
    let raw_host = map.get("host").map(|s| s.trim()).unwrap_or("");
    let raw_port: u16 = map
        .get("port")
        .and_then(|s| s.trim().parse::<u16>().ok())
        .unwrap_or(0);

    if raw_proto == "graph"
        || (raw_proto.is_empty() && acc.has_oauth && oauth_prov == "microsoft" && raw_host.is_empty())
    {
        acc.protocol = ProtocolType::Graph;
        acc.provider = "outlook".to_string();
        acc.host = "outlook.office365.com".to_string();
        acc.port = 993;
        acc.security = SecurityMode::Ssl;
        acc.smtp_host = "smtp.office365.com".to_string();
        acc.smtp_port = 587;
        acc.smtp_security = SecurityMode::Starttls;
    } else {
        let is_pop = raw_proto.starts_with("pop")
            || (!pop_host.is_empty() && raw_host.is_empty())
            || raw_host.to_ascii_lowercase().starts_with("pop.")
            || raw_host.to_ascii_lowercase().starts_with("pop3.")
            || matches!(raw_port, 110 | 995);
        acc.protocol = if is_pop {
            ProtocolType::Pop3
        } else {
            ProtocolType::Imap
        };

        if let Some(preset) = hint_preset {
            acc.provider = preset.key.to_string();
            let (def_host, def_port, def_sec) = default_server_for_protocol(preset, acc.protocol);
            acc.host = if !raw_host.is_empty() {
                raw_host.to_lowercase()
            } else if !pop_host.is_empty() && is_pop {
                pop_host.to_lowercase()
            } else {
                def_host.to_string()
            };
            acc.port = if raw_port > 0 { raw_port } else { def_port };
            acc.security = map
                .get("security")
                .filter(|s| !s.trim().is_empty())
                .map(|s| SecurityMode::from_str_with_port(s, acc.port))
                .unwrap_or(def_sec);
            acc.smtp_host = preset.smtp_host.to_string();
            acc.smtp_port = preset.smtp_port;
            acc.smtp_security = preset.smtp_security;
            if preset.key == "gmail" && !acc.secret.is_empty() {
                acc.secret = acc.secret.chars().filter(|c| !c.is_whitespace()).collect();
            }
        } else {
            let domain = email.rsplit_once('@').map(|(_, d)| d).unwrap_or("");
            acc.provider = "custom".to_string();
            acc.host = if !raw_host.is_empty() {
                raw_host.to_lowercase()
            } else if !pop_host.is_empty() && is_pop {
                pop_host.to_lowercase()
            } else if is_pop {
                format!("pop.{domain}")
            } else {
                format!("imap.{domain}")
            };
            acc.port = if raw_port > 0 {
                raw_port
            } else if is_pop {
                995
            } else {
                993
            };
            acc.security = SecurityMode::from_str_with_port(
                map.get("security").map(|s| s.as_str()).unwrap_or(""),
                acc.port,
            );
        }
    }

    if let Some(sh) = map.get("smtp_host").filter(|s| !s.trim().is_empty()) {
        acc.smtp_host = sh.trim().to_lowercase();
    }
    if let Some(sp) = map
        .get("smtp_port")
        .and_then(|s| s.trim().parse::<u16>().ok())
        .filter(|&p| p > 0)
    {
        acc.smtp_port = sp;
    }
    if let Some(ss) = map.get("smtp_security").filter(|s| !s.trim().is_empty()) {
        acc.smtp_security = SecurityMode::from_str_with_port(ss, acc.smtp_port);
    }

    if !acc.has_oauth && acc.secret.is_empty() {
        return error_row(line_number, masked, "记录缺少密码/授权码或 OAuth 令牌");
    }
    if let Err(e) = acc.validate() {
        return error_row(line_number, masked, &e);
    }
    let inline_proxy = map
        .get("proxy")
        .and_then(|p| looks_like_inline_proxy_token(p));
    let auth_label = auth_label_for(&acc);
    ImportPreviewRow {
        line_number,
        account: Some(acc),
        inline_proxy,
        confidence: "high".to_string(),
        warnings: Vec::new(),
        error: None,
        raw_masked: masked,
        auth_label,
    }
}

fn decode_file_bytes(bytes: &[u8]) -> Result<String, String> {
    let stripped = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Ok(utf8) = std::str::from_utf8(stripped) {
        return Ok(utf8.to_string());
    }
    let (cow, _, had_errors) = GB18030.decode(stripped);
    if !had_errors {
        return Ok(cow.into_owned());
    }
    Err("文件编码不受支持，请使用 UTF-8 或 GB18030".to_string())
}

pub fn import_accounts_file(path: &Path) -> Result<Vec<ImportPreviewRow>, String> {
    let meta = fs::metadata(path).map_err(|e| format!("无法读取文件: {e}"))?;
    if meta.len() > MAX_FILE_SIZE {
        return Err("导入文件大小不能超过 20 MB".to_string());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let raw = fs::read(path).map_err(|e| format!("读取文件失败: {e}"))?;
    let text = decode_file_bytes(&raw)?;

    match ext.as_str() {
        "txt" => parse_import_text(&text),
        "json" => parse_json_import(&text),
        "csv" => parse_csv_import(&text),
        _ => Err("仅支持导入 .txt、.csv 或 .json 文件".to_string()),
    }
}

fn parse_json_import(text: &str) -> Result<Vec<ImportPreviewRow>, String> {
    let val: Value = serde_json::from_str(text).map_err(|e| format!("JSON 格式无效: {e}"))?;
    let arr = if let Some(a) = val.as_array() {
        a
    } else if let Some(a) = val.get("accounts").and_then(|v| v.as_array()) {
        a
    } else {
        return Err("JSON 顶层必须是账号数组或包含 accounts 数组的对象".to_string());
    };
    if arr.len() > MAX_LINES {
        return Err(format!("单次导入最多支持 {MAX_LINES} 条记录"));
    }
    let mut rows = Vec::new();
    for (idx, item) in arr.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            rows.push(error_row(idx + 1, "<非对象 JSON 项>".into(), "记录不是 JSON 对象"));
            continue;
        };
        let mut map = HashMap::new();
        for (k, v) in obj {
            if let Some(canon) = canonical_field(k) {
                let s = match v {
                    Value::String(st) => st.clone(),
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => b.to_string(),
                    _ => String::new(),
                };
                if !s.is_empty() {
                    map.insert(canon.to_string(), s);
                }
            }
        }
        rows.push(parse_record_map(idx + 1, &map));
    }
    Ok(rows)
}

fn sniff_csv_delimiter(sample: &str) -> u8 {
    let first_line = sample.lines().next().unwrap_or("");
    let candidates = [b',', b';', b'\t', b'|'];
    candidates
        .into_iter()
        .max_by_key(|&d| first_line.as_bytes().iter().filter(|&&b| b == d).count())
        .filter(|&d| first_line.as_bytes().contains(&d))
        .unwrap_or(b',')
}

fn parse_csv_import(text: &str) -> Result<Vec<ImportPreviewRow>, String> {
    let sample: String = text.chars().take(8192).collect();
    let delim = sniff_csv_delimiter(&sample);
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delim)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());

    let mut all_records = Vec::new();
    for rec in reader.records() {
        let r = rec.map_err(|e| format!("CSV 解析失败: {e}"))?;
        if r.iter().all(|f| f.trim().is_empty()) {
            continue;
        }
        all_records.push(r);
        if all_records.len() > MAX_LINES + 1 {
            return Err(format!("单次导入最多支持 {MAX_LINES} 行"));
        }
    }
    if all_records.is_empty() {
        return Ok(Vec::new());
    }

    let first = &all_records[0];
    let has_header = first
        .iter()
        .any(|col| canonical_field(col) == Some("email"));

    if has_header {
        let headers: Vec<Option<&'static str>> =
            first.iter().map(|c| canonical_field(c)).collect();
        let mut out = Vec::new();
        for (idx, rec) in all_records.iter().skip(1).enumerate() {
            let mut map = HashMap::new();
            for (col_idx, val) in rec.iter().enumerate() {
                if let Some(Some(canon)) = headers.get(col_idx) {
                    if !val.trim().is_empty() {
                        map.insert((*canon).to_string(), val.trim().to_string());
                    }
                }
            }
            out.push(parse_record_map(idx + 2, &map));
        }
        Ok(out)
    } else {
        let joined = all_records
            .iter()
            .map(|r| {
                r.iter()
                    .map(|c| c.trim())
                    .filter(|c| !c.is_empty())
                    .collect::<Vec<_>>()
                    .join("----")
            })
            .collect::<Vec<_>>()
            .join("\n");
        parse_import_text(&joined)
    }
}
