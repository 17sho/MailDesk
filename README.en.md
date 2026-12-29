<div align="center">

<img src="src-tauri/icons/128x128@2x.png" alt="MailDesk Logo" width="96" height="96" />

# MailDesk

**Ultra-Lightweight Multi-Account Email Workspace · Dual-Stack OAuth2 & Outlook Maintenance · Instant OTP REST API · Sandboxed Cloud Alias Plugins · Layout-Preserving Email Translation**

**[🇨🇳 简体中文](README.md) · 🇺🇸 English**

[![Latest Release](https://img.shields.io/github/v/release/17sho/MailDesk?style=flat-square&logo=github&label=Latest%20Release&color=2563eb)](https://github.com/17sho/MailDesk/releases/latest)
[![Languages](https://img.shields.io/badge/i18n-8%20Languages-8b5cf6?style=flat-square&logo=googletranslate&logoColor=white)](#8-language-ui--keyboard-first-ergonomics)
[![Local REST API](https://img.shields.io/badge/Local%20API-HTTP%20REST-0ea5e9?style=flat-square&logo=fastapi&logoColor=white)](docs/LOCAL_API.en.md)
[![MCP Server](https://img.shields.io/badge/MCP-AI%20Agent%20Ready-6366f1?style=flat-square&logo=anthropic&logoColor=white)](docs/MCP.en.md)
[![Plugin System](https://img.shields.io/badge/Plugins-Web%20Worker%20Sandbox-10b981?style=flat-square&logo=puzzle&logoColor=white)](docs/PLUGINS.en.md)
[![CI Status](https://img.shields.io/github/actions/workflow/status/17sho/MailDesk/ci.yml?branch=main&style=flat-square&logo=githubactions&label=CI)](https://github.com/17sho/MailDesk/actions/workflows/ci.yml)
[![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011%20(x64)-0078d4?style=flat-square&logo=windows11&logoColor=white)](https://github.com/17sho/MailDesk/releases/latest)
[![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon%20%7C%20Intel-111111?style=flat-square&logo=apple&logoColor=white)](docs/MACOS.en.md)
[![Linux](https://img.shields.io/badge/Linux-.deb%20%7C%20.rpm%20%7C%20AppImage-FCC624?style=flat-square&logo=linux&logoColor=black)](docs/LINUX.en.md)
[![License](https://img.shields.io/badge/License-MIT-f59e0b?style=flat-square)](LICENSE)

[📦 Download](#download) · [🖼️ Live Screenshots](#live-screenshots) · [✨ Core Features](#core-features) · [🤖 MCP AI Guide](docs/MCP.en.md) · [🔌 Local API Docs](docs/LOCAL_API.en.md) · [🧩 Plugin Dev Guide](docs/PLUGINS.en.md) · [🍎 macOS Guide](docs/MACOS.en.md) · [🐧 Linux Guide](docs/LINUX.en.md) · [📝 Changelog](CHANGELOG.en.md)

<br />

<img src="docs/assets/live-dashboard-light.png" alt="MailDesk Dashboard Live Screenshot (Snow Light Theme)" width="100%" />

</div>

---

## Overview

**MailDesk** is an ultra-lightweight, cross-platform (**Windows · macOS · Linux**) multi-account email desktop workspace natively built with **Tauri v2 + Rust + React 19**, engineered for managing dozens to thousands of authorized email accounts, high-concurrency OTP extraction, and daily productivity workflows.

Packed inside a tiny **~3–5 MB** installer, MailDesk delivers **50+ global email provider presets with DoH `MX` corporate domain auto-discovery, Microsoft/Google dual-stack OAuth2 with rolling Refresh Token persistence, an Outlook Maintenance & Cloud Rules Suite, `IMAP IDLE` sub-second push reception, a localhost `127.0.0.1` automation REST API, 2-hop dynamic proxy pool rotation, multi-sender Mail Merge, a sandboxed Plugin Marketplace (including iCloud Hide My Email & Cloudflare Domain Temp-Mail suites), 100% layout-preserving HTML email translation, instant 8-language hot-switching, and `Ed25519`-signed zero-uninstall hot updates**.

> [!IMPORTANT]
> **Compliance Notice**: MailDesk is strictly intended for legitimate productivity, testing, and management workflows involving email accounts owned by you or explicitly authorized to you. It does not provide CAPTCHA bypassing, anti-bot circumvention, or any mechanism to defeat provider security controls. Always comply with your email providers' Terms of Service and applicable laws.

---

## Download

Download the latest signed release from [**GitHub Releases**](https://github.com/17sho/MailDesk/releases/latest) (every release includes structured release notes and an `Ed25519`-signed update manifest):

| Platform | Architecture / Format | Asset Filename | Size | Recommended Use Case |
| :--- | :--- | :--- | :---: | :--- |
| **Windows 10 / 11** | `x64` Portable ZIP | `MailDesk-v*-windows-x64-portable.zip` | **~4.9 MB** | **Recommended**: Unzip and run; stores data in sibling `MailDesk Data` folder with in-app zero-uninstall hot updates |
| **Windows 10 / 11** | `x64` NSIS Installer | `MailDesk-v*-windows-x64-setup.exe` | **~3.8 MB** | Standard Windows installer with Start Menu / Desktop shortcuts and `.eml` file association |
| **Windows 10 / 11** | `x64` Ultra-Compact 7z | `MailDesk-v*-windows-x64-portable.7z` | **~3.6 MB** | High-compression `LZMA2` portable archive |
| **macOS 12+** | `arm64` Apple Silicon | `MailDesk-v*-macos-arm64.dmg` | **~5.2 MB** | Native build for **M1 / M2 / M3 / M4** Macs |
| **macOS 12+** | `x64` Intel | `MailDesk-v*-macos-x64.dmg` | **~5.6 MB** | Native build for Intel-based Macs |
| **macOS 12+** | `universal` Fat Binary | `MailDesk-v*-macos-universal.dmg` | **~9.8 MB** | Universal Apple Silicon + Intel DMG (see [macOS Guide](docs/MACOS.en.md)) |
| **Linux (x64)** | `AppImage` Portable | `MailDesk-v*-linux-x64.AppImage` | **~83 MB** | **Universal Linux Recommended**: Self-contained portable binary with sibling `MailDesk Data` & in-app atomic hot updates |
| **Linux (x64)** | `.deb` Package | `MailDesk-v*-linux-x64.deb` | **~6.7 MB** | Native package for **Ubuntu 22.04+ / Debian 12+ / Linux Mint / Pop!_OS / Deepin** |
| **Linux (x64)** | `.rpm` Package | `MailDesk-v*-linux-x64.rpm` | **~6.7 MB** | Native package for **Fedora 38+ / RHEL 9+ / Rocky / openSUSE** (see [Linux Guide](docs/LINUX.en.md)) |

---

## Live Screenshots

> All screenshots below are captured directly from live desktop sessions using isolated sandbox test accounts.

### 1. Full-Keyboard Multi-Account Workspace · Live 2FA TOTP Ring · Eye-Care Dark Reader (Obsidian Theme)
Organize accounts with nested groups, connection-status views, and color tags; virtualized account table supports **`↑ / ↓` instant account switching, `Ctrl+C` zero-shift email copy, eye-masked passwords & `Refresh Tokens`, live 6-digit `2FA TOTP` countdown rings**, and instant extraction of **4–8 digit verification codes** & **Activation / Magic Link pills**.

<img src="docs/assets/live-workspace-dark.png" alt="MailDesk Workspace and Dark Eye-Care Reader Live Screenshot" width="100%" />

### 2. Minimalist App-Tile Plugin Marketplace · Cloud Alias Suites · Outlook Maintenance Center

| Minimalist App-Tile Plugin Center & Cloud Alias Suites | Outlook Maintenance, Junk Rescue & Cloud Forwarding Rules |
| :---: | :---: |
| <img src="docs/assets/live-plugins-marketplace.png" alt="MailDesk Plugin Marketplace and Cloud Alias Suites" width="100%" /> | <img src="docs/assets/live-outlook-assistant.png" alt="MailDesk Outlook Maintenance and Cloud Rules Suite" width="100%" /> |
| Zero-clutter App-Tile grid with optional **iCloud Hide My Email**, **Cloudflare Domain Temp-Mail**, platform OTP rules, and CSV ledgers (cleanly hidden whenever disabled). | Automatic Junk-to-Inbox rescue, 1-click purge of risky external forwarding rules, batch 24/7 cloud forwarding deployment, and per-proxy isolated WebView login for password-to-OAuth2 upgrades, password rotation & 2FA extraction. |

### 3. 100% Layout-Preserving In-Place DOM Email Translation (Warm Sand Theme)
Powered by a 4-tier failover batch translation engine with split-resistant OTP token anchors. Text nodes are translated in place inside the sandboxed DOM **without breaking brand cards, button layouts, or verification codes**, supporting `0ms` instant `Original ⇄ Translated` toggling.

<img src="docs/assets/live-translation-sand.png" alt="MailDesk Layout-Preserving HTML Email Translation Screenshot" width="100%" />

### 4. 8 Native UI Languages, 8 Paired Day/Night Themes & Interactive User Guide

| 8-Language Hot-Switching & 8 Paired Themes (Aurora Theme) | Searchable 7-Chapter User Guide & Structured Release Notes |
| :---: | :---: |
| <img src="docs/assets/live-themes-aurora.png" alt="MailDesk 8 Themes and 8-Language Preferences Modal" width="100%" /> | <img src="docs/assets/live-update-changelog.png" alt="MailDesk Interactive User Guide and Changelog Modal" width="100%" /> |
| Per-locale lazy-loaded bundles (~70 KB gzipped) for **Simplified/Traditional Chinese, English, Japanese, Korean, Russian, Spanish & French** with `9pt–18pt` proportional scaling. | Built-in searchable two-column interactive handbook on the sidebar rail, paired with structured release notes on every in-app update. |

---

## Core Features

### ⚡ Async Multi-Protocol Core, Dual-Stack OAuth2 & Outlook Maintenance Suite
- **High-Throughput Native Rust Engine**: Async `IMAP`, `POP3`, `SMTP`, and `Microsoft Graph API` with **100ms-throttled streaming delivery**, bounded `LRU` HTTP/2 Keep-Alive connection pooling per proxy route, and virtualized tables for 5,000+ accounts.
- **Dual-Stack OAuth2 Self-Healing & Rotation Continuity**: Browser `PKCE` / Device Code sign-in or bulk 4-part token import; per-account async refresh mutexes, RT-fingerprinted token cache, automatic `401` cache-invalidation retry across `Graph ⇄ Exchange IMAP/SMTP XOAUTH2`, and automatic encrypted write-back of rotated `Refresh Tokens`.
- **Outlook Exclusive Maintenance Suite**: Auto-rescue misclassified `Junk Email` OTPs back to `Inbox`; audit and purge malicious server-side inbox rules or batch-deploy 24/7 cloud forwarding rules; launch **dedicated-proxy isolated WebView2 sessions** to batch-upgrade password accounts to OAuth2 tokens, create `@outlook.com` aliases, queue password rotations, and auto-capture `Base32 TOTP` secrets.

### 🎯 Sub-Second Push, Local HTTP REST API, Smart Slicing & Mail Merge
- **`IMAP IDLE` Push & `< 2ms` Tray Control Center**: Persistent push listeners copy incoming OTPs automatically (or press `Ctrl+Alt+C` globally from any window); pre-warmed Windows tray control card avoids overlapping the Win11 tray overflow flyout.
- **Native Full-Access Dual-Transport `MCP (Model Context Protocol)` Server ([MCP AI Guide ➔](docs/MCP.en.md))**: Enabled out of the box across **Streamable HTTP (`/mcp`), Legacy SSE (`/mcp/sse`), native `stdio` (`MailDesk --mcp`), and `POST /api/v1/tool`**, exposing **33 full-access AI tools & 8 live resources** covering 100% of MailDesk (full credential read/export & account editing, live OAuth2 `access_token` minting, full-workspace sync, OTP extraction, proxy-routed activation-link clicking, `2FA TOTP`, binary attachments, email sending & Mail Merge, translation, Outlook cloud rules & Junk rescue, proxy pool management, Plugin Marketplace install/toggle, Cloudflare Temp-Mail & iCloud Hide My Email full control, Webhooks, Automation Rules, Settings, and `.mdbak` backups).
- **Local `HTTP REST API` for Automation ([Full API Docs ➔](docs/LOCAL_API.en.md))**: Localhost-only `127.0.0.1:{port}` service (`Bearer` / `?token=` constant-time auth + `HTTP 423` PIN lock boundary) for Python/Playwright scripts to live-refresh & fetch OTPs/links (`/api/v1/code`), Catch-All sub-account codes, live `2FA TOTP` tokens (`/api/v1/totp`), and bulk-import accounts (`/api/v1/accounts/import`).
- **2-Hop Dynamic Proxy Chaining & Load Rotation**: Supports `Local ➔ Global Upstream Proxy ➔ Account Landing Proxy` chaining, dynamic proxy provider API auto-refill mid-batch when per-IP account quotas fill up, and inline `email----pass----ip:port:user:pass` dedicated proxy binding.
- **Visual Multi-Condition Filter & Round-Robin Mail Merge**: `AND / OR` filtering, zero-regex `"Before ~ After"` delimiter slicing, `$1..$N` multi-capture columns, batch attachment export, and SSRF-guarded silent link visiting; multi-sender Mail Merge with `CSV / TXT` imports, `{{email}}` / `{{column}}` / `{{rand6}}` macros, and automatic failed-only recipient retention for 1-click retries.

### 🧩 Sandboxed Plugin Marketplace & Cloud Alias Suites ([Plugin Dev Guide ➔](docs/PLUGINS.en.md))
- **Lean Core + Web Worker Sandbox**: Curated official OTP rule packs, Telegram live pushers, CSV auto-ledgers, and localized 8-language Phishing Header & Domain Health auditors; supports remote `JSON` registries and local `.zip / .js` drag-and-drop installs.
- **iCloud Hide My Email Suite (`official.icloud-hme-suite`)**: Multi-account Global (`icloud.com`) & China Mainland (`icloud.com.cn`) isolated login/renewal (preserving `HSA-TRUST` cookies), batch & scheduled alias generation, **in-app `forwardToEmail` cloud target switching**, passwordless `CoreMail` sync, and cross-account forwarded mail aggregation.
- **Cloudflare Domain Temp-Mail Suite (`official.cloudflare-temp-mail`)**: Connects directly to self-hosted [`cloudflare_temp_email`](https://github.com/dreamhunter2333/cloudflare_temp_email) Workers (`x-custom-auth` & `x-admin-auth` supported) to auto-discover domains, batch-create 1–50 custom-domain addresses or import existing `JWT`s, and sync full MIME emails & OTPs into MailDesk.

### 🌍 8-Language UI & Keyboard-First Ergonomics
- **8 Languages with Zero-Restart Hot-Switching**: Native localization for **Simplified Chinese, Traditional Chinese, English, Japanese, Korean, Russian, Spanish, and French** (2,700+ entries split into ~70 KB gzipped per-locale chunks).
- **End-to-End Keyboard Flow**:
  - **System-Wide**: `Alt+X` Toggle window · `Ctrl+Alt+C` Copy latest OTP globally
  - **Workspace**: `Ctrl+K` / `⌘ K` Full-account & `FTS5` search palette · `Ctrl+V` Direct clipboard smart account import · `Ctrl+L` Privacy PIN lock · `Ctrl+,` Settings
  - **Account Table**: `↑ / ↓` Switch account & live-sync mail list · `Ctrl+C` Zero-shift copy selected email · `Space` Toggle selection · `Enter` Focus mail list · `F5` Quick-refresh
  - **Mail Reader**: `J / K` Next/Prev email · `↑ / ↓` Smooth body scroll · `C` Copy OTP · `S` Star · `U` Read/Unread · `R / F` Reply/Forward · `Delete` Delete (Tombstone + optional remote server delete)

---

## Supported Email Providers & Smart `MX` Detection

| Category | Pre-Configured Providers & Domains |
| :--- | :--- |
| **Global Major & Regional Suffixes** | **Gmail** (`@gmail.com` / `@googlemail.com`), **Microsoft** (`@outlook.*` / `@hotmail.*` / `@live.*` / `@msn.com`, including `.jp` `.co.uk` `.de` `.fr` `.it` `.es` `.kr` `.com.au` and all regional suffixes), **Apple iCloud** (`@icloud.com` / `@me.com` / `@mac.com` + `HME` aliases), **Yahoo Global & Japan** (`@yahoo.com` / `@yahoo.co.jp` / `@ymail.com`) |
| **European / CIS / Privacy Providers** | **Yandex** (`@yandex.com` / `.ru`), **Mail.ru** (`@mail.ru` / `@bk.ru` / `@inbox.ru` / `@list.ru`), **GMX** (`@gmx.com` / `.de`), **WEB.DE**, **Zoho Mail**, **Fastmail**, **AOL**, **Proton Mail** (via Bridge) |
| **Chinese Mainstream Providers** | **QQ Mail / Foxmail** (`@qq.com` / `@foxmail.com` / `@vip.qq.com`), **NetEase** (`@163.com` / `@126.com` / `@yeah.net` / `@88.com` / `@188.com`), **Aliyun Mail** (`@aliyun.com`), **Sina**, **Sohu**, **139 Mail**, **189 Mail** |
| **Corporate Catch-All & Self-Hosted Temp-Mail** | Any `@your-company.com` auto-resolves `MX` via DoH to match **Google Workspace, Microsoft 365, Zoho Workplace, Tencent Exmail, Alibaba QiYe, Feishu Mail, or NetEase QiYe** (with **Catch-All sub-address** aggregation), plus direct **Cloudflare Workers Temp-Mail** integration via official plugin |

---

## Bulk Account Import & Cross-Platform Encrypted Migration

Drop multiple `.txt / .csv / .json` files at once for merged preview, or press `Ctrl+V` directly on the main screen to auto-parse credentials (`----`, `:`, `|`, `;`, `,`, or Tab delimiters):

```text
# 1. Email + App Password
alex.chen@gmail.com----abcd efgh ijkl mnop

# 2. Standard 4-part Microsoft OAuth (+ optional 5th field: 2FA TOTP Secret)
studio.ops@outlook.com----LoginPass----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C523_BL2.0.U.-Ci...----JBSWY3DPEHPK3PXP

# 3. Credentials + Inline Dedicated Proxy (auto-creates & binds proxy 1-to-1)
ops02@outlook.com----Pass123----198.51.100.12:1080:proxyUser:proxyPass
```

- **Cross-Platform Encrypted Backup (`.mdbak`)**: `PBKDF2-HMAC-SHA256 + AES-256-GCM` archive that seamlessly migrates all accounts, rotated OAuth tokens, 2FA secrets, groups, proxies, Webhooks, schedules, plugins, and iCloud / Cloudflare sessions across **Windows ⇄ macOS ⇄ Linux**.

---

## Security & Local Encryption Architecture

- **Hardware / OS-Bound Master Key**: All credentials, tokens, proxy passwords, plugin secrets, and cloud cookies are encrypted at rest with `AES-256-GCM`; the 32-byte master key is bound to **`Windows DPAPI` (`CurrentUser`)** on Windows, **`macOS Keychain`** on macOS, and **`Linux Secret Service Keyring` (`libsecret`)** with a `/etc/machine-id` `0600` encrypted fallback on Linux (with automatic memory zeroization on `Drop`).
- **Full-Stack PIN Lock & Anti-Capture Shield**: Salted `v2$ SHA-256` lock boundary withholds all decrypted payloads from WebView memory until unlocked, blocks tray OTP access, and returns `HTTP 423 Locked` on the local REST API; includes native Windows `SetWindowDisplayAffinity` screen-capture protection.
- **Zero-Trust Sandboxed Reader & Proxy-Aware `SSRF` Guard**: Both the mail reader and Compose HTML preview run inside strict offline-CSP `sandbox` iframes blocking scripts and tracking pixels while enforcing private/reserved IP blocks.
- **Offline `Ed25519` Update Verification**: Verifies `MailDesk-update-manifest-v1.sig` against the embedded public key (`xZ00QQ7CYhZo/w9O1qn4cjW1kHTPKMKwssndumoNpQo=`) and `SHA-256` asset digests before atomic update (with Unicode path & automatic `UAC` elevation support). See [SECURITY.md](SECURITY.md).

---

## Developer Documentation

- 🤖 **[MCP (Model Context Protocol) AI Integration Guide](docs/MCP.en.md)** (Claude Desktop, Claude Code, Cursor, Windsurf & Cherry Studio setup)
- 🔌 **[Local HTTP REST API Developer Guide](docs/LOCAL_API.en.md)** (`curl`, `Python`, and `Playwright` examples)
- 🧩 **[Plugin Architecture & 5-Minute Custom Plugin Guide](docs/PLUGINS.en.md)** (`manifest.json`, `Web Worker` sandbox API & remote registries)
- 🍎 **[macOS Build, Packaging & Migration Guide](docs/MACOS.en.md)**
- 🐧 **[Linux Installation (`.deb` / `.rpm` / `.AppImage`), Keyring & Wayland Guide](docs/LINUX.en.md)**
- 🛡️ **[Security Architecture & Vulnerability Policy](SECURITY.md)**
- 📝 **[Full Release Changelog](CHANGELOG.en.md)**

---

## Building from Source

Prerequisites: **Node.js 20+** and **Rust 1.80+ (`stable`)**.

```bash
# 1. Install frontend dependencies
npm install

# 2. Run all Rust protocol, concurrency & security unit tests
cd src-tauri && cargo test --lib && cd ..

# 3. Build Windows release binaries locally (PowerShell)
powershell -ExecutionPolicy Bypass -File .\build-windows.ps1 -Mode release

# 4. Build macOS Universal DMG & ZIP locally (macOS Terminal)
chmod +x ./build-macos.sh && ./build-macos.sh --arch universal

# 5. Build Linux .deb + .rpm + .AppImage locally (Ubuntu / Debian / Fedora Terminal)
chmod +x ./build-linux.sh && ./build-linux.sh --mode release --bundles "deb,rpm,appimage"
```

---

## License

Released under the [MIT License](LICENSE).
