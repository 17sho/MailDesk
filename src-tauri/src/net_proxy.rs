use crate::db::Database;
use crate::domain::{
    EmailAccount, EnterpriseSettings, ProxyConfig, ProxySpeedOutcome, ProxyType, SecurityMode,
};
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use lru::LruCache;
use rand::Rng;
use std::collections::HashMap;
use std::io;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, RwLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;
use tokio_native_tls::TlsStream;

static GLOBAL_UPSTREAM_PROXY: OnceLock<RwLock<Option<ProxyConfig>>> = OnceLock::new();
static CHAIN_BRIDGES: OnceLock<Mutex<HashMap<String, u16>>> = OnceLock::new();
static PROXY_CACHE_EPOCH: AtomicU64 = AtomicU64::new(1);

/// 推进全局代理池与路由设置缓存版本号（在代理表或企业路由设置变更时触发快照即时失效）
pub fn bump_proxy_cache_epoch() {
    PROXY_CACHE_EPOCH.fetch_add(1, Ordering::SeqCst);
}

const HTTP_CLIENT_POOL_CAPACITY: usize = 64;
const HTTP_CLIENT_POOL_IDLE_TIMEOUT: Duration = Duration::from_secs(45);

type HttpClientCacheKey = (String, String, u64, bool);

static HTTP_CLIENT_POOL: LazyLock<Mutex<LruCache<HttpClientCacheKey, reqwest::Client>>> =
    LazyLock::new(|| {
        Mutex::new(LruCache::new(
            NonZeroUsize::new(HTTP_CLIENT_POOL_CAPACITY).expect("non-zero capacity"),
        ))
    });

#[cfg(test)]
static EXCLUSIVE_HTTP_POOL_TEST_TID: Mutex<Option<std::thread::ThreadId>> = Mutex::new(None);

#[cfg(test)]
fn is_http_pool_mutation_allowed_in_test() -> bool {
    EXCLUSIVE_HTTP_POOL_TEST_TID
        .lock()
        .map(|g| g.map(|tid| tid == std::thread::current().id()).unwrap_or(true))
        .unwrap_or(true)
}

#[cfg(test)]
pub struct ExclusiveHttpPoolTestGuard;

#[cfg(test)]
impl Drop for ExclusiveHttpPoolTestGuard {
    fn drop(&mut self) {
        if let Ok(mut g) = EXCLUSIVE_HTTP_POOL_TEST_TID.lock() {
            *g = None;
        }
    }
}

#[cfg(test)]
pub fn acquire_exclusive_http_pool_for_test() -> ExclusiveHttpPoolTestGuard {
    if let Ok(mut g) = EXCLUSIVE_HTTP_POOL_TEST_TID.lock() {
        *g = Some(std::thread::current().id());
    }
    ExclusiveHttpPoolTestGuard
}

/// 清空有界 LRU `reqwest::Client` 连接池缓存（在修改全局前置代理或清理/重置代理池时自动触发）
pub fn clear_http_client_cache() {
    #[cfg(test)]
    if !is_http_pool_mutation_allowed_in_test() {
        return;
    }
    if let Ok(mut guard) = HTTP_CLIENT_POOL.lock() {
        guard.clear();
    }
}

#[cfg(test)]
pub fn http_client_cache_len() -> usize {
    HTTP_CLIENT_POOL.lock().map(|g| g.len()).unwrap_or(0)
}

/// 同步更新全局前置中转代理配置（二级代理链：本机 -> 前置中转代理 -> 落地代理 -> 目标邮件服务器）
pub fn set_global_upstream_proxy(enabled: bool, raw_spec: &str) {
    let parsed = if enabled && !raw_spec.trim().is_empty() {
        parse_single_proxy_spec(raw_spec.trim(), ProxyType::Socks5)
    } else {
        None
    };
    let cell = GLOBAL_UPSTREAM_PROXY.get_or_init(|| RwLock::new(None));
    if let Ok(mut w) = cell.write() {
        *w = parsed;
    }
    clear_http_client_cache();
    bump_proxy_cache_epoch();
}

pub fn current_upstream_proxy() -> Option<ProxyConfig> {
    GLOBAL_UPSTREAM_PROXY
        .get()
        .and_then(|c| c.read().ok())
        .and_then(|g| g.clone())
}

/// 解析单条代理表达式（支持 `socks5://user:pass@ip:port`、`http://ip:port`、`ip:port`、`ip:port:user:pass`、`ip:port:user:pass:0|1|2`）
pub fn parse_single_proxy_spec(spec: &str, default_type: ProxyType) -> Option<ProxyConfig> {
    parse_proxy_lines(spec.trim(), default_type)
        .ok()
        .and_then(|mut v| v.drain(..).next())
}

#[derive(Debug, Clone)]
pub struct ProxyRoute {
    pub identity: String,
    pub proxy: Option<ProxyConfig>,
}

struct CachedProxySnapshot {
    epoch: u64,
    loaded_at: Instant,
    db_path: PathBuf,
    proxies: Arc<Vec<ProxyConfig>>,
    ent: EnterpriseSettings,
}

pub struct RouteResolver {
    rr_counter: AtomicUsize,
    /// 记录每个代理出口已累计分配的邮箱账号集合（用于「单 IP 最大带载邮箱数」自动轮换防封）
    ip_account_loads: Mutex<HashMap<String, std::collections::HashSet<i64>>>,
    /// 轻量已解密代理池与路由设置内存快照（消除高并发批处理下 $O(N \times P)$ 百万次重复 AES-GCM 解密）
    snapshot_cache: Mutex<Option<CachedProxySnapshot>>,
    /// 动态代理 API 批内自动补池互斥锁，防止并发协程同时耗尽配额时引发 API 请求风暴
    dynamic_refresh_lock: tokio::sync::Mutex<()>,
}

impl Default for RouteResolver {
    fn default() -> Self {
        Self::new()
    }
}

impl RouteResolver {
    pub fn new() -> Self {
        Self {
            rr_counter: AtomicUsize::new(0),
            ip_account_loads: Mutex::new(HashMap::new()),
            snapshot_cache: Mutex::new(None),
            dynamic_refresh_lock: tokio::sync::Mutex::new(()),
        }
    }

    pub async fn lock_dynamic_refresh(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.dynamic_refresh_lock.lock().await
    }

    pub fn reset_ip_loads(&self) {
        if let Ok(mut g) = self.ip_account_loads.lock() {
            g.clear();
        }
        if let Ok(mut c) = self.snapshot_cache.lock() {
            *c = None;
        }
        clear_http_client_cache();
        bump_proxy_cache_epoch();
    }

    fn load_cached_snapshot(
        &self,
        db: &Database,
    ) -> Result<(Arc<Vec<ProxyConfig>>, EnterpriseSettings), String> {
        let cur_epoch = PROXY_CACHE_EPOCH.load(Ordering::Acquire);
        let cur_path = db.path();
        if let Ok(guard) = self.snapshot_cache.lock() {
            if let Some(ref snap) = *guard {
                if snap.epoch == cur_epoch
                    && snap.loaded_at.elapsed() < Duration::from_secs(5)
                    && snap.db_path.as_path() == cur_path
                {
                    return Ok((Arc::clone(&snap.proxies), snap.ent.clone()));
                }
            }
        }

        let ent = db.load_enterprise_settings();
        let proxies = Arc::new(db.list_proxies()?);
        if PROXY_CACHE_EPOCH.load(Ordering::Acquire) == cur_epoch {
            if let Ok(mut guard) = self.snapshot_cache.lock() {
                *guard = Some(CachedProxySnapshot {
                    epoch: cur_epoch,
                    loaded_at: Instant::now(),
                    db_path: cur_path.to_path_buf(),
                    proxies: Arc::clone(&proxies),
                    ent: ent.clone(),
                });
            }
        }
        Ok((proxies, ent))
    }

    /// 判断指定账号当前是否已在在役动态代理池中绑定了未超载出口
    pub fn has_assigned_active_proxy(&self, db: &Database, account: &EmailAccount) -> bool {
        let Some(aid) = account.account_id.filter(|&id| id > 0) else {
            return false;
        };
        let Ok((list, _)) = self.load_cached_snapshot(db) else {
            return false;
        };
        let Ok(loads) = self.ip_account_loads.lock() else {
            return false;
        };
        list.iter().filter(|p| p.enabled).any(|p| {
            loads
                .get(&p.identity())
                .map(|set| set.contains(&aid))
                .unwrap_or(false)
        })
    }

    /// 判断当前待抓取账号是否需要在批处理中途触发动态代理 API 自动补池
    pub fn should_trigger_mid_batch_pool_refresh(
        &self,
        db: &Database,
        account: &EmailAccount,
    ) -> bool {
        if account.proxy_id.is_some() {
            return false;
        }
        let Ok((list, settings)) = self.load_cached_snapshot(db) else {
            return false;
        };
        if !settings.proxy_fetch_enabled || settings.proxy_api_url.trim().is_empty() {
            return false;
        }
        if self.has_assigned_active_proxy(db, account) {
            return false;
        }
        let enabled_cnt = list.iter().filter(|p| p.enabled).count();
        enabled_cnt == 0 || self.is_pool_quota_exhausted(db)
    }

    /// 检查当前动态代理池是否全部达到单 IP 最大带载上限（达到上限时可触发动态 API 自动换池）
    pub fn is_pool_quota_exhausted(&self, db: &Database) -> bool {
        let Ok((list, settings)) = self.load_cached_snapshot(db) else {
            return false;
        };
        if !settings.proxy_fetch_enabled || settings.proxy_max_accounts_per_ip == 0 {
            return false;
        }
        let enabled: Vec<&ProxyConfig> = list.iter().filter(|p| p.enabled).collect();
        if enabled.is_empty() {
            return true;
        }
        let Ok(loads) = self.ip_account_loads.lock() else {
            return false;
        };
        enabled.iter().all(|p| {
            loads
                .get(&p.identity())
                .map(|set| set.len() >= settings.proxy_max_accounts_per_ip)
                .unwrap_or(false)
        })
    }

    /// 解析账号网络路由：若绑定固定代理但代理不可用，严禁回退直连泄露本机 IP；全局池支持单 IP 带载上限轮换
    pub fn resolve(&self, db: &Database, account: &EmailAccount) -> Result<ProxyRoute, String> {
        if let Some(pid) = account.proxy_id {
            let cur_epoch = PROXY_CACHE_EPOCH.load(Ordering::Acquire);
            let cur_path = db.path();
            let cached_hit = self.snapshot_cache.lock().ok().and_then(|guard| {
                let snap = guard.as_ref()?;
                if snap.epoch == cur_epoch
                    && snap.loaded_at.elapsed() < Duration::from_secs(5)
                    && snap.db_path.as_path() == cur_path
                {
                    Some(
                        snap.proxies
                            .iter()
                            .find(|p| p.proxy_id == Some(pid))
                            .cloned(),
                    )
                } else {
                    None
                }
            });
            let proxy_opt = match cached_hit {
                Some(found_in_snap) => found_in_snap,
                None => db.get_proxy(pid)?,
            };
            let proxy = proxy_opt.ok_or_else(|| {
                "账号绑定的固定代理已被删除，已阻断直连以防泄露本机 IP".to_string()
            })?;
            if !proxy.enabled {
                return Err("账号绑定的固定代理已禁用，已阻断直连以防泄露本机 IP".to_string());
            }
            return Ok(ProxyRoute {
                identity: format!("proxy:{}", proxy.identity()),
                proxy: Some(proxy),
            });
        }

        let (proxies_arc, settings) = self.load_cached_snapshot(db)?;
        if settings.proxy_fetch_enabled {
            let enabled_proxies: Vec<&ProxyConfig> =
                proxies_arc.iter().filter(|p| p.enabled).collect();
            if !enabled_proxies.is_empty() {
                let max_load = settings.proxy_max_accounts_per_ip;
                let aid = account.account_id.unwrap_or(0);
                if max_load > 0 && aid > 0 {
                    if let Ok(mut loads) = self.ip_account_loads.lock() {
                        // 1. 若该账号此前已分配过某个在役代理，继续复用同一出口，不重复扣减名额
                        if let Some(existing) = enabled_proxies.iter().find(|p| {
                            loads
                                .get(&p.identity())
                                .map(|s| s.contains(&aid))
                                .unwrap_or(false)
                        }) {
                            return Ok(ProxyRoute {
                                identity: format!("proxy:{}", existing.identity()),
                                proxy: Some((*existing).clone()),
                            });
                        }
                        // 2. 轮询选取尚未达到单 IP 带载邮箱上限的代理节点
                        let start = self.rr_counter.fetch_add(1, Ordering::Relaxed);
                        for offset in 0..enabled_proxies.len() {
                            let cand = enabled_proxies[(start + offset) % enabled_proxies.len()];
                            let key = cand.identity();
                            let count = loads.get(&key).map(|s| s.len()).unwrap_or(0);
                            if count < max_load {
                                loads.entry(key.clone()).or_default().insert(aid);
                                return Ok(ProxyRoute {
                                    identity: format!("proxy:{key}"),
                                    proxy: Some(cand.clone()),
                                });
                            }
                        }
                    }
                }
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

async fn handshake_proxy_on_stream(
    stream: &mut TcpStream,
    proxy: &ProxyConfig,
    target_host: &str,
    target_port: u16,
) -> Result<(), String> {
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
            Ok(())
        }
        ProxyType::Socks5 => {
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
            Ok(())
        }
    }
}

/// 为底层 TCP 套接字启用操作系统级 Keepalive 心跳探测（60 秒空闲触发，15 秒探测间隔），
/// 消除系统休眠唤醒、NAT 会话静默老化或切网后的半开死连接。
pub fn apply_tcp_keepalive(stream: &TcpStream) {
    #[cfg(any(windows, unix))]
    {
        let sock_ref = socket2::SockRef::from(stream);
        let ka = socket2::TcpKeepalive::new().with_time(Duration::from_secs(60));
        #[cfg(any(
            windows,
            target_os = "linux",
            target_os = "macos",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "dragonfly",
            target_os = "illumos",
            target_os = "android",
            target_os = "ios",
        ))]
        let ka = ka.with_interval(Duration::from_secs(15));
        if sock_ref.set_tcp_keepalive(&ka).is_err() {
            let _ = sock_ref.set_keepalive(true);
        }
    }
}

async fn connect_raw_tcp(
    target_host: &str,
    target_port: u16,
    proxy: Option<&ProxyConfig>,
) -> Result<TcpStream, String> {
    let stream = connect_raw_tcp_inner(target_host, target_port, proxy).await?;
    apply_tcp_keepalive(&stream);
    Ok(stream)
}

async fn connect_raw_tcp_inner(
    target_host: &str,
    target_port: u16,
    proxy: Option<&ProxyConfig>,
) -> Result<TcpStream, String> {
    let is_loopback_target = target_host.eq_ignore_ascii_case("localhost")
        || target_host == "127.0.0.1"
        || target_host == "::1";

    let Some(proxy) = proxy else {
        if !is_loopback_target {
            if let Some(upstream) = current_upstream_proxy() {
                let mut stream = TcpStream::connect((upstream.host.as_str(), upstream.port))
                    .await
                    .map_err(|e| {
                        format!(
                            "无法连接前置中转代理 {}:{}: {e}",
                            upstream.host, upstream.port
                        )
                    })?;
                handshake_proxy_on_stream(&mut stream, &upstream, target_host, target_port)
                    .await?;
                return Ok(stream);
            }
        }
        return TcpStream::connect((target_host, target_port))
            .await
            .map_err(|e| format!("TCP 连接 {target_host}:{target_port} 失败: {e}"));
    };

    if let Some(upstream) = current_upstream_proxy() {
        if upstream.identity() != proxy.identity() {
            let mut stream = TcpStream::connect((upstream.host.as_str(), upstream.port))
                .await
                .map_err(|e| {
                    format!(
                        "无法连接前置中转代理 {}:{}: {e}",
                        upstream.host, upstream.port
                    )
                })?;
            handshake_proxy_on_stream(&mut stream, &upstream, &proxy.host, proxy.port)
                .await
                .map_err(|e| format!("前置中转代理跳转至落地代理 {}:{} 失败: {e}", proxy.host, proxy.port))?;
            handshake_proxy_on_stream(&mut stream, proxy, target_host, target_port).await?;
            return Ok(stream);
        }
    }

    let mut stream = TcpStream::connect((proxy.host.as_str(), proxy.port))
        .await
        .map_err(|e| format!("无法连接代理服务器 {}:{}: {e}", proxy.host, proxy.port))?;
    handshake_proxy_on_stream(&mut stream, proxy, target_host, target_port).await?;
    Ok(stream)
}

const LOCAL_BRIDGE_IDLE_TIMEOUT: Duration = Duration::from_secs(600);

struct BridgeActiveConnGuard(Arc<AtomicUsize>);

impl BridgeActiveConnGuard {
    fn acquire(counter: &Arc<AtomicUsize>) -> Self {
        counter.fetch_add(1, Ordering::SeqCst);
        Self(Arc::clone(counter))
    }
}

impl Drop for BridgeActiveConnGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// 为 reqwest HTTPS 客户端建立本机环回二级链式代理桥（127.0.0.1:<ephemeral> -> 前置中转代理 -> 落地代理）
fn ensure_local_chain_bridge(
    upstream: &ProxyConfig,
    landing: &ProxyConfig,
) -> Result<u16, String> {
    let key = format!(
        "{}:{}:{}->{}:{}",
        upstream.identity(),
        upstream.username,
        upstream.password,
        landing.identity(),
        landing.username
    );
    let map_mutex = CHAIN_BRIDGES.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = map_mutex.lock() {
        if let Some(&port) = guard.get(&key) {
            return Ok(port);
        }
    }

    let std_listener = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("绑定二级代理本地中转端口失败: {e}"))?;
    std_listener
        .set_nonblocking(true)
        .map_err(|e| format!("设置中转端口非阻塞失败: {e}"))?;
    let local_port = std_listener
        .local_addr()
        .map_err(|e| format!("读取本地中转端口失败: {e}"))?
        .port();

    if let Ok(mut guard) = map_mutex.lock() {
        if let Some(&existing_port) = guard.get(&key) {
            return Ok(existing_port);
        }
        guard.insert(key.clone(), local_port);
    }

    let up_clone = upstream.clone();
    let land_host = landing.host.clone();
    let land_port = landing.port;
    let key_for_task = key;

    tauri::async_runtime::spawn(async move {
        let Ok(listener) = tokio::net::TcpListener::from_std(std_listener) else {
            if let Some(m) = CHAIN_BRIDGES.get() {
                if let Ok(mut guard) = m.lock() {
                    if guard.get(&key_for_task) == Some(&local_port) {
                        guard.remove(&key_for_task);
                    }
                }
            }
            return;
        };
        let active_conns = Arc::new(AtomicUsize::new(0));
        loop {
            match timeout(LOCAL_BRIDGE_IDLE_TIMEOUT, listener.accept()).await {
                Ok(Ok((mut inbound, _))) => {
                    let conn_guard = BridgeActiveConnGuard::acquire(&active_conns);
                    let up = up_clone.clone();
                    let lh = land_host.clone();
                    tokio::spawn(async move {
                        let _guard = conn_guard;
                        let Ok(Ok(mut outbound)) = timeout(
                            Duration::from_secs(12),
                            TcpStream::connect((up.host.as_str(), up.port)),
                        )
                        .await
                        else {
                            return;
                        };
                        apply_tcp_keepalive(&outbound);
                        if timeout(
                            Duration::from_secs(12),
                            handshake_proxy_on_stream(&mut outbound, &up, &lh, land_port),
                        )
                        .await
                        .ok()
                        .and_then(|r| r.ok())
                        .is_some()
                        {
                            let _ =
                                tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
                        }
                    });
                }
                Ok(Err(_)) => break,
                Err(_) => {
                    if active_conns.load(Ordering::SeqCst) == 0 {
                        break;
                    }
                }
            }
        }
        if let Some(m) = CHAIN_BRIDGES.get() {
            if let Ok(mut guard) = m.lock() {
                if guard.get(&key_for_task) == Some(&local_port) {
                    guard.remove(&key_for_task);
                }
            }
        }
    });

    Ok(local_port)
}

fn proxy_cache_sig(p: Option<&ProxyConfig>) -> String {
    match p {
        Some(cfg) => {
            let scheme = match cfg.proxy_type {
                ProxyType::Http => "http",
                ProxyType::Socks5 => "socks5h",
            };
            format!(
                "{scheme}://{}:{}:{}@{}:{}",
                cfg.username.len(),
                cfg.username,
                cfg.password,
                cfg.host.trim().to_ascii_lowercase(),
                cfg.port
            )
        }
        None => "direct".to_string(),
    }
}

pub fn build_http_client(
    proxy: Option<&ProxyConfig>,
    timeout_secs: u64,
) -> Result<reqwest::Client, String> {
    build_http_client_with_options(proxy, timeout_secs, false, None)
}

/// 构建 HTTP 客户端；在直连模式下支持通过 `resolve_to_addrs` 绑定已通过 SSRF 校验的解析地址以防御 DNS Rebinding
pub fn build_http_client_pinned(
    proxy: Option<&ProxyConfig>,
    timeout_secs: u64,
    pinned_dns: Option<(&str, &[std::net::SocketAddr])>,
) -> Result<reqwest::Client, String> {
    build_http_client_with_options(proxy, timeout_secs, false, pinned_dns)
}

/// 构建或从容量为 64 的有界 LRU 池复用 `reqwest::Client`；
/// 对 `pinned_dns.is_none()` 的常规请求按 `(effective_proxy_url_and_auth_sig, upstream_sig, timeout_secs, allow_redirects)` 复用 HTTP/2 Keep-Alive TLS 连接；
/// 对 `pinned_dns.is_some()` 的 SSRF 防护钉死地址请求每次独立构造，不进入共享池。
pub fn build_http_client_with_options(
    proxy: Option<&ProxyConfig>,
    timeout_secs: u64,
    allow_redirects: bool,
    pinned_dns: Option<(&str, &[std::net::SocketAddr])>,
) -> Result<reqwest::Client, String> {
    let upstream_opt = current_upstream_proxy();
    let upstream_sig = proxy_cache_sig(upstream_opt.as_ref());
    let effective = proxy.cloned().or_else(|| upstream_opt.clone());

    let resolved_proxy_target: Option<(String, ProxyConfig)> = if let Some(p) = effective {
        let scheme = match p.proxy_type {
            ProxyType::Http => "http",
            ProxyType::Socks5 => "socks5h",
        };
        let raw_url = if let Some(ref upstream) = upstream_opt
            .as_ref()
            .filter(|u| u.identity() != p.identity())
        {
            let bridge_port = ensure_local_chain_bridge(upstream, &p)?;
            format!("{scheme}://127.0.0.1:{bridge_port}")
        } else {
            format!("{scheme}://{}:{}", p.host, p.port)
        };
        Some((raw_url, p))
    } else {
        None
    };

    let cache_key = if pinned_dns.is_none() {
        let eff_sig = match resolved_proxy_target.as_ref() {
            Some((raw_url, p)) => format!(
                "{raw_url}|auth={}:{}:{}",
                p.username.len(),
                p.username,
                p.password
            ),
            None => "direct".to_string(),
        };
        let key = (eff_sig, upstream_sig, timeout_secs, allow_redirects);
        if let Ok(mut guard) = HTTP_CLIENT_POOL.lock() {
            if let Some(cached) = guard.get(&key) {
                return Ok(cached.clone());
            }
        }
        Some(key)
    } else {
        None
    };

    let redirect_policy = if allow_redirects {
        reqwest::redirect::Policy::limited(10)
    } else {
        reqwest::redirect::Policy::none()
    };

    let mut builder = reqwest::Client::builder()
        .redirect(redirect_policy)
        .pool_idle_timeout(HTTP_CLIENT_POOL_IDLE_TIMEOUT)
        .timeout(Duration::from_secs(timeout_secs))
        .connect_timeout(Duration::from_secs(timeout_secs.min(10)));

    if let Some((raw_url, p)) = resolved_proxy_target {
        let mut req_proxy =
            reqwest::Proxy::all(&raw_url).map_err(|e| format!("代理 URL 无效: {e}"))?;
        if !p.username.is_empty() {
            req_proxy = req_proxy.basic_auth(&p.username, &p.password);
        }
        req_proxy = req_proxy.no_proxy(reqwest::NoProxy::from_string("localhost,127.0.0.1,::1"));
        builder = builder.proxy(req_proxy);
    } else if let Some((domain, addrs)) = pinned_dns {
        let clean_domain = domain.trim().trim_matches(|c| c == '[' || c == ']');
        if !clean_domain.is_empty()
            && !addrs.is_empty()
            && clean_domain.parse::<std::net::IpAddr>().is_err()
        {
            builder = builder.resolve_to_addrs(clean_domain, addrs);
        }
    }

    let client = builder
        .build()
        .map_err(|e| format!("构建 HTTP 客户端失败: {e}"))?;

    if let Some(key) = cache_key {
        #[cfg(test)]
        let allow_put = is_http_pool_mutation_allowed_in_test();
        #[cfg(not(test))]
        let allow_put = true;
        if allow_put {
            if let Ok(mut guard) = HTTP_CLIENT_POOL.lock() {
                guard.put(key, client.clone());
            }
        }
    }
    Ok(client)
}

/// 解析多行代理导入文本：兼容 `IP:Port`、`IP:Port:User:Pass`、`IP:Port:User:Pass:0|1(心蓝格式)` 以及 `socks5://user:pass@ip:port` URL
pub fn parse_proxy_lines(text: &str, proxy_type: ProxyType) -> Result<Vec<ProxyConfig>, String> {
    let mut out = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let trimmed = raw.trim().trim_end_matches(',');
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if out.len() >= 10_000 {
            return Err("单次最多导入 10000 条代理".to_string());
        }

        if trimmed.contains("://") {
            let parsed_url = url::Url::parse(trimmed)
                .map_err(|e| format!("第 {} 行代理 URL 格式错误: {e}", idx + 1))?;
            let ptype = if parsed_url.scheme().to_ascii_lowercase().starts_with("socks") {
                ProxyType::Socks5
            } else {
                ProxyType::Http
            };
            let host = parsed_url
                .host_str()
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("第 {} 行代理缺少主机地址", idx + 1))?
                .to_string();
            let port = parsed_url
                .port()
                .filter(|&p| p > 0)
                .ok_or_else(|| format!("第 {} 行代理端口无效", idx + 1))?;
            let username = parsed_url.username().to_string();
            let password = parsed_url.password().unwrap_or("").to_string();
            if username.is_empty() != password.is_empty() {
                return Err(format!("第 {} 行代理用户名和密码必须同时提供", idx + 1));
            }
            out.push(ProxyConfig {
                proxy_id: None,
                name: String::new(),
                proxy_type: ptype,
                host,
                port,
                has_auth: !username.is_empty(),
                username,
                password,
                enabled: true,
                is_default: false,
                latency_ms: None,
                last_checked_at: None,
            });
            continue;
        }

        let raw_cols: Vec<&str> = trimmed.split(':').collect();
        // 兼容心蓝五段格式 IP:Port:User:Pass:Type(0=HTTP, 1=SOCKS5, 2=HTTPS)
        let (effective_type, parts): (ProxyType, Vec<String>) = if raw_cols.len() == 5
            && matches!(raw_cols[4].trim(), "0" | "1" | "2")
        {
            let t = if raw_cols[4].trim() == "1" {
                ProxyType::Socks5
            } else {
                ProxyType::Http
            };
            (
                t,
                raw_cols[..4].iter().map(|s| (*s).to_string()).collect(),
            )
        } else {
            (
                proxy_type,
                trimmed.splitn(4, ':').map(|s| s.to_string()).collect(),
            )
        };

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
            proxy_type: effective_type,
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

const MAX_REMOTE_PROXY_API_BYTES: usize = 2 * 1024 * 1024;

async fn read_response_text_limited(
    mut resp: reqwest::Response,
    max_bytes: usize,
) -> Result<String, String> {
    if let Some(cl) = resp.content_length() {
        if cl > max_bytes as u64 {
            return Err(format!(
                "代理 API 响应体积过大 ({cl} 字节)，已超过 {} MiB 安全上限",
                max_bytes / (1024 * 1024)
            ));
        }
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("读取代理 API 响应失败: {e}"))?
    {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(format!(
                "代理 API 响应流超过 {} MiB 安全上限，已中止读取",
                max_bytes / (1024 * 1024)
            ));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn build_direct_http_client_pinned(
    timeout_secs: u64,
    domain: &str,
    addrs: &[std::net::SocketAddr],
) -> Result<reqwest::Client, String> {
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(timeout_secs))
        .connect_timeout(Duration::from_secs(timeout_secs.min(8)))
        .no_proxy();
    let clean_domain = domain.trim().trim_matches(|c| c == '[' || c == ']');
    if !clean_domain.is_empty()
        && !addrs.is_empty()
        && clean_domain.parse::<std::net::IpAddr>().is_err()
    {
        builder = builder.resolve_to_addrs(clean_domain, addrs);
    }
    builder
        .build()
        .map_err(|e| format!("构建直连 HTTP 客户端失败: {e}"))
}

/// 从远程动态代理商 API URL 拉取短效代理列表（兼容纯文本按行 `IP:Port` 及常见代理商 JSON `data` 数组）
pub async fn fetch_proxies_from_remote_api(
    api_url: &str,
    default_type: ProxyType,
) -> Result<Vec<ProxyConfig>, String> {
    let trimmed_url = api_url.trim();
    if trimmed_url.is_empty() {
        return Err("动态代理 API 提取链接不能为空".to_string());
    }
    let parsed_u = url::Url::parse(trimmed_url)
        .map_err(|e| format!("动态代理 API 链接格式无效: {e}"))?;
    if !matches!(parsed_u.scheme(), "http" | "https") {
        return Err("动态代理 API 链接仅支持 http:// 或 https://".to_string());
    }
    let host_owned = parsed_u
        .host_str()
        .ok_or_else(|| "动态代理 API 缺少域名或主机".to_string())?
        .to_string();
    let port = parsed_u.port_or_known_default().unwrap_or(80);
    let has_upstream = current_upstream_proxy().is_some();

    let host_for_primary = host_owned.clone();
    let primary_addrs = tokio::task::spawn_blocking(move || {
        crate::enterprise::resolve_verified_outbound_addrs(&host_for_primary, port, has_upstream)
    })
    .await
    .map_err(|e| format!("代理 API DNS 校验任务异常: {e}"))??;

    let client = if has_upstream {
        build_http_client_pinned(None, 15, None)?
    } else {
        build_http_client_pinned(None, 15, Some((&host_owned, &primary_addrs)))?
    };

    let primary_attempt: Result<(reqwest::StatusCode, String), String> = async {
        let resp = client
            .get(trimmed_url)
            .header("User-Agent", "MailDesk/1.6")
            .send()
            .await
            .map_err(|e| format!("请求动态代理 API 失败: {e}"))?;
        let st = resp.status();
        let text = read_response_text_limited(resp, MAX_REMOTE_PROXY_API_BYTES).await?;
        Ok((st, text))
    }
    .await;

    // 若开启了前置代理（如海外 Clash 节点），部分国内代理商提取 API 会因 IP 白名单拦截海外出口；
    // 当走前置代理请求失败或返回非 2xx 时，仅针对代理商提取 API 自动回退一次本机直连提取（同样必须通过公网 DNS 校验并钉死 IP + 禁用重定向）
    let (status, body) = match primary_attempt {
        Ok((st, text)) if st.is_success() => (st, text),
        other if has_upstream => {
            let host_for_direct = host_owned.clone();
            let direct_addrs_res = tokio::task::spawn_blocking(move || {
                crate::enterprise::resolve_verified_outbound_addrs(&host_for_direct, port, false)
            })
            .await
            .map_err(|e| format!("代理 API 直连回退 DNS 校验异常: {e}"))
            .and_then(|r| r);

            match direct_addrs_res {
                Ok(direct_addrs) => {
                    if let Ok(direct_client) =
                        build_direct_http_client_pinned(15, &host_owned, &direct_addrs)
                    {
                        if let Ok(resp) = direct_client
                            .get(trimmed_url)
                            .header("User-Agent", "MailDesk/1.6")
                            .send()
                            .await
                        {
                            let st = resp.status();
                            if let Ok(text) =
                                read_response_text_limited(resp, MAX_REMOTE_PROXY_API_BYTES).await
                            {
                                if st.is_success() {
                                    (st, text)
                                } else {
                                    other?
                                }
                            } else {
                                other?
                            }
                        } else {
                            other?
                        }
                    } else {
                        other?
                    }
                }
                Err(ssrf_err) => {
                    if other.is_err() {
                        return Err(ssrf_err);
                    }
                    other?
                }
            }
        }
        Ok((st, text)) => (st, text),
        Err(e) => return Err(e),
    };
    if !status.is_success() {
        let brief: String = body.chars().take(160).collect();
        return Err(format!("代理 API 返回 HTTP {status}: {brief}"));
    }

    parse_proxies_from_api_body(body.trim(), default_type)
}

/// 解析动态代理 API 返回体（兼容纯文本按行格式及带 `user`/`username`/`account` 与 `pass`/`password`/`pwd` 的 JSON 数组）
pub(crate) fn parse_proxies_from_api_body(
    trimmed_body: &str,
    default_type: ProxyType,
) -> Result<Vec<ProxyConfig>, String> {
    if trimmed_body.starts_with('{') || trimmed_body.starts_with('[') {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed_body) {
            let mut extracted_lines = Vec::new();
            let arr_opt = val
                .as_array()
                .or_else(|| val.get("data").and_then(|d| d.as_array()))
                .or_else(|| val.get("list").and_then(|d| d.as_array()))
                .or_else(|| val.get("proxies").and_then(|d| d.as_array()))
                .or_else(|| val.get("result").and_then(|d| d.as_array()))
                .or_else(|| {
                    val.get("data")
                        .and_then(|d| {
                            d.get("proxy_list")
                                .or_else(|| d.get("list"))
                                .or_else(|| d.get("proxies"))
                        })
                        .and_then(|l| l.as_array())
                });
            if let Some(arr) = arr_opt {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        extracted_lines.push(s.to_string());
                    } else if let Some(obj) = item.as_object() {
                        let ip = obj
                            .get("ip")
                            .or_else(|| obj.get("host"))
                            .or_else(|| obj.get("server"))
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .unwrap_or("");
                        let port_str = obj
                            .get("port")
                            .map(|v| {
                                v.as_u64()
                                    .map(|n| n.to_string())
                                    .or_else(|| v.as_str().map(|s| s.trim().to_string()))
                                    .unwrap_or_default()
                            })
                            .unwrap_or_default();
                        let user = obj
                            .get("user")
                            .or_else(|| obj.get("username"))
                            .or_else(|| obj.get("account"))
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .unwrap_or("");
                        let pass = obj
                            .get("pass")
                            .or_else(|| obj.get("password"))
                            .or_else(|| obj.get("pwd"))
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .unwrap_or("");
                        if !ip.is_empty() && !port_str.is_empty() {
                            if !user.is_empty() && !pass.is_empty() {
                                if ip.contains(':') && !ip.starts_with('[') {
                                    let scheme = match default_type {
                                        ProxyType::Socks5 => "socks5",
                                        ProxyType::Http => "http",
                                    };
                                    let u_enc: String =
                                        url::form_urlencoded::byte_serialize(user.as_bytes())
                                            .collect();
                                    let p_enc: String =
                                        url::form_urlencoded::byte_serialize(pass.as_bytes())
                                            .collect();
                                    extracted_lines
                                        .push(format!("{scheme}://{u_enc}:{p_enc}@[{ip}]:{port_str}"));
                                } else {
                                    extracted_lines.push(format!("{ip}:{port_str}:{user}:{pass}"));
                                }
                            } else {
                                extracted_lines.push(format!("{ip}:{port_str}"));
                            }
                        }
                    }
                }
            }
            if !extracted_lines.is_empty() {
                return parse_proxy_lines(&extracted_lines.join("\n"), default_type);
            }
        }
    }

    let parsed = parse_proxy_lines(trimmed_body, default_type)?;
    if parsed.is_empty() {
        let brief: String = trimmed_body.chars().take(120).collect();
        return Err(format!("代理 API 未返回有效 IP:Port 内容（响应预览: {brief}）"));
    }
    Ok(parsed)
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

static WEBVIEW_SOCKS5_BRIDGES: OnceLock<Mutex<HashMap<String, u16>>> = OnceLock::new();
static ACTIVE_LOCAL_OAUTH_CALLBACK_PORTS: std::sync::LazyLock<Mutex<HashMap<u16, usize>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

/// 活跃本地 OAuth 回调端口守卫：Drop 时自动从本地 WebView SOCKS5 环回桥白名单注销
pub struct LocalCallbackPortGuard {
    port: u16,
}

impl Drop for LocalCallbackPortGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = ACTIVE_LOCAL_OAUTH_CALLBACK_PORTS.lock() {
            if let Some(cnt) = guard.get_mut(&self.port) {
                if *cnt <= 1 {
                    guard.remove(&self.port);
                } else {
                    *cnt -= 1;
                }
            }
        }
    }
}

pub fn register_local_oauth_callback_port(port: u16) -> LocalCallbackPortGuard {
    if port > 0 {
        if let Ok(mut guard) = ACTIVE_LOCAL_OAUTH_CALLBACK_PORTS.lock() {
            *guard.entry(port).or_insert(0) += 1;
        }
    }
    LocalCallbackPortGuard { port }
}

pub fn is_local_oauth_callback_port_active(port: u16) -> bool {
    if port == 0 {
        return false;
    }
    ACTIVE_LOCAL_OAUTH_CALLBACK_PORTS
        .lock()
        .map(|g| g.get(&port).copied().unwrap_or(0) > 0)
        .unwrap_or(false)
}

fn is_loopback_socks5_target(dest_host: &str) -> bool {
    let clean = dest_host
        .trim()
        .trim_end_matches('.')
        .trim_matches(|c| c == '[' || c == ']')
        .to_ascii_lowercase();
    if clean == "localhost"
        || clean.ends_with(".localhost")
        || clean == "127.0.0.1"
        || clean == "::1"
        || clean == "0.0.0.0"
        || clean == "::"
    {
        return true;
    }
    if let Ok(ip) = clean.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => v4.is_loopback() || v4.is_unspecified(),
            std::net::IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    || v6
                        .to_ipv4_mapped()
                        .map(|v4| v4.is_loopback() || v4.is_unspecified())
                        .unwrap_or(false)
            }
        };
    }
    false
}

/// 为隔离内嵌 WebView2 窗口构建本地免密 SOCKS5 环回桥：
/// - 若窗口绑定了专属落地代理 (`proxy == Some(p)`)，连接时走 `当前最新全局前置代理(若有) -> p -> 目标`；
/// - 若窗口未绑定专属落地代理 (`proxy == None`)，桥接协程不静态钉死旧前置快照，而是在每次连接时动态读取最新 `current_upstream_proxy()`，
///   彻底避免用户在设置中切换全局前置代理后发生 `新前置 -> 旧前置` 错误双跳串联。
pub fn ensure_local_webview_socks5_bridge(
    proxy: Option<&ProxyConfig>,
) -> Result<Option<url::Url>, String> {
    if proxy.is_none() && current_upstream_proxy().is_none() {
        return Ok(None);
    }

    let key = match proxy {
        Some(p) => format!("dedicated:{}:{}:{}", p.identity(), p.username, p.password),
        None => "__dynamic_global_upstream__".to_string(),
    };

    let map_mutex = WEBVIEW_SOCKS5_BRIDGES.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = map_mutex.lock() {
        if let Some(&port) = guard.get(&key) {
            return url::Url::parse(&format!("socks5://127.0.0.1:{port}"))
                .map(Some)
                .map_err(|e| e.to_string());
        }
    }

    let std_listener = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("绑定 WebView 本地隔离代理桥端口失败: {e}"))?;
    std_listener
        .set_nonblocking(true)
        .map_err(|e| format!("设置隔离代理桥端口非阻塞失败: {e}"))?;
    let local_port = std_listener
        .local_addr()
        .map_err(|e| format!("读取隔离代理桥端口失败: {e}"))?
        .port();

    if let Ok(mut guard) = map_mutex.lock() {
        if let Some(&existing_port) = guard.get(&key) {
            return url::Url::parse(&format!("socks5://127.0.0.1:{existing_port}"))
                .map(Some)
                .map_err(|e| e.to_string());
        }
        guard.insert(key.clone(), local_port);
    }

    let dedicated_for_task: Option<ProxyConfig> = proxy.cloned();
    let key_for_task = key;
    tauri::async_runtime::spawn(async move {
        let Ok(listener) = tokio::net::TcpListener::from_std(std_listener) else {
            if let Some(m) = WEBVIEW_SOCKS5_BRIDGES.get() {
                if let Ok(mut guard) = m.lock() {
                    if guard.get(&key_for_task) == Some(&local_port) {
                        guard.remove(&key_for_task);
                    }
                }
            }
            return;
        };
        let active_conns = Arc::new(AtomicUsize::new(0));
        loop {
            match timeout(LOCAL_BRIDGE_IDLE_TIMEOUT, listener.accept()).await {
                Ok(Ok((mut inbound, _))) => {
                    let conn_guard = BridgeActiveConnGuard::acquire(&active_conns);
                    let dedicated_clone = dedicated_for_task.clone();
                    tokio::spawn(async move {
                        let _guard = conn_guard;
                        let _ = handle_local_webview_socks5_client_opt(
                            &mut inbound,
                            dedicated_clone.as_ref(),
                        )
                        .await;
                    });
                }
                Ok(Err(_)) => break,
                Err(_) => {
                    if active_conns.load(Ordering::SeqCst) == 0 {
                        break;
                    }
                }
            }
        }
        if let Some(m) = WEBVIEW_SOCKS5_BRIDGES.get() {
            if let Ok(mut guard) = m.lock() {
                if guard.get(&key_for_task) == Some(&local_port) {
                    guard.remove(&key_for_task);
                }
            }
        }
    });

    url::Url::parse(&format!("socks5://127.0.0.1:{local_port}"))
        .map(Some)
        .map_err(|e| e.to_string())
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) async fn handle_local_webview_socks5_client(
    inbound: &mut TcpStream,
    proxy: &ProxyConfig,
) -> Result<(), String> {
    handle_local_webview_socks5_client_opt(inbound, Some(proxy)).await
}

pub(crate) async fn handle_local_webview_socks5_client_opt(
    inbound: &mut TcpStream,
    dedicated_proxy: Option<&ProxyConfig>,
) -> Result<(), String> {
    let mut hdr = [0u8; 2];
    timeout(Duration::from_secs(8), inbound.read_exact(&mut hdr))
        .await
        .map_err(|_| "SOCKS5 握手超时".to_string())?
        .map_err(|e| e.to_string())?;
    if hdr[0] != 0x05 {
        return Err("非 SOCKS5 握手".to_string());
    }
    let nmethods = hdr[1] as usize;
    if nmethods > 0 {
        let mut methods = vec![0u8; nmethods];
        timeout(Duration::from_secs(8), inbound.read_exact(&mut methods))
            .await
            .map_err(|_| "读取 SOCKS5 方法超时".to_string())?
            .map_err(|e| e.to_string())?;
    }
    inbound
        .write_all(&[0x05, 0x00])
        .await
        .map_err(|e| e.to_string())?;

    let mut req = [0u8; 4];
    timeout(Duration::from_secs(10), inbound.read_exact(&mut req))
        .await
        .map_err(|_| "读取 SOCKS5 请求头超时".to_string())?
        .map_err(|e| e.to_string())?;
    if req[0] != 0x05 || req[1] != 0x01 {
        let _ = inbound
            .write_all(&[0x05, 0x07, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
            .await;
        return Err("仅支持 SOCKS5 CONNECT".to_string());
    }

    let dest_host = match req[3] {
        0x01 => {
            let mut ip = [0u8; 4];
            inbound
                .read_exact(&mut ip)
                .await
                .map_err(|e| e.to_string())?;
            format!("{}.{}.{}.{}", ip[0], ip[1], ip[2], ip[3])
        }
        0x03 => {
            let mut len_b = [0u8; 1];
            inbound
                .read_exact(&mut len_b)
                .await
                .map_err(|e| e.to_string())?;
            let mut dom = vec![0u8; len_b[0] as usize];
            inbound
                .read_exact(&mut dom)
                .await
                .map_err(|e| e.to_string())?;
            String::from_utf8_lossy(&dom).into_owned()
        }
        0x04 => {
            let mut ip6 = [0u8; 16];
            inbound
                .read_exact(&mut ip6)
                .await
                .map_err(|e| e.to_string())?;
            std::net::Ipv6Addr::from(ip6).to_string()
        }
        _ => {
            let _ = inbound
                .write_all(&[0x05, 0x08, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await;
            return Err("不支持的 SOCKS5 地址类型".to_string());
        }
    };

    let mut port_b = [0u8; 2];
    inbound
        .read_exact(&mut port_b)
        .await
        .map_err(|e| e.to_string())?;
    let dest_port = u16::from_be_bytes(port_b);

    let is_local_target = is_loopback_socks5_target(&dest_host);

    let outbound_res = if is_local_target {
        if !is_local_oauth_callback_port_active(dest_port) {
            let _ = inbound
                .write_all(&[0x05, 0x02, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await;
            return Err(format!(
                "本地 SOCKS5 代理桥拒绝访问未注册的本机端口 {dest_port}"
            ));
        }
        let prefer_v6 = dest_host.trim().trim_matches(|c| c == '[' || c == ']') == "::1";
        let connect_fut = async {
            if prefer_v6 {
                match TcpStream::connect(("::1", dest_port)).await {
                    Ok(s) => Ok(s),
                    Err(_) => TcpStream::connect(("127.0.0.1", dest_port)).await,
                }
            } else {
                match TcpStream::connect(("127.0.0.1", dest_port)).await {
                    Ok(s) => Ok(s),
                    Err(_) => TcpStream::connect(("::1", dest_port)).await,
                }
            }
        };
        timeout(Duration::from_secs(6), connect_fut)
            .await
            .map_err(|_| "本地回调连接超时".to_string())
            .and_then(|r| r.map_err(|e| e.to_string()))
    } else {
        timeout(
            Duration::from_secs(18),
            connect_raw_tcp(&dest_host, dest_port, dedicated_proxy),
        )
        .await
        .map_err(|_| format!("通过代理连接 {dest_host}:{dest_port} 超时"))?
    };

    let mut outbound = match outbound_res {
        Ok(s) => s,
        Err(e) => {
            let _ = inbound
                .write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                .await;
            return Err(e);
        }
    };

    inbound
        .write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
        .await
        .map_err(|e| e.to_string())?;
    let _ = tokio::io::copy_bidirectional(inbound, &mut outbound).await;
    Ok(())
}
