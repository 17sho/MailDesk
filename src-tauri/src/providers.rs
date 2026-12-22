use crate::domain::{ProtocolType, SecurityMode};
use serde::{Deserialize, Serialize};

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
}

pub const PRESET_PROVIDERS: &[ProviderPreset] = &[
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
    },
    ProviderPreset {
        key: "yeah",
        domain: "yeah.net",
        name: "网易邮箱",
        imap_host: "imap.yeah.net",
        imap_port: 993,
        imap_security: SecurityMode::Ssl,
        pop_host: "pop.yeah.net",
        pop_port: 995,
        pop_security: SecurityMode::Ssl,
        smtp_host: "smtp.yeah.net",
        smtp_port: 465,
        smtp_security: SecurityMode::Ssl,
        webmail_url: None,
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
        webmail_url: None,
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
    },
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
    },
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
    },
];

pub fn lookup_provider_by_domain(domain: &str) -> Option<&'static ProviderPreset> {
    let normalized = domain.trim().to_ascii_lowercase();
    PRESET_PROVIDERS.iter().find(|p| p.domain == normalized)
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
        "qq" | "qqmail" | "qq邮箱" => "qq.com",
        "foxmail" => "foxmail.com",
        "163" | "163mail" | "163邮箱" => "163.com",
        "126" | "126mail" | "126邮箱" => "126.com",
        "yeah" | "yeahnet" | "网易邮箱" => "yeah.net",
        "88" | "88mail" | "88邮箱" => "88.com",
        "sina" | "新浪" | "新浪邮箱" => "sina.com",
        "outlook" | "hotmail" | "live" | "microsoft" | "microsoft365" | "office365" | "微软" => {
            "outlook.com"
        }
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
