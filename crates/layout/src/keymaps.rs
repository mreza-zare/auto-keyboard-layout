use core_types::{KeyCode, PersianLayoutKind};

const ZWNJ: &str = "\u{200c}";
const ZWJ: &str = "\u{200d}";

/// Canonical 47-key US-QWERTY base characters matching `HomiKey` (MIT).
pub const US_UNSHIFTED: [char; 47] = [
    '`', '1', '2', '3', '4', '5', '6', '7', '8', '9', '0', '-', '=',
    'q', 'w', 'e', 'r', 't', 'y', 'u', 'i', 'o', 'p', '[', ']', '\\',
    'a', 's', 'd', 'f', 'g', 'h', 'j', 'k', 'l', ';', '\'',
    'z', 'x', 'c', 'v', 'b', 'n', 'm', ',', '.', '/',
];

pub const US_SHIFTED: [char; 47] = [
    '~', '!', '@', '#', '$', '%', '^', '&', '*', '(', ')', '_', '+',
    'Q', 'W', 'E', 'R', 'T', 'Y', 'U', 'I', 'O', 'P', '{', '}', '|',
    'A', 'S', 'D', 'F', 'G', 'H', 'J', 'K', 'L', ':', '"',
    'Z', 'X', 'C', 'V', 'B', 'N', 'M', '<', '>', '?',
];

/// ISIRI 9147 ("Persian (Standard)" / `00050429`) adapted from `HomiKey` (MIT).
pub const FA_STANDARD_UNSHIFTED: [&str; 47] = [
    ZWJ, "۱", "۲", "۳", "۴", "۵", "۶", "۷", "۸", "۹", "۰", "-", "=",
    "ض", "ص", "ث", "ق", "ف", "غ", "ع", "ه", "خ", "ح", "ج", "چ", "\\",
    "ش", "س", "ی", "ب", "ل", "ا", "ت", "ن", "م", "ک", "گ",
    "ظ", "ط", "ز", "ر", "ذ", "د", "پ", "و", ".", "/",
];

pub const FA_STANDARD_SHIFTED: [&str; 47] = [
    "÷", "!", "\u{066c}", "\u{066b}", "\u{fdfc}", "\u{066a}", "×", "،", "*", ")", "(", "ـ", "+",
    "\u{0652}", "\u{064c}", "\u{064d}", "\u{064b}", "\u{064f}", "\u{0650}", "\u{064e}", "\u{0651}", "]", "[", "}", "{", "|",
    "ؤ", "ئ", "ي", "إ", "أ", "آ", "ة", "»", "«", ":", "؛",
    "ك", "\u{0653}", "ژ", "\u{0670}", ZWNJ, "\u{0654}", "ء", ">", "<", "؟",
];

/// Microsoft Legacy Persian (`00000429`) adapted from `HomiKey` (MIT).
pub const FA_LEGACY_UNSHIFTED: [&str; 47] = [
    ZWJ, "۱", "۲", "۳", "۴", "۵", "۶", "۷", "۸", "۹", "۰", "-", "=",
    "ض", "ص", "ث", "ق", "ف", "غ", "ع", "ه", "خ", "ح", "ج", "چ", "پ",
    "ش", "س", "ی", "ب", "ل", "ا", "ت", "ن", "م", "ک", "گ",
    "ظ", "ط", "ز", "ر", "ذ", "د", "ئ", "و", ".", "/",
];

pub const FA_LEGACY_SHIFTED: [&str; 47] = [
    "÷", "!", "@", "#", "$", "%", "^", "&", "*", ")", "(", "_", "+",
    "\u{064b}", "\u{064c}", "\u{064d}", "ريال", "،", "؛", ",", "]", "[", "\\", "}", "{", "|",
    "\u{064e}", "\u{064f}", "\u{0650}", "\u{0651}", "ۀ", "آ", "ـ", "«", "»", ":", "\"",
    "ة", "ي", "ژ", "ؤ", "إ", "أ", "ء", ">", "<", "؟",
];

const UNMAPPED_KEY_IDX: u8 = u8::MAX;

const fn build_unshifted_idx_table() -> [u8; 128] {
    let mut table = [UNMAPPED_KEY_IDX; 128];
    let mut i = 0;
    while i < US_UNSHIFTED.len() {
        table[US_UNSHIFTED[i] as usize] = i as u8;
        i += 1;
    }
    table
}

const fn build_shifted_idx_table() -> [u8; 128] {
    let mut table = [UNMAPPED_KEY_IDX; 128];
    let mut i = 0;
    while i < US_SHIFTED.len() {
        table[US_SHIFTED[i] as usize] = i as u8;
        i += 1;
    }
    table
}

static US_UNSHIFTED_IDX: [u8; 128] = build_unshifted_idx_table();
static US_SHIFTED_IDX: [u8; 128] = build_shifted_idx_table();

#[inline]
pub fn key_index(c: char) -> Option<usize> {
    let code = c as u32;
    if code < 128 {
        let idx = US_UNSHIFTED_IDX[code as usize];
        if idx != UNMAPPED_KEY_IDX {
            return Some(idx as usize);
        }
    }
    None
}

/// Convert any printable US-QWERTY ASCII char into its base physical key + Shift flag in O(1).
#[inline]
pub fn ascii_to_physical(c: char) -> (KeyCode, bool) {
    if c == ' ' {
        return (KeyCode::Space, false);
    }
    if c == '\t' {
        return (KeyCode::Tab, false);
    }
    if c == '\n' || c == '\r' {
        return (KeyCode::Enter, false);
    }
    let code = c as u32;
    if code < 128 {
        let idx = US_SHIFTED_IDX[code as usize];
        if idx != UNMAPPED_KEY_IDX {
            return (KeyCode::Char(US_UNSHIFTED[idx as usize]), true);
        }
    }
    (KeyCode::Char(c), false)
}

#[inline]
pub fn lookup_en_char_by_idx(idx: usize, effective_upper: bool) -> char {
    if effective_upper {
        US_SHIFTED[idx]
    } else {
        US_UNSHIFTED[idx]
    }
}

#[inline]
pub fn lookup_fa_str_by_idx(idx: usize, shift: bool, layout: PersianLayoutKind) -> &'static str {
    let table = match (layout, shift) {
        (PersianLayoutKind::Standard, false) => &FA_STANDARD_UNSHIFTED,
        (PersianLayoutKind::Standard, true) => &FA_STANDARD_SHIFTED,
        (PersianLayoutKind::Legacy, false) => &FA_LEGACY_UNSHIFTED,
        (PersianLayoutKind::Legacy, true) => &FA_LEGACY_SHIFTED,
    };
    table[idx]
}

#[inline]
pub fn lookup_en_char(base: char, effective_upper: bool) -> char {
    if let Some(idx) = key_index(base) {
        lookup_en_char_by_idx(idx, effective_upper)
    } else if effective_upper {
        base.to_ascii_uppercase()
    } else {
        base
    }
}

#[inline]
pub fn lookup_fa_str(base: char, shift: bool, layout: PersianLayoutKind) -> Option<&'static str> {
    let idx = key_index(base)?;
    Some(lookup_fa_str_by_idx(idx, shift, layout))
}
