import React from "react";
import ReactDOM from "react-dom/client";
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

const isTrayView =
  typeof window !== "undefined" &&
  new URLSearchParams(window.location.search).get("view") === "tray";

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
