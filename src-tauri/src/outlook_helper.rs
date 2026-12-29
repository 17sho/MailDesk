use crate::config::AppPaths;
use crate::domain::{
    AccountStatus, EmailAccount, FetchRequest, OAuthAuthorizationOutcome,
    OutlookAssistantSyncEvent, PostAction, ProxyConfig,
};
use crate::enterprise::{copy_text_with_optional_burn, generate_totp_code};
use crate::net_proxy::{
    build_http_client, ensure_local_webview_socks5_bridge, ComplianceThrottle,
};
use crate::oauth::{
    accept_dual_stack_loopback, invalidate_cached_oauth_token, read_oauth_callback_request_path,
    resolve_authorized_email, DEFAULT_MICROSOFT_PUBLIC_CLIENT_ID,
};
use crate::AppState;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::RngCore;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use url::Url;
use uuid::Uuid;

const BRIDGE_HOST: &str = "maildesk.bridge.local";
const OUTLOOK_FULL_SCOPES: &str = "offline_access openid email https://graph.microsoft.com/Mail.ReadWrite https://graph.microsoft.com/Mail.Send https://graph.microsoft.com/MailboxSettings.ReadWrite https://graph.microsoft.com/User.Read";

const TRUSTED_ASSISTANT_WEBVIEW_DOMAINS: &[&str] = &[
    "live.com",
    "microsoft.com",
    "microsoftonline.com",
    "office.com",
    "office365.com",
    "outlook.com",
    "outlook.live.com",
    "msauth.net",
    "msftauth.net",
    "sfx.ms",
    "google.com",
];

/// 严格校验隔离授权与养护 WebView 当前页面是否处于微软 / Google 官方授信 HTTPS 域名白名单内
pub(crate) fn is_trusted_assistant_webview_url(url: &url::Url) -> bool {
    if url.scheme() != "https" {
        return false;
    }
    let Some(raw_host) = url.host_str() else {
        return false;
    };
    let host = raw_host.to_ascii_lowercase();
    if host.is_empty() || host.ends_with('.') {
        return false;
    }
    TRUSTED_ASSISTANT_WEBVIEW_DOMAINS.iter().any(|domain| {
        host == *domain
            || (host.len() > domain.len()
                && host.ends_with(domain)
                && host.as_bytes()[host.len() - domain.len() - 1] == b'.')
    })
}

fn create_isolated_profile_dir(paths: &AppPaths, prefix: &str) -> Result<PathBuf, String> {
    let dir = paths
        .root
        .join("webview_profiles")
        .join(format!("{prefix}_{}", Uuid::new_v4().simple()));
    fs::create_dir_all(&dir).map_err(|e| format!("创建隔离浏览器缓存目录失败: {e}"))?;
    Ok(dir)
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn derive_macos_store_id(profile_dir: &std::path::Path) -> [u8; 16] {
    let mut hasher = Sha256::new();
    hasher.update(b"maildesk-outlook-webview-profile:");
    hasher.update(profile_dir.to_string_lossy().as_bytes());
    let digest = hasher.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    bytes
}

fn schedule_cleanup_profile_dir(dir: PathBuf) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1800)).await;
        for _ in 0..4 {
            if fs::remove_dir_all(&dir).is_ok() || !dir.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1200)).await;
        }
    });
}

/// 启动或深度清理时清扫异常中断残留的隔离浏览器临时缓存目录（已打开窗口正占用的目录会由操作系统锁自动跳过）
pub fn purge_stale_webview_profiles(paths: &AppPaths) {
    let root = paths.root.join("webview_profiles");
    let Ok(entries) = fs::read_dir(&root) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let _ = fs::remove_dir_all(&p);
        } else {
            let _ = fs::remove_file(&p);
        }
    }
}

/// 主窗口确认退出软件或触发隐私锁屏时，一并安全关闭全部隔离授权、养护与 iCloud 登录子窗口，避免子窗口泄漏或阻止进程退出
pub fn close_all_auxiliary_webviews(app: &AppHandle) {
    let hme_rt = crate::icloud_hme::global_runtime();
    hme_rt.login_seq.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    hme_rt.login_active.store(false, std::sync::atomic::Ordering::SeqCst);

    for (label, win) in app.webview_windows() {
        if label.starts_with("md_oauth_")
            || label.starts_with("md_maint_")
            || label == "icloud-hme-login"
        {
            let _ = win.close();
        }
    }
}

fn generate_bridge_token() -> String {
    let mut b = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut b);
    hex::encode(b)
}

fn proxy_badge_label(proxy: Option<&ProxyConfig>) -> String {
    if let Some(p) = proxy {
        format!("{}://{}:{}", p.proxy_type.as_str().to_uppercase(), p.host, p.port)
    } else if let Some(up) = crate::net_proxy::current_upstream_proxy() {
        format!("前置代理 {}://{}:{}", up.proxy_type.as_str().to_uppercase(), up.host, up.port)
    } else {
        "本机直连 (独立无痕 Cookie)".to_string()
    }
}

fn assistant_ui_event_name(bridge_tok: &str) -> String {
    let prefix = &bridge_tok[..bridge_tok.len().min(16)];
    format!("__md_assistant_ui_{prefix}")
}

fn is_assistant_webview_trusted_now(app: &AppHandle, win_label: &str) -> bool {
    app.get_webview_window(win_label)
        .and_then(|win| win.url().ok())
        .map(|u| is_trusted_assistant_webview_url(&u))
        .unwrap_or(false)
}

/// 每次向隔离 WebView 下发脚本前，实时校验当前窗口 URL 必须处于官方授信 HTTPS 域名白名单内
fn eval_on_trusted_assistant_webview(app: &AppHandle, win_label: &str, js: &str) -> bool {
    let Some(win) = app.get_webview_window(win_label) else {
        return false;
    };
    let is_trusted = win
        .url()
        .map(|u| is_trusted_assistant_webview_url(&u))
        .unwrap_or(false);
    if !is_trusted {
        return false;
    }
    win.eval(js).is_ok()
}

/// 向封闭 Shadow DOM 内的助手悬浮栏派发仅含非敏感 UI 状态的通知事件（绝不携带明文密码或验证码）
fn send_assistant_ui_notice(
    app: &AppHandle,
    win_label: &str,
    bridge_tok: &str,
    payload: Value,
) {
    let evt_name = assistant_ui_event_name(bridge_tok);
    if let (Ok(evt_json), Ok(payload_json)) = (
        serde_json::to_string(&evt_name),
        serde_json::to_string(&payload),
    ) {
        let js = format!(
            r#"(function() {{
  if (window.location.protocol !== "https:") return;
  window.dispatchEvent(new CustomEvent({evt_json}, {{ detail: {payload_json} }}));
}})();"#
        );
        let _ = eval_on_trusted_assistant_webview(app, win_label, &js);
    }
}

/// 在实时核验当前页面属于官方授信 HTTPS 域名后，通过自包含脚本直接向登录框或改密旧密码框注入凭据
fn eval_fill_login_credentials(
    app: &AppHandle,
    win_label: &str,
    bridge_tok: &str,
    email: &str,
    secret: &str,
    current_pw_only: bool,
) {
    let evt_name = assistant_ui_event_name(bridge_tok);
    let (Ok(evt_json), Ok(email_json), Ok(secret_json)) = (
        serde_json::to_string(&evt_name),
        serde_json::to_string(email),
        serde_json::to_string(secret),
    ) else {
        return;
    };
    let cur_only_lit = if current_pw_only { "true" } else { "false" };
    let js = format!(
        r#"(function() {{
  const TRUSTED = ["live.com","microsoft.com","microsoftonline.com","office.com","office365.com","outlook.com","outlook.live.com","msauth.net","msftauth.net","sfx.ms","google.com"];
  if (window.location.protocol !== "https:") return;
  const host = (window.location.hostname || "").toLowerCase();
  if (!host || host.endsWith(".") || !TRUSTED.some((d) => host === d || host.endsWith("." + d))) return;

  function setNative(el, val) {{
    if (!el) return false;
    el.focus();
    const proto = Object.getPrototypeOf(el);
    const desc = Object.getOwnPropertyDescriptor(proto, "value") || Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value");
    if (desc && desc.set) {{
      desc.set.call(el, val);
    }} else {{
      el.value = val;
    }}
    el.dispatchEvent(new Event("input", {{ bubbles: true }}));
    el.dispatchEvent(new Event("change", {{ bubbles: true }}));
    el.dispatchEvent(new KeyboardEvent("keyup", {{ bubbles: true }}));
    return true;
  }}

  function findVisible(selectors) {{
    for (const sel of selectors) {{
      const list = document.querySelectorAll(sel);
      for (const el of list) {{
        if (!el || el.disabled || el.readOnly) continue;
        const rect = el.getBoundingClientRect();
        if (rect.width > 20 && rect.height > 12) return el;
      }}
    }}
    return null;
  }}

  const em = {email_json};
  const pw = {secret_json};
  let detail;
  if ({cur_only_lit}) {{
    const curInput = findVisible(['#CurrentPassword', 'input[name="CurrentPassword"]', 'input[autocomplete="current-password"]']);
    if (curInput && pw) {{
      setNative(curInput, pw);
      detail = {{ ok: true, msg: "已填入改密表单（旧密 + 新密），提交成功后请点右侧「加密回写新密码」" }};
    }} else if (!pw) {{
      detail = {{ ok: false, msg: "当前账号本地未保存旧密码，请手动输入旧密码" }};
    }} else {{
      detail = {{ ok: false, msg: "未找到当前旧密码输入框，请先完成登录验证进入改密页" }};
    }}
  }} else {{
    const filled = [];
    const emInput = findVisible(['input[name="loginfmt"]', 'input[type="email"]', '#i0116', '#usernameEntry', '#identifierId']);
    if (emInput && em) {{
      setNative(emInput, em);
      filled.push("邮箱");
    }}
    const pwInput = findVisible(['input[name="passwd"]', 'input[name="Passwd"]', '#i0118', '#passwordEntry', 'input[type="password"]']);
    if (pwInput && pw) {{
      setNative(pwInput, pw);
      filled.push("密码");
    }}
    if (filled.length > 0) {{
      detail = {{ ok: true, msg: "已安全填入: " + filled.join(" + ") }};
    }} else if (pwInput && !pw) {{
      detail = {{ ok: false, msg: "该账号本地未保存登录密码，请手动输入密码" }};
    }} else {{
      detail = {{ ok: false, msg: "当前页面未检测到可填入的邮箱/密码输入框" }};
    }}
  }}
  window.dispatchEvent(new CustomEvent({evt_json}, {{ detail }}));
}})();"#
    );
    let _ = eval_on_trusted_assistant_webview(app, win_label, &js);
}

/// 在实时核验当前页面属于官方授信 HTTPS 域名后，通过自包含脚本直接填入一次性验证码并通知悬浮栏（事件载荷不含验证码明文）
fn eval_fill_verification_code(
    app: &AppHandle,
    win_label: &str,
    bridge_tok: &str,
    code: &str,
    ui_msg: &str,
) {
    let evt_name = assistant_ui_event_name(bridge_tok);
    let (Ok(evt_json), Ok(code_json), Ok(msg_json)) = (
        serde_json::to_string(&evt_name),
        serde_json::to_string(code),
        serde_json::to_string(ui_msg),
    ) else {
        return;
    };
    let js = format!(
        r#"(function() {{
  const TRUSTED = ["live.com","microsoft.com","microsoftonline.com","office.com","office365.com","outlook.com","outlook.live.com","msauth.net","msftauth.net","sfx.ms","google.com"];
  if (window.location.protocol !== "https:") return;
  const host = (window.location.hostname || "").toLowerCase();
  if (!host || host.endsWith(".") || !TRUSTED.some((d) => host === d || host.endsWith("." + d))) return;

  const otc = {code_json};
  if (otc) {{
    const selectors = [
      'input[name="otc"]',
      '#iOttText',
      'input[name="iOttText"]',
      '#idTxtBx_SAOTCC_OTC',
      'input[id*="OTC"]',
      'input[id*="otc"]',
      'input[name="totpPin"]',
      '#totpPin',
      'input[autocomplete="one-time-code"]',
      'input[type="tel"]',
      'input[type="number"]'
    ];
    let target = null;
    for (const sel of selectors) {{
      const list = document.querySelectorAll(sel);
      for (const el of list) {{
        if (!el || el.disabled || el.readOnly) continue;
        const rect = el.getBoundingClientRect();
        if (rect.width > 20 && rect.height > 12) {{ target = el; break; }}
      }}
      if (target) break;
    }}
    if (target) {{
      target.focus();
      const proto = Object.getPrototypeOf(target);
      const desc = Object.getOwnPropertyDescriptor(proto, "value") || Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value");
      if (desc && desc.set) {{
        desc.set.call(target, otc);
      }} else {{
        target.value = otc;
      }}
      target.dispatchEvent(new Event("input", {{ bubbles: true }}));
      target.dispatchEvent(new Event("change", {{ bubbles: true }}));
      target.dispatchEvent(new KeyboardEvent("keyup", {{ bubbles: true }}));
    }}
  }}
  window.dispatchEvent(new CustomEvent({evt_json}, {{ detail: {{ ok: true, msg: {msg_json} }} }}));
}})();"#
    );
    let _ = eval_on_trusted_assistant_webview(app, win_label, &js);
}

/// 定向刷取已绑定的辅助接码邮箱最新邮件，随后检索最新的微软安全验证码
async fn fetch_and_find_ms_security_code(
    app: &AppHandle,
    target_account_id: Option<i64>,
    target_email: &str,
    recovery_email_hint: &str,
) -> Option<(String, String, String)> {
    let st = app.state::<AppState>();
    let db = st.db.clone();
    let paths = st.paths.clone();
    let logger = st.logger.clone();
    let rr = st.route_resolver.clone();

    let resolved_target_email = if !target_email.trim().is_empty() {
        target_email.trim().to_string()
    } else if let Some(aid) = target_account_id {
        db.get_account(aid)
            .ok()
            .flatten()
            .map(|a| a.email)
            .unwrap_or_default()
    } else {
        String::new()
    };

    let target_query_opt = if resolved_target_email.is_empty() {
        None
    } else {
        Some(resolved_target_email.as_str())
    };

    // 1. 优先采用手填的辅助邮箱提示；未手填时自动从数据库查询该账号绑定的辅助邮箱
    let explicit_rec = recovery_email_hint.trim().to_lowercase();
    let bound_rec = if explicit_rec.is_empty() && !resolved_target_email.is_empty() {
        db.get_account_recovery_email(&resolved_target_email)
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
    } else {
        None
    };
    let effective_rec = if !explicit_rec.is_empty() {
        Some(explicit_rec)
    } else {
        bound_rec
    };

    let mut candidates: Vec<EmailAccount> = Vec::new();
    if let Some(ref rec_email) = effective_rec {
        if rec_email.contains('@') {
            if let Ok(found) = db.find_accounts_by_email(rec_email) {
                for acc in found {
                    if acc.account_id != target_account_id
                        && !candidates.iter().any(|c| c.account_id == acc.account_id)
                    {
                        candidates.push(acc);
                    }
                }
            }
        } else if let Ok(accounts) = db.list_accounts() {
            if let Some(matched) = accounts.into_iter().find(|a| {
                a.account_id != target_account_id
                    && (a.email.eq_ignore_ascii_case(rec_email)
                        || a.email
                            .split('@')
                            .next()
                            .map(|p| p.eq_ignore_ascii_case(rec_email))
                            .unwrap_or(false))
            }) {
                candidates.push(matched);
            }
        }
    } else {
        // 2. 未绑定任何辅助邮箱且未手填提示时：先直接在本地已有邮件库中秒查，严禁在百号大库下盲刷前 3 个无关账号
        if let Some(hit) = db.find_latest_microsoft_security_code(target_query_opt) {
            return Some(hit);
        }
        if let Ok(accounts) = db.list_accounts() {
            if accounts.len() <= 3 {
                for a in accounts {
                    if a.account_id != target_account_id {
                        candidates.push(a);
                    }
                }
            }
        }
    }

    if !candidates.is_empty() {
        let settings = db.load_enterprise_settings();
        let quick_req = FetchRequest {
            folders: vec!["INBOX".to_string()],
            max_messages: 8,
            recent_days: 1,
            headers_only: false,
            keywords: settings.extract_keywords.clone(),
            custom_pattern: settings.extract_pattern.clone(),
            include_raw: false,
            include_special_folders: true,
            include_sent_folders: false,
            post_action: PostAction::None,
            action_target_folder: String::new(),
            confirmed_actions: false,
            rescue_junk_to_inbox: settings.rescue_junk_to_inbox,
        };
        let throttle = ComplianceThrottle::new(4, 0, 0);
        for cand in candidates {
            let _ = crate::execute_single_account_fetch(
                &db,
                &paths,
                &logger,
                &rr,
                &throttle,
                cand,
                &quick_req,
            )
            .await;
        }
    }

    db.find_latest_microsoft_security_code(target_query_opt)
}

/// 通过走指定代理 + 独立无痕 WebView2 环境执行 OAuth2 PKCE 授权（彻底隔离系统浏览器 Cookie 并防止直连泄露本机 IP）
pub async fn authorize_oauth_isolated_webview(
    app: AppHandle,
    provider: &str,
    client_id: &str,
    tenant: &str,
    proxy_id: Option<i64>,
    account_id: Option<i64>,
    email_hint: Option<String>,
) -> Result<OAuthAuthorizationOutcome, String> {
    let st = app.state::<AppState>();
    let existing_acc = match account_id {
        Some(aid) => Some(
            st.db
                .get_account(aid)?
                .ok_or_else(|| "找不到指定的邮箱账号".to_string())?,
        ),
        None => None,
    };

    // 解析严格代理出口：若对已有账号授权，严格遵循其绑定代理/代理池；若新建账号且选了固定代理，使用该代理
    let proxy: Option<ProxyConfig> = if let Some(ref acc) = existing_acc {
        st.route_resolver.resolve(&st.db, acc)?.proxy
    } else if let Some(pid) = proxy_id {
        let p = st
            .db
            .get_proxy(pid)?
            .ok_or_else(|| "所选代理不存在，已阻断登录以防直连".to_string())?;
        if !p.enabled {
            return Err("所选代理已禁用，请先启用该代理或切换其他代理节点".to_string());
        }
        Some(p)
    } else {
        let settings = st.db.load_enterprise_settings();
        if settings.proxy_fetch_enabled {
            st.db
                .list_proxies()
                .ok()
                .and_then(|v| v.into_iter().find(|p| p.is_default && p.enabled))
                .or_else(|| {
                    st.db
                        .list_proxies()
                        .ok()
                        .and_then(|v| v.into_iter().find(|p| p.enabled))
                })
        } else {
            None
        }
    };

    let is_google =
        provider.eq_ignore_ascii_case("google") || provider.eq_ignore_ascii_case("gmail");
    let cid = if !client_id.trim().is_empty() {
        client_id.trim().to_string()
    } else if let Some(ref acc) = existing_acc {
        if !acc.client_id.trim().is_empty() {
            acc.client_id.trim().to_string()
        } else if is_google {
            return Err("Google OAuth 登录请先填写桌面应用 Client ID".to_string());
        } else {
            DEFAULT_MICROSOFT_PUBLIC_CLIENT_ID.to_string()
        }
    } else if is_google {
        return Err("Google OAuth 登录请先填写桌面应用 Client ID".to_string());
    } else {
        DEFAULT_MICROSOFT_PUBLIC_CLIENT_ID.to_string()
    };

    let t = if !tenant.trim().is_empty() {
        tenant.trim().to_string()
    } else if let Some(ref acc) = existing_acc {
        if acc.tenant.trim().is_empty() {
            "common".to_string()
        } else {
            acc.tenant.trim().to_string()
        }
    } else {
        "common".to_string()
    };

    let effective_email_hint = email_hint
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| existing_acc.as_ref().map(|a| a.email.clone()))
        .unwrap_or_default();
    let has_saved_secret = existing_acc
        .as_ref()
        .map(|a| !a.secret.is_empty())
        .unwrap_or(false);
    let totp_secret = existing_acc
        .as_ref()
        .map(|a| a.totp_secret.clone())
        .unwrap_or_default();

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
        .map_err(|e| format!("无法绑定本地隔离授权回调端口: {e}"))?;
    let cb_port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let listener_v6 = TcpListener::bind(("[::1]", cb_port)).await.ok();
    let _callback_port_guard = crate::net_proxy::register_local_oauth_callback_port(cb_port);
    let redirect_uri = format!("http://localhost:{cb_port}");

    let auth_url = if is_google {
        let mut u =
            Url::parse("https://accounts.google.com/o/oauth2/v2/auth").map_err(|e| e.to_string())?;
        u.query_pairs_mut()
            .append_pair("client_id", &cid)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", "https://mail.google.com/ openid email")
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent")
            .append_pair("code_challenge", &code_challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &expected_state);
        if !effective_email_hint.is_empty() {
            u.query_pairs_mut()
                .append_pair("login_hint", &effective_email_hint);
        }
        u
    } else {
        let encoded_tenant: String =
            url::form_urlencoded::byte_serialize(t.as_bytes()).collect();
        let mut u = Url::parse(&format!(
            "https://login.microsoftonline.com/{encoded_tenant}/oauth2/v2.0/authorize"
        ))
        .map_err(|e| e.to_string())?;
        u.query_pairs_mut()
            .append_pair("client_id", &cid)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", OUTLOOK_FULL_SCOPES)
            .append_pair(
                "prompt",
                if effective_email_hint.is_empty() {
                    "select_account"
                } else {
                    "login"
                },
            )
            .append_pair("code_challenge", &code_challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &expected_state);
        if !effective_email_hint.is_empty() {
            u.query_pairs_mut()
                .append_pair("login_hint", &effective_email_hint);
        }
        u
    };

    let local_socks_url = ensure_local_webview_socks5_bridge(proxy.as_ref())?;
    let profile_dir = create_isolated_profile_dir(&st.paths, "oauth")?;
    let win_label = format!("md_oauth_{}", Uuid::new_v4().simple());
    let bridge_tok = generate_bridge_token();
    let badge = proxy_badge_label(proxy.as_ref());

    let init_js = build_assistant_init_script(
        "oauth",
        &bridge_tok,
        &badge,
        &effective_email_hint,
        has_saved_secret,
        !totp_secret.trim().is_empty(),
        "",
    );

    let app_for_nav = app.clone();
    let label_for_nav = win_label.clone();
    let tok_for_nav = bridge_tok.clone();
    let email_for_nav = effective_email_hint.clone();
    let totp_for_nav = totp_secret.clone();

    let title_str = if effective_email_hint.is_empty() {
        format!("MailDesk 隔离安全授权 · {badge}")
    } else {
        format!("MailDesk 隔离安全授权 · {} · {badge}", effective_email_hint)
    };

    let mut builder = WebviewWindowBuilder::new(&app, &win_label, WebviewUrl::External(auth_url))
        .title(title_str)
        .inner_size(580.0, 740.0)
        .min_inner_size(460.0, 560.0)
        .center()
        .incognito(true)
        .initialization_script(&init_js)
        .on_navigation(move |nav_url| {
            if nav_url.host_str() == Some(BRIDGE_HOST) {
                handle_oauth_bridge_call(
                    app_for_nav.clone(),
                    label_for_nav.clone(),
                    tok_for_nav.clone(),
                    account_id,
                    email_for_nav.clone(),
                    totp_for_nav.clone(),
                    nav_url.clone(),
                );
                return false;
            }
            true
        });

    #[cfg(any(windows, target_os = "linux"))]
    {
        builder = builder.data_directory(profile_dir.clone());
    }
    #[cfg(target_os = "macos")]
    {
        builder = builder.profile_identifier(derive_macos_store_id(&profile_dir));
    }

    if let Some(px_url) = local_socks_url {
        builder = builder.proxy_url(px_url);
    }

    let webview_win = builder
        .build()
        .map_err(|e| format!("启动隔离内嵌授权浏览器失败: {e}"))?;

    let (closed_tx, closed_rx) = tokio::sync::oneshot::channel::<()>();
    let closed_tx_cell = Arc::new(Mutex::new(Some(closed_tx)));
    let profile_for_close = profile_dir.clone();
    webview_win.on_window_event(move |ev| {
        if matches!(ev, WindowEvent::Destroyed) {
            if let Ok(mut g) = closed_tx_cell.lock() {
                if let Some(tx) = g.take() {
                    let _ = tx.send(());
                }
            }
            schedule_cleanup_profile_dir(profile_for_close.clone());
        }
    });

    let deadline = tokio::time::Instant::now() + Duration::from_secs(240);
    tokio::pin!(closed_rx);
    let code = loop {
        let accept_res = tokio::select! {
            acc_res = tokio::time::timeout_at(
                deadline,
                accept_dual_stack_loopback(&listener, listener_v6.as_ref()),
            ) => acc_res,
            _ = &mut closed_rx => {
                return Err("已关闭隔离授权窗口，登录已取消".to_string());
            }
        };
        let mut socket = match accept_res {
            Ok(Ok((s, _))) => s,
            Ok(Err(e)) => {
                let _ = webview_win.close();
                schedule_cleanup_profile_dir(profile_dir);
                return Err(format!("接收授权回调失败: {e}"));
            }
            Err(_) => {
                let _ = webview_win.close();
                schedule_cleanup_profile_dir(profile_dir);
                return Err("等待隔离浏览器登录超时（4 分钟）".to_string());
            }
        };

        let Some(req_path) = read_oauth_callback_request_path(&mut socket).await else {
            // 忽略 WebView2 预连接空闲套接字，继续等待真实回调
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
        let mut state_got = String::new();
        let mut err_code = String::new();
        let mut err_desc = String::new();
        let mut has_error = false;
        for (k, v) in parsed_cb.query_pairs() {
            match k.as_ref() {
                "code" => cb_code = v.into_owned(),
                "state" => state_got = v.into_owned(),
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

        let ok_page = !has_error && !cb_code.is_empty() && state_got == expected_state;
        let html_body = if ok_page {
            "<!doctype html><html lang='zh-CN'><head><meta charset='utf-8'><title>授权成功</title><style>body{font-family:system-ui,sans-serif;background:#0b1120;color:#f8fafc;display:flex;align-items:center;justify-content:center;height:100vh;margin:0}.c{background:#131c31;border:1px solid rgba(56,189,248,.25);border-radius:18px;padding:28px 36px;text-align:center}h3{color:#38bdf8;margin:0 0 8px}p{color:#94a3b8;font-size:13px;margin:0}</style></head><body><div class='c'><h3>✓ 隔离代理授权完成</h3><p>正在为您安全换取离线 Refresh Token 并自动关闭窗口…</p></div></body></html>"
        } else {
            "<!doctype html><html lang='zh-CN'><head><meta charset='utf-8'><title>授权未完成</title></head><body style='font-family:system-ui;background:#0b1120;color:#f87171;display:flex;align-items:center;justify-content:center;height:100vh;margin:0'><h3>授权未完成，请返回 MailDesk 查看详情</h3></body></html>"
        };
        let http_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            html_body.len(),
            html_body
        );
        let _ = socket.write_all(http_resp.as_bytes()).await;
        let _ = socket.shutdown().await;
        let _ = webview_win.close();
        schedule_cleanup_profile_dir(profile_dir);

        if has_error {
            return Err(format!("微软/Google 拒绝授权: {err_msg}"));
        }
        if state_got != expected_state {
            return Err("OAuth State 安全校验不匹配，已拦截".to_string());
        }
        break cb_code;
    };

    let client = build_http_client(proxy.as_ref(), 25)?;
    let token_url = if is_google {
        "https://oauth2.googleapis.com/token".to_string()
    } else {
        let encoded_tenant: String =
            url::form_urlencoded::byte_serialize(t.as_bytes()).collect();
        format!("https://login.microsoftonline.com/{encoded_tenant}/oauth2/v2.0/token")
    };

    let resp = client
        .post(&token_url)
        .form(&[
            ("client_id", cid.as_str()),
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("code_verifier", code_verifier.as_str()),
        ])
        .send()
        .await
        .map_err(|e| format!("通过代理换取 Refresh Token 失败: {e}"))?;
    let status = resp.status();
    let payload: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        let desc = payload
            .get("error_description")
            .or_else(|| payload.get("error"))
            .and_then(|v| v.as_str())
            .unwrap_or("换取令牌失败");
        return Err(format!("换取 OAuth2 令牌失败: {desc}"));
    }

    let refresh_token = payload
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "响应未返回 refresh_token，请重试并允许离线访问权限".to_string())?
        .to_string();
    let access_token = payload
        .get("access_token")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let id_token = payload.get("id_token").and_then(|v| v.as_str());
    let mut resolved_email =
        resolve_authorized_email(&client, is_google, access_token, id_token).await;
    if resolved_email.is_empty() && !effective_email_hint.is_empty() {
        resolved_email = effective_email_hint;
    }

    let prov_norm = if is_google { "google" } else { "microsoft" }.to_string();

    // 若针对已有账号发起隔离授权（例如纯密码号转 OAuth2 Token 或重抓令牌），结合令牌受众与原协议安全加密写回并广播同步事件
    if let Some(aid) = account_id {
        if let Ok(updated) = st.db.update_account_oauth_bundle_with_hint(
            aid,
            &cid,
            &t,
            &refresh_token,
            &prov_norm,
            Some(access_token),
        ) {
            invalidate_cached_oauth_token(Some(aid), &updated.email);
            st.db.record_audit(
                "outlook_isolated_oauth",
                "success",
                &format!("{} 已通过隔离代理内嵌浏览器更新完整 OAuth2 令牌", updated.email),
                Some(aid),
            );
            let _ = app.emit(
                "outlook-assistant-synced",
                OutlookAssistantSyncEvent {
                    account_id: aid,
                    email: updated.email.clone(),
                    action: "oauth".to_string(),
                    detail: format!("{} 已写入最新 OAuth2 Refresh Token", updated.email),
                },
            );
        }
    }

    Ok(OAuthAuthorizationOutcome {
        email: resolved_email,
        refresh_token,
        provider: prov_norm,
        client_id: cid,
        tenant: t,
    })
}

fn handle_oauth_bridge_call(
    app: AppHandle,
    win_label: String,
    expected_tok: String,
    account_id: Option<i64>,
    email_hint: String,
    totp_secret: String,
    nav_url: Url,
) {
    let mut tok = String::new();
    let mut cmd = String::new();
    let mut rec_hint = String::new();
    for (k, v) in nav_url.query_pairs() {
        match k.as_ref() {
            "tok" => tok = v.into_owned(),
            "cmd" => cmd = v.into_owned(),
            "rec" => rec_hint = v.into_owned(),
            _ => {}
        }
    }
    if tok != expected_tok {
        return;
    }

    tauri::async_runtime::spawn(async move {
        if !is_assistant_webview_trusted_now(&app, &win_label) {
            return;
        }
        let st = app.state::<AppState>();
        let latest_acc = account_id.and_then(|aid| st.db.get_account(aid).ok().flatten());
        let cur_email = latest_acc
            .as_ref()
            .map(|a| a.email.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| email_hint.clone());

        match cmd.as_str() {
            "fill_login" => {
                let cur_secret = latest_acc
                    .as_ref()
                    .map(|a| a.secret.as_str())
                    .unwrap_or("");
                eval_fill_login_credentials(
                    &app,
                    &win_label,
                    &expected_tok,
                    &cur_email,
                    cur_secret,
                    false,
                );
            }
            "fill_totp" | "totp" => {
                let eff_totp = latest_acc
                    .as_ref()
                    .map(|a| a.totp_secret.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(totp_secret.as_str());
                if eff_totp.trim().is_empty() {
                    send_assistant_ui_notice(
                        &app,
                        &win_label,
                        &expected_tok,
                        json!({ "ok": false, "cmd": "fill_totp", "msg": "该账号尚未保存 2FA TOTP 密钥" }),
                    );
                } else {
                    match generate_totp_code(eff_totp) {
                        Ok(code) => {
                            let _ = copy_text_with_optional_burn(&code, 30);
                            eval_fill_verification_code(
                                &app,
                                &win_label,
                                &expected_tok,
                                &code,
                                "已计算并自动填入 2FA 动态码（同时已复制至剪贴板）",
                            );
                        }
                        Err(e) => {
                            send_assistant_ui_notice(
                                &app,
                                &win_label,
                                &expected_tok,
                                json!({ "ok": false, "cmd": "fill_totp", "msg": e }),
                            );
                        }
                    }
                }
            }
            "fetch_otp" | "ms_otp" => {
                if let Some((code, from_email, _subj)) =
                    fetch_and_find_ms_security_code(&app, account_id, &cur_email, &rec_hint).await
                {
                    let _ = copy_text_with_optional_burn(&code, 45);
                    eval_fill_verification_code(
                        &app,
                        &win_label,
                        &expected_tok,
                        &code,
                        &format!("已从 {from_email} 提取微软安全码并自动填入"),
                    );
                } else {
                    send_assistant_ui_notice(
                        &app,
                        &win_label,
                        &expected_tok,
                        json!({
                            "ok": false,
                            "cmd": "fetch_otp",
                            "msg": "暂未在 MailDesk 库内找到微软安全验证码邮件，请稍等几秒再点一次"
                        }),
                    );
                }
            }
            _ => {}
        }
    });
}

/// 打开 Outlook / Microsoft 账号独立代理隔离养护窗口（异步在 Tokio 工作池调度创建，避免 Windows WebView2 主线程重入死锁）
pub async fn open_outlook_maintenance_webview(
    app: AppHandle,
    account_id: i64,
    mode: &str,
    preset_value: Option<String>,
) -> Result<String, String> {
    let st = app.state::<AppState>();
    let acc = st
        .db
        .get_account(account_id)?
        .ok_or_else(|| "找不到指定的邮箱账号".to_string())?;
    let route = st.route_resolver.resolve(&st.db, &acc)?;
    let local_socks_url = ensure_local_webview_socks5_bridge(route.proxy.as_ref())?;
    let badge = proxy_badge_label(route.proxy.as_ref());

    let (norm_mode, target_url_str, mode_title) = match mode.trim() {
        "alias" => (
            "alias",
            "https://account.live.com/names/manage",
            "Outlook 别名管理",
        ),
        "password" => (
            "password",
            "https://account.live.com/password/change",
            "修改微软密码并加密回写",
        ),
        "security_2fa" => (
            "security_2fa",
            "https://account.live.com/proofs/manage/additional",
            "安全辅助邮箱 & 2FA 双重验证",
        ),
        _ => (
            "unlock",
            "https://account.live.com/",
            "风控锁定账号独立代理辅助解锁",
        ),
    };

    let target_url = Url::parse(target_url_str).map_err(|e| e.to_string())?;
    let profile_dir = create_isolated_profile_dir(&st.paths, &format!("maint_{account_id}"))?;
    let win_label = format!("md_maint_{}_{}", account_id, Uuid::new_v4().simple());
    let bridge_tok = generate_bridge_token();
    let preset = preset_value.unwrap_or_default().trim().to_string();

    let init_js = build_assistant_init_script(
        norm_mode,
        &bridge_tok,
        &badge,
        &acc.email,
        !acc.secret.is_empty(),
        !acc.totp_secret.trim().is_empty(),
        &preset,
    );

    let app_for_nav = app.clone();
    let label_for_nav = win_label.clone();
    let tok_for_nav = bridge_tok.clone();
    let preset_for_nav = preset.clone();

    let mut builder = WebviewWindowBuilder::new(&app, &win_label, WebviewUrl::External(target_url))
        .title(format!("MailDesk · {mode_title} · {} · {badge}", acc.email))
        .inner_size(1020.0, 780.0)
        .min_inner_size(760.0, 560.0)
        .center()
        .incognito(true)
        .initialization_script(&init_js)
        .on_navigation(move |nav_url| {
            if nav_url.host_str() == Some(BRIDGE_HOST) {
                handle_maintenance_bridge_call(
                    app_for_nav.clone(),
                    label_for_nav.clone(),
                    tok_for_nav.clone(),
                    account_id,
                    preset_for_nav.clone(),
                    nav_url.clone(),
                );
                return false;
            }
            true
        });

    #[cfg(any(windows, target_os = "linux"))]
    {
        builder = builder.data_directory(profile_dir.clone());
    }
    #[cfg(target_os = "macos")]
    {
        builder = builder.profile_identifier(derive_macos_store_id(&profile_dir));
    }

    if let Some(px_url) = local_socks_url {
        builder = builder.proxy_url(px_url);
    }

    let webview_win = builder
        .build()
        .map_err(|e| format!("打开隔离养护浏览器窗口失败: {e}"))?;

    let profile_for_close = profile_dir.clone();
    webview_win.on_window_event(move |ev| {
        if matches!(ev, WindowEvent::Destroyed) {
            schedule_cleanup_profile_dir(profile_for_close.clone());
        }
    });

    Ok(win_label)
}

fn handle_maintenance_bridge_call(
    app: AppHandle,
    win_label: String,
    expected_tok: String,
    account_id: i64,
    preset_hint: String,
    nav_url: Url,
) {
    let mut tok = String::new();
    let mut cmd = String::new();
    let mut val = String::new();
    let mut extra = String::new();
    for (k, v) in nav_url.query_pairs() {
        match k.as_ref() {
            "tok" => tok = v.into_owned(),
            "cmd" => cmd = v.into_owned(),
            "val" => val = v.into_owned(),
            "extra" => extra = v.into_owned(),
            _ => {}
        }
    }
    if tok != expected_tok {
        return;
    }

    tauri::async_runtime::spawn(async move {
        if !is_assistant_webview_trusted_now(&app, &win_label) {
            return;
        }
        let st = app.state::<AppState>();
        let Ok(Some(cur_acc)) = st.db.get_account(account_id) else {
            send_assistant_ui_notice(
                &app,
                &win_label,
                &expected_tok,
                json!({ "ok": false, "cmd": cmd, "msg": "账号在本地数据库中已不存在" }),
            );
            return;
        };

        match cmd.as_str() {
            "fill_login" => {
                eval_fill_login_credentials(
                    &app,
                    &win_label,
                    &expected_tok,
                    &cur_acc.email,
                    &cur_acc.secret,
                    false,
                );
            }
            "fill_current_password" => {
                eval_fill_login_credentials(
                    &app,
                    &win_label,
                    &expected_tok,
                    &cur_acc.email,
                    &cur_acc.secret,
                    true,
                );
            }
            "fill_totp" | "totp" => {
                let candidate_secret = if !val.trim().is_empty() {
                    val.trim().to_string()
                } else {
                    cur_acc.totp_secret.clone()
                };
                if candidate_secret.trim().is_empty() {
                    send_assistant_ui_notice(
                        &app,
                        &win_label,
                        &expected_tok,
                        json!({ "ok": false, "cmd": "fill_totp", "msg": "尚未配置 2FA 密钥（可先点击提取页面 2FA 密钥）" }),
                    );
                } else {
                    match generate_totp_code(&candidate_secret) {
                        Ok(code) => {
                            let _ = copy_text_with_optional_burn(&code, 30);
                            eval_fill_verification_code(
                                &app,
                                &win_label,
                                &expected_tok,
                                &code,
                                "已计算并自动填入 6 位动态码（同时已复制至剪贴板）",
                            );
                        }
                        Err(e) => {
                            send_assistant_ui_notice(
                                &app,
                                &win_label,
                                &expected_tok,
                                json!({ "ok": false, "cmd": "fill_totp", "msg": e }),
                            );
                        }
                    }
                }
            }
            "fetch_otp" | "ms_otp" => {
                let rec_hint = if !val.trim().is_empty() {
                    val.as_str()
                } else {
                    preset_hint.as_str()
                };
                if let Some((code, from_email, _)) =
                    fetch_and_find_ms_security_code(&app, Some(account_id), &cur_acc.email, rec_hint)
                        .await
                {
                    let _ = copy_text_with_optional_burn(&code, 45);
                    eval_fill_verification_code(
                        &app,
                        &win_label,
                        &expected_tok,
                        &code,
                        &format!("已从 {from_email} 秒查微软安全码并自动填入"),
                    );
                } else {
                    send_assistant_ui_notice(
                        &app,
                        &win_label,
                        &expected_tok,
                        json!({
                            "ok": false,
                            "cmd": "fetch_otp",
                            "msg": "暂未收到新微软安全码邮件，请确认验证码已发送后稍等 3 秒再试"
                        }),
                    );
                }
            }
            "save_password" => match st.db.update_account_secret_only(account_id, &val) {
                Ok(updated) => {
                    invalidate_cached_oauth_token(Some(account_id), &updated.email);
                    st.db.record_audit(
                        "outlook_change_password",
                        "success",
                        &format!("{} 已加密回写新密码", updated.email),
                        Some(account_id),
                    );
                    let _ = app.emit(
                        "outlook-assistant-synced",
                        OutlookAssistantSyncEvent {
                            account_id,
                            email: updated.email.clone(),
                            action: "password".to_string(),
                            detail: format!("{} 新密码已通过 DPAPI 加密同步回本地数据库", updated.email),
                        },
                    );
                    send_assistant_ui_notice(
                        &app,
                        &win_label,
                        &expected_tok,
                        json!({
                            "ok": true,
                            "cmd": "save_password",
                            "hasSavedSecret": !val.is_empty(),
                            "msg": "✅ 新密码已加密回写 MailDesk 数据库"
                        }),
                    );
                }
                Err(e) => {
                    send_assistant_ui_notice(
                        &app,
                        &win_label,
                        &expected_tok,
                        json!({ "ok": false, "cmd": "save_password", "msg": e }),
                    );
                }
            },
            "save_alias" => {
                let old_email = cur_acc.email.clone();
                let note_tag = if old_email.eq_ignore_ascii_case(val.trim()) {
                    String::new()
                } else {
                    format!("原邮箱:{old_email}")
                };
                match st
                    .db
                    .update_account_primary_email(account_id, &val, &note_tag)
                {
                    Ok(updated) => {
                        invalidate_cached_oauth_token(Some(account_id), &old_email);
                        invalidate_cached_oauth_token(Some(account_id), &updated.email);
                        st.db.record_audit(
                            "outlook_update_alias",
                            "success",
                            &format!("{old_email} -> {}", updated.email),
                            Some(account_id),
                        );
                        let _ = app.emit(
                            "outlook-assistant-synced",
                            OutlookAssistantSyncEvent {
                                account_id,
                                email: updated.email.clone(),
                                action: "alias".to_string(),
                                detail: format!("主别名已更新为 {}（原邮箱已归档至备注）", updated.email),
                            },
                        );
                        send_assistant_ui_notice(
                            &app,
                            &win_label,
                            &expected_tok,
                            json!({
                                "ok": true,
                                "cmd": "save_alias",
                                "newEmail": updated.email,
                                "msg": format!("✅ 已同步新主别名 {} 回 MailDesk", updated.email)
                            }),
                        );
                    }
                    Err(e) => {
                        send_assistant_ui_notice(
                            &app,
                            &win_label,
                            &expected_tok,
                            json!({ "ok": false, "cmd": "save_alias", "msg": e }),
                        );
                    }
                }
            }
            "save_2fa" => {
                if val.trim().is_empty() && extra.trim().is_empty() {
                    send_assistant_ui_notice(
                        &app,
                        &win_label,
                        &expected_tok,
                        json!({ "ok": false, "cmd": "save_2fa", "msg": "未检测到有效的 TOTP Base32 密钥或 25 位恢复码" }),
                    );
                    return;
                }
                let live_code = if !val.trim().is_empty() {
                    generate_totp_code(&val).unwrap_or_default()
                } else {
                    String::new()
                };
                match st
                    .db
                    .update_account_totp_and_recovery(account_id, &val, &extra)
                {
                    Ok(updated) => {
                        st.db.record_audit(
                            "outlook_bind_2fa",
                            "success",
                            &format!(
                                "{} 已保存 2FA 密钥={} 恢复码={}",
                                updated.email,
                                !val.trim().is_empty(),
                                !extra.trim().is_empty()
                            ),
                            Some(account_id),
                        );
                        let summary = match (!val.trim().is_empty(), !extra.trim().is_empty()) {
                            (true, true) => format!("{} 已加密回写 2FA 密钥与 25 位恢复码", updated.email),
                            (true, false) => format!("{} 已加密回写 2FA TOTP 密钥", updated.email),
                            (false, true) => format!("{} 已回写微软 25 位恢复码至备注", updated.email),
                            (false, false) => updated.email.clone(),
                        };
                        let _ = app.emit(
                            "outlook-assistant-synced",
                            OutlookAssistantSyncEvent {
                                account_id,
                                email: updated.email.clone(),
                                action: "security_2fa".to_string(),
                                detail: summary.clone(),
                            },
                        );
                        if !live_code.is_empty() {
                            eval_fill_verification_code(
                                &app,
                                &win_label,
                                &expected_tok,
                                &live_code,
                                &format!("✅ {summary}"),
                            );
                        } else {
                            send_assistant_ui_notice(
                                &app,
                                &win_label,
                                &expected_tok,
                                json!({
                                    "ok": true,
                                    "cmd": "save_2fa",
                                    "msg": format!("✅ {summary}")
                                }),
                            );
                        }
                    }
                    Err(e) => {
                        send_assistant_ui_notice(
                            &app,
                            &win_label,
                            &expected_tok,
                            json!({ "ok": false, "cmd": "save_2fa", "msg": e }),
                        );
                    }
                }
            }
            "mark_unlocked" => {
                let probe_res = match st.route_resolver.resolve(&st.db, &cur_acc) {
                    Ok(route) => {
                        crate::probe_account_connection_with_self_heal(
                            &st.db,
                            &cur_acc,
                            route.proxy.as_ref(),
                        )
                        .await
                    }
                    Err(e) => Err(e),
                };
                let detail = match probe_res {
                    Ok(ok_msg) => {
                        let d = format!("人工辅助解锁并重测通过 · {ok_msg}");
                        let _ = st
                            .db
                            .update_account_status(account_id, AccountStatus::Success, &d);
                        d
                    }
                    Err(_) => {
                        let d = "已在隔离窗口完成人工解锁，状态已重置为就绪（若开启了双重验证建议顺手授权 OAuth2 令牌）".to_string();
                        let _ = st
                            .db
                            .update_account_status(account_id, AccountStatus::Success, &d);
                        d
                    }
                };
                let _ = app.emit(
                    "outlook-assistant-synced",
                    OutlookAssistantSyncEvent {
                        account_id,
                        email: cur_acc.email.clone(),
                        action: "unlock".to_string(),
                        detail: format!("{} 已恢复在线状态", cur_acc.email),
                    },
                );
                send_assistant_ui_notice(
                    &app,
                    &win_label,
                    &expected_tok,
                    json!({
                        "ok": true,
                        "cmd": "mark_unlocked",
                        "msg": format!("✅ {detail}")
                    }),
                );
            }
            _ => {}
        }
    });
}

pub(crate) fn build_assistant_init_script(
    mode: &str,
    bridge_token: &str,
    proxy_badge: &str,
    email: &str,
    has_saved_secret: bool,
    has_totp: bool,
    preset_value: &str,
) -> String {
    let secret_hint = if has_saved_secret {
        "密码已本地加密托管（点击按需注入）"
    } else {
        "未保存本地密码"
    };
    let ui_evt = assistant_ui_event_name(bridge_token);
    let cfg = json!({
        "mode": mode,
        "tok": bridge_token,
        "badge": proxy_badge,
        "email": email,
        "hasSavedSecret": has_saved_secret,
        "secretHint": secret_hint,
        "hasTotp": has_totp,
        "preset": preset_value,
        "uiEvent": ui_evt,
    });
    let cfg_json = serde_json::to_string(&cfg).unwrap_or_else(|_| "{}".to_string());

    format!(
        r#"(function() {{
  if (window !== window.top) return;
  const TRUSTED_DOMAINS = [
    "live.com",
    "microsoft.com",
    "microsoftonline.com",
    "office.com",
    "office365.com",
    "outlook.com",
    "outlook.live.com",
    "msauth.net",
    "msftauth.net",
    "sfx.ms",
    "google.com"
  ];
  function isTrustedOfficialPage() {{
    try {{
      if (window.location.protocol !== "https:") return false;
      const host = (window.location.hostname || "").toLowerCase();
      if (!host || host.endsWith(".")) return false;
      return TRUSTED_DOMAINS.some((d) => host === d || host.endsWith("." + d));
    }} catch (_) {{
      return false;
    }}
  }}
  if (!isTrustedOfficialPage()) return;
  if (window.__mdAssistantBooted) return;
  Object.defineProperty(window, "__mdAssistantBooted", {{
    value: true,
    writable: false,
    configurable: false,
    enumerable: false
  }});
  const CFG = {cfg_json};

  function callBridge(cmd, val, extra, rec) {{
    if (!isTrustedOfficialPage()) return;
    const u = new URL("https://{BRIDGE_HOST}/act");
    u.searchParams.set("tok", CFG.tok);
    u.searchParams.set("cmd", cmd);
    if (val) u.searchParams.set("val", val);
    if (extra) u.searchParams.set("extra", extra);
    if (rec) u.searchParams.set("rec", rec);
    window.location.assign(u.toString());
  }}

  function setNativeInput(el, value) {{
    if (!el) return false;
    el.focus();
    const proto = Object.getPrototypeOf(el);
    const desc = Object.getOwnPropertyDescriptor(proto, "value") || Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value");
    if (desc && desc.set) {{
      desc.set.call(el, value);
    }} else {{
      el.value = value;
    }}
    el.dispatchEvent(new Event("input", {{ bubbles: true }}));
    el.dispatchEvent(new Event("change", {{ bubbles: true }}));
    el.dispatchEvent(new KeyboardEvent("keyup", {{ bubbles: true }}));
    return true;
  }}

  function findVisibleInput(selectors) {{
    for (const sel of selectors) {{
      const list = document.querySelectorAll(sel);
      for (const el of list) {{
        if (!el || el.disabled || el.readOnly) continue;
        const rect = el.getBoundingClientRect();
        if (rect.width > 20 && rect.height > 12) return el;
      }}
    }}
    return null;
  }}

  function randomStrongPass() {{
    const upper = "ABCDEFGHJKLMNPQRSTUVWXYZ";
    const lower = "abcdefghijkmnopqrstuvwxyz";
    const nums = "23456789";
    const syms = "!@#%^*_+-=";
    const pick = (s) => s[Math.floor(Math.random() * s.length)];
    let out = pick(upper) + pick(lower) + pick(nums) + pick(syms);
    const all = upper + lower + nums;
    for (let i = 0; i < 10; i++) out += pick(all);
    return out;
  }}

  function randomAliasPrefix() {{
    const words = ["nova", "zephyr", "lynx", "orbit", "velo", "aura", "crest", "pulse", "echo", "solis"];
    const w = words[Math.floor(Math.random() * words.length)];
    const tail = Math.random().toString(36).slice(2, 7);
    const num = Math.floor(10 + Math.random() * 89);
    return w + "_" + tail + num;
  }}

  function sniff2faAndRecovery() {{
    const text = (document.body && document.body.innerText) ? document.body.innerText : "";
    let totp = "";
    let rec = "";

    const html = (document.body && document.body.innerHTML) ? document.body.innerHTML : "";
    const otpMatch = html.match(/otpauth:\/\/totp\/[^"'&\s<>]+[?&]secret=([A-Z2-7]{{16,64}})/i);
    if (otpMatch && otpMatch[1]) {{
      totp = otpMatch[1].toUpperCase();
    }}
    if (!totp) {{
      const lines = text.split(/\r?\n/).map(s => s.trim()).filter(Boolean);
      for (const line of lines) {{
        const mGrouped = line.match(/\b([A-Z2-7]{{4}}(?:[\s-][A-Z2-7]{{4}}){{3,7}})\b/i);
        if (mGrouped && mGrouped[1]) {{
          const candidate = mGrouped[1].replace(/[\s-]/g, "").toUpperCase();
          if (candidate.length >= 16 && candidate.length <= 64 && /^[A-Z2-7]+$/.test(candidate)) {{
            totp = candidate;
            break;
          }}
        }}
        const mContig = line.match(/\b([A-Z2-7]{{16,32}})\b/);
        if (mContig && mContig[1] && /[2-7]/.test(mContig[1])) {{
          totp = mContig[1].toUpperCase();
          break;
        }}
      }}
    }}

    const recMatch = text.match(/\b([A-Z0-9]{{5}}(?:-[A-Z0-9]{{5}}){{4}})\b/);
    if (recMatch && recMatch[1]) {{
      rec = recMatch[1].toUpperCase();
    }}
    return {{ totp, rec }};
  }}

  function mountBar() {{
    if (!isTrustedOfficialPage()) return;
    if (!document.documentElement || document.getElementById("__md_outlook_bar_host")) return;
    const host = document.createElement("div");
    host.id = "__md_outlook_bar_host";
    host.style.cssText = "position:fixed;top:8px;left:50%;transform:translateX(-50%);z-index:2147483646;pointer-events:none;width:min(96vw,960px);";
    const root = host.attachShadow({{ mode: "closed" }});

    const style = document.createElement("style");
    style.textContent = `
      .bar {{
        pointer-events: auto;
        font-family: "Segoe UI", "PingFang SC", "Microsoft YaHei", system-ui, sans-serif;
        background: rgba(15, 23, 42, 0.93);
        backdrop-filter: blur(14px);
        color: #f8fafc;
        border: 1px solid rgba(56, 189, 248, 0.35);
        border-radius: 14px;
        padding: 8px 12px;
        box-shadow: 0 12px 32px rgba(2, 6, 23, 0.45);
        display: flex;
        flex-direction: column;
        gap: 6px;
        font-size: 12px;
      }}
      .row {{
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 6px;
      }}
      .badge {{
        background: rgba(14, 165, 233, 0.18);
        color: #7dd3fc;
        border: 1px solid rgba(56, 189, 248, 0.3);
        border-radius: 999px;
        padding: 2px 9px;
        font-weight: 600;
        font-size: 11px;
        white-space: nowrap;
      }}
      .email {{
        color: #e2e8f0;
        font-weight: 600;
        max-width: 220px;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
      }}
      button {{
        appearance: none;
        border: 1px solid rgba(148, 163, 184, 0.28);
        background: rgba(30, 41, 59, 0.95);
        color: #f1f5f9;
        border-radius: 999px;
        padding: 4px 10px;
        font-size: 11.5px;
        font-weight: 600;
        cursor: pointer;
        transition: all .14s ease;
        white-space: nowrap;
      }}
      button:hover {{
        background: rgba(51, 65, 85, 1);
        border-color: rgba(56, 189, 248, 0.55);
      }}
      button.primary {{
        background: linear-gradient(135deg, #0284c7, #2563eb);
        border-color: rgba(125, 211, 252, 0.45);
        color: #fff;
      }}
      button.success {{
        background: linear-gradient(135deg, #059669, #10b981);
        border-color: rgba(110, 231, 183, 0.45);
        color: #fff;
      }}
      input {{
        background: rgba(15, 23, 42, 0.9);
        border: 1px solid rgba(148, 163, 184, 0.35);
        color: #f8fafc;
        border-radius: 999px;
        padding: 3px 10px;
        font-size: 11.5px;
        outline: none;
        min-width: 145px;
      }}
      input:focus {{
        border-color: #38bdf8;
      }}
      .toast {{
        color: #6ee7b7;
        font-size: 11.5px;
        font-weight: 500;
        margin-left: auto;
      }}
      .toast.err {{ color: #fca5a5; }}
      .spacer {{ flex: 1; }}
      .collapsed .body-rows {{ display: none; }}
    `;

    const wrap = document.createElement("div");
    wrap.className = "bar";
    const initNewPass = CFG.mode === "password" ? (CFG.preset || randomStrongPass()) : "";
    const initAlias = CFG.mode === "alias" ? (CFG.preset || randomAliasPrefix()) : "";
    const initRecEmail = CFG.mode === "security_2fa" ? (CFG.preset || "") : "";

    wrap.innerHTML = `
      <div class="row">
        <span id="md_badge" class="badge"></span>
        <span id="md_email" class="email"></span>
        <span id="md_toast" class="toast">人工人机验证请在页面直接完成</span>
        <span class="spacer"></span>
        <button id="md_dock" title="切换悬浮栏停靠在页面顶部或底部">⇅ 移到底部</button>
        <button id="md_toggle">收起</button>
      </div>
      <div class="body-rows" style="display:flex;flex-direction:column;gap:6px;">
        <div class="row">
          <button id="md_fill_login" class="primary">🔑 一键填号密</button>
          <button id="md_fill_totp">🔢 填 2FA 动态码</button>
          <button id="md_fetch_otp">📨 秒查微软安全码</button>
          <span id="md_mode_slot" class="row"></span>
        </div>
      </div>
    `;

    root.appendChild(style);
    root.appendChild(wrap);
    document.documentElement.appendChild(host);

    const badgeEl = root.getElementById("md_badge");
    if (badgeEl) badgeEl.textContent = "🛡️ " + (CFG.badge || "");
    const emailEl = root.getElementById("md_email");
    if (emailEl) emailEl.textContent = CFG.email || "新账号隔离登录";
    const loginBtn = root.getElementById("md_fill_login");
    if (loginBtn && CFG.secretHint) loginBtn.title = CFG.secretHint;

    let dockedBottom = false;
    const dockBtn = root.getElementById("md_dock");
    if (dockBtn) {{
      dockBtn.onclick = () => {{
        dockedBottom = !dockedBottom;
        if (dockedBottom) {{
          host.style.top = "auto";
          host.style.bottom = "10px";
          dockBtn.textContent = "⇅ 移回顶部";
        }} else {{
          host.style.bottom = "auto";
          host.style.top = "8px";
          dockBtn.textContent = "⇅ 移到底部";
        }}
      }};
    }}

    const toastEl = root.getElementById("md_toast");
    const showMsg = (msg, isErr) => {{
      if (!toastEl) return;
      toastEl.textContent = msg;
      toastEl.className = isErr ? "toast err" : "toast";
    }};

    let collapsed = false;
    const toggleBtn = root.getElementById("md_toggle");
    toggleBtn.onclick = () => {{
      collapsed = !collapsed;
      wrap.className = collapsed ? "bar collapsed" : "bar";
      toggleBtn.textContent = collapsed ? "展开助手" : "收起";
    }};

    root.getElementById("md_fill_login").onclick = () => {{
      if (!CFG.email && !CFG.hasSavedSecret) {{
        showMsg("当前为新账号空白登录，请直接在页面输入邮箱与密码", true);
        return;
      }}
      callBridge("fill_login", "", "", "");
    }};

    let sniffedTotpSecret = "";
    root.getElementById("md_fill_totp").onclick = () => {{
      callBridge("fill_totp", sniffedTotpSecret, "", "");
    }};

    root.getElementById("md_fetch_otp").onclick = () => {{
      showMsg("正在定向同步辅助邮箱并检索最新微软安全码…", false);
      const recInput = root.getElementById("md_rec_email");
      const recVal = recInput ? recInput.value.trim() : CFG.preset;
      callBridge("fetch_otp", recVal, "", recVal);
    }};

    const slot = root.getElementById("md_mode_slot");
    if (CFG.mode === "password") {{
      slot.innerHTML = `
        <input id="md_new_pw" type="text" placeholder="输入或生成新密码" />
        <button id="md_rand_pw">🎲 随机强密</button>
        <button id="md_fill_pw_change" class="primary">⚡ 填旧密+新密</button>
        <button id="md_save_pw_db" class="success">💾 加密回写新密码</button>
      `;
      const pwBox = root.getElementById("md_new_pw");
      if (pwBox) pwBox.value = initNewPass;
      root.getElementById("md_rand_pw").onclick = () => {{
        pwBox.value = randomStrongPass();
        showMsg("已生成高强度新密码", false);
      }};
      root.getElementById("md_fill_pw_change").onclick = () => {{
        const nw = findVisibleInput(['#NewPassword', 'input[name="NewPassword"]', 'input[autocomplete="new-password"]']);
        const re = findVisibleInput(['#RetypePassword', 'input[name="RetypePassword"]', '#ConfirmNewPassword']);
        let cnt = 0;
        if (nw && pwBox.value.trim()) {{ setNativeInput(nw, pwBox.value.trim()); cnt++; }}
        if (re && pwBox.value.trim()) {{ setNativeInput(re, pwBox.value.trim()); cnt++; }}
        if (CFG.hasSavedSecret) {{
          callBridge("fill_current_password", "", "", "");
        }} else if (cnt > 0) {{
          showMsg("已填入新密码（该号未保存旧密码，请手动补充旧密码后提交并加密回写）", false);
        }} else {{
          showMsg("未找到改密输入框，请先完成登录验证进入改密页", true);
        }}
      }};
      root.getElementById("md_save_pw_db").onclick = () => {{
        const v = pwBox.value.trim();
        if (!v) {{ showMsg("新密码不能为空", true); return; }}
        callBridge("save_password", v, "", "");
      }};
    }} else if (CFG.mode === "alias") {{
      slot.innerHTML = `
        <input id="md_alias_val" type="text" placeholder="新别名或完整新主邮箱" />
        <button id="md_rand_alias">🎲 随机前缀</button>
        <button id="md_fill_alias" class="primary">⚡ 填入别名框</button>
        <button id="md_save_alias_db" class="success">💾 同步新主邮箱回库</button>
      `;
      const alBox = root.getElementById("md_alias_val");
      if (alBox) alBox.value = initAlias;
      root.getElementById("md_rand_alias").onclick = () => {{
        alBox.value = randomAliasPrefix();
      }};
      root.getElementById("md_fill_alias").onclick = () => {{
        const raw = alBox.value.trim();
        const prefix = raw.includes("@") ? raw.split("@")[0] : raw;
        const target = findVisibleInput(['#AssociatedIdLive', 'input[name*="AssociatedId"]', 'input[id*="Alias"]']);
        if (target) {{
          setNativeInput(target, prefix);
          showMsg("已填入新别名前缀: " + prefix, false);
        }} else {{
          showMsg("请先点击页面上的「添加电子邮件」展开新别名输入框", true);
        }}
      }};
      root.getElementById("md_save_alias_db").onclick = () => {{
        let raw = alBox.value.trim();
        if (raw && !raw.includes("@")) raw = raw + "@outlook.com";
        if (!raw.includes("@")) {{ showMsg("请输入完整的新主别名邮箱", true); return; }}
        callBridge("save_alias", raw, "", "");
      }};
    }} else if (CFG.mode === "security_2fa") {{
      slot.innerHTML = `
        <input id="md_rec_email" type="text" placeholder="辅助接码邮箱 (可选)" />
        <button id="md_fill_rec">📧 填辅助邮箱</button>
        <button id="md_sniff_2fa" class="success">🧬 提取页面 2FA 密钥/恢复码并回写</button>
      `;
      const recBox = root.getElementById("md_rec_email");
      if (recBox) recBox.value = initRecEmail;
      root.getElementById("md_fill_rec").onclick = () => {{
        const v = recBox.value.trim();
        if (!v) {{ showMsg("请先输入辅助邮箱地址", true); return; }}
        const target = findVisibleInput(['#EmailAddress', 'input[name="EmailAddress"]', 'input[type="email"]']);
        if (target) {{
          setNativeInput(target, v);
          showMsg("已填入辅助邮箱 " + v, false);
        }} else {{
          const proofPrefix = v.split("@")[0];
          const proofInput = findVisibleInput(['#iProofEmail', 'input[name="iProofEmail"]']);
          if (proofInput) {{
            setNativeInput(proofInput, proofPrefix || v);
            showMsg("已填入辅助邮箱验证前缀", false);
          }} else {{
            showMsg("当前页面未检测到辅助邮箱输入框", true);
          }}
        }}
      }};
      root.getElementById("md_sniff_2fa").onclick = () => {{
        const res = sniff2faAndRecovery();
        if (res.totp) sniffedTotpSecret = res.totp;
        if (!res.totp && !res.rec) {{
          showMsg("未在当前页面发现 Base32 密钥或 25 位恢复码（请先点开「无法扫描条形码」或生成恢复码）", true);
          return;
        }}
        callBridge("save_2fa", res.totp, res.rec, "");
      }};
    }} else if (CFG.mode === "unlock") {{
      slot.innerHTML = `
        <button id="md_mark_unlocked" class="success">✅ 已完成人工解锁 · 重测恢复在线</button>
      `;
      root.getElementById("md_mark_unlocked").onclick = () => {{
        showMsg("正在重测账号协议连通性并恢复状态…", false);
        callBridge("mark_unlocked", "", "", "");
      }};
    }}

    window.addEventListener(CFG.uiEvent, (ev) => {{
      const res = ev && ev.detail;
      if (!res || typeof res !== "object") return;
      showMsg(res.msg || (res.ok ? "操作成功" : "操作未完成"), !res.ok);
      if (res.ok && typeof res.hasSavedSecret === "boolean") {{
        CFG.hasSavedSecret = res.hasSavedSecret;
      }}
      if (res.ok && res.newEmail) {{
        CFG.email = res.newEmail;
        if (emailEl) emailEl.textContent = res.newEmail;
      }}
    }});
  }}

  if (document.readyState === "loading") {{
    document.addEventListener("DOMContentLoaded", mountBar);
  }} else {{
    mountBar();
  }}
  setInterval(mountBar, 1200);
}})();"#
    )
}
