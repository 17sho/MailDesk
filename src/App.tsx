import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { sendNotification } from "@tauri-apps/plugin-notification";
import { AnimatePresence, motion } from "framer-motion";
import { FileUp, Lock, Puzzle, ShieldCheck, Terminal, Unlock } from "lucide-react";
import { api } from "./api";
import {
  AnimatedLaunchSplash,
  BrandLogoMark,
  rasterizeThemeLogoPngBase64,
} from "./components/BrandLogo";
import { DashboardTab } from "./components/DashboardTab";
import {
  getActiveModalStackCount,
  ModalWarmupContext,
  ModalZIndexOverrideContext,
  SPRING_FAST,
  SPRING_SMOOTH,
  ToastStack,
  useDialog,
  type ToastItem,
} from "./components/UiPrimitives";
import {
  CustomTitlebar,
  FramelessResizeGrips,
  LockScreenTitlebar,
  SlimNavRail,
} from "./components/WindowChrome";
import { modCombo, PLATFORM_CRYPTO_BADGE } from "./platform";
import { executePluginInWorkerSandbox } from "./pluginSandbox";
import { WorkspaceTab } from "./components/WorkspaceTab";
import {
  translateMailDetailPreservingStyle,
  type TranslatedMailResult,
} from "./emailTranslator";
import {
  I18nProvider,
  prewarmI18nEngine,
  resolveAppLocale,
  setCurrentLocale,
  tr,
  useLocaleSnapshot,
} from "./i18n/core";
import {
  applyThemeToDom,
  computeUiAfterPickingTheme,
  computeUiAfterSettingMode,
  getThemeById,
  normalizeUiThemePreferences,
  PAIRED_THEME_MAP,
  persistThemePrefsToLocalStorage,
  readBootLanguageFromLocalStorage,
  readBootLaunchAnimationFromLocalStorage,
  readBootThemeIdFromLocalStorage,
  runThemeRippleTransition,
} from "./themes";
import {
  APP_VERSION,
  applyFontPreferencesToDom,
  computeFontMetrics,
  isCfTempMailAccount,
  isICloudHmeAccount,
  isOutlookFamilyAccount,
  isReadOnlyVirtualAccount,
  type AppLanguage,
  type AttachmentPreviewPayload,
  type ComposeInitialSeed,
  type DashboardOverview,
  type EmailAccount,
  type EnterpriseSettings,
  type FetchProgressBatchEvent,
  type FulltextSearchHit,
  type Group,
  type IdleNewMailEvent,
  type ImportPreviewRow,
  type InstalledPluginView,
  type MailAttachment,
  type MailMessageDetail,
  type MailMessageSummary,
  type OutlookAssistantTab,
  type PluginExecutionOutcome,
  type PluginWorkspaceSnapshot,
  type ProviderPreset,
  type ProxyConfig,
  type Tag,
  type ThemeId,
  type ThemeMode,
  type TotpLivePreview,
  type UiPreferences,
  type UpdateCheckOutcome,
} from "./types";

/**
 * 首屏瘦身 + 共享模块内存预热分包加载器：
 * 同一个动态 import 模块下的全部命名导出共享同一份 resolved 模块字典，
 * 首帧空闲预热一次即可让全部 15 个二级业务弹窗 100% 同步直出，彻底消除首次打开 Suspense 吞首帧导致的丢入场动画。
 */
const sharedLazyModules = new WeakMap<
  () => Promise<any>,
  {
    resolved: Record<string, any> | null;
    promise: Promise<Record<string, any>> | null;
  }
>();

function ensureLazyModule<M extends Record<string, any>>(
  loader: () => Promise<M>,
): Promise<M> {
  let slot = sharedLazyModules.get(loader);
  if (!slot) {
    slot = { resolved: null, promise: null };
    sharedLazyModules.set(loader, slot);
  }
  if (!slot.promise) {
    const targetSlot = slot;
    targetSlot.promise = loader().then((mod) => {
      targetSlot.resolved = mod;
      return mod;
    });
  }
  return slot.promise as Promise<M>;
}

function lazyNamed<M extends Record<string, any>, K extends keyof M>(
  loader: () => Promise<M>,
  exportKey: K,
): readonly [M[K], () => Promise<void>] {
  const LazyComp = React.lazy(() =>
    ensureLazyModule(loader).then((mod) => ({
      default: mod[exportKey] as React.ComponentType<any>,
    })),
  );
  const SyncOrSuspenseWrapper = ((props: any) => {
    const mod = sharedLazyModules.get(loader)?.resolved;
    const SyncComp = mod?.[exportKey as string] as
      | React.ComponentType<any>
      | undefined;
    return SyncComp ? (
      <SyncComp {...props} />
    ) : (
      <React.Suspense fallback={null}>
        <LazyComp {...props} />
      </React.Suspense>
    );
  }) as unknown as M[K];
  return [
    SyncOrSuspenseWrapper,
    () => ensureLazyModule(loader).then(() => undefined),
  ] as const;
}

const loadDialogsModule = () => import("./components/Dialogs");
const loadUtilityModalsModule = () => import("./components/UtilityModals");
const loadPluginsModule = () => import("./components/PluginsTab");
const loadICloudHmeModule = () => import("./components/ICloudHmeModal");
const loadCfTempMailModule = () =>
  import("./components/CloudflareTempMailModal");
const [PluginsTab, preloadPluginsTab] = lazyNamed(
  loadPluginsModule,
  "PluginsTab",
);
const [PluginExecutionResultModal] = lazyNamed(
  loadPluginsModule,
  "PluginExecutionResultModal",
);
const [ICloudHmeModal, preloadICloudHmeModal] = lazyNamed(
  loadICloudHmeModule,
  "ICloudHmeModal",
);
const [CloudflareTempMailModal, preloadCfTempMailModal] = lazyNamed(
  loadCfTempMailModule,
  "CloudflareTempMailModal",
);
const [CommandPaletteModal, preloadCommandPalette] = lazyNamed(
  () => import("./components/CommandPaletteModal"),
  "CommandPaletteModal",
);
const [SettingsModal, preloadSettingsModal] = lazyNamed(
  () => import("./components/SettingsModal"),
  "SettingsModal",
);
const [AliveCheckModal, preloadAliveCheckModal] = lazyNamed(
  () => import("./components/AliveCheckModal"),
  "AliveCheckModal",
);
const [OutlookAssistantModal, preloadOutlookAssistantModal] = lazyNamed(
  () => import("./components/OutlookAssistantModal"),
  "OutlookAssistantModal",
);
const [AttachmentPreviewModal, preloadUtilityModals] = lazyNamed(
  loadUtilityModalsModule,
  "AttachmentPreviewModal",
);
const [CredentialExportModal] = lazyNamed(
  loadUtilityModalsModule,
  "CredentialExportModal",
);
const [AddAccountModal, preloadDialogs] = lazyNamed(
  loadDialogsModule,
  "AddAccountModal",
);
const [BatchEditAccountsModal] = lazyNamed(
  loadDialogsModule,
  "BatchEditAccountsModal",
);
const [ChangelogModal] = lazyNamed(loadDialogsModule, "ChangelogModal");
const [CloseWindowModal] = lazyNamed(loadDialogsModule, "CloseWindowModal");
const [ComposeModal] = lazyNamed(loadDialogsModule, "ComposeModal");
const [ContentFilterModal] = lazyNamed(loadDialogsModule, "ContentFilterModal");
const [ImportModal] = lazyNamed(loadDialogsModule, "ImportModal");
const [MailViewerModal] = lazyNamed(loadDialogsModule, "MailViewerModal");
const [SecurityAuditModal] = lazyNamed(loadDialogsModule, "SecurityAuditModal");
const [StandaloneEmlViewerModal] = lazyNamed(
  loadDialogsModule,
  "StandaloneEmlViewerModal",
);
const [UpdateModal] = lazyNamed(loadDialogsModule, "UpdateModal");
const [UserGuideModal, preloadUserGuideModal] = lazyNamed(
  () => import("./components/UserGuideModal"),
  "UserGuideModal",
);

function preloadAllSecondaryModals(): Promise<void> {
  return Promise.allSettled([
    preloadCommandPalette(),
    preloadSettingsModal(),
    preloadAliveCheckModal(),
    preloadOutlookAssistantModal(),
    preloadUtilityModals(),
    preloadDialogs(),
    preloadPluginsTab(),
    preloadICloudHmeModal(),
    preloadCfTempMailModal(),
    preloadUserGuideModal(),
  ]).then(() => undefined);
}

const DEFAULT_ENTERPRISE: EnterpriseSettings = {
  folders: ["INBOX"],
  maxMessages: 20,
  includeSpecial: true,
  includeSent: true,
  autoLoadImages: true,
  saveEml: false,
  extractKeywords: ["verification code", "验证码", "reset password"],
  extractPattern: "",
  postAction: "none",
  actionTarget: "",
  confirmActions: false,
  scheduleEnabled: false,
  scheduleInterval: 5,
  loginIntervalMin: 0,
  loginIntervalMax: 0,
  ipConcurrency: 2,
  proxyType: "socks5",
  proxyFetchEnabled: false,
  webhookHosts: [],
  translationLanguage: "zh-CN",
  translationConfirm: true,
  dashboardQuickActions: ["accounts", "fetch", "add_account", "content_filter"],
  closeAction: "ask",
  autoCopyCodeOnIdle: true,
  autoStartEnabled: false,
  startMinimized: false,
  globalHotkeysEnabled: true,
  trayMemorySaver: true,
  autoUpdateEnabled: true,
  autoRefreshOutlookToken: true,
  outlookTokenRefreshHours: 24,
  privacyScreenShield: false,
  fetchRecentDays: 0,
  fetchHeadersOnly: false,
  proxyApiUrl: "",
  proxyApiReplacePool: true,
  proxyMaxAccountsPerIp: 0,
  localApiEnabled: true,
  localApiPort: 17880,
  localApiToken: "",
  mcpAllowWrite: true,
  logRetentionDays: 7,
  upstreamProxyEnabled: false,
  upstreamProxyUrl: "",
  rescueJunkToInbox: false,
};

const BOOT_THEME_ID = readBootThemeIdFromLocalStorage();
const BOOT_LANGUAGE = readBootLanguageFromLocalStorage();
setCurrentLocale(resolveAppLocale(BOOT_LANGUAGE));

function readBootUiFromLocalStorage(): UiPreferences {
  let themeMode: ThemeMode = "system";
  let preferredLightTheme: ThemeId = "snow";
  let preferredDarkTheme: ThemeId = "obsidian";
  let fontFamily = "";
  let fontSize = 10;
  let fontWeight = 500;
  try {
    const rawMode = localStorage.getItem("md.themeMode");
    if (rawMode === "light" || rawMode === "dark" || rawMode === "system") {
      themeMode = rawMode;
    }
    const rawLight = localStorage.getItem("md.preferredLightTheme");
    if (rawLight) preferredLightTheme = getThemeById(rawLight).id;
    const rawDark = localStorage.getItem("md.preferredDarkTheme");
    if (rawDark) preferredDarkTheme = getThemeById(rawDark).id;
    fontFamily = localStorage.getItem("md.fontFamily") || "";
    const parsedSize = Number(localStorage.getItem("md.fontSize"));
    if (Number.isFinite(parsedSize) && parsedSize >= 9 && parsedSize <= 18) {
      fontSize = Math.round(parsedSize);
    }
    const parsedWeight = Number(localStorage.getItem("md.fontWeight"));
    if (
      Number.isFinite(parsedWeight) &&
      parsedWeight >= 300 &&
      parsedWeight <= 700
    ) {
      fontWeight = Math.round(parsedWeight);
    }
  } catch {
    // ignore
  }
  return {
    darkTheme: getThemeById(BOOT_THEME_ID).isDark,
    themeId: BOOT_THEME_ID,
    themeMode,
    preferredLightTheme,
    preferredDarkTheme,
    emailDarkMode: "auto",
    launchAnimation: readBootLaunchAnimationFromLocalStorage(),
    language: BOOT_LANGUAGE,
    fontFamily,
    fontSize,
    fontWeight,
  };
}

const DEFAULT_UI: UiPreferences = readBootUiFromLocalStorage();

/**
 * 原子级全量同步外观、字号、语言与开场动画偏好至 DOM 与 localStorage，
 * 显式写回全部 9 个持久化键，确保系统托盘小窗（TrayMenuApp）与下次冷启动 100% 同步无残留。
 */
function syncFullUiToDomAndLocalStorage(rawUi: UiPreferences): UiPreferences {
  const normUi = normalizeUiThemePreferences(rawUi);
  const resolvedLocale = resolveAppLocale(normUi.language);
  setCurrentLocale(resolvedLocale, true);
  applyThemeToDom(normUi.themeId);
  const metrics = applyFontPreferencesToDom(normUi);
  persistThemePrefsToLocalStorage(normUi);
  try {
    const themeDef = getThemeById(normUi.themeId);
    const resolvedMode: ThemeMode =
      normUi.themeMode === "system" ||
      normUi.themeMode === "light" ||
      normUi.themeMode === "dark"
        ? normUi.themeMode
        : themeDef.isDark
          ? "dark"
          : "light";
    const resolvedLight: ThemeId =
      normUi.preferredLightTheme ??
      (themeDef.isDark ? PAIRED_THEME_MAP[themeDef.id] : themeDef.id);
    const resolvedDark: ThemeId =
      normUi.preferredDarkTheme ??
      (themeDef.isDark ? themeDef.id : PAIRED_THEME_MAP[themeDef.id]);
    localStorage.setItem("md.themeId", normUi.themeId);
    localStorage.setItem("md.themeMode", resolvedMode);
    localStorage.setItem("md.preferredLightTheme", resolvedLight);
    localStorage.setItem("md.preferredDarkTheme", resolvedDark);
    localStorage.setItem("md.fontSize", String(metrics.pt));
    localStorage.setItem("md.fontWeight", String(normUi.fontWeight || 500));
    localStorage.setItem("md.fontFamily", normUi.fontFamily || "");
    localStorage.setItem("md.language", normUi.language || "system");
    localStorage.setItem(
      "md.launchAnimation",
      normUi.launchAnimation === false ? "0" : "1",
    );
  } catch {
    // ignore
  }
  return normUi;
}

const TAB_ORDER: Record<"dashboard" | "workspace" | "plugins", number> = {
  dashboard: 0,
  workspace: 1,
  plugins: 2,
};

export const App: React.FC = () => {
  useLocaleSnapshot();
  const dialog = useDialog();
  const [activeTab, setActiveTabRaw] = useState<
    "dashboard" | "workspace" | "plugins"
  >("dashboard");
  const activeTabRef = useRef<"dashboard" | "workspace" | "plugins">(
    "dashboard",
  );
  activeTabRef.current = activeTab;
  const [workspaceMounted, setWorkspaceMounted] = useState(false);
  const [workspacePrewarmed, setWorkspacePrewarmed] = useState(false);
  const [pluginsMounted, setPluginsMounted] = useState(false);
  const [pluginsPrewarmed, setPluginsPrewarmed] = useState(false);
  const [animatingTabs, setAnimatingTabs] = useState<
    Set<"dashboard" | "workspace" | "plugins">
  >(() => new Set());
  const tabAnimTimersRef = useRef<
    Map<"dashboard" | "workspace" | "plugins", number>
  >(new Map());

  useEffect(() => {
    return () => {
      for (const tid of tabAnimTimersRef.current.values()) {
        window.clearTimeout(tid);
      }
      tabAnimTimersRef.current.clear();
    };
  }, []);

  const commitTabSwitch = useCallback(
    (next: "dashboard" | "workspace" | "plugins") => {
      if (next === "workspace") setWorkspaceMounted(true);
      if (next === "plugins") setPluginsMounted(true);
      const prev = activeTabRef.current;
      if (prev === next) return;
      activeTabRef.current = next;
      setAnimatingTabs((prevSet) => new Set([...prevSet, prev, next]));

      const scheduleTabSettle = (
        tab: "dashboard" | "workspace" | "plugins",
        delayMs: number,
      ) => {
        const oldTid = tabAnimTimersRef.current.get(tab);
        if (oldTid !== undefined) {
          window.clearTimeout(oldTid);
        }
        const tid = window.setTimeout(() => {
          tabAnimTimersRef.current.delete(tab);
          setAnimatingTabs((cur) => {
            if (!cur.has(tab)) return cur;
            const nextSet = new Set(cur);
            nextSet.delete(tab);
            return nextSet;
          });
        }, delayMs);
        tabAnimTimersRef.current.set(tab, tid);
      };

      scheduleTabSettle(prev, 260);
      scheduleTabSettle(next, 620);
      setActiveTabRaw(next);
    },
    [],
  );

  const setActiveTab = useCallback(
    (next: "dashboard" | "workspace" | "plugins") => {
      if (activeTabRef.current === next) return;
      if (
        next === "plugins" &&
        !sharedLazyModules.get(loadPluginsModule)?.resolved
      ) {
        preloadPluginsTab()
          .catch(() => {})
          .finally(() => {
            commitTabSwitch("plugins");
          });
        return;
      }
      commitTabSwitch(next);
    },
    [commitTabSwitch],
  );
  const [presets, setPresets] = useState<ProviderPreset[]>([]);
  const [overview, setOverview] = useState<DashboardOverview | null>(null);
  const [accounts, setAccounts] = useState<EmailAccount[]>([]);
  const [groups, setGroups] = useState<Group[]>([]);
  const [tags, setTags] = useState<Tag[]>([]);
  const [proxies, setProxies] = useState<ProxyConfig[]>([]);
  const [enterprise, setEnterprise] =
    useState<EnterpriseSettings>(DEFAULT_ENTERPRISE);
  const [ui, setUi] = useState<UiPreferences>(DEFAULT_UI);
  const [livePreviewUi, setLivePreviewUi] = useState<UiPreferences | null>(
    null,
  );
  const [previewLanguage, setPreviewLanguage] = useState<AppLanguage | null>(
    null,
  );
  const effectiveLocale = useMemo(
    () => resolveAppLocale(previewLanguage ?? ui.language),
    [previewLanguage, ui.language],
  );
  setCurrentLocale(effectiveLocale);

  useEffect(() => {
    api.syncAppLanguage(effectiveLocale).catch(() => {});
  }, [effectiveLocale]);
  const [hiddenColumns, setHiddenColumns] = useState<string[]>([
    "protocol",
    "server",
  ]);

  const [selectedAccountId, setSelectedAccountId] = useState<number | null>(
    null,
  );
  const [batchEditAccountIds, setBatchEditAccountIds] = useState<
    number[] | null
  >(null);
  const [messages, setMessages] = useState<MailMessageSummary[]>([]);
  const [messageQuery, setMessageQuery] = useState("");
  const [selectedMessageId, setSelectedMessageId] = useState<number | null>(
    null,
  );
  const [selectedMessageDetail, setSelectedMessageDetail] =
    useState<MailMessageDetail | null>(null);
  const [hydratingRemoteImages, setHydratingRemoteImages] = useState(false);
  const msgReqSeqRef = useRef(0);
  const didBootMessagesRef = useRef(false);
  const [bootstrapped, setBootstrapped] = useState(false);

  const [concurrency, setConcurrency] = useState(5);
  const [fetchRunning, setFetchRunning] = useState(false);
  const [fetchStopping, setFetchStopping] = useState(false);
  const [refreshingTokens, setRefreshingTokens] = useState(false);
  const [fetchProgress, setFetchProgress] = useState<{
    completed: number;
    total: number;
  } | null>(null);

  const [logsOpen, setLogsOpen] = useState(false);
  const [logs, setLogs] = useState<string[]>([]);
  const pendingLogsRef = useRef<string[]>([]);
  const logsOpenRef = useRef<boolean>(false);
  logsOpenRef.current = logsOpen;
  const logFlushTimerRef = useRef<number | null>(null);

  useEffect(() => {
    if (logsOpen) {
      if (logFlushTimerRef.current !== null) {
        window.clearTimeout(logFlushTimerRef.current);
        logFlushTimerRef.current = null;
      }
      setLogs([...pendingLogsRef.current]);
    }
  }, [logsOpen]);
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const [isDraggingFile, setIsDraggingFile] = useState(false);
  const [windowMaximized, setWindowMaximized] = useState(false);
  const [shaderWarmupActive] = useState(true);
  const [modalsChunkReady, setModalsChunkReady] = useState(false);
  const [modalWarmupStep, setModalWarmupStep] = useState<number>(0);
  const modalWarmupDoneRef = useRef(false);
  const warmupHostRef = useRef<HTMLDivElement | null>(null);
  const [splashRunKey, setSplashRunKey] = useState(0);
  const bootSplashTimersRef = useRef<number[]>([]);
  const [bootSplashPhase, setBootSplashPhase] = useState<
    "prewarm" | "playing" | "exiting" | "done"
  >(() => {
    if (!readBootLaunchAnimationFromLocalStorage()) {
      return "done";
    }
    if (
      typeof window !== "undefined" &&
      window.matchMedia &&
      window.matchMedia("(prefers-reduced-motion: reduce)").matches
    ) {
      return "done";
    }
    return "prewarm";
  });

  const clearBootSplashTimers = useCallback(() => {
    for (const tid of bootSplashTimersRef.current) {
      window.clearTimeout(tid);
    }
    bootSplashTimersRef.current = [];
  }, []);

  const playLaunchSplashTimeline = useCallback(() => {
    clearBootSplashTimers();
    setBootSplashPhase("playing");
    const tExit = window.setTimeout(() => {
      setBootSplashPhase((prev) => (prev === "playing" ? "exiting" : prev));
    }, 1120);
    const tDone = window.setTimeout(() => {
      setBootSplashPhase("done");
    }, 1730);
    bootSplashTimersRef.current = [tExit, tDone];
  }, [clearBootSplashTimers]);

  // 各类业务弹窗与全局命令面板开关
  const [commandPaletteOpen, setCommandPaletteOpen] = useState(false);
  const [addAccountModal, setAddAccountModal] = useState<{
    open: boolean;
    editing: EmailAccount | null;
  }>({ open: false, editing: null });
  const [importModal, setImportModal] = useState<{
    open: boolean;
    rows: ImportPreviewRow[] | null;
    seq?: number;
  }>({ open: false, rows: null, seq: 0 });
  const [composeState, setComposeState] = useState<{
    senders: EmailAccount[];
    seed?: ComposeInitialSeed | null;
  } | null>(null);
  const [filterAccountId, setFilterAccountId] = useState<
    number | null | undefined
  >(undefined);
  const [viewerState, setViewerState] = useState<{
    account: EmailAccount;
    messageId?: number;
  } | null>(null);
  const [auditAccount, setAuditAccount] = useState<EmailAccount | null>(null);
  const [outlookAssistantState, setOutlookAssistantState] = useState<{
    targets: EmailAccount[];
    initialTab?:
      | "rescue_oauth"
      | "cloud_rules"
      | "alias_password"
      | "security_unlock";
  } | null>(null);
  const [standaloneEmlDetail, setStandaloneEmlDetail] =
    useState<MailMessageDetail | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsInitialTab, setSettingsInitialTab] = useState<
    string | undefined
  >(undefined);
  const [userGuideOpen, setUserGuideOpen] = useState(false);
  const [aliveCheckOpen, setAliveCheckOpen] = useState(false);
  const [aliveCheckSeedIds, setAliveCheckSeedIds] = useState<Set<number>>(
    () => new Set(),
  );
  const [quickFetchingIds, setQuickFetchingIds] = useState<Set<number>>(
    () => new Set(),
  );
  const [externalCheckedAccountIds, setExternalCheckedAccountIds] = useState<
    number[] | null
  >(null);
  const [attachmentPreviewState, setAttachmentPreviewState] = useState<{
    att: MailAttachment;
    payload: AttachmentPreviewPayload;
  } | null>(null);
  const [credExportModal, setCredExportModal] = useState<{
    accountIds: number[] | null;
    scopeLabel: string;
    totalCount: number;
  } | null>(null);
  const [readerHighlightQuery, setReaderHighlightQuery] = useState("");
  const [closeModalOpen, setCloseModalOpen] = useState(false);
  const [pluginSnapshot, setPluginSnapshot] =
    useState<PluginWorkspaceSnapshot | null>(null);
  const [icloudHmeModalState, setIcloudHmeModalState] = useState<{
    defaultHost: string;
    defaultBatchCount: number;
  } | null>(null);
  const [cfTempMailModalState, setCfTempMailModalState] = useState<{
    defaultBatchCount: number;
  } | null>(null);
  const [runningReaderPluginId, setRunningReaderPluginId] = useState<
    string | null
  >(null);
  const [readerPluginResult, setReaderPluginResult] = useState<{
    pluginName: string;
    pluginIcon: string;
    accentColor: string;
    outcome: PluginExecutionOutcome;
  } | null>(null);
  const [externalStatusFilter, setExternalStatusFilter] = useState("");
  const [externalMailFilter, setExternalMailFilter] = useState<
    "all" | "otp" | "unread" | "junk" | "sent" | "starred" | ""
  >("");

  // 在线更新状态与版本更新日志面板
  const [updateInfo, setUpdateInfo] = useState<UpdateCheckOutcome | null>(null);
  const [updateModalOpen, setUpdateModalOpen] = useState(false);
  const [changelogModalOpen, setChangelogModalOpen] = useState(false);
  const [updateState, setUpdateState] = useState<
    "available" | "downloading" | "ready" | "error"
  >("available");
  const [updateProgress, setUpdateProgress] = useState<{
    downloaded: number;
    total: number;
    percent: number;
  } | null>(null);
  const [updateError, setUpdateError] = useState("");

  // 应用级隐私 PIN 码锁屏与闲置自动上锁状态
  const [appLocked, setAppLocked] = useState(false);
  const [hasLockPin, setHasLockPin] = useState(false);
  const [lockPinInput, setLockPinInput] = useState("");
  const [lockPinError, setLockPinError] = useState("");
  const [unlockingPin, setUnlockingPin] = useState(false);
  const lastUserActivityRef = useRef<number>(Date.now());

  useEffect(() => {
    setHasLockPin(Boolean(enterprise.appLockPinHash?.trim()));
  }, [enterprise.appLockPinHash]);

  // 实时 2FA TOTP 动态码与 30 秒纪元同步（1Hz 倒计时秒针已下沉至可见 TotpCountdownChip，App 仅在跨越 30 秒边界时更新一次纪元）
  const [totpPreviews, setTotpPreviews] = useState<
    Record<string, TotpLivePreview>
  >({});
  const [totpEpoch30, setTotpEpoch30] = useState<number>(() =>
    Math.floor(Date.now() / 30000),
  );

  // 供后台流式事件读取最新筛选与写信弹窗状态的稳定引用
  const accountsRef = useRef<EmailAccount[]>([]);
  accountsRef.current = accounts;
  const enterpriseRef = useRef<EnterpriseSettings>(enterprise);
  enterpriseRef.current = enterprise;
  const selectedAccountIdRef = useRef<number | null>(null);
  selectedAccountIdRef.current = selectedAccountId;
  const selectedMessageIdRef = useRef<number | null>(null);
  selectedMessageIdRef.current = selectedMessageId;
  const messageQueryRef = useRef<string>("");
  messageQueryRef.current = messageQuery;
  const composeOpenRef = useRef<boolean>(false);
  composeOpenRef.current = Boolean(composeState);
  const appLockedRef = useRef<boolean>(false);
  appLockedRef.current = appLocked;
  const pendingOpenSettingsAfterUnlockRef = useRef<boolean>(false);
  const pluginAbortControllerRef = useRef<AbortController | null>(null);
  const overviewStreamTimerRef = useRef<number | null>(null);
  const listReqSeqRef = useRef<number>(0);
  const latestSavedUiRef = useRef<UiPreferences>(ui);
  latestSavedUiRef.current = ui;
  const previewUiDraftRef = useRef<UiPreferences | null>(null);
  const [previewSplashThemeId, setPreviewSplashThemeId] =
    useState<ThemeId | null>(null);
  const themeTransitionSeqRef = useRef<number>(0);

  // 常驻面板稳定回调上下文引用：始终同步最新瞬时状态，使传给 DashboardTab / WorkspaceTab / PluginsTab 的全部回调恒定不变
  const workspaceCbCtxRef = useRef<{
    dialog: ReturnType<typeof useDialog>;
    ui: UiPreferences;
    enterprise: EnterpriseSettings;
    accounts: EmailAccount[];
    effectiveAccounts: EmailAccount[];
    realSendableAccounts: EmailAccount[];
    messages: MailMessageSummary[];
    effectiveMessages: MailMessageSummary[];
    hiddenColumns: string[];
    selectedAccountId: number | null;
    selectedMessageId: number | null;
    selectedMessageDetail: MailMessageDetail | null;
    messageQuery: string;
    concurrency: number;
    quickFetchingIds: Set<number>;
    refreshingTokens: boolean;
    runningReaderPluginId: string | null;
    installedICloudHmePlugin: InstalledPluginView | null;
    installedCfTempMailPlugin: InstalledPluginView | null;
  }>({
    dialog,
    ui,
    enterprise,
    accounts,
    effectiveAccounts: accounts,
    realSendableAccounts: accounts,
    messages,
    effectiveMessages: messages,
    hiddenColumns,
    selectedAccountId,
    selectedMessageId,
    selectedMessageDetail,
    messageQuery,
    concurrency,
    quickFetchingIds,
    refreshingTokens,
    runningReaderPluginId,
    installedICloudHmePlugin: null,
    installedCfTempMailPlugin: null,
  });

  useEffect(() => {
    if (typeof document !== "undefined") {
      document.documentElement.setAttribute(
        "data-app-locked",
        appLocked ? "1" : "0",
      );
    }
    if (appLocked && typeof window !== "undefined") {
      setToasts([]);
      setIsDraggingFile(false);
      if (pluginAbortControllerRef.current) {
        pluginAbortControllerRef.current.abort();
        pluginAbortControllerRef.current = null;
      }
      setRunningReaderPluginId(null);
      setReaderPluginResult(null);
      setCommandPaletteOpen(false);
      window.dispatchEvent(new Event("maildesk-app-locked"));
    } else if (typeof window !== "undefined") {
      window.dispatchEvent(new Event("maildesk-app-unlocked"));
    }
  }, [appLocked]);

  const dismissToast = useCallback((id: string) => {
    setToasts((prev) => prev.filter((x) => x.id !== id));
  }, []);

  const showToast = useCallback(
    (
      msg: string,
      opts?: {
        code?: string;
        actionLabel?: string;
        onAction?: () => void;
        durationMs?: number;
      },
    ) => {
      const translatedMsg = tr(msg);
      const translatedAction = opts?.actionLabel
        ? tr(opts.actionLabel)
        : undefined;
      const durationMs = opts?.durationMs ?? 3800;
      setToasts((prev) => {
        const latest = prev.length > 0 ? prev[prev.length - 1] : null;
        if (
          latest &&
          latest.message === translatedMsg &&
          (latest.code ?? undefined) === (opts?.code ?? undefined)
        ) {
          const refreshed: ToastItem = {
            ...latest,
            actionLabel: translatedAction ?? latest.actionLabel,
            onAction: opts?.onAction ?? latest.onAction,
            durationMs,
            resetSeq: (latest.resetSeq ?? 0) + 1,
          };
          return [...prev.slice(0, -1), refreshed];
        }
        const id = `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
        return [
          ...prev.slice(-5),
          {
            id,
            message: translatedMsg,
            code: opts?.code,
            actionLabel: translatedAction,
            onAction: opts?.onAction,
            durationMs,
            resetSeq: 0,
          },
        ];
      });
    },
    [],
  );

  const currentTheme = useMemo(() => getThemeById(ui.themeId), [ui.themeId]);
  const effectiveFontSize = livePreviewUi?.fontSize ?? ui.fontSize;
  const fontMetrics = useMemo(
    () => computeFontMetrics(effectiveFontSize),
    [effectiveFontSize],
  );
  const emailDarkAdapt = ui.emailDarkMode !== "light";

  // 应用主题属性与字号层级变量（若设置中心正在实时预览字号/字重草稿，优先保持草稿 DOM 字号不被主题/开场动画开关覆写）
  useEffect(() => {
    applyThemeToDom(ui.themeId);
    applyFontPreferencesToDom(previewUiDraftRef.current ?? ui);
    persistThemePrefsToLocalStorage(ui);
  }, [ui]);

  // 在设置中心预览开场动画期间按 Esc 优先跳过开场动画遮罩，避免穿透关闭底层未保存的设置弹窗
  useEffect(() => {
    if (bootSplashPhase === "done") {
      setPreviewSplashThemeId(null);
      return;
    }
    if (!settingsOpen) return;
    const onCaptureEsc = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      e.stopImmediatePropagation();
      setBootSplashPhase((prev) => {
        if (prev === "playing" || prev === "prewarm") {
          clearBootSplashTimers();
          const tDone = window.setTimeout(
            () => setBootSplashPhase("done"),
            615,
          );
          bootSplashTimersRef.current = [tDone];
          return "exiting";
        }
        return prev;
      });
    };
    window.addEventListener("keydown", onCaptureEsc, true);
    return () => window.removeEventListener("keydown", onCaptureEsc, true);
  }, [bootSplashPhase, clearBootSplashTimers, settingsOpen]);

  // 实时监听 Windows 系统浅色 / 深色模式切换（当处于“跟随系统”模式时秒级自动响应）
  useEffect(() => {
    if (!window.matchMedia) return;
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    const onSysThemeChange = (ev: MediaQueryListEvent) => {
      if (ui.themeMode !== "system") return;
      const nextUi = computeUiAfterSettingMode(ui, "system", ev.matches);
      persistThemePrefsToLocalStorage(nextUi);
      applyThemeToDom(nextUi.themeId);
      api.syncWindowThemeBg(nextUi.themeId).catch(() => {});
      setUi(nextUi);
      api.saveUiPreferences(nextUi).catch(() => {});
    };
    mq.addEventListener("change", onSysThemeChange);
    return () => mq.removeEventListener("change", onSysThemeChange);
  }, [ui]);

  // 主题切换动画结束后，异步将当前主题专属的双层棱镜图标同步到系统托盘与运行时窗口图标
  useEffect(() => {
    let cancelled = false;
    const timer = window.setTimeout(() => {
      rasterizeThemeLogoPngBase64(ui.themeId)
        .then((pngBase64) => {
          if (!cancelled && pngBase64) {
            api.syncThemeRuntimeIcon(pngBase64).catch(() => {});
          }
        })
        .catch(() => {});
    }, 390);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [ui.themeId]);

  // 统一提交主题状态并触发纯 GPU 圆形光圈扩散过渡（带过渡序号防旧 ViewTransition 回调覆写）
  const commitUiThemeWithRipple = useCallback(
    (nextUi: UiPreferences, origin: { x: number; y: number } | null) => {
      const seq = ++themeTransitionSeqRef.current;
      persistThemePrefsToLocalStorage(nextUi);
      api.syncWindowThemeBg(nextUi.themeId).catch(() => {});
      if (nextUi.themeId === ui.themeId) {
        setUi(nextUi);
        api.saveUiPreferences(nextUi).catch(() => {});
        return;
      }
      runThemeRippleTransition(origin, nextUi.themeId, () => {
        if (themeTransitionSeqRef.current !== seq) {
          applyThemeToDom(latestSavedUiRef.current.themeId);
          return;
        }
        setUi(nextUi);
        api.saveUiPreferences(nextUi).catch(() => {});
      });
    },
    [ui.themeId],
  );

  // 原子级无竞态回滚实时外观/语言预览状态（不弹切换提示 Toast，作废任何在途 startViewTransition 回调，并全量还原 localStorage 基准键）
  const handleRestoreUiLive = useCallback((restoredUi: UiPreferences) => {
    themeTransitionSeqRef.current += 1;
    previewUiDraftRef.current = null;
    setLivePreviewUi(null);
    setPreviewLanguage(null);
    applyThemeToDom(restoredUi.themeId);
    applyFontPreferencesToDom(restoredUi);
    persistThemePrefsToLocalStorage(restoredUi);
    setCurrentLocale(resolveAppLocale(restoredUi.language), true);
    const normUi = syncFullUiToDomAndLocalStorage(restoredUi);
    latestSavedUiRef.current = normUi;
    const nextLocale = resolveAppLocale(normUi.language);
    setUi(normUi);
    api.syncWindowThemeBg(normUi.themeId).catch(() => {});
    api.syncAppLanguage(nextLocale).catch(() => {});
    api.saveUiPreferences(normUi).catch(() => {});

    // 防御设置弹窗退场动画期间残余微任务/动画帧覆写，确保系统托盘小窗与下次冷启动 100% 同步回滚
    const guardRollback = () => {
      if (previewUiDraftRef.current === null) {
        syncFullUiToDomAndLocalStorage(latestSavedUiRef.current);
      }
    };
    queueMicrotask(guardRollback);
    if (typeof requestAnimationFrame === "function") {
      requestAnimationFrame(() => {
        guardRollback();
        requestAnimationFrame(guardRollback);
      });
    }
  }, []);

  const handleSelectThemeWithRipple = useCallback(
    (nextThemeId: ThemeId, origin: { x: number; y: number }) => {
      const nextUi = computeUiAfterPickingTheme(ui, nextThemeId);
      commitUiThemeWithRipple(nextUi, origin);
    },
    [commitUiThemeWithRipple, ui],
  );

  const handleSelectThemeModeWithRipple = useCallback(
    (mode: ThemeMode, origin: { x: number; y: number }) => {
      const nextUi = computeUiAfterSettingMode(ui, mode);
      commitUiThemeWithRipple(nextUi, origin);
      if (mode === "system") {
        const lName = getThemeById(nextUi.preferredLightTheme).name;
        const dName = getThemeById(nextUi.preferredDarkTheme).name;
        showToast(`已开启跟随系统切换（日间：${lName} ⇄ 夜间：${dName}）`);
      }
    },
    [commitUiThemeWithRipple, showToast, ui],
  );

  const handleFlipDayNightWithRipple = useCallback(
    (origin: { x: number; y: number }) => {
      const targetMode: ThemeMode = currentTheme.isDark ? "light" : "dark";
      const nextUi = computeUiAfterSettingMode(ui, targetMode);
      commitUiThemeWithRipple(nextUi, origin);
    },
    [commitUiThemeWithRipple, currentTheme.isDark, ui],
  );

  const handleToggleEmailDarkAdapt = useCallback(async () => {
    const curUi = workspaceCbCtxRef.current.ui;
    const nextMode = curUi.emailDarkMode === "light" ? "auto" : "light";
    const nextUi: UiPreferences = { ...curUi, emailDarkMode: nextMode };
    setUi(nextUi);
    await api.saveUiPreferences(nextUi).catch(() => {});
    showToast(
      nextMode === "auto"
        ? "已开启 HTML 邮件智能护眼暗色适配"
        : "已切换为 HTML 邮件原色白底纸张",
    );
  }, [showToast]);

  const reloadCoreData = useCallback(async () => {
    const [ov, accs, grps, tgs, prxs] = await Promise.all([
      api.getDashboardOverview(),
      api.listAccounts(),
      api.listGroups(),
      api.listTags(),
      api.listProxies(),
    ]);
    setOverview(ov);
    setAccounts(accs);
    setGroups(grps);
    setTags(tgs);
    setProxies(prxs);
  }, []);

  const reloadMessages = useCallback(
    async (accId: number | null, q?: string, limit: number = 3000) => {
      const effectiveQ = q !== undefined ? q : messageQueryRef.current;
      const seq = ++listReqSeqRef.current;
      const rows = await api.listMessages(accId, effectiveQ, limit);
      if (seq !== listReqSeqRef.current) return;
      setMessages(rows);

      const curMid = selectedMessageIdRef.current;
      if (curMid != null) {
        const updatedRow = rows.find((r) => r.messageId === curMid);
        if (!updatedRow) {
          if (!effectiveQ.trim()) {
            msgReqSeqRef.current += 1;
            setSelectedMessageId(null);
            setSelectedMessageDetail(null);
            setHydratingRemoteImages(false);
          }
        } else {
          setSelectedMessageDetail((prev) => {
            if (!prev || prev.summary.messageId !== updatedRow.messageId) {
              return prev;
            }
            const oldSum = prev.summary;
            const matchedChanged =
              oldSum.matchedValues.length !== updatedRow.matchedValues.length ||
              oldSum.matchedValues.some(
                (v, i) => v !== updatedRow.matchedValues[i],
              );
            const oldLinks = oldSum.actionLinks ?? [];
            const newLinks = updatedRow.actionLinks ?? [];
            const linksChanged =
              oldLinks.length !== newLinks.length ||
              oldLinks.some((v, i) => v !== newLinks[i]);
            if (
              oldSum.isRead !== updatedRow.isRead ||
              oldSum.isStarred !== updatedRow.isStarred ||
              (oldSum.note ?? "") !== (updatedRow.note ?? "") ||
              matchedChanged ||
              linksChanged
            ) {
              return { ...prev, summary: updatedRow };
            }
            return prev;
          });
        }
      }
    },
    [],
  );

  const externalSyncTimerRef = useRef<number | null>(null);
  const externalSyncInFlightRef = useRef<boolean>(false);
  const externalSyncPendingRef = useRef<{ core: boolean; messages: boolean }>({
    core: false,
    messages: false,
  });

  const scheduleExternalSync = useCallback(
    (flags: { core?: boolean; messages?: boolean }) => {
      if (flags.core) externalSyncPendingRef.current.core = true;
      if (flags.messages) externalSyncPendingRef.current.messages = true;
      if (externalSyncTimerRef.current !== null) return;

      const armTimer = () => {
        externalSyncTimerRef.current = window.setTimeout(async () => {
          externalSyncTimerRef.current = null;
          if (externalSyncInFlightRef.current) {
            armTimer();
            return;
          }
          const todo = externalSyncPendingRef.current;
          externalSyncPendingRef.current = { core: false, messages: false };
          if (appLockedRef.current || (!todo.core && !todo.messages)) return;
          externalSyncInFlightRef.current = true;
          try {
            if (todo.core) {
              await reloadCoreData();
            }
            if (todo.messages) {
              await reloadMessages(
                selectedAccountIdRef.current,
                undefined,
                3000,
              );
            }
          } catch {
            // ignore
          } finally {
            externalSyncInFlightRef.current = false;
            if (
              externalSyncPendingRef.current.core ||
              externalSyncPendingRef.current.messages
            ) {
              armTimer();
            }
          }
        }, 60);
      };

      armTimer();
    },
    [reloadCoreData, reloadMessages],
  );

  // 零闪屏单次快照冷启动：后台单次 IPC (< 8ms) 注入全量数据并完成首帧真实 DOM 绘制后，再一次性最大化/唤出原生窗口
  useEffect(() => {
    (async () => {
      let autoUpdateOn = true;
      try {
        const snap = await api.bootstrapWorkspace();
        autoUpdateOn = snap.enterprise.autoUpdateEnabled !== false;
        const normUi = normalizeUiThemePreferences(snap.ui);
        applyThemeToDom(normUi.themeId);
        applyFontPreferencesToDom(normUi);
        persistThemePrefsToLocalStorage(normUi);
        api.syncWindowThemeBg(normUi.themeId).catch(() => {});
        if (
          normUi.themeId !== snap.ui.themeId ||
          normUi.darkTheme !== snap.ui.darkTheme
        ) {
          api.saveUiPreferences(normUi).catch(() => {});
        }

        setPresets(snap.presets);
        setEnterprise(snap.enterprise);
        const bootHasPin = Boolean(snap.enterprise.appLockPinHash?.trim());
        setHasLockPin(bootHasPin);
        if (bootHasPin) {
          setToasts([]);
          setAppLocked(true);
        } else {
          api.getPluginWorkspace().then(setPluginSnapshot).catch(() => {});
        }
        setUi(normUi);
        setHiddenColumns(snap.hiddenColumns);
        pendingLogsRef.current = snap.recentLogs.slice(-2000);
        setLogs(pendingLogsRef.current);
        setFetchRunning(snap.fetchRunning);
        setOverview(snap.overview);
        setAccounts(snap.accounts);
        setGroups(snap.groups);
        setTags(snap.tags);
        setProxies(snap.proxies);
        setMessages(snap.messages);
        setBootstrapped(true);
        if (snap.launchEml) {
          setStandaloneEmlDetail(snap.launchEml);
        }
        if (normUi.launchAnimation === false) {
          clearBootSplashTimers();
          setBootSplashPhase("done");
        }
      } finally {
        // 窗口已在 Alpha=0 全透明预热态处于最终全屏/常规分辨率，
        // 等待两轮动画帧 + 36ms 让 WebView2 独立 GPU 进程完成全屏 DirectComposition 纹理与启动徽标多图层上传，
        // 随后在触发 DWM 原生硬件渐显的同一时刻解锁 120fps 纯 GPU 双层棱镜舒展开场与视差叠化衔接
        requestAnimationFrame(() => {
          requestAnimationFrame(() => {
            window.setTimeout(() => {
              api.revealMainWindow().catch(() => {});
              if (
                (typeof document !== "undefined" && document.hidden) ||
                !readBootLaunchAnimationFromLocalStorage()
              ) {
                clearBootSplashTimers();
                setBootSplashPhase("done");
              } else {
                setBootSplashPhase((prev) => {
                  if (prev !== "prewarm") return prev;
                  clearBootSplashTimers();
                  const tExit = window.setTimeout(() => {
                    setBootSplashPhase((cur) =>
                      cur === "playing" ? "exiting" : cur,
                    );
                  }, 1120);
                  const tDone = window.setTimeout(() => {
                    setBootSplashPhase("done");
                  }, 1730);
                  bootSplashTimersRef.current = [tExit, tDone];
                  return "playing";
                });
              }
              // 首帧完整亮起后利用浏览器空闲时间静默预热全部二级业务弹窗分包、多语言模板正则与邮箱工作区后台图层
              const runIdlePrewarm = () => {
                prewarmI18nEngine();
                preloadAllSecondaryModals().then(() => {
                  setModalsChunkReady(true);
                });
                setWorkspacePrewarmed(true);
                setWorkspaceMounted(true);
                preloadPluginsTab()
                  .then(() => {
                    setPluginsPrewarmed(true);
                    setPluginsMounted(true);
                  })
                  .catch(() => {});
              };
              const ric = (
                window as Window & {
                  requestIdleCallback?: (
                    cb: () => void,
                    opts?: { timeout: number },
                  ) => number;
                }
              ).requestIdleCallback;
              if (typeof ric === "function") {
                ric(runIdlePrewarm, { timeout: 350 });
              } else {
                window.setTimeout(runIdlePrewarm, 90);
              }
            }, 36);
          });
        });
      }

      // 检测是否刚刚完成新版本升级：首次进入新版本时在右下角提示可查看本次更新详情
      try {
        const lastSeenVer = localStorage.getItem("md.lastSeenChangelogVer");
        if (lastSeenVer && lastSeenVer !== APP_VERSION) {
          window.setTimeout(() => {
            showToast(`🎉 已成功升级至 MailDesk v${APP_VERSION}`, {
              actionLabel: "查看更新内容",
              onAction: () => setChangelogModalOpen(true),
              durationMs: 10000,
            });
          }, 1900);
        }
        localStorage.setItem("md.lastSeenChangelogVer", APP_VERSION);
      } catch {
        // ignore
      }

      window.setTimeout(async () => {
        try {
          const up = await api.checkAppUpdate(false);
          if (!up.hasUpdate) return;
          setUpdateInfo(up);
          if (autoUpdateOn) {
            setUpdateState("downloading");
            setUpdateError("");
            try {
              await api.downloadAppUpdate(
                up.assetName,
                up.assetUrl,
                up.assetSize,
                up.expectedSha256,
              );
              setUpdateState("ready");
              showToast(
                `✨ 新版本 v${up.latestVersion} 已在后台准备就绪（附完整更新说明）`,
                {
                  actionLabel: "查看更新并升级",
                  onAction: () => setUpdateModalOpen(true),
                  durationMs: 12000,
                },
              );
            } catch (err) {
              setUpdateState("available");
              setUpdateError(String(err));
            }
          } else {
            setUpdateModalOpen(true);
          }
        } catch {
          // 静默忽略网络离线
        }
      }, 1500);
    })();
  }, [showToast]);

  useEffect(() => {
    if (!didBootMessagesRef.current) {
      didBootMessagesRef.current = true;
      return;
    }
    reloadMessages(selectedAccountId, messageQuery);
  }, [selectedAccountId, messageQuery, reloadMessages]);

  const queryAppLockStatus = useCallback(async (): Promise<{
    locked: boolean;
    hasPin: boolean;
  }> => {
    const maybeGetStatus = (
      api as unknown as {
        getAppLockStatus?: () => Promise<{ locked: boolean; hasPin: boolean }>;
      }
    ).getAppLockStatus;
    if (typeof maybeGetStatus === "function") {
      return maybeGetStatus();
    }
    try {
      return await invoke<{ locked: boolean; hasPin: boolean }>(
        "get_app_lock_status_cmd",
      );
    } catch {
      const traySt = await api.getTrayMenuState();
      return { locked: traySt.appLocked, hasPin: traySt.hasLockPin };
    }
  }, []);

  const restoreEncryptedBackupFromPath = useCallback(
    async (filePath: string) => {
      const pw = await dialog.prompt({
        title: "恢复跨设备全量加密迁移包 (.mdbak)",
        message: `请输入备份包的主密码以解密并导入：\n${filePath}`,
        placeholder: "请输入导出时设置的主密码…",
        confirmLabel: "解密并恢复",
        inputType: "password",
      });
      if (!pw?.value) return;
      try {
        const out = await api.importEncryptedBackup(filePath, pw.value);
        const lockSt = await queryAppLockStatus();
        if (lockSt.locked) {
          setHasLockPin(Boolean(lockSt.hasPin || true));
          setLockPinInput("");
          setLockPinError("");
          setToasts([]);
          setAppLocked(true);
          return;
        }
        const [ent, uiPref, hidden] = await api.getAllSettings();
        const normUi = normalizeUiThemePreferences(uiPref);
        previewUiDraftRef.current = null;
        setLivePreviewUi(null);
        latestSavedUiRef.current = normUi;
        setEnterprise(ent);
        setHasLockPin(Boolean(ent.appLockPinHash?.trim()));
        setUi(normUi);
        applyThemeToDom(normUi.themeId);
        applyFontPreferencesToDom(normUi);
        setCurrentLocale(resolveAppLocale(normUi.language), true);
        persistThemePrefsToLocalStorage(normUi);
        api.syncWindowThemeBg(normUi.themeId).catch(() => {});
        setHiddenColumns(hidden);
        api.getPluginWorkspace().then(setPluginSnapshot).catch(() => {});
        await reloadCoreData();
        await reloadMessages(selectedAccountId, messageQuery);
        showToast(
          `恢复成功：导入 ${out.accountsRestored} 个账号、${out.groupsRestored} 个分组、${out.proxiesRestored} 个代理`,
          { durationMs: 5500 },
        );
      } catch (e) {
        showToast(`恢复失败：${String(e)}`, { durationMs: 5200 });
      }
    },
    [
      dialog,
      messageQuery,
      queryAppLockStatus,
      reloadCoreData,
      reloadMessages,
      selectedAccountId,
      showToast,
    ],
  );

  // Tauri 后端事件订阅（100ms 批量进度合并 + IDLE 秒级接码推送 + 拖放导入，使用稳定 Ref 与 disposed 守卫杜绝切号/搜信时重绑泄漏）
  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    const track = (p: Promise<() => void>) => {
      p.then((u) => {
        if (disposed) {
          u();
        } else {
          unlisteners.push(u);
        }
      }).catch(() => {});
    };

    track(
      listen<FetchProgressBatchEvent>("fetch-progress-batch", (ev) => {
        if (appLockedRef.current) return;
        const { completed, total, summaries, newMessages } = ev.payload;
        setFetchProgress({ completed, total });

        if (summaries.length > 0) {
          const patchMap = new Map(summaries.map((s) => [s.accountId, s]));
          const nowIso = new Date().toISOString();
          setAccounts((prev) =>
            prev.map((a) => {
              const hit =
                a.accountId != null ? patchMap.get(a.accountId) : undefined;
              if (!hit) return a;
              return {
                ...a,
                status: hit.status,
                statusLabel: hit.statusLabel,
                statusDetail: hit.detail,
                lastFetchAt: hit.status === "success" ? nowIso : a.lastFetchAt,
              };
            }),
          );
        }

        // 流式“边收边出信”：每个账号一取到新信立即推入前端列表与概览统计，无需等待整批任务跑完
        if (newMessages && newMessages.length > 0) {
          const curAid = selectedAccountIdRef.current;
          const curAcc =
            curAid != null
              ? accountsRef.current.find((a) => a.accountId === curAid) ?? null
              : null;
          const curHmeEmail =
            curAcc && isReadOnlyVirtualAccount(curAcc)
              ? curAcc.email.trim().toLowerCase()
              : "";
          const curQ = messageQueryRef.current.trim().toLowerCase();
          const filteredIncoming = newMessages.filter((m) => {
            if (curAid != null && m.accountId !== curAid) {
              if (!curHmeEmail) return false;
              const hitCatchAll =
                (m.catchAllRecipient || "").trim().toLowerCase() ===
                curHmeEmail;
              const hitRecip = m.recipients.some(
                (r) => r.trim().toLowerCase() === curHmeEmail,
              );
              if (!hitCatchAll && !hitRecip) return false;
            }
            if (curQ) {
              const hay =
                `${m.subject} ${m.sender} ${m.senderDisplay} ${m.accountEmail} ${m.note ?? ""}`.toLowerCase();
              if (!hay.includes(curQ)) return false;
            }
            return true;
          });

          if (filteredIncoming.length > 0) {
            setMessages((prev) => {
              const seen = new Set<number>();
              const merged: MailMessageSummary[] = [];
              for (const item of [...filteredIncoming, ...prev]) {
                if (!seen.has(item.messageId)) {
                  seen.add(item.messageId);
                  merged.push(item);
                }
              }
              merged.sort((a, b) => {
                const ta = a.receivedAt || a.createdAt || "";
                const tb = b.receivedAt || b.createdAt || "";
                if (ta !== tb) return tb === ta ? 0 : tb > ta ? 1 : -1;
                return b.messageId - a.messageId;
              });
              return merged.slice(0, 3000);
            });
          }

          if (overviewStreamTimerRef.current === null) {
            overviewStreamTimerRef.current = window.setTimeout(() => {
              overviewStreamTimerRef.current = null;
              if (!appLockedRef.current) {
                api.getDashboardOverview().then(setOverview).catch(() => {});
              }
            }, 550);
          }
        }
      }),
    );

    track(
      listen<{ total: number; newMessages: number }>(
        "fetch-finished",
        async (ev) => {
          setFetchRunning(false);
          setFetchStopping(false);
          setFetchProgress(null);
          if (appLockedRef.current) return;
          await reloadCoreData();
          await reloadMessages(
            selectedAccountIdRef.current,
            messageQueryRef.current,
          );
          if (ev.payload.newMessages > 0) {
            showToast(`收取完成：新增 ${ev.payload.newMessages} 封邮件`);
            try {
              sendNotification({
                title: tr("MailDesk 新邮件"),
                body: tr(
                  `本次收件共收到 ${ev.payload.newMessages} 封新邮件`,
                ),
              });
            } catch {
              // ignore
            }
          } else {
            showToast("取件任务已完成");
          }
        },
      ),
    );

    track(
      listen<IdleNewMailEvent>("idle-new-mail", async (ev) => {
        const p = ev.payload;
        if (appLockedRef.current) {
          try {
            sendNotification({
              title: tr("MailDesk 新邮件"),
              body: tr(`新增 ${p.insertedCount} 封邮件`),
            });
          } catch {
            // ignore
          }
          return;
        }
        await reloadCoreData();
        await reloadMessages(
          selectedAccountIdRef.current,
          messageQueryRef.current,
        );
        const toastText = p.code
          ? p.autoCopied
            ? `⚡ 秒级接码 [${p.email}]（验证码已自动复制）`
            : `⚡ 秒级接码 [${p.email}]`
          : `⚡ 实时新邮件 [${p.email}]：${p.subject || "刚刚收到新邮件"}`;
        showToast(toastText, {
          code: p.code ?? undefined,
          durationMs: 6500,
          actionLabel: "查看",
          onAction: () => {
            setActiveTab("workspace");
            setSelectedAccountId(p.accountId);
          },
        });
        try {
          sendNotification({
            title: p.code
              ? tr(`验证码 ${p.code} · MailDesk`)
              : tr(`新邮件 · ${p.email}`),
            body: p.autoCopied
              ? tr(`已自动复制验证码 ${p.code}（${p.subject}）`)
              : p.subject || tr(`新增 ${p.insertedCount} 封邮件`),
          });
        } catch {
          // ignore
        }
      }),
    );

    track(
      listen<string>("log-line", (ev) => {
        const buf = pendingLogsRef.current;
        buf.push(ev.payload);
        if (buf.length > 2000) {
          buf.splice(0, buf.length - 2000);
        }
        if (appLockedRef.current || !logsOpenRef.current) return;
        if (logFlushTimerRef.current === null) {
          logFlushTimerRef.current = window.setTimeout(() => {
            logFlushTimerRef.current = null;
            if (!appLockedRef.current && logsOpenRef.current) {
              setLogs([...pendingLogsRef.current]);
            }
          }, 120);
        }
      }),
    );

    track(
      listen("window-close-requested", () => {
        setCloseModalOpen(true);
      }),
    );

    track(
      listen<{ downloaded: number; total: number; percent: number }>(
        "update-progress",
        (ev) => {
          setUpdateProgress(ev.payload);
        },
      ),
    );

    track(
      listen<MailMessageDetail>("external-eml-opened", (ev) => {
        if (!appLockedRef.current) {
          setStandaloneEmlDetail(ev.payload);
        }
      }),
    );

    track(
      listen<{ code: string; email: string; subject: string }>(
        "hotkey-code-copied",
        (ev) => {
          if (appLockedRef.current) return;
          showToast(
            `已复制最新验证码：${ev.payload.code}（${ev.payload.email}）`,
            { code: ev.payload.code, durationMs: 4200 },
          );
        },
      ),
    );

    track(
      listen<EnterpriseSettings>("enterprise-settings-updated", (ev) => {
        const prevEnt = enterpriseRef.current;
        const nextEnt = ev.payload;
        const extractChanged =
          prevEnt.extractPattern !== nextEnt.extractPattern ||
          prevEnt.extractKeywords.length !== nextEnt.extractKeywords.length ||
          prevEnt.extractKeywords.some(
            (kw, idx) => kw !== nextEnt.extractKeywords[idx],
          );
        setEnterprise(nextEnt);
        setHasLockPin(Boolean(nextEnt.appLockPinHash?.trim()));
        if (extractChanged && !appLockedRef.current) {
          scheduleExternalSync({ core: true, messages: true });
        }
      }),
    );

    track(
      listen<UiPreferences>("ui-preferences-restored", (ev) => {
        previewUiDraftRef.current = null;
        setLivePreviewUi(null);
        const normUi = normalizeUiThemePreferences(ev.payload);
        latestSavedUiRef.current = normUi;
        setPreviewLanguage(null);
        setUi(normUi);
        applyThemeToDom(normUi.themeId);
        applyFontPreferencesToDom(normUi);
        setCurrentLocale(resolveAppLocale(normUi.language), true);
        persistThemePrefsToLocalStorage(normUi);
        api.syncWindowThemeBg(normUi.themeId).catch(() => {});
      }),
    );

    track(
      listen<boolean>("app-lock-state-changed", (ev) => {
        const locked = Boolean(ev.payload);
        if (locked) {
          setHasLockPin(true);
          setLockPinInput("");
          setLockPinError("");
          setIsDraggingFile(false);
          setToasts([]);
        }
        setAppLocked(locked);
      }),
    );

    track(
      listen<number>("fetch-started-from-tray", (ev) => {
        setFetchRunning(true);
        setFetchStopping(false);
        if (typeof ev.payload === "number" && ev.payload > 0) {
          setFetchProgress({ completed: 0, total: ev.payload });
        }
      }),
    );

    track(
      listen("tray-open-settings", () => {
        if (appLockedRef.current) {
          pendingOpenSettingsAfterUnlockRef.current = true;
        } else {
          setSettingsOpen(true);
        }
      }),
    );

    track(
      listen<boolean>("window-visibility-changed", (ev) => {
        document.documentElement.dataset.hibernated = ev.payload ? "0" : "1";
        if (ev.payload && !appLockedRef.current) {
          const freshEpoch = Math.floor(Date.now() / 30000);
          setTotpEpoch30((prev) => (prev === freshEpoch ? prev : freshEpoch));
        }
      }),
    );

    track(
      listen("accounts-tokens-refreshed", () => {
        if (!appLockedRef.current) {
          reloadCoreData().catch(() => {});
        }
      }),
    );

    track(
      listen("local-api-mutated", () => {
        if (appLockedRef.current) return;
        scheduleExternalSync({ core: true, messages: true });
      }),
    );

    track(
      listen<{
        total: number;
        succeeded: number;
        rotatedCount: number;
      }>("auto-token-refresh-notified", (ev) => {
        if (appLockedRef.current) return;
        showToast(
          `🔄 后台自动保活：已自动刷新并更新 ${ev.payload.rotatedCount} 个 Outlook 账号的最新 Token`,
          { durationMs: 5200 },
        );
      }),
    );

    track(
      listen<import("./types").OutlookAssistantSyncEvent>(
        "outlook-assistant-synced",
        (ev) => {
          if (appLockedRef.current) return;
          reloadCoreData().catch(() => {});
          showToast(`🛡️ ${ev.payload.detail}`, { durationMs: 4600 });
        },
      ),
    );

    track(
      listen("plugins-updated", () => {
        if (appLockedRef.current) return;
        api.getPluginWorkspace().then(setPluginSnapshot).catch(() => {});
      }),
    );

    track(
      listen("accounts-updated", () => {
        if (appLockedRef.current) return;
        scheduleExternalSync({ core: true, messages: true });
      }),
    );

    track(
      listen("cf-temp-mail-updated", () => {
        if (appLockedRef.current) return;
        scheduleExternalSync({ core: true, messages: true });
      }),
    );

    track(
      listen("icloud-hme-updated", () => {
        if (appLockedRef.current) return;
        scheduleExternalSync({ core: true, messages: true });
      }),
    );

    track(
      getCurrentWebview().onDragDropEvent(async (event) => {
        if (appLockedRef.current) {
          setIsDraggingFile(false);
          return;
        }
        const kind = event.payload.type;
        if (composeOpenRef.current) {
          setIsDraggingFile(false);
          window.dispatchEvent(
            new CustomEvent("md-compose-file-drop", {
              detail: {
                type: kind,
                paths: "paths" in event.payload ? event.payload.paths : [],
              },
            }),
          );
          return;
        }
        if (kind === "enter" || kind === "over") {
          setIsDraggingFile(true);
          return;
        }
        if (kind === "leave") {
          setIsDraggingFile(false);
          return;
        }
        if (kind === "drop") {
          setIsDraggingFile(false);
          const droppedPaths = (event.payload.paths ?? []).filter(Boolean);
          if (droppedPaths.length === 0) return;

          const pluginFiles: string[] = [];
          const accountFiles: string[] = [];
          const backupFiles: string[] = [];
          const emlFiles: string[] = [];
          let unsupportedCount = 0;

          for (const p of droppedPaths) {
            const low = p.toLowerCase();
            const isManifestJson = /(?:^|[\\/])manifest\.json$/i.test(p);
            const isPluginTabJson =
              activeTabRef.current === "plugins" && low.endsWith(".json");
            if (
              low.endsWith(".zip") ||
              low.endsWith(".js") ||
              low.endsWith(".mjs") ||
              isManifestJson ||
              isPluginTabJson
            ) {
              pluginFiles.push(p);
            } else if (
              low.endsWith(".txt") ||
              low.endsWith(".csv") ||
              low.endsWith(".json")
            ) {
              accountFiles.push(p);
            } else if (low.endsWith(".mdbak")) {
              backupFiles.push(p);
            } else if (low.endsWith(".eml")) {
              emlFiles.push(p);
            } else {
              unsupportedCount += 1;
            }
          }

          if (pluginFiles.length > 0) {
            const importedNames: string[] = [];
            let latestSnap: PluginWorkspaceSnapshot | null = null;
            let firstErr: unknown = null;
            for (const p of pluginFiles) {
              try {
                const [importedName, nextSnap] =
                  await api.importLocalPlugin(p);
                importedNames.push(importedName);
                latestSnap = nextSnap;
              } catch (e) {
                if (!firstErr) firstErr = e;
              }
            }
            if (latestSnap) {
              setPluginSnapshot(latestSnap);
              setActiveTab("plugins");
            }
            if (pluginFiles.length === 1) {
              if (importedNames.length === 1) {
                showToast(`🎉 已成功拖入安装插件「${importedNames[0]}」`);
              } else if (firstErr) {
                showToast(`导入插件失败：${String(firstErr)}`);
              }
            } else if (importedNames.length > 0 && !firstErr) {
              showToast(
                `🎉 已批量安装 ${importedNames.length} 个插件：${importedNames.join("、")}`,
              );
            } else if (importedNames.length > 0 && firstErr) {
              showToast(
                `已安装 ${importedNames.length}/${pluginFiles.length} 个插件（部分失败：${String(firstErr)}）`,
              );
            } else if (firstErr) {
              showToast(`导入插件失败：${String(firstErr)}`);
            }
          }

          if (accountFiles.length > 0) {
            if (accountFiles.length === 1) {
              try {
                const rows = await api.previewImportFile(accountFiles[0]);
                setImportModal((prev) => ({
                  open: true,
                  rows,
                  seq: (prev.seq ?? 0) + 1,
                }));
              } catch (e) {
                showToast(`导入文件解析失败：${String(e)}`);
              }
            } else {
              const mergedRows: ImportPreviewRow[] = [];
              let parsedFiles = 0;
              let firstErr: unknown = null;
              for (const p of accountFiles) {
                try {
                  const fileRows = await api.previewImportFile(p);
                  parsedFiles += 1;
                  for (const r of fileRows) {
                    mergedRows.push({
                      ...r,
                      lineNumber: mergedRows.length + 1,
                    });
                  }
                } catch (e) {
                  if (!firstErr) firstErr = e;
                }
              }
              if (parsedFiles > 0) {
                setImportModal((prev) => ({
                  open: true,
                  rows: mergedRows,
                  seq: (prev.seq ?? 0) + 1,
                }));
                if (firstErr) {
                  showToast(
                    `已合并解析 ${parsedFiles}/${accountFiles.length} 个账号文件（部分文件读取失败：${String(firstErr)}）`,
                  );
                } else {
                  showToast(
                    `📂 已合并解析 ${parsedFiles} 个文件，共 ${mergedRows.length} 行待导入记录`,
                  );
                }
              } else if (firstErr) {
                showToast(`导入文件解析失败：${String(firstErr)}`);
              }
            }
          }

          if (emlFiles.length > 0) {
            try {
              const emlDetail = await api.parseLocalEmlFile(emlFiles[0]);
              setStandaloneEmlDetail(emlDetail);
              if (emlFiles.length >= 2) {
                showToast(
                  `已打开首封 .eml 邮件原件（共拖入 ${emlFiles.length} 封）`,
                );
              }
            } catch (e) {
              showToast(`解析 .eml 邮件失败：${String(e)}`);
            }
          }

          if (backupFiles.length > 0) {
            await restoreEncryptedBackupFromPath(backupFiles[0]);
          }

          if (
            pluginFiles.length === 0 &&
            accountFiles.length === 0 &&
            emlFiles.length === 0 &&
            backupFiles.length === 0 &&
            unsupportedCount > 0
          ) {
            showToast(
              activeTabRef.current === "plugins"
                ? "支持 .zip 压缩包、单文件 .js 或 manifest.json"
                : "支持拖入 .txt / .csv / .json 账号文件、.eml 邮件原件或 .mdbak 加密迁移包",
            );
          }
        }
      }),
    );

    return () => {
      disposed = true;
      if (overviewStreamTimerRef.current !== null) {
        window.clearTimeout(overviewStreamTimerRef.current);
        overviewStreamTimerRef.current = null;
      }
      if (logFlushTimerRef.current !== null) {
        window.clearTimeout(logFlushTimerRef.current);
        logFlushTimerRef.current = null;
      }
      if (externalSyncTimerRef.current !== null) {
        window.clearTimeout(externalSyncTimerRef.current);
        externalSyncTimerRef.current = null;
      }
      for (const u of unlisteners) u();
    };
  }, [
    reloadCoreData,
    reloadMessages,
    restoreEncryptedBackupFromPath,
    scheduleExternalSync,
    setActiveTab,
    showToast,
  ]);

  const handleExportEncryptedBackup = useCallback(async () => {
    const pw = await dialog.prompt({
      title: "导出跨设备全量加密迁移包 (.mdbak)",
      message:
        "将使用 PBKDF2-HMAC-SHA256 (210,000 次迭代) + AES-256-GCM 加密导出全部邮箱、密码、OAuth Token、2FA 密钥、分组标签、代理池与规则设置。请牢记主密码：",
      placeholder: "请设置至少 6 位高强度主密码…",
      confirmLabel: "下一步：选择保存位置",
      inputType: "password",
    });
    if (!pw?.value) return;
    if (pw.value.length < 6) {
      showToast("主密码长度至少需要 6 位字符");
      return;
    }
    const dateTag = new Date().toISOString().slice(0, 10);
    const target = await saveDialog({
      defaultPath: `MailDesk-Backup-${dateTag}.mdbak`,
      filters: [{ name: tr("MailDesk 加密迁移包"), extensions: ["mdbak"] }],
    });
    if (!target) return;
    try {
      const count = await api.exportEncryptedBackup(target, pw.value);
      showToast(`已生成 AES-256-GCM 全量加密迁移包（含 ${count} 个邮箱账号）`, {
        durationMs: 5000,
      });
    } catch (e) {
      showToast(`加密备份导出失败：${String(e)}`);
    }
  }, [dialog, showToast]);

  const handleImportEncryptedBackup = useCallback(async () => {
    const picked = await openDialog({
      multiple: false,
      filters: [{ name: tr("MailDesk 加密迁移包"), extensions: ["mdbak"] }],
    });
    if (!picked || Array.isArray(picked)) return;
    await restoreEncryptedBackupFromPath(picked);
  }, [restoreEncryptedBackupFromPath]);

  const handleOpenLocalEmlDialog = useCallback(async () => {
    const picked = await openDialog({
      multiple: false,
      filters: [{ name: tr("RFC 5322 邮件原件"), extensions: ["eml"] }],
    });
    if (!picked || Array.isArray(picked)) return;
    try {
      const emlDetail = await api.parseLocalEmlFile(picked);
      setStandaloneEmlDetail(emlDetail);
    } catch (e) {
      showToast(`解析 .eml 邮件失败：${String(e)}`);
    }
  }, [showToast]);

  const handleImportFromFile = useCallback(async () => {
    const picked = await openDialog({
      multiple: false,
      filters: [{ name: tr("账号文件"), extensions: ["txt", "csv", "json"] }],
    });
    if (!picked || Array.isArray(picked)) return;
    try {
      const rows = await api.previewImportFile(picked);
      setImportModal({ open: true, rows });
    } catch (e) {
      showToast(`读取文件失败：${String(e)}`);
    }
  }, [showToast]);

  const openCredentialExportModal = useCallback(
    (accountIds: number[] | null, scopeLabel: string) => {
      const { effectiveAccounts: effAccs, accounts: allAccs } =
        workspaceCbCtxRef.current;
      const totalCount =
        accountIds && accountIds.length > 0
          ? accountIds.length
          : effAccs.length;
      if (totalCount === 0) {
        showToast("当前没有可导出的邮箱账号");
        return;
      }
      const scopedIds =
        accountIds && accountIds.length > 0
          ? accountIds
          : effAccs.length < allAccs.length
            ? effAccs
                .map((a) => a.accountId)
                .filter((id): id is number => id != null)
            : null;
      setCredExportModal({ accountIds: scopedIds, scopeLabel, totalCount });
    },
    [showToast],
  );

  const handleExportBundle = useCallback(
    async (
      kind: "accounts_csv" | "accounts_txt" | "messages_csv" | "audit_zip",
      specificAccountIds: number[] | null = null,
    ) => {
      const { accounts: allAccs, selectedAccountId: curAid } =
        workspaceCbCtxRef.current;
      if (kind === "accounts_txt") {
        openCredentialExportModal(
          specificAccountIds,
          specificAccountIds && specificAccountIds.length > 0
            ? `已选 ${specificAccountIds.length} 个账号`
            : `全部 ${allAccs.length} 个账号`,
        );
        return;
      }
      const defaults: Record<typeof kind, { name: string; ext: string }> = {
        accounts_csv: { name: "maildesk-accounts-credentials.csv", ext: "csv" },
        messages_csv: { name: "maildesk-messages.csv", ext: "csv" },
        audit_zip: { name: "maildesk-audit-report.zip", ext: "zip" },
      };
      const cfg = defaults[kind];
      const target = await saveDialog({
        defaultPath: cfg.name,
        filters: [{ name: cfg.ext.toUpperCase(), extensions: [cfg.ext] }],
      });
      if (!target) return;
      try {
        await api.exportDataBundle(
          kind,
          target,
          curAid,
          specificAccountIds,
        );
        showToast(`已导出至 ${target}`);
      } catch (e) {
        showToast(`导出失败：${String(e)}`);
      }
    },
    [openCredentialExportModal, showToast],
  );

  const handleStartFetch = useCallback(
    async (ids: number[] = []) => {
      try {
        await api.startBatchFetch(ids, workspaceCbCtxRef.current.concurrency);
        setFetchRunning(true);
        setFetchStopping(false);
      } catch (e) {
        showToast(String(e));
      }
    },
    [showToast],
  );

  const handleStopFetch = useCallback(async () => {
    setFetchStopping(true);
    await api.stopBatchFetch();
  }, []);

  const handleToggleGlobalProxy = useCallback(async () => {
    const updated = await api.setGlobalProxyFetch(
      !workspaceCbCtxRef.current.enterprise.proxyFetchEnabled,
    );
    setEnterprise(updated);
    showToast(
      updated.proxyFetchEnabled
        ? "已开启全局代理池取件"
        : "已关闭全局代理池取件",
    );
  }, [showToast]);

  const handleLockApp = useCallback(() => {
    if (!hasLockPin) return;
    setLockPinInput("");
    setLockPinError("");
    setIsDraggingFile(false);
    setToasts([]);
    setAppLocked(true);
    api.setAppLocked(true).catch(() => {});
  }, [hasLockPin]);

  const handleUnlockApp = useCallback(async () => {
    if (!lockPinInput.trim() || unlockingPin) return;
    setUnlockingPin(true);
    setLockPinError("");
    try {
      const ok = await api.verifyAppLockPin(lockPinInput.trim());
      if (ok) {
        const [recentLogs, allSettings] = await Promise.all([
          api.getRecentLogs().catch(() => [] as string[]),
          api.getAllSettings().catch(() => null),
          api.getPluginWorkspace().then(setPluginSnapshot).catch(() => {}),
          reloadCoreData().catch(() => {}),
          reloadMessages(
            selectedAccountIdRef.current,
            messageQueryRef.current,
          ).catch(() => {}),
        ]);
        if (allSettings) {
          const [ent, uiPref, hidden] = allSettings;
          const normUi = normalizeUiThemePreferences(uiPref);
          latestSavedUiRef.current = normUi;
          setEnterprise(ent);
          setHasLockPin(Boolean(ent.appLockPinHash?.trim()));
          setUi(normUi);
          applyThemeToDom(normUi.themeId);
          applyFontPreferencesToDom(normUi);
          setCurrentLocale(resolveAppLocale(normUi.language), true);
          persistThemePrefsToLocalStorage(normUi);
          api.syncWindowThemeBg(normUi.themeId).catch(() => {});
          setHiddenColumns(hidden);
        }
        pendingLogsRef.current = recentLogs.slice(-2000);
        setLogs(pendingLogsRef.current);
        api
          .takePendingLaunchEml()
          .then((eml) => {
            if (eml) setStandaloneEmlDetail(eml);
          })
          .catch(() => {});
        setAppLocked(false);
        setLockPinInput("");
        setLockPinError("");
        lastUserActivityRef.current = Date.now();
        if (pendingOpenSettingsAfterUnlockRef.current) {
          pendingOpenSettingsAfterUnlockRef.current = false;
          setSettingsOpen(true);
        }
      } else {
        setLockPinError("PIN 码不正确，请重试");
        setLockPinInput("");
      }
    } catch (e) {
      setLockPinError(String(e));
    } finally {
      setUnlockingPin(false);
    }
  }, [lockPinInput, reloadCoreData, reloadMessages, unlockingPin]);

  // 闲置无操作自动上锁监听（锁屏期间后台收件、IDLE 推送与 Token 自动刷新保持全速运行）
  useEffect(() => {
    const autoMins = enterprise.appLockAutoMinutes ?? 0;
    if (!hasLockPin || autoMins <= 0 || appLocked) return;
    lastUserActivityRef.current = Date.now();
    const bump = () => {
      lastUserActivityRef.current = Date.now();
    };
    window.addEventListener("mousemove", bump, { passive: true });
    window.addEventListener("mousedown", bump, { passive: true });
    window.addEventListener("keydown", bump, { passive: true });
    window.addEventListener("wheel", bump, { passive: true });
    window.addEventListener("maildesk-iframe-pointerdown", bump);
    const limitMs = autoMins * 60_000;
    const timer = window.setInterval(() => {
      if (Date.now() - lastUserActivityRef.current >= limitMs) {
        handleLockApp();
      }
    }, 10_000);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener("mousemove", bump);
      window.removeEventListener("mousedown", bump);
      window.removeEventListener("keydown", bump);
      window.removeEventListener("wheel", bump);
      window.removeEventListener("maildesk-iframe-pointerdown", bump);
    };
  }, [appLocked, enterprise.appLockAutoMinutes, handleLockApp, hasLockPin]);

  // 实时 2FA TOTP 30 秒纪元刷新（零全树秒级重绘：仅在跨越 30 秒边界时更新一次 totpEpoch30，锁屏或托盘休眠时彻底跳过轮询）
  const totpAccountIds = useMemo(
    () =>
      accounts
        .filter((a) => a.hasTotp && a.accountId != null)
        .map((a) => a.accountId!),
    [accounts],
  );
  const totpAccountKey = totpAccountIds.join(",");

  useEffect(() => {
    if (!totpAccountKey) {
      setTotpPreviews({});
      return;
    }
    if (appLocked) return;
    const checkEpochBoundary = () => {
      if (
        document.hidden ||
        document.documentElement.getAttribute("data-hibernated") === "1"
      ) {
        return;
      }
      const nextEpoch = Math.floor(Date.now() / 30000);
      setTotpEpoch30((prev) => (prev === nextEpoch ? prev : nextEpoch));
    };
    checkEpochBoundary();
    const timer = window.setInterval(checkEpochBoundary, 1000);
    const onVis = () => checkEpochBoundary();
    document.addEventListener("visibilitychange", onVis);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVis);
    };
  }, [appLocked, totpAccountKey]);

  useEffect(() => {
    if (!totpAccountKey || appLocked) return;
    if (
      typeof document !== "undefined" &&
      document.documentElement.getAttribute("data-hibernated") === "1"
    ) {
      return;
    }
    const ids = totpAccountKey.split(",").map(Number).filter(Boolean);
    api
      .getAccountsTotpPreviews(ids)
      .then(setTotpPreviews)
      .catch(() => {});
  }, [appLocked, totpAccountKey, totpEpoch30]);

  const installedICloudHmePlugin = useMemo(
    () =>
      (pluginSnapshot?.installed ?? []).find(
        (p) => p.enabled && p.manifest.id === "official.icloud-hme-suite",
      ) ?? null,
    [pluginSnapshot],
  );

  const installedCfTempMailPlugin = useMemo(
    () =>
      (pluginSnapshot?.installed ?? []).find(
        (p) => p.enabled && p.manifest.id === "official.cloudflare-temp-mail",
      ) ?? null,
    [pluginSnapshot],
  );

  const effectiveAccounts = useMemo(() => {
    if (!pluginSnapshot) return accounts;
    return accounts.filter((a) => {
      if (!installedICloudHmePlugin && isICloudHmeAccount(a)) return false;
      if (!installedCfTempMailPlugin && isCfTempMailAccount(a)) return false;
      return true;
    });
  }, [
    accounts,
    installedCfTempMailPlugin,
    installedICloudHmePlugin,
    pluginSnapshot,
  ]);

  const realSendableAccounts = useMemo(
    () => effectiveAccounts.filter((a) => !isReadOnlyVirtualAccount(a)),
    [effectiveAccounts],
  );

  const effectiveGroups = useMemo(() => {
    if (!pluginSnapshot) return groups;
    return groups.filter((g) => {
      if (!installedICloudHmePlugin && g.name === "iCloud 隐藏别名") {
        return false;
      }
      if (
        !installedCfTempMailPlugin &&
        (g.name === "Cloudflare 临时邮" ||
          g.name === "CF 临时邮" ||
          g.name === "CF 临时邮箱" ||
          g.name === "Cloudflare 临时邮箱")
      ) {
        return false;
      }
      return true;
    });
  }, [
    groups,
    installedCfTempMailPlugin,
    installedICloudHmePlugin,
    pluginSnapshot,
  ]);

  const hiddenICloudHmeIds = useMemo(() => {
    if (!pluginSnapshot) {
      return new Set<number>();
    }
    const ids = new Set<number>();
    for (const a of accounts) {
      if (a.accountId == null) continue;
      if (!installedICloudHmePlugin && isICloudHmeAccount(a)) {
        ids.add(a.accountId);
      }
      if (!installedCfTempMailPlugin && isCfTempMailAccount(a)) {
        ids.add(a.accountId);
      }
    }
    return ids;
  }, [
    accounts,
    installedCfTempMailPlugin,
    installedICloudHmePlugin,
    pluginSnapshot,
  ]);

  const effectiveMessages = useMemo(() => {
    if (hiddenICloudHmeIds.size === 0) return messages;
    return messages.filter(
      (m) => m.accountId == null || !hiddenICloudHmeIds.has(m.accountId),
    );
  }, [hiddenICloudHmeIds, messages]);

  // 每次渲染同步最新状态快照，供全部稳定化常驻面板回调零闭包过期地读取最新值
  workspaceCbCtxRef.current = {
    dialog,
    ui,
    enterprise,
    accounts,
    effectiveAccounts,
    realSendableAccounts,
    messages,
    effectiveMessages,
    hiddenColumns,
    selectedAccountId,
    selectedMessageId,
    selectedMessageDetail,
    messageQuery,
    concurrency,
    quickFetchingIds,
    refreshingTokens,
    runningReaderPluginId,
    installedICloudHmePlugin,
    installedCfTempMailPlugin,
  };

  const effectiveOverview = useMemo(() => {
    if (!overview || hiddenICloudHmeIds.size === 0) return overview;
    const hiddenAccs = accounts.filter(
      (a) => a.accountId != null && hiddenICloudHmeIds.has(a.accountId),
    );
    const filteredRecent = overview.recentMessages.filter(
      (m) => m.accountId == null || !hiddenICloudHmeIds.has(m.accountId),
    );
    // 后端 dashboard_overview 与 list_accounts 现已在停用插件时统一排除 icloud_hme 虚拟账号；
    // 仅当 accounts 数组中仍残留未刷新掉的隐藏账号且 overview.totalAccounts >= accounts.length 时才执行过渡期扣减，杜绝双重扣减归零
    if (hiddenAccs.length === 0 || overview.totalAccounts < accounts.length) {
      return filteredRecent.length === overview.recentMessages.length
        ? overview
        : { ...overview, recentMessages: filteredRecent };
    }
    const nextStatusCounts: Record<string, number> = {
      ...overview.statusCounts,
    };
    let hiddenHealthy = 0;
    let hiddenAbnormal = 0;
    for (const a of hiddenAccs) {
      if (nextStatusCounts[a.status] != null) {
        nextStatusCounts[a.status] = Math.max(
          0,
          nextStatusCounts[a.status] - 1,
        );
      }
      if (a.status === "success") hiddenHealthy += 1;
      else if (a.status !== "disconnected" && a.status !== "connecting") {
        hiddenAbnormal += 1;
      }
    }
    return {
      ...overview,
      totalAccounts: Math.max(0, overview.totalAccounts - hiddenAccs.length),
      healthyAccounts: Math.max(0, overview.healthyAccounts - hiddenHealthy),
      abnormalAccounts: Math.max(0, overview.abnormalAccounts - hiddenAbnormal),
      statusCounts: nextStatusCounts,
      recentMessages: filteredRecent,
    };
  }, [accounts, hiddenICloudHmeIds, overview]);

  useEffect(() => {
    if (
      selectedAccountId != null &&
      hiddenICloudHmeIds.has(selectedAccountId)
    ) {
      msgReqSeqRef.current += 1;
      setSelectedAccountId(null);
      setSelectedMessageId(null);
      setSelectedMessageDetail(null);
      setHydratingRemoteImages(false);
    }
  }, [hiddenICloudHmeIds, selectedAccountId]);

  const hasActiveNonPaletteModal = Boolean(
    addAccountModal.open ||
      batchEditAccountIds ||
      importModal.open ||
      composeState ||
      filterAccountId !== undefined ||
      viewerState ||
      auditAccount ||
      outlookAssistantState ||
      attachmentPreviewState ||
      credExportModal ||
      aliveCheckOpen ||
      settingsOpen ||
      userGuideOpen ||
      (updateModalOpen && updateInfo) ||
      changelogModalOpen ||
      standaloneEmlDetail ||
      icloudHmeModalState ||
      cfTempMailModalState ||
      readerPluginResult ||
      closeModalOpen,
  );
  const hasActivePrimaryModal = Boolean(
    commandPaletteOpen || hasActiveNonPaletteModal,
  );

  // 全局键盘快捷键（含 Ctrl+K 命令面板、Ctrl+, 系统设置、Ctrl+L 立即锁屏、Ctrl+Shift+L 运行日志）
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!e.ctrlKey && !e.metaKey) return;
      if (e.altKey) return;
      if (appLocked) return;
      const modalStackCount = getActiveModalStackCount();
      const hasAnyModalOpen =
        hasActiveNonPaletteModal ||
        modalStackCount > (commandPaletteOpen ? 1 : 0);
      const k = e.key.toLowerCase();
      if (k === "k") {
        // 仅在无任何子弹窗打开，或命令面板自身正处于最顶层用于关闭自己时放行 Ctrl+K
        if (hasAnyModalOpen || (!commandPaletteOpen && modalStackCount > 0)) {
          return;
        }
        e.preventDefault();
        setCommandPaletteOpen((v) => !v);
      } else if (e.key === "," && !e.shiftKey) {
        // 存在任何子组件弹窗或更高层确认框遮挡时拦截，防止在确认框/密码框底下叠出设置页
        if (hasAnyModalOpen && !(settingsOpen && modalStackCount <= 1)) return;
        e.preventDefault();
        setCommandPaletteOpen(false);
        setSettingsOpen(true);
      } else if (k === "n") {
        if (hasAnyModalOpen || (!commandPaletteOpen && modalStackCount > 0)) {
          return;
        }
        e.preventDefault();
        setCommandPaletteOpen(false);
        setAddAccountModal({ open: true, editing: null });
      } else if (k === "i" && e.shiftKey) {
        if (hasAnyModalOpen || (!commandPaletteOpen && modalStackCount > 0)) {
          return;
        }
        e.preventDefault();
        setCommandPaletteOpen(false);
        setImportModal({ open: true, rows: null });
      } else if (k === "i") {
        if (hasAnyModalOpen || (!commandPaletteOpen && modalStackCount > 0)) {
          return;
        }
        e.preventDefault();
        setCommandPaletteOpen(false);
        handleImportFromFile();
      } else if (k === "m") {
        if (hasAnyModalOpen || (!commandPaletteOpen && modalStackCount > 0)) {
          return;
        }
        e.preventDefault();
        if (realSendableAccounts.length > 0) {
          setCommandPaletteOpen(false);
          const target =
            realSendableAccounts.find(
              (a) => a.accountId === selectedAccountId,
            ) ?? realSendableAccounts[0];
          setComposeState({ senders: [target], seed: null });
        } else if (effectiveAccounts.length > 0) {
          showToast("当前仅包含只收隐私别名，请先添加支持发信的常规邮箱账号");
        } else {
          showToast("请先添加至少一个邮箱账号后再写信");
        }
      } else if (k === "r" && !e.shiftKey) {
        e.preventDefault();
        if (hasAnyModalOpen || (!commandPaletteOpen && modalStackCount > 0)) {
          return;
        }
        if (!fetchRunning) handleStartFetch([]);
      } else if (k === "l" && e.shiftKey) {
        e.preventDefault();
        setLogsOpen((v) => !v);
      } else if (k === "l") {
        e.preventDefault();
        if (hasLockPin) {
          handleLockApp();
        } else {
          setLogsOpen((v) => !v);
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [
    appLocked,
    commandPaletteOpen,
    effectiveAccounts.length,
    fetchRunning,
    handleImportFromFile,
    handleLockApp,
    handleStartFetch,
    hasActiveNonPaletteModal,
    hasLockPin,
    realSendableAccounts,
    selectedAccountId,
    settingsOpen,
    showToast,
  ]);

  // 主界面直接 Ctrl+V 智能剪贴板秒识别导入（当焦点不在任何输入框且无其他弹窗遮挡时，自动识别四件套 / 账号密码串并一步弹出导入预览）
  useEffect(() => {
    const onGlobalPaste = async (e: ClipboardEvent) => {
      const activeEl = document.activeElement as HTMLElement | null;
      const targetEl = e.target as HTMLElement | null;
      const isEditable = (el: HTMLElement | null) =>
        Boolean(
          el &&
            (el instanceof HTMLInputElement ||
              el instanceof HTMLTextAreaElement ||
              el.isContentEditable ||
              el.closest("[contenteditable='true']")),
        );
      if (isEditable(activeEl) || isEditable(targetEl)) return;
      if (
        appLocked ||
        hasActivePrimaryModal ||
        getActiveModalStackCount() > 0 ||
        Boolean(document.querySelector(".md-modal-backdrop"))
      ) {
        return;
      }

      const text = e.clipboardData?.getData("text/plain")?.trim() ?? "";
      if (!text || text.length < 8 || !text.includes("@")) return;
      // 仅对包含常见凭据分隔特征（----、冒号、制表符、逗号或多行账号文本）的内容触发智能解析
      if (!text.includes("----") && !/[:,\t;| ]/.test(text) && !text.includes("\n")) {
        return;
      }
      try {
        const rows = await api.previewImportText(text);
        const validCount = rows.filter((r) => r.account !== null).length;
        if (validCount > 0) {
          e.preventDefault();
          setImportModal({ open: true, rows });
          showToast(
            `📋 已自动识别剪贴板中的 ${validCount} 个邮箱账号，确认即可一键导入`,
            { durationMs: 4500 },
          );
        }
      } catch {
        // 非账号格式剪贴板静默忽略
      }
    };
    window.addEventListener("paste", onGlobalPaste);
    return () => window.removeEventListener("paste", onGlobalPaste);
  }, [appLocked, hasActivePrimaryModal, showToast]);

  const handleSelectMessage = useCallback(
    async (messageId: number, forceRemote = false) => {
      const seq = ++msgReqSeqRef.current;
      setSelectedMessageId(messageId);
      setMessages((prev) =>
        prev.map((m) =>
          m.messageId === messageId && !m.isRead ? { ...m, isRead: true } : m,
        ),
      );

      const curSelectedDetail = workspaceCbCtxRef.current.selectedMessageDetail;
      let baseDetail: MailMessageDetail | null = null;
      try {
        if (!forceRemote || curSelectedDetail?.summary.messageId !== messageId) {
          // 第一阶段：走只读 WAL 连接 < 1ms 瞬时渲染本地正文与已命中内存缓存的图片，绝不等待外网 HTTP 或写锁
          const localDetail = await api.getMessageDetail(messageId, false);
          if (seq !== msgReqSeqRef.current) return;
          setSelectedMessageDetail(localDetail);
          baseDetail = localDetail;
          api.getDashboardOverview().then(setOverview).catch(() => {});
        } else {
          baseDetail = curSelectedDetail;
        }

        // 第二阶段：后台异步并行拉取未缓存远程图片，下载完成后无感热替换，不阻塞任何点击交互
        const shouldHydrate =
          (forceRemote || workspaceCbCtxRef.current.enterprise.autoLoadImages) &&
          Boolean(baseDetail && baseDetail.remoteImageUrls.length > 0);
        if (shouldHydrate) {
          setHydratingRemoteImages(true);
          const hydrated = await api
            .hydrateMessageRemoteImages(messageId, forceRemote)
            .catch(() => null);
          if (seq === msgReqSeqRef.current) {
            if (hydrated) {
              setSelectedMessageDetail(hydrated);
            }
            setHydratingRemoteImages(false);
          }
        } else {
          setHydratingRemoteImages(false);
        }
      } catch (e) {
        if (seq === msgReqSeqRef.current) {
          setHydratingRemoteImages(false);
          showToast(`读取邮件失败：${String(e)}`);
        }
      }
    },
    [showToast],
  );

  const handleToggleMessageRead = useCallback(
    async (messageId: number, isRead: boolean) => {
      try {
        await api.setMessageRead(messageId, isRead);
        setMessages((prev) =>
          prev.map((m) => (m.messageId === messageId ? { ...m, isRead } : m)),
        );
        setSelectedMessageDetail((prev) =>
          prev && prev.summary.messageId === messageId
            ? { ...prev, summary: { ...prev.summary, isRead } }
            : prev,
        );
        api.getDashboardOverview().then(setOverview).catch(() => {});
      } catch (e) {
        showToast(String(e));
      }
    },
    [showToast],
  );

  const handleMarkAllRead = useCallback(
    async (accountId: number | null) => {
      try {
        const updated = await api.markAllMessagesRead(accountId);
        setMessages((prev) =>
          prev.map((m) =>
            accountId == null || m.accountId === accountId
              ? { ...m, isRead: true }
              : m,
          ),
        );
        setSelectedMessageDetail((prev) =>
          prev &&
          (accountId == null || prev.summary.accountId === accountId)
            ? { ...prev, summary: { ...prev.summary, isRead: true } }
            : prev,
        );
        api.getDashboardOverview().then(setOverview).catch(() => {});
        showToast(`已将 ${updated} 封未读邮件标记为已读`);
      } catch (e) {
        showToast(String(e));
      }
    },
    [showToast],
  );

  const handleToggleMessageStar = useCallback(
    async (messageId: number, isStarred: boolean) => {
      try {
        await api.setMessageStarred(messageId, isStarred);
        setMessages((prev) =>
          prev.map((m) =>
            m.messageId === messageId ? { ...m, isStarred } : m,
          ),
        );
        setSelectedMessageDetail((prev) =>
          prev && prev.summary.messageId === messageId
            ? { ...prev, summary: { ...prev.summary, isStarred } }
            : prev,
        );
        api.getDashboardOverview().then(setOverview).catch(() => {});
      } catch (e) {
        showToast(String(e));
      }
    },
    [showToast],
  );

  const handleBatchSetMessagesRead = useCallback(
    async (messageIds: number[], isRead: boolean) => {
      if (messageIds.length === 0) return;
      try {
        const updated = await api.setMessagesReadBatch(messageIds, isRead);
        const idSet = new Set(messageIds);
        setMessages((prev) =>
          prev.map((m) => (idSet.has(m.messageId) ? { ...m, isRead } : m)),
        );
        setSelectedMessageDetail((prev) =>
          prev && idSet.has(prev.summary.messageId)
            ? { ...prev, summary: { ...prev.summary, isRead } }
            : prev,
        );
        api.getDashboardOverview().then(setOverview).catch(() => {});
        showToast(
          `已将 ${updated} 封邮件标为${isRead ? "已读" : "未读"}`,
        );
      } catch (e) {
        showToast(String(e));
      }
    },
    [showToast],
  );

  const handleBatchSetMessagesStar = useCallback(
    async (messageIds: number[], isStarred: boolean) => {
      if (messageIds.length === 0) return;
      try {
        const updated = await api.setMessagesStarredBatch(
          messageIds,
          isStarred,
        );
        const idSet = new Set(messageIds);
        setMessages((prev) =>
          prev.map((m) => (idSet.has(m.messageId) ? { ...m, isStarred } : m)),
        );
        setSelectedMessageDetail((prev) =>
          prev && idSet.has(prev.summary.messageId)
            ? { ...prev, summary: { ...prev.summary, isStarred } }
            : prev,
        );
        api.getDashboardOverview().then(setOverview).catch(() => {});
        showToast(
          isStarred
            ? `已为 ${updated} 封邮件标上星标`
            : `已取消 ${updated} 封邮件的星标`,
        );
      } catch (e) {
        showToast(String(e));
      }
    },
    [showToast],
  );

  const handleUpdateMessageNote = useCallback(
    async (messageId: number, noteText: string) => {
      try {
        const saved = await api.updateMessageNote(messageId, noteText);
        setMessages((prev) =>
          prev.map((m) =>
            m.messageId === messageId ? { ...m, note: saved } : m,
          ),
        );
        setSelectedMessageDetail((prev) =>
          prev && prev.summary.messageId === messageId
            ? { ...prev, summary: { ...prev.summary, note: saved } }
            : prev,
        );
        showToast(saved ? "邮件备注已保存" : "邮件备注已清除");
      } catch (e) {
        showToast(`保存邮件备注失败：${String(e)}`);
      }
    },
    [showToast],
  );

  const handleExportMessagesHtml = useCallback(
    async (messageIds: number[]) => {
      if (messageIds.length === 0) return;
      const picked = await openDialog({
        directory: true,
        multiple: false,
        title: tr("选择邮件 HTML 网页归档导出目录"),
      });
      if (!picked || Array.isArray(picked)) return;
      try {
        const out = await api.exportMessagesHtmlArchive(messageIds, picked);
        showToast(
          `已导出 ${out.exportedFiles} 封独立可打印 HTML 邮件至 ${out.targetDir}`,
        );
      } catch (e) {
        showToast(`导出 HTML 失败：${String(e)}`);
      }
    },
    [showToast],
  );

  const handleClearAllMessagesGlobal = useCallback(async () => {
    const deleted = await api.clearAllMessagesGlobal();
    msgReqSeqRef.current += 1;
    setMessages([]);
    setSelectedMessageId(null);
    setSelectedMessageDetail(null);
    setHydratingRemoteImages(false);
    await reloadCoreData();
    return deleted;
  }, [reloadCoreData]);

  const handleDeleteMessages = useCallback(
    async (
      messageIds: number[],
      deleteRemote: boolean = false,
      skipTombstone: boolean = false,
    ) => {
      if (messageIds.length === 0) return;
      try {
        const out = await api.deleteMessagesWithOptions(
          messageIds,
          deleteRemote,
          skipTombstone,
        );
        if (out.localDeleted === 0) return;
        const {
          messages: curMessages,
          selectedMessageDetail: curDetail,
          selectedMessageId: curMid,
        } = workspaceCbCtxRef.current;
        const delSet = new Set(messageIds);
        const activeTargetId = curDetail?.summary.messageId ?? curMid;
        const deletingActive =
          activeTargetId != null && delSet.has(activeTargetId);
        let nextSelectId: number | null = null;
        if (deletingActive) {
          const curIdx = curMessages.findIndex(
            (m) => m.messageId === activeTargetId,
          );
          const survivingBefore =
            curIdx > 0
              ? curMessages
                  .slice(0, curIdx)
                  .filter((m) => !delSet.has(m.messageId)).length
              : 0;
          const remaining = curMessages.filter((m) => !delSet.has(m.messageId));
          if (remaining.length > 0 && curIdx >= 0) {
            nextSelectId =
              remaining[Math.min(survivingBefore, remaining.length - 1)]
                ?.messageId ?? null;
          }
        }
        setMessages((prev) => prev.filter((m) => !delSet.has(m.messageId)));
        if (deletingActive) {
          if (nextSelectId != null) {
            handleSelectMessage(nextSelectId);
          } else {
            msgReqSeqRef.current += 1;
            setSelectedMessageId(null);
            setSelectedMessageDetail(null);
            setHydratingRemoteImages(false);
          }
        }
        api.getDashboardOverview().then(setOverview).catch(() => {});
        if (deleteRemote && out.remoteRequested > 0) {
          if (out.remoteErrors.length === 0) {
            showToast(
              `已删除 ${out.localDeleted} 封邮件（远端服务器同步删除 ${out.remoteDeleted} 封）`,
            );
          } else {
            showToast(
              `本地已删除 ${out.localDeleted} 封（远端成功 ${out.remoteDeleted}/${out.remoteRequested}：${out.remoteErrors[0]}）`,
              { durationMs: 5600 },
            );
          }
        } else if (skipTombstone) {
          showToast(
            `已从本地移除 ${out.localDeleted} 封邮件并重置游标（下次取件可重新接收）`,
          );
        } else {
          showToast(`已删除 ${out.localDeleted} 封邮件`);
        }
      } catch (e) {
        showToast(`删除邮件失败：${String(e)}`);
      }
    },
    [handleSelectMessage, showToast],
  );

  const handleClearJunkMessages = useCallback(
    async (accountId: number | null) => {
      try {
        const n = await api.clearJunkMessages(accountId);
        const {
          selectedAccountId: curAid,
          messageQuery: curQ,
          selectedMessageDetail: curDetail,
        } = workspaceCbCtxRef.current;
        await reloadMessages(curAid, curQ);
        api.getDashboardOverview().then(setOverview).catch(() => {});
        if (
          curDetail &&
          (accountId == null || curDetail.summary.accountId === accountId)
        ) {
          msgReqSeqRef.current += 1;
          setSelectedMessageId(null);
          setSelectedMessageDetail(null);
          setHydratingRemoteImages(false);
        }
        showToast(`已清空 ${n} 封本地垃圾箱邮件`);
      } catch (e) {
        showToast(`清空垃圾箱失败：${String(e)}`);
      }
    },
    [reloadMessages, showToast],
  );

  const handleClearAccountMessages = useCallback(
    async (accountId: number) => {
      try {
        const n = await api.clearAccountMessages(accountId);
        const {
          selectedAccountId: curAid,
          messageQuery: curQ,
          selectedMessageDetail: curDetail,
        } = workspaceCbCtxRef.current;
        if (curDetail?.summary.accountId === accountId) {
          msgReqSeqRef.current += 1;
          setSelectedMessageId(null);
          setSelectedMessageDetail(null);
          setHydratingRemoteImages(false);
        }
        await reloadMessages(curAid, curQ);
        api.getDashboardOverview().then(setOverview).catch(() => {});
        showToast(`已清空该邮箱的 ${n} 封本地邮件缓存（账号与凭据已保留）`);
      } catch (e) {
        showToast(`清空缓存失败：${String(e)}`);
      }
    },
    [reloadMessages, showToast],
  );

  // 一键回复 / 转发邮件构造器（自动跳过只收隐私别名，优先选择归属实体收件箱发信）
  const handleReplyMessage = useCallback(
    (detail: MailMessageDetail) => {
      const { realSendableAccounts: sendable, selectedAccountId: curAid } =
        workspaceCbCtxRef.current;
      const senderAcc =
        sendable.find((a) => a.accountId === detail.summary.accountId) ??
        sendable.find((a) => a.accountId === curAid) ??
        sendable[0];
      if (!senderAcc) {
        showToast("当前仅包含只收隐私别名，请先添加支持发信的常规邮箱账号");
        return;
      }
      const origSub = detail.summary.subject || "";
      const sub = /^re:/i.test(origSub) ? origSub : `Re: ${origSub}`;
      const quoted = `\n\n--- 原始邮件 ---\n发件人: ${detail.summary.senderDisplay}\n时间: ${
        detail.summary.receivedAt || detail.summary.createdAt
      }\n主题: ${origSub}\n\n${detail.textBody}`;
      setComposeState({
        senders: [senderAcc],
        seed: {
          to: detail.summary.sender,
          subject: sub,
          textBody: quoted,
          modeLabel: "回复邮件",
        },
      });
    },
    [showToast],
  );

  const handleForwardMessage = useCallback(
    (detail: MailMessageDetail) => {
      const { realSendableAccounts: sendable, selectedAccountId: curAid } =
        workspaceCbCtxRef.current;
      const senderAcc =
        sendable.find((a) => a.accountId === detail.summary.accountId) ??
        sendable.find((a) => a.accountId === curAid) ??
        sendable[0];
      if (!senderAcc) {
        showToast("当前仅包含只收隐私别名，请先添加支持发信的常规邮箱账号");
        return;
      }
      const origSub = detail.summary.subject || "";
      const sub = /^(fwd|fw):/i.test(origSub) ? origSub : `Fwd: ${origSub}`;
      const quoted = `\n\n---------- 转发的邮件 ----------\n发件人: ${detail.summary.senderDisplay}\n时间: ${
        detail.summary.receivedAt || detail.summary.createdAt
      }\n主题: ${origSub}\n收件人: ${detail.summary.recipients.join(", ")}\n\n${
        detail.textBody
      }`;
      setComposeState({
        senders: [senderAcc],
        seed: {
          to: "",
          subject: sub,
          textBody: quoted,
          modeLabel: "转发邮件",
        },
      });
    },
    [showToast],
  );

  const handleSaveAttachment = useCallback(
    async (att: MailAttachment) => {
      if (!att.attachmentId) return;
      const target = await saveDialog({ defaultPath: att.filename });
      if (!target) return;
      try {
        await api.saveAttachmentToDisk(att.attachmentId, target);
        showToast(`附件已保存：${target}`);
      } catch (e) {
        showToast(`保存附件失败：${String(e)}`);
      }
    },
    [showToast],
  );

  const handlePreviewOrSaveAttachment = useCallback(
    async (att: MailAttachment) => {
      if (!att.attachmentId) {
        await handleSaveAttachment(att);
        return;
      }
      try {
        const payload = await api.previewAttachment(att.attachmentId);
        if (payload.kind === "image" || payload.kind === "text") {
          setAttachmentPreviewState({ att, payload });
        } else {
          await handleSaveAttachment(att);
        }
      } catch {
        await handleSaveAttachment(att);
      }
    },
    [handleSaveAttachment],
  );

  const handleExportEml = useCallback(
    async (messageId: number) => {
      const target = await saveDialog({
        defaultPath: `message-${messageId}.eml`,
        filters: [{ name: "EML", extensions: ["eml"] }],
      });
      if (!target) return;
      try {
        await api.exportMessageEml(messageId, target);
        showToast(`EML 已导出：${target}`);
      } catch (e) {
        showToast(`导出 EML 失败：${String(e)}`);
      }
    },
    [showToast],
  );

  const handleTranslateDetail = useCallback(
    async (detail: MailMessageDetail): Promise<TranslatedMailResult | null> => {
      const { dialog: dlg, enterprise: curEnt } = workspaceCbCtxRef.current;
      if (curEnt.translationConfirm) {
        const ok = await dlg.confirm({
          title: "发送外部翻译请求",
          message: `确认将当前邮件文本节点发送至翻译服务（目标语言：${curEnt.translationLanguage}，将无损保留原邮件排版样式）吗？`,
          confirmLabel: "开始翻译",
        });
        if (!ok) return null;
      }
      try {
        return await translateMailDetailPreservingStyle(
          detail,
          curEnt.translationLanguage,
        );
      } catch (e) {
        showToast(`翻译失败：${String(e)}`);
        return null;
      }
    },
    [showToast],
  );

  const handleExternalLink = useCallback(
    async (url: string) => {
      const ok = await workspaceCbCtxRef.current.dialog.confirm({
        title: "打开外部链接",
        message: `将在系统默认浏览器中打开以下外部网址：\n${url}`,
        confirmLabel: "在浏览器打开",
      });
      if (ok) {
        try {
          await api.openExternalUrl(url);
        } catch (e) {
          showToast(String(e));
        }
      }
    },
    [showToast],
  );

  const handleDashboardQuickAction = useCallback(
    (actionId: string) => {
      if (actionId.startsWith("status:")) {
        const targetStatus = actionId.slice("status:".length).trim();
        if (targetStatus) {
          setExternalStatusFilter(targetStatus);
          setActiveTab("workspace");
        }
      } else if (actionId === "accounts") setActiveTab("workspace");
      else if (actionId === "unread_messages") {
        setSelectedAccountId(null);
        setExternalMailFilter("unread");
        setActiveTab("workspace");
      } else if (actionId === "junk_messages") {
        setSelectedAccountId(null);
        setExternalMailFilter("junk");
        setActiveTab("workspace");
      } else if (actionId === "starred_messages") {
        setSelectedAccountId(null);
        setExternalMailFilter("starred");
        setActiveTab("workspace");
      } else if (actionId === "sent_messages") {
        setSelectedAccountId(null);
        setExternalMailFilter("sent");
        setActiveTab("workspace");
      } else if (actionId === "abnormal_accounts") {
        setExternalStatusFilter("abnormal");
        setActiveTab("workspace");
      } else if (actionId === "alive_check") {
        setAliveCheckSeedIds(new Set());
        setAliveCheckOpen(true);
      } else if (actionId === "fetch") handleStartFetch([]);
      else if (actionId === "add_account")
        setAddAccountModal({ open: true, editing: null });
      else if (actionId === "import_paste")
        setImportModal((prev) => ({
          open: true,
          rows: null,
          seq: (prev.seq ?? 0) + 1,
        }));
      else if (actionId === "content_filter") setFilterAccountId(null);
    },
    [handleStartFetch, setActiveTab],
  );

  const handleRetryAbnormalAccounts = useCallback(() => {
    const abIds = workspaceCbCtxRef.current.effectiveAccounts
      .filter(
        (a) =>
          a.accountId != null &&
          a.status !== "success" &&
          a.status !== "disconnected" &&
          a.status !== "connecting",
      )
      .map((a) => a.accountId!);
    if (abIds.length > 0) {
      handleStartFetch(abIds);
    }
  }, [handleStartFetch]);

  const handleOpenRecentMessage = useCallback(
    (msg: MailMessageSummary) => {
      const effAccs = workspaceCbCtxRef.current.effectiveAccounts;
      const acc =
        effAccs.find((a) => a.accountId === msg.accountId) ??
        effAccs.find(
          (a) =>
            (msg.catchAllRecipient &&
              a.email.toLowerCase() ===
                msg.catchAllRecipient.toLowerCase()) ||
            (msg.accountEmail &&
              a.email.toLowerCase() === msg.accountEmail.toLowerCase()),
        );
      if (acc) {
        setViewerState({
          account: acc,
          messageId: msg.messageId,
        });
      } else {
        setActiveTab("workspace");
        setSelectedAccountId(null);
        setMessageQuery("");
        setExternalMailFilter("all");
        handleSelectMessage(msg.messageId);
      }
    },
    [handleSelectMessage, setActiveTab],
  );

  const handleManualCheckUpdate = async () => {
    try {
      const res = await api.checkAppUpdate(true);
      const alreadyStaged =
        updateInfo?.latestVersion === res.latestVersion &&
        updateState === "ready";
      setUpdateInfo(res);
      if (res.hasUpdate) {
        if (!alreadyStaged && updateState !== "downloading") {
          setUpdateState("available");
        }
        setUpdateModalOpen(true);
      } else {
        showToast(`当前已是最新版本 (v${res.currentVersion})`);
      }
    } catch (e) {
      showToast(`检查更新失败：${String(e)}`);
    }
  };

  const handleApplyStagedUpdate = useCallback(async () => {
    try {
      const autoReplacing = await api.applyStagedUpdateAndRestart();
      if (autoReplacing) {
        showToast("更新包校验通过，正在免卸载自动静默替换并重启…");
      } else {
        showToast("已打开更新安装包，请完成覆盖安装后重启软件", {
          durationMs: 6000,
        });
        setUpdateModalOpen(false);
      }
    } catch (e) {
      const errMsg = String(e);
      setUpdateState("error");
      setUpdateError(errMsg);
      showToast(`应用更新失败：${errMsg}`);
    }
  }, [showToast]);

  const handleStartUpdateDownload = useCallback(async () => {
    if (!updateInfo) return;
    setUpdateState("downloading");
    setUpdateError("");
    try {
      await api.downloadAppUpdate(
        updateInfo.assetName,
        updateInfo.assetUrl,
        updateInfo.assetSize,
        updateInfo.expectedSha256,
      );
      setUpdateState("ready");
    } catch (e) {
      setUpdateState("error");
      setUpdateError(String(e));
      return;
    }
    await handleApplyStagedUpdate();
  }, [handleApplyStagedUpdate, updateInfo]);

  const activeAccount = useMemo(
    () =>
      effectiveAccounts.find((a) => a.accountId === selectedAccountId) ?? null,
    [effectiveAccounts, selectedAccountId],
  );

  const idleActiveCount = useMemo(
    () =>
      effectiveAccounts.filter(
        (a) => a.realtimeIdle && !isReadOnlyVirtualAccount(a),
      ).length,
    [effectiveAccounts],
  );

  // 全局空白区域顺滑拖动窗口：识别任意非交互背景空白（顶栏全宽空白、左侧导航空白、底栏、概览页背景与卡片空白、工作区空白表格/空阅读器等），
  // 采用 3px 物理屏幕位移阈值触发 Win32 主线程零阻塞拖动，既彻底消除误触吞单击/双击，又实现 120Hz/240Hz 丝滑跟手移动。
  const handleGlobalBlankDragMouseDown = useCallback(
    (e: React.MouseEvent<HTMLDivElement>) => {
      if (e.button !== 0 || e.defaultPrevented) return;
      const target = e.target as Element | null;
      if (!target) return;

      if (
        target.closest(
          "button, a, input, textarea, select, option, label, summary, details, iframe, audio, video, canvas, [contenteditable='true'], [role='button'], [role='menuitem'], [role='option'], [role='switch'], [role='slider'], [role='checkbox'], [role='tab'], [data-no-drag], .md-resizer-x, .md-resizer-y, .md-modal-surface, .select-text, pre, code",
        )
      ) {
        return;
      }

      // 最大化全屏态仅允许在顶栏 <header>、左侧主导航栏 <aside> 或底部状态栏 <footer> 的空白处拖动，
      // 严禁在中间主内容画布 <main>（Bento 卡片、SVG 图表空白处、空列表区）按住滑动 3px 误触“撕下”全屏窗口
      if (
        windowMaximized &&
        (target.closest("main") || !target.closest("header, aside, footer"))
      ) {
        return;
      }

      let node: Element | null = target;
      while (node && node !== document.documentElement) {
        if (node instanceof HTMLElement) {
          if (node.scrollHeight > node.clientHeight && node.clientWidth > 0) {
            const rect = node.getBoundingClientRect();
            if (e.clientX >= rect.left + node.clientLeft + node.clientWidth) {
              return;
            }
          }
          if (node.scrollWidth > node.clientWidth && node.clientHeight > 0) {
            const rect = node.getBoundingClientRect();
            if (e.clientY >= rect.top + node.clientTop + node.clientHeight) {
              return;
            }
          }
        }
        const cursor = window.getComputedStyle(node).cursor;
        if (
          cursor === "pointer" ||
          cursor === "text" ||
          cursor === "vertical-text" ||
          cursor === "grab" ||
          cursor === "grabbing" ||
          cursor === "move" ||
          cursor.endsWith("-resize")
        ) {
          return;
        }
        node = node.parentElement;
      }

      const startX = e.screenX;
      const startY = e.screenY;

      const preventSelect = (ev: Event) => {
        ev.preventDefault();
      };

      const cleanup = () => {
        window.removeEventListener("mousemove", onMove, true);
        window.removeEventListener("mouseup", cleanup, true);
        window.removeEventListener("blur", cleanup);
        document.removeEventListener("selectstart", preventSelect, true);
      };

      const onMove = (ev: MouseEvent) => {
        if ((ev.buttons & 1) !== 1) {
          cleanup();
          return;
        }
        const dx = ev.screenX - startX;
        const dy = ev.screenY - startY;
        if (dx * dx + dy * dy >= 9) {
          cleanup();
          window.getSelection()?.removeAllRanges();
          api.startWindowDrag().catch(() => {});
        }
      };

      document.addEventListener("selectstart", preventSelect, true);
      window.addEventListener("mousemove", onMove, true);
      window.addEventListener("mouseup", cleanup, true);
      window.addEventListener("blur", cleanup, { once: true });
    },
    [windowMaximized],
  );

  const TAB_STAGE_ENTER = {
    type: "spring" as const,
    stiffness: 330,
    damping: 30,
    mass: 0.86,
    opacity: { duration: 0.23, delay: 0.025, ease: [0.22, 1, 0.36, 1] as const },
  };
  const TAB_STAGE_EXIT = {
    duration: 0.195,
    ease: [0.32, 0, 0.67, 0] as const,
  };

  const enabledPluginsCount = useMemo(
    () =>
      (pluginSnapshot?.installed ?? []).filter((p) => p.enabled).length,
    [pluginSnapshot],
  );

  // 当「iCloud 隐藏邮件别名套件」或「Cloudflare 域名临时邮箱」插件处于启用态时，后台空闲预热快照内存缓存；停用时立即自动收起弹窗
  useEffect(() => {
    if (pluginSnapshot && !installedICloudHmePlugin && icloudHmeModalState) {
      setIcloudHmeModalState(null);
    }
    if (installedICloudHmePlugin && !appLocked) {
      loadICloudHmeModule()
        .then((mod) => mod.prewarmICloudHmeSnapshot())
        .catch(() => {});
    }
  }, [
    appLocked,
    pluginSnapshot,
    installedICloudHmePlugin,
    icloudHmeModalState,
  ]);

  useEffect(() => {
    if (pluginSnapshot && !installedCfTempMailPlugin && cfTempMailModalState) {
      setCfTempMailModalState(null);
    }
    if (installedCfTempMailPlugin && !appLocked) {
      loadCfTempMailModule()
        .then((mod) => mod.prewarmCfTempMailSnapshot())
        .catch(() => {});
    }
  }, [
    appLocked,
    pluginSnapshot,
    installedCfTempMailPlugin,
    cfTempMailModalState,
  ]);

  // 开场动画结束且全部分包就绪后，按浏览器空闲时间片分 10 步离屏静默预渲染全部二级弹窗（预热 V8 JIT 字节码、React Fiber 与多语言翻译缓存），完成后自动卸载零内存驻留
  useEffect(() => {
    if (
      modalWarmupDoneRef.current ||
      !modalsChunkReady ||
      bootSplashPhase !== "done" ||
      appLocked ||
      hasActivePrimaryModal
    ) {
      return;
    }

    const ric = (
      window as Window & {
        requestIdleCallback?: (
          cb: () => void,
          opts?: { timeout: number },
        ) => number;
        cancelIdleCallback?: (id: number) => void;
      }
    ).requestIdleCallback;
    const cic = (
      window as Window & {
        cancelIdleCallback?: (id: number) => void;
      }
    ).cancelIdleCallback;

    let timerId: number | null = null;
    let idleId: number | null = null;

    const scheduleNext = () => {
      timerId = window.setTimeout(() => {
        const advance = () => {
          if (modalWarmupStep >= 10) {
            modalWarmupDoneRef.current = true;
            setModalWarmupStep(0);
          } else {
            setModalWarmupStep(modalWarmupStep + 1);
          }
        };
        if (typeof ric === "function") {
          idleId = ric(advance, { timeout: 280 });
        } else {
          advance();
        }
      }, 75);
    };

    scheduleNext();

    return () => {
      if (timerId !== null) window.clearTimeout(timerId);
      if (idleId !== null && typeof cic === "function") cic(idleId);
    };
  }, [
    appLocked,
    bootSplashPhase,
    hasActivePrimaryModal,
    modalWarmupStep,
    modalsChunkReady,
  ]);

  useEffect(() => {
    if (
      bootstrapped &&
      selectedAccountId != null &&
      !effectiveAccounts.some((a) => a.accountId === selectedAccountId)
    ) {
      msgReqSeqRef.current += 1;
      setSelectedAccountId(null);
      setSelectedMessageId(null);
      setSelectedMessageDetail(null);
      setHydratingRemoteImages(false);
    }
  }, [bootstrapped, effectiveAccounts, selectedAccountId]);

  const openICloudHmeWorkspace = useCallback(
    (plugin?: InstalledPluginView | null) => {
      const target =
        plugin ?? workspaceCbCtxRef.current.installedICloudHmePlugin;
      const host =
        typeof target?.settings?.defaultHost === "string"
          ? target.settings.defaultHost
          : "icloud.com";
      const batchCnt =
        typeof target?.settings?.defaultBatchCount === "number"
          ? target.settings.defaultBatchCount
          : Number(target?.settings?.defaultBatchCount) || 3;
      setIcloudHmeModalState({
        defaultHost: host,
        defaultBatchCount: batchCnt,
      });
    },
    [],
  );

  const openCfTempMailWorkspace = useCallback(
    (plugin?: InstalledPluginView | null) => {
      const target =
        plugin ?? workspaceCbCtxRef.current.installedCfTempMailPlugin;
      const batchCnt =
        typeof target?.settings?.defaultBatchCount === "number"
          ? target.settings.defaultBatchCount
          : Number(target?.settings?.defaultBatchCount) || 5;
      setCfTempMailModalState({
        defaultBatchCount: batchCnt,
      });
    },
    [],
  );

  const handleOpenICloudHmeFromWorkspace = useCallback(() => {
    openICloudHmeWorkspace(workspaceCbCtxRef.current.installedICloudHmePlugin);
  }, [openICloudHmeWorkspace]);

  const handleOpenCfTempMailFromWorkspace = useCallback(() => {
    openCfTempMailWorkspace(
      workspaceCbCtxRef.current.installedCfTempMailPlugin,
    );
  }, [openCfTempMailWorkspace]);

  const hasInstalledICloudHme = Boolean(installedICloudHmePlugin);
  const workspaceOpenICloudHme = useMemo(
    () =>
      hasInstalledICloudHme ? handleOpenICloudHmeFromWorkspace : undefined,
    [handleOpenICloudHmeFromWorkspace, hasInstalledICloudHme],
  );

  const hasInstalledCfTempMail = Boolean(installedCfTempMailPlugin);
  const workspaceOpenCfTempMail = useMemo(
    () =>
      hasInstalledCfTempMail ? handleOpenCfTempMailFromWorkspace : undefined,
    [handleOpenCfTempMailFromWorkspace, hasInstalledCfTempMail],
  );

  const enabledReaderPlugins = useMemo(
    () =>
      (pluginSnapshot?.installed ?? []).filter(
        (p) => p.enabled && p.manifest.category === "reader_action",
      ),
    [pluginSnapshot],
  );

  const handleRunReaderPlugin = useCallback(
    async (plugin: InstalledPluginView, detail: MailMessageDetail) => {
      const {
        runningReaderPluginId: curRunningId,
        effectiveAccounts: curEffAccs,
        messages: curMsgs,
      } = workspaceCbCtxRef.current;
      if (curRunningId) return;
      const ac = new AbortController();
      pluginAbortControllerRef.current = ac;
      setRunningReaderPluginId(plugin.manifest.id);
      try {
        const outcome = await executePluginInWorkerSandbox({
          plugin,
          message: detail,
          accounts: curEffAccs,
          messages: curMsgs,
          signal: ac.signal,
        });
        if (ac.signal.aborted || appLockedRef.current) return;
        api
          .getPluginWorkspace()
          .then(setPluginSnapshot)
          .catch(() => {});
        setReaderPluginResult({
          pluginName: plugin.manifest.name,
          pluginIcon: plugin.manifest.icon,
          accentColor: plugin.manifest.accentColor,
          outcome,
        });
      } catch (e) {
        if (ac.signal.aborted || appLockedRef.current) return;
        const cleanMsg = String(e).replace(/^Error:\s*/i, "");
        showToast(`阅读器插件运行失败：${cleanMsg}`);
      } finally {
        if (pluginAbortControllerRef.current === ac) {
          pluginAbortControllerRef.current = null;
        }
        setRunningReaderPluginId(null);
      }
    },
    [showToast],
  );

  // ==================== 固化 WorkspaceTab / PluginsTab 常驻面板全部回调 ====================

  const handleClearExternalFilter = useCallback(() => {
    setExternalStatusFilter("");
    setExternalMailFilter("");
  }, []);

  const handleExportWorkspaceAccounts = useCallback(
    (kind: "accounts_txt" | "accounts_csv", ids: number[] | null) => {
      void handleExportBundle(kind, ids);
    },
    [handleExportBundle],
  );

  const handleToggleHiddenColumn = useCallback(async (col: string) => {
    const curCols = workspaceCbCtxRef.current.hiddenColumns;
    const next = curCols.includes(col)
      ? curCols.filter((c) => c !== col)
      : [...curCols, col];
    setHiddenColumns(next);
    await api.saveHiddenColumns(next);
  }, []);

  const handleCreateGroup = useCallback(
    async (name: string, parentId: number | null) => {
      try {
        await api.createGroup(name, parentId);
        reloadCoreData();
      } catch (e) {
        showToast(String(e));
      }
    },
    [reloadCoreData, showToast],
  );

  const handleRenameGroup = useCallback(
    async (gid: number, name: string) => {
      try {
        await api.renameGroup(gid, name);
        reloadCoreData();
      } catch (e) {
        showToast(String(e));
      }
    },
    [reloadCoreData, showToast],
  );

  const handleDeleteGroup = useCallback(
    async (gid: number) => {
      try {
        await api.deleteGroup(gid);
        reloadCoreData();
      } catch (e) {
        showToast(String(e));
      }
    },
    [reloadCoreData, showToast],
  );

  const handleCreateTag = useCallback(
    async (name: string, color: string) => {
      try {
        await api.createTag(name, color);
        reloadCoreData();
      } catch (e) {
        showToast(String(e));
      }
    },
    [reloadCoreData, showToast],
  );

  const handleDeleteTag = useCallback(
    async (tid: number) => {
      await api.deleteTag(tid);
      reloadCoreData();
    },
    [reloadCoreData],
  );

  const handleAssignTag = useCallback(
    async (aids: number[], tid: number, assign: boolean) => {
      await api.assignTagToAccounts(aids, tid, assign);
      reloadCoreData();
    },
    [reloadCoreData],
  );

  const handleMoveGroup = useCallback(
    async (aids: number[], gid: number | null) => {
      await api.moveAccountsToGroup(aids, gid);
      reloadCoreData();
      showToast("账号分组已更新");
    },
    [reloadCoreData, showToast],
  );

  const handleBindProxy = useCallback(
    async (aids: number[], pid: number | null) => {
      await api.bindAccountsProxy(aids, pid);
      reloadCoreData();
      showToast(pid ? "已绑定固定代理" : "已解除代理绑定");
    },
    [reloadCoreData, showToast],
  );

  const handleDeleteAccounts = useCallback(
    async (aids: number[]) => {
      try {
        await api.deleteAccounts(aids);
        const curAid = workspaceCbCtxRef.current.selectedAccountId;
        const deletingCurrent = Boolean(curAid && aids.includes(curAid));
        const nextAid = deletingCurrent ? null : curAid;
        if (deletingCurrent) {
          msgReqSeqRef.current += 1;
          setSelectedAccountId(null);
          setSelectedMessageId(null);
          setSelectedMessageDetail(null);
          setHydratingRemoteImages(false);
        }
        await reloadCoreData();
        await reloadMessages(nextAid, workspaceCbCtxRef.current.messageQuery);
        showToast("所选账号已删除");
      } catch (e) {
        showToast(String(e));
      }
    },
    [reloadCoreData, reloadMessages, showToast],
  );

  const handleFetchWorkspaceAccounts = useCallback(
    (aids: number[]) => {
      void handleStartFetch(aids);
    },
    [handleStartFetch],
  );

  const handleQuickFetchAccount = useCallback(
    async (aid: number) => {
      if (workspaceCbCtxRef.current.quickFetchingIds.has(aid)) return;
      setQuickFetchingIds((prev) => {
        const next = new Set(prev);
        next.add(aid);
        return next;
      });
      try {
        const out = await api.fetchSingleAccountQuick(aid);
        await reloadCoreData();
        await reloadMessages(
          selectedAccountIdRef.current,
          messageQueryRef.current,
        );
        if (out.summary.status === "success") {
          if (out.summary.insertedCount > 0) {
            const firstNew = out.newMessages[0];
            const firstCode = firstNew?.matchedValues?.[0];
            showToast(
              firstCode
                ? `⚡ ${out.summary.email} 新收 ${out.summary.insertedCount} 封邮件 · 验证码 ${firstCode}`
                : `⚡ ${out.summary.email} 新收 ${out.summary.insertedCount} 封邮件`,
            );
            if (
              firstNew &&
              (selectedAccountIdRef.current === aid ||
                selectedAccountIdRef.current === null)
            ) {
              handleSelectMessage(firstNew.messageId);
            }
          } else {
            showToast(`✅ ${out.summary.email} 已是最新（暂无新邮件）`);
          }
        } else {
          showToast(`刷新失败 (${out.summary.email})：${out.summary.detail}`);
        }
      } catch (e) {
        showToast(String(e));
      } finally {
        setQuickFetchingIds((prev) => {
          const next = new Set(prev);
          next.delete(aid);
          return next;
        });
      }
    },
    [handleSelectMessage, reloadCoreData, reloadMessages, showToast],
  );

  const handleOpenAliveCheck = useCallback((cids?: number[]) => {
    setAliveCheckSeedIds(new Set(cids ?? []));
    setAliveCheckOpen(true);
  }, []);

  const handleColumnWidthsChange = useCallback(
    (widths: Record<string, number>) => {
      setUi((prev) => ({ ...prev, accountColumnWidths: widths }));
      api.saveAccountColumnWidths(widths).catch(() => {});
    },
    [],
  );

  const handleConsumeExternalCheckedIds = useCallback(() => {
    setExternalCheckedAccountIds(null);
  }, []);

  const handleEditAccount = useCallback((acc: EmailAccount) => {
    setAddAccountModal({ open: true, editing: acc });
  }, []);

  const handleBatchEditAccounts = useCallback((aids: number[]) => {
    if (aids.length > 0) setBatchEditAccountIds(aids);
  }, []);

  const handleComposeForAccounts = useCallback(
    (aids: number[]) => {
      const chosen = workspaceCbCtxRef.current.realSendableAccounts.filter(
        (a) => a.accountId && aids.includes(a.accountId),
      );
      if (chosen.length > 0) {
        setComposeState({ senders: chosen, seed: null });
      } else {
        showToast(
          "只收虚拟邮箱 / 隐私别名不支持直接发信，请选择常规邮箱账号",
        );
      }
    },
    [showToast],
  );

  const handleCopyTotp = useCallback(
    async (aid: number) => {
      try {
        await api.copyAccountTotp(aid);
        showToast("2FA 动态码已复制，30 秒后自动清除");
      } catch (e) {
        showToast(String(e));
      }
    },
    [showToast],
  );

  const handleRefreshOauthTokens = useCallback(
    async (aids: number[], outlookOnly?: boolean) => {
      if (workspaceCbCtxRef.current.refreshingTokens) return;
      setRefreshingTokens(true);
      try {
        const out = await api.refreshOauthTokensBatch(
          aids,
          outlookOnly ?? false,
        );
        await reloadCoreData();
        if (out.total === 1 && out.items[0]) {
          const it = out.items[0];
          if (it.ok) {
            showToast(
              it.rotated
                ? `✨ ${it.email} 已自动刷新并更新最新 Refresh Token`
                : `✅ ${it.email} OAuth Token 刷新校验有效`,
            );
          } else {
            showToast(`刷新 Token 失败 (${it.email})：${it.error}`);
          }
        } else {
          showToast(
            out.failed > 0
              ? `Token 刷新完成：成功 ${out.succeeded}/${out.total}（更新新 RT ${out.rotatedCount} 个，失败 ${out.failed} 个）`
              : `Token 刷新完成：成功 ${out.succeeded}/${out.total}（更新新 RT ${out.rotatedCount} 个）`,
            { durationMs: 5200 },
          );
        }
      } catch (e) {
        showToast(`刷新 Token 失败：${String(e)}`);
      } finally {
        setRefreshingTokens(false);
      }
    },
    [reloadCoreData, showToast],
  );

  const handleCopyFreshAccessToken = useCallback(
    async (aid: number) => {
      try {
        showToast("正在刷新并获取最新 Access Token…");
        const out = await api.copyFreshOauthAccessToken(aid);
        await reloadCoreData();
        const validMins = Math.round(out.expiresIn / 60);
        showToast(
          out.rotated
            ? `✅ 已复制 ${out.email} 的最新 Access Token（有效期 ${validMins} 分钟，已同步保存新 Refresh Token）`
            : `✅ 已复制 ${out.email} 的最新 Access Token（有效期 ${validMins} 分钟）`,
          { durationMs: 5000 },
        );
      } catch (e) {
        showToast(`获取 Access Token 失败：${String(e)}`);
      }
    },
    [reloadCoreData, showToast],
  );

  const handleDiscoverServer = useCallback(
    async (aid: number) => {
      showToast("正在探测自定义域名 IMAP 服务器…");
      try {
        const msg = await api.discoverAccountServer(aid);
        await reloadCoreData();
        showToast(msg);
      } catch (e) {
        showToast(String(e));
      }
    },
    [reloadCoreData, showToast],
  );

  const handleSmtpProbe = useCallback(
    async (aid: number) => {
      const ok = await workspaceCbCtxRef.current.dialog.confirm({
        title: "SMTP 发件权限自检",
        message:
          "将向该邮箱自身地址发送一封带随机 UUID 的 SMTP 权限自检邮件，是否继续？",
        confirmLabel: "开始自检",
      });
      if (!ok) return;
      try {
        const out = await api.probeAccountSmtp(aid, true);
        showToast(`SMTP 自检：${out.detail}`);
      } catch (e) {
        showToast(String(e));
      }
    },
    [showToast],
  );

  const handleSecurityAudit = useCallback((acc: EmailAccount) => {
    setAuditAccount(acc);
  }, []);

  const handleOpenOutlookAssistant = useCallback(
    (targets: EmailAccount[], initialTab?: OutlookAssistantTab) => {
      setOutlookAssistantState({ targets, initialTab });
    },
    [],
  );

  const handleOpenWebmail = useCallback(
    async (aid: number) => {
      try {
        await api.openAccountWebmail(aid);
      } catch (e) {
        showToast(String(e));
      }
    },
    [showToast],
  );

  const handleOpenStandaloneViewer = useCallback(
    (acc: EmailAccount, mid?: number) => {
      setViewerState({ account: acc, messageId: mid });
    },
    [],
  );

  const handleOpenContentFilter = useCallback((aid: number | null) => {
    setFilterAccountId(aid);
  }, []);

  const handleSelectWorkspaceAccount = useCallback((aid: number | null) => {
    msgReqSeqRef.current += 1;
    setReaderHighlightQuery("");
    setSelectedAccountId(aid);
    setSelectedMessageId(null);
    setSelectedMessageDetail(null);
    setHydratingRemoteImages(false);
  }, []);

  const handleSelectWorkspaceMessage = useCallback(
    (mid: number, forceImg?: boolean) => {
      if (mid !== workspaceCbCtxRef.current.selectedMessageId) {
        setReaderHighlightQuery("");
      }
      void handleSelectMessage(mid, forceImg);
    },
    [handleSelectMessage],
  );

  const handleToggleRealtimeIdle = useCallback(
    async (aid: number, enabled: boolean) => {
      try {
        await api.toggleAccountRealtimeIdle(aid, enabled);
        await reloadCoreData();
        showToast(
          enabled
            ? "⚡ 已开启秒级接码监听 (IMAP IDLE)"
            : "已关闭秒级接码监听",
        );
      } catch (e) {
        showToast(String(e));
      }
    },
    [reloadCoreData, showToast],
  );

  const handleBatchToggleRealtimeIdle = useCallback(
    async (aids: number[], enabled: boolean) => {
      try {
        const n = await api.batchToggleRealtimeIdle(aids, enabled);
        await reloadCoreData();
        showToast(
          enabled
            ? `⚡ 已为 ${n} 个 IMAP 账号开启实时接码监听`
            : `已关闭 ${n} 个账号的实时接码监听`,
        );
      } catch (e) {
        showToast(String(e));
      }
    },
    [reloadCoreData, showToast],
  );

  const handleUpdateAccountNote = useCallback(
    async (aid: number, noteText: string) => {
      try {
        const saved = await api.updateAccountNote(aid, noteText);
        setAccounts((prev) =>
          prev.map((a) => (a.accountId === aid ? { ...a, note: saved } : a)),
        );
        showToast(saved ? "备注已更新" : "备注已清空");
      } catch (e) {
        showToast(`保存备注失败：${String(e)}`);
      }
    },
    [showToast],
  );

  const handleReloadWorkspaceAfterRescan = useCallback(async () => {
    await reloadCoreData();
    const {
      selectedAccountId: curAid,
      messageQuery: curQ,
      selectedMessageId: curMid,
    } = workspaceCbCtxRef.current;
    await reloadMessages(curAid, curQ);
    if (curMid != null) {
      const refreshedDetail = await api
        .getMessageDetail(curMid, false)
        .catch(() => null);
      if (
        refreshedDetail &&
        workspaceCbCtxRef.current.selectedMessageId === curMid
      ) {
        setSelectedMessageDetail(refreshedDetail);
      }
    }
  }, [reloadCoreData, reloadMessages]);

  return (
    <I18nProvider locale={effectiveLocale}>
    <div
      onMouseDown={handleGlobalBlankDragMouseDown}
      className={`md-ambient-bg relative flex h-screen w-screen flex-col overflow-hidden text-slate-900 dark:text-slate-100 ${
        windowMaximized
          ? "border-0"
          : "border border-slate-300/60 dark:border-white/[0.08]"
      }`}
    >
      {/* 无边框窗口八向宽热区缩放手柄 */}
      <FramelessResizeGrips maximized={windowMaximized} />

      {/* 顶栏 + 主画布一体化舞台壳层（锁屏时标记 inert 防 Tab 键焦点落入底层，保持零变换静止以消除二级弹窗唤起时的全屏重栅格化掉帧） */}
      <div
        inert={appLocked && hasLockPin ? true : undefined}
        className="md-stage-shell flex flex-1 flex-col min-h-0 overflow-hidden"
      >
        {/* 一体化沉浸式无边框顶栏（开场动画退场时分层丝滑落位） */}
        <div
          className={`shrink-0 z-30 ${
            bootSplashPhase === "prewarm" || bootSplashPhase === "playing"
              ? "md-boot-shell-waiting"
              : bootSplashPhase === "exiting"
                ? "md-boot-topbar-enter"
                : ""
          }`}
        >
          <CustomTitlebar
            accountsCount={effectiveAccounts.length}
            idleActiveCount={idleActiveCount}
            concurrency={concurrency}
            onConcurrencyChange={setConcurrency}
            fetchRunning={fetchRunning}
            fetchStopping={fetchStopping}
            fetchProgress={fetchProgress}
            themeId={ui.themeId}
            themeMode={
              ui.themeMode ?? (currentTheme.isDark ? "dark" : "light")
            }
            preferredLightTheme={
              ui.preferredLightTheme ??
              (currentTheme.isDark
                ? PAIRED_THEME_MAP[currentTheme.id]
                : currentTheme.id)
            }
            preferredDarkTheme={
              ui.preferredDarkTheme ??
              (currentTheme.isDark
                ? currentTheme.id
                : PAIRED_THEME_MAP[currentTheme.id])
            }
            onSelectTheme={handleSelectThemeWithRipple}
            onSelectThemeMode={handleSelectThemeModeWithRipple}
            onFlipDayNight={handleFlipDayNightWithRipple}
            onOpenCommandPalette={() => setCommandPaletteOpen(true)}
            onAddAccount={() => setAddAccountModal({ open: true, editing: null })}
            onImportFile={handleImportFromFile}
            onImportPaste={() => setImportModal({ open: true, rows: null })}
            onCompose={() => {
              if (realSendableAccounts.length > 0) {
                const defaultSender =
                  activeAccount && !isReadOnlyVirtualAccount(activeAccount)
                    ? activeAccount
                    : realSendableAccounts[0];
                setComposeState({
                  senders: [defaultSender],
                  seed: null,
                });
              } else if (effectiveAccounts.length > 0) {
                showToast(
                  "当前仅包含只收虚拟邮箱或隐私别名，请先添加支持发信的常规邮箱账号",
                );
              } else {
                showToast("请先添加至少一个邮箱账号后再写信");
              }
            }}
            onStartFetch={() => handleStartFetch([])}
            onStopFetch={handleStopFetch}
            updateInfo={updateInfo}
            updateState={updateState}
            updatePercent={updateProgress?.percent}
            onOpenUpdate={() => setUpdateModalOpen(true)}
            onCheckUpdate={() => setChangelogModalOpen(true)}
            hasLockPin={hasLockPin}
            onLockApp={handleLockApp}
            onMaximizedChange={setWindowMaximized}
          />
        </div>

        {/* 左侧精简导航栏 + 右侧主画布 */}
        <div
          className={`flex flex-1 min-h-0 overflow-hidden ${
            bootSplashPhase === "prewarm" || bootSplashPhase === "playing"
              ? "md-boot-shell-waiting"
              : bootSplashPhase === "exiting"
                ? "md-boot-body-enter"
                : ""
          }`}
        >
        <SlimNavRail
          activeTab={activeTab}
          onSelectTab={setActiveTab}
          accountsCount={effectiveAccounts.length}
          abnormalCount={effectiveOverview?.abnormalAccounts ?? 0}
          enabledPluginsCount={enabledPluginsCount}
          logsOpen={logsOpen}
          hasLockPin={hasLockPin}
          onToggleLogs={() => setLogsOpen((v) => !v)}
          onOpenFilter={() => setFilterAccountId(selectedAccountId)}
          onExportBundle={handleExportBundle}
          onExportEncryptedBackup={handleExportEncryptedBackup}
          onImportEncryptedBackup={handleImportEncryptedBackup}
          onOpenUserGuide={() => setUserGuideOpen(true)}
          onOpenSettings={() => setSettingsOpen(true)}
        />

        <div className="flex flex-1 flex-col min-w-0 min-h-0 overflow-hidden">
          <main className="relative grid flex-1 min-h-0 overflow-hidden">
            {/* 顶层全景总览舱（三层双向空间视差：向下切换时向上微退，切回时从上方丝滑舒展） */}
            <motion.div
              initial={false}
              animate={
                activeTab === "dashboard"
                  ? { opacity: 1, y: 0, scale: 1 }
                  : { opacity: 0, y: -32, scale: 0.965 }
              }
              transition={
                activeTab === "dashboard" ? TAB_STAGE_ENTER : TAB_STAGE_EXIT
              }
              aria-hidden={activeTab !== "dashboard"}
              style={{
                visibility:
                  activeTab === "dashboard" || animatingTabs.has("dashboard")
                    ? "visible"
                    : "hidden",
                zIndex: activeTab === "dashboard" ? 10 : 0,
                transformOrigin: "center top",
                willChange: animatingTabs.has("dashboard")
                  ? "transform, opacity"
                  : "auto",
              }}
              className={`col-start-1 row-start-1 h-full w-full overflow-hidden ${
                activeTab === "dashboard"
                  ? "pointer-events-auto"
                  : "pointer-events-none"
              }`}
            >
              <DashboardTab
                isActive={activeTab === "dashboard"}
                overview={effectiveOverview}
                accounts={effectiveAccounts}
                settings={enterprise}
                onRefresh={reloadCoreData}
                onToggleGlobalProxy={handleToggleGlobalProxy}
                onQuickAction={handleDashboardQuickAction}
                onRetryAbnormal={handleRetryAbnormalAccounts}
                onOpenRecentMessage={handleOpenRecentMessage}
                onExternalLink={handleExternalLink}
                onToast={showToast}
              />
            </motion.div>

            {/* 中层沉浸邮箱工作区（双向感知：前往概览时向下微退 +32px，前往插件时向上微退 -32px） */}
            {(workspaceMounted || activeTab === "workspace") && (
              <motion.div
                initial={
                  workspacePrewarmed
                    ? false
                    : { opacity: 0, y: 32, scale: 0.968 }
                }
                animate={
                  activeTab === "workspace"
                    ? { opacity: 1, y: 0, scale: 1 }
                    : {
                        opacity: 0,
                        y:
                          TAB_ORDER.workspace < TAB_ORDER[activeTab]
                            ? -32
                            : 32,
                        scale: 0.968,
                      }
                }
                transition={
                  activeTab === "workspace" ? TAB_STAGE_ENTER : TAB_STAGE_EXIT
                }
                aria-hidden={activeTab !== "workspace"}
                style={{
                  visibility:
                    activeTab === "workspace" || animatingTabs.has("workspace")
                      ? "visible"
                      : "hidden",
                  zIndex: activeTab === "workspace" ? 10 : 0,
                  transformOrigin:
                    TAB_ORDER.workspace < TAB_ORDER[activeTab]
                      ? "center top"
                      : "center bottom",
                  willChange: animatingTabs.has("workspace")
                    ? "transform, opacity"
                    : "auto",
                }}
                className={`col-start-1 row-start-1 h-full w-full overflow-hidden ${
                  activeTab === "workspace"
                    ? "pointer-events-auto"
                    : "pointer-events-none"
                }`}
              >
                <WorkspaceTab
                    isActive={activeTab === "workspace"}
                    themeId={ui.themeId}
                    accounts={effectiveAccounts}
                    groups={effectiveGroups}
                    tags={tags}
                    proxies={proxies}
                    settings={enterprise}
                    hiddenColumns={hiddenColumns}
                    statusFilterExternal={externalStatusFilter}
                    mailFilterExternal={externalMailFilter}
                    onClearExternalFilter={handleClearExternalFilter}
                    onExportAccounts={handleExportWorkspaceAccounts}
                    onOpenCredentialExport={openCredentialExportModal}
                    onToggleHiddenColumn={handleToggleHiddenColumn}
                    onCreateGroup={handleCreateGroup}
                    onRenameGroup={handleRenameGroup}
                    onDeleteGroup={handleDeleteGroup}
                    onCreateTag={handleCreateTag}
                    onDeleteTag={handleDeleteTag}
                    onAssignTag={handleAssignTag}
                    onMoveGroup={handleMoveGroup}
                    onBindProxy={handleBindProxy}
                    onDeleteAccounts={handleDeleteAccounts}
                    onFetchAccounts={handleFetchWorkspaceAccounts}
                    quickFetchingIds={quickFetchingIds}
                    onQuickFetchAccount={handleQuickFetchAccount}
                    onOpenAliveCheck={handleOpenAliveCheck}
                    customColWidths={ui.accountColumnWidths}
                    onColumnWidthsChange={handleColumnWidthsChange}
                    externalCheckedIds={externalCheckedAccountIds}
                    onConsumeExternalCheckedIds={
                      handleConsumeExternalCheckedIds
                    }
                    onEditAccount={handleEditAccount}
                    onBatchEditAccounts={handleBatchEditAccounts}
                    onComposeForAccounts={handleComposeForAccounts}
                    onCopyTotp={handleCopyTotp}
                    totpPreviews={totpPreviews}
                    totpRemainingSec={undefined}
                    refreshingTokens={refreshingTokens}
                    onRefreshOauthTokens={handleRefreshOauthTokens}
                    onCopyFreshAccessToken={handleCopyFreshAccessToken}
                    onDiscoverServer={handleDiscoverServer}
                    onSmtpProbe={handleSmtpProbe}
                    onSecurityAudit={handleSecurityAudit}
                    onOpenOutlookAssistant={handleOpenOutlookAssistant}
                    onOpenICloudHme={workspaceOpenICloudHme}
                    onOpenCfTempMail={workspaceOpenCfTempMail}
                    onOpenWebmail={handleOpenWebmail}
                    onOpenStandaloneViewer={handleOpenStandaloneViewer}
                    onOpenContentFilter={handleOpenContentFilter}
                    messages={effectiveMessages}
                    selectedAccountId={selectedAccountId}
                    onSelectAccount={handleSelectWorkspaceAccount}
                    selectedMessageId={selectedMessageId}
                    selectedMessageDetail={selectedMessageDetail}
                    hydratingRemoteImages={hydratingRemoteImages}
                    onSelectMessage={handleSelectWorkspaceMessage}
                    messageQuery={messageQuery}
                    onMessageQueryChange={setMessageQuery}
                    readerHighlightQuery={readerHighlightQuery}
                    onSaveAttachment={handleSaveAttachment}
                    onPreviewAttachment={handlePreviewOrSaveAttachment}
                    onExportEml={handleExportEml}
                    onTranslateDetail={handleTranslateDetail}
                    onExternalLink={handleExternalLink}
                    isDarkTheme={currentTheme.isDark}
                    emailDarkAdapt={emailDarkAdapt}
                    onToggleEmailDarkAdapt={handleToggleEmailDarkAdapt}
                    onToggleRealtimeIdle={handleToggleRealtimeIdle}
                    onBatchToggleRealtimeIdle={handleBatchToggleRealtimeIdle}
                    onUpdateAccountNote={handleUpdateAccountNote}
                    onReplyMessage={handleReplyMessage}
                    onForwardMessage={handleForwardMessage}
                    onToggleMessageRead={handleToggleMessageRead}
                    onBatchSetMessagesRead={handleBatchSetMessagesRead}
                    onMarkAllRead={handleMarkAllRead}
                    onToggleMessageStar={handleToggleMessageStar}
                    onBatchSetMessagesStar={handleBatchSetMessagesStar}
                    onUpdateMessageNote={handleUpdateMessageNote}
                    onExportMessagesHtml={handleExportMessagesHtml}
                    onDeleteMessages={handleDeleteMessages}
                    onClearJunkMessages={handleClearJunkMessages}
                    onClearAccountMessages={handleClearAccountMessages}
                    readerPlugins={enabledReaderPlugins}
                    runningReaderPluginId={runningReaderPluginId}
                    onRunReaderPlugin={handleRunReaderPlugin}
                    fontSize={effectiveFontSize}
                    onToast={showToast}
                  />
              </motion.div>
            )}

            {/* 插件中心与插件市场空间层 */}
            {(pluginsMounted || activeTab === "plugins") && (
              <motion.div
                initial={
                  pluginsPrewarmed
                    ? false
                    : { opacity: 0, y: 32, scale: 0.968 }
                }
                animate={
                  activeTab === "plugins"
                    ? { opacity: 1, y: 0, scale: 1 }
                    : { opacity: 0, y: 32, scale: 0.968 }
                }
                transition={
                  activeTab === "plugins" ? TAB_STAGE_ENTER : TAB_STAGE_EXIT
                }
                aria-hidden={activeTab !== "plugins"}
                style={{
                  visibility:
                    activeTab === "plugins" || animatingTabs.has("plugins")
                      ? "visible"
                      : "hidden",
                  zIndex: activeTab === "plugins" ? 10 : 0,
                  transformOrigin: "center bottom",
                  willChange: animatingTabs.has("plugins")
                    ? "transform, opacity"
                    : "auto",
                }}
                className={`col-start-1 row-start-1 h-full w-full overflow-hidden ${
                  activeTab === "plugins"
                    ? "pointer-events-auto"
                    : "pointer-events-none"
                }`}
              >
                <PluginsTab
                  snapshot={pluginSnapshot}
                  onSnapshotChange={setPluginSnapshot}
                  accounts={effectiveAccounts}
                  messages={effectiveMessages}
                  onReloadWorkspaceAfterRescan={handleReloadWorkspaceAfterRescan}
                  onOpenICloudHmeWorkspace={openICloudHmeWorkspace}
                  onOpenCfTempMailWorkspace={openCfTempMailWorkspace}
                  onToast={showToast}
                />
              </motion.div>
            )}
          </main>

          {/* 可折叠脱敏运行日志抽屉 */}
          <AnimatePresence>
            {logsOpen && (
              <motion.section
                initial={{ height: 0, opacity: 0 }}
                animate={{
                  height: Math.round(184 * fontMetrics.scale),
                  opacity: 1,
                }}
                exit={{ height: 0, opacity: 0 }}
                transition={SPRING_SMOOTH}
                className="shrink-0 overflow-hidden border-t border-slate-200/80 dark:border-white/[0.08] bg-[#0b0f19]/95 backdrop-blur-xl text-slate-200 flex flex-col"
              >
                <div className="md-fs-sm flex items-center justify-between border-b border-white/[0.07] px-3.5 py-1.5 shrink-0">
                  <div className="flex items-center gap-2">
                    <Terminal className="h-3.5 w-3.5 text-emerald-400" />
                    <span className="font-bold">运行日志</span>
                    <span className="md-fs-xs rounded-md border border-emerald-500/25 bg-emerald-500/15 px-1.5 py-0.5 font-semibold text-emerald-300">
                      凭据已自动脱敏
                    </span>
                  </div>
                  <div className="flex items-center gap-3">
                    <button
                      onClick={async () => {
                        await api.clearRecentLogs();
                        if (logFlushTimerRef.current !== null) {
                          window.clearTimeout(logFlushTimerRef.current);
                          logFlushTimerRef.current = null;
                        }
                        pendingLogsRef.current = [];
                        setLogs([]);
                      }}
                      className="text-slate-400 hover:text-white transition cursor-pointer"
                    >
                      清空
                    </button>
                    <button
                      onClick={() => setLogsOpen(false)}
                      className="text-slate-400 hover:text-white transition cursor-pointer"
                    >
                      收起
                    </button>
                  </div>
                </div>
                <div className="md-fs-sm flex-1 overflow-y-auto p-2.5 font-mono space-y-0.5 select-text">
                  {logs.length === 0 ? (
                    <div className="text-slate-500">暂无运行日志</div>
                  ) : (
                    logs.map((line, i) => (
                      <div
                        key={i}
                        data-no-i18n="true"
                        className="leading-relaxed text-slate-300 break-all"
                      >
                        {line}
                      </div>
                    ))
                  )}
                </div>
              </motion.section>
            )}
          </AnimatePresence>

          {/* 底部精致状态栏（自适应字号与窄宽溢出裁剪） */}
          <footer className="md-chrome-surface md-fs-sm flex min-h-[1.75rem] items-center justify-between gap-3 border-t border-slate-200/80 dark:border-white/[0.07] px-3.5 py-0.5 text-slate-500 shrink-0 select-none overflow-hidden">
            <div className="flex items-center gap-2.5 min-w-0 truncate">
              <span className="shrink-0">
                账号{" "}
                <strong className="font-bold text-slate-700 dark:text-slate-200 tabular-nums">
                  {effectiveAccounts.length}
                </strong>
              </span>
              <span className="h-2.5 w-px bg-slate-300/75 dark:bg-white/10 shrink-0" />
              <span className="shrink-0">
                邮件{" "}
                <strong className="font-bold text-slate-700 dark:text-slate-200 tabular-nums">
                  {effectiveOverview?.totalMessages ?? 0}
                </strong>
                <span className="text-slate-400">
                  （未读{" "}
                  <strong className="font-semibold text-slate-600 dark:text-slate-300 tabular-nums">
                    {effectiveOverview?.unreadMessages ?? 0}
                  </strong>
                  ）
                </span>
              </span>
              <span className="hidden sm:inline-block h-2.5 w-px bg-slate-300/75 dark:bg-white/10 shrink-0" />
              <span className="hidden sm:inline shrink-0">
                <span>外观主题</span>{" "}
                <strong className="font-semibold text-slate-700 dark:text-slate-200">
                  {currentTheme.name}
                </strong>
                {ui.themeMode === "system" ? "（跟随系统）" : ""} ·{" "}
                <span className="tabular-nums">{fontMetrics.pt}pt</span>
              </span>
              <span className="hidden xl:inline-block h-2.5 w-px bg-slate-300/75 dark:bg-white/10 shrink-0" />
              <span className="hidden xl:inline truncate text-slate-400">
                快捷键：{modCombo("K")} 命令 · ↑/↓ 切号 · {modCombo("C")} 复制当前邮箱 · J/K 翻信 · C 复制码
              </span>
            </div>

            <div className="flex items-center gap-1.5 min-w-0 shrink-0">
              <ShieldCheck className="h-3.5 w-3.5 shrink-0 text-emerald-500" />
              {fetchStopping ? (
                <span className="font-semibold text-amber-600 dark:text-amber-400 truncate">
                  正在安全停止任务…
                </span>
              ) : fetchRunning ? (
                <span className="md-text-accent font-semibold truncate">
                  后台多线程并发取件中…
                </span>
              ) : (
                <span className="font-medium text-emerald-600 dark:text-emerald-400 truncate">
                  {PLATFORM_CRYPTO_BADGE}
                </span>
              )}
            </div>
          </footer>
        </div>
        </div>
      </div>

      {/* 全屏毛玻璃呼吸拖放遮罩（拖入 .txt/.csv/.json 批量导入或 .mdbak 加密迁移包） */}
      <AnimatePresence>
        {isDraggingFile && (
          <motion.div
            key="drag-drop-overlay"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.16 }}
            className="fixed inset-0 z-[80] flex items-center justify-center bg-slate-950/55 backdrop-blur-md p-8 pointer-events-none"
          >
            <motion.div
              initial={{ scale: 0.92, y: 10 }}
              animate={{ scale: 1, y: 0 }}
              exit={{ scale: 0.95, y: 6 }}
              transition={SPRING_FAST}
              style={{ borderColor: "var(--md-accent)" }}
              className="md-modal-surface flex max-w-md flex-col items-center gap-3 rounded-3xl border-2 border-dashed px-10 py-9 text-center shadow-2xl"
            >
              <div className="md-accent-gradient flex h-14 w-14 items-center justify-center rounded-2xl text-white shadow-lg animate-bounce">
                {activeTab === "plugins" ? (
                  <Puzzle className="h-7 w-7" />
                ) : (
                  <FileUp className="h-7 w-7" />
                )}
              </div>
              <div className="text-base font-extrabold text-slate-900 dark:text-white">
                {activeTab === "plugins"
                  ? "导入本地插件包"
                  : "松开鼠标即可极速导入"}
              </div>
              {activeTab === "plugins" ? (
                <p className="text-xs text-slate-500 dark:text-slate-400 leading-relaxed">
                  支持 .zip 压缩包、单文件 .js 或 manifest.json
                </p>
              ) : (
                <p className="text-xs text-slate-500 dark:text-slate-400 leading-relaxed">
                  支持 <span className="font-bold text-slate-700 dark:text-slate-200">.txt / .csv / .json</span> 批量账号清单、<span className="font-bold text-slate-700 dark:text-slate-200">.eml</span> 邮件原件阅读，或拖入{" "}
                  <span className="md-text-accent font-bold">.mdbak</span> 全量加密迁移包一键解密恢复
                </p>
              )}
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>

      {/* 右下角 Sonner 风格堆叠式弹簧通知中心（锁屏态立即遮蔽隐藏，杜绝明文验证码与收件通知外泄） */}
      <ToastStack
        toasts={appLocked ? [] : toasts}
        onDismiss={dismissToast}
      />

      {/* 常驻 2px 微图层保持 D3D11 backdrop-filter / 阴影 / 圆角裁剪着色器管线热态不驱逐 */}
      {shaderWarmupActive && (
        <div aria-hidden="true" className="md-gpu-shader-warmup">
          <div className="md-gpu-shader-backdrop h-full w-full" />
          <div
            className="md-popover-surface h-2 w-2 rounded-2xl border border-slate-200/80 dark:border-white/10"
            style={{ transform: "translate3d(0, 1px, 0) scale(0.98)" }}
          />
        </div>
      )}

      {/* 常驻空隐藏离屏 V8 JIT / React Fiber 预热宿主（零 ref 回调 setState，真弹窗首帧打开零二次全树重渲染） */}
      <div
        ref={warmupHostRef}
        aria-hidden="true"
        style={{ display: "none" }}
      >
        {modalWarmupStep > 0 && !hasActivePrimaryModal && !appLocked && (
          <ModalWarmupContext.Provider value={true}>
            {modalWarmupStep === 1 && (
              <SettingsModal
                initialEnterprise={enterprise}
                initialUi={ui}
                proxies={proxies}
                onClose={() => {}}
                onSaved={() => {}}
                onSelectThemeLive={() => {}}
                onSelectThemeModeLive={() => {}}
                onRestoreUiLive={() => {}}
                onProxiesChanged={() => {}}
                onCheckUpdate={() => {}}
                onToast={() => {}}
              />
            )}
            {modalWarmupStep === 2 && (
              <AddAccountModal
                initial={null}
                presets={presets}
                groups={effectiveGroups}
                proxies={proxies}
                onClose={() => {}}
                onSaved={() => {}}
                onToast={() => {}}
              />
            )}
            {modalWarmupStep === 3 && (
              <CommandPaletteModal
                accounts={effectiveAccounts}
                messages={effectiveMessages}
                currentThemeId={ui.themeId}
                themeMode={ui.themeMode}
                proxyEnabled={enterprise.proxyFetchEnabled}
                hasLockPin={hasLockPin}
                onClose={() => {}}
                onNavigateTab={() => {}}
                onSelectAccount={() => {}}
                onOpenMessage={() => {}}
                onStartFetchAll={() => {}}
                onAddAccount={() => {}}
                onImportPaste={() => {}}
                onOpenFilter={() => {}}
                onToggleProxy={() => {}}
                onToggleLogs={() => {}}
                onOpenSettings={() => {}}
                onExportEncryptedBackup={() => {}}
                onImportEncryptedBackup={() => {}}
                onSelectTheme={() => {}}
                onToast={() => {}}
              />
            )}
            {modalWarmupStep === 4 && (
              <>
                <ICloudHmeModal
                  themeId={ui.themeId}
                  fontSize={ui.fontSize}
                  emailDarkAdapt={emailDarkAdapt}
                  onClose={() => {}}
                  onToast={() => {}}
                />
                <CloudflareTempMailModal
                  proxies={proxies}
                  accounts={effectiveAccounts}
                  onClose={() => {}}
                  onToast={() => {}}
                />
              </>
            )}
            {modalWarmupStep === 5 && (
              <OutlookAssistantModal
                targetAccounts={effectiveAccounts.slice(0, 2)}
                allAccounts={effectiveAccounts.slice(0, 5)}
                enterpriseSettings={enterprise}
                onClose={() => {}}
                onReloadAccounts={() => {}}
                onToast={() => {}}
              />
            )}
            {modalWarmupStep === 6 && (
              <AliveCheckModal
                accounts={effectiveAccounts.slice(0, 5)}
                selectedIds={new Set()}
                defaultConcurrency={concurrency}
                onClose={() => {}}
                onSelectAccountIds={() => {}}
                onAccountsMutated={() => {}}
                onToast={() => {}}
              />
            )}
            {modalWarmupStep === 7 && (
              <ComposeModal
                senderAccounts={realSendableAccounts.slice(0, 1)}
                allAccounts={realSendableAccounts.slice(0, 3)}
                initialSeed={null}
                {...({ emailDarkAdapt } as Record<string, unknown>)}
                onClose={() => {}}
                onToast={() => {}}
              />
            )}
            {modalWarmupStep === 8 && (
              <ContentFilterModal
                currentAccount={null}
                onClose={() => {}}
                onToast={() => {}}
              />
            )}
            {modalWarmupStep === 9 && (
              <ImportModal
                initialRows={null}
                groups={effectiveGroups}
                onClose={() => {}}
                onImported={() => {}}
                onToast={() => {}}
              />
            )}
            {modalWarmupStep === 10 && (
              <>
                <CredentialExportModal
                  accountIds={null}
                  scopeLabel="全部账号"
                  totalCount={effectiveAccounts.length}
                  onClose={() => {}}
                  onToast={() => {}}
                />
                <ChangelogModal
                  currentVersion={APP_VERSION}
                  themeId={ui.themeId}
                  onCheckUpdate={() => {}}
                  onClose={() => {}}
                />
                <UserGuideModal onClose={() => {}} />
              </>
            )}
          </ModalWarmupContext.Provider>
        )}
      </div>

      {/* 二级业务弹窗挂载区（已静态预编译就绪，首次打开零延迟） */}
      <>
        <AnimatePresence>
          {readerPluginResult && (
            <PluginExecutionResultModal
              key="modal-reader-plugin-result"
              pluginName={readerPluginResult.pluginName}
              pluginIcon={readerPluginResult.pluginIcon}
              accentColor={readerPluginResult.accentColor}
              outcome={readerPluginResult.outcome}
              onClose={() => setReaderPluginResult(null)}
              onToast={showToast}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {commandPaletteOpen && (
            <CommandPaletteModal
              key="modal-cmd-palette"
              accounts={effectiveAccounts}
              messages={effectiveMessages}
              currentThemeId={ui.themeId}
              themeMode={ui.themeMode}
              proxyEnabled={enterprise.proxyFetchEnabled}
              hasLockPin={hasLockPin}
              onClose={() => setCommandPaletteOpen(false)}
              onNavigateTab={setActiveTab}
              onSelectAccount={(aid) => {
                msgReqSeqRef.current += 1;
                setReaderHighlightQuery("");
                setSelectedAccountId(aid);
                setSelectedMessageId(null);
                setSelectedMessageDetail(null);
                setHydratingRemoteImages(false);
              }}
              onOpenMessage={(msg) => {
                const acc =
                  effectiveAccounts.find(
                    (a) => a.accountId === msg.accountId,
                  ) ??
                  effectiveAccounts.find(
                    (a) =>
                      (msg.catchAllRecipient &&
                        a.email.toLowerCase() ===
                          msg.catchAllRecipient.toLowerCase()) ||
                      (msg.accountEmail &&
                        a.email.toLowerCase() ===
                          msg.accountEmail.toLowerCase()),
                  );
                if (acc) {
                  setViewerState({ account: acc, messageId: msg.messageId });
                } else {
                  setActiveTab("workspace");
                  setSelectedAccountId(null);
                  setMessageQuery("");
                  setExternalMailFilter("all");
                  handleSelectMessage(msg.messageId);
                }
              }}
              onStartFetchAll={() => handleStartFetch([])}
              onAddAccount={() =>
                setAddAccountModal({ open: true, editing: null })
              }
              onImportPaste={() => setImportModal({ open: true, rows: null })}
              onOpenFilter={() => setFilterAccountId(selectedAccountId)}
              onToggleProxy={handleToggleGlobalProxy}
              onToggleLogs={() => setLogsOpen((v) => !v)}
              onOpenSettings={() => setSettingsOpen(true)}
              onOpenUserGuide={() => setUserGuideOpen(true)}
              onExportEncryptedBackup={handleExportEncryptedBackup}
              onImportEncryptedBackup={handleImportEncryptedBackup}
              onOpenLocalEml={handleOpenLocalEmlDialog}
              onOpenAliveCheck={() => {
                setAliveCheckSeedIds(new Set());
                setAliveCheckOpen(true);
              }}
              onOpenOutlookAssistant={() => {
                const outlookAccs = effectiveAccounts.filter(
                  isOutlookFamilyAccount,
                );
                setOutlookAssistantState({
                  targets:
                    outlookAccs.length > 0 ? outlookAccs : effectiveAccounts,
                });
              }}
              onOpenICloudHme={
                installedICloudHmePlugin
                  ? () => openICloudHmeWorkspace(installedICloudHmePlugin)
                  : undefined
              }
              onOpenCfTempMail={
                installedCfTempMailPlugin
                  ? () => openCfTempMailWorkspace(installedCfTempMailPlugin)
                  : undefined
              }
              onOpenFulltextHit={(
                hit: FulltextSearchHit,
                searchQuery: string,
              ) => {
                setActiveTab("workspace");
                msgReqSeqRef.current += 1;
                const targetAid = effectiveAccounts.some(
                  (a) => a.accountId === hit.accountId,
                )
                  ? hit.accountId
                  : null;
                const sameScope =
                  selectedAccountId === targetAid && messageQuery === "";
                setSelectedAccountId(targetAid);
                setMessageQuery("");
                setExternalMailFilter("all");
                setReaderHighlightQuery(searchQuery);
                if (sameScope) {
                  reloadMessages(targetAid, "").then(() => {
                    handleSelectMessage(hit.messageId);
                  });
                } else {
                  handleSelectMessage(hit.messageId);
                }
              }}
              onRefreshAllOutlookTokens={async () => {
                if (refreshingTokens) return;
                setRefreshingTokens(true);
                try {
                  const out = await api.refreshOauthTokensBatch([], true);
                  await reloadCoreData();
                  showToast(
                    `Outlook Token 刷新完成：成功 ${out.succeeded}/${out.total}（获取最新 RT ${out.rotatedCount} 个）`,
                    { durationMs: 5200 },
                  );
                } catch (e) {
                  showToast(`刷新 Outlook Token 失败：${String(e)}`);
                } finally {
                  setRefreshingTokens(false);
                }
              }}
              onSelectTheme={handleSelectThemeWithRipple}
              onSelectThemeMode={handleSelectThemeModeWithRipple}
              onToast={showToast}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {addAccountModal.open && (
            <AddAccountModal
              key="modal-add-account"
              initial={addAccountModal.editing}
              presets={presets}
              groups={effectiveGroups}
              proxies={proxies}
              onClose={() => setAddAccountModal({ open: false, editing: null })}
              onSaved={reloadCoreData}
              onToast={showToast}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {batchEditAccountIds && (
            <BatchEditAccountsModal
              key="modal-batch-edit-accounts"
              accountIds={batchEditAccountIds}
              accounts={effectiveAccounts}
              onClose={() => setBatchEditAccountIds(null)}
              onSaved={reloadCoreData}
              onToast={showToast}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {importModal.open && (
            <ImportModal
              key={`modal-import-${importModal.seq ?? 0}`}
              initialRows={importModal.rows}
              groups={effectiveGroups}
              onClose={() =>
                setImportModal((prev) => ({
                  open: false,
                  rows: null,
                  seq: prev.seq,
                }))
              }
              onImported={reloadCoreData}
              onToast={showToast}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {composeState && (
            <ComposeModal
              key="modal-compose"
              senderAccounts={composeState.senders}
              allAccounts={realSendableAccounts}
              initialSeed={composeState.seed}
              {...({ emailDarkAdapt } as Record<string, unknown>)}
              onSent={() => {
                reloadCoreData();
                reloadMessages(selectedAccountId, messageQuery);
              }}
              onClose={() => setComposeState(null)}
              onToast={showToast}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {filterAccountId !== undefined && (
            <ContentFilterModal
              key="modal-filter"
              currentAccount={
                effectiveAccounts.find(
                  (a) => a.accountId === filterAccountId,
                ) ?? null
              }
              onMessagesChanged={() => {
                reloadCoreData();
                reloadMessages(selectedAccountId, messageQuery);
              }}
              onClose={() => setFilterAccountId(undefined)}
              onToast={showToast}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {viewerState && (
            <MailViewerModal
              key="modal-viewer"
              account={viewerState.account}
              initialMessageId={viewerState.messageId}
              settings={enterprise}
              themeId={ui.themeId}
              fontSize={effectiveFontSize}
              isDarkTheme={currentTheme.isDark}
              emailDarkAdapt={emailDarkAdapt}
              onToggleEmailDarkAdapt={handleToggleEmailDarkAdapt}
              onReplyMessage={handleReplyMessage}
              onForwardMessage={handleForwardMessage}
              onFetchAccount={(aid) => handleStartFetch([aid])}
              onComposeAccount={(aid) => {
                const acc = realSendableAccounts.find(
                  (a) => a.accountId === aid,
                );
                if (acc) {
                  setComposeState({ senders: [acc], seed: null });
                } else {
                  showToast(
                    "只收虚拟邮箱 / 隐私别名不支持直接发信，请选择常规邮箱账号",
                  );
                }
              }}
              onOpenFilter={(aid) => setFilterAccountId(aid)}
              onSaveAttachment={handleSaveAttachment}
              onPreviewAttachment={handlePreviewOrSaveAttachment}
              onTranslateDetail={handleTranslateDetail}
              onExternalLink={handleExternalLink}
              onMessagesChanged={() => {
                reloadCoreData();
                reloadMessages(selectedAccountId, messageQuery);
              }}
              onToast={showToast}
              onClose={() => setViewerState(null)}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {auditAccount && (
            <SecurityAuditModal
              key="modal-audit"
              account={auditAccount}
              onClose={() => setAuditAccount(null)}
              onToast={showToast}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {outlookAssistantState && (
            <OutlookAssistantModal
              key="modal-outlook-assistant"
              targetAccounts={outlookAssistantState.targets}
              allAccounts={effectiveAccounts}
              initialTab={outlookAssistantState.initialTab}
              enterpriseSettings={enterprise}
              onEnterpriseSettingsChanged={setEnterprise}
              onClose={() => setOutlookAssistantState(null)}
              onReloadAccounts={() => {
                reloadCoreData().catch(() => {});
              }}
              onToast={showToast}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {attachmentPreviewState && (
            <AttachmentPreviewModal
              key="modal-attachment-preview"
              attachment={attachmentPreviewState.att}
              payload={attachmentPreviewState.payload}
              onSaveToDisk={handleSaveAttachment}
              onClose={() => setAttachmentPreviewState(null)}
              onToast={showToast}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {credExportModal && (
            <CredentialExportModal
              key="modal-cred-export"
              accountIds={credExportModal.accountIds}
              scopeLabel={credExportModal.scopeLabel}
              totalCount={credExportModal.totalCount}
              onClose={() => setCredExportModal(null)}
              onToast={showToast}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {aliveCheckOpen && (
            <AliveCheckModal
              key="modal-alive-check"
              accounts={effectiveAccounts}
              selectedIds={aliveCheckSeedIds}
              defaultConcurrency={concurrency}
              onClose={() => setAliveCheckOpen(false)}
              onSelectAccountIds={(ids) => {
                setActiveTab("workspace");
                setExternalCheckedAccountIds(ids);
              }}
              onAccountsMutated={async () => {
                const [, freshAccs, grps, tgs, prxs, ov] = await Promise.all([
                  Promise.resolve(null),
                  api.listAccounts(),
                  api.listGroups(),
                  api.listTags(),
                  api.listProxies(),
                  api.getDashboardOverview(),
                ]);
                setAccounts(freshAccs);
                setGroups(grps);
                setTags(tgs);
                setProxies(prxs);
                setOverview(ov);
                const curAid = selectedAccountIdRef.current;
                const stillExists =
                  curAid == null ||
                  freshAccs.some((a) => a.accountId === curAid);
                const nextAid = stillExists ? curAid : null;
                if (!stillExists) {
                  msgReqSeqRef.current += 1;
                  setSelectedAccountId(null);
                  setSelectedMessageId(null);
                  setSelectedMessageDetail(null);
                  setHydratingRemoteImages(false);
                }
                await reloadMessages(nextAid, messageQueryRef.current);
              }}
              onToast={showToast}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {settingsOpen && (
            <SettingsModal
              key="modal-settings"
              initialEnterprise={enterprise}
              initialUi={ui}
              initialTab={settingsInitialTab}
              proxies={proxies}
              onLogsCleared={() => {
                if (logFlushTimerRef.current !== null) {
                  window.clearTimeout(logFlushTimerRef.current);
                  logFlushTimerRef.current = null;
                }
                pendingLogsRef.current = [];
                setLogs([]);
              }}
              onClose={() => {
                previewUiDraftRef.current = null;
                setLivePreviewUi(null);
                setPreviewLanguage(null);
                setSettingsInitialTab(undefined);
                syncFullUiToDomAndLocalStorage(latestSavedUiRef.current);
                setSettingsOpen(false);
              }}
              onSaved={(newEnt, newUi) => {
                previewUiDraftRef.current = null;
                setLivePreviewUi(null);
                setPreviewLanguage(null);
                const ruleChanged =
                  newEnt.extractPattern !== enterprise.extractPattern ||
                  newEnt.extractKeywords.length !==
                    enterprise.extractKeywords.length ||
                  newEnt.extractKeywords.some(
                    (kw, idx) => kw !== enterprise.extractKeywords[idx],
                  );
                const normUi = syncFullUiToDomAndLocalStorage(newUi);
                latestSavedUiRef.current = normUi;
                setEnterprise(newEnt);
                setUi(normUi);
                if (ruleChanged) {
                  scheduleExternalSync({ core: true, messages: true });
                }
              }}
              onSelectThemeLive={handleSelectThemeWithRipple}
              onSelectThemeModeLive={handleSelectThemeModeWithRipple}
              onRestoreUiLive={handleRestoreUiLive}
              onPreviewUiLive={(previewUi) => {
                previewUiDraftRef.current = previewUi;
                setLivePreviewUi((prev) =>
                  prev &&
                  prev.fontSize === previewUi.fontSize &&
                  prev.fontWeight === previewUi.fontWeight &&
                  prev.fontFamily === previewUi.fontFamily &&
                  prev.themeId === previewUi.themeId &&
                  prev.language === previewUi.language
                    ? prev
                    : previewUi,
                );
                applyFontPreferencesToDom(previewUi);
                if (previewUi.language !== undefined) {
                  setPreviewLanguage(previewUi.language);
                }
              }}
              onToggleLaunchAnimationLive={(enabled) => {
                const nextUi: UiPreferences = { ...ui, launchAnimation: enabled };
                setUi(nextUi);
                persistThemePrefsToLocalStorage(nextUi);
                api.saveUiPreferences(nextUi).catch(() => {});
                if (previewUiDraftRef.current) {
                  previewUiDraftRef.current = {
                    ...previewUiDraftRef.current,
                    launchAnimation: enabled,
                  };
                  applyFontPreferencesToDom(previewUiDraftRef.current);
                }
              }}
              onPreviewLaunchAnimation={(draftUi) => {
                const effectiveDraft =
                  draftUi ?? previewUiDraftRef.current ?? ui;
                previewUiDraftRef.current = effectiveDraft;
                applyFontPreferencesToDom(effectiveDraft);
                if (effectiveDraft.language !== undefined) {
                  setPreviewLanguage(effectiveDraft.language);
                }
                setPreviewSplashThemeId(effectiveDraft.themeId);
                setSplashRunKey((k) => k + 1);
                playLaunchSplashTimeline();
              }}
              onPinSettingsUpdated={(updatedEnt) => setEnterprise(updatedEnt)}
              onProxiesChanged={reloadCoreData}
              onClearAllMessagesGlobal={handleClearAllMessagesGlobal}
              onCheckUpdate={handleManualCheckUpdate}
              onOpenChangelog={() => setChangelogModalOpen(true)}
              onToast={showToast}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {updateModalOpen && updateInfo && (
            <UpdateModal
              key="modal-update"
              info={updateInfo}
              themeId={ui.themeId}
              progress={updateProgress}
              state={updateState}
              errorMsg={updateError}
              onStartDownload={handleStartUpdateDownload}
              onInstallRestart={handleApplyStagedUpdate}
              onSkipVersion={async () => {
                await api.skipUpdateVersion(updateInfo.latestVersion);
                setUpdateInfo(null);
                setUpdateModalOpen(false);
                showToast(`已跳过版本 v${updateInfo.latestVersion}`);
              }}
              onClose={() => setUpdateModalOpen(false)}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {changelogModalOpen && (
            <ChangelogModal
              key="modal-changelog"
              currentVersion={APP_VERSION}
              themeId={ui.themeId}
              onCheckUpdate={handleManualCheckUpdate}
              onClose={() => setChangelogModalOpen(false)}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {userGuideOpen && (
            <UserGuideModal
              key="modal-user-guide"
              onClose={() => setUserGuideOpen(false)}
              onAddAccount={() =>
                setAddAccountModal({ open: true, editing: null })
              }
              onImportPaste={() => setImportModal({ open: true, rows: null })}
              onOpenPlugins={() => setActiveTab("plugins")}
              onOpenSettings={(tab) => {
                setUserGuideOpen(false);
                setSettingsInitialTab(tab);
                setSettingsOpen(true);
              }}
              onOpenAliveCheck={() => {
                setAliveCheckSeedIds(new Set());
                setAliveCheckOpen(true);
              }}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {standaloneEmlDetail && (
            <StandaloneEmlViewerModal
              key="modal-standalone-eml"
              detail={standaloneEmlDetail}
              themeId={ui.themeId}
              fontSize={effectiveFontSize}
              isDarkTheme={currentTheme.isDark}
              emailDarkMode={ui.emailDarkMode === "light" ? "light" : "auto"}
              onTranslateDetail={handleTranslateDetail}
              onExternalLink={handleExternalLink}
              onToast={showToast}
              onClose={() => setStandaloneEmlDetail(null)}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {icloudHmeModalState && (
            <ICloudHmeModal
              key="modal-icloud-hme"
              defaultHost={icloudHmeModalState.defaultHost}
              defaultBatchCount={icloudHmeModalState.defaultBatchCount}
              themeId={ui.themeId}
              fontSize={effectiveFontSize}
              emailDarkAdapt={emailDarkAdapt}
              onExternalLink={handleExternalLink}
              onClose={() => setIcloudHmeModalState(null)}
              onToast={showToast}
              onJumpToAliasInWorkspace={(
                maildeskAccountId,
                aliasEmail,
                targetMessageId,
              ) => {
                setActiveTab("workspace");
                msgReqSeqRef.current += 1;
                const syncedAliasAcc = effectiveAccounts.find(
                  (a) => a.email.toLowerCase() === aliasEmail.toLowerCase(),
                );
                const resolvedAid =
                  syncedAliasAcc?.accountId ?? maildeskAccountId;
                const nextQuery = syncedAliasAcc?.accountId ? "" : aliasEmail;
                setSelectedAccountId(resolvedAid);
                setMessageQuery(nextQuery);
                setExternalMailFilter("all");
                setReaderHighlightQuery("");
                setSelectedMessageId(null);
                setSelectedMessageDetail(null);
                reloadMessages(resolvedAid, nextQuery).then(() => {
                  if (targetMessageId != null) {
                    handleSelectMessage(targetMessageId);
                  }
                });
              }}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {cfTempMailModalState && (
            <CloudflareTempMailModal
              key="modal-cf-temp-mail"
              proxies={proxies}
              accounts={effectiveAccounts}
              defaultBatchCount={cfTempMailModalState.defaultBatchCount}
              onClose={() => setCfTempMailModalState(null)}
              onToast={showToast}
              onWorkspaceMutated={() => {
                scheduleExternalSync({ core: true, messages: true });
              }}
              onJumpToAccountInWorkspace={async (
                maildeskAccountId,
                targetEmail,
              ) => {
                setCfTempMailModalState(null);
                setActiveTab("workspace");
                msgReqSeqRef.current += 1;

                let resolvedAid =
                  maildeskAccountId ??
                  accountsRef.current.find(
                    (a) => a.email.toLowerCase() === targetEmail.toLowerCase(),
                  )?.accountId ??
                  null;

                if (resolvedAid == null) {
                  const freshAccs = await api.listAccounts().catch(() => null);
                  if (freshAccs) {
                    setAccounts(freshAccs);
                    resolvedAid =
                      freshAccs.find(
                        (a) =>
                          a.email.toLowerCase() === targetEmail.toLowerCase(),
                      )?.accountId ?? null;
                  }
                }

                const nextQuery = resolvedAid != null ? "" : targetEmail;
                setSelectedAccountId(resolvedAid);
                setMessageQuery(nextQuery);
                setExternalMailFilter("all");
                setReaderHighlightQuery("");
                setSelectedMessageId(null);
                setSelectedMessageDetail(null);
                setHydratingRemoteImages(false);

                const list = await api
                  .listMessages(resolvedAid, nextQuery, 3000)
                  .catch(() => [] as MailMessageSummary[]);
                setMessages(list);
                if (list.length > 0) {
                  handleSelectMessage(list[0].messageId);
                }
              }}
            />
          )}
        </AnimatePresence>

        <AnimatePresence>
          {closeModalOpen && (
            <ModalZIndexOverrideContext.Provider
              key="modal-close-z-provider"
              value="z-[235]"
            >
              <CloseWindowModal
                key="modal-close"
                onConfirm={async (action, remember) => {
                  setCloseModalOpen(false);
                  await api.confirmCloseWindow(action, remember);
                }}
                onCancel={() => setCloseModalOpen(false)}
              />
            </ModalZIndexOverrideContext.Provider>
          )}
        </AnimatePresence>
      </>

      {/* 应用级隐私 PIN 码毛玻璃全屏锁屏遮罩（保留顶部拖拽与原生最小化/最大化/关闭三键，后台收件/IDLE/刷票全速不中断） */}
      <AnimatePresence>
        {appLocked && hasLockPin && (
          <motion.div
            key="app-pin-lock-overlay"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.18 }}
            className="md-modal-backdrop fixed inset-0 z-[220] flex flex-col items-center justify-center bg-slate-950/72 dark:bg-black/82 backdrop-blur-2xl p-6 select-none"
          >
            <LockScreenTitlebar maximized={windowMaximized} />
            <motion.div
              data-no-drag
              initial={{ scale: 0.94, y: 12, opacity: 0 }}
              animate={{ scale: 1, y: 0, opacity: 1 }}
              exit={{ scale: 0.96, y: 8, opacity: 0 }}
              transition={SPRING_FAST}
              className="md-modal-surface w-full max-w-[22rem] rounded-3xl border border-slate-200/85 dark:border-white/12 p-7 text-center shadow-2xl space-y-4"
            >
              <div className="relative mx-auto flex h-15 w-15 items-center justify-center">
                <BrandLogoMark themeId={ui.themeId} className="h-15 w-15" />
                <span className="md-accent-gradient absolute -right-1 -bottom-1 flex h-6 w-6 items-center justify-center rounded-full text-white ring-2 ring-white dark:ring-slate-900 shadow-md">
                  <Lock className="h-3 w-3" />
                </span>
              </div>

              <div className="space-y-1">
                <h2 className="text-base font-extrabold text-slate-900 dark:text-white">
                  MailDesk 隐私屏幕已锁定
                </h2>
                <p className="md-fs-xs text-slate-500 dark:text-slate-400 leading-relaxed">
                  后台定时收件、IMAP IDLE 秒级接码与 Token 保活仍在正常运行中，请输入 PIN 码解锁界面
                </p>
              </div>

              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  handleUnlockApp();
                }}
                className="space-y-3"
              >
                <input
                  autoFocus
                  type="password"
                  value={lockPinInput}
                  onChange={(e) => {
                    setLockPinInput(e.target.value);
                    if (lockPinError) setLockPinError("");
                  }}
                  placeholder="请输入解锁 PIN 码…"
                  className="md-input w-full rounded-xl border border-slate-200/90 dark:border-white/12 bg-white/90 dark:bg-white/[0.06] px-3.5 py-2 text-center font-mono text-sm tracking-[0.28em] text-slate-900 dark:text-white"
                />

                {lockPinError && (
                  <div className="md-fs-xs font-semibold text-rose-500">
                    {lockPinError}
                  </div>
                )}

                <motion.button
                  type="submit"
                  whileTap={{ scale: 0.96 }}
                  disabled={unlockingPin || !lockPinInput.trim()}
                  className="md-accent-gradient inline-flex w-full items-center justify-center gap-1.5 rounded-xl py-2 text-xs font-bold text-white shadow-md disabled:opacity-40 transition cursor-pointer"
                >
                  <Unlock className="h-3.5 w-3.5" />
                  {unlockingPin ? "正在校验…" : "解锁工作台"}
                </motion.button>
              </form>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>
      {/* 首次启动纯 GPU 双层棱镜舒展开场与视差叠化过渡（约 1.68s，可在设置开关或实时预览，支持单击画面提前跳过） */}
      {bootSplashPhase !== "done" && (
        <AnimatedLaunchSplash
          key={`launch-splash-${splashRunKey}`}
          themeId={previewSplashThemeId ?? ui.themeId}
          appVersion={APP_VERSION}
          active={bootSplashPhase !== "prewarm"}
          exiting={bootSplashPhase === "exiting"}
          onSkip={() => {
            setBootSplashPhase((prev) => {
              if (prev === "playing" || prev === "prewarm") {
                clearBootSplashTimers();
                const tDone = window.setTimeout(
                  () => setBootSplashPhase("done"),
                  615,
                );
                bootSplashTimersRef.current = [tDone];
                return "exiting";
              }
              return prev;
            });
          }}
        />
      )}
    </div>
    </I18nProvider>
  );
};
