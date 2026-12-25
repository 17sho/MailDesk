<div align="center">

<img src="src-tauri/icons/128x128@2x.png" alt="MailDesk Logo" width="96" height="96" />

# MailDesk

**超轻量多邮箱极速工作台 · 双栈 OAuth2 自愈 · 秒级接码与 2FA 读秒 · 无损原样式邮件翻译**

**🇨🇳 简体中文 · [🇺🇸 English](README.en.md)**

[![Latest Release](https://img.shields.io/github/v/release/17sho/MailDesk?style=flat-square&logo=github&label=Latest%20Release&color=2563eb)](https://github.com/17sho/MailDesk/releases/latest)
[![English README](https://img.shields.io/badge/README-English-6366f1?style=flat-square&logo=readthedocs&logoColor=white)](README.en.md)
[![Changelog](https://img.shields.io/badge/Changelog-更新日志-0ea5e9?style=flat-square&logo=readthedocs&logoColor=white)](CHANGELOG.md)
[![CI Status](https://img.shields.io/github/actions/workflow/status/17sho/MailDesk/ci.yml?branch=main&style=flat-square&logo=githubactions&label=CI)](https://github.com/17sho/MailDesk/actions/workflows/ci.yml)
[![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011%20(x64)-0078d4?style=flat-square&logo=windows11&logoColor=white)](https://github.com/17sho/MailDesk/releases/latest)
[![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon%20%7C%20Intel-111111?style=flat-square&logo=apple&logoColor=white)](docs/MACOS.md)
[![Tauri v2](https://img.shields.io/badge/Tauri%20v2-Rust%20%2B%20React%2019-10b981?style=flat-square&logo=tauri&logoColor=white)](#架构换代对比v1x-tauri-rust-vs-v0x-python)
[![License](https://img.shields.io/badge/License-MIT-f59e0b?style=flat-square)](LICENSE)

[📦 立即下载](#立即下载) · [🖼️ 实机界面演示](#实机界面演示) · [✨ 核心特性](#核心特性) · [🌐 支持邮箱矩阵](#支持邮箱与智能识别矩阵) · [🔐 安全架构](#安全与本地加密架构) · [📝 版本更新日志](CHANGELOG.md)

<br />

<img src="docs/assets/live-dashboard-light.png" alt="MailDesk 工作台总览实机截图（极简晨光浅色主题）" width="100%" />

</div>

---

## 项目简介

**MailDesk** 是一款基于 **Tauri v2 + Rust + React 19** 原生构建的轻量级跨平台多邮箱桌面工作台，专为高效管理个人或团队已获明确授权的多个邮箱账号打造。

在仅 **~3–4 MB** 的安装包内，集成了 **50+ 全球邮箱与企业域名 `MX` 自动识别、微软/谷歌双栈 OAuth2 与 Token 自动续期、多线程流式收件、`IMAP IDLE` 秒级接码、验证码与激活链接智能提取、实时 `2FA TOTP` 动态码读秒、100% 保留原排版的 HTML 邮件无损翻译、8 款日夜配对高定主题以及 `Ed25519` 签名免卸载无感热更新**。

> [!IMPORTANT]
> **合规使用声明**：MailDesk 仅适用于合法、由用户本人拥有或已获明确授权的邮箱管理与效率办公场景。项目不提供任何验证码绕过、风控规避、隐藏式网页登录或绕过服务商安全机制的能力，请严格遵守各邮箱服务商服务条款与适用法律法规。

---

## 立即下载

前往 [**GitHub Releases 最新正式版页面**](https://github.com/17sho/MailDesk/releases/latest) 下载对应系统的发行包（每次发布均附带完整的结构化更新说明与 `Ed25519` 离线签名校验清单）：

| 操作系统 | 架构 / 形态 | 发行文件名 | 安装包体积 | 适用场景说明 |
| :--- | :--- | :--- | :---: | :--- |
| **Windows 10 / 11** | `x64` 绿色便携版 | `MailDesk-v*-windows-x64-portable.zip` | **~3.9 MB** | **推荐**：解压即用，数据保存在同级 `MailDesk Data`，支持应用内免卸载原位热升级 |
| **Windows 10 / 11** | `x64` 标准安装版 | `MailDesk-v*-windows-x64-setup.exe` | **~3.3 MB** | NSIS 向导安装版，自动配置桌面与开始菜单快捷方式及 `.eml` 文件关联 |
| **Windows 10 / 11** | `x64` 极限压缩包 | `MailDesk-v*-windows-x64-portable.7z` | **~2.8 MB** | `LZMA2` 高压缩绿色便携包 |
| **macOS 12+** | `arm64` Apple Silicon | `MailDesk-v*-macos-arm64.dmg` | **~5.0 MB** | 适用于 **M1 / M2 / M3 / M4** 全系 Apple 芯片 Mac |
| **macOS 12+** | `x64` Intel | `MailDesk-v*-macos-x64.dmg` | **~5.4 MB** | 适用于 Intel 处理器 Mac |
| **macOS 12+** | `universal` 双芯通用 | `MailDesk-v*-macos-universal.dmg` | **~9.6 MB** | Apple Silicon + Intel 二合一通用镜像（详见 [macOS 使用指南](docs/MACOS.md)） |

---

## 实机界面演示

> 以下全部为 Windows 11 桌面环境下的真实运行实机截图（演示数据均为隔离沙箱生成的测试账号）。

### 1. 多邮箱工作区 · 实时 2FA 动态码 · 沙箱暗色护眼阅读器（曜石深空主题）
支持左侧多级分组与彩色标签树过滤；上方虚拟滚动账号表支持 **密码 / `Refresh Token` 默认掩码防窥、独立复制按钮防误触、6 位 `2FA TOTP` 动态码与 30 秒倒计时圆环**；下方邮件流与沙箱隔离阅读器实时提取 **4–8 位验证码** 与 **注册激活 / Magic Link 直达按钮**，深色模式下自动对白底 HTML 邮件执行智能护眼柔化适配。

<img src="docs/assets/live-workspace-dark.png" alt="MailDesk 邮箱工作区与暗色护眼阅读器实机截图" width="100%" />

### 2. 100% 保留原邮件卡片样式的 DOM 原位无损翻译（暖砂纸张主题）
内置四级多源防 `429` 批量翻译引擎与 `4096` 条 `LRU` 段落缓存。直接对沙箱 DOM 文本节点执行原位替换，**不破坏原邮件的品牌卡片、圆角边框、按钮配色与纯数字验证码**，支持 `原文 ⇄ 译文` `0ms` 瞬时切换对比。

<img src="docs/assets/live-translation-sand.png" alt="MailDesk 无损原样式 HTML 邮件中文翻译实机截图" width="100%" />

### 3. 8 款日夜配对高定主题 & 结构化在线更新说明弹窗

| 8 款明暗配对主题与偏好设置中心（极光翡翠） | Ed25519 签名校验热更新与每次更新详情弹窗 |
| :---: | :---: |
| <img src="docs/assets/live-themes-aurora.png" alt="MailDesk 8款主题与偏好设置实机截图" width="100%" /> | <img src="docs/assets/live-update-changelog.png" alt="MailDesk 应用内更新说明与无感升级弹窗实机截图" width="100%" /> |
| 顶栏双层棱镜徽标、锁屏与系统托盘图标随 8 套主题实时联动变色；支持 `9pt–18pt` 全局字号等比缩放与 120fps 纯 GPU 开场动画开关预览。 | 每次版本更新在 GitHub Release 与应用内弹窗中均同步展示结构化更新清单，后台静默校验后一键免卸载无感替换重启。 |

---

## 核心特性

### ⚡ 收发信、双栈 OAuth2 与 Token 自动续期
- **全协议原生 Rust 并发引擎**：异步支持 `IMAP`、`POP3`、`SMTP` 与 `Microsoft Graph API`，多线程批量取件采用 **100ms 节流实时流式出信**（边收边出信，无需等待整批跑完）。
- **微软一键登录与双栈自动自愈**：支持浏览器 `PKCE` 一键登录微软账号自动解析邮箱入库，或批量导入 `Client ID + Refresh Token`。自动探测 JWT 权限范围，在 `Microsoft Graph` 与 `Exchange IMAP/SMTP XOAUTH2` 之间双向无感自愈。
- **Outlook Token 全自动保活与轮换回写**：支持单账号/批量一键刷新 `Refresh Token` 与复制最新 `Access Token`，后台定时自动续期；当微软下发新轮换的 `Refresh Token` 时自动加密回写本地数据库，导出的凭据始终最新有效。
- **全目录同步统计**：自动解码 RFC 3501 `Modified UTF-7` 多语言目录，完整提取并统计 **收件箱 (`INBOX`)、垃圾箱 (`Junk/Spam`) 与已发送 (`Sent`)**，支持一键清空垃圾箱或重置单账号本地邮件缓存。

### 🎯 秒级接码、自动化 API、智能截取与 2FA TOTP
- **`IMAP IDLE` 实时长连接守护**：重点账号开启后新邮件到达秒级弹窗通知，并支持自动将最新验证码写入剪贴板（或随时按全局热键 `Ctrl+Alt+C` 免切窗口秒拷最新验证码）。
- **本地 `HTTP REST API` 与动态代理池防风控**：内置本机环回 `127.0.0.1` 鉴权接口（一键直取验证码/激活链接/`2FA` 动态码与批量导号），配合动态短效代理 API 自动补池与单 IP 最大带载邮箱数轮换，无缝对接自动化脚本与指纹浏览器。
- **多条件筛选、免正则截取、批量附件导出与轮换群发**：支持 `AND / OR` 可视化多条件过滤、「前特征词 ~ 后特征词」免正则截取、一键批量导出命中附件与批量静默激活链接；写信工作台支持多发件号轮换群发与 `{{email}}` / `{{列名}}` 个性化变量宏。
- **内置 2FA 动态口令器与全场景邮件清理**：直接在账号表展示实时 6 位动态码与 30 秒倒计时圆环；支持邮件单封/多选批量删除、本地墓碑防复活机制以及可选同步删除远端服务器原件。
- **插件市场、Web Worker 沙箱与 iCloud 隐藏别名套件**：内置极简磁贴化插件中心（支持选装官方接码提取/推送台账插件、按需查看权限详情、订阅远程源及本地 `.zip` / `.js` 导入）；可选装旗舰级 **iCloud 隐藏邮件别名 (`Hide My Email`) 套件**，支持全球区/国区多号内嵌弹窗登录续期、批量/定时自动产号、免密直连云端收信与跨账号转发自动归集。

### 🎨 原生级丝滑交互与全场景键盘流
- **内置交互式卡片使用说明与现代化托盘控制中心**：侧边主导航内置 7 大章节双栏检索式「使用说明」与全套快捷键速查；Windows 托盘右键 `< 2ms` 秒开圆角卡片控制面板（智能避让系统托盘溢出面板），支持一键复制最新验证码、后台全部取件与秒切全局代理轮询。
- **零闪屏冷启动、离屏预热秒开弹窗与 120fps 纯 GPU 动效**：Windows 端采用 `Alpha=0` 全透明预热、`D3D11` 着色器常驻预编译与空闲分帧离屏组件预热，搭配可自由开关/实时预览的双层棱镜视差叠化开场动画，彻底告别白屏闪烁与首次打开二级弹窗卡顿。
- **全窗口空白丝滑拖拽与 Win11 分屏**：顶栏、侧栏、工具栏与空白区均可零延迟拖动窗口，最大化按钮支持悬停/右键呼出 Windows 11 原生 Snap Layouts 贴边分屏。
- **高效快捷键体系**：
  - 系统全局：`Alt+X` 随手呼出/隐藏主窗口 · `Ctrl+Alt+C` 免切窗口复制最新验证码
  - 应用全局：`Ctrl+K` / `⌘ K` 全局命令与搜索面板 · `Ctrl+L` 一键锁定隐私 PIN 屏幕
  - 阅读列表：`J / K` 上下翻信 · `C` 复制验证码 · `S` 星标 · `U` 已读/未读 · `R` 回复 · `F` 转发 · `Delete` 删除本地邮件

---

## 支持邮箱与智能识别矩阵

内置 **50+ 全球主流及地区后缀预设**，并对任意自定义企业域名内置 **DoH `MX` 记录智能识别**（输入邮箱地址即自动填好 IMAP/SMTP 主机、SSL 端口与官方应用密码获取入口）：

| 类别 | 已适配邮箱服务商与后缀 |
| :--- | :--- |
| **国际主流与全地区后缀** | **Gmail** (`@gmail.com` / `@googlemail.com`)、**Microsoft** (`@outlook.*` / `@hotmail.*` / `@live.*` / `@msn.com`，含 `.jp` `.co.uk` `.de` `.fr` `.it` `.es` `.kr` `.com.au` 等全地区后缀)、**Apple iCloud** (`@icloud.com` / `@me.com` / `@mac.com`)、**Yahoo 全球及日本** (`@yahoo.com` / `@yahoo.co.jp` / `@ymail.com`) |
| **欧洲 / 俄语区 / 隐私邮箱** | **Yandex** (`@yandex.com` / `.ru`)、**Mail.ru** (`@mail.ru` / `@bk.ru` / `@inbox.ru` / `@list.ru`)、**GMX** (`@gmx.com` / `.de`)、**WEB.DE**、**Zoho Mail**、**Fastmail**、**AOL**、**Proton Mail** (Bridge) |
| **国内主流个人邮箱** | **QQ 邮箱 / Foxmail** (`@qq.com` / `@foxmail.com` / `@vip.qq.com`)、**网易系** (`@163.com` / `@126.com` / `@yeah.net` / `@88.com` / `@188.com`)、**阿里云邮箱** (`@aliyun.com`)、**新浪邮箱**、**搜狐邮箱**、**139 移动邮箱**、**189 天翼邮箱** |
| **企业自定义域名 (`MX` 自动探测)** | 输入任意 `@your-company.com` 企业邮箱，自动通过 DNS-over-HTTPS 解析 `MX` 记录并智能匹配 **腾讯企业邮、阿里企业邮、飞书邮箱、网易企业邮、Google Workspace、Microsoft 365、Zoho 企业邮** 等服务器配置 |

---

## 架构换代对比（v1.x Tauri Rust vs v0.x Python）

> 早期 Python + PySide6 版本（`v0.4.1`）已完整归档在 [`legacy/python-v0.4.1`](https://github.com/17sho/MailDesk/tree/legacy/python-v0.4.1) 分支。

| 对比维度 | 旧版 `v0.4.x` (PySide6 + QtWebEngine) | 新版 `v1.6.x` (Tauri v2 + Rust + React 19) | 提升效果 |
| :--- | :--- | :--- | :--- |
| **安装包体积** | ~280 MB – 320 MB | **~2.8 MB – 5.0 MB**（复用系统原生 WebView2 / WKWebView） | **体积缩减 ~98%** |
| **冷启动与点信响应** | ~2.8s – 4.5s，大图邮件易阻塞 UI | **零闪屏唤醒 + 毫秒级点信**（读写分离 `SQLite WAL` + 内存图片缓存） | **提速 ~10 倍** |
| **后台驻留内存** | ~320 MB+ | **活跃 ~45 MB / 托盘休眠自动修剪工作集直降 70%+** | **极致轻量省内存** |
| **邮件翻译能力** | 单接口易 `429`，翻译后丢失原排版 | **四源自动容灾 + DOM 节点级无损原样式翻译** | **100% 保留原卡片排版** |
| **OAuth2 续期与兼容** | 单协议易失败，无自动续期回写 | **`Graph ⇄ IMAP` 双栈自愈 + Refresh Token 自动续期加密回写** | **长期稳定免重登** |
| **在线升级体验** | 需手动下载覆盖或卸载重装 | **`Ed25519` 验签后台静默预下载 + 完整更新说明弹窗 + 免卸载原位热替换** | **零打扰无感升级** |

---

## 账号批量导入与跨设备加密迁移

支持直接将 `.txt` / `.csv` / `.json` 拖入窗口或粘贴预览自动去重，兼容 `----`、`:`、`|`、`;`、`,` 与 Tab 分隔符：

```text
# 1. 邮箱 + 应用专用密码
alex.chen@gmail.com----abcd efgh ijkl mnop

# 2. 邮箱 + 登录密码 + OAuth Client ID + Refresh Token (+ 可选第 5 段 2FA TOTP 密钥)
studio.ops@outlook.com----LoginPass----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C523_BL2.0.U.-Ci...----JBSWY3DPEHPK3PXP

# 3. 邮箱 + Client ID + Refresh Token（3 段式 OAuth）
user@outlook.com----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C523_BL2.0.U.-Ci...
```

- **明文凭据一键导出**：随时可将选中或全部账号（含后台已自动刷新轮换的最新 `Refresh Token`）导出为标准 `----` 分隔 `.txt` 或全字段 `.csv`。
- **跨设备全量加密迁移 (`.mdbak`)**：在左侧导航栏「导出」中生成 `PBKDF2-HMAC-SHA256 + AES-256-GCM` 加密迁移包，拖入新电脑（支持 Windows ⇄ macOS 跨平台互迁）即可一键恢复全部账号、Token、2FA、分组、标签与代理池。

---

## 安全与本地加密架构

- **系统级密钥硬件保护**：所有密码、`Refresh Token`、代理口令与 `2FA` 密钥均经 `AES-256-GCM` 独立随机 Nonce 加密落盘；32 字节主密钥在 Windows 由 **`Windows DPAPI` (`CurrentUser`)** 保护，在 macOS 存入 **`macOS Keychain`**。
- **应用级 PIN 锁屏与防截屏护盾**：内置本地 `SHA-256` 盐值校验的毛玻璃隐私锁屏，以及基于 Windows 原生 `SetWindowDisplayAffinity` 的**防截屏 / 防录屏隐私护盾**（开启后截图或共享屏幕时窗口自动隐身，防止明文凭据意外入镜）。
- **沙箱隔离阅读器**：严格禁用邮件内脚本、表单提交与高危协议，默认拦截外部追踪像素图片，支持通过代理池隔离拉取远程图片。
- **离线 `Ed25519` 更新签名验证**：客户端内置离线发布公钥（`xZ00QQ7CYhZo/w9O1qn4cjW1kHTPKMKwssndumoNpQo=`），每次在线更新强制验证 `MailDesk-update-manifest-v1.sig` 数字签名与安装包 `SHA-256` 摘要，升级过程绝不触碰同级 `MailDesk Data` 用户数据目录。

---

## 版本更新与维护者发版规范

所有历史与最新版本的详细变更记录请查阅 **[CHANGELOG.md](CHANGELOG.md)**（应用内点击左上角版本号徽标或「设置 ➔ 更新与存储 ➔ 查看版本更新说明」亦可随时查阅）。

维护者发布新版本时：
1. 在 [CHANGELOG.md](CHANGELOG.md) 编写对应版本的分类更新条目（或通过 `-Notes` / `-Message` 参数传入，脚本将自动写入 `CHANGELOG.md` 并同步生成前端内置日志 `src/releaseNotes.ts`）：
   ```powershell
   # 发布双端（Windows + macOS）正式版
   .\publish-release.ps1 -Version 1.5.3 -Message "新增某某特性；优化某某交互"

   # 仅发布 Windows 端小版本更新
   .\publish-release.ps1 -Version 1.5.3 -WindowsOnly -Message "优化某某细节体验"
   ```
2. GitHub Actions ([`.github/workflows/release.yml`](.github/workflows/release.yml)) 将自动提取 `CHANGELOG.md` 中的更新内容，同时写入 **GitHub Release 页面顶部**与 **`Ed25519` 签名更新清单 (`MailDesk-update-manifest-v1.json`)**，确保所有存量客户端在应用内更新弹窗中都能清晰看到本次更新了哪些功能。

---

## 从源码构建

环境要求：**Node.js 20+** 与 **Rust 1.80+ (`stable`)**。

```bash
# 1. 安装前端依赖
npm install

# 2. 运行后端全量协议与安全单元测试
cd src-tauri && cargo test --lib && cd ..

# 3. Windows 本地构建发布包（PowerShell）
powershell -ExecutionPolicy Bypass -File .\build-windows.ps1 -Mode release

# 4. macOS 本地构建通用镜像（macOS 终端）
chmod +x ./build-macos.sh && ./build-macos.sh --arch universal
```

---

## 开源许可

本项目基于 [MIT License](LICENSE) 开源发布。
