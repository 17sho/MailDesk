import { api } from "./api";
import { getCurrentLocale, tr } from "./i18n/core";
import type {
  EmailAccount,
  InstalledPluginView,
  MailMessageDetail,
  MailMessageSummary,
  PluginExecutionOutcome,
} from "./types";

export interface PluginSandboxInput {
  plugin: InstalledPluginView;
  message?: MailMessageDetail | null;
  accounts?: EmailAccount[];
  messages?: MailMessageSummary[];
  signal?: AbortSignal;
}

/**
 * 将 `.mjs` / ES Module 顶层导出语法安全转换为经典 Worker 脚本可执行的函数声明并绑定 `run`，
 * 同时保持传统 CommonJS (`module.exports`) 与全局 `function run(ctx)` 100% 兼容。
 */
function normalizePluginScriptForWorker(rawCode: string): string {
  const boundAliases: string[] = [];
  let transformed = rawCode
    // export default async function [name](...)
    .replace(
      /^(\s*)export\s+default\s+async\s+function(?:\s+([A-Za-z_$][\w$]*))?\s*\(/gm,
      (_, indent: string, fnName?: string) => {
        if (fnName && fnName !== "run") {
          boundAliases.push(fnName);
          return `${indent}async function ${fnName}(`;
        }
        return `${indent}async function run(`;
      },
    )
    // export default function [name](...)
    .replace(
      /^(\s*)export\s+default\s+function(?:\s+([A-Za-z_$][\w$]*))?\s*\(/gm,
      (_, indent: string, fnName?: string) => {
        if (fnName && fnName !== "run") {
          boundAliases.push(fnName);
          return `${indent}function ${fnName}(`;
        }
        return `${indent}function run(`;
      },
    )
    // export async function run(...)
    .replace(
      /^(\s*)export\s+async\s+function\s+run\b/gm,
      "$1async function run",
    )
    // export function run(...)
    .replace(/^(\s*)export\s+function\s+run\b/gm, "$1function run")
    // export const/let/var run = ...
    .replace(/^(\s*)export\s+(const|let|var)\s+run\b/gm, "$1$2 run")
    // export { fn as default } / export { fn as run } / export { run }
    .replace(
      /^(\s*)export\s*\{\s*([A-Za-z_$][\w$]*)(?:\s+as\s+(?:run|default))?\s*\}\s*;?/gm,
      (_, indent: string, exportedName: string) => {
        if (exportedName !== "run") {
          boundAliases.push(exportedName);
        }
        return `${indent}/* esm export ${exportedName} */`;
      },
    )
    // export default <expression>
    .replace(/^(\s*)export\s+default\s+/gm, "$1self.run = ");

  if (boundAliases.length > 0) {
    const bindings = boundAliases
      .map(
        (name) =>
          `if (typeof self.run !== "function" && typeof ${name} === "function") { self.run = ${name}; }`,
      )
      .join("\n");
    transformed = `${transformed}\n${bindings}`;
  }

  return transformed;
}

/**
 * 在独立隔离的 Web Worker 线程内安全执行插件 JavaScript 入口 `run(ctx)`：
 * 1. 天然物理隔离主线程 DOM、localStorage 与 Tauri 原生 IPC 句柄；
 * 2. 未声明 `network:webhook` 权限的插件自动封禁 Worker 内 fetch / XHR / WebSocket；
 * 3. 按 `permissions` 最小权限裁剪传入数据，账号列表强制脱敏（绝不携带密码/Token/TOTP 密文）；
 * 4. 内置 4.5 秒死循环熔断看门狗 (`worker.terminate()`) 与 `AbortSignal` 即时中断保护。
 */
export async function executePluginInWorkerSandbox(
  input: PluginSandboxInput,
  timeoutMs: number = 4500,
  signal?: AbortSignal,
): Promise<PluginExecutionOutcome> {
  const { plugin, message, accounts, messages } = input;
  const effectiveSignal = signal ?? input.signal;

  if (effectiveSignal?.aborted) {
    throw new Error(tr("插件执行已取消"));
  }

  const rawCode = (plugin.manifest.scriptCode || "").trim();
  if (!rawCode) {
    throw new Error(tr("该插件未包含可执行脚本 (main.js)"));
  }
  const code = normalizePluginScriptForWorker(rawCode);

  const permissions = plugin.manifest.permissions || [];
  const allowNetwork = permissions.includes("network:webhook");
  const allowAccountsRead = permissions.includes("accounts:read");
  const allowMailRead = permissions.includes("mail:read");

  const safeAccounts = allowAccountsRead
    ? (accounts || []).map((a) => ({
        accountId: a.accountId,
        email: a.email,
        provider: a.provider,
        protocol: a.protocol,
        host: a.host,
        port: a.port,
        hasOauth: Boolean(a.hasOauth),
        hasTotp: Boolean(a.hasTotp),
        realtimeIdle: Boolean(a.realtimeIdle),
        status: a.status,
        statusLabel: a.statusLabel,
        statusDetail: a.statusDetail,
        note: a.note || "",
        lastFetchAt: a.lastFetchAt || null,
      }))
    : [];

  const safeMessage =
    allowMailRead && message
      ? {
          summary: message.summary,
          textBody: message.textBody,
          sanitizedWebHtml: message.sanitizedWebHtml,
          usesHtml: message.usesHtml,
          attachmentCount: message.attachments?.length ?? 0,
        }
      : null;

  const safeMessages = !allowMailRead
    ? []
    : plugin.manifest.category === "reader_action"
      ? safeMessage
        ? [safeMessage]
        : []
      : (messages || []).slice(0, 1500);

  const denyNetMsg = JSON.stringify(
    tr("当前插件未声明 network:webhook 网络访问权限"),
  );
  const missingEntryMsg = JSON.stringify(
    tr("插件脚本未定义 function run(ctx) 入口函数"),
  );
  const defaultDoneTitle = JSON.stringify(tr("插件执行完成"));
  const defaultItemLabel = JSON.stringify(tr("结果"));

  const workerBootstrap = `"use strict";
(function() {
  const allowNet = ${allowNetwork ? "true" : "false"};
  try { self.importScripts = undefined; } catch (_) {}
  if (!allowNet) {
    const deny = function() { throw new Error(${denyNetMsg}); };
    try { self.fetch = deny; } catch (_) {}
    try { self.XMLHttpRequest = deny; } catch (_) {}
    try { self.WebSocket = deny; } catch (_) {}
    try { self.EventSource = deny; } catch (_) {}
  }
})();
const module = { exports: {} };
const exports = module.exports;

// ---- Begin Plugin Script ----
${code}
// ---- End Plugin Script ----

self.onmessage = async function(ev) {
  try {
    const fn =
      (typeof run === "function" && run) ||
      (typeof self.run === "function" && self.run) ||
      (module.exports && typeof module.exports.run === "function" && module.exports.run) ||
      (module.exports && typeof module.exports.default === "function" && module.exports.default) ||
      (typeof module.exports === "function" && module.exports);
    if (typeof fn !== "function") {
      throw new Error(${missingEntryMsg});
    }
    const rawOut = await fn(ev.data);
    const out = rawOut && typeof rawOut === "object"
      ? {
          title: String(rawOut.title || ${defaultDoneTitle}),
          badge: rawOut.badge != null ? String(rawOut.badge) : undefined,
          summary: String(rawOut.summary || ""),
          markdown: rawOut.markdown != null ? String(rawOut.markdown) : undefined,
          copyText: rawOut.copyText != null ? String(rawOut.copyText) : undefined,
          items: Array.isArray(rawOut.items)
            ? rawOut.items.slice(0, 200).map(function(it) {
                return {
                  label: String((it && it.label) || ${defaultItemLabel}),
                  value: String((it && it.value) || ""),
                  badge: it && it.badge != null ? String(it.badge) : undefined,
                };
              })
            : [],
        }
      : {
          title: ${defaultDoneTitle},
          summary: String(rawOut ?? ""),
          items: [],
        };
    self.postMessage({ ok: true, result: out });
  } catch (err) {
    self.postMessage({
      ok: false,
      error: err && err.message ? String(err.message) : String(err),
    });
  }
};
`;

  const blob = new Blob([workerBootstrap], { type: "text/javascript" });
  const blobUrl = URL.createObjectURL(blob);

  return new Promise<PluginExecutionOutcome>((resolve, reject) => {
    let settled = false;
    let urlRevoked = false;
    let worker: Worker | null = null;
    let timer: number | null = null;

    const cleanup = () => {
      if (timer !== null) {
        window.clearTimeout(timer);
        timer = null;
      }
      if (effectiveSignal) {
        effectiveSignal.removeEventListener("abort", handleAbort);
      }
      if (worker) {
        try {
          worker.terminate();
        } catch {
          // ignore
        }
        worker = null;
      }
      if (!urlRevoked) {
        urlRevoked = true;
        URL.revokeObjectURL(blobUrl);
      }
    };

    function handleAbort() {
      if (settled) return;
      settled = true;
      cleanup();
      reject(new Error(tr("插件执行已取消")));
    }

    if (effectiveSignal) {
      if (effectiveSignal.aborted) {
        handleAbort();
        return;
      }
      effectiveSignal.addEventListener("abort", handleAbort, { once: true });
    }

    timer = window.setTimeout(() => {
      if (settled) return;
      settled = true;
      cleanup();
      reject(
        new Error(
          tr(`插件执行超时 (${timeoutMs}ms)，已被安全沙箱自动终止`),
        ),
      );
    }, timeoutMs);

    try {
      worker = new Worker(blobUrl);
    } catch (e) {
      settled = true;
      cleanup();
      const msg = e instanceof Error ? e.message : String(e);
      reject(new Error(tr(`启动插件隔离沙箱失败：${msg}`)));
      return;
    }

    worker.onmessage = (ev: MessageEvent) => {
      if (settled) return;
      settled = true;
      cleanup();
      const data = ev.data;
      if (data && data.ok) {
        api.recordPluginRun(plugin.manifest.id).catch(() => {});
        resolve(data.result as PluginExecutionOutcome);
      } else {
        reject(new Error(tr(String(data?.error || "插件运行异常"))));
      }
    };

    worker.onmessageerror = () => {
      if (settled) return;
      settled = true;
      cleanup();
      reject(new Error(tr("插件沙箱消息反序列化失败")));
    };

    worker.onerror = (ev: ErrorEvent) => {
      if (settled) return;
      settled = true;
      cleanup();
      reject(
        new Error(
          ev.message
            ? tr(`插件脚本语法或运行错误：${ev.message}`)
            : tr("插件沙箱运行错误"),
        ),
      );
    };

    try {
      worker.postMessage({
        pluginId: plugin.manifest.id,
        pluginName: plugin.manifest.name,
        locale: getCurrentLocale(),
        settings: plugin.settings || {},
        message: safeMessage,
        accounts: safeAccounts,
        messages: safeMessages,
      });
    } catch (e) {
      if (!settled) {
        settled = true;
        cleanup();
        const msg = e instanceof Error ? e.message : String(e);
        reject(new Error(tr(`向插件沙箱传递上下文失败：${msg}`)));
      }
    }
  });
}
