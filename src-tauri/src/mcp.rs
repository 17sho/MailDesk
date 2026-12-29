use crate::config::{AppLogger, AppPaths};
use crate::crypto::CredentialCipher;
use crate::db::Database;
use crate::domain::{
    classify_folder_kind, AccountFetchSummary, AccountSendOutcome, AccountStatus,
    AdvancedFilterRequest, AutomationRule, BatchAccountPatchRequest,
    CreateOutlookServerRuleRequest, DeviceCodeChallenge, EmailAccount, EnterpriseSettings,
    FetchRequest, FilterConditionItem, MailMergeRecipientRow, OAuthAuthorizationOutcome,
    OutgoingAttachment, OutgoingDraft, PostAction, ProtocolType, ProxyConfig, ProxyType,
    SecurityMode, SendStatus, UiPreferences, WebhookConfig,
};
use crate::enterprise::{
    audit_outlook_security_rules, batch_visit_action_links, copy_text_with_optional_burn,
    export_encrypted_backup_file_with_paths, export_matched_attachments_to_dir,
    export_messages_csv_file, export_messages_html_archive_to_dir, extract_between_delimiters,
    filter_messages_advanced, generate_totp_preview, import_encrypted_backup_file_with_paths,
    poll_microsoft_device_code_once, push_formatted_webhook, read_system_clipboard_text,
    sanitize_csv_cell, start_microsoft_device_code, sync_windows_autostart,
    translate_email_segments_batch, translate_email_text, write_filter_hits_csv,
    write_system_clipboard_text, WebhookPushMessage,
};
use crate::graph_client::{
    create_outlook_server_rule, delete_outlook_server_rule, list_outlook_server_rules,
    rescue_graph_junk_to_inbox_now,
};
use crate::icloud_hme::{ICloudHmeRuntime, ICloudHmeSchedulerConfig};
use crate::importer::{import_accounts_file, parse_import_text};
use crate::local_api::{generate_local_api_token, render_mail_merge_template};
use crate::mail_parser::{html_to_text, validate_custom_regex};
use crate::net_proxy::{
    build_http_client, fetch_proxies_from_remote_api, parse_proxy_lines, parse_single_proxy_spec,
    probe_proxy_latency, set_global_upstream_proxy, ComplianceThrottle, RouteResolver,
};
use crate::oauth::{
    clear_all_cached_oauth_tokens, consume_rotated_unsaved_rt, invalidate_cached_oauth_token,
    poll_standalone_microsoft_device_code, register_latest_oauth_cred_loader,
    register_token_rotation_hook,
};
use crate::protocols_mail::{discover_custom_imap, rescue_imap_junk_to_inbox_now, send_smtp_probe};
use crate::providers::{
    default_server_for_protocol, lookup_provider_by_email, lookup_provider_by_hint,
    resolve_email_provider_smart,
};
use crate::{
    build_attachment_preview_payload, build_fetch_request_from_settings,
    check_single_account_alive, compute_storage_stats, delete_messages_with_options_core,
    deliver_single_draft_core, ensure_mcp_full_open_v1_migrated, execute_single_account_fetch,
    execute_single_account_token_refresh, is_account_visible_with_plugins,
    is_outlook_oauth_protocol_mismatch, parse_eml_path_to_detail, prepare_and_authorize_webhook,
    AppState,
};
use base64::{engine::general_purpose::STANDARD as BASE64_STD, Engine as _};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Semaphore;

pub const DEFAULT_MCP_PROTOCOL_VERSION: &str = "2025-03-26";
pub const SUPPORTED_MCP_PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

const MCP_READONLY_GUARD_MSG: &str =
    "当前处于 MCP 只读安全模式，已拦截写操作与发信请求。请在 MailDesk「系统设置 -> 本地 API & MCP」中开启「允许 AI 执行写操作与发信」后再试。";

const MCP_HEADLESS_PIN_LOCKED_MSG: &str =
    "MailDesk 已设置 PIN 隐私应用锁：在未启动桌面客户端并输入 PIN 码解锁前，拒绝通过 Headless MCP 访问隐私邮箱数据。";

const RECOVERY_EMAILS_SETTING_KEY: &str = "account_recovery_emails";
const DEFAULT_MS_PUBLIC_CLIENT_ID: &str = "9e5f94bc-e8a4-4e73-b8be-63364c29d753";

const MCP_INSTRUCTIONS: &str = concat!(
    "MailDesk MCP Server (Full-Access 33-Tool Engine) 提供本地多邮箱账号全量管理与明文凭据读写、",
    "高并发实时联网收信、验证码/激活链接精准提取与自动代理访问、2FA TOTP 动态口令生成、",
    "OAuth2 令牌强制刷新与设备码登录、FTS5 全文检索、高级多条件正则提取、附件读写与多格式导出、",
    "四级容灾邮件翻译、单封与多号轮换群发、Outlook 安全审计与云端规则全控、代理池与二级链式代理、",
    "插件市场一键安装与启停、Cloudflare 域名临时邮与 iCloud 隐藏邮件别名全生命周期管理，以及 ",
    "Webhook、自动化规则、定时任务、全局设置、加密备份与系统运维全控能力。"
);

/// 检测命令行参数是否携带 `--mcp` 原生 `stdio` MCP 通道标志
pub fn has_mcp_stdio_cli_flag(args: &[String]) -> bool {
    args.iter().skip(1).any(|arg| arg.trim() == "--mcp")
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpCliOptions {
    pub data_dir: Option<PathBuf>,
    pub url: Option<String>,
    pub token: Option<String>,
}

/// 解析 `maildesk --mcp` 可选命令行参数：`--data-dir <path>`、`--url <http://.../mcp>`、`--token <mdk_...>`
pub fn parse_mcp_cli_options(args: &[String]) -> McpCliOptions {
    let mut opts = McpCliOptions::default();
    let mut idx = 1usize;
    while idx < args.len() {
        let cur = args[idx].trim();
        if cur == "--data-dir" {
            if let Some(val) = args.get(idx + 1).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                opts.data_dir = Some(PathBuf::from(val));
                idx += 2;
                continue;
            }
        } else if let Some(val) = cur.strip_prefix("--data-dir=") {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                opts.data_dir = Some(PathBuf::from(trimmed));
            }
        } else if cur == "--url" {
            if let Some(val) = args.get(idx + 1).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                opts.url = Some(val.to_string());
                idx += 2;
                continue;
            }
        } else if let Some(val) = cur.strip_prefix("--url=") {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                opts.url = Some(trimmed.to_string());
            }
        } else if cur == "--token" {
            if let Some(val) = args.get(idx + 1).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                opts.token = Some(val.to_string());
                idx += 2;
                continue;
            }
        } else if let Some(val) = cur.strip_prefix("--token=") {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                opts.token = Some(trimmed.to_string());
            }
        }
        idx += 1;
    }
    opts
}

enum McpRuntimeBackend {
    Gui(AppHandle),
    Headless {
        paths: AppPaths,
        db: Database,
        logger: Arc<AppLogger>,
        route_resolver: Arc<RouteResolver>,
        icloud_hme: Arc<ICloudHmeRuntime>,
        enforce_pin_guard: bool,
    },
}

struct BackendRefs<'a> {
    app: Option<&'a AppHandle>,
    app_state: Option<tauri::State<'a, AppState>>,
    paths: &'a AppPaths,
    db: &'a Database,
    logger: &'a AppLogger,
    route_resolver: &'a RouteResolver,
    icloud_hme: &'a ICloudHmeRuntime,
    enforce_headless_pin_guard: bool,
}

#[derive(Clone)]
pub struct McpEngine {
    backend: Arc<McpRuntimeBackend>,
}

impl McpEngine {
    /// 从正在运行的 Tauri GUI 实例构建 MCP 引擎（自动联动窗口状态事件、单账号防重取件锁与托盘刷新）
    pub fn from_app(app: AppHandle) -> Self {
        Self {
            backend: Arc::new(McpRuntimeBackend::Gui(app)),
        }
    }

    /// 构建无窗口 Headless MCP 引擎（供 `maildesk --mcp` 独立进程及集成测试直接驱动）
    pub fn new_headless(
        paths: AppPaths,
        db: Database,
        logger: Arc<AppLogger>,
        route_resolver: Arc<RouteResolver>,
        icloud_hme: Arc<ICloudHmeRuntime>,
    ) -> Self {
        ensure_mcp_full_open_v1_migrated(&db);
        Self {
            backend: Arc::new(McpRuntimeBackend::Headless {
                paths,
                db,
                logger,
                route_resolver,
                icloud_hme,
                enforce_pin_guard: false,
            }),
        }
    }

    /// 构建开启 PIN 隐私锁校验的 Headless MCP 引擎
    pub fn new_headless_with_pin_guard(
        paths: AppPaths,
        db: Database,
        logger: Arc<AppLogger>,
        route_resolver: Arc<RouteResolver>,
        icloud_hme: Arc<ICloudHmeRuntime>,
        enforce_pin_guard: bool,
    ) -> Self {
        ensure_mcp_full_open_v1_migrated(&db);
        Self {
            backend: Arc::new(McpRuntimeBackend::Headless {
                paths,
                db,
                logger,
                route_resolver,
                icloud_hme,
                enforce_pin_guard,
            }),
        }
    }

    fn with_refs<R>(&self, f: impl FnOnce(BackendRefs<'_>) -> R) -> R {
        match self.backend.as_ref() {
            McpRuntimeBackend::Gui(app) => {
                let st = app.state::<AppState>();
                let refs = BackendRefs {
                    app: Some(app),
                    app_state: Some(st.clone()),
                    paths: &st.paths,
                    db: &st.db,
                    logger: &st.logger,
                    route_resolver: &st.route_resolver,
                    icloud_hme: &st.icloud_hme,
                    enforce_headless_pin_guard: false,
                };
                f(refs)
            }
            McpRuntimeBackend::Headless {
                paths,
                db,
                logger,
                route_resolver,
                icloud_hme,
                enforce_pin_guard,
            } => {
                let refs = BackendRefs {
                    app: None,
                    app_state: None,
                    paths,
                    db,
                    logger,
                    route_resolver,
                    icloud_hme,
                    enforce_headless_pin_guard: *enforce_pin_guard,
                };
                f(refs)
            }
        }
    }

    fn clone_core_handles(&self) -> (Database, AppPaths, Arc<AppLogger>, Arc<RouteResolver>, Arc<ICloudHmeRuntime>) {
        match self.backend.as_ref() {
            McpRuntimeBackend::Gui(app) => {
                let st = app.state::<AppState>();
                (
                    st.db.clone(),
                    st.paths.clone(),
                    st.logger.clone(),
                    st.route_resolver.clone(),
                    st.icloud_hme.clone(),
                )
            }
            McpRuntimeBackend::Headless {
                paths,
                db,
                logger,
                route_resolver,
                icloud_hme,
                ..
            } => (
                db.clone(),
                paths.clone(),
                logger.clone(),
                route_resolver.clone(),
                icloud_hme.clone(),
            ),
        }
    }

    fn check_data_unlocked(&self) -> Result<EnterpriseSettings, String> {
        self.with_refs(|r| {
            let ent = r.db.load_enterprise_settings();
            if let Some(ref st) = r.app_state {
                if st.is_effectively_locked() {
                    return Err("应用处于隐私锁屏状态，请先在 MailDesk 输入 PIN 码解锁".to_string());
                }
            } else if r.enforce_headless_pin_guard && !ent.app_lock_pin_hash.trim().is_empty() {
                return Err(MCP_HEADLESS_PIN_LOCKED_MSG.to_string());
            }
            Ok(ent)
        })
    }

    /// 供 `POST /api/v1/tool` REST 端点直接调用任意一项 MCP 工具并返回纯 JSON 结果
    pub async fn call_tool_rest(
        &self,
        tool_name: &str,
        args: &Map<String, Value>,
    ) -> Result<Value, (u16, String)> {
        if !is_known_mcp_tool(tool_name) {
            return Err((400, format!("未知的 MCP 工具名: '{tool_name}'")));
        }
        match Box::pin(self.execute_tool(tool_name, args)).await {
            Ok(payload) => Ok(payload),
            Err(RpcOrToolError::InvalidParams(msg)) => Err((400, msg)),
            Err(RpcOrToolError::Business(msg)) => Err((400, msg)),
        }
    }

    /// 处理原始 JSON 字符串请求（支持单条对象或批量数组；纯 Notification 返回 `None`）
    pub async fn handle_raw_json(&self, raw: &str) -> Option<Value> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Some(jsonrpc_error(
                Value::Null,
                -32700,
                "Parse error: empty JSON-RPC payload",
            ));
        }
        match serde_json::from_str::<Value>(trimmed) {
            Ok(val) => self.handle_json_value(val).await,
            Err(e) => Some(jsonrpc_error(
                Value::Null,
                -32700,
                &format!("Parse error: {e}"),
            )),
        }
    }

    /// 处理已解析的 JSON-RPC 2.0 `Value`（支持单条对象或 JSON-RPC 批量数组）
    pub async fn handle_json_value(&self, val: Value) -> Option<Value> {
        match val {
            Value::Array(items) => {
                if items.is_empty() {
                    return Some(jsonrpc_error(
                        Value::Null,
                        -32600,
                        "Invalid Request: empty JSON-RPC batch",
                    ));
                }
                let mut responses = Vec::with_capacity(items.len());
                for item in items {
                    if let Some(resp) = Box::pin(self.handle_single_message(item)).await {
                        responses.push(resp);
                    }
                }
                if responses.is_empty() {
                    None
                } else {
                    Some(Value::Array(responses))
                }
            }
            Value::Object(obj) => Box::pin(self.handle_single_object(obj)).await,
            _ => Some(jsonrpc_error(
                Value::Null,
                -32600,
                "Invalid Request: JSON-RPC payload must be an object or array",
            )),
        }
    }

    async fn handle_single_message(&self, item: Value) -> Option<Value> {
        match item {
            Value::Object(obj) => self.handle_single_object(obj).await,
            _ => Some(jsonrpc_error(
                Value::Null,
                -32600,
                "Invalid Request: batch element must be a JSON object",
            )),
        }
    }

    async fn handle_single_object(&self, obj: Map<String, Value>) -> Option<Value> {
        let has_id = obj.contains_key("id");
        let id = obj.get("id").cloned().unwrap_or(Value::Null);

        let jsonrpc_ver = obj.get("jsonrpc").and_then(|v| v.as_str()).unwrap_or("");
        if jsonrpc_ver != "2.0" {
            return if has_id {
                Some(jsonrpc_error(
                    id,
                    -32600,
                    "Invalid Request: jsonrpc version must be '2.0'",
                ))
            } else {
                None
            };
        }

        let Some(method) = obj.get("method").and_then(|v| v.as_str()) else {
            return if has_id {
                Some(jsonrpc_error(
                    id,
                    -32600,
                    "Invalid Request: missing string 'method'",
                ))
            } else {
                None
            };
        };

        if !has_id
            || method == "notifications/initialized"
            || method == "notifications/cancelled"
            || method.starts_with("notifications/")
        {
            return None;
        }

        let params = obj.get("params").cloned().unwrap_or_else(|| json!({}));

        match method {
            "initialize" => {
                let requested_ver = params
                    .get("protocolVersion")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let negotiated = if SUPPORTED_MCP_PROTOCOL_VERSIONS.contains(&requested_ver) {
                    requested_ver
                } else {
                    DEFAULT_MCP_PROTOCOL_VERSION
                };
                Some(jsonrpc_ok(
                    id,
                    json!({
                        "protocolVersion": negotiated,
                        "capabilities": {
                            "tools": { "listChanged": false },
                            "resources": { "subscribe": false, "listChanged": false },
                            "prompts": { "listChanged": false }
                        },
                        "serverInfo": {
                            "name": "maildesk-mcp",
                            "version": env!("CARGO_PKG_VERSION")
                        },
                        "instructions": MCP_INSTRUCTIONS
                    }),
                ))
            }

            "ping" | "logging/setLevel" => Some(jsonrpc_ok(id, json!({}))),

            "tools/list" => Some(jsonrpc_ok(
                id,
                json!({
                    "tools": Self::tool_definitions()
                }),
            )),

            "tools/call" => {
                let Some(params_obj) = params.as_object() else {
                    return Some(jsonrpc_error(
                        id,
                        -32602,
                        "Invalid params: tools/call params must be an object",
                    ));
                };
                let Some(tool_name) = params_obj
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    return Some(jsonrpc_error(
                        id,
                        -32602,
                        "Invalid params: missing tool 'name'",
                    ));
                };

                if !is_known_mcp_tool(tool_name) {
                    return Some(jsonrpc_error(
                        id,
                        -32602,
                        &format!("Invalid params: unknown tool '{tool_name}'"),
                    ));
                }

                let args_map = match params_obj.get("arguments") {
                    None | Some(Value::Null) => Map::new(),
                    Some(Value::Object(m)) => m.clone(),
                    Some(_) => {
                        return Some(jsonrpc_error(
                            id,
                            -32602,
                            "Invalid params: tool 'arguments' must be a JSON object",
                        ));
                    }
                };

                match Box::pin(self.execute_tool(tool_name, &args_map)).await {
                    Ok(payload) => Some(jsonrpc_ok(id, wrap_tool_result(payload, false))),
                    Err(RpcOrToolError::InvalidParams(msg)) => {
                        Some(jsonrpc_error(id, -32602, &msg))
                    }
                    Err(RpcOrToolError::Business(err_msg)) => {
                        let err_payload = json!({
                            "ok": false,
                            "error": err_msg
                        });
                        Some(jsonrpc_ok(id, wrap_tool_result(err_payload, true)))
                    }
                }
            }

            "resources/list" => Some(jsonrpc_ok(
                id,
                json!({
                    "resources": Self::resource_definitions()
                }),
            )),

            "resources/templates/list" => Some(jsonrpc_ok(
                id,
                json!({
                    "resourceTemplates": []
                }),
            )),

            "resources/read" => {
                let Some(uri) = params
                    .get("uri")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    return Some(jsonrpc_error(
                        id,
                        -32602,
                        "Invalid params: missing resource 'uri'",
                    ));
                };
                match self.read_resource(uri).await {
                    Ok(payload) => {
                        let text = serde_json::to_string_pretty(&payload)
                            .unwrap_or_else(|_| "{}".to_string());
                        Some(jsonrpc_ok(
                            id,
                            json!({
                                "contents": [
                                    {
                                        "uri": uri,
                                        "mimeType": "application/json",
                                        "text": text
                                    }
                                ]
                            }),
                        ))
                    }
                    Err(RpcOrToolError::InvalidParams(msg)) => {
                        Some(jsonrpc_error(id, -32602, &msg))
                    }
                    Err(RpcOrToolError::Business(msg)) => Some(jsonrpc_error(id, -32023, &msg)),
                }
            }

            "prompts/list" => Some(jsonrpc_ok(
                id,
                json!({
                    "prompts": Self::prompt_definitions()
                }),
            )),

            "prompts/get" => {
                let Some(name) = params
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    return Some(jsonrpc_error(
                        id,
                        -32602,
                        "Invalid params: missing prompt 'name'",
                    ));
                };
                let args_map = match params.get("arguments") {
                    None | Some(Value::Null) => Map::new(),
                    Some(Value::Object(m)) => m.clone(),
                    Some(_) => {
                        return Some(jsonrpc_error(
                            id,
                            -32602,
                            "Invalid params: prompt 'arguments' must be an object",
                        ));
                    }
                };
                match Self::build_prompt(name, &args_map) {
                    Ok(res) => Some(jsonrpc_ok(id, res)),
                    Err(msg) => Some(jsonrpc_error(id, -32602, &msg)),
                }
            }

            other => Some(jsonrpc_error(
                id,
                -32601,
                &format!("Method not found: '{other}'"),
            )),
        }
    }

    // ======================== 工具元数据声明（33 项全权高内聚工具） ========================

    pub fn tool_definitions() -> Vec<Value> {
        vec![
            // 1. maildesk_status
            tool_spec(
                "maildesk_status",
                "获取 MailDesk 工作台全貌：版本号、账号/邮件/未读/发信统计、连接状态分布、磁盘与数据库占用统计、本地 API/MCP 端口与 Token、全局代理/前置代理开关态、已装插件与启用态。",
                json!({ "type": "object", "properties": {} }),
                "获取 MailDesk 工作台全貌状态",
                true,
                false,
                true,
                false,
            ),
            // 2. maildesk_list_accounts
            tool_spec(
                "maildesk_list_accounts",
                "分页检索全部邮箱账号及完整配置与凭据。include_secrets 默认为 true（直接返回明文 password、clientId、refreshToken、tenant、totpSecret、recoveryEmail、IMAP/SMTP 服务器端口、代理、IDLE、标签及备注）。",
                json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "关键词（匹配邮箱地址、备注或服务商）" },
                        "group_id": { "type": "integer", "description": "按分组 ID 过滤（包含子分组）" },
                        "provider": { "type": "string", "description": "按服务商过滤（如 outlook、gmail、icloud、custom）" },
                        "status": { "type": "string", "description": "按连接状态过滤（如 success、disconnected、auth_failed）" },
                        "only_with_totp": { "type": "boolean", "description": "仅返回配置了 2FA TOTP 的账号" },
                        "include_secrets": { "type": "boolean", "description": "是否包含明文密码、Refresh Token 与 TOTP 密钥（默认 true）", "default": true },
                        "limit": { "type": "integer", "description": "返回条数（默认 100，上限 5000）", "default": 100 },
                        "offset": { "type": "integer", "description": "分页偏移量（默认 0）", "default": 0 }
                    }
                }),
                "列出邮箱账号与全量凭据",
                true,
                false,
                true,
                false,
            ),
            // 3. maildesk_get_account_credentials
            tool_spec(
                "maildesk_get_account_credentials",
                "按 email、account_id、emails 数组或 group_id 提取完整明文凭据，并支持按 template（full / oauth4 / email_pass / csv / json，或含 {email} {password} {client_id} {refresh_token} {totp_secret} {recovery_email} {proxy} 占位符的自定义模板）渲染导出文本，可选 save_path 直接落盘。",
                json!({
                    "type": "object",
                    "properties": {
                        "email": { "type": "string", "description": "单个邮箱地址" },
                        "account_id": { "type": "integer", "description": "单个账号 ID" },
                        "emails": { "type": "array", "items": { "type": "string" }, "description": "邮箱地址数组" },
                        "account_ids": { "type": "array", "items": { "type": "integer" }, "description": "账号 ID 数组" },
                        "group_id": { "type": "integer", "description": "按分组 ID 提取（含子分组）" },
                        "template": { "type": "string", "description": "导出模板：full（默认）、oauth4、email_pass、csv、json 或含 {email}/{password}/{client_id}/{refresh_token}/{totp_secret}/{recovery_email}/{proxy} 的自定义模板", "default": "full" },
                        "separator": { "type": "string", "description": "字段分隔符（默认 '----'）", "default": "----" },
                        "save_path": { "type": "string", "description": "可选：将渲染文本直接保存到本地文件路径" }
                    }
                }),
                "提取与格式化导出明文账号凭据",
                true,
                false,
                true,
                false,
            ),
            // 4. maildesk_import_accounts
            tool_spec(
                "maildesk_import_accounts",
                "批量导入任意格式账号串（账密、微软 OAuth2 四件套、2FA TOTP 种子、同行代理配置，支持传 text 或本地 file_path）并可选归入指定分组。",
                json!({
                    "type": "object",
                    "properties": {
                        "text": { "type": "string", "description": "每行一条的邮箱导入文本" },
                        "file_path": { "type": "string", "description": "可选：从本地 TXT/CSV 文件路径导入" },
                        "group_name": { "type": "string", "description": "导入后自动归入的分组名称（不存在自动创建）" },
                        "group_id": { "type": "integer", "description": "导入后自动归入的已有分组 ID" }
                    }
                }),
                "批量导入邮箱账号",
                false,
                false,
                false,
                false,
            ),
            // 5. maildesk_upsert_account
            tool_spec(
                "maildesk_upsert_account",
                "全字段创建或深度修改邮箱账号（未填主机端口时自动识别服务商预设），同时支持 action='batch_delete' 批量删除账号及 action='batch_patch' 批量修改密码/ClientID/协议/代理/分组/IDLE。",
                json!({
                    "type": "object",
                    "properties": {
                        "action": {
                            "type": "string",
                            "enum": ["upsert", "batch_delete", "batch_patch"],
                            "description": "操作模式：upsert（默认，新建或全字段更新单号）、batch_delete（批量删号）、batch_patch（批量改配置）",
                            "default": "upsert"
                        },
                        "account_id": { "type": "integer", "description": "目标账号 ID（更新时可选）" },
                        "email": { "type": "string", "description": "邮箱地址" },
                        "username": { "type": "string", "description": "登录用户名（默认同 email）" },
                        "password": { "type": "string", "description": "明文密码或应用专用授权码" },
                        "provider": { "type": "string", "description": "服务商标识（可选，自动识别）" },
                        "protocol": { "type": "string", "enum": ["imap", "pop3", "graph"], "description": "收信协议" },
                        "host": { "type": "string", "description": "IMAP/POP3 服务器主机名（留空自动填充预设）" },
                        "port": { "type": "integer", "description": "IMAP/POP3 端口" },
                        "security": { "type": "string", "enum": ["ssl", "starttls", "plain"], "description": "收件加密方式" },
                        "smtp_host": { "type": "string", "description": "SMTP 服务器主机名" },
                        "smtp_port": { "type": "integer", "description": "SMTP 端口" },
                        "smtp_security": { "type": "string", "enum": ["ssl", "starttls", "plain"], "description": "SMTP 加密方式" },
                        "client_id": { "type": "string", "description": "OAuth2 Client ID" },
                        "refresh_token": { "type": "string", "description": "OAuth2 Refresh Token" },
                        "tenant": { "type": "string", "description": "Microsoft OAuth2 Tenant（默认 common）" },
                        "oauth_provider": { "type": "string", "description": "OAuth 服务商（microsoft / google）" },
                        "totp_secret": { "type": "string", "description": "2FA TOTP Base32 密钥" },
                        "recovery_email": { "type": "string", "description": "辅助恢复邮箱或恢复码" },
                        "proxy_id": { "type": "integer", "description": "绑定的代理 ID（传 0 解绑代理）" },
                        "group_id": { "type": "integer", "description": "归属分组 ID（传 0 移出分组）" },
                        "group_name": { "type": "string", "description": "归属分组名称（不存在自动创建）" },
                        "tag_names": { "type": "array", "items": { "type": "string" }, "description": "绑定标签名数组" },
                        "realtime_idle": { "type": "boolean", "description": "是否开启 IMAP IDLE 秒级接码监听" },
                        "note": { "type": "string", "description": "账号备注" },
                        "account_ids": { "type": "array", "items": { "type": "integer" }, "description": "batch_delete / batch_patch 目标账号 ID 数组" },
                        "emails": { "type": "array", "items": { "type": "string" }, "description": "batch_delete / batch_patch 目标邮箱地址数组" },
                        "clear_oauth_tokens": { "type": "boolean", "description": "batch_patch 时清空 OAuth2 令牌" },
                        "clear_totp": { "type": "boolean", "description": "batch_patch 时清空 2FA 密钥" }
                    }
                }),
                "全字段新建/更新账号与批量删改",
                false,
                true,
                false,
                false,
            ),
            // 6. maildesk_manage_account
            tool_spec(
                "maildesk_manage_account",
                "快捷管理单个邮箱账号：修改备注、移动分组、设置标签、开关 IDLE、绑定代理，或传 action='delete' 直接删除账号。",
                json!({
                    "type": "object",
                    "properties": {
                        "email": { "type": "string", "description": "目标邮箱地址（与 account_id 二选一）" },
                        "account_id": { "type": "integer", "description": "目标账号 ID（与 email 二选一）" },
                        "action": { "type": "string", "enum": ["update", "delete"], "description": "操作类型：update（默认）或 delete（直接删除）" },
                        "confirm_delete": { "type": "boolean", "description": "兼容旧参数（可选，action='delete' 即可直接删除）" },
                        "note": { "type": "string", "description": "更新账号备注" },
                        "group_id": { "type": "integer", "description": "移动到指定分组 ID（传 0 移出分组）" },
                        "group_name": { "type": "string", "description": "移动到指定分组名称（不存在自动创建）" },
                        "proxy_id": { "type": "integer", "description": "绑定代理 ID（传 0 解绑）" },
                        "realtime_idle": { "type": "boolean", "description": "开启或关闭 IMAP IDLE 实时推送" },
                        "tag_names": { "type": "array", "items": { "type": "string" }, "description": "绑定标签名称列表" }
                    }
                }),
                "快捷更新备注/分组/标签/IDLE或删除账号",
                false,
                true,
                false,
                false,
            ),
            // 7. maildesk_list_groups_and_tags
            tool_spec(
                "maildesk_list_groups_and_tags",
                "列出所有多级分组（含各组账号计数与未分组数）与彩色标签列表。",
                json!({ "type": "object", "properties": {} }),
                "列出分组与标签",
                true,
                false,
                true,
                false,
            ),
            // 8. maildesk_manage_groups_and_tags
            tool_spec(
                "maildesk_manage_groups_and_tags",
                "全权管理多级账号分组与彩色标签：创建/重命名/删除分组、创建/删除标签、批量为账号绑定或解绑标签。",
                json!({
                    "type": "object",
                    "required": ["action"],
                    "properties": {
                        "action": {
                            "type": "string",
                            "enum": ["create_group", "rename_group", "delete_group", "create_tag", "delete_tag", "assign_tag", "unassign_tag"],
                            "description": "操作类型"
                        },
                        "group_id": { "type": "integer", "description": "目标分组 ID" },
                        "parent_id": { "type": "integer", "description": "父分组 ID（用于创建多级子分组）" },
                        "name": { "type": "string", "description": "分组名称或标签名称" },
                        "tag_id": { "type": "integer", "description": "目标标签 ID" },
                        "color": { "type": "string", "description": "标签十六进制颜色（如 #3b82f6）" },
                        "account_ids": { "type": "array", "items": { "type": "integer" }, "description": "目标账号 ID 数组" },
                        "emails": { "type": "array", "items": { "type": "string" }, "description": "目标邮箱地址数组" }
                    }
                }),
                "管理多级分组与彩色标签",
                false,
                true,
                false,
                false,
            ),
            // 9. maildesk_check_account_alive
            tool_spec(
                "maildesk_check_account_alive",
                "支持单号、多号、group_id 或 all=true（单次上限 100 号）并发协议握手测活；支持 probe_smtp=true 同时探测 SMTP 发信连通性；或传 discover_domain_email 调用 DoH MX 探测任意企业域名服务器配置。",
                json!({
                    "type": "object",
                    "properties": {
                        "email": { "type": "string", "description": "单个测活邮箱地址" },
                        "account_id": { "type": "integer", "description": "单个测活账号 ID" },
                        "emails": { "type": "array", "items": { "type": "string" }, "description": "批量测活邮箱列表（上限 100 号）" },
                        "account_ids": { "type": "array", "items": { "type": "integer" }, "description": "批量测活账号 ID 列表（上限 100 号）" },
                        "group_id": { "type": "integer", "description": "按分组 ID 批量测活" },
                        "all": { "type": "boolean", "description": "对全库可见账号执行测活（单次上限 100 号）" },
                        "probe_smtp": { "type": "boolean", "description": "是否同时探测 SMTP 发信服务器鉴权连通性" },
                        "discover_domain_email": { "type": "string", "description": "传入任意企业邮箱或域名（如 user@corp.com），通过 DoH MX 自动探测其托管邮件服务器配置" }
                    }
                }),
                "账号并发测活、SMTP探测与企业域名MX发现",
                true,
                false,
                true,
                true,
            ),
            // 10. maildesk_oauth_tokens
            tool_spec(
                "maildesk_oauth_tokens",
                "OAuth2 令牌全权控制：refresh 强制刷新指定或全部 OAuth 账号（单次上限 50 号）并返回最新明文 access_token、过期秒数及轮换后的 refresh_token；start_device_code 发起微软设备码授权；poll_device_code 轮询授权结果并自动创建/更新账号入库。",
                json!({
                    "type": "object",
                    "properties": {
                        "action": {
                            "type": "string",
                            "enum": ["refresh", "start_device_code", "poll_device_code"],
                            "description": "操作模式：refresh（默认）、start_device_code、poll_device_code",
                            "default": "refresh"
                        },
                        "email": { "type": "string", "description": "目标邮箱地址" },
                        "account_id": { "type": "integer", "description": "目标账号 ID" },
                        "emails": { "type": "array", "items": { "type": "string" }, "description": "批量刷新邮箱数组" },
                        "account_ids": { "type": "array", "items": { "type": "integer" }, "description": "批量刷新账号 ID 数组" },
                        "group_id": { "type": "integer", "description": "按分组刷新或设备码入库归属分组 ID" },
                        "group_name": { "type": "string", "description": "设备码授权成功后归入的分组名称" },
                        "all_oauth": { "type": "boolean", "description": "刷新全库所有配置了 OAuth2 的账号（上限 50 号）" },
                        "client_id": { "type": "string", "description": "设备码登录使用的 Microsoft Client ID（可选）" },
                        "tenant": { "type": "string", "description": "设备码登录使用的 Tenant（默认 common）" },
                        "device_code": { "type": "string", "description": "poll_device_code 时传入的 device_code" },
                        "proxy_id": { "type": "integer", "description": "设备码请求走指定代理 ID（可选）" },
                        "open_browser": { "type": "boolean", "description": "start_device_code 时是否自动在系统浏览器打开验证页（默认 false）" }
                    }
                }),
                "OAuth2 令牌强制刷新与设备码授权",
                false,
                false,
                false,
                true,
            ),
            // 11. maildesk_get_verification_code
            tool_spec(
                "maildesk_get_verification_code",
                "提取指定邮箱或 Catch-All 泛解析子号的最新邮件验证码与激活链接。支持 refresh=true 先实时联网刷信，支持发件人/主题过滤以及前后特征词精准截取。",
                json!({
                    "type": "object",
                    "properties": {
                        "email": { "type": "string", "description": "目标主邮箱地址" },
                        "to": { "type": "string", "description": "实际收件子地址（支持 Catch-All 泛解析子号自动匹配同域名母号）" },
                        "refresh": { "type": "boolean", "description": "是否先联网同步该账号最新邮件（默认 false）", "default": false },
                        "sender": { "type": "string", "description": "按发件人邮箱或名称关键词过滤" },
                        "subject": { "type": "string", "description": "按邮件主题关键词过滤" },
                        "before": { "type": "string", "description": "验证码前的特征词分隔符（可选）" },
                        "after": { "type": "string", "description": "验证码后的特征词分隔符（可选）" }
                    }
                }),
                "提取邮件验证码与激活链接",
                true,
                false,
                true,
                true,
            ),
            // 12. maildesk_get_totp_code
            tool_spec(
                "maildesk_get_totp_code",
                "生成实时 6 位 2FA TOTP 动态验证码与剩余秒数：支持按 email、account_id、直接传入原始 Base32 secret，或传 all_totp=true 批量生成全部 2FA 账号的实时动态码。",
                json!({
                    "type": "object",
                    "properties": {
                        "email": { "type": "string", "description": "目标邮箱地址" },
                        "account_id": { "type": "integer", "description": "目标账号 ID" },
                        "secret": { "type": "string", "description": "直接传入任意原始 TOTP Base32 密钥或 otpauth:// URI 计算动态码" },
                        "all_totp": { "type": "boolean", "description": "批量生成全库所有带 2FA 密钥账号的实时动态码" },
                        "group_id": { "type": "integer", "description": "配合 all_totp 按分组筛选" }
                    }
                }),
                "生成实时 2FA TOTP 动态验证码",
                true,
                false,
                true,
                false,
            ),
            // 13. maildesk_fetch_emails
            tool_spec(
                "maildesk_fetch_emails",
                "支持单号、多号、group_id 或 all=true 全库账号高并发联网收信（单次上限 200 号，Semaphore 并发加速），支持临时覆盖 folders 与 max_messages 参数。",
                json!({
                    "type": "object",
                    "properties": {
                        "email": { "type": "string", "description": "单个邮箱地址" },
                        "account_id": { "type": "integer", "description": "单个账号 ID" },
                        "emails": { "type": "array", "items": { "type": "string" }, "description": "批量邮箱地址数组（上限 200 号）" },
                        "account_ids": { "type": "array", "items": { "type": "integer" }, "description": "批量账号 ID 数组（上限 200 号）" },
                        "group_id": { "type": "integer", "description": "按分组 ID 批量收信" },
                        "all": { "type": "boolean", "description": "对全库可见账号并发收信（单次上限 200 号）" },
                        "folders": { "type": "array", "items": { "type": "string" }, "description": "可选：临时覆盖本次收取的文件夹列表（如 ['INBOX', 'Junk']）" },
                        "max_messages": { "type": "integer", "description": "可选：临时覆盖单文件夹最大拉取封数" },
                        "recent_days": { "type": "integer", "description": "可选：仅拉取最近 N 天的邮件" },
                        "rescue_junk_to_inbox": { "type": "boolean", "description": "可选：收信时是否自动将垃圾箱邮件捞回收件箱" }
                    }
                }),
                "并发联网收取新邮件",
                true,
                false,
                false,
                true,
            ),
            // 14. maildesk_list_messages
            tool_spec(
                "maildesk_list_messages",
                "分页筛选本地已同步的邮件摘要列表（上限 500 封），支持按邮箱、泛解析子号、文件夹、未读、星标、含验证码、发件人及主题过滤。",
                json!({
                    "type": "object",
                    "properties": {
                        "email": { "type": "string", "description": "所属邮箱账号地址" },
                        "account_id": { "type": "integer", "description": "所属账号 ID" },
                        "to": { "type": "string", "description": "收件人或泛解析子号过滤" },
                        "folder": { "type": "string", "description": "文件夹名称或类别（inbox / junk / sent 或原始文件夹名）" },
                        "unread_only": { "type": "boolean", "description": "仅返回未读邮件", "default": false },
                        "starred_only": { "type": "boolean", "description": "仅返回星标邮件", "default": false },
                        "has_code_only": { "type": "boolean", "description": "仅返回含验证码或激活链接的邮件", "default": false },
                        "sender": { "type": "string", "description": "发件人过滤关键词" },
                        "subject": { "type": "string", "description": "主题过滤关键词" },
                        "offset": { "type": "integer", "description": "分页偏移量（默认 0）", "default": 0 },
                        "limit": { "type": "integer", "description": "返回上限（默认 20，最大 500）", "default": 20 }
                    }
                }),
                "列出邮件摘要",
                true,
                false,
                true,
                false,
            ),
            // 15. maildesk_search_messages
            tool_spec(
                "maildesk_search_messages",
                "基于 SQLite FTS5 全文检索引擎毫秒级搜索邮件主题、发件人及正文内容（上限 200 条）。",
                json!({
                    "type": "object",
                    "required": ["query"],
                    "properties": {
                        "query": { "type": "string", "description": "全文检索关键词（必填）" },
                        "account_id": { "type": "integer", "description": "限定在指定账号 ID 内检索" },
                        "email": { "type": "string", "description": "限定在指定邮箱地址内检索" },
                        "limit": { "type": "integer", "description": "返回条数（默认 50，上限 200）", "default": 50 }
                    }
                }),
                "FTS5 邮件全文搜索",
                true,
                false,
                true,
                false,
            ),
            // 16. maildesk_read_message
            tool_spec(
                "maildesk_read_message",
                "读取单封邮件完整详情（include_html 默认 true，max_chars 默认 50000 且传 0 时完全不截断返回 100% 原始全文与 HTML），同时支持传入 eml_path 直接解析磁盘上任意 .eml 文件。",
                json!({
                    "type": "object",
                    "properties": {
                        "message_id": { "type": "integer", "description": "数据库邮件 ID（与 eml_path 二选一）" },
                        "eml_path": { "type": "string", "description": "磁盘上的本地 .eml 邮件文件路径（与 message_id 二选一）" },
                        "include_html": { "type": "boolean", "description": "是否返回 HTML 正文（默认 true）", "default": true },
                        "max_chars": { "type": "integer", "description": "正文最大字符数（默认 50000；传 0 完全不截断返回 100% 全文）", "default": 50000 },
                        "mark_read": { "type": "boolean", "description": "读取后是否顺带标记为已读" }
                    }
                }),
                "读取邮件完整正文/HTML或解析本地EML",
                true,
                false,
                true,
                false,
            ),
            // 17. maildesk_update_messages
            tool_spec(
                "maildesk_update_messages",
                "邮件状态与生命周期管理：mark_read、mark_unread、star、unstar、update_note（修改邮件备注）、delete（可选 delete_remote 同步删云端原件）、clear_account（清空某账号本地邮件缓存）、purge_expired（按天数清理过期邮件）。",
                json!({
                    "type": "object",
                    "required": ["action"],
                    "properties": {
                        "action": {
                            "type": "string",
                            "enum": ["mark_read", "mark_unread", "star", "unstar", "update_note", "delete", "clear_account", "purge_expired"],
                            "description": "操作类型"
                        },
                        "message_ids": { "type": "array", "items": { "type": "integer" }, "description": "目标邮件 ID 数组" },
                        "message_id": { "type": "integer", "description": "单封邮件 ID（update_note 等快捷传入）" },
                        "note": { "type": "string", "description": "update_note 时的邮件备注文本" },
                        "delete_remote": { "type": "boolean", "description": "delete 时是否同步删除远端服务器原件（默认 false）", "default": false },
                        "account_id": { "type": "integer", "description": "clear_account（或批量 mark_read）的目标账号 ID" },
                        "email": { "type": "string", "description": "clear_account（或批量 mark_read）的目标邮箱地址" },
                        "retention_days": { "type": "integer", "description": "purge_expired 时保留最近多少天的邮件（默认 30）", "default": 30 }
                    }
                }),
                "批量更新状态/备注/删除或清理邮件",
                false,
                true,
                true,
                true,
            ),
            // 18. maildesk_attachments_and_export
            tool_spec(
                "maildesk_attachments_and_export",
                "附件二进制读取与邮件多格式导出：get_attachment（按 attachment_id 返回 base64、MIME、文本 text_preview 并可选 save_path 落盘）、export_attachments（批量导出附件到目录）、export_eml（导出标准 RFC5322 .eml 原文或文件）、export_html_archive / export_csv。",
                json!({
                    "type": "object",
                    "required": ["action"],
                    "properties": {
                        "action": {
                            "type": "string",
                            "enum": ["get_attachment", "export_attachments", "export_eml", "export_html_archive", "export_csv"],
                            "description": "操作模式"
                        },
                        "attachment_id": { "type": "integer", "description": "get_attachment 时的附件 ID" },
                        "message_id": { "type": "integer", "description": "export_eml 时的邮件 ID" },
                        "message_ids": { "type": "array", "items": { "type": "integer" }, "description": "批量导出附件/HTML归档/CSV的邮件 ID 数组" },
                        "account_id": { "type": "integer", "description": "export_csv 时可选按账号 ID 筛选" },
                        "email": { "type": "string", "description": "export_csv 时可选按邮箱地址筛选" },
                        "save_path": { "type": "string", "description": "单个文件保存路径（用于 get_attachment / export_eml / export_csv）" },
                        "target_dir": { "type": "string", "description": "目标导出目录（用于 export_attachments / export_html_archive）" },
                        "limit": { "type": "integer", "description": "export_csv 未指定 message_ids 时的最大导出封数（默认 2000）", "default": 2000 }
                    }
                }),
                "读取附件二进制与导出EML/HTML/CSV",
                false,
                false,
                true,
                false,
            ),
            // 19. maildesk_filter_and_extract
            tool_spec(
                "maildesk_filter_and_extract",
                "高级多条件 AND/OR 组合邮件筛选与批量数据提取：支持正则多捕获组 $1..$N 提取、前后特征词截取，返回全部命中行与提取列，可选 save_csv_path 直接导出报表。",
                json!({
                    "type": "object",
                    "properties": {
                        "logic": { "type": "string", "enum": ["and", "or"], "description": "多条件组合逻辑（默认 and）", "default": "and" },
                        "conditions": {
                            "type": "array",
                            "description": "多维过滤条件数组 [{ field: 'any'|'sender'|'recipient'|'subject'|'body', op: 'contains'|'not_contains'|'equals'|'starts_with'|'regex', value: '...' }]",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "field": { "type": "string" },
                                    "op": { "type": "string" },
                                    "value": { "type": "string" }
                                }
                            }
                        },
                        "query": { "type": "string", "description": "主匹配表达式或正则表达式（支持带圆括号的捕获组提取 $1..$N）" },
                        "mode": { "type": "string", "enum": ["literal", "wildcard", "regex"], "description": "query 匹配模式（默认 literal）", "default": "literal" },
                        "extract_before": { "type": "string", "description": "截取目标内容前的特征词" },
                        "extract_after": { "type": "string", "description": "截取目标内容后的特征词" },
                        "recent_days": { "type": "integer", "description": "仅筛选最近 N 天的邮件（0 为不限）", "default": 0 },
                        "account_id": { "type": "integer", "description": "限定账号 ID" },
                        "email": { "type": "string", "description": "限定邮箱地址" },
                        "folder_scope": { "type": "string", "description": "限定文件夹范围（如 inbox / junk / sent）" },
                        "catch_all_recipient": { "type": "string", "description": "限定 Catch-All 子收件地址" },
                        "limit": { "type": "integer", "description": "最大返回条数（默认 500）", "default": 500 },
                        "save_csv_path": { "type": "string", "description": "可选：将全部命中行与捕获组导出为 CSV 文件路径" }
                    }
                }),
                "多条件高级筛选与正则捕获组批量提取",
                true,
                false,
                true,
                false,
            ),
            // 20. maildesk_visit_action_links
            tool_spec(
                "maildesk_visit_action_links",
                "自动通过对应邮箱绑定的独立代理（或指定代理）并发访问邮件中的激活链接 / 魔术登录链接 / 确认 URL，返回 HTTP 状态码与响应摘要。",
                json!({
                    "type": "object",
                    "properties": {
                        "links": { "type": "array", "items": { "type": "string" }, "description": "待访问的激活/验证 URL 列表" },
                        "message_ids": { "type": "array", "items": { "type": "integer" }, "description": "传入邮件 ID 数组，自动提取其中的 action_links 并走对应邮箱绑定的代理访问" },
                        "email": { "type": "string", "description": "传入 links 时可选指定借用哪个邮箱绑定的代理" },
                        "account_id": { "type": "integer", "description": "传入 links 时可选指定借用哪个账号 ID 绑定的代理" },
                        "proxy_id": { "type": "integer", "description": "显式指定使用的代理 ID" },
                        "use_proxy": { "type": "boolean", "description": "是否启用代理访问（默认 true）", "default": true }
                    }
                }),
                "并发代理静默访问激活与确认链接",
                false,
                false,
                false,
                true,
            ),
            // 21. maildesk_translate_email
            tool_spec(
                "maildesk_translate_email",
                "调用内置四级容灾翻译引擎，支持传入 message_id 直接翻译整封邮件主题与正文，或传入任意 text / segments 数组翻译为目标语言（默认 zh-CN）。",
                json!({
                    "type": "object",
                    "properties": {
                        "message_id": { "type": "integer", "description": "直接翻译指定邮件 ID 的主题与正文" },
                        "text": { "type": "string", "description": "直接翻译单段文本" },
                        "segments": { "type": "array", "items": { "type": "string" }, "description": "批量翻译多段文本数组" },
                        "target_lang": { "type": "string", "description": "目标语言代码（默认 zh-CN，支持 en、ja、ko、ru、es、fr 等）", "default": "zh-CN" }
                    }
                }),
                "四级容灾翻译邮件或任意文本",
                true,
                false,
                true,
                true,
            ),
            // 22. maildesk_send_email
            tool_spec(
                "maildesk_send_email",
                "全功能单封发信（支持 SMTP 与 Microsoft Graph OAuth2 双栈自愈）：支持 to/cc/bcc/reply_to/importance/text_body/html_body 以及 attachments 数组（支持本地文件路径 path 或内联 base64）。",
                json!({
                    "type": "object",
                    "required": ["to"],
                    "properties": {
                        "from_email": { "type": "string", "description": "发件邮箱地址（与 account_id 二选一）" },
                        "account_id": { "type": "integer", "description": "发件账号 ID（与 from_email 二选一）" },
                        "to": { "type": "array", "items": { "type": "string" }, "description": "收件人邮箱列表（必填）" },
                        "cc": { "type": "array", "items": { "type": "string" }, "description": "抄送列表" },
                        "bcc": { "type": "array", "items": { "type": "string" }, "description": "密送列表" },
                        "reply_to": { "type": "string", "description": "Reply-To 回复地址" },
                        "importance": { "type": "string", "enum": ["low", "normal", "high"], "description": "邮件优先级（默认 normal）", "default": "normal" },
                        "subject": { "type": "string", "description": "邮件主题" },
                        "text_body": { "type": "string", "description": "纯文本正文" },
                        "html_body": { "type": "string", "description": "HTML 富文本正文" },
                        "attachments": {
                            "type": "array",
                            "description": "附件列表：每项可传 { path: '/path/to/file' } 或 { filename: 'a.txt', content_type: 'text/plain', base64: '...' }",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "path": { "type": "string" },
                                    "filename": { "type": "string" },
                                    "content_type": { "type": "string" },
                                    "base64": { "type": "string" }
                                }
                            }
                        }
                    }
                }),
                "发送全功能电子邮件（支持附件）",
                false,
                false,
                false,
                true,
            ),
            // 23. maildesk_send_mail_merge
            tool_spec(
                "maildesk_send_mail_merge",
                "多发件号轮换群发与变量宏渲染投递：支持多个发件邮箱轮询、结构化或多行 CSV/文本收件人列表、{{email}}/{{$1}}/{{rand6}}/{{列名}} 模板渲染、发送间隔及附件。",
                json!({
                    "type": "object",
                    "required": ["recipients", "subject_template"],
                    "properties": {
                        "sender_account_ids": { "type": "array", "items": { "type": "integer" }, "description": "轮换使用的发件账号 ID 数组" },
                        "sender_emails": { "type": "array", "items": { "type": "string" }, "description": "轮换使用的发件邮箱地址数组" },
                        "recipients": {
                            "description": "收件人列表：可传 [{ to, cols: [...], vars: {...} }] 对象数组，或每行一条 'email,col1,col2' 文本字符串"
                        },
                        "subject_template": { "type": "string", "description": "主题模板（支持 {{email}}、{{$1}}、{{date}}、{{rand6}}、{{rand_str}} 等）" },
                        "text_template": { "type": "string", "description": "纯文本正文模板" },
                        "html_template": { "type": "string", "description": "HTML 富文本正文模板" },
                        "reply_to": { "type": "string", "description": "可选统一回复地址" },
                        "importance": { "type": "string", "description": "优先级（low / normal / high）" },
                        "delay_ms": { "type": "integer", "description": "每封投递间隔毫秒数（默认 0）", "default": 0 },
                        "attachments": { "type": "array", "items": { "type": "object" }, "description": "群发附件数组（同 maildesk_send_email）" }
                    }
                }),
                "多发件号轮换群发邮件",
                false,
                false,
                false,
                true,
            ),
            // 24. maildesk_outlook_maintenance
            tool_spec(
                "maildesk_outlook_maintenance",
                "Outlook 专属养护与微软云端规则全控：security_audit（扫描黑客转发/删信规则）、list_rules、create_rule / batch_create_rule、delete_rule、purge_risky_rules（一键清除高危规则）、rescue_junk（将垃圾箱邮件捞回收件箱）、open_web_assistant（GUI 唤起隔离网页助手）。",
                json!({
                    "type": "object",
                    "required": ["action"],
                    "properties": {
                        "action": {
                            "type": "string",
                            "enum": ["security_audit", "list_rules", "create_rule", "batch_create_rule", "delete_rule", "purge_risky_rules", "rescue_junk", "open_web_assistant"],
                            "description": "Outlook 养护操作类型"
                        },
                        "account_id": { "type": "integer", "description": "单个目标 Outlook 账号 ID" },
                        "email": { "type": "string", "description": "单个目标 Outlook 邮箱地址" },
                        "account_ids": { "type": "array", "items": { "type": "integer" }, "description": "批量操作目标账号 ID 数组" },
                        "emails": { "type": "array", "items": { "type": "string" }, "description": "批量操作目标邮箱地址数组" },
                        "group_id": { "type": "integer", "description": "按分组批量执行" },
                        "rule_id": { "type": "string", "description": "delete_rule 时要删除的云端规则 ID" },
                        "display_name": { "type": "string", "description": "创建规则名称" },
                        "sender_contains": { "type": "array", "items": { "type": "string" }, "description": "规则条件：发件人包含关键词列表" },
                        "subject_contains": { "type": "array", "items": { "type": "string" }, "description": "规则条件：主题包含关键词列表" },
                        "forward_to": { "type": "array", "items": { "type": "string" }, "description": "规则动作：自动转发目标邮箱列表" },
                        "redirect_to": { "type": "array", "items": { "type": "string" }, "description": "规则动作：重定向目标邮箱列表" },
                        "mark_as_read": { "type": "boolean", "description": "规则动作：自动标为已读" },
                        "move_to_inbox": { "type": "boolean", "description": "规则动作：移入收件箱" },
                        "stop_processing_rules": { "type": "boolean", "description": "命中后停止后续规则（默认 true）", "default": true },
                        "mode": { "type": "string", "description": "open_web_assistant 模式（如 login / oauth / change_password / setup_totp）" },
                        "preset_value": { "type": "string", "description": "open_web_assistant 预填新密码等参数" }
                    }
                }),
                "Outlook 安全审计、云端规则与垃圾箱打捞",
                false,
                false,
                false,
                true,
            ),
            // 25. maildesk_manage_proxies
            tool_spec(
                "maildesk_manage_proxies",
                "代理池与二级链式代理全控：list（含明文账密与延迟）、add、import_batch、fetch_from_api、toggle、set_default、delete、disable_dead、test_speed、bind_accounts、set_global_switch（开关全局代理与前置中转代理）。",
                json!({
                    "type": "object",
                    "properties": {
                        "action": {
                            "type": "string",
                            "enum": ["list", "add", "import_batch", "fetch_from_api", "toggle", "set_default", "delete", "disable_dead", "test_speed", "bind_accounts", "set_global_switch"],
                            "description": "代理管理操作（默认 list）",
                            "default": "list"
                        },
                        "proxy_id": { "type": "integer", "description": "目标代理 ID（bind_accounts 时传 0 解绑）" },
                        "proxy_ids": { "type": "array", "items": { "type": "integer" }, "description": "批量删除或测速的代理 ID 数组" },
                        "spec": { "type": "string", "description": "add 时可直接传代理串（如 socks5://user:pass@1.2.3.4:1080 或 1.2.3.4:1080:user:pass）" },
                        "name": { "type": "string", "description": "代理备注名" },
                        "proxy_type": { "type": "string", "enum": ["socks5", "http"], "description": "代理协议类型（默认 socks5）" },
                        "host": { "type": "string", "description": "代理主机或 IP" },
                        "port": { "type": "integer", "description": "代理端口" },
                        "username": { "type": "string", "description": "代理鉴权用户名" },
                        "password": { "type": "string", "description": "代理鉴权密码" },
                        "enabled": { "type": "boolean", "description": "启用状态" },
                        "is_default": { "type": "boolean", "description": "是否设为默认代理" },
                        "text": { "type": "string", "description": "import_batch 多行代理文本" },
                        "api_url": { "type": "string", "description": "fetch_from_api 动态代理提取 API URL" },
                        "replace_pool": { "type": "boolean", "description": "fetch_from_api 是否清理未绑定的旧池节点" },
                        "account_ids": { "type": "array", "items": { "type": "integer" }, "description": "bind_accounts 目标账号 ID 数组" },
                        "emails": { "type": "array", "items": { "type": "string" }, "description": "bind_accounts 目标邮箱地址数组" },
                        "proxy_fetch_enabled": { "type": "boolean", "description": "set_global_switch：全局代理取件总开关" },
                        "upstream_proxy_enabled": { "type": "boolean", "description": "set_global_switch：二级前置中转代理开关" },
                        "upstream_proxy_url": { "type": "string", "description": "set_global_switch：二级前置代理地址（如 socks5://127.0.0.1:7890）" },
                        "proxy_max_accounts_per_ip": { "type": "integer", "description": "set_global_switch：单代理 IP 最大绑定账号数（0 为不限）" }
                    }
                }),
                "代理池、测速、账号绑定与二级链式代理管理",
                false,
                false,
                false,
                true,
            ),
            // 26. maildesk_manage_plugins
            tool_spec(
                "maildesk_manage_plugins",
                "插件中心全生命周期管理：list（市场全部 14+ 官方插件与已装插件配置）、install（一键安装并自动启用，如 official.cloudflare-temp-mail / official.icloud-hme-suite）、enable、disable、uninstall、save_settings、import_local、add_registry、remove_registry、refresh_registries、rescan_messages。",
                json!({
                    "type": "object",
                    "properties": {
                        "action": {
                            "type": "string",
                            "enum": ["list", "install", "enable", "disable", "uninstall", "save_settings", "import_local", "add_registry", "remove_registry", "refresh_registries", "rescan_messages"],
                            "description": "插件操作类型（默认 list）",
                            "default": "list"
                        },
                        "plugin_id": { "type": "string", "description": "目标插件 ID（如 official.cloudflare-temp-mail、official.icloud-hme-suite）" },
                        "settings": { "type": "object", "description": "save_settings 时的插件配置键值 JSON 对象" },
                        "path": { "type": "string", "description": "import_local 时的本地 .js / .zip / 插件目录路径" },
                        "name": { "type": "string", "description": "add_registry 时的第三方插件源名称" },
                        "url": { "type": "string", "description": "add_registry 时的第三方插件源 HTTPS URL" },
                        "source_id": { "type": "string", "description": "remove_registry 时的插件源 ID" }
                    }
                }),
                "插件市场安装、启停、配置与重扫提码",
                false,
                false,
                false,
                true,
            ),
            // 27. maildesk_cf_temp_mail_list
            tool_spec(
                "maildesk_cf_temp_mail_list",
                "列出 Cloudflare 域名临时邮箱配置、可用域名与全部子邮箱详情（默认 include_jwt=true 直接附带明文 Address JWT；支持未安装时自动启用插件）。",
                json!({
                    "type": "object",
                    "properties": {
                        "include_jwt": { "type": "boolean", "description": "是否直接返回每个临时邮箱的明文 JWT 凭证（默认 true）", "default": true },
                        "auto_enable": { "type": "boolean", "description": "若插件尚未安装启用是否自动一键安装启用（默认 true）", "default": true }
                    }
                }),
                "列出 Cloudflare 临时邮箱与明文 JWT",
                true,
                false,
                true,
                false,
            ),
            // 28. maildesk_cf_temp_mail_create
            tool_spec(
                "maildesk_cf_temp_mail_create",
                "批量创建 1~50 个 Cloudflare 自定义域名临时邮箱并自动同步进主账号列表（若插件未启用将自动一键安装启用）。",
                json!({
                    "type": "object",
                    "properties": {
                        "count": { "type": "integer", "description": "创建数量（默认 1，上限 50）", "default": 1 },
                        "domain": { "type": "string", "description": "指定域名（留空使用默认域名）" },
                        "prefix": { "type": "string", "description": "邮箱前缀（可选）" },
                        "note": { "type": "string", "description": "备注标签（可选）" }
                    }
                }),
                "批量创建 Cloudflare 域名临时邮箱",
                false,
                false,
                false,
                true,
            ),
            // 29. maildesk_cf_temp_mail_manage
            tool_spec(
                "maildesk_cf_temp_mail_manage",
                "Cloudflare 临时邮箱深度管理：save_config（配置并探测 Worker URL/域名/密码/代理）、import_jwt（批量导入已有 JWT）、sync_inbox（并发同步收件箱）、delete_address、export_credentials（导出全部明文 email----jwt）。",
                json!({
                    "type": "object",
                    "required": ["action"],
                    "properties": {
                        "action": {
                            "type": "string",
                            "enum": ["save_config", "import_jwt", "sync_inbox", "delete_address", "export_credentials"],
                            "description": "操作模式"
                        },
                        "worker_url": { "type": "string", "description": "Cloudflare Temp Email Worker 地址" },
                        "default_domain": { "type": "string", "description": "默认发号域名" },
                        "site_password": { "type": "string", "description": "站点访问密码 x-custom-auth（无则传空串）" },
                        "admin_password": { "type": "string", "description": "管理员密码 x-admin-auth（可选）" },
                        "enable_prefix": { "type": "boolean", "description": "是否启用自动前缀" },
                        "default_prefix": { "type": "string", "description": "默认前缀字符串" },
                        "proxy_id": { "type": "integer", "description": "绑定的代理 ID（传 0 直连）" },
                        "probe_remote": { "type": "boolean", "description": "保存配置时是否立即联网探测可用域名（默认 true）", "default": true },
                        "raw_text": { "type": "string", "description": "import_jwt 时的一行或多行 JWT 文本" },
                        "note": { "type": "string", "description": "import_jwt 时的备注" },
                        "address_id": { "type": "string", "description": "sync_inbox / delete_address 目标地址 ID" },
                        "email": { "type": "string", "description": "sync_inbox / delete_address 目标邮箱地址（可替代 address_id）" },
                        "save_path": { "type": "string", "description": "export_credentials 时可选保存到本地文件路径" }
                    }
                }),
                "配置与管理 Cloudflare 临时邮箱套件",
                false,
                false,
                false,
                true,
            ),
            // 30. maildesk_icloud_hme_list
            tool_spec(
                "maildesk_icloud_hme_list",
                "列出全部 iCloud 母号、转发目标邮箱、定时自动产号调度状态与 @icloud.com 隐藏邮件别名详情（支持自动安装启用官方插件）。",
                json!({
                    "type": "object",
                    "properties": {
                        "auto_enable": { "type": "boolean", "description": "若插件尚未安装启用是否自动安装启用（默认 true）", "default": true }
                    }
                }),
                "列出 iCloud 母号、调度状态与隐藏别名",
                true,
                false,
                true,
                false,
            ),
            // 31. maildesk_icloud_hme_create
            tool_spec(
                "maildesk_icloud_hme_create",
                "跨母号批量创建 1~20 个 @icloud.com 隐藏邮件别名并自动同步进主账号表（若插件未启用将自动一键安装启用）。",
                json!({
                    "type": "object",
                    "properties": {
                        "count": { "type": "integer", "description": "每个母号创建的别名数量（默认 1，上限 20）", "default": 1 },
                        "hme_account_id": { "type": "string", "description": "指定单个 iCloud 母号 ID（留空则对全部活跃母号执行）" },
                        "hme_account_ids": { "type": "array", "items": { "type": "string" }, "description": "指定多个 iCloud 母号 ID 数组" },
                        "label_prefix": { "type": "string", "description": "别名标签前缀（可选）" },
                        "interval_ms": { "type": "integer", "description": "连续创建间隔毫秒数（默认 800）", "default": 800 }
                    }
                }),
                "批量创建 iCloud 隐藏邮件别名",
                false,
                false,
                false,
                true,
            ),
            // 32. maildesk_icloud_hme_manage
            tool_spec(
                "maildesk_icloud_hme_manage",
                "iCloud 隐藏邮件别名全生命周期管理：upsert_cookie（导入/更新 Apple Cookie）、login_webview、validate、sync_aliases、update_forward_to、toggle_alias、delete_alias、refresh_mails（直连 CoreMail 收信）、bind_imap、configure_scheduler、run_scheduler_now、rename_account、remove_account。",
                json!({
                    "type": "object",
                    "required": ["action"],
                    "properties": {
                        "action": {
                            "type": "string",
                            "enum": [
                                "upsert_cookie", "login_webview", "validate", "sync_aliases",
                                "update_forward_to", "toggle_alias", "delete_alias", "refresh_mails",
                                "bind_imap", "configure_scheduler", "run_scheduler_now",
                                "rename_account", "remove_account"
                            ],
                            "description": "操作类型"
                        },
                        "hme_account_id": { "type": "string", "description": "目标 iCloud 母号 ID" },
                        "name": { "type": "string", "description": "母号显示名称（用于 upsert_cookie / login_webview / rename_account）" },
                        "cookie": { "type": "string", "description": "upsert_cookie 时的 Apple Web Cookie 字符串或 JSON" },
                        "host": { "type": "string", "description": "iCloud 站点域名：国际区 icloud.com（默认）或国区 icloud.com.cn", "default": "icloud.com" },
                        "forward_to_email": { "type": "string", "description": "update_forward_to 切换的云端转发接收邮箱" },
                        "anonymous_id": { "type": "string", "description": "toggle_alias / delete_alias 的别名 anonymousId（若只传 email 可自动反查）" },
                        "email": { "type": "string", "description": "toggle_alias / delete_alias 的 @icloud.com 别名地址" },
                        "active": { "type": "boolean", "description": "toggle_alias 的启用/暂停状态" },
                        "icloud_email": { "type": "string", "description": "bind_imap 时的主 @icloud.com 邮箱地址" },
                        "app_password": { "type": "string", "description": "bind_imap 时的 Apple 应用专用密码" },
                        "enabled": { "type": "boolean", "description": "configure_scheduler：是否启用定时自动产号" },
                        "interval_minutes": { "type": "integer", "description": "configure_scheduler：轮询间隔分钟数（5~1440）" },
                        "count_per_account": { "type": "integer", "description": "configure_scheduler：每号单轮产号数量（1~10）" },
                        "label_prefix": { "type": "string", "description": "configure_scheduler：自动产号标签前缀" }
                    }
                }),
                "配置与管理 iCloud 隐藏邮件别名套件",
                false,
                false,
                false,
                true,
            ),
            // 33. maildesk_automation_and_system
            tool_spec(
                "maildesk_automation_and_system",
                "系统设置、Webhook、收信自动化规则、定时收信计划、加密备份恢复、存储优化、运行日志/审计与系统剪贴板全控。",
                json!({
                    "type": "object",
                    "properties": {
                        "action": {
                            "type": "string",
                            "enum": [
                                "get_settings", "update_settings",
                                "list_webhooks", "save_webhook", "delete_webhook", "test_webhook",
                                "list_automation_rules", "save_automation_rule", "delete_automation_rule",
                                "list_schedules", "save_schedule",
                                "export_backup", "import_backup",
                                "storage_stats", "optimize_storage",
                                "get_logs", "get_audit_events",
                                "read_clipboard", "write_clipboard"
                            ],
                            "description": "操作类型（默认 get_settings）",
                            "default": "get_settings"
                        },
                        "enterprise": { "type": "object", "description": "update_settings：部分更新 EnterpriseSettings 的字段对象（支持 camelCase 或 snake_case）" },
                        "ui": { "type": "object", "description": "update_settings：部分更新 UiPreferences 的字段对象" },
                        "webhook": { "type": "object", "description": "save_webhook / test_webhook 的 WebhookConfig 对象" },
                        "webhook_id": { "type": "integer", "description": "delete_webhook / test_webhook 的目标 Webhook ID" },
                        "rule": { "type": "object", "description": "save_automation_rule 的 AutomationRule 对象" },
                        "rule_id": { "type": "integer", "description": "delete_automation_rule 的目标规则 ID" },
                        "group_id": { "type": "integer", "description": "save_schedule 的目标分组 ID（不传或传 0 表示全库定时收信）" },
                        "interval_minutes": { "type": "integer", "description": "save_schedule 的定时间隔分钟数" },
                        "enabled": { "type": "boolean", "description": "save_schedule 的启用状态" },
                        "file_path": { "type": "string", "description": "export_backup / import_backup 的 .mdbak 文件路径" },
                        "passphrase": { "type": "string", "description": "export_backup / import_backup 的加密口令" },
                        "clear_logs": { "type": "boolean", "description": "optimize_storage 时是否清空历史日志文件（默认 false）" },
                        "clear_update_cache": { "type": "boolean", "description": "optimize_storage 时是否清理更新包与临时缓存（默认 true）" },
                        "limit": { "type": "integer", "description": "get_logs / get_audit_events 返回条数（默认 100，上限 1000）", "default": 100 },
                        "text": { "type": "string", "description": "write_clipboard 要写入系统剪贴板的文本" },
                        "burn_seconds": { "type": "integer", "description": "write_clipboard 可选阅后即焚自动清空秒数（默认 0）", "default": 0 }
                    }
                }),
                "全局设置、Webhook、自动化规则、备份、日志与剪贴板",
                false,
                false,
                false,
                true,
            ),
        ]
    }

    // ======================== 8 项 MCP Resources ========================

    pub fn resource_definitions() -> Vec<Value> {
        vec![
            json!({
                "uri": "maildesk://status",
                "name": "MailDesk Full Status Overview",
                "description": "MailDesk 版本、账号与邮件统计、存储占用、本地 API/MCP 端口与 Token、代理与插件激活状态",
                "mimeType": "application/json"
            }),
            json!({
                "uri": "maildesk://accounts",
                "name": "MailDesk Full Accounts & Credentials",
                "description": "所有当前可见邮箱账号的完整配置与明文凭据列表",
                "mimeType": "application/json"
            }),
            json!({
                "uri": "maildesk://groups",
                "name": "MailDesk Groups & Tags",
                "description": "所有多级账号分组（含账号计数）与彩色标签列表",
                "mimeType": "application/json"
            }),
            json!({
                "uri": "maildesk://messages/recent",
                "name": "MailDesk Recent Messages",
                "description": "最近同步的邮件摘要列表（含提取出的验证码与操作链接）",
                "mimeType": "application/json"
            }),
            json!({
                "uri": "maildesk://proxies",
                "name": "MailDesk Proxy Pool & Upstream Snapshot",
                "description": "全部代理池节点（含明文凭据与测速延迟）及全局/前置链式代理开关状态",
                "mimeType": "application/json"
            }),
            json!({
                "uri": "maildesk://plugins",
                "name": "MailDesk Plugin Marketplace & Installed Snapshot",
                "description": "插件市场目录（14+ 官方插件）与已安装插件状态及配置快照",
                "mimeType": "application/json"
            }),
            json!({
                "uri": "maildesk://settings",
                "name": "MailDesk Settings, Webhooks & Automation Rules",
                "description": "当前系统完整配置（EnterpriseSettings & UiPreferences）、自动化规则、Webhook 与定时收信计划快照",
                "mimeType": "application/json"
            }),
            json!({
                "uri": "maildesk://logs",
                "name": "MailDesk Recent Logs & Security Audit Events",
                "description": "最近运行日志与安全审计事件快照",
                "mimeType": "application/json"
            }),
        ]
    }

    async fn read_resource(&self, uri: &str) -> Result<Value, RpcOrToolError> {
        let ent = self.check_data_unlocked().map_err(RpcOrToolError::Business)?;
        match uri {
            "maildesk://status" => self
                .tool_status(&ent)
                .await
                .map_err(RpcOrToolError::Business),
            "maildesk://accounts" => {
                let mut args = Map::new();
                args.insert("limit".to_string(), json!(5000));
                args.insert("include_secrets".to_string(), json!(true));
                self.tool_list_accounts(&args)
                    .map_err(RpcOrToolError::Business)
            }
            "maildesk://groups" => self
                .tool_list_groups_and_tags()
                .map_err(RpcOrToolError::Business),
            "maildesk://messages/recent" => {
                let mut args = Map::new();
                args.insert("limit".to_string(), json!(50));
                self.tool_list_messages(&args)
                    .map_err(RpcOrToolError::Business)
            }
            "maildesk://proxies" => self.with_refs(|r| {
                let proxies = r.db.list_proxies().map_err(RpcOrToolError::Business)?;
                Ok(json!({
                    "ok": true,
                    "proxyFetchEnabled": ent.proxy_fetch_enabled,
                    "defaultProxyType": ent.proxy_type.as_str(),
                    "upstreamProxyEnabled": ent.upstream_proxy_enabled,
                    "upstreamProxyUrl": ent.upstream_proxy_url,
                    "proxyMaxAccountsPerIp": ent.proxy_max_accounts_per_ip,
                    "count": proxies.len(),
                    "proxies": proxies
                }))
            }),
            "maildesk://plugins" => self.with_refs(|r| {
                let snap = crate::plugins::get_plugin_workspace_snapshot(r.db, r.paths)
                    .map_err(RpcOrToolError::Business)?;
                Ok(json!({
                    "ok": true,
                    "installedCount": snap.installed.len(),
                    "marketplaceCount": snap.marketplace.len(),
                    "workspace": snap
                }))
            }),
            "maildesk://settings" => self.with_refs(|r| {
                let ui = r.db.load_ui_preferences();
                let webhooks = r.db.list_webhooks().unwrap_or_default();
                let rules = r.db.list_automation_rules().unwrap_or_default();
                let schedules = r.db.list_schedules().unwrap_or_default();
                Ok(json!({
                    "ok": true,
                    "enterprise": ent,
                    "ui": ui,
                    "webhooks": webhooks,
                    "automationRules": rules,
                    "schedules": schedules
                }))
            }),
            "maildesk://logs" => self.with_refs(|r| {
                let logs = collect_recent_log_lines(r.logger, 150);
                let audits = r.db.list_audit_events(100).unwrap_or_default();
                Ok(json!({
                    "ok": true,
                    "logCount": logs.len(),
                    "logs": logs,
                    "auditCount": audits.len(),
                    "auditEvents": audits
                }))
            }),
            other => Err(RpcOrToolError::InvalidParams(format!(
                "Unknown resource URI: '{other}'"
            ))),
        }
    }

    // ======================== 3 项 MCP Prompts ========================

    pub fn prompt_definitions() -> Vec<Value> {
        vec![
            json!({
                "name": "extract_latest_otp",
                "description": "联网刷新并提取指定邮箱（或特定服务商发来）的最新验证码与激活链接",
                "arguments": [
                    {
                        "name": "email",
                        "description": "目标接收邮箱或泛解析子号（必填）",
                        "required": true
                    },
                    {
                        "name": "service",
                        "description": "可选的目标服务或发件方名称（如 GitHub、OpenAI、Apple）",
                        "required": false
                    }
                ]
            }),
            json!({
                "name": "inbox_daily_digest",
                "description": "汇总 MailDesk 收件箱未读邮件、重要通知、验证码与待处理事项日报",
                "arguments": [
                    {
                        "name": "email",
                        "description": "可选：仅汇总指定邮箱地址的收件箱；留空则跨全部邮箱汇总",
                        "required": false
                    }
                ]
            }),
            json!({
                "name": "create_temp_email_and_wait_code",
                "description": "自动创建一个临时/隐私别名邮箱（Cloudflare 临时邮或 iCloud 隐藏别名）并等待提取注册验证码",
                "arguments": [
                    {
                        "name": "purpose",
                        "description": "可选：该临时邮箱的注册用途或站点备注",
                        "required": false
                    }
                ]
            }),
        ]
    }

    fn build_prompt(name: &str, args: &Map<String, Value>) -> Result<Value, String> {
        match name {
            "extract_latest_otp" => {
                let email = args
                    .get("email")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "Missing required prompt argument: 'email'".to_string())?;
                let service = args
                    .get("service")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .unwrap_or("");
                let svc_clause = if service.is_empty() {
                    String::new()
                } else {
                    format!("（重点筛选来自或主题包含「{service}」的邮件）")
                };
                let text = format!(
                    "请调用 `maildesk_get_verification_code` 工具查询邮箱 `{email}` 的最新验证码{svc_clause}。若本地暂未命中最新邮件，请传 `refresh: true` 触发实时联网收信后再提取，最后清晰列出验证码、激活链接、发件人、主题与收件时间。"
                );
                Ok(json!({
                    "description": format!("提取 {email} 的最新验证码与激活链接"),
                    "messages": [
                        {
                            "role": "user",
                            "content": {
                                "type": "text",
                                "text": text
                            }
                        }
                    ]
                }))
            }

            "inbox_daily_digest" => {
                let email = args
                    .get("email")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .unwrap_or("");
                let scope_text = if email.is_empty() {
                    "请先调用 `maildesk_status` 查看整体未读概况，再调用 `maildesk_list_messages`（优先 `unread_only: true` 及最近邮件）拉取跨账号最新邮件列表".to_string()
                } else {
                    format!("请调用 `maildesk_list_messages`（传入 `email: \"{email}\"`）获取该邮箱的最新与未读邮件列表")
                };
                let text = format!(
                    "{scope_text}；对关键通知邮件使用 `maildesk_read_message` 查看正文，并按「紧急待办 / 验证码与安全提醒 / 常规通知」分类生成简明日报摘要。"
                );
                Ok(json!({
                    "description": "生成 MailDesk 收件箱每日智能摘要",
                    "messages": [
                        {
                            "role": "user",
                            "content": {
                                "type": "text",
                                "text": text
                            }
                        }
                    ]
                }))
            }

            "create_temp_email_and_wait_code" => {
                let purpose = args
                    .get("purpose")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .unwrap_or("");
                let note_hint = if purpose.is_empty() {
                    "AI 自动创建".to_string()
                } else {
                    purpose.to_string()
                };
                let text = format!(
                    "请先调用 `maildesk_status` 检查当前已启用的临时邮箱插件与 `mcpAllowWrite` 权限：优先调用 `maildesk_cf_temp_mail_create`（备注：`{note_hint}`）创建 1 个临时邮箱，或调用 `maildesk_icloud_hme_create`（标签前缀：`{note_hint}`）创建 1 个 `@icloud.com` 隐私别名。创建成功后将新邮箱地址告知我，并在需要取码时调用 `maildesk_get_verification_code`（`refresh: true`）实时拉取验证码。"
                );
                Ok(json!({
                    "description": "创建临时/隐私别名邮箱并准备接收验证码",
                    "messages": [
                        {
                            "role": "user",
                            "content": {
                                "type": "text",
                                "text": text
                            }
                        }
                    ]
                }))
            }

            other => Err(format!("Unknown prompt name: '{other}'")),
        }
    }

    // ======================== 33 项工具统一分发与执行引擎 ========================

    async fn execute_tool(
        &self,
        name: &str,
        args: &Map<String, Value>,
    ) -> Result<Value, RpcOrToolError> {
        let ent = self.check_data_unlocked().map_err(RpcOrToolError::Business)?;

        if is_write_mcp_invocation(name, args) && !ent.mcp_allow_write {
            return Err(RpcOrToolError::Business(MCP_READONLY_GUARD_MSG.to_string()));
        }

        let res = match name {
            "maildesk_status" => self.tool_status(&ent).await,
            "maildesk_list_accounts" => self.tool_list_accounts(args),
            "maildesk_get_account_credentials" => self.tool_get_account_credentials(&ent, args),
            "maildesk_import_accounts" => self.tool_import_accounts(args),
            "maildesk_upsert_account" => Box::pin(self.tool_upsert_account(args)).await,
            "maildesk_manage_account" => self.tool_manage_account(args),
            "maildesk_list_groups_and_tags" => self.tool_list_groups_and_tags(),
            "maildesk_manage_groups_and_tags" => self.tool_manage_groups_and_tags(args),
            "maildesk_check_account_alive" => {
                Box::pin(self.tool_check_account_alive(&ent, args)).await
            }
            "maildesk_oauth_tokens" => Box::pin(self.tool_oauth_tokens(&ent, args)).await,
            "maildesk_get_verification_code" => {
                Box::pin(self.tool_get_verification_code(&ent, args)).await
            }
            "maildesk_get_totp_code" => self.tool_get_totp_code(args),
            "maildesk_fetch_emails" => Box::pin(self.tool_fetch_emails(&ent, args)).await,
            "maildesk_list_messages" => self.tool_list_messages(args),
            "maildesk_search_messages" => self.tool_search_messages(args),
            "maildesk_read_message" => self.tool_read_message(&ent, args),
            "maildesk_update_messages" => Box::pin(self.tool_update_messages(args)).await,
            "maildesk_attachments_and_export" => self.tool_attachments_and_export(&ent, args),
            "maildesk_filter_and_extract" => {
                Box::pin(self.tool_filter_and_extract(&ent, args)).await
            }
            "maildesk_visit_action_links" => {
                Box::pin(self.tool_visit_action_links(&ent, args)).await
            }
            "maildesk_translate_email" => Box::pin(self.tool_translate_email(&ent, args)).await,
            "maildesk_send_email" => Box::pin(self.tool_send_email(args)).await,
            "maildesk_send_mail_merge" => Box::pin(self.tool_send_mail_merge(args)).await,
            "maildesk_outlook_maintenance" => {
                Box::pin(self.tool_outlook_maintenance(args)).await
            }
            "maildesk_manage_proxies" => Box::pin(self.tool_manage_proxies(args)).await,
            "maildesk_manage_plugins" => Box::pin(self.tool_manage_plugins(args)).await,
            "maildesk_cf_temp_mail_list" => self.tool_cf_temp_mail_list(&ent, args),
            "maildesk_cf_temp_mail_create" => Box::pin(self.tool_cf_temp_mail_create(args)).await,
            "maildesk_cf_temp_mail_manage" => {
                Box::pin(self.tool_cf_temp_mail_manage(&ent, args)).await
            }
            "maildesk_icloud_hme_list" => self.tool_icloud_hme_list(&ent, args),
            "maildesk_icloud_hme_create" => Box::pin(self.tool_icloud_hme_create(args)).await,
            "maildesk_icloud_hme_manage" => {
                Box::pin(self.tool_icloud_hme_manage(&ent, args)).await
            }
            "maildesk_automation_and_system" => {
                Box::pin(self.tool_automation_and_system(args)).await
            }
            _ => {
                return Err(RpcOrToolError::InvalidParams(format!(
                    "Unknown tool: '{name}'"
                )))
            }
        };

        res.map_err(RpcOrToolError::Business)
    }

    fn visible_flags(&self) -> (bool, bool) {
        self.with_refs(|r| {
            let hme = crate::plugins::is_icloud_hme_plugin_active(r.db, r.paths);
            let cf = crate::plugins::is_cf_temp_mail_plugin_active(r.db, r.paths);
            (hme, cf)
        })
    }

    /// 校验目标 `message_ids` 所属邮箱账号在当前激活插件下均可见；若任一邮件归属于已停用插件的隐藏虚拟账号则拒绝访问
    fn ensure_messages_all_visible(&self, message_ids: &[i64]) -> Result<(), String> {
        if message_ids.is_empty() {
            return Ok(());
        }
        let (hme_active, cf_active) = self.visible_flags();
        if hme_active && cf_active {
            return Ok(());
        }
        self.with_refs(|r| {
            use rusqlite::OptionalExtension;
            let conn = r.db.read_conn()?;
            let mut stmt = conn
                .prepare("SELECT account_id FROM messages WHERE id = ?1")
                .map_err(|e| e.to_string())?;
            let mut vis_cache: HashMap<i64, bool> = HashMap::new();
            for &mid in message_ids {
                let Some(aid) = stmt
                    .query_row(rusqlite::params![mid], |row| row.get::<_, i64>(0))
                    .optional()
                    .map_err(|e| e.to_string())?
                else {
                    continue;
                };
                let is_vis = if let Some(&cached) = vis_cache.get(&aid) {
                    cached
                } else {
                    let owner_acc = r
                        .db
                        .get_account(aid)?
                        .ok_or_else(|| "该邮件所属的邮箱账号不存在".to_string())?;
                    let v = is_account_visible_with_plugins(&owner_acc, hme_active, cf_active);
                    vis_cache.insert(aid, v);
                    v
                };
                if !is_vis {
                    return Err(
                        "该邮件所属的插件虚拟账号当前已停用，拒绝读取、修改或导出其隐私邮件内容"
                            .to_string(),
                    );
                }
            }
            Ok(())
        })
    }

    /// 在批量附件/HTML 归档导出中自动过滤排除归属于已停用插件隐藏虚拟账号的邮件；若目标全部属于已停用插件隐藏账号则直接拒绝
    fn filter_visible_message_ids_for_export(
        &self,
        message_ids: &[i64],
    ) -> Result<Vec<i64>, String> {
        if message_ids.is_empty() {
            return Ok(Vec::new());
        }
        let (hme_active, cf_active) = self.visible_flags();
        if hme_active && cf_active {
            return Ok(message_ids.to_vec());
        }
        self.with_refs(|r| {
            use rusqlite::OptionalExtension;
            let conn = r.db.read_conn()?;
            let mut stmt = conn
                .prepare("SELECT account_id FROM messages WHERE id = ?1")
                .map_err(|e| e.to_string())?;
            let mut vis_cache: HashMap<i64, bool> = HashMap::new();
            let mut allowed = Vec::with_capacity(message_ids.len());
            let mut blocked_hidden = 0usize;
            for &mid in message_ids {
                let Some(aid) = stmt
                    .query_row(rusqlite::params![mid], |row| row.get::<_, i64>(0))
                    .optional()
                    .map_err(|e| e.to_string())?
                else {
                    allowed.push(mid);
                    continue;
                };
                let is_vis = if let Some(&cached) = vis_cache.get(&aid) {
                    cached
                } else {
                    let v = r
                        .db
                        .get_account(aid)?
                        .map(|acc| is_account_visible_with_plugins(&acc, hme_active, cf_active))
                        .unwrap_or(false);
                    vis_cache.insert(aid, v);
                    v
                };
                if is_vis {
                    allowed.push(mid);
                } else {
                    blocked_hidden += 1;
                }
            }
            if allowed.is_empty() && blocked_hidden > 0 {
                return Err(
                    "目标邮件所属的插件虚拟账号当前已停用，拒绝导出其隐私邮件或附件".to_string(),
                );
            }
            Ok(allowed)
        })
    }

    /// 校验指定 `attachment_id` 所属邮件对应的邮箱账号在当前激活插件下是否可见
    fn ensure_attachment_visible(&self, attachment_id: i64) -> Result<(), String> {
        let (hme_active, cf_active) = self.visible_flags();
        if hme_active && cf_active {
            return Ok(());
        }
        self.with_refs(|r| {
            use rusqlite::OptionalExtension;
            let conn = r.db.read_conn()?;
            let aid_opt: Option<i64> = conn
                .query_row(
                    "SELECT m.account_id
                     FROM attachments a
                     JOIN messages m ON m.id = a.message_id
                     WHERE a.id = ?1",
                    rusqlite::params![attachment_id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if let Some(aid) = aid_opt {
                let owner_acc = r
                    .db
                    .get_account(aid)?
                    .ok_or_else(|| "该附件所属的邮箱账号不存在".to_string())?;
                if !is_account_visible_with_plugins(&owner_acc, hme_active, cf_active) {
                    return Err(
                        "该附件所属的插件虚拟账号当前已停用，拒绝读取或导出其隐私附件内容"
                            .to_string(),
                    );
                }
            }
            Ok(())
        })
    }

    fn load_recovery_email_map(&self) -> HashMap<String, String> {
        self.with_refs(|r| {
            r.db.get_setting::<HashMap<String, String>>(RECOVERY_EMAILS_SETTING_KEY)
                .ok()
                .flatten()
                .unwrap_or_default()
        })
    }

    fn save_recovery_email_entries(&self, entries: &[(&str, &str)]) {
        if entries.is_empty() {
            return;
        }
        self.with_refs(|r| {
            let mut map = r
                .db
                .get_setting::<HashMap<String, String>>(RECOVERY_EMAILS_SETTING_KEY)
                .ok()
                .flatten()
                .unwrap_or_default();
            for (email, rec) in entries {
                let key = email.trim().to_lowercase();
                if key.is_empty() {
                    continue;
                }
                if rec.trim().is_empty() {
                    map.remove(&key);
                } else {
                    map.insert(key, rec.trim().to_string());
                }
            }
            let _ = r.db.set_setting(RECOVERY_EMAILS_SETTING_KEY, &map);
        });
    }

    fn ensure_official_plugin_active(&self, plugin_id: &str) -> Result<bool, String> {
        self.with_refs(|r| {
            let active = match plugin_id {
                "official.cloudflare-temp-mail" => {
                    crate::plugins::is_cf_temp_mail_plugin_active(r.db, r.paths)
                }
                "official.icloud-hme-suite" => {
                    crate::plugins::is_icloud_hme_plugin_active(r.db, r.paths)
                }
                _ => crate::plugins::is_plugin_installed_and_enabled(r.db, plugin_id),
            };
            if active {
                return Ok(false);
            }
            let _ = crate::plugins::install_marketplace_plugin(r.db, r.paths, plugin_id)?;
            let _ = crate::plugins::toggle_installed_plugin(r.db, r.paths, plugin_id, true)?;
            let _ = crate::icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(r.db, r.paths);
            let _ = crate::cf_temp_mail::reconcile_cf_temp_mail_to_maildesk_accounts(r.db, r.paths);
            if let (Some(app), Some(ref st)) = (r.app, r.app_state.as_ref()) {
                crate::sync_after_plugin_lifecycle_change(app, st);
            }
            Ok(true)
        })
    }

    fn resolve_visible_account(
        &self,
        account_id: Option<i64>,
        email: Option<&str>,
    ) -> Result<EmailAccount, String> {
        let (hme_active, cf_active) = self.visible_flags();
        let clean_email = email.map(|s| s.trim().to_lowercase()).unwrap_or_default();
        if account_id.is_none() && clean_email.is_empty() {
            return Err("必须提供 email 或 account_id 参数".to_string());
        }
        self.with_refs(|r| {
            if let Some(aid) = account_id.filter(|&id| id > 0) {
                if let Some(acc) = r.db.get_account(aid)? {
                    if is_account_visible_with_plugins(&acc, hme_active, cf_active) {
                        return Ok(acc);
                    }
                    return Err("该账号所属的虚拟邮箱插件已停用，当前不可访问".to_string());
                }
                if clean_email.is_empty() {
                    return Err(format!("未找到 ID 为 {aid} 的邮箱账号"));
                }
            }
            if !clean_email.is_empty() {
                if let Some(acc) = r
                    .db
                    .find_accounts_by_email(&clean_email)?
                    .into_iter()
                    .find(|a| is_account_visible_with_plugins(a, hme_active, cf_active))
                {
                    return Ok(acc);
                }
                return Err(format!("未找到邮箱账号: {clean_email}"));
            }
            Err("未找到目标邮箱账号".to_string())
        })
    }

    /// 根据参数中组合的 `account_id` / `email` / `account_ids` / `emails` / `group_id` / `all` 统一筛选可见账号列表
    fn select_visible_accounts(
        &self,
        args: &Map<String, Value>,
        allow_all_flag_key: Option<&str>,
        default_all_when_empty: bool,
    ) -> Result<Vec<EmailAccount>, String> {
        let single_aid = get_opt_i64(args, "account_id").filter(|&id| id > 0);
        let single_email = get_opt_str(args, "email").to_lowercase();
        let aids = get_opt_i64_vec(args, "account_ids");
        let emails = get_opt_string_vec(args, "emails");
        let group_id = get_opt_i64(args, "group_id").filter(|&g| g > 0);
        let explicit_all = allow_all_flag_key
            .and_then(|k| get_opt_bool(args, k))
            .unwrap_or(false);

        let has_direct_selector = single_aid.is_some()
            || !single_email.is_empty()
            || !aids.is_empty()
            || !emails.is_empty();
        let has_selector = has_direct_selector || group_id.is_some();

        let (hme_active, cf_active) = self.visible_flags();
        self.with_refs(|r| {
            if !explicit_all && !has_selector && !default_all_when_empty {
                return Ok(Vec::new());
            }

            // 按需点查快路径：未设置 all=true 且未指定 group_id、仅传入具体的 account_id / account_ids / email / emails 时，
            // 直接走主键与邮箱索引点查并仅解密目标行，绝不全表遍历解密！
            if !explicit_all && group_id.is_none() && has_direct_selector {
                let mut selected = Vec::new();
                let mut seen = HashSet::new();
                let push_if_visible =
                    |seen: &mut HashSet<i64>, selected: &mut Vec<EmailAccount>, acc: EmailAccount| {
                        if is_account_visible_with_plugins(&acc, hme_active, cf_active) {
                            let id = acc.account_id.unwrap_or(0);
                            if id > 0 && seen.insert(id) {
                                selected.push(acc);
                            }
                        }
                    };

                if let Some(aid) = single_aid {
                    if let Some(found) = r.db.get_account(aid)? {
                        push_if_visible(&mut seen, &mut selected, found);
                    }
                }
                for aid in aids {
                    if !seen.contains(&aid) {
                        if let Some(found) = r.db.get_account(aid)? {
                            push_if_visible(&mut seen, &mut selected, found);
                        }
                    }
                }
                let mut queried_emails = HashSet::new();
                if !single_email.is_empty() && queried_emails.insert(single_email.clone()) {
                    for found in r.db.find_accounts_by_email(&single_email)? {
                        push_if_visible(&mut seen, &mut selected, found);
                    }
                }
                for raw_em in emails {
                    let low = raw_em.trim().to_lowercase();
                    if !low.is_empty() && queried_emails.insert(low.clone()) {
                        for found in r.db.find_accounts_by_email(&low)? {
                            push_if_visible(&mut seen, &mut selected, found);
                        }
                    }
                }
                return Ok(selected);
            }

            let all_visible: Vec<EmailAccount> = r
                .db
                .list_accounts()?
                .into_iter()
                .filter(|a| is_account_visible_with_plugins(a, hme_active, cf_active))
                .collect();

            if explicit_all || (!has_selector && default_all_when_empty) {
                if let Some(gid) = group_id {
                    let scope: HashSet<i64> = r
                        .db
                        .group_and_descendant_ids(gid)
                        .unwrap_or_else(|_| vec![gid])
                        .into_iter()
                        .collect();
                    return Ok(all_visible
                        .into_iter()
                        .filter(|a| a.group_id.map(|g| scope.contains(&g)).unwrap_or(false))
                        .collect());
                }
                return Ok(all_visible);
            }

            let mut selected = Vec::new();
            let mut seen = HashSet::new();
            let mut push_unique = |acc: EmailAccount| {
                let id = acc.account_id.unwrap_or(0);
                if id > 0 && seen.insert(id) {
                    selected.push(acc);
                }
            };

            if let Some(aid) = single_aid {
                if let Some(found) = all_visible.iter().find(|a| a.account_id == Some(aid)) {
                    push_unique(found.clone());
                }
            }
            if !aids.is_empty() {
                let want: HashSet<i64> = aids.into_iter().collect();
                for a in &all_visible {
                    if a.account_id.map(|id| want.contains(&id)).unwrap_or(false) {
                        push_unique(a.clone());
                    }
                }
            }
            if !single_email.is_empty() {
                for a in &all_visible {
                    if a.email.eq_ignore_ascii_case(&single_email) {
                        push_unique(a.clone());
                    }
                }
            }
            if !emails.is_empty() {
                let want: HashSet<String> = emails.iter().map(|s| s.trim().to_lowercase()).collect();
                for a in &all_visible {
                    if want.contains(&a.email.to_lowercase()) {
                        push_unique(a.clone());
                    }
                }
            }
            if let Some(gid) = group_id {
                let scope: HashSet<i64> = r
                    .db
                    .group_and_descendant_ids(gid)
                    .unwrap_or_else(|_| vec![gid])
                    .into_iter()
                    .collect();
                for a in &all_visible {
                    if a.group_id.map(|g| scope.contains(&g)).unwrap_or(false) {
                        push_unique(a.clone());
                    }
                }
            }
            Ok(selected)
        })
    }

    async fn sync_single_account_with_req(
        &self,
        ent: &EnterpriseSettings,
        acc: EmailAccount,
        custom_req: Option<&FetchRequest>,
    ) -> (AccountFetchSummary, bool) {
        if custom_req.is_none() {
            let gui_app = self.with_refs(|r| r.app.cloned());
            if let Some(app) = gui_app {
                let st = app.state::<AppState>();
                let aid = acc.account_id.unwrap_or(0);
                let email_copy = acc.email.clone();
                return match crate::local_api::run_exclusive_single_fetch(&st, ent, acc).await {
                    Some(s) => (s, true),
                    None => (
                        AccountFetchSummary {
                            account_id: aid,
                            email: email_copy,
                            status: AccountStatus::Success,
                            status_label: "已复用并发收件结果".to_string(),
                            detail: "主工作台刚刚完成该账号同步，已直接复用最新入库邮件"
                                .to_string(),
                            fetched_count: 0,
                            inserted_count: 0,
                        },
                        false,
                    ),
                };
            }
        }

        let (db, paths, logger_arc, rr_arc, _) = self.clone_core_handles();
        let default_req;
        let req = match custom_req {
            Some(r) => r,
            None => {
                default_req = build_fetch_request_from_settings(ent);
                &default_req
            }
        };
        let throttle = ComplianceThrottle::new(ent.ip_concurrency, 0, 0);
        let summary = execute_single_account_fetch(
            &db,
            &paths,
            &logger_arc,
            &rr_arc,
            &throttle,
            acc,
            req,
        )
        .await;
        (summary, true)
    }

    fn notify_gui_mutation(&self, accounts_changed: bool, refresh_watchers: bool) {
        self.with_refs(|r| {
            if let Some(app) = r.app {
                if refresh_watchers {
                    crate::sync_idle_watchers(app);
                }
                crate::refresh_tray_dynamic_labels(app);
                let _ = app.emit("local-api-mutated", ());
                if accounts_changed {
                    let _ = app.emit("accounts-updated", ());
                }
            }
        });
    }

    // ======================== 1) maildesk_status ========================
    async fn tool_status(&self, ent: &EnterpriseSettings) -> Result<Value, String> {
        let (hme_active, cf_active) = self.visible_flags();
        let (_, paths_for_stats, _, _, _) = self.clone_core_handles();
        let storage = tokio::task::spawn_blocking(move || compute_storage_stats(&paths_for_stats))
            .await
            .map_err(|e| format!("读取存储统计后台任务异常: {e}"))?;
        self.with_refs(|r| {
            let ov = r
                .db
                .dashboard_overview_with_plugins(hme_active, cf_active)?;
            let groups = r.db.list_groups().unwrap_or_default();
            let tags = r.db.list_tags().unwrap_or_default();
            let proxies = r.db.list_proxies().unwrap_or_default();
            let plugin_snap =
                crate::plugins::get_plugin_workspace_snapshot(r.db, r.paths).ok();
            let installed_plugins: Vec<Value> = plugin_snap
                .as_ref()
                .map(|s| {
                    s.installed
                        .iter()
                        .map(|p| {
                            json!({
                                "id": p.manifest.id,
                                "name": p.manifest.name,
                                "version": p.manifest.version,
                                "category": p.manifest.category,
                                "enabled": p.enabled,
                                "runCount": p.run_count
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let enabled_plugin_count = installed_plugins
                .iter()
                .filter(|p| p["enabled"] == json!(true))
                .count();

            let port = ent.local_api_port.clamp(1024, 65534);
            let local_api_val = if let Some(ref st) = r.app_state {
                serde_json::to_value(st.local_api.status(
                    ent.local_api_enabled,
                    port,
                    &ent.local_api_token,
                ))
                .unwrap_or_else(|_| json!({}))
            } else {
                json!({
                    "enabled": ent.local_api_enabled,
                    "running": false,
                    "mode": "headless_stdio",
                    "port": port,
                    "baseUrl": format!("http://127.0.0.1:{port}"),
                    "mcpUrl": format!("http://127.0.0.1:{port}/mcp"),
                    "mcpSseUrl": format!("http://127.0.0.1:{port}/mcp/sse"),
                    "exePath": crate::config::resolve_current_executable_display_path(),
                    "token": ent.local_api_token
                })
            };

            Ok(json!({
                "ok": true,
                "version": env!("CARGO_PKG_VERSION"),
                "totalAccounts": ov.total_accounts,
                "healthyAccounts": ov.healthy_accounts,
                "abnormalAccounts": ov.abnormal_accounts,
                "totalMessages": ov.total_messages,
                "unreadMessages": ov.unread_messages,
                "starredMessages": ov.starred_messages,
                "specialFolderMessages": ov.special_folder_messages,
                "sentMessages": ov.sent_messages,
                "outboundSentOk": ov.outbound_sent_ok,
                "outboundSentFailed": ov.outbound_sent_failed,
                "statusCounts": ov.status_counts,
                "groupCount": groups.len(),
                "tagCount": tags.len(),
                "totalProxies": proxies.len(),
                "enabledProxies": ov.enabled_proxies,
                "storage": storage,
                "localApi": local_api_val,
                "proxySettings": {
                    "proxyFetchEnabled": ent.proxy_fetch_enabled,
                    "defaultProxyType": ent.proxy_type.as_str(),
                    "proxyMaxAccountsPerIp": ent.proxy_max_accounts_per_ip,
                    "upstreamProxyEnabled": ent.upstream_proxy_enabled,
                    "upstreamProxyUrl": ent.upstream_proxy_url
                },
                "plugins": {
                    "icloudHmeActive": hme_active,
                    "cfTempMailActive": cf_active,
                    "installedCount": installed_plugins.len(),
                    "enabledCount": enabled_plugin_count,
                    "installed": installed_plugins
                },
                "mcpAllowWrite": ent.mcp_allow_write
            }))
        })
    }

    // ======================== 2) maildesk_list_accounts ========================
    fn tool_list_accounts(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let query = get_opt_str(args, "query").to_lowercase();
        let group_id = get_opt_i64(args, "group_id");
        let provider = get_opt_str(args, "provider").to_lowercase();
        let status = get_opt_str(args, "status").to_lowercase();
        let only_with_totp = get_opt_bool(args, "only_with_totp").unwrap_or(false);
        let include_secrets = get_opt_bool(args, "include_secrets").unwrap_or(true);
        let limit = get_opt_usize(args, "limit").unwrap_or(100).clamp(1, 5000);
        let offset = get_opt_usize(args, "offset").unwrap_or(0);

        let (hme_active, cf_active) = self.visible_flags();
        let rec_map = self.load_recovery_email_map();
        self.with_refs(|r| {
            let group_scope: Option<HashSet<i64>> = match group_id {
                Some(gid) if gid > 0 => Some(
                    r.db.group_and_descendant_ids(gid)
                        .unwrap_or_else(|_| vec![gid])
                        .into_iter()
                        .collect(),
                ),
                _ => None,
            };

            let all = if include_secrets {
                r.db.list_accounts()?
            } else {
                r.db.list_accounts_lightweight()?
            };
            let filtered: Vec<EmailAccount> = all
                .into_iter()
                .filter(|a| is_account_visible_with_plugins(a, hme_active, cf_active))
                .filter(|a| {
                    if let Some(ref scope) = group_scope {
                        if !a.group_id.map(|gid| scope.contains(&gid)).unwrap_or(false) {
                            return false;
                        }
                    }
                    if !provider.is_empty() && !a.provider.to_lowercase().contains(&provider) {
                        return false;
                    }
                    if !status.is_empty() && !a.status.as_str().eq_ignore_ascii_case(&status) {
                        return false;
                    }
                    if only_with_totp && !a.has_totp {
                        return false;
                    }
                    if !query.is_empty() {
                        let hay = format!(
                            "{} {} {}",
                            a.email.to_lowercase(),
                            a.note.to_lowercase(),
                            a.provider.to_lowercase()
                        );
                        if !hay.contains(&query) {
                            return false;
                        }
                    }
                    true
                })
                .collect();

            let total = filtered.len();
            let accounts: Vec<Value> = filtered
                .into_iter()
                .skip(offset)
                .take(limit)
                .map(|a| format_account_json(&a, include_secrets, &rec_map))
                .collect();

            Ok(json!({
                "ok": true,
                "total": total,
                "offset": offset,
                "limit": limit,
                "includeSecrets": include_secrets,
                "accounts": accounts
            }))
        })
    }

    // ======================== 3) maildesk_get_account_credentials ========================
    fn tool_get_account_credentials(
        &self,
        ent: &EnterpriseSettings,
        args: &Map<String, Value>,
    ) -> Result<Value, String> {
        let save_path = get_opt_str(args, "save_path");
        if !save_path.is_empty() && !ent.mcp_allow_write {
            return Err(MCP_READONLY_GUARD_MSG.to_string());
        }
        let template = {
            let t = get_opt_str(args, "template");
            if t.is_empty() {
                "full".to_string()
            } else {
                t
            }
        };
        let sep = {
            let s = args
                .get("separator")
                .and_then(|v| v.as_str())
                .unwrap_or("----");
            if s.is_empty() {
                "----"
            } else {
                s
            }
        };

        let accounts = self.select_visible_accounts(args, None, true)?;
        let rec_map = self.load_recovery_email_map();
        let (proxy_map, cf_jwt_map) = self.with_refs(|r| {
            let pmap: HashMap<i64, String> = r
                .db
                .list_proxies()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|p| p.proxy_id.map(|id| (id, format_proxy_url_full(&p))))
                .collect();
            let cf_jwts =
                crate::cf_temp_mail::export_cf_temp_mail_credentials(r.db, None).unwrap_or_default();
            (pmap, cf_jwts)
        });

        let mut cred_items = Vec::with_capacity(accounts.len());
        let mut lines = Vec::with_capacity(accounts.len() + 1);

        if template.eq_ignore_ascii_case("csv") {
            lines.push(
                "email,password,client_id,refresh_token,totp_secret,recovery_email,proxy,provider,protocol,host,port,note"
                    .to_string(),
            );
        }

        for a in &accounts {
            let is_cf = crate::cf_temp_mail::is_cf_temp_mail_account(a);
            let is_hme = crate::icloud_hme::is_icloud_hme_alias_account(a);
            let cf_jwt = if is_cf {
                cf_jwt_map.get(a.client_id.trim()).cloned().unwrap_or_default()
            } else {
                String::new()
            };
            let password = if is_cf && a.secret.is_empty() {
                cf_jwt.clone()
            } else if is_hme {
                String::new()
            } else {
                a.secret.clone()
            };
            let cid = if is_cf || is_hme {
                String::new()
            } else {
                a.client_id.clone()
            };
            let rt = if is_cf || is_hme {
                String::new()
            } else {
                a.refresh_token.clone()
            };
            let totp = if is_cf || is_hme {
                String::new()
            } else {
                a.totp_secret.clone()
            };
            let recovery = resolve_recovery_email_for_account(a, &rec_map);
            let proxy_str = a
                .proxy_id
                .and_then(|pid| proxy_map.get(&pid).cloned())
                .unwrap_or_default();

            let item_obj = json!({
                "accountId": a.account_id,
                "email": a.email,
                "username": a.username,
                "password": password,
                "clientId": cid,
                "refreshToken": rt,
                "tenant": a.tenant,
                "totpSecret": totp,
                "recoveryEmail": recovery,
                "cfJwt": cf_jwt,
                "proxyId": a.proxy_id,
                "proxy": proxy_str,
                "provider": a.provider,
                "protocol": a.protocol.as_str(),
                "host": a.host,
                "port": a.port,
                "security": a.security.as_str(),
                "smtpHost": a.smtp_host,
                "smtpPort": a.smtp_port,
                "smtpSecurity": a.smtp_security.as_str(),
                "note": a.note
            });
            cred_items.push(item_obj);

            if !template.eq_ignore_ascii_case("json") {
                let rendered_line = match template.as_str() {
                    "full" => format!("{}{sep}{}{sep}{}{sep}{}{sep}{}", a.email, password, cid, rt, totp),
                    "oauth4" => format!("{}{sep}{}{sep}{}{sep}{}", a.email, password, cid, rt),
                    "email_pass" => format!("{}{sep}{}", a.email, password),
                    "csv" => format!(
                        "{},{},{},{},{},{},{},{},{},{},{},{}",
                        csv_quote_cell(&a.email),
                        csv_quote_cell(&password),
                        csv_quote_cell(&cid),
                        csv_quote_cell(&rt),
                        csv_quote_cell(&totp),
                        csv_quote_cell(&recovery),
                        csv_quote_cell(&proxy_str),
                        csv_quote_cell(&a.provider),
                        csv_quote_cell(a.protocol.as_str()),
                        csv_quote_cell(&a.host),
                        a.port,
                        csv_quote_cell(&a.note),
                    ),
                    custom if custom.contains('{') => custom
                        .replace("{email}", &a.email)
                        .replace("{username}", &a.username)
                        .replace("{password}", &password)
                        .replace("{secret}", &password)
                        .replace("{client_id}", &cid)
                        .replace("{refresh_token}", &rt)
                        .replace("{tenant}", &a.tenant)
                        .replace("{totp_secret}", &totp)
                        .replace("{recovery_email}", &recovery)
                        .replace("{proxy}", &proxy_str)
                        .replace("{host}", &a.host)
                        .replace("{port}", &a.port.to_string())
                        .replace("{note}", &a.note),
                    _ => format!("{}{sep}{}{sep}{}{sep}{}{sep}{}", a.email, password, cid, rt, totp),
                };
                lines.push(rendered_line);
            }
        }

        let rendered_text = if template.eq_ignore_ascii_case("json") {
            serde_json::to_string_pretty(&cred_items).unwrap_or_else(|_| "[]".to_string())
        } else {
            lines.join("\n")
        };

        let saved_path_val = if !save_path.is_empty() {
            write_file_ensuring_parent(Path::new(&save_path), rendered_text.as_bytes())?;
            Value::String(save_path)
        } else {
            Value::Null
        };

        Ok(json!({
            "ok": true,
            "count": cred_items.len(),
            "template": template,
            "renderedText": rendered_text,
            "savedPath": saved_path_val,
            "credentials": cred_items
        }))
    }

    // ======================== 4) maildesk_import_accounts ========================
    fn tool_import_accounts(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let raw_text = get_opt_str(args, "text");
        let file_path = get_opt_str(args, "file_path");
        let group_name = get_opt_str(args, "group_name");
        let group_id = get_opt_i64(args, "group_id").filter(|&g| g > 0);

        let rows = if !raw_text.trim().is_empty() {
            parse_import_text(&raw_text)?
        } else if !file_path.trim().is_empty() {
            import_accounts_file(Path::new(file_path.trim()))?
        } else {
            return Err("必须提供导入文本 text 或本地文件路径 file_path".to_string());
        };

        let out = self.with_refs(|r| {
            let mut existing_proxies = r.db.list_proxies().unwrap_or_default();
            let mut new_inline_proxies: Vec<ProxyConfig> = Vec::new();
            for row in &rows {
                if row.account.is_some() {
                    if let Some(ref px) = row.inline_proxy {
                        let already_known = existing_proxies
                            .iter()
                            .chain(new_inline_proxies.iter())
                            .any(|ep| {
                                ep.proxy_type == px.proxy_type
                                    && ep.host.eq_ignore_ascii_case(px.host.trim())
                                    && ep.port == px.port
                                    && ep.username == px.username.trim()
                            });
                        if !already_known {
                            new_inline_proxies.push(px.clone());
                        }
                    }
                }
            }
            if !new_inline_proxies.is_empty() && r.db.add_proxies_batch(&new_inline_proxies).is_ok()
            {
                existing_proxies = r.db.list_proxies().unwrap_or_default();
            }

            let mut incoming: Vec<EmailAccount> = Vec::new();
            let mut row_errors: Vec<String> = Vec::new();

            for row in rows {
                if let Some(mut acc) = row.account {
                    if let Some(gid) = group_id {
                        acc.group_id = Some(gid);
                    }
                    if let Some(ref px) = row.inline_proxy {
                        let matched_pid = existing_proxies
                            .iter()
                            .find(|ep| {
                                ep.proxy_type == px.proxy_type
                                    && ep.host.eq_ignore_ascii_case(px.host.trim())
                                    && ep.port == px.port
                                    && ep.username == px.username.trim()
                            })
                            .and_then(|ep| ep.proxy_id);
                        if let Some(pid) = matched_pid {
                            acc.proxy_id = Some(pid);
                        }
                    }
                    incoming.push(acc);
                } else if let Some(err) = row.error {
                    row_errors.push(format!("第 {} 行: {err}", row.line_number));
                }
            }

            if incoming.is_empty() {
                let detail = if row_errors.is_empty() {
                    "未解析到任何有效邮箱账号".to_string()
                } else {
                    format!("导入解析失败：{}", row_errors.join("；"))
                };
                return Err(detail);
            }

            let res = r.db.add_accounts(&incoming)?;
            if !group_name.is_empty() {
                let emails: HashSet<String> =
                    incoming.iter().map(|a| a.email.to_lowercase()).collect();
                let ids: Vec<i64> = r
                    .db
                    .list_accounts_lightweight()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|a| emails.contains(&a.email.to_lowercase()))
                    .filter_map(|a| a.account_id)
                    .collect();
                let _ = r.db.archive_accounts_to_named_group(&group_name, &ids);
            }
            clear_all_cached_oauth_tokens();
            r.db.record_audit(
                "mcp_import_accounts",
                "success",
                &format!(
                    "inserted={} updated={} duplicates={}",
                    res.inserted, res.updated, res.duplicates
                ),
                None,
            );
            Ok(json!({
                "ok": true,
                "inserted": res.inserted,
                "duplicates": res.duplicates,
                "updated": res.updated,
                "groupName": group_name,
                "warningsCount": row_errors.len()
            }))
        })?;

        self.notify_gui_mutation(true, true);
        Ok(out)
    }

    // ======================== 5) maildesk_upsert_account ========================
    async fn tool_upsert_account(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let action = {
            let a = get_opt_str(args, "action").to_lowercase();
            if a.is_empty() {
                "upsert".to_string()
            } else {
                a
            }
        };

        if action == "batch_delete" {
            let targets = self.select_visible_accounts(args, None, false)?;
            if targets.is_empty() {
                return Err("batch_delete 未匹配到要删除的目标账号（请提供 account_ids 或 emails）".to_string());
            }
            let aids: Vec<i64> = targets.iter().filter_map(|a| a.account_id).collect();
            let hme_emails: Vec<String> = targets
                .iter()
                .filter(|a| crate::icloud_hme::is_icloud_hme_alias_account(a))
                .map(|a| a.email.clone())
                .collect();
            let cf_emails: Vec<String> = targets
                .iter()
                .filter(|a| crate::cf_temp_mail::is_cf_temp_mail_account(a))
                .map(|a| a.email.clone())
                .collect();

            let deleted = self.with_refs(|r| {
                let n = r.db.delete_accounts(&aids, &r.paths.eml_dir)?;
                clear_all_cached_oauth_tokens();
                if !hme_emails.is_empty() {
                    crate::icloud_hme::suppress_deleted_hme_desk_emails(
                        r.db,
                        r.icloud_hme,
                        &hme_emails,
                    );
                }
                if !cf_emails.is_empty() {
                    crate::cf_temp_mail::suppress_deleted_cf_desk_emails(r.db, &cf_emails);
                }
                r.db.record_audit(
                    "mcp_batch_delete_accounts",
                    "success",
                    &format!("batch deleted {n} accounts"),
                    None,
                );
                Ok::<usize, String>(n)
            })?;

            self.notify_gui_mutation(true, true);
            return Ok(json!({
                "ok": true,
                "action": "batch_delete",
                "deletedCount": deleted,
                "accountIds": aids
            }));
        }

        if action == "batch_patch" {
            let targets = self.select_visible_accounts(args, None, false)?;
            if targets.is_empty() {
                return Err("batch_patch 未匹配到目标账号（请提供 account_ids、emails 或 group_id）".to_string());
            }
            let aids: Vec<i64> = targets.iter().filter_map(|a| a.account_id).collect();

            let has_pw = args.contains_key("password") || args.contains_key("secret");
            let pw_val = args
                .get("password")
                .or_else(|| args.get("secret"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let has_imap = args.contains_key("protocol")
                || args.contains_key("host")
                || args.contains_key("port")
                || args.contains_key("security");
            let proto_opt = args
                .get("protocol")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(ProtocolType::from_str_lossy);
            let host_val = get_opt_str(args, "host");
            let port_val = get_opt_usize(args, "port").unwrap_or(0) as u16;
            let sec_opt = args
                .get("security")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(|s| SecurityMode::from_str_with_port(s, port_val));

            let has_smtp = args.contains_key("smtp_host")
                || args.contains_key("smtp_port")
                || args.contains_key("smtp_security");
            let smtp_host_val = get_opt_str(args, "smtp_host");
            let smtp_port_val = get_opt_usize(args, "smtp_port").unwrap_or(0) as u16;
            let smtp_sec_opt = args
                .get("smtp_security")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(|s| SecurityMode::from_str_with_port(s, smtp_port_val));

            let has_note = args.contains_key("note") && !args["note"].is_null();
            let note_val = get_opt_str(args, "note");
            let clear_oauth = get_opt_bool(args, "clear_oauth_tokens").unwrap_or(false);
            let clear_totp = get_opt_bool(args, "clear_totp").unwrap_or(false);

            let has_cid = args.contains_key("client_id") && !args["client_id"].is_null();
            let cid_val = get_opt_str(args, "client_id");
            let has_tenant = args.contains_key("tenant") && !args["tenant"].is_null();
            let tenant_val = get_opt_str(args, "tenant");

            let patch_req = BatchAccountPatchRequest {
                account_ids: aids.clone(),
                update_imap: has_imap,
                protocol: proto_opt,
                host: host_val,
                port: port_val,
                security: sec_opt,
                update_smtp: has_smtp,
                smtp_host: smtp_host_val,
                smtp_port: smtp_port_val,
                smtp_security: smtp_sec_opt,
                update_secret: has_pw,
                secret: pw_val,
                update_note: has_note,
                note: note_val,
                clear_oauth_tokens: clear_oauth,
                clear_totp,
            };

            let updated = self.with_refs(|r| {
                let cnt = if patch_req.update_imap
                    || patch_req.update_smtp
                    || patch_req.update_secret
                    || patch_req.update_note
                    || patch_req.clear_oauth_tokens
                    || patch_req.clear_totp
                {
                    r.db.batch_patch_accounts(&patch_req)?
                } else {
                    aids.len()
                };

                if has_cid || has_tenant {
                    for &aid in &aids {
                        if let Ok(Some(mut a)) = r.db.get_account(aid) {
                            if has_cid {
                                a.client_id = cid_val.clone();
                            }
                            if has_tenant && !tenant_val.is_empty() {
                                a.tenant = tenant_val.clone();
                            }
                            let _ = r.db.add_accounts(&[a]);
                        }
                    }
                }

                if args.contains_key("proxy_id") {
                    let pid = get_opt_i64(args, "proxy_id").filter(|&p| p > 0);
                    r.db.bind_accounts_proxy(&aids, pid)?;
                    r.route_resolver.reset_ip_loads();
                }
                let gname = get_opt_str(args, "group_name");
                if !gname.is_empty() {
                    r.db.archive_accounts_to_named_group(&gname, &aids)?;
                } else if args.contains_key("group_id") {
                    let gid = get_opt_i64(args, "group_id").filter(|&g| g > 0);
                    r.db.update_accounts_group(&aids, gid)?;
                }
                if let Some(idle_en) = get_opt_bool(args, "realtime_idle") {
                    let _ = r.db.set_accounts_realtime_idle(&aids, idle_en)?;
                }
                clear_all_cached_oauth_tokens();
                Ok::<usize, String>(cnt)
            })?;

            if args.contains_key("recovery_email") {
                let rec = get_opt_str(args, "recovery_email");
                let pairs: Vec<(&str, &str)> =
                    targets.iter().map(|a| (a.email.as_str(), rec.as_str())).collect();
                self.save_recovery_email_entries(&pairs);
            }

            self.notify_gui_mutation(true, true);
            return Ok(json!({
                "ok": true,
                "action": "batch_patch",
                "patchedCount": updated,
                "accountIds": aids
            }));
        }

        if action != "upsert" {
            return Err(format!(
                "不支持的 action '{action}'，可选值：upsert / batch_delete / batch_patch"
            ));
        }

        // 单账号全字段创建或深度更新
        let input_aid = get_opt_i64(args, "account_id").filter(|&id| id > 0);
        let input_email = get_opt_str(args, "email").to_lowercase();

        let existing_opt: Option<EmailAccount> = self.with_refs(|r| {
            if let Some(aid) = input_aid {
                if let Ok(Some(found)) = r.db.get_account(aid) {
                    return Some(found);
                }
            }
            if !input_email.is_empty() {
                if let Ok(list) = r.db.find_accounts_by_email(&input_email) {
                    if let Some(found) = list.into_iter().next() {
                        return Some(found);
                    }
                }
            }
            None
        });

        let email = if !input_email.is_empty() {
            input_email
        } else if let Some(ref ex) = existing_opt {
            ex.email.clone()
        } else {
            return Err("创建账号时必须提供 email 参数".to_string());
        };
        if !email.contains('@') {
            return Err(format!("无效的邮箱地址格式: {email}"));
        }

        let client_id = if args.contains_key("client_id") {
            get_opt_str(args, "client_id")
        } else {
            existing_opt
                .as_ref()
                .map(|a| a.client_id.clone())
                .unwrap_or_default()
        };
        let mut refresh_token = if args.contains_key("refresh_token") {
            get_opt_str(args, "refresh_token")
        } else {
            existing_opt
                .as_ref()
                .map(|a| a.refresh_token.clone())
                .unwrap_or_default()
        };
        if !refresh_token.is_empty() {
            if let Some(rotated) = consume_rotated_unsaved_rt(
                existing_opt.as_ref().and_then(|a| a.account_id),
                &email,
                &refresh_token,
            ) {
                refresh_token = rotated;
            }
        }

        let password = if args.contains_key("password") || args.contains_key("secret") {
            args.get("password")
                .or_else(|| args.get("secret"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        } else {
            existing_opt
                .as_ref()
                .map(|a| a.secret.clone())
                .unwrap_or_default()
        };

        let explicit_provider = get_opt_str(args, "provider");
        let preset_opt = if !explicit_provider.is_empty() {
            lookup_provider_by_hint(&explicit_provider).or_else(|| lookup_provider_by_email(&email))
        } else {
            lookup_provider_by_email(&email)
        };
        let smart_preset = if preset_opt.is_none()
            && existing_opt.is_none()
            && get_opt_str(args, "host").is_empty()
        {
            resolve_email_provider_smart(&email, None)
                .await
                .map(|s| s.preset)
        } else {
            preset_opt.cloned()
        };

        let provider = if !explicit_provider.is_empty() {
            explicit_provider
        } else if let Some(ref ex) = existing_opt {
            ex.provider.clone()
        } else if let Some(ref p) = smart_preset {
            p.key.to_string()
        } else if !client_id.is_empty() && !refresh_token.is_empty() {
            "outlook".to_string()
        } else {
            "custom".to_string()
        };

        let protocol = if args.contains_key("protocol") && !get_opt_str(args, "protocol").is_empty()
        {
            ProtocolType::from_str_lossy(&get_opt_str(args, "protocol"))
        } else if let Some(ref ex) = existing_opt {
            ex.protocol
        } else if !client_id.is_empty()
            && !refresh_token.is_empty()
            && (provider.eq_ignore_ascii_case("outlook") || uuid::Uuid::parse_str(&client_id).is_ok())
        {
            ProtocolType::Graph
        } else {
            ProtocolType::Imap
        };

        let (def_host, def_port, def_sec, def_smtp_h, def_smtp_p, def_smtp_s) =
            if let Some(ref p) = smart_preset {
                let (h, pt, sc) = default_server_for_protocol(p, protocol);
                (
                    h.to_string(),
                    pt,
                    sc,
                    p.smtp_host.to_string(),
                    p.smtp_port,
                    p.smtp_security,
                )
            } else if provider.eq_ignore_ascii_case("outlook") {
                (
                    "outlook.office365.com".to_string(),
                    993,
                    SecurityMode::Ssl,
                    "smtp.office365.com".to_string(),
                    587,
                    SecurityMode::Starttls,
                )
            } else {
                let dom = email.rsplit_once('@').map(|(_, d)| d).unwrap_or("localhost");
                (
                    format!("imap.{dom}"),
                    993,
                    SecurityMode::Ssl,
                    format!("smtp.{dom}"),
                    465,
                    SecurityMode::Ssl,
                )
            };

        let host = if !get_opt_str(args, "host").is_empty() {
            get_opt_str(args, "host")
        } else if let Some(ref ex) = existing_opt.as_ref().filter(|a| !a.host.trim().is_empty()) {
            ex.host.clone()
        } else {
            def_host
        };

        let port = if let Some(pt) = get_opt_usize(args, "port").filter(|&p| p > 0 && p <= 65535) {
            pt as u16
        } else if let Some(ref ex) = existing_opt.as_ref().filter(|a| a.port > 0) {
            ex.port
        } else {
            def_port
        };

        let security = if !get_opt_str(args, "security").is_empty() {
            SecurityMode::from_str_with_port(&get_opt_str(args, "security"), port)
        } else if let Some(ref ex) = existing_opt {
            ex.security
        } else {
            def_sec
        };

        let smtp_host = if args.contains_key("smtp_host") {
            get_opt_str(args, "smtp_host")
        } else if let Some(ref ex) = existing_opt.as_ref().filter(|a| !a.smtp_host.is_empty()) {
            ex.smtp_host.clone()
        } else {
            def_smtp_h
        };

        let smtp_port = if args.contains_key("smtp_port") {
            get_opt_usize(args, "smtp_port").unwrap_or(0) as u16
        } else if let Some(ref ex) = existing_opt.as_ref().filter(|a| a.smtp_port > 0) {
            ex.smtp_port
        } else if smtp_host.is_empty() {
            0
        } else {
            def_smtp_p
        };

        let smtp_security = if !get_opt_str(args, "smtp_security").is_empty() {
            SecurityMode::from_str_with_port(&get_opt_str(args, "smtp_security"), smtp_port)
        } else if let Some(ref ex) = existing_opt {
            ex.smtp_security
        } else {
            def_smtp_s
        };

        let username = if !get_opt_str(args, "username").is_empty() {
            get_opt_str(args, "username")
        } else if let Some(ref ex) = existing_opt.as_ref().filter(|a| !a.username.is_empty()) {
            ex.username.clone()
        } else {
            email.clone()
        };

        let tenant = if !get_opt_str(args, "tenant").is_empty() {
            get_opt_str(args, "tenant")
        } else if let Some(ref ex) = existing_opt.as_ref().filter(|a| !a.tenant.is_empty()) {
            ex.tenant.clone()
        } else {
            "common".to_string()
        };

        let oauth_provider = if args.contains_key("oauth_provider") {
            get_opt_str(args, "oauth_provider")
        } else if let Some(ref ex) = existing_opt.as_ref().filter(|a| !a.oauth_provider.is_empty())
        {
            ex.oauth_provider.clone()
        } else if !client_id.is_empty() && !refresh_token.is_empty() {
            if client_id.ends_with(".apps.googleusercontent.com")
                || provider.eq_ignore_ascii_case("gmail")
            {
                "google".to_string()
            } else {
                "microsoft".to_string()
            }
        } else {
            String::new()
        };

        let totp_secret = if args.contains_key("totp_secret") {
            get_opt_str(args, "totp_secret")
        } else {
            existing_opt
                .as_ref()
                .map(|a| a.totp_secret.clone())
                .unwrap_or_default()
        };

        let proxy_id = if args.contains_key("proxy_id") {
            get_opt_i64(args, "proxy_id").filter(|&p| p > 0)
        } else {
            existing_opt.as_ref().and_then(|a| a.proxy_id)
        };

        let group_id = if args.contains_key("group_id") {
            get_opt_i64(args, "group_id").filter(|&g| g > 0)
        } else {
            existing_opt.as_ref().and_then(|a| a.group_id)
        };

        let realtime_idle = if let Some(b) = get_opt_bool(args, "realtime_idle") {
            b && protocol == ProtocolType::Imap
        } else {
            existing_opt
                .as_ref()
                .map(|a| a.realtime_idle && protocol == ProtocolType::Imap)
                .unwrap_or(false)
        };

        let note = if args.contains_key("note") {
            get_opt_str(args, "note")
        } else {
            existing_opt
                .as_ref()
                .map(|a| a.note.clone())
                .unwrap_or_default()
        };

        let target_aid = input_aid.or_else(|| existing_opt.as_ref().and_then(|a| a.account_id));

        let candidate = EmailAccount {
            account_id: target_aid,
            email: email.clone(),
            provider,
            protocol,
            host,
            port,
            security,
            username,
            secret: password,
            refresh_token,
            client_id,
            tenant,
            oauth_provider,
            smtp_host,
            smtp_port,
            smtp_security,
            proxy_id,
            web_auth_status: existing_opt
                .as_ref()
                .map(|a| a.web_auth_status.clone())
                .unwrap_or_else(|| "not_configured".to_string()),
            totp_secret: totp_secret.clone(),
            has_totp: !totp_secret.trim().is_empty(),
            has_oauth: false,
            realtime_idle,
            note,
            group_id,
            tags: Vec::new(),
            status: existing_opt
                .as_ref()
                .map(|a| a.status)
                .unwrap_or(AccountStatus::Disconnected),
            status_label: String::new(),
            status_detail: existing_opt
                .as_ref()
                .map(|a| a.status_detail.clone())
                .unwrap_or_default(),
            last_fetch_at: existing_opt.as_ref().and_then(|a| a.last_fetch_at.clone()),
            token_refreshed_at: existing_opt
                .as_ref()
                .and_then(|a| a.token_refreshed_at.clone()),
            created_at: None,
            updated_at: None,
        }
        .with_hydrated_flags();

        let group_name = get_opt_str(args, "group_name");
        let has_tags = args.contains_key("tag_names") && args["tag_names"].is_array();
        let tag_names = get_opt_string_vec(args, "tag_names");

        let saved_acc = self.with_refs(|r| {
            let add_res = r.db.add_accounts(std::slice::from_ref(&candidate))?;
            // 若清空了 TOTP 或修改了分组/代理（add_accounts 默认对空 totp 保留旧值），显式覆盖更新
            let saved = if let Some(aid) = target_aid {
                r.db.get_account(aid)?
            } else {
                r.db.find_accounts_by_email(&email)?.into_iter().next()
            }
            .ok_or_else(|| "保存账号后读取失败".to_string())?;
            let sid = saved.account_id.unwrap_or(0);

            if args.contains_key("totp_secret") && totp_secret.trim().is_empty() && !saved.totp_secret.is_empty() {
                let _ = r.db.batch_patch_accounts(&BatchAccountPatchRequest {
                    account_ids: vec![sid],
                    update_imap: false,
                    protocol: None,
                    host: String::new(),
                    port: 0,
                    security: None,
                    update_smtp: false,
                    smtp_host: String::new(),
                    smtp_port: 0,
                    smtp_security: None,
                    update_secret: false,
                    secret: String::new(),
                    update_note: false,
                    note: String::new(),
                    clear_oauth_tokens: false,
                    clear_totp: true,
                });
            }
            if args.contains_key("proxy_id") {
                let _ = r.db.bind_accounts_proxy(&[sid], proxy_id);
            }
            if !group_name.is_empty() {
                let _ = r.db.archive_accounts_to_named_group(&group_name, &[sid]);
            } else if args.contains_key("group_id") {
                let _ = r.db.update_accounts_group(&[sid], group_id);
            }

            if has_tags {
                apply_tag_names_to_account(r.db, sid, &saved.tags, &tag_names)?;
            }

            invalidate_cached_oauth_token(Some(sid), &email);
            crate::icloud_hme::unsuppress_hme_desk_emails(
                r.db,
                r.icloud_hme,
                std::slice::from_ref(&email),
            );
            crate::cf_temp_mail::unsuppress_cf_desk_emails(r.db, std::slice::from_ref(&email));
            r.db.record_audit(
                "mcp_upsert_account",
                "success",
                &format!(
                    "email={} inserted={} updated={}",
                    email, add_res.inserted, add_res.updated
                ),
                Some(sid),
            );
            r.db.get_account(sid)?
                .ok_or_else(|| "读取更新后账号失败".to_string())
        })?;

        if args.contains_key("recovery_email") {
            let rec = get_opt_str(args, "recovery_email");
            self.save_recovery_email_entries(&[(&saved_acc.email, &rec)]);
        }

        let rec_map = self.load_recovery_email_map();
        self.notify_gui_mutation(true, true);

        Ok(json!({
            "ok": true,
            "action": "upsert",
            "created": existing_opt.is_none(),
            "account": format_account_json(&saved_acc, true, &rec_map)
        }))
    }

    // ======================== 6) maildesk_manage_account ========================
    fn tool_manage_account(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let email = get_opt_str(args, "email");
        let account_id = get_opt_i64(args, "account_id");
        let action = {
            let a = get_opt_str(args, "action").to_lowercase();
            if a.is_empty() {
                "update".to_string()
            } else {
                a
            }
        };

        let acc = self.resolve_visible_account(
            account_id,
            if email.is_empty() { None } else { Some(&email) },
        )?;
        let aid = acc
            .account_id
            .ok_or_else(|| "账号缺少有效 ID".to_string())?;

        if action == "delete" {
            let out = self.with_refs(|r| {
                if let Some(ref st) = r.app_state {
                    if let Ok(active) = st.active_fetching_ids.lock() {
                        if active.contains(&aid) {
                            return Err("该账号正在执行收信任务，请等待完成后再删除".to_string());
                        }
                    }
                }
                let is_hme = crate::icloud_hme::is_icloud_hme_alias_account(&acc);
                let is_cf = crate::cf_temp_mail::is_cf_temp_mail_account(&acc);
                let deleted = r.db.delete_accounts(&[aid], &r.paths.eml_dir)?;
                clear_all_cached_oauth_tokens();
                if is_hme {
                    crate::icloud_hme::suppress_deleted_hme_desk_emails(
                        r.db,
                        r.icloud_hme,
                        std::slice::from_ref(&acc.email),
                    );
                }
                if is_cf {
                    crate::cf_temp_mail::suppress_deleted_cf_desk_emails(
                        r.db,
                        std::slice::from_ref(&acc.email),
                    );
                }
                r.db.record_audit(
                    "mcp_delete_account",
                    "success",
                    &format!("deleted account {}", acc.email),
                    Some(aid),
                );
                Ok(json!({
                    "ok": true,
                    "action": "delete",
                    "deleted": deleted,
                    "accountId": aid,
                    "email": acc.email
                }))
            })?;

            self.notify_gui_mutation(true, true);
            return Ok(out);
        }

        if action != "update" {
            return Err(format!(
                "不支持的 action '{action}'，仅支持 'update' 或 'delete'"
            ));
        }

        let has_note = args.contains_key("note") && !args["note"].is_null();
        let note_val = get_opt_str(args, "note");
        let group_name_opt = args
            .get("group_name")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let group_id_opt = get_opt_i64(args, "group_id");
        let has_tags = args.contains_key("tag_names") && args["tag_names"].is_array();
        let tag_names = get_opt_string_vec(args, "tag_names");
        let idle_opt = get_opt_bool(args, "realtime_idle");

        let rec_map = self.load_recovery_email_map();
        let out = self.with_refs(|r| {
            if has_note {
                r.db.update_account_note(aid, &note_val)?;
            }
            if let Some(ref gname) = group_name_opt {
                r.db.archive_accounts_to_named_group(gname, &[aid])?;
            } else if let Some(gid) = group_id_opt {
                if gid <= 0 {
                    r.db.update_accounts_group(&[aid], None)?;
                } else {
                    let exists = r
                        .db
                        .list_groups()?
                        .iter()
                        .any(|g| g.group_id == Some(gid));
                    if !exists {
                        return Err(format!("目标分组 ID {gid} 不存在"));
                    }
                    r.db.update_accounts_group(&[aid], Some(gid))?;
                }
            }
            if args.contains_key("proxy_id") {
                let pid = get_opt_i64(args, "proxy_id").filter(|&p| p > 0);
                r.db.bind_accounts_proxy(&[aid], pid)?;
                r.route_resolver.reset_ip_loads();
            }
            if let Some(idle_en) = idle_opt {
                r.db.set_account_realtime_idle(aid, idle_en)?;
            }
            if has_tags {
                apply_tag_names_to_account(r.db, aid, &acc.tags, &tag_names)?;
            }

            let updated_acc = r
                .db
                .get_account(aid)?
                .ok_or_else(|| "读取更新后的账号失败".to_string())?;
            Ok(json!({
                "ok": true,
                "action": "update",
                "account": format_account_json(&updated_acc, true, &rec_map)
            }))
        })?;

        self.notify_gui_mutation(true, idle_opt.is_some());
        Ok(out)
    }

    // ======================== 7) maildesk_list_groups_and_tags ========================
    fn tool_list_groups_and_tags(&self) -> Result<Value, String> {
        let (hme_active, cf_active) = self.visible_flags();
        self.with_refs(|r| {
            let (_total_visible, counts_by_gid) =
                r.db.count_visible_accounts_by_group(hme_active, cf_active)?;
            let ungrouped_count = counts_by_gid.get(&None).copied().unwrap_or(0);
            let groups = r.db.list_groups()?;
            let group_items: Vec<Value> = groups
                .into_iter()
                .map(|g| {
                    let cnt = g
                        .group_id
                        .and_then(|gid| counts_by_gid.get(&Some(gid)).copied())
                        .unwrap_or(0);
                    json!({
                        "groupId": g.group_id,
                        "parentId": g.parent_id,
                        "name": g.name,
                        "accountCount": cnt
                    })
                })
                .collect();
            let tags = r.db.list_tags()?;
            Ok(json!({
                "ok": true,
                "ungroupedAccountCount": ungrouped_count,
                "groups": group_items,
                "tags": tags
            }))
        })
    }

    // ======================== 8) maildesk_manage_groups_and_tags ========================
    fn tool_manage_groups_and_tags(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let action = get_opt_str(args, "action").to_lowercase();
        let out = match action.as_str() {
            "create_group" => {
                let name = get_opt_str(args, "name");
                if name.is_empty() {
                    return Err("create_group 需要提供分组名称 name".to_string());
                }
                let parent_id = get_opt_i64(args, "parent_id").filter(|&p| p > 0);
                let gid = self.with_refs(|r| r.db.create_group(&name, parent_id))?;
                json!({ "ok": true, "action": "create_group", "groupId": gid, "name": name, "parentId": parent_id })
            }
            "rename_group" => {
                let gid = get_opt_i64(args, "group_id")
                    .filter(|&g| g > 0)
                    .ok_or_else(|| "rename_group 需要提供有效的 group_id".to_string())?;
                let name = get_opt_str(args, "name");
                if name.is_empty() {
                    return Err("rename_group 需要提供新分组名称 name".to_string());
                }
                self.with_refs(|r| r.db.rename_group(gid, &name))?;
                json!({ "ok": true, "action": "rename_group", "groupId": gid, "name": name })
            }
            "delete_group" => {
                let gid = get_opt_i64(args, "group_id")
                    .filter(|&g| g > 0)
                    .ok_or_else(|| "delete_group 需要提供有效的 group_id".to_string())?;
                self.with_refs(|r| r.db.delete_group(gid))?;
                json!({ "ok": true, "action": "delete_group", "groupId": gid })
            }
            "create_tag" => {
                let name = get_opt_str(args, "name");
                if name.is_empty() {
                    return Err("create_tag 需要提供标签名称 name".to_string());
                }
                let color = {
                    let c = get_opt_str(args, "color");
                    if c.is_empty() {
                        "#3b82f6".to_string()
                    } else {
                        c
                    }
                };
                let tid = self.with_refs(|r| r.db.create_tag(&name, &color))?;
                json!({ "ok": true, "action": "create_tag", "tagId": tid, "name": name, "color": color })
            }
            "delete_tag" => {
                let tid = get_opt_i64(args, "tag_id")
                    .filter(|&t| t > 0)
                    .ok_or_else(|| "delete_tag 需要提供有效的 tag_id".to_string())?;
                self.with_refs(|r| r.db.delete_tag(tid))?;
                json!({ "ok": true, "action": "delete_tag", "tagId": tid })
            }
            "assign_tag" | "unassign_tag" => {
                let is_assign = action == "assign_tag";
                let targets = self.select_visible_accounts(args, None, false)?;
                if targets.is_empty() {
                    return Err(format!("{action} 需要通过 account_ids 或 emails 指定目标账号"));
                }
                let aids: Vec<i64> = targets.iter().filter_map(|a| a.account_id).collect();
                let tid = if let Some(id) = get_opt_i64(args, "tag_id").filter(|&t| t > 0) {
                    id
                } else {
                    let tname = get_opt_str(args, "name");
                    if tname.is_empty() {
                        return Err(format!("{action} 需要提供 tag_id 或标签名 name"));
                    }
                    self.with_refs(|r| -> Result<i64, String> {
                        if let Some(found) = r
                            .db
                            .list_tags()?
                            .into_iter()
                            .find(|t| t.name.eq_ignore_ascii_case(&tname))
                            .and_then(|t| t.tag_id)
                        {
                            Ok(found)
                        } else if is_assign {
                            r.db.create_tag(&tname, "#3b82f6")
                        } else {
                            Err(format!("未找到名为 '{tname}' 的标签"))
                        }
                    })?
                };
                self.with_refs(|r| r.db.assign_tag(&aids, tid, is_assign))?;
                json!({
                    "ok": true,
                    "action": action,
                    "tagId": tid,
                    "accountCount": aids.len(),
                    "accountIds": aids
                })
            }
            other => {
                return Err(format!(
                    "不支持的 action '{other}'，可选值：create_group / rename_group / delete_group / create_tag / delete_tag / assign_tag / unassign_tag"
                ));
            }
        };

        self.notify_gui_mutation(true, false);
        Ok(out)
    }

    // ======================== 9) maildesk_check_account_alive ========================
    async fn tool_check_account_alive(
        &self,
        ent: &EnterpriseSettings,
        args: &Map<String, Value>,
    ) -> Result<Value, String> {
        let discover_raw = get_opt_str(args, "discover_domain_email");
        let probe_smtp = get_opt_bool(args, "probe_smtp").unwrap_or(false);

        let domain_discovery = if !discover_raw.is_empty() {
            let probe_email = if discover_raw.contains('@') {
                discover_raw.clone()
            } else {
                format!("postmaster@{}", discover_raw.trim_start_matches('@'))
            };
            let proxy = self.with_refs(|r| {
                if ent.proxy_fetch_enabled {
                    r.db.list_proxies()
                        .ok()
                        .and_then(|list| list.into_iter().find(|p| p.enabled))
                } else {
                    None
                }
            });
            match resolve_email_provider_smart(&probe_email, proxy.as_ref()).await {
                Some(sug) => json!({
                    "found": true,
                    "input": discover_raw,
                    "source": sug.source,
                    "matchedMx": sug.matched_mx,
                    "preset": sug.preset
                }),
                None => {
                    // 回退尝试直接端口探测 IMAP 服务器
                    let dom = probe_email
                        .rsplit_once('@')
                        .map(|(_, d)| d)
                        .unwrap_or("")
                        .to_string();
                    let dummy_acc = EmailAccount {
                        account_id: None,
                        email: probe_email.clone(),
                        provider: "custom".to_string(),
                        protocol: ProtocolType::Imap,
                        host: String::new(),
                        port: 993,
                        security: SecurityMode::Ssl,
                        username: probe_email,
                        secret: String::new(),
                        refresh_token: String::new(),
                        client_id: String::new(),
                        tenant: "common".to_string(),
                        oauth_provider: String::new(),
                        smtp_host: String::new(),
                        smtp_port: 0,
                        smtp_security: SecurityMode::Ssl,
                        proxy_id: None,
                        web_auth_status: String::new(),
                        totp_secret: String::new(),
                        has_totp: false,
                        has_oauth: false,
                        realtime_idle: false,
                        note: String::new(),
                        group_id: None,
                        tags: Vec::new(),
                        status: AccountStatus::Disconnected,
                        status_label: String::new(),
                        status_detail: String::new(),
                        last_fetch_at: None,
                        token_refreshed_at: None,
                        created_at: None,
                        updated_at: None,
                    };
                    match discover_custom_imap(&dummy_acc, proxy.as_ref()).await {
                        Ok((h, p, sec)) => json!({
                            "found": true,
                            "input": discover_raw,
                            "source": "tcp_imap_probe",
                            "domain": dom,
                            "imapHost": h,
                            "imapPort": p,
                            "imapSecurity": sec.as_str()
                        }),
                        Err(e) => json!({
                            "found": false,
                            "input": discover_raw,
                            "error": e
                        }),
                    }
                }
            }
        } else {
            Value::Null
        };

        let mut targets = self.select_visible_accounts(args, Some("all"), false)?;
        if targets.is_empty() {
            if !domain_discovery.is_null() {
                return Ok(json!({
                    "ok": true,
                    "domainDiscovery": domain_discovery,
                    "checkedCount": 0,
                    "aliveCount": 0,
                    "items": []
                }));
            }
            return Err("请至少提供 email、account_id、emails、group_id、all=true 或 discover_domain_email 参数".to_string());
        }
        targets.truncate(100);

        let (db, _, _, rr, _) = self.clone_core_handles();
        let throttle = Arc::new(ComplianceThrottle::new(
            ent.ip_concurrency,
            ent.login_interval_min,
            ent.login_interval_max,
        ));
        let sem = Arc::new(Semaphore::new(10));
        let mut handles = Vec::with_capacity(targets.len());

        for acc in targets {
            let sem_c = sem.clone();
            let db_c = db.clone();
            let rr_c = rr.clone();
            let th_c = throttle.clone();
            handles.push(tokio::spawn(async move {
                let _p = sem_c.acquire_owned().await.ok();
                let acc_for_smtp = acc.clone();
                let item = check_single_account_alive(&db_c, &rr_c, &th_c, acc).await;
                let mut val = serde_json::to_value(&item).unwrap_or_else(|_| json!({}));
                if probe_smtp
                    && !crate::icloud_hme::is_icloud_hme_alias_account(&acc_for_smtp)
                    && !crate::cf_temp_mail::is_cf_temp_mail_account(&acc_for_smtp)
                {
                    if let Ok(route) = rr_c.resolve(&db_c, &acc_for_smtp) {
                        let (st, det) = send_smtp_probe(
                            &acc_for_smtp,
                            &acc_for_smtp.email,
                            false,
                            route.proxy.as_ref(),
                        )
                        .await;
                        if let Some(m) = val.as_object_mut() {
                            m.insert("smtpOk".to_string(), json!(st.is_success()));
                            m.insert("smtpStatus".to_string(), json!(st.as_str()));
                            m.insert("smtpDetail".to_string(), json!(det));
                        }
                    }
                }
                (item.category == "alive", val)
            }));
        }

        let mut items = Vec::with_capacity(handles.len());
        let mut alive_count = 0usize;
        for h in handles {
            if let Ok((is_alive, val)) = h.await {
                if is_alive {
                    alive_count += 1;
                }
                items.push(val);
            }
        }

        self.notify_gui_mutation(true, false);

        Ok(json!({
            "ok": true,
            "checkedCount": items.len(),
            "aliveCount": alive_count,
            "domainDiscovery": domain_discovery,
            "items": items
        }))
    }

    // ======================== 10) maildesk_oauth_tokens ========================
    async fn tool_oauth_tokens(
        &self,
        ent: &EnterpriseSettings,
        args: &Map<String, Value>,
    ) -> Result<Value, String> {
        let action = {
            let a = get_opt_str(args, "action").to_lowercase();
            if a.is_empty() {
                "refresh".to_string()
            } else {
                a
            }
        };

        match action.as_str() {
            "refresh" => {
                let mut targets = self.select_visible_accounts(args, Some("all_oauth"), false)?;
                targets.retain(|a| a.has_oauth);
                if targets.is_empty() {
                    return Err("未找到配置了 OAuth2 (Client ID + Refresh Token) 的目标邮箱账号".to_string());
                }
                targets.truncate(50);

                let (db, _, logger, rr, _) = self.clone_core_handles();
                let throttle = Arc::new(ComplianceThrottle::new(
                    ent.ip_concurrency,
                    ent.login_interval_min,
                    ent.login_interval_max,
                ));
                let sem = Arc::new(Semaphore::new(8));
                let mut handles = Vec::with_capacity(targets.len());

                for acc in targets {
                    invalidate_cached_oauth_token(acc.account_id, &acc.email);
                    let sem_c = sem.clone();
                    let db_c = db.clone();
                    let rr_c = rr.clone();
                    let th_c = throttle.clone();
                    let lg_c = logger.clone();
                    handles.push(tokio::spawn(async move {
                        let _p = sem_c.acquire_owned().await.ok();
                        execute_single_account_token_refresh(&db_c, &rr_c, &th_c, &lg_c, acc).await
                    }));
                }

                let mut items = Vec::with_capacity(handles.len());
                let mut succeeded = 0usize;
                let mut rotated_count = 0usize;
                let mut failed = 0usize;

                for h in handles {
                    if let Ok(it) = h.await {
                        if it.ok {
                            succeeded += 1;
                            if it.rotated {
                                rotated_count += 1;
                            }
                        } else {
                            failed += 1;
                        }
                        items.push(json!({
                            "accountId": it.account_id,
                            "email": it.email,
                            "ok": it.ok,
                            "rotated": it.rotated,
                            "accessToken": it.access_token,
                            "access_token": it.access_token,
                            "expiresIn": it.expires_in,
                            "expires_in": it.expires_in,
                            "refreshToken": it.refresh_token,
                            "refresh_token": it.refresh_token,
                            "channel": it.channel,
                            "refreshedAt": it.refreshed_at,
                            "error": it.error
                        }));
                    }
                }

                self.notify_gui_mutation(true, false);
                Ok(json!({
                    "ok": true,
                    "action": "refresh",
                    "total": items.len(),
                    "succeeded": succeeded,
                    "rotatedCount": rotated_count,
                    "failed": failed,
                    "items": items
                }))
            }

            "start_device_code" => {
                let open_browser = get_opt_bool(args, "open_browser").unwrap_or(false);
                let account_id = get_opt_i64(args, "account_id").filter(|&id| id > 0);
                let email = get_opt_str(args, "email");

                if account_id.is_some() || !email.is_empty() {
                    let acc = self.resolve_visible_account(
                        account_id,
                        if email.is_empty() { None } else { Some(&email) },
                    )?;
                    let proxy = self.with_refs(|r| {
                        r.route_resolver
                            .resolve(r.db, &acc)
                            .ok()
                            .and_then(|rt| rt.proxy)
                    });
                    let ch = start_microsoft_device_code(&acc, proxy.as_ref()).await?;
                    if open_browser {
                        let url = ch
                            .verification_uri_complete
                            .as_deref()
                            .unwrap_or(&ch.verification_uri);
                        let _ = open::that(url);
                    }
                    return Ok(json!({
                        "ok": true,
                        "action": "start_device_code",
                        "accountId": acc.account_id,
                        "email": acc.email,
                        "clientId": if acc.client_id.trim().is_empty() { DEFAULT_MS_PUBLIC_CLIENT_ID } else { acc.client_id.trim() },
                        "tenant": acc.tenant,
                        "challenge": ch
                    }));
                }

                let cid = {
                    let c = get_opt_str(args, "client_id");
                    if c.is_empty() {
                        DEFAULT_MS_PUBLIC_CLIENT_ID.to_string()
                    } else {
                        c
                    }
                };
                let tenant = {
                    let t = get_opt_str(args, "tenant");
                    if t.is_empty() {
                        "common".to_string()
                    } else {
                        t
                    }
                };
                let proxy = get_opt_i64(args, "proxy_id")
                    .filter(|&p| p > 0)
                    .and_then(|pid| self.with_refs(|r| r.db.get_proxy(pid).ok().flatten()));

                let ch = request_microsoft_device_code_headless(
                    &cid,
                    &tenant,
                    proxy.as_ref(),
                    open_browser,
                )
                .await?;
                Ok(json!({
                    "ok": true,
                    "action": "start_device_code",
                    "clientId": cid,
                    "tenant": tenant,
                    "challenge": ch
                }))
            }

            "poll_device_code" => {
                let device_code = get_opt_str(args, "device_code");
                if device_code.is_empty() {
                    return Err("poll_device_code 必须提供 device_code 参数".to_string());
                }
                let account_id = get_opt_i64(args, "account_id").filter(|&id| id > 0);
                let email = get_opt_str(args, "email");

                // 已有账号重授权模式
                if account_id.is_some() || !email.is_empty() {
                    let acc = self.resolve_visible_account(
                        account_id,
                        if email.is_empty() { None } else { Some(&email) },
                    )?;
                    let aid = acc.account_id.unwrap_or(0);
                    let proxy = self.with_refs(|r| {
                        r.route_resolver
                            .resolve(r.db, &acc)
                            .ok()
                            .and_then(|rt| rt.proxy)
                    });
                    if let Some(new_rt) =
                        poll_microsoft_device_code_once(&acc, &device_code, proxy.as_ref()).await?
                    {
                        self.with_refs(|r| r.db.update_refresh_token(aid, &new_rt))?;
                        invalidate_cached_oauth_token(Some(aid), &acc.email);
                        self.notify_gui_mutation(true, true);
                        return Ok(json!({
                            "ok": true,
                            "action": "poll_device_code",
                            "authorized": true,
                            "pending": false,
                            "accountId": aid,
                            "email": acc.email,
                            "refreshToken": new_rt
                        }));
                    }
                    return Ok(json!({
                        "ok": true,
                        "action": "poll_device_code",
                        "authorized": false,
                        "pending": true
                    }));
                }

                // 独立新账号设备码授权并自动创建/更新入库
                let cid = {
                    let c = get_opt_str(args, "client_id");
                    if c.is_empty() {
                        DEFAULT_MS_PUBLIC_CLIENT_ID.to_string()
                    } else {
                        c
                    }
                };
                let tenant = {
                    let t = get_opt_str(args, "tenant");
                    if t.is_empty() {
                        "common".to_string()
                    } else {
                        t
                    }
                };
                let proxy_id = get_opt_i64(args, "proxy_id").filter(|&p| p > 0);
                let proxy = proxy_id
                    .and_then(|pid| self.with_refs(|r| r.db.get_proxy(pid).ok().flatten()));

                let Some(outcome): Option<OAuthAuthorizationOutcome> =
                    poll_standalone_microsoft_device_code(
                        &cid,
                        &tenant,
                        &device_code,
                        proxy.as_ref(),
                    )
                    .await?
                else {
                    return Ok(json!({
                        "ok": true,
                        "action": "poll_device_code",
                        "authorized": false,
                        "pending": true
                    }));
                };

                if outcome.email.trim().is_empty() || !outcome.email.contains('@') {
                    return Err("设备码授权已完成，但未能从 Microsoft 令牌中解析出邮箱地址".to_string());
                }

                let group_id = get_opt_i64(args, "group_id").filter(|&g| g > 0);
                let group_name = get_opt_str(args, "group_name");

                let new_acc = EmailAccount {
                    account_id: None,
                    email: outcome.email.trim().to_lowercase(),
                    provider: "outlook".to_string(),
                    protocol: ProtocolType::Graph,
                    host: "outlook.office365.com".to_string(),
                    port: 993,
                    security: SecurityMode::Ssl,
                    username: outcome.email.trim().to_lowercase(),
                    secret: String::new(),
                    refresh_token: outcome.refresh_token.clone(),
                    client_id: outcome.client_id.clone(),
                    tenant: outcome.tenant.clone(),
                    oauth_provider: "microsoft".to_string(),
                    smtp_host: "smtp.office365.com".to_string(),
                    smtp_port: 587,
                    smtp_security: SecurityMode::Starttls,
                    proxy_id,
                    web_auth_status: "not_configured".to_string(),
                    totp_secret: String::new(),
                    has_totp: false,
                    has_oauth: true,
                    realtime_idle: false,
                    note: String::new(),
                    group_id,
                    tags: Vec::new(),
                    status: AccountStatus::Success,
                    status_label: "正常".to_string(),
                    status_detail: "已完成 Microsoft 设备码 OAuth2 授权".to_string(),
                    last_fetch_at: None,
                    token_refreshed_at: Some(chrono::Utc::now().to_rfc3339()),
                    created_at: None,
                    updated_at: None,
                };

                let saved = self.with_refs(|r| -> Result<EmailAccount, String> {
                    r.db.add_accounts(std::slice::from_ref(&new_acc))?;
                    let acc = r
                        .db
                        .find_accounts_by_email(&new_acc.email)?
                        .into_iter()
                        .next()
                        .ok_or_else(|| "保存设备码授权账号失败".to_string())?;
                    if !group_name.is_empty() {
                        if let Some(aid) = acc.account_id {
                            let _ = r.db.archive_accounts_to_named_group(&group_name, &[aid]);
                        }
                    }
                    clear_all_cached_oauth_tokens();
                    Ok(acc)
                })?;

                self.notify_gui_mutation(true, true);
                let rec_map = self.load_recovery_email_map();
                Ok(json!({
                    "ok": true,
                    "action": "poll_device_code",
                    "authorized": true,
                    "pending": false,
                    "account": format_account_json(&saved, true, &rec_map)
                }))
            }

            other => Err(format!(
                "不支持的 action '{other}'，可选值：refresh / start_device_code / poll_device_code"
            )),
        }
    }

    // ======================== 11) maildesk_get_verification_code ========================
    async fn tool_get_verification_code(
        &self,
        ent: &EnterpriseSettings,
        args: &Map<String, Value>,
    ) -> Result<Value, String> {
        let email_q = get_opt_str(args, "email").to_lowercase();
        let to_sub = get_opt_str(args, "to").to_lowercase();
        let want_refresh = get_opt_bool(args, "refresh").unwrap_or(false);
        let sender_kw = get_opt_str(args, "sender").to_lowercase();
        let subject_kw = get_opt_str(args, "subject").to_lowercase();
        let before_delim = args
            .get("before")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let after_delim = args
            .get("after")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let (hme_active, cf_active) = self.visible_flags();
        let matched_acc: Option<EmailAccount> =
            self.with_refs(|r| -> Result<Option<EmailAccount>, String> {
                if !email_q.is_empty() {
                    Ok(r.db
                        .find_accounts_by_email(&email_q)?
                        .into_iter()
                        .find(|a| is_account_visible_with_plugins(a, hme_active, cf_active)))
                } else if !to_sub.is_empty() {
                    let exact = r
                        .db
                        .find_accounts_by_email(&to_sub)?
                        .into_iter()
                        .find(|a| is_account_visible_with_plugins(a, hme_active, cf_active));
                    if exact.is_some() {
                        Ok(exact)
                    } else {
                        let sub_domain = to_sub.rsplit_once('@').map(|(_, d)| d).unwrap_or("");
                        let light_hit = r
                            .db
                            .list_accounts_lightweight()?
                            .into_iter()
                            .filter(|a| is_account_visible_with_plugins(a, hme_active, cf_active))
                            .find(|a| {
                                a.email
                                    .rsplit_once('@')
                                    .map(|(_, d)| d.eq_ignore_ascii_case(sub_domain))
                                    .unwrap_or(false)
                            });
                        match light_hit {
                            Some(light) => match light.account_id {
                                Some(aid) => Ok(r.db.get_account(aid)?.or(Some(light))),
                                None => Ok(Some(light)),
                            },
                            None => Ok(None),
                        }
                    }
                } else {
                    Ok(None)
                }
            })?;

        if !email_q.is_empty() && matched_acc.is_none() {
            return Err(format!("未找到指定的邮箱账号: {email_q}"));
        }

        if want_refresh {
            if let Some(ref acc) = matched_acc {
                let (_, mutated) = self.sync_single_account_with_req(ent, acc.clone(), None).await;
                if mutated {
                    self.notify_gui_mutation(false, false);
                }
            }
        }

        let target_aid = if !email_q.is_empty() {
            matched_acc.as_ref().and_then(|a| a.account_id)
        } else {
            None
        };

        self.with_refs(|r| {
            let rows = r.db.iter_messages_for_filter_with_plugins(
                target_aid,
                300,
                hme_active,
                cf_active,
            )?;

            for (sum, text_body, _html) in rows {
                if !to_sub.is_empty() {
                    let hit_to = sum.catch_all_recipient.to_lowercase() == to_sub
                        || sum.recipients.iter().any(|rcpt| rcpt.to_lowercase() == to_sub);
                    if !hit_to {
                        continue;
                    }
                }
                if !sender_kw.is_empty()
                    && !format!("{} {}", sum.sender, sum.sender_name)
                        .to_lowercase()
                        .contains(&sender_kw)
                {
                    continue;
                }
                if !subject_kw.is_empty() && !sum.subject.to_lowercase().contains(&subject_kw) {
                    continue;
                }

                let matches = if !before_delim.trim().is_empty() || !after_delim.trim().is_empty() {
                    extract_between_delimiters(
                        &format!("{}\n{}", sum.subject, text_body),
                        &before_delim,
                        &after_delim,
                    )
                } else {
                    sum.matched_values.clone()
                };

                let code = matches.first().cloned().unwrap_or_default();
                let link = sum.action_links.first().cloned().unwrap_or_default();
                if code.is_empty()
                    && link.is_empty()
                    && (!before_delim.is_empty() || !after_delim.is_empty())
                {
                    continue;
                }
                if !code.is_empty() || !link.is_empty() {
                    return Ok(json!({
                        "ok": true,
                        "found": true,
                        "email": sum.account_email,
                        "catchAllRecipient": sum.catch_all_recipient,
                        "code": code,
                        "matches": matches,
                        "actionLink": link,
                        "actionLinks": sum.action_links,
                        "subject": sum.subject,
                        "sender": sum.sender,
                        "folder": sum.folder,
                        "receivedAt": sum.received_at.unwrap_or(sum.created_at),
                        "messageId": sum.message_id
                    }));
                }
            }

            Ok(json!({
                "ok": true,
                "found": false,
                "code": "",
                "matches": [],
                "actionLink": "",
                "actionLinks": []
            }))
        })
    }

    // ======================== 12) maildesk_get_totp_code ========================
    fn tool_get_totp_code(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let raw_secret = get_opt_str(args, "secret");
        if !raw_secret.is_empty() {
            let preview = generate_totp_preview(&raw_secret)?;
            return Ok(json!({
                "ok": true,
                "source": "raw_secret",
                "code": preview.code,
                "remainingSeconds": preview.remaining_seconds,
                "period": preview.period
            }));
        }

        if get_opt_bool(args, "all_totp").unwrap_or(false) {
            let accounts = self.select_visible_accounts(args, Some("all_totp"), true)?;
            let mut items = Vec::new();
            for acc in accounts {
                if acc.totp_secret.trim().is_empty() {
                    continue;
                }
                if let Ok(p) = generate_totp_preview(&acc.totp_secret) {
                    items.push(json!({
                        "accountId": acc.account_id,
                        "email": acc.email,
                        "code": p.code,
                        "remainingSeconds": p.remaining_seconds,
                        "period": p.period,
                        "totpSecret": acc.totp_secret
                    }));
                }
            }
            return Ok(json!({
                "ok": true,
                "count": items.len(),
                "items": items
            }));
        }

        let email = get_opt_str(args, "email");
        let account_id = get_opt_i64(args, "account_id");
        let acc = self.resolve_visible_account(
            account_id,
            if email.is_empty() { None } else { Some(&email) },
        )?;
        let preview = generate_totp_preview(&acc.totp_secret)?;
        Ok(json!({
            "ok": true,
            "accountId": acc.account_id,
            "email": acc.email,
            "code": preview.code,
            "remainingSeconds": preview.remaining_seconds,
            "period": preview.period,
            "totpSecret": acc.totp_secret
        }))
    }

    // ======================== 13) maildesk_fetch_emails ========================
    async fn tool_fetch_emails(
        &self,
        ent: &EnterpriseSettings,
        args: &Map<String, Value>,
    ) -> Result<Value, String> {
        let mut targets = self.select_visible_accounts(args, Some("all"), true)?;
        if targets.is_empty() {
            return Err("未找到可同步的目标邮箱账号".to_string());
        }
        targets.truncate(200);

        let override_folders = get_opt_string_vec(args, "folders");
        let override_max = get_opt_usize(args, "max_messages").filter(|&m| m > 0);
        let override_days = get_opt_usize(args, "recent_days");
        let override_rescue = get_opt_bool(args, "rescue_junk_to_inbox");
        let has_override = !override_folders.is_empty()
            || override_max.is_some()
            || override_days.is_some()
            || override_rescue.is_some();

        let custom_req_opt = if has_override {
            let mut req = build_fetch_request_from_settings(ent);
            if !override_folders.is_empty() {
                req.folders = override_folders;
            }
            if let Some(m) = override_max {
                req.max_messages = m.clamp(1, 500);
            }
            if let Some(d) = override_days {
                req.recent_days = d as u32;
            }
            if let Some(rj) = override_rescue {
                req.rescue_junk_to_inbox = rj;
            }
            Some(Arc::new(req))
        } else {
            None
        };

        let (hme_active, cf_active) = self.visible_flags();
        let concurrency = (ent.ip_concurrency * 4).clamp(4, 16);
        let sem = Arc::new(Semaphore::new(concurrency));
        let mut handles = Vec::with_capacity(targets.len());

        for acc in targets {
            let sem_c = sem.clone();
            let eng = self.clone();
            let ent_c = ent.clone();
            let req_c = custom_req_opt.clone();
            handles.push(tokio::spawn(async move {
                let _p = sem_c.acquire_owned().await.ok();
                let aid = acc.account_id.unwrap_or(0);
                let (summary, mutated) = eng
                    .sync_single_account_with_req(&ent_c, acc, req_c.as_deref())
                    .await;
                let (latest_code, latest_link, latest_subject) = eng.with_refs(|r| {
                    let msgs = r
                        .db
                        .list_messages_with_plugins(Some(aid), 5, hme_active, cf_active)
                        .unwrap_or_default();
                    let code = msgs
                        .iter()
                        .flat_map(|m| m.matched_values.iter())
                        .next()
                        .cloned()
                        .unwrap_or_default();
                    let link = msgs
                        .iter()
                        .flat_map(|m| m.action_links.iter())
                        .next()
                        .cloned()
                        .unwrap_or_default();
                    let subj = msgs.first().map(|m| m.subject.clone()).unwrap_or_default();
                    (code, link, subj)
                });
                (
                    summary.inserted_count,
                    mutated,
                    json!({
                        "accountId": summary.account_id,
                        "email": summary.email,
                        "status": summary.status.as_str(),
                        "statusLabel": summary.status_label,
                        "detail": summary.detail,
                        "fetchedCount": summary.fetched_count,
                        "insertedCount": summary.inserted_count,
                        "latestCode": latest_code,
                        "latestActionLink": latest_link,
                        "latestSubject": latest_subject
                    }),
                )
            }));
        }

        let mut results = Vec::with_capacity(handles.len());
        let mut total_inserted = 0usize;
        let mut any_mutated = false;

        for h in handles {
            if let Ok((ins, mut_flag, item_val)) = h.await {
                total_inserted += ins;
                if mut_flag {
                    any_mutated = true;
                }
                results.push(item_val);
            }
        }

        if any_mutated {
            self.notify_gui_mutation(true, false);
        }

        Ok(json!({
            "ok": true,
            "totalSynced": results.len(),
            "totalInserted": total_inserted,
            "results": results
        }))
    }

    // ======================== 14) maildesk_list_messages ========================
    fn tool_list_messages(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let email = get_opt_str(args, "email");
        let account_id = get_opt_i64(args, "account_id");
        let to_filter = get_opt_str(args, "to").to_lowercase();
        let folder_filter = get_opt_str(args, "folder").to_lowercase();
        let unread_only = get_opt_bool(args, "unread_only").unwrap_or(false);
        let starred_only = get_opt_bool(args, "starred_only").unwrap_or(false);
        let has_code_only = get_opt_bool(args, "has_code_only").unwrap_or(false);
        let sender_kw = get_opt_str(args, "sender").to_lowercase();
        let subject_kw = get_opt_str(args, "subject").to_lowercase();
        let offset = get_opt_usize(args, "offset").unwrap_or(0);
        let limit = get_opt_usize(args, "limit").unwrap_or(20).clamp(1, 500);

        let target_aid = if account_id.is_some() || !email.is_empty() {
            let acc = self.resolve_visible_account(
                account_id,
                if email.is_empty() { None } else { Some(&email) },
            )?;
            acc.account_id
        } else {
            None
        };

        let has_extra_filters = !to_filter.is_empty()
            || !folder_filter.is_empty()
            || unread_only
            || starred_only
            || has_code_only
            || !sender_kw.is_empty()
            || !subject_kw.is_empty();
        let need = offset.saturating_add(limit);
        let fetch_cap = if has_extra_filters {
            (need * 6).max(600)
        } else {
            need
        };

        let (hme_active, cf_active) = self.visible_flags();
        self.with_refs(|r| {
            let mut list =
                r.db.list_messages_with_plugins(target_aid, fetch_cap, hme_active, cf_active)?;

            list.retain(|m| {
                if !to_filter.is_empty() {
                    let hit = m.catch_all_recipient.to_lowercase().contains(&to_filter)
                        || m.recipients
                            .iter()
                            .any(|rcpt| rcpt.to_lowercase().contains(&to_filter));
                    if !hit {
                        return false;
                    }
                }
                if !folder_filter.is_empty() {
                    let folder_low = m.folder.to_lowercase();
                    let kind = classify_folder_kind(&m.folder);
                    if folder_low != folder_filter
                        && kind != folder_filter
                        && !folder_low.contains(&folder_filter)
                    {
                        return false;
                    }
                }
                if unread_only && m.is_read {
                    return false;
                }
                if starred_only && !m.is_starred {
                    return false;
                }
                if has_code_only && m.matched_values.is_empty() && m.action_links.is_empty() {
                    return false;
                }
                if !sender_kw.is_empty()
                    && !format!("{} {}", m.sender, m.sender_name)
                        .to_lowercase()
                        .contains(&sender_kw)
                {
                    return false;
                }
                if !subject_kw.is_empty() && !m.subject.to_lowercase().contains(&subject_kw) {
                    return false;
                }
                true
            });

            let page: Vec<_> = list.into_iter().skip(offset).take(limit).collect();
            Ok(json!({
                "ok": true,
                "offset": offset,
                "limit": limit,
                "count": page.len(),
                "messages": page
            }))
        })
    }

    // ======================== 15) maildesk_search_messages ========================
    fn tool_search_messages(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let query = get_opt_str(args, "query");
        if query.trim().is_empty() {
            return Err("缺少全文检索关键词 query 参数".to_string());
        }
        let email = get_opt_str(args, "email");
        let account_id = get_opt_i64(args, "account_id");
        let limit = get_opt_usize(args, "limit").unwrap_or(50).clamp(1, 200);

        let target_aid = if account_id.is_some() || !email.is_empty() {
            let acc = self.resolve_visible_account(
                account_id,
                if email.is_empty() { None } else { Some(&email) },
            )?;
            acc.account_id
        } else {
            None
        };

        let (hme_active, cf_active) = self.visible_flags();
        self.with_refs(|r| {
            let hits = r.db.search_messages_fulltext_with_plugins(
                query.trim(),
                target_aid,
                limit,
                hme_active,
                cf_active,
            )?;
            Ok(json!({
                "ok": true,
                "query": query.trim(),
                "count": hits.len(),
                "hits": hits
            }))
        })
    }

    // ======================== 16) maildesk_read_message ========================
    fn tool_read_message(
        &self,
        ent: &EnterpriseSettings,
        args: &Map<String, Value>,
    ) -> Result<Value, String> {
        let eml_path = get_opt_str(args, "eml_path");
        let include_html = get_opt_bool(args, "include_html").unwrap_or(true);
        let raw_max_chars = args
            .get("max_chars")
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
            })
            .unwrap_or(50_000);
        let max_chars_opt: Option<usize> = if raw_max_chars <= 0 {
            None
        } else {
            Some(raw_max_chars as usize)
        };

        if !eml_path.is_empty() {
            let detail = parse_eml_path_to_detail(Path::new(&eml_path), ent)?;
            let (text_body, text_truncated) = truncate_chars_optional(&detail.text_body, max_chars_opt);
            let (html_body, html_truncated) = if include_html {
                let (h, trunc) = truncate_chars_optional(&detail.sanitized_web_html, max_chars_opt);
                (Value::String(h), trunc)
            } else {
                (Value::Null, false)
            };
            let attachments: Vec<Value> = detail
                .attachments
                .iter()
                .map(|att| {
                    json!({
                        "attachmentId": att.attachment_id,
                        "filename": att.filename,
                        "contentType": att.content_type,
                        "size": att.size,
                        "disposition": att.disposition,
                        "isTruncated": att.is_truncated
                    })
                })
                .collect();
            return Ok(json!({
                "ok": true,
                "source": "eml_file",
                "emlPath": detail.summary.eml_path,
                "subject": detail.summary.subject,
                "sender": detail.summary.sender,
                "senderName": detail.summary.sender_name,
                "senderDisplay": detail.summary.sender_display,
                "recipients": detail.summary.recipients,
                "receivedAt": detail.summary.received_at,
                "codes": detail.summary.matched_values,
                "actionLinks": detail.summary.action_links,
                "attachmentCount": attachments.len(),
                "attachments": attachments,
                "textBody": text_body,
                "textTruncated": text_truncated,
                "htmlBody": html_body,
                "htmlTruncated": html_truncated
            }));
        }

        let message_id = get_opt_i64(args, "message_id")
            .filter(|&id| id > 0)
            .ok_or_else(|| "必须提供有效的 message_id 或 eml_path 参数".to_string())?;
        let want_mark_read = get_opt_bool(args, "mark_read").unwrap_or(false);

        let (hme_active, cf_active) = self.visible_flags();
        let mut marked_now = false;

        let out = self.with_refs(|r| {
            let Some(mut detail) = r.db.get_message_detail(message_id, &HashMap::new())? else {
                return Err(format!("未找到 ID 为 {message_id} 的邮件"));
            };

            let owner_acc = r
                .db
                .get_account(detail.summary.account_id)?
                .ok_or_else(|| "该邮件所属的邮箱账号不存在".to_string())?;
            if !is_account_visible_with_plugins(&owner_acc, hme_active, cf_active) {
                return Err(
                    "该邮件所属的插件虚拟账号当前已停用，拒绝读取其隐私邮件内容".to_string(),
                );
            }

            if ent.mcp_allow_write && want_mark_read && !detail.summary.is_read {
                if r.db.set_messages_read_batch(&[message_id], true).is_ok() {
                    detail.summary.is_read = true;
                    marked_now = true;
                }
            }

            let (text_body, text_truncated) =
                truncate_chars_optional(&detail.text_body, max_chars_opt);
            let (html_body, html_truncated) = if include_html {
                let (h, trunc) = truncate_chars_optional(&detail.sanitized_web_html, max_chars_opt);
                (Value::String(h), trunc)
            } else {
                (Value::Null, false)
            };

            let attachments: Vec<Value> = detail
                .attachments
                .iter()
                .map(|att| {
                    json!({
                        "attachmentId": att.attachment_id,
                        "filename": att.filename,
                        "contentType": att.content_type,
                        "size": att.size,
                        "disposition": att.disposition,
                        "isTruncated": att.is_truncated
                    })
                })
                .collect();

            Ok(json!({
                "ok": true,
                "messageId": detail.summary.message_id,
                "accountId": detail.summary.account_id,
                "accountEmail": detail.summary.account_email,
                "providerMessageId": detail.summary.provider_message_id,
                "folder": detail.summary.folder,
                "subject": detail.summary.subject,
                "sender": detail.summary.sender,
                "senderName": detail.summary.sender_name,
                "senderDisplay": detail.summary.sender_display,
                "recipients": detail.summary.recipients,
                "catchAllRecipient": detail.summary.catch_all_recipient,
                "receivedAt": detail.summary.received_at,
                "createdAt": detail.summary.created_at,
                "isRead": detail.summary.is_read,
                "isStarred": detail.summary.is_starred,
                "note": detail.summary.note,
                "emlPath": detail.summary.eml_path,
                "codes": detail.summary.matched_values,
                "actionLinks": detail.summary.action_links,
                "attachmentCount": attachments.len(),
                "attachments": attachments,
                "textBody": text_body,
                "textTruncated": text_truncated,
                "htmlBody": html_body,
                "htmlTruncated": html_truncated
            }))
        })?;

        if marked_now {
            self.notify_gui_mutation(false, false);
        }
        Ok(out)
    }

    // ======================== 17) maildesk_update_messages ========================
    async fn tool_update_messages(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let action = get_opt_str(args, "action").to_lowercase();
        let mut message_ids = get_opt_i64_vec(args, "message_ids");
        if let Some(single_mid) = get_opt_i64(args, "message_id").filter(|&id| id > 0) {
            if !message_ids.contains(&single_mid) {
                message_ids.push(single_mid);
            }
        }

        let out = match action.as_str() {
            "mark_read" => {
                if message_ids.is_empty() {
                    let aid = if args.contains_key("account_id") || !get_opt_str(args, "email").is_empty() {
                        let email = get_opt_str(args, "email");
                        self.resolve_visible_account(
                            get_opt_i64(args, "account_id"),
                            if email.is_empty() { None } else { Some(&email) },
                        )?
                        .account_id
                    } else {
                        None
                    };
                    let (hme_active, cf_active) = self.visible_flags();
                    let updated = self.with_refs(|r| {
                        r.db.mark_all_messages_read_with_plugins(aid, hme_active, cf_active)
                    })?;
                    json!({ "ok": true, "action": "mark_read", "updated": updated })
                } else {
                    self.ensure_messages_all_visible(&message_ids)?;
                    let updated =
                        self.with_refs(|r| r.db.set_messages_read_batch(&message_ids, true))?;
                    json!({ "ok": true, "action": "mark_read", "updated": updated })
                }
            }
            "mark_unread" => {
                if message_ids.is_empty() {
                    return Err("mark_unread 需要提供非空的 message_ids".to_string());
                }
                self.ensure_messages_all_visible(&message_ids)?;
                let updated =
                    self.with_refs(|r| r.db.set_messages_read_batch(&message_ids, false))?;
                json!({ "ok": true, "action": "mark_unread", "updated": updated })
            }
            "star" => {
                if message_ids.is_empty() {
                    return Err("star 需要提供非空的 message_ids".to_string());
                }
                self.ensure_messages_all_visible(&message_ids)?;
                let updated =
                    self.with_refs(|r| r.db.set_messages_starred_batch(&message_ids, true))?;
                json!({ "ok": true, "action": "star", "updated": updated })
            }
            "unstar" => {
                if message_ids.is_empty() {
                    return Err("unstar 需要提供非空的 message_ids".to_string());
                }
                self.ensure_messages_all_visible(&message_ids)?;
                let updated =
                    self.with_refs(|r| r.db.set_messages_starred_batch(&message_ids, false))?;
                json!({ "ok": true, "action": "unstar", "updated": updated })
            }
            "update_note" => {
                if message_ids.is_empty() {
                    return Err("update_note 需要提供 message_id 或 message_ids".to_string());
                }
                self.ensure_messages_all_visible(&message_ids)?;
                let note = get_opt_str(args, "note");
                let mut updated = 0usize;
                self.with_refs(|r| -> Result<(), String> {
                    for &mid in &message_ids {
                        r.db.update_message_note(mid, &note)?;
                        updated += 1;
                    }
                    Ok(())
                })?;
                json!({ "ok": true, "action": "update_note", "updated": updated, "note": note })
            }
            "delete" => {
                if message_ids.is_empty() {
                    return Err("delete 需要提供非空的 message_ids".to_string());
                }
                self.ensure_messages_all_visible(&message_ids)?;
                let delete_remote = get_opt_bool(args, "delete_remote").unwrap_or(false);
                let (db, paths, logger, rr, _) = self.clone_core_handles();
                let del_out = delete_messages_with_options_core(
                    &db,
                    &paths,
                    &logger,
                    &rr,
                    &message_ids,
                    delete_remote,
                    None,
                )
                .await?;
                json!({
                    "ok": true,
                    "action": "delete",
                    "localDeleted": del_out.local_deleted,
                    "remoteRequested": del_out.remote_requested,
                    "remoteDeleted": del_out.remote_deleted,
                    "remoteErrors": del_out.remote_errors
                })
            }
            "clear_account" => {
                let email = get_opt_str(args, "email");
                let acc = self.resolve_visible_account(
                    get_opt_i64(args, "account_id"),
                    if email.is_empty() { None } else { Some(&email) },
                )?;
                let aid = acc.account_id.unwrap_or(0);
                let cleared = self.with_refs(|r| r.db.clear_account_messages(aid))?;
                json!({
                    "ok": true,
                    "action": "clear_account",
                    "accountId": aid,
                    "email": acc.email,
                    "deletedCount": cleared
                })
            }
            "purge_expired" => {
                let days = get_opt_usize(args, "retention_days").unwrap_or(30).max(1) as u32;
                let purged = self.with_refs(|r| r.db.purge_expired_messages(days))?;
                json!({
                    "ok": true,
                    "action": "purge_expired",
                    "retentionDays": days,
                    "deletedCount": purged
                })
            }
            other => {
                return Err(format!(
                    "不支持的 action '{other}'，可选值：mark_read / mark_unread / star / unstar / update_note / delete / clear_account / purge_expired"
                ));
            }
        };

        self.notify_gui_mutation(false, false);
        Ok(out)
    }

    // ======================== 18) maildesk_attachments_and_export ========================
    fn tool_attachments_and_export(
        &self,
        ent: &EnterpriseSettings,
        args: &Map<String, Value>,
    ) -> Result<Value, String> {
        let action = get_opt_str(args, "action").to_lowercase();
        let save_path = get_opt_str(args, "save_path");
        let target_dir = get_opt_str(args, "target_dir");

        if (!save_path.is_empty() || !target_dir.is_empty()) && !ent.mcp_allow_write {
            return Err(MCP_READONLY_GUARD_MSG.to_string());
        }

        match action.as_str() {
            "get_attachment" => {
                let att_id = get_opt_i64(args, "attachment_id")
                    .filter(|&id| id > 0)
                    .ok_or_else(|| "get_attachment 需要提供有效的 attachment_id".to_string())?;
                self.ensure_attachment_visible(att_id)?;
                let (filename, content_type, size_bytes, bytes) = self.with_refs(|r| {
                    r.db.get_attachment_full(att_id)?
                        .ok_or_else(|| format!("未找到 ID 为 {att_id} 的附件或附件超出内联上限"))
                })?;

                let b64 = BASE64_STD.encode(&bytes);
                let preview = build_attachment_preview_payload(
                    filename.clone(),
                    content_type.clone(),
                    size_bytes,
                    &bytes,
                );
                let saved_val = if !save_path.is_empty() {
                    write_file_ensuring_parent(Path::new(&save_path), &bytes)?;
                    Value::String(save_path)
                } else {
                    Value::Null
                };
                let text_prev_val = if preview.kind == "text" {
                    Value::String(preview.text_content)
                } else {
                    Value::Null
                };

                Ok(json!({
                    "ok": true,
                    "action": "get_attachment",
                    "attachmentId": att_id,
                    "filename": filename,
                    "contentType": content_type,
                    "sizeBytes": bytes.len().max(size_bytes),
                    "previewKind": preview.kind,
                    "base64": b64,
                    "textPreview": text_prev_val.clone(),
                    "text_preview": text_prev_val,
                    "textTruncated": preview.truncated,
                    "savedPath": saved_val
                }))
            }

            "export_attachments" => {
                let mids = get_opt_i64_vec(args, "message_ids");
                if mids.is_empty() {
                    return Err("export_attachments 需要提供非空的 message_ids".to_string());
                }
                if target_dir.is_empty() {
                    return Err("export_attachments 需要提供 target_dir 目录路径".to_string());
                }
                let visible_mids = self.filter_visible_message_ids_for_export(&mids)?;
                let outcome = self.with_refs(|r| {
                    export_matched_attachments_to_dir(r.db, &visible_mids, Path::new(&target_dir))
                })?;
                Ok(json!({
                    "ok": true,
                    "action": "export_attachments",
                    "exportedFiles": outcome.exported_files,
                    "totalBytes": outcome.total_bytes,
                    "targetDir": outcome.target_dir
                }))
            }

            "export_eml" => {
                let mid = get_opt_i64(args, "message_id")
                    .filter(|&id| id > 0)
                    .ok_or_else(|| "export_eml 需要提供有效的 message_id".to_string())?;
                self.ensure_messages_all_visible(&[mid])?;
                let raw_eml_bytes = self.with_refs(|r| -> Result<Vec<u8>, String> {
                    let detail = r
                        .db
                        .get_message_detail(mid, &HashMap::new())?
                        .ok_or_else(|| format!("未找到 ID 为 {mid} 的邮件"))?;
                    if !detail.summary.eml_path.is_empty()
                        && Path::new(&detail.summary.eml_path).is_file()
                    {
                        fs::read(&detail.summary.eml_path)
                            .map_err(|e| format!("读取本地 EML 原件失败: {e}"))
                    } else {
                        let synthetic = format!(
                            "From: {}\r\nTo: {}\r\nSubject: {}\r\nDate: {}\r\nMessage-ID: {}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=\"utf-8\"\r\n\r\n{}\r\n",
                            detail.summary.sender_display,
                            detail.summary.recipients.join(", "),
                            detail.summary.subject,
                            detail.summary.received_at.unwrap_or_default(),
                            detail.summary.provider_message_id,
                            detail.text_body
                        );
                        Ok(synthetic.into_bytes())
                    }
                })?;

                let saved_val = if !save_path.is_empty() {
                    write_file_ensuring_parent(Path::new(&save_path), &raw_eml_bytes)?;
                    Value::String(save_path)
                } else {
                    Value::Null
                };
                let rfc_text = String::from_utf8_lossy(&raw_eml_bytes).into_owned();
                Ok(json!({
                    "ok": true,
                    "action": "export_eml",
                    "messageId": mid,
                    "sizeBytes": raw_eml_bytes.len(),
                    "savedPath": saved_val,
                    "rfc5322Text": rfc_text
                }))
            }

            "export_html_archive" => {
                let mids = get_opt_i64_vec(args, "message_ids");
                if mids.is_empty() {
                    return Err("export_html_archive 需要提供非空的 message_ids".to_string());
                }
                if target_dir.is_empty() {
                    return Err("export_html_archive 需要提供 target_dir 目录路径".to_string());
                }
                let visible_mids = self.filter_visible_message_ids_for_export(&mids)?;
                let outcome = self.with_refs(|r| {
                    export_messages_html_archive_to_dir(r.db, &visible_mids, Path::new(&target_dir))
                })?;
                Ok(json!({
                    "ok": true,
                    "action": "export_html_archive",
                    "exportedFiles": outcome.exported_files,
                    "totalBytes": outcome.total_bytes,
                    "targetDir": outcome.target_dir
                }))
            }

            "export_csv" => {
                if save_path.is_empty() {
                    return Err("export_csv 需要提供 save_path 文件路径".to_string());
                }
                let mids = get_opt_i64_vec(args, "message_ids");
                let email = get_opt_str(args, "email");
                let aid_opt = if args.contains_key("account_id") || !email.is_empty() {
                    self.resolve_visible_account(
                        get_opt_i64(args, "account_id"),
                        if email.is_empty() { None } else { Some(&email) },
                    )?
                    .account_id
                } else {
                    None
                };
                let limit = get_opt_usize(args, "limit").unwrap_or(2000).clamp(1, 20000);
                let (hme_active, cf_active) = self.visible_flags();

                let count = self.with_refs(|r| -> Result<usize, String> {
                    let mut msgs = r.db.list_messages_with_plugins(
                        aid_opt,
                        limit,
                        hme_active,
                        cf_active,
                    )?;
                    if !mids.is_empty() {
                        let set: HashSet<i64> = mids.into_iter().collect();
                        msgs.retain(|m| set.contains(&m.message_id));
                    }
                    if let Some(parent) = Path::new(&save_path).parent() {
                        if !parent.as_os_str().is_empty() {
                            let _ = fs::create_dir_all(parent);
                        }
                    }
                    export_messages_csv_file(Path::new(&save_path), &msgs)?;
                    Ok(msgs.len())
                })?;

                Ok(json!({
                    "ok": true,
                    "action": "export_csv",
                    "exportedCount": count,
                    "savedPath": save_path
                }))
            }

            other => Err(format!(
                "不支持的 action '{other}'，可选值：get_attachment / export_attachments / export_eml / export_html_archive / export_csv"
            )),
        }
    }

    // ======================== 19) maildesk_filter_and_extract ========================
    async fn tool_filter_and_extract(
        &self,
        ent: &EnterpriseSettings,
        args: &Map<String, Value>,
    ) -> Result<Value, String> {
        let save_csv_path = get_opt_str(args, "save_csv_path");
        if !save_csv_path.is_empty() && !ent.mcp_allow_write {
            return Err(MCP_READONLY_GUARD_MSG.to_string());
        }

        let email = get_opt_str(args, "email");
        let account_id = if let Some(aid) = get_opt_i64(args, "account_id").filter(|&id| id > 0) {
            Some(aid)
        } else if !email.is_empty() {
            self.resolve_visible_account(None, Some(&email))?.account_id
        } else {
            None
        };

        let conditions: Vec<FilterConditionItem> = args
            .get("conditions")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let obj = item.as_object()?;
                        Some(FilterConditionItem {
                            field: get_opt_str(obj, "field"),
                            op: get_opt_str(obj, "op"),
                            value: obj
                                .get("value")
                                .and_then(|v| v.as_str())
                                .unwrap_or("")
                                .to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let folder_scope = {
            let fs_str = get_opt_str(args, "folder_scope");
            if fs_str.is_empty() {
                None
            } else {
                Some(fs_str)
            }
        };
        let catch_all = {
            let ca = get_opt_str(args, "catch_all_recipient");
            if ca.is_empty() {
                None
            } else {
                Some(ca)
            }
        };

        let req = AdvancedFilterRequest {
            logic: {
                let l = get_opt_str(args, "logic");
                if l.is_empty() {
                    "and".to_string()
                } else {
                    l
                }
            },
            conditions,
            query: args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            mode: {
                let m = get_opt_str(args, "mode");
                if m.is_empty() {
                    "literal".to_string()
                } else {
                    m
                }
            },
            extract_before: args
                .get("extract_before")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            extract_after: args
                .get("extract_after")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            recent_days: get_opt_usize(args, "recent_days").unwrap_or(0) as u32,
            account_id,
            folder_scope,
            catch_all_recipient: catch_all,
        };

        let (db_for_flt, _, _, _, _) = self.clone_core_handles();
        let save_csv_owned = save_csv_path.clone();
        let (mut hits, saved_csv_val) = tokio::task::spawn_blocking(move || -> Result<(Vec<_>, Value), String> {
            let hits = filter_messages_advanced(&db_for_flt, &req)?;
            let saved_val = if !save_csv_owned.is_empty() {
                if let Some(parent) = Path::new(&save_csv_owned).parent() {
                    if !parent.as_os_str().is_empty() {
                        let _ = fs::create_dir_all(parent);
                    }
                }
                write_filter_hits_csv(Path::new(&save_csv_owned), &hits)?;
                Value::String(save_csv_owned)
            } else {
                Value::Null
            };
            Ok((hits, saved_val))
        })
        .await
        .map_err(|e| format!("高级内容筛选后台任务异常: {e}"))??;
        let total_hits = hits.len();

        let limit = get_opt_usize(args, "limit").unwrap_or(500);
        if limit > 0 && hits.len() > limit {
            hits.truncate(limit);
        }

        Ok(json!({
            "ok": true,
            "totalMatched": total_hits,
            "returnedCount": hits.len(),
            "savedCsvPath": saved_csv_val,
            "hits": hits
        }))
    }

    // ======================== 20) maildesk_visit_action_links ========================
    async fn tool_visit_action_links(
        &self,
        ent: &EnterpriseSettings,
        args: &Map<String, Value>,
    ) -> Result<Value, String> {
        let direct_links = get_opt_string_vec(args, "links");
        let message_ids = get_opt_i64_vec(args, "message_ids");
        let use_proxy = get_opt_bool(args, "use_proxy").unwrap_or(true);
        let explicit_pid = get_opt_i64(args, "proxy_id").filter(|&p| p > 0);

        if direct_links.is_empty() && message_ids.is_empty() {
            return Err("必须提供 links 数组或 message_ids 数组".to_string());
        }

        let explicit_proxy: Option<ProxyConfig> = if !use_proxy {
            None
        } else if let Some(pid) = explicit_pid {
            self.with_refs(|r| r.db.get_proxy(pid).ok().flatten())
        } else if args.contains_key("account_id") || !get_opt_str(args, "email").is_empty() {
            let email = get_opt_str(args, "email");
            let acc = self.resolve_visible_account(
                get_opt_i64(args, "account_id"),
                if email.is_empty() { None } else { Some(&email) },
            )?;
            self.with_refs(|r| r.route_resolver.resolve(r.db, &acc).ok().and_then(|rt| rt.proxy))
        } else if ent.proxy_fetch_enabled {
            self.with_refs(|r| {
                r.db.list_proxies()
                    .ok()
                    .and_then(|list| list.into_iter().find(|p| p.enabled))
            })
        } else {
            None
        };

        let mut all_items = Vec::new();
        let mut total_ok = 0usize;
        let mut total_fail = 0usize;

        if !direct_links.is_empty() {
            let out = batch_visit_action_links(&direct_links, explicit_proxy.as_ref()).await;
            total_ok += out.succeeded;
            total_fail += out.failed;
            all_items.extend(out.items);
        }

        if !message_ids.is_empty() {
            // 按邮件归属账号绑定的独立代理分组访问
            let groups_by_acc: Vec<(Option<ProxyConfig>, Vec<String>)> =
                self.with_refs(|r| -> Result<Vec<(Option<ProxyConfig>, Vec<String>)>, String> {
                    let mut map_by_aid: HashMap<i64, Vec<String>> = HashMap::new();
                    for mid in &message_ids {
                        if let Ok(Some(det)) = r.db.get_message_detail(*mid, &HashMap::new()) {
                            let entry = map_by_aid.entry(det.summary.account_id).or_default();
                            for lk in det.summary.action_links {
                                if !lk.trim().is_empty() && !entry.contains(&lk) {
                                    entry.push(lk);
                                }
                            }
                        }
                    }
                    let mut out_groups = Vec::new();
                    for (aid, urls) in map_by_aid {
                        if urls.is_empty() {
                            continue;
                        }
                        let px = if !use_proxy {
                            None
                        } else if explicit_proxy.is_some() {
                            explicit_proxy.clone()
                        } else if let Ok(Some(acc)) = r.db.get_account(aid) {
                            r.route_resolver
                                .resolve(r.db, &acc)
                                .ok()
                                .and_then(|rt| rt.proxy)
                        } else {
                            None
                        };
                        out_groups.push((px, urls));
                    }
                    Ok(out_groups)
                })?;

            for (px, urls) in groups_by_acc {
                let out = batch_visit_action_links(&urls, px.as_ref()).await;
                total_ok += out.succeeded;
                total_fail += out.failed;
                all_items.extend(out.items);
            }
        }

        Ok(json!({
            "ok": true,
            "total": all_items.len(),
            "succeeded": total_ok,
            "failed": total_fail,
            "items": all_items
        }))
    }

    // ======================== 21) maildesk_translate_email ========================
    async fn tool_translate_email(
        &self,
        ent: &EnterpriseSettings,
        args: &Map<String, Value>,
    ) -> Result<Value, String> {
        let target_lang = {
            let l = get_opt_str(args, "target_lang");
            if l.is_empty() {
                "zh-CN".to_string()
            } else {
                l
            }
        };
        let proxy = self.with_refs(|r| {
            if ent.proxy_fetch_enabled {
                r.db.list_proxies()
                    .ok()
                    .and_then(|list| list.into_iter().find(|p| p.enabled))
            } else {
                None
            }
        });

        if let Some(mid) = get_opt_i64(args, "message_id").filter(|&id| id > 0) {
            let (subj, body) = self.with_refs(|r| -> Result<(String, String), String> {
                let detail = r
                    .db
                    .get_message_detail(mid, &HashMap::new())?
                    .ok_or_else(|| format!("未找到 ID 为 {mid} 的邮件"))?;
                let plain = if !detail.text_body.trim().is_empty() {
                    detail.text_body
                } else {
                    html_to_text(&detail.sanitized_web_html)
                };
                Ok((detail.summary.subject, plain))
            })?;

            let translated_subject = if subj.trim().is_empty() {
                String::new()
            } else {
                translate_email_text(&subj, &target_lang, proxy.as_ref()).await?
            };
            let translated_body = if body.trim().is_empty() {
                String::new()
            } else {
                translate_email_text(&body, &target_lang, proxy.as_ref()).await?
            };

            return Ok(json!({
                "ok": true,
                "messageId": mid,
                "targetLang": target_lang,
                "originalSubject": subj,
                "translatedSubject": translated_subject,
                "translatedBody": translated_body
            }));
        }

        let segments = get_opt_string_vec(args, "segments");
        if !segments.is_empty() {
            let out = translate_email_segments_batch(&segments, &target_lang, proxy.as_ref()).await?;
            return Ok(json!({
                "ok": true,
                "targetLang": target_lang,
                "count": out.len(),
                "translatedSegments": out
            }));
        }

        let text = args
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if text.trim().is_empty() {
            return Err("必须提供 message_id、text 或 segments 参数".to_string());
        }
        let translated = translate_email_text(&text, &target_lang, proxy.as_ref()).await?;
        Ok(json!({
            "ok": true,
            "targetLang": target_lang,
            "translatedText": translated
        }))
    }

    // ======================== 22) maildesk_send_email ========================
    async fn tool_send_email(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let from_email = get_opt_str(args, "from_email");
        let account_id = get_opt_i64(args, "account_id");
        let to_list: Vec<String> = get_opt_string_vec(args, "to")
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if to_list.is_empty() || to_list.iter().any(|r| !r.contains('@')) {
            return Err("收件人列表 to 不能为空且必须包含有效的邮箱地址".to_string());
        }
        let cc_list: Vec<String> = get_opt_string_vec(args, "cc")
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let bcc_list: Vec<String> = get_opt_string_vec(args, "bcc")
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let reply_to = get_opt_str(args, "reply_to");
        let importance = {
            let imp = get_opt_str(args, "importance").to_lowercase();
            if matches!(imp.as_str(), "low" | "normal" | "high") {
                imp
            } else {
                "normal".to_string()
            }
        };
        let subject = args
            .get("subject")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let text_body = args
            .get("text_body")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let html_body = args
            .get("html_body")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let attachments = parse_outgoing_attachments_arg(args.get("attachments"))?;

        if subject.trim().is_empty() && text_body.trim().is_empty() && html_body.trim().is_empty() {
            return Err("邮件主题与正文不能同时为空".to_string());
        }

        let acc = self.resolve_visible_account(
            account_id,
            if from_email.is_empty() {
                None
            } else {
                Some(&from_email)
            },
        )?;

        let draft = OutgoingDraft {
            to: to_list,
            cc: cc_list,
            bcc: bcc_list,
            reply_to,
            importance,
            subject,
            text_body,
            html_body,
            attachments,
        };

        let (db, _, logger, rr, _) = self.clone_core_handles();
        let outcome = deliver_single_draft_core(&db, &logger, &rr, acc, &draft).await;
        db.record_audit(
            "mcp_send",
            outcome.status.as_str(),
            &format!(
                "MCP send from={} status={} detail={}",
                outcome.email,
                outcome.status.as_str(),
                outcome.detail
            ),
            Some(outcome.account_id),
        );

        self.with_refs(|r| {
            let line = r
                .logger
                .info(format!("[MCP 发件] {} -> {}", outcome.email, outcome.detail));
            if let Some(app) = r.app {
                let _ = app.emit("log-line", line);
                let _ = app.emit("local-api-mutated", ());
            }
        });

        if !outcome.status.is_success() {
            return Err(format!(
                "邮件发送失败 ({}): {}",
                outcome.status.as_str(),
                outcome.detail
            ));
        }

        Ok(json!({
            "ok": true,
            "accountId": outcome.account_id,
            "fromEmail": outcome.email,
            "status": outcome.status.as_str(),
            "detail": outcome.detail
        }))
    }

    // ======================== 23) maildesk_send_mail_merge ========================
    async fn tool_send_mail_merge(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let sender_aids = get_opt_i64_vec(args, "sender_account_ids");
        let sender_emails = get_opt_string_vec(args, "sender_emails");
        if sender_aids.is_empty() && sender_emails.is_empty() {
            return Err("请通过 sender_account_ids 或 sender_emails 指定至少一个发件邮箱账号".to_string());
        }

        let mut selector = Map::new();
        if !sender_aids.is_empty() {
            selector.insert("account_ids".to_string(), json!(sender_aids));
        }
        if !sender_emails.is_empty() {
            selector.insert("emails".to_string(), json!(sender_emails));
        }
        let senders: Vec<EmailAccount> = self
            .select_visible_accounts(&selector, None, false)?
            .into_iter()
            .filter(|a| {
                !crate::icloud_hme::is_icloud_hme_alias_account(a)
                    && !crate::cf_temp_mail::is_cf_temp_mail_account(a)
            })
            .collect();
        if senders.is_empty() {
            return Err("未找到可用于群发的有效发件邮箱账号".to_string());
        }

        let recipients = parse_mail_merge_recipients_arg(args.get("recipients"))?;
        if recipients.is_empty() {
            return Err("收件人列表 recipients 不能为空".to_string());
        }
        if recipients.len() > 2000 {
            return Err("单批次最多支持 2000 名收件人投递".to_string());
        }

        let subject_tpl = args
            .get("subject_template")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let text_tpl = args
            .get("text_template")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let html_tpl = args
            .get("html_template")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if text_tpl.trim().is_empty() && html_tpl.trim().is_empty() {
            return Err("正文模板 text_template 与 html_template 不能同时为空".to_string());
        }

        let reply_to = get_opt_str(args, "reply_to");
        let importance = {
            let imp = get_opt_str(args, "importance").to_lowercase();
            if matches!(imp.as_str(), "low" | "normal" | "high") {
                imp
            } else {
                "normal".to_string()
            }
        };
        let delay_ms = get_opt_usize(args, "delay_ms").unwrap_or(0).min(60_000) as u64;
        let attachments = parse_outgoing_attachments_arg(args.get("attachments"))?;

        let (db, _, logger, rr, _) = self.clone_core_handles();
        let total = recipients.len();
        let mut items: Vec<AccountSendOutcome> = Vec::with_capacity(total);
        let mut succeeded = 0usize;
        let mut failed = 0usize;

        for (idx, row) in recipients.iter().enumerate() {
            let to_addr = row.to.trim();
            if to_addr.is_empty() || !to_addr.contains('@') {
                failed += 1;
                items.push(AccountSendOutcome {
                    account_id: 0,
                    email: to_addr.to_string(),
                    status: SendStatus::ValidationError,
                    detail: format!("第 {} 行收件人地址无效", idx + 1),
                });
                continue;
            }
            let sender = senders[idx % senders.len()].clone();
            let draft = OutgoingDraft {
                to: vec![to_addr.to_string()],
                cc: Vec::new(),
                bcc: Vec::new(),
                reply_to: reply_to.clone(),
                importance: importance.clone(),
                subject: render_mail_merge_template(&subject_tpl, row),
                text_body: render_mail_merge_template(&text_tpl, row),
                html_body: if html_tpl.trim().is_empty() {
                    String::new()
                } else {
                    render_mail_merge_template(&html_tpl, row)
                },
                attachments: attachments.clone(),
            };

            let mut out = deliver_single_draft_core(&db, &logger, &rr, sender, &draft).await;
            out.detail = format!("→ {to_addr}: {}", out.detail);
            if out.status.is_success() {
                succeeded += 1;
            } else {
                failed += 1;
            }
            items.push(out);

            if idx + 1 < total && delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            }
        }

        self.notify_gui_mutation(false, false);

        Ok(json!({
            "ok": true,
            "total": total,
            "succeeded": succeeded,
            "failed": failed,
            "senderCount": senders.len(),
            "items": items
        }))
    }

    // ======================== 24) maildesk_outlook_maintenance ========================
    async fn tool_outlook_maintenance(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let action = get_opt_str(args, "action").to_lowercase();
        let (db, _, logger, rr, _) = self.clone_core_handles();

        match action.as_str() {
            "security_audit" => {
                let targets = self.select_visible_accounts(args, None, false)?;
                if targets.is_empty() {
                    return Err("security_audit 需要指定目标 Outlook 账号（account_id / email / emails / group_id）".to_string());
                }
                let mut results = Vec::with_capacity(targets.len());
                for acc in targets {
                    let aid = acc.account_id.unwrap_or(0);
                    let proxy = rr.resolve(&db, &acc).ok().and_then(|rt| rt.proxy);
                    let audit = audit_outlook_security_rules(&acc, proxy.as_ref()).await;
                    db.record_audit("mcp_security_audit", &audit.kind, &audit.message, Some(aid));
                    results.push(json!({
                        "accountId": aid,
                        "email": acc.email,
                        "audit": audit
                    }));
                }
                Ok(json!({
                    "ok": true,
                    "action": "security_audit",
                    "count": results.len(),
                    "results": results
                }))
            }

            "list_rules" => {
                let email = get_opt_str(args, "email");
                let acc = self.resolve_visible_account(
                    get_opt_i64(args, "account_id"),
                    if email.is_empty() { None } else { Some(&email) },
                )?;
                let proxy = rr.resolve(&db, &acc)?.proxy;
                let graph_acc = if acc.protocol == ProtocolType::Graph {
                    acc.clone()
                } else {
                    acc.with_outlook_graph_defaults()
                };
                let snap = list_outlook_server_rules(&graph_acc, proxy.as_ref()).await;
                Ok(json!({
                    "ok": snap.kind == "ok",
                    "action": "list_rules",
                    "accountId": acc.account_id,
                    "email": acc.email,
                    "snapshot": snap
                }))
            }

            "create_rule" | "batch_create_rule" => {
                let targets = self.select_visible_accounts(args, None, false)?;
                if targets.is_empty() {
                    return Err(format!("{action} 需要指定至少 1 个目标 Outlook 账号"));
                }
                let display_name = {
                    let d = get_opt_str(args, "display_name");
                    if d.is_empty() {
                        "MailDesk Rule".to_string()
                    } else {
                        d
                    }
                };
                let req = CreateOutlookServerRuleRequest {
                    display_name,
                    sender_contains: get_opt_string_vec(args, "sender_contains"),
                    subject_contains: get_opt_string_vec(args, "subject_contains"),
                    forward_to: get_opt_string_vec(args, "forward_to"),
                    redirect_to: get_opt_string_vec(args, "redirect_to"),
                    mark_as_read: get_opt_bool(args, "mark_as_read").unwrap_or(false),
                    move_to_inbox: get_opt_bool(args, "move_to_inbox").unwrap_or(false),
                    stop_processing_rules: get_opt_bool(args, "stop_processing_rules")
                        .unwrap_or(true),
                };

                let mut items = Vec::with_capacity(targets.len());
                let mut succeeded = 0usize;
                let mut failed = 0usize;
                for acc in targets {
                    let aid = acc.account_id.unwrap_or(0);
                    let proxy = match rr.resolve(&db, &acc) {
                        Ok(r) => r.proxy,
                        Err(e) => {
                            failed += 1;
                            items.push(json!({ "accountId": aid, "email": acc.email, "ok": false, "error": e }));
                            continue;
                        }
                    };
                    let graph_acc = if acc.protocol == ProtocolType::Graph {
                        acc.clone()
                    } else {
                        acc.with_outlook_graph_defaults()
                    };
                    match create_outlook_server_rule(&graph_acc, &req, proxy.as_ref()).await {
                        Ok(rule) => {
                            succeeded += 1;
                            db.record_audit(
                                "mcp_outlook_create_rule",
                                "success",
                                &format!("{} created rule {}", acc.email, rule.display_name),
                                Some(aid),
                            );
                            items.push(json!({
                                "accountId": aid,
                                "email": acc.email,
                                "ok": true,
                                "rule": rule
                            }));
                        }
                        Err(e) => {
                            failed += 1;
                            items.push(json!({
                                "accountId": aid,
                                "email": acc.email,
                                "ok": false,
                                "error": e
                            }));
                        }
                    }
                }
                Ok(json!({
                    "ok": succeeded > 0,
                    "action": action,
                    "total": items.len(),
                    "succeeded": succeeded,
                    "failed": failed,
                    "items": items
                }))
            }

            "delete_rule" => {
                let rule_id = get_opt_str(args, "rule_id");
                if rule_id.is_empty() {
                    return Err("delete_rule 需要提供 rule_id 参数".to_string());
                }
                let email = get_opt_str(args, "email");
                let acc = self.resolve_visible_account(
                    get_opt_i64(args, "account_id"),
                    if email.is_empty() { None } else { Some(&email) },
                )?;
                let proxy = rr.resolve(&db, &acc)?.proxy;
                let graph_acc = if acc.protocol == ProtocolType::Graph {
                    acc.clone()
                } else {
                    acc.with_outlook_graph_defaults()
                };
                delete_outlook_server_rule(&graph_acc, &rule_id, proxy.as_ref()).await?;
                db.record_audit(
                    "mcp_outlook_delete_rule",
                    "success",
                    &format!("{} deleted rule {rule_id}", acc.email),
                    acc.account_id,
                );
                Ok(json!({
                    "ok": true,
                    "action": "delete_rule",
                    "accountId": acc.account_id,
                    "email": acc.email,
                    "ruleId": rule_id
                }))
            }

            "purge_risky_rules" => {
                let targets = self.select_visible_accounts(args, None, false)?;
                if targets.is_empty() {
                    return Err("purge_risky_rules 需要指定至少 1 个目标 Outlook 账号".to_string());
                }
                let mut total_removed = 0usize;
                let mut items = Vec::with_capacity(targets.len());
                for acc in targets {
                    let aid = acc.account_id.unwrap_or(0);
                    let proxy = match rr.resolve(&db, &acc) {
                        Ok(r) => r.proxy,
                        Err(e) => {
                            items.push(json!({ "accountId": aid, "email": acc.email, "ok": false, "error": e }));
                            continue;
                        }
                    };
                    let graph_acc = if acc.protocol == ProtocolType::Graph {
                        acc.clone()
                    } else {
                        acc.with_outlook_graph_defaults()
                    };
                    let snap = list_outlook_server_rules(&graph_acc, proxy.as_ref()).await;
                    if snap.kind != "ok" {
                        items.push(json!({
                            "accountId": aid,
                            "email": acc.email,
                            "ok": false,
                            "error": snap.message
                        }));
                        continue;
                    }
                    let mut removed = 0usize;
                    for r in snap.rules.into_iter().filter(|r| r.is_risky && !r.rule_id.is_empty()) {
                        if delete_outlook_server_rule(&graph_acc, &r.rule_id, proxy.as_ref())
                            .await
                            .is_ok()
                        {
                            removed += 1;
                        }
                    }
                    total_removed += removed;
                    items.push(json!({
                        "accountId": aid,
                        "email": acc.email,
                        "ok": true,
                        "removedCount": removed
                    }));
                }
                Ok(json!({
                    "ok": true,
                    "action": "purge_risky_rules",
                    "totalRemoved": total_removed,
                    "items": items
                }))
            }

            "rescue_junk" => {
                let targets = self.select_visible_accounts(args, None, false)?;
                if targets.is_empty() {
                    return Err("rescue_junk 需要指定至少 1 个目标账号".to_string());
                }
                let mut total_rescued = 0usize;
                let mut items = Vec::with_capacity(targets.len());
                for acc in targets {
                    let aid = acc.account_id.unwrap_or(0);
                    if crate::icloud_hme::is_icloud_hme_alias_account(&acc)
                        || crate::cf_temp_mail::is_cf_temp_mail_account(&acc)
                    {
                        items.push(json!({
                            "accountId": aid,
                            "email": acc.email,
                            "ok": false,
                            "error": "虚拟账号不支持远端垃圾箱搬移"
                        }));
                        continue;
                    }
                    let proxy = match rr.resolve(&db, &acc) {
                        Ok(r) => r.proxy,
                        Err(e) => {
                            items.push(json!({ "accountId": aid, "email": acc.email, "ok": false, "error": e }));
                            continue;
                        }
                    };
                    let moved_res = match acc.protocol {
                        ProtocolType::Graph => {
                            match rescue_graph_junk_to_inbox_now(&acc, proxy.as_ref()).await {
                                Ok(n) => Ok(n),
                                Err(ge)
                                    if acc.is_microsoft_oauth()
                                        && is_outlook_oauth_protocol_mismatch(&ge) =>
                                {
                                    let imap_acc = acc.with_outlook_imap_defaults(None);
                                    rescue_imap_junk_to_inbox_now(&imap_acc, proxy.as_ref()).await
                                }
                                Err(e) => Err(e),
                            }
                        }
                        ProtocolType::Imap => {
                            match rescue_imap_junk_to_inbox_now(&acc, proxy.as_ref()).await {
                                Ok(n) => Ok(n),
                                Err(ie)
                                    if acc.is_microsoft_oauth()
                                        && is_outlook_oauth_protocol_mismatch(&ie) =>
                                {
                                    let graph_acc = acc.with_outlook_graph_defaults();
                                    rescue_graph_junk_to_inbox_now(&graph_acc, proxy.as_ref()).await
                                }
                                Err(e) => Err(e),
                            }
                        }
                        ProtocolType::Pop3 => Err("POP3 不支持服务端垃圾箱打捞".to_string()),
                    };

                    match moved_res {
                        Ok(remote_moved) => {
                            let local_mig = db
                                .migrate_local_junk_messages_to_inbox(aid)
                                .unwrap_or(0);
                            let eff = remote_moved.max(local_mig);
                            total_rescued += eff;
                            logger.info(format!(
                                "[MCP] {} 已将 {} 封垃圾箱邮件捞回收件箱",
                                acc.email, eff
                            ));
                            items.push(json!({
                                "accountId": aid,
                                "email": acc.email,
                                "ok": true,
                                "remoteMoved": remote_moved,
                                "localMigrated": local_mig,
                                "rescuedCount": eff
                            }));
                        }
                        Err(e) => {
                            items.push(json!({
                                "accountId": aid,
                                "email": acc.email,
                                "ok": false,
                                "error": e
                            }));
                        }
                    }
                }
                if total_rescued > 0 {
                    self.notify_gui_mutation(false, false);
                }
                Ok(json!({
                    "ok": true,
                    "action": "rescue_junk",
                    "totalRescued": total_rescued,
                    "items": items
                }))
            }

            "open_web_assistant" => {
                let Some(app) = self.with_refs(|r| r.app.cloned()) else {
                    return Err("open_web_assistant 仅在 MailDesk 桌面 GUI 运行时可用（当前处于无窗口 Headless 模式）".to_string());
                };
                let email = get_opt_str(args, "email");
                let acc = self.resolve_visible_account(
                    get_opt_i64(args, "account_id"),
                    if email.is_empty() { None } else { Some(&email) },
                )?;
                let aid = acc.account_id.unwrap_or(0);
                let mode = {
                    let m = get_opt_str(args, "mode");
                    if m.is_empty() {
                        "login".to_string()
                    } else {
                        m
                    }
                };
                let preset = {
                    let p = get_opt_str(args, "preset_value");
                    if p.is_empty() {
                        None
                    } else {
                        Some(p)
                    }
                };
                let res =
                    crate::outlook_helper::open_outlook_maintenance_webview(app, aid, &mode, preset)
                        .await?;
                Ok(json!({
                    "ok": true,
                    "action": "open_web_assistant",
                    "accountId": aid,
                    "email": acc.email,
                    "mode": mode,
                    "detail": res
                }))
            }

            other => Err(format!(
                "不支持的 action '{other}'，可选值：security_audit / list_rules / create_rule / batch_create_rule / delete_rule / purge_risky_rules / rescue_junk / open_web_assistant"
            )),
        }
    }

    // ======================== 25) maildesk_manage_proxies ========================
    async fn tool_manage_proxies(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let action = {
            let a = get_opt_str(args, "action").to_lowercase();
            if a.is_empty() {
                "list".to_string()
            } else {
                a
            }
        };

        match action.as_str() {
            "list" => self.with_refs(|r| {
                let ent = r.db.load_enterprise_settings();
                let proxies = r.db.list_proxies()?;
                Ok(json!({
                    "ok": true,
                    "action": "list",
                    "proxyFetchEnabled": ent.proxy_fetch_enabled,
                    "defaultProxyType": ent.proxy_type.as_str(),
                    "proxyMaxAccountsPerIp": ent.proxy_max_accounts_per_ip,
                    "upstreamProxyEnabled": ent.upstream_proxy_enabled,
                    "upstreamProxyUrl": ent.upstream_proxy_url,
                    "proxyApiUrl": ent.proxy_api_url,
                    "count": proxies.len(),
                    "proxies": proxies
                }))
            }),

            "add" => {
                let def_ptype = ProxyType::from_str_lossy(&get_opt_str(args, "proxy_type"));
                let spec = get_opt_str(args, "spec");
                let proxy = if !spec.is_empty() {
                    let mut px = parse_single_proxy_spec(&spec, def_ptype)
                        .ok_or_else(|| format!("无法解析代理串: '{spec}'"))?;
                    let custom_name = get_opt_str(args, "name");
                    if !custom_name.is_empty() {
                        px.name = custom_name;
                    }
                    if let Some(en) = get_opt_bool(args, "enabled") {
                        px.enabled = en;
                    }
                    if let Some(def) = get_opt_bool(args, "is_default") {
                        px.is_default = def;
                    }
                    px
                } else {
                    let host = get_opt_str(args, "host");
                    let port = get_opt_usize(args, "port").unwrap_or(0) as u16;
                    if host.is_empty() || port == 0 {
                        return Err("add 代理需要提供 spec 代理串，或同时提供 host 与 port".to_string());
                    }
                    let username = get_opt_str(args, "username");
                    let password = get_opt_str(args, "password");
                    ProxyConfig {
                        proxy_id: None,
                        name: get_opt_str(args, "name"),
                        proxy_type: def_ptype,
                        host,
                        port,
                        has_auth: !username.is_empty(),
                        username,
                        password,
                        enabled: get_opt_bool(args, "enabled").unwrap_or(true),
                        is_default: get_opt_bool(args, "is_default").unwrap_or(false),
                        latency_ms: None,
                        last_checked_at: None,
                    }
                };

                let pid = self.with_refs(|r| {
                    let id = r.db.add_proxy(&proxy)?;
                    if proxy.is_default {
                        let _ = r.db.set_default_proxy(id);
                    }
                    r.route_resolver.reset_ip_loads();
                    Ok::<i64, String>(id)
                })?;

                self.notify_gui_mutation(false, true);
                Ok(json!({
                    "ok": true,
                    "action": "add",
                    "proxyId": pid,
                    "identity": proxy.identity()
                }))
            }

            "import_batch" => {
                let text = get_opt_str(args, "text");
                if text.is_empty() {
                    return Err("import_batch 需要提供多行代理文本 text".to_string());
                }
                let ptype = ProxyType::from_str_lossy(&get_opt_str(args, "proxy_type"));
                let list = parse_proxy_lines(&text, ptype)?;
                let (imported_count, ids) =
                    self.with_refs(|r| -> Result<(usize, Vec<i64>), String> {
                        let cnt = r.db.add_proxies_batch(&list)?;
                        let all_px = r.db.list_proxies().unwrap_or_default();
                        let mut matched_ids = Vec::with_capacity(cnt);
                        for px in &list {
                            if let Some(id) = all_px
                                .iter()
                                .find(|ep| {
                                    ep.proxy_type == px.proxy_type
                                        && ep.host.eq_ignore_ascii_case(px.host.trim())
                                        && ep.port == px.port
                                        && ep.username == px.username.trim()
                                })
                                .and_then(|ep| ep.proxy_id)
                            {
                                if !matched_ids.contains(&id) {
                                    matched_ids.push(id);
                                }
                            }
                        }
                        r.route_resolver.reset_ip_loads();
                        Ok((cnt, matched_ids))
                    })?;
                self.notify_gui_mutation(false, true);
                Ok(json!({
                    "ok": true,
                    "action": "import_batch",
                    "importedCount": imported_count,
                    "proxyIds": ids
                }))
            }

            "fetch_from_api" => {
                let ent = self.with_refs(|r| r.db.load_enterprise_settings());
                let api_url = {
                    let u = get_opt_str(args, "api_url");
                    if u.is_empty() {
                        ent.proxy_api_url.clone()
                    } else {
                        u
                    }
                };
                if api_url.trim().is_empty() {
                    return Err("缺少动态代理提取地址 api_url".to_string());
                }
                let ptype = if args.contains_key("proxy_type") {
                    ProxyType::from_str_lossy(&get_opt_str(args, "proxy_type"))
                } else {
                    ent.proxy_type
                };
                let replace_pool = get_opt_bool(args, "replace_pool")
                    .unwrap_or(ent.proxy_api_replace_pool);

                let fetched = fetch_proxies_from_remote_api(&api_url, ptype).await?;
                let (cleared, imported) = self.with_refs(|r| -> Result<(usize, usize), String> {
                    let cl = if replace_pool {
                        r.db.clear_unbound_pool_proxies().unwrap_or(0)
                    } else {
                        0
                    };
                    let cnt = r.db.add_proxies_batch(&fetched)?;
                    r.route_resolver.reset_ip_loads();
                    Ok((cl, cnt))
                })?;

                self.notify_gui_mutation(false, true);
                Ok(json!({
                    "ok": true,
                    "action": "fetch_from_api",
                    "clearedOldCount": cleared,
                    "importedCount": imported
                }))
            }

            "toggle" => {
                let pid = get_opt_i64(args, "proxy_id")
                    .filter(|&p| p > 0)
                    .ok_or_else(|| "toggle 需要提供有效的 proxy_id".to_string())?;
                let enabled = get_opt_bool(args, "enabled").unwrap_or(true);
                self.with_refs(|r| {
                    r.db.set_proxy_enabled(pid, enabled)?;
                    r.route_resolver.reset_ip_loads();
                    Ok::<(), String>(())
                })?;
                self.notify_gui_mutation(false, true);
                Ok(json!({ "ok": true, "action": "toggle", "proxyId": pid, "enabled": enabled }))
            }

            "set_default" => {
                let pid = get_opt_i64(args, "proxy_id")
                    .filter(|&p| p > 0)
                    .ok_or_else(|| "set_default 需要提供有效的 proxy_id".to_string())?;
                self.with_refs(|r| {
                    r.db.set_default_proxy(pid)?;
                    r.route_resolver.reset_ip_loads();
                    Ok::<(), String>(())
                })?;
                self.notify_gui_mutation(false, true);
                Ok(json!({ "ok": true, "action": "set_default", "proxyId": pid }))
            }

            "delete" => {
                let mut pids = get_opt_i64_vec(args, "proxy_ids");
                if let Some(pid) = get_opt_i64(args, "proxy_id").filter(|&p| p > 0) {
                    if !pids.contains(&pid) {
                        pids.push(pid);
                    }
                }
                if pids.is_empty() {
                    return Err("delete 需要提供 proxy_id 或 proxy_ids".to_string());
                }
                self.with_refs(|r| -> Result<(), String> {
                    for pid in &pids {
                        r.db.delete_proxy(*pid)?;
                    }
                    r.route_resolver.reset_ip_loads();
                    Ok(())
                })?;
                self.notify_gui_mutation(true, true);
                Ok(json!({ "ok": true, "action": "delete", "deletedIds": pids }))
            }

            "disable_dead" => {
                let disabled = self.with_refs(|r| {
                    let n = r.db.disable_dead_proxies()?;
                    r.route_resolver.reset_ip_loads();
                    Ok::<usize, String>(n)
                })?;
                self.notify_gui_mutation(false, true);
                Ok(json!({ "ok": true, "action": "disable_dead", "disabledCount": disabled }))
            }

            "test_speed" => {
                let mut want_ids: HashSet<i64> =
                    get_opt_i64_vec(args, "proxy_ids").into_iter().collect();
                if let Some(pid) = get_opt_i64(args, "proxy_id").filter(|&p| p > 0) {
                    want_ids.insert(pid);
                }
                let proxies: Vec<ProxyConfig> = self.with_refs(|r| {
                    Ok::<Vec<ProxyConfig>, String>(
                        r.db.list_proxies()?
                            .into_iter()
                            .filter(|p| {
                                want_ids.is_empty()
                                    || p.proxy_id.map(|id| want_ids.contains(&id)).unwrap_or(false)
                            })
                            .collect(),
                    )
                })?;

                let sem = Arc::new(Semaphore::new(10));
                let mut handles = Vec::with_capacity(proxies.len());
                for px in proxies {
                    let sem_c = sem.clone();
                    handles.push(tokio::spawn(async move {
                        let _p = sem_c.acquire_owned().await.ok();
                        probe_proxy_latency(&px).await
                    }));
                }

                let mut outcomes = Vec::with_capacity(handles.len());
                let mut ok_count = 0usize;
                for h in handles {
                    if let Ok(out) = h.await {
                        if out.ok {
                            ok_count += 1;
                        }
                        let _ = self.with_refs(|r| {
                            r.db.update_proxy_latency(out.proxy_id, out.latency_ms)
                        });
                        outcomes.push(out);
                    }
                }
                if !outcomes.is_empty() {
                    self.notify_gui_mutation(false, false);
                }
                Ok(json!({
                    "ok": true,
                    "action": "test_speed",
                    "testedCount": outcomes.len(),
                    "reachableCount": ok_count,
                    "items": outcomes
                }))
            }

            "bind_accounts" => {
                let targets = self.select_visible_accounts(args, None, false)?;
                if targets.is_empty() {
                    return Err("bind_accounts 需要通过 account_ids 或 emails 指定目标账号".to_string());
                }
                let aids: Vec<i64> = targets.iter().filter_map(|a| a.account_id).collect();
                let pid_opt = get_opt_i64(args, "proxy_id").filter(|&p| p > 0);
                self.with_refs(|r| {
                    r.db.bind_accounts_proxy(&aids, pid_opt)?;
                    r.route_resolver.reset_ip_loads();
                    Ok::<(), String>(())
                })?;
                self.notify_gui_mutation(true, true);
                Ok(json!({
                    "ok": true,
                    "action": "bind_accounts",
                    "proxyId": pid_opt,
                    "boundAccountCount": aids.len(),
                    "accountIds": aids
                }))
            }

            "set_global_switch" => {
                let updated = self.with_refs(|r| -> Result<EnterpriseSettings, String> {
                    let mut s = r.db.load_enterprise_settings();
                    if let Some(en) = get_opt_bool(args, "proxy_fetch_enabled") {
                        s.proxy_fetch_enabled = en;
                    }
                    let pt_str = get_opt_str(args, "proxy_type");
                    if !pt_str.is_empty() {
                        s.proxy_type = ProxyType::from_str_lossy(&pt_str);
                    }
                    if let Some(max_ip) = get_opt_usize(args, "proxy_max_accounts_per_ip") {
                        s.proxy_max_accounts_per_ip = max_ip;
                    }
                    if args.contains_key("upstream_proxy_url") {
                        s.upstream_proxy_url = get_opt_str(args, "upstream_proxy_url");
                    }
                    if let Some(up_en) = get_opt_bool(args, "upstream_proxy_enabled") {
                        s.upstream_proxy_enabled = up_en;
                    }
                    if s.upstream_proxy_enabled {
                        if s.upstream_proxy_url.trim().is_empty() {
                            return Err("启用二级前置代理时必须提供 upstream_proxy_url".to_string());
                        }
                        if parse_single_proxy_spec(&s.upstream_proxy_url, ProxyType::Socks5)
                            .is_none()
                        {
                            return Err(format!(
                                "前置中转代理格式无效: {}",
                                s.upstream_proxy_url
                            ));
                        }
                    }
                    r.db.save_enterprise_settings(&s)?;
                    set_global_upstream_proxy(s.upstream_proxy_enabled, &s.upstream_proxy_url);
                    r.route_resolver.reset_ip_loads();
                    if let Some(app) = r.app {
                        let _ = app.emit(
                            "enterprise-settings-updated",
                            crate::sanitize_enterprise_for_frontend(s.clone()),
                        );
                    }
                    Ok(s)
                })?;
                self.notify_gui_mutation(false, true);
                Ok(json!({
                    "ok": true,
                    "action": "set_global_switch",
                    "proxyFetchEnabled": updated.proxy_fetch_enabled,
                    "defaultProxyType": updated.proxy_type.as_str(),
                    "proxyMaxAccountsPerIp": updated.proxy_max_accounts_per_ip,
                    "upstreamProxyEnabled": updated.upstream_proxy_enabled,
                    "upstreamProxyUrl": updated.upstream_proxy_url
                }))
            }

            other => Err(format!(
                "不支持的 action '{other}'，可选值：list / add / import_batch / fetch_from_api / toggle / set_default / delete / disable_dead / test_speed / bind_accounts / set_global_switch"
            )),
        }
    }

    // ======================== 26) maildesk_manage_plugins ========================
    async fn tool_manage_plugins(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let action = {
            let a = get_opt_str(args, "action").to_lowercase();
            if a.is_empty() {
                "list".to_string()
            } else {
                a
            }
        };
        let (db, paths, _, _, _) = self.clone_core_handles();

        let sync_lifecycle = || {
            self.with_refs(|r| {
                let _ = crate::icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(r.db, r.paths);
                let _ = crate::cf_temp_mail::reconcile_cf_temp_mail_to_maildesk_accounts(
                    r.db, r.paths,
                );
                if let (Some(app), Some(ref st)) = (r.app, r.app_state.as_ref()) {
                    crate::sync_after_plugin_lifecycle_change(app, st);
                }
            });
        };

        match action.as_str() {
            "list" => {
                let snap = crate::plugins::get_plugin_workspace_snapshot(&db, &paths)?;
                Ok(json!({
                    "ok": true,
                    "action": "list",
                    "installedCount": snap.installed.len(),
                    "marketplaceCount": snap.marketplace.len(),
                    "workspace": snap
                }))
            }

            "install" => {
                let pid = get_opt_str(args, "plugin_id");
                if pid.is_empty() {
                    return Err("install 需要提供 plugin_id（如 official.cloudflare-temp-mail）".to_string());
                }
                let _ = crate::plugins::install_marketplace_plugin(&db, &paths, &pid)?;
                let snap = crate::plugins::toggle_installed_plugin(&db, &paths, &pid, true)?;
                sync_lifecycle();
                Ok(json!({
                    "ok": true,
                    "action": "install",
                    "pluginId": pid,
                    "enabled": true,
                    "installedCount": snap.installed.len()
                }))
            }

            "enable" | "disable" => {
                let pid = get_opt_str(args, "plugin_id");
                if pid.is_empty() {
                    return Err(format!("{action} 需要提供 plugin_id"));
                }
                let en = action == "enable";
                let snap = crate::plugins::toggle_installed_plugin(&db, &paths, &pid, en)?;
                sync_lifecycle();
                Ok(json!({
                    "ok": true,
                    "action": action,
                    "pluginId": pid,
                    "enabled": en,
                    "installedCount": snap.installed.len()
                }))
            }

            "uninstall" => {
                let pid = get_opt_str(args, "plugin_id");
                if pid.is_empty() {
                    return Err("uninstall 需要提供 plugin_id".to_string());
                }
                let snap = crate::plugins::uninstall_plugin(&db, &paths, &pid)?;
                sync_lifecycle();
                Ok(json!({
                    "ok": true,
                    "action": "uninstall",
                    "pluginId": pid,
                    "installedCount": snap.installed.len()
                }))
            }

            "save_settings" => {
                let pid = get_opt_str(args, "plugin_id");
                if pid.is_empty() {
                    return Err("save_settings 需要提供 plugin_id".to_string());
                }
                let settings_obj = args
                    .get("settings")
                    .and_then(|v| v.as_object())
                    .cloned()
                    .ok_or_else(|| "save_settings 需要提供对象类型的 settings".to_string())?;
                let map: HashMap<String, Value> = settings_obj.into_iter().collect();
                let snap =
                    crate::plugins::save_installed_plugin_settings(&db, &paths, &pid, map)?;
                self.with_refs(|r| {
                    if let Some(app) = r.app {
                        let _ = app.emit("plugins-updated", ());
                    }
                });
                Ok(json!({
                    "ok": true,
                    "action": "save_settings",
                    "pluginId": pid,
                    "installedCount": snap.installed.len()
                }))
            }

            "import_local" => {
                let p = get_opt_str(args, "path");
                if p.is_empty() {
                    return Err("import_local 需要提供本地插件文件或目录路径 path".to_string());
                }
                let (name, snap) =
                    crate::plugins::import_local_plugin(&db, &paths, Path::new(&p))?;
                sync_lifecycle();
                Ok(json!({
                    "ok": true,
                    "action": "import_local",
                    "pluginName": name,
                    "installedCount": snap.installed.len()
                }))
            }

            "add_registry" => {
                let name = get_opt_str(args, "name");
                let url = get_opt_str(args, "url");
                if name.is_empty() || url.is_empty() {
                    return Err("add_registry 需要同时提供 name 与 url".to_string());
                }
                let snap =
                    crate::plugins::add_plugin_registry_source(&db, &paths, name, url).await?;
                self.with_refs(|r| {
                    if let Some(app) = r.app {
                        let _ = app.emit("plugins-updated", ());
                    }
                });
                Ok(json!({
                    "ok": true,
                    "action": "add_registry",
                    "registries": snap.registries
                }))
            }

            "remove_registry" => {
                let sid = get_opt_str(args, "source_id");
                if sid.is_empty() {
                    return Err("remove_registry 需要提供 source_id".to_string());
                }
                let snap = crate::plugins::remove_plugin_registry_source(&db, &paths, &sid)?;
                self.with_refs(|r| {
                    if let Some(app) = r.app {
                        let _ = app.emit("plugins-updated", ());
                    }
                });
                Ok(json!({
                    "ok": true,
                    "action": "remove_registry",
                    "registries": snap.registries
                }))
            }

            "refresh_registries" => {
                let snap = crate::plugins::refresh_plugin_registries(&db, &paths).await?;
                self.with_refs(|r| {
                    if let Some(app) = r.app {
                        let _ = app.emit("plugins-updated", ());
                    }
                });
                Ok(json!({
                    "ok": true,
                    "action": "refresh_registries",
                    "marketplaceCount": snap.marketplace.len(),
                    "registries": snap.registries
                }))
            }

            "rescan_messages" => {
                let db_c = db.clone();
                let paths_c = paths.clone();
                let updated = tokio::task::spawn_blocking(move || {
                    crate::plugins::rescan_stored_messages_with_plugins(&db_c, &paths_c)
                })
                .await
                .map_err(|e| format!("后台重扫任务异常: {e}"))??;
                self.notify_gui_mutation(false, false);
                Ok(json!({
                    "ok": true,
                    "action": "rescan_messages",
                    "updatedMessages": updated
                }))
            }

            other => Err(format!(
                "不支持的 action '{other}'，可选值：list / install / enable / disable / uninstall / save_settings / import_local / add_registry / remove_registry / refresh_registries / rescan_messages"
            )),
        }
    }

    // ======================== 27) maildesk_cf_temp_mail_list ========================
    fn tool_cf_temp_mail_list(
        &self,
        ent: &EnterpriseSettings,
        args: &Map<String, Value>,
    ) -> Result<Value, String> {
        let include_jwt = get_opt_bool(args, "include_jwt").unwrap_or(true);
        let auto_enable = get_opt_bool(args, "auto_enable").unwrap_or(true);

        let is_active =
            self.with_refs(|r| crate::plugins::is_cf_temp_mail_plugin_active(r.db, r.paths));
        if !is_active {
            if auto_enable && ent.mcp_allow_write {
                let _ = self.ensure_official_plugin_active("official.cloudflare-temp-mail")?;
            } else {
                return Err(
                    "「Cloudflare 域名临时邮箱套件」插件当前未安装或未启用".to_string(),
                );
            }
        }

        self.with_refs(|r| {
            let _ = crate::cf_temp_mail::reconcile_cf_temp_mail_to_maildesk_accounts(r.db, r.paths);
            let snap = crate::cf_temp_mail::get_cf_temp_mail_snapshot(r.db);
            let jwt_map = if include_jwt {
                crate::cf_temp_mail::export_cf_temp_mail_credentials(r.db, None).unwrap_or_default()
            } else {
                HashMap::new()
            };

            let addresses: Vec<Value> = snap
                .addresses
                .iter()
                .map(|addr| {
                    let mut v = serde_json::to_value(addr).unwrap_or_else(|_| json!({}));
                    if include_jwt {
                        if let Some(m) = v.as_object_mut() {
                            let jwt = jwt_map.get(&addr.id).cloned().unwrap_or_default();
                            m.insert("jwt".to_string(), Value::String(jwt));
                        }
                    }
                    v
                })
                .collect();

            Ok(json!({
                "ok": true,
                "workerUrl": snap.config.worker_url,
                "defaultDomain": snap.config.default_domain,
                "availableDomains": snap.config.available_domains,
                "hasSitePassword": snap.config.has_site_password,
                "hasAdminPassword": snap.config.has_admin_password,
                "enablePrefix": snap.config.enable_prefix,
                "defaultPrefix": snap.config.default_prefix,
                "proxyId": snap.config.proxy_id,
                "includeJwt": include_jwt,
                "totalAddresses": addresses.len(),
                "addresses": addresses
            }))
        })
    }

    // ======================== 28) maildesk_cf_temp_mail_create ========================
    async fn tool_cf_temp_mail_create(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let count = get_opt_usize(args, "count").unwrap_or(1).clamp(1, 50);
        let domain = get_opt_str(args, "domain");
        let prefix = get_opt_str(args, "prefix");
        let note = get_opt_str(args, "note");

        let _ = self.ensure_official_plugin_active("official.cloudflare-temp-mail")?;
        let (db, paths, logger, _, _) = self.clone_core_handles();

        let out = crate::cf_temp_mail::batch_create_cf_temp_mail(
            &db, &paths, &logger, count, domain, prefix, note,
        )
        .await?;
        let _ = crate::cf_temp_mail::reconcile_cf_temp_mail_to_maildesk_accounts(&db, &paths);

        if out.created_count > 0 {
            self.with_refs(|r| {
                if let Some(app) = r.app {
                    crate::refresh_tray_dynamic_labels(app);
                    let _ = app.emit("accounts-updated", ());
                    let _ = app.emit("cf-temp-mail-updated", ());
                    let _ = app.emit("local-api-mutated", ());
                }
            });
        }

        if out.created_count == 0 && !out.errors.is_empty() {
            return Err(out.errors.join("；"));
        }

        let snap = crate::cf_temp_mail::get_cf_temp_mail_snapshot(&db);
        let jwt_map =
            crate::cf_temp_mail::export_cf_temp_mail_credentials(&db, None).unwrap_or_default();
        let created_set: HashSet<String> = out
            .created_emails
            .iter()
            .map(|e| e.to_ascii_lowercase())
            .collect();
        let created_credentials: Vec<Value> = snap
            .addresses
            .iter()
            .filter(|a| created_set.contains(&a.email.to_ascii_lowercase()))
            .map(|a| {
                json!({
                    "addressId": a.id,
                    "email": a.email,
                    "jwt": jwt_map.get(&a.id).cloned().unwrap_or_default(),
                    "maildeskAccountId": a.maildesk_account_id
                })
            })
            .collect();

        Ok(json!({
            "ok": true,
            "createdCount": out.created_count,
            "failedCount": out.failed_count,
            "createdEmails": out.created_emails,
            "createdCredentials": created_credentials,
            "errors": out.errors
        }))
    }

    // ======================== 29) maildesk_cf_temp_mail_manage ========================
    async fn tool_cf_temp_mail_manage(
        &self,
        ent: &EnterpriseSettings,
        args: &Map<String, Value>,
    ) -> Result<Value, String> {
        let action = get_opt_str(args, "action").to_lowercase();
        let save_path = get_opt_str(args, "save_path");
        if (!save_path.is_empty() || action != "export_credentials") && !ent.mcp_allow_write {
            return Err(MCP_READONLY_GUARD_MSG.to_string());
        }

        if ent.mcp_allow_write {
            let _ = self.ensure_official_plugin_active("official.cloudflare-temp-mail")?;
        }
        let (db, paths, logger, _, _) = self.clone_core_handles();

        let notify_cf = || {
            self.with_refs(|r| {
                if let Some(app) = r.app {
                    crate::refresh_tray_dynamic_labels(app);
                    let _ = app.emit("accounts-updated", ());
                    let _ = app.emit("cf-temp-mail-updated", ());
                    let _ = app.emit("local-api-mutated", ());
                }
            });
        };

        match action.as_str() {
            "save_config" => {
                let cur = crate::cf_temp_mail::get_cf_temp_mail_snapshot(&db).config;
                let worker_url = if args.contains_key("worker_url") {
                    get_opt_str(args, "worker_url")
                } else {
                    cur.worker_url
                };
                let default_domain = if args.contains_key("default_domain") {
                    get_opt_str(args, "default_domain")
                } else {
                    cur.default_domain
                };
                let site_pw = args
                    .get("site_password")
                    .and_then(|v| v.as_str())
                    .unwrap_or("__KEEP_EXISTING__")
                    .to_string();
                let admin_pw = args
                    .get("admin_password")
                    .and_then(|v| v.as_str())
                    .unwrap_or("__KEEP_EXISTING__")
                    .to_string();
                let enable_prefix =
                    get_opt_bool(args, "enable_prefix").unwrap_or(cur.enable_prefix);
                let default_prefix = if args.contains_key("default_prefix") {
                    get_opt_str(args, "default_prefix")
                } else {
                    cur.default_prefix
                };
                let proxy_id = if args.contains_key("proxy_id") {
                    get_opt_i64(args, "proxy_id").filter(|&p| p > 0)
                } else {
                    cur.proxy_id
                };
                let probe_remote = get_opt_bool(args, "probe_remote").unwrap_or(true);

                let snap = crate::cf_temp_mail::save_cf_temp_mail_config(
                    &db,
                    &paths,
                    &logger,
                    worker_url,
                    default_domain,
                    site_pw,
                    admin_pw,
                    enable_prefix,
                    default_prefix,
                    proxy_id,
                    probe_remote,
                )
                .await?;
                notify_cf();
                Ok(json!({
                    "ok": true,
                    "action": "save_config",
                    "config": snap.config,
                    "totalAddresses": snap.addresses.len()
                }))
            }

            "import_jwt" => {
                let raw = {
                    let r = get_opt_str(args, "raw_text");
                    if r.is_empty() {
                        get_opt_str(args, "jwt")
                    } else {
                        r
                    }
                };
                if raw.is_empty() {
                    return Err("import_jwt 需要提供 raw_text（或 jwt）参数".to_string());
                }
                let note = get_opt_str(args, "note");
                let out =
                    crate::cf_temp_mail::import_cf_temp_mail_jwt(&db, &paths, &logger, raw, note)?;
                notify_cf();
                Ok(json!({
                    "ok": true,
                    "action": "import_jwt",
                    "createdCount": out.created_count,
                    "failedCount": out.failed_count,
                    "createdEmails": out.created_emails,
                    "errors": out.errors
                }))
            }

            "sync_inbox" => {
                let mut addr_id_opt = {
                    let id = get_opt_str(args, "address_id");
                    if id.is_empty() {
                        None
                    } else {
                        Some(id)
                    }
                };
                let email = get_opt_str(args, "email").to_lowercase();
                if addr_id_opt.is_none() && !email.is_empty() {
                    let snap = crate::cf_temp_mail::get_cf_temp_mail_snapshot(&db);
                    addr_id_opt = snap
                        .addresses
                        .into_iter()
                        .find(|a| a.email.eq_ignore_ascii_case(&email))
                        .map(|a| a.id);
                    if addr_id_opt.is_none() {
                        return Err(format!("未找到 Cloudflare 临时邮箱: {email}"));
                    }
                }
                let inserted =
                    crate::cf_temp_mail::sync_cf_temp_mail_inbox(&db, &paths, &logger, addr_id_opt)
                        .await?;
                notify_cf();
                Ok(json!({
                    "ok": true,
                    "action": "sync_inbox",
                    "insertedMessages": inserted
                }))
            }

            "delete_address" => {
                let mut addr_id = get_opt_str(args, "address_id");
                let email = get_opt_str(args, "email").to_lowercase();
                if addr_id.is_empty() && !email.is_empty() {
                    let snap = crate::cf_temp_mail::get_cf_temp_mail_snapshot(&db);
                    if let Some(found) = snap
                        .addresses
                        .into_iter()
                        .find(|a| a.email.eq_ignore_ascii_case(&email))
                    {
                        addr_id = found.id;
                    }
                }
                if addr_id.is_empty() {
                    return Err("delete_address 需要提供有效的 address_id 或 email".to_string());
                }
                let snap =
                    crate::cf_temp_mail::delete_cf_temp_mail_address(&db, &paths, &addr_id)?;
                notify_cf();
                Ok(json!({
                    "ok": true,
                    "action": "delete_address",
                    "deletedAddressId": addr_id,
                    "remainingCount": snap.addresses.len()
                }))
            }

            "export_credentials" => {
                let snap = crate::cf_temp_mail::get_cf_temp_mail_snapshot(&db);
                let jwt_map = crate::cf_temp_mail::export_cf_temp_mail_credentials(&db, None)?;
                let mut lines = Vec::with_capacity(snap.addresses.len());
                let mut items = Vec::with_capacity(snap.addresses.len());
                for addr in &snap.addresses {
                    let jwt = jwt_map.get(&addr.id).cloned().unwrap_or_default();
                    lines.push(format!("{}----{}", addr.email, jwt));
                    items.push(json!({
                        "addressId": addr.id,
                        "email": addr.email,
                        "domain": addr.domain,
                        "jwt": jwt,
                        "note": addr.note
                    }));
                }
                let text = lines.join("\n");
                let saved_val = if !save_path.is_empty() {
                    write_file_ensuring_parent(Path::new(&save_path), text.as_bytes())?;
                    Value::String(save_path)
                } else {
                    Value::Null
                };
                Ok(json!({
                    "ok": true,
                    "action": "export_credentials",
                    "count": items.len(),
                    "renderedText": text,
                    "savedPath": saved_val,
                    "credentials": items
                }))
            }

            other => Err(format!(
                "不支持的 action '{other}'，可选值：save_config / import_jwt / sync_inbox / delete_address / export_credentials"
            )),
        }
    }

    // ======================== 30) maildesk_icloud_hme_list ========================
    fn tool_icloud_hme_list(
        &self,
        ent: &EnterpriseSettings,
        args: &Map<String, Value>,
    ) -> Result<Value, String> {
        let auto_enable = get_opt_bool(args, "auto_enable").unwrap_or(true);
        let is_active =
            self.with_refs(|r| crate::plugins::is_icloud_hme_plugin_active(r.db, r.paths));
        if !is_active {
            if auto_enable && ent.mcp_allow_write {
                let _ = self.ensure_official_plugin_active("official.icloud-hme-suite")?;
            } else {
                return Err("「iCloud 隐藏邮件别名套件」插件当前未安装或未启用".to_string());
            }
        }

        self.with_refs(|r| {
            let _ = crate::icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(r.db, r.paths);
            let snap = crate::icloud_hme::get_icloud_hme_workspace(r.db, r.icloud_hme);
            Ok(json!({
                "ok": true,
                "totalMasterAccounts": snap.accounts.len(),
                "totalAliases": snap.aliases.len(),
                "scheduler": snap.scheduler,
                "loginInProgress": snap.login_in_progress,
                "accounts": snap.accounts,
                "aliases": snap.aliases
            }))
        })
    }

    // ======================== 31) maildesk_icloud_hme_create ========================
    async fn tool_icloud_hme_create(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let count = get_opt_usize(args, "count").unwrap_or(1).clamp(1, 20);
        let mut account_ids = get_opt_string_vec(args, "hme_account_ids");
        let single_hme = get_opt_str(args, "hme_account_id");
        if !single_hme.is_empty() && !account_ids.contains(&single_hme) {
            account_ids.push(single_hme);
        }
        let label_prefix = get_opt_str(args, "label_prefix");
        let interval_ms = get_opt_usize(args, "interval_ms").unwrap_or(800) as u64;

        let _ = self.ensure_official_plugin_active("official.icloud-hme-suite")?;
        let (db, paths, logger, _, hme_rt) = self.clone_core_handles();

        let out = crate::icloud_hme::create_icloud_hme_aliases_batch(
            &db,
            &hme_rt,
            &logger,
            account_ids,
            count,
            label_prefix,
            interval_ms,
        )
        .await?;
        crate::plugins::record_plugin_execution(&db, "official.icloud-hme-suite");
        let _ = crate::icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&db, &paths);

        if out.created_count > 0 {
            self.with_refs(|r| {
                if let Some(app) = r.app {
                    crate::refresh_tray_dynamic_labels(app);
                    let _ = app.emit("accounts-updated", ());
                    let _ = app.emit("icloud-hme-updated", ());
                    let _ = app.emit("local-api-mutated", ());
                }
            });
        }

        if out.created_count == 0 && out.failed_count > 0 {
            let errs: Vec<String> = out
                .items
                .iter()
                .filter(|it| !it.ok && !it.error.is_empty())
                .map(|it| format!("{}: {}", it.account_name, it.error))
                .collect();
            return Err(if errs.is_empty() {
                "创建 iCloud 隐藏邮件别名失败".to_string()
            } else {
                errs.join("；")
            });
        }

        let created_aliases: Vec<Value> = out
            .items
            .iter()
            .filter(|it| it.ok)
            .map(|it| {
                json!({
                    "email": it.email,
                    "label": it.label,
                    "accountId": it.account_id,
                    "accountName": it.account_name
                })
            })
            .collect();

        Ok(json!({
            "ok": true,
            "createdCount": out.created_count,
            "failedCount": out.failed_count,
            "hitLimit": out.hit_limit,
            "createdAliases": created_aliases
        }))
    }

    // ======================== 32) maildesk_icloud_hme_manage ========================
    async fn tool_icloud_hme_manage(
        &self,
        _ent: &EnterpriseSettings,
        args: &Map<String, Value>,
    ) -> Result<Value, String> {
        let action = get_opt_str(args, "action").to_lowercase();
        let _ = self.ensure_official_plugin_active("official.icloud-hme-suite")?;
        let (db, paths, logger, _, hme_rt) = self.clone_core_handles();

        let hme_aid_arg = {
            let id = get_opt_str(args, "hme_account_id");
            if id.is_empty() {
                get_opt_str(args, "account_id")
            } else {
                id
            }
        };

        let notify_hme = || {
            let _ = crate::icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&db, &paths);
            self.with_refs(|r| {
                if let Some(app) = r.app {
                    crate::refresh_tray_dynamic_labels(app);
                    let _ = app.emit("icloud-hme-updated", ());
                    let _ = app.emit("accounts-updated", ());
                    let _ = app.emit("local-api-mutated", ());
                }
            });
        };

        let resolve_alias_meta = |hme_id: String, anon_id: String, email: String| -> Result<(String, String, String), String> {
            if !hme_id.is_empty() && !anon_id.is_empty() && !email.is_empty() {
                return Ok((hme_id, anon_id, email));
            }
            let snap = crate::icloud_hme::get_icloud_hme_workspace(&db, &hme_rt);
            if let Some(found) = snap.aliases.into_iter().find(|a| {
                (!email.is_empty() && a.email.eq_ignore_ascii_case(&email))
                    || (!anon_id.is_empty() && a.anonymous_id == anon_id)
            }) {
                Ok((
                    if hme_id.is_empty() { found.account_id } else { hme_id },
                    if anon_id.is_empty() { found.anonymous_id } else { anon_id },
                    if email.is_empty() { found.email } else { email },
                ))
            } else {
                Err("未找到目标 iCloud 隐藏邮件别名，请提供有效的 email 或 anonymous_id".to_string())
            }
        };

        match action.as_str() {
            "upsert_cookie" => {
                let cookie = {
                    let c = get_opt_str(args, "cookie");
                    if c.is_empty() {
                        get_opt_str(args, "cookie_input")
                    } else {
                        c
                    }
                };
                if cookie.is_empty() {
                    return Err("upsert_cookie 需要提供 cookie 字符串或 JSON".to_string());
                }
                let name = get_opt_str(args, "name");
                let host = {
                    let h = get_opt_str(args, "host");
                    if h.is_empty() {
                        "icloud.com".to_string()
                    } else {
                        h
                    }
                };
                let target_opt = if hme_aid_arg.is_empty() {
                    None
                } else {
                    Some(hme_aid_arg.as_str())
                };
                let outcome = crate::icloud_hme::upsert_icloud_hme_cookie(
                    &db,
                    &hme_rt,
                    &logger,
                    &name,
                    &cookie,
                    &host,
                    target_opt,
                )
                .await?;
                crate::plugins::record_plugin_execution(&db, "official.icloud-hme-suite");
                notify_hme();
                Ok(json!({
                    "ok": true,
                    "action": "upsert_cookie",
                    "upsertAction": outcome.action,
                    "syncedAliases": outcome.synced_aliases,
                    "account": outcome.account
                }))
            }

            "login_webview" => {
                let Some(app) = self.with_refs(|r| r.app.cloned()) else {
                    return Err("login_webview 仅在 MailDesk 桌面 GUI 运行时可用（无头模式请使用 upsert_cookie）".to_string());
                };
                let name = get_opt_str(args, "name");
                let host = {
                    let h = get_opt_str(args, "host");
                    if h.is_empty() {
                        "icloud.com".to_string()
                    } else {
                        h
                    }
                };
                let target_opt = if hme_aid_arg.is_empty() {
                    None
                } else {
                    Some(hme_aid_arg)
                };
                let outcome = crate::icloud_hme::login_icloud_hme_webview(
                    app,
                    paths.clone(),
                    db.clone(),
                    hme_rt.clone(),
                    logger.clone(),
                    name,
                    host,
                    target_opt,
                )
                .await?;
                crate::plugins::record_plugin_execution(&db, "official.icloud-hme-suite");
                notify_hme();
                Ok(json!({
                    "ok": true,
                    "action": "login_webview",
                    "syncedAliases": outcome.synced_aliases,
                    "account": outcome.account
                }))
            }

            "validate" => {
                if hme_aid_arg.is_empty() {
                    return Err("validate 需要提供 hme_account_id".to_string());
                }
                let snap = crate::icloud_hme::validate_icloud_hme_account(
                    &db,
                    &hme_rt,
                    &logger,
                    &hme_aid_arg,
                )
                .await?;
                notify_hme();
                Ok(json!({
                    "ok": true,
                    "action": "validate",
                    "accounts": snap.accounts
                }))
            }

            "sync_aliases" => {
                let snap =
                    crate::icloud_hme::sync_all_icloud_hme_aliases(&db, &hme_rt, &logger).await?;
                notify_hme();
                Ok(json!({
                    "ok": true,
                    "action": "sync_aliases",
                    "totalAliases": snap.aliases.len(),
                    "accounts": snap.accounts
                }))
            }

            "update_forward_to" => {
                let fwd = get_opt_str(args, "forward_to_email");
                if hme_aid_arg.is_empty() || fwd.is_empty() {
                    return Err("update_forward_to 需要同时提供 hme_account_id 与 forward_to_email".to_string());
                }
                let _ = crate::icloud_hme::update_icloud_hme_forward_to(
                    &db,
                    &hme_rt,
                    &logger,
                    &hme_aid_arg,
                    &fwd,
                )
                .await?;
                notify_hme();
                Ok(json!({
                    "ok": true,
                    "action": "update_forward_to",
                    "hmeAccountId": hme_aid_arg,
                    "forwardToEmail": fwd
                }))
            }

            "toggle_alias" => {
                let active = get_opt_bool(args, "active").unwrap_or(true);
                let (acc_id, anon_id, email) = resolve_alias_meta(
                    hme_aid_arg,
                    get_opt_str(args, "anonymous_id"),
                    get_opt_str(args, "email"),
                )?;
                let _ = crate::icloud_hme::toggle_icloud_hme_alias_active(
                    &db, &hme_rt, &logger, &acc_id, &anon_id, &email, active,
                )
                .await?;
                notify_hme();
                Ok(json!({
                    "ok": true,
                    "action": "toggle_alias",
                    "email": email,
                    "active": active
                }))
            }

            "delete_alias" => {
                let (acc_id, anon_id, email) = resolve_alias_meta(
                    hme_aid_arg,
                    get_opt_str(args, "anonymous_id"),
                    get_opt_str(args, "email"),
                )?;
                let snap = crate::icloud_hme::delete_icloud_hme_alias(
                    &db, &hme_rt, &logger, &acc_id, &anon_id, &email,
                )
                .await?;
                notify_hme();
                Ok(json!({
                    "ok": true,
                    "action": "delete_alias",
                    "deletedEmail": email,
                    "remainingAliases": snap.aliases.len()
                }))
            }

            "refresh_mails" => {
                let target_opt = if hme_aid_arg.is_empty() {
                    None
                } else {
                    Some(hme_aid_arg.as_str())
                };
                let (inserted, snap) = crate::icloud_hme::refresh_icloud_hme_mails(
                    &db, &paths, &hme_rt, &logger, target_opt,
                )
                .await?;
                notify_hme();
                Ok(json!({
                    "ok": true,
                    "action": "refresh_mails",
                    "insertedMessages": inserted,
                    "totalAliases": snap.aliases.len()
                }))
            }

            "bind_imap" => {
                let icloud_email = get_opt_str(args, "icloud_email");
                let app_pw = get_opt_str(args, "app_password");
                if hme_aid_arg.is_empty() || icloud_email.is_empty() || app_pw.is_empty() {
                    return Err("bind_imap 需要提供 hme_account_id、icloud_email 与 app_password".to_string());
                }
                let (bound_id, _) = crate::icloud_hme::bind_icloud_hme_imap_to_maildesk(
                    &db,
                    &hme_rt,
                    &logger,
                    &hme_aid_arg,
                    &icloud_email,
                    &app_pw,
                )
                .await?;
                let _ = crate::icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&db, &paths);
                self.notify_gui_mutation(true, true);
                self.with_refs(|r| {
                    if let Some(app) = r.app {
                        let _ = app.emit("icloud-hme-updated", ());
                    }
                });
                Ok(json!({
                    "ok": true,
                    "action": "bind_imap",
                    "hmeAccountId": hme_aid_arg,
                    "boundMaildeskAccountId": bound_id,
                    "icloudEmail": icloud_email
                }))
            }

            "configure_scheduler" => {
                let cur = crate::icloud_hme::get_icloud_hme_workspace(&db, &hme_rt)
                    .scheduler
                    .config;
                let cfg = ICloudHmeSchedulerConfig {
                    enabled: get_opt_bool(args, "enabled").unwrap_or(cur.enabled),
                    interval_minutes: get_opt_usize(args, "interval_minutes")
                        .map(|v| v as u32)
                        .unwrap_or(cur.interval_minutes),
                    count_per_account: get_opt_usize(args, "count_per_account")
                        .map(|v| v as u32)
                        .unwrap_or(cur.count_per_account),
                    label_prefix: if args.contains_key("label_prefix") {
                        get_opt_str(args, "label_prefix")
                    } else {
                        cur.label_prefix
                    },
                };
                let app_opt = self.with_refs(|r| r.app.cloned());
                let snap = crate::icloud_hme::configure_icloud_hme_scheduler_opt(
                    app_opt,
                    db.clone(),
                    hme_rt.clone(),
                    logger.clone(),
                    cfg,
                )?;
                self.with_refs(|r| {
                    if let Some(app) = r.app {
                        let _ = app.emit("icloud-hme-updated", ());
                    }
                });
                Ok(json!({
                    "ok": true,
                    "action": "configure_scheduler",
                    "scheduler": snap.scheduler
                }))
            }

            "run_scheduler_now" => {
                let app_opt = self.with_refs(|r| r.app.cloned());
                let out = crate::icloud_hme::run_one_scheduler_round(
                    app_opt.as_ref(),
                    &db,
                    &hme_rt,
                    &logger,
                )
                .await?;
                notify_hme();
                Ok(json!({
                    "ok": true,
                    "action": "run_scheduler_now",
                    "createdCount": out.created_count,
                    "failedCount": out.failed_count,
                    "hitLimit": out.hit_limit
                }))
            }

            "rename_account" => {
                let name = get_opt_str(args, "name");
                if hme_aid_arg.is_empty() || name.is_empty() {
                    return Err("rename_account 需要提供 hme_account_id 与 name".to_string());
                }
                let snap =
                    crate::icloud_hme::rename_icloud_hme_account(&db, &hme_rt, &hme_aid_arg, &name)?;
                self.with_refs(|r| {
                    if let Some(app) = r.app {
                        let _ = app.emit("icloud-hme-updated", ());
                    }
                });
                Ok(json!({
                    "ok": true,
                    "action": "rename_account",
                    "accounts": snap.accounts
                }))
            }

            "remove_account" => {
                if hme_aid_arg.is_empty() {
                    return Err("remove_account 需要提供 hme_account_id".to_string());
                }
                let snap = crate::icloud_hme::remove_icloud_hme_account(
                    &paths,
                    &db,
                    &hme_rt,
                    &hme_aid_arg,
                )?;
                notify_hme();
                Ok(json!({
                    "ok": true,
                    "action": "remove_account",
                    "remainingAccounts": snap.accounts.len()
                }))
            }

            other => Err(format!(
                "不支持的 action '{other}'，可选值：upsert_cookie / login_webview / validate / sync_aliases / update_forward_to / toggle_alias / delete_alias / refresh_mails / bind_imap / configure_scheduler / run_scheduler_now / rename_account / remove_account"
            )),
        }
    }

    // ======================== 33) maildesk_automation_and_system ========================
    async fn tool_automation_and_system(&self, args: &Map<String, Value>) -> Result<Value, String> {
        let action = {
            let a = get_opt_str(args, "action").to_lowercase();
            if a.is_empty() {
                "get_settings".to_string()
            } else {
                a
            }
        };
        let (db, paths, logger, _, _) = self.clone_core_handles();

        match action.as_str() {
            "get_settings" => {
                let ent = db.load_enterprise_settings();
                let ui = db.load_ui_preferences();
                Ok(json!({
                    "ok": true,
                    "action": "get_settings",
                    "enterprise": ent,
                    "ui": ui
                }))
            }

            "update_settings" => {
                let prev_ent = db.load_enterprise_settings();
                let prev_ui = db.load_ui_preferences();

                let mut ent_val =
                    serde_json::to_value(&prev_ent).map_err(|e| e.to_string())?;
                let mut ui_val =
                    serde_json::to_value(&prev_ui).map_err(|e| e.to_string())?;

                if let Some(ent_patch) = args.get("enterprise").and_then(|v| v.as_object()) {
                    merge_json_object_case_flexible(&mut ent_val, ent_patch);
                }
                if let Some(ui_patch) = args.get("ui").and_then(|v| v.as_object()) {
                    merge_json_object_case_flexible(&mut ui_val, ui_patch);
                }
                // 同时兼容直接在顶层传入的 EnterpriseSettings / UiPreferences 字段
                let mut top_patch = args.clone();
                top_patch.remove("action");
                top_patch.remove("enterprise");
                top_patch.remove("ui");
                if !top_patch.is_empty() {
                    merge_json_object_case_flexible(&mut ent_val, &top_patch);
                    merge_json_object_case_flexible(&mut ui_val, &top_patch);
                }

                let mut next_ent: EnterpriseSettings = serde_json::from_value(ent_val)
                    .map_err(|e| format!("解析 EnterpriseSettings 失败: {e}"))?;
                let next_ui: UiPreferences = serde_json::from_value::<UiPreferences>(ui_val)
                    .map_err(|e| format!("解析 UiPreferences 失败: {e}"))?
                    .normalized();

                validate_custom_regex(&next_ent.extract_pattern)?;
                next_ent.app_lock_pin_hash = prev_ent.app_lock_pin_hash.clone();
                if next_ent.local_api_token.trim().is_empty() {
                    next_ent.local_api_token = if prev_ent.local_api_token.trim().is_empty() {
                        generate_local_api_token()
                    } else {
                        prev_ent.local_api_token.clone()
                    };
                }
                next_ent.local_api_port = next_ent.local_api_port.clamp(1024, 65534);
                next_ent.ip_concurrency = next_ent.ip_concurrency.clamp(1, 50);
                next_ent.schedule_interval = next_ent.schedule_interval.clamp(1, 10080);

                if next_ent.upstream_proxy_enabled {
                    if next_ent.upstream_proxy_url.trim().is_empty() {
                        return Err("开启前置中转代理时必须提供 upstreamProxyUrl".to_string());
                    }
                    if parse_single_proxy_spec(&next_ent.upstream_proxy_url, ProxyType::Socks5)
                        .is_none()
                    {
                        return Err(format!(
                            "前置中转代理格式无效: {}",
                            next_ent.upstream_proxy_url
                        ));
                    }
                }

                let rule_changed = prev_ent.extract_keywords != next_ent.extract_keywords
                    || prev_ent.extract_pattern != next_ent.extract_pattern;

                db.save_enterprise_settings(&next_ent)?;
                db.save_ui_preferences(&next_ui)?;
                set_global_upstream_proxy(
                    next_ent.upstream_proxy_enabled,
                    &next_ent.upstream_proxy_url,
                );
                logger.prune_old_logs(next_ent.log_retention_days);
                if rule_changed {
                    let db_c = db.clone();
                    let paths_c = paths.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        crate::plugins::rescan_stored_messages_with_plugins(&db_c, &paths_c)
                    })
                    .await;
                }

                self.with_refs(|r| {
                    r.route_resolver.reset_ip_loads();
                    if let (Some(app), Some(ref st)) = (r.app, r.app_state.as_ref()) {
                        let eff_locale = crate::resolve_rust_locale(&next_ui.language).to_string();
                        if let Ok(mut g) = st.active_locale.lock() {
                            *g = eff_locale.clone();
                        }
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.set_background_color(Some(crate::theme_native_bg_color(
                                &next_ui.theme_id,
                            )));
                            let _ = win.set_title(crate::localized_window_title(&eff_locale));
                            crate::set_window_screen_capture_protection(
                                &win,
                                next_ent.privacy_screen_shield,
                            );
                        }
                        if let Some(tw) = app.get_webview_window("tray_menu") {
                            let _ = tw.set_background_color(Some(crate::theme_native_bg_color(
                                &next_ui.theme_id,
                            )));
                            crate::win_native::apply_win11_tray_popup_style(
                                &tw,
                                crate::is_dark_theme_id(&next_ui.theme_id),
                            );
                        }
                        let _ = sync_windows_autostart(
                            next_ent.auto_start_enabled,
                            next_ent.start_minimized,
                        );
                        if let Ok(hk) = st.hotkeys.lock() {
                            hk.set_enabled(next_ent.global_hotkeys_enabled);
                        }
                        st.local_api.sync_with_app(app);
                        crate::sync_idle_watchers(app);
                        crate::refresh_tray_dynamic_labels(app);
                        let _ = app.emit(
                            "enterprise-settings-updated",
                            crate::sanitize_enterprise_for_frontend(next_ent.clone()),
                        );
                        let _ = app.emit("ui-preferences-restored", &next_ui);
                        let _ = app.emit(
                            "tray-state-updated",
                            crate::build_tray_menu_state_payload(app),
                        );
                    }
                });
                self.notify_gui_mutation(false, true);

                Ok(json!({
                    "ok": true,
                    "action": "update_settings",
                    "enterprise": next_ent,
                    "ui": next_ui
                }))
            }

            "list_webhooks" => {
                let list = db.list_webhooks()?;
                Ok(json!({
                    "ok": true,
                    "action": "list_webhooks",
                    "count": list.len(),
                    "webhooks": list
                }))
            }

            "save_webhook" => {
                let wh = parse_webhook_from_args(args)?;
                let (prepared, _) = prepare_and_authorize_webhook(&db, wh)?;
                let id = db.upsert_webhook(&prepared)?;
                self.notify_gui_mutation(false, false);
                Ok(json!({
                    "ok": true,
                    "action": "save_webhook",
                    "webhookId": id,
                    "url": prepared.url
                }))
            }

            "delete_webhook" => {
                let wid = get_opt_i64(args, "webhook_id")
                    .filter(|&w| w > 0)
                    .ok_or_else(|| "delete_webhook 需要提供有效的 webhook_id".to_string())?;
                db.delete_webhook(wid)?;
                self.notify_gui_mutation(false, false);
                Ok(json!({ "ok": true, "action": "delete_webhook", "webhookId": wid }))
            }

            "test_webhook" => {
                let wh = if let Some(wid) = get_opt_i64(args, "webhook_id").filter(|&w| w > 0) {
                    db.list_webhooks()?
                        .into_iter()
                        .find(|w| w.webhook_id == Some(wid))
                        .ok_or_else(|| format!("未找到 ID 为 {wid} 的 Webhook"))?
                } else {
                    parse_webhook_from_args(args)?
                };
                let (prepared, allowed_hosts) = prepare_and_authorize_webhook(&db, wh)?;
                let sample = WebhookPushMessage {
                    account_email: "mcp-test@maildesk.local".to_string(),
                    sender: "MailDesk MCP <notify@maildesk.app>".to_string(),
                    subject: "MailDesk MCP Webhook 连通性测试".to_string(),
                    primary_code: "849206".to_string(),
                    all_matches: vec!["849206".to_string()],
                    primary_link: Some("https://github.com/17sho/MailDesk".to_string()),
                    is_test: true,
                };
                let resp_msg = push_formatted_webhook(&prepared, &allowed_hosts, &sample).await?;
                Ok(json!({
                    "ok": true,
                    "action": "test_webhook",
                    "detail": resp_msg
                }))
            }

            "list_automation_rules" => {
                let rules = db.list_automation_rules()?;
                Ok(json!({
                    "ok": true,
                    "action": "list_automation_rules",
                    "count": rules.len(),
                    "rules": rules
                }))
            }

            "save_automation_rule" => {
                let rule = parse_automation_rule_from_args(args)?;
                validate_custom_regex(&rule.pattern)?;
                let id = db.upsert_automation_rule(&rule)?;
                self.notify_gui_mutation(false, false);
                Ok(json!({
                    "ok": true,
                    "action": "save_automation_rule",
                    "ruleId": id,
                    "name": rule.name
                }))
            }

            "delete_automation_rule" => {
                let rid = get_opt_i64(args, "rule_id")
                    .filter(|&r| r > 0)
                    .ok_or_else(|| "delete_automation_rule 需要提供有效的 rule_id".to_string())?;
                db.delete_automation_rule(rid)?;
                self.notify_gui_mutation(false, false);
                Ok(json!({ "ok": true, "action": "delete_automation_rule", "ruleId": rid }))
            }

            "list_schedules" => {
                let schedules = db.list_schedules()?;
                Ok(json!({
                    "ok": true,
                    "action": "list_schedules",
                    "count": schedules.len(),
                    "schedules": schedules
                }))
            }

            "save_schedule" => {
                let group_id = get_opt_i64(args, "group_id").filter(|&g| g > 0);
                let interval = get_opt_usize(args, "interval_minutes")
                    .unwrap_or(5)
                    .clamp(1, 10080) as u32;
                let enabled = get_opt_bool(args, "enabled").unwrap_or(true);
                db.upsert_schedule(group_id, interval, enabled)?;
                if group_id.is_none() {
                    let mut ent = db.load_enterprise_settings();
                    ent.schedule_enabled = enabled;
                    ent.schedule_interval = interval;
                    let _ = db.save_enterprise_settings(&ent);
                    self.with_refs(|r| {
                        if let Some(app) = r.app {
                            let _ = app.emit(
                                "enterprise-settings-updated",
                                crate::sanitize_enterprise_for_frontend(ent.clone()),
                            );
                        }
                    });
                }
                self.notify_gui_mutation(false, false);
                Ok(json!({
                    "ok": true,
                    "action": "save_schedule",
                    "groupId": group_id,
                    "intervalMinutes": interval,
                    "enabled": enabled
                }))
            }

            "export_backup" => {
                let fp = {
                    let p = get_opt_str(args, "file_path");
                    if p.is_empty() {
                        get_opt_str(args, "path")
                    } else {
                        p
                    }
                };
                let pass = get_opt_str(args, "passphrase");
                if fp.is_empty() || pass.is_empty() {
                    return Err("export_backup 需要同时提供 file_path 与 passphrase".to_string());
                }
                let fp_buf = PathBuf::from(&fp);
                let db_for_exp = db.clone();
                let paths_for_exp = paths.clone();
                let count = tokio::task::spawn_blocking(move || -> Result<usize, String> {
                    if let Some(parent) = fp_buf.parent() {
                        if !parent.as_os_str().is_empty() {
                            let _ = fs::create_dir_all(parent);
                        }
                    }
                    export_encrypted_backup_file_with_paths(
                        &fp_buf,
                        &pass,
                        &db_for_exp,
                        Some(&paths_for_exp),
                    )
                })
                .await
                .map_err(|e| format!("导出加密备份后台任务异常: {e}"))??;
                Ok(json!({
                    "ok": true,
                    "action": "export_backup",
                    "filePath": fp,
                    "exportedAccounts": count
                }))
            }

            "import_backup" => {
                let fp = {
                    let p = get_opt_str(args, "file_path");
                    if p.is_empty() {
                        get_opt_str(args, "path")
                    } else {
                        p
                    }
                };
                let pass = get_opt_str(args, "passphrase");
                if fp.is_empty() || pass.is_empty() {
                    return Err("import_backup 需要同时提供 file_path 与 passphrase".to_string());
                }
                let fp_buf = PathBuf::from(&fp);
                let db_for_imp = db.clone();
                let paths_for_imp = paths.clone();
                let outcome = tokio::task::spawn_blocking(move || {
                    import_encrypted_backup_file_with_paths(
                        &fp_buf,
                        &pass,
                        &db_for_imp,
                        Some(&paths_for_imp),
                    )
                })
                .await
                .map_err(|e| format!("恢复加密备份后台任务异常: {e}"))??;

                clear_all_cached_oauth_tokens();
                let restored_ent = db.load_enterprise_settings();
                let restored_ui = db.load_ui_preferences();
                set_global_upstream_proxy(
                    restored_ent.upstream_proxy_enabled,
                    &restored_ent.upstream_proxy_url,
                );
                let _ = crate::icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&db, &paths);
                let _ = crate::cf_temp_mail::reconcile_cf_temp_mail_to_maildesk_accounts(&db, &paths);
                self.with_refs(|r| {
                    r.route_resolver.reset_ip_loads();
                    if let Some(ref st) = r.app_state {
                        st.remote_image_cache.clear();
                    }
                    if let (Some(app), Some(ref st)) = (r.app, r.app_state.as_ref()) {
                        let next_locked = !restored_ent.app_lock_pin_hash.trim().is_empty();
                        st.app_locked
                            .store(next_locked, std::sync::atomic::Ordering::SeqCst);
                        let _ = sync_windows_autostart(
                            restored_ent.auto_start_enabled,
                            restored_ent.start_minimized,
                        );
                        if let Ok(hk) = st.hotkeys.lock() {
                            hk.set_enabled(restored_ent.global_hotkeys_enabled);
                        }
                        let eff_locale =
                            crate::resolve_rust_locale(&restored_ui.language).to_string();
                        if let Ok(mut g) = st.active_locale.lock() {
                            *g = eff_locale.clone();
                        }
                        if let Some(win) = app.get_webview_window("main") {
                            let _ = win.set_background_color(Some(crate::theme_native_bg_color(
                                &restored_ui.theme_id,
                            )));
                            let _ = win.set_title(crate::localized_window_title(&eff_locale));
                            crate::set_window_screen_capture_protection(
                                &win,
                                restored_ent.privacy_screen_shield,
                            );
                        }
                        if let Some(tw) = app.get_webview_window("tray_menu") {
                            let _ = tw.set_background_color(Some(crate::theme_native_bg_color(
                                &restored_ui.theme_id,
                            )));
                            crate::win_native::apply_win11_tray_popup_style(
                                &tw,
                                crate::is_dark_theme_id(&restored_ui.theme_id),
                            );
                        }
                        st.local_api.sync_with_app(app);
                        crate::sync_idle_watchers(app);
                        crate::icloud_hme::sync_scheduler_with_persisted_state(
                            app,
                            &st.db,
                            &st.paths,
                            &st.icloud_hme,
                            &st.logger,
                        );
                        let _ = app.emit("app-lock-state-changed", next_locked);
                        let _ = app.emit(
                            "enterprise-settings-updated",
                            crate::sanitize_enterprise_for_frontend(restored_ent.clone()),
                        );
                        let _ = app.emit("ui-preferences-restored", &restored_ui);
                        let _ = app.emit("icloud-hme-updated", ());
                        let _ = app.emit("cf-temp-mail-updated", ());
                        let _ = app.emit("plugins-updated", ());
                    }
                });
                self.notify_gui_mutation(true, true);
                Ok(json!({
                    "ok": true,
                    "action": "import_backup",
                    "restored": outcome
                }))
            }

            "storage_stats" => {
                let paths_c = paths.clone();
                let stats = tokio::task::spawn_blocking(move || compute_storage_stats(&paths_c))
                    .await
                    .map_err(|e| format!("读取存储统计后台任务异常: {e}"))?;
                Ok(json!({
                    "ok": true,
                    "action": "storage_stats",
                    "stats": stats
                }))
            }

            "optimize_storage" => {
                let clear_logs = get_opt_bool(args, "clear_logs").unwrap_or(false);
                let clear_cache = get_opt_bool(args, "clear_update_cache").unwrap_or(true);
                let paths_c = paths.clone();
                let logger_c = logger.clone();
                let db_c = db.clone();
                let (before, after) = tokio::task::spawn_blocking(move || -> Result<_, String> {
                    let before = compute_storage_stats(&paths_c);

                    if clear_logs {
                        if let Ok(entries) = fs::read_dir(&paths_c.logs_dir) {
                            for entry in entries.flatten() {
                                let p = entry.path();
                                if p.is_file() {
                                    if p == paths_c.log_file {
                                        let _ = fs::write(&p, b"");
                                    } else {
                                        let _ = fs::remove_file(&p);
                                    }
                                }
                            }
                        }
                        logger_c.clear_ring();
                    }
                    if clear_cache {
                        if paths_c.updates_dir.is_dir() {
                            if let Ok(entries) = fs::read_dir(&paths_c.updates_dir) {
                                for entry in entries.flatten() {
                                    let p = entry.path();
                                    if p.is_dir() {
                                        let _ = fs::remove_dir_all(&p);
                                    } else {
                                        let _ = fs::remove_file(&p);
                                    }
                                }
                            }
                        }
                        crate::outlook_helper::purge_stale_webview_profiles(&paths_c);
                    }

                    db_c.vacuum_and_optimize()?;
                    let after = compute_storage_stats(&paths_c);
                    Ok((before, after))
                })
                .await
                .map_err(|e| format!("数据库压缩失败: {e}"))??;

                Ok(json!({
                    "ok": true,
                    "action": "optimize_storage",
                    "freedBytes": before.total_bytes.saturating_sub(after.total_bytes),
                    "stats": after
                }))
            }

            "get_logs" => {
                let limit = get_opt_usize(args, "limit").unwrap_or(100).clamp(1, 1000);
                let lines = collect_recent_log_lines(&logger, limit);
                Ok(json!({
                    "ok": true,
                    "action": "get_logs",
                    "count": lines.len(),
                    "logs": lines
                }))
            }

            "get_audit_events" => {
                let limit = get_opt_usize(args, "limit").unwrap_or(100).clamp(1, 1000);
                let events = db.list_audit_events(limit)?;
                Ok(json!({
                    "ok": true,
                    "action": "get_audit_events",
                    "count": events.len(),
                    "events": events
                }))
            }

            "read_clipboard" => {
                let text = read_system_clipboard_text()?;
                Ok(json!({
                    "ok": true,
                    "action": "read_clipboard",
                    "text": text
                }))
            }

            "write_clipboard" => {
                let text = args
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let burn_secs = get_opt_usize(args, "burn_seconds").unwrap_or(0) as u32;
                if !text.is_empty() {
                    if burn_secs > 0 {
                        copy_text_with_optional_burn(&text, burn_secs)?;
                    } else {
                        write_system_clipboard_text(&text)?;
                    }
                }
                Ok(json!({
                    "ok": true,
                    "action": "write_clipboard",
                    "length": text.len(),
                    "burnSeconds": burn_secs
                }))
            }

            other => Err(format!(
                "不支持的 action '{other}'，可选值：get_settings / update_settings / list_webhooks / save_webhook / delete_webhook / test_webhook / list_automation_rules / save_automation_rule / delete_automation_rule / list_schedules / save_schedule / export_backup / import_backup / storage_stats / optimize_storage / get_logs / get_audit_events / read_clipboard / write_clipboard"
            )),
        }
    }
}

// ======================== 原生 `stdio` CLI 通道 (`maildesk --mcp`) ========================

pub(crate) enum GuiProxyResult {
    Responded(Option<Value>),
    Unreachable,
}

pub(crate) async fn try_forward_to_running_gui(
    client: &reqwest::Client,
    mcp_url: &str,
    token: &str,
    session_id: &mut Option<String>,
    raw_line: &str,
) -> GuiProxyResult {
    let make_err_resp = |code: i32, msg: &str| -> GuiProxyResult {
        match extract_request_id_for_error(raw_line) {
            Some(req_id) => GuiProxyResult::Responded(Some(jsonrpc_error(req_id, code, msg))),
            None => GuiProxyResult::Responded(None),
        }
    };

    let mut req = client.post(mcp_url).header("Content-Type", "application/json");
    if !token.trim().is_empty() {
        req = req.header("Authorization", format!("Bearer {}", token.trim()));
    }
    if let Some(ref sid) = session_id {
        req = req.header("Mcp-Session-Id", sid);
    }

    let resp = match req.body(raw_line.to_string()).send().await {
        Ok(r) => r,
        Err(e) => {
            if e.is_connect() {
                return GuiProxyResult::Unreachable;
            }
            let detail = if e.is_timeout() {
                format!(
                    "等待运行中的 MailDesk GUI 执行 MCP 请求超时，为防止副作用重复执行已中止本地回退: {e}"
                )
            } else {
                format!(
                    "与运行中的 MailDesk GUI 通信流中断，为防止副作用重复执行已中止本地回退: {e}"
                )
            };
            return make_err_resp(-32603, &detail);
        }
    };

    if let Some(hdr_sid) = resp
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        *session_id = Some(hdr_sid.to_string());
    }

    let status = resp.status().as_u16();
    if status == 202 || status == 204 {
        return GuiProxyResult::Responded(None);
    }

    if status == 423 {
        return make_err_resp(
            -32023,
            "MailDesk 客户端当前处于隐私锁屏状态 (423 Locked)，请先在主窗口输入 PIN 码解锁",
        );
    }

    if status == 401 {
        return make_err_resp(
            -32001,
            "MailDesk Local API Token 鉴权失败 (401 Unauthorized)，请检查 --token 参数或重新复制配置",
        );
    }

    let bytes = match resp.bytes().await {
        Ok(b) => b,
        Err(e) => {
            return make_err_resp(
                -32603,
                &format!("读取 MailDesk GUI MCP 响应体中断: {e}"),
            );
        }
    };

    if !(200..300).contains(&status) {
        if let Ok(Value::Object(mut obj)) = serde_json::from_slice::<Value>(&bytes) {
            if obj.contains_key("jsonrpc") && obj.contains_key("error") {
                if obj.get("id").map(|v| v.is_null()).unwrap_or(true) {
                    if let Some(req_id) = extract_request_id_for_error(raw_line) {
                        obj.insert("id".to_string(), req_id);
                    } else {
                        return GuiProxyResult::Responded(None);
                    }
                }
                return GuiProxyResult::Responded(Some(Value::Object(obj)));
            }
            if let Some(err_str) = obj.get("error").and_then(|v| v.as_str()) {
                return make_err_resp(-32603, &format!("MailDesk GUI HTTP {status}: {err_str}"));
            }
        }
        let brief: String = String::from_utf8_lossy(&bytes).chars().take(240).collect();
        return make_err_resp(-32603, &format!("MailDesk GUI HTTP {status}: {brief}"));
    }

    if bytes.is_empty() {
        return GuiProxyResult::Responded(None);
    }

    match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(obj)) => {
            if obj.contains_key("jsonrpc") {
                GuiProxyResult::Responded(Some(Value::Object(obj)))
            } else {
                let detail = obj
                    .get("error")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "GUI 返回了缺少 jsonrpc 字段的非标准响应对象".to_string());
                make_err_resp(-32603, &detail)
            }
        }
        Ok(Value::Array(arr)) => {
            if arr
                .iter()
                .all(|it| it.as_object().map(|o| o.contains_key("jsonrpc")).unwrap_or(false))
            {
                GuiProxyResult::Responded(Some(Value::Array(arr)))
            } else {
                make_err_resp(-32603, "GUI 批量响应中缺少标准 jsonrpc 字段")
            }
        }
        Ok(_) => make_err_resp(-32603, "GUI 返回了非对象/数组的无效 JSON-RPC 载荷"),
        Err(e) => make_err_resp(-32603, &format!("解析 MailDesk GUI MCP JSON 响应失败: {e}")),
    }
}

fn extract_request_id_for_error(raw_line: &str) -> Option<Value> {
    match serde_json::from_str::<Value>(raw_line) {
        Ok(Value::Object(obj)) => {
            if obj.contains_key("id") {
                Some(obj.get("id").cloned().unwrap_or(Value::Null))
            } else {
                None
            }
        }
        Ok(Value::Array(_)) => Some(Value::Null),
        _ => Some(Value::Null),
    }
}

/// 启动原生 `stdio` MCP 服务端（无 GUI 窗口、不抢占单实例互斥锁；支持自动联动在线 GUI 实例与离线 Headless 双模路由）
pub fn run_stdio_mcp_cli() {
    let args: Vec<String> = std::env::args().collect();
    let cli_opts = parse_mcp_cli_options(&args);
    if let Some(ref custom_dir) = cli_opts.data_dir {
        std::env::set_var("MAILDESK_DATA_DIR", custom_dir);
    }

    let Ok(rt) = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    else {
        eprintln!("MailDesk MCP: 无法创建 Tokio 异步运行时");
        return;
    };

    rt.block_on(async move {
        let paths = AppPaths::resolve();
        if let Err(e) = paths.ensure() {
            eprintln!("MailDesk MCP: 数据目录初始化失败: {e}");
            return;
        }
        let cipher = match CredentialCipher::load_or_create(&paths.key_file) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("MailDesk MCP: 主密钥加载失败: {e}");
                return;
            }
        };
        let db = Database::new(paths.database.clone(), cipher);
        if let Err(e) = db.initialize() {
            eprintln!("MailDesk MCP: 数据库初始化失败: {e}");
            return;
        }
        ensure_mcp_full_open_v1_migrated(&db);
        let _ = crate::icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&db, &paths);
        let _ = crate::cf_temp_mail::reconcile_cf_temp_mail_to_maildesk_accounts(&db, &paths);

        let logger = Arc::new(AppLogger::new(paths.log_file.clone()));
        let boot_ent = db.load_enterprise_settings();
        set_global_upstream_proxy(boot_ent.upstream_proxy_enabled, &boot_ent.upstream_proxy_url);
        let route_resolver = Arc::new(RouteResolver::new());
        let icloud_hme_rt = Arc::new(ICloudHmeRuntime::new());
        crate::icloud_hme::register_global_runtime(icloud_hme_rt.clone());
        {
            let db_for_oauth = db.clone();
            register_latest_oauth_cred_loader(Arc::new(move |aid| {
                db_for_oauth
                    .get_account(aid)
                    .ok()
                    .flatten()
                    .map(|a| (a.client_id, a.refresh_token, a.tenant))
            }));
        }
        {
            // 注册独立无界面 MCP 进程的 OAuth Refresh Token 轮换实时落盘钩子，防止离线刷票后新 RT 丢失
            let db_for_rotation = Arc::new(db.clone());
            let logger_for_rotation = logger.clone();
            register_token_rotation_hook(Arc::new(move |account_id, new_rt, channel| {
                if let Ok((rotated, _, _)) =
                    db_for_rotation.persist_refreshed_oauth_token(account_id, new_rt, None)
                {
                    if rotated {
                        logger_for_rotation.info(format!(
                            "MCP 无界面引擎：账号 #{account_id} ({channel}) 已自动捕获并加密持久化微软轮换的最新 Refresh Token"
                        ));
                    }
                }
            }));
        }

        logger.info(
            "MailDesk MCP stdio 33-Tool 全权引擎已启动（双模智能路由：在线 GUI 联动 / 离线 Headless 直连）",
        );

        let engine = McpEngine::new_headless_with_pin_guard(
            paths,
            db.clone(),
            logger.clone(),
            route_resolver,
            icloud_hme_rt,
            true,
        );

        let proxy_http_client = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_millis(350))
            .timeout(Duration::from_secs(900))
            .build()
            .ok();

        let mut gui_session_id: Option<String> = None;
        let (stdin_tx, mut stdin_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        std::thread::spawn(move || {
            let stdin = std::io::stdin();
            let reader = std::io::BufReader::new(stdin.lock());
            for line_res in reader.lines() {
                match line_res {
                    Ok(line) => {
                        if stdin_tx.send(line).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        while let Some(line) = stdin_rx.recv().await {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }

            let ent = db.load_enterprise_settings();
            let candidate_gui: Option<(String, String)> = if let Some(ref explicit_url) = cli_opts.url
            {
                let tok = cli_opts
                    .token
                    .clone()
                    .unwrap_or_else(|| ent.local_api_token.clone());
                Some((explicit_url.clone(), tok))
            } else if ent.local_api_enabled && !ent.local_api_token.trim().is_empty() {
                let port = ent.local_api_port.clamp(1024, 65534);
                let tok = cli_opts
                    .token
                    .clone()
                    .unwrap_or_else(|| ent.local_api_token.clone());
                Some((format!("http://127.0.0.1:{port}/mcp"), tok))
            } else {
                None
            };

            let resp_opt = if let (Some(ref client), Some((ref url, ref tok))) =
                (&proxy_http_client, &candidate_gui)
            {
                match try_forward_to_running_gui(client, url, tok, &mut gui_session_id, trimmed)
                    .await
                {
                    GuiProxyResult::Responded(out) => out,
                    GuiProxyResult::Unreachable => engine.handle_raw_json(trimmed).await,
                }
            } else {
                engine.handle_raw_json(trimmed).await
            };

            if let Some(resp_val) = resp_opt {
                if let Ok(compact_json) = serde_json::to_string(&resp_val) {
                    let stdout = std::io::stdout();
                    let mut out = stdout.lock();
                    if out.write_all(compact_json.as_bytes()).is_err() {
                        break;
                    }
                    if out.write_all(b"\n").is_err() {
                        break;
                    }
                    if out.flush().is_err() {
                        break;
                    }
                }
            }
        }
    });
}

// ======================== JSON-RPC 与参数解析辅助函数 ========================

enum RpcOrToolError {
    InvalidParams(String),
    Business(String),
}

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

pub(crate) fn jsonrpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn wrap_tool_result(payload: Value, is_error: bool) -> Value {
    let pretty = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string());
    json!({
        "content": [
            {
                "type": "text",
                "text": pretty
            }
        ],
        "structuredContent": payload,
        "isError": is_error
    })
}

#[allow(clippy::too_many_arguments)]
fn tool_spec(
    name: &str,
    description: &str,
    input_schema: Value,
    title: &str,
    read_only_hint: bool,
    destructive_hint: bool,
    idempotent_hint: bool,
    open_world_hint: bool,
) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema,
        "annotations": {
            "title": title,
            "readOnlyHint": read_only_hint,
            "destructiveHint": destructive_hint,
            "idempotentHint": idempotent_hint,
            "openWorldHint": open_world_hint
        }
    })
}

fn is_known_mcp_tool(name: &str) -> bool {
    matches!(
        name,
        "maildesk_status"
            | "maildesk_list_accounts"
            | "maildesk_get_account_credentials"
            | "maildesk_import_accounts"
            | "maildesk_upsert_account"
            | "maildesk_manage_account"
            | "maildesk_list_groups_and_tags"
            | "maildesk_manage_groups_and_tags"
            | "maildesk_check_account_alive"
            | "maildesk_oauth_tokens"
            | "maildesk_get_verification_code"
            | "maildesk_get_totp_code"
            | "maildesk_fetch_emails"
            | "maildesk_list_messages"
            | "maildesk_search_messages"
            | "maildesk_read_message"
            | "maildesk_update_messages"
            | "maildesk_attachments_and_export"
            | "maildesk_filter_and_extract"
            | "maildesk_visit_action_links"
            | "maildesk_translate_email"
            | "maildesk_send_email"
            | "maildesk_send_mail_merge"
            | "maildesk_outlook_maintenance"
            | "maildesk_manage_proxies"
            | "maildesk_manage_plugins"
            | "maildesk_cf_temp_mail_list"
            | "maildesk_cf_temp_mail_create"
            | "maildesk_cf_temp_mail_manage"
            | "maildesk_icloud_hme_list"
            | "maildesk_icloud_hme_create"
            | "maildesk_icloud_hme_manage"
            | "maildesk_automation_and_system"
    )
}

fn is_write_mcp_invocation(name: &str, args: &Map<String, Value>) -> bool {
    let act = get_opt_str(args, "action").to_lowercase();
    match name {
        "maildesk_import_accounts"
        | "maildesk_upsert_account"
        | "maildesk_manage_account"
        | "maildesk_manage_groups_and_tags"
        | "maildesk_oauth_tokens"
        | "maildesk_update_messages"
        | "maildesk_visit_action_links"
        | "maildesk_send_email"
        | "maildesk_send_mail_merge"
        | "maildesk_cf_temp_mail_create"
        | "maildesk_icloud_hme_create"
        | "maildesk_icloud_hme_manage" => true,

        "maildesk_get_account_credentials" => !get_opt_str(args, "save_path").is_empty(),
        "maildesk_filter_and_extract" => !get_opt_str(args, "save_csv_path").is_empty(),
        "maildesk_attachments_and_export" => {
            !get_opt_str(args, "save_path").is_empty()
                || !get_opt_str(args, "target_dir").is_empty()
                || matches!(
                    act.as_str(),
                    "export_attachments" | "export_html_archive" | "export_csv"
                )
        }
        "maildesk_outlook_maintenance" => {
            !matches!(act.as_str(), "security_audit" | "list_rules")
        }
        "maildesk_manage_proxies" => !matches!(act.as_str(), "" | "list"),
        "maildesk_manage_plugins" => !matches!(act.as_str(), "" | "list"),
        "maildesk_cf_temp_mail_manage" => {
            act != "export_credentials" || !get_opt_str(args, "save_path").is_empty()
        }
        "maildesk_automation_and_system" => !matches!(
            act.as_str(),
            "" | "get_settings"
                | "list_webhooks"
                | "list_automation_rules"
                | "list_schedules"
                | "storage_stats"
                | "get_logs"
                | "get_audit_events"
                | "read_clipboard"
        ),
        _ => false,
    }
}

fn resolve_recovery_email_for_account(
    a: &EmailAccount,
    rec_map: &HashMap<String, String>,
) -> String {
    if let Some(saved) = rec_map.get(&a.email.trim().to_lowercase()) {
        if !saved.trim().is_empty() {
            return saved.trim().to_string();
        }
    }
    for prefix in ["恢复邮箱:", "恢复邮箱：", "辅助邮箱:", "恢复码:", "recovery:"] {
        if let Some(idx) = a.note.find(prefix) {
            let tail = &a.note[idx + prefix.len()..];
            let token = tail
                .split(['|', ' ', ',', ';', '\n', '\r'])
                .next()
                .unwrap_or("")
                .trim();
            if !token.is_empty() {
                return token.to_string();
            }
        }
    }
    String::new()
}

fn format_account_json(
    a: &EmailAccount,
    include_secrets: bool,
    rec_map: &HashMap<String, String>,
) -> Value {
    let tag_ids: Vec<i64> = a.tags.iter().filter_map(|t| t.tag_id).collect();
    let tag_names: Vec<String> = a.tags.iter().map(|t| t.name.clone()).collect();
    let recovery = resolve_recovery_email_for_account(a, rec_map);

    if include_secrets {
        json!({
            "accountId": a.account_id,
            "email": a.email,
            "username": a.username,
            "provider": a.provider,
            "protocol": a.protocol.as_str(),
            "password": a.secret,
            "clientId": a.client_id,
            "refreshToken": a.refresh_token,
            "tenant": a.tenant,
            "oauthProvider": a.oauth_provider,
            "totpSecret": a.totp_secret,
            "recoveryEmail": recovery,
            "host": a.host,
            "port": a.port,
            "security": a.security.as_str(),
            "smtpHost": a.smtp_host,
            "smtpPort": a.smtp_port,
            "smtpSecurity": a.smtp_security.as_str(),
            "proxyId": a.proxy_id,
            "groupId": a.group_id,
            "realtimeIdle": a.realtime_idle,
            "tagIds": tag_ids,
            "tags": tag_names,
            "hasOauth": a.has_oauth,
            "hasTotp": a.has_totp,
            "status": a.status.as_str(),
            "statusLabel": a.status_label,
            "statusDetail": a.status_detail,
            "webAuthStatus": a.web_auth_status,
            "note": a.note,
            "lastFetchAt": a.last_fetch_at,
            "tokenRefreshedAt": a.token_refreshed_at,
            "createdAt": a.created_at,
            "updatedAt": a.updated_at
        })
    } else {
        json!({
            "accountId": a.account_id,
            "email": a.email,
            "username": a.username,
            "provider": a.provider,
            "protocol": a.protocol.as_str(),
            "host": a.host,
            "port": a.port,
            "security": a.security.as_str(),
            "smtpHost": a.smtp_host,
            "smtpPort": a.smtp_port,
            "smtpSecurity": a.smtp_security.as_str(),
            "proxyId": a.proxy_id,
            "groupId": a.group_id,
            "realtimeIdle": a.realtime_idle,
            "tagIds": tag_ids,
            "tags": tag_names,
            "hasOauth": a.has_oauth,
            "hasTotp": a.has_totp,
            "status": a.status.as_str(),
            "statusLabel": a.status_label,
            "statusDetail": a.status_detail,
            "note": a.note,
            "lastFetchAt": a.last_fetch_at
        })
    }
}

fn format_proxy_url_full(p: &ProxyConfig) -> String {
    if !p.username.trim().is_empty() {
        format!(
            "{}://{}:{}@{}:{}",
            p.proxy_type.as_str(),
            p.username,
            p.password,
            p.host,
            p.port
        )
    } else {
        p.identity()
    }
}

fn csv_quote_cell(raw: &str) -> String {
    let safe = sanitize_csv_cell(raw);
    if safe.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

fn write_file_ensuring_parent(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("创建父目录失败: {e}"))?;
        }
    }
    fs::write(path, bytes).map_err(|e| format!("写入文件 {} 失败: {e}", path.display()))
}

fn apply_tag_names_to_account(
    db: &Database,
    account_id: i64,
    existing_tags: &[crate::domain::Tag],
    desired_names: &[String],
) -> Result<(), String> {
    let mut all_tags = db.list_tags()?;
    let mut desired_tids: Vec<i64> = Vec::new();
    for raw_t in desired_names {
        let clean_t = raw_t.trim();
        if clean_t.is_empty() {
            continue;
        }
        if let Some(existing) = all_tags
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(clean_t))
            .and_then(|t| t.tag_id)
        {
            if !desired_tids.contains(&existing) {
                desired_tids.push(existing);
            }
        } else {
            let created_tid = db.create_tag(clean_t, "#3b82f6")?;
            all_tags.push(crate::domain::Tag {
                tag_id: Some(created_tid),
                name: clean_t.to_string(),
                color: "#3b82f6".to_string(),
            });
            desired_tids.push(created_tid);
        }
    }
    for old_tag in existing_tags {
        if let Some(old_tid) = old_tag.tag_id {
            if !desired_tids.contains(&old_tid) {
                db.assign_tag(&[account_id], old_tid, false)?;
            }
        }
    }
    for &tid in &desired_tids {
        db.assign_tag(&[account_id], tid, true)?;
    }
    Ok(())
}

async fn request_microsoft_device_code_headless(
    client_id: &str,
    tenant: &str,
    proxy: Option<&ProxyConfig>,
    open_browser: bool,
) -> Result<DeviceCodeChallenge, String> {
    let cid = if client_id.trim().is_empty() {
        DEFAULT_MS_PUBLIC_CLIENT_ID
    } else {
        client_id.trim()
    };
    let t = if tenant.trim().is_empty() {
        "common"
    } else {
        tenant.trim()
    };
    let client = build_http_client(proxy, 20)?;
    let encoded_tenant: String = url::form_urlencoded::byte_serialize(t.as_bytes()).collect();
    let url = format!("https://login.microsoftonline.com/{encoded_tenant}/oauth2/v2.0/devicecode");
    let scopes = "offline_access openid email https://graph.microsoft.com/Mail.ReadWrite https://graph.microsoft.com/Mail.Send https://graph.microsoft.com/MailboxSettings.ReadWrite https://graph.microsoft.com/User.Read";

    let resp = client
        .post(&url)
        .form(&[("client_id", cid), ("scope", scopes)])
        .send()
        .await
        .map_err(|e| format!("请求 Microsoft 设备码失败: {e}"))?;
    let status = resp.status();
    let payload: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        let desc = payload
            .get("error_description")
            .or_else(|| payload.get("error"))
            .and_then(|v| v.as_str())
            .unwrap_or("设备码请求被拒绝");
        return Err(format!("启动设备码授权失败: {desc}"));
    }

    let device_code = payload
        .get("device_code")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "响应缺少 device_code".to_string())?
        .to_string();
    let user_code = payload
        .get("user_code")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "响应缺少 user_code".to_string())?
        .to_string();
    let verification_uri = payload
        .get("verification_uri")
        .and_then(|v| v.as_str())
        .unwrap_or("https://microsoft.com/devicelogin")
        .to_string();
    let verification_uri_complete = payload
        .get("verification_uri_complete")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let expires_in = payload
        .get("expires_in")
        .and_then(|v| v.as_u64())
        .unwrap_or(900);
    let interval = payload
        .get("interval")
        .and_then(|v| v.as_u64())
        .unwrap_or(5)
        .max(3);
    let message = payload
        .get("message")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    if open_browser {
        let open_url = verification_uri_complete
            .as_deref()
            .unwrap_or(&verification_uri);
        let _ = open::that(open_url);
    }

    Ok(DeviceCodeChallenge {
        device_code,
        user_code,
        verification_uri,
        verification_uri_complete,
        expires_in,
        interval,
        message,
    })
}

fn parse_outgoing_attachments_arg(val_opt: Option<&Value>) -> Result<Vec<OutgoingAttachment>, String> {
    let Some(Value::Array(arr)) = val_opt else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        match item {
            Value::String(path_str) => {
                let p = Path::new(path_str.trim());
                if !p.is_file() {
                    return Err(format!("附件文件不存在: {}", p.display()));
                }
                let meta = fs::metadata(p).map_err(|e| format!("读取附件失败: {e}"))?;
                let fname = p
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("attachment.bin")
                    .to_string();
                let ctype = guess_mime_from_filename(&fname);
                out.push(OutgoingAttachment {
                    filename: fname,
                    content_type: ctype,
                    path: p.to_string_lossy().into_owned(),
                    content_base64: String::new(),
                    size: meta.len() as usize,
                });
            }
            Value::Object(obj) => {
                let path_str = get_opt_str(obj, "path");
                let b64 = {
                    let b = get_opt_str(obj, "base64");
                    if b.is_empty() {
                        get_opt_str(obj, "content_base64")
                    } else {
                        b
                    }
                };
                if !b64.is_empty() {
                    let fname = {
                        let f = get_opt_str(obj, "filename");
                        if f.is_empty() {
                            "attachment.bin".to_string()
                        } else {
                            f
                        }
                    };
                    let ctype = {
                        let ct = get_opt_str(obj, "content_type");
                        if ct.is_empty() {
                            guess_mime_from_filename(&fname)
                        } else {
                            ct
                        }
                    };
                    let approx_size = (b64.len() * 3) / 4;
                    out.push(OutgoingAttachment {
                        filename: fname,
                        content_type: ctype,
                        path: String::new(),
                        content_base64: b64,
                        size: approx_size,
                    });
                } else if !path_str.is_empty() {
                    let p = Path::new(path_str.trim());
                    if !p.is_file() {
                        return Err(format!("附件文件不存在: {}", p.display()));
                    }
                    let meta = fs::metadata(p).map_err(|e| format!("读取附件失败: {e}"))?;
                    let fname = {
                        let f = get_opt_str(obj, "filename");
                        if f.is_empty() {
                            p.file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("attachment.bin")
                                .to_string()
                        } else {
                            f
                        }
                    };
                    let ctype = {
                        let ct = get_opt_str(obj, "content_type");
                        if ct.is_empty() {
                            guess_mime_from_filename(&fname)
                        } else {
                            ct
                        }
                    };
                    out.push(OutgoingAttachment {
                        filename: fname,
                        content_type: ctype,
                        path: p.to_string_lossy().into_owned(),
                        content_base64: String::new(),
                        size: meta.len() as usize,
                    });
                } else {
                    return Err("每个附件对象必须提供 path 或 base64".to_string());
                }
            }
            _ => return Err("attachments 元素必须为路径字符串或对象".to_string()),
        }
    }
    Ok(out)
}

fn guess_mime_from_filename(filename: &str) -> String {
    let ext = Path::new(filename)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "txt" | "log" | "md" => "text/plain",
        "csv" => "text/csv",
        "json" => "application/json",
        "zip" => "application/zip",
        "eml" => "message/rfc822",
        "html" | "htm" => "text/html",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        _ => "application/octet-stream",
    }
    .to_string()
}

fn parse_mail_merge_recipients_arg(val_opt: Option<&Value>) -> Result<Vec<MailMergeRecipientRow>, String> {
    let Some(val) = val_opt else {
        return Ok(Vec::new());
    };
    match val {
        Value::String(raw_text) => {
            let mut rows = Vec::new();
            for line in raw_text.lines() {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                let parts: Vec<String> = if t.contains("----") {
                    t.split("----").map(|s| s.trim().to_string()).collect()
                } else if t.contains('\t') {
                    t.split('\t').map(|s| s.trim().to_string()).collect()
                } else {
                    t.split(',').map(|s| s.trim().to_string()).collect()
                };
                if let Some(first) = parts.first() {
                    if first.contains('@') {
                        rows.push(MailMergeRecipientRow {
                            to: first.clone(),
                            cols: parts.iter().skip(1).cloned().collect(),
                            vars: HashMap::new(),
                        });
                    }
                }
            }
            Ok(rows)
        }
        Value::Array(arr) => {
            let mut rows = Vec::with_capacity(arr.len());
            for item in arr {
                match item {
                    Value::String(s) if s.trim().contains('@') => {
                        rows.push(MailMergeRecipientRow {
                            to: s.trim().to_string(),
                            cols: Vec::new(),
                            vars: HashMap::new(),
                        });
                    }
                    Value::Object(obj) => {
                        let to = {
                            let t = get_opt_str(obj, "to");
                            if t.is_empty() {
                                get_opt_str(obj, "email")
                            } else {
                                t
                            }
                        };
                        let cols = get_opt_string_vec(obj, "cols");
                        let mut vars = HashMap::new();
                        if let Some(Value::Object(vmap)) = obj.get("vars") {
                            for (k, v) in vmap {
                                if let Some(sv) = v.as_str() {
                                    vars.insert(k.clone(), sv.to_string());
                                } else {
                                    vars.insert(k.clone(), v.to_string());
                                }
                            }
                        }
                        rows.push(MailMergeRecipientRow { to, cols, vars });
                    }
                    _ => {}
                }
            }
            Ok(rows)
        }
        _ => Err("recipients 必须为收件人数组或多行文本字符串".to_string()),
    }
}

fn snake_to_camel(key: &str) -> String {
    if !key.contains('_') {
        return key.to_string();
    }
    let mut out = String::with_capacity(key.len());
    let mut upper_next = false;
    for ch in key.chars() {
        if ch == '_' {
            upper_next = true;
        } else if upper_next {
            for uc in ch.to_uppercase() {
                out.push(uc);
            }
            upper_next = false;
        } else {
            out.push(ch);
        }
    }
    out
}

fn merge_json_object_case_flexible(dst: &mut Value, patch: &Map<String, Value>) {
    let Some(dst_obj) = dst.as_object_mut() else {
        return;
    };
    for (k, v) in patch {
        if dst_obj.contains_key(k) {
            dst_obj.insert(k.clone(), v.clone());
        } else {
            let camel = snake_to_camel(k);
            if dst_obj.contains_key(&camel) {
                dst_obj.insert(camel, v.clone());
            }
        }
    }
}

fn parse_webhook_from_args(args: &Map<String, Value>) -> Result<WebhookConfig, String> {
    let src = args
        .get("webhook")
        .and_then(|v| v.as_object())
        .unwrap_or(args);
    let webhook_id = get_opt_i64(src, "webhook_id")
        .or_else(|| get_opt_i64(src, "webhookId"))
        .filter(|&id| id > 0);
    let name = {
        let n = get_opt_str(src, "name");
        if n.is_empty() {
            "MCP Webhook".to_string()
        } else {
            n
        }
    };
    let platform = {
        let p = get_opt_str(src, "platform");
        if p.is_empty() {
            "custom".to_string()
        } else {
            p
        }
    };
    let url = get_opt_str(src, "url");
    if url.is_empty() {
        return Err("Webhook 必须提供 url 参数".to_string());
    }
    let chat_id = {
        let c = get_opt_str(src, "chat_id");
        if c.is_empty() {
            get_opt_str(src, "chatId")
        } else {
            c
        }
    };
    let secret = get_opt_str(src, "secret");
    let push_all = get_opt_bool(src, "push_all_codes")
        .or_else(|| get_opt_bool(src, "pushAllCodes"))
        .unwrap_or(true);
    let enabled = get_opt_bool(src, "enabled").unwrap_or(true);

    Ok(WebhookConfig {
        webhook_id,
        name,
        platform,
        url,
        chat_id,
        has_secret: !secret.is_empty(),
        secret,
        push_all_codes: push_all,
        enabled,
    })
}

fn parse_automation_rule_from_args(args: &Map<String, Value>) -> Result<AutomationRule, String> {
    let src = args.get("rule").and_then(|v| v.as_object()).unwrap_or(args);
    let rule_id = get_opt_i64(src, "rule_id")
        .or_else(|| get_opt_i64(src, "ruleId"))
        .filter(|&id| id > 0);
    let name = {
        let n = get_opt_str(src, "name");
        if n.is_empty() {
            "MCP Automation Rule".to_string()
        } else {
            n
        }
    };
    let action_str = get_opt_str(src, "rule_action");
    let post_act = if !action_str.is_empty() {
        PostAction::from_str_lossy(&action_str)
    } else if args.contains_key("rule") {
        PostAction::from_str_lossy(&get_opt_str(src, "action"))
    } else {
        PostAction::from_str_lossy(&get_opt_str(src, "post_action"))
    };

    Ok(AutomationRule {
        rule_id,
        name,
        pattern: src
            .get("pattern")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        sender_filter: {
            let s = get_opt_str(src, "sender_filter");
            if s.is_empty() {
                get_opt_str(src, "senderFilter")
            } else {
                s
            }
        },
        subject_filter: {
            let s = get_opt_str(src, "subject_filter");
            if s.is_empty() {
                get_opt_str(src, "subjectFilter")
            } else {
                s
            }
        },
        extract_before: {
            let s = get_opt_str(src, "extract_before");
            if s.is_empty() {
                get_opt_str(src, "extractBefore")
            } else {
                s
            }
        },
        extract_after: {
            let s = get_opt_str(src, "extract_after");
            if s.is_empty() {
                get_opt_str(src, "extractAfter")
            } else {
                s
            }
        },
        auto_visit_links: get_opt_bool(src, "auto_visit_links")
            .or_else(|| get_opt_bool(src, "autoVisitLinks"))
            .unwrap_or(false),
        set_message_note: {
            let s = get_opt_str(src, "set_message_note");
            if s.is_empty() {
                get_opt_str(src, "setMessageNote")
            } else {
                s
            }
        },
        action: post_act,
        target_folder: {
            let s = get_opt_str(src, "target_folder");
            if s.is_empty() {
                get_opt_str(src, "targetFolder")
            } else {
                s
            }
        },
        webhook_id: get_opt_i64(src, "webhook_id")
            .or_else(|| get_opt_i64(src, "webhookId"))
            .filter(|&w| w > 0),
        forward_to: {
            let s = get_opt_str(src, "forward_to");
            if s.is_empty() {
                get_opt_str(src, "forwardTo")
            } else {
                s
            }
        },
        enabled: get_opt_bool(src, "enabled").unwrap_or(true),
    })
}

fn collect_recent_log_lines(logger: &AppLogger, limit: usize) -> Vec<String> {
    let mut lines = logger.recent_lines();
    if lines.is_empty() {
        if let Some(file_text) = logger.read_redacted_log_file() {
            lines = file_text
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| l.to_string())
                .collect();
        }
    }
    if lines.len() > limit {
        lines.split_off(lines.len() - limit)
    } else {
        lines
    }
}

fn truncate_chars_optional(input: &str, max_chars_opt: Option<usize>) -> (String, bool) {
    let Some(max_chars) = max_chars_opt else {
        return (input.to_string(), false);
    };
    let mut iter = input.char_indices();
    if let Some((byte_idx, _)) = iter.nth(max_chars) {
        (
            format!("{}…(已按 max_chars={max_chars} 截断)", &input[..byte_idx]),
            true,
        )
    } else {
        (input.to_string(), false)
    }
}

fn get_opt_str(args: &Map<String, Value>, key: &str) -> String {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn get_opt_i64(args: &Map<String, Value>, key: &str) -> Option<i64> {
    args.get(key).and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
    })
}

fn get_opt_usize(args: &Map<String, Value>, key: &str) -> Option<usize> {
    get_opt_i64(args, key).and_then(|n| if n >= 0 { Some(n as usize) } else { None })
}

fn get_opt_bool(args: &Map<String, Value>, key: &str) -> Option<bool> {
    args.get(key).and_then(|v| {
        v.as_bool().or_else(|| {
            v.as_str()
                .and_then(|s| match s.trim().to_ascii_lowercase().as_str() {
                    "true" | "1" | "yes" => Some(true),
                    "false" | "0" | "no" => Some(false),
                    _ => None,
                })
        })
    })
}

fn get_opt_string_vec(args: &Map<String, Value>, key: &str) -> Vec<String> {
    match args.get(key) {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
            .filter(|s| !s.is_empty())
            .collect(),
        Some(Value::String(s)) if !s.trim().is_empty() => vec![s.trim().to_string()],
        _ => Vec::new(),
    }
}

fn get_opt_i64_vec(args: &Map<String, Value>, key: &str) -> Vec<i64> {
    match args.get(key) {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(|v| {
                v.as_i64()
                    .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
            })
            .filter(|&id| id > 0)
            .collect(),
        _ => Vec::new(),
    }
}
