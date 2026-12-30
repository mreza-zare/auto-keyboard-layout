use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use clap::{Parser, Subcommand, ValueEnum};
use core_types::{ActionTier, AppConfig, DecisionReason, KeyEvent, Lang, PersianLayoutKind};
use detect::{build_fst_from_tsv, Detector, Lexicon, TechSupplement};
use engine::{app_profile_from_name, simulate_typing};
use guards::{ExceptionStore, GuardContext};
use layout::keymaps::ascii_to_physical;
use serde::Deserialize;

#[derive(Parser)]
#[command(name = "akl", about = "Offline sandbox CLI for auto-keyboard-layout (EN <-> FA)")]
struct Cli {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum CliLang {
    En,
    Fa,
}

impl From<CliLang> for Lang {
    fn from(v: CliLang) -> Self {
        match v {
            CliLang::En => Lang::En,
            CliLang::Fa => Lang::Fa,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum CliLayout {
    Standard,
    Legacy,
}

impl From<CliLayout> for PersianLayoutKind {
    fn from(v: CliLayout) -> Self {
        match v {
            CliLayout::Standard => PersianLayoutKind::Standard,
            CliLayout::Legacy => PersianLayoutKind::Legacy,
        }
    }
}

#[derive(Subcommand)]
enum Command {
    /// Build external CC BY-SA 4.0 FST lexicons from normalized TSV files.
    BuildFst {
        #[arg(long, default_value = "data/en_freq.tsv")]
        en_tsv: PathBuf,
        #[arg(long, default_value = "data/fa_freq.tsv")]
        fa_tsv: PathBuf,
        #[arg(long, default_value = "data/en.fst")]
        en_out: PathBuf,
        #[arg(long, default_value = "data/fa.fst")]
        fa_out: PathBuf,
    },
    /// Inspect per-token decisions for a phrase.
    Test {
        phrase: String,
        #[arg(long, value_enum, default_value = "en")]
        from: CliLang,
        #[arg(long, value_enum, default_value = "standard")]
        layout: CliLayout,
        #[arg(long, default_value = "data/en.fst")]
        en_fst: PathBuf,
        #[arg(long, default_value = "data/fa.fst")]
        fa_fst: PathBuf,
        /// Optional MIT tech-term supplement TSV (defaults to data/en_tech_supplement.tsv if present).
        #[arg(long)]
        tech_supplement: Option<PathBuf>,
    },
    /// Evaluate golden cases, zero-false-positive corpus, user bug regressions, and typing scenarios.
    Eval {
        #[arg(long, default_value = "data/golden_cases.json")]
        golden: PathBuf,
        #[arg(long, default_value = "data/zero_fp_corpus.json")]
        zero_fp: PathBuf,
        #[arg(long, default_value = "data/user_bug_regressions.json")]
        regressions: PathBuf,
        #[arg(long, default_value = "data/typing_scenarios.json")]
        scenarios: PathBuf,
        #[arg(long, default_value = "data/en.fst")]
        en_fst: PathBuf,
        #[arg(long, default_value = "data/fa.fst")]
        fa_fst: PathBuf,
        /// Optional MIT tech-term supplement TSV (defaults to data/en_tech_supplement.tsv if present).
        #[arg(long)]
        tech_supplement: Option<PathBuf>,
    },
    /// Show top real EN x FA collisions from extracted TSV.
    Collisions {
        #[arg(long, default_value_t = 30)]
        top: usize,
        #[arg(long, value_enum, default_value = "standard")]
        layout: CliLayout,
    },
    /// Benchmark decision latency across a varied realistic corpus (gates: avg <= 6.5 us, p99 <= 20 us).
    Bench {
        #[arg(long, default_value_t = 200_000)]
        iters: usize,
        #[arg(long, default_value = "data/en.fst")]
        en_fst: PathBuf,
        #[arg(long, default_value = "data/fa.fst")]
        fa_fst: PathBuf,
        /// Optional MIT tech-term supplement TSV (defaults to data/en_tech_supplement.tsv if present).
        #[arg(long)]
        tech_supplement: Option<PathBuf>,
    },
}

#[derive(Deserialize)]
struct GoldenFile {
    cases: Vec<GoldenCase>,
}

#[derive(Deserialize)]
struct GoldenCase {
    raw: String,
    from: String,
    layout: String,
    expected_tier: String,
    #[serde(default)]
    expected_replacement: Option<String>,
    #[serde(default)]
    expected_reason: Option<String>,
}

#[derive(Deserialize)]
struct ZeroFpFile {
    cases: Vec<ZeroFpCase>,
}

#[derive(Deserialize)]
struct ZeroFpCase {
    raw: String,
    from: String,
    layout: String,
    category: String,
}

#[derive(Deserialize)]
struct UserRegressionFile {
    cases: Vec<UserRegressionCase>,
}

#[derive(Deserialize)]
struct UserRegressionCase {
    id: String,
    status: String,
    app_profile: String,
    title: String,
    start_lang: String,
    layout: String,
    raw_keys: String,
    expected_screen: String,
    max_extra_keys: usize,
}

#[derive(Deserialize)]
struct TypingScenarioFile {
    scenarios: Vec<TypingScenarioCase>,
}

#[derive(Deserialize)]
struct TypingScenarioCase {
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

fn parse_lang(s: &str) -> Result<Lang, String> {
    match s {
        "en" => Ok(Lang::En),
        "fa" => Ok(Lang::Fa),
        other => Err(format!("unknown lang: {other}")),
    }
}

fn parse_layout(s: &str) -> Result<PersianLayoutKind, String> {
    match s {
        "standard" => Ok(PersianLayoutKind::Standard),
        "legacy" => Ok(PersianLayoutKind::Legacy),
        other => Err(format!("unknown layout: {other}")),
    }
}

fn tier_name(t: ActionTier) -> &'static str {
    match t {
        ActionTier::PassThrough => "PassThrough",
        ActionTier::AutoFix => "AutoFix",
        ActionTier::DeferAmbiguous => "DeferAmbiguous",
        ActionTier::OfferTab => "OfferTab",
    }
}

fn reason_name(r: DecisionReason) -> String {
    match r {
        DecisionReason::Guard(s) => format!("Guard({s:?})"),
        other => format!("{other:?}"),
    }
}

fn load_detector(
    en_fst: &Path,
    fa_fst: &Path,
    tech_supplement: Option<&Path>,
) -> Result<Detector, String> {
    let lex = match tech_supplement {
        Some(path) => Lexicon::load_with_supplement(en_fst, fa_fst, Some(path)).map_err(|e| {
            format!(
                "failed to load lexicons ({}, {}, supplement {}): {e}",
                en_fst.display(),
                fa_fst.display(),
                path.display()
            )
        })?,
        None => {
            let base = Lexicon::load_from_paths(en_fst, fa_fst).map_err(|e| {
                format!("failed to load FSTs ({}, {}): {e}", en_fst.display(), fa_fst.display())
            })?;
            let default_path = Path::new("data/en_tech_supplement.tsv");
            match TechSupplement::load_from_tsv(default_path) {
                Ok(supp) => base.with_tech_supplement(supp),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => base,
                Err(e) => {
                    return Err(format!(
                        "failed to load default tech supplement ({}): {e}",
                        default_path.display()
                    ));
                }
            }
        }
    };
    let fa_supp_path = en_fst
        .parent()
        .map(|p| p.join("fa_modern_supplement.tsv"))
        .unwrap_or_else(|| PathBuf::from("data/fa_modern_supplement.tsv"));
    let lex = match TechSupplement::load_from_tsv(&fa_supp_path) {
        Ok(fa_supp) => lex.with_fa_supplement(fa_supp),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => lex,
        Err(e) => {
            return Err(format!(
                "failed to load FA modern supplement ({}): {e}",
                fa_supp_path.display()
            ));
        }
    };
    Ok(Detector::new(lex, AppConfig::default()))
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, String> {
    match cli.cmd {
        Command::BuildFst { en_tsv, fa_tsv, en_out, fa_out } => {
            let en_n = build_fst_from_tsv(&en_tsv, &en_out).map_err(|e| e.to_string())?;
            let fa_n = build_fst_from_tsv(&fa_tsv, &fa_out).map_err(|e| e.to_string())?;
            println!("Built EN FST ({en_n} entries) -> {}", en_out.display());
            println!("Built FA FST ({fa_n} entries) -> {}", fa_out.display());
            Ok(ExitCode::SUCCESS)
        }
        Command::Test { phrase, from, layout, en_fst, fa_fst, tech_supplement } => {
            let det = load_detector(&en_fst, &fa_fst, tech_supplement.as_deref())?;
            let ex = ExceptionStore::new();
            let ctx = GuardContext::default();
            let lang: Lang = from.into();
            let fa_layout: PersianLayoutKind = layout.into();
            println!("{:<18} | {:<14} | {:<28} | {:<14} | {}", "raw", "tier", "reason", "en/fa zipf", "replacement");
            println!("{}", "-".repeat(96));
            for tok in phrase.split_whitespace() {
                let d = det.detect_ascii(tok, lang, fa_layout, &ctx, &ex);
                let zipfs = format!(
                    "{}/{}",
                    d.en_zipf.map_or("-".to_owned(), |v| v.to_string()),
                    d.fa_zipf.map_or("-".to_owned(), |v| v.to_string())
                );
                println!(
                    "{:<18} | {:<14} | {:<28} | {:<14} | {}",
                    tok,
                    tier_name(d.tier),
                    reason_name(d.reason),
                    zipfs,
                    d.replacement.as_deref().unwrap_or("-")
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Eval { golden, zero_fp, regressions, scenarios, en_fst, fa_fst, tech_supplement } => {
            let det = load_detector(&en_fst, &fa_fst, tech_supplement.as_deref())?;
            let ex = ExceptionStore::new();
            let ctx = GuardContext::default();

            let gf: GoldenFile = serde_json::from_str(&fs::read_to_string(&golden).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            let zf: ZeroFpFile = serde_json::from_str(&fs::read_to_string(&zero_fp).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
            let rf: UserRegressionFile =
                serde_json::from_str(&fs::read_to_string(&regressions).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            let sf: TypingScenarioFile =
                serde_json::from_str(&fs::read_to_string(&scenarios).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;

            let mut golden_fail = 0usize;
            for c in &gf.cases {
                let d = det.detect_ascii(&c.raw, parse_lang(&c.from)?, parse_layout(&c.layout)?, &ctx, &ex);
                let got_tier = tier_name(d.tier);
                let got_reason = reason_name(d.reason);
                let ok_tier = got_tier == c.expected_tier;
                let ok_repl = c.expected_replacement.as_deref().map_or(true, |r| d.replacement.as_deref() == Some(r));
                let ok_reason = c.expected_reason.as_deref().map_or(true, |r| got_reason == r);
                if !(ok_tier && ok_repl && ok_reason) {
                    golden_fail += 1;
                    eprintln!(
                        "GOLDEN FAIL: raw={:?} from={} layout={} expected=({}, {:?}, {:?}) got=({}, {:?}, {})",
                        c.raw, c.from, c.layout, c.expected_tier, c.expected_replacement, c.expected_reason,
                        got_tier, d.replacement, got_reason
                    );
                }
            }

            let mut fp_fail = 0usize;
            for c in &zf.cases {
                let d = det.detect_ascii(&c.raw, parse_lang(&c.from)?, parse_layout(&c.layout)?, &ctx, &ex);
                if d.tier == ActionTier::AutoFix {
                    fp_fail += 1;
                    eprintln!(
                        "ZERO-FP FAIL [{}]: raw={:?} -> AutoFix {:?} ({})",
                        c.category, c.raw, d.replacement, reason_name(d.reason)
                    );
                }
            }

            let mut reg_fixed_total = 0usize;
            let mut reg_planned_total = 0usize;
            let mut reg_fail = 0usize;
            let mut total_extra_keys = 0usize;
            for c in &rf.cases {
                let start_lang = parse_lang(&c.start_lang)?;
                let fa_layout = parse_layout(&c.layout)?;
                let app = app_profile_from_name(&c.app_profile)?;
                match c.status.as_str() {
                    "fixed" => {
                        reg_fixed_total += 1;
                        let res = simulate_typing(&c.raw_keys, start_lang, fa_layout, &app, &det, &ex);
                        total_extra_keys += res.extra_keys_used;
                        if res.span_underflow
                            || res.screen != c.expected_screen
                            || res.extra_keys_used > c.max_extra_keys
                        {
                            reg_fail += 1;
                            eprintln!(
                                "USER-REGRESSION FAIL [{}] {}: expected={:?} got={:?} extra_keys={} (max {}) underflow={}",
                                c.id,
                                c.title,
                                c.expected_screen,
                                res.screen,
                                res.extra_keys_used,
                                c.max_extra_keys,
                                res.span_underflow
                            );
                        }
                    }
                    "planned_phase_2" => {
                        reg_planned_total += 1;
                    }
                    other => return Err(format!("{}: unknown regression status: {other}", c.id)),
                }
            }

            let mut scen_active_total = 0usize;
            let mut scen_planned_total = 0usize;
            let mut scen_fail = 0usize;
            for s in &sf.scenarios {
                let start_lang = parse_lang(&s.start_lang)?;
                let fa_layout = parse_layout(&s.layout)?;
                let app = app_profile_from_name(&s.app_profile)?;
                match s.status.as_str() {
                    "active" => {
                        scen_active_total += 1;
                        let res = simulate_typing(&s.raw_keys, start_lang, fa_layout, &app, &det, &ex);
                        total_extra_keys += res.extra_keys_used;
                        let exceeded_af = s.max_auto_fixes.is_some_and(|m| res.auto_fixes > m);
                        if res.span_underflow
                            || res.screen != s.expected_screen
                            || res.extra_keys_used > s.max_extra_keys
                            || exceeded_af
                        {
                            scen_fail += 1;
                            eprintln!(
                                "SCENARIO FAIL [{}][{}] {}: expected={:?} got={:?} extra_keys={} (max {}) auto_fixes={} underflow={}",
                                s.id,
                                s.category,
                                s.title,
                                s.expected_screen,
                                res.screen,
                                res.extra_keys_used,
                                s.max_extra_keys,
                                res.auto_fixes,
                                res.span_underflow
                            );
                        }
                    }
                    "planned_phase_2" => {
                        scen_planned_total += 1;
                    }
                    other => return Err(format!("{}: unknown scenario status: {other}", s.id)),
                }
            }

            println!(
                "Golden: {}/{} passed | Zero-FP: {}/{} clean | User-Regressions: {}/{} fixed ({} planned) | Scenarios: {}/{} active ({} planned) | Extra-Keys: {}",
                gf.cases.len() - golden_fail,
                gf.cases.len(),
                zf.cases.len() - fp_fail,
                zf.cases.len(),
                reg_fixed_total - reg_fail,
                reg_fixed_total,
                reg_planned_total,
                scen_active_total - scen_fail,
                scen_active_total,
                scen_planned_total,
                total_extra_keys
            );
            Ok(if golden_fail == 0 && fp_fail == 0 && reg_fail == 0 && scen_fail == 0 {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        Command::Collisions { top, layout } => {
            let path = match layout {
                CliLayout::Standard => "data/collisions_isiri9147.tsv",
                CliLayout::Legacy => "data/collisions_legacy.tsv",
            };
            let text = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
            let lines: Vec<&str> = text.lines().collect();
            let total = lines.len().saturating_sub(1);
            println!("File: {path} (total: {total})");
            if let Some(hdr) = lines.first() {
                println!("{hdr}");
            }
            for line in lines.iter().skip(1).take(top) {
                println!("{line}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Bench { iters, en_fst, fa_fst, tech_supplement } => {
            if iters == 0 {
                return Err("iters must be >= 1".to_owned());
            }
            let det = load_detector(&en_fst, &fa_fst, tech_supplement.as_deref())?;
            let ex = ExceptionStore::new();
            let ctx = GuardContext::default();
            let raw_samples: [(&str, Lang, PersianLayoutKind); 16] = [
                ("hello", Lang::En, PersianLayoutKind::Standard),
                ("sghl", Lang::En, PersianLayoutKind::Standard),
                ("]x,vd", Lang::En, PersianLayoutKind::Standard),
                ("ldBo,hl", Lang::En, PersianLayoutKind::Standard),
                ("mv,Ci", Lang::En, PersianLayoutKind::Standard),
                ("of", Lang::En, PersianLayoutKind::Standard),
                ("and", Lang::En, PersianLayoutKind::Standard),
                ("fun", Lang::En, PersianLayoutKind::Standard),
                ("leg", Lang::En, PersianLayoutKind::Standard),
                ("docker", Lang::En, PersianLayoutKind::Standard),
                ("salam", Lang::En, PersianLayoutKind::Standard),
                ("https://github.com", Lang::En, PersianLayoutKind::Standard),
                ("sk-Ab9xQ2mZ7pL4vR1w", Lang::En, PersianLayoutKind::Standard),
                ("iPhone", Lang::Fa, PersianLayoutKind::Standard),
                ("\\aj", Lang::En, PersianLayoutKind::Legacy),
                ("v1.2.3", Lang::En, PersianLayoutKind::Standard),
            ];
            let samples: Vec<(Vec<KeyEvent>, Lang, PersianLayoutKind)> = raw_samples
                .iter()
                .map(|&(s, lang, lay)| {
                    let evs = s
                        .chars()
                        .map(|c| {
                            let (code, shift) = ascii_to_physical(c);
                            KeyEvent {
                                code,
                                shift,
                                caps_lock: false,
                                ctrl: false,
                                alt: false,
                                alt_gr: false,
                                is_zwnj: false,
                                timestamp_ms: 0,
                            }
                        })
                        .collect();
                    (evs, lang, lay)
                })
                .collect();

            // Warmup
            for i in 0..5_000 {
                let (evs, lang, lay) = &samples[i % samples.len()];
                let _ = std::hint::black_box(det.detect_events(evs, *lang, *lay, &ctx, &ex));
            }

            let mut timings_ns = Vec::with_capacity(iters);
            for i in 0..iters {
                let (evs, lang, lay) = &samples[i % samples.len()];
                let start = Instant::now();
                let _ = std::hint::black_box(det.detect_events(evs, *lang, *lay, &ctx, &ex));
                timings_ns.push(start.elapsed().as_nanos() as u64);
            }
            let sum_ns: u128 = timings_ns.iter().map(|&t| t as u128).sum();
            let avg_us = (sum_ns as f64) / (iters as f64) / 1000.0;
            timings_ns.sort_unstable();
            let p50_us = timings_ns[iters * 50 / 100] as f64 / 1000.0;
            let p95_us = timings_ns[iters * 95 / 100] as f64 / 1000.0;
            let p99_us = timings_ns[iters * 99 / 100] as f64 / 1000.0;
            println!(
                "iters={iters} avg={avg_us:.3}us p50={p50_us:.3}us p95={p95_us:.3}us p99={p99_us:.3}us"
            );
            Ok(if avg_us <= 6.5 && p99_us <= 20.0 {
                ExitCode::SUCCESS
            } else {
                eprintln!("LATENCY GATE FAILED (limits: avg <= 6.5us, p99 <= 20.0us)");
                ExitCode::FAILURE
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_lang_and_layout_return_err_and_zero_iters_rejected() {
        assert!(parse_lang("xx").is_err());
        assert!(parse_layout("xx").is_err());

        let data_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let missing_supp = PathBuf::from("this_tech_supplement_does_not_exist_12345.tsv");
        let res_eval = run(Cli {
            cmd: Command::Eval {
                golden: data_dir.join("golden_cases.json"),
                zero_fp: data_dir.join("zero_fp_corpus.json"),
                regressions: data_dir.join("user_bug_regressions.json"),
                scenarios: data_dir.join("typing_scenarios.json"),
                en_fst: data_dir.join("en.fst"),
                fa_fst: data_dir.join("fa.fst"),
                tech_supplement: Some(missing_supp),
            },
        });
        let eval_err = res_eval.expect_err("explicit missing --tech-supplement must return Err");
        assert!(
            eval_err.contains("this_tech_supplement_does_not_exist_12345.tsv"),
            "expected error mentioning missing supplement filename, got: {eval_err}"
        );

        let res_bench = run(Cli {
            cmd: Command::Bench {
                iters: 0,
                en_fst: data_dir.join("en.fst"),
                fa_fst: data_dir.join("fa.fst"),
                tech_supplement: None,
            },
        });
        let bench_err = res_bench.expect_err("bench --iters 0 must return Err");
        assert!(
            bench_err.contains("iters"),
            "expected error mentioning iters, got: {bench_err}"
        );
    }
}
