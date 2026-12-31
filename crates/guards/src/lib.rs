pub mod entropy;
pub mod exceptions;
pub mod seed_tracker;
pub mod token_shields;

pub use entropy::{is_hard_secret_format, is_high_entropy_secret, shannon_entropy_bits};
pub use exceptions::ExceptionStore;
pub use seed_tracker::{SeedStatus, SeedTracker};
pub use token_shields::{classify_casing_shield, classify_format_shield, classify_token_shield};

use core_types::{AppConfig, DecodedPair, Lang, ShieldReason};

#[derive(Debug, Clone, Copy, Default)]
pub struct GuardContext {
    pub is_password_field: bool,
    pub is_password_manager: bool,
    pub is_terminal: bool,
    pub manual_switch_protected: bool,
    pub seed_phrase_window: bool,
}

pub fn check_hard_guards(
    decoded: &DecodedPair,
    source_lang: Lang,
    target_lexicon_known: bool,
    ctx: &GuardContext,
    exceptions: &ExceptionStore,
    cfg: &AppConfig,
) -> Option<ShieldReason> {
    if ctx.is_password_field {
        return Some(ShieldReason::PasswordField);
    }
    if ctx.is_password_manager {
        return Some(ShieldReason::PasswordManager);
    }
    if ctx.manual_switch_protected {
        return Some(ShieldReason::ManualSwitchProtected);
    }
    if ctx.seed_phrase_window {
        return Some(ShieldReason::SeedPhrase);
    }
    if exceptions.contains_normalized(&decoded.en)
        || exceptions.contains_normalized(&decoded.fa_normalized)
    {
        return Some(ShieldReason::UserException);
    }
    // Order: structural formats (Url/Email/Path/etc.) -> unconditional secret formats
    // -> statistical entropy (skipped for verified target-language lexicon words such as
    // EN->FA `می‌خواهم` (`ldBo,hil`) and FA->EN `Multi-Agent`/`Self-host`/`Wouldn't`)
    // -> source-aware casing shields (deferred when FA lexicon matches).
    if let Some(reason) = classify_format_shield(decoded, source_lang) {
        return Some(reason);
    }
    if is_hard_secret_format(&decoded.en) {
        return Some(ShieldReason::HighEntropy);
    }
    if !target_lexicon_known
        && entropy::is_high_entropy_secret_after_hard(&decoded.en, cfg.entropy_threshold_bits)
    {
        return Some(ShieldReason::HighEntropy);
    }
    classify_casing_shield(decoded, source_lang, target_lexicon_known)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_types::PersianLayoutKind;
    use layout::decode_physical_ascii;

    fn dec(raw: &str, layout: PersianLayoutKind) -> DecodedPair {
        decode_physical_ascii(raw, layout, &AppConfig::default())
    }

    #[test]
    fn test_entropy_shield_catches_real_secrets_and_spares_normal_words() {
        let cfg = AppConfig::default();
        for secret in [
            "xK9mP2qR7tW4z",
            "550e8400-e29b-41d4-a716-446655440000",
            "d41d8cd98f00b204e9800998ecf8427e",
            "JBSWY3DPEHPK3PXP",
            "AKIAIOSFODNN7EXAMPLE",
            "sk-Ab9xQ2mZ7pL4vR1w",
            "P@ssw0rd!",
        ] {
            assert!(
                is_high_entropy_secret(secret, cfg.entropy_threshold_bits),
                "expected secret detection for {secret:?}"
            );
        }
        for safe in ["programming", "uncopyrightable", "hello", "سلامتی"] {
            assert!(
                !is_high_entropy_secret(safe, cfg.entropy_threshold_bits),
                "unexpected secret detection for {safe:?}"
            );
        }
    }

    #[test]
    fn test_source_lang_aware_shields_protect_persian_shift_words_and_iphone_api() {
        let cfg = AppConfig::default();
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();

        // EN -> FA Shift-layer words MUST NOT be blocked when FA lexicon knows them
        // (including 8+ char words with Shift+B ZWNJ + comma like می‌خواهم).
        for (raw, layout) in [
            ("ldBo,hl", PersianLayoutKind::Standard),
            ("ldBo,hil", PersianLayoutKind::Standard),
            ("mv,Ci", PersianLayoutKind::Standard),
            ("vCdl", PersianLayoutKind::Standard),
            ("rvHk", PersianLayoutKind::Standard),
            ("lsSgi", PersianLayoutKind::Standard),
        ] {
            assert_eq!(
                check_hard_guards(&dec(raw, layout), Lang::En, true, &ctx, &ex, &cfg),
                None,
                "shift-layer FA word {raw:?} should not be blocked"
            );
        }

        assert_eq!(
            check_hard_guards(&dec("myFunc", PersianLayoutKind::Standard), Lang::En, false, &ctx, &ex, &cfg),
            Some(ShieldReason::CodeIdentifier)
        );
        assert_eq!(
            check_hard_guards(&dec("user_id", PersianLayoutKind::Standard), Lang::En, false, &ctx, &ex, &cfg),
            Some(ShieldReason::CodeIdentifier)
        );
        assert_eq!(
            check_hard_guards(&dec("HTTP", PersianLayoutKind::Standard), Lang::En, false, &ctx, &ex, &cfg),
            Some(ShieldReason::AllCaps)
        );
        assert_eq!(
            check_hard_guards(&dec("iPhone", PersianLayoutKind::Standard), Lang::Fa, false, &ctx, &ex, &cfg),
            None
        );
        assert_eq!(
            check_hard_guards(&dec("API", PersianLayoutKind::Standard), Lang::Fa, false, &ctx, &ex, &cfg),
            None
        );
    }

    #[test]
    fn test_token_shields_url_email_path_hex_version_domain_and_persian_letter_keys() {
        let cfg = AppConfig::default();
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();

        assert_eq!(
            check_hard_guards(&dec("https://example.com", PersianLayoutKind::Standard), Lang::En, false, &ctx, &ex, &cfg),
            Some(ShieldReason::Url)
        );
        assert_eq!(
            check_hard_guards(&dec("example.com/sign", PersianLayoutKind::Standard), Lang::En, false, &ctx, &ex, &cfg),
            Some(ShieldReason::Url)
        );
        assert_eq!(
            check_hard_guards(&dec("user@domain.com", PersianLayoutKind::Standard), Lang::En, false, &ctx, &ex, &cfg),
            Some(ShieldReason::Email)
        );
        assert_eq!(
            check_hard_guards(&dec("C:\\Users\\a\\b.rs", PersianLayoutKind::Standard), Lang::En, false, &ctx, &ex, &cfg),
            Some(ShieldReason::Path)
        );
        assert_eq!(
            check_hard_guards(&dec("0xdeadbeef", PersianLayoutKind::Standard), Lang::En, false, &ctx, &ex, &cfg),
            Some(ShieldReason::HexLiteral)
        );
        assert_eq!(
            check_hard_guards(&dec("v1.2.3", PersianLayoutKind::Standard), Lang::En, false, &ctx, &ex, &cfg),
            Some(ShieldReason::VersionLiteral)
        );
        assert_eq!(
            check_hard_guards(&dec("github.com", PersianLayoutKind::Standard), Lang::En, false, &ctx, &ex, &cfg),
            Some(ShieldReason::BareDomain)
        );
        assert_eq!(
            check_hard_guards(&dec("12345", PersianLayoutKind::Standard), Lang::En, false, &ctx, &ex, &cfg),
            Some(ShieldReason::DigitsOnly)
        );
        for fa_raw in ["]x,vd", "a;g", "'d"] {
            assert_eq!(
                check_hard_guards(&dec(fa_raw, PersianLayoutKind::Standard), Lang::En, false, &ctx, &ex, &cfg),
                None,
                "Persian word {fa_raw:?} must not trigger code shield"
            );
        }
    }

    #[test]
    fn test_exception_store_crud_persistence_and_secret_veto() {
        let cfg = AppConfig::default();
        let mut ex = ExceptionStore::new();
        assert!(!ex.add_manual("   "));
        assert!(ex.add_manual("sghl"));
        assert!(ex.contains_normalized("SGHL"));
        assert!(ex.edit_manual("sghl", "این"));
        assert!(ex.contains_normalized("اين"));
        assert!(!ex.edit_manual("این", ""));

        let tmp = std::env::temp_dir().join("akl_guards_exceptions_test.json");
        ex.save_to_path(&tmp).expect("atomic save");
        let loaded = ExceptionStore::load_from_path(&tmp).expect("reload");
        assert!(loaded.contains_normalized("این"));
        let _ = std::fs::remove_file(&tmp);

        let term = GuardContext { is_terminal: true, ..GuardContext::default() };
        let pw = GuardContext { is_password_field: true, ..GuardContext::default() };
        let seed = GuardContext { seed_phrase_window: true, ..GuardContext::default() };
        let normal = GuardContext::default();

        assert!(!ex.record_auto_exception("hello", &dec("hello", PersianLayoutKind::Standard), Lang::En, false, &term, &cfg));
        assert!(!ex.record_auto_exception("hello", &dec("hello", PersianLayoutKind::Standard), Lang::En, false, &pw, &cfg));
        assert!(!ex.record_auto_exception("abandon", &dec("abandon", PersianLayoutKind::Standard), Lang::En, false, &seed, &cfg));
        assert!(!ex.record_auto_exception("P@ssw0rd!", &dec("P@ssw0rd!", PersianLayoutKind::Standard), Lang::En, false, &normal, &cfg));
        assert!(!ex.record_auto_exception("550e8400-e29b-41d4-a716-446655440000", &dec("550e8400-e29b-41d4-a716-446655440000", PersianLayoutKind::Standard), Lang::En, false, &normal, &cfg));
        assert!(!ex.record_auto_exception("https://a.com", &dec("https://a.com", PersianLayoutKind::Standard), Lang::En, false, &normal, &cfg));
        assert!(!ex.record_auto_exception("MixedCase", &dec("MixedCase", PersianLayoutKind::Standard), Lang::En, false, &normal, &cfg));
        assert!(ex.record_auto_exception("docker", &dec("docker", PersianLayoutKind::Standard), Lang::En, false, &normal, &cfg));
        assert!(ex.contains_normalized("docker"));
        assert!(ex.remove("docker"));
        assert!(!ex.contains_normalized("docker"));
    }

    #[test]
    fn test_record_auto_exception_vetoes_casing_on_fa_source_lang() {
        let cfg = AppConfig::default();
        let mut ex = ExceptionStore::new();
        let normal = GuardContext::default();

        assert!(
            !ex.record_auto_exception(
                "mypass",
                &dec("MyPass", PersianLayoutKind::Standard),
                Lang::Fa,
                false,
                &normal,
                &cfg
            ),
            "camelCase/mixed-case EN token on Lang::Fa must not persist to plaintext exceptions"
        );
        assert!(
            !ex.record_auto_exception(
                "apikey",
                &dec("APIKEY", PersianLayoutKind::Standard),
                Lang::Fa,
                false,
                &normal,
                &cfg
            ),
            "ALL-CAPS EN token on Lang::Fa must not persist to plaintext exceptions"
        );
        assert!(ex.list().is_empty());
    }
}
