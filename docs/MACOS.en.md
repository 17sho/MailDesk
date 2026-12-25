# MailDesk macOS Build & Usage Guide (Tauri v2 + Rust + WKWebView)

**[🇨🇳 简体中文](MACOS.md) · 🇺🇸 English**

The macOS edition of **MailDesk** shares the exact same **Rust async protocol core + React 19 desktop UI** as the Windows edition:
- **Tiny Footprint**: Instead of bundling a ~300 MB Python/Chromium runtime, Tauri v2 uses macOS's built-in `WKWebView` and `Security.framework`, resulting in a **~5–9 MB** `.dmg` installer.
- **Full Feature Parity**: 8-language hot-switching UI, 8 paired day/night themes with ripple transitions, layout-preserving HTML email translation, Gmail / Microsoft dual-stack OAuth2 with silent token rotation, Outlook Maintenance & Cloud Rules Suite, Plugin Marketplace (including iCloud Hide My Email & Cloudflare Domain Temp-Mail suites), live `2FA TOTP` codes, local `HTTP REST API`, and `.mdbak` cross-platform encrypted migration archives (including plugins and cloud alias sessions).
- **Native macOS Integration**:
  - Native macOS traffic-light window controls with full-screen/split-view hover support, native `⌘ K` / `⌘ L` shortcuts, and crisp `SF Pro` + `PingFang SC` typography.
  - Local `AES-256-GCM` master key is stored securely inside **macOS Keychain** (`com.maildesk.credentials.master-key`).
  - Login auto-start is managed via user-level `~/Library/LaunchAgents/com.maildesk.app.plist` with zero `sudo` privileges required.

---

## Getting Prebuilt macOS `.dmg` / `.app` Packages

### Option 1: Download from GitHub Releases or Build via GitHub Actions (No Mac Required)

1. Download prebuilt macOS artifacts directly from [**GitHub Releases**](https://github.com/17sho/MailDesk/releases):
   - **`MailDesk-v*-macos-arm64.dmg`**: Native Apple Silicon build (**M1 / M2 / M3 / M4**)
   - **`MailDesk-v*-macos-x64.dmg`**: Native Intel Mac build
   - **`MailDesk-v*-macos-universal.dmg`**: Universal binary supporting both Apple Silicon and Intel Macs
2. Or trigger the cloud workflow [`.github/workflows/macos-release.yml`](../.github/workflows/macos-release.yml) from your fork's **Actions ➔ `macOS Build (Tauri v2)` ➔ `Run workflow`** to build and smoke-test all three architectures on GitHub-hosted `macos-15` runners.

---

### Option 2: Build Locally on Any Mac

Open Terminal in the repository root and run:

```bash
chmod +x build-macos.sh

# Build .dmg + .zip for your current Mac architecture (output in release-artifacts/)
./build-macos.sh

# Or build a Universal (Apple Silicon + Intel) .dmg + .zip
./build-macos.sh --arch universal
```

Build outputs in `release-artifacts/`:
- `MailDesk-v*-macos-<arch>.dmg` (standard drag-to-`/Applications` disk image)
- `MailDesk-v*-macos-<arch>.zip` (portable app bundle archive)
- `SHA256SUMS-macos-<arch>.txt` (`SHA-256` checksums)

---

## Seamless Windows ⇄ macOS Encrypted Data Migration (`.mdbak`)

1. On Windows (or your old Mac), open **Export** in the left sidebar (or press `Ctrl+K` / `⌘ K`), choose **Export Cross-Device Encrypted Backup (`.mdbak`)**, and set a transfer passphrase.
2. On your target Mac, press `⌘ K` (or drag and drop the `.mdbak` file directly into the MailDesk window) and enter the same passphrase to restore all email accounts, app passwords, `OAuth Refresh Tokens`, `2FA` secrets, groups, tags, and proxy nodes — automatically re-encrypted under your macOS Keychain.

---

## First Launch on macOS (Gatekeeper Notice)

Because community builds are ad-hoc signed without a commercial Apple Developer ID notarization certificate, macOS Gatekeeper may display an *"unidentified developer"* prompt on first launch:
1. Drag `MailDesk.app` into **`/Applications`**.
2. In Finder, **Control-click (or right-click)** `MailDesk.app` ➔ select **Open** ➔ confirm **Open**.
3. On **macOS 15 Sequoia+**, open **System Settings ➔ Privacy & Security**, scroll down, and click **Open Anyway** (or run `xattr -cr /Applications/MailDesk.app` in Terminal).
