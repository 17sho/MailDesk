import React, { useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { AnimatePresence, motion } from "framer-motion";
import {
  CheckCheck,
  Columns3,
  Copy,
  CornerUpLeft,
  CornerUpRight,
  Download,
  ExternalLink,
  Eye,
  EyeOff,
  Filter,
  FolderPlus,
  Globe,
  Image as ImageIcon,
  Inbox,
  KeyRound,
  Languages,
  Mail,
  MailOpen,
  Maximize2,
  Moon,
  PanelLeftClose,
  PanelLeftOpen,
  Paperclip,
  Pencil,
  Play,
  Radar,
  RefreshCw,
  Search,
  Send,
  ShieldAlert,
  Star,
  Sun,
  Tag as TagIcon,
  Trash2,
  Zap,
} from "lucide-react";
import {
  classifyFolderKind,
  computeFontMetrics,
  formatAccountCredentialLine,
  STATUS_COLORS,
  type EmailAccount,
  type EnterpriseSettings,
  type Group,
  type MailAttachment,
  type MailMessageDetail,
  type MailMessageSummary,
  type ProxyConfig,
  type Tag,
} from "../types";
import type { TranslatedMailResult } from "../emailTranslator";
import { IsolatedEmailFrame } from "./IsolatedEmailFrame";
import {
  AvatarBadge,
  CopyChip,
  ProviderBadge,
  SPRING_FAST,
  UiRowSelector,
  UiSelect,
  UiSwitch,
  useDialog,
} from "./UiPrimitives";

interface WorkspaceTabProps {
  accounts: EmailAccount[];
  groups: Group[];
  tags: Tag[];
  proxies: ProxyConfig[];
  settings: EnterpriseSettings;
  hiddenColumns: string[];
  statusFilterExternal: string;
  mailFilterExternal?: "all" | "unread" | "junk" | "sent" | "starred" | "";
  onClearExternalFilter: () => void;
  onExportAccounts?: (
    kind: "accounts_txt" | "accounts_csv",
    accountIds: number[] | null,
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
  onEditAccount: (account: EmailAccount) => void;
  onComposeForAccounts: (accountIds: number[]) => void;
  onCopyTotp: (accountId: number) => void;
  refreshingTokens?: boolean;
  onRefreshOauthTokens?: (accountIds: number[], outlookOnly?: boolean) => void;
  onCopyFreshAccessToken?: (accountId: number) => void;
  onDiscoverServer: (accountId: number) => void;
  onSmtpProbe: (accountId: number) => void;
  onSecurityAudit: (account: EmailAccount) => void;
  onOpenWebmail: (accountId: number) => void;
  onOpenStandaloneViewer: (account: EmailAccount, messageId?: number) => void;
  onOpenContentFilter: (accountId: number | null) => void;
  messages: MailMessageSummary[];
  selectedAccountId: number | null;
  onSelectAccount: (accountId: number | null) => void;
  selectedMessageDetail: MailMessageDetail | null;
  onSelectMessage: (messageId: number, forceRemoteImages?: boolean) => void;
  messageQuery: string;
  onMessageQueryChange: (q: string) => void;
  onSaveAttachment: (att: MailAttachment) => void;
  onExportEml: (messageId: number) => void;
  onTranslateDetail: (
    detail: MailMessageDetail,
  ) => Promise<TranslatedMailResult | null>;
  onExternalLink: (url: string) => void;
  isDarkTheme: boolean;
  emailDarkAdapt: boolean;
  onToggleEmailDarkAdapt: () => void;
  onToggleRealtimeIdle: (accountId: number, enabled: boolean) => void;
  onReplyMessage: (detail: MailMessageDetail) => void;
  onForwardMessage: (detail: MailMessageDetail) => void;
  onToggleMessageRead: (messageId: number, isRead: boolean) => void;
  onMarkAllRead: (accountId: number | null) => void;
  onToggleMessageStar: (messageId: number, isStarred: boolean) => void;
  fontSize?: number;
  onToast: (msg: string) => void;
}

const OPTIONAL_COLUMNS = [
  { key: "credentials", label: "密码 / Token" },
  { key: "provider", label: "邮箱类型" },
  { key: "protocol", label: "协议" },
  { key: "server", label: "服务器" },
  { key: "tags", label: "标签" },
  { key: "lastFetch", label: "最近收件" },
  { key: "status", label: "状态" },
];

export const WorkspaceTab: React.FC<WorkspaceTabProps> = (props) => {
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
  const fontMetrics = useMemo(
    () => computeFontMetrics(props.fontSize),
    [props.fontSize],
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
  const effectiveSidebarWidth = Math.max(
    sidebarWidth,
    fontMetrics.minSidebarWidth,
  );
  const effectiveMailListWidth = Math.max(
    mailListWidth,
    fontMetrics.minMailListWidth,
  );
  const [activeDrag, setActiveDrag] = useState<
    "sidebar" | "vertical" | "maillist" | null
  >(null);
  const rightColumnRef = useRef<HTMLDivElement | null>(null);

  const [selectedGroupFilter, setSelectedGroupFilter] = useState<
    "all" | "ungrouped" | number
  >("all");
  const [checkedIds, setCheckedIds] = useState<Set<number>>(new Set());
  const [accountSearch, setAccountSearch] = useState("");
  const [tagFilter, setTagFilter] = useState<number | "all">("all");
  const [statusFilter, setStatusFilter] = useState<string>("all");
  const [moveTargetGroup, setMoveTargetGroup] = useState<string>("");
  const [showColumnMenu, setShowColumnMenu] = useState(false);

  const [ctxMenu, setCtxMenu] = useState<{
    x: number;
    y: number;
    account: EmailAccount;
  } | null>(null);

  const [translatedCache, setTranslatedCache] = useState<{
    cacheKey: string;
    result: TranslatedMailResult;
  } | null>(null);
  const [showingTranslation, setShowingTranslation] = useState(false);
  const [translating, setTranslating] = useState(false);
  // 默认小眼睛隐藏所有密码与 Refresh Token，支持全局显隐与单行独立小眼睛偷看
  const [showPlainSecrets, setShowPlainSecrets] = useState<boolean>(false);
  const [revealedRowIds, setRevealedRowIds] = useState<Set<number>>(
    () => new Set(),
  );
  const togglePlainSecrets = () => {
    if (showPlainSecrets) {
      setShowPlainSecrets(false);
      setRevealedRowIds(new Set());
    } else {
      setShowPlainSecrets(true);
    }
  };
  const toggleRowSecret = (accountId: number) => {
    if (showPlainSecrets) {
      // 全局明文开启时，点击单行小眼睛转为仅隐藏该行（退出全局全开，保留其余行或单切）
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
    "all" | "unread" | "junk" | "sent" | "starred"
  >("all");

  useEffect(() => {
    if (props.mailFilterExternal) {
      setMailViewFilter(props.mailFilterExternal);
      onClearExternalFilter();
    }
  }, [props.mailFilterExternal, onClearExternalFilter]);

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

  const visibleMessages = useMemo(() => {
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

  const mailListParentRef = useRef<HTMLDivElement | null>(null);
  const mailVirtualizer = useVirtualizer({
    count: visibleMessages.length,
    getScrollElement: () => mailListParentRef.current,
    estimateSize: () => fontMetrics.mailCardEstimateHeight,
    overscan: 10,
  });

  useEffect(() => {
    mailVirtualizer.measure();
  }, [fontMetrics.mailCardEstimateHeight, effectiveMailListWidth, mailVirtualizer]);

  // Superhuman 风格全键盘极速刷信流 (J/K/↑/↓ 翻信、C 复制验证码、S 星标、U 未读、R 回复、F 转发)
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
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
      if (document.querySelector(".fixed.inset-0")) return;

      const k = e.key.toLowerCase();
      if (k === "j" || e.key === "ArrowDown") {
        if (visibleMessages.length === 0) return;
        e.preventDefault();
        const curId = selectedMessageDetail?.summary.messageId;
        const curIdx = visibleMessages.findIndex((m) => m.messageId === curId);
        const nextIdx =
          curIdx < 0 ? 0 : Math.min(visibleMessages.length - 1, curIdx + 1);
        const nextMsg = visibleMessages[nextIdx];
        if (nextMsg && nextMsg.messageId !== curId) {
          onSelectMessage(nextMsg.messageId);
          mailVirtualizer.scrollToIndex(nextIdx, { align: "auto" });
        }
      } else if (k === "k" || e.key === "ArrowUp") {
        if (visibleMessages.length === 0) return;
        e.preventDefault();
        const curId = selectedMessageDetail?.summary.messageId;
        const curIdx = visibleMessages.findIndex((m) => m.messageId === curId);
        const prevIdx = curIdx <= 0 ? 0 : curIdx - 1;
        const prevMsg = visibleMessages[prevIdx];
        if (prevMsg && prevMsg.messageId !== curId) {
          onSelectMessage(prevMsg.messageId);
          mailVirtualizer.scrollToIndex(prevIdx, { align: "auto" });
        }
      } else if (k === "c" && selectedMessageDetail) {
        const firstCode = selectedMessageDetail.summary.matchedValues[0];
        if (firstCode) {
          e.preventDefault();
          navigator.clipboard
            .writeText(firstCode)
            .then(() => onToast(`⚡ 已复制验证码 ${firstCode}`))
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

  // 分栏拖拽处理（随当前字号自动伸缩上下限）
  useEffect(() => {
    if (!activeDrag) return;
    const onMove = (e: MouseEvent) => {
      if (activeDrag === "sidebar") {
        const railW = Math.round(66 * fontMetrics.scale);
        const maxSide = Math.round(390 * fontMetrics.scale);
        const next = Math.min(
          maxSide,
          Math.max(fontMetrics.minSidebarWidth, e.clientX - railW),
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
        const maxMailW = Math.max(
          fontMetrics.minMailListWidth + 120,
          Math.min(Math.round(580 * fontMetrics.scale), rect.width - 260),
        );
        const next = Math.min(
          maxMailW,
          Math.max(fontMetrics.minMailListWidth, e.clientX - rect.left),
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
  }, [activeDrag, fontMetrics]);

  useEffect(() => {
    if (statusFilterExternal) {
      setStatusFilter(statusFilterExternal);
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
      setShowColumnMenu(false);
    };
    window.addEventListener("click", close);
    return () => window.removeEventListener("click", close);
  }, []);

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

  const filteredAccounts = useMemo(() => {
    const q = accountSearch.trim().toLowerCase();
    return accounts.filter((acc) => {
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
      } else if (statusFilter !== "all" && acc.status !== statusFilter) {
        return false;
      }
      if (q) {
        const hay = `${acc.email} ${acc.provider} ${acc.statusLabel} ${acc.host}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [accounts, selectedGroupFilter, descendantMap, tagFilter, statusFilter, accountSearch]);

  const checkedList = useMemo(
    () =>
      filteredAccounts
        .map((a) => a.accountId!)
        .filter((id) => id != null && checkedIds.has(id)),
    [filteredAccounts, checkedIds],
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

  const toggleOneCheck = (id: number) => {
    const next = new Set(checkedIds);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    setCheckedIds(next);
  };

  const tableParentRef = useRef<HTMLDivElement | null>(null);
  const rowVirtualizer = useVirtualizer({
    count: filteredAccounts.length,
    getScrollElement: () => tableParentRef.current,
    estimateSize: () => fontMetrics.accountRowHeight,
    overscan: 14,
  });

  useEffect(() => {
    rowVirtualizer.measure();
  }, [fontMetrics.accountRowHeight, rowVirtualizer]);

  const copyText = async (val: string, label: string) => {
    try {
      await navigator.clipboard.writeText(val);
      onToast(`${label}已复制`);
    } catch {
      onToast("复制失败");
    }
  };

  const activeAccount = useMemo(
    () => accounts.find((a) => a.accountId === selectedAccountId) ?? null,
    [accounts, selectedAccountId],
  );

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

  const currentMailCacheKey = selectedMessageDetail
    ? `${selectedMessageDetail.summary.messageId}:${selectedMessageDetail.sanitizedWebHtml.length}`
    : "";
  const activeTranslation =
    showingTranslation &&
    translatedCache &&
    translatedCache.cacheKey === currentMailCacheKey
      ? translatedCache.result
      : null;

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
    setTranslating(true);
    try {
      const res = await props.onTranslateDetail(selectedMessageDetail);
      if (res !== null) {
        setTranslatedCache({ cacheKey: currentMailCacheKey, result: res });
        setShowingTranslation(true);
      }
    } finally {
      setTranslating(false);
    }
  };

  const isColVisible = (key: string) => !hiddenColumns.includes(key);

  // 共享 CSS Grid 列宽规范（以 rem 为基准随字号等比伸缩，表头与虚拟行 100% 严丝合缝对齐）
  const hasAnyRevealedSecret = showPlainSecrets || revealedRowIds.size > 0;
  const accountGridSpec = useMemo(() => {
    const cols: string[] = ["2.1rem", "minmax(12.5rem, 2.2fr)"];
    let minRem = 2.1 + 12.5;
    let count = 2;
    const addCol = (track: string, rem: number) => {
      cols.push(track);
      minRem += rem;
      count += 1;
    };
    if (!hiddenColumns.includes("credentials")) {
      addCol(
        hasAnyRevealedSecret
          ? "minmax(13.5rem, 1.9fr)"
          : "minmax(10.8rem, 1.45fr)",
        hasAnyRevealedSecret ? 13.5 : 10.8,
      );
    }
    if (!hiddenColumns.includes("provider")) addCol("5.8rem", 5.8);
    if (!hiddenColumns.includes("protocol")) addCol("4.3rem", 4.3);
    if (!hiddenColumns.includes("server"))
      addCol("minmax(9.2rem, 1.35fr)", 9.2);
    if (!hiddenColumns.includes("tags")) addCol("6.8rem", 6.8);
    if (!hiddenColumns.includes("lastFetch")) addCol("7.4rem", 7.4);
    if (!hiddenColumns.includes("status")) addCol("7.4rem", 7.4);
    const totalGapRem = Math.max(0, count - 1) * 0.5 + 1.75;
    return {
      gridTemplateColumns: cols.join(" "),
      minWidthRem: Number((minRem + totalGapRem).toFixed(2)),
    };
  }, [hiddenColumns, hasAnyRevealedSecret]);

  const renderGroupNodes = (parentId: number | null, depth: number) => {
    const nodes = groups.filter((g) => g.parentId === parentId);
    return nodes.map((g) => {
      const gid = g.groupId!;
      const allowed = descendantMap.get(gid);
      const cnt = accounts.filter((a) => a.groupId && allowed?.has(a.groupId)).length;
      const active = selectedGroupFilter === gid;
      return (
        <div key={gid}>
          <div
            style={{ paddingLeft: `${10 + depth * 12}px` }}
            className={`group flex items-center justify-between rounded-xl pr-2 py-1.5 text-xs transition cursor-pointer ${
              active
                ? "md-accent-gradient text-white font-semibold shadow-xs"
                : "text-slate-700 dark:text-slate-300 hover:bg-slate-100/80 dark:hover:bg-white/[0.05]"
            }`}
            onClick={() => setSelectedGroupFilter(gid)}
          >
            <span className="truncate">{g.name}</span>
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

  return (
    <div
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
            animate={{ width: effectiveSidebarWidth + 5, opacity: 1 }}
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
              className="md-pane-1 shrink-0 backdrop-blur-md flex flex-col h-full"
            >
              <div className="flex items-center justify-between gap-1 px-3 py-2.5 border-b border-slate-200/70 dark:border-white/[0.06]">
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

            <div className="flex-1 overflow-y-auto p-2 space-y-0.5">
              <div
                onClick={() => setSelectedGroupFilter("all")}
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
                onClick={() => setSelectedGroupFilter("ungrouped")}
                className={`flex items-center justify-between gap-2 rounded-xl px-2.5 py-1.5 text-xs transition cursor-pointer ${
                  selectedGroupFilter === "ungrouped"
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
            </div>

            {/* 底部彩色标签面板 */}
            <div className="border-t border-slate-200/70 dark:border-white/[0.06] p-2.5">
              <div className="mb-2 flex items-center justify-between gap-1">
                <span className="md-fs-sm font-bold text-slate-500 dark:text-slate-400">
                  标签池
                </span>
                <button
                  onClick={handleNewTag}
                  className="md-fs-sm font-semibold text-blue-600 dark:text-sky-400 hover:underline cursor-pointer whitespace-nowrap"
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
                    <span className="truncate max-w-[7rem]">{t.name}</span>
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

            {/* 拖拽分隔条 1：左侧目录宽度 */}
            <div
              onMouseDown={() => setActiveDrag("sidebar")}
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
          style={{ height: `${topPaneRatio}%` }}
          className="md-pane-1 min-h-[170px] flex flex-col"
        >
          {/* 操作栏 */}
          <div className="flex flex-wrap items-center justify-between gap-2 px-3.5 py-2 border-b border-slate-200/70 dark:border-white/[0.06]">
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
                {filteredAccounts.length} / {accounts.length}
              </span>
              <AnimatePresence>
                {checkedList.length > 0 && (
                  <motion.span
                    initial={{ scale: 0.85, opacity: 0 }}
                    animate={{ scale: 1, opacity: 1 }}
                    exit={{ scale: 0.85, opacity: 0 }}
                    className="md-fs-sm rounded-full bg-blue-500/15 px-2.5 py-0.5 font-bold text-blue-600 dark:text-sky-400 whitespace-nowrap"
                  >
                    已勾选 {checkedList.length}
                  </motion.span>
                )}
              </AnimatePresence>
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
                    ? "md-active-pill border"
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

              {props.onRefreshOauthTokens && (
                <motion.button
                  whileTap={{ scale: 0.95 }}
                  disabled={
                    props.refreshingTokens ||
                    !accounts.some((a) => a.hasOauth)
                  }
                  onClick={() =>
                    props.onRefreshOauthTokens?.(
                      checkedList.length > 0 ? checkedList : [],
                      checkedList.length === 0,
                    )
                  }
                  title={
                    checkedList.length > 0
                      ? "立即向微软/服务端刷新所勾选账号的最新 OAuth Refresh Token 并加密保存"
                      : "一键自动刷新全部 Outlook 账号的最新 OAuth Refresh Token 并加密保存保活"
                  }
                  className="inline-flex items-center gap-1 rounded-xl border border-emerald-500/30 bg-emerald-500/8 px-2.5 py-1 text-xs font-semibold text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/15 disabled:opacity-40 transition cursor-pointer whitespace-nowrap"
                >
                  <RefreshCw
                    className={`h-3 w-3 shrink-0 ${
                      props.refreshingTokens ? "animate-spin" : ""
                    }`}
                  />
                  {props.refreshingTokens
                    ? "刷票中…"
                    : checkedList.length > 0
                      ? `刷新 Token (${checkedList.length})`
                      : "刷新 Outlook Token"}
                </motion.button>
              )}

              {props.onExportAccounts && (
                <motion.button
                  whileTap={{ scale: 0.95 }}
                  disabled={accounts.length === 0}
                  onClick={() =>
                    props.onExportAccounts?.(
                      "accounts_txt",
                      checkedList.length > 0 ? checkedList : null,
                    )
                  }
                  title="导出完整明文凭据 TXT (邮箱----密码----ClientID----RefreshToken)"
                  className="inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-white/5 disabled:opacity-40 transition cursor-pointer whitespace-nowrap"
                >
                  <Download className="h-3 w-3 shrink-0" />
                  {checkedList.length > 0
                    ? `导出勾选 (${checkedList.length})`
                    : "导出凭据"}
                </motion.button>
              )}

              <motion.button
                whileTap={{ scale: 0.95 }}
                disabled={!selectedAccountId}
                onClick={() =>
                  selectedAccountId && props.onFetchAccounts([selectedAccountId])
                }
                className="md-accent-gradient inline-flex items-center gap-1 rounded-xl px-3 py-1 text-xs font-semibold text-white disabled:opacity-40 transition cursor-pointer shadow-2xs whitespace-nowrap"
              >
                <Play className="h-3 w-3 shrink-0 fill-current" />
                收取当前
              </motion.button>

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
                      initial={{ opacity: 0, y: 5, scale: 0.95 }}
                      animate={{ opacity: 1, y: 0, scale: 1 }}
                      exit={{ opacity: 0, y: 4, scale: 0.95 }}
                      transition={SPRING_FAST}
                      className="md-modal-surface absolute right-0 top-[calc(100%+0.35rem)] z-30 w-[12rem] rounded-2xl border border-slate-200 dark:border-white/12 backdrop-blur-xl p-1.5 shadow-xl space-y-0.5"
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
                    </motion.div>
                  )}
                </AnimatePresence>
              </div>

              <motion.button
                whileTap={{ scale: 0.95 }}
                disabled={checkedList.length === 0 && !selectedAccountId}
                onClick={() =>
                  props.onComposeForAccounts(
                    checkedList.length > 0
                      ? checkedList
                      : selectedAccountId
                        ? [selectedAccountId]
                        : [],
                  )
                }
                className="inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 px-2.5 py-1 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-white/5 disabled:opacity-40 transition cursor-pointer whitespace-nowrap"
              >
                <Send className="h-3 w-3 shrink-0" />
                批量发件
              </motion.button>

              <motion.button
                whileTap={{ scale: 0.95 }}
                disabled={checkedList.length === 0}
                onClick={async () => {
                  const ok = await dialog.confirm({
                    title: "删除所选邮箱",
                    message: `确认永久删除所选的 ${checkedList.length} 个邮箱账号及其本地缓存邮件吗？该操作不可撤销。`,
                    confirmLabel: "确认删除",
                    danger: true,
                  });
                  if (ok) {
                    props.onDeleteAccounts(checkedList);
                    setCheckedIds(new Set());
                  }
                }}
                className="inline-flex items-center gap-1 rounded-xl border border-red-200 dark:border-red-500/25 px-2.5 py-1 text-xs font-semibold text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-500/15 disabled:opacity-35 transition cursor-pointer whitespace-nowrap"
              >
                <Trash2 className="h-3 w-3 shrink-0" />
                删除
              </motion.button>
            </div>
          </div>

          {/* 搜索与多维过滤条 */}
          <div className="flex flex-wrap items-center gap-2 px-3.5 py-1.5 border-b border-slate-200/60 dark:border-white/[0.05] bg-slate-50/70 dark:bg-white/[0.015]">
            <div className="relative flex-1 min-w-[180px]">
              <Search className="absolute left-2.5 top-2 h-3.5 w-3.5 text-slate-400" />
              <input
                value={accountSearch}
                onChange={(e) => setAccountSearch(e.target.value)}
                placeholder="即时检索邮箱、服务商、主机或状态…"
                className="md-input w-full rounded-xl border border-slate-200/80 dark:border-white/10 bg-white dark:bg-white/[0.04] pl-8 pr-2.5 py-1 text-xs text-slate-800 dark:text-slate-100"
              />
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
                })),
              ]}
            />

            <UiSelect
              size="sm"
              className="min-w-[8.2rem]"
              value={statusFilter}
              onChange={setStatusFilter}
              options={[
                { value: "all", label: "全部状态" },
                { value: "abnormal", label: "异常待处理", dotColor: "#f59e0b" },
                { value: "success", label: "连接正常", dotColor: "#10b981" },
                { value: "disconnected", label: "未连接", dotColor: "#94a3b8" },
                { value: "connecting", label: "正在连接", dotColor: "#3b82f6" },
              ]}
            />

            <UiSelect
              size="sm"
              className="min-w-[8rem]"
              value={moveTargetGroup}
              placeholder="移至分组…"
              onChange={setMoveTargetGroup}
              options={[
                { value: "", label: "移至分组…" },
                { value: "none", label: "未分组" },
                ...groups.map((g) => ({
                  value: String(g.groupId),
                  label: g.name,
                })),
              ]}
            />
            <button
              disabled={!moveTargetGroup || checkedList.length === 0}
              onClick={() => {
                const gid =
                  moveTargetGroup === "none" ? null : Number(moveTargetGroup);
                props.onMoveGroup(checkedList, gid);
                setMoveTargetGroup("");
              }}
              className="rounded-xl border border-slate-200/80 dark:border-white/10 bg-white dark:bg-white/[0.04] px-2.5 py-1 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-35 transition cursor-pointer whitespace-nowrap"
            >
              应用
            </button>
          </div>

          {/* 共享 CSS Grid 黏性表头 + 虚拟滚动表体（任意字号与任意列宽下 100% 像素级对齐，超宽时平滑横向联动滚动） */}
          <div ref={tableParentRef} className="flex-1 overflow-auto relative">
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
                <div className="truncate">邮箱账号（单击复制）</div>
                {isColVisible("credentials") && (
                  <div className="flex items-center gap-1.5 min-w-0">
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
                          ? "md-text-accent bg-blue-500/12"
                          : "text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 hover:bg-black/5 dark:hover:bg-white/10"
                      }`}
                    >
                      {showPlainSecrets ? (
                        <Eye className="h-3.5 w-3.5" />
                      ) : (
                        <EyeOff className="h-3.5 w-3.5" />
                      )}
                    </button>
                  </div>
                )}
                {isColVisible("provider") && <div className="truncate">服务商</div>}
                {isColVisible("protocol") && <div className="truncate">协议</div>}
                {isColVisible("server") && <div className="truncate">主机端点</div>}
                {isColVisible("tags") && <div className="truncate">标签</div>}
                {isColVisible("lastFetch") && <div className="truncate">最近同步</div>}
                {isColVisible("status") && <div className="truncate">连接状态</div>}
              </div>

              {filteredAccounts.length === 0 ? (
                <div className="flex flex-1 flex-col items-center justify-center py-8 text-xs text-slate-400 gap-1.5">
                  <Inbox className="h-7 w-7 opacity-30" />
                  <span className="font-medium">暂无匹配的邮箱账号</span>
                  <span className="md-fs-sm opacity-80">
                    可将 TXT / CSV / JSON 账号文件直接拖入窗口快速导入
                  </span>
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
                    const serverLabel =
                      acc.protocol === "graph"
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
                          gridTemplateColumns:
                            accountGridSpec.gridTemplateColumns,
                        }}
                        onClick={() => onSelectAccount(aid)}
                        onDoubleClick={() => props.onOpenStandaloneViewer(acc)}
                        onContextMenu={(e) => {
                          e.preventDefault();
                          onSelectAccount(aid);
                          setCtxMenu({ x: e.clientX, y: e.clientY, account: acc });
                        }}
                        className={`grid items-center gap-x-2 px-3.5 text-xs border-b border-slate-100/80 dark:border-white/[0.035] transition-colors cursor-pointer ${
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
                            onChange={() => toggleOneCheck(aid)}
                          />
                        </div>

                        <div
                          className="min-w-0 flex items-center gap-1.5 font-semibold text-slate-800 dark:text-slate-100 hover:text-blue-600 dark:hover:text-sky-400"
                          title="单击复制邮箱地址，双击打开独立阅读器"
                          onClick={(e) => {
                            e.stopPropagation();
                            onSelectAccount(aid);
                            copyText(acc.email, "邮箱地址");
                          }}
                        >
                          <span className="truncate">{acc.email}</span>
                          {acc.realtimeIdle && (
                            <span className="md-fs-2xs inline-flex shrink-0 items-center gap-0.5 rounded bg-emerald-500/15 px-1.5 py-0.2 font-bold text-emerald-600 dark:text-emerald-300">
                              <Zap className="h-2.5 w-2.5 fill-current" />
                              实时
                            </span>
                          )}
                          {acc.proxyId && (
                            <span className="md-fs-2xs shrink-0 rounded bg-purple-500/15 px-1.5 py-0.2 font-bold text-purple-600 dark:text-purple-300">
                              代理
                            </span>
                          )}
                          {acc.hasTotp && (
                            <span className="md-fs-2xs shrink-0 rounded bg-amber-500/15 px-1 py-0.2 font-bold text-amber-600 dark:text-amber-300">
                              2FA
                            </span>
                          )}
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
                                      ? "md-text-accent bg-blue-500/12"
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
                                    onClick={() =>
                                      copyText(acc.secret ?? "", "密码 / 授权码")
                                    }
                                    title={
                                      isRowRevealed
                                        ? `单击复制密码/应用授权码：${acc.secret}`
                                        : "已隐藏保护（单击直接复制密码，或点左侧小眼睛查看）"
                                    }
                                    className="md-fs-xs inline-flex min-w-0 max-w-[9rem] items-center gap-1 rounded-md border border-slate-200/80 dark:border-white/10 bg-slate-100/80 dark:bg-white/[0.05] px-1.5 py-0.5 font-mono text-slate-700 dark:text-slate-200 hover:border-blue-400/60 transition cursor-pointer"
                                  >
                                    <span className="truncate">
                                      {isRowRevealed ? acc.secret : "••••••"}
                                    </span>
                                    <Copy className="h-2.5 w-2.5 shrink-0 opacity-60" />
                                  </button>
                                ) : null}

                                {acc.refreshToken ? (
                                  <div className="inline-flex min-w-0 items-center gap-1">
                                    <button
                                      type="button"
                                      onClick={() =>
                                        copyText(
                                          acc.refreshToken ?? "",
                                          "Refresh Token",
                                        )
                                      }
                                      title={
                                        (isRowRevealed
                                          ? `单击复制最新完整 Refresh Token：\n${acc.refreshToken.slice(0, 80)}…`
                                          : "已隐藏保护（单击直接复制最新 Refresh Token，或点左侧小眼睛查看）") +
                                        (acc.tokenRefreshedAt
                                          ? `\n最近自动刷新：${acc.tokenRefreshedAt.slice(0, 16).replace("T", " ")}`
                                          : "")
                                      }
                                      className="md-fs-xs inline-flex min-w-0 max-w-[9.5rem] items-center gap-1 rounded-md border border-sky-500/25 bg-sky-500/10 px-1.5 py-0.5 font-mono text-sky-700 dark:text-sky-300 hover:bg-sky-500/20 transition cursor-pointer"
                                    >
                                      <span className="md-fs-2xs font-sans font-bold opacity-80 shrink-0">
                                        RT
                                      </span>
                                      <span className="truncate">
                                        {isRowRevealed
                                          ? acc.refreshToken
                                          : "••••••"}
                                      </span>
                                      <Copy className="h-2.5 w-2.5 shrink-0 opacity-70" />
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
                            ) : (
                              <span className="md-fs-sm text-slate-400">—</span>
                            )}
                          </div>
                        )}

                        {isColVisible("provider") && (
                          <div className="min-w-0 overflow-hidden">
                            <ProviderBadge provider={acc.provider} />
                          </div>
                        )}
                        {isColVisible("protocol") && (
                          <div className="md-fs-xs min-w-0 truncate uppercase font-bold text-slate-400">
                            {acc.protocol}
                          </div>
                        )}
                        {isColVisible("server") && (
                          <div className="md-fs-sm min-w-0 truncate text-slate-500 dark:text-slate-400 font-mono">
                            {serverLabel}
                          </div>
                        )}
                        {isColVisible("tags") && (
                          <div className="min-w-0 flex gap-1 overflow-hidden">
                            {acc.tags.slice(0, 2).map((t) => (
                              <span
                                key={t.tagId}
                                className="md-fs-xs inline-flex items-center gap-1 truncate rounded-full px-1.5 py-0.5 bg-slate-100 dark:bg-white/8 text-slate-600 dark:text-slate-300"
                              >
                                <span
                                  className="h-1.5 w-1.5 shrink-0 rounded-full"
                                  style={{ backgroundColor: t.color }}
                                />
                                <span className="truncate">{t.name}</span>
                              </span>
                            ))}
                          </div>
                        )}
                        {isColVisible("lastFetch") && (
                          <div className="md-fs-sm min-w-0 truncate tabular-nums text-slate-400">
                            {acc.lastFetchAt
                              ? acc.lastFetchAt.slice(5, 16).replace("T", " ")
                              : "—"}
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
                                  <span className="absolute inline-flex h-full w-full animate-ping rounded-full bg-blue-400 opacity-75" />
                                  <span className="relative inline-flex h-2 w-2 rounded-full bg-blue-500" />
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

        {/* 拖拽分隔条 2：上下账号表与信件阅读区高度 */}
        <div
          onMouseDown={() => setActiveDrag("vertical")}
          className={`md-resizer-y ${activeDrag === "vertical" ? "dragging" : ""}`}
        />

        {/* 右下：邮件列表 + Spark 风格隔离阅读器 */}
        <div className="flex-1 flex min-h-[180px] overflow-hidden">
          {/* 邮件列表栏（随字号自动保底最小宽度） */}
          <div
            style={{ width: `${effectiveMailListWidth}px` }}
            className="md-pane-1 shrink-0 flex flex-col"
          >
            <div className="flex items-center justify-between gap-2 px-3.5 py-2 border-b border-slate-200/70 dark:border-white/[0.06]">
              <span className="truncate text-xs font-bold text-slate-800 dark:text-slate-100">
                {activeAccount ? activeAccount.email : "全部已收邮件"}
              </span>
              <div className="flex items-center gap-1 shrink-0 whitespace-nowrap">
                {unreadCountInScope > 0 && (
                  <button
                    onClick={() => props.onMarkAllRead(selectedAccountId)}
                    title="将当前范围全部未读邮件标为已读"
                    className="md-fs-xs inline-flex items-center gap-1 rounded-lg px-1.5 py-0.5 font-semibold text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-800 dark:hover:text-slate-100 transition cursor-pointer"
                  >
                    <CheckCheck className="h-3 w-3 shrink-0" />
                    全部已读
                  </button>
                )}
                <button
                  onClick={() => props.onOpenContentFilter(selectedAccountId)}
                  title="内容筛选与提取导出"
                  className="md-text-accent md-fs-sm inline-flex items-center gap-1 rounded-lg px-2 py-0.5 font-semibold hover:bg-black/5 dark:hover:bg-white/8 transition cursor-pointer"
                >
                  <Filter className="h-3 w-3 shrink-0" />
                  提取
                </button>
              </div>
            </div>

            <div className="p-2 space-y-1.5 border-b border-slate-100 dark:border-white/[0.05]">
              <div className="relative">
                <Search className="absolute left-2.5 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-slate-400" />
                <input
                  value={messageQuery}
                  onChange={(e) => onMessageQueryChange(e.target.value)}
                  placeholder="搜索主题、发件人或纯文本…"
                  className="md-input w-full rounded-xl border border-slate-200/80 dark:border-white/10 bg-slate-50 dark:bg-white/[0.04] pl-8 pr-2.5 py-1 text-xs text-slate-800 dark:text-slate-100"
                />
              </div>

              {/* 全部 / 未读 / 垃圾箱 / 已发送 / 星标 分段快速筛选胶囊（自适应折行不溢出） */}
              <div className="flex items-center justify-between gap-1">
                <div className="md-fs-xs relative flex flex-1 flex-wrap items-center gap-0.5 rounded-xl bg-slate-100/90 dark:bg-white/[0.04] p-0.5">
                  {(
                    [
                      { id: "all", label: `全部 ${messages.length}` },
                      { id: "unread", label: `未读 ${unreadCountInScope}` },
                      { id: "junk", label: `垃圾箱 ${junkCountInScope}` },
                      { id: "sent", label: `已发 ${sentCountInScope}` },
                      { id: "starred", label: `★ ${starredCountInScope}` },
                    ] as const
                  ).map((seg) => {
                    const active = mailViewFilter === seg.id;
                    return (
                      <button
                        key={seg.id}
                        type="button"
                        onClick={() => setMailViewFilter(seg.id)}
                        className={`relative flex-1 min-w-[3.4rem] rounded-lg px-1.5 py-1 text-center font-semibold transition cursor-pointer whitespace-nowrap ${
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
                        <span className="relative z-10">{seg.label}</span>
                      </button>
                    );
                  })}
                </div>
              </div>
            </div>

            <div
              ref={mailListParentRef}
              className="flex-1 overflow-y-auto p-1.5 relative"
            >
              {visibleMessages.length === 0 ? (
                <div className="flex h-full flex-col items-center justify-center p-4 text-xs text-slate-400 gap-1">
                  <Mail className="h-6 w-6 opacity-30" />
                  <span>
                    {mailViewFilter === "unread"
                      ? "太棒了，当前没有未读邮件"
                      : mailViewFilter === "junk"
                        ? "当前垃圾箱暂无邮件（点击“并发取件”自动同步垃圾箱）"
                        : mailViewFilter === "sent"
                          ? "当前暂无已发送或发件归档记录"
                          : mailViewFilter === "starred"
                            ? "暂无星标收藏邮件"
                            : "暂无邮件记录"}
                  </span>
                </div>
              ) : (
                <div
                  style={{
                    height: `${mailVirtualizer.getTotalSize()}px`,
                    width: "100%",
                    position: "relative",
                  }}
                >
                  {mailVirtualizer.getVirtualItems().map((virtualItem) => {
                    const m = visibleMessages[virtualItem.index];
                    const active =
                      selectedMessageDetail?.summary.messageId === m.messageId;
                    return (
                      <div
                        key={m.messageId}
                        data-index={virtualItem.index}
                        ref={mailVirtualizer.measureElement}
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
                          onClick={() => onSelectMessage(m.messageId)}
                          onDoubleClick={() =>
                            activeAccount &&
                            props.onOpenStandaloneViewer(
                              activeAccount,
                              m.messageId,
                            )
                          }
                          className={`group rounded-xl p-2.5 transition cursor-pointer border ${
                            active
                              ? "md-active-pill"
                              : "border-transparent hover:bg-slate-100/75 dark:hover:bg-white/[0.035]"
                          }`}
                        >
                          <div className="flex items-center justify-between gap-1.5">
                            <div className="flex items-center gap-1.5 min-w-0">
                              {!m.isRead && (
                                <span
                                  title="未读邮件"
                                  className="md-dot-accent h-2 w-2 shrink-0 rounded-full"
                                />
                              )}
                              <span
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
                              {(() => {
                                const fk = classifyFolderKind(m.folder);
                                if (fk === "junk") {
                                  return (
                                    <span className="md-fs-xs rounded-md bg-amber-500/15 px-1.5 py-0.2 font-bold text-amber-600 dark:text-amber-300">
                                      垃圾箱
                                    </span>
                                  );
                                }
                                if (fk === "sent") {
                                  return (
                                    <span className="md-fs-xs rounded-md bg-cyan-500/15 px-1.5 py-0.2 font-bold text-cyan-700 dark:text-cyan-300">
                                      已发送
                                    </span>
                                  );
                                }
                                return (
                                  <span className="md-fs-xs rounded-md bg-slate-100 dark:bg-white/8 px-1.5 py-0.2 text-slate-500 dark:text-slate-400">
                                    {m.folder}
                                  </span>
                                );
                              })()}
                            </div>
                          </div>

                          <div className="md-fs-sm mt-0.5 truncate text-slate-500 dark:text-slate-400">
                            {classifyFolderKind(m.folder) === "sent" &&
                            m.recipients.length > 0
                              ? `发往：${m.recipients.join(", ")}`
                              : m.senderDisplay || "未知发件人"}
                          </div>

                          <div className="mt-1.5 flex items-center justify-between gap-1">
                            <div className="flex flex-wrap items-center gap-1">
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
                              {m.attachmentCount > 0 && (
                                <span className="md-fs-xs inline-flex items-center gap-0.5 text-slate-400">
                                  <Paperclip className="h-3 w-3" />
                                  {m.attachmentCount}
                                </span>
                              )}
                            </div>
                            <span className="md-fs-xs tabular-nums text-slate-400 whitespace-nowrap">
                              {(m.receivedAt || m.createdAt)
                                .slice(5, 16)
                                .replace("T", " ")}
                            </span>
                          </div>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          </div>

          {/* 拖拽分隔条 3：邮件列表与正文宽度 */}
          <div
            onMouseDown={() => setActiveDrag("maillist")}
            className={`md-resizer-x ${activeDrag === "maillist" ? "dragging" : ""}`}
          />

          {/* Spark Mail 风格信件详情与隔离阅读器 */}
          <div
            className={`md-pane-2 flex-1 flex flex-col min-w-0 ${
              activeDrag ? "pointer-events-none" : ""
            }`}
          >
            <AnimatePresence mode="wait">
              {selectedMessageDetail ? (
                <motion.div
                  key={selectedMessageDetail.summary.messageId}
                  initial={{ opacity: 0, y: 5 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0 }}
                  transition={{ duration: 0.15 }}
                  className="flex h-full flex-col"
                >
                  <div className="md-pane-subtle border-b border-slate-200/70 dark:border-white/[0.07] px-5 py-3 space-y-2.5">
                    <div className="flex flex-wrap items-start justify-between gap-2.5">
                      <h3 className="md-fs-lg min-w-[12rem] flex-1 font-extrabold tracking-tight text-slate-900 dark:text-white select-text leading-snug break-words flex items-center gap-2">
                        <span>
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
                      <div className="md-fs-sm flex flex-wrap items-center gap-1.5">
                        <motion.button
                          whileTap={{ scale: 0.92 }}
                          onClick={() =>
                            props.onToggleMessageStar(
                              selectedMessageDetail.summary.messageId,
                              !selectedMessageDetail.summary.isStarred,
                            )
                          }
                          title="星标收藏 (快捷键 S)"
                          className={`inline-flex items-center gap-1 rounded-xl border px-2 py-1 font-medium transition cursor-pointer ${
                            selectedMessageDetail.summary.isStarred
                              ? "border-amber-400/50 bg-amber-500/15 text-amber-600 dark:text-amber-300"
                              : "border-slate-200/80 dark:border-white/10 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/8"
                          }`}
                        >
                          <Star
                            className={`h-3 w-3 ${
                              selectedMessageDetail.summary.isStarred
                                ? "fill-amber-400 text-amber-400"
                                : ""
                            }`}
                          />
                        </motion.button>
                        <motion.button
                          whileTap={{ scale: 0.95 }}
                          onClick={() =>
                            props.onToggleMessageRead(
                              selectedMessageDetail.summary.messageId,
                              !selectedMessageDetail.summary.isRead,
                            )
                          }
                          title="切换已读/未读状态 (快捷键 U)"
                          className="inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 px-2 py-1 font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer whitespace-nowrap"
                        >
                          <MailOpen className="h-3 w-3 shrink-0" />
                          {selectedMessageDetail.summary.isRead
                            ? "标未读"
                            : "标已读"}
                        </motion.button>
                        <motion.button
                          whileTap={{ scale: 0.95 }}
                          onClick={() => props.onReplyMessage(selectedMessageDetail)}
                          title="快捷回复此邮件 (快捷键 R)"
                          className="inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 px-2.5 py-1 font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer whitespace-nowrap"
                        >
                          <CornerUpLeft className="h-3 w-3 shrink-0 text-blue-500" />
                          回复
                        </motion.button>
                        <motion.button
                          whileTap={{ scale: 0.95 }}
                          onClick={() => props.onForwardMessage(selectedMessageDetail)}
                          title="转发此邮件 (快捷键 F)"
                          className="inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 px-2.5 py-1 font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer whitespace-nowrap"
                        >
                          <CornerUpRight className="h-3 w-3 shrink-0 text-emerald-500" />
                          转发
                        </motion.button>
                        {props.isDarkTheme && (
                          <motion.button
                            whileTap={{ scale: 0.95 }}
                            onClick={props.onToggleEmailDarkAdapt}
                            title={
                              props.emailDarkAdapt
                                ? "当前为智能护眼暗色阅读，点击切换为原色白底纸张"
                                : "当前为原色白底纸张，点击切换为智能护眼暗色阅读"
                            }
                            className={`inline-flex items-center gap-1 rounded-xl border px-2.5 py-1 font-medium transition cursor-pointer whitespace-nowrap ${
                              props.emailDarkAdapt
                                ? "border-indigo-400/40 bg-indigo-500/15 text-indigo-300"
                                : "border-slate-200/80 dark:border-white/10 text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8"
                            }`}
                          >
                            {props.emailDarkAdapt ? (
                              <Moon className="h-3 w-3 shrink-0" />
                            ) : (
                              <Sun className="h-3 w-3 shrink-0 text-amber-400" />
                            )}
                            {props.emailDarkAdapt ? "护眼暗色" : "原色纸张"}
                          </motion.button>
                        )}
                        {selectedMessageDetail.remoteImageUrls.length > 0 && (
                          <motion.button
                            whileTap={{ scale: 0.95 }}
                            onClick={() =>
                              onSelectMessage(
                                selectedMessageDetail.summary.messageId,
                                true,
                              )
                            }
                            className="inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 px-2.5 py-1 font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer whitespace-nowrap"
                          >
                            <ImageIcon className="h-3 w-3 shrink-0 text-sky-500" />
                            远程图 ({selectedMessageDetail.remoteImageUrls.length})
                          </motion.button>
                        )}
                        <motion.button
                          whileTap={{ scale: 0.95 }}
                          disabled={translating}
                          onClick={handleTranslateToggle}
                          className={`inline-flex items-center gap-1 rounded-xl border px-2.5 py-1 font-medium transition cursor-pointer whitespace-nowrap ${
                            activeTranslation !== null
                              ? "md-active-pill md-text-accent border"
                              : "border-slate-200/80 dark:border-white/10 text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8"
                          }`}
                        >
                          <Languages className="h-3 w-3 shrink-0 text-indigo-500" />
                          {translating
                            ? "翻译中…"
                            : activeTranslation !== null
                              ? "切换原文"
                              : translatedCache?.cacheKey === currentMailCacheKey
                                ? "查看译文"
                                : "翻译"}
                        </motion.button>
                        <motion.button
                          whileTap={{ scale: 0.95 }}
                          onClick={() =>
                            props.onExportEml(
                              selectedMessageDetail.summary.messageId,
                            )
                          }
                          className="inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 px-2.5 py-1 font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer whitespace-nowrap"
                        >
                          <Download className="h-3 w-3 shrink-0" />
                          EML
                        </motion.button>
                        {activeAccount && (
                          <motion.button
                            whileTap={{ scale: 0.95 }}
                            onClick={() =>
                              props.onOpenStandaloneViewer(
                                activeAccount,
                                selectedMessageDetail.summary.messageId,
                              )
                            }
                            title="打开独立大窗阅读器"
                            className="inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 px-2 py-1 text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
                          >
                            <Maximize2 className="h-3 w-3" />
                          </motion.button>
                        )}
                      </div>
                    </div>

                    {/* 发件人头像信息行 */}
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
                          <div className="truncate text-xs font-bold text-slate-800 dark:text-slate-100">
                            {selectedMessageDetail.summary.senderDisplay || "未知发件人"}
                          </div>
                          <div className="md-fs-sm truncate text-slate-400">
                            收件人：
                            {selectedMessageDetail.summary.recipients.join(", ") ||
                              selectedMessageDetail.summary.accountEmail}
                            {selectedMessageDetail.summary.catchAllRecipient
                              ? ` · 投递目标 ${selectedMessageDetail.summary.catchAllRecipient}`
                              : ""}
                          </div>
                        </div>
                      </div>

                      {/* 提取验证码一键复制胶囊组 */}
                      {selectedMessageDetail.summary.matchedValues.length > 0 && (
                        <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                          {selectedMessageDetail.summary.matchedValues.map((v) => (
                            <CopyChip
                              key={v}
                              value={v}
                              onCopied={(val) => onToast(`已复制 ${val}`)}
                            />
                          ))}
                        </div>
                      )}
                    </div>

                    {selectedMessageDetail.attachments.length > 0 && (
                      <div className="flex flex-wrap items-center gap-1.5 pt-0.5">
                        {selectedMessageDetail.attachments.map((att) => (
                          <motion.button
                            whileTap={{ scale: 0.96 }}
                            key={att.attachmentId ?? att.filename}
                            onClick={() => props.onSaveAttachment(att)}
                            className="md-fs-sm inline-flex items-center gap-1.5 rounded-lg border border-slate-200/80 dark:border-white/10 bg-slate-50 dark:bg-white/[0.04] px-2.5 py-1 font-medium text-slate-700 dark:text-slate-200 hover:border-blue-400/50 transition cursor-pointer"
                          >
                            <Paperclip className="h-3 w-3 shrink-0 text-blue-500" />
                            {att.filename} (
                            {Math.max(1, Math.round(att.size / 1024))} KB)
                          </motion.button>
                        ))}
                      </div>
                    )}
                  </div>

                  <div className="flex-1 min-h-0 overflow-hidden">
                    <IsolatedEmailFrame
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
                      fontSize={props.fontSize}
                      darkAdapt={props.isDarkTheme && props.emailDarkAdapt}
                      onExternalLink={props.onExternalLink}
                    />
                  </div>
                </motion.div>
              ) : (
                <motion.div
                  key="empty"
                  initial={{ opacity: 0 }}
                  animate={{ opacity: 1 }}
                  className="flex h-full flex-col items-center justify-center p-4 text-center text-xs text-slate-400 gap-2"
                >
                  <Mail className="h-9 w-9 opacity-20" />
                  <span>在左侧选择一封邮件查看详情</span>
                  <span className="md-fs-sm opacity-75">
                    全键盘极速流：J / K 上下翻信 · C 复制验证码 · S 星标 · U 未读 · R 回复 · F 转发
                  </span>
                </motion.div>
              )}
            </AnimatePresence>
          </div>
        </div>
      </div>

      {/* 毛玻璃弹簧右键上下文菜单（自适应字号与视口安全裁剪） */}
      <AnimatePresence>
        {ctxMenu && (
          <motion.div
            initial={{ opacity: 0, scale: 0.94, y: 4 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.95 }}
            transition={SPRING_FAST}
            style={{
              top: Math.max(
                10,
                Math.min(
                  ctxMenu.y,
                  window.innerHeight - Math.round(485 * fontMetrics.scale),
                ),
              ),
              left: Math.max(
                10,
                Math.min(
                  ctxMenu.x,
                  window.innerWidth - Math.round(270 * fontMetrics.scale),
                ),
              ),
            }}
            onClick={(e) => e.stopPropagation()}
            className="md-modal-surface fixed z-50 w-[16.5rem] max-h-[calc(100vh-1.25rem)] overflow-y-auto rounded-2xl border border-slate-200/90 dark:border-white/12 backdrop-blur-xl p-1.5 shadow-2xl text-xs text-slate-700 dark:text-slate-200"
          >
            <div className="md-fs-xs px-2.5 py-1 font-bold text-slate-400 truncate border-b border-slate-100 dark:border-white/8 mb-1">
              {ctxMenu.account.email}
            </div>
            <button
              onClick={() => {
                copyText(ctxMenu.account.email, "邮箱地址");
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <Copy className="h-3.5 w-3.5 text-slate-400" /> 复制邮箱地址
            </button>
            {ctxMenu.account.secret && (
              <button
                onClick={() => {
                  copyText(ctxMenu.account.secret ?? "", "密码 / 应用授权码");
                  setCtxMenu(null);
                }}
                className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
              >
                <KeyRound className="h-3.5 w-3.5 text-emerald-500" /> 复制密码 / 应用授权码
              </button>
            )}
            {ctxMenu.account.refreshToken && (
              <button
                onClick={() => {
                  copyText(ctxMenu.account.refreshToken ?? "", "Refresh Token");
                  setCtxMenu(null);
                }}
                className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
              >
                <KeyRound className="h-3.5 w-3.5 text-sky-500" /> 复制 Refresh Token
              </button>
            )}
            {ctxMenu.account.clientId && (
              <button
                onClick={() => {
                  copyText(ctxMenu.account.clientId, "Client ID");
                  setCtxMenu(null);
                }}
                className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
              >
                <Copy className="h-3.5 w-3.5 text-indigo-400" /> 复制 Client ID
              </button>
            )}
            <button
              onClick={() => {
                copyText(
                  formatAccountCredentialLine(ctxMenu.account),
                  "完整账号凭据串",
                );
                setCtxMenu(null);
              }}
              className="md-text-accent flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 font-semibold hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <Copy className="h-3.5 w-3.5" /> 复制完整凭据串 (----)
            </button>
            <div className="my-1 border-t border-slate-100 dark:border-white/8" />
            <button
              onClick={() => {
                props.onComposeForAccounts([ctxMenu.account.accountId!]);
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <Send className="h-3.5 w-3.5 text-emerald-500" /> 使用此邮箱写信
            </button>
            <button
              onClick={() => {
                props.onFetchAccounts([ctxMenu.account.accountId!]);
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <Play className="h-3.5 w-3.5 text-blue-500" /> 立即取件此账号
            </button>
            <button
              disabled={ctxMenu.account.protocol !== "imap"}
              onClick={() => {
                props.onToggleRealtimeIdle(
                  ctxMenu.account.accountId!,
                  !ctxMenu.account.realtimeIdle,
                );
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-35 transition cursor-pointer"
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
            <button
              onClick={() => {
                props.onOpenStandaloneViewer(ctxMenu.account);
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <Mail className="h-3.5 w-3.5 text-indigo-500" /> 打开独立邮件阅读器
            </button>

            <div className="my-1 border-t border-slate-100 dark:border-white/8" />

            <button
              disabled={!ctxMenu.account.hasOauth || props.refreshingTokens}
              onClick={() => {
                props.onRefreshOauthTokens?.([ctxMenu.account.accountId!], false);
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-35 transition cursor-pointer"
            >
              <RefreshCw className="h-3.5 w-3.5 text-emerald-500" />
              立即刷新获取最新 Refresh Token
            </button>
            <button
              disabled={!ctxMenu.account.hasOauth || props.refreshingTokens}
              onClick={() => {
                props.onCopyFreshAccessToken?.(ctxMenu.account.accountId!);
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-35 transition cursor-pointer"
            >
              <Copy className="h-3.5 w-3.5 text-sky-500" />
              刷新并复制最新 Access Token (1h)
            </button>
            <button
              disabled={!ctxMenu.account.hasTotp}
              onClick={() => {
                props.onCopyTotp(ctxMenu.account.accountId!);
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-35 transition cursor-pointer"
            >
              <KeyRound className="h-3.5 w-3.5 text-amber-500" /> 复制当前 2FA 动态码
            </button>
            <button
              onClick={() => {
                props.onEditAccount(ctxMenu.account);
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <Pencil className="h-3.5 w-3.5 text-slate-400" /> 编辑邮箱配置
            </button>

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
                  })),
                ]}
              />
            </div>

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
                    badge: ctxMenu.account.tags.some((x) => x.tagId === t.tagId)
                      ? "已设"
                      : undefined,
                  }))}
                />
              </div>
            )}

            <div className="my-1 border-t border-slate-100 dark:border-white/8" />

            <button
              onClick={() => {
                props.onDiscoverServer(ctxMenu.account.accountId!);
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <Radar className="h-3.5 w-3.5 text-cyan-500" /> 自定义域名 IMAP 探测
            </button>
            <button
              onClick={() => {
                props.onSmtpProbe(ctxMenu.account.accountId!);
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <Send className="h-3.5 w-3.5 text-slate-400" /> SMTP 发信权限自检
            </button>
            <button
              onClick={() => {
                props.onSecurityAudit(ctxMenu.account);
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-xl px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
            >
              <ShieldAlert className="h-3.5 w-3.5 text-rose-500" /> Outlook 规则安全检查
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
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
};
