# MailDesk macOS 版打包与使用指南（Tauri v2 + Rust + WKWebView）

**🇨🇳 简体中文 · [🇺🇸 English](MACOS.en.md)**

MailDesk macOS 版与 Windows 版共用同一套 **Rust 核心引擎 + React 19 桌面界面**：
- **超小体积**：相比旧版 PySide6 + QtWebEngine（约 280~320 MB），Tauri v2 直接调用 macOS 系统内置 `WKWebView` 与 `Security.framework`，整个 `.dmg` 安装镜像仅约 **6~9 MB**。
- **100% 功能一致**：全球 8 国界面语言免重启秒切、8 款日夜配对主题光圈波纹过渡、无损样式 HTML 邮件原位翻译、Gmail / Outlook 双栈 OAuth2 与自动续期、Outlook 专属养护与云端规则套件、极简插件市场（含 iCloud 隐藏邮件别名与 Cloudflare 域名临时邮箱套件）、本地 `HTTP REST API`、实时 `2FA TOTP` 动态码以及 `.mdbak` 跨平台全量加密迁移包（含插件与云端会话状态）均与 Windows 版完全对齐。
- **原生 macOS 体验**：
  - 左上角采用 macOS 原生红黄绿窗口控制钮（支持悬停全屏/分屏菜单与原生圆角阴影），快捷键自动切换为 `⌘ K` / `⌘ I` / `⌘ L`，默认中文字体优先使用苹果 **苹方 (`PingFang SC`) + `SF Pro`**。
  - 本地凭据主密钥受 **macOS 钥匙串 (`Keychain`)** 硬件级保护，`master.key.keychain` 仅保存非敏感标记。
  - 开机自动启动通过当前用户 `~/Library/LaunchAgents/com.maildesk.app.plist` 实现，无需 `sudo` 管理员权限。

---

## 如何获取编译好的 macOS `.dmg` / `.app` 安装包

由于 Apple 的 Cocoa / `WKWebView` / `Security.framework` SDK、`codesign` 签名工具与 `hdiutil` 镜像打包工具仅存在于真实 macOS 系统中（无法在 Windows 本地直接交叉链接出合法的 Mach-O `.app` 包），已为你配置好 **两种零配置一键出包方式**：

### 方式一：通过 GitHub Actions 云端一键打包（无需自己有 Mac 电脑，推荐）

项目已内置现成的云端流水线 [`.github/workflows/macos-release.yml`](../.github/workflows/macos-release.yml)，会自动在 GitHub 官方 `macos-15`（Apple Silicon）与 `macos-15-intel`（Intel）真实机器上并行构建并完成冷启动自检：

1. 将当前 `MailDesk-Tauri` 目录推送到你的 GitHub 仓库（例如新建分支或仓库）：
   ```powershell
   cd e:\email\MailDesk-Tauri
   git init
   git add .
   git commit -m "feat: MailDesk v1.2.0 Windows & macOS Tauri edition"
   git branch -M main
   git remote add origin https://github.com/17sho/<你的仓库名>.git
   git push -u origin main
   ```
2. 打开 GitHub 仓库页面 ➔ 点击顶部 **`Actions`** ➔ 左侧选择 **`macOS Build (Tauri v2)`** ➔ 点击右侧 **`Run workflow`**。
3. 约 4~6 分钟构建完成后，在页面底部 **`Artifacts`** 直接下载全部 3 套现成安装包：
   - **`MailDesk-macos-arm64`**：Apple Silicon 原生版（适用于 M1 / M2 / M3 / M4 全系 Mac，含 `.dmg` 与 `.zip`）
   - **`MailDesk-macos-x64`**：Intel Mac 原生版（含 `.dmg` 与 `.zip`）
   - **`MailDesk-macos-universal`**：双芯片二合一通用版（同一份 `.dmg` 同时原生支持 Apple Silicon 与 Intel Mac）

> 若推送 `v1.2.0` 等版本标签（`git tag v1.2.0 && git push origin v1.2.0`），流水线还会自动把 `.dmg`、`.zip` 和 `SHA256SUMS` 挂载到 GitHub Release。

---

### 方式二：在任意 Mac 电脑本机一键打包

如果你手头有 Mac，直接把 `MailDesk-Tauri` 文件夹拷过去，打开终端执行一行命令即可：

```bash
chmod +x build-macos.sh

# 构建当前 Mac 架构的 .dmg + .zip（输出到 release-artifacts/）
./build-macos.sh

# 或构建 Apple Silicon + Intel 双架构二合一通用版 .dmg + .zip
./build-macos.sh --arch universal
```

产物将自动输出到 `release-artifacts/` 目录：
- `MailDesk-v1.2.0-macos-<arch>.dmg`（带 `/Applications` 拖拽快捷方式的标准安装盘）
- `MailDesk-v1.2.0-macos-<arch>.zip`（便携压缩包）
- `SHA256SUMS-macos-<arch>.txt`（完整性校验摘要）

---

## Windows ⇄ macOS 跨设备无损迁移数据

1. 在 Windows 版 MailDesk 中按 `Ctrl+K`（或打开设置），选择 **「导出跨设备全量加密迁移包 (`.mdbak`)」**，设置一个迁移主密码。
2. 在 macOS 版 MailDesk 中按 `⌘ K`（或直接把 `.mdbak` 文件拖进窗口），输入同一主密码即可一键恢复全部邮箱账号、应用密码、`OAuth Refresh Token`、`2FA` 密钥、分组标签与代理节点，并自动使用 macOS 钥匙串重新加密落盘。

---

## macOS 首次打开提示（Gatekeeper）

在未配置商业 Apple Developer ID 公证证书时，首次在 macOS 打开未公证应用如提示「无法验证开发者」：
1. 将 `MailDesk.app` 拖入 **「应用程序 (`/Applications`)」**。
2. 在访达（Finder）中按住 `Control` 键（或右键）点击 `MailDesk` ➔ 选择 **「打开」** ➔ 在弹窗中再次确认 **「打开」**。
3. 若 macOS 15 Sequoia 拦截，前往 **「系统设置 ➔ 隐私与安全性」** 底部点击 **「仍要打开」**（或执行 `xattr -cr /Applications/MailDesk.app`）即可正常使用。
