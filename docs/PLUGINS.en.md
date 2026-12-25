# MailDesk Plugin System & Developer Guide

**[🇨🇳 简体中文](PLUGINS.md) · 🇺🇸 English · [🏠 Back to Main README](../README.en.md)**

MailDesk follows a **"Lean Core + On-Demand Sandboxed Plugins"** architecture: zero visual clutter or background overhead when uninstalled, with 1-click access to platform-specific OTP extractors, automated ledgers, cloud alias suites, and custom `.zip` / `.js` extensions inside the **Plugins** workspace.

---

## 1. Curated Official Plugin Matrix

| Plugin ID | Name | Category | Highlights |
| :--- | :--- | :---: | :--- |
| `official.icloud-hme-suite` | **iCloud Hide My Email Suite** | Official Workspace Suite | Multi-account Global (`icloud.com`) & China Mainland (`icloud.com.cn`) isolated WebView sign-in/renewal, batch & timed alias generation, 1-click `forwardToEmail` target switching, and passwordless `CoreMail` sync |
| `official.cloudflare-temp-mail` | **Cloudflare Domain Temp-Mail Suite** | Official Workspace Suite | Native integration with self-hosted [`cloudflare_temp_email`](https://github.com/dreamhunter2333/cloudflare_temp_email) Workers: supports `x-custom-auth` / `x-admin-auth`, batch custom-domain address creation, `JWT` import, and direct MIME OTP syncing |
| `official.ai-platform-otp` | **AI & Developer Platform OTP Pack** | OTP Extractor | High-precision OTP & Magic Link rules tailored for OpenAI, Anthropic, Cursor, GitHub, HuggingFace, and developer clouds |
| `official.global-commerce-otp` | **Cloud & E-Commerce OTP Pack** | OTP Extractor | Tailored verification code, security token, and order ID rules for AWS, Cloudflare, Stripe, Steam, and global marketplaces |
| `official.telegram-otp-pusher` | **Telegram Live OTP Forwarder** | Automation | Pushes newly extracted verification codes in real time to your Telegram Bot or private channel |
| `official.csv-code-ledger` | **Local CSV OTP Auto-Ledger** | Automation | Appends receiving account, sender, OTP code, activation link, and timestamp to local `exports/*.csv` ledgers |
| `official.phishing-header-inspector` | **Header & Phishing Security Inspector** | Reader Action | Audits sender/reply-to domain alignment, suspicious shortlinks, and spoofing cues with localized reports across all 8 UI languages |
| `official.domain-health-report` | **Mailbox Domain & Health Auditor** | Batch Action | Generates a structured Markdown breakdown of your entire account pool by domain, auth mode, and live connection status |

> [!TIP]
> **Zero-Clutter Progressive Disclosure**: Both **iCloud Hide My Email** and **Cloudflare Temp-Mail** workspace entry pills appear in the **Mail** toolbar and `Ctrl+K` Command Palette **only while installed and enabled**. Disabling either plugin immediately hides its UI entry and virtual accounts while **100% preserving locally synced historical emails** for future re-activation.

---

## 2. Isolated Web Worker Sandbox Architecture

All third-party JavaScript plugins run inside an isolated **`Web Worker` sandbox**:
1. **Zero Host DOM / Native IPC Access**: Workers cannot access `window`, `document`, `localStorage`, `window.__TAURI_INTERNALS__`, or DPAPI/Keychain secrets.
2. **Network Blocked by Default**: `fetch`, `XMLHttpRequest`, and `WebSocket` are disabled inside the Worker unless `"network:webhook"` is explicitly declared in `manifest.json` (transparently shown in the Plugin Detail modal).
3. **Least-Privilege Context & Watchdog**: Only permission-scoped mail fields or redacted account metadata (never passwords, Refresh Tokens, or 2FA secrets) are passed to `ctx`, guarded by a **4.5-second execution watchdog (`worker.terminate()`)**.

---

## 3. Build a Custom Plugin in 5 Minutes

Click **Plugins ➔ Top-Right `⋯` ➔ Export Starter Template (`.zip`)** inside MailDesk, or drag any `.zip` / folder / `.js` file directly into the window.

### 1. `manifest.json` Schema

```json
{
  "id": "custom.gift-code-extractor",
  "name": "Custom Gift & Voucher Extractor",
  "version": "1.0.0",
  "author": "YourName",
  "description": "Extracts voucher codes automatically during mail sync and summarizes them in the reader.",
  "category": "reader",
  "icon": "sparkles",
  "accentColor": "#6366f1",
  "tags": ["voucher", "extractor"],
  "permissions": ["mail:read_current"],
  "settingsSchema": [
    {
      "key": "prefixFilter",
      "label": "Code Prefix",
      "type": "text",
      "defaultValue": "VIP-",
      "placeholder": "e.g. VIP- or GIFT-"
    }
  ],
  "extractorRules": [
    {
      "name": "VIP Voucher",
      "senderContains": "",
      "subjectContains": "",
      "regex": "\\b(VIP-[A-Z0-9]{4}-[A-Z0-9]{4})\\b",
      "captureGroup": 1
    }
  ],
  "entry": "main.js"
}
```

### 2. `main.js` Entry Script (ES Module & CommonJS Compatible)

```js
export async function run(ctx) {
  const { message, settings, locale } = ctx;
  const prefix = String(settings?.prefixFilter || "VIP-").trim();
  const body = `${message?.subject || ""}\n${message?.plainText || ""}`;

  const re = new RegExp(`\\b(${prefix}[A-Z0-9-]{6,24})\\b`, "gi");
  const hits = [...new Set(Array.from(body.matchAll(re), (m) => m[1]))];

  return {
    title: locale === "zh-CN" ? "卡密提取结果" : "Extracted Voucher Codes",
    badge: `${hits.length}`,
    summary:
      hits.length > 0
        ? `Detected ${hits.length} matching voucher code(s)`
        : "No matching voucher codes found in this email",
    items: hits.map((code, i) => ({
      label: `#${i + 1}`,
      value: code,
      badge: "CODE",
    })),
    copyText: hits.join("\n"),
  };
}
```

---

## 4. Hosting a Custom Remote Plugin Registry (`JSON`)

Host a static JSON registry on GitHub Raw, Gist, or Cloudflare Pages and subscribe to its URL via **Plugins ➔ `⋯` ➔ Manage Remote Registries**:

```json
{
  "name": "Team Internal OTP Registry",
  "plugins": [
    {
      "id": "team.internal-sso-otp",
      "name": "Internal SSO OTP Extractor",
      "version": "1.0.2",
      "author": "Ops Team",
      "description": "Extracts 6-digit internal gateway verification codes",
      "category": "extractor",
      "permissions": ["mail:extract_code"],
      "extractorRules": [
        {
          "name": "SSO OTP",
          "senderContains": "sso.corp.internal",
          "regex": "Passcode[:\\s]*([0-9]{6})",
          "captureGroup": 1
        }
      ]
    }
  ]
}
```
