import React, { createContext, useContext } from "react";
import type { LocaleTuple7 } from "./dictionaries";

interface LoadedDictionaries {
  EXACT_DICT: Record<string, LocaleTuple7>;
  TEMPLATE_DICT: Record<string, LocaleTuple7>;
  JSX_COMPOSITE_DICT: Record<string, LocaleTuple7>;
}

let loadedDicts: LoadedDictionaries | null = null;
let loadingDictsPromise: Promise<void> | null = null;

export type AppLanguage =
  | "system"
  | "zh-CN"
  | "zh-TW"
  | "en"
  | "ja"
  | "ko"
  | "ru"
  | "es"
  | "fr";

export type ResolvedLocale =
  | "zh-CN"
  | "zh-TW"
  | "en"
  | "ja"
  | "ko"
  | "ru"
  | "es"
  | "fr";

export const SUPPORTED_LOCALES: readonly ResolvedLocale[] = [
  "zh-CN",
  "zh-TW",
  "en",
  "ja",
  "ko",
  "ru",
  "es",
  "fr",
];

/** 各语言自称（Autonym），确保无论当前处于何种语言都能一眼找回母语 */
export const LOCALE_NATIVE_LABELS: Record<ResolvedLocale, string> = {
  "zh-CN": "简体中文",
  "zh-TW": "繁體中文",
  en: "English",
  ja: "日本語",
  ko: "한국어",
  ru: "Русский",
  es: "Español",
  fr: "Français",
};

const TUPLE_IDX: Record<Exclude<ResolvedLocale, "zh-CN">, number> = {
  "zh-TW": 0,
  en: 1,
  ja: 2,
  ko: 3,
  ru: 4,
  es: 5,
  fr: 6,
};

export const HAS_CJK_RE = /[\u4e00-\u9fff]/;

/** 检测操作系统 / WebView 首选语言 */
export function detectSystemLocale(): ResolvedLocale {
  if (typeof navigator === "undefined") return "zh-CN";
  const list =
    navigator.languages && navigator.languages.length > 0
      ? navigator.languages
      : [navigator.language || "en"];

  for (const raw of list) {
    const lower = (raw || "").toLowerCase().trim();
    if (!lower) continue;
    if (
      lower.startsWith("zh-tw") ||
      lower.startsWith("zh-hk") ||
      lower.startsWith("zh-mo") ||
      lower.includes("hant")
    ) {
      return "zh-TW";
    }
    if (lower.startsWith("zh")) return "zh-CN";
    if (lower.startsWith("ja")) return "ja";
    if (lower.startsWith("ko")) return "ko";
    if (
      lower.startsWith("ru") ||
      lower.startsWith("uk") ||
      lower.startsWith("be") ||
      lower.startsWith("kk")
    ) {
      return "ru";
    }
    if (lower.startsWith("es")) return "es";
    if (lower.startsWith("fr")) return "fr";
    if (lower.startsWith("en")) return "en";
  }
  return "en";
}

export function resolveAppLocale(lang?: string | null): ResolvedLocale {
  if (!lang || lang === "system") {
    return detectSystemLocale();
  }
  if ((SUPPORTED_LOCALES as readonly string[]).includes(lang)) {
    return lang as ResolvedLocale;
  }
  return detectSystemLocale();
}

let activeResolvedLocale: ResolvedLocale = detectSystemLocale();
let dictReadySeq = 0;
const localeListeners = new Set<() => void>();

function ensureDictionariesLoaded(): void {
  if (loadedDicts || loadingDictsPromise) return;
  loadingDictsPromise = import("./dictionaries")
    .then((mod) => {
      loadedDicts = {
        EXACT_DICT: mod.EXACT_DICT,
        TEMPLATE_DICT: mod.TEMPLATE_DICT,
        JSX_COMPOSITE_DICT: mod.JSX_COMPOSITE_DICT,
      };
      compiledTemplates = null;
      translationCache.clear();
      dictReadySeq += 1;
      localeListeners.forEach((fn) => fn());
    })
    .catch(() => {
      loadingDictsPromise = null;
    });
}

export function getCurrentLocale(): ResolvedLocale {
  return activeResolvedLocale;
}

export function setCurrentLocale(
  locale: ResolvedLocale,
  notify: boolean = false,
): void {
  const changed = activeResolvedLocale !== locale;
  activeResolvedLocale = locale;
  if (locale !== "zh-CN" && !loadedDicts) {
    ensureDictionariesLoaded();
  }
  if (typeof document !== "undefined" && document.documentElement.lang !== locale) {
    document.documentElement.lang = locale;
  }
  if (changed && notify) {
    localeListeners.forEach((fn) => fn());
  }
}

export function notifyLocaleSubscribers(): void {
  localeListeners.forEach((fn) => fn());
}

interface CompiledTemplate {
  re: RegExp;
  slots: number[];
  tuple: LocaleTuple7;
}

let compiledTemplates: CompiledTemplate[] | null = null;

function escapeRegexLiteral(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function getCompiledTemplates(): CompiledTemplate[] {
  if (!loadedDicts) return [];
  if (compiledTemplates) return compiledTemplates;
  const entries = Object.entries(loadedDicts.TEMPLATE_DICT);
  // 静态特征越长优先级越高，避免宽泛模板抢先匹配具体模板
  entries.sort((a, b) => {
    const lenA = a[0].replace(/\{\d+\}/g, "").length;
    const lenB = b[0].replace(/\{\d+\}/g, "").length;
    return lenB - lenA;
  });

  const list: CompiledTemplate[] = [];
  for (const [skel, tuple] of entries) {
    const parts = skel.split(/(\{\d+\})/);
    const slots: number[] = [];
    let pattern = "^";
    for (let i = 0; i < parts.length; i++) {
      const p = parts[i];
      if (!p) continue;
      const m = /^\{(\d+)\}$/.exec(p);
      if (m) {
        slots.push(Number(m[1]));
        const isLast = i === parts.length - 1 || parts.slice(i + 1).every((x) => !x);
        pattern += isLast ? "([\\s\\S]+)" : "([\\s\\S]+?)";
      } else {
        pattern += escapeRegexLiteral(p);
      }
    }
    pattern += "$";
    try {
      list.push({ re: new RegExp(pattern), slots, tuple });
    } catch {
      // ignore malformed regex
    }
  }
  compiledTemplates = list;
  return list;
}

const LRU_LIMIT = 2400;
const translationCache = new Map<string, string | null>();
const emittedOutputsByLocale = new Map<ResolvedLocale, Set<string>>();

function rememberEmitted(locale: ResolvedLocale, out: string): void {
  if (!loadedDicts || !HAS_CJK_RE.test(out) || loadedDicts.EXACT_DICT[out]) return;
  let set = emittedOutputsByLocale.get(locale);
  if (!set) {
    set = new Set<string>();
    emittedOutputsByLocale.set(locale, set);
  }
  if (set.size > 4000) set.clear();
  set.add(out);
}

const LEADING_SYMBOL_RE = /^([^\u4e00-\u9fffA-Za-z0-9{\[(（【"“'‘]+)\s*/;

function leadAndTrailIdentity(raw: string): string {
  return raw;
}

/**
 * 尝试翻译已知 MailDesk 界面文案；简体中文模式下零词库加载、零开销直返 null；非中文模式下按需加载八国词库。
 */
export function tryTranslateUi(
  raw: string,
  locale: ResolvedLocale = activeResolvedLocale,
  depth = 0,
): string | null {
  if (locale === "zh-CN" || !raw || !HAS_CJK_RE.test(raw)) return null;
  if (!loadedDicts) {
    ensureDictionariesLoaded();
    return null;
  }

  const trimmed = raw.trim();
  if (!trimmed) return null;

  // 幂等保护：若该字符串已是当前语言刚刚产出的译文（如自定义组件属性透传至子 DOM 节点），直接原样保留避免二次跳变
  if (emittedOutputsByLocale.get(locale)?.has(trimmed)) {
    return leadAndTrailIdentity(raw);
  }

  const idx = TUPLE_IDX[locale];
  const leadLen = raw.indexOf(trimmed);
  const lead = raw.slice(0, leadLen);
  const trail = raw.slice(leadLen + trimmed.length);

  // 1. O(1) 精确词库命中
  const exact = loadedDicts.EXACT_DICT[trimmed];
  if (exact) {
    const out = exact[idx];
    rememberEmitted(locale, out);
    return lead + out + trail;
  }

  // 2. LRU 缓存命中
  const cacheKey = `${locale}\0${trimmed}`;
  if (translationCache.has(cacheKey)) {
    const hit = translationCache.get(cacheKey)!;
    return hit === null ? null : lead + hit + trail;
  }

  let resolved: string | null = null;

  // 3. 参数化模板骨架匹配
  for (const item of getCompiledTemplates()) {
    const m = item.re.exec(trimmed);
    if (m) {
      const slotMap = new Map<number, string>();
      for (let i = 0; i < item.slots.length; i++) {
        const val = m[i + 1] ?? "";
        const sub =
          depth < 2 && HAS_CJK_RE.test(val)
            ? (tryTranslateUi(val, locale, depth + 1) ?? val)
            : val;
        slotMap.set(item.slots[i], sub);
      }
      resolved = item.tuple[idx].replace(/\{(\d+)\}/g, (_, d) => {
        const n = Number(d);
        return slotMap.has(n) ? slotMap.get(n)! : `{${d}}`;
      });
      break;
    }
  }

  // 4. 前缀图标/Emoji 剥离匹配（如 "⚡ 测试推送" / "✓ 已复制"）
  if (resolved === null && depth < 2) {
    const symMatch = LEADING_SYMBOL_RE.exec(trimmed);
    if (symMatch && symMatch[0].length < trimmed.length) {
      const rest = trimmed.slice(symMatch[0].length);
      if (HAS_CJK_RE.test(rest)) {
        const sub = tryTranslateUi(rest, locale, depth + 1);
        if (sub !== null) {
          resolved = `${symMatch[1]} ${sub.trimStart()}`;
        }
      }
    }
  }

  // 5. " · " 复合状态短语拆分匹配
  if (resolved === null && depth < 2 && trimmed.includes(" · ")) {
    const segs = trimmed.split(" · ");
    if (segs.length >= 2 && segs.length <= 4) {
      let anyTranslated = false;
      let allCjkMatched = true;
      const mapped = segs.map((seg) => {
        if (!HAS_CJK_RE.test(seg)) return seg;
        const t = tryTranslateUi(seg, locale, depth + 1);
        if (t !== null) {
          anyTranslated = true;
          return t;
        }
        allCjkMatched = false;
        return seg;
      });
      if (anyTranslated && allCjkMatched) {
        resolved = mapped.join(" · ");
      }
    }
  }

  if (translationCache.size >= LRU_LIMIT) {
    const firstKey = translationCache.keys().next().value;
    if (firstKey !== undefined) translationCache.delete(firstKey);
  }
  translationCache.set(cacheKey, resolved);
  if (resolved !== null) {
    rememberEmitted(locale, resolved);
  }

  return resolved === null ? null : lead + resolved + trail;
}

/** 翻译界面文案（未命中界面词库时原样返回） */
export function tr(
  raw: string,
  locale: ResolvedLocale = activeResolvedLocale,
): string {
  if (!raw || locale === "zh-CN") return raw;
  return tryTranslateUi(raw, locale) ?? raw;
}

/** 翻译含内嵌 React 元素（如 <kbd>Ctrl+L</kbd>）的复合 JSX 子节点 */
export function tryTranslateJsxComposite(
  skeleton: string,
  elements: unknown[],
  locale: ResolvedLocale = activeResolvedLocale,
): unknown[] | null {
  if (locale === "zh-CN") return null;
  if (!loadedDicts) {
    ensureDictionariesLoaded();
    return null;
  }
  const hit = loadedDicts.JSX_COMPOSITE_DICT[skeleton];
  if (!hit) return null;
  const idx = TUPLE_IDX[locale];
  const tpl = hit[idx];
  const parts = tpl.split(/(\{\d+\})/);
  const out: unknown[] = [];
  for (const p of parts) {
    if (!p) continue;
    const m = /^\{(\d+)\}$/.exec(p);
    if (m) {
      const elIdx = Number(m[1]);
      if (elIdx < elements.length) out.push(elements[elIdx]);
    } else {
      out.push(p);
    }
  }
  return out;
}

const I18nContext = createContext<string>(`${activeResolvedLocale}:0`);

function subscribeLocaleStore(cb: () => void): () => void {
  localeListeners.add(cb);
  return () => {
    localeListeners.delete(cb);
  };
}

export const I18nProvider: React.FC<{
  locale: ResolvedLocale;
  children: React.ReactNode;
}> = ({ locale, children }) => {
  setCurrentLocale(locale, false);
  const snap = React.useSyncExternalStore(
    subscribeLocaleStore,
    () => `${activeResolvedLocale}:${dictReadySeq}`,
    () => `${activeResolvedLocale}:${dictReadySeq}`,
  );
  React.useLayoutEffect(() => {
    setCurrentLocale(locale, true);
    notifyLocaleSubscribers();
  }, [locale]);
  return React.createElement(I18nContext.Provider, { value: snap }, children);
};

export function useLocaleSnapshot(): string {
  useContext(I18nContext);
  return React.useSyncExternalStore(
    subscribeLocaleStore,
    () => `${activeResolvedLocale}:${dictReadySeq}`,
    () => `${activeResolvedLocale}:${dictReadySeq}`,
  );
}

export function useLocale(): ResolvedLocale {
  useLocaleSnapshot();
  return activeResolvedLocale;
}
