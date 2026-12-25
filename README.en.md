<div align="center">

<img src="src-tauri/icons/128x128@2x.png" alt="MailDesk Logo" width="96" height="96" />

# MailDesk

**Ultra-Lightweight Multi-Account Email Workspace · Dual-Stack OAuth2 Self-Healing · Instant OTP & 2FA TOTP · Layout-Preserving Email Translation**

**[🇨🇳 简体中文](README.md) · 🇺🇸 English**

[![Latest Release](https://img.shields.io/github/v/release/17sho/MailDesk?style=flat-square&logo=github&label=Latest%20Release&color=2563eb)](https://github.com/17sho/MailDesk/releases/latest)
[![简体中文](https://img.shields.io/badge/README-简体中文-6366f1?style=flat-square&logo=readthedocs&logoColor=white)](README.md)
[![Changelog](https://img.shields.io/badge/Changelog-Release%20Notes-0ea5e9?style=flat-square&logo=readthedocs&logoColor=white)](CHANGELOG.en.md)
[![CI Status](https://img.shields.io/github/actions/workflow/status/17sho/MailDesk/ci.yml?branch=main&style=flat-square&logo=githubactions&label=CI)](https://github.com/17sho/MailDesk/actions/workflows/ci.yml)
[![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011%20(x64)-0078d4?style=flat-square&logo=windows11&logoColor=white)](https://github.com/17sho/MailDesk/releases/latest)
[![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon%20%7C%20Intel-111111?style=flat-square&logo=apple&logoColor=white)](docs/MACOS.en.md)
[![Tauri v2](https://img.shields.io/badge/Tauri%20v2-Rust%20%2B%20React%2019-10b981?style=flat-square&logo=tauri&logoColor=white)](#architecture-comparison-v1x-tauri-rust-vs-v0x-python)
[![License](https://img.shields.io/badge/License-MIT-f59e0b?style=flat-square)](LICENSE)

[📦 Download](#download) · [🖼️ Live Screenshots](#live-screenshots) · [✨ Core Features](#core-features) · [🌐 Supported Providers](#supported-email-providers--smart-mx-detection) · [🔐 Security Architecture](#security--local-encryption-architecture) · [📝 Changelog](CHANGELOG.en.md)

<br />

<img src="docs/assets/live-dashboard-light.png" alt="MailDesk Dashboard Live Screenshot (Snow Light Theme)" width="100%" />

</div>

---

## Overview

**MailDesk** is an ultra-lightweight, cross-platform multi-account email desktop workspace natively built with **Tauri v2 + Rust + React 19**, designed for efficiently managing personal or team-authorized email accounts at scale.

Inside a tiny **~3–4 MB** installer, MailDesk packs **50+ global email provider presets with automatic DoH `MX` enterprise domain detection, Microsoft/Google dual-stack OAuth2 with silent token rotation, multi-threaded streaming mail sync, `IMAP IDLE` sub-second push reception, smart OTP & verification link extraction, live `2FA TOTP` countdown codes, local `HTTP REST API` automation, dynamic proxy pool rotation, multi-sender Mail Merge, 100% layout-preserving HTML email translation, 8 paired day/night themes, and `Ed25519`-signed zero-prompt hot updates**.

> [!IMPORTANT]
> **Compliance Notice**: MailDesk is strictly intended for legitimate productivity workflows involving email accounts owned by you or explicitly authorized to you. It does not provide CAPTCHA bypassing, anti-abuse circumvention, headless web scraping login, or any mechanism to defeat provider security controls. Always comply with your email providers' Terms of Service and applicable laws.

---

## Download

Visit the [**GitHub Releases Page**](https://github.com/17sho/MailDesk/releases/latest) to download the latest signed build for your platform (every release includes structured release notes and an `Ed25519`-signed update manifest):

| Platform | Architecture / Format | Asset Filename | Size | Recommended Use Case |
| :--- | :--- | :--- | :---: | :--- |
| **Windows 10 / 11** | `x64` Portable ZIP | `MailDesk-v*-windows-x64-portable.zip` | **~4.1 MB** | **Recommended**: Unzip and run; stores data in sibling `MailDesk Data` folder with in-app zero-uninstall hot updates |
| **Windows 10 / 11** | `x64` NSIS Installer | `MailDesk-v*-windows-x64-setup.exe` | **~3.4 MB** | Standard Windows wizard installer with Start Menu / Desktop shortcuts and `.eml` file association |
| **Windows 10 / 11** | `x64` Ultra-Compact 7z | `MailDesk-v*-windows-x64-portable.7z` | **~3.0 MB** | High-compression `LZMA2` portable archive |
| **macOS 12+** | `arm64` Apple Silicon | `MailDesk-v*-macos-arm64.dmg` | **~5.0 MB** | Native build for **M1 / M2 / M3 / M4** Macs |
| **macOS 12+** | `x64` Intel | `MailDesk-v*-macos-x64.dmg` | **~5.4 MB** | Native build for Intel-based Macs |
| **macOS 12+** | `universal` Fat Binary | `MailDesk-v*-macos-universal.dmg` | **~9.6 MB** | Universal Apple Silicon + Intel DMG (see [macOS Guide](docs/MACOS.en.md)) |

---

## Live Screenshots

> All screenshots below are captured directly from live Windows 11 desktop sessions using isolated sandbox test accounts.

### 1. Multi-Account Workspace · Live 2FA TOTP Ring · Eye-Care Dark Reader (Obsidian Theme)
Filter accounts via nested groups and color-coded tags; virtualized account table features **eye-masked passwords & `Refresh Tokens` by default, dedicated anti-misclick copy buttons, live 6-digit `2FA TOTP` codes with 30-second countdown rings**, and instant extraction of **4–8 digit verification codes** plus **Activation / Magic Link CTA pills**.

<img src="docs/assets/live-workspace-dark.png" alt="MailDesk Workspace and Dark Eye-Care Reader Live Screenshot" width="100%" />

### 2. 100% Layout-Preserving In-Place DOM Email Translation (Warm Sand Theme)
Powered by a 4-tier failover batch translation engine with a `4096`-entry `LRU` paragraph cache. Text nodes are translated directly inside the sandboxed DOM **without altering brand cards, borders, button styling, or numeric verification codes**, supporting `0ms` instant toggling between `Original ⇄ Translated`.

<img src="docs/assets/live-translation-sand.png" alt="MailDesk Layout-Preserving HTML Email Translation Screenshot" width="100%" />

### 3. 8 Paired Day/Night Themes & Structured In-App Update Changelog

| 8 Paired Light/Dark Themes & Studio Preferences (Aurora Theme) | Ed25519-Verified Hot Updates & In-App Release Notes |
| :---: | :---: |
| <img src="docs/assets/live-themes-aurora.png" alt="MailDesk 8 Themes and Preferences Modal" width="100%" /> | <img src="docs/assets/live-update-changelog.png" alt="MailDesk In-App Update Changelog Modal" width="100%" /> |
| Adaptive dual-prism brand logo, lock screen, and system tray icons dynamically recolor across all 8 themes; supports `9pt–18pt` proportional UI scaling and a 120fps GPU launch animation toggle. | Structured release notes are synced to both GitHub Releases and the in-app update dialog, enabling verified background downloads and 1-click zero-uninstall hot restarts. |

---

## Core Features

### ⚡ Mail Engine, Dual-Stack OAuth2 & Automatic Token Rotation
- **Native Rust Async Multi-Protocol Core**: Full async support for `IMAP`, `POP3`, `SMTP`, and `Microsoft Graph API`, with **100ms-throttled real-time streaming delivery** during batch fetching (emails and OTPs appear immediately as each account finishes).
- **1-Click Microsoft Sign-In & Dual-Stack Self-Healing**: Sign in via browser `PKCE` OAuth2 to auto-detect and save accounts, or bulk-import `Client ID + Refresh Token`. MailDesk inspects JWT scopes and seamlessly self-heals between `Microsoft Graph` and `Exchange IMAP/SMTP XOAUTH2` — including during high-concurrency **Batch Alive Checks**.
- **Silent Outlook Token Keep-Alive & Write-Back**: Refresh single or batch `Refresh Tokens` on demand or on a background schedule; whenever Microsoft issues a rotated `Refresh Token`, MailDesk re-encrypts and persists it automatically so exported credentials always stay fresh.
- **Full Folder Sync & Fast Bandwidth-Saving Mode**: Decodes RFC 3501 `Modified UTF-7` international folders across **Inbox, Junk/Spam, and Sent**, with optional **"Recent N Days Only"** server-side filtering and **"Headers & Preview Only"** lightweight mode to save dynamic proxy bandwidth.

### 🎯 Instant OTP, Local HTTP API, Smart Extraction & Mail Merge
- **`IMAP IDLE` Sub-Second Push**: Maintain persistent push listeners on priority accounts for instant desktop notifications and automatic clipboard OTP copy (or press `Ctrl+Alt+C` globally from any browser window to paste the latest code).
- **Local `HTTP REST API` & Dynamic Proxy Pool Rotation**: Built-in `127.0.0.1` loopback REST API (`Bearer` / `?token=` constant-time auth) for external Python/Playwright scripts to fetch live OTPs (`/api/v1/code`), Catch-All sub-account codes, live `2FA TOTP` tokens (`/api/v1/totp`), or import accounts (`/api/v1/accounts/import`). Supports **Dynamic Proxy API auto-refill** and **Max Accounts per Proxy IP** load rotation.
- **Visual Multi-Condition Filter, Zero-Regex Extraction & Batch Actions**: Combine `AND / OR` conditions with zero-regex `"Before Delimiter ~ After Delimiter"` extraction, 1-click **batch attachment export**, and SSRF-guarded **silent verification link visiting** through bound account proxies.
- **Multi-Sender Round-Robin Mail Merge & Full Mail Cleanup**: Send personalized campaigns rotating across multiple sender accounts with `CSV / TXT` recipient lists, random anti-throttle intervals, and `{{email}}` / `{{name}}` / `{{$1}}` / `{{column}}` / `{{rand6}}` variable macros. Supports single & Shift-range batch email deletion with **local Tombstone anti-resurrection** and optional **remote server deletion** (`IMAP / POP3 / Graph`).
- **Plugin Marketplace, Web Worker Sandbox & iCloud Hide My Email Suite**: Extend MailDesk via the minimalist App-Tile Plugin Center (official OTP/automation/reader plugins, on-demand detail & permission inspection, remote JSON registries, and local `.zip` / `.js` imports). Install the optional **iCloud Hide My Email (`HME`) Suite** for isolated WebView login/renewal (`icloud.com` & `icloud.com.cn`), batch & scheduled alias creation, passwordless iCloud Webmail sync, and cross-account forwarded mail aggregation.

### 🎨 Native Desktop Polish & Keyboard-First Workflow
- **Interactive User Guide & Modern System Tray Control Center**: Built-in searchable 7-chapter interactive **User Guide** right on the sidebar rail, paired with a pre-warmed `< 2ms` Windows tray control card (automatically avoiding the Win11 tray overflow flyout) featuring live counters, 1-click OTP copy, background fetch all, and global proxy toggle.
- **Zero-Flash Cold Start, Offscreen Modal Pre-Warming & 120fps GPU Animations**: Windows `Alpha=0` pre-warming, persistent `D3D11` shader pre-compilation, idle-frame offscreen modal JIT warming, and DWM fade-in eliminate startup flashes and first-open modal stutter; dual-resident 3D spatial parallax view switching keeps scroll positions and open emails 100% intact.
- **Full-Window Dragging & Win11 Snap Layouts**: Drag the window smoothly from any blank area across the titlebar, sidebar, or toolbar, with native Windows 11 Snap Layouts support.
- **Global & In-App Shortcuts**:
  - System-Wide (Windows): `Alt+X` Toggle MailDesk window · `Ctrl+Alt+C` Copy latest verification code without leaving your browser
  - Workspace: `Ctrl+K` / `⌘ K` Command & FTS5 full-text search palette · `Ctrl+L` Instant privacy PIN lock · `F5` Quick-refresh selected account
  - Mail Reader: `J / K` Next/Prev email · `C` Copy OTP · `S` Star · `U` Read/Unread · `R` Reply · `F` Forward · `Delete` Delete email

---

## Supported Email Providers & Smart `MX` Detection

MailDesk ships with **50+ global & regional provider presets** plus automatic **DNS-over-HTTPS (`DoH`) `MX` record resolution** for custom corporate domains:

| Category | Pre-Configured Providers & Domains |
| :--- | :--- |
| **Global Major & Regional Suffixes** | **Gmail** (`@gmail.com` / `@googlemail.com`), **Microsoft** (`@outlook.*` / `@hotmail.*` / `@live.*` / `@msn.com`, including `.jp` `.co.uk` `.de` `.fr` `.it` `.es` `.kr` `.com.au` and all country suffixes), **Apple iCloud** (`@icloud.com` / `@me.com` / `@mac.com`), **Yahoo Global & Japan** (`@yahoo.com` / `@yahoo.co.jp` / `@ymail.com`) |
| **European / CIS / Privacy Providers** | **Yandex** (`@yandex.com` / `.ru`), **Mail.ru** (`@mail.ru` / `@bk.ru` / `@inbox.ru` / `@list.ru`), **GMX** (`@gmx.com` / `.de`), **WEB.DE**, **Zoho Mail**, **Fastmail**, **AOL**, **Proton Mail** (via Bridge) |
| **Chinese Mainstream Providers** | **QQ Mail / Foxmail** (`@qq.com` / `@foxmail.com` / `@vip.qq.com`), **NetEase** (`@163.com` / `@126.com` / `@yeah.net` / `@88.com` / `@188.com`), **Aliyun Mail** (`@aliyun.com`), **Sina**, **Sohu**, **139 Mail**, **189 Mail** |
| **Custom Corporate & Catch-All Domains (`MX` Auto-Discovery)** | Enter any `@your-company.com` address to auto-resolve `MX` records via DoH and match **Google Workspace, Microsoft 365, Zoho Workplace, Tencent Exmail, Alibaba QiYe, Feishu Mail, or NetEase QiYe** — with built-in **Catch-All sub-address** aggregation |

---

## Architecture Comparison (v1.x Tauri Rust vs v0.x Python)

> The legacy Python + PySide6 edition (`v0.4.1`) is archived on the [`legacy/python-v0.4.1`](https://github.com/17sho/MailDesk/tree/legacy/python-v0.4.1) branch.

| Metric | Legacy `v0.4.x` (PySide6 + QtWebEngine) | Modern `v1.6.x` (Tauri v2 + Rust + React 19) | Improvement |
| :--- | :--- | :--- | :--- |
| **Installer Size** | ~280 MB – 320 MB | **~3.0 MB – 5.0 MB** (uses native OS WebView2 / WKWebView) | **~98% smaller** |
| **Startup & Click Latency** | ~2.8s – 4.5s, heavy HTML mails block UI | **Zero-flash wake + sub-millisecond mail view** (read/write split `SQLite WAL` + memory image cache) | **~10x faster** |
| **Background RAM Usage** | ~320 MB+ | **~45 MB active / auto-trims working set by 70%+ when minimized to tray** | **Ultra-low memory** |
| **Email Translation** | Single endpoint prone to `429`, breaks HTML layout | **4-source failover + DOM text-node translation** | **100% original card styling** |
| **OAuth2 Reliability** | Single protocol, no token rotation write-back | **`Graph ⇄ IMAP` dual-stack self-healing + encrypted Refresh Token auto-rotation** | **Long-term zero re-login** |
| **In-App Updates** | Manual download or uninstall/reinstall | **`Ed25519`-verified silent pre-download + release notes modal + in-place hot swap** | **Zero-friction updates** |

---

## Bulk Account Import & Cross-Device Encrypted Migration

Drag and drop `.txt` / `.csv` / `.json` files or paste lines directly with automatic deduplication. Supports `----`, `:`, `|`, `;`, `,`, and Tab delimiters:

```text
# 1. Email + App Password
alex.chen@gmail.com----abcd efgh ijkl mnop

# 2. Email + Login Password + OAuth Client ID + Refresh Token (+ optional 5th field: 2FA TOTP Secret)
studio.ops@outlook.com----LoginPass----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C523_BL2.0.U.-Ci...----JBSWY3DPEHPK3PXP

# 3. Email + Client ID + Refresh Token (3-field OAuth format)
user@outlook.com----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C523_BL2.0.U.-Ci...
```

- **Multi-Template Credential Export**: Export selected or all accounts (including newly rotated `Refresh Tokens`) across 6 templates with default eye-masked preview, 1-click clipboard copy, or `.txt` / `.csv` file export.
- **Cross-Platform Encrypted Backup (`.mdbak`)**: Generate a `PBKDF2-HMAC-SHA256 + AES-256-GCM` encrypted migration archive and drop it onto any **Windows ⇄ macOS** machine to restore all accounts, OAuth tokens, 2FA secrets, groups, tags, and proxy pools in one step.

---

## Security & Local Encryption Architecture

- **Hardware / OS-Bound Master Key**: Every password, `Refresh Token`, proxy credential, and `2FA` secret is encrypted at rest using `AES-256-GCM` with unique random nonces. The 32-byte master key is protected by **`Windows DPAPI` (`CurrentUser`)** on Windows and **`macOS Keychain`** on macOS.
- **App-Level PIN Lock & Anti-Capture Privacy Shield**: Includes a salted `SHA-256` frosted-glass lock screen (`Ctrl+L` or idle auto-lock while background sync continues) plus a native Windows `SetWindowDisplayAffinity` **Anti-Screenshot / Anti-Screen-Recording Shield** that hides the window from screen captures and screen shares.
- **Zero-Trust Sandboxed Mail Reader**: Blocks scripts, form submissions, and unsafe schemes inside isolated `sandbox` iframes, blocks tracking pixels by default, and validates remote image magic bytes through SSRF-guarded public-IP checks.
- **Offline `Ed25519` Update Signature Verification**: Updates are verified against the embedded offline `Ed25519` public key (`xZ00QQ7CYhZo/w9O1qn4cjW1kHTPKMKwssndumoNpQo=`) and `SHA-256` digests before atomic replacement, never touching your `MailDesk Data` directory. See [SECURITY.md](SECURITY.md) for full details.

---

## Building from Source

Prerequisites: **Node.js 20+** and **Rust 1.80+ (`stable`)**.

```bash
# 1. Install frontend dependencies
npm install

# 2. Run all Rust protocol, encryption & security unit tests
cd src-tauri && cargo test --lib && cd ..

# 3. Build Windows release binaries locally (PowerShell)
powershell -ExecutionPolicy Bypass -File .\build-windows.ps1 -Mode release

# 4. Build macOS Universal DMG & ZIP locally (macOS Terminal)
chmod +x ./build-macos.sh && ./build-macos.sh --arch universal
```

---

## License

Released under the [MIT License](LICENSE).
