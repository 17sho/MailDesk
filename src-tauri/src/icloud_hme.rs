use crate::config::{AppLogger, AppPaths};
use crate::db::Database;
use crate::domain::{
    AccountStatus, EmailAccount, ParsedMailMessage, ProtocolType, ProxyConfig, SecurityMode,
};
use crate::enterprise::{run_automation_for_messages, save_eml_atomic};
use crate::mail_parser::{
    extract_action_links, extract_matches, html_to_text, parse_raw_email,
    prepare_email_web_document,
};
use crate::net_proxy::build_http_client;
use crate::plugins;
use crate::protocols_mail::test_imap_connection;
use chrono::{DateTime, Duration as ChronoDuration, Local, Utc};
use lru::LruCache;
use regex::Regex;
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, CONTENT_TYPE, COOKIE, ORIGIN, REFERER, SET_COOKIE, USER_AGENT};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use url::Url;
use uuid::Uuid;

const ICLOUD_HME_STATE_KEY: &str = "icloud_hme_state_v1";
const CLIENT_BUILD_NUMBER: &str = "2206Hotfix11";
const MAILWS_BUILD_NUMBER: &str = "2536Project32";
const MAILWS_MASTERING_NUMBER: &str = "2536B20";
#[cfg(target_os = "macos")]
const DESKTOP_CHROME_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Safari/605.1.15";
#[cfg(not(target_os = "macos"))]
const DESKTOP_CHROME_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const LOGIN_WINDOW_LABEL: &str = "icloud-hme-login";
pub const ICLOUD_HME_GROUP_NAME: &str = "iCloud 隐藏别名";
pub const ICLOUD_HME_OAUTH_PROVIDER: &str = "icloud_hme";

const LIMIT_KEYWORDS: &[&str] = &[
    "limit",
    "exceeded",
    "maximum",
    "too many",
    "quota",
    "cannot create",
    "unavailable",
    "try again later",
    "rate limit",
    "throttle",
    "429",
    "已达上限",
    "超过限制",
];

// ======================== 持久化与视图数据结构 ========================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredHmeAlias {
    pub email: String,
    #[serde(default)]
    pub anonymous_id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_true")]
    pub active: bool,
    #[serde(default)]
    pub created_at: String,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredHmeAccount {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub real_email: String,
    #[serde(default)]
    pub icloud_email: String,
    #[serde(default)]
    pub forward_to_email: String,
    #[serde(default)]
    pub forward_to_emails: Vec<String>,
    #[serde(default = "default_icloud_host")]
    pub host: String,
    /// 使用 MailDesk DPAPI + AES-256-GCM 加密的 Cookie JSON 字典
    pub encrypted_cookies: String,
    #[serde(default)]
    pub cookie_count: usize,
    /// 账号独占的 WebView2 隔离目录 ID（多账号互不串号，且保留 Apple 信任设备状态）
    #[serde(default)]
    pub webview_profile_id: String,
    #[serde(default = "default_active_status")]
    pub status: String,
    #[serde(default)]
    pub alias_total: usize,
    #[serde(default)]
    pub alias_active: usize,
    #[serde(default)]
    pub last_validated: Option<String>,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    pub created_at: String,
}

fn default_icloud_host() -> String {
    "icloud.com".to_string()
}

fn default_active_status() -> String {
    "active".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ICloudHmeSchedulerConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_interval_minutes")]
    pub interval_minutes: u32,
    #[serde(default = "default_count_per_account")]
    pub count_per_account: u32,
    #[serde(default)]
    pub label_prefix: String,
}

fn default_interval_minutes() -> u32 {
    65
}

fn default_count_per_account() -> u32 {
    4
}

impl Default for ICloudHmeSchedulerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_minutes: 65,
            count_per_account: 4,
            label_prefix: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedHmeState {
    #[serde(default)]
    accounts: HashMap<String, StoredHmeAccount>,
    /// 每个账号的云端 + 本地合并别名缓存（key = account_id）
    #[serde(default)]
    aliases_by_account: HashMap<String, Vec<StoredHmeAlias>>,
    #[serde(default)]
    scheduler_config: ICloudHmeSchedulerConfig,
    #[serde(default)]
    scheduler_total_created: usize,
    #[serde(default)]
    scheduler_last_round_at: Option<String>,
    #[serde(default)]
    scheduler_last_summary: String,
    /// 用户在主账号列表中手动删除的 HME 虚拟账号邮箱忽略集（防止对账时自动复活）
    #[serde(default)]
    suppressed_desk_emails: HashSet<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ICloudHmeAccountView {
    pub id: String,
    pub name: String,
    pub real_email: String,
    pub icloud_email: String,
    pub forward_to_email: String,
    pub forward_to_emails: Vec<String>,
    pub host: String,
    pub status: String,
    pub alias_total: usize,
    pub alias_active: usize,
    pub last_validated: Option<String>,
    pub last_error: Option<String>,
    pub friendly_error: String,
    pub cookie_count: usize,
    pub bound_maildesk_account_id: Option<i64>,
    pub bound_maildesk_idle: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ICloudHmeAliasView {
    pub email: String,
    pub anonymous_id: String,
    pub label: String,
    pub active: bool,
    pub created_at: String,
    pub account_id: String,
    pub account_name: String,
    pub account_email: String,
    pub mail_count: usize,
    pub unread_count: usize,
    pub latest_code: String,
    pub latest_subject: String,
    pub latest_received_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ICloudHmeAliasMailItem {
    pub message_id: i64,
    pub account_id: i64,
    pub account_email: String,
    pub folder: String,
    pub subject: String,
    pub sender: String,
    pub received_at: String,
    pub codes: Vec<String>,
    pub links: Vec<String>,
    pub preview: String,
    pub is_read: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ICloudHmeSchedulerStatus {
    pub running: bool,
    pub config: ICloudHmeSchedulerConfig,
    pub total_created: usize,
    pub last_round_at: Option<String>,
    pub next_round_at: Option<String>,
    pub last_round_summary: String,
    pub recent_logs: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ICloudHmeWorkspaceSnapshot {
    pub accounts: Vec<ICloudHmeAccountView>,
    pub aliases: Vec<ICloudHmeAliasView>,
    pub scheduler: ICloudHmeSchedulerStatus,
    pub login_in_progress: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ICloudHmeUpsertOutcome {
    /// "add" | "renew"
    pub action: String,
    pub account: ICloudHmeAccountView,
    pub synced_aliases: usize,
    pub snapshot: ICloudHmeWorkspaceSnapshot,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ICloudHmeBatchCreateItem {
    pub account_id: String,
    pub account_name: String,
    pub email: Option<String>,
    pub label: String,
    pub ok: bool,
    pub hit_limit: bool,
    pub error: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ICloudHmeBatchCreateOutcome {
    pub created_count: usize,
    pub failed_count: usize,
    pub hit_limit: bool,
    pub items: Vec<ICloudHmeBatchCreateItem>,
    pub snapshot: ICloudHmeWorkspaceSnapshot,
}

// ======================== 运行时控制器 ========================

#[derive(Debug, Clone)]
pub struct RecentMailwsSyncEntry {
    pub synced_at: Instant,
    pub total_fetched: usize,
    pub total_inserted: usize,
    pub remaining_by_aid: HashMap<i64, (usize, usize)>,
    pub idle_detail: String,
}

pub struct ICloudHmeRuntime {
    state_lock: Mutex<()>,
    pub login_active: AtomicBool,
    pub login_seq: AtomicU64,
    pub scheduler_running: AtomicBool,
    scheduler_stop_tx: Mutex<Option<tokio::sync::watch::Sender<bool>>>,
    next_round_at: Mutex<Option<String>>,
    recent_logs: Mutex<Vec<String>>,
    /// 每个 iCloud+ 主账号的异步拉信互斥锁，使 121 个别名并发取件时只请求一次 Apple mailws
    mailws_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// 最近一次成功拉取 mailws 的时间与按别名归属的新邮件统计
    mailws_recent_sync: Mutex<HashMap<String, RecentMailwsSyncEntry>>,
    alive_recent_probe: Mutex<HashMap<String, (Instant, Result<String, String>)>>,
    /// 已检查过确认无需重复拉取的邮件 GUID（LRU 容量上限 8192，防止常驻内存无限增长）
    seen_non_alias_guids: Mutex<LruCache<String, ()>>,
    /// 联动拉取已绑定真实转发接收邮箱的 15 秒冷却时间戳（key = 真实接收邮箱 account_id）
    pub fwd_recent_sync: Mutex<HashMap<i64, Instant>>,
}

static GLOBAL_HME_RUNTIME: OnceLock<Arc<ICloudHmeRuntime>> = OnceLock::new();

pub fn register_global_runtime(rt: Arc<ICloudHmeRuntime>) {
    let _ = GLOBAL_HME_RUNTIME.set(rt);
}

pub fn global_runtime() -> Arc<ICloudHmeRuntime> {
    GLOBAL_HME_RUNTIME
        .get_or_init(|| Arc::new(ICloudHmeRuntime::new()))
        .clone()
}

impl Default for ICloudHmeRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl ICloudHmeRuntime {
    pub fn new() -> Self {
        Self {
            state_lock: Mutex::new(()),
            login_active: AtomicBool::new(false),
            login_seq: AtomicU64::new(0),
            scheduler_running: AtomicBool::new(false),
            scheduler_stop_tx: Mutex::new(None),
            next_round_at: Mutex::new(None),
            recent_logs: Mutex::new(Vec::new()),
            mailws_locks: Mutex::new(HashMap::new()),
            mailws_recent_sync: Mutex::new(HashMap::new()),
            alive_recent_probe: Mutex::new(HashMap::new()),
            seen_non_alias_guids: Mutex::new(LruCache::new(NonZeroUsize::new(8192).unwrap())),
            fwd_recent_sync: Mutex::new(HashMap::new()),
        }
    }

    /// 停止后台定时自动创建别名调度器（供应用退出与热更新重启统一销毁调用）
    pub fn stop_scheduler(&self) {
        if let Ok(mut guard) = self.scheduler_stop_tx.lock() {
            if let Some(tx) = guard.take() {
                let _ = tx.send(true);
            }
        }
        self.scheduler_running.store(false, Ordering::SeqCst);
        if let Ok(mut next_guard) = self.next_round_at.lock() {
            *next_guard = None;
        }
    }

    /// 检查并抢占真实转发接收邮箱的 15 秒联动拉取冷却窗口
    pub fn try_claim_forwarding_sync(&self, real_account_id: i64) -> bool {
        if real_account_id <= 0 {
            return false;
        }
        let now = Instant::now();
        if let Ok(mut guard) = self.fwd_recent_sync.lock() {
            if let Some(&last_ts) = guard.get(&real_account_id) {
                if now.duration_since(last_ts) < Duration::from_secs(15) {
                    return false;
                }
            }
            if guard.len() >= 64 {
                guard.retain(|_, ts| now.duration_since(*ts) < Duration::from_secs(15));
            }
            guard.insert(real_account_id, now);
            return true;
        }
        false
    }

    pub fn account_mailws_lock(&self, hme_account_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut guard = self.mailws_locks.lock().unwrap();
        if !guard.contains_key(hme_account_id) && guard.len() >= 64 {
            guard.retain(|_, arc| Arc::strong_count(arc) > 1);
        }
        guard
            .entry(hme_account_id.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    pub fn push_log(&self, logger: &AppLogger, msg: &str) {
        let ts = Local::now().format("%H:%M:%S");
        let line = format!("[{ts}] {msg}");
        logger.info(&format!("[iCloud HME] {msg}"));
        if let Ok(mut guard) = self.recent_logs.lock() {
            guard.push(line);
            if guard.len() > 80 {
                let drain = guard.len() - 80;
                guard.drain(0..drain);
            }
        }
    }
}

// ======================== 工具与解析函数 ========================

pub fn normalize_icloud_host(host: &str) -> String {
    let trimmed = host.trim().to_ascii_lowercase();
    let parsed_host = if trimmed.contains("://") {
        Url::parse(&trimmed)
            .ok()
            .and_then(|u| u.host_str().map(|s| s.to_string()))
            .unwrap_or(trimmed)
    } else {
        trimmed
    };
    if parsed_host == "icloud.com.cn" || parsed_host.ends_with(".icloud.com.cn") {
        "icloud.com.cn".to_string()
    } else {
        "icloud.com".to_string()
    }
}

pub fn is_limit_error(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    LIMIT_KEYWORDS.iter().any(|kw| lower.contains(kw))
}

pub fn friendly_icloud_error(raw: Option<&str>) -> String {
    let Some(err) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return String::new();
    };
    let lower = err.to_ascii_lowercase();
    if lower.contains("icloud+") || err.contains("尚未开通 iCloud+") {
        return "未开通 iCloud+ 订阅".to_string();
    }
    if lower.contains("421")
        || lower.contains("401")
        || lower.contains("403")
        || lower.contains("expired")
        || lower.contains("invalid")
        || lower.contains("session")
        || lower.contains("cookie")
        || err.contains("未登录")
    {
        return "Cookie 已过期，请点击「一键续期」重新登录".to_string();
    }
    if is_limit_error(err) {
        return "当前小时创建配额已满，请稍后再试".to_string();
    }
    err.chars().take(72).collect()
}

pub fn parse_cookie_input(raw: &str) -> Result<HashMap<String, String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Cookie 内容为空，请使用弹窗登录或粘贴有效 Cookie".to_string());
    }

    if trimmed.starts_with('{') {
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed) {
            let mut out = HashMap::new();
            for (k, v) in map {
                let key = k.trim().to_string();
                let val = match v {
                    Value::String(s) => s.trim().to_string(),
                    other => other.to_string().trim_matches('"').trim().to_string(),
                };
                if !key.is_empty() && !val.is_empty() {
                    out.insert(key, val);
                }
            }
            if !out.is_empty() {
                return Ok(out);
            }
        }
    }

    // 同时支持 Chrome EditThisCookie / Cookie-Editor 导出的 JSON 数组格式 `[{name, value}, ...]`
    if trimmed.starts_with('[') {
        if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(trimmed) {
            let mut out = HashMap::new();
            for item in arr {
                if let Some(obj) = item.as_object() {
                    let name = obj
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let val = obj
                        .get("value")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    if !name.is_empty() && !val.is_empty() {
                        out.insert(name, val);
                    }
                }
            }
            if !out.is_empty() {
                return Ok(out);
            }
        }
    }

    let mut cookies = HashMap::new();
    let stripped = trimmed
        .strip_prefix("Cookie:")
        .or_else(|| trimmed.strip_prefix("cookie:"))
        .unwrap_or(trimmed)
        .trim();

    for part in stripped.split(';') {
        let part = part.trim();
        if let Some((k, v)) = part.split_once('=') {
            let name = k.trim();
            let value = v.trim();
            if !name.is_empty() && !value.is_empty() {
                cookies.insert(name.to_string(), value.to_string());
            }
        }
    }

    if cookies.is_empty() {
        return Err(
            "无法解析 Cookie 格式，请粘贴 Header String（name=value; ...）或 JSON 格式".to_string(),
        );
    }
    Ok(cookies)
}

fn encrypt_cookies_map(db: &Database, cookies: &HashMap<String, String>) -> Result<String, String> {
    let raw = serde_json::to_string(cookies)
        .map_err(|e| format!("序列化 iCloud Cookie 失败: {e}"))?;
    db.cipher().encrypt_text(&raw)
}

fn decrypt_cookies_map(db: &Database, encrypted: &str) -> Result<HashMap<String, String>, String> {
    if encrypted.trim().is_empty() {
        return Err("账号 Cookie 为空，请点击一键续期".to_string());
    }
    let plain = db.cipher().decrypt_text(encrypted)?;
    serde_json::from_str::<HashMap<String, String>>(&plain)
        .map_err(|e| format!("解析已解密的 iCloud Cookie 失败: {e}"))
}

fn derive_icloud_email(apple_id: &str, primary_email: &str) -> String {
    let primary = primary_email.trim();
    let aid = apple_id.trim();
    for candidate in [primary, aid] {
        let lower = candidate.to_ascii_lowercase();
        if lower.ends_with("@icloud.com")
            || lower.ends_with("@me.com")
            || lower.ends_with("@mac.com")
        {
            return candidate.to_string();
        }
    }
    if !primary.is_empty() {
        return primary.to_string();
    }
    aid.to_string()
}

fn format_hme_timestamp(val: Option<&Value>) -> String {
    let Some(v) = val else {
        return String::new();
    };
    if let Some(n) = v.as_i64() {
        // Apple createTimestamp 通常是毫秒时间戳
        let dt_opt = if n > 10_000_000_000 {
            DateTime::from_timestamp_millis(n)
        } else if n > 0 {
            DateTime::from_timestamp(n, 0)
        } else {
            None
        };
        if let Some(dt) = dt_opt {
            return dt.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string();
        }
    }
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        if let Ok(n) = trimmed.parse::<i64>() {
            return format_hme_timestamp(Some(&json!(n)));
        }
        if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
            return dt.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string();
        }
        return trimmed.chars().take(16).collect();
    }
    String::new()
}

// ======================== 纯 Rust iCloud HME 协议客户端 ========================

#[derive(Debug, Clone)]
pub struct ValidatedICloudIdentity {
    pub dsid: String,
    pub apple_id: String,
    pub primary_email: String,
    pub full_name: String,
    pub service_url: String,
    pub mailws_host: Option<String>,
}

pub struct ICloudHmeClient {
    pub cookies: HashMap<String, String>,
    pub host: String,
    http: reqwest::Client,
    service_url: Option<String>,
    identity: Option<ValidatedICloudIdentity>,
}

impl ICloudHmeClient {
    pub fn new(
        cookies: HashMap<String, String>,
        host: &str,
        proxy: Option<&ProxyConfig>,
    ) -> Result<Self, String> {
        let http = build_http_client(proxy, 20)?;
        Ok(Self {
            cookies,
            host: normalize_icloud_host(host),
            http,
            service_url: None,
            identity: None,
        })
    }

    fn setup_url(&self) -> String {
        if self.host == "icloud.com.cn" {
            "https://setup.icloud.com.cn/setup/ws/1".to_string()
        } else {
            "https://setup.icloud.com/setup/ws/1".to_string()
        }
    }

    fn origin(&self) -> String {
        format!("https://www.{}", self.host)
    }

    fn build_apple_url(raw_url: &str) -> Result<Url, String> {
        let mut parsed =
            Url::parse(raw_url).map_err(|e| format!("iCloud 服务地址无效 ({raw_url}): {e}"))?;
        {
            let mut pairs = parsed.query_pairs_mut();
            pairs.append_pair("clientBuildNumber", CLIENT_BUILD_NUMBER);
            pairs.append_pair("clientMasteringNumber", CLIENT_BUILD_NUMBER);
        }
        Ok(parsed)
    }

    fn cookie_header_value(&self) -> String {
        let mut pairs: Vec<String> = self
            .cookies
            .iter()
            .filter(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
            .map(|(k, v)| format!("{}={}", k.trim(), v.trim()))
            .collect();
        pairs.sort();
        pairs.join("; ")
    }

    fn absorb_set_cookies(&mut self, headers: &HeaderMap) {
        for raw in headers.get_all(SET_COOKIE) {
            if let Ok(text) = raw.to_str() {
                if let Some(first_seg) = text.split(';').next() {
                    if let Some((k, v)) = first_seg.split_once('=') {
                        let name = k.trim();
                        let val = v.trim();
                        if !name.is_empty() && !val.is_empty() && val != "deleted" && val != "\"\"" {
                            self.cookies.insert(name.to_string(), val.to_string());
                        }
                    }
                }
            }
        }
    }

    async fn request_json(
        &mut self,
        method: Method,
        raw_url: &str,
        body_json: Option<Value>,
        max_attempts: usize,
    ) -> Result<Value, String> {
        let full_url = Self::build_apple_url(raw_url)?;
        let is_maildomainws = full_url
            .host_str()
            .map(|h| h.to_ascii_lowercase().contains("maildomainws"))
            .unwrap_or(false);
        let content_type = if is_maildomainws {
            "text/plain;charset=UTF-8"
        } else {
            "application/json"
        };
        let body_str = body_json.map(|v| v.to_string());
        let retry_delays_ms = [900u64, 2200, 4200];
        let mut last_err = String::new();

        for attempt in 0..max_attempts.max(1) {
            let mut headers = HeaderMap::new();
            if let Ok(v) = HeaderValue::from_str(&self.origin()) {
                headers.insert(ORIGIN, v);
            }
            if let Ok(v) = HeaderValue::from_str(&format!("{}/", self.origin())) {
                headers.insert(REFERER, v);
            }
            headers.insert(
                ACCEPT,
                HeaderValue::from_static("application/json, text/plain, */*"),
            );
            headers.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
            headers.insert(USER_AGENT, HeaderValue::from_static(DESKTOP_CHROME_UA));
            if let Ok(cookie_val) = HeaderValue::from_str(&self.cookie_header_value()) {
                headers.insert(COOKIE, cookie_val);
            }

            let mut req = self.http.request(method.clone(), full_url.clone()).headers(headers);
            if let Some(ref payload) = body_str {
                req = req.body(payload.clone());
            }

            match req.send().await {
                Ok(resp) => {
                    let status = resp.status();
                    self.absorb_set_cookies(resp.headers());
                    let text = resp.text().await.unwrap_or_default();
                    if !status.is_success() {
                        let snippet: String = text.chars().take(200).collect();
                        last_err = format!("HTTP {}: {}", status.as_u16(), snippet);
                        if matches!(status.as_u16(), 401 | 403 | 421) {
                            return Err(last_err);
                        }
                        if attempt + 1 < max_attempts {
                            let wait = retry_delays_ms[attempt.min(retry_delays_ms.len() - 1)];
                            tokio::time::sleep(Duration::from_millis(wait)).await;
                            continue;
                        }
                        return Err(last_err);
                    }
                    if text.trim().is_empty() {
                        return Ok(json!({}));
                    }
                    return serde_json::from_str::<Value>(&text)
                        .map_err(|e| format!("解析 iCloud 响应 JSON 失败: {e}"));
                }
                Err(e) => {
                    last_err = format!("网络请求失败: {e}");
                    if attempt + 1 < max_attempts {
                        let wait = retry_delays_ms[attempt.min(retry_delays_ms.len() - 1)];
                        tokio::time::sleep(Duration::from_millis(wait)).await;
                        continue;
                    }
                }
            }
        }
        Err(if last_err.is_empty() {
            "请求 iCloud 服务失败".to_string()
        } else {
            last_err
        })
    }

    pub async fn validate_session(&mut self) -> Result<ValidatedICloudIdentity, String> {
        let url = format!("{}/validate", self.setup_url());
        let data = self.request_json(Method::POST, &url, None, 2).await?;

        let ds_info = data.get("dsInfo").and_then(Value::as_object);
        let dsid = ds_info
            .and_then(|d| d.get("dsid"))
            .map(|v| v.to_string().trim_matches('"').to_string())
            .unwrap_or_default();
        let mut apple_id = ds_info
            .and_then(|d| {
                d.get("appleId")
                    .or_else(|| d.get("primaryEmail"))
                    .or_else(|| d.get("appleIdEmail"))
            })
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let mut primary_email = ds_info
            .and_then(|d| {
                d.get("iCloudAppleIdAlias")
                    .filter(|v| v.as_str().map(|s| s.contains('@')).unwrap_or(false))
                    .or_else(|| d.get("primaryEmail"))
                    .or_else(|| d.get("appleId"))
            })
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if !primary_email.contains("@icloud.com") {
            if let Some(aliases_arr) = ds_info
                .and_then(|d| d.get("appleIdAliases"))
                .and_then(Value::as_array)
            {
                if let Some(ic) = aliases_arr
                    .iter()
                    .filter_map(Value::as_str)
                    .find(|s| {
                        let l = s.to_ascii_lowercase();
                        l.ends_with("@icloud.com") || l.ends_with("@me.com")
                    })
                {
                    primary_email = ic.trim().to_string();
                }
            }
        }
        let full_name = ds_info
            .and_then(|d| d.get("fullName").or_else(|| d.get("name")))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();

        if apple_id.is_empty() {
            for fallback_key in ["aosappleid", "appleId", "dsid"] {
                if let Some(v) = self.cookies.get(fallback_key) {
                    if !v.trim().is_empty() {
                        apple_id = v.trim().to_string();
                        break;
                    }
                }
            }
        }

        let service_url = data
            .get("webservices")
            .and_then(|w| w.get("premiummailsettings"))
            .and_then(|p| p.get("url"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .trim_end_matches('/')
            .to_string();

        if service_url.is_empty() {
            if !apple_id.is_empty() {
                return Err(format!(
                    "已识别 Apple ID ({apple_id})，但该账号尚未开通 iCloud+ 订阅，无法使用隐藏邮件别名（Hide My Email）"
                ));
            }
            return Err(
                "iCloud 会话无效或 Cookie 已过期，请重新登录 iCloud（并确保账号已开通 iCloud+）"
                    .to_string(),
            );
        }

        let mailws_host = find_mailws_host_in_payload(&data)
            .or_else(|| derive_mailws_host_from_hme_url(&service_url));

        let identity = ValidatedICloudIdentity {
            dsid,
            apple_id,
            primary_email,
            full_name,
            service_url: service_url.clone(),
            mailws_host,
        };
        self.service_url = Some(service_url);
        self.identity = Some(identity.clone());
        Ok(identity)
    }

    async fn ensure_service_url(&mut self) -> Result<String, String> {
        if let Some(ref url) = self.service_url {
            return Ok(url.clone());
        }
        let id = self.validate_session().await?;
        Ok(id.service_url)
    }

    pub async fn list_aliases(&mut self) -> Result<Vec<StoredHmeAlias>, String> {
        let (aliases, _fwd, _fwd_list, _ic) = self.list_aliases_with_meta().await?;
        Ok(aliases)
    }

    pub async fn list_aliases_with_meta(
        &mut self,
    ) -> Result<(Vec<StoredHmeAlias>, String, Vec<String>, Option<String>), String> {
        let base = self.ensure_service_url().await?;
        let url = format!("{base}/v2/hme/list");
        let resp = self.request_json(Method::GET, &url, None, 3).await?;
        let aliases = parse_apple_alias_list(&resp);
        let (forward_to, forward_to_emails, discovered_icloud) = parse_apple_forward_meta(&resp);
        Ok((aliases, forward_to, forward_to_emails, discovered_icloud))
    }

    pub async fn update_forward_to(&mut self, forward_to_email: &str) -> Result<(), String> {
        let target = forward_to_email.trim();
        if target.is_empty() || !target.contains('@') {
            return Err("目标转发邮箱地址格式无效".to_string());
        }
        let base = self.ensure_service_url().await?;
        let url = format!("{base}/v1/hme/updateForwardTo");
        let resp = self
            .request_json(
                Method::POST,
                &url,
                Some(json!({ "forwardToEmail": target })),
                2,
            )
            .await?;
        if resp.get("success").and_then(Value::as_bool) != Some(true) {
            let err_msg = extract_apple_error(&resp);
            return Err(format!("切换隐藏邮件别名转发邮箱失败: {err_msg}"));
        }
        Ok(())
    }

    pub async fn generate_candidate(&mut self) -> Result<String, String> {
        let base = self.ensure_service_url().await?;
        let url = format!("{base}/v1/hme/generate");
        let resp = self.request_json(Method::POST, &url, None, 2).await?;
        if resp.get("success").and_then(Value::as_bool) == Some(false) {
            let err_msg = extract_apple_error(&resp);
            return Err(format!("生成候选别名失败: {err_msg}"));
        }
        let hme_val = resp.get("result").and_then(|r| r.get("hme"));
        let candidate = match hme_val {
            Some(Value::String(s)) => s.trim().to_string(),
            Some(Value::Object(obj)) => obj
                .get("hme")
                .or_else(|| obj.get("email"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string(),
            _ => String::new(),
        };
        if candidate.is_empty() || !candidate.contains('@') {
            return Err("iCloud 未返回有效的候选隐藏邮箱地址".to_string());
        }
        Ok(candidate)
    }

    pub async fn reserve_candidate(
        &mut self,
        hme: &str,
        label: &str,
    ) -> Result<StoredHmeAlias, String> {
        let base = self.ensure_service_url().await?;
        let url = format!("{base}/v1/hme/reserve");
        let final_label = if label.trim().is_empty() {
            format!("MailDesk {}", Local::now().format("%Y-%m-%d %H:%M"))
        } else {
            label.trim().to_string()
        };
        let payload = json!({
            "hme": hme,
            "label": final_label,
            "note": "Created by MailDesk iCloud HME Plugin"
        });
        let resp = self
            .request_json(Method::POST, &url, Some(payload), 2)
            .await?;
        if resp.get("success").and_then(Value::as_bool) == Some(false) {
            let err_msg = extract_apple_error(&resp);
            return Err(format!("保留隐藏邮箱别名失败: {err_msg}"));
        }
        let hme_obj = resp
            .get("result")
            .and_then(|r| r.get("hme"))
            .and_then(Value::as_object);
        let email = hme_obj
            .and_then(|o| o.get("hme").or_else(|| o.get("email")))
            .and_then(Value::as_str)
            .unwrap_or(hme)
            .trim()
            .to_ascii_lowercase();
        let anonymous_id = hme_obj
            .and_then(|o| o.get("anonymousId").or_else(|| o.get("id")))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let created_at = hme_obj
            .and_then(|o| o.get("createTimestamp").or_else(|| o.get("createdAt")))
            .map(|v| format_hme_timestamp(Some(v)))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| Local::now().format("%Y-%m-%d %H:%M").to_string());

        Ok(StoredHmeAlias {
            email,
            anonymous_id,
            label: final_label,
            active: true,
            created_at,
        })
    }

    pub async fn create_alias(
        &mut self,
        label: &str,
        max_retries: usize,
    ) -> Result<StoredHmeAlias, String> {
        let mut last_err = String::new();
        for attempt in 0..max_retries.max(1) {
            if attempt > 0 {
                self.service_url = None;
                tokio::time::sleep(Duration::from_millis(1000)).await;
            }
            let candidate = match self.generate_candidate().await {
                Ok(c) => c,
                Err(e) => {
                    last_err = e;
                    if is_limit_error(&last_err) {
                        return Err(last_err);
                    }
                    continue;
                }
            };
            match self.reserve_candidate(&candidate, label).await {
                Ok(created) => return Ok(created),
                Err(e) => {
                    last_err = e;
                    if is_limit_error(&last_err) {
                        return Err(last_err);
                    }
                }
            }
        }
        Err(if last_err.is_empty() {
            "创建隐藏邮件别名失败".to_string()
        } else {
            last_err
        })
    }

    pub async fn set_alias_active(
        &mut self,
        anonymous_id: &str,
        active: bool,
    ) -> Result<(), String> {
        if anonymous_id.trim().is_empty() {
            return Err("该别名缺少云端 anonymousId，请先点击「同步云端别名」".to_string());
        }
        let base = self.ensure_service_url().await?;
        let action = if active { "reactivate" } else { "deactivate" };
        let url = format!("{base}/v1/hme/{action}");
        let resp = self
            .request_json(
                Method::POST,
                &url,
                Some(json!({ "anonymousId": anonymous_id.trim() })),
                2,
            )
            .await?;
        if resp.get("success").and_then(Value::as_bool) == Some(false) {
            return Err(extract_apple_error(&resp));
        }
        Ok(())
    }

    pub async fn delete_alias(&mut self, anonymous_id: &str) -> Result<(), String> {
        if anonymous_id.trim().is_empty() {
            return Err("该别名缺少云端 anonymousId，请先点击「同步云端别名」".to_string());
        }
        let base = self.ensure_service_url().await?;
        let del_url = format!("{base}/v1/hme/delete");
        let payload = json!({ "anonymousId": anonymous_id.trim() });

        let direct_ok = match self
            .request_json(Method::POST, &del_url, Some(payload.clone()), 2)
            .await
        {
            Ok(resp) => resp.get("success").and_then(Value::as_bool) != Some(false),
            Err(_) => false,
        };
        if direct_ok {
            return Ok(());
        }

        // Apple 活跃别名通常需要先停用（deactivate）才能彻底删除（delete）
        let deact_url = format!("{base}/v1/hme/deactivate");
        let _ = self
            .request_json(Method::POST, &deact_url, Some(payload.clone()), 2)
            .await;
        let resp = self
            .request_json(Method::POST, &del_url, Some(payload), 2)
            .await?;
        if resp.get("success").and_then(Value::as_bool) == Some(false) {
            return Err(format!("删除别名失败: {}", extract_apple_error(&resp)));
        }
        Ok(())
    }

    // ---- iCloud Webmail (mailws JSON-RPC + Raw RFC822 免密直连收信) ----

    pub async fn ensure_mailws_session(&mut self) -> Result<(String, String), String> {
        let id = match self.identity.clone() {
            Some(existing) => existing,
            None => self.validate_session().await?,
        };
        let host = id.mailws_host.ok_or_else(|| {
            "该 Apple ID 尚未在 iCloud 中开启邮件收件箱功能，请先在网页版 icloud.com/mail 激活一次 iCloud 邮箱".to_string()
        })?;
        if id.dsid.trim().is_empty() {
            return Err("未能从 iCloud 会话获取 dsid".to_string());
        }
        Ok((host, id.dsid))
    }

    pub async fn mailws_rpc(
        &mut self,
        mail_host: &str,
        dsid: &str,
        client_id: &str,
        path: &str,
        method_name: &str,
        params: Option<Value>,
    ) -> Result<Value, String> {
        let mut url = Url::parse(&format!("https://{mail_host}{path}"))
            .map_err(|e| format!("构造 iCloud Mail 地址失败: {e}"))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("clientBuildNumber", MAILWS_BUILD_NUMBER);
            qp.append_pair("clientMasteringNumber", MAILWS_MASTERING_NUMBER);
            qp.append_pair("clientId", client_id);
            qp.append_pair("dsid", dsid);
        }

        let mut rpc_obj = serde_json::Map::new();
        rpc_obj.insert("jsonrpc".to_string(), json!("2.0"));
        rpc_obj.insert(
            "id".to_string(),
            json!(format!("{}/1", Utc::now().timestamp_millis())),
        );
        rpc_obj.insert("method".to_string(), json!(method_name));
        if let Some(p) = params {
            rpc_obj.insert("params".to_string(), p);
        }
        rpc_obj.insert("userStats".to_string(), json!({}));
        rpc_obj.insert("systemStats".to_string(), json!([0, 0, 0, 0]));
        let rpc_body = Value::Object(rpc_obj).to_string();

        let mut last_err = String::new();
        for attempt in 0..3 {
            let mut headers = HeaderMap::new();
            if let Ok(v) = HeaderValue::from_str(&self.origin()) {
                headers.insert(ORIGIN, v);
            }
            if let Ok(v) = HeaderValue::from_str(&format!("{}/mail/", self.origin())) {
                headers.insert(REFERER, v);
            }
            headers.insert(
                ACCEPT,
                HeaderValue::from_static("application/json, text/plain, */*"),
            );
            headers.insert(
                CONTENT_TYPE,
                HeaderValue::from_static("text/plain;charset=UTF-8"),
            );
            headers.insert(USER_AGENT, HeaderValue::from_static(DESKTOP_CHROME_UA));
            if let Ok(cv) = HeaderValue::from_str(&self.cookie_header_value()) {
                headers.insert(COOKIE, cv);
            }

            match self
                .http
                .post(url.clone())
                .headers(headers)
                .body(rpc_body.clone())
                .send()
                .await
            {
                Ok(resp) => {
                    let status = resp.status();
                    let had_set_cookie = resp.headers().contains_key(SET_COOKIE);
                    self.absorb_set_cookies(resp.headers());
                    let text = resp.text().await.unwrap_or_default();
                    if !status.is_success() {
                        last_err = format!(
                            "iCloud Mail HTTP {}: {}",
                            status.as_u16(),
                            text.chars().take(200).collect::<String>()
                        );
                        if attempt < 2 && had_set_cookie {
                            continue;
                        }
                        return Err(last_err);
                    }
                    match serde_json::from_str::<Value>(&text) {
                        Ok(parsed) => return unwrap_mailws_rpc(parsed),
                        Err(e) => {
                            last_err = format!(
                                "解析 iCloud Mail JSON 失败: {e} ({})",
                                text.chars().take(120).collect::<String>()
                            );
                            if attempt < 2 && had_set_cookie {
                                continue;
                            }
                        }
                    }
                }
                Err(e) => {
                    last_err = format!("连接 iCloud Mail 服务失败: {e}");
                    if attempt < 2 {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        continue;
                    }
                }
            }
        }
        Err(last_err)
    }

    /// 预热 iCloud Webmail 会话以吸收 X-APPLE-WEBAUTH-WM 等专属 Cookie，并尝试发现主 @icloud.com 邮箱地址
    pub async fn warmup_mailws_preference(
        &mut self,
        mail_host: &str,
        dsid: &str,
        client_id: &str,
    ) -> Option<String> {
        let payload = self
            .mailws_rpc(
                mail_host,
                dsid,
                client_id,
                "/wm/preference",
                "list",
                Some(json!({
                    "locale": "zh-cn",
                    "timeZone": "Asia/Shanghai"
                })),
            )
            .await
            .ok()?;

        let mut objs = Vec::new();
        collect_all_json_objects(&payload, &mut objs, 0);
        for obj in objs {
            if let Some(emails) = obj.get("emails").and_then(Value::as_array) {
                for em_entry in emails {
                    let addr = match em_entry {
                        Value::String(s) => s.trim().to_ascii_lowercase(),
                        Value::Object(m) => {
                            first_json_str(m, &["address", "email", "emailAddress"])
                                .to_ascii_lowercase()
                        }
                        _ => String::new(),
                    };
                    if addr.ends_with("@icloud.com")
                        || addr.ends_with("@me.com")
                        || addr.ends_with("@mac.com")
                    {
                        return Some(addr);
                    }
                }
            }
        }
        None
    }

    pub async fn fetch_mailws_raw_rfc822(
        &mut self,
        mail_host: &str,
        dsid: &str,
        client_id: &str,
        message_guid: &str,
    ) -> Result<Vec<u8>, String> {
        let mut url = Url::parse(&format!("https://{mail_host}/wm/message"))
            .map_err(|e| format!("构造邮件原件地址失败: {e}"))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("clientBuildNumber", MAILWS_BUILD_NUMBER);
            qp.append_pair("clientMasteringNumber", MAILWS_MASTERING_NUMBER);
            qp.append_pair("clientId", client_id);
            qp.append_pair("dsid", dsid);
            qp.append_pair("guid", message_guid);
        }

        let mut headers = HeaderMap::new();
        if let Ok(v) = HeaderValue::from_str(&self.origin()) {
            headers.insert(ORIGIN, v);
        }
        if let Ok(v) = HeaderValue::from_str(&format!("{}/mail/", self.origin())) {
            headers.insert(REFERER, v);
        }
        headers.insert(ACCEPT, HeaderValue::from_static("*/*"));
        headers.insert(USER_AGENT, HeaderValue::from_static(DESKTOP_CHROME_UA));
        if let Ok(cv) = HeaderValue::from_str(&self.cookie_header_value()) {
            headers.insert(COOKIE, cv);
        }

        let resp = self
            .http
            .get(url)
            .headers(headers)
            .send()
            .await
            .map_err(|e| format!("下载 iCloud 邮件原件失败: {e}"))?;
        let status = resp.status();
        self.absorb_set_cookies(resp.headers());
        if !status.is_success() {
            return Err(format!("下载邮件原件 HTTP {}", status.as_u16()));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("读取邮件原件字节流失败: {e}"))?;
        if bytes.is_empty() {
            return Err("邮件原件内容为空".to_string());
        }
        // 校验返回内容确实是 RFC822 邮件头而非 JSON 错误体
        let trimmed_start = bytes
            .iter()
            .copied()
            .skip_while(|b| b.is_ascii_whitespace())
            .next();
        if matches!(trimmed_start, Some(b'{') | Some(b'[')) {
            return Err("iCloud /wm/message GET 返回了 JSON 而非 RFC822 原件".to_string());
        }
        Ok(bytes.to_vec())
    }
}

pub fn find_mailws_host_in_payload(val: &Value) -> Option<String> {
    fn extract_host_from_str(s: &str) -> Option<String> {
        let lower_s = s.to_ascii_lowercase();
        if !lower_s.contains("mailws.") || lower_s.contains("maildomainws.") {
            return None;
        }
        if let Ok(parsed) = Url::parse(s) {
            if let Some(h) = parsed.host_str() {
                let h_low = h.to_ascii_lowercase();
                if h_low.contains("mailws.") && !h_low.contains("maildomainws.") {
                    return Some(h_low);
                }
            }
        }
        let clean = s
            .trim()
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .split('/')
            .next()
            .unwrap_or("")
            .split(':')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if clean.contains("mailws.") && !clean.contains("maildomainws.") {
            Some(clean)
        } else {
            None
        }
    }

    if let Some(obj) = val.as_object() {
        if let Some(mail_url) = obj
            .get("webservices")
            .and_then(|w| w.get("mail"))
            .and_then(|m| m.get("url"))
            .and_then(Value::as_str)
        {
            if let Some(h) = extract_host_from_str(mail_url) {
                return Some(h);
            }
        }
        for v in obj.values() {
            if let Some(h) = find_mailws_host_in_payload(v) {
                return Some(h);
            }
        }
    } else if let Some(arr) = val.as_array() {
        for item in arr {
            if let Some(h) = find_mailws_host_in_payload(item) {
                return Some(h);
            }
        }
    } else if let Some(s) = val.as_str() {
        return extract_host_from_str(s);
    }
    None
}

pub fn derive_mailws_host_from_hme_url(service_url: &str) -> Option<String> {
    let host = if let Ok(u) = Url::parse(service_url) {
        u.host_str().map(|s| s.to_ascii_lowercase())
    } else {
        Some(service_url.trim().to_ascii_lowercase())
    }?;
    if host.contains("maildomainws") {
        Some(host.replace("maildomainws", "mailws"))
    } else {
        None
    }
}

fn unwrap_mailws_rpc(resp: Value) -> Result<Value, String> {
    let Some(obj) = resp.as_object() else {
        return Err("iCloud Mail 响应不是有效 JSON 对象".to_string());
    };
    if let Some(err) = obj.get("error").filter(|v| !v.is_null()) {
        return Err(format!("iCloud Mail 接口返回错误: {err}"));
    }
    if let Some(res) = obj.get("result").filter(|v| !v.is_null()) {
        if let Some(res_obj) = res.as_object() {
            if let Some(inner_err) = res_obj.get("error").filter(|v| !v.is_null()) {
                return Err(format!("iCloud Mail 业务错误: {inner_err}"));
            }
            if let Some(code) = res_obj.get("errorCode").and_then(Value::as_i64) {
                if code != 0 {
                    let msg = res_obj
                        .get("errorMessage")
                        .or_else(|| res_obj.get("reason"))
                        .and_then(Value::as_str)
                        .unwrap_or("CoreMail error");
                    return Err(format!("iCloud Mail 错误 ({code}): {msg}"));
                }
            }
        }
        return Ok(res.clone());
    }
    if let Some(arr) = obj.get("responses").and_then(Value::as_array) {
        if let Some(first) = arr.first().and_then(Value::as_object) {
            if let Some(inner_err) = first.get("error").filter(|v| !v.is_null()) {
                return Err(format!("iCloud Mail 接口返回错误: {inner_err}"));
            }
            if let Some(st) = first.get("status").and_then(Value::as_i64) {
                if st != 0 && st != 200 {
                    return Err(format!("iCloud Mail RPC 状态异常: {st}"));
                }
            }
            for k in ["result", "response", "data"] {
                if let Some(v) = first.get(k).filter(|v| !v.is_null()) {
                    return Ok(v.clone());
                }
            }
        }
    }
    Ok(resp)
}

fn extract_apple_error(resp: &Value) -> String {
    if let Some(err) = resp.get("error") {
        if let Some(s) = err.as_str() {
            return s.to_string();
        }
        if let Some(obj) = err.as_object() {
            if let Some(msg) = obj
                .get("errorMessage")
                .or_else(|| obj.get("message"))
                .and_then(Value::as_str)
            {
                let code = obj
                    .get("errorCode")
                    .map(|c| c.to_string())
                    .unwrap_or_default();
                return if code.is_empty() {
                    msg.to_string()
                } else {
                    format!("{msg} (code {code})")
                };
            }
        }
    }
    "unknown error".to_string()
}

pub fn parse_apple_alias_list(resp: &Value) -> Vec<StoredHmeAlias> {
    fn find_dict_array(v: &Value, depth: usize) -> Option<&Vec<Value>> {
        if depth > 4 {
            return None;
        }
        match v {
            Value::Array(arr) if arr.first().map(Value::is_object).unwrap_or(false) => Some(arr),
            Value::Object(map) => {
                for child in map.values() {
                    if let Some(found) = find_dict_array(child, depth + 1) {
                        return Some(found);
                    }
                }
                None
            }
            _ => None,
        }
    }

    let raw_list = resp
        .get("result")
        .and_then(|r| r.get("hmeEmails"))
        .and_then(Value::as_array)
        .or_else(|| find_dict_array(resp, 0));

    let Some(items) = raw_list else {
        return Vec::new();
    };

    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let meta = obj.get("metaData").and_then(Value::as_object);
        let email = obj
            .get("hme")
            .or_else(|| obj.get("email"))
            .or_else(|| obj.get("alias"))
            .or_else(|| obj.get("address"))
            .or_else(|| meta.and_then(|m| m.get("hme")))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if email.is_empty() || !email.contains('@') {
            continue;
        }
        let anonymous_id = obj
            .get("anonymousId")
            .or_else(|| obj.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let label = obj
            .get("label")
            .or_else(|| meta.and_then(|m| m.get("label")))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let state_str = obj
            .get("state")
            .or_else(|| obj.get("status"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let active_flag = obj.get("active").and_then(Value::as_bool).unwrap_or(true)
            && obj.get("isActive").and_then(Value::as_bool).unwrap_or(true)
            && !matches!(state_str.as_str(), "inactive" | "deleted");
        let created_at = format_hme_timestamp(
            obj.get("createTimestamp").or_else(|| obj.get("createdAt")),
        );

        out.push(StoredHmeAlias {
            email,
            anonymous_id,
            label,
            active: active_flag,
            created_at,
        });
    }
    out.sort_by(|a, b| b.active.cmp(&a.active).then_with(|| a.email.cmp(&b.email)));
    out
}

fn normalize_forward_to_candidates(candidates: &[String], active_forward_to: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in candidates {
        let clean = raw.trim().to_ascii_lowercase();
        if !clean.is_empty() && clean.contains('@') && !out.contains(&clean) {
            out.push(clean);
        }
    }
    let active_clean = active_forward_to.trim().to_ascii_lowercase();
    if !active_clean.is_empty() && active_clean.contains('@') && !out.contains(&active_clean) {
        out.push(active_clean);
    }
    out
}

/// 从 Apple `/v2/hme/list` 响应中提取当前隐藏别名的目标转发邮箱 (`forwardToEmail` / `selectedForwardTo`)、
/// 完整候选转发邮箱数组 (`forwardToEmails`，去重保序且确保非空 `forward_to` 包含在其中) 与可用的 `@icloud.com` 主邮箱
pub fn parse_apple_forward_meta(resp: &Value) -> (String, Vec<String>, Option<String>) {
    let result_obj = resp.get("result").and_then(Value::as_object).or_else(|| resp.as_object());
    let mut forward_to = String::new();
    let mut forward_to_emails: Vec<String> = Vec::new();
    let mut discovered_icloud: Option<String> = None;

    if let Some(obj) = result_obj {
        for k in ["selectedForwardTo", "forwardToEmail", "forwardTo"] {
            if let Some(s) = obj.get(k).and_then(Value::as_str) {
                let clean = s.trim().to_ascii_lowercase();
                if clean.contains('@') {
                    forward_to = clean;
                    break;
                }
            }
        }
        if let Some(arr) = obj
            .get("forwardToEmails")
            .or_else(|| obj.get("forwardToEmailList"))
            .and_then(Value::as_array)
        {
            for item in arr {
                let cand = match item {
                    Value::String(s) => s.trim().to_ascii_lowercase(),
                    Value::Object(m) => {
                        first_json_str(m, &["email", "address", "value", "id"])
                            .to_ascii_lowercase()
                    }
                    _ => String::new(),
                };
                if !cand.is_empty() && cand.contains('@') && !forward_to_emails.contains(&cand) {
                    forward_to_emails.push(cand);
                }
            }
        }
        if !forward_to.is_empty() && !forward_to_emails.contains(&forward_to) {
            forward_to_emails.push(forward_to.clone());
        }
        if !forward_to.is_empty()
            && (forward_to.ends_with("@icloud.com")
                || forward_to.ends_with("@me.com")
                || forward_to.ends_with("@mac.com"))
        {
            discovered_icloud = Some(forward_to.clone());
        }
        if discovered_icloud.is_none() {
            for cand in &forward_to_emails {
                if cand.ends_with("@icloud.com")
                    || cand.ends_with("@me.com")
                    || cand.ends_with("@mac.com")
                {
                    discovered_icloud = Some(cand.clone());
                    break;
                }
            }
        }
    }
    (forward_to, forward_to_emails, discovered_icloud)
}

// ======================== 状态读写与邮件聚合 ========================

fn load_hme_state(db: &Database) -> PersistedHmeState {
    db.get_setting::<PersistedHmeState>(ICLOUD_HME_STATE_KEY)
        .ok()
        .flatten()
        .unwrap_or_default()
}

fn save_hme_state(db: &Database, state: &PersistedHmeState) -> Result<(), String> {
    db.set_setting(ICLOUD_HME_STATE_KEY, state)
}

fn merge_cloud_and_local_aliases(
    cloud: Vec<StoredHmeAlias>,
    existing: &[StoredHmeAlias],
) -> Vec<StoredHmeAlias> {
    let mut seen: HashSet<String> = cloud.iter().map(|a| a.email.to_ascii_lowercase()).collect();
    let mut merged = cloud;
    // 若本地刚创建的别名因 Apple 云端缓存延迟（数秒）暂未出现在 list 中，予以保留（Patch #16）
    for loc in existing {
        if loc.anonymous_id.is_empty() && seen.insert(loc.email.to_ascii_lowercase()) {
            merged.push(loc.clone());
        }
    }
    merged.sort_by(|a, b| b.active.cmp(&a.active).then_with(|| a.email.cmp(&b.email)));
    merged
}

#[derive(Default)]
struct AliasMailStats {
    mail_count: usize,
    unread_count: usize,
    latest_code: String,
    latest_subject: String,
    latest_received_at: String,
}

fn extract_emails_from_recipient_fields(
    catch_all: &str,
    recipients_json: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    let push_addr = |raw: &str, dest: &mut Vec<String>| {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some((_, inside)) = trimmed.rsplit_once('<') {
            let clean = inside.trim_end_matches('>').trim().to_ascii_lowercase();
            if clean.contains('@') {
                dest.push(clean);
                return;
            }
        }
        let clean = trimmed
            .trim_matches(|c: char| c == '"' || c == '\'' || c == '<' || c == '>')
            .to_ascii_lowercase();
        if clean.contains('@') {
            dest.push(clean);
        }
    };

    if !catch_all.trim().is_empty() {
        push_addr(catch_all, &mut out);
    }
    if let Ok(arr) = serde_json::from_str::<Vec<String>>(recipients_json) {
        for item in arr {
            push_addr(&item, &mut out);
        }
    }
    out
}

fn collect_alias_mail_stats(
    db: &Database,
    alias_set: &HashSet<String>,
) -> HashMap<String, AliasMailStats> {
    let mut map: HashMap<String, AliasMailStats> = HashMap::new();
    if alias_set.is_empty() {
        return map;
    }
    let Ok(conn) = db.read_conn() else {
        return map;
    };
    let Ok(mut stmt) = conn.prepare(
        "SELECT m.subject, m.recipients_json, m.catch_all_recipient,
                COALESCE(m.received_at, m.created_at) AS ts,
                m.matched_values_json, m.is_read,
                LOWER(COALESCE(a.email, ''))
         FROM messages m
         LEFT JOIN accounts a ON a.id = m.account_id
         ORDER BY COALESCE(m.received_at, m.created_at) DESC, m.id DESC
         LIMIT 8000",
    ) else {
        return map;
    };

    let Ok(rows) = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0).unwrap_or_default(),
            row.get::<_, String>(1).unwrap_or_default(),
            row.get::<_, String>(2).unwrap_or_default(),
            row.get::<_, String>(3).unwrap_or_default(),
            row.get::<_, String>(4).unwrap_or_default(),
            row.get::<_, i64>(5).unwrap_or(0) != 0,
            row.get::<_, String>(6).unwrap_or_default(),
        ))
    }) else {
        return map;
    };

    for row in rows.flatten() {
        let (subject, recipients_json, catch_all, ts, matched_json, is_read, owner_email) = row;
        let mut addrs = extract_emails_from_recipient_fields(&catch_all, &recipients_json);
        if !owner_email.is_empty() && alias_set.contains(&owner_email) {
            addrs.push(owner_email);
        }
        let mut hit_in_msg = HashSet::new();
        for addr in addrs {
            if alias_set.contains(&addr) && hit_in_msg.insert(addr.clone()) {
                let entry = map.entry(addr).or_default();
                entry.mail_count += 1;
                if !is_read {
                    entry.unread_count += 1;
                }
                if entry.latest_received_at.is_empty() {
                    entry.latest_received_at = ts.clone();
                    entry.latest_subject = subject.clone();
                }
                if entry.latest_code.is_empty() {
                    if let Ok(codes) = serde_json::from_str::<Vec<String>>(&matched_json) {
                        if let Some(first) = codes.into_iter().find(|c| !c.trim().is_empty()) {
                            entry.latest_code = first;
                        }
                    }
                }
            }
        }
    }
    map
}

fn build_account_view(
    acc: &StoredHmeAccount,
    maildesk_accounts: &[EmailAccount],
) -> ICloudHmeAccountView {
    let real_lower = acc.real_email.trim().to_ascii_lowercase();
    let icloud_lower = acc.icloud_email.trim().to_ascii_lowercase();
    let fwd_lower = acc.forward_to_email.trim().to_ascii_lowercase();
    let bound = maildesk_accounts.iter().find(|m| {
        if is_icloud_hme_alias_account(m) {
            return false;
        }
        let em = m.email.trim().to_ascii_lowercase();
        (!icloud_lower.is_empty() && em == icloud_lower)
            || (!real_lower.is_empty() && em == real_lower)
            || (!fwd_lower.is_empty() && em == fwd_lower)
    });

    ICloudHmeAccountView {
        id: acc.id.clone(),
        name: acc.name.clone(),
        real_email: acc.real_email.clone(),
        icloud_email: acc.icloud_email.clone(),
        forward_to_email: acc.forward_to_email.clone(),
        forward_to_emails: normalize_forward_to_candidates(
            &acc.forward_to_emails,
            &acc.forward_to_email,
        ),
        host: acc.host.clone(),
        status: acc.status.clone(),
        alias_total: acc.alias_total,
        alias_active: acc.alias_active,
        last_validated: acc.last_validated.clone(),
        last_error: acc.last_error.clone(),
        friendly_error: if acc.status == "error" {
            friendly_icloud_error(acc.last_error.as_deref())
        } else {
            String::new()
        },
        cookie_count: acc.cookie_count,
        bound_maildesk_account_id: bound.and_then(|b| b.account_id),
        bound_maildesk_idle: bound.map(|b| b.realtime_idle).unwrap_or(false),
        created_at: acc.created_at.clone(),
    }
}

pub fn get_icloud_hme_workspace(
    db: &Database,
    runtime: &ICloudHmeRuntime,
) -> ICloudHmeWorkspaceSnapshot {
    let state = load_hme_state(db);
    let maildesk_accounts = db.list_accounts().unwrap_or_default();

    let mut accounts: Vec<ICloudHmeAccountView> = state
        .accounts
        .values()
        .map(|a| build_account_view(a, &maildesk_accounts))
        .collect();
    accounts.sort_by(|a, b| {
        (a.status != "active")
            .cmp(&(b.status != "active"))
            .then_with(|| a.created_at.cmp(&b.created_at))
    });

    let mut alias_set = HashSet::new();
    for list in state.aliases_by_account.values() {
        for item in list {
            alias_set.insert(item.email.to_ascii_lowercase());
        }
    }
    let mail_stats = collect_alias_mail_stats(db, &alias_set);

    let mut aliases = Vec::with_capacity(alias_set.len());
    for acc_view in &accounts {
        if let Some(list) = state.aliases_by_account.get(&acc_view.id) {
            for item in list {
                let stats = mail_stats.get(&item.email.to_ascii_lowercase());
                aliases.push(ICloudHmeAliasView {
                    email: item.email.clone(),
                    anonymous_id: item.anonymous_id.clone(),
                    label: item.label.clone(),
                    active: item.active,
                    created_at: item.created_at.clone(),
                    account_id: acc_view.id.clone(),
                    account_name: acc_view.name.clone(),
                    account_email: if !acc_view.icloud_email.is_empty() {
                        acc_view.icloud_email.clone()
                    } else {
                        acc_view.real_email.clone()
                    },
                    mail_count: stats.map(|s| s.mail_count).unwrap_or(0),
                    unread_count: stats.map(|s| s.unread_count).unwrap_or(0),
                    latest_code: stats.map(|s| s.latest_code.clone()).unwrap_or_default(),
                    latest_subject: stats.map(|s| s.latest_subject.clone()).unwrap_or_default(),
                    latest_received_at: stats
                        .map(|s| s.latest_received_at.clone())
                        .unwrap_or_default(),
                });
            }
        }
    }

    let next_round_at = runtime
        .next_round_at
        .lock()
        .ok()
        .and_then(|g| g.clone());
    let recent_logs = runtime
        .recent_logs
        .lock()
        .ok()
        .map(|g| g.clone())
        .unwrap_or_default();

    ICloudHmeWorkspaceSnapshot {
        accounts,
        aliases,
        scheduler: ICloudHmeSchedulerStatus {
            running: runtime.scheduler_running.load(Ordering::SeqCst),
            config: state.scheduler_config,
            total_created: state.scheduler_total_created,
            last_round_at: state.scheduler_last_round_at,
            next_round_at,
            last_round_summary: state.scheduler_last_summary,
            recent_logs,
        },
        login_in_progress: runtime.login_active.load(Ordering::SeqCst),
    }
}

fn resolve_hme_proxy(db: &Database) -> Option<ProxyConfig> {
    let settings = db.load_enterprise_settings();
    if !settings.proxy_fetch_enabled {
        return None;
    }
    db.list_proxies()
        .ok()
        .and_then(|list| list.into_iter().find(|p| p.enabled))
}

// ======================== Upsert / 校验 / 续期核心逻辑 ========================

async fn persist_validated_account(
    db: &Database,
    runtime: &ICloudHmeRuntime,
    logger: &AppLogger,
    preferred_name: &str,
    host: &str,
    cookies: HashMap<String, String>,
    identity: ValidatedICloudIdentity,
    fetched_aliases: Vec<StoredHmeAlias>,
    forward_to_email: String,
    forward_to_emails: Vec<String>,
    discovered_icloud_email: Option<String>,
    target_account_id: Option<&str>,
    webview_profile_id: Option<String>,
) -> Result<ICloudHmeUpsertOutcome, String> {
    let real_email = if !identity.apple_id.is_empty() {
        identity.apple_id.clone()
    } else {
        identity.primary_email.clone()
    };
    if real_email.trim().is_empty() {
        return Err("未能从 iCloud 会话识别 Apple ID 邮箱".to_string());
    }
    let mut icloud_email = derive_icloud_email(&identity.apple_id, &identity.primary_email);
    if icloud_email.is_empty() {
        if let Some(disc) = discovered_icloud_email {
            icloud_email = disc;
        }
    }
    let encrypted_cookies = encrypt_cookies_map(db, &cookies)?;
    let cookie_count = cookies.len();
    let normalized_host = normalize_icloud_host(host);
    let now_iso = Utc::now().to_rfc3339();

    let (action, saved_id) = {
        let _guard = runtime
            .state_lock
            .lock()
            .map_err(|_| "iCloud HME 状态锁异常".to_string())?;
        let mut state = load_hme_state(db);

        // 优先匹配指定续期账号 ID，其次按 Apple ID / iCloud 邮箱自动查重（Patch #13）
        let real_lower = real_email.trim().to_ascii_lowercase();
        let icloud_lower = icloud_email.trim().to_ascii_lowercase();
        let matched_id = target_account_id
            .and_then(|tid| state.accounts.contains_key(tid).then(|| tid.to_string()))
            .or_else(|| {
                state
                    .accounts
                    .values()
                    .find(|acc| {
                        let r = acc.real_email.trim().to_ascii_lowercase();
                        let ic = acc.icloud_email.trim().to_ascii_lowercase();
                        (!r.is_empty() && r == real_lower)
                            || (!ic.is_empty() && ic == real_lower)
                            || (!icloud_lower.is_empty()
                                && (r == icloud_lower || ic == icloud_lower))
                    })
                    .map(|a| a.id.clone())
            });

        if let Some(existing_id) = matched_id {
            let prev_aliases = state
                .aliases_by_account
                .get(&existing_id)
                .cloned()
                .unwrap_or_default();
            let merged = merge_cloud_and_local_aliases(fetched_aliases, &prev_aliases);
            let active_cnt = merged.iter().filter(|a| a.active).count();
            let total_cnt = merged.len();

            if let Some(acc) = state.accounts.get_mut(&existing_id) {
                if !preferred_name.trim().is_empty() {
                    acc.name = preferred_name.trim().to_string();
                } else if acc.name.trim().is_empty() {
                    acc.name = real_email.clone();
                }
                acc.real_email = real_email.clone();
                if acc.icloud_email.trim().is_empty() || !icloud_email.is_empty() {
                    acc.icloud_email = icloud_email;
                }
                if !forward_to_email.trim().is_empty() {
                    acc.forward_to_email = forward_to_email;
                }
                if !forward_to_emails.is_empty() {
                    acc.forward_to_emails = normalize_forward_to_candidates(
                        &forward_to_emails,
                        &acc.forward_to_email,
                    );
                } else {
                    acc.forward_to_emails = normalize_forward_to_candidates(
                        &acc.forward_to_emails,
                        &acc.forward_to_email,
                    );
                }
                acc.host = normalized_host;
                acc.encrypted_cookies = encrypted_cookies;
                acc.cookie_count = cookie_count;
                if let Some(pid) = webview_profile_id {
                    if !pid.is_empty() {
                        acc.webview_profile_id = pid;
                    }
                }
                acc.status = "active".to_string();
                acc.alias_total = total_cnt;
                acc.alias_active = active_cnt;
                acc.last_validated = Some(now_iso.clone());
                acc.updated_at = Some(now_iso);
                acc.last_error = None;
            }
            if !icloud_lower.is_empty() {
                state.suppressed_desk_emails.remove(&icloud_lower);
            }
            for al in &merged {
                let low = al.email.trim().to_ascii_lowercase();
                if !low.is_empty() {
                    state.suppressed_desk_emails.remove(&low);
                }
            }
            state.aliases_by_account.insert(existing_id.clone(), merged);
            save_hme_state(db, &state)?;
            runtime.push_log(
                logger,
                &format!("账号已续期并同步云端别名: {real_email} ({total_cnt} 个别名)"),
            );
            ("renew".to_string(), existing_id)
        } else {
            let new_id = format!(
                "hme_{}",
                &Uuid::new_v4().simple().to_string()[..8]
            );
            // 名称留空时自动取 Apple ID 邮箱名作为账号名称（Patch #14）
            let final_name = if preferred_name.trim().is_empty() {
                real_email.clone()
            } else {
                preferred_name.trim().to_string()
            };
            let active_cnt = fetched_aliases.iter().filter(|a| a.active).count();
            let total_cnt = fetched_aliases.len();
            let profile_id = webview_profile_id
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("prof_{}", &Uuid::new_v4().simple().to_string()[..8]));

            let normalized_fwd_list =
                normalize_forward_to_candidates(&forward_to_emails, &forward_to_email);
            let record = StoredHmeAccount {
                id: new_id.clone(),
                name: final_name,
                real_email: real_email.clone(),
                icloud_email,
                forward_to_email,
                forward_to_emails: normalized_fwd_list,
                host: normalized_host,
                encrypted_cookies,
                cookie_count,
                webview_profile_id: profile_id,
                status: "active".to_string(),
                alias_total: total_cnt,
                alias_active: active_cnt,
                last_validated: Some(now_iso.clone()),
                last_error: None,
                updated_at: Some(now_iso.clone()),
                created_at: now_iso,
            };
            if !icloud_lower.is_empty() {
                state.suppressed_desk_emails.remove(&icloud_lower);
            }
            for al in &fetched_aliases {
                let low = al.email.trim().to_ascii_lowercase();
                if !low.is_empty() {
                    state.suppressed_desk_emails.remove(&low);
                }
            }
            state.accounts.insert(new_id.clone(), record);
            state
                .aliases_by_account
                .insert(new_id.clone(), fetched_aliases);
            save_hme_state(db, &state)?;
            runtime.push_log(
                logger,
                &format!("已新增 iCloud+ 账号: {real_email} ({total_cnt} 个别名)"),
            );
            ("add".to_string(), new_id)
        }
    };

    let snapshot = get_icloud_hme_workspace(db, runtime);
    let account = snapshot
        .accounts
        .iter()
        .find(|a| a.id == saved_id)
        .cloned()
        .ok_or_else(|| "读取已保存的 iCloud 账号失败".to_string())?;
    let synced_aliases = account.alias_total;

    Ok(ICloudHmeUpsertOutcome {
        action,
        account,
        synced_aliases,
        snapshot,
    })
}

/// 手动粘贴 Cookie Header String / JSON 新增或续期（先内存校验成功再写回，绝不覆盖有效旧会话 — Patch #10/#13）
pub async fn upsert_icloud_hme_cookie(
    db: &Database,
    runtime: &ICloudHmeRuntime,
    logger: &AppLogger,
    name: &str,
    cookie_input: &str,
    host: &str,
    target_account_id: Option<&str>,
) -> Result<ICloudHmeUpsertOutcome, String> {
    let cookies = parse_cookie_input(cookie_input)?;
    let proxy = resolve_hme_proxy(db);
    let primary_host = normalize_icloud_host(host);
    let fallback_host = if primary_host == "icloud.com.cn" {
        "icloud.com"
    } else {
        "icloud.com.cn"
    };

    let mut client = ICloudHmeClient::new(cookies.clone(), &primary_host, proxy.as_ref())?;
    let (used_host, identity) = match client.validate_session().await {
        Ok(id) => (primary_host, id),
        Err(first_err) => {
            if first_err.contains("尚未开通 iCloud+") {
                return Err(first_err);
            }
            // 自动尝试另一区域（防止用户选错全球区 / 中国区）
            let mut alt_client =
                ICloudHmeClient::new(cookies, fallback_host, proxy.as_ref())?;
            match alt_client.validate_session().await {
                Ok(id) => {
                    client = alt_client;
                    (fallback_host.to_string(), id)
                }
                Err(_) => return Err(first_err),
            }
        }
    };

    let (aliases, forward_to, forward_to_emails, discovered_ic) =
        client.list_aliases_with_meta().await.unwrap_or_default();
    persist_validated_account(
        db,
        runtime,
        logger,
        name,
        &used_host,
        client.cookies,
        identity,
        aliases,
        forward_to,
        forward_to_emails,
        discovered_ic,
        target_account_id,
        None,
    )
    .await
}

// ======================== 应用内原生 WebView 弹窗登录自动抓包 / 续期 ========================

/// 为 macOS WKWebView (`WKWebsiteDataStore.dataStoreForIdentifier`) 从 `profile_id` 派生稳定唯一的 16 字节 RFC4122 UUID 标识
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn derive_webview_profile_identifier(profile_id: &str) -> [u8; 16] {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(b"maildesk-icloud-hme-profile:");
    hasher.update(profile_id.trim().as_bytes());
    let digest = hasher.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    bytes
}

pub async fn login_icloud_hme_webview(
    app: AppHandle,
    paths: AppPaths,
    db: Database,
    runtime: Arc<ICloudHmeRuntime>,
    logger: Arc<AppLogger>,
    preferred_name: String,
    host: String,
    target_account_id: Option<String>,
) -> Result<ICloudHmeUpsertOutcome, String> {
    // 若已有登录窗口打开，先将其关闭或替换会话序号
    let my_seq = runtime.login_seq.fetch_add(1, Ordering::SeqCst) + 1;
    runtime.login_active.store(true, Ordering::SeqCst);
    let _ = app.emit("icloud-hme-updated", ());

    if let Some(existing) = app.get_webview_window(LOGIN_WINDOW_LABEL) {
        let _ = existing.close();
        tokio::time::sleep(Duration::from_millis(350)).await;
    }

    let (profile_id, resolved_host, window_title) = {
        let state = load_hme_state(&db);
        if let Some(ref tid) = target_account_id {
            if let Some(acc) = state.accounts.get(tid) {
                let pid = if acc.webview_profile_id.trim().is_empty() {
                    format!("prof_{}", &Uuid::new_v4().simple().to_string()[..8])
                } else {
                    acc.webview_profile_id.clone()
                };
                let h = if host.trim().is_empty() {
                    acc.host.clone()
                } else {
                    normalize_icloud_host(&host)
                };
                let title = format!(
                    "iCloud 一键续期 — {} (登录成功后窗口将自动完成并关闭)",
                    acc.real_email
                );
                (pid, h, title)
            } else {
                (
                    format!("prof_{}", &Uuid::new_v4().simple().to_string()[..8]),
                    normalize_icloud_host(&host),
                    "登录 iCloud 添加隐藏邮件别名账号 (登录成功后将自动抓取并关闭)".to_string(),
                )
            }
        } else {
            (
                format!("prof_{}", &Uuid::new_v4().simple().to_string()[..8]),
                normalize_icloud_host(&host),
                "登录 iCloud 添加隐藏邮件别名账号 (登录成功后将自动抓取并关闭)".to_string(),
            )
        }
    };

    let profile_dir: PathBuf = paths.root.join("icloud_profiles").join(&profile_id);
    let _ = fs::create_dir_all(&profile_dir);

    let start_url_str = if resolved_host == "icloud.com.cn" {
        "https://www.icloud.com.cn/icloudplus/"
    } else {
        "https://www.icloud.com/icloudplus/"
    };
    let start_url =
        Url::parse(start_url_str).map_err(|e| format!("构造 iCloud 登录地址失败: {e}"))?;

    let hme_proxy = resolve_hme_proxy(&db);
    let local_socks_url =
        match crate::net_proxy::ensure_local_webview_socks5_bridge(hme_proxy.as_ref()) {
            Ok(u) => u,
            Err(e) => {
                if runtime.login_seq.load(Ordering::SeqCst) == my_seq {
                    runtime.login_active.store(false, Ordering::SeqCst);
                    let _ = app.emit("icloud-hme-updated", ());
                }
                return Err(e);
            }
        };

    let app_for_build = app.clone();
    let profile_dir_clone = profile_dir.clone();
    let profile_id_for_build = profile_id.clone();
    let is_renewal = target_account_id.is_some();

    let build_res = tokio::task::spawn_blocking(move || -> Result<(), String> {
        let mut builder = WebviewWindowBuilder::new(
            &app_for_build,
            LOGIN_WINDOW_LABEL,
            WebviewUrl::External(start_url),
        )
        .title(&window_title)
        .inner_size(980.0, 720.0)
        .min_inner_size(760.0, 560.0)
        .center()
        .resizable(true)
        .focused(true)
        .user_agent(DESKTOP_CHROME_UA);

        #[cfg(windows)]
        {
            let _ = &profile_id_for_build;
            builder = builder.data_directory(profile_dir_clone);
        }
        #[cfg(target_os = "macos")]
        {
            let _ = &profile_dir_clone;
            builder = builder
                .profile_identifier(derive_webview_profile_identifier(&profile_id_for_build));
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = &profile_id_for_build;
            builder = builder.data_directory(profile_dir_clone);
        }

        if let Some(proxy_url) = local_socks_url {
            builder = builder.proxy_url(proxy_url);
        }

        let win = builder
            .build()
            .map_err(|e| format!("创建 iCloud 登录窗口失败: {e}"))?;

        // 续期模式下仅清理已过期的会话令牌 Cookie，保留 HSA-TRUST 信任设备 Cookie（免重复短信 2FA！）
        if is_renewal {
            if let Ok(all_cookies) = win.cookies() {
                for c in all_cookies {
                    let cname = c.name().to_ascii_uppercase();
                    if cname == "X-APPLE-WEBAUTH-TOKEN"
                        || cname == "X-APPLE-WEBAUTH-USER"
                        || cname == "X-APPLE-DS-WEB-SESSION-TOKEN"
                        || cname == "X-APPLE-WEBAUTH-VALIDATE"
                    {
                        let _ = win.delete_cookie(c);
                    }
                }
            }
        }
        let _ = win.set_focus();
        Ok(())
    })
    .await
    .map_err(|e| format!("启动 iCloud 登录窗口线程失败: {e}"))?;

    if let Err(e) = build_res {
        if runtime.login_seq.load(Ordering::SeqCst) == my_seq {
            runtime.login_active.store(false, Ordering::SeqCst);
            let _ = app.emit("icloud-hme-updated", ());
        }
        return Err(e);
    }

    runtime.push_log(
        &logger,
        &format!("已打开 iCloud 登录窗口 ({start_url_str})，等待完成登录与双重认证..."),
    );

    let proxy = hme_proxy;
    let started = std::time::Instant::now();
    let max_wait = Duration::from_secs(360);
    let mut last_probed_hash = String::new();
    let mut last_probe_at = std::time::Instant::now() - Duration::from_secs(30);

    let loop_result: Result<ICloudHmeUpsertOutcome, String> = async {
        loop {
            if runtime.login_seq.load(Ordering::SeqCst) != my_seq {
                return Err("当前登录流程已被新的登录请求替换".to_string());
            }
            if started.elapsed() > max_wait {
                if let Some(w) = app.get_webview_window(LOGIN_WINDOW_LABEL) {
                    let _ = w.close();
                }
                return Err("等待 iCloud 登录超时（6 分钟），请重新点击登录".to_string());
            }

            tokio::time::sleep(Duration::from_millis(1600)).await;

            let Some(win) = app.get_webview_window(LOGIN_WINDOW_LABEL) else {
                return Err("已关闭 iCloud 登录窗口".to_string());
            };

            let win_for_read = win.clone();
            let snapshot_res = tokio::task::spawn_blocking(move || {
                let current_url = win_for_read.url().ok().map(|u| u.to_string()).unwrap_or_default();
                let raw_cookies = win_for_read.cookies().unwrap_or_default();
                (current_url, raw_cookies)
            })
            .await;

            let Ok((current_url, raw_cookies)) = snapshot_res else {
                continue;
            };

            let mut cookie_map: HashMap<String, String> = HashMap::new();
            let mut saw_cn_domain = current_url.to_ascii_lowercase().contains("icloud.com.cn");

            for c in raw_cookies {
                let name = c.name().trim().to_string();
                let val = c.value().trim().to_string();
                if name.is_empty() || val.is_empty() {
                    continue;
                }
                let domain = c.domain().unwrap_or("").to_ascii_lowercase();
                let is_apple_domain = domain.is_empty()
                    || domain.contains("icloud.com")
                    || domain.contains("apple.com")
                    || domain.contains("appleid.com");
                if !is_apple_domain && !name.to_ascii_uppercase().starts_with("X-APPLE") {
                    continue;
                }
                if domain.contains("icloud.com.cn") && name.to_ascii_uppercase().starts_with("X-APPLE-WEBAUTH") {
                    saw_cn_domain = true;
                }
                match cookie_map.get(&name) {
                    Some(prev) if prev.len() >= val.len() => {}
                    _ => {
                        cookie_map.insert(name, val);
                    }
                }
            }

            // 检查关键认证 Cookie 是否已就绪
            let has_user = cookie_map.contains_key("X-APPLE-WEBAUTH-USER");
            let has_token = cookie_map.contains_key("X-APPLE-WEBAUTH-TOKEN")
                || cookie_map.contains_key("X-APPLE-DS-WEB-SESSION-TOKEN");
            let apple_cookie_cnt = cookie_map
                .keys()
                .filter(|k| k.to_ascii_uppercase().starts_with("X-APPLE"))
                .count();

            if !has_user || !has_token || apple_cookie_cnt < 3 {
                continue;
            }

            // 计算指纹，避免在 2FA 半途未完成时每秒重复打 validate 接口
            let mut sorted_keys: Vec<&String> = cookie_map
                .keys()
                .filter(|k| k.to_ascii_uppercase().starts_with("X-APPLE"))
                .collect();
            sorted_keys.sort();
            let mut hasher = Sha256::new();
            for k in sorted_keys {
                hasher.update(k.as_bytes());
                hasher.update(b"=");
                if let Some(v) = cookie_map.get(k) {
                    hasher.update(v.as_bytes());
                }
                hasher.update(b";");
            }
            let cur_hash = hex::encode(hasher.finalize());
            if cur_hash == last_probed_hash && last_probe_at.elapsed() < Duration::from_secs(7) {
                continue;
            }
            last_probed_hash = cur_hash;
            last_probe_at = std::time::Instant::now();

            let primary_host = if saw_cn_domain {
                "icloud.com.cn"
            } else {
                resolved_host.as_str()
            };
            let alt_host = if primary_host == "icloud.com.cn" {
                "icloud.com"
            } else {
                "icloud.com.cn"
            };

            let mut client =
                ICloudHmeClient::new(cookie_map.clone(), primary_host, proxy.as_ref())?;
            let validated = match client.validate_session().await {
                Ok(id) => Some((primary_host.to_string(), id, client)),
                Err(err) => {
                    if err.contains("尚未开通 iCloud+") {
                        let _ = win.close();
                        return Err(err);
                    }
                    let mut alt =
                        ICloudHmeClient::new(cookie_map, alt_host, proxy.as_ref())?;
                    match alt.validate_session().await {
                        Ok(id) => Some((alt_host.to_string(), id, alt)),
                        Err(alt_err) => {
                            if alt_err.contains("尚未开通 iCloud+") {
                                let _ = win.close();
                                return Err(alt_err);
                            }
                            None
                        }
                    }
                }
            };

            if let Some((final_host, identity, mut ok_client)) = validated {
                let (aliases, forward_to, forward_to_emails, discovered_ic) =
                    ok_client.list_aliases_with_meta().await.unwrap_or_default();
                let _ = win.close();
                return persist_validated_account(
                    &db,
                    &runtime,
                    &logger,
                    &preferred_name,
                    &final_host,
                    ok_client.cookies,
                    identity,
                    aliases,
                    forward_to,
                    forward_to_emails,
                    discovered_ic,
                    target_account_id.as_deref(),
                    Some(profile_id.clone()),
                )
                .await;
            }
        }
    }
    .await;

    if runtime.login_seq.load(Ordering::SeqCst) == my_seq {
        runtime.login_active.store(false, Ordering::SeqCst);
    }
    let _ = app.emit("icloud-hme-updated", ());
    loop_result
}

// ======================== 账号与别名日常管理接口 ========================

pub async fn validate_icloud_hme_account(
    db: &Database,
    runtime: &ICloudHmeRuntime,
    logger: &AppLogger,
    account_id: &str,
) -> Result<ICloudHmeWorkspaceSnapshot, String> {
    let (host, cookies) = {
        let state = load_hme_state(db);
        let acc = state
            .accounts
            .get(account_id)
            .ok_or_else(|| "找不到指定的 iCloud 账号".to_string())?;
        let cookies = decrypt_cookies_map(db, &acc.encrypted_cookies)?;
        (acc.host.clone(), cookies)
    };

    let proxy = resolve_hme_proxy(db);
    let mut client = ICloudHmeClient::new(cookies, &host, proxy.as_ref())?;

    match client.validate_session().await {
        Ok(identity) => {
            let (aliases, forward_to, forward_to_emails, discovered_ic) =
                client.list_aliases_with_meta().await.unwrap_or_default();
            let encrypted_cookies = encrypt_cookies_map(db, &client.cookies)?;
            let cookie_count = client.cookies.len();

            let _guard = runtime
                .state_lock
                .lock()
                .map_err(|_| "状态锁异常".to_string())?;
            let mut state = load_hme_state(db);
            let prev = state
                .aliases_by_account
                .get(account_id)
                .cloned()
                .unwrap_or_default();
            let merged = merge_cloud_and_local_aliases(aliases, &prev);
            let total = merged.len();
            let active = merged.iter().filter(|a| a.active).count();

            if let Some(acc) = state.accounts.get_mut(account_id) {
                if !identity.apple_id.is_empty() {
                    acc.real_email = identity.apple_id.clone();
                }
                let mut derived = derive_icloud_email(&identity.apple_id, &identity.primary_email);
                if derived.is_empty() {
                    if let Some(ic) = discovered_ic {
                        derived = ic;
                    }
                }
                if !derived.is_empty() {
                    acc.icloud_email = derived;
                }
                if !forward_to.is_empty() {
                    acc.forward_to_email = forward_to;
                }
                if !forward_to_emails.is_empty() {
                    acc.forward_to_emails = normalize_forward_to_candidates(
                        &forward_to_emails,
                        &acc.forward_to_email,
                    );
                } else {
                    acc.forward_to_emails = normalize_forward_to_candidates(
                        &acc.forward_to_emails,
                        &acc.forward_to_email,
                    );
                }
                acc.encrypted_cookies = encrypted_cookies;
                acc.cookie_count = cookie_count;
                acc.status = "active".to_string();
                acc.alias_total = total;
                acc.alias_active = active;
                acc.last_validated = Some(Utc::now().to_rfc3339());
                acc.last_error = None;
                let ic_low = acc.icloud_email.trim().to_ascii_lowercase();
                if !ic_low.is_empty() {
                    state.suppressed_desk_emails.remove(&ic_low);
                }
            }
            for al in &merged {
                let low = al.email.trim().to_ascii_lowercase();
                if !low.is_empty() {
                    state.suppressed_desk_emails.remove(&low);
                }
            }
            state
                .aliases_by_account
                .insert(account_id.to_string(), merged);
            save_hme_state(db, &state)?;
            runtime.push_log(
                logger,
                &format!("账号会话校验通过，共 {total} 个别名（活跃 {active} 个）"),
            );
            Ok(get_icloud_hme_workspace(db, runtime))
        }
        Err(err) => {
            // 修复原版误报（Patch #6）：校验失败时准确置 status="error" 并返回明确错误给前端
            {
                let _guard = runtime
                    .state_lock
                    .lock()
                    .map_err(|_| "状态锁异常".to_string())?;
                let mut state = load_hme_state(db);
                if let Some(acc) = state.accounts.get_mut(account_id) {
                    acc.status = "error".to_string();
                    acc.last_error = Some(err.chars().take(300).collect());
                }
                save_hme_state(db, &state)?;
            }
            runtime.push_log(logger, &format!("账号会话校验失败: {}", friendly_icloud_error(Some(&err))));
            Err(friendly_icloud_error(Some(&err)))
        }
    }
}

pub async fn sync_all_icloud_hme_aliases(
    db: &Database,
    runtime: &ICloudHmeRuntime,
    logger: &AppLogger,
) -> Result<ICloudHmeWorkspaceSnapshot, String> {
    let acc_ids: Vec<String> = {
        let state = load_hme_state(db);
        state.accounts.keys().cloned().collect()
    };
    if acc_ids.is_empty() {
        return Err("尚未添加任何 iCloud+ 账号".to_string());
    }
    let mut ok_cnt = 0usize;
    let mut last_err = String::new();
    for aid in &acc_ids {
        match validate_icloud_hme_account(db, runtime, logger, aid).await {
            Ok(_) => ok_cnt += 1,
            Err(e) => last_err = e,
        }
    }
    if ok_cnt == 0 && !last_err.is_empty() {
        return Err(last_err);
    }
    Ok(get_icloud_hme_workspace(db, runtime))
}

pub fn rename_icloud_hme_account(
    db: &Database,
    runtime: &ICloudHmeRuntime,
    account_id: &str,
    new_name: &str,
) -> Result<ICloudHmeWorkspaceSnapshot, String> {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return Err("账号名称不能为空".to_string());
    }
    let _guard = runtime
        .state_lock
        .lock()
        .map_err(|_| "状态锁异常".to_string())?;
    let mut state = load_hme_state(db);
    let acc = state
        .accounts
        .get_mut(account_id)
        .ok_or_else(|| "找不到指定的 iCloud 账号".to_string())?;
    acc.name = trimmed.to_string();
    save_hme_state(db, &state)?;
    Ok(get_icloud_hme_workspace(db, runtime))
}

pub async fn update_icloud_hme_forward_to(
    db: &Database,
    runtime: &ICloudHmeRuntime,
    logger: &AppLogger,
    account_id: &str,
    forward_to_email: &str,
) -> Result<ICloudHmeWorkspaceSnapshot, String> {
    let raw_trimmed = forward_to_email.trim();
    if raw_trimmed.is_empty() || !raw_trimmed.contains('@') {
        return Err("请选择或输入有效的目标转发邮箱地址".to_string());
    }
    let clean_target = raw_trimmed.to_ascii_lowercase();

    let (host, cookies, snapshot_updated_at) = {
        let state = load_hme_state(db);
        let acc = state
            .accounts
            .get(account_id)
            .ok_or_else(|| "找不到指定的 iCloud 账号".to_string())?;
        let cookies = decrypt_cookies_map(db, &acc.encrypted_cookies)?;
        (acc.host.clone(), cookies, acc.updated_at.clone())
    };

    let proxy = resolve_hme_proxy(db);
    let mut client = ICloudHmeClient::new(cookies, &host, proxy.as_ref())?;
    client.update_forward_to(raw_trimmed).await?;

    merge_and_persist_rotated_hme_cookies(
        db,
        runtime,
        account_id,
        snapshot_updated_at.as_deref(),
        &client.cookies,
        true,
    );

    {
        let _guard = runtime
            .state_lock
            .lock()
            .map_err(|_| "状态锁异常".to_string())?;
        let mut state = load_hme_state(db);
        let acc = state
            .accounts
            .get_mut(account_id)
            .ok_or_else(|| "找不到指定的 iCloud 账号".to_string())?;
        acc.forward_to_email = clean_target.clone();
        acc.forward_to_emails =
            normalize_forward_to_candidates(&acc.forward_to_emails, &clean_target);
        acc.updated_at = Some(Utc::now().to_rfc3339());
        save_hme_state(db, &state)?;
    }

    runtime.push_log(
        logger,
        &format!("已将隐藏邮件别名转发目标切换至: {clean_target}"),
    );
    Ok(get_icloud_hme_workspace(db, runtime))
}

pub fn remove_icloud_hme_account(
    paths: &AppPaths,
    db: &Database,
    runtime: &ICloudHmeRuntime,
    account_id: &str,
) -> Result<ICloudHmeWorkspaceSnapshot, String> {
    let profile_id = {
        let _guard = runtime
            .state_lock
            .lock()
            .map_err(|_| "状态锁异常".to_string())?;
        let mut state = load_hme_state(db);
        let removed = state
            .accounts
            .remove(account_id)
            .ok_or_else(|| "找不到指定的 iCloud 账号".to_string())?;
        state.aliases_by_account.remove(account_id);
        save_hme_state(db, &state)?;
        removed.webview_profile_id
    };
    if !profile_id.trim().is_empty() && !profile_id.contains("..") && !profile_id.contains('/') && !profile_id.contains('\\') {
        let dir = paths.root.join("icloud_profiles").join(profile_id);
        let _ = fs::remove_dir_all(dir);
    }
    Ok(get_icloud_hme_workspace(db, runtime))
}

pub async fn create_icloud_hme_aliases_batch(
    db: &Database,
    runtime: &ICloudHmeRuntime,
    logger: &AppLogger,
    account_ids: Vec<String>,
    count_per_account: usize,
    label_prefix: String,
    interval_ms: u64,
) -> Result<ICloudHmeBatchCreateOutcome, String> {
    let count = count_per_account.clamp(1, 20);
    let wait_ms = interval_ms.clamp(400, 60_000);
    let proxy = resolve_hme_proxy(db);

    let targets: Vec<(String, String, String, HashMap<String, String>)> = {
        let state = load_hme_state(db);
        let ids = if account_ids.is_empty() {
            state
                .accounts
                .values()
                .filter(|a| a.status == "active")
                .map(|a| a.id.clone())
                .collect::<Vec<_>>()
        } else {
            account_ids
        };
        let mut list = Vec::new();
        for id in ids {
            if let Some(acc) = state.accounts.get(&id) {
                if let Ok(cookies) = decrypt_cookies_map(db, &acc.encrypted_cookies) {
                    list.push((acc.id.clone(), acc.name.clone(), acc.host.clone(), cookies));
                }
            }
        }
        list
    };

    if targets.is_empty() {
        return Err("没有处于正常状态的 iCloud+ 账号，请先登录或续期账号".to_string());
    }

    let mut items = Vec::new();
    let mut created_count = 0usize;
    let mut failed_count = 0usize;
    let mut any_hit_limit = false;

    for (acc_idx, (acc_id, acc_name, host, cookies)) in targets.iter().enumerate() {
        let mut client = ICloudHmeClient::new(cookies.clone(), host, proxy.as_ref())?;
        let mut newly_created: Vec<StoredHmeAlias> = Vec::new();
        let mut fatal_auth_err: Option<String> = None;

        for i in 0..count {
            let item_label = if label_prefix.trim().is_empty() {
                format!("{} {}-{}", acc_name, Local::now().format("%m%d%H%M"), i + 1)
            } else if count > 1 {
                format!("{} #{}", label_prefix.trim(), i + 1)
            } else {
                label_prefix.trim().to_string()
            };

            match client.create_alias(&item_label, 3).await {
                Ok(alias) => {
                    created_count += 1;
                    runtime.push_log(
                        logger,
                        &format!("创建成功 [{acc_name}] → {}", alias.email),
                    );
                    items.push(ICloudHmeBatchCreateItem {
                        account_id: acc_id.clone(),
                        account_name: acc_name.clone(),
                        email: Some(alias.email.clone()),
                        label: alias.label.clone(),
                        ok: true,
                        hit_limit: false,
                        error: String::new(),
                    });
                    newly_created.push(alias);
                    if i + 1 < count {
                        tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                    }
                }
                Err(err) => {
                    failed_count += 1;
                    let limit = is_limit_error(&err);
                    if limit {
                        any_hit_limit = true;
                    }
                    let lower = err.to_ascii_lowercase();
                    if lower.contains("401")
                        || lower.contains("403")
                        || lower.contains("421")
                        || lower.contains("cookie")
                        || lower.contains("session")
                    {
                        fatal_auth_err = Some(err.clone());
                    }
                    let friendly = friendly_icloud_error(Some(&err));
                    runtime.push_log(
                        logger,
                        &format!("创建中止 [{acc_name}]: {friendly}"),
                    );
                    items.push(ICloudHmeBatchCreateItem {
                        account_id: acc_id.clone(),
                        account_name: acc_name.clone(),
                        email: None,
                        label: item_label,
                        ok: false,
                        hit_limit: limit,
                        error: friendly,
                    });
                    if limit || fatal_auth_err.is_some() {
                        break;
                    }
                }
            }
        }

        // 尝试刷新云端完整列表，将新建别名与云端 anonymousId 对齐
        let refreshed_cloud = if !newly_created.is_empty() {
            client.list_aliases().await.ok()
        } else {
            None
        };
        let encrypted_cookies = encrypt_cookies_map(db, &client.cookies).ok();

        {
            let _guard = runtime
                .state_lock
                .lock()
                .map_err(|_| "状态锁异常".to_string())?;
            let mut state = load_hme_state(db);
            let mut cur_list = state
                .aliases_by_account
                .get(acc_id)
                .cloned()
                .unwrap_or_default();
            for created in newly_created {
                let low = created.email.trim().to_ascii_lowercase();
                if !low.is_empty() {
                    state.suppressed_desk_emails.remove(&low);
                }
                if !cur_list
                    .iter()
                    .any(|a| a.email.eq_ignore_ascii_case(&created.email))
                {
                    cur_list.insert(0, created);
                }
            }
            if let Some(cloud_list) = refreshed_cloud {
                cur_list = merge_cloud_and_local_aliases(cloud_list, &cur_list);
            }
            let total = cur_list.len();
            let active = cur_list.iter().filter(|a| a.active).count();

            if let Some(acc) = state.accounts.get_mut(acc_id) {
                if let Some(enc) = encrypted_cookies {
                    acc.encrypted_cookies = enc;
                    acc.cookie_count = client.cookies.len();
                }
                acc.alias_total = total;
                acc.alias_active = active;
                if let Some(auth_err) = fatal_auth_err {
                    acc.status = "error".to_string();
                    acc.last_error = Some(auth_err);
                }
            }
            state.aliases_by_account.insert(acc_id.clone(), cur_list);
            save_hme_state(db, &state)?;
        }

        if acc_idx + 1 < targets.len() {
            tokio::time::sleep(Duration::from_millis(wait_ms)).await;
        }
    }

    Ok(ICloudHmeBatchCreateOutcome {
        created_count,
        failed_count,
        hit_limit: any_hit_limit,
        items,
        snapshot: get_icloud_hme_workspace(db, runtime),
    })
}

pub async fn toggle_icloud_hme_alias_active(
    db: &Database,
    runtime: &ICloudHmeRuntime,
    logger: &AppLogger,
    account_id: &str,
    anonymous_id: &str,
    email: &str,
    active: bool,
) -> Result<ICloudHmeWorkspaceSnapshot, String> {
    let (host, cookies, resolved_anon_id) = {
        let state = load_hme_state(db);
        let acc = state
            .accounts
            .get(account_id)
            .ok_or_else(|| "找不到所属 iCloud 账号".to_string())?;
        let cookies = decrypt_cookies_map(db, &acc.encrypted_cookies)?;
        let anon = if !anonymous_id.trim().is_empty() {
            anonymous_id.trim().to_string()
        } else {
            state
                .aliases_by_account
                .get(account_id)
                .and_then(|list| {
                    list.iter()
                        .find(|a| a.email.eq_ignore_ascii_case(email))
                        .map(|a| a.anonymous_id.clone())
                })
                .unwrap_or_default()
        };
        (acc.host.clone(), cookies, anon)
    };

    let proxy = resolve_hme_proxy(db);
    let mut client = ICloudHmeClient::new(cookies, &host, proxy.as_ref())?;

    let target_anon = if resolved_anon_id.is_empty() {
        let cloud = client.list_aliases().await?;
        cloud
            .into_iter()
            .find(|a| a.email.eq_ignore_ascii_case(email))
            .map(|a| a.anonymous_id)
            .unwrap_or_default()
    } else {
        resolved_anon_id
    };

    client.set_alias_active(&target_anon, active).await?;

    {
        let _guard = runtime
            .state_lock
            .lock()
            .map_err(|_| "状态锁异常".to_string())?;
        let mut state = load_hme_state(db);
        if let Some(list) = state.aliases_by_account.get_mut(account_id) {
            for item in list.iter_mut() {
                if item.email.eq_ignore_ascii_case(email)
                    || (!target_anon.is_empty() && item.anonymous_id == target_anon)
                {
                    item.active = active;
                    if item.anonymous_id.is_empty() {
                        item.anonymous_id = target_anon.clone();
                    }
                }
            }
            let active_cnt = list.iter().filter(|a| a.active).count();
            let total_cnt = list.len();
            if let Some(acc) = state.accounts.get_mut(account_id) {
                acc.alias_active = active_cnt;
                acc.alias_total = total_cnt;
            }
        }
        save_hme_state(db, &state)?;
    }
    runtime.push_log(
        logger,
        &format!(
            "已{}别名: {email}",
            if active { "恢复启用" } else { "停用转发" }
        ),
    );
    Ok(get_icloud_hme_workspace(db, runtime))
}

pub async fn delete_icloud_hme_alias(
    db: &Database,
    runtime: &ICloudHmeRuntime,
    logger: &AppLogger,
    account_id: &str,
    anonymous_id: &str,
    email: &str,
) -> Result<ICloudHmeWorkspaceSnapshot, String> {
    let (host, cookies, resolved_anon_id) = {
        let state = load_hme_state(db);
        let acc = state
            .accounts
            .get(account_id)
            .ok_or_else(|| "找不到所属 iCloud 账号".to_string())?;
        let cookies = decrypt_cookies_map(db, &acc.encrypted_cookies)?;
        let anon = if !anonymous_id.trim().is_empty() {
            anonymous_id.trim().to_string()
        } else {
            state
                .aliases_by_account
                .get(account_id)
                .and_then(|list| {
                    list.iter()
                        .find(|a| a.email.eq_ignore_ascii_case(email))
                        .map(|a| a.anonymous_id.clone())
                })
                .unwrap_or_default()
        };
        (acc.host.clone(), cookies, anon)
    };

    let proxy = resolve_hme_proxy(db);
    let mut client = ICloudHmeClient::new(cookies, &host, proxy.as_ref())?;
    let target_anon = if resolved_anon_id.is_empty() {
        let cloud = client.list_aliases().await?;
        cloud
            .into_iter()
            .find(|a| a.email.eq_ignore_ascii_case(email))
            .map(|a| a.anonymous_id)
            .unwrap_or_default()
    } else {
        resolved_anon_id
    };

    if !target_anon.is_empty() {
        client.delete_alias(&target_anon).await?;
    }

    {
        let _guard = runtime
            .state_lock
            .lock()
            .map_err(|_| "状态锁异常".to_string())?;
        let mut state = load_hme_state(db);
        if let Some(list) = state.aliases_by_account.get_mut(account_id) {
            list.retain(|a| {
                !a.email.eq_ignore_ascii_case(email)
                    && (target_anon.is_empty() || a.anonymous_id != target_anon)
            });
            let active_cnt = list.iter().filter(|a| a.active).count();
            let total_cnt = list.len();
            if let Some(acc) = state.accounts.get_mut(account_id) {
                acc.alias_active = active_cnt;
                acc.alias_total = total_cnt;
            }
        }
        save_hme_state(db, &state)?;
    }
    runtime.push_log(logger, &format!("已彻底删除隐藏别名: {email}"));
    Ok(get_icloud_hme_workspace(db, runtime))
}

// ======================== 与 MailDesk 收件箱深度联动接口 ========================

pub fn list_icloud_hme_alias_messages(
    db: &Database,
    alias_email: &str,
    limit: usize,
) -> Result<Vec<ICloudHmeAliasMailItem>, String> {
    let target = alias_email.trim().to_ascii_lowercase();
    if target.is_empty() || !target.contains('@') {
        return Err("隐藏别名邮箱地址格式无效".to_string());
    }
    let cap = limit.clamp(1, 200);
    let conn = db.read_conn()?;
    let pattern = format!("%{target}%");

    let mut stmt = conn
        .prepare(
            "SELECT m.id, m.account_id, COALESCE(a.email, ''), m.folder, m.subject,
                    m.sender, m.sender_name, m.recipients_json, m.catch_all_recipient,
                    COALESCE(m.received_at, m.created_at) AS ts,
                    m.matched_values_json, m.action_links_json, m.is_read,
                    SUBSTR(COALESCE(b.text_body, ''), 1, 240)
             FROM messages m
             LEFT JOIN accounts a ON a.id = m.account_id
             LEFT JOIN message_bodies b ON b.message_id = m.id
             WHERE LOWER(COALESCE(a.email, '')) = ?1
                OR LOWER(m.catch_all_recipient) = ?1
                OR LOWER(m.recipients_json) LIKE ?2
             ORDER BY COALESCE(m.received_at, m.created_at) DESC, m.id DESC
             LIMIT ?3",
        )
        .map_err(|e| format!("查询别名收件记录失败: {e}"))?;

    let rows = stmt
        .query_map(rusqlite::params![target, pattern, cap as i64], |row| {
            let sender: String = row.get(5).unwrap_or_default();
            let sender_name: String = row.get(6).unwrap_or_default();
            let recipients_json: String = row.get(7).unwrap_or_default();
            let catch_all: String = row.get(8).unwrap_or_default();
            let matched_json: String = row.get(10).unwrap_or_default();
            let links_json: String = row.get(11).unwrap_or_default();
            let preview_raw: String = row.get(13).unwrap_or_default();

            let sender_display = if sender_name.trim().is_empty() || sender_name.trim() == sender.trim() {
                sender
            } else {
                format!("{} <{}>", sender_name.trim(), sender.trim())
            };
            let codes = serde_json::from_str::<Vec<String>>(&matched_json).unwrap_or_default();
            let links = serde_json::from_str::<Vec<String>>(&links_json).unwrap_or_default();
            let preview = preview_raw
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");

            Ok((
                recipients_json,
                catch_all,
                ICloudHmeAliasMailItem {
                    message_id: row.get(0).unwrap_or_default(),
                    account_id: row.get(1).unwrap_or_default(),
                    account_email: row.get(2).unwrap_or_default(),
                    folder: row.get(3).unwrap_or_default(),
                    subject: row.get(4).unwrap_or_default(),
                    sender: sender_display,
                    received_at: row.get(9).unwrap_or_default(),
                    codes,
                    links,
                    preview,
                    is_read: row.get::<_, i64>(12).unwrap_or(0) != 0,
                },
            ))
        })
        .map_err(|e| format!("读取别名收件记录失败: {e}"))?;

    let mut out = Vec::new();
    for r in rows.flatten() {
        let (rec_json, catch_all, item) = r;
        if item.account_email.trim().eq_ignore_ascii_case(&target) {
            out.push(item);
            continue;
        }
        let addrs = extract_emails_from_recipient_fields(&catch_all, &rec_json);
        if addrs.iter().any(|a| a == &target) {
            out.push(item);
        }
    }
    Ok(out)
}

/// 一键验证 Apple App 专用密码并将主 @icloud.com 邮箱绑定到 MailDesk 收件工作台（默认开启 IMAP IDLE 实时推信）
pub async fn bind_icloud_hme_imap_to_maildesk(
    db: &Database,
    runtime: &ICloudHmeRuntime,
    logger: &AppLogger,
    hme_account_id: &str,
    icloud_email_input: &str,
    app_password_input: &str,
) -> Result<(i64, ICloudHmeWorkspaceSnapshot), String> {
    let clean_email = icloud_email_input.trim().to_ascii_lowercase();
    let clean_pwd: String = app_password_input
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    if clean_email.is_empty() || !clean_email.contains('@') {
        return Err("请输入有效的 @icloud.com 主邮箱地址".to_string());
    }
    if clean_pwd.len() < 8 {
        return Err("请输入在 appleid.apple.com 生成的 16 位 App 专用密码".to_string());
    }

    let candidate = EmailAccount {
        account_id: None,
        email: clean_email.clone(),
        provider: "iCloud".to_string(),
        protocol: ProtocolType::Imap,
        host: "imap.mail.me.com".to_string(),
        port: 993,
        security: SecurityMode::Ssl,
        username: clean_email.clone(),
        secret: clean_pwd.clone(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".to_string(),
        oauth_provider: String::new(),
        smtp_host: "smtp.mail.me.com".to_string(),
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        proxy_id: None,
        web_auth_status: "unknown".to_string(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: false,
        realtime_idle: true,
        note: "iCloud HME 主收件箱（所有隐藏别名自动投递至此）".to_string(),
        group_id: None,
        tags: Vec::new(),
        status: AccountStatus::Success,
        status_label: AccountStatus::Success.label().to_string(),
        status_detail: "iCloud IMAP 连接验证通过".to_string(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };

    let proxy = resolve_hme_proxy(db);
    test_imap_connection(&candidate, proxy.as_ref())
        .await
        .map_err(|e| {
            format!(
                "iCloud IMAP 登录测试失败：{e}（请确认已在 appleid.apple.com 生成「App 专用密码」并已开启 iCloud 邮件功能）"
            )
        })?;

    // add_accounts 内置 ON CONFLICT(email, protocol) DO UPDATE，已有同邮箱账号会自动更新凭据
    let _ = db.add_accounts(&[candidate])?;
    let maildesk_acc_id = db
        .find_accounts_by_email(&clean_email)?
        .into_iter()
        .find(|a| !is_icloud_hme_alias_account(a))
        .and_then(|a| a.account_id)
        .ok_or_else(|| "写入 MailDesk 邮箱列表失败".to_string())?;
    let _ = db.set_account_realtime_idle(maildesk_acc_id, true);
    let _ = db.update_account_status(maildesk_acc_id, AccountStatus::Success, "iCloud IMAP 已连接");

    {
        let _guard = runtime
            .state_lock
            .lock()
            .map_err(|_| "状态锁异常".to_string())?;
        let mut state = load_hme_state(db);
        if let Some(acc) = state.accounts.get_mut(hme_account_id) {
            acc.icloud_email = clean_email.clone();
        }
        save_hme_state(db, &state)?;
    }

    runtime.push_log(
        logger,
        &format!("已将 iCloud 主收件箱 {clean_email} 绑定至 MailDesk 并开启 IMAP IDLE 实时接码"),
    );
    Ok((maildesk_acc_id, get_icloud_hme_workspace(db, runtime)))
}

pub fn export_icloud_hme_aliases_file(
    db: &Database,
    runtime: &ICloudHmeRuntime,
    dest_path: &str,
    format: &str,
    only_active: bool,
    filter_account_id: Option<&str>,
) -> Result<usize, String> {
    let snapshot = get_icloud_hme_workspace(db, runtime);
    let filtered: Vec<&ICloudHmeAliasView> = snapshot
        .aliases
        .iter()
        .filter(|a| !only_active || a.active)
        .filter(|a| {
            filter_account_id
                .map(|id| id.is_empty() || a.account_id == id)
                .unwrap_or(true)
        })
        .collect();

    if filtered.is_empty() {
        return Err("当前筛选条件下没有可导出的隐藏邮件别名".to_string());
    }

    let path = PathBuf::from(dest_path);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    match format.trim().to_ascii_lowercase().as_str() {
        "json" => {
            let content = serde_json::to_string_pretty(&filtered)
                .map_err(|e| format!("序列化 JSON 失败: {e}"))?;
            fs::write(&path, content).map_err(|e| format!("写入导出文件失败: {e}"))?;
        }
        "csv" => {
            let mut out = String::from("\u{FEFF}隐藏别名邮箱,状态,备注标签,所属iCloud账号,创建时间,收件总数,最新验证码\r\n");
            let esc = |s: &str| -> String {
                let single_line = s
                    .replace("\r\n", " ")
                    .replace(['\r', '\n', '\t'], " ");
                let cleaned = single_line.trim();
                let safe = if matches!(cleaned.chars().next(), Some('=' | '+' | '-' | '@')) {
                    format!("'{cleaned}")
                } else {
                    cleaned.to_string()
                };
                format!("\"{}\"", safe.replace('"', "\"\""))
            };
            for a in &filtered {
                out.push_str(&format!(
                    "{},{},{},{},{},{},{}\r\n",
                    esc(&a.email),
                    esc(if a.active { "活跃" } else { "已停用" }),
                    esc(&a.label),
                    esc(&a.account_email),
                    esc(&a.created_at),
                    a.mail_count,
                    esc(&a.latest_code),
                ));
            }
            fs::write(&path, out.as_bytes()).map_err(|e| format!("写入 CSV 文件失败: {e}"))?;
        }
        _ => {
            let lines: Vec<&str> = filtered.iter().map(|a| a.email.as_str()).collect();
            fs::write(&path, lines.join("\r\n"))
                .map_err(|e| format!("写入 TXT 文件失败: {e}"))?;
        }
    }
    Ok(filtered.len())
}

// ======================== 后台定时自动创建调度器（原生替代 scheduler.py --daemon） ========================

pub async fn run_one_scheduler_round(
    app: Option<&AppHandle>,
    db: &Database,
    runtime: &ICloudHmeRuntime,
    logger: &AppLogger,
) -> Result<ICloudHmeBatchCreateOutcome, String> {
    if let Some(handle) = app {
        if let Some(st) = handle.try_state::<crate::AppState>() {
            if !plugins::is_icloud_hme_plugin_active(db, &st.paths) {
                runtime.stop_scheduler();
                return Err("iCloud 隐藏别名插件已停用".to_string());
            }
        }
    }

    let cfg = load_hme_state(db).scheduler_config;
    let outcome = create_icloud_hme_aliases_batch(
        db,
        runtime,
        logger,
        Vec::new(),
        cfg.count_per_account.clamp(1, 10) as usize,
        cfg.label_prefix.clone(),
        4500,
    )
    .await?;

    {
        let _guard = runtime
            .state_lock
            .lock()
            .map_err(|_| "状态锁异常".to_string())?;
        let mut state = load_hme_state(db);
        state.scheduler_total_created += outcome.created_count;
        state.scheduler_last_round_at = Some(Local::now().format("%Y-%m-%d %H:%M:%S").to_string());
        state.scheduler_last_summary = format!(
            "本轮成功创建 {} 个别名{}{}",
            outcome.created_count,
            if outcome.failed_count > 0 {
                format!("，失败 {} 个", outcome.failed_count)
            } else {
                String::new()
            },
            if outcome.hit_limit {
                "（触发每小时配额保护）"
            } else {
                ""
            }
        );
        save_hme_state(db, &state)?;
    }

    let _ = if outcome.created_count > 0 || outcome.failed_count > 0 {
        reconcile_icloud_hme_entries_to_db(db)
    } else {
        Ok(false)
    };

    if let Some(handle) = app {
        crate::refresh_tray_dynamic_labels(handle);
        let _ = handle.emit("icloud-hme-updated", ());
        let _ = handle.emit("accounts-updated", ());
        let _ = handle.emit("local-api-mutated", ());
    }
    Ok(get_icloud_hme_workspace_batch_wrap(db, runtime, outcome))
}

fn get_icloud_hme_workspace_batch_wrap(
    db: &Database,
    runtime: &ICloudHmeRuntime,
    mut outcome: ICloudHmeBatchCreateOutcome,
) -> ICloudHmeBatchCreateOutcome {
    outcome.snapshot = get_icloud_hme_workspace(db, runtime);
    outcome
}

pub fn configure_icloud_hme_scheduler(
    app: AppHandle,
    db: Database,
    runtime: Arc<ICloudHmeRuntime>,
    logger: Arc<AppLogger>,
    config: ICloudHmeSchedulerConfig,
) -> Result<ICloudHmeWorkspaceSnapshot, String> {
    configure_icloud_hme_scheduler_opt(Some(app), db, runtime, logger, config)
}

pub fn configure_icloud_hme_scheduler_opt(
    app: Option<AppHandle>,
    db: Database,
    runtime: Arc<ICloudHmeRuntime>,
    logger: Arc<AppLogger>,
    mut config: ICloudHmeSchedulerConfig,
) -> Result<ICloudHmeWorkspaceSnapshot, String> {
    config.interval_minutes = config.interval_minutes.clamp(5, 1440);
    config.count_per_account = config.count_per_account.clamp(1, 10);

    // 先停止旧的后台循环
    if let Ok(mut guard) = runtime.scheduler_stop_tx.lock() {
        if let Some(tx) = guard.take() {
            let _ = tx.send(true);
        }
    }
    runtime.scheduler_running.store(false, Ordering::SeqCst);
    if let Ok(mut next_guard) = runtime.next_round_at.lock() {
        *next_guard = None;
    }

    {
        let _guard = runtime
            .state_lock
            .lock()
            .map_err(|_| "状态锁异常".to_string())?;
        let mut state = load_hme_state(&db);
        state.scheduler_config = config.clone();
        save_hme_state(&db, &state)?;
    }

    if config.enabled {
        let (tx, mut rx) = tokio::sync::watch::channel(false);
        if let Ok(mut guard) = runtime.scheduler_stop_tx.lock() {
            *guard = Some(tx);
        }
        runtime.scheduler_running.store(true, Ordering::SeqCst);
        let interval_mins = config.interval_minutes as i64;
        let next_str = (Local::now() + ChronoDuration::minutes(interval_mins))
            .format("%H:%M:%S")
            .to_string();
        if let Ok(mut next_guard) = runtime.next_round_at.lock() {
            *next_guard = Some(next_str.clone());
        }
        runtime.push_log(
            &logger,
            &format!(
                "已启动后台定时自动产号调度器：每 {} 分钟一轮，每号创建 {} 个（下一轮 {}）",
                config.interval_minutes, config.count_per_account, next_str
            ),
        );

        let rt_clone = runtime.clone();
        let db_clone = db.clone();
        let log_clone = logger.clone();
        let app_clone = app.clone();
        let loop_fut = async move {
            loop {
                let wait_dur = Duration::from_secs(config.interval_minutes as u64 * 60);
                tokio::select! {
                    _ = tokio::time::sleep(wait_dur) => {}
                    _ = rx.changed() => {
                        if *rx.borrow() {
                            break;
                        }
                    }
                }
                if *rx.borrow() {
                    break;
                }
                let _ =
                    run_one_scheduler_round(app_clone.as_ref(), &db_clone, &rt_clone, &log_clone)
                        .await;
                let next_ts =
                    (Local::now() + ChronoDuration::minutes(config.interval_minutes as i64))
                        .format("%H:%M:%S")
                        .to_string();
                if let Ok(mut ng) = rt_clone.next_round_at.lock() {
                    *ng = Some(next_ts);
                }
                if let Some(ref ah) = app_clone {
                    let _ = ah.emit("icloud-hme-updated", ());
                }
            }
        };
        if app.is_some() {
            tauri::async_runtime::spawn(loop_fut);
        } else if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(loop_fut);
        }
    } else {
        runtime.push_log(&logger, "已停止后台定时自动产号调度器");
    }

    Ok(get_icloud_hme_workspace(&db, &runtime))
}

/// 根据当前插件激活状态与持久化配置同步启动或停止 HME 定时产号调度器
pub fn sync_scheduler_with_persisted_state(
    app: &AppHandle,
    db: &Database,
    paths: &AppPaths,
    runtime: &Arc<ICloudHmeRuntime>,
    logger: &Arc<AppLogger>,
) {
    if !plugins::is_icloud_hme_plugin_active(db, paths) {
        runtime.stop_scheduler();
        return;
    }
    let cfg = load_hme_state(db).scheduler_config;
    if cfg.enabled {
        let _ = configure_icloud_hme_scheduler(
            app.clone(),
            db.clone(),
            runtime.clone(),
            logger.clone(),
            cfg,
        );
    } else {
        runtime.stop_scheduler();
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PortableHmeAccount {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub real_email: String,
    #[serde(default)]
    pub icloud_email: String,
    #[serde(default)]
    pub forward_to_email: String,
    #[serde(default)]
    pub forward_to_emails: Vec<String>,
    #[serde(default = "default_icloud_host")]
    pub host: String,
    #[serde(default)]
    pub cookies: HashMap<String, String>,
    #[serde(default)]
    pub cookie_count: usize,
    #[serde(default)]
    pub webview_profile_id: String,
    #[serde(default = "default_active_status")]
    pub status: String,
    #[serde(default)]
    pub alias_total: usize,
    #[serde(default)]
    pub alias_active: usize,
    #[serde(default)]
    pub last_validated: Option<String>,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PortableHmeState {
    #[serde(default)]
    accounts: HashMap<String, PortableHmeAccount>,
    #[serde(default)]
    aliases_by_account: HashMap<String, Vec<StoredHmeAlias>>,
    #[serde(default)]
    scheduler_config: ICloudHmeSchedulerConfig,
    #[serde(default)]
    scheduler_total_created: usize,
    #[serde(default)]
    scheduler_last_round_at: Option<String>,
    #[serde(default)]
    scheduler_last_summary: String,
    #[serde(default)]
    suppressed_desk_emails: HashSet<String>,
}

/// 导出跨设备可迁移的 iCloud HME 完整状态（将每个母号的 `encrypted_cookies` 用源机 `db.cipher()` 解密为明文放入归档，由 `.mdbak` 主密码加密保护）
pub fn export_portable_state_json(db: &Database) -> Result<Option<String>, String> {
    let state = load_hme_state(db);
    if state.accounts.is_empty()
        && state.aliases_by_account.is_empty()
        && !state.scheduler_config.enabled
        && state.suppressed_desk_emails.is_empty()
    {
        return Ok(None);
    }

    let mut portable_accounts = HashMap::with_capacity(state.accounts.len());
    for (id, acc) in state.accounts {
        let cookies = if acc.encrypted_cookies.trim().is_empty() {
            HashMap::new()
        } else {
            decrypt_cookies_map(db, &acc.encrypted_cookies)?
        };
        let cookie_count = if cookies.is_empty() {
            acc.cookie_count
        } else {
            cookies.len()
        };
        portable_accounts.insert(
            id,
            PortableHmeAccount {
                id: acc.id,
                name: acc.name,
                real_email: acc.real_email,
                icloud_email: acc.icloud_email,
                forward_to_email: acc.forward_to_email,
                forward_to_emails: acc.forward_to_emails,
                host: acc.host,
                cookies,
                cookie_count,
                webview_profile_id: acc.webview_profile_id,
                status: acc.status,
                alias_total: acc.alias_total,
                alias_active: acc.alias_active,
                last_validated: acc.last_validated,
                last_error: acc.last_error,
                updated_at: acc.updated_at,
                created_at: acc.created_at,
            },
        );
    }

    let portable = PortableHmeState {
        accounts: portable_accounts,
        aliases_by_account: state.aliases_by_account,
        scheduler_config: state.scheduler_config,
        scheduler_total_created: state.scheduler_total_created,
        scheduler_last_round_at: state.scheduler_last_round_at,
        scheduler_last_summary: state.scheduler_last_summary,
        suppressed_desk_emails: state.suppressed_desk_emails,
    };
    let json_str = serde_json::to_string(&portable)
        .map_err(|e| format!("序列化 iCloud HME 备份数据失败: {e}"))?;
    Ok(Some(json_str))
}

/// 从 `.mdbak` 全量备份恢复 iCloud HME 母号状态与别名（使用目标机 `db.cipher()` 重新加密写回 `icloud_hme_state_v1`）
pub fn import_portable_state_json(db: &Database, raw_json: &str) -> Result<(), String> {
    if raw_json.trim().is_empty() {
        return Ok(());
    }
    let portable: PortableHmeState = serde_json::from_str(raw_json)
        .map_err(|e| format!("解析备份中的 iCloud HME 状态失败: {e}"))?;

    let mut restored_accounts = HashMap::with_capacity(portable.accounts.len());
    for (id, p_acc) in portable.accounts {
        let (encrypted_cookies, cookie_count) = if p_acc.cookies.is_empty() {
            (String::new(), p_acc.cookie_count)
        } else {
            let enc = encrypt_cookies_map(db, &p_acc.cookies)?;
            (enc, p_acc.cookies.len())
        };
        let normalized_fwd_emails =
            normalize_forward_to_candidates(&p_acc.forward_to_emails, &p_acc.forward_to_email);
        restored_accounts.insert(
            id,
            StoredHmeAccount {
                id: p_acc.id,
                name: p_acc.name,
                real_email: p_acc.real_email,
                icloud_email: p_acc.icloud_email,
                forward_to_email: p_acc.forward_to_email,
                forward_to_emails: normalized_fwd_emails,
                host: p_acc.host,
                encrypted_cookies,
                cookie_count,
                webview_profile_id: p_acc.webview_profile_id,
                status: p_acc.status,
                alias_total: p_acc.alias_total,
                alias_active: p_acc.alias_active,
                last_validated: p_acc.last_validated,
                last_error: p_acc.last_error,
                updated_at: p_acc.updated_at,
                created_at: p_acc.created_at,
            },
        );
    }

    let state = PersistedHmeState {
        accounts: restored_accounts,
        aliases_by_account: portable.aliases_by_account,
        scheduler_config: portable.scheduler_config,
        scheduler_total_created: portable.scheduler_total_created,
        scheduler_last_round_at: portable.scheduler_last_round_at,
        scheduler_last_summary: portable.scheduler_last_summary,
        suppressed_desk_emails: portable.suppressed_desk_emails,
    };

    let rt = global_runtime();
    let _guard = rt
        .state_lock
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    save_hme_state(db, &state)?;
    if let Ok(mut cache) = rt.alive_recent_probe.lock() {
        cache.clear();
    }
    if let Ok(mut sync_cache) = rt.mailws_recent_sync.lock() {
        sync_cache.clear();
    }
    if let Ok(mut seen_guids) = rt.seen_non_alias_guids.lock() {
        seen_guids.clear();
    }
    if let Ok(mut fwd_sync) = rt.fwd_recent_sync.lock() {
        fwd_sync.clear();
    }
    Ok(())
}

/// 当还原不含 HME 会话数据的纯净 `.mdbak` 备份包时，清空目标机旧 HME 会话与残留虚拟别名账号
pub fn clear_all_hme_state(
    db: &Database,
    paths: Option<&AppPaths>,
    keep_emails: &HashSet<String>,
) -> Result<(), String> {
    let rt = global_runtime();
    rt.stop_scheduler();
    {
        let _guard = rt
            .state_lock
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        save_hme_state(db, &PersistedHmeState::default())?;
    }
    if let Ok(mut cache) = rt.alive_recent_probe.lock() {
        cache.clear();
    }
    if let Ok(mut sync_cache) = rt.mailws_recent_sync.lock() {
        sync_cache.clear();
    }
    if let Ok(mut seen_guids) = rt.seen_non_alias_guids.lock() {
        seen_guids.clear();
    }
    if let Ok(mut fwd_sync) = rt.fwd_recent_sync.lock() {
        fwd_sync.clear();
    }
    if let Some(p) = paths {
        if let Ok(existing) = db.list_accounts() {
            let stale_ids: Vec<i64> = existing
                .into_iter()
                .filter(|a| {
                    is_icloud_hme_alias_account(a)
                        && !keep_emails.contains(&a.email.trim().to_ascii_lowercase())
                })
                .filter_map(|a| a.account_id)
                .collect();
            if !stale_ids.is_empty() {
                let _ = db.delete_accounts(&stale_ids, &p.eml_dir);
            }
        }
        let _ = cleanup_empty_icloud_hme_group(db);
    }
    Ok(())
}

/// 按 Cookie Key 安全合并写回会话旋转后的新 Cookie；
/// 若同步期间母号 `updated_at` 已被新登录/手动续期更新，则同名 Cookie 保留新登录的最新值，绝不盲目用旧快照整块覆盖。
fn merge_and_persist_rotated_hme_cookies(
    db: &Database,
    runtime: &ICloudHmeRuntime,
    hme_account_id: &str,
    snapshot_updated_at: Option<&str>,
    session_cookies: &HashMap<String, String>,
    mark_active: bool,
) {
    if session_cookies.is_empty() {
        return;
    }
    let Ok(_g) = runtime.state_lock.lock() else {
        return;
    };
    let mut st = load_hme_state(db);
    let Some(a) = st.accounts.get_mut(hme_account_id) else {
        return;
    };
    let latest_db_cookies = if a.encrypted_cookies.trim().is_empty() {
        HashMap::new()
    } else {
        decrypt_cookies_map(db, &a.encrypted_cookies).unwrap_or_default()
    };
    let concurrently_relogged = a.updated_at.as_deref() != snapshot_updated_at;
    let merged = if concurrently_relogged {
        let mut m = session_cookies.clone();
        for (k, v) in latest_db_cookies {
            m.insert(k, v);
        }
        m
    } else {
        let mut m = latest_db_cookies;
        for (k, v) in session_cookies {
            m.insert(k.clone(), v.clone());
        }
        m
    };
    if let Ok(enc) = encrypt_cookies_map(db, &merged) {
        a.encrypted_cookies = enc;
        a.cookie_count = merged.len();
        if mark_active && !concurrently_relogged {
            a.status = "active".to_string();
            a.last_error = None;
        }
        let _ = save_hme_state(db, &st);
    }
}

// ======================== 自动同步别名到「邮箱」主列表 + 免密 iCloud Webmail 拉信引擎 ========================

pub fn is_icloud_hme_alias_account(acc: &EmailAccount) -> bool {
    acc.oauth_provider
        .trim()
        .eq_ignore_ascii_case(ICLOUD_HME_OAUTH_PROVIDER)
}

#[derive(Debug, Clone)]
struct DesiredHmeSyncEntry<'a> {
    parent_acc: &'a StoredHmeAccount,
    label: String,
    active: bool,
    is_primary_inbox: bool,
}

fn cleanup_empty_icloud_hme_group(db: &Database) -> Result<bool, String> {
    let groups = db.list_groups()?;
    let Some(gid) = groups
        .iter()
        .find(|g| g.name == ICLOUD_HME_GROUP_NAME)
        .and_then(|g| g.group_id)
    else {
        return Ok(false);
    };
    let remaining = db.list_accounts()?;
    let has_member = remaining.iter().any(|a| a.group_id == Some(gid));
    if !has_member {
        let _ = db.delete_group(gid)?;
        return Ok(true);
    }
    Ok(false)
}

/// 将用户在主界面「邮箱」列表中手动删除的 HME 虚拟账号邮箱记入忽略集，防止后续对账时自动复活
pub fn suppress_deleted_hme_desk_emails(
    db: &Database,
    runtime: &ICloudHmeRuntime,
    emails: &[String],
) {
    let cleaned: Vec<String> = emails
        .iter()
        .map(|e| e.trim().to_ascii_lowercase())
        .filter(|e| !e.is_empty() && e.contains('@'))
        .collect();
    if cleaned.is_empty() {
        return;
    }
    if let Ok(_guard) = runtime.state_lock.lock() {
        let mut state = load_hme_state(db);
        let mut dirty = false;
        for em in cleaned {
            if state.suppressed_desk_emails.insert(em) {
                dirty = true;
            }
        }
        if dirty {
            let _ = save_hme_state(db, &state);
        }
    }
}

/// 当用户手动重新添加同邮箱账号时，将其从 HME 虚拟账号忽略集中移出
pub fn unsuppress_hme_desk_emails(
    db: &Database,
    runtime: &ICloudHmeRuntime,
    emails: &[String],
) {
    let cleaned: Vec<String> = emails
        .iter()
        .map(|e| e.trim().to_ascii_lowercase())
        .filter(|e| !e.is_empty() && e.contains('@'))
        .collect();
    if cleaned.is_empty() {
        return;
    }
    if let Ok(_guard) = runtime.state_lock.lock() {
        let mut state = load_hme_state(db);
        let mut dirty = false;
        for em in cleaned {
            if state.suppressed_desk_emails.remove(&em) {
                dirty = true;
            }
        }
        if dirty {
            let _ = save_hme_state(db, &state);
        }
    }
}

/// 查找某个 iCloud HME 虚拟别名账号所属父账号在本地库内已绑定的真实转发接收邮箱（非 `icloud_hme` 虚拟号）
pub fn resolve_bound_forwarding_account(
    db: &Database,
    alias_acc: &EmailAccount,
) -> Option<EmailAccount> {
    if !is_icloud_hme_alias_account(alias_acc) {
        return None;
    }
    let state = load_hme_state(db);
    let alias_low = alias_acc.email.trim().to_ascii_lowercase();
    let cid = alias_acc.client_id.trim();

    let parent_acc = if !cid.is_empty() {
        state.accounts.get(cid)
    } else {
        None
    }
    .or_else(|| {
        for (aid, list) in &state.aliases_by_account {
            if list.iter().any(|a| a.email.trim().eq_ignore_ascii_case(&alias_low)) {
                if let Some(acc) = state.accounts.get(aid) {
                    return Some(acc);
                }
            }
        }
        state
            .accounts
            .values()
            .find(|acc| acc.icloud_email.trim().eq_ignore_ascii_case(&alias_low))
    })?;

    let mut candidates = Vec::new();
    for raw in [
        parent_acc.forward_to_email.as_str(),
        parent_acc.icloud_email.as_str(),
        parent_acc.real_email.as_str(),
    ] {
        let clean = raw.trim().to_ascii_lowercase();
        if !clean.is_empty() && clean.contains('@') && !candidates.contains(&clean) {
            candidates.push(clean);
        }
    }
    if candidates.is_empty() {
        return None;
    }

    for cand in &candidates {
        if let Ok(found) = db.find_accounts_by_email(cand) {
            if let Some(real_acc) = found.into_iter().find(|m| !is_icloud_hme_alias_account(m)) {
                return Some(real_acc);
            }
        }
    }
    None
}

fn reconcile_icloud_hme_entries_to_db(db: &Database) -> Result<bool, String> {
    let eml_dir = db
        .path()
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("eml");
    reconcile_icloud_hme_entries_with_eml_dir(db, &eml_dir)
}

fn reconcile_icloud_hme_entries_with_eml_dir(
    db: &Database,
    eml_dir: &std::path::Path,
) -> Result<bool, String> {
    let existing_accounts = db.list_accounts()?;

    let state = load_hme_state(db);
    let mut desired: HashMap<String, DesiredHmeSyncEntry<'_>> = HashMap::new();

    for (acc_id, acc) in &state.accounts {
        // 同步主 @icloud.com 云端收件箱条目（跳过用户已手动从主列表删除并记入忽略集的邮箱）
        let primary_ic = acc.icloud_email.trim().to_ascii_lowercase();
        if !primary_ic.is_empty()
            && !state.suppressed_desk_emails.contains(&primary_ic)
            && (primary_ic.ends_with("@icloud.com")
                || primary_ic.ends_with("@me.com")
                || primary_ic.ends_with("@mac.com"))
        {
            desired.insert(
                primary_ic,
                DesiredHmeSyncEntry {
                    parent_acc: acc,
                    label: format!("iCloud+ 主收件箱 ({})", acc.real_email),
                    active: true,
                    is_primary_inbox: true,
                },
            );
        }

        if let Some(list) = state.aliases_by_account.get(acc_id) {
            for alias in list {
                let low = alias.email.trim().to_ascii_lowercase();
                if !low.is_empty()
                    && low.contains('@')
                    && !state.suppressed_desk_emails.contains(&low)
                {
                    desired.insert(
                        low,
                        DesiredHmeSyncEntry {
                            parent_acc: acc,
                            label: alias.label.clone(),
                            active: alias.active,
                            is_primary_inbox: false,
                        },
                    );
                }
            }
        }
    }

    let mut changed = false;

    // 1. 清理已在 HME 面板中删除的别名或已移除主账号关联的残留行
    let stale_ids: Vec<i64> = existing_accounts
        .iter()
        .filter(|a| is_icloud_hme_alias_account(a))
        .filter(|a| !desired.contains_key(&a.email.trim().to_ascii_lowercase()))
        .filter_map(|a| a.account_id)
        .collect();
    if !stale_ids.is_empty() {
        let _ = db.delete_accounts(&stale_ids, eml_dir)?;
        changed = true;
    }

    if desired.is_empty() {
        if cleanup_empty_icloud_hme_group(db).unwrap_or(false) {
            changed = true;
        }
        return Ok(changed);
    }

    // 2. 确保「iCloud 隐藏别名」专属分组存在于左侧账号目录
    let groups = db.list_groups()?;
    let hme_group_id = match groups
        .iter()
        .find(|g| g.name == ICLOUD_HME_GROUP_NAME)
        .and_then(|g| g.group_id)
    {
        Some(gid) => gid,
        None => {
            changed = true;
            db.create_group(ICLOUD_HME_GROUP_NAME, None)?
        }
    };

    let existing_by_email: HashMap<String, &EmailAccount> = existing_accounts
        .iter()
        .map(|a| (a.email.trim().to_ascii_lowercase(), a))
        .collect();

    let mut to_upsert: Vec<EmailAccount> = Vec::new();
    let mut need_group_fix: Vec<i64> = Vec::new();

    let mut sorted_desired: Vec<(&String, &DesiredHmeSyncEntry<'_>)> = desired.iter().collect();
    // 主收件箱排在最前，随后按邮箱字母序排列
    sorted_desired.sort_by(|a, b| {
        b.1.is_primary_inbox
            .cmp(&a.1.is_primary_inbox)
            .then_with(|| a.0.cmp(b.0))
    });

    for (low_email, entry) in sorted_desired {
        let parent_acc = entry.parent_acc;
        let status = if parent_acc.status == "active" {
            AccountStatus::Success
        } else {
            AccountStatus::AuthFailed
        };
        let detail = if parent_acc.status != "active" {
            "iCloud Cookie 已过期，请点上方「iCloud 隐藏别名」一键续期".to_string()
        } else if entry.active {
            "iCloud Webmail 免密直连就绪".to_string()
        } else {
            "已暂停转发".to_string()
        };
        let default_note = if !entry.label.trim().is_empty() {
            entry.label.trim().to_string()
        } else {
            format!("归属 {}", parent_acc.name)
        };

        if let Some(ex) = existing_by_email.get(low_email) {
            // 若用户自己早已手动用 IMAP 密码添加过同名邮箱，绝不覆盖用户原有凭据
            if !is_icloud_hme_alias_account(ex) {
                continue;
            }
            if ex.group_id.is_none() {
                if let Some(aid) = ex.account_id {
                    need_group_fix.push(aid);
                }
            }
            if ex.client_id != parent_acc.id || ex.host != parent_acc.host {
                let mut patched = (*ex).clone();
                patched.client_id = parent_acc.id.clone();
                patched.host = parent_acc.host.clone();
                if patched.group_id.is_none() {
                    patched.group_id = Some(hme_group_id);
                }
                to_upsert.push(patched);
            }
        } else {
            to_upsert.push(EmailAccount {
                account_id: None,
                email: low_email.clone(),
                provider: "iCloud HME".to_string(),
                protocol: ProtocolType::Imap,
                host: parent_acc.host.clone(),
                port: 443,
                security: SecurityMode::Ssl,
                username: low_email.clone(),
                secret: String::new(),
                refresh_token: String::new(),
                client_id: parent_acc.id.clone(),
                tenant: "common".to_string(),
                oauth_provider: ICLOUD_HME_OAUTH_PROVIDER.to_string(),
                smtp_host: String::new(),
                smtp_port: 0,
                smtp_security: SecurityMode::Ssl,
                proxy_id: None,
                web_auth_status: "authorized".to_string(),
                totp_secret: String::new(),
                has_totp: false,
                has_oauth: false,
                realtime_idle: false,
                note: default_note,
                group_id: Some(hme_group_id),
                tags: Vec::new(),
                status,
                status_label: status.label().to_string(),
                status_detail: detail,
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
        let _ = db.update_accounts_group(&need_group_fix, Some(hme_group_id));
        changed = true;
    }

    Ok(changed)
}

/// 将已登录 iCloud+ 账号下的隐藏邮件别名（以及主 @icloud.com 收件箱）自动同步到主界面「邮箱」菜单；
/// 若 `official.icloud-hme-suite` 插件未安装或暂时停用，仅停止后台定时产号调度器，绝不物理删除 `icloud_hme` 虚拟账号及本地历史邮件/备注/`.eml`！
pub fn reconcile_icloud_hme_to_maildesk_accounts(
    db: &Database,
    paths: &AppPaths,
) -> Result<bool, String> {
    if !plugins::is_icloud_hme_plugin_active(db, paths) {
        global_runtime().stop_scheduler();
        return Ok(false);
    }
    reconcile_icloud_hme_entries_with_eml_dir(db, &paths.eml_dir)
}

#[derive(Debug, Clone)]
struct MailwsFolderEntry {
    guid: String,
    canonical_name: String,
}

#[derive(Debug, Clone)]
struct MailwsIndexRow {
    guid: String,
    part_guids: Vec<String>,
    to_emails: Vec<String>,
    from_raw: String,
    sender_name: String,
    subject: String,
    date_iso: Option<String>,
}

fn collect_all_json_objects<'a>(
    val: &'a Value,
    out: &mut Vec<&'a serde_json::Map<String, Value>>,
    depth: usize,
) {
    if depth > 6 {
        return;
    }
    match val {
        Value::Object(map) => {
            out.push(map);
            for child in map.values() {
                collect_all_json_objects(child, out, depth + 1);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_all_json_objects(item, out, depth + 1);
            }
        }
        _ => {}
    }
}

fn find_json_array<'a>(payload: &'a Value, keys: &[&str]) -> Vec<&'a Value> {
    if let Some(arr) = payload.as_array() {
        return arr.iter().collect();
    }
    if let Some(obj) = payload.as_object() {
        for k in keys {
            if let Some(arr) = obj.get(*k).and_then(Value::as_array) {
                return arr.iter().collect();
            }
        }
        for container in ["data", "result", "response"] {
            if let Some(inner) = obj.get(container) {
                if let Some(arr) = inner.as_array() {
                    return arr.iter().collect();
                }
                if let Some(inner_obj) = inner.as_object() {
                    for k in keys {
                        if let Some(arr) = inner_obj.get(*k).and_then(Value::as_array) {
                            return arr.iter().collect();
                        }
                    }
                }
            }
        }
    }
    Vec::new()
}

fn first_json_str(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> String {
    for k in keys {
        if let Some(v) = obj.get(*k) {
            if let Some(s) = v.as_str() {
                if !s.trim().is_empty() {
                    return s.trim().to_string();
                }
            } else if let Some(n) = v.as_i64() {
                return n.to_string();
            }
        }
    }
    String::new()
}

fn parse_display_name_and_email(raw: &str) -> (String, String) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (String::new(), String::new());
    }
    if let Some((before, inside)) = trimmed.rsplit_once('<') {
        let addr = inside.trim_end_matches('>').trim().to_string();
        let name = before
            .trim()
            .trim_matches(|c: char| c == '"' || c == '\'')
            .trim()
            .to_string();
        if addr.contains('@') {
            return (name, addr);
        }
    }
    let clean = trimmed
        .trim_matches(|c: char| c == '"' || c == '\'' || c == '<' || c == '>')
        .to_string();
    (String::new(), clean)
}

fn collect_emails_from_mailws_addr(val: Option<&Value>, out: &mut Vec<String>) {
    let Some(v) = val else {
        return;
    };
    match v {
        Value::String(s) => {
            for addr in extract_emails_from_recipient_fields(s, "[]") {
                if !out.contains(&addr) {
                    out.push(addr);
                }
            }
            for seg in s.split([',', ';', '\n']) {
                for addr in extract_emails_from_recipient_fields(seg, "[]") {
                    if !out.contains(&addr) {
                        out.push(addr);
                    }
                }
            }
        }
        Value::Object(map) => {
            let em = first_json_str(map, &["emailAddress", "address", "email", "mailbox", "value"]);
            for addr in extract_emails_from_recipient_fields(&em, "[]") {
                if !out.contains(&addr) {
                    out.push(addr);
                }
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_emails_from_mailws_addr(Some(item), out);
            }
        }
        _ => {}
    }
}

fn parse_mailws_date_value(dv: &Value) -> Option<String> {
    if let Some(n) = dv.as_i64() {
        if n > 0 {
            let secs = if n > 10_000_000_000 { n / 1000 } else { n };
            if let Some(dt) = DateTime::from_timestamp(secs, 0) {
                return Some(dt.to_rfc3339());
            }
        }
    } else if let Some(f) = dv.as_f64() {
        if f > 0.0 && f.is_finite() {
            let n = f as i64;
            let secs = if n > 10_000_000_000 { n / 1000 } else { n };
            if let Some(dt) = DateTime::from_timestamp(secs, 0) {
                return Some(dt.to_rfc3339());
            }
        }
    } else if let Some(s) = dv.as_str() {
        let t = s.trim();
        if !t.is_empty() {
            if let Ok(num) = t.parse::<i64>() {
                if num > 0 {
                    let secs = if num > 10_000_000_000 { num / 1000 } else { num };
                    if let Some(dt) = DateTime::from_timestamp(secs, 0) {
                        return Some(dt.to_rfc3339());
                    }
                }
            }
            if let Ok(dt) = DateTime::parse_from_rfc3339(t) {
                return Some(dt.to_rfc3339());
            }
            if let Ok(dt) = DateTime::parse_from_rfc2822(t) {
                return Some(dt.to_rfc3339());
            }
            return Some(t.to_string());
        }
    } else if let Some(arr) = dv.as_array() {
        // CoreMail timeArray 格式: [YYYY, MM, DD, hh, mm, ss]
        if arr.len() >= 3 {
            let y = arr.first().and_then(Value::as_i64).unwrap_or(0) as i32;
            let m = arr.get(1).and_then(Value::as_u64).unwrap_or(0) as u32;
            let d = arr.get(2).and_then(Value::as_u64).unwrap_or(0) as u32;
            let hh = arr.get(3).and_then(Value::as_u64).unwrap_or(0) as u32;
            let mm = arr.get(4).and_then(Value::as_u64).unwrap_or(0) as u32;
            let ss = arr.get(5).and_then(Value::as_u64).unwrap_or(0) as u32;
            if let Some(nd) = chrono::NaiveDate::from_ymd_opt(y, m, d)
                .and_then(|date| date.and_hms_opt(hh, mm, ss))
            {
                return Some(DateTime::<Utc>::from_naive_utc_and_offset(nd, Utc).to_rfc3339());
            }
        }
    }
    None
}

fn parse_mailws_folders(payload: &Value, include_archive: bool) -> Vec<MailwsFolderEntry> {
    let raw_items = find_json_array(payload, &["folders", "folder", "items", "collections"]);
    let mut candidate_maps: Vec<&serde_json::Map<String, Value>> = raw_items
        .into_iter()
        .filter_map(Value::as_object)
        .collect();
    if candidate_maps.is_empty() {
        collect_all_json_objects(payload, &mut candidate_maps, 0);
    }

    let mut inbox_candidate: Option<MailwsFolderEntry> = None;
    let mut junk_candidate: Option<MailwsFolderEntry> = None;
    let mut archive_candidate: Option<MailwsFolderEntry> = None;
    let mut first_valid_folder: Option<MailwsFolderEntry> = None;

    for obj in candidate_maps {
        let rec_type = first_json_str(obj, &["type", "recordType"]).to_ascii_lowercase();
        if rec_type.contains("metadata") || rec_type.contains("message") {
            continue;
        }
        let guid = first_json_str(obj, &["guid", "folderGuid", "folderGUID", "id"]);
        if guid.is_empty() {
            continue;
        }
        let guid_low = guid.to_ascii_lowercase();
        if guid_low == "folder:loaded" || guid_low.ends_with(":loaded") || guid_low == "root" {
            continue;
        }

        // 注意绝不能将 `type`（值为 CoreMail.Folder）放在 `folderType` / `role` 前面！
        let role = first_json_str(obj, &["role", "folderType", "specialUse", "kind"])
            .to_ascii_lowercase();
        let name = first_json_str(obj, &["displayName", "name", "localizedName", "folderName"]);
        let name_low = name.to_ascii_lowercase();

        // 跳过明确是已删除/草稿/已发送的系统目录作为默认兜底收件箱
        let is_non_incoming = role.contains("sent")
            || role.contains("draft")
            || role.contains("trash")
            || role.contains("deleted")
            || guid_low.contains("sent")
            || guid_low.contains("draft")
            || guid_low.contains("trash")
            || guid_low.contains("deleted");

        if !is_non_incoming && first_valid_folder.is_none() && (rec_type.contains("folder") || !name.is_empty() || guid_low.starts_with("folder:")) {
            first_valid_folder = Some(MailwsFolderEntry {
                guid: guid.clone(),
                canonical_name: "INBOX".to_string(),
            });
        }

        if role == "inbox"
            || role == "\\inbox"
            || role.contains("inbox")
            || guid_low == "folder:inbox"
            || guid_low == "inbox"
            || guid_low.ends_with(":inbox")
            || name_low == "inbox"
            || name.contains("收件")
        {
            inbox_candidate = Some(MailwsFolderEntry {
                guid,
                canonical_name: "INBOX".to_string(),
            });
        } else if role.contains("junk")
            || role.contains("spam")
            || guid_low.contains("junk")
            || guid_low.contains("spam")
            || name_low.contains("junk")
            || name_low.contains("spam")
            || name.contains("垃圾")
        {
            junk_candidate = Some(MailwsFolderEntry {
                guid,
                canonical_name: "Junk".to_string(),
            });
        } else if include_archive
            && (role.contains("archive")
                || guid_low.contains("archive")
                || name_low == "archive"
                || name.contains("归档"))
        {
            archive_candidate = Some(MailwsFolderEntry {
                guid,
                canonical_name: "Archive".to_string(),
            });
        }
    }

    let mut result = Vec::new();
    let mut seen_guids = HashSet::new();
    if let Some(inb) = inbox_candidate.or(first_valid_folder) {
        if seen_guids.insert(inb.guid.clone()) {
            result.push(inb);
        }
    }
    // 隐藏别名极易收到注册验证邮件，始终一并拉取 iCloud 垃圾邮件目录防止漏码
    if let Some(jnk) = junk_candidate {
        if seen_guids.insert(jnk.guid.clone()) {
            result.push(jnk);
        }
    }
    if let Some(arc) = archive_candidate {
        if seen_guids.insert(arc.guid.clone()) {
            result.push(arc);
        }
    }
    result
}

fn extract_part_guids_from_obj(obj: &serde_json::Map<String, Value>) -> Vec<String> {
    let mut guids = Vec::new();
    if let Some(parts) = obj.get("parts").and_then(Value::as_array) {
        for p in parts {
            match p {
                Value::String(s) if !s.trim().is_empty() => {
                    let g = s.trim().to_string();
                    if !guids.contains(&g) {
                        guids.push(g);
                    }
                }
                Value::Object(po) => {
                    let g = first_json_str(po, &["guid", "partGuid", "id"]);
                    if !g.is_empty() && !guids.contains(&g) {
                        guids.push(g);
                    }
                }
                _ => {}
            }
        }
    }
    guids
}

fn extract_sender_from_obj(obj: &serde_json::Map<String, Value>) -> (String, String) {
    if let Some(from_val) = obj.get("from").or_else(|| obj.get("sender")) {
        match from_val {
            Value::String(s) => {
                let (name, addr) = parse_display_name_and_email(s);
                if !addr.is_empty() {
                    return (name, addr);
                }
            }
            Value::Object(m) => {
                let name = first_json_str(m, &["name", "displayName", "personalName"]);
                let addr = first_json_str(m, &["emailAddress", "address", "email", "mailbox"]);
                let (parsed_n, parsed_a) = parse_display_name_and_email(&addr);
                return (
                    if !name.is_empty() { name } else { parsed_n },
                    if !parsed_a.is_empty() { parsed_a } else { addr },
                );
            }
            Value::Array(arr) => {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        let (name, addr) = parse_display_name_and_email(s);
                        if !addr.is_empty() {
                            return (name, addr);
                        }
                    } else if let Some(m) = item.as_object() {
                        let name = first_json_str(m, &["name", "displayName", "personalName"]);
                        let addr =
                            first_json_str(m, &["emailAddress", "address", "email", "mailbox"]);
                        if !addr.is_empty() {
                            let (parsed_n, parsed_a) = parse_display_name_and_email(&addr);
                            return (
                                if !name.is_empty() { name } else { parsed_n },
                                if !parsed_a.is_empty() { parsed_a } else { addr },
                            );
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let fb = first_json_str(obj, &["fromAddress"]);
    parse_display_name_and_email(&fb)
}

fn parse_mailws_index_rows(payload: &Value) -> Vec<MailwsIndexRow> {
    let raw_items = find_json_array(payload, &["messages", "items", "message", "emails"]);
    let mut candidate_maps: Vec<&serde_json::Map<String, Value>> = raw_items
        .into_iter()
        .filter_map(Value::as_object)
        .collect();
    if candidate_maps.is_empty() {
        collect_all_json_objects(payload, &mut candidate_maps, 0);
    }

    let mut rows = Vec::new();
    let mut seen_guids = HashSet::new();
    for obj in candidate_maps {
        let rec_type = first_json_str(obj, &["type", "recordType"]);
        let rec_low = rec_type.to_ascii_lowercase();
        if rec_low.contains("metadata")
            || rec_low.contains("folder")
            || rec_low == "coremail.messagepart"
        {
            continue;
        }
        let guid = first_json_str(obj, &["guid", "messageGuid", "messageId", "id"]);
        if guid.is_empty() || guid.starts_with("messagepart:") || guid.starts_with("folder:") {
            continue;
        }
        // 若是递归扫描出来的嵌套对象，要求至少带有 CoreMail.Message 类型标记或 subject/from/parts 字段
        if rec_type.is_empty()
            && obj.get("subject").is_none()
            && obj.get("from").is_none()
            && obj.get("parts").is_none()
        {
            continue;
        }
        if !seen_guids.insert(guid.clone()) {
            continue;
        }

        let part_guids = extract_part_guids_from_obj(obj);
        let mut to_emails = Vec::new();
        for key in [
            "to",
            "recipients",
            "toRecipients",
            "cc",
            "bcc",
            "deliveredTo",
            "originalRecipient",
        ] {
            collect_emails_from_mailws_addr(obj.get(key), &mut to_emails);
        }
        let (sender_name, from_raw) = extract_sender_from_obj(obj);
        let subject = first_json_str(obj, &["subject", "title"]);

        let mut date_iso = None;
        for dk in [
            "dateReceived",
            "receivedDate",
            "sentDate",
            "dateSent",
            "date",
            "timestamp",
        ] {
            if let Some(dv) = obj.get(dk) {
                if let Some(parsed_iso) = parse_mailws_date_value(dv) {
                    date_iso = Some(parsed_iso);
                    break;
                }
            }
        }

        rows.push(MailwsIndexRow {
            guid,
            part_guids,
            to_emails,
            from_raw,
            sender_name,
            subject,
            date_iso,
        });
    }
    rows
}

fn extract_rfc822_envelope_recipients(raw: &[u8]) -> Vec<String> {
    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .or_else(|| raw.windows(2).position(|w| w == b"\n\n"))
        .unwrap_or_else(|| raw.len().min(16384));
    let header_str = String::from_utf8_lossy(&raw[..header_end]);
    extract_envelope_recipients_from_header_text(&header_str)
}

fn extract_envelope_recipients_from_header_text(header_str: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(re) = Regex::new(
        r"(?im)(?:^(?:Delivered-To|X-Original-To|Envelope-To|X-Envelope-To|Original-Recipient|To|Cc)\s*:\s*([^\r\n]+)|\bfor\s+<([A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,})>)",
    ) {
        if let Ok(email_re) = Regex::new(r"(?i)[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}") {
            for cap in re.captures_iter(header_str) {
                if let Some(line_m) = cap.get(1) {
                    for em in email_re.find_iter(line_m.as_str()) {
                        let addr = em.as_str().trim().to_ascii_lowercase();
                        if !out.contains(&addr) {
                            out.push(addr);
                        }
                    }
                } else if let Some(for_m) = cap.get(2) {
                    let addr = for_m.as_str().trim().to_ascii_lowercase();
                    if !out.contains(&addr) {
                        out.push(addr);
                    }
                }
            }
        }
    }
    out
}

fn looks_like_html_fragment(s: &str) -> bool {
    let low = s.to_ascii_lowercase();
    low.contains("<html")
        || low.contains("<!doctype html")
        || low.contains("<body")
        || low.contains("<table")
        || low.contains("<div")
        || low.contains("<span")
        || low.contains("<p>")
        || low.contains("<p ")
        || low.contains("<br")
        || low.contains("<a ")
}

/// 解析 `/wm/message` (`method: "get"`) 返回的 `CoreMail.MessageDetail`（兼容顶层 JSON Array 与嵌套 Object）
fn build_message_from_rpc_detail(
    detail_payload: &Value,
    idx_row: &MailwsIndexRow,
    folder: &str,
    keywords: &[String],
    custom_pattern: &str,
) -> (ParsedMailMessage, Vec<String>, String) {
    let mut all_objs = Vec::new();
    collect_all_json_objects(detail_payload, &mut all_objs, 0);

    let mut subject = idx_row.subject.clone();
    let mut sender = idx_row.from_raw.clone();
    let mut sender_name = idx_row.sender_name.clone();
    let mut received_at = idx_row.date_iso.clone();
    let mut recipients = idx_row.to_emails.clone();
    let mut header_dump = String::new();
    let mut plain_chunks: Vec<String> = Vec::new();
    let mut html_chunks: Vec<String> = Vec::new();
    let mut unfetched_part_guids: Vec<String> = Vec::new();

    for obj in &all_objs {
        let rec_type = first_json_str(obj, &["recordType", "type"]).to_ascii_lowercase();
        let is_part_obj = rec_type.contains("messagepart")
            || (obj.get("content").is_some() && obj.get("subject").is_none());

        if !is_part_obj {
            if subject.is_empty() {
                let s = first_json_str(obj, &["subject", "title"]);
                if !s.is_empty() {
                    subject = s;
                }
            }
            if sender.is_empty() {
                let (sn, sr) = extract_sender_from_obj(obj);
                if !sr.is_empty() {
                    sender = sr;
                    if sender_name.is_empty() {
                        sender_name = sn;
                    }
                }
            }
            if received_at.is_none() {
                for dk in [
                    "dateReceived",
                    "receivedDate",
                    "sentDate",
                    "dateSent",
                    "date",
                    "timestamp",
                ] {
                    if let Some(dv) = obj.get(dk) {
                        if let Some(iso) = parse_mailws_date_value(dv) {
                            received_at = Some(iso);
                            break;
                        }
                    }
                }
            }
            for rk in [
                "to",
                "cc",
                "bcc",
                "recipients",
                "toRecipients",
                "deliveredTo",
                "originalRecipient",
            ] {
                collect_emails_from_mailws_addr(obj.get(rk), &mut recipients);
            }
            for hk in ["longHeaders", "headers", "rawHeaders", "header"] {
                if let Some(hv) = obj.get(hk) {
                    if let Some(hs) = hv.as_str() {
                        header_dump.push_str(hs);
                        header_dump.push('\n');
                        for addr in extract_envelope_recipients_from_header_text(hs) {
                            if !recipients.contains(&addr) {
                                recipients.push(addr);
                            }
                        }
                    } else if hv.is_object() || hv.is_array() {
                        let serialized = hv.to_string();
                        header_dump.push_str(&serialized);
                        header_dump.push('\n');
                        for addr in extract_envelope_recipients_from_header_text(&serialized) {
                            if !recipients.contains(&addr) {
                                recipients.push(addr);
                            }
                        }
                    }
                }
            }
            for tk in ["textBody", "plainText", "plainTextBody", "bodyText", "text"] {
                if let Some(s) = obj.get(tk).and_then(Value::as_str) {
                    if !s.trim().is_empty() && !plain_chunks.iter().any(|x| x == s) {
                        plain_chunks.push(s.to_string());
                    }
                }
            }
            for hk in ["htmlBody", "bodyHtml", "html"] {
                if let Some(s) = obj.get(hk).and_then(Value::as_str) {
                    if !s.trim().is_empty() && !html_chunks.iter().any(|x| x == s) {
                        html_chunks.push(s.to_string());
                    }
                }
            }
        }

        // 处理 parts 数组内的各个子段或独立的 MessagePart 对象
        if let Some(parts) = obj.get("parts").and_then(Value::as_array) {
            for p in parts {
                if let Some(po) = p.as_object() {
                    let c = first_json_str(po, &["content", "body", "text", "value", "data"]);
                    let ctype =
                        first_json_str(po, &["contentType", "mimeType", "type"]).to_ascii_lowercase();
                    if c.is_empty() {
                        let pg = first_json_str(po, &["guid", "partGuid"]);
                        if !pg.is_empty() && !unfetched_part_guids.contains(&pg) {
                            unfetched_part_guids.push(pg);
                        }
                    } else if ctype.contains("html") || looks_like_html_fragment(&c) {
                        if !html_chunks.iter().any(|x| x == &c) {
                            html_chunks.push(c);
                        }
                    } else if !plain_chunks.iter().any(|x| x == &c) {
                        plain_chunks.push(c);
                    }
                }
            }
        } else if is_part_obj {
            let c = first_json_str(obj, &["content", "body", "text", "value", "data"]);
            let ctype =
                first_json_str(obj, &["contentType", "mimeType", "type"]).to_ascii_lowercase();
            if !c.is_empty() {
                if ctype.contains("html") || looks_like_html_fragment(&c) {
                    if !html_chunks.iter().any(|x| x == &c) {
                        html_chunks.push(c);
                    }
                } else if !plain_chunks.iter().any(|x| x == &c) {
                    plain_chunks.push(c);
                }
            }
        }
    }

    let mut html_body = html_chunks.join("\n");
    let mut text_body = plain_chunks.join("\n");
    if html_body.is_empty() && looks_like_html_fragment(&text_body) {
        html_body = text_body.clone();
        text_body = html_to_text(&html_body);
    } else if text_body.is_empty() && !html_body.is_empty() {
        text_body = html_to_text(&html_body);
    }

    let web_html_body = if !html_body.is_empty() {
        prepare_email_web_document(&html_body, &HashMap::new(), &HashMap::new())
    } else {
        String::new()
    };
    let search_blob = format!("{}\n{}", subject, text_body);
    let matched_values =
        extract_matches(&search_blob, keywords, custom_pattern).unwrap_or_default();
    let action_links = extract_action_links(&subject, &text_body, &html_body);

    let msg = ParsedMailMessage {
        provider_message_id: format!("icloud-wm:{}", idx_row.guid),
        transport_id: idx_row.guid.clone(),
        folder: folder.to_string(),
        subject,
        sender,
        sender_name,
        catch_all_recipient: recipients.first().cloned().unwrap_or_default(),
        recipients,
        received_at,
        text_body,
        html_body,
        web_html_body,
        matched_values,
        action_links,
        attachments: Vec::new(),
        eml_path: String::new(),
        raw_eml: Vec::new(),
    };
    (msg, unfetched_part_guids, header_dump)
}

/// 通过已登录的 iCloud Web 会话（mailws）免密拉取收件箱与垃圾箱邮件，并按收件地址精准分发到每个隐藏别名或主收件箱下
pub async fn sync_icloud_hme_mailws_for_hme_account(
    db: &Database,
    paths: &AppPaths,
    runtime: &ICloudHmeRuntime,
    logger: &AppLogger,
    hme_account_id: &str,
    target_maildesk_aid: Option<i64>,
    proxy_override: Option<&ProxyConfig>,
    force_fresh: bool,
) -> Result<(usize, usize, String), String> {
    if !plugins::is_icloud_hme_plugin_active(db, paths) {
        return Err(
            "「iCloud 隐藏邮件别名套件」插件当前未安装或已停用，已拦截云端收信请求".to_string(),
        );
    }
    let lock = runtime.account_mailws_lock(hme_account_id);
    let _sync_guard = lock.lock().await;

    if !force_fresh {
        if let Ok(mut guard) = runtime.mailws_recent_sync.lock() {
            if let Some(cached) = guard.get_mut(hme_account_id) {
                if cached.synced_at.elapsed() < Duration::from_secs(15) {
                    if let Some(aid) = target_maildesk_aid {
                        if let Some((f, ins)) = cached.remaining_by_aid.remove(&aid) {
                            let det = if ins > 0 {
                                format!("新增 {ins} 封邮件")
                            } else {
                                cached.idle_detail.clone()
                            };
                            return Ok((f, ins, det));
                        }
                        return Ok((0, 0, cached.idle_detail.clone()));
                    }
                    return Ok((
                        cached.total_fetched,
                        cached.total_inserted,
                        cached.idle_detail.clone(),
                    ));
                }
            }
        }
    }

    let (
        host,
        cookies,
        acc_real_email,
        mut acc_icloud_email,
        mut acc_forward_to,
        mut alias_emails_set,
        snapshot_updated_at,
    ) = {
        let state = load_hme_state(db);
        let acc = state
            .accounts
            .get(hme_account_id)
            .ok_or_else(|| "找不到关联的 iCloud+ 主账号，请打开 iCloud 隐藏别名工作台检查".to_string())?;
        let cookies = decrypt_cookies_map(db, &acc.encrypted_cookies)?;
        let aliases: HashSet<String> = state
            .aliases_by_account
            .get(hme_account_id)
            .map(|list| {
                list.iter()
                    .map(|a| a.email.trim().to_ascii_lowercase())
                    .collect()
            })
            .unwrap_or_default();
        (
            acc.host.clone(),
            cookies,
            acc.real_email.trim().to_ascii_lowercase(),
            acc.icloud_email.trim().to_ascii_lowercase(),
            acc.forward_to_email.trim().to_ascii_lowercase(),
            aliases,
            acc.updated_at.clone(),
        )
    };

    let fallback_proxy = if proxy_override.is_none() {
        resolve_hme_proxy(db)
    } else {
        None
    };
    let effective_proxy = proxy_override.or(fallback_proxy.as_ref());

    let mut client = ICloudHmeClient::new(cookies, &host, effective_proxy)?;

    // 若之前尚未记录过 forward_to_email，顺带刷新一次 /v2/hme/list 元信息与最新云端别名
    if acc_forward_to.is_empty() || force_fresh {
        if let Ok((cloud_aliases, fwd, fwd_emails, disc_ic)) = client.list_aliases_with_meta().await
        {
            if !fwd.is_empty() {
                acc_forward_to = fwd.clone();
            }
            if acc_icloud_email.is_empty() {
                if let Some(ic) = disc_ic {
                    acc_icloud_email = ic;
                }
            }
            if !cloud_aliases.is_empty() || !fwd_emails.is_empty() {
                for ca in &cloud_aliases {
                    alias_emails_set.insert(ca.email.trim().to_ascii_lowercase());
                }
                if let Ok(_g) = runtime.state_lock.lock() {
                    let mut st = load_hme_state(db);
                    let prev = st
                        .aliases_by_account
                        .get(hme_account_id)
                        .cloned()
                        .unwrap_or_default();
                    let merged = if cloud_aliases.is_empty() {
                        prev
                    } else {
                        merge_cloud_and_local_aliases(cloud_aliases, &prev)
                    };
                    let total_c = merged.len();
                    let active_c = merged.iter().filter(|x| x.active).count();
                    if let Some(a) = st.accounts.get_mut(hme_account_id) {
                        a.alias_total = total_c;
                        a.alias_active = active_c;
                        if !acc_forward_to.is_empty() {
                            a.forward_to_email = acc_forward_to.clone();
                        }
                        if !fwd_emails.is_empty() {
                            a.forward_to_emails = normalize_forward_to_candidates(
                                &fwd_emails,
                                &a.forward_to_email,
                            );
                        } else {
                            a.forward_to_emails = normalize_forward_to_candidates(
                                &a.forward_to_emails,
                                &a.forward_to_email,
                            );
                        }
                        if a.icloud_email.is_empty() && !acc_icloud_email.is_empty() {
                            a.icloud_email = acc_icloud_email.clone();
                        }
                    }
                    st.aliases_by_account
                        .insert(hme_account_id.to_string(), merged);
                    let _ = save_hme_state(db, &st);
                }
            }
        }
    }

    let is_external_forward = !acc_forward_to.is_empty()
        && !acc_forward_to.ends_with("@icloud.com")
        && !acc_forward_to.ends_with("@me.com")
        && !acc_forward_to.ends_with("@mac.com");

    let (mail_host, dsid) = match client.ensure_mailws_session().await {
        Ok(pair) => pair,
        Err(err) => {
            // 若该 Apple ID 未开启 @icloud.com 邮箱，而是将所有隐藏别名直接转发到外部邮箱（如 QQ/Gmail/Outlook）
            if is_external_forward && err.contains("尚未在 iCloud 中开启邮件收件箱") {
                let _ = reconcile_icloud_hme_to_maildesk_accounts(db, paths);
                let fwd_in_maildesk = db
                    .find_accounts_by_email(&acc_forward_to)
                    .unwrap_or_default()
                    .iter()
                    .any(|a| !is_icloud_hme_alias_account(a));
                let hint = if fwd_in_maildesk {
                    format!("隐藏别名已关联转发邮箱 {acc_forward_to}，收取该邮箱即可自动归集")
                } else {
                    format!("隐藏别名正转发至 {acc_forward_to}，请将该邮箱添加至 MailDesk 即可收信")
                };
                logger.info(&format!("[iCloud HME] {hint}"));
                return Ok((0, 0, hint));
            }

            let friendly = friendly_icloud_error(Some(&err));
            let lower = err.to_ascii_lowercase();
            if lower.contains("401")
                || lower.contains("403")
                || lower.contains("421")
                || lower.contains("cookie")
                || lower.contains("session")
                || err.contains("会话无效")
            {
                if let Ok(_g) = runtime.state_lock.lock() {
                    let mut st = load_hme_state(db);
                    if let Some(a) = st.accounts.get_mut(hme_account_id) {
                        a.status = "error".to_string();
                        a.last_error = Some(err.clone());
                    }
                    let _ = save_hme_state(db, &st);
                }
            }
            logger.warn(&format!("[iCloud HME] mailws 会话握手失败: {err}"));
            return Err(friendly);
        }
    };

    let client_uuid = Uuid::new_v4().to_string();

    // 预热 /wm/preference 以交换 Webmail 专属 Set-Cookie 并自动补全主 @icloud.com 地址
    if let Some(pref_ic) = client
        .warmup_mailws_preference(&mail_host, &dsid, &client_uuid)
        .await
    {
        if acc_icloud_email.is_empty() {
            acc_icloud_email = pref_ic.clone();
            if let Ok(_g) = runtime.state_lock.lock() {
                let mut st = load_hme_state(db);
                if let Some(a) = st.accounts.get_mut(hme_account_id) {
                    if a.icloud_email.trim().is_empty() {
                        a.icloud_email = pref_ic;
                    }
                }
                let _ = save_hme_state(db, &st);
            }
        }
    }

    // 确保所有隐藏别名与主 @icloud.com 收件箱均已同步到主「邮箱」列表中
    let _ = reconcile_icloud_hme_to_maildesk_accounts(db, paths);

    let ent = db.load_enterprise_settings();

    // CoreMail `/wm/folder` `list` 标准协议不携带 `params`（若某节点要求空对象则自动回退）
    let folders_payload = match client
        .mailws_rpc(&mail_host, &dsid, &client_uuid, "/wm/folder", "list", None)
        .await
    {
        Ok(p) => p,
        Err(_first_err) => {
            client
                .mailws_rpc(
                    &mail_host,
                    &dsid,
                    &client_uuid,
                    "/wm/folder",
                    "list",
                    Some(json!({})),
                )
                .await?
        }
    };
    let folders = parse_mailws_folders(&folders_payload, ent.include_special);
    if folders.is_empty() {
        let preview: String = folders_payload.to_string().chars().take(240).collect();
        logger.warn(&format!(
            "[iCloud HME] 未能从 {mail_host} 解析到收件箱目录: {preview}"
        ));
        return Err("未能从 iCloud Webmail 获取收件箱目录".to_string());
    }

    // 构建「别名/主邮箱 -> MailDesk EmailAccount」路由表及已知 GUID 集合
    let all_db_accounts = db.list_accounts()?;
    let mut route_map: HashMap<String, EmailAccount> = HashMap::new();
    let mut known_guids: HashSet<String> = HashSet::new();
    let mut owned_alias_account_ids: Vec<i64> = Vec::new();
    let mut primary_inbox_account: Option<EmailAccount> = None;

    for db_acc in &all_db_accounts {
        let em_low = db_acc.email.trim().to_ascii_lowercase();
        let belongs = (is_icloud_hme_alias_account(db_acc) && db_acc.client_id == hme_account_id)
            || alias_emails_set.contains(&em_low)
            || (!acc_icloud_email.is_empty() && em_low == acc_icloud_email)
            || (!acc_real_email.is_empty() && em_low == acc_real_email);
        if belongs {
            if let Some(aid) = db_acc.account_id {
                if is_icloud_hme_alias_account(db_acc) {
                    owned_alias_account_ids.push(aid);
                }
                if let Ok(known) = db.known_transport_ids(aid) {
                    for (_f, tid) in known {
                        known_guids.insert(tid);
                    }
                }
            }
            if !acc_icloud_email.is_empty() && em_low == acc_icloud_email {
                primary_inbox_account = Some(db_acc.clone());
            }
            // 若同名邮箱同时存在虚拟行与手动账号，优先路由到当前 HME 虚拟账号组下展示
            if !route_map.contains_key(&em_low) || is_icloud_hme_alias_account(db_acc) {
                route_map.insert(em_low, db_acc.clone());
            }
        }
    }

    let max_new_downloads = ent.max_messages.clamp(40, 160) as usize;
    let mut downloaded_new = 0usize;
    let mut cloud_total_seen = 0usize;
    let mut per_account_batches: HashMap<i64, Vec<ParsedMailMessage>> = HashMap::new();

    for (folder_idx, folder) in folders.iter().enumerate() {
        for page in 0..2usize {
            if downloaded_new >= max_new_downloads {
                break;
            }
            // Apple CoreMail `/wm/message` `list` 标准 `selected` 为 1 基下标（第 1 页为 1，第 2 页为 101）
            let selected_one_based = page * 100 + 1;
            let first_try = client
                .mailws_rpc(
                    &mail_host,
                    &dsid,
                    &client_uuid,
                    "/wm/message",
                    "list",
                    Some(json!({
                        "guid": folder.guid,
                        "sorttype": "Date",
                        "sortorder": "descending",
                        "searchtype": Value::Null,
                        "searchtext": Value::Null,
                        "requesttype": "index",
                        "selected": selected_one_based,
                        "count": 100,
                        "rollbackslot": "0.0"
                    })),
                )
                .await;

            let mut index_rows = match first_try {
                Ok(ref p) => parse_mailws_index_rows(p),
                Err(_) => Vec::new(),
            };

            // 兼容回退：若第 1 页使用 1 基下标报错或返回 0 条，自动尝试一次 0 基下标 `selected: 0`
            if page == 0 && (first_try.is_err() || index_rows.is_empty()) {
                match client
                    .mailws_rpc(
                        &mail_host,
                        &dsid,
                        &client_uuid,
                        "/wm/message",
                        "list",
                        Some(json!({
                            "guid": folder.guid,
                            "sorttype": "Date",
                            "sortorder": "descending",
                            "requesttype": "index",
                            "selected": 0,
                            "count": 100,
                            "rollbackslot": "0.0"
                        })),
                    )
                    .await
                {
                    Ok(alt_p) => {
                        let alt_rows = parse_mailws_index_rows(&alt_p);
                        if !alt_rows.is_empty() || first_try.is_err() {
                            index_rows = alt_rows;
                        }
                    }
                    Err(alt_err) => {
                        if let Err(primary_err) = first_try {
                            logger.warn(&format!(
                                "[iCloud HME] 拉取目录 {} ({}) 邮件列表失败: {} / {}",
                                folder.canonical_name, folder.guid, primary_err, alt_err
                            ));
                            if folder_idx == 0 {
                                return Err(format!("读取 iCloud 收件箱邮件列表失败: {primary_err}"));
                            }
                            break;
                        }
                    }
                }
            } else if let Err(e) = first_try {
                logger.warn(&format!(
                    "[iCloud HME] 拉取目录 {} 第 {} 页失败: {e}",
                    folder.canonical_name,
                    page + 1
                ));
                break;
            }

            let raw_len = index_rows.len();
            cloud_total_seen += raw_len;
            if raw_len == 0 {
                break;
            }

            for row in &index_rows {
                if downloaded_new >= max_new_downloads {
                    break;
                }
                if known_guids.contains(&row.guid) {
                    continue;
                }
                let already_non_alias = runtime
                    .seen_non_alias_guids
                    .lock()
                    .ok()
                    .map(|g| g.contains(&row.guid))
                    .unwrap_or(false);
                if already_non_alias {
                    continue;
                }

                downloaded_new += 1;
                let mut envelope_addrs = row.to_emails.clone();

                // 1. 优先通过 CoreMail 官方 `/wm/message` (`method: "get"`) + 真实 `part.guid` 拉取完整消息头与正文
                let req_parts = if !row.part_guids.is_empty() {
                    json!(row.part_guids)
                } else {
                    json!(["HEADER", "TEXT", "HTML", "ATTACHMENTS", "STRUCTURE"])
                };

                let mut detail_payload = match client
                    .mailws_rpc(
                        &mail_host,
                        &dsid,
                        &client_uuid,
                        "/wm/message",
                        "get",
                        Some(json!({
                            "guid": row.guid,
                            "parts": req_parts
                        })),
                    )
                    .await
                {
                    Ok(p) => p,
                    Err(_) => client
                        .mailws_rpc(
                            &mail_host,
                            &dsid,
                            &client_uuid,
                            "/wm/message",
                            "get",
                            Some(json!({ "guid": row.guid })),
                        )
                        .await
                        .unwrap_or_else(|_| json!({})),
                };

                let (mut parsed_msg, unfetched_parts, mut header_dump) = build_message_from_rpc_detail(
                    &detail_payload,
                    row,
                    &folder.canonical_name,
                    &ent.extract_keywords,
                    &ent.extract_pattern,
                );

                // 若索引未带 part_guids，而第一次 get 返回了真实 part.guid 列表但尚未内联正文，补拉一次正文分片
                if parsed_msg.text_body.is_empty()
                    && parsed_msg.html_body.is_empty()
                    && !unfetched_parts.is_empty()
                {
                    if let Ok(second_payload) = client
                        .mailws_rpc(
                            &mail_host,
                            &dsid,
                            &client_uuid,
                            "/wm/message",
                            "get",
                            Some(json!({
                                "guid": row.guid,
                                "parts": unfetched_parts
                            })),
                        )
                        .await
                    {
                        detail_payload = second_payload;
                        let (rebuilt, _, extra_hdr) = build_message_from_rpc_detail(
                            &detail_payload,
                            row,
                            &folder.canonical_name,
                            &ent.extract_keywords,
                            &ent.extract_pattern,
                        );
                        parsed_msg = rebuilt;
                        header_dump.push('\n');
                        header_dump.push_str(&extra_hdr);
                    }
                }

                // 2. 若开启了保存 .eml 原件，或 JSON-RPC 未能返回正文/收件人（如纯 BCC 密送），尝试拉取原始 RFC822 字节流补全
                let need_raw = ent.save_eml
                    || (parsed_msg.text_body.is_empty() && parsed_msg.html_body.is_empty())
                    || (parsed_msg.recipients.is_empty() && envelope_addrs.is_empty());
                if need_raw {
                    if let Ok(raw_bytes) = client
                        .fetch_mailws_raw_rfc822(&mail_host, &dsid, &client_uuid, &row.guid)
                        .await
                    {
                        for env_addr in extract_rfc822_envelope_recipients(&raw_bytes) {
                            if !envelope_addrs.contains(&env_addr) {
                                envelope_addrs.push(env_addr);
                            }
                        }
                        if let Ok(mut raw_pm) = parse_raw_email(
                            &raw_bytes,
                            &folder.canonical_name,
                            &ent.extract_keywords,
                            &ent.extract_pattern,
                            ent.save_eml,
                        ) {
                            raw_pm.transport_id = row.guid.clone();
                            raw_pm.provider_message_id = format!("icloud-wm:{}", row.guid);
                            if raw_pm.received_at.is_none() {
                                raw_pm.received_at = parsed_msg.received_at.clone().or_else(|| row.date_iso.clone());
                            }
                            if raw_pm.subject.trim().is_empty() && !parsed_msg.subject.is_empty() {
                                raw_pm.subject = parsed_msg.subject.clone();
                            }
                            if raw_pm.sender.trim().is_empty() && !parsed_msg.sender.is_empty() {
                                raw_pm.sender = parsed_msg.sender.clone();
                                raw_pm.sender_name = parsed_msg.sender_name.clone();
                            }
                            for addr in &parsed_msg.recipients {
                                if !raw_pm.recipients.contains(addr) {
                                    raw_pm.recipients.push(addr.clone());
                                }
                            }
                            parsed_msg = raw_pm;
                        }
                    }
                }

                for rec in &parsed_msg.recipients {
                    let low = rec.trim().to_ascii_lowercase();
                    if !low.is_empty() && !envelope_addrs.contains(&low) {
                        envelope_addrs.push(low);
                    }
                }
                if !parsed_msg.catch_all_recipient.trim().is_empty() {
                    let low = parsed_msg.catch_all_recipient.trim().to_ascii_lowercase();
                    if !envelope_addrs.contains(&low) {
                        envelope_addrs.push(low);
                    }
                }

                // 3. 优先投递给命中的隐藏别名账号
                let mut matched_targets: Vec<EmailAccount> = envelope_addrs
                    .iter()
                    .filter(|addr| alias_emails_set.contains(*addr))
                    .filter_map(|addr| route_map.get(addr).cloned())
                    .collect();

                // 若信封收件人未直接命中别名（例如发件方采用 BCC 密送），扫描邮件头及正文页脚中的别名邮箱地址
                if matched_targets.is_empty() && !alias_emails_set.is_empty() {
                    let haystack = format!(
                        "{}\n{}\n{}",
                        header_dump.to_ascii_lowercase(),
                        parsed_msg.text_body.to_ascii_lowercase(),
                        parsed_msg.html_body.to_ascii_lowercase()
                    );
                    if let Ok(ic_re) =
                        Regex::new(r"[a-z0-9._%+-]+@(?:icloud\.com|me\.com|mac\.com)")
                    {
                        for m in ic_re.find_iter(&haystack) {
                            let cand = m.as_str();
                            if alias_emails_set.contains(cand) {
                                if let Some(acc_hit) = route_map.get(cand) {
                                    matched_targets.push(acc_hit.clone());
                                }
                            }
                        }
                    }
                }

                // 4. 若不属于任何隐藏别名，尝试按收件人投递给主邮箱；仍未命中时兜底归入当前 iCloud+ 主收件箱，绝不丢信
                if matched_targets.is_empty() {
                    for addr in &envelope_addrs {
                        if let Some(main_acc) = route_map.get(addr) {
                            matched_targets.push(main_acc.clone());
                            break;
                        }
                    }
                }
                if matched_targets.is_empty() {
                    if let Some(ref pri) = primary_inbox_account {
                        matched_targets.push(pri.clone());
                    }
                }

                if matched_targets.is_empty() {
                    if !envelope_addrs.is_empty() {
                        if let Ok(mut g) = runtime.seen_non_alias_guids.lock() {
                            g.put(row.guid.clone(), ());
                        }
                    }
                    continue;
                }

                known_guids.insert(row.guid.clone());
                let mut seen_aids = HashSet::new();
                for target_acc in matched_targets {
                    let Some(aid) = target_acc.account_id else {
                        continue;
                    };
                    if !seen_aids.insert(aid) {
                        continue;
                    }
                    let mut clone_msg = parsed_msg.clone();
                    let target_low = target_acc.email.trim().to_ascii_lowercase();
                    clone_msg.catch_all_recipient = target_low.clone();
                    if !clone_msg.recipients.iter().any(|r| r.eq_ignore_ascii_case(&target_low)) {
                        clone_msg.recipients.push(target_low);
                    }
                    if ent.save_eml && !clone_msg.raw_eml.is_empty() {
                        if let Ok(saved_path) = save_eml_atomic(
                            &paths.eml_dir,
                            aid,
                            &clone_msg.folder,
                            &clone_msg.provider_message_id,
                            &clone_msg.raw_eml,
                        ) {
                            clone_msg.eml_path = saved_path;
                        }
                    }
                    per_account_batches.entry(aid).or_default().push(clone_msg);
                }
                parsed_msg.raw_eml.clear();
            }

            if raw_len < 100 {
                break;
            }
        }
    }

    // 按 Cookie Key 合并写回可能旋转更新的 mailws Set-Cookie（若期间母号已被新登录更新则保留新登录最新值）
    merge_and_persist_rotated_hme_cookies(
        db,
        runtime,
        hme_account_id,
        snapshot_updated_at.as_deref(),
        &client.cookies,
        true,
    );

    let mut total_fetched = 0usize;
    let mut total_inserted = 0usize;
    let mut per_aid_counts: HashMap<i64, (usize, usize)> = HashMap::new();
    let mut updated_aids: HashSet<i64> = HashSet::new();

    for (aid, mut batch) in per_account_batches {
        let fetched_len = batch.len();
        total_fetched += fetched_len;
        plugins::apply_enabled_extractor_plugins_to_messages(db, paths, &mut batch);
        let newly = db.save_messages_returning_new(aid, &batch).unwrap_or_default();
        let ins_len = newly.len();
        total_inserted += ins_len;
        per_aid_counts.insert(aid, (fetched_len, ins_len));

        if !newly.is_empty() {
            if let Ok(Some(acc_row)) = db.get_account(aid) {
                run_automation_for_messages(db, &acc_row, &newly, effective_proxy).await;
                plugins::run_enabled_automation_plugins_for_messages(
                    db,
                    paths,
                    logger,
                    &acc_row,
                    &newly,
                    effective_proxy,
                )
                .await;
            }
            let detail = format!("新增 {ins_len} 封邮件");
            let _ = db.update_account_status(aid, AccountStatus::Success, &detail);
            updated_aids.insert(aid);
        }
    }

    // 若云端 iCloud 邮箱 0 封信且检测到 Apple HME 配置了转发到外部非 iCloud 邮箱，给出清晰精准指引
    let external_fwd_missing = cloud_total_seen == 0
        && is_external_forward
        && !all_db_accounts.iter().any(|a| {
            !is_icloud_hme_alias_account(a) && a.email.trim().eq_ignore_ascii_case(&acc_forward_to)
        });

    let idle_detail = if external_fwd_missing {
        format!("别名正转发至外部邮箱 {acc_forward_to}，请添加该接收邮箱")
    } else {
        "iCloud 免密云端同步正常".to_string()
    };

    for aid in owned_alias_account_ids {
        if !updated_aids.contains(&aid) {
            let _ = db.update_account_status(aid, AccountStatus::Success, &idle_detail);
        }
    }

    logger.info(&format!(
        "[iCloud HME] mailws ({mail_host}) 同步完成：云端扫描 {cloud_total_seen} 封，新解析 {downloaded_new} 封，入库新增 {total_inserted} 封"
    ));
    if total_inserted > 0 {
        runtime.push_log(
            logger,
            &format!("iCloud Webmail 免密拉信完成：新增 {total_inserted} 封邮件"),
        );
    } else if external_fwd_missing {
        runtime.push_log(
            logger,
            &format!("检测到隐藏别名当前转发目标为外部邮箱 {acc_forward_to}（iCloud 云端收件箱为空），将该接收邮箱添加至 MailDesk 即可自动归集全部别名邮件"),
        );
    }

    let mut remaining_for_cache = per_aid_counts.clone();
    let ret = if !force_fresh {
        if let Some(aid) = target_maildesk_aid {
            if let Some((f, ins)) = remaining_for_cache.remove(&aid) {
                let det = if ins > 0 {
                    format!("新增 {ins} 封邮件")
                } else {
                    idle_detail.clone()
                };
                (f, ins, det)
            } else {
                (0, 0, idle_detail.clone())
            }
        } else {
            (total_fetched, total_inserted, idle_detail.clone())
        }
    } else {
        let det = if total_inserted > 0 {
            format!("iCloud 云端同步新增 {total_inserted} 封邮件")
        } else {
            idle_detail.clone()
        };
        (total_fetched, total_inserted, det)
    };

    if let Ok(mut guard) = runtime.mailws_recent_sync.lock() {
        if guard.len() >= 64 {
            guard.retain(|_, v| v.synced_at.elapsed() < Duration::from_secs(30));
        }
        guard.insert(
            hme_account_id.to_string(),
            RecentMailwsSyncEntry {
                synced_at: Instant::now(),
                total_fetched,
                total_inserted,
                remaining_by_aid: remaining_for_cache,
                idle_detail,
            },
        );
    }

    Ok(ret)
}

/// 在 HME 面板中点击「立即收取最新邮件」时，对指定（或全部在线）iCloud+ 账号执行免密拉信
pub async fn refresh_icloud_hme_mails(
    db: &Database,
    paths: &AppPaths,
    runtime: &ICloudHmeRuntime,
    logger: &AppLogger,
    target_hme_account_id: Option<&str>,
) -> Result<(usize, ICloudHmeWorkspaceSnapshot), String> {
    let ids: Vec<String> = {
        let state = load_hme_state(db);
        if let Some(tid) = target_hme_account_id.filter(|s| !s.trim().is_empty()) {
            vec![tid.to_string()]
        } else {
            state
                .accounts
                .values()
                .filter(|a| a.status == "active")
                .map(|a| a.id.clone())
                .collect()
        }
    };
    if ids.is_empty() {
        return Err("当前没有在线的 iCloud+ 账号，请先登录或续期".to_string());
    }

    let mut total_new = 0usize;
    let mut last_err = String::new();
    let mut ok_any = false;
    for id in &ids {
        match sync_icloud_hme_mailws_for_hme_account(
            db, paths, runtime, logger, id, None, None, true,
        )
        .await
        {
            Ok((_fetched, inserted, _detail)) => {
                ok_any = true;
                total_new += inserted;
            }
            Err(e) => {
                last_err = e;
            }
        }
    }
    if !ok_any && !last_err.is_empty() {
        return Err(last_err);
    }
    Ok((total_new, get_icloud_hme_workspace(db, runtime)))
}

/// 批量测活或单号连接测试：同一 iCloud+ 主号 + 同一代理出口下 15 秒内复用同一次会话握手结果，避免触发 Apple 风控
pub async fn probe_hme_alias_alive(
    db: &Database,
    account: &EmailAccount,
    proxy: Option<&ProxyConfig>,
) -> Result<String, String> {
    let runtime = global_runtime();
    let hme_id = account.client_id.trim();
    if hme_id.is_empty() {
        return Err("隐藏别名缺少关联的 iCloud+ 主账号标识".to_string());
    }
    let lock = runtime.account_mailws_lock(hme_id);
    let _guard = lock.lock().await;

    let target_email_low = account.email.trim().to_ascii_lowercase();
    let proxy_identity = proxy
        .map(|p| p.identity())
        .unwrap_or_else(|| "direct".to_string());
    let cache_key = format!("{hme_id}::{proxy_identity}");

    let (host, cookies, snapshot_updated_at, is_deactivated_alias) = {
        let state = load_hme_state(db);
        let acc = state
            .accounts
            .get(hme_id)
            .ok_or_else(|| "关联的 iCloud+ 主账号已不存在".to_string())?;
        let deactivated = state
            .aliases_by_account
            .get(hme_id)
            .and_then(|list| {
                list.iter()
                    .find(|al| al.email.trim().eq_ignore_ascii_case(&target_email_low))
            })
            .map(|al| !al.active)
            .unwrap_or(false);
        let cookies = decrypt_cookies_map(db, &acc.encrypted_cookies)?;
        (
            acc.host.clone(),
            cookies,
            acc.updated_at.clone(),
            deactivated,
        )
    };

    if is_deactivated_alias {
        return Err("该 iCloud 隐藏别名已在云端停用转发".to_string());
    }

    if let Ok(cache) = runtime.alive_recent_probe.lock() {
        if let Some((ts, res)) = cache.get(&cache_key) {
            if ts.elapsed() < Duration::from_secs(15) {
                return res.clone();
            }
        }
    }

    let mut client = ICloudHmeClient::new(cookies, &host, proxy)?;
    let probe_res = match client.validate_session().await {
        Ok(id) => {
            merge_and_persist_rotated_hme_cookies(
                db,
                &runtime,
                hme_id,
                snapshot_updated_at.as_deref(),
                &client.cookies,
                true,
            );
            Ok(format!("iCloud+ 会话有效 ({})", id.apple_id))
        }
        Err(e) => Err(friendly_icloud_error(Some(&e))),
    };

    if let Ok(mut cache) = runtime.alive_recent_probe.lock() {
        if cache.len() >= 64 {
            cache.retain(|_, (ts, _)| ts.elapsed() < Duration::from_secs(15));
        }
        cache.insert(cache_key, (Instant::now(), probe_res.clone()));
    }
    probe_res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_coremail_folders_skips_metadata_and_reads_folder_type() {
        // 还原 Apple CoreMail `/wm/folder` `list` 真实返回数组：首项为 FolderListMetaData (`folder:Loaded`)，
        // 且目录项包含 `type: "CoreMail.Folder"` 与 `folderType: "Inbox"`
        let payload = json!([
            {
                "guid": "folder:Loaded",
                "type": "CoreMail.FolderListMetaData",
                "status": "ok"
            },
            {
                "guid": "folder:Sent Messages",
                "name": "Sent Messages",
                "folderType": "Sent",
                "type": "CoreMail.Folder"
            },
            {
                "guid": "folder:INBOX",
                "name": "收件箱",
                "folderType": "Inbox",
                "type": "CoreMail.Folder"
            },
            {
                "guid": "folder:Junk",
                "name": "垃圾邮件",
                "folderType": "Junk",
                "type": "CoreMail.Folder"
            }
        ]);

        let folders = parse_mailws_folders(&payload, false);
        assert_eq!(folders.len(), 2);
        assert_eq!(folders[0].guid, "folder:INBOX");
        assert_eq!(folders[0].canonical_name, "INBOX");
        assert_eq!(folders[1].guid, "folder:Junk");
        assert_eq!(folders[1].canonical_name, "Junk");
    }

    #[test]
    fn test_parse_coremail_index_and_array_message_detail() {
        // 还原 Apple CoreMail `/wm/message` `list` 索引（无 `to` 字段，带 `parts[].guid`）
        let list_payload = json!([
            {
                "type": "CoreMail.MessageListMetaData",
                "count": 1
            },
            {
                "type": "CoreMail.Message",
                "guid": "message:INBOX/512",
                "uid": "512",
                "subject": "您的登录验证码是 839201",
                "from": "OpenAI <noreply@tm.openai.com>",
                "sentDate": 1735100000i64,
                "parts": [
                    { "guid": "messagepart:INBOX/512/1", "contentType": "text/plain" },
                    { "guid": "messagepart:INBOX/512/2", "contentType": "text/html" }
                ]
            }
        ]);

        let rows = parse_mailws_index_rows(&list_payload);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].guid, "message:INBOX/512");
        assert_eq!(rows[0].sender_name, "OpenAI");
        assert_eq!(rows[0].from_raw, "noreply@tm.openai.com");
        assert_eq!(
            rows[0].part_guids,
            vec!["messagepart:INBOX/512/1", "messagepart:INBOX/512/2"]
        );

        // 还原 Apple CoreMail `/wm/message` `get` 顶层 Array `CoreMail.MessageDetail`
        let detail_payload = json!([
            {
                "recordType": "CoreMail.MessageDetail",
                "guid": "message:INBOX/512",
                "to": ["Alias User <swift.cloud99@icloud.com>"],
                "longHeaders": "Delivered-To: swift.cloud99@icloud.com\r\n",
                "parts": [
                    {
                        "guid": "messagepart:INBOX/512/1",
                        "contentType": "text/plain",
                        "content": "验证码：839201，请在 10 分钟内完成验证。"
                    },
                    {
                        "guid": "messagepart:INBOX/512/2",
                        "contentType": "text/html",
                        "content": "<html><body><p>验证码：<b>839201</b></p><a href=\"https://auth.openai.com/verify?token=abc123456\">点击验证</a></body></html>"
                    }
                ]
            }
        ]);

        let keywords = vec!["验证码".to_string(), "code".to_string()];
        let (parsed, unfetched, _hdr) =
            build_message_from_rpc_detail(&detail_payload, &rows[0], "INBOX", &keywords, "");
        assert!(unfetched.is_empty());
        assert!(parsed
            .recipients
            .contains(&"swift.cloud99@icloud.com".to_string()));
        assert!(parsed.text_body.contains("839201"));
        assert!(parsed.html_body.contains("<b>839201</b>"));
        assert!(parsed.matched_values.contains(&"839201".to_string()));
    }

    #[test]
    fn test_parse_apple_forward_meta() {
        let resp = json!({
            "success": true,
            "result": {
                "forwardToEmail": "2912345@qq.com",
                "forwardToEmails": ["2912345@qq.com", "owner_box@icloud.com", "2912345@QQ.com"],
                "hmeEmails": []
            }
        });
        let (fwd, fwd_list, ic) = parse_apple_forward_meta(&resp);
        assert_eq!(fwd, "2912345@qq.com");
        assert_eq!(
            fwd_list,
            vec![
                "2912345@qq.com".to_string(),
                "owner_box@icloud.com".to_string()
            ]
        );
        assert_eq!(ic.as_deref(), Some("owner_box@icloud.com"));
    }
}


