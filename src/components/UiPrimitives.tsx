import React, {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { createPortal } from "react-dom";
import { AnimatePresence, motion } from "framer-motion";
import {
  AlertTriangle,
  Check,
  ChevronDown,
  Copy,
  ExternalLink,
  Link2,
  ShieldCheck,
  Trash2,
  X,
} from "lucide-react";
import { api } from "../api";
import { tr, useLocale } from "../i18n/core";
import { formatFullLocalTime } from "../timeFormat";

export const SPRING_FAST = {
  type: "spring" as const,
  stiffness: 460,
  damping: 34,
  mass: 0.8,
};

export const SPRING_SMOOTH = {
  type: "spring" as const,
  stiffness: 360,
  damping: 30,
  mass: 0.9,
};

/** 丝滑高阻尼物理弹簧弹窗入场曲线（ζ ≈ 0.88 零拖泥带水即时响应，120fps 纯 GPU 合成） */
export const TRANSITION_MODAL = {
  type: "spring" as const,
  stiffness: 450,
  damping: 34,
  mass: 0.72,
};

/** 弹窗沉降收拢退场曲线 */
export const TRANSITION_MODAL_EXIT = {
  duration: 0.145,
  ease: [0.32, 0, 0.67, 0] as const,
};

/** 空闲后台离屏 V8 JIT 预渲染宿主上下文：为 true（或非 null）时弹窗直接原地挂载于隐藏预热容器，不抢焦点、不拦截 Esc、不入模态栈 */
export const ModalWarmupContext = createContext<boolean | HTMLElement | null>(
  false,
);

export function useIsModalWarmup(): boolean {
  return Boolean(useContext(ModalWarmupContext));
}

/** 特殊系统级顶层弹窗（如锁屏态关闭窗口确认框）层级覆写上下文 */
export const ModalZIndexOverrideContext = createContext<string | null>(null);

/** 锚点展开式微弹簧下拉框 / 右键菜单 GPU 曲线（ζ ≈ 0.88 清脆跟手） */
export const TRANSITION_POPOVER = {
  type: "spring" as const,
  stiffness: 500,
  damping: 32,
  mass: 0.66,
};

/** 下拉框 / 右键菜单快速收拢退场曲线 */
export const TRANSITION_POPOVER_EXIT = {
  duration: 0.135,
  ease: [0.32, 0, 0.67, 0] as const,
};

// ======================== 统一毛玻璃动画弹窗容器 ========================

export type ModalStackId = symbol | string;

// 全局模态弹窗层级栈：确保多层叠放（如设置页/养护页/命令面板上方弹出 Confirm/Prompt 二级确认框）时，按 Esc 仅关闭最顶层弹窗，且前序弹窗退场卸载后新弹窗遮罩深度实时恢复
const activeModalStack: ModalStackId[] = [];
const modalStackContainerRefs = new Map<
  ModalStackId,
  React.RefObject<HTMLElement | null>
>();
const modalStackListeners = new Set<() => void>();

function notifyModalStackListeners(): void {
  modalStackListeners.forEach((fn) => fn());
}

function subscribeModalStack(cb: () => void): () => void {
  modalStackListeners.add(cb);
  return () => {
    modalStackListeners.delete(cb);
  };
}

export function getActiveModalStackCount(): number {
  return activeModalStack.length;
}

export function isElementInTopModal(el: HTMLElement | null): boolean {
  if (!el || activeModalStack.length === 0) return false;
  const topId = activeModalStack[activeModalStack.length - 1];
  const topEl = modalStackContainerRefs.get(topId)?.current ?? null;
  if (topEl) {
    return topEl.contains(el);
  }
  for (let i = 0; i < activeModalStack.length - 1; i++) {
    const lowerEl =
      modalStackContainerRefs.get(activeModalStack[i])?.current ?? null;
    if (lowerEl && lowerEl.contains(el)) {
      return false;
    }
  }
  const closestBackdrop = el.closest(".md-modal-backdrop");
  if (!closestBackdrop) return false;
  const allBackdrops = document.querySelectorAll(".md-modal-backdrop");
  return (
    allBackdrops.length > 0 &&
    allBackdrops[allBackdrops.length - 1] === closestBackdrop
  );
}

export function isTopModal(id: ModalStackId): boolean {
  return (
    activeModalStack.length > 0 &&
    activeModalStack[activeModalStack.length - 1] === id
  );
}

export const isTopMostModal = isTopModal;

export function useRegisterTopModal(
  id: ModalStackId,
  enabled: boolean = true,
  containerRef?: React.RefObject<HTMLElement | null>,
): void {
  useEffect(() => {
    if (!enabled) return;
    activeModalStack.push(id);
    if (containerRef) {
      modalStackContainerRefs.set(id, containerRef);
    }
    notifyModalStackListeners();
    return () => {
      const idx = activeModalStack.lastIndexOf(id);
      if (idx >= 0) {
        activeModalStack.splice(idx, 1);
      }
      modalStackContainerRefs.delete(id);
      notifyModalStackListeners();
    };
  }, [id, enabled, containerRef]);
}

const MODAL_MAX_WIDTH_MAP: Record<string, number> = {
  "max-w-sm": 380,
  "max-w-md": 420,
  "max-w-lg": 480,
  "max-w-xl": 520,
  "max-w-2xl": 560,
  "max-w-3xl": 680,
  "max-w-4xl": 820,
  "max-w-5xl": 940,
  "max-w-6xl": 1040,
};

export const ModalShell: React.FC<{
  onClose?: () => void;
  maxWidthClass?: string;
  maxWidthPx?: number;
  heightClass?: string;
  zIndexClass?: string;
  children: React.ReactNode;
}> = ({
  onClose,
  maxWidthClass = "max-w-xl",
  maxWidthPx,
  heightClass = "",
  zIndexClass = "z-50",
  children,
}) => {
  const warmupCtx = useContext(ModalWarmupContext);
  const isWarmup = Boolean(warmupCtx);
  const zIndexOverride = useContext(ModalZIndexOverrideContext);
  const effectiveZIndexClass = zIndexOverride || zIndexClass;
  const backdropRef = useRef<HTMLDivElement | null>(null);
  const modalTokenRef = useRef<symbol | null>(null);
  if (!modalTokenRef.current) {
    modalTokenRef.current = Symbol("ModalShell");
  }
  const token = modalTokenRef.current;
  const isStackedOverlay = React.useSyncExternalStore(
    subscribeModalStack,
    () => {
      if (isWarmup) return false;
      const idx = activeModalStack.indexOf(token);
      return idx >= 0 ? idx > 0 : activeModalStack.length > 0;
    },
    () => false,
  );
  const [isAppLocked, setIsAppLocked] = useState(
    () =>
      typeof document !== "undefined" &&
      document.documentElement.getAttribute("data-app-locked") === "1",
  );

  useEffect(() => {
    if (isWarmup) return;
    const syncLock = () => {
      setIsAppLocked(
        document.documentElement.getAttribute("data-app-locked") === "1",
      );
    };
    syncLock();
    window.addEventListener("maildesk-app-locked", syncLock);
    window.addEventListener("maildesk-app-unlocked", syncLock);
    return () => {
      window.removeEventListener("maildesk-app-locked", syncLock);
      window.removeEventListener("maildesk-app-unlocked", syncLock);
    };
  }, [isWarmup]);

  useRegisterTopModal(modalTokenRef.current, !isWarmup, backdropRef);

  useEffect(() => {
    if (isWarmup || !onClose) return;
    const token = modalTokenRef.current!;
    const onKey = (e: KeyboardEvent) => {
      if (e.isComposing || e.keyCode === 229) return;
      if (e.key === "Escape") {
        if (
          !zIndexOverride &&
          document.documentElement.getAttribute("data-app-locked") === "1"
        ) {
          return;
        }
        if (!isTopModal(token)) return;
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [isWarmup, onClose, zIndexOverride]);

  const resolvedMaxW =
    maxWidthPx ??
    MODAL_MAX_WIDTH_MAP[maxWidthClass] ??
    (() => {
      const m = maxWidthClass.match(/\[(\d+)px\]/);
      return m ? Number(m[1]) : 540;
    })();

  if (isWarmup) {
    const warmupNode = (
      <div className={`w-full ${heightClass} flex flex-col`}>{children}</div>
    );
    return warmupCtx instanceof HTMLElement
      ? createPortal(warmupNode, warmupCtx)
      : warmupNode;
  }

  const modalNode = (
    <motion.div
      ref={backdropRef}
      data-no-drag
      inert={!zIndexOverride && isAppLocked ? true : undefined}
      initial={{ opacity: 0 }}
      animate={{ opacity: 1 }}
      exit={{
        opacity: 0,
        transition: { duration: 0.14, ease: "linear" },
      }}
      transition={{ duration: 0.14, ease: "linear" }}
      onMouseDown={(e) => {
        if (e.button !== 0) return;
        if (e.target === e.currentTarget && onClose) onClose();
      }}
      className={`md-modal-backdrop fixed inset-0 ${effectiveZIndexClass} flex items-center justify-center transition-colors duration-150 ${
        isStackedOverlay
          ? "bg-slate-950/28 dark:bg-black/38"
          : "bg-slate-950/48 dark:bg-black/64"
      } p-4`}
    >
      <motion.div
        initial={{ opacity: 0, scale: 0.955, y: 10 }}
        animate={{ opacity: 1, scale: 1, y: 0 }}
        exit={{
          opacity: 0,
          scale: 0.965,
          y: 8,
          transition: TRANSITION_MODAL_EXIT,
        }}
        transition={TRANSITION_MODAL}
        style={{
          maxWidth: `min(calc(100vw - 24px), calc(${resolvedMaxW}px * var(--md-scale, 1)))`,
          maxHeight: "calc(100vh - 28px)",
          transformOrigin: "center 44%",
        }}
        className={`md-modal-surface w-full ${heightClass} rounded-2xl border border-slate-200/85 dark:border-white/10 overflow-hidden flex flex-col`}
      >
        {children}
      </motion.div>
    </motion.div>
  );

  return typeof document !== "undefined"
    ? createPortal(modalNode, document.body)
    : modalNode;
};

// ======================== 全局精美 Confirm / Prompt 对话框系统 ========================

interface ConfirmOptions {
  title: string;
  message: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
}

interface PromptOptions {
  title: string;
  message?: string;
  defaultValue?: string;
  placeholder?: string;
  confirmLabel?: string;
  withColorPicker?: boolean;
  defaultColor?: string;
  inputType?: "text" | "password";
}

interface DialogContextValue {
  confirm: (opts: ConfirmOptions) => Promise<boolean>;
  prompt: (
    opts: PromptOptions,
  ) => Promise<{ value: string; color: string } | null>;
}

const DialogContext = createContext<DialogContextValue | null>(null);

export const useDialog = (): DialogContextValue => {
  const ctx = useContext(DialogContext);
  if (!ctx) throw new Error("useDialog must be used inside DialogProvider");
  return ctx;
};

const TAG_SWATCHES = [
  "#2563eb",
  "#0ea5e9",
  "#10b981",
  "#f59e0b",
  "#ef4444",
  "#8b5cf6",
  "#ec4899",
  "#64748b",
];

export const DialogProvider: React.FC<{ children: React.ReactNode }> = ({
  children,
}) => {
  useLocale();
  const [confirmState, setConfirmState] = useState<{
    opts: ConfirmOptions;
    resolve: (ok: boolean) => void;
  } | null>(null);

  const [promptState, setPromptState] = useState<{
    opts: PromptOptions;
    resolve: (res: { value: string; color: string } | null) => void;
  } | null>(null);

  const [promptVal, setPromptVal] = useState("");
  const [promptColor, setPromptColor] = useState("#2563eb");
  const [editMenu, setEditMenu] = useState<{
    x: number;
    y: number;
    inputEl: HTMLInputElement | HTMLTextAreaElement | null;
    iframeDoc: Document | null;
    selectedText: string;
    canCut: boolean;
    canPaste: boolean;
  } | null>(null);
  const editMenuRef = useRef<HTMLDivElement | null>(null);
  const [editMenuPos, setEditMenuPos] = useState<{
    left: number;
    top: number;
  } | null>(null);

  const clampEditMenuPosition = useCallback((rawX: number, rawY: number) => {
    const pad = 8;
    const el = editMenuRef.current;
    const menuW = el ? el.offsetWidth : 168;
    const menuH = el ? el.offsetHeight : 148;
    const left = Math.max(
      pad,
      Math.min(rawX, Math.max(pad, window.innerWidth - menuW - pad)),
    );
    const top = Math.max(
      pad,
      Math.min(rawY, Math.max(pad, window.innerHeight - menuH - pad)),
    );
    setEditMenuPos((prev) =>
      prev && prev.left === left && prev.top === top ? prev : { left, top },
    );
  }, []);

  useLayoutEffect(() => {
    if (!editMenu) {
      setEditMenuPos(null);
      return;
    }
    clampEditMenuPosition(editMenu.x, editMenu.y);
    const el = editMenuRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => {
      clampEditMenuPosition(editMenu.x, editMenu.y);
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, [clampEditMenuPosition, editMenu]);

  useEffect(() => {
    if (!editMenu) return;
    const onCaptureEscape = (ev: KeyboardEvent) => {
      if (ev.key === "Escape") {
        ev.preventDefault();
        ev.stopPropagation();
        ev.stopImmediatePropagation();
        setEditMenu(null);
      }
    };
    const onDismiss = () => setEditMenu(null);
    const onCaptureScroll = (ev: Event) => {
      if (
        editMenuRef.current &&
        ev.target instanceof Node &&
        editMenuRef.current.contains(ev.target)
      ) {
        return;
      }
      setEditMenu(null);
    };
    window.addEventListener("keydown", onCaptureEscape, true);
    window.addEventListener("scroll", onCaptureScroll, true);
    window.addEventListener("resize", onDismiss);
    window.addEventListener("blur", onDismiss);
    window.addEventListener("maildesk-iframe-pointerdown", onDismiss);
    return () => {
      window.removeEventListener("keydown", onCaptureEscape, true);
      window.removeEventListener("scroll", onCaptureScroll, true);
      window.removeEventListener("resize", onDismiss);
      window.removeEventListener("blur", onDismiss);
      window.removeEventListener("maildesk-iframe-pointerdown", onDismiss);
    };
  }, [editMenu]);

  // 彻底屏蔽 WebView2 浏览器默认右键菜单与网页快捷键，对输入框/选中文本提供原生级毛玻璃编辑菜单
  useEffect(() => {
    const closeEditMenu = () => setEditMenu(null);

    const onContextMenu = (e: MouseEvent) => {
      if (document.documentElement.getAttribute("data-app-locked") === "1") {
        e.preventDefault();
        setEditMenu(null);
        return;
      }
      if (e.defaultPrevented) {
        setEditMenu(null);
        return;
      }
      e.preventDefault();

      const target = e.target as HTMLElement | null;
      const candidateInput = target?.closest("input, textarea");
      const inputEl =
        candidateInput instanceof HTMLInputElement ||
        candidateInput instanceof HTMLTextAreaElement
          ? candidateInput
          : null;
      const domSelBeforeFocus = window.getSelection()?.toString() ?? "";

      if (inputEl && !inputEl.disabled) {
        const isTextLike =
          inputEl instanceof HTMLTextAreaElement ||
          ["text", "search", "email", "url", "password", "number", "tel"].includes(
            inputEl.type || "text",
          );
        if (isTextLike) {
          const wasFocused = document.activeElement === inputEl;
          let sel = "";
          if (inputEl.type !== "password") {
            try {
              const s = inputEl.selectionStart;
              const end = inputEl.selectionEnd;
              if (s !== null && end !== null && end > s) {
                sel = inputEl.value.slice(s, end);
              } else if (wasFocused && domSelBeforeFocus) {
                sel = domSelBeforeFocus;
              }
            } catch {
              // Chromium 在 type="email" / type="number" 上访问 selectionStart 会抛 InvalidStateError，仅在原已聚焦该输入框时回退读取真实 DOM 选区
              if (wasFocused && domSelBeforeFocus) {
                sel = domSelBeforeFocus;
              }
            }
          }
          if (!wasFocused) {
            inputEl.focus();
          }
          setEditMenu({
            x: e.clientX,
            y: e.clientY,
            inputEl,
            iframeDoc: null,
            selectedText: sel,
            canCut: Boolean(sel) && !inputEl.readOnly,
            canPaste: !inputEl.readOnly,
          });
          return;
        }
      }

      const selText = domSelBeforeFocus || (window.getSelection()?.toString() ?? "");
      if (selText.trim()) {
        setEditMenu({
          x: e.clientX,
          y: e.clientY,
          inputEl: null,
          iframeDoc: null,
          selectedText: selText,
          canCut: false,
          canPaste: false,
        });
        return;
      }

      setEditMenu(null);
    };

    const onIframeContextMenu = (ev: Event) => {
      if (document.documentElement.getAttribute("data-app-locked") === "1") {
        setEditMenu(null);
        return;
      }
      const detail = (
        ev as CustomEvent<{
          x: number;
          y: number;
          selectedText: string;
          doc: Document;
        }>
      ).detail;
      if (!detail || !detail.doc) {
        setEditMenu(null);
        return;
      }
      const cleanSel = detail.selectedText?.trim() ? detail.selectedText : "";
      setEditMenu({
        x: detail.x,
        y: detail.y,
        inputEl: null,
        iframeDoc: detail.doc,
        selectedText: cleanSel,
        canCut: false,
        canPaste: false,
      });
    };

    const onKeyDown = (e: KeyboardEvent) => {
      const key = e.key.toLowerCase();
      // Ctrl+F / F3 转交应用内原生搜索框，杜绝弹出 Edge 白色浏览器查找条；锁屏或任意模态弹窗打开时严禁焦点穿透抢到底层
      if (e.key === "F3" || ((e.ctrlKey || e.metaKey) && key === "f")) {
        e.preventDefault();
        if (
          document.documentElement.getAttribute("data-app-locked") === "1" ||
          activeModalStack.length > 0 ||
          Boolean(document.querySelector(".md-modal-backdrop"))
        ) {
          return;
        }
        const candidates = Array.from(
          document.querySelectorAll<HTMLInputElement>(
            "[data-md-primary-search]",
          ),
        );
        const visibleSearchEl =
          candidates.find(
            (el) =>
              el.offsetParent !== null &&
              window.getComputedStyle(el).visibility !== "hidden" &&
              !el.closest("[aria-hidden='true'], [inert]"),
          ) ?? null;
        if (visibleSearchEl) {
          visibleSearchEl.focus();
          visibleSearchEl.select();
        }
        return;
      }
      // 屏蔽浏览器专属快捷键（F5/BrowserRefresh 刷新、F12/Ctrl+Shift+I 开发者工具、Ctrl+P 打印、Ctrl+S 另存网页、Ctrl+U 源码、Ctrl+G 查找、Alt+左右历史导航）
      if (
        e.key === "F5" ||
        e.key === "F7" ||
        e.key === "F12" ||
        e.key === "BrowserBack" ||
        e.key === "BrowserForward" ||
        e.key === "BrowserRefresh" ||
        ((e.ctrlKey || e.metaKey) &&
          ["p", "s", "u", "g", "j"].includes(key)) ||
        ((e.ctrlKey || e.metaKey) &&
          e.shiftKey &&
          ["i", "j", "c", "r"].includes(key)) ||
        (e.altKey && (e.key === "ArrowLeft" || e.key === "ArrowRight"))
      ) {
        e.preventDefault();
      }
    };

    const onWheel = (e: WheelEvent) => {
      if (e.ctrlKey) {
        e.preventDefault();
      }
    };

    window.addEventListener("contextmenu", onContextMenu);
    window.addEventListener("maildesk-iframe-contextmenu", onIframeContextMenu);
    window.addEventListener("maildesk-app-locked", closeEditMenu);
    window.addEventListener("click", closeEditMenu);
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      window.removeEventListener("contextmenu", onContextMenu);
      window.removeEventListener(
        "maildesk-iframe-contextmenu",
        onIframeContextMenu,
      );
      window.removeEventListener("maildesk-app-locked", closeEditMenu);
      window.removeEventListener("click", closeEditMenu);
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("wheel", onWheel);
    };
  }, []);

  const confirm = useCallback((opts: ConfirmOptions) => {
    return new Promise<boolean>((resolve) => {
      setConfirmState({ opts, resolve });
    });
  }, []);

  const prompt = useCallback((opts: PromptOptions) => {
    setPromptVal(opts.defaultValue ?? "");
    setPromptColor(opts.defaultColor ?? "#2563eb");
    return new Promise<{ value: string; color: string } | null>((resolve) => {
      setPromptState({ opts, resolve });
    });
  }, []);

  return (
    <DialogContext.Provider value={{ confirm, prompt }}>
      {children}

      <AnimatePresence>
        {editMenu && (
          <motion.div
            ref={editMenuRef}
            initial={{ opacity: 0, scale: 0.91, y: 6 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{
              opacity: 0,
              scale: 0.95,
              y: 3,
              transition: TRANSITION_POPOVER_EXIT,
            }}
            transition={TRANSITION_POPOVER}
            style={{
              position: "fixed",
              top:
                editMenuPos?.top ??
                Math.max(8, Math.min(editMenu.y, window.innerHeight - 170)),
              left:
                editMenuPos?.left ??
                Math.max(8, Math.min(editMenu.x, window.innerWidth - 196)),
              transformOrigin: "top left",
              zIndex: 140,
            }}
            onMouseDown={(e) => {
              e.preventDefault();
              e.stopPropagation();
            }}
            onClick={(e) => e.stopPropagation()}
            className="md-popover-surface min-w-[9.25rem] w-max max-w-[min(22rem,calc(100vw-16px))] rounded-xl border border-slate-200/90 dark:border-white/14 p-1 text-xs text-slate-700 dark:text-slate-200 select-none whitespace-nowrap"
          >
            {editMenu.selectedText && (
              <button
                type="button"
                onClick={async () => {
                  try {
                    await api.writeClipboardText(editMenu.selectedText);
                  } catch {
                    // ignore
                  }
                  setEditMenu(null);
                }}
                className="flex w-full items-center justify-between gap-4 rounded-lg px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
              >
                <span>复制</span>
                <kbd className="md-fs-2xs text-slate-400 shrink-0">Ctrl+C</kbd>
              </button>
            )}
            {editMenu.canCut && editMenu.inputEl && (
              <button
                type="button"
                onClick={async () => {
                  const el = editMenu.inputEl!;
                  try {
                    await api.writeClipboardText(editMenu.selectedText);
                    el.focus();
                    let handledBySlice = false;
                    try {
                      const s = el.selectionStart;
                      const end = el.selectionEnd;
                      if (s !== null && end !== null && end > s) {
                        const nextVal =
                          el.value.slice(0, s) + el.value.slice(end);
                        const setter = Object.getOwnPropertyDescriptor(
                          el instanceof HTMLTextAreaElement
                            ? window.HTMLTextAreaElement.prototype
                            : window.HTMLInputElement.prototype,
                          "value",
                        )?.set;
                        setter?.call(el, nextVal);
                        el.dispatchEvent(new Event("input", { bubbles: true }));
                        el.setSelectionRange(s, s);
                        handledBySlice = true;
                      }
                    } catch {
                      // type="email" / "number" fallback below
                    }
                    if (!handledBySlice) {
                      const prevVal = el.value;
                      let execOk = false;
                      try {
                        execOk = document.execCommand("delete");
                      } catch {
                        execOk = false;
                      }
                      if (!execOk || el.value === prevVal) {
                        const idx = prevVal.indexOf(editMenu.selectedText);
                        if (idx >= 0) {
                          const nextVal =
                            prevVal.slice(0, idx) +
                            prevVal.slice(idx + editMenu.selectedText.length);
                          const setter = Object.getOwnPropertyDescriptor(
                            el instanceof HTMLTextAreaElement
                              ? window.HTMLTextAreaElement.prototype
                              : window.HTMLInputElement.prototype,
                            "value",
                          )?.set;
                          setter?.call(el, nextVal);
                          el.dispatchEvent(
                            new Event("input", { bubbles: true }),
                          );
                        }
                      }
                    }
                  } catch {
                    // ignore
                  }
                  setEditMenu(null);
                }}
                className="flex w-full items-center justify-between gap-4 rounded-lg px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
              >
                <span>剪切</span>
                <kbd className="md-fs-2xs text-slate-400 shrink-0">Ctrl+X</kbd>
              </button>
            )}
            {editMenu.canPaste && editMenu.inputEl && (
              <button
                type="button"
                onClick={async () => {
                  const el = editMenu.inputEl!;
                  try {
                    const rawClip = await api.readClipboardText();
                    const clip =
                      el instanceof HTMLTextAreaElement
                        ? rawClip
                        : rawClip.replace(/[\r\n]+/g, "");
                    if (clip) {
                      el.focus();
                      let handledBySlice = false;
                      try {
                        const s = el.selectionStart;
                        const end = el.selectionEnd;
                        if (s !== null && end !== null) {
                          let effectiveClip = clip;
                          if (el.maxLength > 0) {
                            const remain = Math.max(
                              0,
                              el.maxLength - (el.value.length - (end - s)),
                            );
                            effectiveClip = effectiveClip.slice(0, remain);
                          }
                          const nextVal =
                            el.value.slice(0, s) +
                            effectiveClip +
                            el.value.slice(end);
                          const caretPos = s + effectiveClip.length;
                          const setter = Object.getOwnPropertyDescriptor(
                            el instanceof HTMLTextAreaElement
                              ? window.HTMLTextAreaElement.prototype
                              : window.HTMLInputElement.prototype,
                            "value",
                          )?.set;
                          setter?.call(el, nextVal);
                          el.dispatchEvent(
                            new Event("input", { bubbles: true }),
                          );
                          el.setSelectionRange(caretPos, caretPos);
                          handledBySlice = true;
                        }
                      } catch {
                        // type="email" / "number" fallback below
                      }
                      if (!handledBySlice) {
                        const prevVal = el.value;
                        let execOk = false;
                        try {
                          const maxAllow =
                            el.maxLength > 0
                              ? Math.max(
                                  0,
                                  el.maxLength -
                                    (prevVal.length -
                                      editMenu.selectedText.length),
                                )
                              : clip.length;
                          execOk = document.execCommand(
                            "insertText",
                            false,
                            clip.slice(0, maxAllow),
                          );
                        } catch {
                          execOk = false;
                        }
                        if (!execOk && el.value === prevVal) {
                          let nextVal =
                            editMenu.selectedText &&
                            prevVal.includes(editMenu.selectedText)
                              ? prevVal.replace(editMenu.selectedText, clip)
                              : prevVal + clip;
                          if (el.maxLength > 0 && nextVal.length > el.maxLength) {
                            nextVal = nextVal.slice(0, el.maxLength);
                          }
                          const setter = Object.getOwnPropertyDescriptor(
                            el instanceof HTMLTextAreaElement
                              ? window.HTMLTextAreaElement.prototype
                              : window.HTMLInputElement.prototype,
                            "value",
                          )?.set;
                          setter?.call(el, nextVal);
                          el.dispatchEvent(
                            new Event("input", { bubbles: true }),
                          );
                        }
                      }
                    }
                  } catch {
                    // ignore
                  }
                  setEditMenu(null);
                }}
                className="flex w-full items-center justify-between gap-4 rounded-lg px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
              >
                <span>粘贴</span>
                <kbd className="md-fs-2xs text-slate-400 shrink-0">Ctrl+V</kbd>
              </button>
            )}
            {(editMenu.inputEl || editMenu.iframeDoc) && (
              <button
                type="button"
                onClick={() => {
                  if (editMenu.inputEl) {
                    editMenu.inputEl.focus();
                    editMenu.inputEl.select();
                  } else if (editMenu.iframeDoc?.body) {
                    editMenu.iframeDoc.defaultView?.focus();
                    const sel = editMenu.iframeDoc.getSelection();
                    const range = editMenu.iframeDoc.createRange();
                    range.selectNodeContents(editMenu.iframeDoc.body);
                    sel?.removeAllRanges();
                    sel?.addRange(range);
                  }
                  setEditMenu(null);
                }}
                className="flex w-full items-center justify-between gap-4 rounded-lg px-2.5 py-1.5 hover:bg-slate-100 dark:hover:bg-white/8 transition cursor-pointer"
              >
                <span>全选</span>
                <kbd className="md-fs-2xs text-slate-400 shrink-0">Ctrl+A</kbd>
              </button>
            )}
          </motion.div>
        )}
      </AnimatePresence>

      <AnimatePresence>
        {confirmState && (
          <ModalShell
            maxWidthClass="max-w-md"
            zIndexClass="z-[75]"
            onClose={() => {
              confirmState.resolve(false);
              setConfirmState(null);
            }}
          >
            <div className="p-5 space-y-3.5 text-xs">
              <div className="flex items-start gap-3">
                <div
                  className={`flex h-9 w-9 shrink-0 items-center justify-center rounded-xl ${
                    confirmState.opts.danger
                      ? "bg-red-500/15 text-red-600 dark:text-red-400"
                      : "md-active-pill md-text-accent border"
                  }`}
                >
                  {confirmState.opts.danger ? (
                    <AlertTriangle className="h-4 w-4" />
                  ) : (
                    <ShieldCheck className="h-4 w-4" />
                  )}
                </div>
                <div className="min-w-0 flex-1 pt-0.5">
                  <h4 className="text-sm font-bold text-slate-900 dark:text-white">
                    {confirmState.opts.title}
                  </h4>
                  <p className="mt-1.5 text-xs text-slate-500 dark:text-slate-400 whitespace-pre-wrap break-all leading-relaxed">
                    {confirmState.opts.message}
                  </p>
                </div>
              </div>

              <div className="flex justify-end gap-2 pt-2">
                <button
                  onClick={() => {
                    confirmState.resolve(false);
                    setConfirmState(null);
                  }}
                  className="rounded-xl px-3.5 py-1.5 font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/5 transition cursor-pointer"
                >
                  {confirmState.opts.cancelLabel ?? "取消"}
                </button>
                <motion.button
                  whileTap={{ scale: 0.96 }}
                  onClick={() => {
                    confirmState.resolve(true);
                    setConfirmState(null);
                  }}
                  className={`rounded-xl px-4 py-1.5 font-semibold text-white shadow-sm transition cursor-pointer ${
                    confirmState.opts.danger
                      ? "bg-red-600 hover:bg-red-700"
                      : "md-accent-gradient hover:opacity-92"
                  }`}
                >
                  {confirmState.opts.confirmLabel ?? "确认"}
                </motion.button>
              </div>
            </div>
          </ModalShell>
        )}
      </AnimatePresence>

      <AnimatePresence>
        {promptState && (
          <ModalShell
            maxWidthClass="max-w-md"
            zIndexClass="z-[75]"
            onClose={() => {
              promptState.resolve(null);
              setPromptState(null);
            }}
          >
            <div className="p-5 space-y-3.5 text-xs">
              <div className="flex items-center justify-between">
                <h4 className="text-sm font-bold text-slate-900 dark:text-white">
                  {promptState.opts.title}
                </h4>
                <button
                  onClick={() => {
                    promptState.resolve(null);
                    setPromptState(null);
                  }}
                  className="text-slate-400 hover:text-slate-600 cursor-pointer"
                >
                  <X className="h-4 w-4" />
                </button>
              </div>

              {promptState.opts.message && (
                <p className="text-slate-500 dark:text-slate-400">
                  {promptState.opts.message}
                </p>
              )}

              <input
                autoFocus
                type={promptState.opts.inputType ?? "text"}
                value={promptVal}
                onChange={(e) => setPromptVal(e.target.value)}
                onKeyDown={(e) => {
                  if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                  if (e.key === "Enter" && promptVal.trim()) {
                    promptState.resolve({
                      value: promptVal.trim(),
                      color: promptColor,
                    });
                    setPromptState(null);
                  }
                }}
                placeholder={promptState.opts.placeholder ?? "请输入名称…"}
                className="md-input w-full rounded-xl border border-slate-200 dark:border-slate-700/80 bg-slate-50 dark:bg-slate-800/80 px-3.5 py-2 text-xs text-slate-900 dark:text-white"
              />

              {promptState.opts.withColorPicker && (
                <div className="space-y-1.5">
                  <span className="md-fs-sm text-slate-500">选择标签颜色</span>
                  <div className="flex items-center gap-2">
                    {TAG_SWATCHES.map((sw) => (
                      <button
                        key={sw}
                        type="button"
                        onClick={() => setPromptColor(sw)}
                        style={{ backgroundColor: sw }}
                        className={`h-6 w-6 rounded-full transition-transform cursor-pointer ${
                          promptColor === sw
                            ? "scale-110 ring-2 ring-offset-2 ring-[var(--md-accent)] dark:ring-offset-slate-900"
                            : "opacity-75 hover:opacity-100"
                        }`}
                      />
                    ))}
                  </div>
                </div>
              )}

              <div className="flex justify-end gap-2 pt-1">
                <button
                  onClick={() => {
                    promptState.resolve(null);
                    setPromptState(null);
                  }}
                  className="rounded-xl px-3.5 py-1.5 font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/5 cursor-pointer"
                >
                  取消
                </button>
                <motion.button
                  whileTap={{ scale: 0.96 }}
                  disabled={!promptVal.trim()}
                  onClick={() => {
                    promptState.resolve({
                      value: promptVal.trim(),
                      color: promptColor,
                    });
                    setPromptState(null);
                  }}
                  className="md-accent-gradient rounded-xl px-4 py-1.5 font-semibold text-white hover:opacity-92 disabled:opacity-40 cursor-pointer"
                >
                  {promptState.opts.confirmLabel ?? "确定"}
                </motion.button>
              </div>
            </div>
          </ModalShell>
        )}
      </AnimatePresence>
    </DialogContext.Provider>
  );
};

// ======================== 精致微交互原语组件 ========================

const AVATAR_GRADIENTS = [
  "from-blue-500 to-cyan-500",
  "from-indigo-500 to-purple-500",
  "from-emerald-500 to-teal-500",
  "from-amber-500 to-orange-500",
  "from-rose-500 to-pink-500",
  "from-sky-500 to-blue-600",
];

export const AvatarBadge: React.FC<{
  seed: string;
  label?: string;
  sizeClass?: string;
}> = ({ seed, label, sizeClass = "h-8 w-8 text-xs" }) => {
  let hash = 0;
  for (let i = 0; i < seed.length; i++) {
    hash = (hash * 31 + seed.charCodeAt(i)) | 0;
  }
  const grad = AVATAR_GRADIENTS[Math.abs(hash) % AVATAR_GRADIENTS.length];
  const ch = (label || seed || "?").trim().charAt(0).toUpperCase();
  return (
    <div
      className={`flex shrink-0 items-center justify-center rounded-full bg-gradient-to-br ${grad} font-bold text-white shadow-2xs ${sizeClass}`}
    >
      {ch}
    </div>
  );
};

const PROVIDER_DISPLAY_LABELS: Record<string, string> = {
  outlook: "Outlook",
  microsoft: "Outlook",
  gmail: "Gmail",
  google: "Gmail",
  icloud: "iCloud",
  yahoo: "Yahoo",
  yahoo_jp: "Yahoo! JP",
  aol: "AOL",
  mailru: "Mail.ru",
  yandex: "Yandex",
  rambler: "Rambler",
  gmx: "GMX",
  gmx_de: "GMX",
  webde: "WEB.DE",
  mailcom: "mail.com",
  zoho: "Zoho",
  zoho_cn: "Zoho 中国",
  fastmail: "Fastmail",
  aliyun: "阿里云",
  qiye_aliyun: "阿里企业邮",
  qq: "QQ 邮箱",
  foxmail: "Foxmail",
  exmail_qq: "腾讯企业邮",
  "163": "网易 163",
  "126": "网易 126",
  yeah: "Yeah.net",
  qiye_163: "网易企业邮",
  feishu: "飞书邮箱",
  sina: "新浪邮箱",
  sohu: "搜狐邮箱",
  "88": "88 邮箱",
  "139": "139 邮箱",
  "189": "189 邮箱",
  "21cn": "21CN",
  icloud_hme: "iCloud 别名",
  cf_temp_mail: "CF 临时邮",
  "cf-temp-mail": "CF 临时邮",
  cloudflare_temp_mail: "CF 临时邮",
  cloudflare: "CF 临时邮",
  custom: "自定义",
};

export const ProviderBadge: React.FC<{
  provider: string;
  oauthProvider?: string;
}> = ({ provider, oauthProvider }) => {
  const oauthLow = (oauthProvider || "").trim().toLowerCase();
  const effectiveKey =
    oauthLow === "cf_temp_mail"
      ? "cf_temp_mail"
      : provider.trim().toLowerCase();
  const low = effectiveKey;
  const displayLabel = PROVIDER_DISPLAY_LABELS[low] ?? provider;
  let tone =
    "bg-slate-500/10 text-slate-600 dark:text-slate-300 border-slate-500/15";
  if (low.includes("cf_temp") || low.includes("cloudflare")) {
    tone =
      "bg-orange-500/12 text-orange-700 dark:text-orange-300 border-orange-500/25";
  } else if (low.includes("outlook") || low.includes("microsoft")) {
    tone = "bg-sky-500/12 text-sky-700 dark:text-sky-300 border-sky-500/20";
  } else if (low.includes("gmail") || low.includes("google")) {
    tone = "bg-rose-500/12 text-rose-700 dark:text-rose-300 border-rose-500/20";
  } else if (low.includes("icloud")) {
    tone =
      "bg-cyan-500/12 text-cyan-700 dark:text-cyan-300 border-cyan-500/20";
  } else if (low.startsWith("yahoo") || low === "aol") {
    tone =
      "bg-purple-500/12 text-purple-700 dark:text-purple-300 border-purple-500/20";
  } else if (low === "mailru" || low === "rambler") {
    tone =
      "bg-blue-500/12 text-blue-700 dark:text-blue-300 border-blue-500/20";
  } else if (low === "yandex" || low.includes("aliyun") || low === "sina") {
    tone =
      "bg-amber-500/12 text-amber-700 dark:text-amber-300 border-amber-500/20";
  } else if (
    low.includes("qq") ||
    low.includes("foxmail") ||
    low === "feishu"
  ) {
    tone =
      "bg-indigo-500/12 text-indigo-700 dark:text-indigo-300 border-indigo-500/20";
  } else if (
    low.includes("163") ||
    low.includes("126") ||
    low.includes("yeah") ||
    low.startsWith("zoho")
  ) {
    tone =
      "bg-emerald-500/12 text-emerald-700 dark:text-emerald-300 border-emerald-500/20";
  } else if (low.startsWith("gmx") || low === "webde" || low === "fastmail") {
    tone =
      "bg-teal-500/12 text-teal-700 dark:text-teal-300 border-teal-500/20";
  }
  return (
    <span
      className={`md-fs-xs inline-flex items-center rounded-md border px-1.5 py-0.5 font-semibold whitespace-nowrap ${tone}`}
    >
      {displayLabel}
    </span>
  );
};

export const CopyChip: React.FC<{
  value: string;
  onCopied?: (val: string) => void;
  compact?: boolean;
  forceLightSurface?: boolean;
}> = ({ value, onCopied, compact = false, forceLightSurface = false }) => {
  const [copied, setCopied] = useState(false);

  const handleClick = async (e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      await api.writeClipboardText(value, true);
      setCopied(true);
      onCopied?.(value);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      // ignore
    }
  };

  const toneCls = forceLightSurface
    ? copied
      ? "border-emerald-600/45 bg-emerald-500/22 text-emerald-800"
      : "border-emerald-600/35 bg-emerald-500/14 text-emerald-800 hover:bg-emerald-500/22"
    : copied
      ? "border-emerald-500/40 bg-emerald-500/20 text-emerald-700 dark:text-emerald-300"
      : "border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300 hover:bg-emerald-500/20";

  return (
    <motion.button
      type="button"
      whileHover={{ scale: 1.03 }}
      whileTap={{ scale: 0.94 }}
      onClick={handleClick}
      title="点击一键复制"
      className={`inline-flex items-center gap-1 rounded-md border transition cursor-pointer whitespace-nowrap ${toneCls} ${compact ? "md-fs-xs px-1.5 py-0.5" : "px-2 py-0.5 text-xs"} font-bold`}
    >
      <span data-no-i18n="true">{value}</span>
      <AnimatePresence mode="wait" initial={false}>
        {copied ? (
          <motion.span
            key="copied"
            initial={{ scale: 0.55, opacity: 0, rotate: -18 }}
            animate={{ scale: 1, opacity: 1, rotate: 0 }}
            exit={{ scale: 0.7, opacity: 0 }}
            transition={{ duration: 0.15, ease: [0.16, 1, 0.3, 1] }}
            className={`md-fs-2xs inline-flex items-center gap-0.5 font-extrabold ${
              forceLightSurface
                ? "text-emerald-700"
                : "text-emerald-600 dark:text-emerald-300"
            }`}
          >
            <Check className="h-3 w-3 stroke-[2.75]" />
            <span>已复制</span>
          </motion.span>
        ) : (
          <motion.span
            key="idle"
            initial={{ scale: 0.75, opacity: 0 }}
            animate={{ scale: 1, opacity: 0.75 }}
            exit={{ scale: 0.75, opacity: 0 }}
            transition={{ duration: 0.12 }}
            className="inline-flex items-center"
          >
            <Copy className="h-2.5 w-2.5" />
          </motion.span>
        )}
      </AnimatePresence>
    </motion.button>
  );
};

// ======================== 智能验证 / 激活 / 重置链接胶囊 (ActionLinkChip) ========================

export const ActionLinkChip: React.FC<{
  url: string;
  label?: string;
  compact?: boolean;
  onCopied?: (url: string) => void;
  onOpenExternal?: (url: string) => void;
}> = ({
  url,
  label = "验证链接",
  compact = false,
  onCopied,
  onOpenExternal,
}) => {
  const [copied, setCopied] = useState(false);

  const hostHint = (() => {
    try {
      return new URL(url).hostname.replace(/^www\./i, "");
    } catch {
      return "";
    }
  })();

  const handleCopy = async (e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      await api.writeClipboardText(url);
      setCopied(true);
      onCopied?.(url);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      // ignore
    }
  };

  return (
    <span
      onClick={(e) => e.stopPropagation()}
      className={`inline-flex items-center rounded-md border transition whitespace-nowrap ${
        copied
          ? "border-emerald-500/40 bg-emerald-500/18 text-emerald-700 dark:text-emerald-300"
          : "border-sky-500/28 bg-sky-500/10 text-sky-700 dark:text-sky-300 hover:bg-sky-500/18"
      }`}
    >
      <button
        type="button"
        onClick={handleCopy}
        title={`点击复制验证链接${hostHint ? ` (${hostHint})` : ""}\n${url}`}
        className={`inline-flex items-center gap-1 font-bold cursor-pointer ${
          compact ? "md-fs-xs px-1.5 py-0.5" : "px-2 py-0.5 text-xs"
        }`}
      >
        <Link2 className="h-2.5 w-2.5 shrink-0 opacity-85" />
        <span>{label}</span>
        <AnimatePresence mode="wait" initial={false}>
          {copied ? (
            <motion.span
              key="copied"
              initial={{ scale: 0.55, opacity: 0, rotate: -18 }}
              animate={{ scale: 1, opacity: 1, rotate: 0 }}
              exit={{ scale: 0.7, opacity: 0 }}
              transition={{ duration: 0.15, ease: [0.16, 1, 0.3, 1] }}
              className="md-fs-2xs inline-flex items-center gap-0.5 font-extrabold text-emerald-600 dark:text-emerald-300"
            >
              <Check className="h-3 w-3 stroke-[2.75]" />
              <span>已复制</span>
            </motion.span>
          ) : (
            <motion.span
              key="idle"
              initial={{ scale: 0.75, opacity: 0 }}
              animate={{ scale: 1, opacity: 0.7 }}
              exit={{ scale: 0.75, opacity: 0 }}
              transition={{ duration: 0.12 }}
              className="inline-flex items-center"
            >
              <Copy className="h-2.5 w-2.5" />
            </motion.span>
          )}
        </AnimatePresence>
      </button>
      {onOpenExternal && (
        <button
          type="button"
          onClick={(e) => {
            e.stopPropagation();
            onOpenExternal(url);
          }}
          title={`在外部浏览器直接打开\n${url}`}
          className="inline-flex items-center justify-center border-l border-sky-500/20 px-1 py-0.5 opacity-75 hover:opacity-100 hover:bg-sky-500/15 rounded-r-md transition cursor-pointer"
        >
          <ExternalLink className="h-2.5 w-2.5" />
        </button>
      )}
    </span>
  );
};

// ======================== 2FA TOTP 6 位实时动态码 + 30 秒倒计时圆环 (TotpCountdownChip · 模块级共享单一定时器按需零开销停启) ========================

const totpClockListeners = new Set<() => void>();
const totpSubscriberGetters = new Map<() => void, () => HTMLElement | null>();
let totpClockTimer: number | null = null;
let totpNowSecSnapshot = Math.floor(Date.now() / 1000);
let totpAttrObserver: MutationObserver | null = null;
let totpVisBound = false;

function hasAnyVisibleTotpSubscriber(): boolean {
  if (totpClockListeners.size === 0) return false;
  for (const cb of totpClockListeners) {
    const getEl = totpSubscriberGetters.get(cb);
    const el = getEl ? getEl() : null;
    // 初次提交尚未绑定 ref 或真实位于可见非隐藏树中时视为活跃订阅者
    if (!el || !el.closest("[aria-hidden='true'], [inert]")) {
      return true;
    }
  }
  return false;
}

function canRunTotpClock(): boolean {
  if (typeof document === "undefined") return false;
  if (totpClockListeners.size === 0) return false;
  if (document.hidden) return false;
  const root = document.documentElement;
  if (
    root.getAttribute("data-hibernated") === "1" ||
    root.getAttribute("data-app-locked") === "1"
  ) {
    return false;
  }
  return hasAnyVisibleTotpSubscriber();
}

function tickTotpClock(): void {
  if (!canRunTotpClock()) {
    if (totpClockTimer !== null && typeof window !== "undefined") {
      window.clearInterval(totpClockTimer);
      totpClockTimer = null;
    }
    return;
  }
  const nextSec = Math.floor(Date.now() / 1000);
  if (nextSec !== totpNowSecSnapshot) {
    totpNowSecSnapshot = nextSec;
    totpClockListeners.forEach((cb) => {
      const getEl = totpSubscriberGetters.get(cb);
      const el = getEl ? getEl() : null;
      if (!el || !el.closest("[aria-hidden='true'], [inert]")) {
        cb();
      }
    });
  }
}

function syncTotpClockRunning(): void {
  if (typeof window === "undefined" || typeof document === "undefined") return;
  if (canRunTotpClock()) {
    const freshSec = Math.floor(Date.now() / 1000);
    const changed = freshSec !== totpNowSecSnapshot;
    totpNowSecSnapshot = freshSec;
    if (totpClockTimer === null) {
      totpClockTimer = window.setInterval(tickTotpClock, 1000);
    }
    if (changed) {
      totpClockListeners.forEach((cb) => {
        const getEl = totpSubscriberGetters.get(cb);
        const el = getEl ? getEl() : null;
        if (!el || !el.closest("[aria-hidden='true'], [inert]")) {
          cb();
        }
      });
    }
  } else if (totpClockTimer !== null) {
    window.clearInterval(totpClockTimer);
    totpClockTimer = null;
  }
}

function ensureTotpEnvWatchers(): void {
  if (typeof document === "undefined") return;
  if (!totpVisBound) {
    totpVisBound = true;
    document.addEventListener("visibilitychange", syncTotpClockRunning);
  }
  if (!totpAttrObserver && typeof MutationObserver !== "undefined") {
    totpAttrObserver = new MutationObserver(() => {
      syncTotpClockRunning();
    });
    totpAttrObserver.observe(document.documentElement, {
      attributes: true,
      subtree: true,
      attributeFilter: [
        "data-hibernated",
        "data-app-locked",
        "aria-hidden",
        "inert",
      ],
    });
  }
}

function teardownTotpEnvWatchersIfIdle(): void {
  if (totpClockListeners.size > 0) return;
  if (totpClockTimer !== null && typeof window !== "undefined") {
    window.clearInterval(totpClockTimer);
    totpClockTimer = null;
  }
  if (totpVisBound && typeof document !== "undefined") {
    totpVisBound = false;
    document.removeEventListener("visibilitychange", syncTotpClockRunning);
  }
  if (totpAttrObserver) {
    totpAttrObserver.disconnect();
    totpAttrObserver = null;
  }
}

const NOOP_TOTP_SUBSCRIBE = () => () => {};

function getTotpNowSecSnapshot(): number {
  return totpNowSecSnapshot;
}

export const TotpCountdownChip: React.FC<{
  code: string;
  remainingSeconds?: number;
  period?: number;
  onCopy: () => void | Promise<void>;
}> = ({ code, remainingSeconds, period = 30, onCopy }) => {
  const [copied, setCopied] = useState(false);
  const chipRef = useRef<HTMLButtonElement | null>(null);
  const copyTimerRef = useRef<number | null>(null);

  const subscribeSelf = useCallback((onStoreChange: () => void) => {
    totpClockListeners.add(onStoreChange);
    totpSubscriberGetters.set(onStoreChange, () => chipRef.current);
    ensureTotpEnvWatchers();
    syncTotpClockRunning();
    return () => {
      totpClockListeners.delete(onStoreChange);
      totpSubscriberGetters.delete(onStoreChange);
      syncTotpClockRunning();
      teardownTotpEnvWatchersIfIdle();
    };
  }, []);

  const nowSec = React.useSyncExternalStore(
    remainingSeconds === undefined ? subscribeSelf : NOOP_TOTP_SUBSCRIBE,
    getTotpNowSecSnapshot,
    getTotpNowSecSnapshot,
  );

  useEffect(() => {
    if (remainingSeconds === undefined) {
      syncTotpClockRunning();
    }
  }, [remainingSeconds]);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  const safePeriod = Math.max(1, period);
  const effectiveRem =
    remainingSeconds !== undefined
      ? remainingSeconds
      : safePeriod - (nowSec % safePeriod);
  const clampedRem = Math.max(0, Math.min(safePeriod, effectiveRem));
  const urgent = clampedRem <= 5;
  const formatted =
    code.length === 6 ? `${code.slice(0, 3)} ${code.slice(3)}` : code || "------";
  const r = 4.6;
  const circ = 2 * Math.PI * r;
  const dashOffset = circ * (1 - clampedRem / safePeriod);

  const handleClick = async (e: React.MouseEvent) => {
    e.stopPropagation();
    await onCopy();
    setCopied(true);
    if (copyTimerRef.current !== null) {
      window.clearTimeout(copyTimerRef.current);
    }
    copyTimerRef.current = window.setTimeout(() => {
      copyTimerRef.current = null;
      setCopied(false);
    }, 1400);
  };

  return (
    <motion.button
      ref={chipRef}
      type="button"
      whileTap={{ scale: 0.94 }}
      onClick={handleClick}
      title={`2FA 动态验证码（剩余 ${clampedRem} 秒刷新）· 单击复制`}
      className={`md-fs-2xs inline-flex items-center gap-1 rounded-md border px-1.5 py-0.5 font-mono font-bold transition cursor-pointer shrink-0 ${
        copied
          ? "border-emerald-500/40 bg-emerald-500/18 text-emerald-700 dark:text-emerald-300"
          : urgent
            ? "border-amber-500/38 bg-amber-500/12 text-amber-700 dark:text-amber-300 hover:bg-amber-500/20"
            : "border-violet-500/28 bg-violet-500/10 text-violet-700 dark:text-violet-300 hover:bg-violet-500/20"
      }`}
    >
      <svg
        width="12"
        height="12"
        viewBox="0 0 12 12"
        className="-rotate-90 shrink-0"
        aria-hidden="true"
      >
        <circle
          cx="6"
          cy="6"
          r={r}
          fill="none"
          stroke="currentColor"
          strokeOpacity="0.2"
          strokeWidth="1.6"
        />
        <circle
          cx="6"
          cy="6"
          r={r}
          fill="none"
          stroke="currentColor"
          strokeWidth="1.65"
          strokeLinecap="round"
          strokeDasharray={circ}
          strokeDashoffset={dashOffset}
          style={{ transition: "stroke-dashoffset 0.35s linear" }}
        />
      </svg>
      <span data-no-i18n="true" className="tracking-tight">
        {formatted}
      </span>
      {/* 恒定等宽原位反馈区：以隐形 "30s" 锁定固定列宽，原地弹簧切入绿色对勾 0px 不撑宽不挤位 */}
      <span
        data-no-i18n="true"
        className="relative inline-grid place-items-center font-sans text-[10px] tabular-nums"
      >
        <span aria-hidden="true" className="invisible col-start-1 row-start-1">
          {`${safePeriod}s`}
        </span>
        <AnimatePresence mode="wait" initial={false}>
          {copied ? (
            <motion.span
              key="copied"
              initial={{ scale: 0.45, opacity: 0, rotate: -22 }}
              animate={{ scale: 1, opacity: 1, rotate: 0 }}
              exit={{ scale: 0.6, opacity: 0 }}
              transition={SPRING_FAST}
              className="col-start-1 row-start-1 inline-flex items-center justify-center text-emerald-600 dark:text-emerald-300"
            >
              <Check className="h-3 w-3 stroke-[2.85]" />
            </motion.span>
          ) : (
            <motion.span
              key="countdown"
              initial={{ scale: 0.85, opacity: 0 }}
              animate={{ scale: 1, opacity: 0.72 }}
              exit={{ scale: 0.85, opacity: 0 }}
              transition={{ duration: 0.11 }}
              className="col-start-1 row-start-1 justify-self-end"
            >
              {`${clampedRem}s`}
            </motion.span>
          )}
        </AnimatePresence>
      </span>
    </motion.button>
  );
};

// ======================== 无打勾弹簧滑动开关 (UiSwitch) ========================

export interface UiSwitchProps {
  checked: boolean;
  onChange: (next: boolean) => void;
  disabled?: boolean;
  size?: "sm" | "md";
  title?: string;
}

export const UiSwitch: React.FC<UiSwitchProps> = ({
  checked,
  onChange,
  disabled = false,
  size = "md",
  title,
}) => {
  const trackCls =
    size === "sm"
      ? "h-[1.12rem] w-[2.0rem] p-[0.13rem]"
      : "h-[1.32rem] w-[2.36rem] p-[0.15rem]";
  const thumbCls =
    size === "sm" ? "h-[0.86rem] w-[0.86rem]" : "h-[1.02rem] w-[1.02rem]";

  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      title={title}
      onClick={(e) => {
        e.stopPropagation();
        if (!disabled) onChange(!checked);
      }}
      className={`relative inline-flex shrink-0 items-center rounded-full transition-colors duration-200 ${trackCls} ${
        checked
          ? "justify-end md-accent-gradient shadow-[0_0_10px_var(--md-accent-soft)]"
          : "justify-start bg-slate-300/85 dark:bg-white/16 hover:bg-slate-400/80 dark:hover:bg-white/24"
      } ${disabled ? "opacity-40 cursor-not-allowed" : "cursor-pointer"}`}
    >
      <motion.span
        layout
        transition={SPRING_FAST}
        className={`block rounded-full bg-white shadow-sm ${thumbCls}`}
      />
    </button>
  );
};

// ======================== 无打勾光点行选择器 (UiRowSelector) ========================

export interface UiRowSelectorProps {
  checked: boolean;
  indeterminate?: boolean;
  disabled?: boolean;
  onChange: (ev?: React.MouseEvent<HTMLButtonElement>) => void;
  title?: string;
}

export const UiRowSelector: React.FC<UiRowSelectorProps> = ({
  checked,
  indeterminate = false,
  disabled = false,
  onChange,
  title,
}) => {
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={indeterminate ? "mixed" : checked}
      disabled={disabled}
      title={title}
      onClick={(e) => {
        e.stopPropagation();
        if (!disabled) onChange(e);
      }}
      className={`relative inline-flex h-[1.08rem] w-[1.08rem] shrink-0 items-center justify-center rounded-[6px] border transition-all duration-150 ${
        checked
          ? "md-accent-gradient border-transparent shadow-[0_0_8px_var(--md-accent-soft)]"
          : indeterminate
            ? "md-active-pill border"
            : "border-slate-300/95 dark:border-white/22 bg-white/75 dark:bg-white/[0.04] hover:border-[var(--md-accent)]"
      } ${disabled ? "opacity-35 cursor-not-allowed" : "cursor-pointer"}`}
    >
      {checked ? (
        <motion.span
          initial={{ scale: 0.4, opacity: 0 }}
          animate={{ scale: 1, opacity: 1 }}
          transition={SPRING_FAST}
          className="h-[0.42rem] w-[0.42rem] rounded-full bg-white shadow-2xs"
        />
      ) : indeterminate ? (
        <span
          className="h-[2px] w-[0.52rem] rounded-full"
          style={{ backgroundColor: "var(--md-accent)" }}
        />
      ) : null}
    </button>
  );
};

// ======================== 8 主题自适应毛玻璃定制下拉选择器 (UiSelect) ========================

export interface UiSelectOption {
  value: string;
  label: string;
  subtitle?: string;
  dotColor?: string;
  badge?: string;
  disabled?: boolean;
  noI18n?: boolean;
}

export interface UiSelectProps {
  value: string;
  options: UiSelectOption[];
  onChange: (value: string) => void;
  placeholder?: string;
  disabled?: boolean;
  size?: "sm" | "md";
  className?: string;
  menuMinWidth?: number;
  align?: "left" | "right";
}

export const UiSelect: React.FC<UiSelectProps> = ({
  value,
  options,
  onChange,
  placeholder = "请选择…",
  disabled = false,
  size = "md",
  className = "",
  menuMinWidth,
  align = "left",
}) => {
  const [open, setOpen] = useState(false);
  const [highlightedIndex, setHighlightedIndex] = useState<number>(-1);
  const highlightedIndexRef = useRef<number>(-1);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const latestSelectRef = useRef<{
    options: UiSelectOption[];
    value: string;
    onChange: (value: string) => void;
  }>({ options, value, onChange });
  latestSelectRef.current = { options, value, onChange };

  const resolveDefaultHighlightIdx = useCallback(
    (opts: UiSelectOption[], curVal: string): number => {
      const matchedIdx = opts.findIndex(
        (o) => o.value === curVal && !o.disabled,
      );
      if (matchedIdx >= 0) return matchedIdx;
      return opts.findIndex((o) => !o.disabled);
    },
    [],
  );

  const updateHighlight = useCallback(
    (nextIdx: number, shouldScroll = false) => {
      highlightedIndexRef.current = nextIdx;
      setHighlightedIndex(nextIdx);
      if (shouldScroll && nextIdx >= 0) {
        const itemEl = menuRef.current?.querySelector<HTMLElement>(
          `[data-ui-select-idx="${nextIdx}"]`,
        );
        itemEl?.scrollIntoView({ block: "nearest" });
      }
    },
    [],
  );
  const [pos, setPos] = useState<{
    top?: number;
    bottom?: number;
    left: number;
    minWidth: number;
    maxHeight: number;
    placement: "bottom" | "top";
  } | null>(null);

  const selectedOpt = options.find((o) => o.value === value) ?? null;

  const computePosition = useCallback(() => {
    const el = triggerRef.current;
    if (!el) return null;
    const rect = el.getBoundingClientRect();
    const minW = Math.max(rect.width, menuMinWidth ?? 148);
    const measuredW = menuRef.current?.offsetWidth || minW;
    const spaceBelow = window.innerHeight - rect.bottom - 12;
    const spaceAbove = rect.top - 12;
    const flipUp = spaceBelow < 190 && spaceAbove > spaceBelow;
    const maxHeight = Math.max(
      120,
      Math.min(272, (flipUp ? spaceAbove : spaceBelow) - 8),
    );
    let left = align === "right" ? rect.right - measuredW : rect.left;
    left = Math.max(
      10,
      Math.min(left, Math.max(10, window.innerWidth - measuredW - 10)),
    );

    if (flipUp) {
      return {
        bottom: window.innerHeight - rect.top + 6,
        left,
        minWidth: minW,
        maxHeight,
        placement: "top" as const,
      };
    }
    return {
      top: rect.bottom + 6,
      left,
      minWidth: minW,
      maxHeight,
      placement: "bottom" as const,
    };
  }, [align, menuMinWidth]);

  const updatePosition = useCallback(() => {
    const next = computePosition();
    if (next) {
      setPos((prev) =>
        prev &&
        prev.top === next.top &&
        prev.bottom === next.bottom &&
        prev.left === next.left &&
        prev.minWidth === next.minWidth &&
        prev.maxHeight === next.maxHeight &&
        prev.placement === next.placement
          ? prev
          : next,
      );
    }
  }, [computePosition]);

  useLayoutEffect(() => {
    if (!open) return;
    const initIdx = resolveDefaultHighlightIdx(
      latestSelectRef.current.options,
      latestSelectRef.current.value,
    );
    updateHighlight(initIdx, true);
  }, [open, resolveDefaultHighlightIdx, updateHighlight]);

  useEffect(() => {
    if (!open) return;
    const cur = highlightedIndexRef.current;
    if (cur < 0 || cur >= options.length || options[cur]?.disabled) {
      updateHighlight(resolveDefaultHighlightIdx(options, value), true);
    }
  }, [open, options, resolveDefaultHighlightIdx, updateHighlight, value]);

  useLayoutEffect(() => {
    if (!open) return;
    updatePosition();
    const menuEl = menuRef.current;
    if (!menuEl || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(() => {
      updatePosition();
    });
    ro.observe(menuEl);
    return () => ro.disconnect();
  }, [align, open, options.length, updatePosition]);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (ev: MouseEvent) => {
      const target = ev.target as Node | null;
      if (!target) return;
      if (triggerRef.current?.contains(target)) return;
      if (menuRef.current?.contains(target)) return;
      setOpen(false);
    };
    const findEdgeEnabledIdx = (
      opts: UiSelectOption[],
      fromStart: boolean,
    ): number => {
      if (fromStart) {
        return opts.findIndex((o) => !o.disabled);
      }
      for (let i = opts.length - 1; i >= 0; i--) {
        if (!opts[i].disabled) return i;
      }
      return -1;
    };
    const findSteppedEnabledIdx = (
      opts: UiSelectOption[],
      curIdx: number,
      step: 1 | -1,
    ): number => {
      const len = opts.length;
      if (len === 0) return -1;
      if (curIdx < 0 || curIdx >= len) {
        return findEdgeEnabledIdx(opts, step === 1);
      }
      for (let offset = 1; offset <= len; offset++) {
        const candidate = (curIdx + step * offset + len) % len;
        if (!opts[candidate].disabled) {
          return candidate;
        }
      }
      return -1;
    };
    const onKey = (ev: KeyboardEvent) => {
      const { options: curOpts, onChange: fireChange } =
        latestSelectRef.current;
      if (ev.key === "Escape") {
        ev.preventDefault();
        ev.stopPropagation();
        ev.stopImmediatePropagation();
        setOpen(false);
        triggerRef.current?.focus();
        return;
      }
      if (ev.key === "Tab") {
        setOpen(false);
        return;
      }
      if (ev.key === "ArrowDown" || ev.key === "ArrowUp") {
        ev.preventDefault();
        ev.stopPropagation();
        ev.stopImmediatePropagation();
        const nextIdx = findSteppedEnabledIdx(
          curOpts,
          highlightedIndexRef.current,
          ev.key === "ArrowDown" ? 1 : -1,
        );
        if (nextIdx >= 0) {
          updateHighlight(nextIdx, true);
        }
        return;
      }
      if (ev.key === "Home" || ev.key === "End") {
        ev.preventDefault();
        ev.stopPropagation();
        ev.stopImmediatePropagation();
        const nextIdx = findEdgeEnabledIdx(curOpts, ev.key === "Home");
        if (nextIdx >= 0) {
          updateHighlight(nextIdx, true);
        }
        return;
      }
      if (ev.key === "Enter" || ev.key === " ") {
        ev.preventDefault();
        ev.stopPropagation();
        ev.stopImmediatePropagation();
        const curIdx = highlightedIndexRef.current;
        const targetOpt = curIdx >= 0 ? curOpts[curIdx] : undefined;
        if (targetOpt && !targetOpt.disabled) {
          fireChange(targetOpt.value);
          setOpen(false);
          triggerRef.current?.focus();
        }
      }
    };
    const onResize = () => {
      updatePosition();
    };
    const onScroll = (ev: Event) => {
      if (
        menuRef.current &&
        ev.target instanceof Node &&
        menuRef.current.contains(ev.target)
      ) {
        return;
      }
      const triggerEl = triggerRef.current;
      if (!triggerEl) {
        setOpen(false);
        return;
      }
      const tRect = triggerEl.getBoundingClientRect();
      if (
        tRect.bottom <= 4 ||
        tRect.top >= window.innerHeight - 4 ||
        tRect.right <= 4 ||
        tRect.left >= window.innerWidth - 4
      ) {
        setOpen(false);
        return;
      }
      if (
        ev.target instanceof HTMLElement &&
        ev.target !== document.documentElement &&
        ev.target !== document.body &&
        ev.target.contains(triggerEl)
      ) {
        const cRect = ev.target.getBoundingClientRect();
        if (
          tRect.bottom <= cRect.top + 4 ||
          tRect.top >= cRect.bottom - 4 ||
          tRect.right <= cRect.left + 4 ||
          tRect.left >= cRect.right - 4
        ) {
          setOpen(false);
          return;
        }
      }
      updatePosition();
    };
    const closeSelect = () => setOpen(false);
    window.addEventListener("mousedown", onPointerDown, true);
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("resize", onResize);
    window.addEventListener("scroll", onScroll, true);
    window.addEventListener("maildesk-app-locked", closeSelect);
    window.addEventListener("maildesk-iframe-pointerdown", closeSelect);
    return () => {
      window.removeEventListener("mousedown", onPointerDown, true);
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("resize", onResize);
      window.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("maildesk-app-locked", closeSelect);
      window.removeEventListener("maildesk-iframe-pointerdown", closeSelect);
    };
  }, [open, updateHighlight, updatePosition]);

  const padCls =
    size === "sm" ? "px-2.5 py-1 text-xs" : "px-3 py-1.5 text-xs";

  return (
    <>
      <button
        ref={triggerRef}
        type="button"
        disabled={disabled}
        aria-haspopup="listbox"
        aria-expanded={open}
        onKeyDown={(e) => {
          if (disabled || open) return;
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            e.stopPropagation();
            const nextPos = computePosition();
            if (nextPos) setPos(nextPos);
            updateHighlight(resolveDefaultHighlightIdx(options, value));
            setOpen(true);
          }
        }}
        onClick={(e) => {
          e.stopPropagation();
          if (disabled) return;
          if (open) {
            setOpen(false);
          } else {
            const nextPos = computePosition();
            if (nextPos) setPos(nextPos);
            updateHighlight(resolveDefaultHighlightIdx(options, value));
            setOpen(true);
          }
        }}
        className={`md-input inline-flex items-center justify-between gap-2 rounded-xl border bg-white/90 dark:bg-white/[0.045] text-left font-medium transition ${padCls} ${
          open
            ? "border-[var(--md-accent)] ring-2 ring-[var(--md-accent-soft)] text-slate-900 dark:text-white"
            : "border-slate-200/90 dark:border-white/10 text-slate-700 dark:text-slate-200 hover:border-slate-300 dark:hover:border-white/20"
        } ${disabled ? "opacity-40 cursor-not-allowed" : "cursor-pointer"} ${className}`}
      >
        <span className="flex items-center gap-1.5 min-w-0 truncate">
          {selectedOpt?.dotColor && (
            <span
              className="h-2 w-2 shrink-0 rounded-full"
              style={{ backgroundColor: selectedOpt.dotColor }}
            />
          )}
          <span
            data-no-i18n={selectedOpt?.noI18n ? "true" : undefined}
            className={`truncate ${
              selectedOpt ? "" : "text-slate-400 dark:text-slate-500"
            }`}
          >
            {selectedOpt ? selectedOpt.label : placeholder}
          </span>
        </span>
        <ChevronDown
          className={`h-3.5 w-3.5 shrink-0 text-slate-400 transition-transform duration-200 ${
            open ? "rotate-180 text-[var(--md-accent)]" : ""
          }`}
        />
      </button>

      {typeof document !== "undefined" &&
        createPortal(
          <AnimatePresence>
            {open && pos && (
              <motion.div
                ref={menuRef}
                initial={{
                  opacity: 0,
                  scale: 0.915,
                  y: pos.placement === "bottom" ? -8 : 8,
                }}
                animate={{ opacity: 1, scale: 1, y: 0 }}
                exit={{
                  opacity: 0,
                  scale: 0.95,
                  y: pos.placement === "bottom" ? -5 : 5,
                  transition: TRANSITION_POPOVER_EXIT,
                }}
                transition={TRANSITION_POPOVER}
                style={{
                  position: "fixed",
                  top: pos.top,
                  bottom: pos.bottom,
                  left: pos.left,
                  minWidth: pos.minWidth,
                  maxWidth: "min(24rem, calc(100vw - 20px))",
                  maxHeight: pos.maxHeight,
                  transformOrigin:
                    pos.placement === "bottom"
                      ? align === "right"
                        ? "top right"
                        : "top left"
                      : align === "right"
                        ? "bottom right"
                        : "bottom left",
                  zIndex: 120,
                }}
                onMouseDown={(e) => e.stopPropagation()}
                onClick={(e) => e.stopPropagation()}
                className="md-popover-surface overflow-y-auto rounded-2xl border border-slate-200/90 dark:border-white/14 p-1.5 text-xs select-none"
              >
                {options.length === 0 ? (
                  <div className="px-3 py-2 text-center text-slate-400">
                    暂无可选项
                  </div>
                ) : (
                  <div role="listbox" className="space-y-0.5">
                    {options.map((opt, idx) => {
                      const active = opt.value === value;
                      const isHighlighted =
                        !opt.disabled && idx === highlightedIndex;
                      return (
                        <button
                          key={opt.value}
                          type="button"
                          role="option"
                          aria-selected={active}
                          data-ui-select-idx={idx}
                          disabled={opt.disabled}
                          onMouseEnter={() => {
                            if (
                              !opt.disabled &&
                              highlightedIndexRef.current !== idx
                            ) {
                              updateHighlight(idx);
                            }
                          }}
                          onClick={(e) => {
                            e.stopPropagation();
                            if (opt.disabled) return;
                            onChange(opt.value);
                            setOpen(false);
                            triggerRef.current?.focus();
                          }}
                          className={`flex w-full items-center justify-between gap-2.5 rounded-xl px-2.5 py-1.5 text-left transition ${
                            active
                              ? `md-active-pill border font-semibold text-slate-900 dark:text-white ${
                                  isHighlighted
                                    ? "ring-1 ring-[var(--md-accent-border)]"
                                    : ""
                                }`
                              : isHighlighted
                                ? "border border-slate-200/75 dark:border-white/10 bg-slate-100/90 dark:bg-white/[0.08] text-slate-900 dark:text-white"
                                : "border border-transparent text-slate-700 dark:text-slate-200 hover:bg-slate-100/85 dark:hover:bg-white/[0.07]"
                          } ${
                            opt.disabled
                              ? "opacity-40 cursor-not-allowed"
                              : "cursor-pointer"
                          }`}
                        >
                          <div className="flex items-center gap-2 min-w-0">
                            {opt.dotColor && (
                              <span
                                className="h-2 w-2 shrink-0 rounded-full shadow-2xs"
                                style={{ backgroundColor: opt.dotColor }}
                              />
                            )}
                            <div className="min-w-0">
                              <div
                                data-no-i18n={opt.noI18n ? "true" : undefined}
                                className="truncate"
                              >
                                {opt.label}
                              </div>
                              {opt.subtitle && (
                                <div
                                  data-no-i18n={opt.noI18n ? "true" : undefined}
                                  className="md-fs-2xs truncate text-slate-400"
                                >
                                  {opt.subtitle}
                                </div>
                              )}
                            </div>
                          </div>

                          <div className="flex items-center gap-1.5 shrink-0">
                            {opt.badge && (
                              <span className="md-fs-2xs rounded-md bg-slate-200/70 dark:bg-white/10 px-1.5 py-0.5 text-slate-500 dark:text-slate-300">
                                {opt.badge}
                              </span>
                            )}
                            {active && (
                              <span className="md-dot-accent h-2 w-2 rounded-full" />
                            )}
                          </div>
                        </button>
                      );
                    })}
                  </div>
                )}
              </motion.div>
            )}
          </AnimatePresence>,
          document.body,
        )}
    </>
  );
};

export const AnimatedNumber: React.FC<{ value: number }> = ({ value }) => {
  const [display, setDisplay] = useState(value);
  const prevRef = useRef(value);

  useEffect(() => {
    const from = prevRef.current;
    const to = value;
    prevRef.current = value;
    if (from === to) return;

    // 冷启动首屏快照注入阶段直接落位最终数值，避免开窗瞬间多个 rAF 循环并发抢占帧预算
    if (performance.now() < 650) {
      setDisplay(to);
      return;
    }

    const start = performance.now();
    const duration = 340;
    let raf = 0;
    const tick = (now: number) => {
      const t = Math.min(1, (now - start) / duration);
      const eased = 1 - Math.pow(1 - t, 3);
      setDisplay(Math.round(from + (to - from) * eased));
      if (t < 1) raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [value]);

  return <>{display.toLocaleString()}</>;
};

// ======================== GPU 零重绘光标追光 Bento 卡片 ========================

export const SpotlightCard: React.FC<
  React.HTMLAttributes<HTMLDivElement> & {
    children: React.ReactNode;
  }
> = ({ className = "", onMouseMove, children, ...rest }) => {
  const handleMouseMove = (e: React.MouseEvent<HTMLDivElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    e.currentTarget.style.setProperty("--spot-x", `${e.clientX - rect.left}px`);
    e.currentTarget.style.setProperty("--spot-y", `${e.clientY - rect.top}px`);
    onMouseMove?.(e);
  };

  return (
    <div
      {...rest}
      onMouseMove={handleMouseMove}
      className={`md-card md-spotlight-card ${className}`}
    >
      {children}
    </div>
  );
};

// ======================== Sonner 风格堆叠式弹簧通知中心（悬停自动暂停计时 + 智能语义色彩） ========================

export type ToastTone = "accent" | "success" | "warn" | "error";

export interface ToastItem {
  id: string;
  message: string;
  code?: string;
  tone?: ToastTone;
  actionLabel?: string;
  onAction?: () => void;
  durationMs?: number;
  resetSeq?: number;
}

function inferToastTone(item: ToastItem): ToastTone {
  if (item.tone) return item.tone;
  const m = item.message;
  if (
    /(失败|错误|异常|无效|无法|拒绝|损坏|失敗|錯誤|異常|無效|無法|拒絕|損壞|\b(?:failed|error|invalid|unable|denied|refused|corrupt)\b|エラー|無効|拒否|실패|오류|무효|거부|ошибк|не удалось|неверн|отказ|falló|no se pudo|inválid|erreur|échec|impossible)/i.test(
      m,
    )
  ) {
    return "error";
  }
  if (
    /(警告|跳过|停止|频繁|超时|限流|未连接|跳過|超時|未連接|\b(?:warning|skipped|stopped|timeout|rate.?limit)\b|スキップ|タイムアウト|경고|건너뜀|중지|시간 초과|предупрежд|пропущ|останов|тайм-аут|advertencia|omitid|detenid|avertissement|ignoré|arrêté)/i.test(
      m,
    )
  ) {
    return "warn";
  }
  if (
    /(成功|已复制|已完成|已保存|已开启|已导出|已更新|已恢复|已添加|已生成|就绪|已複製|已儲存|已開啟|已匯出|已恢復|\b(?:success|copied|saved|completed|exported|updated|restored|added|ready)\b|完了|コピーしました|保存しました|성공|복사됨|복사했습니다|저장됨|완료|успеш|скопирован|сохранен|готово|éxito|copiad|guardad|completad|succès|copié|enregistré|terminé|✅|✨|⚡)/i.test(
      m,
    )
  ) {
    return "success";
  }
  return "accent";
}

const TOAST_TONE_STYLES: Record<
  ToastTone,
  { dotCls: string; barBg: string }
> = {
  accent: {
    dotCls: "md-dot-accent",
    barBg: "linear-gradient(90deg, var(--md-accent), var(--md-accent-2))",
  },
  success: {
    dotCls: "bg-emerald-500 shadow-[0_0_8px_rgba(16,185,129,0.65)]",
    barBg: "linear-gradient(90deg, #10b981, #14b8a6)",
  },
  warn: {
    dotCls: "bg-amber-500 shadow-[0_0_8px_rgba(245,158,11,0.65)]",
    barBg: "linear-gradient(90deg, #f59e0b, #ea580c)",
  },
  error: {
    dotCls: "bg-rose-500 shadow-[0_0_8px_rgba(244,63,94,0.65)]",
    barBg: "linear-gradient(90deg, #f43f5e, #e11d48)",
  },
};

const ToastCard: React.FC<{
  item: ToastItem;
  idx: number;
  expanded: boolean;
  onDismiss: (id: string) => void;
}> = ({ item, idx, expanded, onDismiss }) => {
  const totalMs = item.durationMs ?? 3800;
  const resetSeq = item.resetSeq ?? 0;
  const remainingRef = useRef(totalMs);
  const startedAtRef = useRef(performance.now());
  const prevResetSeqRef = useRef(resetSeq);
  const onDismissRef = useRef(onDismiss);
  onDismissRef.current = onDismiss;

  // 每次悬停恢复或同内容通知原地刷新时重锚定 CSS 进度动画相位，确保 CSS 动画与 JS 剩余毫秒数严格同步
  const [barSync, setBarSync] = useState<{
    epoch: number;
    elapsedMs: number;
  }>({ epoch: 0, elapsedMs: 0 });

  if (prevResetSeqRef.current !== resetSeq) {
    prevResetSeqRef.current = resetSeq;
    remainingRef.current = totalMs;
    startedAtRef.current = performance.now();
  }

  useEffect(() => {
    setBarSync((prev) => ({
      epoch: prev.epoch + 1,
      elapsedMs: Math.max(0, Math.min(totalMs, totalMs - remainingRef.current)),
    }));
  }, [resetSeq, totalMs]);

  useEffect(() => {
    if (expanded) {
      return;
    }
    const rem = Math.max(0, remainingRef.current);
    if (rem <= 16) {
      const immediateTimer = window.setTimeout(() => {
        onDismissRef.current(item.id);
      }, 16);
      return () => window.clearTimeout(immediateTimer);
    }
    startedAtRef.current = performance.now();
    setBarSync((prev) => ({
      epoch: prev.epoch + 1,
      elapsedMs: Math.max(0, Math.min(totalMs, totalMs - rem)),
    }));
    const timer = window.setTimeout(() => {
      onDismissRef.current(item.id);
    }, rem);
    return () => {
      window.clearTimeout(timer);
      const elapsed = performance.now() - startedAtRef.current;
      remainingRef.current = Math.max(0, remainingRef.current - elapsed);
    };
  }, [expanded, item.id, resetSeq, totalMs]);

  const tone = inferToastTone(item);
  const toneStyle = TOAST_TONE_STYLES[tone];
  const stackScale = expanded ? 1 : Math.max(0.88, 1 - idx * 0.045);
  const stackY = expanded ? 0 : idx * 10;
  const stackOpacity = expanded ? 1 : Math.max(0.45, 1 - idx * 0.2);

  return (
    <motion.div
      layout
      initial={{ opacity: 0, y: 24, scale: 0.92 }}
      animate={{
        opacity: stackOpacity,
        y: -stackY,
        scale: stackScale,
      }}
      exit={{ opacity: 0, x: 36, scale: 0.92 }}
      transition={SPRING_FAST}
      style={{
        zIndex: 50 - idx,
        marginTop: expanded ? 0 : idx === 0 ? 0 : "-2.9rem",
      }}
      className={`pointer-events-auto relative w-full ${
        expanded ? "pt-2" : ""
      }`}
    >
      <motion.div
        key={`pulse-${resetSeq}`}
        initial={resetSeq > 0 ? { scale: 0.972 } : false}
        animate={{ scale: 1 }}
        transition={SPRING_FAST}
        className="md-modal-surface relative w-full overflow-hidden rounded-2xl border border-slate-200/85 dark:border-white/12 px-3.5 py-2.5 shadow-xl backdrop-blur-xl"
      >
        <div className="flex items-center gap-2.5">
          <span
            className={`h-2 w-2 shrink-0 rounded-full ${toneStyle.dotCls}`}
          />
          <div className="min-w-0 flex-1 text-xs font-medium text-slate-800 dark:text-slate-100 leading-snug break-words">
            {item.message}
          </div>

          {item.code && <CopyChip compact value={item.code} />}

          {item.actionLabel && item.onAction && (
            <button
              type="button"
              onClick={() => {
                item.onAction?.();
                onDismiss(item.id);
              }}
              className="md-active-pill md-text-accent md-fs-sm shrink-0 rounded-lg border px-2 py-1 font-bold transition hover:opacity-85 cursor-pointer"
            >
              {item.actionLabel}
            </button>
          )}

          <button
            type="button"
            onClick={() => onDismiss(item.id)}
            className="shrink-0 rounded-md p-1 text-slate-400 hover:bg-slate-200/60 dark:hover:bg-white/10 hover:text-slate-600 dark:hover:text-slate-200 transition cursor-pointer"
            title="关闭通知"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>

        {/* 底部倒计时收缩进度细线（鼠标悬停展开堆栈时自动冻结暂停，恢复及原地刷新时与 JS 剩余毫秒严格对齐） */}
        <div
          key={`bar-${resetSeq}-${barSync.epoch}`}
          style={{
            transformOrigin: "left",
            background: toneStyle.barBg,
            animationName: "md-toast-countdown",
            animationDuration: `${totalMs}ms`,
            animationTimingFunction: "linear",
            animationFillMode: "forwards",
            animationDelay: `-${Math.round(barSync.elapsedMs)}ms`,
            animationPlayState: expanded ? "paused" : "running",
          }}
          className="absolute inset-x-0 bottom-0 h-[2px] opacity-80"
        />
      </motion.div>
    </motion.div>
  );
};

export const ToastStack: React.FC<{
  toasts: ToastItem[];
  onDismiss: (id: string) => void;
}> = ({ toasts, onDismiss }) => {
  const [expanded, setExpanded] = useState(false);
  const visible = toasts.slice(-4).reverse(); // index 0 为最新通知

  useEffect(() => {
    if (toasts.length === 0 && expanded) {
      setExpanded(false);
    }
  }, [expanded, toasts.length]);

  return (
    <div
      onMouseEnter={() => setExpanded(true)}
      onMouseLeave={() => setExpanded(false)}
      className={`fixed bottom-5 right-5 z-[75] flex w-[min(24rem,calc(100vw-2rem))] flex-col-reverse items-end ${
        expanded && visible.length > 0
          ? "pointer-events-auto"
          : "pointer-events-none"
      }`}
    >
      <AnimatePresence initial={false}>
        {visible.map((item, idx) => (
          <ToastCard
            key={item.id}
            item={item}
            idx={idx}
            expanded={expanded}
            onDismiss={onDismiss}
          />
        ))}
      </AnimatePresence>
    </div>
  );
};

// ======================== 邮件阅读器一键打印 / 导出 PDF (Windows 原生 Print to PDF) ========================

export function printEmailDetailToPdf(
  detail: import("../types").MailMessageDetail,
  translated?: {
    subject: string;
    html: string;
    plainText: string;
    usesHtml: boolean;
  } | null,
): void {
  const s = detail.summary;
  const esc = (raw: string) =>
    (raw || "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");

  const subj = (translated ? translated.subject : s.subject) || tr("（无主题）");
  const usesHtml = translated ? translated.usesHtml : detail.usesHtml;
  const htmlBody = translated ? translated.html : detail.sanitizedWebHtml;
  const textBody = translated ? translated.plainText : detail.textBody;

  let extraHeadStyles = "";
  let renderedBody = "";
  if (usesHtml && htmlBody.trim()) {
    const parsed = new DOMParser().parseFromString(htmlBody, "text/html");
    parsed
      .querySelectorAll("script, meta[http-equiv]")
      .forEach((el) => el.remove());
    extraHeadStyles = Array.from(parsed.head.querySelectorAll("style"))
      .map((st) => st.outerHTML)
      .join("\n");
    const bodyStyleAttr = parsed.body?.getAttribute("style");
    const inner = parsed.body ? parsed.body.innerHTML : htmlBody;
    renderedBody = bodyStyleAttr
      ? `<div style="${esc(bodyStyleAttr)}">${inner}</div>`
      : inner;
  } else {
    renderedBody = `<pre style="white-space:pre-wrap;word-break:break-word;font-family:system-ui,'Microsoft YaHei UI',sans-serif;font-size:13.5px;line-height:1.65;margin:0;">${esc(
      textBody,
    )}</pre>`;
  }

  const formattedTime =
    formatFullLocalTime(s.receivedAt || s.createdAt) ||
    s.receivedAt ||
    s.createdAt ||
    "";

  const noteRow = s.note?.trim()
    ? `<tr><td style="color:#64748b;width:96px;padding:3px 0;">${esc(
        tr("邮件备注："),
      )}</td><td style="color:#b45309;font-weight:600;">${esc(
        s.note,
      )}</td></tr>`
    : "";

  const docLang =
    typeof document !== "undefined" && document.documentElement.lang
      ? document.documentElement.lang
      : "zh-CN";

  const docHtml = `<!DOCTYPE html>
<html lang="${esc(docLang)}">
<head>
<meta charset="UTF-8" />
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; font-src data:;" />
<title>${esc(subj)}</title>
<style>
  @page { margin: 14mm; }
  body {
    margin: 0;
    padding: 0;
    background: #ffffff;
    color: #0f172a;
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "Microsoft YaHei UI", sans-serif;
    -webkit-print-color-adjust: exact;
    print-color-adjust: exact;
  }
  .hdr {
    border-bottom: 1.5px solid #cbd5e1;
    padding-bottom: 12px;
    margin-bottom: 16px;
  }
  .hdr h1 {
    font-size: 18px;
    margin: 0 0 10px 0;
    line-height: 1.4;
    word-break: break-word;
  }
  .meta {
    width: 100%;
    font-size: 12.5px;
    border-collapse: collapse;
  }
  .meta td { vertical-align: top; word-break: break-word; }
  img { max-width: 100% !important; height: auto !important; }
</style>
${extraHeadStyles}
</head>
<body>
  <div class="hdr">
    <h1>${esc(subj)}</h1>
    <table class="meta">
      <tr><td style="color:#64748b;width:96px;padding:3px 0;">${esc(
        tr("发件人："),
      )}</td><td>${esc(s.senderDisplay || s.sender)}</td></tr>
      <tr><td style="color:#64748b;padding:3px 0;">${esc(
        tr("收件邮箱："),
      )}</td><td>${esc(s.recipients.join(", ") || s.accountEmail)}</td></tr>
      <tr><td style="color:#64748b;padding:3px 0;">${esc(
        tr("时间："),
      )}</td><td>${esc(formattedTime)}</td></tr>
      ${noteRow}
    </table>
  </div>
  <div>${renderedBody}</div>
</body>
</html>`;

  document
    .querySelectorAll('iframe[data-md-print-frame="1"]')
    .forEach((old) => {
      try {
        old.remove();
      } catch {
        // ignore
      }
    });

  const iframe = document.createElement("iframe");
  iframe.setAttribute("data-md-print-frame", "1");
  iframe.style.position = "fixed";
  iframe.style.right = "0";
  iframe.style.bottom = "0";
  iframe.style.width = "0";
  iframe.style.height = "0";
  iframe.style.border = "0";
  iframe.style.opacity = "0";
  iframe.setAttribute("aria-hidden", "true");
  document.body.appendChild(iframe);

  let removed = false;
  const removeNow = () => {
    if (removed) return;
    removed = true;
    try {
      iframe.remove();
    } catch {
      // ignore
    }
  };
  const fallbackCleanup = () => {
    window.setTimeout(removeNow, 65000);
  };

  const win = iframe.contentWindow;
  const doc = iframe.contentDocument || win?.document;
  if (!win || !doc) {
    removeNow();
    return;
  }
  doc.open();
  doc.write(docHtml);
  doc.close();
  win.addEventListener("afterprint", removeNow, { once: true });

  window.setTimeout(() => {
    try {
      win.focus();
      win.print();
    } finally {
      fallbackCleanup();
    }
  }, 180);
}

// ======================== 统一邮件删除 / 批量删除确认弹窗（支持同步删除服务器原件 & 无墓碑重新接收） ========================

export const DeleteMessagesModal: React.FC<{
  count: number;
  scopeLabel?: string;
  busy?: boolean;
  initialSkipTombstone?: boolean;
  onConfirm: (deleteRemote: boolean, skipTombstone?: boolean) => void;
  onClose: () => void;
}> = ({
  count,
  scopeLabel,
  busy = false,
  initialSkipTombstone = false,
  onConfirm,
  onClose,
}) => {
  useLocale();
  const rootRef = useRef<HTMLDivElement | null>(null);
  const [deleteRemote, setDeleteRemote] = useState(false);
  const [skipTombstone, setSkipTombstone] = useState(initialSkipTombstone);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.isComposing || e.keyCode === 229) return;
      if (
        busy ||
        document.documentElement.getAttribute("data-app-locked") === "1"
      ) {
        return;
      }
      if (e.key === "Enter") {
        // 仅当自身位于全局模态栈最顶层且无展开中的下拉菜单时才响应回车确认，避免顶层叠有二次确认框时误触删信
        if (!isElementInTopModal(rootRef.current)) return;
        if (document.querySelector("[data-ui-select-idx]")) return;
        if (
          e.target instanceof HTMLElement &&
          e.target.closest(
            "button:not([data-confirm-delete]), [role='switch'], input, select, textarea",
          )
        ) {
          return;
        }
        e.preventDefault();
        onConfirm(deleteRemote, !deleteRemote && skipTombstone);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [busy, deleteRemote, skipTombstone, onConfirm]);

  return (
    <ModalShell
      onClose={busy ? undefined : onClose}
      maxWidthClass="max-w-md"
      zIndexClass="z-[72]"
    >
      <div
        ref={rootRef}
        className="flex items-center justify-between border-b border-slate-200/70 dark:border-white/[0.08] px-5 py-3.5"
      >
        <div className="flex items-center gap-2">
          <span className="flex h-7 w-7 items-center justify-center rounded-xl bg-red-500/12 text-red-600 dark:text-red-400">
            <Trash2 className="h-4 w-4" />
          </span>
          <h3 className="text-sm font-bold text-slate-900 dark:text-white">
            {count > 1 ? `批量删除 ${count} 封邮件` : "删除邮件"}
          </h3>
        </div>
        <button
          type="button"
          disabled={busy}
          onClick={onClose}
          className="rounded-lg p-1 text-slate-400 hover:bg-slate-100 dark:hover:bg-white/8 hover:text-slate-600 disabled:opacity-40 transition cursor-pointer"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="p-5 space-y-3.5 text-xs">
        <div className="text-slate-600 dark:text-slate-300 leading-relaxed">
          {scopeLabel ? (
            <>
              确认删除 <b data-no-i18n="true" className="text-slate-900 dark:text-white">{tr(scopeLabel)}</b> 吗？
            </>
          ) : count > 1 ? (
            <>
              确认删除所选的 <b className="text-slate-900 dark:text-white">{count}</b> 封邮件吗？
            </>
          ) : (
            "确认删除此封邮件吗？"
          )}
        </div>

        <div
          onClick={() => !busy && setDeleteRemote((v) => !v)}
          className={`flex items-start justify-between gap-3 rounded-2xl border p-3.5 transition cursor-pointer select-none ${
            deleteRemote
              ? "border-red-500/40 bg-red-500/10"
              : "border-slate-200/80 dark:border-white/10 bg-slate-50/80 dark:bg-white/[0.03] hover:bg-slate-100/80 dark:hover:bg-white/[0.05]"
          }`}
        >
          <div className="space-y-1 min-w-0">
            <div
              className={`font-bold ${
                deleteRemote
                  ? "text-red-700 dark:text-red-300"
                  : "text-slate-800 dark:text-slate-100"
              }`}
            >
              同时从远端邮箱服务器彻底删除原邮件
            </div>
            <p className="md-fs-2xs text-slate-500 dark:text-slate-400 leading-relaxed">
              {deleteRemote
                ? "已开启：将通过 IMAP / POP3 / Graph 连接服务器永久删除对应原邮件（不可恢复）"
                : "默认关闭：仅删除本机缓存并记录防重拉标记（后续刷新取件不会重复拉回，服务器原件安全保留）"}
            </p>
          </div>
          <div className="pt-0.5 shrink-0" onClick={(e) => e.stopPropagation()}>
            <UiSwitch
              checked={deleteRemote}
              disabled={busy}
              onChange={(on) => {
                setDeleteRemote(on);
                if (on) setSkipTombstone(false);
              }}
            />
          </div>
        </div>

        {!deleteRemote && (
          <div
            onClick={() => !busy && setSkipTombstone((v) => !v)}
            className={`flex items-start justify-between gap-3 rounded-2xl border p-3.5 transition cursor-pointer select-none ${
              skipTombstone
                ? "border-amber-500/40 bg-amber-500/10"
                : "border-slate-200/80 dark:border-white/10 bg-slate-50/80 dark:bg-white/[0.03] hover:bg-slate-100/80 dark:hover:bg-white/[0.05]"
            }`}
          >
            <div className="space-y-1 min-w-0">
              <div
                className={`font-bold ${
                  skipTombstone
                    ? "text-amber-700 dark:text-amber-300"
                    : "text-slate-800 dark:text-slate-100"
                }`}
              >
                从本地删除以便重新接收
              </div>
              <p className="md-fs-2xs text-slate-500 dark:text-slate-400 leading-relaxed">
                {skipTombstone
                  ? "已开启：清除本地防重拉记录并重置目录同步游标，下次取件会从邮局重新拉取此邮件"
                  : "开启后不记录防重拉墓碑，方便重新测试提取规则或修复残缺邮件"}
              </p>
            </div>
            <div
              className="pt-0.5 shrink-0"
              onClick={(e) => e.stopPropagation()}
            >
              <UiSwitch
                checked={skipTombstone}
                disabled={busy}
                onChange={setSkipTombstone}
              />
            </div>
          </div>
        )}
      </div>

      <div className="flex justify-end gap-2 border-t border-slate-200/70 dark:border-white/[0.08] px-5 py-3 bg-slate-50/60 dark:bg-white/[0.02] text-xs">
        <button
          type="button"
          disabled={busy}
          onClick={onClose}
          className="rounded-xl px-3.5 py-1.5 font-medium text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-white/6 disabled:opacity-40 transition cursor-pointer"
        >
          取消
        </button>
        <motion.button
          type="button"
          data-confirm-delete
          whileTap={{ scale: 0.96 }}
          disabled={busy}
          onClick={() => onConfirm(deleteRemote, !deleteRemote && skipTombstone)}
          className="inline-flex items-center gap-1.5 rounded-xl bg-gradient-to-r from-red-600 to-rose-600 px-4 py-1.5 font-semibold text-white shadow-sm hover:from-red-500 hover:to-rose-500 disabled:opacity-50 transition cursor-pointer"
        >
          <Trash2 className="h-3.5 w-3.5" />
          {busy
            ? deleteRemote
              ? "正在同步删除服务器邮件…"
              : "正在删除…"
            : deleteRemote
              ? `本地 + 服务器彻底删除 (${count})`
              : skipTombstone
                ? `删除以便重收 (${count})`
                : `确认删除 (${count})`}
        </motion.button>
      </div>
    </ModalShell>
  );
};
