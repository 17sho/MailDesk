# MailDesk 本地自动化 HTTP REST API 开发文档

**🇨🇳 简体中文 · [🇺🇸 English](LOCAL_API.en.md) · [🏠 返回项目主页](../README.md)**

MailDesk 内置了专为 **Python / Playwright / Puppeteer / 指纹浏览器自动化脚本** 打造的高性能本地 `HTTP REST API` 服务。

无需自行维护复杂的 `Microsoft Graph` / `IMAP XOAUTH2` 换票逻辑、二级代理链或 MIME 邮件解析器，一行本地 `GET` 请求即可实时拉信并秒取 **最新验证码、注册激活链接、自定义前后词截取内容或 `2FA TOTP` 动态口令**。

---

## 一、 安全设计边界

1. **严格环回绑定**：服务仅绑定本机环回网卡 `127.0.0.1:{port}`（默认端口 `17880`），局域网与公网物理不可达。
2. **常量时间高熵令牌鉴权**：所有接口强制校验 `mdk_` 前缀的 32 位随机访问令牌（采用恒定时间异或比对防时序侧信道攻击）。
3. **跨站网页探测防护（Strict Loopback CORS）**：自动拦截外部恶意网页发起的跨站 `Origin` 探测请求，同时对无 `Origin` 头的本地 `Python / Node.js / Go / curl` 脚本 100% 顺畅放行。
4. **隐私锁屏联动**：当 MailDesk 处于 PIN 锁屏状态时，除 `/api/v1/health` 返回 `{"ok": true, "locked": true}` 外，其余所有接口严格返回 **`HTTP 423 Locked`**，绝不泄漏任何凭据或验证码。

---

## 二、 开启方式与鉴权传递

1. 打开 MailDesk **「设置 ➔ 自动化与接口 ➔ 本地 HTTP REST API」**，开启服务开关即可查看当前端口与 `API Token`。
2. 在主界面**右键任意邮箱账号（或泛解析子号） ➔ 「复制专属取码 API 直链」**，即可直接拿到带鉴权参数的现成调用 URL。

支持以下 **三种等价鉴权方式**（任选其一）：
- **标准 Bearer 头（推荐）**：`Authorization: Bearer mdk_xxxxxxxxxxxxxxxxxxxxxxxxxxxx`
- **自定义请求头**：`X-MailDesk-Token: mdk_xxxxxxxxxxxxxxxxxxxxxxxxxxxx`
- **URL 查询参数（适合免配头的极简脚本直链）**：`?token=mdk_xxxxxxxxxxxxxxxxxxxxxxxxxxxx`

---

## 三、 接口全集速查

| 方法 | 路径 | 用途说明 |
| :---: | :--- | :--- |
| `GET` | `/api/v1/health` | 健康与锁屏状态检查（返回 `{"ok": true, "locked": false}`） |
| `GET` | `/api/v1/ping` | 服务版本与库内账号总数、归档邮件总数概览 |
| `GET` | `/api/v1/code` | **核心接码接口**：支持实时刷信（`refresh=1`），提取最新验证码、激活链接或前后词截取串 |
| `GET` | `/api/v1/totp` | **实时 2FA 接口**：获取指定邮箱绑定的 6 位 `TOTP` 动态码及当前剩余有效秒数 |
| `GET` | `/api/v1/messages` | 拉取指定邮箱或泛解析子号的最新邮件摘要列表（含提取码、链接、主题与发件人） |
| `GET` | `/api/v1/accounts` | 查询当前已纳管的全部邮箱账号列表与连接健康状态（不含明文密码/Token） |
| `POST` | `/api/v1/fetch` | 定向触发单个邮箱账号立即同步收信（自动复用该号绑定的代理与 OAuth2 自愈通道） |
| `POST` | `/api/v1/accounts/import` | 批量导入账号（原生支持四件套、2FA 及同行内联绑定专属代理 `----ip:port:user:pass`） |

---

## 四、 核心接口详解

### 1. `GET /api/v1/code` — 实时刷信与提取验证码 / 激活链接

兼容 **常规邮箱（Outlook / Gmail / Yahoo / 163 等）**、**企业域名泛解析子号（`Catch-All`）**、**iCloud 隐藏邮件别名** 以及 **Cloudflare 域名临时邮箱**。

#### 查询参数（Query Parameters）

| 参数名 | 必填 | 示例值 | 说明 |
| :--- | :---: | :--- | :--- |
| `email` | 可选 | `user@outlook.com` | 指定精确主邮箱账号（按 SQLite 索引单行直查，千号库 `< 1ms` 定位） |
| `to` | 可选 | `sub01@my-domain.com` | 按实际收件子地址过滤（专为 **泛解析 Catch-All 子号** 或 **转发别名** 定向取码设计） |
| `refresh` | 可选 | `1` / `true` | 设为 `1` 时先实时联网拉取该邮箱最新邮件入库，再提取最新验证码返回 |
| `sender` | 可选 | `openai.com` | 仅匹配发件人邮箱或显示名包含该关键词的邮件 |
| `subject` | 可选 | `Verification` | 仅匹配邮件主题包含该关键词的邮件 |
| `before` | 可选 | `code is:` | 免正则截取：指定目标内容前面的特征词（支持 `\|\|` 多候选词） |
| `after` | 可选 | `. Please` | 免正则截取：指定目标内容后面的特征词 |
| `format` | 可选 | `json` / `text` | 默认 `json`；设为 `text` 时直接返回纯文本验证码（未找到返回空串），极简对接 Shell 脚本 |

#### JSON 响应示例（`200 OK`）

```json
{
  "ok": true,
  "found": true,
  "email": "studio.ops@outlook.com",
  "catchAllRecipient": "",
  "code": "839204",
  "matches": ["839204"],
  "actionLink": "https://auth.example.com/verify?token=eyJ...",
  "actionLinks": ["https://auth.example.com/verify?token=eyJ..."],
  "subject": "Your verification code is 839204",
  "sender": "noreply@example.com",
  "folder": "INBOX",
  "receivedAt": "2026-12-26T05:12:08Z",
  "messageId": 1042
}
```

---

### 2. `GET /api/v1/totp` — 获取实时 2FA 动态口令

- **请求示例**：`GET /api/v1/totp?email=studio.ops@outlook.com`
- **响应示例**：
  ```json
  {
    "ok": true,
    "email": "studio.ops@outlook.com",
    "code": "492817",
    "remainingSeconds": 21
  }
  ```

---

### 3. `POST /api/v1/accounts/import` — 批量导入账号与专属代理

支持直接提交多行账号文本或 JSON 对象 `{"text": "...", "groupName": "注册批次A"}`（完整兼容 `Content-Length` 与 `Transfer-Encoding: chunked`）：

```json
{
  "groupName": "生产接码组",
  "text": "acc01@outlook.com----Pass123----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C523_BL2...----198.51.100.12:1080:pxuser:pxpass"
}
```

- **响应示例**：`{"ok": true, "inserted": 1, "updated": 0, "duplicates": 0}`

---

## 五、 自动化实战代码示例

### 1. `curl` 一行命令秒取纯文本验证码

```bash
curl -s "http://127.0.0.1:17880/api/v1/code?email=studio.ops@outlook.com&refresh=1&format=text" \
  -H "Authorization: Bearer mdk_your_token_here"
```

### 2. Python 轮询等待新验证码（推荐模板）

```python
import time
import requests

API_BASE = "http://127.0.0.1:17880"
API_TOKEN = "mdk_your_token_here"


def wait_for_verification_code(
    email: str, sender: str = "", timeout_sec: int = 60
) -> str:
    headers = {"Authorization": f"Bearer {API_TOKEN}"}
    deadline = time.time() + timeout_sec

    while time.time() < deadline:
        resp = requests.get(
            f"{API_BASE}/api/v1/code",
            headers=headers,
            params={
                "email": email,
                "sender": sender,
                "refresh": "1",
            },
            timeout=20,
        )
        resp.raise_for_status()
        data = resp.json()
        if data.get("found") and data.get("code"):
            return data["code"]
        time.sleep(3)

    raise TimeoutError(f"等待 {email} 验证码超时 ({timeout_sec}s)")


if __name__ == "__main__":
    code = wait_for_verification_code("studio.ops@outlook.com", sender="github.com")
    print("获取到最新验证码:", code)
```

### 3. Node.js / Playwright 自动化填码示例

```ts
async function fetchMailDeskOtp(email: string, senderKeyword = ""): Promise<string> {
  const url = new URL("http://127.0.0.1:17880/api/v1/code");
  url.searchParams.set("email", email);
  url.searchParams.set("refresh", "1");
  if (senderKeyword) url.searchParams.set("sender", senderKeyword);

  for (let attempt = 0; attempt < 15; attempt++) {
    const res = await fetch(url, {
      headers: { Authorization: "Bearer mdk_your_token_here" },
    });
    const data = await res.json();
    if (data.ok && data.found && (data.code || data.actionLink)) {
      return data.code || data.actionLink;
    }
    await new Promise((r) => setTimeout(r, 3000));
  }
  throw new Error(`Timed out waiting for OTP on ${email}`);
}
```
