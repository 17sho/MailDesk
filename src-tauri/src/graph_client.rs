use crate::domain::{
    AccountStatus, EmailAccount, FetchRequest, MailAttachment, MailFolder, OutgoingDraft,
    ParsedMailMessage, PostAction, ProxyConfig, SendStatus,
};
use crate::mail_parser::{
    clean_message_text, extract_matches, html_to_text, repair_mojibake, safe_attachment_filename,
    MAX_ATTACHMENT_COUNT, MAX_RAW_MESSAGE_SIZE,
};
use crate::net_proxy::build_http_client;
use crate::oauth::{exchange_refresh_token, OAuthUsage};
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use uuid::Uuid;

const GRAPH_ROOT: &str = "https://graph.microsoft.com/v1.0";
const GRAPH_MAX_SIMPLE_ATTACHMENT_BYTES: usize = 3 * 1024 * 1024;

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
    let (token, _) = exchange_refresh_token(account, OAuthUsage::Graph, proxy).await?;
    let client = build_http_client(proxy, 20)?;
    // 注意：绝不探测 `/me`（需要额外的 `User.Read` 权限，而绝大多数 Outlook 邮件 OAuth 令牌仅授予 `Mail.Read`），
    // 直接对收件箱或邮件文件夹列表做极轻量单字段探测，与真实收件权限 100% 一致
    match graph_get_json(
        &client,
        &token,
        &format!("{GRAPH_ROOT}/me/mailFolders/inbox?$select=id"),
    )
    .await
    {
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

async fn graph_get_json(
    client: &reqwest::Client,
    token: &str,
    url: &str,
) -> Result<Value, String> {
    let resp = client
        .get(url)
        .bearer_auth(token)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| format!("请求 Graph 接口失败: {e}"))?;
    let status = resp.status();
    let payload: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        let code = payload
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(|c| c.as_str())
            .unwrap_or("");
        return Err(format!("Graph HTTP {} {code}", status.as_u16()));
    }
    Ok(payload)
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
    let (token, _) = exchange_refresh_token(account, OAuthUsage::Graph, proxy).await?;
    let client = build_http_client(proxy, 25)?;

    let mut folders: Vec<(String, String)> = if request.folders.is_empty() {
        vec![("INBOX".to_string(), "INBOX".to_string())]
    } else {
        request
            .folders
            .iter()
            .map(|f| (f.clone(), f.clone()))
            .collect()
    };

    let all_remote_folders = list_graph_folders(&client, &token).await.unwrap_or_default();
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
        if !added_junk {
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
        if !added_sent {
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
        "id,subject,from,toRecipients,receivedDateTime,bodyPreview,internetMessageHeaders,hasAttachments"
    } else {
        "id,subject,from,toRecipients,receivedDateTime,body,bodyPreview,internetMessageHeaders,hasAttachments"
    };
    let mut collected = Vec::new();

    for (folder_ref, folder_label) in folders {
        // 每个文件夹独立享有 max_messages 配额，保证垃圾箱与已发送必定被拉取
        let mut folder_remaining = request.max_messages;
        let folder_id = if folder_ref.eq_ignore_ascii_case("inbox") {
            "inbox".to_string()
        } else if folder_ref.eq_ignore_ascii_case("junkemail") {
            "junkemail".to_string()
        } else if folder_ref.eq_ignore_ascii_case("sentitems") {
            "sentitems".to_string()
        } else {
            url::form_urlencoded::byte_serialize(folder_ref.as_bytes()).collect()
        };
        let top = if unlimited {
            50
        } else {
            folder_remaining.min(50)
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

        while !next_url.is_empty() && (unlimited || folder_remaining > 0) {
            if !seen_urls.insert(next_url.clone()) {
                break;
            }
            let Ok(payload) = graph_get_json(&client, &token, &next_url).await else {
                // 若某个特殊文件夹不存在或为空导致非 200，不中断其他文件夹
                if folder_id == "inbox" {
                    return Err("读取 Graph 收件箱失败".to_string());
                }
                break;
            };
            let mut page_had_known = false;

            if let Some(items) = payload.get("value").and_then(|v| v.as_array()) {
                for item in items {
                    let msg_id = item.get("id").and_then(|v| v.as_str()).unwrap_or("");
                    if msg_id.is_empty() {
                        continue;
                    }
                    if known_ids.contains(&(folder_lower.clone(), msg_id.to_string())) {
                        page_had_known = true;
                        continue;
                    }
                    let parsed = parse_graph_message_item(
                        &client,
                        &token,
                        item,
                        &folder_label,
                        request,
                    )
                    .await;

                    if !parsed.matched_values.is_empty()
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
                    if !unlimited {
                        folder_remaining = folder_remaining.saturating_sub(1);
                        if folder_remaining == 0 {
                            break;
                        }
                    }
                }
            }

            // Graph 按时间倒序返回，一旦当前页出现本地已缓存邮件，更早的分页无需再请求
            if page_had_known {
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
    if let Some(arr) = item.get("toRecipients").and_then(|v| v.as_array()) {
        for r in arr {
            if let Some(addr) = r
                .get("emailAddress")
                .and_then(|e| e.get("address"))
                .and_then(|v| v.as_str())
            {
                let low = addr.to_lowercase();
                if !recipients.contains(&low) {
                    recipients.push(low);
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
                    catch_all = val.trim().trim_matches(&['<', '>'][..]).to_lowercase();
                    break;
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

    ParsedMailMessage {
        provider_message_id: msg_id.clone(),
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
    let encoded_id: String =
        url::form_urlencoded::byte_serialize(message_id.as_bytes()).collect();
    let url = format!(
        "{GRAPH_ROOT}/me/messages/{encoded_id}/attachments?$top=100&$select=id,name,contentType,size,contentId,isInline,contentBytes"
    );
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
    let encoded_id: String =
        url::form_urlencoded::byte_serialize(message_id.as_bytes()).collect();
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
            let dest_id = known_folders
                .iter()
                .find(|f| {
                    f.name.eq_ignore_ascii_case(target_folder)
                        || f.display_name.eq_ignore_ascii_case(target_folder)
                })
                .map(|f| f.name.clone())
                .unwrap_or_else(|| target_folder.to_string());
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
    let (token, _) = exchange_refresh_token(account, OAuthUsage::Graph, proxy).await?;
    let client = build_http_client(proxy, 20)?;
    let mut deleted = 0usize;
    let mut forbidden = false;

    for chunk in graph_ids.chunks(6) {
        let mut handles = Vec::with_capacity(chunk.len());
        for gid in chunk {
            let c = client.clone();
            let tok = token.clone();
            let encoded_id: String =
                url::form_urlencoded::byte_serialize(gid.as_bytes()).collect();
            handles.push(tokio::spawn(async move {
                c.delete(format!("{GRAPH_ROOT}/me/messages/{encoded_id}"))
                    .bearer_auth(&tok)
                    .send()
                    .await
            }));
        }
        for h in handles {
            if let Ok(Ok(resp)) = h.await {
                let code = resp.status().as_u16();
                if (200..300).contains(&code) || code == 404 {
                    deleted += 1;
                } else if code == 403 {
                    forbidden = true;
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
    let (token, _) = match exchange_refresh_token(account, OAuthUsage::Graph, proxy).await {
        Ok(t) => t,
        Err(e) => return (SendStatus::AuthFailed, e),
    };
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
        .filter(|s| !s.trim().is_empty())
        .map(|s| json!({ "emailAddress": { "address": s.trim() } }))
        .collect();
    let cc_list: Vec<Value> = draft
        .cc
        .iter()
        .filter(|s| !s.trim().is_empty())
        .map(|s| json!({ "emailAddress": { "address": s.trim() } }))
        .collect();
    let bcc_list: Vec<Value> = draft
        .bcc
        .iter()
        .filter(|s| !s.trim().is_empty())
        .map(|s| json!({ "emailAddress": { "address": s.trim() } }))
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

    let payload = json!({
        "message": {
            "subject": draft.subject,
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
        },
        "saveToSentItems": true
    });

    let resp = match client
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
