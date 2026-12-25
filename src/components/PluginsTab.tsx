import React, { useCallback, useEffect, useMemo, useState } from "react";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import { AnimatePresence, motion } from "framer-motion";
import {
  Bot,
  Check,
  Cloud,
  Copy,
  Database,
  Download,
  FileCode2,
  FileText,
  FolderOpen,
  Gamepad2,
  Globe,
  Link2,
  Loader2,
  Play,
  Plus,
  Puzzle,
  RefreshCw,
  Search,
  Send,
  Shield,
  ShoppingBag,
  SlidersHorizontal,
  Sparkles,
  Trash2,
  Upload,
  Wand2,
  X,
} from "lucide-react";
import { api } from "../api";
import { tr, useLocale } from "../i18n/core";
import { executePluginInWorkerSandbox } from "../pluginSandbox";
import type {
  EmailAccount,
  InstalledPluginView,
  MailMessageDetail,
  MailMessageSummary,
  PluginCategory,
  PluginExecutionOutcome,
  PluginSettingField,
  PluginWorkspaceSnapshot,
} from "../types";
import {
  ModalShell,
  SpotlightCard,
  SPRING_FAST,
  UiSelect,
  UiSwitch,
  useDialog,
} from "./UiPrimitives";

export function renderPluginIcon(iconKey: string, className = "h-4.5 w-4.5") {
  switch ((iconKey || "").toLowerCase()) {
    case "gamepad":
      return <Gamepad2 className={className} />;
    case "sparkles":
      return <Sparkles className={className} />;
    case "cloud":
      return <Cloud className={className} />;
    case "globe":
      return <Globe className={className} />;
    case "shopping-bag":
      return <ShoppingBag className={className} />;
    case "send":
      return <Send className={className} />;
    case "bot":
      return <Bot className={className} />;
    case "database":
      return <Database className={className} />;
    case "shield":
      return <Shield className={className} />;
    case "link":
      return <Link2 className={className} />;
    case "file-text":
      return <FileText className={className} />;
    case "wand":
      return <Wand2 className={className} />;
    default:
      return <Puzzle className={className} />;
  }
}

export function categoryDisplayLabel(cat: PluginCategory | string): string {
  switch (cat) {
    case "extractor":
      return "验证码/链接提取";
    case "automation":
      return "收信自动化流转";
    case "reader_action":
      return "阅读器增强工具";
    case "batch_tool":
      return "账号与数据批处理";
    default:
      return "通用扩展";
  }
}

function permissionDisplayLabel(perm: string): string {
  switch (perm) {
    case "mail:read":
      return "读取邮件内容";
    case "mail:extract":
      return "写入验证码/链接提取槽";
    case "accounts:read":
      return "读取脱敏账号列表";
    case "network:webhook":
      return "HTTPS 外部推送";
    case "network:icloud":
      return "连接 Apple iCloud 官方接口";
    case "file:append":
      return "写入插件导出目录";
    case "clipboard:write":
      return "复制结果到剪贴板";
    default:
      return perm;
  }
}

// ======================== 插件运行结果统一展示弹窗（插件中心与邮件阅读器共用） ========================

export const PluginExecutionResultModal: React.FC<{
  pluginName: string;
  pluginIcon?: string;
  accentColor?: string;
  outcome: PluginExecutionOutcome;
  onClose: () => void;
  onToast: (msg: string) => void;
}> = ({
  pluginName,
  pluginIcon = "puzzle",
  accentColor = "#2563eb",
  outcome,
  onClose,
  onToast,
}) => {
  useLocale();
  const [copiedAll, setCopiedAll] = useState(false);
  const [copiedIdx, setCopiedIdx] = useState<number | null>(null);

  const copyPayload = outcome.copyText || outcome.markdown || outcome.summary || "";

  const handleCopyAll = async () => {
    if (!copyPayload) return;
    try {
      await api.writeClipboardText(copyPayload, false);
      setCopiedAll(true);
      onToast("已复制插件输出结果");
      window.setTimeout(() => setCopiedAll(false), 1600);
    } catch {
      // ignore
    }
  };

  return (
    <ModalShell onClose={onClose} maxWidthClass="max-w-2xl" zIndexClass="z-[74]">
      <div className="flex items-center justify-between gap-3 border-b border-slate-200/75 dark:border-white/[0.08] px-5 py-3.5">
        <div className="flex items-center gap-2.5 min-w-0">
          <span
            style={{
              backgroundColor: `${accentColor}1c`,
              color: accentColor,
            }}
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl"
          >
            {renderPluginIcon(pluginIcon, "h-4 w-4")}
          </span>
          <div className="min-w-0">
            <div className="flex items-center gap-2 min-w-0">
              <h3 className="truncate text-sm font-bold text-slate-900 dark:text-white">
                {outcome.title || pluginName}
              </h3>
              {outcome.badge && (
                <span className="md-active-pill md-text-accent shrink-0 rounded-full border px-2 py-0.5 text-[11px] font-bold">
                  {outcome.badge}
                </span>
              )}
            </div>
            <div className="truncate text-[11px] text-slate-400">
              {pluginName}
            </div>
          </div>
        </div>

        <button
          type="button"
          onClick={onClose}
          className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 transition cursor-pointer"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="max-h-[66vh] overflow-y-auto p-5 space-y-4 text-xs">
        {outcome.summary && (
          <div className="rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-50/90 dark:bg-white/[0.035] px-3.5 py-2.5 font-medium text-slate-700 dark:text-slate-200 leading-relaxed">
            {outcome.summary}
          </div>
        )}

        {outcome.items && outcome.items.length > 0 && (
          <div className="space-y-1.5">
            <div className="flex items-center justify-between px-0.5">
              <span className="font-bold text-slate-600 dark:text-slate-300">
                {`结构化提取明细 (${outcome.items.length})`}
              </span>
              <span className="text-[11px] text-slate-400">
                单击任一条目即可复制
              </span>
            </div>
            <div className="max-h-56 overflow-y-auto rounded-2xl border border-slate-200/80 dark:border-white/10 divide-y divide-slate-100 dark:divide-white/[0.06]">
              {outcome.items.map((it, idx) => (
                <button
                  key={`${it.label}-${idx}`}
                  type="button"
                  onClick={async () => {
                    try {
                      await api.writeClipboardText(it.value, false);
                      setCopiedIdx(idx);
                      onToast(`已复制：${it.value.slice(0, 42)}`);
                      window.setTimeout(() => setCopiedIdx(null), 1300);
                    } catch {
                      // ignore
                    }
                  }}
                  className="flex w-full items-center justify-between gap-3 px-3.5 py-2 text-left hover:bg-slate-50 dark:hover:bg-white/[0.04] transition cursor-pointer"
                >
                  <div className="flex items-center gap-2 min-w-0">
                    {it.badge && (
                      <span className="shrink-0 rounded-md border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10px] font-bold text-slate-600 dark:text-slate-300">
                        {it.badge}
                      </span>
                    )}
                    <span className="shrink-0 text-slate-400">{it.label}</span>
                    <span className="truncate font-mono font-semibold text-slate-800 dark:text-slate-100">
                      {it.value}
                    </span>
                  </div>
                  <span className="shrink-0 text-slate-400">
                    {copiedIdx === idx ? (
                      <Check className="h-3.5 w-3.5 text-emerald-500" />
                    ) : (
                      <Copy className="h-3.5 w-3.5" />
                    )}
                  </span>
                </button>
              ))}
            </div>
          </div>
        )}

        {outcome.markdown && (
          <div className="space-y-1.5">
            <span className="font-bold text-slate-600 dark:text-slate-300">
              输出详情 / 报告内容
            </span>
            <pre className="max-h-72 overflow-auto rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-900/[0.03] dark:bg-black/30 p-3.5 font-mono text-[11.5px] leading-relaxed whitespace-pre-wrap break-words text-slate-800 dark:text-slate-200 select-text">
              {outcome.markdown}
            </pre>
          </div>
        )}
      </div>

      <div className="flex items-center justify-end gap-2 border-t border-slate-200/75 dark:border-white/[0.08] bg-slate-50/60 dark:bg-white/[0.02] px-5 py-3 text-xs">
        <button
          type="button"
          onClick={onClose}
          className="rounded-xl px-3.5 py-1.5 font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/6 transition cursor-pointer"
        >
          关闭
        </button>
        {copyPayload && (
          <motion.button
            type="button"
            whileTap={{ scale: 0.96 }}
            onClick={handleCopyAll}
            className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-4 py-1.5 font-semibold text-white shadow-2xs hover:opacity-92 transition cursor-pointer"
          >
            {copiedAll ? (
              <>
                <Check className="h-3.5 w-3.5" />
                <span>已复制结果</span>
              </>
            ) : (
              <>
                <Copy className="h-3.5 w-3.5" />
                <span>一键复制结果</span>
              </>
            )}
          </motion.button>
        )}
      </div>
    </ModalShell>
  );
};

// ======================== 插件参数配置弹窗 ========================

const PluginSettingsModal: React.FC<{
  plugin: InstalledPluginView;
  onSave: (pluginId: string, nextSettings: Record<string, unknown>) => Promise<void>;
  onClose: () => void;
}> = ({ plugin, onSave, onClose }) => {
  useLocale();
  const [draft, setDraft] = useState<Record<string, unknown>>(() => ({
    ...plugin.settings,
  }));
  const [saving, setSaving] = useState(false);

  const updateField = (key: string, val: unknown) => {
    setDraft((prev) => ({ ...prev, [key]: val }));
  };

  const handleSubmit = async () => {
    setSaving(true);
    try {
      await onSave(plugin.manifest.id, draft);
      onClose();
    } finally {
      setSaving(false);
    }
  };

  return (
    <ModalShell onClose={saving ? undefined : onClose} maxWidthClass="max-w-lg" zIndexClass="z-[72]">
      <div className="flex items-center justify-between gap-3 border-b border-slate-200/75 dark:border-white/[0.08] px-5 py-3.5">
        <div className="flex items-center gap-2.5 min-w-0">
          <span
            style={{
              backgroundColor: `${plugin.manifest.accentColor}1c`,
              color: plugin.manifest.accentColor,
            }}
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl"
          >
            {renderPluginIcon(plugin.manifest.icon, "h-4 w-4")}
          </span>
          <div className="min-w-0">
            <h3 className="truncate text-sm font-bold text-slate-900 dark:text-white">
              {`配置插件 · ${plugin.manifest.name}`}
            </h3>
            <div className="truncate text-[11px] text-slate-400">
              {`${plugin.manifest.id} · v${plugin.manifest.version}`}
            </div>
          </div>
        </div>
        <button
          type="button"
          onClick={onClose}
          className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 transition cursor-pointer"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="max-h-[65vh] overflow-y-auto p-5 space-y-4 text-xs">
        {plugin.manifest.settingsSchema.length === 0 ? (
          <div className="py-6 text-center text-slate-400">
            该插件开箱即用，无需额外配置参数
          </div>
        ) : (
          plugin.manifest.settingsSchema.map((field: PluginSettingField) => {
            const rawVal =
              draft[field.key] !== undefined
                ? draft[field.key]
                : field.defaultValue;

            if (field.fieldType === "boolean") {
              const checked = Boolean(rawVal);
              return (
                <div
                  key={field.key}
                  onClick={() => updateField(field.key, !checked)}
                  className="flex items-center justify-between gap-3 rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-50/70 dark:bg-white/[0.03] p-3.5 cursor-pointer"
                >
                  <div className="min-w-0 space-y-0.5">
                    <div className="font-bold text-slate-800 dark:text-slate-100">
                      {tr(field.label)}
                    </div>
                    {field.description && (
                      <div className="text-[11px] text-slate-500 dark:text-slate-400 leading-relaxed">
                        {tr(field.description)}
                      </div>
                    )}
                  </div>
                  <div onClick={(e) => e.stopPropagation()} className="shrink-0">
                    <UiSwitch
                      checked={checked}
                      onChange={(next) => updateField(field.key, next)}
                    />
                  </div>
                </div>
              );
            }

            if (field.fieldType === "select") {
              return (
                <div key={field.key} className="space-y-1.5">
                  <label className="block font-bold text-slate-800 dark:text-slate-100">
                    {tr(field.label)}
                  </label>
                  {field.description && (
                    <p className="text-[11px] text-slate-500 dark:text-slate-400">
                      {tr(field.description)}
                    </p>
                  )}
                  <UiSelect
                    className="w-full"
                    value={String(rawVal ?? "")}
                    onChange={(v) => updateField(field.key, v)}
                    options={field.options.map((o) => ({
                      value: o.value,
                      label: tr(o.label),
                    }))}
                  />
                </div>
              );
            }

            return (
              <div key={field.key} className="space-y-1.5">
                <label className="block font-bold text-slate-800 dark:text-slate-100">
                  {tr(field.label)}
                </label>
                {field.description && (
                  <p className="text-[11px] text-slate-500 dark:text-slate-400">
                    {tr(field.description)}
                  </p>
                )}
                <input
                  type={
                    field.fieldType === "password"
                      ? "password"
                      : field.fieldType === "number"
                        ? "number"
                        : "text"
                  }
                  value={String(rawVal ?? "")}
                  placeholder={field.placeholder || ""}
                  onChange={(e) =>
                    updateField(
                      field.key,
                      field.fieldType === "number"
                        ? Number(e.target.value || 0)
                        : e.target.value,
                    )
                  }
                  className="md-input w-full rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-3 py-2 text-xs text-slate-900 dark:text-white"
                />
              </div>
            );
          })
        )}
      </div>

      <div className="flex justify-end gap-2 border-t border-slate-200/75 dark:border-white/[0.08] bg-slate-50/60 dark:bg-white/[0.02] px-5 py-3 text-xs">
        <button
          type="button"
          disabled={saving}
          onClick={onClose}
          className="rounded-xl px-3.5 py-1.5 font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/6 transition cursor-pointer"
        >
          取消
        </button>
        <motion.button
          type="button"
          whileTap={{ scale: 0.96 }}
          disabled={saving}
          onClick={handleSubmit}
          className="md-accent-gradient rounded-xl px-4 py-1.5 font-semibold text-white shadow-2xs hover:opacity-92 disabled:opacity-45 transition cursor-pointer"
        >
          {saving ? "正在保存…" : "保存配置"}
        </motion.button>
      </div>
    </ModalShell>
  );
};

// ======================== 远程插件市场订阅源管理弹窗 ========================

const RegistrySourcesModal: React.FC<{
  snapshot: PluginWorkspaceSnapshot;
  onUpdated: (next: PluginWorkspaceSnapshot) => void;
  onToast: (msg: string) => void;
  onClose: () => void;
}> = ({ snapshot, onUpdated, onToast, onClose }) => {
  useLocale();
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);

  const handleAdd = async () => {
    if (!url.trim() || busy) return;
    setBusy(true);
    try {
      const next = await api.addPluginRegistrySource(name.trim(), url.trim());
      onUpdated(next);
      setName("");
      setUrl("");
      onToast("已成功订阅并同步远程插件市场源");
    } catch (e) {
      onToast(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleRefreshAll = async () => {
    if (busy) return;
    setBusy(true);
    try {
      const next = await api.refreshPluginRegistries();
      onUpdated(next);
      onToast("远程插件市场订阅源已刷新");
    } catch (e) {
      onToast(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <ModalShell onClose={busy ? undefined : onClose} maxWidthClass="max-w-xl" zIndexClass="z-[72]">
      <div className="flex items-center justify-between gap-3 border-b border-slate-200/75 dark:border-white/[0.08] px-5 py-3.5">
        <div className="flex items-center gap-2">
          <span className="flex h-7 w-7 items-center justify-center rounded-xl bg-[var(--md-accent-soft)] text-[var(--md-accent)]">
            <Globe className="h-4 w-4" />
          </span>
          <h3 className="text-sm font-bold text-slate-900 dark:text-white">
            远程插件市场订阅源
          </h3>
        </div>
        <button
          type="button"
          onClick={onClose}
          className="rounded-lg p-1.5 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="p-5 space-y-4 text-xs">
        <div className="rounded-2xl border border-slate-200/80 dark:border-white/10 bg-slate-50/80 dark:bg-white/[0.03] p-3.5 space-y-2.5">
          <div className="font-bold text-slate-800 dark:text-slate-100">
            添加社区或团队私有插件源 (HTTPS JSON)
          </div>
          <div className="grid grid-cols-1 sm:grid-cols-3 gap-2">
            <input
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="源名称（可选，如团队内网源）"
              className="md-input rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-3 py-1.5 text-xs"
            />
            <input
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              placeholder="https://example.com/maildesk-plugins.json"
              className="md-input sm:col-span-2 rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-3 py-1.5 text-xs font-mono"
            />
          </div>
          <div className="flex items-center justify-between gap-2 pt-1">
            <span className="text-[11px] text-slate-400">
              仅支持公网 HTTPS JSON 清单，自动执行防 SSRF 安全校验
            </span>
            <motion.button
              type="button"
              whileTap={{ scale: 0.96 }}
              disabled={!url.trim() || busy}
              onClick={handleAdd}
              className="md-accent-gradient inline-flex items-center gap-1 rounded-xl px-3.5 py-1.5 font-semibold text-white disabled:opacity-45 cursor-pointer"
            >
              {busy ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Plus className="h-3.5 w-3.5" />
              )}
              <span>添加并同步</span>
            </motion.button>
          </div>
        </div>

        <div className="space-y-2">
          <div className="flex items-center justify-between">
            <span className="font-bold text-slate-700 dark:text-slate-200">
              已生效的市场源
            </span>
            {snapshot.registries.length > 0 && (
              <button
                type="button"
                disabled={busy}
                onClick={handleRefreshAll}
                className="md-text-accent inline-flex items-center gap-1 font-semibold hover:opacity-80 cursor-pointer"
              >
                <RefreshCw className={`h-3 w-3 ${busy ? "animate-spin" : ""}`} />
                <span>刷新全部订阅源</span>
              </button>
            )}
          </div>

          <div className="rounded-2xl border border-slate-200/80 dark:border-white/10 divide-y divide-slate-100 dark:divide-white/[0.06]">
            <div className="flex items-center justify-between gap-3 px-3.5 py-2.5">
              <div>
                <div className="font-bold text-slate-800 dark:text-slate-100">
                  MailDesk 官方精选插件市场
                </div>
                <div className="text-[11px] text-slate-400">
                  客户端内置离线加速源 · 官方安全审计签名
                </div>
              </div>
              <span className="rounded-full border border-emerald-500/30 bg-emerald-500/12 px-2.5 py-0.5 text-[11px] font-bold text-emerald-700 dark:text-emerald-300">
                内置常驻
              </span>
            </div>

            {snapshot.registries.map((reg) => (
              <div
                key={reg.id}
                className="flex items-center justify-between gap-3 px-3.5 py-2.5"
              >
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="truncate font-bold text-slate-800 dark:text-slate-100">
                      {reg.name}
                    </span>
                    <span className="rounded-md bg-slate-100 dark:bg-white/10 px-1.5 py-0.5 text-[10.5px] font-semibold text-slate-500 dark:text-slate-300">
                      {`${reg.pluginCount} 款插件`}
                    </span>
                  </div>
                  <div className="truncate font-mono text-[11px] text-slate-400">
                    {reg.url}
                  </div>
                  {reg.lastError && (
                    <div className="truncate text-[11px] text-rose-500">
                      {reg.lastError}
                    </div>
                  )}
                </div>

                <button
                  type="button"
                  onClick={async () => {
                    try {
                      const next = await api.removePluginRegistrySource(reg.id);
                      onUpdated(next);
                      onToast(`已移除订阅源：${reg.name}`);
                    } catch (e) {
                      onToast(String(e));
                    }
                  }}
                  className="shrink-0 rounded-lg p-1.5 text-slate-400 hover:bg-rose-500/12 hover:text-rose-500 transition cursor-pointer"
                  title="移除此订阅源"
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
            ))}
          </div>
        </div>
      </div>
    </ModalShell>
  );
};

// ======================== 主插件中心与插件市场标签页 ========================

export interface PluginsTabProps {
  snapshot: PluginWorkspaceSnapshot | null;
  onSnapshotChange: (next: PluginWorkspaceSnapshot) => void;
  accounts: EmailAccount[];
  messages: MailMessageSummary[];
  onReloadWorkspaceAfterRescan: () => Promise<void>;
  onOpenICloudHmeWorkspace?: (plugin: InstalledPluginView) => void;
  onToast: (msg: string) => void;
}

export const PluginsTab: React.FC<PluginsTabProps> = ({
  snapshot,
  onSnapshotChange,
  accounts,
  messages,
  onReloadWorkspaceAfterRescan,
  onOpenICloudHmeWorkspace,
  onToast,
}) => {
  useLocale();
  const dialog = useDialog();

  const [mainView, setMainView] = useState<"marketplace" | "installed">(
    "marketplace",
  );
  const [categoryFilter, setCategoryFilter] = useState<
    "all" | PluginCategory
  >("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [installingId, setInstallingId] = useState<string | null>(null);
  const [runningId, setRunningId] = useState<string | null>(null);
  const [rescanning, setRescanning] = useState(false);
  const [importMenuOpen, setImportMenuOpen] = useState(false);
  const [editingPlugin, setEditingPlugin] =
    useState<InstalledPluginView | null>(null);
  const [registryModalOpen, setRegistryModalOpen] = useState(false);
  const [execResultState, setExecResultState] = useState<{
    pluginName: string;
    pluginIcon: string;
    accentColor: string;
    outcome: PluginExecutionOutcome;
  } | null>(null);

  useEffect(() => {
    const closeMenu = () => setImportMenuOpen(false);
    window.addEventListener("click", closeMenu);
    return () => window.removeEventListener("click", closeMenu);
  }, []);

  const installedList = snapshot?.installed ?? [];
  const marketplaceList = snapshot?.marketplace ?? [];
  const enabledCount = useMemo(
    () => installedList.filter((p) => p.enabled).length,
    [installedList],
  );

  const normalizedQuery = searchQuery.trim().toLowerCase();

  const filteredMarketplace = useMemo(() => {
    return marketplaceList.filter((item) => {
      if (
        categoryFilter !== "all" &&
        item.manifest.category !== categoryFilter
      ) {
        return false;
      }
      if (!normalizedQuery) return true;
      const hay = [
        item.manifest.name,
        item.manifest.id,
        item.manifest.description,
        item.manifest.author,
        ...item.manifest.tags,
      ]
        .join(" ")
        .toLowerCase();
      return hay.includes(normalizedQuery);
    });
  }, [marketplaceList, categoryFilter, normalizedQuery]);

  const filteredInstalled = useMemo(() => {
    return installedList.filter((item) => {
      if (
        categoryFilter !== "all" &&
        item.manifest.category !== categoryFilter
      ) {
        return false;
      }
      if (!normalizedQuery) return true;
      const hay = [
        item.manifest.name,
        item.manifest.id,
        item.manifest.description,
        item.manifest.author,
        ...item.manifest.tags,
      ]
        .join(" ")
        .toLowerCase();
      return hay.includes(normalizedQuery);
    });
  }, [installedList, categoryFilter, normalizedQuery]);

  const handleInstall = useCallback(
    async (pluginId: string, pluginName: string) => {
      if (installingId) return;
      setInstallingId(pluginId);
      try {
        const next = await api.installMarketplacePlugin(pluginId);
        onSnapshotChange(next);
        onToast(`✨ 已安装并启用插件「${pluginName}」`);
        if (pluginId === "official.icloud-hme-suite" && onOpenICloudHmeWorkspace) {
          const installedItem = next.installed.find(
            (p) => p.manifest.id === "official.icloud-hme-suite",
          );
          if (installedItem) {
            onOpenICloudHmeWorkspace(installedItem);
          }
        }
      } catch (e) {
        onToast(`安装插件失败：${String(e)}`);
      } finally {
        setInstallingId(null);
      }
    },
    [installingId, onOpenICloudHmeWorkspace, onSnapshotChange, onToast],
  );

  const handleToggleEnabled = useCallback(
    async (plugin: InstalledPluginView, nextEnabled: boolean) => {
      try {
        const next = await api.toggleInstalledPlugin(
          plugin.manifest.id,
          nextEnabled,
        );
        onSnapshotChange(next);
        onToast(
          nextEnabled
            ? `已启用插件「${plugin.manifest.name}」`
            : `已停用插件「${plugin.manifest.name}」`,
        );
      } catch (e) {
        onToast(String(e));
      }
    },
    [onSnapshotChange, onToast],
  );

  const handleUninstall = useCallback(
    async (plugin: InstalledPluginView) => {
      const ok = await dialog.confirm({
        title: "卸载插件",
        message: `确认卸载插件「${plugin.manifest.name}」(${plugin.manifest.id}) 吗？`,
        confirmLabel: "确认卸载",
        danger: true,
      });
      if (!ok) return;
      try {
        const next = await api.uninstallPlugin(plugin.manifest.id);
        onSnapshotChange(next);
        onToast(`已卸载插件「${plugin.manifest.name}」`);
      } catch (e) {
        onToast(String(e));
      }
    },
    [dialog, onSnapshotChange, onToast],
  );

  const handleImportFile = useCallback(async () => {
    const picked = await openDialog({
      multiple: false,
      filters: [
        {
          name: tr("MailDesk 插件包 (.zip / .js / .json)"),
          extensions: ["zip", "js", "mjs", "json"],
        },
      ],
    });
    if (!picked || Array.isArray(picked)) return;
    try {
      const [importedName, next] = await api.importLocalPlugin(picked);
      onSnapshotChange(next);
      setMainView("installed");
      onToast(`🎉 已成功导入并启用本地插件「${importedName}」`);
    } catch (e) {
      onToast(`导入插件失败：${String(e)}`);
    }
  }, [onSnapshotChange, onToast]);

  const handleImportFolder = useCallback(async () => {
    const picked = await openDialog({
      directory: true,
      multiple: false,
    });
    if (!picked || Array.isArray(picked)) return;
    try {
      const [importedName, next] = await api.importLocalPlugin(picked);
      onSnapshotChange(next);
      setMainView("installed");
      onToast(`🎉 已从文件夹导入并启用插件「${importedName}」`);
    } catch (e) {
      onToast(`导入插件目录失败：${String(e)}`);
    }
  }, [onSnapshotChange, onToast]);

  const handleExportStarterTemplate = useCallback(async () => {
    const target = await saveDialog({
      defaultPath: "maildesk-plugin-starter.zip",
      filters: [{ name: "ZIP", extensions: ["zip"] }],
    });
    if (!target) return;
    try {
      await api.exportPluginStarterTemplate(target);
      onToast(`已导出插件开发脚手架模板至 ${target}`);
    } catch (e) {
      onToast(`导出开发模板失败：${String(e)}`);
    }
  }, [onToast]);

  const handleRescanHistoricalMail = useCallback(async () => {
    if (rescanning) return;
    setRescanning(true);
    try {
      const updated = await api.rescanMessagesWithPlugins();
      await onReloadWorkspaceAfterRescan();
      onToast(
        updated > 0
          ? `✅ 已应用提取器插件重扫历史邮件，新增/优化 ${updated} 封邮件的提取结果`
          : "已完成全库邮件扫描（当前没有需要更新的提取记录）",
      );
    } catch (e) {
      onToast(`重扫邮件失败：${String(e)}`);
    } finally {
      setRescanning(false);
    }
  }, [onReloadWorkspaceAfterRescan, onToast, rescanning]);

  const handleRunPluginNow = useCallback(
    async (plugin: InstalledPluginView) => {
      if (runningId) return;
      if (plugin.manifest.id === "official.icloud-hme-suite") {
        if (onOpenICloudHmeWorkspace) {
          onOpenICloudHmeWorkspace(plugin);
        }
        return;
      }
      if (plugin.manifest.category === "extractor") {
        await handleRescanHistoricalMail();
        return;
      }
      if (plugin.manifest.category === "automation") {
        setEditingPlugin(plugin);
        return;
      }

      setRunningId(plugin.manifest.id);
      try {
        let sampleDetail: MailMessageDetail | null = null;
        if (plugin.manifest.category === "reader_action") {
          const latestMsg = messages[0];
          if (latestMsg) {
            sampleDetail = await api
              .getMessageDetail(latestMsg.messageId, false)
              .catch(() => null);
          }
          if (!sampleDetail) {
            sampleDetail = {
              summary: {
                messageId: 0,
                accountId: 0,
                accountEmail: "demo@maildesk.local",
                providerMessageId: "<demo@maildesk.local>",
                transportId: "0",
                folder: "INBOX",
                subject: "示例测试邮件 · Order ORD-20268899 Confirmation",
                sender: "noreply@example.com",
                senderName: "Example Service",
                senderDisplay: "Example Service <noreply@example.com>",
                recipients: ["demo@maildesk.local"],
                catchAllRecipient: "",
                receivedAt: new Date().toISOString(),
                matchedValues: ["860939"],
                actionLinks: ["https://example.com/verify?utm_source=email&code=860939"],
                hasHtml: false,
                attachmentCount: 0,
                emlPath: "",
                createdAt: new Date().toISOString(),
                isRead: true,
                isStarred: false,
                note: "",
              },
              textBody:
                "您好！您的示例验证码为 860939，测试订单编号 ORD-20268899，序列号 ABCD-EFGH-JKLM-NPQR。\n点击确认：https://example.com/verify?utm_source=email&code=860939",
              sanitizedWebHtml: "",
              usesHtml: false,
              remoteImageUrls: [],
              attachments: [],
            };
          }
        }

        const outcome = await executePluginInWorkerSandbox({
          plugin,
          message: sampleDetail,
          accounts,
          messages,
        });
        const refreshed = await api.getPluginWorkspace().catch(() => null);
        if (refreshed) onSnapshotChange(refreshed);

        setExecResultState({
          pluginName: plugin.manifest.name,
          pluginIcon: plugin.manifest.icon,
          accentColor: plugin.manifest.accentColor,
          outcome,
        });
      } catch (e) {
        onToast(`插件执行失败：${String(e)}`);
      } finally {
        setRunningId(null);
      }
    },
    [
      accounts,
      handleRescanHistoricalMail,
      messages,
      onSnapshotChange,
      onToast,
      runningId,
    ],
  );

  const categoryTabs: Array<{ id: "all" | PluginCategory; label: string }> = [
    { id: "all", label: "全部类型" },
    { id: "extractor", label: "验证码/链接提取" },
    { id: "automation", label: "收信自动化流转" },
    { id: "reader_action", label: "阅读器增强工具" },
    { id: "batch_tool", label: "账号与数据批处理" },
  ];

  return (
    <div className="flex h-full w-full flex-col overflow-y-auto px-5 py-4 space-y-4">
      {/* 1. 顶部插件中心标题栏与快捷操作组 */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="space-y-1">
          <div className="flex flex-wrap items-center gap-2.5">
            <h1 className="text-lg font-extrabold tracking-tight text-slate-900 dark:text-white">
              插件中心与扩展市场
            </h1>
            <span className="md-active-pill md-text-accent inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-xs font-bold">
              <span className="md-dot-accent h-1.5 w-1.5 rounded-full" />
              {`已启用 ${enabledCount} / 已安装 ${installedList.length} · 市场 ${marketplaceList.length} 款`}
            </span>
          </div>
          <p className="text-xs text-slate-500 dark:text-slate-400">
            从官方精选市场一键选装平台接码器、推送机器人与阅读器增强工具，或自由导入本地自定义插件包 (.zip / 文件夹 / .js)
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <motion.button
            type="button"
            whileTap={{ scale: 0.96 }}
            disabled={rescanning}
            onClick={handleRescanHistoricalMail}
            title="使用当前已启用的提取器插件重新扫描本地全部历史邮件"
            className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200/85 dark:border-white/10 bg-white/85 dark:bg-white/[0.04] px-3 py-1.5 text-xs font-semibold text-slate-700 dark:text-slate-200 hover:border-[var(--md-accent-border)] transition cursor-pointer"
          >
            <RefreshCw
              className={`h-3.5 w-3.5 text-[var(--md-accent)] ${
                rescanning ? "animate-spin" : ""
              }`}
            />
            <span>重扫历史邮件</span>
          </motion.button>

          <motion.button
            type="button"
            whileTap={{ scale: 0.96 }}
            onClick={handleExportStarterTemplate}
            title="导出含完整中文示例与说明文档的插件开发模板包"
            className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200/85 dark:border-white/10 bg-white/85 dark:bg-white/[0.04] px-3 py-1.5 text-xs font-semibold text-slate-700 dark:text-slate-200 hover:border-[var(--md-accent-border)] transition cursor-pointer"
          >
            <FileCode2 className="h-3.5 w-3.5 text-slate-500 dark:text-slate-400" />
            <span>导出开发模板</span>
          </motion.button>

          <motion.button
            type="button"
            whileTap={{ scale: 0.96 }}
            onClick={() => setRegistryModalOpen(true)}
            className="inline-flex items-center gap-1.5 rounded-xl border border-slate-200/85 dark:border-white/10 bg-white/85 dark:bg-white/[0.04] px-3 py-1.5 text-xs font-semibold text-slate-700 dark:text-slate-200 hover:border-[var(--md-accent-border)] transition cursor-pointer"
          >
            <Globe className="h-3.5 w-3.5 text-slate-500 dark:text-slate-400" />
            <span>市场订阅源</span>
            {(snapshot?.registries.length ?? 0) > 0 && (
              <span className="rounded-full bg-[var(--md-accent-soft)] px-1.5 py-0.2 text-[10px] font-bold text-[var(--md-accent)]">
                {snapshot?.registries.length}
              </span>
            )}
          </motion.button>

          {/* 本地导入下拉菜单按钮 */}
          <div
            className="relative"
            onClick={(e) => {
              e.stopPropagation();
            }}
          >
            <motion.button
              type="button"
              whileTap={{ scale: 0.96 }}
              onClick={() => setImportMenuOpen((v) => !v)}
              className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-bold text-white shadow-2xs hover:opacity-92 transition cursor-pointer"
            >
              <Upload className="h-3.5 w-3.5" />
              <span>导入本地插件</span>
            </motion.button>

            <AnimatePresence>
              {importMenuOpen && (
                <motion.div
                  initial={{ opacity: 0, y: 6, scale: 0.95 }}
                  animate={{ opacity: 1, y: 0, scale: 1 }}
                  exit={{ opacity: 0, y: 4, scale: 0.96 }}
                  transition={SPRING_FAST}
                  className="md-popover-surface absolute right-0 top-[calc(100%+0.4rem)] z-40 w-60 rounded-2xl border border-slate-200/90 dark:border-white/14 p-1.5 text-xs shadow-xl"
                >
                  <button
                    type="button"
                    onClick={() => {
                      setImportMenuOpen(false);
                      handleImportFile();
                    }}
                    className="flex w-full items-start gap-2.5 rounded-xl px-3 py-2 text-left hover:bg-slate-100/90 dark:hover:bg-white/[0.07] transition cursor-pointer"
                  >
                    <Upload className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--md-accent)]" />
                    <div>
                      <div className="font-bold text-slate-800 dark:text-slate-100">
                        选择插件包或脚本文件
                      </div>
                      <div className="text-[10.5px] text-slate-400">
                        支持 .zip 压缩包、单文件 .js 或 manifest.json
                      </div>
                    </div>
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setImportMenuOpen(false);
                      handleImportFolder();
                    }}
                    className="flex w-full items-start gap-2.5 rounded-xl px-3 py-2 text-left hover:bg-slate-100/90 dark:hover:bg-white/[0.07] transition cursor-pointer"
                  >
                    <FolderOpen className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-500" />
                    <div>
                      <div className="font-bold text-slate-800 dark:text-slate-100">
                        选择本地插件文件夹
                      </div>
                      <div className="text-[10.5px] text-slate-400">
                        直接导入包含 manifest.json 的开发目录
                      </div>
                    </div>
                  </button>
                </motion.div>
              )}
            </AnimatePresence>
          </div>
        </div>
      </div>

      {/* 2. 主视图切换（插件市场 vs 已安装管理）+ 分类筛选 + 实时检索栏 */}
      <div className="md-card flex flex-wrap items-center justify-between gap-3 rounded-2xl border p-2.5">
        <div className="flex flex-wrap items-center gap-2">
          <div className="inline-flex items-center rounded-xl border border-slate-200/80 dark:border-white/10 bg-slate-100/80 dark:bg-white/[0.04] p-0.5">
            {(
              [
                {
                  id: "marketplace" as const,
                  label: "插件市场",
                  count: marketplaceList.length,
                },
                {
                  id: "installed" as const,
                  label: "已安装插件",
                  count: installedList.length,
                },
              ] as const
            ).map((tab) => {
              const active = mainView === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  onClick={() => setMainView(tab.id)}
                  className={`relative inline-flex items-center gap-1.5 rounded-[10px] px-3 py-1.5 text-xs font-bold transition cursor-pointer ${
                    active
                      ? "text-slate-900 dark:text-white"
                      : "text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
                  }`}
                >
                  {active && (
                    <motion.span
                      layoutId="pluginsMainSwitchPill"
                      transition={SPRING_FAST}
                      className="absolute inset-0 rounded-[10px] bg-white dark:bg-white/[0.11] shadow-2xs"
                    />
                  )}
                  <span className="relative z-10">{tab.label}</span>
                  <span
                    className={`relative z-10 rounded-full px-1.5 py-0.2 text-[10px] tabular-nums ${
                      active
                        ? "md-active-pill md-text-accent"
                        : "bg-slate-200/75 dark:bg-white/10 text-slate-500 dark:text-slate-400"
                    }`}
                  >
                    {tab.count}
                  </span>
                </button>
              );
            })}
          </div>

          <div className="hidden xl:block h-4 w-px bg-slate-200 dark:bg-white/10" />

          <div className="flex flex-wrap items-center gap-1">
            {categoryTabs.map((cat) => {
              const active = categoryFilter === cat.id;
              return (
                <button
                  key={cat.id}
                  type="button"
                  onClick={() => setCategoryFilter(cat.id)}
                  className={`rounded-xl px-2.5 py-1 text-xs font-semibold transition cursor-pointer ${
                    active
                      ? "md-active-pill md-text-accent border"
                      : "border border-transparent text-slate-500 dark:text-slate-400 hover:bg-slate-100/80 dark:hover:bg-white/[0.05] hover:text-slate-800 dark:hover:text-slate-200"
                  }`}
                >
                  {cat.label}
                </button>
              );
            })}
          </div>
        </div>

        <div className="relative min-w-[15rem] flex-1 sm:max-w-xs">
          <Search className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-slate-400" />
          <input
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            placeholder="搜索插件、平台如 Steam / OpenAI / Telegram…"
            className="md-input w-full rounded-xl border border-slate-200/85 dark:border-white/10 bg-slate-50/80 dark:bg-white/[0.04] pl-8 pr-7 py-1.5 text-xs text-slate-800 dark:text-slate-100"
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
      </div>

      {/* 3. 内容主体区：插件市场 Bento 卡片网格 vs 已安装管理视图 */}
      {mainView === "marketplace" ? (
        filteredMarketplace.length === 0 ? (
          <div className="md-card flex flex-col items-center justify-center rounded-3xl border py-16 text-center">
            <Puzzle className="h-9 w-9 text-slate-300 dark:text-slate-600 mb-2.5" />
            <div className="text-sm font-bold text-slate-700 dark:text-slate-200">
              未找到匹配的插件
            </div>
            <p className="mt-1 text-xs text-slate-400">
              尝试切换分类筛选词，或点击右上角「导入本地插件」安装你自己的插件包
            </p>
          </div>
        ) : (
          <div className="grid grid-cols-1 md:grid-cols-2 2xl:grid-cols-3 gap-3.5">
            {filteredMarketplace.map((item) => {
              const m = item.manifest;
              const isBusy = installingId === m.id;
              const matchingInstalled = installedList.find(
                (x) => x.manifest.id === m.id,
              );

              return (
                <SpotlightCard
                  key={m.id}
                  className="flex flex-col justify-between rounded-2xl border p-4 transition"
                >
                  <div className="space-y-3">
                    <div className="flex items-start justify-between gap-2.5">
                      <div className="flex items-center gap-3 min-w-0">
                        <div
                          style={{
                            backgroundColor: `${m.accentColor}1a`,
                            color: m.accentColor,
                          }}
                          className="flex h-10 w-10 shrink-0 items-center justify-center rounded-2xl shadow-2xs"
                        >
                          {renderPluginIcon(m.icon, "h-5 w-5")}
                        </div>
                        <div className="min-w-0">
                          <div className="flex items-center gap-1.5 min-w-0">
                            <h3 className="truncate text-sm font-extrabold text-slate-900 dark:text-white">
                              {tr(m.name)}
                            </h3>
                          </div>
                          <div className="flex flex-wrap items-center gap-1.5 text-[11px] text-slate-400">
                            <span>{tr(m.author)}</span>
                            <span>·</span>
                            <span className="font-mono">v{m.version}</span>
                            <span>·</span>
                            <span className="font-medium text-slate-500 dark:text-slate-300">
                              {tr(categoryDisplayLabel(m.category))}
                            </span>
                          </div>
                        </div>
                      </div>

                      {m.featured ? (
                        <span className="shrink-0 rounded-full border border-amber-500/30 bg-amber-500/12 px-2 py-0.5 text-[10.5px] font-bold text-amber-700 dark:text-amber-300">
                          精选
                        </span>
                      ) : (
                        <span className="shrink-0 rounded-full border border-slate-200 dark:border-white/10 px-2 py-0.5 text-[10.5px] text-slate-400">
                          {tr(item.sourceLabel)}
                        </span>
                      )}
                    </div>

                    <p className="text-xs leading-relaxed text-slate-600 dark:text-slate-300 line-clamp-3">
                      {tr(m.description)}
                    </p>

                    {m.tags.length > 0 && (
                      <div className="flex flex-wrap items-center gap-1.5">
                        {m.tags.map((tag) => (
                          <span
                            key={tag}
                            className="rounded-md border border-slate-200/80 dark:border-white/[0.08] bg-slate-100/70 dark:bg-white/[0.04] px-2 py-0.5 text-[10.5px] font-medium text-slate-600 dark:text-slate-300"
                          >
                            {tr(tag)}
                          </span>
                        ))}
                      </div>
                    )}
                  </div>

                  <div className="mt-4 flex items-center justify-between gap-2 border-t border-slate-200/65 dark:border-white/[0.07] pt-3">
                    <div className="flex items-center gap-2 text-[11px] text-slate-400">
                      {m.downloadsHint > 0 && (
                        <span className="inline-flex items-center gap-1 tabular-nums">
                          <Download className="h-3 w-3" />
                          {m.downloadsHint.toLocaleString()}
                        </span>
                      )}
                      {m.permissions.length > 0 && (
                        <span
                          title={m.permissions
                            .map(permissionDisplayLabel)
                            .join(" / ")}
                          className="truncate max-w-[10rem]"
                        >
                          {m.permissions
                            .slice(0, 2)
                            .map(permissionDisplayLabel)
                            .join(" · ")}
                        </span>
                      )}
                    </div>

                    <div className="flex items-center gap-1.5 shrink-0">
                      {item.installed && !item.hasUpdate ? (
                        <>
                          {matchingInstalled &&
                            matchingInstalled.manifest.settingsSchema.length >
                              0 && (
                              <button
                                type="button"
                                onClick={() =>
                                  setEditingPlugin(matchingInstalled)
                                }
                                className="inline-flex items-center gap-1 rounded-xl border border-slate-200 dark:border-white/12 px-2.5 py-1 text-xs font-semibold text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
                              >
                                <SlidersHorizontal className="h-3 w-3" />
                                <span>配置</span>
                              </button>
                            )}
                          {matchingInstalled &&
                            (m.category === "batch_tool" ||
                              m.category === "reader_action") && (
                              <button
                                type="button"
                                disabled={runningId === m.id}
                                onClick={() =>
                                  handleRunPluginNow(matchingInstalled)
                                }
                                className="md-active-pill md-text-accent inline-flex items-center gap-1 rounded-xl border px-2.5 py-1 text-xs font-bold hover:opacity-85 transition cursor-pointer"
                              >
                                {runningId === m.id ? (
                                  <Loader2 className="h-3 w-3 animate-spin" />
                                ) : (
                                  <Play className="h-3 w-3 fill-current" />
                                )}
                                <span>
                                  {m.id === "official.icloud-hme-suite"
                                    ? "打开面板"
                                    : "运行"}
                                </span>
                              </button>
                            )}
                          <span className="inline-flex items-center gap-1 rounded-xl border border-emerald-500/30 bg-emerald-500/12 px-2.5 py-1 text-xs font-bold text-emerald-700 dark:text-emerald-300">
                            <Check className="h-3.5 w-3.5 stroke-[2.5]" />
                            <span>已安装</span>
                          </span>
                        </>
                      ) : (
                        <motion.button
                          type="button"
                          whileTap={{ scale: 0.95 }}
                          disabled={isBusy}
                          onClick={() => handleInstall(m.id, m.name)}
                          className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-bold text-white shadow-2xs hover:opacity-92 disabled:opacity-50 transition cursor-pointer"
                        >
                          {isBusy ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <Download className="h-3.5 w-3.5" />
                          )}
                          <span>
                            {item.hasUpdate
                              ? `更新 v${m.version}`
                              : "一键安装"}
                          </span>
                        </motion.button>
                      )}
                    </div>
                  </div>
                </SpotlightCard>
              );
            })}
          </div>
        )
      ) : (
        /* 已安装插件管理页 */
        <div className="space-y-3.5">
          {filteredInstalled.length === 0 ? (
            <div className="md-card flex flex-col items-center justify-center rounded-3xl border py-16 text-center">
              <Puzzle className="h-10 w-10 text-slate-300 dark:text-slate-600 mb-3" />
              <div className="text-sm font-bold text-slate-800 dark:text-slate-100">
                {installedList.length === 0
                  ? "尚未安装任何扩展插件"
                  : "没有符合当前筛选条件的已安装插件"}
              </div>
              <p className="mt-1 max-w-md text-xs text-slate-400">
                你可以前往「插件市场」一键安装官方精选接码器、推送流转与阅读器工具，或点击右上角「导入本地插件」加载自定义插件。
              </p>
              {installedList.length === 0 && (
                <div className="mt-4 flex items-center gap-2.5">
                  <motion.button
                    type="button"
                    whileTap={{ scale: 0.96 }}
                    onClick={() => setMainView("marketplace")}
                    className="md-accent-gradient rounded-xl px-4 py-2 text-xs font-bold text-white shadow-2xs cursor-pointer"
                  >
                    浏览精选插件市场
                  </motion.button>
                  <motion.button
                    type="button"
                    whileTap={{ scale: 0.96 }}
                    onClick={handleImportFile}
                    className="rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-4 py-2 text-xs font-bold text-slate-700 dark:text-slate-200 cursor-pointer"
                  >
                    导入本地插件包
                  </motion.button>
                </div>
              )}
            </div>
          ) : (
            <div className="grid grid-cols-1 xl:grid-cols-2 gap-3.5">
              {filteredInstalled.map((plugin) => {
                const m = plugin.manifest;
                const isRunning = runningId === m.id;
                return (
                  <SpotlightCard
                    key={m.id}
                    className={`flex flex-col justify-between rounded-2xl border p-4 transition ${
                      plugin.enabled ? "" : "opacity-70"
                    }`}
                  >
                    <div className="space-y-3">
                      <div className="flex items-start justify-between gap-3">
                        <div className="flex items-center gap-3 min-w-0">
                          <div
                            style={{
                              backgroundColor: `${m.accentColor}1a`,
                              color: m.accentColor,
                            }}
                            className="flex h-10 w-10 shrink-0 items-center justify-center rounded-2xl"
                          >
                            {renderPluginIcon(m.icon, "h-5 w-5")}
                          </div>
                          <div className="min-w-0">
                            <div className="flex flex-wrap items-center gap-2">
                              <h3 className="truncate text-sm font-extrabold text-slate-900 dark:text-white">
                                {tr(m.name)}
                              </h3>
                              <span className="rounded-md border border-slate-200 dark:border-white/10 px-1.5 py-0.2 font-mono text-[10.5px] text-slate-500 dark:text-slate-400">
                                v{m.version}
                              </span>
                              <span className="rounded-md bg-slate-100 dark:bg-white/[0.07] px-1.5 py-0.2 text-[10.5px] font-semibold text-slate-600 dark:text-slate-300">
                                {tr(plugin.sourceLabel)}
                              </span>
                            </div>
                            <div className="mt-0.5 flex flex-wrap items-center gap-2 text-[11px] text-slate-400">
                              <span className="font-mono">{m.id}</span>
                              <span>·</span>
                              <span>{tr(categoryDisplayLabel(m.category))}</span>
                              {plugin.runCount > 0 && (
                                <>
                                  <span>·</span>
                                  <span className="text-emerald-600 dark:text-emerald-400 font-semibold">
                                    {`已运行 ${plugin.runCount} 次`}
                                  </span>
                                </>
                              )}
                            </div>
                          </div>
                        </div>

                        <UiSwitch
                          checked={plugin.enabled}
                          onChange={(next) => handleToggleEnabled(plugin, next)}
                          title={plugin.enabled ? "点击停用此插件" : "点击启用此插件"}
                        />
                      </div>

                      <p className="text-xs leading-relaxed text-slate-600 dark:text-slate-300">
                        {tr(m.description)}
                      </p>

                      {m.permissions.length > 0 && (
                        <div className="flex flex-wrap items-center gap-1.5 text-[10.5px]">
                          <span className="text-slate-400">权限声明：</span>
                          {m.permissions.map((perm) => (
                            <span
                              key={perm}
                              className="rounded-md border border-slate-200/80 dark:border-white/10 bg-slate-50 dark:bg-white/[0.03] px-1.5 py-0.5 text-slate-500 dark:text-slate-300"
                            >
                              {tr(permissionDisplayLabel(perm))}
                            </span>
                          ))}
                        </div>
                      )}
                    </div>

                    <div className="mt-4 flex flex-wrap items-center justify-between gap-2 border-t border-slate-200/65 dark:border-white/[0.07] pt-3 text-xs">
                      <div className="flex items-center gap-1.5">
                        {(m.category === "batch_tool" ||
                          m.category === "reader_action" ||
                          m.category === "extractor") && (
                          <motion.button
                            type="button"
                            whileTap={{ scale: 0.96 }}
                            disabled={isRunning || !plugin.enabled}
                            onClick={() => handleRunPluginNow(plugin)}
                            className="md-active-pill md-text-accent inline-flex items-center gap-1.5 rounded-xl border px-3 py-1 font-bold hover:opacity-85 disabled:opacity-45 transition cursor-pointer"
                          >
                            {isRunning ? (
                              <Loader2 className="h-3.5 w-3.5 animate-spin" />
                            ) : (
                              <Play className="h-3.5 w-3.5 fill-current" />
                            )}
                            <span>
                              {m.id === "official.icloud-hme-suite"
                                ? "打开管理面板"
                                : m.category === "batch_tool"
                                  ? "立即运行工具"
                                  : m.category === "reader_action"
                                    ? "试用沙箱测试"
                                    : "立即重扫邮件"}
                            </span>
                          </motion.button>
                        )}

                        {m.settingsSchema.length > 0 && (
                          <button
                            type="button"
                            onClick={() => setEditingPlugin(plugin)}
                            className="inline-flex items-center gap-1 rounded-xl border border-slate-200 dark:border-white/12 bg-white dark:bg-white/[0.04] px-3 py-1 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
                          >
                            <SlidersHorizontal className="h-3.5 w-3.5" />
                            <span>参数配置</span>
                          </button>
                        )}
                      </div>

                      <div className="flex items-center gap-1.5">
                        {plugin.hasUpdate && (
                          <button
                            type="button"
                            disabled={installingId === m.id}
                            onClick={() => handleInstall(m.id, m.name)}
                            className="md-accent-gradient rounded-xl px-3 py-1 font-bold text-white cursor-pointer"
                          >
                            {`升级 v${plugin.latestVersion}`}
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => handleUninstall(plugin)}
                          className="inline-flex items-center gap-1 rounded-xl border border-transparent px-2.5 py-1 font-medium text-slate-400 hover:border-rose-500/30 hover:bg-rose-500/10 hover:text-rose-500 transition cursor-pointer"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                          <span>卸载</span>
                        </button>
                      </div>
                    </div>
                  </SpotlightCard>
                );
              })}
            </div>
          )}

          {/* 本地磁盘目录直达快捷条 */}
          <div className="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-slate-200/75 dark:border-white/[0.07] bg-slate-50/70 dark:bg-white/[0.025] px-4 py-2.5 text-xs text-slate-500 dark:text-slate-400">
            <span className="truncate">
              提示：你也可以直接把解压后的插件文件夹放入本地 plugins 目录，MailDesk 会自动识别加载
            </span>
            <div className="flex items-center gap-2 shrink-0">
              <button
                type="button"
                onClick={() => api.openPluginsDirectory(false).catch(() => {})}
                className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.05] px-2.5 py-1 font-semibold text-slate-700 dark:text-slate-200 hover:border-[var(--md-accent-border)] transition cursor-pointer"
              >
                <FolderOpen className="h-3.5 w-3.5 text-[var(--md-accent)]" />
                <span>打开本地插件目录</span>
              </button>
              <button
                type="button"
                onClick={() => api.openPluginsDirectory(true).catch(() => {})}
                className="inline-flex items-center gap-1 rounded-lg border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[0.05] px-2.5 py-1 font-semibold text-slate-700 dark:text-slate-200 hover:border-[var(--md-accent-border)] transition cursor-pointer"
              >
                <FolderOpen className="h-3.5 w-3.5 text-emerald-500" />
                <span>打开流水导出目录</span>
              </button>
            </div>
          </div>
        </div>
      )}

      {/* 二级弹窗：插件参数配置 */}
      <AnimatePresence>
        {editingPlugin && (
          <PluginSettingsModal
            plugin={editingPlugin}
            onClose={() => setEditingPlugin(null)}
            onSave={async (pid, nextSettings) => {
              const next = await api.savePluginSettings(pid, nextSettings);
              onSnapshotChange(next);
              onToast(`已保存插件「${editingPlugin.manifest.name}」的参数配置`);
            }}
          />
        )}
      </AnimatePresence>

      {/* 二级弹窗：远程订阅源管理 */}
      <AnimatePresence>
        {registryModalOpen && snapshot && (
          <RegistrySourcesModal
            snapshot={snapshot}
            onUpdated={onSnapshotChange}
            onToast={onToast}
            onClose={() => setRegistryModalOpen(false)}
          />
        )}
      </AnimatePresence>

      {/* 二级弹窗：插件沙箱执行结果 */}
      <AnimatePresence>
        {execResultState && (
          <PluginExecutionResultModal
            pluginName={execResultState.pluginName}
            pluginIcon={execResultState.pluginIcon}
            accentColor={execResultState.accentColor}
            outcome={execResultState.outcome}
            onClose={() => setExecResultState(null)}
            onToast={onToast}
          />
        )}
      </AnimatePresence>
    </div>
  );
};
