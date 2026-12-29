import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, LayoutGroup, motion } from "framer-motion";
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  Eye,
  EyeOff,
  Forward,
  Inbox,
  KeyRound,
  Lock,
  MailPlus,
  Play,
  Plus,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Trash2,
  Unlock,
  UserCheck,
  X,
} from "lucide-react";
import { api } from "../api";
import { useLocale } from "../i18n/core";
import {
  isOutlookFamilyAccount,
  isReadOnlyVirtualAccount,
  type EmailAccount,
  type EnterpriseSettings,
  type OutlookAssistantTab,
  type OutlookRulesSnapshot,
} from "../types";
import {
  AvatarBadge,
  ModalShell,
  ProviderBadge,
  SPRING_FAST,
  UiSelect,
  UiSwitch,
  useDialog,
  useIsModalWarmup,
} from "./UiPrimitives";

export { isOutlookFamilyAccount, type OutlookAssistantTab };

function generateRandomStrongPassword(): string {
  const upper = "ABCDEFGHJKLMNPQRSTUVWXYZ";
  const lower = "abcdefghijkmnopqrstuvwxyz";
  const nums = "23456789";
  const syms = "!@#%^*_+-=";
  const pick = (s: string) => s[Math.floor(Math.random() * s.length)];
  let out = pick(upper) + pick(lower) + pick(nums) + pick(syms);
  const all = upper + lower + nums;
  for (let i = 0; i < 10; i++) out += pick(all);
  return out;
}

export const OutlookAssistantModal: React.FC<{
  targetAccounts: EmailAccount[];
  allAccounts: EmailAccount[];
  initialTab?: OutlookAssistantTab;
  enterpriseSettings: EnterpriseSettings | null;
  onEnterpriseSettingsChanged?: (next: EnterpriseSettings) => void;
  onClose: () => void;
  onReloadAccounts: () => void;
  onToast: (msg: string) => void;
}> = ({
  targetAccounts,
  allAccounts,
  initialTab = "rescue_oauth",
  enterpriseSettings,
  onEnterpriseSettingsChanged,
  onClose,
  onReloadAccounts,
  onToast,
}) => {
  const dialog = useDialog();
  const isWarmup = useIsModalWarmup();
  useLocale();

  const outlookTargets = useMemo(() => {
    const liveMap = new Map<number, EmailAccount>();
    for (const acc of allAccounts) {
      if (acc.accountId != null) {
        liveMap.set(acc.accountId, acc);
      }
    }
    const nonHme = targetAccounts
      .filter((a) => a.accountId != null)
      .map((a) => liveMap.get(a.accountId!) ?? a)
      .filter((a) => !isReadOnlyVirtualAccount(a));
    const filtered = nonHme.filter(isOutlookFamilyAccount);
    if (filtered.length > 0) return filtered;
    return targetAccounts.length === 1 ? nonHme : [];
  }, [targetAccounts, allAccounts]);

  const [activeAccountId, setActiveAccountId] = useState<number>(
    outlookTargets[0]?.accountId ?? 0,
  );
  const [activeTab, setActiveTab] = useState<OutlookAssistantTab>(initialTab);

  const activeAccount = useMemo(
    () =>
      outlookTargets.find((a) => a.accountId === activeAccountId) ??
      outlookTargets[0] ??
      null,
    [outlookTargets, activeAccountId],
  );

  // ==================== Tab 1: 隔离授权 & 垃圾箱捞信 ====================
  const [oauthBusy, setOauthBusy] = useState(false);
  const [batchOauthIdx, setBatchOauthIdx] = useState<number | null>(null);
  const [rescuingBusy, setRescuingBusy] = useState(false);
  const [savingAutoRescue, setSavingAutoRescue] = useState(false);

  const autoRescueEnabled = Boolean(enterpriseSettings?.rescueJunkToInbox);

  const handleToggleAutoRescue = async (nextVal: boolean) => {
    if (!enterpriseSettings || savingAutoRescue) return;
    setSavingAutoRescue(true);
    try {
      const [curEnt, curUi] = await api.getAllSettings();
      const updatedEnt: EnterpriseSettings = {
        ...curEnt,
        rescueJunkToInbox: nextVal,
      };
      await api.saveAllSettings(updatedEnt, curUi, null);
      onEnterpriseSettingsChanged?.(updatedEnt);
      onToast(
        nextVal
          ? "已开启：每次收信自动将垃圾箱邮件捞回收件箱"
          : "已关闭收信自动垃圾箱转移",
      );
    } catch (e) {
      onToast(`保存设置失败：${String(e)}`);
    } finally {
      setSavingAutoRescue(false);
    }
  };

  const handleSingleIsolatedOauth = async () => {
    if (!activeAccount?.accountId) return;
    setOauthBusy(true);
    try {
      const out = await api.authorizeOauthIsolatedWebview({
        provider: "microsoft",
        clientId: activeAccount.clientId || "",
        tenant: activeAccount.tenant || "common",
        proxyId: activeAccount.proxyId,
        accountId: activeAccount.accountId,
        emailHint: activeAccount.email,
      });
      onReloadAccounts();
      onToast(
        `🛡️ 隔离授权成功：${out.email || activeAccount.email} 已升级完整 Graph 读写令牌`,
      );
    } catch (e) {
      onToast(String(e));
    } finally {
      setOauthBusy(false);
    }
  };

  const handleBatchQueueIsolatedOauth = async () => {
    if (outlookTargets.length === 0) return;
    setOauthBusy(true);
    let okCount = 0;
    try {
      for (let i = 0; i < outlookTargets.length; i++) {
        const acc = outlookTargets[i];
        if (!acc.accountId) continue;
        setBatchOauthIdx(i + 1);
        setActiveAccountId(acc.accountId);
        try {
          await api.authorizeOauthIsolatedWebview({
            provider: "microsoft",
            clientId: acc.clientId || "",
            tenant: acc.tenant || "common",
            proxyId: acc.proxyId,
            accountId: acc.accountId,
            emailHint: acc.email,
          });
          okCount += 1;
          onReloadAccounts();
        } catch (err) {
          const msg = String(err);
          if (msg.includes("已关闭隔离授权窗口")) {
            onToast(
              `已停止批量排队授权（已完成 ${okCount}/${outlookTargets.length}）`,
            );
            break;
          }
          onToast(`${acc.email}: ${msg}`);
        }
      }
      if (okCount > 0) {
        onToast(
          `✨ 批量隔离登录完成：共 ${okCount} 个账号成功获取最新 OAuth2 令牌`,
        );
      }
    } finally {
      setBatchOauthIdx(null);
      setOauthBusy(false);
    }
  };

  const handleRescueJunkNow = async (batchAll: boolean) => {
    const list = batchAll
      ? outlookTargets
      : activeAccount
        ? [activeAccount]
        : [];
    if (list.length === 0) return;
    setRescuingBusy(true);
    try {
      let totalMoved = 0;
      let okAccs = 0;
      const errs: string[] = [];
      for (const acc of list) {
        if (!acc.accountId) continue;
        try {
          const moved = await api.rescueJunkToInboxNow(acc.accountId);
          totalMoved += moved;
          okAccs += 1;
        } catch (e) {
          errs.push(`${acc.email}: ${String(e)}`);
        }
      }
      if (totalMoved > 0) {
        onReloadAccounts();
      }
      if (list.length === 1) {
        onToast(
          errs[0]
            ? `📥 捞信完成：已将 ${totalMoved} 封垃圾箱邮件移回收件箱（${errs[0]}）`
            : `📥 捞信完成：已将 ${totalMoved} 封垃圾箱邮件移回收件箱`,
        );
      } else {
        onToast(
          `📥 批量捞信完成：${okAccs}/${list.length} 个账号成功，共捞回 ${totalMoved} 封邮件`,
        );
      }
    } finally {
      setRescuingBusy(false);
    }
  };

  // ==================== Tab 2: 云端规则 & 自动转发 ====================
  const [rulesSnap, setRulesSnap] = useState<OutlookRulesSnapshot | null>(null);
  const [loadingRules, setLoadingRules] = useState(false);
  const [purgingRules, setPurgingRules] = useState(false);
  const [deletingRuleId, setDeletingRuleId] = useState<string | null>(null);

  const [ruleName, setRuleName] = useState("MailDesk 云端自动汇总转发");
  const [senderContains, setSenderContains] = useState("");
  const [subjectContains, setSubjectContains] = useState("");
  const [forwardTo, setForwardTo] = useState("");
  const [redirectTo, setRedirectTo] = useState("");
  const [markAsRead, setMarkAsRead] = useState(false);
  const [moveToInbox, setMoveToInbox] = useState(false);
  const [stopProcessing, setStopProcessing] = useState(true);
  const [creatingRule, setCreatingRule] = useState(false);
  const [showCreateRule, setShowCreateRule] = useState(true);
  const rulesReqSeqRef = useRef(0);
  const activeAccountIdRef = useRef<number | null>(
    activeAccount?.accountId ?? null,
  );
  activeAccountIdRef.current = activeAccount?.accountId ?? null;
  const prevRulesAccountIdRef = useRef<number | null>(
    activeAccount?.accountId ?? null,
  );

  const loadCloudRules = useCallback(async (targetAid?: number | null) => {
    const aid =
      typeof targetAid === "number" ? targetAid : activeAccountIdRef.current;
    if (!aid || aid !== activeAccountIdRef.current) return;
    const seq = ++rulesReqSeqRef.current;
    setLoadingRules(true);
    try {
      const snap = await api.listOutlookServerRules(aid);
      if (
        seq !== rulesReqSeqRef.current ||
        aid !== activeAccountIdRef.current
      ) {
        return;
      }
      setRulesSnap(snap);
    } catch (e) {
      if (
        seq !== rulesReqSeqRef.current ||
        aid !== activeAccountIdRef.current
      ) {
        return;
      }
      setRulesSnap({
        kind: "error",
        rules: [],
        riskyCount: 0,
        message: String(e),
      });
    } finally {
      if (
        seq === rulesReqSeqRef.current &&
        aid === activeAccountIdRef.current
      ) {
        setLoadingRules(false);
      }
    }
  }, []);

  useEffect(() => {
    const currentId = activeAccount?.accountId ?? null;
    if (prevRulesAccountIdRef.current !== currentId) {
      prevRulesAccountIdRef.current = currentId;
      rulesReqSeqRef.current += 1;
      setRulesSnap(null);
      setLoadingRules(false);
    }
    if (activeTab === "cloud_rules" && currentId) {
      void loadCloudRules(currentId);
    }
  }, [activeTab, activeAccount?.accountId, loadCloudRules]);

  const handleDeleteSingleRule = async (ruleId: string, name: string) => {
    if (!activeAccount?.accountId) return;
    const targetAid = activeAccount.accountId;
    setDeletingRuleId(ruleId);
    try {
      await api.deleteOutlookServerRule(targetAid, ruleId);
      onToast(`已删除云端规则「${name}」`);
      if (activeAccountIdRef.current === targetAid) {
        await loadCloudRules(targetAid);
      }
    } catch (e) {
      onToast(String(e));
    } finally {
      setDeletingRuleId((cur) => (cur === ruleId ? null : cur));
    }
  };

  const handlePurgeRiskyRules = async () => {
    if (!activeAccount?.accountId) return;
    const targetAid = activeAccount.accountId;
    const targetEmail = activeAccount.email;
    const confirmed = await dialog.confirm({
      title: "一键清除全部高危转发 / 静默删信规则",
      message: `即将直接从微软服务端删除 ${targetEmail} 收件箱中检测到的全部高危外发转发与静默删信规则，阻断黑客盗信。是否立即执行？`,
      confirmLabel: "立即清除高危规则",
      danger: true,
    });
    if (!confirmed) return;
    setPurgingRules(true);
    try {
      const removed = await api.purgeRiskyOutlookRules(targetAid);
      onToast(`🛡️ 已成功清除 ${removed} 条高危云端规则`);
      if (activeAccountIdRef.current === targetAid) {
        await loadCloudRules(targetAid);
      }
    } catch (e) {
      onToast(String(e));
    } finally {
      setPurgingRules(false);
    }
  };

  const splitList = (raw: string): string[] =>
    raw
      .split(/[,;\n]+/)
      .map((s) => s.trim())
      .filter(Boolean);

  const handleDeployCloudRule = async (batchAll: boolean) => {
    if (!activeAccount?.accountId) return;
    const targetAid = activeAccount.accountId;
    const batchTargetIds = outlookTargets
      .map((a) => a.accountId!)
      .filter((id) => id > 0);
    const isBatchDeploy = batchAll && batchTargetIds.length > 1;
    const fwdList = splitList(forwardTo);
    const redirList = splitList(redirectTo);
    if (
      fwdList.length === 0 &&
      redirList.length === 0 &&
      !markAsRead &&
      !moveToInbox
    ) {
      onToast("请至少填写转发目标邮箱，或开启标为已读 / 移入收件箱动作");
      return;
    }
    const payload = {
      displayName: ruleName.trim() || "MailDesk Cloud Rule",
      senderContains: splitList(senderContains),
      subjectContains: splitList(subjectContains),
      forwardTo: fwdList,
      redirectTo: redirList,
      markAsRead,
      moveToInbox,
      stopProcessingRules: stopProcessing,
    };

    if (isBatchDeploy) {
      const confirmed = await dialog.confirm({
        title: "批量下发微软云端收件箱规则",
        message: `即将向当前已选的 ${batchTargetIds.length} 个 Outlook 账号同时写入云端规则「${payload.displayName}」（即使关闭软件，微软服务器也会 24 小时自动执行）。确定下发吗？`,
        confirmLabel: "立即批量下发",
      });
      if (!confirmed) return;
    }

    setCreatingRule(true);
    try {
      if (isBatchDeploy) {
        const res = await api.batchCreateOutlookServerRule(
          batchTargetIds,
          payload,
        );
        onToast(
          res.failed > 0
            ? `☁️ 批量下发完成：成功 ${res.succeeded}/${res.total}，失败 ${res.failed}`
            : `☁️ 批量下发完成：成功 ${res.succeeded}/${res.total}`,
        );
      } else {
        await api.createOutlookServerRule(targetAid, payload);
        onToast(`☁️ 云端规则「${payload.displayName}」已写入微软服务器`);
      }
      if (activeAccountIdRef.current === targetAid) {
        await loadCloudRules(targetAid);
      }
    } catch (e) {
      onToast(String(e));
    } finally {
      setCreatingRule(false);
    }
  };

  // ==================== Tab 3 & 4: 别名 / 改密 / 辅助邮箱 2FA / 解锁 ====================
  const [presetAlias, setPresetAlias] = useState("");
  const [presetPassword, setPresetPassword] = useState("");
  const [revealPw, setRevealPw] = useState(false);
  const [pwQueueCursor, setPwQueueCursor] = useState(0);
  const [recoveryEmailPreset, setRecoveryEmailPreset] = useState("");

  const recoveryCandidates = useMemo(() => {
    const activeEmailLow = (activeAccount?.email || "").trim().toLowerCase();
    return allAccounts
      .filter(
        (a) =>
          a.accountId !== activeAccount?.accountId &&
          Boolean(a.email) &&
          a.email.trim().toLowerCase() !== activeEmailLow,
      )
      .sort(
        (a, b) =>
          Number(isReadOnlyVirtualAccount(a)) -
          Number(isReadOnlyVirtualAccount(b)),
      );
  }, [allAccounts, activeAccount?.accountId, activeAccount?.email]);

  useEffect(() => {
    const activeEmailLow = (activeAccount?.email || "").trim().toLowerCase();
    if (!activeEmailLow) return;
    setRecoveryEmailPreset((prev) => {
      if (!prev.trim()) return prev;
      if (prev.trim().toLowerCase() === activeEmailLow) {
        return recoveryCandidates[0]?.email ?? "";
      }
      return prev;
    });
  }, [activeAccount?.accountId, activeAccount?.email, recoveryCandidates]);

  const launchAssistantWindow = async (
    account: EmailAccount | null,
    mode: "alias" | "password" | "security_2fa" | "unlock",
    preset?: string,
  ) => {
    if (!account?.accountId) return;
    if (
      mode === "security_2fa" &&
      preset &&
      preset.trim().toLowerCase() === account.email.trim().toLowerCase()
    ) {
      onToast("辅助安全邮箱不能与当前目标账号自身相同，请更换其他接码邮箱");
      return;
    }
    try {
      await api.openOutlookWebAssistant(account.accountId, mode, preset);
      onToast(`🛡️ 已为 ${account.email} 打开独立代理隔离养护窗口`);
    } catch (e) {
      onToast(String(e));
    }
  };

  const INPUT_CLS =
    "md-input w-full rounded-xl border border-slate-200/90 dark:border-white/10 bg-white/90 dark:bg-white/[0.04] px-3 py-1.5 text-xs text-slate-900 dark:text-white";

  const TABS: {
    id: OutlookAssistantTab;
    label: string;
    icon: React.FC<{ className?: string }>;
  }[] = [
    { id: "rescue_oauth", label: "隔离授权 & 垃圾箱捞信", icon: Inbox },
    { id: "cloud_rules", label: "云端规则 & 自动转发", icon: Forward },
    { id: "alias_password", label: "别名 & 改密回写", icon: KeyRound },
    { id: "security_unlock", label: "辅助邮箱 · 2FA · 解锁", icon: ShieldCheck },
  ];

  return (
    <ModalShell
      onClose={onClose}
      maxWidthPx={780}
      heightClass="h-[min(calc(590px*var(--md-scale,1)),88vh)]"
    >
      {/* 顶栏 */}
      <div className="flex flex-wrap items-center justify-between gap-2.5 border-b border-slate-200/70 dark:border-white/[0.08] px-5 py-3 shrink-0">
        <div className="flex items-center gap-2.5 min-w-0">
          <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-xl bg-sky-500/12 border border-sky-500/25 text-sky-600 dark:text-sky-400">
            <ShieldCheck className="h-4 w-4" />
          </div>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <h3 className="text-sm font-bold text-slate-900 dark:text-white truncate">
                Outlook 专属养护与云端规则中心
              </h3>
              {outlookTargets.length > 1 && (
                <span className="md-fs-2xs rounded-full bg-sky-500/15 px-2 py-0.5 font-bold text-sky-700 dark:text-sky-300 shrink-0">
                  {`已选 ${outlookTargets.length} 个账号`}
                </span>
              )}
            </div>
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-2 shrink-0 ml-auto">
          {outlookTargets.length > 1 ? (
            <UiSelect
              size="sm"
              className="w-56"
              value={String(activeAccount?.accountId ?? "")}
              onChange={(v) => setActiveAccountId(Number(v))}
              options={outlookTargets.map((a) => ({
                value: String(a.accountId!),
                label: a.email,
                noI18n: true,
              }))}
            />
          ) : activeAccount ? (
            <div className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200/80 dark:border-white/10 bg-slate-50/80 dark:bg-white/[0.04] px-2.5 py-1 text-xs">
              <AvatarBadge seed={activeAccount.email} sizeClass="h-4 w-4 md-fs-2xs" />
              <span
                data-no-i18n="true"
                className="font-semibold text-slate-700 dark:text-slate-200 max-w-[13rem] truncate"
              >
                {activeAccount.email}
              </span>
              <ProviderBadge provider={activeAccount.provider} />
            </div>
          ) : null}
          <button
            onClick={onClose}
            className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 transition cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      {/* 胶囊分段导航（弹簧滑动指示器 + 零边框位移抖动） */}
      <LayoutGroup
        id={
          isWarmup
            ? "outlook-assistant-tabs-warmup"
            : "outlook-assistant-tabs"
        }
      >
        <div className="flex items-center gap-1.5 border-b border-slate-200/60 dark:border-white/[0.06] bg-slate-50/70 dark:bg-white/[0.015] px-5 py-2 shrink-0 overflow-x-auto select-none">
          {TABS.map((t) => {
            const Icon = t.icon;
            const active = activeTab === t.id;
            return (
              <button
                key={t.id}
                type="button"
                onClick={() => setActiveTab(t.id)}
                className={`relative inline-flex items-center gap-1.5 rounded-xl border border-transparent px-3 py-1.5 text-xs font-bold transition-colors cursor-pointer whitespace-nowrap ${
                  active
                    ? "md-text-accent"
                    : "text-slate-600 dark:text-slate-400 hover:bg-slate-200/50 dark:hover:bg-white/[0.05]"
                }`}
              >
                {active && (
                  <motion.div
                    layoutId={
                      isWarmup ? undefined : "outlookAssistantTabPill"
                    }
                    transition={SPRING_FAST}
                    className="md-active-pill absolute inset-0 rounded-xl border shadow-2xs"
                  />
                )}
                <Icon className="relative z-10 h-3.5 w-3.5 shrink-0" />
                <span className="relative z-10">{t.label}</span>
              </button>
            );
          })}
        </div>
      </LayoutGroup>

      {/* 主体内容区 */}
      <div className="flex-1 overflow-y-auto p-5 text-xs">
        {!activeAccount ? (
          <div className="py-16 text-center text-slate-400">
            请先添加或选择一个 Outlook / Hotmail / Microsoft 邮箱账号
          </div>
        ) : (
          <AnimatePresence mode="wait" initial={false}>
            <motion.div
              key={activeTab}
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4 }}
              transition={{ duration: 0.16, ease: [0.22, 1, 0.36, 1] }}
              className="space-y-4"
            >
            {activeTab === "rescue_oauth" ? (
          <>
            {/* 1. 走专属代理 + 独立无痕 WebView2 取完整 OAuth2 令牌 */}
            <div className="rounded-2xl border border-sky-500/25 bg-gradient-to-br from-sky-500/[0.07] via-blue-500/[0.04] to-indigo-500/[0.07] p-4 space-y-3">
              <div className="flex items-start justify-between gap-3">
                <div className="space-y-1">
                  <div className="flex items-center gap-2 font-bold text-slate-900 dark:text-white text-sm">
                    <Sparkles className="h-4 w-4 text-sky-500 shrink-0" />
                    <span>走专属代理 · 独立无痕内嵌浏览器一键拿完整 Token</span>
                  </div>
                  <p className="text-slate-600 dark:text-slate-300 leading-relaxed">
                    每个窗口均分配独立临时 Cookie 目录并通过账号绑定的 HTTP / SOCKS5 / 二级链式代理通信，彻底防串号、防直连暴露本机 IP。窗口顶部自带悬浮助手栏（一键填号密、填 2FA、跨号秒查微软安全验证码），授权成功后自动把纯密码号或只读旧令牌升级为完整 Graph 读写令牌。
                  </p>
                </div>
              </div>

              <div className="flex flex-wrap items-center gap-2 pt-1">
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.97 }}
                  disabled={oauthBusy}
                  onClick={handleSingleIsolatedOauth}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-sky-600 px-3.5 py-2 font-bold text-white shadow-2xs hover:bg-sky-500 disabled:opacity-45 transition cursor-pointer"
                >
                  <ShieldCheck className="h-3.5 w-3.5 shrink-0" />
                  <span>
                    {oauthBusy && batchOauthIdx === null
                      ? "正在等待隔离窗口登录…"
                      : `为当前账号 (${activeAccount.email}) 隔离登录拿 Token`}
                  </span>
                </motion.button>

                {outlookTargets.length > 1 && (
                  <motion.button
                    type="button"
                    whileTap={{ scale: 0.97 }}
                    disabled={oauthBusy}
                    onClick={handleBatchQueueIsolatedOauth}
                    className="inline-flex items-center gap-1.5 rounded-xl border border-sky-500/35 bg-white/90 dark:bg-white/[0.06] px-3.5 py-2 font-bold text-sky-700 dark:text-sky-300 hover:bg-white dark:hover:bg-white/10 disabled:opacity-45 transition cursor-pointer"
                  >
                    <Play className="h-3.5 w-3.5 shrink-0" />
                    <span>
                      {batchOauthIdx !== null
                        ? `排队登录中 (${batchOauthIdx}/${outlookTargets.length})…`
                        : `批量排队转 OAuth2 Token (${outlookTargets.length} 个账号)`}
                    </span>
                  </motion.button>
                )}
              </div>
            </div>

            {/* 2. 垃圾箱 (Junk) 自动转移回收件箱 (Inbox) */}
            <div className="rounded-2xl border border-slate-200/85 dark:border-white/[0.08] bg-slate-50/70 dark:bg-white/[0.025] p-4 space-y-3">
              <div className="flex items-center justify-between gap-4">
                <div className="space-y-0.5">
                  <div className="font-bold text-slate-900 dark:text-white text-sm flex items-center gap-2">
                    <Inbox className="h-4 w-4 text-emerald-500 shrink-0" />
                    <span>收信时自动将「垃圾箱邮件转移回收件箱」（防误判捞信）</span>
                  </div>
                  <p className="text-slate-500 dark:text-slate-400">
                    开启后，每次同步垃圾箱 (Junk Email) 发现误拦邮件时，自动调用微软服务端接口移回主收件箱 (Inbox)，解除垃圾箱内超链接与验证码屏蔽并养护发件信誉。
                  </p>
                </div>
                <UiSwitch
                  checked={autoRescueEnabled}
                  onChange={handleToggleAutoRescue}
                />
              </div>

              <div className="flex flex-wrap items-center gap-2 border-t border-slate-200/70 dark:border-white/[0.06] pt-3">
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.97 }}
                  disabled={rescuingBusy}
                  onClick={() => handleRescueJunkNow(false)}
                  className="inline-flex items-center gap-1.5 rounded-xl bg-emerald-600 px-3.5 py-1.5 font-bold text-white hover:bg-emerald-500 disabled:opacity-45 transition cursor-pointer"
                >
                  <RefreshCw
                    className={`h-3.5 w-3.5 ${rescuingBusy ? "animate-spin" : ""}`}
                  />
                  立即将当前账号服务端垃圾箱捞回收件箱
                </motion.button>

                {outlookTargets.length > 1 && (
                  <motion.button
                    type="button"
                    whileTap={{ scale: 0.97 }}
                    disabled={rescuingBusy}
                    onClick={() => handleRescueJunkNow(true)}
                    className="inline-flex items-center gap-1.5 rounded-xl border border-emerald-500/35 bg-white/90 dark:bg-white/[0.06] px-3.5 py-1.5 font-bold text-emerald-700 dark:text-emerald-300 hover:bg-white dark:hover:bg-white/10 disabled:opacity-45 transition cursor-pointer"
                  >
                    {`批量捞回已选 ${outlookTargets.length} 个账号的垃圾箱邮件`}
                  </motion.button>
                )}
              </div>
            </div>
          </>
        ) : activeTab === "cloud_rules" ? (
          <>
            {/* 1. 当前云端规则列表与一键清除高危规则 */}
            <div className="rounded-2xl border border-slate-200/85 dark:border-white/[0.08] bg-slate-50/70 dark:bg-white/[0.025] p-4 space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <span className="font-bold text-sm text-slate-900 dark:text-white">
                    微软云端收件箱规则列表
                  </span>
                  {rulesSnap && rulesSnap.riskyCount > 0 && (
                    <span className="inline-flex items-center gap-1 rounded-full bg-rose-500/15 px-2.5 py-0.5 font-bold text-rose-600 dark:text-rose-400">
                      <ShieldAlert className="h-3.5 w-3.5 shrink-0" />
                      <span>{`发现 ${rulesSnap.riskyCount} 条高危规则`}</span>
                    </span>
                  )}
                </div>
                <div className="flex items-center gap-1.5">
                  {rulesSnap && rulesSnap.riskyCount > 0 && (
                    <motion.button
                      type="button"
                      whileTap={{ scale: 0.96 }}
                      disabled={purgingRules}
                      onClick={handlePurgeRiskyRules}
                      className="inline-flex items-center gap-1 rounded-xl bg-rose-600 px-3 py-1.5 font-bold text-white hover:bg-rose-500 disabled:opacity-45 transition cursor-pointer"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                      {purgingRules ? "正在清除…" : "一键清除全部高危规则"}
                    </motion.button>
                  )}
                  <button
                    type="button"
                    disabled={loadingRules}
                    onClick={() => void loadCloudRules()}
                    className="inline-flex items-center gap-1 rounded-xl border border-slate-200 dark:border-white/10 bg-white/90 dark:bg-white/[0.05] px-2.5 py-1.5 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/10 transition cursor-pointer"
                  >
                    <RefreshCw
                      className={`h-3.5 w-3.5 ${loadingRules ? "animate-spin" : ""}`}
                    />
                    刷新规则
                  </button>
                </div>
              </div>

              {loadingRules ? (
                <div className="py-6 text-center text-slate-400">
                  正在从 Microsoft Graph 读取云端收件箱规则…
                </div>
              ) : rulesSnap && rulesSnap.kind !== "ok" ? (
                <div className="rounded-xl border border-amber-500/30 bg-amber-500/10 p-3 flex flex-wrap items-center justify-between gap-2">
                  <div className="flex items-center gap-2 text-amber-800 dark:text-amber-300">
                    <AlertTriangle className="h-4 w-4 shrink-0" />
                    <span>{rulesSnap.message}</span>
                  </div>
                  <button
                    type="button"
                    disabled={oauthBusy}
                    onClick={handleSingleIsolatedOauth}
                    className="rounded-xl bg-amber-600 px-3 py-1.5 font-bold text-white hover:bg-amber-500 transition cursor-pointer shrink-0"
                  >
                    🛡️ 隔离内嵌登录升级规则读写权限
                  </button>
                </div>
              ) : !rulesSnap || rulesSnap.rules.length === 0 ? (
                <div className="rounded-xl border border-emerald-500/20 bg-emerald-500/[0.06] px-3.5 py-3 flex items-center gap-2 text-emerald-700 dark:text-emerald-300">
                  <CheckCircle2 className="h-4 w-4 shrink-0" />
                  <span>当前收件箱干干净净，没有任何云端转发或隐藏规则。</span>
                </div>
              ) : (
                <div className="space-y-2 max-h-48 overflow-y-auto pr-1">
                  {rulesSnap.rules.map((r) => (
                    <div
                      key={r.ruleId || r.displayName}
                      className={`flex items-center justify-between gap-3 rounded-xl border px-3 py-2 ${
                        r.isRisky
                          ? "border-rose-500/35 bg-rose-500/[0.07]"
                          : "border-slate-200/80 dark:border-white/10 bg-white/85 dark:bg-white/[0.03]"
                      }`}
                    >
                      <div className="min-w-0 space-y-0.5">
                        <div className="flex items-center gap-2">
                          <span
                            data-no-i18n="true"
                            className="font-bold text-slate-900 dark:text-white truncate"
                          >
                            {r.displayName}
                          </span>
                          <span
                            className={`md-fs-2xs rounded px-1.5 py-0.5 font-semibold ${
                              r.isEnabled
                                ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                                : "bg-slate-200 dark:bg-white/10 text-slate-500 dark:text-slate-400"
                            }`}
                          >
                            {r.isEnabled ? "已启用" : "已停用"}
                          </span>
                          {r.isRisky && (
                            <span className="md-fs-2xs rounded bg-rose-500/20 px-1.5 py-0.5 font-bold text-rose-600 dark:text-rose-300">
                              {`高危：${r.riskReason}`}
                            </span>
                          )}
                        </div>
                        <div className="md-fs-xs text-slate-500 dark:text-slate-400 truncate">
                          <span>条件：</span>
                          <span data-no-i18n="true">{r.conditionsSummary}</span>
                          <span>{" → "}</span>
                          <span>动作：</span>
                          <span data-no-i18n="true">{r.actionsSummary}</span>
                        </div>
                      </div>
                      <button
                        type="button"
                        disabled={deletingRuleId === r.ruleId}
                        onClick={() =>
                          void handleDeleteSingleRule(r.ruleId, r.displayName)
                        }
                        className="rounded-lg border border-rose-500/30 bg-rose-500/10 px-2.5 py-1 font-semibold text-rose-600 dark:text-rose-300 hover:bg-rose-500/20 transition cursor-pointer shrink-0"
                      >
                        {deletingRuleId === r.ruleId ? "删除中…" : "删除"}
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>

            {/* 2. 新建 / 批量下发微软云端自动转发或白名单规则 */}
            <div className="rounded-2xl border border-slate-200/85 dark:border-white/[0.08] bg-slate-50/70 dark:bg-white/[0.025] p-4">
              <button
                type="button"
                onClick={() => setShowCreateRule((v) => !v)}
                className="flex w-full items-center justify-between gap-2 text-left cursor-pointer"
              >
                <div className="min-w-0 font-bold text-sm text-slate-900 dark:text-white flex items-center gap-2">
                  <Plus className="h-4 w-4 shrink-0 text-sky-500" />
                  <span>新建云端 24h 自动转发 / 发件人白名单规则</span>
                </div>
                <div className="min-w-0 flex items-center gap-2">
                  <span className="md-fs-2xs hidden sm:inline truncate text-slate-500 dark:text-slate-400">
                    直接写入微软服务器，关闭 MailDesk 后依然全天候生效
                  </span>
                  <ChevronDown
                    className={`h-3.5 w-3.5 shrink-0 text-slate-400 transition-transform ${
                      showCreateRule ? "rotate-180" : ""
                    }`}
                  />
                </div>
              </button>

              <AnimatePresence initial={false}>
                {showCreateRule && (
                  <motion.div
                    initial={{ opacity: 0, height: 0 }}
                    animate={{ opacity: 1, height: "auto" }}
                    exit={{ opacity: 0, height: 0 }}
                    transition={{ duration: 0.18, ease: [0.22, 1, 0.36, 1] }}
                    className="overflow-hidden"
                  >
                    <div className="pt-3 space-y-3">
                      <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5">
                        <div>
                          <label className="md-fs-2xs block mb-1 font-semibold text-slate-500 dark:text-slate-400">
                            规则名称
                          </label>
                          <input
                            value={ruleName}
                            onChange={(e) => setRuleName(e.target.value)}
                            placeholder="例如：自动汇总到主收件箱"
                            className={INPUT_CLS}
                          />
                        </div>
                        <div>
                          <label className="md-fs-2xs block mb-1 font-semibold text-slate-500 dark:text-slate-400">
                            发件人包含（留空=所有来信）
                          </label>
                          <input
                            value={senderContains}
                            onChange={(e) => setSenderContains(e.target.value)}
                            placeholder="逗号分隔，如 openai.com, steam"
                            className={INPUT_CLS}
                          />
                        </div>
                        <div>
                          <label className="md-fs-2xs block mb-1 font-semibold text-slate-500 dark:text-slate-400">
                            主题包含（可选）
                          </label>
                          <input
                            value={subjectContains}
                            onChange={(e) => setSubjectContains(e.target.value)}
                            placeholder="逗号分隔，如 验证码, code"
                            className={INPUT_CLS}
                          />
                        </div>
                      </div>

                      <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                        <div>
                          <label className="md-fs-2xs block mb-1 font-semibold text-slate-500 dark:text-slate-400">
                            云端自动转发至邮箱 (ForwardTo，可选)
                          </label>
                          <input
                            value={forwardTo}
                            onChange={(e) => setForwardTo(e.target.value)}
                            placeholder="输入汇总主邮箱，多个用逗号分隔"
                            className={INPUT_CLS}
                          />
                        </div>
                        <div>
                          <label className="md-fs-2xs block mb-1 font-semibold text-slate-500 dark:text-slate-400">
                            云端原样重定向至邮箱 (RedirectTo，保留原发件人头，可选)
                          </label>
                          <input
                            value={redirectTo}
                            onChange={(e) => setRedirectTo(e.target.value)}
                            placeholder="保留原始发件人重定向至总号"
                            className={INPUT_CLS}
                          />
                        </div>
                      </div>

                      <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
                        <div className="flex flex-wrap items-center gap-4">
                          <div
                            onClick={() => setMoveToInbox((v) => !v)}
                            className="inline-flex items-center gap-2 cursor-pointer select-none"
                          >
                            <UiSwitch
                              size="sm"
                              checked={moveToInbox}
                              onChange={setMoveToInbox}
                            />
                            <span>强制留存收件箱</span>
                          </div>
                          <div
                            onClick={() => setMarkAsRead((v) => !v)}
                            className="inline-flex items-center gap-2 cursor-pointer select-none"
                          >
                            <UiSwitch
                              size="sm"
                              checked={markAsRead}
                              onChange={setMarkAsRead}
                            />
                            <span>自动标为已读</span>
                          </div>
                          <div
                            onClick={() => setStopProcessing((v) => !v)}
                            className="inline-flex items-center gap-2 cursor-pointer select-none"
                          >
                            <UiSwitch
                              size="sm"
                              checked={stopProcessing}
                              onChange={setStopProcessing}
                            />
                            <span>命中后停止后续规则</span>
                          </div>
                        </div>

                        <div className="flex flex-wrap items-center gap-2">
                          <motion.button
                            type="button"
                            whileTap={{ scale: 0.97 }}
                            disabled={creatingRule}
                            onClick={() => void handleDeployCloudRule(false)}
                            className="inline-flex items-center gap-1.5 rounded-xl bg-sky-600 px-3.5 py-1.5 font-bold text-white hover:bg-sky-500 disabled:opacity-45 transition cursor-pointer"
                          >
                            <Forward className="h-3.5 w-3.5" />
                            {creatingRule ? "写入中…" : "部署到当前账号"}
                          </motion.button>

                          {outlookTargets.length > 1 && (
                            <motion.button
                              type="button"
                              whileTap={{ scale: 0.97 }}
                              disabled={creatingRule}
                              onClick={() => void handleDeployCloudRule(true)}
                              className="inline-flex items-center gap-1.5 rounded-xl border border-sky-500/35 bg-white/90 dark:bg-white/[0.06] px-3.5 py-1.5 font-bold text-sky-700 dark:text-sky-300 hover:bg-white dark:hover:bg-white/10 disabled:opacity-45 transition cursor-pointer"
                            >
                              {`批量下发到已选 ${outlookTargets.length} 个账号`}
                            </motion.button>
                          )}
                        </div>
                      </div>
                    </div>
                  </motion.div>
                )}
              </AnimatePresence>
            </div>
          </>
        ) : activeTab === "alias_password" ? (
          <>
            {/* 1. Outlook 别名管理 */}
            <div className="rounded-2xl border border-slate-200/85 dark:border-white/[0.08] bg-slate-50/70 dark:bg-white/[0.025] p-4 space-y-3">
              <div className="space-y-1">
                <div className="font-bold text-sm text-slate-900 dark:text-white flex items-center gap-2">
                  <MailPlus className="h-4 w-4 text-sky-500" />
                  <span>Outlook 别名（Alias）新增、切换主别名与回写本地库</span>
                </div>
                <p className="text-slate-500 dark:text-slate-400 leading-relaxed">
                  通过账号专属代理打开独立无痕养护窗直达微软别名页（account.live.com/names/manage）。顶部悬浮栏支持一键填号密、随机生成全新 @outlook.com 别名并填入，设置新主别名后点击悬浮栏「同步新主邮箱回库」即可自动更新 MailDesk 账号并把旧邮箱保留在备注中。
                </p>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <input
                  value={presetAlias}
                  onChange={(e) => setPresetAlias(e.target.value)}
                  placeholder="可选：预设想要添加的新别名前缀（留空自动随机生成）"
                  className={`${INPUT_CLS} flex-1 min-w-[16rem]`}
                />
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.97 }}
                  onClick={() =>
                    void launchAssistantWindow(activeAccount, "alias", presetAlias)
                  }
                  className="inline-flex items-center gap-1.5 rounded-xl bg-sky-600 px-3.5 py-1.5 font-bold text-white hover:bg-sky-500 transition cursor-pointer"
                >
                  <MailPlus className="h-3.5 w-3.5" />
                  打开隔离别名管理窗口
                </motion.button>
              </div>
            </div>

            {/* 2. 修改微软密码并自动加密回写本地库 */}
            <div className="rounded-2xl border border-slate-200/85 dark:border-white/[0.08] bg-slate-50/70 dark:bg-white/[0.025] p-4 space-y-3">
              <div className="space-y-1">
                <div className="font-bold text-sm text-slate-900 dark:text-white flex items-center gap-2">
                  <Lock className="h-4 w-4 text-indigo-500" />
                  <span>修改微软密码并一键 DPAPI 加密回写本地数据库</span>
                </div>
                <p className="text-slate-500 dark:text-slate-400 leading-relaxed">
                  买来的批量号一键洗密防找回：隔离窗口悬浮栏自动携带当前旧密码与随机高强度新密码（或下方预设统一新密码），点击「填旧密+新密」瞬间填满改密表单，改密完成后点一下「加密回写新密码」即刻同步至 MailDesk 本地加密库。
                </p>
              </div>

              <div className="flex flex-wrap items-center gap-2">
                <div className="relative flex-1 min-w-[15.5rem]">
                  <input
                    type={revealPw ? "text" : "password"}
                    value={presetPassword}
                    onChange={(e) => setPresetPassword(e.target.value)}
                    placeholder="可选：预设新密码（留空则每号随机强密）"
                    className={`${INPUT_CLS} pr-8`}
                  />
                  <button
                    type="button"
                    onClick={() => setRevealPw((v) => !v)}
                    className="absolute right-2 top-1/2 -translate-y-1/2 text-slate-400 hover:text-slate-600 cursor-pointer"
                  >
                    {revealPw ? (
                      <Eye className="h-3.5 w-3.5" />
                    ) : (
                      <EyeOff className="h-3.5 w-3.5" />
                    )}
                  </button>
                </div>
                <button
                  type="button"
                  onClick={() => {
                    setPresetPassword(generateRandomStrongPassword());
                    setRevealPw(true);
                  }}
                  className="rounded-xl border border-slate-200 dark:border-white/10 bg-white/90 dark:bg-white/[0.05] px-3 py-1.5 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/10 transition cursor-pointer"
                >
                  生成随机强密
                </button>
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.97 }}
                  onClick={() =>
                    void launchAssistantWindow(
                      activeAccount,
                      "password",
                      presetPassword,
                    )
                  }
                  className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-3.5 py-1.5 font-bold text-white hover:bg-indigo-500 transition cursor-pointer"
                >
                  <KeyRound className="h-3.5 w-3.5" />
                  打开隔离改密养护窗口
                </motion.button>
              </div>

              {outlookTargets.length > 1 &&
                (() => {
                  const batchPwdProgress = {
                    current: Math.min(pwQueueCursor + 1, outlookTargets.length),
                    total: outlookTargets.length,
                    email:
                      outlookTargets[
                        Math.min(pwQueueCursor, outlookTargets.length - 1)
                      ]?.email ?? "",
                  };
                  return (
                    <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-indigo-500/20 bg-indigo-500/[0.06] px-3 py-2">
                      <span className="text-indigo-800 dark:text-indigo-300 font-medium">
                        {`批量顺序排队改密进度：第 ${batchPwdProgress.current} / ${batchPwdProgress.total} 个（${batchPwdProgress.email}）`}
                      </span>
                      <div className="flex items-center gap-1.5">
                        <button
                          type="button"
                          onClick={() => {
                            const idx = Math.min(
                              pwQueueCursor,
                              outlookTargets.length - 1,
                            );
                            const target = outlookTargets[idx];
                            if (target?.accountId) {
                              setActiveAccountId(target.accountId);
                              void launchAssistantWindow(
                                target,
                                "password",
                                presetPassword,
                              );
                              setPwQueueCursor((prev) =>
                                prev + 1 < outlookTargets.length ? prev + 1 : 0,
                              );
                            }
                          }}
                          className="rounded-lg bg-indigo-600 px-3 py-1 font-bold text-white hover:bg-indigo-500 transition cursor-pointer"
                        >
                          打开当前并推进下一个 →
                        </button>
                      </div>
                    </div>
                  );
                })()}
            </div>
          </>
        ) : (
          <>
            {/* 1. 绑定辅助邮箱 & 开启 2FA 自动提密钥与 25 位恢复码 */}
            <div className="rounded-2xl border border-slate-200/85 dark:border-white/[0.08] bg-slate-50/70 dark:bg-white/[0.025] p-4 space-y-3">
              <div className="space-y-1">
                <div className="font-bold text-sm text-slate-900 dark:text-white flex items-center gap-2">
                  <UserCheck className="h-4 w-4 text-emerald-500" />
                  <span>绑定安全辅助邮箱 & 开启微软 2FA 双重验证（自动嗅探密钥/25位恢复码）</span>
                </div>
                <p className="text-slate-500 dark:text-slate-400 leading-relaxed">
                  可指定库内任意接码邮箱作为新辅助邮箱：悬浮栏支持「一键填辅助邮箱」与「秒查微软安全码」（自动从 MailDesk 库内收信提取 6/7 位微软安全码并填入页面）；在开启身份验证器或生成恢复码页面，点击「提取页面 2FA 密钥/恢复码并回写」即可自动抓取 Base32 密钥与 25 位恢复码，实时算出 6 位动态码完成激活并加密存入本地库！
                </p>
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
                <div>
                  <label className="md-fs-2xs block mb-1 font-semibold text-slate-500 dark:text-slate-400">
                    从 MailDesk 库内选择辅助接码邮箱（推荐，可跨号自动秒收安全码）
                  </label>
                  <UiSelect
                    size="sm"
                    className="w-full"
                    value={recoveryEmailPreset}
                    onChange={(v) => setRecoveryEmailPreset(v)}
                    options={[
                      { value: "", label: "手动输入或暂不指定" },
                      ...recoveryCandidates.slice(0, 80).map((a) => ({
                        value: a.email,
                        label: `${a.email} (${a.provider})`,
                        noI18n: true,
                      })),
                    ]}
                  />
                </div>
                <div>
                  <label className="md-fs-2xs block mb-1 font-semibold text-slate-500 dark:text-slate-400">
                    或自定义辅助邮箱地址
                  </label>
                  <input
                    value={recoveryEmailPreset}
                    onChange={(e) => setRecoveryEmailPreset(e.target.value)}
                    placeholder="例如 recovery_master@gmail.com"
                    className={INPUT_CLS}
                  />
                </div>
              </div>

              <div>
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.97 }}
                  onClick={() =>
                    void launchAssistantWindow(
                      activeAccount,
                      "security_2fa",
                      recoveryEmailPreset,
                    )
                  }
                  className="inline-flex items-center gap-1.5 rounded-xl bg-emerald-600 px-3.5 py-2 font-bold text-white hover:bg-emerald-500 transition cursor-pointer"
                >
                  <ShieldCheck className="h-3.5 w-3.5" />
                  打开辅助邮箱 & 2FA 隔离配置窗口
                </motion.button>
              </div>
            </div>

            {/* 2. 风控锁定 / 被封锁账号独立代理辅助解锁窗 */}
            <div className="rounded-2xl border border-amber-500/25 bg-amber-500/[0.05] p-4 space-y-3">
              <div className="space-y-1">
                <div className="font-bold text-sm text-slate-900 dark:text-white flex items-center gap-2">
                  <Unlock className="h-4 w-4 text-amber-500" />
                  <span>被封锁 / 异地风控锁定账号 · 独立代理辅助解锁窗</span>
                </div>
                <p className="text-slate-600 dark:text-slate-300 leading-relaxed">
                  针对触发“帐户已暂时锁定 / 检测到异常活动”的 Outlook 账号，使用该号绑定的独立代理与无痕隔离环境打开微软解锁页。悬浮栏自动帮您填入账号密码，您在可见窗口内完成微软人机校验或手机接码解锁后，点击悬浮栏「已完成人工解锁 · 重测恢复在线」即可一键刷新账号在线状态。
                </p>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.97 }}
                  onClick={() =>
                    void launchAssistantWindow(activeAccount, "unlock")
                  }
                  className="inline-flex items-center gap-1.5 rounded-xl bg-amber-600 px-3.5 py-2 font-bold text-white hover:bg-amber-500 transition cursor-pointer"
                >
                  <Unlock className="h-3.5 w-3.5" />
                  打开独立代理辅助解锁窗口
                </motion.button>
              </div>
            </div>
          </>
            )}
            </motion.div>
          </AnimatePresence>
        )}
      </div>
    </ModalShell>
  );
};
