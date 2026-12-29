import { flushSync } from "react-dom";
import {
  computeFontMetrics,
  type ThemeId,
  type ThemeMode,
  type UiPreferences,
} from "./types";

export interface ThemeDefinition {
  id: ThemeId;
  name: string;
  subtitle: string;
  isDark: boolean;
  canvasSwatch: string;
  cardSwatch: string;
  accentSwatch: string;
  accentSecondary: string;
}

export const PAIRED_THEME_MAP: Record<ThemeId, ThemeId> = {
  snow: "obsidian",
  mint: "aurora",
  sakura: "amethyst",
  sand: "oled",
  obsidian: "snow",
  aurora: "mint",
  amethyst: "sakura",
  oled: "sand",
};

export const THEMES: ThemeDefinition[] = [
  {
    id: "snow",
    name: "极简晨光",
    subtitle: "冷白冰晶 · 经典天蓝",
    isDark: false,
    canvasSwatch: "#f5f8fc",
    cardSwatch: "#ffffff",
    accentSwatch: "#2563eb",
    accentSecondary: "#0ea5e9",
  },
  {
    id: "sand",
    name: "暖砂纸张",
    subtitle: "护眼米白 · 琥珀焦糖",
    isDark: false,
    canvasSwatch: "#faf5ec",
    cardSwatch: "#fffdf9",
    accentSwatch: "#d97706",
    accentSecondary: "#ea580c",
  },
  {
    id: "mint",
    name: "薄荷清风",
    subtitle: "玉白微风 · 翠竹青绿",
    isDark: false,
    canvasSwatch: "#f1faf6",
    cardSwatch: "#ffffff",
    accentSwatch: "#059669",
    accentSecondary: "#0d9488",
  },
  {
    id: "sakura",
    name: "雾樱微光",
    subtitle: "柔雾粉白 · 樱花流光",
    isDark: false,
    canvasSwatch: "#fcf4f8",
    cardSwatch: "#ffffff",
    accentSwatch: "#db2777",
    accentSecondary: "#9333ea",
  },
  {
    id: "obsidian",
    name: "曜石深空",
    subtitle: "Linear 蓝黑 · 电光靛青",
    isDark: true,
    canvasSwatch: "#090d16",
    cardSwatch: "#101624",
    accentSwatch: "#3b82f6",
    accentSecondary: "#6366f1",
  },
  {
    id: "aurora",
    name: "极光翡翠",
    subtitle: "北欧森林 · 极光青翠",
    isDark: true,
    canvasSwatch: "#061310",
    cardSwatch: "#0b1f1a",
    accentSwatch: "#10b981",
    accentSecondary: "#06b6d4",
  },
  {
    id: "amethyst",
    name: "星云紫晶",
    subtitle: "暗夜星云 · 霓虹紫罗兰",
    isDark: true,
    canvasSwatch: "#0e091b",
    cardSwatch: "#17102a",
    accentSwatch: "#8b5cf6",
    accentSecondary: "#ec4899",
  },
  {
    id: "oled",
    name: "纯粹黑曜",
    subtitle: "零杂光纯黑 · 钛银冰蓝",
    isDark: true,
    canvasSwatch: "#000000",
    cardSwatch: "#0a0c10",
    accentSwatch: "#38bdf8",
    accentSecondary: "#818cf8",
  },
];

export function getThemeById(id?: string): ThemeDefinition {
  return THEMES.find((t) => t.id === id) ?? THEMES[0];
}

export function isLightThemeId(id?: string): id is ThemeId {
  return id === "snow" || id === "sand" || id === "mint" || id === "sakura";
}

export function isDarkThemeId(id?: string): id is ThemeId {
  return (
    id === "obsidian" || id === "aurora" || id === "amethyst" || id === "oled"
  );
}

export function getSystemPrefersDark(): boolean {
  if (typeof window === "undefined" || !window.matchMedia) return false;
  return window.matchMedia("(prefers-color-scheme: dark)").matches;
}

export function normalizeUiThemePreferences(
  ui: UiPreferences,
  sysDark: boolean = getSystemPrefersDark(),
): UiPreferences {
  const current = getThemeById(ui.themeId);
  const lightPref: ThemeId = isLightThemeId(ui.preferredLightTheme)
    ? ui.preferredLightTheme
    : !current.isDark
      ? current.id
      : PAIRED_THEME_MAP[current.id];
  const darkPref: ThemeId = isDarkThemeId(ui.preferredDarkTheme)
    ? ui.preferredDarkTheme
    : current.isDark
      ? current.id
      : PAIRED_THEME_MAP[current.id];
  const mode: ThemeMode =
    ui.themeMode === "system" ||
    ui.themeMode === "light" ||
    ui.themeMode === "dark"
      ? ui.themeMode
      : current.isDark
        ? "dark"
        : "light";

  const resolvedId: ThemeId =
    mode === "system"
      ? sysDark
        ? darkPref
        : lightPref
      : mode === "dark"
        ? darkPref
        : lightPref;
  const resolvedDef = getThemeById(resolvedId);

  return {
    ...ui,
    themeId: resolvedDef.id,
    darkTheme: resolvedDef.isDark,
    themeMode: mode,
    preferredLightTheme: lightPref,
    preferredDarkTheme: darkPref,
  };
}

export function computeUiAfterPickingTheme(
  prev: UiPreferences,
  pickedId: ThemeId,
  sysDark: boolean = getSystemPrefersDark(),
): UiPreferences {
  const norm = normalizeUiThemePreferences(prev, sysDark);
  const picked = getThemeById(pickedId);
  const nextLight = picked.isDark ? norm.preferredLightTheme! : picked.id;
  const nextDark = picked.isDark ? picked.id : norm.preferredDarkTheme!;

  // 若当前处于“跟随系统”且所选主题的明暗属性恰好与当前系统一致，则保留“跟随系统”状态并更新该侧默认配对主题；
  // 若所选主题与当前系统明暗相反（例如白天系统下主动点选深色主题），立即切为该明暗模式以即刻呈现用户所选效果
  let nextMode: ThemeMode = norm.themeMode ?? "light";
  if (nextMode === "system") {
    if (picked.isDark !== sysDark) {
      nextMode = picked.isDark ? "dark" : "light";
    }
  } else {
    nextMode = picked.isDark ? "dark" : "light";
  }

  return {
    ...norm,
    themeId: picked.id,
    darkTheme: picked.isDark,
    themeMode: nextMode,
    preferredLightTheme: nextLight,
    preferredDarkTheme: nextDark,
  };
}

export function computeUiAfterSettingMode(
  prev: UiPreferences,
  nextMode: ThemeMode,
  sysDark: boolean = getSystemPrefersDark(),
): UiPreferences {
  const norm = normalizeUiThemePreferences(prev, sysDark);
  const targetId: ThemeId =
    nextMode === "system"
      ? sysDark
        ? norm.preferredDarkTheme!
        : norm.preferredLightTheme!
      : nextMode === "dark"
        ? norm.preferredDarkTheme!
        : norm.preferredLightTheme!;
  const targetDef = getThemeById(targetId);
  return {
    ...norm,
    themeMode: nextMode,
    themeId: targetDef.id,
    darkTheme: targetDef.isDark,
  };
}

export function persistThemePrefsToLocalStorage(ui: UiPreferences): void {
  try {
    localStorage.setItem("md.themeId", ui.themeId);
    if (ui.themeMode) localStorage.setItem("md.themeMode", ui.themeMode);
    if (ui.preferredLightTheme) {
      localStorage.setItem("md.preferredLightTheme", ui.preferredLightTheme);
    }
    if (ui.preferredDarkTheme) {
      localStorage.setItem("md.preferredDarkTheme", ui.preferredDarkTheme);
    }
    localStorage.setItem(
      "md.launchAnimation",
      ui.launchAnimation === false ? "0" : "1",
    );
    localStorage.setItem(
      "md.fontSize",
      String(computeFontMetrics(ui.fontSize).pt),
    );
    localStorage.setItem("md.fontWeight", String(ui.fontWeight || 500));
    localStorage.setItem("md.fontFamily", ui.fontFamily || "");
    localStorage.setItem("md.language", ui.language || "system");
  } catch {
    // ignore
  }
}

export function readBootLanguageFromLocalStorage(): import("./types").AppLanguage {
  try {
    const raw = localStorage.getItem("md.language");
    if (
      raw === "system" ||
      raw === "zh-CN" ||
      raw === "zh-TW" ||
      raw === "en" ||
      raw === "ja" ||
      raw === "ko" ||
      raw === "ru" ||
      raw === "es" ||
      raw === "fr"
    ) {
      return raw;
    }
    return "system";
  } catch {
    return "system";
  }
}

export function readBootLaunchAnimationFromLocalStorage(): boolean {
  try {
    return localStorage.getItem("md.launchAnimation") !== "0";
  } catch {
    return true;
  }
}

export function readBootThemeIdFromLocalStorage(): ThemeId {
  try {
    const mode = localStorage.getItem("md.themeMode") as ThemeMode | null;
    const savedId = localStorage.getItem("md.themeId") || "snow";
    const lightPref = localStorage.getItem("md.preferredLightTheme") || "snow";
    const darkPref =
      localStorage.getItem("md.preferredDarkTheme") || "obsidian";
    if (mode === "system") {
      return getThemeById(getSystemPrefersDark() ? darkPref : lightPref).id;
    }
    if (mode === "dark") return getThemeById(darkPref).id;
    if (mode === "light") return getThemeById(lightPref).id;
    return getThemeById(savedId).id;
  } catch {
    return "snow";
  }
}

export function applyThemeToDom(themeId?: string): ThemeDefinition {
  const theme = getThemeById(themeId);
  const root = document.documentElement;
  root.setAttribute("data-theme", theme.id);
  root.classList.toggle("dark", theme.isDark);
  root.style.colorScheme = theme.isDark ? "dark" : "light";
  root.style.backgroundColor = theme.canvasSwatch;
  try {
    localStorage.setItem("md.themeId", theme.id);
  } catch {
    // ignore
  }
  return theme;
}

type ViewTransitionDoc = Document & {
  startViewTransition?: (cb: () => void) => {
    ready: Promise<void>;
    finished: Promise<void>;
  };
};

/**
 * 全屏圆形光圈扩散 + 纯 GPU 合成波纹环主题切换动画：
 * 仅使用 clipPath 与 transform: scale()，零布局重排、零大尺寸阴影重绘，高分屏稳定满帧 120fps。
 */
export function runThemeRippleTransition(
  origin: { x: number; y: number } | null,
  nextThemeId: ThemeId,
  commitState: (theme: ThemeDefinition) => void,
): void {
  const nextTheme = getThemeById(nextThemeId);
  const x = origin?.x ?? window.innerWidth - 96;
  const y = origin?.y ?? 24;
  const maxRadius = Math.hypot(
    Math.max(x, window.innerWidth - x),
    Math.max(y, window.innerHeight - y),
  );

  const doc = document as ViewTransitionDoc;
  const prefersReduced = window.matchMedia(
    "(prefers-reduced-motion: reduce)",
  ).matches;

  if (!doc.startViewTransition || prefersReduced) {
    applyThemeToDom(nextTheme.id);
    commitState(nextTheme);
    return;
  }

  // 固定 240x240 几何尺寸，纯 GPU transform: scale() 扩散，彻底消除 layout thrashing
  const ring = document.createElement("div");
  ring.className = "md-theme-shockwave";
  ring.style.left = `${x}px`;
  ring.style.top = `${y}px`;
  ring.style.borderColor = nextTheme.accentSwatch;
  document.body.appendChild(ring);

  const vt = doc.startViewTransition(() => {
    flushSync(() => {
      applyThemeToDom(nextTheme.id);
      commitState(nextTheme);
    });
  });

  const endScale = Math.max(1, (maxRadius * 2) / 240);

  vt.ready
    .then(() => {
      document.documentElement.animate(
        [
          {
            clipPath: `circle(0px at ${x}px ${y}px)`,
          },
          {
            clipPath: `circle(${Math.ceil(maxRadius)}px at ${x}px ${y}px)`,
          },
        ],
        {
          duration: 520,
          easing: "cubic-bezier(0.25, 1, 0.35, 1)",
          pseudoElement: "::view-transition-new(root)",
        },
      );

      ring.animate(
        [
          {
            transform: "translate(-50%, -50%) scale(0.04)",
            opacity: 0.92,
          },
          {
            transform: `translate(-50%, -50%) scale(${endScale.toFixed(2)})`,
            opacity: 0,
          },
        ],
        {
          duration: 540,
          easing: "cubic-bezier(0.25, 1, 0.35, 1)",
          fill: "forwards",
        },
      );
    })
    .catch(() => {
      // ignore interrupted view transition
    });

  vt.finished
    .catch(() => {})
    .finally(() => {
      ring.remove();
    });
}
