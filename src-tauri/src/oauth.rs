use crate::domain::{
    DeviceCodeChallenge, EmailAccount, OAuthAuthorizationOutcome, ProxyConfig,
};
use crate::net_proxy::build_http_client;
use base64::engine::general_purpose::{STANDARD as BASE64_STD, URL_SAFE_NO_PAD};
use base64::Engine;
use rand::RngCore;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex as StdMutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use url::Url;

/// Thunderbird / 开源桌面邮件客户端常用公开 OAuth2 Client ID 预置（用户也可填写自有应用 ID）
pub const DEFAULT_MICROSOFT_PUBLIC_CLIENT_ID: &str = "9e5f94bc-e8a4-4e73-b8be-63364c29d753";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OAuthUsage {
    Imap,
    Smtp,
    Graph,
}

impl OAuthUsage {
    pub fn cache_tag(self) -> &'static str {
        match self {
            OAuthUsage::Imap => "imap",
            OAuthUsage::Smtp => "smtp",
            OAuthUsage::Graph => "graph",
        }
    }
}

#[derive(Debug, Clone)]
pub struct OAuthTokenExchange {
    pub access_token: String,
    pub expires_in: u64,
    pub rotated_refresh_token: Option<String>,
    pub channel: &'static str,
}

#[derive(Debug, Clone)]
struct CachedAccessToken {
    access_token: String,
    channel: &'static str,
    expires_at: Instant,
}

/// 单账号异步互斥锁表（防止并发收信、发信、IDLE 监听与定时刷票同时携带同一 Refresh Token 请求微软导致旧票重放失效）
static ACCOUNT_OAUTH_LOCKS: LazyLock<StdMutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(|| StdMutex::new(HashMap::new()));

/// 短期内存 Access Token 缓存：按 `(account_key, client_id, tenant, rt_hash_prefix, usage_tag)` 缓存，提前 120 秒过期
static OAUTH_ACCESS_TOKEN_CACHE: LazyLock<
    StdMutex<HashMap<(String, String, String, String, &'static str), CachedAccessToken>>,
> = LazyLock::new(|| StdMutex::new(HashMap::new()));

/// 针对尚未落库账号 (`account_id == None`) 在同一会话内发生滚动换票后的内存衔接映射 `(account_key, old_rt) -> new_rt`
static ROTATED_UNSAVED_RT_CACHE: LazyLock<StdMutex<HashMap<(String, String), String>>> =
    LazyLock::new(|| StdMutex::new(HashMap::new()));

tokio::task_local! {
    /// 显式表单凭据测试会话（在 `test_account_connection_cmd` 期间启用）：
    /// 阻止 `LATEST_OAUTH_CRED_LOADER` 用数据库旧 RT 覆盖用户在编辑弹窗中输入的新凭据，并仅在单次测试协程生命周期内追踪临时滚动换票
    static EXPLICIT_OAUTH_CRED_SESSION: Arc<StdMutex<HashMap<String, String>>>;
}

/// 在显式凭据测试模式下执行异步测活任务（不从数据库反向覆盖表单中的新 OAuth 凭据）
pub async fn with_explicit_oauth_credentials<F, T>(fut: F) -> T
where
    F: std::future::Future<Output = T>,
{
    EXPLICIT_OAUTH_CRED_SESSION
        .scope(Arc::new(StdMutex::new(HashMap::new())), fut)
        .await
}

pub fn is_explicit_oauth_cred_mode() -> bool {
    EXPLICIT_OAUTH_CRED_SESSION.try_with(|_| true).unwrap_or(false)
}

pub fn normalize_oauth_tenant(tenant: &str) -> String {
    let trimmed = tenant.trim();
    if trimmed.is_empty() {
        "common".to_string()
    } else {
        trimmed.to_ascii_lowercase()
    }
}

pub fn oauth_rt_fingerprint(refresh_token: &str) -> String {
    let trimmed = refresh_token.trim();
    if trimmed.is_empty() {
        String::new()
    } else {
        let digest = Sha256::digest(trimmed.as_bytes());
        hex::encode(&digest[..8])
    }
}

pub fn oauth_account_lock_key(account_id: Option<i64>, email: &str) -> String {
    if let Some(id) = account_id.filter(|&v| v > 0) {
        format!("id:{id}")
    } else {
        format!("email:{}", email.trim().to_ascii_lowercase())
    }
}

pub fn get_account_oauth_mutex(
    account_id: Option<i64>,
    email: &str,
) -> Arc<tokio::sync::Mutex<()>> {
    let key = oauth_account_lock_key(account_id, email);
    let mut guard = ACCOUNT_OAUTH_LOCKS
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if !guard.contains_key(&key) && guard.len() >= 256 {
        guard.retain(|_, arc| Arc::strong_count(arc) > 1);
    }
    guard
        .entry(key)
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

pub fn get_cached_oauth_token_with_cred(
    account_key: &str,
    client_id: &str,
    tenant: &str,
    refresh_token: &str,
    usage_tag: &'static str,
) -> Option<OAuthTokenExchange> {
    let now = Instant::now();
    let mut guard = OAUTH_ACCESS_TOKEN_CACHE
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let key = (
        account_key.to_string(),
        client_id.trim().to_string(),
        normalize_oauth_tenant(tenant),
        oauth_rt_fingerprint(refresh_token),
        usage_tag,
    );
    if let Some(entry) = guard.get(&key) {
        if now < entry.expires_at {
            let remaining = entry.expires_at.saturating_duration_since(now).as_secs() + 120;
            return Some(OAuthTokenExchange {
                access_token: entry.access_token.clone(),
                expires_in: remaining,
                rotated_refresh_token: None,
                channel: entry.channel,
            });
        }
    }
    guard.remove(&key);
    None
}

pub fn get_cached_oauth_token(
    account_key: &str,
    client_id: &str,
    usage_tag: &'static str,
) -> Option<OAuthTokenExchange> {
    get_cached_oauth_token_with_cred(account_key, client_id, "common", "", usage_tag)
}

pub fn store_cached_oauth_token_with_cred(
    account_key: &str,
    client_id: &str,
    tenant: &str,
    refresh_token: &str,
    usage_tag: &'static str,
    ex: &OAuthTokenExchange,
) {
    if ex.expires_in <= 125 || ex.access_token.trim().is_empty() {
        return;
    }
    let valid_for = Duration::from_secs(ex.expires_in.saturating_sub(120));
    let expires_at = Instant::now() + valid_for;
    let mut guard = OAUTH_ACCESS_TOKEN_CACHE
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if guard.len() >= 256 {
        let now = Instant::now();
        guard.retain(|_, v| now < v.expires_at);
        if guard.len() > 4096 {
            guard.clear();
        }
    }
    guard.insert(
        (
            account_key.to_string(),
            client_id.trim().to_string(),
            normalize_oauth_tenant(tenant),
            oauth_rt_fingerprint(refresh_token),
            usage_tag,
        ),
        CachedAccessToken {
            access_token: ex.access_token.clone(),
            channel: ex.channel,
            expires_at,
        },
    );
}

pub fn store_cached_oauth_token(
    account_key: &str,
    client_id: &str,
    usage_tag: &'static str,
    ex: &OAuthTokenExchange,
) {
    store_cached_oauth_token_with_cred(account_key, client_id, "common", "", usage_tag, ex);
}

/// 失效指定账号的短期内存 Access Token 缓存（供手动强制刷票、401 鉴权失效重试与账号凭据修改时调用）
pub fn invalidate_cached_oauth_token(account_id: Option<i64>, email: &str) {
    let id_key = account_id.filter(|&v| v > 0).map(|id| format!("id:{id}"));
    let email_norm = email.trim().to_ascii_lowercase();
    let email_key = (!email_norm.is_empty()).then(|| format!("email:{email_norm}"));

    if let Ok(mut guard) = OAUTH_ACCESS_TOKEN_CACHE.lock() {
        guard.retain(|(acc_k, _, _, _, _), _| {
            if let Some(ref ik) = id_key {
                if acc_k == ik {
                    return false;
                }
            }
            if let Some(ref ek) = email_key {
                if acc_k == ek {
                    return false;
                }
            }
            true
        });
    }
    if let Ok(mut rot_guard) = ROTATED_UNSAVED_RT_CACHE.lock() {
        rot_guard.retain(|(acc_k, _), _| {
            if let Some(ref ik) = id_key {
                if acc_k == ik {
                    return false;
                }
            }
            if let Some(ref ek) = email_key {
                if acc_k == ek {
                    return false;
                }
            }
            true
        });
    }
}

pub fn clear_all_cached_oauth_tokens() {
    if let Ok(mut guard) = OAUTH_ACCESS_TOKEN_CACHE.lock() {
        guard.clear();
    }
    if let Ok(mut rot_guard) = ROTATED_UNSAVED_RT_CACHE.lock() {
        rot_guard.clear();
    }
}

pub type TokenRotationHook = Arc<dyn Fn(i64, Option<&str>, &str) + Send + Sync>;
/// 从 SQLite 数据库加载指定 `account_id` 最新的 `(client_id, refresh_token, tenant)`
pub type LatestOAuthCredLoader = Arc<dyn Fn(i64) -> Option<(String, String, String)> + Send + Sync>;

static TOKEN_ROTATION_HOOK: OnceLock<StdMutex<Option<TokenRotationHook>>> = OnceLock::new();
static LATEST_OAUTH_CRED_LOADER: OnceLock<StdMutex<Option<LatestOAuthCredLoader>>> =
    OnceLock::new();

/// 注册全局 OAuth 滚动换票持久化钩子（每次收件/发件/监听/测连换票成功时自动将微软新签发的 Refresh Token 加密回写数据库）
pub fn register_token_rotation_hook(hook: TokenRotationHook) {
    let cell = TOKEN_ROTATION_HOOK.get_or_init(|| StdMutex::new(None));
    if let Ok(mut guard) = cell.lock() {
        *guard = Some(hook);
    }
}

/// 注册全局最新 OAuth 凭据重载钩子（在持有单账号互斥锁后读取数据库中最新 `refresh_token`，防止并发旧快照重放）
pub fn register_latest_oauth_cred_loader(loader: LatestOAuthCredLoader) {
    let cell = LATEST_OAUTH_CRED_LOADER.get_or_init(|| StdMutex::new(None));
    if let Ok(mut guard) = cell.lock() {
        *guard = Some(loader);
    }
}

fn trace_rotated_unsaved_rt_locked(
    rot_guard: &HashMap<(String, String), String>,
    account_id: Option<i64>,
    email: &str,
    init_rt: &str,
) -> String {
    let mut candidate_keys = Vec::with_capacity(2);
    if let Some(id) = account_id.filter(|&v| v > 0) {
        candidate_keys.push(format!("id:{id}"));
    }
    let email_lower = email.trim().to_ascii_lowercase();
    if !email_lower.is_empty() {
        let ek = format!("email:{email_lower}");
        if !candidate_keys.contains(&ek) {
            candidate_keys.push(ek);
        }
    }
    if candidate_keys.is_empty() || init_rt.is_empty() {
        return init_rt.to_string();
    }

    let mut cur = init_rt.to_string();
    let mut seen = std::collections::HashSet::new();
    seen.insert(cur.clone());
    for _ in 0..16 {
        let mut next_found: Option<String> = None;
        for ck in &candidate_keys {
            if let Some(next_rt) = rot_guard.get(&(ck.clone(), cur.clone())) {
                let trimmed = next_rt.trim();
                if !trimmed.is_empty() && trimmed != cur && !seen.contains(trimmed) {
                    next_found = Some(trimmed.to_string());
                    break;
                }
            }
        }
        if let Some(nxt) = next_found {
            seen.insert(nxt.clone());
            cur = nxt;
        } else {
            break;
        }
    }
    cur
}

pub fn resolve_effective_oauth_credentials(account: &EmailAccount) -> (String, String, String) {
    let mut cid = account.client_id.trim().to_string();
    let mut rt = account.refresh_token.trim().to_string();
    let mut tenant = account.tenant.trim().to_string();

    if let Ok(explicit_map) = EXPLICIT_OAUTH_CRED_SESSION.try_with(|m| m.clone()) {
        if !rt.is_empty() {
            if let Ok(guard) = explicit_map.lock() {
                let mut cur = rt.clone();
                for _ in 0..16 {
                    if let Some(next_rt) = guard.get(&cur) {
                        if !next_rt.is_empty() && next_rt != &cur {
                            cur = next_rt.clone();
                            continue;
                        }
                    }
                    break;
                }
                rt = cur;
            }
        }
        if !rt.is_empty() {
            if let Ok(rot_guard) = ROTATED_UNSAVED_RT_CACHE.lock() {
                rt = trace_rotated_unsaved_rt_locked(
                    &rot_guard,
                    account.account_id,
                    &account.email,
                    &rt,
                );
            }
        }
        return (cid, rt, tenant);
    }

    if let Some(aid) = account.account_id.filter(|&id| id > 0) {
        if let Some(cell) = LATEST_OAUTH_CRED_LOADER.get() {
            if let Some(loader) = cell.lock().ok().and_then(|g| g.clone()) {
                if let Some((db_cid, db_rt, db_tenant)) = loader(aid) {
                    let db_rt_trimmed = db_rt.trim();
                    let db_cid_trimmed = db_cid.trim();
                    let db_tenant_trimmed = db_tenant.trim();
                    if !db_rt_trimmed.is_empty() {
                        rt = db_rt_trimmed.to_string();
                    } else if !rt.is_empty() || account.has_oauth {
                        // 数据库中的 Refresh Token 已被清空（如批量清除 OAuth 令牌），后台任务必须以数据库最新状态为准
                        rt.clear();
                    }
                    if !db_cid_trimmed.is_empty() {
                        cid = db_cid_trimmed.to_string();
                    } else if db_rt_trimmed.is_empty() && (!account.client_id.trim().is_empty() || account.has_oauth) {
                        cid.clear();
                    }
                    if !db_tenant_trimmed.is_empty() {
                        tenant = db_tenant_trimmed.to_string();
                    }
                }
            }
        }
    } else if !rt.is_empty() {
        if let Ok(rot_guard) = ROTATED_UNSAVED_RT_CACHE.lock() {
            rt = trace_rotated_unsaved_rt_locked(&rot_guard, None, &account.email, &rt);
        }
    }

    (cid, rt, tenant)
}

/// 针对尚未落库的新建账号 (`account_id == None`)，或处于显式凭据测试会话中替换了尚未落库的新 RT (`!should_persist_rotation_to_db`) 的已有账号，
/// 记录内存滚动换票链（同时写入 `id:{aid}` 与 `email:{lower}` 兼容有/无 ID 场景），避免后台常规已落库账号在内存中堆积明文 RT；
/// 若当前处于 `with_explicit_oauth_credentials` 测试会话中，同步更新协程级临时映射以支撑单次测活内的双栈回退。
pub(crate) fn record_rotated_rt_for_account(
    account: &EmailAccount,
    old_rt: &str,
    new_rt: Option<&str>,
) -> Option<String> {
    let next = new_rt.map(str::trim).filter(|s| !s.is_empty())?;
    let old_trimmed = old_rt.trim();
    if next != old_trimmed && !old_trimmed.is_empty() {
        let _ = EXPLICIT_OAUTH_CRED_SESSION.try_with(|m| {
            if let Ok(mut g) = m.lock() {
                g.insert(old_trimmed.to_string(), next.to_string());
            }
        });
        if account.account_id.is_none()
            || (is_explicit_oauth_cred_mode()
                && !should_persist_rotation_to_db(account, old_trimmed))
        {
            let lock_key = oauth_account_lock_key(account.account_id, &account.email);
            let email_lower = account.email.trim().to_ascii_lowercase();
            let email_key = (!email_lower.is_empty()).then(|| format!("email:{email_lower}"));
            if let Ok(mut guard) = ROTATED_UNSAVED_RT_CACHE.lock() {
                if guard.len() > 2048 {
                    guard.clear();
                }
                guard.insert((lock_key.clone(), old_trimmed.to_string()), next.to_string());
                if let Some(ek) = email_key {
                    if ek != lock_key {
                        guard.insert((ek, old_trimmed.to_string()), next.to_string());
                    }
                }
            }
        }
    }
    Some(next.to_string())
}

/// 新建账号或编辑已有账号更换新 RT 后，在弹窗中点击「测试连接」触发滚动换票 (`RT_0 -> RT_1 -> RT_2`)，
/// 点击「保存」落库前依次按 `id:{aid}` 与 `email:{lower}` 查找并消费升级为最新票据
pub fn consume_rotated_unsaved_rt(
    account_id: Option<i64>,
    email: &str,
    current_rt: &str,
) -> Option<String> {
    let init_rt = current_rt.trim();
    if init_rt.is_empty() {
        return None;
    }
    let mut candidate_keys = Vec::with_capacity(2);
    if let Some(id) = account_id.filter(|&v| v > 0) {
        candidate_keys.push(format!("id:{id}"));
    }
    let email_lower = email.trim().to_ascii_lowercase();
    if !email_lower.is_empty() {
        let ek = format!("email:{email_lower}");
        if !candidate_keys.contains(&ek) {
            candidate_keys.push(ek);
        }
    }
    if candidate_keys.is_empty() {
        return None;
    }

    let mut guard = ROTATED_UNSAVED_RT_CACHE
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let cur = trace_rotated_unsaved_rt_locked(&guard, account_id, email, init_rt);
    guard.retain(|(acc_k, _), _| !candidate_keys.iter().any(|ck| ck == acc_k));
    if cur != init_rt {
        Some(cur)
    } else {
        None
    }
}

/// 测试辅助：查询指定未保存邮箱是否在 `ROTATED_UNSAVED_RT_CACHE` 中存在轮换记录
pub fn has_unsaved_rotated_rt_entry(account_id: Option<i64>, email: &str) -> bool {
    let key = oauth_account_lock_key(account_id, email);
    ROTATED_UNSAVED_RT_CACHE
        .lock()
        .map(|g| g.keys().any(|(acc_k, _)| acc_k == &key))
        .unwrap_or(false)
}

fn should_persist_rotation_to_db(account: &EmailAccount, used_rt: &str) -> bool {
    let Some(aid) = account.account_id.filter(|&id| id > 0) else {
        return false;
    };
    if !is_explicit_oauth_cred_mode() {
        return true;
    }
    // 显式凭据测试模式下：仅当测试使用的 RT 与数据库当前 RT 一致时才回写旋转新票；
    // 若用户正在编辑表单测试尚未保存的全新 RT，不提前污染数据库中原账号的旧 RT
    if let Some(cell) = LATEST_OAUTH_CRED_LOADER.get() {
        if let Some(loader) = cell.lock().ok().and_then(|g| g.clone()) {
            if let Some((_, db_rt, _)) = loader(aid) {
                return db_rt.trim() == used_rt.trim();
            }
        }
    }
    false
}

pub(crate) fn notify_token_rotation_hook_raw(
    account_id: Option<i64>,
    rotated_refresh_token: Option<&str>,
    channel: &'static str,
) {
    let Some(aid) = account_id.filter(|&id| id > 0) else {
        return;
    };
    if let Some(cell) = TOKEN_ROTATION_HOOK.get() {
        let hook_opt = cell.lock().ok().and_then(|g| g.clone());
        if let Some(hook) = hook_opt {
            hook(aid, rotated_refresh_token, channel);
        }
    }
}

fn notify_token_rotation_hook(account_id: Option<i64>, ex: &OAuthTokenExchange) {
    notify_token_rotation_hook_raw(
        account_id,
        ex.rotated_refresh_token.as_deref(),
        ex.channel,
    );
}

/// 检测 3 段式 JWT Access Token 的受众 (aud) 是否明确仅属于 Exchange IMAP/SMTP 而非 Microsoft Graph
pub fn is_jwt_strictly_exchange_imap_audience(access_token: &str) -> bool {
    let mut parts = access_token.split('.');
    let Some(_header) = parts.next() else {
        return false;
    };
    let Some(payload_b64) = parts.next() else {
        return false;
    };
    if parts.next().is_none() || parts.next().is_some() {
        return false;
    }
    let clean = payload_b64.trim_end_matches('=');
    let Ok(bytes) = URL_SAFE_NO_PAD.decode(clean.as_bytes()) else {
        return false;
    };
    let Ok(val) = serde_json::from_slice::<Value>(&bytes) else {
        return false;
    };
    let Some(aud) = val.get("aud").and_then(|v| v.as_str()) else {
        return false;
    };
    let aud_low = aud.to_ascii_lowercase();
    aud_low.contains("outlook.office.com")
        || aud_low.contains("outlook.office365.com")
        || aud_low == "00000002-0000-0ff1-ce00-000000000000"
}

/// 从 JSON 令牌响应中提取 access_token、expires_in 以及微软滚动签发的最新 refresh_token
pub fn parse_oauth_token_response_payload(
    payload: &Value,
    channel: &'static str,
) -> Result<OAuthTokenExchange, String> {
    let token = payload
        .get("access_token")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "OAuth 响应未包含有效的 access_token".to_string())?
        .to_string();

    let expires_in = payload
        .get("expires_in")
        .and_then(|v| v.as_u64())
        .unwrap_or(3600)
        .clamp(60, 86_400);

    let rotated_refresh_token = payload
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    Ok(OAuthTokenExchange {
        access_token: token,
        expires_in,
        rotated_refresh_token,
        channel,
    })
}

pub(crate) fn parse_retry_after_header_secs(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
}

pub(crate) fn format_oauth_http_error(
    status: reqwest::StatusCode,
    payload: &Value,
    retry_after_secs: Option<u64>,
) -> (u16, String, String) {
    let code_u16 = status.as_u16();
    let raw_err = payload
        .get("error")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    let raw_desc = payload
        .get("error_description")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");

    let base_detail = match (!raw_err.is_empty(), !raw_desc.is_empty()) {
        (true, true) if !raw_desc.contains(raw_err) => format!("{raw_err}: {raw_desc}"),
        (_, true) => raw_desc.to_string(),
        (true, false) => raw_err.to_string(),
        (false, false) => status
            .canonical_reason()
            .unwrap_or("请求失败")
            .to_string(),
    };
    let detail = match retry_after_secs {
        Some(secs) if secs > 0 => format!("{base_detail} (Retry-After: {secs}s)"),
        _ => base_detail,
    };

    if code_u16 == 429 {
        let err_tag = if raw_err.is_empty() {
            "rate_limited".to_string()
        } else {
            raw_err.to_string()
        };
        (
            code_u16,
            err_tag,
            format!("OAuth 请求过于频繁被限流 (HTTP 429): {detail}"),
        )
    } else if (500..=599).contains(&code_u16) {
        let err_tag = if raw_err.is_empty() {
            "server_error".to_string()
        } else {
            raw_err.to_string()
        };
        (
            code_u16,
            err_tag,
            format!("OAuth 服务端暂时不可用 (HTTP {code_u16}): {detail}"),
        )
    } else {
        let err_tag = if raw_err.is_empty() {
            "oauth_error".to_string()
        } else {
            raw_err.to_string()
        };
        let cred_detail = if !raw_desc.is_empty() && !raw_err.is_empty() && !raw_desc.contains(raw_err) {
            format!("{raw_err}: {raw_desc}")
        } else {
            detail
        };
        (
            code_u16,
            err_tag,
            format!("OAuth 鉴权失败 ({code_u16}): {cred_detail}"),
        )
    }
}

async fn post_oauth_form_once(
    client: &reqwest::Client,
    url: &str,
    params: &[(&str, &str)],
    provider_label: &str,
    channel: &'static str,
) -> Result<OAuthTokenExchange, (u16, String, String)> {
    for attempt in 0..2u8 {
        let response = client.post(url).form(params).send().await.map_err(|e| {
            (
                0u16,
                "network_error".to_string(),
                format!("请求 {provider_label} OAuth 令牌失败: {e}"),
            )
        })?;
        let status = response.status();
        let retry_after = parse_retry_after_header_secs(response.headers());
        if status.as_u16() == 429 && attempt == 0 {
            if let Some(secs) = retry_after.filter(|&s| s <= 3) {
                tokio::time::sleep(Duration::from_secs(secs.max(1))).await;
                continue;
            }
        }
        let payload: Value = response.json().await.unwrap_or_else(|_| json!({}));
        if !status.is_success() {
            return Err(format_oauth_http_error(status, &payload, retry_after));
        }

        return parse_oauth_token_response_payload(&payload, channel)
            .map_err(|msg| (status.as_u16(), "empty_token".to_string(), msg));
    }
    unreachable!()
}

pub fn is_hard_expired_grant(err_msg: &str) -> bool {
    // AADSTS70000 / AADSTS700082 / AADSTS50173 代表 Refresh Token 本身已过期或用户改密吊销
    err_msg.contains("AADSTS70000")
        || err_msg.contains("AADSTS70008")
        || err_msg.contains("AADSTS50173")
        || err_msg.contains("AADSTS50076")
        || err_msg.contains("invalid_grant")
}

fn contains_isolated_http_code(low: &str, code: &str) -> bool {
    let bytes = low.as_bytes();
    let code_len = code.len();
    let mut from = 0usize;
    while let Some(rel) = low[from..].find(code) {
        let pos = from + rel;
        let end = pos + code_len;
        let prev_alnum = pos > 0 && bytes[pos - 1].is_ascii_alphanumeric();
        let next_alnum = end < bytes.len() && bytes[end].is_ascii_alphanumeric();
        let looks_like_uuid_seg =
            pos > 0 && bytes[pos - 1] == b'-' && end < bytes.len() && bytes[end] == b'-';
        if !prev_alnum && !next_alnum && !looks_like_uuid_seg {
            return true;
        }
        from = pos + 1;
    }
    false
}

/// 判断 OAuth 错误是否属于临时限流 (HTTP 429)、服务端故障 (HTTP 5xx) 或底层网络超时/连接异常；
/// 一旦命中必须立即短路回退链，严禁继续级联轰炸后续 OAuth 端点加剧 IP/账号封锁。
pub fn is_oauth_transient_or_rate_limited(err: &str) -> bool {
    if is_hard_expired_grant(err) {
        return false;
    }
    let low = err.to_ascii_lowercase();
    low.contains("http 429")
        || contains_isolated_http_code(&low, "429")
        || low.contains("too many requests")
        || low.contains("rate limit")
        || low.contains("rate_limit")
        || err.contains("限流")
        || err.contains("请求过于频繁")
        || low.contains("throttl")
        || low.contains("temporarily_unavailable")
        || low.contains("temporarily unavailable")
        || low.contains("server_busy")
        || low.contains("server busy")
        || low.contains("http 50")
        || contains_isolated_http_code(&low, "500")
        || contains_isolated_http_code(&low, "502")
        || contains_isolated_http_code(&low, "503")
        || contains_isolated_http_code(&low, "504")
        || err.contains("服务端暂时不可用")
        || err.contains("暂时不可用")
        || low.contains("bad gateway")
        || low.contains("service unavailable")
        || low.contains("gateway timeout")
        || err.contains("超时")
        || low.contains("timed out")
        || low.contains("timeout")
        || err.contains("连接重置")
        || low.contains("connection reset")
        || low.contains("connection refused")
        || low.contains("connect error")
        || (err.contains("请求 ") && err.contains(" OAuth 令牌失败:"))
}

pub async fn exchange_refresh_token_tracked(
    account: &EmailAccount,
    usage: OAuthUsage,
    proxy: Option<&ProxyConfig>,
) -> Result<(OAuthTokenExchange, bool), String> {
    let account_key = oauth_account_lock_key(account.account_id, &account.email);
    let account_mutex = get_account_oauth_mutex(account.account_id, &account.email);
    let _account_guard = account_mutex.lock().await;

    // 在持有单账号互斥锁之后，立即重载最新 Refresh Token / Client ID，彻底消除旧快照并发重放
    let (cid_owned, mut active_rt, tenant_owned) = resolve_effective_oauth_credentials(account);
    let cid = cid_owned.trim();
    if cid.is_empty() || active_rt.trim().is_empty() {
        return Err("缺少 OAuth2 Client ID 或 Refresh Token".to_string());
    }

    if let Some(cached) = get_cached_oauth_token_with_cred(
        &account_key,
        cid,
        &tenant_owned,
        &active_rt,
        usage.cache_tag(),
    ) {
        return Ok((cached, true));
    }

    let client = build_http_client(proxy, 20)?;
    let is_google = account.oauth_provider.eq_ignore_ascii_case("google")
        || cid.to_ascii_lowercase().ends_with(".apps.googleusercontent.com")
        || account.provider.eq_ignore_ascii_case("gmail");

    if is_google {
        let params = [
            ("client_id", cid),
            ("refresh_token", active_rt.as_str()),
            ("grant_type", "refresh_token"),
        ];
        let ex = post_oauth_form_once(
            &client,
            "https://oauth2.googleapis.com/token",
            &params,
            "Google",
            "google_oauth2",
        )
        .await
        .map_err(|(_, _, msg)| msg)?;
        let cache_rt = record_rotated_rt_for_account(
            account,
            &active_rt,
            ex.rotated_refresh_token.as_deref(),
        )
        .unwrap_or_else(|| active_rt.clone());
        if should_persist_rotation_to_db(account, &active_rt) {
            notify_token_rotation_hook(account.account_id, &ex);
        }
        store_cached_oauth_token_with_cred(
            &account_key,
            cid,
            &tenant_owned,
            &cache_rt,
            usage.cache_tag(),
            &ex,
        );
        return Ok((ex, false));
    }

    let tenant = if tenant_owned.trim().is_empty() {
        "common"
    } else {
        tenant_owned.trim()
    };
    let encoded_tenant: String = url::form_urlencoded::byte_serialize(tenant.as_bytes()).collect();
    let v2_url = format!("https://login.microsoftonline.com/{encoded_tenant}/oauth2/v2.0/token");
    let live_url = "https://login.live.com/oauth20_token.srf";

    let result = match usage {
        OAuthUsage::Graph => {
            let graph_params = [
                ("client_id", cid),
                ("refresh_token", active_rt.as_str()),
                ("grant_type", "refresh_token"),
                ("scope", "https://graph.microsoft.com/.default offline_access"),
            ];
            let ex = match post_oauth_form_once(
                &client,
                &v2_url,
                &graph_params,
                "Microsoft",
                "microsoft_graph",
            )
            .await
            {
                Ok(ok) => ok,
                Err((code, _, primary_msg)) => {
                    if code == 0
                        || is_hard_expired_grant(&primary_msg)
                        || is_oauth_transient_or_rate_limited(&primary_msg)
                    {
                        return Err(primary_msg);
                    }
                    // 部分旧版个人号应用不支持 `.default` scope，尝试无 scope 默认换票
                    let base_params = [
                        ("client_id", cid),
                        ("refresh_token", active_rt.as_str()),
                        ("grant_type", "refresh_token"),
                    ];
                    post_oauth_form_once(
                        &client,
                        &v2_url,
                        &base_params,
                        "Microsoft",
                        "microsoft_graph_default",
                    )
                    .await
                    .map_err(|(_, _, fb_msg)| {
                        if is_oauth_transient_or_rate_limited(&fb_msg) {
                            fb_msg
                        } else {
                            primary_msg
                        }
                    })?
                }
            };
            if is_jwt_strictly_exchange_imap_audience(&ex.access_token) {
                // 即使受众仅限 IMAP，若微软已经滚动签发了新 Refresh Token，立即持久化并更新内存状态，杜绝后续 IMAP 回退仍携带旧票！
                let prev_rt = active_rt.clone();
                if let Some(new_rt) = record_rotated_rt_for_account(
                    account,
                    &active_rt,
                    ex.rotated_refresh_token.as_deref(),
                ) {
                    active_rt = new_rt;
                }
                let _ = &active_rt;
                if should_persist_rotation_to_db(account, &prev_rt) {
                    notify_token_rotation_hook(account.account_id, &ex);
                }
                return Err(
                    "OAuth 令牌仅授权了 IMAP/SMTP 而未授权 Microsoft Graph (IMAP_ONLY_TOKEN)"
                        .to_string(),
                );
            }
            Ok(ex)
        }
        OAuthUsage::Imap | OAuthUsage::Smtp => {
            let (explicit_scope, ch_name) = match usage {
                OAuthUsage::Imap => (
                    "https://outlook.office.com/IMAP.AccessAsUser.All offline_access",
                    "microsoft_imap",
                ),
                OAuthUsage::Smtp => (
                    "https://outlook.office.com/SMTP.Send offline_access",
                    "microsoft_smtp",
                ),
                OAuthUsage::Graph => unreachable!(),
            };
            let scoped_params = [
                ("client_id", cid),
                ("refresh_token", active_rt.as_str()),
                ("grant_type", "refresh_token"),
                ("scope", explicit_scope),
            ];
            // 策略 1：v2.0 显式 Exchange IMAP / SMTP Scope
            match post_oauth_form_once(&client, &v2_url, &scoped_params, "Microsoft", ch_name).await
            {
                Ok(ok) => Ok(ok),
                Err((code, _, primary_msg)) => {
                    if code == 0
                        || is_hard_expired_grant(&primary_msg)
                        || is_oauth_transient_or_rate_limited(&primary_msg)
                    {
                        return Err(primary_msg);
                    }
                    // 策略 2：v2.0 无 Scope 默认授权（兼容 wl.imap / M.C5 / M.R3 号商令牌）
                    let base_params_v2 = [
                        ("client_id", cid),
                        ("refresh_token", active_rt.as_str()),
                        ("grant_type", "refresh_token"),
                    ];
                    match post_oauth_form_once(
                        &client,
                        &v2_url,
                        &base_params_v2,
                        "Microsoft",
                        "microsoft_v2_default",
                    )
                    .await
                    {
                        Ok(ok) => {
                            let cache_rt = record_rotated_rt_for_account(
                                account,
                                &active_rt,
                                ok.rotated_refresh_token.as_deref(),
                            )
                            .unwrap_or_else(|| active_rt.clone());
                            if should_persist_rotation_to_db(account, &active_rt) {
                                notify_token_rotation_hook(account.account_id, &ok);
                            }
                            store_cached_oauth_token_with_cred(
                                &account_key,
                                cid,
                                tenant,
                                &cache_rt,
                                usage.cache_tag(),
                                &ok,
                            );
                            return Ok((ok, false));
                        }
                        Err((code2, _, msg2))
                            if code2 == 0
                                || is_hard_expired_grant(&msg2)
                                || is_oauth_transient_or_rate_limited(&msg2) =>
                        {
                            return Err(msg2);
                        }
                        Err(_) => {}
                    }
                    // 策略 3：Microsoft Live 传统令牌端点兜底
                    let base_params_live = [
                        ("client_id", cid),
                        ("refresh_token", active_rt.as_str()),
                        ("grant_type", "refresh_token"),
                    ];
                    match post_oauth_form_once(
                        &client,
                        live_url,
                        &base_params_live,
                        "Microsoft Live",
                        "microsoft_live",
                    )
                    .await
                    {
                        Ok(ok) => {
                            let cache_rt = record_rotated_rt_for_account(
                                account,
                                &active_rt,
                                ok.rotated_refresh_token.as_deref(),
                            )
                            .unwrap_or_else(|| active_rt.clone());
                            if should_persist_rotation_to_db(account, &active_rt) {
                                notify_token_rotation_hook(account.account_id, &ok);
                            }
                            store_cached_oauth_token_with_cred(
                                &account_key,
                                cid,
                                tenant,
                                &cache_rt,
                                usage.cache_tag(),
                                &ok,
                            );
                            return Ok((ok, false));
                        }
                        Err((_, _, msg3)) if is_oauth_transient_or_rate_limited(&msg3) => {
                            Err(msg3)
                        }
                        Err(_) => Err(primary_msg),
                    }
                }
            }
        }
    }?;

    let cache_rt = record_rotated_rt_for_account(
        account,
        &active_rt,
        result.rotated_refresh_token.as_deref(),
    )
    .unwrap_or_else(|| active_rt.clone());
    if should_persist_rotation_to_db(account, &active_rt) {
        notify_token_rotation_hook(account.account_id, &result);
    }
    store_cached_oauth_token_with_cred(
        &account_key,
        cid,
        tenant,
        &cache_rt,
        usage.cache_tag(),
        &result,
    );
    Ok((result, false))
}

pub async fn exchange_refresh_token_full(
    account: &EmailAccount,
    usage: OAuthUsage,
    proxy: Option<&ProxyConfig>,
) -> Result<OAuthTokenExchange, String> {
    let (ex, _) = exchange_refresh_token_tracked(account, usage, proxy).await?;
    Ok(ex)
}

pub async fn exchange_refresh_token(
    account: &EmailAccount,
    usage: OAuthUsage,
    proxy: Option<&ProxyConfig>,
) -> Result<(String, u64), String> {
    let ex = exchange_refresh_token_full(account, usage, proxy).await?;
    Ok((ex.access_token, ex.expires_in))
}

/// 智能双通道主动刷新获取最新 Outlook / OAuth2 令牌（自动适配 Graph、Exchange IMAP 与 Microsoft Live 令牌体系）
pub async fn refresh_account_latest_oauth_token(
    account: &EmailAccount,
    proxy: Option<&ProxyConfig>,
) -> Result<(OAuthTokenExchange, Option<crate::domain::ProtocolType>), String> {
    use crate::domain::ProtocolType;
    // 强制刷票前先清空该账号内存短期 Access Token 缓存，确保真实向服务端验证并换取最新令牌
    invalidate_cached_oauth_token(account.account_id, &account.email);

    let (_, initial_effective_rt, _) = resolve_effective_oauth_credentials(account);
    let primary_usage = if account.protocol == ProtocolType::Graph {
        OAuthUsage::Graph
    } else {
        OAuthUsage::Imap
    };

    match exchange_refresh_token_full(account, primary_usage, proxy).await {
        Ok(ex) => Ok((ex, None)),
        Err(primary_err) => {
            if !account.is_microsoft_oauth() {
                return Err(primary_err);
            }
            // 若 Refresh Token 本身已被判定吊销过期，或命中了 429 限流 / 5xx 服务端故障 / 网络异常，立即短路返回，绝不跨协议二次轰炸
            if is_hard_expired_grant(&primary_err)
                || is_oauth_transient_or_rate_limited(&primary_err)
            {
                return Err(primary_err);
            }
            // 若第一次尝试（如 IMAP_ONLY_TOKEN）已触发滚动签发新 RT 并落库/记入内存，同步更新本地账号副本中的 RT
            let (_, after_primary_rt, _) = resolve_effective_oauth_credentials(account);
            let mut fallback_acc = account.clone();
            let pre_rotated = if !after_primary_rt.is_empty() && after_primary_rt != initial_effective_rt {
                fallback_acc.refresh_token = after_primary_rt.clone();
                Some(after_primary_rt)
            } else {
                None
            };

            let (fallback_usage, healed_proto) = match primary_usage {
                OAuthUsage::Graph => (OAuthUsage::Imap, ProtocolType::Imap),
                _ => (OAuthUsage::Graph, ProtocolType::Graph),
            };
            match exchange_refresh_token_full(&fallback_acc, fallback_usage, proxy).await {
                Ok(mut ex) => {
                    if ex.rotated_refresh_token.is_none() && pre_rotated.is_some() {
                        ex.rotated_refresh_token = pre_rotated;
                    }
                    Ok((ex, Some(healed_proto)))
                }
                Err(fb_err) if is_oauth_transient_or_rate_limited(&fb_err) => Err(fb_err),
                Err(_) => Err(primary_err),
            }
        }
    }
}

pub fn build_xoauth2_string(user: &str, access_token: &str) -> String {
    format!("user={user}\x01auth=Bearer {access_token}\x01\x01")
}

pub fn build_xoauth2_base64(user: &str, access_token: &str) -> String {
    BASE64_STD.encode(build_xoauth2_string(user, access_token))
}

fn extract_email_from_id_token(id_token: &str) -> Option<String> {
    let seg = id_token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(seg.as_bytes()).ok()?;
    let val: Value = serde_json::from_slice(&bytes).ok()?;
    for key in ["email", "preferred_username", "upn"] {
        if let Some(s) = val.get(key).and_then(|v| v.as_str()) {
            if s.contains('@') {
                return Some(s.trim().to_lowercase());
            }
        }
    }
    None
}

pub(crate) async fn resolve_authorized_email(
    client: &reqwest::Client,
    is_google: bool,
    access_token: &str,
    id_token: Option<&str>,
) -> String {
    if let Some(idt) = id_token {
        if let Some(em) = extract_email_from_id_token(idt) {
            return em;
        }
    }
    if is_google {
        if let Ok(r) = client
            .get("https://www.googleapis.com/oauth2/v3/userinfo")
            .bearer_auth(access_token)
            .send()
            .await
        {
            if let Ok(v) = r.json::<Value>().await {
                if let Some(em) = v.get("email").and_then(|x| x.as_str()) {
                    if em.contains('@') {
                        return em.trim().to_lowercase();
                    }
                }
            }
        }
    } else if let Ok(r) = client
        .get("https://graph.microsoft.com/v1.0/me")
        .bearer_auth(access_token)
        .send()
        .await
    {
        if let Ok(v) = r.json::<Value>().await {
            for k in ["mail", "userPrincipalName"] {
                if let Some(em) = v.get(k).and_then(|x| x.as_str()) {
                    if em.contains('@') {
                        return em.trim().to_lowercase();
                    }
                }
            }
        }
    }
    String::new()
}

/// 添加邮箱时直接启动 Microsoft 设备码授权（无需预先保存账号）
pub async fn start_standalone_microsoft_device_code(
    client_id: &str,
    tenant: &str,
    proxy: Option<&ProxyConfig>,
) -> Result<DeviceCodeChallenge, String> {
    let cid = if client_id.trim().is_empty() {
        DEFAULT_MICROSOFT_PUBLIC_CLIENT_ID
    } else {
        client_id.trim()
    };
    let t = if tenant.trim().is_empty() {
        "common"
    } else {
        tenant.trim()
    };
    let client = build_http_client(proxy, 20)?;
    let encoded_tenant: String = url::form_urlencoded::byte_serialize(t.as_bytes()).collect();
    let url = format!("https://login.microsoftonline.com/{encoded_tenant}/oauth2/v2.0/devicecode");

    let scopes = "offline_access openid email https://graph.microsoft.com/Mail.ReadWrite https://graph.microsoft.com/Mail.Send https://graph.microsoft.com/MailboxSettings.ReadWrite https://graph.microsoft.com/User.Read";
    let resp = client
        .post(&url)
        .form(&[("client_id", cid), ("scope", scopes)])
        .send()
        .await
        .map_err(|e| format!("请求 Microsoft 设备码失败: {e}"))?;
    let status = resp.status();
    let retry_after = parse_retry_after_header_secs(resp.headers());
    let payload: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        if status.as_u16() == 429 || status.is_server_error() {
            return Err(format_oauth_http_error(status, &payload, retry_after).2);
        }
        let desc = payload
            .get("error_description")
            .or_else(|| payload.get("error"))
            .and_then(|v| v.as_str())
            .unwrap_or("设备码请求被拒绝");
        return Err(format!("启动设备码授权失败 ({}): {desc}", status.as_u16()));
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
        .unwrap_or(900);
    let interval = payload
        .get("interval")
        .and_then(|v| v.as_u64())
        .unwrap_or(5)
        .max(3);
    let message = payload
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    if let Ok(mut cb) = arboard::Clipboard::new() {
        let _ = cb.set_text(user_code.clone());
    }
    let open_url = verification_uri_complete
        .as_deref()
        .unwrap_or(&verification_uri);
    let _ = open::that(open_url);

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

pub async fn poll_standalone_microsoft_device_code(
    client_id: &str,
    tenant: &str,
    device_code: &str,
    proxy: Option<&ProxyConfig>,
) -> Result<Option<OAuthAuthorizationOutcome>, String> {
    let cid = if client_id.trim().is_empty() {
        DEFAULT_MICROSOFT_PUBLIC_CLIENT_ID
    } else {
        client_id.trim()
    };
    let t = if tenant.trim().is_empty() {
        "common"
    } else {
        tenant.trim()
    };
    let client = build_http_client(proxy, 20)?;
    let encoded_tenant: String = url::form_urlencoded::byte_serialize(t.as_bytes()).collect();
    let url = format!("https://login.microsoftonline.com/{encoded_tenant}/oauth2/v2.0/token");

    let resp = client
        .post(&url)
        .form(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", cid),
            ("device_code", device_code.trim()),
        ])
        .send()
        .await
        .map_err(|e| format!("轮询设备码状态失败: {e}"))?;

    let status = resp.status();
    let retry_after = parse_retry_after_header_secs(resp.headers());
    let payload: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        let err = payload
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if matches!(err, "authorization_pending" | "slow_down") {
            return Ok(None);
        }
        if status.as_u16() == 429 || status.is_server_error() {
            return Err(format_oauth_http_error(status, &payload, retry_after).2);
        }
        let desc = payload
            .get("error_description")
            .and_then(|v| v.as_str())
            .unwrap_or(err);
        return Err(format!("设备码授权未完成 ({}): {desc}", status.as_u16()));
    }

    let refresh_token = payload
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "授权响应未包含 refresh_token".to_string())?
        .to_string();
    let access_token = payload
        .get("access_token")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let id_token = payload.get("id_token").and_then(|v| v.as_str());
    let email = resolve_authorized_email(&client, false, access_token, id_token).await;

    Ok(Some(OAuthAuthorizationOutcome {
        email,
        refresh_token,
        provider: "microsoft".to_string(),
        client_id: cid.to_string(),
        tenant: t.to_string(),
    }))
}

pub(crate) async fn accept_dual_stack_loopback(
    v4: &TcpListener,
    v6: Option<&TcpListener>,
) -> std::io::Result<(TcpStream, std::net::SocketAddr)> {
    match v6 {
        Some(v6_listener) => {
            tokio::select! {
                res4 = v4.accept() => res4,
                res6 = v6_listener.accept() => res6,
            }
        }
        None => v4.accept().await,
    }
}

/// 循环分片读取本地 OAuth HTTP 回调请求首行（上限 16 KiB，单连接总超时 5 秒，直到读到 `\r\n`）
pub(crate) async fn read_oauth_callback_request_path(socket: &mut TcpStream) -> Option<String> {
    const MAX_REQ_LINE_BYTES: usize = 16 * 1024;
    let conn_deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];

    loop {
        if buf.windows(2).any(|w| w == b"\r\n") || buf.len() >= MAX_REQ_LINE_BYTES {
            break;
        }
        let Ok(Ok(n)) = tokio::time::timeout_at(conn_deadline, socket.read(&mut chunk)).await
        else {
            break;
        };
        if n == 0 {
            break;
        }
        let remain = MAX_REQ_LINE_BYTES.saturating_sub(buf.len());
        buf.extend_from_slice(&chunk[..n.min(remain)]);
    }

    if buf.is_empty() {
        return None;
    }
    let line_end = buf
        .windows(2)
        .position(|w| w == b"\r\n")
        .or_else(|| buf.iter().position(|&b| b == b'\n'))?;
    let first_line = String::from_utf8_lossy(&buf[..line_end]);
    first_line
        .split_whitespace()
        .nth(1)
        .map(|s| s.to_string())
}

/// 本地回环 PKCE 浏览器一键 OAuth2 登录（支持 Microsoft / Google）
pub async fn authorize_oauth_pkce_browser(
    provider: &str,
    client_id: &str,
    tenant: &str,
    proxy: Option<&ProxyConfig>,
) -> Result<OAuthAuthorizationOutcome, String> {
    let is_google = provider.eq_ignore_ascii_case("google") || provider.eq_ignore_ascii_case("gmail");
    let cid = if client_id.trim().is_empty() {
        if is_google {
            return Err("Google 浏览器 OAuth 登录需先填写您的桌面应用 Client ID (*.apps.googleusercontent.com)".to_string());
        }
        DEFAULT_MICROSOFT_PUBLIC_CLIENT_ID
    } else {
        client_id.trim()
    };
    let t = if tenant.trim().is_empty() {
        "common"
    } else {
        tenant.trim()
    };

    let mut verifier_bytes = [0u8; 32];
    let mut state_bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut verifier_bytes);
    rand::thread_rng().fill_bytes(&mut state_bytes);
    let code_verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
    let challenge_hash = Sha256::digest(code_verifier.as_bytes());
    let code_challenge = URL_SAFE_NO_PAD.encode(challenge_hash);
    let expected_state = hex::encode(state_bytes);

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("无法绑定本地授权回调端口: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();
    let listener_v6 = TcpListener::bind(("[::1]", port)).await.ok();
    let _callback_port_guard = crate::net_proxy::register_local_oauth_callback_port(port);
    let redirect_uri = format!("http://localhost:{port}");

    let auth_url = if is_google {
        let mut u = Url::parse("https://accounts.google.com/o/oauth2/v2/auth")
            .map_err(|e| e.to_string())?;
        u.query_pairs_mut()
            .append_pair("client_id", cid)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", "https://mail.google.com/ openid email")
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent")
            .append_pair("code_challenge", &code_challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &expected_state);
        u.to_string()
    } else {
        let encoded_tenant: String = url::form_urlencoded::byte_serialize(t.as_bytes()).collect();
        let mut u = Url::parse(&format!(
            "https://login.microsoftonline.com/{encoded_tenant}/oauth2/v2.0/authorize"
        ))
        .map_err(|e| e.to_string())?;
        u.query_pairs_mut()
            .append_pair("client_id", cid)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("response_type", "code")
            .append_pair(
                "scope",
                "offline_access openid email https://graph.microsoft.com/Mail.ReadWrite https://graph.microsoft.com/Mail.Send https://graph.microsoft.com/MailboxSettings.ReadWrite https://graph.microsoft.com/User.Read",
            )
            .append_pair("prompt", "select_account")
            .append_pair("code_challenge", &code_challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &expected_state);
        u.to_string()
    };

    open::that(&auth_url).map_err(|e| format!("无法打开系统浏览器: {e}"))?;

    let deadline = tokio::time::Instant::now() + Duration::from_secs(180);
    let code = loop {
        let (mut socket, _) = tokio::time::timeout_at(
            deadline,
            accept_dual_stack_loopback(&listener, listener_v6.as_ref()),
        )
        .await
        .map_err(|_| "等待浏览器 OAuth 回调超时（3 分钟）".to_string())?
        .map_err(|e| format!("接收回调连接失败: {e}"))?;

        let Some(req_path) = read_oauth_callback_request_path(&mut socket).await else {
            // 忽略浏览器 TCP 预连接空闲探测套接字，继续等待真实回调
            continue;
        };

        let Ok(parsed_cb) = Url::parse(&format!("http://localhost{req_path}")) else {
            let _ = socket
                .write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n")
                .await;
            let _ = socket.shutdown().await;
            continue;
        };
        if parsed_cb.path().eq_ignore_ascii_case("/favicon.ico") {
            let _ = socket
                .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                .await;
            let _ = socket.shutdown().await;
            continue;
        }

        let mut cb_code = String::new();
        let mut cb_state = String::new();
        let mut err_code = String::new();
        let mut err_desc = String::new();
        let mut has_error = false;
        for (k, v) in parsed_cb.query_pairs() {
            match k.as_ref() {
                "code" => cb_code = v.into_owned(),
                "state" => cb_state = v.into_owned(),
                "error" => {
                    has_error = true;
                    err_code = v.into_owned();
                }
                "error_description" => {
                    has_error = true;
                    err_desc = v.into_owned();
                }
                _ => {}
            }
        }
        if cb_code.is_empty() && !has_error {
            let _ = socket
                .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                .await;
            let _ = socket.shutdown().await;
            continue;
        }

        let err_msg = if !err_desc.is_empty() {
            err_desc
        } else if !err_code.is_empty() {
            err_code
        } else if has_error {
            "access_denied".to_string()
        } else {
            String::new()
        };

        let ok_page = !has_error && !cb_code.is_empty() && cb_state == expected_state;
        let html_body = if ok_page {
            "<!doctype html><html lang='zh-CN'><head><meta charset='utf-8'><title>MailDesk 授权成功</title><style>body{font-family:system-ui,sans-serif;background:#0b1120;color:#f8fafc;display:flex;align-items:center;justify-content:center;height:100vh;margin:0}.card{background:#131c31;border:1px solid rgba(255,255,255,.1);border-radius:18px;padding:32px 40px;text-align:center;box-shadow:0 20px 50px rgba(0,0,0,.4)}h2{color:#38bdf8;margin:0 0 10px}p{color:#94a3b8;font-size:14px;margin:0}</style></head><body><div class='card'><h2>✓ MailDesk 账号授权成功</h2><p>已安全获取令牌，您可以直接关闭此浏览器标签页返回 MailDesk。</p></div></body></html>"
        } else {
            "<!doctype html><html lang='zh-CN'><head><meta charset='utf-8'><title>MailDesk 授权未完成</title><style>body{font-family:system-ui,sans-serif;background:#0b1120;color:#f8fafc;display:flex;align-items:center;justify-content:center;height:100vh;margin:0}.card{background:#1f1625;border:1px solid rgba(248,113,113,.3);border-radius:18px;padding:32px 40px;text-align:center}h2{color:#f87171;margin:0 0 10px}p{color:#cbd5e1;font-size:14px;margin:0}</style></head><body><div class='card'><h2>授权未完成</h2><p>请返回 MailDesk 查看错误提示或改用设备码方式授权。</p></div></body></html>"
        };
        let http_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            html_body.len(),
            html_body
        );
        let _ = socket.write_all(http_resp.as_bytes()).await;
        let _ = socket.shutdown().await;

        if has_error {
            return Err(format!("浏览器授权被拒绝: {err_msg}"));
        }
        if cb_state != expected_state {
            return Err("OAuth 回调 State 校验不匹配，已拦截".to_string());
        }
        break cb_code;
    };

    let client = build_http_client(proxy, 25)?;
    let token_url = if is_google {
        "https://oauth2.googleapis.com/token".to_string()
    } else {
        let encoded_tenant: String = url::form_urlencoded::byte_serialize(t.as_bytes()).collect();
        format!("https://login.microsoftonline.com/{encoded_tenant}/oauth2/v2.0/token")
    };

    let resp = client
        .post(&token_url)
        .form(&[
            ("client_id", cid),
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("code_verifier", code_verifier.as_str()),
        ])
        .send()
        .await
        .map_err(|e| format!("使用授权码换取令牌失败: {e}"))?;
    let status = resp.status();
    let retry_after = parse_retry_after_header_secs(resp.headers());
    let payload: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        return Err(format_oauth_http_error(status, &payload, retry_after).2);
    }

    let refresh_token = payload
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "授权响应未返回 refresh_token，请重试并允许离线访问权限".to_string())?
        .to_string();
    let access_token = payload
        .get("access_token")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let id_token = payload.get("id_token").and_then(|v| v.as_str());
    let email = resolve_authorized_email(&client, is_google, access_token, id_token).await;

    Ok(OAuthAuthorizationOutcome {
        email,
        refresh_token,
        provider: if is_google { "google" } else { "microsoft" }.to_string(),
        client_id: cid.to_string(),
        tenant: t.to_string(),
    })
}
