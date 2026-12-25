# MailDesk Local HTTP REST API Developer Guide

**[🇨🇳 简体中文](LOCAL_API.md) · 🇺🇸 English · [🏠 Back to Main README](../README.en.md)**

MailDesk ships with a built-in, zero-dependency local `HTTP REST API` engineered specifically for **Python, Playwright, Puppeteer, and anti-detect browser automation scripts**.

Instead of re-implementing `Microsoft Graph` / `IMAP XOAUTH2` rolling token refresh, 2-hop SOCKS5 proxy chains, or MIME HTML sanitizers in every script, a single localhost `GET` call refreshes the target mailbox and extracts **the latest OTP verification code, activation link, custom delimiter slice, or live `2FA TOTP` code**.

---

## 1. Security Boundaries

1. **Strict Loopback Binding**: Listens exclusively on `127.0.0.1:{port}` (default `17880`), physically unreachable from LAN or WAN interfaces.
2. **Constant-Time High-Entropy Token Auth**: Every request requires a 32-character `mdk_` bearer token verified in constant time to prevent timing side-channel leaks.
3. **Strict Loopback `CORS`**: Rejects cross-site browser `Origin` probes from external websites while seamlessly allowing headless `Python / Node.js / Go / curl` clients.
4. **Privacy PIN Lock Integration**: While MailDesk's PIN lock screen is active, `/api/v1/health` reports `{"ok": true, "locked": true}` and all data endpoints strictly return **`HTTP 423 Locked`**.

---

## 2. Enabling & Authentication

1. Open **Settings ➔ Automation & API ➔ Local HTTP REST API** inside MailDesk and toggle the service on.
2. Right-click any account (or Catch-All sub-address) in the **Mail** workspace and click **"Copy Dedicated OTP API URL"** for a ready-to-use authenticated URL.

Pass your API token using any of the three supported methods:
- **`Authorization` Header (Recommended)**: `Authorization: Bearer mdk_xxxxxxxxxxxxxxxxxxxxxxxxxxxx`
- **`X-MailDesk-Token` Header**: `X-MailDesk-Token: mdk_xxxxxxxxxxxxxxxxxxxxxxxxxxxx`
- **Query Parameter**: `?token=mdk_xxxxxxxxxxxxxxxxxxxxxxxxxxxx`

---

## 3. Endpoint Overview

| Method | Endpoint | Description |
| :---: | :--- | :--- |
| `GET` | `/api/v1/health` | Health and PIN lock status check (`{"ok": true, "locked": false}`) |
| `GET` | `/api/v1/ping` | Service version plus total managed account and archived message counts |
| `GET` | `/api/v1/code` | **Primary OTP & Link Endpoint**: Optionally live-refreshes (`refresh=1`) and extracts OTPs, activation links, or delimiter slices |
| `GET` | `/api/v1/totp` | **Live 2FA Endpoint**: Generates the current 6-digit `TOTP` code and `remainingSeconds` for an account |
| `GET` | `/api/v1/messages` | Lists latest message summaries for an account or Catch-All sub-address |
| `GET` | `/api/v1/accounts` | Lists all managed accounts and connection health statuses (secrets redacted) |
| `POST` | `/api/v1/fetch` | Triggers an immediate single-account sync through its bound proxy & OAuth2 channel |
| `POST` | `/api/v1/accounts/import` | Bulk-imports accounts (supports 4-part OAuth, 2FA secrets, and inline `----ip:port:user:pass` dedicated proxies) |

---

## 4. Detailed Endpoint Reference

### 1. `GET /api/v1/code` — Live Sync & OTP / Activation Link Extraction

Works seamlessly across **standard accounts (Outlook / Gmail / Yahoo / iCloud / IMAP / POP3)**, **Catch-All corporate domains**, **iCloud Hide My Email aliases**, and **Cloudflare Temp Email addresses**.

#### Query Parameters

| Parameter | Required | Example | Description |
| :--- | :---: | :--- | :--- |
| `email` | Optional | `user@outlook.com` | Exact managed mailbox address (indexed single-row SQLite lookup, `< 1ms` across thousands of accounts) |
| `to` | Optional | `sub01@my-domain.com` | Filter by recipient sub-address (ideal for **Catch-All domains** or **forwarded aliases**) |
| `refresh` | Optional | `1` / `true` | Set to `1` to fetch fresh messages from the remote mail server before extracting |
| `sender` | Optional | `openai.com` | Match only emails whose sender address or display name contains this substring |
| `subject` | Optional | `Verification` | Match only emails whose subject contains this substring |
| `before` | Optional | `code is:` | Zero-regex slicing: left delimiter text (`\|\|` supported for multiple candidates) |
| `after` | Optional | `. Please` | Zero-regex slicing: right delimiter text |
| `format` | Optional | `json` / `text` | Defaults to `json`; `text` returns the raw OTP/link as `text/plain` (empty string if not found) |

#### Example JSON Response (`200 OK`)

```json
{
  "ok": true,
  "found": true,
  "email": "studio.ops@outlook.com",
  "catchAllRecipient": "",
  "code": "839204",
  "matches": ["839204"],
  "actionLink": "https://auth.example.com/verify?token=eyJ...",
  "actionLinks": ["https://auth.example.com/verify?token=eyJ..."],
  "subject": "Your verification code is 839204",
  "sender": "noreply@example.com",
  "folder": "INBOX",
  "receivedAt": "2026-12-26T05:12:08Z",
  "messageId": 1042
}
```

---

### 2. `GET /api/v1/totp` — Live 2FA TOTP Code

- **Request**: `GET /api/v1/totp?email=studio.ops@outlook.com`
- **Response**:
  ```json
  {
    "ok": true,
    "email": "studio.ops@outlook.com",
    "code": "492817",
    "remainingSeconds": 21
  }
  ```

---

### 3. `POST /api/v1/accounts/import` — Bulk Account & Inline Proxy Import

Accepts either raw multi-line credential text or JSON `{"text": "...", "groupName": "Batch-A"}` (supports both `Content-Length` and `Transfer-Encoding: chunked`):

```json
{
  "groupName": "Production-Pool",
  "text": "acc01@outlook.com----Pass123----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C523_BL2...----198.51.100.12:1080:pxuser:pxpass"
}
```

---

## 5. Ready-to-Use Code Examples

### 1. `curl` One-Liner (Plaintext OTP)

```bash
curl -s "http://127.0.0.1:17880/api/v1/code?email=studio.ops@outlook.com&refresh=1&format=text" \
  -H "Authorization: Bearer mdk_your_token_here"
```

### 2. Python Polling Helper

```python
import time
import requests

API_BASE = "http://127.0.0.1:17880"
API_TOKEN = "mdk_your_token_here"


def wait_for_otp(email: str, sender: str = "", timeout_sec: int = 60) -> str:
    headers = {"Authorization": f"Bearer {API_TOKEN}"}
    deadline = time.time() + timeout_sec

    while time.time() < deadline:
        resp = requests.get(
            f"{API_BASE}/api/v1/code",
            headers=headers,
            params={"email": email, "sender": sender, "refresh": "1"},
            timeout=20,
        )
        resp.raise_for_status()
        data = resp.json()
        if data.get("found") and data.get("code"):
            return data["code"]
        time.sleep(3)

    raise TimeoutError(f"Timed out waiting for OTP on {email}")
```

### 3. Node.js / Playwright Helper

```ts
export async function pollMailDeskCode(email: string, sender = ""): Promise<string> {
  const url = new URL("http://127.0.0.1:17880/api/v1/code");
  url.searchParams.set("email", email);
  url.searchParams.set("refresh", "1");
  if (sender) url.searchParams.set("sender", sender);

  for (let i = 0; i < 15; i++) {
    const res = await fetch(url, {
      headers: { Authorization: "Bearer mdk_your_token_here" },
    });
    const data = await res.json();
    if (data.ok && data.found && (data.code || data.actionLink)) {
      return data.code || data.actionLink;
    }
    await new Promise((r) => setTimeout(r, 3000));
  }
  throw new Error(`Timed out waiting for verification email on ${email}`);
}
```
