use crate::domain::{EmailAccount, LocalApiStatus, MailMergeRecipientRow};
use crate::enterprise::{extract_between_delimiters, generate_totp_preview};
use crate::importer::parse_import_text;
use crate::{build_fetch_request_from_settings, execute_single_account_fetch, AppState};
use chrono::Utc;
use rand::Rng;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

/// 生成 32 位高熵本地 HTTP API 访问令牌（`mdk_` 前缀 + 28 位随机十六进制）
pub fn generate_local_api_token() -> String {
    let mut bytes = [0u8; 14];
    rand::thread_rng().fill(&mut bytes);
    format!("mdk_{}", hex::encode(bytes))
}

/// 常量时间比对 API Token，防止时序侧信道探测
pub fn constant_time_token_eq(provided: &str, expected: &str) -> bool {
    let a = provided.trim().as_bytes();
    let b = expected.trim().as_bytes();
    if b.is_empty() || a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// 批量轮换发信变量宏渲染引擎：
/// 支持 `{{email}}`、`{{date}}`、`{{rand6}}`、`{{rand_str}}`、`{{$1}}..{{$9}}` 及任意命名列 `{{列名}}`
pub fn render_mail_merge_template(tpl: &str, row: &MailMergeRecipientRow) -> String {
    if !tpl.contains("{{") {
        return tpl.to_string();
    }
    let mut out = tpl.to_string();
    out = out.replace("{{email}}", row.to.trim());
    out = out.replace("{{EMAIL}}", row.to.trim());
    let today = Utc::now().format("%Y-%m-%d").to_string();
    out = out.replace("{{date}}", &today);
    out = out.replace("{{DATE}}", &today);

    for (idx, col_val) in row.cols.iter().enumerate() {
        let pos_key = format!("{{{{${}}}}}", idx + 1);
        if out.contains(&pos_key) {
            out = out.replace(&pos_key, col_val);
        }
    }
    for (k, v) in &row.vars {
        let token = format!("{{{{{}}}}}", k.trim());
        if out.contains(&token) {
            out = out.replace(&token, v);
        }
    }

    while let Some(pos) = out.find("{{rand6}}") {
        let code: u32 = rand::thread_rng().gen_range(100_000..=999_999);
        out.replace_range(pos..pos + 9, &code.to_string());
    }
    while let Some(pos) = out.find("{{rand_str}}") {
        const CHARSET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
        let mut rng = rand::thread_rng();
        let s: String = (0..8)
            .map(|_| CHARSET[rng.gen_range(0..CHARSET.len())] as char)
            .collect();
        out.replace_range(pos..pos + 12, &s);
    }
    out
}

#[derive(Clone)]
pub(crate) struct McpHttpHub {
    sse_sessions:
        std::sync::Arc<Mutex<HashMap<String, tokio::sync::mpsc::UnboundedSender<String>>>>,
    mcp_sessions: std::sync::Arc<Mutex<std::collections::VecDeque<String>>>,
    sse_sem: std::sync::Arc<tokio::sync::Semaphore>,
}

impl Default for McpHttpHub {
    fn default() -> Self {
        Self::new()
    }
}

impl McpHttpHub {
    pub(crate) fn new() -> Self {
        Self {
            sse_sessions: std::sync::Arc::new(Mutex::new(HashMap::new())),
            mcp_sessions: std::sync::Arc::new(Mutex::new(std::collections::VecDeque::new())),
            sse_sem: std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_SSE_CONCURRENT_STREAMS)),
        }
    }

    pub(crate) fn try_acquire_sse_permit(
        &self,
    ) -> Result<tokio::sync::OwnedSemaphorePermit, tokio::sync::TryAcquireError> {
        self.sse_sem.clone().try_acquire_owned()
    }

    pub(crate) fn clear(&self) {
        if let Ok(mut g) = self.sse_sessions.lock() {
            g.clear();
        }
        if let Ok(mut g) = self.mcp_sessions.lock() {
            g.clear();
        }
    }

    pub(crate) fn resolve_or_create_session(&self, provided: Option<&str>) -> String {
        if let Some(existing) = provided.map(str::trim).filter(|s| !s.is_empty()) {
            return existing.to_string();
        }
        let sid = uuid::Uuid::new_v4().to_string();
        if let Ok(mut g) = self.mcp_sessions.lock() {
            if g.len() >= 256 {
                g.pop_front();
            }
            g.push_back(sid.clone());
        }
        sid
    }

    pub(crate) fn remove_session(&self, sid: &str) {
        if let Ok(mut g) = self.sse_sessions.lock() {
            g.remove(sid);
        }
        if let Ok(mut g) = self.mcp_sessions.lock() {
            g.retain(|s| s != sid);
        }
    }

    pub(crate) fn register_sse_session(
        &self,
    ) -> (String, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let sid = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        if let Ok(mut g) = self.sse_sessions.lock() {
            g.insert(sid.clone(), tx);
        }
        (sid, rx)
    }

    pub(crate) fn get_sse_sender(
        &self,
        sid: &str,
    ) -> Option<tokio::sync::mpsc::UnboundedSender<String>> {
        self.sse_sessions
            .lock()
            .ok()
            .and_then(|g| g.get(sid).cloned())
    }
}

struct SseSessionDropGuard {
    hub: McpHttpHub,
    session_id: String,
}

impl Drop for SseSessionDropGuard {
    fn drop(&mut self) {
        self.hub.remove_session(&self.session_id);
    }
}

struct RuntimeSlot {
    running: bool,
    port: u16,
    error: String,
    stop_tx: Option<watch::Sender<bool>>,
}

pub struct LocalApiController {
    slot: Mutex<RuntimeSlot>,
    pub(crate) mcp_hub: McpHttpHub,
}

impl Default for LocalApiController {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalApiController {
    pub fn new() -> Self {
        Self {
            slot: Mutex::new(RuntimeSlot {
                running: false,
                port: 17880,
                error: String::new(),
                stop_tx: None,
            }),
            mcp_hub: McpHttpHub::new(),
        }
    }

    pub fn status(&self, enabled: bool, cfg_port: u16, token: &str) -> LocalApiStatus {
        let (running, bound_port, error) = match self.slot.lock() {
            Ok(g) => (g.running && enabled, g.port, g.error.clone()),
            Err(_) => (false, cfg_port, String::new()),
        };
        let port = if running { bound_port } else { cfg_port.max(1024) };
        LocalApiStatus {
            enabled,
            running,
            port,
            base_url: format!("http://127.0.0.1:{port}"),
            mcp_url: format!("http://127.0.0.1:{port}/mcp"),
            mcp_sse_url: format!("http://127.0.0.1:{port}/mcp/sse"),
            exe_path: crate::config::resolve_current_executable_display_path(),
            token: token.to_string(),
            error,
        }
    }

    pub fn stop(&self) {
        self.mcp_hub.clear();
        if let Ok(mut g) = self.slot.lock() {
            if let Some(tx) = g.stop_tx.take() {
                let _ = tx.send(true);
            }
            g.running = false;
            g.error.clear();
        }
    }

    pub fn sync_with_app(&self, app: &AppHandle) {
        let st = app.state::<AppState>();
        let mut ent = st.db.load_enterprise_settings();
        if ent.local_api_token.trim().is_empty() {
            ent.local_api_token = generate_local_api_token();
            let _ = st.db.save_enterprise_settings(&ent);
        }
        let target_port = ent.local_api_port.clamp(1024, 65534);
        if !ent.local_api_enabled {
            self.stop();
            return;
        }

        if let Ok(mut g) = self.slot.lock() {
            if g.running && g.port == target_port {
                return;
            }
            if let Some(old_tx) = g.stop_tx.take() {
                let _ = old_tx.send(true);
            }
            g.running = false;
            g.port = target_port;
            g.error.clear();
        }
        self.mcp_hub.clear();

        let (stop_tx, mut stop_rx) = watch::channel(false);
        if let Ok(mut g) = self.slot.lock() {
            g.stop_tx = Some(stop_tx);
        }

        let app_c = app.clone();
        tauri::async_runtime::spawn(async move {
            let bind_res = TcpListener::bind(("127.0.0.1", target_port)).await;
            let listener = match bind_res {
                Ok(l) => {
                    let st_ok = app_c.state::<AppState>();
                    if let Ok(mut g) = st_ok.local_api.slot.lock() {
                        g.running = true;
                        g.port = target_port;
                        g.error.clear();
                    }
                    let line = st_ok.logger.info(format!(
                        "本地 HTTP API & MCP 服务已启动：http://127.0.0.1:{target_port}/api/v1 | MCP: http://127.0.0.1:{target_port}/mcp"
                    ));
                    let _ = app_c.emit("log-line", line);
                    l
                }
                Err(e) => {
                    let err_msg = format!("端口 127.0.0.1:{target_port} 绑定失败: {e}");
                    let st_err = app_c.state::<AppState>();
                    if let Ok(mut g) = st_err.local_api.slot.lock() {
                        g.running = false;
                        g.error = err_msg.clone();
                    }
                    let line = st_err.logger.warn(format!("本地 HTTP API 启动失败：{err_msg}"));
                    let _ = app_c.emit("log-line", line);
                    return;
                }
            };

            let conn_sem = std::sync::Arc::new(tokio::sync::Semaphore::new(64));

            loop {
                tokio::select! {
                    biased;
                    _ = stop_rx.changed() => {
                        if *stop_rx.borrow() {
                            break;
                        }
                    }
                    accepted = async {
                        let permit = conn_sem.clone().acquire_owned().await.ok()?;
                        listener.accept().await.ok().map(|(s, _)| (s, permit))
                    } => {
                        if let Some((stream, permit)) = accepted {
                            let req_app = app_c.clone();
                            let conn_stop_rx = stop_rx.clone();
                            tokio::spawn(async move {
                                let _ = handle_http_connection(
                                    stream,
                                    req_app,
                                    conn_stop_rx,
                                    Some(permit),
                                )
                                .await;
                            });
                        }
                    }
                }
            }
        });
    }
}

pub(crate) const MAX_HEADER_BYTES: usize = 32 * 1024;
pub(crate) const MAX_LOCAL_API_BODY_BYTES: usize = 32 * 1024 * 1024;
pub(crate) const MAX_SSE_CONCURRENT_STREAMS: usize = 16;
const BODY_READ_IDLE_TIMEOUT: Duration = Duration::from_secs(20);
const SSE_WRITE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub(crate) struct ParsedHttpHead {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) query: HashMap<String, String>,
    pub(crate) headers: HashMap<String, String>,
    pub(crate) prefetched_body: Vec<u8>,
}

#[derive(Debug)]
pub(crate) struct ParsedHttpReq {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) query: HashMap<String, String>,
    pub(crate) headers: HashMap<String, String>,
    pub(crate) body: Vec<u8>,
}

#[derive(Debug)]
pub(crate) enum HttpReadError {
    Closed,
    BadRequest(String),
    PayloadTooLarge(String),
}

impl HttpReadError {
    #[cfg_attr(not(test), allow(dead_code))]
    fn into_message(self) -> String {
        match self {
            HttpReadError::Closed => "连接已关闭".to_string(),
            HttpReadError::BadRequest(msg) | HttpReadError::PayloadTooLarge(msg) => msg,
        }
    }
}

async fn read_more_with_idle_timeout(
    stream: &mut TcpStream,
    dst: &mut Vec<u8>,
    idle_timeout: Duration,
    err_on_eof: &str,
) -> Result<(), HttpReadError> {
    let mut tmp = [0u8; 32 * 1024];
    let n = tokio::time::timeout(idle_timeout, stream.read(&mut tmp))
        .await
        .map_err(|_| HttpReadError::BadRequest("读取请求体超时".to_string()))?
        .map_err(|e| HttpReadError::BadRequest(e.to_string()))?;
    if n == 0 {
        return Err(HttpReadError::BadRequest(err_on_eof.to_string()));
    }
    dst.extend_from_slice(&tmp[..n]);
    Ok(())
}

async fn decode_chunked_http_body(
    stream: &mut TcpStream,
    mut raw_buf: Vec<u8>,
) -> Result<Vec<u8>, HttpReadError> {
    let mut cursor = 0usize;
    let mut decoded = Vec::new();

    loop {
        let line_rel_end = loop {
            if let Some(pos) = raw_buf[cursor..].windows(2).position(|w| w == b"\r\n") {
                break pos;
            }
            if raw_buf.len().saturating_sub(cursor) > 1024 {
                return Err(HttpReadError::BadRequest("分块传输头部行过长".to_string()));
            }
            read_more_with_idle_timeout(
                stream,
                &mut raw_buf,
                BODY_READ_IDLE_TIMEOUT,
                "分块传输请求体在块长度处意外截断",
            )
            .await?;
        };
        let line_bytes = &raw_buf[cursor..cursor + line_rel_end];
        let line_str = std::str::from_utf8(line_bytes)
            .map_err(|_| HttpReadError::BadRequest("分块传输长度包含非 UTF-8 字符".to_string()))?;
        let size_hex = line_str.split(';').next().unwrap_or("").trim();
        if size_hex.is_empty() {
            return Err(HttpReadError::BadRequest(
                "分块传输缺少十六进制块大小".to_string(),
            ));
        }
        let chunk_size = usize::from_str_radix(size_hex, 16)
            .map_err(|_| HttpReadError::BadRequest(format!("无效的 chunked 分块大小: {size_hex}")))?;
        cursor += line_rel_end + 2;

        if chunk_size == 0 {
            loop {
                let tail = &raw_buf[cursor..];
                if tail.starts_with(b"\r\n") {
                    break;
                }
                if tail.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
                if tail.len() > 16 * 1024 {
                    return Err(HttpReadError::BadRequest(
                        "分块传输 Trailer 头部超过 16 KB 上限".to_string(),
                    ));
                }
                read_more_with_idle_timeout(
                    stream,
                    &mut raw_buf,
                    BODY_READ_IDLE_TIMEOUT,
                    "分块传输缺少结束 CRLF",
                )
                .await?;
            }
            break;
        }

        if decoded
            .len()
            .checked_add(chunk_size)
            .map(|tot| tot > MAX_LOCAL_API_BODY_BYTES)
            .unwrap_or(true)
        {
            return Err(HttpReadError::PayloadTooLarge(
                "请求体超过 32 MiB 安全上限".to_string(),
            ));
        }

        while raw_buf.len().saturating_sub(cursor) < chunk_size + 2 {
            read_more_with_idle_timeout(
                stream,
                &mut raw_buf,
                BODY_READ_IDLE_TIMEOUT,
                "分块传输数据流未完整送达",
            )
            .await?;
        }
        if &raw_buf[cursor + chunk_size..cursor + chunk_size + 2] != b"\r\n" {
            return Err(HttpReadError::BadRequest(
                "分块传输数据块末尾缺少 CRLF".to_string(),
            ));
        }
        decoded.extend_from_slice(&raw_buf[cursor..cursor + chunk_size]);
        cursor += chunk_size + 2;

        if cursor >= 16 * 1024 {
            raw_buf.drain(..cursor);
            cursor = 0;
        }
    }

    Ok(decoded)
}

/// 第一阶段：仅读取并解析 HTTP 请求行与请求头（到 `\r\n\r\n` 为止，上限 `MAX_HEADER_BYTES`），保留预读的起始正文切片
pub(crate) async fn read_http_head(stream: &mut TcpStream) -> Result<ParsedHttpHead, HttpReadError> {
    let mut buf = Vec::with_capacity(4096);
    let mut header_end = None;
    let header_deadline = tokio::time::Instant::now() + Duration::from_secs(12);

    while header_end.is_none() {
        if buf.len() > MAX_HEADER_BYTES {
            return Err(HttpReadError::PayloadTooLarge(
                "请求头超出 32 KB 上限".to_string(),
            ));
        }
        let mut tmp = [0u8; 4096];
        let remain = header_deadline.saturating_duration_since(tokio::time::Instant::now());
        if remain.is_zero() {
            return Err(HttpReadError::BadRequest("读取请求头超时".to_string()));
        }
        let n = tokio::time::timeout(remain, stream.read(&mut tmp))
            .await
            .map_err(|_| HttpReadError::BadRequest("读取请求超时".to_string()))?
            .map_err(|e| HttpReadError::BadRequest(e.to_string()))?;
        if n == 0 {
            return Err(if buf.is_empty() {
                HttpReadError::Closed
            } else {
                HttpReadError::BadRequest("请求头未完整结束连接即关闭".to_string())
            });
        }
        buf.extend_from_slice(&tmp[..n]);
        header_end = buf.windows(4).position(|w| w == b"\r\n\r\n");
        if let Some(idx) = header_end {
            if idx > MAX_HEADER_BYTES {
                return Err(HttpReadError::PayloadTooLarge(
                    "请求头超出 32 KB 上限".to_string(),
                ));
            }
        } else if buf.len() > MAX_HEADER_BYTES {
            return Err(HttpReadError::PayloadTooLarge(
                "请求头超出 32 KB 上限".to_string(),
            ));
        }
    }

    let hdr_idx = header_end.unwrap();
    let head_str = String::from_utf8_lossy(&buf[..hdr_idx]).into_owned();
    let mut lines = head_str.split("\r\n");
    let req_line = lines.next().unwrap_or("");
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_ascii_uppercase();
    let raw_target = parts.next().unwrap_or("/");

    let mut headers = HashMap::new();
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let (path, query_str) = match raw_target.split_once('?') {
        Some((p, q)) => (p.to_string(), q),
        None => (raw_target.to_string(), ""),
    };
    let mut query = HashMap::new();
    for (k, v) in url::form_urlencoded::parse(query_str.as_bytes()) {
        query.insert(k.into_owned(), v.into_owned());
    }

    let body_start = hdr_idx + 4;
    let prefetched_body = buf[body_start..].to_vec();

    Ok(ParsedHttpHead {
        method,
        path,
        query,
        headers,
        prefetched_body,
    })
}

/// 第二阶段：仅在 Origin / Token / 隐私锁屏校验全部通过后，才按 `Content-Length` 或 `chunked` 读取剩余请求体（上限 32 MiB）
pub(crate) async fn read_http_body_remainder(
    stream: &mut TcpStream,
    head: ParsedHttpHead,
) -> Result<ParsedHttpReq, HttpReadError> {
    let is_chunked = head
        .headers
        .get("transfer-encoding")
        .map(|v| {
            v.split(',')
                .any(|tok| tok.trim().eq_ignore_ascii_case("chunked"))
        })
        .unwrap_or(false);

    let body = if is_chunked {
        decode_chunked_http_body(stream, head.prefetched_body).await?
    } else {
        let content_len: usize = match head.headers.get("content-length") {
            Some(raw_cl) => raw_cl
                .trim()
                .parse::<usize>()
                .map_err(|_| HttpReadError::BadRequest("无效的 Content-Length 请求头".to_string()))?,
            None => 0,
        };
        if content_len > MAX_LOCAL_API_BODY_BYTES {
            return Err(HttpReadError::PayloadTooLarge(
                "请求体超过 32 MiB 安全上限".to_string(),
            ));
        }
        let mut body = head.prefetched_body;
        if content_len > body.len() {
            body.reserve((content_len - body.len()).min(256 * 1024));
        }
        while body.len() < content_len {
            let mut tmp = [0u8; 32 * 1024];
            let n = tokio::time::timeout(BODY_READ_IDLE_TIMEOUT, stream.read(&mut tmp))
                .await
                .map_err(|_| HttpReadError::BadRequest("读取请求体超时".to_string()))?
                .map_err(|e| HttpReadError::BadRequest(e.to_string()))?;
            if n == 0 {
                break;
            }
            body.extend_from_slice(&tmp[..n]);
        }
        if body.len() < content_len {
            return Err(HttpReadError::BadRequest(format!(
                "请求体流提前截断：声明 Content-Length 为 {} 字节，实际仅收到 {} 字节",
                content_len,
                body.len()
            )));
        }
        body.truncate(content_len);
        body
    };

    Ok(ParsedHttpReq {
        method: head.method,
        path: head.path,
        query: head.query,
        headers: head.headers,
        body,
    })
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) async fn read_http_request(stream: &mut TcpStream) -> Result<ParsedHttpReq, String> {
    let head = read_http_head(stream).await.map_err(|e| e.into_message())?;
    read_http_body_remainder(stream, head)
        .await
        .map_err(|e| e.into_message())
}

pub(crate) fn is_trusted_loopback_origin(origin: &str) -> bool {
    let low = origin.trim().to_ascii_lowercase();
    low == "tauri://localhost"
        || low == "http://tauri.localhost"
        || low == "https://tauri.localhost"
        || low == "http://localhost"
        || low.starts_with("http://localhost:")
        || low == "https://localhost"
        || low.starts_with("https://localhost:")
        || low == "http://127.0.0.1"
        || low.starts_with("http://127.0.0.1:")
        || low == "https://127.0.0.1"
        || low.starts_with("https://127.0.0.1:")
        || low == "http://[::1]"
        || low.starts_with("http://[::1]:")
}

struct ActiveFetchIdGuard {
    set: std::sync::Arc<Mutex<std::collections::HashSet<i64>>>,
    account_id: i64,
}

impl Drop for ActiveFetchIdGuard {
    fn drop(&mut self) {
        if let Ok(mut g) = self.set.lock() {
            g.remove(&self.account_id);
        }
    }
}

/// 单账号互斥防重取件：若主界面正在同步该账号则等待单账号异步锁释放并复用最新结果，绝不并发双连竞争游标
pub(crate) async fn run_exclusive_single_fetch(
    st: &AppState,
    ent: &crate::domain::EnterpriseSettings,
    acc: EmailAccount,
) -> Option<crate::domain::AccountFetchSummary> {
    let aid = acc.account_id.unwrap_or(0);
    if aid > 0 {
        let already_busy = st
            .active_fetching_ids
            .lock()
            .map(|mut g| {
                if g.contains(&aid) {
                    true
                } else {
                    g.insert(aid);
                    false
                }
            })
            .unwrap_or(false);

        if already_busy {
            let lock = st.account_fetch_lock(aid);
            let _waited = tokio::time::timeout(Duration::from_secs(10), lock.lock()).await;
            return None;
        }
    }

    let _guard = if aid > 0 {
        Some(ActiveFetchIdGuard {
            set: st.active_fetching_ids.clone(),
            account_id: aid,
        })
    } else {
        None
    };

    let f_req = build_fetch_request_from_settings(ent);
    let throttle = crate::net_proxy::ComplianceThrottle::new(ent.ip_concurrency, 0, 0);
    Some(
        execute_single_account_fetch(
            &st.db,
            &st.paths,
            &st.logger,
            &st.route_resolver,
            &throttle,
            acc,
            &f_req,
        )
        .await,
    )
}

fn build_cors_header_block(req_origin: Option<&str>) -> String {
    match req_origin.filter(|o| is_trusted_loopback_origin(o)) {
        Some(allowed) => format!(
            "Access-Control-Allow-Origin: {allowed}\r\nVary: Origin\r\nAccess-Control-Allow-Headers: Authorization, Content-Type, X-MailDesk-Token, Mcp-Session-Id, MCP-Protocol-Version\r\nAccess-Control-Expose-Headers: Mcp-Session-Id\r\nAccess-Control-Allow-Methods: GET, POST, DELETE, OPTIONS\r\n"
        ),
        None => String::new(),
    }
}

async fn write_http_response_with_headers(
    stream: &mut TcpStream,
    status_code: u16,
    content_type: &str,
    body: &[u8],
    req_origin: Option<&str>,
    extra_headers: &[(&str, &str)],
) -> Result<(), String> {
    let reason = match status_code {
        200 => "OK",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        423 => "Locked",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        503 => "Too Many SSE Streams",
        _ => "OK",
    };
    let cors_headers = build_cors_header_block(req_origin);
    let mut custom_hdrs = String::new();
    for (k, v) in extra_headers {
        custom_hdrs.push_str(&format!("{k}: {v}\r\n"));
    }
    let head = format!(
        "HTTP/1.1 {status_code} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n{cors_headers}{custom_hdrs}Connection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    if !body.is_empty() {
        stream.write_all(body).await.map_err(|e| e.to_string())?;
    }
    let _ = stream.flush().await;
    Ok(())
}

async fn write_http_response(
    stream: &mut TcpStream,
    status_code: u16,
    content_type: &str,
    body: &[u8],
    req_origin: Option<&str>,
) -> Result<(), String> {
    write_http_response_with_headers(stream, status_code, content_type, body, req_origin, &[]).await
}

async fn write_json_response(
    stream: &mut TcpStream,
    status: u16,
    val: Value,
    req_origin: Option<&str>,
) -> Result<(), String> {
    let bytes = serde_json::to_vec(&val).unwrap_or_else(|_| b"{}".to_vec());
    write_http_response(stream, status, "application/json; charset=utf-8", &bytes, req_origin).await
}

fn extract_jsonrpc_id_from_body(body: &[u8]) -> Value {
    serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| v.as_object().and_then(|o| o.get("id").cloned()))
        .unwrap_or(Value::Null)
}

pub(crate) fn build_unauthorized_api_response(path: &str, body: &[u8]) -> Value {
    if path.starts_with("/mcp") {
        let id = extract_jsonrpc_id_from_body(body);
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "ok": false,
            "locked": false,
            "error": {
                "code": -32001,
                "message": "Unauthorized: invalid or missing API token"
            }
        })
    } else {
        json!({ "ok": false, "error": "Unauthorized: invalid or missing API token" })
    }
}

pub(crate) fn build_locked_api_response(method: &str, path: &str) -> (u16, Value) {
    if method == "GET" && path == "/api/v1/health" {
        (200, json!({ "ok": true, "locked": true }))
    } else if path.starts_with("/mcp") {
        (
            423,
            json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "ok": false,
                "locked": true,
                "error": {
                    "code": -32001,
                    "message": "应用处于隐私锁屏状态，Local API & MCP 已临时锁定 (423 Locked)"
                }
            }),
        )
    } else {
        (
            423,
            json!({
                "ok": false,
                "locked": true,
                "error": "应用处于隐私锁屏状态，Local API 已临时锁定 (423 Locked)"
            }),
        )
    }
}

pub(crate) fn build_locked_api_response_with_body(
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, Value) {
    let (code, mut val) = build_locked_api_response(method, path);
    if path.starts_with("/mcp") {
        let id = extract_jsonrpc_id_from_body(body);
        if let Some(obj) = val.as_object_mut() {
            obj.insert("id".to_string(), id);
        }
    }
    (code, val)
}

pub(crate) fn is_mcp_http_path(path: &str) -> bool {
    matches!(path, "/mcp" | "/mcp/" | "/mcp/sse" | "/mcp/messages")
}

async fn write_sse_frame_with_timeout(
    stream: &mut TcpStream,
    bytes: &[u8],
) -> Result<(), String> {
    tokio::time::timeout(SSE_WRITE_TIMEOUT, async {
        stream.write_all(bytes).await?;
        stream.flush().await
    })
    .await
    .map_err(|_| "SSE 客户端写入超时".to_string())?
    .map_err(|e| e.to_string())
}

fn build_body_error_payload(path: &str, prefetched_body: &[u8], status_code: u16, msg: &str) -> Value {
    if path.starts_with("/mcp") {
        let id = extract_jsonrpc_id_from_body(prefetched_body);
        json!({
            "jsonrpc": "2.0",
            "id": id,
            "ok": false,
            "status": status_code,
            "error": {
                "code": -32600,
                "message": msg
            }
        })
    } else {
        json!({
            "ok": false,
            "status": status_code,
            "error": msg
        })
    }
}

/// 处理 MCP 双 HTTP 传输协议：Streamable HTTP (`/mcp`) 与 Legacy HTTP+SSE (`/mcp/sse` + `/mcp/messages`)
#[allow(clippy::too_many_arguments)]
pub(crate) async fn dispatch_mcp_http_route(
    stream: &mut TcpStream,
    req: &ParsedHttpReq,
    origin_opt: Option<&str>,
    expected_token: &str,
    engine: &crate::mcp::McpEngine,
    hub: &McpHttpHub,
    mut stop_rx: watch::Receiver<bool>,
    mut conn_permit: Option<tokio::sync::OwnedSemaphorePermit>,
) -> Result<(), String> {
    match (req.method.as_str(), req.path.as_str()) {
        // ======================== Streamable HTTP (/mcp) ========================
        ("POST", "/mcp" | "/mcp/") => {
            let sid = hub.resolve_or_create_session(req.headers.get("mcp-session-id").map(|s| s.as_str()));
            let body_str = String::from_utf8_lossy(&req.body);
            match engine.handle_raw_json(&body_str).await {
                None => {
                    write_http_response_with_headers(
                        stream,
                        202,
                        "text/plain; charset=utf-8",
                        b"",
                        origin_opt,
                        &[("Mcp-Session-Id", sid.as_str())],
                    )
                    .await
                }
                Some(resp_val) => {
                    let bytes = serde_json::to_vec(&resp_val).unwrap_or_else(|_| b"{}".to_vec());
                    write_http_response_with_headers(
                        stream,
                        200,
                        "application/json; charset=utf-8",
                        &bytes,
                        origin_opt,
                        &[("Mcp-Session-Id", sid.as_str())],
                    )
                    .await
                }
            }
        }

        ("GET", "/mcp" | "/mcp/") => {
            let wants_sse = req
                .headers
                .get("accept")
                .map(|a| a.to_ascii_lowercase().contains("text/event-stream"))
                .unwrap_or(false);
            if wants_sse {
                let Ok(_sse_permit) = hub.try_acquire_sse_permit() else {
                    let res = write_json_response(
                        stream,
                        503,
                        json!({
                            "ok": false,
                            "error": "Too Many SSE Streams: 已达到最大并发 SSE 长连接上限 (16)"
                        }),
                        origin_opt,
                    )
                    .await;
                    let _ = stream.shutdown().await;
                    return res;
                };
                // 升级进入 SSE 长连接后立即释放主请求池短连接槽位，避免长挂起流饿死短请求
                drop(conn_permit.take());

                let sid = hub.resolve_or_create_session(
                    req.headers.get("mcp-session-id").map(|s| s.as_str()),
                );
                let cors_headers = build_cors_header_block(origin_opt);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\nMcp-Session-Id: {sid}\r\n{cors_headers}\r\n: connected\n\n"
                );
                write_sse_frame_with_timeout(stream, head.as_bytes()).await?;

                let mut ticker = tokio::time::interval(Duration::from_secs(15));
                ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                let _ = ticker.tick().await;
                let mut eof_buf = [0u8; 64];

                loop {
                    tokio::select! {
                        biased;
                        _ = stop_rx.changed() => {
                            if *stop_rx.borrow() {
                                break;
                            }
                        }
                        read_res = stream.read(&mut eof_buf) => {
                            if matches!(read_res, Ok(0) | Err(_)) {
                                break;
                            }
                        }
                        _ = ticker.tick() => {
                            if write_sse_frame_with_timeout(stream, b": keep-alive\n\n").await.is_err() {
                                break;
                            }
                        }
                    }
                }
                Ok(())
            } else {
                write_json_response(
                    stream,
                    200,
                    json!({
                        "ok": true,
                        "name": "maildesk-mcp",
                        "version": env!("CARGO_PKG_VERSION"),
                        "protocol": "mcp",
                        "supportedProtocolVersions": crate::mcp::SUPPORTED_MCP_PROTOCOL_VERSIONS,
                        "endpoints": {
                            "streamableHttp": "/mcp",
                            "sse": "/mcp/sse",
                            "messages": "/mcp/messages"
                        }
                    }),
                    origin_opt,
                )
                .await
            }
        }

        ("DELETE", "/mcp" | "/mcp/") => {
            if let Some(sid) = req.headers.get("mcp-session-id") {
                hub.remove_session(sid.trim());
            }
            write_http_response(stream, 204, "text/plain", b"", origin_opt).await
        }

        // ======================== Legacy HTTP+SSE (/mcp/sse + /mcp/messages) ========================
        ("GET", "/mcp/sse") => {
            let Ok(_sse_permit) = hub.try_acquire_sse_permit() else {
                let res = write_json_response(
                    stream,
                    503,
                    json!({
                        "ok": false,
                        "error": "Too Many SSE Streams: 已达到最大并发 SSE 长连接上限 (16)"
                    }),
                    origin_opt,
                )
                .await;
                let _ = stream.shutdown().await;
                return res;
            };
            // 升级进入 SSE 长连接后立即释放主请求池短连接槽位，使 16 个 SSE 流绝不饿死 POST /mcp/messages 或 /api/v1/*
            drop(conn_permit.take());

            let (sid, mut rx) = hub.register_sse_session();
            let _guard = SseSessionDropGuard {
                hub: hub.clone(),
                session_id: sid.clone(),
            };
            let encoded_tok: String =
                url::form_urlencoded::byte_serialize(expected_token.as_bytes()).collect();
            let cors_headers = build_cors_header_block(origin_opt);
            let first_frame = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\nMcp-Session-Id: {sid}\r\n{cors_headers}\r\nevent: endpoint\ndata: /mcp/messages?sessionId={sid}&token={encoded_tok}\n\n"
            );
            write_sse_frame_with_timeout(stream, first_frame.as_bytes()).await?;

            let mut ticker = tokio::time::interval(Duration::from_secs(15));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let _ = ticker.tick().await;
            let mut eof_buf = [0u8; 64];

            loop {
                tokio::select! {
                    biased;
                    _ = stop_rx.changed() => {
                        if *stop_rx.borrow() {
                            break;
                        }
                    }
                    maybe_msg = rx.recv() => {
                        match maybe_msg {
                            Some(json_line) => {
                                let clean_line = json_line.replace(['\r', '\n'], "");
                                let frame = format!("event: message\ndata: {clean_line}\n\n");
                                if write_sse_frame_with_timeout(stream, frame.as_bytes()).await.is_err() {
                                    break;
                                }
                            }
                            None => break,
                        }
                    }
                    read_res = stream.read(&mut eof_buf) => {
                        if matches!(read_res, Ok(0) | Err(_)) {
                            break;
                        }
                    }
                    _ = ticker.tick() => {
                        if write_sse_frame_with_timeout(stream, b": keep-alive\n\n").await.is_err() {
                            break;
                        }
                    }
                }
            }
            Ok(())
        }

        ("POST", "/mcp/messages") => {
            let sid_opt = req
                .query
                .get("sessionId")
                .map(|s| s.trim())
                .filter(|s| !s.is_empty());
            let sse_tx_opt = sid_opt.and_then(|sid| hub.get_sse_sender(sid));
            let body_str = String::from_utf8_lossy(&req.body);
            let resp_opt = engine.handle_raw_json(&body_str).await;

            if let Some(tx) = sse_tx_opt {
                match resp_opt {
                    Some(resp_val) => {
                        let compact =
                            serde_json::to_string(&resp_val).unwrap_or_else(|_| "{}".to_string());
                        if tx.send(compact).is_ok() {
                            write_http_response(
                                stream,
                                202,
                                "text/plain; charset=utf-8",
                                b"",
                                origin_opt,
                            )
                            .await
                        } else {
                            write_json_response(stream, 200, resp_val, origin_opt).await
                        }
                    }
                    None => {
                        write_http_response(
                            stream,
                            202,
                            "text/plain; charset=utf-8",
                            b"",
                            origin_opt,
                        )
                        .await
                    }
                }
            } else {
                // 未传或未找到活跃 SSE sessionId 时回退为直接 HTTP JSON 响应，兼顾无状态客户端容错
                match resp_opt {
                    Some(resp_val) => write_json_response(stream, 200, resp_val, origin_opt).await,
                    None => {
                        write_http_response(
                            stream,
                            202,
                            "text/plain; charset=utf-8",
                            b"",
                            origin_opt,
                        )
                        .await
                    }
                }
            }
        }

        _ => {
            write_json_response(
                stream,
                405,
                json!({ "ok": false, "error": "Method not allowed on MCP endpoint" }),
                origin_opt,
            )
            .await
        }
    }
}

/// 供无窗口真实环回 TCP 集成测试复用的同源 MCP HTTP/SSE 连接处理器（完整覆盖请求头前置 Origin 校验、OPTIONS 预检、Token 常量时间鉴权、423 锁屏零正文分配拦截与独立 SSE 槽位路由）
#[cfg(test)]
pub(crate) async fn handle_mcp_http_connection_for_test(
    mut stream: TcpStream,
    engine: crate::mcp::McpEngine,
    hub: McpHttpHub,
    expected_token: String,
    is_locked: bool,
    stop_rx: watch::Receiver<bool>,
) -> Result<(), String> {
    let head = match read_http_head(&mut stream).await {
        Ok(h) => h,
        Err(HttpReadError::Closed) => return Err("连接已关闭".to_string()),
        Err(HttpReadError::PayloadTooLarge(msg)) => {
            let _ = write_json_response(
                &mut stream,
                413,
                json!({ "ok": false, "error": msg }),
                None,
            )
            .await;
            let _ = stream.shutdown().await;
            return Err(msg);
        }
        Err(HttpReadError::BadRequest(msg)) => {
            let _ = write_json_response(
                &mut stream,
                400,
                json!({ "ok": false, "error": msg }),
                None,
            )
            .await;
            let _ = stream.shutdown().await;
            return Err(msg);
        }
    };

    let origin_header = head.headers.get("origin").cloned();
    let origin_opt = origin_header.as_deref();
    if let Some(orig) = origin_opt {
        if !is_trusted_loopback_origin(orig) {
            let res = write_http_response(
                &mut stream,
                403,
                "application/json; charset=utf-8",
                br#"{"ok":false,"error":"Cross-origin browser request denied"}"#,
                None,
            )
            .await;
            let _ = stream.shutdown().await;
            return res;
        }
    }
    if head.method == "OPTIONS" {
        let res = write_http_response(&mut stream, 204, "text/plain", b"", origin_opt).await;
        let _ = stream.shutdown().await;
        return res;
    }

    let provided_token = head
        .headers
        .get("authorization")
        .and_then(|h| h.strip_prefix("Bearer ").or_else(|| h.strip_prefix("bearer ")))
        .map(str::trim)
        .or_else(|| head.headers.get("x-maildesk-token").map(|s| s.as_str()))
        .or_else(|| head.query.get("token").map(|s| s.as_str()))
        .unwrap_or("");

    if !constant_time_token_eq(provided_token, expected_token.trim()) {
        let payload = build_unauthorized_api_response(head.path.as_str(), &head.prefetched_body);
        let res = write_json_response(&mut stream, 401, payload, origin_opt).await;
        let _ = stream.shutdown().await;
        return res;
    }

    if is_locked {
        let (status_code, payload) = build_locked_api_response_with_body(
            head.method.as_str(),
            head.path.as_str(),
            &head.prefetched_body,
        );
        let res = write_json_response(&mut stream, status_code, payload, origin_opt).await;
        let _ = stream.shutdown().await;
        return res;
    }

    let path_snapshot = head.path.clone();
    let prefetched_snapshot = head.prefetched_body.clone();
    let req = match read_http_body_remainder(&mut stream, head).await {
        Ok(r) => r,
        Err(HttpReadError::Closed) => return Err("连接已关闭".to_string()),
        Err(HttpReadError::PayloadTooLarge(msg)) => {
            let payload = build_body_error_payload(&path_snapshot, &prefetched_snapshot, 413, &msg);
            let _ = write_json_response(&mut stream, 413, payload, origin_opt).await;
            let _ = stream.shutdown().await;
            return Err(msg);
        }
        Err(HttpReadError::BadRequest(msg)) => {
            let payload = build_body_error_payload(&path_snapshot, &prefetched_snapshot, 400, &msg);
            let _ = write_json_response(&mut stream, 400, payload, origin_opt).await;
            let _ = stream.shutdown().await;
            return Err(msg);
        }
    };

    if is_mcp_http_path(&req.path) {
        return dispatch_mcp_http_route(
            &mut stream,
            &req,
            origin_opt,
            expected_token.trim(),
            &engine,
            &hub,
            stop_rx,
            None,
        )
        .await;
    }

    if req.method == "POST" && req.path == "/api/v1/tool" {
        return dispatch_rest_tool_call(&mut stream, &req, origin_opt, &engine).await;
    }

    if req.method == "GET" && req.path == "/api/v1/health" {
        return write_json_response(
            &mut stream,
            200,
            json!({ "ok": true, "locked": false }),
            origin_opt,
        )
        .await;
    }

    write_json_response(
        &mut stream,
        404,
        json!({ "ok": false, "error": "Unknown endpoint" }),
        origin_opt,
    )
    .await
}

/// 通用 REST 工具直调端点 `POST /api/v1/tool`：支持普通 HTTP 脚本直接执行全部 33 项 MCP 工具
pub(crate) async fn dispatch_rest_tool_call(
    stream: &mut TcpStream,
    req: &ParsedHttpReq,
    origin_opt: Option<&str>,
    engine: &crate::mcp::McpEngine,
) -> Result<(), String> {
    let body_json: Value = match serde_json::from_slice::<Value>(&req.body) {
        Ok(v) if v.is_object() => v,
        Ok(_) => {
            return write_json_response(
                stream,
                400,
                json!({ "ok": false, "error": "请求体 JSON 必须为对象格式" }),
                origin_opt,
            )
            .await;
        }
        Err(e) => {
            return write_json_response(
                stream,
                400,
                json!({ "ok": false, "error": format!("请求体 JSON 解析失败: {e}") }),
                origin_opt,
            )
            .await;
        }
    };

    let Some(tool_name) = body_json
        .get("name")
        .or_else(|| body_json.get("tool"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return write_json_response(
            stream,
            400,
            json!({ "ok": false, "error": "缺少工具名称字段 'name'（或别名 'tool'）" }),
            origin_opt,
        )
        .await;
    };

    let args_map = match body_json
        .get("arguments")
        .or_else(|| body_json.get("args"))
    {
        None | Some(Value::Null) => serde_json::Map::new(),
        Some(Value::Object(m)) => m.clone(),
        Some(_) => {
            return write_json_response(
                stream,
                400,
                json!({ "ok": false, "error": "工具参数 'arguments' 必须为 JSON 对象" }),
                origin_opt,
            )
            .await;
        }
    };

    match engine.call_tool_rest(tool_name, &args_map).await {
        Ok(payload) => write_json_response(stream, 200, payload, origin_opt).await,
        Err((status_code, err_msg)) => {
            write_json_response(
                stream,
                status_code,
                json!({ "ok": false, "tool": tool_name, "error": err_msg }),
                origin_opt,
            )
            .await
        }
    }
}

async fn handle_http_connection(
    mut stream: TcpStream,
    app: AppHandle,
    stop_rx: watch::Receiver<bool>,
    conn_permit: Option<tokio::sync::OwnedSemaphorePermit>,
) -> Result<(), String> {
    let head = match read_http_head(&mut stream).await {
        Ok(h) => h,
        Err(HttpReadError::Closed) => return Err("连接已关闭".to_string()),
        Err(HttpReadError::PayloadTooLarge(msg)) => {
            let _ = write_json_response(
                &mut stream,
                413,
                json!({ "ok": false, "error": msg }),
                None,
            )
            .await;
            let _ = stream.shutdown().await;
            return Err(msg);
        }
        Err(HttpReadError::BadRequest(msg)) => {
            let _ = write_json_response(
                &mut stream,
                400,
                json!({ "ok": false, "error": msg }),
                None,
            )
            .await;
            let _ = stream.shutdown().await;
            return Err(msg);
        }
    };
    let origin_header = head.headers.get("origin").cloned();
    let origin_opt = origin_header.as_deref();
    // 若请求携带浏览器 Origin 头但非本机环回来源，在读取正文前直接拒绝跨域探测（0 正文字节分配拦截）
    if let Some(orig) = origin_opt {
        if !is_trusted_loopback_origin(orig) {
            let res = write_http_response(
                &mut stream,
                403,
                "application/json; charset=utf-8",
                br#"{"ok":false,"error":"Cross-origin browser request denied"}"#,
                None,
            )
            .await;
            let _ = stream.shutdown().await;
            return res;
        }
    }
    if head.method == "OPTIONS" {
        let res = write_http_response(&mut stream, 204, "text/plain", b"", origin_opt).await;
        let _ = stream.shutdown().await;
        return res;
    }

    let Some(st) = app.try_state::<AppState>() else {
        let res = write_json_response(
            &mut stream,
            500,
            json!({ "ok": false, "error": "Application state unavailable" }),
            origin_opt,
        )
        .await;
        let _ = stream.shutdown().await;
        return res;
    };
    let ent = st.db.load_enterprise_settings();
    let expected_token = ent.local_api_token.trim();

    let provided_token = head
        .headers
        .get("authorization")
        .and_then(|h| h.strip_prefix("Bearer ").or_else(|| h.strip_prefix("bearer ")))
        .map(str::trim)
        .or_else(|| head.headers.get("x-maildesk-token").map(|s| s.as_str()))
        .or_else(|| head.query.get("token").map(|s| s.as_str()))
        .unwrap_or("");

    if !constant_time_token_eq(provided_token, expected_token) {
        let payload = build_unauthorized_api_response(head.path.as_str(), &head.prefetched_body);
        let res = write_json_response(&mut stream, 401, payload, origin_opt).await;
        let _ = stream.shutdown().await;
        return res;
    }

    if st.is_effectively_locked() {
        let (status_code, payload) = build_locked_api_response_with_body(
            head.method.as_str(),
            head.path.as_str(),
            &head.prefetched_body,
        );
        let res = write_json_response(&mut stream, status_code, payload, origin_opt).await;
        let _ = stream.shutdown().await;
        return res;
    }

    let path_snapshot = head.path.clone();
    let prefetched_snapshot = head.prefetched_body.clone();
    let req = match read_http_body_remainder(&mut stream, head).await {
        Ok(r) => r,
        Err(HttpReadError::Closed) => return Err("连接已关闭".to_string()),
        Err(HttpReadError::PayloadTooLarge(msg)) => {
            let payload = build_body_error_payload(&path_snapshot, &prefetched_snapshot, 413, &msg);
            let _ = write_json_response(&mut stream, 413, payload, origin_opt).await;
            let _ = stream.shutdown().await;
            return Err(msg);
        }
        Err(HttpReadError::BadRequest(msg)) => {
            let payload = build_body_error_payload(&path_snapshot, &prefetched_snapshot, 400, &msg);
            let _ = write_json_response(&mut stream, 400, payload, origin_opt).await;
            let _ = stream.shutdown().await;
            return Err(msg);
        }
    };

    if is_mcp_http_path(&req.path) {
        let mcp_engine = crate::mcp::McpEngine::from_app(app.clone());
        let hub = st.local_api.mcp_hub.clone();
        return dispatch_mcp_http_route(
            &mut stream,
            &req,
            origin_opt,
            expected_token,
            &mcp_engine,
            &hub,
            stop_rx,
            conn_permit,
        )
        .await;
    }

    if req.method == "POST" && req.path == "/api/v1/tool" {
        let mcp_engine = crate::mcp::McpEngine::from_app(app.clone());
        return dispatch_rest_tool_call(&mut stream, &req, origin_opt, &mcp_engine).await;
    }

    let hme_active = crate::plugins::is_icloud_hme_plugin_active(&st.db, &st.paths);
    let cf_active = crate::plugins::is_cf_temp_mail_plugin_active(&st.db, &st.paths);
    let is_visible_acc = |a: &EmailAccount| -> bool {
        (hme_active || !crate::icloud_hme::is_icloud_hme_alias_account(a))
            && (cf_active || !crate::cf_temp_mail::is_cf_temp_mail_account(a))
    };

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/v1/health") => {
            write_json_response(
                &mut stream,
                200,
                json!({ "ok": true, "locked": false }),
                origin_opt,
            )
            .await
        }

        ("GET", "/api/v1/ping") => {
            let ov = st
                .db
                .dashboard_overview_with_plugins(hme_active, cf_active)
                .ok();
            write_json_response(
                &mut stream,
                200,
                json!({
                    "ok": true,
                    "service": "MailDesk Local API",
                    "version": env!("CARGO_PKG_VERSION"),
                    "totalAccounts": ov.as_ref().map(|o| o.total_accounts).unwrap_or(0),
                    "totalMessages": ov.as_ref().map(|o| o.total_messages).unwrap_or(0),
                }),
                origin_opt,
            )
            .await
        }

        ("GET", "/api/v1/accounts") => {
            let list = st.db.list_accounts_lightweight().unwrap_or_default();
            let items: Vec<Value> = list
                .into_iter()
                .filter(|a| is_visible_acc(a))
                .map(|a| {
                    json!({
                        "accountId": a.account_id,
                        "email": a.email,
                        "provider": a.provider,
                        "protocol": a.protocol.as_str(),
                        "status": a.status.as_str(),
                        "statusLabel": a.status_label,
                        "groupId": a.group_id,
                        "hasOauth": a.has_oauth,
                        "hasTotp": a.has_totp,
                        "note": a.note,
                        "lastFetchAt": a.last_fetch_at,
                    })
                })
                .collect();
            write_json_response(
                &mut stream,
                200,
                json!({ "ok": true, "accounts": items }),
                origin_opt,
            )
            .await
        }

        ("GET", "/api/v1/totp") => {
            let email = req
                .query
                .get("email")
                .map(|s| s.trim().to_lowercase())
                .unwrap_or_default();
            if email.is_empty() {
                return write_json_response(
                    &mut stream,
                    400,
                    json!({ "ok": false, "error": "缺少 email 参数" }),
                    origin_opt,
                )
                .await;
            }
            let acc_opt = st
                .db
                .find_accounts_by_email(&email)
                .unwrap_or_default()
                .into_iter()
                .find(|a| is_visible_acc(a));
            let Some(acc) = acc_opt else {
                return write_json_response(
                    &mut stream,
                    404,
                    json!({ "ok": false, "error": "未找到该邮箱账号" }),
                    origin_opt,
                )
                .await;
            };
            match generate_totp_preview(&acc.totp_secret) {
                Ok(p) => {
                    write_json_response(
                        &mut stream,
                        200,
                        json!({
                            "ok": true,
                            "email": acc.email,
                            "code": p.code,
                            "remainingSeconds": p.remaining_seconds,
                        }),
                        origin_opt,
                    )
                    .await
                }
                Err(e) => {
                    write_json_response(
                        &mut stream,
                        400,
                        json!({ "ok": false, "error": e }),
                        origin_opt,
                    )
                    .await
                }
            }
        }

        ("GET", "/api/v1/code") => {
            let email_q = req
                .query
                .get("email")
                .map(|s| s.trim().to_lowercase())
                .unwrap_or_default();
            let to_sub = req
                .query
                .get("to")
                .map(|s| s.trim().to_lowercase())
                .unwrap_or_default();
            let sender_kw = req
                .query
                .get("sender")
                .map(|s| s.trim().to_lowercase())
                .unwrap_or_default();
            let subject_kw = req
                .query
                .get("subject")
                .map(|s| s.trim().to_lowercase())
                .unwrap_or_default();
            let before_delim = req.query.get("before").cloned().unwrap_or_default();
            let after_delim = req.query.get("after").cloned().unwrap_or_default();
            let want_refresh = matches!(
                req.query.get("refresh").map(|s| s.as_str()),
                Some("1" | "true" | "yes")
            );
            let fmt = req
                .query
                .get("format")
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_else(|| "json".to_string());

            let matched_acc: Option<EmailAccount> = if !email_q.is_empty() {
                st.db
                    .find_accounts_by_email(&email_q)
                    .unwrap_or_default()
                    .into_iter()
                    .find(|a| is_visible_acc(a))
            } else if !to_sub.is_empty() {
                // 优先单行直查精确匹配主邮箱本身，未命中时再按同域名匹配泛解析代收主邮箱
                st.db
                    .find_accounts_by_email(&to_sub)
                    .unwrap_or_default()
                    .into_iter()
                    .find(|a| is_visible_acc(a))
                    .or_else(|| {
                        let sub_domain = to_sub.rsplit_once('@').map(|(_, d)| d).unwrap_or("");
                        st.db
                            .list_accounts_lightweight()
                            .unwrap_or_default()
                            .into_iter()
                            .filter(|a| is_visible_acc(a))
                            .find(|a| {
                                a.email
                                    .rsplit_once('@')
                                    .map(|(_, d)| d.eq_ignore_ascii_case(sub_domain))
                                    .unwrap_or(false)
                            })
                            .and_then(|light| {
                                light
                                    .account_id
                                    .and_then(|aid| st.db.get_account(aid).ok().flatten())
                                    .or(Some(light))
                            })
                    })
            } else {
                None
            };

            if want_refresh {
                if let Some(ref acc) = matched_acc {
                    if run_exclusive_single_fetch(&st, &ent, acc.clone()).await.is_some() {
                        let _ = app.emit("local-api-mutated", ());
                    }
                }
            }

            let target_aid = if !email_q.is_empty() {
                matched_acc.as_ref().and_then(|a| a.account_id)
            } else {
                None
            };
            if !email_q.is_empty() && target_aid.is_none() {
                return write_json_response(
                    &mut stream,
                    404,
                    json!({ "ok": false, "error": "未找到指定的邮箱账号" }),
                    origin_opt,
                )
                .await;
            }

            let rows = st
                .db
                .iter_messages_for_filter_with_plugins(target_aid, 300, hme_active, cf_active)
                .unwrap_or_default();
            let mut found_payload: Option<(String, Value)> = None;

            for (sum, text_body, _html) in rows {
                if !to_sub.is_empty() {
                    let hit_to = sum.catch_all_recipient.to_lowercase() == to_sub
                        || sum.recipients.iter().any(|r| r.to_lowercase() == to_sub);
                    if !hit_to {
                        continue;
                    }
                }
                if !sender_kw.is_empty()
                    && !format!("{} {}", sum.sender, sum.sender_name)
                        .to_lowercase()
                        .contains(&sender_kw)
                {
                    continue;
                }
                if !subject_kw.is_empty() && !sum.subject.to_lowercase().contains(&subject_kw) {
                    continue;
                }

                let matches = if !before_delim.trim().is_empty() || !after_delim.trim().is_empty() {
                    extract_between_delimiters(
                        &format!("{}\n{}", sum.subject, text_body),
                        &before_delim,
                        &after_delim,
                    )
                } else {
                    sum.matched_values.clone()
                };

                let code = matches.first().cloned().unwrap_or_default();
                let link = sum.action_links.first().cloned().unwrap_or_default();
                if code.is_empty() && link.is_empty() && (!before_delim.is_empty() || !after_delim.is_empty())
                {
                    continue;
                }
                if !code.is_empty() || !link.is_empty() {
                    let text_out = if !code.is_empty() {
                        code.clone()
                    } else {
                        link.clone()
                    };
                    found_payload = Some((
                        text_out,
                        json!({
                            "ok": true,
                            "found": true,
                            "email": sum.account_email,
                            "catchAllRecipient": sum.catch_all_recipient,
                            "code": code,
                            "matches": matches,
                            "actionLink": link,
                            "actionLinks": sum.action_links,
                            "subject": sum.subject,
                            "sender": sum.sender,
                            "folder": sum.folder,
                            "receivedAt": sum.received_at.unwrap_or(sum.created_at),
                            "messageId": sum.message_id,
                        }),
                    ));
                    break;
                }
            }

            if let Some((plain_out, obj)) = found_payload {
                if fmt == "text" {
                    write_http_response(
                        &mut stream,
                        200,
                        "text/plain; charset=utf-8",
                        plain_out.as_bytes(),
                        origin_opt,
                    )
                    .await
                } else {
                    write_json_response(&mut stream, 200, obj, origin_opt).await
                }
            } else if fmt == "text" {
                write_http_response(&mut stream, 200, "text/plain; charset=utf-8", b"", origin_opt).await
            } else {
                write_json_response(
                    &mut stream,
                    200,
                    json!({ "ok": true, "found": false, "code": "", "actionLink": "" }),
                    origin_opt,
                )
                .await
            }
        }

        ("GET", "/api/v1/messages") => {
            let email_q = req
                .query
                .get("email")
                .map(|s| s.trim().to_lowercase())
                .unwrap_or_default();
            let to_sub = req
                .query
                .get("to")
                .map(|s| s.trim().to_lowercase())
                .unwrap_or_default();
            let limit: usize = req
                .query
                .get("limit")
                .and_then(|s| s.parse().ok())
                .unwrap_or(20)
                .clamp(1, 200);

            let aid = if !email_q.is_empty() {
                let found_aid = st
                    .db
                    .find_accounts_by_email(&email_q)
                    .unwrap_or_default()
                    .into_iter()
                    .find(|a| is_visible_acc(a))
                    .and_then(|a| a.account_id);
                if found_aid.is_none() {
                    return write_json_response(
                        &mut stream,
                        404,
                        json!({ "ok": false, "error": "未找到指定的邮箱账号" }),
                        origin_opt,
                    )
                    .await;
                }
                found_aid
            } else {
                None
            };
            let mut list = st
                .db
                .list_messages_with_plugins(aid, limit * 2, hme_active, cf_active)
                .unwrap_or_default();
            if !to_sub.is_empty() {
                list.retain(|m| {
                    m.catch_all_recipient.to_lowercase() == to_sub
                        || m.recipients.iter().any(|r| r.to_lowercase() == to_sub)
                });
            }
            list.truncate(limit);
            write_json_response(
                &mut stream,
                200,
                json!({ "ok": true, "messages": list }),
                origin_opt,
            )
            .await
        }

        ("POST", "/api/v1/accounts/import") => {
            let body_str = String::from_utf8_lossy(&req.body);
            let (raw_text, group_name) =
                if let Ok(v) = serde_json::from_str::<Value>(body_str.trim()) {
                    (
                        v.get("text")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .to_string(),
                        v.get("groupName")
                            .and_then(|s| s.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string(),
                    )
                } else {
                    (body_str.into_owned(), String::new())
                };

            let rows = match parse_import_text(&raw_text) {
                Ok(r) => r,
                Err(e) => {
                    return write_json_response(
                        &mut stream,
                        400,
                        json!({ "ok": false, "error": e }),
                        origin_opt,
                    )
                    .await;
                }
            };
            let mut existing_proxies = st.db.list_proxies().unwrap_or_default();
            let mut new_inline_proxies: Vec<crate::domain::ProxyConfig> = Vec::new();
            for r in &rows {
                if r.account.is_some() {
                    if let Some(ref px) = r.inline_proxy {
                        let already_known = existing_proxies.iter().chain(new_inline_proxies.iter()).any(|ep| {
                            ep.proxy_type == px.proxy_type
                                && ep.host.eq_ignore_ascii_case(px.host.trim())
                                && ep.port == px.port
                                && ep.username == px.username.trim()
                        });
                        if !already_known {
                            new_inline_proxies.push(px.clone());
                        }
                    }
                }
            }
            if !new_inline_proxies.is_empty() {
                if st.db.add_proxies_batch(&new_inline_proxies).is_ok() {
                    existing_proxies = st.db.list_proxies().unwrap_or_default();
                }
            }
            let mut incoming: Vec<EmailAccount> = Vec::new();
            for r in rows {
                if let Some(mut a) = r.account {
                    if let Some(ref px) = r.inline_proxy {
                        let matched_pid = existing_proxies
                            .iter()
                            .find(|ep| {
                                ep.proxy_type == px.proxy_type
                                    && ep.host.eq_ignore_ascii_case(px.host.trim())
                                    && ep.port == px.port
                                    && ep.username == px.username.trim()
                            })
                            .and_then(|ep| ep.proxy_id);
                        if let Some(pid) = matched_pid {
                            a.proxy_id = Some(pid);
                        }
                    }
                    incoming.push(a);
                }
            }
            match st.db.add_accounts(&incoming) {
                Ok(res) => {
                    if !group_name.is_empty() && !incoming.is_empty() {
                        let emails: std::collections::HashSet<String> =
                            incoming.iter().map(|a| a.email.to_lowercase()).collect();
                        let ids: Vec<i64> = st
                            .db
                            .list_accounts_lightweight()
                            .unwrap_or_default()
                            .into_iter()
                            .filter(|a| emails.contains(&a.email.to_lowercase()))
                            .filter_map(|a| a.account_id)
                            .collect();
                        let _ = st.db.archive_accounts_to_named_group(&group_name, &ids);
                    }
                    crate::oauth::clear_all_cached_oauth_tokens();
                    crate::sync_idle_watchers(&app);
                    let _ = app.emit("local-api-mutated", ());
                    write_json_response(
                        &mut stream,
                        200,
                        json!({
                            "ok": true,
                            "inserted": res.inserted,
                            "duplicates": res.duplicates,
                            "updated": res.updated,
                        }),
                        origin_opt,
                    )
                    .await
                }
                Err(e) => {
                    write_json_response(
                        &mut stream,
                        500,
                        json!({ "ok": false, "error": e }),
                        origin_opt,
                    )
                    .await
                }
            }
        }

        ("POST", "/api/v1/fetch") => {
            let body_is_blank = req.body.iter().all(|b| b.is_ascii_whitespace());
            let body_json: Value = if body_is_blank {
                json!({})
            } else {
                match serde_json::from_slice::<Value>(&req.body) {
                    Ok(v) if v.is_object() => v,
                    Ok(_) => {
                        return write_json_response(
                            &mut stream,
                            400,
                            json!({ "ok": false, "error": "请求体 JSON 必须为对象格式" }),
                            origin_opt,
                        )
                        .await;
                    }
                    Err(e) => {
                        return write_json_response(
                            &mut stream,
                            400,
                            json!({ "ok": false, "error": format!("请求体 JSON 解析失败: {e}") }),
                            origin_opt,
                        )
                        .await;
                    }
                }
            };
            let email_q = body_json
                .get("email")
                .and_then(|s| s.as_str())
                .or_else(|| req.query.get("email").map(|s| s.as_str()))
                .unwrap_or("")
                .trim()
                .to_lowercase();
            let id_q = body_json.get("accountId").and_then(|n| n.as_i64());

            if email_q.is_empty() && id_q.is_none() {
                return write_json_response(
                    &mut stream,
                    400,
                    json!({ "ok": false, "error": "缺少 email 或 accountId 参数" }),
                    origin_opt,
                )
                .await;
            }

            let target_opt = if !email_q.is_empty() {
                st.db
                    .find_accounts_by_email(&email_q)
                    .unwrap_or_default()
                    .into_iter()
                    .find(|a| is_visible_acc(a))
                    .or_else(|| {
                        id_q.and_then(|aid| st.db.get_account(aid).ok().flatten())
                            .filter(|a| is_visible_acc(a))
                    })
            } else if let Some(aid) = id_q {
                st.db
                    .get_account(aid)
                    .ok()
                    .flatten()
                    .filter(|a| is_visible_acc(a))
            } else {
                None
            };
            let Some(acc) = target_opt else {
                return write_json_response(
                    &mut stream,
                    404,
                    json!({ "ok": false, "error": "未找到目标邮箱账号" }),
                    origin_opt,
                )
                .await;
            };

            let aid = acc.account_id.unwrap_or(0);
            let email_copy = acc.email.clone();
            let summary = match run_exclusive_single_fetch(&st, &ent, acc).await {
                Some(s) => {
                    let _ = app.emit("local-api-mutated", ());
                    s
                }
                None => crate::domain::AccountFetchSummary {
                    account_id: aid,
                    email: email_copy,
                    status: crate::domain::AccountStatus::Success,
                    status_label: "已复用并发收件结果".to_string(),
                    detail: "主工作台刚刚完成该账号同步，已直接返回最新入库邮件".to_string(),
                    fetched_count: 0,
                    inserted_count: 0,
                },
            };
            let latest_msgs = st.db.list_messages(Some(aid), 5).unwrap_or_default();
            let latest_code = latest_msgs
                .iter()
                .flat_map(|m| m.matched_values.iter())
                .next()
                .cloned()
                .unwrap_or_default();
            let latest_link = latest_msgs
                .iter()
                .flat_map(|m| m.action_links.iter())
                .next()
                .cloned()
                .unwrap_or_default();

            write_json_response(
                &mut stream,
                200,
                json!({
                    "ok": summary.status == crate::domain::AccountStatus::Success,
                    "summary": summary,
                    "latestCode": latest_code,
                    "latestLink": latest_link,
                    "messages": latest_msgs,
                }),
                origin_opt,
            )
            .await
        }

        _ => {
            write_json_response(
                &mut stream,
                404,
                json!({
                    "ok": false,
                    "error": "Unknown endpoint. Supported: GET /api/v1/ping, /api/v1/code, /api/v1/messages, /api/v1/accounts, /api/v1/totp, POST /api/v1/accounts/import, POST /api/v1/fetch, POST /api/v1/tool, MCP /mcp & /mcp/sse"
                }),
                origin_opt,
            )
            .await
        }
    }
}
