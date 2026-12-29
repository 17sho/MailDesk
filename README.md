<div align="center">

<img src="src-tauri/icons/128x128@2x.png" alt="MailDesk Logo" width="96" height="96" />

# MailDesk

**超轻量跨平台多邮箱极速工作台 · 双栈 OAuth2 自愈与 Outlook 养护 · 秒级接码 API · 插件化云端别名 · 无损原排版邮件翻译**

**🇨🇳 简体中文 · [🇺🇸 English](README.en.md)**

[![Latest Release](https://img.shields.io/github/v/release/17sho/MailDesk?style=flat-square&logo=github&label=Latest%20Release&color=2563eb)](https://github.com/17sho/MailDesk/releases/latest)
[![Languages](https://img.shields.io/badge/i18n-8%20Languages-8b5cf6?style=flat-square&logo=googletranslate&logoColor=white)](#全球八国界面语言与高定主题)
[![Local REST API](https://img.shields.io/badge/Local%20API-HTTP%20REST-0ea5e9?style=flat-square&logo=fastapi&logoColor=white)](docs/LOCAL_API.md)
[![MCP Server](https://img.shields.io/badge/MCP-AI%20Agent%20Ready-6366f1?style=flat-square&logo=anthropic&logoColor=white)](docs/MCP.md)
[![Plugin System](https://img.shields.io/badge/Plugins-Web%20Worker%20Sandbox-10b981?style=flat-square&logo=puzzle&logoColor=white)](docs/PLUGINS.md)
[![CI Status](https://img.shields.io/github/actions/workflow/status/17sho/MailDesk/ci.yml?branch=main&style=flat-square&logo=githubactions&label=CI)](https://github.com/17sho/MailDesk/actions/workflows/ci.yml)
[![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011%20(x64)-0078d4?style=flat-square&logo=windows11&logoColor=white)](https://github.com/17sho/MailDesk/releases/latest)
[![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon%20%7C%20Intel-111111?style=flat-square&logo=apple&logoColor=white)](docs/MACOS.md)
[![Linux](https://img.shields.io/badge/Linux-.deb%20%7C%20.rpm%20%7C%20AppImage-FCC624?style=flat-square&logo=linux&logoColor=black)](docs/LINUX.md)
[![License](https://img.shields.io/badge/License-MIT-f59e0b?style=flat-square)](LICENSE)

[📦 立即下载](#立即下载) · [🖼️ 实机界面演示](#实机界面演示) · [✨ 核心特性](#核心特性) · [🤖 MCP 智能体接入](docs/MCP.md) · [🔌 本地 API 文档](docs/LOCAL_API.md) · [🧩 插件开发指南](docs/PLUGINS.md) · [🍎 macOS 指南](docs/MACOS.md) · [🐧 Linux 指南](docs/LINUX.md) · [📝 更新日志](CHANGELOG.md)

<br />

<img src="docs/assets/live-dashboard-light.png" alt="MailDesk 工作台总览实机截图（极简晨光浅色主题）" width="100%" />

</div>

---

## 项目简介

**MailDesk** 是一款基于 **Tauri v2 + Rust + React 19** 原生构建的轻量级跨平台（**Windows · macOS · Linux**）多邮箱桌面工作台，专为高效率管理个人或团队已获明确授权的数十至数千个邮箱账号、自动化验证码归集与跨平台日常收发打造。

在仅 **~3–5 MB** 的轻量安装包内，集成了 **50+ 全球邮箱与企业域 `MX` 智能识别、微软/谷歌双栈 OAuth2 与滚动 Token 自动续期、Outlook 专属隔离养护与云端规则套件、多线程流式收件与 `IMAP IDLE` 秒级接码、本地 `127.0.0.1` 自动化取码 REST API、二级链式动态代理池、多发件号轮换群发、可扩展沙箱插件市场（含 iCloud 隐藏邮件别名与 Cloudflare 自建域名临时邮套件）、100% 保留原排版的 HTML 邮件无损翻译、全球 8 国语言秒切以及 `Ed25519` 签名免卸载热更新**。

> [!IMPORTANT]
> **合规使用声明**：MailDesk 仅适用于合法、由用户本人拥有或已获明确授权的邮箱管理、开发测试与效率办公场景。项目不提供任何验证码绕过、人机对抗规避或绕过服务商安全机制的能力，请严格遵守各邮箱服务商服务条款与适用法律法规。

---

## 立即下载

前往 [**GitHub Releases 最新正式版页面**](https://github.com/17sho/MailDesk/releases/latest) 下载对应系统的发行包（每次发布均附带结构化更新说明与 `Ed25519` 离线签名校验清单）：

| 操作系统 | 架构 / 形态 | 发行文件名 | 安装包体积 | 适用场景说明 |
| :--- | :--- | :--- | :---: | :--- |
| **Windows 10 / 11** | `x64` 绿色便携版 | `MailDesk-v*-windows-x64-portable.zip` | **~4.9 MB** | **推荐**：解压即用，数据保存在同级 `MailDesk Data`，支持应用内免卸载原位热升级 |
| **Windows 10 / 11** | `x64` 标准安装版 | `MailDesk-v*-windows-x64-setup.exe` | **~3.8 MB** | NSIS 向导安装版，自动配置桌面/开始菜单快捷方式及 `.eml` 文件关联 |
| **Windows 10 / 11** | `x64` 极限压缩包 | `MailDesk-v*-windows-x64-portable.7z` | **~3.6 MB** | `LZMA2` 高压缩绿色便携包 |
| **macOS 12+** | `arm64` Apple Silicon | `MailDesk-v*-macos-arm64.dmg` | **~5.2 MB** | 原生适配 **M1 / M2 / M3 / M4** 全系 Apple 芯片 Mac |
| **macOS 12+** | `x64` Intel | `MailDesk-v*-macos-x64.dmg` | **~5.6 MB** | 原生适配 Intel 处理器 Mac |
| **macOS 12+** | `universal` 双芯通用 | `MailDesk-v*-macos-universal.dmg` | **~9.8 MB** | Apple Silicon + Intel 二合一通用镜像（详见 [macOS 使用指南](docs/MACOS.md)） |
| **Linux (x64)** | `AppImage` 免安装便携版 | `MailDesk-v*-linux-x64.AppImage` | **~83 MB** | **全发行版通用推荐**：含运行时免安装直跑，支持便携目录与应用内免卸载热更新 |
| **Linux (x64)** | `.deb` 原生安装包 | `MailDesk-v*-linux-x64.deb` | **~6.7 MB** | 适用于 **Ubuntu 22.04+ / Debian 12+ / Mint / Deepin / UOS** |
| **Linux (x64)** | `.rpm` 原生安装包 | `MailDesk-v*-linux-x64.rpm` | **~6.7 MB** | 适用于 **Fedora 38+ / RHEL 9+ / Rocky / openSUSE**（详见 [Linux 使用指南](docs/LINUX.md)） |

---

## 实机界面演示

> 以下全部为桌面环境下的真实运行实机截图（演示数据均由隔离沙箱环境生成）。

### 1. 多邮箱全键盘工作区 · 实时 2FA 动态码 · 沙箱暗色护眼阅读器（曜石深空主题）
支持左侧多级分组、状态分组与彩色标签树过滤；上方虚拟滚动账号表支持 **`↑ / ↓` 极速切号、`Ctrl+C` 秒拷邮箱、密码 / `Refresh Token` 默认掩码防窥、6 位 `2FA TOTP` 动态码与 30 秒倒计时圆环**；下方邮件流与沙箱阅读器实时提炼 **4–8 位验证码** 与 **激活直达胶囊**，深色模式下支持白底 HTML 邮件一键切换智能护眼暗色或原色纸张。

<img src="docs/assets/live-workspace-dark.png" alt="MailDesk 邮箱工作区与暗色护眼阅读器实机截图" width="100%" />

### 2. 极简磁贴化插件中心 · iCloud 隐藏别名 & Cloudflare 域名临时邮套件 · Outlook 专属养护

| 极简图标磁贴插件市场与按需沙箱套件 | Outlook 专属养护、垃圾箱自动捞信与云端转发规则 |
| :---: | :---: |
| <img src="docs/assets/live-plugins-marketplace.png" alt="MailDesk 极简插件中心与云端别名套件实机截图" width="100%" /> | <img src="docs/assets/live-outlook-assistant.png" alt="MailDesk Outlook 专属养护与云端规则套件实机截图" width="100%" /> |
| 零文字干扰图标磁贴网格，按需选装 **iCloud 隐藏邮件别名**、**Cloudflare 自建域名临时邮**、平台接码规则与本地 CSV 台账（停用即无痕隐藏）。 | 支持收信自动捞回垃圾箱误判邮件、云端恶意转发规则一键清毒、批量下发 24h 云端转发，以及独立代理隔离内嵌登录转 OAuth2 / 批量改密 / 自动提 2FA。 |

### 3. 100% 保留原卡片排版的无损邮件翻译（暖砂纸张主题）
内置四级多源容灾批量翻译引擎与抗拆分验证码锚点保护。直接对沙箱 DOM 文本节点原位替换，**不破坏原邮件品牌卡片、按钮布局与验证码字符**，支持 `原文 ⇄ 译文` `0ms` 瞬时对比。

<img src="docs/assets/live-translation-sand.png" alt="MailDesk 无损原样式 HTML 邮件中文翻译实机截图" width="100%" />

### 4. 全球 8 国界面语言、8 款日夜配对主题 & 内置交互式使用指南

| 8 国界面语言秒切与 8 款明暗配对主题（极光翡翠） | 内置 7 大章节双栏检索式使用指南与结构化更新说明 |
| :---: | :---: |
| <img src="docs/assets/live-themes-aurora.png" alt="MailDesk 8款主题与8国语言偏好设置实机截图" width="100%" /> | <img src="docs/assets/live-update-changelog.png" alt="MailDesk 内置交互式使用说明与更新日志实机截图" width="100%" /> |
| 原生支持 **简中 / 繁中 / 英 / 日 / 韩 / 俄 / 西 / 法** 8 国语言单语种按需加载（Gzip 仅 ~70 KB）与 `9pt–18pt` 全局等比缩放。 | 侧边主导航内置支持关键词分词检索与一键功能跳转的交互式操作手册；每次在线升级均完整展示结构化更新清单。 |

---

## 核心特性

### ⚡ 全协议并发引擎、双栈 OAuth2 自愈与 Outlook 专属养护
- **原生 Rust 异步多协议核心**：支持 `IMAP`、`POP3`、`SMTP` 与 `Microsoft Graph API`，批量收信采用 **100ms 节流实时流式出信**，内置按代理出口复用的有界 `LRU` HTTP/2 Keep-Alive 连接池与千号级虚拟列表。
- **微软一键登录与双栈无感自愈**：支持浏览器 `PKCE` / 设备码一键授权或批量导入四件套；内置单账号异步换票互斥锁、令牌指纹缓存与 `401` 自动失效重试，在 `Microsoft Graph` 与 `Exchange IMAP/SMTP XOAUTH2` 间双向自愈，滚动签发的新 `Refresh Token` 自动 `DPAPI / Keychain` 加密回写。
- **Outlook 专属养护工作台**：收信自动将误判进 `Junk` 的验证码邮件捞回 `Inbox`；扫描并一键清除黑客留下的静默删信/外发盗信云端规则，或批量下发 24h 云端自动转发；支持**每账号独立代理 + 临时无痕 Cookie 隔离窗口**批量将纯密码号升级为完整 OAuth2 令牌、新增 `@outlook.com` 别名、顺序排队改密及自动嗅探保存网页 `2FA TOTP` 密钥。

### 🎯 秒级接码、本地自动化 REST API、智能截取与轮换群发
- **`IMAP IDLE` 秒级推送与现代化托盘控制中心**：重点账号长连接实时接码自动写入剪贴板（或全局按 `Ctrl+Alt+C` 免切窗口盲复）；Windows 托盘右键 `< 2ms` 秒开圆角卡片控制面板（自动避让系统托盘溢出面板）。
- **原生 `MCP (Model Context Protocol)` 全权限双通道 AI 智能体控制（[查看 MCP 接入指南 ➔](docs/MCP.md)）**：默认开箱即启用 **Streamable HTTP (`/mcp`)、Legacy SSE (`/mcp/sse`)、本地进程 `stdio` (`MailDesk --mcp`) 与通用工具直调 (`POST /api/v1/tool`)**，全量开放 **33 项高内聚 AI 工具与 8 项实时资源**（100% 覆盖明文凭据读写与全字段改号、OAuth2 换票取 `AccessToken`、全库并发收信、秒取验证码、代理隔离自动点击激活链接、`2FA TOTP`、附件提取、带附件发信与多号轮换群发、邮件翻译、Outlook 云端规则与捞垃圾箱、代理池动态补池测速、插件市场一键安装启停、Cloudflare 临时邮与 iCloud 隐藏别名全控，以及 Webhook / 自动化规则 / 系统设置 / 加密备份）。
- **本地 `HTTP REST API` 自动化对接（[查看完整 API 文档 ➔](docs/LOCAL_API.md)）**：仅安全绑定 `127.0.0.1:{port}`（常量时间 `Bearer` 鉴权 + 锁屏 `423` 硬边界），一行请求实时刷信并秒取验证码/激活链接（`/api/v1/code`）、泛解析子号定向取码、实时 `2FA` 动态码（`/api/v1/totp`）及批量带代理导号（`/api/v1/accounts/import`）。
- **二级链式动态代理池与单 IP 带载轮换**：支持 `本机 ➔ 全局前置中转代理 ➔ 账号落地代理` 二级串联、代理商动态 API 提取、单批次满载中途自动补池，以及 `邮箱----密码----IP:端口:账号:密码` 同行内联绑定专属代理。
- **多条件可视化筛选、零正则截取与多发件号轮换群发**：筛选中心支持 `AND / OR` 组合、「前特征词 ~ 后特征词」免正则截取、正则多捕获组 `$1..$N` 分列、批量导出命中附件及代理隔离静默激活链接；写信工作台支持导入 `CSV / TXT` 名单多发件号轮换投递与 `{{email}}` / `{{列名}}` / `{{rand6}}` 变量宏（部分失败自动仅保留未成功收件人一键重试）。

### 🧩 极简插件市场与云端隐私别名生态（[查看插件开发指南 ➔](docs/PLUGINS.md)）
- **按需选装、Web Worker 物理沙箱隔离**：内置官方接码规则包、Telegram 实时推码、本地 CSV 台账、钓鱼邮件头安全鉴定（8 语自适应报告）等精选插件；支持远程 `JSON` 插件源订阅与本地 `.zip / .js` 拖入安装，不用随时停用，主界面零干扰。
- **iCloud 隐藏邮件别名套件 (`official.icloud-hme-suite`)**：支持全球区 (`icloud.com`) 与云上贵州 (`icloud.com.cn`) 多号内嵌弹窗登录与免重复短信验证一键续期、跨号轮询批量/定时自动产号、**应用内直接切换云端转发目标邮箱 (`updateForwardTo`)**、免 App 密码 `CoreMail` 直连收信及外部转发邮件自动跨号归集。
- **Cloudflare 域名临时邮箱套件 (`official.cloudflare-temp-mail`)**：无缝对接自建开源 [`cloudflare_temp_email`](https://github.com/dreamhunter2333/cloudflare_temp_email) Worker（支持 `x-custom-auth` 私有密码与 `x-admin-auth` 管理员建号），自动探测域名、一键批量创建 1–50 个随机域名子号或导入已有 `JWT`，原生解析 MIME 邮件提码并融入主账号表。

### 🌍 全球八国界面语言与全键盘原生手感
- **8 国语言免重启秒切**：完整覆盖 **简体中文、繁體中文、English、日本語、한국어、Русский、Español、Français**（超 2,700 条词库，按单语种拆分为 `~70 KB` Gzip 懒加载小分包，双窗口零冗余内存）。
- **上下贯通的全键盘极速流**：
  - **系统全局**：`Alt+X` 呼出/隐藏主窗口 · `Ctrl+Alt+C` 后台盲复最新验证码
  - **工作台全局**：`Ctrl+K` / `⌘ K` 全量账号与 `FTS5` 邮件正文秒搜命令面板 · `Ctrl+V` 主界面直接粘贴自动识别批量导号 · `Ctrl+L` 隐私 PIN 锁屏 · `Ctrl+,` 系统设置
  - **账号列表**：`↑ / ↓` 丝滑切号实时联动邮件流 · `Ctrl+C` 零位移秒拷当前邮箱 · `Space` 勾选 · `Enter` 接力切入邮件列表 · `F5` 单号极速刷信
  - **邮件阅读器**：`J / K` 上下翻信 · `↑ / ↓` 正文自然滚动 · `C` 复制验证码 · `S` 星标 · `U` 已读/未读 · `R / F` 回复/转发 · `Delete` 删除邮件（本地墓碑防复活 + 可选同步删远端）

---

## 支持邮箱与智能识别矩阵

内置 **50+ 全球主流及地区后缀预设**，并对任意自定义企业域名内置 **DoH `MX` 记录智能识别**（输入邮箱即自动匹配 IMAP/SMTP 主机、端口与官方授权码获取直达入口）：

| 类别 | 已适配邮箱服务商与后缀 |
| :--- | :--- |
| **国际主流与全地区后缀** | **Gmail** (`@gmail.com` / `@googlemail.com`)、**Microsoft** (`@outlook.*` / `@hotmail.*` / `@live.*` / `@msn.com`，含 `.jp` `.co.uk` `.de` `.fr` `.it` `.es` `.kr` `.com.au` 等全地区后缀)、**Apple iCloud** (`@icloud.com` / `@me.com` / `@mac.com` + `HME` 隐藏别名)、**Yahoo 全球及日本** (`@yahoo.com` / `@yahoo.co.jp` / `@ymail.com`) |
| **欧洲 / 俄语区 / 隐私邮箱** | **Yandex** (`@yandex.com` / `.ru`)、**Mail.ru** (`@mail.ru` / `@bk.ru` / `@inbox.ru` / `@list.ru`)、**GMX** (`@gmx.com` / `.de`)、**WEB.DE**、**Zoho Mail**、**Fastmail**、**AOL**、**Proton Mail** (Bridge) |
| **国内主流个人邮箱** | **QQ 邮箱 / Foxmail** (`@qq.com` / `@foxmail.com` / `@vip.qq.com`)、**网易系** (`@163.com` / `@126.com` / `@yeah.net` / `@88.com` / `@188.com`)、**阿里云邮箱** (`@aliyun.com`)、**新浪邮箱**、**搜狐邮箱**、**139 移动邮箱**、**189 天翼邮箱** |
| **企业域名与自建临时邮** | 任意 `@your-company.com` 自动 `MX` 解析匹配 **Google Workspace、Microsoft 365、腾讯企业邮、阿里企业邮、飞书邮箱、网易企业邮、Zoho 企业邮**（内置 **泛解析 Catch-All 子号** 聚合），并支持通过官方插件直连 **Cloudflare Workers 自建域名临时邮** |

---

## 账号批量导入与跨设备全量加密迁移

支持直接框选多个 `.txt / .csv / .json` 文件一并拖入窗口合并预览，或在主界面直接按 `Ctrl+V` 智能识别剪贴板账号串（兼容 `----`、`:`、`|`、`;`、`,` 与 Tab 分隔符）：

```text
# 1. 邮箱 + 应用专用密码 / 授权码
alex.chen@gmail.com----abcd efgh ijkl mnop

# 2. 标准微软 OAuth 四件套（+ 可选第 5 段 2FA TOTP 密钥 / 同行专属代理）
studio.ops@outlook.com----LoginPass----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C523_BL2.0.U.-Ci...----JBSWY3DPEHPK3PXP

# 3. 账密 + 同行内联绑定专属固定代理（导入时自动建节点并一对一绑定）
ops02@outlook.com----Pass123----198.51.100.12:1080:proxyUser:proxyPass
```

- **多模板明文凭据导出**：支持 6 种常用模板一键导出（包含后台自动轮换保存的最新 `Refresh Token` 与嗅探入库的 `2FA` 密钥），默认小眼睛掩码防窥。
- **跨平台全量加密迁移包 (`.mdbak`)**：采用 `PBKDF2-HMAC-SHA256 + AES-256-GCM` 加密归档，支持 **Windows ⇄ macOS ⇄ Linux** 一键无损迁移全部邮箱凭据、分组标签、代理池、Webhook 自动化规则、定时计划、已装插件及 iCloud / Cloudflare 会话状态。

---

## 安全与本地加密架构

- **硬件 / 系统级主密钥保护**：所有密码、`Refresh Token`、代理口令、插件密钥与云端会话 Cookie 均经 `AES-256-GCM` 独立随机 Nonce 加密存储；32 字节主密钥在 Windows 由 **`Windows DPAPI` (`CurrentUser`)** 保护，在 macOS 存入 **`macOS Keychain`**，在 Linux 优先存入 **`Linux Secret Service Keyring` (`libsecret`)** 并支持 `machine-id` 硬件指纹 `0600` 强加密兜底（内存密钥均实现 `Drop` 自动清零）。
- **前后端一体化 PIN 锁屏与防截屏护盾**：加盐 `v2$ SHA-256` 隐私锁屏未解锁前后端绝不向 WebView 下发明文数据，并自动封锁托盘取码与本地 REST API（返回 `423 Locked`）；支持基于 Windows `SetWindowDisplayAffinity` 的**防截屏 / 防录屏隐私护盾**。
- **零信任沙箱阅读与代理感知 `SSRF` 防护**：阅读器与写信富文本预览均隔离在注入严格离线 `CSP` 的沙箱 `iframe` 中，默认拦截追踪像素，出站请求严格拦截私网与保留回环网段。
- **离线 `Ed25519` 数字签名热更新**：内置离线发布公钥（`xZ00QQ7CYhZo/w9O1qn4cjW1kHTPKMKwssndumoNpQo=`），强制校验 `MailDesk-update-manifest-v1.sig` 签名与安装包 `SHA-256` 摘要（支持中文路径与 `Program Files` 自动 `UAC` 提权覆盖），100% 保护用户数据目录。详见 [SECURITY.md](SECURITY.md)。

---

## 开发者文档索引

- 🤖 **[MCP (Model Context Protocol) AI 智能体双通道接入指南](docs/MCP.md)**（适配 Claude Desktop / Claude Code / Cursor / Windsurf / Cherry Studio）
- 🔌 **[本地 HTTP REST API 自动化开发指南](docs/LOCAL_API.md)**（含 `curl` / `Python` / `Playwright` 接码与导号完整示例）
- 🧩 **[插件系统架构与 5 分钟自定义插件开发指南](docs/PLUGINS.md)**（含 `manifest.json` 规范、`Web Worker` 沙箱接口与远程源格式）
- 🍎 **[macOS 版编译打包与跨设备迁移指南](docs/MACOS.md)**
- 🐧 **[Linux 版安装（`.deb` / `.rpm` / `.AppImage`）、密钥环与 Wayland 适配指南](docs/LINUX.md)**
- 🛡️ **[安全架构与漏洞披露说明](SECURITY.md)**
- 📝 **[完整版本更新日志 (Changelog)](CHANGELOG.md)**

---

## 从源码构建

环境要求：**Node.js 20+** 与 **Rust 1.80+ (`stable`)**。

```bash
# 1. 安装前端依赖
npm install

# 2. 运行后端全量协议、并发与安全单元测试
cd src-tauri && cargo test --lib && cd ..

# 3. Windows 本地构建发布包（PowerShell）
powershell -ExecutionPolicy Bypass -File .\build-windows.ps1 -Mode release

# 4. macOS 本地构建双芯通用镜像（macOS 终端）
chmod +x ./build-macos.sh && ./build-macos.sh --arch universal

# 5. Linux 本地构建 .deb + .rpm + .AppImage（Ubuntu / Debian / Fedora 终端）
chmod +x ./build-linux.sh && ./build-linux.sh --mode release --bundles "deb,rpm,appimage"
```

---

## 开源许可

本项目基于 [MIT License](LICENSE) 开源发布。
