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

pub fn key_index(c: char) -> Option<usize> {
    US_UNSHIFTED.iter().position(|&u| u == c)
}

/// Convert any printable US-QWERTY ASCII char into its base physical key + Shift flag.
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
    if let Some(pos) = US_SHIFTED.iter().position(|&s| s == c) {
        return (KeyCode::Char(US_UNSHIFTED[pos]), true);
    }
    (KeyCode::Char(c), false)
}

pub fn lookup_en_char(base: char, effective_upper: bool) -> char {
    if let Some(idx) = key_index(base) {
        if effective_upper {
            US_SHIFTED[idx]
        } else {
            US_UNSHIFTED[idx]
        }
    } else if effective_upper {
        base.to_ascii_uppercase()
    } else {
        base
    }
}

pub fn lookup_fa_str(base: char, shift: bool, layout: PersianLayoutKind) -> Option<&'static str> {
    let idx = key_index(base)?;
    let table = match (layout, shift) {
        (PersianLayoutKind::Standard, false) => &FA_STANDARD_UNSHIFTED,
        (PersianLayoutKind::Standard, true) => &FA_STANDARD_SHIFTED,
        (PersianLayoutKind::Legacy, false) => &FA_LEGACY_UNSHIFTED,
        (PersianLayoutKind::Legacy, true) => &FA_LEGACY_SHIFTED,
    };
    Some(table[idx])
}
