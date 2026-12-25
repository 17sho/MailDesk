import React from "react";
import ReactDOM from "react-dom/client";
import { resolveAppLocale, setCurrentLocale } from "./i18n/core";
import {
  applyThemeToDom,
  getThemeById,
  readBootLanguageFromLocalStorage,
  readBootThemeIdFromLocalStorage,
} from "./themes";
import { applyFontPreferencesToDom, computeFontMetrics } from "./types";
import "./styles.css";

// 首帧立即初始化目标语言并触发非中文语言包并行预加载
setCurrentLocale(resolveAppLocale(readBootLanguageFromLocalStorage()));

const isTrayView =
  typeof window !== "undefined" &&
  new URLSearchParams(window.location.search).get("view") === "tray";

try {
  const bootThemeId = readBootThemeIdFromLocalStorage();
  const bootFontSize = Number(localStorage.getItem("md.fontSize") || 10);
  const bootFontWeight = Number(localStorage.getItem("md.fontWeight") || 500);
  const bootFontFamily = localStorage.getItem("md.fontFamily") || "";
  if (isTrayView) {
    // 托盘独立窗口仅同步 DOM 主题与字体 CSS 变量，不反向调用 localStorage.setItem 污染主窗口主题
    const theme = getThemeById(bootThemeId);
    const metrics = computeFontMetrics(bootFontSize);
    const rootEl = document.documentElement;
    rootEl.setAttribute("data-theme", theme.id);
    rootEl.classList.toggle("dark", theme.isDark);
    rootEl.style.colorScheme = theme.isDark ? "dark" : "light";
    rootEl.style.backgroundColor = theme.canvasSwatch;
    rootEl.style.setProperty("--md-base-size", `${metrics.basePx}px`);
    rootEl.style.setProperty("--md-scale", metrics.scale.toFixed(4));
    rootEl.style.setProperty("--md-font-weight", String(bootFontWeight || 500));
    if (bootFontFamily) {
      rootEl.style.setProperty("--md-font-family", bootFontFamily);
    }
  } else {
    applyThemeToDom(bootThemeId);
    applyFontPreferencesToDom({
      fontSize: bootFontSize,
      fontWeight: bootFontWeight,
      fontFamily: bootFontFamily,
    });
  }
} catch {
  if (!isTrayView) {
    applyThemeToDom();
  }
}

const root = ReactDOM.createRoot(document.getElementById("root")!);

if (isTrayView) {
  import("./components/TrayMenuApp").then(({ TrayMenuApp }) => {
    root.render(
      <React.StrictMode>
        <TrayMenuApp />
      </React.StrictMode>,
    );
  });
} else {
  Promise.all([import("./App"), import("./components/UiPrimitives")]).then(
    ([{ App }, { DialogProvider }]) => {
      root.render(
        <React.StrictMode>
          <DialogProvider>
            <App />
          </DialogProvider>
        </React.StrictMode>,
      );
    },
  );
}
