// 本文件由 scripts/sync-changelog-ts.mjs 从 CHANGELOG.md 自动同步生成
export interface ReleaseChangelogEntry {
  version: string;
  date: string;
  notes: string;
}

export const BUNDLED_CHANGELOG: ReleaseChangelogEntry[] = [
  {
    "version": "1.5.2",
    "date": "2026-12-24",
    "notes": "### ✨ 全新功能\n- **双层棱镜品牌图标与 8 主题全动态自适应**：全新换装超椭圆「冰晶双层棱镜」桌面图标，应用顶栏、主题预览卡、锁屏界面以及 **Windows 系统托盘 / 运行时窗口图标**均随 8 款浅色/深色主题实时联动变色。\n- **120fps 纯 GPU 启动开场动画与开关控制**：新增约 `1.7s` 的双层棱镜扇形展开与双层视差叠化入场过渡（顶栏与主工作台分层柔和落位）；在「设置 ➔ 主题与外观 / 自启与热键」中提供独立开关与 **「预览动画」** 按钮。\n- **智能验证链接与激活按钮提取**：自动识别注册激活、Magic Link 免密登录、邮箱确认与安全重置链接，在总览、邮件列表与阅读器顶部生成一键直达胶囊（与数字验证码并排展示）。\n- **实时 2FA TOTP 动态码与 30 秒倒计时圆环**：内置 2FA 密钥的账号在表格中直接展示 6 位实时动态验证码与 SVG 读秒圆环，支持单击秒速复制并自动在 30 秒边界无感刷新。\n- **应用级隐私 PIN 码毛玻璃锁屏**：支持设置独立本地解锁 PIN 码、顶栏一键锁定（`Ctrl+L`）及闲置超时自动锁定，锁屏期间后台定时收件、`IMAP IDLE` 秒级接码与 OAuth Token 保活全速运行不中断。\n- **邮件右键快捷菜单与本地缓存清理**：支持单封/多选删除本地邮件（`Delete` / `Backspace`）、一键清空垃圾箱、清空单账号本地邮件缓存（保留账号凭据），以及写信窗口文件拖放、`Ctrl+V` 剪贴板截图粘贴与常用发信模板。\n- **账号列表多维排序与悬浮批量操作台**：支持按邮箱账号、服务商、最近同步时间、连接状态（异常优先置顶）一键排序，底部悬浮批量栏支持批量加减标签、批量绑定代理解绑与批量开关 `IMAP IDLE`。\n- **并发收件实时流式出信**：多线程批量取件过程中无需等待全部账号跑完，每收到新邮件即刻在 `100ms` 节流帧内实时推入列表并即时展示最新验证码。\n\n### 🚀 性能与流畅度优化\n- **消除首次打开弹窗与下拉框卡顿**：改用桌面本地静态预装替代懒加载，配合 `Alpha=0` 隐形预热阶段的 WebView2 `D3D11` 着色器预编译与独立 GPU 合成浮层，首次点开设置弹窗、右键菜单与下拉框均满帧丝滑。\n- **应用内更新说明弹窗升级**：无论后台自动下载就绪还是手动检查更新，应用内更新弹窗与版本徽标均完整展示结构化更新清单，更新了哪些功能一目了然。"
  },
  {
    "version": "1.5.1",
    "date": "2026-12-23",
    "notes": "### ✨ 全新功能\n- **50+ 全球/地区邮箱预设与企业域名 `MX` 智能识别**：全面覆盖 `@icloud.com`、`@yahoo.com`、`@yahoo.co.jp`、`@mail.ru`、`@yandex.com`、`@aliyun.com`、`@gmx.com`、`@zoho.com`、`@fastmail.com` 及 `@outlook.jp` / `@hotmail.co.uk` 等各国后缀；输入任意自定义企业邮箱域名即可通过 DoH `MX` 记录自动匹配腾讯企邮、阿里企邮、飞书、网易企邮、Google Workspace 或 Microsoft 365 服务器参数。\n- **微软 OAuth2 一键浏览器登录自动入库**：无需事先手动填写邮箱或服务器参数，点击「一键微软登录添加」完成授权后自动解析真实邮箱地址并直接加密保存入库。\n- **国内与国际邮箱应用专用密码一键直达**：选中 Gmail、QQ、163、iCloud、Yahoo、阿里云等服务商时提供官方授权码生成页一键跳转与剪贴板自动识别回填。\n\n### 🛠️ 交互细节修复\n- **账号列独立复制按钮防误触**：移除单击整格即复制账号的误触隐患，改为悬浮/选中时显影的独立复制小图标按钮，方便安心点选切换账号。"
  },
  {
    "version": "1.5.0",
    "date": "2026-12-23",
    "notes": "### 🚀 核心体验升级\n- **零闪屏冷启动与毫秒级点信响应**：重构 Windows `Alpha=0` 全透明预热与 `SQLite WAL` 读写分离架构，消除启动白屏/黑框闪烁及全屏切换底色外露，点击切换邮件右侧阅读器零延迟响应。\n- **全窗口空白处原生丝滑拖拽**：基于 Win32 主线程零阻塞 `WM_NCLBUTTONDOWN` 消息派发，点击顶栏、导航栏、工具栏或空状态任意非交互空白区域均可高刷跟手拖动窗口，并支持最大化撕下还原与 Win11 贴边分屏。\n- **跟随系统明暗切换与日夜配对记忆**：新增「跟随系统 / 浅色 / 深色」三档模式与日夜主题自动配对（4 款浅色 ⇄ 4 款深色），配合纯 GPU 光圈扩散过渡动画。\n- **智能验证码去噪引擎**：精准过滤邮箱前缀数字、年份落款与 CSS 色值干扰，大幅提升 4–8 位验证码提取准确率。"
  },
  {
    "version": "1.4.0",
    "date": "2026-12-23",
    "notes": "### ✨ 全新功能\n- **Outlook OAuth2 Token 全自动刷新与最新凭据回写**：支持单账号/批量一键刷新微软 `Refresh Token` 并复制最新 `Access Token`，后台定时自动在到期前静默续期；当微软下发轮换的新 `Refresh Token` 时自动采用 `DPAPI / Keychain` 加密回写数据库，导出凭据始终保持最新可用。"
  },
  {
    "version": "1.3.2",
    "date": "2026-12-22",
    "notes": "### ✨ 全新功能\n- **免卸载零弹窗全自动静默热更新**：内置 `Ed25519` 离线公钥验签与 `SHA-256` 完整性校验，发现新版本后后台静默预下载，无需手动卸载旧版、零安装向导弹窗，点击重启或退出软件时原位热替换生效，100% 保留同级 `MailDesk Data` 数据。\n- **Windows 原生增强与极致省内存**：新增 `Alt+X` 全局秒呼出/隐藏窗口、`Ctrl+Alt+C` 免切窗口秒拷最新验证码、多显示器拔插防丢归位、防截屏/防录屏隐私护盾，以及隐藏至托盘后自动修剪 WebView2 工作集（常驻内存直降 70%+）。"
  }
];

/**
 * 清洗 GitHub Release Body 中的下载表格与模板横幅，仅保留纯粹的「更新了哪些东西」条目，供应用内更新弹窗结构化展示
 */
export function cleanReleaseNotesForModal(rawNotes?: string, version?: string): string {
  let text = (rawNotes || "").replace(/\r\n/g, "\n").trim();
  if (text) {
    // 剥离顶部版本大标题与 Ed25519 固定提示引用行
    text = text
      .replace(/^##\s+⚡\s+MailDesk[^\n]*\n+/gm, "")
      .replace(/^>\s*本次发布包含完整的\s*\*\*Ed25519[\s\S]*?(?=\n\n|\n###|$)/gm, "")
      .replace(/^###\s*📝\s*本次更新内容[^\n]*\n+/gm, "");

    // 剥离「下载选择指南」表格及后续的 macOS 首次打开提示 / Full Changelog 链接
    const dlIdx = text.search(/^###\s*📦\s*下载选择指南/m);
    if (dlIdx >= 0) {
      text = text.slice(0, dlIdx);
    }
    text = text
      .replace(/^\*\*Full Changelog\*\*:.*$/gm, "")
      .replace(/^\s*---\s*$/gm, "")
      .trim();
  }

  if (text) return text;
  if (version) {
    const cleanVer = version.replace(/^v/i, "").trim();
    const hit = BUNDLED_CHANGELOG.find((e) => e.version === cleanVer);
    if (hit) return hit.notes;
  }
  return BUNDLED_CHANGELOG[0]?.notes || "";
}
