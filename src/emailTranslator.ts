import { api } from "./api";
import type { MailMessageDetail } from "./types";

export interface TranslatedMailResult {
  subject: string;
  html: string;
  plainText: string;
  usesHtml: boolean;
}

const SKIP_TAGS = new Set([
  "SCRIPT",
  "STYLE",
  "NOSCRIPT",
  "CODE",
  "PRE",
  "SVG",
  "TITLE",
  "TEXTAREA",
]);

function isTranslatableSegment(
  raw: string,
  protectedLower?: ReadonlySet<string>,
): boolean {
  const s = raw.trim();
  if (!s) return false;
  if (protectedLower && protectedLower.has(s.toLowerCase())) return false;
  // 必须至少包含一个语言字母或汉字，跳过纯数字验证码、纯符号与纯日期
  if (!/\p{L}/u.test(s)) return false;
  // 保留邮箱地址原样（如 6258589@gmail.com）
  if (/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(s)) return false;
  // 保留纯链接 URL 与 mailto 链接原样
  if (/^(?:https?:\/\/|mailto:)\S+$/i.test(s)) return false;
  return true;
}

function hasSkippedAncestor(node: Node, root: HTMLElement): boolean {
  let cur: Node | null = node.parentNode;
  while (cur && cur !== root) {
    if (cur.nodeType === Node.ELEMENT_NODE) {
      const tag = (cur as Element).tagName.toUpperCase();
      if (SKIP_TAGS.has(tag)) return true;
    }
    cur = cur.parentNode;
  }
  return false;
}

/**
 * 将文本内包含的含字母提取码（如 G-482910）临时替换为抗机器翻译拆分的混合令牌锚点（如 ZXQ7_00_9K），
 * 翻译完成后同时支持精确匹配与容忍空格/逗号/全角标点/大小写改写的正则回退精准还原。
 */
function protectExtractedCodesInText(
  input: string,
  alphaCodes: readonly string[],
): { masked: string; restore: (translated: string) => string } {
  if (!input || alphaCodes.length === 0) {
    return { masked: input, restore: (s) => s };
  }
  let masked = input;
  const pairs: Array<{
    token: string;
    fallbackRe: RegExp;
    legacyNumericRe: RegExp;
    code: string;
  }> = [];
  alphaCodes.forEach((code, idx) => {
    if (!code) return;
    const padIdx = String(idx).padStart(2, "0");
    const token = `ZXQ7_${padIdx}_9K`;
    if (!masked.includes(token) && masked.includes(code)) {
      masked = masked.split(code).join(token);
      const digitPattern = padIdx
        .split("")
        .map((d) => `[${d}${String.fromCharCode(d.charCodeAt(0) + 0xfee0)}]`)
        .join("[\\s_.,，。－-]*");
      const fallbackRe = new RegExp(
        `[ZzＺｚ][\\s_.,，。－-]*[XxＸｘ][\\s_.,，。－-]*[QqＱｑ][\\s_.,，。－-]*[7７][\\s_.,，。－-]*${digitPattern}[\\s_.,，。－-]*[9９][\\s_.,，。－-]*[KkＫｋ]`,
        "g",
      );
      const legacyNumericRe = new RegExp(
        `987[\\s,，.]*654[\\s,，.]*3${idx}9`,
        "g",
      );
      pairs.push({ token, fallbackRe, legacyNumericRe, code });
    }
  });
  if (pairs.length === 0) {
    return { masked: input, restore: (s) => s };
  }
  return {
    masked,
    restore: (translated: string) => {
      let out = translated;
      for (const { token, fallbackRe, legacyNumericRe, code } of pairs) {
        if (out.includes(token)) {
          out = out.split(token).join(code);
        }
        out = out.replace(fallbackRe, () => code);
        out = out.replace(legacyNumericRe, () => code);
      }
      return out;
    },
  };
}

/**
 * 当邮件完成翻译后，若底层 sanitizedWebHtml 因后台异步水合远程图片更新了 <img src="data:image/...">，
 * 将最新的 data: 图片源无损同步进译文 HTML，避免图片加载完成瞬间丢失已翻译正文。
 */
export function syncHydratedImagesIntoTranslatedHtml(
  translatedHtml: string,
  latestSanitizedHtml: string,
): string {
  if (
    !translatedHtml ||
    !latestSanitizedHtml ||
    !latestSanitizedHtml.includes("data:image/")
  ) {
    return translatedHtml;
  }
  try {
    const parser = new DOMParser();
    const trDoc = parser.parseFromString(translatedHtml, "text/html");
    const srcDoc = parser.parseFromString(latestSanitizedHtml, "text/html");
    const trImgs = trDoc.querySelectorAll("img");
    const srcImgs = srcDoc.querySelectorAll("img");
    if (trImgs.length === 0 || srcImgs.length === 0) {
      return translatedHtml;
    }

    let patched = false;
    if (trImgs.length === srcImgs.length) {
      for (let i = 0; i < trImgs.length; i++) {
        const nextSrc = srcImgs[i].getAttribute("src") || "";
        const curSrc = trImgs[i].getAttribute("src") || "";
        if (nextSrc.startsWith("data:image/") && nextSrc !== curSrc) {
          trImgs[i].setAttribute("src", nextSrc);
          patched = true;
        }
        if (!srcImgs[i].hasAttribute("srcset") && trImgs[i].hasAttribute("srcset")) {
          trImgs[i].removeAttribute("srcset");
          patched = true;
        }
      }
    } else {
      // 兜底：按原 URL / data-original-src / alt 匹配已水合图片
      const byKey = new Map<string, string>();
      srcImgs.forEach((img) => {
        const s = img.getAttribute("src") || "";
        if (!s.startsWith("data:image/")) return;
        const orig =
          img.getAttribute("data-original-src") ||
          img.getAttribute("data-md-orig-src") ||
          img.getAttribute("alt") ||
          "";
        if (orig) byKey.set(orig, s);
      });
      trImgs.forEach((img) => {
        const curSrc = img.getAttribute("src") || "";
        if (curSrc.startsWith("data:image/")) return;
        const key =
          img.getAttribute("data-original-src") ||
          img.getAttribute("data-md-orig-src") ||
          curSrc ||
          img.getAttribute("alt") ||
          "";
        const hit = key ? byKey.get(key) : undefined;
        if (hit) {
          img.setAttribute("src", hit);
          img.removeAttribute("srcset");
          patched = true;
        }
      });
    }

    return patched
      ? `<!DOCTYPE html>\n${trDoc.documentElement.outerHTML}`
      : translatedHtml;
  } catch {
    return translatedHtml;
  }
}

/**
 * 无损保留 HTML 邮件原始排版、卡片、表格、图片、Logo、按钮与配色的 DOM 文本节点原位翻译器
 */
export async function translateMailDetailPreservingStyle(
  detail: MailMessageDetail,
  targetLanguage: string,
): Promise<TranslatedMailResult> {
  const origSubject = detail.summary.subject || "";
  const subjTrim = origSubject.trim();
  // 保护已提取的验证码/激活码（例如 G-482910 等含字母验证码），跳过机器翻译改写
  const protectedCodes = Array.from(
    new Set(
      (detail.summary.matchedValues ?? [])
        .map((v) => v.trim())
        .filter(Boolean),
    ),
  );
  const protectedLower = new Set(protectedCodes.map((v) => v.toLowerCase()));
  const alphaProtectedCodes = protectedCodes
    .filter((v) => /\p{L}/u.test(v))
    .sort((a, b) => b.length - a.length);

  // HTML 富文本邮件：仅原位替换 DOM 文本节点，100% 保留所有标签、CSS 与内联图片结构
  if (detail.usesHtml && detail.sanitizedWebHtml.trim()) {
    const parser = new DOMParser();
    const doc = parser.parseFromString(detail.sanitizedWebHtml, "text/html");
    const body = doc.body;

    if (body) {
      const textEntries: Array<{
        node: Text;
        leadingWs: string;
        core: string;
        trailingWs: string;
      }> = [];
      const attrEntries: Array<{
        el: Element;
        attr: string;
        core: string;
      }> = [];

      const uniqueList: string[] = [];
      const uniqueSeen = new Set<string>();
      const pushUnique = (seg: string) => {
        if (!uniqueSeen.has(seg)) {
          uniqueSeen.add(seg);
          uniqueList.push(seg);
        }
      };

      if (isTranslatableSegment(subjTrim, protectedLower)) {
        pushUnique(subjTrim);
      }

      const walker = doc.createTreeWalker(body, NodeFilter.SHOW_TEXT);
      let cur = walker.nextNode();
      while (cur) {
        const textNode = cur as Text;
        if (!hasSkippedAncestor(textNode, body)) {
          const val = textNode.nodeValue ?? "";
          const m = val.match(/^(\s*)([\s\S]*?)(\s*)$/);
          if (m) {
            const [, leadingWs, core, trailingWs] = m;
            if (isTranslatableSegment(core, protectedLower)) {
              textEntries.push({ node: textNode, leadingWs, core, trailingWs });
              pushUnique(core);
            }
          }
        }
        cur = walker.nextNode();
      }

      // 兼容少量使用 <input type="button|submit" value="..."> 的邮件按钮
      body
        .querySelectorAll('input[type="submit"], input[type="button"]')
        .forEach((el) => {
          const v = (el.getAttribute("value") || "").trim();
          if (isTranslatableSegment(v, protectedLower)) {
            attrEntries.push({ el, attr: "value", core: v });
            pushUnique(v);
          }
        });

      if (uniqueList.length === 0) {
        return {
          subject: origSubject,
          html: detail.sanitizedWebHtml,
          plainText: detail.textBody,
          usesHtml: true,
        };
      }

      const maskedPayloads = uniqueList.map((seg) =>
        protectExtractedCodesInText(seg, alphaProtectedCodes),
      );
      const translatedList = await api.translateSegmentsBatch(
        maskedPayloads.map((p) => p.masked),
        targetLanguage,
      );
      const dict = new Map<string, string>();
      for (let i = 0; i < uniqueList.length; i++) {
        const rawTr = translatedList[i] ?? maskedPayloads[i].masked;
        dict.set(uniqueList[i], maskedPayloads[i].restore(rawTr));
      }

      for (const entry of textEntries) {
        const tr = dict.get(entry.core);
        if (tr !== undefined) {
          entry.node.nodeValue = `${entry.leadingWs}${tr}${entry.trailingWs}`;
        }
      }
      for (const a of attrEntries) {
        const tr = dict.get(a.core);
        if (tr !== undefined) {
          a.el.setAttribute(a.attr, tr);
        }
      }

      const serializedHtml = `<!DOCTYPE html>\n${doc.documentElement.outerHTML}`;
      return {
        subject: dict.get(subjTrim) ?? origSubject,
        html: serializedHtml,
        plainText: detail.textBody,
        usesHtml: true,
      };
    }
  }

  // 纯文本邮件：保持在同一个 IsolatedEmailFrame 纸张/护眼暗色阅读器中渲染
  const plainSource = detail.textBody.trim();
  const canTranslatePlain = isTranslatableSegment(plainSource, protectedLower);
  const canTranslateSubj = isTranslatableSegment(subjTrim, protectedLower);
  if (!canTranslatePlain && !canTranslateSubj) {
    return {
      subject: origSubject,
      html: detail.sanitizedWebHtml,
      plainText: detail.textBody,
      usesHtml: false,
    };
  }

  const plainGuard = protectExtractedCodesInText(
    plainSource,
    alphaProtectedCodes,
  );
  const subjGuard = protectExtractedCodesInText(subjTrim, alphaProtectedCodes);

  const [trPlainRaw, trSubjArr] = await Promise.all([
    canTranslatePlain
      ? api.translateMessageBody(plainGuard.masked, targetLanguage)
      : Promise.resolve(detail.textBody),
    canTranslateSubj
      ? api.translateSegmentsBatch([subjGuard.masked], targetLanguage)
      : Promise.resolve([origSubject]),
  ]);

  return {
    subject: canTranslateSubj
      ? subjGuard.restore(trSubjArr[0] ?? subjGuard.masked)
      : origSubject,
    html: "",
    plainText: canTranslatePlain ? plainGuard.restore(trPlainRaw) : detail.textBody,
    usesHtml: false,
  };
}
