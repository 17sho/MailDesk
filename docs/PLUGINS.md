# MailDesk 插件系统与开发指南

**🇨🇳 简体中文 · [🇺🇸 English](PLUGINS.en.md) · [🏠 返回项目主页](../README.md)**

MailDesk 采用 **「极简主核心 + 按需选装沙箱插件」** 架构：不用不占界面、不增后台开销；需要特定平台接码规则、自动化归档流转或专属云端别名生态时，可在左侧 **「插件」** 中心一键选装，或直接拖入本地 `.zip` / `.js` 自定义扩展。

---

## 一、 官方内置精选插件矩阵

| 插件 ID | 名称 | 类型 | 核心能力 |
| :--- | :--- | :---: | :--- |
| `official.icloud-hme-suite` | **iCloud 隐藏邮件别名套件** | 官方工作台套件 | 支持全球区 (`icloud.com`) 与国区 (`icloud.com.cn`) 多号隔离登录续期、跨号批量/定时自动产号、一键切换转发目标邮箱 (`updateForwardTo`)、免密 `CoreMail` 直连收信与跨账号转发归集 |
| `official.cloudflare-temp-mail` | **Cloudflare 域名临时邮箱套件** | 官方工作台套件 | 无缝对接自建 [`cloudflare_temp_email`](https://github.com/dreamhunter2333/cloudflare_temp_email) Worker，支持私有站点密码 (`x-custom-auth`) / 管理员密钥一键批量生成自定义域名子邮箱、导入已有 `JWT` 并原生拉取 MIME 邮件提码 |
| `official.ai-platform-otp` | **AI 与开发者平台接码增强包** | 接码提取规则 | 针对 OpenAI / Anthropic / Cursor / GitHub / HuggingFace 等邮件结构深度定制的零误报验证码与 Magic Link 提取规则 |
| `official.global-commerce-otp` | **跨境电商与云平台接码增强包** | 接码提取规则 | 针对 AWS / Cloudflare / Stripe / Steam / 跨境电商平台的订单号、安全令与验证链接高精度提取 |
| `official.telegram-otp-pusher` | **Telegram 机器人实时接码转发** | 自动化流转 | 新邮件提取到验证码时自动按自定义格式实时推送到指定 Telegram Bot / 频道 |
| `official.csv-code-ledger` | **本地 CSV 接码流水自动台账** | 自动化流转 | 自动将每次收到的邮箱、发件平台、验证码、激活链接与时间戳追加归档到本地 `exports/*.csv` 台账 |
| `official.phishing-header-inspector` | **邮件头透视与钓鱼风险鉴定** | 阅读器沙箱动作 | 深度检查发件域与回复域一致性、高危短链与钓鱼诱导特征，支持 8 国界面语言输出安全评分报告 |
| `official.domain-health-report` | **邮箱资产域名与存活盘点报表** | 批处理沙箱动作 | 一键对全库邮箱按后缀域名、认证类型与连接健康度生成可视化 Markdown 盘点报表 |

> [!TIP]
> **无痕按需显隐**：`iCloud 隐藏别名` 与 `Cloudflare 临时邮` 两款工作台套件仅在**已安装且启用**时才会在「邮箱」页顶栏与 `Ctrl+K` 命令面板中解锁快捷入口；停用插件后入口与虚拟账号立即无痕收起，且 **100% 保留本地已同步的历史邮件**，重新启用即刻恢复。

---

## 二、 插件安全沙箱机制

所有第三方 JavaScript 插件均运行在独立的 **`Web Worker` 隔离沙箱** 中：
1. **物理隔离宿主权限**：Worker 线程无 `document / window` DOM 访问权，也无法触碰主窗口的 `window.__TAURI_INTERNALS__` 原生 IPC 句柄或本地 `DPAPI / Keychain` 密文。
2. **默认断网保护**：除非插件在 `manifest.json` 中显式声明 `"network:webhook"` 权限（并在插件详情页向用户透明公示），否则沙箱自动封禁 Worker 内的 `fetch`、`XMLHttpRequest` 与 `WebSocket`。
3. **最小数据裁剪与超时熔断**：仅按声明的 `permissions` 传入当前邮件或脱敏后的账号统计摘要（绝不传入密码、Refresh Token 或 2FA 密钥），内置 **4.5 秒死循环看门狗 (`worker.terminate()`)**。

---

## 三、 5 分钟开发一个自定义插件

在 MailDesk **「插件 ➔ 右上角 `⋯` ➔ 导出开发模板 (.zip)」** 可直接获取完整脚手架，或直接编写 `manifest.json` + `main.js` 拖入窗口即刻安装测试。

### 1. `manifest.json` 清单规范

```json
{
  "id": "custom.order-code-extractor",
  "name": "自定义卡密与订单号提取器",
  "version": "1.0.0",
  "author": "YourName",
  "description": "自动从收件箱提炼兑换卡密，并在阅读器提供一键结构化汇总。",
  "category": "reader",
  "icon": "sparkles",
  "accentColor": "#6366f1",
  "tags": ["卡密提取", "阅读增强"],
  "permissions": ["mail:read_current"],
  "settingsSchema": [
    {
      "key": "prefixFilter",
      "label": "卡密前缀过滤",
      "type": "text",
      "defaultValue": "VIP-",
      "placeholder": "例如 VIP- 或 GIFT-"
    }
  ],
  "extractorRules": [
    {
      "name": "VIP 兑换卡密",
      "senderContains": "",
      "subjectContains": "",
      "regex": "\\b(VIP-[A-Z0-9]{4}-[A-Z0-9]{4})\\b",
      "captureGroup": 1
    }
  ],
  "entry": "main.js"
}
```

### 2. `main.js` 沙箱入口脚本示例（兼容 CommonJS / ES Module）

```js
export async function run(ctx) {
  const { message, settings, locale } = ctx;
  const prefix = String(settings?.prefixFilter || "VIP-").trim();
  const body = `${message?.subject || ""}\n${message?.plainText || ""}`;

  const re = new RegExp(`\\b(${prefix}[A-Z0-9-]{6,24})\\b`, "gi");
  const hits = [...new Set(Array.from(body.matchAll(re), (m) => m[1]))];

  return {
    title: locale === "en" ? "Extracted Gift Codes" : "卡密提取结果",
    badge: `${hits.length}`,
    summary:
      hits.length > 0
        ? `共识别到 ${hits.length} 组匹配卡密`
        : "当前邮件未检出匹配前缀的卡密",
    items: hits.map((code, i) => ({
      label: `#${i + 1}`,
      value: code,
      badge: "CODE",
    })),
    copyText: hits.join("\n"),
  };
}
```

---

## 四、 发布第三方远程插件源（Registry JSON）

你可以将多个自定义插件托管在 GitHub Raw / Gist / Cloudflare Pages 静态 JSON 上，在 MailDesk **「插件 ➔ `⋯` ➔ 管理远程订阅源」** 中添加 URL 即可供团队订阅更新：

```json
{
  "name": "团队内部接码插件源",
  "plugins": [
    {
      "id": "team.internal-sso-otp",
      "name": "内部 SSO 验证码提取规则",
      "version": "1.0.2",
      "author": "Ops Team",
      "description": "自动识别企业内部网关登录验证码",
      "category": "extractor",
      "permissions": ["mail:extract_code"],
      "extractorRules": [
        {
          "name": "SSO OTP",
          "senderContains": "sso.corp.internal",
          "regex": "动态口令[：:\\s]*([0-9]{6})",
          "captureGroup": 1
        }
      ]
    }
  ]
}
```
