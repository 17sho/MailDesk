import React, { createContext, useContext } from "react";
import {
  loadLocaleBundle,
  type NonZhCnLocale,
  type SingleLocaleBundle,
} from "./dictionaries";

const loadedBundles: Partial<Record<NonZhCnLocale, SingleLocaleBundle>> = {};
const loadingBundlePromises: Partial<
  Record<NonZhCnLocale, Promise<SingleLocaleBundle | null>>
> = {};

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

export type ResolvedLocale = "zh-CN" | NonZhCnLocale;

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

let requestedLocale: ResolvedLocale = detectSystemLocale();
let activeResolvedLocale: ResolvedLocale = requestedLocale;
let fallbackLoadedLocale: NonZhCnLocale | null = null;
let localeSwitchSeq = 0;
let dictReadySeq = 0;
const localeListeners = new Set<() => void>();

function syncDocumentLang(locale: ResolvedLocale): void {
  if (
    typeof document !== "undefined" &&
    document.documentElement.lang !== locale
  ) {
    document.documentElement.lang = locale;
  }
}

function ensureLocaleBundleLoaded(
  locale: NonZhCnLocale,
): Promise<SingleLocaleBundle | null> {
  if (loadedBundles[locale]) {
    return Promise.resolve(loadedBundles[locale]!);
  }
  if (loadingBundlePromises[locale]) {
    return loadingBundlePromises[locale]!;
  }
  const p = loadLocaleBundle(locale)
    .then((mod) => {
      delete loadingBundlePromises[locale];
      loadedBundles[locale] = {
        EXACT_DICT: mod.EXACT_DICT,
        TEMPLATE_DICT: mod.TEMPLATE_DICT,
        JSX_COMPOSITE_DICT: mod.JSX_COMPOSITE_DICT,
      };
      delete compiledTemplatesByLocale[locale];
      if (fallbackLoadedLocale === null) {
        fallbackLoadedLocale = locale;
      }
      // 仅当当前最新目标语种仍是该分包（如冷启动首包到达且尚未经 setCurrentLocale 挂接序号回调）时刷新渲染；
      // 快速连切 en -> ja -> ko 时的旧分包仅静默入库，绝不清空当前有效缓存或惊群重绘
      if (requestedLocale === locale && activeResolvedLocale === locale) {
        syncDocumentLang(locale);
        dictReadySeq += 1;
        localeListeners.forEach((fn) => fn());
      }
      return loadedBundles[locale]!;
    })
    .catch(() => {
      delete loadingBundlePromises[locale];
      return null;
    });
  loadingBundlePromises[locale] = p;
  return p;
}

export function getCurrentLocale(): ResolvedLocale {
  return activeResolvedLocale;
}

export function setCurrentLocale(
  locale: ResolvedLocale,
  notify: boolean = false,
): void {
  const reqChanged = requestedLocale !== locale;
  requestedLocale = locale;

  if (locale === "zh-CN") {
    if (reqChanged) {
      localeSwitchSeq += 1;
    }
    const activeChanged = activeResolvedLocale !== "zh-CN";
    activeResolvedLocale = "zh-CN";
    syncDocumentLang("zh-CN");
    if (activeChanged && notify) {
      dictReadySeq += 1;
      localeListeners.forEach((fn) => fn());
    }
    return;
  }

  // 目标外语分包已在内存就绪：零异步等待，立即原子切换
  if (loadedBundles[locale]) {
    if (reqChanged) {
      localeSwitchSeq += 1;
    }
    fallbackLoadedLocale = locale;
    const activeChanged = activeResolvedLocale !== locale;
    activeResolvedLocale = locale;
    syncDocumentLang(locale);
    if (activeChanged && notify) {
      dictReadySeq += 1;
      localeListeners.forEach((fn) => fn());
    }
    return;
  }

  // 目标外语分包尚未加载：
  // 若当前已处于另一门已加载的非中文语种（或已有 fallbackLoadedLocale 且当前并非简中），
  // 在新分包异步 resolve 前保持上一门已加载外语渲染，彻底杜绝切换瞬间“闪回 1 帧简体中文”
  const switchSeq = reqChanged ? ++localeSwitchSeq : localeSwitchSeq;
  if (
    activeResolvedLocale !== "zh-CN" &&
    !loadedBundles[activeResolvedLocale] &&
    fallbackLoadedLocale &&
    loadedBundles[fallbackLoadedLocale]
  ) {
    activeResolvedLocale = fallbackLoadedLocale;
  } else if (
    activeResolvedLocale === "zh-CN" &&
    fallbackLoadedLocale === null
  ) {
    // 首次从简中或冷启动切入尚未加载的外语：保持当前简中直至目标语种分包一步到位切换
    syncDocumentLang("zh-CN");
  }

  ensureLocaleBundleLoaded(locale).then((bundle) => {
    if (!bundle || switchSeq !== localeSwitchSeq || requestedLocale !== locale) {
      return;
    }
    const needNotify = activeResolvedLocale !== locale;
    fallbackLoadedLocale = locale;
    activeResolvedLocale = locale;
    syncDocumentLang(locale);
    if (needNotify) {
      dictReadySeq += 1;
      localeListeners.forEach((fn) => fn());
    }
  });
}

export function notifyLocaleSubscribers(): void {
  localeListeners.forEach((fn) => fn());
}

/** 空闲阶段预编译当前选定非中文单语种词典与参数化模板正则，避免首次打开大型二级弹窗时同步编译阻塞首帧 */
export function prewarmI18nEngine(): void {
  const targetLocale = requestedLocale;
  if (targetLocale === "zh-CN") return;
  const existing = loadedBundles[targetLocale];
  if (existing) {
    getCompiledTemplates(targetLocale, existing);
    return;
  }
  ensureLocaleBundleLoaded(targetLocale).then((bundle) => {
    if (bundle) {
      getCompiledTemplates(targetLocale, bundle);
    }
  });
}

interface CompiledTemplate {
  re: RegExp;
  prefix: string;
  suffix: string;
  slots: number[];
  rawSlots: Set<number>;
  targetTpl: string;
}

const compiledTemplatesByLocale: Partial<
  Record<NonZhCnLocale, CompiledTemplate[]>
> = {};

function escapeRegexLiteral(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

const RAW_USER_VALUE_PREFIXES = [
  "备注：",
  "备注:",
  "邮件备注：",
  "邮件备注:",
  "主题：",
  "主题:",
  "发件人：",
  "发件人:",
  "收件人：",
  "收件邮箱：",
  "来源接收邮箱：",
  "归属收件邮箱：",
  "未找到包含",
];

function getLiteralSpecificity(skel: string): {
  nonSpaceLiteralLen: number;
  rawLiteralLen: number;
  cjkLiteralLen: number;
  slotCount: number;
} {
  const withoutSlots = skel.replace(/\{\d+\}/g, "");
  const nonSpace = withoutSlots.replace(/\s+/g, "");
  const cjkMatches = nonSpace.match(/[\u4e00-\u9fff]/g);
  const slotMatches = skel.match(/\{\d+\}/g);
  return {
    nonSpaceLiteralLen: nonSpace.length,
    rawLiteralLen: withoutSlots.length,
    cjkLiteralLen: cjkMatches ? cjkMatches.length : 0,
    slotCount: slotMatches ? slotMatches.length : 0,
  };
}

function getCompiledTemplates(
  locale: NonZhCnLocale,
  bundle: SingleLocaleBundle,
): CompiledTemplate[] {
  const cached = compiledTemplatesByLocale[locale];
  if (cached) return cached;

  const entries = Object.entries(bundle.TEMPLATE_DICT);
  // 按固定字面量字符长度降序排序模板正则，使具体长句模板永远优先于宽泛短模板（如 "已复制 {0}"）
  entries.sort((a, b) => {
    const specA = getLiteralSpecificity(a[0]);
    const specB = getLiteralSpecificity(b[0]);
    if (specB.nonSpaceLiteralLen !== specA.nonSpaceLiteralLen) {
      return specB.nonSpaceLiteralLen - specA.nonSpaceLiteralLen;
    }
    if (specB.cjkLiteralLen !== specA.cjkLiteralLen) {
      return specB.cjkLiteralLen - specA.cjkLiteralLen;
    }
    if (specB.rawLiteralLen !== specA.rawLiteralLen) {
      return specB.rawLiteralLen - specA.rawLiteralLen;
    }
    if (specA.slotCount !== specB.slotCount) {
      return specA.slotCount - specB.slotCount;
    }
    return b[0].length - a[0].length;
  });

  const list: CompiledTemplate[] = [];
  for (const [skel, targetTpl] of entries) {
    // 过滤包含连续无分隔槽位（如 "{0}{1}"）的模板，防止跨行劫持篡改邮件主题或未命中文本
    if (skel.includes("}{")) continue;
    const staticClean = skel.replace(/\{\d+\}/g, "").replace(/\s+/g, "");
    const isShortStatic = staticClean.length <= 2;

    const rawSlots = new Set<number>();
    const forceAllRaw = RAW_USER_VALUE_PREFIXES.some((pfx) =>
      skel.startsWith(pfx),
    );
    for (const qm of skel.matchAll(/[「『“"\[（(]\{(\d+)\}[」』”"\]）)]/g)) {
      rawSlots.add(Number(qm[1]));
    }

    const parts = skel.split(/(\{\d+\})/);
    const firstSlotPartIdx = parts.findIndex((p) => /^\{\d+\}$/.test(p));
    let lastSlotPartIdx = -1;
    for (let j = parts.length - 1; j >= 0; j--) {
      if (/^\{\d+\}$/.test(parts[j])) {
        lastSlotPartIdx = j;
        break;
      }
    }
    const prefix =
      firstSlotPartIdx > 0 ? parts.slice(0, firstSlotPartIdx).join("") : "";
    const suffix =
      lastSlotPartIdx >= 0 && lastSlotPartIdx < parts.length - 1
        ? parts.slice(lastSlotPartIdx + 1).join("")
        : "";

    const slots: number[] = [];
    let pattern = "^";
    for (let i = 0; i < parts.length; i++) {
      const p = parts[i];
      if (!p) continue;
      const m = /^\{(\d+)\}$/.exec(p);
      if (m) {
        const slotIdx = Number(m[1]);
        slots.push(slotIdx);
        if (forceAllRaw) rawSlots.add(slotIdx);
        const isLast =
          i === parts.length - 1 || parts.slice(i + 1).every((x) => !x);
        if (skel === "移动 {0}") {
          // 仅匹配拖拽账号徽章（如 "移动 3 个账号" 或 "移动 user@domain.com"），绝不误伤 "移动 10086 账单"
          pattern += "(\\d+\\s*个[\\s\\S]+|[^\\s@]+@[^\\s@]+\\.[^\\s@]+)";
        } else if (skel === "子号 {0}") {
          rawSlots.add(slotIdx);
          pattern += "([^\\s@]+@[^\\s@]+)";
        } else if (isShortStatic) {
          // 静态骨架 <= 2 字的量词短模板（如 "{0}分"、"{0} 个"、"{0} 封"、"收件 {0}"）严格仅匹配数字/计数表达，彻底杜绝篡改 "信用评分" 等用户文本
          pattern += "(\\d[\\d,./\\s%+−-]*)";
        } else if (
          (skel === "Token 刷新完成：成功 {0}/{1}（更新新 RT {2} 个{3}）" &&
            slotIdx === 3) ||
          (skel === "⚡ {0} 新收 {1} 封邮件{2}" && slotIdx === 2)
        ) {
          // 兼容无后缀与带后缀双分支匹配兜底
          pattern += isLast ? "([\\s\\S]*)" : "([\\s\\S]*?)";
        } else {
          pattern += isLast ? "([\\s\\S]+)" : "([\\s\\S]+?)";
        }
      } else {
        pattern += escapeRegexLiteral(p);
      }
    }
    pattern += "$";
    try {
      list.push({
        re: new RegExp(pattern),
        prefix,
        suffix,
        slots,
        rawSlots,
        targetTpl,
      });
    } catch {
      // ignore malformed regex
    }
  }
  compiledTemplatesByLocale[locale] = list;
  return list;
}

const LRU_LIMIT = 2400;
const translationCache = new Map<string, string | null>();
const emittedOutputsByLocale = new Map<ResolvedLocale, Set<string>>();

function rememberEmitted(
  locale: NonZhCnLocale,
  bundle: SingleLocaleBundle,
  out: string,
): void {
  if (!HAS_CJK_RE.test(out) || bundle.EXACT_DICT[out]) return;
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

function tryTranslateTemplate(
  rawInput: string,
  locale: NonZhCnLocale,
  bundle: SingleLocaleBundle,
  depth: number,
): string | null {
  const raw = rawInput.includes("\r")
    ? rawInput.replace(/\r\n?/g, "\n")
    : rawInput;
  for (const tpl of getCompiledTemplates(locale, bundle)) {
    if (tpl.prefix && !raw.startsWith(tpl.prefix)) continue;
    if (tpl.suffix && !raw.endsWith(tpl.suffix)) continue;
    const m = tpl.re.exec(raw);
    if (m) {
      const slotMap = new Map<number, string>();
      for (let i = 0; i < tpl.slots.length; i++) {
        const slotIdx = tpl.slots[i];
        const val = m[i + 1] ?? "";
        let sub = val;
        if (HAS_CJK_RE.test(val)) {
          if (tpl.rawSlots.has(slotIdx)) {
            const trimmedVal = val.trim();
            const exactSlotHit = trimmedVal
              ? bundle.EXACT_DICT[trimmedVal]
              : undefined;
            if (exactSlotHit) {
              const vLeadLen = val.indexOf(trimmedVal);
              sub =
                val.slice(0, vLeadLen) +
                exactSlotHit +
                val.slice(vLeadLen + trimmedVal.length);
            }
          } else if (depth < 2) {
            sub = tryTranslateUi(val, locale, depth + 1) ?? val;
          }
        }
        slotMap.set(slotIdx, sub);
      }
      return tpl.targetTpl.replace(/\{(\d+)\}/g, (_, d) => {
        const n = Number(d);
        return slotMap.has(n) ? slotMap.get(n)! : `{${d}}`;
      });
    }
  }
  return null;
}

/**
 * 尝试翻译已知 MailDesk 界面文案；简体中文模式下零词库加载、零开销直返 null；非中文模式下仅按需加载对应单语种分包。
 */
export function tryTranslateUi(
  rawInput: string,
  locale: ResolvedLocale = activeResolvedLocale,
  depth = 0,
): string | null {
  if (locale === "zh-CN" || !rawInput || !HAS_CJK_RE.test(rawInput)) {
    return null;
  }
  const raw = rawInput.includes("\r")
    ? rawInput.replace(/\r\n?/g, "\n")
    : rawInput;

  let targetLocale: NonZhCnLocale = locale;
  let bundle = loadedBundles[locale];
  if (!bundle) {
    ensureLocaleBundleLoaded(locale);
    const fb =
      activeResolvedLocale !== "zh-CN" && fallbackLoadedLocale
        ? loadedBundles[fallbackLoadedLocale]
        : undefined;
    if (fb && fallbackLoadedLocale) {
      targetLocale = fallbackLoadedLocale;
      bundle = fb;
    } else {
      return null;
    }
  }

  const trimmed = raw.trim();
  if (!trimmed) return null;

  // 幂等保护：若该字符串已是当前语言刚刚产出的译文（如自定义组件属性透传至子 DOM 节点），直接原样保留避免二次跳变
  if (emittedOutputsByLocale.get(targetLocale)?.has(trimmed)) {
    return leadAndTrailIdentity(raw);
  }

  const leadLen = raw.indexOf(trimmed);
  const lead = raw.slice(0, leadLen);
  const trail = raw.slice(leadLen + trimmed.length);

  // 1. O(1) 精确词库命中
  const exact = bundle.EXACT_DICT[trimmed];
  if (exact) {
    rememberEmitted(targetLocale, bundle, exact);
    return lead + exact + trail;
  }

  // 2. LRU 缓存命中
  const cacheKey = `${targetLocale}\0${trimmed}`;
  if (translationCache.has(cacheKey)) {
    const hit = translationCache.get(cacheKey)!;
    return hit === null ? null : lead + hit + trail;
  }

  // 3. 参数化模板骨架匹配（含 O(1) prefix / suffix 短路过滤）
  let resolved = tryTranslateTemplate(trimmed, targetLocale, bundle, depth);

  // 4. 前缀图标/Emoji 剥离匹配（如 "⚡ 测试推送" / "✓ 已复制"）
  if (resolved === null && depth < 2) {
    const symMatch = LEADING_SYMBOL_RE.exec(trimmed);
    if (symMatch && symMatch[0].length < trimmed.length) {
      const rest = trimmed.slice(symMatch[0].length);
      if (HAS_CJK_RE.test(rest)) {
        const sub = tryTranslateUi(rest, targetLocale, depth + 1);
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
        const t = tryTranslateUi(seg, targetLocale, depth + 1);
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
    rememberEmitted(targetLocale, bundle, resolved);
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
  let bundle = loadedBundles[locale];
  if (!bundle) {
    ensureLocaleBundleLoaded(locale);
    const fb =
      activeResolvedLocale !== "zh-CN" && fallbackLoadedLocale
        ? loadedBundles[fallbackLoadedLocale]
        : undefined;
    if (fb) {
      bundle = fb;
    } else {
      return null;
    }
  }
  const tpl =
    bundle.JSX_COMPOSITE_DICT[skeleton] ??
    bundle.JSX_COMPOSITE_DICT[skeleton.replace(/(\{\d+\})\s+/g, "$1")];
  if (!tpl) return null;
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
