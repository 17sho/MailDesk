import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./App";
import { DialogProvider } from "./components/UiPrimitives";
import { applyThemeToDom, readBootThemeIdFromLocalStorage } from "./themes";
import { applyFontPreferencesToDom } from "./types";
import "./styles.css";

try {
  applyThemeToDom(readBootThemeIdFromLocalStorage());
  applyFontPreferencesToDom({
    fontSize: Number(localStorage.getItem("md.fontSize") || 10),
    fontWeight: Number(localStorage.getItem("md.fontWeight") || 500),
    fontFamily: localStorage.getItem("md.fontFamily") || "",
  });
} catch {
  applyThemeToDom();
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <DialogProvider>
      <App />
    </DialogProvider>
  </React.StrictMode>,
);
