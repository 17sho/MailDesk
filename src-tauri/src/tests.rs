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
