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

function isTranslatableSegment(raw: string): boolean {
  const s = raw.trim();
  if (!s) return false;
  // 必须至少包含一个语言字母或汉字，跳过纯数字验证码、纯符号与纯日期
  if (!/\p{L}/u.test(s)) return false;
  // 保留邮箱地址原样（如 6258589@gmail.com）
  if (/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(s)) return false;
  // 保留纯链接 URL 原样
  if (/^(?:https?|mailto):\/\/\S+$/i.test(s)) return false;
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
 * 无损保留 HTML 邮件原始排版、卡片、表格、图片、Logo、按钮与配色的 DOM 文本节点原位翻译器
 */
export async function translateMailDetailPreservingStyle(
  detail: MailMessageDetail,
  targetLanguage: string,
): Promise<TranslatedMailResult> {
  const origSubject = detail.summary.subject || "";
  const subjTrim = origSubject.trim();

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

      if (isTranslatableSegment(subjTrim)) {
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
            if (isTranslatableSegment(core)) {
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
          if (isTranslatableSegment(v)) {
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

      const translatedList = await api.translateSegmentsBatch(
        uniqueList,
        targetLanguage,
      );
      const dict = new Map<string, string>();
      for (let i = 0; i < uniqueList.length; i++) {
        dict.set(uniqueList[i], translatedList[i] ?? uniqueList[i]);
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
  if (!plainSource && !isTranslatableSegment(subjTrim)) {
    return {
      subject: origSubject,
      html: detail.sanitizedWebHtml,
      plainText: detail.textBody,
      usesHtml: false,
    };
  }

  const [trPlain, trSubjArr] = await Promise.all([
    plainSource
      ? api.translateMessageBody(plainSource, targetLanguage)
      : Promise.resolve(detail.textBody),
    isTranslatableSegment(subjTrim)
      ? api.translateSegmentsBatch([subjTrim], targetLanguage)
      : Promise.resolve([origSubject]),
  ]);

  return {
    subject: trSubjArr[0] ?? origSubject,
    html: "",
    plainText: trPlain,
    usesHtml: false,
  };
}
