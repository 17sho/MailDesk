import React, { useId } from "react";
import { useLocale } from "../i18n/core";
import type { ThemeId } from "../types";

export interface BrandLogoPalette {
  bgTop: string;
  bgMid: string;
  bgBottom: string;
  rimColor: string;
  rimOpacity: number;
  backStart: string;
  backEnd: string;
  frontStart: string;
  frontMid: string;
  frontEnd: string;
  flapColor: string;
  frontStrokeOpacity: number;
  pillColor: string;
  dotColor: string;
  dropShadow: string;
}

/**
 * 方案 6（双层棱镜）针对全部 8 款明暗主题的专属晶底与双层折光配色：
 * - 4 款浅色主题采用对应色温的微透冰晶底（天蓝 / 香槟琥珀 / 翠玉薄荷 / 柔雾樱粉），避免在浅色顶栏发灰或融边；
 * - 4 款深色主题采用深邃暗夜宝石玻璃底（蓝曜 / 极光深翠 / 星云紫晶 / 钛银黑曜），彻底告别深色模式下的刺眼白块。
 */
export const THEME_BRAND_LOGO_PALETTES: Record<ThemeId, BrandLogoPalette> = {
  snow: {
    bgTop: "#f8fbff",
    bgMid: "#e0efff",
    bgBottom: "#c7dfff",
    rimColor: "#60a5fa",
    rimOpacity: 0.85,
    backStart: "#22d3ee",
    backEnd: "#0284c7",
    frontStart: "#3b82f6",
    frontMid: "#2563eb",
    frontEnd: "#4f46e5",
    flapColor: "#ffffff",
    frontStrokeOpacity: 0.68,
    pillColor: "#bae6fd",
    dotColor: "#e0f2fe",
    dropShadow: "drop-shadow(0 1px 2.5px rgba(37, 99, 235, 0.22))",
  },
  sand: {
    bgTop: "#fffdf7",
    bgMid: "#fef3c7",
    bgBottom: "#fde09b",
    rimColor: "#f59e0b",
    rimOpacity: 0.82,
    backStart: "#fbbf24",
    backEnd: "#ea580c",
    frontStart: "#f59e0b",
    frontMid: "#d97706",
    frontEnd: "#b45309",
    flapColor: "#fffdf9",
    frontStrokeOpacity: 0.7,
    pillColor: "#fde68a",
    dotColor: "#fef3c7",
    dropShadow: "drop-shadow(0 1px 2.5px rgba(217, 119, 6, 0.24))",
  },
  mint: {
    bgTop: "#f4fdf9",
    bgMid: "#d1fae5",
    bgBottom: "#a7f3d0",
    rimColor: "#34d399",
    rimOpacity: 0.85,
    backStart: "#2dd4bf",
    backEnd: "#0891b2",
    frontStart: "#10b981",
    frontMid: "#059669",
    frontEnd: "#0f766e",
    flapColor: "#ffffff",
    frontStrokeOpacity: 0.68,
    pillColor: "#a7f3d0",
    dotColor: "#d1fae5",
    dropShadow: "drop-shadow(0 1px 2.5px rgba(5, 150, 105, 0.22))",
  },
  sakura: {
    bgTop: "#fff8fc",
    bgMid: "#fce7f3",
    bgBottom: "#f9c6e2",
    rimColor: "#f472b6",
    rimOpacity: 0.84,
    backStart: "#c084fc",
    backEnd: "#9333ea",
    frontStart: "#f43f5e",
    frontMid: "#db2777",
    frontEnd: "#9333ea",
    flapColor: "#ffffff",
    frontStrokeOpacity: 0.68,
    pillColor: "#fbcfe8",
    dotColor: "#fae8ff",
    dropShadow: "drop-shadow(0 1px 2.5px rgba(219, 39, 119, 0.22))",
  },
  obsidian: {
    bgTop: "#1d2b4a",
    bgMid: "#141e36",
    bgBottom: "#0d1425",
    rimColor: "#60a5fa",
    rimOpacity: 0.58,
    backStart: "#38bdf8",
    backEnd: "#0284c7",
    frontStart: "#60a5fa",
    frontMid: "#3b82f6",
    frontEnd: "#4f46e5",
    flapColor: "#ffffff",
    frontStrokeOpacity: 0.55,
    pillColor: "#93c5fd",
    dotColor: "#dbeafe",
    dropShadow: "drop-shadow(0 1.5px 4px rgba(37, 99, 235, 0.36))",
  },
  aurora: {
    bgTop: "#12382e",
    bgMid: "#0c2720",
    bgBottom: "#071915",
    rimColor: "#34d399",
    rimOpacity: 0.58,
    backStart: "#22d3ee",
    backEnd: "#0891b2",
    frontStart: "#34d399",
    frontMid: "#10b981",
    frontEnd: "#0f766e",
    flapColor: "#ecfdf5",
    frontStrokeOpacity: 0.55,
    pillColor: "#a7f3d0",
    dotColor: "#d1fae5",
    dropShadow: "drop-shadow(0 1.5px 4px rgba(16, 185, 129, 0.36))",
  },
  amethyst: {
    bgTop: "#2f1c54",
    bgMid: "#20133b",
    bgBottom: "#140b26",
    rimColor: "#c084fc",
    rimOpacity: 0.58,
    backStart: "#f472b6",
    backEnd: "#db2777",
    frontStart: "#a78bfa",
    frontMid: "#8b5cf6",
    frontEnd: "#a21caf",
    flapColor: "#faf5ff",
    frontStrokeOpacity: 0.55,
    pillColor: "#f5d0fe",
    dotColor: "#fae8ff",
    dropShadow: "drop-shadow(0 1.5px 4px rgba(139, 92, 246, 0.38))",
  },
  oled: {
    bgTop: "#1e2736",
    bgMid: "#121822",
    bgBottom: "#090c12",
    rimColor: "#38bdf8",
    rimOpacity: 0.55,
    backStart: "#67e8f9",
    backEnd: "#0284c7",
    frontStart: "#38bdf8",
    frontMid: "#0ea5e9",
    frontEnd: "#6366f1",
    flapColor: "#f8fafc",
    frontStrokeOpacity: 0.55,
    pillColor: "#bae6fd",
    dotColor: "#e0f2fe",
    dropShadow: "drop-shadow(0 1.5px 4px rgba(56, 189, 248, 0.32))",
  },
};

export function getBrandLogoPalette(themeId?: ThemeId): BrandLogoPalette {
  return (
    (themeId && THEME_BRAND_LOGO_PALETTES[themeId]) ||
    THEME_BRAND_LOGO_PALETTES.snow
  );
}

/**
 * 生成指定主题的独立完整 SVG 字符串（用于离屏渲染运行时系统托盘与任务栏窗口图标）
 */
export function buildThemeLogoSvgMarkup(themeId?: ThemeId): string {
  const p = getBrandLogoPalette(themeId);
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="128" height="128">
  <defs>
    <clipPath id="sq">
      <path d="M 252,40 L 772,40 C 908,40 984,116 984,252 L 984,772 C 984,908 908,984 772,984 L 252,984 C 116,984 40,908 40,772 L 40,252 C 40,116 116,40 252,40 Z"/>
    </clipPath>
    <linearGradient id="bg" x1="16%" y1="4%" x2="84%" y2="96%">
      <stop offset="0%" stop-color="${p.bgTop}"/>
      <stop offset="55%" stop-color="${p.bgMid}"/>
      <stop offset="100%" stop-color="${p.bgBottom}"/>
    </linearGradient>
    <linearGradient id="back" x1="0%" y1="0%" x2="100%" y2="100%">
      <stop offset="0%" stop-color="${p.backStart}"/>
      <stop offset="100%" stop-color="${p.backEnd}"/>
    </linearGradient>
    <linearGradient id="front" x1="8%" y1="0%" x2="92%" y2="100%">
      <stop offset="0%" stop-color="${p.frontStart}"/>
      <stop offset="50%" stop-color="${p.frontMid}"/>
      <stop offset="100%" stop-color="${p.frontEnd}"/>
    </linearGradient>
  </defs>
  <g clip-path="url(#sq)">
    <rect x="40" y="40" width="944" height="944" fill="url(#bg)"/>
  </g>
  <path d="M 252,48 L 772,48 C 902,48 976,122 976,252 L 976,772 C 976,902 902,976 772,976 L 252,976 C 122,976 48,902 48,772 L 48,252 C 48,122 122,48 252,48 Z" fill="none" stroke="${p.rimColor}" stroke-opacity="${p.rimOpacity}" stroke-width="24"/>
  <g transform="rotate(-9.5 512 475)">
    <rect x="162" y="192" width="680" height="472" rx="82" fill="url(#back)" fill-opacity="0.92"/>
  </g>
  <g transform="rotate(3 512 548)">
    <rect x="144" y="282" width="736" height="516" rx="86" fill="url(#front)" stroke="${p.flapColor}" stroke-opacity="${p.frontStrokeOpacity}" stroke-width="14"/>
    <path d="M 198,342 L 476,550 C 498,566 526,566 548,550 L 826,342" fill="none" stroke="${p.flapColor}" stroke-width="54" stroke-linecap="round" stroke-linejoin="round"/>
    <rect x="224" y="688" width="208" height="44" rx="22" fill="${p.pillColor}" fill-opacity="0.95"/>
    <circle cx="482" cy="710" r="22" fill="${p.dotColor}" fill-opacity="0.88"/>
  </g>
</svg>`;
}

const runtimeIconPngCache = new Map<ThemeId, string>();

/**
 * 在浏览器离屏 Canvas 中将指定主题的双层棱镜 SVG 渲染为 128x128 PNG (Base64)，并按主题缓存
 */
export async function rasterizeThemeLogoPngBase64(
  themeId: ThemeId,
): Promise<string | null> {
  const cached = runtimeIconPngCache.get(themeId);
  if (cached) return cached;
  if (typeof document === "undefined") return null;

  return new Promise((resolve) => {
    try {
      const svgMarkup = buildThemeLogoSvgMarkup(themeId);
      const encoded = encodeURIComponent(svgMarkup);
      const img = new Image();
      img.onload = () => {
        try {
          const canvas = document.createElement("canvas");
          canvas.width = 128;
          canvas.height = 128;
          const ctx = canvas.getContext("2d");
          if (!ctx) {
            resolve(null);
            return;
          }
          ctx.clearRect(0, 0, 128, 128);
          ctx.drawImage(img, 0, 0, 128, 128);
          const dataUrl = canvas.toDataURL("image/png");
          const idx = dataUrl.indexOf(",");
          const base64 = idx >= 0 ? dataUrl.slice(idx + 1) : "";
          if (base64) {
            runtimeIconPngCache.set(themeId, base64);
            resolve(base64);
          } else {
            resolve(null);
          }
        } catch {
          resolve(null);
        }
      };
      img.onerror = () => resolve(null);
      img.src = `data:image/svg+xml;charset=utf-8,${encoded}`;
    } catch {
      resolve(null);
    }
  });
}

interface BrandLogoMarkProps {
  themeId?: ThemeId;
  className?: string;
  withShadow?: boolean;
}

export const BrandLogoMark: React.FC<BrandLogoMarkProps> = ({
  themeId = "snow",
  className = "h-full w-full",
  withShadow = true,
}) => {
  const rawUid = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const ns = `mdLogo-${rawUid}-${themeId}`;
  const p = getBrandLogoPalette(themeId);

  return (
    <svg
      viewBox="0 0 1024 1024"
      className={className}
      style={withShadow ? { filter: p.dropShadow } : undefined}
    >
      <defs>
        <clipPath id={`${ns}-sq`}>
          <path d="M 252,40 L 772,40 C 908,40 984,116 984,252 L 984,772 C 984,908 908,984 772,984 L 252,984 C 116,984 40,908 40,772 L 40,252 C 40,116 116,40 252,40 Z" />
        </clipPath>
        <linearGradient id={`${ns}-bg`} x1="16%" y1="4%" x2="84%" y2="96%">
          <stop offset="0%" stopColor={p.bgTop} />
          <stop offset="55%" stopColor={p.bgMid} />
          <stop offset="100%" stopColor={p.bgBottom} />
        </linearGradient>
        <linearGradient id={`${ns}-back`} x1="0%" y1="0%" x2="100%" y2="100%">
          <stop offset="0%" stopColor={p.backStart} />
          <stop offset="100%" stopColor={p.backEnd} />
        </linearGradient>
        <linearGradient id={`${ns}-front`} x1="8%" y1="0%" x2="92%" y2="100%">
          <stop offset="0%" stopColor={p.frontStart} />
          <stop offset="50%" stopColor={p.frontMid} />
          <stop offset="100%" stopColor={p.frontEnd} />
        </linearGradient>
      </defs>
      <g clipPath={`url(#${ns}-sq)`}>
        <rect x="40" y="40" width="944" height="944" fill={`url(#${ns}-bg)`} />
      </g>
      <path
        d="M 252,48 L 772,48 C 902,48 976,122 976,252 L 976,772 C 976,902 902,976 772,976 L 252,976 C 122,976 48,902 48,772 L 48,252 C 48,122 122,48 252,48 Z"
        fill="none"
        stroke={p.rimColor}
        strokeOpacity={p.rimOpacity}
        strokeWidth="24"
      />
      <g transform="rotate(-9.5 512 475)">
        <rect
          x="162"
          y="192"
          width="680"
          height="472"
          rx="82"
          fill={`url(#${ns}-back)`}
          fillOpacity="0.92"
        />
      </g>
      <g transform="rotate(3 512 548)">
        <rect
          x="144"
          y="282"
          width="736"
          height="516"
          rx="86"
          fill={`url(#${ns}-front)`}
          stroke={p.flapColor}
          strokeOpacity={p.frontStrokeOpacity}
          strokeWidth="14"
        />
        <path
          d="M 198,342 L 476,550 C 498,566 526,566 548,550 L 826,342"
          fill="none"
          stroke={p.flapColor}
          strokeWidth="54"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
        <rect
          x="224"
          y="688"
          width="208"
          height="44"
          rx="22"
          fill={p.pillColor}
          fillOpacity="0.95"
        />
        <circle
          cx="482"
          cy="710"
          r="22"
          fill={p.dotColor}
          fillOpacity="0.88"
        />
      </g>
    </svg>
  );
};

export interface AnimatedLaunchSplashProps {
  themeId: ThemeId;
  appVersion: string;
  active: boolean;
  exiting: boolean;
  onSkip?: () => void;
}

/**
 * 首次启动简短纯 GPU 合成开场动画（约 0.6s）：
 * - 在窗口 Alpha=0 隐形预热阶段先以 paused 状态将各独立矢量层光栅化上传至 GPU 纹理显存；
 * - 窗口 DWM 硬件渐显（revealMainWindow）触发瞬间切换为 running，双层棱镜信封扇形展开 + 冰晶斜向流光掠过 + 极细流光条满格，
 *   随后以微距推进溶解无缝切入底层已就绪的工作台。
 */
export const AnimatedLaunchSplash: React.FC<AnimatedLaunchSplashProps> = ({
  themeId,
  appVersion,
  active,
  exiting,
  onSkip,
}) => {
  useLocale();
  const rawUid = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const ns = `mdSplash-${rawUid}-${themeId}`;
  const p = getBrandLogoPalette(themeId);
  const playStyle: React.CSSProperties = {
    animationPlayState: active ? "running" : "paused",
  };

  return (
    <div
      onClick={onSkip}
      className={`md-ambient-bg fixed inset-0 z-[130] flex flex-col items-center justify-center select-none ${
        exiting ? "md-splash-overlay-exit" : ""
      }`}
    >
      {/* 徽标多图层 GPU 独立合成舞台（退场时与背景幕布形成双层视差上浮溶解） */}
      <div
        className={`relative flex flex-col items-center ${
          exiting ? "md-splash-stage-exit" : ""
        }`}
      >
        {/* 背后呼吸主题光晕层 */}
        <div
          style={{
            ...playStyle,
            background: `radial-gradient(circle, ${p.frontStart}40 0%, ${p.backStart}1c 50%, transparent 75%)`,
          }}
          className="md-splash-halo pointer-events-none absolute -top-8 h-38 w-38 rounded-full"
        />

        {/* 82×82 双层棱镜动态分解徽标 */}
        <div
          style={{ ...playStyle, filter: p.dropShadow }}
          className="md-splash-squircle relative h-[5.15rem] w-[5.15rem]"
        >
          {/* 第 1 层：超椭圆冰晶/暗夜宝石底座 */}
          <svg viewBox="0 0 1024 1024" className="absolute inset-0 h-full w-full">
            <defs>
              <clipPath id={`${ns}-sq`}>
                <path d="M 252,40 L 772,40 C 908,40 984,116 984,252 L 984,772 C 984,908 908,984 772,984 L 252,984 C 116,984 40,908 40,772 L 40,252 C 40,116 116,40 252,40 Z" />
              </clipPath>
              <linearGradient id={`${ns}-bg`} x1="16%" y1="4%" x2="84%" y2="96%">
                <stop offset="0%" stopColor={p.bgTop} />
                <stop offset="55%" stopColor={p.bgMid} />
                <stop offset="100%" stopColor={p.bgBottom} />
              </linearGradient>
            </defs>
            <g clipPath={`url(#${ns}-sq)`}>
              <rect x="40" y="40" width="944" height="944" fill={`url(#${ns}-bg)`} />
            </g>
            <path
              d="M 252,48 L 772,48 C 902,48 976,122 976,252 L 976,772 C 976,902 902,976 772,976 L 252,976 C 122,976 48,902 48,772 L 48,252 C 48,122 122,48 252,48 Z"
              fill="none"
              stroke={p.rimColor}
              strokeOpacity={p.rimOpacity}
              strokeWidth="24"
            />
          </svg>

          {/* 第 2 层：后层棱镜副卡（GPU 扇形展开至 -9.5°） */}
          <div style={playStyle} className="md-splash-back-card absolute inset-0">
            <svg viewBox="0 0 1024 1024" className="h-full w-full">
              <defs>
                <linearGradient id={`${ns}-back`} x1="0%" y1="0%" x2="100%" y2="100%">
                  <stop offset="0%" stopColor={p.backStart} />
                  <stop offset="100%" stopColor={p.backEnd} />
                </linearGradient>
              </defs>
              <rect
                x="162"
                y="192"
                width="680"
                height="472"
                rx="82"
                fill={`url(#${ns}-back)`}
                fillOpacity="0.92"
              />
            </svg>
          </div>

          {/* 第 3 层：前层主玻璃信封（GPU 错位滑入锁定至 +3°） */}
          <div style={playStyle} className="md-splash-front-card absolute inset-0">
            <svg viewBox="0 0 1024 1024" className="h-full w-full">
              <defs>
                <linearGradient id={`${ns}-front`} x1="8%" y1="0%" x2="92%" y2="100%">
                  <stop offset="0%" stopColor={p.frontStart} />
                  <stop offset="50%" stopColor={p.frontMid} />
                  <stop offset="100%" stopColor={p.frontEnd} />
                </linearGradient>
              </defs>
              <rect
                x="144"
                y="282"
                width="736"
                height="516"
                rx="86"
                fill={`url(#${ns}-front)`}
                stroke={p.flapColor}
                strokeOpacity={p.frontStrokeOpacity}
                strokeWidth="14"
              />
              <path
                d="M 198,342 L 476,550 C 498,566 526,566 548,550 L 826,342"
                fill="none"
                stroke={p.flapColor}
                strokeWidth="54"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
              <rect
                x="224"
                y="688"
                width="208"
                height="44"
                rx="22"
                fill={p.pillColor}
                fillOpacity="0.95"
              />
              <circle
                cx="482"
                cy="710"
                r="22"
                fill={p.dotColor}
                fillOpacity="0.88"
              />
            </svg>
          </div>

          {/* 第 4 层：冰晶高光斜向掠影 */}
          <div className="pointer-events-none absolute inset-[3.8%] overflow-hidden rounded-[22.5%]">
            <div
              style={playStyle}
              className="md-splash-sheen h-full w-[55%] bg-gradient-to-r from-transparent via-white/45 to-transparent"
            />
          </div>
        </div>

        {/* 品牌字标 + 副标题 + 极细流光就绪指示条 */}
        <div
          style={playStyle}
          className="md-splash-meta mt-4 flex flex-col items-center gap-2"
        >
          <div className="flex items-center gap-1.5">
            <span className="text-[1.08rem] font-extrabold tracking-tight text-slate-900 dark:text-white">
              MailDesk
            </span>
            <span className="md-active-pill md-text-accent rounded-md border px-1.5 py-0.5 text-[10px] font-bold leading-none tabular-nums">
              v{appVersion}
            </span>
          </div>
          <span className="text-[11px] font-medium tracking-wide text-slate-400 dark:text-slate-500">
            多邮箱极速工作台
          </span>

          <div className="mt-0.5 h-[2.5px] w-26 overflow-hidden rounded-full bg-slate-300/60 dark:bg-white/10">
            <div
              style={playStyle}
              className="md-splash-bar-fill md-shimmer-bar h-full w-full rounded-full"
            />
          </div>
        </div>
      </div>
    </div>
  );
};
