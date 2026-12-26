/**
 * 跨平台运行时环境探测（用于在不改变核心视觉布局的前提下自适应 Windows / macOS / Linux 原生窗口控制区、快捷键与加密引擎文案）
 */
export const IS_MAC: boolean =
  typeof navigator !== "undefined" &&
  /Mac|iPod|iPhone|iPad/i.test(
    `${navigator.platform ?? ""} ${navigator.userAgent ?? ""}`,
  );

export const IS_LINUX: boolean =
  typeof navigator !== "undefined" &&
  !IS_MAC &&
  /Linux|X11/i.test(`${navigator.platform ?? ""} ${navigator.userAgent ?? ""}`);

/** 主修饰键符号：macOS 显示 ⌘，Windows / Linux 显示 Ctrl */
export const MOD_KEY: string = IS_MAC ? "⌘" : "Ctrl";

/** 组合快捷键格式化：如 modCombo("K") -> "⌘ K" 或 "Ctrl+K" */
export function modCombo(key: string, shift = false): string {
  if (IS_MAC) {
    return `${shift ? "⇧ " : ""}⌘ ${key}`;
  }
  return `Ctrl+${shift ? "Shift+" : ""}${key}`;
}

export const PLATFORM_OS_LABEL: string = IS_MAC
  ? "macOS"
  : IS_LINUX
    ? "Linux"
    : "Windows";

export const PLATFORM_CRYPTO_BADGE: string = IS_MAC
  ? "macOS 钥匙串本地加密 · 读写分离 WAL · WKWebView 沙箱隔离"
  : IS_LINUX
    ? "Linux 密钥环本地加密 · 读写分离 WAL · WebKitGTK 沙箱隔离"
    : "Windows DPAPI 本地加密 · 读写分离 WAL · WebView2 沙箱隔离";

export const PLATFORM_CREDENTIAL_PLACEHOLDER: string = IS_MAC
  ? "使用 macOS 钥匙串 + AES-256-GCM 本地加密保存"
  : IS_LINUX
    ? "使用 Linux 系统密钥环 + AES-256-GCM 本地加密保存"
    : "使用 Windows DPAPI + AES-256-GCM 本地加密保存";

export const PLATFORM_BACKUP_RESTORE_SUBTITLE: string = IS_MAC
  ? "输入主密码解密并用本机 macOS 钥匙串重新封装入库（兼容 Windows / Linux 备份包）"
  : IS_LINUX
    ? "输入主密码解密并用本机 Linux 密钥环重新封装入库（兼容 Windows / macOS 备份包）"
    : "输入主密码解密并用本机 DPAPI 重新封装入库（兼容 macOS / Linux 备份包）";
