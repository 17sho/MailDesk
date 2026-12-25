import {
  Fragment,
  jsx as reactJsx,
  jsxs as reactJsxs,
} from "react/jsx-runtime";
import {
  getCurrentLocale,
  HAS_CJK_RE,
  tr,
  tryTranslateJsxComposite,
  tryTranslateUi,
  type ResolvedLocale,
} from "./core";

export { Fragment };
export type { JSX } from "react/jsx-runtime";

const COMPONENT_STRING_PROPS = [
  "title",
  "subtitle",
  "desc",
  "badge",
  "label",
  "placeholder",
  "emptyText",
  "confirmLabel",
  "cancelLabel",
  "tooltip",
] as const;

const DOM_STRING_PROPS = ["placeholder", "title", "aria-label"] as const;

function translateChildren(children: unknown, locale: ResolvedLocale): unknown {
  if (typeof children === "string") {
    return HAS_CJK_RE.test(children) ? tr(children, locale) : children;
  }

  if (!Array.isArray(children) || children.length === 0) {
    return children;
  }

  let hasCjkText = false;
  let hasObjectChild = false;
  for (let i = 0; i < children.length; i++) {
    const c = children[i];
    if (typeof c === "string") {
      if (HAS_CJK_RE.test(c)) hasCjkText = true;
    } else if (typeof c === "object" && c !== null) {
      hasObjectChild = true;
    }
  }

  if (!hasCjkText) {
    return children;
  }

  // 情况 1：纯文本 + 数字/字符串插值（如 ["已选 ", count, " 封"]）
  if (!hasObjectChild) {
    let joined = "";
    for (let i = 0; i < children.length; i++) {
      const c = children[i];
      if (c === null || c === undefined || typeof c === "boolean") continue;
      joined += String(c);
    }
    const wholeHit = tryTranslateUi(joined, locale);
    if (wholeHit !== null) {
      return wholeHit;
    }
    let changed = false;
    const mapped = children.map((c) => {
      if (typeof c === "string" && HAS_CJK_RE.test(c)) {
        const next = tr(c, locale);
        if (next !== c) changed = true;
        return next;
      }
      return c;
    });
    return changed ? mapped : children;
  }

  // 情况 2：包含内嵌 React 元素（如图标 + 文字，或文字中嵌 <kbd>Ctrl+L</kbd> 及数字计数插值）
  const elementSlots: unknown[] = [];
  let skel = "";
  for (let i = 0; i < children.length; i++) {
    const c = children[i];
    if (c === null || c === undefined || typeof c === "boolean") continue;
    if (typeof c === "string") {
      skel += c;
    } else {
      skel += `{${elementSlots.length}}`;
      elementSlots.push(c);
    }
  }
  const compositeHit = tryTranslateJsxComposite(
    skel.trim(),
    elementSlots,
    locale,
  );
  if (compositeHit !== null) {
    return compositeHit;
  }

  let changed = false;
  const mapped = children.map((c) => {
    if (typeof c === "string" && HAS_CJK_RE.test(c)) {
      const next = tr(c, locale);
      if (next !== c) changed = true;
      return next;
    }
    return c;
  });
  return changed ? mapped : children;
}

function localizeProps(
  type: unknown,
  props: Record<string, unknown>,
  locale: ResolvedLocale,
): Record<string, unknown> {
  if (props["data-no-i18n"]) return props;

  let cloned: Record<string, unknown> | null = null;
  const ensureClone = () => {
    if (!cloned) cloned = { ...props };
    return cloned;
  };

  if (typeof type === "string") {
    for (let i = 0; i < DOM_STRING_PROPS.length; i++) {
      const k = DOM_STRING_PROPS[i];
      const v = props[k];
      if (typeof v === "string" && HAS_CJK_RE.test(v)) {
        const next = tr(v, locale);
        if (next !== v) ensureClone()[k] = next;
      }
    }
    if (type !== "script" && type !== "style" && props.children !== undefined) {
      const nextCh = translateChildren(props.children, locale);
      if (nextCh !== props.children) ensureClone().children = nextCh;
    }
  } else {
    for (let i = 0; i < COMPONENT_STRING_PROPS.length; i++) {
      const k = COMPONENT_STRING_PROPS[i];
      const v = props[k];
      if (typeof v === "string" && HAS_CJK_RE.test(v)) {
        const next = tr(v, locale);
        if (next !== v) ensureClone()[k] = next;
      }
    }
    if (Array.isArray(props.options) && props.options.length > 0) {
      let optChanged = false;
      const nextOpts = props.options.map((item: unknown) => {
        if (!item || typeof item !== "object") return item;
        const rec = item as Record<string, unknown>;
        if (rec.noI18n === true || rec["data-no-i18n"]) return item;
        let nextRec: Record<string, unknown> | null = null;
        if (typeof rec.label === "string" && HAS_CJK_RE.test(rec.label)) {
          const nl = tr(rec.label, locale);
          if (nl !== rec.label) {
            nextRec = { ...rec, label: nl };
            optChanged = true;
          }
        }
        if (typeof rec.subtitle === "string" && HAS_CJK_RE.test(rec.subtitle)) {
          const ns = tr(rec.subtitle, locale);
          if (ns !== rec.subtitle) {
            nextRec = { ...(nextRec || rec), subtitle: ns };
            optChanged = true;
          }
        }
        if (
          typeof rec.description === "string" &&
          HAS_CJK_RE.test(rec.description)
        ) {
          const nd = tr(rec.description, locale);
          if (nd !== rec.description) {
            nextRec = { ...(nextRec || rec), description: nd };
            optChanged = true;
          }
        }
        return nextRec || item;
      });
      if (optChanged) ensureClone().options = nextOpts;
    }
    if (props.children !== undefined) {
      const nextCh = translateChildren(props.children, locale);
      if (nextCh !== props.children) ensureClone().children = nextCh;
    }
  }

  return cloned || props;
}

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function jsx(type: any, props: any, key?: any): any {
  const locale = getCurrentLocale();
  if (locale === "zh-CN" || !props || typeof props !== "object") {
    return reactJsx(type, props, key);
  }
  const nextProps = localizeProps(type, props, locale);
  return reactJsx(type, nextProps, key);
}

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function jsxs(type: any, props: any, key?: any): any {
  const locale = getCurrentLocale();
  if (locale === "zh-CN" || !props || typeof props !== "object") {
    return reactJsxs(type, props, key);
  }
  const nextProps = localizeProps(type, props, locale);
  if (Array.isArray(nextProps.children)) {
    return reactJsxs(type, nextProps, key);
  }
  return reactJsx(type, nextProps, key);
}
