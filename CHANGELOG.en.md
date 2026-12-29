# MailDesk Changelog

**[🇨🇳 简体中文](CHANGELOG.md) · 🇺🇸 English**

This document tracks all new features, UI/UX refinements, and security fixes across official MailDesk releases. Release notes are automatically synced to **GitHub Releases** and the **in-app update dialog**.

---

## [v1.8.3] - 2026-12-29

### 🔧 Protocol Reliability, OAuth Rate-Limit Resilience, Smart Importer & OTP Engine Fixes
- **OAuth `429 / 5xx` Short-Circuiting, Headless `--mcp` Token Rotation Persistence & Graph Backoff**: Prevented HTTP `429` throttling and `5xx` outages from misclassifying healthy accounts as red `AuthFailed` (`RateLimited / NetworkError` now take precedence and short-circuit immediately instead of cascading 5x fallback requests); registered the encrypted `Refresh Token` rotation persistence hook in standalone `MailDesk --mcp` CLI sessions, and added `Retry-After` backoff for Microsoft Graph folder syncing.
- **OS-Level `IMAP IDLE` TCP Keepalive, Reconnect Gap Catch-Up & `64 KiB` Buffered `SMTP`**: Enabled `60s / 15s` OS TCP Keepalive across all direct and proxied sockets (9-minute IDLE cycle) with automatic `UIDVALIDITY / UIDNEXT` cursor reconciliation upon reconnect so emails arriving during sleep/network drops push immediately; buffered `SMTP DATA` streaming into `64 KiB` chunks (~800x fewer TLS records on 25 MB attachments), and fixed `Modified UTF-7` folder decoding preserving English names containing `&...-` (e.g., `R&D-Team`, `AT&T-Bills`).
- **Multi-Format Account Card Import, Multi-Hop Activation Redirects & Search/OTP Upgrades**: Upgraded batch importing for `email----pass----recovery`, `email----pass----bare_base32_2fa`, 4-part cards, and `:` colon-delimited lines while preserving trailing password symbols (`Pass(2026)`, `Base64Pw==`); added up to 6 SSRF-verified redirect hops with session `Cookie` forwarding for automatic verification-link visiting; added OTP extraction for Google `G-123456`, hyphenated `123-456`, and tight-colon `Code:4829`; included HTML body fallback during plugin message rescans, eliminated Unicode case-expansion slice panics in search snippets, lifted the 3,000-message Chinese fallback search cap, and blocked 2-segment flat source-language responses from poisoning the translation cache.

### 🛡️ WebView Sandbox, Auto-Updater Trust Chain & Local API / MCP Hardening
- **Zero-Plaintext Maintenance WebView + `closed` Shadow DOM + Dual Origin Allowlist**: Removed embedded plaintext passwords and global `window` callbacks from assistant scripts, switched to `closed` Shadow DOM, and enforced official Microsoft/Google HTTPS domain verification on both the script and Rust bridge sides; targeted Outlook security-code lookup directly to bound recovery emails (now persisted across `.mdbak` backups, primary alias renames, and account deletions).
- **Backend-Locked `Ed25519` Update Offers & Pre-Body HTTP Auth Guards**: Bound `download_app_update` strictly to the backend `AppState`'s `Ed25519`-verified repository release offer with active proxy-pool support and non-destructive installer handoff for `.deb / .rpm / .dmg` packages; split loopback HTTP/MCP parsing to validate `Origin / Token / PIN Lock` on the 32 KB header before allocating up to 32 MB bodies, isolated `/mcp/sse` onto a dedicated 16-stream semaphore with write timeouts, added `<104`-byte Unix wakeup socket path fallback, isolated per-group MCP schedules, enforced disabled-plugin privacy filtering across MCP message export/update tools, and auto-reconciled background-scheduled iCloud HME aliases into the main workspace.

### ✨ Core Business Dialogs, Zero-Penetration `React.memo` & UX Polish
- **Instant "Stop Bulk Send" for Mail Merge, OAuth-to-Password Edit Mode & `.eml` Viewer Fixes**: Added a `<150ms` **Stop Bulk Send** button to Mail Merge (automatically preserving unsent recipients) while fixing rich-text newline collapsing and bare `<` escaping; fixed switching existing OAuth accounts back to Password mode (auto-restoring `IMAP` presets and clearing stale OAuth tokens), clearing 2FA / unbinding groups & proxies in edit mode, and cancelling unmounted browser OAuth callbacks; fixed bidirectional dark-mode toggling and added an attachment bar in the standalone `.eml` viewer.
- **True `React.memo` Callback Stability, Modal-Stack Shortcut Guards & Lock-Screen Privacy**: Stabilized all 30+ workspace callbacks via `useCallback` + live context refs for zero-penetration background tab memoization; added full `↑ / ↓ / Home / End / Enter` keyboard navigation to `UiSelect`; pinned local commands/accounts above async `FTS5` hits and eliminated stationary-cursor focus stealing in `Ctrl+K`; integrated `activeModalStack` into global shortcuts; cleared and hid floating `Toast` notifications immediately upon `Ctrl+L` lock; and fixed per-row credential eye-toggle state transitions, Outlook rule account-switch races, Cloudflare prefix draft syncing, light-paper plain-text link contrast, narrow-window titlebar responsiveness, and tray `localStorage` rollback parity.

---

## [v1.8.2] - 2026-12-29

### ⚡ High-Scale Engine Acceleration & Off-Main-Thread Execution
- **Eliminated Proxy Decryption Storms & Added Zero-Decryption Account Queries**: Upgraded `get_proxy` to single-row primary-key lookup, added an epoch-versioned in-memory proxy snapshot cache inside `RouteResolver`, introduced single-transaction batch proxy persistence and zero-`AES-GCM` lightweight account queries, and added overview composite indexes + 72-hour time bounds for 24h trend aggregation.
- **Off-Main-Thread Heavy I/O & Concurrent Fetch Rendering Isolation**: Moved `.mdbak` encrypted backup export/import (210k-round `PBKDF2`), multi-condition regex content filtering, `FTS5` search, archive exports, and concurrent `.eml` writes onto `spawn_blocking` background threads; silenced log-drawer state updates into a ring buffer while closed, wrapped persistent tabs in `React.memo`, and accelerated 100ms streaming message sorting.

### 🤖 MCP Long-Task Reliability & Coalesced Real-Time UI Sync
- **Non-Retrying `stdio --mcp` Bridge & `32 MB` Payload Support**: Extended live-GUI bridge timeout to 900s while restricting headless fallback strictly to `is_connect()` socket refusals (preventing duplicate execution on long batch fetches or Mail Merge runs); raised the loopback HTTP/MCP body limit to `32 MB` with a 20s sliding read timeout for `20 MB` Base64 attachments and 10k+ account imports.
- **60ms Coalesced UI Sync & Conflict-Free Live Settings**: Synchronized PIN lock, anti-capture shield, autostart, and global hotkeys immediately on MCP backup restore / settings updates; coalesced multi-event bursts into a single 60ms frontend refresh, auto-cleared deleted reader messages and orphaned group/tag filters, and prevented open Settings dialogs from rolling back AI-applied theme/language updates on `Esc`.

### 🎨 Live `9pt–18pt` Virtualized Scaling, Modal Polish & Linux / macOS Desktop Parity
- **Zero-Overlap Live Font Scaling & `ResizeObserver` Mail Cards**: Live-synced `9pt–18pt` font-slider previews and shared `ResizeObserver` measurements across virtualized account and message lists; fixed `px -> rem` column-width base scaling, resolved 4 dark-mode button hover contrast glitches, elevated `UpdateModal` `z-index`, refined `iCloud HME` scrolling & stepped `Esc` back-navigation, added Mail Merge accidental-close protection, and wired User Guide cards directly to target Settings tabs.
- **Linux & macOS Native Desktop Refinements**: Added 8-way frameless edge resizing on Linux/non-Windows, Unix Domain Socket single-instance wakeup & `.eml` forwarding, macOS Dock `RunEvent::Reopen` window restoration, trayless Linux taskbar-minimize fallback, persistent `X11/Wayland` clipboard ownership (`wayland-data-control`), proxy-bridged iCloud WebView sign-in, and isolated macOS/Linux Outlook maintenance WebView profiles.

---

## [v1.8.1] - 2026-12-29

### 🤖 Native Full-Access Dual-Transport `MCP (Model Context Protocol)` AI Server
- **Zero-Dependency Tri-Channel AI Connectivity**: Natively embeds **Streamable HTTP (`http://127.0.0.1:17880/mcp`), Legacy HTTP+SSE (`/mcp/sse`), native `stdio` CLI (`MailDesk --mcp`), and Universal HTTP Tool RPC (`POST /api/v1/tool`)** across Windows, macOS, and Linux — connecting directly to **Claude Desktop, Claude Code, Cursor, Windsurf, Cline, Cherry Studio, and Codex** (bi-directionally syncing with the live desktop UI when open, or operating headlessly against the local encrypted SQLite vault when closed).
- **33 Full-Access MCP Tools + 8 Live Resources + 3 Workflow Prompts (100% Feature & Credential Coverage)**:
  - **Accounts & Full Plaintext Credentials**: Full-field account creation, deep editing, `batch_patch`, `batch_delete`, customizable plaintext credential export (`password`, `ClientID`, `RefreshToken`, `2FA` seeds, proxies), bulk import, 100-account live connectivity probing, and DoH `MX` corporate discovery;
  - **OAuth2 Minting, Live Sync & Auto-Activation**: Force-refresh Microsoft/Google tokens (returning fresh plaintext `access_token` + rotated `refresh_token`), Microsoft Device Code login, full-workspace concurrent sync, OTP/magic-link extraction, batch `2FA TOTP` generation, and **proxy-isolated automatic verification-link visiting**;
  - **Search, Attachments, Compose & Translation**: `FTS5` full-text search, un-truncated text/HTML & `.eml` reading, binary `Base64` attachment extraction, dual-stack `Graph ⇄ SMTP` sending with attachments, multi-sender **Mail Merge**, and 4-tier failover email translation;
  - **Outlook Rules, Proxy Pool, Plugins & System Control**: Outlook security rule audits, cloud forwarding rule management & `Junk`-to-`Inbox` rescue, dynamic proxy API refill & speed testing, **1-click Plugin Marketplace install/toggle**, full **Cloudflare Temp-Mail** & **iCloud Hide My Email** management, plus full control over system settings, Webhooks, Automation Rules, Schedules, `.mdbak` encrypted backups, logs, and clipboard.

### ⚙️ Settings "Local API & MCP" 1-Click Config Generator & Bilingual Guide
- **Out-of-the-Box Readiness & 1-Click `mcp.json` Snippets**: Upgraded **Settings ➔ Local API & MCP** and the interactive User Guide with default auto-enabled `127.0.0.1` loopback listening and full read/write AI permissions (with an optional 1-click Read-Only safety switch and `Ctrl+L` PIN-lock boundary), pre-filled `MCP (HTTP)` & `MCP (stdio)` copyable JSON configs, and standalone bilingual documentation ([MCP.md](docs/MCP.md) / [MCP.en.md](docs/MCP.en.md)).

---

## [v1.8.0] - 2026-12-26

### 🐧 Official Linux Desktop Support (`.deb`, `.rpm` & `.AppImage`)
- **Full Windows · macOS · Linux Tri-Platform Coverage**: Introduces official native Linux builds across three formats — a universal zero-install **`.AppImage` Portable** binary, a **`.deb` package** for Ubuntu 22.04+ / Debian 12+ / Linux Mint / Pop!_OS / Deepin, and an **`.rpm` package** for Fedora 38+ / RHEL 9+ / Rocky / openSUSE — with 100% feature parity across dual-stack OAuth2, Outlook Maintenance, localhost REST API, the Plugin Marketplace, and iCloud / Cloudflare alias suites.
- **Portable `$APPIMAGE` Data Resolution & `Ed25519` Atomic In-Place Hot Self-Update**: Resolves the real outer `$APPIMAGE` host binary path outside ephemeral `/tmp/.mount_*` FUSE mounts, enabling portable sibling `MailDesk Data` directories and zero-root atomic in-place `.AppImage` hot updates verified by offline `Ed25519` signatures and `SHA-256` digests (while auto-matching `.deb` / `.rpm` assets for system-managed installs).

### 🔐 Native Linux Keyring Encryption & Wayland / Desktop Integration
- **Secret Service Keyring + Machine-Bound Vault Fallback**: Stores the 32-byte `AES-256-GCM` master key in **GNOME Keyring / KDE Wallet** via `libsecret` (`secret-tool`), seamlessly falling back on minimal window managers to a `/etc/machine-id`-bound `PBKDF2-HMAC-SHA256 + AES-256-GCM` keyfile with `0600` owner-only permissions, plus full **Windows ⇄ macOS ⇄ Linux** `.mdbak` encrypted vault migration.
- **Wayland / NVIDIA Blank-Window Guard, XDG Autostart & CJK Typography**: Automatically sets `WEBKIT_DISABLE_DMABUF_RENDERER=1` before `WebKitGTK 4.1` initialization (respecting explicit user overrides) to prevent Wayland + NVIDIA DMA-BUF blank windows; adds `~/.config/autostart/maildesk.desktop` user autostart, `libayatana-appindicator3` system tray integration, `Noto Sans CJK` / `Source Han Sans` font stacks, and automated `Xvfb` GUI cold-start smoke tests in CI/Release pipelines.

---

## [v1.7.1] - 2026-12-26

### ⚡ Full Workspace Keyboard Flow Restoration & Boundary Polish
- **Fixed Permanent GPU Shader Warmup Blocking Workspace Shortcuts**: Switched the 2px persistent D3D11 backdrop-blur warmup node to a dedicated `.md-gpu-shader-backdrop` class so `.md-modal-backdrop` modal detection never false-triggers while no dialog is open — fully restoring **`↑ / ↓` account switching, `J / K` mail navigation, `F5` quick-refresh, `Ctrl+F` search focus, and direct `Ctrl+V` smart clipboard account import**.
- **Account-Table Keyboard Filter & Zone Isolation**: Prevented `Ctrl+C` from copying an account hidden by an active search/group filter, auto-selected the first visible filtered account on `Enter`, blocked `↑ / ↓` event bubbling on empty account lists, and isolated `Delete` in the account pane from accidentally opening the mail deletion dialog.

### ☁️ Cloudflare Domain Temp-Mail Suite Enhancements
- **On-Demand Decrypted `Email----JWT` & CSV Credential Export**: Added a PIN-lock and plugin-state guarded credential export command powering 1-click `email----jwt` clipboard copy, `.txt` token dumps, and full `.csv` reports, plus instant sidebar group hiding on plugin disable.
- **Automatic >30-Mail Pagination, 5x Concurrent HTTP/2 Sync & Remote Server Delete**: Automatically paginates `offset += 30` when fetching accounts with >30 messages (early-stopping on known IDs), upgrades **Sync All** to 5x concurrent fetching over a single shared Worker HTTP/2 connection pool, and calls Worker `DELETE /api/mails/{id}` when **"Also permanently delete from server"** is checked.

### 🛡️ Zero Dependabot Alerts & CI Pipeline Refinements
- **100% Zero Dependency Vulnerabilities**: Upgraded `zip` (`>= 9.0.5`) and `lru` (`>= 0.16.3`) in `Cargo.toml` / `Cargo.lock`, clearing all 4 GitHub Dependabot advisories alongside `0` `npm audit` issues.
- **CI / Release Workflow Improvements**: Added `concurrency` auto-cancellation and `cargo check --bins` to `ci.yml`, and refined `[mac-only]` platform download table rendering in `release.yml`.

---

## [v1.7.0] - 2026-12-26

### 🍎 Full Windows & macOS Cross-Platform Parity (`arm64` / `x64` / `universal`)
- **macOS Synchronized to `v1.7.0`**: Brings every major capability introduced across `v1.6.0–v1.7.0` (**Local `HTTP REST API`, Dynamic Proxy Auto-Refill, Round-Robin Mail Merge, Outlook Maintenance & Cloud Rules Suite, 8-Language Lazy-Loaded UI, Minimalist App-Tile Plugin Marketplace, iCloud Hide My Email Suite, Cloudflare Domain Temp-Mail Suite, Interactive User Guide, and 5,000-Row Virtualized Batch Modals**) natively to macOS (**Apple Silicon `M1–M4`**, **Intel `x64`**, and **Universal** DMG/ZIP builds).
- **Native `WKWebView` Profile Isolation & Privacy Shield Parity**: Added deterministic RFC 4122 `WKWebsiteDataStore` profile identifiers for isolated multi-account cloud sessions on macOS, native `NSWindowSharingNone` screen-capture protection, and seamless **Windows ⇄ macOS** `.mdbak` encrypted vault migration (including plugins and cloud alias sessions).

### ☁️ New Official Optional Plugin: Cloudflare Domain Temp-Mail Suite (`official.cloudflare-temp-mail`)
- **Direct Self-Hosted `cloudflare_temp_email` Worker Integration**: Install on demand from the Plugin Center to unlock the **CF Temp-Mail** studio (zero UI footprint when uninstalled or disabled, with lossless local mail retention). Supports public endpoints, `x-custom-auth` private site passwords, automatic `x-admin-auth` admin fallback when public registration is disabled, 1-click domain discovery, and bound proxy routing.
- **Batch Sub-Address Creation, Smart `JWT` Import & Native MIME Sync**: Batch-create `1–50` custom-prefix or random domain addresses in one click, or paste existing `Address JWT` tokens (automatically decoding the target address from the JWT payload). All addresses sync directly into the main **Mail** table with full support for concurrent batch fetch, `F5` quick-refresh, Webhook rules, and `/api/v1/code` REST API polling.

### ⌨️ Full Account-Table Keyboard Flow & Bilingual Developer Docs
- **Account-Table Keyboard Navigation**: Navigate accounts rapidly with `↑ / ↓` (live-updating the message list below), press `Ctrl+C` / `⌘ C` (with no text selection) for zero-shift instant email copying, `Space` to toggle batch selection, and `Enter` to jump straight into the mail list for `J / K` reading.
- **Dedicated Bilingual API & Plugin Guides**: Added standalone **[Local HTTP REST API Guide](docs/LOCAL_API.en.md)** (`curl`, `Python`, and `Playwright` examples) and **[Plugin System & Developer Guide](docs/PLUGINS.en.md)** alongside refreshed live `v1.7.0` screenshots.

---

## [v1.6.9] - 2026-12-26

### 🚀 Big-Data Performance Leap & Per-Locale Lazy Code Splitting
- **7 Independent Per-Locale Bundles + `O(1)` Template Prefix Short-Circuit**: Split the monolithic `935 KB` dictionary into 7 on-demand per-locale chunks (`zh-TW / en / ja / ko / ru / es / fr`, only `67–81 KB` gzipped each) so the main and tray WebViews load only the active language (~80% memory & parse reduction). Added static prefix/suffix `O(1)` short-circuiting before regex matching and seamless fallback retention during first-time cross-locale switches to eliminate 1-frame Chinese flashes.
- **Full Virtualization Across Batch Modals & Isolated 2FA Ticker**: Virtualized **Bulk Import Preview**, **Batch Alive Check** (eliminating `O(N^2)` streaming progress Map allocations in favor of in-place incremental refs + 80ms throttled flushes), and **Content Filter Studio** via `@tanstack/react-virtual` for 120fps scrolling across **5,000+ rows**; moved the 1Hz `2FA TOTP` countdown ticker down into visible `TotpCountdownChip` micro-components (`0%` background CPU when hidden or on other tabs).
- **Indexed Single-Account SQLite Lookup, `reqwest` HTTP/2 Pool Reuse & 24/7 Resource Pruning**: Added indexed `find_accounts_by_email` (avoiding full-table AES-GCM decryption on `/api/v1/code` polling), added global message timestamp & `catch_all_recipient` indexes with single-pass `dashboard_overview` SQL aggregation, introduced a bounded LRU `reqwest::Client` cache to reuse HTTP/2 Keep-Alive TLS connections per proxy route, added mid-batch dynamic proxy pool auto-refill to Batch Alive Check, and auto-pruned idle lock maps and `audit_events` rows.

### ✨ Workflow Completion, Sandbox Hardening & 8-Language Official Plugins
- **1-Click iCloud Hide My Email Forwarding Target Switcher**: Extracted all verified `forwardToEmails` candidates from Apple `/v2/hme/list` and wired `/v1/hme/updateForwardTo` into a viewport-aware `Portal` dropdown right on each iCloud+ account card.
- **8-Language Official JS Plugin Reports & Automatic Built-In Script Hot-Sync**: Passed active `ctx.locale` into the Web Worker sandbox so all 4 official executable plugins (Security & Phishing Inspector, Body Asset Harvester, Clean Markdown Converter, and Domain Health Auditor) generate reports in all 8 UI languages, while automatically syncing installed `official.*` scripts on disk to the latest built-in version.
- **Lock-Screen Boundary Closure, Sandboxed Compose HTML Preview & Light-Paper Reader Fix**: Prevented offscreen modal warmup from decrypting credentials, blocked `Ctrl+F` focus bypasses while locked, added high-contrast window controls to the lock screen (`CloseWindowModal` elevated to `z-[235]`), moved Compose HTML preview into an offline-CSP `IsolatedEmailFrame` (with eye-care dark toggle, `180px–420px` auto-height, and hidden-alive `<textarea>` preserving `Ctrl+Z` undo history), and fixed white-on-white text when viewing unstyled HTML emails in Original White Paper mode under dark themes.

### 🛠️ OAuth2 Resilience, Lossless `.mdbak` Restore & Desktop Micro-Polish
- **RT-Fingerprinted OAuth2 Cache, `401` Self-Healing Retry & Test-Then-Save Rotation Continuity**: Wired cloud rule token acquisition into per-account mutexes, keyed `OAUTH_ACCESS_TOKEN_CACHE` by Refresh Token fingerprint, added automatic 1x cache-invalidation + force-refresh retry on `401 / XOAUTH2` failures across `Graph / IMAP / SMTP`, preserved rotated Refresh Tokens when testing new credentials on both new and existing accounts before saving, and supported in-place protocol/email edits on existing accounts.
- **Lossless `.mdbak` Webhook/Schedule Restore & Multipart HTML OTP Fallback**: Preserved Webhooks, foreign-key-linked automation rules, and per-group sync schedules across `.mdbak` restores while cleaning orphan plugins and smoothly locking PIN-protected backups; extracted HTML OTP codes when `multipart/alternative` `text/plain` parts contain only placeholder text; preserved active email translations across async remote image hydration; parsed `user/pass` fields in JSON proxy APIs; and added `Transfer-Encoding: chunked` support to the local REST API.
- **Tactile Desktop Ergonomics**: Eliminated the 4px top Fitts's-Law dead zone above maximized window control buttons and prevented accidental maximized drag-tearing inside content cards; supported dropping multiple `.txt / .csv` files at once for merged import preview; made inline email/TOTP copy feedback zero-shift (`0px` layout jitter); added nearest-X snapping on the 24h trend chart and click-to-filter on status donut segments; removed the 8px hover gap between expanded toasts with in-place duplicate refresh; added `IME` composition guards, `Esc`/scroll menu dismissal, and atomic `SettingsModal` live-preview rollback across all close paths.

---

## [v1.6.8] - 2026-12-25

### ✨ Built-In Interactive User Guide & Minimalist Plugin Center Redesign
- **Sidebar Interactive User Guide (`Guide`)**: Added a dedicated **Guide** entry at the bottom of the slim main navigation rail (and inside the `Ctrl+K` command palette), offering a 7-chapter two-column card handbook covering **Quick Start, Supported Providers & Bulk Import, OTP & Local REST API, Outlook Maintenance, Plugins & iCloud Hide My Email, Proxy Anti-Risk & `.mdbak` Backup, and Full Keyboard Shortcuts**, complete with instant keyword filtering and 1-click feature navigation.
- **Minimalist App-Tile Plugin Center**: Rebuilt the Installed and Marketplace views into clean, zero-paragraph icon tiles (`44×44` brand squircle icon + title + category pill/version + single primary CTA). Full descriptions, tags, and sandbox permission lists now open on demand inside a **Plugin Detail Modal**, while developer and low-frequency maintenance tools live inside a tidy top-right `⋯` menu.

### ⚡ Zero-Stutter First Modal Open & Input Context Menu Fixes
- **Instant Frame-0 Secondary Modal Opening**: Eliminated full-window `.md-stage-receded` scale/border-radius re-rasterization so D3D11 caches the backdrop blur texture immediately while keeping the GPU shader warmup layer persistently resident. Added a background `requestIdleCallback` offscreen pre-render queue to warm up V8 JIT, React Fiber trees, and i18n text nodes for secondary modals ahead of first click, alongside progressive `24 ➔ 120` alias mounting in `ICloudHmeModal` and lazy search-index construction in `CommandPaletteModal`.
- **Fixed Missing `Copy / Cut` on Right-Click Selection in Email & Number Inputs**: Captured live `window.getSelection()` before shifting focus so Chromium inputs (`type="email"`, `type="number"`) where `selectionStart` throws `InvalidStateError` properly display **Copy / Cut** and replace selected ranges cleanly on paste.
- **Reader, Filter & High-DPI Refinements**: Added smart dark-theme contrast adaptation, natural `↑ / ↓` keyboard scrolling, and rapid `J / K` navigation stability in the sandboxed email reader; auto-scrolled FTS5 search jumps into view; added `400%` scrollable pixel zoom for image attachments; allowed free backspace clearing in numeric settings fields; and guarded all user dynamic data (emails, subjects, notes, tags, groups, proxies) with `data-no-i18n`.

### 🛡️ Concurrency Safety, Protocol Resilience & Cross-Device Backup Upgrades
- **Per-Account `OAuth2` Token Refresh Mutex & Fresh Credential Reload**: Added per-account async refresh locking, post-lock SQLite freshest `Refresh Token` reload hooks, and a 120s-margin `Access Token` memory cache to prevent concurrent mail sync, alive checks, and cloud rule calls from double-spending rolling Microsoft refresh tokens.
- **Non-Destructive `iCloud HME` Plugin Toggle & Full `.mdbak` Migration**: Disabling or uninstalling the `iCloud Hide My Email` plugin now preserves all locally synced alias messages, notes, and `.eml` archives while cleanly filtering them out of dashboard stats, FTS5 search, tray unread counts, scheduled sync, and local REST APIs until re-enabled. Cross-device encrypted `.mdbak` backups now bundle **iCloud HME sessions, plugin configurations, and custom local plugin packages** (decrypting machine-bound DPAPI secrets into the `AES-256-GCM` archive and re-binding on restore).
- **Unicode-Safe Windows Self-Updater & Automatic `UAC` Elevation**: Added `UTF-8 BOM` headers and `-LiteralPath` escaping across the updater PowerShell script (supporting Chinese/Unicode usernames and bracketed paths) plus automatic `RunAs` UAC elevation when installed under `Program Files` with safe app relaunch fallback if cancelled.
- **Protocol Edge-Case & Loopback Proxy Bridge Hardening**: Added 64 KiB chunked draining for `> 26 MiB` IMAP literals, pre-continuation `* EXISTS` capture in `IMAP IDLE`, non-destructive cursor handling in `fetch_headers_only` mode, Unicode character distance counting for 4-digit OTP cues adjacent to CJK characters, single-pass `&#x...;` HTML entity decoding, SMTP `<...>` address stripping with `AUTH PLAIN` fallback, active OAuth callback port whitelisting on the local WebView `SOCKS5` bridge, and strict `HTTP 423 Locked` responses on the local REST API while PIN lock is active.

---

## [v1.6.7] - 2026-12-25

### 🧩 Plugin Center & Extension Marketplace
- **Built-In Official Plugin Marketplace & Remote Registry Subscriptions**: Added a dedicated **Plugins** workspace featuring curated official extensions (**AI & SaaS OTP Extractor Pack**, **Cloud & E-Commerce OTP Rules**, **Telegram Bot Forwarder**, **Local CSV OTP Ledger**, **Email Security Header & Link Inspector**, and **iCloud Hide My Email Suite**). Supports 1-click install, enable/disable, visual settings schema, uninstall, and custom remote `JSON` registry subscriptions.
- **Local Plugin Import & Isolated Web Worker Sandbox**: Import `.zip` packages, plugin folders, or single `.js` scripts directly from disk, or export a **Starter Plugin Template (`.zip`)** in one click. Third-party JS actions execute inside a permission-scoped, timeout-guarded `Web Worker` sandbox with 1-click **Rescan Historical Mail Library**.

### ☁️ iCloud Hide My Email Suite (`official.icloud-hme-suite`)
- **Isolated Embedded WebView Login & 1-Click Renewal**: Manage multiple Global (`icloud.com`) and China Mainland (`icloud.com.cn`) iCloud+ accounts simultaneously. Features per-account isolated WebView2 popup sign-in (preserving Apple `HSA-TRUST` trusted-device cookies on renewal to avoid repeated SMS 2FA) plus manual Cookie Header / JSON import, encrypted locally with `Windows DPAPI / macOS Keychain + AES-256-GCM`.
- **Cross-Account Batch Alias Generator & Background Auto-Scheduler**: Batch-generate Hide My Email aliases with round-robin account polling and Apple hourly rate-limit protection, run a configurable background timed alias generator, toggle alias forwarding active/inactive, permanently delete aliases, and export to `TXT / CSV / JSON`.
- **Passwordless iCloud Webmail (`CoreMail`) Sync & Cross-Account Forwarding Aggregation**: Automatically syncs all HME aliases and the primary `@icloud.com` inbox into the main **Mail** workspace while the plugin is installed and enabled (and cleanly retracts all virtual entries immediately when disabled or uninstalled). Directly fetches Inbox & Junk messages via `CoreMail` JSON-RPC without requiring an App-Specific Password, and automatically aggregates externally forwarded (`forwardToEmail`) alias emails across any receiving mailbox added to MailDesk.

### ✨ Modern System Tray Control Center & UI Polish
- **Pre-Warmed Custom Windows System Tray Control Center**: Upgraded the Windows right-click tray menu to an instant (`< 2ms`), DWM rounded-corner control card that automatically avoids overlapping the Windows 11/10 `^` tray overflow flyout, displaying live account/unread/proxy counters, a 1-click latest OTP copy card, background fetch all, global proxy rotation switch, Settings shortcut, and `Alt+X` window toggle.
- **Floating Sidebar Count Badges & Complete 8-Language Localization**: Redesigned multi-digit (`99+`) badges on the slim navigation rail into opaque floating corner micro-pills with surface ring cutouts so badges never overlap navigation icons, and added full 8-language dictionary coverage across all new plugin, tray, and iCloud HME interfaces.

---

## [v1.6.2] - 2026-12-25

### 🛡️ Security Hardening & Privacy Lock Upgrades
- **Full-Stack PIN Lock Boundary & Salted `v2$` Hashing**: Enforced Rust-level `app_locked` state alongside salted SHA-256 PIN hashing (backward-compatible with existing PINs). Before unlocking on cold start, zero decrypted credentials, messages, or logs are sent to WebView memory; while locked, system tray OTP previews and `Ctrl+Alt+C` global copy hotkeys are blocked, auxiliary maintenance windows and open popovers/menus close automatically, and background keyboard/drag-drop bypasses are sealed.
- **Strict Loopback `CORS` & Per-Account Isolation in Local `HTTP REST API`**: Restricted CORS headers to verified loopback origins (`tauri.localhost`, `127.0.0.1`, `localhost`, `[::1]`), returned `HTTP 404` when querying non-existent `email` on `/api/v1/messages`, prioritized exact primary email match on `/api/v1/code`, and supported inline dedicated proxy creation in `/api/v1/accounts/import`.
- **Proxy-Aware Outbound `SSRF` Guard & Reserved Range Hardening**: Delegated public hostname DNS resolution to the active proxy/upstream tunnel when proxying is enabled (preventing `Clash Fake-IP` or poisoned local DNS from blocking remote images, Telegram/Discord Webhooks, or activation links) while blocking literal private, `198.18.0.0/15`, and IPv4-mapped IPv6 loopback addresses.
- **Lossless `2FA` Credential Export/Import Symmetry & Read-Only Install Fallback**: Fixed `2FA` field shifting on passwordless OAuth accounts and preserved `SMTP` presets when re-importing `2FA`-enabled accounts; added Windows write-permission probing so installs under protected folders like `C:\Program Files` seamlessly fall back to `%LOCALAPPDATA%\MailDesk`.

### 🔧 Protocol, Automation & Sync Reliability Fixes
- **Microsoft Graph Attachments, Inline `cid:` Images, Historical Pagination & Stable `internetMessageId`**: Fixed Graph `/attachments` OData `$select` HTTP 400 errors so attachments and inline images load reliably; switched to RFC 5322 `internetMessageId` deduplication with `ccRecipients`, custom folder name-to-ID resolution, RFC 3986 path encoding, and multi-page historical pagination beyond 50 messages.
- **HTML Email `<style>` Preservation & Clean Plain-Text Extraction**: Upgraded to tag-paired regex sanitization so commercial HTML emails retain full `<style>` typography and button layouts while `html_to_text` strips 100% of `<head>/<style>` CSS rules before OTP extraction.
- **Accurate `OAuth2` Token Rotation Counts & Full Rotation Persistence**: Fixed `rotated_count` reporting during manual/scheduled token refreshes and persisted newly rotated Microsoft Refresh Tokens during Outlook security audits and cloud inbox rule operations.
- **True Junk Folder Detection, Deduplicated Automation Triggers & `.eml`-Free Dual-Stack Forwarding**: Prevented `Trash / Deleted Items` from being misclassified as Junk during auto-rescue; ensured Webhook pushes and auto-forwarding trigger strictly once for newly inserted emails, added 3-mode Webhook templates (OTP / Link / General Rule Hit), and enabled `Graph ⇄ SMTP` auto-forwarding even when `.eml` disk archiving is disabled.
- **`IMAP IDLE` Hot-Reconnect on Proxy Changes, Per-Account Fetch Mutex & 2-Hop Proxy Fixes**: Automatically reconnects active `IDLE` watchers when proxies or credentials change and cleans up exited handles; added per-account fetch locking, single-hop upstream proxy fallback, POP3 oversized stream draining, IMAP Modified UTF-7 Chinese folder encoding, and `--minimized` autostart window maximize/bounds persistence.

### ✨ UI Polish, Smooth Animations & 8-Language Refinements
- **Zero-Leak Event Subscriptions & Lazy-Loaded 8-Language Dictionary Chunk**: Code-split the 2,000+ entry multilingual dictionary for faster cold start; eliminated redundant Tauri event re-bindings on search/account switch, cross-account quick-refresh reader hijacking, search-reset jumps in the standalone mail viewer, and mail-merge draft loss.
- **Top-Most Nested Modal `Esc` Stack, Top-Level `Portal` & Sandboxed Reader Shortcut Forwarding**: Pressing `Esc` on stacked confirmation dialogs now closes only the top-most dialog; rendered `ModalShell` via `document.body` Portal so nested delete modals never clip at `16pt–18pt`; forwarded `Esc`, `Ctrl+L`, `Ctrl+K`, and `J/K/C/S/R/F` shortcuts plus smooth `#anchor` scrolling from inside the HTML email iframe, and fixed high-contrast OTP pills on white paper under dark themes.
- **Multilingual Overflow Protection, Collapsible `AnimatePresence` & Helper Bar Dock Toggle**: Refined sidebar rail, 6-pill mail filter bar, 24h trend SVG hover tooltips, custom quick-action icons, and context menus across all 8 languages and large font scales; added smooth collapse animations across advanced panels, top/bottom dock toggling and safe DOM assignment in the isolated Outlook helper bar, and direct dedicated-proxy selection in Add/Edit Account.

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
