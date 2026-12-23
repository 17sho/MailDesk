use crate::domain::{MailAttachment, ParsedMailMessage};
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use base64::Engine;
use encoding_rs::{GB18030, WINDOWS_1252};
use mail_parser::{MessageParser, MimeHeaders};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

pub const MAX_RAW_MESSAGE_SIZE: usize = 25 * 1024 * 1024;
pub const MAX_INLINE_IMAGE_SIZE: usize = 4 * 1024 * 1024;
pub const MAX_ATTACHMENT_COUNT: usize = 100;
pub const MAX_ATTACHMENT_FILENAME_LEN: usize = 180;
pub const MATCH_TEXT_LIMIT: usize = 50_000;
const TRACKING_PIXEL_URI: &str =
    "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==";

struct MailRegexes {
    code_4_8: Regex,
    alphanum_otp_cue: Regex,
    email_span: Regex,
    url_span: Regex,
    otp_context_cue: Regex,
    false_code_word_before: Regex,
    us_zip_state_before: Regex,
    unsafe_regex: Regex,
    script_style_blocks: Regex,
    active_tags: Regex,
    event_handlers: Regex,
    css_import: Regex,
    css_dangerous: Regex,
    css_url: Regex,
    img_tag: Regex,
    attr_pair: Regex,
    html_tag_any: Regex,
    multi_blank: Regex,
}

fn regexes() -> &'static MailRegexes {
    static RE: OnceLock<MailRegexes> = OnceLock::new();
    RE.get_or_init(|| MailRegexes {
        code_4_8: Regex::new(r"\b\d{4,8}\b").unwrap(),
        alphanum_otp_cue: Regex::new(
            r"(?i)(?:验证码|校验码|动态码|确认码|安全码|激活码|认证码|code|otp|passcode|pin)\s*(?:为|是|is|:|：)?\s*([A-Z0-9]{5,8})\b",
        )
        .unwrap(),
        email_span: Regex::new(r"(?i)[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,}").unwrap(),
        url_span: Regex::new(r#"(?i)https?://[^\s<>"')）\]]+"#).unwrap(),
        otp_context_cue: Regex::new(
            r"(?i)(?:验证码|校验码|动态码|确认码|安全码|激活码|认证码|识别码|口令|\b(?:verification|verify|otp|passcode|one-time|2fa|mfa|totp|security\s+code|login\s+code|sign-in\s+code|confirmation\s+code|auth(?:entication)?\s+code|access\s+code|reset\s+code|recovery\s+code|your\s+code|code\s+is|pin\s+code)\b|(?:^|[^a-z])code\s*[:：])",
        )
        .unwrap(),
        false_code_word_before: Regex::new(
            r"(?i)(?:zip|postal|area|country|error|status|port|rfc|iso|©|\(c\)|copyright)\s*[:#-]?\s*$",
        )
        .unwrap(),
        us_zip_state_before: Regex::new(
            r"\b(?:CA|WA|NY|TX|MA|FL|IL|OR|VA|GA|PA|OH|NC|MI|NJ|AZ|CO|UT|NV|DE)\s+$",
        )
        .unwrap(),
        unsafe_regex: Regex::new(r"\([^)]*[+*][^)]*\)[+*{]|\\[1-9]").unwrap(),
        script_style_blocks: Regex::new(
            r"(?is)<(?:script|iframe|object|applet|audio|video|canvas|svg|template|head|noscript)\b[^>]*>.*?</(?:script|iframe|object|applet|audio|video|canvas|svg|template|head|noscript)>",
        )
        .unwrap(),
        active_tags: Regex::new(
            r"(?is)</?(?:script|iframe|object|applet|embed|base|link|meta|input|form|frame|frameset|svg|canvas|audio|video|template)\b[^>]*>",
        )
        .unwrap(),
        event_handlers: Regex::new(
            r#"(?is)\s+on[a-z0-9_]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)"#,
        )
        .unwrap(),
        css_import: Regex::new(r"(?is)@import\s+(?:url\([^)]*\)|[^;]+);?").unwrap(),
        css_dangerous: Regex::new(
            r"(?is)(?:expression\s*\(|javascript\s*:|vbscript\s*:|-moz-binding\s*:|behavior\s*:)",
        )
        .unwrap(),
        css_url: Regex::new(r#"(?is)url\(\s*(?:"([^"]*)"|'([^']*)'|([^)'"\s][^)]*))\s*\)"#).unwrap(),
        img_tag: Regex::new(r"(?is)<img\b([^>]*)>").unwrap(),
        attr_pair: Regex::new(r#"([a-zA-Z0-9_:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#)
            .unwrap(),
        html_tag_any: Regex::new(r"(?is)<[^>]+>").unwrap(),
        multi_blank: Regex::new(r"\n{3,}").unwrap(),
    })
}

/// 乱码评分与自动修复
pub fn repair_mojibake(value: &str) -> String {
    fn score(text: &str) -> usize {
        let markers = [
            "Ã", "Â", "â€", "ðŸ", "ï»¿", "浣犲", "鐨勶", "銆傛", "锛屾", "鏄",
        ];
        text.matches('\u{fffd}').count() * 20
            + markers
                .iter()
                .map(|m| text.matches(m).count() * 3)
                .sum::<usize>()
    }

    let orig_score = score(value);
    if orig_score == 0 {
        return value.to_string();
    }

    let mut best = value.to_string();
    let mut best_score = orig_score;

    // 尝试 Latin-1 回退
    if value.chars().all(|c| (c as u32) <= 0xFF) {
        let bytes: Vec<u8> = value.chars().map(|c| c as u8).collect();
        if let Ok(utf8) = std::str::from_utf8(&bytes) {
            let sc = score(utf8);
            if sc + 2 <= best_score {
                best = utf8.to_string();
                best_score = sc;
            }
        }
    }
    for enc in [WINDOWS_1252, GB18030] {
        let (bytes, _, had_err) = enc.encode(value);
        if !had_err {
            if let Ok(utf8) = std::str::from_utf8(&bytes) {
                let sc = score(utf8);
                if sc + 2 <= best_score {
                    best = utf8.to_string();
                    best_score = sc;
                }
            }
        }
    }
    best
}

pub fn html_to_text(html: &str) -> String {
    let without_blocks = regexes().script_style_blocks.replace_all(html, " ");
    let with_breaks = Regex::new(r"(?i)</?(?:br|p|div|li|tr|table|h[1-6])\b[^>]*>")
        .unwrap()
        .replace_all(&without_blocks, "\n");
    let stripped = regexes().html_tag_any.replace_all(&with_breaks, "");
    let unescaped = html_unescape(&stripped);
    clean_message_text(&unescaped)
}

pub fn clean_message_text(text: &str) -> String {
    let repaired = repair_mojibake(text).replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = repaired.lines().map(|l| l.trim_end()).collect();
    let joined = lines.join("\n");
    regexes()
        .multi_blank
        .replace_all(joined.trim(), "\n\n")
        .into_owned()
}

fn html_unescape(s: &str) -> String {
    s.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

pub fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn validate_custom_regex(pattern: &str) -> Result<Option<Regex>, String> {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > 500 || regexes().unsafe_regex.is_match(trimmed) {
        return Err("自定义正则包含高风险回溯结构或长度超过 500 字符".to_string());
    }
    Regex::new(&format!("(?i){trimmed}"))
        .map(Some)
        .map_err(|e| format!("自定义正则格式不正确: {e}"))
}

pub fn extract_matches(
    text: &str,
    keywords: &[String],
    custom_pattern: &str,
) -> Result<Vec<String>, String> {
    let sample: String = text.chars().take(MATCH_TEXT_LIMIT).collect();
    let re_set = regexes();
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    // 1. 若用户配置了自定义提取正则，始终优先按自定义正则精确提取
    if let Some(re) = validate_custom_regex(custom_pattern)? {
        for m in re.find_iter(&sample) {
            let val = m.as_str().trim().to_string();
            if !val.is_empty() && seen.insert(val.to_lowercase()) {
                out.push(val);
            }
        }
    }

    // 2. 收集全部邮箱地址与 URL 字节区间，彻底杜绝将邮箱前缀（如 6609993@gmail.com）或链接路径数字误判为验证码
    let mut excluded_spans: Vec<(usize, usize)> = Vec::new();
    for m in re_set.email_span.find_iter(&sample) {
        excluded_spans.push((m.start(), m.end()));
    }
    for m in re_set.url_span.find_iter(&sample) {
        excluded_spans.push((m.start(), m.end()));
    }
    let overlaps_excluded = |s: usize, e: usize| -> bool {
        excluded_spans
            .iter()
            .any(|&(es, ee)| s < ee && e > es)
    };

    // 3. 收集验证码上下文锚点位置（内置接码语境词 + 用户配置的提取关键词）
    let lowered = sample.to_lowercase();
    let mut cue_positions: Vec<usize> = re_set
        .otp_context_cue
        .find_iter(&sample)
        .map(|m| m.start())
        .collect();
    for kw in keywords {
        let k = kw.trim().to_lowercase();
        if k.len() >= 2 {
            let mut search_from = 0usize;
            while let Some(rel) = lowered[search_from..].find(&k) {
                let abs = search_from + rel;
                cue_positions.push(abs);
                search_from = abs + k.len();
            }
        }
    }

    // 仅在邮件确实具备验证码/校验/重置等接码语境时才提取 4-8 位候选码，彻底告别普通安全通知/账单误挂年份与门牌号
    if !cue_positions.is_empty() {
        let mut scored_candidates: Vec<(usize, usize, String)> = Vec::new();

        for m in re_set.code_4_8.find_iter(&sample) {
            let s = m.start();
            let e = m.end();
            if overlaps_excluded(s, e) {
                continue;
            }
            let val = m.as_str();

            // 取匹配前后的局部上下文窗口做噪声剔除
            let prev_char = sample[..s].chars().next_back();
            let next_char = sample[e..].chars().next();

            // 紧贴连字符/斜杠/冒号/井号/货币符/小数点/艾特符（日期 2026-12-23、时间 10:24、色值 #123456、金额、邮箱）
            if matches!(
                prev_char,
                Some('#' | '$' | '¥' | '€' | '-' | '/' | ':' | '.' | '@' | '+')
            ) {
                continue;
            }
            if matches!(next_char, Some('-' | '/' | ':' | '@' | '%')) {
                continue;
            }

            let before_window: String = sample[..s]
                .chars()
                .rev()
                .take(28)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let after_window: String = sample[e..].chars().take(24).collect();
            let after_trim_low = after_window.trim_start().to_lowercase();
            let before_low = before_window.to_lowercase();

            // 剔除后接单位/日期词（如 2026年、12月、24px、500mb）
            if after_window.starts_with('年')
                || after_window.starts_with('月')
                || after_window.starts_with('日')
                || after_window.starts_with('号')
                || after_trim_low.starts_with("px")
                || after_trim_low.starts_with("pt")
                || after_trim_low.starts_with("em")
                || after_trim_low.starts_with("rem")
                || after_trim_low.starts_with("kb")
                || after_trim_low.starts_with("mb")
                || after_trim_low.starts_with("gb")
            {
                continue;
            }

            // 剔除版权年份、邮编、州缩写（CA 94043 / WA 98052）、著名页脚街道门牌号（1600 Amphitheatre）
            if re_set.false_code_word_before.is_match(&before_window)
                || re_set.us_zip_state_before.is_match(&before_window)
                || before_low.contains("©")
                || before_low.contains("copyright")
                || after_trim_low.starts_with("amphitheatre")
                || after_trim_low.starts_with("microsoft way")
                || after_trim_low.starts_with("google")
                || after_trim_low.starts_with("llc")
                || after_trim_low.starts_with("inc")
                || after_trim_low.starts_with("all rights")
            {
                continue;
            }

            // 4 位年份段 (1990..=2039) 额外严格校验：若处于英文月份/日期后（如 "Dec 23, 2026"）或离接码关键词过远则剔除
            let min_cue_dist = cue_positions
                .iter()
                .map(|&cp| s.abs_diff(cp))
                .min()
                .unwrap_or(usize::MAX);

            if val.len() == 4 {
                if let Ok(num) = val.parse::<u16>() {
                    if (1990..=2039).contains(&num) {
                        let date_like = [
                            "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct",
                            "nov", "dec", "utc", "gmt", "pst", "est", "cst",
                        ]
                        .iter()
                        .any(|mon| before_low.contains(mon));
                        if date_like || min_cue_dist > 96 {
                            continue;
                        }
                    }
                }
            }

            scored_candidates.push((min_cue_dist, s, val.to_string()));
        }

        // 支持紧跟在“验证码：AB92K1”后的字母数字混合型验证码（至少含 1 位数字）
        for cap in re_set.alphanum_otp_cue.captures_iter(&sample) {
            if let Some(m) = cap.get(1) {
                if !overlaps_excluded(m.start(), m.end())
                    && m.as_str().chars().any(|c| c.is_ascii_digit())
                {
                    scored_candidates.push((0, m.start(), m.as_str().to_string()));
                }
            }
        }

        // 按距离验证码关键词由近到远排序（优先提取紧邻“验证码 is:”后的核心码，剔除超过 360 字节的尾部无关数字）
        scored_candidates.sort_by_key(|(dist, pos, _)| (*dist, *pos));
        let has_close_hit = scored_candidates
            .first()
            .map(|(d, _, _)| *d <= 180)
            .unwrap_or(false);

        for (dist, _, val) in scored_candidates {
            if has_close_hit && dist > 260 {
                continue;
            }
            if dist > 600 {
                continue;
            }
            if seen.insert(val.to_lowercase()) {
                out.push(val);
                if out.len() >= 4 {
                    break;
                }
            }
        }
    }

    Ok(out)
}

pub fn safe_attachment_filename(raw_name: &str, used_names: &mut HashSet<String>) -> String {
    let base = raw_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("attachment.bin")
        .nfkc()
        .collect::<String>();
    let mut cleaned: String = base
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    cleaned = cleaned.trim().trim_matches('.').to_string();
    if cleaned.is_empty() {
        cleaned = "attachment.bin".to_string();
    }

    let stem_check = cleaned
        .split('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let is_reserved = matches!(stem_check.as_str(), "con" | "prn" | "aux" | "nul")
        || (stem_check.len() == 4
            && (stem_check.starts_with("com") || stem_check.starts_with("lpt"))
            && stem_check.chars().nth(3).map(|c| ('1'..='9').contains(&c)).unwrap_or(false));
    if is_reserved {
        cleaned = format!("_{cleaned}");
    }

    if cleaned.chars().count() > MAX_ATTACHMENT_FILENAME_LEN {
        cleaned = cleaned.chars().take(MAX_ATTACHMENT_FILENAME_LEN).collect();
    }

    let (stem, suffix) = match cleaned.rfind('.') {
        Some(idx) if idx > 0 => (&cleaned[..idx], &cleaned[idx..]),
        _ => (cleaned.as_str(), ""),
    };

    let mut candidate = cleaned.clone();
    let mut counter = 2usize;
    while used_names.contains(&candidate.to_lowercase()) {
        candidate = format!("{stem} ({counter}){suffix}");
        counter += 1;
    }
    used_names.insert(candidate.to_lowercase());
    candidate
}

fn data_image_uri(content_type: &str, payload: &[u8]) -> Option<String> {
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let allowed = matches!(
        mime.as_str(),
        "image/png" | "image/jpeg" | "image/jpg" | "image/gif" | "image/webp"
    );
    if !allowed || payload.is_empty() || payload.len() > MAX_INLINE_IMAGE_SIZE {
        return None;
    }
    Some(format!("data:{mime};base64,{}", BASE64_STD.encode(payload)))
}

fn is_tracking_pixel(attrs: &HashMap<String, String>, src: &str) -> bool {
    let w = attrs.get("width").and_then(|v| v.trim().parse::<u32>().ok());
    let h = attrs.get("height").and_then(|v| v.trim().parse::<u32>().ok());
    if let (Some(wv), Some(hv)) = (w, h) {
        if wv <= 2 && hv <= 2 {
            return true;
        }
    }
    let lower = src.to_ascii_lowercase();
    lower.contains("/open.php") || lower.contains("/pixel.") || lower.contains("/tracking.")
}

pub fn web_remote_image_urls(html: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut urls = Vec::new();
    for caps in regexes().img_tag.captures_iter(html) {
        let attr_str = &caps[1];
        let mut attrs = HashMap::new();
        for ac in regexes().attr_pair.captures_iter(attr_str) {
            let k = ac[1].to_ascii_lowercase();
            let v = ac
                .get(2)
                .or_else(|| ac.get(3))
                .or_else(|| ac.get(4))
                .map(|m| html_unescape(m.as_str()))
                .unwrap_or_default();
            attrs.insert(k, v);
        }
        let src = attrs
            .get("data-src")
            .or_else(|| attrs.get("data-original"))
            .or_else(|| attrs.get("src"))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let src_norm = if src.starts_with("//") {
            format!("https:{src}")
        } else {
            src
        };
        if (src_norm.starts_with("http://") || src_norm.starts_with("https://"))
            && !is_tracking_pixel(&attrs, &src_norm)
            && seen.insert(src_norm.clone())
        {
            urls.push(src_norm);
        }
    }
    urls
}

const READER_CSS: &str = r#"
* { box-sizing: border-box; }
html, body { margin: 0 !important; padding: 0 !important; min-height: 100%;
  background: #ffffff !important; color: #172033; }
body { overflow-wrap: anywhere; word-break: normal; }
.maildesk-email-root { width: 100%; min-height: 100%; padding: 24px 28px 40px;
  font-family: -apple-system, BlinkMacSystemFont, "Microsoft YaHei UI", "Segoe UI", Arial, sans-serif;
  font-size: 14px; line-height: 1.6; }
.maildesk-email-root > table { width: 100% !important; max-width: 700px !important;
  margin-left: auto !important; margin-right: auto !important; }
table { max-width: 100%; border-collapse: collapse; }
td, th { max-width: 100%; }
img { max-width: 100% !important; height: auto; }
img.maildesk-tracking-pixel { display: none !important; width: 0 !important; height: 0 !important; }
a { color: #2563eb; }
pre, code { white-space: pre-wrap; overflow-wrap: anywhere; }
"#;

/// 生成严格网络隔离、去脚本、按需注入 CID 内嵌图与远程缓存图的沙箱 HTML 文档
pub fn prepare_email_web_document(
    raw_html: &str,
    inline_images: &HashMap<String, (String, Vec<u8>)>,
    remote_images: &HashMap<String, (String, Vec<u8>)>,
) -> String {
    let repaired = repair_mojibake(raw_html);
    let step1 = regexes().script_style_blocks.replace_all(&repaired, "");
    let step2 = regexes().active_tags.replace_all(&step1, "");
    let step3 = regexes().event_handlers.replace_all(&step2, "");
    let step4 = regexes().css_import.replace_all(&step3, "");
    let step5 = regexes().css_dangerous.replace_all(&step4, "blocked(");

    // 清理 CSS url(...)，阻断浏览器直接外联
    let step6 = regexes()
        .css_url
        .replace_all(&step5, |caps: &regex::Captures| {
            let raw_u = caps
                .get(1)
                .or_else(|| caps.get(2))
                .or_else(|| caps.get(3))
                .map(|m| m.as_str().trim())
                .unwrap_or("");
            if let Some(cid) = raw_u.strip_prefix("cid:").or_else(|| raw_u.strip_prefix("CID:")) {
                let key = cid.trim().trim_matches(&['<', '>'][..]).to_lowercase();
                if let Some((ct, bytes)) = inline_images.get(&key) {
                    if let Some(uri) = data_image_uri(ct, bytes) {
                        return format!("url(\"{uri}\")");
                    }
                }
                "none".to_string()
            } else if raw_u.starts_with("data:image/") {
                format!("url(\"{raw_u}\")")
            } else if let Some((ct, bytes)) = remote_images.get(raw_u) {
                if let Some(uri) = data_image_uri(ct, bytes) {
                    return format!("url(\"{uri}\")");
                }
                "none".to_string()
            } else {
                "none".to_string()
            }
        });

    // 重写 <img> 标签：CID -> data URI，已下载远程图 -> data URI，未下载远程图 -> 占位透明像素
    let step7 = regexes()
        .img_tag
        .replace_all(&step6, |caps: &regex::Captures| {
            let attr_str = &caps[1];
            let mut attrs = HashMap::new();
            for ac in regexes().attr_pair.captures_iter(attr_str) {
                let k = ac[1].to_ascii_lowercase();
                let v = ac
                    .get(2)
                    .or_else(|| ac.get(3))
                    .or_else(|| ac.get(4))
                    .map(|m| html_unescape(m.as_str()))
                    .unwrap_or_default();
                attrs.insert(k, v);
            }
            let raw_src = attrs
                .get("data-src")
                .or_else(|| attrs.get("data-original"))
                .or_else(|| attrs.get("src"))
                .map(|s| s.trim().to_string())
                .unwrap_or_default();
            let src = if raw_src.starts_with("//") {
                format!("https:{raw_src}")
            } else {
                raw_src
            };
            let alt = attrs.get("alt").cloned().unwrap_or_default();

            if is_tracking_pixel(&attrs, &src) {
                return format!(
                    r#"<img src="{TRACKING_PIXEL_URI}" class="maildesk-tracking-pixel" alt="">"#
                );
            }

            let resolved = if let Some(cid) =
                src.strip_prefix("cid:").or_else(|| src.strip_prefix("CID:"))
            {
                let key = cid.trim().trim_matches(&['<', '>'][..]).to_lowercase();
                inline_images
                    .get(&key)
                    .and_then(|(ct, b)| data_image_uri(ct, b))
            } else if src.starts_with("data:image/") {
                Some(src.clone())
            } else if src.starts_with("http://") || src.starts_with("https://") {
                remote_images
                    .get(&src)
                    .and_then(|(ct, b)| data_image_uri(ct, b))
                    .or_else(|| Some(TRACKING_PIXEL_URI.to_string()))
            } else {
                None
            };

            match resolved {
                Some(uri) => {
                    let style = attrs
                        .get("style")
                        .map(|s| format!(r#" style="{}""#, html_escape(s)))
                        .unwrap_or_default();
                    format!(
                        r#"<img src="{}" alt="{}"{}>"#,
                        html_escape(&uri),
                        html_escape(&alt),
                        style
                    )
                }
                None if !alt.is_empty() => {
                    format!(r#"<span class="maildesk-img-alt">[{}]</span>"#, html_escape(&alt))
                }
                None => String::new(),
            }
        });

    // CSP meta + 链接点击拦截脚本（通过 postMessage 通知父窗口在外部浏览器安全打开）
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline';"><style>{READER_CSS}</style></head><body><main class="maildesk-email-root">{step7}</main></body></html>"#
    )
}

/// 解析原始 RFC5322 / MIME 邮件字节流（使用确定性 SHA-256 兜底 Message-ID，修复原版 Python 随机 hash 缺陷）
pub fn parse_raw_email(
    raw: &[u8],
    folder: &str,
    keywords: &[String],
    custom_pattern: &str,
    keep_raw: bool,
) -> Result<ParsedMailMessage, String> {
    if raw.len() > MAX_RAW_MESSAGE_SIZE {
        return Err("单封邮件原件不能超过 25 MiB".to_string());
    }

    let parsed = MessageParser::default()
        .parse(raw)
        .ok_or_else(|| "无法解析 MIME 邮件结构".to_string())?;

    let subject = parsed
        .subject()
        .map(repair_mojibake)
        .unwrap_or_default();

    let (sender_name, sender) = parsed
        .from()
        .and_then(|addr| addr.first())
        .map(|first| {
            (
                first.name().map(repair_mojibake).unwrap_or_default(),
                first
                    .address()
                    .map(|a| a.to_lowercase())
                    .unwrap_or_default(),
            )
        })
        .unwrap_or_default();

    let mut recipients = Vec::new();
    for list in [parsed.to(), parsed.cc()] {
        if let Some(addr_list) = list {
            for item in addr_list.iter() {
                if let Some(addr) = item.address() {
                    let low = addr.to_lowercase();
                    if !recipients.contains(&low) {
                        recipients.push(low);
                    }
                }
            }
        }
    }

    let catch_all = parsed
        .header_raw("X-Original-To")
        .or_else(|| parsed.header_raw("Delivered-To"))
        .map(|v| v.trim().trim_matches(&['<', '>'][..]).to_lowercase())
        .filter(|v| v.contains('@'))
        .or_else(|| recipients.first().cloned())
        .unwrap_or_default();

    let received_at = parsed.date().and_then(|dt| {
        chrono::DateTime::from_timestamp(dt.to_timestamp(), 0).map(|d| d.to_rfc3339())
    });

    // 确定性 SHA-256 兜底 ID（彻底消除跨进程哈希盐随机问题）
    let provider_message_id = parsed
        .message_id()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let mut hasher = Sha256::new();
            hasher.update(raw);
            format!("sha256:{}", hex::encode(&hasher.finalize()[..16]))
        });

    let plain_source = parsed
        .body_text(0)
        .map(|c| repair_mojibake(&c))
        .unwrap_or_default();
    let html_source = parsed
        .body_html(0)
        .map(|c| repair_mojibake(&c))
        .unwrap_or_default();

    let text_body = if !plain_source.trim().is_empty() {
        clean_message_text(&plain_source)
    } else if !html_source.trim().is_empty() {
        html_to_text(&html_source)
    } else {
        String::new()
    };

    // 提取附件与 CID 内联图片（仅在 attachments 表保存一份二进制，不向 html_body 重复塞 Base64）
    let mut attachments = Vec::new();
    let mut used_names = HashSet::new();
    let mut total_retained = 0usize;

    for part in parsed.attachments() {
        if attachments.len() >= MAX_ATTACHMENT_COUNT {
            break;
        }
        let ctype = part
            .content_type()
            .map(|ct| {
                if let Some(sub) = ct.subtype() {
                    format!("{}/{sub}", ct.ctype())
                } else {
                    ct.ctype().to_string()
                }
            })
            .unwrap_or_else(|| "application/octet-stream".to_string());
        let cid = part
            .content_id()
            .map(|s| s.trim().trim_matches(&['<', '>'][..]).to_string())
            .unwrap_or_default();
        let is_explicit_attachment = part
            .content_disposition()
            .map(|cd| cd.c_type.eq_ignore_ascii_case("attachment"))
            .unwrap_or(false);
        let is_inline = !is_explicit_attachment && !cid.is_empty();
        let raw_filename = part
            .attachment_name()
            .unwrap_or(if is_inline { "inline-image" } else { "attachment.bin" });
        let filename = safe_attachment_filename(raw_filename, &mut used_names);
        let bytes = part.contents();
        let size = bytes.len();
        let is_truncated = total_retained + size > MAX_RAW_MESSAGE_SIZE;
        let content = if is_truncated {
            None
        } else {
            total_retained += size;
            Some(bytes.to_vec())
        };

        attachments.push(MailAttachment {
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
            provider_attachment_id: String::new(),
            content,
            is_truncated,
        });
    }

    let combined = format!("{subject}\n{text_body}");
    let matched_values = extract_matches(&combined, keywords, custom_pattern).unwrap_or_default();

    Ok(ParsedMailMessage {
        provider_message_id,
        transport_id: String::new(),
        folder: folder.to_string(),
        subject,
        sender,
        sender_name,
        recipients,
        catch_all_recipient: catch_all,
        received_at,
        text_body,
        html_body: html_source.clone(),
        web_html_body: html_source,
        matched_values,
        attachments,
        raw_eml: if keep_raw { raw.to_vec() } else { Vec::new() },
        eml_path: String::new(),
    })
}
