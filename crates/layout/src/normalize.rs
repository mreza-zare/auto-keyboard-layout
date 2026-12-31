use unicode_normalization::UnicodeNormalization;

/// Fast check: returns `true` when `input` already requires zero normalization
/// (no Arabic variants, no combining marks/diacritics, no tatweel/BiDi/ZW noise,
/// no whitespace, and no leading/trailing/consecutive ZWNJ).
#[inline]
pub fn is_already_clean_fa(input: &str) -> bool {
    let mut prev_zwnj = false;
    let mut first = true;
    for c in input.chars() {
        match c {
            ' ' | '\t' | '\r' | '\n'
            | '\u{0640}'
            | '\u{064b}'..='\u{065f}'
            | '\u{0670}'
            | '\u{064a}'
            | '\u{0649}'
            | '\u{0643}'
            | '\u{0629}'
            | '\u{0623}'
            | '\u{0625}'
            | '\u{0671}'
            | '\u{200b}'
            | '\u{200d}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}' => return false,
            '\u{200c}' => {
                if first || prev_zwnj {
                    return false;
                }
                prev_zwnj = true;
            }
            _ => {
                prev_zwnj = false;
            }
        }
        first = false;
    }
    !prev_zwnj
}

/// Fast-path NFC-safe Persian normalizer preserving internal ZWNJ and hamza letters.
/// - Clean keyboard-decoded Persian words take the single-memcpy fast path (1 allocation, 0 extra passes).
/// - Non-NFC inputs run in a single fused streaming pass (1 allocation, no `tmp` buffer).
/// - Decomposed combining-mark inputs run `nfc()` then compose hamza/maddah identically.
pub fn normalize_fa(input: &str) -> String {
    if is_already_clean_fa(input) {
        return input.to_owned();
    }

    let needs_nfc = input.chars().any(|c| {
        matches!(
            c,
            '\u{0653}'..='\u{0655}' | '\u{0670}' | '\u{064b}'..='\u{0652}' | '\u{0656}'..='\u{065f}'
        )
    });

    if needs_nfc {
        let mut tmp = String::with_capacity(input.len());
        for c in input.nfc() {
            if let Some(m) = map_char(c) {
                tmp.push(m);
            }
        }
        finish_normalized(tmp.chars(), tmp.len())
    } else {
        finish_normalized(input.chars().filter_map(map_char), input.len())
    }
}

fn finish_normalized<I: Iterator<Item = char>>(iter: I, cap_hint: usize) -> String {
    // Compose explicit hamza/maddah sequences that NFC leaves decomposed,
    // strip vowel diacritics, and collapse spaces around ZWNJ in a single pass.
    let mut out = String::with_capacity(cap_hint);
    let mut chars = iter.peekable();
    let mut pending_spaces = 0usize;
    let mut last_was_zwnj = false;
    let mut started = false;

    while let Some(c) = chars.next() {
        let composed = match (c, chars.peek().copied()) {
            ('\u{0647}', Some('\u{0654}')) => {
                chars.next();
                '\u{06c0}' // ه + ٔ -> ۀ
            }
            ('\u{06cc}', Some('\u{0654}')) => {
                chars.next();
                '\u{0626}' // ی + ٔ -> ئ
            }
            ('\u{0627}', Some('\u{0653}')) => {
                chars.next();
                '\u{0622}' // ا + ٓ -> آ
            }
            ('\u{0648}', Some('\u{0654}')) => {
                chars.next();
                '\u{0624}' // و + ٔ -> ؤ
            }
            _ => c,
        };

        if matches!(
            composed,
            '\u{064b}'..='\u{0652}' | '\u{0656}'..='\u{065f}' | '\u{0670}'
        ) {
            continue;
        }

        match composed {
            ' ' | '\t' => {
                if started && !last_was_zwnj {
                    pending_spaces += 1;
                }
            }
            '\u{200c}' => {
                pending_spaces = 0;
                if started && !last_was_zwnj {
                    out.push('\u{200c}');
                    last_was_zwnj = true;
                }
            }
            '\r' | '\n' => {
                pending_spaces = 0;
                last_was_zwnj = false;
            }
            other => {
                if pending_spaces > 0 {
                    for _ in 0..pending_spaces {
                        out.push(' ');
                    }
                    pending_spaces = 0;
                }
                out.push(other);
                started = true;
                last_was_zwnj = false;
            }
        }
    }

    while out.ends_with('\u{200c}') || out.ends_with(' ') || out.ends_with('\t') {
        out.pop();
    }
    out
}

#[inline]
fn map_char(c: char) -> Option<char> {
    match c {
        // Strip tatweel and invisible BiDi/zero-width noise (preserving ZWNJ U+200C).
        '\u{0640}'
        | '\u{200b}'
        | '\u{200d}'
        | '\u{200e}'
        | '\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2066}'..='\u{2069}'
        | '\u{feff}' => None,
        // Arabic -> Persian orthography unification.
        '\u{064a}' | '\u{0649}' => Some('\u{06cc}'), // ي/ى -> ی
        '\u{0643}' => Some('\u{06a9}'),              // ك -> ک
        '\u{0629}' => Some('\u{0647}'),              // ة -> ه
        '\u{0623}' | '\u{0625}' | '\u{0671}' => Some('\u{0627}'), // أ/إ/ٱ -> ا
        other => Some(other),
    }
}

pub fn strip_zwnj(normalized_fa: &str) -> String {
    if !normalized_fa.contains('\u{200c}') {
        return normalized_fa.to_owned();
    }
    let mut out = String::with_capacity(normalized_fa.len());
    for c in normalized_fa.chars() {
        if c != '\u{200c}' {
            out.push(c);
        }
    }
    out
}
