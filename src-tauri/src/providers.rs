use crate::domain::{ProtocolType, ProxyConfig, SecurityMode};
use crate::net_proxy::build_http_client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderPreset {
    pub key: &'static str,
    pub domain: &'static str,
    pub name: &'static str,
    pub imap_host: &'static str,
    pub imap_port: u16,
    pub imap_security: SecurityMode,
    pub pop_host: &'static str,
    pub pop_port: u16,
    pub pop_security: SecurityMode,
    pub smtp_host: &'static str,
    pub smtp_port: u16,
    pub smtp_security: SecurityMode,
    pub webmail_url: Option<&'static str>,
    pub app_password_url: Option<&'static str>,
    pub app_password_hint: Option<&'static str>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedProviderSuggestion {
    pub preset: ProviderPreset,
    /// "preset" | "regional_family" | "mx_record"
    pub source: &'static str,
    pub matched_mx: Option<String>,
}

// ======================== 企业邮局专属预置（用于 MX 记录智能识别） ========================

pub const EXMAIL_QQ_PRESET: ProviderPreset = ProviderPreset {
    key: "exmail_qq",
    domain: "exmail.qq.com",
    name: "腾讯企业邮箱",
    imap_host: "imap.exmail.qq.com",
    imap_port: 993,
    imap_security: SecurityMode::Ssl,
    pop_host: "pop.exmail.qq.com",
    pop_port: 995,
    pop_security: SecurityMode::Ssl,
    smtp_host: "smtp.exmail.qq.com",
    smtp_port: 465,
    smtp_security: SecurityMode::Ssl,
    webmail_url: Some("https://exmail.qq.com/login"),
    app_password_url: Some("https://exmail.qq.com/login"),
    app_password_hint: Some("登录腾讯企业邮『设置 → 客户端设置』生成客户端专用密码"),
};

pub const QIYE_ALIYUN_PRESET: ProviderPreset = ProviderPreset {
    key: "qiye_aliyun",
    domain: "qiye.aliyun.com",
    name: "阿里企业邮箱",
    imap_host: "imap.qiye.aliyun.com",
    imap_port: 993,
    imap_security: SecurityMode::Ssl,
    pop_host: "pop.qiye.aliyun.com",
    pop_port: 995,
    pop_security: SecurityMode::Ssl,
    smtp_host: "smtp.qiye.aliyun.com",
    smtp_port: 465,
    smtp_security: SecurityMode::Ssl,
    webmail_url: Some("https://qiye.aliyun.com/"),
    app_password_url: Some("https://qiye.aliyun.com/"),
    app_password_hint: Some("若开启了三方客户端安全密码，请在阿里企业邮『账号与安全』中生成"),
};

pub const QIYE_163_PRESET: ProviderPreset = ProviderPreset {
    key: "qiye_163",
    domain: "qiye.163.com",
    name: "网易企业邮箱",
    imap_host: "imap.qiye.163.com",
    imap_port: 993,
    imap_security: SecurityMode::Ssl,
    pop_host: "pop.qiye.163.com",
    pop_port: 995,
    pop_security: SecurityMode::Ssl,
    smtp_host: "smtp.qiye.163.com",
    smtp_port: 465,
    smtp_security: SecurityMode::Ssl,
    webmail_url: Some("https://qiye.163.com/login/"),
    app_password_url: Some("https://qiye.163.com/login/"),
    app_password_hint: Some("登录网易企业邮『设置 → 客户端设置』生成客户端授权密码"),
};

pub const FEISHU_PRESET: ProviderPreset = ProviderPreset {
    key: "feishu",
    domain: "feishu.cn",
    name: "飞书企业邮箱",
    imap_host: "imap.feishu.cn",
    imap_port: 993,
    imap_security: SecurityMode::Ssl,
    pop_host: "pop.feishu.cn",
    pop_port: 995,
    pop_security: SecurityMode::Ssl,
    smtp_host: "smtp.feishu.cn",
    smtp_port: 465,
    smtp_security: SecurityMode::Ssl,
    webmail_url: Some("https://mail.feishu.cn/"),
    app_password_url: Some("https://mail.feishu.cn/"),
    app_password_hint: Some("在飞书邮箱『设置 → 第三方邮箱客户端登录』生成专用密码"),
};

// ======================== 全球与国内主流公开邮箱预置表 ========================

pub const PRESET_PROVIDERS: &[ProviderPreset] = &[
    // --- 微软全球系 ---
    ProviderPreset {
        key: "outlook",
        domain: "outlook.com",
        name: "Outlook",
        imap_host: "outlook.office365.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "outlook.office365.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.office365.com",
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        webmail_url: Some("https://outlook.live.com/mail/"),
        app_password_url: Some("https://account.live.com/proofs/Manage"),
        app_password_hint: Some("微软已全面停用传统密码 IMAP，强烈推荐使用上方『微软账号一键登录』自动获取永久保活 OAuth Token"),
    },
    ProviderPreset {
        key: "outlook",
        domain: "hotmail.com",
        name: "Outlook",
        imap_host: "outlook.office365.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "outlook.office365.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.office365.com",
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        webmail_url: Some("https://outlook.live.com/mail/"),
        app_password_url: Some("https://account.live.com/proofs/Manage"),
        app_password_hint: Some("微软已全面停用传统密码 IMAP，强烈推荐使用上方『微软账号一键登录』自动获取永久保活 OAuth Token"),
    },
    ProviderPreset {
        key: "outlook",
        domain: "live.com",
        name: "Outlook",
        imap_host: "outlook.office365.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "outlook.office365.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.office365.com",
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        webmail_url: Some("https://outlook.live.com/mail/"),
        app_password_url: Some("https://account.live.com/proofs/Manage"),
        app_password_hint: Some("微软已全面停用传统密码 IMAP，强烈推荐使用上方『微软账号一键登录』自动获取永久保活 OAuth Token"),
    },
    ProviderPreset {
        key: "outlook",
        domain: "msn.com",
        name: "Outlook",
        imap_host: "outlook.office365.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "outlook.office365.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.office365.com",
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        webmail_url: Some("https://outlook.live.com/mail/"),
        app_password_url: Some("https://account.live.com/proofs/Manage"),
        app_password_hint: Some("微软已全面停用传统密码 IMAP，强烈推荐使用上方『微软账号一键登录』自动获取永久保活 OAuth Token"),
    },
    // --- 谷歌系 ---
    ProviderPreset {
        key: "gmail",
        domain: "gmail.com",
        name: "Gmail",
        imap_host: "imap.gmail.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.gmail.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.gmail.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.google.com/"),
        app_password_url: Some("https://myaccount.google.com/apppasswords"),
        app_password_hint: Some("开启 Google 两步验证后进入专页生成 16 位应用专用密码，复制后切回窗口自动填入"),
    },
    ProviderPreset {
        key: "gmail",
        domain: "googlemail.com",
        name: "Gmail",
        imap_host: "imap.gmail.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.gmail.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.gmail.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.google.com/"),
        app_password_url: Some("https://myaccount.google.com/apppasswords"),
        app_password_hint: Some("开启 Google 两步验证后进入专页生成 16 位应用专用密码，复制后切回窗口自动填入"),
    },
    // --- Apple iCloud 系 ---
    ProviderPreset {
        key: "icloud",
        domain: "icloud.com",
        name: "iCloud",
        imap_host: "imap.mail.me.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "imap.mail.me.com",
        pop_port: 993,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.mail.me.com",
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        webmail_url: Some("https://www.icloud.com/mail/"),
        app_password_url: Some("https://account.apple.com/account/manage"),
        app_password_hint: Some("在 Apple 账户『登录和安全 → App 专用密码』中生成 xxxx-xxxx-xxxx-xxxx 密码，复制后切回自动填入"),
    },
    ProviderPreset {
        key: "icloud",
        domain: "me.com",
        name: "iCloud",
        imap_host: "imap.mail.me.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "imap.mail.me.com",
        pop_port: 993,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.mail.me.com",
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        webmail_url: Some("https://www.icloud.com/mail/"),
        app_password_url: Some("https://account.apple.com/account/manage"),
        app_password_hint: Some("在 Apple 账户『登录和安全 → App 专用密码』中生成 xxxx-xxxx-xxxx-xxxx 密码，复制后切回自动填入"),
    },
    ProviderPreset {
        key: "icloud",
        domain: "mac.com",
        name: "iCloud",
        imap_host: "imap.mail.me.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "imap.mail.me.com",
        pop_port: 993,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.mail.me.com",
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        webmail_url: Some("https://www.icloud.com/mail/"),
        app_password_url: Some("https://account.apple.com/account/manage"),
        app_password_hint: Some("在 Apple 账户『登录和安全 → App 专用密码』中生成 xxxx-xxxx-xxxx-xxxx 密码，复制后切回自动填入"),
    },
    // --- Yahoo / Yahoo Japan / AOL 系 ---
    ProviderPreset {
        key: "yahoo",
        domain: "yahoo.com",
        name: "Yahoo",
        imap_host: "imap.mail.yahoo.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.mail.yahoo.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.mail.yahoo.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.yahoo.com/"),
        app_password_url: Some("https://login.yahoo.com/myaccount/security/app-password"),
        app_password_hint: Some("在 Yahoo 账号安全页点击『生成应用密码』，复制 16 位授权码后切回窗口自动填入"),
    },
    ProviderPreset {
        key: "yahoo",
        domain: "ymail.com",
        name: "Yahoo",
        imap_host: "imap.mail.yahoo.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.mail.yahoo.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.mail.yahoo.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.yahoo.com/"),
        app_password_url: Some("https://login.yahoo.com/myaccount/security/app-password"),
        app_password_hint: Some("在 Yahoo 账号安全页点击『生成应用密码』，复制 16 位授权码后切回窗口自动填入"),
    },
    ProviderPreset {
        key: "yahoo",
        domain: "rocketmail.com",
        name: "Yahoo",
        imap_host: "imap.mail.yahoo.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.mail.yahoo.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.mail.yahoo.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.yahoo.com/"),
        app_password_url: Some("https://login.yahoo.com/myaccount/security/app-password"),
        app_password_hint: Some("在 Yahoo 账号安全页点击『生成应用密码』，复制 16 位授权码后切回窗口自动填入"),
    },
    ProviderPreset {
        key: "yahoo_jp",
        domain: "yahoo.co.jp",
        name: "Yahoo! JAPAN",
        imap_host: "imap.mail.yahoo.co.jp",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.mail.yahoo.co.jp",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.mail.yahoo.co.jp",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.yahoo.co.jp/"),
        app_password_url: Some("https://account.edit.yahoo.co.jp/"),
        app_password_hint: Some("在 Yahoo! JAPAN 邮件设置中开启『IMAP/POP/SMTP アクセス』后再使用密码连接"),
    },
    ProviderPreset {
        key: "yahoo_jp",
        domain: "ybb.ne.jp",
        name: "Yahoo! JAPAN",
        imap_host: "imap.mail.yahoo.co.jp",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.mail.yahoo.co.jp",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.mail.yahoo.co.jp",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.yahoo.co.jp/"),
        app_password_url: Some("https://account.edit.yahoo.co.jp/"),
        app_password_hint: Some("在 Yahoo! JAPAN 邮件设置中开启『IMAP/POP/SMTP アクセス』后再使用密码连接"),
    },
    ProviderPreset {
        key: "aol",
        domain: "aol.com",
        name: "AOL",
        imap_host: "imap.aol.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.aol.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.aol.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.aol.com/"),
        app_password_url: Some("https://login.aol.com/myaccount/security/app-password"),
        app_password_hint: Some("在 AOL 账号安全页生成 16 位应用专用密码，复制后切回窗口自动填入"),
    },
    // --- Mail.ru 家族 ---
    ProviderPreset {
        key: "mailru",
        domain: "mail.ru",
        name: "Mail.ru",
        imap_host: "imap.mail.ru",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.mail.ru",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.mail.ru",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://e.mail.ru/"),
        app_password_url: Some("https://account.mail.ru/user/2-step-auth/passwords/"),
        app_password_hint: Some("在 Mail.ru 安全中心『外部应用密码 (Пароли для внешних приложений)』生成专用密码"),
    },
    ProviderPreset {
        key: "mailru",
        domain: "bk.ru",
        name: "Mail.ru",
        imap_host: "imap.mail.ru",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.mail.ru",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.mail.ru",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://e.mail.ru/"),
        app_password_url: Some("https://account.mail.ru/user/2-step-auth/passwords/"),
        app_password_hint: Some("在 Mail.ru 安全中心『外部应用密码』生成专用密码，复制后切回窗口自动填入"),
    },
    ProviderPreset {
        key: "mailru",
        domain: "inbox.ru",
        name: "Mail.ru",
        imap_host: "imap.mail.ru",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.mail.ru",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.mail.ru",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://e.mail.ru/"),
        app_password_url: Some("https://account.mail.ru/user/2-step-auth/passwords/"),
        app_password_hint: Some("在 Mail.ru 安全中心『外部应用密码』生成专用密码，复制后切回窗口自动填入"),
    },
    ProviderPreset {
        key: "mailru",
        domain: "list.ru",
        name: "Mail.ru",
        imap_host: "imap.mail.ru",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.mail.ru",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.mail.ru",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://e.mail.ru/"),
        app_password_url: Some("https://account.mail.ru/user/2-step-auth/passwords/"),
        app_password_hint: Some("在 Mail.ru 安全中心『外部应用密码』生成专用密码，复制后切回窗口自动填入"),
    },
    ProviderPreset {
        key: "mailru",
        domain: "internet.ru",
        name: "Mail.ru",
        imap_host: "imap.mail.ru",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.mail.ru",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.mail.ru",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://e.mail.ru/"),
        app_password_url: Some("https://account.mail.ru/user/2-step-auth/passwords/"),
        app_password_hint: Some("在 Mail.ru 安全中心『外部应用密码』生成专用密码，复制后切回窗口自动填入"),
    },
    // --- Yandex 家族 ---
    ProviderPreset {
        key: "yandex",
        domain: "yandex.com",
        name: "Yandex",
        imap_host: "imap.yandex.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.yandex.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.yandex.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.yandex.com/"),
        app_password_url: Some("https://id.yandex.com/security/app-passwords"),
        app_password_hint: Some("先在 Yandex 网页邮箱开启 IMAP 协议，再于安全页生成『邮件应用密码』复制回填"),
    },
    ProviderPreset {
        key: "yandex",
        domain: "yandex.ru",
        name: "Yandex",
        imap_host: "imap.yandex.ru",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.yandex.ru",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.yandex.ru",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.yandex.ru/"),
        app_password_url: Some("https://id.yandex.ru/security/app-passwords"),
        app_password_hint: Some("先在 Yandex 网页邮箱开启 IMAP 协议，再于安全页生成『邮件应用密码』复制回填"),
    },
    ProviderPreset {
        key: "yandex",
        domain: "ya.ru",
        name: "Yandex",
        imap_host: "imap.yandex.ru",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.yandex.ru",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.yandex.ru",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.yandex.ru/"),
        app_password_url: Some("https://id.yandex.ru/security/app-passwords"),
        app_password_hint: Some("先在 Yandex 网页邮箱开启 IMAP 协议，再于安全页生成『邮件应用密码』复制回填"),
    },
    // --- Rambler 家族 ---
    ProviderPreset {
        key: "rambler",
        domain: "rambler.ru",
        name: "Rambler",
        imap_host: "imap.rambler.ru",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.rambler.ru",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.rambler.ru",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.rambler.ru/"),
        app_password_url: Some("https://mail.rambler.ru/settings/mailapps"),
        app_password_hint: Some("在 Rambler 邮箱设置『Почтовые программы』中启用 IMAP 访问"),
    },
    ProviderPreset {
        key: "rambler",
        domain: "lenta.ru",
        name: "Rambler",
        imap_host: "imap.rambler.ru",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.rambler.ru",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.rambler.ru",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.rambler.ru/"),
        app_password_url: Some("https://mail.rambler.ru/settings/mailapps"),
        app_password_hint: Some("在 Rambler 邮箱设置『Почтовые программы』中启用 IMAP 访问"),
    },
    ProviderPreset {
        key: "rambler",
        domain: "autorambler.ru",
        name: "Rambler",
        imap_host: "imap.rambler.ru",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.rambler.ru",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.rambler.ru",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.rambler.ru/"),
        app_password_url: Some("https://mail.rambler.ru/settings/mailapps"),
        app_password_hint: Some("在 Rambler 邮箱设置『Почтовые программы』中启用 IMAP 访问"),
    },
    ProviderPreset {
        key: "rambler",
        domain: "myrambler.ru",
        name: "Rambler",
        imap_host: "imap.rambler.ru",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.rambler.ru",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.rambler.ru",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.rambler.ru/"),
        app_password_url: Some("https://mail.rambler.ru/settings/mailapps"),
        app_password_hint: Some("在 Rambler 邮箱设置『Почтовые программы』中启用 IMAP 访问"),
    },
    ProviderPreset {
        key: "rambler",
        domain: "ro.ru",
        name: "Rambler",
        imap_host: "imap.rambler.ru",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.rambler.ru",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.rambler.ru",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.rambler.ru/"),
        app_password_url: Some("https://mail.rambler.ru/settings/mailapps"),
        app_password_hint: Some("在 Rambler 邮箱设置『Почтовые программы』中启用 IMAP 访问"),
    },
    // --- 欧洲与国际精品系 (GMX / Web.de / Mail.com / Zoho / Fastmail) ---
    ProviderPreset {
        key: "gmx",
        domain: "gmx.com",
        name: "GMX",
        imap_host: "imap.gmx.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.gmx.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "mail.gmx.com",
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        webmail_url: Some("https://www.gmx.com/"),
        app_password_url: Some("https://www.gmx.com/"),
        app_password_hint: Some("登录 GMX 网页端『Settings → POP3 & IMAP』勾选开启外部客户端访问"),
    },
    ProviderPreset {
        key: "gmx_de",
        domain: "gmx.de",
        name: "GMX",
        imap_host: "imap.gmx.net",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.gmx.net",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "mail.gmx.net",
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        webmail_url: Some("https://www.gmx.net/"),
        app_password_url: Some("https://www.gmx.net/"),
        app_password_hint: Some("登录 GMX 网页端『Einstellungen → POP3/IMAP Abruf』开启 IMAP 访问"),
    },
    ProviderPreset {
        key: "gmx_de",
        domain: "gmx.net",
        name: "GMX",
        imap_host: "imap.gmx.net",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.gmx.net",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "mail.gmx.net",
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        webmail_url: Some("https://www.gmx.net/"),
        app_password_url: Some("https://www.gmx.net/"),
        app_password_hint: Some("登录 GMX 网页端『Einstellungen → POP3/IMAP Abruf』开启 IMAP 访问"),
    },
    ProviderPreset {
        key: "webde",
        domain: "web.de",
        name: "WEB.DE",
        imap_host: "imap.web.de",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop3.web.de",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.web.de",
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        webmail_url: Some("https://web.de/"),
        app_password_url: Some("https://web.de/"),
        app_password_hint: Some("登录 WEB.DE 邮箱『Einstellungen → POP3/IMAP Abruf』勾选开启协议访问"),
    },
    ProviderPreset {
        key: "mailcom",
        domain: "mail.com",
        name: "mail.com",
        imap_host: "imap.mail.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.mail.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.mail.com",
        smtp_port: 587,
        smtp_security: SecurityMode::Starttls,
        webmail_url: Some("https://www.mail.com/"),
        app_password_url: Some("https://www.mail.com/"),
        app_password_hint: None,
    },
    ProviderPreset {
        key: "zoho",
        domain: "zoho.com",
        name: "Zoho Mail",
        imap_host: "imap.zoho.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.zoho.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.zoho.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.zoho.com/"),
        app_password_url: Some("https://accounts.zoho.com/home#security/app_password"),
        app_password_hint: Some("在 Zoho 账户安全页生成『应用程序专用密码』，并在邮箱设置开启 IMAP"),
    },
    ProviderPreset {
        key: "zoho",
        domain: "zohomail.com",
        name: "Zoho Mail",
        imap_host: "imap.zoho.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.zoho.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.zoho.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.zoho.com/"),
        app_password_url: Some("https://accounts.zoho.com/home#security/app_password"),
        app_password_hint: Some("在 Zoho 账户安全页生成『应用程序专用密码』，并在邮箱设置开启 IMAP"),
    },
    ProviderPreset {
        key: "zoho_cn",
        domain: "zohomail.cn",
        name: "Zoho 中国",
        imap_host: "imap.zoho.com.cn",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.zoho.com.cn",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.zoho.com.cn",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.zoho.com.cn/"),
        app_password_url: Some("https://accounts.zoho.com.cn/home#security/app_password"),
        app_password_hint: Some("在 Zoho 中国账户安全页生成『应用程序专用密码』复制回填"),
    },
    ProviderPreset {
        key: "fastmail",
        domain: "fastmail.com",
        name: "Fastmail",
        imap_host: "imap.fastmail.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.fastmail.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.fastmail.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://app.fastmail.com/"),
        app_password_url: Some("https://app.fastmail.com/settings/security/integrations"),
        app_password_hint: Some("在 Fastmail『Privacy & Security → Integrations』新建 IMAP App Password 复制回填"),
    },
    ProviderPreset {
        key: "fastmail",
        domain: "fastmail.fm",
        name: "Fastmail",
        imap_host: "imap.fastmail.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.fastmail.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.fastmail.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://app.fastmail.com/"),
        app_password_url: Some("https://app.fastmail.com/settings/security/integrations"),
        app_password_hint: Some("在 Fastmail『Privacy & Security → Integrations』新建 IMAP App Password 复制回填"),
    },
    // --- 国内主流邮箱家族 (QQ / Foxmail / 阿里云 / 网易全系 / 新浪 / 88 / 搜狐 / 139 / 189 / 21CN) ---
    ProviderPreset {
        key: "qq",
        domain: "qq.com",
        name: "QQ 邮箱",
        imap_host: "imap.qq.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.qq.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.qq.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.qq.com/"),
        app_password_url: Some("https://wx.mail.qq.com/account"),
        app_password_hint: Some("在 QQ 邮箱『设置 → 账号与安全 → POP3/IMAP 服务』开启并生成 16 位授权码，复制切回自动填入"),
    },
    ProviderPreset {
        key: "qq",
        domain: "vip.qq.com",
        name: "QQ 邮箱",
        imap_host: "imap.qq.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.qq.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.qq.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.qq.com/"),
        app_password_url: Some("https://wx.mail.qq.com/account"),
        app_password_hint: Some("在 QQ 邮箱『设置 → 账号与安全 → POP3/IMAP 服务』开启并生成 16 位授权码，复制切回自动填入"),
    },
    ProviderPreset {
        key: "foxmail",
        domain: "foxmail.com",
        name: "Foxmail",
        imap_host: "imap.qq.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.qq.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.qq.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.qq.com/"),
        app_password_url: Some("https://wx.mail.qq.com/account"),
        app_password_hint: Some("在 QQ/Foxmail 网页端『设置 → 账号 → POP3/IMAP 服务』生成 16 位授权码，复制切回自动填入"),
    },
    ProviderPreset {
        key: "aliyun",
        domain: "aliyun.com",
        name: "阿里云邮箱",
        imap_host: "imap.aliyun.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.aliyun.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.aliyun.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.aliyun.com/"),
        app_password_url: Some("https://mail.aliyun.com/"),
        app_password_hint: Some("登录阿里云邮箱『设置 → 账户与安全 → 三方客户端安全密码』开启并生成专用密码"),
    },
    ProviderPreset {
        key: "163",
        domain: "163.com",
        name: "163 邮箱",
        imap_host: "imap.163.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.163.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.163.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.163.com/"),
        app_password_url: Some("https://mail.163.com/"),
        app_password_hint: Some("登录网易 163 邮箱『设置 → POP3/SMTP/IMAP』开启 IMAP 服务并新增 16 位授权密码"),
    },
    ProviderPreset {
        key: "163",
        domain: "vip.163.com",
        name: "163 VIP",
        imap_host: "imap.vip.163.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.vip.163.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.vip.163.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://vip.163.com/"),
        app_password_url: Some("https://vip.163.com/"),
        app_password_hint: Some("登录网易 VIP 邮箱『设置 → POP3/SMTP/IMAP』开启服务并生成客户端授权密码"),
    },
    ProviderPreset {
        key: "126",
        domain: "126.com",
        name: "126 邮箱",
        imap_host: "imap.126.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.126.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.126.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.126.com/"),
        app_password_url: Some("https://mail.126.com/"),
        app_password_hint: Some("登录 126 邮箱『设置 → POP3/SMTP/IMAP』开启 IMAP 服务并新增 16 位授权密码"),
    },
    ProviderPreset {
        key: "126",
        domain: "vip.126.com",
        name: "126 VIP",
        imap_host: "imap.vip.126.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.vip.126.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.vip.126.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://vip.126.com/"),
        app_password_url: Some("https://vip.126.com/"),
        app_password_hint: Some("登录 126 VIP 邮箱『设置 → POP3/SMTP/IMAP』开启服务并生成客户端授权密码"),
    },
    ProviderPreset {
        key: "yeah",
        domain: "yeah.net",
        name: "网易 Yeah",
        imap_host: "imap.yeah.net",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.yeah.net",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.yeah.net",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://www.yeah.net/"),
        app_password_url: Some("https://www.yeah.net/"),
        app_password_hint: Some("登录 Yeah.net 邮箱『设置 → POP3/SMTP/IMAP』开启服务并生成 16 位授权密码"),
    },
    ProviderPreset {
        key: "yeah",
        domain: "188.com",
        name: "188 财富邮",
        imap_host: "imap.188.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.188.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.188.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://www.188.com/"),
        app_password_url: Some("https://www.188.com/"),
        app_password_hint: Some("登录 188 邮箱『设置 → POP3/SMTP/IMAP』开启服务并生成客户端授权密码"),
    },
    ProviderPreset {
        key: "88",
        domain: "88.com",
        name: "88 邮箱",
        imap_host: "imap.88.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.88.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.88.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://www.88.com/"),
        app_password_url: Some("https://www.88.com/"),
        app_password_hint: Some("登录 88 邮箱『设置 → 客户端配置』开启 IMAP 并生成客户端专用密码"),
    },
    ProviderPreset {
        key: "88",
        domain: "111.com",
        name: "完美 111",
        imap_host: "imap.111.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.111.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.111.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://www.88.com/"),
        app_password_url: Some("https://www.88.com/"),
        app_password_hint: Some("登录邮箱『设置 → 客户端配置』开启 IMAP 并生成客户端专用密码"),
    },
    ProviderPreset {
        key: "sina",
        domain: "sina.com",
        name: "新浪邮箱",
        imap_host: "imap.sina.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.sina.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.sina.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.sina.com.cn/"),
        app_password_url: Some("https://mail.sina.com.cn/"),
        app_password_hint: Some("登录新浪邮箱『设置 → 客户端 pop/imap/smtp』开启服务并复制客户端授权码"),
    },
    ProviderPreset {
        key: "sina",
        domain: "sina.cn",
        name: "新浪邮箱",
        imap_host: "imap.sina.cn",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.sina.cn",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.sina.cn",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.sina.com.cn/"),
        app_password_url: Some("https://mail.sina.com.cn/"),
        app_password_hint: Some("登录新浪邮箱『设置 → 客户端 pop/imap/smtp』开启服务并复制客户端授权码"),
    },
    ProviderPreset {
        key: "sohu",
        domain: "sohu.com",
        name: "搜狐邮箱",
        imap_host: "imap.sohu.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.sohu.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.sohu.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.sohu.com/"),
        app_password_url: Some("https://mail.sohu.com/"),
        app_password_hint: Some("登录搜狐邮箱『设置 → POP3/SMTP/IMAP』开启 IMAP 并生成独立密码"),
    },
    ProviderPreset {
        key: "139",
        domain: "139.com",
        name: "139 邮箱",
        imap_host: "imap.10086.cn",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.10086.cn",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.10086.cn",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.10086.cn/"),
        app_password_url: Some("https://mail.10086.cn/"),
        app_password_hint: Some("登录中国移动 139 邮箱『设置 → 账户与安全 → POP/IMAP 服务』生成 16 位授权码"),
    },
    ProviderPreset {
        key: "189",
        domain: "189.cn",
        name: "189 邮箱",
        imap_host: "imap.189.cn",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.189.cn",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.189.cn",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.189.cn/"),
        app_password_url: Some("https://mail.189.cn/"),
        app_password_hint: Some("登录中国电信 189 邮箱『设置 → 安全中心 → 默认客户端授权码』开启并复制授权码"),
    },
    ProviderPreset {
        key: "21cn",
        domain: "21cn.com",
        name: "21CN 邮箱",
        imap_host: "imap.21cn.com",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.21cn.com",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.21cn.com",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: Some("https://mail.21cn.com/"),
        app_password_url: Some("https://mail.21cn.com/"),
        app_password_hint: None,
    },
];

fn find_exact_preset(domain: &str) -> Option<&'static ProviderPreset> {
    PRESET_PROVIDERS.iter().find(|p| p.domain == domain)
}

/// 支持精确后缀 + 全球多国家/地区后缀家族通配（如 `outlook.jp`, `hotmail.co.uk`, `live.cn`, `yahoo.co.uk`, `yandex.kz`, `gmx.at` 等）
pub fn lookup_provider_with_source(domain: &str) -> Option<(&'static ProviderPreset, &'static str)> {
    let normalized = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    if normalized.is_empty() || !normalized.contains('.') {
        return None;
    }

    if let Some(exact) = find_exact_preset(&normalized) {
        return Some((exact, "preset"));
    }

    // 1. 微软全球 30+ 国家/地区后缀家族与 M365 默认租户域名
    if normalized.starts_with("outlook.")
        || normalized.starts_with("hotmail.")
        || normalized.starts_with("live.")
        || normalized.starts_with("msn.")
        || normalized.ends_with(".onmicrosoft.com")
    {
        return find_exact_preset("outlook.com").map(|p| (p, "regional_family"));
    }

    // 2. Yahoo 全球地区后缀（注意 yahoo.co.jp 已在精确表单独命中）
    if normalized.starts_with("yahoo.") || normalized.starts_with("ymail.") {
        return find_exact_preset("yahoo.com").map(|p| (p, "regional_family"));
    }

    // 3. AOL 地区后缀
    if normalized.starts_with("aol.") {
        return find_exact_preset("aol.com").map(|p| (p, "regional_family"));
    }

    // 4. Yandex 独联体与国际地区后缀 (yandex.kz / yandex.by / yandex.ua / yandex.uz / yandex.com.tr)
    if normalized.starts_with("yandex.") {
        let target = if normalized.ends_with(".com") {
            "yandex.com"
        } else {
            "yandex.ru"
        };
        return find_exact_preset(target).map(|p| (p, "regional_family"));
    }

    // 5. GMX 德语区与国际后缀 (gmx.at / gmx.ch -> gmx.net; gmx.co.uk / gmx.fr / gmx.es -> gmx.com)
    if normalized.starts_with("gmx.") {
        let target = if matches!(normalized.as_str(), "gmx.at" | "gmx.ch" | "gmx.eu") {
            "gmx.net"
        } else {
            "gmx.com"
        };
        return find_exact_preset(target).map(|p| (p, "regional_family"));
    }

    // 6. Zoho 欧洲/澳洲/印度地区后缀
    if normalized.starts_with("zoho.") || normalized.starts_with("zohomail.") {
        let target = if normalized.ends_with(".cn") || normalized.ends_with(".com.cn") {
            "zohomail.cn"
        } else {
            "zoho.com"
        };
        return find_exact_preset(target).map(|p| (p, "regional_family"));
    }

    None
}

pub fn lookup_provider_by_domain(domain: &str) -> Option<&'static ProviderPreset> {
    lookup_provider_with_source(domain).map(|(p, _)| p)
}

pub fn lookup_provider_by_email(email: &str) -> Option<&'static ProviderPreset> {
    let domain = email.rsplit_once('@')?.1;
    lookup_provider_by_domain(domain)
}

pub fn lookup_provider_by_hint(hint: &str) -> Option<&'static ProviderPreset> {
    let normalized: String = hint
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '_' | '-'))
        .collect();
    let target_domain = match normalized.as_str() {
        "gmail" | "google" | "googleworkspace" | "谷歌" | "谷歌邮箱" => "gmail.com",
        "icloud" | "apple" | "me" | "苹果" | "苹果邮箱" => "icloud.com",
        "yahoo" | "yahoomail" | "雅虎" => "yahoo.com",
        "yahoojp" | "yahoojapan" => "yahoo.co.jp",
        "aol" => "aol.com",
        "mailru" | "mail.ru" | "vkmail" => "mail.ru",
        "yandex" | "yandexmail" => "yandex.com",
        "rambler" => "rambler.ru",
        "gmx" => "gmx.com",
        "webde" | "web.de" => "web.de",
        "zoho" | "zohomail" => "zoho.com",
        "fastmail" => "fastmail.com",
        "aliyun" | "ali" | "阿里云" | "阿里邮箱" => "aliyun.com",
        "qq" | "qqmail" | "qq邮箱" => "qq.com",
        "exmail" | "exmailqq" | "腾讯企业邮" | "腾讯企业邮箱" => return Some(&EXMAIL_QQ_PRESET),
        "qiyealiyun" | "阿里企业邮" | "阿里企业邮箱" => return Some(&QIYE_ALIYUN_PRESET),
        "qiye163" | "网易企业邮" | "网易企业邮箱" => return Some(&QIYE_163_PRESET),
        "feishu" | "lark" | "飞书" | "飞书邮箱" => return Some(&FEISHU_PRESET),
        "foxmail" => "foxmail.com",
        "163" | "163mail" | "163邮箱" => "163.com",
        "126" | "126mail" | "126邮箱" => "126.com",
        "yeah" | "yeahnet" | "网易邮箱" => "yeah.net",
        "88" | "88mail" | "88邮箱" => "88.com",
        "sina" | "新浪" | "新浪邮箱" => "sina.com",
        "sohu" | "搜狐" | "搜狐邮箱" => "sohu.com",
        "139" | "139mail" | "139邮箱" => "139.com",
        "189" | "189mail" | "189邮箱" => "189.cn",
        "21cn" => "21cn.com",
        "outlook" | "hotmail" | "live" | "msn" | "microsoft" | "microsoft365" | "office365"
        | "微软" => "outlook.com",
        _ => return lookup_provider_by_domain(&normalized),
    };
    lookup_provider_by_domain(target_domain)
}

pub fn official_webmail_url(email: &str) -> Option<&'static str> {
    lookup_provider_by_email(email).and_then(|p| p.webmail_url)
}

pub fn default_server_for_protocol(
    preset: &ProviderPreset,
    protocol: ProtocolType,
) -> (&'static str, u16, SecurityMode) {
    match protocol {
        ProtocolType::Pop3 => (preset.pop_host, preset.pop_port, preset.pop_security),
        ProtocolType::Imap | ProtocolType::Graph => {
            (preset.imap_host, preset.imap_port, preset.imap_security)
        }
    }
}

// ======================== 自定义企业域名 DNS MX 智能识别 ========================

/// 根据域名公开 MX 记录主机名映射背后托管的企业邮局（纯函数，便于离线单测）
pub fn match_provider_by_mx_exchange(mx_exchange: &str) -> Option<&'static ProviderPreset> {
    let clean = mx_exchange
        .trim()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    // DoH JSON 中 MX data 形如 "10 mx1.feishu.cn."，取最后一个空白后的主机部分
    let host = clean.split_whitespace().last().unwrap_or(&clean);
    if host.is_empty() {
        return None;
    }

    if host.ends_with(".outlook.com")
        || host.contains(".protection.outlook.")
        || host.ends_with(".office365.com")
    {
        return find_exact_preset("outlook.com");
    }
    if host.ends_with(".google.com")
        || host.ends_with(".googlemail.com")
        || host == "smtp.google.com"
    {
        return find_exact_preset("gmail.com");
    }
    if host.ends_with(".icloud.com") {
        return find_exact_preset("icloud.com");
    }
    if host.contains("exmail.qq.com")
        || host.ends_with(".qq.com")
    {
        return Some(&EXMAIL_QQ_PRESET);
    }
    if host.contains("qiye.aliyun.com")
        || host.ends_with(".hichina.com")
        || host.contains("mxhichina.com")
        || host.ends_with(".aliyun.com")
    {
        return Some(&QIYE_ALIYUN_PRESET);
    }
    if host.ends_with(".feishu.cn") || host.ends_with(".larksuite.com") {
        return Some(&FEISHU_PRESET);
    }
    if host.contains("qiye.163.com")
        || host.contains("qiye163")
        || host.ends_with(".netease.com")
        || host.ends_with("ym.163.com")
    {
        return Some(&QIYE_163_PRESET);
    }
    if host.ends_with(".zoho.com.cn") || host.ends_with(".zohomail.cn") {
        return find_exact_preset("zohomail.cn");
    }
    if host.ends_with(".zoho.com") || host.ends_with(".zoho.eu") || host.ends_with(".zoho.in") {
        return find_exact_preset("zoho.com");
    }
    if host.ends_with(".yandex.net") || host.ends_with(".yandex.ru") {
        return find_exact_preset("yandex.com");
    }
    if host.ends_with(".mail.ru") {
        return find_exact_preset("mail.ru");
    }
    if host.ends_with(".messagingengine.com") {
        return find_exact_preset("fastmail.com");
    }
    if host.ends_with(".yahoodns.net") {
        return find_exact_preset("yahoo.com");
    }
    None
}

fn mx_cache() -> &'static Mutex<HashMap<String, Option<(&'static ProviderPreset, String)>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<(&'static ProviderPreset, String)>>>> =
        OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

async fn query_doh_mx_once(
    url: &str,
    domain: &str,
    proxy: Option<&ProxyConfig>,
) -> Option<Vec<String>> {
    let client = build_http_client(proxy, 2).ok()?;
    let resp = client
        .get(url)
        .query(&[("name", domain), ("type", "MX")])
        .header("Accept", "application/dns-json")
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: Value = resp.json().await.ok()?;
    let answers = body.get("Answer")?.as_array()?;
    let mut out = Vec::new();
    for ans in answers {
        if ans.get("type").and_then(|v| v.as_u64()) == Some(15) {
            if let Some(data) = ans.get("data").and_then(|v| v.as_str()) {
                out.push(data.trim().trim_end_matches('.').to_string());
            }
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// 通过阿里公共 DoH（国内毫秒级直连）与 Cloudflare DoH（海外/代理回退）查询未知自定义企业域名的 MX 托管服务商（带进程级缓存）
pub async fn resolve_provider_via_dns_mx(
    domain: &str,
    proxy: Option<&ProxyConfig>,
) -> Option<(&'static ProviderPreset, String)> {
    let norm = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    if norm.is_empty() || !norm.contains('.') {
        return None;
    }
    if let Ok(guard) = mx_cache().lock() {
        if let Some(cached) = guard.get(&norm) {
            return cached.clone();
        }
    }

    // 优先国内低延迟 AliDNS DoH，未命中时回退 Cloudflare DoH
    let records = match query_doh_mx_once("https://dns.alidns.com/resolve", &norm, None).await {
        Some(r) => Some(r),
        None => query_doh_mx_once("https://cloudflare-dns.com/dns-query", &norm, proxy).await,
    };

    let resolved = records.and_then(|list| {
        for rec in list {
            if let Some(preset) = match_provider_by_mx_exchange(&rec) {
                let host_only = rec
                    .split_whitespace()
                    .last()
                    .unwrap_or(&rec)
                    .trim_end_matches('.')
                    .to_string();
                return Some((preset, host_only));
            }
        }
        None
    });

    if let Ok(mut guard) = mx_cache().lock() {
        if guard.len() > 2048 {
            guard.clear();
        }
        guard.insert(norm, resolved.clone());
    }
    resolved
}

/// 综合解析任意邮箱地址的最佳服务商配置：1) 精确预置 -> 2) 多国地区后缀家族 -> 3) DNS MX 企业邮托管识别
pub async fn resolve_email_provider_smart(
    email: &str,
    proxy: Option<&ProxyConfig>,
) -> Option<ResolvedProviderSuggestion> {
    let domain = email.rsplit_once('@')?.1.trim();
    if domain.is_empty() || !domain.contains('.') {
        return None;
    }
    if let Some((preset, src)) = lookup_provider_with_source(domain) {
        return Some(ResolvedProviderSuggestion {
            preset: preset.clone(),
            source: src,
            matched_mx: None,
        });
    }
    if let Some((preset, mx_host)) = resolve_provider_via_dns_mx(domain, proxy).await {
        return Some(ResolvedProviderSuggestion {
            preset: preset.clone(),
            source: "mx_record",
            matched_mx: Some(mx_host),
        });
    }
    None
}
