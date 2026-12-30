use core_types::{DecodedPair, Lang, ShieldReason};

const COMMON_TLDS: [&str; 18] = [
    ".com", ".org", ".net", ".io", ".dev", ".app", ".ai", ".co", ".ir", ".gov", ".edu", ".me",
    ".rs", ".js", ".ts", ".py", ".md", ".json",
];

#[inline]
fn is_version_literal(s: &str) -> bool {
    let body = s.strip_prefix('v').or_else(|| s.strip_prefix('V')).unwrap_or(s);
    let mut parts = body.split('.');
    let mut count = 0usize;
    for p in parts.by_ref() {
        if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        count += 1;
    }
    count >= 2
}

#[inline]
fn is_hex_literal(s: &str) -> bool {
    s.strip_prefix("0x")
        .or_else(|| s.strip_prefix("0X"))
        .is_some_and(|rest| rest.len() >= 2 && rest.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[inline]
fn is_bare_domain_or_file(s: &str) -> bool {
    let low_ok = |b: u8| b.is_ascii_alphanumeric() || b == b'-' || b == b'.';
    if !s.contains('.') || s.starts_with('.') || s.ends_with('.') || !s.bytes().all(low_ok) {
        return false;
    }
    COMMON_TLDS.iter().any(|tld| {
        s.len() > tld.len()
            && s[s.len() - tld.len()..].eq_ignore_ascii_case(tld)
    })
}

#[inline]
fn has_camel_case(s: &str) -> bool {
    let mut seen_lower = false;
    for b in s.bytes() {
        if b.is_ascii_lowercase() {
            seen_lower = true;
        } else if b.is_ascii_uppercase() && seen_lower {
            return true;
        }
    }
    false
}

#[inline]
fn is_all_caps_acronym(s: &str) -> bool {
    let mut upper = 0usize;
    for b in s.bytes() {
        if b.is_ascii_lowercase() {
            return false;
        }
        if b.is_ascii_uppercase() {
            upper += 1;
        }
    }
    upper >= 2
}

#[inline]
fn has_snake_case(s: &str) -> bool {
    let b = s.as_bytes();
    for i in 1..b.len().saturating_sub(1) {
        if b[i] == b'_' && b[i - 1].is_ascii_alphanumeric() && b[i + 1].is_ascii_alphanumeric() {
            return true;
        }
    }
    false
}

pub fn classify_format_shield(decoded: &DecodedPair, source_lang: Lang) -> Option<ShieldReason> {
    let en = decoded.en.as_str();
    if en.is_empty() {
        return None;
    }

    if en.contains("://") || en.starts_with("www.") {
        return Some(ShieldReason::Url);
    }
    if let Some((host, path)) = en.split_once('/') {
        if !path.is_empty() && is_bare_domain_or_file(host) {
            return Some(ShieldReason::Url);
        }
    }
    if en.contains('@') && en.contains('.') {
        return Some(ShieldReason::Email);
    }
    if (en.len() >= 3 && en.as_bytes()[1] == b':' && (en.as_bytes()[2] == b'\\' || en.as_bytes()[2] == b'/'))
        || (en.starts_with('/') && en[1..].contains('/'))
    {
        return Some(ShieldReason::Path);
    }
    if en.bytes().all(|b| b.is_ascii_digit()) {
        return Some(ShieldReason::DigitsOnly);
    }
    if is_hex_literal(en) {
        return Some(ShieldReason::HexLiteral);
    }
    if is_version_literal(en) {
        return Some(ShieldReason::VersionLiteral);
    }
    if source_lang == Lang::En && is_bare_domain_or_file(en) {
        return Some(ShieldReason::BareDomain);
    }
    None
}

pub fn classify_casing_shield(
    decoded: &DecodedPair,
    source_lang: Lang,
    fa_lexicon_known: bool,
) -> Option<ShieldReason> {
    let en = decoded.en.as_str();
    // Crucial C1 rule: skip EN casing shields on FA -> EN recovery (iPhone, API),
    // and defer them on EN -> FA when Shift-layer keys form a real Persian word.
    if source_lang == Lang::En && !fa_lexicon_known {
        if has_snake_case(en) || has_camel_case(en) {
            return Some(ShieldReason::CodeIdentifier);
        }
        if is_all_caps_acronym(en) {
            return Some(ShieldReason::AllCaps);
        }
    }
    None
}

pub fn classify_token_shield(
    decoded: &DecodedPair,
    source_lang: Lang,
    fa_lexicon_known: bool,
) -> Option<ShieldReason> {
    classify_format_shield(decoded, source_lang)
        .or_else(|| classify_casing_shield(decoded, source_lang, fa_lexicon_known))
}
