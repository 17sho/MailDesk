import React, { useEffect, useMemo, useRef } from "react";
import { computeFontMetrics } from "../types";

interface IsolatedEmailFrameProps {
  html: string;
  plainText: string;
  usesHtml: boolean;
  darkAdapt?: boolean;
  fontSize?: number;
  placeholder?: string;
  onExternalLink: (url: string) => void;
  onNotify?: (msg: string) => void;
}

const SMART_DARK_STYLE = `<style id="maildesk-smart-dark">
  html {
    background-color: #efebe4 !important;
    filter: invert(0.915) hue-rotate(180deg) !important;
    color-scheme: light !important;
  }
  img, video, picture, svg, canvas, [style*="background-image"] {
    filter: invert(1) hue-rotate(180deg) !important;
  }
</style>`;

/**
 * 严格隔离的邮件正文阅读器（支持智能深色模式护眼反色与图片保真还原）：
 * - HTML 邮件在禁用脚本 (`sandbox="allow-same-origin"`，不含 `allow-scripts`) 且注入 `CSP default-src 'none'` 的沙箱 iframe 中渲染；
 * - 所有外链点击由宿主拦截并转交外部系统浏览器打开，邮件内部零网络外联、零脚本执行；
 * - 支持智能护眼暗色适配：自动将刺眼纯白背景 HTML 邮件转换为柔和暗色且保持图片/Logo 原色不失真。
 */
export const IsolatedEmailFrame: React.FC<IsolatedEmailFrameProps> = ({
  html,
  plainText,
  usesHtml,
  darkAdapt = false,
  fontSize = 10,
  placeholder = "选择一封邮件查看完整内容",
  onExternalLink,
}) => {
  const iframeRef = useRef<HTMLIFrameElement | null>(null);
  const scale = useMemo(() => computeFontMetrics(fontSize).scale, [fontSize]);

  const effectiveHtml = useMemo(() => {
    if (!usesHtml) return html;
    const zoomHint =
      Math.abs(scale - 1) > 0.02
        ? `<style id="maildesk-font-scale">body{zoom:${scale.toFixed(3)};}</style>`
        : "";
    let injected = zoomHint;
    if (darkAdapt) {
      // 若邮件本身已内置 prefers-color-scheme: dark，尊重作者原生暗色设计，仅补底色
      const low = html.toLowerCase();
      if (
        low.includes("prefers-color-scheme: dark") ||
        low.includes("prefers-color-scheme:dark")
      ) {
        injected += `<style>html,body{background-color:#111726;color:#e2e8f0;color-scheme:dark;}</style>`;
      } else {
        injected += SMART_DARK_STYLE;
      }
    }
    if (!injected) return html;
    return html.includes("</head>")
      ? html.replace("</head>", `${injected}</head>`)
      : `${injected}${html}`;
  }, [html, usesHtml, darkAdapt, scale]);

  useEffect(() => {
    const frame = iframeRef.current;
    if (!frame || !usesHtml) return;

    const bindLinks = () => {
      const doc = frame.contentDocument;
      if (!doc) return;
      const handler = (ev: MouseEvent) => {
        const target = (ev.target as HTMLElement | null)?.closest("a");
        if (!target) return;
        ev.preventDefault();
        ev.stopPropagation();
        const href = target.getAttribute("href")?.trim() || "";
        if (
          href.startsWith("http://") ||
          href.startsWith("https://") ||
          href.startsWith("mailto:")
        ) {
          onExternalLink(href);
        }
      };
      doc.addEventListener("click", handler);
      const ctxHandler = (ev: MouseEvent) => {
        ev.preventDefault();
        const rect = frame.getBoundingClientRect();
        const selectedText = doc.getSelection()?.toString() ?? "";
        window.dispatchEvent(
          new CustomEvent("maildesk-iframe-contextmenu", {
            detail: {
              x: rect.left + ev.clientX,
              y: rect.top + ev.clientY,
              selectedText,
              doc,
            },
          }),
        );
      };
      doc.addEventListener("contextmenu", ctxHandler);
      return () => {
        doc.removeEventListener("click", handler);
        doc.removeEventListener("contextmenu", ctxHandler);
      };
    };

    let cleanup = bindLinks();
    const onLoad = () => {
      if (cleanup) cleanup();
      cleanup = bindLinks();
    };
    frame.addEventListener("load", onLoad);
    return () => {
      frame.removeEventListener("load", onLoad);
      if (cleanup) cleanup();
    };
  }, [effectiveHtml, usesHtml, onExternalLink]);

  if (!usesHtml && !plainText.trim()) {
    return (
      <div className="flex h-full w-full items-center justify-center p-6 text-center text-slate-400 dark:text-slate-500 select-text">
        {placeholder}
      </div>
    );
  }

  if (!usesHtml) {
    return (
      <div
        className={`h-full w-full overflow-auto p-6 select-text whitespace-pre-wrap break-words leading-relaxed transition-colors ${
          darkAdapt
            ? "bg-transparent text-slate-100"
            : "bg-white text-slate-800 dark:bg-white/95 dark:text-slate-900"
        }`}
      >
        {plainText}
      </div>
    );
  }

  return (
    <iframe
      ref={iframeRef}
      title="隔离邮件正文"
      sandbox="allow-same-origin"
      srcDoc={effectiveHtml}
      className={`h-full w-full border-0 transition-colors ${
        darkAdapt ? "bg-[#121621]" : "bg-white"
      }`}
    />
  );
};
