use crate::db::Database;
use crate::domain::{EmailAccount, ProxyConfig, ProxySpeedOutcome, ProxyType, SecurityMode};
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use rand::Rng;
use std::collections::HashMap;
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;
use tokio_native_tls::TlsStream;

#[derive(Debug, Clone)]
pub struct ProxyRoute {
    pub identity: String,
    pub proxy: Option<ProxyConfig>,
}

pub struct RouteResolver {
    rr_counter: AtomicUsize,
}

impl RouteResolver {
    pub fn new() -> Self {
        Self {
            rr_counter: AtomicUsize::new(0),
        }
    }

    /// 解析账号网络路由：若绑定固定代理但代理不可用，严禁回退直连泄露本机 IP
    pub fn resolve(&self, db: &Database, account: &EmailAccount) -> Result<ProxyRoute, String> {
        if let Some(pid) = account.proxy_id {
            let proxy = db
                .get_proxy(pid)?
                .ok_or_else(|| "账号绑定的固定代理已被删除，已阻断直连以防泄露本机 IP".to_string())?;
            if !proxy.enabled {
                return Err("账号绑定的固定代理已禁用，已阻断直连以防泄露本机 IP".to_string());
            }
            return Ok(ProxyRoute {
                identity: format!("proxy:{}", proxy.identity()),
                proxy: Some(proxy),
            });
        }

        let settings = db.load_enterprise_settings();
        if settings.proxy_fetch_enabled {
            let enabled_proxies: Vec<ProxyConfig> = db
                .list_proxies()?
                .into_iter()
                .filter(|p| p.enabled)
                .collect();
            if !enabled_proxies.is_empty() {
                let idx = self.rr_counter.fetch_add(1, Ordering::Relaxed) % enabled_proxies.len();
                let chosen = enabled_proxies[idx].clone();
                return Ok(ProxyRoute {
                    identity: format!("proxy:{}", chosen.identity()),
                    proxy: Some(chosen),
                });
            }
        }

        Ok(ProxyRoute {
            identity: "direct".to_string(),
            proxy: None,
        })
    }
}

/// 按网络出口身份 (identity) 限制单 IP 并发与随机登录间隔的合规节流器
pub struct ComplianceThrottle {
    max_per_identity: usize,
    min_interval: f64,
    max_interval: f64,
    semaphores: Mutex<HashMap<String, Arc<Semaphore>>>,
    next_start: Mutex<HashMap<String, Instant>>,
}

impl ComplianceThrottle {
    pub fn new(max_per_identity: usize, min_interval: u32, max_interval: u32) -> Self {
        let min_f = min_interval as f64;
        let max_f = (max_interval as f64).max(min_f);
        Self {
            max_per_identity: max_per_identity.clamp(1, 50),
            min_interval: min_f,
            max_interval: max_f,
            semaphores: Mutex::new(HashMap::new()),
            next_start: Mutex::new(HashMap::new()),
        }
    }

    pub async fn acquire(&self, identity: &str) -> OwnedSemaphorePermit {
        let sem = {
            let mut guard = self.semaphores.lock().unwrap();
            guard
                .entry(identity.to_string())
                .or_insert_with(|| Arc::new(Semaphore::new(self.max_per_identity)))
                .clone()
        };
        let permit = sem.acquire_owned().await.expect("semaphore open");

        if self.max_interval > 0.0 {
            let wait_dur = {
                let mut guard = self.next_start.lock().unwrap();
                let now = Instant::now();
                let scheduled = guard.get(identity).copied().unwrap_or(now);
                let actual_start = if scheduled > now { scheduled } else { now };
                let jitter = if (self.max_interval - self.min_interval).abs() < f64::EPSILON {
                    self.min_interval
                } else {
                    rand::thread_rng().gen_range(self.min_interval..=self.max_interval)
                };
                guard.insert(
                    identity.to_string(),
                    actual_start + Duration::from_secs_f64(jitter),
                );
                actual_start.saturating_duration_since(now)
            };
            if !wait_dur.is_zero() {
                tokio::time::sleep(wait_dur).await;
            }
        }
        permit
    }
}

/// 统一异步字节流（兼容明文 TCP 与 SChannel TLS，便于协议层随时支持隐式 SSL 与显式 STARTTLS）
pub enum MailStream {
    Plain(TcpStream),
    Tls(TlsStream<TcpStream>),
}

impl AsyncRead for MailStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            MailStream::Plain(s) => Pin::new(s).poll_read(cx, buf),
            MailStream::Tls(s) => Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for MailStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            MailStream::Plain(s) => Pin::new(s).poll_write(cx, buf),
            MailStream::Tls(s) => Pin::new(s).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            MailStream::Plain(s) => Pin::new(s).poll_flush(cx),
            MailStream::Tls(s) => Pin::new(s).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            MailStream::Plain(s) => Pin::new(s).poll_shutdown(cx),
            MailStream::Tls(s) => Pin::new(s).poll_shutdown(cx),
        }
    }
}

/// 建立支持直连、HTTP CONNECT 代理、SOCKS5 代理（远端 DNS）的 TCP/TLS 连接
pub async fn connect_mail_stream(
    target_host: &str,
    target_port: u16,
    security: SecurityMode,
    proxy: Option<&ProxyConfig>,
    connect_timeout: Duration,
) -> Result<MailStream, String> {
    let tcp = timeout(
        connect_timeout,
        connect_raw_tcp(target_host, target_port, proxy),
    )
    .await
    .map_err(|_| "连接邮件服务器超时".to_string())??;

    if security == SecurityMode::Ssl {
        upgrade_tcp_to_tls(tcp, target_host, connect_timeout).await
    } else {
        Ok(MailStream::Plain(tcp))
    }
}

pub async fn upgrade_stream_starttls(
    stream: MailStream,
    target_host: &str,
    tls_timeout: Duration,
) -> Result<MailStream, String> {
    match stream {
        MailStream::Plain(tcp) => upgrade_tcp_to_tls(tcp, target_host, tls_timeout).await,
        MailStream::Tls(tls) => Ok(MailStream::Tls(tls)),
    }
}

async fn upgrade_tcp_to_tls(
    tcp: TcpStream,
    target_host: &str,
    tls_timeout: Duration,
) -> Result<MailStream, String> {
    let cx = native_tls::TlsConnector::new().map_err(|e| format!("初始化系统 TLS 失败: {e}"))?;
    let connector = tokio_native_tls::TlsConnector::from(cx);
    let tls = timeout(tls_timeout, connector.connect(target_host, tcp))
        .await
        .map_err(|_| "TLS 握手超时".to_string())?
        .map_err(|e| format!("TLS 证书或握手失败: {e}"))?;
    Ok(MailStream::Tls(tls))
}

async fn connect_raw_tcp(
    target_host: &str,
    target_port: u16,
    proxy: Option<&ProxyConfig>,
) -> Result<TcpStream, String> {
    let Some(proxy) = proxy else {
        return TcpStream::connect((target_host, target_port))
            .await
            .map_err(|e| format!("TCP 连接 {target_host}:{target_port} 失败: {e}"));
    };

    let mut stream = TcpStream::connect((proxy.host.as_str(), proxy.port))
        .await
        .map_err(|e| format!("无法连接代理服务器 {}:{}: {e}", proxy.host, proxy.port))?;

    match proxy.proxy_type {
        ProxyType::Http => {
            let auth_header = if !proxy.username.is_empty() {
                let cred = BASE64_STD.encode(format!("{}:{}", proxy.username, proxy.password));
                format!("Proxy-Authorization: Basic {cred}\r\n")
            } else {
                String::new()
            };
            let req = format!(
                "CONNECT {target_host}:{target_port} HTTP/1.1\r\nHost: {target_host}:{target_port}\r\n{auth_header}Proxy-Connection: Keep-Alive\r\n\r\n"
            );
            stream
                .write_all(req.as_bytes())
                .await
                .map_err(|e| format!("向 HTTP 代理发送 CONNECT 失败: {e}"))?;

            let mut resp = Vec::with_capacity(512);
            let mut byte = [0u8; 1];
            while !resp.ends_with(b"\r\n\r\n") {
                if resp.len() > 8192 {
                    return Err("HTTP 代理响应头过大".to_string());
                }
                let n = stream
                    .read(&mut byte)
                    .await
                    .map_err(|e| format!("读取 HTTP 代理响应失败: {e}"))?;
                if n == 0 {
                    return Err("HTTP 代理提前断开了连接".to_string());
                }
                resp.push(byte[0]);
            }
            let first_line = String::from_utf8_lossy(&resp)
                .lines()
                .next()
                .unwrap_or("")
                .to_string();
            if !first_line.contains(" 200 ") {
                return Err(format!("HTTP 代理隧道握手失败: {first_line}"));
            }
            Ok(stream)
        }
        ProxyType::Socks5 => {
            // Greeting
            let method_offer: &[u8] = if proxy.username.is_empty() {
                &[0x05, 0x01, 0x00]
            } else {
                &[0x05, 0x02, 0x00, 0x02]
            };
            stream
                .write_all(method_offer)
                .await
                .map_err(|e| format!("SOCKS5 握手发送失败: {e}"))?;
            let mut method_resp = [0u8; 2];
            stream
                .read_exact(&mut method_resp)
                .await
                .map_err(|e| format!("SOCKS5 握手读取失败: {e}"))?;
            if method_resp[0] != 0x05 {
                return Err("代理服务器不是有效的 SOCKS5 协议".to_string());
            }
            if method_resp[1] == 0x02 {
                // Username / Password auth (RFC 1929)
                let u = proxy.username.as_bytes();
                let p = proxy.password.as_bytes();
                if u.len() > 255 || p.len() > 255 {
                    return Err("SOCKS5 代理用户名或密码超过 255 字节".to_string());
                }
                let mut auth_pkt = Vec::with_capacity(3 + u.len() + p.len());
                auth_pkt.push(0x01);
                auth_pkt.push(u.len() as u8);
                auth_pkt.extend_from_slice(u);
                auth_pkt.push(p.len() as u8);
                auth_pkt.extend_from_slice(p);
                stream
                    .write_all(&auth_pkt)
                    .await
                    .map_err(|e| format!("SOCKS5 认证发送失败: {e}"))?;
                let mut auth_resp = [0u8; 2];
                stream
                    .read_exact(&mut auth_resp)
                    .await
                    .map_err(|e| format!("SOCKS5 认证读取失败: {e}"))?;
                if auth_resp[1] != 0x00 {
                    return Err("SOCKS5 代理用户名或密码认证失败".to_string());
                }
            } else if method_resp[1] != 0x00 {
                return Err("SOCKS5 代理拒绝了认证方式".to_string());
            }

            // CONNECT via Domain name (ATYP = 0x03, remote DNS!)
            let host_bytes = target_host.as_bytes();
            if host_bytes.len() > 255 {
                return Err("目标主机名过长".to_string());
            }
            let mut conn_req = Vec::with_capacity(7 + host_bytes.len());
            conn_req.extend_from_slice(&[0x05, 0x01, 0x00, 0x03, host_bytes.len() as u8]);
            conn_req.extend_from_slice(host_bytes);
            conn_req.extend_from_slice(&target_port.to_be_bytes());
            stream
                .write_all(&conn_req)
                .await
                .map_err(|e| format!("SOCKS5 CONNECT 发送失败: {e}"))?;

            let mut head = [0u8; 4];
            stream
                .read_exact(&mut head)
                .await
                .map_err(|e| format!("SOCKS5 CONNECT 响应失败: {e}"))?;
            if head[1] != 0x00 {
                return Err(format!("SOCKS5 代理无法连接目标服务器 (code={})", head[1]));
            }
            let skip_len = match head[3] {
                0x01 => 4 + 2,
                0x04 => 16 + 2,
                0x03 => {
                    let mut dlen = [0u8; 1];
                    stream
                        .read_exact(&mut dlen)
                        .await
                        .map_err(|e| format!("读取 SOCKS5 绑定域名长度失败: {e}"))?;
                    (dlen[0] as usize) + 2
                }
                _ => return Err("未知的 SOCKS5 地址类型".to_string()),
            };
            let mut discard = vec![0u8; skip_len];
            stream
                .read_exact(&mut discard)
                .await
                .map_err(|e| format!("读取 SOCKS5 绑定地址失败: {e}"))?;
            Ok(stream)
        }
    }
}

pub fn build_http_client(
    proxy: Option<&ProxyConfig>,
    timeout_secs: u64,
) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(timeout_secs))
        .connect_timeout(Duration::from_secs(timeout_secs.min(10)));

    if let Some(p) = proxy {
        let scheme = match p.proxy_type {
            ProxyType::Http => "http",
            ProxyType::Socks5 => "socks5h",
        };
        let raw_url = format!("{scheme}://{}:{}", p.host, p.port);
        let mut req_proxy =
            reqwest::Proxy::all(&raw_url).map_err(|e| format!("代理 URL 无效: {e}"))?;
        if !p.username.is_empty() {
            req_proxy = req_proxy.basic_auth(&p.username, &p.password);
        }
        builder = builder.proxy(req_proxy);
    }
    builder
        .build()
        .map_err(|e| format!("构建 HTTP 客户端失败: {e}"))
}

/// 解析多行代理导入文本：`IP:Port` 或 `IP:Port:User:Pass`
pub fn parse_proxy_lines(text: &str, proxy_type: ProxyType) -> Result<Vec<ProxyConfig>, String> {
    let mut out = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if out.len() >= 10_000 {
            return Err("单次最多导入 10000 条代理".to_string());
        }
        let parts: Vec<&str> = trimmed.splitn(4, ':').collect();
        if parts.len() < 2 || parts.len() == 3 {
            return Err(format!(
                "第 {} 行代理格式错误：必须为 IP:Port 或 IP:Port:User:Pass（用户名与密码必须同时提供）",
                idx + 1
            ));
        }
        let host = parts[0].trim();
        let port: u16 = parts[1]
            .trim()
            .parse()
            .ok()
            .filter(|&p| p > 0)
            .ok_or_else(|| format!("第 {} 行代理端口无效", idx + 1))?;
        let (username, password) = if parts.len() == 4 {
            let u = parts[2].trim();
            let pw = parts[3].trim();
            if u.is_empty() != pw.is_empty() {
                return Err(format!("第 {} 行代理用户名和密码必须同时提供", idx + 1));
            }
            (u.to_string(), pw.to_string())
        } else {
            (String::new(), String::new())
        };
        out.push(ProxyConfig {
            proxy_id: None,
            name: String::new(),
            proxy_type,
            host: host.to_string(),
            port,
            has_auth: !username.is_empty(),
            username,
            password,
            enabled: true,
            is_default: false,
            latency_ms: None,
            last_checked_at: None,
        });
    }
    Ok(out)
}

/// 探测单条 HTTP / SOCKS5 代理隧道的真实连通性与端到端握手延迟
pub async fn probe_proxy_latency(proxy: &ProxyConfig) -> ProxySpeedOutcome {
    let pid = proxy.proxy_id.unwrap_or(0);
    let targets = [
        ("outlook.office365.com", 993u16, Duration::from_secs(6)),
        ("imap.qq.com", 993u16, Duration::from_secs(5)),
    ];

    let mut last_err = String::new();
    for (host, port, dur) in targets {
        let started = Instant::now();
        match timeout(dur, connect_raw_tcp(host, port, Some(proxy))).await {
            Ok(Ok(mut stream)) => {
                let elapsed = started.elapsed().as_millis().max(1) as i64;
                let _ = stream.shutdown().await;
                return ProxySpeedOutcome {
                    proxy_id: pid,
                    ok: true,
                    latency_ms: Some(elapsed),
                    error: String::new(),
                };
            }
            Ok(Err(e)) => {
                last_err = e;
            }
            Err(_) => {
                last_err = "代理隧道握手超时".to_string();
            }
        }
    }

    ProxySpeedOutcome {
        proxy_id: pid,
        ok: false,
        latency_ms: None,
        error: last_err,
    }
}
