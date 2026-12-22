import { flushSync } from "react-dom";
import type { ThemeId } from "./types";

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

export function applyThemeToDom(themeId?: string): ThemeDefinition {
  const theme = getThemeById(themeId);
  const root = document.documentElement;
  root.setAttribute("data-theme", theme.id);
  root.classList.toggle("dark", theme.isDark);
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
 * 全屏圆形光圈扩散 + 流光波纹环主题切换动画：
 * 从点击坐标 (x, y) 以物理减速度向屏幕最远角平滑裁切展开新主题画面，零闪烁 60/120fps。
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

  // 生成跟随扩散前沿的流光冲击波光环
  const ring = document.createElement("div");
  ring.className = "md-theme-shockwave";
  ring.style.left = `${x}px`;
  ring.style.top = `${y}px`;
  ring.style.borderColor = nextTheme.accentSwatch;
  ring.style.boxShadow = `0 0 28px ${nextTheme.accentSwatch}88, inset 0 0 18px ${nextTheme.accentSecondary}66`;
  document.body.appendChild(ring);

  const vt = doc.startViewTransition(() => {
    flushSync(() => {
      applyThemeToDom(nextTheme.id);
      commitState(nextTheme);
    });
  });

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
          duration: 560,
          easing: "cubic-bezier(0.22, 1, 0.36, 1)",
          pseudoElement: "::view-transition-new(root)",
        },
      );

      ring.animate(
        [
          {
            width: "0px",
            height: "0px",
            opacity: 0.95,
          },
          {
            width: `${Math.ceil(maxRadius * 2)}px`,
            height: `${Math.ceil(maxRadius * 2)}px`,
            opacity: 0,
          },
        ],
        {
          duration: 600,
          easing: "cubic-bezier(0.22, 1, 0.36, 1)",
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
