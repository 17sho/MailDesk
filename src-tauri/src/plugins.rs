use crate::config::{AppLogger, AppPaths};
use crate::db::Database;
use crate::domain::{EmailAccount, ParsedMailMessage, ProxyConfig, WebhookConfig};
use crate::enterprise::{
    push_formatted_webhook, verify_host_resolves_public, WebhookPushMessage,
};
use crate::mail_parser::{extract_action_links, extract_matches, validate_custom_regex};
use crate::net_proxy::build_http_client;
use chrono::Utc;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use url::Url;
use uuid::Uuid;

const PLUGIN_STATE_SETTING_KEY: &str = "plugin_manager_state_v1";
const MAX_PLUGIN_SCRIPT_BYTES: usize = 2 * 1024 * 1024;
const MAX_PLUGIN_ZIP_TOTAL_BYTES: usize = 4 * 1024 * 1024;
const MAX_REMOTE_REGISTRY_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSelectOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSettingField {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub description: String,
    /// "text" | "password" | "number" | "boolean" | "select"
    pub field_type: String,
    #[serde(default)]
    pub default_value: Value,
    #[serde(default)]
    pub placeholder: String,
    #[serde(default)]
    pub options: Vec<PluginSelectOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginExtractorRule {
    #[serde(default)]
    pub sender_contains: Vec<String>,
    #[serde(default)]
    pub subject_contains: Vec<String>,
    #[serde(default)]
    pub code_patterns: Vec<String>,
    #[serde(default)]
    pub link_patterns: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginAutomationSpec {
    /// "telegram_bot" | "im_webhook" | "local_ledger"
    pub mode: String,
    #[serde(default = "default_true")]
    pub only_with_code: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default = "default_author")]
    pub author: String,
    #[serde(default)]
    pub description: String,
    /// "extractor" | "automation" | "reader_action" | "batch_tool"
    pub category: String,
    #[serde(default = "default_icon")]
    pub icon: String,
    #[serde(default = "default_accent")]
    pub accent_color: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub featured: bool,
    #[serde(default)]
    pub downloads_hint: usize,
    #[serde(default)]
    pub settings_schema: Vec<PluginSettingField>,
    #[serde(default)]
    pub extractor_rules: Vec<PluginExtractorRule>,
    #[serde(default)]
    pub automation_spec: Option<PluginAutomationSpec>,
    #[serde(default)]
    pub entry: String,
    #[serde(default)]
    pub script_code: String,
    #[serde(default)]
    pub homepage: String,
}

fn default_author() -> String {
    "社区开发者".to_string()
}

fn default_icon() -> String {
    "puzzle".to_string()
}

fn default_accent() -> String {
    "#2563eb".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPluginRecord {
    pub id: String,
    pub enabled: bool,
    /// "official" | "remote" | "local"
    pub source: String,
    pub source_label: String,
    pub installed_at: String,
    #[serde(default)]
    pub settings: HashMap<String, Value>,
    #[serde(default)]
    pub run_count: u64,
    #[serde(default)]
    pub last_run_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginRegistrySource {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub last_synced_at: Option<String>,
    #[serde(default)]
    pub plugin_count: usize,
    #[serde(default)]
    pub last_error: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedPluginManagerState {
    #[serde(default)]
    installed: HashMap<String, InstalledPluginRecord>,
    #[serde(default)]
    registries: Vec<PluginRegistrySource>,
    #[serde(default)]
    remote_catalog_cache: HashMap<String, Vec<PluginManifest>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPluginView {
    pub manifest: PluginManifest,
    pub enabled: bool,
    pub source: String,
    pub source_label: String,
    pub installed_at: String,
    pub settings: HashMap<String, Value>,
    pub has_update: bool,
    pub latest_version: String,
    pub install_dir: String,
    pub run_count: u64,
    pub last_run_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketplacePluginItem {
    pub manifest: PluginManifest,
    pub source: String,
    pub source_label: String,
    pub installed: bool,
    pub installed_version: String,
    pub enabled: bool,
    pub has_update: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginWorkspaceSnapshot {
    pub installed: Vec<InstalledPluginView>,
    pub marketplace: Vec<MarketplacePluginItem>,
    pub registries: Vec<PluginRegistrySource>,
    pub plugins_dir: String,
    pub exports_dir: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoteRegistryDocument {
    #[serde(default)]
    name: String,
    #[serde(default)]
    plugins: Vec<PluginManifest>,
}

pub fn validate_plugin_id(id: &str) -> Result<String, String> {
    let clean = id.trim().to_ascii_lowercase();
    if clean.len() < 3 || clean.len() > 64 {
        return Err("插件 ID 长度需在 3 到 64 个字符之间（仅限小写字母、数字、点、横线与下划线）".to_string());
    }
    if clean.contains("..") || clean.starts_with('.') || clean.ends_with('.') {
        return Err("插件 ID 格式非法（禁止包含连续点号）".to_string());
    }
    let ok = clean.chars().enumerate().all(|(idx, c)| {
        if idx == 0 {
            c.is_ascii_lowercase() || c.is_ascii_digit()
        } else {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_')
        }
    });
    if !ok {
        return Err(format!("插件 ID '{id}' 包含非法字符，仅允许 a-z、0-9、.、-、_"));
    }
    Ok(clean)
}

pub fn validate_plugin_manifest(manifest: &mut PluginManifest) -> Result<(), String> {
    manifest.id = validate_plugin_id(&manifest.id)?;
    manifest.name = manifest.name.trim().to_string();
    if manifest.name.is_empty() || manifest.name.chars().count() > 80 {
        return Err("插件名称不能为空且不超过 80 个字符".to_string());
    }
    manifest.version = manifest.version.trim().to_string();
    if manifest.version.is_empty() || manifest.version.len() > 32 {
        manifest.version = "1.0.0".to_string();
    }
    if !matches!(
        manifest.category.as_str(),
        "extractor" | "automation" | "reader_action" | "batch_tool"
    ) {
        return Err(format!(
            "不支持的插件类型 '{}'（可选：extractor / automation / reader_action / batch_tool）",
            manifest.category
        ));
    }
    for rule in &manifest.extractor_rules {
        for pat in &rule.code_patterns {
            validate_custom_regex(pat)?;
        }
        for pat in &rule.link_patterns {
            validate_custom_regex(pat)?;
        }
    }
    if manifest.script_code.len() > MAX_PLUGIN_SCRIPT_BYTES {
        return Err("插件脚本体积超过 2 MiB 安全上限".to_string());
    }
    Ok(())
}

fn compare_semver_greater(candidate: &str, current: &str) -> bool {
    let parse_parts = |v: &str| -> Vec<u64> {
        v.trim()
            .trim_start_matches(['v', 'V'])
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .take(4)
            .map(|s| s.parse::<u64>().unwrap_or(0))
            .collect()
    };
    let a = parse_parts(candidate);
    let b = parse_parts(current);
    let len = a.len().max(b.len());
    for i in 0..len {
        let av = a.get(i).copied().unwrap_or(0);
        let bv = b.get(i).copied().unwrap_or(0);
        if av != bv {
            return av > bv;
        }
    }
    false
}

fn merge_default_settings(
    schema: &[PluginSettingField],
    existing: &HashMap<String, Value>,
) -> HashMap<String, Value> {
    let mut out = existing.clone();
    for field in schema {
        if !out.contains_key(&field.key) && !field.default_value.is_null() {
            out.insert(field.key.clone(), field.default_value.clone());
        }
    }
    out
}

fn load_state(db: &Database) -> PersistedPluginManagerState {
    db.get_setting::<PersistedPluginManagerState>(PLUGIN_STATE_SETTING_KEY)
        .ok()
        .flatten()
        .unwrap_or_default()
}

fn save_state(db: &Database, st: &PersistedPluginManagerState) -> Result<(), String> {
    db.set_setting(PLUGIN_STATE_SETTING_KEY, st)
}

pub fn is_plugin_installed_and_enabled(db: &Database, plugin_id: &str) -> bool {
    let st = load_state(db);
    st.installed
        .get(plugin_id)
        .map(|r| r.enabled)
        .unwrap_or(false)
}

fn read_manifest_from_dir(dir: &Path) -> Result<PluginManifest, String> {
    let manifest_path = dir.join("manifest.json");
    let raw = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("读取插件清单 {} 失败: {e}", manifest_path.display()))?;
    let mut manifest: PluginManifest =
        serde_json::from_str(&raw).map_err(|e| format!("解析 manifest.json 失败: {e}"))?;

    let entry_rel = if !manifest.entry.trim().is_empty() {
        manifest.entry.trim().to_string()
    } else {
        "main.js".to_string()
    };
    if !entry_rel.contains("..") && !entry_rel.contains('/') && !entry_rel.contains('\\') {
        let js_path = dir.join(&entry_rel);
        if js_path.is_file() {
            if let Ok(code) = fs::read_to_string(&js_path) {
                if code.len() <= MAX_PLUGIN_SCRIPT_BYTES {
                    manifest.script_code = code;
                    manifest.entry = entry_rel;
                }
            }
        }
    }
    validate_plugin_manifest(&mut manifest)?;
    Ok(manifest)
}

fn write_manifest_and_script_to_dir(
    plugins_dir: &Path,
    manifest: &PluginManifest,
) -> Result<PathBuf, String> {
    let mut clean_manifest = manifest.clone();
    validate_plugin_manifest(&mut clean_manifest)?;
    let target_dir = plugins_dir.join(&clean_manifest.id);
    fs::create_dir_all(&target_dir)
        .map_err(|e| format!("创建插件目录 {} 失败: {e}", target_dir.display()))?;

    let script = clean_manifest.script_code.clone();
    if !script.trim().is_empty() {
        clean_manifest.entry = "main.js".to_string();
        fs::write(target_dir.join("main.js"), script.as_bytes())
            .map_err(|e| format!("写入插件脚本 main.js 失败: {e}"))?;
    }
    // 落盘的 manifest.json 保持清爽，避免重复双存大段脚本
    let mut disk_manifest = clean_manifest.clone();
    if !script.trim().is_empty() {
        disk_manifest.script_code.clear();
    }
    let pretty = serde_json::to_string_pretty(&disk_manifest)
        .map_err(|e| format!("序列化 manifest.json 失败: {e}"))?;
    fs::write(target_dir.join("manifest.json"), pretty.as_bytes())
        .map_err(|e| format!("写入 manifest.json 失败: {e}"))?;
    Ok(target_dir)
}

// ======================== 内置官方精选插件市场目录（13 款真实可用插件） ========================

pub fn builtin_official_marketplace() -> Vec<PluginManifest> {
    vec![
        // 0. 旗舰工作台：iCloud 隐藏邮件别名 (Hide My Email) 管理器
        PluginManifest {
            id: "official.icloud-hme-suite".to_string(),
            name: "iCloud 隐藏邮件别名 (Hide My Email) 工作台".to_string(),
            version: "1.5.0".to_string(),
            author: "17sho · MailDesk 官方团队".to_string(),
            description: "原生内置 icloud-hme-full 全套能力：免 Python / 免扩展应用内弹窗登录 iCloud 自动抓包与一键续期（DPAPI 加密保存）、全球区与中国区多账号管理、单个/跨号批量创建 @icloud.com 隐私别名、后台定时产号调度器，并与 MailDesk 收件箱和验证码提取无缝联动。".to_string(),
            category: "batch_tool".to_string(),
            icon: "cloud".to_string(),
            accent_color: "#0284c7".to_string(),
            tags: vec![
                "iCloud+".to_string(),
                "隐藏邮件别名".to_string(),
                "一键弹窗续期".to_string(),
                "批量产号".to_string(),
            ],
            permissions: vec![
                "accounts:read".to_string(),
                "mail:read".to_string(),
                "network:icloud".to_string(),
                "clipboard:write".to_string(),
            ],
            featured: true,
            downloads_hint: 32600,
            settings_schema: vec![
                PluginSettingField {
                    key: "defaultHost".to_string(),
                    label: "默认 iCloud 服务区域".to_string(),
                    description: "新建登录窗口时的默认区域（登录时若发生跨区跳转也会自动识别）".to_string(),
                    field_type: "select".to_string(),
                    default_value: json!("icloud.com"),
                    placeholder: String::new(),
                    options: vec![
                        PluginSelectOption {
                            value: "icloud.com".to_string(),
                            label: "iCloud 全球区 (icloud.com)".to_string(),
                        },
                        PluginSelectOption {
                            value: "icloud.com.cn".to_string(),
                            label: "iCloud 中国区 · 云上贵州 (icloud.com.cn)".to_string(),
                        },
                    ],
                },
                PluginSettingField {
                    key: "defaultBatchCount".to_string(),
                    label: "默认单次批量创建数量".to_string(),
                    description: "打开批量创建面板时的默认每号创建个数（Apple 限制每号每小时约 5 个）".to_string(),
                    field_type: "number".to_string(),
                    default_value: json!(3),
                    placeholder: "3".to_string(),
                    options: Vec::new(),
                },
            ],
            extractor_rules: Vec::new(),
            automation_spec: None,
            entry: String::new(),
            script_code: String::new(),
            homepage: "https://github.com/17sho/icloud-hme-full".to_string(),
        },
        // 1. Steam 令牌与交易确认增强提取
        PluginManifest {
            id: "official.steam-guard-pro".to_string(),
            name: "Steam 令牌与市场确认增强包".to_string(),
            version: "1.2.0".to_string(),
            author: "MailDesk 官方团队".to_string(),
            description: "精准提取 Steam Guard 5 位字母数字混合登录令牌（如 R7K9M，常规纯数字提取容易漏抓）以及市场交易、改密与手机令牌解绑确认链接。".to_string(),
            category: "extractor".to_string(),
            icon: "gamepad".to_string(),
            accent_color: "#2563eb".to_string(),
            tags: vec!["Steam".to_string(), "5位混合码".to_string(), "游戏接码".to_string()],
            permissions: vec!["mail:read".to_string(), "mail:extract".to_string()],
            featured: true,
            downloads_hint: 18420,
            settings_schema: vec![PluginSettingField {
                key: "includeTradeLinks".to_string(),
                label: "同时提取交易与改密确认链接".to_string(),
                description: "自动识别 store.steampowered.com / steamcommunity.com 的确认动作链接".to_string(),
                field_type: "boolean".to_string(),
                default_value: json!(true),
                placeholder: String::new(),
                options: Vec::new(),
            }],
            extractor_rules: vec![PluginExtractorRule {
                sender_contains: vec!["steampowered.com".to_string(), "steamcommunity.com".to_string()],
                subject_contains: vec![
                    "Steam".to_string(),
                    "访问码".to_string(),
                    "Access".to_string(),
                    "Guard".to_string(),
                ],
                code_patterns: vec![
                    r"(?i)(?:Steam Guard|验证码|访问码|code(?:\s+is)?|login code)[^\n\rA-Z0-9]{0,36}\b([B-DF-HJ-NP-TV-Z2-9]{5})\b".to_string(),
                    r"(?m)^\s*([B-DF-HJ-NP-TV-Z2-9]{5})\s*$".to_string(),
                ],
                link_patterns: vec![
                    r#"https://(?:store\.steampowered\.com|steamcommunity\.com|help\.steampowered\.com)/(?:account|phone|tradeoffer|conf)[^\s"'<>]+"#.to_string(),
                ],
            }],
            automation_spec: None,
            entry: String::new(),
            script_code: String::new(),
            homepage: "https://github.com/17sho/MailDesk".to_string(),
        },
        // 2. AI 平台全系接码增强包
        PluginManifest {
            id: "official.ai-suite-otp".to_string(),
            name: "AI 平台全系接码包 (OpenAI / Claude / Cursor)".to_string(),
            version: "1.3.0".to_string(),
            author: "MailDesk 官方团队".to_string(),
            description: "针对 ChatGPT / OpenAI、Anthropic Claude 魔法登录链接、Cursor、Perplexity、Midjourney 与 HuggingFace 的验证码和一键登录链接深度定制。".to_string(),
            category: "extractor".to_string(),
            icon: "sparkles".to_string(),
            accent_color: "#10b981".to_string(),
            tags: vec!["OpenAI".to_string(), "Claude".to_string(), "Cursor".to_string(), "魔法链接".to_string()],
            permissions: vec!["mail:read".to_string(), "mail:extract".to_string()],
            featured: true,
            downloads_hint: 24690,
            settings_schema: Vec::new(),
            extractor_rules: vec![PluginExtractorRule {
                sender_contains: vec![
                    "openai.com".to_string(),
                    "anthropic.com".to_string(),
                    "claude.ai".to_string(),
                    "cursor.sh".to_string(),
                    "cursor.com".to_string(),
                    "perplexity.ai".to_string(),
                    "huggingface.co".to_string(),
                ],
                subject_contains: Vec::new(),
                code_patterns: vec![
                    r"(?i)(?:code|验证码|認証コード)[^\d]{0,30}\b(\d{6})\b".to_string(),
                    r"\b(\d{3}-\d{3})\b".to_string(),
                ],
                link_patterns: vec![
                    r#"https://(?:auth0?\.openai\.com|chatgpt\.com|claude\.ai|authenticator\.cursor\.sh|www\.cursor\.com)/[^\s"'<>]+"#.to_string(),
                ],
            }],
            automation_spec: None,
            entry: String::new(),
            script_code: String::new(),
            homepage: "https://github.com/17sho/MailDesk".to_string(),
        },
        // 3. 开发者与云厂商接码包
        PluginManifest {
            id: "official.dev-cloud-otp".to_string(),
            name: "开发者与云厂商接码包 (GitHub / AWS / Cloudflare)".to_string(),
            version: "1.1.0".to_string(),
            author: "MailDesk 官方团队".to_string(),
            description: "支持 GitHub 8 位设备授权码 (XXXX-XXXX) 与 Sudo 验证码、GitLab、Cloudflare 令牌、Vercel 登录链接及 AWS 根账号验证码提取。".to_string(),
            category: "extractor".to_string(),
            icon: "cloud".to_string(),
            accent_color: "#6366f1".to_string(),
            tags: vec!["GitHub".to_string(), "Cloudflare".to_string(), "AWS".to_string(), "Vercel".to_string()],
            permissions: vec!["mail:read".to_string(), "mail:extract".to_string()],
            featured: true,
            downloads_hint: 13950,
            settings_schema: Vec::new(),
            extractor_rules: vec![PluginExtractorRule {
                sender_contains: vec![
                    "github.com".to_string(),
                    "gitlab.com".to_string(),
                    "cloudflare.com".to_string(),
                    "vercel.com".to_string(),
                    "amazonaws.com".to_string(),
                    "aws.amazon.com".to_string(),
                ],
                subject_contains: Vec::new(),
                code_patterns: vec![
                    r"(?i)(?:verification code|device code|sudo|验证码)[^\n\rA-Z0-9]{0,36}\b([A-Z0-9]{4}-[A-Z0-9]{4})\b".to_string(),
                    r"(?i)(?:verification code|authentication code|验证码)[^\d]{0,36}\b(\d{6,8})\b".to_string(),
                ],
                link_patterns: vec![
                    r#"https://(?:github\.com/login/device|vercel\.com/api/registration/confirm|dash\.cloudflare\.com)[^\s"'<>]+"#.to_string(),
                ],
            }],
            automation_spec: None,
            entry: String::new(),
            script_code: String::new(),
            homepage: "https://github.com/17sho/MailDesk".to_string(),
        },
        // 4. 海外社媒与游戏接码包
        PluginManifest {
            id: "official.social-global-otp".to_string(),
            name: "海外社媒与账号接码包 (Discord / TikTok / X / Apple)".to_string(),
            version: "1.1.2".to_string(),
            author: "MailDesk 官方团队".to_string(),
            description: "针对 Discord 邮箱确认与异地登录链接、TikTok / X (Twitter) 登录验证码、Apple ID 双重认证码及 Epic Games 激活码专项调优。".to_string(),
            category: "extractor".to_string(),
            icon: "globe".to_string(),
            accent_color: "#8b5cf6".to_string(),
            tags: vec!["Discord".to_string(), "TikTok".to_string(), "X".to_string(), "Apple".to_string()],
            permissions: vec!["mail:read".to_string(), "mail:extract".to_string()],
            featured: false,
            downloads_hint: 16210,
            settings_schema: Vec::new(),
            extractor_rules: vec![PluginExtractorRule {
                sender_contains: vec![
                    "discord.com".to_string(),
                    "discordapp.com".to_string(),
                    "tiktok.com".to_string(),
                    "x.com".to_string(),
                    "twitter.com".to_string(),
                    "apple.com".to_string(),
                    "epicgames.com".to_string(),
                ],
                subject_contains: Vec::new(),
                code_patterns: vec![
                    r"(?i)(?:verification code|confirmation code|验证码|代碼)[^\d]{0,36}\b(\d{6})\b".to_string(),
                ],
                link_patterns: vec![
                    r#"https://(?:click\.discord\.com/ls/click|discord\.com/verify)[^\s"'<>]+"#.to_string(),
                ],
            }],
            automation_spec: None,
            entry: String::new(),
            script_code: String::new(),
            homepage: "https://github.com/17sho/MailDesk".to_string(),
        },
        // 5. 跨境电商与支付风控提取器
        PluginManifest {
            id: "official.ecommerce-alert-extractor".to_string(),
            name: "跨境电商与支付风控提取器 (PayPal / Stripe / Amazon)".to_string(),
            version: "1.0.4".to_string(),
            author: "MailDesk 官方团队".to_string(),
            description: "自动识别 PayPal、Stripe、Amazon 卖家中心、Shopify 的一次性安全码、争议案件编号 (PP-R- / CASE-) 与风控申诉处理直达链接。".to_string(),
            category: "extractor".to_string(),
            icon: "shopping-bag".to_string(),
            accent_color: "#d97706".to_string(),
            tags: vec!["PayPal".to_string(), "Stripe".to_string(), "Amazon".to_string(), "跨境风控".to_string()],
            permissions: vec!["mail:read".to_string(), "mail:extract".to_string()],
            featured: false,
            downloads_hint: 9180,
            settings_schema: Vec::new(),
            extractor_rules: vec![PluginExtractorRule {
                sender_contains: vec![
                    "paypal.com".to_string(),
                    "stripe.com".to_string(),
                    "amazon.com".to_string(),
                    "shopify.com".to_string(),
                ],
                subject_contains: Vec::new(),
                code_patterns: vec![
                    r"\b(PP-[A-Z0-9-]{6,18})\b".to_string(),
                    r"(?i)(?:security code|one-time|OTP|安全码|验证码)[^\d]{0,32}\b(\d{6})\b".to_string(),
                ],
                link_patterns: vec![
                    r#"https://(?:www\.paypal\.com/resolutioncenter|dashboard\.stripe\.com)[^\s"'<>]+"#.to_string(),
                ],
            }],
            automation_spec: None,
            entry: String::new(),
            script_code: String::new(),
            homepage: "https://github.com/17sho/MailDesk".to_string(),
        },
        // 6. Telegram Bot 秒级接码推送
        PluginManifest {
            id: "official.telegram-otp-pusher".to_string(),
            name: "Telegram Bot 秒级接码卡片推送".to_string(),
            version: "1.2.1".to_string(),
            author: "MailDesk 官方团队".to_string(),
            description: "后台取件或 IMAP IDLE 收到新验证码时，自动向指定的 Telegram 机器人与会话推送排版清晰的接码提醒（支持手机端单击复制验证码）。".to_string(),
            category: "automation".to_string(),
            icon: "send".to_string(),
            accent_color: "#0ea5e9".to_string(),
            tags: vec!["Telegram".to_string(), "实时推送".to_string(), "无人值守".to_string()],
            permissions: vec!["mail:read".to_string(), "network:webhook".to_string()],
            featured: true,
            downloads_hint: 15800,
            settings_schema: vec![
                PluginSettingField {
                    key: "botToken".to_string(),
                    label: "Telegram Bot Token".to_string(),
                    description: "从 @BotFather 获取的机器人令牌（例如 123456789:ABCdef...）".to_string(),
                    field_type: "password".to_string(),
                    default_value: json!(""),
                    placeholder: "123456789:AAH...".to_string(),
                    options: Vec::new(),
                },
                PluginSettingField {
                    key: "chatId".to_string(),
                    label: "接收消息的 Chat ID".to_string(),
                    description: "个人或群组 ID（例如 987654321 或 -100123456789）".to_string(),
                    field_type: "text".to_string(),
                    default_value: json!(""),
                    placeholder: "请输入 Chat ID…".to_string(),
                    options: Vec::new(),
                },
                PluginSettingField {
                    key: "onlyWithCode".to_string(),
                    label: "仅推送提取到验证码或链接的邮件".to_string(),
                    description: "开启后自动过滤普通营销邮件，避免手机频繁震动".to_string(),
                    field_type: "boolean".to_string(),
                    default_value: json!(true),
                    placeholder: String::new(),
                    options: Vec::new(),
                },
                PluginSettingField {
                    key: "keywordFilter".to_string(),
                    label: "发件人 / 主题过滤关键词（可选）".to_string(),
                    description: "留空代表全部推送；填写后仅当发件人或主题包含该词时推送".to_string(),
                    field_type: "text".to_string(),
                    default_value: json!(""),
                    placeholder: "例如：OpenAI 或留空".to_string(),
                    options: Vec::new(),
                },
            ],
            extractor_rules: Vec::new(),
            automation_spec: Some(PluginAutomationSpec {
                mode: "telegram_bot".to_string(),
                only_with_code: true,
            }),
            entry: String::new(),
            script_code: String::new(),
            homepage: "https://github.com/17sho/MailDesk".to_string(),
        },
        // 7. 飞书 / 钉钉 / 企业微信 群机器人流转
        PluginManifest {
            id: "official.im-group-notifier".to_string(),
            name: "飞书 / 钉钉 / 企业微信 群机器人接码流转".to_string(),
            version: "1.1.0".to_string(),
            author: "MailDesk 官方团队".to_string(),
            description: "面向团队协作共享接码池，收到新邮件或验证码后自动按飞书、钉钉、企业微信官方机器人格式推送到办公群。".to_string(),
            category: "automation".to_string(),
            icon: "bot".to_string(),
            accent_color: "#059669".to_string(),
            tags: vec!["飞书".to_string(), "钉钉".to_string(), "企业微信".to_string(), "团队共享".to_string()],
            permissions: vec!["mail:read".to_string(), "network:webhook".to_string()],
            featured: false,
            downloads_hint: 11340,
            settings_schema: vec![
                PluginSettingField {
                    key: "platform".to_string(),
                    label: "目标群机器人平台".to_string(),
                    description: "自动生成对应平台协议的卡片消息体".to_string(),
                    field_type: "select".to_string(),
                    default_value: json!("feishu"),
                    placeholder: String::new(),
                    options: vec![
                        PluginSelectOption { value: "feishu".to_string(), label: "飞书 / Lark 群机器人".to_string() },
                        PluginSelectOption { value: "dingtalk".to_string(), label: "钉钉自定义群机器人".to_string() },
                        PluginSelectOption { value: "wecom".to_string(), label: "企业微信群机器人".to_string() },
                    ],
                },
                PluginSettingField {
                    key: "webhookUrl".to_string(),
                    label: "机器人 HTTPS Webhook 地址".to_string(),
                    description: "粘贴群机器人设置页提供的完整 https:// 地址".to_string(),
                    field_type: "password".to_string(),
                    default_value: json!(""),
                    placeholder: "https://open.feishu.cn/open-apis/bot/v2/hook/...".to_string(),
                    options: Vec::new(),
                },
                PluginSettingField {
                    key: "onlyWithCode".to_string(),
                    label: "仅流转含验证码/验证链接的邮件".to_string(),
                    description: "忽略无验证码的普通通知信".to_string(),
                    field_type: "boolean".to_string(),
                    default_value: json!(true),
                    placeholder: String::new(),
                    options: Vec::new(),
                },
            ],
            extractor_rules: Vec::new(),
            automation_spec: Some(PluginAutomationSpec {
                mode: "im_webhook".to_string(),
                only_with_code: true,
            }),
            entry: String::new(),
            script_code: String::new(),
            homepage: "https://github.com/17sho/MailDesk".to_string(),
        },
        // 8. 本地验证码实时流水账归档
        PluginManifest {
            id: "official.otp-ledger-archiver".to_string(),
            name: "本地验证码实时流水账归档 (CSV / JSONL)".to_string(),
            version: "1.0.5".to_string(),
            author: "MailDesk 官方团队".to_string(),
            description: "每当提取到新验证码或验证链接时，自动追加写入 plugin_exports 目录下的 CSV 表格或 JSONL 流水文件，方便本地脚本、RPA 或 Excel 实时监听读取。".to_string(),
            category: "automation".to_string(),
            icon: "database".to_string(),
            accent_color: "#0d9488".to_string(),
            tags: vec!["本地落盘".to_string(), "RPA联动".to_string(), "CSV流水".to_string()],
            permissions: vec!["mail:read".to_string(), "file:append".to_string()],
            featured: false,
            downloads_hint: 8760,
            settings_schema: vec![
                PluginSettingField {
                    key: "format".to_string(),
                    label: "归档文件格式".to_string(),
                    description: "CSV 适合 Excel 直接打开，JSONL 适合 Python/Node 脚本逐行流式读取".to_string(),
                    field_type: "select".to_string(),
                    default_value: json!("csv"),
                    placeholder: String::new(),
                    options: vec![
                        PluginSelectOption { value: "csv".to_string(), label: "CSV 表格 (UTF-8 BOM)".to_string() },
                        PluginSelectOption { value: "jsonl".to_string(), label: "JSON Lines (.jsonl)".to_string() },
                    ],
                },
                PluginSettingField {
                    key: "fileName".to_string(),
                    label: "输出文件名".to_string(),
                    description: "保存在数据目录的 plugin_exports 文件夹下".to_string(),
                    field_type: "text".to_string(),
                    default_value: json!("otp-realtime-ledger"),
                    placeholder: "otp-realtime-ledger".to_string(),
                    options: Vec::new(),
                },
            ],
            extractor_rules: Vec::new(),
            automation_spec: Some(PluginAutomationSpec {
                mode: "local_ledger".to_string(),
                only_with_code: true,
            }),
            entry: String::new(),
            script_code: String::new(),
            homepage: "https://github.com/17sho/MailDesk".to_string(),
        },
        // 9. 邮件阅读器：钓鱼伪造与安全风险深度鉴定
        PluginManifest {
            id: "official.reader-phishing-inspector".to_string(),
            name: "邮件安全与钓鱼伪造深度鉴定".to_string(),
            version: "1.1.0".to_string(),
            author: "MailDesk 官方安全组".to_string(),
            description: "在邮件阅读器工具栏添加「安全鉴定」按钮，一键检测发件人显示名冒充、超链接与锚文本域名背离、Punycode 同形异义域名、明文 HTTP 表单与诱导话术。".to_string(),
            category: "reader_action".to_string(),
            icon: "shield".to_string(),
            accent_color: "#e11d48".to_string(),
            tags: vec!["安全审计".to_string(), "反钓鱼".to_string(), "阅读器增强".to_string()],
            permissions: vec!["mail:read".to_string()],
            featured: true,
            downloads_hint: 14230,
            settings_schema: vec![PluginSettingField {
                key: "strictShortUrl".to_string(),
                label: "将短网址跳转标记为风险项".to_string(),
                description: "对 bit.ly / t.co / tinyurl.com 等隐藏真实落地页的短链发出提示".to_string(),
                field_type: "boolean".to_string(),
                default_value: json!(true),
                placeholder: String::new(),
                options: Vec::new(),
            }],
            extractor_rules: Vec::new(),
            automation_spec: None,
            entry: "main.js".to_string(),
            script_code: SCRIPT_PHISHING_INSPECTOR.to_string(),
            homepage: "https://github.com/17sho/MailDesk".to_string(),
        },
        // 10. 邮件阅读器：正文网址 / 邮箱 / 卡密令牌全提取
        PluginManifest {
            id: "official.reader-asset-harvester".to_string(),
            name: "正文网址 / 邮箱 / 卡密令牌全提取器".to_string(),
            version: "1.2.0".to_string(),
            author: "MailDesk 官方团队".to_string(),
            description: "在邮件阅读器内一键提取当前邮件包含的全部网址链接、邮箱地址、兑换码/序列号 (XXXX-XXXX-XXXX) 与 IPv4 地址，支持去跟踪参数与一键复制。".to_string(),
            category: "reader_action".to_string(),
            icon: "link".to_string(),
            accent_color: "#3b82f6".to_string(),
            tags: vec!["提取网址".to_string(), "提取卡密".to_string(), "阅读器增强".to_string()],
            permissions: vec!["mail:read".to_string(), "clipboard:write".to_string()],
            featured: true,
            downloads_hint: 19300,
            settings_schema: vec![PluginSettingField {
                key: "stripTrackingParams".to_string(),
                label: "自动剥离网址中的 UTM 跟踪参数".to_string(),
                description: "清理 utm_source / utm_medium / fbclid / gclid 等冗余营销尾巴".to_string(),
                field_type: "boolean".to_string(),
                default_value: json!(true),
                placeholder: String::new(),
                options: Vec::new(),
            }],
            extractor_rules: Vec::new(),
            automation_spec: None,
            entry: "main.js".to_string(),
            script_code: SCRIPT_ASSET_HARVESTER.to_string(),
            homepage: "https://github.com/17sho/MailDesk".to_string(),
        },
        // 11. 邮件阅读器：净化追踪像素并转 Markdown
        PluginManifest {
            id: "official.reader-clean-markdown".to_string(),
            name: "净化追踪器并导出纯净 Markdown".to_string(),
            version: "1.0.3".to_string(),
            author: "MailDesk 官方团队".to_string(),
            description: "剥离 HTML 邮件中的隐形追踪像素、冗余嵌套表格与广告样式，将当前邮件整理为带元信息头的干净 Markdown 笔记，方便粘贴至 Notion / Obsidian。".to_string(),
            category: "reader_action".to_string(),
            icon: "file-text".to_string(),
            accent_color: "#db2777".to_string(),
            tags: vec!["Markdown".to_string(), "Obsidian".to_string(), "阅读器增强".to_string()],
            permissions: vec!["mail:read".to_string(), "clipboard:write".to_string()],
            featured: false,
            downloads_hint: 10540,
            settings_schema: vec![PluginSettingField {
                key: "includeMetadataHeader".to_string(),
                label: "顶部附带 YAML 元信息头".to_string(),
                description: "包含主题、发件人、收件邮箱、时间与提取到的验证码".to_string(),
                field_type: "boolean".to_string(),
                default_value: json!(true),
                placeholder: String::new(),
                options: Vec::new(),
            }],
            extractor_rules: Vec::new(),
            automation_spec: None,
            entry: "main.js".to_string(),
            script_code: SCRIPT_CLEAN_MARKDOWN.to_string(),
            homepage: "https://github.com/17sho/MailDesk".to_string(),
        },
        // 12. 批处理工具：多邮箱资产域名分布与存活健康度报告
        PluginManifest {
            id: "official.batch-domain-health-report".to_string(),
            name: "邮箱资产域名分布与健康度诊断报表".to_string(),
            version: "1.1.0".to_string(),
            author: "MailDesk 官方团队".to_string(),
            description: "一键盘点工作台全部邮箱账号，按域名后缀、收信协议 (Graph/IMAP/POP3)、OAuth2 覆盖率、健康存活率与收码产出量生成完整分析报表及异常号清单。".to_string(),
            category: "batch_tool".to_string(),
            icon: "wand".to_string(),
            accent_color: "#7c3aed".to_string(),
            tags: vec!["资产盘点".to_string(), "异常筛查".to_string(), "批处理报表".to_string()],
            permissions: vec!["accounts:read".to_string(), "mail:read".to_string(), "clipboard:write".to_string()],
            featured: true,
            downloads_hint: 12870,
            settings_schema: vec![PluginSettingField {
                key: "copyTarget".to_string(),
                label: "一键复制内容偏好".to_string(),
                description: "运行结束后点击“复制结果”按钮所导出的快捷列表".to_string(),
                field_type: "select".to_string(),
                default_value: json!("abnormal_emails"),
                placeholder: String::new(),
                options: vec![
                    PluginSelectOption { value: "abnormal_emails".to_string(), label: "仅复制异常状态邮箱列表".to_string() },
                    PluginSelectOption { value: "full_markdown".to_string(), label: "复制完整 Markdown 诊断报告".to_string() },
                    PluginSelectOption { value: "all_emails".to_string(), label: "复制全部邮箱地址列表".to_string() },
                ],
            }],
            extractor_rules: Vec::new(),
            automation_spec: None,
            entry: "main.js".to_string(),
            script_code: SCRIPT_BATCH_DOMAIN_HEALTH.to_string(),
            homepage: "https://github.com/17sho/MailDesk".to_string(),
        },
    ]
}

const SCRIPT_PHISHING_INSPECTOR: &str = r######"// MailDesk 官方阅读器安全鉴定插件 (运行于隔离 Web Worker 沙箱)
function run(ctx) {
  const msg = ctx.message || {};
  const summary = msg.summary || {};
  const settings = ctx.settings || {};
  const senderAddr = String(summary.sender || "").trim().toLowerCase();
  const senderName = String(summary.senderName || "").trim();
  const subject = String(summary.subject || "");
  const text = String(msg.textBody || "");
  const html = String(msg.sanitizedWebHtml || "");

  let score = 100;
  const findings = [];
  const items = [];

  const senderDomain = senderAddr.includes("@") ? senderAddr.split("@").pop() : "";
  const emailInDisplayName = senderName.match(/[a-z0-9._%+-]+@([a-z0-9.-]+\.[a-z]{2,})/i);
  if (emailInDisplayName && emailInDisplayName[1].toLowerCase() !== senderDomain) {
    score -= 35;
    findings.push("⚠️ **显示名伪造警告**：发件人显示名中包含 `" + emailInDisplayName[0] + "`，但真实发件域名为 `" + (senderDomain || "未知") + "`");
  }

  const urlRe = /https?:\/\/[^\s"'<>)\]]+/gi;
  const rawUrls = Array.from(new Set((text + "\n" + html).match(urlRe) || []));
  const shortHosts = new Set(["bit.ly", "tinyurl.com", "t.co", "goo.gl", "is.gd", "ow.ly", "rebrand.ly", "cutt.ly"]);

  let httpCount = 0;
  let punyCount = 0;
  let ipUrlCount = 0;
  let shortCount = 0;

  for (const raw of rawUrls.slice(0, 60)) {
    try {
      const u = new URL(raw.replace(/&amp;/g, "&"));
      const h = u.hostname.toLowerCase();
      if (u.protocol === "http:") httpCount++;
      if (h.includes("xn--")) {
        punyCount++;
        items.push({ label: "Punycode 同形域名", value: u.origin, badge: "高危" });
      }
      if (/^\d{1,3}(\.\d{1,3}){3}$/.test(h)) {
        ipUrlCount++;
        items.push({ label: "裸 IP 直连链接", value: raw.slice(0, 120), badge: "高危" });
      }
      if (settings.strictShortUrl !== false && shortHosts.has(h)) {
        shortCount++;
        items.push({ label: "短网址跳转", value: raw.slice(0, 120), badge: "注意" });
      }
    } catch (_) {}
  }

  if (punyCount > 0) {
    score -= 30;
    findings.push("🚨 发现 **" + punyCount + "** 个 `xn--` Punycode 同形异义伪装域名链接");
  }
  if (ipUrlCount > 0) {
    score -= 25;
    findings.push("🚨 发现 **" + ipUrlCount + "** 个直接使用裸 IPv4 地址的可疑链接");
  }
  if (httpCount > 0) {
    score -= 10;
    findings.push("⚠️ 包含 **" + httpCount + "** 个未加密的明文 `http://` 链接");
  }
  if (shortCount > 0) {
    score -= 12;
    findings.push("⚠️ 包含 **" + shortCount + "** 个隐藏真实落地页的短网址链接");
  }
  if (/<form\b/i.test(html)) {
    score -= 25;
    findings.push("🚨 邮件 HTML 内嵌 `<form>` 表单提交标签，切勿在邮件内直接输入密码");
  }
  if (/(urgent|suspended|verify your account immediately|账号异常冻结|立即验证否则停用)/i.test(subject + " " + text)) {
    score -= 12;
    findings.push("⚠️ 检测到紧迫性恐吓/诱导点击特征词，请核对官方域名");
  }

  score = Math.max(0, Math.min(100, score));
  const level = score >= 85 ? "安全可信" : score >= 60 ? "存在疑点" : "高危预警";
  if (findings.length === 0) {
    findings.push("✅ 发件域名 `" + (senderDomain || "未知") + "` 与正文 `" + rawUrls.length + "` 条链接未发现伪造或钓鱼特征。");
  }

  const md = [
    "### 🛡️ 邮件安全深度鉴定报告",
    "- **综合安全评分**：**" + score + " / 100**（" + level + "）",
    "- **真实发件地址**：`" + (senderAddr || "未知") + "`",
    "- **扫描外部链接**：共 `" + rawUrls.length + "` 条",
    "",
    "#### 检测结论",
    ...findings.map((f) => "- " + f),
  ].join("\n");

  return {
    title: "安全评分 " + score + "/100 · " + level,
    badge: level,
    summary: findings[0].replace(/\*\*/g, ""),
    markdown: md,
    items,
    copyText: md,
  };
}
"######;

const SCRIPT_ASSET_HARVESTER: &str = r######"// MailDesk 官方正文资产全提取器 (运行于隔离 Web Worker 沙箱)
function cleanUrl(raw, stripUtm) {
  let s = raw.replace(/&amp;/g, "&").replace(/[.,;:!?)>\]]+$/, "");
  if (!stripUtm) return s;
  try {
    const u = new URL(s);
    const drop = [];
    u.searchParams.forEach((_, k) => {
      if (/^(utm_|fbclid$|gclid$|mc_cid$|mc_eid$|spm$)/i.test(k)) drop.push(k);
    });
    drop.forEach((k) => u.searchParams.delete(k));
    return u.toString();
  } catch (_) {
    return s;
  }
}

function run(ctx) {
  const msg = ctx.message || {};
  const summary = msg.summary || {};
  const stripUtm = (ctx.settings || {}).stripTrackingParams !== false;
  const source = [
    String(summary.subject || ""),
    String(msg.textBody || ""),
    String(msg.sanitizedWebHtml || "").replace(/<style[\s\S]*?<\/style>/gi, " "),
  ].join("\n");

  const urls = Array.from(
    new Set(
      (source.match(/https?:\/\/[^\s"'<>)\]]+/gi) || [])
        .map((u) => cleanUrl(u, stripUtm))
        .filter((u) => !/\.(png|gif|jpg|jpeg|svg|woff2?|css)(\?|$)/i.test(u))
    )
  ).slice(0, 50);

  const emails = Array.from(
    new Set(
      (source.match(/[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\.[a-zA-Z]{2,12}/g) || [])
        .map((e) => e.toLowerCase())
    )
  ).slice(0, 40);

  const serials = Array.from(
    new Set(
      source.match(/\b(?:sk-[A-Za-z0-9]{20,}|[A-Z0-9]{4,5}(?:-[A-Z0-9]{4,5}){2,4})\b/g) || []
    )
  ).slice(0, 30);

  const items = [
    ...serials.map((v) => ({ label: "卡密 / 令牌", value: v, badge: "KEY" })),
    ...urls.map((v) => ({ label: "网页链接", value: v, badge: "URL" })),
    ...emails.map((v) => ({ label: "邮箱地址", value: v, badge: "MAIL" })),
  ];

  const allLines = items.map((it) => "[" + it.badge + "] " + it.value).join("\n");
  return {
    title: "已提取 " + items.length + " 项正文数据资产",
    badge: items.length + " 项",
    summary: "链接 " + urls.length + " 条 · 邮箱 " + emails.length + " 个 · 卡密/令牌 " + serials.length + " 个",
    markdown: items.length === 0
      ? "当前邮件正文中未发现可提取的网页链接、卡密序列号或邮箱地址。"
      : "共提取到 **" + urls.length + "** 条有效链接、**" + emails.length + "** 个邮箱地址、**" + serials.length + "** 个卡密/序列号（点击下方任一条目可直接复制）：",
    items,
    copyText: allLines,
  };
}
"######;

const SCRIPT_CLEAN_MARKDOWN: &str = r######"// MailDesk 官方净化追踪器并转 Markdown 插件 (运行于隔离 Web Worker 沙箱)
function htmlToCleanMd(html) {
  let s = String(html || "");
  s = s.replace(/<(script|style|head)[\s\S]*?<\/\1>/gi, "");
  s = s.replace(/<img[^>]*?(?:width=["']?1["']?|height=["']?1["']?|display:\s*none)[^>]*>/gi, "");
  s = s.replace(/<h[1-2][^>]*>([\s\S]*?)<\/h[1-2]>/gi, "\n## $1\n");
  s = s.replace(/<h[3-6][^>]*>([\s\S]*?)<\/h[3-6]>/gi, "\n### $1\n");
  s = s.replace(/<(strong|b)\b[^>]*>([\s\S]*?)<\/\1>/gi, "**$2**");
  s = s.replace(/<code\b[^>]*>([\s\S]*?)<\/code>/gi, "`$1`");
  s = s.replace(/<a\b[^>]*href=["']([^"']+)["'][^>]*>([\s\S]*?)<\/a>/gi, (_, href, txt) => {
    const cleanTxt = txt.replace(/<[^>]+>/g, "").trim() || href;
    return "[" + cleanTxt + "](" + href.replace(/&amp;/g, "&") + ")";
  });
  s = s.replace(/<li\b[^>]*>([\s\S]*?)<\/li>/gi, "\n- $1");
  s = s.replace(/<(br|hr)\s*\/?>/gi, "\n");
  s = s.replace(/<\/(p|div|tr|table|blockquote|section)>/gi, "\n\n");
  s = s.replace(/<[^>]+>/g, "");
  s = s
    .replace(/&nbsp;/gi, " ")
    .replace(/&amp;/gi, "&")
    .replace(/&lt;/gi, "<")
    .replace(/&gt;/gi, ">")
    .replace(/&quot;/gi, '"')
    .replace(/&#39;/gi, "'");
  return s.replace(/[ \t]+\n/g, "\n").replace(/\n{3,}/g, "\n\n").trim();
}

function run(ctx) {
  const msg = ctx.message || {};
  const s = msg.summary || {};
  const withHeader = (ctx.settings || {}).includeMetadataHeader !== false;
  const bodyMd = (msg.textBody && String(msg.textBody).trim().length > 0 && !msg.usesHtml)
    ? String(msg.textBody).trim()
    : htmlToCleanMd(msg.sanitizedWebHtml || msg.textBody || "");

  const parts = [];
  if (withHeader) {
    parts.push("---");
    parts.push("subject: " + JSON.stringify(s.subject || "（无主题）"));
    parts.push("from: " + JSON.stringify(s.senderDisplay || s.sender || ""));
    parts.push("to: " + JSON.stringify(s.accountEmail || ""));
    if (s.receivedAt) parts.push("date: " + JSON.stringify(s.receivedAt));
    if (Array.isArray(s.matchedValues) && s.matchedValues.length > 0) {
      parts.push("codes: " + JSON.stringify(s.matchedValues));
    }
    parts.push("---\n");
  }
  parts.push("# " + (s.subject || "（无主题）") + "\n");
  parts.push(bodyMd);

  const finalMd = parts.join("\n");
  return {
    title: "已生成纯净 Markdown 笔记",
    badge: finalMd.length + " 字",
    summary: "已剥离追踪像素与广告布局，点击右上角复制即可粘贴到 Obsidian / Notion",
    markdown: finalMd,
    items: [],
    copyText: finalMd,
  };
}
"######;

const SCRIPT_BATCH_DOMAIN_HEALTH: &str = r######"// MailDesk 官方邮箱资产域名分布与健康度报表插件 (运行于隔离 Web Worker 沙箱)
function run(ctx) {
  const accounts = Array.isArray(ctx.accounts) ? ctx.accounts : [];
  const messages = Array.isArray(ctx.messages) ? ctx.messages : [];
  const copyTarget = ((ctx.settings || {}).copyTarget) || "abnormal_emails";

  const domainMap = new Map();
  const protoMap = { graph: 0, imap: 0, pop3: 0 };
  let oauthCount = 0;
  let idleCount = 0;
  let healthyCount = 0;
  const abnormalEmails = [];

  for (const acc of accounts) {
    const email = String(acc.email || "").trim();
    const dom = email.includes("@") ? email.split("@").pop().toLowerCase() : "unknown";
    const entry = domainMap.get(dom) || { total: 0, ok: 0, err: 0, oauth: 0 };
    entry.total += 1;
    if (acc.hasOauth) {
      oauthCount += 1;
      entry.oauth += 1;
    }
    if (acc.realtimeIdle) idleCount += 1;
    const p = String(acc.protocol || "imap").toLowerCase();
    protoMap[p] = (protoMap[p] || 0) + 1;

    if (acc.status === "success") {
      healthyCount += 1;
      entry.ok += 1;
    } else if (acc.status && acc.status !== "disconnected" && acc.status !== "connecting") {
      entry.err += 1;
      abnormalEmails.push(email);
    }
    domainMap.set(dom, entry);
  }

  let otpMsgCount = 0;
  for (const m of messages) {
    if (Array.isArray(m.matchedValues) && m.matchedValues.length > 0) otpMsgCount += 1;
  }

  const sortedDomains = Array.from(domainMap.entries())
    .sort((a, b) => b[1].total - a[1].total)
    .slice(0, 15);

  const lines = [
    "### 📊 多邮箱资产健康度与域名分布报告",
    "- **账号总规模**：**" + accounts.length + "** 个（正常在线 `" + healthyCount + "` · 异常待处理 `" + abnormalEmails.length + "`）",
    "- **现代鉴权与推送**：OAuth2 令牌号 `" + oauthCount + "` 个 · IMAP IDLE 秒级监听 `" + idleCount + "` 个",
    "- **收信通道构成**：Graph `" + (protoMap.graph || 0) + "` · IMAP `" + (protoMap.imap || 0) + "` · POP3 `" + (protoMap.pop3 || 0) + "`",
    "- **近期验证码产出**：在当前加载的 `" + messages.length + "` 封邮件中共提取验证码邮件 **`" + otpMsgCount + "`** 封",
    "",
    "#### 域名后缀 TOP 分布",
  ];

  const items = [];
  for (const [dom, st] of sortedDomains) {
    lines.push("- **`@" + dom + "`**：共 `" + st.total + "` 个（正常 `" + st.ok + "` / 异常 `" + st.err + "` / OAuth `" + st.oauth + "`）");
    items.push({
      label: "@" + dom,
      value: "共 " + st.total + " 个 · 正常 " + st.ok + " · 异常 " + st.err,
      badge: Math.round((st.total / Math.max(1, accounts.length)) * 100) + "%",
    });
  }

  const md = lines.join("\n");
  const copyOut = copyTarget === "full_markdown"
    ? md
    : copyTarget === "all_emails"
      ? accounts.map((a) => a.email).join("\n")
      : abnormalEmails.join("\n");

  return {
    title: "已完成 " + accounts.length + " 个邮箱资产盘点",
    badge: sortedDomains.length + " 类后缀",
    summary: "正常 " + healthyCount + " 个 · 异常 " + abnormalEmails.length + " 个 · OAuth2 " + oauthCount + " 个",
    markdown: md,
    items,
    copyText: copyOut || md,
  };
}
"######;

// ======================== 插件管理器快照、安装、导入与远程市场源 ========================

fn build_catalog_lookup(
    st: &PersistedPluginManagerState,
) -> HashMap<String, (PluginManifest, String, String)> {
    let mut map: HashMap<String, (PluginManifest, String, String)> = HashMap::new();
    for m in builtin_official_marketplace() {
        map.insert(
            m.id.clone(),
            (m, "official".to_string(), "官方精选市场".to_string()),
        );
    }
    for reg in &st.registries {
        if !reg.enabled {
            continue;
        }
        if let Some(list) = st.remote_catalog_cache.get(&reg.id) {
            for m in list {
                let mut clean = m.clone();
                if validate_plugin_manifest(&mut clean).is_ok() {
                    // 官方内置 ID 不允许被第三方远程源同名覆盖投毒
                    if map
                        .get(&clean.id)
                        .map(|(_, src, _)| src == "official")
                        .unwrap_or(false)
                    {
                        continue;
                    }
                    map.insert(
                        clean.id.clone(),
                        (clean, "remote".to_string(), reg.name.clone()),
                    );
                }
            }
        }
    }
    map
}

/// 扫描 `plugins/` 磁盘目录并与 SQLite 状态表对账，自动发现手工放入插件目录的插件并清理已删目录孤儿记录
fn reconcile_installed_plugins(
    db: &Database,
    paths: &AppPaths,
) -> (PersistedPluginManagerState, Vec<(PluginManifest, InstalledPluginRecord, PathBuf)>) {
    let mut st = load_state(db);
    let mut changed = false;
    let mut disk_manifests: HashMap<String, (PluginManifest, PathBuf)> = HashMap::new();

    if let Ok(entries) = fs::read_dir(&paths.plugins_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() && p.join("manifest.json").is_file() {
                if let Ok(m) = read_manifest_from_dir(&p) {
                    disk_manifests.insert(m.id.clone(), (m, p));
                }
            }
        }
    }

    for (id, (m, _)) in &disk_manifests {
        if !st.installed.contains_key(id) {
            let defaults = merge_default_settings(&m.settings_schema, &HashMap::new());
            st.installed.insert(
                id.clone(),
                InstalledPluginRecord {
                    id: id.clone(),
                    enabled: true,
                    source: "local".to_string(),
                    source_label: "本地目录发现".to_string(),
                    installed_at: Utc::now().to_rfc3339(),
                    settings: defaults,
                    run_count: 0,
                    last_run_at: None,
                },
            );
            changed = true;
        }
    }

    let before_len = st.installed.len();
    st.installed.retain(|id, _| disk_manifests.contains_key(id));
    if st.installed.len() != before_len {
        changed = true;
    }

    if changed {
        let _ = save_state(db, &st);
    }

    let mut list: Vec<(PluginManifest, InstalledPluginRecord, PathBuf)> = disk_manifests
        .into_iter()
        .filter_map(|(id, (m, dir))| {
            let mut rec = st.installed.get(&id)?.clone();
            rec.settings = merge_default_settings(&m.settings_schema, &rec.settings);
            Some((m, rec, dir))
        })
        .collect();

    list.sort_by(|a, b| b.1.installed_at.cmp(&a.1.installed_at));
    (st, list)
}

pub fn get_plugin_workspace_snapshot(
    db: &Database,
    paths: &AppPaths,
) -> Result<PluginWorkspaceSnapshot, String> {
    let (st, installed_raw) = reconcile_installed_plugins(db, paths);
    let catalog_map = build_catalog_lookup(&st);

    let mut installed_lookup: HashMap<String, (String, bool)> = HashMap::new();
    let mut installed_views: Vec<InstalledPluginView> = Vec::with_capacity(installed_raw.len());

    for (manifest, rec, dir) in installed_raw {
        let (has_update, latest_version) = match catalog_map.get(&manifest.id) {
            Some((cat_m, _, _)) if compare_semver_greater(&cat_m.version, &manifest.version) => {
                (true, cat_m.version.clone())
            }
            _ => (false, manifest.version.clone()),
        };
        installed_lookup.insert(
            manifest.id.clone(),
            (manifest.version.clone(), rec.enabled),
        );
        installed_views.push(InstalledPluginView {
            manifest,
            enabled: rec.enabled,
            source: rec.source,
            source_label: rec.source_label,
            installed_at: rec.installed_at,
            settings: rec.settings,
            has_update,
            latest_version,
            install_dir: dir.to_string_lossy().into_owned(),
            run_count: rec.run_count,
            last_run_at: rec.last_run_at,
        });
    }

    let mut marketplace_items: Vec<MarketplacePluginItem> = Vec::new();
    for m in builtin_official_marketplace() {
        let (inst, ver, en, upd) = match installed_lookup.get(&m.id) {
            Some((iv, ie)) => (
                true,
                iv.clone(),
                *ie,
                compare_semver_greater(&m.version, iv),
            ),
            None => (false, String::new(), false, false),
        };
        marketplace_items.push(MarketplacePluginItem {
            manifest: m,
            source: "official".to_string(),
            source_label: "官方精选市场".to_string(),
            installed: inst,
            installed_version: ver,
            enabled: en,
            has_update: upd,
        });
    }

    for reg in &st.registries {
        if !reg.enabled {
            continue;
        }
        if let Some(list) = st.remote_catalog_cache.get(&reg.id) {
            for raw_m in list {
                let mut m = raw_m.clone();
                if validate_plugin_manifest(&mut m).is_err() {
                    continue;
                }
                if marketplace_items.iter().any(|x| x.manifest.id == m.id) {
                    continue;
                }
                let (inst, ver, en, upd) = match installed_lookup.get(&m.id) {
                    Some((iv, ie)) => (
                        true,
                        iv.clone(),
                        *ie,
                        compare_semver_greater(&m.version, iv),
                    ),
                    None => (false, String::new(), false, false),
                };
                marketplace_items.push(MarketplacePluginItem {
                    manifest: m,
                    source: "remote".to_string(),
                    source_label: reg.name.clone(),
                    installed: inst,
                    installed_version: ver,
                    enabled: en,
                    has_update: upd,
                });
            }
        }
    }

    Ok(PluginWorkspaceSnapshot {
        installed: installed_views,
        marketplace: marketplace_items,
        registries: st.registries,
        plugins_dir: paths.plugins_dir.to_string_lossy().into_owned(),
        exports_dir: paths.plugin_exports_dir.to_string_lossy().into_owned(),
    })
}

pub fn install_marketplace_plugin(
    db: &Database,
    paths: &AppPaths,
    plugin_id: &str,
) -> Result<PluginWorkspaceSnapshot, String> {
    let clean_id = validate_plugin_id(plugin_id)?;
    let mut st = load_state(db);
    let catalog = build_catalog_lookup(&st);
    let (manifest, source, source_label) = catalog
        .get(&clean_id)
        .cloned()
        .ok_or_else(|| format!("插件市场中未找到 ID 为 '{clean_id}' 的插件"))?;

    write_manifest_and_script_to_dir(&paths.plugins_dir, &manifest)?;

    let prev_settings = st
        .installed
        .get(&clean_id)
        .map(|r| r.settings.clone())
        .unwrap_or_default();
    let prev_enabled = st
        .installed
        .get(&clean_id)
        .map(|r| r.enabled)
        .unwrap_or(true);
    let prev_runs = st
        .installed
        .get(&clean_id)
        .map(|r| (r.run_count, r.last_run_at.clone()))
        .unwrap_or((0, None));

    let merged_settings = merge_default_settings(&manifest.settings_schema, &prev_settings);
    st.installed.insert(
        clean_id.clone(),
        InstalledPluginRecord {
            id: clean_id,
            enabled: prev_enabled,
            source,
            source_label,
            installed_at: Utc::now().to_rfc3339(),
            settings: merged_settings,
            run_count: prev_runs.0,
            last_run_at: prev_runs.1,
        },
    );
    save_state(db, &st)?;
    get_plugin_workspace_snapshot(db, paths)
}

pub fn toggle_installed_plugin(
    db: &Database,
    paths: &AppPaths,
    plugin_id: &str,
    enabled: bool,
) -> Result<PluginWorkspaceSnapshot, String> {
    let clean_id = validate_plugin_id(plugin_id)?;
    let (mut st, _) = reconcile_installed_plugins(db, paths);
    let rec = st
        .installed
        .get_mut(&clean_id)
        .ok_or_else(|| format!("未找到已安装的插件 '{clean_id}'"))?;
    rec.enabled = enabled;
    save_state(db, &st)?;
    get_plugin_workspace_snapshot(db, paths)
}

pub fn save_installed_plugin_settings(
    db: &Database,
    paths: &AppPaths,
    plugin_id: &str,
    settings: HashMap<String, Value>,
) -> Result<PluginWorkspaceSnapshot, String> {
    let clean_id = validate_plugin_id(plugin_id)?;
    let (mut st, _) = reconcile_installed_plugins(db, paths);
    let rec = st
        .installed
        .get_mut(&clean_id)
        .ok_or_else(|| format!("未找到已安装的插件 '{clean_id}'"))?;
    rec.settings = settings;
    save_state(db, &st)?;
    get_plugin_workspace_snapshot(db, paths)
}

pub fn record_plugin_execution(db: &Database, plugin_id: &str) {
    if let Ok(clean_id) = validate_plugin_id(plugin_id) {
        let mut st = load_state(db);
        if let Some(rec) = st.installed.get_mut(&clean_id) {
            rec.run_count = rec.run_count.saturating_add(1);
            rec.last_run_at = Some(Utc::now().to_rfc3339());
            let _ = save_state(db, &st);
        }
    }
}

pub fn uninstall_plugin(
    db: &Database,
    paths: &AppPaths,
    plugin_id: &str,
) -> Result<PluginWorkspaceSnapshot, String> {
    let clean_id = validate_plugin_id(plugin_id)?;
    let target_dir = paths.plugins_dir.join(&clean_id);
    if target_dir.exists() {
        fs::remove_dir_all(&target_dir)
            .map_err(|e| format!("删除插件目录 {} 失败: {e}", target_dir.display()))?;
    }
    let mut st = load_state(db);
    st.installed.remove(&clean_id);
    save_state(db, &st)?;
    get_plugin_workspace_snapshot(db, paths)
}

/// 从单文件 `.js` 头部注释块 `/* @maildesk-plugin { ... } */` 解析嵌入式插件清单
fn parse_single_js_plugin(js_path: &Path) -> Result<PluginManifest, String> {
    let code = fs::read_to_string(js_path)
        .map_err(|e| format!("读取 JS 插件文件失败: {e}"))?;
    if code.len() > MAX_PLUGIN_SCRIPT_BYTES {
        return Err("JS 插件脚本大小超过 2 MiB 上限".to_string());
    }
    let marker = "@maildesk-plugin";
    if let Some(pos) = code.find(marker) {
        let after = &code[pos + marker.len()..];
        let end_comment = after.find("*/").unwrap_or(after.len());
        let block = &after[..end_comment];
        if let (Some(lbrace), Some(rbrace)) = (block.find('{'), block.rfind('}')) {
            if rbrace > lbrace {
                let json_slice = &block[lbrace..=rbrace];
                let mut m: PluginManifest = serde_json::from_str(json_slice).map_err(|e| {
                    format!("解析 JS 头部 @maildesk-plugin JSON 元数据失败: {e}")
                })?;
                m.entry = "main.js".to_string();
                m.script_code = code;
                validate_plugin_manifest(&mut m)?;
                return Ok(m);
            }
        }
    }

    // 若未声明头部 JSON，按文件名自动合成一个默认阅读器增强插件清单，降低编写门槛
    let stem = js_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("custom-script");
    let slug: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed_slug = slug.trim_matches('-');
    let safe_id = format!(
        "local.{}",
        if trimmed_slug.len() >= 2 {
            trimmed_slug
        } else {
            "script"
        }
    );
    let mut m = PluginManifest {
        id: safe_id,
        name: format!("自定义脚本 ({stem})"),
        version: "1.0.0".to_string(),
        author: "本地导入".to_string(),
        description: "从本地单文件 JavaScript 导入的自定义阅读器动作插件".to_string(),
        category: "reader_action".to_string(),
        icon: "puzzle".to_string(),
        accent_color: "#2563eb".to_string(),
        tags: vec!["本地脚本".to_string()],
        permissions: vec!["mail:read".to_string()],
        featured: false,
        downloads_hint: 0,
        settings_schema: Vec::new(),
        extractor_rules: Vec::new(),
        automation_spec: None,
        entry: "main.js".to_string(),
        script_code: code,
        homepage: String::new(),
    };
    validate_plugin_manifest(&mut m)?;
    Ok(m)
}

fn parse_zip_plugin_package(zip_path: &Path) -> Result<PluginManifest, String> {
    let file = fs::File::open(zip_path)
        .map_err(|e| format!("打开插件压缩包 {} 失败: {e}", zip_path.display()))?;
    let mut archive =
        zip::ZipArchive::new(file).map_err(|e| format!("无效的 ZIP 插件包格式: {e}"))?;
    if archive.len() > 64 {
        return Err("ZIP 插件包内文件数量超过 64 个安全限制".to_string());
    }

    let mut total_bytes = 0usize;
    let mut files_map: HashMap<String, Vec<u8>> = HashMap::new();

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("读取 ZIP 条目失败: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let Some(enclosed) = entry.enclosed_name() else {
            return Err("ZIP 插件包内发现越界路径，已拒绝导入".to_string());
        };
        let size = entry.size() as usize;
        if size > MAX_PLUGIN_SCRIPT_BYTES {
            return Err("ZIP 插件包内单个文件超过 2 MiB 安全上限".to_string());
        }
        total_bytes = total_bytes.saturating_add(size);
        if total_bytes > MAX_PLUGIN_ZIP_TOTAL_BYTES {
            return Err("ZIP 插件包解压总大小超过 4 MiB 安全上限".to_string());
        }
        let mut buf = Vec::with_capacity(size.min(65536));
        entry
            .read_to_end(&mut buf)
            .map_err(|e| format!("解压插件条目失败: {e}"))?;
        let norm_key = enclosed.to_string_lossy().replace('\\', "/");
        files_map.insert(norm_key, buf);
    }

    // 支持 manifest.json 在根目录或单层顶层文件夹内（如 my-plugin/manifest.json）
    let manifest_key = files_map
        .keys()
        .find(|k| *k == "manifest.json")
        .cloned()
        .or_else(|| {
            files_map
                .keys()
                .find(|k| k.ends_with("/manifest.json") && k.matches('/').count() == 1)
                .cloned()
        })
        .ok_or_else(|| "ZIP 插件包中未找到 manifest.json 清单文件".to_string())?;

    let prefix = manifest_key
        .strip_suffix("manifest.json")
        .unwrap_or("");
    let manifest_raw = String::from_utf8(files_map[&manifest_key].clone())
        .map_err(|_| "manifest.json 必须为 UTF-8 编码".to_string())?;
    let mut manifest: PluginManifest =
        serde_json::from_str(&manifest_raw).map_err(|e| format!("解析 manifest.json 失败: {e}"))?;

    let entry_name = if manifest.entry.trim().is_empty() {
        "main.js".to_string()
    } else {
        manifest.entry.trim().trim_start_matches("./").to_string()
    };
    let script_key = format!("{prefix}{entry_name}");
    if let Some(js_bytes) = files_map.get(&script_key) {
        manifest.script_code = String::from_utf8(js_bytes.clone())
            .map_err(|_| format!("{entry_name} 必须为 UTF-8 编码"))?;
        manifest.entry = "main.js".to_string();
    }

    validate_plugin_manifest(&mut manifest)?;
    Ok(manifest)
}

/// 支持 4 种本地导入形态：
/// 1) `.zip` 插件压缩包
/// 2) 插件文件夹路径（含 `manifest.json`）
/// 3) 直接选中文件夹内的 `manifest.json` 或独立 `.json` 插件定义文件
/// 4) 单文件 `.js` 脚本（支持 `@maildesk-plugin` 元数据头或免配置自动包装）
pub fn import_local_plugin(
    db: &Database,
    paths: &AppPaths,
    source_path: &Path,
) -> Result<(String, PluginWorkspaceSnapshot), String> {
    if !source_path.exists() {
        return Err(format!("导入路径不存在: {}", source_path.display()));
    }

    let manifest = if source_path.is_dir() {
        read_manifest_from_dir(source_path)?
    } else {
        let ext = source_path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let fname = source_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        if ext == "zip" {
            parse_zip_plugin_package(source_path)?
        } else if fname == "manifest.json" {
            let parent = source_path.parent().unwrap_or_else(|| Path::new("."));
            read_manifest_from_dir(parent)?
        } else if ext == "json" {
            let raw = fs::read_to_string(source_path)
                .map_err(|e| format!("读取 JSON 插件文件失败: {e}"))?;
            let mut m: PluginManifest =
                serde_json::from_str(&raw).map_err(|e| format!("解析插件 JSON 失败: {e}"))?;
            validate_plugin_manifest(&mut m)?;
            m
        } else if ext == "js" || ext == "mjs" {
            parse_single_js_plugin(source_path)?
        } else {
            return Err("不支持的插件文件格式（支持 .zip 插件包、manifest.json、.json 或 .js 脚本）".to_string());
        }
    };

    write_manifest_and_script_to_dir(&paths.plugins_dir, &manifest)?;

    let mut st = load_state(db);
    let prev_settings = st
        .installed
        .get(&manifest.id)
        .map(|r| r.settings.clone())
        .unwrap_or_default();
    let merged_settings = merge_default_settings(&manifest.settings_schema, &prev_settings);

    let imported_name = manifest.name.clone();
    st.installed.insert(
        manifest.id.clone(),
        InstalledPluginRecord {
            id: manifest.id,
            enabled: true,
            source: "local".to_string(),
            source_label: "本地导入".to_string(),
            installed_at: Utc::now().to_rfc3339(),
            settings: merged_settings,
            run_count: 0,
            last_run_at: None,
        },
    );
    save_state(db, &st)?;
    let snap = get_plugin_workspace_snapshot(db, paths)?;
    Ok((imported_name, snap))
}

/// 一键导出带完整中文文档注释的插件开发脚手架模板 (.zip)
pub fn export_plugin_starter_template_zip(target_path: &Path) -> Result<(), String> {
    let file = fs::File::create(target_path)
        .map_err(|e| format!("创建插件开发模板 {} 失败: {e}", target_path.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    let sample_manifest = json!({
        "id": "custom.my-first-plugin",
        "name": "我的自定义邮件增强插件",
        "version": "1.0.0",
        "author": "我的名字",
        "description": "示例插件：在邮件阅读器中一键统计正文关键词、提取自定义订单号并支持配置前缀。",
        "category": "reader_action",
        "icon": "sparkles",
        "accentColor": "#2563eb",
        "tags": ["自定义示例", "订单提取"],
        "permissions": ["mail:read", "clipboard:write"],
        "entry": "main.js",
        "settingsSchema": [
            {
                "key": "orderPrefix",
                "label": "订单号前缀",
                "description": "匹配形如 ORD-2026xxxx 的自定义单号",
                "fieldType": "text",
                "defaultValue": "ORD-",
                "placeholder": "ORD-"
            }
        ],
        "extractorRules": []
    });

    let sample_js = r######"// MailDesk 自定义插件入口脚本 (main.js)
// 运行于隔离的 Web Worker 沙箱内，导出或定义全局 `function run(ctx)` 即可。
//
// ctx 参数结构：
// - ctx.pluginId: 当前插件 ID
// - ctx.settings: 用户在插件配置弹窗中保存的键值对象
// - ctx.message:  (reader_action 类型) 当前正在阅读的邮件详情 { summary, textBody, sanitizedWebHtml, usesHtml }
// - ctx.accounts: (batch_tool 类型) 当前工作台的邮箱账号摘要列表
// - ctx.messages: (batch_tool 类型) 当前工作台已加载的邮件摘要列表

function run(ctx) {
  const msg = ctx.message || {};
  const summary = msg.summary || {};
  const prefix = String((ctx.settings && ctx.settings.orderPrefix) || "ORD-").trim();
  const escaped = prefix.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const re = new RegExp(escaped + "[A-Z0-9-]{4,24}", "gi");

  const fullText = [summary.subject || "", msg.textBody || ""].join("\n");
  const hits = Array.from(new Set(fullText.match(re) || []));

  return {
    title: "自定义插件执行完成",
    badge: hits.length + " 个命中",
    summary: "在邮件《" + (summary.subject || "无主题") + "》中匹配前缀 " + prefix,
    markdown: hits.length > 0
      ? "### 提取到的单号列表\n" + hits.map((h) => "- `" + h + "`").join("\n")
      : "未在当前邮件中找到以 `" + prefix + "` 开头的单号，可在插件设置中调整前缀。",
    items: hits.map((h) => ({ label: "匹配单号", value: h, badge: "ORDER" })),
    copyText: hits.join("\n"),
  };
}
"######;

    let readme_md = r######"# MailDesk 插件开发快速指南

欢迎开发 MailDesk 插件！只需修改本压缩包内的 `manifest.json` 与 `main.js`，重新打包为 `.zip`（或在 MailDesk「插件 → 本地导入」中直接选择整个文件夹 / `manifest.json` / 单文件 `.js`）即可一键安装运行。

## 支持的四大插件类型 (`category`)

1. **`extractor`（收信验证码/链接提取器）**
   - 在 `manifest.json` 中配置 `extractorRules`（支持 `senderContains`、`subjectContains`、`codePatterns`、`linkPatterns` 正则数组）。
   - 由 Rust 原生高并发收信引擎直接调用，在 50 线程并发取件与 IMAP IDLE 秒级接码时自动生效，零性能损耗！
2. **`automation`（收信后自动化流转）**
   - 在后台取到新邮件时自动触发 Telegram / 企业群 Webhook 推送或本地流水账归档。
3. **`reader_action`（邮件阅读器工具栏增强）**
   - 自动在邮件详情阅读器顶栏注入专属插件按钮，点击后在隔离 Web Worker 沙箱内执行 `main.js` 的 `run(ctx)` 并展示结构化结果面板。
4. **`batch_tool`（账号与数据批处理工具）**
   - 可在插件中心直接一键运行，接收脱敏后的 `ctx.accounts` 与 `ctx.messages` 生成自定义清洗列表或统计报告。

## 单文件极简模式（免 `manifest.json`）

你甚至只需新建一个 `my-tool.js` 文件，在顶部写上元数据注释即可直接拖入导入：

```js
/* @maildesk-plugin
{
  "id": "custom.quick-demo",
  "name": "单文件极简插件",
  "version": "1.0.0",
  "category": "reader_action",
  "description": "无需打包 zip，单个 .js 文件即可直接导入"
}
*/
function run(ctx) {
  return { title: "你好 MailDesk", summary: "当前邮件主题：" + (ctx.message?.summary?.subject || "") };
}
```
"######;

    zip.start_file("manifest.json", opts)
        .map_err(|e| e.to_string())?;
    let pretty_manifest = serde_json::to_string_pretty(&sample_manifest).unwrap_or_default();
    zip.write_all(pretty_manifest.as_bytes())
        .map_err(|e| e.to_string())?;

    zip.start_file("main.js", opts)
        .map_err(|e| e.to_string())?;
    zip.write_all(sample_js.as_bytes())
        .map_err(|e| e.to_string())?;

    zip.start_file("插件开发说明-README.md", opts)
        .map_err(|e| e.to_string())?;
    zip.write_all(readme_md.as_bytes())
        .map_err(|e| e.to_string())?;

    zip.finish().map_err(|e| format!("完成模板打包失败: {e}"))?;
    Ok(())
}

// ======================== 远程插件市场订阅源管理（含防 SSRF 校验） ========================

async fn fetch_remote_registry_manifests(raw_url: &str) -> Result<(String, Vec<PluginManifest>), String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err("插件市场源 URL 不能为空".to_string());
    }
    let parsed = Url::parse(trimmed)
        .map_err(|_| "插件市场源 URL 格式无效（请填写完整的 https:// JSON 地址）".to_string())?;
    if parsed.scheme() != "https" {
        return Err("安全策略仅允许订阅 HTTPS 协议的远程插件市场源".to_string());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "插件市场源 URL 缺少主机名".to_string())?;
    let port = parsed.port_or_known_default().unwrap_or(443);
    if crate::net_proxy::current_upstream_proxy().is_none() {
        let host_owned = host.to_string();
        tokio::task::spawn_blocking(move || verify_host_resolves_public(&host_owned, port))
            .await
            .map_err(|e| format!("DNS 安全校验任务异常: {e}"))??;
    }

    let client = build_http_client(None, 12)?;
    let resp = client
        .get(parsed.as_str())
        .header("Accept", "application/json")
        .header("User-Agent", "MailDesk-PluginMarket/1.6")
        .send()
        .await
        .map_err(|e| format!("拉取远程插件市场源失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("远程插件市场源返回 HTTP {}", resp.status()));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("读取远程市场响应失败: {e}"))?;
    if bytes.len() > MAX_REMOTE_REGISTRY_BYTES {
        return Err("远程插件市场 JSON 超过 1 MiB 上限".to_string());
    }

    // 同时兼容 `{ "name": "...", "plugins": [...] }` 与直接 `[...]` 数组两种市场 JSON 结构
    let (doc_name, raw_list) = if let Ok(doc) = serde_json::from_slice::<RemoteRegistryDocument>(&bytes) {
        (doc.name, doc.plugins)
    } else {
        let arr: Vec<PluginManifest> = serde_json::from_slice(&bytes)
            .map_err(|e| format!("远程插件市场 JSON 结构不合法: {e}"))?;
        (String::new(), arr)
    };

    let mut valid_plugins = Vec::new();
    for mut m in raw_list.into_iter().take(200) {
        if validate_plugin_manifest(&mut m).is_ok() {
            valid_plugins.push(m);
        }
    }
    Ok((doc_name, valid_plugins))
}

pub async fn add_plugin_registry_source(
    db: &Database,
    paths: &AppPaths,
    name: String,
    url: String,
) -> Result<PluginWorkspaceSnapshot, String> {
    let clean_url = url.trim().to_string();
    let (remote_name, manifests) = fetch_remote_registry_manifests(&clean_url).await?;
    let mut st = load_state(db);
    if st.registries.iter().any(|r| r.url.eq_ignore_ascii_case(&clean_url)) {
        return Err("该远程插件市场订阅源已存在".to_string());
    }
    let final_name = if !name.trim().is_empty() {
        name.trim().to_string()
    } else if !remote_name.trim().is_empty() {
        remote_name.trim().to_string()
    } else {
        "社区插件订阅源".to_string()
    };
    let id = format!("reg_{}", &Uuid::new_v4().simple().to_string()[..10]);
    st.registries.push(PluginRegistrySource {
        id: id.clone(),
        name: final_name,
        url: clean_url,
        enabled: true,
        last_synced_at: Some(Utc::now().to_rfc3339()),
        plugin_count: manifests.len(),
        last_error: String::new(),
    });
    st.remote_catalog_cache.insert(id, manifests);
    save_state(db, &st)?;
    get_plugin_workspace_snapshot(db, paths)
}

pub fn remove_plugin_registry_source(
    db: &Database,
    paths: &AppPaths,
    source_id: &str,
) -> Result<PluginWorkspaceSnapshot, String> {
    let mut st = load_state(db);
    st.registries.retain(|r| r.id != source_id);
    st.remote_catalog_cache.remove(source_id);
    save_state(db, &st)?;
    get_plugin_workspace_snapshot(db, paths)
}

pub async fn refresh_plugin_registries(
    db: &Database,
    paths: &AppPaths,
) -> Result<PluginWorkspaceSnapshot, String> {
    let mut st = load_state(db);
    for reg in &mut st.registries {
        if !reg.enabled {
            continue;
        }
        match fetch_remote_registry_manifests(&reg.url).await {
            Ok((_, list)) => {
                reg.plugin_count = list.len();
                reg.last_synced_at = Some(Utc::now().to_rfc3339());
                reg.last_error.clear();
                st.remote_catalog_cache.insert(reg.id.clone(), list);
            }
            Err(e) => {
                reg.last_error = e;
            }
        }
    }
    save_state(db, &st)?;
    get_plugin_workspace_snapshot(db, paths)
}

// ======================== 收信解析流水线与自动化流转实时执行钩子 ========================

struct CompiledExtractorPlugin {
    sender_contains: Vec<String>,
    subject_contains: Vec<String>,
    code_regexes: Vec<Regex>,
    link_regexes: Vec<Regex>,
}

fn load_compiled_extractors(db: &Database, paths: &AppPaths) -> Vec<CompiledExtractorPlugin> {
    let (_, installed) = reconcile_installed_plugins(db, paths);
    let mut out = Vec::new();
    for (manifest, rec, _) in installed {
        if !rec.enabled || manifest.category != "extractor" {
            continue;
        }
        let include_links = rec
            .settings
            .get("includeTradeLinks")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);

        for rule in manifest.extractor_rules {
            let code_regexes: Vec<Regex> = rule
                .code_patterns
                .iter()
                .filter_map(|p| Regex::new(p).ok())
                .collect();
            let link_regexes: Vec<Regex> = if include_links {
                rule.link_patterns
                    .iter()
                    .filter_map(|p| Regex::new(p).ok())
                    .collect()
            } else {
                Vec::new()
            };
            if code_regexes.is_empty() && link_regexes.is_empty() {
                continue;
            }
            out.push(CompiledExtractorPlugin {
                sender_contains: rule
                    .sender_contains
                    .into_iter()
                    .map(|s| s.to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect(),
                subject_contains: rule
                    .subject_contains
                    .into_iter()
                    .map(|s| s.to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect(),
                code_regexes,
                link_regexes,
            });
        }
    }
    out
}

fn apply_compiled_extractors_single(
    extractors: &[CompiledExtractorPlugin],
    sender: &str,
    subject: &str,
    text_body: &str,
    html_body: &str,
    matched_values: &mut Vec<String>,
    action_links: &mut Vec<String>,
) -> bool {
    if extractors.is_empty() {
        return false;
    }
    let sender_low = sender.to_ascii_lowercase();
    let subj_low = subject.to_ascii_lowercase();
    let combined_text = format!("{subject}\n{text_body}");
    let combined_for_links = format!("{subject}\n{text_body}\n{html_body}");

    let mut changed = false;
    for ex in extractors {
        if !ex.sender_contains.is_empty()
            && !ex.sender_contains.iter().any(|needle| sender_low.contains(needle))
        {
            continue;
        }
        if !ex.subject_contains.is_empty()
            && !ex.subject_contains.iter().any(|needle| subj_low.contains(needle))
        {
            continue;
        }

        let mut plugin_codes: Vec<String> = Vec::new();
        for re in &ex.code_regexes {
            for cap in re.captures_iter(&combined_text).take(6) {
                let hit = cap
                    .get(1)
                    .or_else(|| cap.get(0))
                    .map(|m| m.as_str().trim())
                    .unwrap_or("");
                if hit.len() >= 4 && hit.len() <= 32 && !plugin_codes.iter().any(|x| x == hit) {
                    plugin_codes.push(hit.to_string());
                }
            }
        }
        // 插件专属精准提取码置于最前，确保托盘秒拷与邮件卡片首选展示
        if !plugin_codes.is_empty() {
            for code in plugin_codes.into_iter().rev() {
                if let Some(pos) = matched_values.iter().position(|x| x == &code) {
                    if pos > 0 {
                        matched_values.remove(pos);
                        matched_values.insert(0, code);
                        changed = true;
                    }
                } else {
                    matched_values.insert(0, code);
                    changed = true;
                }
            }
            matched_values.truncate(8);
        }

        for re in &ex.link_regexes {
            for m in re.find_iter(&combined_for_links).take(6) {
                let url = m.as_str().trim().replace("&amp;", "&");
                if url.starts_with("https://") && !action_links.iter().any(|x| x == &url) {
                    action_links.insert(0, url);
                    changed = true;
                }
            }
            action_links.truncate(6);
        }
    }
    changed
}

/// 在后台高并发收件入库前，自动运行全部已启用的 `extractor` 提取器插件增强验证码与链接提取结果
pub fn apply_enabled_extractor_plugins_to_messages(
    db: &Database,
    paths: &AppPaths,
    messages: &mut [ParsedMailMessage],
) {
    if messages.is_empty() {
        return;
    }
    let extractors = load_compiled_extractors(db, paths);
    if extractors.is_empty() {
        return;
    }
    for msg in messages.iter_mut() {
        let sender_combined = if msg.sender_name.is_empty() {
            msg.sender.clone()
        } else {
            format!("{} <{}>", msg.sender_name, msg.sender)
        };
        apply_compiled_extractors_single(
            &extractors,
            &sender_combined,
            &msg.subject,
            &msg.text_body,
            &msg.html_body,
            &mut msg.matched_values,
            &mut msg.action_links,
        );
    }
}

/// 一键使用当前系统提取规则 + 所有已启用 `extractor` 插件，非破坏性重扫本地历史邮件库
pub fn rescan_stored_messages_with_plugins(
    db: &Database,
    paths: &AppPaths,
) -> Result<usize, String> {
    let ent = db.load_enterprise_settings();
    let extractors = load_compiled_extractors(db, paths);

    let rows: Vec<(i64, String, String, String, String, String, String, String)> = {
        let conn = db.read_conn()?;
        let mut stmt = conn
            .prepare(
                "SELECT m.id, COALESCE(m.sender, ''), COALESCE(m.sender_name, ''), m.subject,
                        COALESCE(b.text_body, ''), COALESCE(b.html_body, ''),
                        COALESCE(b.web_html_body, ''),
                        m.matched_values_json || '|||' || COALESCE(m.action_links_json, '[]')
                 FROM messages m
                 LEFT JOIN message_bodies b ON b.message_id = m.id",
            )
            .map_err(|e| e.to_string())?;
        let mapped = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        mapped.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?
    };

    if rows.is_empty() {
        return Ok(0);
    }

    let mut updates: Vec<(i64, String, String)> = Vec::new();
    for (mid, sender, sender_name, subject, text_body, html_body, web_html_body, old_pair) in rows {
        let (old_matched, old_links) = old_pair
            .split_once("|||")
            .unwrap_or((old_pair.as_str(), "[]"));

        let combined = format!("{subject}\n{text_body}");
        let mut codes =
            extract_matches(&combined, &ent.extract_keywords, &ent.extract_pattern)
                .unwrap_or_default();
        let html_src = if !html_body.trim().is_empty() {
            &html_body
        } else {
            &web_html_body
        };
        let mut links = extract_action_links(&subject, &text_body, html_src);

        let sender_full = if sender_name.is_empty() {
            sender
        } else {
            format!("{sender_name} <{sender}>")
        };
        apply_compiled_extractors_single(
            &extractors,
            &sender_full,
            &subject,
            &text_body,
            html_src,
            &mut codes,
            &mut links,
        );

        let new_matched = serde_json::to_string(&codes).unwrap_or_else(|_| "[]".to_string());
        let new_links = serde_json::to_string(&links).unwrap_or_else(|_| "[]".to_string());
        if new_matched != old_matched || new_links != old_links {
            updates.push((mid, new_matched, new_links));
        }
    }

    if updates.is_empty() {
        return Ok(0);
    }

    let updated_count = updates.len();
    let mut wconn = db.write_conn()?;
    let tx = wconn.transaction().map_err(|e| e.to_string())?;
    {
        let mut stmt = tx
            .prepare("UPDATE messages SET matched_values_json = ?1, action_links_json = ?2 WHERE id = ?3")
            .map_err(|e| e.to_string())?;
        for (mid, mj, lj) in updates {
            let _ = stmt.execute(rusqlite::params![mj, lj, mid]);
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(updated_count)
}

fn sanitize_export_basename(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        .take(48)
        .collect();
    if clean.is_empty() {
        "otp-realtime-ledger".to_string()
    } else {
        clean
    }
}

fn csv_escape_cell(s: &str) -> String {
    let mut safe = s.replace(['\r', '\n'], " ");
    // 防止 CSV 公式注入
    if safe.starts_with(['=', '+', '-', '@']) {
        safe.insert(0, '\'');
    }
    format!("\"{}\"", safe.replace('"', "\"\""))
}

/// 在后台收到新邮件入库后，自动执行全部已启用的 `automation` 流转类插件
pub async fn run_enabled_automation_plugins_for_messages(
    db: &Database,
    paths: &AppPaths,
    logger: &AppLogger,
    account: &EmailAccount,
    new_messages: &[ParsedMailMessage],
    _proxy: Option<&ProxyConfig>,
) {
    if new_messages.is_empty() {
        return;
    }
    let (_, installed) = reconcile_installed_plugins(db, paths);
    let active_auto: Vec<(PluginManifest, InstalledPluginRecord)> = installed
        .into_iter()
        .filter(|(m, r, _)| {
            r.enabled && m.category == "automation" && m.automation_spec.is_some()
        })
        .map(|(m, r, _)| (m, r))
        .collect();

    if active_auto.is_empty() {
        return;
    }

    let ent = db.load_enterprise_settings();

    for (manifest, rec) in active_auto {
        let Some(spec) = manifest.automation_spec.as_ref() else {
            continue;
        };
        let only_with_code = rec
            .settings
            .get("onlyWithCode")
            .and_then(|v| v.as_bool())
            .unwrap_or(spec.only_with_code);
        let kw_filter = rec
            .settings
            .get("keywordFilter")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();

        let mut did_run = false;
        for msg in new_messages {
            let has_code_or_link =
                !msg.matched_values.is_empty() || !msg.action_links.is_empty();
            if only_with_code && !has_code_or_link {
                continue;
            }
            if !kw_filter.is_empty() {
                let hay = format!("{} {} {}", msg.sender, msg.sender_name, msg.subject)
                    .to_ascii_lowercase();
                if !hay.contains(&kw_filter) {
                    continue;
                }
            }

            let push_msg = WebhookPushMessage {
                account_email: account.email.clone(),
                sender: if msg.sender_name.is_empty() {
                    msg.sender.clone()
                } else {
                    format!("{} <{}>", msg.sender_name, msg.sender)
                },
                subject: msg.subject.clone(),
                primary_code: msg.matched_values.first().cloned().unwrap_or_default(),
                all_matches: msg.matched_values.clone(),
                primary_link: msg.action_links.first().cloned(),
                is_test: false,
            };

            match spec.mode.as_str() {
                "telegram_bot" => {
                    let bot_token = rec
                        .settings
                        .get("botToken")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    let chat_id = rec
                        .settings
                        .get("chatId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    if bot_token.is_empty() || chat_id.is_empty() {
                        continue;
                    }
                    let wh = WebhookConfig {
                        webhook_id: None,
                        name: manifest.name.clone(),
                        platform: "telegram".to_string(),
                        url: bot_token.to_string(),
                        secret: String::new(),
                        has_secret: false,
                        chat_id: chat_id.to_string(),
                        push_all_codes: true,
                        enabled: true,
                    };
                    if let Err(e) =
                        push_formatted_webhook(&wh, &ent.webhook_hosts, &push_msg).await
                    {
                        logger.warn(format!("插件 [{}] 推送失败: {e}", manifest.name));
                    } else {
                        did_run = true;
                    }
                }
                "im_webhook" => {
                    let platform = rec
                        .settings
                        .get("platform")
                        .and_then(|v| v.as_str())
                        .unwrap_or("feishu")
                        .trim();
                    let url = rec
                        .settings
                        .get("webhookUrl")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    if url.is_empty() {
                        continue;
                    }
                    let wh = WebhookConfig {
                        webhook_id: None,
                        name: manifest.name.clone(),
                        platform: platform.to_string(),
                        url: url.to_string(),
                        secret: String::new(),
                        has_secret: false,
                        chat_id: String::new(),
                        push_all_codes: true,
                        enabled: true,
                    };
                    if let Err(e) =
                        push_formatted_webhook(&wh, &ent.webhook_hosts, &push_msg).await
                    {
                        logger.warn(format!("插件 [{}] 群推送失败: {e}", manifest.name));
                    } else {
                        did_run = true;
                    }
                }
                "local_ledger" => {
                    let fmt = rec
                        .settings
                        .get("format")
                        .and_then(|v| v.as_str())
                        .unwrap_or("csv");
                    let base = sanitize_export_basename(
                        rec.settings
                            .get("fileName")
                            .and_then(|v| v.as_str())
                            .unwrap_or("otp-realtime-ledger"),
                    );
                    let _ = fs::create_dir_all(&paths.plugin_exports_dir);
                    if fmt == "jsonl" {
                        let out_path = paths.plugin_exports_dir.join(format!("{base}.jsonl"));
                        let line = json!({
                            "timestamp": Utc::now().to_rfc3339(),
                            "accountEmail": account.email,
                            "sender": push_msg.sender,
                            "subject": push_msg.subject,
                            "primaryCode": push_msg.primary_code,
                            "allCodes": push_msg.all_matches,
                            "primaryLink": push_msg.primary_link,
                        })
                        .to_string();
                        if let Ok(mut f) = OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(&out_path)
                        {
                            let _ = writeln!(f, "{line}");
                            did_run = true;
                        }
                    } else {
                        let out_path = paths.plugin_exports_dir.join(format!("{base}.csv"));
                        let need_header = !out_path.exists()
                            || fs::metadata(&out_path).map(|m| m.len() == 0).unwrap_or(true);
                        if let Ok(mut f) = OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(&out_path)
                        {
                            if need_header {
                                let _ = f.write_all(b"\xEF\xBB\xBF");
                                let _ = writeln!(
                                    f,
                                    "记录时间,收件邮箱,发件人,邮件主题,首选验证码,全部提取码,验证链接"
                                );
                            }
                            let row = [
                                csv_escape_cell(&Utc::now().to_rfc3339()),
                                csv_escape_cell(&account.email),
                                csv_escape_cell(&push_msg.sender),
                                csv_escape_cell(&push_msg.subject),
                                csv_escape_cell(&push_msg.primary_code),
                                csv_escape_cell(&push_msg.all_matches.join(" | ")),
                                csv_escape_cell(
                                    push_msg.primary_link.as_deref().unwrap_or(""),
                                ),
                            ]
                            .join(",");
                            let _ = writeln!(f, "{row}");
                            did_run = true;
                        }
                    }
                }
                _ => {}
            }
        }

        if did_run {
            record_plugin_execution(db, &manifest.id);
        }
    }
}
