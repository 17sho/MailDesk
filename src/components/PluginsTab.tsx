import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { createPortal } from "react-dom";
import {
  open as openDialog,
  save as saveDialog,
} from "@tauri-apps/plugin-dialog";
import { AnimatePresence, LayoutGroup, motion } from "framer-motion";
import {
  Bot,
  Check,
  ChevronRight,
  Cloud,
  Copy,
  Database,
  Download,
  ExternalLink,
  Eye,
  EyeOff,
  FileCode2,
  FileText,
  FolderOpen,
  Gamepad2,
  Globe,
  Info,
  Link2,
  Loader2,
  MoreHorizontal,
  Play,
  Plus,
  Puzzle,
  RefreshCw,
  Search,
  Send,
  Shield,
  ShoppingBag,
  SlidersHorizontal,
  Sparkles,
  Star,
  Trash2,
  Upload,
  Wand2,
  X,
} from "lucide-react";
import { api } from "../api";
import { tr, useLocale } from "../i18n/core";
import { executePluginInWorkerSandbox } from "../pluginSandbox";
import type {
  EmailAccount,
  InstalledPluginView,
  MailMessageDetail,
  MailMessageSummary,
  MarketplacePluginItem,
  PluginCategory,
  PluginExecutionOutcome,
  PluginManifest,
  PluginSettingField,
  PluginWorkspaceSnapshot,
} from "../types";
import {
  ModalShell,
  SpotlightCard,
  SPRING_FAST,
  TRANSITION_POPOVER,
  TRANSITION_POPOVER_EXIT,
  UiSelect,
  UiSwitch,
  useDialog,
} from "./UiPrimitives";

const HEX_COLOR_RE = /^#[0-9a-fA-F]{6}$/;

let darkClassObserver: MutationObserver | null = null;
const darkClassListeners = new Set<() => void>();

function getDomIsDarkSnapshot(): boolean {
  return (
    typeof document !== "undefined" &&
    document.documentElement.classList.contains("dark")
  );
}

function subscribeDomDarkClass(onStoreChange: () => void): () => void {
  darkClassListeners.add(onStoreChange);
  if (
    !darkClassObserver &&
    typeof document !== "undefined" &&
    typeof MutationObserver !== "undefined"
  ) {
    darkClassObserver = new MutationObserver(() => {
      darkClassListeners.forEach((cb) => cb());
    });
    darkClassObserver.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["class"],
    });
  }
  return () => {
    darkClassListeners.delete(onStoreChange);
    if (darkClassListeners.size === 0 && darkClassObserver) {
      darkClassObserver.disconnect();
      darkClassObserver = null;
    }
  };
}

function useIsDarkThemeDom(): boolean {
  return useSyncExternalStore(
    subscribeDomDarkClass,
    getDomIsDarkSnapshot,
    () => false,
  );
}

/**
 * 校验插件主题色 `#RRGGBB` 合法性，并在深色主题下对过暗颜色做可见度提亮保护；
 * 非法颜色值一律回退为全局主题强调色 `var(--md-accent)`。
 */
export function resolvePluginAccent(
  accentColor?: string,
  isDarkOverride?: boolean,
): string {
  const raw = (accentColor || "").trim();
  if (!HEX_COLOR_RE.test(raw)) {
    return "var(--md-accent)";
  }
  const r = parseInt(raw.slice(1, 3), 16);
  const g = parseInt(raw.slice(3, 5), 16);
  const b = parseInt(raw.slice(5, 7), 16);
  const isDarkTheme =
    typeof isDarkOverride === "boolean"
      ? isDarkOverride
      : getDomIsDarkSnapshot();

  if (isDarkTheme) {
    const perceivedLum = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
    if (perceivedLum < 0.34) {
      const targetLum = 0.58;
      const mix = Math.min(
        0.76,
        Math.max(0.35, (targetLum - perceivedLum) / (1 - perceivedLum)),
      );
      const nr = Math.round(r + (255 - r) * mix);
      const ng = Math.round(g + (255 - g) * mix);
      const nb = Math.round(b + (255 - b) * mix);
      return `#${nr.toString(16).padStart(2, "0")}${ng
        .toString(16)
        .padStart(2, "0")}${nb.toString(16).padStart(2, "0")}`;
    }
  }

  return raw.toLowerCase();
}

function buildPluginIconChipStyle(
  accentColor?: string,
  alphaHex = "1a",
  isDarkOverride?: boolean,
): React.CSSProperties {
  const safeColor = resolvePluginAccent(accentColor, isDarkOverride);
  return {
    color: safeColor,
    backgroundColor: safeColor.startsWith("#")
      ? `${safeColor}${alphaHex}`
      : "var(--md-accent-soft)",
    borderColor: safeColor.startsWith("#")
      ? `${safeColor}2e`
      : "var(--md-accent-border)",
  };
}

function extractErrorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

export function renderPluginIcon(iconKey: string, className = "h-4.5 w-4.5") {
  switch ((iconKey || "").toLowerCase()) {
    case "gamepad":
      return <Gamepad2 className={className} />;
    case "sparkles":
      return <Sparkles className={className} />;
    case "cloud":
      return <Cloud className={className} />;
    case "globe":
      return <Globe className={className} />;
    case "shopping-bag":
      return <ShoppingBag className={className} />;
    case "send":
      return <Send className={className} />;
    case "bot":
      return <Bot className={className} />;
    case "database":
      return <Database className={className} />;
    case "shield":
      return <Shield className={className} />;
    case "link":
      return <Link2 className={className} />;
    case "file-text":
      return <FileText className={className} />;
    case "wand":
      return <Wand2 className={className} />;
    default:
      return <Puzzle className={className} />;
  }
}

export function categoryDisplayLabel(cat: PluginCategory | string): string {
  switch (cat) {
    case "extractor":
      return "接码提取";
    case "automation":
      return "自动流转";
    case "reader_action":
      return "阅读增强";
    case "batch_tool":
      return "批处理工具";
    default:
      return "通用扩展";
  }
}

function permissionDisplayLabel(perm: string): string {
  switch (perm) {
    case "mail:read":
      return "读取邮件内容";
    case "mail:extract":
      return "写入验证码/链接提取槽";
    case "accounts:read":
      return "读取脱敏账号列表";
    case "network:webhook":
      return "HTTPS 外部推送";
    case "network:icloud":
      return "连接 Apple iCloud 官方接口";
    case "network:cloudflare":
    case "network:worker":
      return "连接自建 Cloudflare Worker 站点";
    case "file:append":
      return "写入插件导出目录";
    case "clipboard:write":
      return "复制结果到剪贴板";
    default:
      return perm;
  }
}

// ======================== 插件运行结果统一展示弹窗（插件中心与邮件阅读器共用） ========================

export const PluginExecutionResultModal: React.FC<{
  pluginName: string;
  pluginIcon?: string;
  accentColor?: string;
  outcome: PluginExecutionOutcome;
  onClose: () => void;
  onToast: (msg: string) => void;
}> = ({
  pluginName,
  pluginIcon = "puzzle",
  accentColor = "#2563eb",
  outcome,
  onClose,
  onToast,
}) => {
  useLocale();
  const isDarkTheme = useIsDarkThemeDom();
  const [copiedAll, setCopiedAll] = useState(false);
  const [copiedIdx, setCopiedIdx] = useState<number | null>(null);
  const copyAllTimerRef = useRef<number | null>(null);
  const copyIdxTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copyAllTimerRef.current !== null) {
        window.clearTimeout(copyAllTimerRef.current);
      }
      if (copyIdxTimerRef.current !== null) {
        window.clearTimeout(copyIdxTimerRef.current);
      }
    };
  }, []);

  const copyPayload =
    outcome.copyText || outcome.markdown || outcome.summary || "";

  const handleCopyAll = async () => {
    if (!copyPayload) return;
    try {
      await api.writeClipboardText(copyPayload, false);
      setCopiedAll(true);
      onToast("已复制插件输出结果");
      if (copyAllTimerRef.current !== null) {
        window.clearTimeout(copyAllTimerRef.current);
      }
      copyAllTimerRef.current = window.setTimeout(() => {
        copyAllTimerRef.current = null;
        setCopiedAll(false);
      }, 1600);
    } catch {
      // ignore
    }
  };

  return (
    <ModalShell onClose={onClose} maxWidthClass="max-w-2xl" zIndexClass="z-[74]">
      <div className="flex items-center justify-between gap-3 border-b border-slate-200/75 dark:border-white/[0.08] px-5 py-3.5">
        <div className="flex items-center gap-2.5 min-w-0">
          <span
            style={buildPluginIconChipStyle(accentColor, "1c", isDarkTheme)}
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl border"
          >
            {renderPluginIcon(pluginIcon, "h-4 w-4")}
          </span>
          <div className="min-w-0">
            <div className="flex items-center gap-2 min-w-0">
              <h3
                data-no-i18n="true"
                className="truncate text-sm font-bold text-slate-900 dark:text-white"
              >
                {outcome.title ? tr(outcome.title) : tr(pluginName)}
              </h3>
              {outcome.badge && (
                <span
                  data-no-i18n="true"
                  className="md-active-pill md-text-accent shrink-0 rounded-full border px-2 py-0.5 text-[11px] font-bold"
                >
                  {tr(outcome.badge)}
                </span>
              )}
            </div>
            <div className="truncate text-[11px] text-slate-400">
              {tr(pluginName)}
            </div>
          </div>
        </div>

        <button
          type="button"
          onClick={onClose}
          className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 transition cursor-pointer"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="max-h-[66vh] overflow-y-auto p-5 space-y-4 text-xs">
        {outcome.summary && (
          <div
            data-no-i18n="true"
            className="rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-50/90 dark:bg-white/[0.035] px-3.5 py-2.5 font-medium text-slate-700 dark:text-slate-200 leading-relaxed"
          >
            {tr(outcome.summary)}
          </div>
        )}

        {outcome.items && outcome.items.length > 0 && (
          <div className="space-y-1.5">
            <div className="flex items-center justify-between px-0.5">
              <span className="font-bold text-slate-600 dark:text-slate-300">
                {`结构化提取明细 (${outcome.items.length})`}
              </span>
              <span className="text-[11px] text-slate-400">
                单击任一条目即可复制
              </span>
            </div>
            <div className="max-h-56 overflow-y-auto rounded-2xl border border-slate-200/80 dark:border-white/10 divide-y divide-slate-100 dark:divide-white/[0.06]">
              {outcome.items.map((it, idx) => (
                <button
                  key={`${it.label}-${idx}`}
                  type="button"
                  onClick={async () => {
                    try {
                      await api.writeClipboardText(it.value, false);
                      setCopiedIdx(idx);
                      onToast(`已复制：${it.value.slice(0, 42)}`);
                      if (copyIdxTimerRef.current !== null) {
                        window.clearTimeout(copyIdxTimerRef.current);
                      }
                      copyIdxTimerRef.current = window.setTimeout(() => {
                        copyIdxTimerRef.current = null;
                        setCopiedIdx(null);
                      }, 1300);
                    } catch {
                      // ignore
                    }
                  }}
                  className="flex w-full items-center justify-between gap-3 px-3.5 py-2 text-left hover:bg-slate-50 dark:hover:bg-white/[0.04] transition cursor-pointer"
                >
                  <div className="flex items-center gap-2 min-w-0">
                    {it.badge && (
                      <span
                        data-no-i18n="true"
                        className="shrink-0 rounded-md border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10px] font-bold text-slate-600 dark:text-slate-300"
                      >
                        {tr(it.badge)}
                      </span>
                    )}
                    <span className="shrink-0 text-slate-400">
                      {tr(it.label)}
                    </span>
                    <span
                      data-no-i18n="true"
                      className="truncate font-mono font-semibold text-slate-800 dark:text-slate-100"
                    >
                      {it.value}
                    </span>
                  </div>
                  <span className="shrink-0 text-slate-400">
                    {copiedIdx === idx ? (
                      <Check className="h-3.5 w-3.5 text-emerald-500" />
                    ) : (
                      <Copy className="h-3.5 w-3.5" />
                    )}
                  </span>
                </button>
              ))}
            </div>
          </div>
        )}

        {outcome.markdown && (
          <div className="space-y-1.5">
            <span className="font-bold text-slate-600 dark:text-slate-300">
              输出详情 / 报告内容
            </span>
            <pre
              data-no-i18n="true"
              className="max-h-72 overflow-auto rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-900/[0.03] dark:bg-black/30 p-3.5 font-mono text-[11.5px] leading-relaxed whitespace-pre-wrap break-words text-slate-800 dark:text-slate-200 select-text"
            >
              {outcome.markdown}
            </pre>
          </div>
        )}
      </div>

      <div className="flex items-center justify-end gap-2 border-t border-slate-200/75 dark:border-white/[0.08] bg-slate-50/60 dark:bg-white/[0.02] px-5 py-3 text-xs">
        <button
          type="button"
          onClick={onClose}
          className="rounded-xl px-3.5 py-1.5 font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/6 transition cursor-pointer"
        >
          关闭
        </button>
        {copyPayload && (
          <motion.button
            type="button"
            whileTap={{ scale: 0.96 }}
            onClick={handleCopyAll}
            className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-4 py-1.5 font-semibold text-white shadow-2xs hover:opacity-92 transition cursor-pointer"
          >
            {copiedAll ? (
              <>
                <Check className="h-3.5 w-3.5" />
                <span>已复制结果</span>
              </>
            ) : (
              <>
                <Copy className="h-3.5 w-3.5" />
                <span>一键复制结果</span>
              </>
            )}
          </motion.button>
        )}
      </div>
    </ModalShell>
  );
};

// ======================== 按需展开：插件详情介绍与权限说明弹窗 ========================

interface PluginDetailState {
  manifest: PluginManifest;
  sourceLabel: string;
  installedPlugin: InstalledPluginView | null;
  marketplaceItem: MarketplacePluginItem | null;
}

const PluginDetailModal: React.FC<{
  detail: PluginDetailState;
  installingId: string | null;
  runningId: string | null;
  togglingIds: Set<string>;
  onInstall: (pluginId: string, pluginName: string) => Promise<boolean>;
  onToggleEnabled: (plugin: InstalledPluginView, next: boolean) => void;
  onRun: (plugin: InstalledPluginView) => Promise<boolean>;
  onConfigure: (plugin: InstalledPluginView) => void;
  onUninstall: (plugin: InstalledPluginView) => Promise<boolean>;
  onClose: () => void;
}> = ({
  detail,
  installingId,
  runningId,
  togglingIds,
  onInstall,
  onToggleEnabled,
  onRun,
  onConfigure,
  onUninstall,
  onClose,
}) => {
  useLocale();
  const isDarkTheme = useIsDarkThemeDom();
  const [uninstalling, setUninstalling] = useState(false);
  const { manifest: m, installedPlugin, marketplaceItem, sourceLabel } = detail;
  const isInstalling = installingId === m.id;
  const isRunning = runningId === m.id;
  const anyGlobalActionBusy =
    Boolean(installingId) || Boolean(runningId) || uninstalling;
  const hasUpdate = Boolean(
    installedPlugin?.hasUpdate || marketplaceItem?.hasUpdate,
  );
  const targetUpdateVer = installedPlugin?.latestVersion || m.version;
  const canRun =
    m.id === "official.cloudflare-temp-mail" ||
    m.id === "official.icloud-hme-suite" ||
    m.category === "batch_tool" ||
    m.category === "reader_action" ||
    m.category === "extractor";

  return (
    <ModalShell
      onClose={anyGlobalActionBusy ? undefined : onClose}
      maxWidthClass="max-w-lg"
      zIndexClass="z-[72]"
    >
      {/* 头部：大图标 + 名称 + 核心元信息 */}
      <div className="flex items-start justify-between gap-3 border-b border-slate-200/75 dark:border-white/[0.08] px-5 py-4">
        <div className="flex items-center gap-3.5 min-w-0">
          <div
            style={buildPluginIconChipStyle(m.accentColor, "1c", isDarkTheme)}
            className="flex h-12 w-12 shrink-0 items-center justify-center rounded-2xl border shadow-2xs"
          >
            {renderPluginIcon(m.icon, "h-6 w-6")}
          </div>
          <div className="min-w-0 space-y-1">
            <div className="flex flex-wrap items-center gap-2">
              <h3 className="truncate text-sm font-extrabold text-slate-900 dark:text-white">
                {tr(m.name)}
              </h3>
              <span className="rounded-md border border-slate-200 dark:border-white/10 px-1.5 py-0.5 font-mono text-[10.5px] text-slate-500 dark:text-slate-400">
                v{installedPlugin ? installedPlugin.manifest.version : m.version}
              </span>
              {m.featured && (
                <span className="inline-flex items-center gap-0.5 rounded-full border border-amber-500/30 bg-amber-500/12 px-2 py-0.5 text-[10.5px] font-bold text-amber-700 dark:text-amber-300">
                  <Star className="h-2.5 w-2.5 fill-current" />
                  <span>精选</span>
                </span>
              )}
            </div>
            <div className="flex flex-wrap items-center gap-1.5 text-[11px] text-slate-400">
              <span>{tr(m.author)}</span>
              <span>·</span>
              <span>{tr(categoryDisplayLabel(m.category))}</span>
              <span>·</span>
              <span>{tr(sourceLabel)}</span>
              {m.downloadsHint > 0 && (
                <>
                  <span>·</span>
                  <span className="inline-flex items-center gap-0.5 tabular-nums">
                    <Download className="h-3 w-3" />
                    {m.downloadsHint.toLocaleString()}
                  </span>
                </>
              )}
            </div>
          </div>
        </div>

        <button
          type="button"
          disabled={anyGlobalActionBusy}
          onClick={onClose}
          className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 disabled:opacity-40 transition cursor-pointer shrink-0"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      {/* 主体：按需阅读的功能介绍、标签与安全权限 */}
      <div className="max-h-[62vh] overflow-y-auto p-5 space-y-4 text-xs">
        {installedPlugin && (
          <div className="flex items-center justify-between gap-3 rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-50/75 dark:bg-white/[0.03] px-3.5 py-2.5">
            <div className="space-y-0.5">
              <div className="font-bold text-slate-800 dark:text-slate-100">
                {installedPlugin.enabled ? "当前已启用" : "当前已停用"}
              </div>
              <div className="font-mono text-[10.5px] text-slate-400">
                {m.id}
                {installedPlugin.runCount > 0
                  ? ` · ${tr(`已运行 ${installedPlugin.runCount} 次`)}`
                  : ""}
              </div>
            </div>
            <UiSwitch
              checked={installedPlugin.enabled}
              disabled={togglingIds.has(m.id)}
              onChange={(next) => onToggleEnabled(installedPlugin, next)}
            />
          </div>
        )}

        <div className="space-y-1.5">
          <div className="font-bold text-slate-700 dark:text-slate-200">
            功能介绍
          </div>
          <p className="rounded-2xl border border-slate-200/75 dark:border-white/[0.08] bg-slate-50/60 dark:bg-white/[0.025] p-3.5 text-xs leading-relaxed text-slate-600 dark:text-slate-300">
            {tr(m.description)}
          </p>
        </div>

        {m.tags.length > 0 && (
          <div className="space-y-1.5">
            <div className="font-bold text-slate-700 dark:text-slate-200">
              适用标签
            </div>
            <div className="flex flex-wrap items-center gap-1.5">
              {m.tags.map((tag) => (
                <span
                  key={tag}
                  className="rounded-lg border border-slate-200/80 dark:border-white/[0.08] bg-slate-100/70 dark:bg-white/[0.04] px-2.5 py-1 text-[11px] font-medium text-slate-600 dark:text-slate-300"
                >
                  {tr(tag)}
                </span>
              ))}
            </div>
          </div>
        )}

        <div className="space-y-1.5">
          <div className="font-bold text-slate-700 dark:text-slate-200">
            安全权限声明
          </div>
          {m.permissions.length === 0 ? (
            <div className="inline-flex items-center gap-1.5 rounded-xl border border-emerald-500/25 bg-emerald-500/10 px-3 py-1.5 text-[11px] font-semibold text-emerald-700 dark:text-emerald-300">
              <Shield className="h-3.5 w-3.5" />
              <span>零外部权限 · 纯本地隔离沙箱运行</span>
            </div>
          ) : (
            <div className="flex flex-wrap items-center gap-1.5">
              {m.permissions.map((perm) => (
                <span
                  key={perm}
                  className="inline-flex items-center gap-1 rounded-lg border border-slate-200/80 dark:border-white/10 bg-white dark:bg-white/[0.03] px-2.5 py-1 text-[11px] text-slate-600 dark:text-slate-300"
                >
                  <Shield className="h-3 w-3 text-slate-400" />
                  <span>{tr(permissionDisplayLabel(perm))}</span>
                </span>
              ))}
            </div>
          )}
        </div>

        {m.homepage && /^https?:\/\//i.test(m.homepage) && (
          <div>
            <button
              type="button"
              onClick={() => api.openExternalUrl(m.homepage).catch(() => {})}
              className="md-text-accent inline-flex items-center gap-1 text-[11px] font-semibold hover:underline cursor-pointer"
            >
              <ExternalLink className="h-3 w-3" />
              <span>访问项目主页</span>
            </button>
          </div>
        )}
      </div>

      {/* 底部操作栏 */}
      <div className="flex flex-wrap items-center justify-between gap-2 border-t border-slate-200/75 dark:border-white/[0.08] bg-slate-50/60 dark:bg-white/[0.02] px-5 py-3 text-xs">
        <div>
          {installedPlugin && (
            <button
              type="button"
              disabled={anyGlobalActionBusy}
              onClick={async () => {
                setUninstalling(true);
                try {
                  const ok = await onUninstall(installedPlugin);
                  if (ok) {
                    onClose();
                  }
                } finally {
                  setUninstalling(false);
                }
              }}
              className="inline-flex items-center gap-1 rounded-xl px-2.5 py-1.5 font-medium text-slate-400 hover:bg-rose-500/10 hover:text-rose-500 disabled:opacity-40 transition cursor-pointer whitespace-nowrap"
            >
              <Trash2 className="h-3.5 w-3.5" />
              <span>卸载插件</span>
            </button>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {installedPlugin && m.settingsSchema.length > 0 && (
            <button
              type="button"
              disabled={anyGlobalActionBusy}
              onClick={() => {
                onClose();
                onConfigure(installedPlugin);
              }}
              className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.05] px-3.5 py-1.5 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/10 disabled:opacity-40 transition cursor-pointer whitespace-nowrap"
            >
              <SlidersHorizontal className="h-3.5 w-3.5" />
              <span>参数配置</span>
            </button>
          )}

          {hasUpdate ? (
            <motion.button
              type="button"
              whileTap={{ scale: 0.96 }}
              disabled={anyGlobalActionBusy}
              onClick={async () => {
                await onInstall(m.id, m.name);
              }}
              className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-4 py-1.5 font-bold text-white shadow-2xs disabled:opacity-50 cursor-pointer whitespace-nowrap"
            >
              {isInstalling ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Download className="h-3.5 w-3.5" />
              )}
              <span>{`升级 v${targetUpdateVer}`}</span>
            </motion.button>
          ) : installedPlugin ? (
            canRun ? (
              <motion.button
                type="button"
                whileTap={{ scale: 0.96 }}
                disabled={anyGlobalActionBusy || !installedPlugin.enabled}
                onClick={async () => {
                  const ok = await onRun(installedPlugin);
                  if (ok) onClose();
                }}
                className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-4 py-1.5 font-bold text-white shadow-2xs disabled:opacity-45 cursor-pointer whitespace-nowrap"
              >
                {isRunning ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Play className="h-3.5 w-3.5 fill-current" />
                )}
                <span>
                  {m.id === "official.cloudflare-temp-mail"
                    ? "打开工作台"
                    : m.id === "official.icloud-hme-suite"
                      ? "打开管理面板"
                      : m.category === "batch_tool"
                        ? "立即运行工具"
                        : m.category === "reader_action"
                          ? "试用沙箱测试"
                          : "立即重扫邮件"}
                </span>
              </motion.button>
            ) : (
              <button
                type="button"
                onClick={onClose}
                className="rounded-xl bg-slate-200/80 dark:bg-white/10 px-4 py-1.5 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-300/70 dark:hover:bg-white/15 transition cursor-pointer whitespace-nowrap"
              >
                完成
              </button>
            )
          ) : (
            <motion.button
              type="button"
              whileTap={{ scale: 0.96 }}
              disabled={anyGlobalActionBusy}
              onClick={async () => {
                const ok = await onInstall(m.id, m.name);
                if (ok) onClose();
              }}
              className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-4 py-1.5 font-bold text-white shadow-2xs disabled:opacity-50 cursor-pointer whitespace-nowrap"
            >
              {isInstalling ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Download className="h-3.5 w-3.5" />
              )}
              <span>一键安装</span>
            </motion.button>
          )}
        </div>
      </div>
    </ModalShell>
  );
};

// ======================== 插件参数配置弹窗 ========================

const PluginSettingsModal: React.FC<{
  plugin: InstalledPluginView;
  onSave: (
    pluginId: string,
    nextSettings: Record<string, unknown>,
  ) => Promise<void>;
  onToast: (msg: string) => void;
  onClose: () => void;
}> = ({ plugin, onSave, onToast, onClose }) => {
  useLocale();
  const isDarkTheme = useIsDarkThemeDom();
  const [draft, setDraft] = useState<Record<string, unknown>>(() => {
    const initial: Record<string, unknown> = { ...plugin.settings };
    for (const field of plugin.manifest.settingsSchema) {
      if (field.fieldType === "number") {
        const current =
          initial[field.key] !== undefined
            ? initial[field.key]
            : field.defaultValue;
        initial[field.key] =
          current === undefined || current === null ? "" : String(current);
      }
    }
    return initial;
  });
  const [saving, setSaving] = useState(false);
  const [revealedPasswords, setRevealedPasswords] = useState<
    Record<string, boolean>
  >({});

  const updateField = (key: string, val: unknown) => {
    setDraft((prev) => ({ ...prev, [key]: val }));
  };

  const handleSubmit = async () => {
    if (saving) return;
    setSaving(true);
    try {
      const normalized: Record<string, unknown> = { ...draft };
      for (const field of plugin.manifest.settingsSchema) {
        if (field.fieldType === "number") {
          const raw = normalized[field.key];
          const fallbackNum =
            typeof field.defaultValue === "number"
              ? field.defaultValue
              : Number(field.defaultValue) || 0;
          if (raw === "" || raw === undefined || raw === null) {
            normalized[field.key] = fallbackNum;
          } else {
            const parsed = Number(String(raw).trim());
            normalized[field.key] = Number.isFinite(parsed)
              ? parsed
              : fallbackNum;
          }
        }
      }
      await onSave(plugin.manifest.id, normalized);
      onClose();
    } catch (e) {
      onToast(extractErrorText(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <ModalShell
      onClose={saving ? undefined : onClose}
      maxWidthClass="max-w-lg"
      zIndexClass="z-[72]"
    >
      <div className="flex items-center justify-between gap-3 border-b border-slate-200/75 dark:border-white/[0.08] px-5 py-3.5">
        <div className="flex items-center gap-2.5 min-w-0">
          <span
            style={buildPluginIconChipStyle(
              plugin.manifest.accentColor,
              "1c",
              isDarkTheme,
            )}
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl border"
          >
            {renderPluginIcon(plugin.manifest.icon, "h-4 w-4")}
          </span>
          <div className="min-w-0">
            <h3 className="truncate text-sm font-bold text-slate-900 dark:text-white">
              {`配置插件 · ${tr(plugin.manifest.name)}`}
            </h3>
            <div className="truncate text-[11px] text-slate-400">
              {`${plugin.manifest.id} · v${plugin.manifest.version}`}
            </div>
          </div>
        </div>
        <button
          type="button"
          disabled={saving}
          onClick={onClose}
          className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 disabled:opacity-40 disabled:cursor-not-allowed transition cursor-pointer"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="max-h-[65vh] overflow-y-auto p-5 space-y-4 text-xs">
        {plugin.manifest.settingsSchema.length === 0 ? (
          <div className="py-6 text-center text-slate-400">
            该插件开箱即用，无需额外配置参数
          </div>
        ) : (
          plugin.manifest.settingsSchema.map((field: PluginSettingField) => {
            const rawVal =
              draft[field.key] !== undefined
                ? draft[field.key]
                : field.defaultValue;

            if (field.fieldType === "boolean") {
              const checked = Boolean(rawVal);
              return (
                <div
                  key={field.key}
                  onClick={() => updateField(field.key, !checked)}
                  className="flex items-center justify-between gap-3 rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-50/70 dark:bg-white/[0.03] p-3.5 cursor-pointer"
                >
                  <div className="min-w-0 space-y-0.5">
                    <div className="font-bold text-slate-800 dark:text-slate-100">
                      {tr(field.label)}
                    </div>
                    {field.description && (
                      <div className="text-[11px] text-slate-500 dark:text-slate-400 leading-relaxed">
                        {tr(field.description)}
                      </div>
                    )}
                  </div>
                  <div onClick={(e) => e.stopPropagation()} className="shrink-0">
                    <UiSwitch
                      checked={checked}
                      onChange={(next) => updateField(field.key, next)}
                    />
                  </div>
                </div>
              );
            }

            if (field.fieldType === "select") {
              return (
                <div key={field.key} className="space-y-1.5">
                  <label className="block font-bold text-slate-800 dark:text-slate-100">
                    {tr(field.label)}
                  </label>
                  {field.description && (
                    <p className="text-[11px] text-slate-500 dark:text-slate-400">
                      {tr(field.description)}
                    </p>
                  )}
                  <UiSelect
                    className="w-full"
                    value={String(rawVal ?? "")}
                    onChange={(v) => updateField(field.key, v)}
                    options={field.options.map((o) => ({
                      value: o.value,
                      label: tr(o.label),
                    }))}
                  />
                </div>
              );
            }

            const isPasswordField = field.fieldType === "password";
            const isRevealed = Boolean(revealedPasswords[field.key]);

            return (
              <div key={field.key} className="space-y-1.5">
                <label className="block font-bold text-slate-800 dark:text-slate-100">
                  {tr(field.label)}
                </label>
                {field.description && (
                  <p className="text-[11px] text-slate-500 dark:text-slate-400">
                    {tr(field.description)}
                  </p>
                )}
                <div className="relative">
                  <input
                    type={isPasswordField && !isRevealed ? "password" : "text"}
                    inputMode={
                      field.fieldType === "number" ? "numeric" : undefined
                    }
                    value={
                      rawVal === undefined || rawVal === null
                        ? ""
                        : String(rawVal)
                    }
                    placeholder={
                      field.placeholder ? tr(field.placeholder) : ""
                    }
                    onChange={(e) => updateField(field.key, e.target.value)}
                    className={`md-input w-full rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-3 py-2 text-xs text-slate-900 dark:text-white ${
                      isPasswordField ? "pr-9" : ""
                    }`}
                  />
                  {isPasswordField && (
                    <button
                      type="button"
                      onClick={() =>
                        setRevealedPasswords((prev) => ({
                          ...prev,
                          [field.key]: !prev[field.key],
                        }))
                      }
                      title={isRevealed ? "隐藏明文" : "查看明文"}
                      className="absolute right-2 top-1/2 -translate-y-1/2 rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/10 hover:text-slate-700 dark:hover:text-slate-200 transition cursor-pointer"
                    >
                      {isRevealed ? (
                        <EyeOff className="h-3.5 w-3.5" />
                      ) : (
                        <Eye className="h-3.5 w-3.5" />
                      )}
                    </button>
                  )}
                </div>
              </div>
            );
          })
        )}
      </div>

      <div className="flex justify-end gap-2 border-t border-slate-200/75 dark:border-white/[0.08] bg-slate-50/60 dark:bg-white/[0.02] px-5 py-3 text-xs">
        <button
          type="button"
          disabled={saving}
          onClick={onClose}
          className="rounded-xl px-3.5 py-1.5 font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/6 disabled:opacity-45 disabled:cursor-not-allowed transition cursor-pointer"
        >
          取消
        </button>
        <motion.button
          type="button"
          whileTap={{ scale: 0.96 }}
          disabled={saving}
          onClick={handleSubmit}
          className="md-accent-gradient rounded-xl px-4 py-1.5 font-semibold text-white shadow-2xs hover:opacity-92 disabled:opacity-45 transition cursor-pointer"
        >
          {saving ? "正在保存…" : "保存配置"}
        </motion.button>
      </div>
    </ModalShell>
  );
};

// ======================== 远程插件市场订阅源管理弹窗 ========================

const RegistrySourcesModal: React.FC<{
  snapshot: PluginWorkspaceSnapshot;
  onUpdated: (next: PluginWorkspaceSnapshot) => void;
  onToast: (msg: string) => void;
  onClose: () => void;
}> = ({ snapshot, onUpdated, onToast, onClose }) => {
  useLocale();
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [removingId, setRemovingId] = useState<string | null>(null);

  const isLocked = busy || removingId !== null;

  const handleAdd = async () => {
    if (!url.trim() || isLocked) return;
    setBusy(true);
    try {
      const next = await api.addPluginRegistrySource(name.trim(), url.trim());
      onUpdated(next);
      setName("");
      setUrl("");
      onToast("已成功订阅并同步远程插件市场源");
    } catch (e) {
      onToast(extractErrorText(e));
    } finally {
      setBusy(false);
    }
  };

  const handleRefreshAll = async () => {
    if (isLocked) return;
    setBusy(true);
    try {
      const next = await api.refreshPluginRegistries();
      onUpdated(next);
      onToast("远程插件市场订阅源已刷新");
    } catch (e) {
      onToast(extractErrorText(e));
    } finally {
      setBusy(false);
    }
  };

  const handleRemoveSource = async (regId: string, regName: string) => {
    if (isLocked) return;
    setRemovingId(regId);
    try {
      const next = await api.removePluginRegistrySource(regId);
      onUpdated(next);
      onToast(`已移除订阅源：${regName}`);
    } catch (e) {
      onToast(extractErrorText(e));
    } finally {
      setRemovingId(null);
    }
  };

  return (
    <ModalShell
      onClose={isLocked ? undefined : onClose}
      maxWidthClass="max-w-xl"
      zIndexClass="z-[72]"
    >
      <div className="flex items-center justify-between gap-3 border-b border-slate-200/75 dark:border-white/[0.08] px-5 py-3.5 shrink-0">
        <div className="flex items-center gap-2">
          <span className="flex h-7 w-7 items-center justify-center rounded-xl bg-[var(--md-accent-soft)] text-[var(--md-accent)]">
            <Globe className="h-4 w-4" />
          </span>
          <h3 className="text-sm font-bold text-slate-900 dark:text-white">
            远程插件市场订阅源
          </h3>
        </div>
        <button
          type="button"
          disabled={isLocked}
          onClick={onClose}
          className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-40 disabled:cursor-not-allowed transition cursor-pointer"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="flex-1 min-h-0 overflow-y-auto p-5 space-y-4 text-xs">
        <div className="rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-50/80 dark:bg-white/[0.03] p-3.5 space-y-2.5">
          <div className="font-bold text-slate-800 dark:text-slate-100">
            添加社区或团队私有插件源 (HTTPS JSON)
          </div>
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
            <input
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="源名称（可选，如团队内网源）"
              className="md-input rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-3 py-1.5 text-xs"
            />
            <input
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              placeholder="https://example.com/maildesk-plugins.json"
              className="md-input sm:col-span-2 rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-3 py-1.5 text-xs font-mono"
            />
          </div>
          <div className="flex items-center justify-between gap-2 pt-1">
            <span className="text-[11px] text-slate-400">
              仅支持公网 HTTPS JSON 清单，自动执行防 SSRF 安全校验
            </span>
            <motion.button
              type="button"
              whileTap={{ scale: 0.96 }}
              disabled={!url.trim() || isLocked}
              onClick={handleAdd}
              className="md-accent-gradient inline-flex shrink-0 items-center gap-1 rounded-xl px-3.5 py-1.5 font-semibold text-white disabled:opacity-45 cursor-pointer"
            >
              {busy ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Plus className="h-3.5 w-3.5" />
              )}
              <span>添加并同步</span>
            </motion.button>
          </div>
        </div>

        <div className="space-y-2">
          <div className="flex items-center justify-between">
            <span className="font-bold text-slate-700 dark:text-slate-200">
              已生效的市场源
            </span>
            {snapshot.registries.length > 0 && (
              <button
                type="button"
                disabled={isLocked}
                onClick={handleRefreshAll}
                className="md-text-accent inline-flex items-center gap-1 font-semibold hover:opacity-80 disabled:opacity-45 disabled:cursor-not-allowed cursor-pointer"
              >
                <RefreshCw
                  className={`h-3 w-3 ${busy ? "animate-spin" : ""}`}
                />
                <span>刷新全部订阅源</span>
              </button>
            )}
          </div>

          <div className="rounded-2xl border border-slate-200/80 dark:border-white/10 divide-y divide-slate-100 dark:divide-white/[0.06]">
            <div className="flex items-center justify-between gap-3 px-3.5 py-2.5">
              <div>
                <div className="font-bold text-slate-800 dark:text-slate-100">
                  MailDesk 官方精选插件市场
                </div>
                <div className="text-[11px] text-slate-400">
                  客户端内置离线加速源 · 官方安全审计签名
                </div>
              </div>
              <span className="shrink-0 rounded-full border border-emerald-500/30 bg-emerald-500/12 px-2.5 py-0.5 text-[11px] font-bold text-emerald-700 dark:text-emerald-300">
                内置常驻
              </span>
            </div>

            {snapshot.registries.map((reg) => {
              const isRemovingThis = removingId === reg.id;
              return (
                <div
                  key={reg.id}
                  className="flex items-center justify-between gap-3 px-3.5 py-2.5"
                >
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span
                        data-no-i18n="true"
                        className="truncate font-bold text-slate-800 dark:text-slate-100"
                      >
                        {reg.name}
                      </span>
                      <span className="shrink-0 rounded-md bg-slate-100 dark:bg-white/10 px-1.5 py-0.5 text-[10.5px] font-semibold text-slate-500 dark:text-slate-300">
                        {`${reg.pluginCount} 款插件`}
                      </span>
                    </div>
                    <div
                      data-no-i18n="true"
                      className="truncate font-mono text-[11px] text-slate-400"
                    >
                      {reg.url}
                    </div>
                    {reg.lastError && (
                      <div
                        data-no-i18n="true"
                        className="truncate text-[11px] text-rose-500"
                      >
                        {reg.lastError}
                      </div>
                    )}
                  </div>

                  <button
                    type="button"
                    disabled={isLocked}
                    onClick={() => handleRemoveSource(reg.id, reg.name)}
                    className="shrink-0 rounded-lg p-1.5 text-slate-400 hover:bg-rose-500/12 hover:text-rose-500 disabled:opacity-40 disabled:cursor-not-allowed transition cursor-pointer"
                    title="移除此订阅源"
                  >
                    {isRemovingThis ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <Trash2 className="h-3.5 w-3.5" />
                    )}
                  </button>
                </div>
              );
            })}
          </div>
        </div>
      </div>
    </ModalShell>
  );
};

// ======================== 极简无文字干扰插件中心与扩展市场 ========================

export interface PluginsTabProps {
  snapshot: PluginWorkspaceSnapshot | null;
  onSnapshotChange: (next: PluginWorkspaceSnapshot) => void;
  accounts: EmailAccount[];
  messages: MailMessageSummary[];
  onReloadWorkspaceAfterRescan: () => Promise<void>;
  onOpenICloudHmeWorkspace?: (plugin: InstalledPluginView) => void;
  onOpenCfTempMailWorkspace?: (plugin: InstalledPluginView) => void;
  onToast: (msg: string) => void;
}

const PluginsTabInner: React.FC<PluginsTabProps> = ({
  snapshot,
  onSnapshotChange,
  accounts,
  messages,
  onReloadWorkspaceAfterRescan,
  onOpenICloudHmeWorkspace,
  onOpenCfTempMailWorkspace,
  onToast,
}) => {
  const locale = useLocale();
  const isDarkTheme = useIsDarkThemeDom();
  const dialog = useDialog();

  const [mainView, setMainView] = useState<"marketplace" | "installed">(
    "marketplace",
  );
  const [categoryFilter, setCategoryFilter] = useState<"all" | PluginCategory>(
    "all",
  );
  const [searchQuery, setSearchQuery] = useState("");
  const [installingId, setInstallingId] = useState<string | null>(null);
  const [runningId, setRunningId] = useState<string | null>(null);
  const [rescanning, setRescanning] = useState(false);
  const [togglingIds, setTogglingIds] = useState<Set<string>>(() => new Set());
  const togglingIdsRef = useRef<Set<string>>(new Set());
  const [importMenuOpen, setImportMenuOpen] = useState(false);
  const [toolsMenuOpen, setToolsMenuOpen] = useState(false);
  const importBtnRef = useRef<HTMLButtonElement | null>(null);
  const importMenuRef = useRef<HTMLDivElement | null>(null);
  const toolsBtnRef = useRef<HTMLButtonElement | null>(null);
  const toolsMenuRef = useRef<HTMLDivElement | null>(null);
  const [importMenuPos, setImportMenuPos] = useState<{
    top?: number;
    bottom?: number;
    left: number;
    placement: "bottom" | "top";
  } | null>(null);
  const [toolsMenuPos, setToolsMenuPos] = useState<{
    top?: number;
    bottom?: number;
    left: number;
    placement: "bottom" | "top";
  } | null>(null);
  const [detailPlugin, setDetailPlugin] = useState<PluginDetailState | null>(
    null,
  );
  const [editingPlugin, setEditingPlugin] =
    useState<InstalledPluginView | null>(null);
  const [registryModalOpen, setRegistryModalOpen] = useState(false);
  const [execResultState, setExecResultState] = useState<{
    pluginName: string;
    pluginIcon: string;
    accentColor: string;
    outcome: PluginExecutionOutcome;
  } | null>(null);

  const computeFixedMenuPos = useCallback(
    (
      btnEl: HTMLElement | null,
      menuEl: HTMLElement | null,
      fallbackHeight: number,
    ) => {
      if (!btnEl) return null;
      const rect = btnEl.getBoundingClientRect();
      const pad = 10;
      const menuW = menuEl?.offsetWidth || 216;
      const menuH = menuEl?.offsetHeight || fallbackHeight;
      const spaceBelow = window.innerHeight - rect.bottom - pad;
      const spaceAbove = rect.top - pad;
      const flipUp = spaceBelow < menuH + 6 && spaceAbove > spaceBelow;
      const left = Math.max(
        pad,
        Math.min(
          rect.right - menuW,
          Math.max(pad, window.innerWidth - menuW - pad),
        ),
      );
      if (flipUp) {
        return {
          bottom: Math.max(pad, window.innerHeight - rect.top + 6),
          left,
          placement: "top" as const,
        };
      }
      return {
        top: Math.max(pad, rect.bottom + 6),
        left,
        placement: "bottom" as const,
      };
    },
    [],
  );

  useLayoutEffect(() => {
    if (!importMenuOpen) {
      setImportMenuPos(null);
      return;
    }
    const sync = () => {
      const next = computeFixedMenuPos(
        importBtnRef.current,
        importMenuRef.current,
        104,
      );
      if (next) setImportMenuPos(next);
    };
    sync();
    const el = importMenuRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(sync);
    ro.observe(el);
    return () => ro.disconnect();
  }, [computeFixedMenuPos, importMenuOpen]);

  useLayoutEffect(() => {
    if (!toolsMenuOpen) {
      setToolsMenuPos(null);
      return;
    }
    const sync = () => {
      const next = computeFixedMenuPos(
        toolsBtnRef.current,
        toolsMenuRef.current,
        228,
      );
      if (next) setToolsMenuPos(next);
    };
    sync();
    const el = toolsMenuRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(sync);
    ro.observe(el);
    return () => ro.disconnect();
  }, [computeFixedMenuPos, toolsMenuOpen]);

  useEffect(() => {
    if (!importMenuOpen && !toolsMenuOpen) return;
    const closeMenus = () => {
      setImportMenuOpen(false);
      setToolsMenuOpen(false);
    };
    const onPointerDown = (ev: MouseEvent) => {
      const t = ev.target as Node | null;
      if (!t) return;
      if (
        importBtnRef.current?.contains(t) ||
        importMenuRef.current?.contains(t) ||
        toolsBtnRef.current?.contains(t) ||
        toolsMenuRef.current?.contains(t)
      ) {
        return;
      }
      closeMenus();
    };
    const onKeyCapture = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") {
        ev.preventDefault();
        ev.stopPropagation();
        ev.stopImmediatePropagation();
        closeMenus();
      }
    };
    const onScrollCapture = (ev: Event) => {
      const t = ev.target as Node | null;
      if (
        t &&
        (importMenuRef.current?.contains(t) ||
          toolsMenuRef.current?.contains(t))
      ) {
        return;
      }
      closeMenus();
    };
    window.addEventListener("mousedown", onPointerDown, true);
    window.addEventListener("keydown", onKeyCapture, true);
    window.addEventListener("resize", closeMenus);
    window.addEventListener("scroll", onScrollCapture, true);
    window.addEventListener("maildesk-app-locked", closeMenus);
    window.addEventListener("maildesk-iframe-pointerdown", closeMenus);
    return () => {
      window.removeEventListener("mousedown", onPointerDown, true);
      window.removeEventListener("keydown", onKeyCapture, true);
      window.removeEventListener("resize", closeMenus);
      window.removeEventListener("scroll", onScrollCapture, true);
      window.removeEventListener("maildesk-app-locked", closeMenus);
      window.removeEventListener("maildesk-iframe-pointerdown", closeMenus);
    };
  }, [importMenuOpen, toolsMenuOpen]);

  const installedList = snapshot?.installed ?? [];
  const marketplaceList = snapshot?.marketplace ?? [];

  const normalizedQuery = searchQuery.trim().toLowerCase();

  const filteredMarketplace = useMemo(() => {
    return marketplaceList.filter((item) => {
      if (
        categoryFilter !== "all" &&
        item.manifest.category !== categoryFilter
      ) {
        return false;
      }
      if (!normalizedQuery) return true;
      const catLabel = categoryDisplayLabel(item.manifest.category);
      const hay = [
        item.manifest.name,
        tr(item.manifest.name),
        item.manifest.id,
        item.manifest.description,
        tr(item.manifest.description),
        item.manifest.author,
        tr(item.manifest.author),
        item.sourceLabel,
        tr(item.sourceLabel),
        catLabel,
        tr(catLabel),
        ...item.manifest.tags,
        ...item.manifest.tags.map((t) => tr(t)),
      ]
        .join(" ")
        .toLowerCase();
      return hay.includes(normalizedQuery);
    });
  }, [marketplaceList, categoryFilter, locale, normalizedQuery]);

  const filteredInstalled = useMemo(() => {
    return installedList.filter((item) => {
      if (
        categoryFilter !== "all" &&
        item.manifest.category !== categoryFilter
      ) {
        return false;
      }
      if (!normalizedQuery) return true;
      const catLabel = categoryDisplayLabel(item.manifest.category);
      const hay = [
        item.manifest.name,
        tr(item.manifest.name),
        item.manifest.id,
        item.manifest.description,
        tr(item.manifest.description),
        item.manifest.author,
        tr(item.manifest.author),
        item.sourceLabel,
        tr(item.sourceLabel),
        catLabel,
        tr(catLabel),
        ...item.manifest.tags,
        ...item.manifest.tags.map((t) => tr(t)),
      ]
        .join(" ")
        .toLowerCase();
      return hay.includes(normalizedQuery);
    });
  }, [installedList, categoryFilter, locale, normalizedQuery]);

  // 同步详情弹窗中的实时安装/开关状态
  const activeDetailState = useMemo<PluginDetailState | null>(() => {
    if (!detailPlugin) return null;
    const pid = detailPlugin.manifest.id;
    const liveInst =
      installedList.find((x) => x.manifest.id === pid) ?? null;
    const liveMkt =
      marketplaceList.find((x) => x.manifest.id === pid) ?? null;
    return {
      manifest: liveInst?.manifest ?? liveMkt?.manifest ?? detailPlugin.manifest,
      sourceLabel:
        liveInst?.sourceLabel ??
        liveMkt?.sourceLabel ??
        detailPlugin.sourceLabel,
      installedPlugin: liveInst,
      marketplaceItem: liveMkt,
    };
  }, [detailPlugin, installedList, marketplaceList]);

  const handleInstall = useCallback(
    async (pluginId: string, pluginName: string): Promise<boolean> => {
      if (installingId || runningId) return false;
      setInstallingId(pluginId);
      try {
        const next = await api.installMarketplacePlugin(pluginId);
        onSnapshotChange(next);
        onToast(`✨ 已安装并启用插件「${tr(pluginName)}」`);
        if (
          pluginId === "official.icloud-hme-suite" &&
          onOpenICloudHmeWorkspace
        ) {
          const installedItem = next.installed.find(
            (p) => p.manifest.id === "official.icloud-hme-suite",
          );
          if (installedItem && installedItem.enabled) {
            onOpenICloudHmeWorkspace(installedItem);
          }
        }
        if (
          pluginId === "official.cloudflare-temp-mail" &&
          onOpenCfTempMailWorkspace
        ) {
          const installedItem = next.installed.find(
            (p) => p.manifest.id === "official.cloudflare-temp-mail",
          );
          if (installedItem && installedItem.enabled) {
            onOpenCfTempMailWorkspace(installedItem);
          }
        }
        return true;
      } catch (e) {
        onToast(`安装插件失败：${extractErrorText(e)}`);
        return false;
      } finally {
        setInstallingId(null);
      }
    },
    [
      installingId,
      onOpenCfTempMailWorkspace,
      onOpenICloudHmeWorkspace,
      onSnapshotChange,
      onToast,
      runningId,
    ],
  );

  const handleToggleEnabled = useCallback(
    async (plugin: InstalledPluginView, nextEnabled: boolean) => {
      const pid = plugin.manifest.id;
      if (togglingIdsRef.current.has(pid)) return;
      togglingIdsRef.current.add(pid);
      setTogglingIds(new Set(togglingIdsRef.current));
      try {
        const next = await api.toggleInstalledPlugin(pid, nextEnabled);
        onSnapshotChange(next);
        const localizedName = tr(plugin.manifest.name);
        onToast(
          nextEnabled
            ? `已启用插件「${localizedName}」`
            : `已停用插件「${localizedName}」`,
        );
      } catch (e) {
        onToast(extractErrorText(e));
      } finally {
        togglingIdsRef.current.delete(pid);
        setTogglingIds(new Set(togglingIdsRef.current));
      }
    },
    [onSnapshotChange, onToast],
  );

  const handleUninstall = useCallback(
    async (plugin: InstalledPluginView): Promise<boolean> => {
      const localizedName = tr(plugin.manifest.name);
      const ok = await dialog.confirm({
        title: "卸载插件",
        message: `确认卸载插件「${localizedName}」(${plugin.manifest.id}) 吗？`,
        confirmLabel: "确认卸载",
        danger: true,
      });
      if (!ok) return false;
      try {
        const next = await api.uninstallPlugin(plugin.manifest.id);
        onSnapshotChange(next);
        onToast(`已卸载插件「${localizedName}」`);
        return true;
      } catch (e) {
        onToast(extractErrorText(e));
        return false;
      }
    },
    [dialog, onSnapshotChange, onToast],
  );

  const handleImportFile = useCallback(async () => {
    const picked = await openDialog({
      multiple: false,
      filters: [
        {
          name: tr("MailDesk 插件包 (.zip / .js / .json)"),
          extensions: ["zip", "js", "mjs", "json"],
        },
      ],
    });
    if (!picked || Array.isArray(picked)) return;
    try {
      const [importedName, next] = await api.importLocalPlugin(picked);
      onSnapshotChange(next);
      setMainView("installed");
      onToast(`🎉 已成功导入并启用本地插件「${tr(importedName)}」`);
    } catch (e) {
      onToast(`导入插件失败：${extractErrorText(e)}`);
    }
  }, [onSnapshotChange, onToast]);

  const handleImportFolder = useCallback(async () => {
    const picked = await openDialog({
      directory: true,
      multiple: false,
    });
    if (!picked || Array.isArray(picked)) return;
    try {
      const [importedName, next] = await api.importLocalPlugin(picked);
      onSnapshotChange(next);
      setMainView("installed");
      onToast(`🎉 已从文件夹导入并启用插件「${tr(importedName)}」`);
    } catch (e) {
      onToast(`导入插件目录失败：${extractErrorText(e)}`);
    }
  }, [onSnapshotChange, onToast]);

  const handleExportStarterTemplate = useCallback(async () => {
    const target = await saveDialog({
      defaultPath: "maildesk-plugin-starter.zip",
      filters: [{ name: "ZIP", extensions: ["zip"] }],
    });
    if (!target) return;
    try {
      await api.exportPluginStarterTemplate(target);
      onToast(`已导出插件开发脚手架模板至 ${target}`);
    } catch (e) {
      onToast(`导出开发模板失败：${extractErrorText(e)}`);
    }
  }, [onToast]);

  const handleRescanHistoricalMail = useCallback(async () => {
    if (rescanning) return;
    setRescanning(true);
    try {
      const updated = await api.rescanMessagesWithPlugins();
      await onReloadWorkspaceAfterRescan();
      onToast(
        updated > 0
          ? `✅ 已应用提取器插件重扫历史邮件，新增/优化 ${updated} 封邮件的提取结果`
          : "已完成全库邮件扫描（当前没有需要更新的提取记录）",
      );
    } catch (e) {
      onToast(`重扫邮件失败：${extractErrorText(e)}`);
    } finally {
      setRescanning(false);
    }
  }, [onReloadWorkspaceAfterRescan, onToast, rescanning]);

  const handleRunPluginNow = useCallback(
    async (plugin: InstalledPluginView): Promise<boolean> => {
      if (runningId || installingId || !plugin.enabled) return false;
      if (plugin.manifest.id === "official.icloud-hme-suite") {
        if (onOpenICloudHmeWorkspace) {
          onOpenICloudHmeWorkspace(plugin);
          return true;
        }
        return false;
      }
      if (plugin.manifest.id === "official.cloudflare-temp-mail") {
        if (onOpenCfTempMailWorkspace) {
          onOpenCfTempMailWorkspace(plugin);
          return true;
        }
        return false;
      }
      if (plugin.manifest.category === "extractor") {
        await handleRescanHistoricalMail();
        return true;
      }
      if (plugin.manifest.category === "automation") {
        setEditingPlugin(plugin);
        return true;
      }

      setRunningId(plugin.manifest.id);
      try {
        let sampleDetail: MailMessageDetail | null = null;
        if (plugin.manifest.category === "reader_action") {
          const latestMsg = messages[0];
          if (latestMsg) {
            sampleDetail = await api
              .getMessageDetail(latestMsg.messageId, false)
              .catch(() => null);
          }
          if (!sampleDetail) {
            sampleDetail = {
              summary: {
                messageId: 0,
                accountId: 0,
                accountEmail: "demo@maildesk.local",
                providerMessageId: "<demo@maildesk.local>",
                transportId: "0",
                folder: "INBOX",
                subject: "示例测试邮件 · Order ORD-20268899 Confirmation",
                sender: "noreply@example.com",
                senderName: "Example Service",
                senderDisplay: "Example Service <noreply@example.com>",
                recipients: ["demo@maildesk.local"],
                catchAllRecipient: "",
                receivedAt: new Date().toISOString(),
                matchedValues: ["860939"],
                actionLinks: [
                  "https://example.com/verify?utm_source=email&code=860939",
                ],
                hasHtml: false,
                attachmentCount: 0,
                emlPath: "",
                createdAt: new Date().toISOString(),
                isRead: true,
                isStarred: false,
                note: "",
              },
              textBody:
                "您好！您的示例验证码为 860939，测试订单编号 ORD-20268899，序列号 ABCD-EFGH-JKLM-NPQR。\n点击确认：https://example.com/verify?utm_source=email&code=860939",
              sanitizedWebHtml: "",
              usesHtml: false,
              remoteImageUrls: [],
              attachments: [],
            };
          }
        }

        const outcome = await executePluginInWorkerSandbox({
          plugin,
          message: sampleDetail,
          accounts,
          messages,
        });
        const refreshed = await api.getPluginWorkspace().catch(() => null);
        if (refreshed) onSnapshotChange(refreshed);

        setExecResultState({
          pluginName: plugin.manifest.name,
          pluginIcon: plugin.manifest.icon,
          accentColor: resolvePluginAccent(plugin.manifest.accentColor),
          outcome,
        });
        return true;
      } catch (e) {
        onToast(`插件执行失败：${extractErrorText(e)}`);
        return false;
      } finally {
        setRunningId(null);
      }
    },
    [
      accounts,
      handleRescanHistoricalMail,
      installingId,
      messages,
      onOpenCfTempMailWorkspace,
      onOpenICloudHmeWorkspace,
      onSnapshotChange,
      onToast,
      runningId,
    ],
  );

  const categoryTabs: Array<{ id: "all" | PluginCategory; label: string }> = [
    { id: "all", label: "全部" },
    { id: "extractor", label: "接码提取" },
    { id: "automation", label: "自动流转" },
    { id: "reader_action", label: "阅读增强" },
    { id: "batch_tool", label: "批处理工具" },
  ];

  return (
    <div className="md-ambient-bg flex h-full w-full flex-col overflow-hidden">
      {/* 顶部一体化极简导航与工具条（零说明段落堆砌，低频工具全部收纳进「更多」菜单） */}
      <div className="shrink-0 border-b border-slate-200/70 dark:border-white/[0.06] px-5 pt-3.5 pb-2.5 space-y-2.5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          {/* 左侧：标题 + 市场/已装分段切换 */}
          <div className="flex flex-wrap items-center gap-3">
            <h1 className="text-base font-extrabold tracking-tight text-slate-900 dark:text-white">
              插件中心
            </h1>

            <div className="inline-flex items-center rounded-xl border border-slate-200/80 dark:border-white/10 bg-slate-100/85 dark:bg-white/[0.04] p-0.5">
              {(
                [
                  {
                    id: "marketplace" as const,
                    label: "插件市场",
                    count: marketplaceList.length,
                  },
                  {
                    id: "installed" as const,
                    label: "已安装",
                    count: installedList.length,
                  },
                ] as const
              ).map((tab) => {
                const active = mainView === tab.id;
                return (
                  <button
                    key={tab.id}
                    type="button"
                    onClick={() => setMainView(tab.id)}
                    className={`relative inline-flex items-center gap-1.5 rounded-[10px] px-3 py-1 text-xs font-bold transition cursor-pointer ${
                      active
                        ? "text-slate-900 dark:text-white"
                        : "text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
                    }`}
                  >
                    {active && (
                      <motion.span
                        layoutId="pluginsMainSwitchPill"
                        transition={SPRING_FAST}
                        className="absolute inset-0 rounded-[10px] bg-white dark:bg-white/[0.12] shadow-2xs"
                      />
                    )}
                    <span className="relative z-10">{tab.label}</span>
                    <span
                      className={`relative z-10 rounded-full px-1.5 py-0.2 text-[10px] tabular-nums ${
                        active
                          ? "md-active-pill md-text-accent"
                          : "bg-slate-200/75 dark:bg-white/10 text-slate-500 dark:text-slate-400"
                      }`}
                    >
                      {tab.count}
                    </span>
                  </button>
                );
              })}
            </div>
          </div>

          {/* 右侧：搜索框 + 导入插件 + 收纳式更多菜单 */}
          <div className="flex items-center gap-2 flex-1 sm:flex-initial justify-end">
            <div className="relative w-full sm:w-56 md:w-64">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
              <input
                data-md-primary-search
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="搜索插件…"
                className="md-input w-full rounded-xl border border-slate-200/85 dark:border-white/10 bg-white/90 dark:bg-white/[0.04] pl-8 pr-7 py-1.5 text-xs text-slate-800 dark:text-slate-100"
              />
              {searchQuery && (
                <button
                  type="button"
                  onClick={() => setSearchQuery("")}
                  className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-0.5 text-slate-400 hover:text-slate-700 cursor-pointer"
                >
                  <X className="h-3 w-3" />
                </button>
              )}
            </div>

            {/* 导入本地插件（Portal 顶层视口自适应定位防矮窗裁切） */}
            <div
              className="relative shrink-0"
              onClick={(e) => e.stopPropagation()}
            >
              <motion.button
                ref={importBtnRef}
                type="button"
                whileTap={{ scale: 0.96 }}
                onClick={() => {
                  setToolsMenuOpen(false);
                  setImportMenuOpen((v) => !v);
                }}
                className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-3 py-1.5 text-xs font-bold text-white shadow-2xs hover:opacity-92 transition cursor-pointer whitespace-nowrap"
              >
                <Plus className="h-3.5 w-3.5" />
                <span>导入插件</span>
              </motion.button>

              {typeof document !== "undefined" &&
                createPortal(
                  <AnimatePresence>
                    {importMenuOpen && importMenuPos && (
                      <motion.div
                        ref={importMenuRef}
                        data-no-drag
                        initial={{
                          opacity: 0,
                          y: importMenuPos.placement === "bottom" ? 6 : -6,
                          scale: 0.94,
                        }}
                        animate={{ opacity: 1, y: 0, scale: 1 }}
                        exit={{
                          opacity: 0,
                          y: importMenuPos.placement === "bottom" ? 4 : -4,
                          scale: 0.96,
                          transition: TRANSITION_POPOVER_EXIT,
                        }}
                        transition={TRANSITION_POPOVER}
                        style={{
                          position: "fixed",
                          top: importMenuPos.top,
                          bottom: importMenuPos.bottom,
                          left: importMenuPos.left,
                          transformOrigin:
                            importMenuPos.placement === "bottom"
                              ? "top right"
                              : "bottom right",
                          zIndex: 120,
                        }}
                        onMouseDown={(e) => e.stopPropagation()}
                        onClick={(e) => e.stopPropagation()}
                        className="md-popover-surface w-max min-w-[13rem] max-w-[min(20rem,calc(100vw-20px))] max-h-[calc(100vh-20px)] overflow-y-auto rounded-2xl border border-slate-200/90 dark:border-white/14 p-1.5 text-xs shadow-xl"
                      >
                        <button
                          type="button"
                          onClick={() => {
                            setImportMenuOpen(false);
                            handleImportFile();
                          }}
                          className="flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100/90 dark:hover:bg-white/[0.07] transition cursor-pointer whitespace-nowrap"
                        >
                          <Upload className="h-3.5 w-3.5 shrink-0 text-[var(--md-accent)]" />
                          <span>导入插件包 (.zip / .js)</span>
                        </button>
                        <button
                          type="button"
                          onClick={() => {
                            setImportMenuOpen(false);
                            handleImportFolder();
                          }}
                          className="flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100/90 dark:hover:bg-white/[0.07] transition cursor-pointer whitespace-nowrap"
                        >
                          <FolderOpen className="h-3.5 w-3.5 shrink-0 text-amber-500" />
                          <span>导入本地插件文件夹</span>
                        </button>
                      </motion.div>
                    )}
                  </AnimatePresence>,
                  document.body,
                )}
            </div>

            {/* 低频维护与开发者菜单收纳按钮（Portal 顶层视口自适应定位防矮窗裁切） */}
            <div
              className="relative shrink-0"
              onClick={(e) => e.stopPropagation()}
            >
              <button
                ref={toolsBtnRef}
                type="button"
                title="订阅源与开发者工具"
                onClick={() => {
                  setImportMenuOpen(false);
                  setToolsMenuOpen((v) => !v);
                }}
                className="inline-flex items-center justify-center rounded-xl border border-slate-200/85 dark:border-white/10 bg-white/85 dark:bg-white/[0.04] p-1.5 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
              >
                <MoreHorizontal className="h-4 w-4" />
              </button>

              {typeof document !== "undefined" &&
                createPortal(
                  <AnimatePresence>
                    {toolsMenuOpen && toolsMenuPos && (
                      <motion.div
                        ref={toolsMenuRef}
                        data-no-drag
                        initial={{
                          opacity: 0,
                          y: toolsMenuPos.placement === "bottom" ? 6 : -6,
                          scale: 0.94,
                        }}
                        animate={{ opacity: 1, y: 0, scale: 1 }}
                        exit={{
                          opacity: 0,
                          y: toolsMenuPos.placement === "bottom" ? 4 : -4,
                          scale: 0.96,
                          transition: TRANSITION_POPOVER_EXIT,
                        }}
                        transition={TRANSITION_POPOVER}
                        style={{
                          position: "fixed",
                          top: toolsMenuPos.top,
                          bottom: toolsMenuPos.bottom,
                          left: toolsMenuPos.left,
                          transformOrigin:
                            toolsMenuPos.placement === "bottom"
                              ? "top right"
                              : "bottom right",
                          zIndex: 120,
                        }}
                        onMouseDown={(e) => e.stopPropagation()}
                        onClick={(e) => e.stopPropagation()}
                        className="md-popover-surface w-max min-w-[13rem] max-w-[min(20rem,calc(100vw-20px))] max-h-[calc(100vh-20px)] overflow-y-auto rounded-2xl border border-slate-200/90 dark:border-white/14 p-1.5 text-xs shadow-xl space-y-0.5"
                      >
                        <button
                          type="button"
                          onClick={() => {
                            setToolsMenuOpen(false);
                            setRegistryModalOpen(true);
                          }}
                          className="flex w-full items-center justify-between gap-2 rounded-xl px-3 py-2 text-left font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100/90 dark:hover:bg-white/[0.07] transition cursor-pointer whitespace-nowrap"
                        >
                          <span className="inline-flex items-center gap-2">
                            <Globe className="h-3.5 w-3.5 shrink-0 text-sky-500" />
                            <span>市场订阅源</span>
                          </span>
                          {(snapshot?.registries.length ?? 0) > 0 && (
                            <span className="rounded-full bg-[var(--md-accent-soft)] px-1.5 py-0.2 text-[10px] font-bold text-[var(--md-accent)]">
                              {snapshot?.registries.length}
                            </span>
                          )}
                        </button>

                        <button
                          type="button"
                          disabled={rescanning}
                          onClick={() => {
                            setToolsMenuOpen(false);
                            handleRescanHistoricalMail();
                          }}
                          className="flex w-full items-center gap-2 rounded-xl px-3 py-2 text-left font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100/90 dark:hover:bg-white/[0.07] disabled:opacity-45 transition cursor-pointer whitespace-nowrap"
                        >
                          <RefreshCw
                            className={`h-3.5 w-3.5 shrink-0 text-[var(--md-accent)] ${
                              rescanning ? "animate-spin" : ""
                            }`}
                          />
                          <span>重扫历史邮件</span>
                        </button>

                        <div className="my-1 border-t border-slate-100 dark:border-white/8" />

                        <button
                          type="button"
                          onClick={() => {
                            setToolsMenuOpen(false);
                            api.openPluginsDirectory(false).catch(() => {});
                          }}
                          className="flex w-full items-center gap-2 rounded-xl px-3 py-2 text-left font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100/90 dark:hover:bg-white/[0.07] transition cursor-pointer whitespace-nowrap"
                        >
                          <FolderOpen className="h-3.5 w-3.5 shrink-0 text-amber-500" />
                          <span>打开本地插件目录</span>
                        </button>

                        <button
                          type="button"
                          onClick={() => {
                            setToolsMenuOpen(false);
                            api.openPluginsDirectory(true).catch(() => {});
                          }}
                          className="flex w-full items-center gap-2 rounded-xl px-3 py-2 text-left font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100/90 dark:hover:bg-white/[0.07] transition cursor-pointer whitespace-nowrap"
                        >
                          <FolderOpen className="h-3.5 w-3.5 shrink-0 text-emerald-500" />
                          <span>打开流水导出目录</span>
                        </button>

                        <button
                          type="button"
                          onClick={() => {
                            setToolsMenuOpen(false);
                            handleExportStarterTemplate();
                          }}
                          className="flex w-full items-center gap-2 rounded-xl px-3 py-2 text-left font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100/90 dark:hover:bg-white/[0.07] transition cursor-pointer whitespace-nowrap"
                        >
                          <FileCode2 className="h-3.5 w-3.5 shrink-0 text-indigo-500" />
                          <span>导出开发模板 (.zip)</span>
                        </button>
                      </motion.div>
                    )}
                  </AnimatePresence>,
                  document.body,
                )}
            </div>
          </div>
        </div>

        {/* 轻量分类胶囊条 + 右侧简洁交互提示 */}
        <div className="flex items-center justify-between gap-2">
          <LayoutGroup id="plugins-cat-filter">
            <div className="flex flex-wrap items-center gap-1">
              {categoryTabs.map((cat) => {
                const active = categoryFilter === cat.id;
                return (
                  <button
                    key={cat.id}
                    type="button"
                    onClick={() => setCategoryFilter(cat.id)}
                    className={`relative rounded-xl px-3 py-1 text-xs font-semibold transition cursor-pointer ${
                      active
                        ? "md-text-accent"
                        : "text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
                    }`}
                  >
                    {active && (
                      <motion.span
                        layoutId="pluginsCategoryActivePill"
                        transition={SPRING_FAST}
                        className="md-active-pill absolute inset-0 rounded-xl border"
                      />
                    )}
                    <span className="relative z-10">{cat.label}</span>
                  </button>
                );
              })}
            </div>
          </LayoutGroup>

          <span className="hidden md:inline-flex items-center gap-1 text-[11px] text-slate-400 select-none">
            <Info className="h-3 w-3" />
            <span>点击卡片查看详情介绍</span>
          </span>
        </div>
      </div>

      {/* 主体：清爽图标化卡片网格（长文字介绍默认全部隐藏，点击卡片按需展开） */}
      <div className="flex-1 overflow-y-auto px-5 py-4">
        <AnimatePresence mode="wait" initial={false}>
          {mainView === "marketplace" ? (
            <motion.div
              key="plugins-view-marketplace"
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4 }}
              transition={{ duration: 0.14, ease: [0.22, 1, 0.36, 1] }}
            >
              {filteredMarketplace.length === 0 ? (
                <div className="md-card flex flex-col items-center justify-center rounded-3xl border py-16 text-center">
                  <Puzzle className="h-9 w-9 text-slate-300 dark:text-slate-600 mb-2.5" />
                  <div className="text-sm font-bold text-slate-700 dark:text-slate-200">
                    未找到匹配的插件
                  </div>
                </div>
              ) : (
                <div className="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4 gap-3">
                  {filteredMarketplace.map((item) => {
                    const m = item.manifest;
                    const isBusy = installingId === m.id;
                    const matchingInstalled =
                      installedList.find((x) => x.manifest.id === m.id) ?? null;

                    return (
                      <SpotlightCard
                        key={m.id}
                        onClick={() =>
                          setDetailPlugin({
                            manifest: m,
                            sourceLabel: item.sourceLabel,
                            installedPlugin: matchingInstalled,
                            marketplaceItem: item,
                          })
                        }
                        className="group flex flex-wrap items-center justify-between gap-3 rounded-2xl border p-3.5 hover:border-[var(--md-accent-border)] transition cursor-pointer"
                      >
                        {/* 左侧：大图标 + 名称 + 单行轻量分类标签 */}
                        <div className="flex items-center gap-3 min-w-0 flex-1">
                          <div
                            style={buildPluginIconChipStyle(
                              m.accentColor,
                              "18",
                              isDarkTheme,
                            )}
                            className="flex h-11 w-11 shrink-0 items-center justify-center rounded-2xl border shadow-2xs transition-transform duration-200 group-hover:scale-[1.04]"
                          >
                            {renderPluginIcon(m.icon, "h-5 w-5")}
                          </div>

                          <div className="min-w-0 flex-1 space-y-1">
                            <div className="flex items-center gap-1.5 min-w-0">
                              <h3 className="truncate md-fs-sm font-bold text-slate-900 dark:text-white">
                                {tr(m.name)}
                              </h3>
                              {m.featured && (
                                <span
                                  title="官方精选"
                                  className="inline-flex shrink-0"
                                >
                                  <Star className="h-3 w-3 fill-amber-400 text-amber-400" />
                                </span>
                              )}
                            </div>

                            <div className="flex flex-wrap items-center gap-1.5 md-fs-xs text-slate-400">
                              <span className="truncate rounded-md bg-slate-100/90 dark:bg-white/[0.06] px-1.5 py-0.5 md-fs-2xs font-medium text-slate-500 dark:text-slate-300">
                                {tr(categoryDisplayLabel(m.category))}
                              </span>
                              <span className="font-mono md-fs-2xs shrink-0">
                                v{m.version}
                              </span>
                            </div>
                          </div>
                        </div>

                        {/* 右侧：单一聚焦主操作按钮 */}
                        <div
                          className="flex flex-wrap items-center gap-1.5 shrink-0 ml-auto"
                          onClick={(e) => e.stopPropagation()}
                        >
                          {item.installed && !item.hasUpdate ? (
                            matchingInstalled && !matchingInstalled.enabled ? (
                              <button
                                type="button"
                                disabled={
                                  togglingIds.has(m.id) ||
                                  Boolean(runningId) ||
                                  Boolean(installingId)
                                }
                                title="该插件当前已停用，点击一键启用"
                                onClick={() =>
                                  handleToggleEnabled(matchingInstalled, true)
                                }
                                className="inline-flex items-center gap-1 rounded-xl border border-amber-500/30 bg-amber-500/10 px-2.5 py-1.5 text-xs font-bold text-amber-700 dark:text-amber-300 hover:bg-amber-500/18 disabled:opacity-45 transition cursor-pointer whitespace-nowrap"
                              >
                                <span>一键启用</span>
                              </button>
                            ) : matchingInstalled &&
                              (m.id === "official.cloudflare-temp-mail" ||
                                m.id === "official.icloud-hme-suite" ||
                                m.category === "batch_tool" ||
                                m.category === "reader_action") ? (
                              <button
                                type="button"
                                disabled={
                                  Boolean(runningId) ||
                                  Boolean(installingId) ||
                                  (matchingInstalled
                                    ? !matchingInstalled.enabled
                                    : false)
                                }
                                onClick={() =>
                                  handleRunPluginNow(matchingInstalled)
                                }
                                className="md-active-pill md-text-accent inline-flex items-center gap-1 rounded-xl border px-3 py-1.5 text-xs font-bold hover:opacity-85 disabled:opacity-45 transition cursor-pointer whitespace-nowrap"
                              >
                                {runningId === m.id ? (
                                  <Loader2 className="h-3 w-3 animate-spin" />
                                ) : (
                                  <Play className="h-3 w-3 fill-current" />
                                )}
                                <span>
                                  {m.id === "official.cloudflare-temp-mail"
                                    ? "打开工作台"
                                    : m.id === "official.icloud-hme-suite"
                                      ? "打开"
                                      : "运行"}
                                </span>
                              </button>
                            ) : matchingInstalled &&
                              matchingInstalled.manifest.settingsSchema.length >
                                0 ? (
                              <button
                                type="button"
                                onClick={() =>
                                  setEditingPlugin(matchingInstalled)
                                }
                                className="inline-flex items-center gap-1 rounded-xl border border-slate-200 dark:border-white/12 bg-white/80 dark:bg-white/[0.05] px-2.5 py-1.5 text-xs font-semibold text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/10 transition cursor-pointer whitespace-nowrap"
                              >
                                <SlidersHorizontal className="h-3 w-3" />
                                <span>配置</span>
                              </button>
                            ) : (
                              <span className="inline-flex items-center gap-1 rounded-xl border border-emerald-500/25 bg-emerald-500/10 px-2.5 py-1 md-fs-xs font-bold text-emerald-700 dark:text-emerald-300 whitespace-nowrap">
                                <Check className="h-3 w-3 stroke-[2.5]" />
                                <span>已装</span>
                              </span>
                            )
                          ) : (
                            <motion.button
                              type="button"
                              whileTap={{ scale: 0.94 }}
                              disabled={
                                Boolean(installingId) || Boolean(runningId)
                              }
                              onClick={() => handleInstall(m.id, m.name)}
                              className={`inline-flex items-center gap-1 rounded-xl px-3 py-1.5 text-xs font-bold transition cursor-pointer whitespace-nowrap disabled:opacity-50 ${
                                item.hasUpdate
                                  ? "md-accent-gradient text-white shadow-2xs"
                                  : "border border-slate-200/90 dark:border-white/12 bg-slate-100/85 dark:bg-white/[0.06] text-slate-800 dark:text-slate-100 hover:border-transparent hover:bg-[var(--md-accent)] hover:text-white"
                              }`}
                            >
                              {isBusy ? (
                                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                              ) : (
                                <Download className="h-3 w-3" />
                              )}
                              <span>{item.hasUpdate ? "更新" : "安装"}</span>
                            </motion.button>
                          )}
                        </div>
                      </SpotlightCard>
                    );
                  })}
                </div>
              )}
            </motion.div>
          ) : (
            /* 已安装管理：清爽紧凑磁贴网格 */
            <motion.div
              key="plugins-view-installed"
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4 }}
              transition={{ duration: 0.14, ease: [0.22, 1, 0.36, 1] }}
            >
              {filteredInstalled.length === 0 ? (
                <div className="md-card flex flex-col items-center justify-center rounded-3xl border py-16 text-center">
                  <Puzzle className="h-10 w-10 text-slate-300 dark:text-slate-600 mb-3" />
                  <div className="text-sm font-bold text-slate-800 dark:text-slate-100">
                    {installedList.length === 0
                      ? "尚未安装任何扩展插件"
                      : "没有符合筛选条件的已安装插件"}
                  </div>
                  {installedList.length === 0 && (
                    <div className="mt-4 flex flex-wrap items-center justify-center gap-2.5">
                      <motion.button
                        type="button"
                        whileTap={{ scale: 0.96 }}
                        onClick={() => setMainView("marketplace")}
                        className="md-accent-gradient rounded-xl px-4 py-2 text-xs font-bold text-white shadow-2xs cursor-pointer"
                      >
                        浏览插件市场
                      </motion.button>
                      <motion.button
                        type="button"
                        whileTap={{ scale: 0.96 }}
                        onClick={handleImportFile}
                        className="rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-4 py-2 text-xs font-bold text-slate-700 dark:text-slate-200 cursor-pointer"
                      >
                        导入本地插件
                      </motion.button>
                    </div>
                  )}
                </div>
              ) : (
                <div className="grid grid-cols-1 md:grid-cols-2 2xl:grid-cols-3 gap-3">
                  {filteredInstalled.map((plugin) => {
                    const m = plugin.manifest;
                    const isRunning = runningId === m.id;
                    const isToggling = togglingIds.has(m.id);
                    const matchingMkt =
                      marketplaceList.find((x) => x.manifest.id === m.id) ??
                      null;

                    return (
                      <SpotlightCard
                        key={m.id}
                        onClick={() =>
                          setDetailPlugin({
                            manifest: m,
                            sourceLabel: plugin.sourceLabel,
                            installedPlugin: plugin,
                            marketplaceItem: matchingMkt,
                          })
                        }
                        className={`group flex flex-col justify-between gap-3 rounded-2xl border p-3.5 hover:border-[var(--md-accent-border)] transition cursor-pointer ${
                          plugin.enabled ? "" : "opacity-65"
                        }`}
                      >
                        <div className="flex items-center justify-between gap-3">
                          <div className="flex items-center gap-3 min-w-0 flex-1">
                            <div
                              style={buildPluginIconChipStyle(
                                m.accentColor,
                                "18",
                                isDarkTheme,
                              )}
                              className="flex h-11 w-11 shrink-0 items-center justify-center rounded-2xl border shadow-2xs"
                            >
                              {renderPluginIcon(m.icon, "h-5 w-5")}
                            </div>
                            <div className="min-w-0 flex-1 space-y-1">
                              <div className="flex items-center gap-1.5 min-w-0">
                                <h3 className="truncate md-fs-sm font-bold text-slate-900 dark:text-white">
                                  {tr(m.name)}
                                </h3>
                              </div>
                              <div className="flex flex-wrap items-center gap-1.5 md-fs-xs text-slate-400">
                                <span className="rounded-md bg-slate-100/90 dark:bg-white/[0.06] px-1.5 py-0.5 md-fs-2xs font-medium text-slate-500 dark:text-slate-300">
                                  {tr(categoryDisplayLabel(m.category))}
                                </span>
                                <span className="font-mono md-fs-2xs">
                                  v{m.version}
                                </span>
                                {plugin.runCount > 0 && (
                                  <span className="md-fs-2xs font-semibold text-emerald-600 dark:text-emerald-400">
                                    {`· ${tr(`已运行 ${plugin.runCount} 次`)}`}
                                  </span>
                                )}
                              </div>
                            </div>
                          </div>

                          <div
                            onClick={(e) => e.stopPropagation()}
                            className="shrink-0"
                          >
                            <UiSwitch
                              checked={plugin.enabled}
                              disabled={isToggling}
                              onChange={(next) =>
                                handleToggleEnabled(plugin, next)
                              }
                              title={
                                plugin.enabled
                                  ? "点击停用此插件"
                                  : "点击启用此插件"
                              }
                            />
                          </div>
                        </div>

                        <div
                          onClick={(e) => e.stopPropagation()}
                          className="flex flex-wrap items-center justify-between gap-2 border-t border-slate-100 dark:border-white/[0.06] pt-2.5 text-xs"
                        >
                          <div className="flex flex-wrap items-center gap-1.5">
                            {(m.id === "official.cloudflare-temp-mail" ||
                              m.id === "official.icloud-hme-suite" ||
                              m.category === "batch_tool" ||
                              m.category === "reader_action" ||
                              m.category === "extractor") && (
                              <button
                                type="button"
                                disabled={
                                  Boolean(runningId) ||
                                  Boolean(installingId) ||
                                  !plugin.enabled
                                }
                                onClick={() => handleRunPluginNow(plugin)}
                                className="md-active-pill md-text-accent inline-flex items-center gap-1 rounded-xl border px-2.5 py-1 font-bold hover:opacity-85 disabled:opacity-45 transition cursor-pointer whitespace-nowrap"
                              >
                                {isRunning ? (
                                  <Loader2 className="h-3 w-3 animate-spin" />
                                ) : (
                                  <Play className="h-3 w-3 fill-current" />
                                )}
                                <span>
                                  {m.id === "official.cloudflare-temp-mail"
                                    ? "打开工作台"
                                    : m.id === "official.icloud-hme-suite"
                                      ? "打开面板"
                                      : m.category === "extractor"
                                        ? "重扫"
                                        : "运行"}
                                </span>
                              </button>
                            )}

                            {m.settingsSchema.length > 0 && (
                              <button
                                type="button"
                                onClick={() => setEditingPlugin(plugin)}
                                className="inline-flex items-center gap-1 rounded-xl border border-slate-200 dark:border-white/12 bg-white/80 dark:bg-white/[0.04] px-2.5 py-1 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer whitespace-nowrap"
                              >
                                <SlidersHorizontal className="h-3 w-3" />
                                <span>配置</span>
                              </button>
                            )}

                            {plugin.hasUpdate && (
                              <button
                                type="button"
                                disabled={
                                  Boolean(installingId) || Boolean(runningId)
                                }
                                onClick={() => handleInstall(m.id, m.name)}
                                className="md-accent-gradient rounded-xl px-2.5 py-1 font-bold text-white disabled:opacity-45 cursor-pointer whitespace-nowrap"
                              >
                                {`升级 v${plugin.latestVersion}`}
                              </button>
                            )}
                          </div>

                          <div className="flex flex-wrap items-center gap-1 ml-auto">
                            <button
                              type="button"
                              onClick={() =>
                                setDetailPlugin({
                                  manifest: m,
                                  sourceLabel: plugin.sourceLabel,
                                  installedPlugin: plugin,
                                  marketplaceItem: matchingMkt,
                                })
                              }
                              title="查看功能介绍与权限"
                              className="inline-flex items-center gap-0.5 rounded-lg px-2 py-1 md-fs-xs font-medium text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-700 dark:hover:text-slate-200 transition cursor-pointer whitespace-nowrap"
                            >
                              <span>详情</span>
                              <ChevronRight className="h-3 w-3" />
                            </button>
                            <button
                              type="button"
                              onClick={() => handleUninstall(plugin)}
                              title="卸载此插件"
                              className="rounded-lg p-1 text-slate-400 hover:bg-rose-500/10 hover:text-rose-500 transition cursor-pointer"
                            >
                              <Trash2 className="h-3.5 w-3.5" />
                            </button>
                          </div>
                        </div>
                      </SpotlightCard>
                    );
                  })}
                </div>
              )}
            </motion.div>
          )}
        </AnimatePresence>
      </div>

      {/* 按需打开：插件完整介绍、标签与安全权限弹窗 */}
      <AnimatePresence>
        {activeDetailState && (
          <PluginDetailModal
            key={`detail-${activeDetailState.manifest.id}`}
            detail={activeDetailState}
            installingId={installingId}
            runningId={runningId}
            togglingIds={togglingIds}
            onInstall={handleInstall}
            onToggleEnabled={handleToggleEnabled}
            onRun={handleRunPluginNow}
            onConfigure={(plg) => setEditingPlugin(plg)}
            onUninstall={handleUninstall}
            onClose={() => setDetailPlugin(null)}
          />
        )}
      </AnimatePresence>

      {/* 二级弹窗：插件参数配置 */}
      <AnimatePresence>
        {editingPlugin && (
          <PluginSettingsModal
            key={editingPlugin.manifest.id}
            plugin={editingPlugin}
            onToast={onToast}
            onClose={() => setEditingPlugin(null)}
            onSave={async (pid, nextSettings) => {
              const next = await api.savePluginSettings(pid, nextSettings);
              onSnapshotChange(next);
              onToast(
                `已保存插件「${tr(editingPlugin.manifest.name)}」的参数配置`,
              );
            }}
          />
        )}
      </AnimatePresence>

      {/* 二级弹窗：远程订阅源管理 */}
      <AnimatePresence>
        {registryModalOpen && snapshot && (
          <RegistrySourcesModal
            snapshot={snapshot}
            onUpdated={onSnapshotChange}
            onToast={onToast}
            onClose={() => setRegistryModalOpen(false)}
          />
        )}
      </AnimatePresence>

      {/* 二级弹窗：插件沙箱执行结果 */}
      <AnimatePresence>
        {execResultState && (
          <PluginExecutionResultModal
            pluginName={execResultState.pluginName}
            pluginIcon={execResultState.pluginIcon}
            accentColor={execResultState.accentColor}
            outcome={execResultState.outcome}
            onClose={() => setExecResultState(null)}
            onToast={onToast}
          />
        )}
      </AnimatePresence>
    </div>
  );
};

export const PluginsTab = React.memo(PluginsTabInner);
