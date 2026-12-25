import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { motion } from "framer-motion";
import {
  Check,
  Copy,
  Download,
  Eye,
  EyeOff,
  FileSpreadsheet,
  FileText,
  Image as ImageIcon,
  RotateCcw,
  X,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import { api } from "../api";
import { tr, useLocale } from "../i18n/core";
import type { AttachmentPreviewPayload, MailAttachment } from "../types";
import { ModalShell, useIsModalWarmup } from "./UiPrimitives";

// ======================== 1. 邮件附件免落盘内联高清预览灯箱 ========================

export const AttachmentPreviewModal: React.FC<{
  attachment: MailAttachment;
  payload: AttachmentPreviewPayload;
  onSaveToDisk: (att: MailAttachment) => void;
  onClose: () => void;
  onToast: (msg: string) => void;
}> = ({ attachment, payload, onSaveToDisk, onClose, onToast }) => {
  useLocale();
  const [zoom, setZoom] = useState(1);
  const [copied, setCopied] = useState(false);
  const previewContainerRef = useRef<HTMLDivElement | null>(null);
  const imgRef = useRef<HTMLImageElement | null>(null);
  const [naturalSize, setNaturalSize] = useState<{ w: number; h: number }>({
    w: 0,
    h: 0,
  });
  const [containerInnerSize, setContainerInnerSize] = useState<{
    w: number;
    h: number;
  }>({ w: 0, h: 0 });
  const [canPan, setCanPan] = useState(false);
  const [isPanning, setIsPanning] = useState(false);
  const panSessionRef = useRef<{
    startX: number;
    startY: number;
    scrollLeft: number;
    scrollTop: number;
  } | null>(null);

  useEffect(() => {
    setZoom(1);
    setNaturalSize({ w: 0, h: 0 });
    setCanPan(false);
    setIsPanning(false);
    panSessionRef.current = null;
  }, [payload.dataUrl, payload.filename]);

  const measureContainer = useCallback(() => {
    const el = previewContainerRef.current;
    if (!el) return;
    const style = window.getComputedStyle(el);
    const padX =
      (parseFloat(style.paddingLeft) || 0) +
      (parseFloat(style.paddingRight) || 0);
    const padY =
      (parseFloat(style.paddingTop) || 0) +
      (parseFloat(style.paddingBottom) || 0);
    const availW = Math.max(0, el.clientWidth - padX);
    const availH = Math.max(0, el.clientHeight - padY);
    setContainerInnerSize((prev) =>
      prev.w === availW && prev.h === availH ? prev : { w: availW, h: availH },
    );
    const overflows =
      el.scrollWidth > el.clientWidth + 1 ||
      el.scrollHeight > el.clientHeight + 1;
    setCanPan((prev) => (prev === overflows ? prev : overflows));
  }, []);

  useEffect(() => {
    if (payload.kind !== "image") return;
    const el = previewContainerRef.current;
    if (!el) return;
    measureContainer();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => {
      measureContainer();
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, [measureContainer, payload.kind, payload.dataUrl]);

  const baseDisplayWidth = useMemo(() => {
    if (naturalSize.w <= 0 || naturalSize.h <= 0) return 0;
    if (containerInnerSize.w <= 0 || containerInnerSize.h <= 0) {
      return naturalSize.w;
    }
    const fitScale = Math.min(
      1,
      containerInnerSize.w / naturalSize.w,
      containerInnerSize.h / naturalSize.h,
    );
    return Math.max(48, Math.round(naturalSize.w * fitScale));
  }, [containerInnerSize.h, containerInnerSize.w, naturalSize.h, naturalSize.w]);

  const renderedImageWidth = useMemo(() => {
    if (baseDisplayWidth <= 0) return 0;
    return Math.max(48, Math.round(baseDisplayWidth * zoom));
  }, [baseDisplayWidth, zoom]);

  useLayoutEffect(() => {
    if (payload.kind !== "image") return;
    const el = previewContainerRef.current;
    if (!el) return;
    const overflows =
      el.scrollWidth > el.clientWidth + 1 ||
      el.scrollHeight > el.clientHeight + 1;
    setCanPan(overflows);
  }, [payload.kind, renderedImageWidth, containerInnerSize]);

  useEffect(() => {
    if (!isPanning) return;
    const onMouseMove = (ev: MouseEvent) => {
      const session = panSessionRef.current;
      const el = previewContainerRef.current;
      if (!session || !el) return;
      if ((ev.buttons & 1) !== 1) {
        panSessionRef.current = null;
        setIsPanning(false);
        return;
      }
      el.scrollLeft = session.scrollLeft - (ev.clientX - session.startX);
      el.scrollTop = session.scrollTop - (ev.clientY - session.startY);
    };
    const endPan = () => {
      panSessionRef.current = null;
      setIsPanning(false);
    };
    window.addEventListener("mousemove", onMouseMove, true);
    window.addEventListener("mouseup", endPan, true);
    window.addEventListener("blur", endPan);
    return () => {
      window.removeEventListener("mousemove", onMouseMove, true);
      window.removeEventListener("mouseup", endPan, true);
      window.removeEventListener("blur", endPan);
    };
  }, [isPanning]);

  const handleCanvasMouseDown = (e: React.MouseEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    const el = previewContainerRef.current;
    if (!el) return;
    const overflows =
      el.scrollWidth > el.clientWidth + 1 ||
      el.scrollHeight > el.clientHeight + 1;
    if (!overflows) return;
    e.preventDefault();
    e.stopPropagation();
    panSessionRef.current = {
      startX: e.clientX,
      startY: e.clientY,
      scrollLeft: el.scrollLeft,
      scrollTop: el.scrollTop,
    };
    setIsPanning(true);
  };

  const adjustZoom = (updater: (prev: number) => number) => {
    setZoom((z) => {
      const next = updater(z);
      return Math.min(4, Math.max(0.25, Number(next.toFixed(2))));
    });
  };

  useEffect(() => {
    if (payload.kind !== "image") return;
    const el = previewContainerRef.current;
    if (!el) return;
    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) return;
      e.preventDefault();
      const delta = e.deltaY < 0 ? 0.15 : -0.15;
      setZoom((z) =>
        Math.min(4, Math.max(0.25, Number((z + delta).toFixed(2)))),
      );
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      el.removeEventListener("wheel", onWheel);
    };
  }, [payload.kind, payload.dataUrl]);

  const sizeLabel = useMemo(() => {
    const b = payload.sizeBytes || attachment.size || 0;
    if (b < 1024) return `${b} B`;
    if (b < 1024 * 1024) return `${(b / 1024).toFixed(1)} KB`;
    return `${(b / (1024 * 1024)).toFixed(2)} MB`;
  }, [attachment.size, payload.sizeBytes]);

  const lineCount = useMemo(() => {
    if (payload.kind !== "text" || !payload.textContent) return 0;
    return payload.textContent.split(/\r?\n/).length;
  }, [payload.kind, payload.textContent]);

  const handleCopyText = async () => {
    if (!payload.textContent) return;
    try {
      await api.writeClipboardText(payload.textContent, false);
      setCopied(true);
      onToast("附件文本内容已复制到剪贴板");
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      onToast("复制失败");
    }
  };

  return (
    <ModalShell
      onClose={onClose}
      zIndexClass="z-[60]"
      maxWidthPx={840}
      heightClass="h-[min(calc(620px*var(--md-scale,1)),88vh)]"
    >
      {/* 顶栏 */}
      <div className="flex items-center justify-between gap-3 border-b border-slate-200/75 dark:border-white/[0.08] px-4 py-2.5 shrink-0">
        <div className="flex items-center gap-2.5 min-w-0">
          <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-xl bg-sky-500/12 text-sky-600 dark:text-sky-300">
            {payload.kind === "image" ? (
              <ImageIcon className="h-4 w-4" />
            ) : (
              <FileText className="h-4 w-4" />
            )}
          </div>
          <div className="min-w-0">
            <div
              data-no-i18n="true"
              className="md-fs-sm font-extrabold text-slate-900 dark:text-white truncate"
            >
              {payload.filename}
            </div>
            <div className="md-fs-2xs text-slate-400">
              <span data-no-i18n="true">{`${payload.contentType} · ${sizeLabel}`}</span>
              {payload.kind === "text" ? (
                <span>{` · 共 ${lineCount} 行`}</span>
              ) : null}
              {payload.truncated ? (
                <span>（大文件仅预览前 256 KB）</span>
              ) : null}
            </div>
          </div>
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          {payload.kind === "image" && (
            <div className="inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 bg-slate-50/80 dark:bg-white/[0.04] px-1.5 py-0.5 text-xs">
              <button
                type="button"
                onClick={() => adjustZoom((z) => z - 0.25)}
                title="缩小"
                className="rounded-md p-1 text-slate-500 hover:bg-slate-200/70 dark:hover:bg-white/10 hover:text-slate-800 dark:hover:text-white cursor-pointer"
              >
                <ZoomOut className="h-3.5 w-3.5" />
              </button>
              <span className="w-11 text-center font-bold tabular-nums text-slate-700 dark:text-slate-200">
                {Math.round(zoom * 100)}%
              </span>
              <button
                type="button"
                onClick={() => adjustZoom((z) => z + 0.25)}
                title="放大"
                className="rounded-md p-1 text-slate-500 hover:bg-slate-200/70 dark:hover:bg-white/10 hover:text-slate-800 dark:hover:text-white cursor-pointer"
              >
                <ZoomIn className="h-3.5 w-3.5" />
              </button>
              {zoom !== 1 && (
                <button
                  type="button"
                  onClick={() => setZoom(1)}
                  title="重置 100% 比例"
                  className="rounded-md p-1 text-slate-400 hover:text-slate-800 dark:hover:text-white cursor-pointer"
                >
                  <RotateCcw className="h-3 w-3" />
                </button>
              )}
            </div>
          )}

          {payload.kind === "text" && (
            <motion.button
              type="button"
              whileTap={{ scale: 0.96 }}
              onClick={handleCopyText}
              className="md-fs-xs inline-flex items-center gap-1 rounded-xl border border-slate-200/85 dark:border-white/10 bg-white/90 dark:bg-white/[0.05] px-2.5 py-1.5 font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-white/10 transition cursor-pointer"
            >
              {copied ? (
                <>
                  <Check className="h-3.5 w-3.5 text-emerald-500" />
                  <span className="text-emerald-600 dark:text-emerald-300">
                    已复制
                  </span>
                </>
              ) : (
                <>
                  <Copy className="h-3.5 w-3.5" />
                  <span>复制全文</span>
                </>
              )}
            </motion.button>
          )}

          <motion.button
            type="button"
            whileTap={{ scale: 0.96 }}
            onClick={() => onSaveToDisk(attachment)}
            className="md-accent-gradient md-fs-xs inline-flex items-center gap-1 rounded-xl px-3 py-1.5 font-bold text-white shadow-2xs cursor-pointer"
          >
            <Download className="h-3.5 w-3.5" />
            另存为
          </motion.button>

          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 transition cursor-pointer"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      {/* 主体预览画布 */}
      {payload.kind === "image" ? (
        <div
          ref={previewContainerRef}
          data-no-drag
          onMouseDown={handleCanvasMouseDown}
          className={`flex-1 min-h-0 overflow-auto p-4 flex bg-slate-900/[0.04] dark:bg-black/35 select-none ${
            canPan
              ? isPanning
                ? "cursor-grabbing"
                : "cursor-grab active:cursor-grabbing"
              : ""
          }`}
        >
          <div className="m-auto shrink-0">
            <img
              ref={imgRef}
              src={payload.dataUrl}
              alt={payload.filename}
              draggable={false}
              onLoad={(e) => {
                const el = e.currentTarget;
                setNaturalSize({
                  w: el.naturalWidth || 600,
                  h: el.naturalHeight || 400,
                });
                measureContainer();
              }}
              style={
                renderedImageWidth > 0
                  ? { width: `${renderedImageWidth}px`, height: "auto" }
                  : undefined
              }
              className={
                renderedImageWidth > 0
                  ? "block max-w-none max-h-none rounded-xl shadow-lg select-none"
                  : "block max-h-full max-w-full rounded-xl object-contain shadow-lg select-none"
              }
            />
          </div>
        </div>
      ) : (
        <div className="flex-1 min-h-0 overflow-auto bg-slate-50/70 dark:bg-black/25 p-4">
          <pre
            data-no-i18n="true"
            className="md-fs-xs font-mono leading-relaxed whitespace-pre-wrap break-words text-slate-800 dark:text-slate-200 select-text"
          >
            {payload.textContent}
          </pre>
        </div>
      )}
    </ModalShell>
  );
};

// ======================== 2. 自定义模板与免存盘一键复制凭据导出面板 ========================

type ExportTemplateKey =
  | "standard_quad"
  | "email_secret_colon"
  | "email_secret_dash"
  | "with_2fa_note"
  | "oauth_only"
  | "tsv_excel";

const EXPORT_TEMPLATES: Array<{
  id: ExportTemplateKey;
  title: string;
  example: string;
}> = [
  {
    id: "standard_quad",
    title: "标准无损全量串",
    example: "邮箱----密码----ClientID----RefreshToken",
  },
  {
    id: "email_secret_colon",
    title: "精简账密 (冒号)",
    example: "邮箱:密码",
  },
  {
    id: "email_secret_dash",
    title: "精简账密 (分隔符)",
    example: "邮箱----密码",
  },
  {
    id: "with_2fa_note",
    title: "含 2FA 密钥与备注",
    example: "邮箱----密码----2FA----Token----备注",
  },
  {
    id: "oauth_only",
    title: "纯 OAuth 令牌串",
    example: "邮箱----ClientID----RefreshToken",
  },
  {
    id: "tsv_excel",
    title: "Excel / 飞书分列表格",
    example: "Tab 分列含表头，复制后可直接粘贴进表格",
  },
];

function maskPreviewLine(
  line: string,
  idx: number,
  isTsv: boolean,
  effectiveSep: string,
): string {
  if (isTsv && idx === 0) return line;
  const sep = isTsv ? "\t" : effectiveSep || "----";
  const parts = line.split(sep);
  if (parts.length <= 1) return line;
  return parts
    .map((p, i) => {
      if (i === 0 || !p) return p;
      if (p.length <= 6) return "••••••";
      return `${p.slice(0, 4)}••••${p.slice(-3)}`;
    })
    .join(sep);
}

export const CredentialExportModal: React.FC<{
  accountIds: number[] | null;
  scopeLabel: string;
  totalCount: number;
  onClose: () => void;
  onToast: (msg: string) => void;
}> = ({ accountIds, scopeLabel, totalCount, onClose, onToast }) => {
  useLocale();
  const isWarmup = useIsModalWarmup();
  const [template, setTemplate] = useState<ExportTemplateKey>("standard_quad");
  const [customSep, setCustomSep] = useState("----");
  const [renderedText, setRenderedText] = useState("");
  const [loading, setLoading] = useState(false);
  // 默认小眼睛隐藏明文预览，符合全局隐私规范
  const [revealPlain, setRevealPlain] = useState(false);
  const [copied, setCopied] = useState(false);

  const allowCustomSep =
    template !== "email_secret_colon" && template !== "tsv_excel";
  const effectiveSep =
    template === "tsv_excel"
      ? "\t"
      : allowCustomSep
        ? customSep || "----"
        : ":";

  useEffect(() => {
    if (isWarmup) return;
    let cancelled = false;
    setLoading(true);
    api
      .renderAccountsExport(
        accountIds,
        template,
        allowCustomSep ? customSep || "----" : undefined,
      )
      .then((txt) => {
        if (!cancelled) setRenderedText(txt);
      })
      .catch((e) => {
        if (!cancelled) onToast(`渲染凭据失败：${String(e)}`);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [accountIds, allowCustomSep, customSep, isWarmup, onToast, template]);

  const previewInfo = useMemo(() => {
    if (!renderedText) return { body: "", hiddenLines: 0 };
    const lines = renderedText.split("\n");
    const sample = lines.slice(0, 60);
    const body = revealPlain
      ? sample.join("\n")
      : sample
          .map((l, idx) =>
            maskPreviewLine(l, idx, template === "tsv_excel", effectiveSep),
          )
          .join("\n");
    return {
      body,
      hiddenLines: Math.max(0, lines.length - 60),
    };
  }, [effectiveSep, renderedText, revealPlain, template]);

  const handleCopyAll = async () => {
    if (!renderedText) return;
    try {
      await api.writeClipboardText(renderedText, true);
      setCopied(true);
      onToast(`已将 ${totalCount} 个账号凭据复制到剪贴板`);
      window.setTimeout(() => setCopied(false), 1600);
    } catch {
      onToast("复制失败");
    }
  };

  const handleSaveFile = async () => {
    if (!renderedText) return;
    const ext = template === "tsv_excel" ? "tsv" : "txt";
    const target = await saveDialog({
      defaultPath: `maildesk-credentials-${totalCount}.${ext}`,
      filters: [
        {
          name: tr(
            ext === "tsv"
              ? "制表符表格 (.tsv / .txt)"
              : "账号凭据文本 (.txt)",
          ),
          extensions: ext === "tsv" ? ["tsv", "txt"] : ["txt"],
        },
      ],
    });
    if (!target) return;
    try {
      await api.saveRenderedExportFile(target, renderedText);
      onToast(`已导出 ${totalCount} 个账号凭据至 ${target}`);
      onClose();
    } catch (e) {
      onToast(String(e));
    }
  };

  return (
    <ModalShell onClose={onClose} maxWidthPx={680}>
      {/* 顶栏 */}
      <div className="flex items-center justify-between border-b border-slate-200/75 dark:border-white/[0.08] px-4 py-3 shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-xl bg-indigo-500/12 text-indigo-600 dark:text-indigo-300">
            <FileSpreadsheet className="h-4 w-4" />
          </div>
          <div className="min-w-0">
            <div className="md-fs-base font-extrabold text-slate-900 dark:text-white leading-tight">
              自定义格式导出与复制凭据
            </div>
            <div className="md-fs-2xs text-slate-400">
              {`当前范围：${scopeLabel}（共 ${totalCount} 个账号，包含已自动刷新的最新 Refresh Token）`}
            </div>
          </div>
        </div>
        <button
          type="button"
          onClick={onClose}
          className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 transition cursor-pointer shrink-0"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="flex-1 min-h-0 overflow-y-auto p-4 space-y-3 text-xs">
        {/* 6 款格式模板卡片 */}
        <div className="grid grid-cols-2 sm:grid-cols-3 gap-2">
          {EXPORT_TEMPLATES.map((tpl) => {
            const active = template === tpl.id;
            return (
              <button
                key={tpl.id}
                type="button"
                onClick={() => setTemplate(tpl.id)}
                className={`rounded-2xl border p-2.5 text-left transition cursor-pointer ${
                  active
                    ? "md-active-pill shadow-2xs"
                    : "border-slate-200/80 dark:border-white/10 bg-slate-50/50 dark:bg-white/[0.025] hover:bg-slate-100/70 dark:hover:bg-white/[0.05]"
                }`}
              >
                <div
                  className={`font-bold ${
                    active
                      ? "md-text-accent"
                      : "text-slate-800 dark:text-slate-100"
                  }`}
                >
                  {tpl.title}
                </div>
                <div className="md-fs-2xs text-slate-400 font-mono truncate mt-0.5">
                  {tpl.example}
                </div>
              </button>
            );
          })}
        </div>

        {/* 分隔符快捷选择与明文小眼睛预览开关 */}
        <div className="flex flex-wrap items-center justify-between gap-2">
          {allowCustomSep ? (
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="md-fs-xs font-semibold text-slate-500 dark:text-slate-400">
                字段分隔符：
              </span>
              {["----", ":", "|", " | ", ","].map((presetSep) => (
                <button
                  key={presetSep}
                  type="button"
                  data-no-i18n={presetSep === " | " ? undefined : "true"}
                  onClick={() => setCustomSep(presetSep)}
                  className={`md-fs-2xs rounded-lg border px-2 py-0.5 font-mono font-bold transition cursor-pointer ${
                    customSep === presetSep
                      ? "md-active-pill md-text-accent"
                      : "border-slate-200/80 dark:border-white/10 bg-white/80 dark:bg-white/[0.04] text-slate-600 dark:text-slate-300"
                  }`}
                >
                  {presetSep === " | " ? "空格|空格" : presetSep}
                </button>
              ))}
              <input
                value={customSep}
                onChange={(e) => setCustomSep(e.target.value)}
                placeholder="自定义"
                className="md-input w-16 rounded-lg border border-slate-200/80 dark:border-white/10 bg-white dark:bg-white/[0.04] px-2 py-0.5 text-center font-mono text-xs"
              />
            </div>
          ) : (
            <span className="md-fs-2xs text-slate-400">
              {template === "tsv_excel"
                ? "点击下方「一键复制全部」后，可直接打开 Excel 或飞书表格按 Ctrl+V 自动分列"
                : "标准英文冒号分隔账号与密码"}
            </span>
          )}

          <button
            type="button"
            onClick={() => setRevealPlain((v) => !v)}
            className="md-fs-xs inline-flex items-center gap-1 rounded-xl border border-slate-200/80 dark:border-white/10 bg-white/85 dark:bg-white/[0.04] px-2.5 py-1 font-semibold text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
          >
            {revealPlain ? (
              <>
                <Eye className="h-3.5 w-3.5 md-text-accent" />
                <span>隐藏预览掩码</span>
              </>
            ) : (
              <>
                <EyeOff className="h-3.5 w-3.5" />
                <span>查看明文预览</span>
              </>
            )}
          </button>
        </div>

        {/* 实时输出预览框 */}
        <div className="min-h-[7rem] max-h-44 overflow-auto rounded-2xl border border-slate-200/80 dark:border-white/[0.08] bg-slate-950/[0.03] dark:bg-black/30 p-3">
          {loading ? (
            <div className="text-slate-400">正在生成格式化凭据…</div>
          ) : previewInfo.body ? (
            <>
              <pre
                data-no-i18n="true"
                className="md-fs-xs font-mono leading-relaxed whitespace-pre text-slate-700 dark:text-slate-200 select-text"
              >
                {previewInfo.body}
              </pre>
              {previewInfo.hiddenLines > 0 && (
                <div className="mt-1.5 md-fs-2xs text-slate-400">
                  {`…（其余 ${previewInfo.hiddenLines} 行将在复制或保存时完整输出）`}
                </div>
              )}
            </>
          ) : (
            <div className="text-slate-400">暂无可导出的账号数据</div>
          )}
        </div>
      </div>

      {/* 底部双主操作 */}
      <div className="flex flex-wrap items-center justify-between gap-2 border-t border-slate-200/75 dark:border-white/[0.08] bg-slate-50/50 dark:bg-white/[0.02] px-4 py-2.5 text-xs shrink-0">
        <button
          type="button"
          onClick={onClose}
          className="rounded-xl px-3.5 py-1.5 font-semibold text-slate-500 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
        >
          关闭
        </button>
        <div className="flex flex-wrap items-center gap-2">
          <motion.button
            type="button"
            whileTap={{ scale: 0.96 }}
            disabled={!renderedText || loading}
            onClick={handleCopyAll}
            className="inline-flex items-center gap-1.5 rounded-xl border border-emerald-500/35 bg-emerald-500/12 px-3.5 py-1.5 font-bold text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/20 disabled:opacity-40 transition cursor-pointer"
          >
            {copied ? (
              <>
                <Check className="h-3.5 w-3.5 stroke-[2.75]" />
                <span>{`已复制全部 (${totalCount})`}</span>
              </>
            ) : (
              <>
                <Copy className="h-3.5 w-3.5" />
                <span>一键复制全部</span>
              </>
            )}
          </motion.button>

          <motion.button
            type="button"
            whileTap={{ scale: 0.96 }}
            disabled={!renderedText || loading}
            onClick={handleSaveFile}
            className="md-accent-gradient inline-flex items-center gap-1.5 rounded-xl px-4 py-1.5 font-bold text-white shadow-2xs disabled:opacity-40 cursor-pointer"
          >
            <Download className="h-3.5 w-3.5" />
            <span>另存为文件</span>
          </motion.button>
        </div>
      </div>
    </ModalShell>
  );
};
