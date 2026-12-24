import React, { useEffect, useMemo, useRef, useState } from "react";
import { computeFontMetrics, type ThemeId } from "../types";
import { CopyChip } from "./UiPrimitives";

interface IsolatedEmailFrameProps {
  /** 同一封信标识（如 `${messageId}:${isTranslated}`）：后台远程图补齐时保持不变，触发无刷新 DOM 原地换图 */
  messageKey?: string | number;
  html: string;
  plainText: string;
  usesHtml: boolean;
  darkAdapt?: boolean;
  themeId?: ThemeId;
  fontSize?: number;
  matchedCodes?: string[];
  highlightKeyword?: string;
  placeholder?: string;
  onExternalLink: (url: string) => void;
  onNotify?: (msg: string) => void;
}

const SCROLLBAR_STYLE = `<style id="maildesk-scrollbar">
  ::-webkit-scrollbar { width: 5px; height: 5px; }
  ::-webkit-scrollbar-track { background: transparent; }
  ::-webkit-scrollbar-corner { background: transparent; }
  ::-webkit-scrollbar-thumb { background: rgba(128, 138, 154, 0.3); border-radius: 9999px; }
  ::-webkit-scrollbar-thumb:hover { background: rgba(100, 116, 139, 0.58); }
</style>`;

/**
 * 根据当前激活的深色主题，精确求解 CSS `invert(k) + hue-rotate(180deg)` W3C 亮度矩阵的数学逆变换底色：
 * （注意：`invert` 自身已翻转色相 180°，叠加 `hue-rotate(180deg)` 后会还原输入底色的冷暖色相倾向；
 *   因此输入必须采用与目标深色面板同色相的冷晶蓝 / 极光薄荷 / 星云淡紫底色，彻底消除旧版暖米底色反色后发黄发褐的色差断层。）
 */
function buildSmartDarkStyle(themeId: string): {
  css: string;
  nativeDarkBg: string;
  hostBgClass: string;
} {
  switch (themeId) {
    case "aurora":
      return {
        css: `<style id="maildesk-smart-dark">
          html { background-color: #e9faf5 !important; filter: invert(0.958) hue-rotate(180deg) !important; color-scheme: light !important; }
          body { background-color: transparent !important; }
          img, video, picture, svg, canvas, mark[data-md-hl], [style*="background-image"] { filter: invert(1) hue-rotate(180deg) !important; }
        </style>`,
        nativeDarkBg: "#061612",
        hostBgClass: "bg-[#061612]",
      };
    case "amethyst":
      return {
        css: `<style id="maildesk-smart-dark">
          html { background-color: #f4edff !important; filter: invert(0.96) hue-rotate(180deg) !important; color-scheme: light !important; }
          body { background-color: transparent !important; }
          img, video, picture, svg, canvas, mark[data-md-hl], [style*="background-image"] { filter: invert(1) hue-rotate(180deg) !important; }
        </style>`,
        nativeDarkBg: "#100a1e",
        hostBgClass: "bg-[#100a1e]",
      };
    case "oled":
      return {
        css: `<style id="maildesk-smart-dark">
          html { background-color: #ffffff !important; filter: invert(0.985) hue-rotate(180deg) !important; color-scheme: light !important; }
          body { background-color: transparent !important; }
          img, video, picture, svg, canvas, mark[data-md-hl], [style*="background-image"] { filter: invert(1) hue-rotate(180deg) !important; }
        </style>`,
        nativeDarkBg: "#000000",
        hostBgClass: "bg-black",
      };
    default:
      return {
        css: `<style id="maildesk-smart-dark">
          html { background-color: #edf5ff !important; filter: invert(0.956) hue-rotate(180deg) !important; color-scheme: light !important; }
          body { background-color: transparent !important; }
          img, video, picture, svg, canvas, mark[data-md-hl], [style*="background-image"] { filter: invert(1) hue-rotate(180deg) !important; }
        </style>`,
        nativeDarkBg: "#0b101b",
        hostBgClass: "bg-[#0b101b]",
      };
  }
}

/** 在沙箱 iframe 文档中无损高亮匹配关键词并平滑滚动至首处命中（切换词时自动还原原始文本节点） */
function applyIframeKeywordHighlights(doc: Document, rawKeyword?: string): void {
  const body = doc.body;
  if (!body) return;
  const oldMarks = Array.from(body.querySelectorAll("mark[data-md-hl]"));
  for (const m of oldMarks) {
    const parent = m.parentNode;
    if (parent) {
      parent.replaceChild(doc.createTextNode(m.textContent || ""), m);
      parent.normalize();
    }
  }
  const kw = (rawKeyword || "").trim();
  if (!kw) return;
  const escaped = kw.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const rx = new RegExp(`(${escaped})`, "gi");

  const walker = doc.createTreeWalker(body, NodeFilter.SHOW_TEXT);
  const textNodes: Text[] = [];
  let cur = walker.nextNode();
  while (cur) {
    const pTag = cur.parentElement?.tagName;
    if (
      pTag !== "SCRIPT" &&
      pTag !== "STYLE" &&
      pTag !== "NOSCRIPT" &&
      pTag !== "MARK" &&
      cur.nodeValue &&
      rx.test(cur.nodeValue)
    ) {
      textNodes.push(cur as Text);
    }
    rx.lastIndex = 0;
    cur = walker.nextNode();
  }

  let firstMark: HTMLElement | null = null;
  for (const tn of textNodes.slice(0, 180)) {
    const val = tn.nodeValue || "";
    const parts = val.split(rx);
    if (parts.length <= 1) continue;
    const frag = doc.createDocumentFragment();
    for (let i = 0; i < parts.length; i++) {
      const s = parts[i];
      if (!s) continue;
      if (i % 2 === 1) {
        const mark = doc.createElement("mark");
        mark.setAttribute("data-md-hl", "1");
        mark.style.cssText =
          "background:#fde047;color:#0f172a;padding:0 2px;border-radius:3px;font-weight:700;";
        mark.textContent = s;
        if (!firstMark) firstMark = mark;
        frag.appendChild(mark);
      } else {
        frag.appendChild(doc.createTextNode(s));
      }
    }
    tn.parentNode?.replaceChild(frag, tn);
  }
  if (firstMark) {
    firstMark.scrollIntoView({ behavior: "smooth", block: "center" });
  }
}

/** 将纯文本邮件中的网址、提取到的验证码与查找高亮词拆分为可交互片段 */
function renderEnhancedPlainText(
  text: string,
  codes: string[],
  onExternalLink: (url: string) => void,
  onNotify?: (msg: string) => void,
  highlightKeyword?: string,
  forceLightSurface: boolean = false,
): React.ReactNode {
  const cleanCodes = Array.from(
    new Set(codes.map((c) => c.trim()).filter((c) => c.length >= 4)),
  );
  const escapedCodes = cleanCodes.map((c) =>
    c.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"),
  );
  const kw = (highlightKeyword || "").trim();
  const escapedKw = kw ? kw.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") : "";
  const urlSource = "https?:\\/\\/[^\\s<>\"'）)】]+";
  const branches = [urlSource, ...escapedCodes];
  if (escapedKw) branches.push(escapedKw);
  const combined = new RegExp(`(${branches.join("|")})`, "gi");

  const codeLowerSet = new Set(cleanCodes.map((c) => c.toLowerCase()));
  const kwLower = kw.toLowerCase();
  const parts = text.split(combined);
  return parts.map((seg, i) => {
    if (!seg) return null;
    const lowSeg = seg.toLowerCase();
    if (lowSeg.startsWith("http://") || lowSeg.startsWith("https://")) {
      const trailMatch = /[.,;:!?。，；！？]+$/.exec(seg);
      const cleanUrl = trailMatch ? seg.slice(0, -trailMatch[0].length) : seg;
      const trailPunct = trailMatch ? trailMatch[0] : "";
      if (!cleanUrl) return <React.Fragment key={i}>{seg}</React.Fragment>;
      return (
        <React.Fragment key={i}>
          <a
            href={cleanUrl}
            onClick={(e) => {
              e.preventDefault();
              onExternalLink(cleanUrl);
            }}
            title={`在系统默认浏览器打开：${cleanUrl}`}
            className="md-text-accent underline decoration-current/45 underline-offset-2 hover:decoration-current break-all cursor-pointer"
          >
            {cleanUrl}
          </a>
          {trailPunct}
        </React.Fragment>
      );
    }
    if (codeLowerSet.has(lowSeg)) {
      return (
        <span key={i} className="mx-0.5 inline-block align-baseline">
          <CopyChip
            compact
            forceLightSurface={forceLightSurface}
            value={seg}
            onCopied={(v) => onNotify?.(`已复制验证码 ${v}`)}
          />
        </span>
      );
    }
    if (kwLower && lowSeg === kwLower) {
      return (
        <mark
          key={i}
          data-md-hl="1"
          className="rounded bg-yellow-300 px-0.5 font-bold text-slate-900"
        >
          {seg}
        </mark>
      );
    }
    return <React.Fragment key={i}>{seg}</React.Fragment>;
  });
}

/**
 * 严格隔离的邮件正文阅读器（支持 8 主题底色无缝衔接、沉浸式细滚动条与远程图片零闪烁原地热替换）：
 * - HTML 邮件在禁用脚本 (`sandbox="allow-same-origin"`，不含 `allow-scripts`) 且注入 `CSP default-src 'none'` 的沙箱 iframe 中渲染；
 * - 所有外链点击由宿主拦截并转交外部系统浏览器打开，邮件内部零网络外联、零脚本执行；
 * - 同一封邮件后台补齐远程图片时，直接通过 `contentDocument` 原地替换 `<img src>`，零白闪、不丢失阅读滚动位置。
 */
export const IsolatedEmailFrame: React.FC<IsolatedEmailFrameProps> = ({
  messageKey,
  html,
  plainText,
  usesHtml,
  darkAdapt = false,
  themeId,
  fontSize = 10,
  matchedCodes = [],
  highlightKeyword,
  placeholder = "选择一封邮件查看完整内容",
  onExternalLink,
  onNotify,
}) => {
  const iframeRef = useRef<HTMLIFrameElement | null>(null);
  const plainRef = useRef<HTMLDivElement | null>(null);
  const scale = useMemo(() => computeFontMetrics(fontSize).scale, [fontSize]);

  const resolvedThemeId =
    themeId ||
    (typeof document !== "undefined"
      ? document.documentElement.getAttribute("data-theme") || "obsidian"
      : "obsidian");
  const darkPreset = useMemo(
    () => buildSmartDarkStyle(resolvedThemeId),
    [resolvedThemeId],
  );

  const effectiveHtml = useMemo(() => {
    if (!usesHtml) return html;
    const zoomHint =
      Math.abs(scale - 1) > 0.02
        ? `<style id="maildesk-font-scale">body{zoom:${scale.toFixed(3)};}</style>`
        : "";
    let injected = `${SCROLLBAR_STYLE}${zoomHint}`;
    if (darkAdapt) {
      const low = html.toLowerCase();
      if (
        low.includes("prefers-color-scheme: dark") ||
        low.includes("prefers-color-scheme:dark")
      ) {
        injected += `<style>html,body{background-color:${darkPreset.nativeDarkBg};color:#e2e8f0;color-scheme:dark;}</style>`;
      } else {
        injected += darkPreset.css;
      }
    }
    return html.includes("</head>")
      ? html.replace("</head>", `${injected}</head>`)
      : `${injected}${html}`;
  }, [html, usesHtml, darkAdapt, scale, darkPreset]);

  // 维护实际交给 iframe 的 srcDoc，使同一封信后台远程图补齐时走 DOM 原地热替换而非整页重载
  const renderSessionKey = `${messageKey ?? ""}|${usesHtml ? "h" : "t"}|${
    darkAdapt ? "1" : "0"
  }|${resolvedThemeId}|${scale.toFixed(3)}`;
  const [srcDocState, setSrcDocState] = useState<{
    sessionKey: string;
    docHtml: string;
  }>({ sessionKey: renderSessionKey, docHtml: effectiveHtml });
  const pendingPatchHtmlRef = useRef<string | null>(null);

  const tryPatchImagesInPlace = (nextFullHtml: string): boolean => {
    const doc = iframeRef.current?.contentDocument;
    if (!doc || !doc.body) return false;
    const stripImgs = (s: string) => s.replace(/<img\b[^>]*>/gi, "<img/>");
    if (stripImgs(srcDocState.docHtml) !== stripImgs(nextFullHtml)) {
      return false;
    }
    try {
      const parsed = new DOMParser().parseFromString(nextFullHtml, "text/html");
      const liveImgs = doc.querySelectorAll("img");
      const nextImgs = parsed.querySelectorAll("img");
      if (liveImgs.length === 0 || liveImgs.length !== nextImgs.length) {
        return false;
      }
      let patchedAny = false;
      for (let i = 0; i < liveImgs.length; i++) {
        const nextSrc = nextImgs[i].getAttribute("src") || "";
        const curSrc = liveImgs[i].getAttribute("src") || "";
        if (nextSrc && nextSrc !== curSrc) {
          liveImgs[i].setAttribute("src", nextSrc);
          patchedAny = true;
        }
        const nextSrcset = nextImgs[i].getAttribute("srcset");
        if (nextSrcset === null && liveImgs[i].hasAttribute("srcset")) {
          liveImgs[i].removeAttribute("srcset");
          patchedAny = true;
        } else if (
          nextSrcset !== null &&
          nextSrcset !== liveImgs[i].getAttribute("srcset")
        ) {
          liveImgs[i].setAttribute("srcset", nextSrcset);
          patchedAny = true;
        }
      }
      return patchedAny;
    } catch {
      return false;
    }
  };

  useEffect(() => {
    if (!usesHtml) return;
    if (
      messageKey === undefined ||
      srcDocState.sessionKey !== renderSessionKey
    ) {
      pendingPatchHtmlRef.current = null;
      setSrcDocState({ sessionKey: renderSessionKey, docHtml: effectiveHtml });
      return;
    }
    if (effectiveHtml === srcDocState.docHtml) return;

    // 同一封信且外观参数未变（后台远程图片补齐到达）：优先原地替换 DOM 中的 <img src>，保持滚动条不动且零白闪
    if (!tryPatchImagesInPlace(effectiveHtml)) {
      pendingPatchHtmlRef.current = effectiveHtml;
      setSrcDocState({ sessionKey: renderSessionKey, docHtml: effectiveHtml });
    }
  }, [
    effectiveHtml,
    messageKey,
    renderSessionKey,
    srcDocState.docHtml,
    srcDocState.sessionKey,
    usesHtml,
  ]);

  useEffect(() => {
    const frame = iframeRef.current;
    if (!frame || !usesHtml) return;

    const bindLinks = () => {
      const doc = frame.contentDocument;
      if (!doc) return;
      if (pendingPatchHtmlRef.current) {
        const latest = pendingPatchHtmlRef.current;
        pendingPatchHtmlRef.current = null;
        tryPatchImagesInPlace(latest);
      }
      const handler = (ev: MouseEvent) => {
        const target = (ev.target as HTMLElement | null)?.closest("a");
        if (!target) return;
        ev.preventDefault();
        ev.stopPropagation();
        const href = target.getAttribute("href")?.trim() || "";
        if (href.startsWith("#")) {
          const id = (() => {
            try {
              return decodeURIComponent(href.slice(1));
            } catch {
              return href.slice(1);
            }
          })();
          const el = id
            ? doc.getElementById(id) || doc.getElementsByName(id)[0]
            : doc.scrollingElement;
          el?.scrollIntoView({ behavior: "smooth", block: "start" });
          return;
        }
        const lowHref = href.toLowerCase();
        if (
          lowHref.startsWith("http://") ||
          lowHref.startsWith("https://") ||
          lowHref.startsWith("mailto:")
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
      const keyHandler = (ev: KeyboardEvent) => {
        if (document.documentElement.getAttribute("data-app-locked") === "1") {
          ev.preventDefault();
          return;
        }
        const k = ev.key.toLowerCase();
        const forwardToHost = () => {
          ev.preventDefault();
          window.dispatchEvent(
            new KeyboardEvent("keydown", {
              key: ev.key,
              code: ev.code,
              ctrlKey: ev.ctrlKey,
              metaKey: ev.metaKey,
              shiftKey: ev.shiftKey,
              altKey: ev.altKey,
              bubbles: true,
              cancelable: true,
            }),
          );
        };

        if (ev.key === "Escape" || ev.key === "F5") {
          forwardToHost();
          return;
        }
        if (
          (ev.ctrlKey || ev.metaKey) &&
          !ev.altKey &&
          ["k", "l", ",", "n", "i", "m"].includes(k)
        ) {
          forwardToHost();
          return;
        }
        if (!ev.ctrlKey && !ev.metaKey && !ev.altKey) {
          const activeEl = doc.activeElement as HTMLElement | null;
          const isEditable =
            Boolean(activeEl) &&
            (activeEl!.tagName === "INPUT" ||
              activeEl!.tagName === "TEXTAREA" ||
              activeEl!.tagName === "SELECT" ||
              activeEl!.isContentEditable);
          const hasSelection =
            (doc.getSelection()?.toString() ?? "").trim() !== "";
          const normKey = ev.key.length === 1 ? k : ev.key;
          if (
            !isEditable &&
            !hasSelection &&
            [
              "j",
              "k",
              "c",
              "s",
              "u",
              "r",
              "f",
              "ArrowUp",
              "ArrowDown",
              "Delete",
              "Backspace",
            ].includes(normKey)
          ) {
            forwardToHost();
            return;
          }
        }
        if (
          ev.key === "F3" ||
          ev.key === "F7" ||
          ev.key === "F12" ||
          ((ev.ctrlKey || ev.metaKey) &&
            ["r", "p", "s", "u", "g", "f", "j"].includes(k)) ||
          (ev.altKey && (ev.key === "ArrowLeft" || ev.key === "ArrowRight"))
        ) {
          ev.preventDefault();
        }
      };
      const wheelHandler = (ev: WheelEvent) => {
        if (ev.ctrlKey) ev.preventDefault();
      };
      doc.addEventListener("keydown", keyHandler);
      doc.addEventListener("wheel", wheelHandler, { passive: false });
      applyIframeKeywordHighlights(doc, highlightKeyword);
      return () => {
        doc.removeEventListener("click", handler);
        doc.removeEventListener("contextmenu", ctxHandler);
        doc.removeEventListener("keydown", keyHandler);
        doc.removeEventListener("wheel", wheelHandler);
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
  }, [srcDocState.docHtml, usesHtml, onExternalLink]);

  useEffect(() => {
    if (usesHtml) {
      const doc = iframeRef.current?.contentDocument;
      if (doc) applyIframeKeywordHighlights(doc, highlightKeyword);
    } else if (highlightKeyword?.trim()) {
      const first = plainRef.current?.querySelector(
        "mark[data-md-hl]",
      ) as HTMLElement | null;
      first?.scrollIntoView({ behavior: "smooth", block: "center" });
    }
  }, [highlightKeyword, plainText, usesHtml]);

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
        data-no-i18n="true"
        ref={plainRef}
        className={`h-full w-full overflow-auto p-6 select-text whitespace-pre-wrap break-words leading-relaxed transition-colors ${
          darkAdapt
            ? "bg-transparent text-slate-100"
            : "bg-white text-slate-800 dark:bg-white/95 dark:text-slate-900"
        }`}
      >
        {renderEnhancedPlainText(
          plainText,
          matchedCodes,
          onExternalLink,
          onNotify,
          highlightKeyword,
          !darkAdapt,
        )}
      </div>
    );
  }

  const activeDoc =
    srcDocState.sessionKey === renderSessionKey
      ? srcDocState.docHtml
      : effectiveHtml;

  return (
    <iframe
      ref={iframeRef}
      title="隔离邮件正文"
      sandbox="allow-same-origin"
      srcDoc={activeDoc}
      className={`h-full w-full border-0 transition-colors ${
        darkAdapt ? darkPreset.hostBgClass : "bg-white"
      }`}
    />
  );
};
