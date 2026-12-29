import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { listen } from "@tauri-apps/api/event";
import { AnimatePresence, motion } from "framer-motion";
import {
  AppWindow,
  Check,
  Copy,
  Globe,
  KeyRound,
  Loader2,
  Lock,
  Play,
  Power,
  Settings,
  Square,
  Zap,
} from "lucide-react";
import { api } from "../api";
import {
  I18nProvider,
  resolveAppLocale,
  setCurrentLocale,
  tr,
  useLocaleSnapshot,
} from "../i18n/core";
import {
  getThemeById,
  readBootLanguageFromLocalStorage,
  readBootThemeIdFromLocalStorage,
} from "../themes";
import {
  APP_VERSION,
  computeFontMetrics,
  type ThemeId,
  type TrayMenuAction,
  type TrayMenuStatePayload,
} from "../types";
import { BrandLogoMark } from "./BrandLogo";
import { UiSwitch } from "./UiPrimitives";

const DEFAULT_FONT_STACK =
  '"Microsoft YaHei UI", "Segoe UI Variable Text", "Segoe UI", -apple-system, BlinkMacSystemFont, "PingFang SC", "Hiragino Sans GB", system-ui, sans-serif';

function readLocalTrayPreferences(): Pick<
  TrayMenuStatePayload,
  "themeId" | "language" | "fontSize" | "fontWeight" | "fontFamily"
> {
  const themeId = readBootThemeIdFromLocalStorage();
  const language = readBootLanguageFromLocalStorage();
  let fontSize = 10;
  let fontWeight = 500;
  let fontFamily = "";
  try {
    const rawSize = Number(localStorage.getItem("md.fontSize"));
    if (Number.isFinite(rawSize) && rawSize >= 9 && rawSize <= 18) {
      fontSize = Math.round(rawSize);
    }
    const rawWeight = Number(localStorage.getItem("md.fontWeight"));
    if (Number.isFinite(rawWeight) && rawWeight >= 300 && rawWeight <= 800) {
      fontWeight = Math.round(rawWeight);
    }
    fontFamily = localStorage.getItem("md.fontFamily") || "";
  } catch {
    // ignore localStorage access errors
  }
  return { themeId, language, fontSize, fontWeight, fontFamily };
}

/**
 * 托盘窗口专用的纯 DOM 外观同步：仅更新当前窗口根节点的 data-theme / CSS 变量，
 * 绝不调用 localStorage.setItem("md.themeId", ...)，防止覆盖污染主窗口“跟随系统”计算出的实时主题。
 */
function applyTrayDomPreferencesOnly(
  prefs: Pick<
    TrayMenuStatePayload,
    "themeId" | "fontSize" | "fontWeight" | "fontFamily"
  >,
): void {
  const theme = getThemeById(prefs.themeId);
  const metrics = computeFontMetrics(prefs.fontSize);
  const root = document.documentElement;
  root.setAttribute("data-theme", theme.id);
  root.classList.toggle("dark", theme.isDark);
  root.style.colorScheme = theme.isDark ? "dark" : "light";
  root.style.backgroundColor = theme.canvasSwatch;
  root.style.setProperty("--md-base-size", `${metrics.basePx}px`);
  root.style.setProperty("--md-scale", metrics.scale.toFixed(4));
  root.style.setProperty("--md-font-weight", String(prefs.fontWeight || 500));
  root.style.setProperty(
    "--md-font-family",
    prefs.fontFamily || DEFAULT_FONT_STACK,
  );
}

/**
 * 将后端下发的托盘状态（来自 SQLite 真实已保存的 UiPreferences）与本地缓存合并：
 * 优先信任后端 payload 中非空的权威已保存字段，避免主窗口尚未保存的临时预览草稿覆盖托盘外观；
 * 仅在后端字段为空时的首帧冷启动回退至 readLocalTrayPreferences() 兜底。
 */
function mergeBackendTrayState(
  snap: TrayMenuStatePayload,
): TrayMenuStatePayload {
  try {
    const localPrefs = readLocalTrayPreferences();
    const hasBackendTheme =
      typeof snap.themeId === "string" && snap.themeId.trim().length > 0;
    const hasBackendLang =
      typeof snap.language === "string" && snap.language.trim().length > 0;
    const hasBackendFontSize =
      Number.isFinite(snap.fontSize) && snap.fontSize > 0;
    const hasBackendFontWeight =
      Number.isFinite(snap.fontWeight) && snap.fontWeight > 0;
    const hasBackendFontFamily =
      (typeof snap.fontFamily === "string" &&
        snap.fontFamily.trim().length > 0) ||
      (typeof snap.fontFamily === "string" &&
        (hasBackendTheme || hasBackendFontSize));

    return {
      ...snap,
      themeId: hasBackendTheme
        ? getThemeById(snap.themeId).id
        : localPrefs.themeId || "snow",
      language: hasBackendLang
        ? snap.language.trim()
        : localPrefs.language || "system",
      fontSize: hasBackendFontSize
        ? computeFontMetrics(snap.fontSize).pt
        : localPrefs.fontSize || 10,
      fontWeight: hasBackendFontWeight
        ? Math.round(snap.fontWeight)
        : localPrefs.fontWeight || 500,
      fontFamily: hasBackendFontFamily
        ? snap.fontFamily
        : localPrefs.fontFamily || "",
    };
  } catch {
    return snap;
  }
}

function createInitialTrayState(): TrayMenuStatePayload {
  const boot = readLocalTrayPreferences();
  return {
    version: APP_VERSION,
    openSeq: 0,
    themeId: boot.themeId,
    language: boot.language,
    fontSize: boot.fontSize,
    fontWeight: boot.fontWeight,
    fontFamily: boot.fontFamily,
    appLocked: false,
    hasLockPin: false,
    fetchRunning: false,
    totalAccounts: 0,
    healthyAccounts: 0,
    abnormalAccounts: 0,
    unreadMessages: 0,
    idleActiveCount: 0,
    proxyEnabled: false,
    enabledProxies: 0,
    latestCode: "",
    latestCodeEmail: "",
    latestCodeSubject: "",
  };
}

const TrayMenuInner: React.FC<{
  state: TrayMenuStatePayload;
  copiedFlash: boolean;
  busyAction: TrayMenuAction | null;
  errorHint: string;
  onAction: (action: TrayMenuAction) => void;
}> = ({ state, copiedFlash, busyAction, errorHint, onAction }) => {
  useLocaleSnapshot();
  const contentRef = useRef<HTMLDivElement | null>(null);
  const lastReportedHeightRef = useRef<number>(0);

  const reportHeight = useCallback(() => {
    const el = contentRef.current;
    if (!el) return;
    // 基于内部自然高度包裹层测算（不受外框 max-h-screen 锁死限制），并加上外层上下 2px 边框
    const rawH =
      Math.max(
        el.offsetHeight || 0,
        el.scrollHeight || 0,
        el.getBoundingClientRect().height || 0,
      ) + 2;
    const h = Math.ceil(rawH);
    if (h >= 180 && Math.abs(h - lastReportedHeightRef.current) >= 2) {
      lastReportedHeightRef.current = h;
      api.syncTrayMenuHeight(h).catch(() => {});
    }
  }, []);

  useLayoutEffect(() => {
    reportHeight();
  });

  useEffect(() => {
    const el = contentRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => {
      reportHeight();
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, [reportHeight]);

  const hasCode = !state.appLocked && Boolean(state.latestCode.trim());
  const proxyDisabled = state.appLocked || busyAction === "toggle_proxy";

  return (
    <div
      onContextMenu={(e) => e.preventDefault()}
      style={{ backgroundColor: "var(--md-canvas)" }}
      className="relative w-full max-h-screen overflow-y-auto overflow-x-hidden rounded-[8px] border border-slate-300/60 dark:border-white/[0.12] select-none text-slate-800 dark:text-slate-100"
    >
      {/* 主题流光氛围顶层微光 */}
      <div
        aria-hidden="true"
        style={{
          background:
            "radial-gradient(120% 90% at 12% 0%, var(--md-glow-1), transparent 62%), radial-gradient(100% 80% at 92% 100%, var(--md-glow-2), transparent 64%)",
        }}
        className="pointer-events-none absolute inset-0"
      />

      <div ref={contentRef} className="relative w-full">
      <motion.div
        key={state.openSeq}
        initial={{ opacity: 0.82, y: 4, scale: 0.988 }}
        animate={{ opacity: 1, y: 0, scale: 1 }}
        transition={{ duration: 0.14, ease: [0.16, 1, 0.3, 1] }}
        className="relative flex flex-col gap-2 p-2.5"
      >
        {/* 1. 顶部品牌栏与实时在线遥测状态（大字号多语言自适应换行，绝不把 MailDesk 截断为 Ma…） */}
        <div className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1 px-1 pt-0.5">
          <div className="flex items-center gap-2 shrink-0">
            <div className="h-7 w-7 shrink-0">
              <BrandLogoMark
                themeId={state.themeId as ThemeId}
                className="h-full w-full"
              />
            </div>
            <div className="flex items-baseline gap-1.5 shrink-0">
              <span
                data-no-i18n="true"
                className="shrink-0 whitespace-nowrap md-fs-base font-extrabold tracking-tight text-slate-900 dark:text-white"
              >
                MailDesk
              </span>
              <span
                data-no-i18n="true"
                className="shrink-0 whitespace-nowrap rounded-md border border-slate-200/80 dark:border-white/10 bg-white/70 dark:bg-white/[0.05] px-1.5 py-0.5 md-fs-2xs font-semibold text-slate-500 dark:text-slate-400 tabular-nums"
              >
                v{state.version}
              </span>
            </div>
          </div>

          <div className="flex items-center gap-1 min-w-0 max-w-full ml-auto">
            {!state.appLocked && state.idleActiveCount > 0 && (
              <span
                title="IMAP IDLE 秒级接码监听在线数"
                className="inline-flex shrink-0 items-center gap-0.5 rounded-full border border-violet-500/25 bg-violet-500/10 px-1.5 py-0.5 md-fs-2xs font-bold text-violet-700 dark:text-violet-300 tabular-nums"
              >
                <Zap className="h-2.5 w-2.5 fill-current" />
                {state.idleActiveCount}
              </span>
            )}

            {state.appLocked ? (
              <span className="inline-flex min-w-0 items-center gap-1 rounded-full border border-amber-500/30 bg-amber-500/12 px-2 py-0.5 md-fs-xs font-bold text-amber-700 dark:text-amber-300">
                <Lock className="h-2.5 w-2.5 shrink-0" />
                <span className="truncate">已锁定</span>
              </span>
            ) : state.fetchRunning ? (
              <span className="md-active-pill md-text-accent inline-flex min-w-0 items-center gap-1 rounded-full border px-2 py-0.5 md-fs-xs font-bold">
                <Loader2 className="h-2.5 w-2.5 shrink-0 animate-spin" />
                <span className="truncate">同步中</span>
              </span>
            ) : state.abnormalAccounts > 0 ? (
              <span className="inline-flex min-w-0 items-center gap-1 rounded-full border border-amber-500/30 bg-amber-500/12 px-2 py-0.5 md-fs-xs font-bold text-amber-700 dark:text-amber-300">
                <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-amber-500" />
                <span className="truncate">{`异常 ${state.abnormalAccounts}`}</span>
              </span>
            ) : (
              <span className="inline-flex min-w-0 items-center gap-1 rounded-full border border-emerald-500/25 bg-emerald-500/10 px-2 py-0.5 md-fs-xs font-bold text-emerald-700 dark:text-emerald-300">
                <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-emerald-500 shadow-[0_0_6px_rgba(16,185,129,0.75)]" />
                <span className="truncate">运行正常</span>
              </span>
            )}
          </div>
        </div>

        {/* 未锁屏状态下的三列迷你数据胶囊（大字号长语言下弹性换行展示） */}
        {!state.appLocked && (
          <div className="grid grid-cols-3 gap-1.5">
            <button
              type="button"
              onClick={() => onAction("show_main")}
              className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-1 gap-y-0.5 rounded-xl border border-slate-200/80 dark:border-white/[0.08] bg-white/75 dark:bg-white/[0.035] px-2 py-1.5 text-left transition hover:border-[var(--md-accent-border)] hover:bg-white dark:hover:bg-white/[0.06] cursor-pointer"
            >
              <span className="min-w-0 max-w-full truncate md-fs-xs text-slate-500 dark:text-slate-400">
                账号
              </span>
              <span className="shrink-0 ml-auto text-xs font-extrabold text-slate-900 dark:text-white tabular-nums">
                {state.totalAccounts}
              </span>
            </button>
            <button
              type="button"
              onClick={() => onAction("show_main")}
              className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-1 gap-y-0.5 rounded-xl border border-slate-200/80 dark:border-white/[0.08] bg-white/75 dark:bg-white/[0.035] px-2 py-1.5 text-left transition hover:border-[var(--md-accent-border)] hover:bg-white dark:hover:bg-white/[0.06] cursor-pointer"
            >
              <span className="min-w-0 max-w-full truncate md-fs-xs text-slate-500 dark:text-slate-400">
                未读
              </span>
              <span
                className={`shrink-0 ml-auto text-xs font-extrabold tabular-nums ${
                  state.unreadMessages > 0
                    ? "md-text-accent"
                    : "text-slate-900 dark:text-white"
                }`}
              >
                {state.unreadMessages}
              </span>
            </button>
            <button
              type="button"
              onClick={() => onAction("show_main")}
              className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-1 gap-y-0.5 rounded-xl border border-slate-200/80 dark:border-white/[0.08] bg-white/75 dark:bg-white/[0.035] px-2 py-1.5 text-left transition hover:border-[var(--md-accent-border)] hover:bg-white dark:hover:bg-white/[0.06] cursor-pointer"
            >
              <span className="min-w-0 max-w-full truncate md-fs-xs text-slate-500 dark:text-slate-400">
                节点
              </span>
              <span className="shrink-0 ml-auto text-xs font-extrabold text-slate-900 dark:text-white tabular-nums">
                {state.enabledProxies}
              </span>
            </button>
          </div>
        )}

        {/* 异常轻提示条（锁屏或后台操作遇到错误时直观反馈，不静默吞错） */}
        <AnimatePresence initial={false}>
          {errorHint && (
            <motion.div
              key="tray-error-hint"
              initial={{ opacity: 0, y: -4 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4 }}
              transition={{ duration: 0.14 }}
              className="rounded-xl border border-rose-500/30 bg-rose-500/12 px-2.5 py-1.5 md-fs-xs font-semibold text-rose-600 dark:text-rose-300 leading-snug break-words"
            >
              {tr(errorHint)}
            </motion.div>
          )}
        </AnimatePresence>

        {/* 2. 核心最新验证码秒拷卡片 */}
        {state.appLocked ? (
          <motion.button
            type="button"
            whileTap={{ scale: 0.985 }}
            onClick={() => onAction("show_main")}
            className="flex w-full items-center gap-2.5 rounded-2xl border border-amber-500/30 bg-amber-500/[0.08] px-3 py-2.5 text-left transition hover:bg-amber-500/[0.13] cursor-pointer"
          >
            <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl bg-amber-500/15 text-amber-600 dark:text-amber-300">
              <Lock className="h-4 w-4" />
            </span>
            <div className="min-w-0 flex-1">
              <div className="text-xs font-bold text-slate-900 dark:text-white">
                隐私屏幕已锁定
              </div>
              <div className="truncate md-fs-xs text-slate-500 dark:text-slate-400">
                点击唤出主窗口并解锁后可复制验证码
              </div>
            </div>
          </motion.button>
        ) : hasCode ? (
          <motion.button
            type="button"
            whileTap={{ scale: 0.985 }}
            onClick={() => onAction("copy_code")}
            style={{
              borderColor: copiedFlash
                ? "rgba(16, 185, 129, 0.45)"
                : "var(--md-accent-border)",
              background: copiedFlash
                ? "rgba(16, 185, 129, 0.12)"
                : "linear-gradient(135deg, var(--md-accent-soft), rgba(255,255,255,0.04))",
            }}
            className="group relative flex w-full flex-col gap-1.5 rounded-2xl border px-3 py-2.5 text-left shadow-2xs transition cursor-pointer"
          >
            <div className="flex items-center justify-between gap-2">
              <span className="inline-flex min-w-0 items-center gap-1.5 md-fs-xs font-bold text-slate-700 dark:text-slate-200">
                <KeyRound className="h-3.5 w-3.5 shrink-0 text-[var(--md-accent)]" />
                <span className="truncate">最新验证码</span>
              </span>
              <kbd className="shrink-0 rounded-md border border-slate-300/70 dark:border-white/12 bg-white/75 dark:bg-black/25 px-1.5 py-0.5 font-mono md-fs-2xs font-semibold text-slate-500 dark:text-slate-400">
                Ctrl+Alt+C
              </kbd>
            </div>

            <div className="flex items-center justify-between gap-2">
              <span
                data-no-i18n="true"
                className="truncate font-mono text-[18px] leading-none font-black tracking-wider text-slate-900 dark:text-white tabular-nums"
              >
                {state.latestCode}
              </span>

              <AnimatePresence mode="wait" initial={false}>
                {copiedFlash ? (
                  <motion.span
                    key="copied"
                    initial={{ scale: 0.8, opacity: 0 }}
                    animate={{ scale: 1, opacity: 1 }}
                    exit={{ scale: 0.85, opacity: 0 }}
                    transition={{ duration: 0.14 }}
                    className="inline-flex shrink-0 items-center gap-1 rounded-lg bg-emerald-500 px-2 py-1 md-fs-xs font-bold text-white shadow-2xs"
                  >
                    <Check className="h-3 w-3 stroke-[2.75]" />
                    <span>已复制</span>
                  </motion.span>
                ) : (
                  <motion.span
                    key="copy"
                    initial={{ scale: 0.9, opacity: 0 }}
                    animate={{ scale: 1, opacity: 1 }}
                    exit={{ scale: 0.9, opacity: 0 }}
                    transition={{ duration: 0.12 }}
                    className="md-accent-gradient inline-flex shrink-0 items-center gap-1 rounded-lg px-2.5 py-1 md-fs-xs font-bold text-white shadow-2xs transition group-hover:opacity-92"
                  >
                    <Copy className="h-3 w-3" />
                    <span>一键复制</span>
                  </motion.span>
                )}
              </AnimatePresence>
            </div>

            {(state.latestCodeEmail || state.latestCodeSubject) && (
              <div
                data-no-i18n="true"
                className="truncate md-fs-xs text-slate-500 dark:text-slate-400"
              >
                {state.latestCodeEmail}
                {state.latestCodeSubject ? ` · ${state.latestCodeSubject}` : ""}
              </div>
            )}
          </motion.button>
        ) : (
          <div className="flex items-center gap-2.5 rounded-2xl border border-slate-200/80 dark:border-white/[0.08] bg-white/70 dark:bg-white/[0.03] px-3 py-2.5">
            <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl bg-slate-200/70 dark:bg-white/[0.07] text-slate-500 dark:text-slate-400">
              <KeyRound className="h-4 w-4" />
            </span>
            <div className="min-w-0 flex-1">
              <div className="text-xs font-semibold text-slate-700 dark:text-slate-200">
                暂无最新验证码
              </div>
              <div className="truncate md-fs-xs text-slate-400 dark:text-slate-500">
                收信提取验证码后可在此一键秒拷
              </div>
            </div>
          </div>
        )}

        {/* 3. 快捷控制分组卡片 */}
        <div className="flex flex-col gap-0.5 rounded-2xl border border-slate-200/85 dark:border-white/[0.08] bg-white/85 dark:bg-white/[0.035] p-1">
          {/* 后台全部取件 / 停止取件 */}
          <button
            type="button"
            disabled={
              busyAction === "fetch_all" ||
              busyAction === "stop_fetch" ||
              (!state.fetchRunning &&
                !state.appLocked &&
                state.totalAccounts === 0)
            }
            onClick={() =>
              onAction(state.fetchRunning ? "stop_fetch" : "fetch_all")
            }
            className="flex w-full items-center justify-between gap-2.5 rounded-xl px-2.5 py-2 text-left transition hover:bg-slate-100/90 dark:hover:bg-white/[0.065] disabled:opacity-45 disabled:cursor-not-allowed cursor-pointer"
          >
            <div className="flex items-center gap-2.5 min-w-0">
              <span
                className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-lg ${
                  state.fetchRunning
                    ? "bg-amber-500/14 text-amber-600 dark:text-amber-300"
                    : "bg-[var(--md-accent-soft)] text-[var(--md-accent)]"
                }`}
              >
                {state.fetchRunning ? (
                  <Square className="h-3.5 w-3.5 fill-current" />
                ) : (
                  <Play className="h-3.5 w-3.5 fill-current" />
                )}
              </span>
              <div className="min-w-0">
                <div className="truncate text-xs font-semibold text-slate-800 dark:text-slate-100">
                  {state.fetchRunning ? "停止后台取件" : "立即后台全部取件"}
                </div>
                <div className="truncate md-fs-xs text-slate-400 dark:text-slate-500">
                  {state.fetchRunning
                    ? "后台正在并发同步邮件，点击安全停止"
                    : state.appLocked
                      ? "后台静默同步全部已配置邮箱"
                      : `并发收取全部 ${state.totalAccounts} 个邮箱账号`}
                </div>
              </div>
            </div>
          </button>

          {/* 全局代理轮询（原地弹簧滑动开关，锁屏时禁止盲切换） */}
          <div
            aria-disabled={proxyDisabled}
            onClick={() => {
              if (!proxyDisabled) {
                onAction("toggle_proxy");
              }
            }}
            className={`flex w-full items-center justify-between gap-2.5 rounded-xl px-2.5 py-2 text-left transition ${
              proxyDisabled
                ? "opacity-45 cursor-not-allowed"
                : "hover:bg-slate-100/90 dark:hover:bg-white/[0.065] cursor-pointer"
            }`}
          >
            <div className="flex items-center gap-2.5 min-w-0">
              <span
                className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-lg ${
                  state.proxyEnabled
                    ? "bg-emerald-500/14 text-emerald-600 dark:text-emerald-300"
                    : "bg-slate-200/75 dark:bg-white/[0.07] text-slate-500 dark:text-slate-400"
                }`}
              >
                <Globe className="h-3.5 w-3.5" />
              </span>
              <div className="min-w-0">
                <div className="truncate text-xs font-semibold text-slate-800 dark:text-slate-100">
                  全局代理轮询
                </div>
                <div className="truncate md-fs-xs text-slate-400 dark:text-slate-500">
                  {state.proxyEnabled
                    ? state.appLocked
                      ? "已开启代理池路由轮询"
                      : `已开启 · 可用节点 ${state.enabledProxies} 个`
                    : "未开启 · 当前使用本机网络直连"}
                </div>
              </div>
            </div>

            <div className="shrink-0" onClick={(e) => e.stopPropagation()}>
              <UiSwitch
                size="sm"
                checked={state.proxyEnabled}
                disabled={proxyDisabled}
                onChange={() => {
                  if (!proxyDisabled) {
                    onAction("toggle_proxy");
                  }
                }}
              />
            </div>
          </div>

          {/* 立即锁定隐私屏幕（仅当用户设置了应用锁 PIN 且当前未锁定时显示） */}
          {state.hasLockPin && !state.appLocked && (
            <button
              type="button"
              onClick={() => onAction("lock_app")}
              className="flex w-full items-center justify-between gap-2.5 rounded-xl px-2.5 py-2 text-left transition hover:bg-slate-100/90 dark:hover:bg-white/[0.065] cursor-pointer"
            >
              <div className="flex items-center gap-2.5 min-w-0">
                <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-amber-500/14 text-amber-600 dark:text-amber-300">
                  <Lock className="h-3.5 w-3.5" />
                </span>
                <div className="min-w-0">
                  <div className="truncate text-xs font-semibold text-slate-800 dark:text-slate-100">
                    立即锁定隐私屏幕
                  </div>
                  <div className="truncate md-fs-xs text-slate-400 dark:text-slate-500">
                    隐藏敏感邮件与验证码明文
                  </div>
                </div>
              </div>
              <kbd className="shrink-0 rounded-md border border-slate-200 dark:border-white/10 bg-slate-100/80 dark:bg-white/[0.05] px-1.5 py-0.5 font-mono md-fs-2xs text-slate-500 dark:text-slate-400">
                Ctrl+L
              </kbd>
            </button>
          )}

          {/* 打开系统设置 */}
          <button
            type="button"
            onClick={() => onAction("open_settings")}
            className="flex w-full items-center justify-between gap-2.5 rounded-xl px-2.5 py-2 text-left transition hover:bg-slate-100/90 dark:hover:bg-white/[0.065] cursor-pointer"
          >
            <div className="flex items-center gap-2.5 min-w-0">
              <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-slate-200/75 dark:bg-white/[0.07] text-slate-600 dark:text-slate-300">
                <Settings className="h-3.5 w-3.5" />
              </span>
              <div className="min-w-0">
                <div className="truncate text-xs font-semibold text-slate-800 dark:text-slate-100">
                  打开系统设置
                </div>
                <div className="truncate md-fs-xs text-slate-400 dark:text-slate-500">
                  外观主题、收信策略与自动化规则
                </div>
              </div>
            </div>
          </button>
        </div>

        {/* 4. 底部主窗口唤出与安全退出分栏 */}
        <div className="flex items-center gap-1.5">
          <motion.button
            type="button"
            whileTap={{ scale: 0.975 }}
            onClick={() => onAction("show_main")}
            className="flex min-w-0 flex-1 items-center justify-between gap-2 rounded-xl border border-slate-200/85 dark:border-white/[0.09] bg-white/85 dark:bg-white/[0.045] px-3 py-2 text-xs font-bold text-slate-800 dark:text-slate-100 transition hover:border-[var(--md-accent-border)] hover:bg-white dark:hover:bg-white/[0.08] cursor-pointer"
          >
            <span className="inline-flex min-w-0 items-center gap-1.5 truncate">
              <AppWindow className="h-3.5 w-3.5 text-[var(--md-accent)] shrink-0" />
              <span className="truncate">显示主窗口</span>
            </span>
            <kbd className="shrink-0 rounded-md border border-slate-200/90 dark:border-white/10 bg-slate-100/85 dark:bg-white/[0.05] px-1.5 py-0.5 font-mono md-fs-2xs font-semibold text-slate-500 dark:text-slate-400">
              Alt+X
            </kbd>
          </motion.button>

          <motion.button
            type="button"
            whileTap={{ scale: 0.96 }}
            onClick={() => onAction("quit")}
            title="彻底退出 MailDesk"
            className="inline-flex shrink-0 items-center gap-1.5 rounded-xl border border-slate-200/85 dark:border-white/[0.09] bg-white/85 dark:bg-white/[0.045] px-3 py-2 text-xs font-bold text-slate-600 dark:text-slate-300 transition hover:border-rose-500/35 hover:bg-rose-500/12 hover:text-rose-600 dark:hover:text-rose-300 cursor-pointer"
          >
            <Power className="h-3.5 w-3.5 shrink-0" />
            <span className="whitespace-nowrap">退出</span>
          </motion.button>
        </div>
      </motion.div>
      </div>
    </div>
  );
};

export const TrayMenuApp: React.FC = () => {
  const [state, setState] = useState<TrayMenuStatePayload>(
    createInitialTrayState,
  );
  const [copiedFlash, setCopiedFlash] = useState(false);
  const [busyAction, setBusyAction] = useState<TrayMenuAction | null>(null);
  const [errorHint, setErrorHint] = useState("");
  const copyHideTimerRef = useRef<number | null>(null);
  const errorHintTimerRef = useRef<number | null>(null);
  const openSeqRef = useRef<number>(0);

  const flashErrorHint = useCallback((rawErr: unknown) => {
    const clean = String(rawErr ?? "")
      .replace(/^Error:\s*/i, "")
      .trim();
    setErrorHint(clean || "操作执行失败，请唤出主窗口查看详情");
    if (errorHintTimerRef.current !== null) {
      window.clearTimeout(errorHintTimerRef.current);
    }
    errorHintTimerRef.current = window.setTimeout(() => {
      errorHintTimerRef.current = null;
      setErrorHint("");
    }, 3600);
  }, []);

  const syncDomPreferences = useCallback((next: TrayMenuStatePayload) => {
    applyTrayDomPreferencesOnly({
      themeId: (next.themeId as ThemeId) || "snow",
      fontSize: next.fontSize || 10,
      fontWeight: next.fontWeight || 500,
      fontFamily: next.fontFamily || "",
    });
    setCurrentLocale(resolveAppLocale(next.language || "system"), true);
  }, []);

  useEffect(() => {
    document.documentElement.style.overflow = "hidden";
    document.body.style.overflow = "hidden";

    // 首帧立即按 localStorage 应用 DOM 外观与语言
    const initialPrefs = readLocalTrayPreferences();
    applyTrayDomPreferencesOnly(initialPrefs);
    setCurrentLocale(resolveAppLocale(initialPrefs.language), true);

    let disposed = false;

    api
      .getTrayMenuState()
      .then((rawSnap) => {
        if (disposed) return;
        const snap = mergeBackendTrayState(rawSnap);
        openSeqRef.current = snap.openSeq;
        syncDomPreferences(snap);
        setState(snap);
      })
      .catch(() => {});

    let unlisten: (() => void) | null = null;
    listen<TrayMenuStatePayload>("tray-state-updated", (ev) => {
      if (disposed) return;
      const incoming = mergeBackendTrayState(ev.payload);
      openSeqRef.current = incoming.openSeq;
      syncDomPreferences(incoming);
      setState((prev) => {
        if (incoming.openSeq !== prev.openSeq) {
          setCopiedFlash(false);
          setErrorHint("");
          if (copyHideTimerRef.current !== null) {
            window.clearTimeout(copyHideTimerRef.current);
            copyHideTimerRef.current = null;
          }
          if (errorHintTimerRef.current !== null) {
            window.clearTimeout(errorHintTimerRef.current);
            errorHintTimerRef.current = null;
          }
        }
        return incoming;
      });
    })
      .then((u) => {
        if (disposed) {
          u();
        } else {
          unlisten = u;
        }
      })
      .catch(() => {});

    // 实时监听主窗口在 localStorage 中写入的 md.themeId / md.fontSize / md.language 等变更
    const syncFromLocalStorage = () => {
      if (disposed) return;
      const prefs = readLocalTrayPreferences();
      applyTrayDomPreferencesOnly(prefs);
      setCurrentLocale(resolveAppLocale(prefs.language), true);
      setState((prev) => ({
        ...prev,
        themeId: prefs.themeId,
        language: prefs.language,
        fontSize: prefs.fontSize,
        fontWeight: prefs.fontWeight,
        fontFamily: prefs.fontFamily,
      }));
    };

    const onStorage = (e: StorageEvent) => {
      if (
        e.key === null ||
        e.key === "md.themeId" ||
        e.key === "md.themeMode" ||
        e.key === "md.preferredLightTheme" ||
        e.key === "md.preferredDarkTheme" ||
        e.key === "md.fontSize" ||
        e.key === "md.fontWeight" ||
        e.key === "md.fontFamily" ||
        e.key === "md.language"
      ) {
        syncFromLocalStorage();
      }
    };
    window.addEventListener("storage", onStorage);

    const mediaQuery = window.matchMedia?.("(prefers-color-scheme: dark)");
    const onSystemSchemeChange = () => {
      try {
        if (localStorage.getItem("md.themeMode") === "system") {
          syncFromLocalStorage();
        }
      } catch {
        // ignore
      }
    };
    mediaQuery?.addEventListener?.("change", onSystemSchemeChange);

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        api.trayMenuAction("hide").catch(() => {});
      }
    };
    window.addEventListener("keydown", onKeyDown);

    return () => {
      disposed = true;
      unlisten?.();
      window.removeEventListener("storage", onStorage);
      mediaQuery?.removeEventListener?.("change", onSystemSchemeChange);
      window.removeEventListener("keydown", onKeyDown);
      if (copyHideTimerRef.current !== null) {
        window.clearTimeout(copyHideTimerRef.current);
      }
      if (errorHintTimerRef.current !== null) {
        window.clearTimeout(errorHintTimerRef.current);
      }
    };
  }, [syncDomPreferences]);

  const handleAction = useCallback(
    async (action: TrayMenuAction) => {
      if (action === "toggle_proxy" && state.appLocked) {
        return;
      }

      if (action === "copy_code" && !state.appLocked && state.latestCode) {
        if (busyAction === "copy_code") return;
        const seqAtClick = openSeqRef.current;
        setBusyAction("copy_code");
        setErrorHint("");
        try {
          const rawNext = await api.trayMenuAction("copy_code");
          const next = mergeBackendTrayState(rawNext);
          if (openSeqRef.current !== seqAtClick) {
            return;
          }
          openSeqRef.current = next.openSeq;
          syncDomPreferences(next);
          setState(next);
          setCopiedFlash(true);
          const expectedSeq = openSeqRef.current;
          if (copyHideTimerRef.current !== null) {
            window.clearTimeout(copyHideTimerRef.current);
          }
          copyHideTimerRef.current = window.setTimeout(() => {
            copyHideTimerRef.current = null;
            setCopiedFlash(false);
            if (openSeqRef.current === expectedSeq) {
              api.trayMenuAction("hide").catch(() => {});
            }
          }, 380);
        } catch (err) {
          setCopiedFlash(false);
          if (copyHideTimerRef.current !== null) {
            window.clearTimeout(copyHideTimerRef.current);
            copyHideTimerRef.current = null;
          }
          flashErrorHint(err);
        } finally {
          setBusyAction(null);
        }
        return;
      }

      setBusyAction(action);
      setErrorHint("");
      try {
        const rawNext = await api.trayMenuAction(action);
        const next = mergeBackendTrayState(rawNext);
        openSeqRef.current = next.openSeq;
        syncDomPreferences(next);
        setState(next);
      } catch (err) {
        flashErrorHint(err);
      } finally {
        setBusyAction(null);
      }
    },
    [
      busyAction,
      flashErrorHint,
      state.appLocked,
      state.latestCode,
      syncDomPreferences,
    ],
  );

  const effectiveLocale = resolveAppLocale(state.language);

  return (
    <I18nProvider locale={effectiveLocale}>
      <TrayMenuInner
        state={state}
        copiedFlash={copiedFlash}
        busyAction={busyAction}
        errorHint={errorHint}
        onAction={handleAction}
      />
    </I18nProvider>
  );
};
