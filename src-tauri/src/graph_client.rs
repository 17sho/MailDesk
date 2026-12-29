use crate::domain::{
    AccountStatus, CreateOutlookServerRuleRequest, EmailAccount, FetchRequest, MailAttachment,
    MailFolder, OutgoingDraft, OutlookRulesSnapshot, OutlookServerRule, ParsedMailMessage,
    PostAction, ProxyConfig, SendStatus,
};
use crate::mail_parser::{
    clean_message_text, extract_matches, html_to_text, repair_mojibake, safe_attachment_filename,
    MAX_ATTACHMENT_COUNT, MAX_RAW_MESSAGE_SIZE,
};
use crate::net_proxy::build_http_client;
use crate::oauth::{
    exchange_refresh_token_tracked, get_account_oauth_mutex, get_cached_oauth_token_with_cred,
    invalidate_cached_oauth_token, is_oauth_transient_or_rate_limited, oauth_account_lock_key,
    record_rotated_rt_for_account, resolve_effective_oauth_credentials,
    store_cached_oauth_token_with_cred, OAuthTokenExchange, OAuthUsage,
};
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::time::Duration;
use uuid::Uuid;

const GRAPH_ROOT: &str = "https://graph.microsoft.com/v1.0";
const GRAPH_MAX_SIMPLE_ATTACHMENT_BYTES: usize = 3 * 1024 * 1024;

/// 按 RFC 3986 标准对 URL 路径段进行百分号编码（仅保留 A-Za-z0-9-._~，空格编码为 %20 而绝不使用 +）
pub(crate) fn encode_graph_path_segment(seg: &str) -> String {
    let mut out = String::with_capacity(seg.len());
    for &b in seg.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

/// 将用户输入的文件夹名称（支持自定义 displayName、Graph folder ID 或中英文标准别名）映射为真实 Graph 文件夹 ID 与显示标签
pub(crate) fn resolve_graph_folder_target(
    raw_folder: &str,
    remote_folders: &[MailFolder],
) -> (String, String) {
    let trimmed = raw_folder.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("inbox") {
        return ("inbox".to_string(), "INBOX".to_string());
    }

    if let Some(found) = remote_folders.iter().find(|f| {
        f.name.eq_ignore_ascii_case(trimmed) || f.display_name.eq_ignore_ascii_case(trimmed)
    }) {
        if crate::domain::classify_folder_kind(&found.display_name) == "inbox"
            && (trimmed == "收件箱" || found.display_name.eq_ignore_ascii_case("inbox"))
        {
            return (found.name.clone(), "INBOX".to_string());
        }
        return (found.name.clone(), found.display_name.clone());
    }

    let low = trimmed.to_lowercase();
    let well_known_id = match low.as_str() {
        "收件箱" => Some(("inbox", "INBOX")),
        "junkemail" | "junk" | "junk email" | "spam" | "垃圾邮件" => {
            Some(("junkemail", trimmed))
        }
        "sentitems" | "sent" | "sent items" | "sent messages" | "已发送" | "已发送邮件" => {
            Some(("sentitems", trimmed))
        }
        "deleteditems" | "deleted items" | "trash" | "已删除" | "已删除邮件" => {
            Some(("deleteditems", trimmed))
        }
        "drafts" | "草稿" | "草稿箱" => Some(("drafts", trimmed)),
        "archive" | "归档" | "存档" => Some(("archive", trimmed)),
        "outbox" | "发件箱" => Some(("outbox", trimmed)),
        _ => None,
    };

    if let Some((wk_id, label)) = well_known_id {
        (wk_id.to_string(), label.to_string())
    } else {
        (trimmed.to_string(), trimmed.to_string())
    }
}

fn is_special_graph_folder(folder: &MailFolder) -> bool {
    crate::domain::classify_folder_kind(&folder.name) == "junk"
        || crate::domain::classify_folder_kind(&folder.display_name) == "junk"
}

fn is_sent_graph_folder(folder: &MailFolder) -> bool {
    crate::domain::classify_folder_kind(&folder.name) == "sent"
        || crate::domain::classify_folder_kind(&folder.display_name) == "sent"
}

pub fn classify_graph_status(status_code: u16, msg: &str) -> (AccountStatus, String) {
    match status_code {
        401 => (AccountStatus::AuthFailed, format!("Graph 令牌无效或已过期: {msg}")),
        403 => (AccountStatus::Blocked, format!("Graph 权限不足或访问被拒: {msg}")),
        429 => (AccountStatus::RateLimited, format!("Graph 服务限流 (429): {msg}")),
        408 | 504 => (AccountStatus::Timeout, format!("Graph 请求超时 ({status_code}): {msg}")),
        s if s >= 500 => (
            AccountStatus::NetworkError,
            format!("Graph 服务端异常 ({s}): {msg}"),
        ),
        _ => (AccountStatus::UnknownError, msg.to_string()),
    }
}

pub async fn test_graph_connection(
    account: &EmailAccount,
    proxy: Option<&ProxyConfig>,
) -> Result<String, String> {
    let (ex, from_cache) = exchange_refresh_token_tracked(account, OAuthUsage::Graph, proxy).await?;
    let mut token = ex.access_token;
    let client = build_http_client(proxy, 20)?;
    // 注意：绝不探测 `/me`（需要额外的 `User.Read` 权限，而绝大多数 Outlook 邮件 OAuth 令牌仅授予 `Mail.Read`），
    // 直接对收件箱或邮件文件夹列表做极轻量单字段探测，与真实收件权限 100% 一致
    let mut first_res = graph_get_json(
        &client,
        &token,
        &format!("{GRAPH_ROOT}/me/mailFolders/inbox?$select=id"),
    )
    .await;
    if let Err(ref e) = first_res {
        if e.contains("HTTP 401") {
            invalidate_cached_oauth_token(account.account_id, &account.email);
            if from_cache {
                let (fresh_ex, _) =
                    exchange_refresh_token_tracked(account, OAuthUsage::Graph, proxy).await?;
                token = fresh_ex.access_token;
                first_res = graph_get_json(
                    &client,
                    &token,
                    &format!("{GRAPH_ROOT}/me/mailFolders/inbox?$select=id"),
                )
                .await;
            }
        }
    }
    match first_res {
        Ok(_) => Ok("Microsoft Graph 连接成功".to_string()),
        Err(e) if e.contains("HTTP 404") => {
            graph_get_json(
                &client,
                &token,
                &format!("{GRAPH_ROOT}/me/mailFolders?$top=1&$select=id"),
            )
            .await?;
            Ok("Microsoft Graph 连接成功".to_string())
        }
        Err(e) => Err(e),
    }
}

const GRAPH_GET_MAX_RETRIES: usize = 2;
const GRAPH_RETRY_AFTER_DEFAULT_SECS: u64 = 2;
const GRAPH_RETRY_AFTER_MAX_SECS: u64 = 5;

/// 解析 Graph API `Retry-After` 响应头退避秒数（缺失或非数字时默认 2 秒，上限钳制 5 秒）
pub(crate) fn parse_graph_retry_after_secs(headers: &reqwest::header::HeaderMap) -> u64 {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|secs| secs.clamp(1, GRAPH_RETRY_AFTER_MAX_SECS))
        .unwrap_or(GRAPH_RETRY_AFTER_DEFAULT_SECS)
}

async fn graph_get_json(
    client: &reqwest::Client,
    token: &str,
    url: &str,
) -> Result<Value, String> {
    for attempt in 0..=GRAPH_GET_MAX_RETRIES {
        let resp = client
            .get(url)
            .bearer_auth(token)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| format!("请求 Graph 接口失败: {e}"))?;
        let status = resp.status();
        let status_u16 = status.as_u16();
        if (status_u16 == 429 || status_u16 == 503) && attempt < GRAPH_GET_MAX_RETRIES {
            let delay_secs = parse_graph_retry_after_secs(resp.headers());
            tokio::time::sleep(Duration::from_secs(delay_secs)).await;
            continue;
        }
        let payload: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        if !status.is_success() {
            let code = payload
                .get("error")
                .and_then(|e| e.get("code"))
                .and_then(|c| c.as_str())
                .unwrap_or("");
            if status_u16 == 429 {
                return Err(format!("Graph HTTP 429 {code} (请求过于频繁被限流)"));
            }
            if (500..=599).contains(&status_u16) {
                return Err(format!("Graph HTTP {status_u16} {code} (服务端暂时不可用)"));
            }
            return Err(format!("Graph HTTP {status_u16} {code}"));
        }
        return Ok(payload);
    }
    unreachable!()
}

async fn list_graph_folders(
    client: &reqwest::Client,
    token: &str,
) -> Result<Vec<MailFolder>, String> {
    let payload = graph_get_json(
        client,
        token,
        &format!("{GRAPH_ROOT}/me/mailFolders?$top=100"),
    )
    .await?;
    let mut out = Vec::new();
    if let Some(arr) = payload.get("value").and_then(|v| v.as_array()) {
        for item in arr {
            let id = item.get("id").and_then(|v| v.as_str()).unwrap_or("");
            let disp = item
                .get("displayName")
                .and_then(|v| v.as_str())
                .unwrap_or(id);
            if !id.is_empty() {
                out.push(MailFolder {
                    name: id.to_string(),
                    display_name: disp.to_string(),
                    flags: Vec::new(),
                });
            }
        }
    }
    Ok(out)
}

pub async fn fetch_graph_account(
    account: &EmailAccount,
    request: &FetchRequest,
    known_ids: &HashSet<(String, String)>,
    proxy: Option<&ProxyConfig>,
) -> Result<Vec<ParsedMailMessage>, String> {
    let (ex, mut can_retry_cached_token) =
        exchange_refresh_token_tracked(account, OAuthUsage::Graph, proxy).await?;
    let mut token = ex.access_token;
    let client = build_http_client(proxy, 25)?;

    let all_remote_folders = match list_graph_folders(&client, &token).await {
        Ok(list) => list,
        Err(e) if e.contains("HTTP 401") => {
            invalidate_cached_oauth_token(account.account_id, &account.email);
            if can_retry_cached_token {
                can_retry_cached_token = false;
                let (fresh_ex, _) =
                    exchange_refresh_token_tracked(account, OAuthUsage::Graph, proxy).await?;
                token = fresh_ex.access_token;
                match list_graph_folders(&client, &token).await {
                    Ok(list) => list,
                    Err(retry_e) if is_oauth_transient_or_rate_limited(&retry_e) => {
                        return Err(format!("读取 Graph 邮件目录失败 ({retry_e})"));
                    }
                    Err(_) => Vec::new(),
                }
            } else {
                Vec::new()
            }
        }
        Err(e) if is_oauth_transient_or_rate_limited(&e) => {
            return Err(format!("读取 Graph 邮件目录失败 ({e})"));
        }
        Err(_) => Vec::new(),
    };

    let mut folders: Vec<(String, String)> = if request.folders.is_empty() {
        vec![("inbox".to_string(), "INBOX".to_string())]
    } else {
        let mut mapped = Vec::new();
        for f in &request.folders {
            let (fid, flabel) = resolve_graph_folder_target(f, &all_remote_folders);
            if !mapped.iter().any(|(r, l): &(String, String)| {
                r.eq_ignore_ascii_case(&fid) || l.eq_ignore_ascii_case(&flabel)
            }) {
                mapped.push((fid, flabel));
            }
        }
        if mapped.is_empty() {
            vec![("inbox".to_string(), "INBOX".to_string())]
        } else {
            mapped
        }
    };

    if request.include_special_folders {
        let mut added_junk = false;
        for candidate in &all_remote_folders {
            if is_special_graph_folder(candidate) {
                added_junk = true;
                if !folders.iter().any(|(r, l)| {
                    r.eq_ignore_ascii_case(&candidate.name)
                        || l.eq_ignore_ascii_case(&candidate.display_name)
                }) {
                    folders.push((candidate.name.clone(), candidate.display_name.clone()));
                }
            }
        }
        if !added_junk
            && !folders
                .iter()
                .any(|(r, _)| r.eq_ignore_ascii_case("junkemail"))
        {
            folders.push(("junkemail".to_string(), "Junk Email".to_string()));
        }
    }

    if request.include_sent_folders {
        let mut added_sent = false;
        for candidate in &all_remote_folders {
            if is_sent_graph_folder(candidate) {
                added_sent = true;
                if !folders.iter().any(|(r, l)| {
                    r.eq_ignore_ascii_case(&candidate.name)
                        || l.eq_ignore_ascii_case(&candidate.display_name)
                }) {
                    folders.push((candidate.name.clone(), candidate.display_name.clone()));
                }
            }
        }
        if !added_sent
            && !folders
                .iter()
                .any(|(r, _)| r.eq_ignore_ascii_case("sentitems"))
        {
            folders.push(("sentitems".to_string(), "Sent Items".to_string()));
        }
    }

    let unlimited = request.max_messages == 0;
    let cutoff_iso = if request.recent_days > 0 {
        Some(
            (chrono::Utc::now()
                - chrono::Duration::days(i64::from(request.recent_days.clamp(1, 3650))))
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string(),
        )
    } else {
        None
    };
    let select_fields = if request.headers_only {
        "id,internetMessageId,subject,from,toRecipients,ccRecipients,receivedDateTime,bodyPreview,internetMessageHeaders,hasAttachments"
    } else {
        "id,internetMessageId,subject,from,toRecipients,ccRecipients,receivedDateTime,body,bodyPreview,internetMessageHeaders,hasAttachments"
    };
    let mut collected = Vec::new();
    let mut any_folder_succeeded = false;

    for (folder_ref, folder_label) in folders {
        // 每个文件夹独立享有 max_messages 配额，保证垃圾箱与已发送必定被拉取
        let mut collected_in_folder = 0usize;
        let mut scanned_in_folder = 0usize;
        let mut known_seen_in_folder = 0usize;
        let folder_id = encode_graph_path_segment(&folder_ref);
        let top = if unlimited {
            50
        } else {
            request.max_messages.clamp(1, 50)
        };
        let filter_clause = match cutoff_iso.as_ref() {
            Some(iso) => format!("&$filter=receivedDateTime%20ge%20{iso}"),
            None => String::new(),
        };
        let mut next_url = format!(
            "{GRAPH_ROOT}/me/mailFolders/{folder_id}/messages?$top={top}&$select={select_fields}{filter_clause}&$orderby=receivedDateTime%20desc"
        );
        let mut seen_urls = HashSet::new();
        let folder_lower = folder_label.to_lowercase();

        while !next_url.is_empty()
            && (unlimited
                || (collected_in_folder < request.max_messages
                    && (request.max_messages > known_seen_in_folder || collected_in_folder > 0)))
        {
            if !seen_urls.insert(next_url.clone()) {
                break;
            }
            let mut page_res = graph_get_json(&client, &token, &next_url).await;
            if let Err(ref e) = page_res {
                if e.contains("HTTP 401") {
                    invalidate_cached_oauth_token(account.account_id, &account.email);
                    if can_retry_cached_token {
                        can_retry_cached_token = false;
                        if let Ok((fresh_ex, _)) =
                            exchange_refresh_token_tracked(account, OAuthUsage::Graph, proxy).await
                        {
                            token = fresh_ex.access_token;
                            page_res = graph_get_json(&client, &token, &next_url).await;
                        }
                    }
                }
            }
            let payload = match page_res {
                Ok(p) => {
                    any_folder_succeeded = true;
                    p
                }
                Err(e) => {
                    let is_inbox = folder_id.eq_ignore_ascii_case("inbox")
                        || folder_label.eq_ignore_ascii_case("INBOX");
                    let is_transient = is_oauth_transient_or_rate_limited(&e);
                    if is_inbox || e.contains("HTTP 401") {
                        return Err(format!("读取 Graph 收件箱失败 ({e})"));
                    }
                    if is_transient && collected.is_empty() && !any_folder_succeeded {
                        return Err(format!("读取 Graph 目录 {folder_label} 失败 ({e})"));
                    }
                    if is_transient {
                        eprintln!(
                            "[MailDesk Graph] 账号 {} 读取目录 {} 在退避重试后仍受限流或服务端异常影响，已保留此前收取的 {} 封邮件: {}",
                            account.email,
                            folder_label,
                            collected.len(),
                            e
                        );
                    }
                    break;
                }
            };
            let mut page_new_count = 0usize;
            let mut page_item_count = 0usize;

            if let Some(items) = payload.get("value").and_then(|v| v.as_array()) {
                page_item_count = items.len();
                for item in items {
                    let msg_id = item.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    if msg_id.is_empty() {
                        continue;
                    }
                    scanned_in_folder += 1;
                    let internet_msg_id = item
                        .get("internetMessageId")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    let is_known =
                        known_ids.contains(&(folder_lower.clone(), msg_id.to_string()))
                            || (!internet_msg_id.is_empty()
                                && known_ids.contains(&(
                                    folder_lower.clone(),
                                    internet_msg_id.to_string(),
                                )));
                    if is_known {
                        known_seen_in_folder += 1;
                        continue;
                    }
                    let mut parsed = parse_graph_message_item(
                        &client,
                        &token,
                        item,
                        &folder_label,
                        request,
                    )
                    .await;

                    if request.rescue_junk_to_inbox
                        && crate::protocols_mail::is_true_junk_folder_name(&folder_label)
                    {
                        if let Ok(Some(new_id)) =
                            move_graph_message_to_inbox(&client, &token, msg_id).await
                        {
                            parsed.folder = "INBOX".to_string();
                            if !new_id.is_empty() {
                                parsed.transport_id = new_id;
                            }
                        }
                    } else if !parsed.matched_values.is_empty()
                        && request.post_action != PostAction::None
                        && request.confirmed_actions
                    {
                        let _ = apply_graph_post_action(
                            &client,
                            &token,
                            msg_id,
                            request.post_action,
                            &request.action_target_folder,
                            &all_remote_folders,
                        )
                        .await;
                    }

                    collected.push(parsed);
                    collected_in_folder += 1;
                    page_new_count += 1;
                    if !unlimited && collected_in_folder >= request.max_messages {
                        break;
                    }
                }
            }

            if page_item_count == 0 {
                break;
            }
            // 仅当整页没有任何新邮件且已扫描深度达到请求上限时提前终止分页，确保调大 max_messages 或无限拉取时能继续回溯第 2、3… 页历史邮件
            if page_new_count == 0 && !unlimited && scanned_in_folder >= request.max_messages {
                break;
            }
            next_url = payload
                .get("@odata.nextLink")
                .and_then(|v| v.as_str())
                .filter(|u| u.starts_with(GRAPH_ROOT))
                .unwrap_or("")
                .to_string();
        }
    }

    Ok(collected)
}

async fn parse_graph_message_item(
    client: &reqwest::Client,
    token: &str,
    item: &Value,
    folder_label: &str,
    request: &FetchRequest,
) -> ParsedMailMessage {
    let msg_id = item
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let subject = item
        .get("subject")
        .and_then(|v| v.as_str())
        .map(repair_mojibake)
        .unwrap_or_default();

    let from_obj = item
        .get("from")
        .and_then(|f| f.get("emailAddress"));
    let sender_name = from_obj
        .and_then(|e| e.get("name"))
        .and_then(|v| v.as_str())
        .map(repair_mojibake)
        .unwrap_or_default();
    let sender = from_obj
        .and_then(|e| e.get("address"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();

    let mut recipients = Vec::new();
    for field in ["toRecipients", "ccRecipients"] {
        if let Some(arr) = item.get(field).and_then(|v| v.as_array()) {
            for r in arr {
                if let Some(addr) = r
                    .get("emailAddress")
                    .and_then(|e| e.get("address"))
                    .and_then(|v| v.as_str())
                {
                    let low = addr.trim().to_lowercase();
                    if !low.is_empty() && !recipients.contains(&low) {
                        recipients.push(low);
                    }
                }
            }
        }
    }

    let mut catch_all = String::new();
    if let Some(hdrs) = item.get("internetMessageHeaders").and_then(|v| v.as_array()) {
        for h in hdrs {
            let hname = h.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if hname.eq_ignore_ascii_case("x-original-to")
                || hname.eq_ignore_ascii_case("delivered-to")
            {
                if let Some(val) = h.get("value").and_then(|v| v.as_str()) {
                    if let Some(clean) = crate::mail_parser::extract_clean_header_email(val) {
                        catch_all = clean;
                        break;
                    }
                }
            }
        }
    }
    if catch_all.is_empty() {
        catch_all = recipients.first().cloned().unwrap_or_default();
    }

    let received_at = item
        .get("receivedDateTime")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let body_obj = item.get("body");
    let preview_str = item
        .get("bodyPreview")
        .and_then(|v| v.as_str())
        .map(repair_mojibake)
        .unwrap_or_default();
    let content_type = body_obj
        .and_then(|b| b.get("contentType"))
        .and_then(|v| v.as_str())
        .unwrap_or("text");
    let raw_content: String = if request.headers_only {
        preview_str.clone()
    } else {
        body_obj
            .and_then(|b| b.get("content"))
            .and_then(|v| v.as_str())
            .unwrap_or(&preview_str)
            .chars()
            .take(2_000_000)
            .collect()
    };

    let has_attachments = item
        .get("hasAttachments")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let attachments = if !request.headers_only
        && (has_attachments || raw_content.to_ascii_lowercase().contains("cid:"))
    {
        fetch_graph_attachments(client, token, &msg_id)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let (text_body, html_body) = if !request.headers_only && content_type.eq_ignore_ascii_case("html") {
        let repaired = repair_mojibake(&raw_content);
        (html_to_text(&repaired), repaired)
    } else {
        (clean_message_text(&raw_content), String::new())
    };

    let combined = format!("{subject}\n{text_body}");
    let matched_values =
        extract_matches(&combined, &request.keywords, &request.custom_pattern).unwrap_or_default();
    let action_links =
        crate::mail_parser::extract_action_links(&subject, &text_body, &html_body);

    let internet_msg_id = item
        .get("internetMessageId")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let provider_message_id = if !internet_msg_id.is_empty() {
        internet_msg_id.to_string()
    } else {
        msg_id.clone()
    };

    ParsedMailMessage {
        provider_message_id,
        transport_id: msg_id,
        folder: folder_label.to_string(),
        subject,
        sender,
        sender_name,
        recipients,
        catch_all_recipient: catch_all,
        received_at,
        text_body,
        web_html_body: html_body.clone(),
        html_body,
        matched_values,
        action_links,
        attachments,
        raw_eml: Vec::new(),
        eml_path: String::new(),
    }
}

async fn fetch_graph_attachments(
    client: &reqwest::Client,
    token: &str,
    message_id: &str,
) -> Result<Vec<MailAttachment>, String> {
    let encoded_id = encode_graph_path_segment(message_id);
    // 注意：绝不在基类 /attachments 集合上拼装 $select=contentId,contentBytes，否则 Graph v1.0 会因派生属性不在基类 attachment 上而返回 HTTP 400
    let url = format!("{GRAPH_ROOT}/me/messages/{encoded_id}/attachments?$top=100");
    let payload = graph_get_json(client, token, &url).await?;
    let mut out = Vec::new();
    let mut used_names = HashSet::new();
    let mut retained = 0usize;

    if let Some(arr) = payload.get("value").and_then(|v| v.as_array()) {
        for item in arr.iter().take(MAX_ATTACHMENT_COUNT) {
            let aid = item
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let raw_name = item
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("attachment.bin");
            let filename = safe_attachment_filename(raw_name, &mut used_names);
            let ctype = item
                .get("contentType")
                .and_then(|v| v.as_str())
                .unwrap_or("application/octet-stream")
                .to_string();
            let cid = item
                .get("contentId")
                .and_then(|v| v.as_str())
                .map(|s| s.trim().trim_matches(&['<', '>'][..]).to_string())
                .unwrap_or_default();
            let is_inline = item
                .get("isInline")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);

            let decoded = item
                .get("contentBytes")
                .and_then(|v| v.as_str())
                .and_then(|b64| BASE64_STD.decode(b64.trim()).ok());
            let size = decoded
                .as_ref()
                .map(|b| b.len())
                .or_else(|| item.get("size").and_then(|v| v.as_u64()).map(|n| n as usize))
                .unwrap_or(0);

            let is_truncated = decoded
                .as_ref()
                .map(|b| retained + b.len() > MAX_RAW_MESSAGE_SIZE)
                .unwrap_or(true);
            let content = if !is_truncated {
                if let Some(b) = decoded {
                    retained += b.len();
                    Some(b)
                } else {
                    None
                }
            } else {
                None
            };

            out.push(MailAttachment {
                attachment_id: None,
                message_id: None,
                filename,
                content_type: ctype,
                size,
                content_id: cid,
                disposition: if is_inline {
                    "inline".to_string()
                } else {
                    "attachment".to_string()
                },
                provider_attachment_id: aid,
                content,
                is_truncated,
            });
        }
    }
    Ok(out)
}

pub async fn apply_graph_post_action(
    client: &reqwest::Client,
    token: &str,
    message_id: &str,
    action: PostAction,
    target_folder: &str,
    known_folders: &[MailFolder],
) -> Result<(), String> {
    let encoded_id = encode_graph_path_segment(message_id);
    match action {
        PostAction::None => Ok(()),
        PostAction::MarkRead => {
            client
                .patch(format!("{GRAPH_ROOT}/me/messages/{encoded_id}"))
                .bearer_auth(token)
                .json(&json!({ "isRead": true }))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        PostAction::Move => {
            let (dest_id, _) = resolve_graph_folder_target(target_folder, known_folders);
            client
                .post(format!("{GRAPH_ROOT}/me/messages/{encoded_id}/move"))
                .bearer_auth(token)
                .json(&json!({ "destinationId": dest_id }))
                .send()
                .await
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        PostAction::Delete => {
            client
                .delete(format!("{GRAPH_ROOT}/me/messages/{encoded_id}"))
                .bearer_auth(token)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            Ok(())
        }
    }
}

/// 在远端 Microsoft Graph 服务器上批量删除指定邮件
pub async fn delete_remote_graph_messages(
    account: &EmailAccount,
    graph_ids: &[String],
    proxy: Option<&ProxyConfig>,
) -> Result<usize, String> {
    if graph_ids.is_empty() {
        return Ok(0);
    }
    let (ex, mut can_retry_cached_token) =
        exchange_refresh_token_tracked(account, OAuthUsage::Graph, proxy).await?;
    let mut token = ex.access_token;
    let client = build_http_client(proxy, 20)?;
    let mut deleted = 0usize;
    let mut forbidden = false;

    for chunk in graph_ids.chunks(6) {
        let mut retry_chunk = false;
        let mut handles = Vec::with_capacity(chunk.len());
        for gid in chunk {
            let c = client.clone();
            let tok = token.clone();
            let encoded_id = encode_graph_path_segment(gid);
            handles.push((
                gid.clone(),
                tokio::spawn(async move {
                    c.delete(format!("{GRAPH_ROOT}/me/messages/{encoded_id}"))
                        .bearer_auth(&tok)
                        .send()
                        .await
                }),
            ));
        }
        let mut retry_ids = Vec::new();
        for (gid, h) in handles {
            if let Ok(Ok(resp)) = h.await {
                let code = resp.status().as_u16();
                if (200..300).contains(&code) || code == 404 {
                    deleted += 1;
                } else if code == 403 {
                    forbidden = true;
                } else if code == 401 {
                    invalidate_cached_oauth_token(account.account_id, &account.email);
                    if can_retry_cached_token {
                        retry_chunk = true;
                        retry_ids.push(gid);
                    }
                }
            }
        }
        if retry_chunk && can_retry_cached_token {
            can_retry_cached_token = false;
            if let Ok((fresh_ex, _)) =
                exchange_refresh_token_tracked(account, OAuthUsage::Graph, proxy).await
            {
                token = fresh_ex.access_token;
                for gid in retry_ids {
                    let encoded_id = encode_graph_path_segment(&gid);
                    if let Ok(resp) = client
                        .delete(format!("{GRAPH_ROOT}/me/messages/{encoded_id}"))
                        .bearer_auth(&token)
                        .send()
                        .await
                    {
                        let code = resp.status().as_u16();
                        if (200..300).contains(&code) || code == 404 {
                            deleted += 1;
                        } else if code == 403 {
                            forbidden = true;
                        }
                    }
                }
            }
        }
    }

    if deleted == 0 && forbidden {
        return Err("当前 Microsoft OAuth 令牌仅具只读 (Mail.Read) 权限，无法删除服务器原件".to_string());
    }
    Ok(deleted)
}

pub async fn send_via_graph(
    account: &EmailAccount,
    draft: &OutgoingDraft,
    proxy: Option<&ProxyConfig>,
) -> (SendStatus, String) {
    let (ex, from_cache) = match exchange_refresh_token_tracked(account, OAuthUsage::Graph, proxy).await {
        Ok(t) => t,
        Err(e) => {
            let st = if e.contains("429") || e.contains("限流") || e.contains("请求过于频繁") {
                SendStatus::RateLimited
            } else if is_oauth_transient_or_rate_limited(&e) {
                SendStatus::NetworkError
            } else {
                SendStatus::AuthFailed
            };
            return (st, e);
        }
    };
    let mut token = ex.access_token;
    let client = match build_http_client(proxy, 25) {
        Ok(c) => c,
        Err(e) => return (SendStatus::NetworkError, e),
    };

    let mut total_bytes = 0usize;
    let mut graph_attachments = Vec::new();
    for att in &draft.attachments {
        let bytes = if !att.content_base64.is_empty() {
            match BASE64_STD.decode(&att.content_base64) {
                Ok(b) => b,
                Err(_) => {
                    return (
                        SendStatus::ValidationError,
                        format!("附件 {} Base64 无效", att.filename),
                    )
                }
            }
        } else if !att.path.trim().is_empty() {
            match fs::read(att.path.trim()) {
                Ok(b) => b,
                Err(e) => {
                    return (
                        SendStatus::ValidationError,
                        format!("读取附件 {} 失败: {e}", att.filename),
                    )
                }
            }
        } else {
            Vec::new()
        };
        total_bytes += bytes.len();
        if bytes.len() > GRAPH_MAX_SIMPLE_ATTACHMENT_BYTES
            || total_bytes > GRAPH_MAX_SIMPLE_ATTACHMENT_BYTES
        {
            return (
                SendStatus::AttachmentTooLarge,
                "Microsoft Graph 直接发件的附件总大小不能超过 3 MB".to_string(),
            );
        }
        graph_attachments.push(json!({
            "@odata.type": "#microsoft.graph.fileAttachment",
            "name": att.filename,
            "contentType": if att.content_type.is_empty() { "application/octet-stream" } else { &att.content_type },
            "contentBytes": BASE64_STD.encode(&bytes),
        }));
    }

    let to_list: Vec<Value> = draft
        .to
        .iter()
        .map(|s| crate::protocols_mail::normalize_bare_email_addr(s))
        .filter(|s| !s.is_empty())
        .map(|s| json!({ "emailAddress": { "address": s } }))
        .collect();
    let cc_list: Vec<Value> = draft
        .cc
        .iter()
        .map(|s| crate::protocols_mail::normalize_bare_email_addr(s))
        .filter(|s| !s.is_empty())
        .map(|s| json!({ "emailAddress": { "address": s } }))
        .collect();
    let bcc_list: Vec<Value> = draft
        .bcc
        .iter()
        .map(|s| crate::protocols_mail::normalize_bare_email_addr(s))
        .filter(|s| !s.is_empty())
        .map(|s| json!({ "emailAddress": { "address": s } }))
        .collect();

    if to_list.is_empty() && cc_list.is_empty() && bcc_list.is_empty() {
        return (SendStatus::ValidationError, "收件人不能为空".to_string());
    }

    let (body_type, body_content) = if !draft.html_body.trim().is_empty() {
        ("HTML", draft.html_body.as_str())
    } else {
        ("Text", draft.text_body.as_str())
    };
    let tracking_id = Uuid::new_v4().to_string();

    let graph_importance = match draft.importance.trim().to_ascii_lowercase().as_str() {
        "high" => "high",
        "low" => "low",
        _ => "normal",
    };
    let reply_to_list: Vec<Value> = {
        let rt = crate::protocols_mail::normalize_bare_email_addr(&draft.reply_to);
        if !rt.is_empty() && rt.contains('@') {
            vec![json!({ "emailAddress": { "address": rt } })]
        } else {
            Vec::new()
        }
    };

    let mut msg_obj = json!({
        "subject": draft.subject,
        "importance": graph_importance,
        "body": {
            "contentType": body_type,
            "content": body_content,
        },
        "toRecipients": to_list,
        "ccRecipients": cc_list,
        "bccRecipients": bcc_list,
        "attachments": graph_attachments,
        "internetMessageHeaders": [
            {
                "name": "x-maildesk-tracking-id",
                "value": tracking_id,
            }
        ]
    });
    if !reply_to_list.is_empty() {
        if let Some(m) = msg_obj.as_object_mut() {
            m.insert("replyTo".to_string(), Value::Array(reply_to_list));
        }
    }

    let payload = json!({
        "message": msg_obj,
        "saveToSentItems": true
    });

    let mut resp = match client
        .post(format!("{GRAPH_ROOT}/me/sendMail"))
        .bearer_auth(&token)
        .header("client-request-id", &tracking_id)
        .header("return-client-request-id", "true")
        .json(&payload)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => return (SendStatus::NetworkError, format!("Graph 发件请求失败: {e}")),
    };

    if resp.status().as_u16() == 401 {
        invalidate_cached_oauth_token(account.account_id, &account.email);
        if from_cache {
            if let Ok((fresh_ex, _)) =
                exchange_refresh_token_tracked(account, OAuthUsage::Graph, proxy).await
            {
                token = fresh_ex.access_token;
                if let Ok(retry_resp) = client
                    .post(format!("{GRAPH_ROOT}/me/sendMail"))
                    .bearer_auth(&token)
                    .header("client-request-id", &tracking_id)
                    .header("return-client-request-id", "true")
                    .json(&payload)
                    .send()
                    .await
                {
                    resp = retry_resp;
                }
            }
        }
    }

    match resp.status().as_u16() {
        200..=299 => (SendStatus::Success, "Graph 邮件发送成功".to_string()),
        401 => (SendStatus::AuthFailed, "Graph 认证失败 (401)".to_string()),
        403 => (
            SendStatus::Blocked,
            "当前令牌缺少 Mail.Send 发件权限 (403)".to_string(),
        ),
        413 => (SendStatus::AttachmentTooLarge, "邮件体积超出 Graph 限制".to_string()),
        429 => (SendStatus::RateLimited, "Graph 发件触发频率限制 (429)".to_string()),
        code => (
            SendStatus::ProviderError,
            format!("Graph 发件失败 (HTTP {code})"),
        ),
    }
}

/// 将 Graph 垃圾箱单封邮件移回收件箱（返回移动后可能更新的新 message id）
pub async fn move_graph_message_to_inbox(
    client: &reqwest::Client,
    token: &str,
    message_id: &str,
) -> Result<Option<String>, String> {
    let encoded_id = encode_graph_path_segment(message_id);
    let resp = client
        .post(format!("{GRAPH_ROOT}/me/messages/{encoded_id}/move"))
        .bearer_auth(token)
        .json(&json!({ "destinationId": "inbox" }))
        .send()
        .await
        .map_err(|e| format!("Graph 移动邮件失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Graph move 返回 HTTP {}", resp.status().as_u16()));
    }
    let body: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    let new_id = body
        .get("id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    Ok(new_id)
}

/// 立即扫描当前 Outlook 账号 Graph 垃圾邮件箱并将邮件批量捞回收件箱
pub async fn rescue_graph_junk_to_inbox_now(
    account: &EmailAccount,
    proxy: Option<&ProxyConfig>,
) -> Result<usize, String> {
    let (ex, from_cache) =
        exchange_refresh_token_tracked(account, OAuthUsage::Graph, proxy).await?;
    let mut token = ex.access_token;
    let client = build_http_client(proxy, 25)?;
    let url = format!("{GRAPH_ROOT}/me/mailFolders/junkemail/messages?$top=100&$select=id");
    let mut list_res = graph_get_json(&client, &token, &url).await;
    if let Err(ref e) = list_res {
        if e.contains("HTTP 401") {
            invalidate_cached_oauth_token(account.account_id, &account.email);
            if from_cache {
                let (fresh_ex, _) =
                    exchange_refresh_token_tracked(account, OAuthUsage::Graph, proxy).await?;
                token = fresh_ex.access_token;
                list_res = graph_get_json(&client, &token, &url).await;
            }
        }
    }
    let payload = list_res?;
    let mut moved = 0usize;
    if let Some(items) = payload.get("value").and_then(|v| v.as_array()) {
        for item in items {
            let mid = item.get("id").and_then(|v| v.as_str()).unwrap_or("");
            if mid.is_empty() {
                continue;
            }
            if move_graph_message_to_inbox(&client, &token, mid).await.is_ok() {
                moved += 1;
            }
        }
    }
    Ok(moved)
}

// ======================== Outlook 云端收件箱规则与自动转发管理 ========================

async fn acquire_graph_rules_token(
    account: &EmailAccount,
    write_required: bool,
    proxy: Option<&ProxyConfig>,
) -> Result<(reqwest::Client, String, bool), (String, String)> {
    let account_key = oauth_account_lock_key(account.account_id, &account.email);
    let account_mutex = get_account_oauth_mutex(account.account_id, &account.email);
    let _account_guard = account_mutex.lock().await;

    let (cid_owned, mut active_rt, tenant_owned) = resolve_effective_oauth_credentials(account);
    let cid = cid_owned.trim();
    if cid.is_empty() || active_rt.trim().is_empty() {
        return Err((
            "error".to_string(),
            "当前账号未配置 Microsoft OAuth2 令牌，可使用“隔离代理内嵌登录”一键获取完整权限令牌"
                .to_string(),
        ));
    }
    let client = build_http_client(proxy, 20)
        .map_err(|e| ("error".to_string(), format!("初始化网络客户端失败: {e}")))?;
    let tenant = if tenant_owned.trim().is_empty() {
        "common"
    } else {
        tenant_owned.trim()
    };

    let primary_tag: &'static str = if write_required {
        "graph_rules_rw"
    } else {
        "graph_rules"
    };
    if let Some(cached) =
        get_cached_oauth_token_with_cred(&account_key, cid, tenant, &active_rt, "graph_rules_rw")
            .or_else(|| {
                if !write_required {
                    get_cached_oauth_token_with_cred(
                        &account_key,
                        cid,
                        tenant,
                        &active_rt,
                        "graph_rules",
                    )
                } else {
                    None
                }
            })
    {
        return Ok((client, cached.access_token, true));
    }

    let encoded_tenant = encode_graph_path_segment(tenant);
    let token_url = format!("https://login.microsoftonline.com/{encoded_tenant}/oauth2/v2.0/token");

    let candidate_scopes: &[&str] = if write_required {
        &[
            "https://graph.microsoft.com/MailboxSettings.ReadWrite https://graph.microsoft.com/Mail.ReadWrite offline_access",
            "https://graph.microsoft.com/.default offline_access",
            "",
        ]
    } else {
        &[
            "https://graph.microsoft.com/MailboxSettings.ReadWrite https://graph.microsoft.com/Mail.ReadWrite offline_access",
            "https://graph.microsoft.com/MailboxSettings.Read offline_access",
            "https://graph.microsoft.com/.default offline_access",
            "",
        ]
    };

    let mut last_kind = "error".to_string();
    let mut last_msg = "获取 Microsoft Graph 规则令牌失败".to_string();

    for scope in candidate_scopes {
        let mut form_vec = vec![
            ("client_id", cid),
            ("refresh_token", active_rt.as_str()),
            ("grant_type", "refresh_token"),
        ];
        if !scope.is_empty() {
            form_vec.push(("scope", *scope));
        }
        let Ok(resp) = client.post(&token_url).form(&form_vec).send().await else {
            continue;
        };
        let status = resp.status();
        let payload: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        let rotated_rt = payload
            .get("refresh_token")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(ref new_rt) = rotated_rt {
            let _ = record_rotated_rt_for_account(account, &active_rt, Some(new_rt.as_str()));
            crate::oauth::notify_token_rotation_hook_raw(
                account.account_id,
                Some(new_rt.as_str()),
                "microsoft_graph_rules",
            );
            active_rt = new_rt.clone();
        }
        if status.is_success() {
            if let Some(tok) = payload.get("access_token").and_then(|v| v.as_str()) {
                if !crate::oauth::is_jwt_strictly_exchange_imap_audience(tok) {
                    if rotated_rt.is_none() {
                        crate::oauth::notify_token_rotation_hook_raw(
                            account.account_id,
                            None,
                            "microsoft_graph_rules",
                        );
                    }
                    let expires_in = payload
                        .get("expires_in")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(3600)
                        .clamp(60, 86_400);
                    let ex = OAuthTokenExchange {
                        access_token: tok.to_string(),
                        expires_in,
                        rotated_refresh_token: rotated_rt,
                        channel: "microsoft_graph_rules",
                    };
                    let tag_to_store = if scope.contains("MailboxSettings.ReadWrite") {
                        "graph_rules_rw"
                    } else {
                        primary_tag
                    };
                    store_cached_oauth_token_with_cred(
                        &account_key,
                        cid,
                        tenant,
                        &active_rt,
                        tag_to_store,
                        &ex,
                    );
                    return Ok((client, tok.to_string(), false));
                }
                last_kind = "permission_required".to_string();
                last_msg = "当前令牌仅具有传统 IMAP 权限，不含 Graph 云端规则权限".to_string();
                continue;
            }
        } else {
            let err = payload
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            let desc = payload
                .get("error_description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            let code_u16 = status.as_u16();
            if code_u16 == 429 || status.is_server_error() {
                return Err((
                    "error".to_string(),
                    format!("OAuth 请求受限流或服务端暂时不可用 (HTTP {code_u16})"),
                ));
            }
            if matches!(
                err.as_str(),
                "invalid_scope" | "consent_required" | "interaction_required"
            ) || desc.contains("aadsts65001")
                || desc.contains("consent")
                || desc.contains("permission")
            {
                last_kind = "permission_required".to_string();
                last_msg = "当前令牌缺少 MailboxSettings 规则管理权限，请点击“隔离内嵌重新授权”升级权限"
                    .to_string();
            } else if matches!(err.as_str(), "invalid_grant" | "unauthorized_client") {
                return Err((
                    "auth_failed".to_string(),
                    format!("Microsoft OAuth2 令牌已失效 ({err})，请重新登录授权"),
                ));
            } else {
                last_msg = format!("获取令牌失败 ({err})");
            }
        }
    }

    Err((last_kind, last_msg))
}

pub fn parse_outlook_server_rule_json(rule: &Value) -> OutlookServerRule {
    let rule_id = rule
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let display_name = rule
        .get("displayName")
        .and_then(|v| v.as_str())
        .unwrap_or("未命名规则")
        .to_string();
    let sequence = rule.get("sequence").and_then(|v| v.as_i64()).unwrap_or(1);
    let is_enabled = rule
        .get("isEnabled")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let mut cond_parts = Vec::new();
    if let Some(conds) = rule.get("conditions").and_then(|v| v.as_object()) {
        if let Some(arr) = conds.get("senderContains").and_then(|v| v.as_array()) {
            let list: Vec<&str> = arr.iter().filter_map(|x| x.as_str()).collect();
            if !list.is_empty() {
                cond_parts.push(format!("发件人含: {}", list.join(", ")));
            }
        }
        if let Some(arr) = conds.get("subjectContains").and_then(|v| v.as_array()) {
            let list: Vec<&str> = arr.iter().filter_map(|x| x.as_str()).collect();
            if !list.is_empty() {
                cond_parts.push(format!("主题含: {}", list.join(", ")));
            }
        }
        if let Some(arr) = conds.get("bodyOrSubjectContains").and_then(|v| v.as_array()) {
            let list: Vec<&str> = arr.iter().filter_map(|x| x.as_str()).collect();
            if !list.is_empty() {
                cond_parts.push(format!("主题/正文含: {}", list.join(", ")));
            }
        }
        if let Some(arr) = conds.get("fromAddresses").and_then(|v| v.as_array()) {
            let list: Vec<String> = arr
                .iter()
                .filter_map(|x| {
                    x.get("emailAddress")
                        .and_then(|e| e.get("address"))
                        .and_then(|s| s.as_str())
                        .map(str::to_string)
                })
                .collect();
            if !list.is_empty() {
                cond_parts.push(format!("来自: {}", list.join(", ")));
            }
        }
    }
    let conditions_summary = if cond_parts.is_empty() {
        "全部收件箱来信".to_string()
    } else {
        cond_parts.join(" · ")
    };

    let mut act_parts = Vec::new();
    let mut forward_targets = Vec::new();
    let mut redirect_targets = Vec::new();
    let mut deletes_message = false;
    let mut marks_as_read = false;
    let mut moves_to_folder = String::new();
    let mut risk_reasons = Vec::new();

    if let Some(actions) = rule.get("actions") {
        let extract_addrs = |key: &str| -> Vec<String> {
            actions
                .get(key)
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|t| {
                            t.get("emailAddress")
                                .and_then(|e| e.get("address"))
                                .and_then(|v| v.as_str())
                                .map(|s| s.to_lowercase())
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        forward_targets = extract_addrs("forwardTo");
        if !forward_targets.is_empty() {
            let label = format!("自动转发至 {}", forward_targets.join(", "));
            act_parts.push(label.clone());
            risk_reasons.push(label);
        }
        redirect_targets = extract_addrs("redirectTo");
        if !redirect_targets.is_empty() {
            let label = format!("自动重定向至 {}", redirect_targets.join(", "));
            act_parts.push(label.clone());
            risk_reasons.push(label);
        }
        let fwd_att = extract_addrs("forwardAsAttachmentTo");
        if !fwd_att.is_empty() {
            let label = format!("附件形式转发至 {}", fwd_att.join(", "));
            act_parts.push(label.clone());
            risk_reasons.push(label);
            for a in fwd_att {
                if !forward_targets.contains(&a) {
                    forward_targets.push(a);
                }
            }
        }
        if actions.get("delete").and_then(|v| v.as_bool()) == Some(true)
            || actions.get("permanentDelete").and_then(|v| v.as_bool()) == Some(true)
        {
            deletes_message = true;
            act_parts.push("静默删除邮件".to_string());
            risk_reasons.push("自动静默删除收件箱邮件".to_string());
        }
        if actions.get("markAsRead").and_then(|v| v.as_bool()) == Some(true) {
            marks_as_read = true;
            act_parts.push("标为已读".to_string());
        }
        if let Some(mv) = actions
            .get("moveToFolder")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            moves_to_folder = mv.to_string();
            act_parts.push(format!("移至目录 ({mv})"));
            if mv.eq_ignore_ascii_case("deleteditems") || mv.eq_ignore_ascii_case("recoverableitemsdeletions") {
                risk_reasons.push("自动移入已删除邮件隐藏".to_string());
            }
        }
        if actions.get("stopProcessingRules").and_then(|v| v.as_bool()) == Some(true) {
            act_parts.push("停止后续规则".to_string());
        }
    }

    let actions_summary = if act_parts.is_empty() {
        "无特殊动作".to_string()
    } else {
        act_parts.join(" + ")
    };

    OutlookServerRule {
        rule_id,
        display_name,
        sequence,
        is_enabled,
        conditions_summary,
        actions_summary,
        forward_targets,
        redirect_targets,
        deletes_message,
        marks_as_read,
        moves_to_folder,
        is_risky: !risk_reasons.is_empty(),
        risk_reason: risk_reasons.join("；"),
    }
}

pub async fn list_outlook_server_rules(
    account: &EmailAccount,
    proxy: Option<&ProxyConfig>,
) -> OutlookRulesSnapshot {
    let (client, mut token, from_cache) = match acquire_graph_rules_token(account, false, proxy).await {
        Ok(triple) => triple,
        Err((kind, message)) => {
            return OutlookRulesSnapshot {
                kind,
                rules: Vec::new(),
                risky_count: 0,
                message,
            };
        }
    };

    let mut resp = match client
        .get(format!("{GRAPH_ROOT}/me/mailFolders/inbox/messageRules"))
        .bearer_auth(&token)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return OutlookRulesSnapshot {
                kind: "error".to_string(),
                rules: Vec::new(),
                risky_count: 0,
                message: format!("请求 Graph 收件箱规则失败: {e}"),
            };
        }
    };

    if resp.status().as_u16() == 401 {
        invalidate_cached_oauth_token(account.account_id, &account.email);
        if from_cache {
            if let Ok((retry_client, fresh_token, _)) =
                acquire_graph_rules_token(account, false, proxy).await
            {
                token = fresh_token;
                if let Ok(retry_resp) = retry_client
                    .get(format!("{GRAPH_ROOT}/me/mailFolders/inbox/messageRules"))
                    .bearer_auth(&token)
                    .send()
                    .await
                {
                    resp = retry_resp;
                }
            }
        }
    }

    match resp.status().as_u16() {
        403 => {
            return OutlookRulesSnapshot {
                kind: "permission_required".to_string(),
                rules: Vec::new(),
                risky_count: 0,
                message: "当前令牌缺少 MailboxSettings 规则权限 (403)，请点击“隔离内嵌重新授权”升级权限"
                    .to_string(),
            };
        }
        401 => {
            return OutlookRulesSnapshot {
                kind: "auth_failed".to_string(),
                rules: Vec::new(),
                risky_count: 0,
                message: "Microsoft Graph 认证失败 (401)".to_string(),
            };
        }
        code if !(200..300).contains(&code) => {
            return OutlookRulesSnapshot {
                kind: "error".to_string(),
                rules: Vec::new(),
                risky_count: 0,
                message: format!("读取收件箱规则返回 HTTP {code}"),
            };
        }
        _ => {}
    }

    let payload: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    let mut rules = Vec::new();
    if let Some(arr) = payload.get("value").and_then(|v| v.as_array()) {
        for item in arr {
            rules.push(parse_outlook_server_rule_json(item));
        }
    }
    let risky_count = rules.iter().filter(|r| r.is_risky).count();
    let message = if rules.is_empty() {
        "当前账号云端未设置任何收件箱规则，安全无异常".to_string()
    } else if risky_count > 0 {
        format!(
            "共读取到 {} 条云端规则，其中 {} 条包含自动转发或静默删信动作",
            rules.len(),
            risky_count
        )
    } else {
        format!("共读取到 {} 条常规云端规则，未发现转发或静默删信风险", rules.len())
    };

    OutlookRulesSnapshot {
        kind: "ok".to_string(),
        rules,
        risky_count,
        message,
    }
}

pub async fn create_outlook_server_rule(
    account: &EmailAccount,
    req: &CreateOutlookServerRuleRequest,
    proxy: Option<&ProxyConfig>,
) -> Result<OutlookServerRule, String> {
    let name = req.display_name.trim();
    if name.is_empty() {
        return Err("规则名称不能为空".to_string());
    }
    let (client, mut token, from_cache) = acquire_graph_rules_token(account, true, proxy)
        .await
        .map_err(|(_, msg)| msg)?;

    let mut conditions = serde_json::Map::new();
    let clean_senders: Vec<String> = req
        .sender_contains
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if !clean_senders.is_empty() {
        conditions.insert("senderContains".to_string(), json!(clean_senders));
    }
    let clean_subjects: Vec<String> = req
        .subject_contains
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if !clean_subjects.is_empty() {
        conditions.insert("subjectContains".to_string(), json!(clean_subjects));
    }

    let mut actions = serde_json::Map::new();
    let clean_fwd: Vec<Value> = req
        .forward_to
        .iter()
        .map(|s| s.trim())
        .filter(|s| s.contains('@'))
        .map(|addr| json!({ "emailAddress": { "address": addr } }))
        .collect();
    if !clean_fwd.is_empty() {
        actions.insert("forwardTo".to_string(), Value::Array(clean_fwd));
    }
    let clean_redir: Vec<Value> = req
        .redirect_to
        .iter()
        .map(|s| s.trim())
        .filter(|s| s.contains('@'))
        .map(|addr| json!({ "emailAddress": { "address": addr } }))
        .collect();
    if !clean_redir.is_empty() {
        actions.insert("redirectTo".to_string(), Value::Array(clean_redir));
    }
    if req.mark_as_read {
        actions.insert("markAsRead".to_string(), json!(true));
    }
    if req.move_to_inbox {
        actions.insert("moveToFolder".to_string(), json!("inbox"));
    }
    if req.stop_processing_rules {
        actions.insert("stopProcessingRules".to_string(), json!(true));
    }
    if actions.is_empty() {
        return Err("请至少配置一项规则执行动作（如转发邮箱、标为已读或移入收件箱）".to_string());
    }

    let body = json!({
        "displayName": name,
        "sequence": 1,
        "isEnabled": true,
        "conditions": Value::Object(conditions),
        "actions": Value::Object(actions),
    });

    let mut resp = client
        .post(format!("{GRAPH_ROOT}/me/mailFolders/inbox/messageRules"))
        .bearer_auth(&token)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("创建云端规则请求失败: {e}"))?;

    if resp.status().as_u16() == 401 {
        invalidate_cached_oauth_token(account.account_id, &account.email);
        if from_cache {
            if let Ok((retry_client, fresh_token, _)) =
                acquire_graph_rules_token(account, true, proxy).await
            {
                token = fresh_token;
                if let Ok(retry_resp) = retry_client
                    .post(format!("{GRAPH_ROOT}/me/mailFolders/inbox/messageRules"))
                    .bearer_auth(&token)
                    .json(&body)
                    .send()
                    .await
                {
                    resp = retry_resp;
                }
            }
        }
    }

    let status = resp.status();
    let payload: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        let detail = payload
            .get("error")
            .and_then(|e| e.get("message").or_else(|| e.get("code")))
            .and_then(|v| v.as_str())
            .unwrap_or("Graph 拒绝写入规则（若为旧只读令牌，请先用隔离内嵌登录重新授权）");
        return Err(format!("创建云端规则失败 (HTTP {}): {detail}", status.as_u16()));
    }
    Ok(parse_outlook_server_rule_json(&payload))
}

pub async fn delete_outlook_server_rule(
    account: &EmailAccount,
    rule_id: &str,
    proxy: Option<&ProxyConfig>,
) -> Result<(), String> {
    if rule_id.trim().is_empty() {
        return Err("规则 ID 不能为空".to_string());
    }
    let (client, mut token, from_cache) = acquire_graph_rules_token(account, true, proxy)
        .await
        .map_err(|(_, msg)| msg)?;
    let encoded_id = encode_graph_path_segment(rule_id.trim());
    let mut resp = client
        .delete(format!(
            "{GRAPH_ROOT}/me/mailFolders/inbox/messageRules/{encoded_id}"
        ))
        .bearer_auth(&token)
        .send()
        .await
        .map_err(|e| format!("删除云端规则请求失败: {e}"))?;

    if resp.status().as_u16() == 401 {
        invalidate_cached_oauth_token(account.account_id, &account.email);
        if from_cache {
            if let Ok((retry_client, fresh_token, _)) =
                acquire_graph_rules_token(account, true, proxy).await
            {
                token = fresh_token;
                if let Ok(retry_resp) = retry_client
                    .delete(format!(
                        "{GRAPH_ROOT}/me/mailFolders/inbox/messageRules/{encoded_id}"
                    ))
                    .bearer_auth(&token)
                    .send()
                    .await
                {
                    resp = retry_resp;
                }
            }
        }
    }

    if resp.status().is_success() || resp.status().as_u16() == 404 {
        Ok(())
    } else {
        let status = resp.status().as_u16();
        let payload: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        let detail = payload
            .get("error")
            .and_then(|e| e.get("message").or_else(|| e.get("code")))
            .and_then(|v| v.as_str())
            .unwrap_or("当前令牌缺少写权限，请使用隔离内嵌登录升级授权");
        Err(format!("删除云端规则失败 (HTTP {status}): {detail}"))
    }
}
