import React, { useState } from "react";
import { motion } from "framer-motion";
import {
  Activity,
  AlertTriangle,
  ArrowUpRight,
  Bolt,
  CheckCircle2,
  FileUp,
  Filter,
  Globe,
  Mail,
  MailPlus,
  RefreshCw,
  Send,
  Star,
  Trash2,
  TrendingUp,
  Users,
} from "lucide-react";
import {
  classifyFolderKind,
  isCfTempMailAccount,
  isReadOnlyVirtualAccount,
  QUICK_ACTION_OPTIONS,
  STATUS_COLORS,
  STATUS_LABELS,
  type AccountStatus,
  type DashboardOverview,
  type EmailAccount,
  type EnterpriseSettings,
  type MailMessageSummary,
} from "../types";
import {
  ActionLinkChip,
  AnimatedNumber,
  AvatarBadge,
  CopyChip,
  SpotlightCard,
  SPRING_SMOOTH,
} from "./UiPrimitives";
import {
  formatFullLocalTime,
  formatHourlyBucketLocal,
  formatSmartLocalTime,
} from "../timeFormat";
import { tr, tryTranslateUi, useLocale } from "../i18n/core";

function buildSmoothBezierPath(coords: Array<{ x: number; y: number }>): string {
  if (coords.length === 0) return "";
  if (coords.length === 1) {
    return `M ${coords[0].x.toFixed(1)} ${coords[0].y.toFixed(1)}`;
  }
  let d = `M ${coords[0].x.toFixed(1)} ${coords[0].y.toFixed(1)}`;
  for (let i = 0; i < coords.length - 1; i++) {
    const p0 = coords[i];
    const p1 = coords[i + 1];
    const dx = (p1.x - p0.x) * 0.42;
    d += ` C ${(p0.x + dx).toFixed(1)} ${p0.y.toFixed(1)}, ${(p1.x - dx).toFixed(1)} ${p1.y.toFixed(1)}, ${p1.x.toFixed(1)} ${p1.y.toFixed(1)}`;
  }
  return d;
}

interface DashboardTabProps {
  isActive?: boolean;
  overview: DashboardOverview | null;
  accounts?: EmailAccount[];
  settings: EnterpriseSettings;
  onRefresh: () => void;
  onToggleGlobalProxy: () => void;
  onQuickAction: (actionId: string) => void;
  onRetryAbnormal?: () => void;
  onOpenRecentMessage: (msg: MailMessageSummary) => void;
  onExternalLink?: (url: string) => void;
  onToast?: (msg: string) => void;
}

const containerVariants = {
  idle: {
    transition: { staggerChildren: 0.02 },
  },
  show: {
    transition: { staggerChildren: 0.032, delayChildren: 0.02 },
  },
};

const itemVariants = {
  idle: {
    opacity: 0.88,
    y: -10,
    scale: 0.992,
    transition: { duration: 0.16, ease: [0.32, 0, 0.67, 0] as const },
  },
  show: {
    opacity: 1,
    y: 0,
    scale: 1,
    transition: {
      type: "spring" as const,
      stiffness: 360,
      damping: 30,
      mass: 0.82,
    },
  },
};

export const DashboardTab: React.FC<DashboardTabProps> = React.memo(({
  isActive = true,
  overview,
  accounts = [],
  settings,
  onRefresh,
  onToggleGlobalProxy,
  onQuickAction,
  onRetryAbnormal,
  onOpenRecentMessage,
  onExternalLink,
  onToast,
}) => {
  useLocale();
  const [hoveredSlice, setHoveredSlice] = useState<{
    matchStatuses: string[];
    rowKey: string;
    label: string;
    count: number;
    pct: string;
  } | null>(null);
  const [hoveredPointIdx, setHoveredPointIdx] = useState<number | null>(null);
  const [spinning, setSpinning] = useState(false);

  const totalAccounts = overview?.totalAccounts ?? 0;
  const totalMessages = overview?.totalMessages ?? 0;
  const abnormalAccounts = overview?.abnormalAccounts ?? 0;
  const enabledProxies = overview?.enabledProxies ?? 0;
  const recentMessages = overview?.recentMessages ?? [];

  const quickActionIds =
    settings.dashboardQuickActions.length === 4
      ? settings.dashboardQuickActions
      : ["accounts", "fetch", "add_account", "content_filter"];

  const actionStyle = (id: string) => {
    switch (id) {
      case "accounts":
        return {
          icon: <Users className="h-4 w-4 text-white" />,
          bg: "from-blue-500 to-indigo-600",
        };
      case "fetch":
        return {
          icon: <Bolt className="h-4 w-4 text-white" />,
          bg: "from-emerald-500 to-teal-600",
        };
      case "add_account":
        return {
          icon: <MailPlus className="h-4 w-4 text-white" />,
          bg: "from-sky-500 to-blue-600",
        };
      case "content_filter":
        return {
          icon: <Filter className="h-4 w-4 text-white" />,
          bg: "from-amber-500 to-orange-500",
        };
      case "alive_check":
        return {
          icon: <Activity className="h-4 w-4 text-white" />,
          bg: "from-emerald-500 to-cyan-600",
        };
      case "unread_messages":
        return {
          icon: <Mail className="h-4 w-4 text-white" />,
          bg: "from-indigo-500 to-blue-600",
        };
      case "starred_messages":
        return {
          icon: <Star className="h-4 w-4 text-white" />,
          bg: "from-amber-400 to-orange-500",
        };
      case "sent_messages":
        return {
          icon: <Send className="h-4 w-4 text-white" />,
          bg: "from-cyan-500 to-sky-600",
        };
      case "junk_messages":
        return {
          icon: <Trash2 className="h-4 w-4 text-white" />,
          bg: "from-purple-500 to-fuchsia-600",
        };
      case "abnormal_accounts":
      default:
        return {
          icon: <AlertTriangle className="h-4 w-4 text-white" />,
          bg: "from-rose-500 to-red-600",
        };
    }
  };

  // 构建环形图切片
  const statusEntries = Object.entries(overview?.statusCounts ?? {}).filter(
    ([, c]) => c > 0,
  );
  const sumStatus = statusEntries.reduce((acc, [, c]) => acc + c, 0);
  let cumulative = 0;
  const r = 54;
  const circ = 2 * Math.PI * r;
  const donutSegments = statusEntries.map(([st, count]) => {
    const frac = sumStatus > 0 ? count / sumStatus : 0;
    const dash = Math.max(0, frac * circ - (statusEntries.length > 1 ? 2 : 0));
    const offset = -cumulative * circ;
    cumulative += frac;
    const color = STATUS_COLORS[st as AccountStatus]?.dot ?? "#64748b";
    return {
      st,
      label: STATUS_LABELS[st as AccountStatus] ?? st,
      count,
      pct: `${Math.round(frac * 100)}%`,
      dash,
      offset,
      color,
    };
  });

  const mapStatusToWorkspaceAction = (st: string): string => {
    if (st === "success") return "status:success";
    if (st === "auth_failed") return "status:auth_failed";
    if (st === "blocked" || st === "rate_limited") return "status:blocked_rate";
    if (
      st === "timeout" ||
      st === "network_error" ||
      st === "config_error" ||
      st === "unknown_error"
    ) {
      return "status:net_timeout";
    }
    if (st === "connecting") return "status:connecting";
    if (st === "disconnected" || st === "cancelled") {
      return "status:disconnected";
    }
    return "status:abnormal";
  };

  // 构建状态分布展示行（即使所有账号均为单一健康状态，也保持 3 行结构化进度条呈现，避免右侧大面积留白）
  const statusCountsMap = overview?.statusCounts ?? {};
  const healthyCnt = statusCountsMap.success ?? 0;
  const disconnectedCnt = statusCountsMap.disconnected ?? 0;
  const connectingCnt = statusCountsMap.connecting ?? 0;
  const idlePendingCnt = disconnectedCnt + connectingCnt;
  const pendingAction =
    disconnectedCnt > 0
      ? "status:disconnected"
      : connectingCnt > 0
        ? "status:connecting"
        : "status:disconnected";
  const abnormalSegments = donutSegments.filter(
    (s) => s.st !== "success" && s.st !== "disconnected" && s.st !== "connecting",
  );
  const statusProgressRows: Array<{
    key: string;
    label: string;
    count: number;
    frac: number;
    pct: string;
    color: string;
    quickAction?: string;
    hoverTarget?: {
      matchStatuses: string[];
      rowKey: string;
      label: string;
      count: number;
      pct: string;
    };
  }> = [
    {
      key: "healthy",
      label: STATUS_LABELS.success ?? "正常",
      count: healthyCnt,
      frac: sumStatus > 0 ? healthyCnt / sumStatus : 0,
      pct: `${sumStatus > 0 ? Math.round((healthyCnt / sumStatus) * 100) : 0}%`,
      color: STATUS_COLORS.success?.dot ?? "#10b981",
      quickAction: healthyCnt > 0 ? "status:success" : undefined,
      hoverTarget:
        healthyCnt > 0
          ? {
              matchStatuses: ["success"],
              rowKey: "healthy",
              label: STATUS_LABELS.success ?? "正常",
              count: healthyCnt,
              pct: `${Math.round((healthyCnt / sumStatus) * 100)}%`,
            }
          : undefined,
    },
    ...(abnormalSegments.length > 0
      ? abnormalSegments.map((seg) => ({
          key: seg.st,
          label: seg.label,
          count: seg.count,
          frac: sumStatus > 0 ? seg.count / sumStatus : 0,
          pct: seg.pct,
          color: seg.color,
          quickAction: mapStatusToWorkspaceAction(seg.st),
          hoverTarget: {
            matchStatuses: [seg.st],
            rowKey: seg.st,
            label: seg.label,
            count: seg.count,
            pct: seg.pct,
          },
        }))
      : [
          {
            key: "abnormal-zero",
            label: "异常待处理",
            count: 0,
            frac: 0,
            pct: "0%",
            color: "#f59e0b",
          },
        ]),
    {
      key: "pending",
      label: "未连接 / 待检",
      count: idlePendingCnt,
      frac: sumStatus > 0 ? idlePendingCnt / sumStatus : 0,
      pct: `${sumStatus > 0 ? Math.round((idlePendingCnt / sumStatus) * 100) : 0}%`,
      color: STATUS_COLORS.disconnected?.dot ?? "#94a3b8",
      quickAction: idlePendingCnt > 0 ? pendingAction : undefined,
      hoverTarget:
        idlePendingCnt > 0
          ? {
              matchStatuses: ["disconnected", "connecting"],
              rowKey: "pending",
              label: "未连接 / 待检",
              count: idlePendingCnt,
              pct: `${Math.round((idlePendingCnt / sumStatus) * 100)}%`,
            }
          : undefined,
    },
  ];

  // 统计账号鉴权构成与主流服务商分布（排除免密虚拟别名/临时邮，避免误计入密码直连账号）
  const oauthAccountCount = accounts.filter(
    (a) =>
      !isReadOnlyVirtualAccount(a) &&
      (Boolean(a.hasOauth) || Boolean(a.refreshToken?.trim())),
  ).length;
  const hmeAliasCount = accounts.filter((a) =>
    isReadOnlyVirtualAccount(a),
  ).length;
  const passwordAccountCount = Math.max(
    0,
    accounts.length - oauthAccountCount - hmeAliasCount,
  );
  const idleWatchCount = accounts.filter((a) => a.realtimeIdle).length;
  const providerTopSummary = (() => {
    const counts = new Map<string, number>();
    for (const acc of accounts) {
      if (isCfTempMailAccount(acc)) {
        counts.set("CF 临时邮", (counts.get("CF 临时邮") ?? 0) + 1);
        continue;
      }
      const raw = (acc.provider || "Custom").trim();
      const label =
        raw.toLowerCase() === "outlook" || raw.toLowerCase() === "microsoft"
          ? "Outlook"
          : raw.toLowerCase() === "gmail"
            ? "Gmail"
            : raw.toLowerCase() === "icloud"
              ? "iCloud"
              : raw.charAt(0).toUpperCase() + raw.slice(1);
      counts.set(label, (counts.get(label) ?? 0) + 1);
    }
    return Array.from(counts.entries())
      .sort((a, b) => b[1] - a[1])
      .slice(0, 3);
  })();

  // 构建平滑面积趋势图路径（当仅有 1 个活跃小时点时自动合成平滑脉冲山峰基线，避免孤点悬空）
  const points = overview?.messagesPerHour ?? [];
  const maxHrCount = Math.max(1, ...points.map((p) => p.count));
  const chartW = 540;
  const chartH = 160;
  const leftPad = 32;
  const rightPad = 16;
  const topPad = 28;
  const bottomPad = 24;
  const baselineY = chartH - bottomPad;
  const plotW = chartW - leftPad - rightPad;
  const plotH = baselineY - topPad;
  const polyCoords = points.map((pt, idx) => {
    const x =
      points.length <= 1
        ? leftPad + plotW / 2
        : leftPad + (idx / (points.length - 1)) * plotW;
    const y = baselineY - (pt.count / maxHrCount) * plotH;
    return { x, y, pt };
  });

  const linePath =
    polyCoords.length === 1
      ? buildSmoothBezierPath([
          { x: leftPad, y: baselineY },
          { x: polyCoords[0].x, y: polyCoords[0].y },
          { x: chartW - rightPad, y: baselineY },
        ])
      : buildSmoothBezierPath(polyCoords);
  const areaPath =
    polyCoords.length === 1
      ? `${linePath} L ${(chartW - rightPad).toFixed(1)} ${baselineY} L ${leftPad.toFixed(1)} ${baselineY} Z`
      : polyCoords.length > 1
        ? `${linePath} L ${polyCoords[polyCoords.length - 1].x.toFixed(1)} ${baselineY} L ${polyCoords[0].x.toFixed(1)} ${baselineY} Z`
        : "";
  const latestCoord =
    polyCoords.length > 0 ? polyCoords[polyCoords.length - 1] : null;
  const xTickIndices = (() => {
    const n = polyCoords.length;
    if (n <= 0) return new Set<number>();
    if (n <= 4) return new Set(polyCoords.map((_, i) => i));
    return new Set([
      0,
      Math.round((n - 1) / 3),
      Math.round(((n - 1) * 2) / 3),
      n - 1,
    ]);
  })();
  const unreadMessages = overview?.unreadMessages ?? 0;
  const starredMessages = overview?.starredMessages ?? 0;
  const junkMessages = overview?.specialFolderMessages ?? 0;
  const sentMessages = overview?.sentMessages ?? 0;
  const outboundSentOk = overview?.outboundSentOk ?? 0;
  const outboundSentFailed = overview?.outboundSentFailed ?? 0;

  return (
    <motion.div
      variants={containerVariants}
      initial={false}
      animate={isActive ? "show" : "idle"}
      className="md-ambient-bg h-full overflow-y-auto p-6 space-y-5"
    >
      {/* 顶部欢迎与实时健康胶囊 */}
      <motion.div
        variants={itemVariants}
        className="flex flex-wrap items-center justify-between gap-3"
      >
        <div className="flex items-center gap-3.5">
          <div>
            <h2 className="text-lg font-extrabold tracking-tight text-slate-900 dark:text-white">
              工作台总览
            </h2>
            <p className="text-xs text-slate-500 dark:text-slate-400">
              实时监控多邮箱连接健康度、收件脉冲与自动化流转
            </p>
          </div>
          {abnormalAccounts > 0 ? (
            <motion.button
              whileHover={{ scale: 1.03 }}
              whileTap={{ scale: 0.96 }}
              onClick={() => onQuickAction("abnormal_accounts")}
              className="inline-flex items-center gap-1.5 rounded-full border border-red-500/25 bg-red-500/12 px-3 py-1 text-xs font-semibold text-red-600 dark:text-red-400 cursor-pointer"
            >
              <AlertTriangle className="h-3.5 w-3.5" />
              {abnormalAccounts} 个账号需关注
            </motion.button>
          ) : (
            <span className="inline-flex items-center gap-1.5 rounded-full border border-emerald-500/20 bg-emerald-500/10 px-3 py-1 text-xs font-semibold text-emerald-700 dark:text-emerald-400">
              <CheckCircle2 className="h-3.5 w-3.5" />
              全部账号运行平稳
            </span>
          )}
        </div>

        <motion.button
          whileTap={{ scale: 0.95 }}
          onClick={() => {
            setSpinning(true);
            onRefresh();
            setTimeout(() => setSpinning(false), 500);
          }}
          className="md-card md-hover-accent-border inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-semibold text-slate-700 dark:text-slate-200 transition cursor-pointer"
        >
          <RefreshCw
            className={`md-text-accent h-3.5 w-3.5 transition-transform duration-500 ${
              spinning ? "rotate-180" : ""
            }`}
          />
          刷新统计
        </motion.button>
      </motion.div>

      {/* 5 张 Bento 核心指标追光卡片（紧凑自适应网格：标准/舒适字号下稳定保持一排 5 列对称） */}
      <motion.div
        variants={itemVariants}
        className="grid gap-3 [grid-template-columns:repeat(auto-fit,minmax(11.2rem,1fr))]"
      >
        <motion.div whileHover={{ y: -2 }} transition={SPRING_SMOOTH}>
          <SpotlightCard
            onClick={() => onQuickAction("accounts")}
            className="group rounded-2xl p-3.5 flex items-center gap-3 cursor-pointer hover:border-blue-400/50 transition h-full"
          >
            <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-gradient-to-br from-blue-500/15 to-indigo-500/15 md-text-accent border border-blue-500/15">
              <Users className="h-5 w-5" />
            </div>
            <div className="min-w-0 flex-1">
              <div className="md-fs-md font-medium text-slate-500 dark:text-slate-400">
                管理邮箱总数
              </div>
              <div className="mt-0.5 text-2xl font-extrabold tracking-tight text-slate-900 dark:text-white">
                <AnimatedNumber value={totalAccounts} />
              </div>
              <div className="md-fs-sm mt-0.5 text-emerald-600 dark:text-emerald-400 font-medium truncate">
                健康在线 {(overview?.healthyAccounts ?? 0).toLocaleString()} 个
              </div>
            </div>
          </SpotlightCard>
        </motion.div>

        <motion.div whileHover={{ y: -2 }} transition={SPRING_SMOOTH}>
          <SpotlightCard
            onClick={() => onQuickAction("accounts")}
            className="rounded-2xl p-3.5 flex items-center gap-3 cursor-pointer hover:border-emerald-400/50 transition h-full"
          >
            <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-gradient-to-br from-emerald-500/15 to-teal-500/15 text-emerald-600 dark:text-emerald-400 border border-emerald-500/15">
              <Mail className="h-5 w-5" />
            </div>
            <div className="min-w-0 flex-1">
              <div className="md-fs-md font-medium text-slate-500 dark:text-slate-400">
                本地归档邮件
              </div>
              <div className="mt-0.5 text-2xl font-extrabold tracking-tight text-slate-900 dark:text-white">
                <AnimatedNumber value={totalMessages} />
              </div>
              <div className="md-fs-sm mt-1 text-slate-500 dark:text-slate-400 flex flex-wrap items-center gap-1">
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    onQuickAction("unread_messages");
                  }}
                  title="点击直达查看全部未读邮件"
                  className="rounded-md bg-blue-500/8 hover:bg-blue-500/18 px-1.5 py-0.5 transition cursor-pointer"
                >
                  未读 <span className="md-text-accent font-bold">{unreadMessages}</span>
                </button>
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    onQuickAction("junk_messages");
                  }}
                  title="点击直达查看垃圾箱归档邮件"
                  className="rounded-md bg-orange-500/8 hover:bg-orange-500/18 px-1.5 py-0.5 transition cursor-pointer"
                >
                  垃圾箱 <span className="text-orange-500 font-bold">{junkMessages}</span>
                </button>
                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation();
                    onQuickAction("starred_messages");
                  }}
                  title="点击直达查看星标收藏邮件"
                  className="rounded-md bg-amber-500/8 hover:bg-amber-500/18 px-1.5 py-0.5 transition cursor-pointer"
                >
                  ★ <span className="text-amber-500 font-bold">{starredMessages}</span>
                </button>
              </div>
            </div>
          </SpotlightCard>
        </motion.div>

        <motion.div whileHover={{ y: -2 }} transition={SPRING_SMOOTH}>
          <SpotlightCard
            onClick={() => onQuickAction("sent_messages")}
            className="rounded-2xl p-3.5 flex items-center gap-3 cursor-pointer hover:border-cyan-400/50 transition h-full"
          >
            <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-gradient-to-br from-cyan-500/15 to-sky-500/15 text-cyan-600 dark:text-cyan-400 border border-cyan-500/15">
              <Send className="h-4.5 w-4.5" />
            </div>
            <div className="min-w-0 flex-1">
              <div className="md-fs-md font-medium text-slate-500 dark:text-slate-400">
                发件与已发归档
              </div>
              <div className="mt-0.5 text-2xl font-extrabold tracking-tight text-slate-900 dark:text-white">
                <AnimatedNumber value={sentMessages} />
              </div>
              <div className="md-fs-sm mt-0.5 text-slate-500 dark:text-slate-400 flex flex-wrap items-center gap-x-1.5 gap-y-0.5">
                <span>
                  本机成功{" "}
                  <span className="text-emerald-600 dark:text-emerald-400 font-semibold">
                    {outboundSentOk}
                  </span>
                </span>
                <span>·</span>
                <span>
                  失败{" "}
                  <span className="text-rose-500 font-semibold">
                    {outboundSentFailed}
                  </span>
                </span>
              </div>
            </div>
          </SpotlightCard>
        </motion.div>

        <motion.div whileHover={{ y: -2 }} transition={SPRING_SMOOTH}>
          <SpotlightCard className="rounded-2xl p-3.5 flex items-center gap-2.5 h-full">
            <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-gradient-to-br from-amber-500/15 to-rose-500/15 text-amber-600 dark:text-amber-400 border border-amber-500/15">
              <AlertTriangle className="h-5 w-5" />
            </div>
            <div className="min-w-0 flex-1">
              <div className="md-fs-md font-medium text-slate-500 dark:text-slate-400">
                异常状态账号
              </div>
              <div className="mt-0.5 text-2xl font-extrabold tracking-tight text-slate-900 dark:text-white">
                <AnimatedNumber value={abnormalAccounts} />
              </div>
              <div className="md-fs-sm mt-0.5 text-slate-400 truncate">
                鉴权 / 超时 / 限流
              </div>
            </div>
            <div className="flex flex-col gap-1 shrink-0">
              {abnormalAccounts > 0 && onRetryAbnormal ? (
                <motion.button
                  whileTap={{ scale: 0.94 }}
                  onClick={onRetryAbnormal}
                  title="仅针对异常账号单独重新执行并发取件"
                  className="rounded-xl bg-amber-500 px-2.5 py-1 text-xs font-bold text-white hover:bg-amber-600 transition cursor-pointer whitespace-nowrap shadow-2xs"
                >
                  重试
                </motion.button>
              ) : (
                <motion.button
                  whileTap={{ scale: 0.94 }}
                  onClick={() => onQuickAction("alive_check")}
                  title="打开批量极速测活筛号工作台"
                  className="rounded-xl bg-emerald-500/15 px-2.5 py-1 text-xs font-bold text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/25 transition cursor-pointer whitespace-nowrap"
                >
                  测活
                </motion.button>
              )}
              <motion.button
                whileTap={{ scale: 0.94 }}
                onClick={() => onQuickAction("abnormal_accounts")}
                className="rounded-xl bg-amber-500/15 px-2.5 py-1 text-xs font-bold text-amber-700 dark:text-amber-300 hover:bg-amber-500/25 transition cursor-pointer whitespace-nowrap"
              >
                定位
              </motion.button>
            </div>
          </SpotlightCard>
        </motion.div>

        <motion.div whileHover={{ y: -2 }} transition={SPRING_SMOOTH}>
          <SpotlightCard className="rounded-2xl p-3.5 flex items-center gap-2.5 h-full">
            <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-gradient-to-br from-purple-500/15 to-indigo-500/15 text-purple-600 dark:text-purple-400 border border-purple-500/15">
              <Globe className="h-5 w-5" />
            </div>
            <div className="min-w-0 flex-1">
              <div className="md-fs-md font-medium text-slate-500 dark:text-slate-400">
                可用代理节点
              </div>
              <div className="mt-0.5 text-2xl font-extrabold tracking-tight text-slate-900 dark:text-white">
                <AnimatedNumber value={enabledProxies} />
              </div>
              <div className="md-fs-sm mt-0.5 text-slate-400 truncate">
                全局轮询：{settings.proxyFetchEnabled ? "运行中" : "未开启"}
              </div>
            </div>
            <motion.button
              whileTap={{ scale: 0.94 }}
              onClick={onToggleGlobalProxy}
              className={`shrink-0 rounded-xl px-2.5 py-1.5 text-xs font-bold transition cursor-pointer whitespace-nowrap ${
                settings.proxyFetchEnabled
                  ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/25"
                  : "bg-slate-200/70 dark:bg-white/10 text-slate-700 dark:text-slate-300 hover:bg-slate-300/70 dark:hover:bg-white/12"
              }`}
            >
              {settings.proxyFetchEnabled ? "关闭" : "开启"}
            </motion.button>
          </SpotlightCard>
        </motion.div>
      </motion.div>

      {/* 中排：Bento 快捷动作矩阵 + Spark 风格最近邮件流 */}
      <motion.div
        variants={itemVariants}
        className="grid grid-cols-1 lg:grid-cols-12 gap-4"
      >
        <SpotlightCard className="lg:col-span-5 rounded-2xl p-5 flex flex-col justify-between">
          <div className="mb-3.5 flex items-center justify-between gap-2">
            <span className="text-sm font-bold text-slate-900 dark:text-white">
              快捷指令
            </span>
            <span className="md-fs-sm text-slate-400">可在设置中编排</span>
          </div>
          <div className="grid grid-cols-2 gap-3 flex-1">
            {quickActionIds.map((aid) => {
              const def =
                QUICK_ACTION_OPTIONS.find((o) => o.id === aid) ??
                QUICK_ACTION_OPTIONS[0];
              const st = actionStyle(def.id);
              return (
                <motion.button
                  key={def.id}
                  whileHover={{ y: -2 }}
                  whileTap={{ scale: 0.97 }}
                  onClick={() => onQuickAction(def.id)}
                  className="md-hover-accent-border group relative flex flex-col justify-between rounded-xl border border-slate-200/70 dark:border-white/[0.07] bg-slate-50/70 dark:bg-white/[0.025] p-3.5 text-left hover:bg-white dark:hover:bg-white/[0.05] transition cursor-pointer"
                >
                  <div className="flex items-center justify-between">
                    <div
                      className={`flex h-8 w-8 items-center justify-center rounded-lg bg-gradient-to-br ${st.bg} shadow-xs`}
                    >
                      {st.icon}
                    </div>
                    <ArrowUpRight className="h-4 w-4 text-slate-300 dark:text-slate-600 group-hover:translate-x-0.5 group-hover:-translate-y-0.5 group-hover:text-[var(--md-accent)] transition-transform" />
                  </div>
                  <div className="mt-3">
                    <div className="text-xs font-bold text-slate-900 dark:text-white">
                      {def.label}
                    </div>
                    <div className="md-fs-sm mt-0.5 text-slate-500 dark:text-slate-400 line-clamp-2">
                      {def.description}
                    </div>
                  </div>
                </motion.button>
              );
            })}
          </div>
        </SpotlightCard>

        <SpotlightCard className="lg:col-span-7 rounded-2xl p-5 flex flex-col min-w-0">
          <div className="mb-3 flex items-center justify-between gap-2">
            <span className="text-sm font-bold text-slate-900 dark:text-white">
              最新到达邮件
            </span>
            <span className="md-fs-sm text-slate-400">
              点击直接打开隔离阅读器
            </span>
          </div>

          {recentMessages.length === 0 ? (
            totalAccounts === 0 ? (
              <div className="flex flex-1 flex-col items-center justify-center py-9 text-xs text-slate-400 gap-2.5">
                <MailPlus className="h-6 w-6 opacity-35" />
                <span>添加或批量导入邮箱账号</span>
                <div className="flex flex-wrap items-center justify-center gap-2 pt-0.5">
                  <motion.button
                    type="button"
                    whileTap={{ scale: 0.96 }}
                    onClick={() => onQuickAction("add_account")}
                    className="md-accent-gradient inline-flex items-center gap-1.5 rounded-full px-3.5 py-1.5 text-xs font-semibold text-white shadow-2xs transition hover:opacity-92 cursor-pointer"
                  >
                    <MailPlus className="h-3.5 w-3.5 shrink-0" />
                    <span>添加邮箱</span>
                  </motion.button>
                  <motion.button
                    type="button"
                    whileTap={{ scale: 0.96 }}
                    onClick={() => onQuickAction("import_paste")}
                    className="md-hover-accent-border inline-flex items-center gap-1.5 rounded-full border border-slate-200/85 dark:border-white/12 bg-white/90 dark:bg-white/[0.045] px-3.5 py-1.5 text-xs font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-white/[0.08] transition cursor-pointer"
                  >
                    <FileUp className="h-3.5 w-3.5 shrink-0 text-indigo-500" />
                    <span>批量导入</span>
                  </motion.button>
                </div>
              </div>
            ) : (
              <div className="flex flex-1 flex-col items-center justify-center py-9 text-xs text-slate-400 gap-2.5">
                <Mail className="h-6 w-6 opacity-35" />
                <span>暂无本地邮件，点击上方“并发取件”开始同步</span>
                <motion.button
                  type="button"
                  whileTap={{ scale: 0.96 }}
                  onClick={() => onQuickAction("fetch")}
                  className="md-active-pill md-text-accent inline-flex items-center gap-1.5 rounded-full border px-3.5 py-1.5 text-xs font-bold hover:opacity-88 transition cursor-pointer"
                >
                  <Bolt className="h-3.5 w-3.5 shrink-0" />
                  <span>并发取件</span>
                </motion.button>
              </div>
            )
          ) : (
            <div className="space-y-1">
              {recentMessages.map((msg) => (
                <motion.div
                  key={msg.messageId}
                  whileHover={{ x: 3 }}
                  transition={SPRING_SMOOTH}
                  onClick={() => onOpenRecentMessage(msg)}
                  className="flex items-center justify-between gap-3 rounded-xl px-2.5 py-2 hover:bg-slate-100/80 dark:hover:bg-white/[0.04] cursor-pointer transition"
                >
                  <AvatarBadge
                    data-no-i18n="true"
                    seed={msg.sender || msg.accountEmail}
                    label={msg.senderName || msg.sender}
                    sizeClass="h-8 w-8 text-xs"
                  />
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1.5">
                      {!msg.isRead && (
                        <span className="md-dot-accent h-1.5 w-1.5 shrink-0 rounded-full" />
                      )}
                      {msg.subject ? (
                        <div
                          data-no-i18n="true"
                          className={`truncate text-xs ${
                            !msg.isRead
                              ? "font-bold text-slate-950 dark:text-white"
                              : "font-medium text-slate-700 dark:text-slate-200"
                          }`}
                        >
                          {msg.subject}
                        </div>
                      ) : (
                        <div
                          className={`truncate text-xs ${
                            !msg.isRead
                              ? "font-bold text-slate-950 dark:text-white"
                              : "font-medium text-slate-700 dark:text-slate-200"
                          }`}
                        >
                          （无主题）
                        </div>
                      )}
                    </div>
                    <div
                      data-no-i18n="true"
                      title={
                        msg.senderDisplay
                          ? `${msg.accountEmail} · ${msg.senderDisplay}`
                          : msg.accountEmail
                      }
                      className="md-fs-sm truncate text-slate-500 dark:text-slate-400"
                    >
                      <span
                        data-no-i18n="true"
                        className="font-medium text-slate-600 dark:text-slate-300"
                      >
                        {msg.accountEmail}
                      </span>{" "}
                      ·{" "}
                      {msg.senderName?.trim() ||
                      msg.sender?.trim() ||
                      msg.senderDisplay ? (
                        <span data-no-i18n="true">
                          {msg.senderName?.trim() ||
                            msg.sender?.trim() ||
                            msg.senderDisplay}
                        </span>
                      ) : (
                        <span>{tr("未知发件人")}</span>
                      )}
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center gap-2 whitespace-nowrap">
                    {classifyFolderKind(msg.folder) === "junk" && (
                      <span className="md-fs-xs rounded bg-amber-500/15 px-1.5 py-0.5 font-bold text-amber-600 dark:text-amber-300">
                        垃圾箱
                      </span>
                    )}
                    {classifyFolderKind(msg.folder) === "sent" && (
                      <span className="md-fs-xs rounded bg-cyan-500/15 px-1.5 py-0.5 font-bold text-cyan-700 dark:text-cyan-300">
                        已发送
                      </span>
                    )}
                    {msg.matchedValues.length > 0 && (
                      <CopyChip
                        compact
                        value={msg.matchedValues[0]}
                        onCopied={(v) => onToast?.(`已复制验证码 ${v}`)}
                      />
                    )}
                    {(msg.actionLinks?.length ?? 0) > 0 && (
                      <ActionLinkChip
                        compact
                        url={msg.actionLinks![0]}
                        onCopied={() => onToast?.("验证链接已复制")}
                        onOpenExternal={onExternalLink}
                      />
                    )}
                    <span
                      title={formatFullLocalTime(
                        msg.receivedAt || msg.createdAt,
                      )}
                      className="md-fs-xs tabular-nums text-slate-400"
                    >
                      {formatSmartLocalTime(msg.receivedAt || msg.createdAt)}
                    </span>
                  </div>
                </motion.div>
              ))}
            </div>
          )}
        </SpotlightCard>
      </motion.div>

      {/* 下排：交互式动态环形图 + 三次贝塞尔脉冲趋势曲线 */}
      <motion.div
        variants={itemVariants}
        className="grid grid-cols-1 lg:grid-cols-2 gap-4"
      >
        <SpotlightCard className="rounded-2xl p-5">
          <div className="mb-3 flex items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <Activity className="md-text-accent h-4 w-4 shrink-0" />
              <span className="text-sm font-bold text-slate-900 dark:text-white">
                账号连接状态分布
              </span>
            </div>
            <span className="md-fs-sm text-slate-400">悬停扇区查看占比</span>
          </div>

          {sumStatus === 0 ? (
            <div className="flex h-44 items-center justify-center text-xs text-slate-400">
              添加或导入邮箱账号后自动生成可视化分布
            </div>
          ) : (
            <div className="flex flex-col sm:flex-row items-center gap-6 py-1">
              <svg
                viewBox="0 0 152 152"
                className="h-[10rem] w-[10rem] shrink-0"
              >
                <circle
                  cx="76"
                  cy="76"
                  r={r}
                  fill="none"
                  stroke="currentColor"
                  className="text-slate-100 dark:text-slate-800/80"
                  strokeWidth="15"
                />
                {donutSegments.map((seg) => {
                  const isHov = Boolean(
                    hoveredSlice?.matchStatuses.includes(seg.st),
                  );
                  const segRowKey =
                    seg.st === "success"
                      ? "healthy"
                      : seg.st === "disconnected" || seg.st === "connecting"
                        ? "pending"
                        : seg.st;
                  return (
                    <motion.circle
                      key={seg.st}
                      cx="76"
                      cy="76"
                      r={r}
                      fill="none"
                      stroke={seg.color}
                      strokeLinecap="butt"
                      initial={{ strokeDasharray: `0 ${circ}` }}
                      animate={{
                        strokeDasharray: `${seg.dash} ${circ}`,
                        strokeWidth: isHov ? 19 : 15,
                      }}
                      transition={{ duration: 0.65, ease: "easeOut" }}
                      strokeDashoffset={seg.offset}
                      transform="rotate(-90 76 76)"
                      className="cursor-pointer"
                      onClick={() =>
                        onQuickAction(mapStatusToWorkspaceAction(seg.st))
                      }
                      onMouseEnter={() =>
                        setHoveredSlice({
                          matchStatuses: [seg.st],
                          rowKey: segRowKey,
                          label: seg.label,
                          count: seg.count,
                          pct: seg.pct,
                        })
                      }
                      onMouseLeave={() => setHoveredSlice(null)}
                    />
                  );
                })}
                <text
                  x="76"
                  y="72"
                  textAnchor="middle"
                  fontSize="18"
                  className="fill-slate-900 dark:fill-white font-extrabold"
                >
                  {hoveredSlice ? hoveredSlice.pct : sumStatus}
                </text>
                <text
                  x="76"
                  y="90"
                  textAnchor="middle"
                  fontSize="10.5"
                  className="fill-slate-400 font-medium"
                >
                  {hoveredSlice
                    ? `${tr(hoveredSlice.label)} (${hoveredSlice.count})`
                    : "账号总计"}
                </text>
              </svg>

              <div className="flex-1 w-full min-w-0 space-y-2.5">
                <div className="space-y-2">
                  {statusProgressRows.map((row) => {
                    const isRowHov = hoveredSlice?.rowKey === row.key;
                    return (
                      <div
                        key={row.key}
                        onClick={() =>
                          row.quickAction && onQuickAction(row.quickAction)
                        }
                        onMouseEnter={() =>
                          row.hoverTarget && setHoveredSlice(row.hoverTarget)
                        }
                        onMouseLeave={() => setHoveredSlice(null)}
                        className={`rounded-xl px-2.5 py-1.5 transition ${
                          row.hoverTarget
                            ? `hover:bg-slate-100/80 dark:hover:bg-white/[0.05] cursor-pointer ${
                                isRowHov
                                  ? "bg-slate-100/80 dark:bg-white/[0.05]"
                                  : ""
                              }`
                            : "opacity-65"
                        }`}
                      >
                      <div className="flex items-center justify-between gap-3 text-xs">
                        <div className="flex items-center gap-2 min-w-0">
                          <span
                            className="inline-block h-2.5 w-2.5 shrink-0 rounded-full"
                            style={{ backgroundColor: row.color }}
                          />
                          <span className="font-medium text-slate-700 dark:text-slate-200 truncate">
                            {row.label}
                          </span>
                        </div>
                        <div className="flex items-center gap-2 tabular-nums shrink-0">
                          <span className="font-bold text-slate-900 dark:text-white">
                            {row.count}
                          </span>
                          <span className="md-fs-xs text-slate-400 min-w-[2.4rem] text-right">
                            {row.pct}
                          </span>
                        </div>
                      </div>
                      <div className="mt-1.5 h-1.5 w-full overflow-hidden rounded-full bg-slate-200/70 dark:bg-white/[0.07]">
                        <motion.div
                          initial={{ width: 0 }}
                          animate={{
                            width: `${Math.max(row.count > 0 ? 4 : 0, Math.round(row.frac * 100))}%`,
                          }}
                          transition={{ duration: 0.55, ease: "easeOut" }}
                          className="h-full rounded-full"
                          style={{ backgroundColor: row.color }}
                        />
                      </div>
                      </div>
                    );
                  })}
                </div>

                {accounts.length > 0 && (
                  <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1 border-t border-slate-200/70 dark:border-white/[0.06] pt-2 px-1 md-fs-xs text-slate-500 dark:text-slate-400">
                    <span>
                      OAuth{" "}
                      <strong className="font-bold text-slate-700 dark:text-slate-200 tabular-nums">
                        {oauthAccountCount}
                      </strong>
                    </span>
                    <span className="text-slate-300 dark:text-slate-600">·</span>
                    <span>
                      密码{" "}
                      <strong className="font-bold text-slate-700 dark:text-slate-200 tabular-nums">
                        {passwordAccountCount}
                      </strong>
                    </span>
                    <span className="text-slate-300 dark:text-slate-600">·</span>
                    <span>
                      实时 IDLE{" "}
                      <strong className="font-bold text-emerald-600 dark:text-emerald-400 tabular-nums">
                        {idleWatchCount}
                      </strong>
                    </span>
                    {providerTopSummary.length > 0 && (
                      <>
                        <span className="text-slate-300 dark:text-slate-600">
                          ·
                        </span>
                        <span data-no-i18n="true" className="truncate">
                          {providerTopSummary
                            .map(([name, cnt]) => `${name} ${cnt}`)
                            .join(" / ")}
                        </span>
                      </>
                    )}
                  </div>
                )}
              </div>
            </div>
          )}
        </SpotlightCard>

        <SpotlightCard className="rounded-2xl p-5">
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <TrendingUp className="h-4 w-4 shrink-0 md-text-accent" />
              <span className="text-sm font-bold text-slate-900 dark:text-white">
                收件吞吐趋势（24 活跃小时）
              </span>
            </div>
            <span className="md-fs-sm text-slate-400">
              {hoveredPointIdx !== null && polyCoords[hoveredPointIdx]
                ? `${formatHourlyBucketLocal(polyCoords[hoveredPointIdx].pt.hour)} · ${polyCoords[hoveredPointIdx].pt.count} 封`
                : `峰值：${maxHrCount} 封/小时`}
            </span>
          </div>

          {points.length === 0 ? (
            <div className="flex h-44 items-center justify-center text-xs text-slate-400">
              收取邮件后自动绘制流量面积曲线
            </div>
          ) : (
            <svg
              viewBox={`0 0 ${chartW} ${chartH}`}
              className="w-full h-44 overflow-visible cursor-crosshair"
              onMouseMove={(e) => {
                if (polyCoords.length === 0) return;
                if (polyCoords.length === 1) {
                  if (hoveredPointIdx !== 0) setHoveredPointIdx(0);
                  return;
                }
                const rect = e.currentTarget.getBoundingClientRect();
                if (rect.width <= 0) return;
                const svgX = ((e.clientX - rect.left) / rect.width) * chartW;
                let nearestIdx = 0;
                let bestDist = Math.abs(polyCoords[0].x - svgX);
                for (let i = 1; i < polyCoords.length; i++) {
                  const d = Math.abs(polyCoords[i].x - svgX);
                  if (d < bestDist) {
                    bestDist = d;
                    nearestIdx = i;
                  }
                }
                if (hoveredPointIdx !== nearestIdx) {
                  setHoveredPointIdx(nearestIdx);
                }
              }}
              onMouseLeave={() => setHoveredPointIdx(null)}
            >
              <defs>
                <linearGradient id="mdAreaGrad" x1="0" y1="0" x2="0" y2="1">
                  <stop
                    offset="0%"
                    stopColor="var(--md-accent)"
                    stopOpacity="0.34"
                  />
                  <stop
                    offset="100%"
                    stopColor="var(--md-accent)"
                    stopOpacity="0.0"
                  />
                </linearGradient>
                <linearGradient id="mdLineGrad" x1="0" y1="0" x2="1" y2="0">
                  <stop offset="0%" stopColor="var(--md-accent)" />
                  <stop offset="100%" stopColor="var(--md-accent-2)" />
                </linearGradient>
              </defs>

              {[0, 0.25, 0.5, 0.75].map((lv) => {
                const gy = topPad + lv * plotH;
                return (
                  <line
                    key={lv}
                    x1={leftPad}
                    y1={gy}
                    x2={chartW - rightPad}
                    y2={gy}
                    stroke="currentColor"
                    strokeDasharray="3 3"
                    className="text-slate-200/70 dark:text-slate-800"
                    strokeWidth="1"
                  />
                );
              })}

              {/* 清晰的底部实线零基线与左侧纵坐标刻度 */}
              <line
                x1={leftPad}
                y1={baselineY}
                x2={chartW - rightPad}
                y2={baselineY}
                stroke="currentColor"
                className="text-slate-300/85 dark:text-slate-700"
                strokeWidth="1.2"
              />
              <text
                x={leftPad - 7}
                y={topPad + 3.5}
                textAnchor="end"
                fontSize="9.5"
                className="fill-slate-400 tabular-nums"
              >
                {maxHrCount}
              </text>
              {maxHrCount >= 2 && (
                <text
                  x={leftPad - 7}
                  y={topPad + plotH * 0.5 + 3.5}
                  textAnchor="end"
                  fontSize="9.5"
                  className="fill-slate-400 tabular-nums"
                >
                  {Math.round(maxHrCount / 2)}
                </text>
              )}
              <text
                x={leftPad - 7}
                y={baselineY + 3.5}
                textAnchor="end"
                fontSize="9.5"
                className="fill-slate-400 tabular-nums"
              >
                0
              </text>

              {hoveredPointIdx !== null && polyCoords[hoveredPointIdx] && (
                <line
                  x1={polyCoords[hoveredPointIdx].x}
                  y1={topPad - 4}
                  x2={polyCoords[hoveredPointIdx].x}
                  y2={baselineY}
                  stroke="var(--md-accent)"
                  strokeOpacity="0.45"
                  strokeDasharray="3 3"
                  strokeWidth="1.2"
                />
              )}

              {areaPath && (
                <motion.path
                  d={areaPath}
                  fill="url(#mdAreaGrad)"
                  initial={{ opacity: 0 }}
                  animate={{ opacity: 1 }}
                  transition={{ duration: 0.6 }}
                />
              )}

              {polyCoords.length >= 1 && (
                <motion.path
                  d={linePath}
                  fill="none"
                  stroke="url(#mdLineGrad)"
                  strokeWidth="2.6"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                  initial={{ pathLength: 0 }}
                  animate={{ pathLength: 1 }}
                  transition={{ duration: 0.85, ease: "easeOut" }}
                />
              )}

              {/* 最新活跃点呼吸脉冲灯塔 */}
              {latestCoord && (
                <circle
                  cx={latestCoord.x}
                  cy={latestCoord.y}
                  r="8"
                  fill="var(--md-accent)"
                  fillOpacity="0.35"
                  className="animate-ping"
                  style={{ transformOrigin: `${latestCoord.x}px ${latestCoord.y}px` }}
                />
              )}

              {polyCoords.map((c, idx) => {
                const active = hoveredPointIdx === idx;
                const isLast = idx === polyCoords.length - 1;
                return (
                  <g
                    key={c.pt.hour}
                    className="cursor-pointer"
                    onMouseEnter={() => setHoveredPointIdx(idx)}
                  >
                    <circle cx={c.x} cy={c.y} r="13" fill="transparent" />
                    <circle
                      cx={c.x}
                      cy={c.y}
                      r={active ? 5.2 : isLast ? 4.2 : 3.1}
                      className="transition-all"
                      fill={active ? "var(--md-accent-2)" : "var(--md-accent)"}
                      stroke="var(--md-card-bg)"
                      strokeWidth="1.6"
                    />
                    {xTickIndices.has(idx) && (
                      <text
                        x={c.x}
                        y={chartH - 5}
                        textAnchor={
                          polyCoords.length === 1
                            ? "middle"
                            : idx === 0
                              ? "start"
                              : isLast
                                ? "end"
                                : "middle"
                        }
                        fontSize="9.5"
                        className="fill-slate-400 tabular-nums"
                      >
                        {formatHourlyBucketLocal(c.pt.hour)}
                      </text>
                    )}
                  </g>
                );
              })}

              {/* 悬停数据点跟随浮动胶囊气泡（高位峰值点自动侧向/下方避让，绝不遮盖最高圆点） */}
              {hoveredPointIdx !== null &&
                polyCoords[hoveredPointIdx] &&
                (() => {
                  const hp = polyCoords[hoveredPointIdx];
                  const rawCountPhrase = `${hp.pt.count} 封`;
                  const countPhrase =
                    tryTranslateUi(rawCountPhrase) ??
                    `${hp.pt.count} ${tr("封")}`;
                  const tooltipText = `${formatHourlyBucketLocal(hp.pt.hour)} · ${countPhrase}`;
                  let units = 0;
                  for (const ch of tooltipText) {
                    units += ch.charCodeAt(0) > 255 ? 11.5 : 6.6;
                  }
                  const pillW = Math.max(108, Math.ceil(units + 24));
                  const pillH = 20;
                  let pillX = Math.max(
                    8,
                    Math.min(hp.x - pillW / 2, chartW - pillW - 8),
                  );
                  let pillY = hp.y - pillH - 9;
                  if (hp.y < 32 || pillY < 2) {
                    const sideY = Math.max(
                      4,
                      Math.min(hp.y - pillH / 2, baselineY - pillH - 4),
                    );
                    if (hp.x + 12 + pillW <= chartW - 6) {
                      pillX = hp.x + 12;
                      pillY = sideY;
                    } else if (hp.x - 12 - pillW >= 6) {
                      pillX = hp.x - 12 - pillW;
                      pillY = sideY;
                    } else {
                      pillY = Math.min(baselineY - pillH - 2, hp.y + 11);
                    }
                  }
                  return (
                    <g className="pointer-events-none">
                      <rect
                        x={pillX}
                        y={pillY}
                        width={pillW}
                        height={pillH}
                        rx="6"
                        fill="var(--md-modal-bg)"
                        stroke="var(--md-accent-border)"
                        strokeWidth="1"
                      />
                      <text
                        x={pillX + pillW / 2}
                        y={pillY + 13.5}
                        textAnchor="middle"
                        fontSize="10"
                        className="fill-slate-800 dark:fill-slate-100 font-bold"
                        data-no-i18n="true"
                      >
                        {tooltipText}
                      </text>
                    </g>
                  );
                })()}
            </svg>
          )}
        </SpotlightCard>
      </motion.div>
    </motion.div>
  );
});
DashboardTab.displayName = "DashboardTab";
