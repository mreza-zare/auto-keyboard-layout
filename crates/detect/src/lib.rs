pub mod builder;
pub mod collision;
pub mod supplement;

pub use builder::build_fst_from_tsv;
pub use collision::is_exact_collision;
pub use supplement::TechSupplement;

use std::fs;
use std::io;
use std::path::Path;

use core_types::{
    ActionTier, AppConfig, Decision, DecisionReason, KeyEvent, Lang, PersianLayoutKind,
};
use fst::Map;
use guards::{check_hard_guards, ExceptionStore, GuardContext};
use layout::{decode_events, decode_physical_ascii, strip_zwnj};
use zeroize::Zeroize;

/// External FST-backed EN and FA lexicons loaded from disk (never `include_bytes!`).
/// An optional permissive `TechSupplement` serves strictly as fallback when `en.fst` misses.
pub struct Lexicon {
    en: Map<Vec<u8>>,
    fa: Map<Vec<u8>>,
    tech_supplement: TechSupplement,
}

impl Lexicon {
    pub fn load_from_paths(en_fst: &Path, fa_fst: &Path) -> io::Result<Self> {
        let en_bytes = fs::read(en_fst)?;
        let fa_bytes = fs::read(fa_fst)?;
        let en = Map::new(en_bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let fa = Map::new(fa_bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(Self {
            en,
            fa,
            tech_supplement: TechSupplement::empty(),
        })
    }

    pub fn with_tech_supplement(mut self, supplement: TechSupplement) -> Self {
        self.tech_supplement = supplement;
        self
    }

    /// Load `en.fst`/`fa.fst` plus an optional `TechSupplement` TSV.
    /// `en.fst` remains strictly authoritative; the supplement is queried only when `en.fst` returns `None`.
    pub fn load_with_supplement(
        en_fst: &Path,
        fa_fst: &Path,
        tech_tsv: Option<&Path>,
    ) -> io::Result<Self> {
        let lex = Self::load_from_paths(en_fst, fa_fst)?;
        match tech_tsv {
            Some(path) => {
                let supp = TechSupplement::load_from_tsv(path)?;
                Ok(lex.with_tech_supplement(supp))
            }
            None => Ok(lex),
        }
    }

    #[inline]
    pub fn lookup_en_lower(&self, lower_word: &str) -> Option<u16> {
        self.en
            .get(lower_word.as_bytes())
            .map(|v| v as u16)
            .or_else(|| self.tech_supplement.lookup_lower(lower_word))
    }

    #[inline]
    fn lookup_en_any_case(&self, word: &str) -> Option<u16> {
        if word.is_ascii() && word.len() <= 64 {
            let mut buf = [0u8; 64];
            for (i, b) in word.bytes().enumerate() {
                buf[i] = b.to_ascii_lowercase();
            }
            let lower = std::str::from_utf8(&buf[..word.len()]).ok();
            let res = self
                .en
                .get(&buf[..word.len()])
                .map(|v| v as u16)
                .or_else(|| lower.and_then(|s| self.tech_supplement.lookup_lower(s)));
            buf.zeroize();
            return res;
        }
        let mut low = word.to_ascii_lowercase();
        let res = self
            .en
            .get(low.as_bytes())
            .map(|v| v as u16)
            .or_else(|| self.tech_supplement.lookup_lower(&low));
        low.zeroize();
        res
    }

    /// Lookup an already-normalized Persian word, falling back to a ZWNJ-stripped key
    /// when `U+200C` is present (handles subtitle corpora such as OpenSubtitles `fa_50k.txt`).
    #[inline]
    pub fn lookup_fa_normalized(&self, norm_word: &str) -> Option<u16> {
        if let Some(v) = self.fa.get(norm_word.as_bytes()) {
            return Some(v as u16);
        }
        if norm_word.contains('\u{200c}') {
            let stripped = strip_zwnj(norm_word);
            return self.fa.get(stripped.as_bytes()).map(|v| v as u16);
        }
        None
    }
}

pub struct Detector {
    lexicon: Lexicon,
    cfg: AppConfig,
}

impl Detector {
    pub fn new(lexicon: Lexicon, cfg: AppConfig) -> Self {
        Self { lexicon, cfg }
    }

    pub fn lexicon(&self) -> &Lexicon {
        &self.lexicon
    }

    pub fn detect_events(
        &self,
        events: &[KeyEvent],
        source_lang: Lang,
        fa_layout: PersianLayoutKind,
        ctx: &GuardContext,
        exceptions: &ExceptionStore,
    ) -> Decision {
        let decoded = decode_events(events, fa_layout, &self.cfg);
        self.decide_decoded(&decoded, source_lang, ctx, exceptions)
    }

    pub fn detect_ascii(
        &self,
        raw: &str,
        source_lang: Lang,
        fa_layout: PersianLayoutKind,
        ctx: &GuardContext,
        exceptions: &ExceptionStore,
    ) -> Decision {
        let decoded = decode_physical_ascii(raw, fa_layout, &self.cfg);
        self.decide_decoded(&decoded, source_lang, ctx, exceptions)
    }

    fn decide_decoded(
        &self,
        decoded: &core_types::DecodedPair,
        source_lang: Lang,
        ctx: &GuardContext,
        exceptions: &ExceptionStore,
    ) -> Decision {
        let en_zipf = if decoded.en.is_empty() {
            None
        } else {
            self.lexicon.lookup_en_any_case(&decoded.en)
        };
        let fa_zipf = if decoded.fa_normalized.is_empty() {
            None
        } else {
            self.lexicon.lookup_fa_normalized(&decoded.fa_normalized)
        };

        if let Some(reason) = check_hard_guards(
            decoded,
            source_lang,
            fa_zipf.is_some(),
            ctx,
            exceptions,
            &self.cfg,
        ) {
            return Decision::pass_through(DecisionReason::Guard(reason), en_zipf, fa_zipf);
        }

        if is_exact_collision(en_zipf, fa_zipf) {
            return Decision::pass_through(DecisionReason::ExactCollision, en_zipf, fa_zipf);
        }

        let (source_zipf, target_zipf, target_lang) = match source_lang {
            Lang::En => (en_zipf, fa_zipf, Lang::Fa),
            Lang::Fa => (fa_zipf, en_zipf, Lang::En),
        };

        match (source_zipf, target_zipf) {
            (None, Some(tz)) => {
                // Count real Unicode scalar values (excluding UTF-8 byte length and ZWNJ) for length safety.
                let letter_count = match target_lang {
                    Lang::Fa => decoded
                        .fa_normalized
                        .chars()
                        .filter(|&c| c != '\u{200c}')
                        .count(),
                    Lang::En => decoded.en.chars().count(),
                };
                if letter_count <= 1 {
                    return Decision::pass_through(
                        DecisionReason::BorderlineShortWord,
                        en_zipf,
                        fa_zipf,
                    );
                }
                let replacement = match target_lang {
                    Lang::Fa => decoded.fa_normalized.clone(),
                    Lang::En => decoded.en.clone(),
                };
                if letter_count == 2 {
                    return Decision {
                        tier: ActionTier::OfferTab,
                        target: Some(target_lang),
                        replacement: Some(replacement),
                        reason: DecisionReason::BorderlineShortWord,
                        en_zipf,
                        fa_zipf,
                        confidence: Some((tz as f32) / 9000.0),
                    };
                }
                Decision {
                    tier: ActionTier::AutoFix,
                    target: Some(target_lang),
                    replacement: Some(replacement),
                    reason: DecisionReason::SingleLangLexiconMatch,
                    en_zipf,
                    fa_zipf,
                    confidence: Some((tz as f32) / 9000.0),
                }
            }
            (Some(_), None) => {
                Decision::pass_through(DecisionReason::AlreadyValidSource, en_zipf, fa_zipf)
            }
            _ => Decision::pass_through(DecisionReason::NoLexiconMatch, en_zipf, fa_zipf),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_types::ShieldReason;

    fn test_detector(tag: &str) -> Detector {
        let dir = std::env::temp_dir().join(format!("akl_detect_test_{tag}"));
        let _ = fs::create_dir_all(&dir);
        let en_tsv = dir.join("en.tsv");
        let fa_tsv = dir.join("fa.tsv");
        let en_fst = dir.join("en.fst");
        let fa_fst = dir.join("fa.fst");

        // Note: `api` and `github` are synthetic here to verify casing-shield bypass logic on `Lang::Fa`;
        // OpenSubtitles `en_50k.txt` omits them (see Phase 1 permissive tech-term supplement in docs/architecture.md).
        fs::write(
            &en_tsv,
            "hello\t6500\nof\t7090\nan\t6301\nhi\t5645\ndo\t6785\nid\t4366\nis\t6900\nfad\t3500\nand\t7164\nfun\t5359\nleg\t4746\nlock\t4747\ndocker\t4200\ngithub\t4300\niphone\t4900\napi\t4600\nhello\t6600\n",
        )
        .unwrap();
        fs::write(
            &fa_tsv,
            "سلام\t6700\nچطوری\t5400\nشکل\t5500\nخوبی\t5800\nپشت\t5200\nمیخوام\t5900\nپروژه\t4900\nرژیم\t4600\nقرآن\t4700\nمسئله\t5100\nخب\t6538\nشد\t6234\nاه\t5445\nیخ\t4872\nهی\t6177\nهس\t4100\nبشی\t5000\nشدی\t5701\nبعد\t6065\nمثل\t6197\nمخزن\t4063\nو\t7000\nبد\t5900\nمس\t4500\nمد\t4425\nحس\t5300\nپی\t5100\nپر\t5000\nبه\t7232\n",
        )
        .unwrap();

        build_fst_from_tsv(&en_tsv, &en_fst).expect("build en fst");
        build_fst_from_tsv(&fa_tsv, &fa_fst).expect("build fa fst");
        let lex = Lexicon::load_from_paths(&en_fst, &fa_fst).expect("load fst");
        assert_eq!(lex.lookup_en_lower("hello"), Some(6600));
        Detector::new(lex, AppConfig::default())
    }

    #[test]
    fn test_wrong_layout_persian_with_brackets_comma_and_legacy_pe() {
        let det = test_detector("persian");
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();

        let d = det.detect_ascii("]x,vd", Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
        assert_eq!(d.tier, ActionTier::AutoFix);
        assert_eq!(d.target, Some(Lang::Fa));
        assert_eq!(d.replacement.as_deref(), Some("چطوری"));

        let leg = det.detect_ascii("\\aj", Lang::En, PersianLayoutKind::Legacy, &ctx, &ex);
        assert_eq!(leg.tier, ActionTier::AutoFix);
        assert_eq!(leg.replacement.as_deref(), Some("پشت"));

        let std_pe = det.detect_ascii("\\aj", Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
        assert_eq!(std_pe.tier, ActionTier::PassThrough);
    }

    #[test]
    fn test_shift_layer_fa_words_and_fa_to_en_iphone_api_recover() {
        let det = test_detector("shift");
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();

        for (raw, expected) in [
            ("ldBo,hl", "می\u{200c}خوام"),
            ("mv,Ci", "پروژه"),
            ("vCdl", "رژیم"),
            ("rvHk", "قرآن"),
            ("lsSgi", "مسئله"),
        ] {
            let d = det.detect_ascii(raw, Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
            assert_eq!(d.tier, ActionTier::AutoFix, "expected AutoFix for {raw:?}, got {d:?}");
            assert_eq!(d.replacement.as_deref(), Some(expected));
        }

        let iphone = det.detect_ascii("iPhone", Lang::Fa, PersianLayoutKind::Standard, &ctx, &ex);
        assert_eq!(iphone.tier, ActionTier::AutoFix);
        assert_eq!(iphone.target, Some(Lang::En));
        assert_eq!(iphone.replacement.as_deref(), Some("iPhone"));

        let api = det.detect_ascii("API", Lang::Fa, PersianLayoutKind::Standard, &ctx, &ex);
        assert_eq!(api.tier, ActionTier::AutoFix);
        assert_eq!(api.replacement.as_deref(), Some("API"));
    }

    #[test]
    fn test_exact_collisions_and_two_char_cli_tokens_never_autofix() {
        let det = test_detector("collisions");
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();

        for w in ["of", "an", "hi", "do", "id", "is", "fad", "and", "fun", "leg", "lock"] {
            let d = det.detect_ascii(w, Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
            assert_eq!(d.tier, ActionTier::PassThrough, "collision {w:?} must PassThrough");
            assert_eq!(d.reason, DecisionReason::ExactCollision);
        }
        for cli in ["fn", "ls", "ln", "ps", "md", "mv"] {
            let d = det.detect_ascii(cli, Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
            assert_ne!(d.tier, ActionTier::AutoFix, "2-char token {cli:?} must NEVER silently AutoFix");
        }
        let vav = det.detect_ascii(",", Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
        assert_eq!(vav.tier, ActionTier::PassThrough);
        assert_eq!(vav.reason, DecisionReason::BorderlineShortWord);
    }

    #[test]
    fn test_finglish_url_secret_and_user_exception_blocked() {
        let det = test_detector("guards");
        let mut ex = ExceptionStore::new();
        ex.add_manual("sghl");
        let ctx = GuardContext::default();

        assert_eq!(
            det.detect_ascii("salam", Lang::En, PersianLayoutKind::Standard, &ctx, &ex).tier,
            ActionTier::PassThrough
        );
        assert_eq!(
            det.detect_ascii("https://github.com", Lang::En, PersianLayoutKind::Standard, &ctx, &ex).reason,
            DecisionReason::Guard(ShieldReason::Url)
        );
        assert_eq!(
            det.detect_ascii("sk-Ab9xQ2mZ7pL4vR1w", Lang::En, PersianLayoutKind::Standard, &ctx, &ex).reason,
            DecisionReason::Guard(ShieldReason::HighEntropy)
        );
        assert_eq!(
            det.detect_ascii("sghl", Lang::En, PersianLayoutKind::Standard, &ctx, &ex).reason,
            DecisionReason::Guard(ShieldReason::UserException)
        );
    }

    #[test]
    fn test_zwnj_not_counted_toward_two_char_autofix_threshold() {
        let det = test_detector("zwnj_len");
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();

        // fBi on Standard decodes to "ب\u{200c}ه" (2 real letters + ZWNJ), matching "به" via strip_zwnj fallback.
        let d = det.detect_ascii("fBi", Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
        assert_eq!(d.tier, ActionTier::OfferTab, "2-letter word with ZWNJ must not silently AutoFix: {d:?}");
        assert_eq!(d.reason, DecisionReason::BorderlineShortWord);
        assert_eq!(d.replacement.as_deref(), Some("ب\u{200c}ه"));
    }

    #[test]
    fn test_tech_supplement_recovers_api_github_prevents_fp_and_respects_en_fst_precedence() {
        let dir = std::env::temp_dir().join("akl_detect_test_supplement_precedence");
        let _ = fs::create_dir_all(&dir);
        let en_tsv = dir.join("en.tsv");
        let fa_tsv = dir.join("fa.tsv");
        let en_fst = dir.join("en.fst");
        let fa_fst = dir.join("fa.fst");

        fs::write(&en_tsv, "docker\t2360\n").unwrap();
        fs::write(
            &fa_tsv,
            "سین\t3578\nزبل\t2997\nسرل\t2941\nزید\t2816\nرپ\t3620\n",
        )
        .unwrap();
        build_fst_from_tsv(&en_tsv, &en_fst).expect("build en fst");
        build_fst_from_tsv(&fa_tsv, &fa_fst).expect("build fa fst");

        let real_supp = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/en_tech_supplement.tsv");
        let lex = Lexicon::load_with_supplement(&en_fst, &fa_fst, Some(&real_supp))
            .expect("load real tech supplement");
        let det = Detector::new(lex, AppConfig::default());
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();

        for (raw, expected) in [("API", "API"), ("GitHub", "GitHub")] {
            let d = det.detect_ascii(raw, Lang::Fa, PersianLayoutKind::Standard, &ctx, &ex);
            assert_eq!(d.tier, ActionTier::AutoFix, "expected AutoFix for {raw:?}, got {d:?}");
            assert_eq!(d.target, Some(Lang::En));
            assert_eq!(d.replacement.as_deref(), Some(expected));
        }

        for fp in ["sdk", "cfg", "svg", "cdn", "vm"] {
            let d = det.detect_ascii(fp, Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
            assert_eq!(
                d.tier,
                ActionTier::PassThrough,
                "expected PassThrough for {fp:?}, got {d:?}"
            );
            assert_eq!(
                d.reason,
                DecisionReason::ExactCollision,
                "expected ExactCollision for {fp:?}, got {d:?}"
            );
        }

        // Verify en.fst strictly wins over supplement even if a supplement repeats an en.fst key.
        let dup_supp = dir.join("dup_supp.tsv");
        fs::write(&dup_supp, "# test\ndocker\t3700\n").unwrap();
        let lex_dup = Lexicon::load_with_supplement(&en_fst, &fa_fst, Some(&dup_supp))
            .expect("load dup supplement");
        assert_eq!(lex_dup.lookup_en_lower("docker"), Some(2360));
    }
}
