declare global {
  const __APP_VERSION__: string | undefined;
}

export const APP_VERSION: string =
  typeof __APP_VERSION__ !== "undefined" && __APP_VERSION__
    ? __APP_VERSION__
    : "1.8.1";

export type ProtocolType = "imap" | "pop3" | "graph";
export type SecurityMode = "ssl" | "starttls" | "plain";
export type ProxyType = "http" | "socks5";
export type PostAction = "none" | "mark_read" | "move" | "delete";

export type AccountStatus =
  | "disconnected"
  | "connecting"
  | "success"
  | "auth_failed"
  | "timeout"
  | "rate_limited"
  | "blocked"
  | "network_error"
  | "config_error"
  | "cancelled"
  | "unknown_error";

export interface ProviderPreset {
  key: string;
  domain: string;
  name: string;
  imapHost: string;
  imapPort: number;
  imapSecurity: SecurityMode;
  popHost: string;
  popPort: number;
  popSecurity: SecurityMode;
  smtpHost: string;
  smtpPort: number;
  smtpSecurity: SecurityMode;
  webmailUrl: string | null;
  appPasswordUrl?: string | null;
  appPasswordHint?: string | null;
}

export interface ResolvedProviderSuggestion {
  preset: ProviderPreset;
  source: "preset" | "regional_family" | "mx_record";
  matchedMx: string | null;
}

export interface Group {
  groupId: number | null;
  parentId: number | null;
  name: string;
}

export interface Tag {
  tagId: number | null;
  name: string;
  color: string;
}

export interface EmailAccount {
  accountId: number | null;
  email: string;
  provider: string;
  protocol: ProtocolType;
  host: string;
  port: number;
  security: SecurityMode;
  username: string;
  secret?: string;
  refreshToken?: string;
  clientId: string;
  tenant: string;
  oauthProvider: string;
  smtpHost: string;
  smtpPort: number;
  smtpSecurity: SecurityMode;
  proxyId: number | null;
  webAuthStatus: string;
  totpSecret?: string;
  hasTotp: boolean;
  hasOauth: boolean;
  realtimeIdle?: boolean;
  note?: string;
  groupId: number | null;
  tags: Tag[];
  status: AccountStatus;
  statusLabel: string;
  statusDetail: string;
  lastFetchAt: string | null;
  tokenRefreshedAt?: string | null;
  createdAt: string | null;
  updatedAt: string | null;
}

export interface AddAccountsResult {
  inserted: number;
  duplicates: number;
  updated: number;
}

export interface MailAttachment {
  attachmentId: number | null;
  messageId: number | null;
  filename: string;
  contentType: string;
  size: number;
  contentId: string;
  disposition: string;
  providerAttachmentId: string;
  isTruncated: boolean;
}

export interface MailMessageSummary {
  messageId: number;
  accountId: number;
  accountEmail: string;
  providerMessageId: string;
  transportId: string;
  folder: string;
  subject: string;
  sender: string;
  senderName: string;
  senderDisplay: string;
  recipients: string[];
  catchAllRecipient: string;
  receivedAt: string | null;
  matchedValues: string[];
  actionLinks?: string[];
  hasHtml: boolean;
  attachmentCount: number;
  emlPath: string;
  createdAt: string;
  isRead?: boolean;
  isStarred?: boolean;
  note?: string;
}

export interface MailMessageDetail {
  summary: MailMessageSummary;
  textBody: string;
  sanitizedWebHtml: string;
  usesHtml: boolean;
  remoteImageUrls: string[];
  attachments: MailAttachment[];
}

export interface AccountFetchSummary {
  accountId: number;
  email: string;
  status: AccountStatus;
  statusLabel: string;
  detail: string;
  fetchedCount: number;
  insertedCount: number;
}

export interface HourlyMessagePoint {
  hour: string;
  count: number;
}

export interface DashboardOverview {
  totalAccounts: number;
  healthyAccounts: number;
  abnormalAccounts: number;
  totalMessages: number;
  unreadMessages?: number;
  starredMessages?: number;
  specialFolderMessages: number;
  sentMessages?: number;
  outboundSentOk?: number;
  outboundSentFailed?: number;
  enabledProxies: number;
  statusCounts: Record<string, number>;
  messagesPerHour: HourlyMessagePoint[];
  recentMessages: MailMessageSummary[];
}

export interface ImportPreviewRow {
  lineNumber: number;
  account: EmailAccount | null;
  inlineProxy?: ProxyConfig | null;
  confidence: string;
  warnings: string[];
  error: string | null;
  rawMasked: string;
  authLabel: string;
}

export interface ProxyConfig {
  proxyId: number | null;
  name: string;
  proxyType: ProxyType;
  host: string;
  port: number;
  username: string;
  password?: string;
  hasAuth: boolean;
  enabled: boolean;
  isDefault: boolean;
  latencyMs?: number | null;
  lastCheckedAt?: string | null;
}

export interface ProxySpeedOutcome {
  proxyId: number;
  ok: boolean;
  latencyMs: number | null;
  error: string;
}

export interface OAuthAuthorizationOutcome {
  email: string;
  refreshToken: string;
  provider: string;
  clientId: string;
  tenant: string;
}

export interface FetchProgressBatchEvent {
  completed: number;
  total: number;
  summaries: AccountFetchSummary[];
  newMessages?: MailMessageSummary[];
}

export interface TotpLivePreview {
  code: string;
  remainingSeconds: number;
  period: number;
}

export interface ComposeTemplate {
  id: string;
  name: string;
  subject: string;
  body: string;
  isHtml: boolean;
}

export interface IdleNewMailEvent {
  accountId: number;
  email: string;
  subject: string;
  code: string;
  autoCopied: boolean;
  insertedCount: number;
}

export interface ComposeInitialSeed {
  to?: string;
  subject?: string;
  textBody?: string;
  htmlBody?: string;
  modeLabel?: string;
}

export interface BackupRestoreOutcome {
  accountsRestored: number;
  proxiesRestored: number;
  groupsRestored: number;
  rulesRestored: number;
}

export type WebhookPlatform =
  | "custom"
  | "telegram"
  | "bark"
  | "feishu"
  | "dingtalk"
  | "wecom";

export interface WebhookConfig {
  webhookId: number | null;
  name: string;
  platform?: WebhookPlatform;
  url: string;
  chatId?: string;
  secret?: string;
  hasSecret: boolean;
  pushAllCodes?: boolean;
  enabled: boolean;
}

export interface FulltextSearchHit {
  messageId: number;
  accountId: number;
  accountEmail: string;
  folder: string;
  subject: string;
  senderDisplay: string;
  receivedAt: string | null;
  matchedValues: string[];
  actionLinks: string[];
  snippet: string;
}

export type AliveCategory =
  | "alive"
  | "auth_failed"
  | "blocked"
  | "network_error";

export interface AccountAliveCheckItem {
  accountId: number;
  email: string;
  provider: string;
  status: AccountStatus;
  statusLabel: string;
  category: AliveCategory;
  latencyMs: number;
  detail: string;
}

export interface AliveCheckProgressEvent {
  completed: number;
  total: number;
  items: AccountAliveCheckItem[];
  finished: boolean;
}

export interface SingleQuickFetchOutcome {
  summary: AccountFetchSummary;
  newMessages: MailMessageSummary[];
}

export interface AttachmentPreviewPayload {
  kind: "image" | "text" | "unsupported";
  filename: string;
  contentType: string;
  sizeBytes: number;
  dataUrl: string;
  textContent: string;
  truncated: boolean;
}

export interface AutomationRule {
  ruleId: number | null;
  name: string;
  pattern: string;
  senderFilter?: string;
  subjectFilter?: string;
  extractBefore?: string;
  extractAfter?: string;
  autoVisitLinks?: boolean;
  setMessageNote?: string;
  action: PostAction;
  targetFolder: string;
  webhookId: number | null;
  forwardTo: string;
  enabled: boolean;
}

export interface OutgoingAttachment {
  filename: string;
  contentType: string;
  path: string;
  contentBase64: string;
  size: number;
}

export interface OutgoingDraft {
  to: string[];
  cc: string[];
  bcc: string[];
  replyTo?: string;
  importance?: "normal" | "high" | "low" | "";
  subject: string;
  textBody: string;
  htmlBody: string;
  attachments: OutgoingAttachment[];
}

export interface AccountSendOutcome {
  accountId: number;
  email: string;
  status: string;
  detail: string;
}

export interface ContentFilterHit {
  messageId: number;
  accountEmail: string;
  catchAllRecipient?: string;
  folder?: string;
  subject: string;
  sender: string;
  matchedContent: string;
  captureGroups?: string[];
  note?: string;
  actionLink?: string;
  attachmentCount?: number;
  receivedAt: string;
}

export interface BatchAccountPatchRequest {
  accountIds: number[];
  updateImap: boolean;
  protocol: ProtocolType | null;
  host: string;
  port: number;
  security: SecurityMode | null;
  updateSmtp: boolean;
  smtpHost: string;
  smtpPort: number;
  smtpSecurity: SecurityMode | null;
  updateSecret: boolean;
  secret: string;
  updateNote: boolean;
  note: string;
  clearOauthTokens: boolean;
  clearTotp: boolean;
}

export interface FilterConditionItem {
  field: "any" | "sender" | "recipient" | "subject" | "body" | "note";
  op: "contains" | "not_contains" | "equals" | "starts_with" | "regex";
  value: string;
}

export interface AdvancedFilterRequest {
  logic: "and" | "or";
  conditions: FilterConditionItem[];
  query: string;
  mode: "literal" | "wildcard" | "regex";
  extractBefore: string;
  extractAfter: string;
  recentDays: number;
  accountId: number | null;
  folderScope?: string;
  catchAllRecipient?: string | null;
}

export interface BatchAttachmentExportOutcome {
  exportedFiles: number;
  totalBytes: number;
  targetDir: string;
}

export interface BatchLinkVisitItem {
  url: string;
  ok: boolean;
  statusCode: number;
  detail: string;
}

export interface BatchLinkVisitOutcome {
  total: number;
  succeeded: number;
  failed: number;
  items: BatchLinkVisitItem[];
}

export interface MailMergeRecipientRow {
  to: string;
  vars: Record<string, string>;
  cols: string[];
}

export interface MailMergeBatchRequest {
  senderAccountIds: number[];
  recipients: MailMergeRecipientRow[];
  subjectTemplate: string;
  textTemplate: string;
  htmlTemplate: string;
  attachments: OutgoingAttachment[];
  replyTo?: string;
  importance?: string;
  minDelaySec: number;
  maxDelaySec: number;
}

export interface MailMergeProgressEvent {
  completed: number;
  total: number;
  succeeded: number;
  failed: number;
  currentTo: string;
  senderEmail: string;
  finished: boolean;
}

export interface MailMergeBatchOutcome {
  total: number;
  succeeded: number;
  failed: number;
  items: AccountSendOutcome[];
}

export interface LocalApiStatus {
  enabled: boolean;
  running: boolean;
  port: number;
  baseUrl: string;
  token: string;
  error: string;
  mcpUrl?: string;
  mcpSseUrl?: string;
  exePath?: string;
}

export interface DeleteMessagesOutcome {
  localDeleted: number;
  remoteRequested: number;
  remoteDeleted: number;
  remoteErrors: string[];
}

export interface SecurityFinding {
  ruleId: string;
  ruleName: string;
  findingType: string;
  detail: string;
}

export interface SecurityAuditOutcome {
  kind: "ok" | "permission_required" | "auth_failed" | "error";
  findings: SecurityFinding[];
  message: string;
}

export interface OutlookServerRule {
  ruleId: string;
  displayName: string;
  sequence: number;
  isEnabled: boolean;
  conditionsSummary: string;
  actionsSummary: string;
  forwardTargets: string[];
  redirectTargets: string[];
  deletesMessage: boolean;
  marksAsRead: boolean;
  movesToFolder: string;
  isRisky: boolean;
  riskReason: string;
}

export interface OutlookRulesSnapshot {
  kind: "ok" | "permission_required" | "auth_failed" | "error";
  rules: OutlookServerRule[];
  riskyCount: number;
  message: string;
}

export interface CreateOutlookServerRuleRequest {
  displayName: string;
  senderContains: string[];
  subjectContains: string[];
  forwardTo: string[];
  redirectTo: string[];
  markAsRead: boolean;
  moveToInbox: boolean;
  stopProcessingRules: boolean;
}

export interface BatchOutlookRuleOutcome {
  total: number;
  succeeded: number;
  failed: number;
  details: string[];
}

export interface OutlookAssistantSyncEvent {
  accountId: number;
  action: string;
  email: string;
  detail: string;
}

export interface DeviceCodeChallenge {
  deviceCode: string;
  userCode: string;
  verificationUri: string;
  verificationUriComplete: string | null;
  expiresIn: number;
  interval: number;
  message: string;
}

export interface EnterpriseSettings {
  folders: string[];
  maxMessages: number;
  includeSpecial: boolean;
  includeSent?: boolean;
  autoLoadImages: boolean;
  saveEml: boolean;
  extractKeywords: string[];
  extractPattern: string;
  postAction: PostAction;
  actionTarget: string;
  confirmActions: boolean;
  scheduleEnabled: boolean;
  scheduleInterval: number;
  loginIntervalMin: number;
  loginIntervalMax: number;
  ipConcurrency: number;
  proxyType: ProxyType;
  proxyFetchEnabled: boolean;
  webhookHosts: string[];
  translationLanguage: string;
  translationConfirm: boolean;
  dashboardQuickActions: string[];
  closeAction: "ask" | "tray" | "exit";
  autoCopyCodeOnIdle: boolean;
  autoStartEnabled: boolean;
  startMinimized: boolean;
  globalHotkeysEnabled?: boolean;
  trayMemorySaver?: boolean;
  autoUpdateEnabled?: boolean;
  autoRefreshOutlookToken?: boolean;
  outlookTokenRefreshHours?: number;
  privacyScreenShield?: boolean;
  appLockPinHash?: string;
  appLockAutoMinutes?: number;
  clipboardBurnSeconds?: number;
  fetchRecentDays?: number;
  fetchHeadersOnly?: boolean;
  proxyApiUrl?: string;
  proxyApiReplacePool?: boolean;
  proxyMaxAccountsPerIp?: number;
  localApiEnabled?: boolean;
  localApiPort?: number;
  localApiToken?: string;
  mcpAllowWrite?: boolean;
  upstreamProxyEnabled?: boolean;
  upstreamProxyUrl?: string;
  logRetentionDays?: number;
  rescueJunkToInbox?: boolean;
}

export interface OAuthTokenRefreshItem {
  accountId: number;
  email: string;
  ok: boolean;
  rotated: boolean;
  refreshToken: string;
  accessToken: string;
  expiresIn: number;
  channel: string;
  refreshedAt: string;
  error: string;
}

export interface BatchTokenRefreshSummary {
  total: number;
  succeeded: number;
  rotatedCount: number;
  failed: number;
  items: OAuthTokenRefreshItem[];
}

export interface StorageStats {
  dataDir: string;
  databaseBytes: number;
  emlBytes: number;
  emlCount: number;
  logsBytes: number;
  updateCacheBytes: number;
  totalBytes: number;
}

export interface StorageOptimizeOutcome {
  freedBytes: number;
  stats: StorageStats;
}

export type ThemeId =
  | "snow"
  | "sand"
  | "mint"
  | "sakura"
  | "obsidian"
  | "aurora"
  | "amethyst"
  | "oled";

export type ThemeMode = "system" | "light" | "dark";

export type EmailDarkMode = "auto" | "light";

export type AppLanguage =
  | "system"
  | "zh-CN"
  | "zh-TW"
  | "en"
  | "ja"
  | "ko"
  | "ru"
  | "es"
  | "fr";

export interface UiPreferences {
  darkTheme: boolean;
  themeId: ThemeId;
  themeMode?: ThemeMode;
  preferredLightTheme?: ThemeId;
  preferredDarkTheme?: ThemeId;
  emailDarkMode: EmailDarkMode;
  launchAnimation?: boolean;
  language?: AppLanguage;
  accountColumnWidths?: Record<string, number>;
  fontFamily: string;
  fontSize: number;
  fontWeight: number;
}

export interface BootstrapSnapshot {
  presets: ProviderPreset[];
  enterprise: EnterpriseSettings;
  ui: UiPreferences;
  hiddenColumns: string[];
  recentLogs: string[];
  fetchRunning: boolean;
  overview: DashboardOverview;
  accounts: EmailAccount[];
  groups: Group[];
  tags: Tag[];
  proxies: ProxyConfig[];
  messages: MailMessageSummary[];
  launchEml: MailMessageDetail | null;
}

export interface UpdateCheckOutcome {
  hasUpdate: boolean;
  currentVersion: string;
  latestVersion: string;
  releaseName: string;
  releaseNotes: string;
  assetName: string;
  assetUrl: string;
  assetSize: number;
  expectedSha256: string;
  isPortableOrInstalled: boolean;
}

export const STATUS_COLORS: Record<AccountStatus, { text: string; bg: string; dot: string }> = {
  disconnected: { text: "text-slate-500", bg: "bg-slate-500/10", dot: "#64748b" },
  connecting: { text: "text-blue-600 dark:text-blue-400", bg: "bg-blue-500/15", dot: "#2563eb" },
  success: { text: "text-emerald-600 dark:text-emerald-400", bg: "bg-emerald-500/15", dot: "#059669" },
  auth_failed: { text: "text-red-600 dark:text-red-400", bg: "bg-red-500/15", dot: "#dc2626" },
  timeout: { text: "text-amber-600 dark:text-amber-400", bg: "bg-amber-500/15", dot: "#d97706" },
  rate_limited: { text: "text-amber-600 dark:text-amber-400", bg: "bg-amber-500/15", dot: "#f59e0b" },
  blocked: { text: "text-red-600 dark:text-red-400", bg: "bg-red-500/15", dot: "#ef4444" },
  network_error: { text: "text-red-600 dark:text-red-400", bg: "bg-red-500/15", dot: "#dc2626" },
  config_error: { text: "text-rose-600 dark:text-rose-400", bg: "bg-rose-500/15", dot: "#e11d48" },
  cancelled: { text: "text-slate-500", bg: "bg-slate-500/10", dot: "#94a3b8" },
  unknown_error: { text: "text-red-600 dark:text-red-400", bg: "bg-red-500/15", dot: "#b91c1c" },
};

export const STATUS_LABELS: Record<AccountStatus, string> = {
  disconnected: "未连接",
  connecting: "连接中",
  success: "正常",
  auth_failed: "鉴权失败",
  timeout: "连接超时",
  rate_limited: "服务限流",
  blocked: "服务拒绝",
  network_error: "网络错误",
  config_error: "配置错误",
  cancelled: "已停止",
  unknown_error: "未知错误",
};

export const TRANSLATION_LANGUAGES: Array<{ code: string; label: string }> = [
  { code: "zh-CN", label: "简体中文" },
  { code: "zh-TW", label: "繁體中文" },
  { code: "en", label: "英语" },
  { code: "ja", label: "日语" },
  { code: "ko", label: "韩语" },
  { code: "es", label: "西班牙语" },
  { code: "fr", label: "法语" },
  { code: "de", label: "德语" },
  { code: "ru", label: "俄语" },
  { code: "pt", label: "葡萄牙语" },
  { code: "it", label: "意大利语" },
  { code: "ar", label: "阿拉伯语" },
  { code: "tr", label: "土耳其语" },
  { code: "th", label: "泰语" },
  { code: "vi", label: "越南语" },
  { code: "id", label: "印度尼西亚语" },
];

export const QUICK_ACTION_OPTIONS = [
  { id: "accounts", label: "账号管理", description: "查看、选择和管理全部邮箱账号" },
  { id: "fetch", label: "开始批量取件", description: "立即为选中的账号批量收取邮件" },
  { id: "add_account", label: "添加邮箱", description: "添加邮箱或打开批量导入" },
  { id: "content_filter", label: "筛选与导出", description: "按自定义内容筛选并导出结果" },
  { id: "alive_check", label: "批量极速测活", description: "秒级握手筛出失效或封禁账号" },
  { id: "abnormal_accounts", label: "异常账号", description: "只查看需要处理的异常账号" },
];

export type FolderCategory = "inbox" | "junk" | "sent" | "other";

export function classifyFolderKind(folder?: string): FolderCategory {
  const low = (folder || "").trim().toLowerCase();
  if (low === "inbox" || low === "收件箱" || low.endsWith("/inbox")) {
    return "inbox";
  }
  if (
    [
      "junk",
      "spam",
      "trash",
      "deleted",
      "垃圾",
      "废件",
      "已删除",
      "删除邮件",
      "bulk mail",
    ].some((kw) => low.includes(kw))
  ) {
    return "junk";
  }
  if (["sent", "已发送", "已发", "发件箱", "outbox"].some((kw) => low.includes(kw))) {
    return "sent";
  }
  return "other";
}

export function isICloudHmeAccount(
  acc?: Pick<EmailAccount, "oauthProvider"> | null,
): boolean {
  return (acc?.oauthProvider ?? "").trim().toLowerCase() === "icloud_hme";
}

export function isCfTempMailAccount(
  acc?: Pick<EmailAccount, "oauthProvider"> | null,
): boolean {
  return acc?.oauthProvider?.trim().toLowerCase() === "cf_temp_mail";
}

export function isReadOnlyVirtualAccount(
  acc?: Pick<EmailAccount, "oauthProvider"> | null,
): boolean {
  return isICloudHmeAccount(acc) || isCfTempMailAccount(acc);
}

export function formatAccountCredentialLine(a: EmailAccount): string {
  const email = a.email.trim();
  if (isReadOnlyVirtualAccount(a)) {
    return email;
  }
  const cols = [email];
  const cid = (a.clientId || "").trim();
  const rt = (a.refreshToken || "").trim();
  const sec = (a.secret || "").trim();
  const totp = (a.totpSecret || "").trim();
  if (cid && rt) {
    if (sec) cols.push(sec);
    cols.push(cid, rt);
    if (totp) cols.push(totp);
  } else {
    if (
      !sec &&
      !totp &&
      !(a.provider === "custom" && a.host.trim() && a.port > 0)
    ) {
      return email;
    }
    cols.push(sec);
    if (a.provider === "custom" && a.host.trim() && a.port > 0) {
      cols.push(a.host.trim(), String(a.port));
    }
    if (totp) {
      if (cols.length === 2 && a.host.trim() && a.port > 0) {
        cols.push(a.host.trim(), String(a.port));
      }
      cols.push(totp);
    }
  }
  return cols.join("----");
}

export interface FontScaleMetrics {
  pt: number;
  basePx: number;
  scale: number;
  accountRowHeight: number;
  mailCardEstimateHeight: number;
  minSidebarWidth: number;
  minMailListWidth: number;
}

export function computeFontMetrics(fontSizePt?: number): FontScaleMetrics {
  const raw = Number(fontSizePt);
  const pt = Number.isFinite(raw) ? Math.min(18, Math.max(9, Math.round(raw))) : 10;
  const basePx = pt === 9 ? 12.5 : 13.75 + (pt - 10) * 0.75;
  const scale = basePx / 13.75;
  return {
    pt,
    basePx,
    scale,
    accountRowHeight: Math.round(39 * scale),
    mailCardEstimateHeight: Math.round(62 * scale),
    minSidebarWidth: Math.round(186 * scale),
    minMailListWidth: Math.round(284 * scale),
  };
}

export function applyFontPreferencesToDom(
  ui: Pick<UiPreferences, "fontSize" | "fontWeight" | "fontFamily">,
): FontScaleMetrics {
  const metrics = computeFontMetrics(ui.fontSize);
  const root = document.documentElement;
  root.style.setProperty("--md-base-size", `${metrics.basePx}px`);
  root.style.setProperty("--md-scale", metrics.scale.toFixed(4));
  root.style.setProperty("--md-font-weight", String(ui.fontWeight || 500));
  root.style.setProperty(
    "--md-font-family",
    ui.fontFamily ||
      '"Microsoft YaHei UI", "Segoe UI Variable Text", "Segoe UI", -apple-system, BlinkMacSystemFont, "PingFang SC", "Hiragino Sans GB", system-ui, sans-serif',
  );
  try {
    localStorage.setItem("md.fontSize", String(metrics.pt));
    localStorage.setItem("md.fontWeight", String(ui.fontWeight || 500));
    localStorage.setItem("md.fontFamily", ui.fontFamily || "");
  } catch {
    // ignore
  }
  return metrics;
}

export type OutlookAssistantTab =
  | "rescue_oauth"
  | "cloud_rules"
  | "alias_password"
  | "security_unlock";

export function isOutlookFamilyAccount(acc: EmailAccount): boolean {
  const p = (acc.provider || "").toLowerCase();
  const op = (acc.oauthProvider || "").toLowerCase();
  const em = (acc.email || "").toLowerCase();
  const h = (acc.host || "").toLowerCase();
  return (
    p.includes("outlook") ||
    p.includes("hotmail") ||
    p.includes("microsoft") ||
    p.includes("office365") ||
    op === "microsoft" ||
    acc.protocol === "graph" ||
    h.includes("office365.com") ||
    h.includes("outlook.com") ||
    /@(outlook|hotmail|live|msn)\./i.test(em)
  );
}

export type TrayMenuAction =
  | "copy_code"
  | "fetch_all"
  | "stop_fetch"
  | "toggle_proxy"
  | "lock_app"
  | "open_settings"
  | "show_main"
  | "hide"
  | "quit";

export interface TrayMenuStatePayload {
  version: string;
  openSeq: number;
  themeId: ThemeId;
  language: string;
  fontSize: number;
  fontWeight: number;
  fontFamily: string;
  appLocked: boolean;
  hasLockPin: boolean;
  fetchRunning: boolean;
  totalAccounts: number;
  healthyAccounts: number;
  abnormalAccounts: number;
  unreadMessages: number;
  idleActiveCount: number;
  proxyEnabled: boolean;
  enabledProxies: number;
  latestCode: string;
  latestCodeEmail: string;
  latestCodeSubject: string;
}

// ======================== 插件中心与插件市场类型 ========================

export type PluginCategory =
  | "extractor"
  | "automation"
  | "reader_action"
  | "batch_tool";

export interface PluginSelectOption {
  value: string;
  label: string;
}

export interface PluginSettingField {
  key: string;
  label: string;
  description: string;
  fieldType: "text" | "password" | "number" | "boolean" | "select";
  defaultValue: unknown;
  placeholder: string;
  options: PluginSelectOption[];
}

export interface PluginExtractorRule {
  senderContains: string[];
  subjectContains: string[];
  codePatterns: string[];
  linkPatterns: string[];
}

export interface PluginAutomationSpec {
  mode: "telegram_bot" | "im_webhook" | "local_ledger";
  onlyWithCode: boolean;
}

export interface PluginManifest {
  id: string;
  name: string;
  version: string;
  author: string;
  description: string;
  category: PluginCategory;
  icon: string;
  accentColor: string;
  tags: string[];
  permissions: string[];
  featured: boolean;
  downloadsHint: number;
  settingsSchema: PluginSettingField[];
  extractorRules: PluginExtractorRule[];
  automationSpec: PluginAutomationSpec | null;
  entry: string;
  scriptCode: string;
  homepage: string;
}

export interface InstalledPluginView {
  manifest: PluginManifest;
  enabled: boolean;
  source: "official" | "remote" | "local" | string;
  sourceLabel: string;
  installedAt: string;
  settings: Record<string, unknown>;
  hasUpdate: boolean;
  latestVersion: string;
  installDir: string;
  runCount: number;
  lastRunAt: string | null;
}

export interface MarketplacePluginItem {
  manifest: PluginManifest;
  source: "official" | "remote" | string;
  sourceLabel: string;
  installed: boolean;
  installedVersion: string;
  enabled: boolean;
  hasUpdate: boolean;
}

export interface PluginRegistrySource {
  id: string;
  name: string;
  url: string;
  enabled: boolean;
  lastSyncedAt: string | null;
  pluginCount: number;
  lastError: string;
}

export interface PluginWorkspaceSnapshot {
  installed: InstalledPluginView[];
  marketplace: MarketplacePluginItem[];
  registries: PluginRegistrySource[];
  pluginsDir: string;
  exportsDir: string;
}

export interface PluginExecutionResultItem {
  label: string;
  value: string;
  badge?: string;
}

export interface PluginExecutionOutcome {
  title: string;
  badge?: string;
  summary: string;
  markdown?: string;
  items?: PluginExecutionResultItem[];
  copyText?: string;
}

// ======================== iCloud 隐藏邮件别名 (HME) 旗舰工作台类型 ========================

export interface ICloudHmeAccountView {
  id: string;
  name: string;
  realEmail: string;
  icloudEmail: string;
  forwardToEmail?: string;
  forwardToEmails?: string[];
  host: "icloud.com" | "icloud.com.cn" | string;
  status: "active" | "error" | string;
  aliasTotal: number;
  aliasActive: number;
  lastValidated: string | null;
  lastError: string | null;
  friendlyError: string;
  cookieCount: number;
  boundMaildeskAccountId: number | null;
  boundMaildeskIdle: boolean;
  createdAt: string;
}

export interface ICloudHmeAliasView {
  email: string;
  anonymousId: string;
  label: string;
  active: boolean;
  createdAt: string;
  accountId: string;
  accountName: string;
  accountEmail: string;
  mailCount: number;
  unreadCount: number;
  latestCode: string;
  latestSubject: string;
  latestReceivedAt: string;
}

export interface ICloudHmeAliasMailItem {
  messageId: number;
  accountId: number;
  accountEmail: string;
  folder: string;
  subject: string;
  sender: string;
  receivedAt: string;
  codes: string[];
  links: string[];
  preview: string;
  isRead: boolean;
}

export interface ICloudHmeSchedulerConfig {
  enabled: boolean;
  intervalMinutes: number;
  countPerAccount: number;
  labelPrefix: string;
}

export interface ICloudHmeSchedulerStatus {
  running: boolean;
  config: ICloudHmeSchedulerConfig;
  totalCreated: number;
  lastRoundAt: string | null;
  nextRoundAt: string | null;
  lastRoundSummary: string;
  recentLogs: string[];
}

export interface ICloudHmeWorkspaceSnapshot {
  accounts: ICloudHmeAccountView[];
  aliases: ICloudHmeAliasView[];
  scheduler: ICloudHmeSchedulerStatus;
  loginInProgress: boolean;
}

export interface ICloudHmeUpsertOutcome {
  action: "add" | "renew" | string;
  account: ICloudHmeAccountView;
  syncedAliases: number;
  snapshot: ICloudHmeWorkspaceSnapshot;
}

export interface ICloudHmeBatchCreateItem {
  accountId: string;
  accountName: string;
  email: string | null;
  label: string;
  ok: boolean;
  hitLimit: boolean;
  error: string;
}

export interface ICloudHmeBatchCreateOutcome {
  createdCount: number;
  failedCount: number;
  hitLimit: boolean;
  items: ICloudHmeBatchCreateItem[];
  snapshot: ICloudHmeWorkspaceSnapshot;
}

// ======================== Cloudflare 域名临时邮箱工作台类型 ========================

export interface CfTempMailConfigView {
  workerUrl: string;
  defaultDomain: string;
  availableDomains: string[];
  hasSitePassword: boolean;
  hasAdminPassword: boolean;
  enablePrefix: boolean;
  defaultPrefix: string;
  proxyId: number | null;
}

export interface CfTempMailAddressView {
  id: string;
  email: string;
  domain: string;
  note: string;
  createdAt: string;
  maildeskAccountId: number | null;
  mailCount: number;
  unreadCount: number;
  latestCode: string;
  latestSubject: string;
  latestReceivedAt: string;
}

export interface CfTempMailWorkspaceSnapshot {
  config: CfTempMailConfigView;
  addresses: CfTempMailAddressView[];
}

export interface CfTempMailBatchCreateOutcome {
  createdCount: number;
  failedCount: number;
  createdEmails: string[];
  errors: string[];
  snapshot: CfTempMailWorkspaceSnapshot;
}
