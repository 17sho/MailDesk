<div align="center">

<img src="docs/assets/hero-banner.svg" alt="MailDesk v1.2 Banner" width="100%" />

<br />

[![Latest Release](https://img.shields.io/github/v/release/17sho/MailDesk?style=flat-square&logo=github&label=Release&color=2563eb)](https://github.com/17sho/MailDesk/releases/latest)
[![CI Status](https://img.shields.io/github/actions/workflow/status/17sho/MailDesk/ci.yml?branch=main&style=flat-square&logo=githubactions&label=CI)](https://github.com/17sho/MailDesk/actions/workflows/ci.yml)
[![Release Pipeline](https://img.shields.io/github/actions/workflow/status/17sho/MailDesk/release.yml?style=flat-square&logo=rust&label=Release%20Build)](https://github.com/17sho/MailDesk/actions/workflows/release.yml)
[![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011%20(x64)-0078d4?style=flat-square&logo=windows11&logoColor=white)](https://github.com/17sho/MailDesk/releases/latest)
[![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon%20%7C%20Intel-111111?style=flat-square&logo=apple&logoColor=white)](docs/MACOS.md)
[![Architecture](https://img.shields.io/badge/Tauri%20v2-Rust%20%2B%20React%2019-10b981?style=flat-square&logo=tauri&logoColor=white)](#架构换代对比-v1x-tauri-rust-vs-v0x-python)
[![License](https://img.shields.io/badge/License-MIT-f59e0b?style=flat-square)](LICENSE)

**超轻量 · 零闪烁冷启动 · 双栈 OAuth2 · 秒级接码 · 无损原样式邮件翻译 · Windows & macOS 原生加密**

[📦 立即下载](#立即下载) · [✨ 核心特性](#核心特性) · [🚀 架构对比](#架构换代对比-v1x-tauri-rust-vs-v0x-python) · [🔐 数据安全](#安全与加密架构) · [🔄 在线更新与一键发版](#在线自更新与一键发版指南) · [🍎 macOS 指南](docs/MACOS.md)

</div>

---

## 项目简介

**MailDesk** 是一款基于 **Tauri v2 + Rust + React 19** 构建的跨平台本地多邮箱桌面工作台，专为集中管理用户本人拥有或已获明确授权的多个邮箱而设计。它将 **智能批量导入、Gmail / Outlook 双栈 OAuth2、高并发增量收件、IMAP IDLE 秒级接码、无损原样式 HTML 翻译、垃圾箱与已发送统计、代理池测速轮询、分组定时调度与跨设备加密迁移** 浓缩在仅 **~4 MB** 的原生桌面客户端中。

> [!IMPORTANT]
> **合规使用声明**：MailDesk 仅适用于合法、获明确授权的邮箱管理与个人效率自动化场景。项目不提供任何验证码绕过、风控/封禁规避、隐藏式网页登录、批量改密或绕过服务商安全机制的能力。请严格遵守各邮箱服务商条款与适用法律法规。

<div align="center">
  <img src="docs/assets/ui-showcase.svg" alt="MailDesk v1.2 工作区与隔离阅读器界面示意" width="100%" />
</div>

---

## 立即下载

前往 [**GitHub Releases 最新正式版页面**](https://github.com/17sho/MailDesk/releases/latest) 按你的系统选择对应安装包（Windows 与 macOS 保持同版本号同步发布，并支持应用内一键在线自更新）：

| 操作系统 | 架构 / 形态 | 发行文件名 | 体积 | 适用场景说明 |
| :--- | :--- | :--- | :---: | :--- |
| **Windows 10 / 11** | `x64` 绿色便携版 | `MailDesk-v*-windows-x64-portable.zip` | **~3.5 MB** | **推荐**：解压即用，数据存于同级 `MailDesk Data`，支持应用内无弹窗原位替换自更新 |
| **Windows 10 / 11** | `x64` 标准安装版 | `MailDesk-v*-windows-x64-setup.exe` | **~3.2 MB** | NSIS 安装向导，自动创建桌面/开始菜单快捷方式 |
| **Windows 10 / 11** | `x64` 极限压缩包 | `MailDesk-v*-windows-x64-portable.7z` | **~2.8 MB** | `LZMA2` 极限压缩绿色版 |
| **macOS 12+** | `arm64` Apple Silicon | `MailDesk-v*-macos-arm64.dmg` | **~4.8 MB** | **推荐 M1 / M2 / M3 / M4** 全系 Apple 芯片 Mac 使用 |
| **macOS 12+** | `x64` Intel | `MailDesk-v*-macos-x64.dmg` | **~5.2 MB** | 适用于 Intel 处理器老款 Mac |
| **macOS 12+** | `universal` 双芯通用 | `MailDesk-v*-macos-universal.dmg` | **~9.3 MB** | Apple Silicon + Intel 二合一通用镜像 |

> **macOS 首次打开提示**：由于未绑定商业 Apple Developer ID 公证证书，首次将 `MailDesk.app` 拖入「应用程序」后，请在访达按住 `Control`（或右键）点击 `MailDesk` ➔ 选择「打开」（若在 macOS 15 提示拦截，前往「系统设置 ➔ 隐私与安全性」底部点一次「仍要打开」即可）。详见 [docs/MACOS.md](docs/MACOS.md)。

---

## 架构换代对比（v1.x Tauri Rust vs v0.x Python）

> 历史 Python + PySide6 版本（`v0.4.1`）已完整归档保留在 [`legacy/python-v0.4.1`](https://github.com/17sho/MailDesk/tree/legacy/python-v0.4.1) 分支。

| 维度 | 旧版 `v0.4.x` (PySide6 + QtWebEngine) | 新版 `v1.2.x` (Tauri v2 + Rust + React 19) | 提升幅度 |
| :--- | :--- | :--- | :--- |
| **安装包体积** | ~280 MB – 320 MB | **~3.0 MB – 5.2 MB**（双端均无需捆绑 Chromium） | **体积缩减 ~98%** |
| **冷启动速度** | ~2.8s – 4.5s | **< 0.3s 零闪烁唤醒**（后台预涂主题底色 + 原生圆角） | **提速 ~10 倍** |
| **常驻内存占用** | ~320 MB+ | **~42 MB – 65 MB**（读写分离 `SQLite WAL` + 虚拟列表） | **内存节省 ~80%** |
| **邮件翻译体验** | 单接口易触发 `429`，翻译丢失 HTML 排版 | **四级多源容灾 + `LRU` 缓存 + `DOM` 原位无损样式翻译** | **100% 保留原邮件卡片样式** |
| **Outlook OAuth2** | 单一协议受 Token Audience 限制易失败 | **`Microsoft Graph ⇄ IMAP/SMTP XOAUTH2` 双栈自动自愈** | **自动探测权限并持久化最优通道** |
| **主题与排版** | 基础亮暗切换 | **8 款定制主题光圈波纹过渡 + `9pt`–`18pt` 全界面等比自适应** | **原生级丝滑交互** |

---

## 核心特性

### 1. 多协议并发收发与双栈 OAuth2 自愈
- **全协议覆盖**：原生异步 Rust 实现 `IMAP`、`POP3`、`SMTP` 与 `Microsoft Graph API`，内置 Gmail、Outlook / Hotmail / Microsoft 365、QQ / Foxmail、163 / 126 / Yeah / 88、新浪及企业自建域名预设。
- **Outlook / Gmail OAuth2 开箱即用**：支持浏览器 `PKCE` 一键授权、设备码登录以及批量导入 `Client ID + Refresh Token`。针对微软账号自动识别 `JWT Audience / Scopes`，在 `Microsoft Graph` 与 `Exchange IMAP XOAUTH2` 之间**无感双向回退自愈**。
- **全信箱覆盖（含垃圾箱与已发送）**：自动解码 RFC 3501 `Modified UTF-7` 中文目录（如 `[Gmail]/垃圾邮件`），独立配额同步**收件箱、垃圾箱 (`Junk/Spam`) 与已发送 (`Sent`)**，并在工作台总览实时统计。

### 2. 秒级接码与批量提取导出
- **IMAP IDLE 长连接秒级接码**：对重点账号开启实时守护后，验证码到达瞬间推送系统通知并支持**自动写入系统剪贴板**。
- **智能验证码与激活链接提取**：内置 4–8 位验证码识别、关键词匹配、通配符与自定义正则筛选（支持按全部信箱/收件箱/垃圾箱/已发送精准过滤并导出 `CSV`）。
- **凭据安全查看与一键导出**：密码、`Refresh Token`、`Client ID` 与 `2FA` 密钥**默认小眼睛掩码隐藏**，支持单行/全局一键显隐、单击复制以及按 `邮箱----密码----Client_ID----Refresh_Token` 标准格式或 `CSV` 批量导出。

### 3. 100% 保留原邮件排版的无损原位翻译
- **多源防 `429` 批量引擎**：内置 4 条翻译通道自动容灾切换与 `4096` 条内存 `LRU` 段落缓存，整封邮件单次请求极速完成。
- **DOM 文本节点级原位替换**：不破坏原邮件的 Logo、表格卡片、按钮颜色、图片与深色护眼模式，智能跳过纯数字验证码、邮箱地址与 URL，支持 **`切换原文 ⇄ 查看译文` `0ms` 瞬间对比**。

### 4. 精心打磨的双端原生 UI 与键盘流
- **8 款高定主题 + View Transition 光圈波纹**：提供 *极简晨光、暖砂纸张、薄荷清风、雾樱微光、曜石深空、极光翡翠、星云紫晶、纯粹黑曜* 8 套主题，深色模式下支持 HTML 邮件智能护眼柔化反色。
- **全字号 (`9pt`–`18pt`) 等比布局 + 虚拟滚动表格**：支持成百上千邮箱账号 `60fps` 丝滑滚动，所有开关、选择器与下拉菜单均采用定制毛玻璃弹簧组件。
- **极客快捷键**：`Ctrl+K` / `⌘ K` 唤醒全局命令面板，阅读区支持 `J / K` 上下翻信、`C` 秒拷验证码、`S` 星标、`U` 未读、`R` 回复、`F` 转发。

---

## 账号导入格式

支持文件拖放（`.txt` / `.csv` / `.json`）或智能粘贴预览去重，自动识别 `----`、`:`、`|`、`;`、`,` 与 Tab 分隔符：

```text
# 1. 邮箱 + 密码/应用专用密码
user@example.com----app_password_here

# 2. 邮箱 + 密码 + OAuth Client ID + Refresh Token（完整保留密码与 OAuth 凭据）
user@outlook.com----login_pwd----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C523_BL2.0.U.-Ci...

# 3. 邮箱 + Client ID + Refresh Token（3 段式 OAuth）
user@gmail.com----client_id.apps.googleusercontent.com----1//0g_refresh_token...
```

> 换电脑或从 Windows 迁移到 macOS 时，直接按 `Ctrl+K` / `⌘ K` 选择 **「导出跨设备全量加密迁移包 (`.mdbak`)」**，拖入另一台电脑即可一键无损还原全部账号、Token、2FA、分组与代理配置。

---

## 安全与加密架构

- **本机凭据硬件级保护**：数据库敏感字段全部采用 `AES-256-GCM` 独立随机 Nonce 加密；32 字节主密钥在 Windows 上由 **`Windows DPAPI`** 保护（`master.key.dpapi`），在 macOS 上存入当前用户 **`macOS 钥匙串 (Keychain)`**（`master.key.keychain` 仅存非敏感标记）。
- **便携同级数据隔离**：默认将数据库、日志与 `.eml` 保存在程序同级的 `MailDesk Data` 目录；升级或替换主程序绝不触碰用户数据目录。
- **沙箱隔离阅读器**：禁用外部脚本、表单与原生浏览器右键泄露，默认拦截远程追踪图片，提供按需单次加载与代理缓存池。
- **内置 Ed25519 更新信任根**：客户端内置离线发布公钥（当前活跃公钥 Base64：`xZ00QQ7CYhZo/w9O1qn4cjW1kHTPKMKwssndumoNpQo=`），强制校验 `MailDesk-update-manifest-v1.json` 签名与安装包 `SHA-256` 后才允许执行更新。

---

## 在线自更新与一键发版指南

### 用户端如何在线更新
应用启动后会自动静默检查最新正式版 Release（也可在 **「设置 ➔ 系统更新」** 手动检查）：
1. 发现新版本后点击顶栏更新胶囊即可后台下载，实时校验 `Ed25519` 签名与 `SHA-256` 摘要。
2. 点击 **「立即安装并重启」**：
   - **Windows 便携版 / 安装版**：后台无黑框原子替换 `MailDesk.exe`（或启动安装向导）并自动重启，完好保留 `MailDesk Data`。
   - **macOS 版**：后台自动通过 `ditto` 解压并原子替换 `MailDesk.app` 后自动重开，完好保留同级数据。

### 维护者如何一键发布新版本（全自动编译双端 + 签名发版）
仓库已配置全自动跨平台发版流水线 [`.github/workflows/release.yml`](.github/workflows/release.yml)，支持 **两种零手工打包的发版方式**：

1. **本地一行命令发版**（自动同步修改 `package.json` / `Cargo.toml` / `tauri.conf.json` 版本号并推送标签）：
   ```powershell
   .\publish-release.ps1 -Version 1.2.1 -Message "优化某某体验"
   ```
2. **GitHub 网页端免开发环境一键发版**：
   打开仓库 **`Actions`** ➔ 选择 **`Release All Platforms`** ➔ 点击 **`Run workflow`** 并输入新版本号（如 `1.2.1`），云端会自动完成 **Windows (`setup.exe` / `portable.zip` / `7z`) + macOS (`arm64` / `x64` / `universal` `.dmg` & `.zip`) 编译、冷启动探针测试、`Ed25519` 清单签名与正式 Release 上架**！

---

## 从源码本地构建

环境要求：**Node.js 20+** 与 **Rust 1.80+ (`stable`)**。

```bash
# 安装前端依赖
npm install

# 运行后端全量安全与协议单元测试
cd src-tauri && cargo test --lib && cd ..

# Windows 一键构建（PowerShell）
powershell -ExecutionPolicy Bypass -File .\build-windows.ps1 -Mode release

# macOS 一键构建 .app + .dmg + .zip（需在 macOS 终端运行）
chmod +x ./build-macos.sh
./build-macos.sh --arch universal
```

---

## 开源许可

本项目基于 [MIT License](LICENSE) 开源发布。
