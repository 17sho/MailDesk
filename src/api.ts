import { invoke } from "@tauri-apps/api/core";
import type {
  AccountSendOutcome,
  AddAccountsResult,
  AttachmentPreviewPayload,
  AutomationRule,
  BackupRestoreOutcome,
  CfTempMailBatchCreateOutcome,
  CfTempMailWorkspaceSnapshot,
  ContentFilterHit,
  DashboardOverview,
  DeviceCodeChallenge,
  EmailAccount,
  EnterpriseSettings,
  FulltextSearchHit,
  Group,
  ICloudHmeWorkspaceSnapshot,
  ImportPreviewRow,
  MailMessageDetail,
  MailMessageSummary,
  OAuthAuthorizationOutcome,
  OutgoingAttachment,
  OutgoingDraft,
  ProviderPreset,
  ProxyConfig,
  ProxySpeedOutcome,
  ProxyType,
  ResolvedProviderSuggestion,
  SecurityAuditOutcome,
  SingleQuickFetchOutcome,
  StorageOptimizeOutcome,
  StorageStats,
  Tag,
  TotpLivePreview,
  UiPreferences,
  UpdateCheckOutcome,
  WebhookConfig,
} from "./types";

export const api = {
  bootstrapWorkspace: () =>
    invoke<import("./types").BootstrapSnapshot>("bootstrap_workspace"),
  syncWindowThemeBg: (themeId: string) =>
    invoke<void>("sync_window_theme_bg", { themeId }),
  syncThemeRuntimeIcon: (pngBase64: string) =>
    invoke<void>("sync_theme_runtime_icon", { pngBase64 }),
  getPresetProviders: () => invoke<ProviderPreset[]>("get_preset_providers"),
  resolveEmailProvider: (email: string) =>
    invoke<ResolvedProviderSuggestion | null>("resolve_email_provider_cmd", {
      email,
    }),
  getDashboardOverview: () => invoke<DashboardOverview>("get_dashboard_overview"),

  listGroups: () => invoke<Group[]>("list_groups"),
  createGroup: (name: string, parentId: number | null) =>
    invoke<number>("create_group", { name, parentId }),
  renameGroup: (groupId: number, name: string) =>
    invoke<void>("rename_group", { groupId, name }),
  deleteGroup: (groupId: number) => invoke<void>("delete_group", { groupId }),

  listTags: () => invoke<Tag[]>("list_tags"),
  createTag: (name: string, color: string) =>
    invoke<number>("create_tag", { name, color }),
  deleteTag: (tagId: number) => invoke<void>("delete_tag", { tagId }),
  assignTagToAccounts: (accountIds: number[], tagId: number, assign: boolean) =>
    invoke<void>("assign_tag_to_accounts", { accountIds, tagId, assign }),

  listAccounts: () => invoke<EmailAccount[]>("list_accounts"),
  addOrUpdateAccount: (account: EmailAccount) =>
    invoke<AddAccountsResult>("add_or_update_account", { account }),
  toggleAccountRealtimeIdle: (accountId: number, enabled: boolean) =>
    invoke<void>("toggle_account_realtime_idle", { accountId, enabled }),
  batchToggleRealtimeIdle: (accountIds: number[], enabled: boolean) =>
    invoke<number>("batch_toggle_realtime_idle", { accountIds, enabled }),
  updateAccountNote: (accountId: number, note: string) =>
    invoke<string>("update_account_note_cmd", { accountId, note }),
  testAccountConnection: (account: EmailAccount) =>
    invoke<string>("test_account_connection_cmd", { account }),

  previewImportText: (text: string) =>
    invoke<ImportPreviewRow[]>("preview_import_text", { text }),
  previewImportFile: (path: string) =>
    invoke<ImportPreviewRow[]>("preview_import_file", { path }),
  confirmImportAccounts: (
    accounts: EmailAccount[],
    groupId: number | null,
    inlineProxies?: Array<ProxyConfig | null>,
  ) =>
    invoke<AddAccountsResult>("confirm_import_accounts", {
      accounts,
      groupId,
      inlineProxies: inlineProxies ?? null,
    }),
  batchPatchAccounts: (
    request: import("./types").BatchAccountPatchRequest,
  ) => invoke<number>("batch_patch_accounts_cmd", { request }),

  moveAccountsToGroup: (accountIds: number[], groupId: number | null) =>
    invoke<void>("move_accounts_to_group", { accountIds, groupId }),
  bindAccountsProxy: (accountIds: number[], proxyId: number | null) =>
    invoke<void>("bind_accounts_proxy", { accountIds, proxyId }),
  deleteAccounts: (accountIds: number[]) =>
    invoke<number>("delete_accounts", { accountIds }),

  startBatchFetch: (accountIds: number[], concurrency: number) =>
    invoke<number>("start_batch_fetch", { accountIds, concurrency }),
  stopBatchFetch: () => invoke<void>("stop_batch_fetch"),
  isFetchRunning: () => invoke<boolean>("is_fetch_running"),
  fetchSingleAccountQuick: (accountId: number) =>
    invoke<SingleQuickFetchOutcome>("fetch_single_account_quick_cmd", {
      accountId,
    }),
  startBatchAliveCheck: (accountIds: number[], concurrency: number) =>
    invoke<number>("start_batch_alive_check_cmd", { accountIds, concurrency }),
  stopBatchAliveCheck: () => invoke<void>("stop_batch_alive_check_cmd"),
  archiveAccountsToNamedGroup: (groupName: string, accountIds: number[]) =>
    invoke<[number, string, number]>("archive_accounts_to_named_group_cmd", {
      groupName,
      accountIds,
    }),

  listMessages: (accountId: number | null, query?: string, limit?: number) =>
    invoke<MailMessageSummary[]>("list_messages", { accountId, query, limit }),
  searchMessagesFulltext: (
    query: string,
    accountId: number | null = null,
    limit: number = 24,
  ) =>
    invoke<FulltextSearchHit[]>("search_messages_fulltext_cmd", {
      query,
      accountId,
      limit,
    }),
  getMessageDetail: (messageId: number, loadRemoteImages: boolean) =>
    invoke<MailMessageDetail | null>("get_message_detail", {
      messageId,
      loadRemoteImages,
    }),
  hydrateMessageRemoteImages: (messageId: number, forceRetry: boolean = false) =>
    invoke<MailMessageDetail | null>("hydrate_message_remote_images", {
      messageId,
      forceRetry,
    }),
  setMessageRead: (messageId: number, isRead: boolean) =>
    invoke<void>("set_message_read_cmd", { messageId, isRead }),
  setMessagesReadBatch: (messageIds: number[], isRead: boolean) =>
    invoke<number>("set_messages_read_batch_cmd", { messageIds, isRead }),
  markAllMessagesRead: (accountId: number | null) =>
    invoke<number>("mark_all_messages_read_cmd", { accountId }),
  setMessageStarred: (messageId: number, isStarred: boolean) =>
    invoke<void>("set_message_starred_cmd", { messageId, isStarred }),
  setMessagesStarredBatch: (messageIds: number[], isStarred: boolean) =>
    invoke<number>("set_messages_starred_batch_cmd", { messageIds, isStarred }),
  updateMessageNote: (messageId: number, note: string) =>
    invoke<string>("update_message_note_cmd", { messageId, note }),
  deleteMessages: (messageIds: number[]) =>
    invoke<number>("delete_messages_cmd", { messageIds }),
  deleteMessagesWithOptions: (
    messageIds: number[],
    deleteRemote: boolean,
    skipTombstone: boolean = false,
  ) =>
    invoke<import("./types").DeleteMessagesOutcome>(
      "delete_messages_with_options_cmd",
      { messageIds, deleteRemote, skipTombstone },
    ),
  clearJunkMessages: (accountId: number | null) =>
    invoke<number>("clear_junk_messages_cmd", { accountId }),
  clearAccountMessages: (accountId: number) =>
    invoke<number>("clear_account_messages_cmd", { accountId }),
  clearAllMessagesGlobal: () =>
    invoke<number>("clear_all_messages_global_cmd"),
  exportEncryptedBackup: (path: string, passphrase: string) =>
    invoke<number>("export_encrypted_backup_cmd", { path, passphrase }),
  importEncryptedBackup: (path: string, passphrase: string) =>
    invoke<BackupRestoreOutcome>("import_encrypted_backup_cmd", {
      path,
      passphrase,
    }),
  saveAttachmentToDisk: (attachmentId: number, targetPath: string) =>
    invoke<void>("save_attachment_to_disk", { attachmentId, targetPath }),
  previewAttachment: (attachmentId: number) =>
    invoke<AttachmentPreviewPayload>("preview_attachment_cmd", {
      attachmentId,
    }),
  exportMessageEml: (messageId: number, targetPath: string) =>
    invoke<void>("export_message_eml", { messageId, targetPath }),

  sendMailBatch: (accountIds: number[], draft: OutgoingDraft, confirmed: boolean) =>
    invoke<AccountSendOutcome[]>("send_mail_batch", {
      accountIds,
      draft,
      confirmed,
    }),
  sendMailMergeBatch: (
    request: import("./types").MailMergeBatchRequest,
  ) =>
    invoke<import("./types").MailMergeBatchOutcome>(
      "send_mail_merge_batch_cmd",
      { request },
    ),
  stopMailMerge: () => invoke<void>("stop_mail_merge_cmd"),
  probeAccountSmtp: (accountId: number, confirmedOwnedTarget: boolean) =>
    invoke<AccountSendOutcome>("probe_account_smtp", {
      accountId,
      confirmedOwnedTarget,
    }),
  discoverAccountServer: (accountId: number) =>
    invoke<string>("discover_account_server", { accountId }),
  copyAccountTotp: (accountId: number) =>
    invoke<string>("copy_account_totp", { accountId }),
  getAccountsTotpPreviews: (accountIds: number[] = []) =>
    invoke<Record<string, TotpLivePreview>>("get_accounts_totp_previews", {
      accountIds,
    }),
  inspectLocalFilesForAttachment: (paths: string[]) =>
    invoke<OutgoingAttachment[]>("inspect_local_files_for_attachment", {
      paths,
    }),
  openAccountWebmail: (accountId: number) =>
    invoke<string>("open_account_webmail", { accountId }),
  openExternalUrl: (url: string) => invoke<void>("open_external_url", { url }),

  runOutlookSecurityAudit: (accountId: number) =>
    invoke<SecurityAuditOutcome>("run_outlook_security_audit", { accountId }),
  startOutlookReauth: (accountId: number) =>
    invoke<DeviceCodeChallenge>("start_outlook_reauth", { accountId }),
  pollOutlookReauth: (accountId: number, deviceCode: string) =>
    invoke<boolean>("poll_outlook_reauth", { accountId, deviceCode }),

  authorizeOauthIsolatedWebview: (params: {
    provider: string;
    clientId?: string;
    tenant?: string;
    proxyId?: number | null;
    accountId?: number | null;
    emailHint?: string | null;
  }) =>
    invoke<OAuthAuthorizationOutcome>("authorize_oauth_isolated_webview_cmd", {
      provider: params.provider,
      clientId: params.clientId ?? "",
      tenant: params.tenant ?? "common",
      proxyId: params.proxyId ?? null,
      accountId: params.accountId ?? null,
      emailHint: params.emailHint ?? null,
    }),
  openOutlookWebAssistant: (
    accountId: number,
    mode: "alias" | "password" | "security_2fa" | "unlock",
    presetValue?: string,
  ) =>
    invoke<string>("open_outlook_web_assistant_cmd", {
      accountId,
      mode,
      presetValue: presetValue ?? null,
    }),
  rescueJunkToInboxNow: (accountId: number) =>
    invoke<number>("rescue_junk_to_inbox_now_cmd", { accountId }),
  listOutlookServerRules: (accountId: number) =>
    invoke<import("./types").OutlookRulesSnapshot>(
      "list_outlook_server_rules_cmd",
      { accountId },
    ),
  createOutlookServerRule: (
    accountId: number,
    request: import("./types").CreateOutlookServerRuleRequest,
  ) =>
    invoke<import("./types").OutlookServerRule>(
      "create_outlook_server_rule_cmd",
      { accountId, request },
    ),
  batchCreateOutlookServerRule: (
    accountIds: number[],
    request: import("./types").CreateOutlookServerRuleRequest,
  ) =>
    invoke<import("./types").BatchOutlookRuleOutcome>(
      "batch_create_outlook_server_rule_cmd",
      { accountIds, request },
    ),
  deleteOutlookServerRule: (accountId: number, ruleId: string) =>
    invoke<void>("delete_outlook_server_rule_cmd", { accountId, ruleId }),
  purgeRiskyOutlookRules: (accountId: number) =>
    invoke<number>("purge_risky_outlook_rules_cmd", { accountId }),

  startOauthDeviceLogin: (
    clientId: string,
    tenant: string,
    proxyId: number | null,
  ) =>
    invoke<DeviceCodeChallenge>("start_oauth_device_login", {
      clientId,
      tenant,
      proxyId,
    }),
  pollOauthDeviceLogin: (
    clientId: string,
    tenant: string,
    deviceCode: string,
    proxyId: number | null,
  ) =>
    invoke<OAuthAuthorizationOutcome | null>("poll_oauth_device_login", {
      clientId,
      tenant,
      deviceCode,
      proxyId,
    }),
  authorizeOauthBrowserPkce: (
    provider: string,
    clientId: string,
    tenant: string,
    proxyId: number | null,
  ) =>
    invoke<OAuthAuthorizationOutcome>("authorize_oauth_browser_pkce", {
      provider,
      clientId,
      tenant,
      proxyId,
    }),
  refreshOauthTokensBatch: (
    accountIds: number[] = [],
    outlookOnly: boolean = false,
  ) =>
    invoke<import("./types").BatchTokenRefreshSummary>(
      "refresh_oauth_tokens_batch",
      {
        accountIds,
        outlookOnly,
      },
    ),
  copyFreshOauthAccessToken: (accountId: number) =>
    invoke<import("./types").OAuthTokenRefreshItem>(
      "copy_fresh_oauth_access_token",
      { accountId },
    ),

  translateMessageBody: (text: string, targetLanguage: string) =>
    invoke<string>("translate_message_body", { text, targetLanguage }),
  translateSegmentsBatch: (segments: string[], targetLanguage: string) =>
    invoke<string[]>("translate_segments_batch", { segments, targetLanguage }),

  runContentFilter: (
    query: string,
    mode: string,
    accountId: number | null,
    folderScope: string = "all",
  ) =>
    invoke<ContentFilterHit[]>("run_content_filter", {
      query,
      mode,
      accountId,
      folderScope,
    }),
  runAdvancedContentFilter: (
    request: import("./types").AdvancedFilterRequest,
  ) =>
    invoke<ContentFilterHit[]>("run_advanced_content_filter_cmd", { request }),
  batchExportAttachments: (messageIds: number[], targetDir: string) =>
    invoke<import("./types").BatchAttachmentExportOutcome>(
      "batch_export_attachments_cmd",
      { messageIds, targetDir },
    ),
  exportMessagesHtmlArchive: (messageIds: number[], targetDir: string) =>
    invoke<import("./types").BatchAttachmentExportOutcome>(
      "export_messages_html_archive_cmd",
      { messageIds, targetDir },
    ),
  batchVisitActionLinks: (urls: string[], useProxy: boolean) =>
    invoke<import("./types").BatchLinkVisitOutcome>(
      "batch_visit_action_links_cmd",
      { urls, useProxy },
    ),
  exportContentFilterHits: (
    path: string,
    format: "csv" | "txt",
    hits: ContentFilterHit[],
  ) => invoke<void>("export_content_filter_hits", { path, format, hits }),

  exportDataBundle: (
    kind: "accounts_csv" | "accounts_txt" | "messages_csv" | "audit_zip",
    path: string,
    accountId: number | null,
    accountIds: number[] | null = null,
  ) => invoke<void>("export_data_bundle", { kind, path, accountId, accountIds }),
  renderAccountsExport: (
    accountIds: number[] | null,
    template: string,
    customSeparator?: string,
  ) =>
    invoke<string>("render_accounts_export_cmd", {
      accountIds,
      template,
      customSeparator: customSeparator ?? null,
    }),
  saveRenderedExportFile: (path: string, content: string) =>
    invoke<void>("save_rendered_export_file_cmd", { path, content }),

  listProxies: () => invoke<ProxyConfig[]>("list_proxies"),
  addSingleProxy: (proxy: ProxyConfig) =>
    invoke<number>("add_single_proxy", { proxy }),
  importProxiesBatch: (text: string, proxyType: ProxyType) =>
    invoke<number>("import_proxies_batch", { text, proxyType }),
  fetchProxiesFromApi: (
    apiUrl: string,
    proxyType: ProxyType,
    replacePool: boolean,
    upstreamEnabled?: boolean,
    upstreamUrl?: string,
  ) =>
    invoke<number>("fetch_proxies_from_api_cmd", {
      apiUrl,
      proxyType,
      replacePool,
      upstreamEnabled: upstreamEnabled ?? null,
      upstreamUrl: upstreamUrl ?? null,
    }),
  toggleProxyEnabled: (proxyId: number, enabled: boolean) =>
    invoke<void>("toggle_proxy_enabled", { proxyId, enabled }),
  setDefaultProxy: (proxyId: number) =>
    invoke<void>("set_default_proxy", { proxyId }),
  deleteProxy: (proxyId: number) => invoke<void>("delete_proxy", { proxyId }),
  testAllProxiesSpeed: (upstreamEnabled?: boolean, upstreamUrl?: string) =>
    invoke<ProxySpeedOutcome[]>("test_all_proxies_speed", {
      upstreamEnabled: upstreamEnabled ?? null,
      upstreamUrl: upstreamUrl ?? null,
    }),
  disableDeadProxies: () => invoke<number>("disable_dead_proxies_cmd"),

  listWebhooks: () => invoke<WebhookConfig[]>("list_webhooks"),
  saveWebhook: (webhook: WebhookConfig) =>
    invoke<number>("save_webhook", { webhook }),
  testWebhookPush: (webhook: WebhookConfig) =>
    invoke<string>("test_webhook_push_cmd", { webhook }),
  deleteWebhook: (webhookId: number) =>
    invoke<void>("delete_webhook", { webhookId }),

  listAutomationRules: () => invoke<AutomationRule[]>("list_automation_rules"),
  saveAutomationRule: (rule: AutomationRule) =>
    invoke<number>("save_automation_rule", { rule }),
  deleteAutomationRule: (ruleId: number) =>
    invoke<void>("delete_automation_rule", { ruleId }),

  getAllSettings: () =>
    invoke<[EnterpriseSettings, UiPreferences, string[]]>("get_all_settings"),
  saveAllSettings: (
    enterprise: EnterpriseSettings,
    ui: UiPreferences,
    scheduleGroupId: number | null,
  ) => invoke<void>("save_all_settings", { enterprise, ui, scheduleGroupId }),
  saveUiPreferences: (ui: UiPreferences) =>
    invoke<void>("save_ui_preferences_cmd", { ui }),
  syncAppLanguage: (locale: string) =>
    invoke<void>("sync_app_language_cmd", { locale }),
  getLocalApiStatus: () =>
    invoke<import("./types").LocalApiStatus>("get_local_api_status_cmd"),
  regenerateLocalApiToken: () =>
    invoke<import("./types").LocalApiStatus>("regenerate_local_api_token_cmd"),
  saveHiddenColumns: (columns: string[]) =>
    invoke<void>("save_hidden_columns", { columns }),
  saveAccountColumnWidths: (widths: Record<string, number>) =>
    invoke<void>("save_account_column_widths_cmd", { widths }),
  setGlobalProxyFetch: (enabled: boolean) =>
    invoke<EnterpriseSettings>("set_global_proxy_fetch", { enabled }),
  setAppLockPin: (pin: string, currentPin?: string) =>
    invoke<EnterpriseSettings>("set_app_lock_pin_cmd", {
      pin,
      currentPin: currentPin ?? null,
    }),
  verifyAppLockPin: (pin: string) =>
    invoke<boolean>("verify_app_lock_pin_cmd", { pin }),
  setAppLocked: (locked: boolean) =>
    invoke<boolean>("set_app_locked_cmd", { locked }),

  getRecentLogs: () => invoke<string[]>("get_recent_logs"),
  clearRecentLogs: () => invoke<void>("clear_recent_logs"),

  checkAppUpdate: (ignoreSkipped: boolean) =>
    invoke<UpdateCheckOutcome>("check_app_update", { ignoreSkipped }),
  skipUpdateVersion: (version: string) =>
    invoke<void>("skip_update_version", { version }),
  downloadAppUpdate: (
    assetName: string,
    assetUrl: string,
    expectedSize: number,
    expectedSha256: string,
  ) =>
    invoke<string>("download_app_update", {
      assetName,
      assetUrl,
      expectedSize,
      expectedSha256,
    }),
  applyStagedUpdateAndRestart: () =>
    invoke<boolean>("apply_staged_update_and_restart"),
  confirmCloseWindow: (action: "tray" | "exit", remember: boolean) =>
    invoke<void>("confirm_close_window", { action, remember }),
  revealMainWindow: () => invoke<void>("reveal_main_window"),
  getStorageStats: () => invoke<StorageStats>("get_storage_stats"),
  optimizeLocalStorage: (clearLogs: boolean, clearUpdateCache: boolean) =>
    invoke<StorageOptimizeOutcome>("optimize_local_storage", {
      clearLogs,
      clearUpdateCache,
    }),
  openDataDirectory: () => invoke<void>("open_data_directory"),
  trimAppMemoryNow: () => invoke<void>("trim_app_memory_now"),
  parseLocalEmlFile: (path: string) =>
    invoke<MailMessageDetail>("parse_local_eml_file", { path }),
  takePendingLaunchEml: () =>
    invoke<MailMessageDetail | null>("take_pending_launch_eml"),
  triggerWin11SnapLayouts: () =>
    invoke<void>("trigger_win11_snap_layouts_cmd"),
  startWindowDrag: () => invoke<void>("start_window_drag_cmd"),
  startWindowResize: (direction: string) =>
    invoke<void>("start_window_resize_cmd", { direction }),
  readClipboardText: () => invoke<string>("read_clipboard_text_cmd"),
  writeClipboardText: (text: string, sensitive: boolean = false) =>
    invoke<void>("write_clipboard_text_cmd", { text, sensitive }),
  getTrayMenuState: () =>
    invoke<import("./types").TrayMenuStatePayload>("get_tray_menu_state_cmd"),
  syncTrayMenuHeight: (logicalHeight: number) =>
    invoke<void>("sync_tray_menu_height_cmd", { logicalHeight }),
  trayMenuAction: (action: import("./types").TrayMenuAction) =>
    invoke<import("./types").TrayMenuStatePayload>("tray_menu_action_cmd", {
      action,
    }),

  // 插件中心与插件市场
  getPluginWorkspace: () =>
    invoke<import("./types").PluginWorkspaceSnapshot>("get_plugin_workspace_cmd"),
  installMarketplacePlugin: (pluginId: string) =>
    invoke<import("./types").PluginWorkspaceSnapshot>(
      "install_marketplace_plugin_cmd",
      { pluginId },
    ),
  toggleInstalledPlugin: (pluginId: string, enabled: boolean) =>
    invoke<import("./types").PluginWorkspaceSnapshot>(
      "toggle_installed_plugin_cmd",
      { pluginId, enabled },
    ),
  savePluginSettings: (pluginId: string, settings: Record<string, unknown>) =>
    invoke<import("./types").PluginWorkspaceSnapshot>(
      "save_plugin_settings_cmd",
      { pluginId, settings },
    ),
  uninstallPlugin: (pluginId: string) =>
    invoke<import("./types").PluginWorkspaceSnapshot>("uninstall_plugin_cmd", {
      pluginId,
    }),
  importLocalPlugin: (path: string) =>
    invoke<[string, import("./types").PluginWorkspaceSnapshot]>(
      "import_local_plugin_cmd",
      { path },
    ),
  exportPluginStarterTemplate: (targetPath: string) =>
    invoke<void>("export_plugin_starter_template_cmd", { targetPath }),
  addPluginRegistrySource: (name: string, url: string) =>
    invoke<import("./types").PluginWorkspaceSnapshot>(
      "add_plugin_registry_source_cmd",
      { name, url },
    ),
  removePluginRegistrySource: (sourceId: string) =>
    invoke<import("./types").PluginWorkspaceSnapshot>(
      "remove_plugin_registry_source_cmd",
      { sourceId },
    ),
  refreshPluginRegistries: () =>
    invoke<import("./types").PluginWorkspaceSnapshot>(
      "refresh_plugin_registries_cmd",
    ),
  rescanMessagesWithPlugins: () =>
    invoke<number>("rescan_messages_with_plugins_cmd"),
  recordPluginRun: (pluginId: string) =>
    invoke<void>("record_plugin_run_cmd", { pluginId }),
  openPluginsDirectory: (exports: boolean = false) =>
    invoke<void>("open_plugins_directory_cmd", { exports }),

  // iCloud 隐藏邮件别名 (HME) 旗舰工作台插件
  getICloudHmeWorkspace: () =>
    invoke<import("./types").ICloudHmeWorkspaceSnapshot>(
      "get_icloud_hme_workspace_cmd",
    ),
  loginICloudHmeWebview: (
    name: string,
    host: string,
    targetAccountId: string | null = null,
  ) =>
    invoke<import("./types").ICloudHmeUpsertOutcome>(
      "login_icloud_hme_webview_cmd",
      { name, host, targetAccountId },
    ),
  upsertICloudHmeCookie: (
    name: string,
    cookieInput: string,
    host: string,
    targetAccountId: string | null = null,
  ) =>
    invoke<import("./types").ICloudHmeUpsertOutcome>(
      "upsert_icloud_hme_cookie_cmd",
      { name, cookieInput, host, targetAccountId },
    ),
  validateICloudHmeAccount: (accountId: string) =>
    invoke<import("./types").ICloudHmeWorkspaceSnapshot>(
      "validate_icloud_hme_account_cmd",
      { accountId },
    ),
  syncAllICloudHmeAliases: () =>
    invoke<import("./types").ICloudHmeWorkspaceSnapshot>(
      "sync_all_icloud_hme_aliases_cmd",
    ),
  renameICloudHmeAccount: (accountId: string, name: string) =>
    invoke<import("./types").ICloudHmeWorkspaceSnapshot>(
      "rename_icloud_hme_account_cmd",
      { accountId, name },
    ),
  updateICloudHmeForwardTo: (accountId: string, forwardToEmail: string) =>
    invoke<ICloudHmeWorkspaceSnapshot>("update_icloud_hme_forward_to_cmd", {
      accountId,
      forwardToEmail,
    }),
  removeICloudHmeAccount: (accountId: string) =>
    invoke<import("./types").ICloudHmeWorkspaceSnapshot>(
      "remove_icloud_hme_account_cmd",
      { accountId },
    ),
  createICloudHmeAliasesBatch: (
    accountIds: string[],
    countPerAccount: number,
    labelPrefix: string,
    intervalMs: number = 2500,
  ) =>
    invoke<import("./types").ICloudHmeBatchCreateOutcome>(
      "create_icloud_hme_aliases_batch_cmd",
      { accountIds, countPerAccount, labelPrefix, intervalMs },
    ),
  toggleICloudHmeAliasActive: (
    accountId: string,
    anonymousId: string,
    email: string,
    active: boolean,
  ) =>
    invoke<import("./types").ICloudHmeWorkspaceSnapshot>(
      "toggle_icloud_hme_alias_active_cmd",
      { accountId, anonymousId, email, active },
    ),
  deleteICloudHmeAlias: (
    accountId: string,
    anonymousId: string,
    email: string,
  ) =>
    invoke<import("./types").ICloudHmeWorkspaceSnapshot>(
      "delete_icloud_hme_alias_cmd",
      { accountId, anonymousId, email },
    ),
  refreshICloudHmeMails: (accountId: string | null = null) =>
    invoke<[number, import("./types").ICloudHmeWorkspaceSnapshot]>(
      "refresh_icloud_hme_mails_cmd",
      { accountId },
    ),
  listICloudHmeAliasMessages: (aliasEmail: string, limit: number = 30) =>
    invoke<import("./types").ICloudHmeAliasMailItem[]>(
      "list_icloud_hme_alias_messages_cmd",
      { aliasEmail, limit },
    ),
  bindICloudHmeImapToMaildesk: (
    hmeAccountId: string,
    icloudEmail: string,
    appPassword: string,
  ) =>
    invoke<import("./types").ICloudHmeWorkspaceSnapshot>(
      "bind_icloud_hme_imap_to_maildesk_cmd",
      { hmeAccountId, icloudEmail, appPassword },
    ),
  exportICloudHmeAliasesFile: (
    destPath: string,
    format: "txt" | "csv" | "json",
    onlyActive: boolean,
    filterAccountId: string | null = null,
  ) =>
    invoke<number>("export_icloud_hme_aliases_file_cmd", {
      destPath,
      format,
      onlyActive,
      filterAccountId,
    }),
  configureICloudHmeScheduler: (
    config: import("./types").ICloudHmeSchedulerConfig,
  ) =>
    invoke<import("./types").ICloudHmeWorkspaceSnapshot>(
      "configure_icloud_hme_scheduler_cmd",
      { config },
    ),
  runICloudHmeSchedulerRoundNow: () =>
    invoke<import("./types").ICloudHmeBatchCreateOutcome>(
      "run_icloud_hme_scheduler_round_now_cmd",
    ),

  // Cloudflare 域名临时邮箱工作台插件
  getCfTempMailSnapshot: () =>
    invoke<CfTempMailWorkspaceSnapshot>("get_cf_temp_mail_snapshot_cmd"),
  saveCfTempMailConfig: (params: {
    workerUrl: string;
    defaultDomain: string;
    sitePassword: string;
    adminPassword: string;
    enablePrefix: boolean;
    defaultPrefix: string;
    proxyId: number | null;
    probeRemote: boolean;
  }) =>
    invoke<CfTempMailWorkspaceSnapshot>("save_cf_temp_mail_config_cmd", params),
  batchCreateCfTempMail: (params: {
    count: number;
    domain: string;
    namePrefix: string;
    note: string;
  }) =>
    invoke<CfTempMailBatchCreateOutcome>(
      "batch_create_cf_temp_mail_cmd",
      params,
    ),
  importCfTempMailJwt: (rawText: string, note: string) =>
    invoke<CfTempMailBatchCreateOutcome>("import_cf_temp_mail_jwt_cmd", {
      rawText,
      note,
    }),
  syncCfTempMailInbox: (addressId?: string | null) =>
    invoke<number>("sync_cf_temp_mail_inbox_cmd", {
      addressId: addressId ?? null,
    }),
  deleteCfTempMailAddress: (addressId: string) =>
    invoke<CfTempMailWorkspaceSnapshot>("delete_cf_temp_mail_address_cmd", {
      addressId,
    }),
  exportCfTempMailCredentials: (addressIds?: string[] | null) =>
    invoke<Record<string, string>>("export_cf_temp_mail_credentials_cmd", {
      addressIds: addressIds ?? null,
    }),
};
