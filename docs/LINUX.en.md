# MailDesk for Linux — Installation, Usage & Build Guide (Tauri v2 + Rust + WebKitGTK 4.1)

**[🇨🇳 简体中文](LINUX.md) · 🇺🇸 English**

MailDesk for Linux shares the exact same **native async Rust core + React 19 desktop workspace** as the Windows and macOS editions:
- **Ultra-Lightweight Footprint**: Built on Tauri v2 using the system's native `GTK 3` and `WebKitGTK 4.1` runtime instead of bundling a 150 MB+ Chromium copy — native `.deb` and `.rpm` packages weigh only **~4–7 MB**, alongside a self-contained single-file **`.AppImage`**.
- **100% Tri-Platform Feature Parity**: Includes all 50+ email presets & DoH `MX` corporate discovery, Microsoft/Google dual-stack OAuth2 with rolling Refresh Token persistence, the Outlook Maintenance & Cloud Rules Suite, `IMAP IDLE` sub-second push, localhost `127.0.0.1` REST API, 2-hop dynamic proxy pools, multi-sender Mail Merge, the sandboxed Plugin Marketplace (**iCloud Hide My Email** & **Cloudflare Domain Temp-Mail** suites), 100% layout-preserving HTML email translation, 8-language hot-switching, and `.mdbak` cross-platform encrypted migration.
- **Native Linux Desktop Integration**:
  - **OS Secret Service Keyring + Machine-Bound Fallback**: Stores the 32-byte master key in **GNOME Keyring / KDE Wallet** via `libsecret` (`secret-tool`), seamlessly falling back on minimal window managers (i3 / Sway / Hyprland) to a `/etc/machine-id`-bound `PBKDF2-HMAC-SHA256 + AES-256-GCM` vault with strict `0600` POSIX permissions.
  - **Wayland & NVIDIA Blank-Window Guard**: Automatically sets `WEBKIT_DISABLE_DMABUF_RENDERER=1` at process startup (unless explicitly overridden by the user), preventing WebKitGTK DMA-BUF blank/transparent windows on Ubuntu 24.04 / Fedora 40+ with Wayland and proprietary NVIDIA drivers.
  - **Crisp Multilingual & Monospace Font Stack**: Prioritizes `Noto Sans CJK SC`, `Source Han Sans SC`, `Ubuntu`, `Cantarell`, and `JetBrains Mono` / `Ubuntu Mono` / `DejaVu Sans Mono`.
  - **XDG Autostart & AppIndicator Tray**: User-level autostart via `~/.config/autostart/maildesk.desktop` (zero `sudo` required, resolving the outer `$APPIMAGE` path automatically) and system tray support via `libayatana-appindicator3`.

---

## 1. Choosing the Right Linux Package

Download the latest signed Linux packages from [**GitHub Releases**](https://github.com/17sho/MailDesk/releases/latest):

| Format | Asset Filename | Target Distributions | Highlights |
| :--- | :--- | :--- | :--- |
| **`.AppImage` Portable (Recommended)** | `MailDesk-v*-linux-x64.AppImage` | **Universal** (Ubuntu / Debian / Fedora / Arch / Manjaro / openSUSE / Mint) | **Zero install, zero `sudo`**: `chmod +x` and run anywhere; supports portable sibling `MailDesk Data` folders and **in-app `Ed25519`-verified atomic hot self-updates** |
| **`.deb` Package** | `MailDesk-v*-linux-x64.deb` | **Ubuntu 22.04+ / Debian 12+ / Linux Mint 21+ / Pop!_OS / Kali / Deepin** | Automatically pulls `libwebkit2gtk-4.1-0` runtime dependencies, installs desktop launcher icons, and registers `.eml` file associations |
| **`.rpm` Package** | `MailDesk-v*-linux-x64.rpm` | **Fedora 38+ / RHEL 9+ / Rocky / AlmaLinux / openSUSE Tumbleweed** | Native RPM package integration (~4–7 MB) with desktop entry and `.eml` MIME association |

---

## 2. Installation & Quick Start

### Option A: `.AppImage` Portable Edition (Universal · Supports In-App Atomic Hot Updates)

```bash
# 1. Make executable
chmod +x MailDesk-v*-linux-x64.AppImage

# 2. Launch MailDesk
./MailDesk-v*-linux-x64.AppImage
```

- **Portable Data Directory**:
  - MailDesk automatically detects the outer `$APPIMAGE` host path (rather than the ephemeral `/tmp/.mount_*` FUSE mount). When placed in a writable folder (e.g. `~/Apps/MailDesk/`), MailDesk stores your encrypted database and plugins in a sibling `MailDesk Data/` folder (or `~/.local/share/MailDesk/` if an XDG profile already exists).
- **`libfuse2` Note on Ubuntu 22.04 / 24.04+**:
  - Ubuntu 22.04+ ships FUSE 3 by default while AppImages use `libfuse.so.2`. If launching reports `dlopen(): error loading libfuse.so.2`, install `libfuse2`:
    ```bash
    # Ubuntu 22.04:
    sudo apt update && sudo apt install -y libfuse2

    # Ubuntu 24.04+:
    sudo apt update && sudo apt install -y libfuse2t64
    ```
  - Or run without FUSE at all: `./MailDesk-v*-linux-x64.AppImage --appimage-extract-and-run`.

---

### Option B: Ubuntu / Debian / Linux Mint (`.deb`)

```bash
sudo apt update
sudo apt install -y ./MailDesk-v*-linux-x64.deb

# Launch from your desktop launcher or terminal:
maildesk
```

---

### Option C: Fedora / RHEL / Rocky / openSUSE (`.rpm`)

```bash
# Fedora / RHEL / Rocky Linux:
sudo dnf install -y ./MailDesk-v*-linux-x64.rpm

# openSUSE:
sudo zypper install ./MailDesk-v*-linux-x64.rpm
```

---

### Option D: Arch Linux / Manjaro

We recommend running the **`.AppImage` Portable** edition (which supports 1-click in-app updates), or installing native runtime packages before building from source:

```bash
sudo pacman -S --needed webkit2gtk-4.1 gtk3 libayatana-appindicator librsvg libsecret noto-fonts-cjk
```

---

## 3. Desktop Environment Tips & Troubleshooting

### 1. Recommended Secret Service Keyring Integration
To store MailDesk's 32-byte master encryption key inside GNOME Keyring or KDE Wallet via `libsecret`, ensure `secret-tool` is installed:
```bash
# Ubuntu / Debian
sudo apt install -y libsecret-tools gnome-keyring

# Fedora
sudo dnf install -y libsecret
```
> Even when `secret-tool` is absent, MailDesk automatically protects your master key on disk using a `/etc/machine-id`-derived `PBKDF2 + AES-256-GCM` keyfile with `0600` owner-only permissions.

### 2. System Tray Icon on GNOME
Stock GNOME hides legacy tray icons unless an indicator extension is enabled. On Ubuntu Desktop, `Ubuntu AppIndicators` is active out of the box; on vanilla GNOME (Fedora Workstation / Arch), enable [`AppIndicator and KStatusNotifierItem Support`](https://extensions.gnome.org/extension/615/appindicator-support/).

### 3. Virtual Machines & Software Rendering
MailDesk enables `WEBKIT_DISABLE_DMABUF_RENDERER=1` out of the box for Wayland/NVIDIA stability. Inside VMs without 3D acceleration (VMware / VirtualBox / WSLg), you can force pure software compositing if needed:
```bash
WEBKIT_DISABLE_COMPOSITING_MODE=1 maildesk
```

---

## 4. Cross-Platform Encrypted Migration (`Windows ⇄ macOS ⇄ Linux`)

1. On your existing Windows or macOS machine, press `Ctrl+K` / `⌘ K` (or open **Settings ➔ Data & Security**), click **Export Full Encrypted Backup (`.mdbak`)**, and set a backup password.
2. On Linux, press `Ctrl+K` (or drag and drop the `.mdbak` archive into MailDesk) and enter your password to restore **all accounts, rotated `OAuth Refresh Tokens`, `2FA TOTP` secrets, groups, proxy pools, Webhook rules, schedules, installed plugins, and iCloud / Cloudflare alias sessions**, automatically re-encrypted under your Linux keyring.

---

## 5. Building from Source on Linux

Prerequisites: **Node.js 20+**, **Rust 1.80+ (`stable`)**, and GTK / WebKitGTK 4.1 development headers.

```bash
# 1. Install system build dependencies (Ubuntu 22.04 / 24.04)
sudo apt-get update
sudo apt-get install -y \
  build-essential curl wget file \
  libwebkit2gtk-4.1-dev \
  libayatana-appindicator3-dev \
  librsvg2-dev \
  libxdo-dev \
  libssl-dev \
  patchelf \
  rpm \
  libfuse2

# 2. Install frontend dependencies
npm install

# 3. Run unit tests & build .deb + .rpm + .AppImage
chmod +x ./build-linux.sh
./build-linux.sh --mode test
./build-linux.sh --mode release --bundles "deb,rpm,appimage"
```

Normalized installers and `SHA-256` checksums are written to `release-artifacts/`:
- `release-artifacts/MailDesk-v*-linux-x64.AppImage`
- `release-artifacts/MailDesk-v*-linux-x64.deb`
- `release-artifacts/MailDesk-v*-linux-x64.rpm`
- `release-artifacts/SHA256SUMS-linux-x64.txt`
