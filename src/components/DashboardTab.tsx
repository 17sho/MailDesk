import React, { useState } from "react";
import { motion } from "framer-motion";
import {
  Activity,
  AlertTriangle,
  ArrowUpRight,
  Bolt,
  CheckCircle2,
  Filter,
  Globe,
  Mail,
  MailPlus,
  RefreshCw,
  Send,
  TrendingUp,
  Users,
} from "lucide-react";
import {
  classifyFolderKind,
  QUICK_ACTION_OPTIONS,
  STATUS_COLORS,
  STATUS_LABELS,
  type AccountStatus,
  type DashboardOverview,
  type EnterpriseSettings,
  type MailMessageSummary,
} from "../types";
import {
  AnimatedNumber,
  AvatarBadge,
  CopyChip,
  SpotlightCard,
  SPRING_SMOOTH,
} from "./UiPrimitives";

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
  overview: DashboardOverview | null;
  settings: EnterpriseSettings;
  onRefresh: () => void;
  onToggleGlobalProxy: () => void;
  onQuickAction: (actionId: string) => void;
  onOpenRecentMessage: (msg: MailMessageSummary) => void;
  onToast?: (msg: string) => void;
}

const containerVariants = {
  hidden: { opacity: 0 },
  show: {
    opacity: 1,
    transition: { staggerChildren: 0.045 },
  },
};

const itemVariants = {
  hidden: { opacity: 0, y: 12 },
  show: { opacity: 1, y: 0, transition: SPRING_SMOOTH },
};

export const DashboardTab: React.FC<DashboardTabProps> = ({
  overview,
  settings,
  onRefresh,
  onToggleGlobalProxy,
  onQuickAction,
  onOpenRecentMessage,
  onToast,
}) => {
  const [hoveredSlice, setHoveredSlice] = useState<{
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

  // 构建平滑面积趋势图路径
  const points = overview?.messagesPerHour ?? [];
  const maxHrCount = Math.max(1, ...points.map((p) => p.count));
  const chartW = 480;
  const chartH = 152;
  const padX = 24;
  const padY = 22;
  const polyCoords = points.map((pt, idx) => {
    const x =
      points.length <= 1
        ? chartW / 2
        : padX + (idx / (points.length - 1)) * (chartW - padX * 2);
    const y = chartH - padY - (pt.count / maxHrCount) * (chartH - padY * 2);
    return { x, y, pt };
  });

  const linePath = buildSmoothBezierPath(polyCoords);
  const areaPath =
    polyCoords.length > 1
      ? `${linePath} L ${polyCoords[polyCoords.length - 1].x.toFixed(1)} ${
          chartH - padY
        } L ${polyCoords[0].x.toFixed(1)} ${chartH - padY} Z`
      : "";
  const latestCoord =
    polyCoords.length > 0 ? polyCoords[polyCoords.length - 1] : null;
  const unreadMessages = overview?.unreadMessages ?? 0;
  const starredMessages = overview?.starredMessages ?? 0;
  const junkMessages = overview?.specialFolderMessages ?? 0;
  const sentMessages = overview?.sentMessages ?? 0;
  const outboundSentOk = overview?.outboundSentOk ?? 0;
  const outboundSentFailed = overview?.outboundSentFailed ?? 0;

  return (
    <motion.div
      variants={containerVariants}
      initial="hidden"
      animate="show"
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
          className="md-card inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-semibold text-slate-700 dark:text-slate-200 hover:border-blue-400/50 transition cursor-pointer"
        >
          <RefreshCw
            className={`h-3.5 w-3.5 text-blue-500 transition-transform duration-500 ${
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
              <div className="md-fs-sm mt-0.5 text-slate-500 dark:text-slate-400 flex flex-wrap items-center gap-x-1.5 gap-y-0.5">
                <span>
                  未读 <span className="md-text-accent font-semibold">{unreadMessages}</span>
                </span>
                <span>·</span>
                <span>
                  垃圾箱 <span className="text-orange-500 font-semibold">{junkMessages}</span>
                </span>
                <span>·</span>
                <span>
                  ★ <span className="text-amber-500 font-semibold">{starredMessages}</span>
                </span>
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
            <motion.button
              whileTap={{ scale: 0.94 }}
              onClick={() => onQuickAction("abnormal_accounts")}
              className="shrink-0 rounded-xl bg-amber-500/15 px-2.5 py-1.5 text-xs font-bold text-amber-700 dark:text-amber-300 hover:bg-amber-500/25 transition cursor-pointer whitespace-nowrap"
            >
              定位
            </motion.button>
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
                  : "bg-slate-200/70 dark:bg-white/10 text-slate-700 dark:text-slate-300 hover:bg-slate-300/70"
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
          <div className="grid gap-3 flex-1 [grid-template-columns:repeat(auto-fit,minmax(10.5rem,1fr))]">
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
                  className="group relative flex flex-col justify-between rounded-xl border border-slate-200/70 dark:border-white/[0.07] bg-slate-50/70 dark:bg-white/[0.025] p-3.5 text-left hover:border-blue-400/60 dark:hover:border-sky-400/40 hover:bg-white dark:hover:bg-white/[0.05] transition cursor-pointer"
                >
                  <div className="flex items-center justify-between">
                    <div
                      className={`flex h-8 w-8 items-center justify-center rounded-lg bg-gradient-to-br ${st.bg} shadow-xs`}
                    >
                      {st.icon}
                    </div>
                    <ArrowUpRight className="h-4 w-4 text-slate-300 dark:text-slate-600 group-hover:translate-x-0.5 group-hover:-translate-y-0.5 group-hover:text-blue-500 transition-transform" />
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
            <div className="flex flex-1 flex-col items-center justify-center py-10 text-xs text-slate-400 gap-1">
              <Mail className="h-6 w-6 opacity-35 mb-1" />
              <span>暂无本地邮件，点击上方“并发取件”开始同步</span>
            </div>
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
                    seed={msg.sender || msg.accountEmail}
                    label={msg.senderName || msg.sender}
                    sizeClass="h-8 w-8 text-xs"
                  />
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1.5">
                      {!msg.isRead && (
                        <span className="md-dot-accent h-1.5 w-1.5 shrink-0 rounded-full" />
                      )}
                      <div
                        className={`truncate text-xs ${
                          !msg.isRead
                            ? "font-bold text-slate-950 dark:text-white"
                            : "font-medium text-slate-700 dark:text-slate-200"
                        }`}
                      >
                        {msg.subject || "（无主题）"}
                      </div>
                    </div>
                    <div className="md-fs-sm truncate text-slate-500 dark:text-slate-400">
                      <span className="font-medium text-slate-600 dark:text-slate-300">
                        {msg.accountEmail}
                      </span>{" "}
                      · {msg.senderDisplay || "未知发件人"}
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
                    <span className="md-fs-xs tabular-nums text-slate-400">
                      {(msg.receivedAt || msg.createdAt)
                        .slice(5, 16)
                        .replace("T", " ")}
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
              <Activity className="h-4 w-4 shrink-0 text-blue-500" />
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
            <div className="flex flex-wrap items-center justify-around gap-6 py-2">
              <svg
                viewBox="0 0 152 152"
                className="h-[10.5rem] w-[10.5rem] shrink-0"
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
                  const isHov = hoveredSlice?.label === seg.label;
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
                      onMouseEnter={() =>
                        setHoveredSlice({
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
                    ? `${hoveredSlice.label} (${hoveredSlice.count})`
                    : "账号总计"}
                </text>
              </svg>

              <div className="space-y-2 text-xs min-w-[11rem]">
                {donutSegments.map((seg) => (
                  <div
                    key={seg.st}
                    onMouseEnter={() =>
                      setHoveredSlice({
                        label: seg.label,
                        count: seg.count,
                        pct: seg.pct,
                      })
                    }
                    onMouseLeave={() => setHoveredSlice(null)}
                    className="flex items-center justify-between gap-5 rounded-lg px-2 py-0.5 hover:bg-slate-100 dark:hover:bg-white/5 cursor-pointer transition"
                  >
                    <div className="flex items-center gap-2 whitespace-nowrap">
                      <span
                        className="inline-block h-2.5 w-2.5 shrink-0 rounded-full"
                        style={{ backgroundColor: seg.color }}
                      />
                      <span className="text-slate-600 dark:text-slate-300">
                        {seg.label}
                      </span>
                    </div>
                    <div className="flex items-center gap-2 tabular-nums">
                      <span className="font-bold text-slate-900 dark:text-white">
                        {seg.count}
                      </span>
                      <span className="md-fs-xs text-slate-400 min-w-[2.4rem] text-right">
                        {seg.pct}
                      </span>
                    </div>
                  </div>
                ))}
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
                ? `${polyCoords[hoveredPointIdx].pt.hour.replace("T", " ")}:00 · ${polyCoords[hoveredPointIdx].pt.count} 封`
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
              className="w-full h-44 overflow-visible"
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

              {[0.25, 0.5, 0.75, 1].map((lv) => {
                const gy = padY + lv * (chartH - padY * 2);
                return (
                  <line
                    key={lv}
                    x1={padX}
                    y1={gy}
                    x2={chartW - padX}
                    y2={gy}
                    stroke="currentColor"
                    strokeDasharray="3 3"
                    className="text-slate-200/70 dark:text-slate-800"
                    strokeWidth="1"
                  />
                );
              })}

              {hoveredPointIdx !== null && polyCoords[hoveredPointIdx] && (
                <line
                  x1={polyCoords[hoveredPointIdx].x}
                  y1={padY - 4}
                  x2={polyCoords[hoveredPointIdx].x}
                  y2={chartH - padY}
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

              {polyCoords.length > 1 && (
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
                    onMouseLeave={() => setHoveredPointIdx(null)}
                  >
                    <circle cx={c.x} cy={c.y} r="11" fill="transparent" />
                    <circle
                      cx={c.x}
                      cy={c.y}
                      r={active ? 5.2 : isLast ? 4.2 : 3.1}
                      className="transition-all"
                      fill={active ? "var(--md-accent-2)" : "var(--md-accent)"}
                      stroke="#ffffff"
                      strokeWidth="1.6"
                    />
                    {(idx === 0 || isLast) && (
                      <text
                        x={c.x}
                        y={chartH - 4}
                        textAnchor={idx === 0 ? "start" : "end"}
                        fontSize="10"
                        className="fill-slate-400"
                      >
                        {c.pt.hour.slice(5)}:00
                      </text>
                    )}
                  </g>
                );
              })}
            </svg>
          )}
        </SpotlightCard>
      </motion.div>
    </motion.div>
  );
};
