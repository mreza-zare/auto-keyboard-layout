use core_types::{AppConfig, PersianLayoutKind};

use crate::keymaps::{
    FA_LEGACY_SHIFTED, FA_LEGACY_UNSHIFTED, FA_STANDARD_SHIFTED, FA_STANDARD_UNSHIFTED,
    US_SHIFTED, US_UNSHIFTED,
};
use crate::normalize::normalize_fa;

/// Convert a Persian string back to the physical US-QWERTY key sequence for `fa_layout`.
///
/// Preserves `\r`, `\n`, `\t`, and leading/trailing ASCII spaces verbatim by splitting on
/// whitespace/newline boundaries and normalizing + mapping each non-whitespace segment.
/// Maps `Standard` or `Legacy` letters/shifted symbols and `ZWNJ` (`Shift+B` on `Standard`;
/// omitted cleanly on `Legacy` where `Ctrl+Shift+2` has no single US-QWERTY char), and respects
/// `cfg.convert_digits` for Persian digits `۰-۹`.
pub fn convert_fa_str_to_en(input: &str, fa_layout: PersianLayoutKind, cfg: &AppConfig) -> String {
    let mut out = String::with_capacity(input.len());
    let mut seg_start: Option<usize> = None;

    for (idx, ch) in input.char_indices() {
        if matches!(ch, ' ' | '\t' | '\r' | '\n') {
            if let Some(start) = seg_start.take() {
                append_reversed_segment(&mut out, &input[start..idx], fa_layout, cfg);
            }
            out.push(ch);
        } else if seg_start.is_none() {
            seg_start = Some(idx);
        }
    }
    if let Some(start) = seg_start {
        append_reversed_segment(&mut out, &input[start..], fa_layout, cfg);
    }
    out
}

fn append_reversed_segment(
    out: &mut String,
    segment: &str,
    fa_layout: PersianLayoutKind,
    cfg: &AppConfig,
) {
    let norm = normalize_fa(segment);
    for c in norm.chars() {
        if let Some(mapped) = reverse_char(c, fa_layout, cfg.convert_digits) {
            out.push(mapped);
        }
    }
}

fn reverse_char(c: char, fa_layout: PersianLayoutKind, convert_digits: bool) -> Option<char> {
    if ('\u{06f0}'..='\u{06f9}').contains(&c) {
        if !convert_digits {
            return Some(c);
        }
        let digit = (c as u32 - '\u{06f0}' as u32) as u8;
        return Some((b'0' + digit) as char);
    }
    if c == '\u{200c}' {
        return match fa_layout {
            PersianLayoutKind::Standard => Some('B'),
            // Legacy uses Ctrl+Shift+2 which cannot be emitted as a single US-QWERTY char.
            PersianLayoutKind::Legacy => None,
        };
    }

    let (unshifted, shifted) = match fa_layout {
        PersianLayoutKind::Standard => (&FA_STANDARD_UNSHIFTED, &FA_STANDARD_SHIFTED),
        PersianLayoutKind::Legacy => (&FA_LEGACY_UNSHIFTED, &FA_LEGACY_SHIFTED),
    };
    let mut utf8 = [0u8; 4];
    let s = c.encode_utf8(&mut utf8);
    for (idx, entry) in unshifted.iter().enumerate() {
        if *entry == s {
            return Some(US_UNSHIFTED[idx]);
        }
    }
    for (idx, entry) in shifted.iter().enumerate() {
        if *entry == s {
            return Some(US_SHIFTED[idx]);
        }
    }
    Some(c)
}
