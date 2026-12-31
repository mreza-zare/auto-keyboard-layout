pub mod decoder;
pub mod keymaps;
pub mod normalize;
pub mod reverse;

pub use decoder::{decode_events, decode_physical_ascii, is_word_boundary_key};
pub use normalize::{is_already_clean_fa, normalize_fa, strip_zwnj};
pub use reverse::convert_fa_str_to_en;

#[cfg(test)]
mod tests {
    use super::*;
    use core_types::{AppConfig, KeyCode, KeyEvent, Lang, PersianLayoutKind};
    use serde_json::Value;

    fn parse_layout(s: &str) -> PersianLayoutKind {
        match s {
            "standard" => PersianLayoutKind::Standard,
            "legacy" => PersianLayoutKind::Legacy,
            other => panic!("unexpected layout: {other}"),
        }
    }

    #[test]
    fn test_vectors_json_layout_and_normalize_cases() {
        let raw = include_str!("../../../data/vectors.json");
        let parsed: Value = serde_json::from_str(raw).expect("parse vectors.json");

        for case in parsed["layout_cases"].as_array().unwrap() {
            let layout = parse_layout(case["layout"].as_str().unwrap());
            let input = case["raw"].as_str().unwrap();
            let expected_en = case["en"].as_str().unwrap();
            let expected_fa = case["fa"].as_str().unwrap();
            let convert_digits = case["convert_digits"].as_bool().unwrap();
            let cfg = AppConfig {
                convert_digits,
                ..AppConfig::default()
            };
            let decoded = decode_physical_ascii(input, layout, &cfg);
            assert_eq!(decoded.en, expected_en, "en mismatch for {input:?} ({layout:?})");
            assert_eq!(decoded.fa, expected_fa, "fa mismatch for {input:?} ({layout:?})");
        }

        for case in parsed["normalize_cases"].as_array().unwrap() {
            let input = case["input"].as_str().unwrap();
            let expected = case["expected"].as_str().unwrap();
            assert_eq!(normalize_fa(input), expected, "normalize mismatch for {input:?}");
        }
    }

    #[test]
    fn test_capslock_affects_en_not_persian_shift_layer() {
        let cfg = AppConfig::default();
        let events: Vec<KeyEvent> = "sghl"
            .chars()
            .map(|c| KeyEvent {
                code: KeyCode::Char(c),
                shift: false,
                caps_lock: true,
                ctrl: false,
                alt: false,
                alt_gr: false,
                is_zwnj: false,
                timestamp_ms: 0,
            })
            .collect();
        let decoded = decode_events(&events, PersianLayoutKind::Standard, &cfg);
        assert_eq!(decoded.en, "SGHL");
        assert_eq!(decoded.fa, "سلام");
    }

    #[test]
    fn test_shift_flags_preserved_for_caseless_persian() {
        let cfg = AppConfig::default();
        let decoded = decode_physical_ascii("iPhone", PersianLayoutKind::Standard, &cfg);
        assert_eq!(decoded.en, "iPhone");
        assert_eq!(decoded.shift_flags, vec![false, true, false, false, false, false]);
    }

    #[test]
    fn test_decode_physical_ascii_handles_shifted_symbols() {
        let cfg = AppConfig::default();
        let url = decode_physical_ascii("https://example.com", PersianLayoutKind::Standard, &cfg);
        assert_eq!(url.en, "https://example.com");
        assert!(url.shift_flags[5]); // ':' is shifted ';'

        let snake = decode_physical_ascii("foo_bar?", PersianLayoutKind::Standard, &cfg);
        assert_eq!(snake.en, "foo_bar?");
        assert!(snake.shift_flags[3]); // '_' is shifted '-'
        assert!(snake.shift_flags[7]); // '?' is shifted '/'
        assert_eq!(snake.fa.chars().last(), Some('؟'));
    }

    #[test]
    fn test_is_word_boundary_key_respects_lang_and_layout() {
        let space_shift = KeyEvent {
            code: KeyCode::Space,
            shift: true,
            caps_lock: false,
            ctrl: false,
            alt: false,
            alt_gr: false,
            is_zwnj: false,
            timestamp_ms: 0,
        };
        assert!(is_word_boundary_key(&space_shift, Lang::En, PersianLayoutKind::Standard));
        assert!(is_word_boundary_key(&space_shift, Lang::Fa, PersianLayoutKind::Legacy));
        assert!(!is_word_boundary_key(&space_shift, Lang::Fa, PersianLayoutKind::Standard));

        let legacy_zwnj = KeyEvent {
            code: KeyCode::Char('2'),
            shift: true,
            caps_lock: false,
            ctrl: true,
            alt: false,
            alt_gr: false,
            is_zwnj: false,
            timestamp_ms: 0,
        };
        assert!(!is_word_boundary_key(&legacy_zwnj, Lang::Fa, PersianLayoutKind::Legacy));
        assert!(is_word_boundary_key(&legacy_zwnj, Lang::En, PersianLayoutKind::Legacy));

        for ch in [',', ';', '\'', '[', ']'] {
            let ev = KeyEvent::char_key(ch, false);
            assert!(!is_word_boundary_key(&ev, Lang::En, PersianLayoutKind::Standard));
            assert!(!is_word_boundary_key(&ev, Lang::Fa, PersianLayoutKind::Legacy));
        }
        assert!(!is_word_boundary_key(
            &KeyEvent::char_key('\\', false),
            Lang::En,
            PersianLayoutKind::Legacy
        ));
    }

    #[test]
    fn test_backslash_unshifted_is_not_boundary_on_standard_or_legacy() {
        let backslash = KeyEvent::char_key('\\', false);
        assert!(!is_word_boundary_key(&backslash, Lang::En, PersianLayoutKind::Standard));
        assert!(!is_word_boundary_key(&backslash, Lang::Fa, PersianLayoutKind::Standard));
        assert!(!is_word_boundary_key(&backslash, Lang::En, PersianLayoutKind::Legacy));
        assert!(!is_word_boundary_key(&backslash, Lang::Fa, PersianLayoutKind::Legacy));

        let pipe = KeyEvent::char_key('\\', true);
        assert!(is_word_boundary_key(&pipe, Lang::En, PersianLayoutKind::Standard));
        assert!(is_word_boundary_key(&pipe, Lang::En, PersianLayoutKind::Legacy));
    }

    #[test]
    fn test_ctrl_alt_non_altgr_skips_letter_except_legacy_zwnj() {
        let cfg = AppConfig::default();
        let ctrl_c = KeyEvent {
            code: KeyCode::Char('c'),
            shift: false,
            caps_lock: false,
            ctrl: true,
            alt: false,
            alt_gr: false,
            is_zwnj: false,
            timestamp_ms: 0,
        };
        let d1 = decode_events(&[ctrl_c], PersianLayoutKind::Standard, &cfg);
        assert!(d1.en.is_empty());
        assert!(d1.fa.is_empty());

        let legacy_zwnj = KeyEvent {
            code: KeyCode::Char('2'),
            shift: true,
            caps_lock: false,
            ctrl: true,
            alt: false,
            alt_gr: false,
            is_zwnj: false,
            timestamp_ms: 0,
        };
        let d2 = decode_events(&[legacy_zwnj], PersianLayoutKind::Legacy, &cfg);
        assert_eq!(d2.fa, "\u{200c}");
    }

    #[test]
    fn test_strip_zwnj_removes_internal_half_space() {
        assert_eq!(strip_zwnj("می\u{200c}خوام"), "میخوام");
        assert_eq!(strip_zwnj("سلام"), "سلام");
    }

    #[test]
    fn test_convert_fa_str_to_en_roundtrips_standard_legacy_and_zwnj() {
        let cfg = AppConfig::default();
        assert_eq!(
            reverse::convert_fa_str_to_en("سلام", PersianLayoutKind::Standard, &cfg),
            "sghl"
        );
        assert_eq!(
            reverse::convert_fa_str_to_en("چطوری", PersianLayoutKind::Standard, &cfg),
            "]x,vd"
        );
        assert_eq!(
            reverse::convert_fa_str_to_en("پشت", PersianLayoutKind::Legacy, &cfg),
            "\\aj"
        );
        assert_eq!(
            reverse::convert_fa_str_to_en("پشت", PersianLayoutKind::Standard, &cfg),
            "maj"
        );
        assert_eq!(
            reverse::convert_fa_str_to_en("می\u{200c}خوام", PersianLayoutKind::Standard, &cfg),
            "ldBo,hl"
        );
        assert_eq!(
            reverse::convert_fa_str_to_en("می\u{200c}خوام", PersianLayoutKind::Legacy, &cfg),
            "ldo,hl"
        );
        // Digits follow cfg.convert_digits
        assert_eq!(
            reverse::convert_fa_str_to_en("۱۲۳۰", PersianLayoutKind::Standard, &cfg),
            "۱۲۳۰"
        );
        let cfg_digits = AppConfig {
            convert_digits: true,
            ..AppConfig::default()
        };
        assert_eq!(
            reverse::convert_fa_str_to_en("۱۲۳۰", PersianLayoutKind::Standard, &cfg_digits),
            "1230"
        );
        // Arabic variant normalization + shifted Persian symbols
        assert_eq!(
            reverse::convert_fa_str_to_en("ياس", PersianLayoutKind::Standard, &cfg),
            "dhs"
        );
        assert_eq!(
            reverse::convert_fa_str_to_en("ژآ؟", PersianLayoutKind::Standard, &cfg),
            "CH?"
        );
        assert_eq!(
            reverse::convert_fa_str_to_en("ريال", PersianLayoutKind::Legacy, &cfg),
            "vdhg"
        );
        assert_eq!(
            reverse::convert_fa_str_to_en("سلام\r\nخوب", PersianLayoutKind::Standard, &cfg),
            "sghl\r\no,f"
        );
        assert_eq!(
            reverse::convert_fa_str_to_en(" سلام\tخوب ", PersianLayoutKind::Standard, &cfg),
            " sghl\to,f "
        );
    }
}
