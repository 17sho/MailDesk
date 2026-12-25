import { api } from "./api";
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
}

/**
 * 在独立隔离的 Web Worker 线程内安全执行插件 JavaScript 入口 `run(ctx)`：
 * 1. 天然物理隔离主线程 DOM、localStorage 与 Tauri 原生 IPC 句柄；
 * 2. 未声明 `network:webhook` 权限的插件自动封禁 Worker 内 fetch / XHR / WebSocket；
 * 3. 传入的账号列表强制脱敏（绝不携带密码/Token/TOTP 密文）；
 * 4. 内置 4.5 秒死循环熔断看门狗 (`worker.terminate()`)，确保恶意或卡死脚本绝不拖慢主界面。
 */
export async function executePluginInWorkerSandbox(
  input: PluginSandboxInput,
  timeoutMs: number = 4500,
): Promise<PluginExecutionOutcome> {
  const { plugin, message, accounts, messages } = input;
  const code = (plugin.manifest.scriptCode || "").trim();
  if (!code) {
    throw new Error("该插件未包含可执行脚本 (main.js)");
  }

  const allowNetwork = plugin.manifest.permissions.includes("network:webhook");
  const safeAccounts = (accounts || []).map((a) => ({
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
  }));

  const safeMessage = message
    ? {
        summary: message.summary,
        textBody: message.textBody,
        sanitizedWebHtml: message.sanitizedWebHtml,
        usesHtml: message.usesHtml,
        attachmentCount: message.attachments?.length ?? 0,
      }
    : null;

  const workerBootstrap = `"use strict";
(function() {
  const allowNet = ${allowNetwork ? "true" : "false"};
  try { self.importScripts = undefined; } catch (_) {}
  if (!allowNet) {
    const deny = function() { throw new Error("当前插件未声明 network:webhook 网络访问权限"); };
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
      (typeof module.exports === "function" && module.exports);
    if (typeof fn !== "function") {
      throw new Error("插件脚本未定义 function run(ctx) 入口函数");
    }
    const rawOut = await fn(ev.data);
    const out = rawOut && typeof rawOut === "object"
      ? {
          title: String(rawOut.title || "插件执行完成"),
          badge: rawOut.badge != null ? String(rawOut.badge) : undefined,
          summary: String(rawOut.summary || ""),
          markdown: rawOut.markdown != null ? String(rawOut.markdown) : undefined,
          copyText: rawOut.copyText != null ? String(rawOut.copyText) : undefined,
          items: Array.isArray(rawOut.items)
            ? rawOut.items.slice(0, 200).map(function(it) {
                return {
                  label: String((it && it.label) || "结果"),
                  value: String((it && it.value) || ""),
                  badge: it && it.badge != null ? String(it.badge) : undefined,
                };
              })
            : [],
        }
      : {
          title: "插件执行完成",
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
    let worker: Worker | null = null;

    const cleanup = () => {
      if (worker) {
        try {
          worker.terminate();
        } catch {
          // ignore
        }
        worker = null;
      }
      URL.revokeObjectURL(blobUrl);
    };

    const timer = window.setTimeout(() => {
      if (settled) return;
      settled = true;
      cleanup();
      reject(new Error(`插件执行超时 (${timeoutMs}ms)，已被安全沙箱自动终止`));
    }, timeoutMs);

    try {
      worker = new Worker(blobUrl);
    } catch (e) {
      window.clearTimeout(timer);
      cleanup();
      reject(new Error(`启动插件隔离沙箱失败：${String(e)}`));
      return;
    }

    worker.onmessage = (ev: MessageEvent) => {
      if (settled) return;
      settled = true;
      window.clearTimeout(timer);
      cleanup();
      const data = ev.data;
      if (data && data.ok) {
        api.recordPluginRun(plugin.manifest.id).catch(() => {});
        resolve(data.result as PluginExecutionOutcome);
      } else {
        reject(new Error(String(data?.error || "插件运行异常")));
      }
    };

    worker.onerror = (ev: ErrorEvent) => {
      if (settled) return;
      settled = true;
      window.clearTimeout(timer);
      cleanup();
      reject(
        new Error(
          ev.message
            ? `插件脚本语法或运行错误：${ev.message}`
            : "插件沙箱运行错误",
        ),
      );
    };

    worker.postMessage({
      pluginId: plugin.manifest.id,
      pluginName: plugin.manifest.name,
      settings: plugin.settings || {},
      message: safeMessage,
      accounts: safeAccounts,
      messages: (messages || []).slice(0, 1500),
    });
  });
}
