use crate::config::{redact_text, AppLogger};
use crate::crypto::CredentialCipher;
use crate::db::Database;
use crate::domain::{
    AccountStatus, EmailAccount, MailAttachment, OutgoingDraft, ParsedMailMessage, ProtocolType,
    ProxyType, SecurityMode,
};
use crate::enterprise::{
    export_audit_report_zip, export_encrypted_backup_file, filter_messages_content,
    generate_totp_code, import_encrypted_backup_file, is_public_ip, sanitize_csv_cell,
    sniff_image_magic, validate_webhook_url,
};
use crate::importer::parse_import_text;
use crate::mail_parser::{
    extract_matches, parse_raw_email, prepare_email_web_document, safe_attachment_filename,
};
use crate::net_proxy::parse_proxy_lines;
use crate::protocols_mail::validate_and_build_mime;
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use tempfile::tempdir;

#[test]
fn test_dpapi_and_aes256_gcm_roundtrip() {
    let dir = tempdir().unwrap();
    let key_path = dir.path().join("master.key.dpapi");
    let cipher1 = CredentialCipher::load_or_create(&key_path).unwrap();
    let ct = cipher1.encrypt_text("my-super-secret-授权码-123").unwrap();
    assert!(ct.starts_with("v1:"));
    assert!(!ct.contains("super-secret"));

    // 重新加载 DPAPI 密钥文件验证持久化恢复
    let cipher2 = CredentialCipher::load_or_create(&key_path).unwrap();
    let plain = cipher2.decrypt_text(&ct).unwrap();
    assert_eq!(plain, "my-super-secret-授权码-123");
}

#[test]
fn test_redaction_rules_protect_credentials_and_emails() {
    let raw = r#"socks5://alice:pass123@1.2.3.4:1080 Authorization: Basic YWFh Bearer eyJhbGci password=secret99 C:\Users\李广杰\mail owner@example.com"#;
    let clean = redact_text(raw);
    assert!(!clean.contains("pass123"));
    assert!(!clean.contains("eyJhbGci"));
    assert!(!clean.contains("secret99"));
    assert!(!clean.contains("李广杰"));
    assert!(clean.contains("ow***@example.com"));
}

#[test]
fn test_smart_importer_handles_oauth_delimited_and_gmail_4x4() {
    let sample = "\
user1@qq.com----qqauthcode123
user2@outlook.com----oldpass----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C510_BAY.2.U.very_long_refresh_token_value_here
mygmail@gmail.com abcd efgh ijkl mnop
corp@mybiz.io----corppass----imap.mybiz.io----993----JBSWY3DPEHPK3PXP
";
    let rows = parse_import_text(sample).unwrap();
    assert_eq!(rows.len(), 4);

    assert!(rows[0].error.is_none());
    let a0 = rows[0].account.as_ref().unwrap();
    assert_eq!(a0.provider, "qq");
    assert_eq!(a0.host, "imap.qq.com");
    assert_eq!(a0.secret, "qqauthcode123");

    let a1 = rows[1].account.as_ref().unwrap();
    assert_eq!(a1.protocol, ProtocolType::Graph);
    assert_eq!(a1.client_id, "9e5f94bc-e8a4-4e73-b8be-63364c29d753");
    assert!(a1.refresh_token.starts_with("M.C510_BAY"));
    assert_eq!(a1.secret, "oldpass");

    let a2 = rows[2].account.as_ref().unwrap();
    assert_eq!(a2.provider, "gmail");
    assert_eq!(a2.secret, "abcdefghijklmnop");

    let a3 = rows[3].account.as_ref().unwrap();
    assert_eq!(a3.host, "imap.mybiz.io");
    assert_eq!(a3.totp_secret, "JBSWY3DPEHPK3PXP");
}

#[test]
fn test_sqlite_v1_lazy_bodies_inline_cid_and_search() {
    let dir = tempdir().unwrap();
    let cipher = CredentialCipher::from_raw_key([7u8; 32]);
    let db = Database::new(dir.path().join("maildesk.db"), cipher);
    db.initialize().unwrap();

    let acc = EmailAccount {
        account_id: None,
        email: "Test@Outlook.com".into(),
        provider: "outlook".into(),
        protocol: ProtocolType::Imap,
        host: "outlook.office365.com".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "test@outlook.com".into(),
        secret: "sec1".into(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".into(),
        oauth_provider: String::new(),
        smtp_host: "smtp.office365.com".into(),
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        proxy_id: None,
        web_auth_status: "not_configured".into(),
        totp_secret: "JBSWY3DPEHPK3PXP".into(),
        has_totp: true,
        has_oauth: false,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: Vec::new(),
        status: AccountStatus::Disconnected,
        status_label: "未连接".into(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };

    let add_res = db.add_accounts(&[acc.clone(), acc]).unwrap();
    assert_eq!(add_res.inserted, 1);
    assert_eq!(add_res.duplicates, 1);

    let png_magic = b"\x89PNG\r\n\x1a\nfake_png_payload".to_vec();
    let msg = ParsedMailMessage {
        provider_message_id: "<msg-1@example.com>".into(),
        transport_id: "101".into(),
        folder: "INBOX".into(),
        subject: "您的登录验证码 839201".into(),
        sender: "security@service.com".into(),
        sender_name: "Security".into(),
        recipients: vec!["test@outlook.com".into()],
        catch_all_recipient: "test@outlook.com".into(),
        received_at: Some("2026-12-22T10:00:00Z".into()),
        text_body: "您的验证码是 839201，请勿泄露。".into(),
        html_body: r#"<div><script>evil()</script><p>验证码 <b>839201</b></p><img src="cid:logo1"></div>"#.into(),
        web_html_body: r#"<div><script>evil()</script><p>验证码 <b>839201</b></p><img src="cid:logo1"></div>"#.into(),
        matched_values: vec!["839201".into(), "验证码".into()],
        action_links: Vec::new(),
        attachments: vec![MailAttachment {
            attachment_id: None,
            message_id: None,
            filename: "logo.png".into(),
            content_type: "image/png".into(),
            size: png_magic.len(),
            content_id: "logo1".into(),
            disposition: "inline".into(),
            provider_attachment_id: String::new(),
            content: Some(png_magic),
            is_truncated: false,
        }],
        raw_eml: Vec::new(),
        eml_path: String::new(),
    };

    let ins = db.save_messages(1, &[msg]).unwrap();
    assert_eq!(ins, 1);

    let summaries = db.search_messages("839201", Some(1), 50).unwrap();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].matched_values[0], "839201");

    // 详情按需拼装 CID -> data:image/png;base64,... 且已清除 <script>
    let detail = db.get_message_detail(summaries[0].message_id, &HashMap::new()).unwrap().unwrap();
    assert!(!detail.sanitized_web_html.contains("<script"));
    assert!(detail.sanitized_web_html.contains("data:image/png;base64,"));

    // 内容筛选测试（主题与正文各命中 1 条上下文片段）
    let hits = filter_messages_content(&db, "839201", "literal", Some(1), None).unwrap();
    assert_eq!(hits.len(), 2);
    assert!(hits[0].matched_content.contains("839201"));

    // 审计报告导出测试
    db.record_audit("fetch", "success", "test@outlook.com ok", Some(1));
    let logger = AppLogger::new(dir.path().join("app.log"));
    logger.info("login user test@outlook.com password=topsecret");
    let zip_path = dir.path().join("audit.zip");
    export_audit_report_zip(&zip_path, &db, &logger).unwrap();
    assert!(zip_path.is_file());
}

#[test]
fn test_mime_parser_deterministic_id_and_sanitization() {
    let raw = b"From: Sender <noreply@demo.org>\r\nTo: me@demo.org\r\nSubject: Reset code 492018\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<html><body onload=\"alert(1)\"><p>Your verification code is 492018</p><img width=\"1\" height=\"1\" src=\"https://track.invalid/open.php\"></body></html>\r\n";
    let p1 = parse_raw_email(
        raw,
        "INBOX",
        &["verification code".into()],
        "",
        false,
    )
    .unwrap();
    let p2 = parse_raw_email(
        raw,
        "INBOX",
        &["verification code".into()],
        "",
        false,
    )
    .unwrap();
    // 无 Message-ID 时必须是确定性的 SHA-256 ID
    assert_eq!(p1.provider_message_id, p2.provider_message_id);
    assert!(p1.provider_message_id.starts_with("sha256:"));
    assert!(p1.matched_values.contains(&"492018".to_string()));

    let doc = prepare_email_web_document(&p1.web_html_body, &HashMap::new(), &HashMap::new());
    assert!(!doc.contains("onload="));
    assert!(!doc.contains("https://track.invalid"));
    assert!(doc.contains("maildesk-tracking-pixel"));
}

#[test]
fn test_security_helpers_totp_ssrf_csv_and_mime_builder() {
    let code = generate_totp_code("JBSWY3DPEHPK3PXP").unwrap();
    assert_eq!(code.len(), 6);
    assert!(code.chars().all(|c| c.is_ascii_digit()));

    assert!(!is_public_ip(&"127.0.0.1".parse::<IpAddr>().unwrap()));
    assert!(!is_public_ip(&"192.168.1.5".parse::<IpAddr>().unwrap()));
    assert!(!is_public_ip(&"100.64.1.1".parse::<IpAddr>().unwrap()));
    assert!(is_public_ip(&"8.8.8.8".parse::<IpAddr>().unwrap()));

    assert!(validate_webhook_url("http://hooks.example.com/a", &["hooks.example.com".into()]).is_err());
    assert!(validate_webhook_url("https://evil.com/a", &["hooks.example.com".into()]).is_err());

    assert_eq!(sanitize_csv_cell("=CMD|' /C calc'!A0"), "'=CMD|' /C calc'!A0");
    assert_eq!(sniff_image_magic(b"\x89PNG\r\n\x1a\n123"), Some("image/png"));
    assert_eq!(sniff_image_magic(b"<html>not image"), None);

    let mut used = HashSet::new();
    assert_eq!(safe_attachment_filename("..\\CON.txt", &mut used), "_CON.txt");
    assert_eq!(safe_attachment_filename("CON.txt", &mut used), "_CON (2).txt");

    let proxies = parse_proxy_lines("1.1.1.1:1080\n2.2.2.2:1080:u:p", ProxyType::Socks5).unwrap();
    assert_eq!(proxies.len(), 2);

    let matches = extract_matches("验证码：665544", &["验证码".into()], "").unwrap();
    assert!(matches.contains(&"665544".to_string()));

    let draft = OutgoingDraft {
        to: vec!["dest@example.com".into()],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: String::new(),
        importance: String::new(),
        subject: "你好 MailDesk".into(),
        text_body: "测试正文".into(),
        html_body: String::new(),
        attachments: Vec::new(),
    };
    let built = validate_and_build_mime("me@example.com", &draft).unwrap();
    assert_eq!(built.recipients, vec!["dest@example.com"]);
    assert!(String::from_utf8_lossy(&built.raw_mime).contains("Subject: =?UTF-8?B?"));
}

#[test]
fn test_rw_connection_pool_proxy_latency_idle_and_themes() {
    let dir = tempdir().unwrap();
    let cipher = CredentialCipher::from_raw_key([9u8; 32]);
    let db = Database::new(dir.path().join("pool.db"), cipher);
    db.initialize().unwrap();

    // 验证多主题归一化同步 dark_theme
    let mut ui = db.load_ui_preferences();
    assert_eq!(ui.theme_id, "snow");
    assert!(!ui.dark_theme);
    ui.theme_id = "aurora".to_string();
    db.save_ui_preferences(&ui).unwrap();
    let reloaded = db.load_ui_preferences();
    assert_eq!(reloaded.theme_id, "aurora");
    assert!(reloaded.dark_theme);

    // 验证代理延迟记录与失效代理自动剔除
    let parsed_proxies =
        parse_proxy_lines("10.0.0.1:1080\n10.0.0.2:1080", ProxyType::Socks5).unwrap();
    let p1 = db.add_proxy(&parsed_proxies[0]).unwrap();
    let p2 = db.add_proxy(&parsed_proxies[1]).unwrap();
    db.update_proxy_latency(p1, Some(118)).unwrap();
    db.update_proxy_latency(p2, None).unwrap();

    let disabled = db.disable_dead_proxies().unwrap();
    assert_eq!(disabled, 1);
    let listed = db.list_proxies().unwrap();
    let prx1 = listed.iter().find(|p| p.proxy_id == Some(p1)).unwrap();
    let prx2 = listed.iter().find(|p| p.proxy_id == Some(p2)).unwrap();
    assert_eq!(prx1.latency_ms, Some(118));
    assert!(prx1.enabled);
    assert!(!prx2.enabled);

    // 验证并发只读连接池不阻塞
    let r1 = db.read_conn().unwrap();
    let r2 = db.read_conn().unwrap();
    let c1: i64 = r1.query_row("SELECT COUNT(*) FROM proxies", [], |r| r.get(0)).unwrap();
    let c2: i64 = r2.query_row("SELECT COUNT(*) FROM proxies", [], |r| r.get(0)).unwrap();
    assert_eq!(c1, 2);
    assert_eq!(c2, 2);
}

#[test]
fn test_cross_machine_encrypted_backup_and_unread_starred_flags() {
    let dir = tempdir().unwrap();

    // 模拟电脑 A（DPAPI 主密钥 A）
    let db_a = Database::new(
        dir.path().join("machine_a.db"),
        CredentialCipher::from_raw_key([0xAA; 32]),
    );
    db_a.initialize().unwrap();
    let gid = db_a.create_group("核心业务组", None).unwrap();
    let tid = db_a.create_tag("VIP", "#10b981").unwrap();

    let mut acc = parse_import_text("vip@qq.com----secretAuthCode888").unwrap()[0]
        .account
        .clone()
        .unwrap();
    acc.group_id = Some(gid);
    acc.totp_secret = "JBSWY3DPEHPK3PXP".to_string();
    db_a.add_accounts(&[acc]).unwrap();
    db_a.assign_tag(&[1], tid, true).unwrap();

    // 验证新邮件默认未读、星标切换与一键全部已读
    let raw = "From: bot@qq.com\r\nTo: vip@qq.com\r\nSubject: Code 778899\r\n\r\n验证码 778899\r\n"
        .as_bytes();
    let parsed = parse_raw_email(raw, "INBOX", &["验证码".into()], "", false).unwrap();
    db_a.save_messages(1, &[parsed]).unwrap();
    let ov1 = db_a.dashboard_overview().unwrap();
    assert_eq!(ov1.unread_messages, 1);
    assert_eq!(ov1.starred_messages, 0);

    let msg_id = db_a.list_messages(Some(1), 10).unwrap()[0].message_id;
    db_a.set_message_starred(msg_id, true).unwrap();
    db_a.mark_all_messages_read(Some(1)).unwrap();
    let ov2 = db_a.dashboard_overview().unwrap();
    assert_eq!(ov2.unread_messages, 0);
    assert_eq!(ov2.starred_messages, 1);

    // 导出 .mdbak 加密迁移包
    let bak_path = dir.path().join("migration.mdbak");
    let exported_cnt = export_encrypted_backup_file(&bak_path, "MyStrongPass!2026", &db_a).unwrap();
    assert_eq!(exported_cnt, 1);

    // 模拟全新电脑 B（完全不同的 DPAPI 主密钥 B）
    let db_b = Database::new(
        dir.path().join("machine_b.db"),
        CredentialCipher::from_raw_key([0xBB; 32]),
    );
    db_b.initialize().unwrap();

    // 错误密码必须拒绝解密
    assert!(import_encrypted_backup_file(&bak_path, "WrongPass123", &db_b).is_err());

    // 正确密码无损还原账号密文、2FA、分组与标签
    let outcome = import_encrypted_backup_file(&bak_path, "MyStrongPass!2026", &db_b).unwrap();
    assert_eq!(outcome.accounts_restored, 1);
    assert_eq!(outcome.groups_restored, 1);

    let restored_accs = db_b.list_accounts().unwrap();
    assert_eq!(restored_accs.len(), 1);
    assert_eq!(restored_accs[0].secret, "secretAuthCode888");
    assert_eq!(restored_accs[0].totp_secret, "JBSWY3DPEHPK3PXP");
    assert_eq!(restored_accs[0].tags.len(), 1);
    assert_eq!(restored_accs[0].tags[0].name, "VIP");
}

#[test]
fn test_outlook_oauth_audience_detection_and_transport_self_healing() {
    use crate::domain::ProtocolType;
    use crate::oauth::is_jwt_strictly_exchange_imap_audience;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;

    let make_jwt = |aud: &str| -> String {
        let h = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256"}"#);
        let p = URL_SAFE_NO_PAD.encode(format!(r#"{{"aud":"{aud}"}}"#).as_bytes());
        format!("{h}.{p}.sig")
    };

    assert!(is_jwt_strictly_exchange_imap_audience(&make_jwt(
        "https://outlook.office.com"
    )));
    assert!(is_jwt_strictly_exchange_imap_audience(&make_jwt(
        "00000002-0000-0ff1-ce00-000000000000"
    )));
    assert!(!is_jwt_strictly_exchange_imap_audience(&make_jwt(
        "https://graph.microsoft.com"
    )));
    // 个人微软账号紧凑型 MSA Ticket 不应被误判拦截
    assert!(!is_jwt_strictly_exchange_imap_audience("EwBAA8l6BAAURSN..."));

    let dir = tempdir().unwrap();
    let db = Database::new(
        dir.path().join("outlook_heal.db"),
        CredentialCipher::from_raw_key([0x55; 32]),
    );
    db.initialize().unwrap();

    let rows = parse_import_text(
        "demo@outlook.com----pass123----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C511_BAY.2.U.very_long_refresh_token_value_for_testing_1234567890",
    )
    .unwrap();
    let mut imported = rows[0].account.clone().unwrap();
    assert!(imported.is_microsoft_oauth());
    assert_eq!(imported.protocol, ProtocolType::Graph);
    assert_eq!(imported.host, "outlook.office365.com");
    assert_eq!(imported.port, 993);

    // 模拟历史旧库中 host 为空的 Graph 账号执行 IMAP 回退自愈
    imported.host.clear();
    imported.port = 0;
    db.add_accounts(&[imported.clone()]).unwrap();

    let healed = imported.with_outlook_imap_defaults(None);
    db.heal_account_transport(1, &healed).unwrap();
    let reloaded = db.get_account(1).unwrap().unwrap();
    assert_eq!(reloaded.protocol, ProtocolType::Imap);
    assert_eq!(reloaded.host, "outlook.office365.com");
    assert_eq!(reloaded.port, 993);
    assert_eq!(reloaded.smtp_host, "smtp.office365.com");
    assert_eq!(reloaded.smtp_port, 587);
}

#[test]
fn test_imap_utf7_junk_sent_stats_and_plaintext_credential_export() {
    use crate::domain::classify_folder_kind;
    use crate::enterprise::format_account_credential_line;
    use crate::protocols_mail::decode_imap_utf7;

    // 验证中文 IMAP Modified UTF-7 垃圾邮件与已发送解码
    assert_eq!(
        decode_imap_utf7("[Gmail]/&V4NXPpCuTvY-"),
        "[Gmail]/垃圾邮件"
    );
    assert_eq!(decode_imap_utf7("&XfJT0ZAB-"), "已发送");
    assert_eq!(classify_folder_kind("[Gmail]/垃圾邮件"), "junk");
    assert_eq!(classify_folder_kind("Junk Email"), "junk");
    assert_eq!(classify_folder_kind("Sent Items"), "sent");
    assert_eq!(classify_folder_kind("已发送"), "sent");

    // 验证四件套导入保留原始密码并可原样明文导出
    let line = "box@outlook.com----MyLoginPw99----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C511_BAY.2.U.refresh_token_sample_long_string_1234567890";
    let parsed = parse_import_text(line).unwrap();
    let acc = parsed[0].account.clone().unwrap();
    assert_eq!(acc.secret, "MyLoginPw99");
    assert_eq!(format_account_credential_line(&acc), line);
}

#[test]
fn test_batch_translation_json_parser_all_shapes() {
    use crate::enterprise::parse_batch_translate_t_json;
    use serde_json::json;

    // 1. 单段二维返回: [["安全警报", "en"]]
    let p1 = json!([["安全警报", "en"]]);
    assert_eq!(
        parse_batch_translate_t_json(&p1, 1),
        Some(vec!["安全警报".to_string()])
    );

    // 2. 多段二维返回: [["安全警报", "en"], ["Windows 上的新登录", "en"], ["检查活动", "en"]]
    let p3 = json!([
        ["安全警报", "en"],
        ["Windows 上的新登录", "en"],
        ["检查活动", "en"]
    ]);
    assert_eq!(
        parse_batch_translate_t_json(&p3, 3),
        Some(vec![
            "安全警报".to_string(),
            "Windows 上的新登录".to_string(),
            "检查活动".to_string()
        ])
    );

    // 3. 扁平单段兼容: ["安全警报", "en"]
    let flat1 = json!(["安全警报", "en"]);
    assert_eq!(
        parse_batch_translate_t_json(&flat1, 1),
        Some(vec!["安全警报".to_string()])
    );

    // 4. 指定源语言的一维数组返回: ["安全警报", "检查活动"]
    let str_arr = json!(["安全警报", "检查活动"]);
    assert_eq!(
        parse_batch_translate_t_json(&str_arr, 2),
        Some(vec!["安全警报".to_string(), "检查活动".to_string()])
    );
}

#[test]
fn test_macos_app_bundle_container_plist_and_asset_selector() {
    use crate::config::resolve_application_container_for_os;
    use crate::enterprise::{build_macos_launch_agent_plist, select_platform_release_asset};
    use serde_json::json;
    use std::path::Path;

    // 1. macOS .app 包容器目录提取应定位到 MailDesk.app 同级目录
    let mac_exe = Path::new("/Applications/MailDesk.app/Contents/MacOS/maildesk");
    assert_eq!(
        resolve_application_container_for_os(mac_exe, true),
        Path::new("/Applications")
    );
    let portable_mac_exe = Path::new("/Users/demo/Desktop/MailDesk/MailDesk.app/Contents/MacOS/maildesk");
    assert_eq!(
        resolve_application_container_for_os(portable_mac_exe, true),
        Path::new("/Users/demo/Desktop/MailDesk")
    );

    // 2. macOS LaunchAgent 自启配置生成与 XML 字符转义
    let plist = build_macos_launch_agent_plist("/Applications/MailDesk & Co.app/Contents/MacOS/maildesk", true);
    assert!(plist.contains("<string>com.maildesk.app</string>"));
    assert!(plist.contains("MailDesk &amp; Co.app"));
    assert!(plist.contains("<string>--minimized</string>"));

    // 3. 多平台与多架构发行包智能匹配（便携与 macOS 自更新优先匹配 .zip，并兼容回退至 .dmg / .exe）
    let assets = vec![
        json!({ "name": "MailDesk-v1.2.0-windows-x64-setup.exe" }),
        json!({ "name": "MailDesk-v1.2.0-windows-x64-portable.zip" }),
        json!({ "name": "MailDesk-v1.2.0-macos-arm64.dmg" }),
        json!({ "name": "MailDesk-v1.2.0-macos-arm64.zip" }),
        json!({ "name": "MailDesk-v1.2.0-macos-x64.dmg" }),
        json!({ "name": "MailDesk-v1.2.0-macos-universal.dmg" }),
    ];
    assert_eq!(
        select_platform_release_asset(&assets, "windows", "x86_64")
            .and_then(|v| v.get("name"))
            .and_then(|v| v.as_str()),
        Some("MailDesk-v1.2.0-windows-x64-portable.zip")
    );
    assert_eq!(
        select_platform_release_asset(&assets, "macos", "aarch64")
            .and_then(|v| v.get("name"))
            .and_then(|v| v.as_str()),
        Some("MailDesk-v1.2.0-macos-arm64.zip")
    );
    assert_eq!(
        select_platform_release_asset(&assets, "macos", "x86_64")
            .and_then(|v| v.get("name"))
            .and_then(|v| v.as_str()),
        Some("MailDesk-v1.2.0-macos-x64.dmg")
    );

    // 仅提供 universal 包时，arm64 与 x86_64 均可自动回退匹配
    let universal_only = vec![json!({ "name": "MailDesk-v1.2.0-macos-universal.dmg" })];
    assert_eq!(
        select_platform_release_asset(&universal_only, "macos", "aarch64")
            .and_then(|v| v.get("name"))
            .and_then(|v| v.as_str()),
        Some("MailDesk-v1.2.0-macos-universal.dmg")
    );

    // 4. Ed25519 签名校验应拒绝篡改内容与非法签名
    use crate::enterprise::verify_manifest_ed25519;
    let fake_manifest = br#"{"version":"1.2.0","assets":{}}"#;
    let invalid_sig = [0u8; 64];
    assert!(verify_manifest_ed25519(fake_manifest, &invalid_sig).is_err());
}

#[test]
fn test_v13_multimonitor_bounds_latest_code_vacuum_and_eml_viewer() {
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, EmailAccount, EnterpriseSettings, ProtocolType, SecurityMode,
        WindowBoundsState,
    };
    use crate::mail_parser::parse_raw_email;
    use crate::win_native::is_window_bounds_visible_on_monitors;

    // 1. 多显示器拔插越界检测：在主屏 (0,0,1920,1080) 内可见，在已拔掉的副屏 (2560,0) 判定越界自动归位
    let monitors = vec![(0, 0, 1920, 1080)];
    let ok_bounds = WindowBoundsState {
        x: 120,
        y: 80,
        width: 1440,
        height: 900,
        maximized: false,
    };
    let unplugged_bounds = WindowBoundsState {
        x: 2680,
        y: 80,
        width: 1440,
        height: 900,
        maximized: false,
    };
    assert!(is_window_bounds_visible_on_monitors(&ok_bounds, &monitors));
    assert!(!is_window_bounds_visible_on_monitors(&unplugged_bounds, &monitors));

    // 2. 最新验证码提取查询与 SQLite VACUUM 在线压缩瘦身
    let tmp = tempfile::tempdir().expect("tempdir");
    let cipher = CredentialCipher::from_raw_key([9u8; 32]);
    let db = Database::new(tmp.path().join("v13.db"), cipher);
    db.initialize().expect("init db");

    let acc = EmailAccount {
        account_id: None,
        email: "hotkey-demo@example.org".to_string(),
        provider: "custom".to_string(),
        protocol: ProtocolType::Imap,
        host: "imap.example.org".to_string(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "hotkey-demo@example.org".to_string(),
        secret: "secret".to_string(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".to_string(),
        oauth_provider: String::new(),
        smtp_host: String::new(),
        smtp_port: 0,
        smtp_security: SecurityMode::Ssl,
        proxy_id: None,
        web_auth_status: "not_configured".to_string(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: false,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(&[acc]).expect("insert acc");
    let aid = db.list_accounts().unwrap()[0].account_id.unwrap();

    let raw_eml = b"From: Acme Security <no-reply@example.org>\r\n\
To: hotkey-demo@example.org\r\n\
Subject: Your login verification code\r\n\
Message-ID: <v13-code-test@example.org>\r\n\
Content-Type: text/html; charset=utf-8\r\n\r\n\
<html><body><div class=\"card\">Your verification code is <b>739184</b></div></body></html>";

    let ent = EnterpriseSettings::default();
    let parsed = parse_raw_email(raw_eml, "INBOX", &ent.extract_keywords, "", false).unwrap();
    db.save_messages(aid, &[parsed]).expect("save msg");

    let latest_code = db.latest_verification_code();
    assert_eq!(
        latest_code,
        Some((
            "739184".to_string(),
            "hotkey-demo@example.org".to_string(),
            "Your login verification code".to_string()
        ))
    );

    db.vacuum_and_optimize().expect("vacuum ok");

    // 3. 本地独立 .eml 文件解析阅读
    let eml_file = tmp.path().join("standalone.eml");
    std::fs::write(&eml_file, raw_eml).unwrap();
    let detail = crate::parse_eml_path_to_detail(&eml_file, &ent).expect("parse standalone eml");
    assert_eq!(detail.summary.subject, "Your login verification code");
    assert!(detail.summary.matched_values.contains(&"739184".to_string()));
    assert!(detail.uses_html);
    assert!(detail.sanitized_web_html.contains("739184"));

    // 4. 后台全自动静默更新开关默认开启且支持持久化
    assert!(ent.auto_update_enabled);
    let mut custom_ent = db.load_enterprise_settings();
    assert!(custom_ent.auto_update_enabled);
    custom_ent.auto_update_enabled = false;
    db.save_enterprise_settings(&custom_ent).unwrap();
    assert!(!db.load_enterprise_settings().auto_update_enabled);
}

#[test]
fn test_outlook_oauth_token_rotation_persistence_and_due_scheduler() {
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{AccountStatus, EmailAccount, EnterpriseSettings, ProtocolType, SecurityMode};
    use crate::is_account_token_refresh_due;
    use crate::oauth::parse_oauth_token_response_payload;
    use serde_json::json;

    // 1. 解析微软 OAuth2 响应必须完整捕获滚动签发的全新 refresh_token
    let ms_payload = json!({
        "token_type": "Bearer",
        "scope": "https://outlook.office.com/IMAP.AccessAsUser.All",
        "expires_in": 3599,
        "access_token": "eyJ0eXAiOiJKV1QiLCJhbGciOiJSUzI1NiJ9.eyJhdWQiOiJodHRwczovL291dGxvb2sub2ZmaWNlLmNvbSJ9.sig",
        "refresh_token": "M.C539_BAY.2.U.-BrandNewRotatedRefreshToken2026"
    });
    let parsed = parse_oauth_token_response_payload(&ms_payload, "microsoft_imap").unwrap();
    assert_eq!(parsed.expires_in, 3599);
    assert_eq!(
        parsed.rotated_refresh_token.as_deref(),
        Some("M.C539_BAY.2.U.-BrandNewRotatedRefreshToken2026")
    );

    // 2. 数据库加密回写最新 Refresh Token、更新刷票时间与到期巡检判定
    let tmp = tempfile::tempdir().expect("tempdir");
    let cipher = CredentialCipher::from_raw_key([11u8; 32]);
    let db = Database::new(tmp.path().join("oauth_rot.db"), cipher);
    db.initialize().expect("init db");

    let ent_default = EnterpriseSettings::default();
    assert!(ent_default.auto_refresh_outlook_token);
    assert_eq!(ent_default.outlook_token_refresh_hours, 24);

    let acc = EmailAccount {
        account_id: None,
        email: "outlook-oauth@hotmail.com".to_string(),
        provider: "outlook".to_string(),
        protocol: ProtocolType::Imap,
        host: "outlook.office365.com".to_string(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "outlook-oauth@hotmail.com".to_string(),
        secret: "MyLoginPass123".to_string(),
        refresh_token: "M.C510_OLD_REFRESH_TOKEN".to_string(),
        client_id: "9e5f94bc-e8a4-4e73-b8be-63364c29d753".to_string(),
        tenant: "common".to_string(),
        oauth_provider: "microsoft".to_string(),
        smtp_host: "smtp.office365.com".to_string(),
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        proxy_id: None,
        web_auth_status: "not_configured".to_string(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: true,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Disconnected,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(&[acc]).expect("insert oauth acc");
    let before = db.list_accounts().unwrap().remove(0);
    let aid = before.account_id.unwrap();

    // 初次未刷票时应当立即判定到期需刷新
    assert!(is_account_token_refresh_due(&before, 24));

    // 回写微软新签发的 Refresh Token
    let (rotated, effective_rt, refreshed_at) = db
        .persist_refreshed_oauth_token(
            aid,
            parsed.rotated_refresh_token.as_deref(),
            Some("已自动刷新获取最新 Outlook Refresh Token"),
        )
        .unwrap();
    assert!(rotated);
    assert_eq!(effective_rt, "M.C539_BAY.2.U.-BrandNewRotatedRefreshToken2026");
    assert!(!refreshed_at.is_empty());

    let after = db.get_account(aid).unwrap().unwrap();
    assert_eq!(after.refresh_token, "M.C539_BAY.2.U.-BrandNewRotatedRefreshToken2026");
    assert_eq!(after.secret, "MyLoginPass123"); // 原始登录密码完好保留
    assert_eq!(after.status, AccountStatus::Success);
    assert_eq!(after.token_refreshed_at.as_deref(), Some(refreshed_at.as_str()));

    // 刚刚刷新过的账号在 24 小时周期内不应重复触发后台刷票
    assert!(!is_account_token_refresh_due(&after, 24));

    // 相同 Refresh Token 再次校验时 rotated 应为 false，但刷票时间仍推进
    let (rotated_again, same_rt, _) = db
        .persist_refreshed_oauth_token(
            aid,
            Some("M.C539_BAY.2.U.-BrandNewRotatedRefreshToken2026"),
            None,
        )
        .unwrap();
    assert!(!rotated_again);
    assert_eq!(same_rt, "M.C539_BAY.2.U.-BrandNewRotatedRefreshToken2026");
}

#[test]
fn test_v15_account_notes_tray_summary_awake_guard_and_privacy_shield() {
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{AccountStatus, EmailAccount, ProtocolType, SecurityMode};
    use crate::enterprise::export_accounts_csv_file;
    use crate::format_tray_tooltip_summary;
    use crate::importer::import_accounts_file;
    use crate::win_native::ExecutionAwakeGuard;

    // 1. 托盘悬停动态摘要生成与 Windows 127 宽字符安全截断保护
    let tip1 = format_tray_tooltip_summary(18, 2, 7, Some("849201"));
    assert_eq!(tip1, "MailDesk · 账号 18 | 异常 2 | 未读 7 | 最新码 849201");
    let tip2 = format_tray_tooltip_summary(5, 0, 0, None);
    assert_eq!(tip2, "MailDesk · 账号 5 | 未读 0");
    assert!(tip1.chars().count() < 127);

    // 2. RAII 批量任务防休眠守卫引用计数与跨作用域释放
    assert_eq!(ExecutionAwakeGuard::active_count(), 0);
    {
        let g1 = ExecutionAwakeGuard::acquire();
        assert_eq!(ExecutionAwakeGuard::active_count(), 1);
        {
            let _g2 = ExecutionAwakeGuard::acquire();
            assert_eq!(ExecutionAwakeGuard::active_count(), 2);
        }
        assert_eq!(ExecutionAwakeGuard::active_count(), 1);
        drop(g1);
    }
    assert_eq!(ExecutionAwakeGuard::active_count(), 0);

    // 3. 账号「备注」字段持久化、二次无备注导入不覆盖、CSV 导出导入往返与防截屏开关持久化
    let tmp = tempfile::tempdir().expect("tempdir");
    let cipher = CredentialCipher::from_raw_key([15u8; 32]);
    let db = Database::new(tmp.path().join("v15.db"), cipher);
    db.initialize().expect("init db");

    let mut ent = db.load_enterprise_settings();
    assert!(!ent.privacy_screen_shield);
    ent.privacy_screen_shield = true;
    db.save_enterprise_settings(&ent).unwrap();
    assert!(db.load_enterprise_settings().privacy_screen_shield);

    let acc = EmailAccount {
        account_id: None,
        email: "note-user@outlook.com".to_string(),
        provider: "outlook".to_string(),
        protocol: ProtocolType::Imap,
        host: "outlook.office365.com".to_string(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "note-user@outlook.com".to_string(),
        secret: "Pass7788".to_string(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".to_string(),
        oauth_provider: String::new(),
        smtp_host: "smtp.office365.com".to_string(),
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        proxy_id: None,
        web_auth_status: "not_configured".to_string(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: false,
        realtime_idle: false,
        note: "主力号·已绑GPT".to_string(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(&[acc.clone()]).unwrap();
    let stored = db.list_accounts().unwrap().remove(0);
    let aid = stored.account_id.unwrap();
    assert_eq!(stored.note, "主力号·已绑GPT");

    // 批量再次导入不带备注的同账号更新密码时，原有备注必须完好保留
    let mut reimport = acc;
    reimport.secret = "Pass9900".to_string();
    reimport.note.clear();
    db.add_accounts(&[reimport]).unwrap();
    let after_reimport = db.get_account(aid).unwrap().unwrap();
    assert_eq!(after_reimport.secret, "Pass9900");
    assert_eq!(after_reimport.note, "主力号·已绑GPT");

    // 行内快速更新备注与 CSV 导出/导入往返保留备注
    db.update_account_note(aid, "企业号·2027续费").unwrap();
    let updated = db.get_account(aid).unwrap().unwrap();
    assert_eq!(updated.note, "企业号·2027续费");

    let csv_path = tmp.path().join("accounts-with-note.csv");
    export_accounts_csv_file(&csv_path, &[updated]).unwrap();
    let imported_rows = import_accounts_file(&csv_path).unwrap();
    assert_eq!(imported_rows.len(), 1);
    assert_eq!(
        imported_rows[0].account.as_ref().unwrap().note,
        "企业号·2027续费"
    );
}

#[test]
fn test_instant_image_cache_and_paired_theme_preferences() {
    use crate::domain::UiPreferences;
    use crate::enterprise::RemoteImageCache;
    use crate::mail_parser::prepare_email_web_document;
    use std::collections::HashMap;

    // 1. 旧版升级 JSON 反序列化后自动推导日夜配对主题与模式
    let legacy_json = r#"{"darkTheme":true,"themeId":"aurora","fontFamily":"","fontSize":12,"fontWeight":500}"#;
    let parsed: UiPreferences = serde_json::from_str(legacy_json).unwrap();
    let norm = parsed.normalized();
    assert_eq!(norm.theme_id, "aurora");
    assert!(norm.dark_theme);
    assert_eq!(norm.preferred_dark_theme, "aurora");
    assert_eq!(norm.preferred_light_theme, "mint");
    assert_eq!(norm.theme_mode, "dark");
    assert!(norm.launch_animation);

    // 2. 跟随系统模式下保存自定义配对（如 雾樱微光 ⇄ 星云紫晶）完整保持
    let sys_ui = UiPreferences {
        dark_theme: false,
        theme_id: "sakura".to_string(),
        theme_mode: "system".to_string(),
        preferred_light_theme: "sakura".to_string(),
        preferred_dark_theme: "amethyst".to_string(),
        email_dark_mode: "auto".to_string(),
        launch_animation: false,
        language: "system".to_string(),
        account_column_widths: HashMap::new(),
        font_family: String::new(),
        font_size: 11,
        font_weight: 500,
    }
    .normalized();
    assert_eq!(sys_ui.theme_mode, "system");
    assert_eq!(sys_ui.language, "system");
    assert_eq!(sys_ui.preferred_light_theme, "sakura");
    assert_eq!(sys_ui.preferred_dark_theme, "amethyst");
    assert!(!sys_ui.launch_animation);

    // 3. 远程图片 0ms 内存缓存命中与 120s 失败负缓存冷却
    let cache = RemoteImageCache::new();
    let url_ok = "https://cdn.example.com/logo.png".to_string();
    let url_fail = "https://unreachable.example.com/banner.png".to_string();
    cache.insert(
        url_ok.clone(),
        "image/png".to_string(),
        vec![0x89, 0x50, 0x4E, 0x47],
    );
    let hits = cache.cached_map(&[url_ok.clone(), url_fail.clone()]);
    assert_eq!(hits.len(), 1);
    assert_eq!(
        hits.get(&url_ok).map(|(m, _)| m.as_str()),
        Some("image/png")
    );

    let html = format!(r#"<p><img src="{url_ok}" /><img src="{url_fail}" /></p>"#);
    let doc = prepare_email_web_document(&html, &HashMap::new(), &hits);
    assert!(doc.contains("data:image/png;base64,"));

    assert!(!cache.is_recently_failed(&url_fail));
    cache.mark_failed(url_fail.clone());
    assert!(cache.is_recently_failed(&url_fail));
    cache.clear_failed_for(&[url_fail.clone()]);
    assert!(!cache.is_recently_failed(&url_fail));
}

#[test]
fn test_smart_otp_extraction_rejects_email_prefix_and_footer_year() {
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, EmailAccount, EnterpriseSettings, ProtocolType, SecurityMode,
    };
    use crate::mail_parser::parse_raw_email;

    let ent = EnterpriseSettings::default();

    // 1. 普通 Google 安全提醒邮件（含纯数字邮箱前缀 6609993@gmail.com、街道门牌 1600、邮编 94043、年份 © 2026）不应误提取任何假验证码
    let alert_eml = b"From: Google <no-reply@accounts.google.com>\r\n\
To: 6609993@gmail.com\r\n\
Subject: Security alert for tyhjjgzqw509@gmail.com\r\n\
Message-ID: <sec-alert-1@google.com>\r\n\
Content-Type: text/plain; charset=utf-8\r\n\r\n\
This is a copy of a security alert sent to tyhjjgzqw509@gmail.com. 6609993@gmail.com is the recovery email for this account.\r\n\
A new sign-in on Windows was detected.\r\n\
You received this email to let you know about important changes to your Google Account and services.\r\n\
(c) 2026 Google LLC, 1600 Amphitheatre Parkway, Mountain View, CA 94043, USA";

    let parsed_alert =
        parse_raw_email(alert_eml, "INBOX", &ent.extract_keywords, "", false).unwrap();
    assert!(
        parsed_alert.matched_values.is_empty(),
        "普通安全通知不应误提取邮箱前缀或页脚年份，实际提取: {:?}",
        parsed_alert.matched_values
    );

    // 2. 真实含验证码的邮件（即使同样含 6609993@gmail.com 与 © 2026），应仅精准提取真实验证码 582910，且不掺入触发词字面量
    let otp_eml = b"From: Google <no-reply@accounts.google.com>\r\n\
To: 6609993@gmail.com\r\n\
Subject: Google Verification Code\r\n\
Message-ID: <otp-real-1@google.com>\r\n\
Content-Type: text/plain; charset=utf-8\r\n\r\n\
Dear 6609993@gmail.com, your Google verification code is 582910.\r\n\
(c) 2026 Google LLC, 1600 Amphitheatre Parkway, Mountain View, CA 94043, USA";

    let parsed_otp = parse_raw_email(otp_eml, "INBOX", &ent.extract_keywords, "", false).unwrap();
    assert_eq!(parsed_otp.matched_values, vec!["582910".to_string()]);

    // 3. 验证历史数据库假阳性缓存一键重算清洗（recompute_all_matched_values）
    let tmp = tempfile::tempdir().expect("tempdir");
    let cipher = CredentialCipher::from_raw_key([7u8; 32]);
    let db = Database::new(tmp.path().join("clean_otp.db"), cipher);
    db.initialize().expect("init db");

    let acc = EmailAccount {
        account_id: None,
        email: "6609993@gmail.com".to_string(),
        provider: "gmail".to_string(),
        protocol: ProtocolType::Imap,
        host: "imap.gmail.com".to_string(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "6609993@gmail.com".to_string(),
        secret: "app-pass".to_string(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".to_string(),
        oauth_provider: String::new(),
        smtp_host: String::new(),
        smtp_port: 0,
        smtp_security: SecurityMode::Ssl,
        proxy_id: None,
        web_auth_status: "not_configured".to_string(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: false,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(&[acc]).unwrap();
    let aid = db.list_accounts().unwrap()[0].account_id.unwrap();

    // 模拟旧版历史缓存中残留了 ["6609993", "2026"] 的脏数据
    let mut polluted_alert = parsed_alert;
    polluted_alert.matched_values = vec!["6609993".to_string(), "2026".to_string()];
    db.save_messages(aid, &[polluted_alert, parsed_otp]).unwrap();

    let updated_rows = db.recompute_all_matched_values().unwrap();
    assert_eq!(updated_rows, 1);

    let msgs = db.list_messages(Some(aid), 10).unwrap();
    let cleaned_alert = msgs
        .iter()
        .find(|m| m.subject.contains("Security alert"))
        .unwrap();
    let kept_otp = msgs
        .iter()
        .find(|m| m.subject.contains("Verification Code"))
        .unwrap();
    assert!(cleaned_alert.matched_values.is_empty());
    assert_eq!(kept_otp.matched_values, vec!["582910".to_string()]);
}

#[test]
fn test_global_regional_providers_and_mx_enterprise_matching() {
    use crate::providers::{
        lookup_provider_by_email, lookup_provider_with_source, match_provider_by_mx_exchange,
    };

    // 1. 全球主流邮箱与国家地区后缀自动匹配
    assert_eq!(
        lookup_provider_by_email("demo@icloud.com").map(|p| (p.key, p.imap_host)),
        Some(("icloud", "imap.mail.me.com"))
    );
    assert_eq!(
        lookup_provider_by_email("demo@me.com").map(|p| p.key),
        Some("icloud")
    );
    assert_eq!(
        lookup_provider_by_email("demo@yahoo.co.uk").map(|p| (p.key, p.imap_host)),
        Some(("yahoo", "imap.mail.yahoo.com"))
    );
    assert_eq!(
        lookup_provider_by_email("tanaka@yahoo.co.jp").map(|p| (p.key, p.imap_host)),
        Some(("yahoo_jp", "imap.mail.yahoo.co.jp"))
    );
    assert_eq!(
        lookup_provider_by_email("ivan@mail.ru").map(|p| (p.key, p.imap_host)),
        Some(("mailru", "imap.mail.ru"))
    );
    assert_eq!(
        lookup_provider_by_email("ivan@bk.ru").map(|p| p.key),
        Some("mailru")
    );
    assert_eq!(
        lookup_provider_by_email("user@yandex.com").map(|p| (p.key, p.imap_host)),
        Some(("yandex", "imap.yandex.com"))
    );
    assert_eq!(
        lookup_provider_by_email("user@yandex.kz").map(|p| (p.key, p.imap_host)),
        Some(("yandex", "imap.yandex.ru"))
    );
    assert_eq!(
        lookup_provider_by_email("cloud@aliyun.com").map(|p| (p.key, p.imap_host)),
        Some(("aliyun", "imap.aliyun.com"))
    );
    assert_eq!(
        lookup_provider_with_source("outlook.jp").map(|(p, s)| (p.key, s)),
        Some(("outlook", "regional_family"))
    );
    assert_eq!(
        lookup_provider_with_source("hotmail.co.uk").map(|(p, s)| (p.key, s)),
        Some(("outlook", "regional_family"))
    );
    assert_eq!(
        lookup_provider_with_source("live.cn").map(|(p, s)| (p.key, s)),
        Some(("outlook", "regional_family"))
    );

    // 2. 批量导入免配置识别 iCloud 连字符密码、Yahoo 分组密码与地区后缀 Outlook
    let batch_text = "\
apple@icloud.com----abcd-efgh-ijkl-mnop\n\
uk@yahoo.co.uk----wxyz efgh ijkl mnop\n\
ru@mail.ru----MyAppSecret12345\n\
jp@outlook.jp----LoginPw----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C515_SN1.0.U.long_refresh_token_sample_12345";
    let rows = parse_import_text(batch_text).unwrap();
    assert_eq!(rows.len(), 4);
    let icloud_acc = rows[0].account.as_ref().unwrap();
    assert_eq!(icloud_acc.provider, "icloud");
    assert_eq!(icloud_acc.host, "imap.mail.me.com");
    assert_eq!(icloud_acc.secret, "abcd-efgh-ijkl-mnop");

    let yahoo_acc = rows[1].account.as_ref().unwrap();
    assert_eq!(yahoo_acc.provider, "yahoo");
    assert_eq!(yahoo_acc.secret, "wxyzefghijklmnop");

    let mailru_acc = rows[2].account.as_ref().unwrap();
    assert_eq!(mailru_acc.provider, "mailru");
    assert_eq!(mailru_acc.host, "imap.mail.ru");

    let jp_outlook = rows[3].account.as_ref().unwrap();
    assert_eq!(jp_outlook.provider, "outlook");
    assert!(jp_outlook.has_oauth);

    // 3. 自定义企业域名 DNS MX 记录到托管邮局映射
    assert_eq!(
        match_provider_by_mx_exchange("10 brand-com.mail.protection.outlook.com.")
            .map(|p| p.key),
        Some("outlook")
    );
    assert_eq!(
        match_provider_by_mx_exchange("5 aspmx.l.google.com.").map(|p| p.key),
        Some("gmail")
    );
    assert_eq!(
        match_provider_by_mx_exchange("10 mxbiz1.qq.com.").map(|p| (p.key, p.imap_host)),
        Some(("exmail_qq", "imap.exmail.qq.com"))
    );
    assert_eq!(
        match_provider_by_mx_exchange("10 mx1.qiye.aliyun.com.").map(|p| (p.key, p.imap_host)),
        Some(("qiye_aliyun", "imap.qiye.aliyun.com"))
    );
    assert_eq!(
        match_provider_by_mx_exchange("10 mx1.feishu.cn.").map(|p| (p.key, p.imap_host)),
        Some(("feishu", "imap.feishu.cn"))
    );
    assert_eq!(
        match_provider_by_mx_exchange("10 qiye163mx01.mxmail.netease.com.")
            .map(|p| (p.key, p.imap_host)),
        Some(("qiye_163", "imap.qiye.163.com"))
    );
}

#[test]
fn test_smart_action_link_extraction_filters_noise_and_ranks_cta() {
    use crate::mail_parser::extract_action_links;

    let html = r#"
        <html><body>
          <img src="https://cdn.service.com/logo.png" />
          <a href="https://service.com/home">Visit Website</a>
          <a href="https://auth.service.com/verify-email?token=eyJhbGciOiJIUzI1NiJ9_abcdef123456">确认并激活邮箱账号</a>
          <a href="https://twitter.com/service">Follow us on Twitter</a>
          <a href="https://service.com/privacy-policy">Privacy Policy</a>
          <a href="https://service.com/unsubscribe?uid=999">Unsubscribe</a>
        </body></html>
    "#;
    let links = extract_action_links(
        "请验证您的邮箱地址",
        "备用激活地址：https://auth.service.com/magic-login?code=xyz987654321",
        html,
    );
    assert!(!links.is_empty());
    assert_eq!(
        links[0],
        "https://auth.service.com/verify-email?token=eyJhbGciOiJIUzI1NiJ9_abcdef123456"
    );
    assert!(links
        .iter()
        .any(|u| u == "https://auth.service.com/magic-login?code=xyz987654321"));
    assert!(!links.iter().any(|u| u.contains("unsubscribe")));
    assert!(!links.iter().any(|u| u.contains("privacy")));
    assert!(!links.iter().any(|u| u.contains("twitter.com")));
    assert!(!links.iter().any(|u| u.ends_with(".png")));
}

#[test]
fn test_message_deletion_junk_cleanup_account_cache_reset_and_batch_idle() {
    let dir = tempdir().unwrap();
    let db = Database::new(
        dir.path().join("cleanup_ops.db"),
        CredentialCipher::from_raw_key([0x77; 32]),
    );
    db.initialize().unwrap();

    let rows = parse_import_text(
        "imap_user@qq.com----authcode123456\n\
         graph_user@outlook.com----pw----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C515_SN1.0.U.very_long_refresh_token_value_12345",
    )
    .unwrap();
    let acc1 = rows[0].account.clone().unwrap();
    let acc2 = rows[1].account.clone().unwrap();
    db.add_accounts(&[acc1, acc2]).unwrap();

    // 批量开启实时 IDLE 仅对 IMAP 协议生效，自动跳过 Graph 协议账号
    let idle_on = db.set_accounts_realtime_idle(&[1, 2], true).unwrap();
    assert_eq!(idle_on, 1);
    assert!(db.get_account(1).unwrap().unwrap().realtime_idle);
    assert!(!db.get_account(2).unwrap().unwrap().realtime_idle);

    let m_inbox = parse_raw_email(
        b"From: a@test.com\r\nSubject: Welcome\r\n\r\nClick https://app.test.com/activate?token=abc123456789\r\n",
        "INBOX",
        &[],
        "",
        false,
    )
    .unwrap();
    let mut m_inbox_2 = m_inbox.clone();
    m_inbox_2.provider_message_id = "<msg-2@test.com>".to_string();
    m_inbox_2.subject = "Second Inbox".to_string();

    let mut m_junk = m_inbox.clone();
    m_junk.provider_message_id = "<junk-1@test.com>".to_string();
    m_junk.folder = "Junk".to_string();
    m_junk.subject = "Spam Promo".to_string();

    db.save_messages(1, &[m_inbox, m_inbox_2, m_junk]).unwrap();
    db.save_folder_sync_state(1, "INBOX", 100, 50).unwrap();

    let listed = db.list_messages(Some(1), 20).unwrap();
    assert_eq!(listed.len(), 3);
    assert!(listed
        .iter()
        .any(|m| m.action_links.contains(&"https://app.test.com/activate?token=abc123456789".to_string())));

    // 1. 一键清空垃圾箱仅删除 Junk 邮件，保留收件箱邮件
    let junk_cleared = db.clear_junk_messages(Some(1)).unwrap();
    assert_eq!(junk_cleared, 1);
    assert_eq!(db.list_messages(Some(1), 20).unwrap().len(), 2);

    // 2. 单封删除指定邮件
    let first_id = db.list_messages(Some(1), 20).unwrap()[0].message_id;
    assert_eq!(db.delete_messages(&[first_id]).unwrap(), 1);
    assert_eq!(db.list_messages(Some(1), 20).unwrap().len(), 1);

    // 3. 清空账号本地邮件缓存并重置 UID 游标，同时完整保留账号凭据
    assert_eq!(db.clear_account_messages(1).unwrap(), 1);
    assert_eq!(db.list_messages(Some(1), 20).unwrap().len(), 0);
    assert_eq!(db.get_folder_sync_state(1, "INBOX").unwrap(), (0, 0));
    assert_eq!(db.get_account(1).unwrap().unwrap().secret, "authcode123456");
}

#[test]
fn test_totp_live_preview_and_app_lock_pin_verification() {
    use crate::enterprise::{generate_totp_preview, hash_app_lock_pin, verify_app_lock_pin};

    let preview = generate_totp_preview("JBSWY3DPEHPK3PXP").unwrap();
    assert_eq!(preview.code.len(), 6);
    assert!(preview.code.chars().all(|c| c.is_ascii_digit()));
    assert!((1..=30).contains(&preview.remaining_seconds));
    assert_eq!(preview.period, 30);

    let pin_hash = hash_app_lock_pin("258088");
    let pin_hash_2 = hash_app_lock_pin("258088");
    assert!(pin_hash.starts_with("v2$"));
    assert_ne!(pin_hash, pin_hash_2, "加盐哈希每次应生成独立随机盐");
    assert!(verify_app_lock_pin("258088", &pin_hash));
    assert!(verify_app_lock_pin("258088", &pin_hash_2));
    assert!(!verify_app_lock_pin("123456", &pin_hash));
    assert!(verify_app_lock_pin("anything", ""));
}

#[test]
fn test_fts5_fulltext_search_webhook_templates_and_triage_archive() {
    use crate::domain::{ParsedMailMessage, WebhookConfig};
    use crate::enterprise::normalize_webhook_target_url;

    let tmp = tempdir().unwrap();
    let db = Database::new(
        tmp.path().join("fts_wh.db"),
        CredentialCipher::from_raw_key([11u8; 32]),
    );
    db.initialize().unwrap();

    let parsed_rows = parse_import_text("triage@outlook.com----pw123456").unwrap();
    let acc = parsed_rows[0].account.clone().unwrap();
    db.add_accounts(&[acc]).unwrap();

    let msgs = vec![
        ParsedMailMessage {
            provider_message_id: "fts-1".into(),
            transport_id: "1".into(),
            folder: "INBOX".into(),
            subject: "Stripe Invoice #INV-2026-9918".into(),
            sender: "billing@stripe.com".into(),
            sender_name: "Stripe".into(),
            recipients: vec!["triage@outlook.com".into()],
            catch_all_recipient: String::new(),
            received_at: Some("2026-12-24T01:00:00Z".into()),
            text_body: "Thank you for your payment. Order reference ORD-778899 is confirmed.".into(),
            html_body: String::new(),
            web_html_body: String::new(),
            matched_values: vec!["778899".into()],
            action_links: vec!["https://dashboard.stripe.com/invoices/inv_1".into()],
            attachments: Vec::new(),
            raw_eml: Vec::new(),
            eml_path: String::new(),
        },
        ParsedMailMessage {
            provider_message_id: "fts-2".into(),
            transport_id: "2".into(),
            folder: "INBOX".into(),
            subject: "阿里云登录安全提醒".into(),
            sender: "system@notice.aliyun.com".into(),
            sender_name: "阿里云".into(),
            recipients: vec!["triage@outlook.com".into()],
            catch_all_recipient: String::new(),
            received_at: Some("2026-12-24T02:00:00Z".into()),
            text_body: "尊敬的用户，您的登录动态校验码为 639104，请在5分钟内完成校验。".into(),
            html_body: String::new(),
            web_html_body: String::new(),
            matched_values: vec!["639104".into()],
            action_links: Vec::new(),
            attachments: Vec::new(),
            raw_eml: Vec::new(),
            eml_path: String::new(),
        },
    ];
    assert_eq!(db.save_messages(1, &msgs).unwrap(), 2);

    // 1. FTS5 英文订单号与中文正文子串双模秒搜均能命中并返回上下文摘要
    let en_hits = db.search_messages_fulltext("ORD-778899", None, 10).unwrap();
    assert_eq!(en_hits.len(), 1);
    assert!(en_hits[0].snippet.contains("ORD-778899"));

    let zh_hits = db.search_messages_fulltext("动态校验码", None, 10).unwrap();
    assert_eq!(zh_hits.len(), 1);
    assert!(zh_hits[0].snippet.contains("639104"));

    // 2. 多平台 Webhook 通道模板持久化与 Token/Key 简写展开
    let tg_wh = WebhookConfig {
        webhook_id: None,
        name: "我的手机 TG".into(),
        platform: "telegram".into(),
        url: "12345678:AAH_test_bot_token".into(),
        chat_id: "-100998877".into(),
        secret: String::new(),
        has_secret: false,
        push_all_codes: true,
        enabled: true,
    };
    assert_eq!(
        normalize_webhook_target_url(&tg_wh),
        "https://api.telegram.org/bot12345678:AAH_test_bot_token/sendMessage"
    );
    let bark_wh = WebhookConfig {
        webhook_id: None,
        name: "iPhone Bark".into(),
        platform: "bark".into(),
        url: "MyBarkDeviceKey123".into(),
        chat_id: "MailDesk".into(),
        secret: String::new(),
        has_secret: false,
        push_all_codes: true,
        enabled: true,
    };
    assert_eq!(
        normalize_webhook_target_url(&bark_wh),
        "https://api.day.app/MyBarkDeviceKey123"
    );
    let saved_id = db.upsert_webhook(&tg_wh).unwrap();
    let loaded_wh = db.list_webhooks().unwrap();
    assert_eq!(loaded_wh.len(), 1);
    assert_eq!(loaded_wh[0].webhook_id, Some(saved_id));
    assert_eq!(loaded_wh[0].platform, "telegram");
    assert_eq!(loaded_wh[0].chat_id, "-100998877");
    assert!(loaded_wh[0].push_all_codes);

    // 3. 测活异常号一键归入命名分组（自动创建 + 幂等复用）
    let (gid1, gname, moved) = db
        .archive_accounts_to_named_group("异常待处理", &[1])
        .unwrap();
    assert_eq!(gname, "异常待处理");
    assert_eq!(moved, 1);
    assert_eq!(db.get_account(1).unwrap().unwrap().group_id, Some(gid1));
    let (gid2, _, _) = db
        .archive_accounts_to_named_group("异常待处理", &[1])
        .unwrap();
    assert_eq!(gid1, gid2);
}

#[test]
fn attachment_inline_preview_and_multi_template_export() {
    use crate::domain::ParsedMailMessage;
    use crate::{build_attachment_preview_payload, format_accounts_export_lines};
    use std::collections::HashMap;

    let tmp = tempdir().unwrap();
    let db = Database::new(
        tmp.path().join("preview_export.db"),
        CredentialCipher::from_raw_key([23u8; 32]),
    );
    db.initialize().unwrap();

    let parsed_rows = parse_import_text(
        "user1@outlook.com----Pass111----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C539_RT_TOKEN\nuser2@gmail.com----AppPass222",
    )
    .unwrap();
    let incoming: Vec<EmailAccount> = parsed_rows
        .into_iter()
        .filter_map(|r| r.account)
        .collect();
    assert_eq!(db.add_accounts(&incoming).unwrap().inserted, 2);
    let mut all_accs = db.list_accounts().unwrap();
    all_accs[0].totp_secret = "JBSWY3DPEHPK3PXP".into();
    all_accs[0].note = "主力收码号".into();

    // 校验 6 套导出模板与自定义分隔符渲染
    assert_eq!(
        format_accounts_export_lines(&all_accs, "email_secret_colon", None),
        "user1@outlook.com:Pass111\nuser2@gmail.com:AppPass222"
    );
    assert_eq!(
        format_accounts_export_lines(&all_accs, "email_secret_dash", Some(" | ")),
        "user1@outlook.com | Pass111\nuser2@gmail.com | AppPass222"
    );
    assert_eq!(
        format_accounts_export_lines(&all_accs[..1], "oauth_only", Some(":")),
        "user1@outlook.com:9e5f94bc-e8a4-4e73-b8be-63364c29d753:M.C539_RT_TOKEN"
    );
    let with_note = format_accounts_export_lines(&all_accs[..1], "with_2fa_note", Some("----"));
    assert!(with_note.contains("JBSWY3DPEHPK3PXP"));
    assert!(with_note.contains("主力收码号"));
    let tsv = format_accounts_export_lines(&all_accs, "tsv_excel", None);
    assert!(tsv.starts_with("邮箱账号\t密码/授权码\t2FA密钥"));
    assert_eq!(tsv.lines().count(), 3);

    // 校验附件免落盘读取与图片/文本/二进制类型嗅探
    let fake_png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];
    let text_bytes = "order_id,code\n1001,884920".as_bytes().to_vec();
    let zip_bytes = vec![b'P', b'K', 0x03, 0x04, 0x00, 0x01, 0x02];
    let msg = ParsedMailMessage {
        provider_message_id: "uid-att-1".into(),
        transport_id: "1".into(),
        folder: "INBOX".into(),
        subject: "带多类型附件测试".into(),
        sender: "bot@example.com".into(),
        sender_name: "Bot".into(),
        recipients: vec!["user1@outlook.com".into()],
        catch_all_recipient: String::new(),
        received_at: Some("2026-12-24T03:00:00Z".into()),
        text_body: "请查收附件".into(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: Vec::new(),
        action_links: Vec::new(),
        attachments: vec![
            MailAttachment {
                attachment_id: None,
                message_id: None,
                filename: "qrcode.png".into(),
                content_type: "application/octet-stream".into(),
                size: fake_png.len(),
                content_id: String::new(),
                disposition: "attachment".into(),
                provider_attachment_id: String::new(),
                content: Some(fake_png.clone()),
                is_truncated: false,
            },
            MailAttachment {
                attachment_id: None,
                message_id: None,
                filename: "codes.csv".into(),
                content_type: "text/csv".into(),
                size: text_bytes.len(),
                content_id: String::new(),
                disposition: "attachment".into(),
                provider_attachment_id: String::new(),
                content: Some(text_bytes),
                is_truncated: false,
            },
            MailAttachment {
                attachment_id: None,
                message_id: None,
                filename: "archive.zip".into(),
                content_type: "application/zip".into(),
                size: zip_bytes.len(),
                content_id: String::new(),
                disposition: "attachment".into(),
                provider_attachment_id: String::new(),
                content: Some(zip_bytes),
                is_truncated: false,
            },
        ],
        raw_eml: Vec::new(),
        eml_path: String::new(),
    };
    assert_eq!(db.save_messages(1, &[msg]).unwrap(), 1);
    let summary = &db.list_messages(Some(1), 10).unwrap()[0];
    let detail = db
        .get_message_detail(summary.message_id, &HashMap::new())
        .unwrap()
        .unwrap();
    assert_eq!(detail.attachments.len(), 3);

    let (f0, ct0, sz0, b0) = db
        .get_attachment_full(detail.attachments[0].attachment_id.unwrap())
        .unwrap()
        .unwrap();
    let p_img = build_attachment_preview_payload(f0, ct0, sz0, &b0);
    assert_eq!(p_img.kind, "image");
    assert_eq!(p_img.content_type, "image/png");
    assert!(p_img.data_url.starts_with("data:image/png;base64,"));

    let (f1, ct1, sz1, b1) = db
        .get_attachment_full(detail.attachments[1].attachment_id.unwrap())
        .unwrap()
        .unwrap();
    let p_txt = build_attachment_preview_payload(f1, ct1, sz1, &b1);
    assert_eq!(p_txt.kind, "text");
    assert!(p_txt.text_content.contains("884920"));

    let (f2, ct2, sz2, b2) = db
        .get_attachment_full(detail.attachments[2].attachment_id.unwrap())
        .unwrap()
        .unwrap();
    let p_bin = build_attachment_preview_payload(f2, ct2, sz2, &b2);
    assert_eq!(p_bin.kind, "unsupported");
}

#[test]
fn test_v19_proxy_rotation_max_load_imap_since_and_mail_merge_api() {
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, EmailAccount, EnterpriseSettings, MailMergeRecipientRow, ProtocolType,
        ProxyType, SecurityMode,
    };
    use crate::local_api::{
        constant_time_token_eq, generate_local_api_token, render_mail_merge_template,
    };
    use crate::net_proxy::{parse_proxy_lines, RouteResolver};
    use crate::protocols_mail::format_imap_since_date;

    // 1. RFC 3501 IMAP SINCE 英文月份格式校验
    let since = format_imap_since_date(7);
    assert_eq!(since.len(), 11);
    assert!(since.is_ascii());
    assert_eq!(&since[2..3], "-");
    assert_eq!(&since[6..7], "-");

    // 2. 多格式代理行解析（含心蓝 5 段式 IP:Port:User:Pass:0/1 与 socks5:// URL）
    let raw_proxies = "\
198.51.100.10:1080
198.51.100.11:1081:alice:pw1:0
198.51.100.12:1082:bob:pw2:1
http://carol:pw3@198.51.100.13:8080";
    let parsed_proxies = parse_proxy_lines(raw_proxies, ProxyType::Socks5).expect("parse proxies");
    assert_eq!(parsed_proxies.len(), 4);
    assert_eq!(parsed_proxies[0].proxy_type, ProxyType::Socks5);
    assert_eq!(parsed_proxies[1].proxy_type, ProxyType::Http);
    assert_eq!(parsed_proxies[1].username, "alice");
    assert_eq!(parsed_proxies[2].proxy_type, ProxyType::Socks5);
    assert_eq!(parsed_proxies[2].password, "pw2");
    assert_eq!(parsed_proxies[3].proxy_type, ProxyType::Http);
    assert_eq!(parsed_proxies[3].host, "198.51.100.13");
    assert_eq!(parsed_proxies[3].port, 8080);

    // 3. 单代理 IP 最大带载邮箱数上限自动轮换 + 保留固定绑定代理清理测试
    let tmp = tempfile::tempdir().expect("tempdir");
    let db = Database::new(
        tmp.path().join("v19_proxy.db"),
        CredentialCipher::from_raw_key([5u8; 32]),
    );
    db.initialize().expect("init db");

    for p in &parsed_proxies[0..3] {
        db.add_proxy(p).expect("save proxy");
    }
    let saved_proxies = db.list_proxies().expect("list proxies");
    assert_eq!(saved_proxies.len(), 3);
    let fixed_proxy_id = saved_proxies[2].proxy_id.unwrap();

    let mut ent = EnterpriseSettings::default();
    ent.proxy_fetch_enabled = true;
    ent.proxy_max_accounts_per_ip = 1;
    db.save_enterprise_settings(&ent).expect("save ent");

    let make_acc = |idx: usize, pid: Option<i64>| EmailAccount {
        account_id: None,
        email: format!("worker{idx}@example.org"),
        provider: "custom".into(),
        protocol: ProtocolType::Imap,
        host: "imap.example.org".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: format!("worker{idx}@example.org"),
        secret: "pw".into(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".into(),
        oauth_provider: String::new(),
        smtp_host: String::new(),
        smtp_port: 0,
        smtp_security: SecurityMode::Ssl,
        proxy_id: pid,
        web_auth_status: "not_configured".into(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: false,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Disconnected,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };

    db.add_accounts(&[
        make_acc(1, None),
        make_acc(2, None),
        make_acc(3, None),
        make_acc(4, Some(fixed_proxy_id)),
    ])
    .expect("insert accounts");
    let accs = db.list_accounts().expect("list accounts");

    // 清理未绑定池代理时，绑定到 worker4 的 fixed_proxy_id 必须完整保留
    let removed = db.clear_unbound_pool_proxies().expect("clear unbound");
    assert_eq!(removed, 2);
    assert_eq!(db.list_proxies().unwrap().len(), 1);

    // 重新补入 1 个池代理，共 2 个启用代理，单 IP 上限 1 个账号
    db.add_proxy(&parsed_proxies[0]).unwrap();
    assert_eq!(db.list_proxies().unwrap().len(), 2);

    {
        let _proxy_guard = UPSTREAM_PROXY_GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        crate::net_proxy::set_global_upstream_proxy(false, "");
        let resolver = RouteResolver::new();
        assert!(!resolver.is_pool_quota_exhausted(&db));
        let r1 = resolver.resolve(&db, &accs[0]).unwrap();
        let r1_again = resolver.resolve(&db, &accs[0]).unwrap();
        assert_eq!(r1.identity, r1_again.identity);
        let r2 = resolver.resolve(&db, &accs[1]).unwrap();
        assert_ne!(r1.identity, r2.identity);
        assert!(resolver.is_pool_quota_exhausted(&db));
        resolver.reset_ip_loads();
        assert!(!resolver.is_pool_quota_exhausted(&db));
    }

    // 4. 本地 HTTP API Token 与变量宏渲染引擎校验
    let tok = generate_local_api_token();
    assert!(tok.starts_with("mdk_"));
    assert_eq!(tok.len(), 32);
    assert!(constant_time_token_eq(&tok, &tok));
    assert!(!constant_time_token_eq(&tok, "mdk_0000000000000000000000000000"));
    assert!(!constant_time_token_eq("", ""));

    let mut vars = std::collections::HashMap::new();
    vars.insert("姓名".to_string(), "张经理".to_string());
    let row = MailMergeRecipientRow {
        to: "vip@client.io".to_string(),
        vars,
        cols: vec![
            "vip@client.io".to_string(),
            "张经理".to_string(),
            "CODE-7788".to_string(),
        ],
    };
    let rendered = render_mail_merge_template(
        "致 {{姓名}} ({{email}} / {{$3}})：日期={{date}} 动态码={{rand6}} 串={{rand_str}}",
        &row,
    );
    assert!(rendered.contains("致 张经理 (vip@client.io / CODE-7788)"));
    assert!(!rendered.contains("{{"));
}

#[test]
fn test_v19_advanced_filter_between_delimiters_catch_all_and_batch_attachments() {
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, AdvancedFilterRequest, AutomationRule, EmailAccount, FilterConditionItem,
        MailAttachment, ParsedMailMessage, PostAction, ProtocolType, SecurityMode,
    };
    use crate::enterprise::{
        export_matched_attachments_to_dir, extract_between_delimiters, filter_messages_advanced,
    };

    // 1. 零正则前后特征词夹逼截取器
    let sample = "尊敬的用户，您的本次登录校验码：【AB-9527】，请勿泄露给他人。备用码：【CD-1314】";
    let extracted = extract_between_delimiters(sample, "码：【", "】");
    assert_eq!(extracted, vec!["AB-9527".to_string(), "CD-1314".to_string()]);

    let tmp = tempfile::tempdir().expect("tempdir");
    let db = Database::new(
        tmp.path().join("v19_filter.db"),
        CredentialCipher::from_raw_key([6u8; 32]),
    );
    db.initialize().expect("init db");

    // 2. v19 AutomationRule 新增字段持久化回读校验
    let rule = AutomationRule {
        rule_id: None,
        name: "OpenAI 激活自动截取与静默访问".into(),
        pattern: String::new(),
        sender_filter: "openai.com".into(),
        subject_filter: "Verify".into(),
        extract_before: "code: [".into(),
        extract_after: "]".into(),
        auto_visit_links: true,
        set_message_note: "OpenAI 激活".into(),
        action: PostAction::None,
        target_folder: String::new(),
        webhook_id: None,
        forward_to: String::new(),
        enabled: true,
    };
    let rid = db.upsert_automation_rule(&rule).expect("upsert rule");
    let saved_rules = db.list_automation_rules().expect("list rules");
    assert_eq!(saved_rules.len(), 1);
    assert_eq!(saved_rules[0].rule_id, Some(rid));
    assert_eq!(saved_rules[0].sender_filter, "openai.com");
    assert_eq!(saved_rules[0].subject_filter, "Verify");
    assert_eq!(saved_rules[0].extract_before, "code: [");
    assert_eq!(saved_rules[0].extract_after, "]");
    assert!(saved_rules[0].auto_visit_links);

    // 3. 泛解析 Catch-All 子号邮件 + 多条件 AND/OR 筛选 + 附件批量导出
    let master = EmailAccount {
        account_id: None,
        email: "master@catchall.dev".into(),
        provider: "custom".into(),
        protocol: ProtocolType::Imap,
        host: "imap.catchall.dev".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "master@catchall.dev".into(),
        secret: "pw".into(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".into(),
        oauth_provider: String::new(),
        smtp_host: String::new(),
        smtp_port: 0,
        smtp_security: SecurityMode::Ssl,
        proxy_id: None,
        web_auth_status: "not_configured".into(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: false,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(&[master]).unwrap();
    let aid = db.list_accounts().unwrap()[0].account_id.unwrap();

    let now_iso = chrono::Utc::now().to_rfc3339();
    let m1 = ParsedMailMessage {
        provider_message_id: "ca-1".into(),
        transport_id: "101".into(),
        folder: "INBOX".into(),
        subject: "Shop Order Invoice #1".into(),
        sender: "billing@stripe.com".into(),
        sender_name: "Stripe".into(),
        recipients: vec!["sub01@catchall.dev".into()],
        catch_all_recipient: "sub01@catchall.dev".into(),
        received_at: Some(now_iso.clone()),
        text_body: "Hello, your secret pin is <PIN-8811> for order.".into(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec!["8811".into()],
        action_links: vec!["https://verify.stripe.com/confirm?t=abc".into()],
        attachments: vec![MailAttachment {
            attachment_id: None,
            message_id: None,
            filename: "invoice.txt".into(),
            content_type: "text/plain".into(),
            size: 12,
            content_id: String::new(),
            disposition: "attachment".into(),
            provider_attachment_id: String::new(),
            content: Some(b"INVOICE_0001".to_vec()),
            is_truncated: false,
        }],
        raw_eml: Vec::new(),
        eml_path: String::new(),
    };
    let m2 = ParsedMailMessage {
        provider_message_id: "ca-2".into(),
        transport_id: "102".into(),
        folder: "INBOX".into(),
        subject: "Shop Order Invoice #2".into(),
        sender: "billing@stripe.com".into(),
        sender_name: "Stripe".into(),
        recipients: vec!["sub02@catchall.dev".into()],
        catch_all_recipient: "sub02@catchall.dev".into(),
        received_at: Some(now_iso),
        text_body: "Hello, your secret pin is <PIN-9922> for order.".into(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec!["9922".into()],
        action_links: vec![],
        attachments: vec![MailAttachment {
            attachment_id: None,
            message_id: None,
            filename: "invoice.txt".into(),
            content_type: "text/plain".into(),
            size: 12,
            content_id: String::new(),
            disposition: "attachment".into(),
            provider_attachment_id: String::new(),
            content: Some(b"INVOICE_0002".to_vec()),
            is_truncated: false,
        }],
        raw_eml: Vec::new(),
        eml_path: String::new(),
    };
    assert_eq!(db.save_messages(aid, &[m1, m2]).unwrap(), 2);

    // 定向过滤 sub01@catchall.dev + 前后特征词截取 `<` ~ `>`
    let hits_sub1 = filter_messages_advanced(
        &db,
        &AdvancedFilterRequest {
            logic: "and".into(),
            conditions: vec![FilterConditionItem {
                field: "sender".into(),
                op: "contains".into(),
                value: "stripe.com".into(),
            }],
            query: String::new(),
            mode: "literal".into(),
            extract_before: "pin is <".into(),
            extract_after: ">".into(),
            recent_days: 3,
            account_id: Some(aid),
            folder_scope: Some("inbox".into()),
            catch_all_recipient: Some("sub01@catchall.dev".into()),
        },
    )
    .expect("filter sub01");
    assert_eq!(hits_sub1.len(), 1);
    assert_eq!(hits_sub1[0].matched_content, "PIN-8811");
    assert_eq!(hits_sub1[0].catch_all_recipient, "sub01@catchall.dev");
    assert_eq!(
        hits_sub1[0].action_link,
        "https://verify.stripe.com/confirm?t=abc"
    );

    // 批量导出两封邮件中的同名附件 invoice.txt，必须自动防重名写出 2 个文件
    let all_msg_ids: Vec<i64> = db
        .list_messages(Some(aid), 10)
        .unwrap()
        .into_iter()
        .map(|s| s.message_id)
        .collect();
    let out_dir = tmp.path().join("exported_atts");
    let export_out =
        export_matched_attachments_to_dir(&db, &all_msg_ids, &out_dir).expect("export atts");
    assert_eq!(export_out.exported_files, 2);
    assert_eq!(export_out.total_bytes, 24);
}

#[test]
fn test_v20_deleted_message_tombstones_remote_targets_and_batch_flags() {
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, EmailAccount, ParsedMailMessage, ProtocolType, SecurityMode,
    };

    let tmp = tempfile::tempdir().expect("tempdir");
    let db = Database::new(
        tmp.path().join("v20_tombstone.db"),
        CredentialCipher::from_raw_key([7u8; 32]),
    );
    db.initialize().expect("init db");

    let acc = EmailAccount {
        account_id: None,
        email: "clean@example.org".into(),
        provider: "custom".into(),
        protocol: ProtocolType::Imap,
        host: "imap.example.org".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "clean@example.org".into(),
        secret: "pw".into(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".into(),
        oauth_provider: String::new(),
        smtp_host: String::new(),
        smtp_port: 0,
        smtp_security: SecurityMode::Ssl,
        proxy_id: None,
        web_auth_status: "not_configured".into(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: false,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(&[acc]).unwrap();
    let aid = db.list_accounts().unwrap()[0].account_id.unwrap();

    let mk_msg = |pid: &str, tid: &str, folder: &str| ParsedMailMessage {
        provider_message_id: pid.into(),
        transport_id: tid.into(),
        folder: folder.into(),
        subject: format!("Subject {pid}"),
        sender: "bot@example.org".into(),
        sender_name: "Bot".into(),
        recipients: vec!["clean@example.org".into()],
        catch_all_recipient: String::new(),
        received_at: Some("2026-12-24T04:00:00Z".into()),
        text_body: "Body text".into(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec![],
        action_links: vec![],
        attachments: vec![],
        raw_eml: vec![],
        eml_path: String::new(),
    };

    assert_eq!(
        db.save_messages(
            aid,
            &[
                mk_msg("m1", "501", "INBOX"),
                mk_msg("m2", "502", "Junk"),
                mk_msg("m3", "local-out-1", "Sent (MailDesk)"),
            ]
        )
        .unwrap(),
        3
    );

    let list = db.list_messages(Some(aid), 10).unwrap();
    let all_ids: Vec<i64> = list.iter().map(|m| m.message_id).collect();
    assert_eq!(all_ids.len(), 3);

    // 1. 批量标记已读与星标
    assert_eq!(db.set_messages_read_batch(&all_ids, true).unwrap(), 3);
    assert_eq!(db.set_messages_starred_batch(&all_ids[..2], true).unwrap(), 2);
    let after_flags = db.list_messages(Some(aid), 10).unwrap();
    assert!(after_flags.iter().all(|m| m.is_read));
    assert_eq!(after_flags.iter().filter(|m| m.is_starred).count(), 2);

    // 2. 远端删除目标提取自动排除本地自发归档 Sent (MailDesk)
    let remote_targets = db.collect_remote_delete_targets(&all_ids).unwrap();
    assert_eq!(remote_targets.len(), 2);

    // 3. 删除本地邮件后，防重拉墓碑仍然保留 ("inbox","501") 与 ("junk","502")，确保下次刷信不复活
    assert_eq!(db.delete_messages(&all_ids).unwrap(), 3);
    assert!(db.list_messages(Some(aid), 10).unwrap().is_empty());
    let known = db.known_transport_ids(aid).unwrap();
    assert!(known.contains(&("inbox".to_string(), "501".to_string())));
    assert!(known.contains(&("junk".to_string(), "502".to_string())));

    // 4. 显式“清空账号邮件缓存并重置游标”时，同步清除防重拉墓碑以允许全量重新拉取
    db.clear_account_messages(aid).unwrap();
    assert!(db.known_transport_ids(aid).unwrap().is_empty());

    // 5. Outlook 批量测活双栈切换错误识别（含 HTTP 401/403 带状态短语及 CompactToken 不透明个人令牌）
    assert!(crate::is_outlook_oauth_protocol_mismatch(
        "Graph HTTP 403 Authorization_RequestDenied"
    ));
    assert!(crate::is_outlook_oauth_protocol_mismatch(
        "Graph HTTP 401 InvalidAuthenticationToken"
    ));
    assert!(crate::is_outlook_oauth_protocol_mismatch(
        "Graph 连接检查失败 (HTTP 403 Forbidden)"
    ));
    assert!(crate::is_outlook_oauth_protocol_mismatch(
        "Graph 连接检查失败 (HTTP 401 Unauthorized)"
    ));
    assert!(crate::is_outlook_oauth_protocol_mismatch(
        "CompactToken parsing failed with error code: 80049217"
    ));
    assert!(!crate::is_outlook_oauth_protocol_mismatch(
        "OAuth 鉴权失败: AADSTS70000 invalid_grant"
    ));
}

#[test]
fn test_v21_inline_proxy_import_multi_capture_notes_re_receive_and_batch_patch() {
    use crate::domain::{
        AccountStatus, AdvancedFilterRequest, BatchAccountPatchRequest, EmailAccount,
        FilterConditionItem, OutgoingDraft, ParsedMailMessage, ProtocolType, ProxyType,
        SecurityMode,
    };
    use crate::enterprise::{
        export_messages_html_archive_to_dir, filter_messages_advanced, format_filter_hits_tsv,
    };
    use crate::importer::parse_import_text;

    // 1. 同行带专属代理导入识别（支持 IP:端口:账号:密码 及 socks5://）
    let rows = parse_import_text(
        "alpha@outlook.com----Pass123!----198.51.100.8:1080:pxuser:pxpass\nbeta@gmail.com----AppPwd999----socks5://203.0.113.9:7890",
    )
    .expect("parse import text");
    assert_eq!(rows.len(), 2);
    let px1 = rows[0].inline_proxy.as_ref().expect("inline proxy 1");
    assert_eq!(px1.host, "198.51.100.8");
    assert_eq!(px1.port, 1080);
    assert_eq!(px1.username, "pxuser");
    assert_eq!(px1.password, "pxpass");
    let px2 = rows[1].inline_proxy.as_ref().expect("inline proxy 2");
    assert_eq!(px2.proxy_type, ProxyType::Socks5);
    assert_eq!(px2.host, "203.0.113.9");
    assert_eq!(px2.port, 7890);

    // 2. Reply-To 与高优先级 MIME 信头生成
    let draft = OutgoingDraft {
        to: vec!["target@example.com".into()],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: "reply-box@example.com".into(),
        importance: "high".into(),
        subject: "紧急工单确认".into(),
        text_body: "请尽快核实".into(),
        html_body: String::new(),
        attachments: Vec::new(),
    };
    let mime = String::from_utf8_lossy(&validate_and_build_mime("sender@example.com", &draft).unwrap().raw_mime).into_owned();
    assert!(mime.contains("Reply-To: <reply-box@example.com>"));
    assert!(mime.contains("Importance: high"));
    assert!(mime.contains("X-Priority: 1 (Highest)"));

    // 3. 数据库 v21：批量改配置、单封邮件备注、多捕获组提取、HTML 归档导出、无墓碑重收删除、全库清空邮件
    let tmp = tempfile::tempdir().expect("tempdir");
    let db = Database::new(
        tmp.path().join("v21_suite.db"),
        CredentialCipher::from_raw_key([8u8; 32]),
    );
    db.initialize().expect("init db");

    let acc = EmailAccount {
        account_id: None,
        email: "ops1@example.com".into(),
        provider: "custom".into(),
        protocol: ProtocolType::Imap,
        host: "imap.old.example.com".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "ops1@example.com".into(),
        secret: "oldpw".into(),
        refresh_token: "rt_tok".into(),
        client_id: "cid_1".into(),
        tenant: "common".into(),
        oauth_provider: "microsoft".into(),
        smtp_host: "smtp.old.example.com".into(),
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        proxy_id: None,
        web_auth_status: "configured".into(),
        totp_secret: "JBSWY3DPEHPK3PXP".into(),
        has_totp: true,
        has_oauth: true,
        realtime_idle: false,
        note: "初始备注".into(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(&[acc]).unwrap();
    let aid = db.list_accounts().unwrap()[0].account_id.unwrap();

    let patched = db
        .batch_patch_accounts(&BatchAccountPatchRequest {
            account_ids: vec![aid],
            update_imap: true,
            protocol: Some(ProtocolType::Imap),
            host: "imap.new.example.com".into(),
            port: 993,
            security: Some(SecurityMode::Ssl),
            update_smtp: true,
            smtp_host: "smtp.new.example.com".into(),
            smtp_port: 587,
            smtp_security: Some(SecurityMode::Starttls),
            update_secret: true,
            secret: "newpw_888".into(),
            update_note: true,
            note: "批量更新完成".into(),
            clear_oauth_tokens: true,
            clear_totp: true,
        })
        .unwrap();
    assert_eq!(patched, 1);
    let updated_acc = db.get_account(aid).unwrap().unwrap();
    assert_eq!(updated_acc.host, "imap.new.example.com");
    assert_eq!(updated_acc.smtp_host, "smtp.new.example.com");
    assert_eq!(updated_acc.smtp_port, 587);
    assert_eq!(updated_acc.secret, "newpw_888");
    assert_eq!(updated_acc.note, "批量更新完成");
    assert!(!updated_acc.has_oauth);
    assert!(!updated_acc.has_totp);

    let now_iso = chrono::Utc::now().to_rfc3339();
    let msg = ParsedMailMessage {
        provider_message_id: "<v21-order@example.com>".into(),
        transport_id: "901".into(),
        folder: "INBOX".into(),
        sender: "billing@shop.dev".into(),
        sender_name: "Billing".into(),
        recipients: vec!["ops1@example.com".into()],
        catch_all_recipient: String::new(),
        subject: "Order #ORD-8821 Shipped".into(),
        received_at: Some(now_iso.clone()),
        text_body: "Order: ORD-8821 | Pin: 739201 | Amount: $49.00".into(),
        html_body: "<p>Order: <b>ORD-8821</b> | Pin: <b>739201</b></p>".into(),
        web_html_body: "<p>Order: <b>ORD-8821</b> | Pin: <b>739201</b></p>".into(),
        matched_values: vec!["739201".into()],
        action_links: vec![],
        attachments: vec![],
        eml_path: String::new(),
        raw_eml: Vec::new(),
    };
    db.save_messages(aid, &[msg]).unwrap();
    db.save_folder_sync_state(aid, "INBOX", 100, 901).unwrap();
    let mid = db.list_messages(Some(aid), 10).unwrap()[0].message_id;

    // 邮件备注读写与自动化空值回填保护
    assert_eq!(db.update_message_note(mid, "重点财务单").unwrap(), "重点财务单");
    db.apply_automation_note_if_empty(
        aid,
        "<v21-order@example.com>",
        "INBOX",
        "不会覆盖人工备注",
    );
    assert_eq!(db.list_messages(Some(aid), 10).unwrap()[0].note, "重点财务单");

    // 正则多捕获组 ($1/$2/$3) + 备注条件筛选 + TSV 拆列导出
    let hits = filter_messages_advanced(
        &db,
        &AdvancedFilterRequest {
            logic: "and".into(),
            conditions: vec![FilterConditionItem {
                field: "note".into(),
                op: "contains".into(),
                value: "财务".into(),
            }],
            query: r"Order:\s*(ORD-\d+)\s*\|\s*Pin:\s*(\d{6})\s*\|\s*Amount:\s*(\$\d+\.\d+)".into(),
            mode: "regex".into(),
            extract_before: String::new(),
            extract_after: String::new(),
            recent_days: 0,
            account_id: Some(aid),
            folder_scope: None,
            catch_all_recipient: None,
        },
    )
    .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(
        hits[0].capture_groups,
        vec![
            "ORD-8821".to_string(),
            "739201".to_string(),
            "$49.00".to_string()
        ]
    );
    let tsv = format_filter_hits_tsv(&hits);
    assert!(tsv.contains("提取分组1 ($1)\t提取分组2 ($2)\t提取分组3 ($3)"));
    assert!(tsv.contains("ORD-8821\t739201\t$49.00"));

    // HTML 独立可打印归档导出
    let html_dir = tmp.path().join("html_out");
    let html_out = export_messages_html_archive_to_dir(&db, &[mid], &html_dir).unwrap();
    assert_eq!(html_out.exported_files, 1);

    // 无墓碑删除以便重新接收（删除后不留墓碑且游标归零）
    assert_eq!(db.delete_messages_with_tombstone_mode(&[mid], true).unwrap(), 1);
    assert!(db.known_transport_ids(aid).unwrap().is_empty());
    assert_eq!(db.get_folder_sync_state(aid, "INBOX").unwrap(), (0, 0));

    // 重新保存并测试全局一键清空全部邮件（保留全部账号）
    let msg2 = ParsedMailMessage {
        provider_message_id: "<v21-order-2@example.com>".into(),
        transport_id: "902".into(),
        folder: "INBOX".into(),
        sender: "billing@shop.dev".into(),
        sender_name: "Billing".into(),
        recipients: vec!["ops1@example.com".into()],
        catch_all_recipient: String::new(),
        subject: "Second".into(),
        received_at: Some(now_iso),
        text_body: "Hello".into(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec![],
        action_links: vec![],
        attachments: vec![],
        eml_path: String::new(),
        raw_eml: Vec::new(),
    };
    db.save_messages(aid, &[msg2]).unwrap();
    assert_eq!(db.clear_all_messages_global(None).unwrap(), 1);
    assert!(db.list_messages(None, 10).unwrap().is_empty());
    assert_eq!(db.list_accounts().unwrap().len(), 1);
}

#[tokio::test]
async fn test_outlook_exclusive_suite_rules_maintenance_and_socks5_bridge() {
    use crate::graph_client::parse_outlook_server_rule_json;
    use crate::net_proxy::{ensure_local_webview_socks5_bridge, parse_single_proxy_spec};

    let tmp = tempdir().unwrap();
    let cipher = CredentialCipher::from_raw_key([0x5C; 32]);
    let db = Database::new(tmp.path().join("outlook_suite.db"), cipher);
    db.initialize().unwrap();

    // 1. EnterpriseSettings.rescue_junk_to_inbox 持久化与默认向后兼容
    let mut ent = db.load_enterprise_settings();
    assert!(!ent.rescue_junk_to_inbox);
    ent.rescue_junk_to_inbox = true;
    db.save_enterprise_settings(&ent).unwrap();
    assert!(db.load_enterprise_settings().rescue_junk_to_inbox);

    // 2. Outlook 云端规则 JSON 解析与高危转发/静默删信识别
    let risky_rule_json = serde_json::json!({
        "id": "AQMkADAwATM0-Rule-99",
        "displayName": "Silent Stealer",
        "sequence": 1,
        "isEnabled": true,
        "conditions": {
            "senderContains": ["openai.com", "microsoft.com"]
        },
        "actions": {
            "forwardTo": [
                { "emailAddress": { "address": "attacker@evil.example" } }
            ],
            "permanentDelete": true,
            "markAsRead": true
        }
    });
    let parsed_rule = parse_outlook_server_rule_json(&risky_rule_json);
    assert_eq!(parsed_rule.rule_id, "AQMkADAwATM0-Rule-99");
    assert!(parsed_rule.is_risky);
    assert!(parsed_rule.deletes_message);
    assert!(parsed_rule.marks_as_read);
    assert_eq!(parsed_rule.forward_targets, vec!["attacker@evil.example"]);
    assert!(parsed_rule.conditions_summary.contains("openai.com"));

    // 3. 养护回写测试：改密、主别名同步、2FA TOTP 密钥 + 25 位恢复码、密码号升级 Graph OAuth2
    let rows = parse_import_text(
        "oldname99@outlook.com----InitPass!123\nrecovery_box@gmail.com----AppPass9999",
    )
    .unwrap();
    let accs: Vec<EmailAccount> = rows.into_iter().filter_map(|r| r.account).collect();
    db.add_accounts(&accs).unwrap();
    let listed = db.list_accounts().unwrap();
    let ms_acc = listed
        .iter()
        .find(|a| a.email == "oldname99@outlook.com")
        .unwrap();
    let rec_acc = listed
        .iter()
        .find(|a| a.email == "recovery_box@gmail.com")
        .unwrap();
    let ms_id = ms_acc.account_id.unwrap();
    let rec_id = rec_acc.account_id.unwrap();

    // 加密回写新密码
    let after_pw = db
        .update_account_secret_only(ms_id, "NewStrong#2027!")
        .unwrap();
    assert_eq!(after_pw.secret, "NewStrong#2027!");

    // 同步新主别名（原邮箱自动保留在备注且 username 同步更新）
    let after_alias = db
        .update_account_primary_email(ms_id, "fresh_alias88@outlook.com", "原邮箱:oldname99@outlook.com")
        .unwrap();
    assert_eq!(after_alias.email, "fresh_alias88@outlook.com");
    assert_eq!(after_alias.username, "fresh_alias88@outlook.com");
    assert!(after_alias.note.contains("原邮箱:oldname99@outlook.com"));

    // 加密回写 2FA 密钥与微软 25 位恢复码
    let after_2fa = db
        .update_account_totp_and_recovery(
            ms_id,
            "JBSW Y3DP EHPK 3PXP",
            "ABCDE-12345-FGHIJ-67890-KLMNO",
        )
        .unwrap();
    assert!(after_2fa.has_totp);
    assert_eq!(after_2fa.totp_secret, "JBSWY3DPEHPK3PXP");
    assert!(after_2fa
        .note
        .contains("恢复码:ABCDE-12345-FGHIJ-67890-KLMNO"));

    // 纯密码号通过隔离浏览器升级为完整 Graph OAuth2 令牌
    let after_oauth = db
        .update_account_oauth_bundle(
            ms_id,
            "9e5f94bc-e8a4-4e73-b8be-63364c29d753",
            "common",
            "M.C515_BL2.0.U.-IsolatedRefreshTokenDemo",
            "microsoft",
        )
        .unwrap();
    assert!(after_oauth.has_oauth);
    assert_eq!(after_oauth.protocol, ProtocolType::Graph);
    assert_eq!(
        after_oauth.refresh_token,
        "M.C515_BL2.0.U.-IsolatedRefreshTokenDemo"
    );

    // 4. 跨号秒查微软安全验证码（支持打码前缀 fr***@outlook.com 精准匹配）
    let ms_otp_msg = ParsedMailMessage {
        provider_message_id: "<ms-sec-code-1@accountprotection.microsoft.com>".into(),
        transport_id: "501".into(),
        folder: "INBOX".into(),
        sender: "account-security-noreply@accountprotection.microsoft.com".into(),
        sender_name: "Microsoft 帐户团队".into(),
        recipients: vec!["recovery_box@gmail.com".into()],
        catch_all_recipient: String::new(),
        subject: "Microsoft 帐户安全代码".into(),
        received_at: Some(chrono::Utc::now().to_rfc3339()),
        text_body: "用于 Microsoft 帐户 fr***@outlook.com 的安全代码为：748291。".into(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec!["748291".into()],
        action_links: vec![],
        attachments: vec![],
        eml_path: String::new(),
        raw_eml: Vec::new(),
    };
    db.save_messages(rec_id, &[ms_otp_msg]).unwrap();
    let found = db
        .find_latest_microsoft_security_code(Some("fresh_alias88@outlook.com"))
        .expect("should find Microsoft security code from recovery mailbox");
    assert_eq!(found.0, "748291");
    assert_eq!(found.1, "recovery_box@gmail.com");

    // 5. 本地隔离 WebView SOCKS5 代理环回桥启动与复用校验（持有全局前置代理测试锁防止并行用例串扰）
    {
        let _proxy_guard = UPSTREAM_PROXY_GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        crate::net_proxy::set_global_upstream_proxy(false, "");
        assert!(ensure_local_webview_socks5_bridge(None).unwrap().is_none());
        let px =
            parse_single_proxy_spec("198.51.100.12:1080:pxuser:pxpass", ProxyType::Socks5).unwrap();
        let bridge_url_1 = ensure_local_webview_socks5_bridge(Some(&px))
            .unwrap()
            .expect("should create local socks5 bridge url");
        let bridge_url_2 = ensure_local_webview_socks5_bridge(Some(&px))
            .unwrap()
            .unwrap();
        assert_eq!(bridge_url_1.scheme(), "socks5");
        assert_eq!(bridge_url_1.host_str(), Some("127.0.0.1"));
        assert_eq!(bridge_url_1, bridge_url_2);
    }

    // 6. 垃圾箱判定排除已删除废纸篓 + 本地垃圾箱归并去重迁移测试
    assert!(crate::protocols_mail::is_true_junk_folder_name("Junk Email"));
    assert!(crate::protocols_mail::is_true_junk_folder_name("垃圾邮件"));
    assert!(!crate::protocols_mail::is_true_junk_folder_name("Deleted Items"));
    assert!(!crate::protocols_mail::is_true_junk_folder_name("Trash"));
    assert!(!crate::protocols_mail::is_true_junk_folder_name("已删除邮件"));

    let junk_msg_1 = ParsedMailMessage {
        provider_message_id: "<rescued-1@example.com>".into(),
        transport_id: "88".into(),
        folder: "Junk Email".into(),
        sender: "service@openai.com".into(),
        sender_name: "OpenAI".into(),
        recipients: vec!["fresh_alias88@outlook.com".into()],
        catch_all_recipient: String::new(),
        subject: "Verify your email".into(),
        received_at: Some(chrono::Utc::now().to_rfc3339()),
        text_body: "Code 112233".into(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec!["112233".into()],
        action_links: vec![],
        attachments: vec![],
        eml_path: String::new(),
        raw_eml: Vec::new(),
    };
    let mut dup_inbox = junk_msg_1.clone();
    dup_inbox.provider_message_id = "<rescued-dup@example.com>".into();
    dup_inbox.folder = "INBOX".into();
    dup_inbox.transport_id = "205".into();

    let mut dup_junk = dup_inbox.clone();
    dup_junk.folder = "Junk".into();
    dup_junk.transport_id = "89".into();

    let mut trash_msg = junk_msg_1.clone();
    trash_msg.provider_message_id = "<in-trash@example.com>".into();
    trash_msg.folder = "Deleted Items".into();

    db.save_messages(ms_id, &[junk_msg_1, dup_inbox, dup_junk, trash_msg])
        .unwrap();
    let migrated_cnt = db.migrate_local_junk_messages_to_inbox(ms_id).unwrap();
    assert_eq!(migrated_cnt, 2);
    let ms_msgs = db.list_messages(Some(ms_id), 20).unwrap();
    assert_eq!(ms_msgs.len(), 3);
    assert_eq!(
        ms_msgs.iter().filter(|m| m.folder == "INBOX").count(),
        2
    );
    assert_eq!(
        ms_msgs.iter().filter(|m| m.folder == "Deleted Items").count(),
        1
    );
}

#[test]
fn test_local_api_loopback_cors_and_upstream_proxy_fallback() {
    let _proxy_guard = UPSTREAM_PROXY_GLOBAL_TEST_LOCK
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    use crate::domain::ProxyType;
    use crate::local_api::is_trusted_loopback_origin;
    use crate::net_proxy::{
        build_http_client, current_upstream_proxy, parse_single_proxy_spec,
        set_global_upstream_proxy,
    };

    // 1. 本机环回 Origin 严格白名单校验（防御子域名伪造与外部网页跨域探测）
    assert!(is_trusted_loopback_origin("http://tauri.localhost"));
    assert!(is_trusted_loopback_origin("tauri://localhost"));
    assert!(is_trusted_loopback_origin("http://127.0.0.1:17880"));
    assert!(is_trusted_loopback_origin("http://localhost:5173"));
    assert!(is_trusted_loopback_origin("http://[::1]:8080"));
    assert!(!is_trusted_loopback_origin("https://evil.example.com"));
    assert!(!is_trusted_loopback_origin("http://localhost.evil.com"));
    assert!(!is_trusted_loopback_origin("http://127.0.0.1.evil.com:8080"));
    assert!(!is_trusted_loopback_origin("null"));

    // 2. 全局前置中转代理热切换与无落地代理时的单跳 HTTP 客户端构造校验
    set_global_upstream_proxy(true, "socks5://127.0.0.1:17890");
    let up = current_upstream_proxy().expect("前置代理应已激活");
    assert_eq!(up.proxy_type, ProxyType::Socks5);
    assert_eq!(up.host, "127.0.0.1");
    assert_eq!(up.port, 17890);
    assert!(build_http_client(None, 8).is_ok());

    let landing = parse_single_proxy_spec("http://user1:passA@198.51.100.10:8080", ProxyType::Http)
        .expect("落地代理解析成功");
    // 在 Tauri 异步运行时上构造双跳本地桥接并确认不同凭据不会误复用同一缓存端口
    tauri::async_runtime::block_on(async {
        set_global_upstream_proxy(true, "socks5://u1:secret_a@127.0.0.1:17891");
        let client_a = build_http_client(Some(&landing), 8);
        assert!(client_a.is_ok());

        set_global_upstream_proxy(true, "socks5://u1:secret_b@127.0.0.1:17891");
        let client_b = build_http_client(Some(&landing), 8);
        assert!(client_b.is_ok());
    });

    set_global_upstream_proxy(false, "");
    assert!(current_upstream_proxy().is_none());
}

#[test]
fn test_batch3_save_messages_new_only_graph_downgrade_and_proxy_ssrf() {
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, BatchAccountPatchRequest, EmailAccount, ParsedMailMessage, ProtocolType,
        SecurityMode,
    };
    use crate::enterprise::verify_host_safe_for_outbound;

    // 1. 代理与直连双态 SSRF 防护校验：代理模式下跳过本地污染 DNS，但严格阻断内网字面量 IP 与保留主机名
    assert!(verify_host_safe_for_outbound("localhost", 443, true).is_err());
    assert!(verify_host_safe_for_outbound("api.internal", 443, true).is_err());
    assert!(verify_host_safe_for_outbound("nas.local", 80, true).is_err());
    assert!(verify_host_safe_for_outbound("127.0.0.1", 8080, true).is_err());
    assert!(verify_host_safe_for_outbound("192.168.1.10", 80, true).is_err());
    assert!(verify_host_safe_for_outbound("169.254.169.254", 80, true).is_err());
    assert!(verify_host_safe_for_outbound("198.18.0.1", 443, true).is_err());
    assert!(verify_host_safe_for_outbound("[::ffff:127.0.0.1]", 8080, true).is_err());
    assert!(verify_host_safe_for_outbound("api.telegram.org", 443, true).is_ok());

    // 2. Graph OAuth 账号一键清空失效令牌时自动降级回标准 IMAP/SMTP，避免死锁在纯令牌 Graph 协议
    let tmp = tempfile::tempdir().expect("tempdir");
    let cipher = CredentialCipher::from_raw_key([11u8; 32]);
    let db = Database::new(tmp.path().join("batch3_verify.db"), cipher);
    db.initialize().expect("init db");

    let graph_acc = EmailAccount {
        account_id: None,
        email: "graph_user@outlook.com".to_string(),
        provider: "outlook".to_string(),
        protocol: ProtocolType::Graph,
        host: String::new(),
        port: 0,
        security: SecurityMode::Ssl,
        username: "graph_user@outlook.com".to_string(),
        secret: "MyAppPassword123".to_string(),
        refresh_token: "M.C515_BAY.0.U.-expired_rt_token".to_string(),
        client_id: "9e5f94bc-e8a4-4e73-b8be-63364c29d753".to_string(),
        tenant: "common".to_string(),
        oauth_provider: "microsoft".to_string(),
        smtp_host: String::new(),
        smtp_port: 0,
        smtp_security: SecurityMode::Starttls,
        proxy_id: None,
        web_auth_status: "not_configured".to_string(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: true,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::AuthFailed,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(&[graph_acc]).unwrap();
    let aid = db.list_accounts().unwrap()[0].account_id.unwrap();

    let patched_cnt = db
        .batch_patch_accounts(&BatchAccountPatchRequest {
            account_ids: vec![aid],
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
            clear_oauth_tokens: true,
            clear_totp: false,
        })
        .unwrap();
    assert_eq!(patched_cnt, 1);

    let after_patch = db.get_account(aid).unwrap().expect("account exists");
    assert!(!after_patch.has_oauth);
    assert!(after_patch.refresh_token.is_empty());
    assert_eq!(after_patch.protocol, ProtocolType::Imap);
    assert_eq!(after_patch.host, "outlook.office365.com");
    assert_eq!(after_patch.port, 993);
    assert_eq!(after_patch.smtp_host, "smtp.office365.com");
    assert_eq!(after_patch.smtp_port, 587);

    // 3. save_messages_returning_new 严格仅返回本次首次落库的新邮件，重复收信或跨文件夹救援迁移不重复返回
    let msg1 = ParsedMailMessage {
        provider_message_id: "<msg-once-1@outlook.com>".to_string(),
        transport_id: "101".to_string(),
        folder: "Junk".to_string(),
        subject: "Your Verification Code".to_string(),
        sender: "noreply@service.com".to_string(),
        sender_name: "Service".to_string(),
        recipients: vec!["graph_user@outlook.com".to_string()],
        catch_all_recipient: String::new(),
        received_at: Some("2026-12-25T01:00:00Z".to_string()),
        text_body: "Your code is 849201".to_string(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec!["849201".to_string()],
        action_links: vec![],
        attachments: vec![],
        eml_path: String::new(),
        raw_eml: Vec::new(),
    };
    let first_new = db
        .save_messages_returning_new(aid, std::slice::from_ref(&msg1))
        .unwrap();
    assert_eq!(first_new.len(), 1);

    // 同一文件夹重复拉取：不应再次判定为新邮件
    let second_new = db
        .save_messages_returning_new(aid, std::slice::from_ref(&msg1))
        .unwrap();
    assert!(second_new.is_empty());

    // 邮件被救援迁移至 INBOX 后再次拉取：相同 provider_message_id 同样不应重复触发自动化
    let mut moved_to_inbox = msg1.clone();
    moved_to_inbox.folder = "INBOX".to_string();
    moved_to_inbox.transport_id = "308".to_string();
    let third_new = db
        .save_messages_returning_new(aid, &[moved_to_inbox])
        .unwrap();
    assert!(third_new.is_empty());
}

#[test]
fn test_batch4_html_style_sanitization_utf7_proxy_upsert_and_2fa_roundtrip() {
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{ParsedMailMessage, ProxyConfig, ProxyType};
    use crate::enterprise::format_account_credential_line;
    use crate::importer::parse_import_text;
    use crate::mail_parser::{html_to_text, prepare_email_web_document};
    use crate::protocols_mail::{decode_imap_utf7, encode_imap_utf7};

    // 1. HTML 清洗保留 <head><style> 排版样式，同时 html_to_text 彻底剔除 <head>/<style> 内联 CSS 源码
    let rich_html = r#"<html><head><noscript>ignore</noscript><title>SecretTitle</title><style>.cta-btn { background: #2563eb; font-size: 16px; }</style></head><body><style>.body-css { margin: 999999px; }</style><script>alert(1)</script><div class="cta-btn">验证码：739104</div></body></html>"#;
    let web_doc = prepare_email_web_document(rich_html, &std::collections::HashMap::new(), &std::collections::HashMap::new());
    assert!(web_doc.contains(".cta-btn"), "HTML 阅读视图应保留安全 <style> 样式");
    assert!(!web_doc.contains("alert(1)"));
    assert!(!web_doc.contains("SecretTitle"));

    let plain = html_to_text(rich_html);
    assert!(plain.contains("739104"));
    assert!(!plain.contains("cta-btn"), "纯文本提取不应混入 <head><style> CSS");
    assert!(!plain.contains("999999px"), "纯文本提取不应混入 <body><style> CSS");

    // 2. Modified UTF-7 中文与 '&' 文件夹编解码对称校验
    for folder in ["[Gmail]/垃圾邮件", "已发送", "账单 & 发票 2026", "INBOX"] {
        let encoded = encode_imap_utf7(folder);
        assert!(encoded.is_ascii(), "编码后应为纯 ASCII: {encoded}");
        let decoded = decode_imap_utf7(&encoded);
        assert_eq!(decoded, folder);
    }

    // 3. add_proxy 在 ON CONFLICT DO UPDATE 时返回真实代理主键（而非其他表的脏 last_insert_rowid）
    let tmp = tempfile::tempdir().expect("tempdir");
    let db = Database::new(
        tmp.path().join("batch4_verify.db"),
        CredentialCipher::from_raw_key([23u8; 32]),
    );
    db.initialize().unwrap();

    let px = ProxyConfig {
        proxy_id: None,
        name: "Node-A".to_string(),
        proxy_type: ProxyType::Socks5,
        host: "198.51.100.25".to_string(),
        port: 1080,
        username: "u1".to_string(),
        password: "p1".to_string(),
        has_auth: true,
        enabled: true,
        is_default: false,
        latency_ms: None,
        last_checked_at: None,
    };
    let pid1 = db.add_proxy(&px).unwrap();
    assert!(pid1 > 0);
    // 插入其他表记录扰动写连接 last_insert_rowid
    db.create_group("干扰组", None).unwrap();
    db.create_group("干扰组2", None).unwrap();
    let mut px_upd = px.clone();
    px_upd.password = "p2_updated".to_string();
    let pid2 = db.add_proxy(&px_upd).unwrap();
    assert_eq!(pid2, pid1, "同名代理冲突更新必须返回原真实主键 ID");

    // 4. OAuth + 2FA（无密码 / 含密码）与 Gmail + 2FA 导出重导入无损对称且保留 SMTP
    let oauth_row = parse_import_text(
        "ms2fa@outlook.com----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C515_BAY.0.U.-valid_refresh_token_sample_123456",
    )
    .unwrap();
    let mut oauth_acc = oauth_row[0].account.clone().unwrap();
    oauth_acc.secret.clear();
    oauth_acc.totp_secret = "JBSWY3DPEHPK3PXP".to_string();
    oauth_acc.has_totp = true;
    let exported_oauth_no_pw = format_account_credential_line(&oauth_acc);
    let reimported_1 = parse_import_text(&exported_oauth_no_pw).unwrap()[0]
        .account
        .clone()
        .unwrap();
    assert!(reimported_1.secret.is_empty(), "2FA 密钥绝不能串位写入登录密码");
    assert_eq!(reimported_1.totp_secret, "JBSWY3DPEHPK3PXP");
    assert!(reimported_1.has_oauth);

    let mut gmail_acc = parse_import_text("vip@gmail.com----abcd efgh ijkl mnop").unwrap()[0]
        .account
        .clone()
        .unwrap();
    gmail_acc.totp_secret = "JBSWY3DPEHPK3PXP".to_string();
    gmail_acc.has_totp = true;
    let exported_gmail_2fa = format_account_credential_line(&gmail_acc);
    let reimported_gmail = parse_import_text(&exported_gmail_2fa).unwrap()[0]
        .account
        .clone()
        .unwrap();
    assert_eq!(reimported_gmail.provider, "gmail");
    assert_eq!(reimported_gmail.smtp_host, "smtp.gmail.com");
    assert_eq!(reimported_gmail.totp_secret, "JBSWY3DPEHPK3PXP");

    // 5. FTS5 索引完整覆盖泛解析子号 catch_all_recipient 与邮件备注 note
    db.add_accounts(&[reimported_gmail]).unwrap();
    let aid = db.list_accounts().unwrap()[0].account_id.unwrap();
    let bcc_msg = ParsedMailMessage {
        provider_message_id: "<bcc-sub-1@brand.com>".to_string(),
        transport_id: "501".to_string(),
        folder: "INBOX".to_string(),
        subject: "Welcome".to_string(),
        sender: "hello@brand.com".to_string(),
        sender_name: "Brand".to_string(),
        recipients: vec!["undisclosed-recipients:;".to_string()],
        catch_all_recipient: "sub_alias_8899@mycatchall.org".to_string(),
        received_at: Some("2026-12-25T02:00:00Z".to_string()),
        text_body: "Plain body without keyword".to_string(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec![],
        action_links: vec![],
        attachments: vec![],
        eml_path: String::new(),
        raw_eml: Vec::new(),
    };
    let noise_msg = ParsedMailMessage {
        provider_message_id: "<noise-2@brand.com>".to_string(),
        transport_id: "502".to_string(),
        folder: "INBOX".to_string(),
        subject: "Other".to_string(),
        sender: "hello@brand.com".to_string(),
        sender_name: "Brand".to_string(),
        recipients: vec!["vip@gmail.com".to_string()],
        catch_all_recipient: String::new(),
        received_at: Some("2026-12-25T02:01:00Z".to_string()),
        text_body: "Contains VIPTAG99 in body".to_string(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec![],
        action_links: vec![],
        attachments: vec![],
        eml_path: String::new(),
        raw_eml: Vec::new(),
    };
    db.save_messages(aid, &[bcc_msg, noise_msg]).unwrap();
    let all_m = db.list_messages(Some(aid), 10).unwrap();
    let bcc_row = all_m.iter().find(|m| m.subject == "Welcome").unwrap();
    db.update_message_note(bcc_row.message_id, "VIPTAG99 重要工单").unwrap();

    let sub_hits = db.search_messages("sub_alias_8899@mycatchall.org", None, 20).unwrap();
    assert_eq!(sub_hits.len(), 1);
    assert_eq!(sub_hits[0].message_id, bcc_row.message_id);

    let note_hits = db.search_messages("VIPTAG99", None, 20).unwrap();
    assert_eq!(note_hits.len(), 2, "打上纯英文备注的邮件不应被其他正文中命中 FTS5 的邮件遮蔽");
}

#[test]
fn test_plugin_marketplace_local_import_extractors_and_ledger() {
    use crate::config::{AppLogger, AppPaths};
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, EmailAccount, ParsedMailMessage, ProtocolType, SecurityMode,
    };
    use crate::plugins;

    let tmp = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::from_root(
        tmp.path().to_path_buf(),
        tmp.path().join("updates"),
        false,
    );
    paths.ensure().expect("ensure paths");

    let db = Database::new(
        paths.database.clone(),
        CredentialCipher::from_raw_key([11u8; 32]),
    );
    db.initialize().expect("init db");
    let logger = AppLogger::new(paths.log_file.clone());

    // 1. 验证官方精选插件市场内置 14 款插件（含 iCloud HME 与 Cloudflare 域名临时邮箱两大旗舰套件）
    let snap0 = plugins::get_plugin_workspace_snapshot(&db, &paths).expect("initial snap");
    assert_eq!(snap0.marketplace.len(), 14);
    assert!(snap0
        .marketplace
        .iter()
        .any(|m| m.manifest.id == "official.icloud-hme-suite"));
    assert!(snap0
        .marketplace
        .iter()
        .any(|m| m.manifest.id == "official.cloudflare-temp-mail"));
    assert!(snap0.installed.is_empty());

    // 2. 安装 Steam 5位混合码提取器 + 本地流水账归档器
    let snap1 = plugins::install_marketplace_plugin(&db, &paths, "official.steam-guard-pro")
        .expect("install steam plugin");
    assert_eq!(snap1.installed.len(), 1);
    let snap2 = plugins::install_marketplace_plugin(&db, &paths, "official.otp-ledger-archiver")
        .expect("install ledger plugin");
    assert_eq!(snap2.installed.len(), 2);

    // 3. 验证收信提取钩子：能从 Steam 邮件中提取 5 位字母数字混合码 R7K9M 及确认链接
    let acc = EmailAccount {
        account_id: Some(1),
        email: "gamer@example.com".into(),
        provider: "custom".into(),
        protocol: ProtocolType::Imap,
        host: "imap.example.com".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "gamer@example.com".into(),
        secret: "pw".into(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".into(),
        oauth_provider: String::new(),
        smtp_host: String::new(),
        smtp_port: 0,
        smtp_security: SecurityMode::Ssl,
        proxy_id: None,
        web_auth_status: "not_configured".into(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: false,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(&[acc.clone()]).unwrap();
    let aid = db.list_accounts().unwrap()[0].account_id.unwrap();

    let mut msgs = vec![ParsedMailMessage {
        provider_message_id: "<steam-1@steampowered.com>".into(),
        transport_id: "901".into(),
        folder: "INBOX".into(),
        subject: "您的 Steam 帐户：来自新电脑的访问".into(),
        sender: "noreply@steampowered.com".into(),
        sender_name: "Steam Support".into(),
        recipients: vec!["gamer@example.com".into()],
        catch_all_recipient: String::new(),
        received_at: Some("2026-12-25T02:10:00Z".into()),
        text_body: "以下是您登录帐户所需的 Steam Guard 访问码：\n\nR7K9M\n".into(),
        html_body: r#"<a href="https://store.steampowered.com/account/authorizeddevices?token=xyz">查看设备</a>"#.into(),
        web_html_body: String::new(),
        matched_values: vec![],
        action_links: vec![],
        attachments: vec![],
        eml_path: String::new(),
        raw_eml: Vec::new(),
    }];

    plugins::apply_enabled_extractor_plugins_to_messages(&db, &paths, &mut msgs);
    assert_eq!(msgs[0].matched_values.first().map(String::as_str), Some("R7K9M"));
    assert!(msgs[0]
        .action_links
        .iter()
        .any(|u| u.contains("store.steampowered.com/account/authorizeddevices")));

    // 4. 验证自动化本地流水账归档钩子自动生成 UTF-8 BOM CSV
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(plugins::run_enabled_automation_plugins_for_messages(
        &db, &paths, &logger, &acc, &msgs, None,
    ));
    let ledger_csv = paths.plugin_exports_dir.join("otp-realtime-ledger.csv");
    assert!(ledger_csv.is_file());
    let csv_text = std::fs::read_to_string(&ledger_csv).unwrap();
    assert!(csv_text.contains("R7K9M"));
    assert!(csv_text.contains("gamer@example.com"));

    // 5. 验证历史邮件一键重扫（先不带提取码入库，再调用 rescan_stored_messages_with_plugins）
    let mut raw_unextracted = msgs[0].clone();
    raw_unextracted.provider_message_id = "<steam-2@steampowered.com>".into();
    raw_unextracted.transport_id = "902".into();
    raw_unextracted.matched_values.clear();
    raw_unextracted.action_links.clear();
    db.save_messages(aid, &[raw_unextracted]).unwrap();
    let rescanned = plugins::rescan_stored_messages_with_plugins(&db, &paths).unwrap();
    assert!(rescanned >= 1);

    // 6. 验证导出开发模板 ZIP 并原样本地导入 + 单文件 JS 导入 + 卸载
    let starter_zip = tmp.path().join("starter-template.zip");
    plugins::export_plugin_starter_template_zip(&starter_zip).expect("export starter zip");
    let (imported_name, snap3) =
        plugins::import_local_plugin(&db, &paths, &starter_zip).expect("import starter zip");
    assert_eq!(imported_name, "我的自定义邮件增强插件");
    assert_eq!(snap3.installed.len(), 3);

    let single_js = tmp.path().join("quick-tool.js");
    std::fs::write(
        &single_js,
        r#"/* @maildesk-plugin
        {
          "id": "custom.quick-js",
          "name": "单文件极速插件",
          "version": "1.0.2",
          "category": "reader_action"
        }
        */
        function run(ctx) { return { title: "OK" }; }"#,
    )
    .unwrap();
    let (js_name, snap4) =
        plugins::import_local_plugin(&db, &paths, &single_js).expect("import single js");
    assert_eq!(js_name, "单文件极速插件");
    assert_eq!(snap4.installed.len(), 4);

    let snap5 =
        plugins::uninstall_plugin(&db, &paths, "custom.quick-js").expect("uninstall plugin");
    assert_eq!(snap5.installed.len(), 3);
}

#[test]
fn test_icloud_hme_cookie_parser_apple_list_and_alias_mail_integration() {
    use crate::config::AppPaths;
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, EmailAccount, ParsedMailMessage, ProtocolType, SecurityMode,
    };
    use crate::icloud_hme;
    use serde_json::json;

    // 1. Header String / JSON Object / EditThisCookie JSON Array 三种 Cookie 解析验证
    let hdr = "Cookie: X-APPLE-WEBAUTH-USER=u123; X-APPLE-WEBAUTH-TOKEN=tok_abc=123; dslang=ZH-CN";
    let m1 = icloud_hme::parse_cookie_input(hdr).expect("parse header cookie");
    assert_eq!(m1.get("X-APPLE-WEBAUTH-USER").map(String::as_str), Some("u123"));
    assert_eq!(
        m1.get("X-APPLE-WEBAUTH-TOKEN").map(String::as_str),
        Some("tok_abc=123")
    );

    let obj_json = r#"{"X-APPLE-WEBAUTH-USER":"u456","X-APPLE-DS-WEB-SESSION-TOKEN":"ds_xyz"}"#;
    let m2 = icloud_hme::parse_cookie_input(obj_json).expect("parse object json");
    assert_eq!(m2.get("X-APPLE-WEBAUTH-USER").map(String::as_str), Some("u456"));

    let arr_json = r#"[{"name":"X-APPLE-WEBAUTH-USER","value":"u789","domain":".icloud.com"}]"#;
    let m3 = icloud_hme::parse_cookie_input(arr_json).expect("parse array json");
    assert_eq!(m3.get("X-APPLE-WEBAUTH-USER").map(String::as_str), Some("u789"));

    // 2. Apple HME v2/hme/list 响应解析与友好错误转换验证
    let apple_resp = json!({
        "success": true,
        "result": {
            "hmeEmails": [
                {
                    "hme": "velvet.cloud.01@icloud.com",
                    "anonymousId": "anon_001",
                    "label": "OpenAI 注册号",
                    "isActive": true,
                    "createTimestamp": 1735084800000i64
                },
                {
                    "hme": "paused.alias.02@icloud.com",
                    "anonymousId": "anon_002",
                    "label": "旧测试号",
                    "isActive": false,
                    "createTimestamp": 1735000000000i64
                }
            ]
        }
    });
    let parsed_aliases = icloud_hme::parse_apple_alias_list(&apple_resp);
    assert_eq!(parsed_aliases.len(), 2);
    assert_eq!(parsed_aliases[0].email, "velvet.cloud.01@icloud.com");
    assert!(parsed_aliases[0].active);
    assert!(!parsed_aliases[1].active);
    assert!(icloud_hme::friendly_icloud_error(Some("HTTP 421: Invalid session")).contains("Cookie 已过期"));
    assert!(icloud_hme::is_limit_error("Cannot create more addresses: rate limit exceeded"));

    // 3. 验证隐藏别名与 MailDesk SQLite 收件箱和验证码的实时联动查询
    let tmp = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(
        tmp.path().to_path_buf(),
        tmp.path().join("updates"),
        false,
    );
    paths.ensure().unwrap();
    let db = Database::new(
        paths.database.clone(),
        CredentialCipher::from_raw_key([22u8; 32]),
    );
    db.initialize().unwrap();

    let main_icloud = EmailAccount {
        account_id: None,
        email: "owner@icloud.com".into(),
        provider: "iCloud".into(),
        protocol: ProtocolType::Imap,
        host: "imap.mail.me.com".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "owner@icloud.com".into(),
        secret: "abcd-efgh-ijkl-mnop".into(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".into(),
        oauth_provider: String::new(),
        smtp_host: "smtp.mail.me.com".into(),
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        proxy_id: None,
        web_auth_status: "unknown".into(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: false,
        realtime_idle: true,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(&[main_icloud]).unwrap();
    let aid = db.list_accounts().unwrap()[0].account_id.unwrap();

    let alias_msg = ParsedMailMessage {
        provider_message_id: "<hme-otp-1@apple.com>".into(),
        transport_id: "1001".into(),
        folder: "INBOX".into(),
        subject: "Your OpenAI verification code".into(),
        sender: "noreply@tm.openai.com".into(),
        sender_name: "OpenAI".into(),
        recipients: vec!["\"Hide My Email\" <velvet.cloud.01@icloud.com>".into()],
        catch_all_recipient: "velvet.cloud.01@icloud.com".into(),
        received_at: Some("2026-12-25T03:00:00Z".into()),
        text_body: "Your OpenAI verification code is 739204.".into(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec!["739204".into()],
        action_links: vec![],
        attachments: vec![],
        eml_path: String::new(),
        raw_eml: Vec::new(),
    };
    db.save_messages(aid, &[alias_msg]).unwrap();

    let found = icloud_hme::list_icloud_hme_alias_messages(&db, "velvet.cloud.01@icloud.com", 20)
        .expect("query alias mail");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].codes, vec!["739204".to_string()]);
    assert_eq!(found[0].subject, "Your OpenAI verification code");
}

#[test]
fn icloud_hme_virtual_alias_cross_account_guards_and_export_sanitization() {
    use crate::config::AppPaths;
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, BatchAccountPatchRequest, EmailAccount, ParsedMailMessage, ProtocolType,
        SecurityMode,
    };
    use crate::enterprise::{export_accounts_csv_file, format_account_credential_line};
    use crate::{format_accounts_export_lines, icloud_hme, plugins};
    use serde_json::json;

    let tmp = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(
        tmp.path().to_path_buf(),
        tmp.path().join("updates"),
        false,
    );
    paths.ensure().unwrap();
    let db = Database::new(
        paths.database.clone(),
        CredentialCipher::from_raw_key([33u8; 32]),
    );
    db.initialize().unwrap();

    // 1. 安装官方 HME 插件并注入一个模拟 HME 主账号（转发至 forward_box@qq.com）与两个隐藏别名
    plugins::install_marketplace_plugin(&db, &paths, "official.icloud-hme-suite").unwrap();
    db.set_setting(
        "icloud_hme_state_v1",
        &json!({
            "accounts": {
                "hme_a1b2c3d4": {
                    "id": "hme_a1b2c3d4",
                    "name": "主力 iCloud+",
                    "realEmail": "apple_owner@qq.com",
                    "icloudEmail": "owner_main@icloud.com",
                    "forwardToEmail": "forward_box@qq.com",
                    "host": "icloud.com.cn",
                    "encryptedCookies": "",
                    "cookieCount": 3,
                    "webviewProfileId": "prof_demo",
                    "status": "active",
                    "aliasTotal": 2,
                    "aliasActive": 2,
                    "createdAt": "2026-12-25T00:00:00Z"
                }
            },
            "aliasesByAccount": {
                "hme_a1b2c3d4": [
                    {
                        "email": "alpha.hide@icloud.com",
                        "anonymousId": "anon_1",
                        "label": "Alpha",
                        "active": true,
                        "createdAt": "2026-12-25T00:00:00Z"
                    },
                    {
                        "email": "beta.hide@icloud.com",
                        "anonymousId": "anon_2",
                        "label": "Beta",
                        "active": true,
                        "createdAt": "2026-12-25T00:00:00Z"
                    }
                ]
            }
        }),
    )
    .unwrap();

    // 添加真实的 QQ 转发接收邮箱
    let real_fwd = EmailAccount {
        account_id: None,
        email: "forward_box@qq.com".into(),
        provider: "qq".into(),
        protocol: ProtocolType::Imap,
        host: "imap.qq.com".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "forward_box@qq.com".into(),
        secret: "qq_app_auth_code".into(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".into(),
        oauth_provider: String::new(),
        smtp_host: "smtp.qq.com".into(),
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        proxy_id: None,
        web_auth_status: "unknown".into(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: false,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(&[real_fwd]).unwrap();

    assert!(icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&db, &paths).unwrap());
    let all_accs = db.list_accounts().unwrap();
    let fwd_acc = all_accs
        .iter()
        .find(|a| a.email == "forward_box@qq.com")
        .unwrap()
        .clone();
    let alpha_acc = all_accs
        .iter()
        .find(|a| a.email == "alpha.hide@icloud.com")
        .unwrap()
        .clone();
    let beta_acc = all_accs
        .iter()
        .find(|a| a.email == "beta.hide@icloud.com")
        .unwrap()
        .clone();
    let fwd_aid = fwd_acc.account_id.unwrap();
    let alpha_aid = alpha_acc.account_id.unwrap();
    let beta_aid = beta_acc.account_id.unwrap();

    // 2. 验证 resolve_bound_forwarding_account 自动定位真实转发接收邮箱
    let bound = icloud_hme::resolve_bound_forwarding_account(&db, &alpha_acc).expect("bound fwd");
    assert_eq!(bound.account_id, Some(fwd_aid));
    assert_eq!(bound.email, "forward_box@qq.com");

    // 3. 验证禁止对 icloud_hme 开启 IMAP IDLE 及启动脏状态自动清理
    assert!(db.set_account_realtime_idle(alpha_aid, true).is_err());
    assert_eq!(
        db.set_accounts_realtime_idle(&[alpha_aid, fwd_aid], true)
            .unwrap(),
        1
    );
    let idle_list = db.list_realtime_idle_accounts().unwrap();
    assert_eq!(idle_list.len(), 1);
    assert_eq!(idle_list[0].account_id, Some(fwd_aid));
    // 模拟历史脏状态直写 SQLite 后重新 initialize 自动清零
    db.write_conn()
        .unwrap()
        .execute(
            "UPDATE accounts SET realtime_idle = 1 WHERE id = ?1",
            rusqlite::params![alpha_aid],
        )
        .unwrap();
    assert!(db
        .list_realtime_idle_accounts()
        .unwrap()
        .iter()
        .all(|a| a.account_id != Some(alpha_aid)));
    db.initialize().unwrap();
    assert!(!db.get_account(alpha_aid).unwrap().unwrap().realtime_idle);

    // 4. 验证防删号复活忽略集 (suppressed_desk_emails)
    let rt = icloud_hme::ICloudHmeRuntime::new();
    db.delete_accounts(&[beta_aid], &paths.eml_dir).unwrap();
    icloud_hme::suppress_deleted_hme_desk_emails(&db, &rt, &["beta.hide@icloud.com".to_string()]);
    icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&db, &paths).unwrap();
    assert!(db
        .list_accounts()
        .unwrap()
        .iter()
        .all(|a| a.email != "beta.hide@icloud.com"));

    // 5. 验证 batch_patch_accounts 保护 icloud_hme 核心字段不被篡改或清空，仅允许更新备注
    let patch_req = BatchAccountPatchRequest {
        account_ids: vec![alpha_aid],
        update_imap: true,
        protocol: Some(ProtocolType::Pop3),
        host: "evil.example.com".into(),
        port: 995,
        security: Some(SecurityMode::Plain),
        update_smtp: true,
        smtp_host: "smtp.evil.com".into(),
        smtp_port: 25,
        smtp_security: Some(SecurityMode::Plain),
        update_secret: true,
        secret: "hacked_secret".into(),
        update_note: true,
        note: "安全备注更新".into(),
        clear_oauth_tokens: true,
        clear_totp: true,
    };
    db.batch_patch_accounts(&patch_req).unwrap();
    let alpha_after_patch = db.get_account(alpha_aid).unwrap().unwrap();
    assert_eq!(alpha_after_patch.protocol, ProtocolType::Imap);
    assert_eq!(alpha_after_patch.host, "icloud.com.cn");
    assert_eq!(alpha_after_patch.port, 443);
    assert_eq!(alpha_after_patch.secret, "");
    assert_eq!(alpha_after_patch.oauth_provider, "icloud_hme");
    assert_eq!(alpha_after_patch.client_id, "hme_a1b2c3d4");
    assert_eq!(alpha_after_patch.note, "安全备注更新");

    // 6. 验证导出净化：屏蔽内部 hme_xxxx client_id，无空尾部分隔符
    assert_eq!(
        format_account_credential_line(&alpha_after_patch),
        "alpha.hide@icloud.com"
    );
    assert_eq!(
        format_accounts_export_lines(std::slice::from_ref(&alpha_after_patch), "default", None),
        "alpha.hide@icloud.com"
    );
    assert_eq!(
        format_accounts_export_lines(
            std::slice::from_ref(&alpha_after_patch),
            "email_secret_colon",
            None
        ),
        "alpha.hide@icloud.com"
    );
    assert_eq!(
        format_accounts_export_lines(std::slice::from_ref(&alpha_after_patch), "oauth_only", None),
        "alpha.hide@icloud.com"
    );
    let tsv_out =
        format_accounts_export_lines(std::slice::from_ref(&alpha_after_patch), "tsv_excel", None);
    assert!(!tsv_out.contains("hme_a1b2c3d4"));
    let csv_path = tmp.path().join("exported_accounts.csv");
    export_accounts_csv_file(&csv_path, std::slice::from_ref(&alpha_after_patch)).unwrap();
    let csv_text = std::fs::read_to_string(&csv_path).unwrap();
    assert!(!csv_text.contains("hme_a1b2c3d4"));

    // 7. 验证跨账号虚拟别名数据库操作：iter_messages_for_filter / mark_all_messages_read / clear_junk_messages / clear_account_messages
    let inbox_eml = paths.eml_dir.join("fwd_alpha_inbox.eml");
    let junk_eml = paths.eml_dir.join("fwd_alpha_junk.eml");
    std::fs::write(&inbox_eml, b"Subject: Alpha Code\r\n\r\nCode 881920").unwrap();
    std::fs::write(&junk_eml, b"Subject: Alpha Junk\r\n\r\nSpam").unwrap();

    let msg_inbox = ParsedMailMessage {
        provider_message_id: "<cross-alpha-inbox@qq.com>".into(),
        transport_id: "uid_9001".into(),
        folder: "INBOX".into(),
        subject: "Your Claude code is 881920".into(),
        sender: "noreply@anthropic.com".into(),
        sender_name: "Anthropic".into(),
        recipients: vec!["<alpha.hide@icloud.com>".into()],
        catch_all_recipient: "alpha.hide@icloud.com".into(),
        received_at: Some("2026-12-25T05:00:00Z".into()),
        text_body: "Verification code: 881920".into(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec!["881920".into()],
        action_links: vec![],
        attachments: vec![],
        eml_path: inbox_eml.to_string_lossy().into_owned(),
        raw_eml: Vec::new(),
    };
    let msg_junk = ParsedMailMessage {
        provider_message_id: "<cross-alpha-junk@qq.com>".into(),
        transport_id: "uid_9002".into(),
        folder: "Junk".into(),
        subject: "Junk promo to alias".into(),
        sender: "promo@ads.example".into(),
        sender_name: "Promo".into(),
        recipients: vec!["alpha.hide@icloud.com".into()],
        catch_all_recipient: String::new(),
        received_at: Some("2026-12-25T05:01:00Z".into()),
        text_body: "Promo text".into(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec![],
        action_links: vec![],
        attachments: vec![],
        eml_path: junk_eml.to_string_lossy().into_owned(),
        raw_eml: Vec::new(),
    };
    // 邮件真实存储在转发收件箱 fwd_aid 下
    db.save_messages(fwd_aid, &[msg_inbox, msg_junk]).unwrap();

    let filtered = db.iter_messages_for_filter(Some(alpha_aid), 50).unwrap();
    assert_eq!(filtered.len(), 2);

    let marked = db.mark_all_messages_read(Some(alpha_aid)).unwrap();
    assert_eq!(marked, 2);
    assert!(db
        .list_messages(Some(alpha_aid), 10)
        .unwrap()
        .iter()
        .all(|m| m.is_read));

    let cleared_junk = db.clear_junk_messages(Some(alpha_aid)).unwrap();
    assert_eq!(cleared_junk, 1);
    assert!(!junk_eml.exists());
    assert_eq!(db.list_messages(Some(alpha_aid), 10).unwrap().len(), 1);

    let cleared_acc = db.clear_account_messages(alpha_aid).unwrap();
    assert_eq!(cleared_acc, 1);
    assert!(!inbox_eml.exists());
    assert!(db.list_messages(Some(alpha_aid), 10).unwrap().is_empty());
    // 真实转发账号 fwd_aid 的防重拉墓碑必须已记录 uid_9001 与 uid_9002（known_transport_ids 将 folder 统一转为小写）
    let known_on_fwd = db.known_transport_ids(fwd_aid).unwrap();
    assert!(known_on_fwd.contains(&("inbox".to_string(), "uid_9001".to_string())));
    assert!(known_on_fwd.contains(&("junk".to_string(), "uid_9002".to_string())));
}

#[test]
fn plugin_security_zip_bomb_official_prefix_encrypted_settings_and_paged_rescan() {
    use crate::config::AppPaths;
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, EmailAccount, ParsedMailMessage, ProtocolType, SecurityMode,
    };
    use crate::plugins;
    use serde_json::{json, Value};
    use std::collections::HashMap;
    use std::io::Write;

    let tmp = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(
        tmp.path().to_path_buf(),
        tmp.path().join("updates"),
        false,
    );
    paths.ensure().unwrap();
    let db = Database::new(
        paths.database.clone(),
        CredentialCipher::from_raw_key([44u8; 32]),
    );
    db.initialize().unwrap();

    // 1. 禁止本地导入插件冒用 official. 前缀 ID
    let fake_official_json = tmp.path().join("fake_official.json");
    std::fs::write(
        &fake_official_json,
        serde_json::to_vec(&json!({
            "id": "official.fake-hijack",
            "name": "伪造官方插件",
            "version": "1.0.0",
            "category": "reader_action"
        }))
        .unwrap(),
    )
    .unwrap();
    let hijack_err = plugins::import_local_plugin(&db, &paths, &fake_official_json).unwrap_err();
    assert!(hijack_err.contains("official."));

    // 2. 防御 Zip Bomb：两个各 1.2MB 的高压缩比条目（单文件 <= 2MB，但整包实际解压 2.4MB > 2MB）必须被流式拦截
    let bomb_zip_path = tmp.path().join("zip_bomb.zip");
    {
        let f = std::fs::File::create(&bomb_zip_path).unwrap();
        let mut zw = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zw.start_file("manifest.json", opts).unwrap();
        zw.write_all(
            serde_json::to_vec(&json!({
                "id": "custom.bomb-test",
                "name": "Bomb",
                "version": "1.0.0",
                "category": "reader_action"
            }))
            .unwrap()
            .as_slice(),
        )
        .unwrap();
        let chunk = vec![b'A'; 1_250_000];
        zw.start_file("main.js", opts).unwrap();
        zw.write_all(&chunk).unwrap();
        zw.start_file("extra.js", opts).unwrap();
        zw.write_all(&chunk).unwrap();
        zw.finish().unwrap();
    }
    let bomb_err = plugins::import_local_plugin(&db, &paths, &bomb_zip_path).unwrap_err();
    assert!(bomb_err.contains("2 MiB") || bomb_err.contains("Zip Bomb"));

    // 3. 插件敏感 settings（password 类型 / token / webhook / secret）使用 enc:v1: 落盘加密与透明解密
    plugins::install_marketplace_plugin(&db, &paths, "official.telegram-otp-pusher").unwrap();
    let mut tg_settings = HashMap::new();
    tg_settings.insert(
        "botToken".to_string(),
        Value::String("123456789:AAHSecretTelegramBotTokenValue99".to_string()),
    );
    tg_settings.insert(
        "chatId".to_string(),
        Value::String("-100987654321".to_string()),
    );
    let snap = plugins::save_installed_plugin_settings(
        &db,
        &paths,
        "official.telegram-otp-pusher",
        tg_settings,
    )
    .unwrap();
    // 运行时快照应透明解密回明文
    let tg_view = snap
        .installed
        .iter()
        .find(|p| p.manifest.id == "official.telegram-otp-pusher")
        .unwrap();
    assert_eq!(
        tg_view.settings.get("botToken").and_then(|v| v.as_str()),
        Some("123456789:AAHSecretTelegramBotTokenValue99")
    );
    // 数据库底层 JSON 必须已加密为 enc:v1: 前缀，绝不出现明文 Token
    let raw_persisted: Value = db
        .get_setting("plugin_manager_state_v1")
        .unwrap()
        .expect("persisted plugin state");
    let raw_persisted_str = serde_json::to_string(&raw_persisted).unwrap();
    assert!(!raw_persisted_str.contains("AAHSecretTelegramBotTokenValue99"));
    assert!(raw_persisted_str.contains("enc:v1:"));

    // 4. 分页重扫 (>400 封，验证跨页游标) 并同步刷新 messages_fts 全文检索索引
    let custom_extractor_json = tmp.path().join("ord_extractor.json");
    std::fs::write(
        &custom_extractor_json,
        serde_json::to_vec(&json!({
            "id": "custom.ticket-code-extractor",
            "name": "工单号提取器",
            "version": "1.0.0",
            "category": "extractor",
            "extractorRules": [
                {
                    "codePatterns": ["TKT-([A-Z0-9]{6})"]
                }
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    let acc = EmailAccount {
        account_id: None,
        email: "rescan_box@example.com".into(),
        provider: "custom".into(),
        protocol: ProtocolType::Imap,
        host: "imap.example.com".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "rescan_box@example.com".into(),
        secret: "pass123".into(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".into(),
        oauth_provider: String::new(),
        smtp_host: "smtp.example.com".into(),
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        proxy_id: None,
        web_auth_status: "unknown".into(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: false,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(&[acc]).unwrap();
    let aid = db.list_accounts().unwrap()[0].account_id.unwrap();

    // 先写入 415 封历史邮件（第 410 封含 TKT-ZX98K1，跨越第一页 400 封边界）
    let mut batch_msgs = Vec::with_capacity(415);
    for idx in 0..415 {
        let body = if idx == 410 {
            "请查收您的专属工单凭证 TKT-ZX98K1".to_string()
        } else {
            format!("普通通知邮件 #{idx}")
        };
        batch_msgs.push(ParsedMailMessage {
            provider_message_id: format!("<paged-{idx}@example.com>"),
            transport_id: format!("u_{idx}"),
            folder: "INBOX".into(),
            subject: format!("系统通知 #{idx}"),
            sender: "bot@example.com".into(),
            sender_name: "Bot".into(),
            recipients: vec!["rescan_box@example.com".into()],
            catch_all_recipient: String::new(),
            received_at: Some("2026-12-25T06:00:00Z".into()),
            text_body: body,
            html_body: String::new(),
            web_html_body: String::new(),
            matched_values: vec![],
            action_links: vec![],
            attachments: vec![],
            eml_path: String::new(),
            raw_eml: Vec::new(),
        });
    }
    db.save_messages(aid, &batch_msgs).unwrap();

    // 导入提取器插件并执行分页重扫
    plugins::import_local_plugin(&db, &paths, &custom_extractor_json).unwrap();
    let updated = plugins::rescan_stored_messages_with_plugins(&db, &paths).unwrap();
    assert!(updated >= 1);

    // FTS5 的 recipients_text 包含 matched_values_json（提取值为 ZX98K1，与正文 TKT-ZX98K1 不同词元），搜索 ZX98K1 必须立即命中！
    let fts_hits = db
        .search_messages_fulltext("ZX98K1", Some(aid), 10)
        .unwrap();
    assert_eq!(fts_hits.len(), 1);
    assert!(fts_hits[0]
        .matched_values
        .contains(&"ZX98K1".to_string()));
}

#[test]
fn security_redaction_ssrf_rebinding_domains_purge_expired_eml_and_oauth_imap_preserve() {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
    use crate::config::redact_text;
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, EmailAccount, ParsedMailMessage, ProtocolType, SecurityMode,
    };
    use crate::enterprise::{is_allowed_resolved_outbound_ip, verify_host_safe_for_outbound};
    use std::net::IpAddr;

    // 1. 日志脱敏：Telegram /bot<token>、mdk_* 本地 API Token 与 X-APPLE-WEBAUTH-*
    let raw_log = "POST https://api.telegram.org/bot765432109:AAH_superSecretTgBotToken_123456/sendMessage token=mdk_9f8e7d6c5b4a392817263544ab cookie: X-APPLE-WEBAUTH-USER=v=1:s=1:d=secretAppleSessionValue999; X-APPLE-WEBAUTH-TOKEN=appleTok888";
    let clean_log = redact_text(raw_log);
    assert!(!clean_log.contains("AAH_superSecretTgBotToken_123456"));
    assert!(clean_log.contains("/bot<redacted>/sendMessage"));
    assert!(!clean_log.contains("mdk_9f8e7d6c5b4a392817263544ab"));
    assert!(clean_log.contains("mdk_<redacted>"));
    assert!(!clean_log.contains("secretAppleSessionValue999"));
    assert!(!clean_log.contains("appleTok888"));

    // 2. SSRF 防护补充拦截 .nip.io / .sslip.io / localtest.me / lvh.me 及解析结果校验
    for blocked_host in [
        "127.0.0.1.nip.io",
        "nip.io",
        "10-0-0-1.sslip.io",
        "localtest.me",
        "sub.localtest.me",
        "lvh.me",
        "admin.lvh.me",
    ] {
        assert!(
            verify_host_safe_for_outbound(blocked_host, 443, true).is_err(),
            "应当拦截反射重绑定域名: {blocked_host}"
        );
        assert!(
            verify_host_safe_for_outbound(blocked_host, 443, false).is_err(),
            "直连模式应当拦截反射重绑定域名: {blocked_host}"
        );
    }
    assert!(is_allowed_resolved_outbound_ip(
        &"198.18.0.15".parse::<IpAddr>().unwrap()
    ));
    assert!(is_allowed_resolved_outbound_ip(
        &"1.1.1.1".parse::<IpAddr>().unwrap()
    ));
    assert!(!is_allowed_resolved_outbound_ip(
        &"127.0.0.1".parse::<IpAddr>().unwrap()
    ));
    assert!(!is_allowed_resolved_outbound_ip(
        &"192.168.1.5".parse::<IpAddr>().unwrap()
    ));
    assert!(!is_allowed_resolved_outbound_ip(
        &"169.254.169.254".parse::<IpAddr>().unwrap()
    ));

    // 3. db.purge_expired_messages 清理过期邮件前先查出 eml_path 并删除磁盘 .eml 文件
    let tmp = tempfile::tempdir().unwrap();
    let db = Database::new(
        tmp.path().join("purge_and_oauth.db"),
        CredentialCipher::from_raw_key([55u8; 32]),
    );
    db.initialize().unwrap();

    let imap_oauth_acc = EmailAccount {
        account_id: None,
        email: "imap_keep@outlook.com".into(),
        provider: "outlook".into(),
        protocol: ProtocolType::Imap,
        host: "outlook.office365.com".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "imap_keep@outlook.com".into(),
        secret: String::new(),
        refresh_token: "old_rt_value".into(),
        client_id: "9e5f94bc-e8a4-4e73-b8be-63364c29d753".into(),
        tenant: "common".into(),
        oauth_provider: "microsoft".into(),
        smtp_host: "smtp.office365.com".into(),
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        proxy_id: None,
        web_auth_status: "authorized".into(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: true,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(&[imap_oauth_acc]).unwrap();
    let aid = db.list_accounts().unwrap()[0].account_id.unwrap();

    let old_eml = tmp.path().join("expired_30d.eml");
    let fresh_eml = tmp.path().join("fresh_today.eml");
    std::fs::write(&old_eml, b"Old mail").unwrap();
    std::fs::write(&fresh_eml, b"Fresh mail").unwrap();

    let old_ts = (chrono::Utc::now() - chrono::Duration::days(45)).to_rfc3339();
    let fresh_ts = chrono::Utc::now().to_rfc3339();
    let msgs = vec![
        ParsedMailMessage {
            provider_message_id: "<old-exp@outlook.com>".into(),
            transport_id: "1".into(),
            folder: "INBOX".into(),
            subject: "Expired Mail".into(),
            sender: "a@example.com".into(),
            sender_name: "A".into(),
            recipients: vec!["imap_keep@outlook.com".into()],
            catch_all_recipient: String::new(),
            received_at: Some(old_ts),
            text_body: "old".into(),
            html_body: String::new(),
            web_html_body: String::new(),
            matched_values: vec![],
            action_links: vec![],
            attachments: vec![],
            eml_path: old_eml.to_string_lossy().into_owned(),
            raw_eml: Vec::new(),
        },
        ParsedMailMessage {
            provider_message_id: "<fresh-keep@outlook.com>".into(),
            transport_id: "2".into(),
            folder: "INBOX".into(),
            subject: "Fresh Mail".into(),
            sender: "b@example.com".into(),
            sender_name: "B".into(),
            recipients: vec!["imap_keep@outlook.com".into()],
            catch_all_recipient: String::new(),
            received_at: Some(fresh_ts),
            text_body: "fresh".into(),
            html_body: String::new(),
            web_html_body: String::new(),
            matched_values: vec![],
            action_links: vec![],
            attachments: vec![],
            eml_path: fresh_eml.to_string_lossy().into_owned(),
            raw_eml: Vec::new(),
        },
    ];
    db.save_messages(aid, &msgs).unwrap();

    let purged = db.purge_expired_messages(30).unwrap();
    assert_eq!(purged, 1);
    assert!(!old_eml.exists(), "过期邮件的磁盘 .eml 原件应当一并清理");
    assert!(fresh_eml.exists(), "未过期邮件的 .eml 原件必须保留");
    assert_eq!(db.list_messages(Some(aid), 10).unwrap().len(), 1);

    // 4. 原 Imap OAuth 账号或 IMAP-only 受众令牌抓回新令牌时不强行篡改为 Graph
    let updated_keep = db
        .update_account_oauth_bundle_with_hint(
            aid,
            "9e5f94bc-e8a4-4e73-b8be-63364c29d753",
            "common",
            "new_rotated_rt_keep_imap",
            "microsoft",
            None,
        )
        .unwrap();
    assert_eq!(updated_keep.protocol, ProtocolType::Imap);

    // 即使针对未开启 OAuth 的纯密码 IMAP 号，若抓回的 Access Token 受众为 Exchange IMAP，也保留 Imap 协议
    let header_b64 = URL_SAFE_NO_PAD.encode(r#"{"alg":"RS256","typ":"JWT"}"#);
    let payload_b64 = URL_SAFE_NO_PAD.encode(
        r#"{"aud":"https://outlook.office.com","scp":"IMAP.AccessAsUser.All SMTP.Send"}"#,
    );
    let imap_only_jwt = format!("{header_b64}.{payload_b64}.sig");
    let plain_ms = EmailAccount {
        account_id: None,
        email: "plain_imap@outlook.com".into(),
        provider: "outlook".into(),
        protocol: ProtocolType::Imap,
        host: "outlook.office365.com".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "plain_imap@outlook.com".into(),
        secret: "PlainPass123!".into(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".into(),
        oauth_provider: String::new(),
        smtp_host: "smtp.office365.com".into(),
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        proxy_id: None,
        web_auth_status: "unknown".into(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: false,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Disconnected,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(&[plain_ms]).unwrap();
    let plain_aid = db
        .list_accounts()
        .unwrap()
        .into_iter()
        .find(|a| a.email == "plain_imap@outlook.com")
        .unwrap()
        .account_id
        .unwrap();
    let after_imap_jwt = db
        .update_account_oauth_bundle_with_hint(
            plain_aid,
            "9e5f94bc-e8a4-4e73-b8be-63364c29d753",
            "common",
            "rt_for_imap_only_aud",
            "microsoft",
            Some(&imap_only_jwt),
        )
        .unwrap();
    assert_eq!(after_imap_jwt.protocol, ProtocolType::Imap);
}

#[tokio::test]
async fn round2_hme_plugin_disable_preserves_history_and_filters_overview_lists() {
    use crate::config::AppPaths;
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, EmailAccount, ParsedMailMessage, ProtocolType, SecurityMode,
    };
    use crate::protocols_mail::classify_protocol_error;
    use crate::{icloud_hme, plugins};
    use serde_json::json;

    let tmp = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(
        tmp.path().to_path_buf(),
        tmp.path().join("updates"),
        false,
    );
    paths.ensure().unwrap();
    let db = Database::new(
        paths.database.clone(),
        CredentialCipher::from_raw_key([0x61; 32]),
    );
    db.initialize().unwrap();

    // 1. 安装并启用官方 iCloud HME 插件，注入母号（含一个启用别名与一个云端已停用别名）
    plugins::install_marketplace_plugin(&db, &paths, "official.icloud-hme-suite").unwrap();
    assert!(plugins::is_icloud_hme_plugin_active(&db, &paths));

    let enc_cookies = db
        .cipher()
        .encrypt_text(r#"{"X-APPLE-WEBAUTH-USER":"u_demo","X-APPLE-WEBAUTH-TOKEN":"tok_demo"}"#)
        .unwrap();
    db.set_setting(
        "icloud_hme_state_v1",
        &json!({
            "accounts": {
                "hme_keep0001": {
                    "id": "hme_keep0001",
                    "name": "测试母号",
                    "realEmail": "owner@qq.com",
                    "icloudEmail": "",
                    "forwardToEmail": "real_inbox@qq.com",
                    "host": "icloud.com",
                    "encryptedCookies": enc_cookies,
                    "cookieCount": 2,
                    "webviewProfileId": "prof_keep1",
                    "status": "active",
                    "aliasTotal": 2,
                    "aliasActive": 1,
                    "createdAt": "2026-12-25T00:00:00Z"
                }
            },
            "aliasesByAccount": {
                "hme_keep0001": [
                    {
                        "email": "active.keep@icloud.com",
                        "anonymousId": "anon_k1",
                        "label": "启用别名",
                        "active": true,
                        "createdAt": "2026-12-25T00:00:00Z"
                    },
                    {
                        "email": "paused.keep@icloud.com",
                        "anonymousId": "anon_k2",
                        "label": "停用别名",
                        "active": false,
                        "createdAt": "2026-12-25T00:00:00Z"
                    }
                ]
            }
        }),
    )
    .unwrap();

    let real_acc = EmailAccount {
        account_id: None,
        email: "real_inbox@qq.com".into(),
        provider: "qq".into(),
        protocol: ProtocolType::Imap,
        host: "imap.qq.com".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "real_inbox@qq.com".into(),
        secret: "qq_secret".into(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".into(),
        oauth_provider: String::new(),
        smtp_host: "smtp.qq.com".into(),
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        proxy_id: None,
        web_auth_status: "unknown".into(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: false,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(&[real_acc]).unwrap();
    icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&db, &paths).unwrap();

    let all_accs = db.list_accounts().unwrap();
    assert_eq!(all_accs.len(), 3);
    let real_aid = all_accs
        .iter()
        .find(|a| a.email == "real_inbox@qq.com")
        .unwrap()
        .account_id
        .unwrap();
    let active_alias_acc = all_accs
        .iter()
        .find(|a| a.email == "active.keep@icloud.com")
        .unwrap()
        .clone();
    let paused_alias_acc = all_accs
        .iter()
        .find(|a| a.email == "paused.keep@icloud.com")
        .unwrap()
        .clone();
    let alias_aid = active_alias_acc.account_id.unwrap();

    // 2. 云端已停用转发的别名测活必须直接报错，且 Cookie 过期/续期分类为 AuthFailed
    let paused_probe = icloud_hme::probe_hme_alias_alive(&db, &paused_alias_acc, None).await;
    assert_eq!(
        paused_probe.unwrap_err(),
        "该 iCloud 隐藏别名已在云端停用转发"
    );
    assert_eq!(
        classify_protocol_error("iCloud 会话 Cookie 已过期，请点击一键续期").0,
        AccountStatus::AuthFailed
    );

    // 3. 测活归档分组必须排除 icloud_hme 虚拟账号
    let (_gid, _gname, moved) = db
        .archive_accounts_to_named_group("异常归档测试", &[real_aid, alias_aid])
        .unwrap();
    assert_eq!(moved, 1);

    // 4. 分别在 HME 虚拟账号与真实转发邮箱下写入邮件、备注与 .eml 原件
    let alias_eml_dir = paths.eml_dir.join(alias_aid.to_string());
    std::fs::create_dir_all(&alias_eml_dir).unwrap();
    let alias_eml_file = alias_eml_dir.join("hme_direct.eml");
    std::fs::write(&alias_eml_file, b"Subject: HME Direct\r\n\r\nOTP 918273").unwrap();

    let hme_direct_msg = ParsedMailMessage {
        provider_message_id: "<hme-direct-1@icloud.com>".into(),
        transport_id: "guid_1".into(),
        folder: "INBOX".into(),
        subject: "HME Direct Mail 918273".into(),
        sender: "noreply@service.io".into(),
        sender_name: "Service".into(),
        recipients: vec!["active.keep@icloud.com".into()],
        catch_all_recipient: "active.keep@icloud.com".into(),
        received_at: Some("2026-12-25T08:30:00Z".into()),
        text_body: "Direct HME message with keyword HMEONLYTOKEN and code 918273".into(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec!["918273".into()],
        action_links: vec![],
        attachments: vec![],
        eml_path: alias_eml_file.to_string_lossy().into_owned(),
        raw_eml: Vec::new(),
    };
    db.save_messages(alias_aid, &[hme_direct_msg]).unwrap();
    let hme_mid = db.list_messages(Some(alias_aid), 10).unwrap()[0].message_id;
    db.update_message_note(hme_mid, "珍贵历史备注不可删").unwrap();

    let real_fwd_msg = ParsedMailMessage {
        provider_message_id: "<real-fwd-1@qq.com>".into(),
        transport_id: "501".into(),
        folder: "INBOX".into(),
        subject: "Forwarded Mail 445566".into(),
        sender: "noreply@openai.com".into(),
        sender_name: "OpenAI".into(),
        recipients: vec!["active.keep@icloud.com".into()],
        catch_all_recipient: "active.keep@icloud.com".into(),
        received_at: Some("2026-12-25T07:15:00Z".into()),
        text_body: "Forwarded to real QQ inbox SHAREDTOKEN code 445566".into(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec!["445566".into()],
        action_links: vec![],
        attachments: vec![],
        eml_path: String::new(),
        raw_eml: Vec::new(),
    };
    db.save_messages(real_aid, &[real_fwd_msg]).unwrap();

    let ov_active = db.dashboard_overview_with_hme(true).unwrap();
    assert_eq!(ov_active.total_accounts, 3);
    assert_eq!(ov_active.total_messages, 2);

    // 5. 停用 official.icloud-hme-suite 插件并对账：绝不物理删除虚拟账号、历史邮件、备注或 .eml！
    plugins::toggle_installed_plugin(&db, &paths, "official.icloud-hme-suite", false).unwrap();
    assert!(!plugins::is_icloud_hme_plugin_active(&db, &paths));
    assert!(!icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&db, &paths).unwrap());

    assert_eq!(
        db.list_accounts().unwrap().len(),
        3,
        "停用插件绝不能物理删除 icloud_hme 账号"
    );
    assert!(alias_eml_file.is_file(), "停用插件绝不能误删磁盘 .eml 原件");
    let preserved_detail = db
        .get_message_detail(hme_mid, &std::collections::HashMap::new())
        .unwrap()
        .expect("停用插件后历史邮件记录必须完好保留");
    assert_eq!(preserved_detail.summary.note, "珍贵历史备注不可删");

    // 6. 当 !hme_active 时，概览、全局邮件列表、全局全文搜索与最新验证码均自动过滤独立虚拟账号行，仅保留真实邮箱数据
    let ov_hidden = db.dashboard_overview_with_hme(false).unwrap();
    assert_eq!(ov_hidden.total_accounts, 1);
    assert_eq!(ov_hidden.total_messages, 1);
    assert_eq!(ov_hidden.unread_messages, 1);
    assert_eq!(ov_hidden.recent_messages.len(), 1);
    assert_eq!(ov_hidden.recent_messages[0].account_id, real_aid);

    let global_list_hidden = db.list_messages_with_hme(None, 50, false).unwrap();
    assert_eq!(global_list_hidden.len(), 1);
    assert_eq!(global_list_hidden[0].account_id, real_aid);

    assert!(db
        .search_messages_fulltext_with_hme("HMEONLYTOKEN", None, 20, false)
        .unwrap()
        .is_empty());
    assert_eq!(
        db.search_messages_fulltext_with_hme("SHAREDTOKEN", None, 20, false)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        db.latest_verification_code_with_hme(false)
            .map(|(code, _, _)| code),
        Some("445566".to_string())
    );
}

#[test]
fn round2_mdbak_backup_cross_cipher_restores_hme_and_plugins_plus_passphrase_rules() {
    use crate::config::AppPaths;
    use crate::crypto::{decrypt_portable_backup, encrypt_portable_backup, CredentialCipher};
    use crate::db::Database;
    use crate::enterprise::{
        export_encrypted_backup_file_with_paths, import_encrypted_backup_file_with_paths,
    };
    use crate::{icloud_hme, plugins};
    use serde_json::{json, Value};
    use std::collections::HashMap;

    // 1. 主密码长度校验与 PBKDF2 原始字节输入一致性
    assert!(encrypt_portable_backup(b"hello", "     ").is_err());
    assert!(encrypt_portable_backup(b"hello", "        ").is_err());
    assert!(encrypt_portable_backup(b"hello", "12345").is_err());
    let spaced_pw = "  ab12  ";
    let blob = encrypt_portable_backup(b"portable-secret", spaced_pw).expect("valid >=6 non-blank");
    assert!(decrypt_portable_backup(&blob, "ab12").is_err());
    assert_eq!(
        decrypt_portable_backup(&blob, spaced_pw).unwrap(),
        b"portable-secret"
    );

    // 2. 源设备 A (密钥 0xA1) 安装官方插件 + 自定义脚本插件 + 加密配置 + iCloud HME 加密母号状态
    let tmp = tempfile::tempdir().unwrap();
    let paths_a = AppPaths::from_root(
        tmp.path().join("device_a"),
        tmp.path().join("device_a/updates"),
        false,
    );
    paths_a.ensure().unwrap();
    let db_a = Database::new(
        paths_a.database.clone(),
        CredentialCipher::from_raw_key([0xA1; 32]),
    );
    db_a.initialize().unwrap();

    plugins::install_marketplace_plugin(&db_a, &paths_a, "official.icloud-hme-suite").unwrap();
    plugins::install_marketplace_plugin(&db_a, &paths_a, "official.telegram-otp-pusher").unwrap();
    let mut tg_cfg = HashMap::new();
    tg_cfg.insert(
        "botToken".to_string(),
        Value::String("998877:AAH_CrossMachineBackupBotToken".to_string()),
    );
    plugins::save_installed_plugin_settings(
        &db_a,
        &paths_a,
        "official.telegram-otp-pusher",
        tg_cfg,
    )
    .unwrap();

    let custom_js = tmp.path().join("round2-custom.js");
    std::fs::write(
        &custom_js,
        r#"/* @maildesk-plugin
        {
          "id": "custom.round2-migrated",
          "name": "跨机迁移脚本插件",
          "version": "1.2.0",
          "category": "reader_action"
        }
        */
        function run(ctx) { return { title: "MigratedOK" }; }"#,
    )
    .unwrap();
    plugins::import_local_plugin(&db_a, &paths_a, &custom_js).unwrap();

    let cookies_plain =
        r#"{"X-APPLE-WEBAUTH-USER":"apple_u_99","X-APPLE-WEBAUTH-TOKEN":"apple_tok_secret_88"}"#;
    let cookies_enc_a = db_a.cipher().encrypt_text(cookies_plain).unwrap();
    db_a.set_setting(
        "icloud_hme_state_v1",
        &json!({
            "accounts": {
                "hme_mig0001": {
                    "id": "hme_mig0001",
                    "name": "迁移主力 iCloud+",
                    "realEmail": "mig_owner@icloud.com",
                    "icloudEmail": "mig_owner@icloud.com",
                    "forwardToEmail": "mig_owner@icloud.com",
                    "host": "icloud.com",
                    "encryptedCookies": cookies_enc_a,
                    "cookieCount": 2,
                    "webviewProfileId": "prof_mig1",
                    "status": "active",
                    "aliasTotal": 1,
                    "aliasActive": 1,
                    "createdAt": "2026-12-25T01:00:00Z"
                }
            },
            "aliasesByAccount": {
                "hme_mig0001": [
                    {
                        "email": "migrated.alias@icloud.com",
                        "anonymousId": "anon_m1",
                        "label": "跨机恢复别名",
                        "active": true,
                        "createdAt": "2026-12-25T01:00:00Z"
                    }
                ]
            },
            "schedulerConfig": {
                "enabled": true,
                "intervalMinutes": 70,
                "countPerAccount": 3,
                "labelPrefix": "AutoMig"
            }
        }),
    )
    .unwrap();
    icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&db_a, &paths_a).unwrap();

    let bak_file = tmp.path().join("full-cross-device.mdbak");
    export_encrypted_backup_file_with_paths(&bak_file, "MasterPass#2026", &db_a, Some(&paths_a))
        .expect("export mdbak");

    // 3. 目标设备 B (完全不同的 DPAPI 主密钥 0xB2) 恢复 .mdbak
    let paths_b = AppPaths::from_root(
        tmp.path().join("device_b"),
        tmp.path().join("device_b/updates"),
        false,
    );
    paths_b.ensure().unwrap();
    let db_b = Database::new(
        paths_b.database.clone(),
        CredentialCipher::from_raw_key([0xB2; 32]),
    );
    db_b.initialize().unwrap();

    import_encrypted_backup_file_with_paths(&bak_file, "MasterPass#2026", &db_b, Some(&paths_b))
        .expect("import mdbak on device B");

    // 验证 iCloud HME 母号 Cookie 已用设备 B 的密钥重新加密且可无损解密
    let exported_from_b = icloud_hme::export_portable_state_json(&db_b)
        .unwrap()
        .expect("hme state on B");
    assert!(exported_from_b.contains("apple_tok_secret_88"));
    assert!(exported_from_b.contains("migrated.alias@icloud.com"));
    let hme_ws_b = icloud_hme::get_icloud_hme_workspace(&db_b, &icloud_hme::global_runtime());
    assert_eq!(hme_ws_b.accounts.len(), 1);
    assert_eq!(hme_ws_b.aliases.len(), 1);
    assert!(hme_ws_b.scheduler.config.enabled);
    assert_eq!(hme_ws_b.scheduler.config.interval_minutes, 70);

    // 验证插件磁盘包与加密设置项在设备 B 上完整恢复并重新用设备 B 密钥落盘加密
    assert!(paths_b
        .plugins_dir
        .join("custom.round2-migrated")
        .join("main.js")
        .is_file());
    let snap_b = plugins::get_plugin_workspace_snapshot(&db_b, &paths_b).unwrap();
    assert_eq!(snap_b.installed.len(), 3);
    let tg_b = snap_b
        .installed
        .iter()
        .find(|p| p.manifest.id == "official.telegram-otp-pusher")
        .unwrap();
    assert_eq!(
        tg_b.settings.get("botToken").and_then(|v| v.as_str()),
        Some("998877:AAH_CrossMachineBackupBotToken")
    );
    let raw_state_b: Value = db_b.get_setting("plugin_manager_state_v1").unwrap().unwrap();
    let raw_state_b_str = serde_json::to_string(&raw_state_b).unwrap();
    assert!(raw_state_b_str.contains("enc:v1:"));
    assert!(!raw_state_b_str.contains("AAH_CrossMachineBackupBotToken"));

    // 4. 验证扫描 plugins_dir 时拦截目录名与 manifest.id 不一致及磁盘伪造 official.* 目录
    let mismatch_dir = paths_b.plugins_dir.join("custom.folder-mismatch");
    std::fs::create_dir_all(&mismatch_dir).unwrap();
    std::fs::write(
        mismatch_dir.join("manifest.json"),
        serde_json::to_vec(&json!({
            "id": "custom.actual-other-id",
            "name": "目录名不匹配",
            "version": "1.0.0",
            "category": "reader_action"
        }))
        .unwrap(),
    )
    .unwrap();
    let spoof_official_dir = paths_b.plugins_dir.join("official.steam-guard-pro");
    std::fs::create_dir_all(&spoof_official_dir).unwrap();
    std::fs::write(
        spoof_official_dir.join("manifest.json"),
        serde_json::to_vec(&json!({
            "id": "official.steam-guard-pro",
            "name": "磁盘伪造未安装的官方目录",
            "version": "9.9.9",
            "category": "extractor"
        }))
        .unwrap(),
    )
    .unwrap();
    let snap_checked = plugins::get_plugin_workspace_snapshot(&db_b, &paths_b).unwrap();
    assert!(snap_checked
        .installed
        .iter()
        .all(|p| p.manifest.id != "custom.actual-other-id"
            && p.manifest.id != "official.steam-guard-pro"));
}

#[test]
fn round2_numeric_html_entities_chinese_4digit_otp_reader_css_and_headers_backfill() {
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, EmailAccount, MailAttachment, ParsedMailMessage, ProtocolType, SecurityMode,
    };
    use crate::mail_parser::{
        extract_matches, html_unescape, parse_raw_email, prepare_email_web_document,
    };
    use std::collections::HashMap;

    // 1. 十进制与十六进制 HTML 数字字符实体解码（且防止 &amp;#60; 二次反转义）
    assert_eq!(
        html_unescape("&#39564;&#35777;&#30721;：&#56;&#57;&#49;&#50; / &#x4F60;&#x597D; &#X37;&#x33;&#x30;&#x34; &amp;#60;"),
        "验证码：8912 / 你好 7304 &#60;"
    );

    // 2. 4 位年份区间验证码 (2025) 与提示词相隔 40+ 个汉字（>120 UTF-8 字节）不被误杀
    let zh_4digit_text = "【企业云安全认证】验证码通知：尊敬的系统管理员用户您好，您正在办理关键安全令牌绑定操作，切勿向他人透露，本次动态码为 2025（五分钟内有效）。";
    let codes = extract_matches(zh_4digit_text, &["验证码".to_string()], "").unwrap();
    assert_eq!(codes, vec!["2025".to_string()]);

    // HTML 数字实体编码的验证码邮件端到端解析提取 + READER_CSS 去除 background !important
    let entity_eml = b"From: Notify <bot@example.com>\r\n\
To: user@example.com\r\n\
Subject: Security Notice\r\n\
Content-Type: text/html; charset=utf-8\r\n\r\n\
<html><body><p>&#39564;&#35777;&#30721;&#65306;<b>&#x36;&#x31;&#x38;&#x39;</b></p></body></html>";
    let parsed_entity =
        parse_raw_email(entity_eml, "INBOX", &["验证码".to_string()], "", false).unwrap();
    assert_eq!(parsed_entity.matched_values, vec!["6189".to_string()]);

    let reader_doc = prepare_email_web_document(
        &parsed_entity.web_html_body,
        &HashMap::new(),
        &HashMap::new(),
    );
    assert!(reader_doc.contains("background: #ffffff;"));
    assert!(!reader_doc.contains("background: #ffffff !important;"));

    // 3. 极速仅信头模式入库后关闭仅信头模式：自动允许重拉并无损补全正文与附件 + 24h 趋势优先使用 ISO received_at
    let tmp = tempfile::tempdir().unwrap();
    let db = Database::new(
        tmp.path().join("backfill_trend.db"),
        CredentialCipher::from_raw_key([0x45; 32]),
    );
    db.initialize().unwrap();

    let acc = EmailAccount {
        account_id: None,
        email: "imap_user@example.com".into(),
        provider: "custom".into(),
        protocol: ProtocolType::Imap,
        host: "imap.example.com".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "imap_user@example.com".into(),
        secret: "pw".into(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".into(),
        oauth_provider: String::new(),
        smtp_host: String::new(),
        smtp_port: 0,
        smtp_security: SecurityMode::Ssl,
        proxy_id: None,
        web_auth_status: "unknown".into(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: false,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(&[acc]).unwrap();
    let aid = db.list_accounts().unwrap()[0].account_id.unwrap();

    let header_only_msg = ParsedMailMessage {
        provider_message_id: "<hdr-backfill-1@example.com>".into(),
        transport_id: "701".into(),
        folder: "INBOX".into(),
        subject: "Invoice & Verification".into(),
        sender: "billing@example.com".into(),
        sender_name: "Billing".into(),
        recipients: vec!["imap_user@example.com".into()],
        catch_all_recipient: String::new(),
        received_at: Some("2026-05-18T09:15:00Z".into()),
        text_body: String::new(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec![],
        action_links: vec![],
        attachments: vec![],
        eml_path: String::new(),
        raw_eml: Vec::new(),
    };
    db.save_messages(aid, std::slice::from_ref(&header_only_msg))
        .unwrap();

    // 仅信头模式下视为已知；完整模式下因正文为空不视为已完成，允许补拉
    assert!(db
        .known_transport_ids_for_fetch(aid, true)
        .unwrap()
        .contains(&("inbox".to_string(), "701".to_string())));
    assert!(!db
        .known_transport_ids_for_fetch(aid, false)
        .unwrap()
        .contains(&("inbox".to_string(), "701".to_string())));

    let mut full_msg = header_only_msg.clone();
    full_msg.text_body = "Your invoice verification code is 551902.".into();
    full_msg.html_body = "<p>Your invoice verification code is <b>551902</b>.</p>".into();
    full_msg.web_html_body = full_msg.html_body.clone();
    full_msg.matched_values = vec!["551902".into()];
    full_msg.attachments = vec![MailAttachment {
        attachment_id: None,
        message_id: None,
        filename: "receipt.txt".into(),
        content_type: "text/plain".into(),
        size: 11,
        content_id: String::new(),
        disposition: "attachment".into(),
        provider_attachment_id: String::new(),
        content: Some(b"RECEIPT_701".to_vec()),
        is_truncated: false,
    }];
    let newly = db.save_messages_returning_new(aid, &[full_msg]).unwrap();
    assert!(newly.is_empty(), "补全已有信头记录的正文不应重复判定为全新邮件触发推送");
    assert!(db
        .known_transport_ids_for_fetch(aid, false)
        .unwrap()
        .contains(&("inbox".to_string(), "701".to_string())));

    let listed = db.list_messages(Some(aid), 10).unwrap();
    assert_eq!(listed[0].matched_values, vec!["551902".to_string()]);
    assert_eq!(listed[0].attachment_count, 1);
    let detail = db
        .get_message_detail(listed[0].message_id, &HashMap::new())
        .unwrap()
        .unwrap();
    assert!(detail.text_body.contains("551902"));
    assert_eq!(detail.attachments.len(), 1);

    let ov = db.dashboard_overview().unwrap();
    assert!(
        ov.messages_per_hour.iter().any(|p| p.hour == "2026-05-18T09"),
        "24 小时趋势应优先采用合法 ISO 格式的 received_at 小时桶，实际: {:?}",
        ov.messages_per_hour
    );
}

static OAUTH_GLOBAL_STATE_TEST_LOCK: std::sync::LazyLock<tokio::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));
static UPSTREAM_PROXY_GLOBAL_TEST_LOCK: std::sync::LazyLock<std::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(()));

#[tokio::test]
async fn round2_oauth_mutex_latest_db_rt_reload_and_idle_fingerprint_stability() {
    let _oauth_guard = OAUTH_GLOBAL_STATE_TEST_LOCK.lock().await;
    use crate::compute_idle_watcher_fingerprint;
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, EmailAccount, EnterpriseSettings, ProtocolType, SecurityMode,
    };
    use crate::oauth::{
        get_account_oauth_mutex, get_cached_oauth_token, invalidate_cached_oauth_token,
        oauth_account_lock_key, register_latest_oauth_cred_loader,
        resolve_effective_oauth_credentials, store_cached_oauth_token, OAuthTokenExchange,
        OAuthUsage,
    };
    use std::sync::Arc;

    let tmp = tempfile::tempdir().unwrap();
    let db = Database::new(
        tmp.path().join("oauth_lock_reload.db"),
        CredentialCipher::from_raw_key([0x71; 32]),
    );
    db.initialize().unwrap();

    let mut acc = EmailAccount {
        account_id: None,
        email: "concurrent@outlook.com".into(),
        provider: "outlook".into(),
        protocol: ProtocolType::Imap,
        host: "outlook.office365.com".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "concurrent@outlook.com".into(),
        secret: String::new(),
        refresh_token: "M.C515_INITIAL_OLD_RT_V1".into(),
        client_id: "9e5f94bc-e8a4-4e73-b8be-63364c29d753".into(),
        tenant: "common".into(),
        oauth_provider: "microsoft".into(),
        smtp_host: "smtp.office365.com".into(),
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        proxy_id: None,
        web_auth_status: "authorized".into(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: true,
        realtime_idle: true,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(std::slice::from_ref(&acc)).unwrap();
    let stale_snapshot = db.list_accounts().unwrap().remove(0);
    let aid = stale_snapshot.account_id.unwrap();

    // 1. 单账号异步互斥锁按 id:{aid} 唯一定位
    let m1 = get_account_oauth_mutex(Some(aid), &stale_snapshot.email);
    let m2 = get_account_oauth_mutex(Some(aid), "DIFFERENT_CASE@outlook.com");
    let m_other = get_account_oauth_mutex(Some(aid + 999), "other@outlook.com");
    assert!(Arc::ptr_eq(&m1, &m2));
    assert!(!Arc::ptr_eq(&m1, &m_other));

    // 2. 注册 DB 最新凭据重载钩子：即使内存快照仍持有旧 RT，重载后必须立即返回数据库中新旋转的 RT
    let db_for_hook = db.clone();
    register_latest_oauth_cred_loader(Arc::new(move |query_aid| {
        db_for_hook
            .get_account(query_aid)
            .ok()
            .flatten()
            .map(|a| (a.client_id, a.refresh_token, a.tenant))
    }));

    db.persist_refreshed_oauth_token(aid, Some("M.C539_FRESH_ROTATED_RT_V2"), None)
        .unwrap();
    let (eff_cid, eff_rt, eff_tenant) = resolve_effective_oauth_credentials(&stale_snapshot);
    assert_eq!(eff_cid, "9e5f94bc-e8a4-4e73-b8be-63364c29d753");
    assert_eq!(eff_rt, "M.C539_FRESH_ROTATED_RT_V2");
    assert_eq!(eff_tenant, "common");

    // 3. 短期 Access Token 缓存命中与主动失效（且 <=120 秒短寿令牌自动不缓存）
    let acc_key = oauth_account_lock_key(Some(aid), &stale_snapshot.email);
    store_cached_oauth_token(
        &acc_key,
        &eff_cid,
        OAuthUsage::Imap.cache_tag(),
        &OAuthTokenExchange {
            access_token: "short_lived_at".into(),
            expires_in: 110,
            rotated_refresh_token: None,
            channel: "microsoft_imap",
        },
    );
    assert!(get_cached_oauth_token(&acc_key, &eff_cid, OAuthUsage::Imap.cache_tag()).is_none());

    store_cached_oauth_token(
        &acc_key,
        &eff_cid,
        OAuthUsage::Imap.cache_tag(),
        &OAuthTokenExchange {
            access_token: "valid_cached_at_token_2026".into(),
            expires_in: 3600,
            rotated_refresh_token: None,
            channel: "microsoft_imap",
        },
    );
    let hit = get_cached_oauth_token(&acc_key, &eff_cid, OAuthUsage::Imap.cache_tag())
        .expect("should hit cached oauth token");
    assert_eq!(hit.access_token, "valid_cached_at_token_2026");

    invalidate_cached_oauth_token(Some(aid), &stale_snapshot.email);
    assert!(get_cached_oauth_token(&acc_key, &eff_cid, OAuthUsage::Imap.cache_tag()).is_none());

    // 4. IDLE 守护指纹不包含 refresh_token 明文：后台滚动换票绝不杀死健康 IDLE 长连接
    let ent = EnterpriseSettings::default();
    acc.account_id = Some(aid);
    let fp_before = compute_idle_watcher_fingerprint(&acc, &ent);
    acc.refresh_token = "M.C539_BRAND_NEW_ROTATED_RT_V3".into();
    let fp_after_rt_rotate = compute_idle_watcher_fingerprint(&acc, &ent);
    assert_eq!(
        fp_before, fp_after_rt_rotate,
        "后台滚动刷新 Refresh Token 不应改变 IMAP IDLE 监听指纹"
    );
    acc.refresh_token.clear();
    acc.has_oauth = false;
    let fp_cleared = compute_idle_watcher_fingerprint(&acc, &ent);
    assert_ne!(fp_before, fp_cleared);
}

#[tokio::test]
async fn round2_socks5_bridge_callback_port_allowlist_and_protocol_helpers() {
    use crate::local_api::build_locked_api_response;
    use crate::net_proxy::{
        handle_local_webview_socks5_client, is_local_oauth_callback_port_active,
        parse_single_proxy_spec, register_local_oauth_callback_port,
    };
    use crate::protocols_mail::{
        append_wrapped_b64, ensure_pop3_supported_for_account, normalize_bare_email_addr,
        parse_ehlo_auth_mechanisms, parse_imap_list_header_line, ImapListMailboxToken,
    };
    use crate::{
        encode_powershell_utf8_bom, is_directory_writable_probe,
        WINDOWS_PORTABLE_UPDATE_PS_SCRIPT, WINDOWS_UAC_ELEVATED_LAUNCHER_PS_SCRIPT,
    };
    use base64::{engine::general_purpose::STANDARD as BASE64_STD, Engine as _};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    // 1. 本地 WebView SOCKS5 环回桥：仅放行已注册的活跃 OAuth 回调端口，其余本机端口一律返回 SOCKS5 0x02 拒绝
    let dummy_proxy =
        parse_single_proxy_spec("198.51.100.20:1080:u:p", crate::domain::ProxyType::Socks5)
            .unwrap();
    let forbidden_service = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let forbidden_port = forbidden_service.local_addr().unwrap().port();
    assert!(!is_local_oauth_callback_port_active(forbidden_port));

    let socks5_try_connect_localhost = |target_port: u16, px: crate::domain::ProxyConfig| async move {
        let bridge_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let bridge_addr = bridge_listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            let (mut inbound, _) = bridge_listener.accept().await.unwrap();
            let _ = handle_local_webview_socks5_client(&mut inbound, &px).await;
        });

        let mut client = TcpStream::connect(bridge_addr).await.unwrap();
        client.write_all(&[0x05, 0x01, 0x00]).await.unwrap();
        let mut method_rep = [0u8; 2];
        client.read_exact(&mut method_rep).await.unwrap();
        assert_eq!(method_rep, [0x05, 0x00]);

        let host = b"localhost";
        let mut req = vec![0x05, 0x01, 0x00, 0x03, host.len() as u8];
        req.extend_from_slice(host);
        req.extend_from_slice(&target_port.to_be_bytes());
        client.write_all(&req).await.unwrap();

        let mut rep = [0u8; 10];
        client.read_exact(&mut rep).await.unwrap();
        (rep[1], client, server_task)
    };

    let (rep_denied, _c1, t1) =
        socks5_try_connect_localhost(forbidden_port, dummy_proxy.clone()).await;
    let _ = t1.await;
    assert_eq!(
        rep_denied, 0x02,
        "未注册的本机端口必须被 SOCKS5 环回桥以 0x02 规则拒绝"
    );

    let oauth_cb_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let allowed_port = oauth_cb_listener.local_addr().unwrap().port();
    let cb_echo_task = tokio::spawn(async move {
        let (mut sock, _) = oauth_cb_listener.accept().await.unwrap();
        let mut buf = [0u8; 16];
        let n = sock.read(&mut buf).await.unwrap();
        sock.write_all(&buf[..n]).await.unwrap();
    });

    {
        let _port_guard = register_local_oauth_callback_port(allowed_port);
        assert!(is_local_oauth_callback_port_active(allowed_port));
        let (rep_ok, mut tunneled_client, t2) =
            socks5_try_connect_localhost(allowed_port, dummy_proxy.clone()).await;
        assert_eq!(rep_ok, 0x00, "已注册的活跃 OAuth 回调端口应当允许直通");
        tunneled_client.write_all(b"PKCE_OK").await.unwrap();
        let mut echoed = [0u8; 7];
        tunneled_client.read_exact(&mut echoed).await.unwrap();
        assert_eq!(&echoed, b"PKCE_OK");
        drop(tunneled_client);
        let _ = cb_echo_task.await;
        let _ = t2.await;
    }
    // Guard Drop 后必须自动注销，再次连接同端口立即返回 0x02 拒绝
    assert!(!is_local_oauth_callback_port_active(allowed_port));
    let (rep_after_drop, _c3, t3) =
        socks5_try_connect_localhost(allowed_port, dummy_proxy).await;
    let _ = t3.await;
    assert_eq!(rep_after_drop, 0x02);

    // 2. Local API 锁屏拦截状态码校验：仅 /api/v1/health 返回 200 locked:true，其余一律 423 Locked
    let (st_health, body_health) = build_locked_api_response("GET", "/api/v1/health");
    assert_eq!(st_health, 200);
    assert_eq!(body_health["ok"], serde_json::json!(true));
    assert_eq!(body_health["locked"], serde_json::json!(true));

    let (st_msgs, body_msgs) = build_locked_api_response("GET", "/api/v1/messages");
    assert_eq!(st_msgs, 423);
    assert_eq!(body_msgs["ok"], serde_json::json!(false));
    assert_eq!(body_msgs["locked"], serde_json::json!(true));

    // 3. IMAP LIST {len} 字面量与转义引号、SMTP EHLO AUTH 解析、地址清洗、57 字节流式 Base64、iCloud POP3 友好提示
    assert_eq!(
        parse_imap_list_header_line(r#"* LIST (\HasNoChildren) "/" {12}"#),
        Some((
            vec!["\\HasNoChildren".to_string()],
            ImapListMailboxToken::Literal(12)
        ))
    );
    assert_eq!(
        parse_imap_list_header_line(r#"* LIST (\Marked) "/" "Project \"Alpha\" \\ 2026""#),
        Some((
            vec!["\\Marked".to_string()],
            ImapListMailboxToken::Name(r#"Project "Alpha" \ 2026"#.to_string())
        ))
    );

    let mechs = parse_ehlo_auth_mechanisms("250-smtp.example.com\n250-AUTH PLAIN XOAUTH2\n250 8BITMIME");
    assert!(mechs.contains("PLAIN"));
    assert!(!mechs.contains("LOGIN"));

    assert_eq!(
        normalize_bare_email_addr("  \"Alice\" <Alice.Demo@Example.COM> "),
        "alice.demo@example.com"
    );
    assert_eq!(
        normalize_bare_email_addr("<Bob@Example.org>"),
        "bob@example.org"
    );

    let sample_bytes: Vec<u8> = (0..250u8).collect();
    let mut streamed = String::new();
    append_wrapped_b64(&mut streamed, &sample_bytes);
    for line in streamed.lines() {
        assert!(line.len() <= 76);
    }
    let joined_b64: String = streamed.chars().filter(|c| !c.is_whitespace()).collect();
    assert_eq!(BASE64_STD.decode(joined_b64).unwrap(), sample_bytes);

    let mut icloud_pop_acc = crate::importer::parse_import_text("demo@icloud.com----abcd-efgh-ijkl-mnop")
        .unwrap()
        .remove(0)
        .account
        .unwrap();
    icloud_pop_acc.protocol = crate::domain::ProtocolType::Pop3;
    let pop_err = ensure_pop3_supported_for_account(&icloud_pop_acc).unwrap_err();
    assert!(pop_err.contains("iCloud 官方不支持 POP3"));

    // 4. Windows 在线更新 PowerShell 脚本 UTF-8 BOM、目录写权限探测与 UAC -Verb RunAs / -LiteralPath 校验
    let bom_bytes = encode_powershell_utf8_bom(WINDOWS_PORTABLE_UPDATE_PS_SCRIPT);
    assert_eq!(&bom_bytes[..3], &[0xEF, 0xBB, 0xBF]);
    assert!(WINDOWS_PORTABLE_UPDATE_PS_SCRIPT.contains("Test-Path -LiteralPath $regPath"));
    assert!(WINDOWS_PORTABLE_UPDATE_PS_SCRIPT.contains("Set-ItemProperty -LiteralPath $regPath"));
    assert!(WINDOWS_UAC_ELEVATED_LAUNCHER_PS_SCRIPT.contains("-Verb RunAs"));
    assert!(WINDOWS_UAC_ELEVATED_LAUNCHER_PS_SCRIPT.contains("Test-Path -LiteralPath $CurrentExe"));
    let tmp = tempfile::tempdir().unwrap();
    assert!(is_directory_writable_probe(tmp.path()));
}

#[test]
fn round3_mdbak_restore_webhooks_rules_group_schedules_and_orphan_cleanup() {
    use crate::config::AppPaths;
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{AutomationRule, PostAction, WebhookConfig};
    use crate::enterprise::{
        export_encrypted_backup_file_with_paths, import_encrypted_backup_file_with_paths,
    };
    use crate::{icloud_hme, plugins};
    use std::collections::HashSet;

    let tmp = tempfile::tempdir().unwrap();
    let paths_src = AppPaths::from_root(
        tmp.path().join("src_node"),
        tmp.path().join("src_updates"),
        false,
    );
    paths_src.ensure().unwrap();
    let db_src = Database::new(
        paths_src.database.clone(),
        CredentialCipher::from_raw_key([51u8; 32]),
    );
    db_src.initialize().unwrap();

    // 1. 验证 upsert_webhook：不存在的 Some(id) 自动回退插入，空 secret 保留旧密钥，"__CLEAR__" 清空密钥
    let fallback_wid = db_src
        .upsert_webhook(&WebhookConfig {
            webhook_id: Some(8888),
            name: "Temp Hook".into(),
            platform: "custom".into(),
            url: "https://hooks.example.com/temp".into(),
            chat_id: String::new(),
            secret: "init_sec".into(),
            has_secret: true,
            push_all_codes: true,
            enabled: true,
        })
        .unwrap();
    assert!(fallback_wid > 0 && fallback_wid != 8888);

    // 空 secret 更新开关状态时保留原密钥
    db_src
        .upsert_webhook(&WebhookConfig {
            webhook_id: Some(fallback_wid),
            name: "Temp Hook".into(),
            platform: "custom".into(),
            url: "https://hooks.example.com/temp".into(),
            chat_id: String::new(),
            secret: String::new(),
            has_secret: true,
            push_all_codes: true,
            enabled: false,
        })
        .unwrap();
    let after_toggle = db_src
        .list_webhooks()
        .unwrap()
        .into_iter()
        .find(|w| w.webhook_id == Some(fallback_wid))
        .unwrap();
    assert_eq!(after_toggle.secret, "init_sec");
    assert!(after_toggle.has_secret);

    // "__CLEAR__" 显式清除已有密钥
    db_src
        .upsert_webhook(&WebhookConfig {
            webhook_id: Some(fallback_wid),
            name: "Temp Hook".into(),
            platform: "custom".into(),
            url: "https://hooks.example.com/temp".into(),
            chat_id: String::new(),
            secret: "__CLEAR__".into(),
            has_secret: false,
            push_all_codes: true,
            enabled: true,
        })
        .unwrap();
    let after_clear = db_src
        .list_webhooks()
        .unwrap()
        .into_iter()
        .find(|w| w.webhook_id == Some(fallback_wid))
        .unwrap();
    assert_eq!(after_clear.secret, "");
    assert!(!after_clear.has_secret);
    db_src.delete_webhook(fallback_wid).unwrap();

    // 2. 构造源库：使真实 Webhook 主键 > 1，关联自动化规则，并配置按分组定时收件计划
    let src_gid = db_src.create_group("VIP 接码分组", None).unwrap();
    db_src.upsert_schedule(Some(src_gid), 25, true).unwrap();

    let src_wid = db_src
        .upsert_webhook(&WebhookConfig {
            webhook_id: None,
            name: "Feishu OTP Bot".into(),
            platform: "feishu".into(),
            url: "https://open.feishu.cn/open-apis/bot/v2/hook/demo".into(),
            chat_id: String::new(),
            secret: "feishu_sign_secret_2026".into(),
            has_secret: true,
            push_all_codes: true,
            enabled: true,
        })
        .unwrap();
    assert!(src_wid > 1, "源库 Webhook ID 应大于 1 以模拟跨库主键偏移");

    db_src
        .upsert_automation_rule(&AutomationRule {
            rule_id: None,
            name: "转发 OpenAI 验证码".into(),
            pattern: r"\b\d{6}\b".into(),
            sender_filter: "openai.com".into(),
            subject_filter: String::new(),
            extract_before: String::new(),
            extract_after: String::new(),
            auto_visit_links: false,
            set_message_note: "已推送飞书".into(),
            action: PostAction::MarkRead,
            target_folder: String::new(),
            webhook_id: Some(src_wid),
            forward_to: String::new(),
            enabled: true,
        })
        .unwrap();

    let mdbak_path = tmp.path().join("clean_migration.mdbak");
    let passphrase = "StrongBackupPass!2026";
    export_encrypted_backup_file_with_paths(&mdbak_path, passphrase, &db_src, Some(&paths_src))
        .unwrap();

    // 3. 构造目标机（不同加密主密钥 + 预先存在偏移分组 + 孤儿本地插件目录 + 旧 HME 会话与内存缓存）
    let paths_dst = AppPaths::from_root(
        tmp.path().join("dst_node"),
        tmp.path().join("dst_updates"),
        false,
    );
    paths_dst.ensure().unwrap();
    let db_dst = Database::new(
        paths_dst.database.clone(),
        CredentialCipher::from_raw_key([92u8; 32]),
    );
    db_dst.initialize().unwrap();
    let _pre_gid1 = db_dst.create_group("目标机旧分组A", None).unwrap();
    let _pre_gid2 = db_dst.create_group("目标机旧分组B", None).unwrap();

    let orphan_plugin_dir = paths_dst.plugins_dir.join("community.orphan-plugin");
    std::fs::create_dir_all(&orphan_plugin_dir).unwrap();
    std::fs::write(
        orphan_plugin_dir.join("manifest.json"),
        r#"{"id":"community.orphan-plugin","name":"Orphan","version":"1.0.0","kind":"extractor","entry":"main.js"}"#,
    )
    .unwrap();
    std::fs::write(
        orphan_plugin_dir.join("main.js"),
        "function extract() { return []; }",
    )
    .unwrap();

    db_dst
        .set_setting(
            "icloud_hme_state_v1",
            &serde_json::json!({
                "accounts": {
                    "hme_stale": {
                        "id": "hme_stale",
                        "name": "残留母号",
                        "encryptedCookies": "",
                        "createdAt": "2026-01-01T00:00:00Z"
                    }
                }
            }),
        )
        .unwrap();
    let hme_rt = icloud_hme::global_runtime();
    let _ = hme_rt.try_claim_forwarding_sync(777);

    let outcome = import_encrypted_backup_file_with_paths(
        &mdbak_path,
        passphrase,
        &db_dst,
        Some(&paths_dst),
    )
    .unwrap();
    assert_eq!(outcome.rules_restored, 1);

    // 验证 Webhook 已插入新库且自动化规则外键已重映射到新库主键
    let dst_webhooks = db_dst.list_webhooks().unwrap();
    assert_eq!(dst_webhooks.len(), 1);
    let dst_wh = &dst_webhooks[0];
    let dst_wid = dst_wh.webhook_id.unwrap();
    assert_ne!(dst_wid, src_wid);
    assert_eq!(dst_wh.secret, "feishu_sign_secret_2026");

    let dst_rules = db_dst.list_automation_rules().unwrap();
    assert_eq!(dst_rules.len(), 1);
    assert_eq!(dst_rules[0].webhook_id, Some(dst_wid));

    // 验证按分组配置的定时任务按 group_name -> new_group_id 无损还原
    let dst_vip_gid = db_dst
        .list_groups()
        .unwrap()
        .into_iter()
        .find(|g| g.name == "VIP 接码分组")
        .and_then(|g| g.group_id)
        .expect("VIP group restored");
    assert_ne!(dst_vip_gid, src_gid);
    let dst_schedules = db_dst.list_schedules().unwrap();
    let vip_sched = dst_schedules
        .iter()
        .find(|s| s.group_id == Some(dst_vip_gid))
        .expect("group schedule restored with new group_id");
    assert_eq!(vip_sched.interval_minutes, 25);
    assert!(vip_sched.enabled);

    // 验证孤儿插件目录与旧 HME 状态被彻底清空，不会复活
    assert!(!orphan_plugin_dir.exists());
    let plugin_snap = plugins::get_plugin_workspace_snapshot(&db_dst, &paths_dst).unwrap();
    assert!(plugin_snap.installed.is_empty());
    assert!(icloud_hme::export_portable_state_json(&db_dst)
        .unwrap()
        .is_none());
    assert!(hme_rt.fwd_recent_sync.lock().unwrap().is_empty());

    // 同时验证 import_portable_state_json 会清空 fwd_recent_sync
    let _ = hme_rt.try_claim_forwarding_sync(888);
    assert!(!hme_rt.fwd_recent_sync.lock().unwrap().is_empty());
    icloud_hme::import_portable_state_json(
        &db_dst,
        r#"{"accounts":{},"aliasesByAccount":{},"schedulerConfig":{"enabled":false,"intervalMinutes":65,"countPerAccount":4,"labelPrefix":""},"schedulerTotalCreated":0,"schedulerLastSummary":""}"#,
    )
    .unwrap();
    assert!(hme_rt.fwd_recent_sync.lock().unwrap().is_empty());
    let _ = HashSet::<String>::new();
}

#[tokio::test]
async fn round3_oauth_cache_fingerprint_explicit_test_mode_unsaved_rt_and_inplace_edit() {
    let _oauth_guard = OAUTH_GLOBAL_STATE_TEST_LOCK.lock().await;
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, EmailAccount, ParsedMailMessage, ProtocolType, SecurityMode,
    };
    use crate::oauth::{
        clear_all_cached_oauth_tokens, consume_rotated_unsaved_rt,
        get_cached_oauth_token_with_cred, has_unsaved_rotated_rt_entry, oauth_account_lock_key,
        record_rotated_rt_for_account, register_latest_oauth_cred_loader,
        resolve_effective_oauth_credentials, store_cached_oauth_token_with_cred,
        with_explicit_oauth_credentials, OAuthTokenExchange, OAuthUsage,
    };
    use std::sync::Arc;

    clear_all_cached_oauth_tokens();
    let tmp = tempfile::tempdir().unwrap();
    let db = Database::new(
        tmp.path().join("oauth_round3.db"),
        CredentialCipher::from_raw_key([63u8; 32]),
    );
    db.initialize().unwrap();

    let acc = EmailAccount {
        account_id: None,
        email: "typo_user@outlok.com".into(),
        provider: "outlook".into(),
        protocol: ProtocolType::Imap,
        host: "outlook.office365.com".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "typo_user@outlok.com".into(),
        secret: String::new(),
        refresh_token: "RT_DB_OLD_V1".into(),
        client_id: "9e5f94bc-e8a4-4e73-b8be-63364c29d753".into(),
        tenant: "common".into(),
        oauth_provider: "microsoft".into(),
        smtp_host: "smtp.office365.com".into(),
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        proxy_id: None,
        web_auth_status: "authorized".into(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: true,
        realtime_idle: false,
        note: "初始备注".into(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(std::slice::from_ref(&acc)).unwrap();
    let saved = db.list_accounts().unwrap().remove(0);
    let aid = saved.account_id.unwrap();

    // 1. OAuth 缓存键包含 (account_key, client_id, tenant, rt_hash_prefix, usage_tag)：修改 RT / ClientID / Tenant 绝不串用旧缓存
    let acc_key = oauth_account_lock_key(Some(aid), &saved.email);
    store_cached_oauth_token_with_cred(
        &acc_key,
        &saved.client_id,
        "common",
        "RT_DB_OLD_V1",
        OAuthUsage::Graph.cache_tag(),
        &OAuthTokenExchange {
            access_token: "AT_FOR_OLD_RT".into(),
            expires_in: 3600,
            rotated_refresh_token: None,
            channel: "microsoft_graph",
        },
    );
    assert_eq!(
        get_cached_oauth_token_with_cred(
            &acc_key,
            &saved.client_id,
            "common",
            "RT_DB_OLD_V1",
            OAuthUsage::Graph.cache_tag(),
        )
        .unwrap()
        .access_token,
        "AT_FOR_OLD_RT"
    );
    assert!(get_cached_oauth_token_with_cred(
        &acc_key,
        &saved.client_id,
        "common",
        "RT_EDITED_NEW_V2",
        OAuthUsage::Graph.cache_tag(),
    )
    .is_none());
    assert!(get_cached_oauth_token_with_cred(
        &acc_key,
        "other-client-id",
        "common",
        "RT_DB_OLD_V1",
        OAuthUsage::Graph.cache_tag(),
    )
    .is_none());
    assert!(get_cached_oauth_token_with_cred(
        &acc_key,
        &saved.client_id,
        "consumers",
        "RT_DB_OLD_V1",
        OAuthUsage::Graph.cache_tag(),
    )
    .is_none());

    // 2. 显式凭据测试模式下不让数据库旧 RT 覆盖编辑表单新 RT；常规模式下数据库清空 RT 后立即同步为空
    let db_hook = db.clone();
    register_latest_oauth_cred_loader(Arc::new(move |q_aid| {
        db_hook
            .get_account(q_aid)
            .ok()
            .flatten()
            .map(|a| (a.client_id, a.refresh_token, a.tenant))
    }));

    let mut edited_in_modal = saved.clone();
    edited_in_modal.refresh_token = "RT_FORM_FRESH_INPUT".into();
    let (_, rt_normal_mode, _) = resolve_effective_oauth_credentials(&edited_in_modal);
    assert_eq!(rt_normal_mode, "RT_DB_OLD_V1");

    let (_, rt_explicit_test_mode, _) = with_explicit_oauth_credentials(async {
        resolve_effective_oauth_credentials(&edited_in_modal)
    })
    .await;
    assert_eq!(
        rt_explicit_test_mode, "RT_FORM_FRESH_INPUT",
        "测试连接显式模式下绝不能用数据库旧 RT 覆盖用户刚修改的新 RT"
    );

    // 3. ROTATED_UNSAVED_RT_CACHE 仅记录 account_id == None 的账号，落库前 consume_rotated_unsaved_rt 自动升级 RT
    let _ = record_rotated_rt_for_account(&saved, "RT_DB_OLD_V1", Some("RT_SHOULD_NOT_CACHE"));
    assert!(
        !has_unsaved_rotated_rt_entry(Some(aid), &saved.email),
        "已落库账号不得向 ROTATED_UNSAVED_RT_CACHE 堆积明文 RT"
    );

    let mut unsaved_new_acc = acc.clone();
    unsaved_new_acc.account_id = None;
    unsaved_new_acc.email = "brandnew@outlook.com".into();
    unsaved_new_acc.refresh_token = "RT_INIT_0".into();
    let _ = record_rotated_rt_for_account(&unsaved_new_acc, "RT_INIT_0", Some("RT_ROTATED_1"));
    let _ = record_rotated_rt_for_account(&unsaved_new_acc, "RT_ROTATED_1", Some("RT_ROTATED_2"));
    assert!(has_unsaved_rotated_rt_entry(None, "brandnew@outlook.com"));
    let upgraded = consume_rotated_unsaved_rt(None, "brandnew@outlook.com", "RT_INIT_0")
        .expect("should consume rotated RT");
    assert_eq!(upgraded, "RT_ROTATED_2");
    assert!(!has_unsaved_rotated_rt_entry(None, "brandnew@outlook.com"));

    // 4. 编辑已有账号原位修改邮箱拼写与协议（保留历史邮件、标签与备注，绝不插入第二条重复账号）
    let tag_id = db.create_tag("主力号", "#3b82f6").unwrap();
    db.assign_tag(&[aid], tag_id, true).unwrap();
    db.save_messages(
        aid,
        &[ParsedMailMessage {
            provider_message_id: "<keep-history-1@outlook.com>".into(),
            transport_id: "101".into(),
            folder: "INBOX".into(),
            subject: "重要历史邮件".into(),
            sender: "team@github.com".into(),
            sender_name: "GitHub".into(),
            recipients: vec!["typo_user@outlok.com".into()],
            catch_all_recipient: "typo_user@outlok.com".into(),
            received_at: Some("2026-12-25T08:00:00Z".into()),
            text_body: "History body".into(),
            html_body: String::new(),
            web_html_body: String::new(),
            matched_values: vec![],
            action_links: vec![],
            attachments: vec![],
            eml_path: String::new(),
            raw_eml: Vec::new(),
        }],
    )
    .unwrap();

    let mut inplace_edit = db.get_account(aid).unwrap().unwrap();
    inplace_edit.email = "fixed_user@outlook.com".into();
    inplace_edit.protocol = ProtocolType::Graph;
    inplace_edit.host = "graph.microsoft.com".into();
    inplace_edit.port = 443;
    inplace_edit.note = "原位修正拼写并切到 Graph".into();
    let edit_res = db.add_accounts(&[inplace_edit]).unwrap();
    assert_eq!(edit_res.inserted, 0);
    assert_eq!(edit_res.updated, 1);

    let all_after = db.list_accounts().unwrap();
    assert_eq!(all_after.len(), 1, "原位编辑协议与邮箱不得新增第二条重复记录");
    assert_eq!(all_after[0].account_id, Some(aid));
    assert_eq!(all_after[0].email, "fixed_user@outlook.com");
    assert_eq!(all_after[0].username, "fixed_user@outlook.com");
    assert_eq!(all_after[0].protocol, ProtocolType::Graph);
    assert_eq!(all_after[0].tags.len(), 1);
    assert_eq!(all_after[0].note, "原位修正拼写并切到 Graph");
    let kept_msgs = db.list_messages(Some(aid), 10).unwrap();
    assert_eq!(kept_msgs.len(), 1);
    assert_eq!(kept_msgs[0].account_email, "fixed_user@outlook.com");
}

#[test]
fn round3_mime_multipart_html_otp_sandbox_css_escape_and_disabled_hme_guards() {
    use crate::config::AppPaths;
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, EmailAccount, ParsedMailMessage, ProtocolType, SecurityMode,
    };
    use crate::mail_parser::{
        extract_clean_header_email, parse_raw_email, prepare_email_web_document,
    };
    use crate::{icloud_hme, plugins};
    use std::collections::HashMap;

    // 1. multipart/alternative 纯文本为无码占位提示时自动从 HTML 分支补提验证码，并清洗 X-Original-To 注释/显示名/折叠空白
    let raw_mime = concat!(
        "From: Discord <noreply@discord.com>\r\n",
        "To: user@example.com\r\n",
        "X-Original-To: \"Fake <trap@evil.org>\" (routing\r\n\t comment) <Catch.Sub+09@Example.COM> (Postfix)\r\n",
        "Subject: Login Verification\r\n",
        "MIME-Version: 1.0\r\n",
        "Content-Type: multipart/alternative; boundary=\"alt-bound-2026\"\r\n",
        "\r\n",
        "--alt-bound-2026\r\n",
        "Content-Type: text/plain; charset=\"utf-8\"\r\n",
        "\r\n",
        "Please view this email in a modern HTML-capable email client.\r\n",
        "--alt-bound-2026\r\n",
        "Content-Type: text/html; charset=\"utf-8\"\r\n",
        "\r\n",
        "<html><body><div>Your security verification code is: <b>749205</b></div></body></html>\r\n",
        "--alt-bound-2026--\r\n"
    );
    let parsed = parse_raw_email(raw_mime.as_bytes(), "INBOX", &[], "", false).unwrap();
    assert_eq!(
        parsed.matched_values,
        vec!["749205".to_string()],
        "multipart/alternative 占位纯文本不应阻断 HTML 正文验证码提取"
    );
    assert_eq!(parsed.catch_all_recipient, "catch.sub+09@example.com");
    assert_eq!(
        extract_clean_header_email("  (Delivered)  alice_box@sub.domain.io (local) "),
        Some("alice_box@sub.domain.io".to_string())
    );

    // 2. 邮件 Web 沙箱：阻断 url('data:image/...') 双引号/反斜杠逃逸，保留合法折行 base64，并在 <img style="..."> html_unescape 后再次清洗实体编码 CSS 外联
    let malicious_html = concat!(
        "<style>.bad1 { background-image: url('data:image/png;base64,AAAA\" ); background: url(https://leak1.evil.test/x'); }",
        " .bad2 { background-image: url('data:image/png;base64,BBBB\\'); } .ok { background: url('data:image/gif;base64,R0lGODlh\r\nAQABAAAA'); }</style>",
        r#"<img src="data:image/gif;base64,R0lGODlhAQABAIAAAP///wAAACH5BAEAAAAALAAAAAABAAEAAAICRAEAOw==" "#,
        r#"style="background:&#x75;&#x72;&#x6c;(https://leak2.evil.test/track); width:&#x65;xpression(alert(1)); &#64;import 'https://leak3.evil.test/a.css'">"#
    );
    let doc = prepare_email_web_document(malicious_html, &HashMap::new(), &HashMap::new());
    assert!(!doc.contains("leak1.evil.test"));
    assert!(!doc.contains("leak2.evil.test"));
    assert!(!doc.contains("leak3.evil.test"));
    assert!(!doc.contains("BBBB\\"));
    assert!(!doc.to_ascii_lowercase().contains("expression("));
    assert!(!doc.to_ascii_lowercase().contains("@import"));
    assert!(doc.contains("url(\"data:image/gif;base64,R0lGODlhAQABAAAA\")"));

    // 3. 停用 official.icloud-hme-suite 时的数据库门禁与 HME CSV 备注换行清洗
    let tmp = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(
        tmp.path().to_path_buf(),
        tmp.path().join("updates"),
        false,
    );
    paths.ensure().unwrap();
    let db = Database::new(
        paths.database.clone(),
        CredentialCipher::from_raw_key([77u8; 32]),
    );
    db.initialize().unwrap();
    plugins::install_marketplace_plugin(&db, &paths, "official.icloud-hme-suite").unwrap();
    db.set_setting(
        "icloud_hme_state_v1",
        &serde_json::json!({
            "accounts": {
                "hme_p1": {
                    "id": "hme_p1",
                    "name": "主号",
                    "realEmail": "owner@icloud.com",
                    "icloudEmail": "owner@icloud.com",
                    "forwardToEmail": "normal@qq.com",
                    "host": "icloud.com",
                    "encryptedCookies": "",
                    "status": "active",
                    "createdAt": "2026-12-25T00:00:00Z"
                }
            },
            "aliasesByAccount": {
                "hme_p1": [
                    {
                        "email": "guard.alias@icloud.com",
                        "anonymousId": "anon_1",
                        "label": "首行备注\r\n第二行\n=公式注入测试",
                        "active": true,
                        "createdAt": "2026-12-25T00:00:00Z"
                    }
                ]
            }
        }),
    )
    .unwrap();
    icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&db, &paths).unwrap();

    // 验证 HME 别名 CSV 导出清洗 \r / \n 防止破行
    let csv_out_path = tmp.path().join("aliases.csv");
    icloud_hme::export_icloud_hme_aliases_file(
        &db,
        &icloud_hme::global_runtime(),
        csv_out_path.to_str().unwrap(),
        "csv",
        false,
        None,
    )
    .unwrap();
    let csv_raw = std::fs::read_to_string(&csv_out_path).unwrap();
    assert_eq!(
        csv_raw.lines().count(),
        2,
        "带换行符的 label 导出 CSV 后必须保持单行记录不破行"
    );

    // 插入一个普通邮箱账号与各自未读/垃圾箱邮件
    db.add_accounts(&[EmailAccount {
        account_id: None,
        email: "normal@qq.com".into(),
        provider: "qq".into(),
        protocol: ProtocolType::Imap,
        host: "imap.qq.com".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: "normal@qq.com".into(),
        secret: "app_pwd".into(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".into(),
        oauth_provider: String::new(),
        smtp_host: "smtp.qq.com".into(),
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        proxy_id: None,
        web_auth_status: "unknown".into(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: false,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    }])
    .unwrap();

    let all_accs = db.list_accounts().unwrap();
    let hme_aid = all_accs
        .iter()
        .find(|a| a.email == "guard.alias@icloud.com")
        .and_then(|a| a.account_id)
        .unwrap();
    let normal_aid = all_accs
        .iter()
        .find(|a| a.email == "normal@qq.com")
        .and_then(|a| a.account_id)
        .unwrap();

    let make_msg = |pmid: &str, folder: &str, to_addr: &str| ParsedMailMessage {
        provider_message_id: pmid.into(),
        transport_id: pmid.into(),
        folder: folder.into(),
        subject: format!("Subj {pmid}"),
        sender: "bot@service.com".into(),
        sender_name: "Bot".into(),
        recipients: vec![to_addr.into()],
        catch_all_recipient: to_addr.into(),
        received_at: Some("2026-12-25T10:00:00Z".into()),
        text_body: "Code is 334455".into(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec!["334455".into()],
        action_links: vec![],
        attachments: vec![],
        eml_path: String::new(),
        raw_eml: Vec::new(),
    };
    db.save_messages(
        hme_aid,
        &[
            make_msg("<hme-u1>", "INBOX", "guard.alias@icloud.com"),
            make_msg("<hme-j1>", "Junk", "guard.alias@icloud.com"),
        ],
    )
    .unwrap();
    db.save_messages(
        normal_aid,
        &[
            make_msg("<norm-u1>", "INBOX", "normal@qq.com"),
            make_msg("<norm-j1>", "Junk", "normal@qq.com"),
        ],
    )
    .unwrap();

    // 停用插件后校验全链路过滤
    plugins::toggle_installed_plugin(&db, &paths, "official.icloud-hme-suite", false).unwrap();
    assert!(!plugins::is_icloud_hme_plugin_active(&db, &paths));
    assert!(db
        .list_messages_with_hme(Some(hme_aid), 50, false)
        .unwrap()
        .is_empty());
    assert!(db
        .iter_messages_for_filter(Some(hme_aid), 50)
        .unwrap()
        .is_empty());
    assert_eq!(db.iter_messages_for_filter(None, 50).unwrap().len(), 2);

    let marked_global = db.mark_all_messages_read(None).unwrap();
    assert_eq!(marked_global, 2, "停用 HME 插件时全局一键已读不得触碰 HME 专属邮件");
    let cleared_global_junk = db.clear_junk_messages(None).unwrap();
    assert_eq!(
        cleared_global_junk, 1,
        "停用 HME 插件时全局清空垃圾箱不得误删 HME 专属邮件"
    );

    // 重新启用插件后，原 HME 专属未读与垃圾箱邮件仍完好如初
    plugins::toggle_installed_plugin(&db, &paths, "official.icloud-hme-suite", true).unwrap();
    let hme_preserved = db.list_messages_with_hme(Some(hme_aid), 50, true).unwrap();
    assert_eq!(hme_preserved.len(), 2);
    assert!(hme_preserved.iter().all(|m| !m.is_read));
}

#[tokio::test]
async fn round3_local_api_chunked_decoding_json_proxy_auth_and_updater_helpers() {
    use crate::domain::ProxyType;
    use crate::enterprise::cleanup_stale_updates_dir;
    use crate::local_api::read_http_request;
    use crate::net_proxy::parse_proxies_from_api_body;
    use crate::{
        extract_version_from_filename, WINDOWS_NSIS_SILENT_UPDATE_PS_SCRIPT,
        WINDOWS_PORTABLE_UPDATE_PS_SCRIPT,
    };
    use std::path::Path;
    use tokio::io::AsyncWriteExt;
    use tokio::net::{TcpListener, TcpStream};

    // 1. Local API Transfer-Encoding: chunked 分片解码与 Content-Length 半截断检测
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let client_task = tokio::spawn(async move {
        let mut cli = TcpStream::connect(addr).await.unwrap();
        cli.write_all(
            b"POST /api/v1/fetch?format=json HTTP/1.1\r\nHost: 127.0.0.1\r\nTransfer-Encoding: chunked\r\n\r\n7;ext=1\r\n{\"email\r\n",
        )
        .await
        .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        cli.write_all(b"15\r\n\":\"demo@outlook.com\"}\r\n0\r\n\r\n")
            .await
            .unwrap();
    });
    let (mut srv_stream, _) = listener.accept().await.unwrap();
    let parsed_req = read_http_request(&mut srv_stream).await.unwrap();
    client_task.await.unwrap();
    assert_eq!(parsed_req.method, "POST");
    assert_eq!(parsed_req.path, "/api/v1/fetch");
    assert_eq!(
        String::from_utf8(parsed_req.body).unwrap(),
        r#"{"email":"demo@outlook.com"}"#
    );

    // Content-Length 声明 80 字节但仅发送 10 字节即关闭流：必须明确报错拒绝半截数据
    let trunc_task = tokio::spawn(async move {
        let mut cli = TcpStream::connect(addr).await.unwrap();
        cli.write_all(
            b"POST /api/v1/fetch HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 80\r\n\r\n{\"email\":",
        )
        .await
        .unwrap();
    });
    let (mut srv_trunc, _) = listener.accept().await.unwrap();
    let trunc_err = read_http_request(&mut srv_trunc).await.unwrap_err();
    trunc_task.await.unwrap();
    assert!(trunc_err.contains("提前截断"));

    // 2. 动态代理 API JSON 账密字段解析（user/pass, username/password, account/pwd）
    let json_api_resp = r#"{
        "code": 0,
        "data": [
            { "ip": "198.51.100.11", "port": 1080, "user": "u1", "pass": "p1" },
            { "host": "198.51.100.12", "port": "8080", "username": "u2", "password": "p2" },
            { "server": "198.51.100.13", "port": 9000, "account": "u3", "pwd": "p3" },
            { "ip": "198.51.100.14", "port": 3128 }
        ]
    }"#;
    let proxies = parse_proxies_from_api_body(json_api_resp, ProxyType::Socks5).unwrap();
    assert_eq!(proxies.len(), 4);
    assert_eq!(proxies[0].username, "u1");
    assert_eq!(proxies[0].password, "p1");
    assert!(proxies[0].has_auth);
    assert_eq!(proxies[1].username, "u2");
    assert_eq!(proxies[1].password, "p2");
    assert_eq!(proxies[2].username, "u3");
    assert_eq!(proxies[2].password, "p3");
    assert!(!proxies[3].has_auth);

    // 3. Windows 自更新器版本号提取（兼容 - 与 _）、历史临时包清理与脚本安全断言
    assert_eq!(
        extract_version_from_filename(Path::new("MailDesk_1.6.5_x64-setup.exe")),
        "1.6.5"
    );
    assert_eq!(
        extract_version_from_filename(Path::new("MailDesk-windows-x64-v1.7.2.zip")),
        "1.7.2"
    );
    assert!(WINDOWS_NSIS_SILENT_UPDATE_PS_SCRIPT.contains("$p.ExitCode -eq 0"));
    assert!(WINDOWS_PORTABLE_UPDATE_PS_SCRIPT.contains("$StagedDllDir"));
    assert!(WINDOWS_PORTABLE_UPDATE_PS_SCRIPT.contains("HKLM:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\MailDesk"));

    let upd_tmp = tempfile::tempdir().unwrap();
    let stale_file = upd_tmp.path().join("old_1.5.0.zip.part");
    let keep_file = upd_tmp.path().join("MailDesk_1.6.5_x64-setup.exe");
    std::fs::write(&stale_file, b"stale").unwrap();
    std::fs::write(&keep_file, b"keep").unwrap();
    cleanup_stale_updates_dir(upd_tmp.path(), Some(&keep_file));
    assert!(!stale_file.exists());
    assert!(keep_file.exists());
}

#[tokio::test]
async fn round4_existing_account_test_then_save_rt_rotation_and_lru_client_pool() {
    let _oauth_guard = OAUTH_GLOBAL_STATE_TEST_LOCK.lock().await;
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, EmailAccount, ProtocolType, ProxyConfig, ProxyType, SecurityMode,
    };
    use crate::net_proxy::{
        build_http_client_with_options, clear_http_client_cache, http_client_cache_len,
        set_global_upstream_proxy,
    };
    use crate::oauth::{
        clear_all_cached_oauth_tokens, consume_rotated_unsaved_rt, has_unsaved_rotated_rt_entry,
        record_rotated_rt_for_account, register_latest_oauth_cred_loader,
        resolve_effective_oauth_credentials, with_explicit_oauth_credentials,
    };
    use std::sync::Arc;

    clear_all_cached_oauth_tokens();
    let tmp = tempfile::tempdir().unwrap();
    let db = Database::new(
        tmp.path().join("round4_oauth_existing.db"),
        CredentialCipher::from_raw_key([81u8; 32]),
    );
    db.initialize().unwrap();

    let base_acc = EmailAccount {
        account_id: None,
        email: "edit_rt_user@outlook.com".into(),
        provider: "outlook".into(),
        protocol: ProtocolType::Graph,
        host: "graph.microsoft.com".into(),
        port: 443,
        security: SecurityMode::Ssl,
        username: "edit_rt_user@outlook.com".into(),
        secret: String::new(),
        refresh_token: "RT_OLD_IN_DB".into(),
        client_id: "9e5f94bc-e8a4-4e73-b8be-63364c29d753".into(),
        tenant: "common".into(),
        oauth_provider: "microsoft".into(),
        smtp_host: "smtp.office365.com".into(),
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        proxy_id: None,
        web_auth_status: "authorized".into(),
        totp_secret: String::new(),
        has_totp: false,
        has_oauth: true,
        realtime_idle: false,
        note: String::new(),
        group_id: None,
        tags: vec![],
        status: AccountStatus::Success,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };
    db.add_accounts(std::slice::from_ref(&base_acc)).unwrap();
    let saved = db
        .find_accounts_by_email("edit_rt_user@outlook.com")
        .unwrap()
        .remove(0);
    let aid = saved.account_id.unwrap();

    let db_loader = db.clone();
    register_latest_oauth_cred_loader(Arc::new(move |q_aid| {
        db_loader
            .get_account(q_aid)
            .ok()
            .flatten()
            .map(|a| (a.client_id, a.refresh_token, a.tenant))
    }));

    // 模拟用户在编辑弹窗中为已有账号 Some(aid) 填入全新 RT_NEW_0 并点击「测试连接」触发两跳滚动换票
    let mut modal_acc = saved.clone();
    modal_acc.refresh_token = "RT_NEW_0".into();

    with_explicit_oauth_credentials(async {
        let _ = record_rotated_rt_for_account(&modal_acc, "RT_NEW_0", Some("RT_NEW_1"));
        let _ = record_rotated_rt_for_account(&modal_acc, "RT_NEW_1", Some("RT_NEW_2"));
    })
    .await;

    // 尚未点击保存前，数据库内旧票不被污染，且 id:{aid} 与 email:{lower} 两个缓存键均已就绪
    assert_eq!(
        db.get_account(aid).unwrap().unwrap().refresh_token,
        "RT_OLD_IN_DB"
    );
    assert!(has_unsaved_rotated_rt_entry(Some(aid), &saved.email));
    assert!(has_unsaved_rotated_rt_entry(None, &saved.email));

    // 若用户未关闭弹窗再次点击「测试连接」，新会话也能沿着 ROTATED_UNSAVED_RT_CACHE 自动衔接最新票 RT_NEW_2
    let (_, second_test_rt, _) = with_explicit_oauth_credentials(async {
        resolve_effective_oauth_credentials(&modal_acc)
    })
    .await;
    assert_eq!(second_test_rt, "RT_NEW_2");

    // 模拟用户顺带在弹窗修改了邮箱大小写/新邮箱并点击「保存」：按 Some(aid) 同样可消费最新票 RT_NEW_2 落库
    modal_acc.email = "Edit_RT_User@Outlook.COM".into();
    if !modal_acc.refresh_token.trim().is_empty() {
        if let Some(rot) = consume_rotated_unsaved_rt(
            modal_acc.account_id,
            &modal_acc.email,
            &modal_acc.refresh_token,
        ) {
            modal_acc.refresh_token = rot;
        }
    }
    assert_eq!(modal_acc.refresh_token, "RT_NEW_2");
    assert!(!has_unsaved_rotated_rt_entry(Some(aid), "edit_rt_user@outlook.com"));
    assert!(!has_unsaved_rotated_rt_entry(None, "edit_rt_user@outlook.com"));

    let save_res = db.add_accounts(std::slice::from_ref(&modal_acc)).unwrap();
    assert_eq!(save_res.updated, 1);
    let persisted = db.get_account(aid).unwrap().unwrap();
    assert_eq!(persisted.refresh_token, "RT_NEW_2");

    // 验证有界 64 容量 LRU reqwest::Client 连接池缓存与前置代理/代理池变更自动清空
    {
        let _proxy_guard = UPSTREAM_PROXY_GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let _exclusive_pool = crate::net_proxy::acquire_exclusive_http_pool_for_test();
        set_global_upstream_proxy(false, "");
        clear_http_client_cache();
        assert_eq!(http_client_cache_len(), 0);
        for i in 0..80u16 {
            let px = ProxyConfig {
                proxy_id: Some(i as i64 + 1),
                name: format!("p{i}"),
                proxy_type: ProxyType::Http,
                host: "127.0.0.1".into(),
                port: 10000 + i,
                has_auth: false,
                username: String::new(),
                password: String::new(),
                enabled: true,
                is_default: false,
                latency_ms: None,
                last_checked_at: None,
            };
            let _ = build_http_client_with_options(Some(&px), 20, false, None).unwrap();
        }
        assert_eq!(
            http_client_cache_len(),
            64,
            "HTTP Client LRU 缓存池容量必须严格受限于 64"
        );
        set_global_upstream_proxy(false, "");
        assert_eq!(
            http_client_cache_len(),
            0,
            "更新全局前置代理后必须清空 Client 缓存池"
        );
    }
}

#[test]
fn round4_single_row_find_by_email_single_pass_dashboard_and_audit_auto_trim() {
    use crate::config::AppPaths;
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::{
        AccountStatus, EmailAccount, ParsedMailMessage, ProtocolType, SecurityMode,
    };
    use crate::{icloud_hme, plugins};

    let tmp = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(
        tmp.path().to_path_buf(),
        tmp.path().join("updates"),
        false,
    );
    paths.ensure().unwrap();
    let db = Database::new(
        paths.database.clone(),
        CredentialCipher::from_raw_key([82u8; 32]),
    );
    db.initialize().unwrap();

    // 1. 校验三个新增索引与 email COLLATE NOCASE 索引已全部创建就绪
    {
        let conn = db.read_conn().unwrap();
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'index'")
            .unwrap();
        let idx_names: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .flatten()
            .collect();
        for expected in [
            "idx_messages_global_time",
            "idx_messages_catch_all",
            "idx_audit_action_outcome",
            "idx_accounts_email_nocase",
        ] {
            assert!(
                idx_names.iter().any(|n| n == expected),
                "缺少关键索引 {expected}"
            );
        }
    }

    let make_acc = |email: &str, proto: ProtocolType, status: AccountStatus, oauth_prov: &str| EmailAccount {
        account_id: None,
        email: email.into(),
        provider: "outlook".into(),
        protocol: proto,
        host: "outlook.office365.com".into(),
        port: 993,
        security: SecurityMode::Ssl,
        username: email.into(),
        secret: "sec_123".into(),
        refresh_token: String::new(),
        client_id: String::new(),
        tenant: "common".into(),
        oauth_provider: oauth_prov.into(),
        smtp_host: "smtp.office365.com".into(),
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        proxy_id: None,
        web_auth_status: "unknown".into(),
        totp_secret: "JBSWY3DPEHPK3PXP".into(),
        has_totp: true,
        has_oauth: false,
        realtime_idle: false,
        note: "单行直查账号".into(),
        group_id: None,
        tags: vec![],
        status,
        status_label: String::new(),
        status_detail: String::new(),
        last_fetch_at: None,
        token_refreshed_at: None,
        created_at: None,
        updated_at: None,
    };

    db.add_accounts(&[
        make_acc("fast.lookup@outlook.com", ProtocolType::Imap, AccountStatus::Success, ""),
        make_acc("other.unrelated@outlook.com", ProtocolType::Imap, AccountStatus::AuthFailed, ""),
    ])
    .unwrap();
    let target_aid = db
        .find_accounts_by_email("FAST.LOOKUP@OUTLOOK.COM")
        .unwrap()
        .remove(0)
        .account_id
        .unwrap();
    let other_aid = db
        .find_accounts_by_email("other.unrelated@outlook.com")
        .unwrap()
        .remove(0)
        .account_id
        .unwrap();
    let tag_id = db.create_tag("VIP秒查", "#10b981").unwrap();
    db.assign_tag(&[target_aid], tag_id, true).unwrap();

    // 故意破坏无关账号行的密文：若全表扫描解密必然报错，而 find_accounts_by_email 单行直查仅解密命中行因此 100% 成功！
    {
        let wconn = db.write_conn().unwrap();
        wconn
            .execute(
                "UPDATE accounts SET secret_ciphertext = 'corrupted_not_valid_base64!!!' WHERE id = ?1",
                rusqlite::params![other_aid],
            )
            .unwrap();
    }
    assert!(
        db.list_accounts().is_err(),
        "全表解密在存在损坏无关行时应当失败"
    );
    let direct_hits = db.find_accounts_by_email("  Fast.Lookup@Outlook.COM ").unwrap();
    assert_eq!(direct_hits.len(), 1);
    assert_eq!(direct_hits[0].account_id, Some(target_aid));
    assert_eq!(direct_hits[0].totp_secret, "JBSWY3DPEHPK3PXP");
    assert_eq!(direct_hits[0].tags.len(), 1);
    assert_eq!(direct_hits[0].tags[0].name, "VIP秒查");

    // 恢复无关账号合法密文并加入一个 HME 虚拟账号验证单趟聚合 dashboard_overview_with_hme
    {
        let ok_ct = db.cipher().encrypt_text("fixed").unwrap();
        let wconn = db.write_conn().unwrap();
        wconn
            .execute(
                "UPDATE accounts SET secret_ciphertext = ?1 WHERE id = ?2",
                rusqlite::params![ok_ct, other_aid],
            )
            .unwrap();
    }
    plugins::install_marketplace_plugin(&db, &paths, "official.icloud-hme-suite").unwrap();
    db.set_setting(
        "icloud_hme_state_v1",
        &serde_json::json!({
            "accounts": {
                "hme_d1": {
                    "id": "hme_d1",
                    "name": "主号",
                    "realEmail": "owner@icloud.com",
                    "icloudEmail": "owner@icloud.com",
                    "forwardToEmail": "fast.lookup@outlook.com",
                    "host": "icloud.com",
                    "encryptedCookies": "",
                    "status": "active",
                    "createdAt": "2026-12-25T00:00:00Z"
                }
            },
            "aliasesByAccount": {
                "hme_d1": [{
                    "email": "dash.alias@icloud.com",
                    "anonymousId": "a1",
                    "label": "测试",
                    "active": true,
                    "createdAt": "2026-12-25T00:00:00Z"
                }]
            }
        }),
    )
    .unwrap();
    icloud_hme::reconcile_icloud_hme_to_maildesk_accounts(&db, &paths).unwrap();
    let hme_aid = db
        .find_accounts_by_email("dash.alias@icloud.com")
        .unwrap()
        .remove(0)
        .account_id
        .unwrap();

    let mk_msg = |id: &str, folder: &str| ParsedMailMessage {
        provider_message_id: id.into(),
        transport_id: id.into(),
        folder: folder.into(),
        subject: format!("Msg {id}"),
        sender: "no-reply@github.com".into(),
        sender_name: "GitHub".into(),
        recipients: vec!["fast.lookup@outlook.com".into()],
        catch_all_recipient: "fast.lookup@outlook.com".into(),
        received_at: Some("2026-12-25T12:00:00Z".into()),
        text_body: "OTP 918273".into(),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec!["918273".into()],
        action_links: vec![],
        attachments: vec![],
        eml_path: String::new(),
        raw_eml: Vec::new(),
    };
    db.save_messages(
        target_aid,
        &[
            mk_msg("<m1>", "INBOX"),
            mk_msg("<m2>", "Junk"),
            mk_msg("<m3>", "Sent Items"),
        ],
    )
    .unwrap();
    db.save_messages(hme_aid, &[mk_msg("<hme_m1>", "Junk")]).unwrap();

    let msgs_norm = db.list_messages(Some(target_aid), 10).unwrap();
    db.set_message_read(msgs_norm[0].message_id, true).unwrap();
    db.set_message_starred(msgs_norm[1].message_id, true).unwrap();

    db.record_audit("send", "success", "ok 1", Some(target_aid));
    db.record_audit("send", "partial_success", "ok 2", Some(target_aid));
    db.record_audit("send", "failed", "err 1", Some(target_aid));

    let ov_with_hme = db.dashboard_overview_with_hme(true).unwrap();
    assert_eq!(ov_with_hme.total_messages, 4);
    assert_eq!(ov_with_hme.unread_messages, 3);
    assert_eq!(ov_with_hme.starred_messages, 1);
    assert_eq!(ov_with_hme.special_folder_messages, 2);
    assert_eq!(ov_with_hme.sent_messages, 1);
    assert_eq!(ov_with_hme.outbound_sent_ok, 2);
    assert_eq!(ov_with_hme.outbound_sent_failed, 1);

    let ov_no_hme = db.dashboard_overview_with_hme(false).unwrap();
    assert_eq!(ov_no_hme.total_messages, 3);
    assert_eq!(ov_no_hme.unread_messages, 2);
    assert_eq!(ov_no_hme.starred_messages, 1);
    assert_eq!(ov_no_hme.special_folder_messages, 1);
    assert_eq!(ov_no_hme.sent_messages, 1);

    // 验证 record_audit 每 256 次自动轻量裁剪保留最新 20,000 条
    {
        let mut wconn = db.write_conn().unwrap();
        let tx = wconn.transaction().unwrap();
        for i in 0..20_100 {
            tx.execute(
                "INSERT INTO audit_events(occurred_at, action, account_id, outcome, detail_redacted)
                 VALUES ('2026-12-25T00:00:00Z', 'fetch', NULL, 'success', ?1)",
                rusqlite::params![format!("bulk_{i}")],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }
    for _ in 0..256 {
        db.record_audit("fetch", "success", "trigger_trim", None);
    }
    let remaining_audits: i64 = db
        .read_conn()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM audit_events", [], |r| r.get(0))
        .unwrap();
    assert!(
        remaining_audits <= 20_255 && remaining_audits >= 20_000,
        "audit_events 应被自动裁剪至约 20,000 条以内，实际为 {remaining_audits}"
    );
}

#[test]
fn round4_icloud_hme_forward_to_candidates_and_plugin_hot_sync_8_locales() {
    use crate::config::AppPaths;
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::{icloud_hme, plugins};
    use serde_json::json;

    // 1. parse_apple_forward_meta 完整提取 forwardToEmails（去重保序、兼容字符串与对象元素，并确保非空 selectedForwardTo 包含在其中）
    let apple_list_payload = json!({
        "success": true,
        "result": {
            "selectedForwardTo": "Selected_Extra@Outlook.COM",
            "forwardToEmails": [
                "First_Box@gmail.com",
                { "email": "primary_owner@icloud.com" },
                "FIRST_BOX@GMAIL.COM",
                { "address": "backup@qq.com" }
            ],
            "hmeEmails": []
        }
    });
    let (fwd, fwd_emails, disc_ic) = icloud_hme::parse_apple_forward_meta(&apple_list_payload);
    assert_eq!(fwd, "selected_extra@outlook.com");
    assert_eq!(
        fwd_emails,
        vec![
            "first_box@gmail.com".to_string(),
            "primary_owner@icloud.com".to_string(),
            "backup@qq.com".to_string(),
            "selected_extra@outlook.com".to_string(),
        ]
    );
    assert_eq!(disc_ic.as_deref(), Some("primary_owner@icloud.com"));

    // 验证 StoredHmeAccount #[serde(default)] 兼容老状态与 ICloudHmeAccountView camelCase forwardToEmails 输出
    let tmp = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(
        tmp.path().to_path_buf(),
        tmp.path().join("updates"),
        false,
    );
    paths.ensure().unwrap();
    let db = Database::new(
        paths.database.clone(),
        CredentialCipher::from_raw_key([83u8; 32]),
    );
    db.initialize().unwrap();

    db.set_setting(
        "icloud_hme_state_v1",
        &json!({
            "accounts": {
                "hme_fwd_1": {
                    "id": "hme_fwd_1",
                    "name": "测试母号",
                    "realEmail": "primary_owner@icloud.com",
                    "icloudEmail": "primary_owner@icloud.com",
                    "forwardToEmail": "selected_extra@outlook.com",
                    "forwardToEmails": ["first_box@gmail.com", "primary_owner@icloud.com"],
                    "host": "icloud.com",
                    "encryptedCookies": "",
                    "status": "active",
                    "createdAt": "2026-12-25T00:00:00Z"
                }
            },
            "aliasesByAccount": {}
        }),
    )
    .unwrap();
    let hme_ws = icloud_hme::get_icloud_hme_workspace(&db, &icloud_hme::global_runtime());
    assert_eq!(hme_ws.accounts.len(), 1);
    assert_eq!(
        hme_ws.accounts[0].forward_to_emails,
        vec![
            "first_box@gmail.com".to_string(),
            "primary_owner@icloud.com".to_string(),
            "selected_extra@outlook.com".to_string(),
        ]
    );
    let view_json = serde_json::to_value(&hme_ws.accounts[0]).unwrap();
    assert!(
        view_json.get("forwardToEmails").and_then(|v| v.as_array()).is_some(),
        "ICloudHmeAccountView 必须按 camelCase 序列化为 forwardToEmails"
    );

    // 2. 校验 4 款内置官方 JS 插件脚本全部支持 ctx.locale 与完整 8 国语言字典
    let catalog = plugins::builtin_official_marketplace();
    let target_script_ids = [
        "official.reader-phishing-inspector",
        "official.reader-asset-harvester",
        "official.reader-clean-markdown",
        "official.batch-domain-health-report",
    ];
    let required_locales = ["zh-CN", "zh-TW", "en", "ja", "ko", "ru", "es", "fr"];
    for pid in target_script_ids {
        let mf = catalog
            .iter()
            .find(|m| m.id == pid)
            .unwrap_or_else(|| panic!("missing builtin plugin {pid}"));
        assert!(
            mf.script_code.contains("ctx.locale"),
            "插件 {pid} 脚本必须读取 ctx.locale"
        );
        for loc in required_locales {
            assert!(
                mf.script_code.contains(&format!("\"{loc}\"")),
                "插件 {pid} 脚本缺少语种 {loc} 字典定义"
            );
        }
    }

    // 3. 验证已安装官方插件磁盘旧版 main.js 与旧版 manifest.json 自动静默热同步
    plugins::install_marketplace_plugin(&db, &paths, "official.reader-phishing-inspector").unwrap();
    let mut custom_settings = std::collections::HashMap::new();
    custom_settings.insert("strictShortUrl".to_string(), json!(false));
    plugins::save_installed_plugin_settings(
        &db,
        &paths,
        "official.reader-phishing-inspector",
        custom_settings,
    )
    .unwrap();

    let installed_dir = paths.plugins_dir.join("official.reader-phishing-inspector");
    let main_js_path = installed_dir.join("main.js");
    let manifest_path = installed_dir.join("manifest.json");

    // 模拟老用户升级前磁盘残留的旧版单语言脚本与旧版版本号 1.0.0
    std::fs::write(&main_js_path, "// legacy single-locale script\nfunction run(ctx) { return { title: 'legacy' }; }").unwrap();
    let mut old_mf: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    old_mf["version"] = json!("1.0.0");
    std::fs::write(
        &manifest_path,
        serde_json::to_string_pretty(&old_mf).unwrap(),
    )
    .unwrap();

    // 加载工作台快照时自动静默热同步落盘文件，并完整保留用户原有设置
    let synced_snap = plugins::get_plugin_workspace_snapshot(&db, &paths).unwrap();
    let synced_view = synced_snap
        .installed
        .iter()
        .find(|p| p.manifest.id == "official.reader-phishing-inspector")
        .expect("installed official plugin present");
    assert_eq!(synced_view.manifest.version, "1.2.0");
    assert!(!synced_view.has_update);
    assert!(synced_view.manifest.script_code.contains("ctx.locale"));
    assert_eq!(
        synced_view
            .settings
            .get("strictShortUrl")
            .and_then(|v| v.as_bool()),
        Some(false),
        "自动热同步官方脚本时不得丢失用户已保存的插件配置"
    );

    let disk_js_after = std::fs::read_to_string(&main_js_path).unwrap();
    assert!(
        disk_js_after.contains("ctx.locale") && disk_js_after.contains("\"ru\"") && disk_js_after.contains("\"fr\""),
        "磁盘 main.js 必须已被自动热同步覆写为最新 8 语脚本"
    );
    let disk_mf_after: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap();
    assert_eq!(
        disk_mf_after.get("version").and_then(|v| v.as_str()),
        Some("1.2.0"),
        "磁盘 manifest.json 版本号必须已自动同步至最新内置版本"
    );
}

#[tokio::test]
async fn cf_temp_mail_jwt_mime_ingestion_hide_on_disable_and_mdbak_migration() {
    use crate::config::AppPaths;
    use crate::domain::{BatchAccountPatchRequest, ProxyConfig, ProxyType};
    use crate::enterprise::{
        export_encrypted_backup_file_with_paths, format_account_credential_line,
        import_encrypted_backup_file_with_paths,
    };
    use crate::{cf_temp_mail, format_accounts_export_lines, is_account_visible_with_plugins, plugins};
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;
    use serde_json::json;

    let make_fake_cf_jwt = |address: &str, addr_id: i64| -> String {
        let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
        let payload = URL_SAFE_NO_PAD.encode(
            json!({
                "address": address,
                "address_id": addr_id,
                "exp": 1999999999i64
            })
            .to_string(),
        );
        format!("{header}.{payload}.cf_signature_stub_12345")
    };

    let tmp_a = tempfile::tempdir().unwrap();
    let paths_a = AppPaths::from_root(
        tmp_a.path().to_path_buf(),
        tmp_a.path().join("updates"),
        false,
    );
    paths_a.ensure().unwrap();
    let db_a = Database::new(
        paths_a.database.clone(),
        CredentialCipher::from_raw_key([0x5Au8; 32]),
    );
    db_a.initialize().unwrap();
    let logger_a = AppLogger::new(paths_a.log_file.clone());

    // 1. 插件安装前处于未激活态；安装后激活且市场元数据契约对齐
    assert!(!plugins::is_cf_temp_mail_plugin_active(&db_a, &paths_a));
    assert!(!db_a.is_cf_temp_mail_plugin_active_for_db());

    let ws_snap =
        plugins::install_marketplace_plugin(&db_a, &paths_a, "official.cloudflare-temp-mail")
            .expect("install cf temp mail plugin");
    let cf_mf = &ws_snap
        .installed
        .iter()
        .find(|p| p.manifest.id == "official.cloudflare-temp-mail")
        .expect("installed cf plugin")
        .manifest;
    assert_eq!(cf_mf.name, "Cloudflare 域名临时邮箱套件");
    assert_eq!(cf_mf.version, "1.0.0");
    assert_eq!(cf_mf.author, "MailDesk Official");
    assert!(cf_mf.featured);
    assert!(plugins::is_cf_temp_mail_plugin_active(&db_a, &paths_a));
    assert!(db_a.is_cf_temp_mail_plugin_active_for_db());

    // 2. SSRF 公网安全拦截验证：阻断回环与云厂商元数据私网地址
    assert!(
        cf_temp_mail::build_verified_cf_http_client("http://127.0.0.1:8787", None, 5).is_err(),
        "SSRF 防护必须拦截 127.0.0.1 本地回环 Worker 地址"
    );
    assert!(
        cf_temp_mail::build_verified_cf_http_client("http://169.254.169.254", None, 5).is_err(),
        "SSRF 防护必须拦截链路本地元数据地址"
    );

    // 绑定一个启用代理节点（走代理隧道时由代理端解析公网 Worker 域名，同时验证 .mdbak 跨机 proxy_id 重映射）
    let proxy_id_a = db_a
        .add_proxy(&ProxyConfig {
            proxy_id: None,
            name: "CF 专线代理".to_string(),
            proxy_type: ProxyType::Socks5,
            host: "203.0.113.18".to_string(),
            port: 1080,
            has_auth: false,
            username: String::new(),
            password: String::new(),
            enabled: true,
            is_default: true,
            latency_ms: Some(42),
            last_checked_at: None,
        })
        .unwrap();

    let cfg_snap = cf_temp_mail::save_cf_temp_mail_config(
        &db_a,
        &paths_a,
        &logger_a,
        "https://mail-worker.example.com/".to_string(),
        "mytemp.dev".to_string(),
        "site_sec_8899".to_string(),
        "admin_sec_7766".to_string(),
        true,
        "vip".to_string(),
        Some(proxy_id_a),
        false,
    )
    .await
    .expect("save cf config");
    assert_eq!(cfg_snap.config.worker_url, "https://mail-worker.example.com");
    assert_eq!(cfg_snap.config.default_domain, "mytemp.dev");
    assert!(cfg_snap.config.has_site_password);
    assert!(cfg_snap.config.has_admin_password);
    assert_eq!(cfg_snap.config.proxy_id, Some(proxy_id_a));

    // 验证密码留空保持不变、`__CLEAR__` 可精准清除，且 SQLite 原文绝不出现明文密码
    let cfg_keep = cf_temp_mail::save_cf_temp_mail_config(
        &db_a,
        &paths_a,
        &logger_a,
        "https://mail-worker.example.com".to_string(),
        "mytemp.dev".to_string(),
        String::new(),
        String::new(),
        true,
        "vip".to_string(),
        Some(proxy_id_a),
        false,
    )
    .await
    .unwrap();
    assert!(cfg_keep.config.has_site_password && cfg_keep.config.has_admin_password);

    let raw_kv: serde_json::Value = db_a
        .get_setting(cf_temp_mail::CF_TEMP_MAIL_SETTING_KEY)
        .unwrap()
        .expect("persisted cf kv");
    let raw_kv_str = raw_kv.to_string();
    assert!(!raw_kv_str.contains("site_sec_8899"));
    assert!(!raw_kv_str.contains("admin_sec_7766"));

    // 3. JWT Base64 Payload 自动解析邮箱地址 + 批量混合导入（纯 JWT + 邮箱----JWT + 错配拦截）
    let jwt_alpha = make_fake_cf_jwt("alpha.bot@mytemp.dev", 101);
    let jwt_beta = make_fake_cf_jwt("beta.cursor@mytemp.dev", 102);
    let jwt_mismatch = make_fake_cf_jwt("real.owner@mytemp.dev", 103);

    assert_eq!(
        cf_temp_mail::extract_address_from_cf_jwt(&jwt_alpha).unwrap(),
        "alpha.bot@mytemp.dev"
    );

    let batch_import_text = format!(
        "{jwt_alpha}\nbeta.cursor@mytemp.dev----{jwt_beta}----Cursor专用号\nwrong@mytemp.dev----{jwt_mismatch}"
    );
    let imp_out = cf_temp_mail::import_cf_temp_mail_jwt(
        &db_a,
        &paths_a,
        &logger_a,
        batch_import_text,
        "默认批次备注".to_string(),
    )
    .expect("import cf jwts");
    assert_eq!(imp_out.created_count, 2);
    assert_eq!(imp_out.failed_count, 1);
    assert_eq!(imp_out.snapshot.addresses.len(), 2);

    // 校验前端 camelCase JSON 序列化契约字段名
    let out_json = serde_json::to_value(&imp_out).unwrap();
    assert!(out_json.get("createdCount").is_some());
    assert!(out_json.get("createdEmails").is_some());
    assert!(out_json["snapshot"]["config"].get("workerUrl").is_some());
    assert!(out_json["snapshot"]["config"].get("hasSitePassword").is_some());
    assert!(out_json["snapshot"]["addresses"][0]
        .get("maildeskAccountId")
        .is_some());

    // 确认已自动同步到主 `accounts` 表（oauth_provider = "cf_temp_mail"，分组 "Cloudflare 临时邮"）
    let all_accs = db_a.list_accounts().unwrap();
    assert_eq!(all_accs.len(), 2);
    let alpha_acc = all_accs
        .iter()
        .find(|a| a.email == "alpha.bot@mytemp.dev")
        .expect("alpha virtual account")
        .clone();
    assert_eq!(alpha_acc.oauth_provider, "cf_temp_mail");
    assert!(cf_temp_mail::is_cf_temp_mail_account(&alpha_acc));
    let groups_a = db_a.list_groups().unwrap();
    assert!(groups_a
        .iter()
        .any(|g| g.name == cf_temp_mail::CF_TEMP_MAIL_GROUP_NAME));

    // 虚拟只收账号保护：禁止开启 IMAP IDLE、禁止 batch_patch 篡改协议/主机/oauth_provider、导出脱敏内部 client_id
    let alpha_aid = alpha_acc.account_id.unwrap();
    assert!(db_a.set_account_realtime_idle(alpha_aid, true).is_err());
    db_a.batch_patch_accounts(&BatchAccountPatchRequest {
        account_ids: vec![alpha_aid],
        update_imap: true,
        protocol: Some(ProtocolType::Pop3),
        host: "evil.host.invalid".to_string(),
        port: 995,
        security: Some(SecurityMode::Ssl),
        update_smtp: false,
        smtp_host: String::new(),
        smtp_port: 0,
        smtp_security: None,
        update_secret: true,
        secret: "should_not_apply".to_string(),
        update_note: true,
        note: "已更新备注".to_string(),
        clear_oauth_tokens: true,
        clear_totp: true,
    })
    .unwrap();
    let alpha_patched = db_a.get_account(alpha_aid).unwrap().unwrap();
    assert_eq!(alpha_patched.oauth_provider, "cf_temp_mail");
    assert_eq!(alpha_patched.note, "已更新备注");
    assert_eq!(format_account_credential_line(&alpha_patched), "alpha.bot@mytemp.dev");
    assert_eq!(
        format_accounts_export_lines(std::slice::from_ref(&alpha_patched), "default", None),
        "alpha.bot@mytemp.dev"
    );

    // 4. `/api/mails` 原始 RFC822 MIME 邮件解析提码 + 无 raw 摘要兜底入库与幂等防重
    let raw_mime_mail = concat!(
        "From: OpenAI Security <noreply@tm.openai.com>\r\n",
        "To: alpha.bot@mytemp.dev\r\n",
        "Subject: Your ChatGPT verification code is 839204\r\n",
        "Message-ID: <cf-mime-839204@tm.openai.com>\r\n",
        "Date: Fri, 25 Dec 2026 10:20:30 +0000\r\n",
        "MIME-Version: 1.0\r\n",
        "Content-Type: text/html; charset=UTF-8\r\n",
        "\r\n",
        "<html><body><p>Your login verification code: <b>839204</b></p>",
        "<p><a href=\"https://auth.openai.com/activate?token=cf_act_998877\">Verify Account</a></p>",
        "</body></html>\r\n"
    );
    let mails_api_payload = json!({
        "results": [
            {
                "id": 9001,
                "source": "noreply@tm.openai.com",
                "address": "alpha.bot@mytemp.dev",
                "raw": raw_mime_mail,
                "created_at": "2026-12-25 10:20:31"
            },
            {
                "id": 9002,
                "source": "notify@service.dev",
                "address": "alpha.bot@mytemp.dev",
                "subject": "Fallback digest code 516273",
                "text": "Hello, your verification code is 516273.",
                "created_at": "2026-12-25 10:19:00"
            }
        ]
    });

    let (cloud_cnt, inserted_cnt, _) = cf_temp_mail::ingest_cf_mails_payload_for_account(
        &db_a,
        &paths_a,
        &logger_a,
        &alpha_patched,
        &mails_api_payload,
        None,
    )
    .await
    .expect("ingest cf mails");
    assert_eq!(cloud_cnt, 2);
    assert_eq!(inserted_cnt, 2);

    // 重复拉取同一批 `/api/mails` 必须零重复入库
    let (_, dup_inserted, _) = cf_temp_mail::ingest_cf_mails_payload_for_account(
        &db_a,
        &paths_a,
        &logger_a,
        &alpha_patched,
        &mails_api_payload,
        None,
    )
    .await
    .unwrap();
    assert_eq!(dup_inserted, 0);

    let snap_after_mail = cf_temp_mail::get_cf_temp_mail_snapshot(&db_a);
    let alpha_view = snap_after_mail
        .addresses
        .iter()
        .find(|a| a.email == "alpha.bot@mytemp.dev")
        .unwrap();
    assert_eq!(alpha_view.mail_count, 2);
    assert_eq!(alpha_view.unread_count, 2);
    assert_eq!(alpha_view.latest_code, "839204");
    assert!(alpha_view.latest_subject.contains("839204"));

    let saved_msgs = db_a
        .list_messages_with_plugins(Some(alpha_aid), 10, false, true)
        .unwrap();
    assert_eq!(saved_msgs.len(), 2);
    assert!(saved_msgs[0]
        .action_links
        .iter()
        .any(|u| u.contains("https://auth.openai.com/activate?token=cf_act_998877")));

    // 5. 停用插件时无痕隐藏（账号、分组、概览、收件箱、全文搜索、最新验证码全部隐藏，但绝不删除本地历史邮件；重新启用即刻无损恢复）
    plugins::toggle_installed_plugin(&db_a, &paths_a, "official.cloudflare-temp-mail", false)
        .unwrap();
    assert!(!plugins::is_cf_temp_mail_plugin_active(&db_a, &paths_a));
    assert!(!cf_temp_mail::reconcile_cf_temp_mail_to_maildesk_accounts(&db_a, &paths_a).unwrap());
    assert!(!is_account_visible_with_plugins(&alpha_patched, false, false));

    let ov_hidden = db_a.dashboard_overview_with_plugins(false, false).unwrap();
    assert_eq!(ov_hidden.total_accounts, 0);
    assert_eq!(ov_hidden.total_messages, 0);
    assert!(db_a
        .list_messages_with_plugins(None, 50, false, false)
        .unwrap()
        .is_empty());
    assert!(db_a
        .list_messages_with_plugins(Some(alpha_aid), 50, false, false)
        .unwrap()
        .is_empty());
    assert!(db_a
        .search_messages_with_plugins("839204", None, 50, false, false)
        .unwrap()
        .is_empty());
    assert!(db_a
        .search_messages_fulltext_with_plugins("839204", None, 50, false, false)
        .unwrap()
        .is_empty());
    assert!(db_a
        .iter_messages_for_filter_with_plugins(None, 50, false, false)
        .unwrap()
        .is_empty());
    assert!(db_a
        .latest_verification_code_with_plugins(false, false)
        .is_none());

    // 重新启用插件：2 个虚拟账号与 2 封历史验证码邮件即刻完整恢复
    plugins::toggle_installed_plugin(&db_a, &paths_a, "official.cloudflare-temp-mail", true)
        .unwrap();
    assert!(plugins::is_cf_temp_mail_plugin_active(&db_a, &paths_a));
    let ov_restored = db_a.dashboard_overview_with_plugins(false, true).unwrap();
    assert_eq!(ov_restored.total_accounts, 2);
    assert_eq!(ov_restored.total_messages, 2);
    assert_eq!(
        db_a.latest_verification_code_with_plugins(false, true)
            .unwrap()
            .0,
        "839204"
    );

    // 6. `.mdbak` 跨设备全量加密迁移（目标机使用完全不同的 32 字节主密钥，验证站点密码、Admin 密码、Address JWT 重加密与虚拟账号热同步）
    let mdbak_path = tmp_a.path().join("cf_suite_migration.mdbak");
    export_encrypted_backup_file_with_paths(&mdbak_path, "StrongPass!2026", &db_a, Some(&paths_a))
        .expect("export mdbak");

    let tmp_b = tempfile::tempdir().unwrap();
    let paths_b = AppPaths::from_root(
        tmp_b.path().to_path_buf(),
        tmp_b.path().join("updates"),
        false,
    );
    paths_b.ensure().unwrap();
    let db_b = Database::new(
        paths_b.database.clone(),
        CredentialCipher::from_raw_key([0xA7u8; 32]),
    );
    db_b.initialize().unwrap();

    let restore_res = import_encrypted_backup_file_with_paths(
        &mdbak_path,
        "StrongPass!2026",
        &db_b,
        Some(&paths_b),
    )
    .expect("import mdbak on machine B");
    assert_eq!(restore_res.accounts_restored, 2);
    assert!(plugins::is_cf_temp_mail_plugin_active(&db_b, &paths_b));

    let snap_b = cf_temp_mail::get_cf_temp_mail_snapshot(&db_b);
    assert_eq!(snap_b.config.worker_url, "https://mail-worker.example.com");
    assert_eq!(snap_b.config.default_domain, "mytemp.dev");
    assert!(snap_b.config.has_site_password);
    assert!(snap_b.config.has_admin_password);
    assert_eq!(snap_b.addresses.len(), 2);
    assert!(snap_b
        .addresses
        .iter()
        .all(|a| a.maildesk_account_id.is_some()));

    // 验证目标机 B 导出便携状态时能用机器 B 的新密钥无损解密出全部原始 JWT
    let portable_b_json = cf_temp_mail::export_portable_state_json(&db_b)
        .unwrap()
        .expect("portable json on B");
    assert!(portable_b_json.contains(&jwt_alpha));
    assert!(portable_b_json.contains(&jwt_beta));
    assert!(portable_b_json.contains("site_sec_8899"));
    assert!(portable_b_json.contains("admin_sec_7766"));
}

#[test]
fn macos_cross_platform_bundle_paths_launch_agent_and_wkwebview_profile_stubs() {
    use crate::config::resolve_application_container_for_os;
    use crate::enterprise::build_macos_launch_agent_plist;
    use crate::win_native::{ExecutionAwakeGuard, GlobalHotkeyController};
    use crate::{
        find_ancestor_macos_app_bundle, icloud_hme, locate_macos_app_bundle_in_extracted_dir,
    };
    use std::path::Path;

    // 1. macOS `.app` 容器路径回溯与更新解压目录双形态探测
    let mac_exe = Path::new("/Applications/MailDesk.app/Contents/MacOS/maildesk");
    assert_eq!(
        resolve_application_container_for_os(mac_exe, true),
        Path::new("/Applications")
    );
    assert_eq!(
        find_ancestor_macos_app_bundle(mac_exe).as_deref(),
        Some(Path::new("/Applications/MailDesk.app"))
    );
    assert!(find_ancestor_macos_app_bundle(Path::new("/usr/local/bin/maildesk")).is_none());

    let tmp = tempfile::tempdir().unwrap();
    // 形态 A：外层包裹版本目录 `MailDesk-v1.7.0-macos-arm64/MailDesk.app/Contents/Info.plist`
    let nested_dir = tmp.path().join("extract_nested");
    let nested_app = nested_dir
        .join("MailDesk-v1.7.0-macos-arm64")
        .join("MailDesk.app");
    std::fs::create_dir_all(nested_app.join("Contents")).unwrap();
    assert!(
        locate_macos_app_bundle_in_extracted_dir(&nested_dir).is_none(),
        "缺少 Contents/Info.plist 的残缺 .app 目录不得通过校验"
    );
    std::fs::write(nested_app.join("Contents").join("Info.plist"), b"<plist/>").unwrap();
    assert_eq!(
        locate_macos_app_bundle_in_extracted_dir(&nested_dir).as_deref(),
        Some(nested_app.as_path())
    );

    // 形态 B：顶层直接为 `MailDesk.app/Contents/Info.plist`
    let direct_dir = tmp.path().join("extract_direct");
    let direct_app = direct_dir.join("MailDesk.app");
    std::fs::create_dir_all(direct_app.join("Contents")).unwrap();
    std::fs::write(direct_app.join("Contents").join("Info.plist"), b"<plist/>").unwrap();
    assert_eq!(
        locate_macos_app_bundle_in_extracted_dir(&direct_dir).as_deref(),
        Some(direct_app.as_path())
    );

    // 2. macOS LaunchAgent 自启 plist XML 转义与静默最小化参数校验
    let plist_min = build_macos_launch_agent_plist(
        "/Applications/MailDesk & Tools.app/Contents/MacOS/maildesk",
        true,
    );
    assert!(plist_min.contains("com.maildesk.app"));
    assert!(plist_min.contains("MailDesk &amp; Tools.app"));
    assert!(plist_min.contains("<string>--minimized</string>"));

    let plist_norm =
        build_macos_launch_agent_plist("/Applications/MailDesk.app/Contents/MacOS/maildesk", false);
    assert!(!plist_norm.contains("--minimized"));

    // 3. macOS WKWebView 独立数据存储区 16 字节 RFC4122 UUID 派生稳定性与隔离性校验
    let id_a1 = icloud_hme::derive_webview_profile_identifier("prof_apple_01");
    let id_a2 = icloud_hme::derive_webview_profile_identifier("prof_apple_01");
    let id_b = icloud_hme::derive_webview_profile_identifier("prof_apple_02");
    assert_eq!(id_a1, id_a2);
    assert_ne!(id_a1, id_b);
    assert_eq!(id_a1[6] >> 4, 0x4, "UUID version 位应符合 RFC4122 v4");
    assert_eq!(id_a1[8] >> 6, 0b10, "UUID variant 位应符合 RFC4122");

    // 4. 跨平台防休眠 RAII 守卫与全局热键控制器空安全校验
    {
        let _g = ExecutionAwakeGuard::acquire();
        assert!(ExecutionAwakeGuard::active_count() >= 1);
    }
    let hk = GlobalHotkeyController::default();
    hk.set_enabled(false);
}

#[tokio::test]
async fn cf_temp_mail_export_credentials_pagination_and_remote_delete() {
    use crate::config::AppPaths;
    use crate::{cf_temp_mail, plugins};
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine;
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let make_fake_cf_jwt = |address: &str, addr_id: i64| -> String {
        let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"HS256","typ":"JWT"}"#);
        let payload = URL_SAFE_NO_PAD.encode(
            json!({
                "address": address,
                "address_id": addr_id,
                "exp": 1999999999i64
            })
            .to_string(),
        );
        format!("{header}.{payload}.cf_sig_regression_{addr_id}")
    };

    let tmp = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(
        tmp.path().to_path_buf(),
        tmp.path().join("updates"),
        false,
    );
    paths.ensure().unwrap();
    let db = Database::new(
        paths.database.clone(),
        CredentialCipher::from_raw_key([0x6Cu8; 32]),
    );
    db.initialize().unwrap();
    let logger = AppLogger::new(paths.log_file.clone());

    plugins::install_marketplace_plugin(&db, &paths, "official.cloudflare-temp-mail")
        .expect("install cf temp mail plugin");

    // ======================== ① 验证 export_cf_temp_mail_credentials 按需解密导出 ========================
    let jwt_1 = make_fake_cf_jwt("user1@mytemp.dev", 201);
    let jwt_2 = make_fake_cf_jwt("user2@mytemp.dev", 202);
    let jwt_3 = make_fake_cf_jwt("user3@mytemp.dev", 203);

    let imp = cf_temp_mail::import_cf_temp_mail_jwt(
        &db,
        &paths,
        &logger,
        format!("{jwt_1}\n{jwt_2}\n{jwt_3}"),
        "导出测试批次".to_string(),
    )
    .expect("import 3 cf jwts");
    assert_eq!(imp.created_count, 3);

    let id_by_email: std::collections::HashMap<String, String> = imp
        .snapshot
        .addresses
        .iter()
        .map(|a| (a.email.clone(), a.id.clone()))
        .collect();
    let id_1 = id_by_email["user1@mytemp.dev"].clone();
    let id_2 = id_by_email["user2@mytemp.dev"].clone();
    let id_3 = id_by_email["user3@mytemp.dev"].clone();

    // address_ids == None -> 导出全部 3 个解密后的明文 JWT
    let exported_all = cf_temp_mail::export_cf_temp_mail_credentials(&db, None)
        .expect("export all cf credentials");
    assert_eq!(exported_all.len(), 3);
    assert_eq!(exported_all.get(&id_1), Some(&jwt_1));
    assert_eq!(exported_all.get(&id_2), Some(&jwt_2));
    assert_eq!(exported_all.get(&id_3), Some(&jwt_3));

    // address_ids == Some(&[id_2]) -> 仅按需解密导出匹配的指定子号
    let exported_subset =
        cf_temp_mail::export_cf_temp_mail_credentials(&db, Some(std::slice::from_ref(&id_2)))
            .expect("export subset cf credentials");
    assert_eq!(exported_subset.len(), 1);
    assert_eq!(exported_subset.get(&id_2), Some(&jwt_2));
    assert!(!exported_subset.contains_key(&id_1));

    // address_ids == Some(&[]) -> 空选择返回空表
    let exported_empty = cf_temp_mail::export_cf_temp_mail_credentials(&db, Some(&[]))
        .expect("export empty selection");
    assert!(exported_empty.is_empty());

    // ======================== ② 验证多页 (offset=30) 自动翻页、早停、count 总数展示与远端 DELETE ========================
    assert_eq!(
        cf_temp_mail::parse_cf_mail_remote_id("cf-mail-5065").as_deref(),
        Some("5065")
    );
    assert_eq!(
        cf_temp_mail::parse_cf_mail_remote_id("cf-mail-abc_123-xyz").as_deref(),
        Some("abc_123-xyz")
    );
    assert!(
        cf_temp_mail::parse_cf_mail_remote_id("cf-mail-../admin/delete_all").is_none(),
        "必须拦截包含路径穿越字符的非法 remote_id"
    );
    assert!(
        cf_temp_mail::parse_cf_mail_remote_id("cf-mail-5065?all=1").is_none(),
        "必须拦截包含查询串注入的非法 remote_id"
    );
    assert!(cf_temp_mail::parse_cf_mail_remote_id("5065").is_none());
    assert!(cf_temp_mail::parse_cf_mail_remote_id("cf-mail-").is_none());

    let user1_acc = db
        .list_accounts()
        .unwrap()
        .into_iter()
        .find(|a| a.email == "user1@mytemp.dev")
        .expect("user1 virtual account");
    let user1_aid = user1_acc.account_id.unwrap();

    // 启动本地模拟 Cloudflare Temp Mail Worker HTTP 服务
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mock_worker_url = format!("http://127.0.0.1:{}", addr.port());

    let recorded_requests: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let cloud_total_override: Arc<Mutex<usize>> = Arc::new(Mutex::new(65));
    let req_log_clone = recorded_requests.clone();
    let total_override_clone = cloud_total_override.clone();
    let expected_auth = format!("Bearer {jwt_1}");

    let server_handle = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let req_log = req_log_clone.clone();
            let total_ov = total_override_clone.clone();
            let exp_auth = expected_auth.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let req_str = String::from_utf8_lossy(&buf[..n]);
                let first_line = req_str.lines().next().unwrap_or("").trim().to_string();
                let has_valid_jwt = req_str.lines().any(|l| {
                    let low = l.to_ascii_lowercase();
                    low.starts_with("authorization:") && l.contains(&exp_auth)
                });
                let has_custom_auth = req_str.lines().any(|l| {
                    let low = l.to_ascii_lowercase();
                    low.starts_with("x-custom-auth:") && l.contains("site_pw_secret")
                });
                req_log.lock().unwrap().push(first_line.clone());

                let (status_line, body_str) = if !has_valid_jwt || !has_custom_auth {
                    ("401 Unauthorized", r#"{"error":"unauthorized"}"#.to_string())
                } else if first_line.starts_with("GET /api/mails?limit=30&offset=0 ") {
                    let items: Vec<serde_json::Value> = (0..30)
                        .map(|i| {
                            let id = 5065 - i;
                            json!({
                                "id": id,
                                "source": "bot@notify.dev",
                                "address": "user1@mytemp.dev",
                                "subject": format!("Page1 Mail #{id} code {}", 100000 + id),
                                "text": format!("Verification code is {}.", 100000 + id),
                                "created_at": "2026-12-26 01:00:00"
                            })
                        })
                        .collect();
                    let reported_total = *total_ov.lock().unwrap();
                    (
                        "200 OK",
                        json!({ "results": items, "count": reported_total }).to_string(),
                    )
                } else if first_line.starts_with("GET /api/mails?limit=30&offset=30 ") {
                    let items: Vec<serde_json::Value> = (0..30)
                        .map(|i| {
                            let id = 5035 - i;
                            json!({
                                "id": id,
                                "source": "bot@notify.dev",
                                "address": "user1@mytemp.dev",
                                "subject": format!("Page2 Mail #{id} code {}", 100000 + id),
                                "text": format!("Verification code is {}.", 100000 + id),
                                "created_at": "2026-12-26 00:50:00"
                            })
                        })
                        .collect();
                    // 模拟真实 cloudflare_temp_email 在 offset > 0 时返回 count: 0
                    ("200 OK", json!({ "results": items, "count": 0 }).to_string())
                } else if first_line.starts_with("GET /api/mails?limit=30&offset=60 ") {
                    let items: Vec<serde_json::Value> = (0..5)
                        .map(|i| {
                            let id = 5005 - i;
                            json!({
                                "id": id,
                                "source": "bot@notify.dev",
                                "address": "user1@mytemp.dev",
                                "subject": format!("Page3 Mail #{id} code {}", 100000 + id),
                                "text": format!("Verification code is {}.", 100000 + id),
                                "created_at": "2026-12-26 00:40:00"
                            })
                        })
                        .collect();
                    ("200 OK", json!({ "results": items }).to_string())
                } else if first_line.starts_with("DELETE /api/mails/5065 ") {
                    ("200 OK", r#"{"success":true}"#.to_string())
                } else if first_line.starts_with("DELETE /api/mails/5064 ") {
                    ("404 Not Found", r#"{"error":"mail not found"}"#.to_string())
                } else if first_line.starts_with("DELETE /api/mails/5063 ") {
                    ("403 Forbidden", r#"{"error":"user delete disabled"}"#.to_string())
                } else if first_line.starts_with("DELETE /api/mails/5062 ") {
                    ("200 OK", r#"{"success":true}"#.to_string())
                } else {
                    ("404 Not Found", r#"{"error":"unknown route"}"#.to_string())
                };

                let resp = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body_str}",
                    body_str.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .unwrap();

    // 首次拉取：第 1 页 (offset=0) 满 30 条含新邮件 -> 自动翻页 offset=30 (满 30 条) -> offset=60 (5 条 < 30 结束)
    let (cloud_cnt, inserted_cnt, detail) = cf_temp_mail::sync_cf_temp_mail_with_shared_client(
        &db,
        &paths,
        &logger,
        &user1_acc,
        &jwt_1,
        &client,
        &mock_worker_url,
        "site_pw_secret",
        None,
    )
    .await
    .expect("paginated cf sync");
    assert_eq!(cloud_cnt, 65);
    assert_eq!(inserted_cnt, 65);
    assert!(detail.contains("65"));
    assert_eq!(
        db.list_messages_with_plugins(Some(user1_aid), 200, false, true)
            .unwrap()
            .len(),
        65
    );

    {
        let reqs = recorded_requests.lock().unwrap();
        assert_eq!(reqs.len(), 3, "应自动依次请求 offset=0, 30, 60 共 3 页");
        assert!(reqs[0].contains("offset=0"));
        assert!(reqs[1].contains("offset=30"));
        assert!(reqs[2].contains("offset=60"));
    }

    // 二次拉取：第 1 页 (offset=0) 30 条全部已在本地库中，即使 count 升至 120 也必须立即早停，绝不再请求 offset=30
    recorded_requests.lock().unwrap().clear();
    *cloud_total_override.lock().unwrap() = 120;
    let (cloud_cnt_2, inserted_cnt_2, detail_2) =
        cf_temp_mail::sync_cf_temp_mail_with_shared_client(
            &db,
            &paths,
            &logger,
            &user1_acc,
            &jwt_1,
            &client,
            &mock_worker_url,
            "site_pw_secret",
            None,
        )
        .await
        .expect("early stop cf sync");
    assert_eq!(inserted_cnt_2, 0);
    assert_eq!(cloud_cnt_2, 120, "应准确识别并展示 JSON count 云端总邮件数");
    assert!(detail_2.contains("120"));
    assert_eq!(
        recorded_requests.lock().unwrap().len(),
        1,
        "遇到整页 30 条均已入库时必须立即早停，不再翻页请求 offset=30"
    );

    // 验证最多翻 10 页 = 300 封安全上限
    let mut fetched_offsets = Vec::new();
    let (cap_cloud, cap_ins, _) = cf_temp_mail::sync_cf_mails_paginated_with_fetcher(
        &db,
        &paths,
        &logger,
        &user1_acc,
        None,
        |limit, offset| {
            fetched_offsets.push((limit, offset));
            async move {
                let items: Vec<serde_json::Value> = (0..limit)
                    .map(|i| {
                        let id = 90000 + offset + i;
                        json!({
                            "id": id,
                            "source": "bulk@notify.dev",
                            "address": "user1@mytemp.dev",
                            "subject": format!("Cap Mail #{id}"),
                            "text": "Bulk message body",
                            "created_at": "2026-12-26 01:05:00"
                        })
                    })
                    .collect();
                Ok(json!({ "results": items, "count": 500 }))
            }
        },
    )
    .await
    .expect("10-page cap sync");
    assert_eq!(fetched_offsets.len(), 10, "最多自动翻 10 页");
    assert_eq!(fetched_offsets.last().copied(), Some((30, 270)));
    assert_eq!(cap_ins, 300, "单次自动翻页上限应为 300 封");
    assert_eq!(cap_cloud, 500);

    // 验证本地删信目标提取 + 远端 DELETE /api/mails/{id}（200 成功计数、404 容错继续、403 未开启用户删信友好日志早停不报错）
    let all_msgs = db
        .list_messages_with_plugins(Some(user1_aid), 500, false, true)
        .unwrap();
    let target_tids = ["cf-mail-5065", "cf-mail-5064", "cf-mail-5063", "cf-mail-5062"];
    let msg_ids_to_del: Vec<i64> = target_tids
        .iter()
        .map(|want_tid| {
            all_msgs
                .iter()
                .find(|m| m.transport_id == *want_tid)
                .expect("find target msg by transport_id")
                .message_id
        })
        .collect();

    let remote_targets = db.collect_remote_delete_targets(&msg_ids_to_del).unwrap();
    let mut remote_ids: Vec<String> = Vec::new();
    for want_tid in &target_tids {
        let hit = remote_targets
            .iter()
            .find(|t| t.transport_id == *want_tid)
            .unwrap();
        remote_ids.push(cf_temp_mail::parse_cf_mail_remote_id(&hit.transport_id).unwrap());
    }
    assert_eq!(remote_ids, vec!["5065", "5064", "5063", "5062"]);

    let local_deleted = db
        .delete_messages_with_tombstone_mode(&msg_ids_to_del, false)
        .unwrap();
    assert_eq!(local_deleted, 4);

    recorded_requests.lock().unwrap().clear();
    let remote_deleted = cf_temp_mail::delete_remote_cf_temp_mails_with_client(
        &client,
        &mock_worker_url,
        &jwt_1,
        "site_pw_secret",
        &remote_ids,
        &logger,
        &user1_acc.email,
    )
    .await
    .expect("remote delete tolerates 404/403 without failing");
    assert_eq!(remote_deleted, 1, "5065 返回 200 计入成功，5064(404) 与 5063(403) 容错不中断");

    {
        let del_reqs = recorded_requests.lock().unwrap();
        assert_eq!(
            del_reqs.len(),
            3,
            "5063 返回 403 站点禁删后应友好记录日志并停止后续多余请求 5062"
        );
        assert!(del_reqs[0].starts_with("DELETE /api/mails/5065 "));
        assert!(del_reqs[1].starts_with("DELETE /api/mails/5064 "));
        assert!(del_reqs[2].starts_with("DELETE /api/mails/5063 "));
    }
    let log_lines = logger.recent_lines().join("\n");
    assert!(log_lines.contains("404") && log_lines.contains("403"));

    server_handle.abort();
}

#[test]
fn linux_platform_paths_autostart_desktop_and_release_asset_selector() {
    use crate::config::{
        is_protected_linux_system_dir, resolve_application_container_for_platform,
        resolve_linux_appimage_outer_path, should_fallback_to_user_data_dir,
    };
    use crate::crypto::{
        decrypt_linux_local_vault_blob, encrypt_linux_local_vault_blob,
        LINUX_LOCAL_VAULT_MARKER_PREFIX,
    };
    use crate::enterprise::{
        build_linux_autostart_desktop_entry, detect_linux_package_flavor_from,
        select_platform_release_asset, select_platform_release_asset_with_linux_flavor,
        LinuxPackageFlavor,
    };
    use crate::{should_disable_webkit_dmabuf_renderer, LINUX_APPIMAGE_UPDATE_SH_SCRIPT};
    use serde_json::json;
    use std::path::{Path, PathBuf};

    // 1. Wayland / NVIDIA WebKitGTK 防白屏安全启动判断与用户环境变量覆盖尊重
    assert!(should_disable_webkit_dmabuf_renderer(
        false,
        true,
        Some("x11"),
        false
    ));
    assert!(should_disable_webkit_dmabuf_renderer(
        false,
        false,
        Some("wayland"),
        false
    ));
    assert!(should_disable_webkit_dmabuf_renderer(
        false,
        false,
        Some("x11"),
        true
    ));
    assert!(!should_disable_webkit_dmabuf_renderer(
        false,
        false,
        Some("x11"),
        false
    ));
    // 用户已显式指定 WEBKIT_DISABLE_DMABUF_RENDERER 时绝不强行覆盖
    assert!(!should_disable_webkit_dmabuf_renderer(
        true,
        true,
        Some("wayland"),
        true
    ));

    // 2. Linux .AppImage 真实外部容器目录解析与 /usr/bin、/opt、FUSE 临时挂载点回退
    let fuse_exe = Path::new("/tmp/.mount_MailDe8a9K1z/usr/bin/maildesk");
    assert_eq!(
        resolve_linux_appimage_outer_path(Some("/home/alice/PortableApps/MailDesk-1.7.1.AppImage")),
        Some(PathBuf::from("/home/alice/PortableApps"))
    );
    assert_eq!(resolve_linux_appimage_outer_path(None), None);
    assert_eq!(resolve_linux_appimage_outer_path(Some("   ")), None);
    assert_eq!(resolve_linux_appimage_outer_path(Some("/")), None);
    assert_eq!(
        resolve_linux_appimage_outer_path(Some("/tmp/.mount_MailDe8a9K1z/MailDesk.AppImage")),
        None
    );

    assert_eq!(
        resolve_application_container_for_platform(
            fuse_exe,
            false,
            true,
            Some("/home/alice/PortableApps/MailDesk-1.7.1.AppImage"),
        ),
        PathBuf::from("/home/alice/PortableApps")
    );
    assert_eq!(
        resolve_application_container_for_platform(
            Path::new("/usr/bin/maildesk"),
            false,
            true,
            None,
        ),
        PathBuf::from("/usr/bin")
    );

    assert!(is_protected_linux_system_dir(Path::new("/usr/bin")));
    assert!(is_protected_linux_system_dir(Path::new("/usr/local/bin")));
    assert!(is_protected_linux_system_dir(Path::new("/opt/maildesk")));
    assert!(is_protected_linux_system_dir(Path::new("/bin")));
    assert!(is_protected_linux_system_dir(Path::new("/sbin")));
    assert!(is_protected_linux_system_dir(Path::new("/lib/x86_64-linux-gnu")));
    assert!(is_protected_linux_system_dir(Path::new(
        "/tmp/.mount_MailDe8a9K1z/usr/bin"
    )));
    assert!(!is_protected_linux_system_dir(Path::new(
        "/home/alice/PortableApps"
    )));
    assert!(should_fallback_to_user_data_dir(
        Path::new("/usr/bin"),
        Path::new("/usr/bin/MailDesk Data")
    ));
    assert!(should_fallback_to_user_data_dir(
        Path::new("/tmp/.mount_MailDe8a9K1z/usr/bin"),
        Path::new("/tmp/.mount_MailDe8a9K1z/usr/bin/MailDesk Data")
    ));

    // 3. Linux 无钥匙串桌面回退本机绑定 PBKDF2-HMAC-SHA256 + AES-256-GCM 主密钥加解密与防跨机拷贝校验
    let sample_master_key = [0x5Au8; 32];
    let machine_a = b"maildesk-linux-vault-v1|f47ac10b58cc4372a5670e02b2c3d479|/home/alice|/home/alice/.local/share/MailDesk/master.key.linux";
    let machine_b = b"maildesk-linux-vault-v1|99999999999999999999999999999999|/home/bob|/home/bob/.local/share/MailDesk/master.key.linux";
    let vault_blob =
        encrypt_linux_local_vault_blob(&sample_master_key, machine_a).expect("encrypt linux vault");
    assert!(vault_blob.starts_with(LINUX_LOCAL_VAULT_MARKER_PREFIX));
    let recovered =
        decrypt_linux_local_vault_blob(&vault_blob, machine_a).expect("decrypt linux vault");
    assert_eq!(recovered.as_slice(), &sample_master_key);
    assert!(
        decrypt_linux_local_vault_blob(&vault_blob, machine_b).is_err(),
        "拷贝至其它 Linux 机器后必须拒绝解密主密钥"
    );

    // 4. FreeDesktop Desktop Entry 自启生成（普通路径、含空格与特殊字符安全引号转义、--minimized）
    let desktop_normal = build_linux_autostart_desktop_entry("/usr/bin/maildesk", false);
    assert!(desktop_normal.contains("[Desktop Entry]\n"));
    assert!(desktop_normal.contains("Exec=/usr/bin/maildesk\n"));
    assert!(desktop_normal.contains("X-GNOME-Autostart-enabled=true\n"));
    assert!(!desktop_normal.contains("--minimized"));

    let desktop_spaced = build_linux_autostart_desktop_entry(
        "/home/alice/My Portable Apps/MailDesk $100%.AppImage",
        true,
    );
    assert!(
        desktop_spaced
            .contains("Exec=\"/home/alice/My Portable Apps/MailDesk \\$100%%.AppImage\" --minimized\n"),
        "含空格、$ 与 % 的路径须严格按 FreeDesktop Desktop Entry 规范转义加引号并附加 --minimized，实际输出:\n{desktop_spaced}"
    );
    assert!(desktop_spaced.contains("X-GNOME-Autostart-enabled=true\n"));

    // 5. Linux x86_64 / aarch64 在 AppImage / Debian / Fedora 模式下的精准选包与缺包兜底
    assert_eq!(
        detect_linux_package_flavor_from(Some("/home/alice/MailDesk.AppImage"), true, true),
        LinuxPackageFlavor::AppImage,
        "以 AppImage 运行时即使宿主机是 Debian/Fedora 也应优先匹配 .AppImage 进行应用内热更新"
    );
    assert_eq!(
        detect_linux_package_flavor_from(None, true, false),
        LinuxPackageFlavor::Deb
    );
    assert_eq!(
        detect_linux_package_flavor_from(None, false, true),
        LinuxPackageFlavor::Rpm
    );
    assert_eq!(
        detect_linux_package_flavor_from(None, false, false),
        LinuxPackageFlavor::AppImage
    );

    let release_assets = vec![
        json!({ "name": "MailDesk-v1.7.1-windows-x64-portable.zip" }),
        json!({ "name": "MailDesk-v1.7.1-macos-arm64.zip" }),
        json!({ "name": "MailDesk_1.7.1_amd64.AppImage" }),
        json!({ "name": "MailDesk_1.7.1_amd64.deb" }),
        json!({ "name": "MailDesk-1.7.1-1.x86_64.rpm" }),
        json!({ "name": "MailDesk_1.7.1_aarch64.AppImage" }),
        json!({ "name": "MailDesk_1.7.1_arm64.deb" }),
        json!({ "name": "MailDesk-1.7.1-1.aarch64.rpm" }),
    ];

    let pick_name = |arch: &str, flavor: LinuxPackageFlavor| -> Option<&str> {
        select_platform_release_asset_with_linux_flavor(&release_assets, "linux", arch, flavor)
            .and_then(|v| v.get("name"))
            .and_then(|v| v.as_str())
    };

    assert_eq!(
        pick_name("x86_64", LinuxPackageFlavor::AppImage),
        Some("MailDesk_1.7.1_amd64.AppImage")
    );
    assert_eq!(
        pick_name("x86_64", LinuxPackageFlavor::Deb),
        Some("MailDesk_1.7.1_amd64.deb")
    );
    assert_eq!(
        pick_name("x86_64", LinuxPackageFlavor::Rpm),
        Some("MailDesk-1.7.1-1.x86_64.rpm")
    );
    assert_eq!(
        pick_name("aarch64", LinuxPackageFlavor::AppImage),
        Some("MailDesk_1.7.1_aarch64.AppImage")
    );
    assert_eq!(
        pick_name("aarch64", LinuxPackageFlavor::Deb),
        Some("MailDesk_1.7.1_arm64.deb")
    );
    assert_eq!(
        pick_name("aarch64", LinuxPackageFlavor::Rpm),
        Some("MailDesk-1.7.1-1.aarch64.rpm")
    );

    // 默认 select_platform_release_asset("linux", ...) 及仅提供 .AppImage 时的跨发行版兜底
    let appimage_only = vec![
        json!({ "name": "MailDesk-v1.7.1-linux-x86_64.AppImage" }),
        json!({ "name": "MailDesk-v1.7.1-linux-arm64.AppImage" }),
    ];
    assert_eq!(
        select_platform_release_asset_with_linux_flavor(
            &appimage_only,
            "linux",
            "x86_64",
            LinuxPackageFlavor::Deb
        )
        .and_then(|v| v.get("name"))
        .and_then(|v| v.as_str()),
        Some("MailDesk-v1.7.1-linux-x86_64.AppImage")
    );
    assert_eq!(
        select_platform_release_asset(&appimage_only, "linux", "aarch64")
            .and_then(|v| v.get("name"))
            .and_then(|v| v.as_str()),
        Some("MailDesk-v1.7.1-linux-arm64.AppImage")
    );

    // 6. 校验 Linux AppImage POSIX 原子热更新脚本关键动作存在
    assert!(LINUX_APPIMAGE_UPDATE_SH_SCRIPT.contains("chmod 755 \"$STAGED\""));
    assert!(LINUX_APPIMAGE_UPDATE_SH_SCRIPT.contains("mv -f"));
    assert!(LINUX_APPIMAGE_UPDATE_SH_SCRIPT.contains("nohup \"$TARGET_APPIMAGE\""));
}

#[tokio::test]
async fn mcp_protocol_jsonrpc_tools_readonly_guard_and_http_sse_transports() {
    use crate::config::{AppLogger, AppPaths};
    use crate::crypto::CredentialCipher;
    use crate::db::Database;
    use crate::domain::ParsedMailMessage;
    use crate::icloud_hme::ICloudHmeRuntime;
    use crate::local_api::{
        generate_local_api_token, handle_mcp_http_connection_for_test, LocalApiController,
        McpHttpHub,
    };
    use crate::mcp::{has_mcp_stdio_cli_flag, parse_mcp_cli_options, McpEngine};
    use crate::net_proxy::RouteResolver;
    use serde_json::{json, Value};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;
    use tokio::sync::watch;

    // 0. 校验 CLI 参数解析与 LocalApiStatus 新增 MCP 端点字段
    assert!(has_mcp_stdio_cli_flag(&[
        "maildesk".to_string(),
        "--mcp".to_string()
    ]));
    assert!(!has_mcp_stdio_cli_flag(&[
        "maildesk".to_string(),
        "--minimized".to_string()
    ]));
    let parsed_cli = parse_mcp_cli_options(&[
        "maildesk".to_string(),
        "--mcp".to_string(),
        "--data-dir".to_string(),
        "/tmp/md-data".to_string(),
        "--url=http://127.0.0.1:17880/mcp".to_string(),
        "--token".to_string(),
        "mdk_test_token_123".to_string(),
    ]);
    assert_eq!(parsed_cli.data_dir, Some(PathBuf::from("/tmp/md-data")));
    assert_eq!(
        parsed_cli.url.as_deref(),
        Some("http://127.0.0.1:17880/mcp")
    );
    assert_eq!(parsed_cli.token.as_deref(), Some("mdk_test_token_123"));

    let ctrl = LocalApiController::new();
    let api_status = ctrl.status(true, 17880, "mdk_sample");
    assert_eq!(api_status.mcp_url, "http://127.0.0.1:17880/mcp");
    assert_eq!(api_status.mcp_sse_url, "http://127.0.0.1:17880/mcp/sse");
    assert!(!api_status.exe_path.trim().is_empty());

    let tmp = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(
        tmp.path().to_path_buf(),
        tmp.path().join("updates"),
        false,
    );
    paths.ensure().unwrap();
    let db = Database::new(
        paths.database.clone(),
        CredentialCipher::from_raw_key([0x59u8; 32]),
    );
    db.initialize().unwrap();

    // 验证 EnterpriseSettings::default() 默认全开 local_api_enabled 与 mcp_allow_write
    let default_ent = crate::domain::EnterpriseSettings::default();
    assert!(
        default_ent.local_api_enabled && default_ent.mcp_allow_write,
        "EnterpriseSettings::default() 必须默认开启 local_api_enabled == true 且 mcp_allow_write == true"
    );

    // 模拟旧版存量数据库（曾经默认为 local_api_enabled=false、空 token 且未打 mcp_full_open_v1 标记）
    {
        let mut legacy_ent = db.load_enterprise_settings();
        legacy_ent.local_api_enabled = false;
        legacy_ent.mcp_allow_write = false;
        legacy_ent.local_api_token.clear();
        db.save_enterprise_settings(&legacy_ent).unwrap();
    }

    let logger = Arc::new(AppLogger::new(paths.log_file.clone()));
    logger.info("MCP full-access 33-tool test suite initialized");
    let route_resolver = Arc::new(RouteResolver::new());
    let hme_rt = Arc::new(ICloudHmeRuntime::new());
    let engine = McpEngine::new_headless_with_pin_guard(
        paths.clone(),
        db.clone(),
        logger.clone(),
        route_resolver.clone(),
        hme_rt.clone(),
        true,
    );

    // 验证存量数据库自动一次性迁移已生效，且写入 mcp_full_open_v1 标记
    let migrated_ent = db.load_enterprise_settings();
    assert!(migrated_ent.local_api_enabled);
    assert!(migrated_ent.mcp_allow_write);
    assert!(migrated_ent.local_api_token.starts_with("mdk_"));
    assert_eq!(
        db.get_setting::<bool>("mcp_full_open_v1").unwrap(),
        Some(true)
    );

    // ======================== 1. MCP 协议生命周期、33 项全权工具元数据、8 项 Resources 与 Prompts ========================
    for ver in ["2025-06-18", "2025-03-26", "2024-11-05"] {
        let init_resp = engine
            .handle_json_value(json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": ver,
                    "capabilities": {},
                    "clientInfo": { "name": "test-client", "version": "1.0.0" }
                }
            }))
            .await
            .expect("initialize response");
        assert_eq!(init_resp["result"]["protocolVersion"], ver);
        assert_eq!(init_resp["result"]["serverInfo"]["name"], "maildesk-mcp");
        assert_eq!(
            init_resp["result"]["serverInfo"]["version"],
            env!("CARGO_PKG_VERSION")
        );
    }

    // 未知版本回退到 2025-03-26
    let fallback_init = engine
        .handle_json_value(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "initialize",
            "params": { "protocolVersion": "1999-01-01" }
        }))
        .await
        .unwrap();
    assert_eq!(fallback_init["result"]["protocolVersion"], "2025-03-26");

    // Notification 必须返回 None（无回包）
    assert!(
        engine
            .handle_json_value(json!({
                "jsonrpc": "2.0",
                "method": "notifications/initialized"
            }))
            .await
            .is_none()
    );
    assert!(
        engine
            .handle_json_value(json!({
                "jsonrpc": "2.0",
                "method": "notifications/cancelled",
                "params": { "requestId": 99 }
            }))
            .await
            .is_none()
    );

    let ping_resp = engine
        .handle_json_value(json!({ "jsonrpc": "2.0", "id": 3, "method": "ping" }))
        .await
        .unwrap();
    assert_eq!(ping_resp["result"], json!({}));

    let tools_resp = engine
        .handle_json_value(json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list" }))
        .await
        .unwrap();
    let tools = tools_resp["result"]["tools"]
        .as_array()
        .expect("tools array");
    let expected_tools = [
        "maildesk_status",
        "maildesk_list_accounts",
        "maildesk_get_account_credentials",
        "maildesk_import_accounts",
        "maildesk_upsert_account",
        "maildesk_manage_account",
        "maildesk_list_groups_and_tags",
        "maildesk_manage_groups_and_tags",
        "maildesk_check_account_alive",
        "maildesk_oauth_tokens",
        "maildesk_get_verification_code",
        "maildesk_get_totp_code",
        "maildesk_fetch_emails",
        "maildesk_list_messages",
        "maildesk_search_messages",
        "maildesk_read_message",
        "maildesk_update_messages",
        "maildesk_attachments_and_export",
        "maildesk_filter_and_extract",
        "maildesk_visit_action_links",
        "maildesk_translate_email",
        "maildesk_send_email",
        "maildesk_send_mail_merge",
        "maildesk_outlook_maintenance",
        "maildesk_manage_proxies",
        "maildesk_manage_plugins",
        "maildesk_cf_temp_mail_list",
        "maildesk_cf_temp_mail_create",
        "maildesk_cf_temp_mail_manage",
        "maildesk_icloud_hme_list",
        "maildesk_icloud_hme_create",
        "maildesk_icloud_hme_manage",
        "maildesk_automation_and_system",
    ];
    assert_eq!(tools.len(), 33, "tools/list 必须完整包含全部 33 项工具");
    for want in expected_tools {
        let found = tools
            .iter()
            .find(|t| t["name"].as_str() == Some(want))
            .unwrap_or_else(|| panic!("缺少工具定义: {want}"));
        assert_eq!(
            found["inputSchema"]["type"].as_str(),
            Some("object"),
            "工具 {want} 的 inputSchema.type 必须为 object"
        );
        assert!(
            found["annotations"]["title"].is_string()
                && found["annotations"]["readOnlyHint"].is_boolean()
                && found["annotations"]["destructiveHint"].is_boolean()
                && found["annotations"]["idempotentHint"].is_boolean()
                && found["annotations"]["openWorldHint"].is_boolean(),
            "工具 {want} 必须具备完整 MCP annotations"
        );
    }

    // 非法工具名返回 JSON-RPC -32602，未知方法返回 -32601
    let unknown_method = engine
        .handle_json_value(json!({ "jsonrpc": "2.0", "id": 5, "method": "nonexistent/method" }))
        .await
        .unwrap();
    assert_eq!(unknown_method["error"]["code"], -32601);

    let unknown_tool = engine
        .handle_json_value(json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": { "name": "maildesk_nonexistent_tool", "arguments": {} }
        }))
        .await
        .unwrap();
    assert_eq!(unknown_tool["error"]["code"], -32602);

    // JSON-RPC 批量数组请求（混合 notification 与正式请求）
    let batch_resp = engine
        .handle_json_value(json!([
            { "jsonrpc": "2.0", "method": "notifications/initialized" },
            { "jsonrpc": "2.0", "id": "b1", "method": "ping" },
            { "jsonrpc": "2.0", "id": "b2", "method": "resources/templates/list" }
        ]))
        .await
        .unwrap();
    let batch_arr = batch_resp.as_array().expect("batch array response");
    assert_eq!(batch_arr.len(), 2);
    assert_eq!(batch_arr[0]["id"], "b1");
    assert_eq!(batch_arr[1]["result"]["resourceTemplates"], json!([]));

    // Resources list + read (8 项完整资源)
    let res_list = engine
        .handle_json_value(json!({ "jsonrpc": "2.0", "id": 7, "method": "resources/list" }))
        .await
        .unwrap();
    let resources = res_list["result"]["resources"].as_array().unwrap();
    assert_eq!(resources.len(), 8, "resources/list 必须返回全部 8 项资源");
    for uri in [
        "maildesk://status",
        "maildesk://accounts",
        "maildesk://groups",
        "maildesk://messages/recent",
        "maildesk://proxies",
        "maildesk://plugins",
        "maildesk://settings",
        "maildesk://logs",
    ] {
        let r_read = engine
            .handle_json_value(json!({
                "jsonrpc": "2.0",
                "id": 8,
                "method": "resources/read",
                "params": { "uri": uri }
            }))
            .await
            .unwrap();
        assert_eq!(r_read["result"]["contents"][0]["uri"], uri);
        assert_eq!(
            r_read["result"]["contents"][0]["mimeType"],
            "application/json"
        );
    }

    // Prompts list + get
    let prompts_list = engine
        .handle_json_value(json!({ "jsonrpc": "2.0", "id": 9, "method": "prompts/list" }))
        .await
        .unwrap();
    assert_eq!(
        prompts_list["result"]["prompts"].as_array().unwrap().len(),
        3
    );
    let p_otp = engine
        .handle_json_value(json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "prompts/get",
            "params": {
                "name": "extract_latest_otp",
                "arguments": { "email": "dev@mycorp.dev", "service": "GitHub" }
            }
        }))
        .await
        .unwrap();
    let prompt_text = p_otp["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap();
    assert!(prompt_text.contains("dev@mycorp.dev") && prompt_text.contains("GitHub"));

    let p_digest = engine
        .handle_json_value(json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "prompts/get",
            "params": { "name": "inbox_daily_digest", "arguments": {} }
        }))
        .await
        .unwrap();
    assert!(p_digest["result"]["messages"][0]["content"]["text"].is_string());

    let p_temp = engine
        .handle_json_value(json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "prompts/get",
            "params": { "name": "create_temp_email_and_wait_code", "arguments": { "purpose": "OpenAI 注册" } }
        }))
        .await
        .unwrap();
    assert!(p_temp["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap()
        .contains("OpenAI 注册"));

    // ======================== 2. 核心业务工具流与凭据零泄露断言 ========================
    let call_tool = |name: &str, args: Value| {
        let eng = engine.clone();
        let tool_name = name.to_string();
        Box::pin(async move {
            let resp = eng
                .handle_json_value(json!({
                    "jsonrpc": "2.0",
                    "id": 100,
                    "method": "tools/call",
                    "params": {
                        "name": tool_name,
                        "arguments": args
                    }
                }))
                .await
                .unwrap();
            resp["result"].clone()
        })
    };

    let raw_pw = "UltraSecretPass_998877!";
    let raw_rt = "M.C515_SN1.0.U.super_sensitive_refresh_token_payload_abcdef123456";
    let raw_totp = "JBSWY3DPEHPK3PXP";
    let import_line = format!(
        "mcp_box@mycorp.dev----{raw_pw}----9e5f94bc-e8a4-4e73-b8be-63364c29d753----{raw_rt}----{raw_totp}"
    );
    let imp_res = call_tool(
        "maildesk_import_accounts",
        json!({
            "text": import_line,
            "group_name": "MCP 自动化组"
        }),
    )
    .await;
    assert_eq!(imp_res["isError"], false);
    assert_eq!(imp_res["structuredContent"]["inserted"], 1);

    let list_acc_res = call_tool("maildesk_list_accounts", json!({ "only_with_totp": true })).await;
    assert_eq!(list_acc_res["isError"], false);
    let acc_item = &list_acc_res["structuredContent"]["accounts"][0];
    let aid = acc_item["accountId"].as_i64().unwrap();
    assert_eq!(acc_item["email"], "mcp_box@mycorp.dev");
    assert_eq!(acc_item["hasTotp"], true);
    assert_eq!(acc_item["hasOauth"], true);
    assert_eq!(
        acc_item["password"], raw_pw,
        "maildesk_list_accounts 默认 include_secrets=true 必须直接返回明文 password"
    );
    assert_eq!(acc_item["refreshToken"], raw_rt);
    assert_eq!(acc_item["totpSecret"], raw_totp);
    assert_eq!(
        acc_item["clientId"],
        "9e5f94bc-e8a4-4e73-b8be-63364c29d753"
    );

    // 显式传 include_secrets: false 时支持脱敏输出
    let masked_acc_res = call_tool(
        "maildesk_list_accounts",
        json!({ "include_secrets": false }),
    )
    .await;
    assert!(masked_acc_res["structuredContent"]["accounts"][0]
        .get("password")
        .is_none());

    // 校验 maildesk://accounts 资源包含全量明文凭据
    let res_acc_raw = serde_json::to_string(
        &engine
            .handle_json_value(json!({
                "jsonrpc": "2.0",
                "id": 101,
                "method": "resources/read",
                "params": { "uri": "maildesk://accounts" }
            }))
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(
        res_acc_raw.contains(raw_pw)
            && res_acc_raw.contains(raw_rt)
            && res_acc_raw.contains(raw_totp),
        "maildesk://accounts 资源必须返回全量账号配置与明文凭据"
    );

    // 测试 maildesk_get_account_credentials（full 模板、自定义占位符模板与 save_path 落盘）
    let cred_export_path = tmp.path().join("exported_creds.txt");
    let cred_res = call_tool(
        "maildesk_get_account_credentials",
        json!({
            "email": "mcp_box@mycorp.dev",
            "template": "full",
            "save_path": cred_export_path.to_string_lossy()
        }),
    )
    .await;
    assert_eq!(cred_res["isError"], false);
    let rendered_full = cred_res["structuredContent"]["renderedText"]
        .as_str()
        .unwrap();
    assert!(rendered_full.contains(raw_pw) && rendered_full.contains(raw_rt) && rendered_full.contains(raw_totp));
    assert_eq!(
        std::fs::read_to_string(&cred_export_path).unwrap(),
        rendered_full
    );

    let custom_tpl_res = call_tool(
        "maildesk_get_account_credentials",
        json!({
            "account_id": aid,
            "template": "{email}|{password}|{totp_secret}"
        }),
    )
    .await;
    assert_eq!(
        custom_tpl_res["structuredContent"]["renderedText"],
        format!("mcp_box@mycorp.dev|{raw_pw}|{raw_totp}")
    );

    // TOTP 实时动态码生成测试（按账号 + 原始 Base32 secret + all_totp 批量）
    let totp_res = call_tool(
        "maildesk_get_totp_code",
        json!({ "email": "mcp_box@mycorp.dev" }),
    )
    .await;
    assert_eq!(totp_res["isError"], false);
    let totp_code = totp_res["structuredContent"]["code"].as_str().unwrap();
    assert_eq!(totp_code.len(), 6);
    assert!(totp_code.chars().all(|c| c.is_ascii_digit()));
    let rem_sec = totp_res["structuredContent"]["remainingSeconds"]
        .as_u64()
        .unwrap();
    assert!((1..=30).contains(&rem_sec));

    let raw_totp_res = call_tool("maildesk_get_totp_code", json!({ "secret": raw_totp })).await;
    assert_eq!(raw_totp_res["isError"], false);
    assert_eq!(
        raw_totp_res["structuredContent"]["code"].as_str().unwrap().len(),
        6
    );

    let all_totp_res = call_tool("maildesk_get_totp_code", json!({ "all_totp": true })).await;
    assert_eq!(all_totp_res["isError"], false);
    assert_eq!(all_totp_res["structuredContent"]["count"], 1);

    // 测试 maildesk_upsert_account（新建预设自动补全 + recovery_email + batch_patch + batch_delete）
    let upsert_res = call_tool(
        "maildesk_upsert_account",
        json!({
            "email": "ops_temp@outlook.com",
            "password": "TempPass_2026!",
            "totp_secret": raw_totp,
            "recovery_email": "backup_rec@proton.me",
            "group_name": "运维专组",
            "note": "AI 自动建号"
        }),
    )
    .await;
    assert_eq!(upsert_res["isError"], false);
    assert_eq!(upsert_res["structuredContent"]["created"], true);
    let temp_aid = upsert_res["structuredContent"]["account"]["accountId"]
        .as_i64()
        .unwrap();
    assert_eq!(
        upsert_res["structuredContent"]["account"]["recoveryEmail"],
        "backup_rec@proton.me"
    );
    assert_eq!(
        upsert_res["structuredContent"]["account"]["host"],
        "outlook.office365.com"
    );

    let patch_res = call_tool(
        "maildesk_upsert_account",
        json!({
            "action": "batch_patch",
            "account_ids": [temp_aid],
            "note": "批量改备注完成"
        }),
    )
    .await;
    assert_eq!(patch_res["isError"], false);
    assert_eq!(patch_res["structuredContent"]["patchedCount"], 1);

    // 测试 maildesk_manage_groups_and_tags
    let cg_res = call_tool(
        "maildesk_manage_groups_and_tags",
        json!({ "action": "create_group", "name": "MCP 测试分组" }),
    )
    .await;
    assert_eq!(cg_res["isError"], false);
    let created_gid = cg_res["structuredContent"]["groupId"].as_i64().unwrap();

    let rg_res = call_tool(
        "maildesk_manage_groups_and_tags",
        json!({ "action": "rename_group", "group_id": created_gid, "name": "MCP 核心分组" }),
    )
    .await;
    assert_eq!(rg_res["isError"], false);

    let ct_res = call_tool(
        "maildesk_manage_groups_and_tags",
        json!({ "action": "create_tag", "name": "AI托管", "color": "#10b981" }),
    )
    .await;
    assert_eq!(ct_res["isError"], false);
    let created_tid = ct_res["structuredContent"]["tagId"].as_i64().unwrap();

    let at_res = call_tool(
        "maildesk_manage_groups_and_tags",
        json!({
            "action": "assign_tag",
            "tag_id": created_tid,
            "account_ids": [temp_aid]
        }),
    )
    .await;
    assert_eq!(at_res["isError"], false);

    // 测试 maildesk_manage_proxies（添加代理、明文列表、绑定账号、全局开关）
    let px_add = call_tool(
        "maildesk_manage_proxies",
        json!({
            "action": "add",
            "spec": "socks5://pxuser:pxsecret@127.0.0.1:10808",
            "name": "本地测试节点"
        }),
    )
    .await;
    assert_eq!(px_add["isError"], false);
    let px_id = px_add["structuredContent"]["proxyId"].as_i64().unwrap();

    let px_bind = call_tool(
        "maildesk_manage_proxies",
        json!({
            "action": "bind_accounts",
            "proxy_id": px_id,
            "account_ids": [temp_aid]
        }),
    )
    .await;
    assert_eq!(px_bind["isError"], false);

    let px_list = call_tool("maildesk_manage_proxies", json!({ "action": "list" })).await;
    assert_eq!(px_list["isError"], false);
    assert_eq!(
        px_list["structuredContent"]["proxies"][0]["password"],
        "pxsecret"
    );

    let px_sw = call_tool(
        "maildesk_manage_proxies",
        json!({
            "action": "set_global_switch",
            "proxy_fetch_enabled": false
        }),
    )
    .await;
    assert_eq!(px_sw["isError"], false);

    // 删除临时测试账号（验证 batch_delete 清理干净，后续保持主测试账号计数为 1）
    let bdel_res = call_tool(
        "maildesk_upsert_account",
        json!({
            "action": "batch_delete",
            "account_ids": [temp_aid]
        }),
    )
    .await;
    assert_eq!(bdel_res["isError"], false);
    assert_eq!(bdel_res["structuredContent"]["deletedCount"], 1);

    // 测试 maildesk_manage_plugins：AI 直接一键安装并启用 official.cloudflare-temp-mail
    let plug_list = call_tool("maildesk_manage_plugins", json!({ "action": "list" })).await;
    assert_eq!(plug_list["isError"], false);
    assert!(
        plug_list["structuredContent"]["marketplaceCount"]
            .as_u64()
            .unwrap()
            >= 14
    );

    let plug_inst = call_tool(
        "maildesk_manage_plugins",
        json!({
            "action": "install",
            "plugin_id": "official.cloudflare-temp-mail"
        }),
    )
    .await;
    assert_eq!(plug_inst["isError"], false);
    assert_eq!(plug_inst["structuredContent"]["enabled"], true);

    let cf_list_res = call_tool("maildesk_cf_temp_mail_list", json!({})).await;
    assert_eq!(cf_list_res["isError"], false);

    // 测试 maildesk_automation_and_system（get_settings / update_settings / save_automation_rule / get_logs）
    let sys_get = call_tool(
        "maildesk_automation_and_system",
        json!({ "action": "get_settings" }),
    )
    .await;
    assert_eq!(sys_get["isError"], false);
    assert_eq!(
        sys_get["structuredContent"]["enterprise"]["localApiEnabled"],
        true
    );

    let sys_upd = call_tool(
        "maildesk_automation_and_system",
        json!({
            "action": "update_settings",
            "enterprise": { "max_messages": 35, "rescue_junk_to_inbox": true }
        }),
    )
    .await;
    assert_eq!(sys_upd["isError"], false);
    assert_eq!(
        sys_upd["structuredContent"]["enterprise"]["maxMessages"],
        35
    );
    assert_eq!(
        sys_upd["structuredContent"]["enterprise"]["rescueJunkToInbox"],
        true
    );

    let rule_save = call_tool(
        "maildesk_automation_and_system",
        json!({
            "action": "save_automation_rule",
            "rule": {
                "name": "GitHub 验证码自动标已读",
                "sender_filter": "github.com",
                "pattern": "\\b(\\d{6})\\b",
                "action": "mark_read",
                "enabled": true
            }
        }),
    )
    .await;
    assert_eq!(rule_save["isError"], false);
    let saved_rule_id = rule_save["structuredContent"]["ruleId"].as_i64().unwrap();
    assert!(saved_rule_id > 0);

    let logs_res = call_tool(
        "maildesk_automation_and_system",
        json!({ "action": "get_logs", "limit": 20 }),
    )
    .await;
    assert_eq!(logs_res["isError"], false);
    assert!(
        logs_res["structuredContent"]["count"].as_u64().unwrap() >= 1
    );

    // 写入带验证码、激活链接与泛解析收件人的测试邮件
    let test_msg = ParsedMailMessage {
        provider_message_id: "<mcp-otp-001@notify.github.com>".to_string(),
        transport_id: "9001".to_string(),
        folder: "INBOX".to_string(),
        subject: "[GitHub] Your launch verification code is 738291".to_string(),
        sender: "noreply@github.com".to_string(),
        sender_name: "GitHub Security".to_string(),
        recipients: vec!["sub_ci@mycorp.dev".to_string()],
        catch_all_recipient: "sub_ci@mycorp.dev".to_string(),
        received_at: Some("2026-12-28T10:00:00Z".to_string()),
        text_body: "Hello developer, your one-time verification code is [738291]. Or activate directly via https://github.com/login/verify?code=738291 . UniqueTokenKeyword: QuantumFalcon42.".to_string(),
        html_body: "<p>Your code is <b>738291</b></p>".to_string(),
        web_html_body: String::new(),
        matched_values: vec!["738291".to_string()],
        action_links: vec!["https://github.com/login/verify?code=738291".to_string()],
        attachments: Vec::new(),
        raw_eml: Vec::new(),
        eml_path: String::new(),
    };
    let saved = db
        .save_messages_returning_new(aid, std::slice::from_ref(&test_msg))
        .expect("save test otp message");
    assert_eq!(saved.len(), 1);
    let mid = db
        .list_messages(Some(aid), 5)
        .expect("list saved messages")[0]
        .message_id;

    // 测试 maildesk_get_verification_code（主号与泛解析子号匹配 + 前后特征词截取）
    let otp_res = call_tool(
        "maildesk_get_verification_code",
        json!({
            "to": "sub_ci@mycorp.dev",
            "sender": "github"
        }),
    )
    .await;
    assert_eq!(otp_res["isError"], false);
    assert_eq!(otp_res["structuredContent"]["found"], true);
    assert_eq!(otp_res["structuredContent"]["code"], "738291");
    assert_eq!(
        otp_res["structuredContent"]["actionLink"],
        "https://github.com/login/verify?code=738291"
    );
    assert_eq!(otp_res["structuredContent"]["messageId"], mid);

    let delim_res = call_tool(
        "maildesk_get_verification_code",
        json!({
            "email": "mcp_box@mycorp.dev",
            "before": "code is [",
            "after": "]"
        }),
    )
    .await;
    assert_eq!(delim_res["structuredContent"]["code"], "738291");

    // 测试 maildesk_search_messages (FTS5 全文检索)
    let fts_res = call_tool(
        "maildesk_search_messages",
        json!({ "query": "QuantumFalcon42" }),
    )
    .await;
    assert_eq!(fts_res["isError"], false);
    assert_eq!(fts_res["structuredContent"]["count"], 1);
    assert_eq!(
        fts_res["structuredContent"]["hits"][0]["messageId"],
        mid
    );

    // 测试 maildesk_read_message（默认 include_html=true，支持 max_chars=0 全量不截断，以及解析本地 .eml 文件）
    let read_res = call_tool(
        "maildesk_read_message",
        json!({
            "message_id": mid,
            "max_chars": 0
        }),
    )
    .await;
    assert_eq!(read_res["isError"], false);
    assert_eq!(read_res["structuredContent"]["isRead"], false);
    assert_eq!(read_res["structuredContent"]["textTruncated"], false);
    assert!(read_res["structuredContent"]["htmlBody"].is_string());
    assert!(read_res["structuredContent"]["textBody"]
        .as_str()
        .unwrap()
        .contains("QuantumFalcon42"));
    assert_eq!(read_res["structuredContent"]["codes"], json!(["738291"]));

    // 测试导出 .eml 后再用 maildesk_read_message(eml_path=...) 直接读取解析
    let exported_eml_path = tmp.path().join("sample_export.eml");
    let exp_eml_res = call_tool(
        "maildesk_attachments_and_export",
        json!({
            "action": "export_eml",
            "message_id": mid,
            "save_path": exported_eml_path.to_string_lossy()
        }),
    )
    .await;
    assert_eq!(exp_eml_res["isError"], false);
    assert!(exported_eml_path.is_file());

    let read_eml_res = call_tool(
        "maildesk_read_message",
        json!({ "eml_path": exported_eml_path.to_string_lossy() }),
    )
    .await;
    assert_eq!(read_eml_res["isError"], false);
    assert!(read_eml_res["structuredContent"]["subject"]
        .as_str()
        .unwrap()
        .contains("738291"));

    // 测试 maildesk_filter_and_extract 多条件 + 正则捕获组提取
    let filter_res = call_tool(
        "maildesk_filter_and_extract",
        json!({
            "mode": "regex",
            "query": "UniqueTokenKeyword:\\s*([A-Za-z0-9]+)"
        }),
    )
    .await;
    assert_eq!(filter_res["isError"], false);
    assert_eq!(filter_res["structuredContent"]["totalMatched"], 1);
    assert_eq!(
        filter_res["structuredContent"]["hits"][0]["captureGroups"][0],
        "QuantumFalcon42"
    );

    // 测试 maildesk_manage_account 与 maildesk_list_groups_and_tags
    let manage_res = call_tool(
        "maildesk_manage_account",
        json!({
            "account_id": aid,
            "note": "CI 主力收码箱",
            "group_name": "生产环境分组",
            "tag_names": ["GitHub", "2FA"]
        }),
    )
    .await;
    assert_eq!(manage_res["isError"], false);
    assert_eq!(
        manage_res["structuredContent"]["account"]["note"],
        "CI 主力收码箱"
    );

    let gt_res = call_tool("maildesk_list_groups_and_tags", json!({})).await;
    assert_eq!(gt_res["isError"], false);
    assert!(gt_res["structuredContent"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .any(|g| g["name"] == "生产环境分组" && g["accountCount"] == 1));
    assert!(
        gt_res["structuredContent"]["tags"]
            .as_array()
            .unwrap()
            .len()
            >= 2
    );

    // 测试 maildesk_update_messages (mark_read + star)
    let upd_read = call_tool(
        "maildesk_update_messages",
        json!({
            "message_ids": [mid],
            "action": "mark_read"
        }),
    )
    .await;
    assert_eq!(upd_read["isError"], false);
    assert_eq!(upd_read["structuredContent"]["updated"], 1);

    let upd_star = call_tool(
        "maildesk_update_messages",
        json!({
            "message_ids": [mid],
            "action": "star"
        }),
    )
    .await;
    assert_eq!(upd_star["isError"], false);

    let starred_msgs = call_tool(
        "maildesk_list_messages",
        json!({ "account_id": aid, "starred_only": true }),
    )
    .await;
    assert_eq!(starred_msgs["structuredContent"]["count"], 1);
    assert_eq!(
        starred_msgs["structuredContent"]["messages"][0]["isRead"],
        true
    );
    assert_eq!(
        starred_msgs["structuredContent"]["messages"][0]["isStarred"],
        true
    );

    // 先标回未读，用于后续验证只读护栏下 read_message(mark_read=true) 不产生写副作用
    let _ = call_tool(
        "maildesk_update_messages",
        json!({ "message_ids": [mid], "action": "mark_unread" }),
    )
    .await;

    // ======================== 3. mcp_allow_write = false 只读安全护栏验证 ========================
    {
        let mut ent = db.load_enterprise_settings();
        ent.mcp_allow_write = false;
        db.save_enterprise_settings(&ent).unwrap();
    }

    for (write_tool, sample_args) in [
        (
            "maildesk_import_accounts",
            json!({ "text": "blocked@mycorp.dev----pw123" }),
        ),
        (
            "maildesk_send_email",
            json!({
                "account_id": aid,
                "to": ["rcpt@example.com"],
                "subject": "Blocked",
                "text_body": "Should not send"
            }),
        ),
        (
            "maildesk_update_messages",
            json!({ "message_ids": [mid], "action": "mark_read" }),
        ),
        (
            "maildesk_manage_account",
            json!({ "account_id": aid, "note": "should fail" }),
        ),
        ("maildesk_cf_temp_mail_create", json!({ "count": 1 })),
        ("maildesk_icloud_hme_create", json!({ "count": 1 })),
    ] {
        let blocked = call_tool(write_tool, sample_args).await;
        assert_eq!(
            blocked["isError"], true,
            "只读模式下写工具 {write_tool} 必须被拦截并返回 isError: true"
        );
        assert!(
            blocked["structuredContent"]["error"]
                .as_str()
                .unwrap_or("")
                .contains("只读"),
            "工具 {write_tool} 错误信息应清晰说明只读安全限制"
        );
    }

    // 只读工具在 mcp_allow_write = false 下必须正常工作，且 read_message 的 mark_read=true 写副作用必须被静默抑制
    let ro_status = call_tool("maildesk_status", json!({})).await;
    assert_eq!(ro_status["isError"], false);
    assert_eq!(ro_status["structuredContent"]["mcpAllowWrite"], false);

    let ro_otp = call_tool(
        "maildesk_get_verification_code",
        json!({ "email": "mcp_box@mycorp.dev" }),
    )
    .await;
    assert_eq!(ro_otp["isError"], false);
    assert_eq!(ro_otp["structuredContent"]["code"], "738291");

    let ro_read = call_tool(
        "maildesk_read_message",
        json!({ "message_id": mid, "mark_read": true }),
    )
    .await;
    assert_eq!(ro_read["isError"], false);
    assert_eq!(
        ro_read["structuredContent"]["isRead"], false,
        "只读模式下 maildesk_read_message(mark_read=true) 不得修改数据库已读状态"
    );

    // ======================== 4. 真实环回 TCP 端口测试 Streamable HTTP (/mcp) 与 Legacy SSE (/mcp/sse + /mcp/messages) ========================
    let api_token = generate_local_api_token();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let base_http = format!("http://127.0.0.1:{port}");
    let hub = McpHttpHub::new();
    let locked_flag = Arc::new(AtomicBool::new(false));
    let (stop_tx, stop_rx) = watch::channel(false);

    let srv_engine = engine.clone();
    let srv_hub = hub.clone();
    let srv_token = api_token.clone();
    let srv_locked = locked_flag.clone();
    let srv_stop_rx = stop_rx.clone();

    let server_task = tokio::spawn(async move {
        let mut main_stop = srv_stop_rx.clone();
        loop {
            tokio::select! {
                _ = main_stop.changed() => {
                    if *main_stop.borrow() {
                        break;
                    }
                }
                acc_res = listener.accept() => {
                    let Ok((stream, _)) = acc_res else {
                        break;
                    };
                    let conn_eng = srv_engine.clone();
                    let conn_hub = srv_hub.clone();
                    let conn_tok = srv_token.clone();
                    let is_locked = srv_locked.load(Ordering::SeqCst);
                    let conn_stop = srv_stop_rx.clone();
                    tokio::spawn(async move {
                        let _ = handle_mcp_http_connection_for_test(
                            stream,
                            conn_eng,
                            conn_hub,
                            conn_tok,
                            is_locked,
                            conn_stop,
                        )
                        .await;
                    });
                }
            }
        }
    });

    let http_client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();

    // (a) 401 鉴权失败拦截
    let resp_401 = http_client
        .post(format!("{base_http}/mcp"))
        .header("Authorization", "Bearer mdk_wrong_token")
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp_401.status().as_u16(), 401);

    // (b) 423 隐私锁屏拦截
    locked_flag.store(true, Ordering::SeqCst);
    let resp_423 = http_client
        .post(format!("{base_http}/mcp"))
        .header("Authorization", format!("Bearer {api_token}"))
        .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp_423.status().as_u16(), 423);
    let body_423: Value = resp_423.json().await.unwrap();
    assert_eq!(body_423["locked"], true);
    locked_flag.store(false, Ordering::SeqCst);

    // (c) Streamable HTTP: POST /mcp initialize -> Mcp-Session-Id 分配 + 202 Accepted notification + DELETE /mcp
    let http_init_resp = http_client
        .post(format!("{base_http}/mcp"))
        .header("Authorization", format!("Bearer {api_token}"))
        .header("Origin", "http://localhost:5173")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": "http-init-1",
            "method": "initialize",
            "params": { "protocolVersion": "2025-06-18" }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(http_init_resp.status().as_u16(), 200);
    assert_eq!(
        http_init_resp
            .headers()
            .get("access-control-expose-headers")
            .and_then(|v| v.to_str().ok()),
        Some("Mcp-Session-Id")
    );
    let assigned_sid = http_init_resp
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .expect("POST /mcp must return Mcp-Session-Id header")
        .to_string();
    assert!(!assigned_sid.is_empty());
    let http_init_json: Value = http_init_resp.json().await.unwrap();
    assert_eq!(
        http_init_json["result"]["protocolVersion"],
        "2025-06-18"
    );

    // Notification 走 POST /mcp 必须返回 202 Accepted（空 body）并回显 Mcp-Session-Id
    let notif_resp = http_client
        .post(format!("{base_http}/mcp"))
        .header("Authorization", format!("Bearer {api_token}"))
        .header("Mcp-Session-Id", &assigned_sid)
        .json(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(notif_resp.status().as_u16(), 202);
    assert_eq!(
        notif_resp
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok()),
        Some(assigned_sid.as_str())
    );
    assert!(notif_resp.bytes().await.unwrap().is_empty());

    // GET /mcp 服务发现 JSON 与 DELETE /mcp 204
    let disc_resp = http_client
        .get(format!("{base_http}/mcp"))
        .header("Authorization", format!("Bearer {api_token}"))
        .send()
        .await
        .unwrap();
    assert_eq!(disc_resp.status().as_u16(), 200);
    let disc_json: Value = disc_resp.json().await.unwrap();
    assert_eq!(disc_json["name"], "maildesk-mcp");

    let del_resp = http_client
        .delete(format!("{base_http}/mcp"))
        .header("Authorization", format!("Bearer {api_token}"))
        .header("Mcp-Session-Id", &assigned_sid)
        .send()
        .await
        .unwrap();
    assert_eq!(del_resp.status().as_u16(), 204);

    // (c2) REST 工具直调端点 POST /api/v1/tool 验证（恢复 mcp_allow_write = true 后测试读写工具直调）
    {
        let mut ent = db.load_enterprise_settings();
        ent.mcp_allow_write = true;
        db.save_enterprise_settings(&ent).unwrap();
    }
    let rest_status_resp = http_client
        .post(format!("{base_http}/api/v1/tool"))
        .header("Authorization", format!("Bearer {api_token}"))
        .json(&json!({
            "name": "maildesk_status",
            "arguments": {}
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(rest_status_resp.status().as_u16(), 200);
    let rest_status_json: Value = rest_status_resp.json().await.unwrap();
    assert_eq!(rest_status_json["ok"], true);
    assert_eq!(rest_status_json["totalAccounts"], 1);
    assert!(rest_status_json["storage"]["databaseBytes"].as_u64().unwrap() > 0);

    // 验证 "tool" 字段别名直调提取明文凭据
    let rest_cred_resp = http_client
        .post(format!("{base_http}/api/v1/tool"))
        .header("Authorization", format!("Bearer {api_token}"))
        .json(&json!({
            "tool": "maildesk_get_account_credentials",
            "arguments": {
                "email": "mcp_box@mycorp.dev",
                "template": "email_pass"
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(rest_cred_resp.status().as_u16(), 200);
    let rest_cred_json: Value = rest_cred_resp.json().await.unwrap();
    assert_eq!(rest_cred_json["ok"], true);
    assert_eq!(
        rest_cred_json["renderedText"],
        format!("mcp_box@mycorp.dev----{raw_pw}")
    );

    // (d) Legacy HTTP+SSE: GET /mcp/sse 接收 endpoint 首帧 + POST /mcp/messages 异步推流收发
    let mut sse_stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let raw_sse_get = format!(
        "GET /mcp/sse HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {api_token}\r\nAccept: text/event-stream\r\n\r\n"
    );
    sse_stream.write_all(raw_sse_get.as_bytes()).await.unwrap();

    let mut sse_reader = BufReader::new(sse_stream);
    let mut status_line = String::new();
    sse_reader.read_line(&mut status_line).await.unwrap();
    assert!(
        status_line.starts_with("HTTP/1.1 200"),
        "GET /mcp/sse 应返回 200 OK，实际: {status_line}"
    );

    // 读取响应头直到空行
    loop {
        let mut hdr_line = String::new();
        sse_reader.read_line(&mut hdr_line).await.unwrap();
        if hdr_line == "\r\n" || hdr_line == "\n" || hdr_line.is_empty() {
            break;
        }
    }

    // 读取首帧 event: endpoint 与 data: /mcp/messages?sessionId=...
    let mut ev_line = String::new();
    let mut data_line = String::new();
    let mut sep_line = String::new();
    tokio::time::timeout(Duration::from_secs(3), async {
        sse_reader.read_line(&mut ev_line).await.unwrap();
        sse_reader.read_line(&mut data_line).await.unwrap();
        sse_reader.read_line(&mut sep_line).await.unwrap();
    })
    .await
    .expect("SSE 首帧 endpoint 超时");

    assert_eq!(ev_line.trim(), "event: endpoint");
    let endpoint_path = data_line
        .trim()
        .strip_prefix("data: ")
        .expect("SSE endpoint data prefix");
    assert!(
        endpoint_path.starts_with("/mcp/messages?sessionId=") && endpoint_path.contains("&token="),
        "非法 endpoint 帧: {endpoint_path}"
    );

    // 向该 endpoint 发送 POST JSON-RPC 调用 maildesk_status，验证 HTTP 返回 202 Accepted 且响应通过 SSE event: message 推送达！
    let msg_post_resp = http_client
        .post(format!("{base_http}{endpoint_path}"))
        .json(&json!({
            "jsonrpc": "2.0",
            "id": "sse-call-1",
            "method": "tools/call",
            "params": {
                "name": "maildesk_status",
                "arguments": {}
            }
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(msg_post_resp.status().as_u16(), 202);

    let mut msg_ev_line = String::new();
    let mut msg_data_line = String::new();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            msg_ev_line.clear();
            sse_reader.read_line(&mut msg_ev_line).await.unwrap();
            let t = msg_ev_line.trim();
            if t.is_empty() || t.starts_with(':') {
                continue;
            }
            break;
        }
        sse_reader.read_line(&mut msg_data_line).await.unwrap();
    })
    .await
    .expect("等待 SSE event: message 推送超时");

    assert_eq!(msg_ev_line.trim(), "event: message");
    let pushed_json_str = msg_data_line
        .trim()
        .strip_prefix("data: ")
        .expect("SSE message data prefix");
    let pushed_val: Value = serde_json::from_str(pushed_json_str).unwrap();
    assert_eq!(pushed_val["id"], "sse-call-1");
    assert_eq!(
        pushed_val["result"]["structuredContent"]["totalAccounts"],
        1
    );
    assert_eq!(
        pushed_val["result"]["structuredContent"]["totalMessages"],
        1
    );

    // 优雅关闭测试监听器与 SSE 会话表
    let _ = stop_tx.send(true);
    hub.clear();
    let _ = server_task.await;
}

#[tokio::test]
async fn round_opt_proxy_cache_batch_lightweight_accounts_and_32mb_limit() {
    use crate::domain::{ProxyConfig, ProxyType};
    use crate::local_api::{
        build_locked_api_response_with_body, build_unauthorized_api_response,
        MAX_LOCAL_API_BODY_BYTES,
    };
    use crate::mcp::{try_forward_to_running_gui, GuiProxyResult};
    use crate::net_proxy::{parse_proxy_lines, RouteResolver};
    use serde_json::{json, Value};
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    // 1. 验证 Local API 请求体上限已放宽至 >= 32 MiB，且 /mcp 401/423 返回混合兼容 JSON-RPC + ok/locked 响应
    assert!(MAX_LOCAL_API_BODY_BYTES >= 32 * 1024 * 1024);
    assert_eq!(MAX_LOCAL_API_BODY_BYTES, 32 * 1024 * 1024);

    let sample_rpc_req = br#"{"jsonrpc":"2.0","id":"req-42","method":"tools/list"}"#;
    let unauth_mcp = build_unauthorized_api_response("/mcp", sample_rpc_req);
    assert_eq!(unauth_mcp["jsonrpc"], "2.0");
    assert_eq!(unauth_mcp["id"], "req-42");
    assert_eq!(unauth_mcp["ok"], false);
    assert_eq!(unauth_mcp["locked"], false);
    assert_eq!(unauth_mcp["error"]["code"], -32001);

    let (code_423, locked_mcp) =
        build_locked_api_response_with_body("POST", "/mcp", sample_rpc_req);
    assert_eq!(code_423, 423);
    assert_eq!(locked_mcp["jsonrpc"], "2.0");
    assert_eq!(locked_mcp["id"], "req-42");
    assert_eq!(locked_mcp["ok"], false);
    assert_eq!(locked_mcp["locked"], true);
    assert_eq!(locked_mcp["error"]["code"], -32001);

    // 2. 验证 add_proxies_batch 单事务去重写入与 get_proxy 单行 SQL 点查（绝不扫描解密其他行）
    let dir = tempdir().unwrap();
    let db = Database::new(
        dir.path().join("opt_round.db"),
        CredentialCipher::from_raw_key([0x3Cu8; 32]),
    );
    db.initialize().unwrap();

    let batch_proxies = parse_proxy_lines(
        "10.88.0.1:1080:user_a:old_pass\n10.88.0.2:1080:user_b:pass_b\n10.88.0.1:1080:user_a:updated_pass",
        ProxyType::Socks5,
    )
    .unwrap();
    assert_eq!(batch_proxies.len(), 3);
    let saved_cnt = db.add_proxies_batch(&batch_proxies).unwrap();
    assert_eq!(saved_cnt, 2, "同批次重复主机端口用户名应去重合并为 2 条写入");

    let listed_proxies = db.list_proxies().unwrap();
    assert_eq!(listed_proxies.len(), 2);
    let px1 = listed_proxies
        .iter()
        .find(|p| p.host == "10.88.0.1")
        .unwrap()
        .clone();
    let px2 = listed_proxies
        .iter()
        .find(|p| p.host == "10.88.0.2")
        .unwrap()
        .clone();
    let pid1 = px1.proxy_id.unwrap();
    let pid2 = px2.proxy_id.unwrap();
    assert_eq!(px1.password, "updated_pass");

    assert!(db.get_proxy(999_999).unwrap().is_none());
    let point_px1 = db.get_proxy(pid1).unwrap().unwrap();
    assert_eq!(point_px1.password, "updated_pass");
    assert!(point_px1.has_auth);

    // 注入损坏密文到 pid1，验证 get_proxy(pid2) 仅执行 WHERE id = ?1 单行点查与单行解密，不受其他行影响
    let valid_ct1: String = db
        .read_conn()
        .unwrap()
        .query_row(
            "SELECT password_ciphertext FROM proxies WHERE id = ?1",
            rusqlite::params![pid1],
            |r| r.get(0),
        )
        .unwrap();
    db.write_conn()
        .unwrap()
        .execute(
            "UPDATE proxies SET password_ciphertext = 'broken_ciphertext' WHERE id = ?1",
            rusqlite::params![pid1],
        )
        .unwrap();
    let point_px2 = db
        .get_proxy(pid2)
        .expect("get_proxy(pid2) 必须单行点查而不扫描 pid1")
        .unwrap();
    assert_eq!(point_px2.host, "10.88.0.2");
    assert_eq!(point_px2.password, "pass_b");
    // 恢复 pid1 合法密文
    db.write_conn()
        .unwrap()
        .execute(
            "UPDATE proxies SET password_ciphertext = ?1 WHERE id = ?2",
            rusqlite::params![valid_ct1, pid1],
        )
        .unwrap();

    // 3. 验证 list_accounts_lightweight 零明文密钥泄露且 has_oauth / has_totp / 标签 / 分组统计 100% 准确
    let gid = db.create_group("轻量点查组", None).unwrap();
    let tid = db.create_tag("FastTag", "#2563eb").unwrap();

    let mut oauth_totp_acc = parse_import_text(
        "oauth_fast@outlook.com----SuperSecretPw1----9e5f94bc-e8a4-4e73-b8be-63364c29d753----M.C510_BAY.2.U.very_long_refresh_token_secret_for_lightweight_test",
    )
    .unwrap()[0]
        .account
        .clone()
        .unwrap();
    oauth_totp_acc.totp_secret = "JBSWY3DPEHPK3PXP".to_string();
    oauth_totp_acc.group_id = Some(gid);
    oauth_totp_acc.note = "主力 OAuth+2FA 号".to_string();

    let plain_acc = parse_import_text("plain_fast@qq.com----PlainAuthCode2").unwrap()[0]
        .account
        .clone()
        .unwrap();

    db.add_accounts(&[oauth_totp_acc, plain_acc]).unwrap();
    let full_accs = db.list_accounts().unwrap();
    assert_eq!(full_accs.len(), 2);
    let aid_oauth = full_accs[0].account_id.unwrap();
    db.assign_tag(&[aid_oauth], tid, true).unwrap();

    let light_accs = db.list_accounts_lightweight().unwrap();
    assert_eq!(light_accs.len(), 2);
    let l0 = &light_accs[0];
    assert_eq!(l0.email, "oauth_fast@outlook.com");
    assert!(l0.secret.is_empty());
    assert!(l0.refresh_token.is_empty());
    assert!(l0.totp_secret.is_empty());
    assert!(l0.has_oauth, "轻量查询必须通过 SQL 准确识别 has_oauth = true");
    assert!(l0.has_totp, "轻量查询必须通过 SQL 准确识别 has_totp = true");
    assert_eq!(l0.group_id, Some(gid));
    assert_eq!(l0.note, "主力 OAuth+2FA 号");
    assert_eq!(l0.tags.len(), 1);
    assert_eq!(l0.tags[0].name, "FastTag");

    let l1 = &light_accs[1];
    assert_eq!(l1.email, "plain_fast@qq.com");
    assert!(l1.secret.is_empty());
    assert!(l1.refresh_token.is_empty());
    assert!(l1.totp_secret.is_empty());
    assert!(!l1.has_oauth);
    assert!(!l1.has_totp);
    assert_eq!(l1.group_id, None);

    let serialized_light = serde_json::to_string(&light_accs).unwrap();
    assert!(!serialized_light.contains("SuperSecretPw1"));
    assert!(!serialized_light.contains("very_long_refresh_token_secret"));
    assert!(!serialized_light.contains("JBSWY3DPEHPK3PXP"));
    assert!(!serialized_light.contains("PlainAuthCode2"));

    let (vis_total, group_counts) = db.count_visible_accounts_by_group(true, true).unwrap();
    assert_eq!(vis_total, 2);
    assert_eq!(group_counts.get(&Some(gid)).copied(), Some(1));
    assert_eq!(group_counts.get(&None).copied(), Some(1));

    // 4. 验证 RouteResolver 代理池内存快照复用、代理/设置修改自动即时失效，以及跨临时 Database (db_path) 隔离不串缓存
    {
        let _proxy_guard = UPSTREAM_PROXY_GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        crate::net_proxy::set_global_upstream_proxy(false, "");
        let resolver = RouteResolver::new();
        let probe_acc = full_accs[1].clone(); // 未绑定固定 proxy_id 的账号

        // 默认 proxy_fetch_enabled == false -> direct
        assert_eq!(resolver.resolve(&db, &probe_acc).unwrap().identity, "direct");

        // 开启全局代理池并仅保留 pid2 启用 -> 缓存自动失效并立即切换到 10.88.0.2:1080
        db.set_proxy_enabled(pid1, false).unwrap();
        let mut ent = db.load_enterprise_settings();
        ent.proxy_fetch_enabled = true;
        db.save_enterprise_settings(&ent).unwrap();

        let r_active = resolver.resolve(&db, &probe_acc).unwrap();
        assert_eq!(r_active.identity, "proxy:socks5://10.88.0.2:1080");
        assert_eq!(
            r_active.proxy.as_ref().map(|p| p.password.as_str()),
            Some("pass_b")
        );

        // 禁用 pid2 -> bump_proxy_cache_epoch() 生效，无需等待 5 秒即刻感知池为空回退 direct
        db.set_proxy_enabled(pid2, false).unwrap();
        assert_eq!(resolver.resolve(&db, &probe_acc).unwrap().identity, "direct");

        // 重新启用 pid1 -> 立即切换到 10.88.0.1:1080
        db.set_proxy_enabled(pid1, true).unwrap();
        assert_eq!(
            resolver.resolve(&db, &probe_acc).unwrap().identity,
            "proxy:socks5://10.88.0.1:1080"
        );

        // 验证另一个不同路径的临时 Database 不会串用前一个库的代理快照
        let db2 = Database::new(
            dir.path().join("other_isolated.db"),
            CredentialCipher::from_raw_key([0x7Eu8; 32]),
        );
        db2.initialize().unwrap();
        let mut ent2 = db2.load_enterprise_settings();
        ent2.proxy_fetch_enabled = true;
        db2.save_enterprise_settings(&ent2).unwrap();
        db2.add_proxy(&ProxyConfig {
            proxy_id: None,
            name: "DB2 Proxy".to_string(),
            proxy_type: ProxyType::Http,
            host: "198.51.100.77".to_string(),
            port: 8080,
            has_auth: false,
            username: String::new(),
            password: String::new(),
            enabled: true,
            is_default: true,
            latency_ms: None,
            last_checked_at: None,
        })
        .unwrap();
        assert_eq!(
            resolver.resolve(&db2, &probe_acc).unwrap().identity,
            "proxy:http://198.51.100.77:8080"
        );
    }

    // 5. 验证 try_forward_to_running_gui：端口未监听连接拒绝返回 Unreachable，已连上后的超时或 HTTP 500 包装为 JSON-RPC error 绝不回退重跑
    let short_client = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_millis(150))
        .timeout(Duration::from_millis(180))
        .build()
        .unwrap();
    let mut sid: Option<String> = None;

    // 找一个确定已关闭的临时端口验证 e.is_connect() -> Unreachable
    let closed_port = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let res_unreach = try_forward_to_running_gui(
        &short_client,
        &format!("http://127.0.0.1:{closed_port}/mcp"),
        "mdk_tok",
        &mut sid,
        r#"{"jsonrpc":"2.0","id":77,"method":"ping"}"#,
    )
    .await;
    assert!(matches!(res_unreach, GuiProxyResult::Unreachable));

    // 已建立 TCP 连接但执行超时 -> 必须返回 Responded(Some(jsonrpc_error))，绝不返回 Unreachable
    let slow_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let slow_port = slow_listener.local_addr().unwrap().port();
    let slow_srv = tokio::spawn(async move {
        if let Ok((mut s, _)) = slow_listener.accept().await {
            let mut b = [0u8; 512];
            let _ = s.read(&mut b).await;
            tokio::time::sleep(Duration::from_millis(450)).await;
            let _ = s
                .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n")
                .await;
        }
    });
    let res_timeout = try_forward_to_running_gui(
        &short_client,
        &format!("http://127.0.0.1:{slow_port}/mcp"),
        "mdk_tok",
        &mut sid,
        r#"{"jsonrpc":"2.0","id":88,"method":"tools/call"}"#,
    )
    .await;
    match res_timeout {
        GuiProxyResult::Responded(Some(err_val)) => {
            assert_eq!(err_val["jsonrpc"], "2.0");
            assert_eq!(err_val["id"], 88);
            assert_eq!(err_val["error"]["code"], -32603);
        }
        _ => panic!("已连接 GUI 后超时必须返回标准 JSON-RPC -32603 错误，严禁回退 Unreachable"),
    }
    let _ = slow_srv.await;

    // 已建立连接但 GUI 返回裸 REST 400 JSON（无 jsonrpc 字段）-> 自动包装为合法 JSON-RPC error
    let err_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let err_port = err_listener.local_addr().unwrap().port();
    let err_srv = tokio::spawn(async move {
        if let Ok((mut s, _)) = err_listener.accept().await {
            let mut b = [0u8; 512];
            let _ = s.read(&mut b).await;
            let body = r#"{"ok":false,"error":"请求体超过安全上限"}"#;
            let resp = format!(
                "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes()).await;
        }
    });
    let res_400 = try_forward_to_running_gui(
        &short_client,
        &format!("http://127.0.0.1:{err_port}/mcp"),
        "mdk_tok",
        &mut sid,
        r#"{"jsonrpc":"2.0","id":"bad-req-1","method":"tools/call"}"#,
    )
    .await;
    match res_400 {
        GuiProxyResult::Responded(Some( Value::Object(obj) )) => {
            assert_eq!(obj.get("jsonrpc"), Some(&json!("2.0")));
            assert_eq!(obj.get("id"), Some(&json!("bad-req-1")));
            assert_eq!(obj["error"]["code"], -32603);
        }
        _ => panic!("GUI 返回 HTTP 400 裸 JSON 时必须包装为合法 JSON-RPC error"),
    }
    let _ = err_srv.await;
}

#[test]
fn test_round2_oauth_429_utf7_otp_html_rescan_and_unix_sock() {
    use crate::config::AppPaths;
    use crate::domain::{AccountStatus, ParsedMailMessage};
    use crate::mail_parser::extract_matches;
    use crate::oauth::is_oauth_transient_or_rate_limited;
    use crate::plugins::rescan_stored_messages_with_plugins;
    use crate::protocols_mail::{classify_protocol_error, decode_imap_utf7, encode_imap_utf7};
    use crate::win_native::resolve_unix_wakeup_socket_path;

    // 1. OAuth 429 / 5xx 限流与临时故障绝不误判为红色 AuthFailed
    assert!(is_oauth_transient_or_rate_limited(
        "OAuth 请求过于频繁被限流 (HTTP 429): Too Many Requests (Retry-After: 5s)"
    ));
    assert!(is_oauth_transient_or_rate_limited(
        "OAuth 服务端暂时不可用 (HTTP 503): temporarily_unavailable"
    ));
    assert!(!is_oauth_transient_or_rate_limited(
        "OAuth 鉴权失败 (400): AADSTS70000 invalid_grant"
    ));
    assert_eq!(
        classify_protocol_error("OAuth 请求过于频繁被限流 (HTTP 429): Too Many Requests").0,
        AccountStatus::RateLimited
    );
    assert_eq!(
        classify_protocol_error("OAuth 服务端暂时不可用 (HTTP 503): Service Unavailable").0,
        AccountStatus::NetworkError
    );
    assert_eq!(
        classify_protocol_error("OAuth 鉴权失败 (400): AADSTS70000 invalid_grant").0,
        AccountStatus::AuthFailed
    );

    // 2. IMAP Modified UTF-7 安全解码：含 &...- 的英文目录原样保留不污染 '='，合法中文 Modified UTF-7 精准往返还原
    assert_eq!(decode_imap_utf7("R&D-Team"), "R&D-Team");
    assert_eq!(decode_imap_utf7("AT&T-Bills"), "AT&T-Bills");
    assert_eq!(decode_imap_utf7("Q&A-2026"), "Q&A-2026");
    assert_eq!(decode_imap_utf7("Sales &- Marketing"), "Sales & Marketing");
    let encoded_cn = encode_imap_utf7("垃圾邮件/重要通知");
    assert_eq!(decode_imap_utf7(&encoded_cn), "垃圾邮件/重要通知");

    // 3. 验证码提取边界：Google G-582910、分段码 482-910、紧贴英文半角冒号 验证码:4829 与 PIN:7391，同时拦截日期/时间/端口/订单号
    let kws = vec!["验证码".to_string(), "code".to_string(), "pin".to_string()];
    let google_codes =
        extract_matches("G-582910 is your Google verification code.\nGoogle", &kws, "").unwrap();
    assert!(
        google_codes.contains(&"582910".to_string()),
        "Google G-582910 必须提取出 582910, got: {google_codes:?}"
    );

    let seg_codes = extract_matches("您的登录验证码为 482-910，请勿泄露。", &kws, "").unwrap();
    assert!(
        seg_codes.contains(&"482910".to_string()),
        "分段验证码 482-910 必须合并提取为 482910, got: {seg_codes:?}"
    );

    let colon_codes = extract_matches(
        "【云服务】验证码:4829，发送时间 10:24，节点 127.0.0.1:8080，订单 ORD-991203，© 2024-2026",
        &kws,
        "",
    )
    .unwrap();
    assert_eq!(colon_codes, vec!["4829".to_string()]);

    let pin_codes = extract_matches("Security notice: Your PIN:7391 expires soon.", &kws, "").unwrap();
    assert_eq!(pin_codes, vec!["7391".to_string()]);

    // 4. 插件中心「重扫历史邮件」对纯 HTML 邮件（text_body 为占位提示）完整提取验证码不清空
    let tmp = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(
        tmp.path().join("MailDesk Data"),
        tmp.path().join("updates"),
        false,
    );
    paths.ensure().unwrap();
    let db = Database::new(
        paths.database.clone(),
        CredentialCipher::from_raw_key([0x6B; 32]),
    );
    db.initialize().unwrap();
    let acc = parse_import_text("html_rescan@example.com----SecretPass1")
        .unwrap()[0]
        .account
        .clone()
        .unwrap();
    db.add_accounts(&[acc]).unwrap();
    let aid = db.list_accounts_lightweight().unwrap()[0].account_id.unwrap();

    let html_only_msg = ParsedMailMessage {
        provider_message_id: "<html-only-otp@example.com>".into(),
        transport_id: "701".into(),
        folder: "INBOX".into(),
        sender: "noreply@service.example".into(),
        sender_name: "Service".into(),
        recipients: vec!["html_rescan@example.com".into()],
        catch_all_recipient: String::new(),
        subject: "Verify your account".into(),
        received_at: Some(chrono::Utc::now().to_rfc3339()),
        text_body: "Please view this email in an HTML-compatible email client.".into(),
        html_body: "<html><body><p>您的安全验证码是：<b>839204</b></p></body></html>".into(),
        web_html_body: String::new(),
        matched_values: vec!["839204".into()],
        action_links: vec![],
        attachments: vec![],
        eml_path: String::new(),
        raw_eml: Vec::new(),
    };
    db.save_messages(aid, &[html_only_msg]).unwrap();
    let _ = rescan_stored_messages_with_plugins(&db, &paths).unwrap();
    let after_rescan = db.list_messages(Some(aid), 10).unwrap();
    assert_eq!(after_rescan[0].matched_values, vec!["839204".to_string()]);

    // 5. Unix 单实例唤醒 Socket 超长路径自动回退至短临时目录路径（< 104 字节 sun_path 上限）
    let deep_dir = tmp
        .path()
        .join("very_long_nested_portable_directory_segment_alpha_0001")
        .join("very_long_nested_portable_directory_segment_beta_0002")
        .join("MailDesk-Portable-Data-Root");
    let sock_path = resolve_unix_wakeup_socket_path(&deep_dir);
    assert!(
        sock_path.as_os_str().as_encoded_bytes().len() < 104,
        "超长路径回退后的 Unix socket 路径必须严格小于 104 字节: {:?}",
        sock_path
    );
}

#[test]
fn test_round3_snippet_unicode_importer_cards_translate_2seg_webview_domains_and_recovery_lifecycle()
{
    use crate::config::AppPaths;
    use crate::domain::{ParsedMailMessage, ProtocolType, ProxyType};
    use crate::enterprise::{
        export_encrypted_backup_file_with_paths, import_encrypted_backup_file_with_paths,
        parse_batch_translate_t_json,
    };
    use crate::importer::parse_import_text;
    use crate::net_proxy::parse_single_proxy_spec;
    use crate::outlook_helper::is_trusted_assistant_webview_url;
    use serde_json::json;
    use std::collections::HashMap;

    // 1. 隔离养护 WebView 官方 HTTPS 授信域名白名单严格校验
    assert!(is_trusted_assistant_webview_url(
        &url::Url::parse("https://login.live.com/oauth20_authorize.srf").unwrap()
    ));
    assert!(is_trusted_assistant_webview_url(
        &url::Url::parse("https://login.microsoftonline.com/common/oauth2/v2.0/authorize").unwrap()
    ));
    assert!(is_trusted_assistant_webview_url(
        &url::Url::parse("https://account.microsoft.com/security").unwrap()
    ));
    assert!(is_trusted_assistant_webview_url(
        &url::Url::parse("https://accounts.google.com/signin").unwrap()
    ));
    assert!(!is_trusted_assistant_webview_url(
        &url::Url::parse("http://login.live.com/insecure").unwrap()
    ));
    assert!(!is_trusted_assistant_webview_url(
        &url::Url::parse("https://evil-live.com/phish").unwrap()
    ));
    assert!(!is_trusted_assistant_webview_url(
        &url::Url::parse("https://login.live.com.attacker.example/steal").unwrap()
    ));

    // 2. 四级翻译引擎在 expected_len == 2 时防扁平源语言代码 ["译文", "en"] 缓存投毒
    assert_eq!(
        parse_batch_translate_t_json(&json!(["你好世界", "en"]), 2),
        None
    );
    assert_eq!(
        parse_batch_translate_t_json(&json!(["こんにちは", "zh-CN"]), 2),
        None
    );
    assert_eq!(
        parse_batch_translate_t_json(&json!([["你好", "en"], ["世界", "en"]]), 2),
        Some(vec!["你好".to_string(), "世界".to_string()])
    );

    // 3. 智能批量导号：邮箱----密码----辅助邮箱、邮箱----密码----裸2FA、四段式、冒号卡密与强密码尾符号保护
    let imported = parse_import_text(concat!(
        "card1@outlook.com----RealPass#1----rec_box1@gmail.com\n",
        "card2@outlook.com----RealPass#2----JBSWY3DPEHPK3PXP\n",
        "card3@outlook.com----RealPass#3----rec_box3@gmail.com----JBSWY3DPEHPK3PXP\n",
        "card4@outlook.com:StrongPass(2026)==:rec_box4@gmail.com:JBSWY3DPEHPK3PXP"
    ))
    .expect("parse multi-format account cards");
    assert_eq!(imported.len(), 4);
    for (idx, row) in imported.iter().enumerate() {
        assert!(
            row.error.is_none(),
            "第 {} 行导入不应报错: {:?}",
            idx + 1,
            row.error
        );
    }
    let a1 = imported[0].account.as_ref().unwrap();
    assert_eq!(a1.secret, "RealPass#1");
    assert!(a1.note.contains("rec_box1@gmail.com"));

    let a2 = imported[1].account.as_ref().unwrap();
    assert_eq!(a2.secret, "RealPass#2");
    assert_eq!(a2.totp_secret, "JBSWY3DPEHPK3PXP");
    assert!(a2.has_totp);

    let a3 = imported[2].account.as_ref().unwrap();
    assert_eq!(a3.secret, "RealPass#3");
    assert_eq!(a3.totp_secret, "JBSWY3DPEHPK3PXP");
    assert!(a3.note.contains("rec_box3@gmail.com"));

    let a4 = imported[3].account.as_ref().unwrap();
    assert_eq!(a4.secret, "StrongPass(2026)==");
    assert_eq!(a4.totp_secret, "JBSWY3DPEHPK3PXP");
    assert!(a4.note.contains("rec_box4@gmail.com"));

    // 4. Unicode 变长大小写全文检索摘要零 Panic + 单号显式编辑清空 OAuth/2FA/分组/代理 + 辅助邮箱全生命周期与 .mdbak 恢复
    let tmp = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_root(
        tmp.path().join("MailDesk Data"),
        tmp.path().join("updates"),
        false,
    );
    paths.ensure().unwrap();
    let db = Database::new(
        paths.database.clone(),
        CredentialCipher::from_raw_key([0x4D; 32]),
    );
    db.initialize().unwrap();

    let p_out = db.create_group("Outlook", None).unwrap();
    let p_gm = db.create_group("Gmail", None).unwrap();
    let g_out_sub = db.create_group("主力", Some(p_out)).unwrap();
    let g_gm_sub = db.create_group("主力", Some(p_gm)).unwrap();
    db.upsert_schedule(Some(g_out_sub), 15, true).unwrap();
    db.upsert_schedule(Some(g_gm_sub), 90, false).unwrap();

    let px = parse_single_proxy_spec("198.51.100.33:1080", ProxyType::Socks5).unwrap();
    db.add_proxy(&px).unwrap();
    let pid = db.list_proxies().unwrap()[0].proxy_id.unwrap();

    let mut edit_acc = a3.clone();
    edit_acc.group_id = Some(g_out_sub);
    edit_acc.proxy_id = Some(pid);
    edit_acc.client_id = "9e5f94bc-e8a4-4e73-b8be-63364c29d753".into();
    edit_acc.refresh_token = "M.C510_BAY.2.U.initial_oauth_token".into();
    edit_acc.protocol = ProtocolType::Graph;
    db.add_accounts(&[edit_acc]).unwrap();
    let saved_acc = db.list_accounts().unwrap().remove(0);
    let aid = saved_acc.account_id.unwrap();
    assert!(saved_acc.has_oauth);
    assert!(saved_acc.has_totp);
    assert_eq!(saved_acc.group_id, Some(g_out_sub));
    assert_eq!(saved_acc.proxy_id, Some(pid));

    // 备注回退提取辅助邮箱 + 显式绑定辅助邮箱并测试主别名改名自动迁移 Key
    assert_eq!(
        db.get_account_recovery_email("card3@outlook.com").as_deref(),
        Some("rec_box3@gmail.com")
    );
    let mut rec_map = HashMap::new();
    rec_map.insert(
        "card3@outlook.com".to_string(),
        "explicit_rec@gmail.com".to_string(),
    );
    db.save_account_recovery_emails(&rec_map).unwrap();
    assert_eq!(
        db.get_account_recovery_email("card3@outlook.com").as_deref(),
        Some("explicit_rec@gmail.com")
    );

    db.update_account_primary_email(aid, "renamed_card3@outlook.com", "")
        .unwrap();
    assert_eq!(db.get_account_recovery_email("card3@outlook.com"), None);
    assert_eq!(
        db.get_account_recovery_email("renamed_card3@outlook.com")
            .as_deref(),
        Some("explicit_rec@gmail.com")
    );

    // 写入含大量土耳其语大写 'İ' (\u{0130}，to_lowercase 展开为 2 个 char) 的邮件，验证全文摘要绝不越界 Panic
    let turkish_prefix = "İSTANBUL ".repeat(90);
    let tricky_msg = ParsedMailMessage {
        provider_message_id: "<unicode-expansion-panic-guard@example.com>".into(),
        transport_id: "8801".into(),
        folder: "INBOX".into(),
        sender: "invoice@global.example".into(),
        sender_name: "Global Billing".into(),
        recipients: vec!["renamed_card3@outlook.com".into()],
        catch_all_recipient: String::new(),
        subject: "电子账单通知".into(),
        received_at: Some(chrono::Utc::now().to_rfc3339()),
        text_body: format!("{turkish_prefix}尾段命中关键词：发票核验码 908172"),
        html_body: String::new(),
        web_html_body: String::new(),
        matched_values: vec!["908172".into()],
        action_links: vec![],
        attachments: vec![],
        eml_path: String::new(),
        raw_eml: Vec::new(),
    };
    db.save_messages(aid, &[tricky_msg]).unwrap();
    let fts_hits = db
        .search_messages_fulltext_with_plugins("发票核验码", None, 10, true, true)
        .expect("Unicode 大小写展开全文摘要检索不得 Panic");
    assert_eq!(fts_hits.len(), 1);
    assert!(fts_hits[0].snippet.contains("发票核验码"));

    // 导出 .mdbak 到新库验证 recovery_emails 与同名子分组 (Outlook/主力 vs Gmail/主力) 定时计划精准恢复
    let bak_file = tmp.path().join("round3_full.mdbak");
    export_encrypted_backup_file_with_paths(&bak_file, "Pass!Round3#2026", &db, Some(&paths))
        .unwrap();

    let tmp2 = tempfile::tempdir().unwrap();
    let paths2 = AppPaths::from_root(
        tmp2.path().join("MailDesk Data 2"),
        tmp2.path().join("updates2"),
        false,
    );
    paths2.ensure().unwrap();
    let db2 = Database::new(
        paths2.database.clone(),
        CredentialCipher::from_raw_key([0x7E; 32]),
    );
    db2.initialize().unwrap();
    import_encrypted_backup_file_with_paths(&bak_file, "Pass!Round3#2026", &db2, Some(&paths2))
        .unwrap();
    assert_eq!(
        db2.get_account_recovery_email("renamed_card3@outlook.com")
            .as_deref(),
        Some("explicit_rec@gmail.com")
    );
    let restored_groups = db2.list_groups().unwrap();
    let p_out2 = restored_groups
        .iter()
        .find(|g| g.name == "Outlook" && g.parent_id.is_none())
        .unwrap()
        .group_id
        .unwrap();
    let p_gm2 = restored_groups
        .iter()
        .find(|g| g.name == "Gmail" && g.parent_id.is_none())
        .unwrap()
        .group_id
        .unwrap();
    let sub_out2 = restored_groups
        .iter()
        .find(|g| g.name == "主力" && g.parent_id == Some(p_out2))
        .unwrap()
        .group_id
        .unwrap();
    let sub_gm2 = restored_groups
        .iter()
        .find(|g| g.name == "主力" && g.parent_id == Some(p_gm2))
        .unwrap()
        .group_id
        .unwrap();
    let scheds2 = db2.list_schedules().unwrap();
    let sc_out = scheds2
        .iter()
        .find(|s| s.group_id == Some(sub_out2))
        .expect("Outlook/主力 schedule restored");
    let sc_gm = scheds2
        .iter()
        .find(|s| s.group_id == Some(sub_gm2))
        .expect("Gmail/主力 schedule restored");
    assert_eq!((sc_out.interval_minutes, sc_out.enabled), (15, true));
    assert_eq!((sc_gm.interval_minutes, sc_gm.enabled), (90, false));

    // 单号显式编辑（edit_target_id == Some(aid)）：切回密码认证清空 OAuth，同时清空 2FA、解绑分组与代理
    let mut edited = db.get_account(aid).unwrap().unwrap();
    edited.protocol = ProtocolType::Imap;
    edited.host = "outlook.office365.com".into();
    edited.port = 993;
    edited.client_id.clear();
    edited.refresh_token.clear();
    edited.oauth_provider.clear();
    edited.has_oauth = false;
    edited.totp_secret.clear();
    edited.has_totp = false;
    edited.group_id = None;
    edited.proxy_id = None;
    db.add_accounts(&[edited]).unwrap();

    let after_edit = db.get_account(aid).unwrap().unwrap();
    assert!(!after_edit.has_oauth, "显式切回密码模式后 has_oauth 必须为 false");
    assert!(!after_edit.has_totp, "显式删空 2FA 后 has_totp 必须为 false");
    assert!(after_edit.totp_secret.is_empty());
    assert_eq!(after_edit.group_id, None, "显式设为未分组后 group_id 必须为 None");
    assert_eq!(after_edit.proxy_id, None, "显式解除绑定后 proxy_id 必须为 None");

    // 删除账号后自动清理 account_recovery_emails 孤儿 Key
    db.delete_accounts(&[aid], &paths.eml_dir).unwrap();
    assert!(db.load_account_recovery_emails().is_empty());
}
