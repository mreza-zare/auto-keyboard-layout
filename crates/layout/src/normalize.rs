use unicode_normalization::UnicodeNormalization;

/// Fast-path NFC-safe Persian normalizer preserving internal ZWNJ and hamza letters.
/// Avoids heap allocations beyond the single output `String` (no regexes, no HashMap).
pub fn normalize_fa(input: &str) -> String {
    let mut tmp = String::with_capacity(input.len());
    // Fast-path: pure ASCII or already clean Persian skips full NFC iterator overhead.
    let needs_nfc = input.chars().any(|c| {
        matches!(
            c,
            '\u{0653}'..='\u{0655}' | '\u{0670}' | '\u{064b}'..='\u{0652}' | '\u{0656}'..='\u{065f}'
        )
    });
    if needs_nfc {
        for c in input.nfc() {
            push_mapped(&mut tmp, c);
        }
    } else {
        for c in input.chars() {
            push_mapped(&mut tmp, c);
        }
    }

    // Compose explicit hamza/maddah sequences that NFC leaves decomposed,
    // and strip vowel diacritics while collapsing spaces around ZWNJ.
    let mut out = String::with_capacity(tmp.len());
    let mut chars = tmp.chars().peekable();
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
fn push_mapped(buf: &mut String, c: char) {
    match c {
        // Strip tatweel and invisible BiDi/zero-width noise (preserving ZWNJ U+200C).
        '\u{0640}'
        | '\u{200b}'
        | '\u{200d}'
        | '\u{200e}'
        | '\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2066}'..='\u{2069}'
        | '\u{feff}' => {}
        // Arabic -> Persian orthography unification.
        '\u{064a}' | '\u{0649}' => buf.push('\u{06cc}'), // ي/ى -> ی
        '\u{0643}' => buf.push('\u{06a9}'),              // ك -> ک
        '\u{0629}' => buf.push('\u{0647}'),              // ة -> ه
        '\u{0623}' | '\u{0625}' | '\u{0671}' => buf.push('\u{0627}'), // أ/إ/ٱ -> ا
        other => buf.push(other),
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
