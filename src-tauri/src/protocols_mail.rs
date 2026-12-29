use crate::db::Database;
use crate::domain::{
    AccountStatus, EmailAccount, FetchRequest, MailFolder, OutgoingDraft, ParsedMailMessage,
    PostAction, ProxyConfig, SecurityMode, SendStatus,
};
use crate::mail_parser::{html_escape, parse_raw_email, MAX_RAW_MESSAGE_SIZE};
use crate::net_proxy::{connect_mail_stream, upgrade_stream_starttls, MailStream};
use crate::oauth::{
    build_xoauth2_base64, exchange_refresh_token_tracked, invalidate_cached_oauth_token, OAuthUsage,
};
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use chrono::Utc;
use regex::Regex;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;
use uuid::Uuid;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const IMAP_CMD_TIMEOUT: Duration = Duration::from_secs(90);
const IMAP_IDLE_HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(540);
const SMTP_DATA_TIMEOUT: Duration = Duration::from_secs(90);
const SMTP_DATA_FLUSH_CHUNK: usize = 64 * 1024;
const IMAP_BATCH_SIZE: usize = 25;

// ======================== 缓冲行/字节读取器 ========================

struct ProtoConn {
    stream: MailStream,
    buf: Vec<u8>,
}

impl ProtoConn {
    fn new(stream: MailStream) -> Self {
        Self {
            stream,
            buf: Vec::with_capacity(8192),
        }
    }

    async fn upgrade_tls(&mut self, host: &str, dur: Duration) -> Result<(), String> {
        let placeholder = TcpPlaceholder::take(&mut self.stream, host, dur).await?;
        self.stream = placeholder;
        self.buf.clear();
        Ok(())
    }

    async fn write_line(&mut self, line: &str, dur: Duration) -> Result<(), String> {
        let mut bytes = Vec::with_capacity(line.len() + 2);
        bytes.extend_from_slice(line.as_bytes());
        bytes.extend_from_slice(b"\r\n");
        timeout(dur, self.stream.write_all(&bytes))
            .await
            .map_err(|_| "发送协议指令超时".to_string())?
            .map_err(|e| format!("发送协议指令失败: {e}"))?;
        timeout(dur, self.stream.flush())
            .await
            .map_err(|_| "刷新网络缓冲超时".to_string())?
            .map_err(|e| format!("刷新网络缓冲失败: {e}"))
    }

    async fn read_line_bytes(&mut self, dur: Duration) -> Result<Vec<u8>, String> {
        loop {
            if let Some(pos) = self.buf.windows(2).position(|w| w == b"\r\n") {
                let line = self.buf[..pos].to_vec();
                self.buf.drain(..pos + 2);
                return Ok(line);
            }
            if self.buf.len() > 2 * 1024 * 1024 {
                return Err("协议单行响应超出安全上限".to_string());
            }
            let mut tmp = [0u8; 8192];
            let n = timeout(dur, self.stream.read(&mut tmp))
                .await
                .map_err(|_| "等待服务器响应超时".to_string())?
                .map_err(|e| format!("读取服务器响应失败: {e}"))?;
            if n == 0 {
                return Err("服务器提前关闭了连接".to_string());
            }
            self.buf.extend_from_slice(&tmp[..n]);
        }
    }

    async fn read_line(&mut self, dur: Duration) -> Result<String, String> {
        let bytes = self.read_line_bytes(dur).await?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    async fn read_exact_bytes(&mut self, len: usize, dur: Duration) -> Result<Vec<u8>, String> {
        if len > MAX_RAW_MESSAGE_SIZE + 1024 * 1024 {
            return Err("邮件数据体超过 25 MiB 上限".to_string());
        }
        while self.buf.len() < len {
            let mut tmp = [0u8; 16384];
            let n = timeout(dur, self.stream.read(&mut tmp))
                .await
                .map_err(|_| "下载邮件数据超时".to_string())?
                .map_err(|e| format!("读取邮件数据失败: {e}"))?;
            if n == 0 {
                return Err("下载邮件时连接意外中断".to_string());
            }
            self.buf.extend_from_slice(&tmp[..n]);
        }
        let out = self.buf[..len].to_vec();
        self.buf.drain(..len);
        Ok(out)
    }

    /// 按 64 KiB 分块从网络流中排空超大附件邮件字节体，避免内存暴涨或卡死同批次后续邮件
    async fn drain_exact_bytes(&mut self, len: usize, chunk_dur: Duration) -> Result<(), String> {
        let mut remaining = len;
        if !self.buf.is_empty() {
            let take = remaining.min(self.buf.len());
            self.buf.drain(..take);
            remaining -= take;
        }
        if remaining == 0 {
            return Ok(());
        }
        let mut chunk = vec![0u8; 64 * 1024];
        while remaining > 0 {
            let want = remaining.min(chunk.len());
            let n = timeout(chunk_dur, self.stream.read(&mut chunk[..want]))
                .await
                .map_err(|_| "排空超大邮件数据超时".to_string())?
                .map_err(|e| format!("排空超大邮件数据失败: {e}"))?;
            if n == 0 {
                return Err("排空超大邮件时连接意外中断".to_string());
            }
            remaining -= n;
        }
        Ok(())
    }
}

struct TcpPlaceholder;
impl TcpPlaceholder {
    async fn take(slot: &mut MailStream, host: &str, dur: Duration) -> Result<MailStream, String> {
        // 仅在 STARTTLS / STLS 升级时使用临时空替换安全移动所有权
        let dummy_listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| e.to_string())?;
        let addr = dummy_listener.local_addr().map_err(|e| e.to_string())?;
        let dummy_stream = tokio::net::TcpStream::connect(addr)
            .await
            .map_err(|e| e.to_string())?;
        let old = std::mem::replace(slot, MailStream::Plain(dummy_stream));
        upgrade_stream_starttls(old, host, dur).await
    }
}

fn contains_isolated_status_code(low: &str, code: &str) -> bool {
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

pub fn classify_protocol_error(err: &str) -> (AccountStatus, String) {
    let low = err.to_lowercase();
    // 1. 必须在判断 "auth" / "鉴权" / "oauth" / "invalid_grant" 之前，优先识别限流与服务端临时不可用，
    //    防止包含 "OAuth" 前缀（小写含子串 "auth"）的 HTTP 429 / 5xx 错误把健康账号误标为红色 AuthFailed。
    if low.contains("http 429")
        || contains_isolated_status_code(&low, "429")
        || contains_isolated_status_code(&low, "421")
        || low.contains("too many requests")
        || low.contains("too many")
        || low.contains("rate limit")
        || low.contains("rate_limit")
        || low.contains("throttl")
        || err.contains("限流")
        || err.contains("请求过于频繁")
    {
        return (AccountStatus::RateLimited, err.to_string());
    }

    if err.contains("超时")
        || low.contains("timed out")
        || low.contains("timeout")
        || contains_isolated_status_code(&low, "408")
        || contains_isolated_status_code(&low, "504")
        || low.contains("gateway timeout")
    {
        return (AccountStatus::Timeout, err.to_string());
    }

    if low.contains("temporarily_unavailable")
        || low.contains("temporarily unavailable")
        || low.contains("server_busy")
        || low.contains("server busy")
        || low.contains("http 50")
        || contains_isolated_status_code(&low, "500")
        || contains_isolated_status_code(&low, "502")
        || contains_isolated_status_code(&low, "503")
        || err.contains("暂时不可用")
        || low.contains("bad gateway")
        || low.contains("service unavailable")
        || (err.contains("请求 ") && err.contains(" OAuth 令牌失败:"))
        || low.contains("connection reset")
        || low.contains("connection refused")
        || low.contains("connect error")
        || err.contains("连接重置")
    {
        return (AccountStatus::NetworkError, err.to_string());
    }

    let low_without_oauth = low.replace("oauth", " ");
    if low_without_oauth.contains("auth")
        || low.contains("xoauth2")
        || low.contains("invalid_grant")
        || low.contains("unauthorized_client")
        || low.contains("invalid_client")
        || low.contains("aadsts")
        || low.contains("login")
        || low.contains("credentials")
        || low.contains("password")
        || low.contains("cookie")
        || err.contains("过期")
        || err.contains("续期")
        || err.contains("鉴权")
        || err.contains("认证")
        || err.contains("令牌交换失败")
        || err.contains("令牌无效")
        || contains_isolated_status_code(&low, "535")
        || low.contains("http 401")
    {
        (AccountStatus::AuthFailed, err.to_string())
    } else if low.contains("blocked")
        || low.contains("denied")
        || low.contains("unsafe")
        || low.contains("forbidden")
        || err.contains("拒绝")
        || low.contains("http 403")
    {
        (AccountStatus::Blocked, err.to_string())
    } else if err.contains("代理")
        || low.contains("proxy")
        || low.contains("tcp")
        || low.contains("tls")
        || low.contains("dns")
        || err.contains("连接")
        || low.contains("network")
    {
        (AccountStatus::NetworkError, err.to_string())
    } else {
        (AccountStatus::UnknownError, err.to_string())
    }
}

// ======================== IMAP 协议客户端 ========================

fn imap_quote(val: &str) -> String {
    let escaped = val
        .replace('\r', "")
        .replace('\n', "")
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// RFC 3501 Section 5.1.3 IMAP Modified UTF-7 文件夹名称解码器（例如 `[Gmail]/&V4NXPpCuTvY-` -> `[Gmail]/垃圾邮件`）。
/// 对含 `&` 与 `-` 的普通英文文件夹（如 `R&D-Team`、`AT&T-Bills`、`Q&A-2026`）严格校验字符集、双字节对齐与合法 UTF-16，
/// 非法时 100% 原样保留 `&<raw>-`，绝不混入 `=` 号污染目录名。
pub fn decode_imap_utf7(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '&' {
            out.push(ch);
            continue;
        }
        if chars.peek() == Some(&'-') {
            chars.next();
            out.push('&');
            continue;
        }
        let mut raw_seg = String::new();
        let mut closed = false;
        for c in chars.by_ref() {
            if c == '-' {
                closed = true;
                break;
            }
            raw_seg.push(c);
        }
        if !closed {
            out.push('&');
            out.push_str(&raw_seg);
            break;
        }
        if let Some(decoded) = try_decode_modified_utf7_segment(&raw_seg) {
            out.push_str(&decoded);
        } else {
            out.push('&');
            out.push_str(&raw_seg);
            out.push('-');
        }
    }
    out
}

fn try_decode_modified_utf7_segment(raw_seg: &str) -> Option<String> {
    if raw_seg.is_empty() || raw_seg.len() % 4 == 1 {
        return None;
    }
    // 1. 严格校验仅包含 Modified UTF-7 允许的 Base64 字符集 (A-Za-z0-9+,)
    if !raw_seg
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b',')
    {
        return None;
    }
    // 2. 在独立的临时 String 上替换 ',' -> '/' 并补齐 '=' 填充，绝不修改原始 raw_seg
    let padded_cap = (raw_seg.len() + 3) & !3;
    let mut b64_tmp = String::with_capacity(padded_cap);
    for b in raw_seg.bytes() {
        b64_tmp.push(if b == b',' { '/' } else { b as char });
    }
    while b64_tmp.len() % 4 != 0 {
        b64_tmp.push('=');
    }
    let bytes = BASE64_STD.decode(b64_tmp.as_bytes()).ok()?;
    // 3. 校验解码字节长度为非空偶数（UTF-16BE 双字节序列）且无非零多余填充位
    if bytes.is_empty() || bytes.len() % 2 != 0 {
        return None;
    }
    let canonical_b64 = BASE64_STD.encode(&bytes);
    let canonical_trimmed = canonical_b64.trim_end_matches('=');
    if canonical_trimmed.len() != raw_seg.len()
        || !canonical_trimmed
            .bytes()
            .zip(raw_seg.bytes())
            .all(|(cb, rb)| cb == if rb == b',' { b'/' } else { rb })
    {
        return None;
    }
    // 4. 使用 char::decode_utf16 全程校验无未配对代理项且不含控制乱码
    let u16_iter = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_be_bytes([pair[0], pair[1]]));
    let mut decoded = String::with_capacity(bytes.len());
    for res in char::decode_utf16(u16_iter) {
        let ch = res.ok()?;
        if ch.is_control() {
            return None;
        }
        decoded.push(ch);
    }
    Some(decoded)
}

/// RFC 3501 Section 5.1.3 IMAP Modified UTF-7 文件夹名称编码器（例如 `[Gmail]/垃圾邮件` -> `[Gmail]/&V4NXPpCuTvY-`，`R&D` -> `R&-D`）
pub fn encode_imap_utf7(input: &str) -> String {
    if input
        .chars()
        .all(|c| (0x20..=0x7e).contains(&(c as u32)) && c != '&')
    {
        return input.to_string();
    }

    let mut out = String::with_capacity(input.len() + 16);
    let mut utf16_buf: Vec<u8> = Vec::new();

    let flush_utf16 = |buf: &mut Vec<u8>, dst: &mut String| {
        if buf.is_empty() {
            return;
        }
        let b64 = BASE64_STD.encode(&buf);
        dst.push('&');
        for ch in b64.trim_end_matches('=').chars() {
            dst.push(if ch == '/' { ',' } else { ch });
        }
        dst.push('-');
        buf.clear();
    };

    for ch in input.chars() {
        let code = ch as u32;
        if (0x20..=0x7e).contains(&code) {
            flush_utf16(&mut utf16_buf, &mut out);
            if ch == '&' {
                out.push_str("&-");
            } else {
                out.push(ch);
            }
        } else {
            let mut u16_pair = [0u16; 2];
            for &unit in ch.encode_utf16(&mut u16_pair).iter() {
                utf16_buf.extend_from_slice(&unit.to_be_bytes());
            }
        }
    }
    flush_utf16(&mut utf16_buf, &mut out);
    out
}

/// 若文件夹名包含非 ASCII 字符或未编码的裸 `&`，自动转为 IMAP 线缆级 Modified UTF-7；已编码线缆名保持原样避免双重编码
fn ensure_imap_wire_folder(folder: &str) -> String {
    let has_non_printable_ascii = folder
        .chars()
        .any(|c| !(0x20..=0x7e).contains(&(c as u32)));
    if has_non_printable_ascii {
        return encode_imap_utf7(folder);
    }
    if folder.contains('&') && decode_imap_utf7(folder) == folder {
        return encode_imap_utf7(folder);
    }
    folder.to_string()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ImapListMailboxToken {
    Name(String),
    Literal(usize),
}

fn parse_imap_quoted_str(input: &str) -> Option<(String, &str)> {
    let rest = input.strip_prefix('"')?;
    let mut out = String::with_capacity(rest.len());
    let mut chars = rest.char_indices();
    while let Some((idx, ch)) = chars.next() {
        if ch == '\\' {
            let (_, escaped) = chars.next()?;
            out.push(escaped);
        } else if ch == '"' {
            return Some((out, &rest[idx + 1..]));
        } else {
            out.push(ch);
        }
    }
    None
}

/// 解析 IMAP `* LIST (<flags>) <delimiter> <mailbox | {len}>` 响应头，支持 `\"` / `\\` 转义引号以及 `{len}` 下一行字面量目录名
pub(crate) fn parse_imap_list_header_line(
    line: &str,
) -> Option<(Vec<String>, ImapListMailboxToken)> {
    let trimmed = line.trim_end_matches(['\r', '\n']).trim_start();
    let after_star = trimmed.strip_prefix('*')?.trim_start();
    if after_star.len() < 5 || !after_star[..4].eq_ignore_ascii_case("LIST") {
        return None;
    }
    let after_list = after_star[4..].strip_prefix(char::is_whitespace)?.trim_start();
    let after_l_paren = after_list.strip_prefix('(')?;
    let r_paren_pos = after_l_paren.find(')')?;
    let flags: Vec<String> = after_l_paren[..r_paren_pos]
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();
    let after_flags = after_l_paren[r_paren_pos + 1..].trim_start();

    let after_delim = if after_flags.starts_with('"') {
        let (_, rem) = parse_imap_quoted_str(after_flags)?;
        rem
    } else if after_flags.len() >= 3 && after_flags[..3].eq_ignore_ascii_case("NIL") {
        &after_flags[3..]
    } else {
        return None;
    };

    let mbox_part = after_delim.strip_prefix(char::is_whitespace)?.trim_start();
    if mbox_part.is_empty() {
        return None;
    }
    if mbox_part.starts_with('"') {
        let (unescaped, _) = parse_imap_quoted_str(mbox_part)?;
        return Some((flags, ImapListMailboxToken::Name(unescaped)));
    }
    let mbox_trimmed = mbox_part.trim_end();
    if let Some(inner) = mbox_trimmed
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
    {
        let digits = inner.strip_suffix('+').unwrap_or(inner);
        if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
            if let Ok(len) = digits.parse::<usize>() {
                return Some((flags, ImapListMailboxToken::Literal(len)));
            }
        }
    }
    Some((flags, ImapListMailboxToken::Name(mbox_trimmed.to_string())))
}

fn is_special_folder(folder: &MailFolder) -> bool {
    let special_flags = ["\\junk", "\\spam", "\\trash"];
    if folder
        .flags
        .iter()
        .any(|f| special_flags.contains(&f.to_ascii_lowercase().as_str()))
    {
        return true;
    }
    crate::domain::classify_folder_kind(&folder.name) == "junk"
        || crate::domain::classify_folder_kind(&folder.display_name) == "junk"
}

/// 严格判定是否为真正的「垃圾邮件 (Junk / Spam)」目录（排除 Trash / Deleted Items 已删除废纸篓，避免误捞用户主动删除的邮件）
pub(crate) fn is_true_junk_folder_name(name: &str) -> bool {
    let low = name.trim().to_lowercase();
    if low.contains("trash")
        || low.contains("deleted")
        || low.contains("已删除")
        || low.contains("废件")
        || low.contains("回收站")
    {
        return false;
    }
    low.contains("junk") || low.contains("spam") || low.contains("垃圾") || low.contains("bulk")
}

fn is_true_junk_folder(folder: &MailFolder) -> bool {
    if folder
        .flags
        .iter()
        .any(|f| f.eq_ignore_ascii_case("\\trash"))
    {
        return false;
    }
    if folder
        .flags
        .iter()
        .any(|f| f.eq_ignore_ascii_case("\\junk") || f.eq_ignore_ascii_case("\\spam"))
    {
        return true;
    }
    is_true_junk_folder_name(&folder.name) || is_true_junk_folder_name(&folder.display_name)
}

fn is_sent_folder(folder: &MailFolder) -> bool {
    if folder
        .flags
        .iter()
        .any(|f| f.eq_ignore_ascii_case("\\sent"))
    {
        return true;
    }
    crate::domain::classify_folder_kind(&folder.name) == "sent"
        || crate::domain::classify_folder_kind(&folder.display_name) == "sent"
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ImapSelectStatus {
    pub exists: u32,
    pub uidvalidity: u32,
    pub uidnext: u32,
}

pub(crate) fn parse_imap_select_status_lines(lines: &[String]) -> ImapSelectStatus {
    static EXISTS_RE: OnceLock<Regex> = OnceLock::new();
    static UV_RE: OnceLock<Regex> = OnceLock::new();
    static UN_RE: OnceLock<Regex> = OnceLock::new();
    let exists_re =
        EXISTS_RE.get_or_init(|| Regex::new(r"(?i)^\*\s+(\d+)\s+EXISTS\b").unwrap());
    let uv_re = UV_RE.get_or_init(|| Regex::new(r"(?i)\[UIDVALIDITY\s+(\d+)\]").unwrap());
    let un_re = UN_RE.get_or_init(|| Regex::new(r"(?i)\[UIDNEXT\s+(\d+)\]").unwrap());

    let mut st = ImapSelectStatus::default();
    for line in lines {
        let trimmed = line.trim();
        if let Some(c) = exists_re.captures(trimmed) {
            if let Ok(v) = c[1].parse::<u32>() {
                st.exists = v;
            }
        }
        if let Some(c) = uv_re.captures(trimmed) {
            if let Ok(v) = c[1].parse::<u32>() {
                st.uidvalidity = v;
            }
        }
        if let Some(c) = un_re.captures(trimmed) {
            if let Ok(v) = c[1].parse::<u32>() {
                st.uidnext = v;
            }
        }
    }
    st
}

struct ImapSession {
    conn: ProtoConn,
    seq: u32,
}

impl ImapSession {
    async fn connect(account: &EmailAccount, proxy: Option<&ProxyConfig>) -> Result<Self, String> {
        match Self::connect_attempt(account, proxy).await {
            Ok(s) => Ok(s),
            Err((err, true)) => {
                // 命中短期缓存的 Access Token 在服务端鉴权失败：缓存已被失效，立即强制网络刷新换票重试 1 次
                Self::connect_attempt(account, proxy)
                    .await
                    .map_err(|(retry_err, _)| retry_err)
                    .or_else(|e| Err(e))
                    .map_err(|e| if e.is_empty() { err } else { e })
            }
            Err((err, false)) => Err(err),
        }
    }

    async fn connect_attempt(
        account: &EmailAccount,
        proxy: Option<&ProxyConfig>,
    ) -> Result<Self, (String, bool)> {
        let stream = connect_mail_stream(
            &account.host,
            account.port,
            account.security,
            proxy,
            CONNECT_TIMEOUT,
        )
        .await
        .map_err(|e| (e, false))?;
        let mut session = Self {
            conn: ProtoConn::new(stream),
            seq: 0,
        };
        let greeting = session
            .conn
            .read_line(CONNECT_TIMEOUT)
            .await
            .map_err(|e| (e, false))?;
        if !greeting.starts_with("* OK") && !greeting.starts_with("* PREAUTH") {
            return Err((format!("IMAP 服务器拒绝连接: {greeting}"), false));
        }

        if account.security == SecurityMode::Starttls {
            session
                .simple_cmd("STARTTLS", CONNECT_TIMEOUT)
                .await
                .map_err(|e| (e, false))?;
            session
                .conn
                .upgrade_tls(&account.host, CONNECT_TIMEOUT)
                .await
                .map_err(|e| (e, false))?;
        }

        let user = if account.username.trim().is_empty() {
            account.email.as_str()
        } else {
            account.username.as_str()
        };

        if !account.refresh_token.trim().is_empty() && !account.client_id.trim().is_empty() {
            let (ex, from_cache) = exchange_refresh_token_tracked(account, OAuthUsage::Imap, proxy)
                .await
                .map_err(|e| (e, false))?;
            let xoauth_b64 = build_xoauth2_base64(user, &ex.access_token);
            if let Err(auth_err) = session
                .authenticate_xoauth2(&xoauth_b64, CONNECT_TIMEOUT)
                .await
            {
                invalidate_cached_oauth_token(account.account_id, &account.email);
                return Err((auth_err, from_cache));
            }
        } else {
            let cmd = format!("LOGIN {} {}", imap_quote(user), imap_quote(&account.secret));
            session
                .simple_cmd(&cmd, CONNECT_TIMEOUT)
                .await
                .map_err(|e| (format!("IMAP 登录鉴权失败: {e}"), false))?;
        }

        // 网易 163/126/yeah 邮箱要求登录后发送 IMAP ID 扩展声明，否则 SELECT 会报 Unsafe Login
        if matches!(
            account.provider.as_str(),
            "163" | "126" | "yeah"
        ) || account.host.contains("163.com")
            || account.host.contains("126.com")
            || account.host.contains("yeah.net")
        {
            let _ = session
                .simple_cmd(
                    "ID (\"name\" \"MailDesk\" \"version\" \"1.0.0\" \"vendor\" \"MailDesk\")",
                    CONNECT_TIMEOUT,
                )
                .await;
        }

        Ok(session)
    }

    fn next_tag(&mut self) -> String {
        self.seq += 1;
        format!("A{:04}", self.seq)
    }

    async fn authenticate_xoauth2(&mut self, b64: &str, dur: Duration) -> Result<(), String> {
        let tag = self.next_tag();
        self.conn
            .write_line(&format!("{tag} AUTHENTICATE XOAUTH2 {b64}"), dur)
            .await?;
        loop {
            let line = self.conn.read_line(dur).await?;
            if line.starts_with("+ ") || line == "+" {
                // 服务器返回错误挑战 JSON，发送空行结束挑战以获取最终 NO 响应
                self.conn.write_line("", dur).await?;
                continue;
            }
            if let Some(rest) = line.strip_prefix(&format!("{tag} ")) {
                if rest.to_ascii_uppercase().starts_with("OK") {
                    return Ok(());
                }
                return Err(format!("IMAP XOAUTH2 认证失败: {rest}"));
            }
        }
    }

    async fn simple_cmd(&mut self, cmd: &str, dur: Duration) -> Result<Vec<String>, String> {
        let tag = self.next_tag();
        self.conn.write_line(&format!("{tag} {cmd}"), dur).await?;
        let mut untagged = Vec::new();
        loop {
            let line = self.conn.read_line(dur).await?;
            if let Some(rest) = line.strip_prefix(&format!("{tag} ")) {
                if rest.to_ascii_uppercase().starts_with("OK") {
                    return Ok(untagged);
                }
                return Err(rest.to_string());
            }
            untagged.push(line);
        }
    }

    async fn list_folders(&mut self) -> Result<Vec<MailFolder>, String> {
        let tag = self.next_tag();
        self.conn
            .write_line(&format!("{tag} LIST \"\" \"*\""), IMAP_CMD_TIMEOUT)
            .await?;

        let mut folders = Vec::new();
        loop {
            let line = self.conn.read_line(IMAP_CMD_TIMEOUT).await?;
            if let Some(rest) = line.strip_prefix(&format!("{tag} ")) {
                if rest.to_ascii_uppercase().starts_with("OK") {
                    break;
                }
                return Err(rest.to_string());
            }
            let Some((flags, token)) = parse_imap_list_header_line(&line) else {
                continue;
            };
            let name = match token {
                ImapListMailboxToken::Name(n) => n,
                ImapListMailboxToken::Literal(lit_len) => {
                    if lit_len > 64 * 1024 {
                        self.conn.drain_exact_bytes(lit_len, IMAP_CMD_TIMEOUT).await?;
                        let _ = self.conn.read_line(IMAP_CMD_TIMEOUT).await?;
                        continue;
                    }
                    let raw_bytes = self.conn.read_exact_bytes(lit_len, IMAP_CMD_TIMEOUT).await?;
                    // 读取 literal 之后的闭合换行
                    let _ = self.conn.read_line(IMAP_CMD_TIMEOUT).await?;
                    String::from_utf8_lossy(&raw_bytes).into_owned()
                }
            };
            if !name.is_empty()
                && !flags
                    .iter()
                    .any(|f| f.eq_ignore_ascii_case("\\noselect"))
            {
                let display_name = decode_imap_utf7(&name);
                folders.push(MailFolder {
                    display_name,
                    name,
                    flags,
                });
            }
        }
        Ok(folders)
    }

    /// SELECT / EXAMINE 文件夹并同时解析 EXISTS、UIDVALIDITY 与 UIDNEXT 状态快照
    async fn select_folder_status(
        &mut self,
        folder: &str,
        readonly: bool,
    ) -> Result<ImapSelectStatus, String> {
        let verb = if readonly { "EXAMINE" } else { "SELECT" };
        let wire_folder = ensure_imap_wire_folder(folder);
        let lines = self
            .simple_cmd(
                &format!("{verb} {}", imap_quote(&wire_folder)),
                IMAP_CMD_TIMEOUT,
            )
            .await?;
        Ok(parse_imap_select_status_lines(&lines))
    }

    /// SELECT / EXAMINE 文件夹并解析 UIDVALIDITY
    async fn select_folder(&mut self, folder: &str, readonly: bool) -> Result<u32, String> {
        let st = self.select_folder_status(folder, readonly).await?;
        Ok(st.uidvalidity)
    }

    async fn uid_search(&mut self, criteria: &str) -> Result<Vec<u32>, String> {
        let lines = self
            .simple_cmd(&format!("UID SEARCH {criteria}"), IMAP_CMD_TIMEOUT)
            .await?;
        let mut uids = Vec::new();
        for line in lines {
            if let Some(rest) = line.strip_prefix("* SEARCH") {
                for tok in rest.split_whitespace() {
                    if let Ok(uid) = tok.parse::<u32>() {
                        if uid > 0 {
                            uids.push(uid);
                        }
                    }
                }
            }
        }
        uids.sort_unstable();
        uids.dedup();
        Ok(uids)
    }

    /// 批量拉取 UID 原始邮件（支持完整 RFC822 或极速仅拉取邮件头 `BODY.PEEK[HEADER]` 模式）
    async fn fetch_uid_batch(
        &mut self,
        batch: &[u32],
        headers_only: bool,
    ) -> Result<Vec<(u32, Vec<u8>)>, String> {
        if batch.is_empty() {
            return Ok(Vec::new());
        }
        static UID_RE: OnceLock<Regex> = OnceLock::new();
        static LIT_RE: OnceLock<Regex> = OnceLock::new();
        let uid_re = UID_RE.get_or_init(|| Regex::new(r"(?i)\bUID\s+(\d+)\b").unwrap());
        let lit_re = LIT_RE.get_or_init(|| Regex::new(r"\{(\d+)\}$").unwrap());

        let seq_set = batch
            .iter()
            .map(|u| u.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let tag = self.next_tag();
        let body_spec = if headers_only {
            "BODY.PEEK[HEADER]"
        } else {
            "BODY.PEEK[]"
        };
        self.conn
            .write_line(
                &format!("{tag} UID FETCH {seq_set} (UID {body_spec})"),
                IMAP_CMD_TIMEOUT,
            )
            .await?;

        let mut results = Vec::with_capacity(batch.len());
        loop {
            let line_bytes = self.conn.read_line_bytes(IMAP_CMD_TIMEOUT).await?;
            let line = String::from_utf8_lossy(&line_bytes);
            if let Some(rest) = line.strip_prefix(&format!("{tag} ")) {
                if rest.to_ascii_uppercase().starts_with("OK") {
                    break;
                }
                return Err(format!("UID FETCH 失败: {rest}"));
            }
            if line.starts_with("* ") && line.to_ascii_uppercase().contains("FETCH") {
                let mut found_uid = uid_re
                    .captures(&line)
                    .and_then(|c| c[1].parse::<u32>().ok())
                    .unwrap_or(0);
                if let Some(lc) = lit_re.captures(line.trim_end()) {
                    let lit_len: usize = lc[1].parse().unwrap_or(0);
                    const IMAP_STREAM_CORRUPT_LIMIT: usize = 512 * 1024 * 1024;
                    if lit_len > IMAP_STREAM_CORRUPT_LIMIT {
                        return Err(
                            "IMAP 邮件字面量长度超过 512 MiB 安全阈值，判定流损坏并断开连接"
                                .to_string(),
                        );
                    }
                    if lit_len > MAX_RAW_MESSAGE_SIZE {
                        self.conn
                            .drain_exact_bytes(lit_len, IMAP_CMD_TIMEOUT)
                            .await?;
                        let tail = self.conn.read_line(IMAP_CMD_TIMEOUT).await?;
                        if found_uid == 0 {
                            found_uid = uid_re
                                .captures(&tail)
                                .and_then(|c| c[1].parse::<u32>().ok())
                                .unwrap_or(0);
                        }
                        eprintln!(
                            "[MailDesk IMAP] 已排空并跳过单封超大附件邮件 (UID={}, 体积={:.2} MiB > 25 MiB 上限)",
                            found_uid,
                            lit_len as f64 / (1024.0 * 1024.0)
                        );
                        continue;
                    }
                    let raw = self.conn.read_exact_bytes(lit_len, IMAP_CMD_TIMEOUT).await?;
                    // 读取同一 FETCH 响应的尾部行（可能包含置后的 UID 字段，例如 `) UID 123)`）
                    let tail = self.conn.read_line(IMAP_CMD_TIMEOUT).await?;
                    if found_uid == 0 {
                        found_uid = uid_re
                            .captures(&tail)
                            .and_then(|c| c[1].parse::<u32>().ok())
                            .unwrap_or(0);
                    }
                    if found_uid > 0 {
                        results.push((found_uid, raw));
                    }
                }
            }
        }
        Ok(results)
    }

    async fn apply_post_action(
        &mut self,
        uid: u32,
        action: PostAction,
        target_folder: &str,
    ) -> Result<(), String> {
        match action {
            PostAction::None => Ok(()),
            PostAction::MarkRead => {
                self.simple_cmd(
                    &format!("UID STORE {uid} +FLAGS.SILENT (\\Seen)"),
                    IMAP_CMD_TIMEOUT,
                )
                .await?;
                Ok(())
            }
            PostAction::Move => {
                let wire_target = ensure_imap_wire_folder(target_folder);
                self.simple_cmd(
                    &format!("UID COPY {uid} {}", imap_quote(&wire_target)),
                    IMAP_CMD_TIMEOUT,
                )
                .await?;
                self.simple_cmd(
                    &format!("UID STORE {uid} +FLAGS.SILENT (\\Deleted)"),
                    IMAP_CMD_TIMEOUT,
                )
                .await?;
                let _ = self.simple_cmd("EXPUNGE", IMAP_CMD_TIMEOUT).await;
                Ok(())
            }
            PostAction::Delete => {
                self.simple_cmd(
                    &format!("UID STORE {uid} +FLAGS.SILENT (\\Deleted)"),
                    IMAP_CMD_TIMEOUT,
                )
                .await?;
                let _ = self.simple_cmd("EXPUNGE", IMAP_CMD_TIMEOUT).await;
                Ok(())
            }
        }
    }

    async fn move_uid_to_inbox(&mut self, uid: u32) -> Result<(), String> {
        if self
            .simple_cmd(&format!("UID MOVE {uid} \"INBOX\""), IMAP_CMD_TIMEOUT)
            .await
            .is_ok()
        {
            return Ok(());
        }
        self.simple_cmd(&format!("UID COPY {uid} \"INBOX\""), IMAP_CMD_TIMEOUT)
            .await?;
        let _ = self
            .simple_cmd(
                &format!("UID STORE {uid} +FLAGS.SILENT (\\Deleted)"),
                IMAP_CMD_TIMEOUT,
            )
            .await;
        let _ = self.simple_cmd("EXPUNGE", IMAP_CMD_TIMEOUT).await;
        Ok(())
    }

    async fn logout(mut self) {
        let _ = self.simple_cmd("LOGOUT", Duration::from_secs(5)).await;
    }
}

pub async fn test_imap_connection(
    account: &EmailAccount,
    proxy: Option<&ProxyConfig>,
) -> Result<String, String> {
    match ImapSession::connect(account, proxy).await {
        Ok(session) => {
            session.logout().await;
            Ok("IMAP 连接成功".to_string())
        }
        Err(e) => {
            let is_timeout = e.contains("超时") || e.to_ascii_lowercase().contains("timeout");
            if is_timeout {
                let session = ImapSession::connect(account, proxy).await?;
                session.logout().await;
                return Ok("IMAP 连接成功".to_string());
            }
            Err(e)
        }
    }
}

/// 在远端 IMAP 服务器上按文件夹批量标记 `\Deleted` 并执行 `EXPUNGE` 永久删除原邮件
pub async fn delete_remote_imap_messages(
    account: &EmailAccount,
    folder_to_uids: &std::collections::HashMap<String, Vec<u32>>,
    proxy: Option<&ProxyConfig>,
) -> Result<usize, String> {
    if folder_to_uids.is_empty() {
        return Ok(0);
    }
    let mut session = ImapSession::connect(account, proxy).await?;
    let server_folders = session.list_folders().await.unwrap_or_default();
    let mut deleted_count = 0usize;

    for (folder_label, uids) in folder_to_uids {
        if uids.is_empty() {
            continue;
        }
        let resolved_raw = server_folders
            .iter()
            .find(|f| {
                f.name.eq_ignore_ascii_case(folder_label)
                    || f.display_name.eq_ignore_ascii_case(folder_label)
            })
            .map(|f| f.name.clone())
            .unwrap_or_else(|| folder_label.clone());

        if session.select_folder(&resolved_raw, false).await.is_err() {
            continue;
        }
        for chunk in uids.chunks(100) {
            let uid_set = chunk
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(",");
            if session
                .simple_cmd(
                    &format!("UID STORE {uid_set} +FLAGS.SILENT (\\Deleted)"),
                    IMAP_CMD_TIMEOUT,
                )
                .await
                .is_ok()
            {
                deleted_count += chunk.len();
            }
        }
        let _ = session.simple_cmd("EXPUNGE", IMAP_CMD_TIMEOUT).await;
    }

    session.logout().await;
    Ok(deleted_count)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImapIdleSignal {
    NewMail,
    Heartbeat,
    Stopped,
}

/// 建立带高水位游标对账的 IMAP IDLE 实时推送监听长连接：
/// - 建连 EXAMINE INBOX 后与已知 `(uidvalidity, max_uid)` 游标对账，弥补断线/休眠/切网窗口期到达的新邮件；
/// - 当服务端无新分配 UID 时零开销直入 IDLE（9 分钟心跳保活）；若增量区间邮件已被 EXPUNGE 则推进观测游标防死循环。
pub async fn wait_imap_idle_signal_with_cursor(
    account: &EmailAccount,
    proxy: Option<&ProxyConfig>,
    known_inbox_cursor: Option<(u32, u32)>,
    mut stop_rx: tokio::sync::watch::Receiver<bool>,
) -> Result<(ImapIdleSignal, Option<(u32, u32)>), String> {
    if *stop_rx.borrow() {
        return Ok((ImapIdleSignal::Stopped, known_inbox_cursor));
    }
    let mut session = ImapSession::connect(account, proxy).await?;
    let sel = session.select_folder_status("INBOX", true).await?;
    let mut observed_cursor = known_inbox_cursor.or_else(|| {
        (sel.uidvalidity > 0 && sel.uidnext > 0)
            .then(|| (sel.uidvalidity, sel.uidnext.saturating_sub(1)))
    });

    if let Some((known_uv, known_max_uid)) = known_inbox_cursor.filter(|&(uv, _)| uv > 0) {
        if sel.uidvalidity > 0 && sel.uidvalidity != known_uv {
            if sel.exists > 0 {
                let m = session
                    .uid_search("ALL")
                    .await?
                    .into_iter()
                    .max()
                    .unwrap_or(1)
                    .max(1);
                session.logout().await;
                return Ok((ImapIdleSignal::NewMail, Some((sel.uidvalidity, m))));
            }
            observed_cursor = Some((sel.uidvalidity, sel.uidnext.saturating_sub(1)));
        } else if sel.uidvalidity == known_uv {
            if sel.uidnext > 0 && sel.uidnext <= known_max_uid.saturating_add(1) {
                // 零开销快路径：断线重连期间没有任何新分配的 UID，直接进入 IDLE
                observed_cursor = Some((known_uv, known_max_uid));
            } else {
                let start_uid = known_max_uid.saturating_add(1);
                let searched = session
                    .uid_search(&format!("UID {start_uid}:4294967295"))
                    .await?;
                if let Some(probed_max) =
                    searched.into_iter().filter(|&u| u > known_max_uid).max()
                {
                    session.logout().await;
                    return Ok((ImapIdleSignal::NewMail, Some((sel.uidvalidity, probed_max))));
                }
                // 过滤后为空（例如断线期间新信已被其他端彻底 EXPUNGE），推进高水位游标以防重复触发 UID SEARCH
                observed_cursor = Some((
                    sel.uidvalidity,
                    known_max_uid.max(sel.uidnext.saturating_sub(1)),
                ));
            }
        }
    }

    session.seq += 1;
    let tag = format!("A{:04}", session.seq);
    session
        .conn
        .write_line(&format!("{tag} IDLE"), CONNECT_TIMEOUT)
        .await?;

    let mut immediate_new_mail = false;
    let entered_idle = loop {
        let line = session.conn.read_line(CONNECT_TIMEOUT).await?;
        if line.starts_with('+') {
            break true;
        }
        let up = line.to_ascii_uppercase();
        if up.starts_with("* ") && (up.contains(" EXISTS") || up.contains(" RECENT")) {
            immediate_new_mail = true;
            continue;
        }
        if let Some(rest) = line.strip_prefix(&format!("{tag} ")) {
            let rest_up = rest.trim_start().to_ascii_uppercase();
            if rest_up.starts_with("BAD") || rest_up.starts_with("NO") {
                break false;
            }
            session.logout().await;
            let sig = if immediate_new_mail {
                ImapIdleSignal::NewMail
            } else {
                ImapIdleSignal::Heartbeat
            };
            return Ok((sig, observed_cursor));
        }
    };

    if entered_idle {
        // 若在收到 `+` 延续响应前已收到 `* ... EXISTS / RECENT`，立即发送 DONE 结束 IDLE 并返回 NewMail
        let signal = if immediate_new_mail {
            ImapIdleSignal::NewMail
        } else {
            // 标准 RFC 2177 IMAP IDLE 推送等待（9 分钟心跳重刷提升 NAT 穿透保活灵敏度，新邮件到达 <1s 立即唤醒）
            loop {
                tokio::select! {
                    biased;
                    _ = stop_rx.changed() => {
                        if *stop_rx.borrow() {
                            break ImapIdleSignal::Stopped;
                        }
                    }
                    res = session.conn.read_line(IMAP_IDLE_HEARTBEAT_TIMEOUT) => {
                        match res {
                            Ok(line) => {
                                let up = line.to_ascii_uppercase();
                                if up.starts_with("* ") && (up.contains(" EXISTS") || up.contains(" RECENT")) {
                                    break ImapIdleSignal::NewMail;
                                }
                                if line.starts_with(&tag) {
                                    break ImapIdleSignal::Heartbeat;
                                }
                            }
                            Err(e) if e.contains("超时") => {
                                break ImapIdleSignal::Heartbeat;
                            }
                            Err(e) => {
                                return Err(e);
                            }
                        }
                    }
                }
            }
        };

        let _ = session.conn.write_line("DONE", Duration::from_secs(5)).await;
        for _ in 0..8 {
            match session.conn.read_line(Duration::from_secs(3)).await {
                Ok(l) if l.starts_with(&tag) => break,
                Ok(_) => continue,
                Err(_) => break,
            }
        }
        session.logout().await;
        return Ok((signal, observed_cursor));
    }

    // 服务端不支持 IDLE：在同一长连接上每 18 秒发送一次 NOOP 检查 EXISTS 变化
    for _ in 0..15 {
        tokio::select! {
            biased;
            _ = stop_rx.changed() => {
                if *stop_rx.borrow() {
                    session.logout().await;
                    return Ok((ImapIdleSignal::Stopped, observed_cursor));
                }
            }
            _ = tokio::time::sleep(Duration::from_secs(18)) => {}
        }
        let lines = session.simple_cmd("NOOP", CONNECT_TIMEOUT).await?;
        if lines.iter().any(|l| {
            let up = l.to_ascii_uppercase();
            up.starts_with("* ") && (up.contains(" EXISTS") || up.contains(" RECENT"))
        }) {
            session.logout().await;
            return Ok((ImapIdleSignal::NewMail, observed_cursor));
        }
    }

    session.logout().await;
    Ok((ImapIdleSignal::Heartbeat, observed_cursor))
}

/// 建立 IMAP IDLE 实时推送监听长连接（向后兼容无游标包装）
pub async fn wait_imap_idle_signal(
    account: &EmailAccount,
    proxy: Option<&ProxyConfig>,
    stop_rx: tokio::sync::watch::Receiver<bool>,
) -> Result<ImapIdleSignal, String> {
    wait_imap_idle_signal_with_cursor(account, proxy, None, stop_rx)
        .await
        .map(|(sig, _)| sig)
}

pub async fn fetch_imap_account(
    db: &Database,
    account: &EmailAccount,
    request: &FetchRequest,
    known_ids: &HashSet<(String, String)>,
    proxy: Option<&ProxyConfig>,
) -> Result<Vec<ParsedMailMessage>, String> {
    let attempts = if request.post_action == PostAction::None {
        2
    } else {
        1
    };
    let mut last_err = String::new();
    for attempt in 0..attempts {
        match fetch_imap_once(db, account, request, known_ids, proxy).await {
            Ok(msgs) => return Ok(msgs),
            Err(e) => {
                let is_timeout = e.contains("超时") || e.to_lowercase().contains("timeout");
                if is_timeout && attempt + 1 < attempts {
                    last_err = format!("{e}，自动重试后仍未完成");
                    continue;
                }
                return Err(if last_err.is_empty() { e } else { last_err });
            }
        }
    }
    Err(last_err)
}

/// 生成 RFC 3501 标准英文月份 IMAP SINCE 日期（例如 `21-Dec-2026`，不受操作系统本地语言影响）
pub(crate) fn format_imap_since_date(recent_days: u32) -> String {
    use chrono::Datelike;
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let dt = (Utc::now() - chrono::Duration::days(i64::from(recent_days.clamp(1, 3650)))).date_naive();
    let m = MONTHS[(dt.month0() as usize).min(11)];
    format!("{:02}-{m}-{}", dt.day(), dt.year())
}

async fn fetch_imap_once(
    db: &Database,
    account: &EmailAccount,
    request: &FetchRequest,
    known_ids: &HashSet<(String, String)>,
    proxy: Option<&ProxyConfig>,
) -> Result<Vec<ParsedMailMessage>, String> {
    let account_id = account.account_id.unwrap_or(0);
    let mut session = ImapSession::connect(account, proxy).await?;
    let base_names = if request.folders.is_empty() {
        vec!["INBOX".to_string()]
    } else {
        request.folders.clone()
    };
    let need_server_folders = request.include_special_folders
        || request.include_sent_folders
        || base_names
            .iter()
            .any(|f| !f.trim().eq_ignore_ascii_case("INBOX"));
    let server_folders = if need_server_folders {
        session.list_folders().await.unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut target_folders: Vec<(String, String)> = Vec::new();
    for raw in base_names {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let wire_candidate = ensure_imap_wire_folder(trimmed);
        let (resolved_raw, resolved_disp) = if trimmed.eq_ignore_ascii_case("INBOX") {
            ("INBOX".to_string(), "INBOX".to_string())
        } else if let Some(found) = server_folders.iter().find(|f| {
            f.name.eq_ignore_ascii_case(trimmed)
                || f.display_name.eq_ignore_ascii_case(trimmed)
                || f.name.eq_ignore_ascii_case(&wire_candidate)
        }) {
            (found.name.clone(), found.display_name.clone())
        } else {
            let disp = decode_imap_utf7(&wire_candidate);
            (wire_candidate, disp)
        };
        if !target_folders.iter().any(|(r, d)| {
            r.eq_ignore_ascii_case(&resolved_raw) || d.eq_ignore_ascii_case(&resolved_disp)
        }) {
            target_folders.push((resolved_raw, resolved_disp));
        }
    }
    if target_folders.is_empty() {
        target_folders.push(("INBOX".to_string(), "INBOX".to_string()));
    }

    if request.include_special_folders || request.include_sent_folders {
        for f in server_folders {
            let want = (request.include_special_folders && is_special_folder(&f))
                || (request.include_sent_folders && is_sent_folder(&f));
            if want
                && !target_folders.iter().any(|(raw, disp)| {
                    raw.eq_ignore_ascii_case(&f.name)
                        || disp.eq_ignore_ascii_case(&f.display_name)
                })
            {
                target_folders.push((f.name, f.display_name));
            }
        }
    }

    let unlimited = request.max_messages == 0;
    let base_readonly = request.post_action == PostAction::None;
    let mut collected = Vec::new();

    for (raw_folder, display_folder) in target_folders {
        // 每个文件夹独立享有 max_messages 配额，避免 INBOX 邮件多时把垃圾箱和已发送配额耗尽
        let mut folder_remaining = request.max_messages;
        let is_junk_dir =
            is_true_junk_folder_name(&display_folder) || is_true_junk_folder_name(&raw_folder);
        let folder_readonly = base_readonly && !(request.rescue_junk_to_inbox && is_junk_dir);
        let Ok(uidvalidity) = session.select_folder(&raw_folder, folder_readonly).await else {
            continue;
        };

        let (stored_uv, stored_max_uid) = if account_id > 0 {
            db.get_folder_sync_state(account_id, &raw_folder)
                .unwrap_or((0, 0))
        } else {
            (0, 0)
        };
        let uv_changed =
            account_id > 0 && stored_uv > 0 && uidvalidity > 0 && uidvalidity != stored_uv;
        if uv_changed {
            let _ = db.clear_folder_uid_tombstones(account_id, &raw_folder, &display_folder);
        }
        let effective_stored_max_uid = if uv_changed { 0 } else { stored_max_uid };

        // UIDVALIDITY 一致时仅向服务端检索 > max_uid 的新邮件（O(1) 增量带宽），并可叠加 SINCE 最近 N 天过滤
        let has_inc_uid =
            uidvalidity > 0 && uidvalidity == stored_uv && effective_stored_max_uid > 0;
        let search_criteria = match (has_inc_uid, request.recent_days > 0) {
            (true, true) => format!(
                "UID {}:* SINCE {}",
                effective_stored_max_uid + 1,
                format_imap_since_date(request.recent_days)
            ),
            (true, false) => format!("UID {}:*", effective_stored_max_uid + 1),
            (false, true) => format!("SINCE {}", format_imap_since_date(request.recent_days)),
            (false, false) => "ALL".to_string(),
        };

        let Ok(all_uids) = session.uid_search(&search_criteria).await else {
            continue;
        };
        let highest_seen = all_uids.last().copied().unwrap_or(effective_stored_max_uid);

        let raw_lower = raw_folder.to_lowercase();
        let disp_lower = display_folder.to_lowercase();
        let mut candidate_uids: Vec<u32> = all_uids
            .into_iter()
            .filter(|u| {
                if uv_changed {
                    // UIDVALIDITY 已重置为新周期，不可沿用旧周期数字 UID 缓存或旧墓碑过滤新邮件
                    return true;
                }
                let uid_str = u.to_string();
                !(uidvalidity == stored_uv
                    && *u <= effective_stored_max_uid
                    && effective_stored_max_uid > 0)
                    && !known_ids.contains(&(raw_lower.clone(), uid_str.clone()))
                    && !known_ids.contains(&(disp_lower.clone(), uid_str))
            })
            .collect();

        if !unlimited && candidate_uids.len() > folder_remaining {
            candidate_uids = candidate_uids[candidate_uids.len() - folder_remaining..].to_vec();
        }
        // 最新邮件优先
        candidate_uids.reverse();

        for batch in candidate_uids.chunks(IMAP_BATCH_SIZE) {
            let mut fetched_pairs = session.fetch_uid_batch(batch, request.headers_only).await?;
            // 按批次内倒序保持最新优先
            fetched_pairs.sort_by(|a, b| b.0.cmp(&a.0));

            for (uid, raw) in fetched_pairs {
                let Ok(mut msg) = parse_raw_email(
                    &raw,
                    &display_folder,
                    &request.keywords,
                    &request.custom_pattern,
                    request.include_raw,
                ) else {
                    continue;
                };
                msg.transport_id = uid.to_string();
                if request.rescue_junk_to_inbox && is_junk_dir {
                    if session.move_uid_to_inbox(uid).await.is_ok() {
                        msg.folder = "INBOX".to_string();
                        // IMAP MOVE 会在 INBOX 生成新 UID，清空旧垃圾箱 UID 以便后续 INBOX 同步无冲突覆写新 UID
                        msg.transport_id.clear();
                    }
                } else if !msg.matched_values.is_empty()
                    && request.post_action != PostAction::None
                    && request.confirmed_actions
                {
                    let _ = session
                        .apply_post_action(uid, request.post_action, &request.action_target_folder)
                        .await;
                }
                collected.push(msg);
                if !unlimited {
                    folder_remaining = folder_remaining.saturating_sub(1);
                    if folder_remaining == 0 {
                        break;
                    }
                }
            }
            if !unlimited && folder_remaining == 0 {
                break;
            }
        }

        // 开启极速仅信头模式 (`headers_only`) 时不推进持久化 max_uid，确保用户关闭仅信头模式后可自动补拉历史邮件正文与附件
        if !request.headers_only
            && account_id > 0
            && uidvalidity > 0
            && (uv_changed || highest_seen >= effective_stored_max_uid)
        {
            let _ = db.save_folder_sync_state(account_id, &raw_folder, uidvalidity, highest_seen);
        }
    }

    session.logout().await;
    Ok(collected)
}

/// 自定义域名 IMAP 服务器探测：依次尝试 imap/mail × 993(SSL)/143(STARTTLS)，单次超时 8 秒
pub async fn discover_custom_imap(
    account: &EmailAccount,
    proxy: Option<&ProxyConfig>,
) -> Result<(String, u16, SecurityMode), String> {
    if account.secret.trim().is_empty() {
        return Err("探测服务器前请先提供邮箱密码或授权码".to_string());
    }
    let domain = account
        .email
        .rsplit_once('@')
        .map(|(_, d)| d.trim().to_lowercase())
        .filter(|d| d.contains('.'))
        .ok_or_else(|| "邮箱域名格式无效".to_string())?;

    let mut candidates: Vec<(String, u16, SecurityMode)> = Vec::new();
    if let Some((mx_preset, _)) =
        crate::providers::resolve_provider_via_dns_mx(&domain, proxy).await
    {
        candidates.push((
            mx_preset.imap_host.to_string(),
            mx_preset.imap_port,
            mx_preset.imap_security,
        ));
    }
    for cand in [
        (format!("imap.{domain}"), 993u16, SecurityMode::Ssl),
        (format!("imap.{domain}"), 143u16, SecurityMode::Starttls),
        (format!("mail.{domain}"), 993u16, SecurityMode::Ssl),
        (format!("mail.{domain}"), 143u16, SecurityMode::Starttls),
    ] {
        if !candidates.iter().any(|c| c.0 == cand.0 && c.1 == cand.1) {
            candidates.push(cand);
        }
    }

    let probe_timeout = Duration::from_secs(8);
    for (host, port, sec) in candidates {
        let mut probe_acc = account.clone();
        probe_acc.host = host.clone();
        probe_acc.port = port;
        probe_acc.security = sec;

        let res = timeout(probe_timeout, ImapSession::connect(&probe_acc, proxy)).await;
        if let Ok(Ok(sess)) = res {
            sess.logout().await;
            return Ok((host, port, sec));
        }
    }
    Err("未能探测到可用的 IMAP 服务器配置，请手动填写服务器与端口".to_string())
}

// ======================== POP3 协议客户端 ========================

pub fn ensure_pop3_supported_for_account(account: &EmailAccount) -> Result<(), String> {
    let email_low = account.email.trim().to_ascii_lowercase();
    let host_low = account.host.trim().to_ascii_lowercase();
    let prov_low = account.provider.trim().to_ascii_lowercase();
    let is_icloud = prov_low == "icloud"
        || email_low.ends_with("@icloud.com")
        || email_low.ends_with("@me.com")
        || email_low.ends_with("@mac.com")
        || host_low.ends_with("mail.me.com")
        || host_low.ends_with(".icloud.com");
    if is_icloud {
        return Err("iCloud 官方不支持 POP3，请改用 IMAP (imap.mail.me.com:993)".to_string());
    }
    Ok(())
}

/// 极速 POP3 仅握手鉴权测活（仅执行 TLS/STLS + USER/PASS + QUIT，零邮件列表与零正文下载）
pub async fn test_pop3_connection(
    account: &EmailAccount,
    proxy: Option<&ProxyConfig>,
) -> Result<String, String> {
    ensure_pop3_supported_for_account(account)?;
    let stream = connect_mail_stream(
        &account.host,
        account.port,
        account.security,
        proxy,
        CONNECT_TIMEOUT,
    )
    .await?;
    let mut conn = ProtoConn::new(stream);
    let banner = conn.read_line(CONNECT_TIMEOUT).await?;
    if !banner.starts_with("+OK") {
        return Err(format!("POP3 服务器拒绝连接: {banner}"));
    }
    if account.security == SecurityMode::Starttls {
        conn.write_line("STLS", CONNECT_TIMEOUT).await?;
        let stls_resp = conn.read_line(CONNECT_TIMEOUT).await?;
        if !stls_resp.starts_with("+OK") {
            return Err(format!("POP3 STLS 升级失败: {stls_resp}"));
        }
        conn.upgrade_tls(&account.host, CONNECT_TIMEOUT).await?;
    }
    let user = if account.username.trim().is_empty() {
        account.email.as_str()
    } else {
        account.username.as_str()
    };
    conn.write_line(&format!("USER {user}"), CONNECT_TIMEOUT)
        .await?;
    let u_resp = conn.read_line(CONNECT_TIMEOUT).await?;
    if !u_resp.starts_with("+OK") {
        return Err(format!("POP3 用户名被拒绝: {u_resp}"));
    }
    conn.write_line(&format!("PASS {}", account.secret), CONNECT_TIMEOUT)
        .await?;
    let p_resp = conn.read_line(CONNECT_TIMEOUT).await?;
    if !p_resp.starts_with("+OK") {
        return Err(format!("POP3 密码鉴权失败: {p_resp}"));
    }
    let _ = conn.write_line("QUIT", Duration::from_secs(3)).await;
    Ok("POP3 鉴权存活".to_string())
}

pub async fn fetch_pop3_account(
    account: &EmailAccount,
    request: &FetchRequest,
    known_ids: &HashSet<(String, String)>,
    proxy: Option<&ProxyConfig>,
) -> Result<Vec<ParsedMailMessage>, String> {
    ensure_pop3_supported_for_account(account)?;
    let stream = connect_mail_stream(
        &account.host,
        account.port,
        account.security,
        proxy,
        CONNECT_TIMEOUT,
    )
    .await?;
    let mut conn = ProtoConn::new(stream);
    let banner = conn.read_line(CONNECT_TIMEOUT).await?;
    if !banner.starts_with("+OK") {
        return Err(format!("POP3 服务器拒绝连接: {banner}"));
    }

    if account.security == SecurityMode::Starttls {
        conn.write_line("STLS", CONNECT_TIMEOUT).await?;
        let stls_resp = conn.read_line(CONNECT_TIMEOUT).await?;
        if !stls_resp.starts_with("+OK") {
            return Err(format!("POP3 STLS 升级失败: {stls_resp}"));
        }
        conn.upgrade_tls(&account.host, CONNECT_TIMEOUT).await?;
    }

    let user = if account.username.trim().is_empty() {
        account.email.as_str()
    } else {
        account.username.as_str()
    };
    conn.write_line(&format!("USER {user}"), CONNECT_TIMEOUT)
        .await?;
    let u_resp = conn.read_line(CONNECT_TIMEOUT).await?;
    if !u_resp.starts_with("+OK") {
        return Err(format!("POP3 用户名被拒绝: {u_resp}"));
    }
    conn.write_line(&format!("PASS {}", account.secret), CONNECT_TIMEOUT)
        .await?;
    let p_resp = conn.read_line(CONNECT_TIMEOUT).await?;
    if !p_resp.starts_with("+OK") {
        return Err(format!("POP3 密码鉴权失败: {p_resp}"));
    }

    conn.write_line("STAT", CONNECT_TIMEOUT).await?;
    let stat_line = conn.read_line(CONNECT_TIMEOUT).await?;
    if !stat_line.starts_with("+OK") {
        return Err(format!("POP3 STAT 失败: {stat_line}"));
    }
    let count: usize = stat_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if count == 0 {
        let _ = conn.write_line("QUIT", Duration::from_secs(5)).await;
        return Ok(Vec::new());
    }

    // 优先执行 UIDL 获取持久邮件标识
    let mut items: Vec<(usize, String)> = Vec::new();
    conn.write_line("UIDL", IMAP_CMD_TIMEOUT).await?;
    let uidl_head = conn.read_line(IMAP_CMD_TIMEOUT).await?;
    if uidl_head.starts_with("+OK") {
        loop {
            let line = conn.read_line(IMAP_CMD_TIMEOUT).await?;
            if line == "." {
                break;
            }
            let mut sp = line.split_whitespace();
            if let (Some(num_s), Some(uidl_s)) = (sp.next(), sp.next()) {
                if let Ok(num) = num_s.parse::<usize>() {
                    items.push((num, uidl_s.to_string()));
                }
            }
        }
    } else {
        items = (1..=count).map(|n| (n, n.to_string())).collect();
    }

    items.reverse(); // 最新优先
    let unlimited = request.max_messages == 0;
    let mut candidates: Vec<(usize, String)> = items
        .into_iter()
        .filter(|(_, tid)| !known_ids.contains(&("inbox".to_string(), tid.clone())))
        .collect();
    if !unlimited && candidates.len() > request.max_messages {
        candidates.truncate(request.max_messages);
    }

    let cutoff_opt = if request.recent_days > 0 {
        Some(Utc::now() - chrono::Duration::days(i64::from(request.recent_days.clamp(1, 3650))))
    } else {
        None
    };
    const POP3_DRAIN_SAFETY_CAP: usize = 512 * 1024 * 1024;
    let mut consecutive_older = 0usize;
    let mut abort_session = false;
    let mut out = Vec::with_capacity(candidates.len());
    for (msg_num, tid) in candidates {
        let fetch_cmd = if request.headers_only {
            format!("TOP {msg_num} 16")
        } else {
            format!("RETR {msg_num}")
        };
        conn.write_line(&fetch_cmd, IMAP_CMD_TIMEOUT).await?;
        let mut head = conn.read_line(IMAP_CMD_TIMEOUT).await?;
        if !head.starts_with("+OK") && request.headers_only {
            // 部分精简 POP3 服务端不支持 TOP，优雅回退至 RETR
            conn.write_line(&format!("RETR {msg_num}"), IMAP_CMD_TIMEOUT)
                .await?;
            head = conn.read_line(IMAP_CMD_TIMEOUT).await?;
        }
        if !head.starts_with("+OK") {
            continue;
        }
        let mut raw_eml = Vec::with_capacity(16384);
        let mut oversized = false;
        let mut drained_bytes = 0usize;
        loop {
            let line = conn.read_line_bytes(IMAP_CMD_TIMEOUT).await?;
            if line == b"." {
                break;
            }
            if oversized {
                drained_bytes = drained_bytes.saturating_add(line.len() + 2);
                if drained_bytes > POP3_DRAIN_SAFETY_CAP {
                    // 服务端异常输出超过 512 MiB 仍未返回终止点号，主动断开以防死循环与流错位
                    abort_session = true;
                    break;
                }
                continue;
            }
            let unstuffed = line.strip_prefix(b".").unwrap_or(&line);
            if raw_eml.len() + unstuffed.len() + 2 > MAX_RAW_MESSAGE_SIZE {
                oversized = true;
                drained_bytes = raw_eml.len().saturating_add(line.len() + 2);
                raw_eml.clear();
                raw_eml.shrink_to_fit();
                continue;
            }
            raw_eml.extend_from_slice(unstuffed);
            raw_eml.extend_from_slice(b"\r\n");
        }
        if abort_session {
            break;
        }
        if oversized {
            continue;
        }
        if let Ok(mut parsed) = parse_raw_email(
            &raw_eml,
            "INBOX",
            &request.keywords,
            &request.custom_pattern,
            request.include_raw,
        ) {
            if let (Some(cutoff), Some(ref r_str)) = (cutoff_opt, parsed.received_at.as_ref()) {
                if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(r_str) {
                    if dt.with_timezone(&Utc) < cutoff {
                        consecutive_older += 1;
                        if consecutive_older >= 4 {
                            break;
                        }
                        continue;
                    }
                }
            }
            consecutive_older = 0;
            parsed.transport_id = tid;
            if !parsed.matched_values.is_empty()
                && request.post_action == PostAction::Delete
                && request.confirmed_actions
            {
                let _ = conn
                    .write_line(&format!("DELE {msg_num}"), CONNECT_TIMEOUT)
                    .await;
                let _ = conn.read_line(CONNECT_TIMEOUT).await;
            }
            out.push(parsed);
        }
    }

    if !abort_session {
        let _ = conn.write_line("QUIT", Duration::from_secs(5)).await;
        let _ = conn.read_line(Duration::from_secs(5)).await;
    }
    Ok(out)
}

/// 在远端 POP3 服务器上按持久 `UIDL` 匹配邮件编号并执行 `DELE` + `QUIT` 提交删除
pub async fn delete_remote_pop3_messages(
    account: &EmailAccount,
    target_uidls: &HashSet<String>,
    proxy: Option<&ProxyConfig>,
) -> Result<usize, String> {
    ensure_pop3_supported_for_account(account)?;
    if target_uidls.is_empty() {
        return Ok(0);
    }
    let stream = connect_mail_stream(
        &account.host,
        account.port,
        account.security,
        proxy,
        CONNECT_TIMEOUT,
    )
    .await?;
    let mut conn = ProtoConn::new(stream);
    let banner = conn.read_line(CONNECT_TIMEOUT).await?;
    if !banner.starts_with("+OK") {
        return Err(format!("POP3 服务器拒绝连接: {banner}"));
    }
    if account.security == SecurityMode::Starttls {
        conn.write_line("STLS", CONNECT_TIMEOUT).await?;
        let stls_resp = conn.read_line(CONNECT_TIMEOUT).await?;
        if !stls_resp.starts_with("+OK") {
            return Err(format!("POP3 STLS 升级失败: {stls_resp}"));
        }
        conn.upgrade_tls(&account.host, CONNECT_TIMEOUT).await?;
    }
    let user = if account.username.trim().is_empty() {
        account.email.as_str()
    } else {
        account.username.as_str()
    };
    conn.write_line(&format!("USER {user}"), CONNECT_TIMEOUT)
        .await?;
    let u_resp = conn.read_line(CONNECT_TIMEOUT).await?;
    if !u_resp.starts_with("+OK") {
        return Err(format!("POP3 用户名被拒绝: {u_resp}"));
    }
    conn.write_line(&format!("PASS {}", account.secret), CONNECT_TIMEOUT)
        .await?;
    let p_resp = conn.read_line(CONNECT_TIMEOUT).await?;
    if !p_resp.starts_with("+OK") {
        return Err(format!("POP3 密码鉴权失败: {p_resp}"));
    }

    conn.write_line("STAT", CONNECT_TIMEOUT).await?;
    let stat_line = conn.read_line(CONNECT_TIMEOUT).await?;
    if !stat_line.starts_with("+OK") {
        return Err(format!("POP3 STAT 失败: {stat_line}"));
    }
    let count: usize = stat_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if count == 0 {
        let _ = conn.write_line("QUIT", Duration::from_secs(5)).await;
        return Ok(0);
    }

    let mut items: Vec<(usize, String)> = Vec::new();
    conn.write_line("UIDL", IMAP_CMD_TIMEOUT).await?;
    let uidl_head = conn.read_line(IMAP_CMD_TIMEOUT).await?;
    if uidl_head.starts_with("+OK") {
        loop {
            let line = conn.read_line(IMAP_CMD_TIMEOUT).await?;
            if line == "." {
                break;
            }
            let mut sp = line.split_whitespace();
            if let (Some(num_s), Some(uidl_s)) = (sp.next(), sp.next()) {
                if let Ok(num) = num_s.parse::<usize>() {
                    items.push((num, uidl_s.to_string()));
                }
            }
        }
    } else {
        items = (1..=count).map(|n| (n, n.to_string())).collect();
    }

    let mut deleted = 0usize;
    for (msg_num, uidl) in items {
        if target_uidls.contains(&uidl) {
            conn.write_line(&format!("DELE {msg_num}"), CONNECT_TIMEOUT)
                .await?;
            let resp = conn.read_line(CONNECT_TIMEOUT).await?;
            if resp.starts_with("+OK") {
                deleted += 1;
            }
        }
    }

    conn.write_line("QUIT", Duration::from_secs(5)).await?;
    let _ = conn.read_line(Duration::from_secs(5)).await;
    Ok(deleted)
}

// ======================== SMTP 发信、自检与 EML 转发 ========================

pub struct ValidatedDraft {
    pub recipients: Vec<String>,
    pub raw_mime: Vec<u8>,
}

/// 清洗收发件人外层 `<...>` 或 `"Display Name" <user@example.com>` 包装，提取纯净裸邮箱地址
pub fn normalize_bare_email_addr(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let extracted = if let Some((_, inside)) = trimmed.rsplit_once('<') {
        inside.split('>').next().unwrap_or(inside)
    } else {
        trimmed
    };
    extracted
        .trim()
        .trim_matches(|c: char| c == '<' || c == '>' || c == '"' || c == '\'')
        .trim()
        .to_lowercase()
}

pub fn validate_and_build_mime(
    from_email: &str,
    draft: &OutgoingDraft,
) -> Result<ValidatedDraft, (SendStatus, String)> {
    let clean_from = normalize_bare_email_addr(from_email);
    if clean_from.is_empty()
        || clean_from.len() > 320
        || clean_from.chars().any(|c| c.is_whitespace() || c.is_control())
        || !clean_from.contains('@')
    {
        return Err((
            SendStatus::ValidationError,
            format!("发件人地址格式无效: {from_email}"),
        ));
    }
    if draft.subject.contains('\r') || draft.subject.contains('\n') || draft.subject.chars().count() > 998
    {
        return Err((
            SendStatus::ValidationError,
            "邮件主题不能包含换行且长度不能超过 998 字符".to_string(),
        ));
    }
    let body_chars = draft.text_body.chars().count() + draft.html_body.chars().count();
    if draft.text_body.trim().is_empty() && draft.html_body.trim().is_empty() {
        return Err((SendStatus::ValidationError, "邮件正文不能为空".to_string()));
    }
    if body_chars > 2_000_000 {
        return Err((
            SendStatus::ValidationError,
            "邮件正文不能超过 200 万字符".to_string(),
        ));
    }
    if draft.attachments.len() > 20 {
        return Err((
            SendStatus::ValidationError,
            "单封邮件最多添加 20 个附件".to_string(),
        ));
    }

    let mut seen_rcpt = HashSet::new();
    let mut clean_to = Vec::new();
    let mut clean_cc = Vec::new();
    let mut all_rcpts = Vec::new();

    for (src, bucket) in [
        (&draft.to, Some(&mut clean_to)),
        (&draft.cc, Some(&mut clean_cc)),
        (&draft.bcc, None),
    ] {
        let mut temp_vec = Vec::new();
        let target_vec = bucket.unwrap_or(&mut temp_vec);
        for raw_addr in src {
            if raw_addr.trim().is_empty() {
                continue;
            }
            let addr = normalize_bare_email_addr(raw_addr);
            if addr.is_empty()
                || addr.len() > 320
                || addr.chars().any(|c| c.is_whitespace() || c.is_control())
                || !addr.contains('@')
            {
                return Err((
                    SendStatus::ValidationError,
                    format!("收件人地址格式无效: {raw_addr}"),
                ));
            }
            if seen_rcpt.insert(addr.clone()) {
                target_vec.push(addr.clone());
                all_rcpts.push(addr);
            }
        }
    }
    if all_rcpts.is_empty() || all_rcpts.len() > 100 {
        return Err((
            SendStatus::ValidationError,
            "收件人总数必须在 1 到 100 之间".to_string(),
        ));
    }

    // 读取并校验附件体积（单附件 <= 20 MiB，总计 <= 25 MiB）
    let mut loaded_attachments: Vec<(String, String, Vec<u8>)> = Vec::new();
    let mut total_bytes = 0usize;
    for att in &draft.attachments {
        let fname = att
            .filename
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("attachment.bin")
            .trim();
        if fname.is_empty() || fname.chars().count() > 255 || fname.chars().any(|c| c.is_control()) {
            return Err((SendStatus::ValidationError, "附件文件名不合法".to_string()));
        }
        let bytes = if !att.content_base64.is_empty() {
            BASE64_STD.decode(&att.content_base64).map_err(|_| {
                (
                    SendStatus::ValidationError,
                    format!("附件 {fname} Base64 解码失败"),
                )
            })?
        } else if !att.path.trim().is_empty() {
            fs::read(att.path.trim()).map_err(|e| {
                (
                    SendStatus::ValidationError,
                    format!("读取附件 {fname} 失败: {e}"),
                )
            })?
        } else {
            Vec::new()
        };

        if bytes.len() > 20 * 1024 * 1024 {
            return Err((
                SendStatus::AttachmentTooLarge,
                format!("附件 {fname} 超过 20 MB 上限"),
            ));
        }
        total_bytes += bytes.len();
        if total_bytes > 25 * 1024 * 1024 {
            return Err((
                SendStatus::AttachmentTooLarge,
                "附件总大小不能超过 25 MB".to_string(),
            ));
        }
        let ctype = if att.content_type.contains('/') {
            att.content_type.trim().to_string()
        } else {
            "application/octet-stream".to_string()
        };
        loaded_attachments.push((fname.to_string(), ctype, bytes));
    }

    let msg_id = format!("<{}@maildesk.local>", Uuid::new_v4());
    let date_hdr = Utc::now().to_rfc2822();
    let subj_b64 = format!("=?UTF-8?B?{}?=", BASE64_STD.encode(draft.subject.as_bytes()));

    let mut mime = String::with_capacity(4096);
    mime.push_str(&format!("From: <{clean_from}>\r\n"));
    let reply_to_raw = draft.reply_to.trim();
    if !reply_to_raw.is_empty() {
        let clean_reply_to = normalize_bare_email_addr(reply_to_raw);
        if clean_reply_to.is_empty()
            || clean_reply_to.len() > 320
            || clean_reply_to
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
            || !clean_reply_to.contains('@')
        {
            return Err((
                SendStatus::ValidationError,
                format!("Reply-To 回复地址格式无效: {reply_to_raw}"),
            ));
        }
        mime.push_str(&format!("Reply-To: <{clean_reply_to}>\r\n"));
    }
    if !clean_to.is_empty() {
        mime.push_str(&format!("To: {}\r\n", clean_to.join(", ")));
    }
    if !clean_cc.is_empty() {
        mime.push_str(&format!("Cc: {}\r\n", clean_cc.join(", ")));
    }
    match draft.importance.trim().to_ascii_lowercase().as_str() {
        "high" => {
            mime.push_str("Importance: high\r\n");
            mime.push_str("X-Priority: 1 (Highest)\r\n");
            mime.push_str("Priority: Urgent\r\n");
        }
        "low" => {
            mime.push_str("Importance: low\r\n");
            mime.push_str("X-Priority: 5 (Lowest)\r\n");
        }
        _ => {}
    }
    mime.push_str(&format!("Subject: {subj_b64}\r\n"));
    mime.push_str(&format!("Date: {date_hdr}\r\n"));
    mime.push_str(&format!("Message-ID: {msg_id}\r\n"));
    mime.push_str("MIME-Version: 1.0\r\n");

    let mixed_boundary = format!("=_MailDesk_Mixed_{}", Uuid::new_v4().simple());
    let alt_boundary = format!("=_MailDesk_Alt_{}", Uuid::new_v4().simple());

    let plain_text = if !draft.text_body.trim().is_empty() {
        draft.text_body.clone()
    } else {
        draft.html_body.clone()
    };

    if loaded_attachments.is_empty() && draft.html_body.trim().is_empty() {
        mime.push_str("Content-Type: text/plain; charset=\"utf-8\"\r\n");
        mime.push_str("Content-Transfer-Encoding: base64\r\n\r\n");
        append_wrapped_b64(&mut mime, plain_text.as_bytes());
    } else {
        mime.push_str(&format!(
            "Content-Type: multipart/mixed; boundary=\"{mixed_boundary}\"\r\n\r\n"
        ));
        mime.push_str(&format!("--{mixed_boundary}\r\n"));
        mime.push_str(&format!(
            "Content-Type: multipart/alternative; boundary=\"{alt_boundary}\"\r\n\r\n"
        ));

        // Plain part
        mime.push_str(&format!("--{alt_boundary}\r\n"));
        mime.push_str("Content-Type: text/plain; charset=\"utf-8\"\r\n");
        mime.push_str("Content-Transfer-Encoding: base64\r\n\r\n");
        append_wrapped_b64(&mut mime, plain_text.as_bytes());

        // HTML part
        let html_doc = if !draft.html_body.trim().is_empty() {
            draft.html_body.clone()
        } else {
            format!(
                "<div>{}</div>",
                html_escape(&plain_text).replace('\n', "<br>")
            )
        };
        mime.push_str(&format!("--{alt_boundary}\r\n"));
        mime.push_str("Content-Type: text/html; charset=\"utf-8\"\r\n");
        mime.push_str("Content-Transfer-Encoding: base64\r\n\r\n");
        append_wrapped_b64(&mut mime, html_doc.as_bytes());
        mime.push_str(&format!("--{alt_boundary}--\r\n"));

        for (fname, ctype, bytes) in loaded_attachments {
            let fn_b64 = format!("=?UTF-8?B?{}?=", BASE64_STD.encode(fname.as_bytes()));
            mime.push_str(&format!("--{mixed_boundary}\r\n"));
            mime.push_str(&format!("Content-Type: {ctype}; name=\"{fn_b64}\"\r\n"));
            mime.push_str(&format!(
                "Content-Disposition: attachment; filename=\"{fn_b64}\"\r\n"
            ));
            mime.push_str("Content-Transfer-Encoding: base64\r\n\r\n");
            append_wrapped_b64(&mut mime, &bytes);
        }
        mime.push_str(&format!("--{mixed_boundary}--\r\n"));
    }

    Ok(ValidatedDraft {
        recipients: all_rcpts,
        raw_mime: mime.into_bytes(),
    })
}

/// 按 57 字节原始数据块（恰好对应 76 字符 Base64 标准行宽）流式追加编码，避免大附件双倍内存峰值
pub(crate) fn append_wrapped_b64(out: &mut String, data: &[u8]) {
    if data.is_empty() {
        return;
    }
    let lines = data.len().div_ceil(57);
    out.reserve(lines.saturating_mul(78));
    let mut b64_buf = [0u8; 76];
    for chunk in data.chunks(57) {
        let written = BASE64_STD
            .encode_slice(chunk, &mut b64_buf)
            .expect("57 bytes encodes into <= 76 base64 chars");
        if let Ok(line_str) = std::str::from_utf8(&b64_buf[..written]) {
            out.push_str(line_str);
            out.push_str("\r\n");
        }
    }
}

pub(crate) fn parse_ehlo_auth_mechanisms(ehlo_msg: &str) -> HashSet<String> {
    let mut mechs = HashSet::new();
    for line in ehlo_msg.lines() {
        let trimmed = line.trim();
        let body = if trimmed.len() >= 4
            && trimmed[..3].bytes().all(|b| b.is_ascii_digit())
            && matches!(trimmed.as_bytes()[3], b'-' | b' ')
        {
            trimmed[4..].trim()
        } else {
            trimmed
        };
        let upper = body.to_ascii_uppercase();
        let rest = if let Some(r) = upper.strip_prefix("AUTH ") {
            Some(r)
        } else {
            upper.strip_prefix("AUTH=")
        };
        if let Some(tokens_str) = rest {
            for tok in tokens_str.split(|c: char| c.is_whitespace() || c == '=') {
                let t = tok.trim();
                if !t.is_empty() {
                    mechs.insert(t.to_string());
                }
            }
        }
    }
    mechs
}

async fn smtp_auth_plain(
    conn: &mut ProtoConn,
    user: &str,
    secret: &str,
) -> Result<(u16, String), String> {
    let mut payload = Vec::with_capacity(user.len() + secret.len() + 2);
    payload.push(0u8);
    payload.extend_from_slice(user.as_bytes());
    payload.push(0u8);
    payload.extend_from_slice(secret.as_bytes());
    let b64 = BASE64_STD.encode(&payload);

    conn.write_line(&format!("AUTH PLAIN {b64}"), CONNECT_TIMEOUT)
        .await?;
    let (mut code, mut msg) = read_smtp_response(conn, CONNECT_TIMEOUT).await?;
    if code == 334 {
        conn.write_line(&b64, CONNECT_TIMEOUT).await?;
        (code, msg) = read_smtp_response(conn, CONNECT_TIMEOUT).await?;
    }
    Ok((code, msg))
}

async fn read_smtp_response(conn: &mut ProtoConn, dur: Duration) -> Result<(u16, String), String> {
    let mut full = Vec::new();
    loop {
        let line = conn.read_line(dur).await?;
        let code: u16 = line.get(..3).and_then(|s| s.parse().ok()).unwrap_or(0);
        let cont = line.as_bytes().get(3).copied() == Some(b'-');
        full.push(line);
        if !cont {
            return Ok((code, full.join("\n")));
        }
    }
}

fn classify_smtp_code(code: u16, msg: &str) -> (SendStatus, String) {
    match code {
        421 | 450 | 451 | 452 => (SendStatus::RateLimited, format!("SMTP 服务限流 ({code}): {msg}")),
        530 | 534 | 535 | 538 => (SendStatus::AuthFailed, format!("SMTP 认证失败 ({code}): {msg}")),
        552 => (
            SendStatus::AttachmentTooLarge,
            format!("服务器拒绝过大的邮件 ({code}): {msg}"),
        ),
        550 | 551 | 553 => (
            SendStatus::RecipientRejected,
            format!("收件人被拒绝 ({code}): {msg}"),
        ),
        c if c >= 500 => (SendStatus::Blocked, format!("SMTP 服务拒绝 ({code}): {msg}")),
        _ => (SendStatus::UnknownError, format!("SMTP 错误 ({code}): {msg}")),
    }
}

pub async fn send_via_smtp(
    account: &EmailAccount,
    draft: &OutgoingDraft,
    proxy: Option<&ProxyConfig>,
) -> (SendStatus, String) {
    if account.smtp_host.trim().is_empty() || account.smtp_port == 0 {
        return (
            SendStatus::ConfigError,
            "当前账号未配置 SMTP 服务器与端口".to_string(),
        );
    }
    let validated = match validate_and_build_mime(&account.email, draft) {
        Ok(v) => v,
        Err(e) => return e,
    };

    let first_attempt = send_smtp_inner(account, &validated, proxy, true).await;
    let final_attempt = match first_attempt {
        Ok((SendStatus::AuthFailed, _))
            if !account.refresh_token.trim().is_empty() && !account.client_id.trim().is_empty() =>
        {
            // 若首次命中短期缓存 Access Token 导致 XOAUTH2 鉴权失败，send_smtp_inner 已失效缓存，此处仅当首次使用了缓存时执行 1 次强制网络换票重试
            first_attempt
        }
        Err(ref e) if e == "__RETRY_OAUTH_SMTP_ONCE__" => {
            send_smtp_inner(account, &validated, proxy, false).await
        }
        other => other,
    };

    match final_attempt {
        Ok(res) => res,
        Err(err_msg) => {
            let (st, _) = classify_protocol_error(&err_msg);
            let send_st = match st {
                AccountStatus::RateLimited => SendStatus::RateLimited,
                AccountStatus::Timeout => SendStatus::Timeout,
                AccountStatus::AuthFailed => SendStatus::AuthFailed,
                AccountStatus::Blocked => SendStatus::Blocked,
                _ => SendStatus::NetworkError,
            };
            (send_st, err_msg)
        }
    }
}

async fn send_smtp_inner(
    account: &EmailAccount,
    validated: &ValidatedDraft,
    proxy: Option<&ProxyConfig>,
    allow_oauth_cache_retry: bool,
) -> Result<(SendStatus, String), String> {
    let stream = connect_mail_stream(
        &account.smtp_host,
        account.smtp_port,
        account.smtp_security,
        proxy,
        CONNECT_TIMEOUT,
    )
    .await?;
    let mut conn = ProtoConn::new(stream);
    let (code, msg) = read_smtp_response(&mut conn, CONNECT_TIMEOUT).await?;
    if code != 220 {
        return Ok(classify_smtp_code(code, &msg));
    }

    conn.write_line("EHLO maildesk.local", CONNECT_TIMEOUT)
        .await?;
    let (code, mut ehlo_msg) = read_smtp_response(&mut conn, CONNECT_TIMEOUT).await?;
    if code != 250 {
        return Ok(classify_smtp_code(code, &ehlo_msg));
    }

    if account.smtp_security == SecurityMode::Starttls {
        conn.write_line("STARTTLS", CONNECT_TIMEOUT).await?;
        let (code, msg) = read_smtp_response(&mut conn, CONNECT_TIMEOUT).await?;
        if code != 220 {
            return Ok(classify_smtp_code(code, &msg));
        }
        conn.upgrade_tls(&account.smtp_host, CONNECT_TIMEOUT)
            .await?;
        conn.write_line("EHLO maildesk.local", CONNECT_TIMEOUT)
            .await?;
        let (code, tls_ehlo_msg) = read_smtp_response(&mut conn, CONNECT_TIMEOUT).await?;
        if code != 250 {
            return Ok(classify_smtp_code(code, &tls_ehlo_msg));
        }
        ehlo_msg = tls_ehlo_msg;
    }

    let clean_account_email = normalize_bare_email_addr(&account.email);
    let user = if account.username.trim().is_empty() {
        clean_account_email.as_str()
    } else {
        account.username.trim()
    };

    if !account.refresh_token.trim().is_empty() && !account.client_id.trim().is_empty() {
        let (ex, from_cache) =
            exchange_refresh_token_tracked(account, OAuthUsage::Smtp, proxy).await?;
        let xoauth = build_xoauth2_base64(user, &ex.access_token);
        conn.write_line(&format!("AUTH XOAUTH2 {xoauth}"), CONNECT_TIMEOUT)
            .await?;
        let (mut code, mut msg) = read_smtp_response(&mut conn, CONNECT_TIMEOUT).await?;
        if code == 334 {
            conn.write_line("", CONNECT_TIMEOUT).await?;
            (code, msg) = read_smtp_response(&mut conn, CONNECT_TIMEOUT).await?;
        }
        if code != 235 && code != 250 {
            invalidate_cached_oauth_token(account.account_id, &account.email);
            if from_cache && allow_oauth_cache_retry {
                return Err("__RETRY_OAUTH_SMTP_ONCE__".to_string());
            }
            return Ok(classify_smtp_code(code, &msg));
        }
    } else {
        let ehlo_mechs = parse_ehlo_auth_mechanisms(&ehlo_msg);
        let prefer_plain_directly = !ehlo_mechs.is_empty()
            && ehlo_mechs.contains("PLAIN")
            && !ehlo_mechs.contains("LOGIN");

        if prefer_plain_directly {
            let (code, msg) = smtp_auth_plain(&mut conn, user, &account.secret).await?;
            if code != 235 && code != 250 {
                return Ok(classify_smtp_code(code, &msg));
            }
        } else {
            conn.write_line("AUTH LOGIN", CONNECT_TIMEOUT).await?;
            let (code, msg) = read_smtp_response(&mut conn, CONNECT_TIMEOUT).await?;
            if code == 334 {
                conn.write_line(&BASE64_STD.encode(user.as_bytes()), CONNECT_TIMEOUT)
                    .await?;
                let (code, msg) = read_smtp_response(&mut conn, CONNECT_TIMEOUT).await?;
                if code != 334 {
                    return Ok(classify_smtp_code(code, &msg));
                }
                conn.write_line(
                    &BASE64_STD.encode(account.secret.as_bytes()),
                    CONNECT_TIMEOUT,
                )
                .await?;
                let (code, msg) = read_smtp_response(&mut conn, CONNECT_TIMEOUT).await?;
                if code != 235 && code != 250 {
                    return Ok(classify_smtp_code(code, &msg));
                }
            } else if code != 535 {
                // AUTH LOGIN 返回 504/502 等非 535 不支持机制错误时，自动回退标准 RFC 4616 AUTH PLAIN
                let (plain_code, plain_msg) =
                    smtp_auth_plain(&mut conn, user, &account.secret).await?;
                if plain_code != 235 && plain_code != 250 {
                    return Ok(classify_smtp_code(plain_code, &plain_msg));
                }
            } else {
                return Ok(classify_smtp_code(code, &msg));
            }
        }
    }

    conn.write_line(&format!("MAIL FROM:<{clean_account_email}>"), CONNECT_TIMEOUT)
        .await?;
    let (code, msg) = read_smtp_response(&mut conn, CONNECT_TIMEOUT).await?;
    if code != 250 {
        return Ok(classify_smtp_code(code, &msg));
    }

    let mut accepted = 0usize;
    let mut rejected = Vec::new();
    for raw_rcpt in &validated.recipients {
        let rcpt = normalize_bare_email_addr(raw_rcpt);
        conn.write_line(&format!("RCPT TO:<{rcpt}>"), CONNECT_TIMEOUT)
            .await?;
        let (code, msg) = read_smtp_response(&mut conn, CONNECT_TIMEOUT).await?;
        if code == 250 || code == 251 {
            accepted += 1;
        } else {
            rejected.push(format!("{rcpt} ({code} {msg})"));
        }
    }
    if accepted == 0 {
        let _ = conn.write_line("QUIT", Duration::from_secs(3)).await;
        return Ok((
            SendStatus::RecipientRejected,
            format!("全部收件人被拒绝: {}", rejected.join("; ")),
        ));
    }

    conn.write_line("DATA", CONNECT_TIMEOUT).await?;
    let (code, msg) = read_smtp_response(&mut conn, CONNECT_TIMEOUT).await?;
    if code != 354 {
        return Ok(classify_smtp_code(code, &msg));
    }

    // 按 64 KiB 块缓冲执行 RFC 5321 透明点填充 (Dot-stuffing) 与批量刷写，将大附件系统调用与 TLS 记录数降低约 800 倍
    let mime_slice = validated
        .raw_mime
        .strip_suffix(b"\r\n")
        .or_else(|| validated.raw_mime.strip_suffix(b"\n"))
        .unwrap_or(&validated.raw_mime);
    let mut write_buf = Vec::with_capacity(SMTP_DATA_FLUSH_CHUNK + 1024);
    if !mime_slice.is_empty() {
        for raw_line in mime_slice.split(|&b| b == b'\n') {
            append_smtp_dot_stuffed_line(&mut write_buf, raw_line);
            if write_buf.len() >= SMTP_DATA_FLUSH_CHUNK {
                timeout(SMTP_DATA_TIMEOUT, conn.stream.write_all(&write_buf))
                    .await
                    .map_err(|_| "发送邮件内容超时".to_string())?
                    .map_err(|e| format!("写入邮件内容失败: {e}"))?;
                write_buf.clear();
            }
        }
    }
    write_buf.extend_from_slice(b".\r\n");
    timeout(SMTP_DATA_TIMEOUT, conn.stream.write_all(&write_buf))
        .await
        .map_err(|_| "发送邮件内容超时".to_string())?
        .map_err(|e| format!("写入邮件内容失败: {e}"))?;
    timeout(SMTP_DATA_TIMEOUT, conn.stream.flush())
        .await
        .map_err(|_| "刷新邮件发送缓冲超时".to_string())?
        .map_err(|e| format!("刷新邮件发送缓冲失败: {e}"))?;
    let (code, msg) = read_smtp_response(&mut conn, SMTP_DATA_TIMEOUT).await?;
    let _ = conn.write_line("QUIT", Duration::from_secs(3)).await;

    if code != 250 {
        return Ok(classify_smtp_code(code, &msg));
    }
    if !rejected.is_empty() {
        Ok((
            SendStatus::PartialSuccess,
            format!("部分发送成功，被拒收件人: {}", rejected.join("; ")),
        ))
    } else {
        Ok((SendStatus::Success, "邮件已成功提交发送".to_string()))
    }
}

/// 将单行原始 MIME 数据按 RFC 5321 Section 4.5.2 透明点填充规范追加至块发送缓冲区
pub(crate) fn append_smtp_dot_stuffed_line(write_buf: &mut Vec<u8>, raw_line: &[u8]) {
    let clean = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
    if clean.starts_with(b".") {
        write_buf.push(b'.');
    }
    write_buf.extend_from_slice(clean);
    write_buf.extend_from_slice(b"\r\n");
}

pub async fn send_smtp_probe(
    account: &EmailAccount,
    recipient: &str,
    confirmed_owned_target: bool,
    proxy: Option<&ProxyConfig>,
) -> (SendStatus, String) {
    if !confirmed_owned_target {
        return (
            SendStatus::ValidationError,
            "必须确认探测收件地址归属于您本人".to_string(),
        );
    }
    let probe_id = Uuid::new_v4().to_string();
    let draft = OutgoingDraft {
        to: vec![recipient.trim().to_lowercase()],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: String::new(),
        importance: String::new(),
        subject: format!("MailDesk SMTP Probe {probe_id}"),
        text_body: format!("MailDesk SMTP permission probe. ID: {probe_id}"),
        html_body: String::new(),
        attachments: Vec::new(),
    };
    send_via_smtp(account, &draft, proxy).await
}

pub async fn forward_eml_via_smtp(
    account: &EmailAccount,
    forward_to: &str,
    raw_eml: &[u8],
    eml_path: &str,
    confirmed_forwarding: bool,
    proxy: Option<&ProxyConfig>,
) -> (SendStatus, String) {
    if !confirmed_forwarding {
        return (
            SendStatus::ValidationError,
            "自动转发邮件前必须在设置中勾选确认".to_string(),
        );
    }
    let eml_bytes = if !raw_eml.is_empty() {
        raw_eml.to_vec()
    } else if !eml_path.is_empty() && Path::new(eml_path).is_file() {
        match fs::read(eml_path) {
            Ok(b) if b.len() <= MAX_RAW_MESSAGE_SIZE => b,
            _ => {
                return (
                    SendStatus::ValidationError,
                    "无法读取本地 EML 原件或文件超过 25 MB".to_string(),
                )
            }
        }
    } else {
        return (
            SendStatus::ValidationError,
            "匹配邮件没有可转发的 EML 原件".to_string(),
        );
    };

    let fwd_id = Uuid::new_v4().to_string();
    let draft = OutgoingDraft {
        to: vec![forward_to.trim().to_lowercase()],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: String::new(),
        importance: String::new(),
        subject: format!("Fwd: MailDesk matched message [{fwd_id}]"),
        text_body: "Forwarded by a user-confirmed MailDesk automation rule.".to_string(),
        html_body: String::new(),
        attachments: vec![crate::domain::OutgoingAttachment {
            filename: "forwarded.eml".to_string(),
            content_type: "message/rfc822".to_string(),
            path: String::new(),
            content_base64: BASE64_STD.encode(&eml_bytes),
            size: eml_bytes.len(),
        }],
    };
    send_via_smtp(account, &draft, proxy).await
}

/// 立即扫描当前 IMAP 邮箱的所有垃圾邮件目录并将邮件批量捞回 INBOX
pub async fn rescue_imap_junk_to_inbox_now(
    account: &EmailAccount,
    proxy: Option<&ProxyConfig>,
) -> Result<usize, String> {
    let mut session = ImapSession::connect(account, proxy).await?;
    let folders = session.list_folders().await.unwrap_or_default();
    let mut junk_dirs: Vec<String> = folders
        .into_iter()
        .filter(is_true_junk_folder)
        .map(|f| f.name)
        .collect();
    if junk_dirs.is_empty() {
        junk_dirs.push("Junk".to_string());
        junk_dirs.push("Junk Email".to_string());
    }

    let mut moved = 0usize;
    for raw_folder in junk_dirs {
        if session.select_folder(&raw_folder, false).await.is_err() {
            continue;
        }
        let Ok(uids) = session.uid_search("ALL").await else {
            continue;
        };
        for uid in uids.into_iter().rev().take(200) {
            if session.move_uid_to_inbox(uid).await.is_ok() {
                moved += 1;
            }
        }
    }
    session.logout().await;
    Ok(moved)
}
