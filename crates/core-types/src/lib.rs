use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PersianLayoutKind {
    Standard,
    Legacy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Lang {
    En,
    Fa,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActionTier {
    PassThrough,
    AutoFix,
    DeferAmbiguous,
    OfferTab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShieldReason {
    PasswordField,
    PasswordManager,
    TerminalContext,
    HighEntropy,
    SeedPhrase,
    Url,
    Email,
    Path,
    CodeIdentifier,
    AllCaps,
    HexLiteral,
    VersionLiteral,
    BareDomain,
    DigitsOnly,
    MixedScript,
    UserException,
    ManualSwitchProtected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeyCode {
    Char(char),
    Oem102,
    Space,
    Tab,
    Enter,
    Backspace,
    Delete,
    Esc,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Home,
    End,
    PageUp,
    PageDown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyEvent {
    pub code: KeyCode,
    pub shift: bool,
    pub caps_lock: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub alt_gr: bool,
    pub is_zwnj: bool,
    pub timestamp_ms: u64,
}

impl KeyEvent {
    pub fn char_key(c: char, shift: bool) -> Self {
        Self {
            code: KeyCode::Char(c),
            shift,
            caps_lock: false,
            ctrl: false,
            alt: false,
            alt_gr: false,
            is_zwnj: false,
            timestamp_ms: 0,
        }
    }
}

/// Decoded views of a physical keystroke sequence across EN and FA layouts.
/// Note: `shift_flags` aligns 1:1 with input key events, NOT with UTF-8 output chars.
#[derive(Debug, Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct DecodedPair {
    pub en: String,
    pub fa: String,
    pub fa_normalized: String,
    pub shift_flags: Vec<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DecisionReason {
    Guard(ShieldReason),
    ExactCollision,
    SingleLangLexiconMatch,
    BorderlineShortWord,
    NoLexiconMatch,
    AlreadyValidSource,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub tier: ActionTier,
    pub target: Option<Lang>,
    pub replacement: Option<String>,
    pub reason: DecisionReason,
    pub en_zipf: Option<u16>,
    pub fa_zipf: Option<u16>,
    pub confidence: Option<f32>,
}

impl Decision {
    pub fn pass_through(
        reason: DecisionReason,
        en_zipf: Option<u16>,
        fa_zipf: Option<u16>,
    ) -> Self {
        Self {
            tier: ActionTier::PassThrough,
            target: None,
            replacement: None,
            reason,
            en_zipf,
            fa_zipf,
            confidence: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DeleteSpan {
    pub utf16_len: usize,
    pub vk_back_count: usize,
}

impl DeleteSpan {
    #[inline]
    pub fn of(text: &str) -> Self {
        Self {
            utf16_len: text.encode_utf16().count(),
            vk_back_count: text.chars().count(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    pub convert_digits: bool,
    pub entropy_threshold_bits: f64,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            convert_digits: false,
            entropy_threshold_bits: 3.5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyConfig {
    pub undo_shift_backspace: bool,
    pub manual_ctrl_shift_space: bool,
    pub manual_pause: bool,
    pub pause_ctrl_alt_p: bool,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            undo_shift_backspace: true,
            manual_ctrl_shift_space: true,
            manual_pause: true,
            pause_ctrl_alt_p: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Phase1Config {
    pub app: AppConfig,
    pub hotkeys: HotkeyConfig,
    pub fa_layout_override: Option<PersianLayoutKind>,
    pub excluded_apps: Vec<String>,
}

impl Default for Phase1Config {
    fn default() -> Self {
        Self {
            app: AppConfig::default(),
            hotkeys: HotkeyConfig::default(),
            fa_layout_override: None,
            excluded_apps: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_preserves_ascii_digits_and_sets_entropy_threshold() {
        let cfg = AppConfig::default();
        assert!(!cfg.convert_digits);
        assert!((cfg.entropy_threshold_bits - 3.5).abs() < 1e-9);
    }

    #[test]
    fn key_event_round_trips_with_oem102_capslock_and_altgr() {
        let ev = KeyEvent {
            code: KeyCode::Oem102,
            shift: true,
            caps_lock: true,
            ctrl: false,
            alt: false,
            alt_gr: true,
            is_zwnj: false,
            timestamp_ms: 1234,
        };
        let json = serde_json::to_string(&ev).expect("serialize KeyEvent");
        let back: KeyEvent = serde_json::from_str(&json).expect("deserialize KeyEvent");
        assert_eq!(ev, back);
    }

    #[test]
    fn decoded_pair_zeroizes_fields_explicitly() {
        let mut pair = DecodedPair {
            en: String::from("secret-token"),
            fa: String::from("رمز"),
            fa_normalized: String::from("رمز"),
            shift_flags: vec![true, false],
        };
        pair.zeroize();
        assert!(pair.en.is_empty());
        assert!(pair.fa.is_empty());
        assert!(pair.fa_normalized.is_empty());
        assert!(pair.shift_flags.is_empty());
    }

    #[test]
    fn delete_span_splits_utf16_and_vk_back_for_emoji_and_zwnj() {
        let emoji = DeleteSpan::of("😀");
        assert_eq!(emoji.utf16_len, 2);
        assert_eq!(emoji.vk_back_count, 1);

        let zwnj_word = DeleteSpan::of("می\u{200c}خوام");
        assert_eq!(zwnj_word.utf16_len, 7);
        assert_eq!(zwnj_word.vk_back_count, 7);

        let p1 = Phase1Config::default();
        assert!(!p1.app.convert_digits);
        assert!(p1.hotkeys.undo_shift_backspace);
        assert!(p1.hotkeys.manual_ctrl_shift_space);
        assert!(p1.hotkeys.manual_pause);
        assert!(p1.hotkeys.pause_ctrl_alt_p);
        assert!(p1.fa_layout_override.is_none());
        assert!(p1.excluded_apps.is_empty());
    }
}
