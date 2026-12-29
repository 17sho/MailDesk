pub mod cf_temp_mail;
pub mod config;
pub mod crypto;
pub mod db;
pub mod domain;
pub mod enterprise;
pub mod graph_client;
pub mod icloud_hme;
pub mod importer;
pub mod local_api;
pub mod mail_parser;
pub mod mcp;
pub mod net_proxy;
pub mod oauth;
pub mod outlook_helper;
pub mod plugins;
pub mod protocols_mail;
pub mod providers;
pub mod win_native;
#[cfg(test)]
mod tests;

use crate::config::{AppLogger, AppPaths};
use crate::crypto::CredentialCipher;
use crate::db::Database;
use crate::domain::{
    format_sender_display, AccountAliveCheckItem, AccountFetchSummary, AccountSendOutcome,
    AccountStatus, AddAccountsResult, AdvancedFilterRequest, AliveCheckProgressEvent,
    AttachmentPreviewPayload, AutomationRule, BackupRestoreOutcome, BatchAccountPatchRequest,
    BatchAttachmentExportOutcome, BatchLinkVisitOutcome, BatchOutlookRuleOutcome,
    BatchTokenRefreshSummary, ContentFilterHit, CreateOutlookServerRuleRequest, DashboardOverview,
    DeviceCodeChallenge, EmailAccount, EnterpriseSettings, FetchRequest, FulltextSearchHit, Group,
    ImportPreviewRow, LocalApiStatus, MailAttachment, MailMergeBatchOutcome, MailMergeBatchRequest,
    MailMergeProgressEvent, MailMessageDetail, MailMessageSummary, OAuthAuthorizationOutcome,
    OAuthTokenRefreshItem, OutgoingAttachment, OutgoingDraft, OutlookRulesSnapshot,
    OutlookServerRule, ParsedMailMessage, PostAction, ProtocolType, ProxyConfig,
    ProxySpeedOutcome, ProxyType, SecurityAuditOutcome, SendStatus, SingleQuickFetchOutcome,
    StorageOptimizeOutcome, StorageStats, Tag, TotpLivePreview, UiPreferences, UpdateCheckOutcome,
    WebhookConfig, WindowBoundsState,
};
use crate::enterprise::{
    audit_outlook_security_rules, batch_visit_action_links, copy_text_with_optional_burn,
    copy_totp_with_auto_clear, download_remote_images_for_html, export_accounts_csv_file,
    export_accounts_txt_file,
    export_audit_report_zip, export_encrypted_backup_file_with_paths,
    export_matched_attachments_to_dir, export_messages_csv_file,
    export_messages_html_archive_to_dir, filter_messages_advanced, filter_messages_content,
    format_filter_hits_tsv, import_encrypted_backup_file_with_paths, normalize_webhook_target_url,
    poll_microsoft_device_code_once, push_formatted_webhook, read_system_clipboard_text,
    run_automation_for_messages, save_eml_atomic, sniff_image_magic, start_microsoft_device_code,
    sync_windows_autostart, translate_email_text, validate_webhook_url,
    verify_host_resolves_public, write_filter_hits_csv, write_system_clipboard_text,
    RemoteImageCache, WebhookPushMessage, BUILTIN_TRUSTED_WEBHOOK_HOSTS,
};
use crate::local_api::{
    generate_local_api_token, render_mail_merge_template, LocalApiController,
};
use crate::graph_client::{
    create_outlook_server_rule, delete_outlook_server_rule, fetch_graph_account,
    list_outlook_server_rules, rescue_graph_junk_to_inbox_now, send_via_graph,
    test_graph_connection,
};
use crate::importer::{import_accounts_file, parse_import_text};
use crate::mail_parser::{
    extract_matches, html_to_text, parse_raw_email, prepare_email_web_document,
    prepare_email_web_document_pre_repaired, validate_custom_regex, web_remote_image_urls,
};
use crate::net_proxy::{
    fetch_proxies_from_remote_api, parse_proxy_lines, parse_single_proxy_spec, probe_proxy_latency,
    set_global_upstream_proxy, ComplianceThrottle, RouteResolver,
};
use crate::oauth::{
    authorize_oauth_pkce_browser, clear_all_cached_oauth_tokens, invalidate_cached_oauth_token,
    poll_standalone_microsoft_device_code, refresh_account_latest_oauth_token,
    register_latest_oauth_cred_loader, register_token_rotation_hook,
    start_standalone_microsoft_device_code,
};
use crate::protocols_mail::{
    classify_protocol_error, discover_custom_imap, fetch_imap_account, fetch_pop3_account,
    rescue_imap_junk_to_inbox_now, send_smtp_probe, send_via_smtp, test_imap_connection,
    test_pop3_connection, wait_imap_idle_signal_with_cursor, ImapIdleSignal,
};
use crate::providers::{
    official_webmail_url, resolve_email_provider_smart, ProviderPreset, ResolvedProviderSuggestion,
    PRESET_PROVIDERS,
};
use crate::win_native::{
    acquire_single_instance_or_wake, apply_win11_tray_popup_style, apply_win11_window_enhancements,
    begin_smooth_window_drag, begin_smooth_window_resize, bring_window_to_front,
    current_cursor_physical_pos, find_cli_eml_argument, invoke_win11_snap_layouts,
    is_window_bounds_visible_on_monitors, monitor_work_area_for_point,
    release_single_instance_lock, show_and_focus_tray_popup, spawn_wakeup_listener,
    tray_overflow_flyout_rect_for_point, trim_app_and_webview_working_set, ExecutionAwakeGuard,
    GlobalHotkeyAction, GlobalHotkeyController, SingleInstanceAcquire,
};

pub(crate) fn set_window_screen_capture_protection(win: &tauri::WebviewWindow, enabled: bool) {
    win_native::set_window_screen_capture_protection(win, enabled);
}
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::{ProgressBarState, ProgressBarStatus};
use tauri::{
    AppHandle, Emitter, Manager, State, UserAttentionType, WebviewUrl, WebviewWindowBuilder,
    WindowEvent,
};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::Semaphore;

pub struct AppState {
    pub paths: AppPaths,
    pub db: Database,
    pub logger: Arc<AppLogger>,
    pub route_resolver: Arc<RouteResolver>,
    pub remote_image_cache: Arc<RemoteImageCache>,
    pub fetch_running: Arc<AtomicBool>,
    pub fetch_cancel: Arc<AtomicBool>,
    pub alive_check_running: Arc<AtomicBool>,
    pub alive_check_cancel: Arc<AtomicBool>,
    pub token_refresh_running: Arc<AtomicBool>,
    pub active_fetching_ids: Arc<Mutex<HashSet<i64>>>,
    pub account_fetch_locks: Arc<Mutex<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>>,
    pub idle_watchers: Arc<Mutex<HashMap<i64, (String, tokio::sync::watch::Sender<bool>)>>>,
    pub app_locked: Arc<AtomicBool>,
    pub force_exit: Arc<AtomicBool>,
    pub verified_update_offer: Arc<Mutex<Option<UpdateCheckOutcome>>>,
    pub staged_update_path: Arc<Mutex<Option<PathBuf>>>,
    pub mail_merge_cancel: Arc<AtomicBool>,
    pub window_revealed: Arc<AtomicBool>,
    pub pending_initial_maximize: AtomicBool,
    pub started_minimized: bool,
    pub bounds_save_seq: Arc<AtomicU64>,
    pub cached_normal_bounds: Arc<Mutex<Option<WindowBoundsState>>>,
    pub hotkeys: Arc<Mutex<GlobalHotkeyController>>,
    pub active_locale: Arc<Mutex<String>>,
    pub tray_icon: Arc<Mutex<Option<tauri::tray::TrayIcon<tauri::Wry>>>>,
    pub tray_copy_item: Arc<Mutex<Option<MenuItem<tauri::Wry>>>>,
    pub tray_fetch_item: Arc<Mutex<Option<MenuItem<tauri::Wry>>>>,
    pub tray_proxy_item: Arc<Mutex<Option<MenuItem<tauri::Wry>>>>,
    pub tray_show_item: Arc<Mutex<Option<MenuItem<tauri::Wry>>>>,
    pub tray_quit_item: Arc<Mutex<Option<MenuItem<tauri::Wry>>>>,
    pub tray_popup_shown_at_ms: Arc<AtomicU64>,
    pub tray_popup_logical_height: Arc<AtomicU64>,
    pub tray_popup_last_anchor: Arc<Mutex<Option<((i32, i32), Option<(i32, i32, i32, i32)>)>>>,
    pub tray_popup_open_seq: Arc<AtomicU64>,
    pub tray_popup_creating: Arc<AtomicBool>,
    pub pending_launch_eml: Arc<Mutex<Option<String>>>,
    pub local_api: Arc<LocalApiController>,
    pub icloud_hme: Arc<icloud_hme::ICloudHmeRuntime>,
}

const TRAY_POPUP_LOGICAL_WIDTH: f64 = 340.0;
const TRAY_POPUP_DEFAULT_HEIGHT: u64 = 398;

fn resolve_tray_popup_logical_width(font_size: u8, locale: &str) -> f64 {
    let is_cjk = locale.starts_with("zh") || locale.starts_with("ja") || locale.starts_with("ko");
    let mut w = TRAY_POPUP_LOGICAL_WIDTH;
    if !is_cjk {
        w += 14.0;
    }
    if font_size > 14 {
        w += ((font_size.saturating_sub(14)) as f64 * 6.0).min(24.0);
    }
    w
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TrayMenuStatePayload {
    version: String,
    open_seq: u64,
    theme_id: String,
    language: String,
    font_size: u8,
    font_weight: u16,
    font_family: String,
    app_locked: bool,
    has_lock_pin: bool,
    fetch_running: bool,
    total_accounts: usize,
    healthy_accounts: usize,
    abnormal_accounts: usize,
    unread_messages: usize,
    idle_active_count: usize,
    proxy_enabled: bool,
    enabled_proxies: usize,
    latest_code: String,
    latest_code_email: String,
    latest_code_subject: String,
}

impl AppState {
    fn emit_log(&self, app: &AppHandle, level: &str, msg: &str) {
        let line = self.logger.log(level, msg);
        let _ = app.emit("log-line", line);
    }

    pub fn is_effectively_locked(&self) -> bool {
        self.app_locked.load(Ordering::SeqCst)
            && !self
                .db
                .load_enterprise_settings()
                .app_lock_pin_hash
                .trim()
                .is_empty()
    }

    /// PIN 隐私锁屏后端硬边界：锁屏激活且已配置 PIN 哈希时，拒绝一切未授权敏感业务 IPC 调用
    pub fn ensure_unlocked(&self) -> Result<(), String> {
        if self.is_effectively_locked() {
            return Err("应用处于隐私锁屏状态，请先输入 PIN 码解锁".to_string());
        }
        Ok(())
    }

    /// 获取按 `account_id` 隔离的单账号异步收件互斥锁，防止单刷、批量收信、IDLE 与 Local API 并发竞态
    pub fn account_fetch_lock(&self, account_id: i64) -> Arc<tokio::sync::Mutex<()>> {
        acquire_account_fetch_mutex_from_pool(&self.account_fetch_locks, account_id)
    }
}

/// 判断账号在当前已激活插件集合下是否应向主工作区、托盘与导出层可见（停用插件时无损隐藏虚拟账号）
pub(crate) fn is_account_visible_with_plugins(
    acc: &EmailAccount,
    hme_active: bool,
    cf_active: bool,
) -> bool {
    (hme_active || !icloud_hme::is_icloud_hme_alias_account(acc))
        && (cf_active || !cf_temp_mail::is_cf_temp_mail_account(acc))
}

/// 统一退出与热更新重启前的全量清理：停止后台任务/API/IDLE/HME 调度器，并销毁全部非 `main` 子窗口以防残余 WebView 阻塞进程退出
fn prepare_full_app_shutdown(app: &AppHandle, state: &AppState) {
    state.force_exit.store(true, Ordering::SeqCst);
    state.fetch_cancel.store(true, Ordering::SeqCst);
    state.alive_check_cancel.store(true, Ordering::SeqCst);
    state.mail_merge_cancel.store(true, Ordering::SeqCst);
    release_single_instance_lock(&state.paths.root);
    state.local_api.stop();
    if let Ok(mut watchers) = state.idle_watchers.lock() {
        for (_, (_, stop_tx)) in watchers.drain() {
            let _ = stop_tx.send(true);
        }
    }
    state.icloud_hme.stop_scheduler();
    outlook_helper::close_all_auxiliary_webviews(app);
    for (label, win) in app.webview_windows() {
        if label != "main" {
            let _ = win.destroy();
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FetchProgressBatchEvent {
    completed: usize,
    total: usize,
    summaries: Vec<AccountFetchSummary>,
    new_messages: Vec<MailMessageSummary>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct IdleNewMailEvent {
    account_id: i64,
    email: String,
    subject: String,
    code: String,
    auto_copied: bool,
    inserted_count: usize,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateProgressEvent {
    downloaded: u64,
    total: u64,
    percent: u8,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct HotkeyCopiedEvent {
    code: String,
    email: String,
    subject: String,
}

fn detect_os_locale() -> &'static str {
    #[cfg(windows)]
    {
        extern "system" {
            fn GetUserDefaultLocaleName(lp_locale_name: *mut u16, cch_locale_name: i32) -> i32;
        }
        let mut buf = [0u16; 85];
        let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
        if len > 1 {
            let tag = String::from_utf16_lossy(&buf[..(len as usize - 1)]).to_ascii_lowercase();
            return map_bcp47_to_locale(&tag);
        }
    }
    if let Ok(env_lang) = std::env::var("LC_ALL").or_else(|_| std::env::var("LANG")) {
        return map_bcp47_to_locale(&env_lang.to_ascii_lowercase());
    }
    "zh-CN"
}

fn map_bcp47_to_locale(lower: &str) -> &'static str {
    if lower.starts_with("zh-tw")
        || lower.starts_with("zh_tw")
        || lower.starts_with("zh-hk")
        || lower.starts_with("zh_hk")
        || lower.starts_with("zh-mo")
        || lower.contains("hant")
    {
        "zh-TW"
    } else if lower.starts_with("zh") {
        "zh-CN"
    } else if lower.starts_with("ja") {
        "ja"
    } else if lower.starts_with("ko") {
        "ko"
    } else if lower.starts_with("ru")
        || lower.starts_with("uk")
        || lower.starts_with("be")
        || lower.starts_with("kk")
    {
        "ru"
    } else if lower.starts_with("es") {
        "es"
    } else if lower.starts_with("fr") {
        "fr"
    } else {
        "en"
    }
}

pub(crate) fn resolve_rust_locale(pref: &str) -> &'static str {
    match pref {
        "zh-CN" => "zh-CN",
        "zh-TW" => "zh-TW",
        "en" => "en",
        "ja" => "ja",
        "ko" => "ko",
        "ru" => "ru",
        "es" => "es",
        "fr" => "fr",
        _ => detect_os_locale(),
    }
}

pub(crate) fn localized_window_title(locale: &str) -> &'static str {
    match locale {
        "zh-TW" => "MailDesk · 郵箱工作台",
        "en" => "MailDesk · Email Workspace",
        "ja" => "MailDesk · メールワークスペース",
        "ko" => "MailDesk · 메일 워크스페이스",
        "ru" => "MailDesk · Почтовая студия",
        "es" => "MailDesk · Espacio de correo",
        "fr" => "MailDesk · Espace Mail",
        _ => "MailDesk · 邮箱工作台",
    }
}

/// 生成系统托盘悬停动态状态摘要（注意 Windows Shell_NotifyIconW szTip 上限为 127 个宽字符）
#[cfg(test)]
pub(crate) fn format_tray_tooltip_summary(
    total_accounts: usize,
    abnormal_accounts: usize,
    unread_messages: usize,
    latest_code: Option<&str>,
) -> String {
    format_tray_tooltip_summary_localized(
        "zh-CN",
        total_accounts,
        abnormal_accounts,
        unread_messages,
        latest_code,
    )
}

pub(crate) fn format_tray_tooltip_summary_localized(
    locale: &str,
    total_accounts: usize,
    abnormal_accounts: usize,
    unread_messages: usize,
    latest_code: Option<&str>,
) -> String {
    let (k_acc, k_err, k_unread, k_code) = match locale {
        "zh-TW" => ("帳號", "異常", "未讀", "最新碼"),
        "en" => ("Accounts", "Issues", "Unread", "Code"),
        "ja" => ("アカウント", "異常", "未読", "コード"),
        "ko" => ("계정", "오류", "미읽음", "코드"),
        "ru" => ("Акк.", "Ошибки", "Непроч.", "Код"),
        "es" => ("Cuentas", "Alertas", "No leídos", "Código"),
        "fr" => ("Comptes", "Erreurs", "Non lus", "Code"),
        _ => ("账号", "异常", "未读", "最新码"),
    };
    let mut parts = vec![format!("{k_acc} {total_accounts}")];
    if abnormal_accounts > 0 {
        parts.push(format!("{k_err} {abnormal_accounts}"));
    }
    parts.push(format!("{k_unread} {unread_messages}"));
    if let Some(code) = latest_code.map(str::trim).filter(|s| !s.is_empty()) {
        let short_code: String = code.chars().take(16).collect();
        parts.push(format!("{k_code} {short_code}"));
    }
    let full = format!("MailDesk · {}", parts.join(" | "));
    full.chars().take(120).collect()
}

pub(crate) fn sanitize_enterprise_for_frontend(mut ent: EnterpriseSettings) -> EnterpriseSettings {
    if !ent.app_lock_pin_hash.trim().is_empty() {
        ent.app_lock_pin_hash = "__PIN_CONFIGURED__".to_string();
    }
    ent
}

fn has_usable_system_tray(state: &AppState) -> bool {
    state.tray_icon.lock().map(|g| g.is_some()).unwrap_or(false)
}

fn query_tray_menu_state_with_overview_flag(app: &AppHandle) -> (TrayMenuStatePayload, bool) {
    let st = app.state::<AppState>();
    let ent = st.db.load_enterprise_settings();
    let ui = st.db.load_ui_preferences();
    let has_lock_pin = !ent.app_lock_pin_hash.trim().is_empty();
    let app_locked = has_lock_pin && st.app_locked.load(Ordering::SeqCst);
    let locale = st
        .active_locale
        .lock()
        .ok()
        .map(|g| g.clone())
        .unwrap_or_else(|| resolve_rust_locale(&ui.language).to_string());

    let (
        ov_loaded,
        total_accounts,
        healthy_accounts,
        abnormal_accounts,
        unread_messages,
        enabled_proxies,
        idle_active_count,
        latest_code,
        latest_code_email,
        latest_code_subject,
    ) = if app_locked {
        (false, 0, 0, 0, 0, 0, 0, String::new(), String::new(), String::new())
    } else {
        let hme_active = plugins::is_icloud_hme_plugin_active(&st.db, &st.paths);
        let cf_active = plugins::is_cf_temp_mail_plugin_active(&st.db, &st.paths);
        let ov = st
            .db
            .dashboard_overview_with_plugins(hme_active, cf_active)
            .ok();
        let idle_cnt = st.idle_watchers.lock().map(|g| g.len()).unwrap_or(0);
        let (code, email, subj) = st
            .db
            .latest_verification_code_with_plugins(hme_active, cf_active)
            .unwrap_or_default();
        (
            ov.is_some(),
            ov.as_ref().map(|o| o.total_accounts).unwrap_or(0),
            ov.as_ref().map(|o| o.healthy_accounts).unwrap_or(0),
            ov.as_ref().map(|o| o.abnormal_accounts).unwrap_or(0),
            ov.as_ref().map(|o| o.unread_messages).unwrap_or(0),
            ov.as_ref().map(|o| o.enabled_proxies).unwrap_or(0),
            idle_cnt,
            code,
            email,
            subj,
        )
    };

    let theme_id = if ui.theme_id.trim().is_empty() {
        if ui.dark_theme {
            "obsidian".to_string()
        } else {
            "snow".to_string()
        }
    } else {
        ui.theme_id
    };

    (
        TrayMenuStatePayload {
            version: env!("CARGO_PKG_VERSION").to_string(),
            open_seq: st.tray_popup_open_seq.load(Ordering::SeqCst),
            theme_id,
            language: locale,
            font_size: ui.font_size,
            font_weight: ui.font_weight,
            font_family: ui.font_family,
            app_locked,
            has_lock_pin,
            fetch_running: st.fetch_running.load(Ordering::SeqCst),
            total_accounts,
            healthy_accounts,
            abnormal_accounts,
            unread_messages,
            idle_active_count,
            proxy_enabled: ent.proxy_fetch_enabled,
            enabled_proxies,
            latest_code,
            latest_code_email,
            latest_code_subject,
        },
        ov_loaded,
    )
}

/// 动态刷新系统托盘悬停摘要与全部 5 项右键菜单多语言文案（单次查库复用构建事件载荷，锁屏状态下自动隐藏验证码明文）
pub(crate) fn refresh_tray_dynamic_labels(app: &AppHandle) {
    let st = app.state::<AppState>();
    let (payload, ov_loaded) = query_tray_menu_state_with_overview_flag(app);
    let is_locked = payload.app_locked;
    let locale = payload.language.as_str();
    let latest_code_opt = if is_locked || payload.latest_code.trim().is_empty() {
        None
    } else {
        Some(payload.latest_code.as_str())
    };

    let copy_label = if is_locked {
        match locale {
            "zh-TW" => "🔒 隱私鎖屏中 (解鎖後可複製驗證碼)".to_string(),
            "en" => "🔒 Screen Locked (Unlock to Copy Code)".to_string(),
            "ja" => "🔒 ロック中 (解除後にコードをコピー)".to_string(),
            "ko" => "🔒 화면 잠금 중 (잠금 해제 후 복사)".to_string(),
            "ru" => "🔒 Заблокировано (разблокируйте для копирования)".to_string(),
            "es" => "🔒 Bloqueado (desbloquee para copiar código)".to_string(),
            "fr" => "🔒 Verrouillé (déverrouillez pour copier)".to_string(),
            _ => "🔒 隐私锁屏中 (解锁后可复制验证码)".to_string(),
        }
    } else {
        match (locale, latest_code_opt) {
            ("zh-TW", Some(code)) => format!("📋 複製最新驗證碼 ({code})"),
            ("zh-TW", None) => "📋 複製最新驗證碼 (暫無)".to_string(),
            ("en", Some(code)) => format!("📋 Copy Latest Code ({code})"),
            ("en", None) => "📋 Copy Latest Code (None)".to_string(),
            ("ja", Some(code)) => format!("📋 最新認証コードをコピー ({code})"),
            ("ja", None) => "📋 最新認証コードをコピー (なし)".to_string(),
            ("ko", Some(code)) => format!("📋 최신 인증코드 복사 ({code})"),
            ("ko", None) => "📋 최신 인증코드 복사 (없음)".to_string(),
            ("ru", Some(code)) => format!("📋 Копировать код ({code})"),
            ("ru", None) => "📋 Копировать код (нет)".to_string(),
            ("es", Some(code)) => format!("📋 Copiar último código ({code})"),
            ("es", None) => "📋 Copiar último código (ninguno)".to_string(),
            ("fr", Some(code)) => format!("📋 Copier le dernier code ({code})"),
            ("fr", None) => "📋 Copier le dernier code (aucun)".to_string(),
            (_, Some(code)) => format!("📋 复制最新验证码 ({code})"),
            (_, None) => "📋 复制最新验证码 (暂无)".to_string(),
        }
    };
    if let Ok(g) = st.tray_copy_item.lock() {
        if let Some(item) = g.as_ref() {
            let _ = item.set_text(copy_label);
        }
    }

    let fetch_label = match locale {
        "zh-TW" => "▶ 立即背景全部取件",
        "en" => "▶ Fetch All Accounts Now",
        "ja" => "▶ 今すぐ全アカウント受信",
        "ko" => "▶ 지금 전체 계정 가져오기",
        "ru" => "▶ Проверить всю почту",
        "es" => "▶ Recibir todas las cuentas",
        "fr" => "▶ Tout relever maintenant",
        _ => "▶ 立即后台全部取件",
    };
    if let Ok(g) = st.tray_fetch_item.lock() {
        if let Some(item) = g.as_ref() {
            let _ = item.set_text(fetch_label);
        }
    }

    let proxy_on = payload.proxy_enabled;
    let proxy_label = match (locale, proxy_on) {
        ("zh-TW", true) => "🌐 全域代理輪詢：已開啟 (點擊關閉)",
        ("zh-TW", false) => "🌐 全域代理輪詢：未開啟 (點擊開啟)",
        ("en", true) => "🌐 Global Proxy Pool: ON (Click to disable)",
        ("en", false) => "🌐 Global Proxy Pool: OFF (Click to enable)",
        ("ja", true) => "🌐 グローバルプロキシ：ON (クリックで無効化)",
        ("ja", false) => "🌐 グローバルプロキシ：OFF (クリックで有効化)",
        ("ko", true) => "🌐 글로벌 프록시 풀: 켜짐 (클릭하여 끄기)",
        ("ko", false) => "🌐 글로벌 프록시 풀: 꺼짐 (클릭하여 켜기)",
        ("ru", true) => "🌐 Пул прокси: ВКЛ (нажмите для откл.)",
        ("ru", false) => "🌐 Пул прокси: ВЫКЛ (нажмите для вкл.)",
        ("es", true) => "🌐 Pool de proxy global: ACTIVO",
        ("es", false) => "🌐 Pool de proxy global: INACTIVO",
        ("fr", true) => "🌐 Pool proxy global : ACTIVÉ",
        ("fr", false) => "🌐 Pool proxy global : DÉSACTIVÉ",
        (_, true) => "🌐 全局代理轮询：已开启 (点击关闭)",
        (_, false) => "🌐 全局代理轮询：未开启 (点击开启)",
    };
    if let Ok(g) = st.tray_proxy_item.lock() {
        if let Some(item) = g.as_ref() {
            let _ = item.set_text(proxy_label);
        }
    };

    let show_base = match locale {
        "zh-TW" => "顯示主視窗",
        "en" => "Show Main Window",
        "ja" => "メインウィンドウを表示",
        "ko" => "메인 창 표시",
        "ru" => "Показать главное окно",
        "es" => "Mostrar ventana principal",
        "fr" => "Afficher la fenêtre principale",
        _ => "显示主窗口",
    };
    let show_label = if cfg!(windows) {
        format!("{show_base} (Alt+X)")
    } else {
        show_base.to_string()
    };
    if let Ok(g) = st.tray_show_item.lock() {
        if let Some(item) = g.as_ref() {
            let _ = item.set_text(show_label);
        }
    }

    let quit_label = match locale {
        "zh-TW" => "徹底結束 MailDesk",
        "en" => "Quit MailDesk",
        "ja" => "MailDesk を終了",
        "ko" => "MailDesk 종료",
        "ru" => "Выйти из MailDesk",
        "es" => "Salir de MailDesk",
        "fr" => "Quitter MailDesk",
        _ => "彻底退出 MailDesk",
    };
    if let Ok(g) = st.tray_quit_item.lock() {
        if let Some(item) = g.as_ref() {
            let _ = item.set_text(quit_label);
        }
    }

    if ov_loaded || is_locked {
        let tip = format_tray_tooltip_summary_localized(
            locale,
            payload.total_accounts,
            payload.abnormal_accounts,
            payload.unread_messages,
            latest_code_opt,
        );
        if let Ok(g) = st.tray_icon.lock() {
            if let Some(tray) = g.as_ref() {
                let _ = tray.set_tooltip(Some(tip));
            }
        }
    }

    let _ = app.emit("tray-state-updated", payload);
}

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) fn is_dark_theme_id(theme_id: &str) -> bool {
    matches!(
        theme_id.trim().to_ascii_lowercase().as_str(),
        "obsidian" | "aurora" | "amethyst" | "oled"
    )
}

pub(crate) fn build_tray_menu_state_payload(app: &AppHandle) -> TrayMenuStatePayload {
    query_tray_menu_state_with_overview_flag(app).0
}

/// 根据托盘点击坐标、所在显示器的物理工作区 (排除任务栏) 以及 Win11/10 `^` 托盘溢出面板矩形，
/// 精确计算托盘控制中心浮窗位置；支持跨异构 DPI 显示器通过 `Shcore.dll!GetDpiForMonitor` 精准缩放并严格遵循「先定位进入目标屏 DPI 上下文 -> 再设置尺寸 -> 再复核定位」
fn position_tray_popup_window(
    win: &tauri::WebviewWindow,
    anchor: (i32, i32),
    avoid_flyout: Option<(i32, i32, i32, i32)>,
    logical_w: f64,
    logical_h: f64,
) {
    let (cx, cy) = anchor;
    let monitors = win.available_monitors().unwrap_or_default();

    let exact_dpi_scale = win_native::monitor_dpi_scale_for_point(cx, cy);
    let mut scale = exact_dpi_scale
        .unwrap_or_else(|| win.scale_factor().unwrap_or(1.0))
        .max(1.0);
    let mut work_rect = (-10000, -10000, 10000, 10000);
    let mut got_rect = false;

    if let Some(((ml, mt, mr, mb), (wl, wt, wr, wb))) = monitor_work_area_for_point(cx, cy) {
        work_rect = (wl, wt, wr, wb);
        got_rect = true;
        if exact_dpi_scale.is_none() {
            if let Some(matched) = monitors.iter().find(|m| {
                let p = m.position();
                let s = m.size();
                (p.x - ml).abs() <= 4
                    && (p.y - mt).abs() <= 4
                    && (s.width as i32 - (mr - ml)).abs() <= 8
                    && (s.height as i32 - (mb - mt)).abs() <= 8
            }) {
                scale = matched.scale_factor().max(1.0);
            } else if let Some(containing) = monitors.iter().find(|m| {
                let p = m.position();
                let s = m.size();
                cx >= p.x
                    && cx < p.x + s.width as i32
                    && cy >= p.y
                    && cy < p.y + s.height as i32
            }) {
                scale = containing.scale_factor().max(1.0);
            }
        }
    } else if let Some(m) = monitors
        .iter()
        .find(|m| {
            let p = m.position();
            let s = m.size();
            cx >= p.x && cx < p.x + s.width as i32 && cy >= p.y && cy < p.y + s.height as i32
        })
        .or_else(|| monitors.first())
    {
        if exact_dpi_scale.is_none() {
            scale = m.scale_factor().max(1.0);
        }
        let p = m.position();
        let s = m.size();
        let tb = (48.0 * scale).round() as i32;
        work_rect = (p.x, p.y, p.x + s.width as i32, p.y + s.height as i32 - tb);
        got_rect = true;
    }

    let pw = (logical_w * scale).round().max(240.0) as i32;
    let ph = (logical_h * scale).round().max(180.0) as i32;

    if !got_rect {
        let fallback_pos = tauri::Position::Physical(tauri::PhysicalPosition {
            x: cx - pw / 2,
            y: (cy - ph - 16).max(12),
        });
        let _ = win.set_position(fallback_pos);
        let _ = win.set_size(tauri::Size::Physical(tauri::PhysicalSize {
            width: pw as u32,
            height: ph as u32,
        }));
        let _ = win.set_position(fallback_pos);
        return;
    }

    let (wl, wt, wr, wb) = work_rect;
    let gap = (8.0 * scale).round() as i32;
    let min_x = wl + gap;
    let max_x = (wr - pw - gap).max(min_x);
    let min_y = wt + gap;
    let max_y = (wb - ph - gap).max(min_y);

    let (mut px, mut py) = if let Some((fl, ft, fr, fb)) = avoid_flyout {
        // 点击在 Win11/10 `^` 托盘折叠溢出的悬浮网格内：整块避让整个溢出面板矩形 (fl, ft, fr, fb)
        let above_y = ft - ph - gap;
        let below_y = fb + gap;
        let left_x = fl - pw - gap;
        let right_x = fr + gap;

        if above_y >= min_y {
            ((cx - pw / 2).clamp(min_x, max_x), above_y)
        } else if below_y <= max_y {
            ((cx - pw / 2).clamp(min_x, max_x), below_y)
        } else if left_x >= min_x {
            (left_x, (fb - ph).clamp(min_y, max_y))
        } else if right_x <= max_x {
            (right_x, (fb - ph).clamp(min_y, max_y))
        } else {
            ((cx - pw / 2).clamp(min_x, max_x), min_y)
        }
    } else if cy >= wb {
        // 点击在底部任务栏固定托盘区
        ((cx - pw / 2).clamp(min_x, max_x), wb - ph - gap)
    } else if cy <= wt {
        // 点击在顶部任务栏固定托盘区
        ((cx - pw / 2).clamp(min_x, max_x), wt + gap)
    } else if cx >= wr {
        // 点击在右侧垂直任务栏
        (wr - pw - gap, (cy - ph / 2).clamp(min_y, max_y))
    } else if cx <= wl {
        // 点击在左侧垂直任务栏
        (wl + gap, (cy - ph / 2).clamp(min_y, max_y))
    } else {
        // 未检测到溢出窗口句柄时的安全裕量兜底（预留至少 56dp 顶部图标格边距）
        let safe_margin = (56.0 * scale).round() as i32;
        let above_y = cy - ph - safe_margin;
        let y = if above_y >= min_y {
            above_y
        } else {
            cy + safe_margin
        };
        ((cx - pw / 2).clamp(min_x, max_x), y)
    };

    px = px.clamp(min_x, max_x);
    py = py.clamp(min_y, max_y);

    // 若极端低分辨率屏幕下钳制后仍与溢出面板有交集，自动侧移到溢出面板左侧或右侧，100% 保证零重叠
    if let Some((fl, ft, fr, fb)) = avoid_flyout {
        let overlaps = px < fr && (px + pw) > fl && py < fb && (py + ph) > ft;
        if overlaps {
            if fl - pw - gap >= min_x {
                px = fl - pw - gap;
            } else if fr + gap <= max_x {
                px = fr + gap;
            }
        }
    }

    let target_pos = tauri::Position::Physical(tauri::PhysicalPosition { x: px, y: py });
    // 1. 先定位进入目标显示器 DPI 上下文
    let _ = win.set_position(target_pos);
    // 2. 再按目标显示器精确物理像素设置尺寸
    let _ = win.set_size(tauri::Size::Physical(tauri::PhysicalSize {
        width: pw as u32,
        height: ph as u32,
    }));
    // 3. 再复核一次坐标消除跨屏 WM_DPICHANGED 偏移
    let _ = win.set_position(target_pos);
}

/// 在异步工作线程中安全创建（或复用）预热的自定义托盘悬浮窗，绝不在同步 Win32 主线程回调内阻塞构建 WebView2
#[cfg_attr(not(windows), allow(dead_code))]
fn ensure_tray_popup_window_blocking_safe(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    if let Some(existing) = app.get_webview_window("tray_menu") {
        return Some(existing);
    }
    let st = app.state::<AppState>();
    if st
        .tray_popup_creating
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return app.get_webview_window("tray_menu");
    }

    let ui = st.db.load_ui_preferences();
    let theme_id = if ui.theme_id.trim().is_empty() {
        if ui.dark_theme {
            "obsidian".to_string()
        } else {
            "snow".to_string()
        }
    } else {
        ui.theme_id
    };
    let init_h = st.tray_popup_logical_height.load(Ordering::SeqCst).max(200) as f64;
    let init_locale = resolve_rust_locale(&ui.language);
    let init_w = resolve_tray_popup_logical_width(ui.font_size, init_locale);

    // 关键：必须设置 `.decorations(false).shadow(false)`，关闭 tao 针对可缩放无边框窗口的 8px 非客户区内缩，
    // 让 WebView2 100% 铺满整个 HWND 客户区（彻底消除顶部左右两侧的经典 Win32 图标与红叉残留），
    // 再由 apply_win11_tray_popup_style 通过 DWM 硬件属性赋予原生 8px 圆角与系统级悬浮阴影。
    let built = WebviewWindowBuilder::new(
        app,
        "tray_menu",
        WebviewUrl::App("index.html?view=tray".into()),
    )
    .title("MailDesk Tray")
    .inner_size(init_w, init_h)
    .visible(false)
    .focused(false)
    .decorations(false)
    .resizable(false)
    .maximizable(false)
    .minimizable(false)
    .skip_taskbar(true)
    .always_on_top(true)
    .shadow(false)
    .background_color(theme_native_bg_color(&theme_id))
    .build()
    .ok();

    if let Some(ref win) = built {
        apply_win11_tray_popup_style(win, is_dark_theme_id(&theme_id));
    }
    st.tray_popup_creating.store(false, Ordering::SeqCst);
    built
}

#[cfg_attr(not(windows), allow(dead_code))]
fn present_tray_popup_at_anchor(
    app: &AppHandle,
    win: &tauri::WebviewWindow,
    anchor: (i32, i32),
    avoid_flyout: Option<(i32, i32, i32, i32)>,
) {
    let st = app.state::<AppState>();
    if let Ok(mut g) = st.tray_popup_last_anchor.lock() {
        *g = Some((anchor, avoid_flyout));
    }
    let open_seq = st.tray_popup_open_seq.fetch_add(1, Ordering::SeqCst) + 1;
    st.tray_popup_shown_at_ms
        .store(now_epoch_ms(), Ordering::SeqCst);

    let payload = build_tray_menu_state_payload(app);
    let is_dark = is_dark_theme_id(&payload.theme_id);
    apply_win11_tray_popup_style(win, is_dark);
    let _ = win.set_background_color(Some(theme_native_bg_color(&payload.theme_id)));
    let logical_w = resolve_tray_popup_logical_width(payload.font_size, &payload.language);
    let logical_h = st
        .tray_popup_logical_height
        .load(Ordering::SeqCst)
        .clamp(190, 640) as f64;
    position_tray_popup_window(
        win,
        anchor,
        avoid_flyout,
        logical_w,
        logical_h,
    );
    let _ = app.emit("tray-state-updated", payload);
    show_and_focus_tray_popup(win, is_dark);

    // 焦点保护期结束后二次复核：校验 open_seq 防止快速连点右键把新弹出的浮窗误隐藏；
    // 若 Win32 Foreground Lock 阻止抢焦点但鼠标仍悬停在托盘弹窗矩形内，再次尝试聚焦并保持菜单显示，直到鼠标移出且仍未获焦时才收起
    let ah = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(210)).await;
        for tick in 0..60 {
            if ah
                .state::<AppState>()
                .tray_popup_open_seq
                .load(Ordering::SeqCst)
                != open_seq
            {
                return;
            }
            let Some(tw) = ah.get_webview_window("tray_menu") else {
                return;
            };
            if !tw.is_visible().unwrap_or(false) || tw.is_focused().unwrap_or(false) {
                return;
            }
            if tick == 0 {
                let _ = tw.set_focus();
                #[cfg(windows)]
                if let Ok(hwnd) = tw.hwnd() {
                    unsafe {
                        let _ = windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(
                            hwnd.0 as _,
                        );
                    }
                }
                tokio::time::sleep(Duration::from_millis(35)).await;
                if tw.is_focused().unwrap_or(false) {
                    return;
                }
            }
            if win_native::is_cursor_inside_tray_popup(&tw, 28) {
                let _ = tw.set_focus();
                tokio::time::sleep(Duration::from_millis(240)).await;
                continue;
            }
            let _ = tw.hide();
            return;
        }
    });
}

#[cfg_attr(not(windows), allow(dead_code))]
fn show_custom_tray_popup(app: &AppHandle, click_pos: Option<(i32, i32)>) {
    let anchor = current_cursor_physical_pos()
        .or(click_pos)
        .unwrap_or((1200, 760));
    // 在我们自己的托盘浮窗弹出/抢焦点之前，立即捕获当前点击位置所属的 Win11 `^` 托盘溢出面板矩形
    let avoid_flyout = tray_overflow_flyout_rect_for_point(anchor.0, anchor.1);
    if let Some(win) = app.get_webview_window("tray_menu") {
        present_tray_popup_at_anchor(app, &win, anchor, avoid_flyout);
        return;
    }
    let ah = app.clone();
    tauri::async_runtime::spawn(async move {
        // 若后台静默预热正在构建 WebView2 窗口，轮询等待预热完成再弹出
        for _ in 0..60 {
            if !ah
                .state::<AppState>()
                .tray_popup_creating
                .load(Ordering::SeqCst)
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let built = if let Some(ready) = ah.get_webview_window("tray_menu") {
            Some(ready)
        } else {
            tokio::task::spawn_blocking({
                let ah_c = ah.clone();
                move || ensure_tray_popup_window_blocking_safe(&ah_c)
            })
            .await
            .ok()
            .flatten()
        };
        if let Some(win) = built {
            tokio::time::sleep(Duration::from_millis(45)).await;
            // 冷启动预热等待期间用户鼠标可能已移动，重新采样最新鼠标与溢出面板锚点坐标
            let fresh_anchor = current_cursor_physical_pos()
                .or(click_pos)
                .unwrap_or(anchor);
            let fresh_flyout =
                tray_overflow_flyout_rect_for_point(fresh_anchor.0, fresh_anchor.1)
                    .or(avoid_flyout);
            present_tray_popup_at_anchor(&ah, &win, fresh_anchor, fresh_flyout);
        }
    });
}

#[tauri::command]
fn get_tray_menu_state_cmd(app: AppHandle) -> Result<TrayMenuStatePayload, String> {
    Ok(build_tray_menu_state_payload(&app))
}

#[tauri::command]
fn sync_tray_menu_height_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    logical_height: f64,
) {
    if !logical_height.is_finite() {
        return;
    }
    let clamped = logical_height.round().clamp(190.0, 640.0) as u64;
    let prev = state.tray_popup_logical_height.load(Ordering::SeqCst);
    if (clamped as i64 - prev as i64).abs() < 2 {
        return;
    }
    state
        .tray_popup_logical_height
        .store(clamped, Ordering::SeqCst);
    if let Some(win) = app.get_webview_window("tray_menu") {
        if win.is_visible().unwrap_or(false) {
            let (anchor, avoid_flyout) = state
                .tray_popup_last_anchor
                .lock()
                .ok()
                .and_then(|g| *g)
                .unwrap_or_else(|| {
                    let pos = current_cursor_physical_pos().unwrap_or((1200, 760));
                    (pos, tray_overflow_flyout_rect_for_point(pos.0, pos.1))
                });
            let ui = state.db.load_ui_preferences();
            let eff_locale = resolve_rust_locale(&ui.language);
            let logical_w = resolve_tray_popup_logical_width(ui.font_size, eff_locale);
            position_tray_popup_window(
                &win,
                anchor,
                avoid_flyout,
                logical_w,
                clamped as f64,
            );
        }
    }
}

#[tauri::command]
fn tray_menu_action_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    action: String,
) -> Result<TrayMenuStatePayload, String> {
    let hide_tray = || {
        if let Some(tw) = app.get_webview_window("tray_menu") {
            let _ = tw.hide();
        }
    };
    let is_locked = state.is_effectively_locked();

    match action.as_str() {
        "copy_code" => {
            if is_locked {
                hide_tray();
                wake_and_reveal_main_window(&app);
                return Err("应用处于隐私锁屏状态，请先输入 PIN 码解锁".to_string());
            }
            copy_latest_code_and_notify(&app, false);
        }
        "fetch_all" => {
            let ah = app.clone();
            if state
                .fetch_running
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                state.fetch_cancel.store(false, Ordering::SeqCst);
                let hme_active = plugins::is_icloud_hme_plugin_active(&state.db, &state.paths);
                let cf_active = plugins::is_cf_temp_mail_plugin_active(&state.db, &state.paths);
                let targets: Vec<EmailAccount> = state
                    .db
                    .list_accounts()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|a| is_account_visible_with_plugins(a, hme_active, cf_active))
                    .collect();
                if targets.is_empty() {
                    state.fetch_running.store(false, Ordering::SeqCst);
                } else {
                    let _ = ah.emit("fetch-started-from-tray", targets.len());
                    refresh_tray_dynamic_labels(&ah);
                    let line = state
                        .logger
                        .info(format!("托盘控制中心：开始后台收取 {} 个账号", targets.len()));
                    let _ = ah.emit("log-line", line);
                    let db = state.db.clone();
                    let paths = state.paths.clone();
                    let logger = state.logger.clone();
                    let rr = state.route_resolver.clone();
                    let running = state.fetch_running.clone();
                    let cancel = state.fetch_cancel.clone();
                    let active = state.active_fetching_ids.clone();
                    let locked = state.app_locked.clone();
                    tauri::async_runtime::spawn(async move {
                        run_batch_fetch_job(
                            ah, db, paths, logger, rr, running, cancel, active, locked, targets, 5,
                        )
                        .await;
                    });
                }
            }
        }
        "stop_fetch" => {
            if state.fetch_running.load(Ordering::SeqCst) {
                state.fetch_cancel.store(true, Ordering::SeqCst);
                state.emit_log(
                    &app,
                    "WARN",
                    "收到托盘停止指令，正在等待当前活跃连接安全结束…",
                );
            }
        }
        "toggle_proxy" => {
            state.ensure_unlocked()?;
            let mut ent = state.db.load_enterprise_settings();
            ent.proxy_fetch_enabled = !ent.proxy_fetch_enabled;
            state.db.save_enterprise_settings(&ent)?;
            sync_idle_watchers(&app);
            let _ = app.emit(
                "enterprise-settings-updated",
                sanitize_enterprise_for_frontend(ent),
            );
            refresh_tray_dynamic_labels(&app);
        }
        "lock_app" => {
            let ent = state.db.load_enterprise_settings();
            if !ent.app_lock_pin_hash.trim().is_empty() {
                state.app_locked.store(true, Ordering::SeqCst);
                oauth::clear_all_cached_oauth_tokens();
                outlook_helper::close_all_auxiliary_webviews(&app);
                hide_tray();
                let _ = app.emit("app-lock-state-changed", true);
                refresh_tray_dynamic_labels(&app);
            }
        }
        "open_settings" => {
            hide_tray();
            wake_and_reveal_main_window(&app);
            let _ = app.emit("tray-open-settings", ());
        }
        "show_main" => {
            hide_tray();
            wake_and_reveal_main_window(&app);
        }
        "hide" => {
            hide_tray();
        }
        "quit" => {
            hide_tray();
            try_apply_staged_update_on_exit(&state);
            prepare_full_app_shutdown(&app, &state);
            app.exit(0);
        }
        _ => {}
    }

    Ok(build_tray_menu_state_payload(&app))
}

/// 更新 Windows 底部任务栏图标上的原生绿色进度条 (ITaskbarList3)
fn update_taskbar_fetch_progress(app: &AppHandle, completed: usize, total: usize, finished: bool) {
    if let Some(win) = app.get_webview_window("main") {
        if finished || total == 0 {
            let _ = win.set_progress_bar(ProgressBarState {
                status: Some(ProgressBarStatus::None),
                progress: None,
            });
        } else {
            let pct = ((completed.saturating_mul(100)) / total.max(1)).clamp(2, 100) as u64;
            let _ = win.set_progress_bar(ProgressBarState {
                status: Some(ProgressBarStatus::Normal),
                progress: Some(pct),
            });
        }
    }
}

/// 隐藏主窗口至系统托盘，并在驻留后台 25 秒后自动压缩主进程与 WebView2 渲染子进程内存
fn hide_main_window_with_memory_saver(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
    let _ = app.emit("window-visibility-changed", false);
    let saver_enabled = app
        .state::<AppState>()
        .db
        .load_enterprise_settings()
        .tray_memory_saver;
    if saver_enabled {
        let ah = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(25)).await;
            let still_hidden = ah
                .get_webview_window("main")
                .and_then(|w| w.is_visible().ok())
                .map(|vis| !vis)
                .unwrap_or(false);
            if still_hidden {
                let _ = tokio::task::spawn_blocking(trim_app_and_webview_working_set).await;
            }
        });
    }
}

/// 一键复制最近到达的一条验证码并弹出系统通知与前端轻提示（供全局快捷键 Ctrl+Alt+C 与托盘菜单复用）
fn copy_latest_code_and_notify(app: &AppHandle, system_notify: bool) {
    let st = app.state::<AppState>();
    if st.app_locked.load(Ordering::SeqCst) {
        wake_and_reveal_main_window(app);
        if system_notify {
            let _ = app
                .notification()
                .builder()
                .title("MailDesk · 隐私屏幕已锁定")
                .body("请先输入 PIN 码解锁工作台后再复制验证码")
                .show();
        }
        return;
    }
    let hme_active = plugins::is_icloud_hme_plugin_active(&st.db, &st.paths);
    let cf_active = plugins::is_cf_temp_mail_plugin_active(&st.db, &st.paths);
    match st
        .db
        .latest_verification_code_with_plugins(hme_active, cf_active)
    {
        Some((code, email, subject)) => {
            let burn_secs = st.db.load_enterprise_settings().clipboard_burn_seconds;
            if copy_text_with_optional_burn(&code, burn_secs).is_ok() {
                refresh_tray_dynamic_labels(app);
                let _ = app.emit(
                    "hotkey-code-copied",
                    HotkeyCopiedEvent {
                        code: code.clone(),
                        email: email.clone(),
                        subject: subject.clone(),
                    },
                );
                if system_notify {
                    let _ = app
                        .notification()
                        .builder()
                        .title(format!("已复制验证码：{code}"))
                        .body(format!("来自 {email} · {subject}"))
                        .show();
                }
            }
        }
        None => {
            if system_notify {
                let _ = app
                    .notification()
                    .builder()
                    .title("MailDesk · 暂无可复制的验证码")
                    .body("本地收件库中尚未提取到验证码记录")
                    .show();
            }
        }
    }
}

/// 解析本地任意 `.eml` 文件并封装为可直接送入前端沙箱阅读器的 MailMessageDetail
pub(crate) fn parse_eml_path_to_detail(
    eml_path: &Path,
    ent: &EnterpriseSettings,
) -> Result<MailMessageDetail, String> {
    if !eml_path.is_file() {
        return Err(format!("指定的 .eml 文件不存在: {}", eml_path.display()));
    }
    let raw = fs::read(eml_path).map_err(|e| format!("读取 .eml 文件失败: {e}"))?;
    let parsed = parse_raw_email(
        &raw,
        "本地 EML",
        &ent.extract_keywords,
        &ent.extract_pattern,
        false,
    )?;

    let mut inline_images: HashMap<String, (String, Vec<u8>)> = HashMap::new();
    let mut visible_attachments: Vec<MailAttachment> = Vec::new();
    for att in parsed.attachments {
        if !att.content_id.is_empty() {
            if let Some(ref bytes) = att.content {
                inline_images.insert(
                    att.content_id
                        .trim()
                        .trim_matches(&['<', '>'][..])
                        .to_lowercase(),
                    (att.content_type.clone(), bytes.clone()),
                );
            }
        }
        if att.disposition == "attachment" || att.content_id.is_empty() {
            let mut meta = att.clone();
            meta.content = None;
            visible_attachments.push(meta);
        }
    }

    let source_html = if !parsed.web_html_body.trim().is_empty() {
        &parsed.web_html_body
    } else {
        &parsed.html_body
    };
    let uses_html = !source_html.trim().is_empty();
    let remote_urls = if uses_html {
        web_remote_image_urls(source_html)
    } else {
        Vec::new()
    };
    let empty_remote: HashMap<String, (String, Vec<u8>)> = HashMap::new();
    let sanitized_web_html = if uses_html {
        prepare_email_web_document_pre_repaired(source_html, &inline_images, &empty_remote)
    } else {
        String::new()
    };
    let sender_display = format_sender_display(&parsed.sender_name, &parsed.sender);
    let file_label = eml_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("local.eml")
        .to_string();

    Ok(MailMessageDetail {
        summary: MailMessageSummary {
            message_id: -1,
            account_id: 0,
            account_email: file_label,
            provider_message_id: parsed.provider_message_id,
            transport_id: String::new(),
            folder: "本地 EML".to_string(),
            subject: if parsed.subject.trim().is_empty() {
                "（无主题）".to_string()
            } else {
                parsed.subject
            },
            sender: parsed.sender,
            sender_name: parsed.sender_name,
            sender_display,
            recipients: parsed.recipients,
            catch_all_recipient: parsed.catch_all_recipient,
            received_at: parsed.received_at,
            matched_values: parsed.matched_values,
            action_links: parsed.action_links,
            has_html: uses_html,
            attachment_count: visible_attachments.len(),
            eml_path: eml_path.to_string_lossy().into_owned(),
            created_at: chrono::Utc::now().to_rfc3339(),
            is_read: true,
            is_starred: false,
            note: String::new(),
        },
        text_body: parsed.text_body,
        sanitized_web_html,
        uses_html,
        remote_image_urls: remote_urls,
        attachments: visible_attachments,
    })
}

// ======================== 核心收件执行引擎 ========================

/// 判断 Outlook OAuth2 错误是否属于“Graph 与 IMAP/SMTP 权限范围不匹配”，应触发双栈自动切换而非直接判死
pub(crate) fn is_outlook_oauth_protocol_mismatch(err: &str) -> bool {
    // 若 Refresh Token 本身已硬性过期或用户改密吊销，则无需跨协议重试
    if err.contains("AADSTS70000")
        || err.contains("AADSTS70008")
        || err.contains("AADSTS50173")
        || err.contains("AADSTS50076")
    {
        return false;
    }
    let low = err.to_ascii_lowercase();
    err.contains("IMAP_ONLY_TOKEN")
        || low.contains("graph http 401")
        || low.contains("graph http 403")
        || low.contains("invalidauthenticationtoken")
        || low.contains("compacttoken")
        || low.contains("80049217")
        || low.contains("accessdenied")
        || low.contains("xoauth2")
        || low.contains("invalid_scope")
        || low.contains("unauthorized_client")
        || err.contains("AADSTS65001")
        || err.contains("AADSTS70011")
        || low.contains("连接检查失败 (http 401")
        || low.contains("连接检查失败 (http 403")
}

/// 统一执行账号连通性测活（完整覆盖 Outlook Graph ⇄ IMAP OAuth2 双栈自愈以及 office365 / imap-mail 双主机回退）
pub(crate) async fn probe_account_connection_with_self_heal(
    db: &Database,
    account: &EmailAccount,
    proxy: Option<&ProxyConfig>,
) -> Result<String, String> {
    if icloud_hme::is_icloud_hme_alias_account(account) {
        return icloud_hme::probe_hme_alias_alive(db, account, proxy).await;
    }
    if cf_temp_mail::is_cf_temp_mail_account(account) {
        return cf_temp_mail::probe_cf_temp_mail_alive(db, account, proxy).await;
    }
    let aid = account.account_id.unwrap_or(0);
    let allow_persist_heal = aid > 0 && !oauth::is_explicit_oauth_cred_mode();
    match account.protocol {
        ProtocolType::Graph => match test_graph_connection(account, proxy).await {
            Ok(msg) => Ok(msg),
            Err(graph_err)
                if account.is_microsoft_oauth()
                    && is_outlook_oauth_protocol_mismatch(&graph_err) =>
            {
                let imap_primary = account.with_outlook_imap_defaults(None);
                match test_imap_connection(&imap_primary, proxy).await {
                    Ok(ok_msg) => {
                        if allow_persist_heal {
                            let _ = db.heal_account_transport(aid, &imap_primary);
                        }
                        Ok(format!("{ok_msg}（已自动自愈 IMAP OAuth2 通道）"))
                    }
                    Err(_first_err) => {
                        let imap_alt =
                            account.with_outlook_imap_defaults(Some("imap-mail.outlook.com"));
                        match test_imap_connection(&imap_alt, proxy).await {
                            Ok(ok_msg) => {
                                if allow_persist_heal {
                                    let _ = db.heal_account_transport(aid, &imap_alt);
                                }
                                Ok(format!(
                                    "{ok_msg}（已自动自愈 IMAP imap-mail.outlook.com 通道）"
                                ))
                            }
                            Err(second_err) => Err(format!(
                                "Graph 与 IMAP OAuth2 双通道均鉴权失败: {second_err}"
                            )),
                        }
                    }
                }
            }
            Err(e) => Err(e),
        },
        ProtocolType::Imap => match test_imap_connection(account, proxy).await {
            Ok(msg) => Ok(msg),
            Err(imap_err) if account.is_microsoft_oauth() => {
                // 1. 若属于 Graph 令牌误配为 IMAP，优先尝试切换 Graph 通道
                if is_outlook_oauth_protocol_mismatch(&imap_err) {
                    let graph_acc = account.with_outlook_graph_defaults();
                    if let Ok(ok_msg) = test_graph_connection(&graph_acc, proxy).await {
                        if allow_persist_heal {
                            let _ = db.heal_account_transport(aid, &graph_acc);
                        }
                        return Ok(format!("{ok_msg}（已自动自愈 Microsoft Graph 通道）"));
                    }
                }
                // 2. 若不是硬化吊销错误，且当前非个人版备用端点 imap-mail.outlook.com，自动尝试备用端点
                if !crate::oauth::is_hard_expired_grant(&imap_err)
                    && !account.host.eq_ignore_ascii_case("imap-mail.outlook.com")
                {
                    let imap_alt =
                        account.with_outlook_imap_defaults(Some("imap-mail.outlook.com"));
                    if let Ok(ok_msg) = test_imap_connection(&imap_alt, proxy).await {
                        if allow_persist_heal {
                            let _ = db.heal_account_transport(aid, &imap_alt);
                        }
                        return Ok(format!(
                            "{ok_msg}（已自动切换 imap-mail.outlook.com 通道）"
                        ));
                    }
                }
                Err(imap_err)
            }
            Err(e) => Err(e),
        },
        ProtocolType::Pop3 => test_pop3_connection(account, proxy).await,
    }
}

fn global_account_fetch_locks() -> &'static Arc<Mutex<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>> {
    static LOCKS: std::sync::OnceLock<Arc<Mutex<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>>> =
        std::sync::OnceLock::new();
    LOCKS.get_or_init(|| Arc::new(Mutex::new(HashMap::new())))
}

fn acquire_account_fetch_mutex_from_pool(
    map_mutex: &Mutex<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>,
    account_id: i64,
) -> Arc<tokio::sync::Mutex<()>> {
    let mut guard = map_mutex.lock().unwrap_or_else(|e| e.into_inner());
    if guard.len() > 4096 {
        guard.retain(|_, v| Arc::strong_count(v) > 1);
    }
    guard
        .entry(account_id)
        .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
        .clone()
}

fn per_account_fetch_mutex(account_id: i64) -> Arc<tokio::sync::Mutex<()>> {
    acquire_account_fetch_mutex_from_pool(global_account_fetch_locks(), account_id)
}

/// 当刷新 iCloud HME 虚拟别名时，若本地库内已存在绑定的真实转发接收邮箱（如 QQ / Gmail / 主 iCloud IMAP）且距上次联动拉取已超 15 秒，
/// 自动联动拉取一次该真实接收邮箱，使跨号转发的验证码一键刷出。
pub(crate) async fn maybe_sync_bound_hme_forwarding_account(
    db: &Database,
    paths: &AppPaths,
    logger: &AppLogger,
    route_resolver: &RouteResolver,
    throttle: &ComplianceThrottle,
    alias_acc: &EmailAccount,
    request: &FetchRequest,
) -> usize {
    if !icloud_hme::is_icloud_hme_alias_account(alias_acc) {
        return 0;
    }
    let Some(fwd_acc) = icloud_hme::resolve_bound_forwarding_account(db, alias_acc) else {
        return 0;
    };
    if icloud_hme::is_icloud_hme_alias_account(&fwd_acc) {
        return 0;
    }
    let Some(fwd_aid) = fwd_acc.account_id.filter(|&id| id > 0) else {
        return 0;
    };
    if !icloud_hme::global_runtime().try_claim_forwarding_sync(fwd_aid) {
        return 0;
    }
    let fwd_summary = Box::pin(execute_single_account_fetch(
        db,
        paths,
        logger,
        route_resolver,
        throttle,
        fwd_acc,
        request,
    ))
    .await;
    fwd_summary.inserted_count
}

pub(crate) async fn execute_single_account_fetch(
    db: &Database,
    paths: &AppPaths,
    logger: &AppLogger,
    route_resolver: &RouteResolver,
    throttle: &ComplianceThrottle,
    account: EmailAccount,
    request: &FetchRequest,
) -> AccountFetchSummary {
    let account_id = account.account_id.unwrap_or(0);
    let _account_guard = if account_id > 0 {
        Some(per_account_fetch_mutex(account_id).lock_owned().await)
    } else {
        None
    };
    execute_single_account_fetch_unlocked(
        db,
        paths,
        logger,
        route_resolver,
        throttle,
        account,
        request,
    )
    .await
}

async fn execute_single_account_fetch_unlocked(
    db: &Database,
    paths: &AppPaths,
    logger: &AppLogger,
    route_resolver: &RouteResolver,
    throttle: &ComplianceThrottle,
    account: EmailAccount,
    request: &FetchRequest,
) -> AccountFetchSummary {
    let account_id = account.account_id.unwrap_or(0);
    if account_id > 0 && db.get_account(account_id).ok().flatten().is_none() {
        return AccountFetchSummary {
            account_id,
            email: account.email,
            status: AccountStatus::Cancelled,
            status_label: AccountStatus::Cancelled.label().to_string(),
            detail: "账号已被移除，跳过拉取".to_string(),
            fetched_count: 0,
            inserted_count: 0,
        };
    }
    let _ = db.update_account_status(account_id, AccountStatus::Connecting, "正在连接服务器…");

    let route = match route_resolver.resolve(db, &account) {
        Ok(r) => r,
        Err(e) => {
            let _ = db.update_account_status(account_id, AccountStatus::NetworkError, &e);
            db.record_audit("fetch", "proxy_unavailable", &e, Some(account_id));
            logger.warn(format!("账号 {} 代理不可用: {e}", account.email));
            return AccountFetchSummary {
                account_id,
                email: account.email,
                status: AccountStatus::NetworkError,
                status_label: AccountStatus::NetworkError.label().to_string(),
                detail: e,
                fetched_count: 0,
                inserted_count: 0,
            };
        }
    };

    if cf_temp_mail::is_cf_temp_mail_account(&account) {
        if !plugins::is_cf_temp_mail_plugin_active(db, paths) {
            return AccountFetchSummary {
                account_id,
                email: account.email,
                status: AccountStatus::Cancelled,
                status_label: AccountStatus::Cancelled.label().to_string(),
                detail: "Cloudflare 域名临时邮箱套件插件已停用，已跳过收信".to_string(),
                fetched_count: 0,
                inserted_count: 0,
            };
        }
        let cf_res = {
            let _permit = throttle.acquire(&route.identity).await;
            cf_temp_mail::sync_cf_temp_mail_for_account(
                db,
                paths,
                logger,
                &account,
                route.proxy.as_ref(),
            )
            .await
        };
        return match cf_res {
            Ok((fetched_count, inserted_count, detail)) => {
                let _ = db.update_account_status(account_id, AccountStatus::Success, &detail);
                AccountFetchSummary {
                    account_id,
                    email: account.email,
                    status: AccountStatus::Success,
                    status_label: AccountStatus::Success.label().to_string(),
                    detail,
                    fetched_count,
                    inserted_count,
                }
            }
            Err(err) => {
                let st = if err.contains("HTTP 401") || err.contains("HTTP 403") {
                    AccountStatus::AuthFailed
                } else {
                    AccountStatus::NetworkError
                };
                let _ = db.update_account_status(account_id, st, &err);
                AccountFetchSummary {
                    account_id,
                    email: account.email,
                    status: st,
                    status_label: st.label().to_string(),
                    detail: err,
                    fetched_count: 0,
                    inserted_count: 0,
                }
            }
        };
    }

    if icloud_hme::is_icloud_hme_alias_account(&account) {
        if !plugins::is_icloud_hme_plugin_active(db, paths) {
            return AccountFetchSummary {
                account_id,
                email: account.email,
                status: AccountStatus::Cancelled,
                status_label: AccountStatus::Cancelled.label().to_string(),
                detail: "iCloud 隐藏邮件别名插件已停用，已跳过收信".to_string(),
                fetched_count: 0,
                inserted_count: 0,
            };
        }
        let mailws_res = {
            let _permit = throttle.acquire(&route.identity).await;
            let hme_rt = icloud_hme::global_runtime();
            icloud_hme::sync_icloud_hme_mailws_for_hme_account(
                db,
                paths,
                &hme_rt,
                logger,
                &account.client_id,
                Some(account_id),
                route.proxy.as_ref(),
                false,
            )
            .await
        };
        let fwd_inserted = maybe_sync_bound_hme_forwarding_account(
            db,
            paths,
            logger,
            route_resolver,
            throttle,
            &account,
            request,
        )
        .await;
        match mailws_res {
            Ok((fetched_count, inserted_count, detail)) => {
                let total_inserted = inserted_count + fwd_inserted;
                let merged_detail = if fwd_inserted > 0 && inserted_count == 0 {
                    format!("{detail}（联动转发邮箱新增 {fwd_inserted} 封）")
                } else {
                    detail
                };
                let _ = db.update_account_status(account_id, AccountStatus::Success, &merged_detail);
                return AccountFetchSummary {
                    account_id,
                    email: account.email,
                    status: AccountStatus::Success,
                    status_label: AccountStatus::Success.label().to_string(),
                    detail: merged_detail,
                    fetched_count: fetched_count + fwd_inserted,
                    inserted_count: total_inserted,
                };
            }
            Err(_err) if fwd_inserted > 0 => {
                let ok_det = format!("已从绑定转发收件箱联动同步 {fwd_inserted} 封新邮件");
                let _ = db.update_account_status(account_id, AccountStatus::Success, &ok_det);
                return AccountFetchSummary {
                    account_id,
                    email: account.email,
                    status: AccountStatus::Success,
                    status_label: AccountStatus::Success.label().to_string(),
                    detail: ok_det,
                    fetched_count: fwd_inserted,
                    inserted_count: fwd_inserted,
                };
            }
            Err(err) => {
                let st = if err.to_ascii_lowercase().contains("cookie")
                    || err.contains("过期")
                    || err.contains("续期")
                {
                    AccountStatus::AuthFailed
                } else {
                    AccountStatus::NetworkError
                };
                let _ = db.update_account_status(account_id, st, &err);
                return AccountFetchSummary {
                    account_id,
                    email: account.email,
                    status: st,
                    status_label: st.label().to_string(),
                    detail: err,
                    fetched_count: 0,
                    inserted_count: 0,
                };
            }
        }
    }

    let known_ids = db
        .known_transport_ids_for_fetch(account_id, request.headers_only)
        .unwrap_or_default();
    let mut effective_account = account.clone();
    let fetch_res = {
        let _permit = throttle.acquire(&route.identity).await;
        match account.protocol {
            ProtocolType::Graph => {
                match fetch_graph_account(&account, request, &known_ids, route.proxy.as_ref()).await
                {
                    Ok(msgs) => Ok(msgs),
                    Err(graph_err)
                        if account.is_microsoft_oauth()
                            && is_outlook_oauth_protocol_mismatch(&graph_err) =>
                    {
                        // 自动无缝切换到 Exchange Online IMAP XOAUTH2（支持主备双入口）
                        let imap_primary = account.with_outlook_imap_defaults(None);
                        match fetch_imap_account(
                            db,
                            &imap_primary,
                            request,
                            &known_ids,
                            route.proxy.as_ref(),
                        )
                        .await
                        {
                            Ok(msgs) => {
                                let _ = db.heal_account_transport(account_id, &imap_primary);
                                logger.info(format!(
                                    "{} 令牌属于 IMAP 授权范围，已自动切换并自愈为 IMAP OAuth2 通道",
                                    account.email
                                ));
                                effective_account = imap_primary;
                                Ok(msgs)
                            }
                            Err(_first_imap_err) => {
                                let imap_alt = account
                                    .with_outlook_imap_defaults(Some("imap-mail.outlook.com"));
                                match fetch_imap_account(
                                    db,
                                    &imap_alt,
                                    request,
                                    &known_ids,
                                    route.proxy.as_ref(),
                                )
                                .await
                                {
                                    Ok(msgs) => {
                                        let _ = db.heal_account_transport(account_id, &imap_alt);
                                        logger.info(format!(
                                            "{} 已自动切换并自愈为 IMAP OAuth2 (imap-mail.outlook.com) 通道",
                                            account.email
                                        ));
                                        effective_account = imap_alt;
                                        Ok(msgs)
                                    }
                                    Err(second_imap_err) => Err(format!(
                                        "Graph 与 IMAP OAuth2 双通道均鉴权失败: {second_imap_err}"
                                    )),
                                }
                            }
                        }
                    }
                    Err(e) => Err(e),
                }
            }
            ProtocolType::Pop3 => {
                fetch_pop3_account(&account, request, &known_ids, route.proxy.as_ref()).await
            }
            ProtocolType::Imap => {
                match fetch_imap_account(db, &account, request, &known_ids, route.proxy.as_ref())
                    .await
                {
                    Ok(msgs) => Ok(msgs),
                    Err(imap_err)
                        if account.is_microsoft_oauth()
                            && is_outlook_oauth_protocol_mismatch(&imap_err) =>
                    {
                        let graph_acc = account.with_outlook_graph_defaults();
                        match fetch_graph_account(
                            &graph_acc,
                            request,
                            &known_ids,
                            route.proxy.as_ref(),
                        )
                        .await
                        {
                            Ok(msgs) => {
                                let _ = db.heal_account_transport(account_id, &graph_acc);
                                logger.info(format!(
                                    "{} 令牌属于 Graph 授权范围，已自动切换并自愈为 Microsoft Graph 通道",
                                    account.email
                                ));
                                effective_account = graph_acc;
                                Ok(msgs)
                            }
                            Err(_) => Err(imap_err),
                        }
                    }
                    Err(e) => Err(e),
                }
            }
        }
    };
    let account = effective_account;

    match fetch_res {
        Ok(parsed_list) => {
            enum PersistFetchedOutcome {
                AccountRemoved,
                Saved {
                    fetched_count: usize,
                    newly_inserted: Vec<ParsedMailMessage>,
                },
            }

            let db_for_save = db.clone();
            let paths_for_save = paths.clone();
            let include_raw = request.include_raw;
            let persist_res = tokio::task::spawn_blocking(move || {
                let mut parsed_list = parsed_list;
                if account_id > 0
                    && db_for_save
                        .get_account(account_id)
                        .ok()
                        .flatten()
                        .is_none()
                {
                    return PersistFetchedOutcome::AccountRemoved;
                }
                if include_raw {
                    for msg in &mut parsed_list {
                        if !msg.raw_eml.is_empty() {
                            if let Ok(saved) = save_eml_atomic(
                                &paths_for_save.eml_dir,
                                account_id,
                                &msg.folder,
                                &msg.provider_message_id,
                                &msg.raw_eml,
                            ) {
                                msg.eml_path = saved;
                            }
                        }
                    }
                }

                let fetched_count = parsed_list.len();
                plugins::apply_enabled_extractor_plugins_to_messages(
                    &db_for_save,
                    &paths_for_save,
                    &mut parsed_list,
                );
                let newly_inserted = db_for_save
                    .save_messages_returning_new(account_id, &parsed_list)
                    .unwrap_or_default();
                PersistFetchedOutcome::Saved {
                    fetched_count,
                    newly_inserted,
                }
            })
            .await;

            let (fetched_count, newly_inserted) = match persist_res {
                Ok(PersistFetchedOutcome::AccountRemoved) => {
                    return AccountFetchSummary {
                        account_id,
                        email: account.email,
                        status: AccountStatus::Cancelled,
                        status_label: AccountStatus::Cancelled.label().to_string(),
                        detail: "账号已被移除".to_string(),
                        fetched_count: 0,
                        inserted_count: 0,
                    };
                }
                Ok(PersistFetchedOutcome::Saved {
                    fetched_count,
                    newly_inserted,
                }) => (fetched_count, newly_inserted),
                Err(e) => {
                    let det = format!("后台持久化新邮件异常: {e}");
                    let _ = db.update_account_status(account_id, AccountStatus::NetworkError, &det);
                    logger.warn(format!("{} {det}", account.email));
                    return AccountFetchSummary {
                        account_id,
                        email: account.email,
                        status: AccountStatus::NetworkError,
                        status_label: AccountStatus::NetworkError.label().to_string(),
                        detail: det,
                        fetched_count: 0,
                        inserted_count: 0,
                    };
                }
            };
            let inserted_count = newly_inserted.len();
            if !newly_inserted.is_empty() {
                run_automation_for_messages(db, &account, &newly_inserted, route.proxy.as_ref())
                    .await;
                plugins::run_enabled_automation_plugins_for_messages(
                    db,
                    paths,
                    logger,
                    &account,
                    &newly_inserted,
                    route.proxy.as_ref(),
                )
                .await;
            }
            let detail = if inserted_count > 0 {
                format!("新增 {inserted_count} 封邮件")
            } else {
                "收取完成（无新邮件）".to_string()
            };
            let _ = db.update_account_status(account_id, AccountStatus::Success, &detail);
            db.record_audit(
                "fetch",
                "success",
                &format!("{} fetched={fetched_count} inserted={inserted_count}", account.email),
                Some(account_id),
            );
            logger.info(format!("{} -> {detail}", account.email));
            AccountFetchSummary {
                account_id,
                email: account.email,
                status: AccountStatus::Success,
                status_label: AccountStatus::Success.label().to_string(),
                detail,
                fetched_count,
                inserted_count,
            }
        }
        Err(err) => {
            let (st, det) = classify_protocol_error(&err);
            let _ = db.update_account_status(account_id, st, &det);
            db.record_audit(
                "fetch",
                st.as_str(),
                &format!("{} error={det}", account.email),
                Some(account_id),
            );
            logger.warn(format!("{} 收件失败: {det}", account.email));
            AccountFetchSummary {
                account_id,
                email: account.email,
                status: st,
                status_label: st.label().to_string(),
                detail: det,
                fetched_count: 0,
                inserted_count: 0,
            }
        }
    }
}

pub(crate) fn build_fetch_request_from_settings(settings: &EnterpriseSettings) -> FetchRequest {
    FetchRequest {
        folders: if settings.folders.is_empty() {
            vec!["INBOX".to_string()]
        } else {
            settings.folders.clone()
        },
        max_messages: settings.max_messages,
        recent_days: settings.fetch_recent_days,
        headers_only: settings.fetch_headers_only,
        keywords: settings.extract_keywords.clone(),
        custom_pattern: settings.extract_pattern.clone(),
        include_raw: settings.save_eml,
        include_special_folders: settings.include_special,
        include_sent_folders: settings.include_sent,
        post_action: settings.post_action,
        action_target_folder: settings.action_target.clone(),
        confirmed_actions: settings.confirm_actions,
        rescue_junk_to_inbox: settings.rescue_junk_to_inbox,
    }
}

async fn maybe_auto_refresh_dynamic_proxy_pool(
    app: &AppHandle,
    db: &Database,
    logger: &AppLogger,
    route_resolver: &RouteResolver,
    settings: &EnterpriseSettings,
) {
    if !settings.proxy_fetch_enabled || settings.proxy_api_url.trim().is_empty() {
        return;
    }
    let _refresh_guard = route_resolver.lock_dynamic_refresh().await;
    let enabled_cnt = db
        .list_proxies()
        .map(|v| v.into_iter().filter(|p| p.enabled).count())
        .unwrap_or(0);
    if enabled_cnt > 0 && !route_resolver.is_pool_quota_exhausted(db) {
        return;
    }
    match fetch_proxies_from_remote_api(&settings.proxy_api_url, settings.proxy_type).await {
        Ok(list) if !list.is_empty() => {
            if settings.proxy_api_replace_pool {
                let _ = db.clear_unbound_pool_proxies();
            }
            let mut added = 0usize;
            for p in &list {
                if db.add_proxy(p).is_ok() {
                    added += 1;
                }
            }
            route_resolver.reset_ip_loads();
            let line = logger.info(format!(
                "动态代理 API 已自动提取并刷新 {added} 条短效代理节点"
            ));
            let _ = app.emit("log-line", line);
        }
        Ok(_) => {}
        Err(e) => {
            let line = logger.warn(format!("动态代理 API 自动提取失败：{e}"));
            let _ = app.emit("log-line", line);
        }
    }
}

async fn run_batch_fetch_job(
    app: AppHandle,
    db: Database,
    paths: AppPaths,
    logger: Arc<AppLogger>,
    route_resolver: Arc<RouteResolver>,
    fetch_running: Arc<AtomicBool>,
    fetch_cancel: Arc<AtomicBool>,
    active_ids: Arc<Mutex<HashSet<i64>>>,
    app_locked: Arc<AtomicBool>,
    accounts: Vec<EmailAccount>,
    concurrency: usize,
) {
    let total = accounts.len();
    if total == 0 {
        fetch_running.store(false, Ordering::SeqCst);
        let _ = app.emit("fetch-finished", serde_json::json!({ "total": 0, "newMessages": 0 }));
        return;
    }

    let _awake_guard = ExecutionAwakeGuard::acquire();
    let settings = db.load_enterprise_settings();
    maybe_auto_refresh_dynamic_proxy_pool(&app, &db, &logger, &route_resolver, &settings).await;
    let request = Arc::new(build_fetch_request_from_settings(&settings));
    let throttle = Arc::new(ComplianceThrottle::new(
        settings.ip_concurrency,
        settings.login_interval_min,
        settings.login_interval_max,
    ));
    let pool_sem = Arc::new(Semaphore::new(concurrency.clamp(1, 50)));
    let completed_counter = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let new_msg_counter = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    // 100ms 批量进度与新邮件流式推送管道：边收边出信，隐私锁屏期间自动清空 new_messages 防明文泄露
    let (prog_tx, mut prog_rx) =
        tokio::sync::mpsc::unbounded_channel::<(usize, AccountFetchSummary, Vec<MailMessageSummary>)>();
    let app_agg = app.clone();
    let locked_agg = app_locked.clone();
    let agg_handle = tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_millis(100));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut buffer: Vec<AccountFetchSummary> = Vec::with_capacity(32);
        let mut msg_buffer: Vec<MailMessageSummary> = Vec::with_capacity(32);
        let mut latest_done = 0usize;

        loop {
            tokio::select! {
                maybe_item = prog_rx.recv() => {
                    match maybe_item {
                        Some((done, summary, fresh_msgs)) => {
                            if done > latest_done {
                                latest_done = done;
                            }
                            buffer.push(summary);
                            if !fresh_msgs.is_empty() && !locked_agg.load(Ordering::SeqCst) {
                                msg_buffer.extend(fresh_msgs);
                            }
                        }
                        None => {
                            if !buffer.is_empty() || !msg_buffer.is_empty() {
                                let safe_new_messages = if locked_agg.load(Ordering::SeqCst) {
                                    msg_buffer.clear();
                                    Vec::new()
                                } else {
                                    std::mem::take(&mut msg_buffer)
                                };
                                let _ = app_agg.emit(
                                    "fetch-progress-batch",
                                    FetchProgressBatchEvent {
                                        completed: latest_done,
                                        total,
                                        summaries: std::mem::take(&mut buffer),
                                        new_messages: safe_new_messages,
                                    },
                                );
                            }
                            break;
                        }
                    }
                }
                _ = ticker.tick() => {
                    if !buffer.is_empty() || !msg_buffer.is_empty() {
                        update_taskbar_fetch_progress(&app_agg, latest_done, total, false);
                        let safe_new_messages = if locked_agg.load(Ordering::SeqCst) {
                            msg_buffer.clear();
                            Vec::new()
                        } else {
                            std::mem::take(&mut msg_buffer)
                        };
                        let _ = app_agg.emit(
                            "fetch-progress-batch",
                            FetchProgressBatchEvent {
                                completed: latest_done,
                                total,
                                summaries: std::mem::take(&mut buffer),
                                new_messages: safe_new_messages,
                            },
                        );
                    }
                }
            }
        }
    });

    let mut join_handles = Vec::with_capacity(total);
    for acc in accounts {
        let aid = acc.account_id.unwrap_or(0);
        if fetch_cancel.load(Ordering::SeqCst) {
            let _ = db.update_account_status(aid, AccountStatus::Cancelled, "任务已停止");
            let done = completed_counter.fetch_add(1, Ordering::SeqCst) + 1;
            let _ = prog_tx.send((
                done,
                AccountFetchSummary {
                    account_id: aid,
                    email: acc.email,
                    status: AccountStatus::Cancelled,
                    status_label: AccountStatus::Cancelled.label().to_string(),
                    detail: "任务已停止".to_string(),
                    fetched_count: 0,
                    inserted_count: 0,
                },
                Vec::new(),
            ));
            continue;
        }
        let Ok(worker_permit) = pool_sem.clone().acquire_owned().await else {
            break;
        };
        if fetch_cancel.load(Ordering::SeqCst) {
            drop(worker_permit);
            let _ = db.update_account_status(aid, AccountStatus::Cancelled, "任务已停止");
            let done = completed_counter.fetch_add(1, Ordering::SeqCst) + 1;
            let _ = prog_tx.send((
                done,
                AccountFetchSummary {
                    account_id: aid,
                    email: acc.email,
                    status: AccountStatus::Cancelled,
                    status_label: AccountStatus::Cancelled.label().to_string(),
                    detail: "任务已停止".to_string(),
                    fetched_count: 0,
                    inserted_count: 0,
                },
                Vec::new(),
            ));
            continue;
        }

        if let Ok(mut g) = active_ids.lock() {
            g.insert(aid);
        }

        let app_c = app.clone();
        let tx_c = prog_tx.clone();
        let db_c = db.clone();
        let paths_c = paths.clone();
        let log_c = logger.clone();
        let rr_c = route_resolver.clone();
        let thr_c = throttle.clone();
        let req_c = request.clone();
        let act_c = active_ids.clone();
        let comp_c = completed_counter.clone();
        let new_c = new_msg_counter.clone();

        join_handles.push(tokio::spawn(async move {
            if rr_c.should_trigger_mid_batch_pool_refresh(&db_c, &acc) {
                let latest_settings = db_c.load_enterprise_settings();
                maybe_auto_refresh_dynamic_proxy_pool(
                    &app_c,
                    &db_c,
                    &log_c,
                    &rr_c,
                    &latest_settings,
                )
                .await;
            }
            let summary = execute_single_account_fetch(
                &db_c, &paths_c, &log_c, &rr_c, &thr_c, acc, &req_c,
            )
            .await;
            drop(worker_permit);
            if let Ok(mut g) = act_c.lock() {
                g.remove(&aid);
            }
            let done = comp_c.fetch_add(1, Ordering::SeqCst) + 1;
            let fresh_msgs = if summary.inserted_count > 0 {
                new_c.fetch_add(summary.inserted_count, Ordering::SeqCst);
                if aid > 0 {
                    db_c.list_messages(Some(aid), summary.inserted_count.min(30))
                        .unwrap_or_default()
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            };
            let _ = tx_c.send((done, summary, fresh_msgs));
        }));
    }
    drop(prog_tx);

    for h in join_handles {
        let _ = h.await;
    }
    let _ = agg_handle.await;

    if let Ok(mut g) = active_ids.lock() {
        g.clear();
    }
    fetch_running.store(false, Ordering::SeqCst);
    fetch_cancel.store(false, Ordering::SeqCst);
    update_taskbar_fetch_progress(&app, total, total, true);
    refresh_tray_dynamic_labels(&app);

    let total_new = new_msg_counter.load(Ordering::SeqCst);
    let log_msg = format!("批量取件结束：共处理 {total} 个账号，新增 {total_new} 封邮件");
    let line = logger.info(&log_msg);
    let _ = app.emit("log-line", line);
    let _ = app.emit(
        "fetch-finished",
        serde_json::json!({ "total": total, "newMessages": total_new }),
    );
}

pub(crate) fn compute_idle_watcher_fingerprint(acc: &EmailAccount, ent: &EnterpriseSettings) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(acc.email.as_bytes());
    hasher.update(b"|");
    hasher.update(acc.protocol.as_str().as_bytes());
    hasher.update(b"|");
    hasher.update(acc.host.as_bytes());
    hasher.update(b":");
    hasher.update(acc.port.to_string().as_bytes());
    hasher.update(b"|");
    hasher.update(acc.security.as_str().as_bytes());
    hasher.update(b"|");
    hasher.update(acc.username.as_bytes());
    hasher.update(b"|");
    hasher.update(acc.secret.as_bytes());
    hasher.update(b"|");
    hasher.update(acc.client_id.as_bytes());
    hasher.update(b"|");
    let has_rt = !acc.refresh_token.trim().is_empty();
    let effective_has_oauth = acc.has_oauth || (has_rt && !acc.client_id.trim().is_empty());
    hasher.update(format!("{}|{}", effective_has_oauth, has_rt).as_bytes());
    hasher.update(b"|");
    hasher.update(
        format!(
            "{:?}|{}|{}|{}",
            acc.proxy_id,
            ent.proxy_fetch_enabled,
            ent.upstream_proxy_enabled,
            ent.upstream_proxy_url
        )
        .as_bytes(),
    );
    hex::encode(hasher.finalize())
}

/// 同步管理所有勾选了「秒级接码模式 (IMAP IDLE)」的后台实时推送长连接协程（支持代理/凭据变更即时重连与退出自清理）
pub(crate) fn sync_idle_watchers(app: &AppHandle) {
    refresh_tray_dynamic_labels(app);
    let st = app.state::<AppState>();
    let ent = st.db.load_enterprise_settings();
    let desired = st.db.list_realtime_idle_accounts().unwrap_or_default();
    let mut desired_map: HashMap<i64, (EmailAccount, String)> = HashMap::new();
    for acc in desired {
        if let Some(aid) = acc.account_id {
            if acc.realtime_idle
                && acc.protocol == ProtocolType::Imap
                && !icloud_hme::is_icloud_hme_alias_account(&acc)
                && !cf_temp_mail::is_cf_temp_mail_account(&acc)
            {
                let fp = compute_idle_watcher_fingerprint(&acc, &ent);
                desired_map.insert(aid, (acc, fp));
            }
        }
    }

    let mut map = match st.idle_watchers.lock() {
        Ok(g) => g,
        Err(_) => return,
    };

    // 1. 停止已被关闭/删除、已自行退出的死句柄、或代理/凭据指纹发生变化的旧监听协程
    map.retain(|aid, (old_fp, stop_tx)| {
        if stop_tx.is_closed() {
            return false;
        }
        match desired_map.get(aid) {
            Some((_, new_fp)) if new_fp == old_fp => true,
            _ => {
                let _ = stop_tx.send(true);
                false
            }
        }
    });

    // 2. 为新增或配置已更新的 IMAP 账号启动守护协程
    for (aid, (acc, fp)) in desired_map {
        if map.contains_key(&aid) {
            continue;
        }
        let (stop_tx, mut stop_rx) = tokio::sync::watch::channel(false);
        map.insert(aid, (fp.clone(), stop_tx));

        let app_c = app.clone();
        let db_c = st.db.clone();
        let paths_c = st.paths.clone();
        let log_c = st.logger.clone();
        let rr_c = st.route_resolver.clone();
        let watchers_c = st.idle_watchers.clone();
        let locked_c = st.app_locked.clone();
        let init_email = acc.email.clone();

        tauri::async_runtime::spawn(async move {
            let line = log_c.info(format!("已启动 IMAP IDLE 实时接码监听: {init_email}"));
            let _ = app_c.emit("log-line", line);
            let mut last_email_label = init_email;
            let mut idle_observed_cursor: Option<(u32, u32)> = None;

            loop {
                if *stop_rx.borrow() {
                    break;
                }
                let Some(fresh_acc) = db_c.get_account(aid).ok().flatten() else {
                    break;
                };
                last_email_label = fresh_acc.email.clone();
                if !fresh_acc.realtime_idle
                    || fresh_acc.protocol != ProtocolType::Imap
                    || icloud_hme::is_icloud_hme_alias_account(&fresh_acc)
                    || cf_temp_mail::is_cf_temp_mail_account(&fresh_acc)
                {
                    break;
                }
                let route = match rr_c.resolve(&db_c, &fresh_acc) {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = log_c.warn(format!("IDLE 监听 {last_email_label} 路由暂不可用: {e}"));
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_secs(20)) => {}
                            _ = stop_rx.changed() => {
                                if *stop_rx.borrow() {
                                    break;
                                }
                            }
                        }
                        continue;
                    }
                };

                let db_cursor = db_c
                    .get_folder_sync_state(aid, "INBOX")
                    .ok()
                    .filter(|&(uv, uid)| uv > 0 && uid > 0);
                let effective_cursor = match (db_cursor, idle_observed_cursor) {
                    (Some((db_uv, db_uid)), Some((obs_uv, obs_uid))) => {
                        if db_uv == obs_uv {
                            Some((db_uv, db_uid.max(obs_uid)))
                        } else {
                            // 数据库 UIDVALIDITY 已切换（如远端重建邮箱目录），以数据库最新游标为准
                            idle_observed_cursor = Some((db_uv, db_uid));
                            Some((db_uv, db_uid))
                        }
                    }
                    (Some(dbc), None) => Some(dbc),
                    (None, obs) => obs,
                };

                match wait_imap_idle_signal_with_cursor(
                    &fresh_acc,
                    route.proxy.as_ref(),
                    effective_cursor,
                    stop_rx.clone(),
                )
                .await
                {
                    Ok((sig, next_cursor)) => {
                        if let Some((uv, uid)) = next_cursor {
                            idle_observed_cursor = match idle_observed_cursor {
                                Some((prev_uv, prev_uid)) if prev_uv == uv => {
                                    Some((uv, prev_uid.max(uid)))
                                }
                                _ => Some((uv, uid)),
                            };
                        }
                        match sig {
                            ImapIdleSignal::Stopped => break,
                            ImapIdleSignal::Heartbeat => continue,
                            ImapIdleSignal::NewMail => {
                                let ent = db_c.load_enterprise_settings();
                                let mut req = build_fetch_request_from_settings(&ent);
                                req.folders = vec!["INBOX".to_string()];
                                req.max_messages = req.max_messages.clamp(5, 30);
                                let thr = ComplianceThrottle::new(1, 0, 0);

                                let summary = execute_single_account_fetch(
                                    &db_c, &paths_c, &log_c, &rr_c, &thr, fresh_acc, &req,
                                )
                                .await;

                                if summary.inserted_count > 0 {
                                    let is_locked = locked_c.load(Ordering::SeqCst);
                                    let latest = db_c
                                        .list_messages(Some(aid), summary.inserted_count.min(5))
                                        .unwrap_or_default();
                                    let first_msg = latest.first();
                                    let subject = if is_locked {
                                        String::new()
                                    } else {
                                        first_msg.map(|m| m.subject.clone()).unwrap_or_default()
                                    };
                                    let code = if is_locked {
                                        String::new()
                                    } else {
                                        latest
                                            .iter()
                                            .flat_map(|m| m.matched_values.iter())
                                            .find(|v| v.chars().any(|c| c.is_ascii_digit()))
                                            .or_else(|| {
                                                latest
                                                    .iter()
                                                    .flat_map(|m| m.matched_values.iter())
                                                    .next()
                                            })
                                            .cloned()
                                            .unwrap_or_default()
                                    };

                                    let mut auto_copied = false;
                                    if !is_locked && ent.auto_copy_code_on_idle && !code.is_empty()
                                    {
                                        if copy_text_with_optional_burn(
                                            &code,
                                            ent.clipboard_burn_seconds,
                                        )
                                        .is_ok()
                                        {
                                            auto_copied = true;
                                        }
                                    }
                                    refresh_tray_dynamic_labels(&app_c);
                                    if !code.is_empty() {
                                        if let Some(w) = app_c.get_webview_window("main") {
                                            if !w.is_focused().unwrap_or(true) {
                                                let _ = w.request_user_attention(Some(
                                                    UserAttentionType::Informational,
                                                ));
                                            }
                                        }
                                    }

                                    let _ = app_c.emit(
                                        "idle-new-mail",
                                        IdleNewMailEvent {
                                            account_id: aid,
                                            email: last_email_label.clone(),
                                            subject,
                                            code,
                                            auto_copied,
                                            inserted_count: summary.inserted_count,
                                        },
                                    );
                                }
                            }
                        }
                    }
                    Err(e) => {
                        let _ = log_c.warn(format!("IDLE 监听 {last_email_label} 断开，15s 后重连: {e}"));
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_secs(15)) => {}
                            _ = {
                                let mut rx2 = stop_rx.clone();
                                async move { let _ = rx2.changed().await; }
                            } => {}
                        }
                    }
                }
            }

            // 协程退出时自动从 idle_watchers 清理自身句柄，彻底杜绝僵尸条目导致后续无法重启
            if let Ok(mut guard) = watchers_c.lock() {
                if guard.get(&aid).map(|(cur_fp, _)| cur_fp == &fp).unwrap_or(false) {
                    guard.remove(&aid);
                }
            }
            let line = log_c.info(format!("已停止 IMAP IDLE 实时监听: {last_email_label}"));
            let _ = app_c.emit("log-line", line);
        });
    }
}

// ======================== Tauri Commands ========================

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BootstrapSnapshot {
    presets: Vec<ProviderPreset>,
    enterprise: EnterpriseSettings,
    ui: UiPreferences,
    hidden_columns: Vec<String>,
    recent_logs: Vec<String>,
    fetch_running: bool,
    overview: DashboardOverview,
    accounts: Vec<EmailAccount>,
    groups: Vec<Group>,
    tags: Vec<Tag>,
    proxies: Vec<ProxyConfig>,
    messages: Vec<MailMessageSummary>,
    launch_eml: Option<MailMessageDetail>,
}

#[tauri::command]
async fn bootstrap_workspace(state: State<'_, AppState>) -> Result<BootstrapSnapshot, String> {
    let db = state.db.clone();
    let paths = state.paths.clone();
    let logger = state.logger.clone();
    let fetch_running = state.fetch_running.load(Ordering::SeqCst);
    let is_locked = state.app_locked.load(Ordering::SeqCst);
    let raw_eml_opt = if is_locked {
        None
    } else {
        state
            .pending_launch_eml
            .lock()
            .ok()
            .and_then(|mut g| g.take())
    };

    tokio::task::spawn_blocking(move || {
        let raw_enterprise = db.load_enterprise_settings();
        let ui = db.load_ui_preferences();
        let hidden_columns = db
            .get_setting::<Vec<String>>("hidden_account_columns")?
            .unwrap_or_else(|| vec!["protocol".to_string(), "server".to_string()]);

        if is_locked && !raw_enterprise.app_lock_pin_hash.trim().is_empty() {
            // 隐私锁屏尚未输入 PIN 解锁前，绝不向前端 WebView 下发任何解密凭据、邮件摘要或日志
            return Ok(BootstrapSnapshot {
                presets: PRESET_PROVIDERS.to_vec(),
                enterprise: sanitize_enterprise_for_frontend(raw_enterprise),
                ui,
                hidden_columns,
                recent_logs: Vec::new(),
                fetch_running,
                overview: DashboardOverview {
                    total_accounts: 0,
                    healthy_accounts: 0,
                    abnormal_accounts: 0,
                    total_messages: 0,
                    unread_messages: 0,
                    starred_messages: 0,
                    special_folder_messages: 0,
                    sent_messages: 0,
                    outbound_sent_ok: 0,
                    outbound_sent_failed: 0,
                    enabled_proxies: 0,
                    status_counts: HashMap::new(),
                    messages_per_hour: Vec::new(),
                    recent_messages: Vec::new(),
                },
                accounts: Vec::new(),
                groups: Vec::new(),
                tags: Vec::new(),
                proxies: Vec::new(),
                messages: Vec::new(),
                launch_eml: None,
            });
        }

        let hme_active = plugins::is_icloud_hme_plugin_active(&db, &paths);
        let cf_active = plugins::is_cf_temp_mail_plugin_active(&db, &paths);
        let recent_logs = logger.recent_lines();
        let overview = db.dashboard_overview_with_plugins(hme_active, cf_active)?;
        let mut accounts = db.list_accounts()?;
        let mut groups = db.list_groups()?;
        if !hme_active || !cf_active {
            accounts.retain(|a| is_account_visible_with_plugins(a, hme_active, cf_active));
        }
        if !hme_active {
            groups.retain(|g| g.name != icloud_hme::ICLOUD_HME_GROUP_NAME);
        }
        if !cf_active {
            groups.retain(|g| g.name != cf_temp_mail::CF_TEMP_MAIL_GROUP_NAME);
        }
        let tags = db.list_tags()?;
        let proxies = db.list_proxies()?;
        let messages = db.list_messages_with_plugins(None, 500, hme_active, cf_active)?;
        let launch_eml = raw_eml_opt
            .filter(|s| !s.trim().is_empty())
            .and_then(|p| parse_eml_path_to_detail(Path::new(&p), &raw_enterprise).ok());

        Ok(BootstrapSnapshot {
            presets: PRESET_PROVIDERS.to_vec(),
            enterprise: sanitize_enterprise_for_frontend(raw_enterprise),
            ui,
            hidden_columns,
            recent_logs,
            fetch_running,
            overview,
            accounts,
            groups,
            tags,
            proxies,
            messages,
            launch_eml,
        })
    })
    .await
    .map_err(|e| format!("初始化工作区后台线程异常: {e}"))?
}

#[tauri::command]
fn sync_window_theme_bg(app: AppHandle, theme_id: String) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_background_color(Some(theme_native_bg_color(&theme_id)));
    }
    if let Some(tw) = app.get_webview_window("tray_menu") {
        let _ = tw.set_background_color(Some(theme_native_bg_color(&theme_id)));
        apply_win11_tray_popup_style(&tw, is_dark_theme_id(&theme_id));
    }
}

#[tauri::command]
fn sync_theme_runtime_icon(
    app: AppHandle,
    state: State<'_, AppState>,
    png_base64: String,
) -> Result<(), String> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let raw = STANDARD
        .decode(png_base64.trim())
        .map_err(|e| format!("图标 Base64 解码失败: {e}"))?;
    let img =
        tauri::image::Image::from_bytes(&raw).map_err(|e| format!("图标 PNG 解析失败: {e}"))?;
    if let Ok(guard) = state.tray_icon.lock() {
        if let Some(tray) = guard.as_ref() {
            let _ = tray.set_icon(Some(img.clone()));
        }
    }
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_icon(img);
    }
    Ok(())
}

#[tauri::command]
fn get_preset_providers() -> Vec<ProviderPreset> {
    PRESET_PROVIDERS.to_vec()
}

#[tauri::command]
fn get_dashboard_overview(state: State<'_, AppState>) -> Result<DashboardOverview, String> {
    state.ensure_unlocked()?;
    let hme_active = plugins::is_icloud_hme_plugin_active(&state.db, &state.paths);
    let cf_active = plugins::is_cf_temp_mail_plugin_active(&state.db, &state.paths);
    state
        .db
        .dashboard_overview_with_plugins(hme_active, cf_active)
}

#[tauri::command]
fn list_groups(state: State<'_, AppState>) -> Result<Vec<Group>, String> {
    state.ensure_unlocked()?;
    let hme_active = plugins::is_icloud_hme_plugin_active(&state.db, &state.paths);
    let cf_active = plugins::is_cf_temp_mail_plugin_active(&state.db, &state.paths);
    let mut groups = state.db.list_groups()?;
    if !hme_active {
        groups.retain(|g| g.name != icloud_hme::ICLOUD_HME_GROUP_NAME);
    }
    if !cf_active {
        groups.retain(|g| g.name != cf_temp_mail::CF_TEMP_MAIL_GROUP_NAME);
    }
    Ok(groups)
}

#[tauri::command]
fn create_group(
    state: State<'_, AppState>,
    name: String,
    parent_id: Option<i64>,
) -> Result<i64, String> {
    state.ensure_unlocked()?;
    state.db.create_group(&name, parent_id)
}

#[tauri::command]
fn rename_group(state: State<'_, AppState>, group_id: i64, name: String) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.db.rename_group(group_id, &name)
}

#[tauri::command]
fn delete_group(state: State<'_, AppState>, group_id: i64) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.db.delete_group(group_id)
}

#[tauri::command]
fn list_tags(state: State<'_, AppState>) -> Result<Vec<Tag>, String> {
    state.ensure_unlocked()?;
    state.db.list_tags()
}

#[tauri::command]
fn create_tag(state: State<'_, AppState>, name: String, color: String) -> Result<i64, String> {
    state.ensure_unlocked()?;
    state.db.create_tag(&name, &color)
}

#[tauri::command]
fn delete_tag(state: State<'_, AppState>, tag_id: i64) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.db.delete_tag(tag_id)
}

#[tauri::command]
fn assign_tag_to_accounts(
    state: State<'_, AppState>,
    account_ids: Vec<i64>,
    tag_id: i64,
    assign: bool,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.db.assign_tag(&account_ids, tag_id, assign)
}

#[tauri::command]
fn list_accounts(state: State<'_, AppState>) -> Result<Vec<EmailAccount>, String> {
    state.ensure_unlocked()?;
    let hme_active = plugins::is_icloud_hme_plugin_active(&state.db, &state.paths);
    let cf_active = plugins::is_cf_temp_mail_plugin_active(&state.db, &state.paths);
    Ok(state
        .db
        .list_accounts()?
        .into_iter()
        .filter(|a| is_account_visible_with_plugins(a, hme_active, cf_active))
        .map(EmailAccount::with_hydrated_flags)
        .collect())
}

#[tauri::command]
fn add_or_update_account(
    app: AppHandle,
    state: State<'_, AppState>,
    mut account: EmailAccount,
) -> Result<AddAccountsResult, String> {
    state.ensure_unlocked()?;
    if !account.refresh_token.trim().is_empty() {
        if let Some(rotated_rt) = oauth::consume_rotated_unsaved_rt(
            account.account_id,
            &account.email,
            &account.refresh_token,
        ) {
            account.refresh_token = rotated_rt;
        }
    }
    let res = state.db.add_accounts(&[account.clone()])?;
    invalidate_cached_oauth_token(account.account_id, &account.email);
    if let Ok(matched) = state.db.find_accounts_by_email(&account.email) {
        for saved in matched {
            invalidate_cached_oauth_token(saved.account_id, &saved.email);
        }
    }
    icloud_hme::unsuppress_hme_desk_emails(
        &state.db,
        &state.icloud_hme,
        std::slice::from_ref(&account.email),
    );
    cf_temp_mail::unsuppress_cf_desk_emails(&state.db, std::slice::from_ref(&account.email));
    sync_idle_watchers(&app);
    state.emit_log(
        &app,
        "INFO",
        &format!(
            "保存邮箱账号 {} (新增={}, 更新={}, 重复={})",
            account.email, res.inserted, res.updated, res.duplicates
        ),
    );
    Ok(res)
}

#[tauri::command]
fn toggle_account_realtime_idle(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: i64,
    enabled: bool,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    let acc = state
        .db
        .get_account(account_id)?
        .ok_or_else(|| "找不到该邮箱账号".to_string())?;
    if icloud_hme::is_icloud_hme_alias_account(&acc) {
        return Err("iCloud 隐藏邮件别名虚拟账号不支持开启 IMAP IDLE 实时推送（可在 HME 工作台绑定主收件箱开启实时接码）".to_string());
    }
    if cf_temp_mail::is_cf_temp_mail_account(&acc) {
        return Err("Cloudflare 域名临时邮箱虚拟账号不支持开启 IMAP IDLE 实时推送".to_string());
    }
    if enabled && acc.protocol != ProtocolType::Imap {
        return Err("实时接码监听 (IMAP IDLE) 仅支持 IMAP 协议账号".to_string());
    }
    state.db.set_account_realtime_idle(account_id, enabled)?;
    sync_idle_watchers(&app);
    Ok(())
}

#[tauri::command]
fn batch_toggle_realtime_idle(
    app: AppHandle,
    state: State<'_, AppState>,
    account_ids: Vec<i64>,
    enabled: bool,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    let affected = state.db.set_accounts_realtime_idle(&account_ids, enabled)?;
    sync_idle_watchers(&app);
    Ok(affected)
}

#[tauri::command]
fn update_account_note_cmd(
    state: State<'_, AppState>,
    account_id: i64,
    note: String,
) -> Result<String, String> {
    state.ensure_unlocked()?;
    state.db.update_account_note(account_id, &note)
}

#[tauri::command]
async fn test_account_connection_cmd(
    state: State<'_, AppState>,
    mut account: EmailAccount,
) -> Result<String, String> {
    state.ensure_unlocked()?;
    // 若编辑已有账号且未重填密码，回填数据库中的密文凭据
    if let Some(aid) = account.account_id {
        if let Ok(Some(stored)) = state.db.get_account(aid) {
            if account.secret.is_empty() {
                account.secret = stored.secret;
            }
            if account.refresh_token.is_empty() {
                account.refresh_token = stored.refresh_token;
            }
        }
    }
    account.validate()?;
    let route = state.route_resolver.resolve(&state.db, &account)?;
    oauth::with_explicit_oauth_credentials(probe_account_connection_with_self_heal(
        &state.db,
        &account,
        route.proxy.as_ref(),
    ))
    .await
}

#[tauri::command]
async fn resolve_email_provider_cmd(
    state: State<'_, AppState>,
    email: String,
) -> Result<Option<ResolvedProviderSuggestion>, String> {
    state.ensure_unlocked()?;
    let settings = state.db.load_enterprise_settings();
    let proxy = if settings.proxy_fetch_enabled {
        state
            .db
            .list_proxies()
            .ok()
            .and_then(|list| list.into_iter().find(|p| p.enabled))
    } else {
        None
    };
    Ok(resolve_email_provider_smart(&email, proxy.as_ref()).await)
}

#[tauri::command]
fn preview_import_text(
    state: State<'_, AppState>,
    text: String,
) -> Result<Vec<ImportPreviewRow>, String> {
    state.ensure_unlocked()?;
    parse_import_text(&text)
}

#[tauri::command]
fn preview_import_file(
    state: State<'_, AppState>,
    path: String,
) -> Result<Vec<ImportPreviewRow>, String> {
    state.ensure_unlocked()?;
    import_accounts_file(Path::new(&path))
}

#[tauri::command]
async fn confirm_import_accounts(
    app: AppHandle,
    state: State<'_, AppState>,
    accounts: Vec<EmailAccount>,
    group_id: Option<i64>,
    inline_proxies: Option<Vec<Option<ProxyConfig>>>,
) -> Result<AddAccountsResult, String> {
    state.ensure_unlocked()?;
    let mut prepared = accounts;
    let settings = state.db.load_enterprise_settings();
    let mut existing_proxies = state.db.list_proxies().unwrap_or_default();
    let proxy = if settings.proxy_fetch_enabled {
        existing_proxies.iter().find(|p| p.enabled).cloned()
    } else {
        None
    };

    let mut bound_proxy_count = 0usize;
    for (idx, a) in prepared.iter_mut().enumerate() {
        if let Some(gid) = group_id {
            if a.group_id.is_none() {
                a.group_id = Some(gid);
            }
        }
        // 同行带专属代理：自动复用同参数代理或创建新代理节点并绑定到该邮箱
        if a.proxy_id.is_none() {
            if let Some(Some(px)) = inline_proxies.as_ref().and_then(|list| list.get(idx)) {
                if !px.host.trim().is_empty() && px.port > 0 {
                    let matched_pid = existing_proxies
                        .iter()
                        .find(|ep| {
                            ep.proxy_type == px.proxy_type
                                && ep.host.eq_ignore_ascii_case(&px.host)
                                && ep.port == px.port
                                && ep.username == px.username
                        })
                        .and_then(|ep| ep.proxy_id);
                    if let Some(pid) = matched_pid {
                        a.proxy_id = Some(pid);
                        bound_proxy_count += 1;
                    } else if let Ok(pid) = state.db.add_proxy(px) {
                        let mut saved_px = px.clone();
                        saved_px.proxy_id = Some(pid);
                        existing_proxies.push(saved_px);
                        a.proxy_id = Some(pid);
                        bound_proxy_count += 1;
                    }
                }
            }
        }
        // 对未知后缀的自定义域名邮箱自动通过 DNS MX 识别背后托管企业邮局（按域名进程缓存，批量同域名仅查一次）
        if a.provider == "custom" && !a.has_oauth {
            if let Some(sug) = resolve_email_provider_smart(&a.email, proxy.as_ref()).await {
                let p = sug.preset;
                let default_imap = a
                    .email
                    .rsplit_once('@')
                    .map(|(_, d)| format!("imap.{}", d.trim().to_lowercase()))
                    .unwrap_or_default();
                if a.host.is_empty() || a.host.eq_ignore_ascii_case(&default_imap) {
                    a.provider = p.key.to_string();
                    a.host = p.imap_host.to_string();
                    a.port = p.imap_port;
                    a.security = p.imap_security;
                    if a.smtp_host.is_empty() {
                        a.smtp_host = p.smtp_host.to_string();
                        a.smtp_port = p.smtp_port;
                        a.smtp_security = p.smtp_security;
                    }
                }
            }
        }
    }
    let imported_emails: Vec<String> = prepared.iter().map(|a| a.email.clone()).collect();
    let res = state.db.add_accounts(&prepared)?;
    clear_all_cached_oauth_tokens();
    icloud_hme::unsuppress_hme_desk_emails(&state.db, &state.icloud_hme, &imported_emails);
    cf_temp_mail::unsuppress_cf_desk_emails(&state.db, &imported_emails);
    sync_idle_watchers(&app);
    let proxy_suffix = if bound_proxy_count > 0 {
        format!("，自动绑定专属代理 {bound_proxy_count} 个")
    } else {
        String::new()
    };
    state.emit_log(
        &app,
        "INFO",
        &format!(
            "批量导入完成：新增 {}，更新 {}，跳过重复 {}{proxy_suffix}",
            res.inserted, res.updated, res.duplicates
        ),
    );
    Ok(res)
}

#[tauri::command]
fn batch_patch_accounts_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    request: BatchAccountPatchRequest,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    let n = state.db.batch_patch_accounts(&request)?;
    if n > 0 {
        clear_all_cached_oauth_tokens();
        sync_idle_watchers(&app);
        state.emit_log(&app, "INFO", &format!("已批量修改 {n} 个邮箱账号的配置"));
    }
    Ok(n)
}

#[tauri::command]
fn move_accounts_to_group(
    state: State<'_, AppState>,
    account_ids: Vec<i64>,
    group_id: Option<i64>,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.db.update_accounts_group(&account_ids, group_id)
}

#[tauri::command]
fn bind_accounts_proxy(
    app: AppHandle,
    state: State<'_, AppState>,
    account_ids: Vec<i64>,
    proxy_id: Option<i64>,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.db.bind_accounts_proxy(&account_ids, proxy_id)?;
    sync_idle_watchers(&app);
    Ok(())
}

#[tauri::command]
fn delete_accounts(
    app: AppHandle,
    state: State<'_, AppState>,
    account_ids: Vec<i64>,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    if let Ok(active) = state.active_fetching_ids.lock() {
        if account_ids.iter().any(|id| active.contains(id)) {
            return Err("所选账号正在执行取件任务，请先等待完成或停止取件".to_string());
        }
    }
    let mut seen_ids = HashSet::with_capacity(account_ids.len());
    let mut deleted_hme_emails = Vec::new();
    let mut deleted_cf_emails = Vec::new();
    for &aid in &account_ids {
        if !seen_ids.insert(aid) {
            continue;
        }
        if let Ok(Some(acc)) = state.db.get_account(aid) {
            if icloud_hme::is_icloud_hme_alias_account(&acc) {
                deleted_hme_emails.push(acc.email);
            } else if cf_temp_mail::is_cf_temp_mail_account(&acc) {
                deleted_cf_emails.push(acc.email);
            }
        }
    }

    let count = state.db.delete_accounts(&account_ids, &state.paths.eml_dir)?;
    clear_all_cached_oauth_tokens();
    if !deleted_hme_emails.is_empty() {
        icloud_hme::suppress_deleted_hme_desk_emails(
            &state.db,
            &state.icloud_hme,
            &deleted_hme_emails,
        );
    }
    if !deleted_cf_emails.is_empty() {
        cf_temp_mail::suppress_deleted_cf_desk_emails(&state.db, &deleted_cf_emails);
    }
    sync_idle_watchers(&app);
    state.emit_log(&app, "INFO", &format!("已删除 {count} 个邮箱账号及关联缓存"));
    Ok(count)
}

#[tauri::command]
fn start_batch_fetch(
    app: AppHandle,
    state: State<'_, AppState>,
    account_ids: Vec<i64>,
    concurrency: usize,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    if state
        .fetch_running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("已有取件任务正在运行中".to_string());
    }
    state.fetch_cancel.store(false, Ordering::SeqCst);

    let all_accounts = match state.db.list_accounts() {
        Ok(a) => a,
        Err(e) => {
            state.fetch_running.store(false, Ordering::SeqCst);
            return Err(e);
        }
    };

    let targets: Vec<EmailAccount> = if account_ids.is_empty() {
        let hme_active = plugins::is_icloud_hme_plugin_active(&state.db, &state.paths);
        let cf_active = plugins::is_cf_temp_mail_plugin_active(&state.db, &state.paths);
        all_accounts
            .into_iter()
            .filter(|a| is_account_visible_with_plugins(a, hme_active, cf_active))
            .collect()
    } else {
        let id_set: HashSet<i64> = account_ids.into_iter().collect();
        all_accounts
            .into_iter()
            .filter(|a| a.account_id.map(|id| id_set.contains(&id)).unwrap_or(false))
            .collect()
    };

    let count = targets.len();
    if count == 0 {
        state.fetch_running.store(false, Ordering::SeqCst);
        return Err("没有可取件的邮箱账号".to_string());
    }

    state.emit_log(
        &app,
        "INFO",
        &format!("启动并发取件：共 {count} 个账号，并发度 {}", concurrency.clamp(1, 50)),
    );
    refresh_tray_dynamic_labels(&app);

    let db = state.db.clone();
    let paths = state.paths.clone();
    let logger = state.logger.clone();
    let rr = state.route_resolver.clone();
    let running = state.fetch_running.clone();
    let cancel = state.fetch_cancel.clone();
    let active = state.active_fetching_ids.clone();
    let locked = state.app_locked.clone();

    tauri::async_runtime::spawn(async move {
        run_batch_fetch_job(
            app, db, paths, logger, rr, running, cancel, active, locked, targets, concurrency,
        )
        .await;
    });

    Ok(count)
}

#[tauri::command]
fn stop_batch_fetch(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.ensure_unlocked()?;
    if state.fetch_running.load(Ordering::SeqCst) {
        state.fetch_cancel.store(true, Ordering::SeqCst);
        state.emit_log(&app, "WARN", "收到停止指令，正在等待当前活跃连接安全结束…");
    }
    Ok(())
}

#[tauri::command]
fn is_fetch_running(state: State<'_, AppState>) -> bool {
    if state.is_effectively_locked() {
        return false;
    }
    state.fetch_running.load(Ordering::SeqCst)
}

struct ActiveQuickFetchGuard {
    active_ids: Arc<Mutex<HashSet<i64>>>,
    account_id: i64,
}

impl Drop for ActiveQuickFetchGuard {
    fn drop(&mut self) {
        if let Ok(mut active) = self.active_ids.lock() {
            active.remove(&self.account_id);
        }
    }
}

/// 单账号原地极速单刷（独立于批量勾选队列，按 F5 或点击单行闪电刷新即可零等待单连取信；支持代理硬阻断、单账号互斥锁与 HME 转发邮箱 15 秒冷却联动拉取）
#[tauri::command]
async fn fetch_single_account_quick_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<SingleQuickFetchOutcome, String> {
    state.ensure_unlocked()?;
    let acc = state
        .db
        .get_account(account_id)?
        .ok_or_else(|| "未找到指定的邮箱账号".to_string())?;
    {
        let mut active = state
            .active_fetching_ids
            .lock()
            .map_err(|_| "任务状态锁异常".to_string())?;
        if active.contains(&account_id) {
            return Err("该账号正在同步收件中，请稍候".to_string());
        }
        active.insert(account_id);
    }
    let _active_guard = ActiveQuickFetchGuard {
        active_ids: state.active_fetching_ids.clone(),
        account_id,
    };
    let acc_mutex = state.account_fetch_lock(account_id);
    let _acc_lock = acc_mutex.lock_owned().await;

    let settings = state.db.load_enterprise_settings();
    let request = build_fetch_request_from_settings(&settings);
    let throttle = ComplianceThrottle::new(settings.ip_concurrency, 0, 0);
    let summary = if icloud_hme::is_icloud_hme_alias_account(&acc) {
        ensure_icloud_hme_plugin_enabled(&state)?;
        let route = match state.route_resolver.resolve(&state.db, &acc) {
            Ok(r) => r,
            Err(e) => {
                let _ = state
                    .db
                    .update_account_status(account_id, AccountStatus::NetworkError, &e);
                state
                    .db
                    .record_audit("fetch", "proxy_unavailable", &e, Some(account_id));
                state
                    .logger
                    .warn(format!("账号 {} 代理不可用，已阻断直连: {e}", acc.email));
                let _ = app.emit("accounts-updated", ());
                return Ok(SingleQuickFetchOutcome {
                    summary: AccountFetchSummary {
                        account_id,
                        email: acc.email,
                        status: AccountStatus::NetworkError,
                        status_label: AccountStatus::NetworkError.label().to_string(),
                        detail: e,
                        fetched_count: 0,
                        inserted_count: 0,
                    },
                    new_messages: Vec::new(),
                });
            }
        };

        let mailws_res = icloud_hme::sync_icloud_hme_mailws_for_hme_account(
            &state.db,
            &state.paths,
            &state.icloud_hme,
            &state.logger,
            &acc.client_id,
            Some(account_id),
            route.proxy.as_ref(),
            true,
        )
        .await;

        let fwd_inserted = maybe_sync_bound_hme_forwarding_account(
            &state.db,
            &state.paths,
            &state.logger,
            &state.route_resolver,
            &throttle,
            &acc,
            &request,
        )
        .await;

        let res = match mailws_res {
            Ok((fetched_count, inserted_count, detail)) => {
                let total_inserted = inserted_count + fwd_inserted;
                let merged_detail = if fwd_inserted > 0 && inserted_count == 0 {
                    format!("{detail}（联动转发邮箱新增 {fwd_inserted} 封）")
                } else {
                    detail
                };
                let _ = state.db.update_account_status(
                    account_id,
                    AccountStatus::Success,
                    &merged_detail,
                );
                AccountFetchSummary {
                    account_id,
                    email: acc.email,
                    status: AccountStatus::Success,
                    status_label: AccountStatus::Success.label().to_string(),
                    detail: merged_detail,
                    fetched_count: fetched_count + fwd_inserted,
                    inserted_count: total_inserted,
                }
            }
            Err(_err) if fwd_inserted > 0 => {
                let ok_det = format!("已从绑定转发收件箱联动同步 {fwd_inserted} 封新邮件");
                let _ = state
                    .db
                    .update_account_status(account_id, AccountStatus::Success, &ok_det);
                AccountFetchSummary {
                    account_id,
                    email: acc.email,
                    status: AccountStatus::Success,
                    status_label: AccountStatus::Success.label().to_string(),
                    detail: ok_det,
                    fetched_count: fwd_inserted,
                    inserted_count: fwd_inserted,
                }
            }
            Err(err) => {
                let st = if err.to_ascii_lowercase().contains("cookie")
                    || err.contains("过期")
                    || err.contains("续期")
                {
                    AccountStatus::AuthFailed
                } else {
                    AccountStatus::NetworkError
                };
                let _ = state.db.update_account_status(account_id, st, &err);
                AccountFetchSummary {
                    account_id,
                    email: acc.email,
                    status: st,
                    status_label: st.label().to_string(),
                    detail: err,
                    fetched_count: 0,
                    inserted_count: 0,
                }
            }
        };
        let _ = app.emit("accounts-updated", ());
        res
    } else {
        if cf_temp_mail::is_cf_temp_mail_account(&acc) {
            ensure_cf_temp_mail_plugin_enabled(&state)?;
        }
        let s = execute_single_account_fetch_unlocked(
            &state.db,
            &state.paths,
            &state.logger,
            &state.route_resolver,
            &throttle,
            acc,
            &request,
        )
        .await;
        let _ = app.emit("accounts-updated", ());
        s
    };

    let new_messages = if summary.inserted_count > 0 {
        state
            .db
            .list_messages(Some(account_id), summary.inserted_count.min(30))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    refresh_tray_dynamic_labels(&app);
    Ok(SingleQuickFetchOutcome {
        summary,
        new_messages,
    })
}

/// 对单个账号执行轻量握手鉴权测活（零文件夹扫描、零邮件下载，自动分类存活/失效/风控/网络异常）
pub(crate) async fn check_single_account_alive(
    db: &Database,
    route_resolver: &RouteResolver,
    throttle: &ComplianceThrottle,
    account: EmailAccount,
) -> AccountAliveCheckItem {
    probe_single_account_alive(db, route_resolver, throttle, account).await
}

async fn probe_single_account_alive(
    db: &Database,
    route_resolver: &RouteResolver,
    throttle: &ComplianceThrottle,
    account: EmailAccount,
) -> AccountAliveCheckItem {
    let aid = account.account_id.unwrap_or(0);
    let started = std::time::Instant::now();
    let res: Result<String, String> = async {
        account.validate()?;
        let route = route_resolver.resolve(db, &account)?;
        let _ip_permit = throttle.acquire(&route.identity).await;
        probe_account_connection_with_self_heal(db, &account, route.proxy.as_ref()).await
    }
    .await;

    let latency_ms = started.elapsed().as_millis() as u64;
    match res {
        Ok(ok_msg) => {
            let detail = format!("测活正常 ({latency_ms}ms) · {ok_msg}");
            if aid > 0 {
                let _ = db.update_account_status(aid, AccountStatus::Success, &detail);
            }
            AccountAliveCheckItem {
                account_id: aid,
                email: account.email,
                provider: account.provider,
                status: AccountStatus::Success,
                status_label: AccountStatus::Success.label().to_string(),
                category: "alive".to_string(),
                latency_ms,
                detail,
            }
        }
        Err(err) => {
            let (st, det) = classify_protocol_error(&err);
            if aid > 0 {
                let _ = db.update_account_status(aid, st, &det);
            }
            let category = match st {
                AccountStatus::AuthFailed => "auth_failed",
                AccountStatus::Blocked | AccountStatus::RateLimited => "blocked",
                _ => "network_error",
            };
            AccountAliveCheckItem {
                account_id: aid,
                email: account.email,
                provider: account.provider,
                status: st,
                status_label: st.label().to_string(),
                category: category.to_string(),
                latency_ms,
                detail: det,
            }
        }
    }
}

#[tauri::command]
fn start_batch_alive_check_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_ids: Vec<i64>,
    concurrency: usize,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    if state
        .alive_check_running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("批量测活任务正在运行中".to_string());
    }
    state.alive_check_cancel.store(false, Ordering::SeqCst);

    let all_accounts = match state.db.list_accounts() {
        Ok(a) => a,
        Err(e) => {
            state.alive_check_running.store(false, Ordering::SeqCst);
            return Err(e);
        }
    };
    let targets: Vec<EmailAccount> = if account_ids.is_empty() {
        let hme_active = plugins::is_icloud_hme_plugin_active(&state.db, &state.paths);
        let cf_active = plugins::is_cf_temp_mail_plugin_active(&state.db, &state.paths);
        all_accounts
            .into_iter()
            .filter(|a| is_account_visible_with_plugins(a, hme_active, cf_active))
            .collect()
    } else {
        let id_set: HashSet<i64> = account_ids.into_iter().collect();
        all_accounts
            .into_iter()
            .filter(|a| a.account_id.map(|id| id_set.contains(&id)).unwrap_or(false))
            .collect()
    };
    let total = targets.len();
    if total == 0 {
        state.alive_check_running.store(false, Ordering::SeqCst);
        return Err("没有可供测活的邮箱账号".to_string());
    }

    let worker_conc = concurrency.clamp(1, 50);
    state.emit_log(
        &app,
        "INFO",
        &format!("启动极速批量测活筛号：共 {total} 个账号，并发度 {worker_conc}"),
    );

    let db = state.db.clone();
    let rr = state.route_resolver.clone();
    let running = state.alive_check_running.clone();
    let cancel = state.alive_check_cancel.clone();
    let logger = state.logger.clone();

    tauri::async_runtime::spawn(async move {
        let settings = db.load_enterprise_settings();
        maybe_auto_refresh_dynamic_proxy_pool(&app, &db, &logger, &rr, &settings).await;
        let throttle = Arc::new(ComplianceThrottle::new(
            settings.ip_concurrency,
            settings.login_interval_min,
            settings.login_interval_max,
        ));
        let sem = Arc::new(Semaphore::new(worker_conc));
        let done_cnt = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(usize, AccountAliveCheckItem)>();
        let app_agg = app.clone();
        let agg = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_millis(80));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut buf: Vec<AccountAliveCheckItem> = Vec::with_capacity(32);
            let mut latest_done = 0usize;
            loop {
                tokio::select! {
                    maybe = rx.recv() => {
                        match maybe {
                            Some((done, item)) => {
                                if done > latest_done {
                                    latest_done = done;
                                }
                                buf.push(item);
                            }
                            None => {
                                let _ = app_agg.emit(
                                    "alive-check-progress",
                                    AliveCheckProgressEvent {
                                        completed: latest_done,
                                        total,
                                        items: std::mem::take(&mut buf),
                                        finished: true,
                                    },
                                );
                                break;
                            }
                        }
                    }
                    _ = ticker.tick() => {
                        if !buf.is_empty() {
                            let _ = app_agg.emit(
                                "alive-check-progress",
                                AliveCheckProgressEvent {
                                    completed: latest_done,
                                    total,
                                    items: std::mem::take(&mut buf),
                                    finished: false,
                                },
                            );
                        }
                    }
                }
            }
        });

        let mut handles = Vec::with_capacity(total);
        for acc in targets {
            if cancel.load(Ordering::SeqCst) {
                break;
            }
            let Ok(permit) = sem.clone().acquire_owned().await else {
                break;
            };
            if cancel.load(Ordering::SeqCst) {
                drop(permit);
                break;
            }
            let app_c = app.clone();
            let db_c = db.clone();
            let log_c = logger.clone();
            let rr_c = rr.clone();
            let thr_c = throttle.clone();
            let tx_c = tx.clone();
            let cnt_c = done_cnt.clone();
            handles.push(tokio::spawn(async move {
                if rr_c.should_trigger_mid_batch_pool_refresh(&db_c, &acc) {
                    let latest_settings = db_c.load_enterprise_settings();
                    maybe_auto_refresh_dynamic_proxy_pool(
                        &app_c,
                        &db_c,
                        &log_c,
                        &rr_c,
                        &latest_settings,
                    )
                    .await;
                }
                let item = probe_single_account_alive(&db_c, &rr_c, &thr_c, acc).await;
                drop(permit);
                let done = cnt_c.fetch_add(1, Ordering::SeqCst) + 1;
                let _ = tx_c.send((done, item));
            }));
        }
        drop(tx);
        for h in handles {
            let _ = h.await;
        }
        let _ = agg.await;
        running.store(false, Ordering::SeqCst);
        refresh_tray_dynamic_labels(&app);
        let done_total = done_cnt.load(Ordering::SeqCst);
        let line = logger.info(format!("批量极速测活筛号结束：已检测 {done_total}/{total} 个账号"));
        let _ = app.emit("log-line", line);
    });

    Ok(total)
}

#[tauri::command]
fn stop_batch_alive_check_cmd(state: State<'_, AppState>) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.alive_check_cancel.store(true, Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
fn archive_accounts_to_named_group_cmd(
    state: State<'_, AppState>,
    group_name: String,
    account_ids: Vec<i64>,
) -> Result<(i64, String, usize), String> {
    state.ensure_unlocked()?;
    state
        .db
        .archive_accounts_to_named_group(&group_name, &account_ids)
}

#[tauri::command]
async fn search_messages_fulltext_cmd(
    state: State<'_, AppState>,
    query: String,
    account_id: Option<i64>,
    limit: Option<usize>,
) -> Result<Vec<FulltextSearchHit>, String> {
    state.ensure_unlocked()?;
    let db = state.db.clone();
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || {
        let hme_active = plugins::is_icloud_hme_plugin_active(&db, &paths);
        let cf_active = plugins::is_cf_temp_mail_plugin_active(&db, &paths);
        db.search_messages_fulltext_with_plugins(
            &query,
            account_id,
            limit.unwrap_or(24),
            hme_active,
            cf_active,
        )
    })
    .await
    .map_err(|e| format!("后台全文检索任务异常: {e}"))?
}

#[tauri::command]
fn list_messages(
    state: State<'_, AppState>,
    account_id: Option<i64>,
    query: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<MailMessageSummary>, String> {
    state.ensure_unlocked()?;
    let hme_active = plugins::is_icloud_hme_plugin_active(&state.db, &state.paths);
    let cf_active = plugins::is_cf_temp_mail_plugin_active(&state.db, &state.paths);
    let lim = limit.unwrap_or(500);
    if let Some(q) = query.filter(|s| !s.trim().is_empty()) {
        state
            .db
            .search_messages_with_plugins(&q, account_id, lim, hme_active, cf_active)
    } else {
        state
            .db
            .list_messages_with_plugins(account_id, lim, hme_active, cf_active)
    }
}

#[tauri::command]
async fn get_message_detail(
    app: AppHandle,
    state: State<'_, AppState>,
    message_id: i64,
    load_remote_images: bool,
) -> Result<Option<MailMessageDetail>, String> {
    state.ensure_unlocked()?;
    // 1. 始终先从只读连接池零锁秒读本地邮件详情（< 1ms，绝不被后台并发收件写锁阻塞！）
    let initial = state.db.get_message_detail(message_id, &HashMap::new())?;
    let Some(mut detail) = initial else {
        return Ok(None);
    };

    // 2. 若原本是未读状态，异步后台写库置为已读并刷新托盘，不阻塞前端首屏渲染
    if !detail.summary.is_read {
        detail.summary.is_read = true;
        let db_bg = state.db.clone();
        let app_bg = app.clone();
        tauri::async_runtime::spawn(async move {
            let _ = tokio::task::spawn_blocking(move || {
                let _ = db_bg.set_message_read(message_id, true);
            })
            .await;
            refresh_tray_dynamic_labels(&app_bg);
        });
    }

    if detail.remote_image_urls.is_empty() {
        return Ok(Some(detail));
    }

    // 3. 若内存中已有该邮件的远程图片缓存，零延迟直接注入返回
    let mem_cached = state.remote_image_cache.cached_map(&detail.remote_image_urls);
    if !load_remote_images {
        if !mem_cached.is_empty() {
            if let Ok(Some(mut with_cache)) = state.db.get_message_detail(message_id, &mem_cached) {
                with_cache.summary.is_read = true;
                return Ok(Some(with_cache));
            }
        }
        return Ok(Some(detail));
    }

    let account = state.db.get_account(detail.summary.account_id)?;
    let proxy = account
        .as_ref()
        .and_then(|acc| state.route_resolver.resolve(&state.db, acc).ok())
        .and_then(|r| r.proxy);

    let downloaded = download_remote_images_for_html(
        &detail.remote_image_urls,
        &state.remote_image_cache,
        proxy.as_ref(),
    )
    .await;
    let mut out = state.db.get_message_detail(message_id, &downloaded)?;
    if let Some(ref mut d) = out {
        d.summary.is_read = true;
    }
    Ok(out)
}

#[tauri::command]
async fn hydrate_message_remote_images(
    state: State<'_, AppState>,
    message_id: i64,
    force_retry: bool,
) -> Result<Option<MailMessageDetail>, String> {
    state.ensure_unlocked()?;
    let Some(initial) = state.db.get_message_detail(message_id, &HashMap::new())? else {
        return Ok(None);
    };
    if initial.remote_image_urls.is_empty() {
        return Ok(None);
    }
    if force_retry {
        state
            .remote_image_cache
            .clear_failed_for(&initial.remote_image_urls);
    }
    let before_cached = state
        .remote_image_cache
        .cached_map(&initial.remote_image_urls)
        .len();
    if !force_retry && before_cached == initial.remote_image_urls.len() {
        // 首屏已从内存缓存完整内联过所有远程图片，无需二次重载 iframe
        return Ok(None);
    }

    let account = state.db.get_account(initial.summary.account_id)?;
    let proxy = account
        .as_ref()
        .and_then(|acc| state.route_resolver.resolve(&state.db, acc).ok())
        .and_then(|r| r.proxy);

    let downloaded = download_remote_images_for_html(
        &initial.remote_image_urls,
        &state.remote_image_cache,
        proxy.as_ref(),
    )
    .await;
    if downloaded.is_empty() || (!force_retry && downloaded.len() == before_cached) {
        return Ok(None);
    }
    state.db.get_message_detail(message_id, &downloaded)
}

#[tauri::command]
fn set_message_read_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    message_id: i64,
    is_read: bool,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.db.set_message_read(message_id, is_read)?;
    refresh_tray_dynamic_labels(&app);
    Ok(())
}

#[tauri::command]
fn mark_all_messages_read_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: Option<i64>,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    let hme_active = plugins::is_icloud_hme_plugin_active(&state.db, &state.paths);
    let cf_active = plugins::is_cf_temp_mail_plugin_active(&state.db, &state.paths);
    let n = state
        .db
        .mark_all_messages_read_with_plugins(account_id, hme_active, cf_active)?;
    refresh_tray_dynamic_labels(&app);
    Ok(n)
}

#[tauri::command]
fn set_message_starred_cmd(
    state: State<'_, AppState>,
    message_id: i64,
    is_starred: bool,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.db.set_message_starred(message_id, is_starred)
}

#[tauri::command]
fn set_messages_read_batch_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    message_ids: Vec<i64>,
    is_read: bool,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    let n = state.db.set_messages_read_batch(&message_ids, is_read)?;
    if n > 0 {
        refresh_tray_dynamic_labels(&app);
    }
    Ok(n)
}

#[tauri::command]
fn set_messages_starred_batch_cmd(
    state: State<'_, AppState>,
    message_ids: Vec<i64>,
    is_starred: bool,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    state.db.set_messages_starred_batch(&message_ids, is_starred)
}

#[tauri::command]
fn update_message_note_cmd(
    state: State<'_, AppState>,
    message_id: i64,
    note: String,
) -> Result<String, String> {
    state.ensure_unlocked()?;
    state.db.update_message_note(message_id, &note)
}

#[tauri::command]
fn clear_all_messages_global_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    let n = state
        .db
        .clear_all_messages_global(Some(&state.paths.eml_dir))?;
    refresh_tray_dynamic_labels(&app);
    state.emit_log(
        &app,
        "INFO",
        &format!("已清空全库 {n} 封本地归档邮件并重置收件游标（全部邮箱账号与配置已完整保留）"),
    );
    Ok(n)
}

#[tauri::command]
fn delete_messages_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    message_ids: Vec<i64>,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    let n = state.db.delete_messages(&message_ids)?;
    if n > 0 {
        refresh_tray_dynamic_labels(&app);
    }
    Ok(n)
}

pub(crate) async fn delete_messages_with_options_core(
    db: &Database,
    paths: &AppPaths,
    logger: &AppLogger,
    route_resolver: &RouteResolver,
    message_ids: &[i64],
    delete_remote: bool,
    skip_tombstone: Option<bool>,
) -> Result<crate::domain::DeleteMessagesOutcome, String> {
    let remote_targets = if delete_remote {
        db.collect_remote_delete_targets(message_ids)?
    } else {
        Vec::new()
    };
    let remote_requested = remote_targets.len();

    let allow_re_receive = !delete_remote && skip_tombstone.unwrap_or(false);
    let local_deleted = db.delete_messages_with_tombstone_mode(message_ids, allow_re_receive)?;

    let mut remote_deleted = 0usize;
    let mut remote_errors = Vec::new();

    if delete_remote && !remote_targets.is_empty() {
        let mut by_account: HashMap<i64, Vec<crate::domain::RemoteDeleteTarget>> = HashMap::new();
        for t in remote_targets {
            by_account.entry(t.account_id).or_default().push(t);
        }

        for (aid, items) in by_account {
            let Ok(Some(acc)) = db.get_account(aid) else {
                continue;
            };
            if icloud_hme::is_icloud_hme_alias_account(&acc) {
                remote_errors.push(format!(
                    "{}: iCloud 隐藏邮件别名不支持通过 IMAP 直接删除云端原件，已仅清理本地记录",
                    acc.email
                ));
                continue;
            }
            if cf_temp_mail::is_cf_temp_mail_account(&acc) {
                let remote_ids: Vec<String> = items
                    .iter()
                    .filter_map(|it| cf_temp_mail::parse_cf_mail_remote_id(&it.transport_id))
                    .collect();
                if !remote_ids.is_empty() {
                    match cf_temp_mail::delete_remote_cf_temp_mails(db, paths, aid, &remote_ids)
                        .await
                    {
                        Ok(cnt) => {
                            remote_deleted += cnt;
                        }
                        Err(e) => {
                            logger.warn(format!(
                                "[CF 临时邮] 联动删除远端邮件失败 ({}): {e}",
                                acc.email
                            ));
                            remote_errors.push(format!("{}: {e}", acc.email));
                        }
                    }
                }
                continue;
            }
            let proxy = match route_resolver.resolve(db, &acc) {
                Ok(route) => route.proxy,
                Err(e) => {
                    remote_errors.push(format!("{}: {e}", acc.email));
                    continue;
                }
            };

            let res = match acc.protocol {
                ProtocolType::Imap => {
                    let mut folder_uids: HashMap<String, Vec<u32>> = HashMap::new();
                    let mut skipped_non_uid = 0usize;
                    for it in &items {
                        match it.transport_id.trim().parse::<u32>() {
                            Ok(uid) if uid > 0 => {
                                folder_uids
                                    .entry(it.folder.clone())
                                    .or_default()
                                    .push(uid);
                            }
                            _ => {
                                skipped_non_uid += 1;
                            }
                        }
                    }
                    if skipped_non_uid > 0 {
                        remote_errors.push(format!(
                            "{}: 有 {skipped_non_uid} 封历史跨协议邮件缺少有效的 IMAP 数字 UID，无法删除云端原件（已仅删除本地记录）",
                            acc.email
                        ));
                    }
                    if folder_uids.is_empty() {
                        Ok(0)
                    } else {
                        crate::protocols_mail::delete_remote_imap_messages(
                            &acc,
                            &folder_uids,
                            proxy.as_ref(),
                        )
                        .await
                    }
                }
                ProtocolType::Pop3 => {
                    let uidls: HashSet<String> =
                        items.iter().map(|it| it.transport_id.clone()).collect();
                    crate::protocols_mail::delete_remote_pop3_messages(
                        &acc,
                        &uidls,
                        proxy.as_ref(),
                    )
                    .await
                }
                ProtocolType::Graph => {
                    let gids: Vec<String> =
                        items.iter().map(|it| it.transport_id.clone()).collect();
                    crate::graph_client::delete_remote_graph_messages(
                        &acc,
                        &gids,
                        proxy.as_ref(),
                    )
                    .await
                }
            };

            match res {
                Ok(cnt) => {
                    remote_deleted += cnt;
                }
                Err(e) => {
                    remote_errors.push(format!("{}: {e}", acc.email));
                }
            }
        }
    }

    Ok(crate::domain::DeleteMessagesOutcome {
        local_deleted,
        remote_requested,
        remote_deleted,
        remote_errors,
    })
}

#[tauri::command]
async fn delete_messages_with_options_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    message_ids: Vec<i64>,
    delete_remote: bool,
    skip_tombstone: Option<bool>,
) -> Result<crate::domain::DeleteMessagesOutcome, String> {
    state.ensure_unlocked()?;
    let out = delete_messages_with_options_core(
        &state.db,
        &state.paths,
        &state.logger,
        &state.route_resolver,
        &message_ids,
        delete_remote,
        skip_tombstone,
    )
    .await?;
    if out.local_deleted > 0 {
        refresh_tray_dynamic_labels(&app);
    }
    Ok(out)
}

#[tauri::command]
fn clear_junk_messages_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: Option<i64>,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    let hme_active = plugins::is_icloud_hme_plugin_active(&state.db, &state.paths);
    let cf_active = plugins::is_cf_temp_mail_plugin_active(&state.db, &state.paths);
    let n = state
        .db
        .clear_junk_messages_with_plugins(account_id, hme_active, cf_active)?;
    if n > 0 {
        refresh_tray_dynamic_labels(&app);
        state.emit_log(&app, "INFO", &format!("已清空 {n} 封本地垃圾箱邮件"));
    }
    Ok(n)
}

#[tauri::command]
fn clear_account_messages_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    let n = state.db.clear_account_messages(account_id)?;
    refresh_tray_dynamic_labels(&app);
    state.emit_log(
        &app,
        "INFO",
        &format!("已清空账号 #{account_id} 的 {n} 封本地缓存邮件（保留账号与凭据）"),
    );
    Ok(n)
}

#[tauri::command]
async fn export_encrypted_backup_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    passphrase: String,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    let db = state.db.clone();
    let paths = state.paths.clone();
    let count = tokio::task::spawn_blocking(move || {
        export_encrypted_backup_file_with_paths(
            Path::new(&path),
            &passphrase,
            &db,
            Some(&paths),
        )
    })
    .await
    .map_err(|e| format!("后台导出加密迁移包任务异常: {e}"))??;
    state.emit_log(
        &app,
        "INFO",
        &format!("已成功导出全量加密迁移包（含 {count} 个账号、凭据、iCloud HME 及插件状态）"),
    );
    Ok(count)
}

#[tauri::command]
async fn import_encrypted_backup_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
    passphrase: String,
) -> Result<BackupRestoreOutcome, String> {
    state.ensure_unlocked()?;
    let db = state.db.clone();
    let paths = state.paths.clone();
    let logger = state.logger.clone();
    let (res, restored_ent, restored_ui) = tokio::task::spawn_blocking(
        move || -> Result<(BackupRestoreOutcome, EnterpriseSettings, UiPreferences), String> {
            let res = import_encrypted_backup_file_with_paths(
                Path::new(&path),
                &passphrase,
                &db,
                Some(&paths),
            )?;
            let restored_ent = db.load_enterprise_settings();
            let restored_ui = db.load_ui_preferences();
            logger.prune_old_logs(restored_ent.log_retention_days);
            let _ = sync_windows_autostart(
                restored_ent.auto_start_enabled,
                restored_ent.start_minimized,
            );
            let _ = icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&db, &paths);
            let _ = cf_temp_mail::reconcile_cf_temp_mail_to_maildesk_accounts(&db, &paths);
            Ok((res, restored_ent, restored_ui))
        },
    )
    .await
    .map_err(|e| format!("后台恢复加密迁移包任务异常: {e}"))??;

    // 同步恢复后的隐私应用锁 PIN 状态并实时通知前端与托盘
    let next_locked = !restored_ent.app_lock_pin_hash.trim().is_empty();
    state.app_locked.store(next_locked, Ordering::SeqCst);
    if next_locked {
        oauth::clear_all_cached_oauth_tokens();
        outlook_helper::close_all_auxiliary_webviews(&app);
        if let Some(tw) = app.get_webview_window("tray_menu") {
            let _ = tw.hide();
        }
        let _ = app.emit("ui-preferences-restored", &restored_ui);
    } else {
        let _ = app.emit("ui-preferences-restored", &restored_ui);
    }
    let _ = app.emit("app-lock-state-changed", next_locked);
    let _ = app.emit(
        "enterprise-settings-updated",
        sanitize_enterprise_for_frontend(restored_ent.clone()),
    );

    // 热同步全部后台内存状态与系统级控制器，无需重启客户端即可立即生效
    state.remote_image_cache.clear();
    set_global_upstream_proxy(
        restored_ent.upstream_proxy_enabled,
        &restored_ent.upstream_proxy_url,
    );
    state.route_resolver.reset_ip_loads();
    let eff_locale = resolve_rust_locale(&restored_ui.language).to_string();
    if let Ok(mut g) = state.active_locale.lock() {
        *g = eff_locale.clone();
    }
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_background_color(Some(theme_native_bg_color(&restored_ui.theme_id)));
        let _ = win.set_title(localized_window_title(&eff_locale));
        set_window_screen_capture_protection(&win, restored_ent.privacy_screen_shield);
    }
    if let Ok(hk) = state.hotkeys.lock() {
        hk.set_enabled(restored_ent.global_hotkeys_enabled);
    }
    icloud_hme::sync_scheduler_with_persisted_state(
        &app,
        &state.db,
        &state.paths,
        &state.icloud_hme,
        &state.logger,
    );
    state.local_api.sync_with_app(&app);
    sync_idle_watchers(&app);
    refresh_tray_dynamic_labels(&app);
    let _ = app.emit("plugins-updated", ());
    let _ = app.emit("accounts-updated", ());
    let _ = app.emit("icloud-hme-updated", ());
    let _ = app.emit("cf-temp-mail-updated", ());

    state.emit_log(
        &app,
        "INFO",
        &format!(
            "加密迁移包恢复成功：账号 {} 个，代理 {} 条，分组 {} 个（运行态配置已实时热同步）",
            res.accounts_restored, res.proxies_restored, res.groups_restored
        ),
    );
    Ok(res)
}

#[tauri::command]
fn save_attachment_to_disk(
    state: State<'_, AppState>,
    attachment_id: i64,
    target_path: String,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    let (_, bytes) = state
        .db
        .get_attachment_blob(attachment_id)?
        .ok_or_else(|| "找不到该附件内容或附件过大已被截断".to_string())?;
    fs::write(&target_path, bytes).map_err(|e| format!("保存附件文件失败: {e}"))
}

/// 根据文件字节与元信息构造免落盘附件预览载荷
pub(crate) fn build_attachment_preview_payload(
    filename: String,
    content_type: String,
    size_bytes: usize,
    bytes: &[u8],
) -> AttachmentPreviewPayload {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let lower_name = filename.to_ascii_lowercase();
    let lower_ct = content_type.to_ascii_lowercase();

    // 1. 魔数嗅探安全位图（支持 PNG / JPEG / GIF / WebP / BMP / ICO）
    let sniffed_img = sniff_image_magic(bytes).or_else(|| {
        if bytes.len() >= 4 && &bytes[..2] == b"BM" {
            Some("image/bmp")
        } else if lower_ct.starts_with("image/")
            && !lower_ct.contains("svg")
            && bytes.len() <= 12 * 1024 * 1024
        {
            Some(content_type.as_str())
        } else {
            None
        }
    });
    if let Some(mime) = sniffed_img {
        if bytes.len() <= 12 * 1024 * 1024 {
            let data_url = format!("data:{mime};base64,{}", STANDARD.encode(bytes));
            return AttachmentPreviewPayload {
                kind: "image".to_string(),
                filename,
                content_type: mime.to_string(),
                size_bytes: size_bytes.max(bytes.len()),
                data_url,
                text_content: String::new(),
                truncated: false,
            };
        }
    }

    // 2. 纯文本 / 代码 / 配置 / CSV / JSON / 日志自动编码嗅探预览（最高取前 256 KB）
    let text_exts = [
        ".txt", ".csv", ".tsv", ".json", ".xml", ".md", ".log", ".yaml", ".yml", ".ini", ".conf",
        ".toml", ".html", ".htm", ".eml", ".sql", ".py", ".js", ".ts", ".sh", ".bat", ".ps1",
    ];
    let has_text_ext = text_exts.iter().any(|ext| lower_name.ends_with(ext));
    let sample_len = bytes.len().min(4096);
    let has_nul = bytes[..sample_len].contains(&0);
    if !has_nul
        && (lower_ct.starts_with("text/")
            || lower_ct.contains("json")
            || lower_ct.contains("xml")
            || lower_ct.contains("csv")
            || has_text_ext)
    {
        const MAX_TEXT_PREVIEW: usize = 256 * 1024;
        let truncated = bytes.len() > MAX_TEXT_PREVIEW;
        let slice = &bytes[..bytes.len().min(MAX_TEXT_PREVIEW)];
        let decoded = match std::str::from_utf8(slice) {
            Ok(s) => s.to_string(),
            Err(_) => {
                let (cow, _, _) = encoding_rs::GB18030.decode(slice);
                cow.into_owned()
            }
        };
        return AttachmentPreviewPayload {
            kind: "text".to_string(),
            filename,
            content_type,
            size_bytes: size_bytes.max(bytes.len()),
            data_url: String::new(),
            text_content: decoded,
            truncated,
        };
    }

    AttachmentPreviewPayload {
        kind: "unsupported".to_string(),
        filename,
        content_type,
        size_bytes: size_bytes.max(bytes.len()),
        data_url: String::new(),
        text_content: String::new(),
        truncated: false,
    }
}

/// 附件免落盘内存直读预览（自动识别 PNG/JPG/WebP/GIF 图片与 UTF-8/GB18030 文本/JSON/CSV/日志）
#[tauri::command]
fn preview_attachment_cmd(
    state: State<'_, AppState>,
    attachment_id: i64,
) -> Result<AttachmentPreviewPayload, String> {
    state.ensure_unlocked()?;
    let (filename, content_type, size_bytes, bytes) = state
        .db
        .get_attachment_full(attachment_id)?
        .ok_or_else(|| "找不到该附件内容或附件超过本地内联存储上限".to_string())?;
    Ok(build_attachment_preview_payload(
        filename,
        content_type,
        size_bytes,
        &bytes,
    ))
}

#[tauri::command]
fn export_message_eml(
    state: State<'_, AppState>,
    message_id: i64,
    target_path: String,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    let detail = state
        .db
        .get_message_detail(message_id, &HashMap::new())?
        .ok_or_else(|| "找不到该邮件".to_string())?;
    if !detail.summary.eml_path.is_empty() && Path::new(&detail.summary.eml_path).is_file() {
        fs::copy(&detail.summary.eml_path, &target_path)
            .map_err(|e| format!("导出 EML 原件失败: {e}"))?;
        return Ok(());
    }
    // 若未开启原件落盘，从本地摘要与正文合成标准 RFC5322 EML
    let synthetic = format!(
        "From: {}\r\nTo: {}\r\nSubject: {}\r\nDate: {}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=\"utf-8\"\r\n\r\n{}\r\n",
        detail.summary.sender_display,
        detail.summary.recipients.join(", "),
        detail.summary.subject,
        detail.summary.received_at.unwrap_or_default(),
        detail.text_body
    );
    fs::write(&target_path, synthetic.as_bytes()).map_err(|e| format!("写出 EML 文件失败: {e}"))
}

pub(crate) async fn deliver_single_draft_core(
    db: &Database,
    logger: &AppLogger,
    route_resolver: &RouteResolver,
    acc: EmailAccount,
    draft: &OutgoingDraft,
) -> AccountSendOutcome {
    let aid = acc.account_id.unwrap_or(0);
    if icloud_hme::is_icloud_hme_alias_account(&acc) || cf_temp_mail::is_cf_temp_mail_account(&acc) {
        return AccountSendOutcome {
            account_id: aid,
            email: acc.email,
            status: SendStatus::ValidationError,
            detail: "只收虚拟邮箱账号（iCloud 隐藏别名 / Cloudflare 临时邮）不支持直接作为发件箱发送邮件".to_string(),
        };
    }
    let route = match route_resolver.resolve(db, &acc) {
        Ok(r) => r,
        Err(e) => {
            db.record_audit("send", "proxy_unavailable", &e, Some(aid));
            logger.warn(format!("发件账号 {} 代理不可用: {e}", acc.email));
            return AccountSendOutcome {
                account_id: aid,
                email: acc.email,
                status: SendStatus::NetworkError,
                detail: e,
            };
        }
    };
    let (st, det) = if acc.protocol == ProtocolType::Graph {
        let (g_st, g_det) = send_via_graph(&acc, draft, route.proxy.as_ref()).await;
        if !g_st.is_success()
            && acc.is_microsoft_oauth()
            && matches!(g_st, SendStatus::AuthFailed | SendStatus::Blocked)
            && !g_det.contains("AADSTS70000")
        {
            let smtp_acc = acc.with_outlook_imap_defaults(None);
            let (s_st, s_det) = send_via_smtp(&smtp_acc, draft, route.proxy.as_ref()).await;
            if s_st.is_success() {
                let _ = db.heal_account_transport(aid, &smtp_acc);
                logger.info(format!("{} 发件通道已自动适配自愈为 SMTP OAuth2", acc.email));
                (s_st, format!("{s_det}（已自动适配 SMTP OAuth2 通道）"))
            } else {
                (g_st, format!("Graph ({g_det}) / SMTP ({s_det})"))
            }
        } else {
            (g_st, g_det)
        }
    } else {
        let (s_st, s_det) = send_via_smtp(&acc, draft, route.proxy.as_ref()).await;
        if !s_st.is_success()
            && acc.is_microsoft_oauth()
            && matches!(s_st, SendStatus::AuthFailed | SendStatus::Blocked)
            && !s_det.contains("AADSTS70000")
        {
            let graph_acc = acc.with_outlook_graph_defaults();
            let (g_st, g_det) = send_via_graph(&graph_acc, draft, route.proxy.as_ref()).await;
            if g_st.is_success() {
                (g_st, format!("{g_det}（已通过 Microsoft Graph 通道发送）"))
            } else {
                (s_st, s_det)
            }
        } else {
            (s_st, s_det)
        }
    };
    db.record_audit(
        "send",
        st.as_str(),
        &format!("{} status={} detail={det}", acc.email, st.as_str()),
        Some(aid),
    );
    if st.is_success() && aid > 0 {
        let ent = db.load_enterprise_settings();
        let plain = if !draft.text_body.trim().is_empty() {
            draft.text_body.clone()
        } else {
            html_to_text(&draft.html_body)
        };
        let web_html = if !draft.html_body.trim().is_empty() {
            prepare_email_web_document(&draft.html_body, &HashMap::new(), &HashMap::new())
        } else {
            String::new()
        };
        let mut all_rcpts = Vec::new();
        all_rcpts.extend(draft.to.iter().cloned());
        all_rcpts.extend(draft.cc.iter().cloned());
        all_rcpts.extend(draft.bcc.iter().cloned());
        let matched = extract_matches(
            &format!("{}\n{}", draft.subject, plain),
            &ent.extract_keywords,
            &ent.extract_pattern,
        )
        .unwrap_or_default();
        let action_links =
            crate::mail_parser::extract_action_links(&draft.subject, &plain, &draft.html_body);
        let local_uid = uuid::Uuid::new_v4().to_string();
        let sent_msg = ParsedMailMessage {
            provider_message_id: format!("<local-sent-{local_uid}@maildesk.local>"),
            transport_id: format!("local-sent-{local_uid}"),
            folder: "已发送".to_string(),
            subject: draft.subject.clone(),
            sender: acc.email.clone(),
            sender_name: acc.email.clone(),
            recipients: all_rcpts,
            catch_all_recipient: String::new(),
            received_at: Some(chrono::Utc::now().to_rfc3339()),
            text_body: plain,
            html_body: draft.html_body.clone(),
            web_html_body: web_html,
            matched_values: matched,
            action_links,
            attachments: Vec::new(),
            raw_eml: Vec::new(),
            eml_path: String::new(),
        };
        let _ = db.save_local_sent_message_and_mark_read(aid, &sent_msg);
    }
    AccountSendOutcome {
        account_id: aid,
        email: acc.email,
        status: st,
        detail: det,
    }
}

async fn deliver_single_draft_for_account(
    app: &AppHandle,
    state: &AppState,
    acc: EmailAccount,
    draft: &OutgoingDraft,
) -> AccountSendOutcome {
    let outcome = deliver_single_draft_core(
        &state.db,
        &state.logger,
        &state.route_resolver,
        acc,
        draft,
    )
    .await;
    state.emit_log(
        app,
        "INFO",
        &format!("发件 {} -> {}", outcome.email, outcome.detail),
    );
    outcome
}

#[tauri::command]
async fn send_mail_batch(
    app: AppHandle,
    state: State<'_, AppState>,
    account_ids: Vec<i64>,
    draft: OutgoingDraft,
    confirmed: bool,
) -> Result<Vec<AccountSendOutcome>, String> {
    state.ensure_unlocked()?;
    if !confirmed {
        return Err("发送邮件前必须确认发件操作".to_string());
    }
    if account_ids.is_empty() {
        return Err("请至少选择一个发件邮箱账号".to_string());
    }
    let mut valid_accounts = Vec::with_capacity(account_ids.len());
    for aid in account_ids {
        let Some(acc) = state.db.get_account(aid)? else {
            continue;
        };
        if icloud_hme::is_icloud_hme_alias_account(&acc) || cf_temp_mail::is_cf_temp_mail_account(&acc) {
            return Err(format!(
                "账号 {} 为只收虚拟邮箱账号，仅用于收信接码，不支持直接发信",
                acc.email
            ));
        }
        valid_accounts.push(acc);
    }
    let mut outcomes = Vec::with_capacity(valid_accounts.len());
    for acc in valid_accounts {
        outcomes.push(deliver_single_draft_for_account(&app, &state, acc, &draft).await);
    }
    Ok(outcomes)
}

#[tauri::command]
fn stop_mail_merge_cmd(state: State<'_, AppState>) -> Result<(), String> {
    state.mail_merge_cancel.store(true, Ordering::SeqCst);
    Ok(())
}

/// 多发件箱轮换投递 + CSV 变量宏替换 + 随机间隔节流批量发信
#[tauri::command]
async fn send_mail_merge_batch_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    request: MailMergeBatchRequest,
) -> Result<MailMergeBatchOutcome, String> {
    state.ensure_unlocked()?;
    state.mail_merge_cancel.store(false, Ordering::SeqCst);
    if request.sender_account_ids.is_empty() {
        return Err("请至少选择一个发件邮箱账号".to_string());
    }
    if request.recipients.is_empty() {
        return Err("收件人列表不能为空".to_string());
    }
    if request.recipients.len() > 2000 {
        return Err("单批次最多支持 2000 行收件人变量投递".to_string());
    }

    let mut senders = Vec::new();
    for aid in &request.sender_account_ids {
        if let Some(acc) = state.db.get_account(*aid)? {
            if icloud_hme::is_icloud_hme_alias_account(&acc) || cf_temp_mail::is_cf_temp_mail_account(&acc) {
                return Err(format!(
                    "账号 {} 为只收虚拟邮箱账号，仅用于收信接码，不支持轮换群发投递",
                    acc.email
                ));
            }
            senders.push(acc);
        }
    }
    if senders.is_empty() {
        return Err("未找到可用的发件邮箱账号".to_string());
    }

    let min_d = request.min_delay_sec.min(120) as f64;
    let max_d = (request.max_delay_sec.min(300) as f64).max(min_d);
    let total = request.recipients.len();
    let mut items = Vec::with_capacity(total);
    let mut succeeded = 0usize;
    let mut failed = 0usize;
    let mut cancelled = false;

    'merge_loop: for (idx, row) in request.recipients.iter().enumerate() {
        if state.mail_merge_cancel.load(Ordering::SeqCst) {
            cancelled = true;
            break 'merge_loop;
        }
        let to_addr = row.to.trim();
        if to_addr.is_empty() || !to_addr.contains('@') {
            failed += 1;
            items.push(AccountSendOutcome {
                account_id: 0,
                email: to_addr.to_string(),
                status: SendStatus::ValidationError,
                detail: format!("第 {} 行收件人地址无效", idx + 1),
            });
            continue;
        }
        let sender = senders[idx % senders.len()].clone();
        let sender_email = sender.email.clone();
        let rendered_subject = render_mail_merge_template(&request.subject_template, row);
        let rendered_text = render_mail_merge_template(&request.text_template, row);
        let rendered_html = if request.html_template.trim().is_empty() {
            String::new()
        } else {
            render_mail_merge_template(&request.html_template, row)
        };

        let draft = OutgoingDraft {
            to: vec![to_addr.to_string()],
            cc: Vec::new(),
            bcc: Vec::new(),
            reply_to: request.reply_to.clone(),
            importance: request.importance.clone(),
            subject: rendered_subject,
            text_body: rendered_text,
            html_body: rendered_html,
            attachments: request.attachments.clone(),
        };

        let mut outcome = deliver_single_draft_for_account(&app, &state, sender, &draft).await;
        outcome.detail = format!("→ {to_addr}: {}", outcome.detail);
        if outcome.status.is_success() {
            succeeded += 1;
        } else {
            failed += 1;
        }
        items.push(outcome);

        let completed = items.len();
        let is_last = completed == total;
        let _ = app.emit(
            "mail-merge-progress",
            MailMergeProgressEvent {
                completed,
                total,
                succeeded,
                failed,
                current_to: to_addr.to_string(),
                sender_email,
                finished: is_last,
            },
        );

        if state.mail_merge_cancel.load(Ordering::SeqCst) {
            if !is_last {
                cancelled = true;
            }
            break 'merge_loop;
        }

        if !is_last && max_d > 0.0 {
            let sleep_secs = if (max_d - min_d).abs() < f64::EPSILON {
                min_d
            } else {
                use rand::Rng;
                rand::thread_rng().gen_range(min_d..=max_d)
            };
            let mut remaining_ms = (sleep_secs * 1000.0).round().max(0.0) as u64;
            while remaining_ms > 0 {
                if state.mail_merge_cancel.load(Ordering::SeqCst) {
                    cancelled = true;
                    break 'merge_loop;
                }
                let step_ms = remaining_ms.min(150);
                tokio::time::sleep(Duration::from_millis(step_ms)).await;
                remaining_ms = remaining_ms.saturating_sub(step_ms);
            }
            if state.mail_merge_cancel.load(Ordering::SeqCst) {
                cancelled = true;
                break 'merge_loop;
            }
        }
    }

    if cancelled {
        let _ = app.emit(
            "mail-merge-progress",
            MailMergeProgressEvent {
                completed: items.len(),
                total,
                succeeded,
                failed,
                current_to: String::new(),
                sender_email: String::new(),
                finished: true,
            },
        );
    }

    Ok(MailMergeBatchOutcome {
        total: items.len(),
        succeeded,
        failed,
        items,
    })
}

#[tauri::command]
async fn probe_account_smtp(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: i64,
    confirmed_owned_target: bool,
) -> Result<AccountSendOutcome, String> {
    state.ensure_unlocked()?;
    let acc = state
        .db
        .get_account(account_id)?
        .ok_or_else(|| "找不到该邮箱账号".to_string())?;
    if icloud_hme::is_icloud_hme_alias_account(&acc) || cf_temp_mail::is_cf_temp_mail_account(&acc) {
        return Err("只收虚拟邮箱账号不支持 SMTP 发件探测".to_string());
    }
    let route = state.route_resolver.resolve(&state.db, &acc)?;
    let (st, det) = send_smtp_probe(
        &acc,
        &acc.email,
        confirmed_owned_target,
        route.proxy.as_ref(),
    )
    .await;
    state
        .db
        .record_audit("smtp_probe", st.as_str(), &det, Some(account_id));
    state.emit_log(&app, "INFO", &format!("SMTP 自检 {} -> {det}", acc.email));
    Ok(AccountSendOutcome {
        account_id,
        email: acc.email,
        status: st,
        detail: det,
    })
}

#[tauri::command]
async fn discover_account_server(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<String, String> {
    state.ensure_unlocked()?;
    let acc = state
        .db
        .get_account(account_id)?
        .ok_or_else(|| "找不到该邮箱账号".to_string())?;
    if icloud_hme::is_icloud_hme_alias_account(&acc) || cf_temp_mail::is_cf_temp_mail_account(&acc) {
        return Err("该虚拟邮箱账号通过云端 Web API 免 IMAP 直连同步，无需探测 IMAP 服务器".to_string());
    }
    let route = state.route_resolver.resolve(&state.db, &acc)?;
    let (host, port, sec) = discover_custom_imap(&acc, route.proxy.as_ref()).await?;
    state
        .db
        .update_account_connection(account_id, &host, port, sec, ProtocolType::Imap)?;
    let msg = format!("探测成功：{host}:{port} ({})", sec.as_str());
    state.emit_log(&app, "INFO", &format!("{} -> {msg}", acc.email));
    Ok(msg)
}

#[tauri::command]
fn copy_account_totp(state: State<'_, AppState>, account_id: i64) -> Result<String, String> {
    state.ensure_unlocked()?;
    let acc = state
        .db
        .get_account(account_id)?
        .ok_or_else(|| "找不到该账号".to_string())?;
    if acc.totp_secret.trim().is_empty() {
        return Err("该账号未配置 2FA TOTP 密钥".to_string());
    }
    copy_totp_with_auto_clear(&acc.totp_secret)
}

#[tauri::command]
fn get_accounts_totp_previews(
    state: State<'_, AppState>,
    account_ids: Vec<i64>,
) -> Result<HashMap<i64, TotpLivePreview>, String> {
    state.ensure_unlocked()?;
    let want: HashSet<i64> = account_ids.into_iter().filter(|&id| id > 0).collect();
    let accounts = state.db.list_accounts()?;
    let mut out = HashMap::new();
    for acc in accounts {
        let Some(aid) = acc.account_id else {
            continue;
        };
        if !want.is_empty() && !want.contains(&aid) {
            continue;
        }
        if acc.totp_secret.trim().is_empty() {
            continue;
        }
        if let Ok(preview) = enterprise::generate_totp_preview(&acc.totp_secret) {
            out.insert(aid, preview);
        }
    }
    Ok(out)
}

#[tauri::command]
fn inspect_local_files_for_attachment(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<Vec<OutgoingAttachment>, String> {
    state.ensure_unlocked()?;
    const MAX_ATTACH_BYTES: u64 = 20 * 1024 * 1024;
    let mut out = Vec::new();
    for raw_p in paths {
        let p = Path::new(raw_p.trim());
        if !p.is_file() {
            continue;
        }
        let meta = fs::metadata(p).map_err(|e| format!("读取附件元数据失败: {e}"))?;
        if meta.len() > MAX_ATTACH_BYTES {
            return Err(format!(
                "文件 {} 大小超过 20 MB 单附件限制",
                p.file_name().and_then(|s| s.to_str()).unwrap_or("附件")
            ));
        }
        let filename = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("attachment.bin")
            .to_string();
        let ext = p
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let content_type = match ext.as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "svg" => "image/svg+xml",
            "pdf" => "application/pdf",
            "txt" | "log" | "md" => "text/plain",
            "csv" => "text/csv",
            "json" => "application/json",
            "zip" => "application/zip",
            "eml" => "message/rfc822",
            "html" | "htm" => "text/html",
            "doc" => "application/msword",
            "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "xls" => "application/vnd.ms-excel",
            "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            _ => "application/octet-stream",
        }
        .to_string();
        out.push(OutgoingAttachment {
            filename,
            content_type,
            path: p.to_string_lossy().into_owned(),
            content_base64: String::new(),
            size: meta.len() as usize,
        });
    }
    Ok(out)
}

#[tauri::command]
fn open_account_webmail(state: State<'_, AppState>, account_id: i64) -> Result<String, String> {
    state.ensure_unlocked()?;
    let acc = state
        .db
        .get_account(account_id)?
        .ok_or_else(|| "找不到该账号".to_string())?;
    let url = if acc.host.trim().eq_ignore_ascii_case("icloud.com.cn") {
        "https://www.icloud.com.cn/mail/"
    } else {
        official_webmail_url(&acc.email)
            .ok_or_else(|| "该邮箱服务商暂无预置的官方登录页地址".to_string())?
    };
    open::that(url).map_err(|e| format!("打开系统浏览器失败: {e}"))?;
    Ok(url.to_string())
}

#[tauri::command]
fn open_external_url(state: State<'_, AppState>, url: String) -> Result<(), String> {
    state.ensure_unlocked()?;
    let parsed = url::Url::parse(url.trim()).map_err(|_| "链接地址格式无效".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https" | "mailto") {
        return Err("安全策略仅允许在外部打开 http/https/mailto 链接".to_string());
    }
    open::that(parsed.as_str()).map_err(|e| format!("打开链接失败: {e}"))
}

#[tauri::command]
async fn run_outlook_security_audit(
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<SecurityAuditOutcome, String> {
    state.ensure_unlocked()?;
    let acc = state
        .db
        .get_account(account_id)?
        .ok_or_else(|| "找不到该账号".to_string())?;
    let route = state.route_resolver.resolve(&state.db, &acc)?;
    let out = audit_outlook_security_rules(&acc, route.proxy.as_ref()).await;
    state
        .db
        .record_audit("security_audit", &out.kind, &out.message, Some(account_id));
    Ok(out)
}

#[tauri::command]
async fn start_outlook_reauth(
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<DeviceCodeChallenge, String> {
    state.ensure_unlocked()?;
    let acc = state
        .db
        .get_account(account_id)?
        .ok_or_else(|| "找不到该账号".to_string())?;
    let route = state.route_resolver.resolve(&state.db, &acc)?;
    start_microsoft_device_code(&acc, route.proxy.as_ref()).await
}

#[tauri::command]
async fn poll_outlook_reauth(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: i64,
    device_code: String,
) -> Result<bool, String> {
    state.ensure_unlocked()?;
    let acc = state
        .db
        .get_account(account_id)?
        .ok_or_else(|| "找不到该账号".to_string())?;
    let route = state.route_resolver.resolve(&state.db, &acc)?;
    if let Some(new_rt) =
        poll_microsoft_device_code_once(&acc, &device_code, route.proxy.as_ref()).await?
    {
        state.db.update_refresh_token(account_id, &new_rt)?;
        invalidate_cached_oauth_token(Some(account_id), &acc.email);
        sync_idle_watchers(&app);
        state.emit_log(&app, "INFO", &format!("{} 已完成 Microsoft 设备码重授权", acc.email));
        Ok(true)
    } else {
        Ok(false)
    }
}

#[tauri::command]
async fn authorize_oauth_isolated_webview_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    provider: String,
    client_id: Option<String>,
    tenant: Option<String>,
    proxy_id: Option<i64>,
    account_id: Option<i64>,
    email_hint: Option<String>,
) -> Result<OAuthAuthorizationOutcome, String> {
    state.ensure_unlocked()?;
    outlook_helper::authorize_oauth_isolated_webview(
        app,
        &provider,
        &client_id.unwrap_or_default(),
        &tenant.unwrap_or_default(),
        proxy_id,
        account_id,
        email_hint,
    )
    .await
}

#[tauri::command]
async fn open_outlook_web_assistant_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: i64,
    mode: String,
    preset_value: Option<String>,
) -> Result<String, String> {
    state.ensure_unlocked()?;
    outlook_helper::open_outlook_maintenance_webview(app, account_id, &mode, preset_value).await
}

#[tauri::command]
async fn rescue_junk_to_inbox_now_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    let acc = state
        .db
        .get_account(account_id)?
        .ok_or_else(|| "找不到该邮箱账号".to_string())?;
    if icloud_hme::is_icloud_hme_alias_account(&acc) || cf_temp_mail::is_cf_temp_mail_account(&acc) {
        return Err("该虚拟邮箱账号不支持远端垃圾箱搬移操作".to_string());
    }
    let route = state.route_resolver.resolve(&state.db, &acc)?;
    let moved = match acc.protocol {
        ProtocolType::Graph => {
            match rescue_graph_junk_to_inbox_now(&acc, route.proxy.as_ref()).await {
                Ok(n) => n,
                Err(graph_err)
                    if acc.is_microsoft_oauth()
                        && is_outlook_oauth_protocol_mismatch(&graph_err) =>
                {
                    let imap_acc = acc.with_outlook_imap_defaults(None);
                    rescue_imap_junk_to_inbox_now(&imap_acc, route.proxy.as_ref()).await?
                }
                Err(e) => return Err(e),
            }
        }
        ProtocolType::Imap => {
            match rescue_imap_junk_to_inbox_now(&acc, route.proxy.as_ref()).await {
                Ok(n) => n,
                Err(imap_err)
                    if acc.is_microsoft_oauth()
                        && is_outlook_oauth_protocol_mismatch(&imap_err) =>
                {
                    let graph_acc = acc.with_outlook_graph_defaults();
                    rescue_graph_junk_to_inbox_now(&graph_acc, route.proxy.as_ref()).await?
                }
                Err(e) => return Err(e),
            }
        }
        ProtocolType::Pop3 => {
            return Err("POP3 协议不支持服务端垃圾箱转移，请使用 Graph 或 IMAP 协议".to_string());
        }
    };

    let local_migrated = state
        .db
        .migrate_local_junk_messages_to_inbox(account_id)
        .unwrap_or(0);
    if moved > 0 || local_migrated > 0 {
        refresh_tray_dynamic_labels(&app);
        let _ = app.emit("local-api-mutated", ());
    }

    let effective_count = moved.max(local_migrated);
    state.emit_log(
        &app,
        "INFO",
        &format!(
            "{} 已将 {effective_count} 封垃圾箱邮件转移回收件箱（远端 {moved} 封，本地归并 {local_migrated} 封）",
            acc.email
        ),
    );
    Ok(effective_count)
}

#[tauri::command]
async fn list_outlook_server_rules_cmd(
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<OutlookRulesSnapshot, String> {
    state.ensure_unlocked()?;
    let acc = state
        .db
        .get_account(account_id)?
        .ok_or_else(|| "找不到该邮箱账号".to_string())?;
    let route = state.route_resolver.resolve(&state.db, &acc)?;
    let graph_acc = if acc.protocol == ProtocolType::Graph {
        acc
    } else {
        acc.with_outlook_graph_defaults()
    };
    Ok( list_outlook_server_rules(&graph_acc, route.proxy.as_ref()).await )
}

#[tauri::command]
async fn create_outlook_server_rule_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: i64,
    request: CreateOutlookServerRuleRequest,
) -> Result<OutlookServerRule, String> {
    state.ensure_unlocked()?;
    let acc = state
        .db
        .get_account(account_id)?
        .ok_or_else(|| "找不到该邮箱账号".to_string())?;
    let route = state.route_resolver.resolve(&state.db, &acc)?;
    let graph_acc = if acc.protocol == ProtocolType::Graph {
        acc.clone()
    } else {
        acc.with_outlook_graph_defaults()
    };
    let created = create_outlook_server_rule(&graph_acc, &request, route.proxy.as_ref()).await?;
    state.db.record_audit(
        "outlook_create_rule",
        "success",
        &format!("{} 新建云端规则 {}", acc.email, created.display_name),
        Some(account_id),
    );
    state.emit_log(
        &app,
        "INFO",
        &format!("{} 已创建微软云端收件箱规则「{}」", acc.email, created.display_name),
    );
    Ok(created)
}

#[tauri::command]
async fn batch_create_outlook_server_rule_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_ids: Vec<i64>,
    request: CreateOutlookServerRuleRequest,
) -> Result<BatchOutlookRuleOutcome, String> {
    state.ensure_unlocked()?;
    if account_ids.is_empty() {
        return Err("请至少选择 1 个 Outlook 账号".to_string());
    }
    let total = account_ids.len();
    let mut succeeded = 0usize;
    let mut failed = 0usize;
    let mut errors = Vec::new();

    for aid in account_ids {
        let Ok(Some(acc)) = state.db.get_account(aid) else {
            failed += 1;
            continue;
        };
        let route = match state.route_resolver.resolve(&state.db, &acc) {
            Ok(r) => r,
            Err(e) => {
                failed += 1;
                errors.push(format!("{}: {e}", acc.email));
                continue;
            }
        };
        let graph_acc = if acc.protocol == ProtocolType::Graph {
            acc.clone()
        } else {
            acc.with_outlook_graph_defaults()
        };
        match create_outlook_server_rule(&graph_acc, &request, route.proxy.as_ref()).await {
            Ok(_) => {
                succeeded += 1;
                state.db.record_audit(
                    "outlook_batch_rule",
                    "success",
                    &format!("{} 批量部署云端规则 {}", acc.email, request.display_name),
                    Some(aid),
                );
            }
            Err(e) => {
                failed += 1;
                errors.push(format!("{}: {e}", acc.email));
            }
        }
    }

    state.emit_log(
        &app,
        "INFO",
        &format!("批量下发 Outlook 云端规则完成：成功 {succeeded}/{total}，失败 {failed}"),
    );
    Ok(BatchOutlookRuleOutcome {
        total,
        succeeded,
        failed,
        details: errors,
    })
}

#[tauri::command]
async fn delete_outlook_server_rule_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: i64,
    rule_id: String,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    let acc = state
        .db
        .get_account(account_id)?
        .ok_or_else(|| "找不到该邮箱账号".to_string())?;
    let route = state.route_resolver.resolve(&state.db, &acc)?;
    let graph_acc = if acc.protocol == ProtocolType::Graph {
        acc.clone()
    } else {
        acc.with_outlook_graph_defaults()
    };
    delete_outlook_server_rule(&graph_acc, &rule_id, route.proxy.as_ref()).await?;
    state.db.record_audit(
        "outlook_delete_rule",
        "success",
        &format!("{} 已删除云端规则 {}", acc.email, rule_id),
        Some(account_id),
    );
    state.emit_log(
        &app,
        "INFO",
        &format!("{} 已删除云端收件箱规则 ({rule_id})", acc.email),
    );
    Ok(())
}

#[tauri::command]
async fn purge_risky_outlook_rules_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    let acc = state
        .db
        .get_account(account_id)?
        .ok_or_else(|| "找不到该邮箱账号".to_string())?;
    let route = state.route_resolver.resolve(&state.db, &acc)?;
    let graph_acc = if acc.protocol == ProtocolType::Graph {
        acc.clone()
    } else {
        acc.with_outlook_graph_defaults()
    };
    let snap = list_outlook_server_rules(&graph_acc, route.proxy.as_ref()).await;
    if snap.kind != "ok" {
        return Err(snap.message);
    }
    let mut removed = 0usize;
    for r in snap
        .rules
        .into_iter()
        .filter(|r| r.is_risky && !r.rule_id.is_empty())
    {
        if delete_outlook_server_rule(&graph_acc, &r.rule_id, route.proxy.as_ref())
            .await
            .is_ok()
        {
            removed += 1;
        }
    }
    state.db.record_audit(
        "outlook_purge_risky_rules",
        "success",
        &format!("{} 一键清除高危云端转发/删信规则 {removed} 条", acc.email),
        Some(account_id),
    );
    state.emit_log(
        &app,
        "INFO",
        &format!("{} 已一键清除 {removed} 条高危云端转发/静默删信规则", acc.email),
    );
    Ok(removed)
}

#[tauri::command]
async fn translate_message_body(
    state: State<'_, AppState>,
    text: String,
    target_language: String,
) -> Result<String, String> {
    state.ensure_unlocked()?;
    let settings = state.db.load_enterprise_settings();
    let proxy = if settings.proxy_fetch_enabled {
        state
            .db
            .list_proxies()
            .ok()
            .and_then(|list| list.into_iter().find(|p| p.enabled))
    } else {
        None
    };
    translate_email_text(&text, &target_language, proxy.as_ref()).await
}

#[tauri::command]
async fn translate_segments_batch(
    state: State<'_, AppState>,
    segments: Vec<String>,
    target_language: String,
) -> Result<Vec<String>, String> {
    state.ensure_unlocked()?;
    let settings = state.db.load_enterprise_settings();
    let proxy = if settings.proxy_fetch_enabled {
        state
            .db
            .list_proxies()
            .ok()
            .and_then(|list| list.into_iter().find(|p| p.enabled))
    } else {
        None
    };
    enterprise::translate_email_segments_batch(&segments, &target_language, proxy.as_ref()).await
}

#[tauri::command]
async fn run_content_filter(
    state: State<'_, AppState>,
    query: String,
    mode: String,
    account_id: Option<i64>,
    folder_scope: Option<String>,
) -> Result<Vec<ContentFilterHit>, String> {
    state.ensure_unlocked()?;
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || {
        filter_messages_content(&db, &query, &mode, account_id, folder_scope.as_deref())
    })
    .await
    .map_err(|e| format!("后台内容筛选任务异常: {e}"))?
}

#[tauri::command]
async fn run_advanced_content_filter_cmd(
    state: State<'_, AppState>,
    request: AdvancedFilterRequest,
) -> Result<Vec<ContentFilterHit>, String> {
    state.ensure_unlocked()?;
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || filter_messages_advanced(&db, &request))
        .await
        .map_err(|e| format!("后台高级内容筛选任务异常: {e}"))?
}

#[tauri::command]
async fn batch_export_attachments_cmd(
    state: State<'_, AppState>,
    message_ids: Vec<i64>,
    target_dir: String,
) -> Result<BatchAttachmentExportOutcome, String> {
    state.ensure_unlocked()?;
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || {
        export_matched_attachments_to_dir(&db, &message_ids, Path::new(&target_dir))
    })
    .await
    .map_err(|e| format!("后台批量导出附件任务异常: {e}"))?
}

#[tauri::command]
async fn export_messages_html_archive_cmd(
    state: State<'_, AppState>,
    message_ids: Vec<i64>,
    target_dir: String,
) -> Result<BatchAttachmentExportOutcome, String> {
    state.ensure_unlocked()?;
    let db = state.db.clone();
    tokio::task::spawn_blocking(move || {
        export_messages_html_archive_to_dir(&db, &message_ids, Path::new(&target_dir))
    })
    .await
    .map_err(|e| format!("后台导出邮件 HTML 归档任务异常: {e}"))?
}

#[tauri::command]
async fn batch_visit_action_links_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    urls: Vec<String>,
    use_proxy: bool,
) -> Result<BatchLinkVisitOutcome, String> {
    state.ensure_unlocked()?;
    let proxy = if use_proxy {
        state
            .db
            .list_proxies()
            .ok()
            .and_then(|list| list.into_iter().find(|p| p.enabled))
    } else {
        None
    };
    let out = batch_visit_action_links(&urls, proxy.as_ref()).await;
    state.emit_log(
        &app,
        "INFO",
        &format!(
            "批量静默请求验证/激活链接完成：成功 {} / {}",
            out.succeeded, out.total
        ),
    );
    Ok(out)
}

#[tauri::command]
fn export_content_filter_hits(
    state: State<'_, AppState>,
    path: String,
    format: String,
    hits: Vec<ContentFilterHit>,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    if format == "txt" {
        let tsv = format_filter_hits_tsv(&hits);
        fs::write(&path, tsv.as_bytes()).map_err(|e| format!("写入 TXT 失败: {e}"))
    } else {
        write_filter_hits_csv(Path::new(&path), &hits)
    }
}

#[tauri::command]
async fn export_data_bundle(
    state: State<'_, AppState>,
    kind: String, // "accounts_csv" | "accounts_txt" | "messages_csv" | "audit_zip"
    path: String,
    account_id: Option<i64>,
    account_ids: Option<Vec<i64>>,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    let db = state.db.clone();
    let paths = state.paths.clone();
    let logger = state.logger.clone();
    tokio::task::spawn_blocking(move || {
        let p = Path::new(&path);
        let hme_active = plugins::is_icloud_hme_plugin_active(&db, &paths);
        let cf_active = plugins::is_cf_temp_mail_plugin_active(&db, &paths);
        let filter_selected = |list: Vec<EmailAccount>| -> Vec<EmailAccount> {
            let visible: Vec<EmailAccount> = list
                .into_iter()
                .filter(|a| is_account_visible_with_plugins(a, hme_active, cf_active))
                .collect();
            if let Some(ref ids) = account_ids {
                if !ids.is_empty() {
                    let id_set: HashSet<i64> = ids.iter().copied().collect();
                    return visible
                        .into_iter()
                        .filter(|a| a.account_id.map(|id| id_set.contains(&id)).unwrap_or(false))
                        .collect();
                }
            }
            visible
        };
        match kind.as_str() {
            "accounts_csv" => {
                let accounts = filter_selected(db.list_accounts()?);
                export_accounts_csv_file(p, &accounts)
            }
            "accounts_txt" => {
                let accounts = filter_selected(db.list_accounts()?);
                export_accounts_txt_file(p, &accounts)
            }
            "messages_csv" => {
                let msgs =
                    db.list_messages_with_plugins(account_id, 5000, hme_active, cf_active)?;
                export_messages_csv_file(p, &msgs)
            }
            "audit_zip" => export_audit_report_zip(p, &db, &logger),
            _ => Err("不支持的导出类型".to_string()),
        }
    })
    .await
    .map_err(|e| format!("后台导出数据包任务异常: {e}"))?
}

/// 按模板与自定义分隔符格式化一组账号的明文凭据清单（自动对 iCloud HME 虚拟账号屏蔽内部 `hme_` `client_id` 并消除空尾部分隔符）
pub(crate) fn format_accounts_export_lines(
    list: &[EmailAccount],
    template: &str,
    custom_separator: Option<&str>,
) -> String {
    let sep = custom_separator
        .filter(|s| !s.is_empty())
        .unwrap_or("----");
    let mut lines: Vec<String> = Vec::with_capacity(list.len() + 1);
    if template == "tsv_excel" {
        lines.push("邮箱账号\t密码/授权码\t2FA密钥\tClientID\tRefreshToken\t服务商\t备注".to_string());
    }

    for a in list {
        let is_hme = icloud_hme::is_icloud_hme_alias_account(a)
            || cf_temp_mail::is_cf_temp_mail_account(a);
        let email = a.email.trim();
        let sec = if is_hme { "" } else { a.secret.trim() };
        let cid = if is_hme { "" } else { a.client_id.trim() };
        let rt = if is_hme { "" } else { a.refresh_token.trim() };
        let totp = if is_hme { "" } else { a.totp_secret.trim() };
        let note = a.note.trim().replace(['\r', '\n', '\t'], " ");
        let line = match template {
            "email_secret_colon" => {
                let cred = if !sec.is_empty() { sec } else { rt };
                if is_hme || cred.is_empty() {
                    email.to_string()
                } else {
                    format!("{email}:{cred}")
                }
            }
            "email_secret_dash" => {
                let cred = if !sec.is_empty() { sec } else { rt };
                if is_hme || cred.is_empty() {
                    email.to_string()
                } else {
                    format!("{email}{sep}{cred}")
                }
            }
            "oauth_only" => {
                if !cid.is_empty() && !rt.is_empty() {
                    format!("{email}{sep}{cid}{sep}{rt}")
                } else if is_hme || sec.is_empty() {
                    email.to_string()
                } else {
                    format!("{email}{sep}{sec}")
                }
            }
            "with_2fa_note" => {
                if is_hme {
                    if note.is_empty() {
                        email.to_string()
                    } else {
                        format!("{email}{sep}{note}")
                    }
                } else {
                    let mut cols = vec![email.to_string(), sec.to_string()];
                    if !totp.is_empty() || !cid.is_empty() || !rt.is_empty() || !note.is_empty() {
                        cols.push(totp.to_string());
                    }
                    if !cid.is_empty() || !rt.is_empty() || !note.is_empty() {
                        cols.push(cid.to_string());
                        cols.push(rt.to_string());
                    }
                    if !note.is_empty() {
                        cols.push(note);
                    }
                    cols.join(sep)
                }
            }
            "tsv_excel" => {
                format!(
                    "{email}\t{sec}\t{totp}\t{cid}\t{rt}\t{}\t{note}",
                    a.provider.trim()
                )
            }
            _ => {
                if is_hme {
                    email.to_string()
                } else {
                    let mut cols = vec![email.to_string()];
                    if !cid.is_empty() && !rt.is_empty() {
                        if !sec.is_empty() {
                            cols.push(sec.to_string());
                        }
                        cols.push(cid.to_string());
                        cols.push(rt.to_string());
                        if !totp.is_empty() {
                            cols.push(totp.to_string());
                        }
                    } else if !sec.is_empty() || !totp.is_empty() {
                        cols.push(sec.to_string());
                        if a.provider == "custom" && !a.host.trim().is_empty() && a.port > 0 {
                            cols.push(a.host.trim().to_string());
                            cols.push(a.port.to_string());
                        }
                        if !totp.is_empty() {
                            if cols.len() == 2 && !a.host.trim().is_empty() && a.port > 0 {
                                cols.push(a.host.trim().to_string());
                                cols.push(a.port.to_string());
                            }
                            cols.push(totp.to_string());
                        }
                    }
                    cols.join(sep)
                }
            }
        };
        lines.push(line);
    }
    lines.join("\n")
}

/// 按自定义模板与分隔符在内存中渲染选中账号的明文凭据清单（供免存盘一键复制或实时预览另存为）
#[tauri::command]
fn render_accounts_export_cmd(
    state: State<'_, AppState>,
    account_ids: Option<Vec<i64>>,
    template: String,
    custom_separator: Option<String>,
) -> Result<String, String> {
    state.ensure_unlocked()?;
    let hme_active = plugins::is_icloud_hme_plugin_active(&state.db, &state.paths);
    let cf_active = plugins::is_cf_temp_mail_plugin_active(&state.db, &state.paths);
    let all: Vec<EmailAccount> = state
        .db
        .list_accounts()?
        .into_iter()
        .filter(|a| is_account_visible_with_plugins(a, hme_active, cf_active))
        .collect();
    let list: Vec<EmailAccount> = match account_ids {
        Some(ref ids) if !ids.is_empty() => {
            let id_set: HashSet<i64> = ids.iter().copied().collect();
            all.into_iter()
                .filter(|a| a.account_id.map(|id| id_set.contains(&id)).unwrap_or(false))
                .collect()
        }
        _ => all,
    };

    Ok(format_accounts_export_lines(
        &list,
        &template,
        custom_separator.as_deref(),
    ))
}

#[tauri::command]
fn save_rendered_export_file_cmd(
    state: State<'_, AppState>,
    path: String,
    content: String,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    fs::write(&path, content.as_bytes()).map_err(|e| format!("写入导出文件失败: {e}"))
}

// ======================== 代理、Webhook、自动化规则与系统设置 ========================

#[tauri::command]
fn list_proxies(state: State<'_, AppState>) -> Result<Vec<ProxyConfig>, String> {
    state.ensure_unlocked()?;
    Ok(state
        .db
        .list_proxies()?
        .into_iter()
        .map(ProxyConfig::without_secret)
        .collect())
}

#[tauri::command]
fn add_single_proxy(state: State<'_, AppState>, proxy: ProxyConfig) -> Result<i64, String> {
    state.ensure_unlocked()?;
    state.db.add_proxy(&proxy)
}

#[tauri::command]
async fn import_proxies_batch(
    state: State<'_, AppState>,
    text: String,
    proxy_type: ProxyType,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    let db = state.db.clone();
    let rr = state.route_resolver.clone();
    tokio::task::spawn_blocking(move || {
        let parsed = parse_proxy_lines(&text, proxy_type)?;
        let added = db.add_proxies_batch(&parsed)?;
        rr.reset_ip_loads();
        Ok(added)
    })
    .await
    .map_err(|e| format!("后台批量导入代理任务异常: {e}"))?
}

/// 在设置面板尚未点击底部“保存全部设置”前，即时校验并同步当前表单中的前置代理开关与地址
fn sync_live_upstream_proxy_override(
    db: &Database,
    upstream_enabled: Option<bool>,
    upstream_url: Option<String>,
) -> Result<(), String> {
    let Some(en) = upstream_enabled else {
        return Ok(());
    };
    let raw_url = upstream_url.unwrap_or_default();
    let trimmed = raw_url.trim().to_string();
    if en {
        if trimmed.is_empty() {
            return Err(
                "开启前置中转代理时，请先填写前置代理地址（例如 socks5://127.0.0.1:7890）"
                    .to_string(),
            );
        }
        if parse_single_proxy_spec(&trimmed, ProxyType::Socks5).is_none() {
            return Err(
                "前置中转代理格式无效，请使用 socks5://IP:端口、http://IP:端口 或 IP:端口:账号:密码"
                    .to_string(),
            );
        }
    }
    set_global_upstream_proxy(en, &trimmed);
    let mut ent = db.load_enterprise_settings();
    if ent.upstream_proxy_enabled != en || ent.upstream_proxy_url != trimmed {
        ent.upstream_proxy_enabled = en;
        ent.upstream_proxy_url = trimmed;
        let _ = db.save_enterprise_settings(&ent);
    }
    Ok(())
}

#[tauri::command]
async fn fetch_proxies_from_api_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    api_url: String,
    proxy_type: ProxyType,
    replace_pool: bool,
    upstream_enabled: Option<bool>,
    upstream_url: Option<String>,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    sync_live_upstream_proxy_override(&state.db, upstream_enabled, upstream_url)?;
    let list = fetch_proxies_from_remote_api(&api_url, proxy_type).await?;
    if replace_pool {
        let _ = state.db.clear_unbound_pool_proxies();
    }
    let mut added = 0usize;
    for p in &list {
        if state.db.add_proxy(p).is_ok() {
            added += 1;
        }
    }
    state.route_resolver.reset_ip_loads();
    state.emit_log(
        &app,
        "INFO",
        &format!("已从动态代理 API 成功提取并载入 {added} 条代理节点"),
    );
    Ok(added)
}

#[tauri::command]
fn toggle_proxy_enabled(
    state: State<'_, AppState>,
    proxy_id: i64,
    enabled: bool,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.db.set_proxy_enabled(proxy_id, enabled)
}

#[tauri::command]
fn set_default_proxy(state: State<'_, AppState>, proxy_id: i64) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.db.set_default_proxy(proxy_id)
}

#[tauri::command]
fn delete_proxy(state: State<'_, AppState>, proxy_id: i64) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.db.delete_proxy(proxy_id)
}

#[tauri::command]
async fn test_all_proxies_speed(
    app: AppHandle,
    state: State<'_, AppState>,
    upstream_enabled: Option<bool>,
    upstream_url: Option<String>,
) -> Result<Vec<ProxySpeedOutcome>, String> {
    state.ensure_unlocked()?;
    sync_live_upstream_proxy_override(&state.db, upstream_enabled, upstream_url)?;
    let proxies = state.db.list_proxies()?;
    if proxies.is_empty() {
        return Ok(Vec::new());
    }
    let sem = Arc::new(Semaphore::new(16));
    let mut handles = Vec::with_capacity(proxies.len());
    for p in proxies {
        let sem_c = sem.clone();
        handles.push(tokio::spawn(async move {
            let _permit = sem_c.acquire_owned().await;
            probe_proxy_latency(&p).await
        }));
    }
    let mut outcomes = Vec::with_capacity(handles.len());
    let mut ok_count = 0usize;
    for h in handles {
        if let Ok(res) = h.await {
            if res.proxy_id > 0 {
                let _ = state.db.update_proxy_latency(res.proxy_id, res.latency_ms);
            }
            if res.ok {
                ok_count += 1;
            }
            outcomes.push(res);
        }
    }
    state.emit_log(
        &app,
        "INFO",
        &format!("代理池并发测速完成：可用 {ok_count} / {}", outcomes.len()),
    );
    Ok(outcomes)
}

#[tauri::command]
fn disable_dead_proxies_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    let n = state.db.disable_dead_proxies()?;
    if n > 0 {
        state.emit_log(&app, "INFO", &format!("已自动禁用 {n} 条失效超时代理"));
    }
    Ok(n)
}

#[tauri::command]
async fn start_oauth_device_login(
    state: State<'_, AppState>,
    client_id: String,
    tenant: String,
    proxy_id: Option<i64>,
) -> Result<DeviceCodeChallenge, String> {
    state.ensure_unlocked()?;
    let proxy = match proxy_id {
        Some(pid) => state.db.get_proxy(pid)?,
        None => None,
    };
    start_standalone_microsoft_device_code(&client_id, &tenant, proxy.as_ref()).await
}

#[tauri::command]
async fn poll_oauth_device_login(
    state: State<'_, AppState>,
    client_id: String,
    tenant: String,
    device_code: String,
    proxy_id: Option<i64>,
) -> Result<Option<OAuthAuthorizationOutcome>, String> {
    state.ensure_unlocked()?;
    let proxy = match proxy_id {
        Some(pid) => state.db.get_proxy(pid)?,
        None => None,
    };
    poll_standalone_microsoft_device_code(&client_id, &tenant, &device_code, proxy.as_ref()).await
}

#[tauri::command]
async fn authorize_oauth_browser_pkce(
    state: State<'_, AppState>,
    provider: String,
    client_id: String,
    tenant: String,
    proxy_id: Option<i64>,
) -> Result<OAuthAuthorizationOutcome, String> {
    state.ensure_unlocked()?;
    let proxy = match proxy_id {
        Some(pid) => state.db.get_proxy(pid)?,
        None => None,
    };
    authorize_oauth_pkce_browser(&provider, &client_id, &tenant, proxy.as_ref()).await
}

/// 判断某 Outlook OAuth 账号是否已达到后台自动刷票保活周期
pub(crate) fn is_account_token_refresh_due(acc: &EmailAccount, interval_hours: u32) -> bool {
    if !acc.is_microsoft_oauth() {
        return false;
    }
    let hours = (interval_hours.clamp(1, 720)) as i64;
    let threshold = chrono::Duration::hours(hours);
    let now = chrono::Utc::now();

    // 若账号上次处于鉴权失败（例如 Refresh Token 已被微软吊销），在同一个保活周期内不反复重试轰炸
    if acc.status == AccountStatus::AuthFailed {
        if let Some(ref upd) = acc.updated_at {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(upd) {
                if now.signed_duration_since(dt.with_timezone(&chrono::Utc)) < threshold {
                    return false;
                }
            }
        }
    }

    match acc.token_refreshed_at.as_deref() {
        None | Some("") => true,
        Some(ts) => match chrono::DateTime::parse_from_rfc3339(ts) {
            Ok(dt) => now.signed_duration_since(dt.with_timezone(&chrono::Utc)) >= threshold,
            Err(_) => true,
        },
    }
}

pub(crate) async fn execute_single_account_token_refresh(
    db: &Database,
    route_resolver: &RouteResolver,
    throttle: &ComplianceThrottle,
    logger: &AppLogger,
    account: EmailAccount,
) -> OAuthTokenRefreshItem {
    let aid = account.account_id.unwrap_or(0);
    let route = match route_resolver.resolve(db, &account) {
        Ok(r) => r,
        Err(e) => {
            let _ = db.update_account_status(aid, AccountStatus::NetworkError, &e);
            return OAuthTokenRefreshItem {
                account_id: aid,
                email: account.email,
                ok: false,
                rotated: false,
                refresh_token: account.refresh_token,
                access_token: String::new(),
                expires_in: 0,
                channel: String::new(),
                refreshed_at: String::new(),
                error: e,
            };
        }
    };

    let initial_rt = account.refresh_token.clone();
    let res = {
        let _permit = throttle.acquire(&route.identity).await;
        refresh_account_latest_oauth_token(&account, route.proxy.as_ref()).await
    };

    match res {
        Ok((ex, healed_proto)) => {
            if let Some(proto) = healed_proto {
                let healed_acc = match proto {
                    ProtocolType::Imap => account.with_outlook_imap_defaults(None),
                    ProtocolType::Graph => account.with_outlook_graph_defaults(),
                    ProtocolType::Pop3 => account.clone(),
                };
                let _ = db.heal_account_transport(aid, &healed_acc);
            }
            let rotated_by_exchange = ex
                .rotated_refresh_token
                .as_deref()
                .map(|rt| !rt.trim().is_empty() && rt.trim() != initial_rt.trim())
                .unwrap_or(false);
            let detail_hint = if rotated_by_exchange {
                "已自动刷新并更新最新 Outlook Refresh Token"
            } else {
                "已刷新校验最新 OAuth Token"
            };
            let (db_rotated, effective_rt, refreshed_at) = db
                .persist_refreshed_oauth_token(
                    aid,
                    ex.rotated_refresh_token.as_deref(),
                    Some(detail_hint),
                )
                .unwrap_or_else(|_| {
                    (
                        false,
                        ex.rotated_refresh_token
                            .clone()
                            .unwrap_or_else(|| account.refresh_token.clone()),
                        chrono::Utc::now().to_rfc3339(),
                    )
                });
            let rotated = rotated_by_exchange || db_rotated;
            db.record_audit(
                "oauth_token_refresh",
                "success",
                &format!(
                    "{} channel={} rotated={rotated} expires_in={}s",
                    account.email, ex.channel, ex.expires_in
                ),
                Some(aid),
            );
            OAuthTokenRefreshItem {
                account_id: aid,
                email: account.email,
                ok: true,
                rotated,
                refresh_token: effective_rt,
                access_token: ex.access_token,
                expires_in: ex.expires_in,
                channel: ex.channel.to_string(),
                refreshed_at,
                error: String::new(),
            }
        }
        Err(err) => {
            let (st, det) = classify_protocol_error(&err);
            let _ = db.update_account_status(aid, st, &det);
            db.record_audit(
                "oauth_token_refresh",
                st.as_str(),
                &format!("{} error={det}", account.email),
                Some(aid),
            );
            logger.warn(format!("{} 自动刷新 OAuth Token 失败: {det}", account.email));
            OAuthTokenRefreshItem {
                account_id: aid,
                email: account.email,
                ok: false,
                rotated: false,
                refresh_token: account.refresh_token,
                access_token: String::new(),
                expires_in: 0,
                channel: String::new(),
                refreshed_at: String::new(),
                error: det,
            }
        }
    }
}

pub(crate) async fn execute_batch_oauth_token_refresh(
    db: Database,
    route_resolver: Arc<RouteResolver>,
    logger: Arc<AppLogger>,
    targets: Vec<EmailAccount>,
) -> BatchTokenRefreshSummary {
    let total = targets.len();
    if total == 0 {
        return BatchTokenRefreshSummary {
            total: 0,
            succeeded: 0,
            rotated_count: 0,
            failed: 0,
            items: Vec::new(),
        };
    }
    let _awake_guard = ExecutionAwakeGuard::acquire();
    let ent = db.load_enterprise_settings();
    let throttle = Arc::new(ComplianceThrottle::new(
        ent.ip_concurrency,
        ent.login_interval_min,
        ent.login_interval_max,
    ));
    let sem = Arc::new(Semaphore::new(6));
    let mut handles = Vec::with_capacity(total);

    for acc in targets {
        let sem_c = sem.clone();
        let db_c = db.clone();
        let rr_c = route_resolver.clone();
        let th_c = throttle.clone();
        let lg_c = logger.clone();
        handles.push(tokio::spawn(async move {
            let _p = sem_c.acquire_owned().await;
            execute_single_account_token_refresh(&db_c, &rr_c, &th_c, &lg_c, acc).await
        }));
    }

    let mut items = Vec::with_capacity(total);
    let mut succeeded = 0usize;
    let mut rotated_count = 0usize;
    let mut failed = 0usize;

    for h in handles {
        if let Ok(item) = h.await {
            if item.ok {
                succeeded += 1;
                if item.rotated {
                    rotated_count += 1;
                }
            } else {
                failed += 1;
            }
            items.push(item);
        }
    }

    BatchTokenRefreshSummary {
        total,
        succeeded,
        rotated_count,
        failed,
        items,
    }
}

#[tauri::command]
async fn refresh_oauth_tokens_batch(
    app: AppHandle,
    state: State<'_, AppState>,
    account_ids: Vec<i64>,
    outlook_only: bool,
) -> Result<BatchTokenRefreshSummary, String> {
    state.ensure_unlocked()?;
    if state
        .token_refresh_running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("正在执行 OAuth Token 刷新任务，请稍候".to_string());
    }

    struct ResetFlag(Arc<AtomicBool>);
    impl Drop for ResetFlag {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }
    let _guard = ResetFlag(state.token_refresh_running.clone());

    let all = state.db.list_accounts()?;
    let id_set: HashSet<i64> = account_ids.into_iter().collect();
    let targets: Vec<EmailAccount> = all
        .into_iter()
        .filter(|a| {
            let match_id = id_set.is_empty()
                || a.account_id
                    .map(|id| id_set.contains(&id))
                    .unwrap_or(false);
            if !match_id {
                return false;
            }
            if outlook_only {
                a.is_microsoft_oauth()
            } else {
                a.has_oauth
            }
        })
        .collect();

    if targets.is_empty() {
        return Err("未找到配置了 OAuth2 Refresh Token 的目标邮箱账号".to_string());
    }

    state.emit_log(
        &app,
        "INFO",
        &format!("开始并发刷新 {} 个邮箱账号的最新 OAuth Token…", targets.len()),
    );

    let summary = execute_batch_oauth_token_refresh(
        state.db.clone(),
        state.route_resolver.clone(),
        state.logger.clone(),
        targets,
    )
    .await;

    state.emit_log(
        &app,
        "INFO",
        &format!(
            "OAuth Token 刷新完成：成功 {}/{}（获取全新 Refresh Token {} 个，失败 {} 个）",
            summary.succeeded, summary.total, summary.rotated_count, summary.failed
        ),
    );
    let _ = app.emit("accounts-tokens-refreshed", &summary);
    Ok(summary)
}

#[tauri::command]
async fn copy_fresh_oauth_access_token(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: i64,
) -> Result<OAuthTokenRefreshItem, String> {
    state.ensure_unlocked()?;
    let acc = state
        .db
        .get_account(account_id)?
        .ok_or_else(|| "找不到指定的邮箱账号".to_string())?;
    if !acc.has_oauth {
        return Err("该账号未配置 OAuth2 Client ID 与 Refresh Token".to_string());
    }
    let ent = state.db.load_enterprise_settings();
    let throttle = ComplianceThrottle::new(
        ent.ip_concurrency,
        ent.login_interval_min,
        ent.login_interval_max,
    );
    let item = execute_single_account_token_refresh(
        &state.db,
        &state.route_resolver,
        &throttle,
        &state.logger,
        acc,
    )
    .await;
    if !item.ok {
        let _ = app.emit("accounts-tokens-refreshed", ());
        return Err(item.error);
    }
    let burn_secs = state.db.load_enterprise_settings().clipboard_burn_seconds;
    copy_text_with_optional_burn(&item.access_token, burn_secs)?;
    state.emit_log(
        &app,
        "INFO",
        &format!(
            "{} 已获取最新 Access Token 并复制至剪贴板（有效期 {} 秒，同步更新最新 RT={}）",
            item.email, item.expires_in, item.rotated
        ),
    );
    let _ = app.emit("accounts-tokens-refreshed", ());
    Ok(item)
}

/// 原生系统级剪贴板文本读取（彻底绕过 WebView2 `http://tauri.localhost` 网页剪贴板权限弹窗，复用全局常驻单例）
#[tauri::command]
fn read_clipboard_text_cmd(state: State<'_, AppState>) -> Result<String, String> {
    state.ensure_unlocked()?;
    read_system_clipboard_text()
}

/// 原生系统级剪贴板文本写入（复用全局常驻剪贴板单例，支持可选的敏感凭据/验证码自动阅后即焚）
#[tauri::command]
fn write_clipboard_text_cmd(
    state: State<'_, AppState>,
    text: String,
    sensitive: Option<bool>,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    if text.is_empty() {
        return Ok(());
    }
    if sensitive.unwrap_or(false) {
        let burn_secs = state.db.load_enterprise_settings().clipboard_burn_seconds;
        copy_text_with_optional_burn(&text, burn_secs)
    } else {
        write_system_clipboard_text(&text)
    }
}

#[tauri::command]
fn list_webhooks(state: State<'_, AppState>) -> Result<Vec<WebhookConfig>, String> {
    state.ensure_unlocked()?;
    Ok(state
        .db
        .list_webhooks()?
        .into_iter()
        .map(WebhookConfig::without_secret)
        .collect())
}

/// 标准化推送 URL，并在用户主动配置自建 HTTPS 域名时验证公网解析后自动登记进白名单
pub(crate) fn prepare_and_authorize_webhook(
    db: &Database,
    mut webhook: WebhookConfig,
) -> Result<(WebhookConfig, Vec<String>), String> {
    webhook.url = normalize_webhook_target_url(&webhook);
    let mut settings = db.load_enterprise_settings();
    if let Ok(parsed) = url::Url::parse(webhook.url.trim()) {
        if parsed.scheme() == "https" {
            if let Some(host) = parsed.host_str() {
                let low = host.trim().trim_end_matches('.').to_ascii_lowercase();
                let in_builtin = BUILTIN_TRUSTED_WEBHOOK_HOSTS.iter().any(|&h| h == low);
                let in_user = settings
                    .webhook_hosts
                    .iter()
                    .any(|h| h.trim().trim_end_matches('.').eq_ignore_ascii_case(&low));
                if !in_builtin && !in_user {
                    verify_host_resolves_public(&low, parsed.port().unwrap_or(443))?;
                    settings.webhook_hosts.push(low);
                    let _ = db.save_enterprise_settings(&settings);
                }
            }
        }
    }
    validate_webhook_url(&webhook.url, &settings.webhook_hosts)?;
    Ok((webhook, settings.webhook_hosts))
}

#[tauri::command]
fn save_webhook(state: State<'_, AppState>, webhook: WebhookConfig) -> Result<i64, String> {
    state.ensure_unlocked()?;
    let (prepared, _) = prepare_and_authorize_webhook(&state.db, webhook)?;
    state.db.upsert_webhook(&prepared)
}

#[tauri::command]
async fn test_webhook_push_cmd(
    state: State<'_, AppState>,
    mut webhook: WebhookConfig,
) -> Result<String, String> {
    state.ensure_unlocked()?;
    // 若测试已保存通道且前端未重填密钥，自动从加密库回填已有加签密钥
    if webhook.secret.trim().is_empty() {
        if let Some(id) = webhook.webhook_id {
            if let Ok(list) = state.db.list_webhooks() {
                if let Some(stored) = list.into_iter().find(|w| w.webhook_id == Some(id)) {
                    webhook.secret = stored.secret;
                }
            }
        }
    }
    let (prepared, allowed_hosts) = prepare_and_authorize_webhook(&state.db, webhook)?;
    let sample = WebhookPushMessage {
        account_email: "demo@maildesk.local".to_string(),
        sender: "MailDesk Security <notify@maildesk.app>".to_string(),
        subject: "您的 MailDesk 强提醒推送通道已就绪".to_string(),
        primary_code: "849206".to_string(),
        all_matches: vec!["849206".to_string()],
        primary_link: Some("https://github.com/17sho/MailDesk".to_string()),
        is_test: true,
    };
    push_formatted_webhook(&prepared, &allowed_hosts, &sample).await
}

#[tauri::command]
fn delete_webhook(state: State<'_, AppState>, webhook_id: i64) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.db.delete_webhook(webhook_id)
}

#[tauri::command]
fn list_automation_rules(state: State<'_, AppState>) -> Result<Vec<AutomationRule>, String> {
    state.ensure_unlocked()?;
    state.db.list_automation_rules()
}

#[tauri::command]
fn save_automation_rule(state: State<'_, AppState>, rule: AutomationRule) -> Result<i64, String> {
    state.ensure_unlocked()?;
    validate_custom_regex(&rule.pattern)?;
    state.db.upsert_automation_rule(&rule)
}

#[tauri::command]
fn delete_automation_rule(state: State<'_, AppState>, rule_id: i64) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.db.delete_automation_rule(rule_id)
}

#[tauri::command]
fn sync_app_language_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    locale: String,
) -> Result<(), String> {
    let eff = resolve_rust_locale(&locale).to_string();
    if let Ok(mut g) = state.active_locale.lock() {
        *g = eff.clone();
    }
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_title(localized_window_title(&eff));
    }
    refresh_tray_dynamic_labels(&app);
    Ok(())
}

#[tauri::command]
fn get_all_settings(
    state: State<'_, AppState>,
) -> Result<(EnterpriseSettings, UiPreferences, Vec<String>), String> {
    state.ensure_unlocked()?;
    let ent = sanitize_enterprise_for_frontend(state.db.load_enterprise_settings());
    let ui = state.db.load_ui_preferences();
    let hidden_cols: Vec<String> = state
        .db
        .get_setting::<Vec<String>>("hidden_account_columns")?
        .unwrap_or_default();
    Ok((ent, ui, hidden_cols))
}

/// 轻量仅保存前端外观与界面偏好设置（绝不触碰 `enterprise` 或 `schedule_group_id`，允许在锁屏前冷启动跟随系统同步主题时调用）
#[tauri::command]
fn save_ui_preferences_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    ui: UiPreferences,
) -> Result<(), String> {
    state.db.save_ui_preferences(&ui)?;
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_background_color(Some(theme_native_bg_color(&ui.theme_id)));
    }
    if let Some(tw) = app.get_webview_window("tray_menu") {
        let _ = tw.set_background_color(Some(theme_native_bg_color(&ui.theme_id)));
        apply_win11_tray_popup_style(&tw, is_dark_theme_id(&ui.theme_id));
    }
    let _ = app.emit("tray-state-updated", build_tray_menu_state_payload(&app));
    Ok(())
}

#[tauri::command]
fn save_all_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    mut enterprise: EnterpriseSettings,
    ui: UiPreferences,
    schedule_group_id: Option<i64>,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    validate_custom_regex(&enterprise.extract_pattern)?;
    if enterprise.login_interval_max < enterprise.login_interval_min {
        return Err("最大登录间隔不能小于最小登录间隔".to_string());
    }
    if enterprise.post_action == PostAction::Move && enterprise.action_target.trim().is_empty() {
        return Err("邮件后处理选择“移动到文件夹”时必须填写目标文件夹".to_string());
    }
    if enterprise.post_action != PostAction::None && !enterprise.confirm_actions {
        return Err("启用邮件修改/删除后处理时，必须勾选风险确认项".to_string());
    }
    if enterprise.upstream_proxy_enabled {
        if enterprise.upstream_proxy_url.trim().is_empty() {
            return Err(
                "开启前置中转代理时，请填写前置代理地址（例如 socks5://127.0.0.1:7890）"
                    .to_string(),
            );
        }
        if parse_single_proxy_spec(&enterprise.upstream_proxy_url, ProxyType::Socks5).is_none() {
            return Err(
                "前置中转代理格式无效，请使用 socks5://IP:端口、http://IP:端口 或 IP:端口:账号:密码"
                    .to_string(),
            );
        }
    }
    enterprise.ip_concurrency = enterprise.ip_concurrency.clamp(1, 50);
    enterprise.schedule_interval = enterprise.schedule_interval.clamp(1, 10080);
    enterprise.outlook_token_refresh_hours = enterprise.outlook_token_refresh_hours.clamp(1, 720);
    enterprise.app_lock_auto_minutes = enterprise.app_lock_auto_minutes.min(1440);
    enterprise.log_retention_days = enterprise.log_retention_days.min(3650);

    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_background_color(Some(theme_native_bg_color(&ui.theme_id)));
        set_window_screen_capture_protection(&win, enterprise.privacy_screen_shield);
    }
    if let Some(tw) = app.get_webview_window("tray_menu") {
        let _ = tw.set_background_color(Some(theme_native_bg_color(&ui.theme_id)));
        apply_win11_tray_popup_style(&tw, is_dark_theme_id(&ui.theme_id));
    }
    let prev_ent = state.db.load_enterprise_settings();
    // 应用锁 PIN 码哈希仅由专用命令 set_app_lock_pin_cmd 修改或清除，避免常规设置保存覆盖
    enterprise.app_lock_pin_hash = prev_ent.app_lock_pin_hash.clone();
    if enterprise.local_api_token.trim().is_empty() {
        enterprise.local_api_token = if prev_ent.local_api_token.trim().is_empty() {
            generate_local_api_token()
        } else {
            prev_ent.local_api_token.clone()
        };
    }
    enterprise.local_api_port = enterprise.local_api_port.clamp(1024, 65534);
    let rule_changed = prev_ent.extract_keywords != enterprise.extract_keywords
        || prev_ent.extract_pattern != enterprise.extract_pattern;
    state.db.save_enterprise_settings(&enterprise)?;
    set_global_upstream_proxy(
        enterprise.upstream_proxy_enabled,
        &enterprise.upstream_proxy_url,
    );
    state.logger.prune_old_logs(enterprise.log_retention_days);
    if rule_changed {
        let _ = plugins::rescan_stored_messages_with_plugins(&state.db, &state.paths);
    }
    state.db.save_ui_preferences(&ui)?;
    let eff_locale = resolve_rust_locale(&ui.language).to_string();
    if let Ok(mut g) = state.active_locale.lock() {
        *g = eff_locale.clone();
    }
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_title(localized_window_title(&eff_locale));
    }
    refresh_tray_dynamic_labels(&app);
    state.db.upsert_schedule(
        schedule_group_id,
        enterprise.schedule_interval,
        enterprise.schedule_enabled,
    )?;
    let _ = sync_windows_autostart(enterprise.auto_start_enabled, enterprise.start_minimized);
    if let Ok(hk) = state.hotkeys.lock() {
        hk.set_enabled(enterprise.global_hotkeys_enabled);
    }
    state.local_api.sync_with_app(&app);
    sync_idle_watchers(&app);
    Ok(())
}

#[tauri::command]
fn get_local_api_status_cmd(state: State<'_, AppState>) -> Result<LocalApiStatus, String> {
    state.ensure_unlocked()?;
    let mut ent = state.db.load_enterprise_settings();
    if ent.local_api_token.trim().is_empty() {
        ent.local_api_token = generate_local_api_token();
        let _ = state.db.save_enterprise_settings(&ent);
    }
    Ok(state.local_api.status(
        ent.local_api_enabled,
        ent.local_api_port,
        &ent.local_api_token,
    ))
}

#[tauri::command]
fn regenerate_local_api_token_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<LocalApiStatus, String> {
    state.ensure_unlocked()?;
    let mut ent = state.db.load_enterprise_settings();
    ent.local_api_token = generate_local_api_token();
    state.db.save_enterprise_settings(&ent)?;
    state.local_api.sync_with_app(&app);
    Ok(state.local_api.status(
        ent.local_api_enabled,
        ent.local_api_port,
        &ent.local_api_token,
    ))
}

#[tauri::command]
fn save_hidden_columns(state: State<'_, AppState>, columns: Vec<String>) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.db.set_setting("hidden_account_columns", &columns)
}

#[tauri::command]
fn save_account_column_widths_cmd(
    state: State<'_, AppState>,
    widths: HashMap<String, u16>,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    let mut ui = state.db.load_ui_preferences();
    ui.account_column_widths = widths;
    state.db.save_ui_preferences(&ui)
}

#[tauri::command]
fn set_global_proxy_fetch(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<EnterpriseSettings, String> {
    state.ensure_unlocked()?;
    let mut s = state.db.load_enterprise_settings();
    s.proxy_fetch_enabled = enabled;
    state.db.save_enterprise_settings(&s)?;
    sync_idle_watchers(&app);
    refresh_tray_dynamic_labels(&app);
    Ok(sanitize_enterprise_for_frontend(s))
}

#[tauri::command]
fn set_app_lock_pin_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    pin: String,
    current_pin: Option<String>,
) -> Result<EnterpriseSettings, String> {
    state.ensure_unlocked()?;
    let mut ent = state.db.load_enterprise_settings();
    if !ent.app_lock_pin_hash.trim().is_empty() {
        let cur = current_pin.unwrap_or_default();
        if !enterprise::verify_app_lock_pin(&cur, &ent.app_lock_pin_hash) {
            return Err("当前 PIN 码校验不正确".to_string());
        }
    }
    let clean = pin.trim();
    if clean.is_empty() {
        ent.app_lock_pin_hash.clear();
        state.app_locked.store(false, Ordering::SeqCst);
        let _ = app.emit("app-lock-state-changed", false);
    } else {
        let len = clean.chars().count();
        if !(4..=12).contains(&len) {
            return Err("应用锁 PIN 码长度需为 4 至 12 位字符".to_string());
        }
        ent.app_lock_pin_hash = enterprise::hash_app_lock_pin(clean);
    }
    state.db.save_enterprise_settings(&ent)?;
    refresh_tray_dynamic_labels(&app);
    Ok(sanitize_enterprise_for_frontend(ent))
}

#[tauri::command]
fn verify_app_lock_pin_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    pin: String,
) -> Result<bool, String> {
    let ent = state.db.load_enterprise_settings();
    if ent.app_lock_pin_hash.trim().is_empty() {
        state.app_locked.store(false, Ordering::SeqCst);
        let _ = app.emit("app-lock-state-changed", false);
        refresh_tray_dynamic_labels(&app);
        return Ok(true);
    }
    let ok = enterprise::verify_app_lock_pin(pin.trim(), &ent.app_lock_pin_hash);
    if ok {
        state.app_locked.store(false, Ordering::SeqCst);
        let _ = app.emit("app-lock-state-changed", false);
        refresh_tray_dynamic_labels(&app);
    }
    Ok(ok)
}

#[tauri::command]
fn set_app_locked_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    locked: bool,
) -> Result<bool, String> {
    let ent = state.db.load_enterprise_settings();
    if ent.app_lock_pin_hash.trim().is_empty() {
        state.app_locked.store(false, Ordering::SeqCst);
        let _ = app.emit("app-lock-state-changed", false);
        refresh_tray_dynamic_labels(&app);
        return Ok(false);
    }
    if locked {
        state.app_locked.store(true, Ordering::SeqCst);
        oauth::clear_all_cached_oauth_tokens();
        outlook_helper::close_all_auxiliary_webviews(&app);
        if let Some(tw) = app.get_webview_window("tray_menu") {
            let _ = tw.hide();
        }
        let _ = app.emit("app-lock-state-changed", true);
        refresh_tray_dynamic_labels(&app);
    }
    Ok(state.app_locked.load(Ordering::SeqCst))
}

#[tauri::command]
fn get_recent_logs(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    state.ensure_unlocked()?;
    Ok(state.logger.recent_lines())
}

#[tauri::command]
fn clear_recent_logs(state: State<'_, AppState>) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.logger.clear_ring();
    Ok(())
}

// ======================== 在线更新与关闭窗口命令 ========================

/// 解析系统在线更新可用的默认代理节点（当开启全局代理或前置中转代理时优先使用代理池，支持异常回退直连）
fn resolve_default_update_proxy(state: &AppState) -> Option<ProxyConfig> {
    let ent = state.db.load_enterprise_settings();
    if ent.proxy_fetch_enabled {
        let proxies = state.db.list_proxies().unwrap_or_default();
        if let Some(chosen) = proxies
            .iter()
            .find(|p| p.enabled && p.is_default)
            .cloned()
            .or_else(|| proxies.into_iter().find(|p| p.enabled))
        {
            return Some(chosen);
        }
    }
    if ent.upstream_proxy_enabled && !ent.upstream_proxy_url.trim().is_empty() {
        return parse_single_proxy_spec(&ent.upstream_proxy_url, ProxyType::Socks5);
    }
    None
}

#[tauri::command]
async fn check_app_update(
    state: State<'_, AppState>,
    ignore_skipped: bool,
) -> Result<UpdateCheckOutcome, String> {
    state.ensure_unlocked()?;
    let update_proxy = resolve_default_update_proxy(&state);
    let mut out = match enterprise::check_github_update_with_proxy(
        state.paths.is_packaged,
        update_proxy.as_ref(),
    )
    .await
    {
        Ok(res) => Ok(res),
        Err(_) if update_proxy.is_some() => {
            enterprise::check_github_update_with_proxy(state.paths.is_packaged, None).await
        }
        Err(e) => Err(e),
    }?;
    if let Ok(mut g) = state.verified_update_offer.lock() {
        if out.has_update {
            *g = Some(out.clone());
        } else {
            *g = None;
        }
    }
    if !ignore_skipped && out.has_update {
        let skipped: Option<String> = state.db.get_setting("skipped_update_version")?;
        if skipped.as_deref() == Some(out.latest_version.as_str()) {
            out.has_update = false;
        }
    }
    Ok(out)
}

#[tauri::command]
fn skip_update_version(state: State<'_, AppState>, version: String) -> Result<(), String> {
    state.ensure_unlocked()?;
    state.db.set_setting("skipped_update_version", &version)
}

#[tauri::command]
async fn download_app_update(
    app: AppHandle,
    state: State<'_, AppState>,
    asset_name: String,
    asset_url: String,
    expected_size: u64,
    expected_sha256: String,
) -> Result<String, String> {
    state.ensure_unlocked()?;
    let offer = state
        .verified_update_offer
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .filter(|offer| {
            offer.has_update
                && offer.asset_name == asset_name
                && offer.asset_url == asset_url
                && offer.asset_size > 0
                && offer.asset_size == expected_size
                && offer.expected_sha256.len() == 64
                && offer.expected_sha256.eq_ignore_ascii_case(&expected_sha256)
        })
        .ok_or_else(|| {
            "更新包未经后端 Ed25519 签名清单核验，请先重新检查更新".to_string()
        })?;

    let update_proxy = resolve_default_update_proxy(&state);
    let emit_progress = |ah: &AppHandle, dl: u64, tot: u64| {
        let pct = if tot > 0 {
            ((dl.saturating_mul(100)) / tot).min(100) as u8
        } else {
            0
        };
        let _ = ah.emit(
            "update-progress",
            UpdateProgressEvent {
                downloaded: dl,
                total: tot,
                percent: pct,
            },
        );
    };

    let app_c1 = app.clone();
    let pkg_path = match enterprise::download_verified_update_with_proxy(
        &state.paths.updates_dir,
        &offer.asset_name,
        &offer.asset_url,
        offer.asset_size,
        &offer.expected_sha256,
        update_proxy.as_ref(),
        move |dl, tot| emit_progress(&app_c1, dl, tot),
    )
    .await
    {
        Ok(path) => Ok(path),
        Err(_) if update_proxy.is_some() => {
            let app_c2 = app.clone();
            enterprise::download_verified_update_with_proxy(
                &state.paths.updates_dir,
                &offer.asset_name,
                &offer.asset_url,
                offer.asset_size,
                &offer.expected_sha256,
                None,
                move |dl, tot| emit_progress(&app_c2, dl, tot),
            )
            .await
        }
        Err(e) => Err(e),
    }?;

    let path_str = pkg_path.to_string_lossy().into_owned();
    if let Ok(mut g) = state.staged_update_path.lock() {
        *g = Some(pkg_path);
    }
    Ok(path_str)
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn extract_version_from_filename(path: &Path) -> String {
    let raw_fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let fname = raw_fname
        .strip_suffix(".tar.gz")
        .or_else(|| raw_fname.strip_suffix(".zip"))
        .or_else(|| raw_fname.strip_suffix(".7z"))
        .or_else(|| raw_fname.strip_suffix(".exe"))
        .or_else(|| raw_fname.strip_suffix(".msi"))
        .or_else(|| raw_fname.strip_suffix(".dmg"))
        .unwrap_or(raw_fname);
    // 兼容 `-` 与 `_` 分隔符（如 MailDesk-v1.3.2-...、MailDesk_1.6.3_x64-setup.exe、MailDesk-windows-x64-v1.6.2.zip）
    for part in fname.split(['-', '_']) {
        let trimmed = part.trim_start_matches(['v', 'V']);
        if trimmed
            .chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false)
            && trimmed.contains('.')
            && trimmed
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.')
        {
            return trimmed.to_string();
        }
    }
    String::new()
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn encode_powershell_utf8_bom(script: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(3 + script.len());
    out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    out.extend_from_slice(script.as_bytes());
    out
}

#[cfg_attr(not(any(windows, target_os = "macos", target_os = "linux")), allow(dead_code))]
pub(crate) fn is_directory_writable_probe(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(
        ".maildesk-upd-probe-{}-{}",
        std::process::id(),
        uuid::Uuid::new_v4().simple()
    ));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(file) => {
            drop(file);
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) const WINDOWS_PORTABLE_UPDATE_PS_SCRIPT: &str = r#"param(
  [int]$TargetPid,
  [string]$CurrentExe,
  [string]$StagedExe,
  [string]$BackupExe,
  [string]$StagedZip,
  [string]$StagedDllDir,
  [string]$NewVersion,
  [string]$Relaunch
)
$ErrorActionPreference = "Stop"
for ($i = 0; $i -lt 60; $i++) {
  if (-not (Get-Process -Id $TargetPid -ErrorAction SilentlyContinue)) { break }
  Start-Sleep -Milliseconds 250
}
$replaced = $false
$targetDir = Split-Path -Parent $CurrentExe
for ($try = 0; $try -lt 25; $try++) {
  try {
    if (Test-Path -LiteralPath $BackupExe) { Remove-Item -LiteralPath $BackupExe -Force -ErrorAction SilentlyContinue }
    if (Test-Path -LiteralPath $CurrentExe) { Move-Item -LiteralPath $CurrentExe -Destination $BackupExe -Force }
    Move-Item -LiteralPath $StagedExe -Destination $CurrentExe -Force
    if ($StagedDllDir -and (Test-Path -LiteralPath $StagedDllDir)) {
      Get-ChildItem -LiteralPath $StagedDllDir -Filter "*.dll" -File -ErrorAction SilentlyContinue | ForEach-Object {
        $destDll = Join-Path $targetDir $_.Name
        Copy-Item -LiteralPath $_.FullName -Destination $destDll -Force -ErrorAction SilentlyContinue
      }
    }
    $replaced = $true
    break
  } catch {
    if ((-not (Test-Path -LiteralPath $CurrentExe)) -and (Test-Path -LiteralPath $BackupExe)) {
      Move-Item -LiteralPath $BackupExe -Destination $CurrentExe -Force -ErrorAction SilentlyContinue
    }
    Start-Sleep -Milliseconds 300
  }
}
if ($replaced) {
  Remove-Item -LiteralPath $BackupExe -Force -ErrorAction SilentlyContinue
  if ($StagedDllDir -and (Test-Path -LiteralPath $StagedDllDir)) {
    Remove-Item -LiteralPath $StagedDllDir -Recurse -Force -ErrorAction SilentlyContinue
  }
  if ($StagedZip -and (Test-Path -LiteralPath $StagedZip)) {
    Remove-Item -LiteralPath $StagedZip -Force -ErrorAction SilentlyContinue
  }
  if ($NewVersion) {
    $regPaths = @(
      "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\MailDesk",
      "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\MailDesk",
      "HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\MailDesk"
    )
    foreach ($regPath in $regPaths) {
      if (Test-Path -LiteralPath $regPath) {
        Set-ItemProperty -LiteralPath $regPath -Name "DisplayVersion" -Value $NewVersion -ErrorAction SilentlyContinue
      }
    }
  }
  if ($Relaunch -eq "1") {
    Start-Process -FilePath $CurrentExe
  }
} elseif (($Relaunch -eq "1") -and (Test-Path -LiteralPath $CurrentExe)) {
  Start-Process -FilePath $CurrentExe
}
"#;

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) const WINDOWS_UAC_ELEVATED_LAUNCHER_PS_SCRIPT: &str = r#"param(
  [int]$TargetPid,
  [string]$WorkerScript,
  [string]$CurrentExe,
  [string]$StagedExe,
  [string]$BackupExe,
  [string]$StagedZip,
  [string]$StagedDllDir,
  [string]$NewVersion,
  [string]$Relaunch
)
for ($i = 0; $i -lt 60; $i++) {
  if (-not (Get-Process -Id $TargetPid -ErrorAction SilentlyContinue)) { break }
  Start-Sleep -Milliseconds 250
}
$argList = @(
  "-NoProfile",
  "-NonInteractive",
  "-WindowStyle", "Hidden",
  "-ExecutionPolicy", "Bypass",
  "-File", ('"' + $WorkerScript + '"'),
  "-TargetPid", "$TargetPid",
  "-CurrentExe", ('"' + $CurrentExe + '"'),
  "-StagedExe", ('"' + $StagedExe + '"'),
  "-BackupExe", ('"' + $BackupExe + '"'),
  "-StagedZip", ('"' + $StagedZip + '"'),
  "-StagedDllDir", ('"' + $StagedDllDir + '"'),
  "-NewVersion", ('"' + $NewVersion + '"'),
  "-Relaunch", "0"
)
try {
  Start-Process -FilePath "powershell.exe" -Verb RunAs -WindowStyle Hidden -Wait -ArgumentList $argList -ErrorAction Stop | Out-Null
} catch {
  # 用户取消 UAC 提权或提权失败：若原请求要求重启，则自动重新拉起原版普通用户进程避免程序消失
}
if ($NewVersion -and (-not (Test-Path -LiteralPath $StagedExe)) -and (Test-Path -LiteralPath $CurrentExe)) {
  $hkcuRegPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\MailDesk"
  if (Test-Path -LiteralPath $hkcuRegPath) {
    Set-ItemProperty -LiteralPath $hkcuRegPath -Name "DisplayVersion" -Value $NewVersion -ErrorAction SilentlyContinue
  }
}
if (($Relaunch -eq "1") -and (Test-Path -LiteralPath $CurrentExe)) {
  Start-Process -FilePath $CurrentExe
}
"#;

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) const WINDOWS_NSIS_SILENT_UPDATE_PS_SCRIPT: &str = r#"param(
  [int]$TargetPid,
  [string]$StagedSetup,
  [string]$CurrentExe,
  [string]$Relaunch
)
for ($i = 0; $i -lt 60; $i++) {
  if (-not (Get-Process -Id $TargetPid -ErrorAction SilentlyContinue)) { break }
  Start-Sleep -Milliseconds 250
}
$installOk = $false
try {
  $p = Start-Process -FilePath $StagedSetup -ArgumentList @("/UPDATE", "/S") -WindowStyle Hidden -Wait -PassThru -ErrorAction Stop
  if ($null -ne $p -and $p.ExitCode -eq 0) {
    $installOk = $true
  }
} catch {
  # UAC 提权被取消或安装器启动失败：保留 $StagedSetup 供后续重试
}
if ($installOk) {
  Remove-Item -LiteralPath $StagedSetup -Force -ErrorAction SilentlyContinue
  if (($Relaunch -eq "1") -and (Test-Path -LiteralPath $CurrentExe)) {
    Start-Process -FilePath $CurrentExe
  }
} elseif (Test-Path -LiteralPath $CurrentExe) {
  Start-Process -FilePath $CurrentExe
}
"#;

#[cfg(windows)]
pub(crate) fn stage_and_spawn_windows_portable_updater(
    staged_zip: &Path,
    updates_dir: &Path,
    relaunch: bool,
) -> Result<(), String> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const MAX_PORTABLE_EXE_ENTRY_BYTES: u64 = 80 * 1024 * 1024;
    const MAX_PORTABLE_DLL_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
    const MAX_SAFE_PREALLOC_BYTES: u64 = 16 * 1024 * 1024;

    let current_exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}"))?;
    let target_writable = current_exe
        .parent()
        .map(is_directory_writable_probe)
        .unwrap_or(false);
    let new_version = extract_version_from_filename(staged_zip);
    let file = std::fs::File::open(staged_zip).map_err(|e| format!("打开更新压缩包失败: {e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("解析更新 ZIP 结构失败: {e}"))?;

    let mut exe_bytes: Option<Vec<u8>> = None;
    let mut exe_zip_dir = String::new();
    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx).map_err(|e| format!("读取 ZIP 条目失败: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let Ok(raw_name) = entry.name() else {
            continue;
        };
        let norm_name = raw_name.replace('\\', "/");
        let lower = norm_name.to_ascii_lowercase();
        if lower.ends_with("maildesk.exe") && !lower.contains("unins") && !lower.contains("setup") {
            if entry.size() > MAX_PORTABLE_EXE_ENTRY_BYTES {
                return Err("更新压缩包内主程序声明体积超出安全上限".to_string());
            }
            let mut buf = Vec::with_capacity(entry.size().min(MAX_SAFE_PREALLOC_BYTES) as usize);
            std::io::Read::take(&mut entry, MAX_PORTABLE_EXE_ENTRY_BYTES + 1)
                .read_to_end(&mut buf)
                .map_err(|e| format!("解压新版主程序失败: {e}"))?;
            if (buf.len() as u64) > MAX_PORTABLE_EXE_ENTRY_BYTES {
                return Err("解压出的新版主程序体积超出安全上限".to_string());
            }
            exe_zip_dir = norm_name
                .rsplit_once('/')
                .map(|(dir, _)| dir.to_string())
                .unwrap_or_default();
            exe_bytes = Some(buf);
            break;
        }
    }

    let mut sibling_dlls: Vec<(String, Vec<u8>)> = Vec::new();
    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx).map_err(|e| format!("读取 ZIP 条目失败: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let Ok(raw_name) = entry.name() else {
            continue;
        };
        let norm_name = raw_name.replace('\\', "/");
        let (parent_dir, base_name) = match norm_name.rsplit_once('/') {
            Some((dir, base)) => (dir, base),
            None => ("", norm_name.as_str()),
        };
        if parent_dir != exe_zip_dir
            || base_name.is_empty()
            || base_name.contains("..")
            || !base_name.to_ascii_lowercase().ends_with(".dll")
            || entry.size() > MAX_PORTABLE_DLL_ENTRY_BYTES
        {
            continue;
        }
        let mut dll_buf = Vec::with_capacity(entry.size().min(8 * 1024 * 1024) as usize);
        if std::io::Read::take(&mut entry, MAX_PORTABLE_DLL_ENTRY_BYTES + 1)
            .read_to_end(&mut dll_buf)
            .is_ok()
            && (dll_buf.len() as u64) <= MAX_PORTABLE_DLL_ENTRY_BYTES
            && dll_buf.len() >= 1024
            && &dll_buf[..2] == b"MZ"
        {
            sibling_dlls.push((base_name.to_string(), dll_buf));
        }
    }
    drop(archive);

    let bytes = exe_bytes.ok_or_else(|| "更新压缩包中未找到 MailDesk.exe 主程序".to_string())?;
    if bytes.len() < 512 * 1024 || &bytes[..2] != b"MZ" {
        return Err("解压出的新版可执行文件头或体积校验异常".to_string());
    }

    std::fs::create_dir_all(updates_dir).map_err(|e| format!("无法创建更新暂存目录: {e}"))?;
    enterprise::cleanup_stale_updates_dir(updates_dir, Some(staged_zip));

    let staged_exe = updates_dir.join("MailDesk.staged.exe");
    let backup_exe = updates_dir.join("MailDesk.prev.exe");
    let staged_dll_dir = updates_dir.join("staged-dlls");
    let script_path = updates_dir.join("apply-portable-update.ps1");

    if !sibling_dlls.is_empty() {
        std::fs::create_dir_all(&staged_dll_dir)
            .map_err(|e| format!("无法创建更新 DLL 暂存目录: {e}"))?;
        for (dll_name, dll_bytes) in &sibling_dlls {
            std::fs::write(staged_dll_dir.join(dll_name), dll_bytes)
                .map_err(|e| format!("写入暂存组件 {dll_name} 失败: {e}"))?;
        }
    }

    std::fs::write(&staged_exe, &bytes).map_err(|e| format!("写入暂存新版主程序失败: {e}"))?;
    std::fs::write(
        &script_path,
        encode_powershell_utf8_bom(WINDOWS_PORTABLE_UPDATE_PS_SCRIPT),
    )
    .map_err(|e| format!("写入更新接管脚本失败: {e}"))?;

    let pid_str = std::process::id().to_string();
    let relaunch_str = if relaunch { "1" } else { "0" };
    let staged_dll_arg = if sibling_dlls.is_empty() {
        String::new()
    } else {
        staged_dll_dir.to_string_lossy().into_owned()
    };

    if target_writable {
        std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                &script_path.to_string_lossy(),
                "-TargetPid",
                &pid_str,
                "-CurrentExe",
                &current_exe.to_string_lossy(),
                "-StagedExe",
                &staged_exe.to_string_lossy(),
                "-BackupExe",
                &backup_exe.to_string_lossy(),
                "-StagedZip",
                &staged_zip.to_string_lossy(),
                "-StagedDllDir",
                &staged_dll_arg,
                "-NewVersion",
                &new_version,
                "-Relaunch",
                relaunch_str,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("启动后台原子更新助手失败: {e}"))?;
    } else {
        let launcher_path = updates_dir.join("launch-elevated-update.ps1");
        std::fs::write(
            &launcher_path,
            encode_powershell_utf8_bom(WINDOWS_UAC_ELEVATED_LAUNCHER_PS_SCRIPT),
        )
        .map_err(|e| format!("写入 UAC 提权更新引导脚本失败: {e}"))?;

        std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                &launcher_path.to_string_lossy(),
                "-TargetPid",
                &pid_str,
                "-WorkerScript",
                &script_path.to_string_lossy(),
                "-CurrentExe",
                &current_exe.to_string_lossy(),
                "-StagedExe",
                &staged_exe.to_string_lossy(),
                "-BackupExe",
                &backup_exe.to_string_lossy(),
                "-StagedZip",
                &staged_zip.to_string_lossy(),
                "-StagedDllDir",
                &staged_dll_arg,
                "-NewVersion",
                &new_version,
                "-Relaunch",
                relaunch_str,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("启动 UAC 提权更新助手失败: {e}"))?;
    }
    Ok(())
}

#[cfg(windows)]
fn stage_and_spawn_windows_nsis_updater(
    staged_setup: &Path,
    updates_dir: &Path,
    relaunch: bool,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let current_exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}"))?;
    std::fs::create_dir_all(updates_dir).map_err(|e| format!("无法创建更新暂存目录: {e}"))?;
    enterprise::cleanup_stale_updates_dir(updates_dir, Some(staged_setup));
    let script_path = updates_dir.join("apply-nsis-silent-update.ps1");

    // 等待旧版进程完全退出后以 /UPDATE /S 全静默无窗口模式直接覆盖升级（仅在 ExitCode == 0 时清理安装包）
    std::fs::write(
        &script_path,
        encode_powershell_utf8_bom(WINDOWS_NSIS_SILENT_UPDATE_PS_SCRIPT),
    )
    .map_err(|e| format!("写入 NSIS 静默升级脚本失败: {e}"))?;

    std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &script_path.to_string_lossy(),
            "-TargetPid",
            &std::process::id().to_string(),
            "-StagedSetup",
            &staged_setup.to_string_lossy(),
            "-CurrentExe",
            &current_exe.to_string_lossy(),
            "-Relaunch",
            if relaunch { "1" } else { "0" },
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("启动 NSIS 后台静默升级助手失败: {e}"))?;
    Ok(())
}

/// 从可执行文件路径向上回溯定位所属 macOS `.app` 应用包根目录
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn find_ancestor_macos_app_bundle(exe_path: &Path) -> Option<PathBuf> {
    exe_path
        .ancestors()
        .find(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.len() > 4 && s.to_ascii_lowercase().ends_with(".app"))
                .unwrap_or(false)
        })
        .map(Path::to_path_buf)
}

/// 在解压后的 macOS 更新暂存目录中查找合法的 `MailDesk.app`（兼容顶层直出与外层包裹一层版本文件夹两种形态）
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn locate_macos_app_bundle_in_extracted_dir(extract_dir: &Path) -> Option<PathBuf> {
    let direct = extract_dir.join("MailDesk.app");
    if direct.join("Contents").join("Info.plist").is_file() {
        return Some(direct);
    }
    if let Ok(entries) = std::fs::read_dir(extract_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|s| s.len() > 4 && s.to_ascii_lowercase().ends_with(".app"))
                    .unwrap_or(false)
                    && p.join("Contents").join("Info.plist").is_file()
                {
                    return Some(p);
                }
                let nested = p.join("MailDesk.app");
                if nested.join("Contents").join("Info.plist").is_file() {
                    return Some(nested);
                }
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn stage_and_spawn_macos_app_updater(
    staged_zip: &Path,
    updates_dir: &Path,
    relaunch: bool,
) -> Result<bool, String> {
    let current_exe = std::env::current_exe().map_err(|e| format!("无法获取当前程序路径: {e}"))?;
    let Some(app_bundle) = find_ancestor_macos_app_bundle(&current_exe) else {
        return Ok(false);
    };
    let Some(parent_dir) = app_bundle.parent() else {
        return Ok(false);
    };
    let parent_str = parent_dir.to_string_lossy();
    if parent_str.starts_with("/Volumes/") || parent_str.contains("/AppTranslocation/") {
        return Ok(false);
    }
    if !is_directory_writable_probe(parent_dir) {
        return Ok(false);
    }

    std::fs::create_dir_all(updates_dir).map_err(|e| format!("创建 macOS 更新暂存目录失败: {e}"))?;
    enterprise::cleanup_stale_updates_dir(updates_dir, Some(staged_zip));

    let extract_dir = updates_dir.join("staged-macos-app");
    if extract_dir.exists() {
        let _ = std::fs::remove_dir_all(&extract_dir);
    }
    std::fs::create_dir_all(&extract_dir).map_err(|e| format!("创建 macOS 更新解压目录失败: {e}"))?;

    let status = std::process::Command::new("/usr/bin/ditto")
        .args([
            "-x",
            "-k",
            &staged_zip.to_string_lossy(),
            &extract_dir.to_string_lossy(),
        ])
        .status()
        .map_err(|e| format!("调用 ditto 解压 macOS 更新包失败: {e}"))?;
    if !status.success() {
        return Err("ditto 解压 macOS 更新包返回非零状态".to_string());
    }

    let new_app = locate_macos_app_bundle_in_extracted_dir(&extract_dir)
        .ok_or_else(|| "更新压缩包内未找到有效的 MailDesk.app".to_string())?;
    let backup_app = updates_dir.join("MailDesk.prev.app");
    let script_path = updates_dir.join("apply-macos-update.sh");

    let sh_script = r#"#!/bin/sh
TARGET_PID="$1"
CURRENT_APP="$2"
NEW_APP="$3"
BACKUP_APP="$4"
RELAUNCH="$5"

i=0
while [ $i -lt 60 ]; do
  if ! kill -0 "$TARGET_PID" 2>/dev/null; then
    break
  fi
  sleep 0.3
  i=$((i + 1))
done

rm -rf "$BACKUP_APP" 2>/dev/null || true
if mv "$CURRENT_APP" "$BACKUP_APP"; then
  if mv "$NEW_APP" "$CURRENT_APP"; then
    xattr -cr "$CURRENT_APP" 2>/dev/null || true
    rm -rf "$BACKUP_APP" 2>/dev/null || true
    if [ "$RELAUNCH" = "1" ]; then
      /usr/bin/open "$CURRENT_APP"
    fi
    exit 0
  else
    mv "$BACKUP_APP" "$CURRENT_APP" 2>/dev/null || true
    if [ "$RELAUNCH" = "1" ]; then
      /usr/bin/open "$CURRENT_APP"
    fi
    exit 1
  fi
fi
"#;

    std::fs::write(&script_path, sh_script).map_err(|e| format!("写入 macOS 更新脚本失败: {e}"))?;
    let pid_str = std::process::id().to_string();
    std::process::Command::new("/bin/sh")
        .args([
            &*script_path.to_string_lossy(),
            pid_str.as_str(),
            &*app_bundle.to_string_lossy(),
            &*new_app.to_string_lossy(),
            &*backup_app.to_string_lossy(),
            if relaunch { "1" } else { "0" },
        ])
        .spawn()
        .map_err(|e| format!("启动 macOS 原子更新助手失败: {e}"))?;

    Ok(true)
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) const LINUX_APPIMAGE_UPDATE_SH_SCRIPT: &str = r#"#!/bin/sh
TARGET_PID="$1"
STAGED="$2"
TARGET_APPIMAGE="$3"
RELAUNCH="$4"

i=0
while [ $i -lt 80 ]; do
  if ! kill -0 "$TARGET_PID" 2>/dev/null; then
    break
  fi
  sleep 0.25
  i=$((i + 1))
done

chmod 755 "$STAGED" 2>/dev/null || chmod +x "$STAGED" || exit 1
TMP_DEST="${TARGET_APPIMAGE}.staged.$$"
if cp -f "$STAGED" "$TMP_DEST" 2>/dev/null; then
  chmod 755 "$TMP_DEST" 2>/dev/null || true
  if mv -f "$TMP_DEST" "$TARGET_APPIMAGE"; then
    rm -f "$STAGED" 2>/dev/null || true
  else
    rm -f "$TMP_DEST" 2>/dev/null || true
    mv -f "$STAGED" "$TARGET_APPIMAGE" || exit 1
  fi
else
  rm -f "$TMP_DEST" 2>/dev/null || true
  mv -f "$STAGED" "$TARGET_APPIMAGE" || exit 1
fi
chmod 755 "$TARGET_APPIMAGE" 2>/dev/null || true

if [ "$RELAUNCH" = "1" ]; then
  unset APPDIR APPIMAGE ARGV0 OWD
  nohup "$TARGET_APPIMAGE" >/dev/null 2>&1 &
fi
exit 0
"#;

#[cfg(target_os = "linux")]
fn stage_and_spawn_linux_appimage_updater(
    staged_appimage: &Path,
    updates_dir: &Path,
    relaunch: bool,
) -> Result<bool, String> {
    use std::process::Stdio;

    let Some(appimage_raw) = std::env::var("APPIMAGE")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    else {
        return Ok(false);
    };
    let target_appimage = PathBuf::from(&appimage_raw);
    let Some(parent_dir) = target_appimage.parent() else {
        return Ok(false);
    };
    if config::is_protected_linux_system_dir(parent_dir) || !is_directory_writable_probe(parent_dir)
    {
        return Ok(false);
    }

    std::fs::create_dir_all(updates_dir)
        .map_err(|e| format!("创建 Linux 更新暂存目录失败: {e}"))?;
    enterprise::cleanup_stale_updates_dir(updates_dir, Some(staged_appimage));

    let script_path = updates_dir.join("apply-linux-appimage-update.sh");
    std::fs::write(&script_path, LINUX_APPIMAGE_UPDATE_SH_SCRIPT)
        .map_err(|e| format!("写入 Linux AppImage 原子更新脚本失败: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o700));
    }

    let pid_str = std::process::id().to_string();
    std::process::Command::new("/bin/sh")
        .args([
            &*script_path.to_string_lossy(),
            pid_str.as_str(),
            &*staged_appimage.to_string_lossy(),
            &*target_appimage.to_string_lossy(),
            if relaunch { "1" } else { "0" },
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("启动 Linux AppImage 后台原子更新助手失败: {e}"))?;

    Ok(true)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StagedUpdateOutcome {
    Missing,
    AutoReplacing,
    ManualOpened,
}

/// 执行已校验更新包的后台静默安装（relaunch=true 用于立即重启生效；relaunch=false 用于用户正常退出时静默自动升级）
fn spawn_staged_update_installer(
    state: &AppState,
    relaunch: bool,
) -> Result<StagedUpdateOutcome, String> {
    let maybe_staged = state
        .staged_update_path
        .lock()
        .ok()
        .and_then(|mut g| g.take());
    let Some(staged) = maybe_staged else {
        return Ok(StagedUpdateOutcome::Missing);
    };
    if !staged.is_file() {
        return Err("更新安装包不存在".to_string());
    }

    let restore_staged_path = || {
        if let Ok(mut g) = state.staged_update_path.lock() {
            if g.is_none() {
                *g = Some(staged.clone());
            }
        }
    };

    let ext = staged
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    #[cfg(windows)]
    let auto_replace_res: Result<bool, String> = if ext == "zip" {
        stage_and_spawn_windows_portable_updater(&staged, &state.paths.updates_dir, relaunch)
            .map(|_| true)
    } else if ext == "exe" {
        stage_and_spawn_windows_nsis_updater(&staged, &state.paths.updates_dir, relaunch)
            .map(|_| true)
    } else {
        Ok(false)
    };

    #[cfg(target_os = "macos")]
    let auto_replace_res: Result<bool, String> = if ext == "zip" {
        stage_and_spawn_macos_app_updater(&staged, &state.paths.updates_dir, relaunch)
    } else {
        Ok(false)
    };

    #[cfg(target_os = "linux")]
    let auto_replace_res: Result<bool, String> = if ext == "appimage" {
        stage_and_spawn_linux_appimage_updater(&staged, &state.paths.updates_dir, relaunch)
    } else {
        Ok(false)
    };

    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    let auto_replace_res: Result<bool, String> = {
        let _ = ext;
        Ok(false)
    };

    let auto_replaced = match auto_replace_res {
        Ok(flag) => flag,
        Err(e) => {
            restore_staged_path();
            return Err(e);
        }
    };

    if auto_replaced {
        return Ok(StagedUpdateOutcome::AutoReplacing);
    }

    // 未能自动热替换（如 Linux .deb/.rpm、macOS .dmg 或只读 /Applications 下的 .zip）：
    // 将 staged 路径放回 state.staged_update_path，避免用户关闭手动安装器后再次点击安装时提示更新包不存在
    restore_staged_path();

    if relaunch {
        if open::that(&staged).is_err() {
            if let Some(parent) = staged.parent() {
                let _ = open::that(parent);
            }
        }
        Ok(StagedUpdateOutcome::ManualOpened)
    } else {
        Ok(StagedUpdateOutcome::Missing)
    }
}

fn try_apply_staged_update_on_exit(state: &AppState) {
    if state.db.load_enterprise_settings().auto_update_enabled {
        let _ = spawn_staged_update_installer(state, false);
    }
}

#[tauri::command]
fn apply_staged_update_and_restart(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    state.ensure_unlocked()?;
    match spawn_staged_update_installer(&state, true)? {
        StagedUpdateOutcome::Missing => Err("没有已下载并校验通过的更新包".to_string()),
        StagedUpdateOutcome::AutoReplacing => {
            prepare_full_app_shutdown(&app, &state);
            app.exit(0);
            Ok(true)
        }
        StagedUpdateOutcome::ManualOpened => Ok(false),
    }
}

#[tauri::command]
fn confirm_close_window(
    app: AppHandle,
    state: State<'_, AppState>,
    action: String, // "tray" | "exit"
    remember: bool,
) -> Result<(), String> {
    if remember && matches!(action.as_str(), "tray" | "exit") && !state.is_effectively_locked() {
        let mut s = state.db.load_enterprise_settings();
        s.close_action = action.clone();
        let _ = state.db.save_enterprise_settings(&s);
    }
    if action == "tray" {
        if has_usable_system_tray(&state) {
            hide_main_window_with_memory_saver(&app);
        } else if let Some(w) = app.get_webview_window("main") {
            let _ = w.minimize();
        }
    } else {
        try_apply_staged_update_on_exit(&state);
        prepare_full_app_shutdown(&app, &state);
        app.exit(0);
    }
    Ok(())
}

fn wake_and_reveal_main_window(app: &AppHandle) {
    let state = app.state::<AppState>();
    let first_reveal = !state.window_revealed.swap(true, Ordering::SeqCst);
    let should_max = state.pending_initial_maximize.swap(false, Ordering::SeqCst);
    if let Some(win) = app.get_webview_window("main") {
        if first_reveal && should_max {
            let _ = win.maximize();
        }
        bring_window_to_front(&win);
    }
    let _ = app.emit("window-visibility-changed", true);
}

fn reveal_window_ready(app: &AppHandle, state: &AppState) {
    if state.started_minimized {
        return;
    }
    if !state.window_revealed.swap(true, Ordering::SeqCst) {
        let should_max = state.pending_initial_maximize.swap(false, Ordering::SeqCst);
        if let Some(win) = app.get_webview_window("main") {
            if should_max {
                // 注意：Win32 下 maximize() 会调用 ShowWindow(SW_MAXIMIZE) 并立即显示窗口，
                // 因此必须等前端首屏数据渲染就绪后再执行 maximize，彻底杜绝冷启动提前露出空白底色窗口
                let _ = win.maximize();
            }
            bring_window_to_front(&win);
        }
    }
}

#[tauri::command]
fn reveal_main_window(app: AppHandle, state: State<'_, AppState>) {
    reveal_window_ready(&app, &state);
}

fn dir_bytes_and_count(dir: &Path) -> (u64, usize) {
    let mut bytes = 0u64;
    let mut count = 0usize;
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                bytes = bytes.saturating_add(meta.len());
                count += 1;
            } else if meta.is_dir() {
                let (sub_b, sub_c) = dir_bytes_and_count(&p);
                bytes = bytes.saturating_add(sub_b);
                count += sub_c;
            }
        }
    }
    (bytes, count)
}

pub(crate) fn compute_storage_stats(paths: &AppPaths) -> StorageStats {
    let mut db_bytes = 0u64;
    for suffix in ["", "-wal", "-shm"] {
        let mut p = paths.database.as_os_str().to_os_string();
        p.push(suffix);
        if let Ok(m) = fs::metadata(PathBuf::from(p)) {
            db_bytes = db_bytes.saturating_add(m.len());
        }
    }
    let (eml_bytes, eml_count) = dir_bytes_and_count(&paths.eml_dir);
    let (logs_bytes, _) = dir_bytes_and_count(&paths.logs_dir);
    let (upd_bytes, _) = dir_bytes_and_count(&paths.updates_dir);
    let (wv_bytes, _) = dir_bytes_and_count(&paths.root.join("webview_profiles"));
    let update_cache_bytes = upd_bytes.saturating_add(wv_bytes);
    let total_bytes = db_bytes
        .saturating_add(eml_bytes)
        .saturating_add(logs_bytes)
        .saturating_add(update_cache_bytes);

    StorageStats {
        data_dir: paths.root.to_string_lossy().into_owned(),
        database_bytes: db_bytes,
        eml_bytes,
        eml_count,
        logs_bytes,
        update_cache_bytes,
        total_bytes,
    }
}

#[tauri::command]
async fn get_storage_stats(state: State<'_, AppState>) -> Result<StorageStats, String> {
    state.ensure_unlocked()?;
    let paths = state.paths.clone();
    tokio::task::spawn_blocking(move || compute_storage_stats(&paths))
        .await
        .map_err(|e| format!("后台统计本地存储空间异常: {e}"))
}

#[tauri::command]
async fn optimize_local_storage(
    state: State<'_, AppState>,
    clear_logs: bool,
    clear_update_cache: bool,
) -> Result<StorageOptimizeOutcome, String> {
    state.ensure_unlocked()?;
    let before = compute_storage_stats(&state.paths);
    state.remote_image_cache.clear();

    if clear_logs {
        if let Ok(entries) = fs::read_dir(&state.paths.logs_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    if p == state.paths.log_file {
                        let _ = fs::write(&p, b"");
                    } else {
                        let _ = fs::remove_file(&p);
                    }
                }
            }
        }
        state.logger.clear_ring();
    }

    if clear_update_cache {
        if state.paths.updates_dir.is_dir() {
            if let Ok(entries) = fs::read_dir(&state.paths.updates_dir) {
                for entry in entries.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        let _ = fs::remove_dir_all(&p);
                    } else {
                        let _ = fs::remove_file(&p);
                    }
                }
            }
        }
        outlook_helper::purge_stale_webview_profiles(&state.paths);
    }

    let db_c = state.db.clone();
    tokio::task::spawn_blocking(move || {
        let res = db_c.vacuum_and_optimize();
        trim_app_and_webview_working_set();
        res
    })
    .await
    .map_err(|e| format!("后台压缩任务失败: {e}"))??;

    let after = compute_storage_stats(&state.paths);
    let freed_bytes = before.total_bytes.saturating_sub(after.total_bytes);
    Ok(StorageOptimizeOutcome {
        freed_bytes,
        stats: after,
    })
}

#[tauri::command]
fn open_data_directory(state: State<'_, AppState>) -> Result<(), String> {
    state.ensure_unlocked()?;
    open::that(&state.paths.root).map_err(|e| format!("打开数据目录失败: {e}"))
}

#[tauri::command]
async fn trim_app_memory_now() -> Result<(), String> {
    tokio::task::spawn_blocking(trim_app_and_webview_working_set)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn parse_local_eml_file(
    state: State<'_, AppState>,
    path: String,
) -> Result<MailMessageDetail, String> {
    state.ensure_unlocked()?;
    let ent = state.db.load_enterprise_settings();
    parse_eml_path_to_detail(Path::new(&path), &ent)
}

#[tauri::command]
fn take_pending_launch_eml(
    state: State<'_, AppState>,
) -> Result<Option<MailMessageDetail>, String> {
    state.ensure_unlocked()?;
    let maybe_path = state
        .pending_launch_eml
        .lock()
        .ok()
        .and_then(|mut g| g.take());
    if let Some(p) = maybe_path {
        let ent = state.db.load_enterprise_settings();
        return parse_eml_path_to_detail(Path::new(&p), &ent).map(Some);
    }
    Ok(None)
}

#[tauri::command]
fn trigger_win11_snap_layouts_cmd(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        invoke_win11_snap_layouts(&win);
    }
}

#[tauri::command]
fn start_window_drag_cmd(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = app.run_on_main_thread(move || {
            begin_smooth_window_drag(&win);
        });
    }
}

#[tauri::command]
fn start_window_resize_cmd(app: AppHandle, direction: String) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = app.run_on_main_thread(move || {
            begin_smooth_window_resize(&win, &direction);
        });
    }
}

// ======================== 插件中心与插件市场 Tauri 命令 ========================

#[tauri::command]
fn get_plugin_workspace_cmd(
    state: State<'_, AppState>,
) -> Result<plugins::PluginWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    plugins::get_plugin_workspace_snapshot(&state.db, &state.paths)
}

pub(crate) fn sync_after_plugin_lifecycle_change(app: &AppHandle, state: &AppState) {
    let _ = icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&state.db, &state.paths);
    let _ = cf_temp_mail::reconcile_cf_temp_mail_to_maildesk_accounts(&state.db, &state.paths);
    icloud_hme::sync_scheduler_with_persisted_state(
        app,
        &state.db,
        &state.paths,
        &state.icloud_hme,
        &state.logger,
    );
    refresh_tray_dynamic_labels(app);
    let _ = app.emit("plugins-updated", ());
    let _ = app.emit("accounts-updated", ());
    let _ = app.emit("cf-temp-mail-updated", ());
}

#[tauri::command]
fn install_marketplace_plugin_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    plugin_id: String,
) -> Result<plugins::PluginWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    let snap = plugins::install_marketplace_plugin(&state.db, &state.paths, &plugin_id)?;
    state.emit_log(&app, "INFO", &format!("已从插件市场安装插件: {plugin_id}"));
    sync_after_plugin_lifecycle_change(&app, &state);
    Ok(snap)
}

#[tauri::command]
fn toggle_installed_plugin_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    plugin_id: String,
    enabled: bool,
) -> Result<plugins::PluginWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    let snap = plugins::toggle_installed_plugin(&state.db, &state.paths, &plugin_id, enabled)?;
    state.emit_log(
        &app,
        "INFO",
        &format!(
            "插件 {} 已{}",
            plugin_id,
            if enabled { "启用" } else { "停用" }
        ),
    );
    sync_after_plugin_lifecycle_change(&app, &state);
    Ok(snap)
}

#[tauri::command]
fn save_plugin_settings_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    plugin_id: String,
    settings: HashMap<String, serde_json::Value>,
) -> Result<plugins::PluginWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    let snap =
        plugins::save_installed_plugin_settings(&state.db, &state.paths, &plugin_id, settings)?;
    state.emit_log(&app, "INFO", &format!("已保存插件配置: {plugin_id}"));
    let _ = app.emit("plugins-updated", ());
    Ok(snap)
}

#[tauri::command]
fn uninstall_plugin_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    plugin_id: String,
) -> Result<plugins::PluginWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    let snap = plugins::uninstall_plugin(&state.db, &state.paths, &plugin_id)?;
    state.emit_log(&app, "INFO", &format!("已卸载插件: {plugin_id}"));
    sync_after_plugin_lifecycle_change(&app, &state);
    Ok(snap)
}

#[tauri::command]
fn import_local_plugin_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<(String, plugins::PluginWorkspaceSnapshot), String> {
    state.ensure_unlocked()?;
    let (name, snap) = plugins::import_local_plugin(&state.db, &state.paths, Path::new(&path))?;
    state.emit_log(&app, "INFO", &format!("已从本地成功导入插件: {name}"));
    sync_after_plugin_lifecycle_change(&app, &state);
    Ok((name, snap))
}

#[tauri::command]
fn export_plugin_starter_template_cmd(
    state: State<'_, AppState>,
    target_path: String,
) -> Result<(), String> {
    state.ensure_unlocked()?;
    plugins::export_plugin_starter_template_zip(Path::new(&target_path))
}

#[tauri::command]
async fn add_plugin_registry_source_cmd(
    state: State<'_, AppState>,
    name: String,
    url: String,
) -> Result<plugins::PluginWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    plugins::add_plugin_registry_source(&state.db, &state.paths, name, url).await
}

#[tauri::command]
fn remove_plugin_registry_source_cmd(
    state: State<'_, AppState>,
    source_id: String,
) -> Result<plugins::PluginWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    plugins::remove_plugin_registry_source(&state.db, &state.paths, &source_id)
}

#[tauri::command]
async fn refresh_plugin_registries_cmd(
    state: State<'_, AppState>,
) -> Result<plugins::PluginWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    plugins::refresh_plugin_registries(&state.db, &state.paths).await
}

#[tauri::command]
async fn rescan_messages_with_plugins_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    let db_c = state.db.clone();
    let paths_c = state.paths.clone();
    let updated = tokio::task::spawn_blocking(move || {
        plugins::rescan_stored_messages_with_plugins(&db_c, &paths_c)
    })
    .await
    .map_err(|e| format!("后台重扫邮件任务异常: {e}"))??;
    refresh_tray_dynamic_labels(&app);
    state.emit_log(
        &app,
        "INFO",
        &format!("已应用全部已启用提取器插件重扫本地邮件库，更新 {updated} 封邮件"),
    );
    Ok(updated)
}

#[tauri::command]
fn record_plugin_run_cmd(state: State<'_, AppState>, plugin_id: String) -> Result<(), String> {
    state.ensure_unlocked()?;
    plugins::record_plugin_execution(&state.db, &plugin_id);
    Ok(())
}

#[tauri::command]
fn open_plugins_directory_cmd(state: State<'_, AppState>, exports: bool) -> Result<(), String> {
    state.ensure_unlocked()?;
    let target = if exports {
        &state.paths.plugin_exports_dir
    } else {
        &state.paths.plugins_dir
    };
    let _ = fs::create_dir_all(target);
    open::that(target).map_err(|e| format!("打开插件目录失败: {e}"))
}

// ======================== iCloud 隐藏邮件别名 (HME) 旗舰插件专属 IPC 接口 ========================

fn ensure_icloud_hme_plugin_enabled(state: &AppState) -> Result<(), String> {
    if !plugins::is_icloud_hme_plugin_active(&state.db, &state.paths) {
        return Err(
            "「iCloud 隐藏邮件别名套件」插件当前未安装或已停用，请先在插件中心启用后再执行此操作"
                .to_string(),
        );
    }
    Ok(())
}

#[tauri::command]
fn get_icloud_hme_workspace_cmd(
    state: State<'_, AppState>,
) -> Result<icloud_hme::ICloudHmeWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    Ok(icloud_hme::get_icloud_hme_workspace(
        &state.db,
        &state.icloud_hme,
    ))
}

#[tauri::command]
async fn login_icloud_hme_webview_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    host: String,
    target_account_id: Option<String>,
) -> Result<icloud_hme::ICloudHmeUpsertOutcome, String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    let outcome = icloud_hme::login_icloud_hme_webview(
        app.clone(),
        state.paths.clone(),
        state.db.clone(),
        state.icloud_hme.clone(),
        state.logger.clone(),
        name,
        host,
        target_account_id,
    )
    .await?;
    plugins::record_plugin_execution(&state.db, "official.icloud-hme-suite");
    let _ = icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&state.db, &state.paths);
    let _ = app.emit("accounts-updated", ());
    Ok(outcome)
}

#[tauri::command]
async fn upsert_icloud_hme_cookie_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
    cookie_input: String,
    host: String,
    target_account_id: Option<String>,
) -> Result<icloud_hme::ICloudHmeUpsertOutcome, String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    let outcome = icloud_hme::upsert_icloud_hme_cookie(
        &state.db,
        &state.icloud_hme,
        &state.logger,
        &name,
        &cookie_input,
        &host,
        target_account_id.as_deref(),
    )
    .await?;
    plugins::record_plugin_execution(&state.db, "official.icloud-hme-suite");
    let _ = icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&state.db, &state.paths);
    let _ = app.emit("accounts-updated", ());
    Ok(outcome)
}

#[tauri::command]
async fn validate_icloud_hme_account_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
) -> Result<icloud_hme::ICloudHmeWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    let snap = icloud_hme::validate_icloud_hme_account(
        &state.db,
        &state.icloud_hme,
        &state.logger,
        &account_id,
    )
    .await?;
    if icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&state.db, &state.paths)
        .unwrap_or(false)
    {
        let _ = app.emit("accounts-updated", ());
    }
    Ok(snap)
}

#[tauri::command]
async fn sync_all_icloud_hme_aliases_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    ) -> Result<icloud_hme::ICloudHmeWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    let snap =
        icloud_hme::sync_all_icloud_hme_aliases(&state.db, &state.icloud_hme, &state.logger)
            .await?;
    let _ = icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&state.db, &state.paths);
    let _ = app.emit("accounts-updated", ());
    Ok(snap)
}

#[tauri::command]
fn rename_icloud_hme_account_cmd(
    state: State<'_, AppState>,
    account_id: String,
    name: String,
) -> Result<icloud_hme::ICloudHmeWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    icloud_hme::rename_icloud_hme_account(&state.db, &state.icloud_hme, &account_id, &name)
}

#[tauri::command]
async fn update_icloud_hme_forward_to_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
    forward_to_email: String,
) -> Result<icloud_hme::ICloudHmeWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    let _ = icloud_hme::update_icloud_hme_forward_to(
        &state.db,
        &state.icloud_hme,
        &state.logger,
        &account_id,
        &forward_to_email,
    )
    .await?;
    let _ = icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&state.db, &state.paths);
    let snap = icloud_hme::get_icloud_hme_workspace(&state.db, &state.icloud_hme);
    let _ = app.emit("icloud-hme-updated", ());
    let _ = app.emit("accounts-updated", ());
    Ok(snap)
}

#[tauri::command]
fn remove_icloud_hme_account_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
) -> Result<icloud_hme::ICloudHmeWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    let snap = icloud_hme::remove_icloud_hme_account(
        &state.paths,
        &state.db,
        &state.icloud_hme,
        &account_id,
    )?;
    let _ = icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&state.db, &state.paths);
    let _ = app.emit("accounts-updated", ());
    Ok(snap)
}

#[tauri::command]
async fn create_icloud_hme_aliases_batch_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_ids: Vec<String>,
    count_per_account: usize,
    label_prefix: String,
    interval_ms: u64,
) -> Result<icloud_hme::ICloudHmeBatchCreateOutcome, String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    let outcome = icloud_hme::create_icloud_hme_aliases_batch(
        &state.db,
        &state.icloud_hme,
        &state.logger,
        account_ids,
        count_per_account,
        label_prefix,
        interval_ms,
    )
    .await?;
    plugins::record_plugin_execution(&state.db, "official.icloud-hme-suite");
    let _ = icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&state.db, &state.paths);
    let _ = app.emit("accounts-updated", ());
    Ok(outcome)
}

#[tauri::command]
async fn toggle_icloud_hme_alias_active_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
    anonymous_id: String,
    email: String,
    active: bool,
) -> Result<icloud_hme::ICloudHmeWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    let snap = icloud_hme::toggle_icloud_hme_alias_active(
        &state.db,
        &state.icloud_hme,
        &state.logger,
        &account_id,
        &anonymous_id,
        &email,
        active,
    )
    .await?;
    let _ = icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&state.db, &state.paths);
    let _ = app.emit("accounts-updated", ());
    Ok(snap)
}

#[tauri::command]
async fn delete_icloud_hme_alias_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: String,
    anonymous_id: String,
    email: String,
) -> Result<icloud_hme::ICloudHmeWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    let snap = icloud_hme::delete_icloud_hme_alias(
        &state.db,
        &state.icloud_hme,
        &state.logger,
        &account_id,
        &anonymous_id,
        &email,
    )
    .await?;
    let _ = icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&state.db, &state.paths);
    let _ = app.emit("accounts-updated", ());
    Ok(snap)
}

#[tauri::command]
async fn refresh_icloud_hme_mails_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    account_id: Option<String>,
) -> Result<(usize, icloud_hme::ICloudHmeWorkspaceSnapshot), String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    let (inserted, snap) = icloud_hme::refresh_icloud_hme_mails(
        &state.db,
        &state.paths,
        &state.icloud_hme,
        &state.logger,
        account_id.as_deref(),
    )
    .await?;
    refresh_tray_dynamic_labels(&app);
    let _ = app.emit("accounts-updated", ());
    Ok((inserted, snap))
}

#[tauri::command]
fn list_icloud_hme_alias_messages_cmd(
    state: State<'_, AppState>,
    alias_email: String,
    limit: usize,
) -> Result<Vec<icloud_hme::ICloudHmeAliasMailItem>, String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    icloud_hme::list_icloud_hme_alias_messages(&state.db, &alias_email, limit)
}

#[tauri::command]
async fn bind_icloud_hme_imap_to_maildesk_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    hme_account_id: String,
    icloud_email: String,
    app_password: String,
) -> Result<icloud_hme::ICloudHmeWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    let (_acc_id, snapshot) = icloud_hme::bind_icloud_hme_imap_to_maildesk(
        &state.db,
        &state.icloud_hme,
        &state.logger,
        &hme_account_id,
        &icloud_email,
        &app_password,
    )
    .await?;
    sync_idle_watchers(&app);
    refresh_tray_dynamic_labels(&app);
    let _ = app.emit("accounts-updated", ());
    Ok(snapshot)
}

#[tauri::command]
fn export_icloud_hme_aliases_file_cmd(
    state: State<'_, AppState>,
    dest_path: String,
    format: String,
    only_active: bool,
    filter_account_id: Option<String>,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    icloud_hme::export_icloud_hme_aliases_file(
        &state.db,
        &state.icloud_hme,
        &dest_path,
        &format,
        only_active,
        filter_account_id.as_deref(),
    )
}

#[tauri::command]
fn configure_icloud_hme_scheduler_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    config: icloud_hme::ICloudHmeSchedulerConfig,
) -> Result<icloud_hme::ICloudHmeWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    icloud_hme::configure_icloud_hme_scheduler(
        app,
        state.db.clone(),
        state.icloud_hme.clone(),
        state.logger.clone(),
        config,
    )
}

#[tauri::command]
async fn run_icloud_hme_scheduler_round_now_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<icloud_hme::ICloudHmeBatchCreateOutcome, String> {
    state.ensure_unlocked()?;
    ensure_icloud_hme_plugin_enabled(&state)?;
    let out = icloud_hme::run_one_scheduler_round(
        Some(&app),
        &state.db,
        &state.icloud_hme,
        &state.logger,
    )
    .await?;
    let _ = icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&state.db, &state.paths);
    let _ = app.emit("accounts-updated", ());
    Ok(out)
}

// ======================== Cloudflare 域名临时邮箱套件旗舰插件专属 IPC 接口 ========================

fn ensure_cf_temp_mail_plugin_enabled(state: &AppState) -> Result<(), String> {
    if !plugins::is_cf_temp_mail_plugin_active(&state.db, &state.paths) {
        return Err(
            "「Cloudflare 域名临时邮箱套件」插件当前未安装或已停用，请先在插件中心启用后再执行此操作"
                .to_string(),
        );
    }
    Ok(())
}

#[tauri::command]
fn get_cf_temp_mail_snapshot_cmd(
    state: State<'_, AppState>,
) -> Result<cf_temp_mail::CfTempMailWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    ensure_cf_temp_mail_plugin_enabled(&state)?;
    let _ = cf_temp_mail::reconcile_cf_temp_mail_to_maildesk_accounts(&state.db, &state.paths);
    Ok(cf_temp_mail::get_cf_temp_mail_snapshot(&state.db))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn save_cf_temp_mail_config_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    worker_url: String,
    default_domain: String,
    site_password: String,
    admin_password: String,
    enable_prefix: bool,
    default_prefix: String,
    proxy_id: Option<i64>,
    probe_remote: bool,
) -> Result<cf_temp_mail::CfTempMailWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    ensure_cf_temp_mail_plugin_enabled(&state)?;
    let snap = cf_temp_mail::save_cf_temp_mail_config(
        &state.db,
        &state.paths,
        &state.logger,
        worker_url,
        default_domain,
        site_password,
        admin_password,
        enable_prefix,
        default_prefix,
        proxy_id,
        probe_remote,
    )
    .await?;
    let _ = app.emit("accounts-updated", ());
    let _ = app.emit("cf-temp-mail-updated", ());
    Ok(snap)
}

#[tauri::command]
async fn batch_create_cf_temp_mail_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    count: usize,
    domain: String,
    name_prefix: String,
    note: String,
) -> Result<cf_temp_mail::CfTempMailBatchCreateOutcome, String> {
    state.ensure_unlocked()?;
    ensure_cf_temp_mail_plugin_enabled(&state)?;
    let out = cf_temp_mail::batch_create_cf_temp_mail(
        &state.db,
        &state.paths,
        &state.logger,
        count,
        domain,
        name_prefix,
        note,
    )
    .await?;
    if out.created_count > 0 {
        refresh_tray_dynamic_labels(&app);
        let _ = app.emit("accounts-updated", ());
        let _ = app.emit("cf-temp-mail-updated", ());
    }
    Ok(out)
}

#[tauri::command]
fn import_cf_temp_mail_jwt_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    raw_text: String,
    note: String,
) -> Result<cf_temp_mail::CfTempMailBatchCreateOutcome, String> {
    state.ensure_unlocked()?;
    ensure_cf_temp_mail_plugin_enabled(&state)?;
    let out = cf_temp_mail::import_cf_temp_mail_jwt(
        &state.db,
        &state.paths,
        &state.logger,
        raw_text,
        note,
    )?;
    if out.created_count > 0 {
        refresh_tray_dynamic_labels(&app);
        let _ = app.emit("accounts-updated", ());
        let _ = app.emit("cf-temp-mail-updated", ());
    }
    Ok(out)
}

#[tauri::command]
async fn sync_cf_temp_mail_inbox_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    address_id: Option<String>,
) -> Result<usize, String> {
    state.ensure_unlocked()?;
    ensure_cf_temp_mail_plugin_enabled(&state)?;
    let inserted =
        cf_temp_mail::sync_cf_temp_mail_inbox(&state.db, &state.paths, &state.logger, address_id)
            .await?;
    refresh_tray_dynamic_labels(&app);
    let _ = app.emit("accounts-updated", ());
    let _ = app.emit("cf-temp-mail-updated", ());
    Ok(inserted)
}

#[tauri::command]
fn delete_cf_temp_mail_address_cmd(
    app: AppHandle,
    state: State<'_, AppState>,
    address_id: String,
) -> Result<cf_temp_mail::CfTempMailWorkspaceSnapshot, String> {
    state.ensure_unlocked()?;
    ensure_cf_temp_mail_plugin_enabled(&state)?;
    let snap = cf_temp_mail::delete_cf_temp_mail_address(&state.db, &state.paths, &address_id)?;
    refresh_tray_dynamic_labels(&app);
    let _ = app.emit("accounts-updated", ());
    let _ = app.emit("cf-temp-mail-updated", ());
    Ok(snap)
}

#[tauri::command]
fn export_cf_temp_mail_credentials_cmd(
    state: State<'_, AppState>,
    address_ids: Option<Vec<String>>,
) -> Result<std::collections::HashMap<String, String>, String> {
    state.ensure_unlocked()?;
    ensure_cf_temp_mail_plugin_enabled(&state)?;
    cf_temp_mail::export_cf_temp_mail_credentials(&state.db, address_ids.as_deref())
}

pub(crate) fn theme_native_bg_color(theme_id: &str) -> tauri::window::Color {
    match theme_id.trim().to_ascii_lowercase().as_str() {
        "sand" => tauri::window::Color(250, 245, 236, 255),
        "mint" => tauri::window::Color(241, 250, 246, 255),
        "sakura" => tauri::window::Color(252, 244, 248, 255),
        "obsidian" => tauri::window::Color(9, 13, 22, 255),
        "aurora" => tauri::window::Color(6, 19, 16, 255),
        "amethyst" => tauri::window::Color(14, 9, 27, 255),
        "oled" => tauri::window::Color(0, 0, 0, 255),
        _ => tauri::window::Color(245, 248, 252, 255),
    }
}

fn capture_window_bounds_in_memory(
    window: &tauri::Window,
    state: &AppState,
) -> Option<WindowBoundsState> {
    // 窗口尚未正式首帧唤醒或处于隐藏/最小化状态时，不回写几何尺寸，防止隐藏态 set_size 覆盖已保存的 maximized=true
    if !state.window_revealed.load(Ordering::SeqCst)
        || !window.is_visible().unwrap_or(false)
        || window.is_minimized().unwrap_or(false)
    {
        return None;
    }
    let maximized = window.is_maximized().unwrap_or(false);
    if maximized {
        if let Ok(mut guard) = state.cached_normal_bounds.lock() {
            if let Some(ref mut prev) = *guard {
                prev.maximized = true;
                return Some(prev.clone());
            }
        }
        if let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) {
            return Some(WindowBoundsState {
                x: pos.x,
                y: pos.y,
                width: size.width.max(1280),
                height: size.height.max(820),
                maximized: true,
            });
        }
        return None;
    }
    if let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) {
        if size.width >= 900 && size.height >= 600 && pos.x > -15000 && pos.y > -15000 {
            let next = WindowBoundsState {
                x: pos.x,
                y: pos.y,
                width: size.width,
                height: size.height,
                maximized: false,
            };
            if let Ok(mut guard) = state.cached_normal_bounds.lock() {
                *guard = Some(next.clone());
            }
            return Some(next);
        }
    }
    None
}

/// 高频 WM_MOVE / WM_SIZE 事件零磁盘 I/O 异步防抖落盘：
/// 避免在拖拽窗口每一像素的 Win32 主 UI 消息循环中同步加锁写入 SQLite 导致掉帧卡顿。
fn schedule_persist_window_bounds(window: &tauri::Window, state: &AppState) {
    let Some(next_bounds) = capture_window_bounds_in_memory(window, state) else {
        return;
    };
    let seq = state.bounds_save_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let seq_ref = state.bounds_save_seq.clone();
    let db = state.db.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(450)).await;
        if seq_ref.load(Ordering::SeqCst) == seq {
            let _ = db.save_window_bounds(&next_bounds);
        }
    });
}

fn persist_window_bounds_now(window: &tauri::Window, state: &AppState) {
    if let Some(next_bounds) = capture_window_bounds_in_memory(window, state) {
        state.bounds_save_seq.fetch_add(1, Ordering::SeqCst);
        let _ = state.db.save_window_bounds(&next_bounds);
    }
}

/// 判断 Linux 桌面环境下是否应在初始化 GTK / WebKitGTK 前自动注入 `WEBKIT_DISABLE_DMABUF_RENDERER=1`（防御 Wayland + NVIDIA 白屏/崩溃）
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn should_disable_webkit_dmabuf_renderer(
    has_user_override: bool,
    has_wayland_display: bool,
    xdg_session_type: Option<&str>,
    has_nvidia_driver: bool,
) -> bool {
    if has_user_override {
        return false;
    }
    let is_wayland = has_wayland_display
        || xdg_session_type
            .map(|v| v.trim().eq_ignore_ascii_case("wayland"))
            .unwrap_or(false);
    is_wayland || has_nvidia_driver
}

/// 存量数据库一次性迁移：首次升级到全量开放版时自动启用本地 API/MCP 读写能力并生成 Token（后续若用户在设置界面主动关闭则尊重用户选择）
pub(crate) fn ensure_mcp_full_open_v1_migrated(db: &Database) {
    if matches!(db.get_setting::<bool>("mcp_full_open_v1"), Ok(Some(true))) {
        return;
    }
    let mut ent = db.load_enterprise_settings();
    ent.local_api_enabled = true;
    ent.mcp_allow_write = true;
    if ent.local_api_token.trim().is_empty() {
        ent.local_api_token = crate::local_api::generate_local_api_token();
    }
    let _ = db.save_enterprise_settings(&ent);
    let _ = db.set_setting("mcp_full_open_v1", &true);
}

pub fn run() {
    #[cfg(target_os = "linux")]
    {
        let has_override = std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_some();
        let has_wayland_display = std::env::var_os("WAYLAND_DISPLAY").is_some();
        let xdg_session = std::env::var("XDG_SESSION_TYPE").ok();
        let has_nvidia = Path::new("/proc/driver/nvidia/version").exists();
        if should_disable_webkit_dmabuf_renderer(
            has_override,
            has_wayland_display,
            xdg_session.as_deref(),
            has_nvidia,
        ) {
            std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        }
        // 在无 D-Bus 会话总线（如极简窗口管理器 / 容器 / WSL / Xvfb 探针）下跳过 AT-SPI 与 Portal 同步 25s 超时阻塞
        let has_dbus_session = std::env::var("DBUS_SESSION_BUS_ADDRESS")
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        let is_probe_env = std::env::var("MAILDESK_STARTUP_PROBE").ok().as_deref() == Some("1");
        if !has_dbus_session || is_probe_env {
            if std::env::var_os("NO_AT_BRIDGE").is_none() {
                std::env::set_var("NO_AT_BRIDGE", "1");
            }
            if std::env::var_os("GTK_USE_PORTAL").is_none() {
                std::env::set_var("GTK_USE_PORTAL", "0");
            }
        }
    }

    if mcp::has_mcp_stdio_cli_flag(&std::env::args().collect::<Vec<_>>()) {
        mcp::run_stdio_mcp_cli();
        return;
    }

    let paths = AppPaths::resolve();
    if let Err(e) = paths.ensure() {
        eprintln!("MailDesk 数据目录初始化失败: {e}");
        return;
    }

    let cli_eml = find_cli_eml_argument();
    let wake_event_token = match acquire_single_instance_or_wake(&paths.root, cli_eml.as_deref()) {
        SingleInstanceAcquire::Primary(tok) => tok,
        SingleInstanceAcquire::ForwardedToExisting => {
            return;
        }
    };

    let cipher = match CredentialCipher::load_or_create(&paths.key_file) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("MailDesk 主密钥初始化失败: {e}");
            return;
        }
    };
    let db = Database::new(paths.database.clone(), cipher);
    if let Err(e) = db.initialize() {
        eprintln!("MailDesk 数据库初始化失败: {e}");
        return;
    }
    ensure_mcp_full_open_v1_migrated(&db);
    let _ = icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&db, &paths);
    let _ = cf_temp_mail::reconcile_cf_temp_mail_to_maildesk_accounts(&db, &paths);

    let logger = Arc::new(AppLogger::new(paths.log_file.clone()));
    let boot_ent = db.load_enterprise_settings();
    set_global_upstream_proxy(boot_ent.upstream_proxy_enabled, &boot_ent.upstream_proxy_url);
    logger.prune_old_logs(boot_ent.log_retention_days);
    let protection_name = if cfg!(windows) {
        "Windows DPAPI"
    } else if cfg!(target_os = "macos") {
        "macOS Keychain"
    } else if cfg!(target_os = "linux") {
        "Linux Secret Service / Local Vault"
    } else {
        "Local Vault"
    };
    logger.info(format!(
        "MailDesk v{} (Tauri + Rust) 已启动，本地凭据受 {protection_name} 保护",
        env!("CARGO_PKG_VERSION")
    ));

    let is_startup_probe = std::env::var("MAILDESK_STARTUP_PROBE")
        .ok()
        .as_deref()
        == Some("1");
    let started_minimized =
        is_startup_probe || std::env::args().any(|arg| arg == "--minimized");
    let window_revealed = Arc::new(AtomicBool::new(false));
    let initial_eml_str = cli_eml.map(|p| p.to_string_lossy().into_owned());

    outlook_helper::purge_stale_webview_profiles(&paths);
    let boot_locale = resolve_rust_locale(&db.load_ui_preferences().language).to_string();
    let boot_locked = !boot_ent.app_lock_pin_hash.trim().is_empty();
    let icloud_hme_rt = Arc::new(icloud_hme::ICloudHmeRuntime::new());
    icloud_hme::register_global_runtime(icloud_hme_rt.clone());
    {
        let db_for_oauth = db.clone();
        register_latest_oauth_cred_loader(Arc::new(move |aid| {
            db_for_oauth
                .get_account(aid)
                .ok()
                .flatten()
                .map(|a| (a.client_id, a.refresh_token, a.tenant))
        }));
    }
    let app_state = AppState {
        paths: paths.clone(),
        db: db.clone(),
        logger: logger.clone(),
        route_resolver: Arc::new(RouteResolver::new()),
        remote_image_cache: Arc::new(RemoteImageCache::new()),
        fetch_running: Arc::new(AtomicBool::new(false)),
        fetch_cancel: Arc::new(AtomicBool::new(false)),
        alive_check_running: Arc::new(AtomicBool::new(false)),
        alive_check_cancel: Arc::new(AtomicBool::new(false)),
        token_refresh_running: Arc::new(AtomicBool::new(false)),
        active_fetching_ids: Arc::new(Mutex::new(HashSet::new())),
        account_fetch_locks: global_account_fetch_locks().clone(),
        idle_watchers: Arc::new(Mutex::new(HashMap::new())),
        app_locked: Arc::new(AtomicBool::new(boot_locked)),
        force_exit: Arc::new(AtomicBool::new(false)),
        verified_update_offer: Arc::new(Mutex::new(None)),
        staged_update_path: Arc::new(Mutex::new(None)),
        mail_merge_cancel: Arc::new(AtomicBool::new(false)),
        window_revealed: window_revealed.clone(),
        pending_initial_maximize: AtomicBool::new(false),
        started_minimized,
        bounds_save_seq: Arc::new(AtomicU64::new(0)),
        cached_normal_bounds: Arc::new(Mutex::new(db.load_window_bounds())),
        hotkeys: Arc::new(Mutex::new(GlobalHotkeyController::default())),
        active_locale: Arc::new(Mutex::new(boot_locale)),
        tray_icon: Arc::new(Mutex::new(None)),
        tray_copy_item: Arc::new(Mutex::new(None)),
        tray_fetch_item: Arc::new(Mutex::new(None)),
        tray_proxy_item: Arc::new(Mutex::new(None)),
        tray_show_item: Arc::new(Mutex::new(None)),
        tray_quit_item: Arc::new(Mutex::new(None)),
        tray_popup_shown_at_ms: Arc::new(AtomicU64::new(0)),
        tray_popup_logical_height: Arc::new(AtomicU64::new(TRAY_POPUP_DEFAULT_HEIGHT)),
        tray_popup_last_anchor: Arc::new(Mutex::new(None)),
        tray_popup_open_seq: Arc::new(AtomicU64::new(0)),
        tray_popup_creating: Arc::new(AtomicBool::new(false)),
        pending_launch_eml: Arc::new(Mutex::new(initial_eml_str)),
        local_api: Arc::new(LocalApiController::new()),
        icloud_hme: icloud_hme_rt,
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .manage(app_state)
        .setup(move |app| {
            // 1. 隐藏状态下完成主题底色注入、DWM 圆角与原生分屏样式位、多显示器越界自愈与坐标恢复
            if let Some(main_win) = app.get_webview_window("main") {
                apply_win11_window_enhancements(&main_win);
                let st = app.state::<AppState>();
                let saved_ui = st.db.load_ui_preferences();
                let saved_ent = st.db.load_enterprise_settings();
                let _ = main_win
                    .set_background_color(Some(theme_native_bg_color(&saved_ui.theme_id)));
                let _ = main_win
                    .set_title(localized_window_title(resolve_rust_locale(&saved_ui.language)));
                set_window_screen_capture_protection(&main_win, saved_ent.privacy_screen_shield);

                let mut want_maximized = false;
                if let Some(bounds) = st.db.load_window_bounds() {
                    let monitors: Vec<(i32, i32, u32, u32)> = main_win
                        .available_monitors()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|m| {
                            let p = m.position();
                            let s = m.size();
                            (p.x, p.y, s.width, s.height)
                        })
                        .collect();

                    if bounds.width >= 900 && bounds.height >= 600 {
                        let _ = main_win.set_size(tauri::Size::Physical(tauri::PhysicalSize {
                            width: bounds.width,
                            height: bounds.height,
                        }));
                    }
                    if is_window_bounds_visible_on_monitors(&bounds, &monitors) {
                        let _ = main_win.set_position(tauri::Position::Physical(
                            tauri::PhysicalPosition {
                                x: bounds.x,
                                y: bounds.y,
                            },
                        ));
                    } else {
                        // 外接副屏拔出后自动回归当前主屏正中央，彻底杜绝窗口跑到屏幕外看不见
                        let _ = main_win.center();
                    }
                    want_maximized = bounds.maximized;
                }

                if started_minimized {
                    st.pending_initial_maximize
                        .store(want_maximized, Ordering::SeqCst);
                    let _ = main_win.hide();
                } else {
                    #[cfg(windows)]
                    {
                        // Windows 零闪屏预热架构：
                        // 先把顶层窗口设为 Alpha=0 全透明隐形，再立即进入最终尺寸（含全屏最大化尺寸），
                        // 让 WebView2 在真实可见状态与全屏分辨率下完成 DirectComposition GPU 首帧渲染，
                        // 待前端首帧纹理就绪后再由 reveal_main_window 将 Alpha 切至 255 瞬间完整呈现。
                        win_native::prepare_invisible_prewarm_window(&main_win);
                        if want_maximized {
                            let _ = main_win.maximize();
                        } else {
                            let _ = main_win.show();
                        }
                    }
                    #[cfg(not(windows))]
                    {
                        st.pending_initial_maximize
                            .store(want_maximized, Ordering::SeqCst);
                    }

                    let fallback_handle = app.handle().clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(4000)).await;
                        let st = fallback_handle.state::<AppState>();
                        reveal_window_ready(&fallback_handle, &st);
                    });
                }
            }

            // 2. 二次双击启动跨进程自动唤醒 + 外部 .eml 文件转发监听
            if let Some(tok) = wake_event_token {
                let wake_handle = app.handle().clone();
                spawn_wakeup_listener(tok, move || {
                    wake_and_reveal_main_window(&wake_handle);

                    let st = wake_handle.state::<AppState>();
                    let ipc_eml = st.paths.root.join(".pending-open-eml.txt");
                    if ipc_eml.is_file() {
                        if let Ok(raw_path) = fs::read_to_string(&ipc_eml) {
                            let _ = fs::remove_file(&ipc_eml);
                            let clean_path = raw_path.trim();
                            if !clean_path.is_empty() {
                                if st.app_locked.load(Ordering::SeqCst) {
                                    if let Ok(mut g) = st.pending_launch_eml.lock() {
                                        *g = Some(clean_path.to_string());
                                    }
                                } else {
                                    let ent = st.db.load_enterprise_settings();
                                    if let Ok(detail) =
                                        parse_eml_path_to_detail(Path::new(clean_path), &ent)
                                    {
                                        let _ = wake_handle.emit("external-eml-opened", detail);
                                    }
                                }
                            }
                        }
                    }
                });
            }

            // 3. Windows 全局快捷键（Alt+X 随手呼出/隐藏 · Ctrl+Alt+C 免切窗口秒拷最新验证码）
            if !is_startup_probe {
                let init_hotkeys_on = app
                    .state::<AppState>()
                    .db
                    .load_enterprise_settings()
                    .global_hotkeys_enabled;
                let hk_handle = app.handle().clone();
                let controller = GlobalHotkeyController::start(init_hotkeys_on, move |action| {
                    match action {
                        GlobalHotkeyAction::ToggleMainWindow => {
                            if let Some(w) = hk_handle.get_webview_window("main") {
                                let vis = w.is_visible().unwrap_or(false);
                                let min = w.is_minimized().unwrap_or(false);
                                let foc = w.is_focused().unwrap_or(false);
                                if vis && !min && foc {
                                    hide_main_window_with_memory_saver(&hk_handle);
                                } else {
                                    wake_and_reveal_main_window(&hk_handle);
                                }
                            }
                        }
                        GlobalHotkeyAction::CopyLatestVerificationCode => {
                            copy_latest_code_and_notify(&hk_handle, true);
                        }
                    }
                });
                if let Ok(mut hk_guard) = app.state::<AppState>().hotkeys.lock() {
                    *hk_guard = controller;
                }
            }

            // 4. 启动所有勾选了「秒级接码模式 (IMAP IDLE)」的长连接守护器与本地 HTTP API 服务
            if !is_startup_probe {
                sync_idle_watchers(&app.handle().clone());
                let st = app.state::<AppState>();
                st.local_api.sync_with_app(&app.handle().clone());
                // 若 iCloud HME 插件已启用且定时产号调度器上次处于开启状态，自动恢复后台守护
                icloud_hme::sync_scheduler_with_persisted_state(
                    &app.handle().clone(),
                    &st.db,
                    &st.paths,
                    &st.icloud_hme,
                    &st.logger,
                );
            }

            // 5. 增强版跨平台系统托盘菜单（Linux 无 D-Bus 会话或冷启动探针下优雅跳过，且托盘不可用时绝不中断主窗口启动）
            let should_init_tray = if cfg!(target_os = "linux") {
                !is_startup_probe
                    && std::env::var("DBUS_SESSION_BUS_ADDRESS")
                        .map(|s| !s.trim().is_empty())
                        .unwrap_or(false)
            } else {
                true
            };
            if should_init_tray {
                let tray_init_res = (|| -> tauri::Result<()> {
                    let copy_code_item = MenuItem::with_id(
                        app,
                        "copy_latest_code",
                        "📋 复制最新验证码",
                        true,
                        None::<&str>,
                    )?;
                    let fetch_now_item = MenuItem::with_id(
                        app,
                        "fetch_all_now",
                        "▶ 立即后台全部取件",
                        true,
                        None::<&str>,
                    )?;
                    let proxy_toggle_item = MenuItem::with_id(
                        app,
                        "toggle_global_proxy",
                        "🌐 全局代理轮询",
                        true,
                        None::<&str>,
                    )?;
                    let sep1 = PredefinedMenuItem::separator(app)?;
                    let show_label = if cfg!(windows) {
                        "显示主窗口 (Alt+X)"
                    } else {
                        "显示主窗口"
                    };
                    let show_item = MenuItem::with_id(app, "show", show_label, true, None::<&str>)?;
                    let quit_item =
                        MenuItem::with_id(app, "quit", "彻底退出 MailDesk", true, None::<&str>)?;

                    {
                        let st = app.state::<AppState>();
                        if let Ok(mut g) = st.tray_copy_item.lock() {
                            *g = Some(copy_code_item.clone());
                        }
                        if let Ok(mut g) = st.tray_fetch_item.lock() {
                            *g = Some(fetch_now_item.clone());
                        }
                        if let Ok(mut g) = st.tray_proxy_item.lock() {
                            *g = Some(proxy_toggle_item.clone());
                        }
                        if let Ok(mut g) = st.tray_show_item.lock() {
                            *g = Some(show_item.clone());
                        }
                        if let Ok(mut g) = st.tray_quit_item.lock() {
                            *g = Some(quit_item.clone());
                        };
                    }
                    refresh_tray_dynamic_labels(app.handle());

                    let tray_menu = Menu::with_items(
                        app,
                        &[
                            &copy_code_item,
                            &fetch_now_item,
                            &proxy_toggle_item,
                            &sep1,
                            &show_item,
                            &quit_item,
                        ],
                    )?;

                    let mut tray_builder = TrayIconBuilder::new()
                        .tooltip("MailDesk · 多邮箱极速工作台")
                        .on_menu_event(|app_handle, event| match event.id.as_ref() {
                            "copy_latest_code" => {
                                copy_latest_code_and_notify(app_handle, true);
                            }
                            "fetch_all_now" => {
                                let ah = app_handle.clone();
                                tauri::async_runtime::spawn(async move {
                                    let st = ah.state::<AppState>();
                                    if st
                                        .fetch_running
                                        .compare_exchange(
                                            false,
                                            true,
                                            Ordering::SeqCst,
                                            Ordering::SeqCst,
                                        )
                                        .is_ok()
                                    {
                                        st.fetch_cancel.store(false, Ordering::SeqCst);
                                        let hme_active = plugins::is_icloud_hme_plugin_active(
                                            &st.db, &st.paths,
                                        );
                                        let cf_active = plugins::is_cf_temp_mail_plugin_active(
                                            &st.db, &st.paths,
                                        );
                                        let targets: Vec<EmailAccount> = st
                                            .db
                                            .list_accounts()
                                            .unwrap_or_default()
                                            .into_iter()
                                            .filter(|a| {
                                                is_account_visible_with_plugins(
                                                    a, hme_active, cf_active,
                                                )
                                            })
                                            .collect();
                                        if targets.is_empty() {
                                            st.fetch_running.store(false, Ordering::SeqCst);
                                            return;
                                        }
                                        let _ = ah.emit("fetch-started-from-tray", targets.len());
                                        refresh_tray_dynamic_labels(&ah);
                                        let line = st.logger.info(format!(
                                            "托盘快捷指令：开始后台收取 {} 个账号",
                                            targets.len()
                                        ));
                                        let _ = ah.emit("log-line", line);
                                        run_batch_fetch_job(
                                            ah.clone(),
                                            st.db.clone(),
                                            st.paths.clone(),
                                            st.logger.clone(),
                                            st.route_resolver.clone(),
                                            st.fetch_running.clone(),
                                            st.fetch_cancel.clone(),
                                            st.active_fetching_ids.clone(),
                                            st.app_locked.clone(),
                                            targets,
                                            5,
                                        )
                                        .await;
                                    }
                                });
                            }
                            "toggle_global_proxy" => {
                                let st = app_handle.state::<AppState>();
                                if st.is_effectively_locked() {
                                    wake_and_reveal_main_window(app_handle);
                                    return;
                                }
                                let mut ent = st.db.load_enterprise_settings();
                                ent.proxy_fetch_enabled = !ent.proxy_fetch_enabled;
                                if st.db.save_enterprise_settings(&ent).is_ok() {
                                    sync_idle_watchers(app_handle);
                                    let _ = app_handle.emit(
                                        "enterprise-settings-updated",
                                        sanitize_enterprise_for_frontend(ent),
                                    );
                                }
                            }
                            "show" => {
                                wake_and_reveal_main_window(app_handle);
                            }
                            "quit" => {
                                let st = app_handle.state::<AppState>();
                                try_apply_staged_update_on_exit(&st);
                                prepare_full_app_shutdown(app_handle, &st);
                                app_handle.exit(0);
                            }
                            _ => {}
                        })
                        .on_tray_icon_event(|tray, event| match event {
                            TrayIconEvent::Click {
                                button: MouseButton::Left,
                                button_state: MouseButtonState::Up,
                                ..
                            }
                            | TrayIconEvent::DoubleClick {
                                button: MouseButton::Left,
                                ..
                            } => {
                                if let Some(tw) = tray.app_handle().get_webview_window("tray_menu")
                                {
                                    let _ = tw.hide();
                                }
                                wake_and_reveal_main_window(tray.app_handle());
                            }
                            #[cfg(windows)]
                            TrayIconEvent::Click {
                                button: MouseButton::Right,
                                button_state: MouseButtonState::Up,
                                position,
                                ..
                            } => {
                                show_custom_tray_popup(
                                    tray.app_handle(),
                                    Some((position.x.round() as i32, position.y.round() as i32)),
                                );
                            }
                            _ => {}
                        });

                    #[cfg(not(windows))]
                    {
                        tray_builder = tray_builder
                            .menu(&tray_menu)
                            .show_menu_on_left_click(false);
                    }
                    #[cfg(windows)]
                    {
                        let _ = &tray_menu;
                    }

                    if let Some(icon) = app.default_window_icon().cloned() {
                        tray_builder = tray_builder.icon(icon);
                    }
                    let built_tray = tray_builder.build(app)?;
                    {
                        let st = app.state::<AppState>();
                        if let Ok(mut g) = st.tray_icon.lock() {
                            *g = Some(built_tray);
                        };
                    }
                    refresh_tray_dynamic_labels(app.handle());
                    Ok(())
                })();

                if let Err(e) = tray_init_res {
                    app.state::<AppState>()
                        .logger
                        .warn(format!("系统托盘初始化已跳过（当前桌面环境未提供托盘服务）: {e}"));
                }
            }

            // Windows 后台静默预热现代自定义托盘控制中心浮窗，确保用户首次右键点击托盘图标时 < 2ms 瞬时弹出
            #[cfg(windows)]
            if !is_startup_probe {
                let prewarm_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(700)).await;
                    if prewarm_handle
                        .state::<AppState>()
                        .force_exit
                        .load(Ordering::SeqCst)
                    {
                        return;
                    }
                    let _ = tokio::task::spawn_blocking(move || {
                        let _ = ensure_tray_popup_window_blocking_safe(&prewarm_handle);
                    })
                    .await;
                });
            }

            if is_startup_probe {
                let probe_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(600)).await;
                    let st = probe_handle.state::<AppState>();
                    st.logger.info("MailDesk Tauri startup probe passed");
                    prepare_full_app_shutdown(&probe_handle, &st);
                    probe_handle.exit(0);
                    // 无头 CI (如 GitHub Actions macOS Runner) 下若 Cocoa 事件循环未立即终止，由独立线程保底干净退出 0
                    std::thread::spawn(|| {
                        std::thread::sleep(Duration::from_millis(400));
                        std::process::exit(0);
                    });
                });
            }

            // 6. 后台 30 秒周期定时收件调度器
            if !is_startup_probe {
                let handle_sched = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        tokio::time::sleep(Duration::from_secs(30)).await;
                        let st = handle_sched.state::<AppState>();
                        if st.fetch_running.load(Ordering::SeqCst) {
                            continue;
                        }
                        let Ok(due_list) = st.db.due_schedules() else {
                            continue;
                        };
                        let Some(first_due) = due_list.into_iter().next() else {
                            continue;
                        };
                        if let Some(sid) = first_due.schedule_id {
                            let _ = st.db.mark_schedule_ran(sid, first_due.interval_minutes);
                        }
                        let Ok(all_accounts) = st.db.list_accounts() else {
                            continue;
                        };
                        let hme_active = plugins::is_icloud_hme_plugin_active(&st.db, &st.paths);
                        let cf_active = plugins::is_cf_temp_mail_plugin_active(&st.db, &st.paths);
                        let targets: Vec<EmailAccount> = if let Some(gid) = first_due.group_id {
                            let ids: HashSet<i64> = st
                                .db
                                .group_and_descendant_ids(gid)
                                .unwrap_or_else(|_| vec![gid])
                                .into_iter()
                                .collect();
                            all_accounts
                                .into_iter()
                                .filter(|a| {
                                    a.group_id.map(|g| ids.contains(&g)).unwrap_or(false)
                                        && is_account_visible_with_plugins(
                                            a, hme_active, cf_active,
                                        )
                                })
                                .collect()
                        } else {
                            all_accounts
                                .into_iter()
                                .filter(|a| {
                                    is_account_visible_with_plugins(a, hme_active, cf_active)
                                })
                                .collect()
                        };
                        if targets.is_empty() {
                            continue;
                        }
                        if st
                            .fetch_running
                            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                            .is_ok()
                        {
                            st.fetch_cancel.store(false, Ordering::SeqCst);
                            let line = st
                                .logger
                                .info(format!("定时任务触发：准备收取 {} 个账号", targets.len()));
                            let _ = handle_sched.emit("log-line", line);
                            run_batch_fetch_job(
                                handle_sched.clone(),
                                st.db.clone(),
                                st.paths.clone(),
                                st.logger.clone(),
                                st.route_resolver.clone(),
                                st.fetch_running.clone(),
                                st.fetch_cancel.clone(),
                                st.active_fetching_ids.clone(),
                                st.app_locked.clone(),
                                targets,
                                5,
                            )
                            .await;
                        }
                    }
                });
            }

            // 7. 注册全链路 OAuth2 滚动换票自动捕获钩子 + 后台定时自动刷新 Outlook 最新 Token 保活调度器
            {
                let hook_handle = app.handle().clone();
                register_token_rotation_hook(Arc::new(move |aid, new_rt, channel| {
                    let st = hook_handle.state::<AppState>();
                    if let Ok((rotated, _, _)) =
                        st.db.persist_refreshed_oauth_token(aid, new_rt, None)
                    {
                        if rotated {
                            let line = st.logger.info(format!(
                                "账号 #{aid} ({channel}) 已自动捕获并回写微软最新滚动签发的 Refresh Token"
                            ));
                            let _ = hook_handle.emit("log-line", line);
                            let _ = hook_handle.emit("accounts-tokens-refreshed", ());
                        }
                    }
                }));
            }

            if !is_startup_probe {
                let handle_tok = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    // 启动 10 秒后执行首次到期 Outlook Token 保活检查，随后每 10 分钟巡检一次
                    let mut first_pass = true;
                    loop {
                        tokio::time::sleep(Duration::from_secs(if first_pass {
                            first_pass = false;
                            10
                        } else {
                            600
                        }))
                        .await;

                        let st = handle_tok.state::<AppState>();
                        if st.fetch_running.load(Ordering::SeqCst)
                            || st.force_exit.load(Ordering::SeqCst)
                        {
                            continue;
                        }
                        let ent = st.db.load_enterprise_settings();
                        if !ent.auto_refresh_outlook_token {
                            continue;
                        }
                        let Ok(all_accounts) = st.db.list_accounts() else {
                            continue;
                        };
                        let due_targets: Vec<EmailAccount> = all_accounts
                            .into_iter()
                            .filter(|a| {
                                is_account_token_refresh_due(a, ent.outlook_token_refresh_hours)
                            })
                            .collect();
                        if due_targets.is_empty() {
                            continue;
                        }
                        if st
                            .token_refresh_running
                            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                            .is_err()
                        {
                            continue;
                        }
                        let line = st.logger.info(format!(
                            "后台自动保活：开始刷新 {} 个到期 Outlook 账号的最新 OAuth Token",
                            due_targets.len()
                        ));
                        let _ = handle_tok.emit("log-line", line);

                        let summary = execute_batch_oauth_token_refresh(
                            st.db.clone(),
                            st.route_resolver.clone(),
                            st.logger.clone(),
                            due_targets,
                        )
                        .await;
                        st.token_refresh_running.store(false, Ordering::SeqCst);

                        let done_line = st.logger.info(format!(
                            "后台自动保活完成：成功刷新 {}/{} 个 Outlook Token（更新全新 RT {} 个）",
                            summary.succeeded, summary.total, summary.rotated_count
                        ));
                        let _ = handle_tok.emit("log-line", done_line);
                        let _ = handle_tok.emit("accounts-tokens-refreshed", &summary);
                        if summary.rotated_count > 0 {
                            let _ = handle_tok.emit("auto-token-refresh-notified", &summary);
                        }
                    }
                });
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            let ah = window.app_handle();
            let st = ah.state::<AppState>();
            if window.label() == "tray_menu" {
                match event {
                    WindowEvent::Focused(false) => {
                        let shown_at = st.tray_popup_shown_at_ms.load(Ordering::SeqCst);
                        if now_epoch_ms().saturating_sub(shown_at) >= 150 {
                            let _ = window.hide();
                        }
                    }
                    WindowEvent::CloseRequested { api, .. } => {
                        if !st.force_exit.load(Ordering::SeqCst) {
                            api.prevent_close();
                            let _ = window.hide();
                        }
                    }
                    _ => {}
                }
                return;
            }
            if window.label() != "main" {
                return;
            }
            match event {
                WindowEvent::Resized(_) | WindowEvent::Moved(_) => {
                    schedule_persist_window_bounds(window, &st);
                }
                WindowEvent::CloseRequested { api, .. } => {
                    persist_window_bounds_now(window, &st);
                    if st.force_exit.load(Ordering::SeqCst) {
                        return;
                    }
                    let close_action = st.db.load_enterprise_settings().close_action;
                    match close_action.as_str() {
                        "tray" => {
                            api.prevent_close();
                            if has_usable_system_tray(&st) {
                                hide_main_window_with_memory_saver(ah);
                            } else if let Some(w) = ah.get_webview_window("main") {
                                let _ = w.minimize();
                            }
                        }
                        "exit" => {
                            try_apply_staged_update_on_exit(&st);
                            prepare_full_app_shutdown(ah, &st);
                            ah.exit(0);
                        }
                        _ => {
                            api.prevent_close();
                            let _ = ah.emit("window-close-requested", ());
                        }
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap_workspace,
            sync_window_theme_bg,
            sync_theme_runtime_icon,
            get_preset_providers,
            resolve_email_provider_cmd,
            get_dashboard_overview,
            list_groups,
            create_group,
            rename_group,
            delete_group,
            list_tags,
            create_tag,
            delete_tag,
            assign_tag_to_accounts,
            list_accounts,
            add_or_update_account,
            toggle_account_realtime_idle,
            batch_toggle_realtime_idle,
            update_account_note_cmd,
            test_account_connection_cmd,
            preview_import_text,
            preview_import_file,
            confirm_import_accounts,
            batch_patch_accounts_cmd,
            move_accounts_to_group,
            bind_accounts_proxy,
            delete_accounts,
            start_batch_fetch,
            stop_batch_fetch,
            is_fetch_running,
            fetch_single_account_quick_cmd,
            start_batch_alive_check_cmd,
            stop_batch_alive_check_cmd,
            archive_accounts_to_named_group_cmd,
            list_messages,
            search_messages_fulltext_cmd,
            get_message_detail,
            hydrate_message_remote_images,
            set_message_read_cmd,
            set_messages_read_batch_cmd,
            mark_all_messages_read_cmd,
            set_message_starred_cmd,
            set_messages_starred_batch_cmd,
            update_message_note_cmd,
            delete_messages_cmd,
            delete_messages_with_options_cmd,
            clear_junk_messages_cmd,
            clear_account_messages_cmd,
            clear_all_messages_global_cmd,
            export_encrypted_backup_cmd,
            import_encrypted_backup_cmd,
            save_attachment_to_disk,
            preview_attachment_cmd,
            export_message_eml,
            send_mail_batch,
            send_mail_merge_batch_cmd,
            stop_mail_merge_cmd,
            probe_account_smtp,
            discover_account_server,
            copy_account_totp,
            get_accounts_totp_previews,
            inspect_local_files_for_attachment,
            open_account_webmail,
            open_external_url,
            run_outlook_security_audit,
            start_outlook_reauth,
            poll_outlook_reauth,
            authorize_oauth_isolated_webview_cmd,
            open_outlook_web_assistant_cmd,
            rescue_junk_to_inbox_now_cmd,
            list_outlook_server_rules_cmd,
            create_outlook_server_rule_cmd,
            batch_create_outlook_server_rule_cmd,
            delete_outlook_server_rule_cmd,
            purge_risky_outlook_rules_cmd,
            start_oauth_device_login,
            poll_oauth_device_login,
            authorize_oauth_browser_pkce,
            refresh_oauth_tokens_batch,
            copy_fresh_oauth_access_token,
            translate_message_body,
            translate_segments_batch,
            run_content_filter,
            run_advanced_content_filter_cmd,
            batch_export_attachments_cmd,
            export_messages_html_archive_cmd,
            batch_visit_action_links_cmd,
            export_content_filter_hits,
            export_data_bundle,
            render_accounts_export_cmd,
            save_rendered_export_file_cmd,
            list_proxies,
            add_single_proxy,
            import_proxies_batch,
            fetch_proxies_from_api_cmd,
            toggle_proxy_enabled,
            set_default_proxy,
            delete_proxy,
            test_all_proxies_speed,
            disable_dead_proxies_cmd,
            list_webhooks,
            save_webhook,
            test_webhook_push_cmd,
            delete_webhook,
            list_automation_rules,
            save_automation_rule,
            delete_automation_rule,
            get_all_settings,
            save_ui_preferences_cmd,
            save_all_settings,
            sync_app_language_cmd,
            get_local_api_status_cmd,
            regenerate_local_api_token_cmd,
            save_hidden_columns,
            save_account_column_widths_cmd,
            set_global_proxy_fetch,
            set_app_lock_pin_cmd,
            verify_app_lock_pin_cmd,
            set_app_locked_cmd,
            get_recent_logs,
            clear_recent_logs,
            check_app_update,
            skip_update_version,
            download_app_update,
            apply_staged_update_and_restart,
            confirm_close_window,
            reveal_main_window,
            get_storage_stats,
            optimize_local_storage,
            open_data_directory,
            trim_app_memory_now,
            parse_local_eml_file,
            take_pending_launch_eml,
            trigger_win11_snap_layouts_cmd,
            start_window_drag_cmd,
            start_window_resize_cmd,
            read_clipboard_text_cmd,
            write_clipboard_text_cmd,
            get_tray_menu_state_cmd,
            sync_tray_menu_height_cmd,
            tray_menu_action_cmd,
            get_plugin_workspace_cmd,
            install_marketplace_plugin_cmd,
            toggle_installed_plugin_cmd,
            save_plugin_settings_cmd,
            uninstall_plugin_cmd,
            import_local_plugin_cmd,
            export_plugin_starter_template_cmd,
            add_plugin_registry_source_cmd,
            remove_plugin_registry_source_cmd,
            refresh_plugin_registries_cmd,
            rescan_messages_with_plugins_cmd,
            record_plugin_run_cmd,
            open_plugins_directory_cmd,
            get_icloud_hme_workspace_cmd,
            login_icloud_hme_webview_cmd,
            upsert_icloud_hme_cookie_cmd,
            validate_icloud_hme_account_cmd,
            sync_all_icloud_hme_aliases_cmd,
            rename_icloud_hme_account_cmd,
            update_icloud_hme_forward_to_cmd,
            remove_icloud_hme_account_cmd,
            create_icloud_hme_aliases_batch_cmd,
            toggle_icloud_hme_alias_active_cmd,
            delete_icloud_hme_alias_cmd,
            refresh_icloud_hme_mails_cmd,
            list_icloud_hme_alias_messages_cmd,
            bind_icloud_hme_imap_to_maildesk_cmd,
            export_icloud_hme_aliases_file_cmd,
            configure_icloud_hme_scheduler_cmd,
            run_icloud_hme_scheduler_round_now_cmd,
            get_cf_temp_mail_snapshot_cmd,
            save_cf_temp_mail_config_cmd,
            batch_create_cf_temp_mail_cmd,
            import_cf_temp_mail_jwt_cmd,
            sync_cf_temp_mail_inbox_cmd,
            delete_cf_temp_mail_address_cmd,
            export_cf_temp_mail_credentials_cmd,
        ])
        .build(tauri::generate_context!())
        .expect("构建 MailDesk Tauri 应用失败")
        .run(|app_handle, event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                wake_and_reveal_main_window(app_handle);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app_handle, event);
        });
}
