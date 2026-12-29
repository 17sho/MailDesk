use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProtocolType {
    Imap,
    Pop3,
    Graph,
}

impl ProtocolType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Imap => "imap",
            Self::Pop3 => "pop3",
            Self::Graph => "graph",
        }
    }

    pub fn from_str_lossy(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "pop" | "pop3" => Self::Pop3,
            "graph" | "msgraph" | "microsoft_graph" => Self::Graph,
            _ => Self::Imap,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecurityMode {
    Ssl,
    Starttls,
    Plain,
}

impl SecurityMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ssl => "ssl",
            Self::Starttls => "starttls",
            Self::Plain => "plain",
        }
    }

    pub fn from_str_with_port(value: &str, port: u16) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "ssl" | "ssltls" | "ssl/tls" | "implicittls" => Self::Ssl,
            "starttls" | "explicittls" => Self::Starttls,
            "plain" | "none" | "noencryption" | "无加密" => Self::Plain,
            "tls" | "" => {
                if matches!(port, 465 | 993 | 995) {
                    Self::Ssl
                } else {
                    Self::Starttls
                }
            }
            _ => Self::Ssl,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxyType {
    Http,
    Socks5,
}

impl ProxyType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Socks5 => "socks5",
        }
    }

    pub fn from_str_lossy(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "http" | "https" => Self::Http,
            _ => Self::Socks5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PostAction {
    None,
    MarkRead,
    Move,
    Delete,
}

impl PostAction {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::MarkRead => "mark_read",
            Self::Move => "move",
            Self::Delete => "delete",
        }
    }

    pub fn from_str_lossy(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "mark_read" | "markread" => Self::MarkRead,
            "move" => Self::Move,
            "delete" => Self::Delete,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountStatus {
    Disconnected,
    Connecting,
    Success,
    AuthFailed,
    Timeout,
    RateLimited,
    Blocked,
    NetworkError,
    ConfigError,
    Cancelled,
    UnknownError,
}

impl AccountStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Disconnected => "disconnected",
            Self::Connecting => "connecting",
            Self::Success => "success",
            Self::AuthFailed => "auth_failed",
            Self::Timeout => "timeout",
            Self::RateLimited => "rate_limited",
            Self::Blocked => "blocked",
            Self::NetworkError => "network_error",
            Self::ConfigError => "config_error",
            Self::Cancelled => "cancelled",
            Self::UnknownError => "unknown_error",
        }
    }

    pub fn from_str_lossy(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "disconnected" => Self::Disconnected,
            "connecting" => Self::Connecting,
            "success" => Self::Success,
            "auth_failed" => Self::AuthFailed,
            "timeout" => Self::Timeout,
            "rate_limited" => Self::RateLimited,
            "blocked" => Self::Blocked,
            "network_error" => Self::NetworkError,
            "config_error" => Self::ConfigError,
            "cancelled" => Self::Cancelled,
            _ => Self::UnknownError,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Disconnected => "未连接",
            Self::Connecting => "连接中",
            Self::Success => "正常",
            Self::AuthFailed => "鉴权失败",
            Self::Timeout => "连接超时",
            Self::RateLimited => "服务限流",
            Self::Blocked => "服务拒绝",
            Self::NetworkError => "网络错误",
            Self::ConfigError => "配置错误",
            Self::Cancelled => "已停止",
            Self::UnknownError => "未知错误",
        }
    }

    pub fn is_abnormal(&self) -> bool {
        !matches!(self, Self::Success | Self::Disconnected | Self::Connecting)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendStatus {
    Success,
    PartialSuccess,
    ValidationError,
    AuthFailed,
    Timeout,
    RateLimited,
    Blocked,
    RecipientRejected,
    AttachmentTooLarge,
    NetworkError,
    ConfigError,
    ProviderError,
    UnknownError,
}

impl SendStatus {
    pub fn is_success(&self) -> bool {
        matches!(self, Self::Success | Self::PartialSuccess)
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::PartialSuccess => "partial_success",
            Self::ValidationError => "validation_error",
            Self::AuthFailed => "auth_failed",
            Self::Timeout => "timeout",
            Self::RateLimited => "rate_limited",
            Self::Blocked => "blocked",
            Self::RecipientRejected => "recipient_rejected",
            Self::AttachmentTooLarge => "attachment_too_large",
            Self::NetworkError => "network_error",
            Self::ConfigError => "config_error",
            Self::ProviderError => "provider_error",
            Self::UnknownError => "unknown_error",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmailAccount {
    pub account_id: Option<i64>,
    pub email: String,
    pub provider: String,
    pub protocol: ProtocolType,
    pub host: String,
    pub port: u16,
    pub security: SecurityMode,
    pub username: String,
    #[serde(default)]
    pub secret: String,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default = "default_tenant")]
    pub tenant: String,
    #[serde(default)]
    pub oauth_provider: String,
    #[serde(default)]
    pub smtp_host: String,
    #[serde(default)]
    pub smtp_port: u16,
    #[serde(default = "default_security")]
    pub smtp_security: SecurityMode,
    pub proxy_id: Option<i64>,
    #[serde(default = "default_web_auth")]
    pub web_auth_status: String,
    #[serde(default)]
    pub totp_secret: String,
    pub has_totp: bool,
    pub has_oauth: bool,
    #[serde(default)]
    pub realtime_idle: bool,
    #[serde(default)]
    pub note: String,
    pub group_id: Option<i64>,
    #[serde(default)]
    pub tags: Vec<Tag>,
    pub status: AccountStatus,
    pub status_label: String,
    pub status_detail: String,
    pub last_fetch_at: Option<String>,
    #[serde(default)]
    pub token_refreshed_at: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

fn default_tenant() -> String {
    "common".to_string()
}

fn default_security() -> SecurityMode {
    SecurityMode::Ssl
}

fn default_web_auth() -> String {
    "not_configured".to_string()
}

impl EmailAccount {
    /// 刷新派生状态标签并保留完整凭据字段（供本地桌面界面直接查看、一键复制与明文导出）
    pub fn with_hydrated_flags(mut self) -> Self {
        self.has_totp = !self.totp_secret.trim().is_empty();
        self.has_oauth = !self.refresh_token.trim().is_empty() && !self.client_id.trim().is_empty();
        self.status_label = self.status.label().to_string();
        self
    }

    /// 返回脱敏视图（仅用于外部日志或安全审计报告）
    pub fn without_secrets(mut self) -> Self {
        self.has_totp = !self.totp_secret.trim().is_empty();
        self.has_oauth = !self.refresh_token.trim().is_empty() && !self.client_id.trim().is_empty();
        self.status_label = self.status.label().to_string();
        self.secret.clear();
        self.refresh_token.clear();
        self.totp_secret.clear();
        self
    }

    pub fn validate(&self) -> Result<(), String> {
        let email = self.email.trim();
        if email.is_empty() || !email.contains('@') {
            return Err("邮箱地址格式无效".to_string());
        }
        if matches!(self.protocol, ProtocolType::Imap | ProtocolType::Pop3) {
            if self.host.trim().is_empty() {
                return Err("IMAP/POP3 账号必须提供收件服务器地址".to_string());
            }
            if self.port == 0 {
                return Err("收件服务器端口必须在 1-65535 之间".to_string());
            }
        }
        if (!self.smtp_host.trim().is_empty() && self.smtp_port == 0)
            || (self.smtp_host.trim().is_empty() && self.smtp_port != 0)
        {
            return Err("SMTP 服务器与端口必须同时填写或同时留空".to_string());
        }
        Ok(())
    }

    /// 判断是否为配置了 Microsoft OAuth2 (Client ID + Refresh Token) 的 Outlook/Hotmail/Live/M365 账号
    pub fn is_microsoft_oauth(&self) -> bool {
        let cid = self.client_id.trim();
        let rt = self.refresh_token.trim();
        if cid.is_empty() || rt.is_empty() {
            return false;
        }
        if self.oauth_provider.eq_ignore_ascii_case("google")
            || cid.to_ascii_lowercase().ends_with(".apps.googleusercontent.com")
            || self.provider.eq_ignore_ascii_case("gmail")
        {
            return false;
        }
        self.oauth_provider.eq_ignore_ascii_case("microsoft")
            || self.provider.eq_ignore_ascii_case("outlook")
            || uuid::Uuid::parse_str(cid).is_ok()
    }

    /// 生成切换到 Exchange Online IMAP/SMTP XOAUTH2 通道的完整账号副本
    pub fn with_outlook_imap_defaults(&self, alt_host: Option<&str>) -> Self {
        let mut copy = self.clone();
        copy.protocol = ProtocolType::Imap;
        if let Some(h) = alt_host {
            copy.host = h.to_string();
        } else if copy.host.trim().is_empty() {
            copy.host = "outlook.office365.com".to_string();
        }
        if copy.port == 0 {
            copy.port = 993;
        }
        copy.security = SecurityMode::Ssl;
        if copy.smtp_host.trim().is_empty() {
            copy.smtp_host = "smtp.office365.com".to_string();
        }
        if copy.smtp_port == 0 {
            copy.smtp_port = 587;
            copy.smtp_security = SecurityMode::Starttls;
        }
        copy
    }

    /// 生成切换到 Microsoft Graph 通道的完整账号副本
    pub fn with_outlook_graph_defaults(&self) -> Self {
        let mut copy = self.clone();
        copy.protocol = ProtocolType::Graph;
        copy
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddAccountsResult {
    pub inserted: usize,
    pub duplicates: usize,
    pub updated: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailFolder {
    pub name: String,
    pub display_name: String,
    pub flags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailAttachment {
    pub attachment_id: Option<i64>,
    pub message_id: Option<i64>,
    pub filename: String,
    pub content_type: String,
    pub size: usize,
    pub content_id: String,
    pub disposition: String,
    pub provider_attachment_id: String,
    #[serde(skip)]
    pub content: Option<Vec<u8>>,
    pub is_truncated: bool,
}

/// 轻量级邮件摘要（列表与搜索查询专用，绝不携带数 MB 的正文大字段）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailMessageSummary {
    pub message_id: i64,
    pub account_id: i64,
    pub account_email: String,
    pub provider_message_id: String,
    pub transport_id: String,
    pub folder: String,
    pub subject: String,
    pub sender: String,
    pub sender_name: String,
    pub sender_display: String,
    pub recipients: Vec<String>,
    pub catch_all_recipient: String,
    pub received_at: Option<String>,
    pub matched_values: Vec<String>,
    #[serde(default)]
    pub action_links: Vec<String>,
    pub has_html: bool,
    pub attachment_count: usize,
    pub eml_path: String,
    pub created_at: String,
    #[serde(default)]
    pub is_read: bool,
    #[serde(default)]
    pub is_starred: bool,
    #[serde(default)]
    pub note: String,
}

/// 完整邮件详情（点击某封邮件时按需加载并注入隔离 HTML 文档）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailMessageDetail {
    pub summary: MailMessageSummary,
    pub text_body: String,
    pub sanitized_web_html: String,
    pub uses_html: bool,
    pub remote_image_urls: Vec<String>,
    pub attachments: Vec<MailAttachment>,
}

/// 协议客户端解析产出的待持久化邮件结构
#[derive(Debug, Clone)]
pub struct ParsedMailMessage {
    pub provider_message_id: String,
    pub transport_id: String,
    pub folder: String,
    pub subject: String,
    pub sender: String,
    pub sender_name: String,
    pub recipients: Vec<String>,
    pub catch_all_recipient: String,
    pub received_at: Option<String>,
    pub text_body: String,
    pub html_body: String,
    pub web_html_body: String,
    pub matched_values: Vec<String>,
    pub action_links: Vec<String>,
    pub attachments: Vec<MailAttachment>,
    pub raw_eml: Vec<u8>,
    pub eml_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FetchRequest {
    pub folders: Vec<String>,
    pub max_messages: usize,
    #[serde(default)]
    pub recent_days: u32,
    #[serde(default)]
    pub headers_only: bool,
    pub keywords: Vec<String>,
    pub custom_pattern: String,
    pub include_raw: bool,
    pub include_special_folders: bool,
    #[serde(default = "default_true")]
    pub include_sent_folders: bool,
    #[serde(default)]
    pub rescue_junk_to_inbox: bool,
    pub post_action: PostAction,
    pub action_target_folder: String,
    pub confirmed_actions: bool,
}

impl Default for FetchRequest {
    fn default() -> Self {
        Self {
            folders: vec!["INBOX".to_string()],
            max_messages: 20,
            recent_days: 0,
            headers_only: false,
            keywords: vec![
                "verification code".to_string(),
                "验证码".to_string(),
                "reset password".to_string(),
            ],
            custom_pattern: String::new(),
            include_raw: false,
            include_special_folders: true,
            include_sent_folders: true,
            rescue_junk_to_inbox: false,
            post_action: PostAction::None,
            action_target_folder: String::new(),
            confirmed_actions: false,
        }
    }
}

/// 统一判定邮件文件夹归属类别："inbox" | "junk" | "sent" | "other"
pub fn classify_folder_kind(folder: &str) -> &'static str {
    let low = folder.trim().to_lowercase();
    if low == "inbox" || low == "收件箱" || low.ends_with("/inbox") {
        return "inbox";
    }
    if [
        "junk",
        "spam",
        "trash",
        "deleted",
        "垃圾",
        "废件",
        "已删除",
        "删除邮件",
        "bulk mail",
    ]
    .iter()
    .any(|kw| low.contains(kw))
    {
        return "junk";
    }
    if [
        "sent",
        "已发送",
        "已发",
        "发件箱",
        "outbox",
    ]
    .iter()
    .any(|kw| low.contains(kw))
    {
        return "sent";
    }
    "other"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountFetchSummary {
    pub account_id: i64,
    pub email: String,
    pub status: AccountStatus,
    pub status_label: String,
    pub detail: String,
    pub fetched_count: usize,
    pub inserted_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub group_id: Option<i64>,
    pub parent_id: Option<i64>,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub tag_id: Option<i64>,
    pub name: String,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyConfig {
    pub proxy_id: Option<i64>,
    pub name: String,
    pub proxy_type: ProxyType,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    pub has_auth: bool,
    pub enabled: bool,
    pub is_default: bool,
    #[serde(default)]
    pub latency_ms: Option<i64>,
    #[serde(default)]
    pub last_checked_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxySpeedOutcome {
    pub proxy_id: i64,
    pub ok: bool,
    pub latency_ms: Option<i64>,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthAuthorizationOutcome {
    pub email: String,
    pub refresh_token: String,
    pub provider: String,
    pub client_id: String,
    pub tenant: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowBoundsState {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupRestoreOutcome {
    pub accounts_restored: usize,
    pub proxies_restored: usize,
    pub groups_restored: usize,
    pub rules_restored: usize,
}

impl ProxyConfig {
    pub fn identity(&self) -> String {
        format!("{}://{}:{}", self.proxy_type.as_str(), self.host, self.port)
    }

    pub fn display_name(&self) -> String {
        let trimmed = self.name.trim();
        if trimmed.is_empty() {
            self.identity()
        } else {
            trimmed.to_string()
        }
    }

    pub fn without_secret(mut self) -> Self {
        self.has_auth = !self.username.is_empty();
        self.password.clear();
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleConfig {
    pub schedule_id: Option<i64>,
    pub group_id: Option<i64>,
    pub interval_minutes: u32,
    pub enabled: bool,
    pub last_run_at: Option<String>,
    pub next_run_at: Option<String>,
}

fn default_webhook_platform() -> String {
    "custom".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebhookConfig {
    pub webhook_id: Option<i64>,
    pub name: String,
    #[serde(default = "default_webhook_platform")]
    pub platform: String,
    pub url: String,
    #[serde(default)]
    pub chat_id: String,
    #[serde(default)]
    pub secret: String,
    pub has_secret: bool,
    #[serde(default = "default_true")]
    pub push_all_codes: bool,
    pub enabled: bool,
}

impl WebhookConfig {
    pub fn without_secret(mut self) -> Self {
        self.has_secret = !self.secret.is_empty();
        self.secret.clear();
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRule {
    pub rule_id: Option<i64>,
    pub name: String,
    pub pattern: String,
    #[serde(default)]
    pub sender_filter: String,
    #[serde(default)]
    pub subject_filter: String,
    #[serde(default)]
    pub extract_before: String,
    #[serde(default)]
    pub extract_after: String,
    #[serde(default)]
    pub auto_visit_links: bool,
    #[serde(default)]
    pub set_message_note: String,
    pub action: PostAction,
    pub target_folder: String,
    pub webhook_id: Option<i64>,
    pub forward_to: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEvent {
    pub event_id: i64,
    pub occurred_at: String,
    pub action: String,
    pub account_id: Option<i64>,
    pub outcome: String,
    pub detail_redacted: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HourlyMessagePoint {
    pub hour: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardOverview {
    pub total_accounts: usize,
    pub healthy_accounts: usize,
    pub abnormal_accounts: usize,
    pub total_messages: usize,
    #[serde(default)]
    pub unread_messages: usize,
    #[serde(default)]
    pub starred_messages: usize,
    pub special_folder_messages: usize,
    #[serde(default)]
    pub sent_messages: usize,
    #[serde(default)]
    pub outbound_sent_ok: usize,
    #[serde(default)]
    pub outbound_sent_failed: usize,
    pub enabled_proxies: usize,
    pub status_counts: HashMap<String, usize>,
    pub messages_per_hour: Vec<HourlyMessagePoint>,
    pub recent_messages: Vec<MailMessageSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreviewRow {
    pub line_number: usize,
    pub account: Option<EmailAccount>,
    #[serde(default)]
    pub inline_proxy: Option<ProxyConfig>,
    pub confidence: String,
    pub warnings: Vec<String>,
    pub error: Option<String>,
    pub raw_masked: String,
    pub auth_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutgoingAttachment {
    pub filename: String,
    pub content_type: String,
    /// Base64 编码或本地文件路径二选一
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub content_base64: String,
    pub size: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutgoingDraft {
    pub to: Vec<String>,
    #[serde(default)]
    pub cc: Vec<String>,
    #[serde(default)]
    pub bcc: Vec<String>,
    #[serde(default)]
    pub reply_to: String,
    #[serde(default)]
    pub importance: String,
    pub subject: String,
    pub text_body: String,
    #[serde(default)]
    pub html_body: String,
    #[serde(default)]
    pub attachments: Vec<OutgoingAttachment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountSendOutcome {
    pub account_id: i64,
    pub email: String,
    pub status: SendStatus,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentFilterHit {
    pub message_id: i64,
    pub account_email: String,
    #[serde(default)]
    pub catch_all_recipient: String,
    #[serde(default)]
    pub folder: String,
    pub subject: String,
    pub sender: String,
    pub matched_content: String,
    #[serde(default)]
    pub capture_groups: Vec<String>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub action_link: String,
    #[serde(default)]
    pub attachment_count: usize,
    pub received_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchAccountPatchRequest {
    pub account_ids: Vec<i64>,
    #[serde(default)]
    pub update_imap: bool,
    #[serde(default)]
    pub protocol: Option<ProtocolType>,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub port: u16,
    #[serde(default)]
    pub security: Option<SecurityMode>,
    #[serde(default)]
    pub update_smtp: bool,
    #[serde(default)]
    pub smtp_host: String,
    #[serde(default)]
    pub smtp_port: u16,
    #[serde(default)]
    pub smtp_security: Option<SecurityMode>,
    #[serde(default)]
    pub update_secret: bool,
    #[serde(default)]
    pub secret: String,
    #[serde(default)]
    pub update_note: bool,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub clear_oauth_tokens: bool,
    #[serde(default)]
    pub clear_totp: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterConditionItem {
    pub field: String, // "any" | "sender" | "recipient" | "subject" | "body"
    pub op: String,    // "contains" | "not_contains" | "equals" | "starts_with" | "regex"
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdvancedFilterRequest {
    #[serde(default)]
    pub logic: String, // "and" | "or"
    #[serde(default)]
    pub conditions: Vec<FilterConditionItem>,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub mode: String, // "literal" | "wildcard" | "regex"
    #[serde(default)]
    pub extract_before: String,
    #[serde(default)]
    pub extract_after: String,
    #[serde(default)]
    pub recent_days: u32,
    pub account_id: Option<i64>,
    pub folder_scope: Option<String>,
    pub catch_all_recipient: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchAttachmentExportOutcome {
    pub exported_files: usize,
    pub total_bytes: usize,
    pub target_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchLinkVisitItem {
    pub url: String,
    pub ok: bool,
    pub status_code: u16,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchLinkVisitOutcome {
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub items: Vec<BatchLinkVisitItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailMergeRecipientRow {
    pub to: String,
    #[serde(default)]
    pub vars: HashMap<String, String>,
    #[serde(default)]
    pub cols: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailMergeBatchRequest {
    pub sender_account_ids: Vec<i64>,
    pub recipients: Vec<MailMergeRecipientRow>,
    pub subject_template: String,
    pub text_template: String,
    #[serde(default)]
    pub html_template: String,
    #[serde(default)]
    pub attachments: Vec<OutgoingAttachment>,
    #[serde(default)]
    pub reply_to: String,
    #[serde(default)]
    pub importance: String,
    #[serde(default)]
    pub min_delay_sec: u32,
    #[serde(default)]
    pub max_delay_sec: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailMergeProgressEvent {
    pub completed: usize,
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub current_to: String,
    pub sender_email: String,
    pub finished: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailMergeBatchOutcome {
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub items: Vec<AccountSendOutcome>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalApiStatus {
    pub enabled: bool,
    pub running: bool,
    pub port: u16,
    pub base_url: String,
    pub mcp_url: String,
    pub mcp_sse_url: String,
    pub exe_path: String,
    pub token: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityFinding {
    pub rule_id: String,
    pub rule_name: String,
    pub finding_type: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityAuditOutcome {
    pub kind: String, // "ok" | "permission_required" | "auth_failed" | "error"
    pub findings: Vec<SecurityFinding>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlookServerRule {
    pub rule_id: String,
    pub display_name: String,
    pub sequence: i64,
    pub is_enabled: bool,
    pub conditions_summary: String,
    pub actions_summary: String,
    pub forward_targets: Vec<String>,
    pub redirect_targets: Vec<String>,
    pub deletes_message: bool,
    pub marks_as_read: bool,
    pub moves_to_folder: String,
    pub is_risky: bool,
    pub risk_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlookRulesSnapshot {
    pub kind: String, // "ok" | "permission_required" | "auth_failed" | "error"
    pub rules: Vec<OutlookServerRule>,
    pub risky_count: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateOutlookServerRuleRequest {
    pub display_name: String,
    #[serde(default)]
    pub sender_contains: Vec<String>,
    #[serde(default)]
    pub subject_contains: Vec<String>,
    #[serde(default)]
    pub forward_to: Vec<String>,
    #[serde(default)]
    pub redirect_to: Vec<String>,
    #[serde(default)]
    pub mark_as_read: bool,
    #[serde(default)]
    pub move_to_inbox: bool,
    #[serde(default = "default_true")]
    pub stop_processing_rules: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchOutlookRuleOutcome {
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub details: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlookAssistantSyncEvent {
    pub account_id: i64,
    pub action: String,
    pub email: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCodeChallenge {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: Option<String>,
    pub expires_in: u64,
    pub interval: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnterpriseSettings {
    pub folders: Vec<String>,
    pub max_messages: usize,
    #[serde(default = "default_true")]
    pub include_special: bool,
    #[serde(default = "default_true")]
    pub include_sent: bool,
    pub auto_load_images: bool,
    pub save_eml: bool,
    pub extract_keywords: Vec<String>,
    pub extract_pattern: String,
    pub post_action: PostAction,
    pub action_target: String,
    pub confirm_actions: bool,
    pub schedule_enabled: bool,
    pub schedule_interval: u32,
    pub login_interval_min: u32,
    pub login_interval_max: u32,
    pub ip_concurrency: usize,
    pub proxy_type: ProxyType,
    pub proxy_fetch_enabled: bool,
    pub webhook_hosts: Vec<String>,
    pub translation_language: String,
    pub translation_confirm: bool,
    pub dashboard_quick_actions: Vec<String>,
    pub close_action: String,
    #[serde(default = "default_true")]
    pub auto_copy_code_on_idle: bool,
    #[serde(default)]
    pub auto_start_enabled: bool,
    #[serde(default)]
    pub start_minimized: bool,
    #[serde(default = "default_true")]
    pub global_hotkeys_enabled: bool,
    #[serde(default = "default_true")]
    pub tray_memory_saver: bool,
    #[serde(default = "default_true")]
    pub auto_update_enabled: bool,
    #[serde(default = "default_true")]
    pub auto_refresh_outlook_token: bool,
    #[serde(default = "default_token_refresh_hours")]
    pub outlook_token_refresh_hours: u32,
    #[serde(default)]
    pub privacy_screen_shield: bool,
    #[serde(default)]
    pub app_lock_pin_hash: String,
    #[serde(default)]
    pub app_lock_auto_minutes: u32,
    #[serde(default)]
    pub clipboard_burn_seconds: u32,
    #[serde(default)]
    pub fetch_recent_days: u32,
    #[serde(default)]
    pub fetch_headers_only: bool,
    #[serde(default)]
    pub proxy_api_url: String,
    #[serde(default = "default_true")]
    pub proxy_api_replace_pool: bool,
    #[serde(default)]
    pub proxy_max_accounts_per_ip: usize,
    #[serde(default = "default_true")]
    pub local_api_enabled: bool,
    #[serde(default = "default_local_api_port")]
    pub local_api_port: u16,
    #[serde(default)]
    pub local_api_token: String,
    #[serde(default)]
    pub upstream_proxy_enabled: bool,
    #[serde(default)]
    pub upstream_proxy_url: String,
    #[serde(default = "default_log_retention_days")]
    pub log_retention_days: u16,
    #[serde(default)]
    pub rescue_junk_to_inbox: bool,
    #[serde(default = "default_true")]
    pub mcp_allow_write: bool,
}

fn default_log_retention_days() -> u16 {
    7
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TotpLivePreview {
    pub code: String,
    pub remaining_seconds: u8,
    pub period: u8,
}

fn default_true() -> bool {
    true
}

fn default_local_api_port() -> u16 {
    17880
}

fn default_token_refresh_hours() -> u32 {
    24
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthTokenRefreshItem {
    pub account_id: i64,
    pub email: String,
    pub ok: bool,
    pub rotated: bool,
    pub refresh_token: String,
    pub access_token: String,
    pub expires_in: u64,
    pub channel: String,
    pub refreshed_at: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchTokenRefreshSummary {
    pub total: usize,
    pub succeeded: usize,
    pub rotated_count: usize,
    pub failed: usize,
    pub items: Vec<OAuthTokenRefreshItem>,
}

impl Default for EnterpriseSettings {
    fn default() -> Self {
        Self {
            folders: vec!["INBOX".to_string()],
            max_messages: 20,
            include_special: true,
            include_sent: true,
            auto_load_images: true,
            save_eml: false,
            extract_keywords: vec![
                "verification code".to_string(),
                "验证码".to_string(),
                "reset password".to_string(),
            ],
            extract_pattern: String::new(),
            post_action: PostAction::None,
            action_target: String::new(),
            confirm_actions: false,
            schedule_enabled: false,
            schedule_interval: 5,
            login_interval_min: 0,
            login_interval_max: 0,
            ip_concurrency: 2,
            proxy_type: ProxyType::Socks5,
            proxy_fetch_enabled: false,
            webhook_hosts: Vec::new(),
            translation_language: "zh-CN".to_string(),
            translation_confirm: true,
            dashboard_quick_actions: vec![
                "accounts".to_string(),
                "fetch".to_string(),
                "add_account".to_string(),
                "content_filter".to_string(),
            ],
            close_action: "ask".to_string(),
            auto_copy_code_on_idle: true,
            auto_start_enabled: false,
            start_minimized: false,
            global_hotkeys_enabled: true,
            tray_memory_saver: true,
            auto_update_enabled: true,
            auto_refresh_outlook_token: true,
            outlook_token_refresh_hours: 24,
            privacy_screen_shield: false,
            app_lock_pin_hash: String::new(),
            app_lock_auto_minutes: 0,
            clipboard_burn_seconds: 0,
            fetch_recent_days: 0,
            fetch_headers_only: false,
            proxy_api_url: String::new(),
            proxy_api_replace_pool: true,
            proxy_max_accounts_per_ip: 0,
            local_api_enabled: true,
            local_api_port: 17880,
            local_api_token: String::new(),
            upstream_proxy_enabled: false,
            upstream_proxy_url: String::new(),
            log_retention_days: 7,
            rescue_junk_to_inbox: false,
            mcp_allow_write: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FulltextSearchHit {
    pub message_id: i64,
    pub account_id: i64,
    pub account_email: String,
    pub folder: String,
    pub subject: String,
    pub sender_display: String,
    pub received_at: Option<String>,
    pub matched_values: Vec<String>,
    pub action_links: Vec<String>,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountAliveCheckItem {
    pub account_id: i64,
    pub email: String,
    pub provider: String,
    pub status: AccountStatus,
    pub status_label: String,
    pub category: String, // "alive" | "auth_failed" | "blocked" | "network_error"
    pub latency_ms: u64,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AliveCheckProgressEvent {
    pub completed: usize,
    pub total: usize,
    pub items: Vec<AccountAliveCheckItem>,
    pub finished: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SingleQuickFetchOutcome {
    pub summary: AccountFetchSummary,
    pub new_messages: Vec<MailMessageSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentPreviewPayload {
    /// "image" | "text" | "unsupported"
    pub kind: String,
    pub filename: String,
    pub content_type: String,
    pub size_bytes: usize,
    pub data_url: String,
    pub text_content: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageStats {
    pub data_dir: String,
    pub database_bytes: u64,
    pub eml_bytes: u64,
    pub eml_count: usize,
    pub logs_bytes: u64,
    pub update_cache_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageOptimizeOutcome {
    pub freed_bytes: u64,
    pub stats: StorageStats,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiPreferences {
    pub dark_theme: bool,
    #[serde(default)]
    pub theme_id: String,
    #[serde(default)]
    pub theme_mode: String, // "system" | "light" | "dark"
    #[serde(default)]
    pub preferred_light_theme: String,
    #[serde(default)]
    pub preferred_dark_theme: String,
    #[serde(default = "default_email_dark_mode")]
    pub email_dark_mode: String,
    #[serde(default = "default_launch_animation")]
    pub launch_animation: bool,
    #[serde(default = "default_ui_language")]
    pub language: String,
    #[serde(default)]
    pub account_column_widths: HashMap<String, u16>,
    pub font_family: String,
    pub font_size: u8,
    pub font_weight: u16,
}

fn default_email_dark_mode() -> String {
    "auto".to_string()
}

fn default_launch_animation() -> bool {
    true
}

fn default_ui_language() -> String {
    "system".to_string()
}

fn is_valid_light_theme(id: &str) -> bool {
    matches!(id, "snow" | "sand" | "mint" | "sakura")
}

fn is_valid_dark_theme(id: &str) -> bool {
    matches!(id, "obsidian" | "aurora" | "amethyst" | "oled")
}

fn paired_theme_for(id: &str) -> &'static str {
    match id {
        "snow" => "obsidian",
        "mint" => "aurora",
        "sakura" => "amethyst",
        "sand" => "oled",
        "obsidian" => "snow",
        "aurora" => "mint",
        "amethyst" => "sakura",
        "oled" => "sand",
        _ => "obsidian",
    }
}

impl UiPreferences {
    pub fn normalized(mut self) -> Self {
        if self.theme_id.trim().is_empty() {
            self.theme_id = if self.dark_theme {
                "obsidian".to_string()
            } else {
                "snow".to_string()
            };
        }
        let cur_is_dark = is_valid_dark_theme(&self.theme_id);
        let cur_is_light = is_valid_light_theme(&self.theme_id);
        if !cur_is_dark && !cur_is_light {
            self.theme_id = if self.dark_theme {
                "obsidian".to_string()
            } else {
                "snow".to_string()
            };
        }
        let cur_is_dark = is_valid_dark_theme(&self.theme_id);
        self.dark_theme = cur_is_dark;

        // 当前生效主题若为浅色，则它必然是当前激活的日间配对主题；反之必然是夜间配对主题
        if !cur_is_dark {
            self.preferred_light_theme = self.theme_id.clone();
            if !is_valid_dark_theme(&self.preferred_dark_theme) {
                self.preferred_dark_theme = paired_theme_for(&self.theme_id).to_string();
            }
        } else {
            self.preferred_dark_theme = self.theme_id.clone();
            if !is_valid_light_theme(&self.preferred_light_theme) {
                self.preferred_light_theme = paired_theme_for(&self.theme_id).to_string();
            }
        }

        if !is_valid_light_theme(&self.preferred_light_theme) {
            self.preferred_light_theme = "snow".to_string();
        }
        if !is_valid_dark_theme(&self.preferred_dark_theme) {
            self.preferred_dark_theme = "obsidian".to_string();
        }

        if !matches!(self.theme_mode.as_str(), "system" | "light" | "dark") {
            self.theme_mode = if cur_is_dark {
                "dark".to_string()
            } else {
                "light".to_string()
            };
        }

        if self.email_dark_mode.trim().is_empty() {
            self.email_dark_mode = "auto".to_string();
        }
        if !matches!(
            self.language.as_str(),
            "system" | "zh-CN" | "zh-TW" | "en" | "ja" | "ko" | "ru" | "es" | "fr"
        ) {
            self.language = "system".to_string();
        }
        self
    }
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            dark_theme: false,
            theme_id: "snow".to_string(),
            theme_mode: "system".to_string(),
            preferred_light_theme: "snow".to_string(),
            preferred_dark_theme: "obsidian".to_string(),
            email_dark_mode: "auto".to_string(),
            launch_animation: true,
            language: "system".to_string(),
            account_column_widths: HashMap::new(),
            font_family: String::new(),
            font_size: 10,
            font_weight: 500,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteMessagesOutcome {
    pub local_deleted: usize,
    pub remote_requested: usize,
    pub remote_deleted: usize,
    pub remote_errors: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct RemoteDeleteTarget {
    pub message_id: i64,
    pub account_id: i64,
    pub folder: String,
    pub transport_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckOutcome {
    pub has_update: bool,
    pub current_version: String,
    pub latest_version: String,
    pub release_name: String,
    pub release_notes: String,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub expected_sha256: String,
    pub is_portable_or_installed: bool,
}

pub fn format_sender_display(sender_name: &str, sender: &str) -> String {
    let name = sender_name.trim();
    let addr = sender.trim();
    if !name.is_empty() && !addr.is_empty() && !name.eq_ignore_ascii_case(addr) {
        format!("{name} <{addr}>")
    } else if !name.is_empty() {
        name.to_string()
    } else {
        addr.to_string()
    }
}
