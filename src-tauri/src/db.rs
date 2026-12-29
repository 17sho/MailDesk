use crate::config::redact_text;
use crate::crypto::CredentialCipher;
use crate::domain::{
    format_sender_display, AccountStatus, AddAccountsResult, AuditEvent, AutomationRule,
    DashboardOverview, EmailAccount, EnterpriseSettings, FulltextSearchHit, Group,
    HourlyMessagePoint, MailAttachment, MailMessageDetail, MailMessageSummary, ParsedMailMessage,
    PostAction, ProtocolType, ProxyConfig, ProxyType, ScheduleConfig, SecurityMode, Tag,
    UiPreferences, WebhookConfig, WindowBoundsState,
};
use crate::mail_parser::{prepare_email_web_document_pre_repaired, web_remote_image_urls};
use chrono::Utc;
use rusqlite::{params, params_from_iter, Connection, OpenFlags, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use uuid::Uuid;

const SCHEMA_V1: &str = r#"
CREATE TABLE IF NOT EXISTS groups (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    parent_id INTEGER REFERENCES groups(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(parent_id, name)
);

CREATE TABLE IF NOT EXISTS proxies (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL DEFAULT '',
    proxy_type TEXT NOT NULL,
    host TEXT NOT NULL,
    port INTEGER NOT NULL CHECK(port BETWEEN 1 AND 65535),
    username TEXT NOT NULL DEFAULT '',
    password_ciphertext TEXT NOT NULL DEFAULT '',
    enabled INTEGER NOT NULL DEFAULT 1,
    is_default INTEGER NOT NULL DEFAULT 0,
    latency_ms INTEGER,
    last_checked_at TEXT,
    created_at TEXT NOT NULL,
    UNIQUE(proxy_type, host, port, username)
);
CREATE INDEX IF NOT EXISTS idx_proxies_default ON proxies(is_default DESC, id ASC);

CREATE TABLE IF NOT EXISTS accounts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    email TEXT NOT NULL,
    provider TEXT NOT NULL DEFAULT 'custom',
    protocol TEXT NOT NULL DEFAULT 'imap',
    host TEXT NOT NULL DEFAULT '',
    port INTEGER NOT NULL DEFAULT 0 CHECK(port BETWEEN 0 AND 65535),
    security TEXT NOT NULL DEFAULT 'ssl',
    username TEXT NOT NULL DEFAULT '',
    secret_ciphertext TEXT NOT NULL DEFAULT '',
    refresh_token_ciphertext TEXT NOT NULL DEFAULT '',
    client_id TEXT NOT NULL DEFAULT '',
    tenant TEXT NOT NULL DEFAULT 'common',
    oauth_provider TEXT NOT NULL DEFAULT '',
    smtp_host TEXT NOT NULL DEFAULT '',
    smtp_port INTEGER NOT NULL DEFAULT 0 CHECK(smtp_port BETWEEN 0 AND 65535),
    smtp_security TEXT NOT NULL DEFAULT 'ssl',
    proxy_id INTEGER REFERENCES proxies(id) ON DELETE SET NULL,
    web_auth_status TEXT NOT NULL DEFAULT 'not_configured',
    totp_ciphertext TEXT NOT NULL DEFAULT '',
    realtime_idle INTEGER NOT NULL DEFAULT 0,
    note TEXT NOT NULL DEFAULT '',
    group_id INTEGER REFERENCES groups(id) ON DELETE SET NULL,
    status TEXT NOT NULL DEFAULT 'disconnected',
    status_detail TEXT NOT NULL DEFAULT '',
    last_fetch_at TEXT,
    token_refreshed_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(email, protocol)
);
CREATE INDEX IF NOT EXISTS idx_accounts_group ON accounts(group_id);
CREATE INDEX IF NOT EXISTS idx_accounts_status ON accounts(status);
CREATE INDEX IF NOT EXISTS idx_accounts_email_nocase ON accounts(email COLLATE NOCASE);

CREATE TABLE IF NOT EXISTS tags (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    color TEXT NOT NULL DEFAULT '#64748b'
);

CREATE TABLE IF NOT EXISTS account_tags (
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY(account_id, tag_id)
);

CREATE TABLE IF NOT EXISTS messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    provider_message_id TEXT NOT NULL,
    transport_id TEXT NOT NULL DEFAULT '',
    folder TEXT NOT NULL,
    subject TEXT NOT NULL DEFAULT '',
    sender TEXT NOT NULL DEFAULT '',
    sender_name TEXT NOT NULL DEFAULT '',
    recipients_json TEXT NOT NULL DEFAULT '[]',
    catch_all_recipient TEXT NOT NULL DEFAULT '',
    received_at TEXT,
    matched_values_json TEXT NOT NULL DEFAULT '[]',
    action_links_json TEXT NOT NULL DEFAULT '[]',
    has_html INTEGER NOT NULL DEFAULT 0,
    attachment_count INTEGER NOT NULL DEFAULT 0,
    eml_path TEXT NOT NULL DEFAULT '',
    is_read INTEGER NOT NULL DEFAULT 0,
    is_starred INTEGER NOT NULL DEFAULT 0,
    note TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    UNIQUE(account_id, provider_message_id, folder)
);
CREATE INDEX IF NOT EXISTS idx_messages_account_time
    ON messages(account_id, COALESCE(received_at, created_at) DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_messages_global_time
    ON messages(COALESCE(received_at, created_at) DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_messages_catch_all
    ON messages(LOWER(catch_all_recipient));
CREATE INDEX IF NOT EXISTS idx_messages_transport
    ON messages(account_id, folder, transport_id);

CREATE TABLE IF NOT EXISTS message_bodies (
    message_id INTEGER PRIMARY KEY REFERENCES messages(id) ON DELETE CASCADE,
    text_body TEXT NOT NULL DEFAULT '',
    html_body TEXT NOT NULL DEFAULT '',
    web_html_body TEXT NOT NULL DEFAULT ''
);

CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts USING fts5(
    subject,
    sender,
    sender_name,
    recipients_text,
    text_body,
    tokenize = 'unicode61'
);

CREATE TABLE IF NOT EXISTS attachments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    message_id INTEGER NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    ordinal INTEGER NOT NULL,
    provider_attachment_id TEXT NOT NULL DEFAULT '',
    filename TEXT NOT NULL,
    content_type TEXT NOT NULL DEFAULT 'application/octet-stream',
    size_bytes INTEGER NOT NULL DEFAULT 0 CHECK(size_bytes >= 0),
    content_id TEXT NOT NULL DEFAULT '',
    disposition TEXT NOT NULL DEFAULT 'attachment',
    content_blob BLOB,
    is_truncated INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    UNIQUE(message_id, ordinal)
);
CREATE INDEX IF NOT EXISTS idx_attachments_message_id ON attachments(message_id);

CREATE TABLE IF NOT EXISTS folder_sync_state (
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    folder TEXT NOT NULL,
    uidvalidity INTEGER NOT NULL DEFAULT 0,
    max_uid INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL,
    PRIMARY KEY(account_id, folder)
);

CREATE TABLE IF NOT EXISTS deleted_message_tombstones (
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    folder TEXT NOT NULL,
    transport_id TEXT NOT NULL,
    deleted_at TEXT NOT NULL,
    PRIMARY KEY(account_id, folder, transport_id)
);

CREATE TABLE IF NOT EXISTS schedules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    group_id INTEGER REFERENCES groups(id) ON DELETE CASCADE,
    interval_minutes INTEGER NOT NULL CHECK(interval_minutes BETWEEN 1 AND 10080),
    enabled INTEGER NOT NULL DEFAULT 1,
    last_run_at TEXT,
    next_run_at TEXT,
    created_at TEXT NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_schedules_group ON schedules(COALESCE(group_id, -1));

CREATE TABLE IF NOT EXISTS webhooks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    platform TEXT NOT NULL DEFAULT 'custom',
    url TEXT NOT NULL,
    chat_id TEXT NOT NULL DEFAULT '',
    secret_ciphertext TEXT NOT NULL DEFAULT '',
    push_all_codes INTEGER NOT NULL DEFAULT 1,
    enabled INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS automation_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    pattern TEXT NOT NULL,
    sender_filter TEXT NOT NULL DEFAULT '',
    subject_filter TEXT NOT NULL DEFAULT '',
    extract_before TEXT NOT NULL DEFAULT '',
    extract_after TEXT NOT NULL DEFAULT '',
    auto_visit_links INTEGER NOT NULL DEFAULT 0,
    set_message_note TEXT NOT NULL DEFAULT '',
    action TEXT NOT NULL DEFAULT 'none',
    target_folder TEXT NOT NULL DEFAULT '',
    webhook_id INTEGER REFERENCES webhooks(id) ON DELETE SET NULL,
    forward_to TEXT NOT NULL DEFAULT '',
    enabled INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS audit_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    occurred_at TEXT NOT NULL,
    action TEXT NOT NULL,
    account_id INTEGER REFERENCES accounts(id) ON DELETE SET NULL,
    outcome TEXT NOT NULL,
    detail_redacted TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_audit_events_time ON audit_events(id DESC);
CREATE INDEX IF NOT EXISTS idx_audit_action_outcome ON audit_events(action, outcome);

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value_json TEXT NOT NULL
);
"#;

const MAX_READ_POOL_SIZE: usize = 6;

#[derive(Clone)]
pub struct Database {
    path: PathBuf,
    cipher: CredentialCipher,
    /// 专用持久化写连接（WAL 模式下串行化进程内写入，彻底避免写锁竞争与重复建连开销）
    writer: Arc<Mutex<Option<Connection>>>,
    /// 只读查询连接池（多并发查询与后台批量写库完全零阻塞并行）
    readers: Arc<Mutex<Vec<Connection>>>,
    /// 审计日志累计写入计数器（每满 256 次自动执行一次轻量裁剪保留最新 20,000 条）
    audit_write_counter: Arc<AtomicUsize>,
}

pub struct WriteConnGuard<'a> {
    guard: MutexGuard<'a, Option<Connection>>,
}

impl Deref for WriteConnGuard<'_> {
    type Target = Connection;
    fn deref(&self) -> &Self::Target {
        self.guard.as_ref().expect("writer connection initialized")
    }
}

impl DerefMut for WriteConnGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.guard.as_mut().expect("writer connection initialized")
    }
}

pub struct ReadConnGuard {
    conn: Option<Connection>,
    pool: Arc<Mutex<Vec<Connection>>>,
}

impl Deref for ReadConnGuard {
    type Target = Connection;
    fn deref(&self) -> &Self::Target {
        self.conn.as_ref().expect("reader connection active")
    }
}

impl Drop for ReadConnGuard {
    fn drop(&mut self) {
        if let Some(c) = self.conn.take() {
            if let Ok(mut pool) = self.pool.lock() {
                if pool.len() < MAX_READ_POOL_SIZE {
                    pool.push(c);
                }
            }
        }
    }
}

fn now_iso() -> String {
    Utc::now().to_rfc3339()
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        s.chars().take(max_chars).collect()
    }
}

impl Database {
    pub fn new(path: PathBuf, cipher: CredentialCipher) -> Self {
        Self {
            path,
            cipher,
            writer: Arc::new(Mutex::new(None)),
            readers: Arc::new(Mutex::new(Vec::with_capacity(MAX_READ_POOL_SIZE))),
            audit_write_counter: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn cipher(&self) -> &CredentialCipher {
        &self.cipher
    }

    fn open_new_rw_connection(&self) -> Result<Connection, String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("无法创建数据库目录 {}: {e}", parent.display()))?;
        }
        let conn = Connection::open(&self.path)
            .map_err(|e| format!("无法打开 SQLite 数据库 {}: {e}", self.path.display()))?;
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 10000;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA cache_size = -16000;",
        )
        .map_err(|e| format!("配置 SQLite 写连接 PRAGMA 失败: {e}"))?;
        Ok(conn)
    }

    fn open_new_ro_connection(&self) -> Result<Connection, String> {
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        match Connection::open_with_flags(&self.path, flags) {
            Ok(conn) => {
                let _ = conn.execute_batch(
                    "PRAGMA busy_timeout = 10000;
                     PRAGMA query_only = ON;
                     PRAGMA cache_size = -8000;",
                );
                Ok(conn)
            }
            Err(_) => self.open_new_rw_connection(),
        }
    }

    /// 获取专用持久化写连接
    pub fn write_conn(&self) -> Result<WriteConnGuard<'_>, String> {
        let mut guard = self
            .writer
            .lock()
            .map_err(|_| "数据库写连接锁异常".to_string())?;
        if guard.is_none() {
            *guard = Some(self.open_new_rw_connection()?);
        }
        Ok(WriteConnGuard { guard })
    }

    /// 从只读连接池借出一条查询连接（与写连接 WAL 并发无锁）
    pub fn read_conn(&self) -> Result<ReadConnGuard, String> {
        let reused = self
            .readers
            .lock()
            .ok()
            .and_then(|mut pool| pool.pop());
        let conn = match reused {
            Some(c) => c,
            None => self.open_new_ro_connection()?,
        };
        Ok(ReadConnGuard {
            conn: Some(conn),
            pool: self.readers.clone(),
        })
    }

    pub fn initialize(&self) -> Result<(), String> {
        let prev_ver: i32 = {
            let conn = self.write_conn()?;
            conn.execute_batch(SCHEMA_V1)
                .map_err(|e| format!("初始化 v1.0 数据库表结构失败: {e}"))?;
            // 兼容升级已存在的 maildesk.db，自动补齐新增列且不破坏既有数据
            let _ = conn.execute(
                "ALTER TABLE accounts ADD COLUMN realtime_idle INTEGER NOT NULL DEFAULT 0",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE accounts ADD COLUMN token_refreshed_at TEXT",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE accounts ADD COLUMN note TEXT NOT NULL DEFAULT ''",
                [],
            );
            let _ = conn.execute("ALTER TABLE proxies ADD COLUMN latency_ms INTEGER", []);
            let _ = conn.execute("ALTER TABLE proxies ADD COLUMN last_checked_at TEXT", []);
            let _ = conn.execute(
                "ALTER TABLE messages ADD COLUMN is_read INTEGER NOT NULL DEFAULT 0",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE messages ADD COLUMN is_starred INTEGER NOT NULL DEFAULT 0",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE messages ADD COLUMN action_links_json TEXT NOT NULL DEFAULT '[]'",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE webhooks ADD COLUMN platform TEXT NOT NULL DEFAULT 'custom'",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE webhooks ADD COLUMN chat_id TEXT NOT NULL DEFAULT ''",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE webhooks ADD COLUMN push_all_codes INTEGER NOT NULL DEFAULT 1",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE automation_rules ADD COLUMN sender_filter TEXT NOT NULL DEFAULT ''",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE automation_rules ADD COLUMN subject_filter TEXT NOT NULL DEFAULT ''",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE automation_rules ADD COLUMN extract_before TEXT NOT NULL DEFAULT ''",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE automation_rules ADD COLUMN extract_after TEXT NOT NULL DEFAULT ''",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE automation_rules ADD COLUMN auto_visit_links INTEGER NOT NULL DEFAULT 0",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE messages ADD COLUMN note TEXT NOT NULL DEFAULT ''",
                [],
            );
            let _ = conn.execute(
                "ALTER TABLE automation_rules ADD COLUMN set_message_note TEXT NOT NULL DEFAULT ''",
                [],
            );
            conn.execute_batch(
                "CREATE INDEX IF NOT EXISTS idx_messages_overview ON messages(account_id, folder, is_read, is_starred);
                 CREATE INDEX IF NOT EXISTS idx_messages_received_at ON messages(received_at DESC);",
            )
            .map_err(|e| format!("创建消息概览与时间索引失败: {e}"))?;
            // 清理历史脏状态：iCloud HME / Cloudflare 临时邮虚拟账号严禁开启 IMAP IDLE 实时监听
            let _ = conn.execute(
                "UPDATE accounts SET realtime_idle = 0 WHERE LOWER(COALESCE(oauth_provider, '')) IN ('icloud_hme', 'cf_temp_mail')",
                [],
            );
            let v: i32 = conn
                .query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap_or(0);
            conn.execute_batch("PRAGMA user_version = 22;")
                .map_err(|e| format!("写入数据库版本失败: {e}"))?;
            v
        };

        // 首次从旧版 (<13) 升级时，自动将现有设置中的“同步垃圾箱”与“同步已发送”默认开启
        if prev_ver > 0 && prev_ver < 13 {
            if let Ok(Some(mut ent)) = self.get_setting::<EnterpriseSettings>("enterprise_ui") {
                ent.include_special = true;
                ent.include_sent = true;
                let _ = self.set_setting("enterprise_ui", &ent);
            }
        }

        // 升级至 v17：使用新一代上下文感知提取器清洗历史验证码缓存，并为本地历史邮件自动回填验证/激活链接
        if prev_ver > 0 && prev_ver < 17 {
            let _ = self.recompute_all_matched_values();
        }

        // 确保 SQLite FTS5 全文倒排索引与 messages 主表 100% 对齐
        let _ = self.ensure_fts5_synced();
        Ok(())
    }

    /// 校验并自愈 FTS5 全文倒排索引（当历史消息尚未建索引或行数不一致时毫秒级批量补全）
    pub fn ensure_fts5_synced(&self) -> Result<usize, String> {
        const FTS_SCHEMA_VERSION: i64 = 2;
        let current_ver = self
            .get_setting::<i64>("fts5_schema_version")
            .ok()
            .flatten()
            .unwrap_or(0);
        let needs_rebuild = {
            let conn = self.read_conn()?;
            let msg_cnt: i64 = conn
                .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))
                .unwrap_or(0);
            let fts_cnt: i64 = conn
                .query_row("SELECT COUNT(*) FROM messages_fts", [], |r| r.get(0))
                .unwrap_or(-1);
            current_ver < FTS_SCHEMA_VERSION || msg_cnt != fts_cnt
        };
        if !needs_rebuild {
            return Ok(0);
        }
        {
            let mut conn = self.write_conn()?;
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            tx.execute("DELETE FROM messages_fts", [])
                .map_err(|e| e.to_string())?;
            let inserted = tx
                .execute(
                    "INSERT INTO messages_fts(rowid, subject, sender, sender_name, recipients_text, text_body)
                     SELECT m.id,
                            m.subject,
                            m.sender,
                            m.sender_name,
                            m.recipients_json || ' ' || COALESCE(m.catch_all_recipient, '') || ' ' || m.matched_values_json || ' ' || COALESCE(m.note, ''),
                            COALESCE(b.text_body, '')
                     FROM messages m
                     LEFT JOIN message_bodies b ON b.message_id = m.id",
                    [],
                )
                .map_err(|e| e.to_string())?;
            tx.commit().map_err(|e| e.to_string())?;
            drop(conn);
            let _ = self.set_setting("fts5_schema_version", &FTS_SCHEMA_VERSION);
            Ok(inserted)
        }
    }

    /// 非破坏性重算本地邮件的验证码提取缓存与验证/激活链接缓存（清洗历史误提取并补齐链接胶囊）
    pub fn recompute_all_matched_values(&self) -> Result<usize, String> {
        let ent = self.load_enterprise_settings();
        let rows: Vec<(i64, String, String, String, String, String, String)> = {
            let conn = self.read_conn()?;
            let mut stmt = conn
                .prepare(
                    "SELECT m.id, m.subject, COALESCE(b.text_body, ''), COALESCE(b.html_body, ''),
                            COALESCE(b.web_html_body, ''), m.matched_values_json,
                            COALESCE(m.action_links_json, '[]')
                     FROM messages m
                     LEFT JOIN message_bodies b ON b.message_id = m.id",
                )
                .map_err(|e| e.to_string())?;
            let mapped = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            mapped.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
        };

        if rows.is_empty() {
            return Ok(0);
        }

        let mut updates: Vec<(i64, String, String)> = Vec::new();
        for (mid, subject, text_body, html_body, web_html_body, old_matched, old_links) in rows {
            let combined = format!("{subject}\n{text_body}");
            let new_matched = crate::mail_parser::extract_matches(
                &combined,
                &ent.extract_keywords,
                &ent.extract_pattern,
            )
            .ok()
            .and_then(|v| serde_json::to_string(&v).ok())
            .unwrap_or_else(|| old_matched.clone());

            let html_src = if !html_body.trim().is_empty() {
                &html_body
            } else {
                &web_html_body
            };
            let fresh_links =
                crate::mail_parser::extract_action_links(&subject, &text_body, html_src);
            let new_links =
                serde_json::to_string(&fresh_links).unwrap_or_else(|_| "[]".to_string());

            if new_matched != old_matched || new_links != old_links {
                updates.push((mid, new_matched, new_links));
            }
        }

        if updates.is_empty() {
            return Ok(0);
        }

        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        for (mid, new_matched, new_links) in &updates {
            tx.execute(
                "UPDATE messages SET matched_values_json = ?1, action_links_json = ?2 WHERE id = ?3",
                params![new_matched, new_links, mid],
            )
            .map_err(|e| e.to_string())?;
            Self::refresh_fts_row_conn(&tx, *mid)?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(updates.len())
    }

    pub(crate) fn refresh_fts_row_conn(conn: &Connection, message_id: i64) -> Result<(), String> {
        conn.execute("DELETE FROM messages_fts WHERE rowid = ?1", params![message_id])
            .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO messages_fts(rowid, subject, sender, sender_name, recipients_text, text_body)
             SELECT m.id,
                    m.subject,
                    m.sender,
                    m.sender_name,
                    m.recipients_json || ' ' || COALESCE(m.catch_all_recipient, '') || ' ' || m.matched_values_json || ' ' || COALESCE(m.note, ''),
                    COALESCE(b.text_body, '')
             FROM messages m
             LEFT JOIN message_bodies b ON b.message_id = m.id
             WHERE m.id = ?1",
            params![message_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// 批量刷新指定邮件 ID 集合的 FTS5 全文检索索引行
    pub fn refresh_fts_rows(&self, message_ids: &[i64]) -> Result<(), String> {
        if message_ids.is_empty() {
            return Ok(());
        }
        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        for &mid in message_ids {
            Self::refresh_fts_row_conn(&tx, mid)?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(())
    }

    // ======================== Settings ========================

    pub fn get_setting<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>, String> {
        let conn = self.read_conn()?;
        let raw: Option<String> = conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("读取设置 {key} 失败: {e}"))?;
        match raw {
            Some(json_str) => serde_json::from_str(&json_str)
                .map(Some)
                .map_err(|e| format!("解析设置 {key} JSON 失败: {e}")),
            None => Ok(None),
        }
    }

    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> Result<(), String> {
        let json_str =
            serde_json::to_string(value).map_err(|e| format!("序列化设置 {key} 失败: {e}"))?;
        let conn = self.write_conn()?;
        conn.execute(
            "INSERT INTO settings(key, value_json) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            params![key, json_str],
        )
        .map_err(|e| format!("保存设置 {key} 失败: {e}"))?;
        Ok(())
    }

    pub fn load_enterprise_settings(&self) -> EnterpriseSettings {
        self.get_setting::<EnterpriseSettings>("enterprise_ui")
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    pub fn save_enterprise_settings(&self, settings: &EnterpriseSettings) -> Result<(), String> {
        self.set_setting("enterprise_ui", settings)?;
        self.set_setting("webhook_allowed_hosts", &settings.webhook_hosts)?;
        crate::net_proxy::bump_proxy_cache_epoch();
        Ok(())
    }

    pub fn load_ui_preferences(&self) -> UiPreferences {
        self.get_setting::<UiPreferences>("ui_preferences")
            .ok()
            .flatten()
            .unwrap_or_default()
            .normalized()
    }

    pub fn load_account_recovery_emails(&self) -> HashMap<String, String> {
        const ACCOUNT_RECOVERY_EMAILS_KEY: &str = "account_recovery_emails";
        let raw = self
            .get_setting::<HashMap<String, String>>(ACCOUNT_RECOVERY_EMAILS_KEY)
            .ok()
            .flatten()
            .unwrap_or_default();
        let mut cleaned = HashMap::with_capacity(raw.len());
        for (k, v) in raw {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if !key.is_empty() && !val.is_empty() {
                cleaned.insert(key, val.to_string());
            }
        }
        cleaned
    }

    pub fn save_account_recovery_emails(
        &self,
        map: &HashMap<String, String>,
    ) -> Result<(), String> {
        const ACCOUNT_RECOVERY_EMAILS_KEY: &str = "account_recovery_emails";
        let mut cleaned = HashMap::with_capacity(map.len());
        for (k, v) in map {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if !key.is_empty() && !val.is_empty() {
                cleaned.insert(key, val.to_string());
            }
        }
        self.set_setting(ACCOUNT_RECOVERY_EMAILS_KEY, &cleaned)
    }

    pub fn migrate_account_recovery_email_key(&self, old_email: &str, new_email: &str) {
        let old_key = old_email.trim().to_ascii_lowercase();
        let new_key = new_email.trim().to_ascii_lowercase();
        if old_key.is_empty() || new_key.is_empty() || old_key == new_key {
            return;
        }
        let mut map = self.load_account_recovery_emails();
        if let Some(rec) = map.remove(&old_key) {
            if !rec.trim().is_empty() {
                map.entry(new_key).or_insert(rec);
            }
            let _ = self.save_account_recovery_emails(&map);
        }
    }

    pub fn get_account_recovery_email(&self, email: &str) -> Option<String> {
        let key = email.trim().to_ascii_lowercase();
        if key.is_empty() {
            return None;
        }
        let map = self.load_account_recovery_emails();
        if let Some(rec) = map.get(&key).map(|s| s.trim()).filter(|s| !s.is_empty()) {
            return Some(rec.to_string());
        }
        let conn = self.read_conn().ok()?;
        let mut stmt = conn
            .prepare(
                "SELECT COALESCE(note, '') FROM accounts
                 WHERE LOWER(email) = ?1 AND TRIM(COALESCE(note, '')) <> ''
                 ORDER BY id ASC",
            )
            .ok()?;
        let notes = stmt
            .query_map(params![&key], |r| r.get::<_, String>(0))
            .ok()?;
        for note in notes.flatten() {
            if let Some(extracted) = extract_recovery_email_from_note(&note, &key) {
                return Some(extracted);
            }
        }
        None
    }

    pub fn save_ui_preferences(&self, prefs: &UiPreferences) -> Result<(), String> {
        let norm = prefs.clone().normalized();
        self.set_setting("ui_preferences", &norm)
    }

    pub fn load_window_bounds(&self) -> Option<WindowBoundsState> {
        self.get_setting::<WindowBoundsState>("window_bounds")
            .ok()
            .flatten()
    }

    pub fn save_window_bounds(&self, bounds: &WindowBoundsState) -> Result<(), String> {
        self.set_setting("window_bounds", bounds)
    }

    // ======================== Groups & Tags ========================

    pub fn list_groups(&self) -> Result<Vec<Group>, String> {
        let conn = self.read_conn()?;
        let mut stmt = conn
            .prepare("SELECT id, parent_id, name FROM groups ORDER BY id ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Group {
                    group_id: Some(row.get(0)?),
                    parent_id: row.get(1)?,
                    name: row.get(2)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn create_group(&self, name: &str, parent_id: Option<i64>) -> Result<i64, String> {
        let clean = name.trim();
        if clean.is_empty() || clean.chars().count() > 100 {
            return Err("分组名称必须为 1 到 100 个字符".to_string());
        }
        let conn = self.write_conn()?;
        conn.execute(
            "INSERT INTO groups(parent_id, name, created_at) VALUES (?1, ?2, ?3)",
            params![parent_id, clean, now_iso()],
        )
        .map_err(|e| format!("创建分组失败（可能同级重名）: {e}"))?;
        Ok(conn.last_insert_rowid())
    }

    pub fn rename_group(&self, group_id: i64, name: &str) -> Result<(), String> {
        let clean = name.trim();
        if clean.is_empty() || clean.chars().count() > 100 {
            return Err("分组名称必须为 1 到 100 个字符".to_string());
        }
        let conn = self.write_conn()?;
        conn.execute(
            "UPDATE groups SET name = ?1 WHERE id = ?2",
            params![clean, group_id],
        )
        .map_err(|e| format!("重命名分组失败: {e}"))?;
        Ok(())
    }

    pub fn delete_group(&self, group_id: i64) -> Result<(), String> {
        let conn = self.write_conn()?;
        conn.execute("DELETE FROM groups WHERE id = ?1", params![group_id])
            .map_err(|e| format!("删除分组失败: {e}"))?;
        Ok(())
    }

    pub fn group_and_descendant_ids(&self, group_id: i64) -> Result<Vec<i64>, String> {
        let groups = self.list_groups()?;
        let mut children_map: HashMap<Option<i64>, Vec<i64>> = HashMap::new();
        for g in groups {
            if let Some(gid) = g.group_id {
                children_map.entry(g.parent_id).or_default().push(gid);
            }
        }
        let mut out = vec![group_id];
        let mut queue = children_map.remove(&Some(group_id)).unwrap_or_default();
        while let Some(cur) = queue.pop() {
            out.push(cur);
            if let Some(sub) = children_map.get(&Some(cur)) {
                queue.extend(sub.iter().copied());
            }
        }
        Ok(out)
    }

    pub fn list_tags(&self) -> Result<Vec<Tag>, String> {
        let conn = self.read_conn()?;
        let mut stmt = conn
            .prepare("SELECT id, name, color FROM tags ORDER BY name ASC")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Tag {
                    tag_id: Some(row.get(0)?),
                    name: row.get(1)?,
                    color: row.get(2)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn create_tag(&self, name: &str, color: &str) -> Result<i64, String> {
        let clean = name.trim();
        if clean.is_empty() || clean.chars().count() > 50 {
            return Err("标签名称必须为 1 到 50 个字符".to_string());
        }
        let col = if color.trim().is_empty() {
            "#64748b"
        } else {
            color.trim()
        };
        let conn = self.write_conn()?;
        conn.execute(
            "INSERT INTO tags(name, color) VALUES (?1, ?2)",
            params![clean, col],
        )
        .map_err(|e| format!("创建标签失败（名称已存在）: {e}"))?;
        Ok(conn.last_insert_rowid())
    }

    pub fn delete_tag(&self, tag_id: i64) -> Result<(), String> {
        let conn = self.write_conn()?;
        conn.execute("DELETE FROM tags WHERE id = ?1", params![tag_id])
            .map_err(|e| format!("删除标签失败: {e}"))?;
        Ok(())
    }

    pub fn assign_tag(&self, account_ids: &[i64], tag_id: i64, assign: bool) -> Result<(), String> {
        if account_ids.is_empty() {
            return Ok(());
        }
        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        for &aid in account_ids {
            if assign {
                tx.execute(
                    "INSERT OR IGNORE INTO account_tags(account_id, tag_id) VALUES (?1, ?2)",
                    params![aid, tag_id],
                )
                .map_err(|e| e.to_string())?;
            } else {
                tx.execute(
                    "DELETE FROM account_tags WHERE account_id = ?1 AND tag_id = ?2",
                    params![aid, tag_id],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())
    }

    // ======================== Accounts ========================

    pub fn add_accounts(&self, incoming: &[EmailAccount]) -> Result<AddAccountsResult, String> {
        let mut inserted = 0usize;
        let mut duplicates = 0usize;
        let mut updated = 0usize;
        let mut renamed_email_pairs: Vec<(String, String)> = Vec::new();
        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;

        for orig in incoming {
            let mut acc = orig.clone();
            acc.email = acc.email.trim().to_lowercase();
            acc.validate()?;
            let now = now_iso();
            let mut username = if acc.username.trim().is_empty() {
                acc.email.clone()
            } else {
                acc.username.trim().to_string()
            };

            let edit_target_id: Option<i64> = if let Some(aid) = acc.account_id.filter(|&id| id > 0)
            {
                let exists: bool = tx
                    .query_row(
                        "SELECT 1 FROM accounts WHERE id = ?1",
                        params![aid],
                        |_| Ok(true),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?
                    .unwrap_or(false);
                if exists {
                    Some(aid)
                } else {
                    None
                }
            } else {
                None
            };

            let conflict_id: Option<i64> = tx
                .query_row(
                    "SELECT id FROM accounts WHERE email = ?1 AND protocol = ?2",
                    params![acc.email, acc.protocol.as_str()],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;

            let mut existing_id: Option<i64> = if let Some(aid) = edit_target_id {
                match conflict_id {
                    Some(other_id) if other_id != aid => {
                        return Err(format!(
                            "邮箱 {} ({}) 已被账号列表中另一条目占用，无法重复修改为相同账号",
                            acc.email,
                            acc.protocol.as_str()
                        ));
                    }
                    _ => Some(aid),
                }
            } else {
                conflict_id
            };

            // Outlook 遗留 IMAP (UUID secret) 升级为 GRAPH 的兼容覆盖
            if existing_id.is_none() && acc.protocol == ProtocolType::Graph {
                let candidate: Option<(i64, String, String)> = tx
                    .query_row(
                        "SELECT id, provider, secret_ciphertext FROM accounts WHERE email = ?1 AND protocol = 'imap'",
                        params![acc.email],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?;
                if let Some((cid, prov, sec_ct)) = candidate {
                    if prov.eq_ignore_ascii_case("outlook") {
                        if let Ok(sec_plain) = self.cipher.decrypt_text(&sec_ct) {
                            if Uuid::parse_str(sec_plain.trim()).is_ok() {
                                existing_id = Some(cid);
                            }
                        }
                    }
                }
            }

            if let Some(eid) = existing_id {
                let existing = self.read_account_by_id(&tx, eid)?;
                let is_explicit_edit = edit_target_id == Some(eid);
                let email_renamed =
                    is_explicit_edit && !existing.email.eq_ignore_ascii_case(&acc.email);
                if email_renamed && username.eq_ignore_ascii_case(&existing.email) {
                    username = acc.email.clone();
                }
                let expected_totp = if is_explicit_edit {
                    acc.totp_secret.trim().to_string()
                } else if acc.totp_secret.is_empty() {
                    existing.totp_secret.clone()
                } else {
                    acc.totp_secret.clone()
                };
                let expected_group = if is_explicit_edit {
                    acc.group_id
                } else {
                    acc.group_id.or(existing.group_id)
                };
                let expected_proxy = if is_explicit_edit {
                    acc.proxy_id
                } else {
                    acc.proxy_id.or(existing.proxy_id)
                };
                let expected_note = if is_explicit_edit
                    || acc.account_id.is_some()
                    || !acc.note.trim().is_empty()
                {
                    truncate_chars(acc.note.trim(), 240)
                } else {
                    existing.note.clone()
                };

                let same = existing.email == acc.email
                    && existing.provider == acc.provider
                    && existing.protocol == acc.protocol
                    && existing.host == acc.host
                    && existing.port == acc.port
                    && existing.security == acc.security
                    && existing.username == username
                    && existing.secret == acc.secret
                    && existing.refresh_token == acc.refresh_token
                    && existing.client_id == acc.client_id
                    && existing.tenant == acc.tenant
                    && existing.oauth_provider == acc.oauth_provider
                    && existing.smtp_host == acc.smtp_host
                    && existing.smtp_port == acc.smtp_port
                    && existing.smtp_security == acc.smtp_security
                    && existing.proxy_id == expected_proxy
                    && existing.totp_secret == expected_totp
                    && existing.realtime_idle == acc.realtime_idle
                    && existing.note == expected_note
                    && existing.group_id == expected_group;

                if same {
                    duplicates += 1;
                } else {
                    tx.execute(
                        "UPDATE accounts SET
                            provider = ?1, protocol = ?2, host = ?3, port = ?4, security = ?5,
                            username = ?6, secret_ciphertext = ?7, refresh_token_ciphertext = ?8,
                            client_id = ?9, tenant = ?10, oauth_provider = ?11, smtp_host = ?12,
                            smtp_port = ?13, smtp_security = ?14, proxy_id = ?15, web_auth_status = ?16,
                            totp_ciphertext = ?17, group_id = ?18, status = 'disconnected',
                            status_detail = '配置已更新，等待重新连接', updated_at = ?19,
                            realtime_idle = ?21, note = ?22, email = ?23
                         WHERE id = ?20",
                        params![
                            acc.provider,
                            acc.protocol.as_str(),
                            acc.host,
                            acc.port,
                            acc.security.as_str(),
                            username,
                            self.cipher.encrypt_text(&acc.secret)?,
                            self.cipher.encrypt_text(&acc.refresh_token)?,
                            acc.client_id,
                            if acc.tenant.is_empty() { "common" } else { &acc.tenant },
                            acc.oauth_provider,
                            acc.smtp_host,
                            acc.smtp_port,
                            acc.smtp_security.as_str(),
                            expected_proxy,
                            acc.web_auth_status,
                            self.cipher.encrypt_text(&expected_totp)?,
                            expected_group,
                            now,
                            eid,
                            acc.realtime_idle as i32,
                            expected_note,
                            acc.email,
                        ],
                    )
                    .map_err(|e| format!("更新邮箱账号配置失败: {e}"))?;
                    if email_renamed {
                        renamed_email_pairs.push((existing.email.clone(), acc.email.clone()));
                    }
                    updated += 1;
                }
                continue;
            }

            let changed = tx
                .execute(
                    "INSERT OR IGNORE INTO accounts (
                        email, provider, protocol, host, port, security, username,
                        secret_ciphertext, refresh_token_ciphertext, client_id, tenant,
                        oauth_provider, smtp_host, smtp_port, smtp_security, proxy_id,
                        web_auth_status, totp_ciphertext, realtime_idle, note, group_id, status, status_detail,
                        last_fetch_at, created_at, updated_at
                    ) VALUES (
                        ?1, ?2, ?3, ?4, ?5, ?6, ?7,
                        ?8, ?9, ?10, ?11,
                        ?12, ?13, ?14, ?15, ?16,
                        ?17, ?18, ?19, ?20, ?21, ?22, ?23,
                        ?24, ?25, ?26
                    )",
                    params![
                        acc.email,
                        acc.provider,
                        acc.protocol.as_str(),
                        acc.host,
                        acc.port,
                        acc.security.as_str(),
                        username,
                        self.cipher.encrypt_text(&acc.secret)?,
                        self.cipher.encrypt_text(&acc.refresh_token)?,
                        acc.client_id,
                        if acc.tenant.is_empty() { "common" } else { &acc.tenant },
                        acc.oauth_provider,
                        acc.smtp_host,
                        acc.smtp_port,
                        acc.smtp_security.as_str(),
                        acc.proxy_id,
                        if acc.web_auth_status.is_empty() {
                            "not_configured"
                        } else {
                            &acc.web_auth_status
                        },
                        self.cipher.encrypt_text(&acc.totp_secret)?,
                        acc.realtime_idle as i32,
                        truncate_chars(acc.note.trim(), 240),
                        acc.group_id,
                        acc.status.as_str(),
                        acc.status_detail,
                        acc.last_fetch_at,
                        now,
                        now,
                    ],
                )
                .map_err(|e| format!("插入账号失败: {e}"))?;
            if changed > 0 {
                inserted += 1;
            } else {
                duplicates += 1;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        drop(conn);
        for (old_email, new_email) in renamed_email_pairs {
            self.migrate_account_recovery_email_key(&old_email, &new_email);
        }
        Ok(AddAccountsResult {
            inserted,
            duplicates,
            updated,
        })
    }

    fn read_account_by_id(&self, conn: &Connection, account_id: i64) -> Result<EmailAccount, String> {
        let mut acc = conn
            .query_row(
                "SELECT id, email, provider, protocol, host, port, security, username,
                        secret_ciphertext, refresh_token_ciphertext, client_id, tenant,
                        oauth_provider, smtp_host, smtp_port, smtp_security, proxy_id,
                        web_auth_status, totp_ciphertext, group_id, status, status_detail,
                        last_fetch_at, created_at, updated_at, COALESCE(realtime_idle, 0),
                        token_refreshed_at, COALESCE(note, '')
                 FROM accounts WHERE id = ?1",
                params![account_id],
                |row| self.row_to_account(row),
            )
            .map_err(|e| format!("查询账号 {account_id} 失败: {e}"))??;
        let mut tag_stmt = conn
            .prepare(
                "SELECT t.id, t.name, t.color
                 FROM tags t JOIN account_tags at ON at.tag_id = t.id
                 WHERE at.account_id = ?1 ORDER BY t.name ASC",
            )
            .map_err(|e| e.to_string())?;
        let tags = tag_stmt
            .query_map(params![account_id], |r| {
                Ok(Tag {
                    tag_id: Some(r.get(0)?),
                    name: r.get(1)?,
                    color: r.get(2)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        acc.tags = tags;
        Ok(acc)
    }

    fn row_to_account(&self, row: &rusqlite::Row<'_>) -> rusqlite::Result<Result<EmailAccount, String>> {
        let id: i64 = row.get(0)?;
        let email: String = row.get(1)?;
        let provider: String = row.get(2)?;
        let protocol_s: String = row.get(3)?;
        let host: String = row.get(4)?;
        let port: u16 = row.get(5)?;
        let security_s: String = row.get(6)?;
        let username: String = row.get(7)?;
        let secret_ct: String = row.get(8)?;
        let refresh_ct: String = row.get(9)?;
        let client_id: String = row.get(10)?;
        let tenant: String = row.get(11)?;
        let oauth_provider: String = row.get(12)?;
        let smtp_host: String = row.get(13)?;
        let smtp_port: u16 = row.get(14)?;
        let smtp_sec_s: String = row.get(15)?;
        let proxy_id: Option<i64> = row.get(16)?;
        let web_auth_status: String = row.get(17)?;
        let totp_ct: String = row.get(18)?;
        let group_id: Option<i64> = row.get(19)?;
        let status_s: String = row.get(20)?;
        let status_detail: String = row.get(21)?;
        let last_fetch_at: Option<String> = row.get(22)?;
        let created_at: Option<String> = row.get(23)?;
        let updated_at: Option<String> = row.get(24)?;
        let realtime_idle: bool = row.get::<_, i32>(25).unwrap_or(0) != 0;
        let token_refreshed_at: Option<String> = row.get::<_, Option<String>>(26).unwrap_or(None);
        let note: String = row.get::<_, String>(27).unwrap_or_default();

        let secret = match self.cipher.decrypt_text(&secret_ct) {
            Ok(v) => v,
            Err(e) => return Ok(Err(e)),
        };
        let refresh_token = match self.cipher.decrypt_text(&refresh_ct) {
            Ok(v) => v,
            Err(e) => return Ok(Err(e)),
        };
        let totp_secret = match self.cipher.decrypt_text(&totp_ct) {
            Ok(v) => v,
            Err(e) => return Ok(Err(e)),
        };
        let status = AccountStatus::from_str_lossy(&status_s);
        let has_totp = !totp_secret.trim().is_empty();
        let has_oauth = !refresh_token.trim().is_empty() && !client_id.trim().is_empty();

        Ok(Ok(EmailAccount {
            account_id: Some(id),
            email,
            provider,
            protocol: ProtocolType::from_str_lossy(&protocol_s),
            host,
            port,
            security: SecurityMode::from_str_with_port(&security_s, port),
            username,
            secret,
            refresh_token,
            client_id,
            tenant,
            oauth_provider,
            smtp_host,
            smtp_port,
            smtp_security: SecurityMode::from_str_with_port(&smtp_sec_s, smtp_port),
            proxy_id,
            web_auth_status,
            totp_secret,
            has_totp,
            has_oauth,
            realtime_idle,
            note,
            group_id,
            tags: Vec::new(),
            status,
            status_label: status.label().to_string(),
            status_detail,
            last_fetch_at,
            token_refreshed_at,
            created_at,
            updated_at,
        }))
    }

    pub fn get_account(&self, account_id: i64) -> Result<Option<EmailAccount>, String> {
        let conn = self.read_conn()?;
        let exists: Option<i64> = conn
            .query_row("SELECT id FROM accounts WHERE id = ?1", params![account_id], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        if exists.is_none() {
            return Ok(None);
        }
        self.read_account_by_id(&conn, account_id).map(Some)
    }

    /// 按邮箱地址精确索引查询 (`email = ?1 COLLATE NOCASE`)，仅查询并 AES-GCM 解密命中的 1~2 行账号及其标签，绝不全表遍历解密千级账号
    pub fn find_accounts_by_email(&self, email: &str) -> Result<Vec<EmailAccount>, String> {
        let clean = email.trim();
        if clean.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.read_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, email, provider, protocol, host, port, security, username,
                        secret_ciphertext, refresh_token_ciphertext, client_id, tenant,
                        oauth_provider, smtp_host, smtp_port, smtp_security, proxy_id,
                        web_auth_status, totp_ciphertext, group_id, status, status_detail,
                        last_fetch_at, created_at, updated_at, COALESCE(realtime_idle, 0),
                        token_refreshed_at, COALESCE(note, '')
                 FROM accounts
                 WHERE email = ?1 COLLATE NOCASE
                 ORDER BY id ASC",
            )
            .map_err(|e| e.to_string())?;
        let mapped = stmt
            .query_map(params![clean], |row| self.row_to_account(row))
            .map_err(|e| e.to_string())?;
        let mut tag_stmt = conn
            .prepare(
                "SELECT t.id, t.name, t.color
                 FROM tags t JOIN account_tags at ON at.tag_id = t.id
                 WHERE at.account_id = ?1 ORDER BY t.name ASC",
            )
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for item in mapped {
            let mut acc = item.map_err(|e| e.to_string())??;
            if let Some(aid) = acc.account_id {
                let tags = tag_stmt
                    .query_map(params![aid], |r| {
                        Ok(Tag {
                            tag_id: Some(r.get(0)?),
                            name: r.get(1)?,
                            color: r.get(2)?,
                        })
                    })
                    .map_err(|e| e.to_string())?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| e.to_string())?;
                acc.tags = tags;
            }
            out.push(acc);
        }
        Ok(out)
    }

    pub fn list_accounts(&self) -> Result<Vec<EmailAccount>, String> {
        let conn = self.read_conn()?;
        let mut tag_map: HashMap<i64, Vec<Tag>> = HashMap::new();
        {
            let mut ts = conn
                .prepare(
                    "SELECT at.account_id, t.id, t.name, t.color
                     FROM account_tags at JOIN tags t ON t.id = at.tag_id
                     ORDER BY t.name ASC",
                )
                .map_err(|e| e.to_string())?;
            let rows = ts
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        Tag {
                            tag_id: Some(r.get(1)?),
                            name: r.get(2)?,
                            color: r.get(3)?,
                        },
                    ))
                })
                .map_err(|e| e.to_string())?;
            for pair in rows {
                let (aid, tag) = pair.map_err(|e| e.to_string())?;
                tag_map.entry(aid).or_default().push(tag);
            }
        }

        let mut stmt = conn
            .prepare(
                "SELECT id, email, provider, protocol, host, port, security, username,
                        secret_ciphertext, refresh_token_ciphertext, client_id, tenant,
                        oauth_provider, smtp_host, smtp_port, smtp_security, proxy_id,
                        web_auth_status, totp_ciphertext, group_id, status, status_detail,
                        last_fetch_at, created_at, updated_at, COALESCE(realtime_idle, 0),
                        token_refreshed_at, COALESCE(note, '')
                 FROM accounts ORDER BY id ASC",
            )
            .map_err(|e| e.to_string())?;
        let mapped = stmt
            .query_map([], |row| self.row_to_account(row))
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for item in mapped {
            let mut acc = item.map_err(|e| e.to_string())??;
            if let Some(aid) = acc.account_id {
                if let Some(tags) = tag_map.remove(&aid) {
                    acc.tags = tags;
                }
            }
            out.push(acc);
        }
        Ok(out)
    }

    /// 免解密轻量账号查询：不执行任何 `AES-256-GCM` 解密，直接通过 SQL 密文列非空判断填充 `has_oauth` / `has_totp`（密文字段留空字符串，其他元数据与标签全量填充）
    pub fn list_accounts_lightweight(&self) -> Result<Vec<EmailAccount>, String> {
        let conn = self.read_conn()?;
        let mut tag_map: HashMap<i64, Vec<Tag>> = HashMap::new();
        {
            let mut ts = conn
                .prepare(
                    "SELECT at.account_id, t.id, t.name, t.color
                     FROM account_tags at JOIN tags t ON t.id = at.tag_id
                     ORDER BY t.name ASC",
                )
                .map_err(|e| e.to_string())?;
            let rows = ts
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        Tag {
                            tag_id: Some(r.get(1)?),
                            name: r.get(2)?,
                            color: r.get(3)?,
                        },
                    ))
                })
                .map_err(|e| e.to_string())?;
            for pair in rows {
                let (aid, tag) = pair.map_err(|e| e.to_string())?;
                tag_map.entry(aid).or_default().push(tag);
            }
        }

        let mut stmt = conn
            .prepare(
                "SELECT id, email, provider, protocol, host, port, security, username,
                        CASE WHEN TRIM(COALESCE(refresh_token_ciphertext, '')) <> '' AND TRIM(COALESCE(client_id, '')) <> '' THEN 1 ELSE 0 END AS has_oauth,
                        CASE WHEN TRIM(COALESCE(totp_ciphertext, '')) <> '' THEN 1 ELSE 0 END AS has_totp,
                        client_id, tenant,
                        oauth_provider, smtp_host, smtp_port, smtp_security, proxy_id,
                        web_auth_status, group_id, status, status_detail,
                        last_fetch_at, created_at, updated_at, COALESCE(realtime_idle, 0),
                        token_refreshed_at, COALESCE(note, '')
                 FROM accounts ORDER BY id ASC",
            )
            .map_err(|e| e.to_string())?;
        let mapped = stmt
            .query_map([], |row| {
                let id: i64 = row.get(0)?;
                let email: String = row.get(1)?;
                let provider: String = row.get(2)?;
                let protocol_s: String = row.get(3)?;
                let host: String = row.get(4)?;
                let port: u16 = row.get(5)?;
                let security_s: String = row.get(6)?;
                let username: String = row.get(7)?;
                let has_oauth: bool = row.get::<_, i32>(8).unwrap_or(0) != 0;
                let has_totp: bool = row.get::<_, i32>(9).unwrap_or(0) != 0;
                let client_id: String = row.get(10)?;
                let tenant: String = row.get(11)?;
                let oauth_provider: String = row.get(12)?;
                let smtp_host: String = row.get(13)?;
                let smtp_port: u16 = row.get(14)?;
                let smtp_sec_s: String = row.get(15)?;
                let proxy_id: Option<i64> = row.get(16)?;
                let web_auth_status: String = row.get(17)?;
                let group_id: Option<i64> = row.get(18)?;
                let status_s: String = row.get(19)?;
                let status_detail: String = row.get(20)?;
                let last_fetch_at: Option<String> = row.get(21)?;
                let created_at: Option<String> = row.get(22)?;
                let updated_at: Option<String> = row.get(23)?;
                let realtime_idle: bool = row.get::<_, i32>(24).unwrap_or(0) != 0;
                let token_refreshed_at: Option<String> =
                    row.get::<_, Option<String>>(25).unwrap_or(None);
                let note: String = row.get::<_, String>(26).unwrap_or_default();
                let status = AccountStatus::from_str_lossy(&status_s);

                Ok(EmailAccount {
                    account_id: Some(id),
                    email,
                    provider,
                    protocol: ProtocolType::from_str_lossy(&protocol_s),
                    host,
                    port,
                    security: SecurityMode::from_str_with_port(&security_s, port),
                    username,
                    secret: String::new(),
                    refresh_token: String::new(),
                    client_id,
                    tenant,
                    oauth_provider,
                    smtp_host,
                    smtp_port,
                    smtp_security: SecurityMode::from_str_with_port(&smtp_sec_s, smtp_port),
                    proxy_id,
                    web_auth_status,
                    totp_secret: String::new(),
                    has_totp,
                    has_oauth,
                    realtime_idle,
                    note,
                    group_id,
                    tags: Vec::new(),
                    status,
                    status_label: status.label().to_string(),
                    status_detail,
                    last_fetch_at,
                    token_refreshed_at,
                    created_at,
                    updated_at,
                })
            })
            .map_err(|e| e.to_string())?;

        let mut out = Vec::new();
        for item in mapped {
            let mut acc = item.map_err(|e| e.to_string())?;
            if let Some(aid) = acc.account_id {
                if let Some(tags) = tag_map.remove(&aid) {
                    acc.tags = tags;
                }
            }
            out.push(acc);
        }
        Ok(out)
    }

    /// 零解密按分组聚合统计当前可见邮箱数量，返回 `(可见总账号数, HashMap<Option<group_id>, 账号数>)`
    pub fn count_visible_accounts_by_group(
        &self,
        include_hme: bool,
        include_cf: bool,
    ) -> Result<(usize, HashMap<Option<i64>, usize>), String> {
        let conn = self.read_conn()?;
        let sql = match Self::excluded_virtual_providers_sql_list(include_hme, include_cf) {
            None => "SELECT group_id, COUNT(*) FROM accounts GROUP BY group_id".to_string(),
            Some(excl) => format!(
                "SELECT group_id, COUNT(*) FROM accounts
                 WHERE LOWER(TRIM(COALESCE(oauth_provider, ''))) NOT IN {excl}
                 GROUP BY group_id"
            ),
        };
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, i64>(1)?))
            })
            .map_err(|e| e.to_string())?;
        let mut total = 0usize;
        let mut by_group: HashMap<Option<i64>, usize> = HashMap::new();
        for item in rows {
            let (gid, cnt) = item.map_err(|e| e.to_string())?;
            let c = cnt.max(0) as usize;
            total += c;
            *by_group.entry(gid).or_insert(0) += c;
        }
        Ok((total, by_group))
    }

    pub fn set_account_realtime_idle(&self, account_id: i64, enabled: bool) -> Result<(), String> {
        let conn = self.write_conn()?;
        if enabled {
            let oauth_prov: String = conn
                .query_row(
                    "SELECT LOWER(TRIM(COALESCE(oauth_provider, ''))) FROM accounts WHERE id = ?1",
                    params![account_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?
                .unwrap_or_default();
            if oauth_prov == "icloud_hme" {
                return Err("iCloud 隐藏邮件地址虚拟账号不支持开启 IMAP IDLE 实时推送".to_string());
            }
            if oauth_prov == "cf_temp_mail" {
                return Err("Cloudflare 域名临时邮箱虚拟账号不支持开启 IMAP IDLE 实时推送".to_string());
            }
        }
        conn.execute(
            "UPDATE accounts SET realtime_idle = ?1, updated_at = ?2 WHERE id = ?3",
            params![enabled as i32, now_iso(), account_id],
        )
        .map_err(|e| format!("切换实时监听开关失败: {e}"))?;
        Ok(())
    }

    pub fn set_accounts_realtime_idle(
        &self,
        account_ids: &[i64],
        enabled: bool,
    ) -> Result<usize, String> {
        if account_ids.is_empty() {
            return Ok(0);
        }
        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let now = now_iso();
        let mut affected = 0usize;
        for &aid in account_ids {
            if enabled {
                affected += tx
                    .execute(
                        "UPDATE accounts
                         SET realtime_idle = 1, updated_at = ?1
                         WHERE id = ?2
                           AND protocol = 'imap'
                           AND LOWER(COALESCE(oauth_provider, '')) NOT IN ('icloud_hme', 'cf_temp_mail')",
                        params![now, aid],
                    )
                    .map_err(|e| e.to_string())?;
            } else {
                affected += tx
                    .execute(
                        "UPDATE accounts SET realtime_idle = 0, updated_at = ?1 WHERE id = ?2",
                        params![now, aid],
                    )
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(affected)
    }

    pub fn update_account_note(&self, account_id: i64, note: &str) -> Result<String, String> {
        let clean = truncate_chars(note.trim(), 240);
        let conn = self.write_conn()?;
        conn.execute(
            "UPDATE accounts SET note = ?1, updated_at = ?2 WHERE id = ?3",
            params![clean, now_iso(), account_id],
        )
        .map_err(|e| format!("更新邮箱备注失败: {e}"))?;
        Ok(clean)
    }

    pub fn list_realtime_idle_accounts(&self) -> Result<Vec<EmailAccount>, String> {
        let conn = self.read_conn()?;
        let mut tag_map: HashMap<i64, Vec<Tag>> = HashMap::new();
        {
            let mut ts = conn
                .prepare(
                    "SELECT at.account_id, t.id, t.name, t.color
                     FROM account_tags at JOIN tags t ON t.id = at.tag_id
                     ORDER BY t.name ASC",
                )
                .map_err(|e| e.to_string())?;
            let rows = ts
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        Tag {
                            tag_id: Some(r.get(1)?),
                            name: r.get(2)?,
                            color: r.get(3)?,
                        },
                    ))
                })
                .map_err(|e| e.to_string())?;
            for pair in rows {
                let (aid, tag) = pair.map_err(|e| e.to_string())?;
                tag_map.entry(aid).or_default().push(tag);
            }
        }

        let mut stmt = conn
            .prepare(
                "SELECT id, email, provider, protocol, host, port, security, username,
                        secret_ciphertext, refresh_token_ciphertext, client_id, tenant,
                        oauth_provider, smtp_host, smtp_port, smtp_security, proxy_id,
                        web_auth_status, totp_ciphertext, group_id, status, status_detail,
                        last_fetch_at, created_at, updated_at, COALESCE(realtime_idle, 0),
                        token_refreshed_at, COALESCE(note, '')
                 FROM accounts
                 WHERE COALESCE(realtime_idle, 0) = 1
                   AND protocol = 'imap'
                   AND LOWER(COALESCE(oauth_provider, '')) NOT IN ('icloud_hme', 'cf_temp_mail')
                 ORDER BY id ASC",
            )
            .map_err(|e| e.to_string())?;
        let mapped = stmt
            .query_map([], |row| self.row_to_account(row))
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for item in mapped {
            let mut acc = item.map_err(|e| e.to_string())??;
            if let Some(aid) = acc.account_id {
                if let Some(tags) = tag_map.remove(&aid) {
                    acc.tags = tags;
                }
            }
            out.push(acc);
        }
        Ok(out)
    }

    pub fn update_account_status(
        &self,
        account_id: i64,
        status: AccountStatus,
        detail: &str,
    ) -> Result<(), String> {
        let now = now_iso();
        let last_fetch = if status == AccountStatus::Success {
            Some(now.clone())
        } else {
            None
        };
        let detail_trimmed = truncate_chars(detail, 500);
        let conn = self.write_conn()?;
        conn.execute(
            "UPDATE accounts
             SET status = ?1, status_detail = ?2,
                 last_fetch_at = COALESCE(?3, last_fetch_at), updated_at = ?4
             WHERE id = ?5",
            params![status.as_str(), detail_trimmed, last_fetch, now, account_id],
        )
        .map_err(|e| format!("更新账号状态失败: {e}"))?;
        Ok(())
    }

    /// 持久化 OAuth2 换票后滚动签发的最新 Refresh Token 与最近刷票时间戳
    pub fn persist_refreshed_oauth_token(
        &self,
        account_id: i64,
        new_refresh_token: Option<&str>,
        mark_healthy_detail: Option<&str>,
    ) -> Result<(bool, String, String), String> {
        let now = now_iso();
        let conn = self.write_conn()?;
        let old_ct: Option<String> = conn
            .query_row(
                "SELECT refresh_token_ciphertext FROM accounts WHERE id = ?1",
                params![account_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| format!("读取账号旧令牌失败: {e}"))?;
        let Some(old_ct_val) = old_ct else {
            return Err(format!("账号 {account_id} 不存在"));
        };
        let old_plain = self.cipher.decrypt_text(&old_ct_val).unwrap_or_default();

        let incoming_clean = new_refresh_token
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let (rotated, effective_rt, next_ct) = match incoming_clean {
            Some(rt) if rt != old_plain => (true, rt.to_string(), self.cipher.encrypt_text(rt)?),
            _ => (false, old_plain, old_ct_val),
        };

        if let Some(det) = mark_healthy_detail {
            let det_trimmed = truncate_chars(det, 500);
            conn.execute(
                "UPDATE accounts
                 SET refresh_token_ciphertext = ?1,
                     token_refreshed_at = ?2,
                     status = 'success',
                     status_detail = ?3,
                     updated_at = ?2
                 WHERE id = ?4",
                params![next_ct, now, det_trimmed, account_id],
            )
            .map_err(|e| format!("更新账号最新 Refresh Token 失败: {e}"))?;
        } else {
            conn.execute(
                "UPDATE accounts
                 SET refresh_token_ciphertext = ?1,
                     token_refreshed_at = ?2,
                     updated_at = ?2
                 WHERE id = ?3",
                params![next_ct, now, account_id],
            )
            .map_err(|e| format!("记录最新 Refresh Token 失败: {e}"))?;
        }

        Ok((rotated, effective_rt, now))
    }

    pub fn update_accounts_group(
        &self,
        account_ids: &[i64],
        group_id: Option<i64>,
    ) -> Result<(), String> {
        if account_ids.is_empty() {
            return Ok(());
        }
        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let now = now_iso();
        for &aid in account_ids {
            tx.execute(
                "UPDATE accounts SET group_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![group_id, now, aid],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    /// 查找或自动创建指定名称的一级分组，并将传入账号批量移入该分组
    pub fn archive_accounts_to_named_group(
        &self,
        group_name: &str,
        account_ids: &[i64],
    ) -> Result<(i64, String, usize), String> {
        let clean_name = {
            let t = group_name.trim();
            if t.is_empty() {
                "异常待处理"
            } else {
                t
            }
        };
        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let now = now_iso();
        let existing_gid: Option<i64> = tx
            .query_row(
                "SELECT id FROM groups WHERE parent_id IS NULL AND name = ?1 LIMIT 1",
                params![clean_name],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let gid = match existing_gid {
            Some(id) => id,
            None => {
                tx.execute(
                    "INSERT INTO groups(parent_id, name, created_at) VALUES (NULL, ?1, ?2)",
                    params![clean_name, &now],
                )
                .map_err(|e| format!("自动创建分组失败: {e}"))?;
                tx.last_insert_rowid()
            }
        };
        let mut moved = 0usize;
        for &aid in account_ids {
            moved += tx
                .execute(
                    "UPDATE accounts SET group_id = ?1, updated_at = ?2
                     WHERE id = ?3 AND LOWER(COALESCE(oauth_provider, '')) NOT IN ('icloud_hme', 'cf_temp_mail')",
                    params![gid, &now, aid],
                )
                .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok((gid, clean_name.to_string(), moved))
    }

    pub fn bind_accounts_proxy(
        &self,
        account_ids: &[i64],
        proxy_id: Option<i64>,
    ) -> Result<(), String> {
        if account_ids.is_empty() {
            return Ok(());
        }
        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let now = now_iso();
        for &aid in account_ids {
            tx.execute(
                "UPDATE accounts SET proxy_id = ?1, updated_at = ?2 WHERE id = ?3",
                params![proxy_id, now, aid],
            )
            .map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn update_account_connection(
        &self,
        account_id: i64,
        host: &str,
        port: u16,
        security: SecurityMode,
        protocol: ProtocolType,
    ) -> Result<(), String> {
        if host.trim().is_empty() || port == 0 {
            return Err("服务器或端口不正确".to_string());
        }
        let conn = self.write_conn()?;
        conn.execute(
            "UPDATE accounts SET host = ?1, port = ?2, security = ?3, protocol = ?4, updated_at = ?5 WHERE id = ?6",
            params![host.trim(), port, security.as_str(), protocol.as_str(), now_iso(), account_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Outlook OAuth2 双栈（Graph ⇄ IMAP/SMTP XOAUTH2）自适应成功后的传输协议持久化自愈
    pub fn heal_account_transport(&self, account_id: i64, healed: &EmailAccount) -> Result<(), String> {
        if account_id <= 0 {
            return Ok(());
        }
        let conn = self.write_conn()?;
        conn.execute(
            "UPDATE accounts
             SET protocol = ?1, host = ?2, port = ?3, security = ?4,
                 smtp_host = ?5, smtp_port = ?6, smtp_security = ?7, updated_at = ?8
             WHERE id = ?9",
            params![
                healed.protocol.as_str(),
                healed.host.trim(),
                healed.port,
                healed.security.as_str(),
                healed.smtp_host.trim(),
                healed.smtp_port,
                healed.smtp_security.as_str(),
                now_iso(),
                account_id
            ],
        )
        .map_err(|e| format!("自愈更新账号协议失败: {e}"))?;
        Ok(())
    }

    pub fn update_refresh_token(&self, account_id: i64, refresh_token: &str) -> Result<(), String> {
        if account_id <= 0 || refresh_token.trim().is_empty() {
            return Err("账号或 Refresh Token 无效".to_string());
        }
        let enc = self.cipher.encrypt_text(refresh_token.trim())?;
        let conn = self.write_conn()?;
        let n = conn
            .execute(
                "UPDATE accounts
                 SET refresh_token_ciphertext = ?1, status = 'disconnected',
                     status_detail = 'Microsoft 权限已更新，等待重新连接', updated_at = ?2
                 WHERE id = ?3",
                params![enc, now_iso(), account_id],
            )
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("找不到需要更新的账号".to_string());
        }
        Ok(())
    }

    /// 批量简易修改多选账号配置（支持收件主机端口、发件主机端口、密码、备注覆盖以及一键清空失效令牌/2FA）
    pub fn batch_patch_accounts(
        &self,
        req: &crate::domain::BatchAccountPatchRequest,
    ) -> Result<usize, String> {
        let unique: Vec<i64> = req
            .account_ids
            .iter()
            .copied()
            .filter(|&id| id > 0)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        if unique.is_empty() {
            return Ok(0);
        }
        let secret_ct_opt = if req.update_secret {
            Some(self.cipher.encrypt_text(req.secret.trim())?)
        } else {
            None
        };
        let cleaned_note = truncate_chars(req.note.trim(), 500);
        let now = now_iso();

        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut touched = 0usize;

        for &aid in &unique {
            let oauth_prov: String = tx
                .query_row(
                    "SELECT LOWER(TRIM(COALESCE(oauth_provider, ''))) FROM accounts WHERE id = ?1",
                    params![aid],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?
                .unwrap_or_default();
            let is_virtual_readonly = oauth_prov == "icloud_hme" || oauth_prov == "cf_temp_mail";

            let mut changed = false;
            // 严禁篡改或清空 iCloud HME / Cloudflare 临时邮虚拟账号的 protocol / host / port / secret / oauth_provider / client_id
            if !is_virtual_readonly && req.update_imap {
                if let Some(proto) = req.protocol {
                    let _ = tx.execute(
                        "UPDATE OR IGNORE accounts SET protocol = ?1, updated_at = ?2 WHERE id = ?3",
                        params![proto.as_str(), &now, aid],
                    );
                    changed = true;
                }
                if !req.host.trim().is_empty() {
                    tx.execute(
                        "UPDATE accounts SET host = ?1, updated_at = ?2 WHERE id = ?3",
                        params![req.host.trim().to_lowercase(), &now, aid],
                    )
                    .map_err(|e| e.to_string())?;
                    changed = true;
                }
                if req.port > 0 {
                    tx.execute(
                        "UPDATE accounts SET port = ?1, updated_at = ?2 WHERE id = ?3",
                        params![req.port, &now, aid],
                    )
                    .map_err(|e| e.to_string())?;
                    changed = true;
                }
                if let Some(sec) = req.security {
                    tx.execute(
                        "UPDATE accounts SET security = ?1, updated_at = ?2 WHERE id = ?3",
                        params![sec.as_str(), &now, aid],
                    )
                    .map_err(|e| e.to_string())?;
                    changed = true;
                }
            }
            if !is_virtual_readonly && req.update_smtp {
                if !req.smtp_host.trim().is_empty() {
                    tx.execute(
                        "UPDATE accounts SET smtp_host = ?1, updated_at = ?2 WHERE id = ?3",
                        params![req.smtp_host.trim().to_lowercase(), &now, aid],
                    )
                    .map_err(|e| e.to_string())?;
                    changed = true;
                }
                if req.smtp_port > 0 {
                    tx.execute(
                        "UPDATE accounts SET smtp_port = ?1, updated_at = ?2 WHERE id = ?3",
                        params![req.smtp_port, &now, aid],
                    )
                    .map_err(|e| e.to_string())?;
                    changed = true;
                }
                if let Some(ssec) = req.smtp_security {
                    tx.execute(
                        "UPDATE accounts SET smtp_security = ?1, updated_at = ?2 WHERE id = ?3",
                        params![ssec.as_str(), &now, aid],
                    )
                    .map_err(|e| e.to_string())?;
                    changed = true;
                }
            }
            if !is_virtual_readonly {
                if let Some(ref sec_ct) = secret_ct_opt {
                    tx.execute(
                        "UPDATE accounts SET secret_ciphertext = ?1, updated_at = ?2 WHERE id = ?3",
                        params![sec_ct, &now, aid],
                    )
                    .map_err(|e| e.to_string())?;
                    changed = true;
                }
            }
            if req.update_note {
                tx.execute(
                    "UPDATE accounts SET note = ?1, updated_at = ?2 WHERE id = ?3",
                    params![&cleaned_note, &now, aid],
                )
                .map_err(|e| e.to_string())?;
                changed = true;
            }
            if !is_virtual_readonly && req.clear_oauth_tokens {
                tx.execute(
                    "UPDATE accounts
                     SET refresh_token_ciphertext = '',
                         client_id = '',
                         oauth_provider = '',
                         token_refreshed_at = NULL,
                         protocol = CASE WHEN protocol = 'graph' THEN 'imap' ELSE protocol END,
                         host = CASE WHEN protocol = 'graph' AND TRIM(host) = '' THEN 'outlook.office365.com' ELSE host END,
                         port = CASE WHEN protocol = 'graph' AND (port <= 0 OR TRIM(host) = '') THEN 993 ELSE port END,
                         security = CASE WHEN protocol = 'graph' THEN 'ssl' ELSE security END,
                         smtp_host = CASE WHEN protocol = 'graph' AND TRIM(smtp_host) = '' THEN 'smtp.office365.com' ELSE smtp_host END,
                         smtp_port = CASE WHEN protocol = 'graph' AND (smtp_port <= 0 OR TRIM(smtp_host) = '') THEN 587 ELSE smtp_port END,
                         smtp_security = CASE WHEN protocol = 'graph' AND TRIM(smtp_host) = '' THEN 'starttls' ELSE smtp_security END,
                         updated_at = ?1
                     WHERE id = ?2",
                    params![&now, aid],
                )
                .map_err(|e| e.to_string())?;
                changed = true;
            }
            if !is_virtual_readonly && req.clear_totp {
                tx.execute(
                    "UPDATE accounts SET totp_ciphertext = '', updated_at = ?1 WHERE id = ?2",
                    params![&now, aid],
                )
                .map_err(|e| e.to_string())?;
                changed = true;
            }
            if changed {
                touched += 1;
            }
        }

        tx.commit().map_err(|e| e.to_string())?;
        Ok(touched)
    }

    pub fn delete_accounts(&self, account_ids: &[i64], eml_root: &Path) -> Result<usize, String> {
        let unique: Vec<i64> = account_ids
            .iter()
            .copied()
            .filter(|&id| id > 0)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        if unique.is_empty() {
            return Ok(0);
        }
        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut deleted = 0usize;
        let mut affected_emails: HashSet<String> = HashSet::new();
        for aid in &unique {
            if let Ok(Some(em)) = tx
                .query_row(
                    "SELECT email FROM accounts WHERE id = ?1",
                    params![aid],
                    |r| r.get::<_, String>(0),
                )
                .optional()
            {
                let key = em.trim().to_ascii_lowercase();
                if !key.is_empty() {
                    affected_emails.insert(key);
                }
            }
            // 同步清理 FTS5 索引行
            tx.execute(
                "DELETE FROM messages_fts WHERE rowid IN (SELECT id FROM messages WHERE account_id = ?1)",
                params![aid],
            )
            .map_err(|e| e.to_string())?;
            deleted += tx
                .execute("DELETE FROM accounts WHERE id = ?1", params![aid])
                .map_err(|e| e.to_string())?;
        }
        let mut orphan_emails: Vec<String> = Vec::new();
        for em in affected_emails {
            let still_exists: bool = tx
                .query_row(
                    "SELECT 1 FROM accounts WHERE LOWER(email) = ?1 LIMIT 1",
                    params![&em],
                    |_| Ok(true),
                )
                .optional()
                .map_err(|e| e.to_string())?
                .unwrap_or(false);
            if !still_exists {
                orphan_emails.push(em);
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        drop(conn);
        if !orphan_emails.is_empty() {
            let mut rec_map = self.load_account_recovery_emails();
            let mut changed = false;
            for em in orphan_emails {
                if rec_map.remove(&em).is_some() {
                    changed = true;
                }
            }
            if changed {
                let _ = self.save_account_recovery_emails(&rec_map);
            }
        }
        for aid in unique {
            let dir = eml_root.join(aid.to_string());
            if dir.is_dir() {
                let _ = fs::remove_dir_all(dir);
            }
        }
        Ok(deleted)
    }

    // ======================== Messages & FTS5 & Attachments ========================

    pub fn known_transport_ids(&self, account_id: i64) -> Result<HashSet<(String, String)>, String> {
        self.known_transport_ids_for_fetch(account_id, true)
    }

    /// 查询指定账号已落库的 `(folder_lower, transport_id)` 集合；
    /// 当 `headers_only == false`（关闭极速仅信头模式拉取完整邮件）时，不将此前仅拉取过信头（正文与 HTML 均为空）的记录视为已完成，从而允许自动补拉完整正文与附件。
    pub fn known_transport_ids_for_fetch(
        &self,
        account_id: i64,
        headers_only: bool,
    ) -> Result<HashSet<(String, String)>, String> {
        let conn = self.read_conn()?;
        let sql = if headers_only {
            "SELECT folder, transport_id FROM messages
             WHERE account_id = ?1 AND transport_id <> ''
             UNION
             SELECT folder, transport_id FROM deleted_message_tombstones
             WHERE account_id = ?1 AND transport_id <> ''"
        } else {
            "SELECT m.folder, m.transport_id FROM messages m
             JOIN message_bodies mb ON mb.message_id = m.id
             WHERE m.account_id = ?1 AND m.transport_id <> ''
               AND (
                   TRIM(COALESCE(mb.text_body, '')) <> ''
                   OR TRIM(COALESCE(mb.html_body, '')) <> ''
                   OR TRIM(COALESCE(mb.web_html_body, '')) <> ''
               )
             UNION
             SELECT folder, transport_id FROM deleted_message_tombstones
             WHERE account_id = ?1 AND transport_id <> ''"
        };
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![account_id], |r| {
                Ok((r.get::<_, String>(0)?.to_lowercase(), r.get::<_, String>(1)?))
            })
            .map_err(|e| e.to_string())?;
        let mut set = HashSet::new();
        for item in rows {
            set.insert(item.map_err(|e| e.to_string())?);
        }
        Ok(set)
    }

    pub fn get_folder_sync_state(&self, account_id: i64, folder: &str) -> Result<(u32, u32), String> {
        let conn = self.read_conn()?;
        let res: Option<(i64, i64)> = conn
            .query_row(
                "SELECT uidvalidity, max_uid FROM folder_sync_state WHERE account_id = ?1 AND folder = ?2",
                params![account_id, folder.to_lowercase()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(res.map(|(uv, mu)| (uv as u32, mu as u32)).unwrap_or((0, 0)))
    }

    /// 当远端 IMAP 文件夹重建导致 UIDVALIDITY 变更时，清理该目录旧周期残留的数字 UID 删除墓碑，防止误杀重建后同号新邮件
    pub fn clear_folder_uid_tombstones(
        &self,
        account_id: i64,
        raw_folder: &str,
        display_folder: &str,
    ) -> Result<(), String> {
        let conn = self.write_conn()?;
        conn.execute(
            "DELETE FROM deleted_message_tombstones
             WHERE account_id = ?1
               AND (LOWER(folder) = LOWER(?2) OR LOWER(folder) = LOWER(?3))
               AND transport_id GLOB '[0-9]*'",
            params![account_id, raw_folder, display_folder],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn save_folder_sync_state(
        &self,
        account_id: i64,
        folder: &str,
        uidvalidity: u32,
        max_uid: u32,
    ) -> Result<(), String> {
        let conn = self.write_conn()?;
        conn.execute(
            "INSERT INTO folder_sync_state(account_id, folder, uidvalidity, max_uid, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(account_id, folder) DO UPDATE SET
                 uidvalidity = excluded.uidvalidity,
                 max_uid = excluded.max_uid,
                 updated_at = excluded.updated_at",
            params![account_id, folder.to_lowercase(), uidvalidity as i64, max_uid as i64, now_iso()],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn save_messages(
        &self,
        account_id: i64,
        messages: &[ParsedMailMessage],
    ) -> Result<usize, String> {
        self.save_messages_returning_new(account_id, messages)
            .map(|v| v.len())
    }

    /// 保存邮件并返回本次真正新入库的邮件列表（供自动化规则与 Webhook 推送精准防重触发，跨目录迁移旧信绝不重复推送）
    pub fn save_messages_returning_new(
        &self,
        account_id: i64,
        messages: &[ParsedMailMessage],
    ) -> Result<Vec<ParsedMailMessage>, String> {
        if messages.is_empty() {
            return Ok(Vec::new());
        }
        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut newly_inserted = Vec::new();

        for msg in messages {
            let existing_any_folder: Option<i64> = tx
                .query_row(
                    "SELECT id FROM messages WHERE account_id = ?1 AND provider_message_id = ?2 LIMIT 1",
                    params![account_id, msg.provider_message_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            let existing_id: Option<i64> = tx
                .query_row(
                    "SELECT id FROM messages WHERE account_id = ?1 AND provider_message_id = ?2 AND folder = ?3",
                    params![account_id, msg.provider_message_id, msg.folder],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;

            let subject = truncate_chars(&msg.subject, 2000);
            let sender_name = truncate_chars(&msg.sender_name, 500);
            let recipients_json = serde_json::to_string(&msg.recipients).unwrap_or_else(|_| "[]".into());
            let matched_json =
                serde_json::to_string(&msg.matched_values).unwrap_or_else(|_| "[]".into());
            let action_links_json =
                serde_json::to_string(&msg.action_links).unwrap_or_else(|_| "[]".into());
            let text_body = truncate_chars(&msg.text_body, 500_000);
            let html_body = truncate_chars(&msg.html_body, 8 * 1024 * 1024);
            let web_html_body = truncate_chars(&msg.web_html_body, 8 * 1024 * 1024);
            let has_html = (!html_body.trim().is_empty() || !web_html_body.trim().is_empty()) as i32;
            let visible_attach_count = msg
                .attachments
                .iter()
                .filter(|a| a.disposition == "attachment" || a.content_id.is_empty())
                .count();
            let now = now_iso();

            tx.execute(
                "INSERT INTO messages (
                    account_id, provider_message_id, transport_id, folder,
                    subject, sender, sender_name, recipients_json, catch_all_recipient,
                    received_at, matched_values_json, action_links_json, has_html, attachment_count, eml_path, created_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                ON CONFLICT(account_id, provider_message_id, folder) DO UPDATE SET
                    transport_id = CASE WHEN excluded.transport_id <> '' THEN excluded.transport_id ELSE messages.transport_id END,
                    subject = CASE WHEN excluded.subject <> '' THEN excluded.subject ELSE messages.subject END,
                    sender = CASE WHEN excluded.sender <> '' THEN excluded.sender ELSE messages.sender END,
                    sender_name = CASE WHEN excluded.sender_name <> '' THEN excluded.sender_name ELSE messages.sender_name END,
                    recipients_json = CASE WHEN excluded.recipients_json <> '[]' THEN excluded.recipients_json ELSE messages.recipients_json END,
                    catch_all_recipient = CASE WHEN excluded.catch_all_recipient <> '' THEN excluded.catch_all_recipient ELSE messages.catch_all_recipient END,
                    received_at = COALESCE(excluded.received_at, messages.received_at),
                    matched_values_json = CASE WHEN excluded.matched_values_json <> '[]' THEN excluded.matched_values_json ELSE messages.matched_values_json END,
                    action_links_json = CASE WHEN excluded.action_links_json <> '[]' THEN excluded.action_links_json ELSE messages.action_links_json END,
                    has_html = CASE WHEN excluded.has_html = 1 THEN 1 ELSE messages.has_html END,
                    attachment_count = CASE WHEN excluded.attachment_count > 0 THEN excluded.attachment_count ELSE messages.attachment_count END,
                    eml_path = CASE WHEN excluded.eml_path <> '' THEN excluded.eml_path ELSE messages.eml_path END",
                params![
                    account_id,
                    msg.provider_message_id,
                    msg.transport_id,
                    msg.folder,
                    subject,
                    msg.sender,
                    sender_name,
                    recipients_json,
                    msg.catch_all_recipient,
                    msg.received_at,
                    matched_json,
                    action_links_json,
                    has_html,
                    visible_attach_count as i64,
                    msg.eml_path,
                    now,
                ],
            )
            .map_err(|e| format!("写入邮件摘要失败: {e}"))?;

            let (message_id, existing_note): (i64, String) = tx
                .query_row(
                    "SELECT id, COALESCE(note, '') FROM messages WHERE account_id = ?1 AND provider_message_id = ?2 AND folder = ?3",
                    params![account_id, msg.provider_message_id, msg.folder],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(|e| e.to_string())?;

            tx.execute(
                "INSERT INTO message_bodies(message_id, text_body, html_body, web_html_body)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(message_id) DO UPDATE SET
                     text_body = CASE WHEN excluded.text_body <> '' THEN excluded.text_body ELSE message_bodies.text_body END,
                     html_body = CASE WHEN excluded.html_body <> '' THEN excluded.html_body ELSE message_bodies.html_body END,
                     web_html_body = CASE WHEN excluded.web_html_body <> '' THEN excluded.web_html_body ELSE message_bodies.web_html_body END",
                params![message_id, text_body, html_body, web_html_body],
            )
            .map_err(|e| format!("写入邮件正文失败: {e}"))?;

            let effective_text_body: String = tx
                .query_row(
                    "SELECT COALESCE(text_body, '') FROM message_bodies WHERE message_id = ?1",
                    params![message_id],
                    |r| r.get(0),
                )
                .unwrap_or_else(|_| text_body.clone());

            // 更新 FTS5 全文检索索引（完整覆盖收件人、泛解析子号、提取码与邮件备注，绝不索引 Base64 图片）
            let recipients_text = format!(
                "{} {} {} {}",
                msg.recipients.join(" "),
                msg.catch_all_recipient,
                msg.matched_values.join(" "),
                existing_note
            );
            tx.execute("DELETE FROM messages_fts WHERE rowid = ?1", params![message_id])
                .map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO messages_fts(rowid, subject, sender, sender_name, recipients_text, text_body)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![message_id, subject, msg.sender, sender_name, recipients_text, effective_text_body],
            )
            .map_err(|e| e.to_string())?;

            if !msg.attachments.is_empty() {
                for (ordinal, att) in msg.attachments.iter().enumerate() {
                    tx.execute(
                        "INSERT INTO attachments (
                            message_id, ordinal, provider_attachment_id, filename, content_type,
                            size_bytes, content_id, disposition, content_blob, is_truncated, created_at
                        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                        ON CONFLICT(message_id, ordinal) DO UPDATE SET
                            provider_attachment_id = excluded.provider_attachment_id,
                            filename = excluded.filename,
                            content_type = excluded.content_type,
                            size_bytes = excluded.size_bytes,
                            content_id = excluded.content_id,
                            disposition = excluded.disposition,
                            content_blob = COALESCE(excluded.content_blob, attachments.content_blob),
                            is_truncated = excluded.is_truncated",
                        params![
                            message_id,
                            ordinal as i64,
                            att.provider_attachment_id,
                            att.filename,
                            att.content_type,
                            att.size as i64,
                            att.content_id,
                            att.disposition,
                            att.content,
                            att.is_truncated as i32,
                            now,
                        ],
                    )
                    .map_err(|e| format!("写入邮件附件失败: {e}"))?;
                }
                tx.execute(
                    "DELETE FROM attachments WHERE message_id = ?1 AND ordinal >= ?2",
                    params![message_id, msg.attachments.len() as i64],
                )
                .map_err(|e| e.to_string())?;
            }

            if existing_id.is_none() && existing_any_folder.is_none() {
                newly_inserted.push(msg.clone());
            }
        }

        tx.commit().map_err(|e| e.to_string())?;
        Ok(newly_inserted)
    }

    fn row_to_message_summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<MailMessageSummary> {
        let recipients_json: String = row.get(8)?;
        let matched_json: String = row.get(11)?;
        let action_links_json: String = row
            .get::<_, String>("action_links_json")
            .unwrap_or_default();
        let msg_note: String = row
            .get::<_, String>("msg_note")
            .unwrap_or_default();
        let sender: String = row.get(6)?;
        let sender_name: String = row.get(7)?;
        let sender_display = format_sender_display(&sender_name, &sender);
        let recipients: Vec<String> = serde_json::from_str(&recipients_json).unwrap_or_default();
        let matched_values: Vec<String> = serde_json::from_str(&matched_json).unwrap_or_default();
        let action_links: Vec<String> = serde_json::from_str(&action_links_json).unwrap_or_default();

        Ok(MailMessageSummary {
            message_id: row.get(0)?,
            account_id: row.get(1)?,
            account_email: row.get(2)?,
            provider_message_id: row.get(3)?,
            transport_id: row.get(4)?,
            folder: row.get(5)?,
            sender,
            sender_name,
            sender_display,
            recipients,
            catch_all_recipient: row.get(9)?,
            received_at: row.get(10)?,
            matched_values,
            action_links,
            has_html: row.get::<_, i32>(12)? != 0,
            attachment_count: row.get::<_, i64>(13)?.max(0) as usize,
            eml_path: row.get(14)?,
            created_at: row.get(15)?,
            subject: row.get(16)?,
            is_read: row.get::<_, i32>(17).unwrap_or(0) != 0,
            is_starred: row.get::<_, i32>(18).unwrap_or(0) != 0,
            note: msg_note,
        })
    }

    pub fn update_message_note(&self, message_id: i64, note: &str) -> Result<String, String> {
        if message_id <= 0 {
            return Err("无效的邮件 ID".to_string());
        }
        let cleaned = truncate_chars(note.trim(), 300);
        let conn = self.write_conn()?;
        conn.execute(
            "UPDATE messages SET note = ?1 WHERE id = ?2",
            params![&cleaned, message_id],
        )
        .map_err(|e| format!("更新邮件备注失败: {e}"))?;
        let _ = Self::refresh_fts_row_conn(&conn, message_id);
        Ok(cleaned)
    }

    pub fn apply_automation_note_if_empty(
        &self,
        account_id: i64,
        provider_message_id: &str,
        folder: &str,
        note: &str,
    ) {
        let cleaned = truncate_chars(note.trim(), 300);
        if cleaned.is_empty() || account_id <= 0 {
            return;
        }
        if let Ok(conn) = self.write_conn() {
            let changed = conn
                .execute(
                    "UPDATE messages SET note = ?1
                     WHERE account_id = ?2 AND provider_message_id = ?3 AND folder = ?4
                       AND COALESCE(note, '') = ''",
                    params![cleaned, account_id, provider_message_id, folder],
                )
                .unwrap_or(0);
            if changed > 0 {
                if let Ok(mid) = conn.query_row(
                    "SELECT id FROM messages WHERE account_id = ?1 AND provider_message_id = ?2 AND folder = ?3",
                    params![account_id, provider_message_id, folder],
                    |r| r.get::<_, i64>(0),
                ) {
                    let _ = Self::refresh_fts_row_conn(&conn, mid);
                }
            }
        }
    }

    /// 保存本地发件归档记录并按精确主键将其标记为已读（绝不误标该账号下其他未读收件）
    pub fn save_local_sent_message_and_mark_read(
        &self,
        account_id: i64,
        sent_msg: &ParsedMailMessage,
    ) -> Result<Option<i64>, String> {
        let _ = self.save_messages_returning_new(account_id, std::slice::from_ref(sent_msg))?;
        let conn = self.write_conn()?;
        let mid: Option<i64> = conn
            .query_row(
                "SELECT id FROM messages WHERE account_id = ?1 AND provider_message_id = ?2 AND folder = ?3",
                params![account_id, sent_msg.provider_message_id, sent_msg.folder],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some(id) = mid {
            let _ = conn.execute("UPDATE messages SET is_read = 1 WHERE id = ?1", params![id]);
        }
        Ok(mid)
    }

    pub fn set_message_read(&self, message_id: i64, is_read: bool) -> Result<(), String> {
        let conn = self.write_conn()?;
        conn.execute(
            "UPDATE messages SET is_read = ?1 WHERE id = ?2",
            params![is_read as i32, message_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// 根据当前数据库与同级 `plugins/` 目录推断 `official.icloud-hme-suite` 插件是否处于激活态
    pub fn is_icloud_hme_plugin_active_for_db(&self) -> bool {
        self.is_official_plugin_active_for_db("official.icloud-hme-suite")
    }

    /// 根据当前数据库与同级 `plugins/` 目录推断 `official.cloudflare-temp-mail` 插件是否处于激活态
    pub fn is_cf_temp_mail_plugin_active_for_db(&self) -> bool {
        self.is_official_plugin_active_for_db("official.cloudflare-temp-mail")
    }

    fn is_official_plugin_active_for_db(&self, plugin_id: &str) -> bool {
        let Ok(Some(st_val)) = self.get_setting::<serde_json::Value>("plugin_manager_state_v1")
        else {
            return false;
        };
        let Some(rec) = st_val.get("installed").and_then(|i| i.get(plugin_id)) else {
            return false;
        };
        let enabled = rec.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
        let source = rec.get("source").and_then(|v| v.as_str()).unwrap_or("");
        if !enabled || source != "official" {
            return false;
        }
        if let Some(root) = self.path.parent() {
            root.join("plugins")
                .join(plugin_id)
                .join("manifest.json")
                .is_file()
        } else {
            true
        }
    }

    fn is_cf_temp_mail_account_id(conn: &Connection, aid: i64) -> bool {
        let prov: Option<String> = conn
            .query_row(
                "SELECT LOWER(TRIM(COALESCE(oauth_provider, ''))) FROM accounts WHERE id = ?1",
                params![aid],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten();
        matches!(prov.as_deref(), Some("cf_temp_mail"))
    }

    fn excluded_virtual_providers_sql_list(
        include_hme: bool,
        include_cf: bool,
    ) -> Option<&'static str> {
        match (include_hme, include_cf) {
            (true, true) => None,
            (false, true) => Some("('icloud_hme')"),
            (true, false) => Some("('cf_temp_mail')"),
            (false, false) => Some("('icloud_hme', 'cf_temp_mail')"),
        }
    }

    pub fn mark_all_messages_read(&self, account_id: Option<i64>) -> Result<usize, String> {
        self.mark_all_messages_read_with_plugins(
            account_id,
            self.is_icloud_hme_plugin_active_for_db(),
            self.is_cf_temp_mail_plugin_active_for_db(),
        )
    }

    pub fn mark_all_messages_read_with_hme(
        &self,
        account_id: Option<i64>,
        include_hme: bool,
    ) -> Result<usize, String> {
        self.mark_all_messages_read_with_plugins(
            account_id,
            include_hme,
            self.is_cf_temp_mail_plugin_active_for_db(),
        )
    }

    pub fn mark_all_messages_read_with_plugins(
        &self,
        account_id: Option<i64>,
        include_hme: bool,
        include_cf: bool,
    ) -> Result<usize, String> {
        let mut conn = self.write_conn()?;
        if let Some(aid) = account_id {
            if !include_cf && Self::is_cf_temp_mail_account_id(&conn, aid) {
                return Ok(0);
            }
            if let Some(alias_email) = Self::resolve_icloud_hme_alias_email(&conn, aid) {
                if !include_hme {
                    return Ok(0);
                }
                let like_pat = Self::escape_sql_like_contains(&alias_email);
                let target_ids: Vec<i64> = {
                    let mut stmt = conn
                        .prepare(
                            "SELECT m.id, m.account_id, COALESCE(a.email, ''), COALESCE(m.catch_all_recipient, ''), COALESCE(m.recipients_json, '[]')
                             FROM messages m
                             LEFT JOIN accounts a ON a.id = m.account_id
                             WHERE COALESCE(m.is_read, 0) = 0
                               AND (
                                   m.account_id = ?1
                                   OR LOWER(COALESCE(m.catch_all_recipient, '')) = ?2
                                   OR m.recipients_json LIKE ?3 ESCAPE '\\' COLLATE NOCASE
                               )",
                        )
                        .map_err(|e| e.to_string())?;
                    let rows = stmt
                        .query_map(params![aid, &alias_email, &like_pat], |r| {
                            Ok((
                                r.get::<_, i64>(0)?,
                                r.get::<_, i64>(1)?,
                                r.get::<_, String>(2)?,
                                r.get::<_, String>(3)?,
                                r.get::<_, String>(4)?,
                            ))
                        })
                        .map_err(|e| e.to_string())?;
                    let mut matched = Vec::new();
                    for item in rows {
                        let (mid, msg_aid, acc_em, catch_all, rec_json) =
                            item.map_err(|e| e.to_string())?;
                        if Self::raw_fields_match_virtual_alias(
                            msg_aid,
                            &acc_em,
                            &catch_all,
                            &rec_json,
                            aid,
                            &alias_email,
                        ) {
                            matched.push(mid);
                        }
                    }
                    matched
                };
                if target_ids.is_empty() {
                    return Ok(0);
                }
                let tx = conn.transaction().map_err(|e| e.to_string())?;
                let mut updated = 0usize;
                for mid in target_ids {
                    updated += tx
                        .execute(
                            "UPDATE messages SET is_read = 1 WHERE id = ?1 AND COALESCE(is_read, 0) = 0",
                            params![mid],
                        )
                        .map_err(|e| e.to_string())?;
                }
                tx.commit().map_err(|e| e.to_string())?;
                return Ok(updated);
            }
            conn.execute(
                "UPDATE messages SET is_read = 1 WHERE account_id = ?1 AND is_read = 0",
                params![aid],
            )
            .map_err(|e| e.to_string())
        } else if let Some(excl) = Self::excluded_virtual_providers_sql_list(include_hme, include_cf)
        {
            let sql = format!(
                "UPDATE messages SET is_read = 1
                 WHERE is_read = 0
                   AND account_id NOT IN (
                       SELECT id FROM accounts WHERE LOWER(TRIM(COALESCE(oauth_provider, ''))) IN {excl}
                   )"
            );
            conn.execute(&sql, []).map_err(|e| e.to_string())
        } else {
            conn.execute("UPDATE messages SET is_read = 1 WHERE is_read = 0", [])
                .map_err(|e| e.to_string())
        }
    }

    pub fn set_message_starred(&self, message_id: i64, is_starred: bool) -> Result<(), String> {
        let conn = self.write_conn()?;
        conn.execute(
            "UPDATE messages SET is_starred = ?1 WHERE id = ?2",
            params![is_starred as i32, message_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn set_messages_read_batch(
        &self,
        message_ids: &[i64],
        is_read: bool,
    ) -> Result<usize, String> {
        if message_ids.is_empty() {
            return Ok(0);
        }
        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut updated = 0usize;
        for &mid in message_ids {
            if mid > 0 {
                updated += tx
                    .execute(
                        "UPDATE messages SET is_read = ?1 WHERE id = ?2",
                        params![is_read as i32, mid],
                    )
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(updated)
    }

    pub fn set_messages_starred_batch(
        &self,
        message_ids: &[i64],
        is_starred: bool,
    ) -> Result<usize, String> {
        if message_ids.is_empty() {
            return Ok(0);
        }
        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut updated = 0usize;
        for &mid in message_ids {
            if mid > 0 {
                updated += tx
                    .execute(
                        "UPDATE messages SET is_starred = ?1 WHERE id = ?2",
                        params![is_starred as i32, mid],
                    )
                    .map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(updated)
    }

    /// 收集待删除邮件的远端服务端同步定位元数据（供同步删除服务器原件使用）
    pub fn collect_remote_delete_targets(
        &self,
        message_ids: &[i64],
    ) -> Result<Vec<crate::domain::RemoteDeleteTarget>, String> {
        let unique: Vec<i64> = message_ids
            .iter()
            .copied()
            .filter(|&id| id > 0)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        if unique.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.read_conn()?;
        let mut out = Vec::new();
        let mut stmt = conn
            .prepare(
                "SELECT id, account_id, folder, transport_id FROM messages WHERE id = ?1",
            )
            .map_err(|e| e.to_string())?;
        for mid in unique {
            if let Some((id, account_id, folder, transport_id)) = stmt
                .query_row(params![mid], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                })
                .optional()
                .map_err(|e| e.to_string())?
            {
                let tid_trim = transport_id.trim();
                let fld_trim = folder.trim();
                if !tid_trim.is_empty()
                    && !tid_trim.starts_with("local-sent-")
                    && !fld_trim.eq_ignore_ascii_case("Sent (MailDesk)")
                {
                    out.push(crate::domain::RemoteDeleteTarget {
                        message_id: id,
                        account_id,
                        folder,
                        transport_id,
                    });
                }
            }
        }
        Ok(out)
    }

    /// 批量或单封删除本地邮件（`skip_tombstone = true` 时不记录防重拉墓碑并重置文件夹增量游标，以便下次刷新重新完整接收）
    pub fn delete_messages(&self, message_ids: &[i64]) -> Result<usize, String> {
        self.delete_messages_with_tombstone_mode(message_ids, false)
    }

    pub fn delete_messages_with_tombstone_mode(
        &self,
        message_ids: &[i64],
        skip_tombstone: bool,
    ) -> Result<usize, String> {
        let unique: Vec<i64> = message_ids
            .iter()
            .copied()
            .filter(|&id| id > 0)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        if unique.is_empty() {
            return Ok(0);
        }

        let mut eml_paths: Vec<String> = Vec::new();
        let mut deleted = 0usize;
        let now = now_iso();
        {
            let mut conn = self.write_conn()?;
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            for &mid in &unique {
                if let Ok(Some((aid, folder, tid, ep))) = tx
                    .query_row(
                        "SELECT account_id, folder, transport_id, eml_path FROM messages WHERE id = ?1",
                        params![mid],
                        |r| {
                            Ok((
                                r.get::<_, i64>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, String>(2)?,
                                r.get::<_, String>(3)?,
                            ))
                        },
                    )
                    .optional()
                {
                    let raw_utf7 = crate::protocols_mail::encode_imap_utf7(&folder);
                    if skip_tombstone {
                        if !tid.trim().is_empty() {
                            let _ = tx.execute(
                                "DELETE FROM deleted_message_tombstones
                                 WHERE account_id = ?1 AND (LOWER(folder) = LOWER(?2) OR LOWER(folder) = LOWER(?3)) AND transport_id = ?4",
                                params![aid, &folder, &raw_utf7, tid.trim()],
                            );
                        }
                        let _ = tx.execute(
                            "DELETE FROM folder_sync_state
                             WHERE account_id = ?1 AND (LOWER(folder) = LOWER(?2) OR LOWER(folder) = LOWER(?3))",
                            params![aid, &folder, &raw_utf7],
                        );
                    } else if !tid.trim().is_empty() {
                        let _ = tx.execute(
                            "INSERT OR REPLACE INTO deleted_message_tombstones(account_id, folder, transport_id, deleted_at)
                             VALUES (?1, ?2, ?3, ?4)",
                            params![aid, folder.to_lowercase(), tid.trim(), &now],
                        );
                    }
                    if !ep.trim().is_empty() {
                        eml_paths.push(ep);
                    }
                }
                tx.execute("DELETE FROM messages_fts WHERE rowid = ?1", params![mid])
                    .map_err(|e| e.to_string())?;
                deleted += tx
                    .execute("DELETE FROM messages WHERE id = ?1", params![mid])
                    .map_err(|e| e.to_string())?;
            }
            tx.commit().map_err(|e| e.to_string())?;
        }

        for ep in eml_paths {
            let p = Path::new(&ep);
            if p.is_file() {
                let _ = fs::remove_file(p);
            }
        }
        Ok(deleted)
    }

    /// 全局一键清空全部邮件缓存、正文、附件、增量同步游标与删除墓碑（100% 保留全部账号、分组、标签、代理与规则）
    pub fn clear_all_messages_global(&self, eml_root: Option<&Path>) -> Result<usize, String> {
        let deleted = {
            let mut conn = self.write_conn()?;
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            let cnt: usize = tx
                .query_row("SELECT COUNT(*) FROM messages", [], |r| r.get::<_, i64>(0))
                .map(|n| n.max(0) as usize)
                .unwrap_or(0);
            tx.execute_batch(
                "DELETE FROM messages_fts;
                 DELETE FROM attachments;
                 DELETE FROM message_bodies;
                 DELETE FROM messages;
                 DELETE FROM folder_sync_state;
                 DELETE FROM deleted_message_tombstones;",
            )
            .map_err(|e| format!("清空全库邮件数据失败: {e}"))?;
            tx.commit().map_err(|e| e.to_string())?;
            cnt
        };
        if let Some(root) = eml_root {
            if root.is_dir() {
                if let Ok(entries) = fs::read_dir(root) {
                    for ent in entries.flatten() {
                        let p = ent.path();
                        if p.is_dir() {
                            let _ = fs::remove_dir_all(&p);
                        } else if p.is_file() {
                            let _ = fs::remove_file(&p);
                        }
                    }
                }
            }
        }
        Ok(deleted)
    }

    /// 一键清空本地垃圾箱邮件（可限定单个邮箱或全局垃圾箱，兼容跨账号归集的 iCloud HME 与 Cloudflare 临时邮虚拟账号）
    pub fn clear_junk_messages(&self, account_id: Option<i64>) -> Result<usize, String> {
        self.clear_junk_messages_with_plugins(
            account_id,
            self.is_icloud_hme_plugin_active_for_db(),
            self.is_cf_temp_mail_plugin_active_for_db(),
        )
    }

    pub fn clear_junk_messages_with_hme(
        &self,
        account_id: Option<i64>,
        include_hme: bool,
    ) -> Result<usize, String> {
        self.clear_junk_messages_with_plugins(
            account_id,
            include_hme,
            self.is_cf_temp_mail_plugin_active_for_db(),
        )
    }

    pub fn clear_junk_messages_with_plugins(
        &self,
        account_id: Option<i64>,
        include_hme: bool,
        include_cf: bool,
    ) -> Result<usize, String> {
        let ids: Vec<i64> = {
            let conn = self.read_conn()?;
            let mut out = Vec::new();
            if let Some(aid) = account_id {
                if !include_cf && Self::is_cf_temp_mail_account_id(&conn, aid) {
                    return Ok(0);
                }
                if let Some(alias_email) = Self::resolve_icloud_hme_alias_email(&conn, aid) {
                    if !include_hme {
                        return Ok(0);
                    }
                    let like_pat = Self::escape_sql_like_contains(&alias_email);
                    let mut stmt = conn
                        .prepare(
                            "SELECT m.id, m.folder, m.account_id, COALESCE(a.email, ''), COALESCE(m.catch_all_recipient, ''), COALESCE(m.recipients_json, '[]')
                             FROM messages m
                             LEFT JOIN accounts a ON a.id = m.account_id
                             WHERE (
                                 m.account_id = ?1
                                 OR LOWER(COALESCE(m.catch_all_recipient, '')) = ?2
                                 OR m.recipients_json LIKE ?3 ESCAPE '\\' COLLATE NOCASE
                             )",
                        )
                        .map_err(|e| e.to_string())?;
                    let rows = stmt
                        .query_map(params![aid, &alias_email, &like_pat], |r| {
                            Ok((
                                r.get::<_, i64>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, i64>(2)?,
                                r.get::<_, String>(3)?,
                                r.get::<_, String>(4)?,
                                r.get::<_, String>(5)?,
                            ))
                        })
                        .map_err(|e| e.to_string())?;
                    for item in rows {
                        let (id, folder, msg_aid, acc_em, catch_all, rec_json) =
                            item.map_err(|e| e.to_string())?;
                        if crate::domain::classify_folder_kind(&folder) == "junk"
                            && Self::raw_fields_match_virtual_alias(
                                msg_aid,
                                &acc_em,
                                &catch_all,
                                &rec_json,
                                aid,
                                &alias_email,
                            )
                        {
                            out.push(id);
                        }
                    }
                } else {
                    let mut stmt = conn
                        .prepare("SELECT id, folder FROM messages WHERE account_id = ?1")
                        .map_err(|e| e.to_string())?;
                    let rows = stmt
                        .query_map(params![aid], |r| {
                            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                        })
                        .map_err(|e| e.to_string())?;
                    for item in rows {
                        let (id, folder) = item.map_err(|e| e.to_string())?;
                        if crate::domain::classify_folder_kind(&folder) == "junk" {
                            out.push(id);
                        }
                    }
                }
            } else {
                let sql = match Self::excluded_virtual_providers_sql_list(include_hme, include_cf) {
                    None => "SELECT id, folder FROM messages".to_string(),
                    Some(excl) => format!(
                        "SELECT m.id, m.folder
                         FROM messages m
                         JOIN accounts a ON a.id = m.account_id
                         WHERE LOWER(TRIM(COALESCE(a.oauth_provider, ''))) NOT IN {excl}"
                    ),
                };
                let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map([], |r| {
                        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                    })
                    .map_err(|e| e.to_string())?;
                for item in rows {
                    let (id, folder) = item.map_err(|e| e.to_string())?;
                    if crate::domain::classify_folder_kind(&folder) == "junk" {
                        out.push(id);
                    }
                }
            }
            out
        };
        self.delete_messages(&ids)
    }

    /// 清空指定账号的全部本地邮件缓存与 UID 增量同步游标（兼容跨账号归集的 iCloud HME 虚拟别名并为其真实归属账号写入防重拉墓碑）
    pub fn clear_account_messages(&self, account_id: i64) -> Result<usize, String> {
        if account_id <= 0 {
            return Ok(0);
        }
        let (ids, is_virtual_alias): (Vec<i64>, bool) = {
            let conn = self.read_conn()?;
            if let Some(alias_email) = Self::resolve_icloud_hme_alias_email(&conn, account_id) {
                let like_pat = Self::escape_sql_like_contains(&alias_email);
                let mut stmt = conn
                    .prepare(
                        "SELECT m.id, m.account_id, COALESCE(a.email, ''), COALESCE(m.catch_all_recipient, ''), COALESCE(m.recipients_json, '[]')
                         FROM messages m
                         LEFT JOIN accounts a ON a.id = m.account_id
                         WHERE (
                             m.account_id = ?1
                             OR LOWER(COALESCE(m.catch_all_recipient, '')) = ?2
                             OR m.recipients_json LIKE ?3 ESCAPE '\\' COLLATE NOCASE
                         )",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![account_id, &alias_email, &like_pat], |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, String>(4)?,
                        ))
                    })
                    .map_err(|e| e.to_string())?;
                let mut matched = Vec::new();
                for item in rows {
                    let (mid, msg_aid, acc_em, catch_all, rec_json) =
                        item.map_err(|e| e.to_string())?;
                    if Self::raw_fields_match_virtual_alias(
                        msg_aid,
                        &acc_em,
                        &catch_all,
                        &rec_json,
                        account_id,
                        &alias_email,
                    ) {
                        matched.push(mid);
                    }
                }
                (matched, true)
            } else {
                let mut stmt = conn
                    .prepare("SELECT id FROM messages WHERE account_id = ?1")
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![account_id], |r| r.get::<_, i64>(0))
                    .map_err(|e| e.to_string())?;
                (
                    rows.collect::<Result<Vec<_>, _>>()
                        .map_err(|e| e.to_string())?,
                    false,
                )
            }
        };
        // delete_messages 内部会为每封邮件真实的 m.account_id 记录防重拉墓碑并删除磁盘上的 .eml 文件
        let deleted = self.delete_messages(&ids)?;
        {
            let conn = self.write_conn()?;
            let _ = conn.execute(
                "DELETE FROM folder_sync_state WHERE account_id = ?1",
                params![account_id],
            );
            if !is_virtual_alias {
                let _ = conn.execute(
                    "DELETE FROM deleted_message_tombstones WHERE account_id = ?1",
                    params![account_id],
                );
            }
        }
        Ok(deleted)
    }

    /// 清理超过指定保留天数的过期本地邮件记录，并在删除前先查出 `eml_path` 同步清理磁盘 `.eml` 文件
    pub fn purge_expired_messages(&self, retention_days: u32) -> Result<usize, String> {
        if retention_days == 0 {
            return Ok(0);
        }
        let cutoff = Utc::now() - chrono::Duration::days(i64::from(retention_days));
        let cutoff_iso = cutoff.to_rfc3339();

        let expired_targets: Vec<(i64, String)> = {
            let conn = self.read_conn()?;
            let mut stmt = conn
                .prepare(
                    "SELECT id, COALESCE(received_at, ''), created_at, COALESCE(eml_path, '')
                     FROM messages",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            let mut out = Vec::new();
            for item in rows {
                let (mid, recv_raw, created_raw, eml_path) = item.map_err(|e| e.to_string())?;
                let ts_str = if !recv_raw.trim().is_empty() {
                    recv_raw.trim()
                } else {
                    created_raw.trim()
                };
                let is_expired = if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(ts_str) {
                    dt.with_timezone(&Utc) < cutoff
                } else if let Ok(dt) = chrono::DateTime::parse_from_rfc2822(ts_str) {
                    dt.with_timezone(&Utc) < cutoff
                } else if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(created_raw.trim()) {
                    dt.with_timezone(&Utc) < cutoff
                } else {
                    !created_raw.trim().is_empty() && created_raw.trim() < cutoff_iso.as_str()
                };
                if is_expired {
                    out.push((mid, eml_path));
                }
            }
            out
        };

        if expired_targets.is_empty() {
            return Ok(0);
        }

        let mut eml_paths = Vec::new();
        let mut deleted = 0usize;
        {
            let mut conn = self.write_conn()?;
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            for (mid, ep) in expired_targets {
                let _ = tx.execute("DELETE FROM messages_fts WHERE rowid = ?1", params![mid]);
                deleted += tx
                    .execute("DELETE FROM messages WHERE id = ?1", params![mid])
                    .map_err(|e| e.to_string())?;
                if !ep.trim().is_empty() {
                    eml_paths.push(ep);
                }
            }
            tx.commit().map_err(|e| e.to_string())?;
        }

        for ep in eml_paths {
            let p = Path::new(&ep);
            if p.is_file() {
                let _ = std::fs::remove_file(p);
            }
        }
        Ok(deleted)
    }

    fn escape_sql_like_contains(needle: &str) -> String {
        format!(
            "%{}%",
            needle
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        )
    }

    fn raw_fields_match_virtual_alias(
        msg_account_id: i64,
        msg_account_email: &str,
        catch_all_recipient: &str,
        recipients_json: &str,
        target_aid: i64,
        alias_email: &str,
    ) -> bool {
        if msg_account_id == target_aid
            || msg_account_email.trim().eq_ignore_ascii_case(alias_email)
        {
            return true;
        }
        let check_one = |raw: &str| -> bool {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return false;
            }
            if let Some((_, inside)) = trimmed.rsplit_once('<') {
                let clean = inside.trim_end_matches('>').trim();
                if clean.eq_ignore_ascii_case(alias_email) {
                    return true;
                }
            }
            trimmed
                .trim_matches(|c: char| c == '"' || c == '\'' || c == '<' || c == '>')
                .eq_ignore_ascii_case(alias_email)
        };
        if check_one(catch_all_recipient) {
            return true;
        }
        let recipients: Vec<String> = serde_json::from_str(recipients_json).unwrap_or_default();
        recipients.iter().any(|r| check_one(r))
    }

    fn resolve_icloud_hme_alias_email(conn: &Connection, aid: i64) -> Option<String> {
        let pair: Option<(String, String)> = conn
            .query_row(
                "SELECT LOWER(TRIM(email)), LOWER(TRIM(COALESCE(oauth_provider, '')))
                 FROM accounts WHERE id = ?1",
                params![aid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .ok()
            .flatten();
        match pair {
            Some((em, provider)) if provider == "icloud_hme" && em.contains('@') => Some(em),
            _ => None,
        }
    }

    fn summary_matches_virtual_alias(msg: &MailMessageSummary, aid: i64, alias_email: &str) -> bool {
        if msg.account_id == aid || msg.account_email.trim().eq_ignore_ascii_case(alias_email) {
            return true;
        }
        let check_one = |raw: &str| -> bool {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return false;
            }
            if let Some((_, inside)) = trimmed.rsplit_once('<') {
                let clean = inside.trim_end_matches('>').trim();
                if clean.eq_ignore_ascii_case(alias_email) {
                    return true;
                }
            }
            trimmed
                .trim_matches(|c: char| c == '"' || c == '\'' || c == '<' || c == '>')
                .eq_ignore_ascii_case(alias_email)
        };
        if check_one(&msg.catch_all_recipient) {
            return true;
        }
        msg.recipients.iter().any(|r| check_one(r))
    }

    pub fn list_messages(
        &self,
        account_id: Option<i64>,
        limit: usize,
    ) -> Result<Vec<MailMessageSummary>, String> {
        self.list_messages_with_plugins(account_id, limit, true, true)
    }

    pub fn list_messages_with_hme(
        &self,
        account_id: Option<i64>,
        limit: usize,
        include_hme: bool,
    ) -> Result<Vec<MailMessageSummary>, String> {
        self.list_messages_with_plugins(
            account_id,
            limit,
            include_hme,
            self.is_cf_temp_mail_plugin_active_for_db(),
        )
    }

    pub fn list_messages_with_plugins(
        &self,
        account_id: Option<i64>,
        limit: usize,
        include_hme: bool,
        include_cf: bool,
    ) -> Result<Vec<MailMessageSummary>, String> {
        let bounded = limit.clamp(1, 5000) as i64;
        let conn = self.read_conn()?;
        let sql_base = "SELECT m.id, m.account_id, a.email, m.provider_message_id, m.transport_id,
                               m.folder, m.sender, m.sender_name, m.recipients_json, m.catch_all_recipient,
                               m.received_at, m.matched_values_json, m.has_html, m.attachment_count,
                               m.eml_path, m.created_at, m.subject,
                               COALESCE(m.is_read, 0), COALESCE(m.is_starred, 0),
                               COALESCE(m.action_links_json, '[]') AS action_links_json, COALESCE(m.note, '') AS msg_note
                        FROM messages m
                        JOIN accounts a ON a.id = m.account_id";
        if let Some(aid) = account_id {
            if !include_cf && Self::is_cf_temp_mail_account_id(&conn, aid) {
                return Ok(Vec::new());
            }
            if let Some(alias_email) = Self::resolve_icloud_hme_alias_email(&conn, aid) {
                if !include_hme {
                    return Ok(Vec::new());
                }
                let like_pat = format!(
                    "%{}%",
                    alias_email
                        .replace('\\', "\\\\")
                        .replace('%', "\\%")
                        .replace('_', "\\_")
                );
                let sql = format!(
                    "{sql_base} WHERE (
                        m.account_id = ?1
                        OR LOWER(COALESCE(m.catch_all_recipient, '')) = ?2
                        OR m.recipients_json LIKE ?3 ESCAPE '\\' COLLATE NOCASE
                     )
                     ORDER BY COALESCE(m.received_at, m.created_at) DESC, m.id DESC LIMIT ?4"
                );
                let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(
                        params![aid, alias_email, like_pat, bounded.saturating_add(40)],
                        Self::row_to_message_summary,
                    )
                    .map_err(|e| e.to_string())?;
                let mut out = Vec::new();
                for r in rows {
                    let item = r.map_err(|e| e.to_string())?;
                    if Self::summary_matches_virtual_alias(&item, aid, &alias_email) {
                        out.push(item);
                        if out.len() >= bounded as usize {
                            break;
                        }
                    }
                }
                return Ok(out);
            }
            let sql = format!(
                "{sql_base} WHERE m.account_id = ?1
                 ORDER BY COALESCE(m.received_at, m.created_at) DESC, m.id DESC LIMIT ?2"
            );
            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![aid, bounded], Self::row_to_message_summary)
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
        } else {
            let where_clause =
                match Self::excluded_virtual_providers_sql_list(include_hme, include_cf) {
                    None => String::new(),
                    Some(excl) => {
                        format!(" WHERE LOWER(TRIM(COALESCE(a.oauth_provider, ''))) NOT IN {excl}")
                    }
                };
            let sql = format!(
                "{sql_base}{where_clause}
                 ORDER BY COALESCE(m.received_at, m.created_at) DESC, m.id DESC LIMIT ?1"
            );
            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![bounded], Self::row_to_message_summary)
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
        }
    }

    pub fn search_messages(
        &self,
        query: &str,
        account_id: Option<i64>,
        limit: usize,
    ) -> Result<Vec<MailMessageSummary>, String> {
        self.search_messages_with_plugins(query, account_id, limit, true, true)
    }

    pub fn search_messages_with_hme(
        &self,
        query: &str,
        account_id: Option<i64>,
        limit: usize,
        include_hme: bool,
    ) -> Result<Vec<MailMessageSummary>, String> {
        self.search_messages_with_plugins(
            query,
            account_id,
            limit,
            include_hme,
            self.is_cf_temp_mail_plugin_active_for_db(),
        )
    }

    pub fn search_messages_with_plugins(
        &self,
        query: &str,
        account_id: Option<i64>,
        limit: usize,
        include_hme: bool,
        include_cf: bool,
    ) -> Result<Vec<MailMessageSummary>, String> {
        let q = query.trim();
        if q.is_empty() {
            return self.list_messages_with_plugins(account_id, limit, include_hme, include_cf);
        }
        let bounded = limit.clamp(1, 5000) as i64;
        let conn = self.read_conn()?;
        if let Some(aid) = account_id {
            if !include_cf && Self::is_cf_temp_mail_account_id(&conn, aid) {
                return Ok(Vec::new());
            }
        }
        let has_non_ascii = !q.is_ascii();
        let virtual_alias = account_id.and_then(|aid| {
            Self::resolve_icloud_hme_alias_email(&conn, aid).map(|em| (aid, em))
        });
        if !include_hme && virtual_alias.is_some() {
            return Ok(Vec::new());
        }

        // 1. 优先命中 SQLite FTS5 全文倒排索引（针对英文品牌、域名、订单号、数字验证码毫秒级直出）
        if virtual_alias.is_none() {
            if let Some(fts_expr) = build_fts5_match_expr(q) {
                let fts_res: Result<Vec<MailMessageSummary>, rusqlite::Error> = (|| {
                    let mut sql = String::from(
                        "SELECT m.id, m.account_id, a.email, m.provider_message_id, m.transport_id,
                                m.folder, m.sender, m.sender_name, m.recipients_json, m.catch_all_recipient,
                                m.received_at, m.matched_values_json, m.has_html, m.attachment_count,
                                m.eml_path, m.created_at, m.subject,
                                COALESCE(m.is_read, 0), COALESCE(m.is_starred, 0),
                                COALESCE(m.action_links_json, '[]') AS action_links_json, COALESCE(m.note, '') AS msg_note
                         FROM messages_fts fts
                         JOIN messages m ON m.id = fts.rowid
                         JOIN accounts a ON a.id = m.account_id
                         WHERE messages_fts MATCH ?1",
                    );
                    if let Some(aid) = account_id {
                        sql.push_str(
                            " AND m.account_id = ?2 ORDER BY COALESCE(m.received_at, m.created_at) DESC, m.id DESC LIMIT ?3",
                        );
                        let mut stmt = conn.prepare(&sql)?;
                        let rows = stmt.query_map(params![fts_expr, aid, bounded], Self::row_to_message_summary)?;
                        rows.collect()
                    } else {
                        if let Some(excl) =
                            Self::excluded_virtual_providers_sql_list(include_hme, include_cf)
                        {
                            sql.push_str(&format!(
                                " AND LOWER(TRIM(COALESCE(a.oauth_provider, ''))) NOT IN {excl}"
                            ));
                        }
                        sql.push_str(
                            " ORDER BY COALESCE(m.received_at, m.created_at) DESC, m.id DESC LIMIT ?2",
                        );
                        let mut stmt = conn.prepare(&sql)?;
                        let rows = stmt.query_map(params![fts_expr, bounded], Self::row_to_message_summary)?;
                        rows.collect()
                    }
                })();

                if let Ok(hits) = fts_res {
                    // 纯英文/数字查询由 unicode61 FTS5 精确覆盖；含中文连续词句且 FTS 未命中时自动合并 LIKE 子串补全
                    if !hits.is_empty() && !has_non_ascii {
                        return Ok(hits);
                    }
                    if !hits.is_empty() && (hits.len() as i64) >= bounded {
                        return Ok(hits);
                    }
                    if !hits.is_empty() && has_non_ascii {
                        let mut merged = hits;
                        let seen: HashSet<i64> = merged.iter().map(|m| m.message_id).collect();
                        let rem = (bounded as usize).saturating_sub(merged.len());
                        if rem > 0 {
                            if let Ok(extra) = Self::search_messages_like_conn(
                                &conn,
                                q,
                                account_id,
                                rem as i64 + 20,
                                include_hme,
                                include_cf,
                            ) {
                                for item in extra {
                                    if !seen.contains(&item.message_id) {
                                        merged.push(item);
                                        if merged.len() >= bounded as usize {
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                        return Ok(merged);
                    }
                }
            }
        }

        // 2. 中文长句中间子串、特殊符号或虚拟别名跨账号归集回退参数化 LIKE
        Self::search_messages_like_conn(&conn, q, account_id, bounded, include_hme, include_cf)
    }

    fn search_messages_like_conn(
        conn: &Connection,
        q: &str,
        account_id: Option<i64>,
        bounded: i64,
        include_hme: bool,
        include_cf: bool,
    ) -> Result<Vec<MailMessageSummary>, String> {
        const LIKE_FALLBACK_RECENT_WINDOW: i64 = 100_000;
        let escaped_like = format!(
            "%{}%",
            q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
        );
        let select_body = "SELECT m.id, m.account_id, a.email, m.provider_message_id, m.transport_id,
                    m.folder, m.sender, m.sender_name, m.recipients_json, m.catch_all_recipient,
                    m.received_at, m.matched_values_json, m.has_html, m.attachment_count,
                    m.eml_path, m.created_at, m.subject,
                    COALESCE(m.is_read, 0), COALESCE(m.is_starred, 0),
                    COALESCE(m.action_links_json, '[]') AS action_links_json, COALESCE(m.note, '') AS msg_note
             FROM recent_msgs m
             JOIN accounts a ON a.id = m.account_id
             LEFT JOIN message_bodies mb ON mb.message_id = m.id
             WHERE (
                 m.subject LIKE ?1 ESCAPE '\\' COLLATE NOCASE
                 OR m.sender LIKE ?1 ESCAPE '\\' COLLATE NOCASE
                 OR m.sender_name LIKE ?1 ESCAPE '\\' COLLATE NOCASE
                 OR m.recipients_json LIKE ?1 ESCAPE '\\' COLLATE NOCASE
                 OR COALESCE(m.catch_all_recipient, '') LIKE ?1 ESCAPE '\\' COLLATE NOCASE
                 OR m.matched_values_json LIKE ?1 ESCAPE '\\' COLLATE NOCASE
                 OR COALESCE(m.note, '') LIKE ?1 ESCAPE '\\' COLLATE NOCASE
                 OR mb.text_body LIKE ?1 ESCAPE '\\' COLLATE NOCASE
             )";
        if let Some(aid) = account_id {
            // 检索特定账号时不设窗口截断上限，完整扫描该账号（或虚拟别名）全部历史邮件
            if let Some(alias_email) = Self::resolve_icloud_hme_alias_email(conn, aid) {
                let alias_like = format!(
                    "%{}%",
                    alias_email
                        .replace('\\', "\\\\")
                        .replace('%', "\\%")
                        .replace('_', "\\_")
                );
                let sql = format!(
                    "WITH recent_msgs AS (
                         SELECT * FROM messages
                         WHERE (
                             account_id = ?2
                             OR LOWER(COALESCE(catch_all_recipient, '')) = ?3
                             OR recipients_json LIKE ?4 ESCAPE '\\' COLLATE NOCASE
                         )
                     )
                     {select_body}
                     ORDER BY COALESCE(m.received_at, m.created_at) DESC, m.id DESC LIMIT ?5"
                );
                let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(
                        params![
                            escaped_like,
                            aid,
                            alias_email,
                            alias_like,
                            bounded.saturating_add(40)
                        ],
                        Self::row_to_message_summary,
                    )
                    .map_err(|e| e.to_string())?;
                let mut out = Vec::new();
                for r in rows {
                    let item = r.map_err(|e| e.to_string())?;
                    if Self::summary_matches_virtual_alias(&item, aid, &alias_email) {
                        out.push(item);
                        if out.len() >= bounded as usize {
                            break;
                        }
                    }
                }
                return Ok(out);
            }
            let sql = format!(
                "WITH recent_msgs AS (
                     SELECT * FROM messages
                     WHERE account_id = ?2
                 )
                 {select_body}
                 ORDER BY COALESCE(m.received_at, m.created_at) DESC, m.id DESC LIMIT ?3"
            );
            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![escaped_like, aid, bounded], Self::row_to_message_summary)
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
        } else {
            let excl_where = match Self::excluded_virtual_providers_sql_list(include_hme, include_cf)
            {
                None => String::new(),
                Some(excl) => format!(
                    " WHERE account_id NOT IN (SELECT id FROM accounts WHERE LOWER(TRIM(COALESCE(oauth_provider, ''))) IN {excl})"
                ),
            };
            let sql = format!(
                "WITH recent_msgs AS (
                     SELECT * FROM messages{excl_where}
                     ORDER BY COALESCE(received_at, created_at) DESC, id DESC
                     LIMIT {LIKE_FALLBACK_RECENT_WINDOW}
                 )
                 {select_body}
                 ORDER BY COALESCE(m.received_at, m.created_at) DESC, m.id DESC LIMIT ?2"
            );
            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![escaped_like, bounded], Self::row_to_message_summary)
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
        }
    }

    /// 跨全库 SQLite FTS5 毫秒级全文检索（返回带命中上下文摘要片段的命中结果，供 Ctrl+K 全局秒搜直达）
    pub fn search_messages_fulltext(
        &self,
        query: &str,
        account_id: Option<i64>,
        limit: usize,
    ) -> Result<Vec<FulltextSearchHit>, String> {
        self.search_messages_fulltext_with_plugins(query, account_id, limit, true, true)
    }

    pub fn search_messages_fulltext_with_hme(
        &self,
        query: &str,
        account_id: Option<i64>,
        limit: usize,
        include_hme: bool,
    ) -> Result<Vec<FulltextSearchHit>, String> {
        self.search_messages_fulltext_with_plugins(
            query,
            account_id,
            limit,
            include_hme,
            self.is_cf_temp_mail_plugin_active_for_db(),
        )
    }

    pub fn search_messages_fulltext_with_plugins(
        &self,
        query: &str,
        account_id: Option<i64>,
        limit: usize,
        include_hme: bool,
        include_cf: bool,
    ) -> Result<Vec<FulltextSearchHit>, String> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Vec::new());
        }
        let summaries = self.search_messages_with_plugins(
            q,
            account_id,
            limit.clamp(1, 100),
            include_hme,
            include_cf,
        )?;
        if summaries.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.read_conn()?;
        let mut body_stmt = conn
            .prepare("SELECT COALESCE(text_body, '') FROM message_bodies WHERE message_id = ?1")
            .map_err(|e| e.to_string())?;
        let mut out = Vec::with_capacity(summaries.len());
        for s in summaries {
            let body: String = body_stmt
                .query_row(params![s.message_id], |r| r.get(0))
                .unwrap_or_default();
            let snippet = build_centered_search_snippet(&body, &s.subject, q, 92);
            out.push(FulltextSearchHit {
                message_id: s.message_id,
                account_id: s.account_id,
                account_email: s.account_email,
                folder: s.folder,
                subject: s.subject,
                sender_display: s.sender_display,
                received_at: s.received_at,
                matched_values: s.matched_values,
                action_links: s.action_links,
                snippet,
            });
        }
        Ok(out)
    }

    pub fn get_message_detail(
        &self,
        message_id: i64,
        remote_images: &HashMap<String, (String, Vec<u8>)>,
    ) -> Result<Option<MailMessageDetail>, String> {
        let conn = self.read_conn()?;
        let summary: Option<MailMessageSummary> = conn
            .query_row(
                "SELECT m.id, m.account_id, a.email, m.provider_message_id, m.transport_id,
                        m.folder, m.sender, m.sender_name, m.recipients_json, m.catch_all_recipient,
                        m.received_at, m.matched_values_json, m.has_html, m.attachment_count,
                        m.eml_path, m.created_at, m.subject,
                        COALESCE(m.is_read, 0), COALESCE(m.is_starred, 0),
                        COALESCE(m.action_links_json, '[]') AS action_links_json, COALESCE(m.note, '') AS msg_note
                 FROM messages m JOIN accounts a ON a.id = m.account_id
                 WHERE m.id = ?1",
                params![message_id],
                Self::row_to_message_summary,
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(summary) = summary else {
            return Ok(None);
        };

        let (text_body, html_body, web_html_body): (String, String, String) = conn
            .query_row(
                "SELECT text_body, html_body, web_html_body FROM message_bodies WHERE message_id = ?1",
                params![message_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .unwrap_or_default();

        // 读取所有附件元数据，同时加载 inline CID 图片以按需拼装 HTML（数据库不再存 3 份图片副本）
        let mut att_stmt = conn
            .prepare(
                "SELECT id, message_id, filename, content_type, size_bytes, content_id,
                        disposition, provider_attachment_id, is_truncated,
                        CASE WHEN content_id <> '' THEN content_blob ELSE NULL END
                 FROM attachments WHERE message_id = ?1 ORDER BY ordinal ASC, id ASC",
            )
            .map_err(|e| e.to_string())?;
        let mut visible_attachments = Vec::new();
        let mut inline_images: HashMap<String, (String, Vec<u8>)> = HashMap::new();
        let att_rows = att_stmt
            .query_map(params![message_id], |r| {
                let cid: String = r.get(5)?;
                let ctype: String = r.get(3)?;
                let blob: Option<Vec<u8>> = r.get(9)?;
                Ok((
                    MailAttachment {
                        attachment_id: Some(r.get(0)?),
                        message_id: Some(r.get(1)?),
                        filename: r.get(2)?,
                        content_type: ctype.clone(),
                        size: r.get::<_, i64>(4)?.max(0) as usize,
                        content_id: cid.clone(),
                        disposition: r.get(6)?,
                        provider_attachment_id: r.get(7)?,
                        content: None,
                        is_truncated: r.get::<_, i32>(8)? != 0,
                    },
                    blob,
                ))
            })
            .map_err(|e| e.to_string())?;

        for item in att_rows {
            let (att, inline_blob) = item.map_err(|e| e.to_string())?;
            if !att.content_id.is_empty() {
                if let Some(bytes) = inline_blob {
                    inline_images.insert(
                        att.content_id.trim().trim_matches(&['<', '>'][..]).to_lowercase(),
                        (att.content_type.clone(), bytes),
                    );
                }
            }
            if att.disposition == "attachment" || att.content_id.is_empty() {
                visible_attachments.push(att);
            }
        }

        let source_html = if !web_html_body.trim().is_empty() {
            &web_html_body
        } else {
            &html_body
        };
        let remote_urls = if source_html.trim().is_empty() {
            Vec::new()
        } else {
            web_remote_image_urls(source_html)
        };
        let uses_html = !source_html.trim().is_empty();
        let sanitized_web_html = if uses_html {
            prepare_email_web_document_pre_repaired(source_html, &inline_images, remote_images)
        } else {
            String::new()
        };

        Ok(Some(MailMessageDetail {
            summary,
            text_body,
            sanitized_web_html,
            uses_html,
            remote_image_urls: remote_urls,
            attachments: visible_attachments,
        }))
    }

    pub fn get_attachment_blob(&self, attachment_id: i64) -> Result<Option<(String, Vec<u8>)>, String> {
        let conn = self.read_conn()?;
        conn.query_row(
            "SELECT filename, content_blob FROM attachments WHERE id = ?1",
            params![attachment_id],
            |r| {
                let name: String = r.get(0)?;
                let blob: Option<Vec<u8>> = r.get(1)?;
                Ok(blob.map(|b| (name, b)))
            },
        )
        .optional()
        .map_err(|e| e.to_string())
        .map(|opt| opt.flatten())
    }

    /// 批量读取指定邮件集合下所有本地已存储的可见附件（返回 `(message_id, account_email, filename, bytes)`）
    pub fn list_attachments_blobs_for_messages(
        &self,
        message_ids: &[i64],
    ) -> Result<Vec<(i64, String, String, Vec<u8>)>, String> {
        if message_ids.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.read_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT a.message_id, COALESCE(acc.email, 'mail'), a.filename, a.content_blob
                 FROM attachments a
                 JOIN messages m ON m.id = a.message_id
                 LEFT JOIN accounts acc ON acc.id = m.account_id
                 WHERE a.message_id = ?1
                   AND a.content_blob IS NOT NULL
                   AND (a.disposition = 'attachment' OR COALESCE(a.content_id, '') = '')
                 ORDER BY a.id ASC",
            )
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        let mut seen_msg_ids = HashSet::new();
        for &mid in message_ids {
            if !seen_msg_ids.insert(mid) {
                continue;
            }
            let rows = stmt
                .query_map(params![mid], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Vec<u8>>(3)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            for item in rows {
                let row = item.map_err(|e| e.to_string())?;
                if !row.3.is_empty() {
                    out.push(row);
                }
            }
        }
        Ok(out)
    }

    pub fn get_attachment_full(
        &self,
        attachment_id: i64,
    ) -> Result<Option<(String, String, usize, Vec<u8>)>, String> {
        let conn = self.read_conn()?;
        conn.query_row(
            "SELECT filename, content_type, size_bytes, content_blob FROM attachments WHERE id = ?1",
            params![attachment_id],
            |r| {
                let name: String = r.get(0)?;
                let ct: String = r.get(1)?;
                let sz: i64 = r.get(2)?;
                let blob: Option<Vec<u8>> = r.get(3)?;
                Ok(blob.map(|b| (name, ct, sz.max(0) as usize, b)))
            },
        )
        .optional()
        .map_err(|e| e.to_string())
        .map(|opt| opt.flatten())
    }

    pub fn iter_messages_for_filter(
        &self,
        account_id: Option<i64>,
        limit: usize,
    ) -> Result<Vec<(MailMessageSummary, String, String)>, String> {
        self.iter_messages_for_filter_with_plugins(
            account_id,
            limit,
            self.is_icloud_hme_plugin_active_for_db(),
            self.is_cf_temp_mail_plugin_active_for_db(),
        )
    }

    pub fn iter_messages_for_filter_with_hme(
        &self,
        account_id: Option<i64>,
        limit: usize,
        include_hme: bool,
    ) -> Result<Vec<(MailMessageSummary, String, String)>, String> {
        self.iter_messages_for_filter_with_plugins(
            account_id,
            limit,
            include_hme,
            self.is_cf_temp_mail_plugin_active_for_db(),
        )
    }

    pub fn iter_messages_for_filter_with_plugins(
        &self,
        account_id: Option<i64>,
        limit: usize,
        include_hme: bool,
        include_cf: bool,
    ) -> Result<Vec<(MailMessageSummary, String, String)>, String> {
        let bounded = limit.clamp(1, 10_000) as i64;
        let conn = self.read_conn()?;
        let base = "SELECT m.id, m.account_id, a.email, m.provider_message_id, m.transport_id,
                           m.folder, m.sender, m.sender_name, m.recipients_json, m.catch_all_recipient,
                           m.received_at, m.matched_values_json, m.has_html, m.attachment_count,
                           m.eml_path, m.created_at, m.subject,
                           COALESCE(m.is_read, 0), COALESCE(m.is_starred, 0),
                           COALESCE(mb.text_body, ''), COALESCE(mb.html_body, ''),
                           COALESCE(m.action_links_json, '[]') AS action_links_json, COALESCE(m.note, '') AS msg_note
                    FROM messages m
                    JOIN accounts a ON a.id = m.account_id
                    LEFT JOIN message_bodies mb ON mb.message_id = m.id";
        let mut out = Vec::new();
        if let Some(aid) = account_id {
            if !include_cf && Self::is_cf_temp_mail_account_id(&conn, aid) {
                return Ok(Vec::new());
            }
            if let Some(alias_email) = Self::resolve_icloud_hme_alias_email(&conn, aid) {
                if !include_hme {
                    return Ok(Vec::new());
                }
                let like_pat = Self::escape_sql_like_contains(&alias_email);
                let sql = format!(
                    "{base} WHERE (
                        m.account_id = ?1
                        OR LOWER(COALESCE(m.catch_all_recipient, '')) = ?2
                        OR m.recipients_json LIKE ?3 ESCAPE '\\' COLLATE NOCASE
                     )
                     ORDER BY COALESCE(m.received_at, m.created_at) DESC, m.id DESC LIMIT ?4"
                );
                let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(
                        params![aid, &alias_email, &like_pat, bounded.saturating_add(40)],
                        |r| {
                            Ok((
                                Self::row_to_message_summary(r)?,
                                r.get::<_, String>(19)?,
                                r.get::<_, String>(20)?,
                            ))
                        },
                    )
                    .map_err(|e| e.to_string())?;
                for r in rows {
                    let item = r.map_err(|e| e.to_string())?;
                    if Self::summary_matches_virtual_alias(&item.0, aid, &alias_email) {
                        out.push(item);
                        if out.len() >= bounded as usize {
                            break;
                        }
                    }
                }
                return Ok(out);
            }
            let sql = format!(
                "{base} WHERE m.account_id = ?1
                 ORDER BY COALESCE(m.received_at, m.created_at) DESC, m.id DESC LIMIT ?2"
            );
            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![aid, bounded], |r| {
                    Ok((Self::row_to_message_summary(r)?, r.get::<_, String>(19)?, r.get::<_, String>(20)?))
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                out.push(r.map_err(|e| e.to_string())?);
            }
        } else {
            let where_clause =
                match Self::excluded_virtual_providers_sql_list(include_hme, include_cf) {
                    None => String::new(),
                    Some(excl) => {
                        format!(" WHERE LOWER(TRIM(COALESCE(a.oauth_provider, ''))) NOT IN {excl}")
                    }
                };
            let sql = format!(
                "{base}{where_clause} ORDER BY COALESCE(m.received_at, m.created_at) DESC, m.id DESC LIMIT ?1"
            );
            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![bounded], |r| {
                    Ok((Self::row_to_message_summary(r)?, r.get::<_, String>(19)?, r.get::<_, String>(20)?))
                })
                .map_err(|e| e.to_string())?;
            for r in rows {
                out.push(r.map_err(|e| e.to_string())?);
            }
        }
        Ok(out)
    }

    // ======================== Proxies ========================

    pub fn list_proxies(&self) -> Result<Vec<ProxyConfig>, String> {
        let conn = self.read_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, proxy_type, host, port, username, password_ciphertext, enabled, is_default,
                        latency_ms, last_checked_at
                 FROM proxies ORDER BY is_default DESC, id ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                let pw_ct: String = r.get(6)?;
                let username: String = r.get(5)?;
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, u16>(4)?,
                    username,
                    pw_ct,
                    r.get::<_, i32>(7)? != 0,
                    r.get::<_, i32>(8)? != 0,
                    r.get::<_, Option<i64>>(9)?,
                    r.get::<_, Option<String>>(10)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for item in rows {
            let (
                id,
                name,
                ptype,
                host,
                port,
                username,
                pw_ct,
                enabled,
                is_default,
                latency_ms,
                last_checked_at,
            ) = item.map_err(|e| e.to_string())?;
            let password = self.cipher.decrypt_text(&pw_ct)?;
            out.push(ProxyConfig {
                proxy_id: Some(id),
                name,
                proxy_type: ProxyType::from_str_lossy(&ptype),
                host,
                port,
                has_auth: !username.is_empty(),
                username,
                password,
                enabled,
                is_default,
                latency_ms,
                last_checked_at,
            });
        }
        Ok(out)
    }

    pub fn get_proxy(&self, proxy_id: i64) -> Result<Option<ProxyConfig>, String> {
        let conn = self.read_conn()?;
        let row_opt = conn
            .query_row(
                "SELECT id, name, proxy_type, host, port, username, password_ciphertext, enabled, is_default,
                        latency_ms, last_checked_at
                 FROM proxies WHERE id = ?1",
                params![proxy_id],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, u16>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, i32>(7)? != 0,
                        r.get::<_, i32>(8)? != 0,
                        r.get::<_, Option<i64>>(9)?,
                        r.get::<_, Option<String>>(10)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((
            id,
            name,
            ptype,
            host,
            port,
            username,
            pw_ct,
            enabled,
            is_default,
            latency_ms,
            last_checked_at,
        )) = row_opt
        else {
            return Ok(None);
        };
        let password = self.cipher.decrypt_text(&pw_ct)?;
        Ok(Some(ProxyConfig {
            proxy_id: Some(id),
            name,
            proxy_type: ProxyType::from_str_lossy(&ptype),
            host,
            port,
            has_auth: !username.is_empty(),
            username,
            password,
            enabled,
            is_default,
            latency_ms,
            last_checked_at,
        }))
    }

    pub fn add_proxy(&self, proxy: &ProxyConfig) -> Result<i64, String> {
        let host = proxy.host.trim();
        if host.is_empty()
            || host.len() > 253
            || host.chars().any(|c| c.is_whitespace() || c == '/' || c == ':')
        {
            return Err("代理主机格式无效".to_string());
        }
        if proxy.port == 0 {
            return Err("代理端口必须在 1-65535 之间".to_string());
        }
        if proxy.username.is_empty() != proxy.password.is_empty() {
            return Err("代理用户名和密码必须同时提供".to_string());
        }
        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        if proxy.is_default {
            tx.execute("UPDATE proxies SET is_default = 0", [])
                .map_err(|e| e.to_string())?;
        }
        let pw_ct = self.cipher.encrypt_text(&proxy.password)?;
        tx.execute(
            "INSERT INTO proxies(name, proxy_type, host, port, username, password_ciphertext, enabled, is_default, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(proxy_type, host, port, username) DO UPDATE SET
                 name = CASE WHEN excluded.name <> '' THEN excluded.name ELSE proxies.name END,
                 password_ciphertext = excluded.password_ciphertext,
                 enabled = excluded.enabled,
                 is_default = CASE WHEN excluded.is_default = 1 THEN 1 ELSE proxies.is_default END",
            params![
                truncate_chars(proxy.name.trim(), 100),
                proxy.proxy_type.as_str(),
                host,
                proxy.port,
                proxy.username.trim(),
                pw_ct,
                proxy.enabled as i32,
                proxy.is_default as i32,
                now_iso(),
            ],
        )
        .map_err(|e| format!("保存代理失败: {e}"))?;
        let id: i64 = tx
            .query_row(
                "SELECT id FROM proxies WHERE proxy_type = ?1 AND host = ?2 AND port = ?3 AND username = ?4",
                params![proxy.proxy_type.as_str(), host, proxy.port, proxy.username.trim()],
                |r| r.get(0),
            )
            .map_err(|e| format!("查询保存后的代理主键失败: {e}"))?;
        tx.commit().map_err(|e| e.to_string())?;
        crate::net_proxy::clear_http_client_cache();
        crate::net_proxy::bump_proxy_cache_epoch();
        Ok(id)
    }

    /// 单写连接事务批量去重并写入/更新代理池节点，避免逐行开事务导致的大批量导入延迟
    pub fn add_proxies_batch(&self, proxies: &[ProxyConfig]) -> Result<usize, String> {
        if proxies.is_empty() {
            return Ok(0);
        }
        let mut dedup_order: Vec<(String, String, u16, String)> = Vec::with_capacity(proxies.len());
        let mut dedup_map: HashMap<(String, String, u16, String), &ProxyConfig> =
            HashMap::with_capacity(proxies.len());

        for proxy in proxies {
            let host = proxy.host.trim();
            if host.is_empty()
                || host.len() > 253
                || host.chars().any(|c| c.is_whitespace() || c == '/' || c == ':')
            {
                return Err("代理主机格式无效".to_string());
            }
            if proxy.port == 0 {
                return Err("代理端口必须在 1-65535 之间".to_string());
            }
            if proxy.username.is_empty() != proxy.password.is_empty() {
                return Err("代理用户名和密码必须同时提供".to_string());
            }
            let key = (
                proxy.proxy_type.as_str().to_string(),
                host.to_ascii_lowercase(),
                proxy.port,
                proxy.username.trim().to_string(),
            );
            if !dedup_map.contains_key(&key) {
                dedup_order.push(key.clone());
            }
            dedup_map.insert(key, proxy);
        }

        let last_default_idx = dedup_order
            .iter()
            .rposition(|k| dedup_map.get(k).map(|p| p.is_default).unwrap_or(false));
        let now = now_iso();

        let mut prepared_rows = Vec::with_capacity(dedup_order.len());
        for (idx, key) in dedup_order.iter().enumerate() {
            let proxy = dedup_map[key];
            let pw_ct = self.cipher.encrypt_text(&proxy.password)?;
            let is_def = last_default_idx == Some(idx);
            prepared_rows.push((
                truncate_chars(proxy.name.trim(), 100),
                proxy.proxy_type.as_str(),
                proxy.host.trim().to_string(),
                proxy.port,
                proxy.username.trim().to_string(),
                pw_ct,
                proxy.enabled as i32,
                is_def as i32,
            ));
        }

        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        if last_default_idx.is_some() {
            tx.execute("UPDATE proxies SET is_default = 0", [])
                .map_err(|e| e.to_string())?;
        }
        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO proxies(name, proxy_type, host, port, username, password_ciphertext, enabled, is_default, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                     ON CONFLICT(proxy_type, host, port, username) DO UPDATE SET
                         name = CASE WHEN excluded.name <> '' THEN excluded.name ELSE proxies.name END,
                         password_ciphertext = excluded.password_ciphertext,
                         enabled = excluded.enabled,
                         is_default = CASE WHEN excluded.is_default = 1 THEN 1 ELSE proxies.is_default END",
                )
                .map_err(|e| format!("准备批量写入代理语句失败: {e}"))?;
            for (name, ptype, host, port, username, pw_ct, enabled, is_def) in &prepared_rows {
                stmt.execute(params![
                    name, ptype, host, port, username, pw_ct, enabled, is_def, &now
                ])
                .map_err(|e| format!("批量保存代理失败: {e}"))?;
            }
        }
        let saved_count = prepared_rows.len();
        tx.commit().map_err(|e| e.to_string())?;
        crate::net_proxy::clear_http_client_cache();
        crate::net_proxy::bump_proxy_cache_epoch();
        Ok(saved_count)
    }

    pub fn set_proxy_enabled(&self, proxy_id: i64, enabled: bool) -> Result<(), String> {
        let conn = self.write_conn()?;
        conn.execute(
            "UPDATE proxies SET enabled = ?1 WHERE id = ?2",
            params![enabled as i32, proxy_id],
        )
        .map_err(|e| e.to_string())?;
        crate::net_proxy::clear_http_client_cache();
        crate::net_proxy::bump_proxy_cache_epoch();
        Ok(())
    }

    pub fn update_proxy_latency(&self, proxy_id: i64, latency_ms: Option<i64>) -> Result<(), String> {
        let conn = self.write_conn()?;
        conn.execute(
            "UPDATE proxies SET latency_ms = ?1, last_checked_at = ?2 WHERE id = ?3",
            params![latency_ms, now_iso(), proxy_id],
        )
        .map_err(|e| e.to_string())?;
        crate::net_proxy::bump_proxy_cache_epoch();
        Ok(())
    }

    pub fn disable_dead_proxies(&self) -> Result<usize, String> {
        let conn = self.write_conn()?;
        let affected = conn
            .execute(
                "UPDATE proxies SET enabled = 0 WHERE enabled = 1 AND last_checked_at IS NOT NULL AND latency_ms IS NULL",
                [],
            )
            .map_err(|e| e.to_string())?;
        if affected > 0 {
            crate::net_proxy::clear_http_client_cache();
            crate::net_proxy::bump_proxy_cache_epoch();
        }
        Ok(affected)
    }

    pub fn set_default_proxy(&self, proxy_id: i64) -> Result<(), String> {
        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute("UPDATE proxies SET is_default = 0", [])
            .map_err(|e| e.to_string())?;
        tx.execute(
            "UPDATE proxies SET is_default = 1 WHERE id = ?1",
            params![proxy_id],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        crate::net_proxy::bump_proxy_cache_epoch();
        Ok(())
    }

    pub fn delete_proxy(&self, proxy_id: i64) -> Result<(), String> {
        let conn = self.write_conn()?;
        conn.execute("DELETE FROM proxies WHERE id = ?1", params![proxy_id])
            .map_err(|e| e.to_string())?;
        crate::net_proxy::clear_http_client_cache();
        crate::net_proxy::bump_proxy_cache_epoch();
        Ok(())
    }

    /// 清理未绑定固定邮箱账号的动态池代理（用于动态代理 API 自动换池时保留用户固定绑定的专线代理）
    pub fn clear_unbound_pool_proxies(&self) -> Result<usize, String> {
        let conn = self.write_conn()?;
        let removed = conn
            .execute(
                "DELETE FROM proxies WHERE id NOT IN (SELECT DISTINCT proxy_id FROM accounts WHERE proxy_id IS NOT NULL)",
                [],
            )
            .map_err(|e| e.to_string())?;
        crate::net_proxy::clear_http_client_cache();
        crate::net_proxy::bump_proxy_cache_epoch();
        Ok(removed)
    }

    // ======================== Webhooks, Rules & Schedules ========================

    pub fn list_webhooks(&self) -> Result<Vec<WebhookConfig>, String> {
        let conn = self.read_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, COALESCE(platform, 'custom'), url, COALESCE(chat_id, ''),
                        secret_ciphertext, COALESCE(push_all_codes, 1), enabled
                 FROM webhooks ORDER BY id ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, i32>(6)? != 0,
                    r.get::<_, i32>(7)? != 0,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for item in rows {
            let (id, name, platform, url, chat_id, sec_ct, push_all_codes, enabled) =
                item.map_err(|e| e.to_string())?;
            let secret = self.cipher.decrypt_text(&sec_ct)?;
            out.push(WebhookConfig {
                webhook_id: Some(id),
                name,
                platform: if platform.trim().is_empty() {
                    "custom".to_string()
                } else {
                    platform
                },
                url,
                chat_id,
                has_secret: !secret.is_empty(),
                secret,
                push_all_codes,
                enabled,
            });
        }
        Ok(out)
    }

    pub fn upsert_webhook(&self, wh: &WebhookConfig) -> Result<i64, String> {
        let name = wh.name.trim();
        if name.is_empty() {
            return Err("推送通道名称不能为空".to_string());
        }
        let platform = {
            let p = wh.platform.trim().to_ascii_lowercase();
            if p.is_empty() {
                "custom".to_string()
            } else {
                p
            }
        };
        let raw_secret = wh.secret.trim();
        let clear_secret = raw_secret == "__CLEAR__";
        let sec_ct = if clear_secret || raw_secret.is_empty() {
            String::new()
        } else {
            self.cipher.encrypt_text(raw_secret)?
        };
        let conn = self.write_conn()?;
        if let Some(id) = wh.webhook_id.filter(|&v| v > 0) {
            let affected = conn
                .execute(
                    "UPDATE webhooks SET
                         name = ?1,
                         platform = ?2,
                         url = ?3,
                         chat_id = ?4,
                         secret_ciphertext = CASE
                             WHEN ?9 = 1 THEN ''
                             WHEN ?5 <> '' THEN ?5
                             ELSE secret_ciphertext
                         END,
                         push_all_codes = ?6,
                         enabled = ?7
                     WHERE id = ?8",
                    params![
                        name,
                        platform,
                        wh.url.trim(),
                        wh.chat_id.trim(),
                        sec_ct,
                        wh.push_all_codes as i32,
                        wh.enabled as i32,
                        id,
                        clear_secret as i32,
                    ],
                )
                .map_err(|e| format!("更新推送通道失败: {e}"))?;
            if affected > 0 {
                return Ok(id);
            }
        }
        conn.execute(
            "INSERT INTO webhooks(name, platform, url, chat_id, secret_ciphertext, push_all_codes, enabled, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(name) DO UPDATE SET
                 platform = excluded.platform,
                 url = excluded.url,
                 chat_id = excluded.chat_id,
                 secret_ciphertext = CASE
                     WHEN ?9 = 1 THEN ''
                     WHEN excluded.secret_ciphertext <> '' THEN excluded.secret_ciphertext
                     ELSE webhooks.secret_ciphertext
                 END,
                 push_all_codes = excluded.push_all_codes,
                 enabled = excluded.enabled",
            params![
                name,
                platform,
                wh.url.trim(),
                wh.chat_id.trim(),
                sec_ct,
                wh.push_all_codes as i32,
                wh.enabled as i32,
                now_iso(),
                clear_secret as i32,
            ],
        )
        .map_err(|e| format!("保存推送通道失败: {e}"))?;
        let id: i64 = conn
            .query_row("SELECT id FROM webhooks WHERE name = ?1", params![name], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn delete_webhook(&self, webhook_id: i64) -> Result<(), String> {
        let conn = self.write_conn()?;
        conn.execute("DELETE FROM webhooks WHERE id = ?1", params![webhook_id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_automation_rules(&self) -> Result<Vec<AutomationRule>, String> {
        let conn = self.read_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, name, pattern, action, target_folder, webhook_id, forward_to, enabled,
                        COALESCE(sender_filter, ''), COALESCE(subject_filter, ''),
                        COALESCE(extract_before, ''), COALESCE(extract_after, ''),
                        COALESCE(auto_visit_links, 0), COALESCE(set_message_note, '')
                 FROM automation_rules ORDER BY id ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                let act: String = r.get(3)?;
                Ok(AutomationRule {
                    rule_id: Some(r.get(0)?),
                    name: r.get(1)?,
                    pattern: r.get(2)?,
                    sender_filter: r.get(8)?,
                    subject_filter: r.get(9)?,
                    extract_before: r.get(10)?,
                    extract_after: r.get(11)?,
                    auto_visit_links: r.get::<_, i32>(12)? != 0,
                    set_message_note: r.get(13)?,
                    action: PostAction::from_str_lossy(&act),
                    target_folder: r.get(4)?,
                    webhook_id: r.get(5)?,
                    forward_to: r.get(6)?,
                    enabled: r.get::<_, i32>(7)? != 0,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn upsert_automation_rule(&self, rule: &AutomationRule) -> Result<i64, String> {
        let name = rule.name.trim();
        let raw_pattern = rule.pattern.trim();
        let has_struct_filter = !rule.sender_filter.trim().is_empty()
            || !rule.subject_filter.trim().is_empty()
            || !rule.extract_before.trim().is_empty()
            || !rule.extract_after.trim().is_empty()
            || rule.auto_visit_links
            || !rule.set_message_note.trim().is_empty();
        if name.is_empty()
            || (raw_pattern.is_empty() && !has_struct_filter)
            || raw_pattern.chars().count() > 500
        {
            return Err("自动化规则名称不能为空，且至少配置一项匹配正则、发件人/主题条件或前后截取词".to_string());
        }
        let pattern = if raw_pattern.is_empty() {
            ".*"
        } else {
            raw_pattern
        };
        if rule.action == PostAction::Move && rule.target_folder.trim().is_empty() {
            return Err("移动邮件动作必须填写目标文件夹".to_string());
        }
        let conn = self.write_conn()?;
        conn.execute(
            "INSERT INTO automation_rules(
                 name, pattern, sender_filter, subject_filter, extract_before, extract_after,
                 auto_visit_links, set_message_note, action, target_folder, webhook_id, forward_to, enabled, created_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(name) DO UPDATE SET
                 pattern = excluded.pattern,
                 sender_filter = excluded.sender_filter,
                 subject_filter = excluded.subject_filter,
                 extract_before = excluded.extract_before,
                 extract_after = excluded.extract_after,
                 auto_visit_links = excluded.auto_visit_links,
                 set_message_note = excluded.set_message_note,
                 action = excluded.action,
                 target_folder = excluded.target_folder,
                 webhook_id = excluded.webhook_id,
                 forward_to = excluded.forward_to,
                 enabled = excluded.enabled",
            params![
                name,
                pattern,
                rule.sender_filter.trim(),
                rule.subject_filter.trim(),
                rule.extract_before.trim(),
                rule.extract_after.trim(),
                rule.auto_visit_links as i32,
                truncate_chars(rule.set_message_note.trim(), 300),
                rule.action.as_str(),
                rule.target_folder.trim(),
                rule.webhook_id,
                rule.forward_to.trim(),
                rule.enabled as i32,
                now_iso(),
            ],
        )
        .map_err(|e| format!("保存自动化规则失败: {e}"))?;
        let id: i64 = conn
            .query_row("SELECT id FROM automation_rules WHERE name = ?1", params![name], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn delete_automation_rule(&self, rule_id: i64) -> Result<(), String> {
        let conn = self.write_conn()?;
        conn.execute("DELETE FROM automation_rules WHERE id = ?1", params![rule_id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn upsert_schedule(
        &self,
        group_id: Option<i64>,
        interval_minutes: u32,
        enabled: bool,
    ) -> Result<(), String> {
        let interval = interval_minutes.clamp(1, 10080);
        let now = Utc::now();
        let next = (now + chrono::Duration::minutes(interval as i64)).to_rfc3339();
        let conn = self.write_conn()?;
        conn.execute(
            "DELETE FROM schedules WHERE COALESCE(group_id, -1) = COALESCE(?1, -1)",
            params![group_id],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "INSERT INTO schedules(group_id, interval_minutes, enabled, last_run_at, next_run_at, created_at)
             VALUES (?1, ?2, ?3, NULL, ?4, ?5)",
            params![group_id, interval, enabled as i32, next, now.to_rfc3339()],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_schedules(&self) -> Result<Vec<ScheduleConfig>, String> {
        let conn = self.read_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, group_id, interval_minutes, enabled, last_run_at, next_run_at
                 FROM schedules ORDER BY id ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ScheduleConfig {
                    schedule_id: Some(r.get(0)?),
                    group_id: r.get(1)?,
                    interval_minutes: r.get(2)?,
                    enabled: r.get::<_, i32>(3)? != 0,
                    last_run_at: r.get(4)?,
                    next_run_at: r.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn due_schedules(&self) -> Result<Vec<ScheduleConfig>, String> {
        let now = now_iso();
        let conn = self.read_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, group_id, interval_minutes, enabled, last_run_at, next_run_at
                 FROM schedules WHERE enabled = 1 AND (next_run_at IS NULL OR next_run_at <= ?1)",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![now], |r| {
                Ok(ScheduleConfig {
                    schedule_id: Some(r.get(0)?),
                    group_id: r.get(1)?,
                    interval_minutes: r.get(2)?,
                    enabled: r.get::<_, i32>(3)? != 0,
                    last_run_at: r.get(4)?,
                    next_run_at: r.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn mark_schedule_ran(&self, schedule_id: i64, interval_minutes: u32) -> Result<(), String> {
        let now = Utc::now();
        let next = (now + chrono::Duration::minutes(interval_minutes.max(1) as i64)).to_rfc3339();
        let conn = self.write_conn()?;
        conn.execute(
            "UPDATE schedules SET last_run_at = ?1, next_run_at = ?2 WHERE id = ?3",
            params![now.to_rfc3339(), next, schedule_id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    // ======================== Audit & Dashboard ========================

    pub fn record_audit(
        &self,
        action: &str,
        outcome: &str,
        detail: &str,
        account_id: Option<i64>,
    ) {
        if let Ok(conn) = self.write_conn() {
            let clean = truncate_chars(&redact_text(detail), 1000);
            if conn
                .execute(
                    "INSERT INTO audit_events(occurred_at, action, account_id, outcome, detail_redacted)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params_from_iter([
                        rusqlite::types::Value::Text(now_iso()),
                        rusqlite::types::Value::Text(action.to_string()),
                        account_id
                            .map(rusqlite::types::Value::Integer)
                            .unwrap_or(rusqlite::types::Value::Null),
                        rusqlite::types::Value::Text(outcome.to_string()),
                        rusqlite::types::Value::Text(clean),
                    ]),
                )
                .is_ok()
            {
                let seq = self.audit_write_counter.fetch_add(1, Ordering::Relaxed) + 1;
                if seq % 256 == 0 {
                    let _ = conn.execute(
                        "DELETE FROM audit_events
                         WHERE id <= COALESCE(
                             (SELECT id FROM audit_events ORDER BY id DESC LIMIT 1 OFFSET 20000),
                             0
                         )",
                        [],
                    );
                }
            }
        }
    }

    pub fn list_audit_events(&self, limit: usize) -> Result<Vec<AuditEvent>, String> {
        let conn = self.read_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, occurred_at, action, account_id, outcome, detail_redacted
                 FROM audit_events ORDER BY id DESC LIMIT ?1",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![limit.clamp(1, 5000) as i64], |r| {
                Ok(AuditEvent {
                    event_id: r.get(0)?,
                    occurred_at: r.get(1)?,
                    action: r.get(2)?,
                    account_id: r.get(3)?,
                    outcome: r.get(4)?,
                    detail_redacted: r.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    pub fn dashboard_overview(&self) -> Result<DashboardOverview, String> {
        self.dashboard_overview_with_plugins(true, true)
    }

    pub fn dashboard_overview_with_hme(&self, include_hme: bool) -> Result<DashboardOverview, String> {
        self.dashboard_overview_with_plugins(
            include_hme,
            self.is_cf_temp_mail_plugin_active_for_db(),
        )
    }

    pub fn dashboard_overview_with_plugins(
        &self,
        include_hme: bool,
        include_cf: bool,
    ) -> Result<DashboardOverview, String> {
        let conn = self.read_conn()?;
        let mut status_counts: HashMap<String, usize> = HashMap::new();
        let mut total_accounts = 0usize;
        let mut healthy_accounts = 0usize;
        let mut abnormal_accounts = 0usize;
        let excl_providers = Self::excluded_virtual_providers_sql_list(include_hme, include_cf);

        {
            let acc_sql = match excl_providers {
                None => "SELECT status, COUNT(*) FROM accounts GROUP BY status".to_string(),
                Some(excl) => format!(
                    "SELECT status, COUNT(*) FROM accounts WHERE LOWER(TRIM(COALESCE(oauth_provider, ''))) NOT IN {excl} GROUP BY status"
                ),
            };
            let mut stmt = conn.prepare(&acc_sql).map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                .map_err(|e| e.to_string())?;
            for item in rows {
                let (st_str, cnt) = item.map_err(|e| e.to_string())?;
                let count = cnt.max(0) as usize;
                let st = AccountStatus::from_str_lossy(&st_str);
                total_accounts += count;
                if st == AccountStatus::Success {
                    healthy_accounts += count;
                } else if st.is_abnormal() {
                    abnormal_accounts += count;
                }
                *status_counts.entry(st.as_str().to_string()).or_insert(0) += count;
            }
        }

        let virtual_msg_filter = excl_providers.map(|excl| {
            format!(
                "account_id NOT IN (SELECT id FROM accounts WHERE LOWER(TRIM(COALESCE(oauth_provider, ''))) IN {excl})"
            )
        });

        let mut total_messages = 0usize;
        let mut unread_messages = 0usize;
        let mut starred_messages = 0usize;
        let mut special_folder_messages = 0usize;
        let mut sent_messages = 0usize;
        {
            let msg_agg_sql = match virtual_msg_filter {
                None => "SELECT folder,
                        COUNT(*),
                        COALESCE(SUM(CASE WHEN COALESCE(is_read, 0) = 0 THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN COALESCE(is_starred, 0) = 1 THEN 1 ELSE 0 END), 0)
                 FROM messages
                 GROUP BY folder"
                    .to_string(),
                Some(ref flt) => format!(
                    "SELECT folder,
                            COUNT(*),
                            COALESCE(SUM(CASE WHEN COALESCE(is_read, 0) = 0 THEN 1 ELSE 0 END), 0),
                            COALESCE(SUM(CASE WHEN COALESCE(is_starred, 0) = 1 THEN 1 ELSE 0 END), 0)
                     FROM messages
                     WHERE {flt}
                     GROUP BY folder"
                ),
            };
            let mut f_stmt = conn.prepare(&msg_agg_sql).map_err(|e| e.to_string())?;
            let f_rows = f_stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            for item in f_rows {
                let (fname, cnt, unread_cnt, starred_cnt) = item.map_err(|e| e.to_string())?;
                let c = cnt.max(0) as usize;
                total_messages += c;
                unread_messages += unread_cnt.max(0) as usize;
                starred_messages += starred_cnt.max(0) as usize;
                match crate::domain::classify_folder_kind(&fname) {
                    "junk" => special_folder_messages += c,
                    "sent" => sent_messages += c,
                    _ => {}
                }
            }
        }

        let (outbound_sent_ok, outbound_sent_failed): (usize, usize) = conn
            .query_row(
                "SELECT COALESCE(SUM(CASE WHEN outcome IN ('success', 'partial_success') THEN 1 ELSE 0 END), 0),
                        COALESCE(SUM(CASE WHEN outcome NOT IN ('success', 'partial_success') THEN 1 ELSE 0 END), 0)
                 FROM audit_events
                 WHERE action = 'send'",
                [],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?.max(0) as usize,
                        r.get::<_, i64>(1)?.max(0) as usize,
                    ))
                },
            )
            .unwrap_or((0, 0));

        let enabled_proxies: usize = conn
            .query_row(
                "SELECT COUNT(*) FROM proxies WHERE enabled = 1",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n.max(0) as usize)
            .unwrap_or(0);

        let mut messages_per_hour = Vec::new();
        {
            let cutoff_72h = (Utc::now() - chrono::Duration::hours(72))
                .format("%Y-%m-%dT%H:%M:%S")
                .to_string();
            let time_clause =
                "((received_at LIKE '20__-%' AND received_at >= ?1) OR created_at >= ?1)";
            let trend_where = match virtual_msg_filter {
                None => format!("WHERE {time_clause}"),
                Some(ref flt) => format!("WHERE ({flt}) AND {time_clause}"),
            };
            let trend_sql = format!(
                "SELECT CASE WHEN received_at LIKE '20__-%' THEN substr(received_at, 1, 13) ELSE substr(created_at, 1, 13) END AS hr, COUNT(*)
                 FROM messages
                 {trend_where}
                 GROUP BY hr
                 ORDER BY hr DESC
                 LIMIT 24"
            );
            let mut stmt = conn.prepare(&trend_sql).map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![cutoff_72h], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                })
                .map_err(|e| e.to_string())?;
            for item in rows {
                let (hr, c) = item.map_err(|e| e.to_string())?;
                messages_per_hour.push(HourlyMessagePoint {
                    hour: hr,
                    count: c.max(0) as usize,
                });
            }
            messages_per_hour.reverse();
        }

        let recent_messages = self.list_messages_with_plugins(None, 6, include_hme, include_cf)?;

        Ok(DashboardOverview {
            total_accounts,
            healthy_accounts,
            abnormal_accounts,
            total_messages,
            unread_messages,
            starred_messages,
            special_folder_messages,
            sent_messages,
            outbound_sent_ok,
            outbound_sent_failed,
            enabled_proxies,
            status_counts,
            messages_per_hour,
            recent_messages,
        })
    }

    /// 查询最近到达的一条包含提取验证码/匹配值的记录：(验证码, 归属邮箱, 邮件标题)
    pub fn latest_verification_code(&self) -> Option<(String, String, String)> {
        self.latest_verification_code_with_plugins(true, true)
    }

    pub fn latest_verification_code_with_hme(&self, include_hme: bool) -> Option<(String, String, String)> {
        self.latest_verification_code_with_plugins(
            include_hme,
            self.is_cf_temp_mail_plugin_active_for_db(),
        )
    }

    pub fn latest_verification_code_with_plugins(
        &self,
        include_hme: bool,
        include_cf: bool,
    ) -> Option<(String, String, String)> {
        let conn = self.read_conn().ok()?;
        let virtual_clause = match Self::excluded_virtual_providers_sql_list(include_hme, include_cf)
        {
            None => String::new(),
            Some(excl) => format!(
                " AND LOWER(TRIM(COALESCE(a.oauth_provider, ''))) NOT IN {excl}"
            ),
        };
        let sql = format!(
            "SELECT m.matched_values_json, a.email, m.subject
             FROM messages m
             JOIN accounts a ON a.id = m.account_id
             WHERE m.matched_values_json <> '[]' AND m.matched_values_json <> ''{virtual_clause}
             ORDER BY COALESCE(m.received_at, m.created_at) DESC, m.id DESC
             LIMIT 30"
        );
        let mut stmt = conn.prepare(&sql).ok()?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .ok()?;

        let mut fallback: Option<(String, String, String)> = None;
        for row in rows.flatten() {
            let (raw_json, email, subject) = row;
            if let Ok(vals) = serde_json::from_str::<Vec<String>>(&raw_json) {
                if let Some(digit_code) = vals
                    .iter()
                    .map(|s| s.trim())
                    .find(|s| !s.is_empty() && s.chars().any(|c| c.is_ascii_digit()))
                {
                    return Some((digit_code.to_string(), email, subject));
                }
                if fallback.is_none() {
                    if let Some(first) = vals.iter().map(|s| s.trim()).find(|s| !s.is_empty()) {
                        fallback = Some((first.to_string(), email, subject));
                    }
                }
            }
        }
        fallback
    }

    /// 对本地 SQLite 数据库执行 WAL 截断检查点、碎片回收与统计优化
    pub fn vacuum_and_optimize(&self) -> Result<(), String> {
        let conn = self.write_conn()?;
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM; PRAGMA optimize;")
            .map_err(|e| format!("数据库压缩整理失败: {e}"))
    }

    /// 手动执行服务端垃圾箱捞信后，同步将本地数据库里已缓存的该账号垃圾箱邮件归并迁移至 INBOX（自动消解同名 Message-ID 重复并保留备注/已读/星标/附件）
    pub fn migrate_local_junk_messages_to_inbox(&self, account_id: i64) -> Result<usize, String> {
        let mut conn = self.write_conn()?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let candidates: Vec<(i64, String, String, String)> = {
            let mut stmt = tx
                .prepare(
                    "SELECT id, folder, provider_message_id, COALESCE(eml_path, '')
                     FROM messages
                     WHERE account_id = ?1",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![account_id], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            rows.flatten()
                .filter(|(_, folder, _, _)| {
                    !folder.eq_ignore_ascii_case("INBOX")
                        && crate::protocols_mail::is_true_junk_folder_name(folder)
                })
                .collect()
        };

        let mut migrated = 0usize;
        let mut orphan_eml_paths: Vec<String> = Vec::new();
        for (mid, _old_folder, pmid, eml_path) in candidates {
            let existing_inbox_id: Option<i64> = tx
                .query_row(
                    "SELECT id FROM messages
                     WHERE account_id = ?1 AND provider_message_id = ?2 AND UPPER(folder) = 'INBOX'",
                    params![account_id, pmid],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;

            if existing_inbox_id.is_some() {
                if !eml_path.trim().is_empty() {
                    orphan_eml_paths.push(eml_path);
                }
                let _ = tx.execute("DELETE FROM messages_fts WHERE rowid = ?1", params![mid]);
                tx.execute("DELETE FROM messages WHERE id = ?1", params![mid])
                    .map_err(|e| e.to_string())?;
            } else {
                tx.execute(
                    "UPDATE messages SET folder = 'INBOX', transport_id = '' WHERE id = ?1",
                    params![mid],
                )
                .map_err(|e| e.to_string())?;
            }
            migrated += 1;
        }

        tx.commit().map_err(|e| e.to_string())?;
        for ep in orphan_eml_paths {
            let p = std::path::Path::new(ep.trim());
            if p.is_file() {
                let _ = std::fs::remove_file(p);
            }
        }
        Ok(migrated)
    }

    // ======================== Outlook 养护助手回写与跨号接码辅助 ========================

    /// 同步新主别名邮箱回写本地账号表（同时保留旧邮箱记录于备注，若登录用户名等于旧邮箱则一并同步）
    pub fn update_account_primary_email(
        &self,
        account_id: i64,
        new_email: &str,
        append_note: &str,
    ) -> Result<EmailAccount, String> {
        let clean = new_email.trim().to_lowercase();
        if !clean.contains('@') || clean.len() < 5 {
            return Err("新主别名邮箱格式无效".to_string());
        }
        let conn = self.write_conn()?;
        let cur = self.read_account_by_id(&conn, account_id)?;
        let old_email = cur.email.clone();
        let new_username = if cur.username.trim().is_empty()
            || cur.username.eq_ignore_ascii_case(&cur.email)
        {
            clean.clone()
        } else {
            cur.username.clone()
        };
        let merged_note = if append_note.trim().is_empty() {
            cur.note.clone()
        } else if cur.note.trim().is_empty() {
            truncate_chars(append_note.trim(), 240)
        } else if cur.note.contains(append_note.trim()) {
            cur.note.clone()
        } else {
            truncate_chars(&format!("{} | {}", cur.note.trim(), append_note.trim()), 240)
        };
        let now = now_iso();
        conn.execute(
            "UPDATE accounts
             SET email = ?1, username = ?2, note = ?3, updated_at = ?4
             WHERE id = ?5",
            params![clean, new_username, merged_note, now, account_id],
        )
        .map_err(|e| format!("同步新主别名失败（可能已存在同名邮箱）: {e}"))?;
        let updated_acc = self.read_account_by_id(&conn, account_id)?;
        drop(conn);
        if !old_email.eq_ignore_ascii_case(&clean) {
            self.migrate_account_recovery_email_key(&old_email, &clean);
        }
        Ok(updated_acc)
    }

    /// 仅加密更新账号密码（供微软网页改密后一键/自动加密回写本地库）
    pub fn update_account_secret_only(
        &self,
        account_id: i64,
        new_secret: &str,
    ) -> Result<EmailAccount, String> {
        let trimmed = new_secret.trim();
        if trimmed.is_empty() {
            return Err("新密码不能为空".to_string());
        }
        let conn = self.write_conn()?;
        let ct = self.cipher.encrypt_text(trimmed)?;
        let now = now_iso();
        conn.execute(
            "UPDATE accounts SET secret_ciphertext = ?1, updated_at = ?2 WHERE id = ?3",
            params![ct, now, account_id],
        )
        .map_err(|e| format!("更新账号密码失败: {e}"))?;
        self.read_account_by_id(&conn, account_id)
    }

    /// 加密回写微软 2FA TOTP Base32 密钥及可选 25 位恢复码到账号与备注
    pub fn update_account_totp_and_recovery(
        &self,
        account_id: i64,
        totp_secret: &str,
        recovery_code: &str,
    ) -> Result<EmailAccount, String> {
        let conn = self.write_conn()?;
        let cur = self.read_account_by_id(&conn, account_id)?;
        let clean_totp: String = totp_secret
            .trim()
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .flat_map(|c| c.to_uppercase())
            .collect();
        let next_totp = if clean_totp.is_empty() {
            cur.totp_secret.clone()
        } else {
            clean_totp
        };
        let totp_ct = self.cipher.encrypt_text(&next_totp)?;

        let rec = recovery_code.trim();
        let merged_note = if rec.is_empty() {
            cur.note.clone()
        } else {
            let tag = format!("恢复码:{rec}");
            if cur.note.contains(rec) {
                cur.note.clone()
            } else if cur.note.trim().is_empty() {
                truncate_chars(&tag, 240)
            } else {
                truncate_chars(&format!("{} | {tag}", cur.note.trim()), 240)
            }
        };
        let now = now_iso();
        conn.execute(
            "UPDATE accounts
             SET totp_ciphertext = ?1, note = ?2, updated_at = ?3
             WHERE id = ?4",
            params![totp_ct, merged_note, now, account_id],
        )
        .map_err(|e| format!("保存 2FA 密钥或恢复码失败: {e}"))?;
        self.read_account_by_id(&conn, account_id)
    }

    /// 将隔离浏览器拿到的最新 OAuth2 Refresh Token / Client ID 加密绑定回现有账号（支持纯密码号无感升级 Graph OAuth2）
    pub fn update_account_oauth_bundle(
        &self,
        account_id: i64,
        client_id: &str,
        tenant: &str,
        refresh_token: &str,
        provider: &str,
    ) -> Result<EmailAccount, String> {
        self.update_account_oauth_bundle_with_hint(
            account_id,
            client_id,
            tenant,
            refresh_token,
            provider,
            None,
        )
    }

    /// 结合 Access Token 受众与原账号协议智能更新 OAuth2 令牌（若令牌受众仅限 Exchange IMAP 或原账号已为 OAuth IMAP 协议，则保留 Imap 协议不强行篡改为 Graph）
    pub fn update_account_oauth_bundle_with_hint(
        &self,
        account_id: i64,
        client_id: &str,
        tenant: &str,
        refresh_token: &str,
        provider: &str,
        access_token_hint: Option<&str>,
    ) -> Result<EmailAccount, String> {
        if refresh_token.trim().is_empty() {
            return Err("Refresh Token 为空".to_string());
        }
        let conn = self.write_conn()?;
        let cur = self.read_account_by_id(&conn, account_id)?;
        let rt_ct = self.cipher.encrypt_text(refresh_token.trim())?;
        let is_ms = provider.eq_ignore_ascii_case("microsoft")
            || cur.provider.to_lowercase().contains("outlook")
            || cur.provider.to_lowercase().contains("microsoft");
        let strictly_imap_token = access_token_hint
            .filter(|s| !s.trim().is_empty())
            .map(crate::oauth::is_jwt_strictly_exchange_imap_audience)
            .unwrap_or(false);
        let next_protocol = if is_ms {
            if strictly_imap_token || (cur.protocol == ProtocolType::Imap && cur.has_oauth) {
                ProtocolType::Imap
            } else {
                ProtocolType::Graph
            }
        } else {
            cur.protocol
        };
        let next_tenant = if tenant.trim().is_empty() {
            "common"
        } else {
            tenant.trim()
        };
        let now = now_iso();
        conn.execute(
            "UPDATE accounts
             SET refresh_token_ciphertext = ?1,
                 client_id = ?2,
                 tenant = ?3,
                 oauth_provider = ?4,
                 protocol = ?5,
                 web_auth_status = 'authorized',
                 status = 'success',
                 status_detail = '已通过隔离浏览器获取最新 OAuth2 令牌',
                 token_refreshed_at = ?6,
                 updated_at = ?6
             WHERE id = ?7",
            params![
                rt_ct,
                client_id.trim(),
                next_tenant,
                if is_ms { "microsoft" } else { provider.trim() },
                next_protocol.as_str(),
                now,
                account_id
            ],
        )
        .map_err(|e| format!("写回账号 OAuth2 令牌失败: {e}"))?;
        self.read_account_by_id(&conn, account_id)
    }

    /// 跨全库（如已绑定辅助邮箱）秒级检索最新的微软安全验证码邮件并提取 4~8 位数字验证码
    pub fn find_latest_microsoft_security_code(
        &self,
        target_email_hint: Option<&str>,
    ) -> Option<(String, String, String)> {
        let conn = self.read_conn().ok()?;
        let mut stmt = conn
            .prepare(
                "SELECT m.subject, m.sender, COALESCE(mb.text_body, ''), m.matched_values_json, a.email
                 FROM messages m
                 JOIN accounts a ON a.id = m.account_id
                 LEFT JOIN message_bodies mb ON mb.message_id = m.id
                 ORDER BY COALESCE(m.received_at, m.created_at) DESC, m.id DESC
                 LIMIT 80",
            )
            .ok()?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })
            .ok()?;

        let hint_lower = target_email_hint
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty());
        let code_re = regex::Regex::new(r"\b(\d{4,8})\b").ok()?;
        let mut best_general_ms: Option<(String, String, String)> = None;

        for row in rows.flatten() {
            let (subject, sender, body_text, matched_json, acc_email) = row;
            let hay_lower = format!(
                "{}\n{}\n{}",
                subject.to_lowercase(),
                sender.to_lowercase(),
                body_text.to_lowercase()
            );
            let is_ms_security = sender.to_lowercase().contains("microsoft")
                || sender.to_lowercase().contains("accountprotection")
                || sender.to_lowercase().contains("live.com")
                || hay_lower.contains("security code")
                || hay_lower.contains("single-use code")
                || hay_lower.contains("安全代码")
                || hay_lower.contains("一次性代码")
                || hay_lower.contains("微软帐户")
                || hay_lower.contains("microsoft account");
            if !is_ms_security {
                continue;
            }

            // 优先使用提取引擎已命中的纯数字验证码，其次在正文中提取 6~7 位典型微软安全码
            let mut candidate: Option<String> = None;
            if let Ok(vals) = serde_json::from_str::<Vec<String>>(&matched_json) {
                candidate = vals
                    .into_iter()
                    .map(|v| v.trim().to_string())
                    .find(|v| (4..=8).contains(&v.len()) && v.chars().all(|c| c.is_ascii_digit()));
            }
            if candidate.is_none() {
                let combined = format!("{subject}\n{body_text}");
                // 优先 6~7 位数字（排除常见年份 2024..2030）
                for cap in code_re.captures_iter(&combined) {
                    let m = &cap[1];
                    if (6..=7).contains(&m.len()) {
                        candidate = Some(m.to_string());
                        break;
                    }
                }
                if candidate.is_none() {
                    for cap in code_re.captures_iter(&combined) {
                        let m = &cap[1];
                        if !(m.len() == 4 && m.starts_with("202")) {
                            candidate = Some(m.to_string());
                            break;
                        }
                    }
                }
            }

            if let Some(code) = candidate {
                if let Some(ref hint) = hint_lower {
                    if hay_lower.contains(hint) || acc_email.eq_ignore_ascii_case(hint) {
                        return Some((code, acc_email, subject));
                    }
                    // 微软安全邮件常常将目标邮箱打码为 ab***@outlook.com，匹配前 2 位 + 域名后缀
                    if let Some((local, dom)) = hint.split_once('@') {
                        let prefix: String = local.chars().take(2).collect();
                        if !prefix.is_empty()
                            && hay_lower.contains(&format!("{prefix}*"))
                            && hay_lower.contains(dom)
                        {
                            return Some((code, acc_email, subject));
                        }
                    }
                } else {
                    return Some((code, acc_email, subject));
                }
                if best_general_ms.is_none() {
                    best_general_ms = Some((code, acc_email, subject));
                }
            }
        }
        best_general_ms
    }
}

/// 将任意用户输入安全转换为 SQLite FTS5 前缀查询表达式（彻底过滤语法特殊符防止 MATCH 报错）
fn build_fts5_match_expr(raw: &str) -> Option<String> {
    let mut tokens: Vec<String> = Vec::new();
    let mut cur = String::new();
    for ch in raw.chars() {
        if ch.is_alphanumeric() || ch == '_' {
            cur.push(ch);
        } else if !cur.is_empty() {
            tokens.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        tokens.push(cur);
    }
    if tokens.is_empty() {
        return None;
    }
    let parts: Vec<String> = tokens
        .into_iter()
        .take(12)
        .map(|t| format!("\"{}\"*", t.replace('"', "")))
        .collect();
    Some(parts.join(" AND "))
}

/// 从账号备注文本中提取合法辅助邮箱（支持 `辅助邮箱:xxx@yyy.com`、`辅助:xxx@yyy.com`、`recovery:xxx@yyy.com` 及中英文冒号与空格）
fn extract_recovery_email_from_note(note: &str, primary_email: &str) -> Option<String> {
    const PREFIXES: &[&str] = &[
        "辅助邮箱",
        "辅助邮",
        "辅助",
        "recovery_email",
        "recovery email",
        "recovery-email",
        "recovery",
    ];
    if note.trim().is_empty() {
        return None;
    }
    for (byte_idx, _) in note.char_indices() {
        let rest = &note[byte_idx..];
        for &prefix in PREFIXES {
            if rest.len() < prefix.len() || !rest.is_char_boundary(prefix.len()) {
                continue;
            }
            if !rest[..prefix.len()].eq_ignore_ascii_case(prefix) {
                continue;
            }
            // 英文前缀需确保前一个字符不是 ASCII 字母数字，避免误匹配其他单词尾部
            if prefix.is_ascii() && byte_idx > 0 {
                if let Some(prev_ch) = note[..byte_idx].chars().next_back() {
                    if prev_ch.is_ascii_alphanumeric() || prev_ch == '_' {
                        continue;
                    }
                }
            }
            let after_prefix = rest[prefix.len()..].trim_start();
            let after_colon = if let Some(s) = after_prefix.strip_prefix(':') {
                s
            } else if let Some(s) = after_prefix.strip_prefix('：') {
                s
            } else {
                continue;
            };
            let candidate: String = after_colon
                .trim_start()
                .chars()
                .take_while(|&c| {
                    !c.is_whitespace()
                        && !c.is_control()
                        && !matches!(
                            c,
                            '|' | ';'
                                | '；'
                                | ','
                                | '，'
                                | '、'
                                | ')'
                                | '）'
                                | ']'
                                | '】'
                                | '}'
                                | '>'
                                | '"'
                                | '\''
                        )
                })
                .collect();
            let clean = candidate.trim_end_matches('.');
            if is_valid_recovery_email_addr(clean) && !clean.eq_ignore_ascii_case(primary_email) {
                return Some(clean.to_string());
            }
        }
    }
    None
}

fn is_valid_recovery_email_addr(candidate: &str) -> bool {
    let s = candidate.trim();
    if !(5..=254).contains(&s.len())
        || s.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    if local.is_empty()
        || local.len() > 64
        || domain.len() < 3
        || domain.contains('@')
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || domain.contains("..")
    {
        return false;
    }
    domain
        .split('.')
        .all(|label| !label.is_empty() && !label.starts_with('-') && !label.ends_with('-'))
}

/// 提取以命中关键词为中心的高可读纯文本摘要片段（自动折叠多余空白换行，安全处理 Unicode 变长大小写转换）
fn build_centered_search_snippet(
    body: &str,
    subject: &str,
    query: &str,
    window_chars: usize,
) -> String {
    if window_chars == 0 {
        return String::new();
    }
    let collapsed: String = body.split_whitespace().collect::<Vec<_>>().join(" ");
    let source = if collapsed.is_empty() {
        subject.trim()
    } else {
        collapsed.as_str()
    };
    if source.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = source.chars().collect();
    if chars.len() <= window_chars {
        return source.to_string();
    }

    let mut search_tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    if search_tokens.is_empty() {
        let fallback = query.trim().to_lowercase();
        if !fallback.is_empty() {
            search_tokens.push(fallback);
        }
    }

    if !search_tokens.is_empty() {
        // 逐字符构建 lower_source 并维护字节偏移 -> 原始字符下标映射，彻底避免 İ 等大小写展开导致的切片越界
        let mut lower_source = String::with_capacity(source.len());
        let mut byte_to_orig_char: Vec<usize> = Vec::with_capacity(source.len());
        for (orig_idx, &ch) in chars.iter().enumerate() {
            for lc in ch.to_lowercase() {
                let prev_len = lower_source.len();
                lower_source.push(lc);
                let added_bytes = lower_source.len() - prev_len;
                for _ in 0..added_bytes {
                    byte_to_orig_char.push(orig_idx);
                }
            }
        }
        for tk in &search_tokens {
            if let Some(byte_idx) = lower_source.find(tk.as_str()) {
                let char_idx = byte_to_orig_char.get(byte_idx).copied().unwrap_or(0);
                let half = window_chars / 2;
                let start = char_idx.saturating_sub(half).min(chars.len());
                let end = start.saturating_add(window_chars).min(chars.len());
                let mut out: String = chars[start..end].iter().collect();
                if start > 0 {
                    out = format!("…{out}");
                }
                if end < chars.len() {
                    out.push('…');
                }
                return out;
            }
        }
    }
    let head: String = chars[..window_chars].iter().collect();
    format!("{head}…")
}
