import React, { useCallback, useEffect, useMemo, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { listen } from "@tauri-apps/api/event";
import { save } from "@tauri-apps/plugin-dialog";
import {
  AlertTriangle,
  ArrowLeft,
  Check,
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
import { useLocale } from "../i18n/core";
import {
  ICloudHmeAccountView,
  ICloudHmeAliasMailItem,
  ICloudHmeAliasView,
  ICloudHmeWorkspaceSnapshot,
  MailMessageDetail,
  ThemeId,
} from "../types";
import { IsolatedEmailFrame } from "./IsolatedEmailFrame";
import { ActionLinkChip, ModalShell, UiSelect, UiSwitch } from "./UiPrimitives";

export interface ICloudHmeModalProps {
  defaultHost?: string;
  defaultBatchCount?: number;
  themeId?: ThemeId;
  emailDarkAdapt?: boolean;
  onClose: () => void;
  onToast: (msg: string) => void;
  onJumpToAliasInWorkspace?: (
    maildeskAccountId: number | null,
    aliasEmail: string,
    targetMessageId?: number,
  ) => void;
}

type HmeSubTab = "aliases" | "accounts" | "scheduler";

export const ICloudHmeModal: React.FC<ICloudHmeModalProps> = ({
  defaultHost = "icloud.com",
  defaultBatchCount = 3,
  themeId = "snow",
  emailDarkAdapt = false,
  onClose,
  onToast,
  onJumpToAliasInWorkspace,
}) => {
  useLocale();
  const [subTab, setSubTab] = useState<HmeSubTab>("aliases");
  const [snapshot, setSnapshot] = useState<ICloudHmeWorkspaceSnapshot | null>(
    null,
  );
  const [loading, setLoading] = useState(true);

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
  const [renamingAccId, setRenamingAccId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  const [bindingAccId, setBindingAccId] = useState<string | null>(null);
  const [bindEmailDraft, setBindEmailDraft] = useState("");
  const [bindAppPwdDraft, setBindAppPwdDraft] = useState("");
  const [bindBusy, setBindBusy] = useState(false);

  // 别名创建与列表筛选状态
  const [createTargetAcc, setCreateTargetAcc] = useState<string>("__all__");
  const [createCount, setCreateCount] = useState<number>(
    Math.max(1, Math.min(20, Number(defaultBatchCount) || 3)),
  );
  const [createLabel, setCreateLabel] = useState("");
  const [creatingBatch, setCreatingBatch] = useState(false);
  const [lastCreatedEmails, setLastCreatedEmails] = useState<string[]>([]);

  const [searchQuery, setSearchQuery] = useState("");
  const [filterAccId, setFilterAccId] = useState<string>("__all__");
  const [filterStatus, setFilterStatus] = useState<string>("all");
  const [syncingAll, setSyncingAll] = useState(false);
  const [busyAliasKey, setBusyAliasKey] = useState<string | null>(null);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  // 单个别名收件抽屉 + 完整 HTML 邮件阅读器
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

  // 定时自动产号配置草稿
  const [schedEnabled, setSchedEnabled] = useState(false);
  const [schedInterval, setSchedInterval] = useState(65);
  const [schedCount, setSchedCount] = useState(4);
  const [schedPrefix, setSchedPrefix] = useState("");
  const [savingSched, setSavingSched] = useState(false);
  const [runningRoundNow, setRunningRoundNow] = useState(false);

  const applySnapshot = useCallback((next: ICloudHmeWorkspaceSnapshot) => {
    setSnapshot(next);
    setSchedEnabled(next.scheduler.config.enabled);
    setSchedInterval(next.scheduler.config.intervalMinutes || 65);
    setSchedCount(next.scheduler.config.countPerAccount || 4);
    setSchedPrefix(next.scheduler.config.labelPrefix || "");
  }, []);

  const reloadWorkspace = useCallback(async () => {
    try {
      const snap = await api.getICloudHmeWorkspace();
      applySnapshot(snap);
      if (snap.accounts.length === 0) {
        setSubTab((prev) => (prev === "aliases" ? "accounts" : prev));
      }
    } catch (err) {
      onToast(`读取 iCloud HME 状态失败：${String(err)}`);
    } finally {
      setLoading(false);
    }
  }, [applySnapshot, onToast]);

  useEffect(() => {
    reloadWorkspace();
    let unlisten: (() => void) | undefined;
    listen("icloud-hme-updated", () => {
      api.getICloudHmeWorkspace().then(applySnapshot).catch(() => {});
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
    };
  }, [applySnapshot, reloadWorkspace]);

  const copyText = useCallback(
    async (text: string, key: string, toastText?: string) => {
      try {
        await api.writeClipboardText(text, false);
        setCopiedKey(key);
        onToast(toastText || `已复制：${text}`);
        window.setTimeout(() => {
          setCopiedKey((cur) => (cur === key ? null : cur));
        }, 1400);
      } catch {
        // ignore
      }
    },
    [onToast],
  );

  // 弹窗登录 / 一键续期
  const handleWebviewLogin = async (targetAcc?: ICloudHmeAccountView) => {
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
      const msg = String(err);
      if (!msg.includes("已关闭 iCloud 登录窗口")) {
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
      onToast(`Cookie 校验失败：${String(err)}`);
    } finally {
      setManualSubmitting(false);
    }
  };

  const handleValidateAccount = async (acc: ICloudHmeAccountView) => {
    setValidatingAccId(acc.id);
    try {
      const next = await api.validateICloudHmeAccount(acc.id);
      applySnapshot(next);
      onToast(
        `会话有效：${acc.realEmail}（共 ${next.accounts.find((a) => a.id === acc.id)?.aliasTotal ?? acc.aliasTotal} 个别名）`,
      );
    } catch (err) {
      await reloadWorkspace();
      onToast(`${acc.name}：${String(err)}`);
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
      onToast(`改名失败：${String(err)}`);
    }
  };

  const handleRemoveAccount = async (acc: ICloudHmeAccountView) => {
    try {
      const next = await api.removeICloudHmeAccount(acc.id);
      applySnapshot(next);
      onToast(`已从插件面板移除账号 ${acc.name}（不影响云端已有别名）`);
    } catch (err) {
      onToast(`移除失败：${String(err)}`);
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
      onToast(String(err));
    } finally {
      setBindBusy(false);
    }
  };

  const handleCreateBatch = async () => {
    const accounts = snapshot?.accounts || [];
    const activeAccounts = accounts.filter((a) => a.status === "active");
    if (activeAccounts.length === 0) {
      onToast("当前没有会话正常的 iCloud+ 账号，请先添加或一键续期");
      setSubTab("accounts");
      return;
    }
    const targetIds =
      createTargetAcc === "__all__" ? [] : [createTargetAcc];
    setCreatingBatch(true);
    setLastCreatedEmails([]);
    try {
      const res = await api.createICloudHmeAliasesBatch(
        targetIds,
        Math.max(1, Math.min(20, createCount)),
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
          `成功创建 ${created.length} 个 @icloud.com 隐藏邮件别名${
            res.hitLimit ? "（已达本小时 Apple 配额上限）" : ""
          }`,
        );
      } else {
        const firstErr = res.items.find((i) => !i.ok)?.error || "创建未成功";
        onToast(`创建未成功：${firstErr}`);
      }
    } catch (err) {
      onToast(`创建别名失败：${String(err)}`);
    } finally {
      setCreatingBatch(false);
    }
  };

  const handleSyncAllCloud = async () => {
    setSyncingAll(true);
    try {
      const next = await api.syncAllICloudHmeAliases();
      applySnapshot(next);
      onToast(`云端完整别名同步完成（共 ${next.aliases.length} 个隐私别名）`);
    } catch (err) {
      await reloadWorkspace();
      onToast(`云端同步异常：${String(err)}`);
    } finally {
      setSyncingAll(false);
    }
  };

  const handleToggleAliasActive = async (alias: ICloudHmeAliasView) => {
    const key = `${alias.accountId}:${alias.email}`;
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
      onToast(`操作失败：${String(err)}`);
    } finally {
      setBusyAliasKey(null);
    }
  };

  const handleDeleteAlias = async (alias: ICloudHmeAliasView) => {
    const key = `del:${alias.accountId}:${alias.email}`;
    setBusyAliasKey(key);
    try {
      const next = await api.deleteICloudHmeAlias(
        alias.accountId,
        alias.anonymousId,
        alias.email,
      );
      applySnapshot(next);
      if (inspectingAlias?.email === alias.email) {
        setInspectingAlias(null);
      }
      onToast(`已彻底删除隐藏邮件别名：${alias.email}`);
    } catch (err) {
      onToast(`删除失败：${String(err)}`);
    } finally {
      setBusyAliasKey(null);
    }
  };

  const handleRefreshCloudMails = async (
    targetAccId: string | null = null,
    silentIfZero: boolean = false,
  ) => {
    setRefreshingCloudMail(true);
    try {
      const [inserted, next] = await api.refreshICloudHmeMails(targetAccId);
      applySnapshot(next);
      if (inspectingAlias) {
        const freshList = await api.listICloudHmeAliasMessages(
          inspectingAlias.email,
          40,
        );
        setAliasMessages(freshList);
      }
      if (!silentIfZero || inserted > 0) {
        onToast(
          inserted > 0
            ? `已从 iCloud 免密拉取最新邮件：新增 ${inserted} 封`
            : "已同步 iCloud 云端收件箱（当前无新邮件）",
        );
      }
    } catch (err) {
      onToast(`拉取 iCloud 邮件失败：${String(err)}`);
    } finally {
      setRefreshingCloudMail(false);
    }
  };

  const handleOpenMessageDetail = async (item: ICloudHmeAliasMailItem) => {
    setLoadingDetail(true);
    try {
      const detail = await api.getMessageDetail(item.messageId, true);
      setViewingDetail(detail);
      if (!item.isRead) {
        api.setMessageRead(item.messageId, true).catch(() => {});
        setAliasMessages((prev) =>
          prev.map((m) =>
            m.messageId === item.messageId ? { ...m, isRead: true } : m,
          ),
        );
      }
    } catch (err) {
      onToast(`打开邮件正文失败：${String(err)}`);
    } finally {
      setLoadingDetail(false);
    }
  };

  const handleInspectAliasMail = async (alias: ICloudHmeAliasView) => {
    setInspectingAlias(alias);
    setViewingDetail(null);
    setLoadingAliasMail(true);
    try {
      let list = await api.listICloudHmeAliasMessages(alias.email, 40);
      setAliasMessages(list);
      // 若本地尚无该别名邮件，自动触发一次 iCloud Webmail 免密云端拉信
      if (list.length === 0) {
        setRefreshingCloudMail(true);
        try {
          const [, next] = await api.refreshICloudHmeMails(alias.accountId);
          applySnapshot(next);
          list = await api.listICloudHmeAliasMessages(alias.email, 40);
          setAliasMessages(list);
        } catch {
          // ignore silent background probe
        } finally {
          setRefreshingCloudMail(false);
        }
      }
    } catch (err) {
      onToast(`读取别名邮件失败：${String(err)}`);
    } finally {
      setLoadingAliasMail(false);
    }
  };

  const handleExportAliases = async (fmt: "txt" | "csv" | "json") => {
    try {
      const extMap = {
        txt: { name: "纯文本邮箱列表", extensions: ["txt"] },
        csv: { name: "Excel CSV 表格", extensions: ["csv"] },
        json: { name: "JSON 结构化数据", extensions: ["json"] },
      };
      const targetPath = await save({
        title: "导出 iCloud 隐藏邮件别名",
        defaultPath: `icloud-hme-aliases.${fmt}`,
        filters: [extMap[fmt]],
      });
      if (!targetPath) return;
      const count = await api.exportICloudHmeAliasesFile(
        targetPath,
        fmt,
        filterStatus === "active",
        filterAccId === "__all__" ? null : filterAccId,
      );
      onToast(`已导出 ${count} 个隐藏邮件别名至 ${targetPath}`);
    } catch (err) {
      onToast(`导出失败：${String(err)}`);
    }
  };

  const handleSaveScheduler = async (nextEnabled?: boolean) => {
    const enabledVal =
      typeof nextEnabled === "boolean" ? nextEnabled : schedEnabled;
    setSavingSched(true);
    try {
      const next = await api.configureICloudHmeScheduler({
        enabled: enabledVal,
        intervalMinutes: Math.max(5, Math.min(1440, schedInterval || 65)),
        countPerAccount: Math.max(1, Math.min(10, schedCount || 4)),
        labelPrefix: schedPrefix.trim(),
      });
      applySnapshot(next);
      onToast(
        enabledVal
          ? "后台定时自动产号调度器已启动"
          : "已保存并停止定时自动产号调度器",
      );
    } catch (err) {
      onToast(`配置调度器失败：${String(err)}`);
    } finally {
      setSavingSched(false);
    }
  };

  const handleRunSchedulerRoundNow = async () => {
    setRunningRoundNow(true);
    try {
      const res = await api.runICloudHmeSchedulerRoundNow();
      applySnapshot(res.snapshot);
      onToast(
        `单轮自动产号执行完毕：成功创建 ${res.createdCount} 个别名${
          res.hitLimit ? "（触发配额保护）" : ""
        }`,
      );
    } catch (err) {
      onToast(`执行单轮产号失败：${String(err)}`);
    } finally {
      setRunningRoundNow(false);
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

  const accountSelectOptions = useMemo(
    () => [
      { value: "__all__", label: "全部正常账号 (自动跨号轮询)" },
      ...accounts
        .filter((a) => a.status === "active")
        .map((a) => ({
          value: a.id,
          label: `${a.name} (${a.aliasActive} 活跃)`,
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
      })),
    ],
    [accounts],
  );

  return (
    <ModalShell onClose={onClose} maxWidthClass="max-w-5xl">
      {/* 顶部标题栏 + 关键指标胶囊 + 子视图切换 */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200/75 dark:border-white/[0.08] px-5 py-3.5">
        <div className="flex items-center gap-3 min-w-0">
          <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-2xl bg-sky-500/12 text-sky-600 dark:text-sky-400">
            <Cloud className="h-5 w-5" />
          </div>
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <h3 className="truncate text-sm font-extrabold text-slate-900 dark:text-white">
                iCloud 隐藏邮件别名 (Hide My Email) 工作台
              </h3>
              <span className="rounded-full bg-sky-500/12 px-2 py-0.5 text-[10.5px] font-bold text-sky-600 dark:text-sky-300">
                原生 DPAPI 加密
              </span>
              {snapshot?.scheduler.running && (
                <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/14 px-2 py-0.5 text-[10.5px] font-bold text-emerald-600 dark:text-emerald-300">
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
                  onClick={() => setSubTab(tab.id)}
                  className={`relative rounded-lg px-3 py-1.5 font-bold transition cursor-pointer ${
                    active
                      ? "bg-white dark:bg-white/12 text-slate-900 dark:text-white shadow-2xs"
                      : "text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
                  }`}
                >
                  {tab.label}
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
        ) : subTab === "aliases" ? (
          <div className="space-y-4">
            {/* 一键创建 / 跨账号批量创建工具卡 */}
            <div className="rounded-2xl border border-sky-500/25 bg-gradient-to-br from-sky-500/[0.06] via-transparent to-indigo-500/[0.05] p-4 space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <Sparkles className="h-4 w-4 text-sky-500" />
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
                        onClick={() => setCreateCount(n)}
                        className={`rounded-xl border px-2.5 py-1.5 font-bold transition cursor-pointer ${
                          createCount === n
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
                      value={createCount}
                      onChange={(e) =>
                        setCreateCount(
                          Math.max(1, Math.min(20, Number(e.target.value) || 1)),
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
                        <span>{em}</span>
                        <Copy className="h-3 w-3" />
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

            {/* 隐藏别名列表 + 右侧/内联别名收件详情抽屉 */}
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
              <div className="grid grid-cols-1 lg:grid-cols-12 gap-3.5">
                <div
                  className={
                    inspectingAlias
                      ? viewingDetail
                        ? "lg:col-span-5"
                        : "lg:col-span-7"
                      : "lg:col-span-12"
                  }
                >
                  <div className="max-h-[45vh] overflow-y-auto rounded-2xl border border-slate-200/80 dark:border-white/10 divide-y divide-slate-100 dark:divide-white/[0.06]">
                    {filteredAliases.map((alias) => {
                      const rowKey = `${alias.accountId}:${alias.email}`;
                      const isToggling = busyAliasKey === rowKey;
                      const isDeleting = busyAliasKey === `del:${rowKey}`;
                      const isSelected = inspectingAlias?.email === alias.email;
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
                                  alias.active ? "活跃转发中" : "已暂停转发"
                                }
                              />
                              <span className="font-mono text-[12.5px] font-bold text-slate-900 dark:text-white select-all">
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
                                <span className="truncate max-w-[170px] rounded-md bg-slate-100 dark:bg-white/[0.07] px-1.5 py-0.5 text-[10.5px] font-medium text-slate-600 dark:text-slate-300">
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
                                  <span>{alias.latestCode}</span>
                                  {copiedKey === `code:${rowKey}` ? (
                                    <Check className="h-3 w-3" />
                                  ) : (
                                    <Copy className="h-3 w-3" />
                                  )}
                                </button>
                              )}
                            </div>

                            <div className="flex flex-wrap items-center gap-2 text-[11px] text-slate-400">
                              <span>{`主号：${alias.accountName}`}</span>
                              {alias.createdAt && (
                                <>
                                  <span>·</span>
                                  <span>{alias.createdAt}</span>
                                </>
                              )}
                              {alias.latestSubject && (
                                <>
                                  <span>·</span>
                                  <span className="truncate max-w-[240px] text-slate-500 dark:text-slate-300">
                                    {`最新邮件：${alias.latestSubject}`}
                                  </span>
                                </>
                              )}
                            </div>
                          </div>

                          <div className="flex items-center gap-1.5 shrink-0">
                            <button
                              type="button"
                              onClick={() => handleInspectAliasMail(alias)}
                              className={`inline-flex items-center gap-1 rounded-xl border px-2.5 py-1 font-semibold transition cursor-pointer ${
                                alias.mailCount > 0
                                  ? "border-sky-500/35 bg-sky-500/10 text-sky-700 dark:text-sky-300"
                                  : "border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.04] text-slate-500 dark:text-slate-400"
                              }`}
                            >
                              <Inbox className="h-3.5 w-3.5" />
                              <span>{`收件 ${alias.mailCount}`}</span>
                            </button>

                            {onJumpToAliasInWorkspace &&
                              alias.mailCount > 0 && (
                                <button
                                  type="button"
                                  onClick={() => {
                                    onJumpToAliasInWorkspace(
                                      ownerAcc?.boundMaildeskAccountId ?? null,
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
                              disabled={isToggling || isDeleting}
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
                              disabled={isDeleting || isToggling}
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
                  </div>
                </div>

                {/* 右侧内联：当前选中隐藏别名的收件箱明细 + 内置 HTML 完整邮件阅读器 */}
                {inspectingAlias && (
                  <div
                    className={`${
                      viewingDetail ? "lg:col-span-7" : "lg:col-span-5"
                    } flex flex-col rounded-2xl border border-slate-200/85 dark:border-white/10 bg-slate-50/75 dark:bg-white/[0.025] overflow-hidden max-h-[52vh]`}
                  >
                    <div className="flex items-center justify-between gap-2 border-b border-slate-200/75 dark:border-white/[0.08] px-3.5 py-2.5">
                      <div className="flex items-center gap-2 min-w-0">
                        {viewingDetail && (
                          <button
                            type="button"
                            onClick={() => setViewingDetail(null)}
                            className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.06] px-2 py-1 text-[11px] font-bold text-slate-700 dark:text-slate-200 hover:bg-slate-100 cursor-pointer shrink-0"
                          >
                            <ArrowLeft className="h-3 w-3" />
                            <span>返回列表</span>
                          </button>
                        )}
                        <div className="min-w-0">
                          <div className="truncate font-mono text-xs font-extrabold text-slate-900 dark:text-white">
                            {inspectingAlias.email}
                          </div>
                          <div className="text-[10.5px] text-slate-400">
                            {viewingDetail
                              ? viewingDetail.summary.subject || "(无主题)"
                              : `别名专属收件记录 (${aliasMessages.length})`}
                          </div>
                        </div>
                      </div>
                      <div className="flex items-center gap-1 shrink-0">
                        <button
                          type="button"
                          disabled={refreshingCloudMail}
                          onClick={() =>
                            handleRefreshCloudMails(inspectingAlias.accountId)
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
                      <div className="flex flex-1 items-center justify-center py-12 text-slate-400 gap-2">
                        <Loader2 className="h-4 w-4 animate-spin" />
                        <span>正在加载完整邮件正文...</span>
                      </div>
                    ) : viewingDetail ? (
                      <div className="flex flex-1 flex-col overflow-hidden bg-white dark:bg-[#0d111b]">
                        <div className="border-b border-slate-200/75 dark:border-white/[0.08] px-3.5 py-2.5 space-y-1.5">
                          <div className="text-xs font-extrabold text-slate-900 dark:text-white leading-snug">
                            {viewingDetail.summary.subject || "(无主题)"}
                          </div>
                          <div className="flex flex-wrap items-center justify-between gap-2 text-[10.5px] text-slate-500 dark:text-slate-400">
                            <span className="truncate">
                              {viewingDetail.summary.senderDisplay ||
                                viewingDetail.summary.sender}
                            </span>
                            <span className="font-mono shrink-0">
                              {(viewingDetail.summary.receivedAt || "")
                                .slice(0, 16)
                                .replace("T", " ")}
                            </span>
                          </div>
                          {(viewingDetail.summary.matchedValues.length > 0 ||
                            (viewingDetail.summary.actionLinks?.length ?? 0) >
                              0) && (
                            <div className="flex flex-wrap items-center gap-1.5 pt-1">
                              {viewingDetail.summary.matchedValues.map((c) => (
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
                                  <span>{c}</span>
                                  <Copy className="h-3 w-3" />
                                </button>
                              ))}
                              {(viewingDetail.summary.actionLinks || [])
                                .slice(0, 3)
                                .map((url, idx) => (
                                  <ActionLinkChip
                                    key={`${url}-${idx}`}
                                    url={url}
                                    compact
                                    onOpenExternal={(u) =>
                                      api.openExternalUrl(u).catch(() => {})
                                    }
                                    onCopied={() =>
                                      onToast("已复制验证链接")
                                    }
                                  />
                                ))}
                            </div>
                          )}
                        </div>
                        <div className="flex-1 min-h-[240px] overflow-y-auto p-3">
                          <IsolatedEmailFrame
                            messageKey={viewingDetail.summary.messageId}
                            html={viewingDetail.sanitizedWebHtml}
                            plainText={viewingDetail.textBody}
                            usesHtml={viewingDetail.usesHtml}
                            darkAdapt={emailDarkAdapt}
                            themeId={themeId}
                            matchedCodes={viewingDetail.summary.matchedValues}
                            onExternalLink={(url) =>
                              api.openExternalUrl(url).catch(() => {})
                            }
                            onNotify={onToast}
                          />
                        </div>
                      </div>
                    ) : (
                      <div className="flex-1 overflow-y-auto p-3 space-y-2">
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
                                  <div className="truncate font-bold text-slate-800 dark:text-slate-100 group-hover:text-sky-600 dark:group-hover:text-sky-300 leading-snug">
                                    {m.subject || "(无主题)"}
                                  </div>
                                </div>
                                <span className="shrink-0 font-mono text-[10px] text-slate-400">
                                  {m.receivedAt.slice(0, 16).replace("T", " ")}
                                </span>
                              </div>
                              <div className="truncate text-[10.5px] text-slate-400">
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
                                      <span>{c}</span>
                                      <Copy className="h-3 w-3" />
                                    </button>
                                  ))}
                                </div>
                              )}
                              {m.preview && (
                                <p className="line-clamp-2 text-[11px] text-slate-500 dark:text-slate-300 leading-relaxed">
                                  {m.preview}
                                </p>
                              )}
                            </div>
                          ))
                        )}
                      </div>
                    )}
                  </div>
                )}
              </div>
            )}
          </div>
        ) : subTab === "accounts" ? (
          /* iCloud+ 账号管理与一键弹窗抓包/续期页 */
          <div className="space-y-4">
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
                    disabled={loginBusyId !== null}
                    onClick={() => handleWebviewLogin()}
                    className="md-accent-gradient flex w-full items-center justify-center gap-1.5 rounded-xl px-4 py-2 font-bold text-white shadow-2xs hover:opacity-92 disabled:opacity-55 transition cursor-pointer"
                  >
                    {loginBusyId === "__new__" ? (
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
                          onChange={(e) => setManualCookieText(e.target.value)}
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
                                    if (e.key === "Enter")
                                      handleSaveRename(acc.id);
                                    if (e.key === "Escape")
                                      setRenamingAccId(null);
                                  }}
                                  autoFocus
                                  className="w-full rounded-lg border border-sky-500 bg-white dark:bg-black/40 px-2 py-0.5 text-xs font-bold text-slate-900 dark:text-white outline-none"
                                />
                                <button
                                  type="button"
                                  onClick={() => handleSaveRename(acc.id)}
                                  className="rounded-lg bg-sky-600 px-2 py-1 text-[11px] font-bold text-white cursor-pointer"
                                >
                                  保存
                                </button>
                              </div>
                            ) : (
                              <div className="flex items-center gap-1.5">
                                <span className="truncate text-sm font-extrabold text-slate-900 dark:text-white">
                                  {acc.name}
                                </span>
                                <button
                                  type="button"
                                  onClick={() => {
                                    setRenamingAccId(acc.id);
                                    setRenameDraft(acc.name);
                                  }}
                                  title="修改账号显示名称"
                                  className="rounded p-0.5 text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 cursor-pointer"
                                >
                                  <Edit3 className="h-3.5 w-3.5" />
                                </button>
                                <span className="rounded-md bg-slate-100 dark:bg-white/[0.07] px-1.5 py-0.5 text-[10px] font-semibold text-slate-500 dark:text-slate-300">
                                  {acc.host === "icloud.com.cn"
                                    ? "中国区"
                                    : "全球区"}
                                </span>
                              </div>
                            )}

                            <div className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 font-mono text-[11.5px] text-slate-500 dark:text-slate-400">
                              <span>{acc.realEmail}</span>
                              {acc.icloudEmail &&
                                acc.icloudEmail.toLowerCase() !==
                                  acc.realEmail.toLowerCase() && (
                                  <span className="text-sky-600 dark:text-sky-400">
                                    · {acc.icloudEmail}
                                  </span>
                                )}
                              {acc.forwardToEmail && (
                                <span className="text-emerald-600 dark:text-emerald-400">
                                  → {acc.forwardToEmail}
                                </span>
                              )}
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
                            {acc.friendlyError}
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
                                type="email"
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
                                  api
                                    .openExternalUrl(
                                      "https://account.apple.com/account/manage",
                                    )
                                    .catch(() => {})
                                }
                                className="text-[10.5px] text-sky-600 dark:text-sky-400 hover:underline cursor-pointer"
                              >
                                去 Apple 官网生成 App 专用密码 ↗
                              </button>
                              <div className="flex items-center gap-1.5">
                                <button
                                  type="button"
                                  onClick={() => setBindingAccId(null)}
                                  className="rounded-lg px-2.5 py-1 text-[11px] text-slate-500 hover:bg-slate-200/50 cursor-pointer"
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
                            disabled={loginBusyId !== null}
                            onClick={() => handleWebviewLogin(acc)}
                            className={`inline-flex items-center gap-1.5 rounded-xl px-3 py-1 font-bold transition cursor-pointer ${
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
                            disabled={isValidating}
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
                          onClick={() => handleRemoveAccount(acc)}
                          className="inline-flex items-center gap-1 rounded-xl px-2 py-1 font-medium text-slate-400 hover:bg-rose-500/10 hover:text-rose-500 transition cursor-pointer"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                          <span>移除</span>
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        ) : (
          /* 后台定时自动产号调度器（原生替代 scheduler.py --daemon，完美支持 Windows 托盘后台） */
          <div className="space-y-4">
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
                    value={schedInterval}
                    onChange={(e) =>
                      setSchedInterval(
                        Math.max(5, Math.min(1440, Number(e.target.value) || 65)),
                      )
                    }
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
                    value={schedCount}
                    onChange={(e) =>
                      setSchedCount(
                        Math.max(1, Math.min(10, Number(e.target.value) || 4)),
                      )
                    }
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
                    onChange={(e) => setSchedPrefix(e.target.value)}
                    placeholder="如 AutoPool"
                    className="w-full rounded-xl border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.04] px-3 py-1.5 text-slate-800 dark:text-slate-100 outline-none focus:border-sky-500"
                  />
                </div>

                <div className="md:col-span-3 flex items-center gap-2">
                  <button
                    type="button"
                    disabled={savingSched}
                    onClick={() => handleSaveScheduler()}
                    className="flex-1 rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.06] px-3 py-1.5 font-bold text-slate-800 dark:text-slate-100 hover:bg-slate-100 transition cursor-pointer"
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
                  <div className="text-[10.5px] text-slate-400">当前状态</div>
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
                  <div className="mt-0.5 font-mono font-bold text-slate-800 dark:text-slate-100">
                    {snapshot?.scheduler.nextRoundAt || "—"}
                  </div>
                </div>
                <div className="rounded-xl border border-slate-200/75 dark:border-white/10 bg-white dark:bg-white/[0.03] px-3 py-2">
                  <div className="text-[10.5px] text-slate-400">上一轮摘要</div>
                  <div className="mt-0.5 truncate font-semibold text-slate-700 dark:text-slate-200">
                    {snapshot?.scheduler.lastRoundSummary || "尚未执行"}
                  </div>
                </div>
              </div>
            </div>

            {/* 实时操作与产号日志控制台 */}
            <div className="space-y-1.5">
              <span className="font-bold text-slate-600 dark:text-slate-300">
                iCloud HME 实时运行日志
              </span>
              <pre className="max-h-52 overflow-y-auto rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-900/[0.03] dark:bg-black/35 p-3.5 font-mono text-[11px] leading-relaxed text-slate-700 dark:text-slate-300">
                {snapshot?.scheduler.recentLogs &&
                snapshot.scheduler.recentLogs.length > 0
                  ? snapshot.scheduler.recentLogs.join("\n")
                  : "暂无运行日志"}
              </pre>
            </div>
          </div>
        )}
      </div>
    </ModalShell>
  );
};
