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

    let email = parts[0].to_lowercase();
    let mut warnings = Vec::new();

    // 1. 显式服务器与端口：email----secret----host----port[----totp]
    if parts.len() >= 4 && !parts[3].is_empty() && parts[3].chars().all(|c| c.is_ascii_digit()) {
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
            acc.totp_secret = normalize_totp_secret(parts[4]);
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
            .filter(|(i, v)| *i != client_idx && !v.is_empty() && strip_2fa_prefix(v).is_none())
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
        // 智能区分 OAuth 行中附带的邮箱登录密码与 TOTP 2FA 密钥（同时兼容 2FA: 前缀导出格式及历史裸 Base32 四段/五段格式）
        let remaining: Vec<(usize, &str)> = parts
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(i, v)| *i != client_idx && *i != rt_idx && !v.is_empty())
            .map(|(i, &v)| (i, v))
            .collect();

        if let Some((totp_pos, &(_, totp_raw))) = remaining
            .iter()
            .enumerate()
            .find(|(_, (_, v))| strip_2fa_prefix(v).is_some())
        {
            acc.totp_secret = normalize_totp_secret(totp_raw);
            if let Some((_, pw)) = remaining
                .iter()
                .enumerate()
                .find(|(pos, _)| *pos != totp_pos)
                .map(|(_, pair)| *pair)
            {
                acc.secret = pw.to_string();
            }
        } else if remaining.len() >= 2 {
            // 五段式历史导出或号商格式：email----pwd----cid----rt----totp
            if let Some((totp_pos, &(_, totp_raw))) = remaining
                .iter()
                .enumerate()
                .rev()
                .find(|(_, (idx, v))| {
                    (*idx > client_idx && *idx > rt_idx) || looks_like_totp_secret(v)
                })
            {
                acc.totp_secret = normalize_totp_secret(totp_raw);
                if let Some((_, pw)) = remaining
                    .iter()
                    .enumerate()
                    .find(|(pos, _)| *pos != totp_pos)
                    .map(|(_, pair)| *pair)
                {
                    acc.secret = pw.to_string();
                }
            } else {
                acc.secret = remaining[0].1.to_string();
                acc.totp_secret = normalize_totp_secret(remaining[1].1);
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
    if parts.len() >= 4 && preset.map(|p| p.key == "outlook").unwrap_or(false) {
        return error_row(
            line_number,
            masked,
            "疑似 Outlook OAuth 行，但未找到有效的 UUID Client ID",
        );
    }

    if parts.len() < 2 || parts[1].is_empty() && (parts.len() < 3 || parts[2].is_empty()) {
        return error_row(line_number, masked, "缺少密码或授权码字段");
    }

    if let Some(p) = preset {
        let mut explicit_totp = String::new();
        let (mut secret, confidence) = if parts.len() >= 3 && !parts[2].is_empty() {
            if strip_2fa_prefix(parts[2]).is_some() {
                explicit_totp = normalize_totp_secret(parts[2]);
                (parts[1].to_string(), "high")
            } else {
                warnings.push("已按邮箱服务商使用授权码/应用专用密码字段".to_string());
                (parts[2].to_string(), "medium")
            }
        } else {
            (parts[1].to_string(), "high")
        };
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
        if !explicit_totp.is_empty() {
            acc.totp_secret = explicit_totp;
            acc.has_totp = true;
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
        let has_2fa_col = parts.len() == 3 && strip_2fa_prefix(parts[2]).is_some();
        if parts.len() != 2 && !has_2fa_col {
            return error_row(line_number, masked, "自定义域名邮箱需要提供 IMAP 服务器和端口");
        }
        let domain = email.rsplit_once('@').map(|(_, d)| d).unwrap_or("");
        warnings.push("自定义域名使用自动发现候选配置，连接前请执行探测".to_string());
        let mut acc = build_base_account(&email);
        acc.provider = "custom".to_string();
        acc.host = format!("imap.{domain}");
        acc.port = 993;
        acc.security = SecurityMode::Ssl;
        acc.secret = parts[1].to_string();
        if has_2fa_col {
            acc.totp_secret = normalize_totp_secret(parts[2]);
            acc.has_totp = !acc.totp_secret.is_empty();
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

fn parse_freeform_line(line_number: usize, line: &str) -> ImportPreviewRow {
    let masked = mask_raw_line(line);
    let Some(m) = patterns().email_search.find(line) else {
        return error_row(line_number, masked, "未识别到有效的邮箱地址");
    };
    let email = m.as_str().to_lowercase();
    let mut warnings = Vec::new();
    let inline_proxy = patterns()
        .proxy_search
        .find(line)
        .and_then(|pm| looks_like_inline_proxy_token(pm.as_str()));

    let remainder = &line[m.end()..];
    let trim_chars: &[char] = &[':', '=', '(', ')', '[', ']', '{', '}', '<', '>', '\'', '"'];
    let tokens: Vec<String> = patterns()
        .token_split
        .split(remainder)
        .map(|t| t.trim_matches(trim_chars))
        .filter(|t| !t.is_empty())
        .filter(|t| {
            !patterns()
                .proxy_search
                .find(t)
                .map(|pm| pm.as_str().len() == t.len())
                .unwrap_or(false)
        })
        .map(ToString::to_string)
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
        let Some(rt) = tokens
            .iter()
            .enumerate()
            .find(|(i, _)| *i != cid_idx)
            .map(|(_, t)| t.clone())
        else {
            return error_row(line_number, masked, "OAuth 行缺少 Refresh Token");
        };
        let mut acc = build_base_account(&email);
        acc.client_id = cid;
        acc.refresh_token = rt;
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
    let secret = if tokens.len() >= 4
        && tokens[..4]
            .iter()
            .all(|t| t.len() == 4 && t.chars().all(|c| c.is_ascii_alphanumeric()))
    {
        tokens[..4].concat()
    } else {
        tokens[0].clone()
    };

    let mut acc = build_base_account(&email);
    acc.secret = secret;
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
