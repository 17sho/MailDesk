# MailDesk MCP (Model Context Protocol) Full-Access AI Control Guide

**[🇨🇳 简体中文](MCP.md) · 🇺🇸 English**

MailDesk embeds a zero-dependency, **full-access MCP (Model Context Protocol)** dual-transport server in Rust (`2025-06-18` / `2025-03-26` Streamable HTTP, `2024-11-05` HTTP+SSE, and native `stdio` `MailDesk --mcp`), **enabled with full read/write permissions out of the box**.

**100% of MailDesk's desktop capabilities and credentials are open to AI control**: AI agents (**Claude Desktop, Claude Code, Cursor, Windsurf, Cline, Cherry Studio, Codex, Antigravity**, etc.) can operate every single module in MailDesk through **33 high-cohesion MCP tools + 8 live resources** — including **full credential read/export & account editing, live OAuth2 `access_token` / `refresh_token` minting & Device Code login, full-workspace concurrent fetching, OTP extraction, proxy-routed silent activation-link clicking, batch `2FA TOTP` generation, `FTS5` search, binary attachment extraction, email sending with attachments, multi-sender Mail Merge, email translation, Outlook cloud inbox rules & Junk rescue, proxy pool speed-testing & API auto-refill, Plugin Marketplace install/toggle, Cloudflare Temp-Mail & iCloud Hide My Email full management, Webhooks, Automation Rules, Schedules, `.mdbak` encrypted backups, system settings, logs, and clipboard**.

---

## 1. Out-of-the-Box Transports (Enabled by Default)

Open **Settings (`Ctrl+,` / `⌘ ,`) ➔ Local API & MCP** and click **Copy MCP Config** or **Copy stdio Config**:

| Transport | Endpoint / Command | Target Clients | Highlights |
| :--- | :--- | :--- | :--- |
| **A. Streamable HTTP / SSE** | `http://127.0.0.1:17880/mcp`<br/>(plus `/mcp/sse`) | **Cursor, Windsurf, Claude Code, Cherry Studio, Cline, Antigravity** | **Auto-listening on `127.0.0.1:17880` by default**; syncs bi-directionally with the live desktop UI |
| **B. Native `stdio` CLI** | `MailDesk --mcp` | **Claude Desktop, Claude Code, Codex, Cursor** | Bridges to the live GUI when open, or runs headlessly against the local SQLite vault when closed |
| **C. Universal HTTP Tool RPC** | `POST http://127.0.0.1:17880/api/v1/tool` | **Python / Node.js / Go / `curl` scripts** | Invoke any of the 33 MCP tools directly via plain HTTP JSON `{"name":"maildesk_...","arguments":{...}}` |

---

## 2. Complete 33-Tool Full-Access Matrix

| Domain | Tool Name | Full Capabilities |
| :--- | :--- | :--- |
| **1. Status** | `maildesk_status` | Version, account/mail counts, `StorageStats`, proxy switches, API/MCP endpoints & active plugins |
| **2. Accounts & Secrets** | `maildesk_list_accounts` | Query accounts with `include_secrets: true` by default (full password, `ClientID`, `RefreshToken`, `2FA` seed, recovery email, IMAP/SMTP hosts & proxy ID) |
| **2. Accounts & Secrets** | `maildesk_get_account_credentials` | Export full plaintext credentials using `full`, `oauth4`, `email_pass`, `csv`, `json`, or custom `{email}`/`{password}`/`{refresh_token}` templates (or write directly to disk) |
| **2. Accounts & Secrets** | `maildesk_import_accounts` | Bulk-parse and import credentials, 4-part Microsoft OAuth bundles, 2FA seeds & inline dedicated proxies |
| **2. Accounts & Secrets** | `maildesk_upsert_account` | **Create, full-field edit, `batch_patch`, or `batch_delete`** accounts (passwords, hosts/ports, OAuth tokens, 2FA seeds, proxies, `IMAP IDLE`, groups, notes) |
| **2. Accounts & Secrets** | `maildesk_manage_account` | Quick account note, group, tag, `IMAP IDLE`, and delete actions |
| **2. Accounts & Secrets** | `maildesk_check_account_alive` | Concurrent IMAP/POP3/Graph/SMTP connectivity probe (up to 100 accounts) + DoH `MX` server auto-discovery |
| **3. Groups & Tags** | `maildesk_list_groups_and_tags` | List nested account group hierarchy and color tags |
| **3. Groups & Tags** | `maildesk_manage_groups_and_tags` | Create/rename/delete nested groups, create/delete color tags, and batch assign/unassign tags |
| **4. OAuth2 Center** | `maildesk_oauth_tokens` | Force-refresh Microsoft/Google OAuth2 tokens for 1–50 accounts (**returns fresh plaintext `access_token` + rotated `refresh_token`**), plus Microsoft Device Code login (`start_device_code` / `poll_device_code`) |
| **5. Sync, OTP & 2FA** | `maildesk_get_verification_code` | Live `refresh: true` sync + extract OTP / magic link by email, Catch-All `to`, sender, subject, or delimiters |
| **5. Sync, OTP & 2FA** | `maildesk_get_totp_code` | Generate live 6-digit `2FA TOTP` codes for an account, all 2FA accounts (`all_totp: true`), or any raw `Base32` secret |
| **5. Sync, OTP & 2FA** | `maildesk_fetch_emails` | Live sync single account, list, group, or **`all: true` full workspace** concurrently |
| **6. Mail & Attachments** | `maildesk_list_messages` | List messages filtered by email, Catch-All `to`, folder, unread, starred, has-code, sender, or subject |
| **6. Mail & Attachments** | `maildesk_search_messages` | Millisecond SQLite `FTS5` full-text search across subjects, senders, and bodies |
| **6. Mail & Attachments** | `maildesk_read_message` | Read full headers, recipients, OTPs, links, attachment list, and un-truncated text/HTML (or parse any local `.eml` file) |
| **6. Mail & Attachments** | `maildesk_update_messages` | Mark read/unread, star/unstar, edit message note, local tombstone + remote server delete, clear account cache, or purge expired mail |
| **6. Mail & Attachments** | `maildesk_attachments_and_export` | Read attachment binary (`Base64` + UTF-8 preview) or save to disk, batch-export attachments, export `.eml`, HTML archives, or CSV |
| **7. Filter, Visit & Translate** | `maildesk_filter_and_extract` | Multi-condition `AND/OR` content filtering, `$1..$N` regex capture columns, and delimiter slicing |
| **7. Filter, Visit & Translate** | `maildesk_visit_action_links` | **Auto-click verification/magic links** through each account's bound proxy and return HTTP status & final URL |
| **7. Filter, Visit & Translate** | `maildesk_translate_email` | Translate any stored message or text/segment batch via the 4-tier failover translation engine |
| **8. Compose & Merge** | `maildesk_send_email` | Dual-stack `Microsoft Graph ⇄ SMTP` sending with CC/BCC/Reply-To, HTML body, and **local file or Base64 attachments** |
| **8. Compose & Merge** | `maildesk_send_mail_merge` | **Multi-sender Round-Robin Mail Merge** with `{{email}}`, `{{rand6}}`, and custom column macros |
| **9. Outlook Suite** | `maildesk_outlook_maintenance` | Security rule audit, list/create/batch-create/delete Outlook server rules, 1-click purge risky rules, **rescue `Junk` back to `Inbox`**, and launch isolated Web Assistant |
| **10. Proxy Pool** | `maildesk_manage_proxies` | List proxies (with credentials), add/batch-import, pull from dynamic proxy API, speed-test, disable dead proxies, bind accounts, and toggle global & 2-hop upstream proxies |
| **11. Plugins & Cloud Aliases** | `maildesk_manage_plugins` | List marketplace & installed plugins, **1-click install / enable / disable / uninstall any plugin**, edit plugin settings, import local plugins, manage registries & rescan mail |
| **11. Plugins & Cloud Aliases** | `maildesk_cf_temp_mail_list` | List Cloudflare Temp-Mail config, domains & addresses (with `include_jwt: true` plaintext JWTs) |
| **11. Plugins & Cloud Aliases** | `maildesk_cf_temp_mail_create` | Batch-create 1–50 custom-domain temp emails (auto-enabling the plugin if needed) |
| **11. Plugins & Cloud Aliases** | `maildesk_cf_temp_mail_manage` | Configure/probe Worker URL & passwords, import JWTs, 5x concurrent inbox sync, delete addresses & export `email----jwt` |
| **11. Plugins & Cloud Aliases** | `maildesk_icloud_hme_list` | List Apple parent accounts, forwarding targets, scheduler status & `@icloud.com` aliases |
| **11. Plugins & Cloud Aliases** | `maildesk_icloud_hme_create` | Batch-create 1–20 `@icloud.com` Hide My Email aliases (auto-enabling the plugin if needed) |
| **11. Plugins & Cloud Aliases** | `maildesk_icloud_hme_manage` | Upsert iCloud cookies / launch login WebView, validate session, sync aliases, **switch `forwardToEmail`**, toggle/delete aliases, sync `CoreMail`, bind IMAP & control scheduler |
| **12. Automation & System** | `maildesk_automation_and_system` | Read/patch full `EnterpriseSettings` & `UiPreferences`, manage/test **Webhooks**, **Automation Rules**, and **Schedules**, export/import **`.mdbak` encrypted backups**, run SQLite `VACUUM`, inspect logs/audit events, and read/write clipboard |

---

## 3. Built-in 8 Live MCP Resources

- `maildesk://status` · `maildesk://accounts` · `maildesk://groups` · `maildesk://messages/recent`
- `maildesk://proxies` · `maildesk://plugins` · `maildesk://settings` · `maildesk://logs`
