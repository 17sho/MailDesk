use crate::config::{AppLogger, AppPaths};
use crate::db::Database;
use crate::domain::{
    AccountStatus, EmailAccount, EnterpriseSettings, ParsedMailMessage, ProtocolType, ProxyConfig,
    SecurityMode,
};
use crate::enterprise::{
    resolve_verified_outbound_addrs, run_automation_for_messages, save_eml_atomic,
};
use crate::mail_parser::{
    extract_action_links, extract_matches, html_to_text, parse_raw_email,
    prepare_email_web_document,
};
use crate::net_proxy::build_http_client_pinned;
use crate::plugins;
use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use base64::Engine;
use chrono::{NaiveDateTime, TimeZone, Utc};
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use url::Url;
use uuid::Uuid;

pub const CF_TEMP_MAIL_SETTING_KEY: &str = "cf_temp_mail_suite_v1";
pub const CF_TEMP_MAIL_GROUP_NAME: &str = "Cloudflare 临时邮";
pub const CF_TEMP_MAIL_OAUTH_PROVIDER: &str = "cf_temp_mail";
pub const CF_MAILS_PAGE_LIMIT: usize = 30;
pub const CF_MAILS_MAX_PAGES: usize = 10;
pub const CF_BATCH_SYNC_CONCURRENCY: usize = 5;
pub const CF_MAIL_TRANSPORT_PREFIX: &str = "cf-mail-";

static CF_STATE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn cf_state_lock() -> &'static Mutex<()> {
    CF_STATE_LOCK.get_or_init(|| Mutex::new(()))
}

fn default_true() -> bool {
    true
}

// ======================== 前端交互与持久化数据结构 ========================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfTempMailConfigView {
    pub worker_url: String,
    pub default_domain: String,
    pub available_domains: Vec<String>,
    pub has_site_password: bool,
    pub has_admin_password: bool,
    pub enable_prefix: bool,
    pub default_prefix: String,
    pub proxy_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfTempMailAddressView {
    pub id: String,
    pub email: String,
    pub domain: String,
    pub note: String,
    pub created_at: String,
    pub maildesk_account_id: Option<i64>,
    pub mail_count: usize,
    pub unread_count: usize,
    pub latest_code: String,
    pub latest_subject: String,
    pub latest_received_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfTempMailWorkspaceSnapshot {
    pub config: CfTempMailConfigView,
    pub addresses: Vec<CfTempMailAddressView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfTempMailBatchCreateOutcome {
    pub created_count: usize,
    pub failed_count: usize,
    pub created_emails: Vec<String>,
    pub errors: Vec<String>,
    pub snapshot: CfTempMailWorkspaceSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedCfTempMailConfig {
    #[serde(default)]
    worker_url: String,
    #[serde(default)]
    default_domain: String,
    #[serde(default)]
    available_domains: Vec<String>,
    #[serde(default)]
    encrypted_site_password: String,
    #[serde(default)]
    encrypted_admin_password: String,
    #[serde(default = "default_true")]
    enable_prefix: bool,
    #[serde(default)]
    default_prefix: String,
    #[serde(default)]
    proxy_id: Option<i64>,
}

impl Default for PersistedCfTempMailConfig {
    fn default() -> Self {
        Self {
            worker_url: String::new(),
            default_domain: String::new(),
            available_domains: Vec::new(),
            encrypted_site_password: String::new(),
            encrypted_admin_password: String::new(),
            enable_prefix: true,
            default_prefix: String::new(),
            proxy_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedCfTempMailAddress {
    id: String,
    email: String,
    domain: String,
    encrypted_jwt: String,
    #[serde(default)]
    note: String,
    created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedCfTempMailState {
    #[serde(default)]
    config: PersistedCfTempMailConfig,
    #[serde(default)]
    addresses: Vec<PersistedCfTempMailAddress>,
    #[serde(default)]
    suppressed_desk_emails: HashSet<String>,
}

// ======================== `.mdbak` 跨设备可移植明文归档结构 ========================

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PortableCfTempMailConfig {
    #[serde(default)]
    worker_url: String,
    #[serde(default)]
    default_domain: String,
    #[serde(default)]
    available_domains: Vec<String>,
    #[serde(default)]
    site_password: String,
    #[serde(default)]
    admin_password: String,
    #[serde(default = "default_true")]
    enable_prefix: bool,
    #[serde(default)]
    default_prefix: String,
    #[serde(default)]
    proxy_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PortableCfTempMailAddress {
    id: String,
    email: String,
    domain: String,
    jwt: String,
    #[serde(default)]
    note: String,
    created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PortableCfTempMailState {
    #[serde(default)]
    config: PortableCfTempMailConfig,
    #[serde(default)]
    addresses: Vec<PortableCfTempMailAddress>,
    #[serde(default)]
    suppressed_desk_emails: HashSet<String>,
}

// ======================== 基础判别与持久化辅助 ========================

pub fn is_cf_temp_mail_account(acc: &EmailAccount) -> bool {
    acc.oauth_provider
        .trim()
        .eq_ignore_ascii_case(CF_TEMP_MAIL_OAUTH_PROVIDER)
}

fn load_cf_state(db: &Database) -> PersistedCfTempMailState {
    db.get_setting::<PersistedCfTempMailState>(CF_TEMP_MAIL_SETTING_KEY)
        .ok()
        .flatten()
        .unwrap_or_default()
}

fn save_cf_state(db: &Database, state: &PersistedCfTempMailState) -> Result<(), String> {
    db.set_setting(CF_TEMP_MAIL_SETTING_KEY, state)
}

fn decrypt_optional_secret(db: &Database, token: &str) -> String {
    if token.trim().is_empty() {
        String::new()
    } else {
        db.cipher().decrypt_text(token).unwrap_or_default()
    }
}

fn normalize_domain_name(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('@')
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

fn is_valid_domain_name(domain: &str) -> bool {
    !domain.is_empty()
        && domain.contains('.')
        && domain.len() <= 253
        && !domain.starts_with('.')
        && !domain.starts_with('-')
        && !domain.ends_with('-')
        && domain
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
}

/// 规范化并校验 Cloudflare Worker 地址格式（剥离尾部斜杠与路径噪声，禁止嵌入账密或非 HTTP(S) 协议）
pub fn normalize_and_validate_worker_url(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let parsed =
        Url::parse(&with_scheme).map_err(|_| "Worker 地址格式无效，请输入完整的 https:// 域名地址".to_string())?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err("Worker 地址仅支持 https:// 或 http:// 协议".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("安全策略禁止在 Worker URL 中内嵌用户名或密码".to_string());
    }
    let Some(host) = parsed.host_str() else {
        return Err("Worker 地址缺少有效的主机域名".to_string());
    };
    if host.trim().is_empty() {
        return Err("Worker 地址主机名不能为空".to_string());
    }
    let mut clean = parsed.clone();
    clean.set_query(None);
    clean.set_fragment(None);
    let mut s = clean.as_str().trim_end_matches('/').to_string();
    // 若用户误把网页路由如 `/api/mails` 或 `/open_api/settings` 粘进框内，自动裁剪至根基础路径
    for suffix in [
        "/open_api/settings",
        "/api/new_address",
        "/admin/new_address",
        "/api/mails",
    ] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.trim_end_matches('/').to_string();
        }
    }
    Ok(s)
}

fn worker_host_from_url(worker_url: &str) -> String {
    Url::parse(worker_url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "cloudflare-worker.temp".to_string())
}

fn resolve_effective_cf_proxy(
    db: &Database,
    cfg_proxy_id: Option<i64>,
    override_proxy: Option<&ProxyConfig>,
) -> Result<Option<ProxyConfig>, String> {
    if let Some(px) = override_proxy {
        return Ok(Some(px.clone()));
    }
    if let Some(pid) = cfg_proxy_id {
        let p = db
            .get_proxy(pid)?
            .ok_or_else(|| "Cloudflare 临时邮绑定的代理节点不存在，已阻断直连以保护本机 IP".to_string())?;
        if !p.enabled {
            return Err(format!(
                "Cloudflare 临时邮绑定的代理 {} ({}:{}) 当前已禁用，请先启用或切换代理",
                p.name, p.host, p.port
            ));
        }
        return Ok(Some(p));
    }
    let ent = db.load_enterprise_settings();
    if ent.proxy_fetch_enabled {
        let list = db.list_proxies().unwrap_or_default();
        let chosen = list
            .iter()
            .find(|p| p.enabled && p.is_default)
            .cloned()
            .or_else(|| list.into_iter().find(|p| p.enabled));
        return Ok(chosen);
    }
    Ok(None)
}

/// 构建带 SSRF 公网安全校验（防回环/内网探测与 DNS Rebinding）及可选代理的 HTTP 客户端
pub fn build_verified_cf_http_client(
    worker_url: &str,
    proxy: Option<&ProxyConfig>,
    timeout_secs: u64,
) -> Result<(reqwest::Client, String), String> {
    let clean_url = normalize_and_validate_worker_url(worker_url)?;
    if clean_url.is_empty() {
        return Err("请先配置 Cloudflare 临时邮箱 Worker 地址".to_string());
    }
    let parsed = Url::parse(&clean_url).map_err(|e| format!("解析 Worker 地址失败: {e}"))?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "Worker 地址缺少有效主机名".to_string())?
        .to_string();
    let port = parsed.port_or_known_default().unwrap_or(443);
    let via_proxy = proxy.is_some() || crate::net_proxy::current_upstream_proxy().is_some();
    let pinned_addrs = resolve_verified_outbound_addrs(&host, port, via_proxy)?;
    let pinned_opt = if via_proxy || pinned_addrs.is_empty() {
        None
    } else {
        Some((host.as_str(), pinned_addrs.as_slice()))
    };
    let client = build_http_client_pinned(proxy, timeout_secs, pinned_opt)?;
    Ok((client, clean_url))
}

// ======================== JWT 解码与批量凭证文本解析 ========================

fn decode_jwt_b64_segment(seg: &str) -> Result<Vec<u8>, String> {
    let clean = seg.trim().trim_end_matches('=');
    URL_SAFE_NO_PAD
        .decode(clean)
        .or_else(|_| STANDARD_NO_PAD.decode(clean))
        .map_err(|_| "JWT Base64Payload 段解码失败".to_string())
}

/// 从 `cloudflare_temp_email` 签发的 Address JWT 中免手填自动提取绑定邮箱地址 (`payload.address`)
pub fn extract_address_from_cf_jwt(raw_jwt: &str) -> Result<String, String> {
    let token = raw_jwt
        .trim()
        .strip_prefix("Bearer ")
        .or_else(|| raw_jwt.trim().strip_prefix("bearer "))
        .unwrap_or(raw_jwt.trim())
        .trim_matches(|c: char| c == '"' || c == '\'');
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 || parts[0].is_empty() || parts[1].is_empty() || parts[2].is_empty() {
        return Err("不是有效的三段式 JWT 令牌格式 (header.payload.signature)".to_string());
    }
    if token.chars().any(|c| c.is_whitespace()) {
        return Err("JWT 令牌包含空白字符".to_string());
    }
    let payload_bytes = decode_jwt_b64_segment(parts[1])?;
    let payload: Value = serde_json::from_slice(&payload_bytes)
        .map_err(|_| "JWT Payload 不是有效的 JSON 对象".to_string())?;
    let addr = payload
        .get("address")
        .or_else(|| payload.get("email"))
        .or_else(|| payload.get("sub"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();
    let Some((local, domain)) = addr.split_once('@') else {
        return Err("JWT Payload 中未包含有效的 `address` 邮箱字段".to_string());
    };
    if local.is_empty() || !is_valid_domain_name(domain) {
        return Err(format!("JWT Payload 中的邮箱地址格式无效: {addr}"));
    }
    Ok(addr)
}

fn looks_like_jwt_token(s: &str) -> bool {
    let t = s
        .trim()
        .strip_prefix("Bearer ")
        .or_else(|| s.trim().strip_prefix("bearer "))
        .unwrap_or(s.trim())
        .trim_matches(|c: char| c == '"' || c == '\'');
    let mut dots = 0usize;
    for ch in t.chars() {
        if ch == '.' {
            dots += 1;
        } else if !(ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '+' | '/' | '=')) {
            return false;
        }
    }
    dots == 2 && t.starts_with("eyJ") && t.len() >= 36
}

fn normalize_jwt_token(s: &str) -> String {
    s.trim()
        .strip_prefix("Bearer ")
        .or_else(|| s.trim().strip_prefix("bearer "))
        .unwrap_or(s.trim())
        .trim_matches(|c: char| c == '"' || c == '\'')
        .trim()
        .to_string()
}

/// 解析用户输入的批量导入文本（支持纯 JWT 多行、`邮箱----JWT`、`邮箱----JWT----备注`、`邮箱:JWT` 或 JSON 对象/数组）
pub fn parse_cf_jwt_import_entries(
    raw_text: &str,
    default_note: &str,
) -> (Vec<(String, String, String)>, Vec<String>) {
    let trimmed_all = raw_text.trim();
    if trimmed_all.is_empty() {
        return (Vec::new(), vec!["导入内容为空".to_string()]);
    }

    let fallback_note = default_note.trim().to_string();
    let mut parsed_entries: Vec<(String, String, String)> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    // 1. 兼容直接粘贴网页端 JSON 对象或 JSON 数组：`{"address":"...","jwt":"..."}` 或 `[...]`
    if (trimmed_all.starts_with('{') && trimmed_all.ends_with('}'))
        || (trimmed_all.starts_with('[') && trimmed_all.ends_with(']'))
    {
        if let Ok(val) = serde_json::from_str::<Value>(trimmed_all) {
            let items: Vec<&Value> = match &val {
                Value::Array(arr) => arr.iter().collect(),
                 obj @ Value::Object(_) => vec![obj],
                _ => Vec::new(),
            };
            for (idx, item) in items.iter().enumerate() {
                let raw_jwt = item
                    .get("jwt")
                    .or_else(|| item.get("token"))
                    .or_else(|| item.get("credentials"))
                    .and_then(|v| v.as_str())
                    .map(normalize_jwt_token)
                    .unwrap_or_default();
                if raw_jwt.is_empty() {
                    errors.push(format!("JSON 第 {} 项缺少 `jwt` 字段", idx + 1));
                    continue;
                }
                let explicit_addr = item
                    .get("address")
                    .or_else(|| item.get("email"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_ascii_lowercase())
                    .unwrap_or_default();
                let item_note = item
                    .get("note")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| fallback_note.clone());
                let resolved_email = match extract_address_from_cf_jwt(&raw_jwt) {
                    Ok(jwt_addr) => jwt_addr,
                    Err(_) if explicit_addr.contains('@') => explicit_addr,
                    Err(e) => {
                        errors.push(format!("JSON 第 {} 项解析失败: {e}", idx + 1));
                        continue;
                    }
                };
                parsed_entries.push((resolved_email, raw_jwt, item_note));
            }
            return (parsed_entries, errors);
        }
    }

    // 2. 按行解析：`纯 JWT`、`邮箱----JWT`、`邮箱----JWT----备注`、`邮箱:JWT`、`邮箱\tJWT`、`邮箱,JWT`
    for (idx, raw_line) in trimmed_all.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let line_no = idx + 1;

        if looks_like_jwt_token(line) {
            let jwt = normalize_jwt_token(line);
            match extract_address_from_cf_jwt(&jwt) {
                Ok(email) => parsed_entries.push((email, jwt, fallback_note.clone())),
                Err(e) => errors.push(format!("第 {line_no} 行: {e}")),
            }
            continue;
        }

        let tokens: Vec<&str> = if line.contains("----") {
            line.split("----").map(str::trim).collect()
        } else if line.contains('\t') {
            line.split('\t').map(str::trim).collect()
        } else if line.contains('|') {
            line.split('|').map(str::trim).collect()
        } else if line.contains(',') {
            line.split(',').map(str::trim).collect()
        } else if line.contains(':') {
            line.splitn(3, ':').map(str::trim).collect()
        } else {
            line.split_whitespace().collect()
        };

        let mut found_jwt = String::new();
        let mut found_email = String::new();
        let mut extra_notes: Vec<&str> = Vec::new();
        for tok in tokens {
            let t = tok.trim();
            if t.is_empty() {
                continue;
            }
            if found_jwt.is_empty() && looks_like_jwt_token(t) {
                found_jwt = normalize_jwt_token(t);
            } else if found_email.is_empty() && t.contains('@') && !t.contains(' ') {
                found_email = t.trim_matches(|c: char| c == '<' || c == '>').to_ascii_lowercase();
            } else {
                extra_notes.push(t);
            }
        }

        if found_jwt.is_empty() {
            errors.push(format!("第 {line_no} 行未识别到有效的 Address JWT 令牌"));
            continue;
        }

        let resolved_email = match extract_address_from_cf_jwt(&found_jwt) {
            Ok(jwt_addr) => {
                if !found_email.is_empty() && !found_email.eq_ignore_ascii_case(&jwt_addr) {
                    errors.push(format!(
                        "第 {line_no} 行填写的邮箱 ({found_email}) 与 JWT 签名绑定的邮箱 ({jwt_addr}) 不一致"
                    ));
                    continue;
                }
                jwt_addr
            }
            Err(_) if !found_email.is_empty() => {
                let Some((local, dom)) = found_email.split_once('@') else {
                    errors.push(format!("第 {line_no} 行邮箱地址无效: {found_email}"));
                    continue;
                };
                if local.is_empty() || !is_valid_domain_name(dom) {
                    errors.push(format!("第 {line_no} 行邮箱域名格式无效: {found_email}"));
                    continue;
                }
                found_email
            }
            Err(e) => {
                errors.push(format!("第 {line_no} 行无法从 JWT 提取邮箱地址（请使用 `邮箱----JWT` 格式）: {e}"));
                continue;
            }
        };

        let row_note = if !extra_notes.is_empty() {
            extra_notes.join(" ")
        } else {
            fallback_note.clone()
        };
        parsed_entries.push((resolved_email, found_jwt, row_note));
    }

    (parsed_entries, errors)
}

// ======================== Worker 协议探测、创建与邮件解析 ========================

/// 解析 `/open_api/settings` 响应中的可用域名列表
pub fn parse_open_settings_domains(payload: &Value) -> (Vec<String>, Option<String>) {
    let mut domains = Vec::new();
    let mut seen = HashSet::new();
    for key in ["domains", "defaultDomains", "domain_list"] {
        let arr_opt = payload
            .get(key)
            .and_then(|v| v.as_array())
            .or_else(|| payload.get("data").and_then(|d| d.get(key)).and_then(|v| v.as_array()));
        if let Some(arr) = arr_opt {
            for item in arr {
                if let Some(s) = item.as_str() {
                    let norm = normalize_domain_name(s);
                    if is_valid_domain_name(&norm) && seen.insert(norm.clone()) {
                        domains.push(norm);
                    }
                }
            }
        }
    }
    let prefix = payload
        .get("prefix")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    (domains, prefix)
}

async fn probe_worker_open_settings(
    client: &reqwest::Client,
    worker_url: &str,
    site_password: &str,
) -> Result<(Vec<String>, Option<String>), String> {
    let endpoint = format!("{}/open_api/settings", worker_url.trim_end_matches('/'));
    let mut req = client.get(&endpoint).header("Accept", "application/json");
    if !site_password.trim().is_empty() {
        req = req.header("x-custom-auth", site_password.trim());
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("请求 Worker /open_api/settings 失败: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("探测 /open_api/settings 返回 HTTP {}", status.as_u16()));
    }
    let payload: Value = resp
        .json()
        .await
        .map_err(|e| format!("解析 /open_api/settings JSON 响应失败: {e}"))?;
    Ok(parse_open_settings_domains(&payload))
}

/// 解析 `/api/new_address` 或 `/admin/new_address` 返回的 `(email, jwt)`
pub fn parse_new_address_response(
    payload: &Value,
    fallback_name: &str,
    domain: &str,
) -> Result<(String, String), String> {
    let root = payload
        .get("results")
        .filter(|v| v.is_object())
        .or_else(|| payload.get("data").filter(|v| v.is_object()))
        .unwrap_or(payload);

    let jwt = root
        .get("jwt")
        .or_else(|| payload.get("jwt"))
        .and_then(|v| v.as_str())
        .map(normalize_jwt_token)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            let err_hint = payload
                .get("error")
                .or_else(|| payload.get("message"))
                .and_then(|v| v.as_str())
                .unwrap_or("响应缺少 jwt 字段");
            format!("Worker 未返回有效的 Address JWT: {err_hint}")
        })?;

    let raw_addr = root
        .get("address")
        .or_else(|| root.get("email"))
        .or_else(|| payload.get("address"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default();

    let email = if raw_addr.contains('@') {
        raw_addr
    } else if let Ok(from_jwt) = extract_address_from_cf_jwt(&jwt) {
        from_jwt
    } else if !raw_addr.is_empty() {
        format!("{raw_addr}@{}", normalize_domain_name(domain))
    } else {
        format!("{}@{}", fallback_name.trim().to_ascii_lowercase(), normalize_domain_name(domain))
    };

    if !email.contains('@') {
        return Err("创建临时邮箱响应中的地址格式异常".to_string());
    }
    Ok((email, jwt))
}

fn sanitize_local_prefix(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter_map(|c| {
            let low = c.to_ascii_lowercase();
            if low.is_ascii_lowercase() || low.is_ascii_digit() || matches!(low, '.' | '_' | '-') {
                Some(low)
            } else {
                None
            }
        })
        .take(28)
        .collect::<String>()
        .trim_matches(['.', '-', '_'])
        .to_string()
}

fn generate_random_mailbox_name(prefix: &str) -> String {
    const CHARSET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
    let mut rng = rand::thread_rng();
    let clean_p = sanitize_local_prefix(prefix);
    let rand_len = if clean_p.is_empty() { 9 } else { 6 };
    let suffix: String = (0..rand_len)
        .map(|_| {
            let idx = rng.gen_range(0..CHARSET.len());
            CHARSET[idx] as char
        })
        .collect();
    if clean_p.is_empty() {
        suffix
    } else {
        format!("{clean_p}{suffix}")
    }
}

fn normalize_cf_timestamp(raw_ts: &str) -> Option<String> {
    let t = raw_ts.trim();
    if t.is_empty() {
        return None;
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(t) {
        return Some(dt.with_timezone(&Utc).to_rfc3339());
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc2822(t) {
        return Some(dt.with_timezone(&Utc).to_rfc3339());
    }
    for fmt in [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y/%m/%d %H:%M:%S",
    ] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(t, fmt) {
            return Some(Utc.from_utc_datetime(&naive).to_rfc3339());
        }
    }
    Some(t.to_string())
}

fn extract_cf_mails_total_count(payload: &Value) -> Option<usize> {
    for candidate in [
        payload.get("count"),
        payload.get("total"),
        payload.get("data").and_then(|d| d.get("count")),
        payload.get("data").and_then(|d| d.get("total")),
    ]
    .into_iter()
    .flatten()
    {
        match candidate {
            Value::Number(n) => {
                if let Some(u) = n.as_u64() {
                    return Some(u as usize);
                }
            }
            Value::String(s) => {
                if let Ok(u) = s.trim().parse::<usize>() {
                    return Some(u);
                }
            }
            _ => {}
        }
    }
    None
}

fn parse_cf_mails_page(
    payload: &Value,
    target_email: &str,
    ent: &EnterpriseSettings,
    known_transport_ids: &mut HashSet<String>,
) -> (usize, Option<usize>, Vec<ParsedMailMessage>) {
    let reported_count = extract_cf_mails_total_count(payload);
    let results_opt = payload
        .get("results")
        .and_then(|v| v.as_array())
        .or_else(|| {
            payload
                .get("data")
                .and_then(|d| d.get("results"))
                .and_then(|v| v.as_array())
        })
        .or_else(|| payload.as_array());

    let Some(items) = results_opt else {
        return (0, reported_count, Vec::new());
    };

    let page_raw_count = items.len();
    let norm_target_email = target_email.trim().to_ascii_lowercase();
    let target_domain = norm_target_email
        .rsplit_once('@')
        .map(|(_, d)| d)
        .unwrap_or("cf-temp.local");

    let mut out = Vec::new();
    for item in items {
        let raw_id_str = match item.get("id") {
            Some(Value::Number(n)) => n.to_string(),
            Some(Value::String(s)) if !s.trim().is_empty() => s.trim().to_string(),
            _ => {
                let seed = format!(
                    "{}|{}|{}",
                    item.get("message_id").and_then(|v| v.as_str()).unwrap_or(""),
                    item.get("created_at").and_then(|v| v.as_str()).unwrap_or(""),
                    item.get("raw")
                        .or_else(|| item.get("text"))
                        .or_else(|| item.get("message"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                );
                let digest = Sha256::digest(seed.as_bytes());
                hex::encode(&digest[..10])
            }
        };
        let transport_id = format!("{CF_MAIL_TRANSPORT_PREFIX}{raw_id_str}");
        if known_transport_ids.contains(&transport_id) {
            continue;
        }
        known_transport_ids.insert(transport_id.clone());

        let source_sender = item
            .get("source")
            .or_else(|| item.get("from"))
            .or_else(|| item.get("sender"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let envelope_addr = item
            .get("address")
            .or_else(|| item.get("to"))
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| s.contains('@'))
            .unwrap_or_else(|| norm_target_email.clone());
        let created_at_iso = item
            .get("created_at")
            .or_else(|| item.get("createdAt"))
            .and_then(|v| v.as_str())
            .and_then(normalize_cf_timestamp);

        let raw_mime = item
            .get("raw")
            .and_then(|v| v.as_str())
            .unwrap_or("");

        if !raw_mime.trim().is_empty() {
            if let Ok(mut parsed) = parse_raw_email(
                raw_mime.as_bytes(),
                "INBOX",
                &ent.extract_keywords,
                &ent.extract_pattern,
                ent.save_eml,
            ) {
                parsed.transport_id = transport_id.clone();
                if parsed.provider_message_id.trim().is_empty() {
                    parsed.provider_message_id = item
                        .get("message_id")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToString::to_string)
                        .unwrap_or_else(|| format!("<{transport_id}@{target_domain}>"));
                }
                if parsed.sender.trim().is_empty() && !source_sender.is_empty() {
                    parsed.sender = source_sender.clone();
                    if parsed.sender_name.trim().is_empty() {
                        parsed.sender_name = source_sender;
                    }
                }
                parsed.catch_all_recipient = envelope_addr.clone();
                if !parsed
                    .recipients
                    .iter()
                    .any(|r| r.eq_ignore_ascii_case(&envelope_addr))
                {
                    parsed.recipients.push(envelope_addr);
                }
                if parsed.received_at.is_none() {
                    parsed.received_at = created_at_iso;
                }
                out.push(parsed);
                continue;
            }
        }

        // 兜底分支：Worker 仅返回 `text` / `message` / `html` / `subject` 字段（或非标准 MIME 片段）
        let subject = item
            .get("subject")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("(Cloudflare 临时邮件)")
            .to_string();
        let html_body = item
            .get("html")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let raw_text_field = item
            .get("text")
            .or_else(|| item.get("message"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let text_body = if !raw_text_field.trim().is_empty() {
            raw_text_field.to_string()
        } else if !html_body.trim().is_empty() {
            html_to_text(&html_body)
        } else if !raw_mime.trim().is_empty() {
            raw_mime.to_string()
        } else {
            String::new()
        };
        let web_html_body = if !html_body.trim().is_empty() {
            prepare_email_web_document(&html_body, &HashMap::new(), &HashMap::new())
        } else {
            String::new()
        };
        let combined_for_extract = format!("{subject}\n{text_body}");
        let matched_values = extract_matches(
            &combined_for_extract,
            &ent.extract_keywords,
            &ent.extract_pattern,
        )
        .unwrap_or_default();
        let action_links = extract_action_links(&subject, &text_body, &html_body);
        let provider_mid = item
            .get("message_id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("<{transport_id}@{target_domain}>"));

        out.push(ParsedMailMessage {
            provider_message_id: provider_mid,
            transport_id,
            folder: "INBOX".to_string(),
            subject,
            sender: source_sender.clone(),
            sender_name: source_sender,
            recipients: vec![envelope_addr.clone()],
            catch_all_recipient: envelope_addr,
            received_at: created_at_iso,
            text_body,
            html_body,
            web_html_body,
            matched_values,
            action_links,
            attachments: Vec::new(),
            raw_eml: if ent.save_eml && !raw_mime.is_empty() {
                raw_mime.as_bytes().to_vec()
            } else {
                Vec::new()
            },
            eml_path: String::new(),
        });
    }

    (page_raw_count, reported_count, out)
}

/// 将 `/api/mails` 返回的 JSON 负载解析为待入库的 `ParsedMailMessage` 列表（支持完整 RFC822 MIME `raw` 原生提码与无 `raw` 摘要兜底，并识别 `count` 总数字段）
pub fn parse_cf_mails_response_items(
    payload: &Value,
    target_email: &str,
    ent: &EnterpriseSettings,
    known_transport_ids: &HashSet<String>,
) -> (usize, Vec<ParsedMailMessage>) {
    let mut seen = known_transport_ids.clone();
    let (page_raw_count, reported_count, out) =
        parse_cf_mails_page(payload, target_email, ent, &mut seen);
    let cloud_count = reported_count.unwrap_or(0).max(page_raw_count);
    (cloud_count, out)
}

// ======================== 主「邮箱」工作区虚拟账号同步与无痕隐藏 ========================

fn cleanup_empty_cf_temp_mail_group(db: &Database) -> Result<bool, String> {
    let groups = db.list_groups()?;
    let Some(gid) = groups
        .iter()
        .find(|g| g.name == CF_TEMP_MAIL_GROUP_NAME)
        .and_then(|g| g.group_id)
    else {
        return Ok(false);
    };
    let has_any = db
        .list_accounts()?
        .iter()
        .any(|a| a.group_id == Some(gid));
    if !has_any {
        db.delete_group(gid)?;
        return Ok(true);
    }
    Ok(false)
}

/// 当用户在主邮箱列表中主动删除某个 `cf_temp_mail` 虚拟账号时，记入抑制列表避免下次自动复活
pub fn suppress_deleted_cf_desk_emails(db: &Database, deleted_emails: &[String]) {
    if deleted_emails.is_empty() {
        return;
    }
    let Ok(_guard) = cf_state_lock().lock() else {
        return;
    };
    let mut st = load_cf_state(db);
    let mut changed = false;
    for em in deleted_emails {
        let low = em.trim().to_ascii_lowercase();
        if !low.is_empty() && st.suppressed_desk_emails.insert(low) {
            changed = true;
        }
    }
    if changed {
        let _ = save_cf_state(db, &st);
    }
}

pub fn unsuppress_cf_desk_emails(db: &Database, emails: &[String]) {
    if emails.is_empty() {
        return;
    }
    let Ok(_guard) = cf_state_lock().lock() else {
        return;
    };
    let mut st = load_cf_state(db);
    let mut changed = false;
    for em in emails {
        let low = em.trim().to_ascii_lowercase();
        if st.suppressed_desk_emails.remove(&low) {
            changed = true;
        }
    }
    if changed {
        let _ = save_cf_state(db, &st);
    }
}

/// 将已启用插件下的 Cloudflare 临时邮箱同步至主 `accounts` 表（分组 `"Cloudflare 临时邮"`，`oauth_provider = "cf_temp_mail"`）。
/// 当插件未安装或已停用时，立即返回 `Ok(false)` 且**绝不物理删除**已有虚拟账号及历史本地邮件！
pub fn reconcile_cf_temp_mail_to_maildesk_accounts(
    db: &Database,
    paths: &AppPaths,
) -> Result<bool, String> {
    if !plugins::is_cf_temp_mail_plugin_active(db, paths) {
        return Ok(false);
    }

    let existing_accounts = db.list_accounts()?;
    let state = load_cf_state(db);
    let worker_host = worker_host_from_url(&state.config.worker_url);

    let mut desired: HashMap<String, &PersistedCfTempMailAddress> = HashMap::new();
    for addr in &state.addresses {
        let low = addr.email.trim().to_ascii_lowercase();
        if !low.is_empty() && low.contains('@') && !state.suppressed_desk_emails.contains(&low) {
            desired.insert(low, addr);
        }
    }

    let mut changed = false;
    let stale_ids: Vec<i64> = existing_accounts
        .iter()
        .filter(|a| is_cf_temp_mail_account(a))
        .filter(|a| !desired.contains_key(&a.email.trim().to_ascii_lowercase()))
        .filter_map(|a| a.account_id)
        .collect();
    if !stale_ids.is_empty() {
        let _ = db.delete_accounts(&stale_ids, &paths.eml_dir)?;
        changed = true;
    }

    if desired.is_empty() {
        if cleanup_empty_cf_temp_mail_group(db).unwrap_or(false) {
            changed = true;
        }
        return Ok(changed);
    }

    let groups = db.list_groups()?;
    let cf_group_id = match groups
        .iter()
        .find(|g| g.name == CF_TEMP_MAIL_GROUP_NAME)
        .and_then(|g| g.group_id)
    {
        Some(gid) => gid,
        None => {
            changed = true;
            db.create_group(CF_TEMP_MAIL_GROUP_NAME, None)?
        }
    };

    let existing_by_email: HashMap<String, &EmailAccount> = existing_accounts
        .iter()
        .map(|a| (a.email.trim().to_ascii_lowercase(), a))
        .collect();

    let mut to_upsert: Vec<EmailAccount> = Vec::new();
    let mut need_group_fix: Vec<i64> = Vec::new();
    let mut need_proxy_fix: Vec<(i64, Option<i64>)> = Vec::new();

    for addr in &state.addresses {
        let low_email = addr.email.trim().to_ascii_lowercase();
        if !desired.contains_key(&low_email) {
            continue;
        }
        if let Some(ex) = existing_by_email.get(&low_email) {
            if !is_cf_temp_mail_account(ex) {
                continue;
            }
            if ex.group_id.is_none() {
                if let Some(aid) = ex.account_id {
                    need_group_fix.push(aid);
                }
            }
            if ex.proxy_id != state.config.proxy_id {
                if let Some(aid) = ex.account_id {
                    need_proxy_fix.push((aid, state.config.proxy_id));
                }
            }
            if ex.client_id != addr.id || ex.host != worker_host {
                let mut patched = (*ex).clone();
                patched.client_id = addr.id.clone();
                patched.host = worker_host.clone();
                patched.proxy_id = state.config.proxy_id;
                if patched.group_id.is_none() {
                    patched.group_id = Some(cf_group_id);
                }
                to_upsert.push(patched);
            }
        } else {
            let note = if !addr.note.trim().is_empty() {
                addr.note.trim().to_string()
            } else {
                format!("CF 临时邮 ({})", addr.domain)
            };
            to_upsert.push(EmailAccount {
                account_id: None,
                email: low_email.clone(),
                provider: "Cloudflare Temp Mail".to_string(),
                protocol: ProtocolType::Imap,
                host: worker_host.clone(),
                port: 443,
                security: SecurityMode::Ssl,
                username: low_email,
                secret: String::new(),
                refresh_token: String::new(),
                client_id: addr.id.clone(),
                tenant: "common".to_string(),
                oauth_provider: CF_TEMP_MAIL_OAUTH_PROVIDER.to_string(),
                smtp_host: String::new(),
                smtp_port: 0,
                smtp_security: SecurityMode::Ssl,
                proxy_id: state.config.proxy_id,
                web_auth_status: "authorized".to_string(),
                totp_secret: String::new(),
                has_totp: false,
                has_oauth: false,
                realtime_idle: false,
                note,
                group_id: Some(cf_group_id),
                tags: Vec::new(),
                status: AccountStatus::Success,
                status_label: AccountStatus::Success.label().to_string(),
                status_detail: "Cloudflare Worker JWT 免 IMAP 直连就绪".to_string(),
                last_fetch_at: None,
                token_refreshed_at: None,
                created_at: None,
                updated_at: None,
            });
        }
    }

    if !to_upsert.is_empty() {
        let _ = db.add_accounts(&to_upsert)?;
        changed = true;
    }
    if !need_group_fix.is_empty() {
        let _ = db.update_accounts_group(&need_group_fix, Some(cf_group_id));
        changed = true;
    }
    for (aid, pid) in need_proxy_fix {
        let _ = db.bind_accounts_proxy(&[aid], pid);
        changed = true;
    }

    Ok(changed)
}

// ======================== 工作台快照构建与核心业务操作 ========================

pub fn get_cf_temp_mail_snapshot(db: &Database) -> CfTempMailWorkspaceSnapshot {
    let state = load_cf_state(db);
    let site_pw = decrypt_optional_secret(db, &state.config.encrypted_site_password);
    let admin_pw = decrypt_optional_secret(db, &state.config.encrypted_admin_password);

    let mut available_domains = state.config.available_domains.clone();
    if !state.config.default_domain.trim().is_empty() {
        let dd = normalize_domain_name(&state.config.default_domain);
        if is_valid_domain_name(&dd) && !available_domains.iter().any(|d| d == &dd) {
            available_domains.insert(0, dd);
        }
    }

    let config_view = CfTempMailConfigView {
        worker_url: state.config.worker_url.clone(),
        default_domain: state.config.default_domain.clone(),
        available_domains,
        has_site_password: !site_pw.is_empty(),
        has_admin_password: !admin_pw.is_empty(),
        enable_prefix: state.config.enable_prefix,
        default_prefix: state.config.default_prefix.clone(),
        proxy_id: state.config.proxy_id,
    };

    let all_accounts = db.list_accounts().unwrap_or_default();
    let acc_by_email: HashMap<String, &EmailAccount> = all_accounts
        .iter()
        .filter(|a| is_cf_temp_mail_account(a))
        .map(|a| (a.email.trim().to_ascii_lowercase(), a))
        .collect();

    let mut address_views = Vec::with_capacity(state.addresses.len());
    for addr in &state.addresses {
        let low = addr.email.trim().to_ascii_lowercase();
        let desk_acc = acc_by_email.get(&low).copied();
        let maildesk_account_id = desk_acc.and_then(|a| a.account_id);
        let note = desk_acc
            .map(|a| a.note.trim())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| addr.note.clone());

        let (mail_count, unread_count, latest_code, latest_subject, latest_received_at) =
            if let Some(aid) = maildesk_account_id {
                let msgs = db.list_messages(Some(aid), 200).unwrap_or_default();
                let total = msgs.len();
                let unread = msgs.iter().filter(|m| !m.is_read).count();
                let latest_code = msgs
                    .iter()
                    .flat_map(|m| m.matched_values.iter())
                    .find(|c| !c.trim().is_empty())
                    .cloned()
                    .unwrap_or_default();
                let latest_subject = msgs.first().map(|m| m.subject.clone()).unwrap_or_default();
                let latest_received_at = msgs
                    .first()
                    .map(|m| {
                        m.received_at
                            .clone()
                            .unwrap_or_else(|| m.created_at.clone())
                    })
                    .unwrap_or_default();
                (total, unread, latest_code, latest_subject, latest_received_at)
            } else {
                (0, 0, String::new(), String::new(), String::new())
            };

        address_views.push(CfTempMailAddressView {
            id: addr.id.clone(),
            email: addr.email.clone(),
            domain: addr.domain.clone(),
            note,
            created_at: addr.created_at.clone(),
            maildesk_account_id,
            mail_count,
            unread_count,
            latest_code,
            latest_subject,
            latest_received_at,
        });
    }

    CfTempMailWorkspaceSnapshot {
        config: config_view,
        addresses: address_views,
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn save_cf_temp_mail_config(
    db: &Database,
    paths: &AppPaths,
    logger: &AppLogger,
    worker_url: String,
    default_domain: String,
    site_password: String,
    admin_password: String,
    enable_prefix: bool,
    default_prefix: String,
    proxy_id: Option<i64>,
    probe_remote: bool,
) -> Result<CfTempMailWorkspaceSnapshot, String> {
    let clean_worker_url = normalize_and_validate_worker_url(&worker_url)?;
    let mut clean_default_domain = normalize_domain_name(&default_domain);
    if !clean_default_domain.is_empty() && !is_valid_domain_name(&clean_default_domain) {
        return Err(format!("默认域名格式无效: {default_domain}"));
    }
    let clean_default_prefix = sanitize_local_prefix(&default_prefix);

    // 先解析当前有效站点密码以便可选远端探测
    let existing_state = load_cf_state(db);
    let effective_site_pw = if site_password.trim() == "__CLEAR__" {
        String::new()
    } else if site_password.trim().is_empty() {
        decrypt_optional_secret(db, &existing_state.config.encrypted_site_password)
    } else {
        site_password.trim().to_string()
    };
    let effective_admin_pw = if admin_password.trim() == "__CLEAR__" {
        String::new()
    } else if admin_password.trim().is_empty() {
        decrypt_optional_secret(db, &existing_state.config.encrypted_admin_password)
    } else {
        admin_password.trim().to_string()
    };

    let mut discovered_domains = existing_state.config.available_domains.clone();
    let mut remote_prefix_hint: Option<String> = None;

    if !clean_worker_url.is_empty() {
        let proxy = resolve_effective_cf_proxy(db, proxy_id, None)?;
        // 即使不强制探测远端，也严格执行 Worker URL 的 SSRF 公网安全校验
        let (client, verified_url) =
            build_verified_cf_http_client(&clean_worker_url, proxy.as_ref(), 15)?;
        if probe_remote {
            match probe_worker_open_settings(&client, &verified_url, &effective_site_pw).await {
                Ok((domains, prefix_opt)) => {
                    if !domains.is_empty() {
                        discovered_domains = domains;
                        if clean_default_domain.is_empty() {
                            clean_default_domain = discovered_domains[0].clone();
                        }
                    }
                    remote_prefix_hint = prefix_opt;
                    logger.info(format!(
                        "[CF 临时邮] 成功探测 Worker 配置，发现 {} 个域名",
                        discovered_domains.len()
                    ));
                }
                Err(e) => {
                    logger.warn(format!(
                        "[CF 临时邮] 探测 /open_api/settings 未返回公开域名列表 ({e})，可手动填写默认域名"
                    ));
                }
            }
        }
    }

    if !clean_default_domain.is_empty()
        && !discovered_domains.iter().any(|d| d == &clean_default_domain)
    {
        discovered_domains.insert(0, clean_default_domain.clone());
    } else if clean_default_domain.is_empty() {
        if let Some(first) = discovered_domains.first() {
            clean_default_domain = first.clone();
        }
    }

    let final_prefix = if !clean_default_prefix.is_empty() {
        clean_default_prefix
    } else if let Some(hint) = remote_prefix_hint {
        sanitize_local_prefix(&hint)
    } else {
        String::new()
    };

    let enc_site = if effective_site_pw.is_empty() {
        String::new()
    } else {
        db.cipher().encrypt_text(&effective_site_pw)?
    };
    let enc_admin = if effective_admin_pw.is_empty() {
        String::new()
    } else {
        db.cipher().encrypt_text(&effective_admin_pw)?
    };

    {
        let _guard = cf_state_lock()
            .lock()
            .map_err(|_| "Cloudflare 临时邮状态锁异常".to_string())?;
        let mut st = load_cf_state(db);
        st.config = PersistedCfTempMailConfig {
            worker_url: clean_worker_url,
            default_domain: clean_default_domain,
            available_domains: discovered_domains,
            encrypted_site_password: enc_site,
            encrypted_admin_password: enc_admin,
            enable_prefix,
            default_prefix: final_prefix,
            proxy_id,
        };
        save_cf_state(db, &st)?;
    }

    let _ = reconcile_cf_temp_mail_to_maildesk_accounts(db, paths);
    Ok(get_cf_temp_mail_snapshot(db))
}

async fn request_create_single_cf_address(
    client: &reqwest::Client,
    worker_url: &str,
    site_password: &str,
    admin_password: &str,
    enable_prefix: bool,
    candidate_name: &str,
    domain: &str,
) -> Result<(String, String), String> {
    let base = worker_url.trim_end_matches('/');
    let body = json!({
        "enablePrefix": enable_prefix,
        "name": candidate_name,
        "domain": domain,
    });

    let std_url = format!("{base}/api/new_address");
    let mut std_req = client
        .post(&std_url)
        .header("Accept", "application/json")
        .json(&body);
    if !site_password.trim().is_empty() {
        std_req = std_req.header("x-custom-auth", site_password.trim());
    }

    let std_resp = std_req
        .send()
        .await
        .map_err(|e| format!("请求 /api/new_address 失败: {e}"))?;
    let std_status = std_resp.status();
    let std_text = std_resp.text().await.unwrap_or_default();

    if std_status.is_success() {
        let payload: Value = serde_json::from_str(&std_text)
            .map_err(|e| format!("解析 /api/new_address 响应 JSON 失败: {e}"))?;
        return parse_new_address_response(&payload, candidate_name, domain);
    }

    // 若站点关闭了公开注册（401 / 403）且用户配置了 admin_password，自动无缝回退管理员接口 `/admin/new_address`
    let can_fallback_admin = !admin_password.trim().is_empty()
        && (matches!(std_status.as_u16(), 401 | 403)
            || std_text.to_ascii_lowercase().contains("disable")
            || std_text.to_ascii_lowercase().contains("unauthorized")
            || std_text.to_ascii_lowercase().contains("admin"));

    if can_fallback_admin {
        let admin_url = format!("{base}/admin/new_address");
        let mut admin_req = client
            .post(&admin_url)
            .header("Accept", "application/json")
            .header("x-admin-auth", admin_password.trim())
            .json(&body);
        if !site_password.trim().is_empty() {
            admin_req = admin_req.header("x-custom-auth", site_password.trim());
        }
        let admin_resp = admin_req
            .send()
            .await
            .map_err(|e| format!("回退请求 /admin/new_address 失败: {e}"))?;
        let admin_status = admin_resp.status();
        let admin_text = admin_resp.text().await.unwrap_or_default();
        if admin_status.is_success() {
            let payload: Value = serde_json::from_str(&admin_text)
                .map_err(|e| format!("解析 /admin/new_address 响应 JSON 失败: {e}"))?;
            return parse_new_address_response(&payload, candidate_name, domain);
        }
        return Err(format!(
            "管理员接口 /admin/new_address 返回 HTTP {}: {}",
            admin_status.as_u16(),
            admin_text.chars().take(180).collect::<String>()
        ));
    }

    Err(format!(
        "/api/new_address 返回 HTTP {}: {}",
        std_status.as_u16(),
        std_text.chars().take(180).collect::<String>()
    ))
}

pub async fn batch_create_cf_temp_mail(
    db: &Database,
    paths: &AppPaths,
    logger: &AppLogger,
    count: usize,
    domain: String,
    name_prefix: String,
    note: String,
) -> Result<CfTempMailBatchCreateOutcome, String> {
    if count == 0 {
        return Err("创建数量至少为 1".to_string());
    }
    let bounded_count = count.min(100);
    let state_snap = load_cf_state(db);
    if state_snap.config.worker_url.trim().is_empty() {
        return Err("请先配置并保存 Cloudflare 临时邮箱 Worker 地址".to_string());
    }

    let target_domain = {
        let d = normalize_domain_name(&domain);
        if !d.is_empty() {
            d
        } else if !state_snap.config.default_domain.trim().is_empty() {
            normalize_domain_name(&state_snap.config.default_domain)
        } else if let Some(first) = state_snap.config.available_domains.first() {
            normalize_domain_name(first)
        } else {
            String::new()
        }
    };
    if !is_valid_domain_name(&target_domain) {
        return Err("请先选择或手动填写有效的临时邮箱域名（例如 example.com）".to_string());
    }

    let site_pw = decrypt_optional_secret(db, &state_snap.config.encrypted_site_password);
    let admin_pw = decrypt_optional_secret(db, &state_snap.config.encrypted_admin_password);
    let proxy = resolve_effective_cf_proxy(db, state_snap.config.proxy_id, None)?;
    let (client, verified_url) =
        build_verified_cf_http_client(&state_snap.config.worker_url, proxy.as_ref(), 20)?;

    let effective_prefix = if !name_prefix.trim().is_empty() {
        name_prefix.trim().to_string()
    } else {
        state_snap.config.default_prefix.clone()
    };
    let clean_note = note.trim().to_string();

    let mut created_records: Vec<(String, String, String)> = Vec::new();
    let mut created_emails: Vec<String> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    for idx in 0..bounded_count {
        let cand_name = generate_random_mailbox_name(&effective_prefix);
        match request_create_single_cf_address(
            &client,
            &verified_url,
            &site_pw,
            &admin_pw,
            state_snap.config.enable_prefix,
            &cand_name,
            &target_domain,
        )
        .await
        {
            Ok((email, jwt)) => {
                let enc_jwt = db.cipher().encrypt_text(&jwt)?;
                created_emails.push(email.clone());
                created_records.push((email, target_domain.clone(), enc_jwt));
            }
            Err(e) => {
                errors.push(format!("第 {} 个创建失败: {e}", idx + 1));
            }
        }
    }

    if !created_records.is_empty() {
        let now_str = Utc::now().to_rfc3339();
        let _guard = cf_state_lock()
            .lock()
            .map_err(|_| "Cloudflare 临时邮状态锁异常".to_string())?;
        let mut st = load_cf_state(db);
        if !st.config.available_domains.iter().any(|d| d == &target_domain) {
            st.config.available_domains.push(target_domain.clone());
        }
        if st.config.default_domain.trim().is_empty() {
            st.config.default_domain = target_domain.clone();
        }
        for (email, dom, enc_jwt) in created_records {
            let low = email.trim().to_ascii_lowercase();
            st.suppressed_desk_emails.remove(&low);
            if let Some(existing) = st
                .addresses
                .iter_mut()
                .find(|a| a.email.eq_ignore_ascii_case(&low))
            {
                existing.encrypted_jwt = enc_jwt;
                if !clean_note.is_empty() {
                    existing.note = clean_note.clone();
                }
            } else {
                st.addresses.insert(
                    0,
                    PersistedCfTempMailAddress {
                        id: format!("cf_{}", &Uuid::new_v4().simple().to_string()[..12]),
                        email: low,
                        domain: dom,
                        encrypted_jwt: enc_jwt,
                        note: clean_note.clone(),
                        created_at: now_str.clone(),
                    },
                );
            }
        }
        save_cf_state(db, &st)?;
        let _ = reconcile_cf_temp_mail_to_maildesk_accounts(db, paths);
        logger.info(format!(
            "[CF 临时邮] 批量创建完成：成功 {} 个，失败 {} 个",
            created_emails.len(),
            errors.len()
        ));
    }

    Ok(CfTempMailBatchCreateOutcome {
        created_count: created_emails.len(),
        failed_count: errors.len(),
        created_emails,
        errors,
        snapshot: get_cf_temp_mail_snapshot(db),
    })
}

pub fn import_cf_temp_mail_jwt(
    db: &Database,
    paths: &AppPaths,
    logger: &AppLogger,
    raw_text: String,
    note: String,
) -> Result<CfTempMailBatchCreateOutcome, String> {
    let (entries, errors) = parse_cf_jwt_import_entries(&raw_text, &note);
    if entries.is_empty() && !errors.is_empty() {
        return Err(errors.join("；"));
    }

    let mut prepared: Vec<(String, String, String, String)> = Vec::with_capacity(entries.len());
    let mut created_emails: Vec<String> = Vec::with_capacity(entries.len());
    for (email, jwt, item_note) in entries {
        let low = email.trim().to_ascii_lowercase();
        let dom = low
            .rsplit_once('@')
            .map(|(_, d)| normalize_domain_name(d))
            .unwrap_or_default();
        let enc_jwt = db.cipher().encrypt_text(&jwt)?;
        created_emails.push(low.clone());
        prepared.push((low, dom, enc_jwt, item_note));
    }

    if !prepared.is_empty() {
        let now_str = Utc::now().to_rfc3339();
        let _guard = cf_state_lock()
            .lock()
            .map_err(|_| "Cloudflare 临时邮状态锁异常".to_string())?;
        let mut st = load_cf_state(db);
        for (email, dom, enc_jwt, item_note) in prepared {
            st.suppressed_desk_emails.remove(&email);
            if is_valid_domain_name(&dom) && !st.config.available_domains.iter().any(|d| d == &dom)
            {
                st.config.available_domains.push(dom.clone());
            }
            if st.config.default_domain.trim().is_empty() && is_valid_domain_name(&dom) {
                st.config.default_domain = dom.clone();
            }
            if let Some(existing) = st
                .addresses
                .iter_mut()
                .find(|a| a.email.eq_ignore_ascii_case(&email))
            {
                existing.encrypted_jwt = enc_jwt;
                if !item_note.trim().is_empty() {
                    existing.note = item_note;
                }
            } else {
                st.addresses.insert(
                    0,
                    PersistedCfTempMailAddress {
                        id: format!("cf_{}", &Uuid::new_v4().simple().to_string()[..12]),
                        email,
                        domain: dom,
                        encrypted_jwt: enc_jwt,
                        note: item_note,
                        created_at: now_str.clone(),
                    },
                );
            }
        }
        save_cf_state(db, &st)?;
        let _ = reconcile_cf_temp_mail_to_maildesk_accounts(db, paths);
        logger.info(format!(
            "[CF 临时邮] 成功导入 {} 个已有 Address JWT 临时邮箱",
            created_emails.len()
        ));
    }

    Ok(CfTempMailBatchCreateOutcome {
        created_count: created_emails.len(),
        failed_count: errors.len(),
        created_emails,
        errors,
        snapshot: get_cf_temp_mail_snapshot(db),
    })
}

pub fn delete_cf_temp_mail_address(
    db: &Database,
    paths: &AppPaths,
    address_id: &str,
) -> Result<CfTempMailWorkspaceSnapshot, String> {
    let clean_id = address_id.trim();
    if clean_id.is_empty() {
        return Err("地址 ID 不能为空".to_string());
    }
    let removed_email = {
        let _guard = cf_state_lock()
            .lock()
            .map_err(|_| "Cloudflare 临时邮状态锁异常".to_string())?;
        let mut st = load_cf_state(db);
        if let Some(pos) = st.addresses.iter().position(|a| a.id == clean_id) {
            let removed = st.addresses.remove(pos);
            let low = removed.email.trim().to_ascii_lowercase();
            st.suppressed_desk_emails.remove(&low);
            save_cf_state(db, &st)?;
            low
        } else {
            return Err("未找到要删除的 Cloudflare 临时邮箱地址".to_string());
        }
    };

    if !removed_email.is_empty() {
        let _ = reconcile_cf_temp_mail_to_maildesk_accounts(db, paths);
    }
    Ok(get_cf_temp_mail_snapshot(db))
}

/// 按需解密导出匹配的（`address_ids` 为 `None` 时为全部）临时邮箱明文 Address JWT
/// 返回 `HashMap<String, String>`（Key 为 `address.id`，Value 为解密后的明文 `jwt`）
pub fn export_cf_temp_mail_credentials(
    db: &Database,
    address_ids: Option<&[String]>,
) -> Result<HashMap<String, String>, String> {
    let state = load_cf_state(db);
    let wanted_ids: Option<HashSet<&str>> = address_ids.map(|ids| {
        ids.iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .collect()
    });

    let mut out = HashMap::new();
    for addr in &state.addresses {
        if let Some(ref wanted) = wanted_ids {
            if !wanted.contains(addr.id.as_str()) {
                continue;
            }
        }
        if addr.encrypted_jwt.trim().is_empty() {
            continue;
        }
        let plain = db
            .cipher()
            .decrypt_text(&addr.encrypted_jwt)
            .map_err(|e| format!("解密 {} 的 Address JWT 失败: {e}", addr.email))?;
        let clean_jwt = normalize_jwt_token(&plain);
        if !clean_jwt.is_empty() {
            out.insert(addr.id.clone(), clean_jwt);
        }
    }
    Ok(out)
}

// ======================== 单账号测活、收信入库与批量同步 ========================

fn find_address_for_account<'a>(
    state: &'a PersistedCfTempMailState,
    acc: &EmailAccount,
) -> Option<&'a PersistedCfTempMailAddress> {
    let cid = acc.client_id.trim();
    if !cid.is_empty() {
        if let Some(found) = state.addresses.iter().find(|a| a.id == cid) {
            return Some(found);
        }
    }
    let low_email = acc.email.trim().to_ascii_lowercase();
    state
        .addresses
        .iter()
        .find(|a| a.email.trim().eq_ignore_ascii_case(&low_email))
}

pub async fn probe_cf_temp_mail_alive(
    db: &Database,
    acc: &EmailAccount,
    override_proxy: Option<&ProxyConfig>,
) -> Result<String, String> {
    let state = load_cf_state(db);
    let addr = find_address_for_account(&state, acc)
        .ok_or_else(|| "未找到该 Cloudflare 临时邮箱的绑定 Address JWT".to_string())?;
    let jwt = decrypt_optional_secret(db, &addr.encrypted_jwt);
    if jwt.is_empty() {
        return Err("该 Cloudflare 临时邮箱的 Address JWT 为空或解密失败".to_string());
    }
    let site_pw = decrypt_optional_secret(db, &state.config.encrypted_site_password);
    let proxy = resolve_effective_cf_proxy(db, state.config.proxy_id, override_proxy)?;
    let (client, verified_url) =
        build_verified_cf_http_client(&state.config.worker_url, proxy.as_ref(), 15)?;

    let url = format!("{verified_url}/api/mails?limit=1&offset=0");
    let mut req = client
        .get(&url)
        .header("Accept", "application/json")
        .header("Authorization", format!("Bearer {jwt}"));
    if !site_pw.is_empty() {
        req = req.header("x-custom-auth", site_pw);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("连接 Cloudflare Worker 失败: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!(
            "Cloudflare Worker 鉴权失败 (HTTP {})",
            status.as_u16()
        ));
    }
    Ok("Cloudflare Worker JWT 鉴权正常".to_string())
}

#[allow(clippy::too_many_arguments)]
async fn finalize_ingested_cf_messages(
    db: &Database,
    paths: &AppPaths,
    logger: &AppLogger,
    acc: &EmailAccount,
    aid: i64,
    ent: &EnterpriseSettings,
    cloud_count: usize,
    mut parsed_batch: Vec<ParsedMailMessage>,
    effective_proxy: Option<&ProxyConfig>,
) -> Result<(usize, usize, String), String> {
    if parsed_batch.is_empty() {
        let det = if cloud_count == 0 {
            "收件箱暂无邮件".to_string()
        } else {
            format!("云端 {cloud_count} 封邮件均已同步")
        };
        let _ = db.update_account_status(aid, AccountStatus::Success, &det);
        return Ok((cloud_count, 0, det));
    }

    if ent.save_eml {
        for msg in &mut parsed_batch {
            if !msg.raw_eml.is_empty() {
                if let Ok(saved_path) = save_eml_atomic(
                    &paths.eml_dir,
                    aid,
                    &msg.folder,
                    &msg.provider_message_id,
                    &msg.raw_eml,
                ) {
                    msg.eml_path = saved_path;
                }
            }
        }
    }

    plugins::apply_enabled_extractor_plugins_to_messages(db, paths, &mut parsed_batch);
    let newly = db.save_messages_returning_new(aid, &parsed_batch)?;
    let ins_len = newly.len();

    if !newly.is_empty() {
        run_automation_for_messages(db, acc, &newly, effective_proxy).await;
        plugins::run_enabled_automation_plugins_for_messages(
            db,
            paths,
            logger,
            acc,
            &newly,
            effective_proxy,
        )
        .await;
    }

    let detail = if ins_len > 0 {
        if cloud_count > ins_len {
            format!("新增 {ins_len} 封邮件（云端共 {cloud_count} 封）")
        } else {
            format!("新增 {ins_len} 封邮件")
        }
    } else {
        format!("已校验 {cloud_count} 封邮件，无新增")
    };
    let _ = db.update_account_status(aid, AccountStatus::Success, &detail);
    Ok((cloud_count, ins_len, detail))
}

/// 将解析好的单页 `/api/mails` JSON 结果落库至对应虚拟账号收件箱，自动触发插件增强提码、`.eml` 落盘与 Webhook 自动化规则
pub async fn ingest_cf_mails_payload_for_account(
    db: &Database,
    paths: &AppPaths,
    logger: &AppLogger,
    acc: &EmailAccount,
    payload: &Value,
    effective_proxy: Option<&ProxyConfig>,
) -> Result<(usize, usize, String), String> {
    let aid = acc
        .account_id
        .filter(|&id| id > 0)
        .ok_or_else(|| "虚拟邮箱账号缺少有效的数据库主键".to_string())?;
    let ent = db.load_enterprise_settings();
    let known_pairs = db
        .known_transport_ids_for_fetch(aid, true)
        .unwrap_or_default();
    let known_tids: HashSet<String> = known_pairs.into_iter().map(|(_, tid)| tid).collect();

    let (cloud_count, parsed_batch) =
        parse_cf_mails_response_items(payload, &acc.email, &ent, &known_tids);

    finalize_ingested_cf_messages(
        db,
        paths,
        logger,
        acc,
        aid,
        &ent,
        cloud_count,
        parsed_batch,
        effective_proxy,
    )
    .await
}

/// 单地址多页自动翻页收信核心引擎：
/// 当第 1 页（`limit=30&offset=0`）返回满 30 条且其中包含本地尚未入库的新 `transport_id`（`cf-mail-{id}`）时，
/// 自动递增 `offset += 30` 向后翻页拉取（最多翻 10 页 = 300 封上限，遇到不满 30 条或整页均已入库则立即早停），
/// 并在响应 JSON 含 `count` 总数字段时准确汇总展示云端总邮件数。
pub async fn sync_cf_mails_paginated_with_fetcher<F, Fut>(
    db: &Database,
    paths: &AppPaths,
    logger: &AppLogger,
    acc: &EmailAccount,
    effective_proxy: Option<&ProxyConfig>,
    mut fetch_page: F,
) -> Result<(usize, usize, String), String>
where
    F: FnMut(usize, usize) -> Fut,
    Fut: std::future::Future<Output = Result<Value, String>>,
{
    let aid = acc
        .account_id
        .filter(|&id| id > 0)
        .ok_or_else(|| "虚拟邮箱账号缺少有效的数据库主键".to_string())?;
    let ent = db.load_enterprise_settings();
    let known_pairs = db
        .known_transport_ids_for_fetch(aid, true)
        .unwrap_or_default();
    let mut known_tids: HashSet<String> = known_pairs.into_iter().map(|(_, tid)| tid).collect();

    let mut offset = 0usize;
    let mut max_reported_count: Option<usize> = None;
    let mut total_fetched_items = 0usize;
    let mut all_new_parsed: Vec<ParsedMailMessage> = Vec::new();

    for _page_idx in 0..CF_MAILS_MAX_PAGES {
        let payload = fetch_page(CF_MAILS_PAGE_LIMIT, offset).await?;
        let (page_raw_count, reported_opt, page_new) =
            parse_cf_mails_page(&payload, &acc.email, &ent, &mut known_tids);
        if let Some(c) = reported_opt {
            max_reported_count = Some(max_reported_count.map_or(c, |prev| prev.max(c)));
        }
        total_fetched_items += page_raw_count;
        let page_has_new = !page_new.is_empty();
        all_new_parsed.extend(page_new);

        if page_raw_count < CF_MAILS_PAGE_LIMIT || !page_has_new {
            break;
        }
        offset += CF_MAILS_PAGE_LIMIT;
    }

    let cloud_count = max_reported_count.unwrap_or(0).max(total_fetched_items);
    finalize_ingested_cf_messages(
        db,
        paths,
        logger,
        acc,
        aid,
        &ent,
        cloud_count,
        all_new_parsed,
        effective_proxy,
    )
    .await
}

async fn fetch_cf_mails_page_http(
    client: &reqwest::Client,
    verified_url: &str,
    jwt: &str,
    site_pw: &str,
    limit: usize,
    offset: usize,
) -> Result<Value, String> {
    let base = verified_url.trim_end_matches('/');
    let url = format!("{base}/api/mails?limit={limit}&offset={offset}");
    let mut req = client
        .get(&url)
        .header("Accept", "application/json")
        .header("Authorization", format!("Bearer {jwt}"));
    if !site_pw.is_empty() {
        req = req.header("x-custom-auth", site_pw);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("请求 Cloudflare Worker /api/mails 失败: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        let body_snip: String = resp
            .text()
            .await
            .unwrap_or_default()
            .chars()
            .take(160)
            .collect();
        return Err(format!(
            "拉取 /api/mails 失败 (HTTP {}): {body_snip}",
            status.as_u16()
        ));
    }
    resp.json()
        .await
        .map_err(|e| format!("解析 /api/mails JSON 响应失败: {e}"))
}

#[allow(clippy::too_many_arguments)]
pub async fn sync_cf_temp_mail_with_shared_client(
    db: &Database,
    paths: &AppPaths,
    logger: &AppLogger,
    acc: &EmailAccount,
    jwt: &str,
    client: &reqwest::Client,
    verified_url: &str,
    site_pw: &str,
    effective_proxy: Option<&ProxyConfig>,
) -> Result<(usize, usize, String), String> {
    sync_cf_mails_paginated_with_fetcher(
        db,
        paths,
        logger,
        acc,
        effective_proxy,
        |limit, offset| fetch_cf_mails_page_http(client, verified_url, jwt, site_pw, limit, offset),
    )
    .await
}

/// 为主工作区单号快刷、批量并发取件及本地 HTTP API `/api/v1/code?refresh=1`、`/api/v1/fetch` 拉取最新邮件（支持 >30 封自动翻页）
pub async fn sync_cf_temp_mail_for_account(
    db: &Database,
    paths: &AppPaths,
    logger: &AppLogger,
    acc: &EmailAccount,
    override_proxy: Option<&ProxyConfig>,
) -> Result<(usize, usize, String), String> {
    if !plugins::is_cf_temp_mail_plugin_active(db, paths) {
        return Err("Cloudflare 域名临时邮箱套件插件未启用".to_string());
    }
    let state = load_cf_state(db);
    let addr = find_address_for_account(&state, acc)
        .ok_or_else(|| format!("未找到 {} 对应的 Cloudflare Address JWT 记录", acc.email))?;
    let jwt = decrypt_optional_secret(db, &addr.encrypted_jwt);
    if jwt.is_empty() {
        return Err(format!("{} 的 Address JWT 凭据为空或解密失败", acc.email));
    }
    let site_pw = decrypt_optional_secret(db, &state.config.encrypted_site_password);
    let effective_proxy = resolve_effective_cf_proxy(db, state.config.proxy_id, override_proxy)?;
    let (client, verified_url) =
        build_verified_cf_http_client(&state.config.worker_url, effective_proxy.as_ref(), 25)?;

    sync_cf_temp_mail_with_shared_client(
        db,
        paths,
        logger,
        acc,
        &jwt,
        &client,
        &verified_url,
        &site_pw,
        effective_proxy.as_ref(),
    )
    .await
}

/// 插件面板收信命令：`address_id == None` 同步全部临时邮箱，`Some(id)` 仅同步指定单号，返回本次新增邮件总数。
/// 批量同步时仅在入口读取反序列化 1 次状态、解密 1 次 `site_password`、完成 1 次 Worker SSRF DNS 校验并构建 1 个共享 `reqwest::Client`，
/// 通过 5 并发信号量复用同一 TLS 连接池并发拉取各子号收件箱。
pub async fn sync_cf_temp_mail_inbox(
    db: &Database,
    paths: &AppPaths,
    logger: &AppLogger,
    address_id: Option<String>,
) -> Result<usize, String> {
    if !plugins::is_cf_temp_mail_plugin_active(db, paths) {
        return Err("Cloudflare 域名临时邮箱套件插件未启用".to_string());
    }
    let _ = reconcile_cf_temp_mail_to_maildesk_accounts(db, paths);
    let state = load_cf_state(db);
    if state.config.worker_url.trim().is_empty() {
        return Err("请先配置并保存 Cloudflare 临时邮箱 Worker 地址".to_string());
    }

    let target_filter = address_id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let all_accounts = db.list_accounts()?;
    let mut targets: Vec<EmailAccount> = Vec::new();
    for acc in all_accounts {
        if !is_cf_temp_mail_account(&acc) {
            continue;
        }
        if let Some(ref want_id) = target_filter {
            let matched = acc.client_id.trim() == want_id
                || find_address_for_account(&state, &acc)
                    .map(|a| &a.id == want_id)
                    .unwrap_or(false);
            if matched {
                targets.push(acc);
            }
        } else {
            targets.push(acc);
        }
    }

    if let Some(ref want_id) = target_filter {
        if targets.is_empty() {
            // 若该地址刚被用户从主表隐藏抑制，自动解除抑制并重建虚拟账号后同步
            if let Some(addr) = state.addresses.iter().find(|a| &a.id == want_id) {
                unsuppress_cf_desk_emails(db, std::slice::from_ref(&addr.email));
                let _ = reconcile_cf_temp_mail_to_maildesk_accounts(db, paths);
                if let Some(recreated) = db
                    .find_accounts_by_email(&addr.email)
                    .unwrap_or_default()
                    .into_iter()
                    .find(is_cf_temp_mail_account)
                {
                    targets.push(recreated);
                }
            }
            if targets.is_empty() {
                return Err("未找到指定的 Cloudflare 临时邮箱地址".to_string());
            }
        }
    }

    if targets.is_empty() {
        return Ok(0);
    }

    // 仅在入口解密 1 次 site_password、校验 1 次 Worker 域名 SSRF DNS 并构建 1 个共享 reqwest::Client
    let site_pw = decrypt_optional_secret(db, &state.config.encrypted_site_password);
    let effective_proxy = resolve_effective_cf_proxy(db, state.config.proxy_id, None)?;
    let (shared_client, verified_url) =
        build_verified_cf_http_client(&state.config.worker_url, effective_proxy.as_ref(), 25)?;

    let target_total = targets.len();
    let mut prepared_queue: std::collections::VecDeque<(
        usize,
        EmailAccount,
        Result<String, String>,
    )> = std::collections::VecDeque::with_capacity(target_total);

    for (idx, acc) in targets.into_iter().enumerate() {
        let jwt_res = match find_address_for_account(&state, &acc) {
            Some(addr) => {
                let jwt = decrypt_optional_secret(db, &addr.encrypted_jwt);
                if jwt.is_empty() {
                    Err(format!("{} 的 Address JWT 凭据为空或解密失败", acc.email))
                } else {
                    Ok(jwt)
                }
            }
            None => Err(format!(
                "未找到 {} 对应的 Cloudflare Address JWT 记录",
                acc.email
            )),
        };
        prepared_queue.push_back((idx, acc, jwt_res));
    }

    let sem = tokio::sync::Semaphore::new(CF_BATCH_SYNC_CONCURRENCY);
    let work_queue = Mutex::new(prepared_queue);
    let outcomes: Mutex<Vec<(usize, Result<usize, String>)>> =
        Mutex::new(Vec::with_capacity(target_total));

    let run_worker = || async {
        loop {
            let next_item = {
                let Ok(mut g) = work_queue.lock() else {
                    break;
                };
                g.pop_front()
            };
            let Some((idx, acc, jwt_res)) = next_item else {
                break;
            };
            let Ok(_permit) = sem.acquire().await else {
                break;
            };
            let aid = acc.account_id.unwrap_or(0);
            let sync_res = match jwt_res {
                Ok(jwt) => sync_cf_temp_mail_with_shared_client(
                    db,
                    paths,
                    logger,
                    &acc,
                    &jwt,
                    &shared_client,
                    &verified_url,
                    &site_pw,
                    effective_proxy.as_ref(),
                )
                .await
                .map(|(_fetched, inserted, _det)| inserted),
                Err(e) => Err(e),
            };
            if let Err(ref err) = sync_res {
                let st = if err.contains("HTTP 401") || err.contains("HTTP 403") {
                    AccountStatus::AuthFailed
                } else {
                    AccountStatus::NetworkError
                };
                if aid > 0 {
                    let _ = db.update_account_status(aid, st, err);
                }
            }
            if let Ok(mut out_g) = outcomes.lock() {
                out_g.push((idx, sync_res));
            }
        }
    };

    tokio::join!(
        run_worker(),
        run_worker(),
        run_worker(),
        run_worker(),
        run_worker()
    );

    let mut collected = outcomes
        .into_inner()
        .unwrap_or_else(|e| e.into_inner());
    collected.sort_by_key(|(idx, _)| *idx);

    let mut total_inserted = 0usize;
    let mut first_err: Option<String> = None;
    for (_idx, res) in collected {
        match res {
            Ok(inserted) => {
                total_inserted += inserted;
            }
            Err(err) => {
                if first_err.is_none() {
                    first_err = Some(err);
                }
            }
        }
    }

    if target_total == 1 {
        if let Some(err) = first_err {
            return Err(err);
        }
    }
    Ok(total_inserted)
}

// ======================== 远端 Worker `DELETE /api/mails/{id}` 联动删信 ========================

fn is_safe_cf_remote_mail_id(raw: &str) -> bool {
    let t = raw.trim();
    !t.is_empty()
        && t.len() <= 128
        && t.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// 从消息 `transport_id`（形如 `"cf-mail-{remote_id}"`）安全解析远端 Worker 邮件 ID（防路径穿越与参数注入）
pub fn parse_cf_mail_remote_id(transport_id: &str) -> Option<String> {
    let raw_id = transport_id
        .trim()
        .strip_prefix(CF_MAIL_TRANSPORT_PREFIX)?
        .trim();
    if is_safe_cf_remote_mail_id(raw_id) {
        Some(raw_id.to_string())
    } else {
        None
    }
}

fn normalize_cf_remote_id_input(id_or_tid: &str) -> Option<String> {
    let trimmed = id_or_tid.trim();
    if let Some(parsed) = parse_cf_mail_remote_id(trimmed) {
        return Some(parsed);
    }
    if is_safe_cf_remote_mail_id(trimmed) {
        Some(trimmed.to_string())
    } else {
        None
    }
}

pub async fn delete_remote_cf_temp_mails_with_client(
    client: &reqwest::Client,
    verified_url: &str,
    jwt: &str,
    site_password: &str,
    remote_ids: &[String],
    logger: &AppLogger,
    account_email: &str,
) -> Result<usize, String> {
    let mut unique_ids = Vec::with_capacity(remote_ids.len());
    let mut seen = HashSet::new();
    for raw in remote_ids {
        if let Some(clean_id) = normalize_cf_remote_id_input(raw) {
            if seen.insert(clean_id.clone()) {
                unique_ids.push(clean_id);
            }
        }
    }
    if unique_ids.is_empty() {
        return Ok(0);
    }

    let base = verified_url.trim_end_matches('/');
    let clean_site_pw = site_password.trim();
    let mut deleted_count = 0usize;
    let mut first_hard_err: Option<String> = None;

    for remote_id in unique_ids {
        let url = format!("{base}/api/mails/{remote_id}");
        let mut req = client
            .delete(&url)
            .header("Accept", "application/json")
            .header("Authorization", format!("Bearer {jwt}"));
        if !clean_site_pw.is_empty() {
            req = req.header("x-custom-auth", clean_site_pw);
        }

        match req.send().await {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    deleted_count += 1;
                } else if matches!(status.as_u16(), 401 | 403) {
                    logger.info(format!(
                        "[CF 临时邮] 站点未开启用户删信或鉴权受限 ({account_email}, HTTP {})，已跳过远端删信并保留本地删除结果",
                        status.as_u16()
                    ));
                    break;
                } else if status.as_u16() == 404 {
                    logger.info(format!(
                        "[CF 临时邮] 远端邮件已不存在或站点未开放删信接口 ({account_email}, mail_id={remote_id}, HTTP 404)，已忽略并继续"
                    ));
                } else {
                    let snip: String = resp
                        .text()
                        .await
                        .unwrap_or_default()
                        .chars()
                        .take(160)
                        .collect();
                    let msg = format!(
                        "DELETE /api/mails/{remote_id} 返回 HTTP {}: {snip}",
                        status.as_u16()
                    );
                    logger.warn(format!("[CF 临时邮] 远端删信失败 ({account_email}): {msg}"));
                    if first_hard_err.is_none() {
                        first_hard_err = Some(msg);
                    }
                }
            }
            Err(e) => {
                let msg = format!("请求 DELETE /api/mails/{remote_id} 网络异常: {e}");
                logger.warn(format!("[CF 临时邮] 远端删信网络异常 ({account_email}): {msg}"));
                if first_hard_err.is_none() {
                    first_hard_err = Some(msg);
                }
            }
        }
    }

    if deleted_count == 0 {
        if let Some(err) = first_hard_err {
            return Err(err);
        }
    }
    Ok(deleted_count)
}

/// 向 Cloudflare Worker 发送 `DELETE {worker_url}/api/mails/{remote_id}` 联动删除云端原件。
/// 若站点未开启用户删信返回 `401/403/404`，记录友好日志而不中断本地删除。
pub async fn delete_remote_cf_temp_mails(
    db: &Database,
    paths: &AppPaths,
    account_id: i64,
    remote_ids: &[String],
) -> Result<usize, String> {
    let logger = AppLogger::new(paths.log_file.clone());
    if remote_ids.is_empty() {
        return Ok(0);
    }
    if !plugins::is_cf_temp_mail_plugin_active(db, paths) {
        logger.info("[CF 临时邮] 插件当前未启用，已跳过远端邮件删除");
        return Ok(0);
    }
    let Some(acc) = db.get_account(account_id)? else {
        return Ok(0);
    };
    let state = load_cf_state(db);
    if state.config.worker_url.trim().is_empty() {
        logger.info(format!(
            "[CF 临时邮] Worker 地址未配置 ({})，已跳过远端邮件删除",
            acc.email
        ));
        return Ok(0);
    }
    let Some(addr) = find_address_for_account(&state, &acc) else {
        logger.warn(format!(
            "[CF 临时邮] 未找到 {} 的 Address JWT 记录，已跳过远端邮件删除",
            acc.email
        ));
        return Ok(0);
    };
    let jwt = decrypt_optional_secret(db, &addr.encrypted_jwt);
    if jwt.is_empty() {
        logger.warn(format!(
            "[CF 临时邮] {} 的 Address JWT 解密为空，已跳过远端邮件删除",
            acc.email
        ));
        return Ok(0);
    }
    let site_pw = decrypt_optional_secret(db, &state.config.encrypted_site_password);
    let effective_proxy = resolve_effective_cf_proxy(db, state.config.proxy_id, None)?;
    let (client, verified_url) =
        build_verified_cf_http_client(&state.config.worker_url, effective_proxy.as_ref(), 20)?;

    delete_remote_cf_temp_mails_with_client(
        &client,
        &verified_url,
        &jwt,
        &site_pw,
        remote_ids,
        &logger,
        &acc.email,
    )
    .await
}

// ======================== `.mdbak` 全量加密备份导出与跨机还原 ========================

pub fn export_portable_state_json(db: &Database) -> Result<Option<String>, String> {
    let st = load_cf_state(db);
    let has_any = !st.config.worker_url.trim().is_empty()
        || !st.config.default_domain.trim().is_empty()
        || !st.addresses.is_empty();
    if !has_any {
        return Ok(None);
    }

    let portable = PortableCfTempMailState {
        config: PortableCfTempMailConfig {
            worker_url: st.config.worker_url,
            default_domain: st.config.default_domain,
            available_domains: st.config.available_domains,
            site_password: decrypt_optional_secret(db, &st.config.encrypted_site_password),
            admin_password: decrypt_optional_secret(db, &st.config.encrypted_admin_password),
            enable_prefix: st.config.enable_prefix,
            default_prefix: st.config.default_prefix,
            proxy_id: st.config.proxy_id,
        },
        addresses: st
            .addresses
            .into_iter()
            .map(|a| PortableCfTempMailAddress {
                id: a.id,
                email: a.email,
                domain: a.domain,
                jwt: decrypt_optional_secret(db, &a.encrypted_jwt),
                note: a.note,
                created_at: a.created_at,
            })
            .collect(),
        suppressed_desk_emails: st.suppressed_desk_emails,
    };

    let json_s = serde_json::to_string(&portable)
        .map_err(|e| format!("序列化 Cloudflare 临时邮备份状态失败: {e}"))?;
    Ok(Some(json_s))
}

pub fn import_portable_state_json(
    db: &Database,
    json_str: &str,
    proxy_id_map: &HashMap<i64, i64>,
) -> Result<(), String> {
    let portable: PortableCfTempMailState = serde_json::from_str(json_str)
        .map_err(|e| format!("解析 Cloudflare 临时邮备份状态失败: {e}"))?;

    let enc_site = if portable.config.site_password.trim().is_empty() {
        String::new()
    } else {
        db.cipher().encrypt_text(portable.config.site_password.trim())?
    };
    let enc_admin = if portable.config.admin_password.trim().is_empty() {
        String::new()
    } else {
        db.cipher()
            .encrypt_text(portable.config.admin_password.trim())?
    };
    let remapped_proxy = portable
        .config
        .proxy_id
        .and_then(|old_pid| proxy_id_map.get(&old_pid).copied().or(Some(old_pid)));

    let mut addresses = Vec::with_capacity(portable.addresses.len());
    for a in portable.addresses {
        if a.email.trim().is_empty() || a.jwt.trim().is_empty() {
            continue;
        }
        let enc_jwt = db.cipher().encrypt_text(a.jwt.trim())?;
        addresses.push(PersistedCfTempMailAddress {
            id: if a.id.trim().is_empty() {
                format!("cf_{}", &Uuid::new_v4().simple().to_string()[..12])
            } else {
                a.id
            },
            email: a.email.trim().to_ascii_lowercase(),
            domain: normalize_domain_name(&a.domain),
            encrypted_jwt: enc_jwt,
            note: a.note,
            created_at: a.created_at,
        });
    }

    let _guard = cf_state_lock()
        .lock()
        .map_err(|_| "Cloudflare 临时邮状态锁异常".to_string())?;
    let persisted = PersistedCfTempMailState {
        config: PersistedCfTempMailConfig {
            worker_url: portable.config.worker_url,
            default_domain: portable.config.default_domain,
            available_domains: portable.config.available_domains,
            encrypted_site_password: enc_site,
            encrypted_admin_password: enc_admin,
            enable_prefix: portable.config.enable_prefix,
            default_prefix: portable.config.default_prefix,
            proxy_id: remapped_proxy,
        },
        addresses,
        suppressed_desk_emails: portable.suppressed_desk_emails,
    };
    save_cf_state(db, &persisted)
}

pub fn clear_all_cf_temp_mail_state(
    db: &Database,
    paths: Option<&AppPaths>,
    keep_emails: &HashSet<String>,
) -> Result<(), String> {
    {
        let _guard = cf_state_lock()
            .lock()
            .map_err(|_| "Cloudflare 临时邮状态锁异常".to_string())?;
        save_cf_state(db, &PersistedCfTempMailState::default())?;
    }
    if let Some(p) = paths {
        let orphan_ids: Vec<i64> = db
            .list_accounts()
            .unwrap_or_default()
            .into_iter()
            .filter(|a| {
                is_cf_temp_mail_account(a)
                    && !keep_emails.contains(&a.email.trim().to_ascii_lowercase())
            })
            .filter_map(|a| a.account_id)
            .collect();
        if !orphan_ids.is_empty() {
            let _ = db.delete_accounts(&orphan_ids, &p.eml_dir);
        }
    }
    let _ = cleanup_empty_cf_temp_mail_group(db);
    Ok(())
}
