# MailDesk Changelog

**[🇨🇳 简体中文](CHANGELOG.md) · 🇺🇸 English**

This document tracks all new features, UI/UX refinements, and security fixes across official MailDesk releases. Release notes are automatically synced to **GitHub Releases** and the **in-app update dialog**.

---

## [v1.6.1] - 2026-12-24

### ✨ Outlook Exclusive Maintenance & Cloud Rules Suite
- **Automatic Junk-to-Inbox Rescue**: Optional toggle to automatically move misclassified `Junk Email` messages back to `Inbox` on the server during sync (unblocking links & OTPs and protecting mailbox reputation), plus 1-click immediate single/batch Junk rescue across both `Microsoft Graph` and `IMAP MOVE`.
- **Microsoft Cloud Inbox Rules & 24/7 Server-Side Auto-Forwarding**: Inspect all server-side inbox rules, highlight malicious external forwarding or silent-delete rules with **1-click Purge All Risky Rules**, and create or **batch-deploy 24/7 cloud rules** (`ForwardTo`, header-preserving `RedirectTo`, sender whitelists) across multiple Outlook accounts (active on Microsoft servers even when MailDesk is closed).
- **Dedicated Proxy + Isolated Embedded WebView2 OAuth2 Login**: Built-in local `SOCKS5` loopback bridge supporting authenticated `HTTP / SOCKS5` proxies and 2-hop proxy chains with per-window ephemeral cookie directories to prevent cross-account tracking or home IP leaks; supports single-account or **batch queued password-to-OAuth2 token upgrades**.
- **Isolated Alias Manager, Password Changer, 2FA Auto-Sniffer & Assisted Unlock**: Isolated proxy maintenance windows feature a top Shadow-DOM floating helper bar for 1-click credential/2FA fill, cross-mailbox Microsoft security code lookup, random `@outlook.com` alias generation + primary email DB sync, batch queued password rotation with `DPAPI` encrypted writeback, automatic DOM extraction of `Base32 TOTP` secrets & `25-character` Microsoft recovery codes, and 1-click online status recovery after manual unlock.

### 🌍 8-Language Native Localization & Workflow Enhancements
- **8-Language UI with Instant Hot-Switching**: Full localization across **Simplified Chinese, Traditional Chinese, English, Japanese, Korean, Russian, Spanish, and French** (2,000+ dictionary entries), automatically following OS locale on first launch and hot-switching instantly without restart (including native Windows tray menus).
- **2-Hop Proxy Chaining & Inline Dedicated Proxy Account Import**: Added global upstream transit proxy chaining (`Local ➔ Upstream Proxy ➔ Landing Proxy ➔ Mail Server`) and inline `email----password----ip:port:user:pass` import syntax that auto-creates and binds dedicated proxies per account.
- **Per-Message Notes, Tombstone-Free Re-Receive, Print/PDF & Standalone `.html` Archive Export**: Annotate individual emails manually or via automation rules; optionally remove local emails without tombstones so they can be re-fetched; print/save emails as PDF or batch-export standalone `.html` archives.
- **Batch Account Config Editor, Advanced Compose Headers & Multi-Capture Regex**: Batch-update IMAP/SMTP hosts, passwords, notes, or clear tokens across selected accounts; switch sender live in Compose with custom `Reply-To` and `Importance`; extract multiple regex capture groups (`$1..$N`) into separate TSV/CSV columns alongside `||` multi-delimiter matching, natural numeric account sorting, sidebar **By Connection Status** view, auto log retention cleanup, and 1-click **Clear All Archived Emails (Keep Accounts)**.

---

## [v1.6.0] - 2026-12-24

### ✨ Major New Features
- **Local `HTTP REST API` for OTP & Automation Control**: Added a localhost-only (`127.0.0.1:{port}`) HTTP service secured with constant-time `Bearer` header / `?token=` authentication. Exposes instant single-account refresh + OTP/link retrieval (`/api/v1/code`), Catch-All sub-address OTP lookup, live `2FA TOTP` code generation (`/api/v1/totp`), bulk account import (`/api/v1/accounts/import`), and conditional mail fetch (`/api/v1/fetch`), plus a right-click **"Copy Dedicated OTP API URL"** shortcut on every account.
- **Dynamic Short-Lived Proxy API Auto-Refill & Per-IP Load Rotation**: Supports pulling proxy pools from provider APIs (`TXT` line-by-line or `JSON`), automatic pool replenishment when IP load quotas are exhausted, and configurable **Max Accounts per Proxy IP** rotation while preserving dedicated account-bound proxies.
- **Multi-Sender Round-Robin Mail Merge with Variable Macros**: Compose studio now includes a **"Round-Robin Mail Merge"** mode supporting `CSV / TXT` recipient imports, multi-account sender rotation, randomized anti-throttle delays, and dynamic template variables (`{{email}}`, `{{name}}`, `{{$1}}`, `{{column_name}}`, `{{date}}`, `{{rand6}}`, `{{rand_str}}`).
- **Visual Multi-Condition Filter, Zero-Regex Delimiter Extraction, Batch Attachment Export & Silent Link Activation**: Upgraded the Filter & Export studio with `AND / OR` multi-field rules, zero-regex `"Before Text ~ After Text"` extraction, 1-click batch export of all matched attachments (with safe filename sanitization & collision handling), and SSRF-guarded batch silent visiting of verification/activation links via bound account proxies.
- **Single & Batch Email Deletion, Tombstone Anti-Resurrection & Optional Remote Server Sync Delete**: Added multi-select batch action bar (`Shift` range select, batch read/unread/star/delete, and "Clear Current List"), hover quick-delete on mail cards, and delete buttons in the reader and filter studio. Deleted messages are recorded in local tombstones so future fetches never re-download them, with an optional toggle to permanently delete originals from the remote server (`IMAP / POP3 / Microsoft Graph`).
- **Bandwidth-Saving Fast Sync & Smart `Catch-All` Sub-Account Aggregation**: Added server-side **"Recent N Days Only"** filtering and **"Headers & Short Preview Only"** fast sync mode; upgraded Catch-All sub-address detection to filter out public freemail domains and sent recipients into a clean compact selector.

### 🛠️ Bug Fixes & UI Refinements
- **Fixed Outlook OAuth2 Batch Alive-Check False Failures**: Switched Microsoft Graph connectivity probes from `/me` (which required `User.Read`) to `/me/mailFolders/inbox?$select=id`, unified `Graph ⇄ IMAP XOAUTH2` dual-stack self-healing fallback, and enforced per-IP concurrency throttling during batch alive checks.
- **Redesigned Mail List Header & Virtualizer Card Spacing**: Streamlined mail list controls into a compact toolbar with single-row non-wrapping category pills (`All / OTP / Unread / Junk / Sent / ★`) and fixed virtualized card height measurement gaps.
- **Reorganized Settings Studio & Zero-Ghosting Tab Transitions**: Grouped left navigation into 4 semantic sections (`General & Visuals`, `Mail & Network`, `Automation & API`, `Maintenance`), replaced the top-left header emblem, consolidated proxy import and API examples into clean segmented tabs, and rebuilt right-pane transitions on isolated scroll layers to eliminate text overlap ghosting and scrollbar jumps.

---

## [v1.5.4] - 2026-12-24

### ✨ New Features
- **High-Speed Batch Alive Checker**: Protocol-handshake-only connectivity probing without downloading message bodies, instantly classifying accounts into Healthy, Auth Failed, Locked/Throttled, or Network Timeout with 1-click grouping, healthy export, or dead-account cleanup.
- **6-Platform Mobile Push & Bot Notifications**: Native Webhook templates for **Telegram Bot**, **iOS Bark**, **Feishu / Lark** (`HMAC-SHA256` signed cards), **DingTalk** (`SEC` signed), **WeCom**, and **Custom JSON** with 1-click test push (`849206`).
- **Diskless Inline Attachment Preview**: Instant preview for image attachments (`25%–400%` zoom lightbox) and text / `CSV` / `JSON` / log / code files without writing temporary files to disk.
- **6-Template Credential Exporter & `SQLite FTS5` Full-Text Search**: Export credentials across 6 customizable templates with eye-masked preview; search across all archived email bodies in milliseconds via `Ctrl+K` with automatic match highlighting inside the reader.

### 🚀 Animation & Interaction Upgrades
- **Spring Modal Physics & Dual-Resident 3D Spatial Parallax**: Rebuilt all 15 secondary modals with high-damping spring physics and GPU 3D backdrop recession; `Overview ⇄ Workspace` switching now uses dual-resident GPU layers for `0ms` mount latency while preserving scroll positions and active emails.
- **Single-Account Quick Refresh (`F5`), Resizable Columns & Drag-to-Group**: Resize and persist table column widths, drag single or selected accounts onto sidebar groups, save compose drafts automatically, and enable timed clipboard auto-burn for sensitive tokens and OTPs.

---

## [v1.5.3] - 2026-12-24

### ✨ Polish & Cross-Platform Sync
- **Native OS Clipboard Passthrough**: Eliminated WebView2 `http://tauri.localhost` clipboard permission prompts by routing custom input context menus, app-password auto-capture, and copy shortcuts through native Rust clipboard APIs.
- **Minimalist Titlebar, Elastic Copy Feedback & OTP Filter Pill**: Removed static encryption clutter from the top bar, added elastic `✓` copy micro-animations across all credential/OTP pills, calibrated dark-theme HTML reader color temperature, and synchronized all `arm64 / x64 / universal` macOS builds.

---

## [v1.5.2] - 2026-12-24

### ✨ New Features
- **Theme-Adaptive Dual-Prism Brand Icon & 120fps GPU Launch Animation**: Dynamic brand emblem across titlebar, lock screen, and Windows system tray; optional `1.7s` dual-prism launch animation with live preview.
- **Smart Verification Link Extraction, Live 2FA TOTP Countdown & App PIN Lock**: Auto-extracts activation and Magic Link URLs alongside numeric OTPs; displays live 6-digit `2FA TOTP` codes with 30s SVG rings; adds frosted-glass `Ctrl+L` PIN lock screen and `100ms` real-time streaming message delivery.

---

## [v1.5.1] - 2026-12-23

### ✨ New Features
- **50+ Global/Regional Email Presets & DoH `MX` Enterprise Discovery**: Built-in support for `@icloud.com`, `@yahoo.*`, `@mail.ru`, `@yandex.*`, `@aliyun.com`, `@gmx.*`, `@zoho.com`, `@fastmail.com`, regional `@outlook.*` / `@hotmail.*` domains, automatic corporate `MX` detection, and 1-click browser Microsoft OAuth2 sign-in.

---

## [v1.5.0] - 2026-12-23

### 🚀 Core Engine & UX
- **Zero-Flash Cold Start, Full-Window Native Dragging & System Theme Sync**: `Alpha=0` window pre-warming + read/write split `SQLite WAL`; `WM_NCLBUTTONDOWN` zero-lag dragging across any blank area; `Follow System / Light / Dark` mode with paired day/night themes and denoised OTP extraction.

---

## [v1.4.0] - 2026-12-23

### ✨ New Features
- **Automatic Outlook OAuth2 Token Refresh & Rotation Persistence**: Single/batch manual refresh plus scheduled silent background renewal with `DPAPI / Keychain` encrypted write-back whenever Microsoft rotates `Refresh Tokens`.

---

## [v1.3.2] - 2026-12-22

### ✨ New Features
- **Zero-Uninstall `Ed25519`-Verified Silent Hot Updates & Windows Native Enhancements**: Background download + offline `Ed25519` & `SHA-256` verification with atomic in-place restart upgrades; added `Alt+X` global window toggle, `Ctrl+Alt+C` global OTP copy, anti-capture privacy screen shield, and tray working-set memory trimming (`70%+` RAM reduction).
