import React, { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { AnimatePresence, LayoutGroup, motion } from "framer-motion";
import {
  ChevronDown,
  Clock,
  Copy,
  Eye,
  EyeOff,
  FileText,
  Gauge,
  Globe,
  HardDrive,
  Inbox,
  Languages,
  Lock,
  Minus,
  Monitor,
  Moon,
  Palette,
  Play,
  Plus,
  RefreshCw,
  Server,
  ShieldCheck,
  ShieldX,
  SlidersHorizontal,
  Sun,
  Trash2,
  Webhook,
  Workflow,
  X,
  Zap,
} from "lucide-react";
import { api } from "../api";
import { BrandLogoMark } from "./BrandLogo";
import {
  detectSystemLocale,
  LOCALE_NATIVE_LABELS,
  tr,
  useLocale,
} from "../i18n/core";
import { IS_MAC } from "../platform";
import {
  computeUiAfterPickingTheme,
  computeUiAfterSettingMode,
  getThemeById,
  normalizeUiThemePreferences,
  PAIRED_THEME_MAP,
  persistThemePrefsToLocalStorage,
  THEMES,
} from "../themes";
import {
  applyFontPreferencesToDom,
  QUICK_ACTION_OPTIONS,
  TRANSLATION_LANGUAGES,
  type AppLanguage,
  type AutomationRule,
  type EnterpriseSettings,
  type LocalApiStatus,
  type PostAction,
  type ProxyConfig,
  type ProxyType,
  type StorageStats,
  type ThemeId,
  type ThemeMode,
  type UiPreferences,
  type WebhookConfig,
  type WebhookPlatform,
} from "../types";
import {
  ModalShell,
  SPRING_FAST,
  UiSelect,
  UiSwitch,
  useDialog,
  useIsModalWarmup,
} from "./UiPrimitives";

interface SettingsModalProps {
  initialEnterprise: EnterpriseSettings;
  initialUi: UiPreferences;
  proxies: ProxyConfig[];
  initialTab?: string;
  onLogsCleared?: () => void;
  onClose: () => void;
  onSaved: (ent: EnterpriseSettings, ui: UiPreferences) => void;
  onSelectThemeLive: (
    themeId: ThemeId,
    origin: { x: number; y: number },
  ) => void;
  onSelectThemeModeLive: (
    mode: ThemeMode,
    origin: { x: number; y: number },
  ) => void;
  onRestoreUiLive?: (restoredUi: UiPreferences) => void;
  onPreviewUiLive?: (ui: UiPreferences) => void;
  onToggleLaunchAnimationLive?: (enabled: boolean) => void;
  onPreviewLaunchAnimation?: (draftUi?: UiPreferences) => void;
  onPinSettingsUpdated?: (ent: EnterpriseSettings) => void;
  onProxiesChanged: () => void;
  onClearAllMessagesGlobal?: () => Promise<number>;
  onCheckUpdate: () => void;
  onOpenChangelog?: () => void;
  onToast: (msg: string) => void;
}

/** 左侧语义化分组导航：4 大分区、职责清晰、告别扁平杂乱 */
const NAV_GROUPS: Array<{
  group: string;
  items: Array<{
    id: string;
    label: string;
    icon: React.ComponentType<{ className?: string }>;
  }>;
}> = [
  {
    group: "常规与视觉",
    items: [
      { id: "appearance", label: "外观与主题", icon: Palette },
      { id: "dashboard", label: "常规与安全", icon: ShieldCheck },
      { id: "translation", label: "阅读与翻译", icon: Languages },
    ],
  },
  {
    group: "收信与网络",
    items: [
      { id: "fetch", label: "收件与接码", icon: Inbox },
      { id: "proxy", label: "代理池管理", icon: Globe },
      { id: "schedule", label: "定时与保活", icon: Clock },
    ],
  },
  {
    group: "自动化与接口",
    items: [
      { id: "webhook", label: "手机强提醒", icon: Webhook },
      { id: "automation", label: "自动化规则", icon: Workflow },
      { id: "local_api", label: "本地 API & MCP", icon: Server },
    ],
  },
  {
    group: "系统维护",
    items: [{ id: "update", label: "存储与更新", icon: HardDrive }],
  },
];

const FLAT_NAV_TABS = NAV_GROUPS.flatMap((g) => g.items);

const NAV_INDICATOR_SPRING = {
  type: "spring" as const,
  stiffness: 500,
  damping: 38,
  mass: 0.72,
};

/**
 * 右侧面板独立层无重影切换动画：
 * - 旧面板 80ms 快速离场淡出，绝不与新面板表单文字重叠产生重影
 * - 新面板微延迟 30ms 后以 Apple/Linear 级 Expo-Out 曲线 10px 轻盈滑入，零缩放模糊、零滚动条跳动
 */
const SETTINGS_PANE_VARIANTS = {
  enter: (dir: number) => ({
    opacity: 0,
    y: dir * 10,
  }),
  center: {
    opacity: 1,
    y: 0,
    transition: {
      y: { duration: 0.23, ease: [0.16, 1, 0.3, 1] as const },
      opacity: {
        duration: 0.19,
        delay: 0.03,
        ease: [0.22, 1, 0.36, 1] as const,
      },
    },
  },
  exit: (dir: number) => ({
    opacity: 0,
    y: dir * -6,
    pointerEvents: "none" as const,
    transition: {
      duration: 0.08,
      ease: [0.4, 0, 1, 1] as const,
    },
  }),
};

const INPUT_CLS =
  "md-input w-full rounded-xl border border-slate-200/90 dark:border-white/10 bg-white/95 dark:bg-white/[0.045] px-3 py-1.5 text-xs text-slate-900 dark:text-white";

/** 右侧每个分类顶部的清爽锚点标题栏 */
const PaneHeader: React.FC<{
  title: string;
  subtitle: string;
  extra?: React.ReactNode;
}> = ({ title, subtitle, extra }) => (
  <div className="flex items-start justify-between gap-3 pb-1">
    <div className="min-w-0">
      <h4 className="text-sm font-bold text-slate-900 dark:text-white leading-snug">
        {title}
      </h4>
      <p className="md-fs-xs mt-0.5 text-slate-500 dark:text-slate-400">
        {subtitle}
      </p>
    </div>
    {extra && <div className="shrink-0 pt-0.5">{extra}</div>}
  </div>
);

/** 分组设置卡片容器 */
const SettingGroup: React.FC<{
  title?: string;
  extra?: React.ReactNode;
  children: React.ReactNode;
}> = ({ title, extra, children }) => (
  <div className="space-y-1.5">
    {(title || extra) && (
      <div className="flex items-center justify-between gap-2 px-1">
        {title && (
          <span className="md-fs-xs font-semibold text-slate-500 dark:text-slate-400">
            {title}
          </span>
        )}
        {extra}
      </div>
    )}
    <div className="rounded-2xl border border-slate-200/80 dark:border-white/[0.08] bg-slate-50/55 dark:bg-white/[0.025] divide-y divide-slate-200/65 dark:divide-white/[0.06] overflow-hidden">
      {children}
    </div>
  </div>
);

/** 统一克制排版的设置行（告别红绿花哨标题，保持纯净易扫读的层级） */
const SettingRow: React.FC<{
  title: string;
  badge?: string;
  desc?: string;
  onClickRow?: () => void;
  disabled?: boolean;
  children: React.ReactNode;
}> = ({ title, badge, desc, onClickRow, disabled = false, children }) => (
  <div
    onClick={() => {
      if (!disabled && onClickRow) onClickRow();
    }}
    className={`flex items-center justify-between gap-4 px-4 py-2.5 transition-colors ${
      onClickRow && !disabled
        ? "hover:bg-slate-100/65 dark:hover:bg-white/[0.028] cursor-pointer"
        : ""
    } ${disabled ? "opacity-45" : ""}`}
  >
    <div className="min-w-0 flex-1">
      <div className="flex items-center gap-1.5">
        <span className="text-xs font-semibold leading-snug text-slate-800 dark:text-slate-100">
          {title}
        </span>
        {badge && (
          <span className="md-fs-2xs rounded-md bg-slate-200/75 dark:bg-white/10 px-1.5 py-0.5 font-medium text-slate-600 dark:text-slate-300">
            {badge}
          </span>
        )}
      </div>
      {desc && (
        <div className="md-fs-xs mt-0.5 text-slate-500 dark:text-slate-400 leading-relaxed">
          {desc}
        </div>
      )}
    </div>
    <div className="shrink-0" onClick={(e) => e.stopPropagation()}>
      {children}
    </div>
  </div>
);

export const SettingsModal: React.FC<SettingsModalProps> = ({
  initialEnterprise,
  initialUi,
  proxies,
  initialTab,
  onLogsCleared,
  onClose,
  onSaved,
  onSelectThemeLive,
  onSelectThemeModeLive,
  onRestoreUiLive,
  onPreviewUiLive,
  onToggleLaunchAnimationLive,
  onPreviewLaunchAnimation,
  onPinSettingsUpdated,
  onProxiesChanged,
  onClearAllMessagesGlobal,
  onCheckUpdate,
  onOpenChangelog,
  onToast,
}) => {
  useLocale();
  const dialog = useDialog();
  const isWarmup = useIsModalWarmup();
  const [activeNav, setActiveNav] = useState<string>(() =>
    initialTab && FLAT_NAV_TABS.some((t) => t.id === initialTab)
      ? initialTab
      : "appearance",
  );
  const [navDir, setNavDir] = useState<1 | -1>(1);
  const [baselineEnterprise, setBaselineEnterprise] =
    useState<EnterpriseSettings>(initialEnterprise);
  const [ent, setEnt] = useState<EnterpriseSettings>(initialEnterprise);
  const [ui, setUi] = useState<UiPreferences>(initialUi);
  const uiDraftRef = useRef<UiPreferences>(ui);
  uiDraftRef.current = ui;

  useEffect(() => {
    if (initialTab && FLAT_NAV_TABS.some((t) => t.id === initialTab)) {
      setActiveNav(initialTab);
    }
  }, [initialTab]);

  // 记录打开设置弹窗时的初始实时预览外观与语言完整快照，供所有关闭/取消入口原子级回滚
  const resolveUiColorMode = (targetUi: UiPreferences): ThemeMode =>
    targetUi.themeMode === "system" ||
    targetUi.themeMode === "light" ||
    targetUi.themeMode === "dark"
      ? targetUi.themeMode
      : getThemeById(targetUi.themeId).isDark
        ? "dark"
        : "light";

  const initialSnapshotRef = useRef<UiPreferences>({ ...initialUi });
  const initialLiveAppearanceRef = useRef<{
    themeId: ThemeId;
    colorMode: ThemeMode;
    darkTheme: boolean;
    preferredLightTheme?: ThemeId;
    preferredDarkTheme?: ThemeId;
    bootSplashEnabled: boolean;
    fontSizePt: number;
    fontWeight: number;
    fontFamily: string;
    language: AppLanguage;
  }>({
    themeId: initialUi.themeId,
    colorMode: resolveUiColorMode(initialUi),
    darkTheme: initialUi.darkTheme,
    preferredLightTheme: initialUi.preferredLightTheme,
    preferredDarkTheme: initialUi.preferredDarkTheme,
    bootSplashEnabled: initialUi.launchAnimation !== false,
    fontSizePt: initialUi.fontSize,
    fontWeight: initialUi.fontWeight,
    fontFamily: initialUi.fontFamily,
    language: (initialUi.language || "system") as AppLanguage,
  });

  const syncInitialAppearanceSnapshot = (savedUi: UiPreferences) => {
    initialSnapshotRef.current = { ...savedUi };
    initialLiveAppearanceRef.current = {
      themeId: savedUi.themeId,
      colorMode: resolveUiColorMode(savedUi),
      darkTheme: savedUi.darkTheme,
      preferredLightTheme: savedUi.preferredLightTheme,
      preferredDarkTheme: savedUi.preferredDarkTheme,
      bootSplashEnabled: savedUi.launchAnimation !== false,
      fontSizePt: savedUi.fontSize,
      fontWeight: savedUi.fontWeight,
      fontFamily: savedUi.fontFamily,
      language: (savedUi.language || "system") as AppLanguage,
    };
  };

  // 编辑期数字字符串草稿：允许退格清空 "" 或逐位敲入中间数字（如 "8" -> "8080"），失焦与保存时统一钳制回合法区间
  const [numDrafts, setNumDrafts] = useState<Record<string, string>>({});

  const clampInt = (
    raw: unknown,
    min: number,
    max: number,
    fallback: number,
  ): number => {
    if (typeof raw === "string" && raw.trim() === "") return fallback;
    const n = Number(raw);
    if (!Number.isFinite(n)) return fallback;
    return Math.min(max, Math.max(min, Math.round(n)));
  };

  const readNumDraftOrVal = (
    key: string,
    currentVal: number | undefined,
    min: number,
    max: number,
    fallback: number,
  ): number => {
    if (Object.prototype.hasOwnProperty.call(numDrafts, key)) {
      const draft = numDrafts[key];
      if (draft.trim() === "") return fallback;
      return clampInt(draft, min, max, fallback);
    }
    return clampInt(currentVal, min, max, fallback);
  };

  const getNumInputDisplay = (key: string, currentVal: number): string =>
    Object.prototype.hasOwnProperty.call(numDrafts, key)
      ? numDrafts[key]
      : String(currentVal);

  const clearNumDraft = (key: string) => {
    setNumDrafts((prev) => {
      if (!Object.prototype.hasOwnProperty.call(prev, key)) return prev;
      const next = { ...prev };
      delete next[key];
      return next;
    });
  };

  const handleNumDraftChange = (
    key: string,
    raw: string,
    min: number,
    max: number,
    commitInBounds?: (n: number) => void,
  ) => {
    const cleaned = raw.replace(/[^\d]/g, "");
    setNumDrafts((prev) => ({ ...prev, [key]: cleaned }));
    if (cleaned !== "") {
      const parsed = Number(cleaned);
      if (Number.isFinite(parsed) && parsed >= min && parsed <= max) {
        commitInBounds?.(Math.round(parsed));
      }
    }
  };

  const handleNumDraftBlur = (
    key: string,
    currentVal: number,
    min: number,
    max: number,
    fallback: number,
    commit: (n: number) => void,
  ) => {
    const resolved = readNumDraftOrVal(key, currentVal, min, max, fallback);
    clearNumDraft(key);
    commit(resolved);
  };

  const reapplyDraftFontPrefs = (targetUi: UiPreferences) => {
    applyFontPreferencesToDom(targetUi);
    queueMicrotask(() => {
      applyFontPreferencesToDom(uiDraftRef.current);
    });
    if (typeof requestAnimationFrame === "function") {
      requestAnimationFrame(() => {
        applyFontPreferencesToDom(uiDraftRef.current);
      });
    }
  };

  const didMountSyncRef = useRef(false);
  const extrasLoadedRef = useRef(false);

  const handleSelectNav = (nextId: string) => {
    if (nextId === activeNav) return;
    const curIdx = FLAT_NAV_TABS.findIndex((x) => x.id === activeNav);
    const nextIdx = FLAT_NAV_TABS.findIndex((x) => x.id === nextId);
    setNavDir(nextIdx >= curIdx ? 1 : -1);
    setActiveNav(nextId);
  };

  useEffect(() => {
    if (!didMountSyncRef.current) {
      didMountSyncRef.current = true;
      return;
    }
    setUi((prev) => ({
      ...prev,
      themeId: initialUi.themeId,
      darkTheme: initialUi.darkTheme,
      themeMode: initialUi.themeMode,
      preferredLightTheme: initialUi.preferredLightTheme,
      preferredDarkTheme: initialUi.preferredDarkTheme,
      launchAnimation: initialUi.launchAnimation,
    }));
    reapplyDraftFontPrefs(uiDraftRef.current);
  }, [
    initialUi.themeId,
    initialUi.darkTheme,
    initialUi.themeMode,
    initialUi.preferredLightTheme,
    initialUi.preferredDarkTheme,
    initialUi.launchAnimation,
  ]);

  const updateUiLive = (patch: Partial<UiPreferences>) => {
    const next = { ...ui, ...patch };
    setUi(next);
    onPreviewUiLive?.(next);
  };

  // 代理管理：三合一分段式导入（避免多表单同时堆叠）
  const [proxyAddTab, setProxyAddTab] = useState<"batch" | "api" | "single">(
    () => ((initialEnterprise.proxyApiUrl ?? "").trim() ? "api" : "batch"),
  );
  const [proxyBatchText, setProxyBatchText] = useState("");
  const [newProxyName, setNewProxyName] = useState("");
  const [newProxyType, setNewProxyType] = useState<ProxyType>("socks5");
  const [newProxyHost, setNewProxyHost] = useState("");
  const [newProxyPort, setNewProxyPort] = useState(1080);
  const [newProxyUser, setNewProxyUser] = useState("");
  const [newProxyPass, setNewProxyPass] = useState("");
  const [newProxyDefault, setNewProxyDefault] = useState(false);
  const [testingProxies, setTestingProxies] = useState(false);
  const [fetchingProxyApi, setFetchingProxyApi] = useState(false);

  // 手机推送与自动化规则（按需展开表单，已有列表优先呈现）
  const [webhooks, setWebhooks] = useState<WebhookConfig[]>([]);
  const [rules, setRules] = useState<AutomationRule[]>([]);
  const [showWebhookForm, setShowWebhookForm] = useState(false);
  const [showWhWhitelist, setShowWhWhitelist] = useState(false);
  const [editingWhId, setEditingWhId] = useState<number | null>(null);
  const [editingWhHadSecret, setEditingWhHadSecret] = useState(false);
  const [editingWhEnabled, setEditingWhEnabled] = useState(true);
  const [whClearSecret, setWhClearSecret] = useState(false);
  const [whPlatform, setWhPlatform] = useState<WebhookPlatform>("telegram");
  const [whName, setWhName] = useState("");
  const [whUrl, setWhUrl] = useState("");
  const [whChatId, setWhChatId] = useState("");
  const [whSecret, setWhSecret] = useState("");
  const [whPushAllCodes, setWhPushAllCodes] = useState(true);
  const [testingWhKey, setTestingWhKey] = useState<string | null>(null);

  const [showRuleForm, setShowRuleForm] = useState(false);
  const [ruleName, setRuleName] = useState("");
  const [rulePattern, setRulePattern] = useState("");
  const [ruleSenderFilter, setRuleSenderFilter] = useState("");
  const [ruleSubjectFilter, setRuleSubjectFilter] = useState("");
  const [ruleExtractBefore, setRuleExtractBefore] = useState("");
  const [ruleExtractAfter, setRuleExtractAfter] = useState("");
  const [ruleAutoVisitLinks, setRuleAutoVisitLinks] = useState(false);
  const [ruleMessageNote, setRuleMessageNote] = useState("");
  const [ruleAction] = useState<PostAction>("none");
  const [ruleTarget] = useState("");
  const [ruleWebhookId, setRuleWebhookId] = useState<string>("");
  const [ruleForward, setRuleForward] = useState("");

  // 本地 API 状态与代码示例切换
  const [localApiStatus, setLocalApiStatus] = useState<LocalApiStatus | null>(
    null,
  );
  const [showApiToken, setShowApiToken] = useState(false);
  const [apiGuideTab, setApiGuideTab] = useState<
    "mcp_http" | "mcp_stdio" | "direct" | "catchall" | "python"
  >("mcp_http");

  // 文本列表输入与渐进展开控制
  const [foldersInput, setFoldersInput] = useState(ent.folders.join(", "));
  const [keywordsInput, setKeywordsInput] = useState(
    ent.extractKeywords.join(", "),
  );
  const [whHostsInput, setWhHostsInput] = useState(ent.webhookHosts.join(", "));
  const [showAdvancedExtract, setShowAdvancedExtract] = useState(() =>
    Boolean(initialEnterprise.extractPattern.trim()),
  );

  // 存储与 PIN 锁编辑状态
  const [storageStats, setStorageStats] = useState<StorageStats | null>(null);
  const [optimizingStorage, setOptimizingStorage] = useState(false);
  const [showPinEditor, setShowPinEditor] = useState(false);
  const [currentPinInput, setCurrentPinInput] = useState("");
  const [newPinInput, setNewPinInput] = useState("");
  const [savingPin, setSavingPin] = useState(false);

  const formatBytes = (bytes: number) => {
    if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  };

  const reloadExtras = async () => {
    const [whs, rls] = await Promise.all([
      api.listWebhooks(),
      api.listAutomationRules(),
    ]);
    setWebhooks(whs);
    setRules(rls);
  };

  // 打开设置弹窗期间与 MCP / 本地 API 双向实时同步，防止 AI 修改主题/配置后用户按 Esc 误回滚
  useEffect(() => {
    if (isWarmup) return;
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    const track = (p: Promise<() => void>) => {
      p.then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisteners.push(fn);
        }
      }).catch(() => {});
    };

    const refreshLocalApiStatus = () => {
      api
        .getLocalApiStatus()
        .then((st) => {
          if (disposed) return;
          setLocalApiStatus(st);
          if (st.token) {
            setEnt((prev) =>
              prev.localApiToken ? prev : { ...prev, localApiToken: st.token },
            );
          }
        })
        .catch(() => {});
    };

    track(
      listen<UiPreferences>("ui-preferences-restored", (ev) => {
        if (disposed) return;
        const nextUi = normalizeUiThemePreferences(ev.payload);
        uiDraftRef.current = nextUi;
        setUi(nextUi);
        syncInitialAppearanceSnapshot(nextUi);
      }),
    );

    track(
      listen<EnterpriseSettings>("enterprise-settings-updated", (ev) => {
        if (disposed) return;
        const nextEnt = ev.payload;
        setBaselineEnterprise(nextEnt);
        setEnt(nextEnt);
        setFoldersInput(nextEnt.folders.join(", "));
        setKeywordsInput(nextEnt.extractKeywords.join(", "));
        setWhHostsInput(nextEnt.webhookHosts.join(", "));
        setNumDrafts({});
        refreshLocalApiStatus();
      }),
    );

    track(
      listen("local-api-mutated", () => {
        if (disposed) return;
        extrasLoadedRef.current = true;
        Promise.all([api.listWebhooks(), api.listAutomationRules()])
          .then(([whs, rls]) => {
            if (disposed) return;
            setWebhooks(whs);
            setRules(rls);
          })
          .catch(() => {});
        refreshLocalApiStatus();
      }),
    );

    return () => {
      disposed = true;
      unlisteners.forEach((fn) => fn());
    };
  }, [isWarmup]);

  useEffect(() => {
    if (activeNav === "update") {
      api
        .getStorageStats()
        .then(setStorageStats)
        .catch(() => {});
    } else if (activeNav === "local_api") {
      api
        .getLocalApiStatus()
        .then((st) => {
          setLocalApiStatus(st);
          if (st.token) {
            setEnt((prev) =>
              prev.localApiToken ? prev : { ...prev, localApiToken: st.token },
            );
          }
        })
        .catch(() => {});
    } else if (
      (activeNav === "webhook" || activeNav === "automation") &&
      !extrasLoadedRef.current
    ) {
      extrasLoadedRef.current = true;
      reloadExtras().catch(() => {});
    }
  }, [activeNav]);

  const buildCleanedEnterprise = (): EnterpriseSettings => {
    let minDelay = readNumDraftOrVal(
      "loginIntervalMin",
      ent.loginIntervalMin,
      0,
      3600,
      0,
    );
    let maxDelay = readNumDraftOrVal(
      "loginIntervalMax",
      ent.loginIntervalMax,
      0,
      3600,
      0,
    );
    if (minDelay > maxDelay) {
      [minDelay, maxDelay] = [maxDelay, minDelay];
    }

    return {
      ...ent,
      maxMessages: readNumDraftOrVal(
        "maxMessages",
        ent.maxMessages,
        0,
        100000,
        0,
      ),
      fetchRecentDays: readNumDraftOrVal(
        "fetchRecentDays",
        ent.fetchRecentDays ?? 0,
        0,
        3650,
        0,
      ),
      proxyMaxAccountsPerIp: readNumDraftOrVal(
        "proxyMaxAccountsPerIp",
        ent.proxyMaxAccountsPerIp ?? 0,
        0,
        10000,
        0,
      ),
      scheduleInterval: readNumDraftOrVal(
        "scheduleInterval",
        ent.scheduleInterval,
        1,
        10080,
        15,
      ),
      outlookTokenRefreshHours: readNumDraftOrVal(
        "outlookTokenRefreshHours",
        ent.outlookTokenRefreshHours ?? 24,
        1,
        720,
        24,
      ),
      ipConcurrency: readNumDraftOrVal(
        "ipConcurrency",
        ent.ipConcurrency,
        1,
        50,
        5,
      ),
      loginIntervalMin: minDelay,
      loginIntervalMax: maxDelay,
      localApiPort: readNumDraftOrVal(
        "localApiPort",
        ent.localApiPort || 17880,
        1024,
        65534,
        17880,
      ),
      localApiEnabled: ent.localApiEnabled ?? true,
      mcpAllowWrite: ent.mcpAllowWrite ?? true,
      appLockAutoMinutes: readNumDraftOrVal(
        "appLockAutoMinutes",
        ent.appLockAutoMinutes ?? 0,
        0,
        1440,
        0,
      ),
      folders: foldersInput
        .split(/[,，\n]+/)
        .map((s) => s.trim())
        .filter(Boolean),
      extractKeywords: keywordsInput
        .split(/[,，\n]+/)
        .map((s) => s.trim())
        .filter(Boolean)
        .slice(0, 100),
      webhookHosts: whHostsInput
        .split(/[,，\n]+/)
        .map((s) => s.trim().toLowerCase())
        .filter(Boolean),
    };
  };

  const handleToggleLaunchAnim = (on: boolean) => {
    const next = { ...ui, launchAnimation: on };
    uiDraftRef.current = next;
    setUi(next);
    onToggleLaunchAnimationLive?.(on);
    reapplyDraftFontPrefs(next);
  };

  const handlePreviewLaunchAnimClick = () => {
    onPreviewLaunchAnimation?.(uiDraftRef.current);
    reapplyDraftFontPrefs(uiDraftRef.current);
  };

  const handleCancelWithRollback = () => {
    const snap = initialLiveAppearanceRef.current;
    const curMode = resolveUiColorMode(ui);
    const curSplash = ui.launchAnimation !== false;
    const curLanguage = (ui.language || "system") as AppLanguage;

    const hasUnsavedLivePreview =
      ui.themeId !== snap.themeId ||
      curMode !== snap.colorMode ||
      ui.preferredLightTheme !== snap.preferredLightTheme ||
      ui.preferredDarkTheme !== snap.preferredDarkTheme ||
      curSplash !== snap.bootSplashEnabled ||
      ui.fontSize !== snap.fontSizePt ||
      ui.fontWeight !== snap.fontWeight ||
      ui.fontFamily !== snap.fontFamily ||
      curLanguage !== snap.language;

    if (hasUnsavedLivePreview) {
      const restoredUi: UiPreferences = {
        ...initialSnapshotRef.current,
        themeId: snap.themeId,
        themeMode: snap.colorMode,
        darkTheme: snap.darkTheme,
        preferredLightTheme: snap.preferredLightTheme,
        preferredDarkTheme: snap.preferredDarkTheme,
        launchAnimation: snap.bootSplashEnabled,
        fontSize: snap.fontSizePt,
        fontWeight: snap.fontWeight,
        fontFamily: snap.fontFamily,
        language: snap.language,
      };
      uiDraftRef.current = restoredUi;
      setUi(restoredUi);
      if (onRestoreUiLive) {
        onRestoreUiLive(restoredUi);
      } else {
        api.saveUiPreferences(restoredUi).catch(() => {});
      }
      persistThemePrefsToLocalStorage(restoredUi);
      applyFontPreferencesToDom(restoredUi);
    }
    onClose();
  };

  const handleSaveAll = async () => {
    const nextEnt = buildCleanedEnterprise();
    try {
      await api.saveAllSettings(nextEnt, ui, null);
      persistThemePrefsToLocalStorage(ui);
      applyFontPreferencesToDom(ui);
      syncInitialAppearanceSnapshot(ui);
      onSaved(nextEnt, ui);
      onToast("系统设置与主题偏好已保存");
      onClose();
    } catch (e) {
      onToast(`保存设置失败：${String(e)}`);
    }
  };

  const handleAddSingleProxy = async () => {
    const resolvedPort = readNumDraftOrVal(
      "newProxyPort",
      newProxyPort,
      1,
      65535,
      1080,
    );
    clearNumDraft("newProxyPort");
    setNewProxyPort(resolvedPort);
    try {
      await api.addSingleProxy({
        proxyId: null,
        name: newProxyName.trim(),
        proxyType: newProxyType,
        host: newProxyHost.trim(),
        port: resolvedPort,
        username: newProxyUser.trim(),
        password: newProxyPass,
        hasAuth: Boolean(newProxyUser.trim()),
        enabled: true,
        isDefault: newProxyDefault,
      });
      setNewProxyName("");
      setNewProxyHost("");
      setNewProxyUser("");
      setNewProxyPass("");
      onProxiesChanged();
      onToast("代理节点已添加");
    } catch (e) {
      onToast(String(e));
    }
  };

  const handleBatchImportProxies = async () => {
    try {
      const cnt = await api.importProxiesBatch(proxyBatchText, ent.proxyType);
      setProxyBatchText("");
      onProxiesChanged();
      onToast(`成功批量导入 ${cnt} 条代理`);
    } catch (e) {
      onToast(String(e));
    }
  };

  const handleSpeedTestAll = async () => {
    setTestingProxies(true);
    try {
      const res = await api.testAllProxiesSpeed(
        ent.upstreamProxyEnabled ?? false,
        ent.upstreamProxyUrl ?? "",
      );
      onProxiesChanged();
      const okCnt = res.filter((r) => r.ok).length;
      onToast(`并发测速完成：连通 ${okCnt} / ${res.length} 条代理`);
    } catch (e) {
      onToast(`测速失败：${String(e)}`);
    } finally {
      setTestingProxies(false);
    }
  };

  const handlePruneDeadProxies = async () => {
    try {
      const n = await api.disableDeadProxies();
      onProxiesChanged();
      onToast(n > 0 ? `已自动禁用 ${n} 条失效代理` : "没有需要剔除的失效代理");
    } catch (e) {
      onToast(String(e));
    }
  };

  const handleFetchProxyApiNow = async () => {
    const url = (ent.proxyApiUrl ?? "").trim();
    if (!url) {
      onToast("请先填写动态代理 API 提取链接");
      return;
    }
    setFetchingProxyApi(true);
    try {
      const cnt = await api.fetchProxiesFromApi(
        url,
        ent.proxyType,
        ent.proxyApiReplacePool ?? true,
        ent.upstreamProxyEnabled ?? false,
        ent.upstreamProxyUrl ?? "",
      );
      onProxiesChanged();
      onToast(`动态代理提取成功：已载入 ${cnt} 条最新代理节点`);
    } catch (e) {
      onToast(`动态代理提取失败：${String(e)}`);
    } finally {
      setFetchingProxyApi(false);
    }
  };

  const resetWebhookForm = (nextPlatform?: WebhookPlatform) => {
    setEditingWhId(null);
    setEditingWhHadSecret(false);
    setEditingWhEnabled(true);
    setWhClearSecret(false);
    if (nextPlatform) setWhPlatform(nextPlatform);
    setWhName("");
    setWhUrl("");
    setWhChatId("");
    setWhSecret("");
    setWhPushAllCodes(true);
  };

  const buildDraftWebhook = (): WebhookConfig => {
    const trimmedSecret = whSecret.trim();
    const effectiveSecret = whClearSecret ? "__CLEAR__" : trimmedSecret;
    const effectiveHasSecret = whClearSecret
      ? false
      : Boolean(trimmedSecret) || (editingWhId !== null && editingWhHadSecret);
    return {
      webhookId: editingWhId,
      name: whName.trim() || `${whPlatform.toUpperCase()} 推送`,
      platform: whPlatform,
      url: whUrl.trim(),
      chatId: whChatId.trim(),
      secret: effectiveSecret,
      hasSecret: effectiveHasSecret,
      pushAllCodes: whPushAllCodes,
      enabled: editingWhId !== null ? editingWhEnabled : true,
    };
  };

  const handleCreateWebhook = async () => {
    const hosts = whHostsInput
      .split(/[,，\n]+/)
      .map((s) => s.trim().toLowerCase())
      .filter(Boolean);
    const nextEnt: EnterpriseSettings = {
      ...ent,
      webhookHosts: hosts,
    };
    try {
      await api.saveAllSettings(nextEnt, ui, null);
      setBaselineEnterprise(nextEnt);
      setEnt(nextEnt);
      onSaved(nextEnt, ui);
      syncInitialAppearanceSnapshot(ui);
      await api.saveWebhook(buildDraftWebhook());
      resetWebhookForm();
      setShowWebhookForm(false);
      reloadExtras();
      onToast("推送通道已保存");
    } catch (e) {
      onToast(String(e));
    }
  };

  const handleTestWebhook = async (target: WebhookConfig, key: string) => {
    setTestingWhKey(key);
    try {
      await api.testWebhookPush(target);
      onToast(`测试验证码 (849206) 已推送至「${target.name}」`);
    } catch (e) {
      onToast(`测试推送失败：${String(e)}`);
    } finally {
      setTestingWhKey(null);
    }
  };

  const handleCreateRule = async () => {
    try {
      await api.saveAutomationRule({
        ruleId: null,
        name: ruleName.trim(),
        pattern: rulePattern.trim(),
        senderFilter: ruleSenderFilter.trim(),
        subjectFilter: ruleSubjectFilter.trim(),
        extractBefore: ruleExtractBefore.trim(),
        extractAfter: ruleExtractAfter.trim(),
        autoVisitLinks: ruleAutoVisitLinks,
        setMessageNote: ruleMessageNote.trim(),
        action: ruleAction,
        targetFolder: ruleTarget.trim(),
        webhookId: ruleWebhookId ? Number(ruleWebhookId) : null,
        forwardTo: ruleForward.trim(),
        enabled: true,
      });
      setRuleName("");
      setRulePattern("");
      setRuleSenderFilter("");
      setRuleSubjectFilter("");
      setRuleExtractBefore("");
      setRuleExtractAfter("");
      setRuleAutoVisitLinks(false);
      setRuleMessageNote("");
      setRuleForward("");
      setShowRuleForm(false);
      reloadExtras();
      onToast("自动化规则已保存");
    } catch (e) {
      onToast(String(e));
    }
  };

  return (
    <ModalShell
      onClose={handleCancelWithRollback}
      maxWidthPx={760}
      heightClass="h-[min(calc(560px*var(--md-scale,1)),86vh)]"
    >
      {/* 纯净克制顶栏：使用专属控制滑块徽标，彻底告别 Gemini 四角星图标 */}
      <div className="flex items-center justify-between border-b border-slate-200/70 dark:border-white/[0.08] px-4 py-2.5 shrink-0">
        <div className="flex items-center gap-2.5">
          <div className="md-active-pill flex h-6 w-6 shrink-0 items-center justify-center rounded-lg border">
            <SlidersHorizontal className="md-text-accent h-3.5 w-3.5" />
          </div>
          <h3 className="text-sm font-bold text-slate-900 dark:text-white">
            系统设置
          </h3>
        </div>
        <button
          type="button"
          onClick={handleCancelWithRollback}
          className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 transition cursor-pointer"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="flex-1 flex min-h-0">
        {/* 左侧分区式导航栏 */}
        <LayoutGroup
          id={isWarmup ? "settings-modal-nav-warmup" : "settings-modal-nav"}
        >
          <nav className="w-[11.8rem] shrink-0 border-r border-slate-200/70 dark:border-white/[0.08] px-2.5 py-2.5 space-y-3 bg-slate-50/70 dark:bg-white/[0.018] overflow-y-auto select-none">
            {NAV_GROUPS.map((grp) => (
              <div key={grp.group} className="space-y-0.5">
                <div
                  title={tr(grp.group)}
                  className="md-fs-2xs px-2.5 pb-1 font-semibold tracking-wider text-slate-400 dark:text-slate-500 truncate"
                >
                  {grp.group}
                </div>
                {grp.items.map((t) => {
                  const Icon = t.icon;
                  const active = activeNav === t.id;
                  return (
                    <button
                      key={t.id}
                      type="button"
                      title={tr(t.label)}
                      onClick={() => handleSelectNav(t.id)}
                      className={`relative flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 text-left text-xs whitespace-nowrap transition-colors cursor-pointer ${
                        active
                          ? "md-text-accent font-bold"
                          : "font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-200/55 dark:hover:bg-white/[0.045]"
                      }`}
                    >
                      {active && (
                        <motion.div
                          layoutId={
                            isWarmup ? undefined : "settingsActiveNav"
                          }
                          transition={NAV_INDICATOR_SPRING}
                          className="md-active-pill absolute inset-0 rounded-xl border"
                        />
                      )}
                      <Icon className="relative z-10 h-3.5 w-3.5 shrink-0" />
                      <span title={tr(t.label)} className="relative z-10 truncate">
                        {t.label}
                      </span>
                    </button>
                  );
                })}
              </div>
            ))}
          </nav>
        </LayoutGroup>

        {/* 右侧独立滚动舞台：每个面板独占绝对定位层，零高度跳变、零文字叠影 */}
        <div className="relative flex-1 min-w-0 overflow-hidden">
          <AnimatePresence custom={navDir} initial={false}>
            <motion.div
              key={activeNav}
              custom={navDir}
              variants={SETTINGS_PANE_VARIANTS}
              initial="enter"
              animate="center"
              exit="exit"
              className="absolute inset-0 overflow-y-auto px-5 py-4 text-xs space-y-4"
            >
              {/* ==================== 1. 外观与主题 ==================== */}
              {activeNav === "appearance" &&
                (() => {
                  const curTheme = getThemeById(ui.themeId);
                  const lightThemeDef = getThemeById(
                    ui.preferredLightTheme ||
                      (curTheme.isDark
                        ? PAIRED_THEME_MAP[curTheme.id]
                        : curTheme.id),
                  );
                  const darkThemeDef = getThemeById(
                    ui.preferredDarkTheme ||
                      (curTheme.isDark
                        ? curTheme.id
                        : PAIRED_THEME_MAP[curTheme.id]),
                  );
                  const activeMode: ThemeMode =
                    ui.themeMode === "system" ||
                    ui.themeMode === "light" ||
                    ui.themeMode === "dark"
                      ? ui.themeMode
                      : curTheme.isDark
                        ? "dark"
                        : "light";

                  return (
                    <>
                      <PaneHeader
                        title="外观与主题"
                        subtitle="定制应用界面语言、明暗联动、主题色彩与全局排版比例"
                      />

                      <SettingGroup title="语言与明暗联动">
                        <SettingRow
                          title="界面显示语言"
                          desc="首次启动自动跟随系统语言，切换后免重启即时生效"
                        >
                          <UiSelect
                            size="sm"
                            className="w-52"
                            value={ui.language || "system"}
                            onChange={(val) =>
                              updateUiLive({ language: val as AppLanguage })
                            }
                            options={[
                              {
                                value: "system",
                                label: `${tr("跟随系统")} (${LOCALE_NATIVE_LABELS[detectSystemLocale()]})`,
                              },
                              { value: "zh-CN", label: "简体中文" },
                              { value: "zh-TW", label: "繁體中文" },
                              { value: "en", label: "English" },
                              { value: "ja", label: "日本語" },
                              { value: "ko", label: "한국어" },
                              { value: "ru", label: "Русский" },
                              { value: "es", label: "Español" },
                              { value: "fr", label: "Français" },
                            ]}
                          />
                        </SettingRow>

                        <SettingRow
                          title="明暗切换模式"
                          desc={`当前日夜配对：${lightThemeDef.name} ⇄ ${darkThemeDef.name}`}
                        >
                          <div className="inline-flex items-center rounded-xl bg-slate-200/65 dark:bg-white/[0.06] p-0.5">
                            {(
                              [
                                {
                                  id: "system" as const,
                                  label: "跟随系统",
                                  Icon: Monitor,
                                },
                                {
                                  id: "light" as const,
                                  label: "浅色",
                                  Icon: Sun,
                                },
                                {
                                  id: "dark" as const,
                                  label: "深色",
                                  Icon: Moon,
                                },
                              ] as const
                            ).map(({ id, label, Icon }) => {
                              const modeActive = activeMode === id;
                              return (
                                <button
                                  key={id}
                                  type="button"
                                  onClick={(ev) => {
                                    const rect = (
                                      ev.currentTarget as HTMLElement
                                    ).getBoundingClientRect();
                                    const nextUi = computeUiAfterSettingMode(
                                      ui,
                                      id,
                                    );
                                    setUi(nextUi);
                                    onSelectThemeModeLive(id, {
                                      x: rect.left + rect.width / 2,
                                      y: rect.top + rect.height / 2,
                                    });
                                    reapplyDraftFontPrefs(nextUi);
                                  }}
                                  className={`md-fs-xs relative inline-flex items-center gap-1 rounded-lg px-2.5 py-1 font-bold transition cursor-pointer whitespace-nowrap ${
                                    modeActive
                                      ? "md-text-accent"
                                      : "text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
                                  }`}
                                >
                                  {modeActive && (
                                    <motion.span
                                      layoutId={
                                        isWarmup
                                          ? undefined
                                          : "settingsThemeModePill"
                                      }
                                      transition={SPRING_FAST}
                                      className="md-pane-1 absolute inset-0 rounded-lg shadow-2xs"
                                    />
                                  )}
                                  <Icon className="relative z-10 h-3.5 w-3.5 shrink-0" />
                                  <span className="relative z-10">{label}</span>
                                </button>
                              );
                            })}
                          </div>
                        </SettingRow>

                        <div className="p-3.5 space-y-2">
                          <div className="flex items-center justify-between">
                            <span className="md-fs-xs font-medium text-slate-500 dark:text-slate-400">
                              点选卡片即时预览（上排 4 款浅色 · 下排 4 款深色）
                            </span>
                          </div>
                          <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
                            {THEMES.map((t) => {
                              const active = ui.themeId === t.id;
                              const paired =
                                !active &&
                                (t.id === lightThemeDef.id ||
                                  t.id === darkThemeDef.id);
                              return (
                                <motion.button
                                  key={t.id}
                                  type="button"
                                  whileHover={{ y: -1 }}
                                  whileTap={{ scale: 0.97 }}
                                  onClick={(ev) => {
                                    const rect = (
                                      ev.currentTarget as HTMLElement
                                    ).getBoundingClientRect();
                                    const nextUi = computeUiAfterPickingTheme(
                                      ui,
                                      t.id,
                                    );
                                    setUi(nextUi);
                                    onSelectThemeLive(t.id, {
                                      x: rect.left + rect.width / 2,
                                      y: rect.top + rect.height / 2,
                                    });
                                    reapplyDraftFontPrefs(nextUi);
                                  }}
                                  style={
                                    active
                                      ? {
                                          borderColor: t.accentSwatch,
                                          boxShadow: `0 0 0 1px ${t.accentSwatch}40`,
                                        }
                                      : undefined
                                  }
                                  className={`relative flex flex-col rounded-xl border p-2 text-left transition cursor-pointer ${
                                    active
                                      ? "md-active-pill"
                                      : paired
                                        ? "border-slate-300/90 dark:border-white/18 bg-white/80 dark:bg-white/[0.04]"
                                        : "border-slate-200/80 dark:border-white/10 bg-white/50 dark:bg-white/[0.02] hover:border-slate-300 dark:hover:border-white/20"
                                  }`}
                                >
                                  <div
                                    className="mb-1.5 h-8 w-full rounded-lg border border-black/8 dark:border-white/10 p-1.5 flex flex-col justify-between overflow-hidden"
                                    style={{ backgroundColor: t.canvasSwatch }}
                                  >
                                    <div className="flex items-center justify-between">
                                      <div className="flex items-center gap-1">
                                        <BrandLogoMark
                                          themeId={t.id}
                                          className="h-3 w-3 shrink-0"
                                          withShadow={false}
                                        />
                                        <span
                                          className="h-1.5 w-1.5 rounded-full"
                                          style={{
                                            backgroundColor: t.accentSwatch,
                                          }}
                                        />
                                      </div>
                                      {paired && (
                                        <span
                                          className={`md-fs-2xs rounded px-1 font-semibold leading-tight ${
                                            t.isDark
                                              ? "bg-white/15 text-white"
                                              : "bg-black/8 text-slate-700"
                                          }`}
                                        >
                                          配对
                                        </span>
                                      )}
                                    </div>
                                    <div
                                      className="h-2.5 w-full rounded border border-black/5 dark:border-white/10 flex items-center px-1"
                                      style={{ backgroundColor: t.cardSwatch }}
                                    >
                                      <div
                                        className="h-1 w-5 rounded-full"
                                        style={{
                                          background: `linear-gradient(90deg, ${t.accentSwatch}, ${t.accentSecondary})`,
                                        }}
                                      />
                                    </div>
                                  </div>

                                  <div className="flex items-center justify-between gap-1">
                                    <span className="font-bold text-slate-900 dark:text-white truncate">
                                      {t.name}
                                    </span>
                                    {active && (
                                      <span
                                        className="h-2 w-2 shrink-0 rounded-full"
                                        style={{
                                          backgroundColor: t.accentSwatch,
                                          boxShadow: `0 0 6px ${t.accentSwatch}`,
                                        }}
                                      />
                                    )}
                                  </div>
                                  <span className="md-fs-2xs text-slate-400 truncate">
                                    {t.subtitle}
                                  </span>
                                </motion.button>
                              );
                            })}
                          </div>
                        </div>
                      </SettingGroup>

                      <SettingGroup title="字体与视觉动效">
                        <SettingRow
                          title="全局字号缩放"
                          desc="表格、侧栏与卡片布局随字号等比自适应"
                        >
                          <div className="flex items-center gap-1.5">
                            <div className="hidden sm:inline-flex items-center rounded-xl bg-slate-200/65 dark:bg-white/[0.06] p-0.5">
                              {[10, 12, 14, 16].map((pt) => {
                                const active = ui.fontSize === pt;
                                return (
                                  <button
                                    key={pt}
                                    type="button"
                                    onClick={() =>
                                      updateUiLive({ fontSize: pt })
                                    }
                                    className={`md-fs-xs relative rounded-lg px-2 py-1 font-bold tabular-nums transition cursor-pointer ${
                                      active
                                        ? "md-text-accent"
                                        : "text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
                                    }`}
                                  >
                                    {active && (
                                      <motion.span
                                        layoutId={
                                          isWarmup
                                            ? undefined
                                            : "settingsFontSizePill"
                                        }
                                        transition={SPRING_FAST}
                                        className="md-pane-1 absolute inset-0 rounded-lg shadow-2xs"
                                      />
                                    )}
                                    <span className="relative z-10">{pt}</span>
                                  </button>
                                );
                              })}
                            </div>
                            <div className="inline-flex items-center gap-1 rounded-xl border border-slate-200/90 dark:border-white/10 bg-white/85 dark:bg-white/[0.04] px-1.5 py-0.5">
                              <button
                                type="button"
                                onClick={() =>
                                  updateUiLive({
                                    fontSize: Math.max(9, ui.fontSize - 1),
                                  })
                                }
                                className="rounded-md p-1 text-slate-500 hover:bg-slate-100 dark:hover:bg-white/10 cursor-pointer"
                              >
                                <Minus className="h-3 w-3" />
                              </button>
                              <span className="min-w-[2.6rem] text-center font-bold tabular-nums text-slate-800 dark:text-white">
                                {ui.fontSize} pt
                              </span>
                              <button
                                type="button"
                                onClick={() =>
                                  updateUiLive({
                                    fontSize: Math.min(18, ui.fontSize + 1),
                                  })
                                }
                                className="rounded-md p-1 text-slate-500 hover:bg-slate-100 dark:hover:bg-white/10 cursor-pointer"
                              >
                                <Plus className="h-3 w-3" />
                              </button>
                            </div>
                          </div>
                        </SettingRow>

                        <SettingRow
                          title="界面显示字体"
                          desc="全局中英文无衬线字体族"
                        >
                          <UiSelect
                            size="sm"
                            className="w-48"
                            value={ui.fontFamily}
                            onChange={(val) =>
                              updateUiLive({ fontFamily: val })
                            }
                            options={[
                              { value: "", label: "系统推荐 (微软雅黑 UI)" },
                              {
                                value: '"Microsoft YaHei UI", sans-serif',
                                label: "Microsoft YaHei UI",
                              },
                              {
                                value: '"Segoe UI", sans-serif',
                                label: "Segoe UI",
                              },
                              {
                                value: '"Noto Sans CJK SC", sans-serif',
                                label: "Noto Sans CJK SC",
                              },
                            ]}
                          />
                        </SettingRow>

                        <SettingRow
                          title="文字字重"
                          desc="调节界面整体文字粗细与对比度"
                        >
                          <div className="inline-flex items-center rounded-xl bg-slate-200/65 dark:bg-white/[0.06] p-0.5">
                            {(
                              [
                                { w: 400, label: "标准" },
                                { w: 500, label: "清晰" },
                                { w: 600, label: "半粗" },
                              ] as const
                            ).map((opt) => {
                              const active = ui.fontWeight === opt.w;
                              return (
                                <button
                                  key={opt.w}
                                  type="button"
                                  onClick={() =>
                                    updateUiLive({ fontWeight: opt.w })
                                  }
                                  className={`md-fs-xs relative rounded-lg px-2.5 py-1 font-semibold transition cursor-pointer ${
                                    active
                                      ? "md-text-accent"
                                      : "text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
                                  }`}
                                >
                                  {active && (
                                    <motion.span
                                      layoutId={
                                        isWarmup
                                          ? undefined
                                          : "settingsFontWeightPill"
                                      }
                                      transition={SPRING_FAST}
                                      className="md-pane-1 absolute inset-0 rounded-lg shadow-2xs"
                                    />
                                  )}
                                  <span className="relative z-10">
                                    {opt.label}
                                  </span>
                                </button>
                              );
                            })}
                          </div>
                        </SettingRow>

                        <SettingRow
                          title="启动开场动画"
                          desc="冷启动时展示简短品牌过渡动画（单击画面可跳过）"
                          onClickRow={() =>
                            handleToggleLaunchAnim(ui.launchAnimation === false)
                          }
                        >
                          <div className="flex items-center gap-2">
                            {onPreviewLaunchAnimation && (
                              <button
                                type="button"
                                onClick={handlePreviewLaunchAnimClick}
                                className="md-fs-xs md-active-pill md-text-accent inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 font-bold hover:opacity-85 transition cursor-pointer"
                              >
                                <Play className="h-3 w-3 fill-current" />
                                <span>预览</span>
                              </button>
                            )}
                            <UiSwitch
                              checked={ui.launchAnimation !== false}
                              onChange={handleToggleLaunchAnim}
                            />
                          </div>
                        </SettingRow>
                      </SettingGroup>
                    </>
                  );
                })()}

              {/* ==================== 2. 常规与安全 ==================== */}
              {activeNav === "dashboard" && (
                <>
                  <PaneHeader
                    title="常规与安全"
                    subtitle="管理开机自启、托盘热键、隐私锁屏防窥与概览快捷入口"
                  />

                  <SettingGroup
                    title={`${IS_MAC ? "macOS" : "Windows"} 启动与驻留行为`}
                  >
                    <SettingRow
                      title="开机自动启动"
                      desc={`登录 ${IS_MAC ? "macOS" : "Windows"} 时自动运行 MailDesk（无需管理员权限）`}
                      onClickRow={() =>
                        setEnt({
                          ...ent,
                          autoStartEnabled: !ent.autoStartEnabled,
                        })
                      }
                    >
                      <UiSwitch
                        checked={ent.autoStartEnabled}
                        onChange={(on) =>
                          setEnt({ ...ent, autoStartEnabled: on })
                        }
                      />
                    </SettingRow>

                    {ent.autoStartEnabled && (
                      <SettingRow
                        title="开机自启时静默隐藏到托盘"
                        desc="后台保持秒级接码与定时收信，不直接弹出主窗口"
                        onClickRow={() =>
                          setEnt({
                            ...ent,
                            startMinimized: !ent.startMinimized,
                          })
                        }
                      >
                        <UiSwitch
                          checked={ent.startMinimized}
                          onChange={(on) =>
                            setEnt({ ...ent, startMinimized: on })
                          }
                        />
                      </SettingRow>
                    )}

                    <SettingRow
                      title="关闭主窗口时"
                      desc="点击右上角关闭按钮的默认行为"
                    >
                      <UiSelect
                        size="sm"
                        className="w-44"
                        value={ent.closeAction}
                        onChange={(val) =>
                          setEnt({
                            ...ent,
                            closeAction: val as "ask" | "tray" | "exit",
                          })
                        }
                        options={[
                          { value: "ask", label: "每次弹窗询问" },
                          { value: "tray", label: "最小化到系统托盘" },
                          { value: "exit", label: "直接退出程序" },
                        ]}
                      />
                    </SettingRow>

                    {!IS_MAC && (
                      <>
                        <SettingRow
                          title="系统全局快捷键"
                          desc="Alt+X 呼出或隐藏窗口 · Ctrl+Alt+C 一键复制最新验证码"
                          onClickRow={() =>
                            setEnt({
                              ...ent,
                              globalHotkeysEnabled: !(
                                ent.globalHotkeysEnabled ?? true
                              ),
                            })
                          }
                        >
                          <UiSwitch
                            checked={ent.globalHotkeysEnabled ?? true}
                            onChange={(on) =>
                              setEnt({ ...ent, globalHotkeysEnabled: on })
                            }
                          />
                        </SettingRow>

                        <SettingRow
                          title="托盘后台深度省内存"
                          desc="隐藏至托盘超过 25 秒自动修剪进程工作集内存"
                          onClickRow={() =>
                            setEnt({
                              ...ent,
                              trayMemorySaver: !(ent.trayMemorySaver ?? true),
                            })
                          }
                        >
                          <UiSwitch
                            checked={ent.trayMemorySaver ?? true}
                            onChange={(on) =>
                              setEnt({ ...ent, trayMemorySaver: on })
                            }
                          />
                        </SettingRow>
                      </>
                    )}
                  </SettingGroup>

                  <SettingGroup title="隐私防窥与剪贴板保护">
                    <SettingRow
                      title="应用级 PIN 码锁屏"
                      badge={ent.appLockPinHash ? "已启用" : undefined}
                      desc="启动软件或按 Ctrl+L 锁定界面，后台收码与刷票照常运行"
                    >
                      <button
                        type="button"
                        onClick={() => setShowPinEditor((v) => !v)}
                        className="md-fs-xs rounded-xl border border-slate-200 dark:border-white/12 bg-white/90 dark:bg-white/[0.05] px-3 py-1.5 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/10 transition cursor-pointer"
                      >
                        {showPinEditor
                          ? "收起"
                          : ent.appLockPinHash
                            ? "修改 / 关闭"
                            : "设置 PIN 锁"}
                      </button>
                    </SettingRow>

                    <AnimatePresence initial={false}>
                      {showPinEditor && (
                        <motion.div
                          initial={{ opacity: 0, height: 0 }}
                          animate={{ opacity: 1, height: "auto" }}
                          exit={{ opacity: 0, height: 0 }}
                          transition={{
                            duration: 0.18,
                            ease: [0.22, 1, 0.36, 1],
                          }}
                          className="overflow-hidden"
                        >
                          <div className="px-4 py-3 bg-white/50 dark:bg-black/15 space-y-2">
                            <div className="flex flex-wrap items-center gap-2">
                              {ent.appLockPinHash && (
                                <input
                                  type="password"
                                  value={currentPinInput}
                                  onChange={(e) =>
                                    setCurrentPinInput(e.target.value)
                                  }
                                  placeholder="当前旧 PIN 码"
                                  className={`${INPUT_CLS} !w-36`}
                                />
                              )}
                              <input
                                type="password"
                                value={newPinInput}
                                onChange={(e) => setNewPinInput(e.target.value)}
                                placeholder={
                                  ent.appLockPinHash
                                    ? "新 PIN 码 (4-12 位)"
                                    : "输入 PIN 码 (4-12 位)"
                                }
                                className={`${INPUT_CLS} !w-44`}
                              />
                              <motion.button
                                type="button"
                                whileTap={{ scale: 0.96 }}
                                disabled={
                                  savingPin ||
                                  newPinInput.trim().length < 4 ||
                                  (Boolean(ent.appLockPinHash) &&
                                    !currentPinInput.trim())
                                }
                                onClick={async () => {
                                  setSavingPin(true);
                                  try {
                                    const updated = await api.setAppLockPin(
                                      newPinInput.trim(),
                                      currentPinInput.trim() || undefined,
                                    );
                                    setEnt((prev) => ({
                                      ...prev,
                                      appLockPinHash: updated.appLockPinHash,
                                    }));
                                    onPinSettingsUpdated?.(updated);
                                    setCurrentPinInput("");
                                    setNewPinInput("");
                                    setShowPinEditor(false);
                                    onToast("应用锁 PIN 码已生效");
                                  } catch (e) {
                                    onToast(`设置 PIN 码失败：${String(e)}`);
                                  } finally {
                                    setSavingPin(false);
                                  }
                                }}
                                className="md-accent-gradient rounded-xl px-3.5 py-1.5 font-semibold text-white disabled:opacity-40 cursor-pointer whitespace-nowrap"
                              >
                                {ent.appLockPinHash ? "确认修改" : "立即启用"}
                              </motion.button>

                              {ent.appLockPinHash && (
                                <button
                                  type="button"
                                  disabled={savingPin || !currentPinInput.trim()}
                                  onClick={async () => {
                                    setSavingPin(true);
                                    try {
                                      const updated = await api.setAppLockPin(
                                        "",
                                        currentPinInput.trim(),
                                      );
                                      setEnt((prev) => ({
                                        ...prev,
                                        appLockPinHash: "",
                                      }));
                                      onPinSettingsUpdated?.(updated);
                                      setCurrentPinInput("");
                                      setNewPinInput("");
                                      setShowPinEditor(false);
                                      onToast("已关闭应用级 PIN 码锁屏");
                                    } catch (e) {
                                      onToast(`关闭 PIN 锁失败：${String(e)}`);
                                    } finally {
                                      setSavingPin(false);
                                    }
                                  }}
                                  className="rounded-xl border border-red-200 dark:border-red-500/25 bg-red-500/8 px-3 py-1.5 font-semibold text-red-600 dark:text-red-400 hover:bg-red-500/15 disabled:opacity-40 transition cursor-pointer whitespace-nowrap"
                                >
                                  关闭锁屏
                                </button>
                              )}
                            </div>
                          </div>
                        </motion.div>
                      )}
                    </AnimatePresence>

                    {ent.appLockPinHash && (
                      <SettingRow
                        title="闲置无操作自动上锁"
                        desc="离开电脑超过设定时间自动唤起锁屏"
                      >
                        <UiSelect
                          size="sm"
                          className="w-44"
                          value={String(ent.appLockAutoMinutes ?? 0)}
                          onChange={(val) =>
                            setEnt({
                              ...ent,
                              appLockAutoMinutes: Number(val) || 0,
                            })
                          }
                          options={[
                            { value: "0", label: "不自动上锁" },
                            { value: "1", label: "闲置 1 分钟" },
                            { value: "5", label: "闲置 5 分钟（推荐）" },
                            { value: "15", label: "闲置 15 分钟" },
                            { value: "30", label: "闲置 30 分钟" },
                            { value: "60", label: "闲置 60 分钟" },
                          ]}
                        />
                      </SettingRow>
                    )}

                    <SettingRow
                      title="敏感内容剪贴板阅后即焚"
                      desc="复制密码、Token 或验证码后超时自动清空系统剪贴板"
                      onClickRow={() =>
                        setEnt({
                          ...ent,
                          clipboardBurnSeconds:
                            (ent.clipboardBurnSeconds ?? 0) > 0 ? 0 : 45,
                        })
                      }
                    >
                      <div
                        className="flex items-center gap-2"
                        onClick={(e) => e.stopPropagation()}
                      >
                        {(ent.clipboardBurnSeconds ?? 0) > 0 && (
                          <UiSelect
                            size="sm"
                            className="w-24"
                            value={String(ent.clipboardBurnSeconds ?? 45)}
                            onChange={(val) =>
                              setEnt({
                                ...ent,
                                clipboardBurnSeconds: Number(val) || 45,
                              })
                            }
                            options={[
                              { value: "15", label: "15 秒" },
                              { value: "30", label: "30 秒" },
                              { value: "45", label: "45 秒" },
                              { value: "60", label: "60 秒" },
                            ]}
                          />
                        )}
                        <UiSwitch
                          checked={(ent.clipboardBurnSeconds ?? 0) > 0}
                          onChange={(on) =>
                            setEnt({
                              ...ent,
                              clipboardBurnSeconds: on ? 45 : 0,
                            })
                          }
                        />
                      </div>
                    </SettingRow>

                    {!IS_MAC && (
                      <SettingRow
                        title="防截屏与录屏隐私护盾"
                        badge="Windows"
                        desc="开启后窗口在截图、OBS 录屏及远程桌面画面中自动隐身"
                        onClickRow={() =>
                          setEnt({
                            ...ent,
                            privacyScreenShield: !(
                              ent.privacyScreenShield ?? false
                            ),
                          })
                        }
                      >
                        <UiSwitch
                          checked={ent.privacyScreenShield ?? false}
                          onChange={(on) =>
                            setEnt({ ...ent, privacyScreenShield: on })
                          }
                        />
                      </SettingRow>
                    )}
                  </SettingGroup>

                  <SettingGroup title="工作台概览页快捷指令槽位">
                    <div className="grid grid-cols-2 gap-2.5 p-3.5">
                      {[0, 1, 2, 3].map((slot) => (
                        <div key={slot} className="space-y-1">
                          <span className="md-fs-2xs font-semibold text-slate-500 dark:text-slate-400">
                            快捷槽位 {slot + 1}
                          </span>
                          <UiSelect
                            size="sm"
                            className="w-full"
                            value={
                              ent.dashboardQuickActions[slot] ??
                              QUICK_ACTION_OPTIONS[slot].id
                            }
                            onChange={(val) => {
                              const arr = [...ent.dashboardQuickActions];
                              while (arr.length < 4) {
                                arr.push(QUICK_ACTION_OPTIONS[arr.length].id);
                              }
                              arr[slot] = val;
                              setEnt({ ...ent, dashboardQuickActions: arr });
                            }}
                            options={QUICK_ACTION_OPTIONS.map((opt) => ({
                              value: opt.id,
                              label: opt.label,
                            }))}
                          />
                        </div>
                      ))}
                    </div>
                  </SettingGroup>
                </>
              )}

              {/* ==================== 3. 阅读与翻译 ==================== */}
              {activeNav === "translation" && (
                <>
                  <PaneHeader
                    title="阅读与翻译"
                    subtitle="管理邮件正文的深色护眼渲染、远程图片防护与一键翻译"
                  />

                  <SettingGroup title="正文渲染与图像安全">
                    <SettingRow
                      title="深色主题 HTML 邮件智能护眼"
                      desc="深色模式下柔和反色白底 HTML 邮件，同时保持图片与徽标原色"
                      onClickRow={() =>
                        setUi((prev) => ({
                          ...prev,
                          emailDarkMode:
                            prev.emailDarkMode === "light" ? "auto" : "light",
                        }))
                      }
                    >
                      <UiSwitch
                        checked={ui.emailDarkMode !== "light"}
                        onChange={(on) =>
                          setUi((prev) => ({
                            ...prev,
                            emailDarkMode: on ? "auto" : "light",
                          }))
                        }
                      />
                    </SettingRow>

                    <SettingRow
                      title="自动安全加载远程图片"
                      desc="通过文件魔数签名与公网 IP 安全校验后渲染外部图片"
                      onClickRow={() =>
                        setEnt({ ...ent, autoLoadImages: !ent.autoLoadImages })
                      }
                    >
                      <UiSwitch
                        checked={ent.autoLoadImages}
                        onChange={(on) =>
                          setEnt({ ...ent, autoLoadImages: on })
                        }
                      />
                    </SettingRow>
                  </SettingGroup>

                  <SettingGroup title="外文邮件一键翻译">
                    <SettingRow
                      title="默认翻译目标语言"
                      desc="阅读器内点击“翻译”按钮时的输出语种"
                    >
                      <UiSelect
                        size="sm"
                        className="w-48"
                        value={ent.translationLanguage}
                        onChange={(val) =>
                          setEnt({ ...ent, translationLanguage: val })
                        }
                        options={TRANSLATION_LANGUAGES.map((l) => ({
                          value: l.code,
                          label: `${l.label} (${l.code})`,
                        }))}
                      />
                    </SettingRow>

                    <SettingRow
                      title="调用翻译接口前弹窗确认"
                      desc="防止包含敏感验证码或私密内容的邮件被误发送至翻译服务"
                      onClickRow={() =>
                        setEnt({
                          ...ent,
                          translationConfirm: !ent.translationConfirm,
                        })
                      }
                    >
                      <UiSwitch
                        checked={ent.translationConfirm}
                        onChange={(on) =>
                          setEnt({ ...ent, translationConfirm: on })
                        }
                      />
                    </SettingRow>
                  </SettingGroup>
                </>
              )}

              {/* ==================== 4. 收件与接码 ==================== */}
              {activeNav === "fetch" && (
                <>
                  <PaneHeader
                    title="收件与接码"
                    subtitle="配置邮件同步目录、极速省流策略、验证码提取与远端后处理"
                  />

                  <SettingGroup title="同步目录与省流加速">
                    <SettingRow
                      title="同时扫描垃圾箱 / 废件箱"
                      desc="自动同步 Junk / Spam / Trash，防止验证码邮件漏收"
                      onClickRow={() =>
                        setEnt({ ...ent, includeSpecial: !ent.includeSpecial })
                      }
                    >
                      <UiSwitch
                        checked={ent.includeSpecial}
                        onChange={(on) =>
                          setEnt({ ...ent, includeSpecial: on })
                        }
                      />
                    </SettingRow>

                    <SettingRow
                      title="收信时自动将垃圾箱邮件移回收件箱"
                      badge="防误判捞信"
                      desc="发现垃圾箱 (Junk) 内有邮件时自动调用服务端接口移回主收件箱 (Inbox)，解除超链接与验证码屏蔽"
                      onClickRow={() =>
                        setEnt({
                          ...ent,
                          rescueJunkToInbox: !(ent.rescueJunkToInbox ?? false),
                        })
                      }
                    >
                      <UiSwitch
                        checked={ent.rescueJunkToInbox ?? false}
                        onChange={(on) =>
                          setEnt({ ...ent, rescueJunkToInbox: on })
                        }
                      />
                    </SettingRow>

                    <SettingRow
                      title="同步“已发送”邮件记录"
                      desc="用于本地发件归档查阅与工作台发件统计"
                      onClickRow={() =>
                        setEnt({
                          ...ent,
                          includeSent: !(ent.includeSent ?? true),
                        })
                      }
                    >
                      <UiSwitch
                        checked={ent.includeSent ?? true}
                        onChange={(on) => setEnt({ ...ent, includeSent: on })}
                      />
                    </SettingRow>

                    <SettingRow
                      title="仅接收最近邮件"
                      desc="服务端直接过滤陈年旧信，大幅加快老号批量取件速度"
                    >
                      <div className="inline-flex flex-wrap items-center gap-0.5 rounded-xl bg-slate-200/65 dark:bg-white/[0.06] p-0.5">
                        {(
                          [
                            { d: 0, label: "不限" },
                            { d: 1, label: "1天" },
                            { d: 3, label: "3天" },
                            { d: 7, label: "7天" },
                            { d: 15, label: "15天" },
                            { d: 30, label: "30天" },
                          ] as const
                        ).map((opt) => {
                          const active = (ent.fetchRecentDays ?? 0) === opt.d;
                          return (
                            <button
                              key={opt.d}
                              type="button"
                              onClick={() =>
                                setEnt({ ...ent, fetchRecentDays: opt.d })
                              }
                              className={`md-fs-xs relative rounded-lg px-2 py-1 font-semibold transition cursor-pointer ${
                                active
                                  ? "md-text-accent"
                                  : "text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
                              }`}
                            >
                              {active && (
                                <motion.span
                                  layoutId={
                                    isWarmup
                                      ? undefined
                                      : "settingsFetchDaysPill"
                                  }
                                  transition={SPRING_FAST}
                                  className="md-pane-1 absolute inset-0 rounded-lg shadow-2xs"
                                />
                              )}
                              <span className="relative z-10">{opt.label}</span>
                            </button>
                          );
                        })}
                      </div>
                    </SettingRow>

                    <SettingRow
                      title="极速轻量收信（仅拉邮件头与摘要）"
                      desc="跳过大正文与附件下载，显著节省动态代理流量"
                      onClickRow={() =>
                        setEnt({
                          ...ent,
                          fetchHeadersOnly: !(ent.fetchHeadersOnly ?? false),
                        })
                      }
                    >
                      <UiSwitch
                        checked={ent.fetchHeadersOnly ?? false}
                        onChange={(on) =>
                          setEnt({ ...ent, fetchHeadersOnly: on })
                        }
                      />
                    </SettingRow>

                    <SettingRow
                      title="单目录最多拉取封数"
                      desc="收件箱、垃圾箱与已发送各自独立计算（0 为不限）"
                    >
                      <input
                        type="text"
                        inputMode="numeric"
                        value={getNumInputDisplay("maxMessages", ent.maxMessages)}
                        onChange={(e) =>
                          handleNumDraftChange(
                            "maxMessages",
                            e.target.value,
                            0,
                            100000,
                            (n) => setEnt((prev) => ({ ...prev, maxMessages: n })),
                          )
                        }
                        onBlur={() =>
                          handleNumDraftBlur(
                            "maxMessages",
                            ent.maxMessages,
                            0,
                            100000,
                            0,
                            (n) => setEnt((prev) => ({ ...prev, maxMessages: n })),
                          )
                        }
                        className={`${INPUT_CLS} !w-24 text-center tabular-nums`}
                      />
                    </SettingRow>

                    <SettingRow
                      title="主扫描目录名称"
                      desc="多个目录用逗号分隔，默认 INBOX"
                    >
                      <input
                        value={foldersInput}
                        onChange={(e) => setFoldersInput(e.target.value)}
                        className={`${INPUT_CLS} !w-44`}
                      />
                    </SettingRow>
                  </SettingGroup>

                  <SettingGroup title="验证码提取与归档">
                    <SettingRow
                      title="秒级接码自动复制"
                      desc="开启实时监听的邮箱收到新验证码时自动写入系统剪贴板"
                      onClickRow={() =>
                        setEnt({
                          ...ent,
                          autoCopyCodeOnIdle: !ent.autoCopyCodeOnIdle,
                        })
                      }
                    >
                      <UiSwitch
                        checked={ent.autoCopyCodeOnIdle}
                        onChange={(on) =>
                          setEnt({ ...ent, autoCopyCodeOnIdle: on })
                        }
                      />
                    </SettingRow>

                    <SettingRow
                      title="落盘保存原始 .eml 文件"
                      desc="关闭后仅存入本地加密数据库，节省长期磁盘占用"
                      onClickRow={() =>
                        setEnt({ ...ent, saveEml: !ent.saveEml })
                      }
                    >
                      <UiSwitch
                        checked={ent.saveEml}
                        onChange={(on) => setEnt({ ...ent, saveEml: on })}
                      />
                    </SettingRow>

                    <div>
                      <button
                        type="button"
                        onClick={() => setShowAdvancedExtract((v) => !v)}
                        className="flex w-full items-center justify-between px-4 py-2.5 text-left hover:bg-slate-100/65 dark:hover:bg-white/[0.028] transition cursor-pointer"
                      >
                        <div className="flex items-center gap-2">
                          <span className="font-semibold text-slate-800 dark:text-slate-100">
                            高级提取关键词与自定义正则
                          </span>
                          <span className="md-fs-2xs rounded-md bg-slate-200/75 dark:bg-white/10 px-1.5 py-0.5 text-slate-500 dark:text-slate-400">
                            {ent.extractPattern.trim()
                              ? "已启用自定义正则"
                              : "默认内置智能引擎"}
                          </span>
                        </div>
                        <ChevronDown
                          className={`h-3.5 w-3.5 text-slate-400 transition-transform ${
                            showAdvancedExtract ? "rotate-180" : ""
                          }`}
                        />
                      </button>

                      <AnimatePresence initial={false}>
                        {showAdvancedExtract && (
                          <motion.div
                            initial={{ opacity: 0, height: 0 }}
                            animate={{ opacity: 1, height: "auto" }}
                            exit={{ opacity: 0, height: 0 }}
                            transition={{
                              duration: 0.18,
                              ease: [0.22, 1, 0.36, 1],
                            }}
                            className="overflow-hidden"
                          >
                            <div className="px-4 pb-3.5 pt-1 space-y-2.5 bg-white/45 dark:bg-black/15">
                              <div>
                                <label className="md-fs-2xs block mb-1 font-semibold text-slate-500 dark:text-slate-400">
                                  提取触发关键词（逗号分隔）
                                </label>
                                <input
                                  value={keywordsInput}
                                  onChange={(e) =>
                                    setKeywordsInput(e.target.value)
                                  }
                                  className={INPUT_CLS}
                                />
                              </div>
                              <div>
                                <label className="md-fs-2xs block mb-1 font-semibold text-slate-500 dark:text-slate-400">
                                  自定义提取正则（可选，留空使用内置验证码与激活链接引擎）
                                </label>
                                <input
                                  value={ent.extractPattern}
                                  onChange={(e) =>
                                    setEnt({
                                      ...ent,
                                      extractPattern: e.target.value,
                                    })
                                  }
                                  placeholder="例如：CODE-[0-9]{6}"
                                  className={`${INPUT_CLS} font-mono`}
                                />
                              </div>
                            </div>
                          </motion.div>
                        )}
                      </AnimatePresence>
                    </div>
                  </SettingGroup>

                  <SettingGroup title="远端服务器后处理">
                    <SettingRow
                      title="拉取后对远端邮件执行动作"
                      desc="默认只读安全模式，不改动服务器原邮件状态"
                    >
                      <UiSelect
                        size="sm"
                        className="w-48"
                        value={ent.postAction}
                        onChange={(val) =>
                          setEnt({ ...ent, postAction: val as PostAction })
                        }
                        options={[
                          { value: "none", label: "不执行修改（只读安全）" },
                          { value: "mark_read", label: "标记远端为已读" },
                          { value: "move", label: "移动至指定目录" },
                          { value: "delete", label: "删除远端匹配邮件" },
                        ]}
                      />
                    </SettingRow>

                    {ent.postAction === "move" && (
                      <SettingRow
                        title="远端目标目录名称"
                        desc="需已存在于远端 IMAP / Graph 邮箱中"
                      >
                        <input
                          value={ent.actionTarget}
                          onChange={(e) =>
                            setEnt({ ...ent, actionTarget: e.target.value })
                          }
                          placeholder="Archive"
                          className={`${INPUT_CLS} !w-40`}
                        />
                      </SettingRow>
                    )}

                    {ent.postAction !== "none" && (
                      <SettingRow
                        title="确认允许执行远端修改"
                        desc="安全锁：开启后上述远端已读、移动或删除动作才会实际执行"
                        onClickRow={() =>
                          setEnt({
                            ...ent,
                            confirmActions: !ent.confirmActions,
                          })
                        }
                      >
                        <UiSwitch
                          checked={ent.confirmActions}
                          onChange={(on) =>
                            setEnt({ ...ent, confirmActions: on })
                          }
                        />
                      </SettingRow>
                    )}
                  </SettingGroup>
                </>
              )}

              {/* ==================== 5. 代理池管理 ==================== */}
              {activeNav === "proxy" && (
                <>
                  <PaneHeader
                    title="代理池管理"
                    subtitle="配置全局代理轮询、单 IP 带载上限与节点并发测速"
                    extra={
                      <div className="flex items-center gap-1.5">
                        <motion.button
                          type="button"
                          whileTap={{ scale: 0.96 }}
                          disabled={testingProxies || proxies.length === 0}
                          onClick={handleSpeedTestAll}
                          className="md-fs-xs inline-flex items-center gap-1 rounded-xl bg-emerald-600 hover:bg-emerald-500 px-2.5 py-1.5 font-semibold text-white shadow-2xs disabled:opacity-40 transition cursor-pointer"
                        >
                          <Gauge className="h-3 w-3" />
                          {testingProxies ? "测速中…" : "全部测速"}
                        </motion.button>
                        <motion.button
                          type="button"
                          whileTap={{ scale: 0.96 }}
                          disabled={proxies.length === 0}
                          onClick={handlePruneDeadProxies}
                          className="md-fs-xs inline-flex items-center gap-1 rounded-xl border border-red-400/35 bg-red-500/8 px-2.5 py-1.5 font-semibold text-red-600 dark:text-red-400 hover:bg-red-500/15 disabled:opacity-40 transition cursor-pointer"
                        >
                          <ShieldX className="h-3 w-3" />
                          剔除失效
                        </motion.button>
                      </div>
                    }
                  />

                  <SettingGroup title="轮询策略">
                    <SettingRow
                      title="启用全局代理池轮询"
                      desc="未绑定专属代理的账号自动轮换可用节点；已绑定账号固定走专属代理"
                      onClickRow={() =>
                        setEnt({
                          ...ent,
                          proxyFetchEnabled: !ent.proxyFetchEnabled,
                        })
                      }
                    >
                      <UiSwitch
                        checked={ent.proxyFetchEnabled}
                        onChange={(on) =>
                          setEnt({ ...ent, proxyFetchEnabled: on })
                        }
                      />
                    </SettingRow>

                    <SettingRow
                      title="单 IP 最大带载邮箱数"
                      desc="单个节点累计服务达 N 个账号后自动切换下一 IP，池满自动调 API 补池（0 为不限）"
                    >
                      <input
                        type="text"
                        inputMode="numeric"
                        value={getNumInputDisplay(
                          "proxyMaxAccountsPerIp",
                          ent.proxyMaxAccountsPerIp ?? 0,
                        )}
                        onChange={(e) =>
                          handleNumDraftChange(
                            "proxyMaxAccountsPerIp",
                            e.target.value,
                            0,
                            10000,
                            (n) =>
                              setEnt((prev) => ({
                                ...prev,
                                proxyMaxAccountsPerIp: n,
                              })),
                          )
                        }
                        onBlur={() =>
                          handleNumDraftBlur(
                            "proxyMaxAccountsPerIp",
                            ent.proxyMaxAccountsPerIp ?? 0,
                            0,
                            10000,
                            0,
                            (n) =>
                              setEnt((prev) => ({
                                ...prev,
                                proxyMaxAccountsPerIp: n,
                              })),
                          )
                        }
                        className={`${INPUT_CLS} !w-24 text-center tabular-nums`}
                      />
                    </SettingRow>

                    <SettingRow
                      title="启用前置中转代理（二级代理链）"
                      desc="本机先经前置代理（如 Clash / V2Ray）出境，再握手海外落地代理访问邮局"
                      onClickRow={() =>
                        setEnt({
                          ...ent,
                          upstreamProxyEnabled: !(
                            ent.upstreamProxyEnabled ?? false
                          ),
                        })
                      }
                    >
                      <UiSwitch
                        checked={ent.upstreamProxyEnabled ?? false}
                        onChange={(on) =>
                          setEnt({ ...ent, upstreamProxyEnabled: on })
                        }
                      />
                    </SettingRow>

                    {(ent.upstreamProxyEnabled ?? false) && (
                      <SettingRow
                        title="前置中转代理地址"
                        desc="支持 socks5://127.0.0.1:7890、http://127.0.0.1:7890 或 IP:端口:账号:密码"
                      >
                        <input
                          value={ent.upstreamProxyUrl ?? ""}
                          onChange={(e) =>
                            setEnt({
                              ...ent,
                              upstreamProxyUrl: e.target.value,
                            })
                          }
                          placeholder="socks5://127.0.0.1:7890"
                          className={`${INPUT_CLS} !w-48 sm:!w-60 max-w-full font-mono`}
                        />
                      </SettingRow>
                    )}
                  </SettingGroup>

                  <SettingGroup
                    title="添加与获取代理节点"
                    extra={
                      <div className="inline-flex items-center rounded-xl bg-slate-200/70 dark:bg-white/[0.06] p-0.5">
                        {(
                          [
                            { id: "batch" as const, label: "批量粘贴" },
                            { id: "api" as const, label: "动态 API" },
                            { id: "single" as const, label: "单条添加" },
                          ] as const
                        ).map((tab) => {
                          const active = proxyAddTab === tab.id;
                          return (
                            <button
                              key={tab.id}
                              type="button"
                              onClick={() => setProxyAddTab(tab.id)}
                              className={`md-fs-2xs relative rounded-lg px-2.5 py-1 font-bold transition cursor-pointer ${
                                active
                                  ? "md-text-accent"
                                  : "text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
                              }`}
                            >
                              {active && (
                                <motion.span
                                  layoutId={
                                    isWarmup
                                      ? undefined
                                      : "settingsProxyAddTabPill"
                                  }
                                  transition={SPRING_FAST}
                                  className="md-pane-1 absolute inset-0 rounded-lg shadow-2xs"
                                />
                              )}
                              <span className="relative z-10">{tab.label}</span>
                            </button>
                          );
                        })}
                      </div>
                    }
                  >
                    {proxyAddTab === "batch" && (
                      <div className="p-3.5 space-y-2.5">
                        <div className="flex items-center justify-between gap-2">
                          <span className="md-fs-xs text-slate-500 dark:text-slate-400">
                            <span>每行一条，支持格式：</span>
                            <code data-no-i18n="true" className="font-mono">
                              IP:Port
                            </code>
                            <span>{" / "}</span>
                            <code data-no-i18n="true" className="font-mono">
                              IP:Port:User:Pass
                            </code>
                          </span>
                          <UiSelect
                            size="sm"
                            className="w-32"
                            value={ent.proxyType}
                            onChange={(val) =>
                              setEnt({ ...ent, proxyType: val as ProxyType })
                            }
                            options={[
                              { value: "socks5", label: "SOCKS5 协议" },
                              { value: "http", label: "HTTP 协议" },
                            ]}
                          />
                        </div>
                        <div className="flex gap-2">
                          <textarea
                            rows={3}
                            value={proxyBatchText}
                            onChange={(e) => setProxyBatchText(e.target.value)}
                            placeholder={
                              "127.0.0.1:1080\n198.51.100.10:1080:user:pass"
                            }
                            className={`${INPUT_CLS} flex-1 p-2.5 font-mono`}
                          />
                          <motion.button
                            type="button"
                            whileTap={{ scale: 0.96 }}
                            disabled={!proxyBatchText.trim()}
                            onClick={handleBatchImportProxies}
                            className="md-accent-gradient self-end rounded-xl px-4 py-2 font-semibold text-white disabled:opacity-40 cursor-pointer shrink-0"
                          >
                            批量导入
                          </motion.button>
                        </div>
                      </div>
                    )}

                    {proxyAddTab === "api" && (
                      <div className="p-3.5 space-y-2.5">
                        <div className="flex gap-2">
                          <UiSelect
                            size="sm"
                            className="w-28 shrink-0"
                            value={ent.proxyType}
                            onChange={(val) =>
                              setEnt({ ...ent, proxyType: val as ProxyType })
                            }
                            options={[
                              { value: "socks5", label: "SOCKS5" },
                              { value: "http", label: "HTTP" },
                            ]}
                          />
                          <input
                            value={ent.proxyApiUrl ?? ""}
                            onChange={(e) =>
                              setEnt({ ...ent, proxyApiUrl: e.target.value })
                            }
                            placeholder="粘贴动态代理商 API 提取链接（支持按行 TXT 或 JSON）"
                            className={`${INPUT_CLS} flex-1 font-mono`}
                          />
                          <motion.button
                            type="button"
                            whileTap={{ scale: 0.96 }}
                            disabled={
                              fetchingProxyApi ||
                              !(ent.proxyApiUrl ?? "").trim()
                            }
                            onClick={handleFetchProxyApiNow}
                            className="md-accent-gradient inline-flex items-center gap-1 rounded-xl px-3.5 py-1.5 font-semibold text-white shrink-0 disabled:opacity-40 cursor-pointer"
                          >
                            <Zap className="h-3.5 w-3.5" />
                            {fetchingProxyApi ? "提取中…" : "立即提取"}
                          </motion.button>
                        </div>
                        <div
                          onClick={() =>
                            setEnt({
                              ...ent,
                              proxyApiReplacePool: !(
                                ent.proxyApiReplacePool ?? true
                              ),
                            })
                          }
                          className="flex items-center justify-between gap-2 pt-0.5 cursor-pointer select-none"
                        >
                          <span className="md-fs-xs text-slate-500 dark:text-slate-400">
                            提取新 IP 时自动清理未绑定账号的旧池节点
                          </span>
                          <UiSwitch
                            size="sm"
                            checked={ent.proxyApiReplacePool ?? true}
                            onChange={(on) =>
                              setEnt({ ...ent, proxyApiReplacePool: on })
                            }
                          />
                        </div>
                      </div>
                    )}

                    {proxyAddTab === "single" && (
                      <div className="p-3.5 space-y-2.5">
                        <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
                          <UiSelect
                            size="sm"
                            value={newProxyType}
                            onChange={(val) =>
                              setNewProxyType(val as ProxyType)
                            }
                            options={[
                              { value: "socks5", label: "SOCKS5" },
                              { value: "http", label: "HTTP" },
                            ]}
                          />
                          <input
                            value={newProxyHost}
                            onChange={(e) => setNewProxyHost(e.target.value)}
                            placeholder="主机 IP / 域名"
                            className={INPUT_CLS}
                          />
                          <input
                            type="text"
                            inputMode="numeric"
                            value={getNumInputDisplay(
                              "newProxyPort",
                              newProxyPort,
                            )}
                            onChange={(e) =>
                              handleNumDraftChange(
                                "newProxyPort",
                                e.target.value,
                                1,
                                65535,
                                setNewProxyPort,
                              )
                            }
                            onBlur={() =>
                              handleNumDraftBlur(
                                "newProxyPort",
                                newProxyPort,
                                1,
                                65535,
                                1080,
                                setNewProxyPort,
                              )
                            }
                            placeholder="端口"
                            className={`${INPUT_CLS} tabular-nums`}
                          />
                          <input
                            value={newProxyName}
                            onChange={(e) => setNewProxyName(e.target.value)}
                            placeholder="备注名称（可选）"
                            className={INPUT_CLS}
                          />
                        </div>
                        <div className="grid grid-cols-1 sm:grid-cols-3 gap-2 items-center">
                          <input
                            value={newProxyUser}
                            onChange={(e) => setNewProxyUser(e.target.value)}
                            placeholder="认证账号（可选）"
                            className={INPUT_CLS}
                          />
                          <input
                            type="password"
                            value={newProxyPass}
                            onChange={(e) => setNewProxyPass(e.target.value)}
                            placeholder="认证密码（可选）"
                            className={INPUT_CLS}
                          />
                          <div className="flex items-center justify-between gap-2 pl-1">
                            <div
                              onClick={() => setNewProxyDefault((v) => !v)}
                              className="inline-flex items-center gap-1.5 cursor-pointer select-none"
                            >
                              <UiSwitch
                                size="sm"
                                checked={newProxyDefault}
                                onChange={setNewProxyDefault}
                              />
                              <span className="md-fs-xs text-slate-600 dark:text-slate-300">
                                设为默认
                              </span>
                            </div>
                            <motion.button
                              type="button"
                              whileTap={{ scale: 0.96 }}
                              disabled={!newProxyHost.trim()}
                              onClick={handleAddSingleProxy}
                              className="md-accent-gradient inline-flex items-center gap-1 rounded-xl px-3.5 py-1.5 font-semibold text-white disabled:opacity-40 cursor-pointer"
                            >
                              <Plus className="h-3 w-3" /> 添加
                            </motion.button>
                          </div>
                        </div>
                      </div>
                    )}
                  </SettingGroup>

                  <SettingGroup title={`节点列表 (${proxies.length})`}>
                    {proxies.length > 0 ? (
                      <div className="max-h-44 overflow-y-auto divide-y divide-slate-200/60 dark:divide-white/[0.06]">
                        {proxies.map((p) => {
                          const checked = Boolean(p.lastCheckedAt);
                          const ms = p.latencyMs;
                          return (
                            <div
                              key={p.proxyId}
                              className="flex items-center justify-between gap-2 px-4 py-2"
                            >
                              <div className="flex items-center gap-2 min-w-0">
                                <span
                                  data-no-i18n="true"
                                  className="font-semibold truncate text-slate-800 dark:text-slate-100"
                                >
                                  {p.name || `${p.host}:${p.port}`}
                                </span>
                                <span
                                  data-no-i18n="true"
                                  className="md-fs-xs text-slate-400 truncate font-mono"
                                >
                                  {`${p.proxyType.toUpperCase()} · ${p.host}:${p.port}`}
                                </span>
                                {p.isDefault && (
                                  <span className="md-active-pill md-text-accent md-fs-2xs rounded-md border px-1.5 py-0.2 font-bold shrink-0">
                                    默认
                                  </span>
                                )}
                                {checked &&
                                  (ms != null ? (
                                    <span
                                      className={`md-fs-2xs rounded-full px-2 py-0.5 font-bold shrink-0 ${
                                        ms < 260
                                          ? "bg-emerald-500/15 text-emerald-600 dark:text-emerald-300"
                                          : "bg-amber-500/15 text-amber-600 dark:text-amber-300"
                                      }`}
                                    >
                                      {ms} ms
                                    </span>
                                  ) : (
                                    <span className="md-fs-2xs rounded-full bg-red-500/15 px-2 py-0.5 font-bold text-red-600 dark:text-red-400 shrink-0">
                                      超时
                                    </span>
                                  ))}
                              </div>
                              <div className="flex items-center gap-2.5 shrink-0">
                                {!p.isDefault && (
                                  <button
                                    type="button"
                                    onClick={async () => {
                                      await api.setDefaultProxy(p.proxyId!);
                                      onProxiesChanged();
                                    }}
                                    className="md-text-accent md-fs-xs font-semibold hover:underline cursor-pointer"
                                  >
                                    设默认
                                  </button>
                                )}
                                <UiSwitch
                                  size="sm"
                                  checked={p.enabled}
                                  title={p.enabled ? "已启用" : "已禁用"}
                                  onChange={async (on) => {
                                    await api.toggleProxyEnabled(
                                      p.proxyId!,
                                      on,
                                    );
                                    onProxiesChanged();
                                  }}
                                />
                                <button
                                  type="button"
                                  onClick={async () => {
                                    await api.deleteProxy(p.proxyId!);
                                    onProxiesChanged();
                                  }}
                                  className="text-slate-400 hover:text-red-500 transition cursor-pointer"
                                >
                                  <Trash2 className="h-3.5 w-3.5" />
                                </button>
                              </div>
                            </div>
                          );
                        })}
                      </div>
                    ) : (
                      <div className="py-6 text-center text-slate-400 md-fs-xs">
                        暂无代理节点，可通过上方批量粘贴或动态 API 导入
                      </div>
                    )}
                  </SettingGroup>
                </>
              )}

              {/* ==================== 6. 定时与保活 ==================== */}
              {activeNav === "schedule" && (
                <>
                  <PaneHeader
                    title="定时与保活"
                    subtitle="管理后台周期收信、Outlook 令牌静默保活与防风控登录节流"
                  />

                  <SettingGroup title="后台周期自动收信">
                    <SettingRow
                      title="启用后台定时取件"
                      desc="按设定周期自动并发同步全部邮箱新邮件"
                      onClickRow={() =>
                        setEnt({
                          ...ent,
                          scheduleEnabled: !ent.scheduleEnabled,
                        })
                      }
                    >
                      <UiSwitch
                        checked={ent.scheduleEnabled}
                        onChange={(on) =>
                          setEnt({ ...ent, scheduleEnabled: on })
                        }
                      />
                    </SettingRow>

                    <SettingRow
                      title="自动收件间隔（分钟）"
                      desc="支持快捷预设或自定义分钟数"
                      disabled={!ent.scheduleEnabled}
                    >
                      <div className="flex items-center gap-1.5">
                        <div className="hidden sm:inline-flex items-center rounded-xl bg-slate-200/65 dark:bg-white/[0.06] p-0.5">
                          {[5, 15, 30, 60].map((m) => {
                            const active = ent.scheduleInterval === m;
                            return (
                              <button
                                key={m}
                                type="button"
                                disabled={!ent.scheduleEnabled}
                                onClick={() => {
                                  clearNumDraft("scheduleInterval");
                                  setEnt({ ...ent, scheduleInterval: m });
                                }}
                                className={`md-fs-2xs relative rounded-lg px-2 py-1 font-bold transition cursor-pointer ${
                                  active
                                    ? "md-text-accent"
                                    : "text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
                                }`}
                              >
                                {active && (
                                  <motion.span
                                    layoutId={
                                      isWarmup
                                        ? undefined
                                        : "settingsSchedIntervalPill"
                                    }
                                    transition={SPRING_FAST}
                                    className="md-pane-1 absolute inset-0 rounded-lg shadow-2xs"
                                  />
                                )}
                                <span className="relative z-10">{`${m}分`}</span>
                              </button>
                            );
                          })}
                        </div>
                        <input
                          type="text"
                          inputMode="numeric"
                          disabled={!ent.scheduleEnabled}
                          value={getNumInputDisplay(
                            "scheduleInterval",
                            ent.scheduleInterval,
                          )}
                          onChange={(e) =>
                            handleNumDraftChange(
                              "scheduleInterval",
                              e.target.value,
                              1,
                              10080,
                              (n) =>
                                setEnt((prev) => ({
                                  ...prev,
                                  scheduleInterval: n,
                                })),
                            )
                          }
                          onBlur={() =>
                            handleNumDraftBlur(
                              "scheduleInterval",
                              ent.scheduleInterval,
                              1,
                              10080,
                              15,
                              (n) =>
                                setEnt((prev) => ({
                                  ...prev,
                                  scheduleInterval: n,
                                })),
                            )
                          }
                          className={`${INPUT_CLS} !w-20 text-center tabular-nums`}
                        />
                      </div>
                    </SettingRow>
                  </SettingGroup>

                  <SettingGroup title="Outlook OAuth2 自动刷票保活">
                    <SettingRow
                      title="自动刷新并保存最新 Refresh Token"
                      desc="收发信与后台定时静默换取新令牌，防止 90 天闲置失效"
                      onClickRow={() =>
                        setEnt({
                          ...ent,
                          autoRefreshOutlookToken: !(
                            ent.autoRefreshOutlookToken ?? true
                          ),
                        })
                      }
                    >
                      <UiSwitch
                        checked={ent.autoRefreshOutlookToken ?? true}
                        onChange={(on) =>
                          setEnt({ ...ent, autoRefreshOutlookToken: on })
                        }
                      />
                    </SettingRow>

                    <SettingRow
                      title="静默刷票保活周期"
                      desc="遵循各账号绑定的代理与并发节流规则"
                      disabled={!(ent.autoRefreshOutlookToken ?? true)}
                    >
                      <UiSelect
                        size="sm"
                        className="w-44"
                        disabled={!(ent.autoRefreshOutlookToken ?? true)}
                        value={String(ent.outlookTokenRefreshHours ?? 24)}
                        onChange={(val) =>
                          setEnt({
                            ...ent,
                            outlookTokenRefreshHours: Number(val) || 24,
                          })
                        }
                        options={[
                          { value: "6", label: "每 6 小时" },
                          { value: "12", label: "每 12 小时" },
                          { value: "24", label: "每 24 小时（推荐）" },
                          { value: "72", label: "每 3 天" },
                          { value: "168", label: "每 7 天" },
                          { value: "360", label: "每 15 天" },
                        ]}
                      />
                    </SettingRow>
                  </SettingGroup>

                  <SettingGroup title="防风控并发与登录节流">
                    <SettingRow
                      title="单出口 IP 最大并发连接"
                      desc="同一公网 IP 同时建立的最大邮箱连接数（1–50）"
                    >
                      <input
                        type="text"
                        inputMode="numeric"
                        value={getNumInputDisplay(
                          "ipConcurrency",
                          ent.ipConcurrency,
                        )}
                        onChange={(e) =>
                          handleNumDraftChange(
                            "ipConcurrency",
                            e.target.value,
                            1,
                            50,
                            (n) =>
                              setEnt((prev) => ({ ...prev, ipConcurrency: n })),
                          )
                        }
                        onBlur={() =>
                          handleNumDraftBlur(
                            "ipConcurrency",
                            ent.ipConcurrency,
                            1,
                            50,
                            5,
                            (n) =>
                              setEnt((prev) => ({ ...prev, ipConcurrency: n })),
                          )
                        }
                        className={`${INPUT_CLS} !w-20 text-center tabular-nums`}
                      />
                    </SettingRow>

                    <SettingRow
                      title="相邻账号登录随机抖动间隔"
                      desc="在最小与最大秒数之间随机等待，规避批量并发风控"
                    >
                      <div className="flex items-center gap-1.5">
                        <input
                          type="text"
                          inputMode="numeric"
                          value={getNumInputDisplay(
                            "loginIntervalMin",
                            ent.loginIntervalMin,
                          )}
                          onChange={(e) =>
                            handleNumDraftChange(
                              "loginIntervalMin",
                              e.target.value,
                              0,
                              3600,
                              (n) =>
                                setEnt((prev) => ({
                                  ...prev,
                                  loginIntervalMin: n,
                                })),
                            )
                          }
                          onBlur={() =>
                            handleNumDraftBlur(
                              "loginIntervalMin",
                              ent.loginIntervalMin,
                              0,
                              3600,
                              0,
                              (n) =>
                                setEnt((prev) => ({
                                  ...prev,
                                  loginIntervalMin: n,
                                })),
                            )
                          }
                          className={`${INPUT_CLS} !w-16 text-center tabular-nums`}
                        />
                        <span className="text-slate-400">~</span>
                        <input
                          type="text"
                          inputMode="numeric"
                          value={getNumInputDisplay(
                            "loginIntervalMax",
                            ent.loginIntervalMax,
                          )}
                          onChange={(e) =>
                            handleNumDraftChange(
                              "loginIntervalMax",
                              e.target.value,
                              0,
                              3600,
                              (n) =>
                                setEnt((prev) => ({
                                  ...prev,
                                  loginIntervalMax: n,
                                })),
                            )
                          }
                          onBlur={() =>
                            handleNumDraftBlur(
                              "loginIntervalMax",
                              ent.loginIntervalMax,
                              0,
                              3600,
                              0,
                              (n) =>
                                setEnt((prev) => ({
                                  ...prev,
                                  loginIntervalMax: n,
                                })),
                            )
                          }
                          className={`${INPUT_CLS} !w-16 text-center tabular-nums`}
                        />
                        <span className="md-fs-xs text-slate-500">秒</span>
                      </div>
                    </SettingRow>
                  </SettingGroup>
                </>
              )}

              {/* ==================== 7. 手机强提醒 ==================== */}
              {activeNav === "webhook" &&
                (() => {
                  const formVisible =
                    webhooks.length === 0 ||
                    editingWhId !== null ||
                    showWebhookForm;
                  return (
                    <>
                      <PaneHeader
                        title="手机强提醒与群机器人"
                        subtitle="电脑后台挂机接码，验证码与激活链接实时秒推手机或群聊"
                        extra={
                          webhooks.length > 0 && editingWhId === null ? (
                            <button
                              type="button"
                              onClick={() => setShowWebhookForm((v) => !v)}
                              className="md-accent-gradient md-fs-xs inline-flex items-center gap-1 rounded-xl px-3 py-1.5 font-semibold text-white cursor-pointer"
                            >
                              <Plus className="h-3.5 w-3.5" />
                              {showWebhookForm ? "收起表单" : "新增通道"}
                            </button>
                          ) : undefined
                        }
                      />

                      {webhooks.length > 0 && (
                        <SettingGroup
                          title={`已配置推送通道 (${webhooks.length})`}
                        >
                          {webhooks.map((w) => {
                            const plat = (w.platform ||
                              "custom") as WebhookPlatform;
                            const platLabel: Record<WebhookPlatform, string> = {
                              telegram: "Telegram",
                              bark: "iOS Bark",
                              feishu: "飞书",
                              dingtalk: "钉钉",
                              wecom: "企业微信",
                              custom: "通用 JSON",
                            };
                            const testKey = `saved-${w.webhookId}`;
                            return (
                              <div
                                key={w.webhookId}
                                className="flex items-center justify-between gap-2 px-4 py-2.5"
                              >
                                <div className="min-w-0 space-y-0.5">
                                  <div className="flex items-center gap-1.5 flex-wrap">
                                    <span className="md-active-pill md-text-accent md-fs-2xs rounded-md border px-1.5 py-0.5 font-bold">
                                      {platLabel[plat] || "Webhook"}
                                    </span>
                                    <span
                                      data-no-i18n="true"
                                      className="font-bold text-slate-800 dark:text-slate-100"
                                    >
                                      {w.name}
                                    </span>
                                    {(w.pushAllCodes ?? true) && (
                                      <span className="md-fs-2xs rounded-md bg-emerald-500/12 px-1.5 py-0.5 font-semibold text-emerald-700 dark:text-emerald-300">
                                        自动推码
                                      </span>
                                    )}
                                    {w.chatId && (
                                      <span
                                        data-no-i18n="true"
                                        className="md-fs-2xs font-mono text-slate-400"
                                      >
                                        {`ID: ${w.chatId}`}
                                      </span>
                                    )}
                                  </div>
                                  <div
                                    data-no-i18n="true"
                                    className="md-fs-xs text-slate-400 truncate font-mono max-w-[26rem]"
                                  >
                                    {w.url}
                                  </div>
                                </div>
                                <div className="flex items-center gap-2 shrink-0">
                                  <button
                                    type="button"
                                    disabled={testingWhKey === testKey}
                                    onClick={() =>
                                      handleTestWebhook(w, testKey)
                                    }
                                    className="md-fs-xs rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-2 py-1 font-bold text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/18 disabled:opacity-40 transition cursor-pointer"
                                  >
                                    {testingWhKey === testKey
                                      ? "发送中…"
                                      : "测试"}
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => {
                                      setEditingWhId(w.webhookId);
                                      setEditingWhHadSecret(Boolean(w.hasSecret));
                                      setEditingWhEnabled(w.enabled);
                                      setWhClearSecret(false);
                                      setWhPlatform(plat);
                                      setWhName(w.name);
                                      setWhUrl(w.url);
                                      setWhChatId(w.chatId || "");
                                      setWhSecret("");
                                      setWhPushAllCodes(w.pushAllCodes ?? true);
                                      setShowWebhookForm(true);
                                    }}
                                    className="md-text-accent md-fs-xs font-semibold hover:underline cursor-pointer"
                                  >
                                    编辑
                                  </button>
                                  <UiSwitch
                                    size="sm"
                                    checked={w.enabled}
                                    onChange={async (on) => {
                                      await api.saveWebhook({
                                        ...w,
                                        enabled: on,
                                      });
                                      reloadExtras();
                                    }}
                                  />
                                  <button
                                    type="button"
                                    onClick={async () => {
                                      await api.deleteWebhook(w.webhookId!);
                                      if (editingWhId === w.webhookId) {
                                        resetWebhookForm();
                                      }
                                      reloadExtras();
                                    }}
                                    className="text-slate-400 hover:text-red-500 transition cursor-pointer"
                                  >
                                    <Trash2 className="h-3.5 w-3.5" />
                                  </button>
                                </div>
                              </div>
                            );
                          })}
                        </SettingGroup>
                      )}

                      {formVisible && (
                        <SettingGroup
                          title={
                            editingWhId ? "编辑推送通道" : "添加新推送通道"
                          }
                          extra={
                            editingWhId ? (
                              <button
                                type="button"
                                onClick={() => {
                                  resetWebhookForm();
                                  setShowWebhookForm(false);
                                }}
                                className="md-text-accent md-fs-xs font-semibold hover:underline cursor-pointer"
                              >
                                取消编辑
                              </button>
                            ) : undefined
                          }
                        >
                          <div className="p-3.5 space-y-3">
                            <div className="grid grid-cols-3 sm:grid-cols-6 gap-1.5">
                              {(
                                [
                                  { id: "telegram", label: "Telegram" },
                                  { id: "bark", label: "iOS Bark" },
                                  { id: "feishu", label: "飞书" },
                                  { id: "dingtalk", label: "钉钉" },
                                  { id: "wecom", label: "企业微信" },
                                  { id: "custom", label: "通用 JSON" },
                                ] as const
                              ).map((tpl) => {
                                const active = whPlatform === tpl.id;
                                return (
                                  <button
                                    key={tpl.id}
                                    type="button"
                                    onClick={() => setWhPlatform(tpl.id)}
                                    className={`rounded-xl border px-2 py-1.5 text-center md-fs-xs transition cursor-pointer ${
                                      active
                                        ? "md-active-pill md-text-accent font-bold shadow-2xs"
                                        : "border-slate-200/80 dark:border-white/10 bg-white/80 dark:bg-white/[0.03] text-slate-600 dark:text-slate-300 hover:bg-slate-100/80 dark:hover:bg-white/[0.06]"
                                    }`}
                                  >
                                    {tpl.label}
                                  </button>
                                );
                              })}
                            </div>

                            <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                              <input
                                value={whName}
                                onChange={(e) => setWhName(e.target.value)}
                                placeholder="通道备注名称"
                                className={INPUT_CLS}
                              />
                              <input
                                value={whUrl}
                                onChange={(e) => setWhUrl(e.target.value)}
                                placeholder={
                                  whPlatform === "telegram"
                                    ? "Bot Token (123456:AAH...) 或完整接口 URL"
                                    : whPlatform === "bark"
                                      ? "Bark Device Key 或自建 https://bark.xxx/Key"
                                      : whPlatform === "feishu"
                                        ? "https://open.feishu.cn/open-apis/bot/v2/hook/..."
                                        : whPlatform === "dingtalk"
                                          ? "https://oapi.dingtalk.com/robot/send?access_token=..."
                                          : whPlatform === "wecom"
                                            ? "https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=..."
                                            : "https://hooks.example.com/maildesk"
                                }
                                className={`${INPUT_CLS} sm:col-span-2 font-mono`}
                              />
                            </div>

                            {(whPlatform === "telegram" ||
                              whPlatform === "bark") && (
                              <input
                                value={whChatId}
                                onChange={(e) => setWhChatId(e.target.value)}
                                placeholder={
                                  whPlatform === "telegram"
                                    ? "必填：目标 Chat ID（个人数字 ID 或 -100 开头群组 ID）"
                                    : "可选：Bark 通知分组名（默认 MailDesk）"
                                }
                                className={`${INPUT_CLS} font-mono`}
                              />
                            )}

                            {(whPlatform === "feishu" ||
                              whPlatform === "dingtalk" ||
                              whPlatform === "custom" ||
                              (editingWhId !== null && editingWhHadSecret)) && (
                              <div className="space-y-1.5">
                                <input
                                  type="password"
                                  disabled={whClearSecret}
                                  value={whSecret}
                                  onChange={(e) => {
                                    const val = e.target.value;
                                    setWhSecret(val);
                                    if (val.trim()) setWhClearSecret(false);
                                  }}
                                  placeholder={
                                    whClearSecret
                                      ? "保存后将清除已保存的加签密钥"
                                      : editingWhId !== null && editingWhHadSecret
                                        ? "已保存加签密钥（留空保持不变，输入新密钥可覆盖）"
                                        : "可选：机器人加签 / 签名校验密钥"
                                  }
                                  className={`${INPUT_CLS} ${
                                    whClearSecret ? "opacity-55" : ""
                                  }`}
                                />
                                {editingWhId !== null && editingWhHadSecret && (
                                  <div
                                    onClick={() => {
                                      const next = !whClearSecret;
                                      setWhClearSecret(next);
                                      if (next) setWhSecret("");
                                    }}
                                    className="flex items-center justify-between gap-2 rounded-xl border border-amber-500/25 bg-amber-500/[0.06] px-3 py-1.5 cursor-pointer select-none"
                                  >
                                    <span className="md-fs-xs font-medium text-amber-800 dark:text-amber-300">
                                      清除已保存密钥（更新后移除加签校验密钥）
                                    </span>
                                    <UiSwitch
                                      size="sm"
                                      checked={whClearSecret}
                                      onChange={(next) => {
                                        setWhClearSecret(next);
                                        if (next) setWhSecret("");
                                      }}
                                    />
                                  </div>
                                )}
                              </div>
                            )}

                            <div className="flex flex-wrap items-center justify-between gap-2 pt-0.5">
                              <div
                                onClick={() => setWhPushAllCodes((v) => !v)}
                                className="inline-flex items-center gap-2 cursor-pointer select-none"
                              >
                                <UiSwitch
                                  size="sm"
                                  checked={whPushAllCodes}
                                  onChange={setWhPushAllCodes}
                                />
                                <span className="md-fs-xs font-medium text-slate-700 dark:text-slate-200">
                                  提取到新验证码或验证链接时自动推送
                                </span>
                              </div>

                              <div className="flex items-center gap-1.5">
                                <motion.button
                                  type="button"
                                  whileTap={{ scale: 0.96 }}
                                  disabled={
                                    !whUrl.trim() ||
                                    (whPlatform === "telegram" &&
                                      !whChatId.trim()) ||
                                    testingWhKey === "draft"
                                  }
                                  onClick={() =>
                                    handleTestWebhook(
                                      buildDraftWebhook(),
                                      "draft",
                                    )
                                  }
                                  className="rounded-xl border border-emerald-500/35 bg-emerald-500/10 px-3 py-1.5 text-xs font-bold text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/18 disabled:opacity-40 transition cursor-pointer"
                                >
                                  {testingWhKey === "draft"
                                    ? "推送中…"
                                    : "测试推送"}
                                </motion.button>
                                <motion.button
                                  type="button"
                                  whileTap={{ scale: 0.96 }}
                                  disabled={
                                    !whUrl.trim() ||
                                    (whPlatform === "telegram" &&
                                      !whChatId.trim())
                                  }
                                  onClick={handleCreateWebhook}
                                  className="md-accent-gradient rounded-xl px-3.5 py-1.5 font-semibold text-white shrink-0 disabled:opacity-40 cursor-pointer"
                                >
                                  {editingWhId ? "更新通道" : "保存通道"}
                                </motion.button>
                              </div>
                            </div>
                          </div>
                        </SettingGroup>
                      )}

                      <SettingGroup>
                        <button
                          type="button"
                          onClick={() => setShowWhWhitelist((v) => !v)}
                          className="flex w-full items-center justify-between px-4 py-2.5 text-left hover:bg-slate-100/65 dark:hover:bg-white/[0.028] transition cursor-pointer"
                        >
                          <span className="md-fs-xs font-semibold text-slate-600 dark:text-slate-300">
                            高级：自建 HTTPS 域名安全白名单（官方平台已内置免填）
                          </span>
                          <ChevronDown
                            className={`h-3.5 w-3.5 text-slate-400 transition-transform ${
                              showWhWhitelist ? "rotate-180" : ""
                            }`}
                          />
                        </button>
                        <AnimatePresence initial={false}>
                          {showWhWhitelist && (
                            <motion.div
                              initial={{ opacity: 0, height: 0 }}
                              animate={{ opacity: 1, height: "auto" }}
                              exit={{ opacity: 0, height: 0 }}
                              transition={{
                                duration: 0.18,
                                ease: [0.22, 1, 0.36, 1],
                              }}
                              className="overflow-hidden"
                            >
                              <div className="px-4 pb-3.5 pt-1 bg-white/45 dark:bg-black/15">
                                <input
                                  value={whHostsInput}
                                  onChange={(e) =>
                                    setWhHostsInput(e.target.value)
                                  }
                                  placeholder="bark.yourdomain.com, hooks.example.com"
                                  className={INPUT_CLS}
                                />
                              </div>
                            </motion.div>
                          )}
                        </AnimatePresence>
                      </SettingGroup>
                    </>
                  );
                })()}

              {/* ==================== 8. 自动化规则 ==================== */}
              {activeNav === "automation" &&
                (() => {
                  const ruleFormOpen = rules.length === 0 || showRuleForm;
                  return (
                    <>
                      <PaneHeader
                        title="自动化规则"
                        subtitle="按发件人、主题或特征词定向截取内容、静默激活链接或自动转发"
                        extra={
                          rules.length > 0 ? (
                            <button
                              type="button"
                              onClick={() => setShowRuleForm((v) => !v)}
                              className="md-accent-gradient md-fs-xs inline-flex items-center gap-1 rounded-xl px-3 py-1.5 font-semibold text-white cursor-pointer"
                            >
                              <Plus className="h-3.5 w-3.5" />
                              {showRuleForm ? "收起表单" : "新建规则"}
                            </button>
                          ) : undefined
                        }
                      />

                      {rules.length > 0 && (
                        <SettingGroup title={`生效中的规则 (${rules.length})`}>
                          {rules.map((r) => (
                            <div
                              key={r.ruleId}
                              className="flex items-center justify-between gap-2 px-4 py-2.5"
                            >
                              <div className="min-w-0 space-y-0.5">
                                <div className="flex flex-wrap items-center gap-1.5">
                                  <span
                                    data-no-i18n="true"
                                    className="font-bold text-slate-800 dark:text-slate-100"
                                  >
                                    {r.name}
                                  </span>
                                  {r.senderFilter && (
                                    <span className="md-fs-2xs rounded bg-sky-500/12 px-1.5 py-0.5 font-semibold text-sky-700 dark:text-sky-300">
                                      <span>发件人: </span>
                                      <span data-no-i18n="true">{r.senderFilter}</span>
                                    </span>
                                  )}
                                  {r.subjectFilter && (
                                    <span className="md-fs-2xs rounded bg-indigo-500/12 px-1.5 py-0.5 font-semibold text-indigo-700 dark:text-indigo-300">
                                      <span>主题: </span>
                                      <span data-no-i18n="true">{r.subjectFilter}</span>
                                    </span>
                                  )}
                                  {(r.extractBefore || r.extractAfter) && (
                                    <span className="md-fs-2xs rounded bg-amber-500/15 px-1.5 py-0.5 font-mono text-amber-700 dark:text-amber-300">
                                      <span>截取: </span>
                                      <span data-no-i18n="true">
                                        {`${r.extractBefore || "^"} … ${r.extractAfter || "$"}`}
                                      </span>
                                    </span>
                                  )}
                                  {r.pattern && r.pattern !== ".*" && (
                                    <code
                                      data-no-i18n="true"
                                      className="md-fs-2xs rounded bg-slate-200/70 dark:bg-white/10 px-1.5 py-0.5 font-mono"
                                    >
                                      {r.pattern}
                                    </code>
                                  )}
                                  {r.autoVisitLinks && (
                                    <span className="md-fs-2xs rounded bg-emerald-500/15 px-1.5 py-0.5 font-bold text-emerald-700 dark:text-emerald-300">
                                      自动激活链接
                                    </span>
                                  )}
                                  {r.setMessageNote && (
                                    <span className="md-fs-2xs rounded bg-amber-500/15 px-1.5 py-0.5 font-semibold text-amber-700 dark:text-amber-300">
                                      <span>备注: </span>
                                      <span data-no-i18n="true">{r.setMessageNote}</span>
                                    </span>
                                  )}
                                  {r.forwardTo && (
                                    <span
                                      data-no-i18n="true"
                                      className="md-fs-xs text-slate-400"
                                    >
                                      {`→ ${r.forwardTo}`}
                                    </span>
                                  )}
                                </div>
                              </div>
                              <div className="flex items-center gap-2.5 shrink-0">
                                <UiSwitch
                                  size="sm"
                                  checked={r.enabled}
                                  onChange={async (on) => {
                                    await api.saveAutomationRule({
                                      ...r,
                                      enabled: on,
                                    });
                                    reloadExtras();
                                  }}
                                />
                                <button
                                  type="button"
                                  onClick={async () => {
                                    await api.deleteAutomationRule(r.ruleId!);
                                    reloadExtras();
                                  }}
                                  className="text-slate-400 hover:text-red-500 transition cursor-pointer shrink-0"
                                >
                                  <Trash2 className="h-3.5 w-3.5" />
                                </button>
                              </div>
                            </div>
                          ))}
                        </SettingGroup>
                      )}

                      {ruleFormOpen && (
                        <SettingGroup title="新建自动化规则">
                          <div className="p-3.5 space-y-3">
                            <div className="space-y-1">
                              <span className="md-fs-2xs font-semibold text-slate-500 dark:text-slate-400">
                                1. 规则名称与过滤条件
                              </span>
                              <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                                <input
                                  value={ruleName}
                                  onChange={(e) => setRuleName(e.target.value)}
                                  placeholder="规则名称（必填）"
                                  className={INPUT_CLS}
                                />
                                <input
                                  value={ruleSenderFilter}
                                  onChange={(e) =>
                                    setRuleSenderFilter(e.target.value)
                                  }
                                  placeholder="发件人包含（可选）"
                                  className={INPUT_CLS}
                                />
                                <input
                                  value={ruleSubjectFilter}
                                  onChange={(e) =>
                                    setRuleSubjectFilter(e.target.value)
                                  }
                                  placeholder="主题包含（可选）"
                                  className={INPUT_CLS}
                                />
                              </div>
                            </div>

                            <div className="space-y-1">
                              <span className="md-fs-2xs font-semibold text-slate-500 dark:text-slate-400">
                                2. 内容截取规则（免正则前后词或高级正则）
                              </span>
                              <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                                <input
                                  value={ruleExtractBefore}
                                  onChange={(e) =>
                                    setRuleExtractBefore(e.target.value)
                                  }
                                  placeholder="前特征词（如：验证码：）"
                                  className={INPUT_CLS}
                                />
                                <input
                                  value={ruleExtractAfter}
                                  onChange={(e) =>
                                    setRuleExtractAfter(e.target.value)
                                  }
                                  placeholder="后特征词（如：，请勿）"
                                  className={INPUT_CLS}
                                />
                                <input
                                  value={rulePattern}
                                  onChange={(e) =>
                                    setRulePattern(e.target.value)
                                  }
                                  placeholder="正则（可选，如 \b\d{6}\b）"
                                  className={`${INPUT_CLS} font-mono`}
                                />
                              </div>
                            </div>

                            <div className="space-y-2">
                              <span className="md-fs-2xs font-semibold text-slate-500 dark:text-slate-400">
                                3. 命中后触发动作
                              </span>
                              <div
                                onClick={() => setRuleAutoVisitLinks((v) => !v)}
                                className="flex items-center justify-between gap-2 rounded-xl border border-slate-200/80 dark:border-white/10 bg-white/75 dark:bg-white/[0.03] px-3 py-2 cursor-pointer select-none"
                              >
                                <div>
                                  <div className="font-semibold text-slate-800 dark:text-slate-100">
                                    自动静默请求验证 / 激活链接
                                  </div>
                                  <div className="md-fs-2xs text-slate-500 dark:text-slate-400">
                                    通过该账号绑定的代理 IP 自动发起安全 GET
                                    完成激活
                                  </div>
                                </div>
                                <UiSwitch
                                  size="sm"
                                  checked={ruleAutoVisitLinks}
                                  onChange={setRuleAutoVisitLinks}
                                />
                              </div>

                              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                                <input
                                  value={ruleMessageNote}
                                  onChange={(e) =>
                                    setRuleMessageNote(e.target.value)
                                  }
                                  placeholder="命中后自动打邮件备注（可选，如：高优账单）"
                                  className={INPUT_CLS}
                                />
                                <UiSelect
                                  size="sm"
                                  value={ruleWebhookId}
                                  onChange={setRuleWebhookId}
                                  options={[
                                    { value: "", label: "不推送指定通道" },
                                    ...webhooks.map((w) => ({
                                      value: String(w.webhookId!),
                                      label: `推送：${w.name}`,
                                    })),
                                  ]}
                                />
                              </div>

                              <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
                                <input
                                  value={ruleForward}
                                  onChange={(e) =>
                                    setRuleForward(e.target.value)
                                  }
                                  placeholder="SMTP 自动转发邮箱（可选）"
                                  className={`${INPUT_CLS} sm:col-span-2`}
                                />
                                <motion.button
                                  type="button"
                                  whileTap={{ scale: 0.96 }}
                                  disabled={
                                    !ruleName.trim() ||
                                    (!rulePattern.trim() &&
                                      !ruleSenderFilter.trim() &&
                                      !ruleSubjectFilter.trim() &&
                                      !ruleExtractBefore.trim() &&
                                      !ruleExtractAfter.trim() &&
                                      !ruleAutoVisitLinks &&
                                      !ruleMessageNote.trim() &&
                                      !ruleWebhookId &&
                                      !ruleForward.trim())
                                  }
                                  onClick={handleCreateRule}
                                  className="md-accent-gradient rounded-xl px-3 py-1.5 font-semibold text-white disabled:opacity-40 cursor-pointer"
                                >
                                  保存规则
                                </motion.button>
                              </div>

                              {ruleForward.trim() && !ent.confirmActions && (
                                <div
                                  onClick={() =>
                                    setEnt({ ...ent, confirmActions: true })
                                  }
                                  className="flex items-center justify-between rounded-xl border border-amber-400/35 bg-amber-500/8 px-3 py-1.5 cursor-pointer"
                                >
                                  <span className="md-fs-2xs text-amber-700 dark:text-amber-300">
                                    需同时开启「允许远端修改与自动转发」方可自动发送转发邮件
                                  </span>
                                  <UiSwitch
                                    size="sm"
                                    checked={ent.confirmActions}
                                    onChange={(on) =>
                                      setEnt({ ...ent, confirmActions: on })
                                    }
                                  />
                                </div>
                              )}
                            </div>
                          </div>
                        </SettingGroup>
                      )}
                    </>
                  );
                })()}

              {/* ==================== 9. 本地 API & MCP ==================== */}
              {activeNav === "local_api" &&
                (() => {
                  const portNum = ent.localApiPort || 17880;
                  const rawTok = (
                    ent.localApiToken ||
                    localApiStatus?.token ||
                    ""
                  ).trim();
                  const hasTok = rawTok.length > 0;
                  const maskedTok = !hasTok
                    ? "（保存设置后自动生成）"
                    : rawTok.length > 10 && !showApiToken
                      ? `${rawTok.slice(0, 6)}••••••••••••••••${rawTok.slice(-4)}`
                      : rawTok;
                  const sampleTok = hasTok ? rawTok : "<API_TOKEN>";
                  const shownTokInCode = hasTok
                    ? showApiToken
                      ? rawTok
                      : "••••••"
                    : "<API_TOKEN>";
                  const mcpHttpEndpoint = `http://127.0.0.1:${portNum}/mcp`;
                  const mcpSseEndpoint = `http://127.0.0.1:${portNum}/mcp/sse`;
                  const universalToolEndpoint = `http://127.0.0.1:${portNum}/api/v1/tool`;
                  const resolvedExePath =
                    (localApiStatus?.exePath || "").trim() || "MailDesk.exe";
                  const mcpHttpCopyJson = JSON.stringify(
                    {
                      mcpServers: {
                        maildesk: {
                          type: "streamable-http",
                          url: mcpHttpEndpoint,
                          headers: {
                            Authorization: `Bearer ${sampleTok}`,
                          },
                        },
                      },
                    },
                    null,
                    2,
                  );
                  const mcpHttpDisplayJson = JSON.stringify(
                    {
                      mcpServers: {
                        maildesk: {
                          type: "streamable-http",
                          url: mcpHttpEndpoint,
                          headers: {
                            Authorization: `Bearer ${shownTokInCode}`,
                          },
                        },
                      },
                    },
                    null,
                    2,
                  );
                  const mcpStdioJson = JSON.stringify(
                    {
                      mcpServers: {
                        maildesk: {
                          command: resolvedExePath,
                          args: ["--mcp"],
                        },
                      },
                    },
                    null,
                    2,
                  );
                  const sampleDirectUrl = `http://127.0.0.1:${portNum}/api/v1/code?email=example@outlook.com&refresh=1&token=${sampleTok}`;
                  const sampleCatchAllUrl = `http://127.0.0.1:${portNum}/api/v1/code?to=sub01@yourdomain.com&format=text&token=${sampleTok}`;
                  const samplePy = `import requests\nr = requests.get("http://127.0.0.1:${portNum}/api/v1/code", params={"email": "example@outlook.com", "refresh": "1"}, headers={"Authorization": "Bearer ${sampleTok}"})\nprint(r.json()["code"])`;
                  const hasUnsavedLocalApiDraft =
                    (ent.localApiEnabled ?? true) !==
                      (baselineEnterprise.localApiEnabled ?? true) ||
                    (ent.localApiPort || 17880) !==
                      (baselineEnterprise.localApiPort || 17880);

                  return (
                    <>
                      <PaneHeader
                        title="本地 API 与 AI (MCP) 接入"
                        subtitle="供 AI 智能体（Claude / Cursor / Windsurf / Cherry Studio）与自动化脚本安全控制邮箱、刷信与秒取验证码"
                        extra={
                          hasUnsavedLocalApiDraft ? (
                            <span className="md-fs-2xs inline-flex items-center gap-1.5 rounded-full border border-amber-500/30 bg-amber-500/15 px-2.5 py-1 font-bold text-amber-700 dark:text-amber-300">
                              <span className="h-1.5 w-1.5 rounded-full bg-amber-500" />
                              <span>配置已更改 · 保存后生效</span>
                            </span>
                          ) : localApiStatus?.error ? (
                            <span
                              title={localApiStatus.error}
                              className="md-fs-2xs inline-flex items-center gap-1.5 rounded-full border border-red-500/30 bg-red-500/15 px-2.5 py-1 font-bold text-red-600 dark:text-red-400"
                            >
                              <span className="h-1.5 w-1.5 rounded-full bg-red-500" />
                              <span>端口启动异常</span>
                            </span>
                          ) : localApiStatus?.running ? (
                            <span className="md-fs-2xs inline-flex items-center gap-1.5 rounded-full bg-emerald-500/15 px-2.5 py-1 font-bold text-emerald-600 dark:text-emerald-300">
                              <span className="h-1.5 w-1.5 rounded-full bg-emerald-500 animate-pulse" />
                              {`监听中 127.0.0.1:${localApiStatus.port} · REST + MCP`}
                            </span>
                          ) : (
                            <span className="md-fs-2xs rounded-full bg-slate-200/80 dark:bg-white/10 px-2.5 py-1 font-semibold text-slate-500 dark:text-slate-400">
                              {(ent.localApiEnabled ?? true)
                                ? "保存设置后立即启动"
                                : "未启用"}
                            </span>
                          )
                        }
                      />

                      <SettingGroup title="服务监听与访问令牌">
                        <SettingRow
                          title="启用本地 HTTP API 与 MCP 服务"
                          desc="默认已开启（仅安全绑定本机 127.0.0.1），同时开放 /mcp、/api/v1/tool 与 REST 全量控制接口"
                          onClickRow={() =>
                            setEnt({
                              ...ent,
                              localApiEnabled: !(ent.localApiEnabled ?? true),
                            })
                          }
                        >
                          <UiSwitch
                            checked={ent.localApiEnabled ?? true}
                            onChange={(on) =>
                              setEnt({ ...ent, localApiEnabled: on })
                            }
                          />
                        </SettingRow>

                        <SettingRow
                          title="允许 AI (MCP) 全权限读写与操作"
                          desc="默认已开启：AI 可完整访问与操作账号明文凭据、OAuth2 换票、收发邮件、Outlook 规则、代理池、插件安装启停、云端临时邮及系统设置（关闭后退回只读模式）"
                          onClickRow={() =>
                            setEnt({
                              ...ent,
                              mcpAllowWrite: !(ent.mcpAllowWrite ?? true),
                            })
                          }
                        >
                          <UiSwitch
                            checked={ent.mcpAllowWrite ?? true}
                            onChange={(on) =>
                              setEnt({ ...ent, mcpAllowWrite: on })
                            }
                          />
                        </SettingRow>

                        <SettingRow
                          title="监听端口号"
                          desc="默认 17880（有效范围 1024–65534）"
                        >
                          <input
                            type="text"
                            inputMode="numeric"
                            value={getNumInputDisplay("localApiPort", portNum)}
                            onChange={(e) =>
                              handleNumDraftChange(
                                "localApiPort",
                                e.target.value,
                                1024,
                                65534,
                                (n) =>
                                  setEnt((prev) => ({
                                    ...prev,
                                    localApiPort: n,
                                  })),
                              )
                            }
                            onBlur={() =>
                              handleNumDraftBlur(
                                "localApiPort",
                                portNum,
                                1024,
                                65534,
                                17880,
                                (n) =>
                                  setEnt((prev) => ({
                                    ...prev,
                                    localApiPort: n,
                                  })),
                              )
                            }
                            className={`${INPUT_CLS} !w-28 text-center font-mono tabular-nums`}
                          />
                        </SettingRow>

                        <div className="px-4 py-3 space-y-2">
                          <div className="flex items-center justify-between gap-2">
                            <span className="font-semibold text-slate-800 dark:text-slate-100">
                              鉴权 Token（支持 Bearer 请求头或 ?token= 参数）
                            </span>
                            <div className="flex items-center gap-1.5">
                              <button
                                type="button"
                                disabled={!hasTok}
                                onClick={() => setShowApiToken((v) => !v)}
                                className="md-fs-xs inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-white/10 px-2 py-1 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-40 disabled:cursor-not-allowed cursor-pointer"
                              >
                                {showApiToken ? (
                                  <>
                                    <EyeOff className="h-3 w-3" /> 隐藏
                                  </>
                                ) : (
                                  <>
                                    <Eye className="h-3 w-3" /> 显示
                                  </>
                                )}
                              </button>
                              <button
                                type="button"
                                disabled={!hasTok}
                                onClick={async () => {
                                  if (!hasTok) return;
                                  await api.writeClipboardText(rawTok);
                                  onToast("API Token 已复制到剪贴板");
                                }}
                                className="md-fs-xs inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-white/10 px-2 py-1 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-40 disabled:cursor-not-allowed cursor-pointer"
                              >
                                <Copy className="h-3 w-3" /> 复制
                              </button>
                              <button
                                type="button"
                                onClick={async () => {
                                  try {
                                    const next =
                                      await api.regenerateLocalApiToken();
                                    setLocalApiStatus(next);
                                    const updatedEnt: EnterpriseSettings = {
                                      ...ent,
                                      localApiToken: next.token,
                                    };
                                    setEnt(updatedEnt);
                                    onPinSettingsUpdated?.(updatedEnt);
                                    onToast("已重新生成新的 API 访问令牌");
                                  } catch (e) {
                                    onToast(String(e));
                                  }
                                }}
                                className="md-fs-xs inline-flex items-center gap-1 rounded-lg border border-amber-400/40 bg-amber-500/10 px-2 py-1 font-semibold text-amber-700 dark:text-amber-300 hover:bg-amber-500/18 cursor-pointer"
                              >
                                <RefreshCw className="h-3 w-3" /> 重置
                              </button>
                            </div>
                          </div>
                          <div
                            data-no-i18n={hasTok ? "true" : undefined}
                            className={`rounded-xl border border-slate-200/80 dark:border-white/10 bg-white/85 dark:bg-black/25 px-3 py-1.5 text-xs break-all ${
                              hasTok
                                ? "font-mono text-slate-700 dark:text-slate-200 select-all"
                                : "text-slate-400 dark:text-slate-500 select-none"
                            }`}
                          >
                            {maskedTok}
                          </div>
                          {localApiStatus?.error && (
                            <div className="md-fs-xs text-red-500">
                              {localApiStatus.error}
                            </div>
                          )}
                        </div>

                        <div className="px-4 py-2.5 bg-white/40 dark:bg-black/15 grid grid-cols-1 sm:grid-cols-2 gap-2">
                          <div className="flex items-center justify-between gap-2 rounded-xl border border-slate-200/80 dark:border-white/10 bg-white/90 dark:bg-white/[0.03] px-2.5 py-1.5">
                            <div className="min-w-0">
                              <div
                                data-no-i18n="true"
                                className="md-fs-2xs font-bold text-slate-500 dark:text-slate-400"
                              >
                                MCP Streamable HTTP
                              </div>
                              <div
                                data-no-i18n="true"
                                className="truncate font-mono md-fs-xs font-semibold text-slate-800 dark:text-slate-100 select-all"
                              >
                                {mcpHttpEndpoint}
                              </div>
                            </div>
                            <button
                              type="button"
                              onClick={async () => {
                                await api.writeClipboardText(mcpHttpEndpoint);
                                onToast("已复制 MCP Streamable HTTP 端点");
                              }}
                              className="md-fs-2xs shrink-0 inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-white/10 px-2 py-1 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                            >
                              <Copy className="h-3 w-3" /> 复制
                            </button>
                          </div>

                          <div className="flex items-center justify-between gap-2 rounded-xl border border-slate-200/80 dark:border-white/10 bg-white/90 dark:bg-white/[0.03] px-2.5 py-1.5">
                            <div className="min-w-0">
                              <div
                                data-no-i18n="true"
                                className="md-fs-2xs font-bold text-slate-500 dark:text-slate-400"
                              >
                                MCP Legacy SSE
                              </div>
                              <div
                                data-no-i18n="true"
                                className="truncate font-mono md-fs-xs font-semibold text-slate-800 dark:text-slate-100 select-all"
                              >
                                {mcpSseEndpoint}
                              </div>
                            </div>
                            <button
                              type="button"
                              onClick={async () => {
                                await api.writeClipboardText(mcpSseEndpoint);
                                onToast("已复制 MCP Legacy SSE 端点");
                              }}
                              className="md-fs-2xs shrink-0 inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-white/10 px-2 py-1 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                            >
                              <Copy className="h-3 w-3" /> 复制
                            </button>
                          </div>

                          <div className="sm:col-span-2 flex items-center justify-between gap-2 rounded-xl border border-slate-200/80 dark:border-white/10 bg-white/90 dark:bg-white/[0.03] px-2.5 py-1.5">
                            <div className="min-w-0">
                              <div className="md-fs-2xs font-bold text-slate-500 dark:text-slate-400">
                                通用工具直调接口（普通脚本也可直接调用全部 33 项 MCP 工具）
                              </div>
                              <div
                                data-no-i18n="true"
                                className="truncate font-mono md-fs-xs font-semibold text-slate-800 dark:text-slate-100 select-all"
                              >
                                {`POST ${universalToolEndpoint}`}
                              </div>
                            </div>
                            <button
                              type="button"
                              onClick={async () => {
                                await api.writeClipboardText(
                                  universalToolEndpoint,
                                );
                                onToast("已复制通用工具直调接口地址");
                              }}
                              className="md-fs-2xs shrink-0 inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-white/10 px-2 py-1 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                            >
                              <Copy className="h-3 w-3" /> 复制
                            </button>
                          </div>
                        </div>
                      </SettingGroup>

                      <SettingGroup title="快速接入示例">
                        <div className="px-3.5 py-2.5 overflow-x-auto bg-white/40 dark:bg-white/[0.015]">
                          <div className="inline-flex min-w-max items-center rounded-xl bg-slate-200/70 dark:bg-white/[0.06] p-0.5 whitespace-nowrap">
                            {(
                              [
                                {
                                  id: "mcp_http" as const,
                                  label: "MCP (HTTP)",
                                },
                                {
                                  id: "mcp_stdio" as const,
                                  label: "MCP (stdio)",
                                },
                                { id: "direct" as const, label: "单号取码" },
                                {
                                  id: "catchall" as const,
                                  label: "泛解析与 2FA",
                                },
                                { id: "python" as const, label: "Python" },
                              ] as const
                            ).map((tab) => {
                              const active = apiGuideTab === tab.id;
                              return (
                                <button
                                  key={tab.id}
                                  type="button"
                                  onClick={() => setApiGuideTab(tab.id)}
                                  className={`md-fs-2xs relative shrink-0 rounded-lg px-2.5 py-1 font-bold whitespace-nowrap transition cursor-pointer ${
                                    active
                                      ? "md-text-accent"
                                      : "text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
                                  }`}
                                >
                                  {active && (
                                    <motion.span
                                      layoutId={
                                        isWarmup
                                          ? undefined
                                          : "settingsApiGuideTabPill"
                                      }
                                      transition={SPRING_FAST}
                                      className="md-pane-1 absolute inset-0 rounded-lg shadow-2xs"
                                    />
                                  )}
                                  <span className="relative z-10">
                                    {tab.label}
                                  </span>
                                </button>
                              );
                            })}
                          </div>
                        </div>
                        <div className="p-3.5 space-y-2">
                          {apiGuideTab === "mcp_http" && (
                            <>
                              <div className="flex items-center justify-between gap-2">
                                <span className="md-fs-xs text-slate-500 dark:text-slate-400">
                                  适用于 Cursor / Windsurf / Claude Code / Cherry Studio / Cline 等支持 Streamable HTTP 的 AI 客户端
                                </span>
                                <button
                                  type="button"
                                  onClick={async () => {
                                    await api.writeClipboardText(
                                      mcpHttpCopyJson,
                                    );
                                    onToast("已复制 MCP 配置到剪贴板");
                                  }}
                                  className="md-text-accent md-fs-xs shrink-0 font-semibold hover:underline cursor-pointer"
                                >
                                  复制 MCP 配置
                                </button>
                              </div>
                              <pre
                                data-no-i18n="true"
                                className="rounded-xl bg-slate-900/95 text-emerald-300 px-3 py-2.5 font-mono md-fs-2xs whitespace-pre-wrap break-all"
                              >
                                {mcpHttpDisplayJson}
                              </pre>
                            </>
                          )}

                          {apiGuideTab === "mcp_stdio" && (
                            <>
                              <div className="flex items-center justify-between gap-2">
                                <span className="md-fs-xs text-slate-500 dark:text-slate-400">
                                  适用于 Claude Desktop / Codex 等本地进程直连模式（无需提前打开界面也可后台静默运行）
                                </span>
                                <button
                                  type="button"
                                  onClick={async () => {
                                    await api.writeClipboardText(mcpStdioJson);
                                    onToast("已复制 stdio 配置到剪贴板");
                                  }}
                                  className="md-text-accent md-fs-xs shrink-0 font-semibold hover:underline cursor-pointer"
                                >
                                  复制 stdio 配置
                                </button>
                              </div>
                              <pre
                                data-no-i18n="true"
                                className="rounded-xl bg-slate-900/95 text-sky-300 px-3 py-2.5 font-mono md-fs-2xs whitespace-pre-wrap break-all"
                              >
                                {mcpStdioJson}
                              </pre>
                            </>
                          )}

                          {apiGuideTab === "direct" && (
                            <>
                              <div className="flex items-center justify-between">
                                <span className="md-fs-xs text-slate-500 dark:text-slate-400">
                                  实时触发单号收信并返回最新验证码 / 激活链接
                                  JSON
                                </span>
                                <button
                                  type="button"
                                  onClick={async () => {
                                    await api.writeClipboardText(
                                      sampleDirectUrl,
                                    );
                                    onToast("已复制直链 API 示例");
                                  }}
                                  className="md-text-accent md-fs-xs font-semibold hover:underline cursor-pointer"
                                >
                                  复制直链
                                </button>
                              </div>
                              <div
                                data-no-i18n="true"
                                className="rounded-xl bg-slate-900/95 text-emerald-300 px-3 py-2.5 font-mono md-fs-2xs break-all"
                              >
                                {`GET http://127.0.0.1:${portNum}/api/v1/code?email=example@outlook.com&refresh=1&token=${shownTokInCode}`}
                              </div>
                            </>
                          )}

                          {apiGuideTab === "catchall" && (
                            <>
                              <div className="flex items-center justify-between">
                                <span className="md-fs-xs text-slate-500 dark:text-slate-400">
                                  泛解析子号纯文本取码、2FA 动态码与批量导号接口
                                </span>
                                <button
                                  type="button"
                                  onClick={async () => {
                                    await api.writeClipboardText(
                                      sampleCatchAllUrl,
                                    );
                                    onToast("已复制泛解析子号取码直链");
                                  }}
                                  className="md-text-accent md-fs-xs font-semibold hover:underline cursor-pointer"
                                >
                                  复制示例
                                </button>
                              </div>
                              <div
                                data-no-i18n="true"
                                className="rounded-xl bg-slate-900/95 text-sky-300 px-3 py-2.5 font-mono md-fs-2xs break-all space-y-1"
                              >
                                <div>
                                  GET /api/v1/code?to=sub01@yourdomain.com&amp;format=text
                                </div>
                                <div>
                                  GET /api/v1/totp?email=example@outlook.com
                                </div>
                                <div>
                                  POST /api/v1/accounts/import &#123;"text":
                                  "a@b.com----pass"&#125;
                                </div>
                              </div>
                            </>
                          )}

                          {apiGuideTab === "python" && (
                            <>
                              <div className="flex items-center justify-between">
                                <span className="md-fs-xs text-slate-500 dark:text-slate-400">
                                  使用 Bearer 请求头安全获取最新验证码
                                </span>
                                <button
                                  type="button"
                                  onClick={async () => {
                                    await api.writeClipboardText(samplePy);
                                    onToast("已复制 Python 示例代码");
                                  }}
                                  className="md-text-accent md-fs-xs font-semibold hover:underline cursor-pointer"
                                >
                                  复制代码
                                </button>
                              </div>
                              <pre
                                data-no-i18n="true"
                                className="rounded-xl bg-slate-900/95 text-amber-200 px-3 py-2.5 font-mono md-fs-2xs whitespace-pre-wrap break-all"
                              >
                                {`import requests\nr = requests.get("http://127.0.0.1:${portNum}/api/v1/code", params={"email": "example@outlook.com", "refresh": "1"}, headers={"Authorization": "Bearer ${shownTokInCode}"})\nprint(r.json()["code"])`}
                              </pre>
                            </>
                          )}

                          {(apiGuideTab === "direct" ||
                            apiGuideTab === "catchall" ||
                            apiGuideTab === "python") && (
                            <div className="md-fs-2xs flex flex-wrap items-center gap-1.5 pt-0.5 text-slate-500 dark:text-slate-400">
                              <span>
                                普通脚本也可直接调用全部 33 项 MCP 工具：
                              </span>
                              <code
                                data-no-i18n="true"
                                className="rounded bg-slate-200/75 dark:bg-white/10 px-1.5 py-0.5 font-mono font-semibold text-slate-700 dark:text-slate-200 select-all"
                              >
                                {`POST http://127.0.0.1:${portNum}/api/v1/tool`}
                              </code>
                            </div>
                          )}
                        </div>
                      </SettingGroup>

                      <SettingGroup title="已全量开放 33 项 MCP 工具（100% 覆盖应用全部功能与凭据操作）">
                        <div className="p-3.5 space-y-2.5">
                          <div className="flex flex-wrap gap-1.5">
                            {[
                              "账号全字段增删改与明文凭据导出",
                              "OAuth2 强制换票取 AccessToken 与设备码登录",
                              "全库并发收信、秒取验证码与批量 2FA 动态码",
                              "FTS5 全文搜信、无截断读信与附件/EML 提取",
                              "带附件智能发信与多发件号轮换群发",
                              "激活链接代理自动访问、高级筛选与邮件翻译",
                              "Outlook 安全审计、云端转发规则与垃圾箱捞信",
                              "代理池管理、API 动态补池、测速与二级链式代理",
                              "插件市场一键安装启停、CF 临时邮与 iCloud 别名全控",
                              "Webhook、自动化规则、定时计划、全局设置与加密备份",
                            ].map((cap) => (
                              <span
                                key={cap}
                                className="md-fs-2xs inline-flex items-center gap-1 rounded-lg border border-slate-200/85 dark:border-white/10 bg-white/90 dark:bg-white/[0.04] px-2.5 py-1 font-semibold text-slate-700 dark:text-slate-200"
                              >
                                <span className="h-1.5 w-1.5 rounded-full bg-emerald-500 shrink-0" />
                                {cap}
                              </span>
                            ))}
                          </div>
                          <div className="md-fs-2xs flex items-center gap-1.5 text-slate-500 dark:text-slate-400">
                            <Lock className="h-3 w-3 shrink-0 text-amber-500" />
                            <span>
                              所有 MCP 与工具直调接口均仅限本机 127.0.0.1 + Token 鉴权，并受应用 PIN 隐私锁屏与只读开关保护
                            </span>
                          </div>
                        </div>
                      </SettingGroup>
                    </>
                  );
                })()}

              {/* ==================== 10. 存储与更新 ==================== */}
              {activeNav === "update" && (
                <>
                  <PaneHeader
                    title="存储与更新"
                    subtitle="管理应用在线无感更新、本地加密数据库瘦身与日志维护"
                  />

                  <SettingGroup title="版本更新与签名保护">
                    <SettingRow
                      title="后台静默下载并无感升级"
                      desc="通过 Ed25519 公钥与 SHA-256 验签后，在退出或重启时原位升级（不影响 MailDesk Data 数据）"
                      onClickRow={() =>
                        setEnt({
                          ...ent,
                          autoUpdateEnabled: !(ent.autoUpdateEnabled ?? true),
                        })
                      }
                    >
                      <UiSwitch
                        checked={ent.autoUpdateEnabled ?? true}
                        onChange={(on) =>
                          setEnt({ ...ent, autoUpdateEnabled: on })
                        }
                      />
                    </SettingRow>

                    <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-3">
                      <span className="md-fs-xs text-slate-500 dark:text-slate-400">
                        手动检测最新发行版或查阅版本改动记录
                      </span>
                      <div className="flex items-center gap-2">
                        {onOpenChangelog && (
                          <motion.button
                            whileTap={{ scale: 0.96 }}
                            type="button"
                            onClick={onOpenChangelog}
                            className="md-active-pill md-text-accent inline-flex items-center gap-1.5 rounded-xl border px-3 py-1.5 font-bold hover:opacity-85 transition cursor-pointer"
                          >
                            <FileText className="h-3.5 w-3.5" />
                            更新说明
                          </motion.button>
                        )}
                        <motion.button
                          type="button"
                          whileTap={{ scale: 0.96 }}
                          onClick={onCheckUpdate}
                          className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 font-semibold text-white shadow-2xs cursor-pointer"
                        >
                          <RefreshCw className="h-3.5 w-3.5" />
                          检查更新
                        </motion.button>
                      </div>
                    </div>
                  </SettingGroup>

                  <SettingGroup
                    title="本地数据占用与维护"
                    extra={
                      <button
                        type="button"
                        onClick={() =>
                          api
                            .openDataDirectory()
                            .catch((e) =>
                              onToast(`打开目录失败：${String(e)}`),
                            )
                        }
                        className="md-text-accent md-fs-xs font-semibold hover:underline cursor-pointer"
                      >
                        打开数据目录 ↗
                      </button>
                    }
                  >
                    <div className="p-3.5 space-y-3">
                      <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
                        <div className="rounded-xl border border-slate-200/80 dark:border-white/10 bg-white/85 dark:bg-white/[0.03] px-2.5 py-2">
                          <div className="md-fs-2xs text-slate-400">
                            SQLite 数据库
                          </div>
                          <div className="md-fs-sm font-bold text-slate-800 dark:text-white mt-0.5 tabular-nums">
                            {storageStats
                              ? formatBytes(storageStats.databaseBytes)
                              : "读取中…"}
                          </div>
                        </div>
                        <div className="rounded-xl border border-slate-200/80 dark:border-white/10 bg-white/85 dark:bg-white/[0.03] px-2.5 py-2">
                          <div className="md-fs-2xs text-slate-400">
                            EML 原件 ({storageStats?.emlCount ?? 0})
                          </div>
                          <div className="md-fs-sm font-bold text-slate-800 dark:text-white mt-0.5 tabular-nums">
                            {storageStats
                              ? formatBytes(storageStats.emlBytes)
                              : "—"}
                          </div>
                        </div>
                        <div className="rounded-xl border border-slate-200/80 dark:border-white/10 bg-white/85 dark:bg-white/[0.03] px-2.5 py-2">
                          <div className="md-fs-2xs text-slate-400">
                            日志与缓存
                          </div>
                          <div className="md-fs-sm font-bold text-slate-800 dark:text-white mt-0.5 tabular-nums">
                            {storageStats
                              ? formatBytes(
                                  storageStats.logsBytes +
                                    storageStats.updateCacheBytes,
                                )
                              : "—"}
                          </div>
                        </div>
                        <div className="rounded-xl border border-emerald-500/25 bg-emerald-500/[0.06] px-2.5 py-2">
                          <div className="md-fs-2xs text-emerald-600 dark:text-emerald-400">
                            总占用空间
                          </div>
                          <div className="md-fs-sm font-extrabold text-emerald-700 dark:text-emerald-300 mt-0.5 tabular-nums">
                            {storageStats
                              ? formatBytes(storageStats.totalBytes)
                              : "—"}
                          </div>
                        </div>
                      </div>

                      <div className="flex flex-wrap items-center gap-2">
                        <motion.button
                          type="button"
                          whileTap={{ scale: 0.96 }}
                          disabled={optimizingStorage}
                          onClick={async () => {
                            setOptimizingStorage(true);
                            try {
                              const out = await api.optimizeLocalStorage(
                                false,
                                true,
                              );
                              setStorageStats(out.stats);
                              onToast(
                                out.freedBytes > 0
                                  ? `已完成数据库碎片压缩与内存释放，节省 ${formatBytes(out.freedBytes)}`
                                  : "已完成数据库碎片整理与运行内存释放",
                              );
                            } catch (e) {
                              onToast(`压缩整理失败：${String(e)}`);
                            } finally {
                              setOptimizingStorage(false);
                            }
                          }}
                          className="md-hover-accent-border inline-flex items-center gap-1.5 rounded-xl border border-slate-200/90 dark:border-white/12 bg-white dark:bg-white/[0.06] px-3 py-1.5 font-semibold text-slate-800 dark:text-slate-100 disabled:opacity-50 transition cursor-pointer shadow-2xs"
                        >
                          <HardDrive className="md-text-accent h-3.5 w-3.5" />
                          {optimizingStorage
                            ? "正在整理压缩…"
                            : "压缩数据库并释放闲置内存"}
                        </motion.button>

                        <button
                          type="button"
                          disabled={optimizingStorage}
                          onClick={async () => {
                            setOptimizingStorage(true);
                            try {
                              const [out] = await Promise.all([
                                api.optimizeLocalStorage(true, true),
                                api.clearRecentLogs().catch(() => {}),
                              ]);
                              setStorageStats(out.stats);
                              onLogsCleared?.();
                              onToast("已清空历史运行日志与临时更新缓存");
                            } catch (e) {
                              onToast(`清理失败：${String(e)}`);
                            } finally {
                              setOptimizingStorage(false);
                            }
                          }}
                          className="inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 px-3 py-1.5 font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/[0.06] disabled:opacity-50 transition cursor-pointer"
                        >
                          <Trash2 className="h-3.5 w-3.5 text-slate-400" />
                          清理运行日志
                        </button>

                        <button
                          type="button"
                          disabled={optimizingStorage}
                          onClick={async () => {
                            const ok = await dialog.confirm({
                              title: "清空全库邮件（保留账号与配置）",
                              message:
                                "确定一键清空本地全部已接收邮件并重置收件游标吗？\n\n您的全部邮箱账号、密码/OAuth 令牌、分组、代理池与系统设置均会 100% 完整保留，下次取件可重新拉取邮件。",
                              confirmLabel: "清空全库邮件",
                              danger: true,
                            });
                            if (!ok) return;
                            setOptimizingStorage(true);
                            try {
                              const deleted = onClearAllMessagesGlobal
                                ? await onClearAllMessagesGlobal()
                                : await api.clearAllMessagesGlobal();
                              const nextStats = await api.getStorageStats();
                              setStorageStats(nextStats);
                              onToast(
                                `已清空全库 ${deleted} 封归档邮件（全部邮箱账号与配置已保留）`,
                              );
                            } catch (e) {
                              onToast(`清空失败：${String(e)}`);
                            } finally {
                              setOptimizingStorage(false);
                            }
                          }}
                          className="inline-flex items-center gap-1 rounded-xl border border-red-400/35 bg-red-500/8 px-3 py-1.5 font-semibold text-red-600 dark:text-red-400 hover:bg-red-500/15 disabled:opacity-50 transition cursor-pointer"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                          清空全库邮件（保留账号）
                        </button>
                      </div>
                    </div>

                    <SettingRow
                      title="运行日志自动保留天数"
                      desc="启动与保存设置时自动清理超期历史日志，避免长期挂机膨胀"
                    >
                      <UiSelect
                        size="sm"
                        className="w-40"
                        value={String(ent.logRetentionDays ?? 7)}
                        onChange={(val) =>
                          setEnt({
                            ...ent,
                            logRetentionDays: Number(val),
                          })
                        }
                        options={[
                          { value: "3", label: "保留最近 3 天" },
                          { value: "7", label: "保留最近 7 天（推荐）" },
                          { value: "15", label: "保留最近 15 天" },
                          { value: "30", label: "保留最近 30 天" },
                          { value: "0", label: "永久保留" },
                        ]}
                      />
                    </SettingRow>
                  </SettingGroup>
                </>
              )}
            </motion.div>
          </AnimatePresence>
        </div>
      </div>

      {/* 底部操作栏 */}
      <div className="flex flex-wrap items-center justify-end gap-2 border-t border-slate-200/70 dark:border-white/[0.08] px-4 py-2.5 bg-slate-50/60 dark:bg-white/[0.02] text-xs shrink-0">
        <button
          type="button"
          onClick={handleCancelWithRollback}
          className="rounded-xl px-3.5 py-1.5 font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/6 transition cursor-pointer"
        >
          取消
        </button>
        <motion.button
          type="button"
          whileTap={{ scale: 0.96 }}
          onClick={handleSaveAll}
          className="md-accent-gradient rounded-xl px-4 py-1.5 font-semibold text-white shadow-sm transition cursor-pointer"
        >
          保存设置
        </motion.button>
      </div>
    </ModalShell>
  );
};
