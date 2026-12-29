import React, { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "../api";
import { useLocale } from "../i18n/core";
import { AnimatePresence, motion } from "framer-motion";
import {
  BookOpen,
  ChevronDown,
  Command,
  Copy as RestoreIcon,
  Download,
  FileUp,
  Filter,
  Inbox,
  LayoutDashboard,
  Lock,
  MailPlus,
  Minus,
  Monitor,
  Moon,
  Palette,
  Play,
  Puzzle,
  Send,
  Settings,
  ShieldCheck,
  Sparkles,
  Square,
  Square as MaxIcon,
  Sun,
  Terminal,
  X,
} from "lucide-react";
import { getThemeById, PAIRED_THEME_MAP, THEMES } from "../themes";
import { IS_MAC, modCombo } from "../platform";
import {
  APP_VERSION,
  type ThemeId,
  type ThemeMode,
  type UpdateCheckOutcome,
} from "../types";
import { BrandLogoMark } from "./BrandLogo";
import {
  SPRING_FAST,
  TRANSITION_POPOVER,
  TRANSITION_POPOVER_EXIT,
} from "./UiPrimitives";

type ResizeDir =
  | "East"
  | "North"
  | "NorthEast"
  | "NorthWest"
  | "South"
  | "SouthEast"
  | "SouthWest"
  | "West";

/**
 * 无边框窗口四周与四角 8 向原生缩放宽热区（最大化时自动隐藏，直接走主线程 Win32 零阻塞缩放）
 */
export const FramelessResizeGrips: React.FC<{ maximized?: boolean }> = ({
  maximized = false,
}) => {
  if (IS_MAC || maximized) return null;

  const startResize = (dir: ResizeDir) => (e: React.MouseEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    api.startWindowResize(dir).catch(() => {});
  };

  return (
    <>
      <div
        data-no-drag
        onMouseDown={startResize("North")}
        className="fixed top-0 left-2.5 right-2.5 h-1.5 z-[225] cursor-ns-resize"
      />
      <div
        data-no-drag
        onMouseDown={startResize("South")}
        className="fixed bottom-0 left-2.5 right-2.5 h-1.5 z-[225] cursor-ns-resize"
      />
      <div
        data-no-drag
        onMouseDown={startResize("West")}
        className="fixed left-0 top-2.5 bottom-2.5 w-1.5 z-[225] cursor-ew-resize"
      />
      <div
        data-no-drag
        onMouseDown={startResize("East")}
        className="fixed right-0 top-2.5 bottom-2.5 w-1.5 z-[225] cursor-ew-resize"
      />
      <div
        data-no-drag
        onMouseDown={startResize("NorthWest")}
        className="fixed top-0 left-0 h-3 w-3 z-[226] cursor-nwse-resize"
      />
      <div
        data-no-drag
        onMouseDown={startResize("NorthEast")}
        className="fixed top-0 right-0 h-3 w-3 z-[226] cursor-nesw-resize"
      />
      <div
        data-no-drag
        onMouseDown={startResize("SouthWest")}
        className="fixed bottom-0 left-0 h-3 w-3 z-[226] cursor-nesw-resize"
      />
      <div
        data-no-drag
        onMouseDown={startResize("SouthEast")}
        className="fixed bottom-0 right-0 h-3 w-3 z-[226] cursor-nwse-resize"
      />
    </>
  );
};

interface CustomTitlebarProps {
  accountsCount: number;
  idleActiveCount: number;
  concurrency: number;
  onConcurrencyChange: (val: number) => void;
  fetchRunning: boolean;
  fetchStopping: boolean;
  fetchProgress: { completed: number; total: number } | null;
  themeId: ThemeId;
  themeMode: ThemeMode;
  preferredLightTheme: ThemeId;
  preferredDarkTheme: ThemeId;
  onSelectTheme: (
    nextTheme: ThemeId,
    origin: { x: number; y: number },
  ) => void;
  onSelectThemeMode: (
    mode: ThemeMode,
    origin: { x: number; y: number },
  ) => void;
  onFlipDayNight: (origin: { x: number; y: number }) => void;
  onOpenCommandPalette: () => void;
  onAddAccount: () => void;
  onImportFile: () => void;
  onImportPaste: () => void;
  onCompose: () => void;
  onStartFetch: () => void;
  onStopFetch: () => void;
  updateInfo: UpdateCheckOutcome | null;
  updateState: "available" | "downloading" | "ready" | "error";
  updatePercent?: number;
  onOpenUpdate: () => void;
  onCheckUpdate?: () => void;
  hasLockPin?: boolean;
  onLockApp?: () => void;
  onMaximizedChange?: (maximized: boolean) => void;
}

export const CustomTitlebar: React.FC<CustomTitlebarProps> = ({
  accountsCount,
  idleActiveCount,
  concurrency,
  onConcurrencyChange,
  fetchRunning,
  fetchStopping,
  fetchProgress,
  themeId,
  themeMode,
  preferredLightTheme,
  preferredDarkTheme,
  onSelectTheme,
  onSelectThemeMode,
  onFlipDayNight,
  onOpenCommandPalette,
  onAddAccount,
  onImportFile,
  onImportPaste,
  onCompose,
  onStartFetch,
  onStopFetch,
  updateInfo,
  updateState,
  updatePercent,
  onOpenUpdate,
  onCheckUpdate,
  hasLockPin,
  onLockApp,
  onMaximizedChange,
}) => {
  useLocale();
  const [maximized, setMaximized] = useState(false);
  const [importOpen, setImportOpen] = useState(false);
  const [themeOpen, setThemeOpen] = useState(false);
  const snapHoverTimerRef = useRef<number | null>(null);
  const resizeDebounceRef = useRef<number | null>(null);
  const appWindow = getCurrentWindow();
  const currentTheme = getThemeById(themeId);

  useEffect(
    () => () => {
      if (snapHoverTimerRef.current !== null) {
        window.clearTimeout(snapHoverTimerRef.current);
        snapHoverTimerRef.current = null;
      }
    },
    [],
  );

  useEffect(() => {
    appWindow
      .isMaximized()
      .then((val) => {
        setMaximized(val);
        onMaximizedChange?.(val);
      })
      .catch(() => {});
    const unlistenPromise = appWindow.onResized(() => {
      if (resizeDebounceRef.current !== null) {
        window.clearTimeout(resizeDebounceRef.current);
      }
      resizeDebounceRef.current = window.setTimeout(async () => {
        resizeDebounceRef.current = null;
        try {
          const val = await appWindow.isMaximized();
          setMaximized(val);
          onMaximizedChange?.(val);
        } catch {
          // ignore
        }
      }, 80);
    });
    const closeMenus = () => {
      setImportOpen(false);
      setThemeOpen(false);
    };
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") {
        setImportOpen(false);
        setThemeOpen(false);
      }
    };
    window.addEventListener("click", closeMenus);
    window.addEventListener("maildesk-app-locked", closeMenus);
    window.addEventListener("maildesk-iframe-pointerdown", closeMenus);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      if (resizeDebounceRef.current !== null) {
        window.clearTimeout(resizeDebounceRef.current);
      }
      window.removeEventListener("click", closeMenus);
      window.removeEventListener("maildesk-app-locked", closeMenus);
      window.removeEventListener("maildesk-iframe-pointerdown", closeMenus);
      window.removeEventListener("keydown", onKeyDown);
      unlistenPromise.then((u) => u());
    };
  }, []);

  const handleHeaderDoubleClick = (e: React.MouseEvent) => {
    const tag = (e.target as HTMLElement).closest(
      "button, input, select, a, [data-no-drag], .md-modal-surface",
    );
    if (tag) return;
    appWindow.toggleMaximize();
  };

  const progressPct =
    fetchProgress && fetchProgress.total > 0
      ? Math.round((fetchProgress.completed / fetchProgress.total) * 100)
      : 0;

  const lightThemeDef = getThemeById(
    preferredLightTheme ||
      (currentTheme.isDark ? PAIRED_THEME_MAP[currentTheme.id] : currentTheme.id),
  );
  const darkThemeDef = getThemeById(
    preferredDarkTheme ||
      (currentTheme.isDark ? currentTheme.id : PAIRED_THEME_MAP[currentTheme.id]),
  );
  const pairedTargetTheme = currentTheme.isDark ? lightThemeDef : darkThemeDef;

  // 一键在已配对记忆的日间/夜间主题之间快速翻转（同样触发丝滑 GPU 波纹）
  const handleQuickDayNightFlip = (e: React.MouseEvent) => {
    const rect = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const origin = {
      x: rect.left + rect.width / 2,
      y: rect.top + rect.height / 2,
    };
    onFlipDayNight(origin);
  };

  return (
    <header
      onDoubleClick={handleHeaderDoubleClick}
      className={`md-chrome-surface relative flex min-h-[3rem] w-full min-w-0 items-center justify-between gap-1.5 xl:gap-2 border-b border-slate-200/80 dark:border-white/[0.07] ${
        IS_MAC ? "pl-[76px] pr-3.5" : "pl-3.5 pr-0"
      } shrink-0 select-none z-30`}
    >
      {/* 左侧品牌徽标 + 全局弹性命令搜索框 + 动态取件/实时接码胶囊 */}
      <div className="flex flex-1 min-w-0 items-center gap-1.5 xl:gap-2 py-1 overflow-hidden">
        <div className="flex items-center gap-1.5 shrink-0">
          <div
            className="relative flex h-[1.95rem] w-[1.95rem] shrink-0 items-center justify-center overflow-visible"
            title="MailDesk · 多邮箱极速工作台"
          >
            <BrandLogoMark themeId={themeId} className="h-full w-full" />
          </div>
          <div className="flex items-center gap-1.5 whitespace-nowrap shrink-0">
            <span className="md-fs-base font-extrabold tracking-tight text-slate-900 dark:text-white leading-none">
              MailDesk
            </span>
            <button
              type="button"
              data-no-drag
              onClick={onCheckUpdate}
              title={`当前版本 v${APP_VERSION}（点击查看版本更新说明与检查新版本）`}
              className="md-active-pill md-text-accent md-fs-xs hidden min-[1160px]:inline-flex items-center rounded-md border px-1.5 py-0.5 font-bold leading-none tabular-nums hover:opacity-85 transition cursor-pointer shrink-0"
            >
              v{APP_VERSION}
            </button>
          </div>
        </div>

        {/* 全局命令唤醒条（支持窄窗口与大字号下平滑弹性收缩，窄视口下自动隐藏快捷键角标） */}
        <motion.button
          data-no-drag
          whileTap={{ scale: 0.97 }}
          onClick={onOpenCommandPalette}
          title={`打开全局命令与搜索面板 (${modCombo("K")})`}
          className="md-fs-sm md-hover-accent-border inline-flex min-w-[2.25rem] sm:min-w-[5.25rem] min-[1120px]:min-w-[8.5rem] flex-1 max-w-[19rem] items-center gap-1.5 rounded-xl border border-slate-200/85 dark:border-white/10 bg-slate-100/70 dark:bg-white/[0.04] px-2 xl:px-2.5 py-1 text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200 transition cursor-pointer whitespace-nowrap overflow-hidden"
        >
          <Command className="h-3.5 w-3.5 shrink-0" />
          <span className="hidden sm:inline min-w-0 flex-1 truncate text-left">
            搜索账号、验证码或命令…
          </span>
          <kbd className="md-fs-xs hidden min-[1160px]:inline-block rounded bg-white/90 dark:bg-white/10 px-1.5 py-0.5 font-semibold leading-none text-slate-500 dark:text-slate-300 shadow-2xs shrink-0">
            {modCombo("K")}
          </kbd>
        </motion.button>

        {/* 动态状态胶囊（仅在并发取件或 IDLE 实时守护运行时按需显示） */}
        <AnimatePresence mode="wait">
          {fetchRunning ? (
            <motion.div
              key="fetching"
              initial={{ opacity: 0, scale: 0.92 }}
              animate={{ opacity: 1, scale: 1 }}
              exit={{ opacity: 0, scale: 0.92 }}
              className="md-fs-sm md-active-pill md-text-accent hidden min-[1120px]:flex max-w-[11.5rem] items-center gap-1.5 rounded-full border px-2.5 py-1 font-semibold whitespace-nowrap overflow-hidden shrink-0"
            >
              <span className="relative flex h-2 w-2 shrink-0">
                <span
                  className="absolute inline-flex h-full w-full animate-ping rounded-full opacity-75"
                  style={{ backgroundColor: "var(--md-accent)" }}
                />
                <span
                  className="relative inline-flex h-2 w-2 rounded-full"
                  style={{ backgroundColor: "var(--md-accent)" }}
                />
              </span>
              <span className="truncate">
                {fetchStopping
                  ? "正在停止…"
                  : fetchProgress
                    ? `收件 ${fetchProgress.completed}/${fetchProgress.total}`
                    : "并发连接中…"}
              </span>
              {fetchProgress && (
                <div
                  className="hidden 2xl:block h-1.5 w-12 overflow-hidden rounded-full shrink-0"
                  style={{ backgroundColor: "var(--md-accent-soft)" }}
                >
                  <div
                    className="md-shimmer-bar h-full rounded-full transition-all duration-200"
                    style={{ width: `${progressPct}%` }}
                  />
                </div>
              )}
            </motion.div>
          ) : idleActiveCount > 0 ? (
            <motion.div
              key="idle-watch"
              initial={{ opacity: 0, scale: 0.95 }}
              animate={{ opacity: 1, scale: 1 }}
              exit={{ opacity: 0, scale: 0.95 }}
              className="md-fs-sm hidden 2xl:flex items-center gap-1.5 rounded-full border border-emerald-500/25 bg-emerald-500/10 px-2.5 py-0.5 font-semibold text-emerald-700 dark:text-emerald-300 whitespace-nowrap shrink-0"
            >
              <span className="relative flex h-1.5 w-1.5 shrink-0">
                <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-emerald-400 opacity-75" />
                <span className="relative inline-flex h-1.5 w-1.5 rounded-full bg-emerald-500" />
              </span>
              <span>IDLE 秒级接码 ({idleActiveCount})</span>
            </motion.div>
          ) : null}
        </AnimatePresence>
      </div>

      {/* 中部快捷命令栏（窄视口与长外文/18pt 大字号下自动紧凑化，严防挤压右侧窗口三键） */}
      <div className="flex min-w-0 shrink-0 items-center gap-1 xl:gap-1.5 py-1 whitespace-nowrap">
        <motion.button
          whileTap={{ scale: 0.96 }}
          onClick={onAddAccount}
          title="添加邮箱"
          className="md-hover-accent-border inline-flex shrink-0 items-center gap-1.5 rounded-xl border border-slate-200/80 dark:border-white/10 bg-white/90 dark:bg-white/[0.04] px-2 xl:px-2.5 py-1.5 text-xs font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-50/80 dark:hover:bg-white/[0.08] transition cursor-pointer shadow-2xs whitespace-nowrap"
        >
          <MailPlus className="md-text-accent h-3.5 w-3.5 shrink-0" />
          <span className="hidden min-[1080px]:inline max-w-[7.5rem] truncate">
            添加邮箱
          </span>
        </motion.button>

        {/* 批量导入悬浮菜单 */}
        <div
          className="relative shrink-0"
          onClick={(e) => e.stopPropagation()}
        >
          <motion.button
            whileTap={{ scale: 0.96 }}
            onClick={() => {
              setThemeOpen(false);
              setImportOpen((v) => !v);
            }}
            title="导入"
            className="inline-flex shrink-0 items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 bg-white/90 dark:bg-white/[0.04] px-2 xl:px-2.5 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-white/[0.08] transition cursor-pointer shadow-2xs whitespace-nowrap"
          >
            <FileUp className="h-3.5 w-3.5 shrink-0 text-indigo-500" />
            <span className="hidden min-[1060px]:inline max-w-[5.5rem] truncate">
              导入
            </span>
            <ChevronDown
              className={`h-3 w-3 shrink-0 text-slate-400 transition-transform duration-150 ${
                importOpen ? "rotate-180" : ""
              }`}
            />
          </motion.button>

          <AnimatePresence>
            {importOpen && (
              <motion.div
                initial={{ opacity: 0, y: -8, scale: 0.915 }}
                animate={{ opacity: 1, y: 0, scale: 1 }}
                exit={{
                  opacity: 0,
                  y: -5,
                  scale: 0.95,
                  transition: TRANSITION_POPOVER_EXIT,
                }}
                transition={TRANSITION_POPOVER}
                style={{ transformOrigin: "top left" }}
                className="md-popover-surface absolute left-0 top-[calc(100%+0.4rem)] z-50 w-[16rem] max-w-[calc(100vw-2rem)] rounded-xl border border-slate-200/90 dark:border-white/12 p-1.5 text-xs"
              >
                <button
                  onClick={() => {
                    setImportOpen(false);
                    onImportFile();
                  }}
                  className="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
                >
                  <span>从文件导入 (TXT/CSV/JSON)</span>
                  <kbd className="md-fs-xs text-slate-400 shrink-0">
                    {modCombo("I")}
                  </kbd>
                </button>
                <button
                  onClick={() => {
                    setImportOpen(false);
                    onImportPaste();
                  }}
                  className="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
                >
                  <span>智能粘贴批量导入</span>
                  <kbd className="md-fs-xs text-slate-400 shrink-0">
                    {modCombo("I", true)}
                  </kbd>
                </button>
              </motion.div>
            )}
          </AnimatePresence>
        </div>

        <motion.button
          whileTap={{ scale: 0.96 }}
          disabled={accountsCount === 0}
          onClick={onCompose}
          title="写信"
          className="hidden sm:inline-flex shrink-0 items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 bg-white/90 dark:bg-white/[0.04] px-2 xl:px-2.5 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-white/[0.08] disabled:opacity-40 transition cursor-pointer shadow-2xs whitespace-nowrap"
        >
          <Send className="h-3.5 w-3.5 shrink-0 text-emerald-500" />
          <span className="hidden min-[1080px]:inline max-w-[5.5rem] truncate">
            写信
          </span>
        </motion.button>

        {/* 主操作：开始 / 停止并发取件 */}
        {!fetchRunning ? (
          <motion.button
            whileHover={{ scale: 1.015 }}
            whileTap={{ scale: 0.96 }}
            disabled={accountsCount === 0}
            onClick={onStartFetch}
            title="并发取件"
            className="md-accent-gradient inline-flex shrink-0 items-center gap-1.5 rounded-xl px-2.5 xl:px-3.5 py-1.5 text-xs font-semibold text-white shadow-sm disabled:opacity-40 transition cursor-pointer whitespace-nowrap"
          >
            <Play className="h-3.5 w-3.5 shrink-0 fill-current" />
            <span className="max-w-[7.5rem] xl:max-w-none truncate">
              并发取件
            </span>
          </motion.button>
        ) : (
          <motion.button
            whileTap={{ scale: 0.96 }}
            disabled={fetchStopping}
            onClick={onStopFetch}
            title={fetchStopping ? "停止中" : "停止"}
            className="inline-flex shrink-0 items-center gap-1.5 rounded-xl border border-red-400/40 bg-red-500/12 px-2.5 xl:px-3 py-1.5 text-xs font-semibold text-red-600 dark:text-red-400 hover:bg-red-500/20 transition cursor-pointer whitespace-nowrap"
          >
            <Square className="h-3 w-3 shrink-0 fill-current" />
            <span className="max-w-[6.5rem] xl:max-w-none truncate">
              {fetchStopping ? "停止中" : "停止"}
            </span>
          </motion.button>
        )}

        {/* 紧凑并发度胶囊 */}
        <div className="md-fs-sm hidden min-[1240px]:flex shrink-0 items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 bg-slate-50/80 dark:bg-white/[0.03] px-2 py-1 whitespace-nowrap">
          <span className="max-w-[4rem] truncate text-slate-400">线程</span>
          <button
            onClick={() => onConcurrencyChange(Math.max(1, concurrency - 1))}
            className="h-4 w-4 shrink-0 rounded hover:bg-slate-200 dark:hover:bg-white/10 font-bold text-slate-600 dark:text-slate-300 cursor-pointer"
          >
            −
          </button>
          <span className="w-5 shrink-0 text-center font-bold text-slate-800 dark:text-white tabular-nums">
            {concurrency}
          </span>
          <button
            onClick={() => onConcurrencyChange(Math.min(50, concurrency + 1))}
            className="h-4 w-4 shrink-0 rounded hover:bg-slate-200 dark:hover:bg-white/10 font-bold text-slate-600 dark:text-slate-300 cursor-pointer"
          >
            +
          </button>
        </div>
      </div>

      {/* 右侧：更新胶囊 + 多主题画廊色盘 + 日夜快切 + Windows 11 窗口控制键（带 min-w-0 防溢出且核心控制按钮 shrink-0 永不挤出视口） */}
      <div className="flex min-w-0 shrink self-stretch items-center justify-end">
        {updateInfo?.hasUpdate && (
          <motion.button
            initial={{ scale: 0.9, opacity: 0 }}
            animate={{ scale: 1, opacity: 1 }}
            whileTap={{ scale: 0.95 }}
            onClick={onOpenUpdate}
            title={
              updateState === "ready"
                ? `新版本 v${updateInfo.latestVersion} 已在后台下载校验完毕，点击立即免卸载秒级重启升级`
                : updateState === "downloading"
                  ? `正在后台自动下载新版本 v${updateInfo.latestVersion}…`
                  : `发现新版本 v${updateInfo.latestVersion}，点击一键自动升级`
            }
            className={`${
              updateState === "ready"
                ? "bg-gradient-to-r from-emerald-500 to-teal-600"
                : "md-accent-gradient"
            } md-fs-sm mr-1.5 inline-flex max-w-[6.5rem] xl:max-w-[10.5rem] min-w-0 shrink items-center gap-1 rounded-full px-2 xl:px-2.5 py-1 font-bold text-white shadow-sm cursor-pointer whitespace-nowrap`}
          >
            <Sparkles className="h-3 w-3 shrink-0" />
            <span className="truncate">
              {updateState === "ready"
                ? `重启升级 v${updateInfo.latestVersion}`
                : updateState === "downloading"
                  ? `后台更新 ${updatePercent ?? 0}%`
                  : `v${updateInfo.latestVersion}`}
            </span>
          </motion.button>
        )}

        {hasLockPin && onLockApp && (
          <motion.button
            whileTap={{ scale: 0.88 }}
            onClick={onLockApp}
            title={`立即锁定工作台隐私屏幕 (${modCombo("L")})`}
            className="mr-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-xl text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-amber-600 dark:hover:text-amber-400 transition cursor-pointer"
          >
            <Lock className="h-3.5 w-3.5" />
          </motion.button>
        )}

        {/* 8 套主题交互色盘按钮 */}
        <div
          className="relative mr-0.5 shrink-0"
          onClick={(e) => e.stopPropagation()}
        >
          <motion.button
            whileTap={{ scale: 0.92 }}
            onClick={() => {
              setImportOpen(false);
              setThemeOpen((v) => !v);
            }}
            title={`当前主题：${currentTheme.name}（${
              themeMode === "system"
                ? "跟随系统自动切换"
                : currentTheme.isDark
                  ? "深色模式"
                  : "浅色模式"
            }）`}
            className={`md-fs-sm inline-flex items-center gap-1.5 rounded-xl px-2 py-1.5 font-semibold transition cursor-pointer ${
              themeOpen
                ? "bg-slate-200/80 dark:bg-white/12 text-slate-900 dark:text-white"
                : "text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/8"
            }`}
          >
            <span
              className="h-3.5 w-3.5 rounded-full ring-1 ring-black/10 dark:ring-white/20 shadow-2xs shrink-0"
              style={{
                background: `linear-gradient(135deg, ${currentTheme.accentSwatch}, ${currentTheme.accentSecondary})`,
              }}
            />
            <Palette className="h-3.5 w-3.5 shrink-0" />
          </motion.button>

          <AnimatePresence>
            {themeOpen && (
              <motion.div
                initial={{ opacity: 0, y: -8, scale: 0.915 }}
                animate={{ opacity: 1, y: 0, scale: 1 }}
                exit={{
                  opacity: 0,
                  y: -5,
                  scale: 0.95,
                  transition: TRANSITION_POPOVER_EXIT,
                }}
                transition={TRANSITION_POPOVER}
                style={{ transformOrigin: "top right" }}
                className="md-popover-surface absolute right-0 top-[calc(100%+0.4rem)] z-50 w-[21.5rem] max-w-[calc(100vw-1.5rem)] max-h-[calc(100vh-4rem)] overflow-y-auto rounded-2xl border border-slate-200/90 dark:border-white/12 p-3 text-xs"
              >
                <div className="mb-2 flex items-center justify-between px-0.5 gap-2">
                  <span className="font-bold text-slate-800 dark:text-white">
                    外观模式与配对主题
                  </span>
                  <span className="md-fs-2xs text-slate-400 truncate">
                    {lightThemeDef.name} ⇄ {darkThemeDef.name}
                  </span>
                </div>

                {/* 3 档外观模式胶囊切换（跟随系统 / 浅色 / 深色） */}
                <div className="mb-2.5 grid grid-cols-3 gap-1 rounded-xl bg-slate-200/65 dark:bg-white/[0.06] p-1">
                  {(
                    [
                      { id: "system" as const, label: "跟随系统", Icon: Monitor },
                      { id: "light" as const, label: "浅色", Icon: Sun },
                      { id: "dark" as const, label: "深色", Icon: Moon },
                    ] as const
                  ).map(({ id, label, Icon }) => {
                    const modeActive = themeMode === id;
                    return (
                      <button
                        key={id}
                        type="button"
                        onClick={(ev) => {
                          const rect = (
                            ev.currentTarget as HTMLElement
                          ).getBoundingClientRect();
                          onSelectThemeMode(id, {
                            x: rect.left + rect.width / 2,
                            y: rect.top + rect.height / 2,
                          });
                        }}
                        className={`md-fs-xs flex items-center justify-center gap-1 rounded-lg py-1.5 px-1.5 font-bold transition cursor-pointer whitespace-nowrap ${
                          modeActive
                            ? "md-pane-1 md-text-accent shadow-xs"
                            : "text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
                        }`}
                      >
                        <Icon className="h-3.5 w-3.5 shrink-0" />
                        <span>{label}</span>
                      </button>
                    );
                  })}
                </div>

                <div className="md-fs-xs mb-1.5 px-1 flex items-center justify-between font-semibold text-slate-400">
                  <span>浅色主题 · 4 款</span>
                  <span className="md-fs-2xs">日间默认：{lightThemeDef.name}</span>
                </div>
                <div className="grid grid-cols-2 gap-1.5 mb-2.5">
                  {THEMES.filter((t) => !t.isDark).map((t) => {
                    const active = t.id === themeId;
                    const paired = !active && t.id === lightThemeDef.id;
                    return (
                      <motion.button
                        key={t.id}
                        whileHover={{ y: -1 }}
                        whileTap={{ scale: 0.96 }}
                        onClick={(ev) => {
                          const rect = (
                            ev.currentTarget as HTMLElement
                          ).getBoundingClientRect();
                          onSelectTheme(t.id, {
                            x: rect.left + rect.width / 2,
                            y: rect.top + rect.height / 2,
                          });
                        }}
                        style={
                          active
                            ? {
                                borderColor: t.accentSwatch,
                                boxShadow: `0 0 0 1px ${t.accentSwatch}35`,
                              }
                            : undefined
                        }
                        className={`relative flex items-center gap-2 rounded-xl border p-2 text-left transition cursor-pointer ${
                          active
                            ? "md-active-pill"
                            : paired
                              ? "border-slate-300/90 dark:border-white/18 bg-slate-100/45 dark:bg-white/[0.035]"
                              : "border-slate-200/80 dark:border-white/8 hover:bg-slate-100/70 dark:hover:bg-white/6"
                        }`}
                      >
                        <div
                          className="relative flex h-7 w-7 shrink-0 items-center justify-center rounded-lg border border-black/8 p-0.5 shadow-2xs"
                          style={{ backgroundColor: t.canvasSwatch }}
                        >
                          <BrandLogoMark
                            themeId={t.id}
                            className="h-full w-full"
                            withShadow={false}
                          />
                        </div>
                        <div className="min-w-0 flex-1">
                          <div className="md-fs-md truncate font-bold text-slate-800 dark:text-slate-100">
                            {t.name}
                          </div>
                          <div className="md-fs-2xs truncate text-slate-400">
                            {paired ? "日间配对主题" : t.subtitle}
                          </div>
                        </div>
                        {active ? (
                          <span
                            className="h-2 w-2 shrink-0 rounded-full"
                            style={{
                              backgroundColor: t.accentSwatch,
                              boxShadow: `0 0 6px ${t.accentSwatch}`,
                            }}
                          />
                        ) : paired ? (
                          <span
                            className="h-1.5 w-1.5 shrink-0 rounded-full opacity-75"
                            style={{ backgroundColor: t.accentSwatch }}
                            title="当前配对的日间主题"
                          />
                        ) : null}
                      </motion.button>
                    );
                  })}
                </div>

                <div className="md-fs-xs mb-1.5 px-1 flex items-center justify-between font-semibold text-slate-400">
                  <span>深色主题 · 4 款</span>
                  <span className="md-fs-2xs">夜间默认：{darkThemeDef.name}</span>
                </div>
                <div className="grid grid-cols-2 gap-1.5">
                  {THEMES.filter((t) => t.isDark).map((t) => {
                    const active = t.id === themeId;
                    const paired = !active && t.id === darkThemeDef.id;
                    return (
                      <motion.button
                        key={t.id}
                        whileHover={{ y: -1 }}
                        whileTap={{ scale: 0.96 }}
                        onClick={(ev) => {
                          const rect = (
                            ev.currentTarget as HTMLElement
                          ).getBoundingClientRect();
                          onSelectTheme(t.id, {
                            x: rect.left + rect.width / 2,
                            y: rect.top + rect.height / 2,
                          });
                        }}
                        style={
                          active
                            ? {
                                borderColor: t.accentSwatch,
                                boxShadow: `0 0 0 1px ${t.accentSwatch}40`,
                              }
                            : undefined
                        }
                        className={`relative flex items-center gap-2 rounded-xl border p-2 text-left transition cursor-pointer ${
                          active
                            ? "md-active-pill"
                            : paired
                              ? "border-slate-300/90 dark:border-white/18 bg-slate-100/45 dark:bg-white/[0.035]"
                              : "border-slate-200/80 dark:border-white/8 hover:bg-slate-100/70 dark:hover:bg-white/6"
                        }`}
                      >
                        <div
                          className="relative flex h-7 w-7 shrink-0 items-center justify-center rounded-lg border border-white/15 p-0.5 shadow-2xs"
                          style={{ backgroundColor: t.canvasSwatch }}
                        >
                          <BrandLogoMark
                            themeId={t.id}
                            className="h-full w-full"
                            withShadow={false}
                          />
                        </div>
                        <div className="min-w-0 flex-1">
                          <div className="md-fs-md truncate font-bold text-slate-800 dark:text-slate-100">
                            {t.name}
                          </div>
                          <div className="md-fs-2xs truncate text-slate-400">
                            {paired ? "夜间配对主题" : t.subtitle}
                          </div>
                        </div>
                        {active ? (
                          <span
                            className="h-2 w-2 shrink-0 rounded-full"
                            style={{
                              backgroundColor: t.accentSwatch,
                              boxShadow: `0 0 6px ${t.accentSwatch}`,
                            }}
                          />
                        ) : paired ? (
                          <span
                            className="h-1.5 w-1.5 shrink-0 rounded-full opacity-75"
                            style={{ backgroundColor: t.accentSwatch }}
                            title="当前配对的夜间主题"
                          />
                        ) : null}
                      </motion.button>
                    );
                  })}
                </div>
              </motion.div>
            )}
          </AnimatePresence>
        </div>

        {/* 日/夜配对一键快切按钮（始终在已记住的浅色主题与深色主题之间精准互切） */}
        <motion.button
          whileTap={{ scale: 0.86, rotate: 28 }}
          onClick={handleQuickDayNightFlip}
          title={
            currentTheme.isDark
              ? `切换至配对浅色主题：${pairedTargetTheme.name}${
                  themeMode === "system" ? "（当前跟随系统）" : ""
                }`
              : `切换至配对深色主题：${pairedTargetTheme.name}${
                  themeMode === "system" ? "（当前跟随系统）" : ""
                }`
          }
          className="relative mr-1.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-xl text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
        >
          <AnimatePresence mode="wait" initial={false}>
            {currentTheme.isDark ? (
              <motion.span
                key="sun"
                initial={{ rotate: -75, scale: 0.6, opacity: 0 }}
                animate={{ rotate: 0, scale: 1, opacity: 1 }}
                exit={{ rotate: 75, scale: 0.6, opacity: 0 }}
                transition={{ duration: 0.2 }}
              >
                <Sun className="h-4 w-4 text-amber-400" />
              </motion.span>
            ) : (
              <motion.span
                key="moon"
                initial={{ rotate: 75, scale: 0.6, opacity: 0 }}
                animate={{ rotate: 0, scale: 1, opacity: 1 }}
                exit={{ rotate: -75, scale: 0.6, opacity: 0 }}
                transition={{ duration: 0.2 }}
              >
                <Moon className="h-4 w-4 text-slate-600" />
              </motion.span>
            )}
          </AnimatePresence>
          {themeMode === "system" && (
            <span
              className="pointer-events-none absolute right-1.5 bottom-1.5 h-1.5 w-1.5 rounded-full bg-emerald-500 ring-1 ring-white dark:ring-slate-900"
              title="当前已开启跟随系统明暗自动切换"
            />
          )}
        </motion.button>

        {/* Windows 标准标题栏三键（macOS 使用左上角系统原生红黄绿控制钮；100% 撑满顶栏上下边缘，满足最大化 Fitts's Law 屏幕右上角 (max_x, 0) 盲点即命中） */}
        {!IS_MAC && (
          <div className="flex shrink-0 self-stretch items-stretch">
            <button
              onClick={() => appWindow.minimize()}
              title="最小化"
              className="flex h-full min-h-[3rem] w-11 items-center justify-center text-slate-500 dark:text-slate-400 hover:bg-slate-200/70 dark:hover:bg-white/10 transition cursor-pointer"
            >
              <Minus className="h-3.5 w-3.5" />
            </button>
            <button
              onClick={() => {
                if (snapHoverTimerRef.current !== null) {
                  window.clearTimeout(snapHoverTimerRef.current);
                  snapHoverTimerRef.current = null;
                }
                appWindow.toggleMaximize();
              }}
              onMouseEnter={() => {
                if (snapHoverTimerRef.current !== null) {
                  window.clearTimeout(snapHoverTimerRef.current);
                }
                snapHoverTimerRef.current = window.setTimeout(() => {
                  snapHoverTimerRef.current = null;
                  api.triggerWin11SnapLayouts().catch(() => {});
                }, 520);
              }}
              onMouseLeave={() => {
                if (snapHoverTimerRef.current !== null) {
                  window.clearTimeout(snapHoverTimerRef.current);
                  snapHoverTimerRef.current = null;
                }
              }}
              onContextMenu={(e) => {
                e.preventDefault();
                e.stopPropagation();
                if (snapHoverTimerRef.current !== null) {
                  window.clearTimeout(snapHoverTimerRef.current);
                  snapHoverTimerRef.current = null;
                }
                api.triggerWin11SnapLayouts().catch(() => {});
              }}
              title={
                maximized
                  ? "向下还原（悬停或右键打开 Win11 分屏布局）"
                  : "最大化（悬停或右键打开 Win11 分屏布局）"
              }
              className="flex h-full min-h-[3rem] w-11 items-center justify-center text-slate-500 dark:text-slate-400 hover:bg-slate-200/70 dark:hover:bg-white/10 transition cursor-pointer"
            >
              {maximized ? (
                <RestoreIcon className="h-3.5 w-3.5" />
              ) : (
                <MaxIcon className="h-3 w-3" />
              )}
            </button>
            <button
              onClick={() => appWindow.close()}
              title="关闭"
              className="flex h-full min-h-[3rem] w-11 items-center justify-center text-slate-500 dark:text-slate-400 hover:bg-[#e81123] hover:text-white transition cursor-pointer"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        )}
      </div>
    </header>
  );
};

// ======================== 左侧精简导航栏（带弹簧滑动指示器） ========================

interface SlimNavRailProps {
  activeTab: "dashboard" | "workspace" | "plugins";
  onSelectTab: (tab: "dashboard" | "workspace" | "plugins") => void;
  accountsCount: number;
  abnormalCount: number;
  enabledPluginsCount?: number;
  logsOpen: boolean;
  hasLockPin?: boolean;
  onToggleLogs: () => void;
  onOpenFilter: () => void;
  onExportBundle: (
    kind: "accounts_csv" | "accounts_txt" | "messages_csv" | "audit_zip",
  ) => void;
  onExportEncryptedBackup: () => void;
  onImportEncryptedBackup: () => void;
  onOpenUserGuide: () => void;
  onOpenSettings: () => void;
}

export const SlimNavRail: React.FC<SlimNavRailProps> = ({
  activeTab,
  onSelectTab,
  accountsCount,
  abnormalCount,
  enabledPluginsCount = 0,
  logsOpen,
  hasLockPin = false,
  onToggleLogs,
  onOpenFilter,
  onExportBundle,
  onExportEncryptedBackup,
  onImportEncryptedBackup,
  onOpenUserGuide,
  onOpenSettings,
}) => {
  useLocale();
  const [exportOpen, setExportOpen] = useState(false);
  const exportBtnRef = useRef<HTMLButtonElement | null>(null);
  const exportMenuRef = useRef<HTMLDivElement | null>(null);
  const [exportPos, setExportPos] = useState<{ top: number; left: number }>({
    top: 200,
    left: 80,
  });

  useEffect(() => {
    const close = () => setExportOpen(false);
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") {
        setExportOpen(false);
      }
    };
    window.addEventListener("click", close);
    window.addEventListener("resize", close);
    window.addEventListener("maildesk-app-locked", close);
    window.addEventListener("maildesk-iframe-pointerdown", close);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("resize", close);
      window.removeEventListener("maildesk-app-locked", close);
      window.removeEventListener("maildesk-iframe-pointerdown", close);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  useLayoutEffect(() => {
    if (!exportOpen || !exportBtnRef.current) return;
    const btnRect = exportBtnRef.current.getBoundingClientRect();
    const menuH = exportMenuRef.current?.offsetHeight || 296;
    const pad = 12;
    const clampedTop = Math.max(
      pad,
      Math.min(btnRect.top, window.innerHeight - menuH - pad),
    );
    setExportPos({
      top: clampedTop,
      left: Math.round(btnRect.right + 8),
    });
  }, [exportOpen]);

  const navItems = [
    {
      id: "dashboard" as const,
      label: "工作台概览",
      shortLabel: "概览",
      icon: LayoutDashboard,
      badge: abnormalCount > 0 ? abnormalCount : 0,
      isAlert: true,
    },
    {
      id: "workspace" as const,
      label: "邮箱工作区",
      shortLabel: "邮箱",
      icon: Inbox,
      badge: accountsCount,
      isAlert: false,
    },
    {
      id: "plugins" as const,
      label: "插件中心与插件市场",
      shortLabel: "插件",
      icon: Puzzle,
      badge: enabledPluginsCount,
      isAlert: false,
    },
  ];

  return (
    <aside className="md-chrome-surface md-nav-rail relative z-20 flex w-[4.65rem] shrink-0 flex-col items-center justify-between gap-2 overflow-y-auto overflow-x-hidden [scrollbar-width:none] [&::-webkit-scrollbar]:hidden border-r border-slate-200/80 dark:border-white/[0.07] py-2 select-none">
      <div className="md-nav-rail-group flex flex-col items-center gap-1.5 w-full px-1.5 shrink-0">
        {navItems.map((item) => {
          const Icon = item.icon;
          const active = activeTab === item.id;
          const badgeText = item.badge > 99 ? "99+" : String(item.badge);
          return (
            <motion.button
              key={item.id}
              whileTap={{ scale: 0.93 }}
              onClick={() => onSelectTab(item.id)}
              title={item.label}
              className={`md-nav-rail-primary-btn group relative flex min-h-[2.9rem] w-full min-w-0 flex-col items-center justify-end rounded-xl pt-1.5 pb-1 px-0.5 transition cursor-pointer ${
                active
                  ? "md-text-accent"
                  : "text-slate-500 dark:text-slate-400 hover:text-slate-900 dark:hover:text-white hover:bg-slate-100/80 dark:hover:bg-white/[0.05]"
              }`}
            >
              {active && (
                <>
                  <motion.div
                    layoutId="navRailActivePill"
                    transition={{
                      type: "spring",
                      stiffness: 420,
                      damping: 31,
                      mass: 0.78,
                    }}
                    className="md-active-pill absolute inset-0 rounded-xl border"
                  />
                  <motion.span
                    layoutId="navRailActiveBar"
                    transition={{
                      type: "spring",
                      stiffness: 440,
                      damping: 32,
                      mass: 0.75,
                    }}
                    style={{ backgroundColor: "var(--md-accent)" }}
                    className="absolute -left-1.5 top-2.5 bottom-2.5 w-[3px] rounded-r-full shadow-[0_0_8px_var(--md-accent)]"
                  />
                </>
              )}
              <motion.span
                animate={
                  active
                    ? { scale: 1.06, y: -0.5 }
                    : { scale: 1, y: 0 }
                }
                transition={SPRING_FAST}
                className="relative z-10 flex items-center justify-center"
              >
                <Icon className="h-[1.1rem] w-[1.1rem] shrink-0" />
              </motion.span>
              <span className="md-fs-2xs relative z-10 mt-1 block w-full max-w-full truncate px-0.5 text-center font-semibold leading-tight">
                {item.shortLabel}
              </span>
              {item.badge > 0 && (
                <span
                  style={
                    !item.isAlert && active
                      ? { backgroundColor: "var(--md-accent)" }
                      : undefined
                  }
                  className={`pointer-events-none absolute -top-1 -right-0.5 z-20 inline-flex h-[15px] min-w-[15px] items-center justify-center rounded-full text-[9.5px] font-extrabold leading-none tracking-tight tabular-nums ring-2 ring-[var(--md-chrome-bg)] shadow-2xs ${
                    badgeText.length >= 2 ? "px-[4.5px]" : "px-1"
                  } ${
                    item.isAlert
                      ? "bg-red-500 text-white"
                      : active
                        ? "text-white"
                        : "bg-slate-200 dark:bg-slate-800 text-slate-600 dark:text-slate-200 border border-slate-300/80 dark:border-white/15"
                  }`}
                >
                  {badgeText}
                </span>
              )}
            </motion.button>
          );
        })}

        <div className="my-0.5 h-px w-7 bg-slate-200 dark:bg-white/10" />

        <motion.button
          whileTap={{ scale: 0.92 }}
          onClick={onOpenFilter}
          title="内容筛选与提取导出"
          className="md-nav-rail-btn flex min-h-[2.45rem] w-full min-w-0 overflow-hidden flex-col items-center justify-center rounded-xl py-1 px-0.5 text-slate-500 dark:text-slate-400 hover:bg-slate-100/80 dark:hover:bg-white/[0.05] hover:text-slate-900 dark:hover:text-white transition cursor-pointer"
        >
          <Filter className="h-4 w-4 shrink-0" />
          <span className="md-fs-2xs mt-0.5 block w-full max-w-full truncate px-0.5 text-center">
            筛选
          </span>
        </motion.button>

        {/* 安全导出悬浮卡片（Portal 顶层视口自适应防裁剪） */}
        <div className="relative w-full" onClick={(e) => e.stopPropagation()}>
          <motion.button
            ref={exportBtnRef}
            whileTap={{ scale: 0.92 }}
            onClick={() => setExportOpen((v) => !v)}
            title="安全导出数据与审计报告"
            className={`md-nav-rail-btn flex min-h-[2.45rem] w-full min-w-0 overflow-hidden flex-col items-center justify-center rounded-xl py-1 px-0.5 transition cursor-pointer ${
              exportOpen
                ? "md-active-pill md-text-accent border"
                : "text-slate-500 dark:text-slate-400 hover:bg-slate-100/80 dark:hover:bg-white/[0.05] hover:text-slate-900 dark:hover:text-white"
            }`}
          >
            <Download className="h-4 w-4 shrink-0" />
            <span className="md-fs-2xs mt-0.5 block w-full max-w-full truncate px-0.5 text-center">
              导出
            </span>
          </motion.button>

          {typeof document !== "undefined" &&
            createPortal(
              <AnimatePresence>
                {exportOpen && (
                  <motion.div
                    ref={exportMenuRef}
                    data-no-drag
                    onClick={(e) => e.stopPropagation()}
                    initial={{ opacity: 0, x: -10, y: 2, scale: 0.915 }}
                    animate={{ opacity: 1, x: 0, y: 0, scale: 1 }}
                    exit={{
                      opacity: 0,
                      x: -6,
                      scale: 0.95,
                      transition: TRANSITION_POPOVER_EXIT,
                    }}
                    transition={TRANSITION_POPOVER}
                    style={{
                      top: exportPos.top,
                      left: exportPos.left,
                      transformOrigin: "top left",
                    }}
                    className="md-popover-surface fixed z-[75] w-[16.5rem] max-h-[calc(100vh-1.5rem)] overflow-y-auto rounded-xl border border-slate-200/90 dark:border-white/12 p-1.5 text-xs"
                  >
                    <div className="md-fs-xs px-2.5 py-1 font-bold text-slate-400">
                      跨设备全量加密迁移
                    </div>
                    <button
                      onClick={() => {
                        setExportOpen(false);
                        onExportEncryptedBackup();
                      }}
                      className="md-text-accent flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left font-semibold hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                    >
                      <span>导出加密迁移包 (.mdbak)</span>
                      <ShieldCheck className="h-3.5 w-3.5 shrink-0" />
                    </button>
                    <button
                      onClick={() => {
                        setExportOpen(false);
                        onImportEncryptedBackup();
                      }}
                      className="flex w-full rounded-lg px-2.5 py-1.5 text-left text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                    >
                      从加密迁移包恢复 (.mdbak)
                    </button>
                    <div className="my-1 border-t border-slate-100 dark:border-white/8" />
                    <div className="md-fs-xs px-2.5 py-1 font-bold text-slate-400">
                      明文凭据与结果导出
                    </div>
                    <button
                      onClick={() => {
                        setExportOpen(false);
                        onExportBundle("accounts_txt");
                      }}
                      className="flex w-full rounded-lg px-2.5 py-1.5 text-left font-semibold text-slate-800 dark:text-slate-100 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                    >
                      导出账号明文凭据 TXT (----)
                    </button>
                    <button
                      onClick={() => {
                        setExportOpen(false);
                        onExportBundle("accounts_csv");
                      }}
                      className="flex w-full rounded-lg px-2.5 py-1.5 text-left text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                    >
                      导出账号明文凭据 CSV (全字段)
                    </button>
                    <button
                      onClick={() => {
                        setExportOpen(false);
                        onExportBundle("messages_csv");
                      }}
                      className="flex w-full rounded-lg px-2.5 py-1.5 text-left text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                    >
                      导出收发邮件与提取结果 CSV
                    </button>
                    <div className="my-1 border-t border-slate-100 dark:border-white/8" />
                    <button
                      onClick={() => {
                        setExportOpen(false);
                        onExportBundle("audit_zip");
                      }}
                      className="flex w-full rounded-lg px-2.5 py-1.5 text-left text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                    >
                      导出脱敏审计报告 ZIP
                    </button>
                  </motion.div>
                )}
              </AnimatePresence>,
              document.body,
            )}
        </div>
      </div>

      {/* 底部：使用说明 + 运行日志 + 系统设置 */}
      <div className="md-nav-rail-group flex flex-col items-center gap-1 w-full px-1.5 shrink-0">
        <motion.button
          whileTap={{ scale: 0.92 }}
          onClick={onOpenUserGuide}
          title="使用说明与快捷键指南"
          className="md-nav-rail-btn flex min-h-[2.45rem] w-full min-w-0 overflow-hidden flex-col items-center justify-center rounded-xl py-1 px-0.5 text-slate-500 dark:text-slate-400 hover:bg-slate-100/80 dark:hover:bg-white/[0.05] hover:text-slate-900 dark:hover:text-white transition cursor-pointer"
        >
          <BookOpen className="h-4 w-4 shrink-0" />
          <span className="md-fs-2xs mt-0.5 block w-full max-w-full truncate px-0.5 text-center">
            说明
          </span>
        </motion.button>

        <motion.button
          whileTap={{ scale: 0.92 }}
          onClick={onToggleLogs}
          title={`显示/收起脱敏运行日志 (${modCombo("L", hasLockPin)})`}
          className={`md-nav-rail-btn flex min-h-[2.45rem] w-full min-w-0 overflow-hidden flex-col items-center justify-center rounded-xl py-1 px-0.5 transition cursor-pointer ${
            logsOpen
              ? "bg-emerald-500/15 text-emerald-600 dark:text-emerald-400"
              : "text-slate-500 dark:text-slate-400 hover:bg-slate-100/80 dark:hover:bg-white/[0.05] hover:text-slate-900 dark:hover:text-white"
          }`}
        >
          <Terminal className="h-4 w-4 shrink-0" />
          <span className="md-fs-2xs mt-0.5 block w-full max-w-full truncate px-0.5 text-center">
            日志
          </span>
        </motion.button>

        <motion.button
          whileTap={{ scale: 0.92, rotate: 20 }}
          onClick={onOpenSettings}
          title="系统设置与企业策略"
          className="md-nav-rail-btn flex min-h-[2.45rem] w-full min-w-0 overflow-hidden flex-col items-center justify-center rounded-xl py-1 px-0.5 text-slate-500 dark:text-slate-400 hover:bg-slate-100/80 dark:hover:bg-white/[0.05] hover:text-slate-900 dark:hover:text-white transition cursor-pointer"
        >
          <Settings className="h-4 w-4 shrink-0" />
          <span className="md-fs-2xs mt-0.5 block w-full max-w-full truncate px-0.5 text-center">
            设置
          </span>
        </motion.button>
      </div>
    </aside>
  );
};

/**
 * 锁屏遮罩顶部可拖拽热区与右上角原生最小化 / 最大化 / 关闭窗口控制三键
 */
export const LockScreenTitlebar: React.FC<{ maximized?: boolean }> = ({
  maximized = false,
}) => {
  useLocale();
  const appWindow = getCurrentWindow();
  const snapHoverTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (snapHoverTimerRef.current !== null) {
        window.clearTimeout(snapHoverTimerRef.current);
      }
    };
  }, []);

  const handleDoubleClick = (e: React.MouseEvent) => {
    const tag = (e.target as HTMLElement).closest("button, [data-no-drag]");
    if (tag) return;
    appWindow.toggleMaximize().catch(() => {});
  };

  return (
    <header
      onDoubleClick={handleDoubleClick}
      className="fixed inset-x-0 top-0 z-[222] flex h-10 items-stretch justify-end select-none"
    >
      <div className="flex-1" />
      {!IS_MAC && (
        <div
          data-no-drag
          className="flex shrink-0 self-stretch items-stretch"
        >
          <button
            type="button"
            onClick={() => appWindow.minimize().catch(() => {})}
            title="最小化"
            className="flex w-11 items-center justify-center text-slate-200/85 hover:bg-white/14 hover:text-white transition cursor-pointer"
          >
            <Minus className="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            onClick={() => {
              if (snapHoverTimerRef.current !== null) {
                window.clearTimeout(snapHoverTimerRef.current);
                snapHoverTimerRef.current = null;
              }
              appWindow.toggleMaximize().catch(() => {});
            }}
            onMouseEnter={() => {
              if (snapHoverTimerRef.current !== null) {
                window.clearTimeout(snapHoverTimerRef.current);
              }
              snapHoverTimerRef.current = window.setTimeout(() => {
                snapHoverTimerRef.current = null;
                api.triggerWin11SnapLayouts().catch(() => {});
              }, 520);
            }}
            onMouseLeave={() => {
              if (snapHoverTimerRef.current !== null) {
                window.clearTimeout(snapHoverTimerRef.current);
                snapHoverTimerRef.current = null;
              }
            }}
            onContextMenu={(e) => {
              e.preventDefault();
              e.stopPropagation();
              if (snapHoverTimerRef.current !== null) {
                window.clearTimeout(snapHoverTimerRef.current);
                snapHoverTimerRef.current = null;
              }
              api.triggerWin11SnapLayouts().catch(() => {});
            }}
            title={maximized ? "向下还原" : "最大化"}
            className="flex w-11 items-center justify-center text-slate-200/85 hover:bg-white/14 hover:text-white transition cursor-pointer"
          >
            {maximized ? (
              <RestoreIcon className="h-3.5 w-3.5" />
            ) : (
              <MaxIcon className="h-3 w-3" />
            )}
          </button>
          <button
            type="button"
            onClick={() => appWindow.close().catch(() => {})}
            title="关闭"
            className="flex w-11 items-center justify-center text-slate-200/85 hover:bg-[#e81123] hover:text-white transition cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      )}
    </header>
  );
};
