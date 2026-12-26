# MailDesk Linux 版安装、使用与打包指南（Tauri v2 + Rust + WebKitGTK 4.1）

**🇨🇳 简体中文 · [🇺🇸 English](LINUX.en.md)**

MailDesk Linux 桌面版与 Windows、macOS 版共用同一套 **原生 Rust 异步核心引擎 + React 19 桌面工作台**：
- **超轻量体积与原生依赖复用**：基于 Tauri v2 直接调用 Linux 系统级 `GTK 3` 与 `WebKitGTK 4.1`（告别 Electron 动辄 150 MB+ 的冗余浏览器内核），`.deb` / `.rpm` 原生安装包仅约 **4~7 MB**，同时提供内置全套运行时依赖的免安装单文件 **`.AppImage` 便携版**。
- **100% 三端全功能对齐**：完整支持 50+ 全球邮箱与企业域 `MX` 智能识别、微软/谷歌双栈 OAuth2 与滚动 Token 自动续期、Outlook 专属隔离养护与云端规则套件、`IMAP IDLE` 秒级推送、本地 `127.0.0.1` 自动化 REST API、二级链式动态代理池、多发件号轮换群发、极简磁贴插件市场（含 **iCloud 隐藏邮件别名** 与 **Cloudflare 域名临时邮箱** 套件）、100% 无损排版 HTML 邮件原位翻译、全球 8 国界面语言秒切及 `.mdbak` 跨平台全量加密互迁。
- **深度原生 Linux 桌面适配**：
  - **系统密钥环 + 本机硬件指纹双保险加密**：优先通过 `libsecret` (`secret-tool`) 将 32 字节主密钥存入 **GNOME Keyring / KDE Wallet**（Freedesktop Secret Service）；在无密钥环守护进程的极简窗口管理器（i3 / Sway / Hyprland）环境下，自动无缝回退至绑定 `/etc/machine-id` 硬件指纹的 `PBKDF2-HMAC-SHA256 + AES-256-GCM` 专属 `0600` 权限金库。
  - **Wayland / NVIDIA 驱动零白屏保护**：启动前自动为 `WebKitGTK` 预设 `WEBKIT_DISABLE_DMABUF_RENDERER=1`（同时尊重用户显式环境变量覆盖），彻底解决 Ubuntu 24.04 / Fedora 40+ 在 Wayland 与 NVIDIA 闭源驱动下的 DMA-BUF 空白窗口问题。
  - **优雅中文与等宽字体栈**：默认优先匹配思源黑体 / Google Noto（`Noto Sans CJK SC`、`Source Han Sans SC`、`WenQuanYi Micro Hei`）与 `JetBrains Mono` / `Ubuntu Mono` / `DejaVu Sans Mono`，在各类发行版下均保持清晰锐利的字重层次。
  - **XDG 标准开机自启与 AppIndicator 系统托盘**：开机自动启动通过 `~/.config/autostart/maildesk.desktop` 实现（零 `sudo` 权限，`.AppImage` 下自动绑定真实外部路径），系统托盘原生接入 `libayatana-appindicator3`。

---

## 一、三种官方 Linux 发行包怎么选？

前往 [**GitHub Releases 最新版页面**](https://github.com/17sho/MailDesk/releases/latest) 下载对应格式：

| 发行格式 | 文件名 | 适用发行版 | 核心特点 |
| :--- | :--- | :--- | :--- |
| **`.AppImage` 绿色便携版（推荐）** | `MailDesk-v*-linux-x64.AppImage` | **全发行版通用**（Ubuntu / Debian / Fedora / Arch / Manjaro / openSUSE / Deepin / UOS） | **免安装、零 `sudo` 权限**：赋予可执行权限直接运行；支持在同级创建 `MailDesk Data` 便携目录，且**支持应用内一键 `Ed25519` 校验免卸载原位热更新** |
| **`.deb` 原生安装包** | `MailDesk-v*-linux-x64.deb` | **Ubuntu 22.04+ / Debian 12+ / Linux Mint 21+ / Pop!_OS / Kali / Deepin / 统信 UOS** | 自动解析系统 `libwebkit2gtk-4.1-0` 依赖，自动注册桌面应用菜单图标与 `.eml` 文件双击打开关联 |
| **`.rpm` 原生安装包** | `MailDesk-v*-linux-x64.rpm` | **Fedora 38+ / RHEL 9+ / Rocky / AlmaLinux / openSUSE Tumbleweed** | 标准 RPM 包管理集成，安装包仅数 MB，自动注册应用启动器与 `.eml` 关联 |

---

## 二、安装与运行指南

### 1. `.AppImage` 免安装绿色便携版（全发行版通用 · 支持应用内一键热更新）

```bash
# 1. 赋予可执行权限
chmod +x MailDesk-v*-linux-x64.AppImage

# 2. 直接启动
./MailDesk-v*-linux-x64.AppImage
```

- **绿色便携数据模式（Portable Mode）**：
  - 若 `.AppImage` 所在目录（例如 `~/Apps/MailDesk/`）可写，MailDesk 会自动识别 `$APPIMAGE` 真实宿主机路径（而非 `/tmp/.mount_*` 临时挂载点），优先使用同级目录下的 `MailDesk Data/` 文件夹保存所有加密数据库与插件（也可放到移动硬盘随身携带）；若未创建便携目录且检测到已有 XDG 数据，则使用 `~/.local/share/MailDesk/`。
- **Ubuntu 22.04 / 24.04 缺少 `libfuse2` 提示处理**：
  - Ubuntu 22.04+ 默认仅预装 FUSE 3，而 AppImage 运行需要 `libfuse2`。若双击无反应或终端提示 `dlopen(): error loading libfuse.so.2`，执行一行命令安装即可：
    ```bash
    # Ubuntu 22.04：
    sudo apt update && sudo apt install -y libfuse2

    # Ubuntu 24.04+（包名为 libfuse2t64）：
    sudo apt update && sudo apt install -y libfuse2t64
    ```
  - 或者无需安装 FUSE，直接附加 `--appimage-extract-and-run` 参数运行：`./MailDesk-v*-linux-x64.AppImage --appimage-extract-and-run`。

---

### 2. Ubuntu / Debian / Linux Mint / Deepin (`.deb`)

```bash
# 使用 apt 安装（会自动补齐所需的系统 WebKitGTK 4.1 与托盘运行库）
sudo apt update
sudo apt install -y ./MailDesk-v*-linux-x64.deb

# 启动应用（或直接从系统应用菜单点击 MailDesk 图标）
maildesk
```

---

### 3. Fedora / RHEL / Rocky / openSUSE (`.rpm`)

```bash
# Fedora / RHEL / Rocky Linux：
sudo dnf install -y ./MailDesk-v*-linux-x64.rpm

# openSUSE：
sudo zypper install ./MailDesk-v*-linux-x64.rpm
```

---

### 4. Arch Linux / Manjaro 用户建议

Arch / Manjaro 用户推荐直接使用 **`.AppImage` 便携版**（支持应用内自动热更新），或安装系统基础库后在本地一键从源码编译原生包：

```bash
sudo pacman -S --needed webkit2gtk-4.1 gtk3 libayatana-appindicator librsvg libsecret noto-fonts-cjk
```

---

## 三、常见问题与桌面环境贴士

### 1. 系统密钥环（Keyring）加解密推荐依赖
若希望将 MailDesk 的 32 字节主密钥托管至系统级 GNOME Keyring 或 KDE Wallet，建议确保系统已安装 `libsecret-tools`（提供 `secret-tool`）：
```bash
# Ubuntu / Debian
sudo apt install -y libsecret-tools gnome-keyring

# Fedora
sudo dnf install -y libsecret
```
> 即使未安装 `secret-tool`，MailDesk 也会自动启用绑定当前机器 `machine-id` 的 `AES-256-GCM` 本地 `0600` 强加密保护，所有凭据始终密文落盘。

### 2. GNOME 桌面系统托盘图标显示
GNOME 42+ 默认隐藏了传统右上角系统托盘栏。如在 Ubuntu 中未看到托盘图标，确认已启用系统自带的 **`Ubuntu AppIndicators`** 扩展（原生 GNOME 可安装 [`AppIndicator and KStatusNotifierItem Support`](https://extensions.gnome.org/extension/615/appindicator-support/) 扩展）。

### 3. Wayland / HiDPI 缩放与渲染调优
- MailDesk 已默认内置 `WEBKIT_DISABLE_DMABUF_RENDERER=1` 防白屏保护。
- 若在虚拟机（VMware / VirtualBox / WSLg）无 3D 硬件加速环境下遇到渲染闪烁，可使用纯软件合成启动：
  ```bash
  WEBKIT_DISABLE_COMPOSITING_MODE=1 maildesk
  ```

---

## 四、Windows ⇄ macOS ⇄ Linux 三端加密无损互迁 (`.mdbak`)

1. 在原电脑（Windows 或 macOS）的 MailDesk 中按 `Ctrl+K` / `⌘ K`（或进入 **系统设置 ➔ 数据与安全**），点击 **「导出跨设备全量加密迁移包 (`.mdbak`)」** 并设置迁移密码。
2. 在 Linux 版 MailDesk 中按 `Ctrl+K` 选择导入（或直接把 `.mdbak` 拖入窗口），输入迁移密码，即可在数秒内完整恢复**全部邮箱账号、滚动刷新后的最新 `OAuth Refresh Token`、`2FA TOTP` 密钥、分组标签、动态代理池、Webhook 规则、定时计划、已装插件及 iCloud / Cloudflare 云端别名会话**，并自动使用当前 Linux 密钥环重新加密保护！

---

## 五、在 Linux 本地从源码一键编译打包

环境要求：**Node.js 20+**、**Rust 1.80+ (`stable`)** 及系统 GTK / WebKitGTK 4.1 开发头文件。

```bash
# 1. 安装编译依赖（以 Ubuntu 22.04 / 24.04 为例）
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

# 2. 安装前端依赖
npm install

# 3. 运行 Rust 单元测试并一键构建 .deb + .rpm + .AppImage
chmod +x ./build-linux.sh
./build-linux.sh --mode test
./build-linux.sh --mode release --bundles "deb,rpm,appimage"
```

构建完成后，标准化命名产物与 `SHA-256` 校验清单将自动输出至 `release-artifacts/` 目录：
- `release-artifacts/MailDesk-v*-linux-x64.AppImage`
- `release-artifacts/MailDesk-v*-linux-x64.deb`
- `release-artifacts/MailDesk-v*-linux-x64.rpm`
- `release-artifacts/SHA256SUMS-linux-x64.txt`
