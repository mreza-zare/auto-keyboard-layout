use std::collections::HashSet;
use std::fs;
use std::path::Path;

use core_types::{AppConfig, Lang, PersianLayoutKind};
use detect::{Detector, Lexicon};
use engine::{app_profile_from_name, simulate_typing};
use guards::ExceptionStore;
use serde::Deserialize;

#[derive(Deserialize)]
struct UserRegressionArchive {
    schema_version: u32,
    cases: Vec<UserRegressionCase>,
}

#[derive(Deserialize)]
struct UserRegressionCase {
    id: String,
    reported: String,
    status: String,
    app: String,
    app_profile: String,
    title: String,
    start_lang: String,
    layout: String,
    raw_keys: String,
    expected_screen: String,
    max_extra_keys: usize,
}

fn parse_lang(s: &str) -> Lang {
    match s {
        "en" => Lang::En,
        "fa" => Lang::Fa,
        other => panic!("unknown start_lang in user_bug_regressions.json: {other}"),
    }
}

fn parse_layout(s: &str) -> PersianLayoutKind {
    match s {
        "standard" => PersianLayoutKind::Standard,
        "legacy" => PersianLayoutKind::Legacy,
        other => panic!("unknown layout in user_bug_regressions.json: {other}"),
    }
}

#[test]
fn test_user_reported_bug_regression_archive_zero_errors_and_zero_extra_keys() {
    let data_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let archive_path = data_dir.join("user_bug_regressions.json");
    let raw = fs::read_to_string(&archive_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", archive_path.display()));
    let archive: UserRegressionArchive = serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("failed to parse {}: {e}", archive_path.display()));

    assert_eq!(archive.schema_version, 1, "unsupported schema_version");
    assert!(!archive.cases.is_empty(), "regression archive must not be empty");

    // Load real external CC BY-SA 4.0 FSTs + MIT tech supplement (never include_bytes!).
    let lex = Lexicon::load_with_supplement(
        &data_dir.join("en.fst"),
        &data_dir.join("fa.fst"),
        Some(&data_dir.join("en_tech_supplement.tsv")),
    )
    .expect("load external lexicons + tech supplement");
    let detector = Detector::new(lex, AppConfig::default());
    let exceptions = ExceptionStore::new();

    let mut seen_ids = HashSet::new();
    let mut fixed_count = 0usize;
    let mut planned_count = 0usize;

    for case in &archive.cases {
        assert!(!case.id.trim().is_empty(), "case id must not be empty");
        assert!(
            seen_ids.insert(case.id.clone()),
            "duplicate regression case id: {}",
            case.id
        );
        assert!(!case.reported.trim().is_empty(), "{} missing reported date", case.id);
        assert!(!case.app.trim().is_empty(), "{} missing app", case.id);
        assert!(!case.title.trim().is_empty(), "{} missing title", case.id);

        let start_lang = parse_lang(&case.start_lang);
        let fa_layout = parse_layout(&case.layout);
        let app = app_profile_from_name(&case.app_profile)
            .unwrap_or_else(|e| panic!("{}: {e}", case.id));

        match case.status.as_str() {
            "fixed" => {
                fixed_count += 1;
                let res = simulate_typing(
                    &case.raw_keys,
                    start_lang,
                    fa_layout,
                    &app,
                    &detector,
                    &exceptions,
                );
                assert!(
                    !res.span_underflow,
                    "[{}] {} -> DeleteSpan underflowed screen buffer (screen={:?})",
                    case.id, case.title, res.screen
                );
                assert_eq!(
                    res.screen, case.expected_screen,
                    "[{}] {} (app={}) screen mismatch",
                    case.id, case.title, case.app
                );
                assert!(
                    res.extra_keys_used <= case.max_extra_keys,
                    "[{}] {} exceeded friction budget: extra_keys_used={} > max_extra_keys={} (tab_offers={})",
                    case.id,
                    case.title,
                    res.extra_keys_used,
                    case.max_extra_keys,
                    res.tab_offers
                );
            }
            "planned_phase_2" => {
                planned_count += 1;
            }
            other => panic!("{}: unknown status {other:?}", case.id),
        }
    }

    assert!(fixed_count >= 9, "expected seeded fixed user bug regressions");
    assert!(planned_count >= 1, "expected tracked Phase 2 planned regression(s)");
}

#[derive(Deserialize)]
struct TypingScenarioArchive {
    schema_version: u32,
    scenarios: Vec<TypingScenario>,
}

#[derive(Deserialize)]
struct TypingScenario {
    id: String,
    category: String,
    status: String,
    app_profile: String,
    title: String,
    start_lang: String,
    layout: String,
    raw_keys: String,
    expected_screen: String,
    max_extra_keys: usize,
    #[serde(default)]
    max_auto_fixes: Option<usize>,
}

fn load_real_detector() -> Detector {
    let data_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let lex = Lexicon::load_with_supplement(
        &data_dir.join("en.fst"),
        &data_dir.join("fa.fst"),
        Some(&data_dir.join("en_tech_supplement.tsv")),
    )
    .expect("load external lexicons + tech supplement");
    Detector::new(lex, AppConfig::default())
}

#[test]
fn test_bilingual_typing_scenario_catalog_zero_errors_and_zero_extra_keys() {
    let data_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let path = data_dir.join("typing_scenarios.json");
    let raw = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
    let archive: TypingScenarioArchive = serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("failed to parse {}: {e}", path.display()));

    assert_eq!(archive.schema_version, 1, "unsupported schema_version");
    assert!(!archive.scenarios.is_empty(), "scenario archive must not be empty");

    let detector = load_real_detector();
    let exceptions = ExceptionStore::new();

    let mut seen_ids = HashSet::new();
    let mut active_count = 0usize;
    let mut planned_count = 0usize;

    for s in &archive.scenarios {
        assert!(!s.id.trim().is_empty(), "scenario id must not be empty");
        assert!(
            seen_ids.insert(s.id.clone()),
            "duplicate scenario id: {}",
            s.id
        );
        assert!(!s.category.trim().is_empty(), "{} missing category", s.id);
        assert!(!s.title.trim().is_empty(), "{} missing title", s.id);

        let start_lang = parse_lang(&s.start_lang);
        let fa_layout = parse_layout(&s.layout);
        let app = app_profile_from_name(&s.app_profile)
            .unwrap_or_else(|e| panic!("{}: {e}", s.id));

        match s.status.as_str() {
            "active" => {
                active_count += 1;
                let res = simulate_typing(
                    &s.raw_keys,
                    start_lang,
                    fa_layout,
                    &app,
                    &detector,
                    &exceptions,
                );
                assert!(
                    !res.span_underflow,
                    "[{}][{}] {} -> DeleteSpan underflowed screen buffer (screen={:?})",
                    s.id, s.category, s.title, res.screen
                );
                assert_eq!(
                    res.screen, s.expected_screen,
                    "[{}][{}] {} screen mismatch",
                    s.id, s.category, s.title
                );
                assert!(
                    res.extra_keys_used <= s.max_extra_keys,
                    "[{}][{}] {} exceeded friction budget: extra_keys_used={} > max_extra_keys={} (tab_offers={})",
                    s.id,
                    s.category,
                    s.title,
                    res.extra_keys_used,
                    s.max_extra_keys,
                    res.tab_offers
                );
                if let Some(max_af) = s.max_auto_fixes {
                    assert!(
                        res.auto_fixes <= max_af,
                        "[{}][{}] {} triggered unexpected AutoFix: auto_fixes={} > max_auto_fixes={}",
                        s.id, s.category, s.title, res.auto_fixes, max_af
                    );
                }
            }
            "planned_phase_2" => {
                planned_count += 1;
            }
            other => panic!("{}: unknown scenario status {other:?}", s.id),
        }
    }

    assert!(active_count >= 30, "expected broad active scenario coverage");
    assert!(planned_count >= 4, "expected tracked Phase 2 frontier scenarios");
}

#[test]
fn test_friction_meter_counts_tab_helper_key_as_extra_key() {
    let data_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let lex = Lexicon::load_with_supplement(
        &data_dir.join("en.fst"),
        &data_dir.join("fa.fst"),
        Some(&data_dir.join("en_tech_supplement.tsv")),
    )
    .expect("load external lexicons + tech supplement");
    let detector = Detector::new(lex, AppConfig::default());
    let exceptions = ExceptionStore::new();
    let app = app_profile_from_name("standard").unwrap();

    // Short 2-char token 'fd ' triggers OfferTab -> requires 1 extra Tab key.
    let res = simulate_typing(
        "fd ",
        Lang::En,
        PersianLayoutKind::Standard,
        &app,
        &detector,
        &exceptions,
    );
    assert_eq!(res.tab_offers, 1);
    assert_eq!(res.extra_keys_used, 1);
    assert_eq!(res.screen, "بی ");
}
