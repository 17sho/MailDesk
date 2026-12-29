import React, { useContext, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { motion } from "framer-motion";
import {
  Activity,
  ArrowRight,
  BookOpen,
  Cloud,
  Command,
  FileText,
  FileUp,
  Filter,
  Globe,
  Inbox,
  LayoutDashboard,
  Mail,
  MailPlus,
  Monitor,
  Palette,
  Play,
  Puzzle,
  RefreshCw,
  Search,
  Settings,
  ShieldCheck,
  Terminal,
} from "lucide-react";
import { api } from "../api";
import { tr, useLocaleSnapshot } from "../i18n/core";
import { modCombo, PLATFORM_BACKUP_RESTORE_SUBTITLE } from "../platform";
import { THEMES } from "../themes";
import type {
  EmailAccount,
  FulltextSearchHit,
  MailMessageSummary,
  ThemeId,
  ThemeMode,
} from "../types";
import {
  CopyChip,
  isTopModal,
  ModalWarmupContext,
  TRANSITION_MODAL,
  useIsModalWarmup,
  useRegisterTopModal,
} from "./UiPrimitives";

interface CommandItem {
  id: string;
  category: string;
  title: string;
  subtitle?: string;
  noI18nTitle?: boolean;
  noI18nSubtitle?: boolean;
  keywords: string;
  icon: React.ReactNode;
  badgeCode?: string;
  swatch?: string;
  onExecute: (origin: { x: number; y: number }) => void;
}

interface CommandPaletteModalProps {
  accounts: EmailAccount[];
  messages: MailMessageSummary[];
  currentThemeId: ThemeId;
  themeMode?: ThemeMode;
  proxyEnabled: boolean;
  hasLockPin?: boolean;
  onClose: () => void;
  onNavigateTab: (tab: "dashboard" | "workspace" | "plugins") => void;
  onSelectAccount: (accountId: number) => void;
  onOpenMessage: (msg: MailMessageSummary) => void;
  onStartFetchAll: () => void;
  onAddAccount: () => void;
  onImportPaste: () => void;
  onOpenFilter: () => void;
  onToggleProxy: () => void;
  onToggleLogs: () => void;
  onOpenSettings: () => void;
  onOpenUserGuide?: () => void;
  onExportEncryptedBackup: () => void;
  onImportEncryptedBackup: () => void;
  onOpenLocalEml?: () => void;
  onRefreshAllOutlookTokens?: () => void;
  onOpenOutlookAssistant?: () => void;
  onOpenICloudHme?: () => void;
  onOpenCfTempMail?: () => void;
  onOpenAliveCheck?: () => void;
  onOpenFulltextHit?: (hit: FulltextSearchHit, searchQuery: string) => void;
  onSelectTheme: (themeId: ThemeId, origin: { x: number; y: number }) => void;
  onSelectThemeMode?: (
    mode: ThemeMode,
    origin: { x: number; y: number },
  ) => void;
  onToast: (msg: string) => void;
}

export const CommandPaletteModal: React.FC<CommandPaletteModalProps> = ({
  accounts,
  messages,
  currentThemeId,
  themeMode,
  proxyEnabled,
  hasLockPin = false,
  onClose,
  onNavigateTab,
  onSelectAccount,
  onOpenMessage,
  onStartFetchAll,
  onAddAccount,
  onImportPaste,
  onOpenFilter,
  onToggleProxy,
  onToggleLogs,
  onOpenSettings,
  onOpenUserGuide,
  onExportEncryptedBackup,
  onImportEncryptedBackup,
  onOpenLocalEml,
  onRefreshAllOutlookTokens,
  onOpenOutlookAssistant,
  onOpenICloudHme,
  onOpenCfTempMail,
  onOpenAliveCheck,
  onOpenFulltextHit,
  onSelectTheme,
  onSelectThemeMode,
  onToast,
}) => {
  const warmupCtx = useContext(ModalWarmupContext);
  const isWarmup = useIsModalWarmup();
  const modalTokenRef = useRef<symbol | null>(null);
  if (!modalTokenRef.current) {
    modalTokenRef.current = Symbol("CommandPaletteModal");
  }
  useRegisterTopModal(modalTokenRef.current, !isWarmup);
  const localeSnap = useLocaleSnapshot();
  const [query, setQuery] = useState("");
  const [activeIndex, setActiveIndex] = useState(0);
  const [ftsHits, setFtsHits] = useState<FulltextSearchHit[]>([]);
  const listRef = useRef<HTMLDivElement | null>(null);
  const lastMousePosRef = useRef<{ x: number; y: number }>({ x: -1, y: -1 });

  // SQLite FTS5 毫秒级全库正文检索（跨所有历史归档邮件搜订单号、平台关键词或验证码）
  useEffect(() => {
    const q = query.trim();
    const hasCjk = /[^\x00-\x7F]/.test(q);
    if (!q || (!hasCjk && q.length < 2)) {
      setFtsHits([]);
      return;
    }
    let cancelled = false;
    const timer = window.setTimeout(async () => {
      try {
        const res = await api.searchMessagesFulltext(q, null, 18);
        if (!cancelled) setFtsHits(res);
      } catch {
        if (!cancelled) setFtsHits([]);
      }
    }, 55);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [query]);

  const allItems = useMemo<CommandItem[]>(() => {
    const items: CommandItem[] = [
      {
        id: "cmd-fetch-all",
        category: "快捷命令",
        title: "立即开始批量并发取件",
        subtitle: `${modCombo("R")} · 收取全部邮箱新邮件`,
        keywords: "fetch sync 取件 收件 刷新",
        icon: <Play className="h-4 w-4 md-text-accent" />,
        onExecute: () => {
          onClose();
          onStartFetchAll();
        },
      },
      {
        id: "cmd-alive-check",
        category: "快捷命令",
        title: "批量极速测活筛号工作台",
        subtitle: "秒级并发握手检测存活、筛出密码失效/风控号并一键归档或导出健康号",
        keywords: "alive check health triage 测活 筛号 存活 失效 检测 体检",
        icon: <Activity className="h-4 w-4 text-emerald-500" />,
        onExecute: () => {
          onClose();
          onOpenAliveCheck?.();
        },
      },
      {
        id: "cmd-refresh-outlook-tokens",
        category: "快捷命令",
        title: "一键刷新获取全部 Outlook 最新 OAuth Token",
        subtitle: "自动向微软滚动换取最新 Refresh Token 并加密持久化保活",
        keywords: "outlook token refresh oauth 刷新 令牌 保活 最新",
        icon: <RefreshCw className="h-4 w-4 text-emerald-500" />,
        onExecute: () => {
          onClose();
          onRefreshAllOutlookTokens?.();
        },
      },
      {
        id: "cmd-add-account",
        category: "快捷命令",
        title: "添加邮箱账号 / 浏览器 OAuth 登录",
        subtitle: `${modCombo("N")} · 支持密码、授权码与一键 OAuth2`,
        keywords: "add account 添加 新增 邮箱 oauth",
        icon: <MailPlus className="h-4 w-4 text-sky-500" />,
        onExecute: () => {
          onClose();
          onAddAccount();
        },
      },
      {
        id: "cmd-import-paste",
        category: "快捷命令",
        title: "智能粘贴批量导入账号",
        subtitle: `${modCombo("I", true)} · 自动识别分隔符与 Token`,
        keywords: "import paste 导入 粘贴 批量",
        icon: <FileUp className="h-4 w-4 text-indigo-500" />,
        onExecute: () => {
          onClose();
          onImportPaste();
        },
      },
      {
        id: "cmd-open-local-eml",
        category: "快捷命令",
        title: "打开本地 .eml 邮件原件阅读与翻译",
        subtitle: "支持沙箱隔离渲染、验证码自动提取与无损原样式翻译（也可直接把 .eml 拖进窗口）",
        keywords: "eml open local 打开 本地 邮件 文件 阅读",
        icon: <Mail className="h-4 w-4 text-sky-500" />,
        onExecute: () => {
          onClose();
          onOpenLocalEml?.();
        },
      },
      {
        id: "cmd-outlook-assistant",
        category: "快捷命令",
        title: "Outlook 专属养护与云端规则中心",
        subtitle: "隔离代理登录转 Token、垃圾箱自动捞信、云端规则/自动转发、别名管理、批量改密、2FA 与辅助解锁",
        keywords: "outlook hotmail token junk rule alias password 2fa unlock 养护 垃圾箱 捞信 转发 别名 改密 解锁",
        icon: <ShieldCheck className="h-4 w-4 text-sky-500" />,
        onExecute: () => {
          onClose();
          onOpenOutlookAssistant?.();
        },
      },
      {
        id: "cmd-filter",
        category: "快捷命令",
        title: "内容筛选与激活链接提取",
        subtitle: "按关键词、通配符或正则表达式批量导出",
        keywords: "filter extract 筛选 提取 导出 验证码",
        icon: <Filter className="h-4 w-4 text-emerald-500" />,
        onExecute: () => {
          onClose();
          onOpenFilter();
        },
      },
      {
        id: "cmd-toggle-proxy",
        category: "快捷命令",
        title: proxyEnabled ? "关闭全局代理池轮询" : "开启全局代理池轮询",
        subtitle: "切换未绑定固定代理账号的全局出口策略",
        keywords: "proxy socks5 http 代理 网络",
        icon: <Globe className="h-4 w-4 text-purple-500" />,
        onExecute: () => {
          onClose();
          onToggleProxy();
        },
      },
      {
        id: "cmd-goto-dashboard",
        category: "快捷命令",
        title: "前往工作台数据概览",
        subtitle: "查看账号健康度分布与 24h 收件趋势",
        keywords: "dashboard overview 概览 大屏 统计",
        icon: <LayoutDashboard className="h-4 w-4 text-slate-500" />,
        onExecute: () => {
          onClose();
          onNavigateTab("dashboard");
        },
      },
      {
        id: "cmd-goto-workspace",
        category: "快捷命令",
        title: "前往邮箱账号与阅读工作区",
        subtitle: "管理分组标签、阅读邮件与实时接码",
        keywords: "workspace accounts 邮箱 列表 阅读",
        icon: <Inbox className="h-4 w-4 text-slate-500" />,
        onExecute: () => {
          onClose();
          onNavigateTab("workspace");
        },
      },
      {
        id: "cmd-goto-plugins",
        category: "快捷命令",
        title: "前往插件中心与扩展市场",
        subtitle: "选装平台专属接码器、推送流转、阅读器增强工具或导入本地插件",
        keywords: "plugin market extension 插件 市场 扩展 导入 脚本",
        icon: <Puzzle className="h-4 w-4 text-indigo-500" />,
        onExecute: () => {
          onClose();
          onNavigateTab("plugins");
        },
      },
      ...(onOpenICloudHme
        ? [
            {
              id: "cmd-open-icloud-hme",
              category: "快捷命令",
              title: "打开 iCloud 隐藏邮件别名 (Hide My Email) 工作台",
              subtitle: "应用内弹窗登录自动抓包续期、批量产号与别名专属接码查询",
              keywords:
                "icloud hme hide my email 苹果 隐藏邮件 别名 隐私邮箱 续期 产号",
              icon: <Cloud className="h-4 w-4 text-sky-500" />,
              onExecute: () => {
                onClose();
                onOpenICloudHme();
              },
            },
          ]
        : []),
      ...(onOpenCfTempMail
        ? [
            {
              id: "cmd-open-cf-temp-mail",
              category: "快捷命令",
              title: "打开 CF 临时邮（Cloudflare 域名临时邮箱工作台）",
              subtitle: "连接自建 Worker 批量生成随机域名子号、导入 JWT 与一键同步来信接码",
              keywords:
                "cloudflare cf temp mail worker jwt 临时邮 临时邮箱 域名邮箱 批量产号 子号",
              icon: <Cloud className="h-4 w-4 text-orange-500" />,
              onExecute: () => {
                onClose();
                onOpenCfTempMail();
              },
            },
          ]
        : []),
      {
        id: "cmd-logs",
        category: "快捷命令",
        title: "展开 / 收起脱敏运行日志抽屉",
        subtitle: `${modCombo("L", hasLockPin)} · 查看实时网络与协议诊断记录`,
        keywords: "logs terminal 日志 控制台",
        icon: <Terminal className="h-4 w-4 text-emerald-500" />,
        onExecute: () => {
          onClose();
          onToggleLogs();
        },
      },
      {
        id: "cmd-settings",
        category: "快捷命令",
        title: "打开系统设置与企业策略",
        subtitle: "配置代理测速、开机自启、Webhook 与翻译",
        keywords: "settings config 设置 代理测速 开机自启",
        icon: <Settings className="h-4 w-4 text-slate-500" />,
        onExecute: () => {
          onClose();
          onOpenSettings();
        },
      },
      ...(onOpenUserGuide
        ? [
            {
              id: "cmd-user-guide",
              category: "快捷命令",
              title: "查看 MailDesk 使用说明与操作指南",
              subtitle: "邮箱接入授权方式、高频接码技巧、Outlook 养护与全套快捷键速查",
              keywords:
                "guide help manual docs tutorial 使用说明 帮助 教程 指南 快捷键",
              icon: <BookOpen className="h-4 w-4 md-text-accent" />,
              onExecute: () => {
                onClose();
                onOpenUserGuide();
              },
            },
          ]
        : []),
      {
        id: "cmd-export-mdbak",
        category: "快捷命令",
        title: "导出跨设备全量加密迁移包 (.mdbak)",
        subtitle: "AES-256-GCM + PBKDF2 主密码保护账号、OAuth Token、2FA 与代理",
        keywords: "backup export mdbak 备份 导出 加密 迁移 换电脑",
        icon: <ShieldCheck className="h-4 w-4 text-emerald-500" />,
        onExecute: () => {
          onClose();
          onExportEncryptedBackup();
        },
      },
      {
        id: "cmd-import-mdbak",
        category: "快捷命令",
        title: "从加密迁移包恢复全量数据 (.mdbak)",
        subtitle: PLATFORM_BACKUP_RESTORE_SUBTITLE,
        keywords: "restore import mdbak 恢复 还原 导入 迁移",
        icon: <ShieldCheck className="h-4 w-4 text-sky-500" />,
        onExecute: () => {
          onClose();
          onImportEncryptedBackup();
        },
      },
    ];

    // 跟随系统明暗自动切换 + 8 款主题切换项（无三元空串词典友好模板）
    items.push({
      id: "theme-mode-system",
      category: "界面主题",
      title:
        themeMode === "system"
          ? "切换外观模式：跟随系统明暗自动切换（当前已开启）"
          : "切换外观模式：跟随系统明暗自动切换",
      subtitle: "随 Windows 系统浅色 / 深色模式自动在已配对的日夜主题之间实时切换",
      keywords: "theme system auto 跟随系统 自动 黑白 日夜 主题 模式",
      icon: <Monitor className="h-4 w-4 text-emerald-500" />,
      onExecute: (origin) => {
        onClose();
        onSelectThemeMode?.("system", origin);
      },
    });
    for (const t of THEMES) {
      const localizedThemeName = tr(t.name);
      const modeWord = t.isDark ? tr("深色") : tr("浅色");
      const localizedSubtitle = tr(t.subtitle);
      items.push({
        id: `theme-${t.id}`,
        category: "界面主题",
        title:
          t.id === currentThemeId
            ? `切换主题：${localizedThemeName}（当前）`
            : `切换主题：${localizedThemeName}`,
        subtitle: `${modeWord} · ${localizedSubtitle}`,
        keywords: `theme 主题 换肤 ${t.name} ${localizedThemeName} ${t.subtitle} ${localizedSubtitle} ${t.id} ${
          t.isDark ? "dark 深色 暗黑" : "light 浅色 亮色"
        }`,
        icon: <Palette className="h-4 w-4" style={{ color: t.accentSwatch }} />,
        swatch: `linear-gradient(135deg, ${t.accentSwatch}, ${t.accentSecondary})`,
        onExecute: (origin) => {
          onClose();
          onSelectTheme(t.id, origin);
        },
      });
    }

    return items;
  }, [
    currentThemeId,
    themeMode,
    proxyEnabled,
    localeSnap,
    onClose,
    onNavigateTab,
    onStartFetchAll,
    onAddAccount,
    onImportPaste,
    onOpenFilter,
    onToggleProxy,
    onToggleLogs,
    onOpenSettings,
    onOpenUserGuide,
    onExportEncryptedBackup,
    onImportEncryptedBackup,
    onOpenLocalEml,
    onRefreshAllOutlookTokens,
    onOpenOutlookAssistant,
    onOpenICloudHme,
    onOpenCfTempMail,
    onOpenAliveCheck,
    onSelectTheme,
    onSelectThemeMode,
    hasLockPin,
  ]);

  const recentCodeItems = useMemo<CommandItem[]>(() => {
    const out: CommandItem[] = [];
    for (let i = 0; i < messages.length && out.length < 6; i++) {
      const m = messages[i];
      const firstCode = m.matchedValues[0];
      if (!firstCode) continue;
      out.push({
        id: `msg-${m.messageId}`,
        category: "邮件与验证码",
        title: m.subject || tr("（无主题）"),
        noI18nTitle: true,
        subtitle: `${m.accountEmail} · ${m.senderDisplay || m.sender || tr("未知发件人")}`,
        noI18nSubtitle: true,
        keywords: "",
        icon: <Mail className="h-4 w-4 text-indigo-500" />,
        badgeCode: firstCode,
        onExecute: () => {
          onClose();
          onOpenMessage(m);
        },
      });
    }
    return out;
  }, [localeSnap, messages, onClose, onOpenMessage]);

  const ftsCommandItems = useMemo<CommandItem[]>(() => {
    const trimmed = query.trim();
    const hasCjk = /[^\x00-\x7F]/.test(trimmed);
    if (!trimmed || (!hasCjk && trimmed.length < 2)) {
      return [];
    }
    return ftsHits.map((hit) => ({
      id: `fts-${hit.messageId}`,
      category: "全库正文秒搜 (SQLite FTS5)",
      title: hit.subject || tr("（无主题）"),
      noI18nTitle: true,
      subtitle: `${hit.accountEmail} · ${hit.snippet || hit.senderDisplay}`,
      noI18nSubtitle: true,
      keywords: `${hit.subject} ${hit.accountEmail} ${hit.snippet}`,
      icon: <FileText className="h-4 w-4 text-sky-500" />,
      badgeCode: hit.matchedValues[0],
      onExecute: () => {
        onClose();
        if (onOpenFulltextHit) {
          onOpenFulltextHit(hit, trimmed);
        } else {
          const matched = messages.find((m) => m.messageId === hit.messageId);
          if (matched) onOpenMessage(matched);
        }
      },
    }));
  }, [
    ftsHits,
    localeSnap,
    messages,
    onClose,
    onOpenFulltextHit,
    onOpenMessage,
    query,
  ]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) {
      return [...recentCodeItems, ...allItems];
    }
    const terms = q.split(/\s+/).filter(Boolean);
    const localMatched: CommandItem[] = [];
    const localMsgIdSet = new Set<number>();
    const MAX_LOCAL_HITS = 60;

    // 1. 匹配快捷命令与主题（纳入多语言译文索引）
    for (const item of allItems) {
      if (localMatched.length >= MAX_LOCAL_HITS) break;
      const hay = [
        item.title,
        tr(item.title),
        item.subtitle ?? "",
        item.subtitle ? tr(item.subtitle) : "",
        item.category,
        tr(item.category),
        item.keywords,
      ]
        .join(" ")
        .toLowerCase();
      if (terms.every((t) => hay.includes(t))) {
        localMatched.push(item);
      }
    }

    // 2. 全量遍历全部邮箱账号（无 200 条前置截断，数千账号亦可秒搜第 201+ 个邮箱）
    const accCatLabel = `邮箱账号 ${tr("邮箱账号")}`.toLowerCase();
    for (let i = 0; i < accounts.length && localMatched.length < MAX_LOCAL_HITS; i++) {
      const acc = accounts[i];
      if (!acc.accountId) continue;
      const trStatus = tr(acc.statusLabel);
      const idleLabel = acc.realtimeIdle ? `⚡ 实时接码 ${tr("⚡ 实时接码")}` : "";
      const hay = `${acc.email} ${acc.provider} ${acc.statusLabel} ${trStatus} ${acc.note ?? ""} ${idleLabel} ${accCatLabel}`.toLowerCase();
      if (!terms.every((t) => hay.includes(t))) continue;
      localMatched.push({
        id: `acc-${acc.accountId}`,
        category: "邮箱账号",
        title: acc.email,
        noI18nTitle: true,
        subtitle: `${acc.provider.toUpperCase()} · ${trStatus}${
          acc.realtimeIdle ? ` · ${tr("⚡ 实时接码")}` : ""
        }`,
        noI18nSubtitle: true,
        keywords: "",
        icon: <Inbox className="h-4 w-4 md-text-accent" />,
        onExecute: () => {
          onClose();
          onNavigateTab("workspace");
          onSelectAccount(acc.accountId!);
        },
      });
    }

    // 3. 全量遍历内存中全部邮件与验证码（无 120 条前置截断）
    const msgCatLabel = `邮件与验证码 ${tr("邮件与验证码")}`.toLowerCase();
    for (let i = 0; i < messages.length && localMatched.length < MAX_LOCAL_HITS; i++) {
      const m = messages[i];
      const msgKey = `msg-${m.messageId}`;
      const hay = `${m.subject} ${m.accountEmail} ${m.senderDisplay} ${m.sender} ${m.matchedValues.join(" ")} ${m.note ?? ""} ${msgCatLabel}`.toLowerCase();
      if (!terms.every((t) => hay.includes(t))) continue;
      localMsgIdSet.add(m.messageId);
      localMatched.push({
        id: msgKey,
        category: "邮件与验证码",
        title: m.subject || tr("（无主题）"),
        noI18nTitle: true,
        subtitle: `${m.accountEmail} · ${m.senderDisplay || m.sender || tr("未知发件人")}`,
        noI18nSubtitle: true,
        keywords: "",
        icon: <Mail className="h-4 w-4 text-indigo-500" />,
        badgeCode: m.matchedValues[0],
        onExecute: () => {
          onClose();
          onOpenMessage(m);
        },
      });
    }

    // 将同步匹配的快捷命令、主题、邮箱账号与近期邮件固定排在异步 FTS 全文结果之前，防止 100ms 后异步返回插队顶走索引 0
    const dedupedFtsItems =
      localMsgIdSet.size > 0
        ? ftsCommandItems.filter(
            (item) => !localMsgIdSet.has(Number(item.id.slice(4))),
          )
        : ftsCommandItems;
    return [...localMatched, ...dedupedFtsItems];
  }, [
    accounts,
    allItems,
    ftsCommandItems,
    localeSnap,
    messages,
    onClose,
    onNavigateTab,
    onOpenMessage,
    onSelectAccount,
    query,
    recentCodeItems,
  ]);

  const safeActiveIndex =
    filtered.length > 0
      ? Math.min(activeIndex, Math.max(0, filtered.length - 1))
      : 0;

  useEffect(() => {
    setActiveIndex(0);
  }, [query]);

  useEffect(() => {
    setActiveIndex((prev) =>
      filtered.length === 0
        ? 0
        : Math.min(prev, Math.max(0, filtered.length - 1)),
    );
  }, [filtered.length]);

  useEffect(() => {
    const el = listRef.current?.querySelector(
      `[data-cmd-idx="${safeActiveIndex}"]`,
    ) as HTMLElement | null;
    el?.scrollIntoView({ block: "nearest" });
  }, [safeActiveIndex]);

  useEffect(() => {
    if (isWarmup) return;
    const token = modalTokenRef.current!;
    const onWinKeyDown = (e: KeyboardEvent) => {
      if (e.isComposing || e.keyCode === 229) return;
      if (document.documentElement.getAttribute("data-app-locked") === "1") {
        return;
      }
      if (e.key === "Escape") {
        if (!isTopModal(token)) return;
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onWinKeyDown);
    return () => window.removeEventListener("keydown", onWinKeyDown);
  }, [isWarmup, onClose]);

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (
      e.nativeEvent?.isComposing ||
      (e as unknown as KeyboardEvent).isComposing ||
      e.keyCode === 229
    ) {
      return;
    }
    if (e.key === "Escape") {
      return;
    }
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setActiveIndex((i) => {
        if (filtered.length === 0) return 0;
        const clamped = Math.min(i, filtered.length - 1);
        return (clamped + 1) % filtered.length;
      });
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActiveIndex((i) => {
        if (filtered.length === 0) return 0;
        const clamped = Math.min(i, filtered.length - 1);
        return (clamped - 1 + filtered.length) % filtered.length;
      });
    } else if (e.key === "Enter" && filtered[safeActiveIndex]) {
      e.preventDefault();
      filtered[safeActiveIndex].onExecute({
        x: window.innerWidth / 2,
        y: window.innerHeight / 3,
      });
    }
  };

  const paletteNode = (
    <motion.div
      data-no-drag
      initial={isWarmup ? false : { opacity: 0 }}
      animate={{ opacity: 1 }}
      exit={{
        opacity: 0,
        transition: { duration: 0.14, ease: "linear" },
      }}
      transition={{ duration: 0.14, ease: "linear" }}
      onMouseDown={(e) => {
        if (e.button !== 0) return;
        if (e.target === e.currentTarget) onClose();
      }}
      className={
        isWarmup
          ? "flex flex-col"
          : "md-modal-backdrop fixed inset-0 z-[65] flex items-start justify-center bg-slate-950/48 dark:bg-black/64 pt-[12vh] px-4"
      }
    >
      <motion.div
        initial={isWarmup ? false : { opacity: 0, scale: 0.96, y: -10 }}
        animate={{ opacity: 1, scale: 1, y: 0 }}
        exit={{
          opacity: 0,
          scale: 0.965,
          y: -8,
          transition: { duration: 0.14, ease: [0.32, 0, 0.67, 0] },
        }}
        transition={TRANSITION_MODAL}
        onKeyDown={handleKeyDown}
        style={{
          maxWidth: "min(calc(100vw - 24px), calc(540px * var(--md-scale, 1)))",
          transformOrigin: "top center",
        }}
        className="md-modal-surface w-full rounded-2xl border border-slate-200/85 dark:border-white/12 overflow-hidden flex flex-col"
      >
        {/* 搜索输入栏 */}
        <div className="flex items-center gap-3 border-b border-slate-200/75 dark:border-white/[0.08] px-4 py-3">
          <Search className="h-4.5 w-4.5 md-text-accent shrink-0" />
          <input
            autoFocus={!isWarmup}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="输入邮箱、验证码、订单号、任意历史邮件正文词句或“主题”秒切…"
            className="flex-1 min-w-0 bg-transparent text-sm text-slate-900 dark:text-white placeholder:text-slate-400 outline-none"
          />
          <kbd className="md-fs-xs rounded-md border border-slate-200 dark:border-white/10 bg-slate-100 dark:bg-white/8 px-1.5 py-0.5 font-semibold text-slate-500 dark:text-slate-400 shrink-0">
            ESC
          </kbd>
        </div>

        {/* 命令与结果列表 */}
        <div
          ref={listRef}
          className="max-h-[54vh] overflow-y-auto p-2 space-y-0.5 text-xs"
        >
          {filtered.length === 0 ? (
            <div className="py-10 text-center text-slate-400">
              未找到匹配的账号、邮件或命令
            </div>
          ) : (
            filtered.map((item, idx) => {
              const selected = idx === safeActiveIndex;
              const prevCategory = idx > 0 ? filtered[idx - 1].category : null;
              return (
                <React.Fragment key={item.id}>
                  {item.category !== prevCategory && (
                    <div className="md-fs-xs px-2.5 pt-2 pb-1 font-bold uppercase tracking-wider text-slate-400">
                      {item.category}
                    </div>
                  )}
                  <div
                    data-cmd-idx={idx}
                    onMouseMove={(e) => {
                      if (
                        e.clientX === lastMousePosRef.current.x &&
                        e.clientY === lastMousePosRef.current.y
                      ) {
                        return;
                      }
                      lastMousePosRef.current = { x: e.clientX, y: e.clientY };
                      if (idx !== safeActiveIndex) {
                        setActiveIndex(idx);
                      }
                    }}
                    onClick={(ev) => {
                      const rect = (
                        ev.currentTarget as HTMLElement
                      ).getBoundingClientRect();
                      item.onExecute({
                        x: rect.left + rect.width / 2,
                        y: rect.top + rect.height / 2,
                      });
                    }}
                    className={`flex items-center justify-between gap-3 rounded-xl border px-3 py-2 transition cursor-pointer ${
                      selected
                        ? "md-active-pill text-slate-900 dark:text-white"
                        : "border-transparent text-slate-700 dark:text-slate-300 hover:bg-slate-100/70 dark:hover:bg-white/[0.04]"
                    }`}
                  >
                    <div className="flex items-center gap-2.5 min-w-0">
                      <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-slate-100 dark:bg-white/[0.06]">
                        {item.swatch ? (
                          <span
                            className="h-4 w-4 rounded-full shadow-2xs"
                            style={{ background: item.swatch }}
                          />
                        ) : (
                          item.icon
                        )}
                      </div>
                      <div className="min-w-0">
                        <div
                          data-no-i18n={item.noI18nTitle ? "true" : undefined}
                          className="truncate font-semibold"
                        >
                          {item.title}
                        </div>
                        {item.subtitle && (
                          <div
                            data-no-i18n={
                              item.noI18nSubtitle ? "true" : undefined
                            }
                            className="md-fs-sm truncate text-slate-400"
                          >
                            {item.subtitle}
                          </div>
                        )}
                      </div>
                    </div>

                    <div className="flex items-center gap-2 shrink-0">
                      {item.badgeCode && (
                        <CopyChip
                          compact
                          value={item.badgeCode}
                          onCopied={(v) => onToast(`已复制验证码 ${v}`)}
                        />
                      )}
                      {selected && (
                        <ArrowRight className="h-3.5 w-3.5 md-text-accent" />
                      )}
                    </div>
                  </div>
                </React.Fragment>
              );
            })
          )}
        </div>

        {/* 底部按键提示栏 */}
        <div className="md-fs-xs flex flex-wrap items-center justify-between gap-2 border-t border-slate-200/70 dark:border-white/[0.07] bg-slate-50/70 dark:bg-white/[0.02] px-4 py-2 text-slate-400">
          <div className="flex items-center gap-3">
            <span>↑↓ 移动选择</span>
            <span>↵ 回车执行</span>
            <span>单击验证码胶囊可直接复制</span>
          </div>
          <span className="inline-flex items-center gap-1 font-semibold">
            <Command className="h-3 w-3" /> MailDesk Quick Command
          </span>
        </div>
      </motion.div>
    </motion.div>
  );

  if (isWarmup) {
    return warmupCtx instanceof HTMLElement
      ? createPortal(paletteNode, warmupCtx)
      : paletteNode;
  }
  return typeof document !== "undefined"
    ? createPortal(paletteNode, document.body)
    : paletteNode;
};
