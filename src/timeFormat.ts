/**
 * 本地时区人性化时间格式化工具：
 * - 自动将后端 UTC / RFC3339 或 SQLite 时间戳转换为用户本机时区；
 * - 今日显示「刚刚」或「HH:mm」，昨日显示「昨天 HH:mm」，同年显示「MM-DD HH:mm」，跨年显示「YYYY-MM-DD」；
 * - 悬停 Tooltip 提供精确到秒的完整本地时间。
 */

import { getCurrentLocale } from "./i18n/core";

function parseIsoSafe(raw?: string | null): Date | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  if (!trimmed) return null;
  // 兼容无时区后缀的 SQLite / ISO UTC 时间格式 "YYYY-MM-DD[ T]HH:MM(:SS(.sss))?"
  const normalized =
    /^\d{4}-\d{2}-\d{2}[ T]\d{2}:\d{2}(:\d{2}(\.\d+)?)?$/.test(trimmed)
      ? `${trimmed.replace(" ", "T")}Z`
      : trimmed;
  const d = new Date(normalized);
  return Number.isNaN(d.getTime()) ? null : d;
}

function pad2(n: number): string {
  return n < 10 ? `0${n}` : String(n);
}

export function formatSmartLocalTime(raw?: string | null): string {
  const d = parseIsoSafe(raw);
  if (!d) return "—";

  const locale = getCurrentLocale();
  const now = new Date();
  const diffMs = now.getTime() - d.getTime();
  if (diffMs >= 0 && diffMs < 45_000) {
    switch (locale) {
      case "zh-TW":
        return "剛剛";
      case "en":
        return "Just now";
      case "ja":
        return "たった今";
      case "ko":
        return "방금";
      case "ru":
        return "только что";
      case "es":
        return "Ahora";
      case "fr":
        return "À l'instant";
      default:
        return "刚刚";
    }
  }

  const hhmm = `${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
  const sameYear = d.getFullYear() === now.getFullYear();
  const sameMonth = sameYear && d.getMonth() === now.getMonth();
  const sameDay = sameMonth && d.getDate() === now.getDate();
  if (sameDay) {
    return hhmm;
  }

  const yesterday = new Date(now);
  yesterday.setDate(now.getDate() - 1);
  const isYesterday =
    d.getFullYear() === yesterday.getFullYear() &&
    d.getMonth() === yesterday.getMonth() &&
    d.getDate() === yesterday.getDate();
  if (isYesterday) {
    const yLabel =
      locale === "en"
        ? "Yesterday"
        : locale === "ja"
          ? "昨日"
          : locale === "ko"
            ? "어제"
            : locale === "ru"
              ? "Вчера"
              : locale === "es"
                ? "Ayer"
                : locale === "fr"
                  ? "Hier"
                  : "昨天";
    return `${yLabel} ${hhmm}`;
  }

  const mmdd = `${pad2(d.getMonth() + 1)}-${pad2(d.getDate())}`;
  if (sameYear) {
    return `${mmdd} ${hhmm}`;
  }
  return `${d.getFullYear()}-${mmdd}`;
}

export function formatFullLocalTime(raw?: string | null): string {
  const d = parseIsoSafe(raw);
  if (!d) return "";
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(
    d.getHours(),
  )}:${pad2(d.getMinutes())}:${pad2(d.getSeconds())}`;
}

/** 将 SQLite 按 UTC 聚合的小时桶（如 "2026-12-23T02" 或 "2026-12-23 02"）转换为本机时区小时标签（如 "12-23 10:00"） */
export function formatHourlyBucketLocal(hourBucket?: string | null): string {
  if (!hourBucket) return "";
  const trimmed = hourBucket.trim();
  const m = trimmed.match(/^(\d{4}-\d{2}-\d{2})[T ](\d{2})$/);
  if (!m) {
    return `${trimmed.slice(5).replace("T", " ")}:00`;
  }
  const d = new Date(`${m[1]}T${m[2]}:00:00Z`);
  if (Number.isNaN(d.getTime())) {
    return `${trimmed.slice(5).replace("T", " ")}:00`;
  }
  return `${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(d.getHours())}:00`;
}

