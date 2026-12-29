import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { listen } from "@tauri-apps/api/event";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { motion } from "framer-motion";
import {
  Activity,
  AlertTriangle,
  Check,
  CheckCircle2,
  Copy,
  Download,
  FolderInput,
  KeyRound,
  Minus,
  Play,
  Plus,
  Square,
  Trash2,
  WifiOff,
  X,
} from "lucide-react";
import { api } from "../api";
import { tr, useLocale } from "../i18n/core";
import {
  isReadOnlyVirtualAccount,
  STATUS_COLORS,
  type AccountAliveCheckItem,
  type AliveCheckProgressEvent,
  type EmailAccount,
} from "../types";
import { ModalShell, useDialog, useIsModalWarmup } from "./UiPrimitives";

interface AliveCheckModalProps {
  accounts: EmailAccount[];
  selectedIds: Set<number>;
  defaultConcurrency: number;
  onClose: () => void;
  onSelectAccountIds: (ids: number[]) => void;
  onAccountsMutated: () => void;
  onToast: (msg: string) => void;
}

type TriageFilter = "all" | "alive" | "auth_failed" | "abnormal";

export const AliveCheckModal: React.FC<AliveCheckModalProps> = ({
  accounts,
  selectedIds,
  defaultConcurrency,
  onClose,
  onSelectAccountIds,
  onAccountsMutated,
  onToast,
}) => {
  useLocale();
  const dialog = useDialog();
  const isWarmup = useIsModalWarmup();

  // 自动跳过只收虚拟账号（iCloud HME 别名与 CF 临时邮由各自工作台校验）
  const checkableAccounts = useMemo(
    () => accounts.filter((a) => !isReadOnlyVirtualAccount(a)),
    [accounts],
  );
  const excludedHmeCount = accounts.length - checkableAccounts.length;
  const checkableIdSet = useMemo(
    () =>
      new Set(
        checkableAccounts
          .map((a) => a.accountId)
          .filter((id): id is number => id != null),
      ),
    [checkableAccounts],
  );
  const selectedCheckableIds = useMemo(
    () => Array.from(selectedIds).filter((id) => checkableIdSet.has(id)),
    [selectedIds, checkableIdSet],
  );

  const [scope, setScope] = useState<"all" | "selected">(() =>
    Array.from(selectedIds).some((id) =>
      accounts.some((a) => a.accountId === id && !isReadOnlyVirtualAccount(a)),
    )
      ? "selected"
      : "all",
  );
  const [concurrency, setConcurrency] = useState(
    Math.min(30, Math.max(3, defaultConcurrency || 10)),
  );
  const [running, setRunning] = useState(false);
  const [stopping, setStopping] = useState(false);
  const [progress, setProgress] = useState<{
    completed: number;
    total: number;
  }>({ completed: 0, total: 0 });
  const [results, setResults] = useState<AccountAliveCheckItem[]>([]);
  const [filter, setFilter] = useState<TriageFilter>("all");
  const [archiving, setArchiving] = useState(false);
  const [copiedDetailId, setCopiedDetailId] = useState<number | null>(null);
  const copiedDetailTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copiedDetailTimerRef.current !== null) {
        window.clearTimeout(copiedDetailTimerRef.current);
        copiedDetailTimerRef.current = null;
      }
    };
  }, []);

  // 原地增量 Map + 80ms 节流同步，消除高并发流式回调中的 O(N^2) Map 重建与内存抖动
  const resultsMapRef = useRef<Map<number, AccountAliveCheckItem>>(new Map());
  const latestProgressRef = useRef<{ completed: number; total: number }>({
    completed: 0,
    total: 0,
  });
  const flushTimerRef = useRef<number | null>(null);
  const listParentRef = useRef<HTMLDivElement | null>(null);

  const flushResultsToState = useCallback(() => {
    if (flushTimerRef.current !== null) {
      window.clearTimeout(flushTimerRef.current);
      flushTimerRef.current = null;
    }
    setProgress({ ...latestProgressRef.current });
    setResults(Array.from(resultsMapRef.current.values()));
  }, []);

  useEffect(() => {
    if (scope === "selected" && selectedCheckableIds.length === 0) {
      setScope("all");
    }
  }, [scope, selectedCheckableIds.length]);

  useEffect(() => {
    if (isWarmup) return;
    let disposed = false;
    let unlistenFn: (() => void) | null = null;
    listen<AliveCheckProgressEvent>("alive-check-progress", (ev) => {
      if (disposed) return;
      const p = ev.payload;
      latestProgressRef.current = { completed: p.completed, total: p.total };
      if (p.items && p.items.length > 0) {
        const map = resultsMapRef.current;
        for (const it of p.items) {
          map.set(it.accountId, it);
        }
      }
      if (p.finished) {
        flushResultsToState();
        setRunning(false);
        setStopping(false);
        onAccountsMutated();
      } else if (flushTimerRef.current === null) {
        flushTimerRef.current = window.setTimeout(() => {
          flushTimerRef.current = null;
          if (disposed) return;
          setProgress({ ...latestProgressRef.current });
          setResults(Array.from(resultsMapRef.current.values()));
        }, 80);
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
      if (flushTimerRef.current !== null) {
        window.clearTimeout(flushTimerRef.current);
        flushTimerRef.current = null;
      }
      unlistenFn?.();
    };
  }, [flushResultsToState, isWarmup, onAccountsMutated]);

  const targetIds = useMemo(() => {
    if (scope === "selected" && selectedCheckableIds.length > 0) {
      return selectedCheckableIds;
    }
    return checkableAccounts
      .map((a) => a.accountId)
      .filter((id): id is number => id != null);
  }, [checkableAccounts, scope, selectedCheckableIds]);

  const visibleResults = useMemo(
    () => results.filter((r) => checkableIdSet.has(r.accountId)),
    [results, checkableIdSet],
  );

  const stats = useMemo(() => {
    let alive = 0;
    let authFailed = 0;
    let blockedOrNet = 0;
    let latencySum = 0;
    for (const r of visibleResults) {
      latencySum += r.latencyMs;
      if (r.category === "alive") alive += 1;
      else if (r.category === "auth_failed") authFailed += 1;
      else blockedOrNet += 1;
    }
    const avgMs =
      visibleResults.length > 0
        ? Math.round(latencySum / visibleResults.length)
        : 0;
    return {
      totalChecked: visibleResults.length,
      alive,
      authFailed,
      blockedOrNet,
      abnormal: authFailed + blockedOrNet,
      avgMs,
    };
  }, [visibleResults]);

  const filteredItems = useMemo(() => {
    if (filter === "alive") {
      return visibleResults.filter((r) => r.category === "alive");
    }
    if (filter === "auth_failed") {
      return visibleResults.filter((r) => r.category === "auth_failed");
    }
    if (filter === "abnormal") {
      return visibleResults.filter((r) => r.category !== "alive");
    }
    return visibleResults;
  }, [visibleResults, filter]);

  useEffect(() => {
    listParentRef.current?.scrollTo({ top: 0 });
  }, [filter]);

  const rowVirtualizer = useVirtualizer({
    count: filteredItems.length,
    getScrollElement: () => listParentRef.current,
    getItemKey: (index) => filteredItems[index]?.accountId ?? index,
    estimateSize: () => 52,
    measureElement: (el) => (el as HTMLElement).offsetHeight,
    overscan: 10,
  });

  const aliveIds = useMemo(
    () =>
      visibleResults
        .filter((r) => r.category === "alive")
        .map((r) => r.accountId),
    [visibleResults],
  );
  const abnormalIds = useMemo(
    () =>
      visibleResults
        .filter((r) => r.category !== "alive")
        .map((r) => r.accountId),
    [visibleResults],
  );
  const authFailedIds = useMemo(
    () =>
      visibleResults
        .filter((r) => r.category === "auth_failed")
        .map((r) => r.accountId),
    [visibleResults],
  );

  const handleStart = async () => {
    if (targetIds.length === 0) {
      onToast("当前范围内没有可测活的邮箱账号");
      return;
    }
    if (flushTimerRef.current !== null) {
      window.clearTimeout(flushTimerRef.current);
      flushTimerRef.current = null;
    }
    resultsMapRef.current.clear();
    latestProgressRef.current = { completed: 0, total: targetIds.length };
    setResults([]);
    setFilter("all");
    setProgress({ completed: 0, total: targetIds.length });
    listParentRef.current?.scrollTo({ top: 0 });
    setRunning(true);
    setStopping(false);
    try {
      await api.startBatchAliveCheck(targetIds, concurrency);
    } catch (e) {
      setRunning(false);
      onToast(String(e));
    }
  };

  const handleStop = async () => {
    setStopping(true);
    try {
      await api.stopBatchAliveCheck();
    } catch {
      // ignore
    }
  };

  const handleArchiveAbnormal = async () => {
    if (abnormalIds.length === 0) return;
    setArchiving(true);
    try {
      const [, gName, moved] = await api.archiveAccountsToNamedGroup(
        "异常待处理",
        abnormalIds,
      );
      onAccountsMutated();
      onToast(`已将 ${moved} 个异常账号一键归入「${gName}」分组`);
    } catch (e) {
      onToast(String(e));
    } finally {
      setArchiving(false);
    }
  };

  const handleExportHealthy = async () => {
    if (aliveIds.length === 0) return;
    const target = await saveDialog({
      defaultPath: `maildesk-healthy-${aliveIds.length}.txt`,
      filters: [
        { name: tr("账号凭据文本 (.txt)"), extensions: ["txt"] },
        { name: tr("账号表格 (.csv)"), extensions: ["csv"] },
      ],
    });
    if (!target) return;
    try {
      const isCsv = target.toLowerCase().endsWith(".csv");
      await api.exportDataBundle(
        isCsv ? "accounts_csv" : "accounts_txt",
        target,
        null,
        aliveIds,
      );
      onToast(`已导出 ${aliveIds.length} 个健康存活账号至 ${target}`);
    } catch (e) {
      onToast(String(e));
    }
  };

  const handleDeleteInvalid = async () => {
    const targets = authFailedIds.length > 0 ? authFailedIds : abnormalIds;
    if (targets.length === 0) return;
    const ok = await dialog.confirm({
      title: "清理失效账号",
      message: `确定永久移除 ${targets.length} 个${
        authFailedIds.length > 0 ? "鉴权失效（密码错误/Token 过期）" : "异常"
      }账号吗？该操作不可撤销。`,
      confirmLabel: `确认删除 (${targets.length})`,
      danger: true,
    });
    if (!ok) return;
    try {
      const removed = await api.deleteAccounts(targets);
      const removedSet = new Set(targets);
      for (const id of removedSet) {
        resultsMapRef.current.delete(id);
      }
      setResults((prev) => prev.filter((r) => !removedSet.has(r.accountId)));
      onAccountsMutated();
      onToast(`已清理移除 ${removed} 个失效账号`);
    } catch (e) {
      onToast(String(e));
    }
  };

  const pct =
    progress.total > 0
      ? Math.round((progress.completed / progress.total) * 100)
      : 0;

  return (
    <ModalShell
      onClose={() => {
        if (running) {
          api.stopBatchAliveCheck().catch(() => {});
        }
        onClose();
      }}
      maxWidthPx={760}
      heightClass="h-[min(calc(580px*var(--md-scale,1)),86vh)]"
    >
      {/* 顶栏 */}
      <div className="flex items-center justify-between border-b border-slate-200/75 dark:border-white/[0.08] px-4 py-3 shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-xl bg-emerald-500/12 text-emerald-600 dark:text-emerald-300">
            <Activity className="h-4 w-4" />
          </div>
          <div className="min-w-0">
            <div className="md-fs-base font-extrabold text-slate-900 dark:text-white leading-tight">
              批量极速测活筛号工作台
            </div>
            <div className="md-fs-2xs text-slate-400">
              仅执行轻量级 TLS + IMAP / OAuth2 / POP3 握手鉴权，不下载邮件正文，秒级筛出失效与风控账号
            </div>
            {excludedHmeCount > 0 && (
              <div className="md-fs-2xs mt-0.5 text-amber-600 dark:text-amber-400">
                {`已自动跳过 ${excludedHmeCount} 个只收 Cookie 虚拟别名，请在其专属工作台校验会话`}
              </div>
            )}
          </div>
        </div>
        <button
          type="button"
          onClick={() => {
            if (running) {
              api.stopBatchAliveCheck().catch(() => {});
            }
            onClose();
          }}
          className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 transition cursor-pointer shrink-0"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      {/* 控制条 */}
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-slate-200/60 dark:border-white/[0.06] bg-slate-50/60 dark:bg-white/[0.02] px-4 py-2.5 shrink-0">
        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            disabled={running}
            onClick={() => setScope("all")}
            className={`md-fs-xs rounded-xl border px-2.5 py-1 font-semibold transition cursor-pointer ${
              scope === "all"
                ? "md-active-pill md-text-accent"
                : "border-slate-200/80 dark:border-white/10 bg-white/80 dark:bg-white/[0.04] text-slate-600 dark:text-slate-300"
            }`}
          >
            {`全部账号 (${checkableAccounts.length})`}
          </button>
          {selectedCheckableIds.length > 0 && (
            <button
              type="button"
              disabled={running}
              onClick={() => setScope("selected")}
              className={`md-fs-xs rounded-xl border px-2.5 py-1 font-semibold transition cursor-pointer ${
                scope === "selected"
                  ? "md-active-pill md-text-accent"
                  : "border-slate-200/80 dark:border-white/10 bg-white/80 dark:bg-white/[0.04] text-slate-600 dark:text-slate-300"
              }`}
            >
              {`仅已勾选 (${selectedCheckableIds.length})`}
            </button>
          )}

          <div className="ml-1 inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 bg-white/85 dark:bg-white/[0.04] px-2 py-0.5 text-xs">
            <span className="md-fs-2xs text-slate-400">并发</span>
            <button
              type="button"
              disabled={running || concurrency <= 1}
              onClick={() => setConcurrency((c) => Math.max(1, c - 2))}
              className="p-0.5 text-slate-500 hover:text-slate-800 dark:hover:text-white disabled:opacity-30 cursor-pointer"
            >
              <Minus className="h-3 w-3" />
            </button>
            <span className="w-5 text-center font-bold tabular-nums text-slate-800 dark:text-slate-100">
              {concurrency}
            </span>
            <button
              type="button"
              disabled={running || concurrency >= 50}
              onClick={() => setConcurrency((c) => Math.min(50, c + 2))}
              className="p-0.5 text-slate-500 hover:text-slate-800 dark:hover:text-white disabled:opacity-30 cursor-pointer"
            >
              <Plus className="h-3 w-3" />
            </button>
          </div>
        </div>

        <div className="flex items-center gap-2">
          {(running || progress.total > 0) && (
            <div className="flex items-center gap-2">
              <span className="md-fs-xs font-semibold tabular-nums text-slate-500 dark:text-slate-400">
                {progress.completed}/{progress.total}
                {stats.avgMs > 0 ? ` · 均耗时 ${stats.avgMs}ms` : ""}
              </span>
              <div className="h-1.5 w-20 overflow-hidden rounded-full bg-slate-200/80 dark:bg-white/10">
                <div
                  className="md-shimmer-bar h-full rounded-full transition-all duration-150"
                  style={{ width: `${pct}%` }}
                />
              </div>
            </div>
          )}

          {running ? (
            <motion.button
              type="button"
              whileTap={{ scale: 0.96 }}
              disabled={stopping}
              onClick={handleStop}
              className="inline-flex items-center gap-1.5 rounded-xl bg-red-600 hover:bg-red-500 px-3 py-1.5 text-xs font-bold text-white shadow-2xs cursor-pointer"
            >
              <Square className="h-3 w-3 fill-current" />
              {stopping ? "正在停止…" : "停止检测"}
            </motion.button>
          ) : (
            <motion.button
              type="button"
              whileTap={{ scale: 0.96 }}
              disabled={targetIds.length === 0}
              onClick={handleStart}
              className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-bold text-white shadow-2xs disabled:opacity-40 cursor-pointer"
            >
              <Play className="h-3.5 w-3.5 fill-current" />
              开始极速测活
            </motion.button>
          )}
        </div>
      </div>

      {/* 四维统计筛选卡片 */}
      <div className="grid grid-cols-4 gap-2 px-4 pt-3 pb-2 shrink-0">
        {(
          [
            {
              key: "all" as const,
              label: "已测总数",
              count: stats.totalChecked,
              icon: Activity,
              tone: "text-slate-800 dark:text-white",
            },
            {
              key: "alive" as const,
              label: "健康存活",
              count: stats.alive,
              icon: CheckCircle2,
              tone: "text-emerald-600 dark:text-emerald-400",
            },
            {
              key: "auth_failed" as const,
              label: "密码/Token失效",
              count: stats.authFailed,
              icon: KeyRound,
              tone: "text-red-600 dark:text-red-400",
            },
            {
              key: "abnormal" as const,
              label: "全部异常号",
              count: stats.abnormal,
              icon: AlertTriangle,
              tone: "text-amber-600 dark:text-amber-400",
            },
          ]
        ).map((card) => {
          const Icon = card.icon;
          const active = filter === card.key;
          return (
            <button
              key={card.key}
              type="button"
              title={tr(card.label)}
              onClick={() => {
                setFilter(card.key);
                listParentRef.current?.scrollTo({ top: 0 });
              }}
              className={`flex items-center justify-between gap-2 rounded-2xl border px-3 py-2 text-left transition cursor-pointer ${
                active
                  ? "md-active-pill shadow-2xs"
                  : "border-slate-200/80 dark:border-white/[0.08] bg-white/80 dark:bg-white/[0.025] hover:bg-slate-50 dark:hover:bg-white/[0.05]"
              }`}
            >
              <div className="min-w-0">
                <div
                  title={tr(card.label)}
                  className="md-fs-2xs truncate text-slate-500 dark:text-slate-400 font-semibold"
                >
                  {card.label}
                </div>
                <div className={`md-fs-lg font-extrabold tabular-nums ${card.tone}`}>
                  {card.count}
                </div>
              </div>
              <Icon className={`h-4 w-4 shrink-0 opacity-80 ${card.tone}`} />
            </button>
          );
        })}
      </div>

      {/* 结果列表（虚拟滚动，支持万级并发测活零卡顿） */}
      <div className="flex-1 min-h-0 flex flex-col px-4 pb-2">
        {filteredItems.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center rounded-2xl border border-dashed border-slate-200 dark:border-white/10 text-slate-400 py-10">
            <WifiOff className="h-7 w-7 mb-2 opacity-40" />
            <div className="md-fs-sm font-semibold">
              {visibleResults.length === 0
                ? "点击右上角「开始极速测活」批量检验账号存活状态"
                : "当前筛选分类下暂无账号"}
            </div>
          </div>
        ) : (
          <div
            ref={listParentRef}
            className="flex-1 min-h-0 overflow-y-auto rounded-2xl border border-slate-200/80 dark:border-white/[0.08] bg-white/75 dark:bg-white/[0.02]"
          >
            <div
              style={{
                height: `${rowVirtualizer.getTotalSize()}px`,
                width: "100%",
                position: "relative",
              }}
            >
              {rowVirtualizer.getVirtualItems().map((virtualRow) => {
                const it = filteredItems[virtualRow.index];
                if (!it) return null;
                const sc =
                  STATUS_COLORS[it.status] || STATUS_COLORS.disconnected;
                const isLast = virtualRow.index === filteredItems.length - 1;
                return (
                  <div
                    key={it.accountId}
                    data-index={virtualRow.index}
                    ref={rowVirtualizer.measureElement}
                    style={{
                      position: "absolute",
                      top: 0,
                      left: 0,
                      width: "100%",
                      transform: `translateY(${virtualRow.start}px)`,
                      willChange: "transform",
                    }}
                    className={`flex items-center justify-between gap-3 px-3.5 py-2 text-xs ${
                      isLast
                        ? ""
                        : "border-b border-slate-100 dark:border-white/[0.05]"
                    }`}
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2">
                        <span
                          data-no-i18n="true"
                          title={it.email}
                          className="font-bold text-slate-900 dark:text-slate-100 truncate"
                        >
                          {it.email}
                        </span>
                        <span
                          data-no-i18n="true"
                          className="md-fs-2xs rounded bg-slate-100 dark:bg-white/8 px-1.5 py-0.5 font-semibold text-slate-500 dark:text-slate-300 uppercase shrink-0"
                        >
                          {it.provider}
                        </span>
                        <span
                          data-no-i18n="true"
                          className="md-fs-2xs tabular-nums text-slate-400 shrink-0"
                        >
                          {`${it.latencyMs} ms`}
                        </span>
                      </div>
                      {it.detail ? (
                        <button
                          type="button"
                          title={`${it.detail}\n（单击复制诊断详情）`}
                          onClick={(e) => {
                            e.stopPropagation();
                            api
                              .writeClipboardText(it.detail)
                              .then(() => {
                                setCopiedDetailId(it.accountId);
                                if (copiedDetailTimerRef.current !== null) {
                                  window.clearTimeout(
                                    copiedDetailTimerRef.current,
                                  );
                                }
                                copiedDetailTimerRef.current =
                                  window.setTimeout(() => {
                                    copiedDetailTimerRef.current = null;
                                    setCopiedDetailId((cur) =>
                                      cur === it.accountId ? null : cur,
                                    );
                                  }, 1400);
                                onToast("已复制诊断详情");
                              })
                              .catch(() => {});
                          }}
                          className="group/det mt-0.5 inline-flex max-w-full items-center gap-1 text-left md-fs-2xs text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200 transition cursor-pointer"
                        >
                          <span data-no-i18n="true" className="truncate">
                            {it.detail}
                          </span>
                          {copiedDetailId === it.accountId ? (
                            <Check className="h-3 w-3 shrink-0 stroke-[2.75] text-emerald-500" />
                          ) : (
                            <Copy className="h-2.5 w-2.5 shrink-0 opacity-0 group-hover/det:opacity-75 transition-opacity" />
                          )}
                        </button>
                      ) : (
                        <div className="md-fs-2xs text-slate-400 truncate mt-0.5">
                          —
                        </div>
                      )}
                    </div>
                    <span
                      className={`md-fs-2xs inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 font-bold shrink-0 ${sc.bg} ${sc.text}`}
                    >
                      <span
                        className="h-1.5 w-1.5 rounded-full"
                        style={{ backgroundColor: sc.dot }}
                      />
                      <span>{it.statusLabel}</span>
                    </span>
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </div>

      {/* 底部一键筛号处置台 */}
      <div className="flex flex-wrap items-center justify-between gap-2 border-t border-slate-200/75 dark:border-white/[0.08] px-4 py-2.5 shrink-0 bg-slate-50/50 dark:bg-white/[0.02]">
        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            disabled={abnormalIds.length === 0 || archiving}
            onClick={handleArchiveAbnormal}
            className="md-fs-xs inline-flex items-center gap-1 rounded-xl border border-amber-500/35 bg-amber-500/10 px-2.5 py-1.5 font-bold text-amber-700 dark:text-amber-300 hover:bg-amber-500/18 disabled:opacity-35 transition cursor-pointer"
          >
            <FolderInput className="h-3.5 w-3.5" />
            <span>{`归入「异常待处理」(${abnormalIds.length})`}</span>
          </button>

          <button
            type="button"
            disabled={abnormalIds.length === 0}
            onClick={() => {
              if (running) {
                api.stopBatchAliveCheck().catch(() => {});
              }
              onSelectAccountIds(abnormalIds);
              onToast(`已在主列表勾选 ${abnormalIds.length} 个异常账号`);
              onClose();
            }}
            className="md-fs-xs rounded-xl border border-slate-200/85 dark:border-white/10 bg-white/90 dark:bg-white/[0.05] px-2.5 py-1.5 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/10 disabled:opacity-35 transition cursor-pointer"
          >
            勾选异常号
          </button>

          <button
            type="button"
            disabled={aliveIds.length === 0}
            onClick={() => {
              if (running) {
                api.stopBatchAliveCheck().catch(() => {});
              }
              onSelectAccountIds(aliveIds);
              onToast(`已在主列表勾选 ${aliveIds.length} 个存活账号`);
              onClose();
            }}
            className="md-fs-xs rounded-xl border border-slate-200/85 dark:border-white/10 bg-white/90 dark:bg-white/[0.05] px-2.5 py-1.5 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/10 disabled:opacity-35 transition cursor-pointer"
          >
            勾选存活号
          </button>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            disabled={aliveIds.length === 0}
            onClick={handleExportHealthy}
            className="md-fs-xs inline-flex items-center gap-1 rounded-xl border border-emerald-500/35 bg-emerald-500/10 px-2.5 py-1.5 font-bold text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/18 disabled:opacity-35 transition cursor-pointer"
          >
            <Download className="h-3.5 w-3.5" />
            <span>{`导出健康号 (${aliveIds.length})`}</span>
          </button>

          <button
            type="button"
            disabled={abnormalIds.length === 0}
            onClick={handleDeleteInvalid}
            className="md-fs-xs inline-flex items-center gap-1 rounded-xl border border-red-400/35 bg-red-500/10 px-2.5 py-1.5 font-bold text-red-600 dark:text-red-400 hover:bg-red-500/18 disabled:opacity-35 transition cursor-pointer"
          >
            <Trash2 className="h-3.5 w-3.5" />
            <span>{`清理失效号 (${authFailedIds.length > 0 ? authFailedIds.length : abnormalIds.length})`}</span>
          </button>
        </div>
      </div>
    </ModalShell>
  );
};
