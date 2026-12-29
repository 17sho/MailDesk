import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { AnimatePresence, motion } from "framer-motion";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { save } from "@tauri-apps/plugin-dialog";
import {
  AlertTriangle,
  ArrowLeft,
  Check,
  ChevronDown,
  Clock,
  Cloud,
  Copy,
  Download,
  Edit3,
  ExternalLink,
  Inbox,
  KeyRound,
  Link2,
  Loader2,
  Mail,
  Pause,
  Play,
  Plus,
  RefreshCw,
  Search,
  ShieldCheck,
  Sparkles,
  Trash2,
  X,
  Zap,
} from "lucide-react";
import { api } from "../api";
import { tr, useLocale } from "../i18n/core";
import { getThemeById } from "../themes";
import {
  ICloudHmeAccountView,
  ICloudHmeAliasMailItem,
  ICloudHmeAliasView,
  ICloudHmeWorkspaceSnapshot,
  MailMessageDetail,
  ThemeId,
} from "../types";
import { IsolatedEmailFrame } from "./IsolatedEmailFrame";
import {
  ActionLinkChip,
  ModalShell,
  SPRING_FAST,
  TRANSITION_POPOVER,
  TRANSITION_POPOVER_EXIT,
  UiSelect,
  UiSwitch,
  useDialog,
  useIsModalWarmup,
} from "./UiPrimitives";

const ALIAS_DRAWER_MAIL_LIMIT = 200;

let cachedHmeSnapshot: ICloudHmeWorkspaceSnapshot | null = null;
let hmeModuleListenersBound = false;

function ensureHmeModuleCacheListeners(): void {
  if (hmeModuleListenersBound || typeof window === "undefined") return;
  hmeModuleListenersBound = true;
  window.addEventListener("maildesk-app-locked", () => {
    cachedHmeSnapshot = null;
  });
  listen("icloud-hme-updated", () => {
    cachedHmeSnapshot = null;
  }).catch(() => {});
  listen("plugins-updated", () => {
    cachedHmeSnapshot = null;
  }).catch(() => {});
}

ensureHmeModuleCacheListeners();

/** 空闲后台预热 iCloud HME 快照内存缓存，让首次打开弹窗零等待直出 */
export async function prewarmICloudHmeSnapshot(): Promise<void> {
  try {
    cachedHmeSnapshot = await api.getICloudHmeWorkspace();
  } catch {
    // ignore background prewarm failure
  }
}

export interface ICloudHmeModalProps {
  defaultHost?: string;
  defaultBatchCount?: number;
  themeId?: ThemeId;
  emailDarkAdapt?: boolean;
  fontSize?: number;
  onExternalLink?: (url: string) => void;
  onClose: () => void;
  onToast: (msg: string) => void;
  onJumpToAliasInWorkspace?: (
    maildeskAccountId: number | null,
    aliasEmail: string,
    targetMessageId?: number,
  ) => void;
}

type HmeSubTab = "aliases" | "accounts" | "scheduler";

type HmeAccountWithForwardList = ICloudHmeAccountView & {
  forwardToEmails?: string[];
};

function getAccountForwardCandidates(acc: ICloudHmeAccountView): string[] {
  const raw = (acc as HmeAccountWithForwardList).forwardToEmails;
  const seen = new Set<string>();
  const out: string[] = [];
  const pushEmail = (val?: string | null) => {
    const trimmed = (val || "").trim();
    if (!trimmed) return;
    const low = trimmed.toLowerCase();
    if (seen.has(low)) return;
    seen.add(low);
    out.push(trimmed);
  };
  if (Array.isArray(raw)) {
    for (const em of raw) pushEmail(em);
  }
  pushEmail(acc.forwardToEmail);
  return out;
}

function extractErrMsg(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

function clampInt(raw: string, min: number, max: number, fallback: number): number {
  const parsed = Number.parseInt(raw.trim(), 10);
  if (!Number.isFinite(parsed)) return fallback;
  return Math.max(min, Math.min(max, parsed));
}

function escapeCsvField(val: string): string {
  const clean = (val || "").replace(/[\r\n]+/g, " ");
  const safe = /^[=+\-@]/.test(clean) ? `'${clean}` : clean;
  return `"${safe.replace(/"/g, '""')}"`;
}

export const ICloudHmeModal: React.FC<ICloudHmeModalProps> = ({
  defaultHost = "icloud.com",
  defaultBatchCount = 3,
  themeId = "snow",
  emailDarkAdapt = false,
  fontSize = 13,
  onExternalLink,
  onClose,
  onToast,
  onJumpToAliasInWorkspace,
}) => {
  useLocale();
  const dialog = useDialog();
  const isWarmup = useIsModalWarmup();

  const effectiveDarkAdapt = getThemeById(themeId).isDark && emailDarkAdapt;

  const handleOpenExternal = useCallback(
    (url: string) => {
      if (onExternalLink) {
        onExternalLink(url);
      } else {
        api.openExternalUrl(url).catch(() => {});
      }
    },
    [onExternalLink],
  );

  const [subTab, setSubTab] = useState<HmeSubTab>(() =>
    cachedHmeSnapshot && cachedHmeSnapshot.accounts.length === 0
      ? "accounts"
      : "aliases",
  );
  const subTabRef = useRef<HmeSubTab>(subTab);
  const userSwitchedTabRef = useRef<boolean>(false);
  const prevAccountsCountRef = useRef<number>(
    cachedHmeSnapshot ? cachedHmeSnapshot.accounts.length : 0,
  );
  useEffect(() => {
    subTabRef.current = subTab;
  }, [subTab]);

  const switchSubTabManual = useCallback((nextTab: HmeSubTab) => {
    userSwitchedTabRef.current = true;
    setSubTab(nextTab);
  }, []);

  const [snapshot, setSnapshot] = useState<ICloudHmeWorkspaceSnapshot | null>(
    () => cachedHmeSnapshot,
  );
  const [loading, setLoading] = useState<boolean>(
    () => cachedHmeSnapshot === null,
  );
  // 首帧渐进分批渲染上限：弹簧入场前 180ms 仅挂载视口内前 24 条别名卡片，消除 200+ 别名一次性灌入 DOM 导致的首帧卡顿
  const [aliasRenderLimit, setAliasRenderLimit] = useState<number>(24);
  const hmeModalRootRef = useRef<HTMLDivElement | null>(null);
  const aliasListScrollRef = useRef<HTMLDivElement | null>(null);
  const loadMoreSentinelRef = useRef<HTMLDivElement | null>(null);
  const drawerRef = useRef<HTMLDivElement | null>(null);

  // 添加 / 登录状态
  const [loginHost, setLoginHost] = useState<string>(
    defaultHost === "icloud.com.cn" ? "icloud.com.cn" : "icloud.com",
  );
  const [loginName, setLoginName] = useState("");
  const [loginBusyId, setLoginBusyId] = useState<string | null>(null);
  const [showManualCookie, setShowManualCookie] = useState(false);
  const [manualCookieText, setManualCookieText] = useState("");
  const [manualSubmitting, setManualSubmitting] = useState(false);

  // 账号管理交互状态
  const [validatingAccId, setValidatingAccId] = useState<string | null>(null);
  const [removingAccId, setRemovingAccId] = useState<string | null>(null);
  const removingAccIdRef = useRef<string | null>(null);
  const [renamingAccId, setRenamingAccId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  const [bindingAccId, setBindingAccId] = useState<string | null>(null);
  const [bindEmailDraft, setBindEmailDraft] = useState("");
  const [bindAppPwdDraft, setBindAppPwdDraft] = useState("");
  const [bindBusy, setBindBusy] = useState(false);
  const [updatingForwardAccId, setUpdatingForwardAccId] = useState<
    string | null
  >(null);
  const [openForwardMenuAccId, setOpenForwardMenuAccId] = useState<
    string | null
  >(null);
  const forwardTriggerRefs = useRef<Map<string, HTMLButtonElement>>(new Map());
  const forwardMenuRef = useRef<HTMLDivElement | null>(null);
  const [forwardMenuPos, setForwardMenuPos] = useState<{
    top?: number;
    bottom?: number;
    left: number;
    minWidth: number;
    maxHeight: number;
    placement: "bottom" | "top";
  } | null>(null);

  const computeForwardMenuPosition = useCallback((accId: string | null) => {
    if (!accId) return null;
    const triggerEl = forwardTriggerRefs.current.get(accId);
    if (!triggerEl) return null;
    const rect = triggerEl.getBoundingClientRect();
    const minW = Math.max(rect.width, 216);
    const measuredW = forwardMenuRef.current?.offsetWidth || minW;
    const measuredH = forwardMenuRef.current?.offsetHeight || 176;
    const spaceBelow = window.innerHeight - rect.bottom - 12;
    const spaceAbove = rect.top - 12;
    const flipUp =
      spaceBelow < Math.min(196, measuredH + 10) && spaceAbove > spaceBelow;
    const maxHeight = Math.max(
      110,
      Math.min(264, (flipUp ? spaceAbove : spaceBelow) - 6),
    );
    const left = Math.max(
      10,
      Math.min(rect.left, Math.max(10, window.innerWidth - measuredW - 10)),
    );
    if (flipUp) {
      return {
        bottom: window.innerHeight - rect.top + 6,
        left,
        minWidth: minW,
        maxHeight,
        placement: "top" as const,
      };
    }
    return {
      top: rect.bottom + 6,
      left,
      minWidth: minW,
      maxHeight,
      placement: "bottom" as const,
    };
  }, []);

  const updateForwardMenuPosition = useCallback(() => {
    const next = computeForwardMenuPosition(openForwardMenuAccId);
    if (next) {
      setForwardMenuPos((prev) =>
        prev &&
        prev.top === next.top &&
        prev.bottom === next.bottom &&
        prev.left === next.left &&
        prev.minWidth === next.minWidth &&
        prev.maxHeight === next.maxHeight &&
        prev.placement === next.placement
          ? prev
          : next,
      );
    }
  }, [computeForwardMenuPosition, openForwardMenuAccId]);

  useEffect(() => {
    if (subTab !== "accounts" && openForwardMenuAccId !== null) {
      setOpenForwardMenuAccId(null);
    }
  }, [openForwardMenuAccId, subTab]);

  useLayoutEffect(() => {
    if (!openForwardMenuAccId) {
      setForwardMenuPos(null);
      return;
    }
    updateForwardMenuPosition();
    const menuEl = forwardMenuRef.current;
    if (!menuEl || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => {
      updateForwardMenuPosition();
    });
    ro.observe(menuEl);
    return () => ro.disconnect();
  }, [openForwardMenuAccId, updateForwardMenuPosition]);

  useEffect(() => {
    if (!openForwardMenuAccId) return;
    const closeMenu = () => setOpenForwardMenuAccId(null);
    const onMouseDownCapture = (ev: MouseEvent) => {
      const target = ev.target as Node | null;
      if (!target) return;
      const activeTrigger =
        forwardTriggerRefs.current.get(openForwardMenuAccId);
      if (activeTrigger?.contains(target)) return;
      if (forwardMenuRef.current?.contains(target)) return;
      setOpenForwardMenuAccId(null);
    };
    const onScrollCapture = (ev: Event) => {
      if (
        forwardMenuRef.current &&
        ev.target instanceof Node &&
        forwardMenuRef.current.contains(ev.target)
      ) {
        return;
      }
      setOpenForwardMenuAccId(null);
    };
    const onKeyCapture = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        e.stopImmediatePropagation();
        setOpenForwardMenuAccId(null);
      }
    };
    window.addEventListener("mousedown", onMouseDownCapture, true);
    window.addEventListener("scroll", onScrollCapture, true);
    window.addEventListener("resize", closeMenu);
    window.addEventListener("keydown", onKeyCapture, true);
    window.addEventListener("maildesk-app-locked", closeMenu);
    window.addEventListener("maildesk-iframe-pointerdown", closeMenu);
    return () => {
      window.removeEventListener("mousedown", onMouseDownCapture, true);
      window.removeEventListener("scroll", onScrollCapture, true);
      window.removeEventListener("resize", closeMenu);
      window.removeEventListener("keydown", onKeyCapture, true);
      window.removeEventListener("maildesk-app-locked", closeMenu);
      window.removeEventListener("maildesk-iframe-pointerdown", closeMenu);
    };
  }, [openForwardMenuAccId]);

  // 别名创建与列表筛选状态（数字输入采用字符串草稿，支持退格清空与输入 1-4 中间数字）
  const initialCreateCount = Math.max(
    1,
    Math.min(20, Number(defaultBatchCount) || 3),
  );
  const [createTargetAcc, setCreateTargetAcc] = useState<string>("__all__");
  const [createCountDraft, setCreateCountDraft] = useState<string>(
    String(initialCreateCount),
  );
  const [createLabel, setCreateLabel] = useState("");
  const [creatingBatch, setCreatingBatch] = useState(false);
  const [lastCreatedEmails, setLastCreatedEmails] = useState<string[]>([]);

  const [searchQuery, setSearchQuery] = useState("");
  const [filterAccId, setFilterAccId] = useState<string>("__all__");
  const [filterStatus, setFilterStatus] = useState<string>("all");
  const [syncingAll, setSyncingAll] = useState(false);
  const [busyAliasKey, setBusyAliasKey] = useState<string | null>(null);
  const busyAliasKeyRef = useRef<string | null>(null);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const copyTimerRef = useRef<number | null>(null);

  // 单个别名收件抽屉 + 完整 HTML 邮件阅读器 + 递增请求序号防串台
  const [inspectingAlias, setInspectingAlias] =
    useState<ICloudHmeAliasView | null>(null);
  const [aliasMessages, setAliasMessages] = useState<ICloudHmeAliasMailItem[]>(
    [],
  );
  const [loadingAliasMail, setLoadingAliasMail] = useState(false);
  const [refreshingCloudMail, setRefreshingCloudMail] = useState(false);
  const [viewingDetail, setViewingDetail] = useState<MailMessageDetail | null>(
    null,
  );
  const [loadingDetail, setLoadingDetail] = useState(false);
  const reqSeqRef = useRef<number>(0);
  const detailReqSeqRef = useRef<number>(0);

  // 定时自动产号配置草稿
  const [schedEnabled, setSchedEnabled] = useState(false);
  const [schedIntervalDraft, setSchedIntervalDraft] = useState<string>("65");
  const [schedCountDraft, setSchedCountDraft] = useState<string>("4");
  const [schedPrefix, setSchedPrefix] = useState("");
  const [savingSched, setSavingSched] = useState(false);
  const [runningRoundNow, setRunningRoundNow] = useState(false);
  const schedInitializedRef = useRef(false);
  const schedEditingRef = useRef(false);
  const schedDirtyRef = useRef(false);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  const applySnapshot = useCallback(
    (
      next: ICloudHmeWorkspaceSnapshot,
      opts?: { forceSyncScheduler?: boolean },
    ) => {
      const prevCount = prevAccountsCountRef.current;
      prevAccountsCountRef.current = next.accounts.length;
      cachedHmeSnapshot = next;
      setSnapshot(next);
      if (!userSwitchedTabRef.current) {
        if (prevCount === 0 && next.accounts.length > 0) {
          setSubTab("aliases");
        } else if (next.accounts.length === 0) {
          setSubTab((prev) => (prev === "aliases" ? "accounts" : prev));
        }
      }
      const shouldSyncSched =
        Boolean(opts?.forceSyncScheduler) ||
        !schedInitializedRef.current ||
        (subTabRef.current !== "scheduler" &&
          !schedEditingRef.current &&
          !schedDirtyRef.current);

      if (shouldSyncSched) {
        schedInitializedRef.current = true;
        schedDirtyRef.current = false;
        setSchedEnabled(next.scheduler.config.enabled);
        setSchedIntervalDraft(
          String(next.scheduler.config.intervalMinutes || 65),
        );
        setSchedCountDraft(String(next.scheduler.config.countPerAccount || 4));
        setSchedPrefix(next.scheduler.config.labelPrefix || "");
      }
    },
    [],
  );

  const reloadWorkspace = useCallback(
    async (forceSyncScheduler = false) => {
      try {
        const snap = await api.getICloudHmeWorkspace();
        applySnapshot(snap, { forceSyncScheduler });
      } catch (err) {
        onToast(`读取 iCloud HME 状态失败：${extractErrMsg(err)}`);
      } finally {
        setLoading(false);
      }
    },
    [applySnapshot, onToast],
  );

  useEffect(() => {
    if (isWarmup) return;
    const expandTimer = window.setTimeout(() => {
      setAliasRenderLimit((cur) => (cur < 120 ? 120 : cur));
    }, 190);
    return () => window.clearTimeout(expandTimer);
  }, [isWarmup]);

  useEffect(() => {
    if (isWarmup) return;
    setAliasRenderLimit(120);
  }, [isWarmup, searchQuery, filterAccId, filterStatus]);

  useEffect(() => {
    if (isWarmup) return;
    if (subTab === "aliases") {
      setAliasRenderLimit(120);
    }
  }, [isWarmup, subTab]);

  useEffect(() => {
    if (isWarmup) return;
    let disposed = false;
    let unlistenHme: (() => void) | null = null;
    let unlistenPlugins: (() => void) | null = null;

    reloadWorkspace(true);

    const refreshSilently = () => {
      if (disposed) return;
      api
        .getICloudHmeWorkspace()
        .then((snap) => {
          if (!disposed) {
            applySnapshot(snap);
          }
        })
        .catch(() => {});
    };

    listen("icloud-hme-updated", refreshSilently)
      .then((fn) => {
        if (disposed) fn();
        else unlistenHme = fn;
      })
      .catch(() => {});

    listen("plugins-updated", refreshSilently)
      .then((fn) => {
        if (disposed) fn();
        else unlistenPlugins = fn;
      })
      .catch(() => {});

    const onLocked = () => {
      cachedHmeSnapshot = null;
    };
    window.addEventListener("maildesk-app-locked", onLocked);

    return () => {
      disposed = true;
      if (unlistenHme) unlistenHme();
      if (unlistenPlugins) unlistenPlugins();
      window.removeEventListener("maildesk-app-locked", onLocked);
    };
  }, [applySnapshot, isWarmup, reloadWorkspace]);

  const copyText = useCallback(
    async (text: string, key: string, toastText?: string) => {
      try {
        await api.writeClipboardText(text, false);
        setCopiedKey(key);
        onToast(toastText || `已复制：${text}`);
        if (copyTimerRef.current !== null) {
          window.clearTimeout(copyTimerRef.current);
        }
        copyTimerRef.current = window.setTimeout(() => {
          copyTimerRef.current = null;
          setCopiedKey((cur) => (cur === key ? null : cur));
        }, 1400);
      } catch {
        // ignore
      }
    },
    [onToast],
  );

  const isLoginInProgress =
    loginBusyId !== null || Boolean(snapshot?.loginInProgress);

  // 弹窗登录 / 一键续期
  const handleWebviewLogin = async (targetAcc?: ICloudHmeAccountView) => {
    if (isLoginInProgress) return;
    const busyTag = targetAcc ? targetAcc.id : "__new__";
    setLoginBusyId(busyTag);
    try {
      const outcome = await api.loginICloudHmeWebview(
        targetAcc ? targetAcc.name : loginName.trim(),
        targetAcc ? targetAcc.host : loginHost,
        targetAcc ? targetAcc.id : null,
      );
      applySnapshot(outcome.snapshot);
      setLoginName("");
      onToast(
        outcome.action === "renew"
          ? `已成功续期 iCloud+ 账号 ${outcome.account.realEmail}（同步 ${outcome.syncedAliases} 个别名）`
          : `已成功添加 iCloud+ 账号 ${outcome.account.realEmail}（同步 ${outcome.syncedAliases} 个别名）`,
      );
      if (!targetAcc) {
        setSubTab("aliases");
      }
    } catch (err) {
      const msg = extractErrMsg(err);
      if (
        !msg.includes("已关闭 iCloud 登录窗口") &&
        !msg.includes("已被新的登录请求替换")
      ) {
        onToast(`iCloud 登录未完成：${msg}`);
      }
    } finally {
      setLoginBusyId(null);
    }
  };

  // 手动粘贴 Cookie 导入 / 续期
  const handleManualCookieSubmit = async () => {
    if (!manualCookieText.trim()) {
      onToast("请先粘贴 iCloud Cookie（支持 Header String 或 JSON）");
      return;
    }
    setManualSubmitting(true);
    try {
      const outcome = await api.upsertICloudHmeCookie(
        loginName.trim(),
        manualCookieText.trim(),
        loginHost,
        null,
      );
      applySnapshot(outcome.snapshot);
      setManualCookieText("");
      setLoginName("");
      setShowManualCookie(false);
      onToast(
        outcome.action === "renew"
          ? `同邮箱自动去重续期成功：${outcome.account.realEmail}`
          : `成功导入新 iCloud+ 账号：${outcome.account.realEmail}（共 ${outcome.syncedAliases} 个别名）`,
      );
      setSubTab("aliases");
    } catch (err) {
      onToast(`Cookie 校验失败：${extractErrMsg(err)}`);
    } finally {
      setManualSubmitting(false);
    }
  };

  const handleValidateAccount = async (acc: ICloudHmeAccountView) => {
    if (validatingAccId) return;
    setValidatingAccId(acc.id);
    try {
      const next = await api.validateICloudHmeAccount(acc.id);
      applySnapshot(next);
      onToast(
        `会话有效：${acc.realEmail}（共 ${next.accounts.find((a) => a.id === acc.id)?.aliasTotal ?? acc.aliasTotal} 个别名）`,
      );
    } catch (err) {
      await reloadWorkspace();
      onToast(`${acc.name}：${extractErrMsg(err)}`);
    } finally {
      setValidatingAccId(null);
    }
  };

  const handleSaveRename = async (accId: string) => {
    if (!renameDraft.trim()) return;
    try {
      const next = await api.renameICloudHmeAccount(accId, renameDraft.trim());
      applySnapshot(next);
      setRenamingAccId(null);
      onToast("已更新账号显示名称");
    } catch (err) {
      onToast(`改名失败：${extractErrMsg(err)}`);
    }
  };

  const handleRemoveAccount = async (acc: ICloudHmeAccountView) => {
    if (removingAccIdRef.current) return;
    const confirmed = await dialog.confirm({
      title: "移除 iCloud+ 账号",
      message: `确认从工作台移除账号「${acc.name}」(${acc.realEmail}) 吗？此操作仅清理本地会话缓存，不会删除云端已有隐藏别名。`,
      confirmLabel: "确认移除",
      danger: true,
    });
    if (!confirmed || removingAccIdRef.current) return;

    removingAccIdRef.current = acc.id;
    setRemovingAccId(acc.id);
    try {
      const next = await api.removeICloudHmeAccount(acc.id);
      applySnapshot(next);
      setCreateTargetAcc((prev) => (prev === acc.id ? "__all__" : prev));
      setFilterAccId((prev) => (prev === acc.id ? "__all__" : prev));
      if (inspectingAlias?.accountId === acc.id) {
        reqSeqRef.current += 1;
        detailReqSeqRef.current += 1;
        setInspectingAlias(null);
        setViewingDetail(null);
      }
      onToast(`已从插件面板移除账号 ${acc.name}（不影响云端已有别名）`);
    } catch (err) {
      onToast(`移除失败：${extractErrMsg(err)}`);
    } finally {
      removingAccIdRef.current = null;
      setRemovingAccId(null);
    }
  };

  const handleBindImap = async (acc: ICloudHmeAccountView) => {
    if (!bindEmailDraft.trim() || !bindAppPwdDraft.trim()) {
      onToast("请填写主 @icloud.com 邮箱地址与 16 位 App 专用密码");
      return;
    }
    setBindBusy(true);
    try {
      const next = await api.bindICloudHmeImapToMaildesk(
        acc.id,
        bindEmailDraft.trim(),
        bindAppPwdDraft.trim(),
      );
      applySnapshot(next);
      setBindingAccId(null);
      setBindAppPwdDraft("");
      onToast(
        `已成功绑定 ${bindEmailDraft.trim()} 到 MailDesk 收件箱并开启 IMAP IDLE 实时推信`,
      );
    } catch (err) {
      onToast(extractErrMsg(err));
    } finally {
      setBindBusy(false);
    }
  };

  const handleSwitchForwardToEmail = async (
    acc: ICloudHmeAccountView,
    targetEmail: string,
  ) => {
    const cleanTarget = targetEmail.trim();
    setOpenForwardMenuAccId(null);
    if (!cleanTarget) return;
    if (
      acc.forwardToEmail &&
      acc.forwardToEmail.trim().toLowerCase() === cleanTarget.toLowerCase()
    ) {
      return;
    }
    if (updatingForwardAccId) return;
    setUpdatingForwardAccId(acc.id);
    try {
      const next = await invoke<ICloudHmeWorkspaceSnapshot>(
        "update_icloud_hme_forward_to_cmd",
        {
          accountId: acc.id,
          forwardToEmail: cleanTarget,
        },
      );
      applySnapshot(next);
      onToast(`已将转发目标邮箱切换为 ${cleanTarget}`);
    } catch (err) {
      onToast(`切换转发目标邮箱失败：${extractErrMsg(err)}`);
    } finally {
      setUpdatingForwardAccId(null);
    }
  };

  const handleCreateBatch = async () => {
    if (creatingBatch) return;
    const accountsList = snapshot?.accounts || [];
    const activeAccounts = accountsList.filter((a) => a.status === "active");
    if (activeAccounts.length === 0) {
      onToast("当前没有会话正常的 iCloud+ 账号，请先添加或一键续期");
      setSubTab("accounts");
      return;
    }
    const clampedCount = clampInt(createCountDraft, 1, 20, initialCreateCount);
    setCreateCountDraft(String(clampedCount));

    const targetIds = createTargetAcc === "__all__" ? [] : [createTargetAcc];
    setCreatingBatch(true);
    setLastCreatedEmails([]);
    try {
      const res = await api.createICloudHmeAliasesBatch(
        targetIds,
        clampedCount,
        createLabel.trim(),
        2200,
      );
      applySnapshot(res.snapshot);
      const created = res.items
        .map((it) => it.email)
        .filter((e): e is string => Boolean(e));
      setLastCreatedEmails(created);
      if (created.length > 0) {
        onToast(
          res.hitLimit
            ? `成功创建 ${created.length} 个 @icloud.com 隐藏邮件别名（已达本小时 Apple 配额上限）`
            : `成功创建 ${created.length} 个 @icloud.com 隐藏邮件别名`,
        );
      } else {
        const firstErr = res.items.find((i) => !i.ok)?.error || "创建未成功";
        onToast(`创建未成功：${firstErr}`);
      }
    } catch (err) {
      onToast(`创建别名失败：${extractErrMsg(err)}`);
    } finally {
      setCreatingBatch(false);
    }
  };

  const handleSyncAllCloud = async () => {
    if (syncingAll) return;
    setSyncingAll(true);
    try {
      const next = await api.syncAllICloudHmeAliases();
      applySnapshot(next);
      onToast(`云端完整别名同步完成（共 ${next.aliases.length} 个隐私别名）`);
    } catch (err) {
      await reloadWorkspace();
      onToast(`云端同步异常：${extractErrMsg(err)}`);
    } finally {
      setSyncingAll(false);
    }
  };

  const handleToggleAliasActive = async (alias: ICloudHmeAliasView) => {
    if (busyAliasKeyRef.current) return;
    const key = `${alias.accountId}:${alias.email}`;
    busyAliasKeyRef.current = key;
    setBusyAliasKey(key);
    try {
      const next = await api.toggleICloudHmeAliasActive(
        alias.accountId,
        alias.anonymousId,
        alias.email,
        !alias.active,
      );
      applySnapshot(next);
      onToast(
        !alias.active
          ? `已恢复别名转发：${alias.email}`
          : `已暂停别名转发：${alias.email}`,
      );
    } catch (err) {
      onToast(`操作失败：${extractErrMsg(err)}`);
    } finally {
      busyAliasKeyRef.current = null;
      setBusyAliasKey(null);
    }
  };

  const handleDeleteAlias = async (alias: ICloudHmeAliasView) => {
    if (busyAliasKeyRef.current) return;
    const confirmed = await dialog.confirm({
      title: "永久删除云端隐藏别名",
      message: `确认从 Apple iCloud 云端永久删除隐藏邮件别名「${alias.email}」吗？删除后该邮箱将彻底停止收信且不可恢复。`,
      confirmLabel: "永久删除",
      danger: true,
    });
    if (!confirmed || busyAliasKeyRef.current) return;

    const key = `del:${alias.accountId}:${alias.email}`;
    busyAliasKeyRef.current = key;
    setBusyAliasKey(key);
    try {
      const next = await api.deleteICloudHmeAlias(
        alias.accountId,
        alias.anonymousId,
        alias.email,
      );
      applySnapshot(next);
      if (inspectingAlias?.email === alias.email) {
        reqSeqRef.current += 1;
        detailReqSeqRef.current += 1;
        setInspectingAlias(null);
        setViewingDetail(null);
      }
      onToast(`已彻底删除隐藏邮件别名：${alias.email}`);
    } catch (err) {
      onToast(`删除失败：${extractErrMsg(err)}`);
    } finally {
      busyAliasKeyRef.current = null;
      setBusyAliasKey(null);
    }
  };

  const handleRefreshCloudMails = async (
    targetAccId: string | null = null,
    silentIfZero: boolean = false,
  ) => {
    if (refreshingCloudMail) return;
    const seqAtStart = reqSeqRef.current;
    const currentInspectingEmail = inspectingAlias?.email ?? null;
    setRefreshingCloudMail(true);
    try {
      const [inserted, next] = await api.refreshICloudHmeMails(targetAccId);
      applySnapshot(next);
      if (currentInspectingEmail && reqSeqRef.current === seqAtStart) {
        const freshList = await api.listICloudHmeAliasMessages(
          currentInspectingEmail,
          ALIAS_DRAWER_MAIL_LIMIT,
        );
        if (reqSeqRef.current === seqAtStart) {
          setAliasMessages(freshList);
        }
      }
      if (!silentIfZero || inserted > 0) {
        onToast(
          inserted > 0
            ? `已从 iCloud 免密拉取最新邮件：新增 ${inserted} 封`
            : "已同步 iCloud 云端收件箱（当前无新邮件）",
        );
      }
    } catch (err) {
      onToast(`拉取 iCloud 邮件失败：${extractErrMsg(err)}`);
    } finally {
      setRefreshingCloudMail(false);
    }
  };

  const handleOpenMessageDetail = async (item: ICloudHmeAliasMailItem) => {
    const aliasSeq = reqSeqRef.current;
    const dSeq = ++detailReqSeqRef.current;
    const targetAliasEmail = (inspectingAlias?.email || "").toLowerCase();
    setLoadingDetail(true);
    try {
      const detail = await api.getMessageDetail(item.messageId, true);
      if (reqSeqRef.current !== aliasSeq || detailReqSeqRef.current !== dSeq) {
        return;
      }
      setViewingDetail(detail);
      if (!item.isRead) {
        api.setMessageRead(item.messageId, true).catch(() => {});
        setAliasMessages((prev) =>
          prev.map((m) =>
            m.messageId === item.messageId ? { ...m, isRead: true } : m,
          ),
        );
        if (targetAliasEmail) {
          setSnapshot((prev) => {
            if (!prev) return prev;
            const nextSnap: ICloudHmeWorkspaceSnapshot = {
              ...prev,
              aliases: prev.aliases.map((a) =>
                a.email.toLowerCase() === targetAliasEmail
                  ? {
                      ...a,
                      unreadCount: Math.max(0, (a.unreadCount || 0) - 1),
                    }
                  : a,
              ),
            };
            cachedHmeSnapshot = nextSnap;
            return nextSnap;
          });
          setInspectingAlias((prev) =>
            prev && prev.email.toLowerCase() === targetAliasEmail
              ? {
                  ...prev,
                  unreadCount: Math.max(0, (prev.unreadCount || 0) - 1),
                }
              : prev,
          );
        }
      }
    } catch (err) {
      if (reqSeqRef.current === aliasSeq && detailReqSeqRef.current === dSeq) {
        onToast(`打开邮件正文失败：${extractErrMsg(err)}`);
      }
    } finally {
      if (reqSeqRef.current === aliasSeq && detailReqSeqRef.current === dSeq) {
        setLoadingDetail(false);
      }
    }
  };

  // 捕获阶段 Escape 逐级返回：查看单封邮件详情 -> 退回该别名邮件列表 -> 收起别名抽屉 -> 第三次关闭弹窗
  useEffect(() => {
    if (isWarmup) return;
    if (subTab !== "aliases" || (viewingDetail === null && !loadingDetail && inspectingAlias === null)) {
      return;
    }
    const onCaptureEsc = (e: KeyboardEvent) => {
      if (e.isComposing || e.keyCode === 229 || e.key !== "Escape") return;
      if (document.documentElement.getAttribute("data-app-locked") === "1") {
        return;
      }
      // 若上方存在更高层模态确认框（如删除确认框），放行给最顶层确认框优先处理
      const myBackdrop = hmeModalRootRef.current?.closest(".md-modal-backdrop");
      const allBackdrops = document.querySelectorAll(".md-modal-backdrop");
      if (
        myBackdrop &&
        allBackdrops.length > 0 &&
        allBackdrops[allBackdrops.length - 1] !== myBackdrop
      ) {
        return;
      }
      if (viewingDetail !== null || loadingDetail) {
        e.preventDefault();
        e.stopPropagation();
        e.stopImmediatePropagation();
        detailReqSeqRef.current += 1;
        setLoadingDetail(false);
        setViewingDetail(null);
        return;
      }
      if (inspectingAlias !== null) {
        e.preventDefault();
        e.stopPropagation();
        e.stopImmediatePropagation();
        reqSeqRef.current += 1;
        detailReqSeqRef.current += 1;
        setLoadingAliasMail(false);
        setLoadingDetail(false);
        setInspectingAlias(null);
        setViewingDetail(null);
      }
    };
    window.addEventListener("keydown", onCaptureEsc, true);
    return () => window.removeEventListener("keydown", onCaptureEsc, true);
  }, [inspectingAlias, isWarmup, loadingDetail, subTab, viewingDetail]);

  const handleInspectAliasMail = async (alias: ICloudHmeAliasView) => {
    const seq = ++reqSeqRef.current;
    detailReqSeqRef.current += 1;
    setInspectingAlias(alias);
    setViewingDetail(null);
    setLoadingDetail(false);
    setAliasMessages([]);
    setLoadingAliasMail(true);
    if (typeof window !== "undefined" && window.innerWidth < 1024) {
      window.requestAnimationFrame(() => {
        window.requestAnimationFrame(() => {
          drawerRef.current?.scrollIntoView({
            behavior: "smooth",
            block: "nearest",
          });
        });
      });
    }
    try {
      let list = await api.listICloudHmeAliasMessages(
        alias.email,
        ALIAS_DRAWER_MAIL_LIMIT,
      );
      if (reqSeqRef.current !== seq) return;
      setAliasMessages(list);

      // 若本地尚无该别名邮件，自动触发一次 iCloud Webmail 免密云端拉信
      if (list.length === 0) {
        setRefreshingCloudMail(true);
        try {
          const [, next] = await api.refreshICloudHmeMails(alias.accountId);
          applySnapshot(next);
          if (reqSeqRef.current !== seq) return;
          list = await api.listICloudHmeAliasMessages(
            alias.email,
            ALIAS_DRAWER_MAIL_LIMIT,
          );
          if (reqSeqRef.current !== seq) return;
          setAliasMessages(list);
        } catch {
          // ignore silent background probe
        } finally {
          if (reqSeqRef.current === seq) {
            setRefreshingCloudMail(false);
          }
        }
      }
    } catch (err) {
      if (reqSeqRef.current === seq) {
        onToast(`读取别名邮件失败：${extractErrMsg(err)}`);
      }
    } finally {
      if (reqSeqRef.current === seq) {
        setLoadingAliasMail(false);
      }
    }
  };

  const accounts = snapshot?.accounts || [];
  const aliases = snapshot?.aliases || [];
  const activeAccountsCount = accounts.filter(
    (a) => a.status === "active",
  ).length;
  const activeAliasesCount = aliases.filter((a) => a.active).length;
  const totalAliasMails = aliases.reduce((sum, a) => sum + a.mailCount, 0);

  const filteredAliases = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return aliases.filter((a) => {
      if (filterAccId !== "__all__" && a.accountId !== filterAccId) {
        return false;
      }
      if (filterStatus === "active" && !a.active) return false;
      if (filterStatus === "inactive" && a.active) return false;
      if (filterStatus === "has_mail" && a.mailCount === 0) return false;
      if (!q) return true;
      return (
        a.email.toLowerCase().includes(q) ||
        a.label.toLowerCase().includes(q) ||
        a.accountName.toLowerCase().includes(q) ||
        a.accountEmail.toLowerCase().includes(q) ||
        a.latestCode.toLowerCase().includes(q) ||
        a.latestSubject.toLowerCase().includes(q)
      );
    });
  }, [aliases, filterAccId, filterStatus, searchQuery]);

  const visibleAliases = useMemo(
    () => filteredAliases.slice(0, aliasRenderLimit),
    [filteredAliases, aliasRenderLimit],
  );
  const remainingAliasesCount = Math.max(
    0,
    filteredAliases.length - visibleAliases.length,
  );

  useEffect(() => {
    if (isWarmup || subTab !== "aliases" || remainingAliasesCount <= 0) return;
    const sentinel = loadMoreSentinelRef.current;
    if (!sentinel || typeof IntersectionObserver === "undefined") return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          setAliasRenderLimit((cur) =>
            Math.min(filteredAliases.length, cur + 120),
          );
        }
      },
      {
        root: aliasListScrollRef.current,
        rootMargin: "180px",
      },
    );
    observer.observe(sentinel);
    return () => observer.disconnect();
  }, [
    filteredAliases.length,
    isWarmup,
    remainingAliasesCount,
    subTab,
    visibleAliases.length,
  ]);

  const handleExportAliases = async (fmt: "txt" | "csv" | "json") => {
    try {
      const extMap = {
        txt: { name: tr("纯文本邮箱列表"), extensions: ["txt"] },
        csv: { name: tr("Excel CSV 表格"), extensions: ["csv"] },
        json: { name: tr("JSON 结构化数据"), extensions: ["json"] },
      };
      const targetPath = await save({
        title: tr("导出 iCloud 隐藏邮件别名"),
        defaultPath: `icloud-hme-aliases.${fmt}`,
        filters: [extMap[fmt]],
      });
      if (!targetPath) return;

      const useClientFilteredRender =
        Boolean(searchQuery.trim()) ||
        filterStatus === "inactive" ||
        filterStatus === "has_mail";

      let count = 0;
      if (useClientFilteredRender) {
        if (filteredAliases.length === 0) {
          onToast("当前筛选条件下没有可导出的隐藏邮件别名");
          return;
        }
        let content = "";
        if (fmt === "json") {
          content = JSON.stringify(filteredAliases, null, 2);
        } else if (fmt === "csv") {
          const header = `\uFEFF${[
            tr("隐藏别名邮箱"),
            tr("状态"),
            tr("备注标签"),
            tr("所属iCloud账号"),
            tr("创建时间"),
            tr("收件总数"),
            tr("最新验证码"),
          ].join(",")}\r\n`;
          const rows = filteredAliases
            .map((a) =>
              [
                escapeCsvField(a.email),
                escapeCsvField(a.active ? tr("活跃") : tr("已停用")),
                escapeCsvField(a.label),
                escapeCsvField(a.accountEmail),
                escapeCsvField(a.createdAt),
                String(a.mailCount),
                escapeCsvField(a.latestCode),
              ].join(","),
            )
            .join("\r\n");
          content = `${header}${rows}\r\n`;
        } else {
          content = `${filteredAliases.map((a) => a.email).join("\r\n")}\r\n`;
        }
        await api.saveRenderedExportFile(targetPath, content);
        count = filteredAliases.length;
      } else {
        count = await api.exportICloudHmeAliasesFile(
          targetPath,
          fmt,
          filterStatus === "active",
          filterAccId === "__all__" ? null : filterAccId,
        );
      }
      onToast(`已导出 ${count} 个隐藏邮件别名至 ${targetPath}`);
    } catch (err) {
      onToast(`导出失败：${extractErrMsg(err)}`);
    }
  };

  const handleSaveScheduler = async (nextEnabled?: boolean) => {
    if (savingSched) return;
    const enabledVal =
      typeof nextEnabled === "boolean" ? nextEnabled : schedEnabled;
    const clampedInterval = clampInt(schedIntervalDraft, 5, 1440, 65);
    const clampedCount = clampInt(schedCountDraft, 1, 10, 4);
    setSchedIntervalDraft(String(clampedInterval));
    setSchedCountDraft(String(clampedCount));

    setSavingSched(true);
    try {
      const next = await api.configureICloudHmeScheduler({
        enabled: enabledVal,
        intervalMinutes: clampedInterval,
        countPerAccount: clampedCount,
        labelPrefix: schedPrefix.trim(),
      });
      applySnapshot(next, { forceSyncScheduler: true });
      onToast(
        enabledVal
          ? "后台定时自动产号调度器已启动"
          : "已保存并停止定时自动产号调度器",
      );
    } catch (err) {
      onToast(`配置调度器失败：${extractErrMsg(err)}`);
    } finally {
      setSavingSched(false);
    }
  };

  const handleRunSchedulerRoundNow = async () => {
    if (runningRoundNow) return;
    setRunningRoundNow(true);
    try {
      const res = await api.runICloudHmeSchedulerRoundNow();
      applySnapshot(res.snapshot);
      onToast(
        res.hitLimit
          ? `单轮自动产号执行完毕：成功创建 ${res.createdCount} 个别名（触发配额保护）`
          : `单轮自动产号执行完毕：成功创建 ${res.createdCount} 个别名`,
      );
    } catch (err) {
      onToast(`执行单轮产号失败：${extractErrMsg(err)}`);
    } finally {
      setRunningRoundNow(false);
    }
  };

  const accountSelectOptions = useMemo(
    () => [
      { value: "__all__", label: "全部正常账号 (自动跨号轮询)" },
      ...accounts
        .filter((a) => a.status === "active")
        .map((a) => ({
          value: a.id,
          label: `${a.name} (${a.aliasActive} ${tr("活跃")})`,
          noI18n: true,
        })),
    ],
    [accounts],
  );

  const filterAccountOptions = useMemo(
    () => [
      { value: "__all__", label: "全部 iCloud 账号" },
      ...accounts.map((a) => ({
        value: a.id,
        label: `${a.name} (${a.aliasTotal})`,
        noI18n: true,
      })),
    ],
    [accounts],
  );

  const parsedCreateCount = Number.parseInt(createCountDraft.trim(), 10);

  return (
    <ModalShell onClose={onClose} maxWidthClass="max-w-5xl">
      {/* 顶部标题栏 + 关键指标胶囊 + 子视图切换 */}
      <div
        ref={hmeModalRootRef}
        className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200/75 dark:border-white/[0.08] px-5 py-3.5 shrink-0"
      >
        <div className="flex items-center gap-3 min-w-0">
          <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-2xl bg-sky-500/12 text-sky-600 dark:text-sky-400">
            <Cloud className="h-5 w-5" />
          </div>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <h3 className="truncate text-sm font-extrabold text-slate-900 dark:text-white">
                iCloud 隐藏邮件别名 (Hide My Email) 工作台
              </h3>
              <span className="shrink-0 rounded-full bg-sky-500/12 px-2 py-0.5 text-[10.5px] font-bold text-sky-600 dark:text-sky-300">
                原生 DPAPI 加密
              </span>
              {snapshot?.scheduler.running && (
                <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-emerald-500/14 px-2 py-0.5 text-[10.5px] font-bold text-emerald-600 dark:text-emerald-300">
                  <span className="h-1.5 w-1.5 rounded-full bg-emerald-500 animate-pulse" />
                  <span>定时产号运行中</span>
                </span>
              )}
            </div>
            <div className="mt-0.5 flex flex-wrap items-center gap-2.5 text-[11px] text-slate-500 dark:text-slate-400">
              <span>{`账号 ${activeAccountsCount}/${accounts.length} 在线`}</span>
              <span>·</span>
              <span>{`隐私别名 ${activeAliasesCount}/${aliases.length} 活跃`}</span>
              <span>·</span>
              <span>{`工作台已联动收信 ${totalAliasMails} 封`}</span>
            </div>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <div className="flex items-center rounded-xl border border-slate-200/80 dark:border-white/10 bg-slate-100/85 dark:bg-white/[0.04] p-0.5 text-xs">
            {(
              [
                { id: "aliases", label: `隐藏别名池 (${aliases.length})` },
                { id: "accounts", label: `iCloud+ 账号 (${accounts.length})` },
                { id: "scheduler", label: "定时自动产号" },
              ] as const
            ).map((tab) => {
              const active = subTab === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  onClick={() => switchSubTabManual(tab.id)}
                  className={`relative rounded-lg px-3 py-1.5 font-bold transition cursor-pointer ${
                    active
                      ? "text-slate-900 dark:text-white"
                      : "text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
                  }`}
                >
                  {active && (
                    <motion.span
                      layoutId={isWarmup ? undefined : "hmeModalTabPill"}
                      transition={SPRING_FAST}
                      className="absolute inset-0 rounded-lg bg-white dark:bg-white/12 shadow-2xs"
                    />
                  )}
                  <span className="relative z-10">{tab.label}</span>
                </button>
              );
            })}
          </div>

          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 transition cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      {/* 主内容区 */}
      <div className="max-h-[76vh] overflow-y-auto p-5 text-xs">
        {loading ? (
          <div className="flex items-center justify-center py-20 text-slate-400 gap-2">
            <Loader2 className="h-4 w-4 animate-spin" />
            <span>正在加载 iCloud 隐藏邮件别名工作台...</span>
          </div>
        ) : (
          <AnimatePresence mode="wait" initial={false}>
            {subTab === "aliases" ? (
              <motion.div
                key="hme-tab-aliases"
                initial={{ opacity: 0, y: 6 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: -4 }}
                transition={{ duration: 0.15, ease: [0.22, 1, 0.36, 1] }}
                className="space-y-4"
              >
                {/* 一键创建 / 跨账号批量创建工具卡 */}
                <div className="rounded-2xl border border-sky-500/25 bg-gradient-to-br from-sky-500/[0.06] via-transparent to-indigo-500/[0.05] p-4 space-y-3">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex flex-wrap items-center gap-2">
                      <Sparkles className="h-4 w-4 text-sky-500 shrink-0" />
                      <span className="font-extrabold text-slate-800 dark:text-slate-100">
                        一键创建 @icloud.com 隐藏邮件别名
                      </span>
                      <span className="text-[11px] text-slate-400">
                        Apple 官方限制单个 iCloud+ 账号每小时约可创建 5 个新别名
                      </span>
                    </div>
                    {accounts.length === 0 && (
                      <button
                        type="button"
                        onClick={() => setSubTab("accounts")}
                        className="text-[11px] font-bold text-sky-600 dark:text-sky-400 hover:underline cursor-pointer"
                      >
                        去登录第一个 iCloud+ 账号 →
                      </button>
                    )}
                  </div>

                  <div className="grid grid-cols-1 md:grid-cols-12 gap-2.5 items-end">
                    <div className="md:col-span-4 space-y-1">
                      <label className="text-[11px] font-semibold text-slate-500 dark:text-slate-400">
                        归属 iCloud+ 账号
                      </label>
                      <UiSelect
                        value={createTargetAcc}
                        onChange={setCreateTargetAcc}
                        options={accountSelectOptions}
                      />
                    </div>

                    <div className="md:col-span-3 space-y-1">
                      <label className="text-[11px] font-semibold text-slate-500 dark:text-slate-400">
                        每号创建数量
                      </label>
                      <div className="flex items-center gap-1.5">
                        {[1, 3, 5].map((n) => (
                          <button
                            key={n}
                            type="button"
                            onClick={() => setCreateCountDraft(String(n))}
                            className={`rounded-xl border px-2.5 py-1.5 font-bold transition cursor-pointer ${
                              parsedCreateCount === n
                                ? "border-sky-500/50 bg-sky-500/12 text-sky-700 dark:text-sky-300"
                                : "border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.04] text-slate-600 dark:text-slate-300"
                            }`}
                          >
                            {`${n} 个`}
                          </button>
                        ))}
                        <input
                          type="number"
                          min={1}
                          max={20}
                          value={createCountDraft}
                          onChange={(e) => setCreateCountDraft(e.target.value)}
                          onBlur={() =>
                            setCreateCountDraft(
                              String(
                                clampInt(
                                  createCountDraft,
                                  1,
                                  20,
                                  initialCreateCount,
                                ),
                              ),
                            )
                          }
                          className="w-14 rounded-xl border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.04] px-2 py-1.5 text-center font-mono font-bold text-slate-800 dark:text-slate-100 outline-none focus:border-sky-500"
                        />
                      </div>
                    </div>

                    <div className="md:col-span-3 space-y-1">
                      <label className="text-[11px] font-semibold text-slate-500 dark:text-slate-400">
                        备注标签（选填）
                      </label>
                      <input
                        type="text"
                        value={createLabel}
                        onChange={(e) => setCreateLabel(e.target.value)}
                        placeholder="如 OpenAI / Cursor / 留空自动编号"
                        className="w-full rounded-xl border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.04] px-3 py-1.5 text-slate-800 dark:text-slate-100 outline-none focus:border-sky-500"
                      />
                    </div>

                    <div className="md:col-span-2">
                      <motion.button
                        type="button"
                        whileTap={{ scale: 0.96 }}
                        disabled={creatingBatch}
                        onClick={handleCreateBatch}
                        className="md-accent-gradient flex w-full items-center justify-center gap-1.5 rounded-xl px-3.5 py-2 font-bold text-white shadow-2xs hover:opacity-92 disabled:opacity-55 transition cursor-pointer"
                      >
                        {creatingBatch ? (
                          <>
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                            <span>创建中...</span>
                          </>
                        ) : (
                          <>
                            <Zap className="h-3.5 w-3.5" />
                            <span>立即创建</span>
                          </>
                        )}
                      </motion.button>
                    </div>
                  </div>

                  {lastCreatedEmails.length > 0 && (
                    <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3.5 py-2 text-[11.5px]">
                      <div className="flex flex-wrap items-center gap-1.5 min-w-0">
                        <span className="font-bold text-emerald-700 dark:text-emerald-300">
                          {`本次新建 (${lastCreatedEmails.length})：`}
                        </span>
                        {lastCreatedEmails.map((em) => (
                          <button
                            key={em}
                            type="button"
                            onClick={() => copyText(em, `new:${em}`)}
                            className="inline-flex items-center gap-1 rounded-lg bg-white/90 dark:bg-black/30 px-2 py-0.5 font-mono font-semibold text-emerald-800 dark:text-emerald-200 hover:opacity-85 cursor-pointer"
                          >
                            <span data-no-i18n="true" className="break-all">
                              {em}
                            </span>
                            <Copy className="h-3 w-3 shrink-0" />
                          </button>
                        ))}
                      </div>
                      <button
                        type="button"
                        onClick={() =>
                          copyText(
                            lastCreatedEmails.join("\n"),
                            "new:all",
                            `已复制本次新建的 ${lastCreatedEmails.length} 个隐藏别名`,
                          )
                        }
                        className="shrink-0 rounded-lg bg-emerald-600 px-2.5 py-1 font-bold text-white hover:bg-emerald-500 cursor-pointer"
                      >
                        复制本次全部
                      </button>
                    </div>
                  )}
                </div>

                {/* 检索、筛选与导出工具栏 */}
                <div className="flex flex-wrap items-center justify-between gap-2.5">
                  <div className="flex flex-wrap items-center gap-2 flex-1 min-w-[260px]">
                    <div className="relative flex-1 min-w-[200px]">
                      <Search className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
                      <input
                        type="text"
                        value={searchQuery}
                        onChange={(e) => setSearchQuery(e.target.value)}
                        placeholder="搜索隐藏别名、备注标签、所属账号或最新验证码..."
                        className="w-full rounded-xl border border-slate-200/90 dark:border-white/10 bg-white dark:bg-white/[0.04] pl-8.5 pr-3 py-1.5 text-slate-800 dark:text-slate-100 outline-none focus:border-[var(--md-accent)]"
                      />
                    </div>
                    <div className="w-44">
                      <UiSelect
                        value={filterAccId}
                        onChange={setFilterAccId}
                        options={filterAccountOptions}
                      />
                    </div>
                    <div className="w-36">
                      <UiSelect
                        value={filterStatus}
                        onChange={setFilterStatus}
                        options={[
                          { value: "all", label: "全部状态" },
                          { value: "active", label: "活跃转发中" },
                          { value: "inactive", label: "已暂停转发" },
                          { value: "has_mail", label: "已有收件记录" },
                        ]}
                      />
                    </div>
                  </div>

                  <div className="flex flex-wrap items-center gap-1.5">
                    <button
                      type="button"
                      disabled={refreshingCloudMail || accounts.length === 0}
                      onClick={() =>
                        handleRefreshCloudMails(
                          filterAccId === "__all__" ? null : filterAccId,
                        )
                      }
                      className="inline-flex items-center gap-1.5 rounded-xl border border-emerald-500/35 bg-emerald-500/10 px-3 py-1.5 font-bold text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/18 disabled:opacity-45 transition cursor-pointer"
                    >
                      <Inbox
                        className={`h-3.5 w-3.5 ${refreshingCloudMail ? "animate-bounce" : ""}`}
                      />
                      <span>
                        {refreshingCloudMail ? "收取邮件中..." : "收取最新邮件"}
                      </span>
                    </button>

                    <button
                      type="button"
                      disabled={syncingAll || accounts.length === 0}
                      onClick={handleSyncAllCloud}
                      className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-3 py-1.5 font-semibold text-slate-700 dark:text-slate-200 hover:border-[var(--md-accent-border)] disabled:opacity-45 transition cursor-pointer"
                    >
                      <RefreshCw
                        className={`h-3.5 w-3.5 text-sky-500 ${syncingAll ? "animate-spin" : ""}`}
                      />
                      <span>同步云端别名</span>
                    </button>

                    <button
                      type="button"
                      disabled={filteredAliases.length === 0}
                      onClick={() =>
                        copyText(
                          filteredAliases.map((a) => a.email).join("\n"),
                          "copy:filtered",
                          `已复制当前筛选的 ${filteredAliases.length} 个别名邮箱`,
                        )
                      }
                      className="inline-flex items-center gap-1 rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-2.5 py-1.5 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-white/8 disabled:opacity-45 transition cursor-pointer"
                    >
                      <Copy className="h-3.5 w-3.5" />
                      <span>复制列表</span>
                    </button>

                    {(["txt", "csv", "json"] as const).map((fmt) => (
                      <button
                        key={fmt}
                        type="button"
                        disabled={filteredAliases.length === 0}
                        onClick={() => handleExportAliases(fmt)}
                        className="inline-flex items-center gap-1 rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-2.5 py-1.5 font-mono text-[11px] font-bold uppercase text-slate-600 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-white/8 disabled:opacity-45 transition cursor-pointer"
                      >
                        <Download className="h-3 w-3" />
                        <span>{fmt}</span>
                      </button>
                    ))}
                  </div>
                </div>

                {/* 隐藏别名列表 + 右侧内联别名收件详情抽屉 */}
                {filteredAliases.length === 0 ? (
                  <div className="flex flex-col items-center justify-center rounded-2xl border border-dashed border-slate-200 dark:border-white/10 py-14 text-center">
                    <Mail className="h-9 w-9 text-slate-300 dark:text-slate-600 mb-2.5" />
                    <div className="text-sm font-bold text-slate-700 dark:text-slate-200">
                      {accounts.length === 0
                        ? "尚未登录任何 iCloud+ 账号"
                        : "暂无符合筛选条件的隐藏邮件别名"}
                    </div>
                    <p className="mt-1 max-w-md text-xs text-slate-400">
                      {accounts.length === 0
                        ? "点击上方「iCloud+ 账号」标签页，使用内置弹窗登录一次 iCloud，即可自动同步云端全部历史隐藏别名并随时批量创建。"
                        : "你可以在上方一键创建新的 @icloud.com 隐藏别名，或点击「同步云端别名」拉取 Apple 云端完整列表。"}
                    </p>
                    {accounts.length === 0 && (
                      <motion.button
                        type="button"
                        whileTap={{ scale: 0.96 }}
                        onClick={() => setSubTab("accounts")}
                        className="md-accent-gradient mt-4 inline-flex items-center gap-1.5 rounded-xl px-4 py-2 font-bold text-white shadow-2xs cursor-pointer"
                      >
                        <Plus className="h-3.5 w-3.5" />
                        <span>立即弹窗登录 iCloud+</span>
                      </motion.button>
                    )}
                  </div>
                ) : (
                  <div className="flex flex-col lg:flex-row gap-3.5 items-stretch">
                    <div className="min-w-0 flex-1 transition-[flex-basis,width] duration-200 ease-out">
                      <div
                        ref={aliasListScrollRef}
                        onScroll={(e) => {
                          if (aliasRenderLimit >= filteredAliases.length) return;
                          const el = e.currentTarget;
                          if (
                            el.scrollHeight - el.scrollTop - el.clientHeight <
                            240
                          ) {
                            setAliasRenderLimit((cur) =>
                              Math.min(filteredAliases.length, cur + 120),
                            );
                          }
                        }}
                        className={`${
                          inspectingAlias
                            ? "h-[36vh] lg:h-[42vh] min-h-[260px] max-h-[450px]"
                            : "max-h-[42vh] min-h-[240px]"
                        } overflow-y-auto rounded-2xl border border-slate-200/80 dark:border-white/10 divide-y divide-slate-100 dark:divide-white/[0.06]`}
                      >
                        {visibleAliases.map((alias) => {
                          const rowKey = `${alias.accountId}:${alias.email}`;
                          const isToggling = busyAliasKey === rowKey;
                          const isDeleting = busyAliasKey === `del:${rowKey}`;
                          const isSelected =
                            inspectingAlias?.email === alias.email;
                          const ownerAcc = accounts.find(
                            (a) => a.id === alias.accountId,
                          );

                          return (
                            <div
                              key={rowKey}
                              className={`flex flex-wrap items-center justify-between gap-2.5 px-3.5 py-2.5 transition ${
                                isSelected
                                  ? "bg-sky-500/[0.08]"
                                  : "hover:bg-slate-50/90 dark:hover:bg-white/[0.03]"
                              } ${alias.active ? "" : "opacity-65"}`}
                            >
                              <div className="min-w-0 flex-1 space-y-1">
                                <div className="flex flex-wrap items-center gap-2">
                                  <span
                                    className={`h-2 w-2 shrink-0 rounded-full ${
                                      alias.active
                                        ? "bg-emerald-500"
                                        : "bg-slate-400"
                                    }`}
                                    title={
                                      alias.active
                                        ? "活跃转发中"
                                        : "已暂停转发"
                                    }
                                  />
                                  <span
                                    data-no-i18n="true"
                                    className="break-all font-mono text-[12.5px] font-bold text-slate-900 dark:text-white select-all"
                                  >
                                    {alias.email}
                                  </span>
                                  <button
                                    type="button"
                                    onClick={() =>
                                      copyText(alias.email, `em:${rowKey}`)
                                    }
                                    title="复制此隐藏别名邮箱"
                                    className="inline-flex items-center gap-1 rounded-md border border-slate-200/90 dark:border-white/12 bg-white dark:bg-white/[0.05] px-1.5 py-0.5 text-[10.5px] font-semibold text-slate-600 dark:text-slate-300 hover:border-sky-500/40 hover:text-sky-600 transition cursor-pointer"
                                  >
                                    {copiedKey === `em:${rowKey}` ? (
                                      <Check className="h-3 w-3 text-emerald-500" />
                                    ) : (
                                      <Copy className="h-3 w-3" />
                                    )}
                                    <span>复制</span>
                                  </button>

                                  {alias.label && (
                                    <span
                                      data-no-i18n="true"
                                      className="truncate max-w-[170px] rounded-md bg-slate-100 dark:bg-white/[0.07] px-1.5 py-0.5 text-[10.5px] font-medium text-slate-600 dark:text-slate-300"
                                    >
                                      {alias.label}
                                    </span>
                                  )}

                                  {alias.latestCode && (
                                    <button
                                      type="button"
                                      onClick={() =>
                                        copyText(
                                          alias.latestCode,
                                          `code:${rowKey}`,
                                          `已复制别名验证码：${alias.latestCode}`,
                                        )
                                      }
                                      title="点击复制该别名最新收到的验证码"
                                      className="inline-flex items-center gap-1 rounded-md border border-emerald-500/35 bg-emerald-500/12 px-2 py-0.5 font-mono text-[11px] font-extrabold text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/20 transition cursor-pointer"
                                    >
                                      <span data-no-i18n="true">
                                        {alias.latestCode}
                                      </span>
                                      {copiedKey === `code:${rowKey}` ? (
                                        <Check className="h-3 w-3" />
                                      ) : (
                                        <Copy className="h-3 w-3" />
                                      )}
                                    </button>
                                  )}
                                </div>

                                <div className="flex flex-wrap items-center gap-2 text-[11px] text-slate-400">
                                  <span className="inline-flex items-center">
                                    <span className="shrink-0">主号：</span>
                                    <span data-no-i18n="true">
                                      {alias.accountName}
                                    </span>
                                  </span>
                                  {alias.createdAt && (
                                    <>
                                      <span>·</span>
                                      <span data-no-i18n="true">
                                        {alias.createdAt}
                                      </span>
                                    </>
                                  )}
                                  {alias.latestSubject && (
                                    <>
                                      <span>·</span>
                                      <span className="inline-flex min-w-0 max-w-[240px] items-center text-slate-500 dark:text-slate-300">
                                        <span className="shrink-0">
                                          最新邮件：
                                        </span>
                                        <span
                                          data-no-i18n="true"
                                          className="truncate"
                                        >
                                          {alias.latestSubject}
                                        </span>
                                      </span>
                                    </>
                                  )}
                                </div>
                              </div>

                              <div className="flex items-center gap-1.5 shrink-0">
                                <button
                                  type="button"
                                  onClick={() => handleInspectAliasMail(alias)}
                                  className={`relative inline-flex items-center gap-1 rounded-xl border px-2.5 py-1 font-semibold transition cursor-pointer ${
                                    alias.mailCount > 0
                                      ? "border-sky-500/35 bg-sky-500/10 text-sky-700 dark:text-sky-300"
                                      : "border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.04] text-slate-500 dark:text-slate-400"
                                  }`}
                                >
                                  <Inbox className="h-3.5 w-3.5" />
                                  <span>{`收件 ${alias.mailCount}`}</span>
                                  {alias.unreadCount > 0 && (
                                    <span className="ml-0.5 h-1.5 w-1.5 rounded-full bg-sky-500" />
                                  )}
                                </button>

                                {onJumpToAliasInWorkspace &&
                                  alias.mailCount > 0 && (
                                    <button
                                      type="button"
                                      onClick={() => {
                                        onJumpToAliasInWorkspace(
                                          ownerAcc?.boundMaildeskAccountId ??
                                            null,
                                          alias.email,
                                        );
                                        onClose();
                                      }}
                                      title="跳转到 MailDesk 邮箱页查看该别名完整邮件"
                                      className="rounded-xl border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.04] p-1.5 text-slate-500 hover:text-sky-600 transition cursor-pointer"
                                    >
                                      <ExternalLink className="h-3.5 w-3.5" />
                                    </button>
                                  )}

                                <button
                                  type="button"
                                  disabled={Boolean(busyAliasKey)}
                                  onClick={() => handleToggleAliasActive(alias)}
                                  title={
                                    alias.active
                                      ? "暂停此别名的邮件转发"
                                      : "恢复此别名的邮件转发"
                                  }
                                  className="rounded-xl border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.04] p-1.5 text-slate-500 hover:text-amber-600 disabled:opacity-45 transition cursor-pointer"
                                >
                                  {isToggling ? (
                                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                                  ) : alias.active ? (
                                    <Pause className="h-3.5 w-3.5" />
                                  ) : (
                                    <Play className="h-3.5 w-3.5" />
                                  )}
                                </button>

                                <button
                                  type="button"
                                  disabled={Boolean(busyAliasKey)}
                                  onClick={() => handleDeleteAlias(alias)}
                                  title="从 iCloud 云端彻底删除此别名"
                                  className="rounded-xl border border-transparent p-1.5 text-slate-400 hover:border-rose-500/30 hover:bg-rose-500/10 hover:text-rose-500 disabled:opacity-45 transition cursor-pointer"
                                >
                                  {isDeleting ? (
                                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                                  ) : (
                                    <Trash2 className="h-3.5 w-3.5" />
                                  )}
                                </button>
                              </div>
                            </div>
                          );
                        })}
                        {remainingAliasesCount > 0 && (
                          <div
                            ref={loadMoreSentinelRef}
                            className="p-2.5 text-center bg-slate-50/55 dark:bg-white/[0.02]"
                          >
                            <button
                              type="button"
                              onClick={() =>
                                setAliasRenderLimit((cur) =>
                                  Math.min(filteredAliases.length, cur + 120),
                                )
                              }
                              className="md-hover-accent-border inline-flex items-center gap-1.5 rounded-xl border border-slate-200/85 dark:border-white/10 bg-white dark:bg-white/[0.05] px-3.5 py-1.5 text-xs font-bold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/10 transition cursor-pointer"
                            >
                              <span>{`显示更多别名（剩余 ${remainingAliasesCount} 个）`}</span>
                            </button>
                          </div>
                        )}
                      </div>
                    </div>

                    {/* 右侧内联：当前选中隐藏别名的收件箱明细 + 内置 HTML 完整邮件阅读器 */}
                    <AnimatePresence initial={false} mode="popLayout">
                      {inspectingAlias && (
                        <motion.div
                          ref={drawerRef}
                          key="hme-alias-mail-drawer"
                          initial={{ opacity: 0, x: 14 }}
                          animate={{ opacity: 1, x: 0 }}
                          exit={{ opacity: 0, x: 12 }}
                          transition={{
                            duration: 0.18,
                            ease: [0.22, 1, 0.36, 1],
                          }}
                          className={`${
                            viewingDetail
                              ? "w-full lg:w-[58%] lg:shrink-0"
                              : "w-full lg:w-[42%] lg:shrink-0"
                          } h-[42vh] min-h-[300px] max-h-[450px] flex flex-col rounded-2xl border border-slate-200/85 dark:border-white/10 bg-slate-50/75 dark:bg-white/[0.025] overflow-hidden transition-[width] duration-200 ease-out`}
                        >
                          <div className="shrink-0 flex items-center justify-between gap-2 border-b border-slate-200/75 dark:border-white/[0.08] px-3.5 py-2.5">
                            <div className="flex items-center gap-2 min-w-0">
                              {viewingDetail && (
                                <button
                                  type="button"
                                  onClick={() => {
                                    detailReqSeqRef.current += 1;
                                    setLoadingDetail(false);
                                    setViewingDetail(null);
                                  }}
                                  className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.06] px-2 py-1 text-[11px] font-bold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/12 transition cursor-pointer shrink-0"
                                >
                                  <ArrowLeft className="h-3 w-3" />
                                  <span>返回列表</span>
                                </button>
                              )}
                              <div className="min-w-0">
                                <div
                                  data-no-i18n="true"
                                  className="truncate font-mono text-xs font-extrabold text-slate-900 dark:text-white"
                                >
                                  {inspectingAlias.email}
                                </div>
                                <div className="truncate text-[10.5px] text-slate-400">
                                  {viewingDetail ? (
                                    viewingDetail.summary.subject ? (
                                      <span data-no-i18n="true">
                                        {viewingDetail.summary.subject}
                                      </span>
                                    ) : (
                                      <span>(无主题)</span>
                                    )
                                  ) : (
                                    `别名专属收件记录 (${aliasMessages.length})`
                                  )}
                                </div>
                              </div>
                            </div>
                            <div className="flex items-center gap-1 shrink-0">
                              <button
                                type="button"
                                disabled={refreshingCloudMail}
                                onClick={() =>
                                  handleRefreshCloudMails(
                                    inspectingAlias.accountId,
                                  )
                                }
                                title="从 iCloud 云端免密拉取最新邮件"
                                className="inline-flex items-center gap-1 rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-2 py-1 text-[11px] font-bold text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/20 disabled:opacity-45 cursor-pointer"
                              >
                                <RefreshCw
                                  className={`h-3 w-3 ${refreshingCloudMail ? "animate-spin" : ""}`}
                                />
                                <span>刷新收件</span>
                              </button>
                              {onJumpToAliasInWorkspace && (
                                <button
                                  type="button"
                                  onClick={() => {
                                    const owner = accounts.find(
                                      (a) => a.id === inspectingAlias.accountId,
                                    );
                                    onJumpToAliasInWorkspace(
                                      owner?.boundMaildeskAccountId ?? null,
                                      inspectingAlias.email,
                                      viewingDetail?.summary.messageId,
                                    );
                                    onClose();
                                  }}
                                  className="inline-flex items-center gap-1 rounded-lg bg-sky-500/12 px-2 py-1 text-[11px] font-bold text-sky-600 dark:text-sky-300 hover:bg-sky-500/20 cursor-pointer"
                                >
                                  <span>工作台查看</span>
                                  <ExternalLink className="h-3 w-3" />
                                </button>
                              )}
                              <button
                                type="button"
                                onClick={() => {
                                  reqSeqRef.current += 1;
                                  detailReqSeqRef.current += 1;
                                  setLoadingAliasMail(false);
                                  setLoadingDetail(false);
                                  setInspectingAlias(null);
                                  setViewingDetail(null);
                                }}
                                className="rounded-lg p-1 text-slate-400 hover:bg-slate-200/60 dark:hover:bg-white/10 cursor-pointer"
                              >
                                <X className="h-3.5 w-3.5" />
                              </button>
                            </div>
                          </div>

                          {loadingDetail ? (
                            <div className="flex flex-1 min-h-0 items-center justify-center py-12 text-slate-400 gap-2">
                              <Loader2 className="h-4 w-4 animate-spin" />
                              <span>正在加载完整邮件正文...</span>
                            </div>
                          ) : viewingDetail ? (
                            <div className="flex flex-1 min-h-0 flex-col overflow-hidden">
                              <div className="shrink-0 border-b border-slate-200/75 dark:border-white/[0.08] px-3.5 py-2.5 space-y-1.5">
                                {viewingDetail.summary.subject ? (
                                  <div
                                    data-no-i18n="true"
                                    className="truncate text-xs font-extrabold text-slate-900 dark:text-white leading-snug"
                                  >
                                    {viewingDetail.summary.subject}
                                  </div>
                                ) : (
                                  <div className="truncate text-xs font-extrabold text-slate-900 dark:text-white leading-snug">
                                    (无主题)
                                  </div>
                                )}
                                <div className="flex flex-wrap items-center justify-between gap-2 text-[10.5px] text-slate-500 dark:text-slate-400">
                                  <span
                                    data-no-i18n="true"
                                    className="truncate min-w-0"
                                  >
                                    {viewingDetail.summary.senderDisplay ||
                                      viewingDetail.summary.sender}
                                  </span>
                                  <span
                                    data-no-i18n="true"
                                    className="font-mono shrink-0"
                                  >
                                    {(viewingDetail.summary.receivedAt || "")
                                      .slice(0, 16)
                                      .replace("T", " ")}
                                  </span>
                                </div>
                                {(viewingDetail.summary.matchedValues.length >
                                  0 ||
                                  (viewingDetail.summary.actionLinks?.length ??
                                    0) > 0) && (
                                  <div className="flex flex-wrap items-center gap-1.5 pt-1">
                                    {viewingDetail.summary.matchedValues.map(
                                      (c) => (
                                        <button
                                          key={c}
                                          type="button"
                                          onClick={() =>
                                            copyText(
                                              c,
                                              `dcode:${c}`,
                                              `已复制验证码：${c}`,
                                            )
                                          }
                                          className="inline-flex items-center gap-1 rounded-md border border-emerald-500/35 bg-emerald-500/12 px-2 py-0.5 font-mono text-[11px] font-extrabold text-emerald-700 dark:text-emerald-300 cursor-pointer"
                                        >
                                          <span data-no-i18n="true">{c}</span>
                                          <Copy className="h-3 w-3" />
                                        </button>
                                      ),
                                    )}
                                    {(viewingDetail.summary.actionLinks || [])
                                      .slice(0, 3)
                                      .map((url, idx) => (
                                        <ActionLinkChip
                                          key={`${url}-${idx}`}
                                          url={url}
                                          compact
                                          onOpenExternal={handleOpenExternal}
                                          onCopied={() =>
                                            onToast("已复制验证链接")
                                          }
                                        />
                                      ))}
                                  </div>
                                )}
                              </div>
                              <div className="flex-1 min-h-0 overflow-hidden">
                                <IsolatedEmailFrame
                                  messageKey={viewingDetail.summary.messageId}
                                  html={viewingDetail.sanitizedWebHtml}
                                  plainText={viewingDetail.textBody}
                                  usesHtml={viewingDetail.usesHtml}
                                  darkAdapt={effectiveDarkAdapt}
                                  themeId={themeId}
                                  fontSize={fontSize}
                                  matchedCodes={
                                    viewingDetail.summary.matchedValues
                                  }
                                  onExternalLink={handleOpenExternal}
                                  onNotify={onToast}
                                />
                              </div>
                            </div>
                          ) : (
                            <div className="flex-1 min-h-0 overflow-y-auto p-3 space-y-2">
                              {loadingAliasMail || refreshingCloudMail ? (
                                <div className="flex items-center justify-center py-10 text-slate-400 gap-2">
                                  <Loader2 className="h-4 w-4 animate-spin" />
                                  <span>
                                    {refreshingCloudMail
                                      ? "正在从 iCloud 免密拉取最新邮件..."
                                      : "查询本地收件库..."}
                                  </span>
                                </div>
                              ) : aliasMessages.length === 0 ? (
                                <div className="py-8 text-center space-y-2.5">
                                  <div className="text-xs font-bold text-slate-600 dark:text-slate-300">
                                    该隐藏别名当前暂无收到邮件
                                  </div>
                                  <p className="text-[11px] text-slate-400 leading-relaxed px-2">
                                    已通过当前 iCloud 会话免密检查云端收件箱与垃圾箱。所有隐藏别名也已自动同步至左侧「邮箱 → iCloud 隐藏别名」分组，支持直接并发取件。
                                  </p>
                                  <button
                                    type="button"
                                    onClick={() =>
                                      handleRefreshCloudMails(
                                        inspectingAlias.accountId,
                                      )
                                    }
                                    className="inline-flex items-center gap-1.5 rounded-xl border border-sky-500/35 bg-sky-500/10 px-3 py-1.5 text-[11px] font-bold text-sky-700 dark:text-sky-300 hover:bg-sky-500/18 cursor-pointer"
                                  >
                                    <RefreshCw className="h-3 w-3" />
                                    <span>再次从云端拉取</span>
                                  </button>
                                </div>
                              ) : (
                                aliasMessages.map((m) => (
                                  <div
                                    key={m.messageId}
                                    onClick={() => handleOpenMessageDetail(m)}
                                    className="group rounded-xl border border-slate-200/80 dark:border-white/10 bg-white dark:bg-white/[0.04] hover:border-sky-500/45 hover:bg-sky-500/[0.04] p-2.5 space-y-1.5 transition cursor-pointer"
                                  >
                                    <div className="flex items-start justify-between gap-2">
                                      <div className="flex items-center gap-1.5 min-w-0">
                                        {!m.isRead && (
                                          <span className="h-2 w-2 shrink-0 rounded-full bg-sky-500" />
                                        )}
                                        {m.subject ? (
                                          <div
                                            data-no-i18n="true"
                                            className="truncate font-bold text-slate-800 dark:text-slate-100 group-hover:text-sky-600 dark:group-hover:text-sky-300 leading-snug"
                                          >
                                            {m.subject}
                                          </div>
                                        ) : (
                                          <div className="truncate font-bold text-slate-800 dark:text-slate-100 group-hover:text-sky-600 dark:group-hover:text-sky-300 leading-snug">
                                            (无主题)
                                          </div>
                                        )}
                                      </div>
                                      <span
                                        data-no-i18n="true"
                                        className="shrink-0 font-mono text-[10px] text-slate-400"
                                      >
                                        {m.receivedAt
                                          .slice(0, 16)
                                          .replace("T", " ")}
                                      </span>
                                    </div>
                                    <div
                                      data-no-i18n="true"
                                      className="truncate text-[10.5px] text-slate-400"
                                    >
                                      {m.sender}
                                    </div>
                                    {m.codes.length > 0 && (
                                      <div
                                        className="flex flex-wrap items-center gap-1.5 pt-0.5"
                                        onClick={(e) => e.stopPropagation()}
                                      >
                                        {m.codes.map((c) => (
                                          <button
                                            key={c}
                                            type="button"
                                            onClick={() =>
                                              copyText(
                                                c,
                                                `mcode:${m.messageId}:${c}`,
                                                `已复制验证码：${c}`,
                                              )
                                            }
                                            className="inline-flex items-center gap-1 rounded-md border border-emerald-500/35 bg-emerald-500/12 px-2 py-0.5 font-mono text-[11px] font-extrabold text-emerald-700 dark:text-emerald-300 cursor-pointer"
                                          >
                                            <span data-no-i18n="true">{c}</span>
                                            <Copy className="h-3 w-3" />
                                          </button>
                                        ))}
                                      </div>
                                    )}
                                    {m.preview && (
                                      <p
                                        data-no-i18n="true"
                                        className="line-clamp-2 text-[11px] text-slate-500 dark:text-slate-300 leading-relaxed"
                                      >
                                        {m.preview}
                                      </p>
                                    )}
                                  </div>
                                ))
                              )}
                            </div>
                          )}
                        </motion.div>
                      )}
                    </AnimatePresence>
                  </div>
                )}
              </motion.div>
            ) : subTab === "accounts" ? (
              /* iCloud+ 账号管理与一键弹窗抓包/续期页 */
              <motion.div
                key="hme-tab-accounts"
                initial={{ opacity: 0, y: 6 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: -4 }}
                transition={{ duration: 0.15, ease: [0.22, 1, 0.36, 1] }}
                className="space-y-4"
              >
                <div className="rounded-2xl border border-sky-500/30 bg-sky-500/[0.05] p-4 space-y-3">
                  <div className="flex flex-wrap items-start justify-between gap-3">
                    <div className="space-y-1">
                      <div className="flex items-center gap-2">
                        <ShieldCheck className="h-4 w-4 text-sky-500" />
                        <span className="text-xs font-extrabold text-slate-900 dark:text-white">
                          免扩展 · 应用内弹窗登录 iCloud 自动抓包与续期
                        </span>
                      </div>
                      <p className="text-[11.5px] text-slate-500 dark:text-slate-400 leading-relaxed">
                        点击右侧按钮后将弹出独立隔离的 iCloud 官方登录小窗，完成密码与双重认证后自动捕获 HttpOnly 会话 Cookie（同邮箱自动续期、新邮箱自动新增），并保留信任设备状态减少后续二次验证。
                      </p>
                    </div>
                  </div>

                  <div className="grid grid-cols-1 md:grid-cols-12 gap-2.5 items-end">
                    <div className="md:col-span-4 space-y-1">
                      <label className="text-[11px] font-semibold text-slate-500 dark:text-slate-400">
                        iCloud 账号区域
                      </label>
                      <UiSelect
                        value={loginHost}
                        onChange={setLoginHost}
                        options={[
                          {
                            value: "icloud.com",
                            label: "iCloud 全球区 (icloud.com)",
                          },
                          {
                            value: "icloud.com.cn",
                            label: "iCloud 中国区 · 云上贵州 (icloud.com.cn)",
                          },
                        ]}
                      />
                    </div>

                    <div className="md:col-span-4 space-y-1">
                      <label className="text-[11px] font-semibold text-slate-500 dark:text-slate-400">
                        备注名称（选填，留空自动用 Apple ID）
                      </label>
                      <input
                        type="text"
                        value={loginName}
                        onChange={(e) => setLoginName(e.target.value)}
                        placeholder="如 主力美区 iCloud+ / 国区 1 号"
                        className="w-full rounded-xl border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.04] px-3 py-1.5 text-slate-800 dark:text-slate-100 outline-none focus:border-sky-500"
                      />
                    </div>

                    <div className="md:col-span-4">
                      <motion.button
                        type="button"
                        whileTap={{ scale: 0.96 }}
                        disabled={isLoginInProgress}
                        onClick={() => handleWebviewLogin()}
                        className="md-accent-gradient flex w-full items-center justify-center gap-1.5 rounded-xl px-4 py-2 font-bold text-white shadow-2xs hover:opacity-92 disabled:opacity-55 transition cursor-pointer"
                      >
                        {loginBusyId === "__new__" ||
                        (loginBusyId === null &&
                          Boolean(snapshot?.loginInProgress)) ? (
                          <>
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                            <span>等待小窗完成 iCloud 登录...</span>
                          </>
                        ) : (
                          <>
                            <KeyRound className="h-3.5 w-3.5" />
                            <span>弹窗登录 iCloud 自动添加</span>
                          </>
                        )}
                      </motion.button>
                    </div>
                  </div>

                  <div className="pt-1">
                    <button
                      type="button"
                      onClick={() => setShowManualCookie((v) => !v)}
                      className="text-[11px] font-semibold text-sky-600 dark:text-sky-400 hover:underline cursor-pointer"
                    >
                      {showManualCookie
                        ? "收起手动粘贴 Cookie 面板"
                        : "已有现成 Cookie？点击展开手动粘贴 Header String / JSON 导入"}
                    </button>

                    <AnimatePresence>
                      {showManualCookie && (
                        <motion.div
                          initial={{ opacity: 0, height: 0 }}
                          animate={{ opacity: 1, height: "auto" }}
                          exit={{ opacity: 0, height: 0 }}
                          className="overflow-hidden"
                        >
                          <div className="mt-2.5 space-y-2 rounded-xl border border-slate-200/80 dark:border-white/10 bg-white/85 dark:bg-black/25 p-3">
                            <textarea
                              rows={3}
                              value={manualCookieText}
                              onChange={(e) =>
                                setManualCookieText(e.target.value)
                              }
                              placeholder='粘贴 X-APPLE-WEBAUTH-USER=...; X-APPLE-WEBAUTH-TOKEN=... 或 {"X-APPLE-...": "..."} JSON（自动按邮箱去重续期）'
                              className="w-full rounded-xl border border-slate-200 dark:border-white/10 bg-transparent p-2.5 font-mono text-[11px] text-slate-800 dark:text-slate-100 outline-none focus:border-sky-500"
                            />
                            <div className="flex justify-end">
                              <button
                                type="button"
                                disabled={manualSubmitting}
                                onClick={handleManualCookieSubmit}
                                className="inline-flex items-center gap-1.5 rounded-xl bg-slate-900 dark:bg-white px-3.5 py-1.5 font-bold text-white dark:text-slate-900 hover:opacity-90 disabled:opacity-50 cursor-pointer"
                              >
                                {manualSubmitting && (
                                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                                )}
                                <span>校验并导入 Cookie</span>
                              </button>
                            </div>
                          </div>
                        </motion.div>
                      )}
                    </AnimatePresence>
                  </div>
                </div>

                {/* 已添加 iCloud+ 账号列表 */}
                {accounts.length === 0 ? (
                  <div className="rounded-2xl border border-dashed border-slate-200 dark:border-white/10 py-12 text-center text-slate-400">
                    暂未添加任何 iCloud+ 账号，请点击上方「弹窗登录 iCloud 自动添加」开始使用
                  </div>
                ) : (
                  <div className="grid grid-cols-1 md:grid-cols-2 gap-3.5">
                    {accounts.map((acc) => {
                      const isOk = acc.status === "active";
                      const isRenewing = loginBusyId === acc.id;
                      const isValidating = validatingAccId === acc.id;
                      const isRemoving = removingAccId === acc.id;
                      const isRenaming = renamingAccId === acc.id;
                      const isBinding = bindingAccId === acc.id;

                      return (
                        <div
                          key={acc.id}
                          className="flex flex-col justify-between rounded-2xl border border-slate-200/85 dark:border-white/10 bg-white/85 dark:bg-white/[0.03] p-4 space-y-3"
                        >
                          <div className="space-y-2.5">
                            <div className="flex items-start justify-between gap-2">
                              <div className="min-w-0 flex-1">
                                {isRenaming ? (
                                  <div className="flex items-center gap-1.5">
                                    <input
                                      type="text"
                                      value={renameDraft}
                                      onChange={(e) =>
                                        setRenameDraft(e.target.value)
                                      }
                                      onKeyDown={(e) => {
                                        if (e.key === "Enter") {
                                          handleSaveRename(acc.id);
                                        }
                                        if (e.key === "Escape") {
                                          e.stopPropagation();
                                          setRenamingAccId(null);
                                        }
                                      }}
                                      autoFocus
                                      className="w-full rounded-lg border border-sky-500 bg-white dark:bg-black/40 px-2 py-0.5 text-xs font-bold text-slate-900 dark:text-white outline-none"
                                    />
                                    <button
                                      type="button"
                                      onClick={() => handleSaveRename(acc.id)}
                                      className="shrink-0 rounded-lg bg-sky-600 px-2 py-1 text-[11px] font-bold text-white cursor-pointer"
                                    >
                                      保存
                                    </button>
                                  </div>
                                ) : (
                                  <div className="flex items-center gap-1.5 min-w-0">
                                    <span
                                      data-no-i18n="true"
                                      className="truncate text-sm font-extrabold text-slate-900 dark:text-white"
                                    >
                                      {acc.name}
                                    </span>
                                    <button
                                      type="button"
                                      onClick={() => {
                                        setRenamingAccId(acc.id);
                                        setRenameDraft(acc.name);
                                      }}
                                      title="修改账号显示名称"
                                      className="shrink-0 rounded p-0.5 text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 cursor-pointer"
                                    >
                                      <Edit3 className="h-3.5 w-3.5" />
                                    </button>
                                    <span className="shrink-0 rounded-md bg-slate-100 dark:bg-white/[0.07] px-1.5 py-0.5 text-[10px] font-semibold text-slate-500 dark:text-slate-300">
                                      {acc.host === "icloud.com.cn"
                                        ? "中国区"
                                        : "全球区"}
                                    </span>
                                  </div>
                                )}

                                <div className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 font-mono text-[11.5px] text-slate-500 dark:text-slate-400">
                                  <span
                                    data-no-i18n="true"
                                    className="break-all"
                                  >
                                    {acc.realEmail}
                                  </span>
                                  {acc.icloudEmail &&
                                    acc.icloudEmail.toLowerCase() !==
                                      acc.realEmail.toLowerCase() && (
                                      <span
                                        data-no-i18n="true"
                                        className="break-all text-sky-600 dark:text-sky-400"
                                      >
                                        · {acc.icloudEmail}
                                      </span>
                                    )}
                                  {(() => {
                                    const forwardCandidates =
                                      getAccountForwardCandidates(acc);
                                    const currentForward =
                                      acc.forwardToEmail ||
                                      forwardCandidates[0] ||
                                      "";
                                    if (!currentForward) return null;
                                    const isSwitchingForward =
                                      updatingForwardAccId === acc.id;
                                    const isForwardMenuOpen =
                                      openForwardMenuAccId === acc.id;
                                    if (forwardCandidates.length >= 2) {
                                      return (
                                        <div
                                          className="relative inline-flex items-center"
                                          onClick={(e) => e.stopPropagation()}
                                        >
                                          <button
                                            ref={(el) => {
                                              if (el) {
                                                forwardTriggerRefs.current.set(
                                                  acc.id,
                                                  el,
                                                );
                                              } else {
                                                forwardTriggerRefs.current.delete(
                                                  acc.id,
                                                );
                                              }
                                            }}
                                            type="button"
                                            disabled={Boolean(
                                              updatingForwardAccId,
                                            )}
                                            onClick={() => {
                                              if (isForwardMenuOpen) {
                                                setOpenForwardMenuAccId(null);
                                              } else {
                                                const nextPos =
                                                  computeForwardMenuPosition(
                                                    acc.id,
                                                  );
                                                if (nextPos) {
                                                  setForwardMenuPos(nextPos);
                                                }
                                                setOpenForwardMenuAccId(acc.id);
                                              }
                                            }}
                                            title="点击切换该 Apple ID 隐藏别名的转发目标邮箱"
                                            className="inline-flex items-center gap-1 rounded-full border border-emerald-500/35 bg-emerald-500/10 hover:bg-emerald-500/18 hover:border-emerald-500/50 px-2 py-0.5 font-mono text-[11px] font-semibold text-emerald-700 dark:text-emerald-300 disabled:opacity-60 transition cursor-pointer"
                                          >
                                            {isSwitchingForward ? (
                                              <Loader2 className="h-3 w-3 shrink-0 animate-spin" />
                                            ) : (
                                              <span>→</span>
                                            )}
                                            <span
                                              data-no-i18n="true"
                                              className="break-all"
                                            >
                                              {currentForward}
                                            </span>
                                            <ChevronDown
                                              className={`h-3 w-3 shrink-0 opacity-75 transition-transform ${
                                                isForwardMenuOpen
                                                  ? "rotate-180"
                                                  : ""
                                              }`}
                                            />
                                          </button>

                                          {typeof document !== "undefined" &&
                                            createPortal(
                                              <AnimatePresence>
                                                {isForwardMenuOpen &&
                                                  forwardMenuPos && (
                                                    <motion.div
                                                      ref={forwardMenuRef}
                                                      initial={{
                                                        opacity: 0,
                                                        scale: 0.92,
                                                        y:
                                                          forwardMenuPos.placement ===
                                                          "bottom"
                                                            ? -6
                                                            : 6,
                                                      }}
                                                      animate={{
                                                        opacity: 1,
                                                        scale: 1,
                                                        y: 0,
                                                      }}
                                                      exit={{
                                                        opacity: 0,
                                                        scale: 0.95,
                                                        y:
                                                          forwardMenuPos.placement ===
                                                          "bottom"
                                                            ? -4
                                                            : 4,
                                                        transition:
                                                          TRANSITION_POPOVER_EXIT,
                                                      }}
                                                      transition={
                                                        TRANSITION_POPOVER
                                                      }
                                                      style={{
                                                        position: "fixed",
                                                        top: forwardMenuPos.top,
                                                        bottom:
                                                          forwardMenuPos.bottom,
                                                        left: forwardMenuPos.left,
                                                        minWidth:
                                                          forwardMenuPos.minWidth,
                                                        maxWidth:
                                                          "min(21rem, calc(100vw - 20px))",
                                                        maxHeight:
                                                          forwardMenuPos.maxHeight,
                                                        transformOrigin:
                                                          forwardMenuPos.placement ===
                                                          "bottom"
                                                            ? "top left"
                                                            : "bottom left",
                                                        zIndex: 120,
                                                      }}
                                                      onMouseDown={(e) =>
                                                        e.stopPropagation()
                                                      }
                                                      onClick={(e) =>
                                                        e.stopPropagation()
                                                      }
                                                      className="md-popover-surface overflow-y-auto rounded-xl border border-slate-200/90 dark:border-white/14 p-1 shadow-xl font-sans select-none"
                                                    >
                                                      <div className="px-2 py-1 text-[10px] font-bold text-slate-400">
                                                        切换转发目标邮箱
                                                      </div>
                                                      {forwardCandidates.map(
                                                        (cand) => {
                                                          const selected =
                                                            cand.toLowerCase() ===
                                                            currentForward.toLowerCase();
                                                          return (
                                                            <button
                                                              key={cand}
                                                              type="button"
                                                              disabled={Boolean(
                                                                updatingForwardAccId,
                                                              )}
                                                              onClick={() =>
                                                                handleSwitchForwardToEmail(
                                                                  acc,
                                                                  cand,
                                                                )
                                                              }
                                                              className={`flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left transition cursor-pointer ${
                                                                selected
                                                                  ? "bg-emerald-500/12 font-bold text-emerald-700 dark:text-emerald-300"
                                                                  : "text-slate-700 dark:text-slate-200 hover:bg-slate-100/90 dark:hover:bg-white/[0.07]"
                                                              }`}
                                                            >
                                                              <span
                                                                data-no-i18n="true"
                                                                title={cand}
                                                                className="truncate font-mono text-[11px]"
                                                              >
                                                                {cand}
                                                              </span>
                                                              {selected && (
                                                                <Check className="h-3 w-3 shrink-0 text-emerald-500" />
                                                              )}
                                                            </button>
                                                          );
                                                        },
                                                      )}
                                                    </motion.div>
                                                  )}
                                              </AnimatePresence>,
                                              document.body,
                                            )}
                                        </div>
                                      );
                                    }
                                    return (
                                      <span
                                        data-no-i18n="true"
                                        className="inline-flex items-center gap-0.5 rounded-full bg-emerald-500/10 px-2 py-0.5 text-[11px] font-semibold text-emerald-700 dark:text-emerald-300 break-all"
                                      >
                                        → {currentForward}
                                      </span>
                                    );
                                  })()}
                                </div>
                              </div>

                              <span
                                className={`shrink-0 inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[11px] font-bold ${
                                  isOk
                                    ? "bg-emerald-500/12 text-emerald-700 dark:text-emerald-300"
                                    : "bg-amber-500/15 text-amber-700 dark:text-amber-300"
                                }`}
                              >
                                {isOk ? (
                                  <>
                                    <span className="h-1.5 w-1.5 rounded-full bg-emerald-500" />
                                    <span>会话有效</span>
                                  </>
                                ) : (
                                  <>
                                    <AlertTriangle className="h-3 w-3" />
                                    <span>需续期</span>
                                  </>
                                )}
                              </span>
                            </div>

                            {!isOk && acc.friendlyError && (
                              <div className="rounded-xl border border-amber-500/30 bg-amber-500/10 px-3 py-1.5 text-[11px] font-semibold text-amber-800 dark:text-amber-200">
                                {tr(acc.friendlyError)}
                              </div>
                            )}

                            <div className="flex flex-wrap items-center gap-2 text-[11px] text-slate-500 dark:text-slate-400">
                              <span className="rounded-lg bg-slate-100 dark:bg-white/[0.05] px-2 py-0.5 font-semibold">
                                {`活跃别名 ${acc.aliasActive} / 总计 ${acc.aliasTotal}`}
                              </span>
                              <span className="inline-flex items-center gap-1 rounded-lg bg-emerald-500/10 px-2 py-0.5 font-semibold text-emerald-700 dark:text-emerald-300">
                                <Check className="h-3 w-3" />
                                <span>Webmail 免密直连已同步「邮箱」</span>
                              </span>
                              {acc.boundMaildeskAccountId ? (
                                <span className="inline-flex items-center gap-1 rounded-lg bg-sky-500/10 px-2 py-0.5 font-semibold text-sky-700 dark:text-sky-300">
                                  <Check className="h-3 w-3" />
                                  <span>已额外开启 IDLE 推送</span>
                                </span>
                              ) : (
                                <button
                                  type="button"
                                  onClick={() => {
                                    setBindingAccId(isBinding ? null : acc.id);
                                    setBindEmailDraft(
                                      acc.icloudEmail.includes("@icloud.com")
                                        ? acc.icloudEmail
                                        : "",
                                    );
                                    setBindAppPwdDraft("");
                                  }}
                                  className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-2 py-0.5 font-medium text-slate-600 dark:text-slate-300 hover:border-sky-500/35 cursor-pointer"
                                >
                                  <Link2 className="h-3 w-3" />
                                  <span>可选：绑定 IMAP 推送</span>
                                </button>
                              )}
                            </div>

                            {/* 内联绑定 App 专用密码表单 */}
                            {isBinding && (
                              <div className="rounded-xl border border-sky-500/30 bg-sky-500/[0.06] p-3 space-y-2">
                                <div className="text-[11px] font-bold text-slate-700 dark:text-slate-200">
                                  绑定主 @icloud.com 收件箱（所有隐藏别名来信将实时推送并提取验证码）
                                </div>
                                <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                                  <input
                                    type="text"
                                    inputMode="email"
                                    spellCheck={false}
                                    value={bindEmailDraft}
                                    onChange={(e) =>
                                      setBindEmailDraft(e.target.value)
                                    }
                                    placeholder="你的 @icloud.com 主邮箱"
                                    className="rounded-lg border border-slate-200 dark:border-white/12 bg-white dark:bg-black/30 px-2.5 py-1.5 font-mono text-[11px] outline-none focus:border-sky-500"
                                  />
                                  <input
                                    type="password"
                                    value={bindAppPwdDraft}
                                    onChange={(e) =>
                                      setBindAppPwdDraft(e.target.value)
                                    }
                                    placeholder="Apple 16位 App 专用密码 (xxxx-xxxx-...)"
                                    className="rounded-lg border border-slate-200 dark:border-white/12 bg-white dark:bg-black/30 px-2.5 py-1.5 font-mono text-[11px] outline-none focus:border-sky-500"
                                  />
                                </div>
                                <div className="flex items-center justify-between gap-2 pt-0.5">
                                  <button
                                    type="button"
                                    onClick={() =>
                                      handleOpenExternal(
                                        "https://account.apple.com/account/manage",
                                      )
                                    }
                                    className="text-[10.5px] text-sky-600 dark:text-sky-400 hover:underline cursor-pointer"
                                  >
                                    去 Apple 官网生成 App 专用密码 ↗
                                  </button>
                                  <div className="flex items-center gap-1.5">
                                    <button
                                      type="button"
                                      onClick={() => setBindingAccId(null)}
                                      className="rounded-lg px-2.5 py-1 text-[11px] text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-white/12 transition cursor-pointer"
                                    >
                                      取消
                                    </button>
                                    <button
                                      type="button"
                                      disabled={bindBusy}
                                      onClick={() => handleBindImap(acc)}
                                      className="inline-flex items-center gap-1 rounded-lg bg-sky-600 px-3 py-1 text-[11px] font-bold text-white hover:bg-sky-500 disabled:opacity-50 cursor-pointer"
                                    >
                                      {bindBusy && (
                                        <Loader2 className="h-3 w-3 animate-spin" />
                                      )}
                                      <span>测试并接入工作台</span>
                                    </button>
                                  </div>
                                </div>
                              </div>
                            )}
                          </div>

                          <div className="flex flex-wrap items-center justify-between gap-2 border-t border-slate-200/70 dark:border-white/[0.07] pt-2.5">
                            <div className="flex items-center gap-1.5">
                              <motion.button
                                type="button"
                                whileTap={{ scale: 0.96 }}
                                disabled={isLoginInProgress || isRemoving}
                                onClick={() => handleWebviewLogin(acc)}
                                className={`inline-flex items-center gap-1.5 rounded-xl px-3 py-1 font-bold disabled:opacity-50 transition cursor-pointer ${
                                  !isOk
                                    ? "md-accent-gradient text-white shadow-2xs"
                                    : "border border-sky-500/35 bg-sky-500/10 text-sky-700 dark:text-sky-300 hover:bg-sky-500/18"
                                }`}
                              >
                                {isRenewing ? (
                                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                                ) : (
                                  <KeyRound className="h-3.5 w-3.5" />
                                )}
                                <span>一键弹窗续期</span>
                              </motion.button>

                              <button
                                type="button"
                                disabled={isValidating || isRemoving}
                                onClick={() => handleValidateAccount(acc)}
                                className="inline-flex items-center gap-1 rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-2.5 py-1 font-semibold text-slate-600 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-white/8 disabled:opacity-50 transition cursor-pointer"
                              >
                                <RefreshCw
                                  className={`h-3 w-3 ${isValidating ? "animate-spin" : ""}`}
                                />
                                <span>校验</span>
                              </button>
                            </div>

                            <button
                              type="button"
                              disabled={
                                removingAccId !== null ||
                                isValidating ||
                                isRenewing
                              }
                              onClick={() => handleRemoveAccount(acc)}
                              className="inline-flex items-center gap-1 rounded-xl px-2 py-1 font-medium text-slate-400 hover:bg-rose-500/10 hover:text-rose-500 disabled:opacity-45 disabled:cursor-not-allowed transition cursor-pointer"
                            >
                              {isRemoving ? (
                                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                              ) : (
                                <Trash2 className="h-3.5 w-3.5" />
                              )}
                              <span>移除</span>
                            </button>
                          </div>
                        </div>
                      );
                    })}
                  </div>
                )}
              </motion.div>
            ) : (
              /* 后台定时自动产号调度器（原生替代 scheduler.py --daemon，完美支持 Windows 托盘后台） */
              <motion.div
                key="hme-tab-scheduler"
                initial={{ opacity: 0, y: 6 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: -4 }}
                transition={{ duration: 0.15, ease: [0.22, 1, 0.36, 1] }}
                className="space-y-4"
              >
                <div className="rounded-2xl border border-slate-200/85 dark:border-white/10 bg-slate-50/70 dark:bg-white/[0.03] p-4 space-y-4">
                  <div className="flex flex-wrap items-center justify-between gap-3">
                    <div className="space-y-0.5">
                      <div className="flex items-center gap-2">
                        <Clock className="h-4 w-4 text-sky-500" />
                        <span className="text-sm font-extrabold text-slate-900 dark:text-white">
                          后台定时自动产号调度器
                        </span>
                      </div>
                      <p className="text-[11.5px] text-slate-500 dark:text-slate-400">
                        在 Windows 后台与系统托盘驻留期间按设定周期自动为所有在线 iCloud+ 账号补充隐藏别名，遇到 Apple 每小时限额自动熔断保护。
                      </p>
                    </div>

                    <UiSwitch
                      checked={schedEnabled}
                      disabled={savingSched}
                      onChange={(next) => {
                        setSchedEnabled(next);
                        handleSaveScheduler(next);
                      }}
                    />
                  </div>

                  <div className="grid grid-cols-1 md:grid-cols-12 gap-3 items-end">
                    <div className="md:col-span-3 space-y-1">
                      <label className="text-[11px] font-semibold text-slate-500 dark:text-slate-400">
                        轮次间隔（分钟，建议 ≥65）
                      </label>
                      <input
                        type="number"
                        min={5}
                        max={1440}
                        value={schedIntervalDraft}
                        onFocus={() => {
                          schedEditingRef.current = true;
                        }}
                        onChange={(e) => {
                          schedDirtyRef.current = true;
                          setSchedIntervalDraft(e.target.value);
                        }}
                        onBlur={() => {
                          schedEditingRef.current = false;
                          setSchedIntervalDraft(
                            String(clampInt(schedIntervalDraft, 5, 1440, 65)),
                          );
                        }}
                        className="w-full rounded-xl border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.04] px-3 py-1.5 font-mono font-bold text-slate-800 dark:text-slate-100 outline-none focus:border-sky-500"
                      />
                    </div>

                    <div className="md:col-span-3 space-y-1">
                      <label className="text-[11px] font-semibold text-slate-500 dark:text-slate-400">
                        每账号单轮创建数量 (1-10)
                      </label>
                      <input
                        type="number"
                        min={1}
                        max={10}
                        value={schedCountDraft}
                        onFocus={() => {
                          schedEditingRef.current = true;
                        }}
                        onChange={(e) => {
                          schedDirtyRef.current = true;
                          setSchedCountDraft(e.target.value);
                        }}
                        onBlur={() => {
                          schedEditingRef.current = false;
                          setSchedCountDraft(
                            String(clampInt(schedCountDraft, 1, 10, 4)),
                          );
                        }}
                        className="w-full rounded-xl border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.04] px-3 py-1.5 font-mono font-bold text-slate-800 dark:text-slate-100 outline-none focus:border-sky-500"
                      />
                    </div>

                    <div className="md:col-span-3 space-y-1">
                      <label className="text-[11px] font-semibold text-slate-500 dark:text-slate-400">
                        自动产号备注前缀（选填）
                      </label>
                      <input
                        type="text"
                        value={schedPrefix}
                        onFocus={() => {
                          schedEditingRef.current = true;
                        }}
                        onChange={(e) => {
                          schedDirtyRef.current = true;
                          setSchedPrefix(e.target.value);
                        }}
                        onBlur={() => {
                          schedEditingRef.current = false;
                        }}
                        placeholder="如 AutoPool"
                        className="w-full rounded-xl border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.04] px-3 py-1.5 text-slate-800 dark:text-slate-100 outline-none focus:border-sky-500"
                      />
                    </div>

                    <div className="md:col-span-3 flex items-center gap-2">
                      <button
                        type="button"
                        disabled={savingSched}
                        onClick={() => handleSaveScheduler()}
                        className="flex-1 rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.06] px-3 py-1.5 font-bold text-slate-800 dark:text-slate-100 hover:bg-slate-100 dark:hover:bg-white/12 disabled:opacity-45 transition cursor-pointer"
                      >
                        保存参数
                      </button>
                      <motion.button
                        type="button"
                        whileTap={{ scale: 0.96 }}
                        disabled={runningRoundNow || activeAccountsCount === 0}
                        onClick={handleRunSchedulerRoundNow}
                        className="md-accent-gradient flex-1 inline-flex items-center justify-center gap-1 rounded-xl px-3 py-1.5 font-bold text-white shadow-2xs disabled:opacity-50 cursor-pointer"
                      >
                        {runningRoundNow ? (
                          <Loader2 className="h-3.5 w-3.5 animate-spin" />
                        ) : (
                          <Play className="h-3.5 w-3.5 fill-current" />
                        )}
                        <span>跑一轮</span>
                      </motion.button>
                    </div>
                  </div>

                  <div className="grid grid-cols-2 sm:grid-cols-4 gap-2.5 pt-1">
                    <div className="rounded-xl border border-slate-200/75 dark:border-white/10 bg-white dark:bg-white/[0.03] px-3 py-2">
                      <div className="text-[10.5px] text-slate-400">
                        当前状态
                      </div>
                      <div className="mt-0.5 font-extrabold text-slate-800 dark:text-slate-100">
                        {snapshot?.scheduler.running ? "后台运行中" : "已停止"}
                      </div>
                    </div>
                    <div className="rounded-xl border border-slate-200/75 dark:border-white/10 bg-white dark:bg-white/[0.03] px-3 py-2">
                      <div className="text-[10.5px] text-slate-400">
                        累计自动产号
                      </div>
                      <div className="mt-0.5 font-mono font-extrabold text-emerald-600 dark:text-emerald-400">
                        {`${snapshot?.scheduler.totalCreated ?? 0} 个`}
                      </div>
                    </div>
                    <div className="rounded-xl border border-slate-200/75 dark:border-white/10 bg-white dark:bg-white/[0.03] px-3 py-2">
                      <div className="text-[10.5px] text-slate-400">
                        预计下一轮触发
                      </div>
                      <div
                        data-no-i18n="true"
                        className="mt-0.5 font-mono font-bold text-slate-800 dark:text-slate-100"
                      >
                        {snapshot?.scheduler.nextRoundAt || "—"}
                      </div>
                    </div>
                    <div className="rounded-xl border border-slate-200/75 dark:border-white/10 bg-white dark:bg-white/[0.03] px-3 py-2">
                      <div className="text-[10.5px] text-slate-400">
                        上一轮摘要
                      </div>
                      {snapshot?.scheduler.lastRoundSummary ? (
                        <div
                          data-no-i18n="true"
                          className="mt-0.5 truncate font-semibold text-slate-700 dark:text-slate-200"
                        >
                          {snapshot.scheduler.lastRoundSummary}
                        </div>
                      ) : (
                        <div className="mt-0.5 truncate font-semibold text-slate-700 dark:text-slate-200">
                          尚未执行
                        </div>
                      )}
                    </div>
                  </div>
                </div>

                {/* 实时操作与产号日志控制台 */}
                <div className="space-y-1.5">
                  <span className="font-bold text-slate-600 dark:text-slate-300">
                    iCloud HME 实时运行日志
                  </span>
                  {snapshot?.scheduler.recentLogs &&
                  snapshot.scheduler.recentLogs.length > 0 ? (
                    <pre
                      data-no-i18n="true"
                      className="max-h-52 overflow-y-auto rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-900/[0.03] dark:bg-black/35 p-3.5 font-mono text-[11px] leading-relaxed whitespace-pre-wrap break-words text-slate-700 dark:text-slate-300"
                    >
                      {snapshot.scheduler.recentLogs.join("\n")}
                    </pre>
                  ) : (
                    <pre className="max-h-52 overflow-y-auto rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-900/[0.03] dark:bg-black/35 p-3.5 font-mono text-[11px] leading-relaxed text-slate-400">
                      暂无运行日志
                    </pre>
                  )}
                </div>
              </motion.div>
            )}
          </AnimatePresence>
        )}
      </div>
    </ModalShell>
  );
};
