import React, { useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, LayoutGroup, motion } from "framer-motion";
import {
  Activity,
  ArrowRight,
  BookOpen,
  Cloud,
  FileUp,
  Filter,
  Globe,
  HelpCircle,
  Keyboard,
  Lock,
  MailPlus,
  Puzzle,
  Search,
  Server,
  Settings,
  ShieldCheck,
  Sparkles,
  X,
  Zap,
} from "lucide-react";
import { tr, useLocale } from "../i18n/core";
import { modCombo } from "../platform";
import { ModalShell, SPRING_FAST, useIsModalWarmup } from "./UiPrimitives";

export interface UserGuideModalProps {
  onClose: () => void;
  onAddAccount?: () => void;
  onImportPaste?: () => void;
  onOpenPlugins?: () => void;
  onOpenSettings?: (tab?: string) => void;
  onOpenAliveCheck?: () => void;
}

type GuideSectionId =
  | "quickstart"
  | "providers"
  | "otp_alive"
  | "outlook"
  | "plugins_hme"
  | "proxy_api_backup"
  | "shortcuts_faq";

interface GuideCardItem {
  badge?: string;
  title: string;
  desc: string;
  codeSample?: string;
  settingsTab?: string;
  actionLabel?: string;
  actionKey?:
    | "add_account"
    | "import_paste"
    | "open_plugins"
    | "open_settings"
    | "open_alive";
  secondaryActionLabel?: string;
  secondaryActionKey?:
    | "add_account"
    | "import_paste"
    | "open_plugins"
    | "open_settings"
    | "open_alive";
}

interface GuideSectionSpec {
  id: GuideSectionId;
  label: string;
  title: string;
  subtitle: string;
  icon: React.ComponentType<{ className?: string }>;
  accentClass: string;
  cards: GuideCardItem[];
}

const GUIDE_SECTIONS: GuideSectionSpec[] = [
  {
    id: "quickstart",
    label: "快速上手",
    title: "三步极速上手 MailDesk",
    subtitle: "从导入邮箱到毫秒级自动接码，零复杂配置开箱即用",
    icon: Sparkles,
    accentClass: "bg-blue-500/12 text-blue-600 dark:text-blue-400",
    cards: [
      {
        badge: "第 1 步",
        title: "添加或批量导入邮箱账号",
        desc: "单号可直接点击「添加邮箱」免填服务器一键登录；多号可在主界面直接按 Ctrl+V 自动识别剪贴板账号串，或直接把 .txt / .csv 文件拖进窗口。",
        codeSample: "邮箱----密码----ClientID----RefreshToken",
        actionLabel: "立即添加邮箱",
        actionKey: "add_account",
        secondaryActionLabel: "批量粘贴导入",
        secondaryActionKey: "import_paste",
      },
      {
        badge: "第 2 步",
        title: "并发取件与秒级实时接码",
        desc: "点击顶栏「并发取件」可多线程批量拉取全部账号新信；选中单个邮箱按 F5 可原地极速单刷；对主力接码号右键开启「秒级接码监听 (IDLE)」后，新验证码到达即自动复制。",
      },
      {
        badge: "第 3 步",
        title: "阅读、提取验证码与无损翻译",
        desc: "邮件列表自动提炼验证码与激活链接胶囊，单击即可复制；阅读器顶栏支持「保持原排版翻译」「智能护眼暗色切换」与「打印 / 导出 PDF」。",
      },
    ],
  },
  {
    id: "providers",
    label: "邮箱接入",
    title: "主流邮箱接入方式说明",
    subtitle: "自动适配全球常见邮箱后缀与企业自定义域名服务器",
    icon: MailPlus,
    accentClass: "bg-sky-500/12 text-sky-600 dark:text-sky-400",
    cards: [
      {
        badge: "推荐 OAuth2",
        title: "Outlook / Hotmail / Live / Microsoft 365",
        desc: "微软已全面停用传统密码直连，推荐使用添加弹窗内的「浏览器登录一键添加」，或直接导入带 ClientID 与 RefreshToken 的四件套格式，高并发稳定免密收发。",
      },
      {
        badge: "专用密码",
        title: "Gmail / iCloud / Yahoo / AOL",
        desc: "需在网页端开启两步验证并生成 16 位「应用专用密码 (App Password)」。添加弹窗在输入邮箱后会出现官方直达按钮，网页复制授权码切回窗口即可自动填入。",
      },
      {
        badge: "授权码",
        title: "QQ 邮箱 / 163 / 126 / 阿里邮箱 / Mail.ru / Yandex",
        desc: "前往对应网页邮箱「设置 → 账号安全 / POP3/IMAP」开启 IMAP/SMTP 服务，使用生成的客户端授权码代替登录密码填入即可。",
      },
      {
        badge: "自动探测",
        title: "企业域名邮箱与泛解析 (Catch-All *@domain.com)",
        desc: "输入任意自定义域名邮箱时自动通过 DNS MX 记录识别底层服务商；开启域名泛解析转发后，邮件列表顶部会自动出现「泛解析子号归集下拉框」按子邮箱独立筛信。",
      },
    ],
  },
  {
    id: "otp_alive",
    label: "接码与测活",
    title: "高频接码、批量测活与内容提取",
    subtitle: "专为多账号批量验活、提取卡密与自动激活场景打造",
    icon: Zap,
    accentClass: "bg-emerald-500/12 text-emerald-600 dark:text-emerald-400",
    cards: [
      {
        badge: "秒级推送",
        title: "IMAP IDLE 实时监听与全局热键盲复",
        desc: "支持在账号右键菜单或批量操作栏开启实时 IDLE 长连接守护。最小化到系统托盘后，随时按全局快捷键 Ctrl+Alt+C 即可直接粘贴刚刚收到的最新验证码。",
      },
      {
        badge: "极速筛号",
        title: "批量测活筛号工作台",
        desc: "仅做轻量级 TLS + 协议鉴权握手，不下载邮件正文，秒级批量区分「正常存活」「密码/令牌失效」与「风控封禁」，支持一键归档异常号或单独导出健康号。",
        actionLabel: "打开批量测活",
        actionKey: "open_alive",
      },
      {
        badge: "零正则截取",
        title: "多条件筛选、前后词截取与静默激活链接",
        desc: "点击左侧「筛选」可按「前特征词 / 后特征词」零正则批量截取订单号、兑换码或激活链接，并支持通过代理池后台静默请求激活验证链接。",
      },
    ],
  },
  {
    id: "outlook",
    label: "Outlook 养护",
    title: "Outlook 专属养护与防封工具箱",
    subtitle: "在「邮箱」页顶部或右键点击微软账号即可打开专属养护中心",
    icon: ShieldCheck,
    accentClass: "bg-indigo-500/12 text-indigo-600 dark:text-indigo-400",
    cards: [
      {
        badge: "防关联沙箱",
        title: "独立代理隔离登录转 OAuth2 Token",
        desc: "每个账号启动完全独立的内存 Cookie 窗口并严格走其绑定的代理 IP 出口，批量排队将普通账密号安全升级为持久化 Graph / IMAP 双通 Token。",
      },
      {
        badge: "防漏接码",
        title: "垃圾箱自动捞信 (Junk → Inbox)",
        desc: "支持一键或每次收信时自动把微软误判进「垃圾邮件」的验证码邮件移回收件箱，彻底解决垃圾箱无法触发实时推送的问题。",
      },
      {
        badge: "防盗信审计",
        title: "云端规则安全检查与 24h 云端自动转发",
        desc: "一键扫描并清除黑客留下的静默删信/外发盗信规则；也可向选中的多个 Outlook 账号批量下发微软云端自动汇总转发规则，关机也能自动流转。",
      },
      {
        badge: "自动回写",
        title: "新增别名、批量改密与 2FA 密钥自动入库",
        desc: "在隔离养护窗口内修改微软密码或绑定两步验证 (2FA) 时，新密码与 TOTP 密钥会自动加密回写到本地账号库，无需手工复制粘贴。",
      },
    ],
  },
  {
    id: "plugins_hme",
    label: "插件与别名",
    title: "扩展插件市场、iCloud 隐藏别名与 CF 临时邮",
    subtitle: "按需选装轻量沙箱插件与自建域名临时邮箱套件，不用不占界面",
    icon: Puzzle,
    accentClass: "bg-violet-500/12 text-violet-600 dark:text-violet-400",
    cards: [
      {
        badge: "按需扩展",
        title: "精选插件市场与本地自定义插件导入",
        desc: "在左侧「插件」页可一键安装平台专属提取器、Webhook 流转脚本与阅读器增强工具；单击任意插件卡片可查看功能详情与权限，也支持直接导入本地 .zip / .js 插件。",
        actionLabel: "前往插件中心",
        actionKey: "open_plugins",
      },
      {
        badge: "官方套件",
        title: "iCloud 隐藏邮件别名 (Hide My Email) 工作台",
        desc: "在插件市场安装「iCloud 隐藏邮件别名套件」后自动在邮箱页解锁入口：内置弹窗登录一次 iCloud+ 即可免密直连同步云端全部隐私别名与历史来信，支持一键续期、跨号批量产号及后台定时自动补充别名。",
      },
      {
        badge: "官方套件",
        title: "Cloudflare 自建域名临时邮箱套件",
        desc: "在插件市场选装「Cloudflare 域名临时邮箱」后解锁「CF 临时邮」工作台：填写自建 cloudflare_temp_email Worker 地址（支持私有访问密码 x-custom-auth、管理员建号密码 x-admin-auth 与指定代理节点）即可自动探测域名，一键批量生成 1~50 个随机域名子号或导入已有 JWT，自动同步完整 HTML 邮件并提取验证码。",
        actionLabel: "前往插件中心",
        actionKey: "open_plugins",
      },
    ],
  },
  {
    id: "proxy_api_backup",
    label: "代理 · API · 备份",
    title: "代理池防关联、本地取码 API 与安全迁移",
    subtitle: "满足自动化脚本对接与跨电脑全量无损迁移需求",
    icon: Globe,
    accentClass: "bg-amber-500/12 text-amber-600 dark:text-amber-400",
    cards: [
      {
        badge: "防风控",
        title: "SOCKS5 / HTTP 代理池与单 IP 并发限额",
        desc: "在「设置 → 代理池管理」支持批量粘贴导入代理、配置远程 API 提取、一键并发测速，并可设置「单代理 IP 最大绑定账号数」防止同 IP 登录过多账号触发风控。",
        actionLabel: "打开系统设置",
        actionKey: "open_settings",
        settingsTab: "proxy",
      },
      {
        badge: "AI 智能体",
        title: "MCP 协议接入（默认全开 · 33 项全权限工具 & 8 项资源）",
        desc: "默认已开启 Streamable HTTP (/mcp)、SSE (/mcp/sse)、命令行 stdio (--mcp) 与通用直调接口 (/api/v1/tool)，全量开放 33 项全权限工具与 8 项资源（涵盖凭据读写、OAuth2 换票、收发信、激活链接自动点击、Outlook 规则、代理池、插件市场与云端别名全控），一键接入 Claude Desktop、Claude Code、Cursor、Windsurf 与 Cherry Studio，也可随时切回只读模式。",
        codeSample:
          "http://127.0.0.1:17880/mcp  |  POST http://127.0.0.1:17880/api/v1/tool  |  MailDesk --mcp",
        actionLabel: "前往配置 MCP",
        actionKey: "open_settings",
        settingsTab: "local_api",
      },
      {
        badge: "自动化对接",
        title: "本地 HTTP 极速取码 API 服务",
        desc: "默认已开启（仅监听本机 127.0.0.1 并受 Bearer Token 与锁屏保护），在任意账号或泛解析子号右键即可「复制专属取码 API 直链」，也可通过 POST /api/v1/tool 让 Python / 自动化脚本直接调用全部 33 项 MCP 工具。",
        codeSample: "GET http://127.0.0.1:17880/api/v1/code?email=xxx&refresh=1",
        settingsTab: "local_api",
      },
      {
        badge: "硬件级加密",
        title: "本机 DPAPI 加密与 .mdbak 跨设备迁移包",
        desc: "所有密码、Refresh Token、iCloud 会话 Cookie 与 2FA 密钥在本机均由 Windows DPAPI + AES-256-GCM 加密保护。换电脑时通过左侧「导出 → 导出加密迁移包 (.mdbak)」设置主密码即可完整迁移账号、分组、代理与插件状态。",
      },
    ],
  },
  {
    id: "shortcuts_faq",
    label: "快捷键与排查",
    title: "全局效率快捷键与常见问题速查",
    subtitle: "全键盘极速刷信流与高频疑问解答",
    icon: Keyboard,
    accentClass: "bg-rose-500/12 text-rose-600 dark:text-rose-400",
    cards: [
      {
        badge: "常见排查 1",
        title: "为什么单号能正常收邮件，批量测活或批量取件却提示超时/失败？",
        desc: "通常是因为同一本机 IP 短时间内并发连接过多邮箱触发了微软或服务商的瞬时连接频率限制。建议将顶栏「线程」调低至 3~5，或在设置中开启 SOCKS5/HTTP 代理池轮询。",
      },
      {
        badge: "常见排查 2",
        title: "如何把本地某封或全部邮件重新从服务器拉取一遍？",
        desc: "在邮件上点击删除时勾选高级选项「不写入防重拉墓碑（下次取件允许重新拉回）」，或右键点击该邮箱账号选择「更多诊断与维护 → 清空本地邮件缓存」即可重置同步游标。",
      },
      {
        badge: "常见排查 3",
        title: "暗色主题下部分 HTML 营销邮件排版发暗或想看原色白底怎么办？",
        desc: "阅读器右上角工具槽内置了「月亮 / 太阳」一键切换按钮，点击即可在「智能护眼暗色适配」与「原色白底纸张」之间即时切换。",
      },
    ],
  },
];

export const UserGuideModal: React.FC<UserGuideModalProps> = ({
  onClose,
  onAddAccount,
  onImportPaste,
  onOpenPlugins,
  onOpenSettings,
  onOpenAliveCheck,
}) => {
  const locale = useLocale();
  const isWarmup = useIsModalWarmup();
  const [activeId, setActiveId] = useState<GuideSectionId>("quickstart");
  const [navDir, setNavDir] = useState<1 | -1>(1);
  const [searchText, setSearchText] = useState("");
  const guideRootRef = useRef<HTMLDivElement | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (isWarmup) return;
    const onKey = (e: KeyboardEvent) => {
      if (document.documentElement.getAttribute("data-app-locked") === "1") {
        return;
      }
      const key = e.key.toLowerCase();
      if (e.key === "F3" || ((e.ctrlKey || e.metaKey) && key === "f")) {
        const myBackdrop = guideRootRef.current?.closest(".md-modal-backdrop");
        const allBackdrops = document.querySelectorAll(".md-modal-backdrop");
        if (
          (myBackdrop &&
            allBackdrops.length > 0 &&
            allBackdrops[allBackdrops.length - 1] !== myBackdrop) ||
          guideRootRef.current?.closest("[inert], [aria-hidden='true']")
        ) {
          return;
        }
        e.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [isWarmup]);

  const shortcuts = useMemo(
    () => [
      { keys: modCombo("K"), label: "全局命令面板 / 全库邮件正文秒搜" },
      { keys: modCombo("V"), label: "主界面直接粘贴剪贴板自动识别批量导号" },
      { keys: modCombo("N"), label: "打开添加邮箱弹窗" },
      { keys: modCombo("R"), label: "立即开始全量并发取件" },
      { keys: "F5", label: "原地极速刷新当前选中邮箱新邮件" },
      { keys: "↑ / ↓ · Space · Enter", label: "账号列表丝滑切号 · 空格勾选 · 回车刷信接力" },
      { keys: modCombo("C"), label: "账号列表无拖选文本时一键复制当前邮箱" },
      { keys: "J / K", label: "在邮件列表中极速上下切换阅读信件" },
      { keys: "C", label: "一键复制当前阅读邮件的验证码或激活链接" },
      { keys: "S / U", label: "切换当前邮件「星标收藏」/「已读未读」" },
      { keys: "R / F", label: "快捷回复 / 转发当前阅读邮件" },
      { keys: "Delete", label: "删除选中或批量勾选的邮件（可选同步删远端）" },
      { keys: "Alt+X", label: "全局老板键：一键呼出或隐藏主窗口至托盘" },
      { keys: "Ctrl+Alt+C", label: "全局盲复热键：后台直接复制最新收到的验证码" },
      { keys: modCombo("L"), label: "立即锁定隐私屏幕（未设 PIN 时切换运行日志）" },
    ],
    [],
  );

  const normalizedSearch = searchText.trim().toLowerCase();

  const searchResults = useMemo(() => {
    if (!normalizedSearch) return null;
    const tokens = normalizedSearch.split(/\s+/).filter(Boolean);
    if (tokens.length === 0) return null;
    const matchedCards: Array<{
      sectionLabel: string;
      card: GuideCardItem;
    }> = [];
    for (const sec of GUIDE_SECTIONS) {
      for (const c of sec.cards) {
        const hay = [
          sec.label,
          tr(sec.label),
          sec.title,
          tr(sec.title),
          sec.subtitle,
          tr(sec.subtitle),
          c.title,
          tr(c.title),
          c.desc,
          tr(c.desc),
          c.badge || "",
          c.badge ? tr(c.badge) : "",
          c.actionLabel || "",
          c.actionLabel ? tr(c.actionLabel) : "",
          c.secondaryActionLabel || "",
          c.secondaryActionLabel ? tr(c.secondaryActionLabel) : "",
          c.codeSample || "",
          c.codeSample ? tr(c.codeSample) : "",
        ]
          .join(" ")
          .toLowerCase();
        if (tokens.every((tok) => hay.includes(tok))) {
          matchedCards.push({ sectionLabel: sec.label, card: c });
        }
      }
    }
    const matchedShortcuts = shortcuts.filter((s) => {
      const sHay = `${s.keys} ${s.label} ${tr(s.label)}`.toLowerCase();
      return tokens.every((tok) => sHay.includes(tok));
    });
    return { matchedCards, matchedShortcuts };
  }, [locale, normalizedSearch, shortcuts]);

  const activeSection =
    GUIDE_SECTIONS.find((s) => s.id === activeId) ?? GUIDE_SECTIONS[0];

  const handleSelectSection = (nextId: GuideSectionId) => {
    if (searchText) setSearchText("");
    if (nextId === activeId) return;
    const curIdx = GUIDE_SECTIONS.findIndex((s) => s.id === activeId);
    const nextIdx = GUIDE_SECTIONS.findIndex((s) => s.id === nextId);
    setNavDir(nextIdx >= curIdx ? 1 : -1);
    setActiveId(nextId);
  };

  const triggerCardAction = (
    key?: GuideCardItem["actionKey"],
    card?: GuideCardItem,
  ) => {
    if (!key) return;
    onClose();
    if (key === "add_account") onAddAccount?.();
    else if (key === "import_paste") onImportPaste?.();
    else if (key === "open_plugins") onOpenPlugins?.();
    else if (key === "open_settings") {
      if (card?.settingsTab) {
        onOpenSettings?.(card.settingsTab);
      } else if (
        card &&
        (card.title.includes("MCP") || card.title.includes("HTTP"))
      ) {
        onOpenSettings?.("local_api");
      } else if (card && card.title.includes("代理池")) {
        onOpenSettings?.("proxy");
      } else {
        onOpenSettings?.();
      }
    } else if (key === "open_alive") onOpenAliveCheck?.();
  };

  const renderGuideCard = (
    card: GuideCardItem,
    key: string,
    sectionBadge?: string,
  ) => (
    <div
      key={key}
      className="rounded-2xl border border-slate-200/80 dark:border-white/[0.08] bg-slate-50/65 dark:bg-white/[0.025] p-3.5 space-y-2 transition-colors hover:border-slate-300/85 dark:hover:border-white/[0.13]"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2 min-w-0">
          {sectionBadge && (
            <span className="rounded-md bg-[var(--md-accent-soft)] px-2 py-0.5 text-[10.5px] font-bold text-[var(--md-accent)]">
              {tr(sectionBadge)}
            </span>
          )}
          {card.badge && (
            <span className="rounded-md border border-slate-200/90 dark:border-white/10 bg-white dark:bg-white/[0.05] px-2 py-0.5 text-[10.5px] font-bold text-slate-600 dark:text-slate-300">
              {tr(card.badge)}
            </span>
          )}
          <h5 className="text-xs font-bold text-slate-900 dark:text-white">
            {tr(card.title)}
          </h5>
        </div>

        {(card.actionLabel && card.actionKey) ||
        (card.secondaryActionLabel && card.secondaryActionKey) ? (
          <div className="flex flex-wrap items-center gap-1.5 shrink-0">
            {card.secondaryActionLabel && card.secondaryActionKey && (
              <button
                type="button"
                onClick={() =>
                  triggerCardAction(card.secondaryActionKey, card)
                }
                className="inline-flex items-center gap-1 rounded-xl border border-slate-200/85 dark:border-white/12 bg-white dark:bg-white/[0.04] px-2.5 py-1 text-[11px] font-bold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer shrink-0 whitespace-nowrap"
              >
                <span>{tr(card.secondaryActionLabel)}</span>
              </button>
            )}
            {card.actionLabel && card.actionKey && (
              <button
                type="button"
                onClick={() => triggerCardAction(card.actionKey, card)}
                className="md-active-pill md-text-accent inline-flex items-center gap-1 rounded-xl border px-2.5 py-1 text-[11px] font-bold hover:opacity-85 transition cursor-pointer shrink-0 whitespace-nowrap"
              >
                <span>{tr(card.actionLabel)}</span>
                <ArrowRight className="h-3 w-3" />
              </button>
            )}
          </div>
        ) : null}
      </div>

      <p className="text-xs leading-relaxed text-slate-600 dark:text-slate-300">
        {tr(card.desc)}
      </p>

      {card.codeSample &&
        (() => {
          const isHttpSample =
            card.codeSample.includes("http://") ||
            card.codeSample.includes("https://");
          return (
            <div
              data-no-i18n={isHttpSample ? "true" : undefined}
              className="rounded-xl border border-slate-200/80 dark:border-white/10 bg-white/90 dark:bg-black/30 px-3 py-1.5 font-mono text-[11px] font-semibold text-slate-700 dark:text-slate-200 select-all break-all"
            >
              {isHttpSample ? card.codeSample : tr(card.codeSample)}
            </div>
          );
        })()}
    </div>
  );

  return (
    <ModalShell
      onClose={onClose}
      maxWidthPx={860}
      heightClass="h-[min(calc(610px*var(--md-scale,1)),86vh)]"
    >
      {/* 顶部标题栏 + 即时检索框 */}
      <div
        ref={guideRootRef}
        className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200/75 dark:border-white/[0.08] px-5 py-3 shrink-0"
      >
        <div className="flex items-center gap-2.5 min-w-0">
          <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl bg-[var(--md-accent-soft)] text-[var(--md-accent)]">
            <BookOpen className="h-4 w-4" />
          </div>
          <div className="min-w-0">
            <h3 className="truncate text-sm font-extrabold text-slate-900 dark:text-white">
              MailDesk 使用说明与操作指南
            </h3>
            <div className="truncate text-[11px] text-slate-400">
              核心工作流 · 邮箱授权说明 · 效率快捷键速查
            </div>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <div className="relative w-48 sm:w-56">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
            <input
              ref={searchInputRef}
              autoFocus={!isWarmup}
              value={searchText}
              onChange={(e) => setSearchText(e.target.value)}
              placeholder="搜索功能或快捷键…"
              className="md-input w-full rounded-xl border border-slate-200/85 dark:border-white/10 bg-slate-50/90 dark:bg-white/[0.04] pl-8 pr-7 py-1 text-xs text-slate-800 dark:text-slate-100"
            />
            {searchText && (
              <button
                type="button"
                onClick={() => setSearchText("")}
                className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-0.5 text-slate-400 hover:text-slate-700 cursor-pointer"
              >
                <X className="h-3 w-3" />
              </button>
            )}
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

      {/* 左右双栏主体：左侧章节导航 + 右侧卡片化图文说明 */}
      <div className="flex flex-1 min-h-0 overflow-hidden">
        <LayoutGroup
          id={isWarmup ? "user-guide-nav-warmup" : "user-guide-nav"}
        >
          <aside className="w-44 sm:w-52 shrink-0 border-r border-slate-200/75 dark:border-white/[0.07] bg-slate-50/70 dark:bg-white/[0.015] p-2.5 overflow-y-auto space-y-1 select-none">
            {GUIDE_SECTIONS.map((sec) => {
              const Icon = sec.icon;
              const active = !searchResults && activeId === sec.id;
              return (
                <button
                  key={sec.id}
                  type="button"
                  title={tr(sec.label)}
                  onClick={() => handleSelectSection(sec.id)}
                  className={`relative flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left text-xs font-semibold transition cursor-pointer ${
                    active
                      ? "md-text-accent font-bold"
                      : "text-slate-600 dark:text-slate-400 hover:bg-slate-200/55 dark:hover:bg-white/[0.05] hover:text-slate-900 dark:hover:text-white"
                  }`}
                >
                  {active && (
                    <motion.span
                      layoutId={
                        isWarmup
                          ? "userGuideNavPillWarmup"
                          : "userGuideNavPill"
                      }
                      transition={SPRING_FAST}
                      className="md-active-pill absolute inset-0 rounded-xl border"
                    />
                  )}
                  <Icon className="relative z-10 h-3.5 w-3.5 shrink-0" />
                  <span className="relative z-10 truncate">{tr(sec.label)}</span>
                </button>
              );
            })}
          </aside>
        </LayoutGroup>

        {/* 右侧详情区 */}
        <div className="flex-1 min-w-0 overflow-y-auto p-5">
          {searchResults ? (
            <div className="space-y-4">
              <div className="text-xs font-bold text-slate-500 dark:text-slate-400">
                {`检索结果（匹配 ${
                  searchResults.matchedCards.length +
                  searchResults.matchedShortcuts.length
                } 项）`}
              </div>

              {searchResults.matchedCards.length === 0 &&
              searchResults.matchedShortcuts.length === 0 ? (
                <div className="flex flex-col items-center justify-center py-16 text-center text-slate-400">
                  <HelpCircle className="h-8 w-8 mb-2 opacity-50" />
                  <div className="text-xs font-semibold">
                    未找到匹配的说明条目
                  </div>
                </div>
              ) : (
                <>
                  {searchResults.matchedCards.length > 0 && (
                    <div className="space-y-2.5">
                      {searchResults.matchedCards.map((hit, idx) =>
                        renderGuideCard(
                          hit.card,
                          `hit-${idx}`,
                          hit.sectionLabel,
                        ),
                      )}
                    </div>
                  )}

                  {searchResults.matchedShortcuts.length > 0 && (
                    <div className="space-y-2">
                      <div className="text-xs font-bold text-slate-700 dark:text-slate-200">
                        匹配的快捷键
                      </div>
                      <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
                        {searchResults.matchedShortcuts.map((s) => (
                          <div
                            key={s.keys}
                            className="flex items-center justify-between gap-2 rounded-xl border border-slate-200/80 dark:border-white/[0.08] bg-slate-50/65 dark:bg-white/[0.025] px-3 py-2 text-xs"
                          >
                            <span className="text-slate-600 dark:text-slate-300">
                              {tr(s.label)}
                            </span>
                            <kbd
                              data-no-i18n="true"
                              className="shrink-0 rounded-lg border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.07] px-2 py-0.5 font-mono text-[11px] font-bold text-slate-700 dark:text-slate-200 shadow-2xs"
                            >
                              {s.keys}
                            </kbd>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}
                </>
              )}
            </div>
          ) : (
            <AnimatePresence mode="wait" initial={false}>
              <motion.div
                key={activeSection.id}
                initial={{ opacity: 0, y: navDir * 8 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: navDir * -5 }}
                transition={{ duration: 0.16, ease: [0.22, 1, 0.36, 1] }}
                className="space-y-4"
              >
                {/* 章节标题头 */}
                <div className="flex items-center gap-3 pb-1">
                  <div
                    className={`flex h-9 w-9 shrink-0 items-center justify-center rounded-2xl ${activeSection.accentClass}`}
                  >
                    <activeSection.icon className="h-4.5 w-4.5" />
                  </div>
                  <div className="min-w-0">
                    <h4 className="text-sm font-extrabold text-slate-900 dark:text-white">
                      {tr(activeSection.title)}
                    </h4>
                    <p className="text-[11.5px] text-slate-500 dark:text-slate-400">
                      {tr(activeSection.subtitle)}
                    </p>
                  </div>
                </div>

                {/* 快捷键专章优先展示双列键盘速查网格 */}
                {activeSection.id === "shortcuts_faq" && (
                  <div className="space-y-2">
                    <div className="text-xs font-bold text-slate-700 dark:text-slate-200">
                      高频键盘快捷键速查
                    </div>
                    <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
                      {shortcuts.map((s) => (
                        <div
                          key={s.keys}
                          className="flex items-center justify-between gap-2.5 rounded-xl border border-slate-200/80 dark:border-white/[0.08] bg-slate-50/65 dark:bg-white/[0.025] px-3 py-2 text-xs"
                        >
                          <span className="text-slate-600 dark:text-slate-300 leading-snug">
                            {tr(s.label)}
                          </span>
                          <kbd
                            data-no-i18n="true"
                            className="shrink-0 rounded-lg border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.07] px-2 py-0.5 font-mono text-[11px] font-bold text-slate-700 dark:text-slate-200 shadow-2xs"
                          >
                            {s.keys}
                          </kbd>
                        </div>
                      ))}
                    </div>
                  </div>
                )}

                {/* 步骤 / 功能说明卡片组 */}
                <div className="space-y-2.5">
                  {activeSection.id === "shortcuts_faq" && (
                    <div className="pt-1 text-xs font-bold text-slate-700 dark:text-slate-200">
                      常见问题快速排查
                    </div>
                  )}
                  {activeSection.cards.map((card, idx) =>
                    renderGuideCard(card, `${activeSection.id}-${idx}`),
                  )}
                </div>
              </motion.div>
            </AnimatePresence>
          )}
        </div>
      </div>

      {/* 底栏 */}
      <div className="flex items-center justify-between gap-3 border-t border-slate-200/75 dark:border-white/[0.08] bg-slate-50/60 dark:bg-white/[0.02] px-5 py-2.5 text-xs shrink-0">
        <span className="truncate text-[11px] text-slate-400">
          {`提示：任何时候按 ${modCombo("K")} 都可唤醒全局命令面板直接搜索任意功能或历史邮件`}
        </span>
        <button
          type="button"
          onClick={onClose}
          className="shrink-0 rounded-xl bg-slate-200/80 dark:bg-white/10 px-4 py-1.5 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-300/70 dark:hover:bg-white/15 transition cursor-pointer"
        >
          我知道了
        </button>
      </div>
    </ModalShell>
  );
};
