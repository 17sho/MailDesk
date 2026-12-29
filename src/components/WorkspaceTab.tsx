import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { AnimatePresence, LayoutGroup, motion } from "framer-motion";
import {
  Activity,
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  Bookmark,
  Check,
  CheckCheck,
  ChevronDown,
  ChevronRight,
  Cloud,
  Columns3,
  Copy,
  CornerUpLeft,
  CornerUpRight,
  Download,
  ExternalLink,
  Eye,
  EyeOff,
  FileCode,
  Filter,
  FolderInput,
  FolderPlus,
  Globe,
  Image as ImageIcon,
  Inbox,
  KeyRound,
  Languages,
  Link2,
  ListChecks,
  Loader2,
  Mail,
  MailOpen,
  Maximize2,
  Moon,
  PanelLeftClose,
  PanelLeftOpen,
  Paperclip,
  Pencil,
  Play,
  Printer,
  Puzzle,
  Radar,
  RefreshCw,
  RotateCcw,
  Search,
  Send,
  ShieldAlert,
  ShieldCheck,
  SlidersHorizontal,
  Star,
  Sun,
  Tag as TagIcon,
  Trash2,
  Upload,
  X,
  Zap,
} from "lucide-react";
import { api } from "../api";
import { tr, useLocale } from "../i18n/core";
import { formatFullLocalTime, formatSmartLocalTime } from "../timeFormat";
import {
  type AccountStatus,
  classifyFolderKind,
  computeFontMetrics,
  formatAccountCredentialLine,
  isCfTempMailAccount,
  isICloudHmeAccount,
  isOutlookFamilyAccount,
  isReadOnlyVirtualAccount,
  type OutlookAssistantTab,
  STATUS_COLORS,
  STATUS_LABELS,
  type EmailAccount,
  type EnterpriseSettings,
  type Group,
  type MailAttachment,
  type MailMessageDetail,
  type MailMessageSummary,
  type ProxyConfig,
  type Tag,
  type ThemeId,
  type TotpLivePreview,
} from "../types";
import {
  syncHydratedImagesIntoTranslatedHtml,
  type TranslatedMailResult,
} from "../emailTranslator";
import { BrandLogoMark } from "./BrandLogo";
import { IsolatedEmailFrame } from "./IsolatedEmailFrame";
import {
  ActionLinkChip,
  AvatarBadge,
  CopyChip,
  DeleteMessagesModal,
  printEmailDetailToPdf,
  ProviderBadge,
  SPRING_FAST,
  TotpCountdownChip,
  TRANSITION_POPOVER,
  TRANSITION_POPOVER_EXIT,
  UiRowSelector,
  UiSelect,
  UiSwitch,
  useDialog,
} from "./UiPrimitives";

const NATURAL_COLLATOR = new Intl.Collator(undefined, {
  numeric: true,
  sensitivity: "base",
});

interface WorkspaceTabProps {
  isActive?: boolean;
  themeId?: ThemeId;
  accounts: EmailAccount[];
  groups: Group[];
  tags: Tag[];
  proxies: ProxyConfig[];
  settings: EnterpriseSettings;
  hiddenColumns: string[];
  statusFilterExternal: string;
  mailFilterExternal?: "all" | "otp" | "unread" | "junk" | "sent" | "starred" | "";
  onClearExternalFilter: () => void;
  onExportAccounts?: (
    kind: "accounts_txt" | "accounts_csv",
    accountIds: number[] | null,
  ) => void;
  onOpenCredentialExport?: (
    accountIds: number[] | null,
    scopeLabel: string,
  ) => void;
  onToggleHiddenColumn: (col: string) => void;
  onCreateGroup: (name: string, parentId: number | null) => void;
  onRenameGroup: (groupId: number, name: string) => void;
  onDeleteGroup: (groupId: number) => void;
  onCreateTag: (name: string, color: string) => void;
  onDeleteTag: (tagId: number) => void;
  onAssignTag: (accountIds: number[], tagId: number, assign: boolean) => void;
  onMoveGroup: (accountIds: number[], groupId: number | null) => void;
  onBindProxy: (accountIds: number[], proxyId: number | null) => void;
  onDeleteAccounts: (accountIds: number[]) => void;
  onFetchAccounts: (accountIds: number[]) => void;
  quickFetchingIds?: Set<number>;
  onQuickFetchAccount?: (accountId: number) => void;
  onOpenAliveCheck?: (checkedIds?: number[]) => void;
  customColWidths?: Record<string, number>;
  onColumnWidthsChange?: (widths: Record<string, number>) => void;
  externalCheckedIds?: number[] | null;
  onConsumeExternalCheckedIds?: () => void;
  onAddAccount?: () => void;
  onImportAccounts?: () => void;
  onImportPaste?: () => void;
  onImportFile?: () => void;
  onEditAccount: (account: EmailAccount) => void;
  onBatchEditAccounts?: (accountIds: number[]) => void;
  onComposeForAccounts: (accountIds: number[]) => void;
  onCopyTotp: (accountId: number) => void;
  totpPreviews?: Record<string, TotpLivePreview>;
  totpRemainingSec?: number;
  refreshingTokens?: boolean;
  onRefreshOauthTokens?: (accountIds: number[], outlookOnly?: boolean) => void;
  onCopyFreshAccessToken?: (accountId: number) => void;
  onDiscoverServer: (accountId: number) => void;
  onSmtpProbe: (accountId: number) => void;
  onSecurityAudit: (account: EmailAccount) => void;
  onOpenOutlookAssistant?: (
    targets: EmailAccount[],
    initialTab?: OutlookAssistantTab,
  ) => void;
  onOpenICloudHme?: () => void;
  onOpenCfTempMail?: () => void;
  onOpenWebmail: (accountId: number) => void;
  onOpenStandaloneViewer: (account: EmailAccount, messageId?: number) => void;
  onOpenContentFilter: (accountId: number | null) => void;
  messages: MailMessageSummary[];
  selectedAccountId: number | null;
  onSelectAccount: (accountId: number | null) => void;
  selectedMessageId?: number | null;
  hydratingRemoteImages?: boolean;
  selectedMessageDetail: MailMessageDetail | null;
  onSelectMessage: (messageId: number, forceRemoteImages?: boolean) => void;
  messageQuery: string;
  onMessageQueryChange: (q: string) => void;
  readerHighlightQuery?: string;
  onSaveAttachment: (att: MailAttachment) => void;
  onPreviewAttachment?: (att: MailAttachment) => void;
  onExportEml: (messageId: number) => void;
  onTranslateDetail: (
    detail: MailMessageDetail,
  ) => Promise<TranslatedMailResult | null>;
  onExternalLink: (url: string) => void;
  isDarkTheme: boolean;
  emailDarkAdapt: boolean;
  onToggleEmailDarkAdapt: () => void;
  onToggleRealtimeIdle: (accountId: number, enabled: boolean) => void;
  onBatchToggleRealtimeIdle?: (accountIds: number[], enabled: boolean) => void;
  onUpdateAccountNote?: (accountId: number, note: string) => void;
  onReplyMessage: (detail: MailMessageDetail) => void;
  onForwardMessage: (detail: MailMessageDetail) => void;
  onToggleMessageRead: (messageId: number, isRead: boolean) => void;
  onBatchSetMessagesRead?: (messageIds: number[], isRead: boolean) => void;
  onMarkAllRead: (accountId: number | null) => void;
  onToggleMessageStar: (messageId: number, isStarred: boolean) => void;
  onBatchSetMessagesStar?: (messageIds: number[], isStarred: boolean) => void;
  onUpdateMessageNote?: (
    messageId: number,
    note: string,
  ) => Promise<void> | void;
  onExportMessagesHtml?: (messageIds: number[]) => Promise<void> | void;
  onDeleteMessages?: (
    messageIds: number[],
    deleteRemote?: boolean,
    skipTombstone?: boolean,
  ) => Promise<void> | void;
  onClearJunkMessages?: (accountId: number | null) => void;
  onClearAccountMessages?: (accountId: number) => void;
  readerPlugins?: import("../types").InstalledPluginView[];
  runningReaderPluginId?: string | null;
  onRunReaderPlugin?: (
    plugin: import("../types").InstalledPluginView,
    detail: MailMessageDetail,
  ) => void;
  fontSize?: number;
  onToast: (msg: string) => void;
}

const OPTIONAL_COLUMNS = [
  { key: "credentials", label: "密码 / Token" },
  { key: "note", label: "备注" },
  { key: "provider", label: "邮箱类型" },
  { key: "protocol", label: "协议" },
  { key: "server", label: "服务器" },
  { key: "tags", label: "标签" },
  { key: "lastFetch", label: "最近收件" },
  { key: "status", label: "状态" },
];

const PUBLIC_FREEMAIL_DOMAINS = new Set([
  "gmail.com",
  "googlemail.com",
  "outlook.com",
  "hotmail.com",
  "live.com",
  "msn.com",
  "outlook.jp",
  "hotmail.co.uk",
  "hotmail.fr",
  "live.cn",
  "qq.com",
  "foxmail.com",
  "163.com",
  "126.com",
  "yeah.net",
  "sina.com",
  "sina.cn",
  "sohu.com",
  "aliyun.com",
  "139.com",
  "189.cn",
  "88.com",
  "21cn.com",
  "yahoo.com",
  "yahoo.co.jp",
  "yahoo.co.uk",
  "aol.com",
  "icloud.com",
  "me.com",
  "mac.com",
  "mail.ru",
  "bk.ru",
  "inbox.ru",
  "list.ru",
  "rambler.ru",
  "yandex.com",
  "yandex.ru",
  "gmx.com",
  "gmx.de",
  "web.de",
  "mail.com",
  "zoho.com",
  "zoho.com.cn",
  "fastmail.com",
  "proton.me",
  "protonmail.com",
]);

function extractGenuineCatchAllSub(
  m: MailMessageSummary,
  activeAccEmail?: string | null,
): string | null {
  if (classifyFolderKind(m.folder) === "sent") return null;
  const sub = (m.catchAllRecipient || "").trim();
  const owner = (m.accountEmail || "").trim().toLowerCase();
  if (!sub || !sub.includes("@") || !owner || !owner.includes("@")) return null;
  const subLow = sub.toLowerCase();
  if (subLow === owner) return null;
  if (activeAccEmail && subLow === activeAccEmail.trim().toLowerCase()) {
    return null;
  }

  const [subLocal, subDom] = subLow.split("@");
  const [ownerLocal, ownerDom] = owner.split("@");
  if (!subLocal || !subDom || !ownerLocal || !ownerDom) return null;

  // 1. 同邮箱 +号别名子地址 (如 user+shop1@gmail.com) 或主 iCloud 邮箱接收的 Hide My Email 隐私别名
  if (subDom === ownerDom && subLocal.startsWith(`${ownerLocal}+`)) {
    return sub;
  }
  if (
    subDom === "icloud.com" &&
    (ownerDom === "icloud.com" || ownerDom === "me.com" || ownerDom === "mac.com")
  ) {
    return sub;
  }
  // 2. 排除大众公共免费邮箱域名（公共邮箱不支持 *@gmail.com 泛解析，通常为抄送或群发他人地址）
  if (PUBLIC_FREEMAIL_DOMAINS.has(subDom)) {
    return null;
  }
  // 3. 自有域名泛解析 (*@yourdomain.com 直收或 Cloudflare 路由转发至主号)
  return sub;
}

export const WorkspaceTab: React.FC<WorkspaceTabProps> = React.memo((props) => {
  const {
    accounts,
    groups,
    tags,
    proxies,
    hiddenColumns,
    statusFilterExternal,
    onClearExternalFilter,
    onToggleHiddenColumn,
    selectedAccountId,
    onSelectAccount,
    messages,
    selectedMessageDetail,
    onSelectMessage,
    messageQuery,
    onMessageQueryChange,
    onToast,
  } = props;

  const dialog = useDialog();
  const currentLocale = useLocale();
  const fontMetrics = useMemo(
    () => computeFontMetrics(props.fontSize),
    [props.fontSize],
  );

  const activeAccount = useMemo(
    () => accounts.find((a) => a.accountId === selectedAccountId) ?? null,
    [accounts, selectedAccountId],
  );

  // 可持久化三向分栏尺寸与侧栏收起状态（根据当前字号自动保底最小宽度）
  const [sidebarCollapsed, setSidebarCollapsed] = useState<boolean>(
    () => localStorage.getItem("md.sidebarCollapsed") === "1",
  );
  const toggleSidebarCollapsed = (next: boolean) => {
    setSidebarCollapsed(next);
    try {
      localStorage.setItem("md.sidebarCollapsed", next ? "1" : "0");
    } catch {
      // ignore
    }
  };
  const [sidebarWidth, setSidebarWidth] = useState<number>(() =>
    Number(localStorage.getItem("md.sidebarW") || 220),
  );
  const [topPaneRatio, setTopPaneRatio] = useState<number>(() =>
    Number(localStorage.getItem("md.topRatio") || 46),
  );
  const [mailListWidth, setMailListWidth] = useState<number>(() =>
    Number(localStorage.getItem("md.mailListW") || 320),
  );
  const workspaceRootRef = useRef<HTMLDivElement | null>(null);
  const [workspaceWidth, setWorkspaceWidth] = useState<number>(0);

  useLayoutEffect(() => {
    const rootEl = workspaceRootRef.current;
    if (!rootEl) return;
    const syncWidth = () => {
      const nextW = rootEl.clientWidth;
      if (nextW > 0) {
        setWorkspaceWidth((prev) => (prev === nextW ? prev : nextW));
      }
    };
    syncWidth();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => syncWidth());
    ro.observe(rootEl);
    return () => ro.disconnect();
  }, []);

  const rawSidebarWidth = Math.max(sidebarWidth, fontMetrics.minSidebarWidth);
  const rawMailListWidth = Math.max(
    mailListWidth,
    fontMetrics.minMailListWidth,
  );

  // 窗口缩小时动态钳制侧栏与邮件列表宽度，确保 总宽 - clampedSidebarW - clampedMailListW >= 300px（预留分隔条后右侧阅读器净宽 >= 300px）
  const { clampedSidebarW, clampedMailListW } = useMemo(() => {
    const MIN_READER_W = 300;
    if (workspaceWidth <= 0) {
      return {
        clampedSidebarW: rawSidebarWidth,
        clampedMailListW: rawMailListWidth,
      };
    }
    const resizerPad = sidebarCollapsed ? 6 : 12;
    const maxBudget = Math.max(
      160,
      workspaceWidth - MIN_READER_W - resizerPad,
    );
    if (sidebarCollapsed) {
      return {
        clampedSidebarW: rawSidebarWidth,
        clampedMailListW: Math.max(120, Math.min(rawMailListWidth, maxBudget)),
      };
    }
    if (rawSidebarWidth + rawMailListWidth <= maxBudget) {
      return {
        clampedSidebarW: rawSidebarWidth,
        clampedMailListW: rawMailListWidth,
      };
    }
    const minSideFloor = Math.min(136, Math.floor(maxBudget * 0.36));
    const minMailFloor = Math.min(176, Math.max(80, maxBudget - minSideFloor));
    let nextMailW = Math.max(
      minMailFloor,
      Math.min(
        rawMailListWidth,
        maxBudget - Math.min(rawSidebarWidth, fontMetrics.minSidebarWidth),
      ),
    );
    let nextSideW = Math.min(rawSidebarWidth, maxBudget - nextMailW);
    if (nextSideW < minSideFloor) {
      nextSideW = minSideFloor;
      nextMailW = Math.max(80, maxBudget - nextSideW);
    }
    if (nextSideW + nextMailW > maxBudget) {
      const ratio =
        maxBudget / Math.max(1, rawSidebarWidth + rawMailListWidth);
      nextSideW = Math.max(80, Math.floor(rawSidebarWidth * ratio));
      nextMailW = Math.max(80, maxBudget - nextSideW);
    }
    return {
      clampedSidebarW: nextSideW,
      clampedMailListW: nextMailW,
    };
  }, [
    workspaceWidth,
    sidebarCollapsed,
    rawSidebarWidth,
    rawMailListWidth,
    fontMetrics.minSidebarWidth,
  ]);

  const effectiveSidebarWidth = clampedSidebarW;
  const effectiveMailListWidth = clampedMailListW;
  const [activeDrag, setActiveDrag] = useState<
    "sidebar" | "vertical" | "maillist" | null
  >(null);
  const rightColumnRef = useRef<HTMLDivElement | null>(null);
  const accountPaneRef = useRef<HTMLDivElement | null>(null);
  const mailPaneRef = useRef<HTMLDivElement | null>(null);
  const readerPaneRef = useRef<HTMLDivElement | null>(null);
  const keyboardZoneRef = useRef<"accounts" | "mails">("accounts");
  const lastAccountNavAtRef = useRef<number>(0);
  const accountKeyHandlerRef = useRef<
    (e: KeyboardEvent | React.KeyboardEvent, fromContainer: boolean) => boolean
  >(() => false);

  const [selectedGroupFilter, setSelectedGroupFilter] = useState<
    "all" | "ungrouped" | number
  >("all");
  const [statusNavOpen, setStatusNavOpen] = useState<boolean>(true);
  const [checkedIds, setCheckedIds] = useState<Set<number>>(new Set());
  const [accountSearch, setAccountSearch] = useState("");
  const [tagFilter, setTagFilter] = useState<number | "all">("all");
  const [statusFilter, setStatusFilter] = useState<string>("all");
  const [moveTargetGroup, setMoveTargetGroup] = useState<string>("");
  const [batchTagValue, setBatchTagValue] = useState<string>("");
  const [batchProxyValue, setBatchProxyValue] = useState<string>("");
  const [batchIdleValue, setBatchIdleValue] = useState<string>("");
  const [accountSort, setAccountSort] = useState<{
    field: "default" | "email" | "provider" | "lastFetch" | "status";
    dir: "asc" | "desc";
  }>({ field: "default", dir: "asc" });
  const [showColumnMenu, setShowColumnMenu] = useState(false);
  const [copiedEmailId, setCopiedEmailId] = useState<number | null>(null);
  const copiedEmailTimerRef = useRef<number | null>(null);
  const [copiedCredKey, setCopiedCredKey] = useState<string | null>(null);
  const copiedCredTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copiedEmailTimerRef.current !== null) {
        window.clearTimeout(copiedEmailTimerRef.current);
        copiedEmailTimerRef.current = null;
      }
      if (copiedCredTimerRef.current !== null) {
        window.clearTimeout(copiedCredTimerRef.current);
        copiedCredTimerRef.current = null;
      }
    };
  }, []);

  const [ctxMenu, setCtxMenu] = useState<{
    x: number;
    y: number;
    account: EmailAccount;
  } | null>(null);
  const [ctxDiagOpen, setCtxDiagOpen] = useState(false);
  const ctxMenuRef = useRef<HTMLDivElement | null>(null);
  const [ctxMenuPos, setCtxMenuPos] = useState<{
    top: number;
    left: number;
  }>({ top: 10, left: 10 });

  const [groupCtxMenu, setGroupCtxMenu] = useState<{
    x: number;
    y: number;
    groupId: number | "all" | "ungrouped";
    label: string;
    accountIds: number[];
  } | null>(null);
  const groupCtxMenuRef = useRef<HTMLDivElement | null>(null);
  const [groupCtxMenuPos, setGroupCtxMenuPos] = useState<{
    top: number;
    left: number;
  }>({ top: 10, left: 10 });

  const [readerFindOpen, setReaderFindOpen] = useState(false);
  const [readerFindQuery, setReaderFindQuery] = useState("");

  const [draggingAccounts, setDraggingAccounts] = useState<{
    ids: number[];
    label: string;
    x: number;
    y: number;
    hoverGroup: string | null;
  } | null>(null);

  const [mailCtxMenu, setMailCtxMenu] = useState<{
    x: number;
    y: number;
    mail: MailMessageSummary;
  } | null>(null);
  const mailCtxMenuRef = useRef<HTMLDivElement | null>(null);
  const [mailCtxMenuPos, setMailCtxMenuPos] = useState<{
    top: number;
    left: number;
  }>({ top: 10, left: 10 });
  const [readerPluginMenuOpen, setReaderPluginMenuOpen] = useState(false);
  const lastCheckedIdxRef = useRef<number | null>(null);

  useEffect(() => {
    if (!readerPluginMenuOpen) return;
    const close = () => setReaderPluginMenuOpen(false);
    window.addEventListener("click", close);
    return () => window.removeEventListener("click", close);
  }, [readerPluginMenuOpen]);

  useLayoutEffect(() => {
    if (!ctxMenu) return;
    const clampMenu = () => {
      const el = ctxMenuRef.current;
      const w = el?.offsetWidth || Math.round(260 * fontMetrics.scale);
      const h = el?.offsetHeight || Math.round(270 * fontMetrics.scale);
      const pad = 10;
      const vw = window.innerWidth;
      const vh = window.innerHeight;

      let left = ctxMenu.x;
      if (left + w > vw - pad) {
        left = Math.max(
          pad,
          ctxMenu.x - w >= pad ? ctxMenu.x - w : vw - w - pad,
        );
      }
      let top = ctxMenu.y;
      if (top + h > vh - pad) {
        top = Math.max(
          pad,
          ctxMenu.y - h >= pad ? ctxMenu.y - h : vh - h - pad,
        );
      }
      setCtxMenuPos((prev) =>
        prev.top === top && prev.left === left ? prev : { top, left },
      );
    };
    clampMenu();
    const el = ctxMenuRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => clampMenu());
    ro.observe(el);
    return () => ro.disconnect();
  }, [ctxMenu, ctxDiagOpen, fontMetrics.scale]);

  useLayoutEffect(() => {
    if (!mailCtxMenu) return;
    const clampMailMenu = () => {
      const el = mailCtxMenuRef.current;
      const w = el?.offsetWidth || Math.round(248 * fontMetrics.scale);
      const h = el?.offsetHeight || Math.round(320 * fontMetrics.scale);
      const pad = 10;
      const vw = window.innerWidth;
      const vh = window.innerHeight;

      let left = mailCtxMenu.x;
      if (left + w > vw - pad) {
        left = Math.max(
          pad,
          mailCtxMenu.x - w >= pad ? mailCtxMenu.x - w : vw - w - pad,
        );
      }
      let top = mailCtxMenu.y;
      if (top + h > vh - pad) {
        top = Math.max(
          pad,
          mailCtxMenu.y - h >= pad ? mailCtxMenu.y - h : vh - h - pad,
        );
      }
      setMailCtxMenuPos((prev) =>
        prev.top === top && prev.left === left ? prev : { top, left },
      );
    };
    clampMailMenu();
    const el = mailCtxMenuRef.current;
    const ro =
      el && typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(() => clampMailMenu())
        : null;
    if (el && ro) ro.observe(el);
    window.addEventListener("resize", clampMailMenu);
    return () => {
      ro?.disconnect();
      window.removeEventListener("resize", clampMailMenu);
    };
  }, [mailCtxMenu, fontMetrics.scale]);

  useLayoutEffect(() => {
    if (!groupCtxMenu) return;
    const clampGroupMenu = () => {
      const el = groupCtxMenuRef.current;
      const w = el?.offsetWidth || Math.round(225 * fontMetrics.scale);
      const h = el?.offsetHeight || Math.round(285 * fontMetrics.scale);
      const pad = 10;
      const vw = window.innerWidth;
      const vh = window.innerHeight;

      let left = groupCtxMenu.x;
      if (left + w > vw - pad) {
        left = Math.max(
          pad,
          groupCtxMenu.x - w >= pad ? groupCtxMenu.x - w : vw - w - pad,
        );
      }
      let top = groupCtxMenu.y;
      if (top + h > vh - pad) {
        top = Math.max(
          pad,
          groupCtxMenu.y - h >= pad ? groupCtxMenu.y - h : vh - h - pad,
        );
      }
      setGroupCtxMenuPos((prev) =>
        prev.top === top && prev.left === left ? prev : { top, left },
      );
    };
    clampGroupMenu();
    const el = groupCtxMenuRef.current;
    const ro =
      el && typeof ResizeObserver !== "undefined"
        ? new ResizeObserver(() => clampGroupMenu())
        : null;
    if (el && ro) ro.observe(el);
    window.addEventListener("resize", clampGroupMenu);
    return () => {
      ro?.disconnect();
      window.removeEventListener("resize", clampGroupMenu);
    };
  }, [groupCtxMenu, fontMetrics.scale]);

  const [translatedCache, setTranslatedCache] = useState<{
    cacheKey: string;
    result: TranslatedMailResult;
  } | null>(null);
  const [showingTranslation, setShowingTranslation] = useState(false);
  const [translating, setTranslating] = useState(false);
  const translateSeqRef = useRef(0);
  const activeSelectedMessageId =
    selectedMessageDetail?.summary.messageId ?? null;
  useEffect(() => {
    translateSeqRef.current += 1;
    setTranslating(false);
  }, [activeSelectedMessageId]);
  // 默认小眼睛隐藏所有密码与 Refresh Token，支持全局显隐与单行独立小眼睛偷看
  const [showPlainSecrets, setShowPlainSecrets] = useState<boolean>(false);
  const [revealedRowIds, setRevealedRowIds] = useState<Set<number>>(
    () => new Set(),
  );
  const togglePlainSecrets = () => {
    // 无论切换到全局展开还是全局隐藏，均同步清空单行残留集合，杜绝单行状态污染后续切换
    setShowPlainSecrets((prev) => !prev);
    setRevealedRowIds(new Set());
  };
  const toggleRowSecret = (accountId: number) => {
    if (showPlainSecrets) {
      // 全局明文开启时，点击单行小眼睛仅隐藏当前点击的这一行，其余有凭据账号保持明文显示
      const others = new Set<number>();
      for (const a of accounts) {
        if (
          a.accountId != null &&
          a.accountId !== accountId &&
          Boolean(a.secret || a.refreshToken)
        ) {
          others.add(a.accountId);
        }
      }
      setRevealedRowIds(others);
      setShowPlainSecrets(false);
      return;
    }
    setRevealedRowIds((prev) => {
      const next = new Set(prev);
      if (next.has(accountId)) next.delete(accountId);
      else next.add(accountId);
      return next;
    });
  };

  const [mailViewFilter, setMailViewFilter] = useState<
    "all" | "otp" | "unread" | "junk" | "sent" | "starred"
  >("all");
  const [selectedCatchAllSub, setSelectedCatchAllSub] = useState<string>("");
  const [visitingScopeLinks, setVisitingScopeLinks] = useState<boolean>(false);
  const [mailBatchMode, setMailBatchMode] = useState<boolean>(false);
  const [checkedMailIds, setCheckedMailIds] = useState<Set<number>>(
    () => new Set(),
  );
  const lastCheckedMailIdxRef = useRef<number | null>(null);
  const [pendingDeleteMails, setPendingDeleteMails] = useState<{
    ids: number[];
    label?: string;
    skipTombstone?: boolean;
  } | null>(null);
  const [deletingMails, setDeletingMails] = useState<boolean>(false);

  useEffect(() => {
    lastCheckedIdxRef.current = null;
  }, [
    selectedGroupFilter,
    accountSearch,
    tagFilter,
    statusFilter,
    accountSort.field,
    accountSort.dir,
  ]);

  useEffect(() => {
    if (
      typeof selectedGroupFilter === "number" &&
      !groups.some((g) => g.groupId === selectedGroupFilter)
    ) {
      setSelectedGroupFilter("all");
    }
  }, [groups, selectedGroupFilter]);

  useEffect(() => {
    if (tagFilter !== "all" && !tags.some((t) => t.tagId === tagFilter)) {
      setTagFilter("all");
    }
  }, [tags, tagFilter]);

  useEffect(() => {
    const valid = new Set(
      accounts
        .map((a) => a.accountId)
        .filter((id): id is number => id != null),
    );
    setCheckedIds((prev) => {
      let diff = false;
      for (const id of prev) {
        if (!valid.has(id)) {
          diff = true;
          break;
        }
      }
      if (!diff) return prev;
      const next = new Set<number>();
      for (const id of prev) {
        if (valid.has(id)) next.add(id);
      }
      return next;
    });
  }, [accounts]);

  useEffect(() => {
    const valid = new Set(messages.map((m) => m.messageId));
    setCheckedMailIds((prev) => {
      let diff = false;
      for (const id of prev) {
        if (!valid.has(id)) {
          diff = true;
          break;
        }
      }
      if (!diff) return prev;
      const next = new Set<number>();
      for (const id of prev) {
        if (valid.has(id)) next.add(id);
      }
      return next;
    });
  }, [messages]);

  useEffect(() => {
    if (props.mailFilterExternal) {
      setMailViewFilter(props.mailFilterExternal);
      setSelectedCatchAllSub("");
      onClearExternalFilter();
    }
  }, [props.mailFilterExternal, onClearExternalFilter]);

  const otpCountInScope = useMemo(
    () =>
      messages.filter(
        (m) => m.matchedValues.length > 0 || (m.actionLinks?.length ?? 0) > 0,
      ).length,
    [messages],
  );
  const unreadCountInScope = useMemo(
    () => messages.filter((m) => !m.isRead).length,
    [messages],
  );
  const junkCountInScope = useMemo(
    () => messages.filter((m) => classifyFolderKind(m.folder) === "junk").length,
    [messages],
  );
  const sentCountInScope = useMemo(
    () => messages.filter((m) => classifyFolderKind(m.folder) === "sent").length,
    [messages],
  );
  const starredCountInScope = useMemo(
    () => messages.filter((m) => m.isStarred).length,
    [messages],
  );

  const baseFilteredMessages = useMemo(() => {
    if (mailViewFilter === "otp") {
      return messages.filter(
        (m) => m.matchedValues.length > 0 || (m.actionLinks?.length ?? 0) > 0,
      );
    }
    if (mailViewFilter === "unread") {
      return messages.filter((m) => !m.isRead);
    }
    if (mailViewFilter === "junk") {
      return messages.filter((m) => classifyFolderKind(m.folder) === "junk");
    }
    if (mailViewFilter === "sent") {
      return messages.filter((m) => classifyFolderKind(m.folder) === "sent");
    }
    if (mailViewFilter === "starred") {
      return messages.filter((m) => m.isStarred);
    }
    return messages;
  }, [messages, mailViewFilter]);

  // 泛解析域名邮箱（Catch-All *@domain.com / +号别名子号）独立子邮箱自动归集统计
  const catchAllSubBoxes = useMemo(() => {
    const counts = new Map<string, { display: string; count: number }>();
    for (const m of baseFilteredMessages) {
      const sub = extractGenuineCatchAllSub(m, activeAccount?.email);
      if (!sub) continue;
      const key = sub.toLowerCase();
      const prev = counts.get(key);
      if (prev) {
        prev.count += 1;
      } else {
        counts.set(key, { display: sub, count: 1 });
      }
    }
    return Array.from(counts.entries())
      .map(([key, v]) => ({ key, sub: v.display, count: v.count }))
      .sort(
        (a, b) =>
          b.count - a.count || NATURAL_COLLATOR.compare(a.sub, b.sub),
      );
  }, [baseFilteredMessages, activeAccount?.email]);

  const visibleMessages = useMemo(() => {
    if (!selectedCatchAllSub) return baseFilteredMessages;
    const target = selectedCatchAllSub.toLowerCase();
    return baseFilteredMessages.filter(
      (m) =>
        extractGenuineCatchAllSub(m, activeAccount?.email)?.toLowerCase() ===
        target,
    );
  }, [baseFilteredMessages, selectedCatchAllSub, activeAccount?.email]);

  useEffect(() => {
    setSelectedCatchAllSub("");
  }, [selectedAccountId]);

  // 切换邮件目录筛选、搜索词、当前邮箱账号或泛解析子号时：重置 Shift 连选锚点并剔除不在当前视图内的已勾选邮件，杜绝误删隐藏邮件
  useEffect(() => {
    lastCheckedMailIdxRef.current = null;
    const visibleIdSet = new Set(visibleMessages.map((m) => m.messageId));
    setCheckedMailIds((prev) => {
      if (prev.size === 0) return prev;
      let diff = false;
      const next = new Set<number>();
      for (const id of prev) {
        if (visibleIdSet.has(id)) {
          next.add(id);
        } else {
          diff = true;
        }
      }
      return diff ? next : prev;
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mailViewFilter, messageQuery, selectedAccountId, selectedCatchAllSub]);

  const uniqueActionLinksInScope = useMemo(() => {
    const set = new Set<string>();
    for (const m of visibleMessages) {
      for (const link of m.actionLinks ?? []) {
        if (/^https?:\/\//i.test(link)) {
          set.add(link.trim());
        }
      }
    }
    return Array.from(set);
  }, [visibleMessages]);

  const checkedVisibleMailIds = useMemo(
    () =>
      checkedMailIds.size === 0
        ? []
        : visibleMessages
            .map((m) => m.messageId)
            .filter((id) => checkedMailIds.has(id)),
    [visibleMessages, checkedMailIds],
  );
  const allVisibleMailsChecked =
    visibleMessages.length > 0 &&
    checkedVisibleMailIds.length === visibleMessages.length;
  const someVisibleMailsChecked =
    checkedVisibleMailIds.length > 0 &&
    checkedVisibleMailIds.length < visibleMessages.length;

  const toggleAllVisibleMails = () => {
    const next = new Set(checkedMailIds);
    if (allVisibleMailsChecked) {
      for (const m of visibleMessages) next.delete(m.messageId);
    } else {
      for (const m of visibleMessages) next.add(m.messageId);
    }
    setCheckedMailIds(next);
  };

  const toggleOneMailCheck = (
    messageId: number,
    rowIdx?: number,
    shiftKey: boolean = false,
  ) => {
    const next = new Set(checkedMailIds);
    const shouldCheck = !next.has(messageId);
    if (
      shiftKey &&
      rowIdx !== undefined &&
      lastCheckedMailIdxRef.current !== null &&
      lastCheckedMailIdxRef.current !== rowIdx
    ) {
      const start = Math.min(lastCheckedMailIdxRef.current, rowIdx);
      const end = Math.max(lastCheckedMailIdxRef.current, rowIdx);
      for (let i = start; i <= end; i++) {
        const mid = visibleMessages[i]?.messageId;
        if (mid != null) {
          if (shouldCheck) next.add(mid);
          else next.delete(mid);
        }
      }
    } else {
      if (shouldCheck) next.add(messageId);
      else next.delete(messageId);
    }
    if (rowIdx !== undefined) {
      lastCheckedMailIdxRef.current = rowIdx;
    }
    setCheckedMailIds(next);
  };

  const openMailDeleteModal = (
    ids: number[],
    label?: string,
    skipTombstone: boolean = false,
  ) => {
    if (!props.onDeleteMessages || ids.length === 0) return;
    setPendingDeleteMails({ ids, label, skipTombstone });
  };

  const executePendingMailDelete = async (
    deleteRemote: boolean,
    skipTombstone: boolean = false,
  ) => {
    if (!pendingDeleteMails || !props.onDeleteMessages) return;
    const targetIds = pendingDeleteMails.ids;
    setDeletingMails(true);
    try {
      await props.onDeleteMessages(targetIds, deleteRemote, skipTombstone);
      setCheckedMailIds((prev) => {
        if (prev.size === 0) return prev;
        const next = new Set(prev);
        for (const id of targetIds) next.delete(id);
        return next;
      });
      setPendingDeleteMails(null);
    } finally {
      setDeletingMails(false);
    }
  };

  const handleEditMessageNote = async (mail: MailMessageSummary) => {
    if (!props.onUpdateMessageNote) return;
    const res = await dialog.prompt({
      title: `设置邮件备注 · ${mail.subject || "（无主题）"}`,
      defaultValue: mail.note ?? "",
      placeholder: "输入备注标记（例如：已核验 / 高优订单，留空保存可清除）",
      confirmLabel: "保存备注",
    });
    if (res !== null) {
      await props.onUpdateMessageNote(mail.messageId, res.value.trim());
    }
  };

  const handlePrintMailById = async (messageId: number) => {
    try {
      if (
        selectedMessageDetail &&
        selectedMessageDetail.summary.messageId === messageId
      ) {
        printEmailDetailToPdf(selectedMessageDetail, activeTranslation);
        return;
      }
      const detail = await api.getMessageDetail(
        messageId,
        props.settings.autoLoadImages,
      );
      if (detail) {
        printEmailDetailToPdf(detail, null);
      }
    } catch (e) {
      onToast(`打印准备失败：${String(e)}`);
    }
  };

  const handleCopyDirectApiCodeUrl = async (opts: {
    email?: string;
    catchAllSub?: string;
  }) => {
    try {
      const st = await api.getLocalApiStatus();
      const qs = new URLSearchParams();
      if (opts.email) qs.set("email", opts.email);
      if (opts.catchAllSub) qs.set("to", opts.catchAllSub);
      qs.set("refresh", "1");
      qs.set("token", st.token);
      const url = `${st.baseUrl}/api/v1/code?${qs.toString()}`;
      await api.writeClipboardText(url, true);
      if (st.running) {
        onToast(
          opts.catchAllSub
            ? `🔗 已复制泛解析子号 [${opts.catchAllSub}] 取码 API 直链`
            : `🔗 已复制 [${opts.email}] 专属取码 API 直链`,
        );
      } else {
        onToast(
          "🔗 已复制取码 API 直链（提示：请先在「设置 → 本地 API」开启服务开关）",
        );
      }
    } catch (e) {
      onToast(`生成 API 直链失败：${String(e)}`);
    }
  };

  const handleSilentVisitSingleLink = async (url: string) => {
    try {
      onToast("⚡ 正在后台静默请求激活链接…");
      const out = await api.batchVisitActionLinks([url], true);
      const first = out.items[0];
      if (first?.ok) {
        onToast(`✅ 静默激活成功（HTTP ${first.statusCode}）`);
      } else {
        onToast(`静默请求返回：${first?.detail || "未成功"}`);
      }
    } catch (e) {
      onToast(`静默请求失败：${String(e)}`);
    }
  };

  const handleBatchVisitScopeLinks = async () => {
    if (uniqueActionLinksInScope.length === 0 || visitingScopeLinks) return;
    const ok = await dialog.confirm({
      title: "批量静默请求验证 / 激活链接",
      message: `即将对当前邮件列表提取到的 ${uniqueActionLinksInScope.length} 条验证/激活链接执行后台静默 HTTP GET 请求（已开启代理池时自动轮换代理 IP，并自动拦截私网地址）。是否立即执行？`,
      confirmLabel: "立即批量激活",
    });
    if (!ok) return;
    setVisitingScopeLinks(true);
    try {
      const out = await api.batchVisitActionLinks(
        uniqueActionLinksInScope,
        true,
      );
      onToast(
        out.failed > 0
          ? `⚡ 批量静默激活完成：成功 ${out.succeeded} / ${out.total}，失败 ${out.failed}`
          : `⚡ 批量静默激活完成：成功 ${out.succeeded} / ${out.total}`,
      );
    } catch (e) {
      onToast(`批量静默激活异常：${String(e)}`);
    } finally {
      setVisitingScopeLinks(false);
    }
  };

  const mailListParentRef = useRef<HTMLDivElement | null>(null);
  const mailVirtualizer = useVirtualizer({
    count: visibleMessages.length,
    getScrollElement: () => mailListParentRef.current,
    getItemKey: (index) => visibleMessages[index]?.messageId ?? index,
    estimateSize: () => fontMetrics.mailCardEstimateHeight,
    measureElement: (el) => (el as HTMLElement).offsetHeight,
    overscan: 10,
  });

  const mailItemResizeObserverRef = useRef<ResizeObserver | null>(null);
  const observedMailElsRef = useRef<Set<HTMLElement>>(new Set());

  useEffect(() => {
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver((entries) => {
      for (const entry of entries) {
        const target = entry.target as HTMLElement;
        if (!target.isConnected) {
          ro.unobserve(target);
          observedMailElsRef.current.delete(target);
          continue;
        }
        mailVirtualizer.measureElement(target);
      }
    });
    mailItemResizeObserverRef.current = ro;
    for (const el of observedMailElsRef.current) {
      if (el.isConnected) {
        ro.observe(el);
      } else {
        observedMailElsRef.current.delete(el);
      }
    }
    return () => {
      ro.disconnect();
      mailItemResizeObserverRef.current = null;
    };
  }, [mailVirtualizer]);

  const measureMailRowRef = useCallback(
    (el: HTMLDivElement | null) => {
      mailVirtualizer.measureElement(el);
      if (!el) return;
      for (const prev of observedMailElsRef.current) {
        if (!prev.isConnected) {
          mailItemResizeObserverRef.current?.unobserve(prev);
          observedMailElsRef.current.delete(prev);
        }
      }
      if (!observedMailElsRef.current.has(el)) {
        observedMailElsRef.current.add(el);
        mailItemResizeObserverRef.current?.observe(el);
      }
    },
    [mailVirtualizer],
  );

  useEffect(() => {
    mailVirtualizer.measure();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    fontMetrics.mailCardEstimateHeight,
    effectiveMailListWidth,
    selectedAccountId === null,
    mailBatchMode,
    currentLocale,
  ]);

  const lastScrolledMsgIdRef = useRef<number | null>(null);
  useEffect(() => {
    const targetId = props.selectedMessageId;
    if (targetId == null) {
      lastScrolledMsgIdRef.current = null;
      return;
    }
    if (lastScrolledMsgIdRef.current === targetId) return;
    const idx = visibleMessages.findIndex((m) => m.messageId === targetId);
    if (idx >= 0) {
      lastScrolledMsgIdRef.current = targetId;
      mailVirtualizer.scrollToIndex(idx, { align: "auto" });
    }
  }, [props.selectedMessageId, visibleMessages, mailVirtualizer]);

  // Superhuman 风格全键盘极速流 (账号列表 ↑/↓/Space/Enter/Ctrl+C + 邮件列表 F5 单刷、J/K/↑/↓ 翻信、C 复制验证码、S 星标、U 未读、R 回复、F 转发)
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      if (document.documentElement.getAttribute("data-app-locked") === "1") {
        return;
      }
      // 当前处于「工作台概览」页时后台常驻的 WorkspaceTab 不抢占任何键盘输入
      if (props.isActive === false) return;
      if (e.key === "F5" && !e.ctrlKey && !e.metaKey && !e.altKey) {
        if (document.querySelector(".md-modal-backdrop")) return;
        e.preventDefault();
        if (selectedAccountId != null && props.onQuickFetchAccount) {
          props.onQuickFetchAccount(selectedAccountId);
        } else {
          props.onFetchAccounts(
            selectedAccountId != null ? [selectedAccountId] : [],
          );
        }
        return;
      }
      // 当焦点位于账号表面板（或无弹窗、不在输入控件且不在邮件列表/阅读器面板内）时优先响应账号表键盘流
      if (accountKeyHandlerRef.current(e, false)) {
        return;
      }
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const target = e.target as HTMLElement | null;
      if (target) {
        const tag = target.tagName;
        if (
          tag === "INPUT" ||
          tag === "TEXTAREA" ||
          tag === "SELECT" ||
          target.isContentEditable
        ) {
          return;
        }
      }
      // 若页面上有打开的遮罩弹窗则不抢占键盘
      if (document.querySelector(".md-modal-backdrop")) return;

      const k = e.key.toLowerCase();
      if (k === "j" || e.key === "ArrowDown") {
        if (visibleMessages.length === 0) return;
        e.preventDefault();
        const curId =
          props.selectedMessageId ?? selectedMessageDetail?.summary.messageId;
        const curIdx = visibleMessages.findIndex((m) => m.messageId === curId);
        const nextIdx =
          curIdx < 0 ? 0 : Math.min(visibleMessages.length - 1, curIdx + 1);
        const nextMsg = visibleMessages[nextIdx];
        if (nextMsg && nextMsg.messageId !== curId) {
          lastScrolledMsgIdRef.current = nextMsg.messageId;
          onSelectMessage(nextMsg.messageId);
          mailVirtualizer.scrollToIndex(nextIdx, { align: "auto" });
        }
      } else if (k === "k" || e.key === "ArrowUp") {
        if (visibleMessages.length === 0) return;
        e.preventDefault();
        const curId =
          props.selectedMessageId ?? selectedMessageDetail?.summary.messageId;
        const curIdx = visibleMessages.findIndex((m) => m.messageId === curId);
        const prevIdx = curIdx <= 0 ? 0 : curIdx - 1;
        const prevMsg = visibleMessages[prevIdx];
        if (prevMsg && prevMsg.messageId !== curId) {
          lastScrolledMsgIdRef.current = prevMsg.messageId;
          onSelectMessage(prevMsg.messageId);
          mailVirtualizer.scrollToIndex(prevIdx, { align: "auto" });
        }
      } else if (k === "c" && selectedMessageDetail) {
        const firstCode = selectedMessageDetail.summary.matchedValues[0];
        const firstLink = selectedMessageDetail.summary.actionLinks?.[0];
        if (firstCode) {
          e.preventDefault();
          api
            .writeClipboardText(firstCode, true)
            .then(() => onToast(`⚡ 已复制验证码 ${firstCode}`))
            .catch(() => {});
        } else if (firstLink) {
          e.preventDefault();
          api
            .writeClipboardText(firstLink, false)
            .then(() => onToast("🔗 已复制验证 / 激活链接"))
            .catch(() => {});
        }
      } else if (k === "s" && selectedMessageDetail) {
        e.preventDefault();
        props.onToggleMessageStar(
          selectedMessageDetail.summary.messageId,
          !selectedMessageDetail.summary.isStarred,
        );
      } else if (k === "u" && selectedMessageDetail) {
        e.preventDefault();
        props.onToggleMessageRead(
          selectedMessageDetail.summary.messageId,
          !selectedMessageDetail.summary.isRead,
        );
      } else if (k === "r" && selectedMessageDetail) {
        e.preventDefault();
        props.onReplyMessage(selectedMessageDetail);
      } else if (k === "f" && selectedMessageDetail) {
        e.preventDefault();
        props.onForwardMessage(selectedMessageDetail);
      } else if (
        (e.key === "Delete" || e.key === "Backspace") &&
        props.onDeleteMessages
      ) {
        const activeEl = document.activeElement as HTMLElement | null;
        if (
          keyboardZoneRef.current === "accounts" ||
          Boolean(activeEl && accountPaneRef.current?.contains(activeEl))
        ) {
          return;
        }
        if (checkedVisibleMailIds.length > 0) {
          e.preventDefault();
          openMailDeleteModal(
            checkedVisibleMailIds,
            `已勾选的 ${checkedVisibleMailIds.length} 封邮件`,
          );
        } else {
          const fallbackTargetId =
            selectedMessageDetail?.summary.messageId ?? props.selectedMessageId;
          if (fallbackTargetId != null) {
            e.preventDefault();
            const fallbackSummary =
              selectedMessageDetail?.summary.messageId === fallbackTargetId
                ? selectedMessageDetail.summary
                : visibleMessages.find((m) => m.messageId === fallbackTargetId);
            openMailDeleteModal(
              [fallbackTargetId],
              fallbackSummary?.subject || "（无主题）",
            );
          }
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [
    visibleMessages,
    selectedMessageDetail,
    onSelectMessage,
    onToast,
    mailVirtualizer,
    props,
  ]);

  // 分栏拖拽处理（随当前字号与容器宽度自动伸缩上下限，严格保底右侧阅读器 >= 300px）
  useEffect(() => {
    if (!activeDrag) return;
    const onMove = (e: MouseEvent) => {
      if (activeDrag === "sidebar") {
        const rootRect = workspaceRootRef.current?.getBoundingClientRect();
        const leftEdge = rootRect ? rootRect.left : Math.round(66 * fontMetrics.scale);
        const totalW = rootRect ? rootRect.width : window.innerWidth - leftEdge;
        const dynamicCap = Math.max(
          fontMetrics.minSidebarWidth,
          totalW - 300 - 12 - Math.min(rawMailListWidth, fontMetrics.minMailListWidth),
        );
        const maxSide = Math.min(
          Math.round(390 * fontMetrics.scale),
          dynamicCap,
        );
        const next = Math.min(
          maxSide,
          Math.max(fontMetrics.minSidebarWidth, e.clientX - leftEdge),
        );
        setSidebarWidth(next);
        localStorage.setItem("md.sidebarW", String(next));
      } else if (activeDrag === "vertical" && rightColumnRef.current) {
        const rect = rightColumnRef.current.getBoundingClientRect();
        const pct = ((e.clientY - rect.top) / rect.height) * 100;
        const clamped = Math.min(76, Math.max(24, pct));
        setTopPaneRatio(clamped);
        localStorage.setItem("md.topRatio", String(Math.round(clamped)));
      } else if (activeDrag === "maillist" && rightColumnRef.current) {
        const rect = rightColumnRef.current.getBoundingClientRect();
        const minReaderW = Math.max(
          300,
          Math.round(280 * Math.min(1.18, fontMetrics.scale)),
        );
        const hardLimit = Math.max(
          160,
          rect.width - minReaderW - 6,
        );
        const minMailFloor = Math.min(fontMetrics.minMailListWidth, hardLimit);
        const maxMailW = Math.min(
          Math.round(580 * fontMetrics.scale),
          hardLimit,
        );
        const next = Math.min(
          maxMailW,
          Math.max(minMailFloor, e.clientX - rect.left),
        );
        setMailListWidth(next);
        localStorage.setItem("md.mailListW", String(next));
      }
    };
    const onUp = () => setActiveDrag(null);
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, [activeDrag, fontMetrics, rawMailListWidth]);

  useEffect(() => {
    if (statusFilterExternal) {
      const normalized = statusFilterExternal.trim();
      if (normalized) {
        setSelectedGroupFilter("all");
        setTagFilter("all");
        setAccountSearch("");
        setStatusFilter(normalized === "abnormal-zero" ? "abnormal" : normalized);
      }
      onClearExternalFilter();
    }
  }, [statusFilterExternal, onClearExternalFilter]);

  useEffect(() => {
    setShowingTranslation(false);
    setTranslatedCache(null);
  }, [selectedMessageDetail?.summary.messageId]);

  useEffect(() => {
    const close = () => {
      setCtxMenu(null);
      setMailCtxMenu(null);
      setGroupCtxMenu(null);
      setShowColumnMenu(false);
      setReaderPluginMenuOpen(false);
    };
    const onIframePointerDown = () => {
      keyboardZoneRef.current = "mails";
      close();
    };
    const onAppLocked = () => {
      close();
      setDraggingAccounts(null);
    };
    window.addEventListener("click", close);
    window.addEventListener("maildesk-iframe-pointerdown", onIframePointerDown);
    window.addEventListener("maildesk-app-locked", onAppLocked);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener(
        "maildesk-iframe-pointerdown",
        onIframePointerDown,
      );
      window.removeEventListener("maildesk-app-locked", onAppLocked);
    };
  }, []);

  // 任一右键菜单或浮层展开时，在捕获阶段拦截 Escape 键立即收起，防止穿透关闭上级浮层
  useEffect(() => {
    if (
      !ctxMenu &&
      !mailCtxMenu &&
      !groupCtxMenu &&
      !showColumnMenu &&
      !readerPluginMenuOpen
    ) {
      return;
    }
    const onKeyDownCapture = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      setCtxMenu(null);
      setMailCtxMenu(null);
      setGroupCtxMenu(null);
      setShowColumnMenu(false);
      setReaderPluginMenuOpen(false);
    };
    window.addEventListener("keydown", onKeyDownCapture, true);
    return () => {
      window.removeEventListener("keydown", onKeyDownCapture, true);
    };
  }, [
    ctxMenu,
    mailCtxMenu,
    groupCtxMenu,
    showColumnMenu,
    readerPluginMenuOpen,
  ]);

  useEffect(() => {
    if (!readerFindOpen) return;
    const onWinEsc = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.isComposing || e.keyCode === 229) return;
      if (e.key !== "Escape") return;
      if (props.isActive === false) return;
      if (document.documentElement.getAttribute("data-app-locked") === "1") {
        return;
      }
      if (document.querySelector(".md-modal-backdrop")) return;
      e.preventDefault();
      setReaderFindOpen(false);
      setReaderFindQuery("");
    };
    window.addEventListener("keydown", onWinEsc);
    return () => window.removeEventListener("keydown", onWinEsc);
  }, [readerFindOpen, props.isActive]);

  const descendantMap = useMemo(() => {
    const children = new Map<number | null, number[]>();
    for (const g of groups) {
      if (g.groupId != null) {
        const list = children.get(g.parentId) ?? [];
        list.push(g.groupId);
        children.set(g.parentId, list);
      }
    }
    const map = new Map<number, Set<number>>();
    for (const g of groups) {
      if (g.groupId == null) continue;
      const set = new Set<number>([g.groupId]);
      const queue = [...(children.get(g.groupId) ?? [])];
      while (queue.length > 0) {
        const cur = queue.pop()!;
        set.add(cur);
        queue.push(...(children.get(cur) ?? []));
      }
      map.set(g.groupId, set);
    }
    return map;
  }, [groups]);

  const toggleAccountSort = (
    field: "email" | "provider" | "lastFetch" | "status",
  ) => {
    const preferDescFirst = field === "lastFetch" || field === "status";
    setAccountSort((prev) => {
      if (prev.field !== field) {
        return { field, dir: preferDescFirst ? "desc" : "asc" };
      }
      if (preferDescFirst) {
        return prev.dir === "desc"
          ? { field, dir: "asc" }
          : { field: "default", dir: "asc" };
      }
      return prev.dir === "asc"
        ? { field, dir: "desc" }
        : { field: "default", dir: "asc" };
    });
  };

  const renderSortIcon = (
    field: "email" | "provider" | "lastFetch" | "status",
  ) => {
    if (accountSort.field !== field) {
      return (
        <ArrowUpDown className="h-3 w-3 shrink-0 opacity-35 group-hover/th:opacity-80 transition-opacity" />
      );
    }
    return accountSort.dir === "asc" ? (
      <ArrowUp className="md-text-accent h-3 w-3 shrink-0" />
    ) : (
      <ArrowDown className="md-text-accent h-3 w-3 shrink-0" />
    );
  };

  const filteredAccounts = useMemo(() => {
    const q = accountSearch.trim().toLowerCase();
    const base = accounts.filter((acc) => {
      if (selectedGroupFilter === "ungrouped" && acc.groupId != null) {
        return false;
      }
      if (typeof selectedGroupFilter === "number") {
        const allowed = descendantMap.get(selectedGroupFilter);
        if (!acc.groupId || !allowed?.has(acc.groupId)) return false;
      }
      if (tagFilter !== "all") {
        if (!acc.tags.some((t) => t.tagId === tagFilter)) return false;
      }
      if (statusFilter === "abnormal") {
        if (
          acc.status === "success" ||
          acc.status === "disconnected" ||
          acc.status === "connecting"
        )
          return false;
      } else if (statusFilter === "blocked_rate") {
        if (acc.status !== "blocked" && acc.status !== "rate_limited") {
          return false;
        }
      } else if (statusFilter === "net_timeout") {
        if (
          acc.status !== "timeout" &&
          acc.status !== "network_error" &&
          acc.status !== "config_error" &&
          acc.status !== "unknown_error"
        ) {
          return false;
        }
      } else if (statusFilter === "pending") {
        if (
          acc.status !== "disconnected" &&
          acc.status !== "connecting" &&
          acc.status !== "cancelled"
        ) {
          return false;
        }
      } else if (statusFilter === "disconnected") {
        if (acc.status !== "disconnected" && acc.status !== "cancelled") {
          return false;
        }
      } else if (statusFilter !== "all" && acc.status !== statusFilter) {
        return false;
      }
      if (q) {
        const tagText = acc.tags.map((t) => t.name).join(" ");
        const hay = `${acc.email} ${acc.provider} ${acc.statusLabel} ${acc.host} ${acc.note ?? ""} ${tagText}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });

    if (accountSort.field === "default") {
      return base;
    }

    const statusWeight = (st: EmailAccount["status"]): number => {
      if (
        st !== "success" &&
        st !== "disconnected" &&
        st !== "connecting"
      ) {
        return 4; // 异常账号最优先
      }
      if (st === "connecting") return 3;
      if (st === "success") return 2;
      return 1;
    };

    const sign = accountSort.dir === "asc" ? 1 : -1;
    return [...base].sort((a, b) => {
      switch (accountSort.field) {
        case "email":
          return NATURAL_COLLATOR.compare(a.email, b.email) * sign;
        case "provider":
          return (
            (NATURAL_COLLATOR.compare(a.provider || "", b.provider || "") ||
              NATURAL_COLLATOR.compare(a.email, b.email)) * sign
          );
        case "lastFetch": {
          const ta = a.lastFetchAt || "";
          const tb = b.lastFetchAt || "";
          if (ta === tb) return NATURAL_COLLATOR.compare(a.email, b.email);
          return (ta > tb ? 1 : -1) * sign;
        }
        case "status": {
          const wa = statusWeight(a.status);
          const wb = statusWeight(b.status);
          if (wa !== wb) return (wa - wb) * sign;
          return NATURAL_COLLATOR.compare(a.email, b.email);
        }
        default:
          return 0;
      }
    });
  }, [
    accounts,
    selectedGroupFilter,
    descendantMap,
    tagFilter,
    statusFilter,
    accountSearch,
    accountSort,
  ]);

  const abnormalAccountIds = useMemo(
    () =>
      accounts
        .filter(
          (a) =>
            a.accountId != null &&
            a.status !== "success" &&
            a.status !== "disconnected" &&
            a.status !== "connecting",
        )
        .map((a) => a.accountId!),
    [accounts],
  );

  const checkedList = useMemo(
    () =>
      checkedIds.size === 0
        ? []
        : filteredAccounts
            .map((a) => a.accountId!)
            .filter((id) => id != null && checkedIds.has(id)),
    [filteredAccounts, checkedIds],
  );
  const checkedVisibleSet = useMemo(() => new Set(checkedList), [checkedList]);
  const hiddenCheckedAccountCount = Math.max(
    0,
    checkedIds.size - checkedList.length,
  );

  const allFilteredChecked =
    filteredAccounts.length > 0 && checkedList.length === filteredAccounts.length;
  const someFilteredChecked =
    checkedList.length > 0 && checkedList.length < filteredAccounts.length;

  const toggleAllChecks = () => {
    const next = new Set(checkedIds);
    if (allFilteredChecked) {
      for (const a of filteredAccounts) {
        if (a.accountId != null) next.delete(a.accountId);
      }
    } else {
      for (const a of filteredAccounts) {
        if (a.accountId != null) next.add(a.accountId);
      }
    }
    setCheckedIds(next);
  };

  const toggleOneCheck = (
    id: number,
    rowIdx?: number,
    shiftKey: boolean = false,
  ) => {
    const next = new Set(checkedIds);
    const shouldCheck = !next.has(id);
    if (
      shiftKey &&
      rowIdx !== undefined &&
      lastCheckedIdxRef.current !== null &&
      lastCheckedIdxRef.current !== rowIdx
    ) {
      const start = Math.min(lastCheckedIdxRef.current, rowIdx);
      const end = Math.max(lastCheckedIdxRef.current, rowIdx);
      for (let i = start; i <= end; i++) {
        const aid = filteredAccounts[i]?.accountId;
        if (aid != null) {
          if (shouldCheck) next.add(aid);
          else next.delete(aid);
        }
      }
    } else {
      if (shouldCheck) next.add(id);
      else next.delete(id);
    }
    if (rowIdx !== undefined) {
      lastCheckedIdxRef.current = rowIdx;
    }
    setCheckedIds(next);
  };

  const handleEditAccountNote = async (acc: EmailAccount) => {
    if (!acc.accountId || !props.onUpdateAccountNote) return;
    const res = await dialog.prompt({
      title: `编辑账号备注 · ${acc.email}`,
      defaultValue: acc.note ?? "",
      placeholder: "例如：主力号 / 已绑 ChatGPT / 2027到期（留空保存可清空备注）",
      confirmLabel: "保存备注",
    });
    if (res !== null) {
      props.onUpdateAccountNote(acc.accountId, res.value.trim());
    }
  };

  const tableParentRef = useRef<HTMLDivElement | null>(null);
  const rowVirtualizer = useVirtualizer({
    count: filteredAccounts.length,
    getScrollElement: () => tableParentRef.current,
    getItemKey: (index) => filteredAccounts[index]?.accountId ?? index,
    estimateSize: () => fontMetrics.accountRowHeight,
    overscan: 14,
  });
  const accountVirtualizer = rowVirtualizer;

  useEffect(() => {
    rowVirtualizer.measure();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [fontMetrics.accountRowHeight]);

  useEffect(() => {
    if (props.externalCheckedIds && props.externalCheckedIds.length > 0) {
      setCheckedIds(new Set(props.externalCheckedIds));
      props.onConsumeExternalCheckedIds?.();
    }
  }, [props.externalCheckedIds]);

  const copyText = async (
    val: string,
    label: string,
    sensitive: boolean = false,
  ) => {
    try {
      await api.writeClipboardText(val, sensitive);
      const burnSec = props.settings.clipboardBurnSeconds ?? 0;
      if (sensitive && burnSec > 0) {
        onToast(`${label}已复制（${burnSec}s 后自动清空剪贴板）`);
      } else {
        onToast(`${label}已复制`);
      }
    } catch {
      onToast("复制失败");
    }
  };

  const triggerCopyAccountEmail = (acc: EmailAccount) => {
    copyText(acc.email, "邮箱地址");
    if (acc.accountId != null) {
      const aid = acc.accountId;
      setCopiedEmailId(aid);
      if (copiedEmailTimerRef.current !== null) {
        window.clearTimeout(copiedEmailTimerRef.current);
      }
      copiedEmailTimerRef.current = window.setTimeout(() => {
        copiedEmailTimerRef.current = null;
        setCopiedEmailId((cur) => (cur === aid ? null : cur));
      }, 1400);
    }
  };

  const handleAccountKeyboardEvent = (
    e: KeyboardEvent | React.KeyboardEvent,
    fromContainer: boolean,
  ): boolean => {
    const nativeEv = "nativeEvent" in e ? e.nativeEvent : e;
    if (nativeEv.isComposing || e.keyCode === 229) return false;
    if (document.documentElement.getAttribute("data-app-locked") === "1") {
      return false;
    }
    if (props.isActive === false) return false;
    if (
      ctxMenu ||
      mailCtxMenu ||
      groupCtxMenu ||
      showColumnMenu ||
      readerPluginMenuOpen ||
      document.querySelector(".md-modal-backdrop")
    ) {
      return false;
    }

    const activeEl = document.activeElement as HTMLElement | null;
    const targetEl = (e.target as HTMLElement | null) ?? activeEl;
    const isEditableNode = (el: HTMLElement | null) =>
      Boolean(
        el &&
          (el.tagName === "INPUT" ||
            el.tagName === "TEXTAREA" ||
            el.tagName === "SELECT" ||
            el.isContentEditable ||
            el.closest("[contenteditable='true']")),
      );
    if (isEditableNode(targetEl) || isEditableNode(activeEl)) {
      return false;
    }

    if (!fromContainer) {
      const inMailOrReader = Boolean(
        (activeEl &&
          (mailPaneRef.current?.contains(activeEl) ||
            readerPaneRef.current?.contains(activeEl))) ||
          (targetEl &&
            (mailPaneRef.current?.contains(targetEl) ||
              readerPaneRef.current?.contains(targetEl))),
      );
      if (inMailOrReader) return false;
      const inAccountPane = Boolean(
        activeEl && accountPaneRef.current?.contains(activeEl),
      );
      if (!inAccountPane && keyboardZoneRef.current === "mails") {
        return false;
      }
    }

    // Ctrl+C / Cmd+C：无拖选文本且当前选中账号仍在可见 filteredAccounts 中时，一键复制邮箱并触发原地弹簧反馈
    if (
      (e.ctrlKey || e.metaKey) &&
      !e.altKey &&
      !e.shiftKey &&
      e.key.toLowerCase() === "c"
    ) {
      const selectedText = window.getSelection()?.toString() ?? "";
      const isSelectedVisible =
        selectedAccountId != null &&
        filteredAccounts.some((a) => a.accountId === selectedAccountId);
      if (!selectedText && isSelectedVisible && activeAccount) {
        e.preventDefault();
        triggerCopyAccountEmail(activeAccount);
        return true;
      }
      return false;
    }

    if (e.ctrlKey || e.metaKey || e.altKey) return false;

    // ArrowDown / ArrowUp：在 filteredAccounts 中丝滑上下切号并联动刷新邮件列表；空列表时拦截冒泡防穿透翻动底层邮件
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      if (filteredAccounts.length === 0) {
        e.preventDefault();
        e.stopPropagation();
        return true;
      }
      e.preventDefault();
      const now = performance.now();
      if (e.repeat && now - lastAccountNavAtRef.current < 40) {
        return true;
      }
      lastAccountNavAtRef.current = now;

      const curIdx =
        selectedAccountId != null
          ? filteredAccounts.findIndex((a) => a.accountId === selectedAccountId)
          : -1;
      const nextIdx =
        curIdx < 0
          ? 0
          : e.key === "ArrowDown"
            ? Math.min(filteredAccounts.length - 1, curIdx + 1)
            : Math.max(0, curIdx - 1);
      const nextAcc = filteredAccounts[nextIdx];
      if (nextAcc && nextAcc.accountId != null) {
        keyboardZoneRef.current = "accounts";
        tableParentRef.current?.focus({ preventScroll: true });
        accountVirtualizer.scrollToIndex(nextIdx, { align: "auto" });
        if (nextAcc.accountId !== selectedAccountId) {
          onSelectAccount(nextAcc.accountId);
        }
      }
      return true;
    }

    // 若焦点正停留在账号面板内的某个子按钮/开关上，保留原生空格/回车触发按钮的行为
    if (
      activeEl &&
      activeEl !== tableParentRef.current &&
      activeEl.closest(
        "button, a, [role='button'], [role='switch'], [role='checkbox']",
      )
    ) {
      return false;
    }

    // Space：切换当前高亮账号的批量勾选框状态
    if (e.key === " " || e.code === "Space") {
      if (selectedAccountId != null) {
        const curIdx = filteredAccounts.findIndex(
          (a) => a.accountId === selectedAccountId,
        );
        if (curIdx >= 0) {
          e.preventDefault();
          toggleOneCheck(selectedAccountId, curIdx, e.shiftKey);
          return true;
        }
      }
      return false;
    }

    // Enter：若当前选中账号未加载邮件（或已被过滤隐藏）则先选中可见首项并刷新邮件列表，否则聚焦到下方邮件列表首封信直接接力 J / K 刷信
    if (e.key === "Enter") {
      if (filteredAccounts.length === 0) {
        e.preventDefault();
        return true;
      }
      const isSelectedVisible =
        selectedAccountId != null &&
        filteredAccounts.some((a) => a.accountId === selectedAccountId);
      if (!isSelectedVisible) {
        const firstAcc = filteredAccounts[0];
        if (firstAcc?.accountId != null) {
          e.preventDefault();
          keyboardZoneRef.current = "accounts";
          tableParentRef.current?.focus({ preventScroll: true });
          accountVirtualizer.scrollToIndex(0, { align: "auto" });
          onSelectAccount(firstAcc.accountId);
          return true;
        }
        e.preventDefault();
        return true;
      }

      e.preventDefault();
      if (visibleMessages.length > 0) {
        keyboardZoneRef.current = "mails";
        mailListParentRef.current?.focus({ preventScroll: true });
        const curMsgId =
          props.selectedMessageId ?? selectedMessageDetail?.summary.messageId;
        const existingIdx =
          curMsgId != null
            ? visibleMessages.findIndex((m) => m.messageId === curMsgId)
            : -1;
        const targetIdx = existingIdx >= 0 ? existingIdx : 0;
        const targetMsg = visibleMessages[targetIdx];
        if (targetMsg) {
          lastScrolledMsgIdRef.current = targetMsg.messageId;
          if (targetMsg.messageId !== curMsgId) {
            onSelectMessage(targetMsg.messageId);
          }
          mailVirtualizer.scrollToIndex(targetIdx, { align: "auto" });
        }
      } else {
        tableParentRef.current?.focus({ preventScroll: true });
        if (props.onQuickFetchAccount) {
          props.onQuickFetchAccount(selectedAccountId);
        } else {
          props.onFetchAccounts([selectedAccountId]);
        }
      }
      return true;
    }

    return false;
  };
  accountKeyHandlerRef.current = handleAccountKeyboardEvent;

  const statusBuckets = useMemo(() => {
    const okIds: number[] = [];
    const authIds: number[] = [];
    const blockIds: number[] = [];
    const netIds: number[] = [];
    const idleIds: number[] = [];
    for (const a of accounts) {
      if (a.accountId == null) continue;
      if (a.status === "success") okIds.push(a.accountId);
      else if (a.status === "auth_failed") authIds.push(a.accountId);
      else if (a.status === "blocked" || a.status === "rate_limited")
        blockIds.push(a.accountId);
      else if (
        a.status === "timeout" ||
        a.status === "network_error" ||
        a.status === "config_error" ||
        a.status === "unknown_error"
      )
        netIds.push(a.accountId);
      else if (a.status === "disconnected" || a.status === "cancelled")
        idleIds.push(a.accountId);
    }
    return [
      { key: "success", label: "正常在线", dot: "#10b981", ids: okIds },
      { key: "auth_failed", label: "密码/令牌失效", dot: "#ef4444", ids: authIds },
      { key: "blocked_rate", label: "风控 / 限流", dot: "#f59e0b", ids: blockIds },
      { key: "net_timeout", label: "超时 / 网络异常", dot: "#f97316", ids: netIds },
      { key: "disconnected", label: "未检测", dot: "#94a3b8", ids: idleIds },
    ];
  }, [accounts]);

  const ungroupedCount = useMemo(
    () => accounts.filter((a) => a.groupId == null).length,
    [accounts],
  );

  const handleNewGroup = async (parentId: number | null) => {
    const res = await dialog.prompt({
      title: parentId ? "新建子分组" : "新建账号分组",
      placeholder: "例如：主力工作号 / 营销测试组",
      confirmLabel: "创建分组",
    });
    if (res?.value) {
      props.onCreateGroup(res.value, parentId);
    }
  };

  const handleNewTag = async () => {
    const res = await dialog.prompt({
      title: "新建彩色标签",
      placeholder: "例如：高频 / 待续费 / 企业号",
      withColorPicker: true,
      defaultColor: "#2563eb",
      confirmLabel: "创建标签",
    });
    if (res?.value) {
      props.onCreateTag(res.value, res.color);
    }
  };

  const translateTargetLang = props.settings.translationLanguage || "zh-CN";
  const currentMailCacheKey = selectedMessageDetail
    ? `${selectedMessageDetail.summary.messageId}:${translateTargetLang}`
    : "";
  const rawActiveTranslation =
    showingTranslation &&
    translatedCache &&
    translatedCache.cacheKey === currentMailCacheKey
      ? translatedCache.result
      : null;
  const activeTranslation = useMemo<TranslatedMailResult | null>(() => {
    if (!rawActiveTranslation) return null;
    if (!rawActiveTranslation.usesHtml || !selectedMessageDetail) {
      return rawActiveTranslation;
    }
    const syncedHtml = syncHydratedImagesIntoTranslatedHtml(
      rawActiveTranslation.html,
      selectedMessageDetail.sanitizedWebHtml,
    );
    if (syncedHtml === rawActiveTranslation.html) {
      return rawActiveTranslation;
    }
    return {
      ...rawActiveTranslation,
      html: syncedHtml,
    };
  }, [rawActiveTranslation, selectedMessageDetail]);

  const handleTranslateToggle = async () => {
    if (!selectedMessageDetail) return;
    if (showingTranslation && activeTranslation) {
      setShowingTranslation(false);
      return;
    }
    if (translatedCache && translatedCache.cacheKey === currentMailCacheKey) {
      setShowingTranslation(true);
      return;
    }
    if (
      !selectedMessageDetail.textBody.trim() &&
      !selectedMessageDetail.sanitizedWebHtml.trim()
    ) {
      onToast("当前邮件没有可翻译的内容");
      return;
    }
    const seq = ++translateSeqRef.current;
    const reqCacheKey = currentMailCacheKey;
    setTranslating(true);
    try {
      const res = await props.onTranslateDetail(selectedMessageDetail);
      if (seq !== translateSeqRef.current) return;
      if (res !== null) {
        setTranslatedCache({ cacheKey: reqCacheKey, result: res });
        setShowingTranslation(true);
      }
    } finally {
      if (seq === translateSeqRef.current) {
        setTranslating(false);
      }
    }
  };

  const isColVisible = (key: string) => !hiddenColumns.includes(key);

  // 可自由拖拽调节并持久化记忆的自定义列宽（像素值覆盖，双击分隔线恢复自适应默认宽度）
  const [colWidths, setColWidths] = useState<Record<string, number>>(
    () => props.customColWidths ?? {},
  );
  const [resizingColKey, setResizingColKey] = useState<string | null>(null);
  useEffect(() => {
    if (props.customColWidths && !resizingColKey) {
      setColWidths(props.customColWidths);
    }
  }, [props.customColWidths, resizingColKey]);

  const startColResize = (
    colKey: string,
    minPx: number,
    maxPx: number,
    e: React.PointerEvent<HTMLDivElement>,
  ) => {
    e.preventDefault();
    e.stopPropagation();
    const cellEl = e.currentTarget.parentElement as HTMLElement | null;
    const startW =
      colWidths[colKey] ?? Math.round(cellEl?.getBoundingClientRect().width || minPx);
    const startX = e.clientX;
    setResizingColKey(colKey);
    let latestMap = { ...colWidths, [colKey]: startW };

    const onMove = (ev: PointerEvent) => {
      const nextW = Math.round(
        Math.max(minPx, Math.min(maxPx, startW + (ev.clientX - startX))),
      );
      latestMap = { ...latestMap, [colKey]: nextW };
      setColWidths(latestMap);
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      setResizingColKey(null);
      props.onColumnWidthsChange?.(latestMap);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const resetSingleColWidth = (colKey: string, e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    if (!(colKey in colWidths)) return;
    const next = { ...colWidths };
    delete next[colKey];
    setColWidths(next);
    props.onColumnWidthsChange?.(next);
    onToast("已恢复该列默认自适应宽度");
  };

  const resetAllColWidths = () => {
    setColWidths({});
    props.onColumnWidthsChange?.({});
    onToast("已恢复全部默认自适应列宽");
  };

  const renderColResizeGrip = (
    colKey: string,
    minPx: number = 72,
    maxPx: number = 640,
  ) => (
    <div
      data-no-drag
      title="按住左右拖拽调节列宽 · 双击恢复默认列宽"
      onClick={(e) => e.stopPropagation()}
      onPointerDown={(e) => startColResize(colKey, minPx, maxPx, e)}
      onDoubleClick={(e) => resetSingleColWidth(colKey, e)}
      className="group/grip absolute -right-1 top-0 bottom-0 z-30 flex w-2.5 cursor-col-resize items-center justify-center select-none"
    >
      <span
        className={`h-3.5 w-[2px] rounded-full transition-colors ${
          resizingColKey === colKey
            ? "bg-[var(--md-accent)] h-full"
            : "bg-slate-300/55 dark:bg-white/12 group-hover/grip:bg-[var(--md-accent)]"
        }`}
      />
    </div>
  );

  // 共享 CSS Grid 列宽规范（支持用户自由像素拖拽覆盖 + 默认按字号 rem 等比自适应伸缩）
  const hasAnyRevealedSecret = showPlainSecrets || revealedRowIds.size > 0;
  const hasRichAccountBadges = useMemo(
    () => accounts.some((a) => a.hasTotp || a.realtimeIdle),
    [accounts],
  );
  const accountGridSpec = useMemo(() => {
    const emailMinRem = hasRichAccountBadges ? 18.2 : 14.0;
    const emailDefaultTrack = hasRichAccountBadges
      ? "minmax(18.2rem, 2.75fr)"
      : "minmax(14rem, 2.25fr)";
    const defs: Array<{ key: string; defaultTrack: string; defaultRem: number }> = [
      { key: "email", defaultTrack: emailDefaultTrack, defaultRem: emailMinRem },
    ];
    if (!hiddenColumns.includes("credentials")) {
      defs.push({
        key: "credentials",
        defaultTrack: hasAnyRevealedSecret
          ? "minmax(13.2rem, 1.85fr)"
          : "minmax(10.5rem, 1.4fr)",
        defaultRem: hasAnyRevealedSecret ? 13.2 : 10.5,
      });
    }
    if (!hiddenColumns.includes("note")) {
      defs.push({
        key: "note",
        defaultTrack: "minmax(6.8rem, 1.05fr)",
        defaultRem: 6.8,
      });
    }
    if (!hiddenColumns.includes("provider")) {
      defs.push({ key: "provider", defaultTrack: "5.6rem", defaultRem: 5.6 });
    }
    if (!hiddenColumns.includes("protocol")) {
      defs.push({ key: "protocol", defaultTrack: "4.1rem", defaultRem: 4.1 });
    }
    if (!hiddenColumns.includes("server")) {
      defs.push({
        key: "server",
        defaultTrack: "minmax(8.8rem, 1.25fr)",
        defaultRem: 8.8,
      });
    }
    if (!hiddenColumns.includes("tags")) {
      defs.push({ key: "tags", defaultTrack: "6.2rem", defaultRem: 6.2 });
    }
    if (!hiddenColumns.includes("lastFetch")) {
      defs.push({ key: "lastFetch", defaultTrack: "5.8rem", defaultRem: 5.8 });
    }
    if (!hiddenColumns.includes("status")) {
      defs.push({ key: "status", defaultTrack: "6.5rem", defaultRem: 6.5 });
    }

    const cols: string[] = ["2.1rem"];
    let minRem = 2.1;
    defs.forEach((d) => {
      const customPx = colWidths[d.key];
      if (customPx && customPx > 40) {
        cols.push(`${customPx}px`);
        minRem += customPx / fontMetrics.basePx;
      } else {
        cols.push(d.defaultTrack);
        minRem += d.defaultRem;
      }
    });
    const count = cols.length;
    const totalGapRem = Math.max(0, count - 1) * 0.5 + 1.75;
    return {
      gridTemplateColumns: cols.join(" "),
      minWidthRem: Number((minRem + totalGapRem).toFixed(2)),
    };
  }, [
    hiddenColumns,
    hasAnyRevealedSecret,
    hasRichAccountBadges,
    colWidths,
    fontMetrics.basePx,
  ]);

  const openGroupContextMenu = (
    e: React.MouseEvent,
    groupId: number | "all" | "ungrouped",
    label: string,
    accountIds: number[],
  ) => {
    e.preventDefault();
    e.stopPropagation();
    setCtxMenu(null);
    setMailCtxMenu(null);
    const estW = Math.round(225 * fontMetrics.scale);
    const estH = Math.round(
      (typeof groupId === "number" ? 285 : 175) * fontMetrics.scale,
    );
    const pad = 10;
    const initLeft =
      e.clientX + estW > window.innerWidth - pad
        ? Math.max(pad, window.innerWidth - estW - pad)
        : e.clientX;
    const initTop =
      e.clientY + estH > window.innerHeight - pad
        ? Math.max(pad, window.innerHeight - estH - pad)
        : e.clientY;
    setGroupCtxMenuPos({ top: initTop, left: initLeft });
    setGroupCtxMenu({
      x: e.clientX,
      y: e.clientY,
      groupId,
      label,
      accountIds,
    });
  };

  // 指针拖拽账号行至左侧分组（7px 阈值防误触，与行单击/双击/复选框零冲突）
  const beginAccountRowDrag = (
    e: React.PointerEvent<HTMLDivElement>,
    acc: EmailAccount,
  ) => {
    if (e.button !== 0 || e.shiftKey) return;
    const targetEl = e.target as HTMLElement | null;
    if (
      targetEl?.closest("button, input, select, a, [data-no-drag]") ||
      !acc.accountId
    ) {
      return;
    }
    const aid = acc.accountId;
    const startX = e.clientX;
    const startY = e.clientY;
    const dragIds =
      checkedIds.has(aid) && checkedList.length > 0 ? checkedList : [aid];
    const dragLabel =
      dragIds.length > 1
        ? `移动 ${dragIds.length} 个已勾选账号`
        : `移动 ${acc.email}`;
    let started = false;
    let latestHover: string | null = null;

    const findHoverGroup = (cx: number, cy: number): string | null => {
      const el = document.elementFromPoint(cx, cy) as HTMLElement | null;
      const dropEl = el?.closest("[data-drop-group]") as HTMLElement | null;
      return dropEl?.getAttribute("data-drop-group") || null;
    };

    const onMove = (ev: PointerEvent) => {
      const dx = ev.clientX - startX;
      const dy = ev.clientY - startY;
      if (!started && Math.hypot(dx, dy) < 7) return;
      started = true;
      latestHover = findHoverGroup(ev.clientX, ev.clientY);
      setDraggingAccounts({
        ids: dragIds,
        label: dragLabel,
        x: ev.clientX,
        y: ev.clientY,
        hoverGroup: latestHover,
      });
    };

    const cleanupDrag = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("maildesk-app-locked", onLockedCancel);
    };

    const onLockedCancel = () => {
      started = false;
      cleanupDrag();
      setDraggingAccounts(null);
    };

    const onUp = (ev: PointerEvent) => {
      cleanupDrag();
      if (started) {
        const dropTarget =
          findHoverGroup(ev.clientX, ev.clientY) ?? latestHover;
        setDraggingAccounts(null);
        if (dropTarget) {
          const nextGid =
            dropTarget === "ungrouped" ? null : Number(dropTarget);
          props.onMoveGroup(dragIds, nextGid);
        }
      }
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("maildesk-app-locked", onLockedCancel);
  };

  const renderGroupNodes = (parentId: number | null, depth: number) => {
    const nodes = groups.filter((g) => g.parentId === parentId);
    return nodes.map((g) => {
      const gid = g.groupId!;
      const allowed = descendantMap.get(gid);
      const groupAccounts = accounts.filter(
        (a) => a.groupId && allowed?.has(a.groupId),
      );
      const cnt = groupAccounts.length;
      const active = selectedGroupFilter === gid;
      const isDropHover = draggingAccounts?.hoverGroup === String(gid);
      return (
        <div key={gid}>
          <div
            data-drop-group={String(gid)}
            style={{ paddingLeft: `${10 + depth * 12}px` }}
            className={`group flex items-center justify-between rounded-xl pr-2 py-1.5 text-xs transition cursor-pointer ${
              isDropHover
                ? "ring-2 ring-[var(--md-accent)] bg-[var(--md-accent-soft)] md-text-accent font-bold scale-[1.01]"
                : active
                  ? "md-accent-gradient text-white font-semibold shadow-xs"
                  : "text-slate-700 dark:text-slate-300 hover:bg-slate-100/80 dark:hover:bg-white/[0.05]"
            }`}
            onClick={() => setSelectedGroupFilter(gid)}
            onContextMenu={(e) =>
              openGroupContextMenu(
                e,
                gid,
                g.name,
                groupAccounts
                  .map((a) => a.accountId)
                  .filter((id): id is number => id != null),
              )
            }
          >
            <span
              data-no-i18n={g.name !== "iCloud 隐藏别名" ? "true" : undefined}
              className="truncate"
            >
              {g.name}
            </span>
            <div className="flex items-center gap-1">
              <button
                title="新建子分组"
                onClick={(e) => {
                  e.stopPropagation();
                  handleNewGroup(gid);
                }}
                className="opacity-0 group-hover:opacity-100 px-1 hover:text-blue-300 cursor-pointer"
              >
                +
              </button>
              <button
                title="重命名"
                onClick={async (e) => {
                  e.stopPropagation();
                  const r = await dialog.prompt({
                    title: "重命名分组",
                    defaultValue: g.name,
                    confirmLabel: "保存",
                  });
                  if (r?.value) props.onRenameGroup(gid, r.value);
                }}
                className="opacity-0 group-hover:opacity-100 p-0.5 cursor-pointer"
              >
                <Pencil className="h-3 w-3" />
              </button>
              <button
                title="删除分组"
                onClick={async (e) => {
                  e.stopPropagation();
                  const ok = await dialog.confirm({
                    title: "删除分组",
                    message: `确认删除分组“${g.name}”吗？旗下邮箱账号不会丢失，将自动移回“未分组”。`,
                    confirmLabel: "确认删除",
                    danger: true,
                  });
                  if (ok) {
                    if (selectedGroupFilter === gid) setSelectedGroupFilter("all");
                    props.onDeleteGroup(gid);
                  }
                }}
                className="opacity-0 group-hover:opacity-100 p-0.5 hover:text-red-400 cursor-pointer"
              >
                <Trash2 className="h-3 w-3" />
              </button>
              <span
                className={`md-fs-xs rounded-full px-1.5 tabular-nums ${
                  active
                    ? "bg-white/20 text-white"
                    : "bg-slate-200/70 dark:bg-white/10 text-slate-500 dark:text-slate-400"
                }`}
              >
                {cnt}
              </span>
            </div>
          </div>
          {renderGroupNodes(gid, depth + 1)}
        </div>
      );
    });
  };

  const statusSelectOptions = useMemo(() => {
    const base = [
      { value: "all", label: "全部状态" },
      { value: "abnormal", label: "异常待处理", dotColor: "#f59e0b" },
      { value: "success", label: "正常在线", dotColor: "#10b981" },
      { value: "auth_failed", label: "密码/令牌失效", dotColor: "#ef4444" },
      { value: "blocked_rate", label: "风控 / 限流", dotColor: "#f59e0b" },
      { value: "net_timeout", label: "超时 / 网络异常", dotColor: "#f97316" },
      { value: "disconnected", label: "未检测", dotColor: "#94a3b8" },
      { value: "connecting", label: "正在连接", dotColor: "#3b82f6" },
    ];
    if (base.some((opt) => opt.value === statusFilter)) {
      return base;
    }
    if (statusFilter === "pending") {
      return [
        ...base,
        { value: "pending", label: "待检测 / 空闲", dotColor: "#94a3b8" },
      ];
    }
    const knownLabel = STATUS_LABELS[statusFilter as AccountStatus];
    const knownDot = STATUS_COLORS[statusFilter as AccountStatus]?.dot ?? "#64748b";
    return [
      ...base,
      {
        value: statusFilter,
        label: knownLabel || statusFilter,
        dotColor: knownDot,
      },
    ];
  }, [statusFilter]);

  const handleQuickAddAccount = () => {
    if (props.onAddAccount) {
      props.onAddAccount();
      return;
    }
    window.dispatchEvent(
      new KeyboardEvent("keydown", {
        key: "n",
        code: "KeyN",
        ctrlKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
  };

  const handleQuickBatchImport = () => {
    if (props.onImportPaste) {
      props.onImportPaste();
      return;
    }
    if (props.onImportAccounts) {
      props.onImportAccounts();
      return;
    }
    if (props.onImportFile) {
      props.onImportFile();
      return;
    }
    window.dispatchEvent(
      new KeyboardEvent("keydown", {
        key: "I",
        code: "KeyI",
        ctrlKey: true,
        shiftKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
  };

  const hasActiveAccountFilter =
    accountSearch.trim().length > 0 ||
    tagFilter !== "all" ||
    statusFilter !== "all" ||
    selectedGroupFilter !== "all";

  const resetAccountFilters = () => {
    setAccountSearch("");
    setTagFilter("all");
    setStatusFilter("all");
    setSelectedGroupFilter("all");
  };

  return (
    <div
      ref={workspaceRootRef}
      className={`md-ambient-bg flex h-full w-full overflow-hidden ${
        activeDrag ? "select-none" : ""
      }`}
    >
      {/* 左侧可调宽 / 可折叠分组与标签边栏（随字号自动保底宽度防挤压 + 阻尼弹簧推拉动画） */}
      <AnimatePresence initial={false}>
        {!sidebarCollapsed && (
          <motion.div
            key="workspace-left-sidebar"
            initial={{ width: 0, opacity: 0 }}
            animate={{ width: effectiveSidebarWidth + 6, opacity: 1 }}
            exit={{ width: 0, opacity: 0 }}
            transition={
              activeDrag === "sidebar"
                ? { duration: 0 }
                : { type: "spring", stiffness: 420, damping: 36, mass: 0.8 }
            }
            className="shrink-0 overflow-hidden flex h-full"
          >
            <motion.aside
              initial={{ x: -18 }}
              animate={{ x: 0 }}
              exit={{ x: -18 }}
              transition={
                activeDrag === "sidebar"
                  ? { duration: 0 }
                  : { type: "spring", stiffness: 420, damping: 36, mass: 0.8 }
              }
              style={{ width: `${effectiveSidebarWidth}px` }}
              className="md-pane-1 shrink-0 flex flex-col h-full"
            >
              <div className="flex min-h-[2.75rem] items-center justify-between gap-1 px-3 py-1.5 border-b border-slate-200/70 dark:border-white/[0.06]">
                <span className="text-xs font-bold text-slate-800 dark:text-slate-200 whitespace-nowrap">
                  账号目录
                </span>
                <div className="flex items-center gap-1 shrink-0">
                  <button
                    onClick={() => handleNewGroup(null)}
                    title="新建分组"
                    className="md-text-accent md-fs-sm inline-flex items-center gap-1 rounded-lg px-2 py-1 font-semibold hover:bg-black/5 dark:hover:bg-white/8 transition cursor-pointer whitespace-nowrap"
                  >
                    <FolderPlus className="h-3.5 w-3.5 shrink-0" />
                    新建
                  </button>
                  <motion.button
                    whileTap={{ scale: 0.88 }}
                    onClick={() => toggleSidebarCollapsed(true)}
                    title="收起目录栏"
                    className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-700 dark:hover:text-slate-200 transition cursor-pointer"
                  >
                    <PanelLeftClose className="h-3.5 w-3.5" />
                  </motion.button>
                </div>
              </div>

            <div
              onScroll={() => {
                if (groupCtxMenu) setGroupCtxMenu(null);
              }}
              className="flex-1 overflow-y-auto p-2 space-y-0.5"
            >
              <div
                onClick={() => setSelectedGroupFilter("all")}
                onContextMenu={(e) =>
                  openGroupContextMenu(
                    e,
                    "all",
                    "全部账号",
                    accounts
                      .map((a) => a.accountId)
                      .filter((id): id is number => id != null),
                  )
                }
                className={`flex items-center justify-between gap-2 rounded-xl px-2.5 py-1.5 text-xs transition cursor-pointer ${
                  selectedGroupFilter === "all"
                    ? "md-accent-gradient text-white font-semibold shadow-xs"
                    : "text-slate-700 dark:text-slate-300 hover:bg-slate-100/80 dark:hover:bg-white/[0.05]"
                }`}
              >
                <span className="truncate">全部账号</span>
                <span className="md-fs-xs rounded-full bg-black/10 dark:bg-white/10 px-1.5 tabular-nums shrink-0">
                  {accounts.length}
                </span>
              </div>

              <div
                data-drop-group="ungrouped"
                onClick={() => setSelectedGroupFilter("ungrouped")}
                onContextMenu={(e) =>
                  openGroupContextMenu(
                    e,
                    "ungrouped",
                    "未分组",
                    accounts
                      .filter((a) => a.groupId == null)
                      .map((a) => a.accountId)
                      .filter((id): id is number => id != null),
                  )
                }
                className={`flex items-center justify-between gap-2 rounded-xl px-2.5 py-1.5 text-xs transition cursor-pointer ${
                  draggingAccounts?.hoverGroup === "ungrouped"
                    ? "ring-2 ring-[var(--md-accent)] bg-[var(--md-accent-soft)] md-text-accent font-bold scale-[1.01]"
                    : selectedGroupFilter === "ungrouped"
                      ? "md-accent-gradient text-white font-semibold shadow-xs"
                      : "text-slate-700 dark:text-slate-300 hover:bg-slate-100/80 dark:hover:bg-white/[0.05]"
                }`}
              >
                <span className="truncate">未分组</span>
                <span className="md-fs-xs rounded-full bg-black/10 dark:bg-white/10 px-1.5 tabular-nums shrink-0">
                  {ungroupedCount}
                </span>
              </div>

              {renderGroupNodes(null, 0)}

              {/* 按连接状态快捷分组视图（单击即筛、右键支持按状态组一键收信/测活/改配置/导出） */}
              <div className="pt-2 mt-2 border-t border-slate-200/65 dark:border-white/[0.06]">
                <button
                  type="button"
                  onClick={() => setStatusNavOpen((v) => !v)}
                  className="flex w-full items-center justify-between px-2 py-1 text-left md-fs-2xs font-bold uppercase tracking-wider text-slate-400 hover:text-slate-600 dark:hover:text-slate-200 transition cursor-pointer"
                >
                  <span>按连接状态</span>
                  <ChevronDown
                    className={`h-3 w-3 transition-transform ${
                      statusNavOpen ? "" : "-rotate-90"
                    }`}
                  />
                </button>
                {statusNavOpen && (
                  <div className="mt-0.5 space-y-0.5">
                    {statusBuckets.map((b) => {
                      const active = statusFilter === b.key;
                      return (
                        <div
                          key={b.key}
                          onClick={() =>
                            setStatusFilter((cur) =>
                              cur === b.key ? "all" : b.key,
                            )
                          }
                          onContextMenu={(e) =>
                            openGroupContextMenu(e, "all", b.label, b.ids)
                          }
                          className={`flex items-center justify-between gap-1.5 rounded-xl px-2.5 py-1.5 text-xs transition cursor-pointer ${
                            active
                              ? "md-active-pill md-text-accent font-semibold"
                              : "text-slate-600 dark:text-slate-300 hover:bg-slate-100/80 dark:hover:bg-white/[0.05]"
                          }`}
                        >
                          <span className="inline-flex items-center gap-1.5 min-w-0">
                            <span
                              className="h-2 w-2 shrink-0 rounded-full"
                              style={{ backgroundColor: b.dot }}
                            />
                            <span className="truncate">{b.label}</span>
                          </span>
                          <span className="md-fs-2xs rounded-full bg-slate-200/70 dark:bg-white/10 px-1.5 tabular-nums text-slate-500 dark:text-slate-400 shrink-0">
                            {b.ids.length}
                          </span>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            </div>

            {/* 底部彩色标签面板 */}
            <div className="border-t border-slate-200/70 dark:border-white/[0.06] p-2.5">
              <div className="mb-2 flex items-center justify-between gap-1">
                <span className="md-fs-sm font-bold text-slate-500 dark:text-slate-400">
                  标签池
                </span>
                <button
                  onClick={handleNewTag}
                  className="md-text-accent md-fs-sm font-semibold hover:underline cursor-pointer whitespace-nowrap"
                >
                  + 新建
                </button>
              </div>
              <div className="flex flex-wrap gap-1.5 max-h-[6.5rem] overflow-y-auto">
                {tags.length === 0 && (
                  <span className="md-fs-sm text-slate-400">暂无标签</span>
                )}
                {tags.map((t) => (
                  <span
                    key={t.tagId}
                    className="md-fs-sm inline-flex items-center gap-1 rounded-full border border-slate-200/80 dark:border-white/10 bg-slate-50 dark:bg-white/[0.04] px-2 py-0.5 text-slate-700 dark:text-slate-200"
                  >
                    <span
                      className="h-2 w-2 shrink-0 rounded-full"
                      style={{ backgroundColor: t.color }}
                    />
                    <span data-no-i18n="true" className="truncate max-w-[7rem]">
                      {t.name}
                    </span>
                    <button
                      onClick={() => t.tagId && props.onDeleteTag(t.tagId)}
                      className="ml-0.5 text-slate-400 hover:text-red-500 cursor-pointer"
                    >
                      ×
                    </button>
                  </span>
                ))}
              </div>
              </div>
            </motion.aside>

            {/* 拖拽分隔条 1：左侧目录宽度（支持双击恢复默认宽度） */}
            <div
              title="拖拽调整目录宽度 · 双击恢复默认宽度"
              onMouseDown={() => setActiveDrag("sidebar")}
              onDoubleClick={() => {
                setSidebarWidth(220);
                localStorage.setItem("md.sidebarW", "220");
                onToast("已恢复默认目录栏宽度");
              }}
              className={`md-resizer-x h-full ${activeDrag === "sidebar" ? "dragging" : ""}`}
            />
          </motion.div>
        )}
      </AnimatePresence>

      {/* 右侧主区域（上下分栏可拖拽） */}
      <div
        ref={rightColumnRef}
        className="flex-1 flex flex-col min-w-0 overflow-hidden"
      >
        {/* 右上：高性能虚拟滚动邮箱表 */}
        <div
          ref={accountPaneRef}
          onMouseDownCapture={() => {
            keyboardZoneRef.current = "accounts";
          }}
          onFocusCapture={() => {
            keyboardZoneRef.current = "accounts";
          }}
          style={{ height: `${topPaneRatio}%` }}
          className="md-pane-1 min-h-[170px] flex flex-col"
        >
          {/* 顶部极简高频操作栏（未勾选时零灰色占位按钮，清爽聚焦） */}
          <div className="flex min-h-[2.75rem] flex-wrap items-center justify-between gap-2 px-3.5 py-1.5 border-b border-slate-200/70 dark:border-white/[0.06]">
            <div className="flex items-center gap-2">
              <AnimatePresence initial={false}>
                {sidebarCollapsed && (
                  <motion.button
                    key="expand-sidebar-btn"
                    initial={{ opacity: 0, scale: 0.8, x: -6 }}
                    animate={{ opacity: 1, scale: 1, x: 0 }}
                    exit={{ opacity: 0, scale: 0.8, x: -6 }}
                    whileTap={{ scale: 0.9 }}
                    transition={SPRING_FAST}
                    onClick={() => toggleSidebarCollapsed(false)}
                    title="展开目录栏"
                    className="rounded-lg p-1 text-slate-500 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-800 dark:hover:text-white cursor-pointer"
                  >
                    <PanelLeftOpen className="h-3.5 w-3.5" />
                  </motion.button>
                )}
              </AnimatePresence>
              <span className="text-xs font-bold text-slate-900 dark:text-white whitespace-nowrap">
                邮箱列表
              </span>
              <span className="md-fs-sm rounded-full bg-slate-100 dark:bg-white/[0.07] px-2 py-0.5 font-semibold tabular-nums text-slate-600 dark:text-slate-300 whitespace-nowrap">
                {filteredAccounts.length === accounts.length
                  ? `${accounts.length}`
                  : `${filteredAccounts.length} / ${accounts.length}`}
              </span>
            </div>

            <div className="flex flex-wrap items-center gap-1.5">
              <motion.button
                whileTap={{ scale: 0.95 }}
                onClick={togglePlainSecrets}
                title={
                  showPlainSecrets
                    ? "点击恢复隐藏全部密码与 Refresh Token（仍支持单行点击小眼睛独立查看）"
                    : "默认隐藏保护中；点击展开全部明文凭据（也可点击每行小眼睛单独查看）"
                }
                className={`inline-flex items-center gap-1 rounded-xl border px-2.5 py-1 text-xs font-medium transition cursor-pointer whitespace-nowrap ${
                  showPlainSecrets
                    ? "md-active-pill md-text-accent border"
                    : "border-slate-200/80 dark:border-white/10 text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-white/5"
                }`}
              >
                {showPlainSecrets ? (
                  <Eye className="h-3.5 w-3.5 shrink-0" />
                ) : (
                  <EyeOff className="h-3.5 w-3.5 shrink-0" />
                )}
                {showPlainSecrets ? "隐藏凭据" : "显示凭据"}
              </motion.button>

              {abnormalAccountIds.length > 0 && (
                <motion.button
                  whileTap={{ scale: 0.95 }}
                  onClick={() => props.onFetchAccounts(abnormalAccountIds)}
                  title="仅针对鉴权失败、超时或限流的异常账号单独重新执行并发取件，无需重跑全部正常账号"
                  className="inline-flex items-center gap-1 rounded-xl border border-amber-500/35 bg-amber-500/10 px-2.5 py-1 text-xs font-semibold text-amber-700 dark:text-amber-300 hover:bg-amber-500/20 transition cursor-pointer whitespace-nowrap"
                >
                  <AlertTriangle className="h-3 w-3 shrink-0" />
                  重试异常 ({abnormalAccountIds.length})
                </motion.button>
              )}

              {props.onRefreshOauthTokens &&
                accounts.some((a) => a.hasOauth) &&
                checkedList.length === 0 && (
                  <motion.button
                    whileTap={{ scale: 0.95 }}
                    disabled={props.refreshingTokens}
                    onClick={() => props.onRefreshOauthTokens?.([], true)}
                    title="一键自动刷新全部 Outlook 账号的最新 OAuth Refresh Token 并加密保存保活"
                    className="inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-white/5 disabled:opacity-40 transition cursor-pointer whitespace-nowrap"
                  >
                    <RefreshCw
                      className={`h-3 w-3 shrink-0 text-emerald-600 dark:text-emerald-400 ${
                        props.refreshingTokens ? "animate-spin" : ""
                      }`}
                    />
                    {props.refreshingTokens ? "刷票中…" : "刷新 Outlook Token"}
                  </motion.button>
                )}

              {props.onOpenOutlookAssistant &&
                accounts.some(isOutlookFamilyAccount) &&
                checkedList.length === 0 && (
                  <motion.button
                    whileTap={{ scale: 0.95 }}
                    onClick={() => {
                      const selAcc = accounts.find(
                        (a) => a.accountId === selectedAccountId,
                      );
                      const targets =
                        selAcc && isOutlookFamilyAccount(selAcc)
                          ? [selAcc]
                          : filteredAccounts.filter(isOutlookFamilyAccount);
                      props.onOpenOutlookAssistant?.(
                        targets.length > 0
                          ? targets
                          : accounts.filter(isOutlookFamilyAccount),
                      );
                    }}
                    title="Outlook 专属养护中心：隔离代理登录转 Token、垃圾箱自动捞信、云端规则/自动转发、别名管理、改密回写、2FA 与辅助解锁"
                    className="inline-flex items-center gap-1 rounded-xl border border-sky-500/30 bg-sky-500/10 px-2.5 py-1 text-xs font-semibold text-sky-700 dark:text-sky-300 hover:bg-sky-500/18 transition cursor-pointer whitespace-nowrap"
                  >
                    <ShieldCheck className="h-3.5 w-3.5 shrink-0" />
                    Outlook 专属养护
                  </motion.button>
                )}

              {props.onOpenICloudHme && checkedList.length === 0 && (
                <motion.button
                  whileTap={{ scale: 0.95 }}
                  onClick={() => props.onOpenICloudHme?.()}
                  title="打开 iCloud 隐藏邮件别名 (Hide My Email) 工作台：批量产号、一键弹窗续期与免密同步收信"
                  className="inline-flex items-center gap-1 rounded-xl border border-cyan-500/30 bg-cyan-500/10 px-2.5 py-1 text-xs font-semibold text-cyan-700 dark:text-cyan-300 hover:bg-cyan-500/18 transition cursor-pointer whitespace-nowrap"
                >
                  <Cloud className="h-3.5 w-3.5 shrink-0" />
                  iCloud 隐藏别名
                </motion.button>
              )}

              {props.onOpenCfTempMail && checkedList.length === 0 && (
                <motion.button
                  whileTap={{ scale: 0.95 }}
                  onClick={() => props.onOpenCfTempMail?.()}
                  title="打开 Cloudflare 域名临时邮箱工作台：连接自建 Worker 批量生成随机域名子号、导入 JWT 与一键同步来信"
                  className="inline-flex items-center gap-1 rounded-xl border border-orange-500/30 bg-orange-500/10 px-2.5 py-1 text-xs font-semibold text-orange-700 dark:text-orange-300 hover:bg-orange-500/18 transition cursor-pointer whitespace-nowrap"
                >
                  <Cloud className="h-3.5 w-3.5 shrink-0" />
                  CF 临时邮
                </motion.button>
              )}

              {props.onOpenAliveCheck && accounts.length > 0 && (
                <motion.button
                  whileTap={{ scale: 0.95 }}
                  onClick={() => props.onOpenAliveCheck?.(checkedList)}
                  title="仅握手鉴权不下拉邮件，秒级批量筛出密码失效、Token 过期或风控封禁账号"
                  className="inline-flex items-center gap-1 rounded-xl border border-emerald-500/30 bg-emerald-500/8 px-2.5 py-1 text-xs font-semibold text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/15 transition cursor-pointer whitespace-nowrap"
                >
                  <Activity className="h-3.5 w-3.5 shrink-0" />
                  批量测活
                </motion.button>
              )}

              {selectedAccountId != null && checkedList.length === 0 && (
                <motion.button
                  whileTap={{ scale: 0.95 }}
                  disabled={props.quickFetchingIds?.has(selectedAccountId)}
                  onClick={() =>
                    props.onQuickFetchAccount
                      ? props.onQuickFetchAccount(selectedAccountId)
                      : props.onFetchAccounts([selectedAccountId])
                  }
                  title="原地单线程极速收取当前选中账号新邮件 (快捷键 F5)"
                  className="md-accent-gradient inline-flex items-center gap-1 rounded-xl px-3 py-1 text-xs font-semibold text-white transition cursor-pointer shadow-2xs disabled:opacity-60 whitespace-nowrap"
                >
                  <RefreshCw
                    className={`h-3 w-3 shrink-0 ${
                      props.quickFetchingIds?.has(selectedAccountId)
                        ? "animate-spin"
                        : ""
                    }`}
                  />
                  {props.quickFetchingIds?.has(selectedAccountId)
                    ? "刷新中…"
                    : "仅刷此号"}
                </motion.button>
              )}

              {(props.onOpenCredentialExport || props.onExportAccounts) &&
                accounts.length > 0 &&
                checkedList.length === 0 && (
                  <motion.button
                    whileTap={{ scale: 0.95 }}
                    onClick={() =>
                      props.onOpenCredentialExport
                        ? props.onOpenCredentialExport(
                            filteredAccounts.length < accounts.length
                              ? filteredAccounts
                                  .map((a) => a.accountId)
                                  .filter((id): id is number => id != null)
                              : null,
                            filteredAccounts.length < accounts.length
                              ? `当前筛选列表 (${filteredAccounts.length})`
                              : "全部账号",
                          )
                        : props.onExportAccounts?.("accounts_txt", null)
                    }
                    title="按自定义格式一键复制或导出凭据（支持 ----、冒号、2FA、Excel 分列等）"
                    className="inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-white/5 transition cursor-pointer whitespace-nowrap"
                  >
                    <Download className="h-3.5 w-3.5 shrink-0" />
                    导出凭据
                  </motion.button>
                )}

              <div className="relative" onClick={(e) => e.stopPropagation()}>
                <button
                  onClick={() => setShowColumnMenu((v) => !v)}
                  className="inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 px-2.5 py-1 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-white/5 transition cursor-pointer whitespace-nowrap"
                >
                  <Columns3 className="h-3.5 w-3.5 shrink-0" />
                  列配置
                </button>
                <AnimatePresence>
                  {showColumnMenu && (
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
                      className="md-popover-surface absolute right-0 top-[calc(100%+0.35rem)] z-30 w-[12rem] rounded-2xl border border-slate-200 dark:border-white/12 p-1.5 space-y-0.5"
                    >
                      {OPTIONAL_COLUMNS.map((col) => (
                        <div
                          key={col.key}
                          onClick={() => onToggleHiddenColumn(col.key)}
                          className="flex items-center justify-between gap-2 rounded-xl px-2.5 py-1.5 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer whitespace-nowrap select-none"
                        >
                          <span>{col.label}</span>
                          <UiSwitch
                            size="sm"
                            checked={isColVisible(col.key)}
                            onChange={() => onToggleHiddenColumn(col.key)}
                          />
                        </div>
                      ))}
                      {Object.keys(colWidths).length > 0 && (
                        <>
                          <div className="my-1 border-t border-slate-100 dark:border-white/8" />
                          <button
                            type="button"
                            onClick={() => {
                              resetAllColWidths();
                              setShowColumnMenu(false);
                            }}
                            className="md-text-accent flex w-full items-center justify-between gap-2 rounded-xl px-2.5 py-1.5 text-xs font-semibold hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                          >
                            <span>恢复默认列宽</span>
                            <RotateCcw className="h-3 w-3 shrink-0" />
                          </button>
                        </>
                      )}
                    </motion.div>
                  )}
                </AnimatePresence>
              </div>
            </div>
          </div>

          {/* 搜索与多维过滤条（支持一键清空与筛选重置） */}
          <div className="flex flex-wrap items-center gap-2 px-3.5 py-1.5 border-b border-slate-200/60 dark:border-white/[0.05] bg-slate-50/70 dark:bg-white/[0.015]">
            <div className="relative flex-1 min-w-[180px]">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-slate-400" />
              <input
                data-md-primary-search
                value={accountSearch}
                onChange={(e) => setAccountSearch(e.target.value)}
                placeholder="即时检索邮箱、备注、标签、服务商、主机或状态… (Ctrl+F)"
                className="md-input w-full rounded-xl border border-slate-200/80 dark:border-white/10 bg-white dark:bg-white/[0.04] pl-8 pr-7 py-1 text-xs text-slate-800 dark:text-slate-100"
              />
              {accountSearch && (
                <button
                  type="button"
                  onClick={() => setAccountSearch("")}
                  title="清空检索关键词"
                  className="absolute right-2 top-1/2 -translate-y-1/2 rounded-md p-0.5 text-slate-400 hover:bg-slate-200/70 dark:hover:bg-white/10 hover:text-slate-700 dark:hover:text-slate-200 transition cursor-pointer"
                >
                  <X className="h-3 w-3" />
                </button>
              )}
            </div>

            <UiSelect
              size="sm"
              className="min-w-[7.5rem]"
              value={String(tagFilter)}
              onChange={(val) =>
                setTagFilter(val === "all" ? "all" : Number(val))
              }
              options={[
                { value: "all", label: "全部标签" },
                ...tags.map((t) => ({
                  value: String(t.tagId!),
                  label: t.name,
                  dotColor: t.color,
                  noI18n: true,
                })),
              ]}
            />

            <UiSelect
              size="sm"
              className="min-w-[8.6rem]"
              value={statusFilter}
              onChange={setStatusFilter}
              options={statusSelectOptions}
            />

            {hasActiveAccountFilter && (
              <button
                type="button"
                onClick={resetAccountFilters}
                title="清空所有检索词与分组/标签/状态过滤"
                className="md-text-accent md-fs-xs inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 bg-white dark:bg-white/[0.04] px-2.5 py-1 font-semibold hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer whitespace-nowrap"
              >
                <X className="h-3 w-3" />
                重置筛选
              </button>
            )}
          </div>

          {/* 上下文浮动批量操作胶囊栏（仅在勾选 1 个以上账号时平滑展开，一步完成移动分组/取件/刷票/发件/导出/删除） */}
          <AnimatePresence initial={false}>
            {checkedList.length > 0 && (
              <motion.div
                key="contextual-batch-bar"
                initial={{ height: 0, opacity: 0 }}
                animate={{ height: "auto", opacity: 1 }}
                exit={{ height: 0, opacity: 0 }}
                transition={{ duration: 0.16, ease: "easeOut" }}
                className="overflow-hidden border-b border-slate-200/70 dark:border-white/[0.07]"
              >
                <div className="md-pane-subtle flex flex-wrap items-center justify-between gap-2 px-3.5 py-1.5">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="md-active-pill md-text-accent md-fs-xs inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 font-bold">
                      <span className="md-dot-accent h-1.5 w-1.5 rounded-full" />
                      已勾选 {checkedList.length} 个账号
                    </span>
                    {hiddenCheckedAccountCount > 0 && (
                      <span className="md-fs-2xs rounded-full border border-amber-500/30 bg-amber-500/10 px-2 py-0.5 font-semibold text-amber-700 dark:text-amber-300">
                        {`另有 ${hiddenCheckedAccountCount} 个隐藏已选未计入`}
                      </span>
                    )}
                    <button
                      type="button"
                      onClick={() => setCheckedIds(new Set())}
                      className="md-fs-xs text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-100 underline-offset-2 hover:underline cursor-pointer"
                    >
                      取消选择
                    </button>
                  </div>

                  <div className="flex flex-wrap items-center gap-1.5">
                    <motion.button
                      whileTap={{ scale: 0.95 }}
                      onClick={() => props.onFetchAccounts(checkedList)}
                      className="md-accent-gradient inline-flex items-center gap-1 rounded-xl px-2.5 py-1 text-xs font-semibold text-white shadow-2xs cursor-pointer whitespace-nowrap"
                    >
                      <Play className="h-3 w-3 shrink-0 fill-current" />
                      批量取件
                    </motion.button>

                    {props.onRefreshOauthTokens &&
                      accounts.some(
                        (a) =>
                          a.accountId != null &&
                          checkedVisibleSet.has(a.accountId) &&
                          a.hasOauth,
                      ) && (
                        <motion.button
                          whileTap={{ scale: 0.95 }}
                          disabled={props.refreshingTokens}
                          onClick={() =>
                            props.onRefreshOauthTokens?.(checkedList, false)
                          }
                          className="inline-flex items-center gap-1 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-1 text-xs font-semibold text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/20 disabled:opacity-40 transition cursor-pointer whitespace-nowrap"
                        >
                          <RefreshCw
                            className={`h-3 w-3 shrink-0 ${
                              props.refreshingTokens ? "animate-spin" : ""
                            }`}
                          />
                          刷新 Token
                        </motion.button>
                      )}

                    {props.onOpenOutlookAssistant &&
                      accounts.some(
                        (a) =>
                          a.accountId != null &&
                          checkedVisibleSet.has(a.accountId) &&
                          isOutlookFamilyAccount(a),
                      ) && (
                        <motion.button
                          whileTap={{ scale: 0.95 }}
                          onClick={() => {
                            const targets = accounts.filter(
                              (a) =>
                                a.accountId != null &&
                                checkedVisibleSet.has(a.accountId) &&
                                isOutlookFamilyAccount(a),
                            );
                            props.onOpenOutlookAssistant?.(targets);
                          }}
                          className="inline-flex items-center gap-1 rounded-xl border border-sky-500/35 bg-sky-500/10 px-2.5 py-1 text-xs font-semibold text-sky-700 dark:text-sky-300 hover:bg-sky-500/20 transition cursor-pointer whitespace-nowrap"
                        >
                          <ShieldCheck className="h-3 w-3 shrink-0" />
                          Outlook 批量养护
                        </motion.button>
                      )}

                    <UiSelect
                      size="sm"
                      className="min-w-[7.4rem]"
                      value={moveTargetGroup}
                      placeholder="移至分组…"
                      onChange={(val) => {
                        if (!val) return;
                        const gid = val === "none" ? null : Number(val);
                        props.onMoveGroup(checkedList, gid);
                        setMoveTargetGroup("");
                      }}
                      options={[
                        { value: "none", label: "移回未分组" },
                        ...groups.map((g) => ({
                          value: String(g.groupId),
                          label: `${tr("移至：")}${
                            g.name === "iCloud 隐藏别名" ? tr(g.name) : g.name
                          }`,
                          noI18n: true,
                        })),
                      ]}
                    />

                    {tags.length > 0 && (
                      <UiSelect
                        size="sm"
                        className="min-w-[7.4rem]"
                        value={batchTagValue}
                        placeholder="批量标签…"
                        onChange={(val) => {
                          if (!val) return;
                          const [op, rawId] = val.split(":");
                          const tid = Number(rawId);
                          if (tid) {
                            props.onAssignTag(checkedList, tid, op === "add");
                          }
                          setBatchTagValue("");
                        }}
                        options={[
                          ...tags.map((t) => ({
                            value: `add:${t.tagId}`,
                            label: `${tr("打上：")}${t.name}`,
                            dotColor: t.color,
                            noI18n: true,
                          })),
                          ...tags.map((t) => ({
                            value: `del:${t.tagId}`,
                            label: `${tr("移除：")}${t.name}`,
                            dotColor: "#94a3b8",
                            noI18n: true,
                          })),
                        ]}
                      />
                    )}

                    {proxies.length > 0 && (
                      <UiSelect
                        size="sm"
                        className="min-w-[7.6rem]"
                        value={batchProxyValue}
                        placeholder="绑定代理…"
                        onChange={(val) => {
                          if (!val) return;
                          const pid = val === "none" ? null : Number(val);
                          props.onBindProxy(checkedList, pid);
                          setBatchProxyValue("");
                        }}
                        options={[
                          { value: "none", label: "解绑固定代理" },
                          ...proxies.map((p) => ({
                            value: String(p.proxyId!),
                            label: `${tr("绑定：")}${p.name || `${p.host}:${p.port}`}`,
                            dotColor: p.enabled ? "#10b981" : "#94a3b8",
                            noI18n: true,
                          })),
                        ]}
                      />
                    )}

                    {props.onBatchToggleRealtimeIdle &&
                      accounts.some(
                        (a) =>
                          a.accountId != null &&
                          checkedVisibleSet.has(a.accountId) &&
                          a.protocol === "imap" &&
                          !isReadOnlyVirtualAccount(a),
                      ) && (
                        <UiSelect
                          size="sm"
                          className="min-w-[7.4rem]"
                          value={batchIdleValue}
                          placeholder="实时 IDLE…"
                          onChange={(val) => {
                            if (!val) return;
                            const imapIds = checkedList.filter((id) => {
                              const acc = accounts.find(
                                (x) => x.accountId === id,
                              );
                              return (
                                acc &&
                                acc.protocol === "imap" &&
                                !isReadOnlyVirtualAccount(acc)
                              );
                            });
                            if (imapIds.length > 0) {
                              props.onBatchToggleRealtimeIdle?.(
                                imapIds,
                                val === "on",
                              );
                            }
                            setBatchIdleValue("");
                          }}
                          options={[
                            {
                              value: "on",
                              label: "开启实时 IDLE",
                              dotColor: "#10b981",
                            },
                            {
                              value: "off",
                              label: "关闭实时 IDLE",
                              dotColor: "#94a3b8",
                            },
                          ]}
                        />
                      )}

                    {accounts.some(
                      (a) =>
                        a.accountId != null &&
                        checkedVisibleSet.has(a.accountId) &&
                        !isReadOnlyVirtualAccount(a),
                    ) && (
                      <motion.button
                        whileTap={{ scale: 0.95 }}
                        onClick={() => props.onComposeForAccounts(checkedList)}
                        className="inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 bg-white dark:bg-white/[0.04] px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-white/8 transition cursor-pointer whitespace-nowrap"
                      >
                        <Send className="h-3 w-3 shrink-0" />
                        批量发件
                      </motion.button>
                    )}

                    {props.onBatchEditAccounts &&
                      accounts.some(
                        (a) =>
                          a.accountId != null &&
                          checkedVisibleSet.has(a.accountId) &&
                          !isReadOnlyVirtualAccount(a),
                      ) && (
                        <motion.button
                          whileTap={{ scale: 0.95 }}
                          onClick={() => {
                            const editableIds = checkedList.filter((id) => {
                              const acc = accounts.find(
                                (x) => x.accountId === id,
                              );
                              return acc && !isReadOnlyVirtualAccount(acc);
                            });
                            if (editableIds.length > 0) {
                              props.onBatchEditAccounts?.(editableIds);
                            }
                          }}
                          title="批量修改所选账号的收发服务器端口、统一密码/备注或清空失效令牌"
                          className="inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 bg-white dark:bg-white/[0.04] px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-white/8 transition cursor-pointer whitespace-nowrap"
                        >
                          <SlidersHorizontal className="h-3 w-3 shrink-0 md-text-accent" />
                          批量改配置
                        </motion.button>
                      )}

                    {(props.onOpenCredentialExport || props.onExportAccounts) && (
                      <motion.button
                        whileTap={{ scale: 0.95 }}
                        onClick={() =>
                          props.onOpenCredentialExport
                            ? props.onOpenCredentialExport(
                                checkedList,
                                `当前已勾选账号`,
                              )
                            : props.onExportAccounts?.(
                                "accounts_txt",
                                checkedList,
                              )
                        }
                        className="inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 bg-white dark:bg-white/[0.04] px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-white/8 transition cursor-pointer whitespace-nowrap"
                      >
                        <Download className="h-3 w-3 shrink-0" />
                        导出所选
                      </motion.button>
                    )}

                    <motion.button
                      whileTap={{ scale: 0.95 }}
                      onClick={async () => {
                        const targetDeleteIds = [...checkedList];
                        const ok = await dialog.confirm({
                          title: "删除所选邮箱",
                          message: `确认永久删除所选的 ${targetDeleteIds.length} 个邮箱账号及其本地缓存邮件吗？该操作不可撤销。`,
                          confirmLabel: "确认删除",
                          danger: true,
                        });
                        if (ok) {
                          props.onDeleteAccounts(targetDeleteIds);
                          setCheckedIds((prev) => {
                            const next = new Set(prev);
                            for (const id of targetDeleteIds) next.delete(id);
                            return next;
                          });
                        }
                      }}
                      className="inline-flex items-center gap-1 rounded-xl border border-red-200 dark:border-red-500/25 bg-red-500/8 px-2.5 py-1 text-xs font-semibold text-red-600 dark:text-red-400 hover:bg-red-500/18 transition cursor-pointer whitespace-nowrap"
                    >
                      <Trash2 className="h-3 w-3 shrink-0" />
                      删除
                    </motion.button>
                  </div>
                </div>
              </motion.div>
            )}
          </AnimatePresence>

          {/* 共享 CSS Grid 黏性表头 + 虚拟滚动表体（任意字号与任意列宽下 100% 像素级对齐，超宽时平滑横向联动滚动） */}
          <div
            ref={tableParentRef}
            tabIndex={0}
            onKeyDown={(e) => {
              handleAccountKeyboardEvent(e, true);
            }}
            onScroll={() => {
              if (ctxMenu) setCtxMenu(null);
              if (showColumnMenu) setShowColumnMenu(false);
            }}
            className="flex-1 overflow-auto relative outline-none"
          >
            <div
              style={{ minWidth: `${accountGridSpec.minWidthRem}rem` }}
              className="min-h-full flex flex-col"
            >
              <div
                style={{
                  gridTemplateColumns: accountGridSpec.gridTemplateColumns,
                }}
                className="md-fs-sm sticky top-0 z-20 grid items-center gap-x-2 border-b border-slate-200/80 dark:border-white/[0.08] bg-slate-100/95 dark:bg-[#111828]/95 backdrop-blur-md px-3.5 py-1.5 font-bold text-slate-500 dark:text-slate-400 select-none"
              >
                <div className="flex items-center">
                  <UiRowSelector
                    checked={allFilteredChecked}
                    indeterminate={someFilteredChecked}
                    onChange={toggleAllChecks}
                    title="全选 / 取消全选当前列表"
                  />
                </div>
                <div className="relative flex items-center min-w-0 pr-2">
                  <button
                    type="button"
                    onClick={() => toggleAccountSort("email")}
                    title="点击按邮箱字母排序 · 右侧竖线可按住拖拽调节列宽"
                    className="group/th inline-flex items-center gap-1 min-w-0 text-left hover:text-slate-800 dark:hover:text-slate-200 transition cursor-pointer"
                  >
                    <span className="truncate">邮箱账号</span>
                    {renderSortIcon("email")}
                  </button>
                  {renderColResizeGrip("email", 170, 680)}
                </div>
                {isColVisible("credentials") && (
                  <div className="relative flex items-center gap-1.5 min-w-0 pr-2">
                    <span className="truncate">密码 / Token</span>
                    <button
                      type="button"
                      onClick={togglePlainSecrets}
                      title={
                        showPlainSecrets
                          ? "点击全部隐藏为掩码"
                          : "点击全部展开明文（也可点单行小眼睛独立查看）"
                      }
                      className={`shrink-0 rounded-md p-0.5 transition cursor-pointer ${
                        showPlainSecrets
                          ? "md-active-pill md-text-accent"
                          : "text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 hover:bg-black/5 dark:hover:bg-white/10"
                      }`}
                    >
                      {showPlainSecrets ? (
                        <Eye className="h-3.5 w-3.5" />
                      ) : (
                        <EyeOff className="h-3.5 w-3.5" />
                      )}
                    </button>
                    {renderColResizeGrip("credentials", 120, 620)}
                  </div>
                )}
                {isColVisible("note") && (
                  <div className="relative flex items-center min-w-0 pr-2">
                    <span className="truncate">备注</span>
                    {renderColResizeGrip("note", 80, 480)}
                  </div>
                )}
                {isColVisible("provider") && (
                  <div className="relative flex items-center min-w-0 pr-2">
                    <button
                      type="button"
                      onClick={() => toggleAccountSort("provider")}
                      title="点击按邮箱服务商排序"
                      className="group/th inline-flex items-center gap-1 min-w-0 text-left hover:text-slate-800 dark:hover:text-slate-200 transition cursor-pointer"
                    >
                      <span className="truncate">服务商</span>
                      {renderSortIcon("provider")}
                    </button>
                    {renderColResizeGrip("provider", 70, 260)}
                  </div>
                )}
                {isColVisible("protocol") && (
                  <div className="relative flex items-center min-w-0 pr-2">
                    <span className="truncate">协议</span>
                    {renderColResizeGrip("protocol", 56, 200)}
                  </div>
                )}
                {isColVisible("server") && (
                  <div className="relative flex items-center min-w-0 pr-2">
                    <span className="truncate">主机端点</span>
                    {renderColResizeGrip("server", 100, 420)}
                  </div>
                )}
                {isColVisible("tags") && (
                  <div className="relative flex items-center min-w-0 pr-2">
                    <span className="truncate">标签</span>
                    {renderColResizeGrip("tags", 76, 320)}
                  </div>
                )}
                {isColVisible("lastFetch") && (
                  <div className="relative flex items-center min-w-0 pr-2">
                    <button
                      type="button"
                      onClick={() => toggleAccountSort("lastFetch")}
                      title="点击按最近同步时间排序"
                      className="group/th inline-flex items-center gap-1 min-w-0 text-left hover:text-slate-800 dark:hover:text-slate-200 transition cursor-pointer"
                    >
                      <span className="truncate">最近同步</span>
                      {renderSortIcon("lastFetch")}
                    </button>
                    {renderColResizeGrip("lastFetch", 78, 260)}
                  </div>
                )}
                {isColVisible("status") && (
                  <div className="relative flex items-center min-w-0 pr-2">
                    <button
                      type="button"
                      onClick={() => toggleAccountSort("status")}
                      title="点击按连接状态排序（异常待处理账号优先置顶）"
                      className="group/th inline-flex items-center gap-1 min-w-0 text-left hover:text-slate-800 dark:hover:text-slate-200 transition cursor-pointer"
                    >
                      <span className="truncate">连接状态</span>
                      {renderSortIcon("status")}
                    </button>
                    {renderColResizeGrip("status", 88, 300)}
                  </div>
                )}
              </div>

              {filteredAccounts.length === 0 ? (
                <div className="flex flex-1 flex-col items-center justify-center py-8 text-xs text-slate-400 gap-1.5">
                  <Inbox className="h-7 w-7 opacity-30" />
                  <span className="font-medium text-slate-600 dark:text-slate-300">
                    {hasActiveAccountFilter
                      ? "没有符合当前筛选条件的邮箱账号"
                      : "暂无邮箱账号"}
                  </span>
                  {hasActiveAccountFilter ? (
                    <button
                      type="button"
                      onClick={resetAccountFilters}
                      className="md-active-pill md-text-accent md-fs-xs mt-1 rounded-xl border px-3 py-1 font-bold hover:opacity-90 transition cursor-pointer"
                    >
                      清除全部筛选条件
                    </button>
                  ) : (
                    <>
                      <span className="md-fs-sm opacity-80">
                        可将 TXT / CSV / JSON 账号文件直接拖入窗口或按 Ctrl+V 粘贴导入
                      </span>
                      {accounts.length === 0 && (
                        <div className="mt-2 flex flex-wrap items-center justify-center gap-2">
                          <motion.button
                            type="button"
                            whileTap={{ scale: 0.95 }}
                            onClick={handleQuickAddAccount}
                            className="md-accent-gradient inline-flex items-center gap-1 rounded-full px-3.5 py-1.5 text-xs font-bold text-white shadow-2xs hover:opacity-92 transition cursor-pointer"
                          >
                            <Mail className="h-3.5 w-3.5" />
                            <span>+ 添加邮箱</span>
                          </motion.button>
                          <motion.button
                            type="button"
                            whileTap={{ scale: 0.95 }}
                            onClick={handleQuickBatchImport}
                            className="md-hover-accent-border inline-flex items-center gap-1.5 rounded-full border border-slate-200/90 dark:border-white/12 bg-white/90 dark:bg-white/[0.05] px-3.5 py-1.5 text-xs font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-white/10 transition cursor-pointer"
                          >
                            <Upload className="h-3.5 w-3.5 md-text-accent" />
                            <span>批量导入</span>
                          </motion.button>
                        </div>
                      )}
                    </>
                  )}
                </div>
              ) : (
                <div
                  style={{
                    height: `${rowVirtualizer.getTotalSize()}px`,
                    width: "100%",
                    position: "relative",
                  }}
                >
                  {rowVirtualizer.getVirtualItems().map((virtualRow) => {
                    const acc = filteredAccounts[virtualRow.index];
                    const aid = acc.accountId!;
                    const isSelected = aid === selectedAccountId;
                    const isChecked = checkedIds.has(aid);
                    const isRowRevealed =
                      showPlainSecrets || revealedRowIds.has(aid);
                    const stStyle =
                      STATUS_COLORS[acc.status] ?? STATUS_COLORS.disconnected;
                    const serverLabel = isICloudHmeAccount(acc)
                      ? `iCloud Web (${acc.host || "icloud.com"})`
                      : isCfTempMailAccount(acc)
                        ? `CF Worker (${acc.host || "Cloudflare"})`
                        : acc.protocol === "graph"
                          ? "Microsoft Graph"
                          : `${acc.host}:${acc.port}`;

                    return (
                      <div
                        key={aid}
                        style={{
                          position: "absolute",
                          top: 0,
                          left: 0,
                          width: "100%",
                          height: `${virtualRow.size}px`,
                          transform: `translateY(${virtualRow.start}px)`,
                          willChange: "transform",
                          gridTemplateColumns:
                            accountGridSpec.gridTemplateColumns,
                        }}
                        onPointerDown={(e) => beginAccountRowDrag(e, acc)}
                        onClick={(e) => {
                          keyboardZoneRef.current = "accounts";
                          tableParentRef.current?.focus({ preventScroll: true });
                          if (e.shiftKey) {
                            e.preventDefault();
                            toggleOneCheck(aid, virtualRow.index, true);
                            return;
                          }
                          onSelectAccount(aid);
                        }}
                        onDoubleClick={() => props.onOpenStandaloneViewer(acc)}
                        onContextMenu={(e) => {
                          e.preventDefault();
                          keyboardZoneRef.current = "accounts";
                          tableParentRef.current?.focus({ preventScroll: true });
                          onSelectAccount(aid);
                          setMailCtxMenu(null);
                          setGroupCtxMenu(null);
                          setCtxDiagOpen(false);
                          const estW = Math.round(260 * fontMetrics.scale);
                          const estH = Math.round(270 * fontMetrics.scale);
                          const pad = 10;
                          setCtxMenuPos({
                            left:
                              e.clientX + estW > window.innerWidth - pad
                                ? Math.max(pad, window.innerWidth - estW - pad)
                                : e.clientX,
                            top:
                              e.clientY + estH > window.innerHeight - pad
                                ? Math.max(pad, window.innerHeight - estH - pad)
                                : e.clientY,
                          });
                          setCtxMenu({ x: e.clientX, y: e.clientY, account: acc });
                        }}
                        className={`group grid items-center gap-x-2 px-3.5 text-xs border-b border-slate-100/80 dark:border-white/[0.035] transition-colors cursor-pointer ${
                          isSelected
                            ? "md-selected-row"
                            : "hover:bg-slate-50/90 dark:hover:bg-white/[0.025]"
                        }`}
                      >
                        <div
                          className="flex items-center"
                          onClick={(e) => e.stopPropagation()}
                        >
                          <UiRowSelector
                            checked={isChecked}
                            title="单击勾选；按住 Shift 单击可连续区间批量勾选"
                            onChange={(ev) =>
                              toggleOneCheck(
                                aid,
                                virtualRow.index,
                                Boolean(ev?.shiftKey),
                              )
                            }
                          />
                        </div>

                        <div
                          className="min-w-0 flex items-center gap-1.5 font-semibold text-slate-800 dark:text-slate-100"
                          title="单击切换查看该账号邮件，双击打开独立阅读器"
                        >
                          <span data-no-i18n="true" className="truncate">
                            {acc.email}
                          </span>
                          <button
                            type="button"
                            onClick={(e) => {
                              e.stopPropagation();
                              triggerCopyAccountEmail(acc);
                            }}
                            title={
                              copiedEmailId === aid
                                ? `已复制：${acc.email}`
                                : `复制邮箱地址：${acc.email}`
                            }
                            className={`shrink-0 inline-flex h-[1.35rem] w-[1.35rem] items-center justify-center rounded-md border transition cursor-pointer ${
                              copiedEmailId === aid
                                ? "border-emerald-500/45 bg-emerald-500/16 text-emerald-600 dark:text-emerald-300 opacity-100"
                                : "border-slate-200/80 dark:border-white/10 bg-slate-100/75 dark:bg-white/[0.04] text-slate-400 opacity-75 group-hover:opacity-100 hover:text-slate-700 dark:hover:text-slate-200 hover:bg-white dark:hover:bg-white/10 md-hover-accent-border"
                            }`}
                          >
                            <AnimatePresence mode="wait" initial={false}>
                              {copiedEmailId === aid ? (
                                <motion.span
                                  key="copied"
                                  initial={{
                                    scale: 0.45,
                                    opacity: 0,
                                    rotate: -24,
                                  }}
                                  animate={{
                                    scale: 1,
                                    opacity: 1,
                                    rotate: 0,
                                  }}
                                  exit={{ scale: 0.6, opacity: 0 }}
                                  transition={SPRING_FAST}
                                  className="inline-flex items-center justify-center"
                                >
                                  <Check className="h-3 w-3 stroke-[2.75] text-emerald-500" />
                                </motion.span>
                              ) : (
                                <motion.span
                                  key="copy"
                                  initial={{ scale: 0.75, opacity: 0 }}
                                  animate={{ scale: 1, opacity: 1 }}
                                  exit={{ scale: 0.75, opacity: 0 }}
                                  transition={{ duration: 0.11 }}
                                  className="inline-flex items-center justify-center"
                                >
                                  <Copy className="h-3 w-3" />
                                </motion.span>
                              )}
                            </AnimatePresence>
                          </button>
                          {props.onQuickFetchAccount && (
                            <button
                              type="button"
                              disabled={props.quickFetchingIds?.has(aid)}
                              onClick={(e) => {
                                e.stopPropagation();
                                onSelectAccount(aid);
                                props.onQuickFetchAccount?.(aid);
                              }}
                              title={`⚡ 原地极速刷新该账号新邮件 (${acc.email})`}
                              className={`shrink-0 inline-flex items-center justify-center rounded-md border p-1 transition cursor-pointer ${
                                props.quickFetchingIds?.has(aid)
                                  ? "md-active-pill md-text-accent opacity-100"
                                  : "border-slate-200/80 dark:border-white/10 bg-slate-100/75 dark:bg-white/[0.04] text-slate-400 opacity-0 group-hover:opacity-100 hover:text-[var(--md-accent)] hover:bg-white dark:hover:bg-white/10 md-hover-accent-border"
                              }`}
                            >
                              <RefreshCw
                                className={`h-3 w-3 ${
                                  props.quickFetchingIds?.has(aid)
                                    ? "animate-spin"
                                    : ""
                                }`}
                              />
                            </button>
                          )}
                          {acc.realtimeIdle && (
                            <span className="md-fs-2xs inline-flex shrink-0 items-center gap-0.5 rounded bg-emerald-500/15 px-1.5 py-0.5 leading-none font-bold text-emerald-600 dark:text-emerald-300">
                              <Zap className="h-2.5 w-2.5 fill-current" />
                              实时
                            </span>
                          )}
                          {acc.proxyId && (
                            <span className="md-fs-2xs shrink-0 rounded bg-purple-500/15 px-1.5 py-0.5 leading-none font-bold text-purple-600 dark:text-purple-300">
                              代理
                            </span>
                          )}
                          {acc.hasTotp &&
                            (() => {
                              const tp = props.totpPreviews?.[String(aid)];
                              if (tp) {
                                return (
                                  <TotpCountdownChip
                                    code={tp.code}
                                    remainingSeconds={
                                      props.totpRemainingSec as number
                                    }
                                    period={tp.period}
                                    onCopy={() => props.onCopyTotp(aid)}
                                  />
                                );
                              }
                              return (
                                <button
                                  type="button"
                                  onClick={(e) => {
                                    e.stopPropagation();
                                    props.onCopyTotp(aid);
                                  }}
                                  title="单击复制当前 2FA TOTP 动态验证码"
                                  className="md-fs-2xs shrink-0 rounded bg-amber-500/15 px-1.5 py-0.5 leading-none font-bold text-amber-600 dark:text-amber-300 hover:bg-amber-500/25 transition cursor-pointer"
                                >
                                  2FA
                                </button>
                              );
                            })()}
                        </div>

                        {isColVisible("credentials") && (
                          <div
                            className="min-w-0 flex items-center gap-1 overflow-hidden"
                            onClick={(e) => e.stopPropagation()}
                          >
                            {acc.secret || acc.refreshToken ? (
                              <>
                                <button
                                  type="button"
                                  onClick={() => toggleRowSecret(aid)}
                                  title={
                                    isRowRevealed
                                      ? "点击隐藏本行密码与 Token"
                                      : "点击小眼睛查看本行明文密码与 Token"
                                  }
                                  className={`shrink-0 rounded-md p-1 transition cursor-pointer ${
                                    isRowRevealed
                                      ? "md-active-pill md-text-accent"
                                      : "text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8"
                                  }`}
                                >
                                  {isRowRevealed ? (
                                    <Eye className="h-3.5 w-3.5" />
                                  ) : (
                                    <EyeOff className="h-3.5 w-3.5" />
                                  )}
                                </button>

                                {acc.secret ? (
                                  <button
                                    type="button"
                                    onClick={() => {
                                      copyText(
                                        acc.secret ?? "",
                                        "密码 / 授权码",
                                        true,
                                      );
                                      const key = `${aid}:sec`;
                                      setCopiedCredKey(key);
                                      if (copiedCredTimerRef.current !== null) {
                                        window.clearTimeout(copiedCredTimerRef.current);
                                      }
                                      copiedCredTimerRef.current = window.setTimeout(
                                        () => {
                                          copiedCredTimerRef.current = null;
                                          setCopiedCredKey((cur) =>
                                            cur === key ? null : cur,
                                          );
                                        },
                                        1400,
                                      );
                                    }}
                                    title={
                                      isRowRevealed
                                        ? `单击复制密码/应用授权码：${acc.secret}`
                                        : "已隐藏保护（单击直接复制密码，或点左侧小眼睛查看）"
                                    }
                                    className={`md-fs-xs inline-flex min-w-0 max-w-[9rem] items-center gap-1 rounded-md border px-1.5 py-0.5 font-mono transition cursor-pointer ${
                                      copiedCredKey === `${aid}:sec`
                                        ? "border-emerald-500/45 bg-emerald-500/16 text-emerald-700 dark:text-emerald-300"
                                        : "md-hover-accent-border border-slate-200/80 dark:border-white/10 bg-slate-100/80 dark:bg-white/[0.05] text-slate-700 dark:text-slate-200"
                                    }`}
                                  >
                                    <span data-no-i18n="true" className="truncate">
                                      {isRowRevealed ? acc.secret : "••••••"}
                                    </span>
                                    <span className="inline-flex h-3 w-3 shrink-0 items-center justify-center">
                                      <AnimatePresence mode="wait" initial={false}>
                                        {copiedCredKey === `${aid}:sec` ? (
                                          <motion.span
                                            key="copied"
                                            initial={{
                                              scale: 0.45,
                                              opacity: 0,
                                              rotate: -24,
                                            }}
                                            animate={{
                                              scale: 1,
                                              opacity: 1,
                                              rotate: 0,
                                            }}
                                            exit={{ scale: 0.6, opacity: 0 }}
                                            transition={SPRING_FAST}
                                            className="inline-flex items-center justify-center"
                                          >
                                            <Check className="h-2.5 w-2.5 stroke-[2.75] text-emerald-500" />
                                          </motion.span>
                                        ) : (
                                          <motion.span
                                            key="copy"
                                            initial={{ scale: 0.75, opacity: 0 }}
                                            animate={{ scale: 1, opacity: 0.6 }}
                                            exit={{ scale: 0.75, opacity: 0 }}
                                            transition={{ duration: 0.11 }}
                                            className="inline-flex items-center justify-center"
                                          >
                                            <Copy className="h-2.5 w-2.5" />
                                          </motion.span>
                                        )}
                                      </AnimatePresence>
                                    </span>
                                  </button>
                                ) : null}

                                {acc.refreshToken ? (
                                  <div className="inline-flex min-w-0 items-center gap-1">
                                    <button
                                      type="button"
                                      onClick={() => {
                                        copyText(
                                          acc.refreshToken ?? "",
                                          "Refresh Token",
                                          true,
                                        );
                                        const key = `${aid}:rt`;
                                        setCopiedCredKey(key);
                                        if (copiedCredTimerRef.current !== null) {
                                          window.clearTimeout(copiedCredTimerRef.current);
                                        }
                                        copiedCredTimerRef.current = window.setTimeout(
                                          () => {
                                            copiedCredTimerRef.current = null;
                                            setCopiedCredKey((cur) =>
                                              cur === key ? null : cur,
                                            );
                                          },
                                          1400,
                                        );
                                      }}
                                      title={
                                        (isRowRevealed
                                          ? `单击复制最新完整 Refresh Token：\n${acc.refreshToken.slice(0, 80)}…`
                                          : "已隐藏保护（单击直接复制最新 Refresh Token，或点左侧小眼睛查看）") +
                                        (acc.tokenRefreshedAt
                                          ? `\n最近自动刷新：${acc.tokenRefreshedAt.slice(0, 16).replace("T", " ")}`
                                          : "")
                                      }
                                      className={`md-fs-xs inline-flex min-w-0 max-w-[9.5rem] items-center gap-1 rounded-md border px-1.5 py-0.5 font-mono transition cursor-pointer ${
                                        copiedCredKey === `${aid}:rt`
                                          ? "border-emerald-500/45 bg-emerald-500/16 text-emerald-700 dark:text-emerald-300"
                                          : "border-sky-500/25 bg-sky-500/10 text-sky-700 dark:text-sky-300 hover:bg-sky-500/20"
                                      }`}
                                    >
                                      <span className="md-fs-2xs font-sans font-bold opacity-80 shrink-0">
                                        RT
                                      </span>
                                      <span data-no-i18n="true" className="truncate">
                                        {isRowRevealed
                                          ? acc.refreshToken
                                          : "••••••"}
                                      </span>
                                      <span className="inline-flex h-3 w-3 shrink-0 items-center justify-center">
                                        <AnimatePresence mode="wait" initial={false}>
                                          {copiedCredKey === `${aid}:rt` ? (
                                            <motion.span
                                              key="copied"
                                              initial={{
                                                scale: 0.45,
                                                opacity: 0,
                                                rotate: -24,
                                              }}
                                              animate={{
                                                scale: 1,
                                                opacity: 1,
                                                rotate: 0,
                                              }}
                                              exit={{ scale: 0.6, opacity: 0 }}
                                              transition={SPRING_FAST}
                                              className="inline-flex items-center justify-center"
                                            >
                                              <Check className="h-2.5 w-2.5 stroke-[2.75] text-emerald-500" />
                                            </motion.span>
                                          ) : (
                                            <motion.span
                                              key="copy"
                                              initial={{ scale: 0.75, opacity: 0 }}
                                              animate={{ scale: 1, opacity: 0.7 }}
                                              exit={{ scale: 0.75, opacity: 0 }}
                                              transition={{ duration: 0.11 }}
                                              className="inline-flex items-center justify-center"
                                            >
                                              <Copy className="h-2.5 w-2.5" />
                                            </motion.span>
                                          )}
                                        </AnimatePresence>
                                      </span>
                                    </button>
                                    {acc.hasOauth && props.onRefreshOauthTokens && (
                                      <button
                                        type="button"
                                        disabled={props.refreshingTokens}
                                        onClick={() =>
                                          props.onRefreshOauthTokens?.([aid], false)
                                        }
                                        title={
                                          acc.tokenRefreshedAt
                                            ? `立即刷新获取最新 Refresh Token（上次刷新：${acc.tokenRefreshedAt.slice(0, 16).replace("T", " ")}）`
                                            : "立即向微软刷新获取最新 Refresh Token 并加密更新"
                                        }
                                        className="shrink-0 rounded-md p-1 text-emerald-600 dark:text-emerald-400 hover:bg-emerald-500/12 disabled:opacity-40 transition cursor-pointer"
                                      >
                                        <RefreshCw className="h-3 w-3" />
                                      </button>
                                    )}
                                  </div>
                                ) : null}
                              </>
                            ) : isICloudHmeAccount(acc) ? (
                              props.onOpenICloudHme ? (
                                <button
                                  type="button"
                                  onClick={() => props.onOpenICloudHme?.()}
                                  title="通过 iCloud Web 会话 Cookie 免密直连拉取邮件（点击打开 iCloud 隐藏别名工作台）"
                                  className="md-fs-xs inline-flex items-center gap-1 rounded-md border border-cyan-500/30 bg-cyan-500/10 px-2 py-0.5 font-semibold text-cyan-700 dark:text-cyan-300 hover:bg-cyan-500/18 transition cursor-pointer"
                                >
                                  <Cloud className="h-2.5 w-2.5 shrink-0" />
                                  <span className="truncate">Cookie 免密直连</span>
                                </button>
                              ) : (
                                <span
                                  title="通过 iCloud Web 会话 Cookie 免密直连拉取邮件"
                                  className="md-fs-xs inline-flex items-center gap-1 rounded-md border border-cyan-500/25 bg-cyan-500/8 px-2 py-0.5 font-semibold text-cyan-700 dark:text-cyan-300"
                                >
                                  <Cloud className="h-2.5 w-2.5 shrink-0" />
                                  <span className="truncate">Cookie 免密直连</span>
                                </span>
                              )
                            ) : isCfTempMailAccount(acc) ? (
                              props.onOpenCfTempMail ? (
                                <button
                                  type="button"
                                  onClick={() => props.onOpenCfTempMail?.()}
                                  title="通过自建 Cloudflare Worker JWT 免密拉取邮件（点击打开 CF 临时邮工作台）"
                                  className="md-fs-xs inline-flex items-center gap-1 rounded-md border border-orange-500/30 bg-orange-500/10 px-2 py-0.5 font-semibold text-orange-700 dark:text-orange-300 hover:bg-orange-500/18 transition cursor-pointer"
                                >
                                  <Cloud className="h-2.5 w-2.5 shrink-0" />
                                  <span className="truncate">Worker 免密直连</span>
                                </button>
                              ) : (
                                <span
                                  title="通过自建 Cloudflare Worker JWT 免密拉取邮件"
                                  className="md-fs-xs inline-flex items-center gap-1 rounded-md border border-orange-500/25 bg-orange-500/8 px-2 py-0.5 font-semibold text-orange-700 dark:text-orange-300"
                                >
                                  <Cloud className="h-2.5 w-2.5 shrink-0" />
                                  <span className="truncate">Worker 免密直连</span>
                                </span>
                              )
                            ) : (
                              <span className="md-fs-sm text-slate-400">—</span>
                            )}
                          </div>
                        )}

                        {isColVisible("note") && (
                          <div
                            className="min-w-0 overflow-hidden"
                            onClick={(e) => e.stopPropagation()}
                          >
                            {acc.note ? (
                              <button
                                type="button"
                                onClick={() => handleEditAccountNote(acc)}
                                title={`备注：${acc.note}（点击修改）`}
                                className="md-fs-xs md-hover-accent-border inline-flex max-w-full items-center gap-1 rounded-md border border-slate-200/80 dark:border-white/10 bg-slate-100/75 dark:bg-white/[0.05] px-1.5 py-0.5 text-slate-700 dark:text-slate-200 transition cursor-pointer"
                              >
                                <span data-no-i18n="true" className="truncate">
                                  {acc.note}
                                </span>
                              </button>
                            ) : (
                              <button
                                type="button"
                                onClick={() => handleEditAccountNote(acc)}
                                title="点击为此邮箱添加备注说明"
                                className="md-fs-xs inline-flex items-center rounded-md px-1.5 py-0.5 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-700 dark:hover:text-slate-200 transition cursor-pointer"
                              >
                                <span className="text-slate-300 dark:text-slate-600 group-hover:hidden select-none">
                                  —
                                </span>
                                <span className="hidden group-hover:inline">
                                  + 备注
                                </span>
                              </button>
                            )}
                          </div>
                        )}

                        {isColVisible("provider") && (
                          <div className="min-w-0 overflow-hidden">
                            <ProviderBadge
                              provider={acc.provider}
                              oauthProvider={acc.oauthProvider}
                            />
                          </div>
                        )}
                        {isColVisible("protocol") && (
                          <div className="md-fs-xs min-w-0 truncate uppercase font-bold text-slate-400">
                            {isICloudHmeAccount(acc)
                              ? "WEB"
                              : isCfTempMailAccount(acc)
                                ? "API"
                                : acc.protocol}
                          </div>
                        )}
                        {isColVisible("server") && (
                          <div
                            data-no-i18n="true"
                            className="md-fs-sm min-w-0 truncate text-slate-500 dark:text-slate-400 font-mono"
                          >
                            {serverLabel}
                          </div>
                        )}
                        {isColVisible("tags") && (
                          <div className="min-w-0 flex items-center gap-1 overflow-hidden">
                            {acc.tags.length === 0 ? (
                              <span className="md-fs-xs text-slate-300 dark:text-slate-600 select-none">
                                —
                              </span>
                            ) : (
                              acc.tags.slice(0, 2).map((t) => (
                                <span
                                  key={t.tagId}
                                  className="md-fs-xs inline-flex items-center gap-1 truncate rounded-full px-1.5 py-0.5 bg-slate-100 dark:bg-white/8 text-slate-600 dark:text-slate-300"
                                >
                                  <span
                                    className="h-1.5 w-1.5 shrink-0 rounded-full"
                                    style={{ backgroundColor: t.color }}
                                  />
                                  <span data-no-i18n="true" className="truncate">
                                    {t.name}
                                  </span>
                                </span>
                              ))
                            )}
                          </div>
                        )}
                        {isColVisible("lastFetch") && (
                          <div
                            className="md-fs-sm min-w-0 truncate tabular-nums text-slate-400"
                            title={
                              acc.lastFetchAt
                                ? `最近同步：${formatFullLocalTime(acc.lastFetchAt)}`
                                : undefined
                            }
                          >
                            {formatSmartLocalTime(acc.lastFetchAt)}
                          </div>
                        )}
                        {isColVisible("status") && (
                          <div
                            className="min-w-0 truncate"
                            title={acc.statusDetail || acc.statusLabel}
                          >
                            <span
                              className={`md-fs-sm inline-flex max-w-full items-center gap-1.5 rounded-full px-2.5 py-0.5 font-semibold ${stStyle.bg} ${stStyle.text}`}
                            >
                              {acc.status === "connecting" ? (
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
                              ) : (
                                <span
                                  className="h-1.5 w-1.5 shrink-0 rounded-full"
                                  style={{ backgroundColor: stStyle.dot }}
                                />
                              )}
                              <span className="truncate">{acc.statusLabel}</span>
                            </span>
                          </div>
                        )}
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          </div>
        </div>

        {/* 拖拽分隔条 2：上下账号表与信件阅读区高度（支持双击恢复默认比例） */}
        <div
          title="拖拽调整上下分栏比例 · 双击恢复默认黄金比例"
          onMouseDown={() => setActiveDrag("vertical")}
          onDoubleClick={() => {
            setTopPaneRatio(46);
            localStorage.setItem("md.topRatio", "46");
            onToast("已恢复默认上下分栏比例");
          }}
          className={`md-resizer-y ${activeDrag === "vertical" ? "dragging" : ""}`}
        />

        {/* 右下：邮件列表 + Spark 风格隔离阅读器 */}
        <div className="flex-1 flex min-h-[180px] overflow-hidden">
          {/* 邮件列表栏（随字号自动保底最小宽度） */}
          <div
            ref={mailPaneRef}
            onMouseDownCapture={() => {
              keyboardZoneRef.current = "mails";
            }}
            onFocusCapture={() => {
              keyboardZoneRef.current = "mails";
            }}
            style={{ width: `${effectiveMailListWidth}px` }}
            className="md-pane-1 shrink-0 flex flex-col"
          >
            {/* 顶栏：宽裕标题 + 一体化紧凑操作胶囊槽（不挤压标题、不混杂多种按钮框型） */}
            <div className="flex min-h-[2.5rem] items-center justify-between gap-2 px-3 py-1.5 border-b border-slate-200/70 dark:border-white/[0.06]">
              <div className="flex items-center gap-1.5 min-w-0 flex-1">
                <span
                  data-no-i18n={activeAccount ? "true" : undefined}
                  title={activeAccount ? activeAccount.email : "全部收件"}
                  className="truncate text-xs font-bold text-slate-800 dark:text-slate-100"
                >
                  {activeAccount ? activeAccount.email : "全部收件"}
                </span>
                {activeAccount ? (
                  <button
                    type="button"
                    onClick={() => onSelectAccount(null)}
                    title="切回查看全部邮箱的邮件"
                    className="md-fs-2xs shrink-0 inline-flex items-center gap-0.5 rounded-md border border-slate-200/80 dark:border-white/10 bg-slate-100/70 dark:bg-white/[0.05] px-1.5 py-0.5 font-semibold text-slate-500 hover:bg-slate-200/70 dark:hover:bg-white/10 hover:text-slate-800 dark:hover:text-white transition cursor-pointer"
                  >
                    <X className="h-2.5 w-2.5" />
                    全部
                  </button>
                ) : (
                  <span className="md-fs-2xs shrink-0 rounded-full bg-slate-100 dark:bg-white/[0.07] px-1.5 py-0.5 font-semibold tabular-nums text-slate-500 dark:text-slate-400">
                    {visibleMessages.length}
                  </span>
                )}
              </div>

              <div className="inline-flex items-center gap-0.5 shrink-0 rounded-xl border border-slate-200/80 dark:border-white/10 bg-slate-50/80 dark:bg-white/[0.035] p-0.5">
                {activeAccount?.accountId && props.onQuickFetchAccount && (
                  <button
                    type="button"
                    disabled={props.quickFetchingIds?.has(
                      activeAccount.accountId,
                    )}
                    onClick={() =>
                      props.onQuickFetchAccount?.(activeAccount.accountId!)
                    }
                    title="原地极速刷新此邮箱新邮件 (快捷键 F5)"
                    className="rounded-lg p-1 text-slate-500 dark:text-slate-400 hover:bg-white dark:hover:bg-white/10 hover:text-[var(--md-accent)] disabled:opacity-45 transition cursor-pointer"
                  >
                    <RefreshCw
                      className={`h-3.5 w-3.5 ${
                        props.quickFetchingIds?.has(activeAccount.accountId)
                          ? "animate-spin text-[var(--md-accent)]"
                          : ""
                      }`}
                    />
                  </button>
                )}

                {mailViewFilter === "junk" &&
                  junkCountInScope > 0 &&
                  (props.onClearJunkMessages || props.onDeleteMessages) && (
                    <button
                      type="button"
                      onClick={async () => {
                        if (
                          selectedAccountId != null &&
                          activeAccount &&
                          isICloudHmeAccount(activeAccount) &&
                          props.onDeleteMessages
                        ) {
                          const junkIds = messages
                            .filter((m) => classifyFolderKind(m.folder) === "junk")
                            .map((m) => m.messageId);
                          openMailDeleteModal(
                            junkIds,
                            `当前别名下的 ${junkIds.length} 封垃圾箱邮件`,
                          );
                          return;
                        }
                        if (!props.onClearJunkMessages) return;
                        const ok = await dialog.confirm({
                          title: "清空本地垃圾箱邮件",
                          message: selectedAccountId
                            ? `确认清空当前账号本地归档的 ${junkCountInScope} 封垃圾箱邮件吗？（不会删除远端服务器上的邮件）`
                            : `确认清空本地归档的全部 ${junkCountInScope} 封垃圾箱邮件吗？（不会删除远端服务器上的邮件）`,
                          confirmLabel: "确认清空",
                          danger: true,
                        });
                        if (ok) {
                          props.onClearJunkMessages?.(selectedAccountId);
                        }
                      }}
                      title={`一键清空垃圾箱 (${junkCountInScope} 封)`}
                      className="md-fs-2xs inline-flex items-center gap-0.5 rounded-lg px-1.5 py-1 font-semibold text-red-600 dark:text-red-400 hover:bg-red-500/12 transition cursor-pointer"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                      <span>清空</span>
                    </button>
                  )}

                {unreadCountInScope > 0 && (
                  <button
                    type="button"
                    onClick={() => {
                      if (
                        selectedAccountId != null &&
                        activeAccount &&
                        isICloudHmeAccount(activeAccount) &&
                        props.onBatchSetMessagesRead
                      ) {
                        const unreadIds = messages
                          .filter((m) => !m.isRead)
                          .map((m) => m.messageId);
                        if (unreadIds.length > 0) {
                          props.onBatchSetMessagesRead(unreadIds, true);
                        }
                        return;
                      }
                      props.onMarkAllRead(selectedAccountId);
                    }}
                    title={`全部标为已读（当前 ${unreadCountInScope} 封未读）`}
                    className="rounded-lg p-1 text-slate-500 dark:text-slate-400 hover:bg-white dark:hover:bg-white/10 hover:text-slate-800 dark:hover:text-white transition cursor-pointer"
                  >
                    <CheckCheck className="h-3.5 w-3.5" />
                  </button>
                )}

                {uniqueActionLinksInScope.length > 0 && (
                  <button
                    type="button"
                    disabled={visitingScopeLinks}
                    onClick={handleBatchVisitScopeLinks}
                    title={`一键后台静默激活当前列表提取的 ${uniqueActionLinksInScope.length} 条验证链接（支持代理池轮换）`}
                    className="md-fs-2xs inline-flex items-center gap-0.5 rounded-lg px-1.5 py-1 font-bold text-indigo-600 dark:text-indigo-300 hover:bg-indigo-500/12 disabled:opacity-45 transition cursor-pointer tabular-nums"
                  >
                    <Zap className="h-3 w-3 shrink-0" />
                    <span>
                      {visitingScopeLinks
                        ? "…"
                        : uniqueActionLinksInScope.length}
                    </span>
                  </button>
                )}

                {visibleMessages.length > 0 && props.onDeleteMessages && (
                  <button
                    type="button"
                    onClick={() => {
                      if (mailBatchMode || checkedMailIds.size > 0) {
                        setMailBatchMode(false);
                        setCheckedMailIds(new Set());
                        lastCheckedMailIdxRef.current = null;
                      } else {
                        setMailBatchMode(true);
                      }
                    }}
                    title={
                      mailBatchMode || checkedMailIds.size > 0
                        ? "退出批量勾选模式"
                        : "批量勾选管理（支持全选、Shift 连选、批量删除、批量已读/星标）"
                    }
                    className={`rounded-lg p-1 transition cursor-pointer ${
                      mailBatchMode || checkedMailIds.size > 0
                        ? "md-active-pill md-text-accent"
                        : "text-slate-500 dark:text-slate-400 hover:bg-white dark:hover:bg-white/10 hover:text-slate-800 dark:hover:text-white"
                    }`}
                  >
                    <ListChecks className="h-3.5 w-3.5" />
                  </button>
                )}

                <span className="mx-0.5 h-3.5 w-px bg-slate-200/80 dark:bg-white/10" />

                <button
                  type="button"
                  onClick={() => props.onOpenContentFilter(selectedAccountId)}
                  title="多条件组合筛选、前后特征词截取、批量导出附件与批删"
                  className="md-text-accent md-fs-xs inline-flex items-center gap-1 rounded-lg px-2 py-1 font-semibold hover:bg-white dark:hover:bg-white/10 transition cursor-pointer whitespace-nowrap"
                >
                  <Filter className="h-3 w-3 shrink-0" />
                  <span>提取</span>
                </button>
              </div>
            </div>

            <div className="px-2.5 py-2 space-y-1.5 border-b border-slate-100 dark:border-white/[0.05]">
              <div className="relative">
                <Search className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-slate-400" />
                <input
                  value={messageQuery}
                  onChange={(e) => onMessageQueryChange(e.target.value)}
                  placeholder="搜索主题、发件人或验证码…"
                  className="md-input w-full rounded-xl border border-slate-200/80 dark:border-white/10 bg-slate-50/90 dark:bg-white/[0.04] pl-8 pr-7 py-1 text-xs text-slate-800 dark:text-slate-100"
                />
                {messageQuery && (
                  <button
                    type="button"
                    onClick={() => onMessageQueryChange("")}
                    title="清空邮件搜索词"
                    className="absolute right-2 top-1/2 -translate-y-1/2 rounded-md p-0.5 text-slate-400 hover:bg-slate-200/70 dark:hover:bg-white/10 hover:text-slate-700 dark:hover:text-slate-200 transition cursor-pointer"
                  >
                    <X className="h-3 w-3" />
                  </button>
                )}
              </div>

              {/* 多语言自适应分段快速筛选槽（全部 / 接码 / 未读 / 垃圾 / 已发 / ★） */}
              <LayoutGroup id="mail-filter-group">
                <div className="md-fs-xs relative flex w-full flex-wrap items-center gap-0.5 rounded-xl bg-slate-100/90 dark:bg-white/[0.045] p-0.5 select-none">
                  {(
                    [
                      { id: "all", text: "全部", count: messages.length },
                      { id: "otp", text: "接码", count: otpCountInScope },
                      { id: "unread", text: "未读", count: unreadCountInScope },
                      { id: "junk", text: "垃圾", count: junkCountInScope },
                      { id: "sent", text: "已发", count: sentCountInScope },
                      { id: "starred", text: "★", count: starredCountInScope },
                    ] as const
                  ).map((seg) => {
                    const active = mailViewFilter === seg.id;
                    const showCount =
                      seg.id === "all" ? active && seg.count > 0 : seg.count > 0;
                    return (
                      <button
                        key={seg.id}
                        type="button"
                        onClick={() => setMailViewFilter(seg.id)}
                        title={
                          seg.id === "starred"
                            ? `星标收藏 (${seg.count})`
                            : `${seg.text} (${seg.count})`
                        }
                        className={`relative min-w-0 overflow-hidden rounded-lg px-1 py-1 text-center font-semibold transition cursor-pointer whitespace-nowrap ${
                          seg.id === "starred"
                            ? "flex-[0.65_1_1.6rem]"
                            : "flex-[1_1_2.35rem]"
                        } ${
                          active
                            ? "md-text-accent"
                            : "text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
                        }`}
                      >
                        {active && (
                          <motion.div
                            layoutId="mailFilterPill"
                            transition={SPRING_FAST}
                            className="md-pane-1 absolute inset-0 rounded-lg shadow-2xs border border-slate-200/70 dark:border-white/10"
                          />
                        )}
                        <span className="relative z-10 flex max-w-full min-w-0 items-center justify-center gap-0.5">
                          <span className="truncate">{seg.text}</span>
                          {showCount && (
                            <span className="md-fs-2xs shrink-0 tabular-nums opacity-75">
                              {seg.count}
                            </span>
                          )}
                        </span>
                      </button>
                    );
                  })}
                </div>
              </LayoutGroup>

              {/* 真实泛解析域名邮箱（Catch-All *@domain.com / +别名）下拉归集器（零横向滚动条） */}
              {catchAllSubBoxes.length > 0 && (
                <div className="flex items-center gap-1.5">
                  <UiSelect
                    size="sm"
                    className="flex-1 min-w-0"
                    value={selectedCatchAllSub}
                    onChange={setSelectedCatchAllSub}
                    options={[
                      {
                        value: "",
                        label: `泛解析子号：全部 (${catchAllSubBoxes.length} 个子号)`,
                      },
                      ...catchAllSubBoxes.map((item) => ({
                        value: item.sub,
                        label: item.sub,
                        badge: `${item.count}`,
                        noI18n: true,
                      })),
                    ]}
                  />
                  {selectedCatchAllSub && (
                    <button
                      type="button"
                      onClick={() =>
                        handleCopyDirectApiCodeUrl({
                          catchAllSub: selectedCatchAllSub,
                        })
                      }
                      title={`复制子邮箱 [${selectedCatchAllSub}] 的专属取码 API 直链`}
                      className="md-fs-2xs shrink-0 inline-flex items-center gap-1 rounded-xl border border-emerald-500/35 bg-emerald-500/12 px-2 py-1 font-bold text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/20 cursor-pointer"
                    >
                      <Link2 className="h-3 w-3" />
                      API直链
                    </button>
                  )}
                </div>
              )}
            </div>

            {/* 邮件多选批量操作胶囊栏（支持全选、批量已读/未读/星标、批量删除与一键清空当前筛选列表） */}
            <AnimatePresence initial={false}>
              {(mailBatchMode || checkedVisibleMailIds.length > 0) &&
                visibleMessages.length > 0 && (
                  <motion.div
                    key="mail-batch-toolbar"
                    initial={{ height: 0, opacity: 0 }}
                    animate={{ height: "auto", opacity: 1 }}
                    exit={{ height: 0, opacity: 0 }}
                    transition={{ duration: 0.16, ease: "easeOut" }}
                    className="overflow-hidden border-b border-slate-200/70 dark:border-white/[0.07]"
                  >
                    <div className="md-pane-subtle flex flex-wrap items-center justify-between gap-1.5 px-2.5 py-1.5 text-xs">
                      <div
                        onClick={toggleAllVisibleMails}
                        className="inline-flex items-center gap-1.5 cursor-pointer select-none"
                      >
                        <UiRowSelector
                          checked={allVisibleMailsChecked}
                          indeterminate={someVisibleMailsChecked}
                          onChange={toggleAllVisibleMails}
                          title="全选 / 取消全选当前列表邮件"
                        />
                        <span className="md-fs-xs font-bold text-slate-700 dark:text-slate-200 tabular-nums">
                          {checkedVisibleMailIds.length > 0
                            ? `已选 ${checkedVisibleMailIds.length}/${visibleMessages.length}`
                            : `全选 (${visibleMessages.length})`}
                        </span>
                      </div>

                      <div className="flex flex-wrap items-center gap-1">
                        {checkedVisibleMailIds.length > 0 ? (
                          <>
                            {props.onBatchSetMessagesRead && (
                              <>
                                <button
                                  type="button"
                                  onClick={() =>
                                    props.onBatchSetMessagesRead?.(
                                      checkedVisibleMailIds,
                                      true,
                                    )
                                  }
                                  className="md-fs-2xs rounded-lg border border-slate-200/85 dark:border-white/10 bg-white dark:bg-white/[0.04] px-2 py-0.5 font-semibold text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                                >
                                  已读
                                </button>
                                <button
                                  type="button"
                                  onClick={() =>
                                    props.onBatchSetMessagesRead?.(
                                      checkedVisibleMailIds,
                                      false,
                                    )
                                  }
                                  className="md-fs-2xs rounded-lg border border-slate-200/85 dark:border-white/10 bg-white dark:bg-white/[0.04] px-2 py-0.5 font-semibold text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                                >
                                  未读
                                </button>
                              </>
                            )}
                            {props.onBatchSetMessagesStar && (
                              <button
                                type="button"
                                onClick={() =>
                                  props.onBatchSetMessagesStar?.(
                                    checkedVisibleMailIds,
                                    true,
                                  )
                                }
                                title="批量标上星标"
                                className="md-fs-2xs rounded-lg border border-slate-200/85 dark:border-white/10 bg-white dark:bg-white/[0.04] px-1.5 py-0.5 font-semibold text-amber-500 hover:bg-amber-500/10 cursor-pointer"
                              >
                                ★
                              </button>
                            )}
                            {props.onExportMessagesHtml && (
                              <button
                                type="button"
                                onClick={() =>
                                  props.onExportMessagesHtml?.(
                                    checkedVisibleMailIds,
                                  )
                                }
                                title="批量将所选邮件导出为独立可打印 .html 归档文件"
                                className="md-fs-2xs inline-flex items-center gap-1 rounded-lg border border-slate-200/85 dark:border-white/10 bg-white dark:bg-white/[0.04] px-2 py-0.5 font-semibold text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                              >
                                <FileCode className="h-3 w-3 text-indigo-500" />
                                导出HTML
                              </button>
                            )}
                            <button
                              type="button"
                              onClick={() =>
                                openMailDeleteModal(
                                  checkedVisibleMailIds,
                                  `已勾选的 ${checkedVisibleMailIds.length} 封邮件`,
                                )
                              }
                              className="md-fs-2xs inline-flex items-center gap-1 rounded-lg border border-red-300/80 dark:border-red-500/35 bg-red-500/12 px-2 py-0.5 font-bold text-red-600 dark:text-red-400 hover:bg-red-500/20 cursor-pointer"
                            >
                              <Trash2 className="h-3 w-3" />
                              删除 ({checkedVisibleMailIds.length})
                            </button>
                          </>
                        ) : (
                          <button
                            type="button"
                            onClick={() =>
                              openMailDeleteModal(
                                visibleMessages.map((m) => m.messageId),
                                `当前列表全部 ${visibleMessages.length} 封邮件`,
                              )
                            }
                            className="md-fs-2xs inline-flex items-center gap-1 rounded-lg border border-red-300/80 dark:border-red-500/35 bg-red-500/10 px-2 py-0.5 font-bold text-red-600 dark:text-red-400 hover:bg-red-500/18 cursor-pointer"
                          >
                            <Trash2 className="h-3 w-3" />
                            清空当前列表 ({visibleMessages.length})
                          </button>
                        )}
                      </div>
                    </div>
                  </motion.div>
                )}
            </AnimatePresence>

            <div
              ref={mailListParentRef}
              tabIndex={0}
              onScroll={() => {
                if (mailCtxMenu) setMailCtxMenu(null);
              }}
              className="flex-1 overflow-y-auto p-1.5 relative outline-none"
            >
              {visibleMessages.length === 0 ? (
                <div className="flex h-full flex-col items-center justify-center p-4 text-center text-xs text-slate-400 gap-1.5">
                  <Mail className="h-6 w-6 opacity-30" />
                  <span>
                    {messageQuery.trim()
                      ? `未找到包含“${messageQuery.trim()}”的邮件`
                      : mailViewFilter === "otp"
                        ? "当前列表中暂未提取到含验证码或验证链接的邮件"
                        : mailViewFilter === "unread"
                          ? "太棒了，当前没有未读邮件"
                        : mailViewFilter === "junk"
                          ? "当前垃圾箱暂无邮件（点击“并发取件”自动同步垃圾箱）"
                          : mailViewFilter === "sent"
                            ? "当前暂无已发送或发件归档记录"
                            : mailViewFilter === "starred"
                              ? "暂无星标收藏邮件"
                              : "暂无邮件记录"}
                  </span>
                  {(messageQuery.trim() ||
                    mailViewFilter !== "all" ||
                    Boolean(selectedCatchAllSub)) && (
                    <button
                      type="button"
                      onClick={() => {
                        onMessageQueryChange("");
                        setMailViewFilter("all");
                        setSelectedCatchAllSub("");
                      }}
                      className="md-active-pill md-text-accent md-fs-xs mt-1 rounded-xl border px-3 py-1 font-bold hover:opacity-90 transition cursor-pointer"
                    >
                      查看全部邮件
                    </button>
                  )}
                </div>
              ) : (
                <div
                  key={`${selectedAccountId ?? "all"}:${mailViewFilter}`}
                  className="md-maillist-switch-anim"
                  style={{
                    height: `${mailVirtualizer.getTotalSize()}px`,
                    width: "100%",
                    position: "relative",
                  }}
                >
                  {mailVirtualizer.getVirtualItems().map((virtualItem) => {
                    const m = visibleMessages[virtualItem.index];
                    const active =
                      (props.selectedMessageId ??
                        selectedMessageDetail?.summary.messageId) === m.messageId;
                    const msgStamp = m.receivedAt || m.createdAt;
                    return (
                      <div
                        key={m.messageId}
                        data-index={virtualItem.index}
                        ref={measureMailRowRef}
                        style={{
                          position: "absolute",
                          top: 0,
                          left: 0,
                          width: "100%",
                          transform: `translateY(${virtualItem.start}px)`,
                        }}
                        className="pb-1"
                      >
                        <div
                          onClick={(e) => {
                            if (e.shiftKey || e.ctrlKey || e.metaKey) {
                              e.preventDefault();
                              setMailBatchMode(true);
                              toggleOneMailCheck(
                                m.messageId,
                                virtualItem.index,
                                e.shiftKey,
                              );
                              return;
                            }
                            if (mailBatchMode) {
                              toggleOneMailCheck(
                                m.messageId,
                                virtualItem.index,
                                false,
                              );
                              return;
                            }
                            onSelectMessage(m.messageId);
                          }}
                          onContextMenu={(e) => {
                            e.preventDefault();
                            setCtxMenu(null);
                            const estW = Math.round(248 * fontMetrics.scale);
                            const estH = Math.round(340 * fontMetrics.scale);
                            const pad = 10;
                            setMailCtxMenuPos({
                              left:
                                e.clientX + estW > window.innerWidth - pad
                                  ? Math.max(pad, window.innerWidth - estW - pad)
                                  : e.clientX,
                              top:
                                e.clientY + estH > window.innerHeight - pad
                                  ? Math.max(pad, window.innerHeight - estH - pad)
                                  : e.clientY,
                            });
                            setMailCtxMenu({
                              x: e.clientX,
                              y: e.clientY,
                              mail: m,
                            });
                          }}
                          onDoubleClick={() => {
                            const owner =
                              activeAccount ??
                              accounts.find((a) => a.accountId === m.accountId);
                            if (owner) {
                              props.onOpenStandaloneViewer(owner, m.messageId);
                            }
                          }}
                          className={`group relative overflow-hidden rounded-xl px-2.5 py-2 transition cursor-pointer border ${
                            checkedMailIds.has(m.messageId)
                              ? "md-selected-row border-[var(--md-accent)]/40"
                              : active
                                ? "md-active-pill pl-3"
                                : "border-slate-200/45 dark:border-white/[0.04] bg-white/40 dark:bg-white/[0.012] hover:border-slate-200/90 dark:hover:border-white/[0.09] hover:bg-slate-100/75 dark:hover:bg-white/[0.038]"
                          }`}
                        >
                          {active && !checkedMailIds.has(m.messageId) && (
                            <span
                              className="pointer-events-none absolute left-0 top-2 bottom-2 w-[3px] rounded-r-full"
                              style={{ backgroundColor: "var(--md-accent)" }}
                            />
                          )}
                          <div className="flex items-center justify-between gap-1.5">
                            <div className="flex items-center gap-1.5 min-w-0">
                              {(mailBatchMode || checkedMailIds.size > 0) && (
                                <UiRowSelector
                                  checked={checkedMailIds.has(m.messageId)}
                                  title="单击勾选；按住 Shift 单击可连续区间批量勾选"
                                  onChange={(ev) =>
                                    toggleOneMailCheck(
                                      m.messageId,
                                      virtualItem.index,
                                      Boolean(ev?.shiftKey),
                                    )
                                  }
                                />
                              )}
                              {!m.isRead && (
                                <span
                                  title="未读邮件"
                                  className="md-dot-accent h-2 w-2 shrink-0 rounded-full"
                                />
                              )}
                              <span
                                data-no-i18n={m.subject ? "true" : undefined}
                                className={`truncate text-xs ${
                                  !m.isRead
                                    ? "font-extrabold text-slate-950 dark:text-white"
                                    : "font-semibold text-slate-700 dark:text-slate-200"
                                }`}
                              >
                                {m.subject || "（无主题）"}
                              </span>
                            </div>
                            <div className="flex items-center gap-1 shrink-0">
                              <button
                                type="button"
                                title={m.isStarred ? "取消星标 (S)" : "设为星标 (S)"}
                                onClick={(e) => {
                                  e.stopPropagation();
                                  props.onToggleMessageStar(
                                    m.messageId,
                                    !m.isStarred,
                                  );
                                }}
                                className={`rounded p-0.5 transition cursor-pointer ${
                                  m.isStarred
                                    ? "text-amber-400"
                                    : "text-slate-300 dark:text-slate-600 opacity-0 group-hover:opacity-100 hover:text-amber-400"
                                }`}
                              >
                                <Star
                                  className={`h-3.5 w-3.5 ${
                                    m.isStarred ? "fill-amber-400" : ""
                                  }`}
                                />
                              </button>
                              {props.onDeleteMessages && (
                                <button
                                  type="button"
                                  title="删除此邮件 (支持选择同步删除服务器原件)"
                                  onClick={(e) => {
                                    e.stopPropagation();
                                    openMailDeleteModal(
                                      [m.messageId],
                                      m.subject || "（无主题）",
                                    );
                                  }}
                                  className="rounded p-0.5 text-slate-300 dark:text-slate-600 opacity-0 group-hover:opacity-100 hover:bg-red-500/12 hover:text-red-500 transition cursor-pointer"
                                >
                                  <Trash2 className="h-3.5 w-3.5" />
                                </button>
                              )}
                              {(() => {
                                const fk = classifyFolderKind(m.folder);
                                if (fk === "junk") {
                                  return (
                                    <span className="md-fs-xs rounded-md bg-amber-500/15 px-1.5 py-0.5 leading-none font-bold text-amber-600 dark:text-amber-300">
                                      垃圾箱
                                    </span>
                                  );
                                }
                                if (fk === "sent") {
                                  return (
                                    <span className="md-fs-xs rounded-md bg-cyan-500/15 px-1.5 py-0.5 leading-none font-bold text-cyan-700 dark:text-cyan-300">
                                      已发送
                                    </span>
                                  );
                                }
                                  if (
                                    fk !== "inbox" &&
                                    m.folder &&
                                    m.folder.toUpperCase() !== "INBOX"
                                  ) {
                                    return (
                                      <span
                                        data-no-i18n="true"
                                        className="md-fs-xs rounded-md bg-slate-100 dark:bg-white/8 px-1.5 py-0.5 leading-none text-slate-500 dark:text-slate-400"
                                      >
                                        {m.folder}
                                      </span>
                                    );
                                  }
                                  return null;
                                })()}
                              </div>
                            </div>

                            <div className="md-fs-sm mt-1 flex items-center justify-between gap-2 min-w-0 text-slate-500 dark:text-slate-400">
                              <div className="flex items-center gap-1.5 min-w-0">
                                {(!activeAccount ||
                                  (isICloudHmeAccount(activeAccount) &&
                                    m.accountEmail &&
                                    m.accountEmail.toLowerCase() !==
                                      activeAccount.email.toLowerCase())) &&
                                  m.accountEmail && (
                                    <span
                                      data-no-i18n="true"
                                      title={
                                        activeAccount
                                          ? `来源接收邮箱：${m.accountEmail}`
                                          : `归属收件邮箱：${m.accountEmail}`
                                      }
                                      className="md-fs-2xs shrink-0 max-w-[9.5rem] truncate rounded bg-slate-200/75 dark:bg-white/[0.07] px-1.5 py-0.5 leading-none font-semibold text-slate-600 dark:text-slate-300"
                                    >
                                      {m.accountEmail}
                                    </span>
                                  )}
                                {(() => {
                                  const genuineSub = extractGenuineCatchAllSub(
                                    m,
                                    activeAccount?.email,
                                  );
                                  if (!genuineSub) return null;
                                  return (
                                    <button
                                      type="button"
                                      onClick={(e) => {
                                        e.stopPropagation();
                                        setSelectedCatchAllSub((cur) =>
                                          cur.toLowerCase() ===
                                          genuineSub.toLowerCase()
                                            ? ""
                                            : genuineSub,
                                        );
                                      }}
                                      title={`泛解析投递子号：${genuineSub}（点击按此子号过滤）`}
                                      className="md-fs-2xs shrink-0 max-w-[8.8rem] truncate rounded bg-violet-500/15 px-1.5 py-0.5 leading-none font-mono font-semibold text-violet-700 dark:text-violet-300 hover:bg-violet-500/25 cursor-pointer"
                                    >
                                      {tr("子号")}{" "}
                                      <span data-no-i18n="true">{genuineSub}</span>
                                    </button>
                                  );
                                })()}
                                {(() => {
                                  const isSentRow =
                                    classifyFolderKind(m.folder) === "sent" &&
                                    m.recipients.length > 0;
                                  if (isSentRow) {
                                    return (
                                      <span
                                        data-no-i18n="true"
                                        title={m.recipients.join(", ")}
                                        className="truncate"
                                      >
                                        {`${tr("发往：")}${m.recipients.join(", ")}`}
                                      </span>
                                    );
                                  }
                                  const rawSender = !activeAccount
                                    ? m.senderName?.trim() ||
                                      m.sender?.trim() ||
                                      m.senderDisplay
                                    : m.senderDisplay;
                                  return (
                                    <span
                                      data-no-i18n={rawSender ? "true" : undefined}
                                      title={m.senderDisplay || undefined}
                                      className="truncate"
                                    >
                                      {rawSender || "未知发件人"}
                                    </span>
                                  );
                                })()}
                            </div>
                            {m.matchedValues.length === 0 &&
                              (m.actionLinks?.length ?? 0) === 0 &&
                              !m.note &&
                              m.attachmentCount === 0 && (
                                <span
                                  title={formatFullLocalTime(msgStamp)}
                                  className="md-fs-xs shrink-0 tabular-nums text-slate-400 whitespace-nowrap"
                                >
                                  {formatSmartLocalTime(msgStamp)}
                                </span>
                              )}
                          </div>

                          {(m.matchedValues.length > 0 ||
                            (m.actionLinks?.length ?? 0) > 0 ||
                            Boolean(m.note) ||
                            m.attachmentCount > 0) && (
                            <div className="mt-1.5 flex items-center justify-between gap-1">
                              <div className="flex flex-wrap items-center gap-1 min-w-0">
                                {m.matchedValues.slice(0, 2).map((code) => (
                                  <CopyChip
                                    key={code}
                                    compact
                                    value={code}
                                    onCopied={(v) =>
                                      onToast(`验证码 ${v} 已复制`)
                                    }
                                  />
                                ))}
                                {(m.actionLinks?.length ?? 0) > 0 && (
                                  <ActionLinkChip
                                    compact
                                    url={m.actionLinks![0]}
                                    onCopied={() =>
                                      onToast("验证 / 激活链接已复制")
                                    }
                                    onOpenExternal={props.onExternalLink}
                                  />
                                )}
                                  {m.note && (
                                    <button
                                      type="button"
                                      onClick={(e) => {
                                        e.stopPropagation();
                                        handleEditMessageNote(m);
                                      }}
                                      title={`邮件备注：${m.note}（点击编辑）`}
                                      className="md-fs-2xs inline-flex max-w-[10rem] items-center gap-1 rounded-md border border-amber-500/30 bg-amber-500/12 px-1.5 py-0.5 font-semibold text-amber-700 dark:text-amber-300 hover:bg-amber-500/20 cursor-pointer"
                                    >
                                      <Bookmark className="h-2.5 w-2.5 shrink-0 fill-current" />
                                      <span data-no-i18n="true" className="truncate">
                                        {m.note}
                                      </span>
                                    </button>
                                  )}
                                {m.attachmentCount > 0 && (
                                  <span className="md-fs-xs inline-flex items-center gap-0.5 text-slate-400">
                                    <Paperclip className="h-3 w-3" />
                                    {m.attachmentCount}
                                  </span>
                                )}
                              </div>
                              <span
                                title={formatFullLocalTime(msgStamp)}
                                className="md-fs-xs tabular-nums text-slate-400 whitespace-nowrap"
                              >
                                {formatSmartLocalTime(msgStamp)}
                              </span>
                            </div>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          </div>

          {/* 拖拽分隔条 3：邮件列表与正文宽度（支持双击恢复默认宽度） */}
          <div
            title="拖拽调整邮件列表宽度 · 双击恢复默认宽度"
            onMouseDown={() => setActiveDrag("maillist")}
            onDoubleClick={() => {
              setMailListWidth(320);
              localStorage.setItem("md.mailListW", "320");
              onToast("已恢复默认邮件列表宽度");
            }}
            className={`md-resizer-x ${activeDrag === "maillist" ? "dragging" : ""}`}
          />

          {/* Spark Mail 风格信件详情与隔离阅读器（主次分层工具栏 + 115ms GPU 微淡入切换） */}
          <div
            ref={readerPaneRef}
            onMouseDownCapture={() => {
              keyboardZoneRef.current = "mails";
            }}
            onFocusCapture={() => {
              keyboardZoneRef.current = "mails";
            }}
            className={`md-pane-2 flex-1 flex flex-col min-w-0 ${
              activeDrag ? "pointer-events-none" : ""
            }`}
          >
            {selectedMessageDetail ? (
              <div
                key={selectedMessageDetail.summary.messageId}
                className="md-reader-switch-anim flex h-full flex-col"
              >
                  <div className="md-pane-subtle border-b border-slate-200/70 dark:border-white/[0.07] px-5 py-3 space-y-2.5">
                    <div className="flex flex-wrap items-start justify-between gap-2.5">
                      <h3 className="md-fs-lg min-w-[12rem] flex-1 font-extrabold tracking-tight text-slate-900 dark:text-white select-text leading-snug break-words flex items-center gap-2">
                        <span
                          data-no-i18n={
                            (activeTranslation
                              ? activeTranslation.subject
                              : selectedMessageDetail.summary.subject)
                              ? "true"
                              : undefined
                          }
                        >
                          {(activeTranslation
                            ? activeTranslation.subject
                            : selectedMessageDetail.summary.subject) ||
                            "（无主题）"}
                        </span>
                        {activeTranslation && (
                          <span className="md-active-pill md-text-accent md-fs-2xs shrink-0 rounded-md border px-1.5 py-0.5 font-bold">
                            译文
                          </span>
                        )}
                      </h3>

                      {/* 主次分层操作区：核心高频动作胶囊 + 一体化辅助图标槽 */}
                      <div className="md-fs-sm flex flex-wrap items-center gap-1.5 shrink-0">
                        <motion.button
                          whileTap={{ scale: 0.95 }}
                          onClick={() => props.onReplyMessage(selectedMessageDetail)}
                          title="快捷回复此邮件 (快捷键 R)"
                          className="md-hover-accent-border inline-flex items-center gap-1 rounded-xl border border-slate-200/85 dark:border-white/10 bg-white/85 dark:bg-white/[0.04] px-2.5 py-1 font-semibold text-slate-700 dark:text-slate-200 hover:bg-white dark:hover:bg-white/8 transition cursor-pointer whitespace-nowrap shadow-2xs"
                        >
                          <CornerUpLeft className="md-text-accent h-3.5 w-3.5 shrink-0" />
                          回复
                        </motion.button>
                        <motion.button
                          whileTap={{ scale: 0.95 }}
                          onClick={() => props.onForwardMessage(selectedMessageDetail)}
                          title="转发此邮件 (快捷键 F)"
                          className="inline-flex items-center gap-1 rounded-xl border border-slate-200/85 dark:border-white/10 bg-white/85 dark:bg-white/[0.04] px-2.5 py-1 font-semibold text-slate-700 dark:text-slate-200 hover:bg-white dark:hover:bg-white/8 transition cursor-pointer whitespace-nowrap shadow-2xs"
                        >
                          <CornerUpRight className="h-3.5 w-3.5 shrink-0 text-emerald-500" />
                          转发
                        </motion.button>
                        <motion.button
                          whileTap={{ scale: 0.95 }}
                          disabled={translating}
                          onClick={handleTranslateToggle}
                          title="保持原排版样式翻译邮件正文"
                          className={`inline-flex items-center gap-1 rounded-xl border px-2.5 py-1 font-semibold transition cursor-pointer whitespace-nowrap shadow-2xs ${
                            activeTranslation !== null
                              ? "md-active-pill md-text-accent border"
                              : "border-slate-200/85 dark:border-white/10 bg-white/85 dark:bg-white/[0.04] text-slate-700 dark:text-slate-200 hover:bg-white dark:hover:bg-white/8"
                          }`}
                        >
                          <Languages className="h-3.5 w-3.5 shrink-0 text-indigo-500" />
                          {translating
                            ? "翻译中…"
                            : activeTranslation !== null
                              ? "原文"
                              : translatedCache?.cacheKey === currentMailCacheKey
                                ? "译文"
                                : "翻译"}
                        </motion.button>

                        {/* 辅助工具一体化紧凑槽位（无冗余框线堆叠，悬停提示清晰） */}
                        <div className="inline-flex items-center gap-0.5 rounded-xl border border-slate-200/85 dark:border-white/10 bg-white/75 dark:bg-white/[0.035] p-0.5 shadow-2xs">
                          <button
                            type="button"
                            onClick={() =>
                              props.onToggleMessageStar(
                                selectedMessageDetail.summary.messageId,
                                !selectedMessageDetail.summary.isStarred,
                              )
                            }
                            title={
                              selectedMessageDetail.summary.isStarred
                                ? "取消星标收藏 (快捷键 S)"
                                : "设为星标收藏 (快捷键 S)"
                            }
                            className={`rounded-lg p-1.5 transition cursor-pointer ${
                              selectedMessageDetail.summary.isStarred
                                ? "bg-amber-500/15 text-amber-500"
                                : "text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-800 dark:hover:text-white"
                            }`}
                          >
                            <Star
                              className={`h-3.5 w-3.5 ${
                                selectedMessageDetail.summary.isStarred
                                  ? "fill-amber-400 text-amber-400"
                                  : ""
                              }`}
                            />
                          </button>

                          <button
                            type="button"
                            onClick={() =>
                              props.onToggleMessageRead(
                                selectedMessageDetail.summary.messageId,
                                !selectedMessageDetail.summary.isRead,
                              )
                            }
                            title={
                              selectedMessageDetail.summary.isRead
                                ? "标记为未读 (快捷键 U)"
                                : "标记为已读 (快捷键 U)"
                            }
                            className={`rounded-lg p-1.5 transition cursor-pointer ${
                              !selectedMessageDetail.summary.isRead
                                ? "md-active-pill md-text-accent"
                                : "text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-800 dark:hover:text-white"
                            }`}
                          >
                            <MailOpen className="h-3.5 w-3.5" />
                          </button>

                          {props.isDarkTheme && (
                            <button
                              type="button"
                              onClick={props.onToggleEmailDarkAdapt}
                              title={
                                props.emailDarkAdapt
                                  ? "当前为智能护眼暗色阅读，点击切换为原色白底纸张"
                                  : "当前为原色白底纸张，点击切换为智能护眼暗色阅读"
                              }
                              className={`rounded-lg p-1.5 transition cursor-pointer ${
                                props.emailDarkAdapt
                                  ? "bg-indigo-500/15 text-indigo-400"
                                  : "text-amber-500 hover:bg-slate-100 dark:hover:bg-white/8"
                              }`}
                            >
                              {props.emailDarkAdapt ? (
                                <Moon className="h-3.5 w-3.5" />
                              ) : (
                                <Sun className="h-3.5 w-3.5" />
                              )}
                            </button>
                          )}

                          {selectedMessageDetail.remoteImageUrls.length > 0 && (
                            <button
                              type="button"
                              disabled={props.hydratingRemoteImages}
                              onClick={() =>
                                onSelectMessage(
                                  selectedMessageDetail.summary.messageId,
                                  true,
                                )
                              }
                              title={
                                props.hydratingRemoteImages
                                  ? "正在后台并行加载外部远程图片…"
                                  : `重新加载此邮件的外部远程图片（共 ${selectedMessageDetail.remoteImageUrls.length} 张）`
                              }
                              className="md-fs-2xs inline-flex items-center gap-1 rounded-lg px-1.5 py-1 font-semibold text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-55 transition cursor-pointer whitespace-nowrap"
                            >
                              {props.hydratingRemoteImages ? (
                                <RefreshCw className="h-3.5 w-3.5 shrink-0 animate-spin text-sky-500" />
                              ) : (
                                <ImageIcon className="h-3.5 w-3.5 shrink-0 text-sky-500" />
                              )}
                              <span>
                                {selectedMessageDetail.remoteImageUrls.length}
                              </span>
                            </button>
                          )}

                          <button
                            type="button"
                            onClick={() => {
                              setReaderFindOpen((v) => !v);
                              if (readerFindOpen) setReaderFindQuery("");
                            }}
                            title="在当前邮件正文中查找高亮关键词"
                            className={`rounded-lg p-1.5 transition cursor-pointer ${
                              readerFindOpen || readerFindQuery
                                ? "md-active-pill md-text-accent"
                                : "text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-800 dark:hover:text-white"
                            }`}
                          >
                            <Search className="h-3.5 w-3.5" />
                          </button>

                          {props.onUpdateMessageNote && (
                            <button
                              type="button"
                              onClick={() =>
                                handleEditMessageNote(
                                  selectedMessageDetail.summary,
                                )
                              }
                              title={
                                selectedMessageDetail.summary.note
                                  ? `邮件备注：${selectedMessageDetail.summary.note}（点击修改）`
                                  : "为当前邮件添加备注标记"
                              }
                              className={`rounded-lg p-1.5 transition cursor-pointer ${
                                selectedMessageDetail.summary.note
                                  ? "bg-amber-500/15 text-amber-600 dark:text-amber-300"
                                  : "text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-800 dark:hover:text-white"
                              }`}
                            >
                              <Bookmark
                                className={`h-3.5 w-3.5 ${
                                  selectedMessageDetail.summary.note
                                    ? "fill-current"
                                    : ""
                                }`}
                              />
                            </button>
                          )}

                          <button
                            type="button"
                            onClick={() =>
                              printEmailDetailToPdf(
                                selectedMessageDetail,
                                activeTranslation,
                              )
                            }
                            title="打印此邮件或通过 Microsoft Print to PDF 导出为 PDF"
                            className="rounded-lg p-1.5 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-800 dark:hover:text-white transition cursor-pointer"
                          >
                            <Printer className="h-3.5 w-3.5" />
                          </button>

                          {props.readerPlugins &&
                            props.readerPlugins.length > 0 &&
                            props.onRunReaderPlugin &&
                            (() => {
                              const readerPluginList = props.readerPlugins;
                              const singleReaderPlugin =
                                readerPluginList.length === 1
                                  ? readerPluginList[0]
                                  : null;
                              return (
                                <div
                                  className="relative"
                                  onClick={(e) => e.stopPropagation()}
                                >
                                  <button
                                    type="button"
                                    onClick={() => {
                                      if (singleReaderPlugin) {
                                        props.onRunReaderPlugin?.(
                                          singleReaderPlugin,
                                          selectedMessageDetail,
                                        );
                                      } else {
                                        setReaderPluginMenuOpen((v) => !v);
                                      }
                                    }}
                                    title={
                                      singleReaderPlugin
                                        ? `运行阅读器插件：${tr(singleReaderPlugin.manifest.name)}`
                                        : `运行阅读器扩展插件 (${readerPluginList.length})`
                                    }
                                    className="md-active-pill md-text-accent inline-flex max-w-[9.5rem] items-center gap-1 rounded-lg border px-2 py-1 text-[11px] font-bold hover:opacity-85 transition cursor-pointer"
                                  >
                                    {props.runningReaderPluginId ? (
                                      <Loader2 className="h-3 w-3 shrink-0 animate-spin" />
                                    ) : (
                                      <Puzzle className="h-3 w-3 shrink-0" />
                                    )}
                                    <span className="truncate">
                                      {singleReaderPlugin
                                        ? tr(singleReaderPlugin.manifest.name)
                                        : `${tr("插件")} (${readerPluginList.length})`}
                                    </span>
                                  </button>

                                  <AnimatePresence>
                                    {readerPluginMenuOpen &&
                                      readerPluginList.length > 1 && (
                                        <motion.div
                                          initial={{
                                            opacity: 0,
                                            y: 6,
                                            scale: 0.94,
                                          }}
                                          animate={{
                                            opacity: 1,
                                            y: 0,
                                            scale: 1,
                                          }}
                                          exit={{
                                            opacity: 0,
                                            y: 4,
                                            scale: 0.96,
                                            transition: TRANSITION_POPOVER_EXIT,
                                          }}
                                          transition={TRANSITION_POPOVER}
                                          className="md-popover-surface absolute right-0 top-[calc(100%+0.35rem)] z-50 w-60 rounded-2xl border border-slate-200/90 dark:border-white/14 p-1.5 text-xs shadow-xl"
                                        >
                                          <div className="px-2.5 py-1 text-[10.5px] font-bold text-slate-400">
                                            已启用的阅读器增强插件
                                          </div>
                                          {readerPluginList.map((plg) => (
                                            <button
                                              key={plg.manifest.id}
                                              type="button"
                                              disabled={Boolean(
                                                props.runningReaderPluginId,
                                              )}
                                              onClick={() => {
                                                setReaderPluginMenuOpen(false);
                                                props.onRunReaderPlugin?.(
                                                  plg,
                                                  selectedMessageDetail,
                                                );
                                              }}
                                              className="flex w-full items-center justify-between gap-2 rounded-xl px-2.5 py-1.5 text-left font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100/90 dark:hover:bg-white/[0.07] disabled:opacity-45 transition cursor-pointer"
                                            >
                                              <span className="truncate">
                                                {tr(plg.manifest.name)}
                                              </span>
                                              <Play className="h-3 w-3 shrink-0 text-[var(--md-accent)] fill-current" />
                                            </button>
                                          ))}
                                        </motion.div>
                                      )}
                                  </AnimatePresence>
                                </div>
                              );
                            })()}

                          <button
                            type="button"
                            onClick={() =>
                              props.onExportEml(
                                selectedMessageDetail.summary.messageId,
                              )
                            }
                            title="导出原始 .eml 邮件归档文件"
                            className="rounded-lg p-1.5 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-800 dark:hover:text-white transition cursor-pointer"
                          >
                            <Download className="h-3.5 w-3.5" />
                          </button>

                          {(() => {
                            const viewerOwner =
                              activeAccount ??
                              accounts.find(
                                (a) =>
                                  a.accountId ===
                                  selectedMessageDetail.summary.accountId,
                              );
                            if (!viewerOwner) return null;
                            return (
                              <button
                                type="button"
                                onClick={() =>
                                  props.onOpenStandaloneViewer(
                                    viewerOwner,
                                    selectedMessageDetail.summary.messageId,
                                  )
                                }
                                title="打开独立大窗阅读器"
                                className="rounded-lg p-1.5 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-800 dark:hover:text-white transition cursor-pointer"
                              >
                                <Maximize2 className="h-3.5 w-3.5" />
                              </button>
                            );
                          })()}
                          {props.onDeleteMessages && (
                            <button
                              type="button"
                              onClick={() =>
                                openMailDeleteModal(
                                  [selectedMessageDetail.summary.messageId],
                                  selectedMessageDetail.summary.subject ||
                                    "（无主题）",
                                )
                              }
                              title="删除此邮件 (快捷键 Delete，可选同步删除服务器原件)"
                              className="rounded-lg p-1.5 text-slate-500 dark:text-slate-400 hover:bg-red-500/12 hover:text-red-500 transition cursor-pointer"
                            >
                              <Trash2 className="h-3.5 w-3.5" />
                            </button>
                          )}
                        </div>
                      </div>
                    </div>

                    {/* 发件人头像信息行 + 本地精确收件时间 */}
                    <div className="flex flex-wrap items-center justify-between gap-2.5">
                      <div className="flex items-center gap-2.5 min-w-0">
                        <AvatarBadge
                          seed={
                            selectedMessageDetail.summary.sender ||
                            selectedMessageDetail.summary.accountEmail
                          }
                          label={
                            selectedMessageDetail.summary.senderName ||
                            selectedMessageDetail.summary.sender
                          }
                          sizeClass="h-8 w-8 text-xs"
                        />
                        <div className="min-w-0 select-text">
                          <div className="flex items-center gap-2 min-w-0">
                            <span
                              data-no-i18n={
                                selectedMessageDetail.summary.senderDisplay
                                  ? "true"
                                  : undefined
                              }
                              className="truncate text-xs font-bold text-slate-800 dark:text-slate-100"
                            >
                              {selectedMessageDetail.summary.senderDisplay || "未知发件人"}
                            </span>
                            <span
                              title={formatFullLocalTime(
                                selectedMessageDetail.summary.receivedAt ||
                                  selectedMessageDetail.summary.createdAt,
                              )}
                              className="md-fs-xs shrink-0 tabular-nums text-slate-400"
                            >
                              {formatSmartLocalTime(
                                selectedMessageDetail.summary.receivedAt ||
                                  selectedMessageDetail.summary.createdAt,
                              )}
                            </span>
                          </div>
                          <div className="md-fs-sm truncate text-slate-400">
                            <span>收件人：</span>
                            <span data-no-i18n="true">
                              {selectedMessageDetail.summary.recipients.join(", ") ||
                                selectedMessageDetail.summary.accountEmail}
                            </span>
                            {selectedMessageDetail.summary.catchAllRecipient ? (
                              <>
                                <span> · {tr("投递目标")} </span>
                                <span data-no-i18n="true">
                                  {selectedMessageDetail.summary.catchAllRecipient}
                                </span>
                              </>
                            ) : null}
                          </div>
                        </div>
                      </div>

                      {/* 提取验证码、邮件备注与验证链接一键复制胶囊组 */}
                      {(selectedMessageDetail.summary.matchedValues.length > 0 ||
                        Boolean(selectedMessageDetail.summary.note) ||
                        (selectedMessageDetail.summary.actionLinks?.length ?? 0) >
                          0) && (
                        <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                          {selectedMessageDetail.summary.note && (
                            <button
                              type="button"
                              onClick={() =>
                                handleEditMessageNote(
                                  selectedMessageDetail.summary,
                                )
                              }
                              title={`点击编辑邮件备注：${selectedMessageDetail.summary.note}`}
                              className="md-fs-xs inline-flex max-w-[14rem] items-center gap-1 rounded-md border border-amber-500/35 bg-amber-500/12 px-2 py-0.5 font-bold text-amber-700 dark:text-amber-300 hover:bg-amber-500/20 cursor-pointer"
                            >
                              <Bookmark className="h-3 w-3 shrink-0 fill-current" />
                              <span data-no-i18n="true" className="truncate">
                                {selectedMessageDetail.summary.note}
                              </span>
                            </button>
                          )}
                          {selectedMessageDetail.summary.matchedValues.map((v) => (
                            <CopyChip
                              key={v}
                              value={v}
                              onCopied={(val) => onToast(`已复制 ${val}`)}
                            />
                          ))}
                          {selectedMessageDetail.summary.actionLinks
                            ?.slice(0, 2)
                            .map((link, idx) => (
                              <ActionLinkChip
                                key={link}
                                url={link}
                                label={idx === 0 ? "验证链接" : "备用链接"}
                                onCopied={() =>
                                  onToast("验证 / 激活链接已复制")
                                }
                                onOpenExternal={props.onExternalLink}
                              />
                            ))}
                        </div>
                      )}
                    </div>

                    {readerFindOpen && (
                      <div className="flex items-center gap-2 rounded-xl border border-slate-200/80 dark:border-white/10 bg-slate-50/80 dark:bg-white/[0.04] px-2.5 py-1">
                        <Search className="h-3.5 w-3.5 md-text-accent shrink-0" />
                        <input
                          autoFocus
                          value={readerFindQuery}
                          onChange={(e) => setReaderFindQuery(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === "Escape") {
                              e.preventDefault();
                              e.stopPropagation();
                              setReaderFindOpen(false);
                              setReaderFindQuery("");
                            }
                          }}
                          placeholder="输入正文查找词，自动在邮件内高亮并平滑定位…"
                          className="flex-1 min-w-0 bg-transparent text-xs text-slate-800 dark:text-slate-100 placeholder:text-slate-400 outline-none"
                        />
                        {readerFindQuery && (
                          <button
                            type="button"
                            onClick={() => setReaderFindQuery("")}
                            className="md-fs-2xs text-slate-400 hover:text-slate-700 dark:hover:text-white cursor-pointer"
                          >
                            清空
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => {
                            setReaderFindOpen(false);
                            setReaderFindQuery("");
                          }}
                          className="rounded p-0.5 text-slate-400 hover:text-slate-700 dark:hover:text-white cursor-pointer"
                        >
                          <X className="h-3 w-3" />
                        </button>
                      </div>
                    )}

                    {selectedMessageDetail.attachments.length > 0 && (
                      <div className="flex flex-wrap items-center gap-1.5 pt-0.5">
                        {selectedMessageDetail.attachments.map((att) => (
                          <div
                            key={att.attachmentId ?? att.filename}
                            className="md-fs-sm md-hover-accent-border inline-flex items-center rounded-lg border border-slate-200/80 dark:border-white/10 bg-slate-50 dark:bg-white/[0.04] font-medium text-slate-700 dark:text-slate-200 overflow-hidden"
                          >
                            <button
                              type="button"
                              onClick={() =>
                                props.onPreviewAttachment
                                  ? props.onPreviewAttachment(att)
                                  : props.onSaveAttachment(att)
                              }
                              title="点击免落盘内联预览图片或文本附件（其他格式自动提示另存为）"
                              className="inline-flex items-center gap-1.5 px-2.5 py-1 hover:bg-slate-200/50 dark:hover:bg-white/8 transition cursor-pointer"
                            >
                              <Paperclip className="md-text-accent h-3 w-3 shrink-0" />
                              <span data-no-i18n="true" className="truncate max-w-[14rem]">
                                {att.filename}
                              </span>
                              <span className="md-fs-2xs text-slate-400 shrink-0">
                                ({Math.max(1, Math.round(att.size / 1024))} KB)
                              </span>
                            </button>
                            <button
                              type="button"
                              onClick={() => props.onSaveAttachment(att)}
                              title="直接另存为文件"
                              className="border-l border-slate-200/75 dark:border-white/10 px-2 py-1 text-slate-400 hover:text-[var(--md-accent)] hover:bg-slate-200/50 dark:hover:bg-white/8 transition cursor-pointer"
                            >
                              <Download className="h-3 w-3" />
                            </button>
                          </div>
                        ))}
                      </div>
                    )}
                  </div>

                  <div className="flex-1 min-h-0 overflow-hidden">
                    <IsolatedEmailFrame
                      messageKey={`${selectedMessageDetail.summary.messageId}:${
                        activeTranslation ? "tr" : "orig"
                      }`}
                      html={
                        activeTranslation
                          ? activeTranslation.html
                          : selectedMessageDetail.sanitizedWebHtml
                      }
                      plainText={
                        activeTranslation
                          ? activeTranslation.plainText
                          : selectedMessageDetail.textBody
                      }
                      usesHtml={
                        activeTranslation
                          ? activeTranslation.usesHtml
                          : selectedMessageDetail.usesHtml
                      }
                      matchedCodes={selectedMessageDetail.summary.matchedValues}
                      highlightKeyword={
                        readerFindQuery.trim() ||
                        messageQuery.trim() ||
                        (props.readerHighlightQuery ?? "").trim()
                      }
                      fontSize={props.fontSize}
                      darkAdapt={props.isDarkTheme && props.emailDarkAdapt}
                      onExternalLink={props.onExternalLink}
                      onNotify={onToast}
                    />
                  </div>
              </div>
            ) : (
              <div className="flex h-full flex-col items-center justify-center p-6 text-center select-none">
                <div className="relative mb-4 flex h-17 w-17 items-center justify-center">
                  <div
                    className="pointer-events-none absolute -inset-2 rounded-3xl opacity-20 blur-xl animate-pulse"
                    style={{ backgroundColor: "var(--md-accent)" }}
                  />
                  <BrandLogoMark
                    themeId={props.themeId}
                    className="relative h-15 w-15"
                  />
                </div>
                <div className="text-sm font-extrabold text-slate-700 dark:text-slate-200">
                  在左侧列表选择一封邮件阅读
                </div>
                <div className="md-fs-sm mt-1 text-slate-400 dark:text-slate-500">
                  沙箱隔离渲染 · 无损原样式翻译 · 双击邮件可弹出独立阅读窗口
                </div>
                <div className="mt-5 grid grid-cols-2 sm:grid-cols-3 gap-2 max-w-[26rem]">
                  {(
                    [
                      { keys: "J / K", desc: "上下翻信" },
                      { keys: "C", desc: "复制码/链接" },
                      { keys: "S", desc: "星标收藏" },
                      { keys: "U", desc: "已读 / 未读" },
                      { keys: "R / F", desc: "回复 / 转发" },
                      { keys: "Del", desc: "删除邮件" },
                    ] as const
                  ).map((item) => (
                    <div
                      key={item.keys}
                      className="md-fs-xs flex items-center justify-between gap-2 rounded-xl border border-slate-200/75 dark:border-white/[0.07] bg-white/55 dark:bg-white/[0.025] px-2.5 py-1.5 text-slate-500 dark:text-slate-400"
                    >
                      <span className="truncate">{item.desc}</span>
                      <kbd className="md-fs-2xs shrink-0 rounded-md border border-slate-200/90 dark:border-white/12 bg-slate-100/90 dark:bg-white/[0.08] px-1.5 py-0.5 font-mono font-bold leading-none text-slate-600 dark:text-slate-300 shadow-2xs">
                        {item.keys}
                      </kbd>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>
        </div>
      </div>

      {/* 精简分层账号右键上下文菜单（顶部高频快捷胶囊排 + 智能按需显隐 + 低频诊断折叠） */}
      <AnimatePresence>
        {ctxMenu && (
          <motion.div
            initial={{ opacity: 0, scale: 0.91, y: 7 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{
              opacity: 0,
              scale: 0.95,
              y: 4,
              transition: TRANSITION_POPOVER_EXIT,
            }}
            ref={ctxMenuRef}
            transition={TRANSITION_POPOVER}
            style={{
              top: ctxMenuPos.top,
              left: ctxMenuPos.left,
              transformOrigin: "top left",
            }}
            onClick={(e) => e.stopPropagation()}
            className="md-popover-surface fixed z-50 w-[16.25rem] max-h-[calc(100vh-1.25rem)] overflow-y-auto rounded-2xl border border-slate-200/90 dark:border-white/12 p-1.5 text-xs text-slate-700 dark:text-slate-200"
          >
            <div className="flex items-center justify-between gap-1.5 px-2 py-1 border-b border-slate-100 dark:border-white/8 mb-1.5">
              <span
                data-no-i18n="true"
                className="md-fs-xs font-bold text-slate-600 dark:text-slate-300 truncate"
              >
                {ctxMenu.account.email}
              </span>
              <span
                data-no-i18n="true"
                className="md-fs-2xs rounded bg-slate-100 dark:bg-white/8 px-1.5 py-0.5 font-bold uppercase text-slate-400 shrink-0"
              >
                {ctxMenu.account.provider}
              </span>
            </div>

            {/* 顶部 5 键紧凑快捷胶囊栏 */}
            <div className="grid grid-cols-5 gap-1 px-1 pb-1.5 mb-1 border-b border-slate-100 dark:border-white/8">
              <button
                type="button"
                title="复制邮箱地址"
                onClick={() => {
                  copyText(ctxMenu.account.email, "邮箱地址", false);
                  setCtxMenu(null);
                }}
                className="flex flex-col items-center justify-center gap-0.5 rounded-xl bg-slate-100/75 dark:bg-white/[0.045] hover:bg-slate-200/70 dark:hover:bg-white/10 py-1.5 transition cursor-pointer"
              >
                <Copy className="h-3.5 w-3.5 text-slate-500 dark:text-slate-300" />
                <span className="md-fs-2xs font-semibold">邮箱</span>
              </button>

              <button
                type="button"
                disabled={!ctxMenu.account.secret && !ctxMenu.account.refreshToken}
                title={
                  ctxMenu.account.secret
                    ? "复制密码 / 应用授权码"
                    : "复制最新 Refresh Token"
                }
                onClick={() => {
                  if (ctxMenu.account.secret) {
                    copyText(ctxMenu.account.secret, "密码 / 授权码", true);
                  } else if (ctxMenu.account.refreshToken) {
                    copyText(ctxMenu.account.refreshToken, "Refresh Token", true);
                  }
                  setCtxMenu(null);
                }}
                className="flex flex-col items-center justify-center gap-0.5 rounded-xl bg-slate-100/75 dark:bg-white/[0.045] hover:bg-slate-200/70 dark:hover:bg-white/10 py-1.5 disabled:opacity-35 transition cursor-pointer"
              >
                <KeyRound className="h-3.5 w-3.5 text-emerald-500" />
                <span className="md-fs-2xs font-semibold">
                  {ctxMenu.account.secret ? "密码" : "RT"}
                </span>
              </button>

              <button
                type="button"
                title={
                  isReadOnlyVirtualAccount(ctxMenu.account)
                    ? "复制邮箱地址"
                    : "复制完整账号凭据串 (----)"
                }
                onClick={() => {
                  copyText(
                    formatAccountCredentialLine(ctxMenu.account),
                    isReadOnlyVirtualAccount(ctxMenu.account)
                      ? "邮箱地址"
                      : "完整凭据串",
                    !isReadOnlyVirtualAccount(ctxMenu.account),
                  );
                  setCtxMenu(null);
                }}
                className="flex flex-col items-center justify-center gap-0.5 rounded-xl bg-slate-100/75 dark:bg-white/[0.045] hover:bg-slate-200/70 dark:hover:bg-white/10 py-1.5 transition cursor-pointer"
              >
                <Copy className="h-3.5 w-3.5 md-text-accent" />
                <span className="md-fs-2xs font-semibold">整串</span>
              </button>

              <button
                type="button"
                title="原地极速刷新该账号新邮件"
                onClick={() => {
                  const aid = ctxMenu.account.accountId!;
                  setCtxMenu(null);
                  if (props.onQuickFetchAccount) {
                    props.onQuickFetchAccount(aid);
                  } else {
                    props.onFetchAccounts([aid]);
                  }
                }}
                className="flex flex-col items-center justify-center gap-0.5 rounded-xl bg-slate-100/75 dark:bg-white/[0.045] hover:bg-slate-200/70 dark:hover:bg-white/10 py-1.5 transition cursor-pointer"
              >
                <RefreshCw className="h-3.5 w-3.5 text-blue-500" />
                <span className="md-fs-2xs font-semibold">单刷</span>
              </button>

              <button
                type="button"
                disabled={isReadOnlyVirtualAccount(ctxMenu.account)}
                title={
                  isReadOnlyVirtualAccount(ctxMenu.account)
                    ? "只收虚拟邮箱 / 隐私别名不支持直接作为常规 SMTP 发件人"
                    : "使用此邮箱写信"
                }
                onClick={() => {
                  if (isReadOnlyVirtualAccount(ctxMenu.account)) return;
                  props.onComposeForAccounts([ctxMenu.account.accountId!]);
                  setCtxMenu(null);
                }}
                className="flex flex-col items-center justify-center gap-0.5 rounded-xl bg-slate-100/75 dark:bg-white/[0.045] hover:bg-slate-200/70 dark:hover:bg-white/10 py-1.5 disabled:opacity-35 transition cursor-pointer"
              >
                <Send className="h-3.5 w-3.5 text-emerald-500" />
                <span className="md-fs-2xs font-semibold">写信</span>
              </button>
            </div>

            {/* 仅当同时含有密码与 OAuth 时展示独立复制 RT；仅按实际能力展示 2FA / OAuth / IDLE */}
            {ctxMenu.account.secret && ctxMenu.account.refreshToken && (
              <button
                onClick={() => {
                  copyText(
                    ctxMenu.account.refreshToken ?? "",
                    "Refresh Token",
                    true,
                  );
                  setCtxMenu(null);
                }}
                className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
              >
                <KeyRound className="h-3.5 w-3.5 text-sky-500" /> 复制 Refresh Token
              </button>
            )}

            {ctxMenu.account.hasTotp && (
              <button
                onClick={() => {
                  props.onCopyTotp(ctxMenu.account.accountId!);
                  setCtxMenu(null);
                }}
                className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
              >
                <KeyRound className="h-3.5 w-3.5 text-amber-500" /> 复制当前 2FA 动态码
              </button>
            )}

            {ctxMenu.account.hasOauth && (
              <>
                <button
                  disabled={props.refreshingTokens}
                  onClick={() => {
                    props.onRefreshOauthTokens?.(
                      [ctxMenu.account.accountId!],
                      false,
                    );
                    setCtxMenu(null);
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-40 transition cursor-pointer"
                >
                  <RefreshCw className="h-3.5 w-3.5 text-emerald-500" />
                  刷新获取最新 Refresh Token
                </button>
                <button
                  disabled={props.refreshingTokens}
                  onClick={() => {
                    props.onCopyFreshAccessToken?.(ctxMenu.account.accountId!);
                    setCtxMenu(null);
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-40 transition cursor-pointer"
                >
                  <Copy className="h-3.5 w-3.5 text-sky-500" />
                  复制最新 Access Token (1h)
                </button>
              </>
            )}

            {ctxMenu.account.protocol === "imap" &&
              !isReadOnlyVirtualAccount(ctxMenu.account) && (
                <button
                  onClick={() => {
                    props.onToggleRealtimeIdle(
                      ctxMenu.account.accountId!,
                      !ctxMenu.account.realtimeIdle,
                    );
                    setCtxMenu(null);
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
                >
                  <Zap
                    className={`h-3.5 w-3.5 ${
                      ctxMenu.account.realtimeIdle
                        ? "text-emerald-500 fill-current"
                        : "text-slate-400"
                    }`}
                  />
                  {ctxMenu.account.realtimeIdle
                    ? "关闭秒级接码监听 (IDLE)"
                    : "开启秒级接码监听 (IDLE)"}
                </button>
              )}

            <button
              onClick={() => {
                const email = ctxMenu.account.email;
                setCtxMenu(null);
                handleCopyDirectApiCodeUrl({ email });
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <Link2 className="h-3.5 w-3.5 text-emerald-500" /> 复制专属取码 API 直链
            </button>

            <button
              onClick={() => {
                props.onOpenStandaloneViewer(ctxMenu.account);
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <Mail className="h-3.5 w-3.5 text-indigo-500" /> 打开独立大窗阅读器
            </button>

            <button
              onClick={() => {
                props.onOpenWebmail(ctxMenu.account.accountId!);
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <ExternalLink className="h-3.5 w-3.5 text-slate-400" /> 打开官方网页邮箱
            </button>

            {props.onOpenOutlookAssistant &&
              isOutlookFamilyAccount(ctxMenu.account) && (
                <button
                  onClick={() => {
                    const target = ctxMenu.account;
                    setCtxMenu(null);
                    props.onOpenOutlookAssistant?.([target]);
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 font-semibold text-sky-700 dark:text-sky-300 hover:bg-sky-500/12 transition cursor-pointer"
                >
                  <ShieldCheck className="h-3.5 w-3.5 text-sky-500" />
                  Outlook 专属养护与云端规则
                </button>
              )}

            <button
              onClick={() => {
                const targetAcc = ctxMenu.account;
                setCtxMenu(null);
                handleEditAccountNote(targetAcc);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <Pencil className="h-3.5 w-3.5 text-amber-500" />
              {ctxMenu.account.note ? "修改账号备注" : "添加账号备注"}
            </button>

            {isICloudHmeAccount(ctxMenu.account) ? (
              props.onOpenICloudHme ? (
                <button
                  onClick={() => {
                    setCtxMenu(null);
                    props.onOpenICloudHme?.();
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 font-semibold text-cyan-700 dark:text-cyan-300 hover:bg-cyan-500/12 transition cursor-pointer"
                >
                  <Cloud className="h-3.5 w-3.5 text-cyan-500" />
                  管理 iCloud 隐藏别名
                </button>
              ) : null
            ) : isCfTempMailAccount(ctxMenu.account) ? (
              props.onOpenCfTempMail ? (
                <button
                  onClick={() => {
                    setCtxMenu(null);
                    props.onOpenCfTempMail?.();
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 font-semibold text-orange-700 dark:text-orange-300 hover:bg-orange-500/12 transition cursor-pointer"
                >
                  <Cloud className="h-3.5 w-3.5 text-orange-500" />
                  管理 CF 临时邮箱
                </button>
              ) : null
            ) : (
              <button
                onClick={() => {
                  props.onEditAccount(ctxMenu.account);
                  setCtxMenu(null);
                }}
                className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
              >
                <Pencil className="h-3.5 w-3.5 text-slate-400" /> 编辑邮箱配置
              </button>
            )}

            {proxies.length > 0 && (
              <div className="md-fs-sm px-2.5 py-1 text-slate-400 flex items-center justify-between gap-2">
                <span className="inline-flex items-center gap-1.5 shrink-0">
                  <Globe className="h-3.5 w-3.5 text-purple-500" /> 固定代理
                </span>
                <UiSelect
                  size="sm"
                  align="right"
                  className="w-[8.2rem]"
                  value={
                    ctxMenu.account.proxyId != null
                      ? String(ctxMenu.account.proxyId)
                      : ""
                  }
                  onChange={(val) => {
                    const pid = val ? Number(val) : null;
                    props.onBindProxy([ctxMenu.account.accountId!], pid);
                    setCtxMenu(null);
                  }}
                  options={[
                    { value: "", label: "不绑定" },
                    ...proxies.map((p) => ({
                      value: String(p.proxyId!),
                      label: p.name || `${p.host}:${p.port}`,
                      noI18n: true,
                    })),
                  ]}
                />
              </div>
            )}

            {tags.length > 0 && (
              <div className="md-fs-sm px-2.5 py-1 text-slate-400 flex items-center justify-between gap-2">
                <span className="inline-flex items-center gap-1.5 shrink-0">
                  <TagIcon className="h-3.5 w-3.5 text-sky-500" /> 分配标签
                </span>
                <UiSelect
                  size="sm"
                  align="right"
                  className="w-[8.2rem]"
                  value=""
                  placeholder="选择标签…"
                  onChange={(val) => {
                    const tid = Number(val);
                    if (!tid) return;
                    const has = ctxMenu.account.tags.some(
                      (t) => t.tagId === tid,
                    );
                    props.onAssignTag([ctxMenu.account.accountId!], tid, !has);
                    setCtxMenu(null);
                  }}
                  options={tags.map((t) => ({
                    value: String(t.tagId!),
                    label: t.name,
                    dotColor: t.color,
                    noI18n: true,
                    badge: ctxMenu.account.tags.some((x) => x.tagId === t.tagId)
                      ? tr("已设")
                      : undefined,
                  }))}
                />
              </div>
            )}

            <div className="my-1 border-t border-slate-100 dark:border-white/8" />

            {/* 低频诊断与缓存维护折叠抽屉，避免常态右键菜单过长 */}
            <button
              type="button"
              onClick={() => setCtxDiagOpen((v) => !v)}
              className="flex w-full items-center justify-between rounded-xl px-2.5 py-1.5 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <span>更多诊断与维护</span>
              <ChevronRight
                className={`h-3.5 w-3.5 transition-transform ${
                  ctxDiagOpen ? "rotate-90" : ""
                }`}
              />
            </button>

            <AnimatePresence initial={false}>
              {ctxDiagOpen && (
                <motion.div
                  initial={{ height: 0, opacity: 0 }}
                  animate={{ height: "auto", opacity: 1 }}
                  exit={{ height: 0, opacity: 0 }}
                  transition={{ duration: 0.2, ease: [0.22, 1, 0.36, 1] }}
                  className="overflow-hidden"
                >
                  <div className="mt-0.5 space-y-0.5 rounded-xl bg-slate-50/80 dark:bg-white/[0.03] p-1">
                    {ctxMenu.account.clientId &&
                      !isReadOnlyVirtualAccount(ctxMenu.account) && (
                        <button
                          onClick={() => {
                            copyText(ctxMenu.account.clientId, "Client ID");
                            setCtxMenu(null);
                          }}
                          className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
                        >
                          <Copy className="h-3.5 w-3.5 text-indigo-400" /> 复制 Client ID
                        </button>
                      )}
                    {ctxMenu.account.provider === "custom" &&
                      !isReadOnlyVirtualAccount(ctxMenu.account) && (
                        <button
                          onClick={() => {
                            props.onDiscoverServer(ctxMenu.account.accountId!);
                            setCtxMenu(null);
                          }}
                          className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
                        >
                          <Radar className="h-3.5 w-3.5 text-cyan-500" /> 自动探测 IMAP 主机
                        </button>
                      )}
                    {!isReadOnlyVirtualAccount(ctxMenu.account) && (
                      <button
                        onClick={() => {
                          props.onSmtpProbe(ctxMenu.account.accountId!);
                          setCtxMenu(null);
                        }}
                        className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
                      >
                        <Send className="h-3.5 w-3.5 text-slate-400" /> SMTP 发信权限自检
                      </button>
                    )}
                    {ctxMenu.account.hasOauth && (
                      <button
                        onClick={() => {
                          props.onSecurityAudit(ctxMenu.account);
                          setCtxMenu(null);
                        }}
                        className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
                      >
                        <ShieldAlert className="h-3.5 w-3.5 text-rose-500" /> Outlook 规则安全检查
                      </button>
                    )}
                    {props.onClearAccountMessages && (
                      <button
                        onClick={async () => {
                          const acc = ctxMenu.account;
                          setCtxMenu(null);
                          const ok = await dialog.confirm({
                            title: `清空本地邮件缓存 · ${acc.email}`,
                            message:
                              "确认清空该邮箱在本地归档的全部历史邮件缓存并重置同步游标吗？（账号与密码 / Token 凭据将完整保留，远端服务器邮件不受影响）",
                            confirmLabel: "确认清空缓存",
                            danger: true,
                          });
                          if (ok && acc.accountId != null) {
                            props.onClearAccountMessages?.(acc.accountId);
                          }
                        }}
                        className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-amber-600 dark:text-amber-400 hover:bg-amber-500/10 transition cursor-pointer"
                      >
                        <Trash2 className="h-3.5 w-3.5" /> 清空本地邮件缓存
                      </button>
                    )}
                  </div>
                </motion.div>
              )}
            </AnimatePresence>

            <button
              onClick={async () => {
                const acc = ctxMenu.account;
                setCtxMenu(null);
                const ok = await dialog.confirm({
                  title: "删除邮箱账号",
                  message: `确认永久删除邮箱账号 ${acc.email} 及其本地缓存邮件吗？该操作不可撤销。`,
                  confirmLabel: "确认删除",
                  danger: true,
                });
                if (ok && acc.accountId != null) {
                  props.onDeleteAccounts([acc.accountId]);
                }
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 text-red-600 dark:text-red-400 hover:bg-red-500/10 transition cursor-pointer"
            >
              <Trash2 className="h-3.5 w-3.5" /> 删除此邮箱账号
            </button>
          </motion.div>
        )}
      </AnimatePresence>

      {/* 左侧分组右键快捷菜单（按分组一键收信 / 测活 / 导出复制凭据） */}
      <AnimatePresence>
        {groupCtxMenu && (
          <motion.div
            ref={groupCtxMenuRef}
            initial={{ opacity: 0, scale: 0.91, y: 7 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{
              opacity: 0,
              scale: 0.95,
              y: 4,
              transition: TRANSITION_POPOVER_EXIT,
            }}
            transition={TRANSITION_POPOVER}
            style={{
              top: groupCtxMenuPos.top,
              left: groupCtxMenuPos.left,
              transformOrigin: "top left",
            }}
            onClick={(e) => e.stopPropagation()}
            className="md-popover-surface fixed z-50 w-[13.75rem] max-h-[calc(100vh-1.25rem)] overflow-y-auto rounded-2xl border border-slate-200/90 dark:border-white/12 p-1.5 text-xs text-slate-700 dark:text-slate-200"
          >
            <div className="md-fs-xs px-2.5 py-1 font-bold text-slate-500 dark:text-slate-400 truncate border-b border-slate-100 dark:border-white/8 mb-1">
              <span
                data-no-i18n={
                  typeof groupCtxMenu.groupId === "number" &&
                  groupCtxMenu.label !== "iCloud 隐藏别名"
                    ? "true"
                    : undefined
                }
              >
                {groupCtxMenu.label}
              </span>{" "}
              ({groupCtxMenu.accountIds.length})
            </div>

            <button
              type="button"
              disabled={groupCtxMenu.accountIds.length === 0}
              onClick={() => {
                const ids = groupCtxMenu.accountIds;
                setGroupCtxMenu(null);
                props.onFetchAccounts(ids);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-35 transition cursor-pointer"
            >
              <Play className="h-3.5 w-3.5 text-blue-500" />
              <span>收取此分组账号</span>
            </button>

            {props.onOpenAliveCheck && (
              <button
                type="button"
                disabled={groupCtxMenu.accountIds.length === 0}
                onClick={() => {
                  const ids = groupCtxMenu.accountIds;
                  setGroupCtxMenu(null);
                  props.onOpenAliveCheck?.(ids);
                }}
                className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-35 transition cursor-pointer"
              >
                <Activity className="h-3.5 w-3.5 text-emerald-500" />
                <span>测活此分组账号</span>
              </button>
            )}

            {props.onBatchEditAccounts &&
              groupCtxMenu.accountIds.some((id) => {
                const acc = accounts.find((x) => x.accountId === id);
                return acc && !isReadOnlyVirtualAccount(acc);
              }) && (
                <button
                  type="button"
                  disabled={groupCtxMenu.accountIds.length === 0}
                  onClick={() => {
                    const ids = groupCtxMenu.accountIds.filter((id) => {
                      const acc = accounts.find((x) => x.accountId === id);
                      return acc && !isReadOnlyVirtualAccount(acc);
                    });
                    setGroupCtxMenu(null);
                    if (ids.length > 0) {
                      props.onBatchEditAccounts?.(ids);
                    }
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-35 transition cursor-pointer"
                >
                  <SlidersHorizontal className="h-3.5 w-3.5 md-text-accent" />
                  <span>批量修改此组配置</span>
                </button>
              )}

            {(props.onOpenCredentialExport || props.onExportAccounts) && (
              <button
                type="button"
                disabled={groupCtxMenu.accountIds.length === 0}
                onClick={() => {
                  const ids = groupCtxMenu.accountIds;
                  const isBuiltinGroup =
                    typeof groupCtxMenu.groupId !== "number" ||
                    groupCtxMenu.label === "iCloud 隐藏别名";
                  const resolvedName = isBuiltinGroup
                    ? tr(groupCtxMenu.label)
                    : groupCtxMenu.label;
                  const lbl = `分组「${resolvedName}」`;
                  setGroupCtxMenu(null);
                  if (props.onOpenCredentialExport) {
                    props.onOpenCredentialExport(ids, lbl);
                  } else {
                    props.onExportAccounts?.("accounts_txt", ids);
                  }
                }}
                className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-35 transition cursor-pointer"
              >
                <Download className="h-3.5 w-3.5 text-indigo-500" />
                <span>导出 / 复制此组凭据</span>
              </button>
            )}

            {typeof groupCtxMenu.groupId === "number" && (
              <>
                <div className="my-1 border-t border-slate-100 dark:border-white/8" />
                <button
                  type="button"
                  onClick={() => {
                    const gid = groupCtxMenu.groupId as number;
                    setGroupCtxMenu(null);
                    handleNewGroup(gid);
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
                >
                  <FolderPlus className="h-3.5 w-3.5 md-text-accent" />
                  <span>新建子分组</span>
                </button>
                <button
                  type="button"
                  onClick={async () => {
                    const gid = groupCtxMenu.groupId as number;
                    const oldName = groupCtxMenu.label;
                    setGroupCtxMenu(null);
                    const r = await dialog.prompt({
                      title: "重命名分组",
                      defaultValue: oldName,
                      confirmLabel: "保存",
                    });
                    if (r?.value) props.onRenameGroup(gid, r.value);
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
                >
                  <Pencil className="h-3.5 w-3.5 text-amber-500" />
                  <span>重命名分组</span>
                </button>
                <button
                  type="button"
                  onClick={async () => {
                    const gid = groupCtxMenu.groupId as number;
                    const gLabel = groupCtxMenu.label;
                    setGroupCtxMenu(null);
                    const ok = await dialog.confirm({
                      title: "删除分组",
                      message: `确认删除分组“${gLabel}”吗？旗下账号不会丢失，将自动移回“未分组”。`,
                      confirmLabel: "确认删除",
                      danger: true,
                    });
                    if (ok) {
                      if (selectedGroupFilter === gid) {
                        setSelectedGroupFilter("all");
                      }
                      props.onDeleteGroup(gid);
                    }
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 text-red-600 dark:text-red-400 hover:bg-red-500/10 transition cursor-pointer"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  <span>删除此分组</span>
                </button>
              </>
            )}
          </motion.div>
        )}
      </AnimatePresence>

      {/* 拖拽账号归组时的光标跟随悬浮徽章 */}
      {draggingAccounts && (
        <div
          style={{
            position: "fixed",
            left: draggingAccounts.x + 14,
            top: draggingAccounts.y + 12,
            zIndex: 160,
          }}
          className="md-popover-surface pointer-events-none inline-flex items-center gap-1.5 rounded-full border border-[var(--md-accent)] px-3 py-1.5 text-xs font-bold text-slate-800 dark:text-white shadow-xl"
        >
          <FolderInput className="h-3.5 w-3.5 md-text-accent" />
          <span>{draggingAccounts.label}</span>
          <span className="md-fs-2xs text-slate-400">
            {draggingAccounts.hoverGroup
              ? "· 松手立即归入该组"
              : "· 拖至左侧分组松手"}
          </span>
        </div>
      )}

      {/* 邮件卡片右键上下文菜单（独立 GPU 合成层） */}
      <AnimatePresence>
        {mailCtxMenu && (
          <motion.div
            initial={{ opacity: 0, scale: 0.91, y: 7 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{
              opacity: 0,
              scale: 0.95,
              y: 4,
              transition: TRANSITION_POPOVER_EXIT,
            }}
            ref={mailCtxMenuRef}
            transition={TRANSITION_POPOVER}
            style={{
              top: mailCtxMenuPos.top,
              left: mailCtxMenuPos.left,
              transformOrigin: "top left",
            }}
            onClick={(e) => e.stopPropagation()}
            className="md-popover-surface fixed z-50 w-[15.5rem] max-h-[calc(100vh-1.25rem)] overflow-y-auto rounded-2xl border border-slate-200/90 dark:border-white/12 p-1.5 text-xs text-slate-700 dark:text-slate-200"
          >
            <div
              data-no-i18n={mailCtxMenu.mail.subject ? "true" : undefined}
              className="md-fs-xs px-2.5 py-1 font-bold text-slate-400 truncate border-b border-slate-100 dark:border-white/8 mb-1"
            >
              {mailCtxMenu.mail.subject || "（无主题）"}
            </div>

            {mailCtxMenu.mail.matchedValues[0] && (
              <button
                onClick={() => {
                  copyText(
                    mailCtxMenu.mail.matchedValues[0],
                    `验证码 ${mailCtxMenu.mail.matchedValues[0]} `,
                  );
                  setMailCtxMenu(null);
                }}
                className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 font-semibold text-emerald-600 dark:text-emerald-400 hover:bg-emerald-500/10 transition cursor-pointer"
              >
                <KeyRound className="h-3.5 w-3.5 shrink-0" />
                <span className="truncate">
                  复制验证码 ({mailCtxMenu.mail.matchedValues[0]})
                </span>
              </button>
            )}

            {mailCtxMenu.mail.actionLinks?.[0] && (
              <>
                <button
                  onClick={() => {
                    copyText(
                      mailCtxMenu.mail.actionLinks![0],
                      "验证 / 激活链接",
                    );
                    setMailCtxMenu(null);
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 font-semibold text-sky-600 dark:text-sky-400 hover:bg-sky-500/10 transition cursor-pointer"
                >
                  <Link2 className="h-3.5 w-3.5 shrink-0" />
                  <span>复制验证 / 激活链接</span>
                </button>
                <button
                  onClick={() => {
                    const link = mailCtxMenu.mail.actionLinks![0];
                    setMailCtxMenu(null);
                    handleSilentVisitSingleLink(link);
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 font-semibold text-indigo-600 dark:text-indigo-300 hover:bg-indigo-500/10 transition cursor-pointer"
                >
                  <Zap className="h-3.5 w-3.5 shrink-0" />
                  <span>静默请求激活此链接</span>
                </button>
                <button
                  onClick={() => {
                    const link = mailCtxMenu.mail.actionLinks![0];
                    setMailCtxMenu(null);
                    props.onExternalLink(link);
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
                >
                  <ExternalLink className="h-3.5 w-3.5 shrink-0 text-sky-500" />
                  <span>在外部浏览器打开链接</span>
                </button>
              </>
            )}

            {(() => {
              const genuineCtxSub = extractGenuineCatchAllSub(
                mailCtxMenu.mail,
                activeAccount?.email,
              );
              if (!genuineCtxSub) return null;
              return (
                <button
                  onClick={() => {
                    setMailCtxMenu(null);
                    handleCopyDirectApiCodeUrl({ catchAllSub: genuineCtxSub });
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 font-semibold text-violet-600 dark:text-violet-300 hover:bg-violet-500/10 transition cursor-pointer"
                >
                  <Link2 className="h-3.5 w-3.5 shrink-0" />
                  <span className="truncate">
                    复制子号取码直链 ({genuineCtxSub})
                  </span>
                </button>
              );
            })()}

            <button
              onClick={() => {
                copyText(mailCtxMenu.mail.subject || "", "邮件主题");
                setMailCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <Copy className="h-3.5 w-3.5 shrink-0 text-slate-400" />
              <span>复制邮件主题</span>
            </button>

            {mailCtxMenu.mail.sender && (
              <button
                onClick={() => {
                  copyText(mailCtxMenu.mail.sender, "发件人地址");
                  setMailCtxMenu(null);
                }}
                className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
              >
                <Mail className="h-3.5 w-3.5 shrink-0 text-slate-400" />
                <span className="truncate">复制发件人地址</span>
              </button>
            )}

            <div className="my-1 border-t border-slate-100 dark:border-white/8" />

            <button
              onClick={() => {
                props.onToggleMessageRead(
                  mailCtxMenu.mail.messageId,
                  !mailCtxMenu.mail.isRead,
                );
                setMailCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <MailOpen className="h-3.5 w-3.5 shrink-0 text-blue-500" />
              <span>
                {mailCtxMenu.mail.isRead ? "标记为未读" : "标记为已读"}
              </span>
            </button>

            <button
              onClick={() => {
                props.onToggleMessageStar(
                  mailCtxMenu.mail.messageId,
                  !mailCtxMenu.mail.isStarred,
                );
                setMailCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <Star
                className={`h-3.5 w-3.5 shrink-0 ${
                  mailCtxMenu.mail.isStarred
                    ? "fill-amber-400 text-amber-400"
                    : "text-amber-500"
                }`}
              />
              <span>
                {mailCtxMenu.mail.isStarred ? "取消星标收藏" : "设为星标收藏"}
              </span>
            </button>

            {props.onUpdateMessageNote && (
              <button
                onClick={() => {
                  const targetMail = mailCtxMenu.mail;
                  setMailCtxMenu(null);
                  handleEditMessageNote(targetMail);
                }}
                className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
              >
                <Bookmark className="h-3.5 w-3.5 shrink-0 text-amber-500" />
                <span>
                  {mailCtxMenu.mail.note ? "修改邮件备注" : "设置邮件备注"}
                </span>
              </button>
            )}

            <button
              onClick={() => {
                const owner =
                  activeAccount ??
                  accounts.find(
                    (a) => a.accountId === mailCtxMenu.mail.accountId,
                  );
                const mid = mailCtxMenu.mail.messageId;
                setMailCtxMenu(null);
                if (owner) {
                  props.onOpenStandaloneViewer(owner, mid);
                }
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <Maximize2 className="h-3.5 w-3.5 shrink-0 text-indigo-500" />
              <span>在独立大窗中打开</span>
            </button>

            <button
              onClick={() => {
                const mid = mailCtxMenu.mail.messageId;
                setMailCtxMenu(null);
                handlePrintMailById(mid);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <Printer className="h-3.5 w-3.5 shrink-0 text-emerald-500" />
              <span>打印 / 导出为 PDF</span>
            </button>

            {props.onExportMessagesHtml && (
              <button
                onClick={() => {
                  const mid = mailCtxMenu.mail.messageId;
                  setMailCtxMenu(null);
                  props.onExportMessagesHtml?.([mid]);
                }}
                className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
              >
                <FileCode className="h-3.5 w-3.5 shrink-0 text-indigo-500" />
                <span>导出为 HTML 网页归档</span>
              </button>
            )}

            <button
              onClick={() => {
                const mid = mailCtxMenu.mail.messageId;
                setMailCtxMenu(null);
                props.onExportEml(mid);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <Download className="h-3.5 w-3.5 shrink-0 text-slate-400" />
              <span>导出原始邮件 (.eml)</span>
            </button>

            {props.onDeleteMessages && (
              <>
                <div className="my-1 border-t border-slate-100 dark:border-white/8" />
                <button
                  onClick={() => {
                    const mid = mailCtxMenu.mail.messageId;
                    setMailCtxMenu(null);
                    setMailBatchMode(true);
                    setCheckedMailIds((prev) => {
                      const next = new Set(prev);
                      next.add(mid);
                      return next;
                    });
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
                >
                  <CheckCheck className="h-3.5 w-3.5 shrink-0 md-text-accent" />
                  <span>进入批量勾选管理</span>
                </button>
                <button
                  onClick={() => {
                    const mid = mailCtxMenu.mail.messageId;
                    const subj = mailCtxMenu.mail.subject || "（无主题）";
                    setMailCtxMenu(null);
                    openMailDeleteModal([mid], subj, true);
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 text-amber-600 dark:text-amber-400 hover:bg-amber-500/10 transition cursor-pointer"
                >
                  <RotateCcw className="h-3.5 w-3.5 shrink-0" />
                  <span>从本地移除以便重收</span>
                </button>
                <button
                  onClick={() => {
                    const mid = mailCtxMenu.mail.messageId;
                    const subj = mailCtxMenu.mail.subject || "（无主题）";
                    setMailCtxMenu(null);
                    openMailDeleteModal([mid], subj);
                  }}
                  className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 text-red-600 dark:text-red-400 hover:bg-red-500/10 transition cursor-pointer"
                >
                  <Trash2 className="h-3.5 w-3.5 shrink-0" />
                  <span>删除此邮件 (Del)</span>
                </button>
                {visibleMessages.length > 1 && (
                  <button
                    onClick={() => {
                      const allIds = visibleMessages.map((x) => x.messageId);
                      setMailCtxMenu(null);
                      openMailDeleteModal(
                        allIds,
                        `当前列表中的全部 ${allIds.length} 封邮件`,
                      );
                    }}
                    className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 text-red-600 dark:text-red-400 hover:bg-red-500/10 transition cursor-pointer"
                  >
                    <Trash2 className="h-3.5 w-3.5 shrink-0" />
                    <span>清空当前列表 ({visibleMessages.length} 封)</span>
                  </button>
                )}
              </>
            )}
          </motion.div>
        )}
      </AnimatePresence>

      <AnimatePresence>
        {pendingDeleteMails && (
          <DeleteMessagesModal
            key={`workspace-delete-mails-modal:${
              pendingDeleteMails.skipTombstone ? "re" : "std"
            }`}
            count={pendingDeleteMails.ids.length}
            scopeLabel={pendingDeleteMails.label}
            busy={deletingMails}
            initialSkipTombstone={Boolean(pendingDeleteMails.skipTombstone)}
            onConfirm={executePendingMailDelete}
            onClose={() => !deletingMails && setPendingDeleteMails(null)}
          />
        )}
      </AnimatePresence>
    </div>
  );
});
WorkspaceTab.displayName = "WorkspaceTab";
