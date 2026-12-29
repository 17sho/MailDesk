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
    hyphenated_otp: Regex,
    alphanum_otp_cue: Regex,
    email_span: Regex,
    url_span: Regex,
    otp_context_cue: Regex,
    false_code_word_before: Regex,
    phone_or_tel_before: Regex,
    us_zip_state_before: Regex,
    unsafe_regex: Regex,
    web_forbidden_blocks: Vec<Regex>,
    text_strip_blocks: Vec<Regex>,
    block_break_tags: Regex,
    active_tags: Regex,
    event_handlers: Regex,
    css_import: Regex,
    css_dangerous: Regex,
    css_url: Regex,
    img_tag: Regex,
    anchor_tag: Regex,
    action_anchor_cue: Regex,
    action_url_cue: Regex,
    noise_anchor_cue: Regex,
    noise_url_cue: Regex,
    attr_pair: Regex,
    html_tag_any: Regex,
    multi_blank: Regex,
}

fn regexes() -> &'static MailRegexes {
    static RE: OnceLock<MailRegexes> = OnceLock::new();
    RE.get_or_init(|| MailRegexes {
        code_4_8: Regex::new(r"\b\d{4,8}\b").unwrap(),
        hyphenated_otp: Regex::new(r"\b(?:\d{3}-\d{3}|\d{4}-\d{4})\b").unwrap(),
        alphanum_otp_cue: Regex::new(
            r"(?i)(?:验证码|校验码|动态码|确认码|安全码|激活码|认证码|code|otp|passcode|pin)\s*(?:为|是|is|:|：)?\s*([A-Z0-9]{5,8})\b",
        )
        .unwrap(),
        email_span: Regex::new(r"(?i)[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,}").unwrap(),
        url_span: Regex::new(r#"(?i)https?://[^\s<>"')）\]]+"#).unwrap(),
        otp_context_cue: Regex::new(
            r"(?i)(?:验证码|校验码|动态码|确认码|安全码|激活码|认证码|识别码|口令|\b(?:verification|verify|otp|passcode|one-time|2fa|mfa|totp|security\s+code|login\s+code|sign-in\s+code|confirmation\s+code|auth(?:entication)?\s+code|access\s+code|reset\s+code|recovery\s+code|your\s+code|code\s+is|pin\s+code|your\s+pin|pin\s+is|one-time\s+pin)\b|(?:^|[^a-z])(?:code|pin)\s*[:：])",
        )
        .unwrap(),
        false_code_word_before: Regex::new(
            r"(?i)(?:zip|postal|area|country|error|status|port|rfc|iso|©|\(c\)|copyright)\s*[:#-]?\s*$",
        )
        .unwrap(),
        phone_or_tel_before: Regex::new(
            r"(?i)(?:tel|telephone|phone|mobile|fax|call|hotline|电话|手机|座机|固话|传真|客服|热线)\s*[:#-]?\s*$|\(\d{2,4}\)\s*$",
        )
        .unwrap(),
        us_zip_state_before: Regex::new(
            r"\b(?:CA|WA|NY|TX|MA|FL|IL|OR|VA|GA|PA|OH|NC|MI|NJ|AZ|CO|UT|NV|DE)\s+$",
        )
        .unwrap(),
        unsafe_regex: Regex::new(r"\([^)]*[+*][^)]*\)[+*{]|\\[1-9]").unwrap(),
        web_forbidden_blocks: [
            "script",
            "iframe",
            "object",
            "applet",
            "audio",
            "video",
            "canvas",
            "svg",
            "template",
            "noscript",
            "title",
        ]
        .into_iter()
        .map(|tag| Regex::new(&format!(r"(?is)<{tag}\b[^>]*>.*?</{tag}\s*>")).unwrap())
        .collect(),
        text_strip_blocks: [
            "script",
            "style",
            "head",
            "title",
            "iframe",
            "object",
            "applet",
            "audio",
            "video",
            "canvas",
            "svg",
            "template",
            "noscript",
        ]
        .into_iter()
        .map(|tag| Regex::new(&format!(r"(?is)<{tag}\b[^>]*>.*?</{tag}\s*>")).unwrap())
        .collect(),
        block_break_tags: Regex::new(r"(?i)</?(?:br|p|div|li|tr|table|h[1-6])\b[^>]*>").unwrap(),
        active_tags: Regex::new(
            r"(?is)</?(?:script|iframe|object|applet|embed|base|link|meta|input|form|frame|frameset|svg|canvas|audio|video|template|noscript|title)\b[^>]*>",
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
        anchor_tag: Regex::new(r"(?is)<a\b([^>]*)>(.*?)</a>").unwrap(),
        action_anchor_cue: Regex::new(
            r"(?i)(?:验证邮箱|确认邮箱|确认并激活|激活账号|激活账户|激活链接|激活地址|验证链接|验证地址|重置链接|完成注册|重置密码|修改密码|确认绑定|点击激活|点击验证|接受邀请|立即验证|一键登录|确认登录|\b(?:verify(?:\s+(?:your\s+)?(?:email|account|address|identity))?|confirm(?:\s+(?:your\s+)?(?:email|account|address|subscription|registration))?|activate(?:\s+(?:your\s+)?account)?|reset\s+(?:your\s+)?password|complete\s+(?:your\s+)?(?:registration|sign\s*-?\s*up)|magic\s+link|sign\s+in\s+to|log\s+in\s+to|accept\s+invit(?:e|ation)|approve\s+(?:sign\s*-?\s*in|login|request))\b)",
        )
        .unwrap(),
        action_url_cue: Regex::new(
            r"(?i)(?:/verify|/confirm|/activate|/validation|/validate|/magic[-_]?(?:link|login|sign[-_]?in)|/reset[-_]?password|/password[-_]?reset|/accept[-_]?invite|/email[-_]?confirmation|[?&](?:verify_?token|confirmation_?token|activation_?code|reset_?token|magic_?token|oobcode|ticket|token|auth_?code|code)=[A-Za-z0-9._~-]{10,})",
        )
        .unwrap(),
        noise_anchor_cue: Regex::new(
            r"(?i)(?:退订|取消订阅|隐私政策|隐私权|服务条款|用户协议|帮助中心|联系我们|在浏览器中查看|网页版查看|了解更多|\b(?:unsubscribe|opt\s*-?\s*out|email\s+preferences|manage\s+preferences|notification\s+settings|privacy(?:\s+policy)?|terms(?:\s+of\s+(?:service|use))?|help\s+center|support|contact\s+us|view\s+in\s+browser|view\s+online|learn\s+more|cookie\s+policy)\b)",
        )
        .unwrap(),
        noise_url_cue: Regex::new(
            r"(?i)(?:unsubscribe|optout|opt-out|preferences|/privacy|/terms|/legal|/help|/support|/feedback|/careers|/pricing|/about|mailto:|javascript:|\.(?:png|jpe?g|gif|svg|webp|ico|css|js|pdf|woff2?)(?:[?#]|$)|^https?://(?:www\.)?(?:twitter\.com|x\.com|facebook\.com|instagram\.com|linkedin\.com|youtube\.com|tiktok\.com|apple\.com/app-store|play\.google\.com)\b)",
        )
        .unwrap(),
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
    html_to_text_inner(html, true)
}

fn html_to_text_inner(html: &str, run_repair: bool) -> String {
    let re = regexes();
    let mut without_blocks = html.to_string();
    for block_re in &re.text_strip_blocks {
        without_blocks = block_re.replace_all(&without_blocks, " ").into_owned();
    }
    let with_breaks = re.block_break_tags.replace_all(&without_blocks, "\n");
    let stripped = re.html_tag_any.replace_all(&with_breaks, "");
    let unescaped = html_unescape(&stripped);
    clean_message_text_inner(&unescaped, run_repair)
}

pub fn clean_message_text(text: &str) -> String {
    clean_message_text_inner(text, true)
}

fn clean_message_text_inner(text: &str, run_repair: bool) -> String {
    let normalized = if run_repair {
        repair_mojibake(text).replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.replace("\r\n", "\n").replace('\r', "\n")
    };
    let lines: Vec<&str> = normalized.lines().map(|l| l.trim_end()).collect();
    let joined = lines.join("\n");
    regexes()
        .multi_blank
        .replace_all(joined.trim(), "\n\n")
        .into_owned()
}

pub fn html_unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut cursor = 0usize;
    let bytes = s.as_bytes();
    while cursor < bytes.len() {
        let Some(rel_amp) = s[cursor..].find('&') else {
            out.push_str(&s[cursor..]);
            break;
        };
        let amp_pos = cursor + rel_amp;
        out.push_str(&s[cursor..amp_pos]);
        let rest = &s[amp_pos + 1..];
        let search_limit = rest.len().min(14);
        // 寻找最近的 ';'（限制实体最大搜索窗口，避免全串扫描）
        if let Some(semi_rel) = rest.as_bytes()[..search_limit]
            .iter()
            .position(|&b| b == b';')
        {
            let entity = &rest[..semi_rel];
            let decoded_char = if let Some(hex_digits) = entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
            {
                if !hex_digits.is_empty()
                    && hex_digits.len() <= 6
                    && hex_digits.bytes().all(|b| b.is_ascii_hexdigit())
                {
                    u32::from_str_radix(hex_digits, 16)
                        .ok()
                        .filter(|&code| code != 0)
                        .and_then(char::from_u32)
                } else {
                    None
                }
            } else if let Some(dec_digits) = entity.strip_prefix('#') {
                if !dec_digits.is_empty()
                    && dec_digits.len() <= 7
                    && dec_digits.bytes().all(|b| b.is_ascii_digit())
                {
                    dec_digits
                        .parse::<u32>()
                        .ok()
                        .filter(|&code| code != 0)
                        .and_then(char::from_u32)
                } else {
                    None
                }
            } else {
                match entity.to_ascii_lowercase().as_str() {
                    "nbsp" => Some(' '),
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "ndash" => Some('–'),
                    "mdash" => Some('—'),
                    "copy" => Some('©'),
                    "reg" => Some('®'),
                    _ => None,
                }
            };
            if let Some(ch) = decoded_char {
                out.push(ch);
                cursor = amp_pos + 1 + semi_rel + 1;
                continue;
            }
        }
        out.push('&');
        cursor = amp_pos + 1;
    }
    out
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

/// 检查紧邻 `-` 前是否为单个独立 ASCII 字母前缀（如 Google `G-582910`、`V-123456`），
/// 严格排除多字母订单号 `ORD-123456`、UUID `a1b2-123456`、下划线标识符 `id_v-123456` 等非验证码前缀。
fn has_single_ascii_alpha_dash_prefix(before_match: &str) -> bool {
    let Some(before_dash) = before_match.strip_suffix('-') else {
        return false;
    };
    let mut rev = before_dash.chars().rev();
    let Some(prefix_ch) = rev.next() else {
        return false;
    };
    if !prefix_ch.is_ascii_alphabetic() {
        return false;
    }
    match rev.next() {
        Some(prev) => {
            !(prev.is_ascii_alphanumeric() || matches!(prev, '-' | '_' | '/' | '.'))
        }
        None => true,
    }
}

/// 判断紧贴英文半角冒号 `:` 的前置上下文是否属于时间 (`10:24`)、IP 端口 (`127.0.0.1:8080`)、
/// 域名端口 (`imap.example.com:9930`) 或 IPv6 (`fe80:abcd:4829` / `::4829`)；
/// 对汉字、独立字母标签或空白（如 `验证码:4829`、`Code:4829`、`PIN:7391`）返回 `false` 予以放行。
fn is_disallowed_colon_prefix(before_match: &str) -> bool {
    let Some(before_colon) = before_match.strip_suffix(':') else {
        return true;
    };
    let Some(prev_ch) = before_colon.chars().next_back() else {
        return true;
    };
    if prev_ch.is_ascii_digit() || prev_ch == ':' {
        return true;
    }
    let before_token = before_colon.trim_end_matches(|c: char| c.is_ascii_alphanumeric());
    if before_token.ends_with(':') {
        return true;
    }
    if prev_ch.is_ascii_alphabetic()
        && before_token
            .strip_suffix('.')
            .and_then(|s| s.chars().next_back())
            .map_or(false, |c| c.is_ascii_alphanumeric())
    {
        return true;
    }
    false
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

            if matches!(next_char, Some('-' | '/' | ':' | '@' | '%')) {
                continue;
            }
            // 紧贴井号/货币符/斜杠/小数点/艾特符/加号一律剔除；
            // 紧贴 '-' 仅放行 5~8 位带单字母前缀验证码（如 Google G-582910 -> 582910）；
            // 紧贴 ':' 仅拒绝数字/多段冒号/域名端口（如 10:24、127.0.0.1:8080），放行 验证码:4829 / Code:4829 / PIN:7391。
            let mut is_single_alpha_prefix = false;
            match prev_char {
                Some('#' | '$' | '¥' | '€' | '/' | '.' | '@' | '+') => continue,
                Some('-') => {
                    if val.len() >= 5 && has_single_ascii_alpha_dash_prefix(&sample[..s]) {
                        is_single_alpha_prefix = true;
                    } else {
                        continue;
                    }
                }
                Some(':') => {
                    if is_disallowed_colon_prefix(&sample[..s]) {
                        continue;
                    }
                }
                _ => {}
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
            let after_same_line_low = after_window
                .split('\n')
                .next()
                .unwrap_or("")
                .trim_start()
                .to_lowercase();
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
            let is_footer_corp_year = !is_single_alpha_prefix
                && val.len() == 4
                && (after_same_line_low.starts_with("google")
                    || after_same_line_low.starts_with("llc")
                    || after_same_line_low.starts_with("inc")
                    || after_same_line_low.starts_with("all rights"));
            if re_set.false_code_word_before.is_match(&before_window)
                || re_set.us_zip_state_before.is_match(&before_window)
                || before_low.contains("©")
                || before_low.contains("copyright")
                || after_same_line_low.starts_with("amphitheatre")
                || after_same_line_low.starts_with("microsoft way")
                || is_footer_corp_year
            {
                continue;
            }

            // 4 位年份段 (1990..=2039) 额外严格校验：若处于英文月份/日期后（如 "Dec 23, 2026"）或离接码关键词过远则剔除
            // 按 Unicode 字符距离计算，避免 UTF-8 中文（3 字节/字）在 32+ 个汉字提示语后被 96 字节阈值误杀
            let min_cue_dist = cue_positions
                .iter()
                .map(|&cp| {
                    let lo = s.min(cp);
                    let hi = s.max(cp);
                    sample[lo..hi].chars().count()
                })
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

        // 支持连字符分段数字验证码（如 123-456 -> 123456、1234-5678 -> 12345678），排除电话号码与日期分段
        for m in re_set.hyphenated_otp.find_iter(&sample) {
            let s = m.start();
            let e = m.end();
            if overlaps_excluded(s, e) {
                continue;
            }
            let prev_char = sample[..s].chars().next_back();
            let next_char = sample[e..].chars().next();
            if matches!(
                prev_char,
                Some('#' | '$' | '¥' | '€' | '-' | '/' | '.' | '@' | '+')
            ) || matches!(next_char, Some('-' | '/' | ':' | '@' | '%'))
            {
                continue;
            }
            if prev_char == Some(':') && is_disallowed_colon_prefix(&sample[..s]) {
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
            let before_low = before_window.to_lowercase();
            if re_set.false_code_word_before.is_match(&before_window)
                || re_set.phone_or_tel_before.is_match(&before_window)
                || re_set.us_zip_state_before.is_match(&before_window)
                || before_low.contains("©")
                || before_low.contains("copyright")
            {
                continue;
            }

            let raw_seg = m.as_str();
            if let Some((left, right)) = raw_seg.split_once('-') {
                if left.len() == 4 && right.len() == 4 {
                    if let (Ok(y1), Ok(y2)) = (left.parse::<u16>(), right.parse::<u16>()) {
                        if (1990..=2039).contains(&y1)
                            && (1990..=2039).contains(&y2)
                            && y2 >= y1
                            && y2 - y1 <= 15
                        {
                            continue;
                        }
                    }
                }
            }

            let min_cue_dist = cue_positions
                .iter()
                .map(|&cp| {
                    let lo = s.min(cp);
                    let hi = s.max(cp);
                    sample[lo..hi].chars().count()
                })
                .min()
                .unwrap_or(usize::MAX);
            if min_cue_dist <= 180 {
                scored_candidates.push((min_cue_dist, s, raw_seg.replace('-', "")));
            }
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

/// 智能提取注册激活链接 / 邮箱确认按钮 / 重置密码 / Magic Link（严格剔除退订、隐私条款、社交媒体与静态资源链接）
pub fn extract_action_links(subject: &str, text_body: &str, html_body: &str) -> Vec<String> {
    let re = regexes();
    let mut scored: Vec<(i32, usize, String)> = Vec::new();
    let subj_has_action_context = re.action_anchor_cue.is_match(subject)
        || subject.to_ascii_lowercase().contains("verify")
        || subject.to_ascii_lowercase().contains("confirm")
        || subject.to_ascii_lowercase().contains("activate")
        || subject.contains("激活")
        || subject.contains("验证")
        || subject.contains("确认")
        || subject.contains("重置");

    // 1. 优先从 HTML <a> 按钮与锚文本语义提取（能精准识别 SendGrid / Mailgun 跳转包装下的真实激活按钮）
    if !html_body.trim().is_empty() {
        let html_sample = if html_body.len() > 200_000 {
            let mut b = 200_000;
            while b > 0 && !html_body.is_char_boundary(b) {
                b -= 1;
            }
            &html_body[..b]
        } else {
            html_body
        };

        for (ord, cap) in re.anchor_tag.captures_iter(html_sample).enumerate() {
            let attr_str = &cap[1];
            let inner_html = &cap[2];
            let mut href = String::new();
            let mut class_or_style = String::new();

            for ac in re.attr_pair.captures_iter(attr_str) {
                let k = ac[1].to_ascii_lowercase();
                let v = ac
                    .get(2)
                    .or_else(|| ac.get(3))
                    .or_else(|| ac.get(4))
                    .map(|m| html_unescape(m.as_str()))
                    .unwrap_or_default();
                if k == "href" {
                    href = v.trim().to_string();
                } else if k == "class" || k == "style" {
                    class_or_style.push(' ');
                    class_or_style.push_str(&v.to_ascii_lowercase());
                }
            }

            if !(href.starts_with("https://") || href.starts_with("http://")) || href.len() < 16 || href.len() > 2048 {
                continue;
            }
            if re.noise_url_cue.is_match(&href) {
                continue;
            }
            let anchor_text = clean_message_text(&re.html_tag_any.replace_all(inner_html, " "));
            let anchor_trimmed = anchor_text.trim();
            if re.noise_anchor_cue.is_match(anchor_trimmed) {
                continue;
            }

            let mut score = 0i32;
            if re.action_anchor_cue.is_match(anchor_trimmed) {
                score += 55;
            }
            if re.action_url_cue.is_match(&href) {
                score += 40;
            }
            if class_or_style.contains("background")
                || class_or_style.contains("btn")
                || class_or_style.contains("button")
            {
                score += 15;
            }
            if subj_has_action_context && score > 0 {
                score += 10;
            }

            if score >= 45 {
                scored.push((score, ord, href));
            }
        }
    }

    // 2. 纯文本补充与回退提取（针对纯文本激活信或邮件底部附带备用激活 URL 的情况，HTML CTA 按钮排序优先级更高且自动去重）
    if !text_body.trim().is_empty() {
        let text_sample = if text_body.len() > MATCH_TEXT_LIMIT {
            let mut b = MATCH_TEXT_LIMIT;
            while b > 0 && !text_body.is_char_boundary(b) {
                b -= 1;
            }
            &text_body[..b]
        } else {
            text_body
        };

        for (ord, m) in re.url_span.find_iter(text_sample).enumerate() {
            let raw_url = m
                .as_str()
                .trim_end_matches(&['.', ',', ';', ')', '>', ']', '"', '\''][..]);
            if raw_url.len() < 18 || raw_url.len() > 2048 || re.noise_url_cue.is_match(raw_url) {
                continue;
            }
            let mut ctx_start = m.start().saturating_sub(140);
            while ctx_start > 0 && !text_sample.is_char_boundary(ctx_start) {
                ctx_start -= 1;
            }
            let before_ctx = &text_sample[ctx_start..m.start()];
            if re.noise_anchor_cue.is_match(before_ctx) {
                continue;
            }

            let mut score = 0i32;
            if re.action_url_cue.is_match(raw_url) {
                score += 45;
            }
            if re.action_anchor_cue.is_match(before_ctx) {
                score += 35;
            }
            if subj_has_action_context && score > 0 {
                score += 10;
            }
            if score >= 45 {
                scored.push((score, ord + 1000, raw_url.to_string()));
            }
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (_, _, link) in scored {
        if seen.insert(link.clone()) {
            out.push(link);
            if out.len() >= 2 {
                break;
            }
        }
    }
    out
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
  background: #ffffff; color: #172033; }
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
    prepare_email_web_document_inner(raw_html, inline_images, remote_images, true)
}

/// 针对已执行过一次 `repair_mojibake` 的入库/解析 HTML 生成沙箱文档，避免二次重复修复乱码
pub fn prepare_email_web_document_pre_repaired(
    raw_html: &str,
    inline_images: &HashMap<String, (String, Vec<u8>)>,
    remote_images: &HashMap<String, (String, Vec<u8>)>,
) -> String {
    prepare_email_web_document_inner(raw_html, inline_images, remote_images, false)
}

fn sanitize_css_data_image_uri(raw_u: &str) -> Option<String> {
    let trimmed = raw_u.trim();
    if trimmed.len() < 12 || !trimmed[..11].eq_ignore_ascii_case("data:image/") {
        return None;
    }
    let Some((header, payload)) = trimmed.split_once(',') else {
        return None;
    };
    let header_low = header.to_ascii_lowercase();
    if header_low.contains("svg")
        || !header
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '/' | ';' | '-' | '+' | '.'))
    {
        return None;
    }
    // 剔除 MIME 折行带来的 \r / \n，严禁出现引号、反斜杠、括号、尖括号或空白以彻底阻断 url("...") 与 style="..." 逃逸
    let mut clean_payload = String::with_capacity(payload.len());
    for ch in payload.chars() {
        if matches!(ch, '\r' | '\n') {
            continue;
        }
        if ch.is_control()
            || ch.is_whitespace()
            || matches!(ch, '"' | '\'' | '\\' | '(' | ')' | '<' | '>' | '`')
        {
            return None;
        }
        clean_payload.push(ch);
    }
    if clean_payload.is_empty() {
        return None;
    }
    Some(format!("{header},{clean_payload}"))
}

fn sanitize_css_fragment(
    css: &str,
    inline_images: &HashMap<String, (String, Vec<u8>)>,
    remote_images: &HashMap<String, (String, Vec<u8>)>,
) -> String {
    let re = regexes();
    let no_import = re.css_import.replace_all(css, "");
    let no_dangerous = re.css_dangerous.replace_all(&no_import, "blocked(");
    re.css_url
        .replace_all(&no_dangerous, |caps: &regex::Captures| {
            let raw_u = caps
                .get(1)
                .or_else(|| caps.get(2))
                .or_else(|| caps.get(3))
                .map(|m| m.as_str().trim())
                .unwrap_or("");
            if let Some(cid) = raw_u
                .strip_prefix("cid:")
                .or_else(|| raw_u.strip_prefix("CID:"))
            {
                let key = cid.trim().trim_matches(&['<', '>'][..]).to_lowercase();
                if let Some((ct, bytes)) = inline_images.get(&key) {
                    if let Some(uri) = data_image_uri(ct, bytes) {
                        return format!("url(\"{uri}\")");
                    }
                }
                "none".to_string()
            } else if let Some(safe_data_uri) = sanitize_css_data_image_uri(raw_u) {
                format!("url(\"{safe_data_uri}\")")
            } else if let Some((ct, bytes)) = remote_images.get(raw_u) {
                if let Some(uri) = data_image_uri(ct, bytes) {
                    return format!("url(\"{uri}\")");
                }
                "none".to_string()
            } else {
                "none".to_string()
            }
        })
        .into_owned()
}

/// 从 `X-Original-To` / `Delivered-To` 等原始邮件头中剥离显示名、`(括号注释)` 与折叠空白，仅提取纯净 `local@domain`
pub fn extract_clean_header_email(raw: &str) -> Option<String> {
    if !raw.contains('@') {
        return None;
    }
    // 1. 剥离引号外的 RFC 5322 (嵌套括号注释) 并折叠控制空白
    let mut no_comments = String::with_capacity(raw.len());
    let mut paren_depth = 0usize;
    let mut in_quotes = false;
    let mut escaped = false;
    for ch in raw.chars() {
        if escaped {
            if paren_depth == 0 {
                no_comments.push(ch);
            }
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            if paren_depth == 0 {
                no_comments.push(ch);
            }
            continue;
        }
        if paren_depth == 0 && ch == '"' {
            in_quotes = !in_quotes;
            no_comments.push(ch);
            continue;
        }
        if !in_quotes {
            if ch == '(' {
                paren_depth += 1;
                continue;
            }
            if ch == ')' && paren_depth > 0 {
                paren_depth -= 1;
                if paren_depth == 0 {
                    no_comments.push(' ');
                }
                continue;
            }
        }
        if paren_depth == 0 {
            if matches!(ch, '\r' | '\n' | '\t') {
                no_comments.push(' ');
            } else {
                no_comments.push(ch);
            }
        }
    }

    // 2. 剥离双引号显示名（保留极罕见的 `"quoted"@domain` 本地部分），防止显示名内伪造 `<trap@evil>` 被优先提取
    let mut no_display_quotes = String::with_capacity(no_comments.len());
    let chars: Vec<char> = no_comments.chars().collect();
    let mut idx = 0usize;
    while idx < chars.len() {
        if chars[idx] == '"' {
            let start = idx;
            idx += 1;
            let mut esc = false;
            while idx < chars.len() {
                if esc {
                    esc = false;
                    idx += 1;
                    continue;
                }
                if chars[idx] == '\\' {
                    esc = true;
                    idx += 1;
                    continue;
                }
                if chars[idx] == '"' {
                    idx += 1;
                    break;
                }
                idx += 1;
            }
            let next_non_ws = chars[idx..].iter().copied().find(|c| !c.is_whitespace());
            if next_non_ws == Some('@') {
                for &c in &chars[start..idx] {
                    if c != '"' && c != '\\' {
                        no_display_quotes.push(c);
                    }
                }
            } else {
                no_display_quotes.push(' ');
            }
        } else {
            no_display_quotes.push(chars[idx]);
            idx += 1;
        }
    }

    // 3. 优先提取引号外尖括号 <...> 中的真实投递地址
    let mut search_slice = no_display_quotes.as_str();
    while let Some(lt) = search_slice.find('<') {
        let after_lt = &search_slice[lt + 1..];
        let Some(gt) = after_lt.find('>') else {
            break;
        };
        let compact: String = after_lt[..gt]
            .chars()
            .filter(|c| !c.is_whitespace() && !c.is_control())
            .collect();
        if let Some(m) = regexes().email_span.find(&compact) {
            return Some(m.as_str().to_ascii_lowercase());
        }
        search_slice = &after_lt[gt + 1..];
    }

    // 4. 无尖括号时匹配纯净 local@domain
    let compact_tokens: Vec<String> = no_display_quotes
        .split([',', ';'])
        .map(|seg| seg.chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect())
        .collect();
    for seg in &compact_tokens {
        if let Some(m) = regexes().email_span.find(seg) {
            return Some(m.as_str().to_ascii_lowercase());
        }
    }
    regexes()
        .email_span
        .find(&no_display_quotes)
        .map(|m| m.as_str().to_ascii_lowercase())
}

fn prepare_email_web_document_inner(
    raw_html: &str,
    inline_images: &HashMap<String, (String, Vec<u8>)>,
    remote_images: &HashMap<String, (String, Vec<u8>)>,
    run_repair: bool,
) -> String {
    let re = regexes();
    let mut step1 = if run_repair {
        repair_mojibake(raw_html)
    } else {
        raw_html.to_string()
    };
    for block_re in &re.web_forbidden_blocks {
        step1 = block_re.replace_all(&step1, "").into_owned();
    }
    let step2 = re.active_tags.replace_all(&step1, "");
    let step3 = re.event_handlers.replace_all(&step2, "");

    // 清理 CSS @import / expression(...) / url(...)，阻断浏览器直接外联与引号逃逸
    let step6 = sanitize_css_fragment(&step3, inline_images, remote_images);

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
                        .map(|s| {
                            let cleaned_style =
                                sanitize_css_fragment(s, inline_images, remote_images);
                            format!(r#" style="{}""#, html_escape(&cleaned_style))
                        })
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
        .and_then(extract_clean_header_email)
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

    let plain_source = parsed.body_text(0).unwrap_or_default();
    let html_source = parsed
        .body_html(0)
        .map(|c| repair_mojibake(&c))
        .unwrap_or_default();

    let text_body = if !plain_source.trim().is_empty() {
        clean_message_text(&plain_source)
    } else if !html_source.trim().is_empty() {
        html_to_text_inner(&html_source, false)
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
    let mut matched_values = extract_matches(&combined, keywords, custom_pattern).unwrap_or_default();
    // multipart/alternative 邮件中 text/plain 常为“请使用支持 HTML 的客户端查看”无码占位文本：
    // 若 html_source 非空，从 html_to_text(&html_source) 补充提取并保序合并去重（优先 subject + text_body）
    if !html_source.trim().is_empty() && !plain_source.trim().is_empty() {
        let html_plain = html_to_text_inner(&html_source, false);
        if !html_plain.trim().is_empty() {
            let html_combined = format!("{subject}\n{html_plain}");
            if let Ok(html_matches) = extract_matches(&html_combined, keywords, custom_pattern) {
                let cap_limit = if custom_pattern.trim().is_empty() {
                    4usize
                } else {
                    usize::MAX
                };
                for m in html_matches {
                    if matched_values.len() >= cap_limit {
                        break;
                    }
                    if !matched_values.iter().any(|ex| ex.eq_ignore_ascii_case(&m)) {
                        matched_values.push(m);
                    }
                }
            }
        }
    }
    let action_links = extract_action_links(&subject, &text_body, &html_source);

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
        action_links,
        attachments,
        raw_eml: if keep_raw { raw.to_vec() } else { Vec::new() },
        eml_path: String::new(),
    })
}
