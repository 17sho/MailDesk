import React, {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { listen } from "@tauri-apps/api/event";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { AnimatePresence, LayoutGroup, motion } from "framer-motion";
import {
  AlertTriangle,
  Check,
  ChevronDown,
  Cloud,
  Copy,
  Download,
  Eye,
  EyeOff,
  Globe,
  Inbox,
  KeyRound,
  Loader2,
  Mail,
  Plus,
  RefreshCw,
  Search,
  Server,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { api } from "../api";
import { tr, useLocale } from "../i18n/core";
import { formatFullLocalTime, formatSmartLocalTime } from "../timeFormat";
import type {
  CfTempMailAddressView,
  CfTempMailConfigView,
  CfTempMailWorkspaceSnapshot,
  EmailAccount,
  ProxyConfig,
} from "../types";
import {
  ModalShell,
  SPRING_FAST,
  TRANSITION_POPOVER,
  TRANSITION_POPOVER_EXIT,
  UiSelect,
  UiSwitch,
  useDialog,
  useIsModalWarmup,
} from "./UiPrimitives";

let cachedCfSnapshot: CfTempMailWorkspaceSnapshot | null = null;
let cfModuleListenersBound = false;

function ensureCfModuleCacheListeners(): void {
  if (cfModuleListenersBound || typeof window === "undefined") return;
  cfModuleListenersBound = true;
  window.addEventListener("maildesk-app-locked", () => {
    cachedCfSnapshot = null;
  });
  listen("cf-temp-mail-updated", () => {
    cachedCfSnapshot = null;
  }).catch(() => {});
  listen("plugins-updated", () => {
    cachedCfSnapshot = null;
  }).catch(() => {});
}

ensureCfModuleCacheListeners();

/** 空闲后台预热 Cloudflare 临时邮快照内存缓存，确保首次打开工作台零等待直出 */
export async function prewarmCfTempMailSnapshot(): Promise<void> {
  try {
    cachedCfSnapshot = await api.getCfTempMailSnapshot();
  } catch {
    // 后台静默预热忽略错误
  }
}

export interface CloudflareTempMailModalProps {
  proxies?: ProxyConfig[];
  accounts?: EmailAccount[];
  defaultBatchCount?: number;
  onClose: () => void;
  onToast: (msg: string) => void;
  onWorkspaceMutated?: () => void;
  onJumpToAccountInWorkspace?: (
    maildeskAccountId: number | null,
    email: string,
  ) => void;
}

type CfSubTab = "pool" | "config";

function extractErrMsg(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

function clampInt(
  raw: string,
  min: number,
  max: number,
  fallback: number,
): number {
  const parsed = Number.parseInt(raw.trim(), 10);
  if (!Number.isFinite(parsed)) return fallback;
  return Math.max(min, Math.min(max, parsed));
}

function escapeCsvField(val: string): string {
  const clean = (val || "").replace(/[\r\n]+/g, " ");
  const safe = /^[=+\-@]/.test(clean) ? `'${clean}` : clean;
  return `"${safe.replace(/"/g, '""')}"`;
}

function formatWorkerHostHint(url: string): string {
  const trimmed = (url || "").trim();
  if (!trimmed) return "";
  try {
    const u = new URL(
      /^https?:\/\//i.test(trimmed) ? trimmed : `https://${trimmed}`,
    );
    return u.host;
  } catch {
    return trimmed;
  }
}

export const CloudflareTempMailModal: React.FC<CloudflareTempMailModalProps> = ({
  proxies = [],
  accounts = [],
  defaultBatchCount = 5,
  onClose,
  onToast,
  onWorkspaceMutated,
  onJumpToAccountInWorkspace,
}) => {
  const locale = useLocale();
  const dialog = useDialog();
  const isWarmup = useIsModalWarmup();

  const [snapshot, setSnapshot] = useState<CfTempMailWorkspaceSnapshot | null>(
    () => cachedCfSnapshot,
  );
  const [loading, setLoading] = useState<boolean>(
    () => cachedCfSnapshot === null,
  );

  const [subTab, setSubTab] = useState<CfSubTab>(() =>
    cachedCfSnapshot && !cachedCfSnapshot.config.workerUrl.trim()
      ? "config"
      : "pool",
  );
  const userSwitchedTabRef = useRef<boolean>(false);

  const switchSubTabManual = useCallback((next: CfSubTab) => {
    userSwitchedTabRef.current = true;
    setSubTab(next);
  }, []);

  // ======================== Worker 站点连接配置表单草稿 ========================
  const [workerUrlDraft, setWorkerUrlDraft] = useState<string>(
    () => cachedCfSnapshot?.config.workerUrl ?? "",
  );
  const [defaultDomainDraft, setDefaultDomainDraft] = useState<string>(
    () => cachedCfSnapshot?.config.defaultDomain ?? "",
  );
  const [sitePasswordDraft, setSitePasswordDraft] = useState<string>("");
  const [showSitePassword, setShowSitePassword] = useState<boolean>(false);
  const [clearSitePassword, setClearSitePassword] = useState<boolean>(false);

  const [adminPasswordDraft, setAdminPasswordDraft] = useState<string>("");
  const [showAdminPassword, setShowAdminPassword] = useState<boolean>(false);
  const [clearAdminPassword, setClearAdminPassword] = useState<boolean>(false);

  const [enablePrefixDraft, setEnablePrefixDraft] = useState<boolean>(
    () => cachedCfSnapshot?.config.enablePrefix ?? true,
  );
  const [defaultPrefixDraft, setDefaultPrefixDraft] = useState<string>(
    () => cachedCfSnapshot?.config.defaultPrefix ?? "",
  );
  const [proxyIdDraft, setProxyIdDraft] = useState<number | null>(
    () => cachedCfSnapshot?.config.proxyId ?? null,
  );
  const [savingConfig, setSavingConfig] = useState<boolean>(false);
  const [probingConfig, setProbingConfig] = useState<boolean>(false);
  const configHydratedRef = useRef<boolean>(Boolean(cachedCfSnapshot));
  const prefixHydratedRef = useRef<boolean>(false);
  const prefixTouchedByUserRef = useRef<boolean>(false);

  // ======================== 批量产号 & 导入 JWT 状态 ========================
  const initialCount = Math.max(1, Math.min(50, Number(defaultBatchCount) || 5));
  const [countDraft, setCountDraft] = useState<string>(String(initialCount));
  const [selectedDomain, setSelectedDomain] = useState<string>(
    () =>
      cachedCfSnapshot?.config.defaultDomain ||
      cachedCfSnapshot?.config.availableDomains[0] ||
      "",
  );
  const [customDomainMode, setCustomDomainMode] = useState<boolean>(false);
  const [customDomainDraft, setCustomDomainDraft] = useState<string>("");
  const [namePrefixDraft, setNamePrefixDraft] = useState<string>(() =>
    cachedCfSnapshot?.config.enablePrefix
      ? cachedCfSnapshot.config.defaultPrefix || ""
      : "",
  );
  const [createNoteDraft, setCreateNoteDraft] = useState<string>("");
  const [creatingBatch, setCreatingBatch] = useState<boolean>(false);
  const [lastCreatedEmails, setLastCreatedEmails] = useState<string[]>([]);

  const [jwtPanelOpen, setJwtPanelOpen] = useState<boolean>(false);
  const [jwtRawText, setJwtRawText] = useState<string>("");
  const [jwtNoteDraft, setJwtNoteDraft] = useState<string>("");
  const [importingJwt, setImportingJwt] = useState<boolean>(false);

  // ======================== 检索、同步与导出状态 ========================
  const [searchQuery, setSearchQuery] = useState<string>("");
  const [domainFilter, setDomainFilter] = useState<string>("__all__");
  const [syncingAll, setSyncingAll] = useState<boolean>(false);
  const [syncingId, setSyncingId] = useState<string | null>(null);
  const [deletingId, setDeletingId] = useState<string | null>(null);
  const [exportMenuOpen, setExportMenuOpen] = useState<boolean>(false);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const copyTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  useEffect(() => {
    if (!exportMenuOpen) return;
    const close = () => setExportMenuOpen(false);
    window.addEventListener("click", close);
    return () => window.removeEventListener("click", close);
  }, [exportMenuOpen]);

  const syncFormFromConfig = useCallback(
    (cfg: CfTempMailConfigView, forceAll = false) => {
      if (forceAll || !configHydratedRef.current) {
        configHydratedRef.current = true;
        setWorkerUrlDraft(cfg.workerUrl || "");
        setDefaultDomainDraft(cfg.defaultDomain || cfg.availableDomains[0] || "");
        setEnablePrefixDraft(Boolean(cfg.enablePrefix));
        setDefaultPrefixDraft(cfg.defaultPrefix || "");
        setProxyIdDraft(cfg.proxyId ?? null);
        setSitePasswordDraft("");
        setAdminPasswordDraft("");
        setClearSitePassword(false);
        setClearAdminPassword(false);
      }
      setSelectedDomain((prev) => {
        if (prev && cfg.availableDomains.includes(prev)) return prev;
        return cfg.defaultDomain || cfg.availableDomains[0] || prev || "";
      });
      // 首次水合或用户在配置页主动保存配置（forceAll === true）时无条件同步默认前缀策略；
      // 后台静默刷新快照（forceAll === false 且已完成首次水合）时保留用户当前输入（包括手动清空的纯随机草稿）
      if (
        forceAll ||
        (!prefixHydratedRef.current && !prefixTouchedByUserRef.current)
      ) {
        setNamePrefixDraft(cfg.enablePrefix ? cfg.defaultPrefix || "" : "");
        prefixHydratedRef.current = true;
        prefixTouchedByUserRef.current = false;
      }
    },
    [],
  );

  const applySnapshot = useCallback(
    (
      next: CfTempMailWorkspaceSnapshot,
      opts?: { forceSyncConfig?: boolean },
    ) => {
      cachedCfSnapshot = next;
      setSnapshot(next);
      syncFormFromConfig(next.config, Boolean(opts?.forceSyncConfig));
      if (!userSwitchedTabRef.current) {
        if (!next.config.workerUrl.trim() && next.addresses.length === 0) {
          setSubTab("config");
        } else {
          setSubTab("pool");
        }
      }
    },
    [syncFormFromConfig],
  );

  const reloadSnapshot = useCallback(
    async (forceSyncConfig = false) => {
      try {
        const snap = await api.getCfTempMailSnapshot();
        applySnapshot(snap, { forceSyncConfig });
      } catch (err) {
        onToast(`读取 CF 临时邮工作台失败：${extractErrMsg(err)}`);
      } finally {
        setLoading(false);
      }
    },
    [applySnapshot, onToast],
  );

  useEffect(() => {
    if (isWarmup) return;
    let disposed = false;
    let unlistenCf: (() => void) | null = null;
    let unlistenAcc: (() => void) | null = null;

    reloadSnapshot(!cachedCfSnapshot);

    const refreshSilently = () => {
      if (disposed) return;
      api
        .getCfTempMailSnapshot()
        .then((snap) => {
          if (!disposed) applySnapshot(snap);
        })
        .catch(() => {});
    };

    listen("cf-temp-mail-updated", refreshSilently)
      .then((fn) => {
        if (disposed) fn();
        else unlistenCf = fn;
      })
      .catch(() => {});

    listen("accounts-updated", refreshSilently)
      .then((fn) => {
        if (disposed) fn();
        else unlistenAcc = fn;
      })
      .catch(() => {});

    return () => {
      disposed = true;
      if (unlistenCf) unlistenCf();
      if (unlistenAcc) unlistenAcc();
    };
  }, [applySnapshot, isWarmup, reloadSnapshot]);

  const copyTextWithFeedback = useCallback(
    async (text: string, key: string, toastMsg?: string, sensitive = false) => {
      try {
        await api.writeClipboardText(text, sensitive);
        setCopiedKey(key);
        onToast(toastMsg || `已复制：${text}`);
        if (copyTimerRef.current !== null) {
          window.clearTimeout(copyTimerRef.current);
        }
        copyTimerRef.current = window.setTimeout(() => {
          copyTimerRef.current = null;
          setCopiedKey((cur) => (cur === key ? null : cur));
        }, 1400);
      } catch {
        onToast("复制失败");
      }
    },
    [onToast],
  );

  // ======================== 保存站点配置 & 探测可用域名 ========================
  const handleSaveConfig = async (probeRemote: boolean) => {
    const cleanUrl = workerUrlDraft.trim().replace(/\/+$/, "");
    if (!cleanUrl) {
      onToast("请先填写自建 Cloudflare Worker 站点地址（如 https://mail.example.com）");
      return;
    }
    if (savingConfig || probingConfig) return;
    if (probeRemote) setProbingConfig(true);
    else setSavingConfig(true);

    try {
      const effectiveSitePwd = clearSitePassword
        ? "__CLEAR__"
        : sitePasswordDraft.trim();
      const effectiveAdminPwd = clearAdminPassword
        ? "__CLEAR__"
        : adminPasswordDraft.trim();

      const next = await api.saveCfTempMailConfig({
        workerUrl: cleanUrl,
        defaultDomain: defaultDomainDraft.trim(),
        sitePassword: effectiveSitePwd,
        adminPassword: effectiveAdminPwd,
        enablePrefix: enablePrefixDraft,
        defaultPrefix: defaultPrefixDraft.trim(),
        proxyId: proxyIdDraft,
        probeRemote,
      });

      applySnapshot(next, { forceSyncConfig: true });
      if (next.config.defaultDomain) {
        setSelectedDomain(next.config.defaultDomain);
        setCustomDomainMode(false);
      } else if (next.config.availableDomains.length > 0) {
        setSelectedDomain(next.config.availableDomains[0]);
        setCustomDomainMode(false);
      }

      if (probeRemote) {
        const domainCnt = next.config.availableDomains.length;
        onToast(
          domainCnt > 0
            ? `✅ Worker 站点连接成功！已自动探测到 ${domainCnt} 个可用域名`
            : "✅ Worker 配置已保存（站点未返回公开域名列表，可在建号时手填域名）",
        );
        if (domainCnt > 0) {
          userSwitchedTabRef.current = true;
          setSubTab("pool");
        }
      } else {
        onToast("✅ Worker 站点配置已保存");
      }
    } catch (err) {
      onToast(`保存/探测 Worker 站点失败：${extractErrMsg(err)}`);
    } finally {
      setSavingConfig(false);
      setProbingConfig(false);
    }
  };

  // ======================== 批量创建临时子号 ========================
  const availableDomains = snapshot?.config.availableDomains ?? [];
  const hasWorkerConfigured = Boolean(snapshot?.config.workerUrl?.trim());

  const effectiveCreateDomain = useMemo(() => {
    if (customDomainMode || availableDomains.length === 0) {
      return (
        customDomainDraft.trim() ||
        selectedDomain.trim() ||
        snapshot?.config.defaultDomain?.trim() ||
        ""
      );
    }
    return selectedDomain.trim() || availableDomains[0] || "";
  }, [
    availableDomains,
    customDomainDraft,
    customDomainMode,
    selectedDomain,
    snapshot?.config.defaultDomain,
  ]);

  const handleBatchCreate = async () => {
    if (creatingBatch) return;
    if (!hasWorkerConfigured) {
      onToast("请先配置自建 Cloudflare Worker 站点地址");
      switchSubTabManual("config");
      return;
    }
    const clampedCount = clampInt(countDraft, 1, 50, initialCount);
    setCountDraft(String(clampedCount));

    const cleanDomain = effectiveCreateDomain.replace(/^@+/, "").trim();
    if (!cleanDomain) {
      onToast("请选择或输入要生成的邮箱域名");
      return;
    }

    setCreatingBatch(true);
    setLastCreatedEmails([]);
    try {
      const out = await api.batchCreateCfTempMail({
        count: clampedCount,
        domain: cleanDomain,
        namePrefix: namePrefixDraft.trim(),
        note: createNoteDraft.trim(),
      });
      applySnapshot(out.snapshot);
      onWorkspaceMutated?.();
      if (out.createdEmails.length > 0) {
        setLastCreatedEmails(out.createdEmails);
      }
      if (out.createdCount > 0 && out.failedCount === 0) {
        onToast(`✨ 成功批量创建 ${out.createdCount} 个 @${cleanDomain} 临时邮箱并已同步至账号表`);
      } else if (out.createdCount > 0 && out.failedCount > 0) {
        onToast(
          `已创建 ${out.createdCount} 个临时邮箱，${out.failedCount} 个失败（${out.errors[0] || "请检查站点频率限制或管理员密码"}）`,
        );
      } else {
        onToast(
          `创建未成功：${out.errors[0] || "请检查 Worker 地址、域名或管理员密码 (x-admin-auth)"}`,
        );
      }
    } catch (err) {
      onToast(`批量创建失败：${extractErrMsg(err)}`);
    } finally {
      setCreatingBatch(false);
    }
  };

  // ======================== 导入已有 JWT 纳管 ========================
  const handleImportJwt = async () => {
    if (importingJwt) return;
    if (!jwtRawText.trim()) {
      onToast("请粘贴网页端生成的临时邮箱 JWT 凭证（支持每行一条或批量粘贴）");
      return;
    }
    if (!hasWorkerConfigured) {
      onToast("请先配置 Worker 站点地址后再导入 JWT");
      switchSubTabManual("config");
      return;
    }
    setImportingJwt(true);
    try {
      const out = await api.importCfTempMailJwt(
        jwtRawText.trim(),
        jwtNoteDraft.trim(),
      );
      applySnapshot(out.snapshot);
      onWorkspaceMutated?.();
      if (out.createdCount > 0) {
        setLastCreatedEmails(out.createdEmails);
        setJwtRawText("");
        setJwtNoteDraft("");
        setJwtPanelOpen(false);
        onToast(
          out.failedCount > 0
            ? `已成功导入纳管 ${out.createdCount} 个临时邮箱（跳过/失败 ${out.failedCount} 条）`
            : `🎉 已成功导入并纳管 ${out.createdCount} 个临时邮箱`,
        );
      } else {
        onToast(`导入未成功：${out.errors[0] || "未能解析出有效的临时邮箱 JWT"}`);
      }
    } catch (err) {
      onToast(`JWT 导入失败：${extractErrMsg(err)}`);
    } finally {
      setImportingJwt(false);
    }
  };

  // ======================== 同步全部 / 单号来信 & 删除 ========================
  const handleSyncAll = async () => {
    if (syncingAll || syncingId) return;
    if (!snapshot || snapshot.addresses.length === 0) {
      onToast("当前暂无临时邮箱可同步");
      return;
    }
    setSyncingAll(true);
    try {
      const newCount = await api.syncCfTempMailInbox(null);
      await reloadSnapshot(false);
      onWorkspaceMutated?.();
      onToast(
        newCount > 0
          ? `⚡ 同步完成：新收取 ${newCount} 封邮件并已提取验证码`
          : "✅ 全部临时邮箱均已同步至最新（暂无新邮件）",
      );
    } catch (err) {
      onToast(`同步来信失败：${extractErrMsg(err)}`);
    } finally {
      setSyncingAll(false);
    }
  };

  const handleSyncOne = async (addr: CfTempMailAddressView) => {
    if (syncingId || syncingAll) return;
    setSyncingId(addr.id);
    try {
      const newCount = await api.syncCfTempMailInbox(addr.id);
      await reloadSnapshot(false);
      onWorkspaceMutated?.();
      onToast(
        newCount > 0
          ? `⚡ ${addr.email} 新收取 ${newCount} 封邮件`
          : `✅ ${addr.email} 已是最新（暂无新邮件）`,
      );
    } catch (err) {
      onToast(`刷新 ${addr.email} 失败：${extractErrMsg(err)}`);
    } finally {
      setSyncingId(null);
    }
  };

  const handleDeleteAddress = async (addr: CfTempMailAddressView) => {
    if (deletingId) return;
    const ok = await dialog.confirm({
      title: "移除临时邮箱子号",
      message: `确认从工作台与主账号列表中删除临时邮箱「${addr.email}」及其本地缓存邮件吗？`,
      confirmLabel: "确认删除",
      danger: true,
    });
    if (!ok) return;
    setDeletingId(addr.id);
    try {
      const next = await api.deleteCfTempMailAddress(addr.id);
      applySnapshot(next);
      onWorkspaceMutated?.();
      onToast(`已删除临时邮箱 ${addr.email}`);
    } catch (err) {
      onToast(`删除失败：${extractErrMsg(err)}`);
    } finally {
      setDeletingId(null);
    }
  };

  // ======================== 过滤、关联 JWT 查找与批量导出 ========================
  const addresses = snapshot?.addresses ?? [];

  const distinctAddressDomains = useMemo(() => {
    const s = new Set<string>();
    for (const a of addresses) {
      if (a.domain) s.add(a.domain.toLowerCase());
    }
    return Array.from(s).sort();
  }, [addresses]);

  const filteredAddresses = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return addresses.filter((a) => {
      if (
        domainFilter !== "__all__" &&
        a.domain.toLowerCase() !== domainFilter.toLowerCase()
      ) {
        return false;
      }
      if (!q) return true;
      const hay =
        `${a.email} ${a.domain} ${a.note} ${a.latestCode} ${a.latestSubject}`.toLowerCase();
      return hay.includes(q);
    });
  }, [addresses, domainFilter, searchQuery]);

  const accountSecretById = useMemo(() => {
    const map = new Map<number, string>();
    for (const acc of accounts) {
      if (acc.accountId != null && acc.secret?.trim()) {
        map.set(acc.accountId, acc.secret.trim());
      }
    }
    return map;
  }, [accounts]);

  const buildPlainAddressLines = useCallback(
    (targetList: CfTempMailAddressView[]) =>
      targetList.map((a) => a.email).join("\n"),
    [],
  );

  const resolveAddressJwtMap = useCallback(
    async (
      targetList: CfTempMailAddressView[],
    ): Promise<Record<string, string>> => {
      if (targetList.length === 0) return {};
      const credMap = await api.exportCfTempMailCredentials(
        targetList.map((a) => a.id),
      );
      return credMap ?? {};
    },
    [],
  );

  const handleCopyAllAddressJwt = async () => {
    const targetList = filteredAddresses;
    setExportMenuOpen(false);
    if (targetList.length === 0) {
      onToast("当前列表没有可复制的临时邮箱");
      return;
    }
    try {
      const jwtMap = await resolveAddressJwtMap(targetList);
      const lines = targetList
        .map((a) => {
          const jwt = (
            jwtMap[a.id] ||
            (a.maildeskAccountId != null
              ? accountSecretById.get(a.maildeskAccountId)
              : "") ||
            ""
          ).trim();
          return jwt ? `${a.email}----${jwt}` : a.email;
        })
        .join("\n");
      await copyTextWithFeedback(
        lines,
        "copy-all-jwt",
        `已复制 ${targetList.length} 条 邮箱----JWT 凭据`,
        true,
      );
    } catch (err) {
      onToast(`复制 JWT 凭据失败：${extractErrMsg(err)}`);
    }
  };

  const handleExportFile = async (format: "txt_jwt" | "txt_email" | "csv") => {
    const targetList = filteredAddresses;
    setExportMenuOpen(false);
    if (targetList.length === 0) {
      onToast("当前列表没有可导出的临时邮箱");
      return;
    }
    const dateTag = new Date().toISOString().slice(0, 10);
    const ext = format === "csv" ? "csv" : "txt";
    const target = await saveDialog({
      defaultPath: `cf-temp-mail-${dateTag}.${ext}`,
      filters: [{ name: ext.toUpperCase(), extensions: [ext] }],
    });
    if (!target) return;

    try {
      let content = "";
      if (format === "txt_email") {
        content = buildPlainAddressLines(targetList);
      } else {
        const jwtMap = await resolveAddressJwtMap(targetList);
        const pickJwt = (a: CfTempMailAddressView) =>
          (
            jwtMap[a.id] ||
            (a.maildeskAccountId != null
              ? accountSecretById.get(a.maildeskAccountId)
              : "") ||
            ""
          ).trim();
        if (format === "txt_jwt") {
          content = targetList
            .map((a) => {
              const jwt = pickJwt(a);
              return jwt ? `${a.email}----${jwt}` : a.email;
            })
            .join("\n");
        } else {
          const header =
            "\uFEFF邮箱地址,域名,JWT凭证,备注,邮件数,未读数,最新验证码,最新主题,创建时间";
          const rows = targetList.map((a) => {
            const jwt = pickJwt(a);
            return [
              escapeCsvField(a.email),
              escapeCsvField(a.domain),
              escapeCsvField(jwt),
              escapeCsvField(a.note),
              String(a.mailCount),
              String(a.unreadCount),
              escapeCsvField(a.latestCode),
              escapeCsvField(a.latestSubject),
              escapeCsvField(a.createdAt),
            ].join(",");
          });
          content = [header, ...rows].join("\r\n");
        }
      }
      await api.saveRenderedExportFile(target, content);
      onToast(`已成功导出 ${targetList.length} 条记录至 ${target}`);
    } catch (err) {
      onToast(`导出失败：${extractErrMsg(err)}`);
    }
  };

  // 虚拟列表容器：即使管理上千个临时域名子号也保持 120fps 丝滑滚动
  const listParentRef = useRef<HTMLDivElement | null>(null);
  const rowVirtualizer = useVirtualizer({
    count: filteredAddresses.length,
    getScrollElement: () => listParentRef.current,
    getItemKey: (idx) => filteredAddresses[idx]?.id ?? idx,
    estimateSize: () => 74,
    measureElement: (el) => (el as HTMLElement).offsetHeight,
    overscan: 8,
  });

  useEffect(() => {
    if (isWarmup) return;
    rowVirtualizer.measure();
    const raf = window.requestAnimationFrame(() => {
      rowVirtualizer.measure();
    });
    return () => window.cancelAnimationFrame(raf);
  }, [locale, isWarmup, rowVirtualizer]);

  const totalUnread = useMemo(
    () => addresses.reduce((acc, item) => acc + (item.unreadCount || 0), 0),
    [addresses],
  );

  const workerHostHint = formatWorkerHostHint(
    snapshot?.config.workerUrl || workerUrlDraft,
  );

  return (
    <ModalShell
      onClose={onClose}
      maxWidthClass="max-w-4xl"
      heightClass="h-[min(calc(660px*var(--md-scale,1)),88vh)]"
    >
      {/* 顶部高定毛玻璃标题栏 + 分段弹簧胶囊 */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200/75 dark:border-white/[0.08] px-5 py-3.5 shrink-0">
        <div className="flex items-center gap-3 min-w-0">
          <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-2xl border border-orange-500/25 bg-gradient-to-br from-orange-500/18 to-amber-500/12 text-orange-600 dark:text-orange-400 shadow-2xs">
            <Cloud className="h-4.5 w-4.5" />
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-2 min-w-0">
              <h3 className="truncate text-sm font-extrabold text-slate-900 dark:text-white">
                Cloudflare 域名临时邮箱工作台
              </h3>
              {hasWorkerConfigured ? (
                <span
                  data-no-i18n="true"
                  className="hidden sm:inline-flex items-center gap-1 rounded-full border border-emerald-500/25 bg-emerald-500/10 px-2 py-0.5 font-mono text-[10.5px] font-bold text-emerald-700 dark:text-emerald-300 max-w-[14rem] truncate"
                >
                  <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-emerald-500" />
                  <span className="truncate">{workerHostHint}</span>
                </span>
              ) : (
                <span className="inline-flex items-center gap-1 rounded-full border border-amber-500/25 bg-amber-500/10 px-2 py-0.5 text-[10.5px] font-bold text-amber-700 dark:text-amber-300 shrink-0">
                  待配置站点
                </span>
              )}
            </div>
            <div className="truncate text-[11px] text-slate-400">
              {`已纳管 ${addresses.length} 个域名临时子号 · 未读 ${totalUnread} 封 · 自建 Worker JWT 免密直连`}
            </div>
          </div>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          <LayoutGroup
            id={isWarmup ? "cf-temp-mail-tabs-warmup" : "cf-temp-mail-tabs"}
          >
            <div className="inline-flex items-center rounded-xl border border-slate-200/80 dark:border-white/10 bg-slate-100/85 dark:bg-white/[0.04] p-0.5 text-xs select-none">
              {(
                [
                  {
                    id: "pool" as const,
                    label: "临时邮箱池 & 批量产号",
                    badge: addresses.length,
                  },
                  {
                    id: "config" as const,
                    label: "Worker 站点连接配置",
                    badge: availableDomains.length > 0 ? availableDomains.length : undefined,
                  },
                ] as const
              ).map((t) => {
                const active = subTab === t.id;
                return (
                  <button
                    key={t.id}
                    type="button"
                    onClick={() => switchSubTabManual(t.id)}
                    className={`relative inline-flex items-center gap-1.5 rounded-[10px] px-3 py-1 font-bold transition cursor-pointer whitespace-nowrap ${
                      active
                        ? "text-slate-900 dark:text-white"
                        : "text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
                    }`}
                  >
                    {active && (
                      <motion.span
                        layoutId={
                          isWarmup
                            ? "cfTempMailSubTabPillWarmup"
                            : "cfTempMailSubTabPill"
                        }
                        transition={SPRING_FAST}
                        className="absolute inset-0 rounded-[10px] bg-white dark:bg-white/[0.12] shadow-2xs"
                      />
                    )}
                    <span className="relative z-10">{tr(t.label)}</span>
                    {t.badge !== undefined && t.badge > 0 && (
                      <span
                        className={`relative z-10 rounded-full px-1.5 py-0.2 text-[10px] tabular-nums ${
                          active
                            ? "bg-orange-500/15 text-orange-700 dark:text-orange-300"
                            : "bg-slate-200/75 dark:bg-white/10 text-slate-500 dark:text-slate-400"
                        }`}
                      >
                        {t.badge}
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
          </LayoutGroup>

          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 transition cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      {/* 主体内容区 */}
      <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
        {loading && !snapshot ? (
          <div className="flex flex-1 items-center justify-center gap-2 text-xs text-slate-400">
            <Loader2 className="h-4 w-4 animate-spin text-orange-500" />
            <span>正在加载 Cloudflare 临时邮箱工作台…</span>
          </div>
        ) : subTab === "pool" ? (
          <div className="flex-1 min-h-0 flex flex-col p-4 gap-3 overflow-hidden text-xs">
            {/* 未配置站点引导横幅 */}
            {!hasWorkerConfigured && (
              <div className="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-amber-500/30 bg-amber-500/10 px-3.5 py-2.5 text-amber-800 dark:text-amber-200 shrink-0">
                <div className="flex items-center gap-2 min-w-0">
                  <AlertTriangle className="h-4 w-4 shrink-0 text-amber-500" />
                  <span className="font-semibold">
                    尚未配置自建 cloudflare_temp_email Worker 站点地址，配置后即可自动探测域名并一键批量建号
                  </span>
                </div>
                <button
                  type="button"
                  onClick={() => switchSubTabManual("config")}
                  className="shrink-0 rounded-xl bg-amber-500 px-3 py-1 font-bold text-white hover:bg-amber-600 transition cursor-pointer"
                >
                  立即前往配置
                </button>
              </div>
            )}

            {/* 顶部一键批量创建栏 + 导入已有 JWT 折叠面板 */}
            <div className="rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-50/75 dark:bg-white/[0.025] p-3 space-y-2.5 shrink-0">
              <div className="flex flex-wrap items-end gap-2">
                {/* 数量 1~50 */}
                <div className="w-[4.8rem] shrink-0 space-y-1">
                  <label className="block text-[11px] font-bold text-slate-500 dark:text-slate-400">
                    数量 (1-50)
                  </label>
                  <input
                    type="text"
                    inputMode="numeric"
                    value={countDraft}
                    onChange={(e) =>
                      setCountDraft(e.target.value.replace(/[^\d]/g, ""))
                    }
                    onBlur={() =>
                      setCountDraft(
                        String(clampInt(countDraft, 1, 50, initialCount)),
                      )
                    }
                    placeholder="5"
                    className="md-input w-full rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.05] px-2.5 py-1.5 text-center font-mono font-bold text-slate-900 dark:text-white"
                  />
                </div>

                {/* 可选前缀 */}
                <div className="w-28 sm:w-32 shrink-0 space-y-1">
                  <label className="block text-[11px] font-bold text-slate-500 dark:text-slate-400">
                    可选前缀
                  </label>
                  <input
                    value={namePrefixDraft}
                    onChange={(e) => {
                      prefixHydratedRef.current = true;
                      prefixTouchedByUserRef.current = true;
                      setNamePrefixDraft(e.target.value);
                    }}
                    placeholder="留空纯随机"
                    className="md-input w-full rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.05] px-2.5 py-1.5 font-mono text-slate-900 dark:text-white"
                  />
                </div>

                {/* 域名选择（支持探测列表下拉或手动输入） */}
                <div className="flex-1 min-w-[10.5rem] space-y-1">
                  <div className="flex items-center justify-between gap-1">
                    <label className="block text-[11px] font-bold text-slate-500 dark:text-slate-400">
                      邮箱域名
                    </label>
                    {availableDomains.length > 0 && (
                      <button
                        type="button"
                        onClick={() => {
                          setCustomDomainMode((v) => !v);
                          if (!customDomainMode && !customDomainDraft) {
                            setCustomDomainDraft(selectedDomain);
                          }
                        }}
                        className="text-[10.5px] font-semibold text-[var(--md-accent)] hover:underline cursor-pointer"
                      >
                        {customDomainMode ? "从探测列表选择" : "手填域名"}
                      </button>
                    )}
                  </div>
                  {availableDomains.length > 0 && !customDomainMode ? (
                    <UiSelect
                      className="w-full"
                      value={selectedDomain || availableDomains[0]}
                      onChange={setSelectedDomain}
                      options={availableDomains.map((d) => ({
                        value: d,
                        label: `@${d}`,
                        noI18n: true,
                      }))}
                    />
                  ) : (
                    <input
                      value={
                        availableDomains.length === 0
                          ? customDomainDraft || selectedDomain
                          : customDomainDraft
                      }
                      onChange={(e) => {
                        setCustomDomainDraft(e.target.value);
                        if (availableDomains.length === 0) {
                          setSelectedDomain(e.target.value);
                        }
                      }}
                      placeholder="example.com"
                      className="md-input w-full rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.05] px-2.5 py-1.5 font-mono text-slate-900 dark:text-white"
                    />
                  )}
                </div>

                {/* 备注 */}
                <div className="w-32 sm:w-40 shrink-0 space-y-1">
                  <label className="block text-[11px] font-bold text-slate-500 dark:text-slate-400">
                    备注（可选）
                  </label>
                  <input
                    value={createNoteDraft}
                    onChange={(e) => setCreateNoteDraft(e.target.value)}
                    placeholder="批次用途备注…"
                    className="md-input w-full rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.05] px-2.5 py-1.5 text-slate-900 dark:text-white"
                  />
                </div>

                {/* 一键生成按钮 + 导入已有 JWT 折叠开关 */}
                <div className="flex items-center gap-1.5 shrink-0">
                  <motion.button
                    type="button"
                    whileTap={{ scale: 0.96 }}
                    disabled={creatingBatch}
                    onClick={handleBatchCreate}
                    className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 font-bold text-white shadow-2xs hover:opacity-92 disabled:opacity-50 transition cursor-pointer whitespace-nowrap"
                  >
                    {creatingBatch ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <Sparkles className="h-3.5 w-3.5" />
                    )}
                    <span>{creatingBatch ? "正在产号…" : "一键批量产号"}</span>
                  </motion.button>

                  <button
                    type="button"
                    onClick={() => setJwtPanelOpen((v) => !v)}
                    className={`inline-flex items-center gap-1 rounded-xl border px-2.5 py-1.5 font-semibold transition cursor-pointer whitespace-nowrap ${
                      jwtPanelOpen
                        ? "md-active-pill md-text-accent border"
                        : "border-slate-200/85 dark:border-white/12 bg-white dark:bg-white/[0.04] text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8"
                    }`}
                  >
                    <Upload className="h-3.5 w-3.5 shrink-0" />
                    <span>导入已有 JWT</span>
                    <ChevronDown
                      className={`h-3 w-3 transition-transform ${
                        jwtPanelOpen ? "rotate-180" : ""
                      }`}
                    />
                  </button>
                </div>
              </div>

              {/* 本次刚刚新建邮箱快捷复制条 */}
              {lastCreatedEmails.length > 0 && (
                <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-emerald-500/25 bg-emerald-500/10 px-3 py-1.5 text-emerald-800 dark:text-emerald-200">
                  <div className="flex items-center gap-1.5 min-w-0">
                    <Check className="h-3.5 w-3.5 shrink-0 text-emerald-500 stroke-[2.75]" />
                    <span className="font-bold shrink-0">
                      {`本次新建 ${lastCreatedEmails.length} 个：`}
                    </span>
                    <span
                      data-no-i18n="true"
                      className="truncate font-mono text-[11px]"
                    >
                      {lastCreatedEmails.slice(0, 3).join(", ")}
                      {lastCreatedEmails.length > 3
                        ? ` 等 ${lastCreatedEmails.length} 个`
                        : ""}
                    </span>
                  </div>
                  <div className="flex items-center gap-1.5 shrink-0">
                    <button
                      type="button"
                      onClick={() =>
                        copyTextWithFeedback(
                          lastCreatedEmails.join("\n"),
                          "batch-created",
                          `已复制本次新建的 ${lastCreatedEmails.length} 个邮箱地址`,
                        )
                      }
                      className="inline-flex items-center gap-1 rounded-lg bg-emerald-600 px-2.5 py-0.5 text-[11px] font-bold text-white hover:bg-emerald-700 transition cursor-pointer"
                    >
                      {copiedKey === "batch-created" ? (
                        <Check className="h-3 w-3" />
                      ) : (
                        <Copy className="h-3 w-3" />
                      )}
                      <span>复制全部新建地址</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => setLastCreatedEmails([])}
                      className="rounded p-0.5 text-emerald-700/70 dark:text-emerald-300/70 hover:text-emerald-900 cursor-pointer"
                    >
                      <X className="h-3 w-3" />
                    </button>
                  </div>
                </div>
              )}

              {/* 导入已有 JWT 折叠面板 */}
              <AnimatePresence initial={false}>
                {jwtPanelOpen && (
                  <motion.div
                    initial={{ height: 0, opacity: 0 }}
                    animate={{ height: "auto", opacity: 1 }}
                    exit={{ height: 0, opacity: 0 }}
                    transition={{ duration: 0.16, ease: "easeOut" }}
                    className="overflow-hidden"
                  >
                    <div className="mt-1 rounded-xl border border-slate-200/80 dark:border-white/10 bg-white/85 dark:bg-black/25 p-3 space-y-2">
                      <div className="flex items-center justify-between gap-2">
                        <span className="font-bold text-slate-700 dark:text-slate-200">
                          粘贴网页端已有临时邮箱 JWT 凭证直接纳管（支持多行批量导入）
                        </span>
                        <span className="text-[11px] text-slate-400">
                          支持纯 JWT 或 邮箱----JWT 格式
                        </span>
                      </div>
                      <textarea
                        rows={3}
                        value={jwtRawText}
                        onChange={(e) => setJwtRawText(e.target.value)}
                        placeholder="eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9..."
                        className="md-input w-full rounded-xl border border-slate-200 dark:border-white/12 bg-slate-50/70 dark:bg-white/[0.03] p-2.5 font-mono text-[11px] text-slate-800 dark:text-slate-100 resize-none"
                      />
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <input
                          value={jwtNoteDraft}
                          onChange={(e) => setJwtNoteDraft(e.target.value)}
                          placeholder="可选：为导入的邮箱统一添加备注…"
                          className="md-input flex-1 min-w-[12rem] rounded-xl border border-slate-200 dark:border-white/12 bg-slate-50/70 dark:bg-white/[0.03] px-2.5 py-1 text-xs"
                        />
                        <div className="flex items-center gap-1.5">
                          <button
                            type="button"
                            onClick={() => setJwtPanelOpen(false)}
                            className="rounded-xl px-3 py-1 font-medium text-slate-500 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                          >
                            收起
                          </button>
                          <motion.button
                            type="button"
                            whileTap={{ scale: 0.96 }}
                            disabled={importingJwt || !jwtRawText.trim()}
                            onClick={handleImportJwt}
                            className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1 font-bold text-white disabled:opacity-45 cursor-pointer"
                          >
                            {importingJwt ? (
                              <Loader2 className="h-3.5 w-3.5 animate-spin" />
                            ) : (
                              <KeyRound className="h-3.5 w-3.5" />
                            )}
                            <span>
                              {importingJwt ? "正在导入…" : "解析并纳管"}
                            </span>
                          </motion.button>
                        </div>
                      </div>
                    </div>
                  </motion.div>
                )}
              </AnimatePresence>
            </div>

            {/* 中部：搜索框 + 域名过滤 + 一键同步全部来信 + 批量导出地址/JWT */}
            <div className="flex flex-wrap items-center justify-between gap-2 shrink-0">
              <div className="flex flex-wrap items-center gap-2 flex-1 min-w-[14rem]">
                <div className="relative flex-1 min-w-[11rem]">
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-slate-400" />
                  <input
                    value={searchQuery}
                    onChange={(e) => setSearchQuery(e.target.value)}
                    placeholder="搜索临时邮箱、备注、最新验证码或邮件主题…"
                    className="md-input w-full rounded-xl border border-slate-200/85 dark:border-white/10 bg-white dark:bg-white/[0.04] pl-8 pr-7 py-1.5 text-xs text-slate-800 dark:text-slate-100"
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

                {distinctAddressDomains.length > 1 && (
                  <UiSelect
                    size="sm"
                    className="min-w-[8.5rem]"
                    value={domainFilter}
                    onChange={setDomainFilter}
                    options={[
                      {
                        value: "__all__",
                        label: `全部域名 (${distinctAddressDomains.length})`,
                      },
                      ...distinctAddressDomains.map((d) => ({
                        value: d,
                        label: `@${d}`,
                        noI18n: true,
                      })),
                    ]}
                  />
                )}
              </div>

              <div className="flex items-center gap-1.5 shrink-0">
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.96 }}
                  disabled={syncingAll || addresses.length === 0}
                  onClick={handleSyncAll}
                  className="inline-flex items-center gap-1.5 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3 py-1.5 font-bold text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/18 disabled:opacity-45 transition cursor-pointer whitespace-nowrap"
                >
                  <RefreshCw
                    className={`h-3.5 w-3.5 shrink-0 ${
                      syncingAll ? "animate-spin" : ""
                    }`}
                  />
                  <span>
                    {syncingAll ? "正在同步…" : "一键同步全部来信"}
                  </span>
                </motion.button>

                <div
                  className="relative"
                  onClick={(e) => e.stopPropagation()}
                >
                  <button
                    type="button"
                    disabled={filteredAddresses.length === 0}
                    onClick={() => setExportMenuOpen((v) => !v)}
                    className="inline-flex items-center gap-1 rounded-xl border border-slate-200/85 dark:border-white/12 bg-white dark:bg-white/[0.04] px-3 py-1.5 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-45 transition cursor-pointer whitespace-nowrap"
                  >
                    <Download className="h-3.5 w-3.5 shrink-0" />
                    <span>批量导出地址/JWT</span>
                    <ChevronDown className="h-3 w-3 opacity-70" />
                  </button>

                  <AnimatePresence>
                    {exportMenuOpen && (
                      <motion.div
                        initial={{ opacity: 0, y: 6, scale: 0.95 }}
                        animate={{ opacity: 1, y: 0, scale: 1 }}
                        exit={{
                          opacity: 0,
                          y: 4,
                          scale: 0.96,
                          transition: TRANSITION_POPOVER_EXIT,
                        }}
                        transition={TRANSITION_POPOVER}
                        style={{ transformOrigin: "top right" }}
                        className="md-popover-surface absolute right-0 top-[calc(100%+0.35rem)] z-40 w-56 rounded-2xl border border-slate-200/90 dark:border-white/14 p-1.5 text-xs shadow-xl space-y-0.5"
                      >
                        <button
                          type="button"
                          onClick={() => {
                            const targetList = filteredAddresses;
                            setExportMenuOpen(false);
                            copyTextWithFeedback(
                              buildPlainAddressLines(targetList),
                              "copy-all-emails",
                              `已复制当前列表 ${targetList.length} 个邮箱地址`,
                            );
                          }}
                          className="flex w-full items-center gap-2 rounded-xl px-2.5 py-2 text-left font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/[0.07] cursor-pointer"
                        >
                          <Copy className="h-3.5 w-3.5 shrink-0 text-slate-400" />
                          <span>{`复制全部邮箱地址 (${filteredAddresses.length})`}</span>
                        </button>

                        <button
                          type="button"
                          onClick={handleCopyAllAddressJwt}
                          className="flex w-full items-center gap-2 rounded-xl px-2.5 py-2 text-left font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/[0.07] cursor-pointer"
                        >
                          <KeyRound className="h-3.5 w-3.5 shrink-0 text-orange-500" />
                          <span>复制全部 邮箱----JWT</span>
                        </button>

                        <div className="my-1 border-t border-slate-100 dark:border-white/8" />

                        <button
                          type="button"
                          onClick={() => handleExportFile("txt_jwt")}
                          className="flex w-full items-center gap-2 rounded-xl px-2.5 py-2 text-left font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/[0.07] cursor-pointer"
                        >
                          <Download className="h-3.5 w-3.5 shrink-0 text-indigo-500" />
                          <span>导出地址与 JWT (.txt)</span>
                        </button>

                        <button
                          type="button"
                          onClick={() => handleExportFile("txt_email")}
                          className="flex w-full items-center gap-2 rounded-xl px-2.5 py-2 text-left font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/[0.07] cursor-pointer"
                        >
                          <Download className="h-3.5 w-3.5 shrink-0 text-sky-500" />
                          <span>导出纯邮箱地址清单 (.txt)</span>
                        </button>

                        <button
                          type="button"
                          onClick={() => handleExportFile("csv")}
                          className="flex w-full items-center gap-2 rounded-xl px-2.5 py-2 text-left font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/[0.07] cursor-pointer"
                        >
                          <Download className="h-3.5 w-3.5 shrink-0 text-emerald-500" />
                          <span>导出完整明细报表 (.csv)</span>
                        </button>
                      </motion.div>
                    )}
                  </AnimatePresence>
                </div>
              </div>
            </div>

            {/* 下方：高性能虚拟滚动临时子号列表 */}
            <div
              ref={listParentRef}
              className="flex-1 min-h-0 overflow-y-auto rounded-2xl border border-slate-200/80 dark:border-white/[0.08] bg-white/55 dark:bg-white/[0.015] p-2"
            >
              {filteredAddresses.length === 0 ? (
                <div className="flex h-full flex-col items-center justify-center py-12 text-center text-slate-400 gap-2">
                  <Inbox className="h-8 w-8 opacity-35" />
                  <div className="font-bold text-slate-600 dark:text-slate-300">
                    {addresses.length === 0
                      ? "暂未创建或导入任何 Cloudflare 临时邮箱"
                      : "没有符合当前搜索条件的临时子号"}
                  </div>
                  <div className="text-[11px] max-w-sm leading-relaxed">
                    {addresses.length === 0
                      ? "在上方选择域名点击「一键批量产号」，或展开「导入已有 JWT」纳管现有临时邮箱，所有子号将自动同步至主界面邮箱列表收信接码。"
                      : "请尝试清空搜索词或切换域名过滤条件"}
                  </div>
                </div>
              ) : (
                <div
                  style={{
                    height: `${rowVirtualizer.getTotalSize()}px`,
                    width: "100%",
                    position: "relative",
                  }}
                >
                  {rowVirtualizer.getVirtualItems().map((vRow) => {
                    const addr = filteredAddresses[vRow.index];
                    const emailCopyKey = `addr:${addr.id}`;
                    const codeCopyKey = `code:${addr.id}`;
                    const isEmailCopied = copiedKey === emailCopyKey;
                    const isCodeCopied = copiedKey === codeCopyKey;
                    const isSyncingThis = syncingId === addr.id;
                    const isDeletingThis = deletingId === addr.id;

                    return (
                      <div
                        key={addr.id}
                        data-index={vRow.index}
                        ref={rowVirtualizer.measureElement}
                        style={{
                          position: "absolute",
                          top: 0,
                          left: 0,
                          width: "100%",
                          transform: `translateY(${vRow.start}px)`,
                        }}
                        className="pb-1.5"
                      >
                        <div className="group flex flex-wrap items-center justify-between gap-3 rounded-xl border border-slate-200/75 dark:border-white/[0.07] bg-white/90 dark:bg-white/[0.03] px-3.5 py-2.5 hover:border-orange-400/45 dark:hover:border-orange-400/35 transition">
                          {/* 左侧：邮箱地址（单击即复制）+ 备注/统计 + 最新来信摘要 */}
                          <div className="min-w-0 flex-1 space-y-1">
                            <div className="flex flex-wrap items-center gap-2 min-w-0">
                              <button
                                type="button"
                                onClick={() =>
                                  copyTextWithFeedback(
                                    addr.email,
                                    emailCopyKey,
                                    `已复制临时邮箱：${addr.email}`,
                                  )
                                }
                                title="单击复制此临时邮箱地址"
                                className="inline-flex items-center gap-1.5 min-w-0 font-mono text-xs font-extrabold text-slate-900 dark:text-white hover:text-orange-600 dark:hover:text-orange-300 transition cursor-pointer"
                              >
                                <span data-no-i18n="true" className="truncate">
                                  {addr.email}
                                </span>
                                {isEmailCopied ? (
                                  <Check className="h-3.5 w-3.5 shrink-0 text-emerald-500 stroke-[2.75]" />
                                ) : (
                                  <Copy className="h-3 w-3 shrink-0 text-slate-400 opacity-75 group-hover:opacity-100" />
                                )}
                              </button>

                              {addr.unreadCount > 0 ? (
                                <span className="rounded-full bg-orange-500/15 px-2 py-0.5 text-[10.5px] font-extrabold text-orange-700 dark:text-orange-300 tabular-nums">
                                  {`${addr.unreadCount} 未读`}
                                </span>
                              ) : addr.mailCount > 0 ? (
                                <span className="rounded-full bg-slate-100 dark:bg-white/8 px-2 py-0.5 text-[10.5px] font-semibold text-slate-500 dark:text-slate-300 tabular-nums">
                                  {`${addr.mailCount} 封`}
                                </span>
                              ) : null}

                              {addr.note && (
                                <span
                                  data-no-i18n="true"
                                  className="max-w-[11rem] truncate rounded-md border border-slate-200/80 dark:border-white/10 bg-slate-50 dark:bg-white/[0.04] px-1.5 py-0.5 text-[10.5px] font-medium text-slate-600 dark:text-slate-300"
                                >
                                  {addr.note}
                                </span>
                              )}
                            </div>

                            <div className="flex flex-wrap items-center gap-2 text-[11px] text-slate-400 min-w-0">
                              {addr.latestSubject ? (
                                <>
                                  <Mail className="h-3 w-3 shrink-0 text-slate-400" />
                                  <span
                                    data-no-i18n="true"
                                    className="truncate max-w-[24rem] font-medium text-slate-600 dark:text-slate-300"
                                  >
                                    {addr.latestSubject}
                                  </span>
                                  {addr.latestReceivedAt && (
                                    <span
                                      title={formatFullLocalTime(
                                        addr.latestReceivedAt,
                                      )}
                                      className="shrink-0 tabular-nums"
                                    >
                                      · {formatSmartLocalTime(addr.latestReceivedAt)}
                                    </span>
                                  )}
                                </>
                              ) : (
                                <span>
                                  {`创建于 ${
                                    formatSmartLocalTime(addr.createdAt) ||
                                    addr.createdAt ||
                                    "刚刚"
                                  } · 暂未来信`}
                                </span>
                              )}
                            </div>
                          </div>

                          {/* 右侧：最新验证码一键复制胶囊 + 查看邮件 + 单号刷新 + 删除 */}
                          <div className="flex items-center gap-1.5 shrink-0">
                            {addr.latestCode && (
                              <motion.button
                                type="button"
                                whileTap={{ scale: 0.94 }}
                                onClick={() =>
                                  copyTextWithFeedback(
                                    addr.latestCode,
                                    codeCopyKey,
                                    `⚡ 已复制验证码：${addr.latestCode}`,
                                    true,
                                  )
                                }
                                title="单击一键复制最新提取的验证码"
                                className={`inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 font-mono text-xs font-extrabold transition cursor-pointer ${
                                  isCodeCopied
                                    ? "border-emerald-500/45 bg-emerald-500/20 text-emerald-700 dark:text-emerald-200"
                                    : "border-emerald-500/30 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/20"
                                }`}
                              >
                                <span data-no-i18n="true">{addr.latestCode}</span>
                                {isCodeCopied ? (
                                  <Check className="h-3 w-3 stroke-[2.75]" />
                                ) : (
                                  <Copy className="h-3 w-3 opacity-80" />
                                )}
                              </motion.button>
                            )}

                            {onJumpToAccountInWorkspace && (
                              <button
                                type="button"
                                onClick={() =>
                                  onJumpToAccountInWorkspace(
                                    addr.maildeskAccountId,
                                    addr.email,
                                  )
                                }
                                title="跳转到主工作区选中该虚拟账号阅读完整 HTML 邮件"
                                className="md-active-pill md-text-accent inline-flex items-center gap-1 rounded-xl border px-2.5 py-1 text-[11.5px] font-bold hover:opacity-88 transition cursor-pointer whitespace-nowrap"
                              >
                                <Mail className="h-3 w-3 shrink-0" />
                                <span>查看邮件</span>
                              </button>
                            )}

                            <button
                              type="button"
                              disabled={isSyncingThis || syncingAll}
                              onClick={() => handleSyncOne(addr)}
                              title="单独刷新同步此临时子号的新来信"
                              className="rounded-xl border border-slate-200/80 dark:border-white/10 bg-white dark:bg-white/[0.04] p-1.5 text-slate-500 dark:text-slate-300 hover:text-[var(--md-accent)] hover:bg-slate-50 dark:hover:bg-white/10 disabled:opacity-45 transition cursor-pointer"
                            >
                              <RefreshCw
                                className={`h-3.5 w-3.5 ${
                                  isSyncingThis ? "animate-spin text-[var(--md-accent)]" : ""
                                }`}
                              />
                            </button>

                            <button
                              type="button"
                              disabled={isDeletingThis}
                              onClick={() => handleDeleteAddress(addr)}
                              title="删除此临时邮箱"
                              className="rounded-xl border border-transparent p-1.5 text-slate-400 hover:border-rose-500/25 hover:bg-rose-500/10 hover:text-rose-500 disabled:opacity-45 transition cursor-pointer"
                            >
                              {isDeletingThis ? (
                                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                              ) : (
                                <Trash2 className="h-3.5 w-3.5" />
                              )}
                            </button>
                          </div>
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          </div>
        ) : (
          /* ======================== Worker 站点连接配置视图 ======================== */
          <div className="flex-1 min-h-0 overflow-y-auto p-5 space-y-4 text-xs">
            <div className="rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-50/70 dark:bg-white/[0.025] p-4 space-y-3.5">
              <div className="flex items-center gap-2">
                <Server className="h-4 w-4 text-orange-500 shrink-0" />
                <span className="font-extrabold text-slate-900 dark:text-white">
                  自建 Cloudflare Temp Email Worker 端点配置
                </span>
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
                <div className="sm:col-span-2 space-y-1">
                  <label className="block font-bold text-slate-700 dark:text-slate-200">
                    Worker 后端服务地址 (URL)
                  </label>
                  <input
                    value={workerUrlDraft}
                    onChange={(e) => setWorkerUrlDraft(e.target.value)}
                    placeholder="https://temp-mail-api.example.com"
                    className="md-input w-full rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-3 py-2 font-mono text-xs text-slate-900 dark:text-white"
                  />
                  <p className="text-[11px] text-slate-400">
                    填写自建开源 cloudflare_temp_email 部署的 Worker API 地址（填写网页前端同域反代地址亦可自动兼容）
                  </p>
                </div>

                <div className="space-y-1">
                  <label className="block font-bold text-slate-700 dark:text-slate-200">
                    默认建号域名
                  </label>
                  <input
                    value={defaultDomainDraft}
                    onChange={(e) => setDefaultDomainDraft(e.target.value)}
                    placeholder="保存并探测后自动填充，也可手动指定"
                    className="md-input w-full rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-3 py-2 font-mono text-xs text-slate-900 dark:text-white"
                  />
                </div>

                <div className="space-y-1">
                  <label className="block font-bold text-slate-700 dark:text-slate-200">
                    网络出口代理节点（可选）
                  </label>
                  <UiSelect
                    className="w-full"
                    value={proxyIdDraft != null ? String(proxyIdDraft) : ""}
                    onChange={(val) =>
                      setProxyIdDraft(val ? Number(val) : null)
                    }
                    options={[
                      { value: "", label: "本机网络直连（不走指定代理）" },
                      ...proxies.map((p) => ({
                        value: String(p.proxyId!),
                        label: `${p.name || `${p.host}:${p.port}`} (${p.proxyType.toUpperCase()})`,
                        dotColor: p.enabled ? "#10b981" : "#94a3b8",
                        noI18n: true,
                      })),
                    ]}
                  />
                </div>
              </div>

              {availableDomains.length > 0 && (
                <div className="space-y-1.5 pt-0.5">
                  <div className="text-[11px] font-bold text-slate-500 dark:text-slate-400">
                    {`已探测到的站点可用域名 (${availableDomains.length}) · 点击可设为默认域名`}
                  </div>
                  <div className="flex flex-wrap items-center gap-1.5">
                    {availableDomains.map((dom) => {
                      const isDef =
                        defaultDomainDraft.trim().toLowerCase() ===
                        dom.toLowerCase();
                      return (
                        <button
                          key={dom}
                          type="button"
                          onClick={() => setDefaultDomainDraft(dom)}
                          className={`inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 font-mono text-[11px] font-bold transition cursor-pointer ${
                            isDef
                              ? "border-orange-500/45 bg-orange-500/15 text-orange-700 dark:text-orange-300"
                              : "border-slate-200/85 dark:border-white/10 bg-white dark:bg-white/[0.04] text-slate-600 dark:text-slate-300 hover:border-orange-400/40"
                          }`}
                        >
                          <span data-no-i18n="true">@{dom}</span>
                          {isDef && <Check className="h-3 w-3 stroke-[2.75]" />}
                        </button>
                      );
                    })}
                  </div>
                </div>
              )}
            </div>

            {/* 私有鉴权密码配置（x-custom-auth & x-admin-auth） */}
            <div className="rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-50/70 dark:bg-white/[0.025] p-4 space-y-3.5">
              <div className="flex items-center gap-2">
                <ShieldCheck className="h-4 w-4 text-emerald-500 shrink-0" />
                <span className="font-extrabold text-slate-900 dark:text-white">
                  私有站点访问鉴权与前缀策略（可选）
                </span>
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3.5">
                {/* 私有站点访问密码 x-custom-auth */}
                <div className="space-y-1.5">
                  <div className="flex items-center justify-between gap-2">
                    <label className="font-bold text-slate-700 dark:text-slate-200">
                      私有站点访问密码 (x-custom-auth)
                    </label>
                    {snapshot?.config.hasSitePassword && !clearSitePassword && (
                      <span className="rounded-full border border-emerald-500/30 bg-emerald-500/10 px-2 py-0.5 text-[10px] font-bold text-emerald-700 dark:text-emerald-300">
                        已保存
                      </span>
                    )}
                  </div>
                  <div className="relative">
                    <input
                      type={showSitePassword ? "text" : "password"}
                      disabled={clearSitePassword}
                      value={sitePasswordDraft}
                      onChange={(e) => {
                        setSitePasswordDraft(e.target.value);
                        if (e.target.value.trim()) setClearSitePassword(false);
                      }}
                      placeholder={
                        clearSitePassword
                          ? "保存后将清除已保存的站点密码"
                          : snapshot?.config.hasSitePassword
                            ? "已加密保存（留空保持不变，输入新值覆盖）"
                            : "公开站点无需填写（对应 PASSWORDS）"
                      }
                      className={`md-input w-full rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] pl-3 pr-9 py-2 text-xs text-slate-900 dark:text-white ${
                        clearSitePassword ? "opacity-55" : ""
                      }`}
                    />
                    <button
                      type="button"
                      onClick={() => setShowSitePassword((v) => !v)}
                      title={showSitePassword ? "隐藏明文" : "查看明文"}
                      className="absolute right-2 top-1/2 -translate-y-1/2 rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/10 hover:text-slate-700 cursor-pointer"
                    >
                      {showSitePassword ? (
                        <EyeOff className="h-3.5 w-3.5" />
                      ) : (
                        <Eye className="h-3.5 w-3.5" />
                      )}
                    </button>
                  </div>
                  {snapshot?.config.hasSitePassword && (
                    <div
                      onClick={() => {
                        const next = !clearSitePassword;
                        setClearSitePassword(next);
                        if (next) setSitePasswordDraft("");
                      }}
                      className="flex items-center justify-between gap-2 rounded-xl border border-amber-500/25 bg-amber-500/[0.06] px-3 py-1.5 cursor-pointer select-none"
                    >
                      <span className="text-[11px] font-medium text-amber-800 dark:text-amber-300">
                        清除已保存的站点访问密码
                      </span>
                      <div onClick={(e) => e.stopPropagation()}>
                        <UiSwitch
                          size="sm"
                          checked={clearSitePassword}
                          onChange={(next) => {
                            setClearSitePassword(next);
                            if (next) setSitePasswordDraft("");
                          }}
                        />
                      </div>
                    </div>
                  )}
                </div>

                {/* 管理员密码 x-admin-auth */}
                <div className="space-y-1.5">
                  <div className="flex items-center justify-between gap-2">
                    <label className="font-bold text-slate-700 dark:text-slate-200">
                      管理员建号密码 (x-admin-auth)
                    </label>
                    {snapshot?.config.hasAdminPassword && !clearAdminPassword && (
                      <span className="rounded-full border border-emerald-500/30 bg-emerald-500/10 px-2 py-0.5 text-[10px] font-bold text-emerald-700 dark:text-emerald-300">
                        已保存
                      </span>
                    )}
                  </div>
                  <div className="relative">
                    <input
                      type={showAdminPassword ? "text" : "password"}
                      disabled={clearAdminPassword}
                      value={adminPasswordDraft}
                      onChange={(e) => {
                        setAdminPasswordDraft(e.target.value);
                        if (e.target.value.trim()) setClearAdminPassword(false);
                      }}
                      placeholder={
                        clearAdminPassword
                          ? "保存后将清除已保存的管理员密码"
                          : snapshot?.config.hasAdminPassword
                            ? "已加密保存（留空保持不变，输入新值覆盖）"
                            : "关闭公开建号的站点可填 ADMIN_PASSWORDS"
                      }
                      className={`md-input w-full rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] pl-3 pr-9 py-2 text-xs text-slate-900 dark:text-white ${
                        clearAdminPassword ? "opacity-55" : ""
                      }`}
                    />
                    <button
                      type="button"
                      onClick={() => setShowAdminPassword((v) => !v)}
                      title={showAdminPassword ? "隐藏明文" : "查看明文"}
                      className="absolute right-2 top-1/2 -translate-y-1/2 rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/10 hover:text-slate-700 cursor-pointer"
                    >
                      {showAdminPassword ? (
                        <EyeOff className="h-3.5 w-3.5" />
                      ) : (
                        <Eye className="h-3.5 w-3.5" />
                      )}
                    </button>
                  </div>
                  {snapshot?.config.hasAdminPassword && (
                    <div
                      onClick={() => {
                        const next = !clearAdminPassword;
                        setClearAdminPassword(next);
                        if (next) setAdminPasswordDraft("");
                      }}
                      className="flex items-center justify-between gap-2 rounded-xl border border-amber-500/25 bg-amber-500/[0.06] px-3 py-1.5 cursor-pointer select-none"
                    >
                      <span className="text-[11px] font-medium text-amber-800 dark:text-amber-300">
                        清除已保存的管理员密码
                      </span>
                      <div onClick={(e) => e.stopPropagation()}>
                        <UiSwitch
                          size="sm"
                          checked={clearAdminPassword}
                          onChange={(next) => {
                            setClearAdminPassword(next);
                            if (next) setAdminPasswordDraft("");
                          }}
                        />
                      </div>
                    </div>
                  )}
                </div>
              </div>

              {/* 默认域名前缀开关 */}
              <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 pt-1">
                <div
                  onClick={() => setEnablePrefixDraft((v) => !v)}
                  className="flex items-center justify-between gap-3 rounded-xl border border-slate-200/80 dark:border-white/10 bg-white dark:bg-white/[0.04] px-3.5 py-2 cursor-pointer select-none"
                >
                  <div className="min-w-0">
                    <div className="font-bold text-slate-800 dark:text-slate-100">
                      启用默认建号前缀
                    </div>
                    <div className="text-[11px] text-slate-400">
                      开启后批量产号自动预填下方前缀
                    </div>
                  </div>
                  <div onClick={(e) => e.stopPropagation()}>
                    <UiSwitch
                      checked={enablePrefixDraft}
                      onChange={setEnablePrefixDraft}
                    />
                  </div>
                </div>

                <div className="space-y-1">
                  <label className="block font-bold text-slate-700 dark:text-slate-200">
                    默认用户名前缀
                  </label>
                  <input
                    disabled={!enablePrefixDraft}
                    value={defaultPrefixDraft}
                    onChange={(e) => setDefaultPrefixDraft(e.target.value)}
                    placeholder="例如：vip / test（留空则纯随机生成）"
                    className="md-input w-full rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-3 py-2 font-mono text-xs text-slate-900 dark:text-white disabled:opacity-50"
                  />
                </div>
              </div>
            </div>

            {/* 配置页操作栏 */}
            <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
              <span className="text-[11px] text-slate-400">
                所有站点密码与临时邮箱 JWT 在本地均由硬件级 DPAPI + AES-256-GCM 加密保护
              </span>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  disabled={savingConfig || probingConfig}
                  onClick={() => handleSaveConfig(false)}
                  className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200/85 dark:border-white/12 bg-white dark:bg-white/[0.05] px-3.5 py-2 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/10 disabled:opacity-45 transition cursor-pointer"
                >
                  {savingConfig ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <SlidersHorizontal className="h-3.5 w-3.5" />
                  )}
                  <span>仅保存配置</span>
                </button>

                <motion.button
                  type="button"
                  whileTap={{ scale: 0.96 }}
                  disabled={savingConfig || probingConfig}
                  onClick={() => handleSaveConfig(true)}
                  className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-4 py-2 font-bold text-white shadow-2xs hover:opacity-92 disabled:opacity-50 transition cursor-pointer"
                >
                  {probingConfig ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Globe className="h-3.5 w-3.5" />
                  )}
                  <span>
                    {probingConfig ? "正在探测站点域名…" : "保存并探测域名"}
                  </span>
                </motion.button>
              </div>
            </div>
          </div>
        )}
      </div>
    </ModalShell>
  );
};
