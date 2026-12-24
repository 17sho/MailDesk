# Security Policy / 安全政策与架构声明

**[English](#english) · [简体中文](#简体中文)**

---

<a id="english"></a>

## 🇺🇸 Security Policy (English)

### Supported Versions

| Version / Branch | Support Status | Architecture |
| :--- | :--- | :--- |
| `v1.6.x` (`main`) | ✅ **Actively Maintained** | Tauri v2 + Rust + React 19 + SQLite WAL |
| `v0.4.x` (`legacy/python-v0.4.1`) | 🗄️ Archived Reference Only | Python 3.12 + PySide6 + QtWebEngine |

### Local Data & Credential Security Design

1. **OS / Hardware-Bound Master Key**:
   - **Windows**: The 32-byte `AES-256-GCM` random master key is bound to the current Windows user session via `Windows DPAPI` (`CryptProtectData`) and stored in `MailDesk Data/master.key.dpapi`.
   - **macOS**: The 32-byte `AES-256-GCM` master key is stored inside the user's **macOS Keychain** (`com.maildesk.credentials.master-key`), while `master.key.keychain` stores only a non-sensitive account marker.
2. **Cross-Device Encrypted Migration Archives (`.mdbak`)**:
   - Encrypted using `PBKDF2-HMAC-SHA256` (`210,000` iterations + 16-byte random salt) paired with `AES-256-GCM` (12-byte random nonce + authentication tag) for offline Windows ⇄ macOS migration.
3. **Zero-Trust Sandboxed HTML Mail Rendering**:
   - External HTML emails are sanitized on the Rust backend and rendered inside an isolated `sandbox` `<iframe>` with script execution, form submission, tracking pixels, and default browser context menus disabled, plus SSRF-guarded remote image magic-byte validation.
4. **Local Loopback API & Constant-Time Token Verification**:
   - The optional local automation HTTP API binds strictly to `127.0.0.1` and enforces constant-time token comparison against unauthorized local cross-origin requests.
5. **Ed25519 Signature-Verified Auto-Updates**:
   - In-app updates trust only official GitHub HTTPS endpoints and verify `MailDesk-update-manifest-v1.json` + `.sig` against the embedded offline `Ed25519` public key and `SHA-256` checksums before atomic replacement.
6. **Automatic Log Redaction**:
   - Runtime logs and diagnostic exports automatically redact passwords, `Authorization` / `Bearer` tokens, `Refresh Tokens`, proxy secrets, and local OS username paths.

### Reporting a Vulnerability

Please **do not** include live credentials or directly exploitable payloads in public GitHub Issues. Report potential security vulnerabilities privately via **GitHub Security Advisories**.

---

<a id="简体中文"></a>

## 🇨🇳 安全政策与架构声明（简体中文）

### 受支持的版本

| 版本分支 | 支持状态 | 技术架构 |
| :--- | :--- | :--- |
| `v1.6.x` (`main`) | ✅ **当前活跃维护** | Tauri v2 + Rust + React 19 + SQLite WAL |
| `v0.4.x` (`legacy/python-v0.4.1`) | 🗄️ 历史归档（仅保留参考） | Python 3.12 + PySide6 + QtWebEngine |

### 本地数据与凭据安全设计

1. **系统级硬件/用户绑定主密钥**：
   - **Windows**：32 字节 `AES-256-GCM` 随机主密钥由系统 `Windows DPAPI` (`CryptProtectData`) 绑定至当前登录系统账户，存储于 `MailDesk Data/master.key.dpapi`。
   - **macOS**：32 字节 `AES-256-GCM` 随机主密钥存放于当前用户的 **macOS 钥匙串 (`Keychain`)**（服务标识 `com.maildesk.credentials.master-key`），本地 `master.key.keychain` 仅记录非敏感账户哈希标记。
2. **跨设备加密迁移包 (`.mdbak`)**：
   - 采用 `PBKDF2-HMAC-SHA256`（`210,000` 轮迭代 + 16 字节随机盐）派生密钥配合 `AES-256-GCM`（12 字节随机 Nonce + 认证标签）封装，支持在 Windows 与 macOS 之间离线安全迁移。
3. **HTML 邮件零信任隔离渲染**：
   - 所有外部邮件 HTML 均经后端消毒并在前端 `sandbox` 隔离 `<iframe>`（禁用脚本执行、禁用外部表单提交、默认拦截追踪像素远程图片、拦截原生浏览器上下文菜单）中渲染，外部图片经公网 SSRF 防护与文件魔数校验。
4. **本机环回 API 与常量时间鉴权**：
   - 可选的本地 HTTP API 严格仅绑定本机环回 `127.0.0.1`，并对访问令牌执行常量时间比对校验。
5. **Ed25519 签名校验在线更新**：
   - 应用内更新仅信任 GitHub 官方 HTTPS 域名，并强制使用客户端内置 `Ed25519` 公钥验证 `MailDesk-update-manifest-v1.json` 与 `.sig` 签名，逐字节校验目标安装包文件大小与 `SHA-256` 摘要通过后才允许执行原子替换。
6. **全链路日志脱敏**：
   - 运行日志与诊断导出自动脱敏邮箱密码、`Authorization` / `Bearer` 头、`Refresh Token`、代理账号密码与本机系统用户名路径。

### 漏洞报告

如发现潜在安全风险，请勿在公开 Issue 中附带真实凭据或可被直接利用的攻击载荷，请通过 **GitHub Security Advisories（私密安全通告）** 向维护者反馈。
