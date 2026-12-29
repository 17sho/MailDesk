# MailDesk MCP (Model Context Protocol) 全权限 AI 智能体控制指南

**🇨🇳 简体中文 · [🇺🇸 English](MCP.en.md)**

MailDesk 原生内置零外部依赖的全权限 **MCP (Model Context Protocol)** 双通道服务端（兼容 `2025-06-18` / `2025-03-26` Streamable HTTP、`2024-11-05` HTTP+SSE 以及本地进程 `stdio` 标准输入输出协议），**默认开箱即开启全权限开放模式**。

**100% 开放 MailDesk 桌面端所有能力与底层凭据读写**：AI 智能体（**Claude Desktop、Claude Code、Cursor、Windsurf、Cline、Cherry Studio、Codex、Antigravity** 等）可直接通过 **33 项高内聚 MCP 工具 + 8 项实时数据资源** 完整接管并操作 MailDesk 的每一个模块——包括**明文凭据导出与全字段改号、OAuth2 实时换票提取 `AccessToken` 与设备码登录、全库并发收信、秒取验证码、自动通过绑定代理点击激活链接、批量 `2FA TOTP` 动态码、`FTS5` 全文检索、附件二进制提取、带附件发信与多号轮换群发、邮件四级翻译、Outlook 云端转发规则与垃圾箱捞信、代理池测速与动态补池、插件市场一键安装启停、Cloudflare 临时邮与 iCloud 隐藏别名全控，以及 Webhook / 自动化规则 / 全局设置 / `.mdbak` 加密备份与运行日志**。

---

## 一、开箱即用双通道接入（默认已自动启用）

打开 MailDesk **「系统设置 (`Ctrl+,`) ➔ 本地 API & MCP」**，直接点击 **「复制 MCP 配置」** 或 **「复制 stdio 配置」** 即可一键粘贴至任意 AI 客户端：

| 接入通道 | 端点 / 命令 | 适用客户端 | 特性说明 |
| :--- | :--- | :--- | :--- |
| **通道 A：Streamable HTTP / SSE** | `http://127.0.0.1:17880/mcp`<br/>（兼容 `/mcp/sse`） | **Cursor、Windsurf、Claude Code、Cherry Studio、Cline、Antigravity** | **默认启动即监听 `127.0.0.1:17880`**，AI 操作与桌面窗口实时双向同步 |
| **通道 B：原生 `stdio` 进程直连** | `MailDesk --mcp` | **Claude Desktop、Claude Code、Codex、Cursor** | 免填 Token；桌面端运行时自动桥接实时联动 UI，桌面端关闭时自动无窗口静默直连本地数据库 |
| **通道 C：通用 HTTP 工具直调** | `POST http://127.0.0.1:17880/api/v1/tool` | **Python / Node.js / Go / `curl` 脚本** | 普通脚本无需实现 JSON-RPC 握手，直接传 `{"name":"maildesk_...","arguments":{...}}` 即可调用全部 33 项工具 |

### 配置示例

#### 1. Streamable HTTP（Cursor / Windsurf / Cherry Studio / Cline）
```json
{
  "mcpServers": {
    "maildesk": {
      "type": "streamable-http",
      "url": "http://127.0.0.1:17880/mcp",
      "headers": {
        "Authorization": "Bearer mdk_在设置页一键复制你的Token"
      }
    }
  }
}
```

#### 2. `stdio` 本地直连（Claude Desktop / Claude Code / Codex）
```json
{
  "mcpServers": {
    "maildesk": {
      "command": "C:\\Path\\To\\MailDesk.exe",
      "args": ["--mcp"]
    }
  }
}
```
> macOS 路径为 `"/Applications/MailDesk.app/Contents/MacOS/maildesk"`，Linux 路径为 `"/usr/bin/maildesk"` 或你的 `.AppImage` 路径。

---

## 二、全量开放 33 项 MCP 工具完整矩阵（覆盖 100% 应用功能）

| 模块分类 | 工具名称 (`name`) | 完整开放能力说明 |
| :--- | :--- | :--- |
| **1. 全局状态** | `maildesk_status` | 获取版本、账号/邮件/未读分布、磁盘与数据库存储统计、代理开关、本地 API/MCP 端点及插件启用态 |
| **2. 账号与明文凭据** | `maildesk_list_accounts` | 查询筛选全部账号（默认 `include_secrets: true` 完整返回密码、`ClientID`、`RefreshToken`、`2FA` 种子、辅助邮箱、IMAP/SMTP 主机端口及绑定代理） |
| **2. 账号与明文凭据** | `maildesk_get_account_credentials` | 按单号、多号或分组提取完整明文凭据，支持 `full` / `oauth4` / `email_pass` / `csv` / `json` 及自定义占位符模板渲染或直接导出到文件 |
| **2. 账号与明文凭据** | `maildesk_import_accounts` | 批量智能解析导入账密、微软四件套、2FA 种子及同行专属代理，自动建节点并归组 |
| **2. 账号与明文凭据** | `maildesk_upsert_account` | **全字段新建、深度编辑、批量补丁 (`batch_patch`) 或批量删除 (`batch_delete`)** 邮箱账号（密码、协议、主机端口、OAuth 凭据、2FA、代理、IDLE 开关、备注全可改） |
| **2. 账号与明文凭据** | `maildesk_manage_account` | 快捷更新账号备注、移动分组、绑定标签、切换 `IMAP IDLE` 秒级推送或删号 |
| **2. 账号与明文凭据** | `maildesk_check_account_alive` | 批量（单次最高 100 号）IMAP/POP3/Graph/SMTP 存活测活，以及 DoH `MX` 企业域名服务器自动探测 |
| **3. 分组与标签** | `maildesk_list_groups_and_tags` | 获取完整多级分组树（含账号计数）与彩色标签列表 |
| **3. 分组与标签** | `maildesk_manage_groups_and_tags` | 新建多级分组、重命名/删除分组、新建/删除彩色标签、批量为账号绑定或移除标签 |
| **4. OAuth2 令牌中心** | `maildesk_oauth_tokens` | 单号或批量强制刷新 Microsoft / Google OAuth2 令牌并**直接返回最新明文 `access_token` 与轮换后 `refresh_token`**；支持发起与轮询微软设备码登录入库 |
| **5. 实时收信与接码** | `maildesk_get_verification_code` | 支持 `refresh: true` 联网实时刷信，按邮箱、泛解析子号 `to`、发件人、主题或前后特征词秒取验证码与激活链接 |
| **5. 实时收信与接码** | `maildesk_get_totp_code` | 按账号、批量全部 2FA 账号或直接传入任意原始 `Base32` 密钥生成实时 6 位 `2FA TOTP` 动态码与剩余秒数 |
| **5. 实时收信与接码** | `maildesk_fetch_emails` | 单号、多号、按分组或 **`all: true` 全库并发联网收信**（支持自定义收取文件夹与数量上限） |
| **6. 搜信、读信与附件** | `maildesk_list_messages` | 多维分页列出邮件摘要（账号、泛解析子号、文件夹、未读、星标、含验证码、发件人、主题） |
| **6. 搜信、读信与附件** | `maildesk_search_messages` | SQLite `FTS5` 引擎跨全库毫秒级全文检索邮件主题、发件人与正文 |
| **6. 搜信、读信与附件** | `maildesk_read_message` | 读取邮件完整头部、收发件人、验证码、激活链接、附件清单与无截断原始全文/HTML，或直接解析磁盘 `.eml` 文件 |
| **6. 搜信、读信与附件** | `maildesk_update_messages` | 批量标已读/未读、加星/取消星标、修改邮件备注、本地墓碑+远端服务器同步彻底删信、清空账号本地邮件或清理过期邮件 |
| **6. 搜信、读信与附件** | `maildesk_attachments_and_export` | 按 `attachment_id` 读取附件完整 `Base64` / 文本预览或保存文件、批量导出附件、导出 `.eml` 原件、HTML 归档及 CSV 报表 |
| **7. 筛选、激活与翻译** | `maildesk_filter_and_extract` | 多条件 `AND / OR` 高级内容筛选、正则多捕获组 `$1..$N` 分列与前后特征词批量提取导出 |
| **7. 筛选、激活与翻译** | `maildesk_visit_action_links` | **自动点链接验证**：通过账号绑定的独立代理并发访问邮件中的激活/确认链接，返回状态码与跳转结果 |
| **7. 筛选、激活与翻译** | `maildesk_translate_email` | 调用内置四级容灾翻译引擎将指定邮件或任意文本段落翻译为任意目标语言 |
| **8. 发信与轮换群发** | `maildesk_send_email` | 双栈 `Microsoft Graph ⇄ SMTP` 智能发信（支持抄送/密送/回复头、HTML 正文及**本地文件或 Base64 附件**） |
| **8. 发信与轮换群发** | `maildesk_send_mail_merge` | **多发件号轮换群发 (`Mail Merge`)**：支持多发件箱轮询、`{{email}}` / `{{rand6}}` / 自定义列变量宏渲染与投递间隔控制 |
| **9. Outlook 专属养护** | `maildesk_outlook_maintenance` | 扫描高危黑客规则、查询/新建/批量下发/删除 Outlook 云端转发与收件规则、一键清毒高危规则、**立即将 `Junk` 垃圾箱邮件捞回 `Inbox`**，以及唤起隔离网页养护助手 |
| **10. 动态代理池** | `maildesk_manage_proxies` | 查看全部代理（含明文认证）、新增/批量导入代理、从代理 API 动态提取补池、批量测速、禁用死代理、批量绑定账号代理、开关全局代理与二级前置中转代理 |
| **11. 插件市场与云端别名** | `maildesk_manage_plugins` | 列出市场与已装插件、**AI 直接一键安装 / 启用 / 停用 / 卸载任意插件**、修改插件设置、导入本地插件、管理远程插件源及重扫历史邮件 |
| **11. 插件市场与云端别名** | `maildesk_cf_temp_mail_list` | 查看 Cloudflare 临时邮配置、可用域名与全部子号（支持 `include_jwt: true` 返回明文 JWT） |
| **11. 插件市场与云端别名** | `maildesk_cf_temp_mail_create` | 一键批量创建 1–50 个 Cloudflare 域名临时邮箱（插件未装时自动安装启用）并融入主工作区接码 |
| **11. 插件市场与云端别名** | `maildesk_cf_temp_mail_manage` | 配置探测 Worker 地址/密码/代理、批量导入 JWT、5 并发同步收件箱、删除子号、导出明文 `邮箱----JWT` |
| **11. 插件市场与云端别名** | `maildesk_icloud_hme_list` | 查看已登录 Apple 母号、云端转发目标邮箱、定时产号调度状态及全部 `@icloud.com` 别名 |
| **11. 插件市场与云端别名** | `maildesk_icloud_hme_create` | 跨母号批量创建 1–20 个 `@icloud.com` 隐藏邮件别名（插件未装时自动安装启用） |
| **11. 插件市场与云端别名** | `maildesk_icloud_hme_manage` | 导入更新 iCloud Cookie / 唤起登录窗、校验会话、同步别名、**切换云端转发目标邮箱 (`update_forward_to`)**、启停/删除别名、`CoreMail` 直连刷信、绑定 IMAP、配置与触发定时产号器 |
| **12. 自动化与系统全局** | `maildesk_automation_and_system` | 读写修改完整系统设置（`EnterpriseSettings` + `UiPreferences`）、全权管理与测试 **Webhook**、管理**自动化收信规则**与**定时计划**、导入导出 **`.mdbak` 全量加密备份**、数据库 `VACUUM` 瘦身、查看运行日志与审计记录、读写系统剪贴板 |

---

## 三、内置 8 项 MCP 实时资源（Resources）

- `maildesk://status` — 工作台全局指标、存储与服务快照
- `maildesk://accounts` — 全量邮箱账号配置与凭据清单
- `maildesk://groups` — 多级分组树与彩色标签清单
- `maildesk://messages/recent` — 最近新到邮件与验证码实时流
- `maildesk://proxies` — 代理节点池与前置代理状态
- `maildesk://plugins` — 插件市场与已安装插件状态
- `maildesk://settings` — 系统设置、Webhook、自动化规则与定时计划快照
- `maildesk://logs` — 系统运行日志与安全审计记录

---

## 四、本机安全边界说明

- **仅限本机访问**：HTTP 接口严格仅绑定本机环回地址 `127.0.0.1`（局域网与公网无法连接），并强制校验 `mdk_` 常量时间访问令牌及跨源浏览器请求拦截。
- **可选切换只读模式或 PIN 锁屏保护**：默认完全开放全部读写与凭据能力；如需临时限制，可随时在「系统设置 ➔ 本地 API & MCP」关闭写操作开关，或按 `Ctrl+L` 开启 PIN 隐私锁屏临时锁定接口。
