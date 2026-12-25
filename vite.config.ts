import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

const pkg = JSON.parse(
  readFileSync(new URL("./package.json", import.meta.url), "utf-8"),
) as { version?: string };
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  define: {
    __APP_VERSION__: JSON.stringify(pkg.version || "1.6.0"),
  },
  resolve: {
    alias: {
      "i18n-jsx/jsx-runtime": fileURLToPath(
        new URL("./src/i18n/jsx-runtime.ts", import.meta.url),
      ),
      "i18n-jsx/jsx-dev-runtime": fileURLToPath(
        new URL("./src/i18n/jsx-dev-runtime.ts", import.meta.url),
      ),
    },
  },
  plugins: [react({ jsxImportSource: "i18n-jsx" }), tailwindcss()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
  build: {
    target: "es2022",
    minify: "esbuild",
    sourcemap: false,
    chunkSizeWarningLimit: 720,
    rollupOptions: {
      output: {
        manualChunks(id) {
          const localeMatch = id.match(
            /i18n[\\/]locales[\\/]([A-Za-z-]+)(?:\.[A-Za-z]+)?(?:\?.*)?$/,
          );
          if (localeMatch) {
            return `i18n-${localeMatch[1]}`;
          }
          if (id.includes("node_modules/framer-motion")) {
            return "vendor-motion";
          }
          if (
            id.includes("node_modules/lucide-react") ||
            id.includes("node_modules/@tanstack/react-virtual")
          ) {
            return "vendor-ui";
          }
          if (
            id.includes("node_modules/react/") ||
            id.includes("node_modules/react-dom/") ||
            id.includes("node_modules/scheduler/")
          ) {
            return "vendor-react";
          }
          return undefined;
        },
      },
    },
  },
});
