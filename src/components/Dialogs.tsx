import React, { useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { listen } from "@tauri-apps/api/event";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { AnimatePresence, LayoutGroup, motion } from "framer-motion";
import {
  AlertTriangle,
  Bold,
  Bookmark,
  BookmarkPlus,
  Check,
  CheckCircle2,
  ChevronDown,
  Code2,
  Copy,
  CornerUpLeft,
  CornerUpRight,
  Download,
  ExternalLink,
  Eye,
  EyeOff,
  FileCode,
  FileText,
  Filter,
  FolderOpen,
  Globe,
  Image as ImageIcon,
  Italic,
  KeyRound,
  Languages,
  Link2,
  LogOut,
  Minimize2,
  Moon,
  Paperclip,
  Play,
  Plus,
  Printer,
  RefreshCw,
  Search,
  Send,
  ShieldCheck,
  SlidersHorizontal,
  Star,
  Sun,
  Trash2,
  Upload,
  Users,
  X,
  Zap,
} from "lucide-react";
import { api } from "../api";
import { tr, useLocale } from "../i18n/core";
import { PLATFORM_CREDENTIAL_PLACEHOLDER } from "../platform";
import {
  classifyFolderKind,
  formatAccountCredentialLine,
  isICloudHmeAccount,
  isReadOnlyVirtualAccount,
  type ComposeInitialSeed,
  type ComposeTemplate,
  ContentFilterHit,
  DeviceCodeChallenge,
  EmailAccount,
  EnterpriseSettings,
  type FilterConditionItem,
  Group,
  ImportPreviewRow,
  MailAttachment,
  type MailMergeProgressEvent,
  type MailMergeRecipientRow,
  MailMessageDetail,
  MailMessageSummary,
  OutgoingAttachment,
  ProviderPreset,
  ProtocolType,
  type ProxyConfig,
  ResolvedProviderSuggestion,
  SecurityAuditOutcome,
  SecurityMode,
  type ThemeId,
  UpdateCheckOutcome,
} from "../types";
import {
  BUNDLED_CHANGELOG,
  cleanReleaseNotesForModal,
} from "../releaseNotes";
import { BrandLogoMark } from "./BrandLogo";
import {
  syncHydratedImagesIntoTranslatedHtml,
  type TranslatedMailResult,
} from "../emailTranslator";
import { formatFullLocalTime, formatSmartLocalTime } from "../timeFormat";
import { IsolatedEmailFrame } from "./IsolatedEmailFrame";
import {
  ActionLinkChip,
  AvatarBadge,
  CopyChip,
  DeleteMessagesModal,
  ModalShell,
  printEmailDetailToPdf,
  ProviderBadge,
  SPRING_FAST,
  UiRowSelector,
  UiSelect,
  UiSwitch,
  useDialog,
  useIsModalWarmup,
} from "./UiPrimitives";

const INPUT_CLS =
  "md-input w-full rounded-xl border border-slate-200/90 dark:border-white/10 bg-slate-50/90 dark:bg-white/[0.04] px-3 py-1.5 text-slate-900 dark:text-white";

function clampIntOrFallback(
  raw: string | number | null | undefined,
  min: number,
  max: number,
  fallback: number,
): number {
  if (raw === null || raw === undefined) return fallback;
  if (typeof raw === "string" && raw.trim() === "") return fallback;
  const n = Number(raw);
  if (!Number.isFinite(n)) return fallback;
  return Math.min(max, Math.max(min, Math.round(n)));
}

function extractCleanAppPasswordFromClipboard(rawText: string): string | null {
  const trimmed = rawText.trim();
  if (!trimmed || trimmed.includes("\n") || trimmed.includes("\r")) return null;
  if (
    trimmed.includes("@") ||
    /^https?:\/\//i.test(trimmed) ||
    trimmed.length > 44
  ) {
    return null;
  }
  // Gmail / Yahoo / AOL 等 4x4 空格分组应用专用密码 (如 "abcd efgh ijkl mnop")
  if (/^[A-Za-z0-9]{4}(\s+[A-Za-z0-9]{4}){3}$/.test(trimmed)) {
    return trimmed.replace(/\s+/g, "");
  }
  // Apple iCloud 4x4 连字符应用专用密码 (如 "abcd-efgh-ijkl-mnop")
  if (/^[A-Za-z0-9]{4}(-[A-Za-z0-9]{4}){3}$/.test(trimmed)) {
    return trimmed;
  }
  // QQ / 163 / 126 / Mail.ru / Yandex / Fastmail / 阿里云 等 10~36 位应用授权码
  if (/^[A-Za-z0-9!#$%^&*_+-]{10,36}$/.test(trimmed)) {
    return trimmed;
  }
  return null;
}

// ======================== 1. 添加 / 编辑邮箱账号弹窗 ========================

export const AddAccountModal: React.FC<{
  initial?: EmailAccount | null;
  presets: ProviderPreset[];
  groups: Group[];
  proxies?: ProxyConfig[];
  onClose: () => void;
  onSaved: () => void;
  onToast: (msg: string) => void;
}> = ({ initial, presets, groups, proxies = [], onClose, onSaved, onToast }) => {
  useLocale();
  const isWarmup = useIsModalWarmup();
  const [email, setEmail] = useState(initial?.email ?? "");
  const [provider, setProvider] = useState(initial?.provider ?? "auto");
  const [authMode, setAuthMode] = useState<"password" | "oauth">(
    initial?.hasOauth ? "oauth" : "password",
  );
  const [protocol, setProtocol] = useState<ProtocolType>(
    initial?.protocol ?? "imap",
  );
  const [host, setHost] = useState(initial?.host ?? "");
  const [port, setPort] = useState<number>(initial?.port ?? 993);
  const [portDraft, setPortDraft] = useState<string | null>(null);
  const [security, setSecurity] = useState<SecurityMode>(
    initial?.security ?? "ssl",
  );
  const [secret, setSecret] = useState(initial?.secret ?? "");
  const [clientId, setClientId] = useState(initial?.clientId ?? "");
  const [refreshToken, setRefreshToken] = useState(initial?.refreshToken ?? "");
  const [tenant, setTenant] = useState(initial?.tenant || "common");
  const [totpSecret, setTotpSecret] = useState(initial?.totpSecret ?? "");
  // 默认小眼睛隐藏所有密码、Refresh Token 与 2FA 密钥，点击小眼睛后再展开明文
  const [revealCreds, setRevealCreds] = useState<boolean>(false);

  const copyField = async (val: string, label: string) => {
    if (!val.trim()) return;
    try {
      await api.writeClipboardText(val.trim());
      onToast(`${label}已复制到剪贴板`);
    } catch {
      onToast("复制失败");
    }
  };
  const [smtpHost, setSmtpHost] = useState(initial?.smtpHost ?? "");
  const [smtpPort, setSmtpPort] = useState<number>(initial?.smtpPort ?? 465);
  const [smtpPortDraft, setSmtpPortDraft] = useState<string | null>(null);
  const [smtpSecurity, setSmtpSecurity] = useState<SecurityMode>(
    initial?.smtpSecurity ?? "ssl",
  );
  const [groupId, setGroupId] = useState<number | null>(
    initial?.groupId ?? null,
  );
  const [proxyId, setProxyId] = useState<number | null>(
    initial?.proxyId ?? null,
  );
  const [realtimeIdle, setRealtimeIdle] = useState<boolean>(
    Boolean(initial?.realtimeIdle),
  );
  const [note, setNote] = useState<string>(initial?.note ?? "");
  const [oauthBusy, setOauthBusy] = useState(false);
  const [deviceChallenge, setDeviceChallenge] =
    useState<DeviceCodeChallenge | null>(null);
  const [resolvedSuggestion, setResolvedSuggestion] =
    useState<ResolvedProviderSuggestion | null>(null);
  const [resolvingMx, setResolvingMx] = useState(false);
  const [waitingClipboardCode, setWaitingClipboardCode] = useState(false);
  const [clipboardAutoCaptured, setClipboardAutoCaptured] = useState(false);
  const baselineClipRef = useRef<string>("");
  const manualServerEditedRef = useRef<boolean>(Boolean(initial));
  const lastAutoDomainRef = useRef<string>(
    initial?.email?.split("@")[1]?.trim().toLowerCase() ?? "",
  );
  const [testing, setTesting] = useState(false);
  const [saving, setSaving] = useState(false);
  const mountedRef = useRef(true);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const finalizeOAuthOutcome = async (
    res: {
      email: string;
      clientId: string;
      refreshToken: string;
      tenant: string;
    },
    prov: "microsoft" | "google",
  ) => {
    if (!mountedRef.current) return;
    const targetEmail = (res.email || email).trim().toLowerCase();
    if (res.email) setEmail(res.email);
    setAuthMode("oauth");
    setClientId(res.clientId);
    setRefreshToken(res.refreshToken);
    setTenant(res.tenant || "common");
    setPortDraft(null);
    setSmtpPortDraft(null);
    if (prov === "google") {
      setProvider("gmail");
      setProtocol("imap");
      setHost("imap.gmail.com");
      setPort(993);
      setSmtpHost("smtp.gmail.com");
      setSmtpPort(465);
      setSmtpSecurity("ssl");
    } else {
      setProvider("outlook");
      setProtocol("graph");
      setHost("outlook.office365.com");
      setPort(993);
      setSmtpHost("smtp.office365.com");
      setSmtpPort(587);
      setSmtpSecurity("starttls");
    }

    // 新增账号模式下，一旦登录成功拿到邮箱地址与 Refresh Token，直接全自动加密入库并关闭弹窗，真正零手填！
    if (!initial && targetEmail.includes("@") && res.refreshToken.trim()) {
      try {
        const autoAcc: EmailAccount = {
          accountId: null,
          email: targetEmail,
          provider: prov === "google" ? "gmail" : "outlook",
          protocol: prov === "google" ? "imap" : "graph",
          host: prov === "google" ? "imap.gmail.com" : "outlook.office365.com",
          port: 993,
          security: "ssl",
          username: targetEmail,
          secret: secret.trim(),
          refreshToken: res.refreshToken.trim(),
          clientId: res.clientId.trim(),
          tenant: (res.tenant || "common").trim(),
          oauthProvider: prov,
          smtpHost:
            prov === "google" ? "smtp.gmail.com" : "smtp.office365.com",
          smtpPort: prov === "google" ? 465 : 587,
          smtpSecurity: prov === "google" ? "ssl" : "starttls",
          proxyId,
          webAuthStatus: "not_configured",
          totpSecret: totpSecret.trim(),
          hasTotp: Boolean(totpSecret.trim()),
          hasOauth: true,
          realtimeIdle: false,
          note: note.trim(),
          groupId,
          tags: [],
          status: "disconnected",
          statusLabel: "未连接",
          statusDetail: "",
          lastFetchAt: null,
          createdAt: null,
          updatedAt: null,
        };
        if (!mountedRef.current) return;
        await api.addOrUpdateAccount(autoAcc);
        if (!mountedRef.current) return;
        onToast(
          `✨ 已自动登录并添加 ${targetEmail}（Refresh Token 已加密保存，支持随时查看与导出）`,
        );
        onSaved();
        onClose();
        return;
      } catch (err) {
        if (!mountedRef.current) return;
        onToast(`已获取令牌，请点击保存完成入库：${String(err)}`);
      }
    } else {
      onToast(`OAuth2 授权成功：已自动填入 ${targetEmail || "最新令牌"}`);
    }
  };

  // 自动轮询添加账号弹窗内的 Microsoft 设备码授权结果
  useEffect(() => {
    if (!deviceChallenge) return;
    let cancelled = false;
    const timer = setInterval(async () => {
      try {
        const res = await api.pollOauthDeviceLogin(
          clientId,
          tenant,
          deviceChallenge.deviceCode,
          proxyId,
        );
        if (res && !cancelled && mountedRef.current) {
          clearInterval(timer);
          setDeviceChallenge(null);
          await finalizeOAuthOutcome(res, "microsoft");
        }
      } catch (e) {
        if (!cancelled && mountedRef.current) {
          clearInterval(timer);
          setDeviceChallenge(null);
          onToast(String(e));
        }
      }
    }, Math.max(3, deviceChallenge.interval) * 1000);
    return () => {
      cancelled = true;
      clearInterval(timer);
    };
  }, [deviceChallenge, clientId, tenant, proxyId]);

  const handleBrowserPkceLogin = async (prov: "microsoft" | "google") => {
    setOauthBusy(true);
    try {
      const res = await api.authorizeOauthBrowserPkce(
        prov,
        clientId,
        tenant,
        proxyId,
      );
      if (!mountedRef.current) return;
      await finalizeOAuthOutcome(res, prov);
    } catch (e) {
      if (!mountedRef.current) return;
      onToast(String(e));
    } finally {
      if (mountedRef.current) {
        setOauthBusy(false);
      }
    }
  };

  const handleIsolatedWebviewLogin = async (prov: "microsoft" | "google") => {
    setOauthBusy(true);
    try {
      const res = await api.authorizeOauthIsolatedWebview({
        provider: prov,
        clientId,
        tenant,
        proxyId,
        accountId: initial?.accountId ?? null,
        emailHint: email.trim() || null,
      });
      if (!mountedRef.current) return;
      await finalizeOAuthOutcome(res, prov);
    } catch (e) {
      if (!mountedRef.current) return;
      onToast(String(e));
    } finally {
      if (mountedRef.current) {
        setOauthBusy(false);
      }
    }
  };

  const handleStartDeviceCodeLogin = async () => {
    setOauthBusy(true);
    try {
      const ch = await api.startOauthDeviceLogin(
        clientId,
        tenant,
        proxyId,
      );
      if (!mountedRef.current) return;
      setDeviceChallenge(ch);
      onToast(`设备码 ${ch.userCode} 已复制，请在打开的浏览器中确认授权`);
    } catch (e) {
      if (!mountedRef.current) return;
      onToast(String(e));
    } finally {
      if (mountedRef.current) {
        setOauthBusy(false);
      }
    }
  };

  // 打开官方应用专用密码生成直达页，并自动挂载窗口焦点剪贴板捕获器
  const handleOpenOfficialAppPasswordPage = async (url: string, name: string) => {
    try {
      baselineClipRef.current = (await api.readClipboardText()).trim();
    } catch {
      baselineClipRef.current = "";
    }
    setWaitingClipboardCode(true);
    setClipboardAutoCaptured(false);
    try {
      await api.openExternalUrl(url);
      onToast(`已打开 ${name} 授权码专页：在网页生成并复制后切回本窗口即可自动填入`);
    } catch (e) {
      onToast(String(e));
    }
  };

  const handlePasteAppPasswordManual = async () => {
    try {
      const raw = await api.readClipboardText();
      const cleaned = extractCleanAppPasswordFromClipboard(raw) ?? raw.trim();
      if (!cleaned) {
        onToast("剪贴板为空");
        return;
      }
      setSecret(cleaned);
      setWaitingClipboardCode(false);
      setClipboardAutoCaptured(true);
      onToast("已从剪贴板填入授权码");
    } catch {
      onToast("无法读取剪贴板，请直接在输入框 Ctrl+V 粘贴");
    }
  };

  useEffect(() => {
    if (!waitingClipboardCode) return;
    const tryCaptureFromClipboard = async () => {
      if (document.visibilityState === "hidden") return;
      try {
        const raw = (await api.readClipboardText()).trim();
        if (!raw || raw === baselineClipRef.current) return;
        const cleaned = extractCleanAppPasswordFromClipboard(raw);
        if (!cleaned) return;
        setSecret(cleaned);
        setWaitingClipboardCode(false);
        setClipboardAutoCaptured(true);
        onToast(
          resolvedSuggestion?.preset.name
            ? `✨ 已自动识别并填入刚复制的 ${resolvedSuggestion.preset.name} 授权码`
            : "✨ 已自动识别并填入刚复制的授权码",
        );
      } catch {
        // ignore clipboard transient failure
      }
    };
    window.addEventListener("focus", tryCaptureFromClipboard);
    document.addEventListener("visibilitychange", tryCaptureFromClipboard);
    return () => {
      window.removeEventListener("focus", tryCaptureFromClipboard);
      document.removeEventListener("visibilitychange", tryCaptureFromClipboard);
    };
  }, [waitingClipboardCode, resolvedSuggestion, onToast]);

  // 根据邮箱后缀（精确匹配 + 全球地区后缀家族 + 自定义企业域名 DNS MX 智能识别）自动填充服务商参数
  useEffect(() => {
    const cleanEmail = email.trim().toLowerCase();
    const domain = cleanEmail.split("@")[1]?.trim().toLowerCase();
    if (!domain || !domain.includes(".")) {
      if (!cleanEmail || !domain) {
        if (!initial) {
          manualServerEditedRef.current = false;
        }
        lastAutoDomainRef.current = "";
      }
      setResolvedSuggestion(null);
      setResolvingMx(false);
      return;
    }

    if (
      !initial &&
      lastAutoDomainRef.current &&
      domain !== lastAutoDomainRef.current
    ) {
      manualServerEditedRef.current = false;
    }
    lastAutoDomainRef.current = domain;

    const applyPresetToForm = (found: ProviderPreset) => {
      if (initial || manualServerEditedRef.current) return;
      setPortDraft(null);
      setSmtpPortDraft(null);
      setProvider(found.key);
      if (authMode === "oauth" && found.key === "outlook") {
        setProtocol("graph");
        setHost("");
        setPort(0);
      } else {
        setProtocol("imap");
        setHost(found.imapHost);
        setPort(found.imapPort);
        setSecurity(found.imapSecurity);
      }
      setSmtpHost(found.smtpHost);
      setSmtpPort(found.smtpPort);
      setSmtpSecurity(found.smtpSecurity);
    };

    const exact = presets.find((p) => p.domain === domain);
    if (exact) {
      setResolvingMx(false);
      setResolvedSuggestion({
        preset: exact,
        source: "preset",
        matchedMx: null,
      });
      applyPresetToForm(exact);
      return;
    }

    // 临时占位默认主机，同时后台发起地区后缀家族 + DNS MX 企业邮探测（已手填自定义服务器参数时保留不覆盖）
    if (!initial && !manualServerEditedRef.current) {
      setPortDraft(null);
      setSmtpPortDraft(null);
      setProvider("custom");
      setHost(`imap.${domain}`);
      setPort(993);
      setSecurity("ssl");
      setSmtpHost(`smtp.${domain}`);
      setSmtpPort(465);
    }

    let cancelled = false;
    setResolvingMx(true);
    const timer = window.setTimeout(async () => {
      try {
        const sug = await api.resolveEmailProvider(cleanEmail);
        if (cancelled) return;
        setResolvedSuggestion(sug);
        if (sug) {
          applyPresetToForm(sug.preset);
        }
      } catch {
        if (!cancelled) setResolvedSuggestion(null);
      } finally {
        if (!cancelled) setResolvingMx(false);
      }
    }, 200);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [email, authMode, initial, presets]);

  const buildPayload = (): EmailAccount => {
    const domain = email.split("@")[1]?.trim().toLowerCase() || "";
    const found =
      resolvedSuggestion?.preset ?? presets.find((p) => p.domain === domain);
    const resolvedProvider =
      provider === "auto" || provider === "custom"
        ? found
          ? found.key
          : "custom"
        : provider;
    const isGraph = protocol === "graph";
    const isHmeVirtual = isICloudHmeAccount(initial);
    const resolvedRecvPort = clampIntOrFallback(
      portDraft ?? port,
      1,
      65535,
      protocol === "pop3" ? 995 : 993,
    );
    const resolvedSmtpPort = clampIntOrFallback(
      smtpPortDraft ?? smtpPort,
      1,
      65535,
      smtpSecurity === "starttls" ? 587 : 465,
    );

    return {
      accountId: initial?.accountId ?? null,
      email: email.trim().toLowerCase(),
      provider: isHmeVirtual ? initial?.provider ?? "icloud" : resolvedProvider,
      protocol: isHmeVirtual ? initial?.protocol ?? protocol : protocol,
      host: isHmeVirtual
        ? initial?.host ?? host.trim()
        : isGraph
          ? ""
          : host.trim(),
      port: isHmeVirtual
        ? initial?.port ?? resolvedRecvPort
        : isGraph
          ? 0
          : resolvedRecvPort,
      security,
      username: email.trim().toLowerCase(),
      secret: secret.trim(),
      refreshToken: authMode === "password" ? "" : refreshToken.trim(),
      clientId: isHmeVirtual
        ? initial?.clientId ?? clientId.trim()
        : authMode === "password"
          ? ""
          : clientId.trim(),
      tenant: tenant.trim() || "common",
      oauthProvider: isHmeVirtual
        ? "icloud_hme"
        : authMode === "oauth"
          ? resolvedProvider === "gmail"
            ? "google"
            : "microsoft"
          : "",
      smtpHost: smtpHost.trim(),
      smtpPort: smtpHost.trim() ? resolvedSmtpPort : 0,
      smtpSecurity,
      proxyId,
      webAuthStatus: initial?.webAuthStatus ?? "not_configured",
      totpSecret: totpSecret.trim(),
      hasTotp: Boolean(totpSecret.trim()),
      hasOauth: isHmeVirtual ? false : authMode === "oauth",
      realtimeIdle:
        !isHmeVirtual && protocol === "imap" ? realtimeIdle : false,
      note: note.trim(),
      groupId,
      tags: initial?.tags ?? [],
      status: initial?.status ?? "disconnected",
      statusLabel: initial?.statusLabel ?? "未连接",
      statusDetail: initial?.statusDetail ?? "",
      lastFetchAt: initial?.lastFetchAt ?? null,
      createdAt: initial?.createdAt ?? null,
      updatedAt: initial?.updatedAt ?? null,
    };
  };

  const handleTest = async () => {
    setTesting(true);
    try {
      const msg = await api.testAccountConnection(buildPayload());
      onToast(msg);
    } catch (e) {
      onToast(`连接测试失败：${String(e)}`);
    } finally {
      setTesting(false);
    }
  };

  const handleSave = async () => {
    setSaving(true);
    try {
      await api.addOrUpdateAccount(buildPayload());
      onToast("邮箱账号已安全加密保存");
      onSaved();
      onClose();
    } catch (e) {
      onToast(`保存失败：${String(e)}`);
    } finally {
      setSaving(false);
    }
  };

  return (
    <ModalShell onClose={onClose} maxWidthClass="max-w-xl">
      <div className="flex items-center justify-between border-b border-slate-200/70 dark:border-white/[0.08] px-5 py-3.5 shrink-0">
        <div className="flex items-center gap-2.5">
          {email.trim() && (
            <AvatarBadge seed={email.trim()} sizeClass="h-7 w-7 md-fs-xs" />
          )}
          <h3 className="text-sm font-bold text-slate-900 dark:text-white">
            {initial ? "编辑与查看邮箱凭据" : "添加邮箱账号"}
          </h3>
        </div>
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => setRevealCreds((v) => !v)}
            className="md-fs-xs inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-white/10 px-2 py-1 font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
          >
            {revealCreds ? (
              <Eye className="h-3.5 w-3.5" />
            ) : (
              <EyeOff className="h-3.5 w-3.5" />
            )}
            {revealCreds ? "明文显示中" : "显示明文"}
          </button>
          {email.trim() && (
            <button
              type="button"
              onClick={() =>
                copyField(
                  formatAccountCredentialLine(buildPayload()),
                  "完整账号凭据串",
                )
              }
              className="md-active-pill md-text-accent md-fs-xs inline-flex items-center gap-1 rounded-lg border px-2 py-1 font-semibold transition cursor-pointer"
            >
              <Copy className="h-3 w-3" />
              复制整串
            </button>
          )}
          <button
            onClick={onClose}
            className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 transition cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      <div className="flex-1 min-h-0 overflow-y-auto p-5 space-y-3.5 text-xs">
        {/* 顶置一级快捷入口：免手填账密，直接网页登录微软账号自动抓取邮箱 + Refresh Token 并入库 */}
        {!initial && (
          <div className="rounded-2xl border border-sky-500/25 bg-gradient-to-r from-sky-500/[0.08] via-blue-500/[0.06] to-indigo-500/[0.08] p-3.5 space-y-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="min-w-0">
                <div className="flex items-center gap-1.5 font-bold text-slate-900 dark:text-white">
                  <Zap className="h-3.5 w-3.5 text-sky-500 shrink-0" />
                  <span>免填账密 · 登录微软邮箱一键自动添加</span>
                </div>
                <div className="md-fs-xs mt-0.5 text-slate-500 dark:text-slate-400">
                  支持 @outlook.* / @hotmail.* / @live.* 各国后缀及 Microsoft 365，登录后自动获取 Token 入库并可随时导出
                </div>
              </div>
              <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.96 }}
                  disabled={oauthBusy}
                  onClick={() => handleIsolatedWebviewLogin("microsoft")}
                  title="启动独立无痕 Cookie + 遵循代理路由的内嵌浏览器登录，防串号、防直连泄露本机 IP"
                  className="inline-flex items-center gap-1.5 rounded-xl bg-sky-600 px-3 py-1.5 text-xs font-bold text-white shadow-2xs hover:bg-sky-500 disabled:opacity-40 transition cursor-pointer whitespace-nowrap"
                >
                  <ShieldCheck className="h-3.5 w-3.5 shrink-0" />
                  {oauthBusy ? "等待授权…" : "隔离代理内嵌登录"}
                </motion.button>
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.96 }}
                  disabled={oauthBusy}
                  onClick={() => handleBrowserPkceLogin("microsoft")}
                  className="inline-flex items-center gap-1 rounded-xl border border-sky-500/30 bg-white/85 dark:bg-white/[0.07] px-2.5 py-1.5 text-xs font-semibold text-sky-700 dark:text-sky-300 hover:bg-white dark:hover:bg-white/12 disabled:opacity-40 transition cursor-pointer whitespace-nowrap"
                >
                  <ExternalLink className="h-3.5 w-3.5 shrink-0" />
                  系统浏览器登录
                </motion.button>
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.96 }}
                  disabled={oauthBusy}
                  onClick={handleStartDeviceCodeLogin}
                  title="生成一次性设备码，可在任意独立浏览器/指纹浏览器中登录授权"
                  className="inline-flex items-center gap-1 rounded-xl border border-sky-500/30 bg-white/85 dark:bg-white/[0.07] px-2.5 py-1.5 text-xs font-semibold text-sky-700 dark:text-sky-300 hover:bg-white dark:hover:bg-white/12 disabled:opacity-40 transition cursor-pointer whitespace-nowrap"
                >
                  <KeyRound className="h-3.5 w-3.5 shrink-0" />
                  设备码登录
                </motion.button>
              </div>
            </div>

            {deviceChallenge && authMode === "password" && (
              <div className="flex items-center justify-between gap-2 rounded-xl border border-emerald-500/25 bg-emerald-500/10 px-3 py-2">
                <div className="flex items-center gap-2">
                  <span className="font-semibold text-emerald-800 dark:text-emerald-300">
                    请在打开的网页输入设备码完成授权：
                  </span>
                  <CopyChip
                    value={deviceChallenge.userCode}
                    onCopied={(v) => onToast(`已复制设备码 ${v}`)}
                  />
                </div>
                <button
                  type="button"
                  onClick={() => setDeviceChallenge(null)}
                  className="md-fs-xs text-slate-500 hover:underline cursor-pointer"
                >
                  取消
                </button>
              </div>
            )}
          </div>
        )}

        <div className="grid grid-cols-1 sm:grid-cols-4 gap-3">
          <div className="sm:col-span-2">
            <div className="mb-1 flex items-center justify-between gap-1.5">
              <label className="font-semibold text-slate-700 dark:text-slate-300">
                邮箱地址
              </label>
              {resolvingMx ? (
                <span className="md-fs-2xs text-slate-400 animate-pulse">
                  正在通过 MX 识别邮局…
                </span>
              ) : resolvedSuggestion ? (
                <span className="md-fs-2xs inline-flex items-center gap-1 rounded-md bg-emerald-500/12 px-1.5 py-0.5 font-semibold text-emerald-700 dark:text-emerald-300">
                  <CheckCircle2 className="h-3 w-3 shrink-0" />
                  {resolvedSuggestion.source === "mx_record"
                    ? `MX 识别：${resolvedSuggestion.preset.name}`
                    : resolvedSuggestion.source === "regional_family"
                      ? `地区后缀：${resolvedSuggestion.preset.name}`
                      : `已匹配：${resolvedSuggestion.preset.name}`}
                </span>
              ) : null}
            </div>
            <input
              autoFocus={!initial && !isWarmup}
              value={email}
              onChange={(e) => setEmail(e.target.value)}
              placeholder="支持 @icloud / @yahoo / @mail.ru / @yandex / @outlook.jp / 企业域名…"
              className={INPUT_CLS}
            />
          </div>
          <div>
            <label className="block mb-1 font-semibold text-slate-700 dark:text-slate-300">
              所属分组
            </label>
            <UiSelect
              className="w-full"
              value={groupId != null ? String(groupId) : ""}
              onChange={(val) => setGroupId(val ? Number(val) : null)}
              options={[
                { value: "", label: "未分组" },
                ...groups.map((g) => ({
                  value: String(g.groupId!),
                  label: g.name,
                })),
              ]}
            />
          </div>
          <div>
            <label className="block mb-1 font-semibold text-slate-700 dark:text-slate-300">
              固定代理
            </label>
            <UiSelect
              className="w-full"
              value={proxyId != null ? String(proxyId) : ""}
              onChange={(val) => setProxyId(val ? Number(val) : null)}
              options={[
                { value: "", label: "不绑定" },
                ...proxies.map((p) => ({
                  value: String(p.proxyId!),
                  label: p.name || `${p.host}:${p.port}`,
                })),
              ]}
            />
          </div>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
          <div>
            <label className="block mb-1 font-semibold text-slate-700 dark:text-slate-300">
              认证方式
            </label>
            <UiSelect
              className="w-full"
              value={authMode}
              onChange={(val) => {
                const m = val as "password" | "oauth";
                setAuthMode(m);
                if (m === "password" && protocol === "graph") {
                  // 从 Graph OAuth2 切回密码/应用专用授权码模式时，自动回退为 IMAP 并补齐默认收发服务器参数
                  setProtocol("imap");
                  setPortDraft(null);
                  setSmtpPortDraft(null);
                  const cleanDomain =
                    email.trim().toLowerCase().split("@")[1]?.trim() || "";
                  const matchedPreset =
                    resolvedSuggestion?.preset ??
                    (cleanDomain
                      ? presets.find((p) => p.domain === cleanDomain)
                      : undefined) ??
                    (provider && provider !== "auto" && provider !== "custom"
                      ? presets.find((p) => p.key === provider)
                      : undefined);
                  const isMicrosoftMail =
                    provider === "outlook" ||
                    /^(outlook|hotmail|live|msn)\./i.test(cleanDomain) ||
                    cleanDomain.endsWith(".onmicrosoft.com");
                  if (matchedPreset && matchedPreset.imapHost) {
                    setHost(matchedPreset.imapHost);
                    setPort(matchedPreset.imapPort || 993);
                    setSecurity(matchedPreset.imapSecurity || "ssl");
                    if (!smtpHost.trim()) {
                      setSmtpHost(
                        matchedPreset.smtpHost ||
                          (isMicrosoftMail ? "smtp-mail.outlook.com" : ""),
                      );
                      setSmtpPort(
                        matchedPreset.smtpPort ||
                          (isMicrosoftMail ? 587 : 465),
                      );
                      setSmtpSecurity(
                        matchedPreset.smtpSecurity ||
                          (isMicrosoftMail ? "starttls" : "ssl"),
                      );
                    } else if (smtpPort <= 0) {
                      setSmtpPort(smtpSecurity === "starttls" ? 587 : 465);
                    }
                  } else if (isMicrosoftMail) {
                    setHost("outlook.office365.com");
                    setPort(993);
                    setSecurity("ssl");
                    if (!smtpHost.trim()) {
                      setSmtpHost("smtp-mail.outlook.com");
                      setSmtpPort(587);
                      setSmtpSecurity("starttls");
                    } else if (smtpPort <= 0) {
                      setSmtpPort(587);
                      setSmtpSecurity("starttls");
                    }
                  } else {
                    if (!host.trim() && cleanDomain) {
                      setHost(`imap.${cleanDomain}`);
                    }
                    if (port <= 0) setPort(993);
                    setSecurity("ssl");
                    if (!smtpHost.trim() && cleanDomain) {
                      setSmtpHost(`smtp.${cleanDomain}`);
                      setSmtpPort(465);
                      setSmtpSecurity("ssl");
                    } else if (smtpPort <= 0) {
                      setSmtpPort(smtpSecurity === "starttls" ? 587 : 465);
                    }
                  }
                } else if (
                  !manualServerEditedRef.current &&
                  m === "oauth" &&
                  email.toLowerCase().includes("outlook")
                ) {
                  setProtocol("graph");
                }
              }}
              options={[
                { value: "password", label: "密码 / 应用专用授权码" },
                { value: "oauth", label: "OAuth2 (Client ID + Refresh Token)" },
              ]}
            />
          </div>
          <div>
            <label className="block mb-1 font-semibold text-slate-700 dark:text-slate-300">
              收件协议
            </label>
            <UiSelect
              className="w-full"
              value={protocol}
              onChange={(val) => {
                const p = val as ProtocolType;
                manualServerEditedRef.current = true;
                setProtocol(p);
                setPortDraft(null);
                if (p === "pop3" && port === 993) setPort(995);
                if (p === "imap" && port === 995) setPort(993);
              }}
              options={[
                { value: "imap", label: "IMAP" },
                { value: "pop3", label: "POP3" },
                { value: "graph", label: "Microsoft Graph" },
              ]}
            />
          </div>
        </div>

        {authMode === "password" ? (
          <div className="space-y-2">
            <div>
              <div className="mb-1 flex items-center justify-between gap-2">
                <div className="flex items-center gap-1.5">
                  <label className="font-semibold text-slate-700 dark:text-slate-300">
                    密码 / 应用专用授权码
                  </label>
                  {clipboardAutoCaptured && (
                    <span className="md-fs-2xs rounded bg-emerald-500/15 px-1.5 py-0.5 font-bold text-emerald-700 dark:text-emerald-300">
                      已自动回填
                    </span>
                  )}
                </div>
                <div className="flex items-center gap-2.5">
                  <button
                    type="button"
                    onClick={handlePasteAppPasswordManual}
                    className="md-text-accent md-fs-sm inline-flex items-center gap-1 font-semibold hover:underline cursor-pointer"
                  >
                    从剪贴板填入
                  </button>
                  {secret.trim() && (
                    <button
                      type="button"
                      onClick={() => copyField(secret, "密码 / 授权码")}
                      className="md-text-accent md-fs-sm inline-flex items-center gap-1 font-semibold hover:underline cursor-pointer"
                    >
                      <Copy className="h-3 w-3" /> 复制密码
                    </button>
                  )}
                </div>
              </div>
              <div className="relative">
                <input
                  type={revealCreds ? "text" : "password"}
                  value={secret}
                  onChange={(e) => {
                    setSecret(e.target.value);
                    setClipboardAutoCaptured(false);
                  }}
                  placeholder={PLATFORM_CREDENTIAL_PLACEHOLDER}
                  className={`${INPUT_CLS} pr-9 font-mono`}
                />
                <button
                  type="button"
                  onClick={() => setRevealCreds((v) => !v)}
                  title={revealCreds ? "点击隐藏密码" : "点击小眼睛查看明文"}
                  className="absolute right-2.5 top-1/2 -translate-y-1/2 rounded-md p-1 text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 transition cursor-pointer"
                >
                  {revealCreds ? (
                    <Eye className="h-3.5 w-3.5" />
                  ) : (
                    <EyeOff className="h-3.5 w-3.5" />
                  )}
                </button>
              </div>
            </div>

            {/* 针对当前已识别邮箱服务商的官方授权码直达向导 + 切回窗口自动捕获剪贴板 */}
            {resolvedSuggestion &&
              (resolvedSuggestion.preset.appPasswordUrl ||
                resolvedSuggestion.preset.appPasswordHint) && (
                <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-slate-200/85 dark:border-white/10 bg-slate-50/85 dark:bg-white/[0.03] px-3 py-2">
                  <div className="md-fs-xs flex-1 min-w-[13rem] text-slate-600 dark:text-slate-300 leading-relaxed">
                    {waitingClipboardCode ? (
                      <span className="font-semibold text-emerald-700 dark:text-emerald-300">
                        {`● 正在监听剪贴板：请在浏览器复制新生成的 ${resolvedSuggestion.preset.name} 授权码，切回本窗口即可自动填入…`}
                      </span>
                    ) : (
                      resolvedSuggestion.preset.appPasswordHint ||
                      `前往 ${resolvedSuggestion.preset.name} 安全中心开启 IMAP 并生成客户端专用密码`
                    )}
                  </div>
                  {resolvedSuggestion.preset.key === "outlook" ? (
                    <button
                      type="button"
                      disabled={oauthBusy}
                      onClick={() => handleBrowserPkceLogin("microsoft")}
                      className="md-active-pill md-text-accent md-fs-xs shrink-0 inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 font-bold hover:opacity-90 transition cursor-pointer whitespace-nowrap"
                    >
                      <ExternalLink className="h-3 w-3" />
                      一键微软登录拿 Token
                    </button>
                  ) : resolvedSuggestion.preset.appPasswordUrl ? (
                    <button
                      type="button"
                      onClick={() =>
                        handleOpenOfficialAppPasswordPage(
                          resolvedSuggestion.preset.appPasswordUrl!,
                          resolvedSuggestion.preset.name,
                        )
                      }
                      className="md-active-pill md-text-accent md-fs-xs shrink-0 inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 font-bold hover:opacity-90 transition cursor-pointer whitespace-nowrap"
                    >
                      <ExternalLink className="h-3 w-3" />
                      去官方专页生成授权码
                    </button>
                  ) : null}
                </div>
              )}
          </div>
        ) : (
          <div className="space-y-2.5 rounded-xl border border-slate-200/80 dark:border-white/10 bg-slate-50/50 dark:bg-white/[0.02] p-3">
            {/* OAuth2 浏览器一键授权向导 */}
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-blue-500/20 bg-blue-500/8 p-2.5">
              <div className="text-[11px] font-semibold text-blue-700 dark:text-sky-300">
                免手填令牌：一键拉起浏览器完成 OAuth2 登录
              </div>
              <div className="flex flex-wrap items-center gap-1.5">
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.96 }}
                  disabled={oauthBusy}
                  onClick={() => handleIsolatedWebviewLogin("microsoft")}
                  className="inline-flex items-center gap-1 rounded-lg bg-sky-600 px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-sky-500 disabled:opacity-40 cursor-pointer"
                >
                  <ShieldCheck className="h-3 w-3" />
                  隔离代理内嵌登录
                </motion.button>
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.96 }}
                  disabled={oauthBusy}
                  onClick={() => handleBrowserPkceLogin("microsoft")}
                  className="inline-flex items-center gap-1 rounded-lg border border-blue-500/30 bg-white/80 dark:bg-white/10 px-2.5 py-1 text-[11px] font-semibold text-blue-700 dark:text-sky-300 hover:bg-white disabled:opacity-40 cursor-pointer"
                >
                  <ExternalLink className="h-3 w-3" />
                  系统浏览器
                </motion.button>
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.96 }}
                  disabled={oauthBusy}
                  onClick={handleStartDeviceCodeLogin}
                  className="inline-flex items-center gap-1 rounded-lg border border-blue-500/30 bg-white/80 dark:bg-white/10 px-2.5 py-1 text-[11px] font-semibold text-blue-700 dark:text-sky-300 hover:bg-white disabled:opacity-40 cursor-pointer"
                >
                  <KeyRound className="h-3 w-3" />
                  Microsoft 设备码
                </motion.button>
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.96 }}
                  disabled={oauthBusy}
                  onClick={() => handleIsolatedWebviewLogin("google")}
                  className="inline-flex items-center gap-1 rounded-lg border border-rose-500/30 bg-rose-500/10 px-2.5 py-1 text-[11px] font-semibold text-rose-700 dark:text-rose-300 hover:bg-rose-500/20 disabled:opacity-40 cursor-pointer"
                >
                  <ShieldCheck className="h-3 w-3" />
                  Google 隔离登录
                </motion.button>
              </div>
            </div>

            {deviceChallenge && (
              <div className="flex items-center justify-between gap-2 rounded-xl border border-emerald-500/25 bg-emerald-500/10 p-2.5">
                <div className="flex items-center gap-2">
                  <span className="font-semibold text-emerald-800 dark:text-emerald-300">
                    等待浏览器输入设备码：
                  </span>
                  <CopyChip
                    value={deviceChallenge.userCode}
                    onCopied={(v) => onToast(`已复制设备码 ${v}`)}
                  />
                </div>
                <button
                  type="button"
                  onClick={() => setDeviceChallenge(null)}
                  className="text-[11px] text-slate-500 hover:underline cursor-pointer"
                >
                  取消等待
                </button>
              </div>
            )}

            <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
              <div className="sm:col-span-2">
                <div className="mb-1 flex items-center justify-between gap-2">
                  <label className="font-semibold">
                    Client ID（留空默认使用 Microsoft 公共客户端 ID）
                  </label>
                  {clientId.trim() && (
                    <button
                      type="button"
                      onClick={() => copyField(clientId, "Client ID")}
                      className="md-text-accent md-fs-sm inline-flex items-center gap-1 font-semibold hover:underline cursor-pointer"
                    >
                      <Copy className="h-3 w-3" /> 复制
                    </button>
                  )}
                </div>
                <input
                  value={clientId}
                  onChange={(e) => setClientId(e.target.value)}
                  placeholder="9e5f94bc-e8a4-4e73-b8be-63364c29d753"
                  className={`${INPUT_CLS} font-mono`}
                />
              </div>
              <div>
                <label className="block mb-1 font-semibold">Tenant</label>
                <input
                  value={tenant}
                  onChange={(e) => setTenant(e.target.value)}
                  placeholder="common"
                  className={INPUT_CLS}
                />
              </div>
            </div>
            <div>
              <div className="mb-1 flex items-center justify-between gap-2">
                <label className="font-semibold">Refresh Token</label>
                <div className="flex items-center gap-2.5">
                  {initial?.accountId && refreshToken.trim() && (
                    <button
                      type="button"
                      onClick={async () => {
                        try {
                          onToast("正在向微软请求并刷新最新 OAuth Token…");
                          const out = await api.refreshOauthTokensBatch(
                            [initial.accountId!],
                            false,
                          );
                          const hit = out.items[0];
                          if (hit?.ok) {
                            if (hit.refreshToken) {
                              setRefreshToken(hit.refreshToken);
                            }
                            onSaved();
                            onToast(
                              hit.rotated
                                ? "✨ 已成功获取并保存微软最新滚动签发的 Refresh Token"
                                : "✅ OAuth Token 刷新校验成功（当前已是最新）",
                            );
                          } else {
                            onToast(
                              `刷新 Token 失败：${hit?.error || "鉴权未通过"}`,
                            );
                          }
                        } catch (err) {
                          onToast(`刷新 Token 失败：${String(err)}`);
                        }
                      }}
                      className="inline-flex items-center gap-1 md-fs-sm font-semibold text-emerald-600 dark:text-emerald-400 hover:underline cursor-pointer"
                    >
                      <RefreshCw className="h-3 w-3" /> 刷新获取最新 Token
                    </button>
                  )}
                  {refreshToken.trim() && (
                    <button
                      type="button"
                      onClick={() => copyField(refreshToken, "Refresh Token")}
                      className="md-text-accent md-fs-sm inline-flex items-center gap-1 font-semibold hover:underline cursor-pointer"
                    >
                      <Copy className="h-3 w-3" /> 复制 Refresh Token
                    </button>
                  )}
                </div>
              </div>
              <div className="relative">
                <input
                  type={revealCreds ? "text" : "password"}
                  value={refreshToken}
                  onChange={(e) => setRefreshToken(e.target.value)}
                  placeholder="OAuth2 Refresh Token"
                  className={`${INPUT_CLS} pr-9 font-mono`}
                />
                <button
                  type="button"
                  onClick={() => setRevealCreds((v) => !v)}
                  title={revealCreds ? "点击隐藏 Token" : "点击小眼睛查看明文"}
                  className="absolute right-2.5 top-1/2 -translate-y-1/2 rounded-md p-1 text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 transition cursor-pointer"
                >
                  {revealCreds ? (
                    <Eye className="h-3.5 w-3.5" />
                  ) : (
                    <EyeOff className="h-3.5 w-3.5" />
                  )}
                </button>
              </div>
            </div>
            <div>
              <div className="mb-1 flex items-center justify-between gap-2">
                <label className="font-semibold text-slate-600 dark:text-slate-300">
                  邮箱登录密码 / 备用密码（可选，随四件套自动保存与导出）
                </label>
                {secret.trim() && (
                  <button
                    type="button"
                    onClick={() => copyField(secret, "邮箱登录密码")}
                    className="md-text-accent md-fs-sm inline-flex items-center gap-1 font-semibold hover:underline cursor-pointer"
                  >
                    <Copy className="h-3 w-3" /> 复制密码
                  </button>
                )}
              </div>
              <div className="relative">
                <input
                  type={revealCreds ? "text" : "password"}
                  value={secret}
                  onChange={(e) => setSecret(e.target.value)}
                  placeholder="可保存邮箱原始网页登录密码以便随时查看与完整导出"
                  className={`${INPUT_CLS} pr-9 font-mono`}
                />
                <button
                  type="button"
                  onClick={() => setRevealCreds((v) => !v)}
                  title={revealCreds ? "点击隐藏密码" : "点击小眼睛查看明文"}
                  className="absolute right-2.5 top-1/2 -translate-y-1/2 rounded-md p-1 text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 transition cursor-pointer"
                >
                  {revealCreds ? (
                    <Eye className="h-3.5 w-3.5" />
                  ) : (
                    <EyeOff className="h-3.5 w-3.5" />
                  )}
                </button>
              </div>
            </div>
          </div>
        )}

        <AnimatePresence initial={false}>
          {protocol !== "graph" && (
            <motion.div
              initial={{ opacity: 0, height: 0 }}
              animate={{ opacity: 1, height: "auto" }}
              exit={{ opacity: 0, height: 0 }}
              transition={{ duration: 0.18, ease: [0.22, 1, 0.36, 1] }}
              className="overflow-hidden"
            >
              <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5 rounded-xl border border-slate-200/80 dark:border-white/10 bg-slate-50/50 dark:bg-white/[0.02] p-3">
                <div>
                  <label className="block mb-1 font-semibold">收件服务器</label>
                  <input
                    value={host}
                    onChange={(e) => {
                      manualServerEditedRef.current = true;
                      setHost(e.target.value);
                    }}
                    placeholder="imap.example.com"
                    className={INPUT_CLS}
                  />
                </div>
                <div>
                  <label className="block mb-1 font-semibold">端口</label>
                  <input
                    type="text"
                    inputMode="numeric"
                    value={portDraft ?? String(port)}
                    onChange={(e) => {
                      manualServerEditedRef.current = true;
                      const cleaned = e.target.value.replace(/[^\d]/g, "");
                      setPortDraft(cleaned);
                      if (cleaned !== "") {
                        const n = Number(cleaned);
                        if (n >= 1 && n <= 65535) setPort(n);
                      }
                    }}
                    onBlur={() => {
                      const resolved = clampIntOrFallback(
                        portDraft ?? port,
                        1,
                        65535,
                        protocol === "pop3" ? 995 : 993,
                      );
                      setPort(resolved);
                      setPortDraft(null);
                    }}
                    placeholder={protocol === "pop3" ? "995" : "993"}
                    className={`${INPUT_CLS} tabular-nums`}
                  />
                </div>
                <div>
                  <label className="block mb-1 font-semibold">连接加密</label>
                  <UiSelect
                    className="w-full"
                    value={security}
                    onChange={(val) => {
                      manualServerEditedRef.current = true;
                      setSecurity(val as SecurityMode);
                    }}
                    options={[
                      { value: "ssl", label: "SSL / TLS" },
                      { value: "starttls", label: "STARTTLS" },
                      { value: "plain", label: "无加密" },
                    ]}
                  />
                </div>
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        <div className="grid grid-cols-1 sm:grid-cols-3 gap-2.5 rounded-xl border border-slate-200/80 dark:border-white/10 bg-slate-50/50 dark:bg-white/[0.02] p-3">
          <div>
            <label className="block mb-1 font-semibold">SMTP 服务器（可选）</label>
            <input
              value={smtpHost}
              onChange={(e) => {
                manualServerEditedRef.current = true;
                setSmtpHost(e.target.value);
              }}
              placeholder="smtp.example.com"
              className={INPUT_CLS}
            />
          </div>
          <div>
            <label className="block mb-1 font-semibold">SMTP 端口</label>
            <input
              type="text"
              inputMode="numeric"
              value={smtpPortDraft ?? String(smtpPort)}
              onChange={(e) => {
                manualServerEditedRef.current = true;
                const cleaned = e.target.value.replace(/[^\d]/g, "");
                setSmtpPortDraft(cleaned);
                if (cleaned !== "") {
                  const n = Number(cleaned);
                  if (n >= 1 && n <= 65535) setSmtpPort(n);
                }
              }}
              onBlur={() => {
                const resolved = clampIntOrFallback(
                  smtpPortDraft ?? smtpPort,
                  1,
                  65535,
                  smtpSecurity === "starttls" ? 587 : 465,
                );
                setSmtpPort(resolved);
                setSmtpPortDraft(null);
              }}
              placeholder={smtpSecurity === "starttls" ? "587" : "465"}
              className={`${INPUT_CLS} tabular-nums`}
            />
          </div>
          <div>
            <label className="block mb-1 font-semibold">SMTP 加密</label>
            <UiSelect
              className="w-full"
              value={smtpSecurity}
              onChange={(val) => {
                manualServerEditedRef.current = true;
                const nextSec = val as SecurityMode;
                setSmtpSecurity(nextSec);
                setSmtpPortDraft(null);
                if (nextSec === "starttls" && smtpPort === 465) {
                  setSmtpPort(587);
                } else if (nextSec === "ssl" && smtpPort === 587) {
                  setSmtpPort(465);
                }
              }}
              options={[
                { value: "ssl", label: "SSL / TLS (465)" },
                { value: "starttls", label: "STARTTLS (587)" },
                { value: "plain", label: "无加密" },
              ]}
            />
          </div>
        </div>

        <div>
          <div className="mb-1 flex items-center justify-between gap-2">
            <label className="font-semibold text-slate-700 dark:text-slate-300">
              2FA TOTP 密钥（可选，Base32）
            </label>
            {totpSecret.trim() && (
              <button
                type="button"
                onClick={() => copyField(totpSecret, "2FA TOTP 密钥")}
                className="md-text-accent md-fs-sm inline-flex items-center gap-1 font-semibold hover:underline cursor-pointer"
              >
                <Copy className="h-3 w-3" /> 复制密钥
              </button>
            )}
          </div>
          <div className="relative">
            <input
              type={revealCreds ? "text" : "password"}
              value={totpSecret}
              onChange={(e) => setTotpSecret(e.target.value)}
              placeholder="配置后可右键一键复制 6 位动态码（30 秒自动清剪贴板）"
              className={`${INPUT_CLS} pr-9 font-mono`}
            />
            <button
              type="button"
              onClick={() => setRevealCreds((v) => !v)}
              title={revealCreds ? "点击隐藏密钥" : "点击小眼睛查看明文"}
              className="absolute right-2.5 top-1/2 -translate-y-1/2 rounded-md p-1 text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 transition cursor-pointer"
            >
              {revealCreds ? (
                <Eye className="h-3.5 w-3.5" />
              ) : (
                <EyeOff className="h-3.5 w-3.5" />
              )}
            </button>
          </div>
        </div>

        <div>
          <label className="block mb-1 font-semibold text-slate-700 dark:text-slate-300">
            备注 / 用途说明（可选，支持表格内直接展示与搜索）
          </label>
          <input
            value={note}
            onChange={(e) => setNote(e.target.value)}
            maxLength={240}
            placeholder="例如：主力工作号 / 已绑 ChatGPT / 2027-06 到期"
            className={INPUT_CLS}
          />
        </div>

        {protocol === "imap" && (
          <div
            onClick={() => setRealtimeIdle((v) => !v)}
            className="flex items-center justify-between gap-3 rounded-xl border border-emerald-500/20 bg-emerald-500/8 p-3 text-emerald-800 dark:text-emerald-300 font-medium cursor-pointer select-none"
          >
            <div className="flex items-center gap-2 min-w-0">
              <Zap className="h-3.5 w-3.5 fill-current shrink-0" />
              <span>
                启用「秒级接码模式 (IMAP IDLE 长连接实时推送)」— 新验证码到达 1 秒内弹窗并自动复制
              </span>
            </div>
            <UiSwitch checked={realtimeIdle} onChange={setRealtimeIdle} />
          </div>
        )}
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2 border-t border-slate-200/70 dark:border-white/[0.08] px-5 py-3 bg-slate-50/60 dark:bg-white/[0.02] shrink-0">
        <motion.button
          whileTap={{ scale: 0.96 }}
          disabled={testing || !email.trim()}
          onClick={handleTest}
          className="rounded-xl border border-slate-200 dark:border-white/10 px-3.5 py-1.5 text-xs font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 disabled:opacity-40 transition cursor-pointer"
        >
          {testing ? "正在测试…" : "测试连接"}
        </motion.button>
        <div className="flex items-center gap-2">
          <button
            onClick={onClose}
            className="rounded-xl px-3.5 py-1.5 text-xs font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/6 transition cursor-pointer"
          >
            取消
          </button>
          <motion.button
            whileTap={{ scale: 0.96 }}
            disabled={saving || !email.trim()}
            onClick={handleSave}
            className="md-accent-gradient rounded-xl px-4 py-1.5 text-xs font-semibold text-white shadow-sm hover:opacity-92 disabled:opacity-40 transition cursor-pointer"
          >
            {saving ? "保存中…" : "保存账号"}
          </motion.button>
        </div>
      </div>
    </ModalShell>
  );
};

// ======================== 2. 粘贴与导入预览弹窗 ========================

export const ImportModal: React.FC<{
  initialRows?: ImportPreviewRow[] | null;
  groups: Group[];
  onClose: () => void;
  onImported: () => void;
  onToast: (msg: string) => void;
}> = ({ initialRows, groups, onClose, onImported, onToast }) => {
  useLocale();
  const isWarmup = useIsModalWarmup();
  const [pasteText, setPasteText] = useState("");
  const [rows, setRows] = useState<ImportPreviewRow[] | null>(
    initialRows ?? null,
  );
  const [selectedLines, setSelectedLines] = useState<Set<number>>(new Set());
  const [targetGroup, setTargetGroup] = useState<string>("");
  const [submitting, setSubmitting] = useState(false);
  const importScrollRef = useRef<HTMLDivElement | null>(null);
  const prevInitialRowsRef = useRef<ImportPreviewRow[] | null | undefined>(
    initialRows,
  );

  // 当弹窗已处于打开状态且外部传入新的 initialRows（例如在粘贴导入界面直接拖入 .txt / .csv 文件）时，实时同步预览行与滚动位置
  useEffect(() => {
    if (initialRows === prevInitialRowsRef.current) return;
    prevInitialRowsRef.current = initialRows;
    if (initialRows !== undefined && initialRows !== null) {
      setRows(initialRows);
      importScrollRef.current?.scrollTo({ top: 0 });
    }
  }, [initialRows]);

  const IMPORT_PREVIEW_GRID_COLS =
    "2.75rem 3.5rem minmax(11.5rem, 1.8fr) 6.2rem 5.8rem minmax(9.5rem, 1.35fr) 4.2rem minmax(9rem, 1.5fr)";

  const importVirtualizer = useVirtualizer({
    count: rows?.length ?? 0,
    getScrollElement: () => importScrollRef.current,
    getItemKey: (index) => rows?.[index]?.lineNumber ?? index,
    estimateSize: (index) => (rows?.[index]?.inlineProxy ? 54 : 40),
    measureElement: (el) => (el as HTMLElement).offsetHeight,
    overscan: 14,
  });

  const validLineNumbers = useMemo(() => {
    if (!rows) return [];
    const out: number[] = [];
    for (const r of rows) {
      if (r.account && !r.error) out.push(r.lineNumber);
    }
    return out;
  }, [rows]);

  const selectedValidCount = useMemo(
    () => validLineNumbers.filter((ln) => selectedLines.has(ln)).length,
    [validLineNumbers, selectedLines],
  );
  const allValidSelected =
    validLineNumbers.length > 0 &&
    selectedValidCount === validLineNumbers.length;
  const someValidSelected =
    selectedValidCount > 0 && selectedValidCount < validLineNumbers.length;

  const toggleAllImportRows = () => {
    if (validLineNumbers.length === 0) return;
    if (allValidSelected) {
      setSelectedLines(new Set());
    } else {
      setSelectedLines(new Set(validLineNumbers));
    }
  };

  useEffect(() => {
    if (rows) {
      const valid = new Set<number>();
      for (const r of rows) {
        if (r.account && !r.error) valid.add(r.lineNumber);
      }
      setSelectedLines(valid);
    } else {
      setSelectedLines(new Set());
    }
  }, [rows]);

  const handleParseText = async () => {
    try {
      const parsed = await api.previewImportText(pasteText);
      setRows(parsed);
    } catch (e) {
      onToast(`解析失败：${String(e)}`);
    }
  };

  const handleConfirmImport = async () => {
    if (!rows) return;
    const chosenRows = rows.filter(
      (r) => r.account && !r.error && selectedLines.has(r.lineNumber),
    );
    if (chosenRows.length === 0) {
      onToast("没有勾选可导入的有效账号");
      return;
    }
    const chosen = chosenRows.map((r) => r.account!);
    const inlineProxies = chosenRows.map((r) => r.inlineProxy ?? null);
    const proxyBindCount = inlineProxies.filter(Boolean).length;
    setSubmitting(true);
    try {
      const res = await api.confirmImportAccounts(
        chosen,
        targetGroup ? Number(targetGroup) : null,
        proxyBindCount > 0 ? inlineProxies : undefined,
      );
      onToast(
        proxyBindCount > 0
          ? `导入成功：新增 ${res.inserted}，更新 ${res.updated}，重复跳过 ${res.duplicates}（自动绑定专属代理 ${proxyBindCount} 个）`
          : `导入成功：新增 ${res.inserted}，更新 ${res.updated}，重复跳过 ${res.duplicates}`,
      );
      onImported();
      onClose();
    } catch (e) {
      onToast(`导入失败：${String(e)}`);
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <ModalShell onClose={onClose} maxWidthClass="max-w-4xl" heightClass="max-h-[84vh]">
      <div className="flex items-center justify-between border-b border-slate-200/70 dark:border-white/[0.08] px-5 py-3.5 shrink-0">
        <h3 className="text-sm font-bold text-slate-900 dark:text-white">
          {rows ? `导入映射预览（共 ${rows.length} 行）` : "智能粘贴批量导入邮箱"}
        </h3>
        <button
          onClick={onClose}
          className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 transition cursor-pointer"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      {!rows ? (
        <div className="p-5 space-y-3 text-xs flex-1 flex flex-col">
          <p className="text-slate-500 dark:text-slate-400 leading-relaxed">
            支持 <code className="rounded bg-slate-100 dark:bg-white/8 px-1.5 py-0.5">邮箱----密码/授权码</code>、
            <code className="rounded bg-slate-100 dark:bg-white/8 px-1.5 py-0.5">邮箱----密码----ClientID----RefreshToken</code>、
            <code className="rounded bg-slate-100 dark:bg-white/8 px-1.5 py-0.5">邮箱----密码----代理IP:端口:账号:密码</code>（自动绑定专属代理）或自由文本：
          </p>
          <textarea
            autoFocus={!isWarmup}
            value={pasteText}
            onChange={(e) => setPasteText(e.target.value)}
            rows={12}
            placeholder={
              "user1@qq.com----abcd1234efgh5678\nuser2@outlook.com----pass----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C510_BAY..."
            }
            className="md-input w-full flex-1 rounded-xl border border-slate-200/90 dark:border-white/10 bg-slate-50/90 dark:bg-white/[0.04] p-3.5 font-mono text-xs"
          />
          <div className="flex justify-end gap-2 pt-1">
            <button
              onClick={onClose}
              className="rounded-xl px-3.5 py-1.5 font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/6 transition cursor-pointer"
            >
              取消
            </button>
            <motion.button
              whileTap={{ scale: 0.96 }}
              disabled={!pasteText.trim()}
              onClick={handleParseText}
              className="md-accent-gradient rounded-xl px-4 py-1.5 font-semibold text-white shadow-sm hover:opacity-92 disabled:opacity-40 transition cursor-pointer"
            >
              解析预览
            </motion.button>
          </div>
        </div>
      ) : (
        <>
          <div
            ref={importScrollRef}
            className="flex-1 overflow-auto min-h-0 relative"
          >
            <div className="min-w-[52.5rem] min-h-full flex flex-col text-left text-xs">
              <div
                style={{ gridTemplateColumns: IMPORT_PREVIEW_GRID_COLS }}
                className="md-fs-sm sticky top-0 z-10 grid items-center gap-x-2 border-b border-slate-200/75 dark:border-white/[0.08] bg-slate-100/95 dark:bg-[#131b2e]/95 backdrop-blur px-3 py-2.5 font-bold text-slate-600 dark:text-slate-300 whitespace-nowrap select-none"
              >
                <div className="flex items-center">
                  <UiRowSelector
                    disabled={validLineNumbers.length === 0}
                    checked={allValidSelected}
                    indeterminate={someValidSelected}
                    onChange={toggleAllImportRows}
                    title={
                      allValidSelected
                        ? "取消全选全部有效账号"
                        : `全选全部有效可导入账号 (${validLineNumbers.length})`
                    }
                  />
                </div>
                <div>行</div>
                <div>账号</div>
                <div>服务商</div>
                <div>认证方式</div>
                <div>服务器</div>
                <div>置信度</div>
                <div>提示 / 错误</div>
              </div>

              <div
                style={{
                  height: `${importVirtualizer.getTotalSize()}px`,
                  width: "100%",
                  position: "relative",
                }}
              >
                {importVirtualizer.getVirtualItems().map((virtualRow) => {
                  const r = rows[virtualRow.index];
                  if (!r) return null;
                  const checked = selectedLines.has(r.lineNumber);
                  const acc = r.account;
                  const accountDisplayText = acc ? acc.email : r.rawMasked;
                  const serverDisplayText = acc
                    ? acc.protocol === "graph"
                      ? "Microsoft Graph"
                      : `${acc.host}:${acc.port}`
                    : "—";
                  const inlineProxyDisplayText = r.inlineProxy
                    ? `${r.inlineProxy.proxyType.toUpperCase()} ${r.inlineProxy.host}:${r.inlineProxy.port}`
                    : "";
                  return (
                    <div
                      key={r.lineNumber}
                      data-index={virtualRow.index}
                      ref={importVirtualizer.measureElement}
                      style={{
                        position: "absolute",
                        top: 0,
                        left: 0,
                        width: "100%",
                        transform: `translateY(${virtualRow.start}px)`,
                        willChange: "transform",
                        gridTemplateColumns: IMPORT_PREVIEW_GRID_COLS,
                      }}
                      className="grid items-center gap-x-2 border-b border-slate-100 dark:border-white/[0.06] px-3 py-2 hover:bg-slate-50/80 dark:hover:bg-white/[0.03] transition-colors"
                    >
                      <div className="flex items-center">
                        <UiRowSelector
                          disabled={!acc || Boolean(r.error)}
                          checked={checked}
                          onChange={() => {
                            setSelectedLines((prev) => {
                              const next = new Set(prev);
                              if (next.has(r.lineNumber)) {
                                next.delete(r.lineNumber);
                              } else {
                                next.add(r.lineNumber);
                              }
                              return next;
                            });
                          }}
                        />
                      </div>
                      <div className="text-slate-400 tabular-nums">
                        {r.lineNumber}
                      </div>
                      <div
                        data-no-i18n="true"
                        title={accountDisplayText}
                        className="min-w-0 truncate font-medium"
                      >
                        {accountDisplayText}
                      </div>
                      <div className="min-w-0">
                        {acc ? (
                          <ProviderBadge
                            provider={acc.provider}
                            oauthProvider={acc.oauthProvider}
                          />
                        ) : (
                          "—"
                        )}
                      </div>
                      <div
                        title={r.authLabel || undefined}
                        className="min-w-0 truncate"
                      >
                        {r.authLabel || "—"}
                      </div>
                      <div className="min-w-0 text-slate-500">
                        <div
                          data-no-i18n="true"
                          title={acc ? serverDisplayText : undefined}
                          className="truncate"
                        >
                          {serverDisplayText}
                        </div>
                        {r.inlineProxy && (
                          <span
                            data-no-i18n="true"
                            title={`专属代理：${inlineProxyDisplayText}`}
                            className="md-fs-2xs mt-0.5 inline-flex max-w-full items-center gap-1 rounded bg-purple-500/15 px-1.5 py-0.5 font-mono font-semibold text-purple-700 dark:text-purple-300 truncate"
                          >
                            <Globe className="h-2.5 w-2.5 shrink-0" />
                            <span className="truncate">
                              {inlineProxyDisplayText}
                            </span>
                          </span>
                        )}
                      </div>
                      <div>
                        <span
                          className={`inline-block rounded px-1.5 py-0.5 text-[10px] font-semibold ${
                            r.confidence === "high"
                              ? "bg-emerald-500/12 text-emerald-700 dark:text-emerald-300"
                              : r.confidence === "medium"
                                ? "bg-amber-500/12 text-amber-700 dark:text-amber-300"
                                : "bg-slate-500/12 text-slate-600 dark:text-slate-300"
                          }`}
                        >
                          {r.confidence === "high"
                            ? "高"
                            : r.confidence === "medium"
                              ? "中"
                              : "低"}
                        </span>
                      </div>
                      <div className="min-w-0 break-words">
                        {r.error ? (
                          <span className="text-red-600 dark:text-red-400 font-semibold">
                            {r.error}
                          </span>
                        ) : r.warnings.length > 0 ? (
                          <span className="text-amber-600 dark:text-amber-400">
                            {r.warnings.join("；")}
                          </span>
                        ) : (
                          <span className="text-emerald-600 dark:text-emerald-400 font-medium">
                            校验通过
                          </span>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3 border-t border-slate-200/70 dark:border-white/[0.08] px-5 py-3 bg-slate-50/60 dark:bg-white/[0.02] text-xs shrink-0">
            <div className="flex items-center gap-2">
              <span>导入到分组：</span>
              <UiSelect
                size="sm"
                className="w-40"
                value={targetGroup}
                onChange={setTargetGroup}
                options={[
                  { value: "", label: "未分组" },
                  ...groups.map((g) => ({
                    value: String(g.groupId!),
                    label: g.name,
                  })),
                ]}
              />
              {!initialRows && (
                <button
                  onClick={() => setRows(null)}
                  className="md-text-accent ml-2 font-medium hover:underline cursor-pointer"
                >
                  返回重新编辑文本
                </button>
              )}
            </div>
            <div className="flex items-center gap-2">
              <button
                onClick={onClose}
                className="rounded-xl px-3.5 py-1.5 font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/6 transition cursor-pointer"
              >
                取消
              </button>
              <motion.button
                whileTap={{ scale: 0.96 }}
                disabled={submitting || selectedLines.size === 0}
                onClick={handleConfirmImport}
                className="md-accent-gradient rounded-xl px-4 py-1.5 font-semibold text-white shadow-sm hover:opacity-92 disabled:opacity-40 transition cursor-pointer"
              >
                {submitting
                  ? "写入中…"
                  : `确认导入 (${selectedLines.size} 个账号)`}
              </motion.button>
            </div>
          </div>
        </>
      )}
    </ModalShell>
  );
};

// ======================== 2.5 多选邮箱账号「批量修改配置」弹窗 ========================

export const BatchEditAccountsModal: React.FC<{
  accountIds: number[];
  accounts: EmailAccount[];
  onClose: () => void;
  onSaved: () => void;
  onToast: (msg: string) => void;
}> = ({ accountIds, accounts, onClose, onSaved, onToast }) => {
  useLocale();
  const sample = useMemo(
    () => accounts.find((a) => a.accountId != null && accountIds.includes(a.accountId)) ?? null,
    [accounts, accountIds],
  );

  const [updateImap, setUpdateImap] = useState(false);
  const [protocol, setProtocol] = useState<ProtocolType>(
    sample?.protocol ?? "imap",
  );
  const [host, setHost] = useState(sample?.host ?? "");
  const [port, setPort] = useState<number>(sample?.port || 993);
  const [portDraft, setPortDraft] = useState<string | null>(null);
  const [security, setSecurity] = useState<SecurityMode>(
    sample?.security ?? "ssl",
  );

  const [updateSmtp, setUpdateSmtp] = useState(false);
  const [smtpHost, setSmtpHost] = useState(sample?.smtpHost ?? "");
  const [smtpPort, setSmtpPort] = useState<number>(sample?.smtpPort || 465);
  const [smtpPortDraft, setSmtpPortDraft] = useState<string | null>(null);
  const [smtpSecurity, setSmtpSecurity] = useState<SecurityMode>(
    sample?.smtpSecurity ?? "ssl",
  );

  const [updateSecret, setUpdateSecret] = useState(false);
  const [secret, setSecret] = useState("");
  const [revealSecret, setRevealSecret] = useState(false);

  const [updateNote, setUpdateNote] = useState(false);
  const [note, setNote] = useState("");

  const [clearOauthTokens, setClearOauthTokens] = useState(false);
  const [clearTotp, setClearTotp] = useState(false);
  const [saving, setSaving] = useState(false);

  const hasAnyPatch =
    updateImap ||
    updateSmtp ||
    updateSecret ||
    updateNote ||
    clearOauthTokens ||
    clearTotp;

  const handleApply = async () => {
    if (!hasAnyPatch) {
      onToast("请至少开启一项需要批量修改的配置开关");
      return;
    }
    if (updateImap && protocol !== "graph" && !host.trim()) {
      onToast("修改收件服务器时，请填写收件主机地址");
      return;
    }
    const resolvedRecvPort = clampIntOrFallback(
      portDraft ?? port,
      1,
      65535,
      protocol === "pop3" ? 995 : 993,
    );
    const resolvedSmtpPort = clampIntOrFallback(
      smtpPortDraft ?? smtpPort,
      1,
      65535,
      smtpSecurity === "starttls" ? 587 : 465,
    );
    setPort(resolvedRecvPort);
    setSmtpPort(resolvedSmtpPort);
    setPortDraft(null);
    setSmtpPortDraft(null);
    setSaving(true);
    try {
      const count = await api.batchPatchAccounts({
        accountIds,
        updateImap,
        protocol: updateImap ? protocol : null,
        host: host.trim(),
        port: resolvedRecvPort,
        security: updateImap ? security : null,
        updateSmtp,
        smtpHost: smtpHost.trim(),
        smtpPort: resolvedSmtpPort,
        smtpSecurity: updateSmtp ? smtpSecurity : null,
        updateSecret,
        secret,
        updateNote,
        note: note.trim(),
        clearOauthTokens,
        clearTotp,
      });
      onToast(`已批量修改 ${count} 个邮箱账号的配置`);
      onSaved();
      onClose();
    } catch (e) {
      onToast(`批量修改失败：${String(e)}`);
    } finally {
      setSaving(false);
    }
  };

  return (
    <ModalShell onClose={onClose} maxWidthClass="max-w-xl">
      <div className="flex items-center justify-between border-b border-slate-200/70 dark:border-white/[0.08] px-5 py-3.5 shrink-0">
        <div className="flex items-center gap-2.5">
          <span className="md-active-pill md-text-accent flex h-7 w-7 items-center justify-center rounded-xl border">
            <SlidersHorizontal className="h-3.5 w-3.5" />
          </span>
          <div>
            <h3 className="text-sm font-bold text-slate-900 dark:text-white">
              {`批量修改邮箱配置（已选 ${accountIds.length} 个账号）`}
            </h3>
            <p className="md-fs-2xs text-slate-500 dark:text-slate-400">
              仅开启开关的项目会被批量覆盖，未开启的项目保持各账号原值不变
            </p>
          </div>
        </div>
        <button
          onClick={onClose}
          className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 transition cursor-pointer"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="flex-1 min-h-0 overflow-y-auto p-5 space-y-3 text-xs">
        {/* 1. 收件服务器与协议 */}
        <div className="rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-50/70 dark:bg-white/[0.025] p-3.5 space-y-2.5">
          <div
            onClick={() => setUpdateImap((v) => !v)}
            className="flex items-center justify-between gap-2 cursor-pointer select-none"
          >
            <div>
              <div className="font-bold text-slate-800 dark:text-slate-100">
                批量修改收件协议与服务器
              </div>
              <div className="md-fs-2xs text-slate-500">
                适用于企业自建邮局迁移域名、切换 IMAP / POP3 / Graph 协议与端口
              </div>
            </div>
            <UiSwitch checked={updateImap} onChange={setUpdateImap} />
          </div>
          {updateImap && (
            <div className="grid grid-cols-2 sm:grid-cols-4 gap-2 pt-1">
              <UiSelect
                size="sm"
                value={protocol}
                onChange={(val) => {
                  const p = val as ProtocolType;
                  setProtocol(p);
                  setPortDraft(null);
                  if (p === "pop3" && port === 993) setPort(995);
                  if (p === "imap" && port === 995) setPort(993);
                }}
                options={[
                  { value: "imap", label: "IMAP" },
                  { value: "pop3", label: "POP3" },
                  { value: "graph", label: "Graph" },
                ]}
              />
              <input
                disabled={protocol === "graph"}
                value={host}
                onChange={(e) => setHost(e.target.value)}
                placeholder="imap.example.com"
                className={`${INPUT_CLS} sm:col-span-1 font-mono`}
              />
              <input
                type="text"
                inputMode="numeric"
                disabled={protocol === "graph"}
                value={portDraft ?? String(port)}
                onChange={(e) => {
                  const cleaned = e.target.value.replace(/[^\d]/g, "");
                  setPortDraft(cleaned);
                  if (cleaned !== "") {
                    const n = Number(cleaned);
                    if (n >= 1 && n <= 65535) setPort(n);
                  }
                }}
                onBlur={() => {
                  const resolved = clampIntOrFallback(
                    portDraft ?? port,
                    1,
                    65535,
                    protocol === "pop3" ? 995 : 993,
                  );
                  setPort(resolved);
                  setPortDraft(null);
                }}
                placeholder={protocol === "pop3" ? "995" : "993"}
                className={`${INPUT_CLS} text-center tabular-nums`}
              />
              <UiSelect
                size="sm"
                disabled={protocol === "graph"}
                value={security}
                onChange={(val) => setSecurity(val as SecurityMode)}
                options={[
                  { value: "ssl", label: "SSL / TLS" },
                  { value: "starttls", label: "STARTTLS" },
                  { value: "plain", label: "明文" },
                ]}
              />
            </div>
          )}
        </div>

        {/* 2. SMTP 发件服务器 */}
        <div className="rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-50/70 dark:bg-white/[0.025] p-3.5 space-y-2.5">
          <div
            onClick={() => setUpdateSmtp((v) => !v)}
            className="flex items-center justify-between gap-2 cursor-pointer select-none"
          >
            <div>
              <div className="font-bold text-slate-800 dark:text-slate-100">
                批量修改 SMTP 发件服务器
              </div>
              <div className="md-fs-2xs text-slate-500">
                统一调整发信主机地址、端口（465 / 587）与加密方式
              </div>
            </div>
            <UiSwitch checked={updateSmtp} onChange={setUpdateSmtp} />
          </div>
          {updateSmtp && (
            <div className="grid grid-cols-1 sm:grid-cols-3 gap-2 pt-1">
              <input
                value={smtpHost}
                onChange={(e) => setSmtpHost(e.target.value)}
                placeholder="smtp.example.com"
                className={`${INPUT_CLS} font-mono`}
              />
              <input
                type="text"
                inputMode="numeric"
                value={smtpPortDraft ?? String(smtpPort)}
                onChange={(e) => {
                  const cleaned = e.target.value.replace(/[^\d]/g, "");
                  setSmtpPortDraft(cleaned);
                  if (cleaned !== "") {
                    const n = Number(cleaned);
                    if (n >= 1 && n <= 65535) setSmtpPort(n);
                  }
                }}
                onBlur={() => {
                  const resolved = clampIntOrFallback(
                    smtpPortDraft ?? smtpPort,
                    1,
                    65535,
                    smtpSecurity === "starttls" ? 587 : 465,
                  );
                  setSmtpPort(resolved);
                  setSmtpPortDraft(null);
                }}
                placeholder={smtpSecurity === "starttls" ? "587" : "465"}
                className={`${INPUT_CLS} text-center tabular-nums`}
              />
              <UiSelect
                size="sm"
                value={smtpSecurity}
                onChange={(val) => {
                  const nextSec = val as SecurityMode;
                  setSmtpSecurity(nextSec);
                  setSmtpPortDraft(null);
                  if (nextSec === "starttls" && smtpPort === 465) {
                    setSmtpPort(587);
                  } else if (nextSec === "ssl" && smtpPort === 587) {
                    setSmtpPort(465);
                  }
                }}
                options={[
                  { value: "ssl", label: "SSL (465)" },
                  { value: "starttls", label: "STARTTLS (587)" },
                  { value: "plain", label: "明文 (25)" },
                ]}
              />
            </div>
          )}
        </div>

        {/* 3. 统一密码与统一备注 */}
        <div className="rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-50/70 dark:bg-white/[0.025] p-3.5 space-y-2.5">
          <div
            onClick={() => setUpdateSecret((v) => !v)}
            className="flex items-center justify-between gap-2 cursor-pointer select-none"
          >
            <div>
              <div className="font-bold text-slate-800 dark:text-slate-100">
                统一覆盖密码 / 应用授权码
              </div>
              <div className="md-fs-2xs text-slate-500">
                适合同批次相同初始密码的企业号或子号批量改密
              </div>
            </div>
            <UiSwitch checked={updateSecret} onChange={setUpdateSecret} />
          </div>
          {updateSecret && (
            <div className="relative pt-1">
              <input
                type={revealSecret ? "text" : "password"}
                value={secret}
                onChange={(e) => setSecret(e.target.value)}
                placeholder="输入新的统一密码（留空保存将清空密码）"
                className={`${INPUT_CLS} pr-9 font-mono`}
              />
              <button
                type="button"
                onClick={() => setRevealSecret((v) => !v)}
                className="absolute right-2.5 top-1/2 -translate-y-1/2 rounded-md p-1 text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 cursor-pointer"
              >
                {revealSecret ? (
                  <Eye className="h-3.5 w-3.5" />
                ) : (
                  <EyeOff className="h-3.5 w-3.5" />
                )}
              </button>
            </div>
          )}

          <div className="border-t border-slate-200/60 dark:border-white/[0.06] pt-2.5">
            <div
              onClick={() => setUpdateNote((v) => !v)}
              className="flex items-center justify-between gap-2 cursor-pointer select-none"
            >
              <div>
                <div className="font-bold text-slate-800 dark:text-slate-100">
                  批量设置账号备注
                </div>
                <div className="md-fs-2xs text-slate-500">
                  为所选账号打上统一批次说明（留空保存可批量清空备注）
                </div>
              </div>
              <UiSwitch checked={updateNote} onChange={setUpdateNote} />
            </div>
            {updateNote && (
              <input
                value={note}
                onChange={(e) => setNote(e.target.value)}
                placeholder="例如：2026-12 采购批次 / 已绑定业务"
                className={`${INPUT_CLS} mt-2`}
              />
            )}
          </div>
        </div>

        {/* 4. 清理失效凭据 */}
        <div className="rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-50/70 dark:bg-white/[0.025] p-3.5 space-y-2.5">
          <div
            onClick={() => setClearOauthTokens((v) => !v)}
            className="flex items-center justify-between gap-2 cursor-pointer select-none"
          >
            <div>
              <div className="font-bold text-slate-800 dark:text-slate-100">
                清空已绑定的 OAuth2 令牌（切回纯密码鉴权）
              </div>
              <div className="md-fs-2xs text-slate-500">
                清除 Refresh Token 与 Client ID，若协议为 Graph 将自动切回 IMAP
              </div>
            </div>
            <UiSwitch
              checked={clearOauthTokens}
              onChange={setClearOauthTokens}
            />
          </div>

          <div className="border-t border-slate-200/60 dark:border-white/[0.06] pt-2.5">
            <div
              onClick={() => setClearTotp((v) => !v)}
              className="flex items-center justify-between gap-2 cursor-pointer select-none"
            >
              <div>
                <div className="font-bold text-slate-800 dark:text-slate-100">
                  清空已绑定的 2FA TOTP 动态码密钥
                </div>
                <div className="md-fs-2xs text-slate-500">
                  批量移除所选账号本地存储的二步验证密钥
                </div>
              </div>
              <UiSwitch checked={clearTotp} onChange={setClearTotp} />
            </div>
          </div>
        </div>
      </div>

      <div className="flex flex-wrap justify-end gap-2 border-t border-slate-200/70 dark:border-white/[0.08] px-5 py-3 bg-slate-50/60 dark:bg-white/[0.02] text-xs shrink-0">
        <button
          onClick={onClose}
          className="rounded-xl px-3.5 py-1.5 font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/6 transition cursor-pointer"
        >
          取消
        </button>
        <motion.button
          whileTap={{ scale: 0.96 }}
          disabled={saving || !hasAnyPatch}
          onClick={handleApply}
          className="md-accent-gradient rounded-xl px-4 py-1.5 font-semibold text-white shadow-sm hover:opacity-92 disabled:opacity-40 transition cursor-pointer"
        >
          {saving ? "正在批量应用…" : `应用到 ${accountIds.length} 个账号`}
        </motion.button>
      </div>
    </ModalShell>
  );
};

const COMPOSE_TEMPLATES_STORAGE_KEY = "md.composeTemplates.v1";
const COMPOSE_DRAFT_STORAGE_KEY = "md.composeDraft.v1";

interface SavedComposeDraft {
  composeMode?: "standard" | "merge";
  toInput: string;
  ccInput: string;
  bccInput: string;
  mergeRawText?: string;
  replyTo?: string;
  importance?: "normal" | "high" | "low";
  subject: string;
  body: string;
  editorMode: "plain" | "html";
  savedAt: string;
}

function loadSavedComposeDraft(): SavedComposeDraft | null {
  try {
    const raw = localStorage.getItem(COMPOSE_DRAFT_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as SavedComposeDraft;
    if (
      parsed &&
      (parsed.toInput?.trim() ||
        parsed.ccInput?.trim() ||
        parsed.bccInput?.trim() ||
        parsed.mergeRawText?.trim() ||
        parsed.subject?.trim() ||
        parsed.body?.trim())
    ) {
      return parsed;
    }
  } catch {
    // ignore
  }
  return null;
}

const DEFAULT_COMPOSE_TEMPLATES: ComposeTemplate[] = [
  {
    id: "tpl-followup",
    name: "商务沟通与合作跟进",
    subject: "关于近期合作事项的沟通确认",
    body: "您好，\n\n感谢您的来信与支持！关于此前沟通的事项，特此跟进确认最新进展。如有任何补充资料或时间安排调整，欢迎随时回复本邮件。\n\n祝商祺！",
    isHtml: false,
  },
  {
    id: "tpl-notice",
    name: "通知与资料投递模板",
    subject: "重要通知与附件资料查收",
    body: "<p>您好：</p><p>相关资料已整理并随本邮件发送，请查收附件或核对正文信息。如遇任何问题请直接回复联系。</p><p>此致<br/>敬礼</p>",
    isHtml: true,
  },
];

function loadSavedComposeTemplates(): ComposeTemplate[] {
  try {
    const raw = localStorage.getItem(COMPOSE_TEMPLATES_STORAGE_KEY);
    if (!raw) return DEFAULT_COMPOSE_TEMPLATES;
    const parsed = JSON.parse(raw);
    if (Array.isArray(parsed)) return parsed;
  } catch {
    // ignore
  }
  return DEFAULT_COMPOSE_TEMPLATES;
}

function persistComposeTemplates(list: ComposeTemplate[]) {
  try {
    localStorage.setItem(COMPOSE_TEMPLATES_STORAGE_KEY, JSON.stringify(list));
  } catch {
    // ignore
  }
}

function blobToBase64(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const res = typeof reader.result === "string" ? reader.result : "";
      const commaIdx = res.indexOf(",");
      resolve(commaIdx >= 0 ? res.slice(commaIdx + 1) : res);
    };
    reader.onerror = () => reject(reader.error ?? new Error("读取数据失败"));
    reader.readAsDataURL(blob);
  });
}

// ======================== 3. 写邮件 / 批量轮换变量群发弹窗 ========================

function splitMailMergeLine(line: string, delimiter: "----" | "\t" | "," | ";"): string[] {
  if (delimiter === "----") {
    return line.split("----").map((c) => c.trim());
  }
  if (delimiter === "\t") {
    return line.split("\t").map((c) => c.trim());
  }
  const ch = delimiter;
  const cells: string[] = [];
  let cur = "";
  let inQuotes = false;
  for (let i = 0; i < line.length; i++) {
    const c = line[i];
    if (c === '"') {
      if (inQuotes && line[i + 1] === '"') {
        cur += '"';
        i++;
      } else {
        inQuotes = !inQuotes;
      }
    } else if (c === ch && !inQuotes) {
      cells.push(cur.trim());
      cur = "";
    } else {
      cur += c;
    }
  }
  cells.push(cur.trim());
  return cells;
}

function parseMailMergeRecipients(rawText: string): {
  rows: MailMergeRecipientRow[];
  rowRawLines: string[];
  headerRawLine: string | null;
  headerCols: string[];
  maxColCount: number;
} {
  const cleaned = rawText.replace(/^\uFEFF/, "");
  const lines = cleaned
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
  if (lines.length === 0) {
    return {
      rows: [],
      rowRawLines: [],
      headerRawLine: null,
      headerCols: [],
      maxColCount: 0,
    };
  }

  const first = lines[0];
  const delimiter: "----" | "\t" | "," | ";" = first.includes("----")
    ? "----"
    : first.includes("\t")
      ? "\t"
      : first.includes(",")
        ? ","
        : ";";

  const firstCells = splitMailMergeLine(first, delimiter);
  const secondCells =
    lines.length > 1 ? splitMailMergeLine(lines[1], delimiter) : [];
  const firstHasEmail = firstCells.some((c) => /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(c));
  const secondHasEmail = secondCells.some((c) => /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(c));
  const hasHeader = !firstHasEmail && secondHasEmail;

  const headerCols = hasHeader
    ? firstCells.map((h, idx) => h.trim() || `col${idx + 1}`)
    : [];
  const headerRawLine = hasHeader ? first : null;
  const dataLines = hasHeader ? lines.slice(1) : lines;

  const rows: MailMergeRecipientRow[] = [];
  const rowRawLines: string[] = [];
  let maxColCount = 0;

  for (const line of dataLines) {
    const cells = splitMailMergeLine(line, delimiter);
    const emailIdx = cells.findIndex((c) => /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(c));
    if (emailIdx < 0) continue;
    const to = cells[emailIdx];
    const vars: Record<string, string> = {};
    headerCols.forEach((hName, idx) => {
      if (hName && cells[idx] !== undefined) {
        vars[hName] = cells[idx];
      }
    });
    maxColCount = Math.max(maxColCount, cells.length);
    rows.push({
      to,
      vars,
      cols: cells,
    });
    rowRawLines.push(line);
  }

  return { rows, rowRawLines, headerRawLine, headerCols, maxColCount };
}

export const ComposeModal: React.FC<{
  senderAccounts: EmailAccount[];
  allAccounts?: EmailAccount[];
  initialSeed?: ComposeInitialSeed | null;
  emailDarkAdapt?: boolean;
  themeId?: ThemeId;
  zIndexClass?: string;
  onSent?: () => void;
  onClose: () => void;
  onToast: (msg: string) => void;
}> = ({
  senderAccounts,
  allAccounts = [],
  initialSeed,
  emailDarkAdapt,
  themeId,
  zIndexClass,
  onSent,
  onClose,
  onToast,
}) => {
  useLocale();
  const dialog = useDialog();
  const isWarmup = useIsModalWarmup();
  const initialDraft = useMemo(
    () => (!initialSeed && !isWarmup ? loadSavedComposeDraft() : null),
    [initialSeed, isWarmup],
  );
  const isSavedMerge = !initialSeed && initialDraft?.composeMode === "merge";
  const [composeMode, setComposeMode] = useState<"standard" | "merge">(
    isSavedMerge ? "merge" : "standard",
  );
  const [mergeSenderPool, setMergeSenderPool] = useState<
    "selected" | "healthy" | "all"
  >(senderAccounts.length > 1 ? "selected" : allAccounts.length > 1 ? "healthy" : "selected");
  const [mergeRawText, setMergeRawText] = useState(
    isSavedMerge ? (initialDraft?.mergeRawText ?? "") : "",
  );
  const [minDelaySec, setMinDelaySec] = useState(2);
  const [maxDelaySec, setMaxDelaySec] = useState(5);
  const [minDelayDraft, setMinDelayDraft] = useState<string | null>(null);
  const [maxDelayDraft, setMaxDelayDraft] = useState<string | null>(null);
  const [mergeProgress, setMergeProgress] =
    useState<MailMergeProgressEvent | null>(null);
  const [lastFocusedField, setLastFocusedField] = useState<"subject" | "body">(
    "body",
  );
  const subjectInputRef = useRef<HTMLInputElement | null>(null);
  const bodyTextareaRef = useRef<HTMLTextAreaElement | null>(null);
  const selectionRangeRef = useRef<{
    subject: { start: number; end: number } | null;
    body: { start: number; end: number } | null;
  }>({ subject: null, body: null });
  const csvFileInputRef = useRef<HTMLInputElement | null>(null);

  const [draftRestored, setDraftRestored] = useState<boolean>(
    Boolean(initialDraft),
  );
  const [toInput, setToInput] = useState(
    initialSeed?.to ?? (!isSavedMerge ? (initialDraft?.toInput ?? "") : ""),
  );
  const [ccInput, setCcInput] = useState(
    !isSavedMerge ? (initialDraft?.ccInput ?? "") : "",
  );
  const [bccInput, setBccInput] = useState(
    !isSavedMerge ? (initialDraft?.bccInput ?? "") : "",
  );
  const [subject, setSubject] = useState(
    initialSeed?.subject ?? initialDraft?.subject ?? "",
  );
  const [body, setBody] = useState(
    initialSeed?.htmlBody ||
      initialSeed?.textBody ||
      initialDraft?.body ||
      "",
  );
  const [editorMode, setEditorMode] = useState<"plain" | "html">(
    initialSeed?.htmlBody
      ? "html"
      : initialDraft?.editorMode ?? "plain",
  );
  const [previewHtml, setPreviewHtml] = useState(false);
  const [previewInitialHeight, setPreviewInitialHeight] = useState<number>(210);
  const [previewDarkAdapt, setPreviewDarkAdapt] = useState<boolean>(() => {
    const isHostDark =
      typeof document !== "undefined" &&
      document.documentElement.classList.contains("dark");
    return isHostDark ? (emailDarkAdapt ?? true) : Boolean(emailDarkAdapt);
  });

  useEffect(() => {
    if (typeof document === "undefined") return;
    const syncHostDark = () => {
      const isDark = document.documentElement.classList.contains("dark");
      setPreviewDarkAdapt(isDark ? (emailDarkAdapt ?? true) : false);
    };
    if (typeof MutationObserver === "undefined") return;
    const mo = new MutationObserver(() => syncHostDark());
    mo.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["class"],
    });
    return () => mo.disconnect();
  }, [emailDarkAdapt]);

  const toggleComposeHtmlPreview = () => {
    if (!previewHtml) {
      const el = bodyTextareaRef.current;
      if (el) {
        if (document.activeElement === el) {
          captureFieldSelection("body", el);
        }
        const rectH = Math.round(
          el.getBoundingClientRect().height || el.offsetHeight || 0,
        );
        if (rectH > 0) {
          setPreviewInitialHeight(rectH);
        }
      }
      setPreviewHtml(true);
    } else {
      setPreviewHtml(false);
      window.requestAnimationFrame(() => {
        const el = bodyTextareaRef.current;
        if (el) {
          el.focus();
          const saved = selectionRangeRef.current.body;
          if (saved) {
            const len = el.value.length;
            const s = Math.max(0, Math.min(len, saved.start));
            const e = Math.max(s, Math.min(len, saved.end));
            el.setSelectionRange(s, e);
          }
        }
      });
    }
  };

  const handleComposePreviewExternalLink = async (rawUrl: string) => {
    const clean = rawUrl.trim();
    if (!clean) return;
    if (/\{\{[^{}]+\}\}/.test(clean)) {
      onToast(`写信预览已只读拦截未渲染的变量宏链接：${clean}`);
      return;
    }
    const ok = await dialog.confirm({
      title: "写信预览链接安全确认",
      message: `当前处于写信只读预览模式，确定要在系统默认浏览器中打开此外部链接吗？\n\n${clean}`,
      confirmLabel: "在浏览器打开",
      cancelLabel: "仅预览不打开",
    });
    if (ok) {
      api.openExternalUrl(clean).catch(() => {});
    }
  };
  const [activeSingleSenderId, setActiveSingleSenderId] = useState<
    number | null
  >(() => senderAccounts[0]?.accountId ?? allAccounts[0]?.accountId ?? null);
  const [showAdvancedHeaders, setShowAdvancedHeaders] = useState(false);
  const [replyTo, setReplyTo] = useState(initialDraft?.replyTo ?? "");
  const [importance, setImportance] = useState<"normal" | "high" | "low">(
    initialDraft?.importance ?? "normal",
  );

  const healthyPoolAccounts = useMemo(
    () =>
      allAccounts.filter(
        (a) =>
          a.accountId &&
          !isReadOnlyVirtualAccount(a) &&
          (a.status === "success" || a.status === "disconnected"),
      ),
    [allAccounts],
  );
  const allValidAccounts = useMemo(
    () =>
      allAccounts.filter(
        (a) => Boolean(a.accountId) && !isReadOnlyVirtualAccount(a),
      ),
    [allAccounts],
  );

  const effectiveStandardSenders = useMemo(() => {
    const cleanSenders = senderAccounts.filter(
      (a) => Boolean(a.accountId) && !isReadOnlyVirtualAccount(a),
    );
    if (cleanSenders.length > 1) {
      return cleanSenders;
    }
    if (activeSingleSenderId != null) {
      const picked =
        allValidAccounts.find((a) => a.accountId === activeSingleSenderId) ??
        cleanSenders.find((a) => a.accountId === activeSingleSenderId);
      if (picked) return [picked];
    }
    return cleanSenders.length > 0 ? cleanSenders : allValidAccounts.slice(0, 1);
  }, [senderAccounts, activeSingleSenderId, allValidAccounts]);

  const effectiveMergeSenders = useMemo(() => {
    if (mergeSenderPool === "healthy" && healthyPoolAccounts.length > 0) {
      return healthyPoolAccounts;
    }
    if (mergeSenderPool === "all" && allValidAccounts.length > 0) {
      return allValidAccounts;
    }
    const cleanSenders = senderAccounts.filter(
      (a) => Boolean(a.accountId) && !isReadOnlyVirtualAccount(a),
    );
    return cleanSenders.length > 0 ? cleanSenders : allValidAccounts.slice(0, 1);
  }, [mergeSenderPool, healthyPoolAccounts, allValidAccounts, senderAccounts]);

  const parsedMerge = useMemo(
    () => parseMailMergeRecipients(mergeRawText),
    [mergeRawText],
  );

  useEffect(() => {
    if (composeMode !== "merge") return;
    let disposed = false;
    let unlistenFn: (() => void) | null = null;
    listen<MailMergeProgressEvent>("mail-merge-progress", (ev) => {
      if (!disposed) {
        setMergeProgress(ev.payload);
      }
    })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlistenFn = fn;
        }
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlistenFn?.();
    };
  }, [composeMode]);

  // 非特定回复/转发种子场景下，自动后台防抖暂存发件草稿，防止误按 ESC 或关闭丢字
  useEffect(() => {
    if (isWarmup || initialSeed) return;
    const timer = window.setTimeout(() => {
      try {
        const hasAny =
          toInput.trim() ||
          ccInput.trim() ||
          bccInput.trim() ||
          mergeRawText.trim() ||
          replyTo.trim() ||
          subject.trim() ||
          body.trim();
        if (!hasAny) {
          localStorage.removeItem(COMPOSE_DRAFT_STORAGE_KEY);
        } else {
          const payload: SavedComposeDraft = {
            composeMode,
            toInput,
            ccInput,
            bccInput,
            mergeRawText,
            replyTo,
            importance,
            subject,
            body,
            editorMode,
            savedAt: new Date().toISOString(),
          };
          localStorage.setItem(
            COMPOSE_DRAFT_STORAGE_KEY,
            JSON.stringify(payload),
          );
        }
      } catch {
        // ignore
      }
    }, 200);
    return () => window.clearTimeout(timer);
  }, [
    initialSeed,
    composeMode,
    toInput,
    ccInput,
    bccInput,
    mergeRawText,
    replyTo,
    importance,
    subject,
    body,
    editorMode,
  ]);

  const handleClearSavedDraft = () => {
    setToInput("");
    setCcInput("");
    setBccInput("");
    setMergeRawText("");
    setReplyTo("");
    setImportance("normal");
    setSubject("");
    setBody("");
    setDraftRestored(false);
    try {
      localStorage.removeItem(COMPOSE_DRAFT_STORAGE_KEY);
    } catch {
      // ignore
    }
    onToast("已清空暂存草稿");
  };
  const [attachments, setAttachments] = useState<OutgoingAttachment[]>([]);
  const attachmentsRef = useRef<OutgoingAttachment[]>(attachments);
  attachmentsRef.current = attachments;
  const [dragHovering, setDragHovering] = useState(false);
  const [templates, setTemplates] = useState<ComposeTemplate[]>(() =>
    loadSavedComposeTemplates(),
  );
  const [selectedTemplateId, setSelectedTemplateId] = useState<string>("");
  const [batchConfirmed, setBatchConfirmed] = useState(
    senderAccounts.length <= 1,
  );
  const [sending, setSending] = useState(false);
  const [stoppingMerge, setStoppingMerge] = useState(false);
  const mergeStoppedRef = useRef(false);

  // 订阅来自 Tauri 原生窗口的拖拽文件事件（写信弹窗打开时直接把拖入文件转为发件附件）
  useEffect(() => {
    const onNativeDrop = async (ev: Event) => {
      const detail = (
        ev as CustomEvent<{ type: string; paths?: string[] }>
      ).detail;
      if (!detail) return;
      if (detail.type === "enter" || detail.type === "over") {
        setDragHovering(true);
        return;
      }
      if (detail.type === "leave") {
        setDragHovering(false);
        return;
      }
      if (detail.type === "drop") {
        setDragHovering(false);
        const paths = detail.paths ?? [];
        if (paths.length === 0) return;
        try {
          const inspected = await api.inspectLocalFilesForAttachment(paths);
          if (inspected.length === 0) return;
          const prev = attachmentsRef.current;
          const next = [...prev];
          for (const item of inspected) {
            if (next.length >= 20) break;
            if (!next.some((a) => a.path && a.path === item.path)) {
              next.push(item);
            }
          }
          const addedCount = next.length - prev.length;
          if (addedCount > 0) {
            attachmentsRef.current = next;
            setAttachments(next);
            onToast(`已拖入添加 ${addedCount} 个附件`);
          } else {
            onToast("附件已存在或已达 20 个数量上限");
          }
        } catch (e) {
          onToast(`添加拖入附件失败：${String(e)}`);
        }
      }
    };
    window.addEventListener("md-compose-file-drop", onNativeDrop);
    return () =>
      window.removeEventListener("md-compose-file-drop", onNativeDrop);
  }, [onToast]);

  // 支持 Ctrl+V 直接从剪贴板粘贴截图或复制的图片文件作为附件
  const handleComposePaste = async (e: React.ClipboardEvent) => {
    const items = e.clipboardData?.items;
    if (!items) return;
    const imageFiles: File[] = [];
    for (let i = 0; i < items.length; i++) {
      const it = items[i];
      if (it.kind === "file" && it.type.startsWith("image/")) {
        const f = it.getAsFile();
        if (f) imageFiles.push(f);
      }
    }
    if (imageFiles.length === 0) return;
    e.preventDefault();

    const added: OutgoingAttachment[] = [];
    for (const file of imageFiles) {
      if (file.size > 20 * 1024 * 1024) {
        onToast("粘贴的截图超过 20 MB 单附件上限");
        continue;
      }
      try {
        const b64 = await blobToBase64(file);
        const ext = (file.type.split("/")[1] || "png")
          .replace("jpeg", "jpg")
          .replace(/[^a-z0-9]/gi, "");
        const stamp = new Date()
          .toTimeString()
          .slice(0, 8)
          .replace(/:/g, "");
        const fname =
          file.name && file.name !== "image.png"
            ? file.name
            : `screenshot-${stamp}.${ext || "png"}`;
        added.push({
          filename: fname,
          contentType: file.type || "image/png",
          path: "",
          contentBase64: b64,
          size: file.size,
        });
      } catch (err) {
        onToast(`读取剪贴板截图失败：${String(err)}`);
      }
    }
    if (added.length > 0) {
      setAttachments((prev) => [...prev, ...added].slice(0, 20));
      onToast(
        added.length === 1
          ? `🖼️ 已粘贴剪贴板截图附件 (${added[0].filename})`
          : `🖼️ 已粘贴 ${added.length} 张截图附件`,
      );
    }
  };

  const handleApplyTemplate = (tplId: string) => {
    setSelectedTemplateId(tplId);
    const tpl = templates.find((t) => t.id === tplId);
    if (!tpl) return;
    if (tpl.subject) setSubject(tpl.subject);
    setEditorMode(tpl.isHtml ? "html" : "plain");
    setPreviewHtml(false);
    setBody(tpl.body);
    onToast(`已套用模板「${tpl.name}」`);
  };

  const handleSaveCurrentAsTemplate = async () => {
    if (!subject.trim() && !body.trim()) {
      onToast("请先填写主题或正文内容后再保存为模板");
      return;
    }
    const res = await dialog.prompt({
      title: "保存为发件模板",
      defaultValue: subject.trim().slice(0, 24) || "常用发件模板",
      placeholder: "输入便于识别的模板名称…",
      confirmLabel: "保存模板",
    });
    if (!res?.value.trim()) return;
    const newTpl: ComposeTemplate = {
      id: `tpl-${Date.now().toString(36)}`,
      name: res.value.trim(),
      subject,
      body,
      isHtml: editorMode === "html",
    };
    const next = [newTpl, ...templates];
    setTemplates(next);
    persistComposeTemplates(next);
    setSelectedTemplateId(newTpl.id);
    onToast(`已保存发件模板「${newTpl.name}」`);
  };

  const handleDeleteSelectedTemplate = () => {
    if (!selectedTemplateId) return;
    const target = templates.find((t) => t.id === selectedTemplateId);
    const next = templates.filter((t) => t.id !== selectedTemplateId);
    setTemplates(next);
    persistComposeTemplates(next);
    setSelectedTemplateId("");
    if (target) onToast(`已删除模板「${target.name}」`);
  };

  const captureFieldSelection = (
    field: "subject" | "body",
    el: HTMLInputElement | HTMLTextAreaElement | null,
  ) => {
    if (!el) return;
    const len = el.value.length;
    const start = Math.max(0, Math.min(len, el.selectionStart ?? len));
    const end = Math.max(start, Math.min(len, el.selectionEnd ?? start));
    selectionRangeRef.current[field] = { start, end };
  };

  const insertHtmlSnippet = (openTag: string, closeTag: string) => {
    setEditorMode("html");
    setPreviewHtml(false);
    setLastFocusedField("body");
    const liveEl = bodyTextareaRef.current;
    if (liveEl && document.activeElement === liveEl) {
      captureFieldSelection("body", liveEl);
    }
    const saved = selectionRangeRef.current.body;
    const start = Math.max(0, Math.min(body.length, saved?.start ?? body.length));
    const end = Math.max(start, Math.min(body.length, saved?.end ?? start));
    const selectedText = body.slice(start, end);
    const placeholder = tr("内容");
    const inner = selectedText.length > 0 ? selectedText : placeholder;
    const snippet = `${openTag}${inner}${closeTag}`;
    const nextBody = `${body.slice(0, start)}${snippet}${body.slice(end)}`;
    const nextSelStart =
      selectedText.length > 0
        ? start + snippet.length
        : start + openTag.length;
    const nextSelEnd =
      selectedText.length > 0
        ? start + snippet.length
        : start + openTag.length + inner.length;
    setBody(nextBody);
    selectionRangeRef.current.body = { start: nextSelStart, end: nextSelEnd };
    window.requestAnimationFrame(() => {
      const target = bodyTextareaRef.current;
      if (target) {
        target.focus();
        target.setSelectionRange(nextSelStart, nextSelEnd);
      }
    });
  };

  const insertMacroToken = (token: string) => {
    if (lastFocusedField === "subject") {
      const liveEl = subjectInputRef.current;
      if (liveEl && document.activeElement === liveEl) {
        captureFieldSelection("subject", liveEl);
      }
      const saved = selectionRangeRef.current.subject;
      const start = Math.max(
        0,
        Math.min(subject.length, saved?.start ?? subject.length),
      );
      const end = Math.max(
        start,
        Math.min(subject.length, saved?.end ?? start),
      );
      const nextSubj = `${subject.slice(0, start)}${token}${subject.slice(end)}`;
      const caret = start + token.length;
      setSubject(nextSubj);
      selectionRangeRef.current.subject = { start: caret, end: caret };
      window.requestAnimationFrame(() => {
        const target = subjectInputRef.current;
        if (target) {
          target.focus();
          target.setSelectionRange(caret, caret);
        }
      });
    } else {
      if (previewHtml) {
        setPreviewHtml(false);
      }
      const liveEl = bodyTextareaRef.current;
      if (liveEl && document.activeElement === liveEl) {
        captureFieldSelection("body", liveEl);
      }
      const saved = selectionRangeRef.current.body;
      const start = Math.max(
        0,
        Math.min(body.length, saved?.start ?? body.length),
      );
      const end = Math.max(start, Math.min(body.length, saved?.end ?? start));
      const nextBody = `${body.slice(0, start)}${token}${body.slice(end)}`;
      const caret = start + token.length;
      setBody(nextBody);
      selectionRangeRef.current.body = { start: caret, end: caret };
      window.requestAnimationFrame(() => {
        const target = bodyTextareaRef.current;
        if (target) {
          target.focus();
          target.setSelectionRange(caret, caret);
        }
      });
    }
  };

  const handleCsvFileImport = async (
    e: React.ChangeEvent<HTMLInputElement>,
  ) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    try {
      const text = await file.text();
      setMergeRawText(text);
      const parsed = parseMailMergeRecipients(text);
      onToast(
        parsed.headerCols.length > 0
          ? `已导入名单「${file.name}」：识别 ${parsed.rows.length} 位有效收件人（表头变量：${parsed.headerCols.join(", ")}）`
          : `已导入名单「${file.name}」：识别 ${parsed.rows.length} 位有效收件人`,
      );
    } catch (err) {
      onToast(`读取名单文件失败：${String(err)}`);
    }
  };

  const buildEffectiveHtml = (): string => {
    if (editorMode !== "html") return "";
    // 1. 单次扫描保留所有合法 HTML 注释、声明与闭合/起始标签，将不构成合法标签的裸 `<`（如 `金额 < 100`、`<100元`、未闭合 `<`）安全转义为 `&lt;`，防止浏览器吞字
    const validHtmlTokenRe =
      /<!--[\s\S]*?-->|<!(?:doctype|\[cdata\[)[\s\S]*?>|<\/[a-zA-Z][a-zA-Z0-9-]*\s*>|<[a-zA-Z][a-zA-Z0-9-]*(?:\s+[a-zA-Z_:][a-zA-Z0-9_.:-]*(?:\s*=\s*(?:"[^"]*"|'[^']*'|[^"'<>`\s]+))?)*\s*\/?>|</gi;
    const safeHtml = body.replace(validHtmlTokenRe, (m) =>
      m === "<" ? "&lt;" : m,
    );

    // 2. 若包含完整文档或表格/列表/样式表等块级排版模板结构，尊重原 HTML 模板结构
    if (
      /<(?:!doctype\b|html\b|head\b|body\b|style\b|script\b|table\b|thead\b|tbody\b|tfoot\b|tr\b|td\b|th\b|ul\b|ol\b|dl\b)/i.test(
        safeHtml,
      )
    ) {
      return safeHtml;
    }

    // 3. 对纯内联标签（<b>/<strong>/<i>/<em>/<u>/<a>/<span>/<code> 等）或无块级换行的段落，将用户手敲的回车换行转换为 <br />（同时保护 <pre> 块与已有块级标签边界不产生双倍空行）
    const blockBoundaryEndRe =
      /(?:<br\s*\/?>|<\/?(?:p|div|blockquote|pre|h[1-6]|hr|section|article|header|footer|aside|nav|figure|figcaption)\b[^>]*>)[ \t]*$/i;
    const blockBoundaryStartRe =
      /^[ \t]*<\/?(?:p|div|blockquote|pre|h[1-6]|hr|section|article|header|footer|aside|nav|figure|figcaption)\b[^>]*>/i;

    const convertSegmentNewlines = (segment: string): string => {
      const lines = segment.split(/\r?\n/);
      if (lines.length <= 1) return segment;
      let out = "";
      for (let i = 0; i < lines.length; i++) {
        const cur = lines[i];
        out += cur;
        if (i < lines.length - 1) {
          const next = lines[i + 1];
          if (
            blockBoundaryEndRe.test(cur) ||
            blockBoundaryStartRe.test(next)
          ) {
            out += "\n";
          } else {
            out += "<br />\n";
          }
        }
      }
      return out;
    };

    if (!/<pre\b/i.test(safeHtml)) {
      return convertSegmentNewlines(safeHtml);
    }
    return safeHtml
      .split(/(<pre\b[^>]*>[\s\S]*?<\/pre>)/gi)
      .map((part, idx) => (idx % 2 === 1 ? part : convertSegmentNewlines(part)))
      .join("");
  };

  /** 为写信 HTML 实时预览包裹完整文档头、与主阅读器同等级别的离线安全 CSP 及现代系统无衬线排版 */
  const buildSandboxedComposePreviewHtml = (): string => {
    const raw = buildEffectiveHtml();
    const cspMeta = `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data: cid:; style-src 'unsafe-inline'; font-src 'none';">`;
    const baseStyle = `<style id="maildesk-compose-preview-base">
      *, *::before, *::after { box-sizing: border-box; }
      html, body {
        margin: 0;
        padding: 0;
        background-color: #ffffff;
        color: #0f172a;
        font-family: "Microsoft YaHei UI", "Segoe UI Variable Text", "Segoe UI", -apple-system, BlinkMacSystemFont, "PingFang SC", "Hiragino Sans GB", system-ui, sans-serif;
        font-size: 14px;
        line-height: 1.68;
        word-break: break-word;
        -webkit-font-smoothing: antialiased;
      }
      body {
        padding: 14px 16px;
      }
      img { max-width: 100%; height: auto; }
      a { color: #2563eb; text-decoration: underline; }
      blockquote {
        margin: 8px 0;
        padding-left: 12px;
        border-left: 3px solid #cbd5e1;
        color: #475569;
      }
      pre, code {
        font-family: "JetBrains Mono", "Cascadia Mono", Consolas, monospace;
      }
    </style>`;
    if (/<html[\s>]/i.test(raw) || /<!doctype\s+html/i.test(raw)) {
      const withHead = /<head[\s>]/i.test(raw)
        ? raw.replace(
            /<head([^>]*)>/i,
            `<head$1><meta charset="utf-8">${cspMeta}${baseStyle}`,
          )
        : raw.replace(
            /<html([^>]*)>/i,
            `<html$1><head><meta charset="utf-8">${cspMeta}${baseStyle}</head>`,
          );
      return /<!doctype\s+html/i.test(withHead)
        ? withHead
        : `<!doctype html>${withHead}`;
    }
    return `<!doctype html><html><head><meta charset="utf-8">${cspMeta}${baseStyle}</head><body>${raw}</body></html>`;
  };

  const splitAddrs = (raw: string) =>
    raw
      .split(/[,;，；\n]+/)
      .map((s) => s.trim())
      .filter(Boolean);

  const handlePickAttachment = async () => {
    const picked = await openDialog({ multiple: true });
    if (!picked) return;
    const paths = (Array.isArray(picked) ? picked : [picked]).filter(
      Boolean,
    ) as string[];
    if (paths.length === 0) return;
    try {
      const inspected = await api.inspectLocalFilesForAttachment(paths);
      setAttachments((prev) => {
        const next = [...prev];
        for (const item of inspected) {
          if (next.length >= 20) break;
          if (!next.some((a) => a.path && a.path === item.path)) {
            next.push(item);
          }
        }
        return next;
      });
    } catch (e) {
      onToast(`读取附件失败：${String(e)}`);
    }
  };

  const handleSendMailMerge = async () => {
    if (effectiveMergeSenders.length === 0) {
      onToast("请至少选择一个发件邮箱账号");
      return;
    }
    if (parsedMerge.rows.length === 0) {
      onToast("请粘贴或导入至少一位有效收件人名单");
      return;
    }
    if (!body.trim()) {
      onToast("请输入群发邮件正文模板");
      return;
    }
    const rawMin = clampIntOrFallback(minDelayDraft ?? minDelaySec, 0, 300, 2);
    const rawMax = clampIntOrFallback(maxDelayDraft ?? maxDelaySec, 0, 300, 5);
    const lowDelay = Math.max(0, Math.min(rawMin, rawMax));
    const highDelay = Math.max(lowDelay, rawMax);
    setMinDelaySec(lowDelay);
    setMaxDelaySec(highDelay);
    setMinDelayDraft(null);
    setMaxDelayDraft(null);

    const confirmed = await dialog.confirm({
      title: "确认启动轮换变量群发",
      message: `即将使用 ${effectiveMergeSenders.length} 个发件箱轮流轮换，向 ${parsedMerge.rows.length} 位收件人一对一渲染变量并投递（随机间隔 ${lowDelay}~${highDelay} 秒，附件 ${attachments.length} 个）。是否立即开始？`,
      confirmLabel: "开始轮换群发",
    });
    if (!confirmed) return;

    const plannedCount = parsedMerge.rows.length;
    mergeStoppedRef.current = false;
    setStoppingMerge(false);
    setSending(true);
    setMergeProgress({
      completed: 0,
      total: plannedCount,
      succeeded: 0,
      failed: 0,
      currentTo: parsedMerge.rows[0]?.to ?? "",
      senderEmail: effectiveMergeSenders[0]?.email ?? "",
      finished: false,
    });
    try {
      const htmlOut = buildEffectiveHtml();
      const plainOut =
        editorMode === "html"
          ? (() => {
              const normalizedForText = htmlOut.replace(
                /<br\s*\/?>\r?\n?/gi,
                "\n",
              );
              const parsed = new DOMParser().parseFromString(
                normalizedForText,
                "text/html",
              );
              parsed
                .querySelectorAll("script, style, noscript")
                .forEach((el) => el.remove());
              return (parsed.body?.textContent || "").trim();
            })()
          : body;
      const out = await api.sendMailMergeBatch({
        senderAccountIds: effectiveMergeSenders.map((a) => a.accountId!),
        recipients: parsedMerge.rows,
        subjectTemplate: subject,
        textTemplate: plainOut,
        htmlTemplate: htmlOut,
        attachments,
        replyTo: replyTo.trim(),
        importance: importance === "normal" ? "" : importance,
        minDelaySec: lowDelay,
        maxDelaySec: highDelay,
      });
      onSent?.();

      const remainingLines: string[] = [];
      for (let i = 0; i < plannedCount; i++) {
        const item = out.items[i];
        const isOk =
          item &&
          (item.status === "success" || item.status === "partial_success");
        if (!isOk) {
          remainingLines.push(
            parsedMerge.rowRawLines[i] || parsedMerge.rows[i].cols.join(","),
          );
        }
      }
      const nextMergeText =
        parsedMerge.headerRawLine && remainingLines.length > 0
          ? `${parsedMerge.headerRawLine}\n${remainingLines.join("\n")}`
          : remainingLines.join("\n");

      const wasStopped =
        mergeStoppedRef.current || out.items.length < plannedCount;

      if (wasStopped) {
        setMergeRawText(nextMergeText);
        onToast(
          `群发已停止：已成功发送 ${out.succeeded} 封，剩余未发收件人已保留`,
        );
      } else if (out.succeeded > 0 && out.failed === 0) {
        onToast(`轮换变量群发完成：成功 ${out.succeeded} / ${out.total}`);
        if (!initialSeed) {
          try {
            localStorage.removeItem(COMPOSE_DRAFT_STORAGE_KEY);
          } catch {
            // ignore
          }
        }
        onClose();
      } else if (out.succeeded > 0 && out.failed > 0) {
        setMergeRawText(nextMergeText);
        onToast(
          `轮换变量群发部分完成：成功 ${out.succeeded} / ${out.total}（已自动保留 ${remainingLines.length} 位未成功收件人，修正后可直接点击重试）`,
        );
      } else {
        onToast(
          `轮换变量群发未成功：成功 0 / ${out.total}，失败 ${out.failed}`,
        );
      }
    } catch (e) {
      onToast(`轮换群发异常：${String(e)}`);
    } finally {
      mergeStoppedRef.current = false;
      setStoppingMerge(false);
      setSending(false);
    }
  };

  const handleStopMailMerge = async () => {
    if (stoppingMerge) return;
    mergeStoppedRef.current = true;
    setStoppingMerge(true);
    try {
      await api.stopMailMerge();
    } catch (e) {
      onToast(`停止群发失败：${String(e)}`);
    }
  };

  const handleSend = async () => {
    if (composeMode === "merge") {
      await handleSendMailMerge();
      return;
    }
    const to = splitAddrs(toInput);
    const cc = splitAddrs(ccInput);
    const bcc = splitAddrs(bccInput);
    if (to.length + cc.length + bcc.length === 0) {
      onToast("请至少填写一个收件人地址");
      return;
    }
    if (effectiveStandardSenders.length === 0) {
      onToast("请至少选择一个发件邮箱账号");
      return;
    }
    const confirmed = await dialog.confirm({
      title: "确认发送邮件",
      message: `即将使用 ${
        effectiveStandardSenders.length === 1
          ? effectiveStandardSenders[0].email
          : `${effectiveStandardSenders.length} 个发件邮箱`
      }，向 ${
        to.length + cc.length + bcc.length
      } 个收件地址发送此邮件（附件 ${attachments.length} 个）。是否立即发送？`,
      confirmLabel: "立即发送",
    });
    if (!confirmed) return;

    setSending(true);
    try {
      const htmlOut = buildEffectiveHtml();
      const plainOut =
        editorMode === "html"
          ? (() => {
              const normalizedForText = htmlOut.replace(
                /<br\s*\/?>\r?\n?/gi,
                "\n",
              );
              const parsed = new DOMParser().parseFromString(
                normalizedForText,
                "text/html",
              );
              parsed
                .querySelectorAll("script, style, noscript")
                .forEach((el) => el.remove());
              return (parsed.body?.textContent || "").trim();
            })()
          : body;
      const outcomes = await api.sendMailBatch(
        effectiveStandardSenders.map((a) => a.accountId!),
        {
          to,
          cc,
          bcc,
          replyTo: replyTo.trim(),
          importance: importance === "normal" ? "" : importance,
          subject,
          textBody: plainOut,
          htmlBody: htmlOut,
          attachments,
        },
        true,
      );
      const okCount = outcomes.filter(
        (o) => o.status === "success" || o.status === "partial_success",
      ).length;
      onToast(
        outcomes[0] && okCount === 0
          ? `发件完成：成功 ${okCount} / ${outcomes.length}（${outcomes[0].detail}）`
          : `发件完成：成功 ${okCount} / ${outcomes.length}`,
      );
      onSent?.();
      if (okCount > 0) {
        if (!initialSeed) {
          try {
            localStorage.removeItem(COMPOSE_DRAFT_STORAGE_KEY);
          } catch {
            // ignore
          }
        }
        onClose();
      }
    } catch (e) {
      onToast(`发件异常：${String(e)}`);
    } finally {
      setSending(false);
    }
  };

  const macroPills = useMemo(() => {
    const base = [
      { token: "{{email}}", label: "收件邮箱 {{email}}" },
      { token: "{{$1}}", label: "第1列 {{$1}}" },
      { token: "{{$2}}", label: "第2列 {{$2}}" },
      { token: "{{$3}}", label: "第3列 {{$3}}" },
      { token: "{{date}}", label: "当前日期 {{date}}" },
      { token: "{{rand6}}", label: "随机6位码 {{rand6}}" },
      { token: "{{rand_str}}", label: "随机8位串 {{rand_str}}" },
    ];
    for (const colName of parsedMerge.headerCols) {
      if (colName && colName.toLowerCase() !== "email") {
        base.push({
          token: `{{${colName}}}`,
          label: `表头 · {{${colName}}}`,
        });
      }
    }
    return base;
  }, [parsedMerge.headerCols]);

  return (
    <ModalShell
      onClose={() => {
        if (sending) {
          onToast("邮件正在发送中，请等待完成或先停止群发");
          return;
        }
        onClose();
      }}
      maxWidthClass="max-w-2xl"
      zIndexClass={zIndexClass ?? "z-[62]"}
    >
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200/70 dark:border-white/[0.08] px-5 py-3.5 shrink-0">
        <div className="flex items-center gap-2.5 min-w-0">
          {composeMode === "standard" &&
            effectiveStandardSenders.length === 1 && (
              <AvatarBadge
                seed={effectiveStandardSenders[0].email}
                sizeClass="h-7 w-7 md-fs-xs"
              />
            )}
          {composeMode === "standard" &&
          senderAccounts.length <= 1 &&
          allValidAccounts.length > 1 ? (
            <div className="flex items-center gap-2 min-w-0">
              <span className="text-sm font-bold text-slate-900 dark:text-white whitespace-nowrap">
                {initialSeed?.modeLabel || "发件人"}
              </span>
              <UiSelect
                size="sm"
                className="min-w-[13.5rem] max-w-[18rem]"
                value={
                  effectiveStandardSenders[0]?.accountId != null
                    ? String(effectiveStandardSenders[0].accountId)
                    : ""
                }
                onChange={(val) =>
                  setActiveSingleSenderId(val ? Number(val) : null)
                }
                options={allValidAccounts.map((a) => ({
                  value: String(a.accountId!),
                  label: a.email,
                  dotColor:
                    a.status === "success"
                      ? "#10b981"
                      : a.status === "disconnected"
                        ? "#94a3b8"
                        : "#f59e0b",
                }))}
              />
            </div>
          ) : (
            <h3 className="text-sm font-bold text-slate-900 dark:text-white">
              {composeMode === "merge" ? (
                <span>{`多发件箱轮换群发 · 变量宏 (${effectiveMergeSenders.length} 发件箱)`}</span>
              ) : initialSeed?.modeLabel ? (
                <>
                  <span>{initialSeed.modeLabel}</span>
                  {effectiveStandardSenders[0]?.email && (
                    <span data-no-i18n="true">{` · ${effectiveStandardSenders[0].email}`}</span>
                  )}
                </>
              ) : effectiveStandardSenders.length > 1 ? (
                <span>{`批量发件（共 ${effectiveStandardSenders.length} 个发件账号）`}</span>
              ) : (
                <>
                  <span>写邮件</span>
                  {effectiveStandardSenders[0]?.email && (
                    <span data-no-i18n="true">{` · ${effectiveStandardSenders[0].email}`}</span>
                  )}
                </>
              )}
            </h3>
          )}
        </div>
        <div className="flex items-center gap-2">
          {!initialSeed && (
            <div className="md-fs-xs inline-flex rounded-xl border border-slate-200/80 dark:border-white/10 bg-slate-100/90 dark:bg-white/[0.06] p-0.5">
              <button
                type="button"
                disabled={sending}
                onClick={() => setComposeMode("standard")}
                className={`rounded-lg px-2.5 py-1 font-semibold transition cursor-pointer ${
                  composeMode === "standard"
                    ? "md-pane-1 md-text-accent shadow-2xs"
                    : "text-slate-500 hover:text-slate-700 dark:hover:text-slate-200"
                }`}
              >
                常规写信
              </button>
              <button
                type="button"
                disabled={sending}
                onClick={() => setComposeMode("merge")}
                className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1 font-semibold transition cursor-pointer ${
                  composeMode === "merge"
                    ? "md-pane-1 md-text-accent shadow-2xs"
                    : "text-slate-500 hover:text-slate-700 dark:hover:text-slate-200"
                }`}
              >
                <Users className="h-3 w-3" />
                轮换群发 · 变量宏
              </button>
            </div>
          )}
          <button
            onClick={() => {
              if (sending) {
                onToast("邮件正在发送中，请等待完成或先停止群发");
                return;
              }
              onClose();
            }}
            className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 transition cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      <div
        onPaste={handleComposePaste}
        className="relative flex-1 min-h-0 overflow-y-auto p-5 space-y-3 text-xs"
      >
        {dragHovering && (
          <div className="pointer-events-none absolute inset-3 z-20 flex flex-col items-center justify-center gap-2 rounded-2xl border-2 border-dashed border-[var(--md-accent)] bg-white/90 dark:bg-slate-900/90 backdrop-blur-md">
            <Upload className="md-text-accent h-7 w-7 animate-bounce" />
            <span className="text-sm font-extrabold text-slate-900 dark:text-white">
              松开鼠标即可添加为邮件附件
            </span>
          </div>
        )}

        {draftRestored && !initialSeed && (
          <div className="flex items-center justify-between gap-2 rounded-xl border border-amber-500/30 bg-amber-500/10 px-3 py-1.5 text-amber-800 dark:text-amber-300">
            <span className="md-fs-xs font-semibold">
              已自动恢复上次未发送的草稿（输入内容将实时自动暂存，发送成功后自动清除）
            </span>
            <button
              type="button"
              onClick={handleClearSavedDraft}
              className="md-fs-xs font-bold underline hover:opacity-80 cursor-pointer shrink-0"
            >
              清空草稿
            </button>
          </div>
        )}

        {/* 快捷发件模板栏 */}
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-slate-200/75 dark:border-white/[0.08] bg-slate-50/70 dark:bg-white/[0.025] px-3 py-2">
          <div className="flex items-center gap-1.5 text-slate-600 dark:text-slate-300 font-semibold">
            <FileText className="md-text-accent h-3.5 w-3.5 shrink-0" />
            <span>发件模板</span>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            <UiSelect
              size="sm"
              className="min-w-[10.5rem]"
              value={selectedTemplateId}
              placeholder="选择模板一键填充…"
              onChange={handleApplyTemplate}
              options={templates.map((t) => ({
                value: t.id,
                label: t.name,
                badge: t.isHtml ? "HTML" : "文本",
              }))}
            />
            <button
              type="button"
              onClick={handleSaveCurrentAsTemplate}
              title="将当前主题与正文保存为可复用发件模板"
              className="md-hover-accent-border inline-flex items-center gap-1 rounded-xl border border-slate-200/85 dark:border-white/10 bg-white dark:bg-white/[0.05] px-2.5 py-1 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/10 transition cursor-pointer"
            >
              <BookmarkPlus className="h-3.5 w-3.5 shrink-0 text-emerald-500" />
              存为模板
            </button>
            {selectedTemplateId && (
              <button
                type="button"
                onClick={handleDeleteSelectedTemplate}
                title="删除当前选中的发件模板"
                className="rounded-lg p-1 text-slate-400 hover:bg-red-500/10 hover:text-red-500 transition cursor-pointer"
              >
                <Trash2 className="h-3.5 w-3.5" />
              </button>
            )}
          </div>
        </div>

        {composeMode === "merge" ? (
          <div className="space-y-3 rounded-2xl border border-slate-200/80 dark:border-white/[0.09] bg-slate-50/75 dark:bg-white/[0.025] p-3.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <span className="font-bold text-slate-800 dark:text-slate-100">
                  发件箱自动轮换池
                </span>
                <p className="md-fs-2xs text-slate-500 mt-0.5">
                  多账号依次轮流一对一发送，大幅分散单号发信频次、规避 SMTP 限流
                </p>
              </div>
              <div className="md-fs-xs flex flex-wrap items-center gap-1.5">
                <button
                  type="button"
                  onClick={() => setMergeSenderPool("selected")}
                  className={`rounded-xl border px-2.5 py-1 font-semibold transition cursor-pointer ${
                    mergeSenderPool === "selected"
                      ? "md-active-pill md-text-accent"
                      : "border-slate-200/80 dark:border-white/10 bg-white dark:bg-white/[0.04] text-slate-600 dark:text-slate-300"
                  }`}
                >
                  {`当前所选 (${senderAccounts.length})`}
                </button>
                {healthyPoolAccounts.length > 0 && (
                  <button
                    type="button"
                    onClick={() => setMergeSenderPool("healthy")}
                    className={`rounded-xl border px-2.5 py-1 font-semibold transition cursor-pointer ${
                      mergeSenderPool === "healthy"
                        ? "md-active-pill md-text-accent"
                        : "border-slate-200/80 dark:border-white/10 bg-white dark:bg-white/[0.04] text-slate-600 dark:text-slate-300"
                    }`}
                  >
                    {`全部健康邮箱 (${healthyPoolAccounts.length})`}
                  </button>
                )}
                {allValidAccounts.length > 1 && (
                  <button
                    type="button"
                    onClick={() => setMergeSenderPool("all")}
                    className={`rounded-xl border px-2.5 py-1 font-semibold transition cursor-pointer ${
                      mergeSenderPool === "all"
                        ? "md-active-pill md-text-accent"
                        : "border-slate-200/80 dark:border-white/10 bg-white dark:bg-white/[0.04] text-slate-600 dark:text-slate-300"
                    }`}
                  >
                    {`全部邮箱 (${allValidAccounts.length})`}
                  </button>
                )}
              </div>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-slate-200/60 dark:border-white/[0.06]">
              <span className="font-semibold text-slate-700 dark:text-slate-200">
                防风控随机投递间隔（秒）
              </span>
              <div className="flex flex-wrap items-center gap-1.5">
                {[
                  { label: "极速 0~1s", min: 0, max: 1 },
                  { label: "稳健 2~5s", min: 2, max: 5 },
                  { label: "拟人 5~12s", min: 5, max: 12 },
                ].map((preset) => (
                  <button
                    key={preset.label}
                    type="button"
                    onClick={() => {
                      setMinDelayDraft(null);
                      setMaxDelayDraft(null);
                      setMinDelaySec(preset.min);
                      setMaxDelaySec(preset.max);
                    }}
                    className={`md-fs-2xs rounded-lg border px-2 py-0.5 font-semibold cursor-pointer ${
                      minDelaySec === preset.min && maxDelaySec === preset.max
                        ? "md-active-pill md-text-accent"
                        : "border-slate-200 dark:border-white/10 text-slate-500"
                    }`}
                  >
                    {preset.label}
                  </button>
                ))}
                <input
                  type="text"
                  inputMode="numeric"
                  value={minDelayDraft ?? String(minDelaySec)}
                  onChange={(e) => {
                    const cleaned = e.target.value.replace(/[^\d]/g, "");
                    setMinDelayDraft(cleaned);
                    if (cleaned !== "") {
                      const n = Number(cleaned);
                      if (n >= 0 && n <= 300) setMinDelaySec(n);
                    }
                  }}
                  onBlur={() => {
                    const resolved = clampIntOrFallback(
                      minDelayDraft ?? minDelaySec,
                      0,
                      300,
                      2,
                    );
                    setMinDelaySec(resolved);
                    setMinDelayDraft(null);
                  }}
                  className="md-input w-14 rounded-lg border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.05] px-2 py-0.5 text-center tabular-nums"
                />
                <span className="text-slate-400">~</span>
                <input
                  type="text"
                  inputMode="numeric"
                  value={maxDelayDraft ?? String(maxDelaySec)}
                  onChange={(e) => {
                    const cleaned = e.target.value.replace(/[^\d]/g, "");
                    setMaxDelayDraft(cleaned);
                    if (cleaned !== "") {
                      const n = Number(cleaned);
                      if (n >= 0 && n <= 300) setMaxDelaySec(n);
                    }
                  }}
                  onBlur={() => {
                    const resolved = clampIntOrFallback(
                      maxDelayDraft ?? maxDelaySec,
                      0,
                      300,
                      5,
                    );
                    setMaxDelaySec(resolved);
                    setMaxDelayDraft(null);
                  }}
                  className="md-input w-14 rounded-lg border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.05] px-2 py-0.5 text-center tabular-nums"
                />
                <span className="md-fs-2xs text-slate-400">秒</span>
              </div>
            </div>

            <div className="space-y-1.5 pt-2 border-t border-slate-200/60 dark:border-white/[0.06]">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <label className="font-semibold text-slate-800 dark:text-slate-100">
                    收件人变量名单（CSV / TXT / 多行粘贴）
                  </label>
                  <span
                    className={`md-fs-2xs rounded-full px-2 py-0.5 font-bold ${
                      parsedMerge.rows.length > 0
                        ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                        : "bg-slate-200/70 dark:bg-white/10 text-slate-500"
                    }`}
                  >
                    {`已识别 ${parsedMerge.rows.length} 人`}
                  </span>
                </div>
                <div className="flex items-center gap-1.5">
                  <input
                    ref={csvFileInputRef}
                    type="file"
                    accept=".csv,.txt,.tsv"
                    onChange={handleCsvFileImport}
                    className="hidden"
                  />
                  {!mergeRawText.trim() && (
                    <button
                      type="button"
                      onClick={() =>
                        setMergeRawText(
                          "email,姓名,专属码\nalice@example.com,张经理,VIP-8821\nbob@example.com,李总监,VIP-9930",
                        )
                      }
                      className="md-fs-xs rounded-lg border border-slate-200 dark:border-white/10 px-2 py-1 text-slate-500 hover:bg-white dark:hover:bg-white/8 cursor-pointer"
                    >
                      填入示例
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => csvFileInputRef.current?.click()}
                    className="md-hover-accent-border md-fs-xs inline-flex items-center gap-1 rounded-xl border border-slate-200/90 dark:border-white/10 bg-white dark:bg-white/[0.06] px-2.5 py-1 font-semibold text-slate-700 dark:text-slate-200 cursor-pointer"
                  >
                    <Upload className="h-3 w-3 md-text-accent" />
                    导入 CSV / TXT
                  </button>
                </div>
              </div>
              <textarea
                rows={4}
                value={mergeRawText}
                onChange={(e) => setMergeRawText(e.target.value)}
                placeholder={
                  "每行一位收件人，支持逗号、Tab 或 ---- 分隔多列变量：\nemail,姓名,激活码\nalice@example.com,张经理,VIP-8821\nbob@example.com,李总监,VIP-9930"
                }
                className={`${INPUT_CLS} font-mono md-fs-xs p-2.5`}
              />
              <div className="flex flex-wrap items-center gap-1 pt-0.5">
                <span className="md-fs-2xs text-slate-400 mr-1">
                  {lastFocusedField === "subject"
                    ? "点击插入变量宏到「主题」："
                    : "点击插入变量宏到「正文」："}
                </span>
                {macroPills.map((m) => (
                  <button
                    key={m.token}
                    type="button"
                    onMouseDown={(e) => e.preventDefault()}
                    onClick={() => insertMacroToken(m.token)}
                    className="md-fs-2xs rounded-lg border border-slate-200/85 dark:border-white/10 bg-white dark:bg-white/[0.05] px-2 py-0.5 font-mono text-slate-700 dark:text-slate-200 hover:border-[var(--md-accent)] md-hover-accent-text transition cursor-pointer"
                  >
                    {m.label}
                  </button>
                ))}
              </div>
            </div>

            {sending && mergeProgress && (
              <div className="space-y-1.5 rounded-xl border border-[var(--md-accent)]/35 bg-[var(--md-accent-soft)] p-2.5">
                <div className="flex flex-wrap items-center justify-between gap-2 md-fs-xs font-bold">
                  <span className="md-text-accent truncate">
                    <span>{`正在轮换投递 (${mergeProgress.completed}/${mergeProgress.total})`}</span>
                    <span data-no-i18n="true">{` · ${mergeProgress.senderEmail} → ${mergeProgress.currentTo}`}</span>
                  </span>
                  <span className="tabular-nums shrink-0">
                    {`成功 ${mergeProgress.succeeded} · 失败 ${mergeProgress.failed}`}
                  </span>
                </div>
                <div className="h-1.5 w-full overflow-hidden rounded-full bg-slate-200/80 dark:bg-white/10">
                  <div
                    className="md-accent-gradient h-full transition-all duration-300"
                    style={{
                      width: `${Math.min(
                        100,
                        Math.round(
                          (mergeProgress.completed /
                            Math.max(1, mergeProgress.total)) *
                            100,
                        ),
                      )}%`,
                    }}
                  />
                </div>
              </div>
            )}
          </div>
        ) : (
          <>
            <div>
              <label className="block mb-1 font-semibold">
                收件人（支持逗号、分号或换行分隔）
              </label>
              <input
                autoFocus={!isWarmup}
                value={toInput}
                onChange={(e) => setToInput(e.target.value)}
                placeholder="recipient@example.com"
                className={INPUT_CLS}
              />
            </div>
            <div className="grid grid-cols-2 gap-3">
              <div>
                <label className="block mb-1 font-semibold">抄送 (Cc)</label>
                <input
                  value={ccInput}
                  onChange={(e) => setCcInput(e.target.value)}
                  className={INPUT_CLS}
                />
              </div>
              <div>
                <label className="block mb-1 font-semibold">密送 (Bcc)</label>
                <input
                  value={bccInput}
                  onChange={(e) => setBccInput(e.target.value)}
                  className={INPUT_CLS}
                />
              </div>
            </div>
          </>
        )}

        <div>
          <div className="mb-1 flex items-center justify-between gap-2">
            <label className="font-semibold">
              {composeMode === "merge" ? "邮件主题（支持变量宏）" : "主题"}
            </label>
            <button
              type="button"
              onClick={() => setShowAdvancedHeaders((v) => !v)}
              className={`md-fs-2xs inline-flex items-center gap-1 rounded-lg px-2 py-0.5 font-semibold transition cursor-pointer ${
                showAdvancedHeaders ||
                Boolean(replyTo.trim()) ||
                importance !== "normal"
                  ? "md-active-pill md-text-accent"
                  : "text-slate-500 hover:bg-slate-100 dark:hover:bg-white/8"
              }`}
            >
              <span>高级发信头（Reply-To / 优先级）</span>
              <ChevronDown
                className={`h-3 w-3 transition-transform ${
                  showAdvancedHeaders ? "rotate-180" : ""
                }`}
              />
            </button>
          </div>
          <AnimatePresence initial={false}>
            {(showAdvancedHeaders ||
              Boolean(replyTo.trim()) ||
              importance !== "normal") && (
              <motion.div
                initial={{ opacity: 0, height: 0 }}
                animate={{ opacity: 1, height: "auto" }}
                exit={{ opacity: 0, height: 0 }}
                transition={{ duration: 0.18, ease: [0.22, 1, 0.36, 1] }}
                className="overflow-hidden"
              >
                <div className="mb-2.5 grid grid-cols-1 sm:grid-cols-3 gap-2 rounded-xl border border-slate-200/80 dark:border-white/10 bg-slate-50/75 dark:bg-white/[0.025] p-2.5">
                  <div className="sm:col-span-2">
                    <label className="md-fs-2xs block mb-1 font-semibold text-slate-500">
                      指定回复地址 (Reply-To，可选)
                    </label>
                    <input
                      value={replyTo}
                      onChange={(e) => setReplyTo(e.target.value)}
                      placeholder="收件人点击回复时自动投递至该邮箱，留空默认原发件箱"
                      className={INPUT_CLS}
                    />
                  </div>
                  <div>
                    <label className="md-fs-2xs block mb-1 font-semibold text-slate-500">
                      邮件紧急优先级
                    </label>
                    <UiSelect
                      size="sm"
                      className="w-full"
                      value={importance}
                      onChange={(val) =>
                        setImportance(val as "normal" | "high" | "low")
                      }
                      options={[
                        { value: "normal", label: "普通优先级" },
                        {
                          value: "high",
                          label: "高优先级（紧急）",
                          dotColor: "#ef4444",
                        },
                        {
                          value: "low",
                          label: "低优先级",
                          dotColor: "#94a3b8",
                        },
                      ]}
                    />
                  </div>
                </div>
              </motion.div>
            )}
          </AnimatePresence>
          <input
            ref={subjectInputRef}
            value={subject}
            onFocus={(e) => {
              setLastFocusedField("subject");
              captureFieldSelection("subject", e.currentTarget);
            }}
            onSelect={(e) => captureFieldSelection("subject", e.currentTarget)}
            onKeyUp={(e) => captureFieldSelection("subject", e.currentTarget)}
            onMouseUp={(e) => captureFieldSelection("subject", e.currentTarget)}
            onBlur={(e) => captureFieldSelection("subject", e.currentTarget)}
            onChange={(e) => {
              setSubject(e.target.value);
              captureFieldSelection("subject", e.currentTarget);
            }}
            placeholder={
              composeMode === "merge"
                ? "例如：您好 {{$2}}，您的专属激活码为 {{$3}}"
                : "输入邮件主题"
            }
            className={INPUT_CLS}
          />
        </div>
        <div className="space-y-1.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <label className="font-semibold">
                {composeMode === "merge" ? "正文模板（支持变量宏）" : "正文"}
              </label>
              <div className="md-fs-xs inline-flex rounded-lg bg-slate-100 dark:bg-white/8 p-0.5">
                <button
                  type="button"
                  onClick={() => {
                    setEditorMode("plain");
                    setPreviewHtml(false);
                  }}
                  className={`rounded-md px-2 py-0.5 font-semibold cursor-pointer ${
                    editorMode === "plain"
                      ? "md-pane-1 md-text-accent shadow-2xs"
                      : "text-slate-500"
                  }`}
                >
                  纯文本
                </button>
                <button
                  type="button"
                  onClick={() => setEditorMode("html")}
                  className={`rounded-md px-2 py-0.5 font-semibold cursor-pointer ${
                    editorMode === "html"
                      ? "md-pane-1 md-text-accent shadow-2xs"
                      : "text-slate-500"
                  }`}
                >
                  HTML 富文本
                </button>
              </div>
            </div>

            {editorMode === "html" && (
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => insertHtmlSnippet("<b>", "</b>")}
                  title="加粗"
                  className="rounded-lg border border-slate-200 dark:border-white/10 p-1 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                >
                  <Bold className="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => insertHtmlSnippet("<i>", "</i>")}
                  title="斜体"
                  className="rounded-lg border border-slate-200 dark:border-white/10 p-1 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                >
                  <Italic className="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() =>
                    insertHtmlSnippet(
                      '<code style="background:#f1f5f9;padding:2px 6px;border-radius:4px">',
                      "</code>",
                    )
                  }
                  title="代码片段"
                  className="rounded-lg border border-slate-200 dark:border-white/10 p-1 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                >
                  <Code2 className="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() =>
                    insertHtmlSnippet('<a href="https://example.com">', "</a>")
                  }
                  title="插入链接"
                  className="rounded-lg border border-slate-200 dark:border-white/10 p-1 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer"
                >
                  <Link2 className="h-3.5 w-3.5" />
                </button>
                {previewHtml && (
                  <button
                    type="button"
                    onClick={() => setPreviewDarkAdapt((v) => !v)}
                    title={
                      previewDarkAdapt
                        ? "当前为护眼暗色预览，点击切换原色白底纸张校对"
                        : "当前为原色白底预览，点击切换护眼暗色预览"
                    }
                    className={`md-fs-xs inline-flex items-center gap-1 rounded-lg border px-2 py-0.5 font-semibold transition cursor-pointer ${
                      previewDarkAdapt
                        ? "border-indigo-500/35 bg-indigo-500/12 text-indigo-700 dark:text-indigo-300 hover:bg-indigo-500/20"
                        : "border-slate-200 dark:border-white/10 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/8"
                    }`}
                  >
                    {previewDarkAdapt ? (
                      <>
                        <Moon className="h-3 w-3 shrink-0" />
                        <span>护眼暗色</span>
                      </>
                    ) : (
                      <>
                        <Sun className="h-3 w-3 shrink-0 text-amber-500" />
                        <span>原色白底</span>
                      </>
                    )}
                  </button>
                )}
                <button
                  type="button"
                  onClick={toggleComposeHtmlPreview}
                  className={`md-fs-xs inline-flex items-center gap-1 rounded-lg border px-2 py-0.5 cursor-pointer ${
                    previewHtml
                      ? "md-active-pill md-text-accent border"
                      : "border-slate-200 dark:border-white/10"
                  }`}
                >
                  <Eye className="h-3 w-3" />
                  {previewHtml ? "返回编辑" : "预览"}
                </button>
              </div>
            )}
          </div>

          {previewHtml && editorMode === "html" && (
            <div
              className={`rounded-xl border overflow-hidden transition-colors ${
                previewDarkAdapt
                  ? "border-slate-300/80 dark:border-white/12 bg-slate-950/60"
                  : "border-slate-200 dark:border-white/14 bg-white"
              }`}
            >
              <IsolatedEmailFrame
                html={buildSandboxedComposePreviewHtml()}
                darkAdapt={previewDarkAdapt}
                themeId={themeId}
                autoHeight={{
                  minPx: Math.max(160, Math.min(previewInitialHeight, 420)),
                  maxPx: 420,
                  initialPx: previewInitialHeight,
                }}
                onExternalLink={handleComposePreviewExternalLink}
                onNotify={onToast}
              />
            </div>
          )}

          <textarea
            ref={bodyTextareaRef}
            rows={composeMode === "merge" ? 6 : 8}
            value={body}
            onFocus={(e) => {
              setLastFocusedField("body");
              captureFieldSelection("body", e.currentTarget);
            }}
            onSelect={(e) => captureFieldSelection("body", e.currentTarget)}
            onKeyUp={(e) => captureFieldSelection("body", e.currentTarget)}
            onMouseUp={(e) => captureFieldSelection("body", e.currentTarget)}
            onBlur={(e) => captureFieldSelection("body", e.currentTarget)}
            onChange={(e) => {
              setBody(e.target.value);
              captureFieldSelection("body", e.currentTarget);
            }}
            placeholder={
              composeMode === "merge"
                ? "支持嵌入 {{email}}、{{$2}}、{{date}}、{{rand6}} 等变量宏，每位收件人独立渲染…"
                : editorMode === "html"
                  ? "支持输入 HTML 标签或使用右上角快捷格式按钮…"
                  : "输入邮件正文…"
            }
            className={
              previewHtml && editorMode === "html"
                ? "hidden"
                : `${INPUT_CLS} p-3 ${editorMode === "html" ? "font-mono" : ""}`
            }
          />
        </div>

        <div className="space-y-1.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <span className="font-semibold">{`附件 (${attachments.length}/20)`}</span>
              <span className="md-fs-2xs text-slate-400">
                支持直接拖入文件或按 Ctrl+V 粘贴剪贴板截图
              </span>
            </div>
            <motion.button
              type="button"
              whileTap={{ scale: 0.96 }}
              onClick={handlePickAttachment}
              className="inline-flex items-center gap-1 rounded-xl border border-slate-200 dark:border-white/10 px-2.5 py-1 hover:bg-slate-50 dark:hover:bg-white/6 transition cursor-pointer"
            >
              <Paperclip className="h-3.5 w-3.5" /> 添加附件
            </motion.button>
          </div>
          {attachments.length > 0 && (
            <div className="flex flex-wrap gap-1.5">
              {attachments.map((a, idx) => (
                <span
                  key={`${a.path || a.filename}-${idx}`}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200/80 dark:border-white/10 bg-slate-100/80 dark:bg-white/[0.05] px-2.5 py-1"
                >
                  {a.contentType.startsWith("image/") ? (
                    <ImageIcon className="h-3 w-3 text-emerald-500" />
                  ) : (
                    <Paperclip className="h-3 w-3 text-slate-400" />
                  )}
                  <span data-no-i18n="true">{a.filename}</span>
                  {a.size > 0 && (
                    <span data-no-i18n="true" className="md-fs-2xs text-slate-400">
                      {`(${Math.max(1, Math.round(a.size / 1024))} KB)`}
                    </span>
                  )}
                  <button
                    type="button"
                    onClick={() =>
                      setAttachments((prev) =>
                        prev.filter((_, itemIdx) => itemIdx !== idx),
                      )
                    }
                    className="text-slate-400 hover:text-red-500 cursor-pointer"
                  >
                    ×
                  </button>
                </span>
              ))}
            </div>
          )}
        </div>

        {composeMode === "standard" && senderAccounts.length > 1 && (
          <div
            onClick={() => setBatchConfirmed((v) => !v)}
            className="flex items-center justify-between gap-3 rounded-xl border border-amber-500/20 bg-amber-500/10 p-3 text-amber-800 dark:text-amber-300 font-medium cursor-pointer select-none"
          >
            <span>
              {`我确认使用所选 ${senderAccounts.length} 个邮箱分别发送这封邮件`}
            </span>
            <UiSwitch checked={batchConfirmed} onChange={setBatchConfirmed} />
          </div>
        )}
      </div>

      <div className="flex flex-wrap justify-end gap-2 border-t border-slate-200/70 dark:border-white/[0.08] px-5 py-3 bg-slate-50/60 dark:bg-white/[0.02] shrink-0">
        {sending && composeMode === "merge" && (
          <motion.button
            type="button"
            whileTap={{ scale: 0.96 }}
            disabled={stoppingMerge}
            onClick={handleStopMailMerge}
            className="inline-flex items-center gap-1.5 rounded-xl bg-gradient-to-r from-amber-500 to-rose-500 px-3.5 py-1.5 text-xs font-semibold text-white shadow-sm hover:opacity-92 disabled:opacity-50 transition cursor-pointer"
          >
            <X className="h-3.5 w-3.5" />
            {stoppingMerge ? "正在停止…" : "停止群发"}
          </motion.button>
        )}
        <button
          disabled={sending}
          onClick={onClose}
          className="rounded-xl px-3.5 py-1.5 text-xs font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/6 disabled:opacity-40 transition cursor-pointer"
        >
          取消
        </button>
        <motion.button
          whileTap={{ scale: 0.96 }}
          disabled={
            sending ||
            !body.trim() ||
            (composeMode === "standard"
              ? !batchConfirmed
              : parsedMerge.rows.length === 0 ||
                effectiveMergeSenders.length === 0)
          }
          onClick={handleSend}
          className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-4 py-1.5 text-xs font-semibold text-white shadow-sm hover:opacity-92 disabled:opacity-40 transition cursor-pointer"
        >
          <Send className="h-3.5 w-3.5" />
          {sending
            ? composeMode === "merge"
              ? `轮换发送中 (${mergeProgress?.completed ?? 0}/${parsedMerge.rows.length})…`
              : "发送中…"
            : composeMode === "merge"
              ? `开始轮换群发 (${parsedMerge.rows.length} 人)`
              : "确认发送"}
        </motion.button>
      </div>
    </ModalShell>
  );
};

// ======================== 4. 多条件内容筛选、傻瓜截取与批量附件/激活弹窗 ========================

const LongMatchCopyCapsule: React.FC<{
  value: string;
  onCopied?: (val: string) => void;
}> = ({ value, onCopied }) => {
  const [copied, setCopied] = useState(false);
  const timerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
      }
    };
  }, []);

  const handleCopy = async (e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      await api.writeClipboardText(value, true);
      setCopied(true);
      onCopied?.(value);
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
      }
      timerRef.current = window.setTimeout(() => {
        timerRef.current = null;
        setCopied(false);
      }, 1500);
    } catch {
      // ignore
    }
  };

  return (
    <motion.button
      type="button"
      whileTap={{ scale: 0.985 }}
      onClick={handleCopy}
      title={`点击一键复制完整命中内容：\n${value}`}
      className={`group/lchip md-fs-xs inline-flex max-w-full items-center gap-1.5 rounded-lg border px-2 py-1 text-left font-mono font-semibold transition cursor-pointer ${
        copied
          ? "border-emerald-500/45 bg-emerald-500/18 text-emerald-700 dark:text-emerald-300"
          : "border-emerald-500/28 bg-emerald-500/10 text-emerald-800 dark:text-emerald-300 hover:bg-emerald-500/18 hover:border-emerald-500/40"
      }`}
    >
      <span
        data-no-i18n="true"
        className="line-clamp-2 break-all leading-snug"
      >
        {value}
      </span>
      <span className="inline-flex h-3.5 w-3.5 shrink-0 items-center justify-center">
        <AnimatePresence mode="wait" initial={false}>
          {copied ? (
            <motion.span
              key="copied"
              initial={{ scale: 0.45, opacity: 0, rotate: -22 }}
              animate={{ scale: 1, opacity: 1, rotate: 0 }}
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
              animate={{ scale: 1, opacity: 0.7 }}
              exit={{ scale: 0.75, opacity: 0 }}
              transition={{ duration: 0.11 }}
              className="inline-flex items-center justify-center group-hover/lchip:opacity-100"
            >
              <Copy className="h-2.5 w-2.5" />
            </motion.span>
          )}
        </AnimatePresence>
      </span>
    </motion.button>
  );
};

export const ContentFilterModal: React.FC<{
  currentAccount: EmailAccount | null;
  zIndexClass?: string;
  onMessagesChanged?: () => void;
  onClose: () => void;
  onToast: (msg: string) => void;
}> = ({
  currentAccount,
  zIndexClass,
  onMessagesChanged,
  onClose,
  onToast,
}) => {
  useLocale();
  const dialog = useDialog();
  const isWarmup = useIsModalWarmup();
  const [query, setQuery] = useState("");
  const [mode, setMode] = useState<"literal" | "wildcard" | "regex">("literal");
  const [scope, setScope] = useState<"all" | "current">(
    currentAccount ? "current" : "all",
  );
  const [folderScope, setFolderScope] = useState<
    "all" | "inbox" | "junk" | "sent"
  >("all");
  const [recentDays, setRecentDays] = useState<number>(0);
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [logic, setLogic] = useState<"and" | "or">("and");
  const [conditions, setConditions] = useState<FilterConditionItem[]>([]);
  const [extractBefore, setExtractBefore] = useState("");
  const [extractAfter, setExtractAfter] = useState("");
  const [catchAllFilter, setCatchAllFilter] = useState("");

  const [hits, setHits] = useState<ContentFilterHit[]>([]);
  const [loading, setLoading] = useState(false);
  const [exportingAtt, setExportingAtt] = useState(false);
  const [visitingLinks, setVisitingLinks] = useState(false);
  const [pendingDeleteIds, setPendingDeleteIds] = useState<number[] | null>(
    null,
  );
  const [deletingMatched, setDeletingMatched] = useState(false);
  const filterScrollRef = useRef<HTMLDivElement | null>(null);

  const FILTER_HITS_GRID_COLS =
    "minmax(11rem, 1.4fr) 5.2rem minmax(10.5rem, 1.45fr) minmax(9rem, 1.1fr) minmax(13rem, 1.85fr) 5.8rem";

  const hitsVirtualizer = useVirtualizer({
    count: hits.length,
    getScrollElement: () => filterScrollRef.current,
    getItemKey: (index) => {
      const h = hits[index];
      return h ? `${h.messageId}-${index}` : index;
    },
    estimateSize: () => 46,
    measureElement: (el) => (el as HTMLElement).offsetHeight,
    overscan: 14,
  });

  const activeConditions = useMemo(
    () => conditions.filter((c) => c.value.trim().length > 0),
    [conditions],
  );

  const canRun = useMemo(
    () =>
      Boolean(
        query.trim() ||
          activeConditions.length > 0 ||
          extractBefore.trim() ||
          extractAfter.trim() ||
          catchAllFilter.trim() ||
          recentDays > 0,
      ),
    [
      query,
      activeConditions.length,
      extractBefore,
      extractAfter,
      catchAllFilter,
      recentDays,
    ],
  );

  const uniqueMatchedMessageIds = useMemo(() => {
    const ids = new Set<number>();
    for (const h of hits) {
      if (h.messageId > 0) ids.add(h.messageId);
    }
    return Array.from(ids);
  }, [hits]);

  const totalMatchedAttachments = useMemo(() => {
    const seen = new Map<number, number>();
    for (const h of hits) {
      if (h.messageId > 0 && (h.attachmentCount ?? 0) > 0) {
        seen.set(h.messageId, h.attachmentCount ?? 0);
      }
    }
    let sum = 0;
    for (const cnt of seen.values()) sum += cnt;
    return sum;
  }, [hits]);

  const uniqueActionLinks = useMemo(() => {
    const urls = new Set<string>();
    for (const h of hits) {
      if (h.actionLink && /^https?:\/\//i.test(h.actionLink)) {
        urls.add(h.actionLink.trim());
      } else if (/^https?:\/\/\S+$/i.test(h.matchedContent.trim())) {
        urls.add(h.matchedContent.trim());
      }
    }
    return Array.from(urls);
  }, [hits]);

  const handleAddCondition = () => {
    setShowAdvanced(true);
    setConditions((prev) => [
      ...prev,
      { field: "sender", op: "contains", value: "" },
    ]);
  };

  const handleUpdateCondition = (
    idx: number,
    patch: Partial<FilterConditionItem>,
  ) => {
    setConditions((prev) =>
      prev.map((item, i) => (i === idx ? { ...item, ...patch } : item)),
    );
  };

  const handleRemoveCondition = (idx: number) => {
    setConditions((prev) => prev.filter((_, i) => i !== idx));
  };

  const handleRun = async () => {
    if (!canRun) return;
    setLoading(true);
    try {
      const res = await api.runAdvancedContentFilter({
        logic,
        conditions: activeConditions,
        query,
        mode,
        extractBefore,
        extractAfter,
        recentDays,
        accountId:
          scope === "current" && currentAccount
            ? currentAccount.accountId
            : null,
        folderScope,
        catchAllRecipient: catchAllFilter.trim() || null,
      });
      setHits(res);
      filterScrollRef.current?.scrollTo({ top: 0 });
      onToast(`筛选完成：共命中 ${res.length} 条结果`);
    } catch (e) {
      onToast(`筛选失败：${String(e)}`);
    } finally {
      setLoading(false);
    }
  };

  const handleBatchExportAttachments = async () => {
    if (uniqueMatchedMessageIds.length === 0) return;
    const picked = await openDialog({
      directory: true,
      multiple: false,
      title: tr("选择命中邮件附件批量导出文件夹"),
    });
    if (!picked || Array.isArray(picked)) return;
    setExportingAtt(true);
    try {
      const out = await api.batchExportAttachments(
        uniqueMatchedMessageIds,
        picked,
      );
      if (out.exportedFiles === 0) {
        onToast("当前命中的邮件中未包含可导出的本地附件");
      } else {
        const kb = Math.max(1, Math.round(out.totalBytes / 1024));
        onToast(
          `📎 已批量导出 ${out.exportedFiles} 个附件（共 ${kb} KB）至 ${out.targetDir}`,
        );
      }
    } catch (e) {
      onToast(`批量导出附件失败：${String(e)}`);
    } finally {
      setExportingAtt(false);
    }
  };

  const handleBatchSilentVisitLinks = async () => {
    if (uniqueActionLinks.length === 0) return;
    const confirmed = await dialog.confirm({
      title: "批量静默请求验证 / 激活链接",
      message: `即将通过本地安全网络引擎（已开启代理池时自动轮换代理 IP）静默请求提取到的 ${uniqueActionLinks.length} 条 HTTP/HTTPS 链接，自动拦截内网地址。是否继续？`,
      confirmLabel: "立即静默激活",
    });
    if (!confirmed) return;
    setVisitingLinks(true);
    try {
      const out = await api.batchVisitActionLinks(uniqueActionLinks, true);
      onToast(
        out.failed > 0
          ? `⚡ 批量静默激活完成：成功 ${out.succeeded} / ${out.total}，异常 ${out.failed}`
          : `⚡ 批量静默激活完成：成功 ${out.succeeded} / ${out.total}`,
      );
    } catch (e) {
      onToast(`批量静默请求失败：${String(e)}`);
    } finally {
      setVisitingLinks(false);
    }
  };

  const handleBatchOpenInBrowser = async () => {
    if (uniqueActionLinks.length === 0) return;
    const batch = uniqueActionLinks.slice(0, 15);
    const confirmed = await dialog.confirm({
      title: "浏览器批量打开链接",
      message:
        uniqueActionLinks.length > 15
          ? `即将在系统默认浏览器中批量打开 ${batch.length} 条提取链接（为防卡死单次最多打开前 15 条，超过数量建议使用“静默激活”）。是否继续？`
          : `即将在系统默认浏览器中批量打开 ${batch.length} 条提取链接。是否继续？`,
      confirmLabel: "批量打开",
    });
    if (!confirmed) return;
    for (const url of batch) {
      try {
        await api.openExternalUrl(url);
      } catch {
        // ignore single failure
      }
    }
    onToast(`已在浏览器打开 ${batch.length} 条链接`);
  };

  const handleBatchExportHtml = async () => {
    if (uniqueMatchedMessageIds.length === 0) return;
    const picked = await openDialog({
      directory: true,
      multiple: false,
      title: tr("选择邮件 HTML 网页归档导出目录"),
    });
    if (!picked || Array.isArray(picked)) return;
    setExportingAtt(true);
    try {
      const out = await api.exportMessagesHtmlArchive(
        uniqueMatchedMessageIds,
        picked,
      );
      onToast(
        `已批量导出 ${out.exportedFiles} 封独立可打印 HTML 邮件至 ${out.targetDir}`,
      );
    } catch (e) {
      onToast(`批量导出 HTML 失败：${String(e)}`);
    } finally {
      setExportingAtt(false);
    }
  };

  const handleCopyAll = async () => {
    const maxGroups = hits.reduce(
      (mx, h) => Math.max(mx, h.captureGroups?.length ?? 0),
      0,
    );
    const groupHeaders = Array.from({ length: maxGroups }, (_, idx) =>
      tr(`提取分组${idx + 1} ($${idx + 1})`),
    );
    const headerCols = [
      tr("邮箱账号"),
      tr("泛解析子号"),
      tr("文件夹"),
      tr("邮件主题"),
      tr("发件人"),
      tr("匹配内容"),
      ...groupHeaders,
      tr("邮件备注"),
      tr("收件时间"),
    ];
    const lines = [
      headerCols.join("\t"),
      ...hits.map((h) => {
        const gCols = Array.from(
          { length: maxGroups },
          (_, idx) => h.captureGroups?.[idx] ?? "",
        );
        return [
          h.accountEmail,
          h.catchAllRecipient || "",
          h.folder || "INBOX",
          h.subject,
          h.sender,
          h.matchedContent,
          ...gCols,
          h.note || "",
          h.receivedAt,
        ].join("\t");
      }),
    ];
    await api.writeClipboardText(lines.join("\n"));
    onToast(`已复制全部 ${hits.length} 条结果`);
  };

  const handleExecuteMatchedDelete = async (
    deleteRemote: boolean,
    skipTombstone: boolean = false,
  ) => {
    if (!pendingDeleteIds || pendingDeleteIds.length === 0) return;
    setDeletingMatched(true);
    try {
      const out = await api.deleteMessagesWithOptions(
        pendingDeleteIds,
        deleteRemote,
        skipTombstone,
      );
      const delSet = new Set(pendingDeleteIds);
      setHits((prev) => prev.filter((h) => !delSet.has(h.messageId)));
      setPendingDeleteIds(null);
      onMessagesChanged?.();
      if (deleteRemote && out.remoteRequested > 0) {
        onToast(
          out.remoteErrors.length === 0
            ? `已删除 ${out.localDeleted} 封命中邮件（远端同步删除 ${out.remoteDeleted} 封）`
            : `本地已删除 ${out.localDeleted} 封（远端 ${out.remoteDeleted}/${out.remoteRequested}：${out.remoteErrors[0]}）`,
        );
      } else {
        onToast(`已批量删除 ${out.localDeleted} 封命中邮件`);
      }
    } catch (e) {
      onToast(`删除命中邮件失败：${String(e)}`);
    } finally {
      setDeletingMatched(false);
    }
  };

  const handleExport = async (fmt: "csv" | "txt") => {
    const target = await saveDialog({
      defaultPath: `maildesk-filter.${fmt}`,
      filters: [{ name: fmt.toUpperCase(), extensions: [fmt] }],
    });
    if (!target) return;
    try {
      await api.exportContentFilterHits(target, fmt, hits);
      onToast(`已导出到 ${target}`);
    } catch (e) {
      onToast(`导出失败：${String(e)}`);
    }
  };

  const advBadgeCount =
    activeConditions.length +
    (extractBefore.trim() || extractAfter.trim() ? 1 : 0) +
    (catchAllFilter.trim() ? 1 : 0);

  return (
    <ModalShell
      onClose={onClose}
      maxWidthClass="max-w-5xl"
      heightClass="max-h-[86vh]"
      zIndexClass={zIndexClass ?? "z-[62]"}
    >
      <div className="flex items-center justify-between border-b border-slate-200/70 dark:border-white/[0.08] px-5 py-3.5 shrink-0">
        <div className="flex items-center gap-2">
          <h3 className="text-sm font-bold text-slate-900 dark:text-white">
            多条件组合筛选、前后词截取与批量导出
          </h3>
          <span className="md-fs-2xs rounded-full bg-blue-500/12 px-2 py-0.5 font-semibold text-blue-600 dark:text-blue-300">
            支持零正则截取 · 批导附件 · 批量激活链接
          </span>
        </div>
        <button
          onClick={onClose}
          className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 transition cursor-pointer"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="border-b border-slate-200/70 dark:border-white/[0.08] p-3.5 space-y-2.5 text-xs shrink-0">
        <div className="flex flex-wrap items-center gap-2">
          <input
            autoFocus={!isWarmup}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.nativeEvent.isComposing || e.keyCode === 229) return;
              if (e.key === "Enter" && canRun) handleRun();
            }}
            placeholder="输入关键词、域名/URL（自动提取完整链接）或正则表达式（也可留空仅按下方组合条件截取）…"
            className="md-input flex-1 min-w-[210px] rounded-xl border border-slate-200 dark:border-white/10 bg-slate-50 dark:bg-white/[0.04] px-3 py-1.5"
          />
          <UiSelect
            className="w-32"
            value={mode}
            onChange={(val) =>
              setMode(val as "literal" | "wildcard" | "regex")
            }
            options={[
              { value: "literal", label: "精确包含" },
              { value: "wildcard", label: "通配符 (* / ?)" },
              { value: "regex", label: "正则表达式" },
            ]}
          />
          <UiSelect
            className="min-w-[8rem]"
            value={scope}
            onChange={(val) => setScope(val as "all" | "current")}
            options={[
              { value: "all", label: "全部邮箱" },
              ...(currentAccount
                ? [
                    {
                      value: "current",
                      label: `当前 · ${currentAccount.email}`,
                    },
                  ]
                : []),
            ]}
          />
          <UiSelect
            className="min-w-[9.5rem]"
            value={folderScope}
            onChange={(val) =>
              setFolderScope(val as "all" | "inbox" | "junk" | "sent")
            }
            options={[
              { value: "all", label: "全部文件夹" },
              { value: "inbox", label: "仅收件箱", dotColor: "#3b82f6" },
              { value: "junk", label: "仅垃圾箱", dotColor: "#f59e0b" },
              { value: "sent", label: "仅已发送", dotColor: "#06b6d4" },
            ]}
          />
          <UiSelect
            className="w-28"
            value={String(recentDays)}
            onChange={(val) => setRecentDays(Number(val) || 0)}
            options={[
              { value: "0", label: "不限时间" },
              { value: "1", label: "最近 1 天" },
              { value: "3", label: "最近 3 天" },
              { value: "7", label: "最近 7 天" },
              { value: "30", label: "最近 30 天" },
            ]}
          />
          <button
            type="button"
            onClick={() => setShowAdvanced((v) => !v)}
            className={`inline-flex items-center gap-1 rounded-xl border px-2.5 py-1.5 font-semibold transition cursor-pointer ${
              showAdvanced || advBadgeCount > 0
                ? "md-active-pill md-text-accent"
                : "border-slate-200 dark:border-white/10 text-slate-600 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-white/6"
            }`}
          >
            <Plus className="h-3.5 w-3.5" />
            组合条件 & 前后截取
            {advBadgeCount > 0 && (
              <span className="md-fs-2xs rounded-full bg-[var(--md-accent)] px-1.5 py-0.2 text-white">
                {advBadgeCount}
              </span>
            )}
          </button>
          <motion.button
            whileTap={{ scale: 0.96 }}
            disabled={loading || !canRun}
            onClick={handleRun}
            className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 font-semibold text-white shadow-sm hover:opacity-92 disabled:opacity-40 transition cursor-pointer"
          >
            <Filter className="h-3.5 w-3.5" />
            {loading ? "筛选中…" : "开始筛选"}
          </motion.button>
        </div>

        <AnimatePresence initial={false}>
          {showAdvanced && (
            <motion.div
              initial={{ opacity: 0, height: 0 }}
              animate={{ opacity: 1, height: "auto" }}
              exit={{ opacity: 0, height: 0 }}
              transition={{ duration: 0.18, ease: [0.22, 1, 0.36, 1] }}
              className="overflow-hidden"
            >
              <div className="rounded-2xl border border-slate-200/80 dark:border-white/[0.08] bg-slate-50/75 dark:bg-white/[0.025] p-3 space-y-2.5">
                <div className="grid grid-cols-1 md:grid-cols-3 gap-2">
                  <div>
                    <label className="md-fs-2xs font-semibold text-slate-500 block mb-1">
                      零正则前特征词（支持 || 分隔多列同时截取）
                    </label>
                    <input
                      value={extractBefore}
                      onChange={(e) => setExtractBefore(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.nativeEvent.isComposing || e.keyCode === 229)
                          return;
                        if (e.key === "Enter" && canRun) handleRun();
                      }}
                      placeholder="例如：订单号：||金额： 或 code is "
                      className={INPUT_CLS}
                    />
                  </div>
                  <div>
                    <label className="md-fs-2xs font-semibold text-slate-500 block mb-1">
                      零正则后特征词（支持 || 分隔对应每列结束词）
                    </label>
                    <input
                      value={extractAfter}
                      onChange={(e) => setExtractAfter(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.nativeEvent.isComposing || e.keyCode === 229)
                          return;
                        if (e.key === "Enter" && canRun) handleRun();
                      }}
                      placeholder="例如：，||元 或 ."
                      className={INPUT_CLS}
                    />
                  </div>
                  <div>
                    <label className="md-fs-2xs font-semibold text-slate-500 block mb-1">
                      泛解析子号定向过滤（Catch-All 子邮箱）
                    </label>
                    <input
                      value={catchAllFilter}
                      onChange={(e) => setCatchAllFilter(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.nativeEvent.isComposing || e.keyCode === 229)
                          return;
                        if (e.key === "Enter" && canRun) handleRun();
                      }}
                      placeholder="例如：shop01@yourdomain.com"
                      className={INPUT_CLS}
                    />
                  </div>
                </div>

                <div className="pt-2 border-t border-slate-200/60 dark:border-white/[0.06] space-y-2">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <span className="font-semibold text-slate-700 dark:text-slate-200">
                        多字段逻辑条件
                      </span>
                      <div className="md-fs-2xs inline-flex rounded-lg border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.04] p-0.5">
                        <button
                          type="button"
                          onClick={() => setLogic("and")}
                          className={`rounded-md px-2 py-0.5 font-semibold cursor-pointer ${
                            logic === "and"
                              ? "md-active-pill md-text-accent"
                              : "text-slate-500"
                          }`}
                        >
                          满足全部 (AND)
                        </button>
                        <button
                          type="button"
                          onClick={() => setLogic("or")}
                          className={`rounded-md px-2 py-0.5 font-semibold cursor-pointer ${
                            logic === "or"
                              ? "md-active-pill md-text-accent"
                              : "text-slate-500"
                          }`}
                        >
                          满足任一 (OR)
                        </button>
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={handleAddCondition}
                      className="md-hover-accent-border md-fs-xs inline-flex items-center gap-1 rounded-xl border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.05] px-2.5 py-1 font-semibold text-slate-700 dark:text-slate-200 cursor-pointer"
                    >
                      <Plus className="h-3 w-3 md-text-accent" />
                      添加条件行
                    </button>
                  </div>

                  {conditions.map((cond, idx) => (
                    <div key={idx} className="flex flex-wrap items-center gap-2">
                      <UiSelect
                        size="sm"
                        className="w-40"
                        value={cond.field}
                        onChange={(val) =>
                          handleUpdateCondition(idx, {
                            field: val as FilterConditionItem["field"],
                          })
                        }
                        options={[
                          { value: "any", label: "全部字段" },
                          { value: "sender", label: "发件人" },
                          { value: "recipient", label: "收件人 / 泛解析子号" },
                          { value: "subject", label: "邮件主题" },
                          { value: "body", label: "邮件正文" },
                          { value: "note", label: "邮件备注" },
                        ]}
                      />
                      <UiSelect
                        size="sm"
                        className="w-28"
                        value={cond.op}
                        onChange={(val) =>
                          handleUpdateCondition(idx, {
                            op: val as FilterConditionItem["op"],
                          })
                        }
                        options={[
                          { value: "contains", label: "包含" },
                          { value: "not_contains", label: "不包含" },
                          { value: "equals", label: "等于" },
                          { value: "starts_with", label: "前缀匹配" },
                          { value: "regex", label: "正则匹配" },
                        ]}
                      />
                      <input
                        value={cond.value}
                        onChange={(e) =>
                          handleUpdateCondition(idx, { value: e.target.value })
                        }
                        onKeyDown={(e) => {
                          if (e.nativeEvent.isComposing || e.keyCode === 229)
                            return;
                          if (e.key === "Enter" && canRun) handleRun();
                        }}
                        placeholder="输入该字段匹配值…"
                        className="md-input flex-1 min-w-[160px] rounded-xl border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.05] px-2.5 py-1"
                      />
                      <button
                        type="button"
                        onClick={() => handleRemoveCondition(idx)}
                        className="rounded-lg p-1 text-slate-400 hover:bg-red-500/10 hover:text-red-500 cursor-pointer"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  ))}
                </div>
              </div>
            </motion.div>
          )}
        </AnimatePresence>
      </div>

      <div
        ref={filterScrollRef}
        className="flex-1 overflow-auto min-h-0 relative"
      >
        <div className="min-w-[56rem] min-h-full flex flex-col text-left text-xs">
          <div
            style={{ gridTemplateColumns: FILTER_HITS_GRID_COLS }}
            className="md-fs-sm sticky top-0 z-10 grid items-center gap-x-2.5 border-b border-slate-200/75 dark:border-white/[0.08] bg-slate-100/95 dark:bg-[#131b2e]/95 backdrop-blur px-3 py-2.5 font-bold text-slate-600 dark:text-slate-300 whitespace-nowrap select-none"
          >
            <div>邮箱账号 / 子号</div>
            <div>文件夹</div>
            <div>邮件主题</div>
            <div>发件人</div>
            <div>提取 / 匹配内容</div>
            <div>时间</div>
          </div>

          {hits.length === 0 ? (
            <div className="flex flex-1 items-center justify-center p-12 text-center text-slate-400">
              输入关键词、前后特征词或组合条件后点击“开始筛选”
            </div>
          ) : (
            <div
              style={{
                height: `${hitsVirtualizer.getTotalSize()}px`,
                width: "100%",
                position: "relative",
              }}
            >
              {hitsVirtualizer.getVirtualItems().map((virtualRow) => {
                const i = virtualRow.index;
                const h = hits[i];
                if (!h) return null;
                const subAddr =
                  h.catchAllRecipient &&
                  h.catchAllRecipient.toLowerCase() !==
                    h.accountEmail.toLowerCase()
                    ? h.catchAllRecipient
                    : "";
                return (
                  <div
                    key={`${h.messageId}-${i}`}
                    data-index={virtualRow.index}
                    ref={hitsVirtualizer.measureElement}
                    style={{
                      position: "absolute",
                      top: 0,
                      left: 0,
                      width: "100%",
                      transform: `translateY(${virtualRow.start}px)`,
                      willChange: "transform",
                      gridTemplateColumns: FILTER_HITS_GRID_COLS,
                    }}
                    className="grid items-center gap-x-2.5 border-b border-slate-100 dark:border-white/[0.06] px-3 py-2 hover:bg-slate-50/80 dark:hover:bg-white/[0.03] select-text transition-colors"
                  >
                    <div className="min-w-0">
                      <div
                        data-no-i18n="true"
                        title={h.accountEmail}
                        className="truncate font-medium"
                      >
                        {h.accountEmail}
                      </div>
                      {subAddr && (
                        <span
                          title={`泛解析 / 别名子号：${subAddr}`}
                          className="md-fs-2xs mt-0.5 inline-flex max-w-full items-center gap-1 rounded bg-violet-500/15 px-1.5 py-0.5 font-mono font-semibold text-violet-700 dark:text-violet-300 truncate"
                        >
                          <span className="shrink-0">子号</span>
                          <span data-no-i18n="true" className="truncate">
                            {subAddr}
                          </span>
                        </span>
                      )}
                    </div>
                    <div className="min-w-0 whitespace-nowrap">
                      {classifyFolderKind(h.folder) === "junk" ? (
                        <span className="md-fs-xs rounded bg-amber-500/15 px-1.5 py-0.5 font-bold text-amber-600 dark:text-amber-300">
                          垃圾箱
                        </span>
                      ) : classifyFolderKind(h.folder) === "sent" ? (
                        <span className="md-fs-xs rounded bg-cyan-500/15 px-1.5 py-0.5 font-bold text-cyan-700 dark:text-cyan-300">
                          已发送
                        </span>
                      ) : (
                        <span
                          data-no-i18n="true"
                          title={h.folder || "INBOX"}
                          className="md-fs-sm block truncate text-slate-500"
                        >
                          {h.folder || "INBOX"}
                        </span>
                      )}
                    </div>
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5 min-w-0">
                        <span
                          data-no-i18n={h.subject ? "true" : undefined}
                          title={h.subject || tr("（无主题）")}
                          className="truncate"
                        >
                          {h.subject || "（无主题）"}
                        </span>
                        {(h.attachmentCount ?? 0) > 0 && (
                          <span className="md-fs-2xs shrink-0 inline-flex items-center gap-0.5 rounded bg-slate-200/80 dark:bg-white/10 px-1.5 py-0.5 font-semibold text-slate-600 dark:text-slate-300">
                            <Paperclip className="h-2.5 w-2.5" />
                            {h.attachmentCount}
                          </span>
                        )}
                      </div>
                    </div>
                    <div
                      data-no-i18n="true"
                      className="min-w-0 truncate"
                      title={h.sender}
                    >
                      {h.sender}
                    </div>
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-1.5">
                        {h.captureGroups && h.captureGroups.length > 0 ? (
                          h.captureGroups.map((grp, gIdx) => (
                            <span
                              key={`${gIdx}-${grp}`}
                              className="inline-flex items-center gap-1 max-w-full"
                            >
                              <span
                                data-no-i18n="true"
                                className="md-fs-2xs shrink-0 rounded bg-indigo-500/12 px-1 py-0.5 font-mono font-bold text-indigo-600 dark:text-indigo-300"
                              >
                                {`$${gIdx + 1}`}
                              </span>
                              {(grp || "").length > 36 ? (
                                <LongMatchCopyCapsule
                                  value={grp}
                                  onCopied={(val) =>
                                    onToast(
                                      `已复制分组 $${gIdx + 1}：${
                                        val.length > 42
                                          ? `${val.slice(0, 42)}…`
                                          : val
                                      }`,
                                    )
                                  }
                                />
                              ) : (
                                <CopyChip
                                  compact
                                  value={grp || "—"}
                                  onCopied={(val) =>
                                    onToast(`已复制分组 $${gIdx + 1}：${val}`)
                                  }
                                />
                              )}
                            </span>
                          ))
                        ) : h.matchedContent.length <= 36 &&
                          !/^https?:\/\//i.test(h.matchedContent) ? (
                          <CopyChip
                            compact
                            value={h.matchedContent}
                            onCopied={(val) => onToast(`已复制：${val}`)}
                          />
                        ) : (
                          <LongMatchCopyCapsule
                            value={h.matchedContent}
                            onCopied={(val) =>
                              onToast(
                                `已复制：${
                                  val.length > 42 ? `${val.slice(0, 42)}…` : val
                                }`,
                              )
                            }
                          />
                        )}
                        {h.note && (
                          <span
                            data-no-i18n="true"
                            className="md-fs-2xs inline-flex items-center gap-0.5 rounded bg-amber-500/15 px-1.5 py-0.5 font-semibold text-amber-700 dark:text-amber-300"
                          >
                            <Bookmark className="h-2.5 w-2.5 fill-current" />
                            {h.note}
                          </span>
                        )}
                        {h.actionLink && (
                          <ActionLinkChip
                            compact
                            url={h.actionLink}
                            onOpenExternal={(u) => api.openExternalUrl(u)}
                            onCopied={() => onToast("已复制激活链接")}
                          />
                        )}
                      </div>
                    </div>
                    <div
                      title={formatFullLocalTime(h.receivedAt)}
                      className="text-slate-400 whitespace-nowrap tabular-nums"
                    >
                      {formatSmartLocalTime(h.receivedAt)}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2 border-t border-slate-200/70 dark:border-white/[0.08] px-5 py-3 bg-slate-50/60 dark:bg-white/[0.02] text-xs shrink-0">
        <div className="flex flex-wrap items-center gap-2 text-slate-500">
          <span className="font-semibold tabular-nums">
            {`共 ${hits.length} 条结果（涉及 ${uniqueMatchedMessageIds.length} 封邮件）`}
          </span>
          {totalMatchedAttachments > 0 && (
            <span className="md-fs-2xs rounded-full bg-emerald-500/12 px-2 py-0.5 font-semibold text-emerald-700 dark:text-emerald-300">
              {`含 ${totalMatchedAttachments} 个附件`}
            </span>
          )}
          {uniqueActionLinks.length > 0 && (
            <span className="md-fs-2xs rounded-full bg-indigo-500/12 px-2 py-0.5 font-semibold text-indigo-700 dark:text-indigo-300">
              {`含 ${uniqueActionLinks.length} 条激活链接`}
            </span>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-1.5">
          {uniqueActionLinks.length > 0 && (
            <>
              <motion.button
                whileTap={{ scale: 0.96 }}
                disabled={visitingLinks}
                onClick={handleBatchSilentVisitLinks}
                className="inline-flex items-center gap-1 rounded-xl border border-indigo-500/30 bg-indigo-500/10 px-2.5 py-1.5 font-semibold text-indigo-700 dark:text-indigo-300 hover:bg-indigo-500/18 disabled:opacity-40 transition cursor-pointer"
              >
                <Zap className="h-3.5 w-3.5" />
                {visitingLinks
                  ? "静默激活中…"
                  : `静默激活链接 (${uniqueActionLinks.length})`}
              </motion.button>
              <motion.button
                whileTap={{ scale: 0.96 }}
                onClick={handleBatchOpenInBrowser}
                className="inline-flex items-center gap-1 rounded-xl border border-slate-200 dark:border-white/10 px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/6 transition cursor-pointer"
              >
                <ExternalLink className="h-3.5 w-3.5" />
                浏览器批开
              </motion.button>
            </>
          )}
          {uniqueMatchedMessageIds.length > 0 && (
            <>
              <motion.button
                whileTap={{ scale: 0.96 }}
                disabled={exportingAtt}
                onClick={handleBatchExportHtml}
                className="inline-flex items-center gap-1 rounded-xl border border-indigo-500/30 bg-indigo-500/10 px-2.5 py-1.5 font-semibold text-indigo-700 dark:text-indigo-300 hover:bg-indigo-500/18 disabled:opacity-40 transition cursor-pointer"
              >
                <FileCode className="h-3.5 w-3.5" />
                导出 HTML 归档 ({uniqueMatchedMessageIds.length})
              </motion.button>
              <motion.button
                whileTap={{ scale: 0.96 }}
                disabled={exportingAtt}
                onClick={handleBatchExportAttachments}
                className="inline-flex items-center gap-1 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-1.5 font-semibold text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/18 disabled:opacity-40 transition cursor-pointer"
              >
                <FolderOpen className="h-3.5 w-3.5" />
                {exportingAtt
                  ? "导出附件中…"
                  : totalMatchedAttachments > 0
                    ? `批量导出附件 (${totalMatchedAttachments})`
                    : "批量导出附件"}
              </motion.button>
              <motion.button
                whileTap={{ scale: 0.96 }}
                disabled={deletingMatched}
                onClick={() => setPendingDeleteIds(uniqueMatchedMessageIds)}
                className="inline-flex items-center gap-1 rounded-xl border border-red-400/35 bg-red-500/10 px-2.5 py-1.5 font-semibold text-red-600 dark:text-red-400 hover:bg-red-500/18 disabled:opacity-40 transition cursor-pointer"
              >
                <Trash2 className="h-3.5 w-3.5" />
                删除命中邮件 ({uniqueMatchedMessageIds.length})
              </motion.button>
            </>
          )}
          <motion.button
            whileTap={{ scale: 0.96 }}
            disabled={hits.length === 0}
            onClick={handleCopyAll}
            className="rounded-xl border border-slate-200 dark:border-white/10 px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/6 disabled:opacity-40 transition cursor-pointer"
          >
            复制结果
          </motion.button>
          <motion.button
            whileTap={{ scale: 0.96 }}
            disabled={hits.length === 0}
            onClick={() => handleExport("csv")}
            className="rounded-xl border border-slate-200 dark:border-white/10 px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/6 disabled:opacity-40 transition cursor-pointer"
          >
            导出 CSV
          </motion.button>
          <motion.button
            whileTap={{ scale: 0.96 }}
            disabled={hits.length === 0}
            onClick={() => handleExport("txt")}
            className="rounded-xl border border-slate-200 dark:border-white/10 px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/6 disabled:opacity-40 transition cursor-pointer"
          >
            导出 TXT
          </motion.button>
          <button
            onClick={onClose}
            className="rounded-xl bg-slate-200/80 dark:bg-white/10 px-3.5 py-1.5 font-medium hover:bg-slate-300/70 dark:hover:bg-white/15 transition cursor-pointer"
          >
            关闭
          </button>
        </div>
      </div>

      <AnimatePresence>
        {pendingDeleteIds && (
          <DeleteMessagesModal
            key="filter-delete-mails-modal"
            count={pendingDeleteIds.length}
            scopeLabel={`筛选命中的 ${pendingDeleteIds.length} 封邮件`}
            busy={deletingMatched}
            onConfirm={handleExecuteMatchedDelete}
            onClose={() => !deletingMatched && setPendingDeleteIds(null)}
          />
        )}
      </AnimatePresence>
    </ModalShell>
  );
};

// ======================== 5. 独立全屏级邮件阅读器窗口 ========================

export const MailViewerModal: React.FC<{
  account: EmailAccount;
  initialMessageId?: number;
  settings: EnterpriseSettings;
  fontSize?: number;
  themeId?: ThemeId;
  isDarkTheme?: boolean;
  emailDarkAdapt?: boolean;
  onToggleEmailDarkAdapt?: () => void;
  onReplyMessage?: (detail: MailMessageDetail) => void;
  onForwardMessage?: (detail: MailMessageDetail) => void;
  onFetchAccount: (accountId: number) => void | Promise<unknown>;
  onComposeAccount: (accountId: number) => void;
  onOpenFilter: (accountId: number) => void;
  onSaveAttachment: (att: MailAttachment) => void;
  onPreviewAttachment?: (att: MailAttachment) => void;
  onTranslateDetail: (
    detail: MailMessageDetail,
  ) => Promise<TranslatedMailResult | null>;
  onExternalLink: (url: string) => void;
  onMessagesChanged?: () => void;
  onToast?: (msg: string) => void;
  onClose: () => void;
}> = ({
  account,
  initialMessageId,
  settings,
  fontSize = 10,
  themeId,
  isDarkTheme = false,
  emailDarkAdapt = false,
  onToggleEmailDarkAdapt,
  onReplyMessage,
  onForwardMessage,
  onFetchAccount,
  onComposeAccount,
  onOpenFilter,
  onSaveAttachment,
  onPreviewAttachment,
  onTranslateDetail,
  onExternalLink,
  onMessagesChanged,
  onToast,
  onClose,
}) => {
  useLocale();
  const isWarmup = useIsModalWarmup();
  const [list, setList] = useState<MailMessageSummary[]>([]);
  const [folderTab, setFolderTab] = useState<
    "all" | "inbox" | "junk" | "sent"
  >("all");
  const [search, setSearch] = useState("");
  const [activeMsgId, setActiveMsgId] = useState<number | null>(
    initialMessageId ?? null,
  );
  const setSelectedId = setActiveMsgId;
  const activeMsgIdRef = useRef<number | null>(initialMessageId ?? null);
  activeMsgIdRef.current = activeMsgId;
  const [detail, setDetail] = useState<MailMessageDetail | null>(null);
  const [loadingImages, setLoadingImages] = useState(false);
  const reqSeqRef = useRef(0);
  const loadSeqRef = useRef(0);
  const didApplyInitialMsgRef = useRef(false);
  const prevAccountIdRef = useRef(account.accountId);
  if (prevAccountIdRef.current !== account.accountId) {
    prevAccountIdRef.current = account.accountId;
    didApplyInitialMsgRef.current = false;
  }
  const [translatedCache, setTranslatedCache] = useState<{
    cacheKey: string;
    result: TranslatedMailResult;
  } | null>(null);
  const [showingTranslation, setShowingTranslation] = useState(false);
  const [translating, setTranslating] = useState(false);
  const viewerTrSeqRef = useRef(0);
  const [viewerBatchMode, setViewerBatchMode] = useState(false);
  const [viewerCheckedIds, setViewerCheckedIds] = useState<Set<number>>(
    () => new Set(),
  );
  const viewerLastIdxRef = useRef<number | null>(null);
  const [viewerDeleteTarget, setViewerDeleteTarget] = useState<{
    ids: number[];
    label?: string;
  } | null>(null);
  const [viewerDeleting, setViewerDeleting] = useState(false);

  const openMessageInstant = async (targetId: number, forceImages = false) => {
    const seq = ++reqSeqRef.current;
    setActiveMsgId(targetId);
    if (!forceImages) {
      viewerTrSeqRef.current += 1;
      setTranslating(false);
      setShowingTranslation(false);
      setTranslatedCache(null);
    }
    setList((prev) =>
      prev.map((x) => (x.messageId === targetId ? { ...x, isRead: true } : x)),
    );

    let currentDetail = detail;
    if (!forceImages || detail?.summary.messageId !== targetId) {
      const localD = await api.getMessageDetail(targetId, false);
      if (seq !== reqSeqRef.current) return;
      setDetail(localD);
      currentDetail = localD;
      onMessagesChanged?.();
    }

    if (
      (forceImages || settings.autoLoadImages) &&
      currentDetail &&
      currentDetail.remoteImageUrls.length > 0
    ) {
      setLoadingImages(true);
      api
        .hydrateMessageRemoteImages(targetId, forceImages)
        .then((hydrated) => {
          if (seq === reqSeqRef.current && hydrated) {
            setDetail(hydrated);
          }
        })
        .catch(() => {})
        .finally(() => {
          if (seq === reqSeqRef.current) setLoadingImages(false);
        });
    } else {
      setLoadingImages(false);
    }
  };

  const clearActiveDetailPane = () => {
    reqSeqRef.current += 1;
    viewerTrSeqRef.current += 1;
    setTranslating(false);
    setShowingTranslation(false);
    setTranslatedCache(null);
    setLoadingImages(false);
    setSelectedId(null);
    setDetail(null);
  };

  const loadList = async () => {
    const seq = ++loadSeqRef.current;
    const msgs = await api.listMessages(account.accountId, search, 500);
    if (seq !== loadSeqRef.current) return;
    setList(msgs);

    const visibleMsgs =
      folderTab === "all"
        ? msgs
        : msgs.filter((m) => classifyFolderKind(m.folder) === folderTab);

    if (!didApplyInitialMsgRef.current) {
      didApplyInitialMsgRef.current = true;
      const initTarget =
        initialMessageId != null &&
        visibleMsgs.some((m) => m.messageId === initialMessageId)
          ? initialMessageId
          : visibleMsgs[0]?.messageId;
      if (initTarget != null) {
        await openMessageInstant(initTarget, false);
      } else {
        clearActiveDetailPane();
      }
      return;
    }

    const curId = activeMsgIdRef.current;
    if (curId != null && visibleMsgs.some((m) => m.messageId === curId)) {
      return;
    }
    const nextId = visibleMsgs[0]?.messageId;
    if (nextId != null) {
      await openMessageInstant(nextId, false);
    } else {
      clearActiveDetailPane();
    }
  };

  const loadListRef = useRef(loadList);
  loadListRef.current = loadList;

  useEffect(() => {
    viewerLastIdxRef.current = null;
    void loadList();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [account.accountId, search]);

  useEffect(() => {
    if (isWarmup) return;
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    const refreshSilently = () => {
      if (!disposed) {
        void loadListRef.current();
      }
    };
    listen("local-api-mutated", refreshSilently)
      .then((fn) => {
        if (disposed) fn();
        else unlisteners.push(fn);
      })
      .catch(() => {});
    listen("fetch-finished", refreshSilently)
      .then((fn) => {
        if (disposed) fn();
        else unlisteners.push(fn);
      })
      .catch(() => {});
    return () => {
      disposed = true;
      unlisteners.forEach((fn) => fn());
    };
  }, [isWarmup]);

  const filteredByTab = useMemo(() => {
    if (folderTab === "all") return list;
    return list.filter((m) => classifyFolderKind(m.folder) === folderTab);
  }, [list, folderTab]);

  useEffect(() => {
    viewerLastIdxRef.current = null;
    const visibleSet = new Set(filteredByTab.map((m) => m.messageId));
    setViewerCheckedIds((prev) => {
      if (prev.size === 0) return prev;
      let changed = false;
      const next = new Set<number>();
      for (const id of prev) {
        if (visibleSet.has(id)) next.add(id);
        else changed = true;
      }
      return changed ? next : prev;
    });
    if (!didApplyInitialMsgRef.current) return;
    if (filteredByTab.length === 0) {
      clearActiveDetailPane();
      return;
    }
    const curId = activeMsgIdRef.current;
    if (curId != null && filteredByTab.some((m) => m.messageId === curId)) {
      return;
    }
    void openMessageInstant(filteredByTab[0].messageId, false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [folderTab, filteredByTab]);

  const viewerCheckedVisible = useMemo(
    () =>
      viewerCheckedIds.size === 0
        ? []
        : filteredByTab
            .map((m) => m.messageId)
            .filter((id) => viewerCheckedIds.has(id)),
    [filteredByTab, viewerCheckedIds],
  );
  const allViewerChecked =
    filteredByTab.length > 0 &&
    viewerCheckedVisible.length === filteredByTab.length;
  const someViewerChecked =
    viewerCheckedVisible.length > 0 &&
    viewerCheckedVisible.length < filteredByTab.length;

  const toggleAllViewerChecks = () => {
    const next = new Set(viewerCheckedIds);
    if (allViewerChecked) {
      for (const m of filteredByTab) next.delete(m.messageId);
    } else {
      for (const m of filteredByTab) next.add(m.messageId);
    }
    setViewerCheckedIds(next);
  };

  const toggleOneViewerCheck = (
    mid: number,
    idx?: number,
    shiftKey: boolean = false,
  ) => {
    const next = new Set(viewerCheckedIds);
    const shouldCheck = !next.has(mid);
    if (
      shiftKey &&
      idx !== undefined &&
      viewerLastIdxRef.current !== null &&
      viewerLastIdxRef.current !== idx
    ) {
      const s = Math.min(viewerLastIdxRef.current, idx);
      const e = Math.max(viewerLastIdxRef.current, idx);
      for (let i = s; i <= e; i++) {
        const rowId = filteredByTab[i]?.messageId;
        if (rowId != null) {
          if (shouldCheck) next.add(rowId);
          else next.delete(rowId);
        }
      }
    } else {
      if (shouldCheck) next.add(mid);
      else next.delete(mid);
    }
    if (idx !== undefined) viewerLastIdxRef.current = idx;
    setViewerCheckedIds(next);
  };

  const dialog = useDialog();
  const handleExecuteViewerDelete = async (
    deleteRemote: boolean,
    skipTombstone: boolean = false,
  ) => {
    if (!viewerDeleteTarget || viewerDeleteTarget.ids.length === 0) return;
    setViewerDeleting(true);
    try {
      const targetIds = viewerDeleteTarget.ids;
      const out = await api.deleteMessagesWithOptions(
        targetIds,
        deleteRemote,
        skipTombstone,
      );
      const delSet = new Set(targetIds);
      const remaining = list.filter((m) => !delSet.has(m.messageId));
      setList(remaining);
      setViewerCheckedIds((prev) => {
        const next = new Set(prev);
        for (const id of targetIds) next.delete(id);
        return next;
      });
      if (detail && delSet.has(detail.summary.messageId)) {
        const remainingInTab =
          folderTab === "all"
            ? remaining
            : remaining.filter((m) => classifyFolderKind(m.folder) === folderTab);
        if (remainingInTab[0]) {
          await openMessageInstant(remainingInTab[0].messageId, false);
        } else {
          clearActiveDetailPane();
        }
      }
      setViewerDeleteTarget(null);
      onMessagesChanged?.();
      if (deleteRemote && out.remoteRequested > 0) {
        onToast?.(
          out.remoteErrors.length === 0
            ? `已删除 ${out.localDeleted} 封邮件（远端同步删除 ${out.remoteDeleted} 封）`
            : `本地已删除 ${out.localDeleted} 封（远端 ${out.remoteDeleted}/${out.remoteRequested}：${out.remoteErrors[0]}）`,
        );
      } else {
        onToast?.(`已删除 ${out.localDeleted} 封邮件`);
      }
    } catch (e) {
      onToast?.(`删除邮件失败：${String(e)}`);
    } finally {
      setViewerDeleting(false);
    }
  };

  return (
    <ModalShell
      onClose={onClose}
      maxWidthClass="max-w-6xl"
      heightClass="h-[88vh]"
    >
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200/70 dark:border-white/[0.08] px-5 py-3 shrink-0">
        <div className="flex items-center gap-3 min-w-0">
          <AvatarBadge seed={account.email} sizeClass="h-8 w-8 text-xs" />
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <span className="text-sm font-bold text-slate-900 dark:text-white whitespace-nowrap">
                沉浸式邮件阅读器
              </span>
              <ProviderBadge
                provider={account.provider}
                oauthProvider={account.oauthProvider}
              />
            </div>
            <div data-no-i18n="true" className="text-xs text-slate-500 truncate">
              {account.email}
            </div>
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-2 text-xs">
          <motion.button
            whileTap={{ scale: 0.96 }}
            onClick={async () => {
              if (!account.accountId) return;
              try {
                await Promise.resolve(onFetchAccount(account.accountId));
              } finally {
                await loadListRef.current();
              }
            }}
            className="md-accent-gradient inline-flex items-center gap-1 rounded-xl px-3 py-1.5 font-semibold text-white shadow-sm cursor-pointer"
          >
            <Play className="h-3.5 w-3.5 fill-current" /> 立即取件
          </motion.button>
          {!isReadOnlyVirtualAccount(account) && (
            <motion.button
              whileTap={{ scale: 0.96 }}
              onClick={() =>
                account.accountId && onComposeAccount(account.accountId)
              }
              className="rounded-xl border border-slate-200 dark:border-white/10 px-3 py-1.5 hover:bg-slate-50 dark:hover:bg-white/6 transition cursor-pointer"
            >
              写邮件
            </motion.button>
          )}
          <motion.button
            whileTap={{ scale: 0.96 }}
            onClick={() => account.accountId && onOpenFilter(account.accountId)}
            className="rounded-xl border border-slate-200 dark:border-white/10 px-3 py-1.5 hover:bg-slate-50 dark:hover:bg-white/6 transition cursor-pointer"
          >
            筛选导出
          </motion.button>
          {filteredByTab.length > 0 && (
            <motion.button
              whileTap={{ scale: 0.96 }}
              onClick={() => {
                if (viewerBatchMode || viewerCheckedIds.size > 0) {
                  setViewerBatchMode(false);
                  setViewerCheckedIds(new Set());
                } else {
                  setViewerBatchMode(true);
                }
              }}
              className={`rounded-xl border px-3 py-1.5 font-semibold transition cursor-pointer ${
                viewerBatchMode || viewerCheckedIds.size > 0
                  ? "md-active-pill md-text-accent"
                  : "border-slate-200 dark:border-white/10 hover:bg-slate-50 dark:hover:bg-white/6"
              }`}
            >
              {viewerBatchMode || viewerCheckedIds.size > 0
                ? "退出批量"
                : "批量删信"}
            </motion.button>
          )}
          <motion.button
            whileTap={{ scale: 0.92, rotate: 90 }}
            onClick={loadList}
            className="rounded-xl border border-slate-200 dark:border-white/10 p-1.5 hover:bg-slate-50 dark:hover:bg-white/6 transition cursor-pointer"
            title="刷新列表"
          >
            <RefreshCw className="h-3.5 w-3.5" />
          </motion.button>
          <button
            onClick={onClose}
            className="rounded-xl bg-slate-100 dark:bg-white/10 px-3 py-1.5 font-medium hover:bg-slate-200 dark:hover:bg-white/15 transition cursor-pointer"
          >
            关闭
          </button>
        </div>
      </div>

      <div className="flex-1 flex min-h-0">
        <div className="w-[min(21rem,38%)] min-w-[15rem] shrink-0 border-r border-slate-200/70 dark:border-white/[0.08] flex flex-col">
          <div className="p-2.5 space-y-2 border-b border-slate-100 dark:border-white/[0.06]">
            <div className="relative">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 h-3.5 w-3.5 text-slate-400" />
              <input
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                placeholder="搜索当前邮箱主题、发件人或正文…"
                className="md-input w-full rounded-xl border border-slate-200 dark:border-white/10 bg-slate-50 dark:bg-white/[0.04] pl-8 pr-7 py-1.5 text-xs"
              />
              {search && (
                <button
                  type="button"
                  onClick={() => setSearch("")}
                  title="清空搜索"
                  className="absolute right-2 top-1/2 -translate-y-1/2 rounded-md p-0.5 text-slate-400 hover:bg-slate-200/70 dark:hover:bg-white/10 hover:text-slate-700 dark:hover:text-slate-200 cursor-pointer"
                >
                  <X className="h-3 w-3" />
                </button>
              )}
            </div>
            <LayoutGroup
              id={
                isWarmup
                  ? "mail-viewer-folder-tabs-warmup"
                  : "mail-viewer-folder-tabs"
              }
            >
              <div className="md-fs-sm relative grid grid-cols-4 gap-0.5 rounded-xl bg-slate-100 dark:bg-white/[0.05] p-1">
                {(
                  [
                    { id: "all", label: "全部" },
                    { id: "inbox", label: "收件箱" },
                    { id: "junk", label: "垃圾箱" },
                    { id: "sent", label: "已发送" },
                  ] as const
                ).map((tab) => {
                  const active = folderTab === tab.id;
                  return (
                    <button
                      key={tab.id}
                      onClick={() => setFolderTab(tab.id)}
                      className={`relative rounded-lg py-1 font-semibold transition cursor-pointer ${
                        active
                          ? "md-text-accent"
                          : "text-slate-500 hover:text-slate-800 dark:hover:text-slate-200"
                      }`}
                    >
                      {active && (
                        <motion.div
                          layoutId={isWarmup ? undefined : "viewerFolderTab"}
                          transition={SPRING_FAST}
                          className="md-pane-1 absolute inset-0 rounded-lg shadow-2xs"
                        />
                      )}
                      <span className="relative z-10">{tab.label}</span>
                    </button>
                  );
                })}
              </div>
            </LayoutGroup>
            {(viewerBatchMode || viewerCheckedVisible.length > 0) &&
              filteredByTab.length > 0 && (
                <div className="flex items-center justify-between gap-2 rounded-xl border border-slate-200/75 dark:border-white/10 bg-slate-50/80 dark:bg-white/[0.03] px-2.5 py-1.5 text-xs">
                  <div
                    onClick={toggleAllViewerChecks}
                    className="inline-flex items-center gap-1.5 cursor-pointer select-none"
                  >
                    <UiRowSelector
                      checked={allViewerChecked}
                      indeterminate={someViewerChecked}
                      onChange={toggleAllViewerChecks}
                    />
                    <span className="md-fs-xs font-bold tabular-nums">
                      {viewerCheckedVisible.length > 0
                        ? `已选 ${viewerCheckedVisible.length}/${filteredByTab.length}`
                        : `全选 (${filteredByTab.length})`}
                    </span>
                  </div>
                  {viewerCheckedVisible.length > 0 ? (
                    <button
                      type="button"
                      onClick={() =>
                        setViewerDeleteTarget({
                          ids: viewerCheckedVisible,
                          label: `已勾选的 ${viewerCheckedVisible.length} 封邮件`,
                        })
                      }
                      className="md-fs-2xs inline-flex items-center gap-1 rounded-lg border border-red-400/35 bg-red-500/12 px-2 py-0.5 font-bold text-red-600 dark:text-red-400 hover:bg-red-500/20 cursor-pointer"
                    >
                      <Trash2 className="h-3 w-3" />
                      删除 ({viewerCheckedVisible.length})
                    </button>
                  ) : (
                    <button
                      type="button"
                      onClick={() =>
                        setViewerDeleteTarget({
                          ids: filteredByTab.map((x) => x.messageId),
                          label: `当前列表全部 ${filteredByTab.length} 封邮件`,
                        })
                      }
                      className="md-fs-2xs inline-flex items-center gap-1 rounded-lg border border-red-400/35 bg-red-500/10 px-2 py-0.5 font-bold text-red-600 dark:text-red-400 hover:bg-red-500/18 cursor-pointer"
                    >
                      <Trash2 className="h-3 w-3" />
                      清空列表 ({filteredByTab.length})
                    </button>
                  )}
                </div>
              )}
          </div>

          <div className="flex-1 overflow-y-auto divide-y divide-slate-100 dark:divide-white/[0.05]">
            {filteredByTab.map((m, idx) => {
              const selected =
                (activeMsgId ?? detail?.summary.messageId) === m.messageId;
              const isChecked = viewerCheckedIds.has(m.messageId);
              return (
                <div
                  key={m.messageId}
                  onClick={(e) => {
                    if (e.shiftKey || e.ctrlKey || e.metaKey) {
                      e.preventDefault();
                      setViewerBatchMode(true);
                      toggleOneViewerCheck(m.messageId, idx, e.shiftKey);
                      return;
                    }
                    if (viewerBatchMode) {
                      toggleOneViewerCheck(m.messageId, idx, false);
                      return;
                    }
                    openMessageInstant(m.messageId, false);
                  }}
                  className={`group flex items-start gap-2.5 p-3 transition cursor-pointer ${
                    isChecked || selected
                      ? "md-selected-row border-l-2"
                      : "hover:bg-slate-50 dark:hover:bg-white/[0.03]"
                  }`}
                >
                  {(viewerBatchMode || viewerCheckedIds.size > 0) && (
                    <div
                      className="pt-1 shrink-0"
                      onClick={(e) => e.stopPropagation()}
                    >
                      <UiRowSelector
                        checked={isChecked}
                        onChange={(ev) =>
                          toggleOneViewerCheck(
                            m.messageId,
                            idx,
                            Boolean(ev?.shiftKey),
                          )
                        }
                      />
                    </div>
                  )}
                  <AvatarBadge
                    seed={m.sender || m.senderDisplay}
                    label={m.senderName || m.senderDisplay}
                    sizeClass="h-7 w-7 md-fs-xs mt-0.5"
                  />
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center justify-between gap-1.5">
                      <div className="flex items-center gap-1.5 min-w-0">
                        {!m.isRead && (
                          <span className="md-dot-accent h-2 w-2 shrink-0 rounded-full" />
                        )}
                        <div
                          data-no-i18n={m.subject ? "true" : undefined}
                          className={`truncate text-xs ${
                            !m.isRead
                              ? "font-extrabold text-slate-950 dark:text-white"
                              : "font-semibold text-slate-800 dark:text-slate-200"
                          }`}
                        >
                          {m.subject || "（无主题）"}
                        </div>
                      </div>
                      {m.isStarred && (
                        <Star className="h-3 w-3 shrink-0 fill-amber-400 text-amber-400" />
                      )}
                    </div>
                    <div
                      data-no-i18n="true"
                      className="md-fs-xs mt-0.5 truncate text-slate-500"
                    >
                      {m.senderDisplay}
                    </div>
                    <div className="mt-1 flex items-center justify-between gap-1">
                      <span
                        title={formatFullLocalTime(m.receivedAt || m.createdAt)}
                        className="md-fs-2xs tabular-nums text-slate-400"
                      >
                        {formatSmartLocalTime(m.receivedAt || m.createdAt)}
                      </span>
                      <div className="flex items-center gap-1">
                        {m.matchedValues.length > 0 && (
                          <CopyChip
                            compact
                            value={m.matchedValues[0]}
                            onCopied={(v) => onToast?.(`已复制提取码 ${v}`)}
                          />
                        )}
                        {(m.actionLinks?.length ?? 0) > 0 && (
                          <ActionLinkChip
                            compact
                            url={m.actionLinks![0]}
                            onCopied={() => onToast?.("已复制验证链接")}
                            onOpenExternal={onExternalLink}
                          />
                        )}
                      </div>
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        </div>

        <div className="flex-1 flex flex-col min-w-0">
          {detail ? (
            (() => {
              const translateTargetLang =
                settings.translationLanguage || "zh-CN";
              const viewerCacheKey = `${detail.summary.messageId}:${translateTargetLang}`;
              const rawActiveTr =
                showingTranslation &&
                translatedCache &&
                translatedCache.cacheKey === viewerCacheKey
                  ? translatedCache.result
                  : null;
              const activeTr: TranslatedMailResult | null = rawActiveTr
                ? rawActiveTr.usesHtml
                  ? {
                      ...rawActiveTr,
                      html: syncHydratedImagesIntoTranslatedHtml(
                        rawActiveTr.html,
                        detail.sanitizedWebHtml,
                      ),
                    }
                  : rawActiveTr
                : null;
              const displayedSubject = activeTr
                ? activeTr.subject
                : detail.summary.subject;
              return (
            <>
              <div className="border-b border-slate-100 dark:border-white/[0.07] px-5 py-3.5 space-y-2">
                <div className="flex flex-wrap items-start justify-between gap-2.5">
                  <h4 className="min-w-[12rem] flex-1 text-base font-bold text-slate-900 dark:text-white select-text leading-snug break-words flex items-center gap-2">
                    <span
                      data-no-i18n={displayedSubject ? "true" : undefined}
                    >
                      {displayedSubject || "（无主题）"}
                    </span>
                    {activeTr && (
                      <span className="md-active-pill md-text-accent md-fs-2xs shrink-0 rounded-md border px-1.5 py-0.5 font-bold">
                        译文
                      </span>
                    )}
                  </h4>
                  <div className="flex flex-wrap items-center gap-1.5 text-xs">
                    <motion.button
                      whileTap={{ scale: 0.92 }}
                      onClick={async () => {
                        const nextStar = !detail.summary.isStarred;
                        await api.setMessageStarred(
                          detail.summary.messageId,
                          nextStar,
                        );
                        setDetail((prev) =>
                          prev
                            ? {
                                ...prev,
                                summary: { ...prev.summary, isStarred: nextStar },
                              }
                            : prev,
                        );
                        setList((prev) =>
                          prev.map((x) =>
                            x.messageId === detail.summary.messageId
                              ? { ...x, isStarred: nextStar }
                              : x,
                          ),
                        );
                        onMessagesChanged?.();
                      }}
                      className={`inline-flex items-center gap-1 rounded-xl border px-2.5 py-1 transition cursor-pointer ${
                        detail.summary.isStarred
                          ? "border-amber-400/50 bg-amber-500/15 text-amber-600 dark:text-amber-300"
                          : "border-slate-200 dark:border-white/10 hover:bg-slate-50 dark:hover:bg-white/6"
                      }`}
                    >
                      <Star
                        className={`h-3.5 w-3.5 ${
                          detail.summary.isStarred
                            ? "fill-amber-400 text-amber-400"
                            : ""
                        }`}
                      />
                      {detail.summary.isStarred ? "已星标" : "星标"}
                    </motion.button>
                    {detail.summary.matchedValues.map((code) => (
                      <CopyChip
                        key={code}
                        value={code}
                        onCopied={(v) => onToast?.(`已复制提取码 ${v}`)}
                      />
                    ))}
                    {detail.summary.actionLinks?.slice(0, 2).map((link, idx) => (
                      <ActionLinkChip
                        key={link}
                        url={link}
                        label={idx === 0 ? "验证链接" : "备用链接"}
                        onCopied={() => onToast?.("已复制验证 / 激活链接")}
                        onOpenExternal={onExternalLink}
                      />
                    ))}
                    {onReplyMessage && (
                      <motion.button
                        whileTap={{ scale: 0.96 }}
                        onClick={() => onReplyMessage(detail)}
                        className="inline-flex items-center gap-1 rounded-xl border border-slate-200 dark:border-white/10 px-2.5 py-1 hover:bg-slate-50 dark:hover:bg-white/6 transition cursor-pointer"
                      >
                        <CornerUpLeft className="h-3.5 w-3.5 text-blue-500" /> 回复
                      </motion.button>
                    )}
                    {onForwardMessage && (
                      <motion.button
                        whileTap={{ scale: 0.96 }}
                        onClick={() => onForwardMessage(detail)}
                        className="inline-flex items-center gap-1 rounded-xl border border-slate-200 dark:border-white/10 px-2.5 py-1 hover:bg-slate-50 dark:hover:bg-white/6 transition cursor-pointer"
                      >
                        <CornerUpRight className="h-3.5 w-3.5 text-emerald-500" /> 转发
                      </motion.button>
                    )}
                    {isDarkTheme && onToggleEmailDarkAdapt && (
                      <motion.button
                        whileTap={{ scale: 0.96 }}
                        onClick={onToggleEmailDarkAdapt}
                        className="inline-flex items-center gap-1 rounded-xl border border-slate-200 dark:border-white/10 px-2.5 py-1 hover:bg-slate-50 dark:hover:bg-white/6 transition cursor-pointer"
                      >
                        {emailDarkAdapt ? (
                          <Moon className="h-3.5 w-3.5 text-indigo-400" />
                        ) : (
                          <Sun className="h-3.5 w-3.5 text-amber-400" />
                        )}
                        {emailDarkAdapt ? "护眼暗色" : "原色纸张"}
                      </motion.button>
                    )}
                    {detail.remoteImageUrls.length > 0 && (
                      <motion.button
                        whileTap={{ scale: 0.96 }}
                        disabled={loadingImages}
                        onClick={() =>
                          openMessageInstant(detail.summary.messageId, true)
                        }
                        className="inline-flex items-center gap-1 rounded-xl border border-slate-200 dark:border-white/10 px-2.5 py-1 hover:bg-slate-50 dark:hover:bg-white/6 disabled:opacity-55 transition cursor-pointer"
                      >
                        {loadingImages ? (
                          <RefreshCw className="h-3.5 w-3.5 animate-spin text-sky-500" />
                        ) : (
                          <ImageIcon className="h-3.5 w-3.5 text-sky-500" />
                        )}
                        {loadingImages ? "加载远程图中…" : "加载远程图"}
                      </motion.button>
                    )}
                    <motion.button
                      whileTap={{ scale: 0.96 }}
                      disabled={translating}
                      onClick={async () => {
                        if (showingTranslation && activeTr) {
                          setShowingTranslation(false);
                          return;
                        }
                        if (
                          translatedCache &&
                          translatedCache.cacheKey === viewerCacheKey
                        ) {
                          setShowingTranslation(true);
                          return;
                        }
                        const trSeq = ++viewerTrSeqRef.current;
                        const reqCacheKey = viewerCacheKey;
                        setTranslating(true);
                        try {
                          const res = await onTranslateDetail(detail);
                          if (trSeq !== viewerTrSeqRef.current) return;
                          if (res !== null) {
                            setTranslatedCache({
                              cacheKey: reqCacheKey,
                              result: res,
                            });
                            setShowingTranslation(true);
                          }
                        } finally {
                          if (trSeq === viewerTrSeqRef.current) {
                            setTranslating(false);
                          }
                        }
                      }}
                      className={`inline-flex items-center gap-1 rounded-xl border px-2.5 py-1 transition cursor-pointer ${
                        activeTr
                          ? "md-active-pill md-text-accent border"
                          : "border-slate-200 dark:border-white/10 hover:bg-slate-50 dark:hover:bg-white/6"
                      }`}
                    >
                      <Languages className="h-3.5 w-3.5" />
                      {translating
                        ? "翻译中…"
                        : activeTr
                          ? "切换原文"
                          : translatedCache?.cacheKey === viewerCacheKey
                            ? "查看译文"
                            : "翻译"}
                    </motion.button>
                    <motion.button
                      whileTap={{ scale: 0.96 }}
                      onClick={async () => {
                        const res = await dialog.prompt({
                          title: `设置邮件备注 · ${
                            detail.summary.subject || "（无主题）"
                          }`,
                          defaultValue: detail.summary.note ?? "",
                          placeholder: "输入邮件备注（留空保存可清除）",
                          confirmLabel: "保存备注",
                        });
                        if (res === null) return;
                        const savedNote = await api.updateMessageNote(
                          detail.summary.messageId,
                          res.value.trim(),
                        );
                        setDetail((prev) =>
                          prev
                            ? {
                                ...prev,
                                summary: { ...prev.summary, note: savedNote },
                              }
                            : prev,
                        );
                        setList((prev) =>
                          prev.map((x) =>
                            x.messageId === detail.summary.messageId
                              ? { ...x, note: savedNote }
                              : x,
                          ),
                        );
                        onMessagesChanged?.();
                      }}
                      className={`inline-flex items-center gap-1 rounded-xl border px-2.5 py-1 transition cursor-pointer ${
                        detail.summary.note
                          ? "border-amber-400/50 bg-amber-500/15 text-amber-700 dark:text-amber-300"
                          : "border-slate-200 dark:border-white/10 hover:bg-slate-50 dark:hover:bg-white/6"
                      }`}
                    >
                      <Bookmark
                        className={`h-3.5 w-3.5 ${
                          detail.summary.note ? "fill-current" : ""
                        }`}
                      />
                      <span
                        data-no-i18n={detail.summary.note ? "true" : undefined}
                      >
                        {detail.summary.note || "备注"}
                      </span>
                    </motion.button>
                    <motion.button
                      whileTap={{ scale: 0.96 }}
                      onClick={() => printEmailDetailToPdf(detail, activeTr)}
                      className="inline-flex items-center gap-1 rounded-xl border border-slate-200 dark:border-white/10 px-2.5 py-1 hover:bg-slate-50 dark:hover:bg-white/6 transition cursor-pointer"
                    >
                      <Printer className="h-3.5 w-3.5 text-emerald-500" />
                      打印 / PDF
                    </motion.button>
                    <motion.button
                      whileTap={{ scale: 0.96 }}
                      onClick={() =>
                        setViewerDeleteTarget({
                          ids: [detail.summary.messageId],
                          label: detail.summary.subject || "（无主题）",
                        })
                      }
                      className="inline-flex items-center gap-1 rounded-xl border border-red-300/70 dark:border-red-500/30 bg-red-500/8 px-2.5 py-1 text-red-600 dark:text-red-400 hover:bg-red-500/16 transition cursor-pointer"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                      删除
                    </motion.button>
                  </div>
                </div>
                <div className="flex items-center gap-2 text-xs text-slate-500 select-text">
                  <AvatarBadge
                    seed={detail.summary.sender}
                    label={detail.summary.senderName || detail.summary.sender}
                    sizeClass="h-5 w-5 text-[10px]"
                  />
                  <span>
                    <span>发件人：</span>
                    <span data-no-i18n="true">
                      {`${detail.summary.senderName || detail.summary.sender} · ${detail.summary.sender}`}
                    </span>
                  </span>
                </div>
                {detail.attachments.length > 0 && (
                  <div className="flex flex-wrap gap-1.5 pt-0.5">
                    {detail.attachments.map((att) => (
                      <div
                        key={att.attachmentId ?? att.filename}
                        className="md-fs-xs md-hover-accent-border inline-flex items-center rounded-lg border border-slate-200/80 dark:border-white/10 bg-slate-100/80 dark:bg-white/[0.05] overflow-hidden"
                      >
                        <button
                          type="button"
                          onClick={() =>
                            onPreviewAttachment
                              ? onPreviewAttachment(att)
                              : onSaveAttachment(att)
                          }
                          title="点击内联预览图片或文本附件（无法预览的二进制附件将提示另存为）"
                          className="inline-flex items-center gap-1 px-2.5 py-1 hover:bg-slate-200/60 dark:hover:bg-white/10 transition cursor-pointer"
                        >
                          <Paperclip className="md-text-accent h-3 w-3 shrink-0" />
                          <span
                            data-no-i18n="true"
                            className="truncate max-w-[14rem]"
                          >
                            {att.filename}
                          </span>
                        </button>
                        <button
                          type="button"
                          onClick={() => onSaveAttachment(att)}
                          title="直接另存为到硬盘"
                          className="border-l border-slate-200/75 dark:border-white/10 px-1.5 py-1 text-slate-400 hover:text-[var(--md-accent)] hover:bg-slate-200/60 dark:hover:bg-white/10 transition cursor-pointer"
                        >
                          <Download className="h-3 w-3" />
                        </button>
                      </div>
                    ))}
                  </div>
                )}
              </div>

              <div className="flex-1 min-h-0">
                <IsolatedEmailFrame
                  messageKey={`${detail.summary.messageId}:${
                    activeTr ? "tr" : "orig"
                  }`}
                  html={activeTr ? activeTr.html : detail.sanitizedWebHtml}
                  plainText={activeTr ? activeTr.plainText : detail.textBody}
                  usesHtml={activeTr ? activeTr.usesHtml : detail.usesHtml}
                  matchedCodes={detail.summary.matchedValues}
                  highlightKeyword={search}
                  fontSize={fontSize}
                  themeId={themeId}
                  darkAdapt={isDarkTheme && emailDarkAdapt}
                  onExternalLink={onExternalLink}
                  onNotify={onToast}
                />
              </div>
            </>
              );
            })()
          ) : (
            <div className="flex h-full items-center justify-center text-xs text-slate-400">
              选择一封邮件阅读正文
            </div>
          )}
        </div>
      </div>

      <AnimatePresence>
        {viewerDeleteTarget && (
          <DeleteMessagesModal
            key="viewer-delete-mails-modal"
            count={viewerDeleteTarget.ids.length}
            scopeLabel={viewerDeleteTarget.label}
            busy={viewerDeleting}
            onConfirm={handleExecuteViewerDelete}
            onClose={() => !viewerDeleting && setViewerDeleteTarget(null)}
          />
        )}
      </AnimatePresence>
    </ModalShell>
  );
};

// ======================== 6. Outlook 只读安全审计与设备码重授权弹窗 ========================

export const SecurityAuditModal: React.FC<{
  account: EmailAccount;
  onClose: () => void;
  onToast: (msg: string) => void;
}> = ({ account, onClose, onToast }) => {
  useLocale();
  const [outcome, setOutcome] = useState<SecurityAuditOutcome | null>(null);
  const [loading, setLoading] = useState(true);
  const [challenge, setChallenge] = useState<DeviceCodeChallenge | null>(null);

  const runAudit = async () => {
    setLoading(true);
    try {
      const res = await api.runOutlookSecurityAudit(account.accountId!);
      setOutcome(res);
    } catch (e) {
      setOutcome({ kind: "error", findings: [], message: String(e) });
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    runAudit();
  }, [account.accountId]);

  useEffect(() => {
    if (!challenge) return;
    let cancelled = false;
    const timer = setInterval(async () => {
      try {
        const done = await api.pollOutlookReauth(
          account.accountId!,
          challenge.deviceCode,
        );
        if (done && !cancelled) {
          clearInterval(timer);
          setChallenge(null);
          onToast("Microsoft 授权已更新，正在重新检查收件规则…");
          runAudit();
        }
      } catch (e) {
        if (!cancelled) {
          clearInterval(timer);
          setChallenge(null);
          onToast(String(e));
        }
      }
    }, Math.max(3, challenge.interval) * 1000);
    return () => {
      cancelled = true;
      clearInterval(timer);
    };
  }, [challenge]);

  const handleStartReauth = async () => {
    try {
      const ch = await api.startOutlookReauth(account.accountId!);
      setChallenge(ch);
      onToast(`设备验证码 ${ch.userCode} 已复制，请在打开的浏览器中完成授权`);
    } catch (e) {
      onToast(String(e));
    }
  };

  return (
    <ModalShell onClose={onClose} maxWidthClass="max-w-lg">
      <div className="p-5 space-y-4 text-xs">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            <ShieldCheck className="h-4.5 w-4.5 text-sky-500 shrink-0" />
            <h3 className="text-sm font-bold text-slate-900 dark:text-white truncate">
              <span>Outlook 收件规则只读安全检查</span>
              <span data-no-i18n="true">{` · ${account.email}`}</span>
            </h3>
          </div>
          <button
            onClick={onClose}
            className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer shrink-0"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {loading ? (
          <div className="py-10 text-center text-slate-400">
            正在只读检查 Microsoft Graph 收件箱转发 / 重定向 / 删除规则…
          </div>
        ) : challenge ? (
          <div className="rounded-xl border border-blue-500/20 bg-blue-500/10 p-4 space-y-2.5">
            <div className="font-bold text-blue-700 dark:text-sky-300">
              等待浏览器完成 Microsoft 设备码授权…
            </div>
            <div className="flex items-center gap-2">
              <span>设备验证码：</span>
              <CopyChip
                value={challenge.userCode}
                onCopied={(v) => onToast(`已复制设备码 ${v}`)}
              />
            </div>
            <p className="text-slate-500 dark:text-slate-400 leading-relaxed">
              请在浏览器打开{" "}
              <code data-no-i18n="true">{challenge.verificationUri}</code>{" "}
              并输入上述验证码。
            </p>
            <button
              onClick={() => setChallenge(null)}
              className="rounded-xl border border-slate-300 dark:border-white/15 px-3 py-1 cursor-pointer"
            >
              取消等待
            </button>
          </div>
        ) : outcome ? (
          <div className="space-y-3">
            <div
              className={`rounded-xl border p-3 font-medium ${
                outcome.kind === "ok" && outcome.findings.length === 0
                  ? "border-emerald-500/20 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                  : "border-amber-500/20 bg-amber-500/10 text-amber-700 dark:text-amber-300"
              }`}
            >
              {outcome.message}
            </div>

            {outcome.findings.length > 0 && (
              <div className="space-y-2 max-h-60 overflow-y-auto">
                {outcome.findings.map((f) => (
                  <div
                    key={`${f.ruleId}-${f.findingType}`}
                    className="rounded-xl border border-red-500/25 bg-red-500/8 p-3"
                  >
                    <div
                      data-no-i18n="true"
                      className="font-bold text-red-700 dark:text-red-300"
                    >
                      {`[${f.findingType.toUpperCase()}] ${f.ruleName}`}
                    </div>
                    <div
                      data-no-i18n="true"
                      className="mt-0.5 text-slate-600 dark:text-slate-300"
                    >
                      {f.detail}
                    </div>
                  </div>
                ))}
              </div>
            )}

            {(outcome.kind === "permission_required" ||
              outcome.kind === "auth_failed") && (
              <motion.button
                whileTap={{ scale: 0.96 }}
                onClick={handleStartReauth}
                className="md-accent-gradient rounded-xl px-3.5 py-1.5 font-semibold text-white shadow-sm cursor-pointer"
              >
                通过 Microsoft 设备码重新授权
              </motion.button>
            )}
          </div>
        ) : null}

        <div className="flex justify-end pt-1">
          <button
            onClick={onClose}
            className="rounded-xl bg-slate-100 dark:bg-white/10 px-4 py-1.5 font-medium hover:bg-slate-200 dark:hover:bg-white/15 transition cursor-pointer"
          >
            关闭
          </button>
        </div>
      </div>
    </ModalShell>
  );
};

// ======================== 7. 在线更新弹窗与关闭窗口确认弹窗 ========================

function renderInlineMarkdownSegments(text: string): React.ReactNode[] {
  const tokens = text.split(/(\*\*[^*]+\*\*|`[^`]+`)/g);
  return tokens.map((tok, idx) => {
    if (tok.startsWith("**") && tok.endsWith("**") && tok.length > 4) {
      return (
        <strong
          key={idx}
          className="font-bold text-slate-900 dark:text-white"
        >
          {tok.slice(2, -2)}
        </strong>
      );
    }
    if (tok.startsWith("`") && tok.endsWith("`") && tok.length > 2) {
      return (
        <code
          key={idx}
          className="mx-0.5 rounded bg-slate-200/75 dark:bg-white/10 px-1.5 py-0.5 font-mono text-[0.92em] text-slate-800 dark:text-slate-100"
        >
          {tok.slice(1, -1)}
        </code>
      );
    }
    return <React.Fragment key={idx}>{tok}</React.Fragment>;
  });
}

const ReleaseNotesStructuredList: React.FC<{ markdown: string }> = ({
  markdown,
}) => {
  const lines = markdown
    .replace(/\r\n/g, "\n")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l && !l.startsWith("|"));

  if (lines.length === 0) {
    return (
      <div className="text-slate-500 dark:text-slate-400">
        常规体验优化与稳定性提升。
      </div>
    );
  }

  return (
    <div className="space-y-2.5">
      {lines.map((line, i) => {
        if (/^#{2,4}\s+/.test(line)) {
          const title = line.replace(/^#{2,4}\s+/, "").trim();
          return (
            <div
              key={i}
              className="md-fs-sm pt-1 first:pt-0 font-extrabold text-slate-800 dark:text-slate-100 flex items-center gap-1.5"
            >
              <span>{title}</span>
            </div>
          );
        }
        if (/^[-*•]\s+/.test(line)) {
          const item = line.replace(/^[-*•]\s+/, "").trim();
          return (
            <div
              key={i}
              className="flex items-start gap-2 pl-0.5 text-slate-600 dark:text-slate-300 leading-relaxed"
            >
              <span className="md-dot-accent mt-[0.48rem] h-1.5 w-1.5 shrink-0 rounded-full" />
              <div className="min-w-0 flex-1">
                {renderInlineMarkdownSegments(item)}
              </div>
            </div>
          );
        }
        const quoteClean = line.replace(/^>\s*/, "");
        return (
          <p
            key={i}
            className="text-slate-600 dark:text-slate-300 leading-relaxed"
          >
            {renderInlineMarkdownSegments(quoteClean)}
          </p>
        );
      })}
    </div>
  );
};

export const UpdateModal: React.FC<{
  info: UpdateCheckOutcome;
  themeId?: ThemeId;
  progress: { downloaded: number; total: number; percent: number } | null;
  state: "available" | "downloading" | "ready" | "error";
  errorMsg: string;
  onStartDownload: () => void;
  onInstallRestart: () => void;
  onSkipVersion: () => void;
  onClose: () => void;
}> = ({
  info,
  themeId = "snow",
  progress,
  state,
  errorMsg,
  onStartDownload,
  onInstallRestart,
  onSkipVersion,
  onClose,
}) => {
  useLocale();
  const cleanedNotes = useMemo(
    () => cleanReleaseNotesForModal(info.releaseNotes, info.latestVersion),
    [info.latestVersion, info.releaseNotes],
  );
  const sizeMb =
    info.assetSize > 0 ? `${(info.assetSize / (1024 * 1024)).toFixed(2)} MB` : "";

  return (
    <ModalShell onClose={onClose} maxWidthPx={560} zIndexClass="z-[78]">
      {/* 顶栏 */}
      <div className="flex items-start justify-between gap-3 border-b border-slate-200/70 dark:border-white/[0.08] px-5 py-3.5 text-xs shrink-0">
        <div className="flex items-center gap-3 min-w-0">
          <BrandLogoMark themeId={themeId} className="h-10 w-10 shrink-0" />
          <div className="min-w-0 space-y-1">
            <div className="flex flex-wrap items-center gap-2">
              <h3 className="text-sm font-extrabold text-slate-900 dark:text-white">
                {`发现新版本 v${info.latestVersion}`}
              </h3>
              <span className="md-fs-2xs inline-flex items-center gap-1 rounded-full border border-emerald-500/30 bg-emerald-500/12 px-2 py-0.5 font-bold text-emerald-700 dark:text-emerald-300">
                <ShieldCheck className="h-3 w-3 shrink-0" />
                <span>Ed25519 签名已验证</span>
              </span>
            </div>
            <div className="md-fs-xs flex flex-wrap items-center gap-2 text-slate-500 dark:text-slate-400">
              <span className="tabular-nums font-semibold">
                {`当前 v${info.currentVersion} → 最新 v${info.latestVersion}`}
              </span>
              {sizeMb && (
                <>
                  <span>·</span>
                  <span className="tabular-nums">{`增量包 ${sizeMb}`}</span>
                </>
              )}
            </div>
          </div>
        </div>
        <button
          onClick={onClose}
          className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer shrink-0"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      {/* 中间弹性滚动区 */}
      <div className="flex-1 min-h-0 overflow-y-auto px-5 py-3.5 space-y-3.5 text-xs">
        <div className="rounded-2xl border border-slate-200/85 dark:border-white/10 bg-slate-50/85 dark:bg-white/[0.035] overflow-hidden">
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200/70 dark:border-white/[0.07] px-3.5 py-2 bg-white/60 dark:bg-white/[0.02]">
            <span className="font-bold text-slate-800 dark:text-slate-100">
              {`📝 本次更新内容（v${info.latestVersion}）`}
            </span>
            <span className="md-fs-2xs text-emerald-600 dark:text-emerald-400 font-semibold">
              免手动卸载 · 100% 保留本地数据
            </span>
          </div>
          <div className="p-3.5">
            <ReleaseNotesStructuredList markdown={cleanedNotes} />
          </div>
        </div>

        {state === "downloading" && (
          <div className="space-y-1.5">
            <div className="h-2 w-full rounded-full bg-slate-100 dark:bg-white/10 overflow-hidden">
              <div
                className="md-shimmer-bar h-full rounded-full transition-all duration-300"
                style={{ width: `${progress?.percent ?? 15}%` }}
              />
            </div>
            <div className="md-fs-xs flex justify-between gap-2 text-slate-500">
              <span>正在下载并校验 Ed25519 / SHA-256，完成后可一键无感重启…</span>
              <span className="tabular-nums shrink-0">
                {progress ? `${progress.percent}%` : "准备中…"}
              </span>
            </div>
          </div>
        )}

        {state === "ready" && (
          <div className="flex items-center gap-2 rounded-xl border border-emerald-500/25 bg-emerald-500/10 px-3.5 py-2.5 text-emerald-700 dark:text-emerald-300 font-semibold">
            <CheckCircle2 className="h-4 w-4 shrink-0" />
            <span>
              更新包已在后台下载并完成 SHA-256 校验！点击下方按钮立即无感替换重启，或在退出软件时自动生效。
            </span>
          </div>
        )}

        {state === "error" && (
          <div className="flex items-center gap-2 rounded-xl border border-red-500/25 bg-red-500/10 p-3 text-red-600 dark:text-red-400">
            <AlertTriangle className="h-4 w-4 shrink-0" />
            <span data-no-i18n="true">{errorMsg}</span>
          </div>
        )}
      </div>

      {/* 底栏操作按钮 */}
      <div className="flex flex-wrap items-center justify-end gap-2 border-t border-slate-200/70 dark:border-white/[0.08] bg-slate-50/60 dark:bg-white/[0.02] px-5 py-3 text-xs shrink-0">
        {state === "available" && (
          <>
            <button
              onClick={onSkipVersion}
              className="rounded-xl px-3 py-1.5 text-slate-500 hover:bg-slate-100 dark:hover:bg-white/6 cursor-pointer"
            >
              跳过此版本
            </button>
            <button
              onClick={onClose}
              className="rounded-xl px-3 py-1.5 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/6 cursor-pointer"
            >
              稍后
            </button>
            <motion.button
              whileTap={{ scale: 0.96 }}
              onClick={onStartDownload}
              className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-4 py-1.5 font-semibold text-white shadow-sm cursor-pointer"
            >
              <Download className="h-3.5 w-3.5" />
              <span>一键自动升级并重启</span>
            </motion.button>
          </>
        )}
        {state === "downloading" && (
          <button
            onClick={onClose}
            className="rounded-xl bg-slate-100 dark:bg-white/10 px-3.5 py-1.5 cursor-pointer"
          >
            后台运行
          </button>
        )}
        {state === "ready" && (
          <>
            <button
              onClick={onClose}
              className="rounded-xl px-3 py-1.5 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/6 cursor-pointer"
            >
              退出时自动生效
            </button>
            <motion.button
              whileTap={{ scale: 0.96 }}
              onClick={onInstallRestart}
              className="rounded-xl bg-emerald-600 px-4 py-1.5 font-semibold text-white hover:bg-emerald-700 shadow-sm cursor-pointer"
            >
              立即无感替换并重启
            </motion.button>
          </>
        )}
        {state === "error" && (
          <>
            <button
              onClick={onClose}
              className="rounded-xl px-3 py-1.5 text-slate-600 dark:text-slate-300 cursor-pointer"
            >
              关闭
            </button>
            <motion.button
              whileTap={{ scale: 0.96 }}
              onClick={onStartDownload}
              className="rounded-xl bg-blue-600 px-4 py-1.5 font-semibold text-white cursor-pointer"
            >
              重新下载
            </motion.button>
          </>
        )}
      </div>
    </ModalShell>
  );
};

export const ChangelogModal: React.FC<{
  currentVersion: string;
  themeId?: ThemeId;
  onCheckUpdate: () => void;
  onClose: () => void;
}> = ({ currentVersion, themeId = "snow", onCheckUpdate, onClose }) => {
  useLocale();
  return (
    <ModalShell onClose={onClose} maxWidthPx={580} zIndexClass="z-[60]">
      {/* 顶栏 */}
      <div className="flex items-start justify-between gap-3 border-b border-slate-200/70 dark:border-white/[0.08] px-5 py-3.5 text-xs shrink-0">
        <div className="flex items-center gap-3 min-w-0">
          <BrandLogoMark themeId={themeId} className="h-10 w-10 shrink-0" />
          <div className="space-y-0.5 min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <h3 className="text-sm font-extrabold text-slate-900 dark:text-white">
                MailDesk 版本更新说明
              </h3>
              <span className="md-active-pill md-text-accent md-fs-2xs rounded-md border px-2 py-0.5 font-bold tabular-nums">
                {`当前运行 v${currentVersion}`}
              </span>
            </div>
            <p className="md-fs-xs text-slate-500 dark:text-slate-400">
              记录每一次版本更新的新增功能、流畅度打磨与安全升级详情
            </p>
          </div>
        </div>
        <button
          onClick={onClose}
          className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 cursor-pointer shrink-0"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      {/* 中间弹性滚动区 */}
      <div className="flex-1 min-h-0 overflow-y-auto px-5 py-3.5 space-y-3 text-xs">
        {BUNDLED_CHANGELOG.map((entry, idx) => {
          const isCurrent = entry.version === currentVersion;
          return (
            <div
              key={entry.version}
              className={`rounded-2xl border overflow-hidden ${
                isCurrent || idx === 0
                  ? "border-slate-300/90 dark:border-white/15 bg-slate-50/90 dark:bg-white/[0.04]"
                  : "border-slate-200/75 dark:border-white/8 bg-white/60 dark:bg-white/[0.02]"
              }`}
            >
              <div className="flex items-center justify-between border-b border-slate-200/70 dark:border-white/[0.07] px-3.5 py-2 bg-white/70 dark:bg-white/[0.025]">
                <div className="flex items-center gap-2">
                  <span
                    data-no-i18n="true"
                    className="text-xs font-extrabold text-slate-900 dark:text-white tabular-nums"
                  >
                    {`v${entry.version}`}
                  </span>
                  {isCurrent && (
                    <span className="md-fs-2xs rounded-full bg-emerald-500/15 px-2 py-0.5 font-bold text-emerald-700 dark:text-emerald-300">
                      当前版本
                    </span>
                  )}
                </div>
                {entry.date && (
                  <span
                    data-no-i18n="true"
                    className="md-fs-2xs text-slate-400 tabular-nums"
                  >
                    {entry.date}
                  </span>
                )}
              </div>
              <div className="p-3.5">
                <ReleaseNotesStructuredList markdown={entry.notes} />
              </div>
            </div>
          );
        })}
      </div>

      {/* 底栏操作按钮 */}
      <div className="flex flex-wrap items-center justify-between gap-2 border-t border-slate-200/70 dark:border-white/[0.08] bg-slate-50/60 dark:bg-white/[0.02] px-5 py-3 text-xs shrink-0">
        <span className="md-fs-2xs text-slate-400">
          支持 Ed25519 离线签名验证与免卸载后台原位热升级
        </span>
        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => {
              onClose();
              onCheckUpdate();
            }}
            className="md-active-pill md-text-accent inline-flex items-center gap-1.5 rounded-xl border px-3.5 py-1.5 font-bold hover:opacity-85 transition cursor-pointer"
          >
            <RefreshCw className="h-3.5 w-3.5" />
            <span>检查新版本</span>
          </button>
          <button
            type="button"
            onClick={onClose}
            className="md-accent-gradient rounded-xl px-4 py-1.5 font-semibold text-white shadow-sm cursor-pointer"
          >
            我知道了
          </button>
        </div>
      </div>
    </ModalShell>
  );
};

export const CloseWindowModal: React.FC<{
  onConfirm: (action: "tray" | "exit", remember: boolean) => void;
  onCancel: () => void;
}> = ({ onConfirm, onCancel }) => {
  useLocale();
  const [remember, setRemember] = useState(false);
  return (
    <ModalShell
      onClose={onCancel}
      maxWidthClass="max-w-md"
      zIndexClass="z-[235]"
    >
      <div className="p-5 space-y-4 text-xs">
        <div className="flex items-center justify-between">
          <h3 className="text-sm font-bold text-slate-900 dark:text-white">
            关闭 MailDesk 窗口
          </h3>
          <button
            onClick={onCancel}
            className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 transition cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="grid grid-cols-2 gap-3">
          <motion.button
            whileHover={{ y: -2 }}
            whileTap={{ scale: 0.97 }}
            onClick={() => onConfirm("tray", remember)}
            className="md-hover-accent-border group rounded-xl border border-slate-200/90 dark:border-white/10 bg-slate-50/50 dark:bg-white/[0.03] p-4 text-left hover:bg-slate-100/70 dark:hover:bg-white/[0.06] transition cursor-pointer"
          >
            <div className="md-active-pill md-text-accent mb-2 flex h-8 w-8 items-center justify-center rounded-lg border">
              <Minimize2 className="h-4 w-4" />
            </div>
            <div className="text-sm font-bold text-slate-900 dark:text-white">
              最小化到托盘
            </div>
            <div className="md-fs-xs mt-1 text-slate-500 leading-relaxed">
              应用在后台继续静默运行并执行定时收件
            </div>
          </motion.button>

          <motion.button
            whileHover={{ y: -2 }}
            whileTap={{ scale: 0.97 }}
            onClick={() => onConfirm("exit", remember)}
            className="group rounded-xl border border-slate-200/90 dark:border-white/10 bg-slate-50/50 dark:bg-white/[0.03] p-4 text-left hover:border-red-500/60 hover:bg-red-50/60 dark:hover:bg-red-500/10 transition cursor-pointer"
          >
            <div className="mb-2 flex h-8 w-8 items-center justify-center rounded-lg bg-red-500/12 text-red-600 dark:text-red-400">
              <LogOut className="h-4 w-4" />
            </div>
            <div className="text-sm font-bold text-slate-900 dark:text-white">
              退出应用
            </div>
            <div className="md-fs-xs mt-1 text-slate-500 leading-relaxed">
              停止所有后台任务并完全关闭应用程序
            </div>
          </motion.button>
        </div>

        <div
          onClick={() => setRemember((v) => !v)}
          className="flex items-center justify-between gap-3 rounded-xl border border-slate-200/75 dark:border-white/[0.08] bg-slate-50/50 dark:bg-white/[0.025] px-3 py-2 text-slate-600 dark:text-slate-300 cursor-pointer select-none"
        >
          <span>记住我的选择，不再询问（可在系统设置中随时修改）</span>
          <UiSwitch size="sm" checked={remember} onChange={setRemember} />
        </div>
      </div>
    </ModalShell>
  );
};

// ======================== 本地 .eml 邮件独立隔离阅读器 ========================

function formatEmlAttachmentSize(bytes: number): string {
  const safeBytes = Number.isFinite(bytes) && bytes > 0 ? bytes : 0;
  if (safeBytes < 1024) return `${safeBytes} B`;
  if (safeBytes < 1024 * 1024) {
    return `${Math.max(1, Math.round(safeBytes / 1024))} KB`;
  }
  return `${(safeBytes / (1024 * 1024)).toFixed(1)} MB`;
}

export const StandaloneEmlViewerModal: React.FC<{
  detail: MailMessageDetail;
  fontSize?: number;
  themeId?: ThemeId;
  isDarkTheme: boolean;
  emailDarkMode: "auto" | "light";
  onTranslateDetail: (
    detail: MailMessageDetail,
  ) => Promise<TranslatedMailResult | null>;
  onExternalLink: (url: string) => void;
  onToast: (msg: string) => void;
  onClose: () => void;
}> = ({
  detail,
  fontSize = 10,
  themeId,
  isDarkTheme,
  emailDarkMode,
  onTranslateDetail,
  onExternalLink,
  onToast,
  onClose,
}) => {
  useLocale();
  const [translated, setTranslated] = useState<TranslatedMailResult | null>(
    null,
  );
  const [showingTranslation, setShowingTranslation] = useState(false);
  const [translating, setTranslating] = useState(false);
  const [localDarkAdapt, setLocalDarkAdapt] = useState<boolean>(
    () => emailDarkMode !== "light",
  );
  const translateSeqRef = useRef(0);

  useEffect(() => {
    translateSeqRef.current += 1;
    setTranslated(null);
    setShowingTranslation(false);
    setTranslating(false);
  }, [detail]);

  useEffect(() => {
    setLocalDarkAdapt(emailDarkMode !== "light");
  }, [detail, emailDarkMode]);

  const adaptDark = isDarkTheme && localDarkAdapt;
  const activeTr = showingTranslation ? translated : null;
  const emlDisplayedSubject =
    activeTr && activeTr.subject ? activeTr.subject : detail.summary.subject;
  const emlDisplayedSender =
    detail.summary.senderDisplay || detail.summary.sender || "";

  const handleSaveEmlAttachment = async (att: MailAttachment) => {
    if (!att.attachmentId || att.attachmentId <= 0) return;
    const target = await saveDialog({
      defaultPath: att.filename || "attachment.bin",
    });
    if (!target) return;
    try {
      await api.saveAttachmentToDisk(att.attachmentId, target);
      onToast(`附件已保存：${target}`);
    } catch (e) {
      onToast(`保存附件失败：${String(e)}`);
    }
  };

  return (
    <ModalShell
      onClose={onClose}
      maxWidthClass="max-w-4xl"
      heightClass="h-[84vh]"
    >
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200/70 dark:border-white/[0.08] px-5 py-3 shrink-0">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <span className="md-active-pill md-text-accent md-fs-xs rounded-md border px-2 py-0.5 font-bold shrink-0">
              本地 EML
            </span>
            {activeTr && (
              <span className="md-fs-2xs rounded-md bg-purple-500/15 px-1.5 py-0.5 font-bold text-purple-600 dark:text-purple-300 shrink-0">
                译文
              </span>
            )}
            <h3
              data-no-i18n={emlDisplayedSubject ? "true" : undefined}
              className="text-sm font-bold text-slate-900 dark:text-white truncate"
            >
              {emlDisplayedSubject || "（无主题）"}
            </h3>
          </div>
          <div className="md-fs-xs mt-0.5 text-slate-500 dark:text-slate-400 truncate">
            <span>发件人：</span>
            {emlDisplayedSender ? (
              <span data-no-i18n="true">{emlDisplayedSender}</span>
            ) : (
              <span>未知</span>
            )}
            <span>{" · "}</span>
            <span>文件：</span>
            <span data-no-i18n="true">{detail.summary.accountEmail}</span>
          </div>
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          {detail.summary.matchedValues.slice(0, 2).map((code) => (
            <CopyChip
              key={code}
              value={code}
              onCopied={(c) => onToast(`已复制验证码：${c}`)}
            />
          ))}
          {detail.summary.actionLinks?.slice(0, 2).map((link, idx) => (
            <ActionLinkChip
              key={link}
              url={link}
              label={idx === 0 ? "验证链接" : "备用链接"}
              onCopied={() => onToast("已复制验证 / 激活链接")}
              onOpenExternal={onExternalLink}
            />
          ))}

          {isDarkTheme && (
            <button
              onClick={() => setLocalDarkAdapt((v) => !v)}
              className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-white/10 px-2.5 py-1 text-xs text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/6 cursor-pointer"
            >
              {adaptDark ? (
                <>
                  <Sun className="h-3.5 w-3.5 text-amber-400" /> 原色纸张
                </>
              ) : (
                <>
                  <Moon className="h-3.5 w-3.5 text-sky-400" /> 护眼暗底
                </>
              )}
            </button>
          )}

          <button
            disabled={translating}
            onClick={async () => {
              if (showingTranslation && translated) {
                setShowingTranslation(false);
                return;
              }
              if (translated) {
                setShowingTranslation(true);
                return;
              }
              const seq = ++translateSeqRef.current;
              setTranslating(true);
              try {
                const res = await onTranslateDetail(detail);
                if (seq !== translateSeqRef.current) return;
                if (res) {
                  setTranslated(res);
                  setShowingTranslation(true);
                }
              } finally {
                if (seq === translateSeqRef.current) {
                  setTranslating(false);
                }
              }
            }}
            className={`inline-flex items-center gap-1 rounded-lg border px-2.5 py-1 text-xs font-medium transition cursor-pointer ${
              showingTranslation
                ? "border-purple-500/40 bg-purple-500/12 text-purple-700 dark:text-purple-300"
                : "border-slate-200 dark:border-white/10 text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/6"
            }`}
          >
            <Languages className="h-3.5 w-3.5" />
            {translating
              ? "翻译中…"
              : showingTranslation
                ? "切换原文"
                : translated
                  ? "查看译文"
                  : "原位翻译"}
          </button>

          <button
            onClick={() => printEmailDetailToPdf(detail, activeTr)}
            className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-white/10 px-2.5 py-1 text-xs text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/6 cursor-pointer"
          >
            <Printer className="h-3.5 w-3.5 text-emerald-500" />
            打印 / PDF
          </button>

          <button
            onClick={onClose}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/10 hover:text-slate-700 dark:hover:text-white cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      {detail.attachments && detail.attachments.length > 0 && (
        <div className="flex flex-wrap items-center gap-1.5 border-b border-slate-200/70 dark:border-white/[0.08] bg-slate-50/75 dark:bg-white/[0.02] px-5 py-2 shrink-0 text-xs">
          <span className="md-fs-xs inline-flex items-center gap-1 font-semibold text-slate-600 dark:text-slate-300 mr-1">
            <Paperclip className="md-text-accent h-3.5 w-3.5 shrink-0" />
            <span>{`附件 (${detail.attachments.length})`}</span>
          </span>
          {detail.attachments.map((att, idx) => {
            const canDownload =
              att.attachmentId != null && att.attachmentId > 0;
            const sizeBadge = formatEmlAttachmentSize(att.size);
            const displayName = att.filename || "未命名附件";
            return canDownload ? (
              <button
                key={`${att.attachmentId}-${idx}`}
                type="button"
                onClick={() => handleSaveEmlAttachment(att)}
                title="点击另存为附件"
                className="md-fs-xs md-hover-accent-border inline-flex items-center gap-1.5 rounded-lg border border-slate-200/85 dark:border-white/10 bg-white dark:bg-white/[0.05] px-2.5 py-1 text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/10 transition cursor-pointer"
              >
                <Paperclip className="md-text-accent h-3 w-3 shrink-0" />
                <span
                  data-no-i18n={att.filename ? "true" : undefined}
                  className="truncate max-w-[14rem] font-medium"
                >
                  {displayName}
                </span>
                <span
                  data-no-i18n="true"
                  className="md-fs-2xs rounded bg-slate-100 dark:bg-white/10 px-1.5 py-0.5 text-slate-500 dark:text-slate-400 tabular-nums shrink-0"
                >
                  {sizeBadge}
                </span>
                <Download className="h-3 w-3 text-slate-400 shrink-0" />
              </button>
            ) : (
              <span
                key={`local-att-${idx}-${displayName}`}
                className="md-fs-xs inline-flex items-center gap-1.5 rounded-lg border border-slate-200/80 dark:border-white/10 bg-white/85 dark:bg-white/[0.04] px-2.5 py-1 text-slate-700 dark:text-slate-200"
              >
                <Paperclip className="md-text-accent h-3 w-3 shrink-0" />
                <span
                  data-no-i18n={att.filename ? "true" : undefined}
                  className="truncate max-w-[14rem] font-medium"
                >
                  {displayName}
                </span>
                <span
                  data-no-i18n="true"
                  className="md-fs-2xs rounded bg-slate-100 dark:bg-white/10 px-1.5 py-0.5 text-slate-500 dark:text-slate-400 tabular-nums shrink-0"
                >
                  {sizeBadge}
                </span>
              </span>
            );
          })}
        </div>
      )}

      <div className="flex-1 min-h-0 overflow-hidden bg-slate-50/50 dark:bg-slate-950/35">
        <IsolatedEmailFrame
          messageKey={`eml:${detail.summary.accountEmail}:${detail.summary.subject}:${activeTr ? "tr" : "orig"}`}
          html={activeTr ? activeTr.html : detail.sanitizedWebHtml}
          plainText={activeTr ? activeTr.plainText : detail.textBody}
          usesHtml={activeTr ? activeTr.usesHtml : detail.usesHtml}
          matchedCodes={detail.summary.matchedValues}
          fontSize={fontSize}
          themeId={themeId}
          darkAdapt={adaptDark}
          onExternalLink={onExternalLink}
          onNotify={onToast}
        />
      </div>
    </ModalShell>
  );
};
