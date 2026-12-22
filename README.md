# MailDesk v1.2 (Tauri v2 + Rust 旗舰版)

面向 Windows 10/11 的超轻量、高性能多邮箱批量管理工作台。由原版 Python + PySide6 + QtWebEngine（压缩包 134.5 MB / 解压 324.5 MB）全量重构并持续增强为 **Rust + Tauri v2 + 系统原生 Edge WebView2 + SQLite 读写分离 WAL/FTS5** 架构，安装包体积缩减 **97%+**（压缩包仅约 3.7 MB / 解压约 8 MB）。

## v1.2 旗舰交互与视觉亮点

- **Windows 11 原生 DWM 硬件抗锯齿圆角与立体窗口投影**（`DwmSetWindowAttribute`），消除无边框锯齿。
- **8 款深度统一主题 + 光圈波纹切换动画**：内置 4 款浅色（晨光雾白、暖砂纸境、青岚薄荷、樱雾柔粉）与 4 款深色（曜石深空、极光松夜、紫晶幻夜、纯黑 OLED），全局三分栏面板、三次贝塞尔脉冲趋势图与 GPU 光标追光卡片无缝联动，点击色盘触发 View Transitions 圆形光圈冲击波过渡。
- **未读发光圆点、星标收藏与全键盘极速刷信流**：支持 `全部 | 未读 | ★ 星标` 分段筛选与一键“全部已读”；工作区支持 `J / ↓` 下一封、`K / ↑` 上一封、`C` 一键复制提取验证码、`S` 星标、`U` 切换已读/未读、`R` 回复、`F` 转发、`Ctrl + K` 全局命令与验证码直达面板。
- **堆叠式弹簧通知中心与全屏拖放呼吸遮罩**：右下角叠放通知卡片（悬停扇形展开、验证码直复与快捷跳转）；拖入 `.txt / .csv / .json` 账号清单或 `.mdbak` 加密迁移包自动唤起全屏毛玻璃呼吸引导遮罩。
- **跨设备全量加密迁移包 (`.mdbak`)**：采用 `PBKDF2-HMAC-SHA256 (210,000 次迭代) + AES-256-GCM` 主密码加密导出全部账号、密码、OAuth Refresh Token、2FA 密钥、分组树、彩色标签、代理池与规则设置，摆脱单机 DPAPI 绑定限制，支持跨电脑无损迁移。

## 核心架构升级

- **极致小体积**：直接复用 Windows 系统内置 WebView2 渲染引擎、Windows SChannel 原生 TLS 与 Windows DPAPI 凭据保护，零内嵌 Chromium、零 OpenSSL 冗余运行库。
- **全新 v1.0 SQLite 存储引擎**：
  - 默认开启 `WAL` 并发模式与 `NORMAL` 同步；
  - **元数据与正文物理分离**（`messages` 与 `message_bodies` 分表），列表与筛选毫秒级响应，不加载数 MB 的 HTML 大字段；
  - **内嵌 CID 图片零重复存储**：仅在 `attachments` 存一份原始二进制，阅读时按需拼装 `data:` URI；
  - **FTS5 全文检索**，避免对图片 Base64 产生误命中；
  - **IMAP `UIDVALIDITY + max_uid` 增量同步**，大邮箱无需每次拉取全量 UID。
- **双层安全隔离阅读器**：Rust 侧静态清洗脚本/危险 CSS/追踪像素 + 前端 `<iframe sandbox="allow-same-origin">`（禁用 `allow-scripts`）与 `CSP default-src 'none'` 双重隔离，邮件正文零脚本、零外网请求。
- **完整 1:1 企业功能**：
  - TXT / CSV / JSON / 拖拽导入与智能自由文本粘贴解析（含 OAuth2 UUID/Google Client ID 自动识别、Gmail 4×4 专用密码拼接）；
  - IMAP / POP3 / Microsoft Graph / Google & Microsoft OAuth2 (XOAUTH2) / SMTP 发信、自检探测与 EML 规则转发；
  - HTTP CONNECT / SOCKS5（远端 DNS 防泄漏）代理池与账号 1v1 严格绑定（绑定代理失效自动阻断直连）；
  - 单出口身份并发节流器（1–50 并发 + 随机账号间隔）；
  - HTTPS Webhook（主机白名单 + 公网 IP SSRF 防护 + `X-MailDesk-Signature` HMAC-SHA256 签名）与自动化规则；
  - RFC 6238 TOTP 动态码一键复制（30 秒安全自动清剪贴板）；
  - Outlook 收件箱转发/重定向/删除规则只读安全检查 + Microsoft 设备码重授权；
  - 16 语种邮件分段翻译、远程图片魔数嗅探下载、内容筛选导出、脱敏审计报告 ZIP 与 Ed25519 签名在线更新。

## 本地开发与构建

```powershell
# 安装前端依赖
npm install

# 运行后端单元与集成测试
cd src-tauri
cargo test

# 构建生产发行包
cd ..
npm run tauri build
```
