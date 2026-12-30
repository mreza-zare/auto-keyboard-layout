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
    ActionTier, AppConfig, Decision, DecisionReason, KeyCode, KeyEvent, Lang, PersianLayoutKind,
};
use fst::Map;
use guards::{check_hard_guards, ExceptionStore, GuardContext};
use layout::keymaps::ascii_to_physical;
use layout::{decode_events, strip_zwnj};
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
        let full = self.decide_decoded(&decoded, source_lang, ctx, exceptions);
        if full.reason == DecisionReason::NoLexiconMatch {
            if let Some(wrapped) =
                self.try_detect_wrapped_punctuation(events, source_lang, fa_layout, ctx, exceptions)
            {
                return wrapped;
            }
        }
        full
    }

    pub fn detect_ascii(
        &self,
        raw: &str,
        source_lang: Lang,
        fa_layout: PersianLayoutKind,
        ctx: &GuardContext,
        exceptions: &ExceptionStore,
    ) -> Decision {
        let mut events = Vec::with_capacity(raw.len());
        for c in raw.chars() {
            let (code, shift) = ascii_to_physical(c);
            events.push(KeyEvent {
                code,
                shift,
                caps_lock: false,
                ctrl: false,
                alt: false,
                alt_gr: false,
                is_zwnj: false,
                timestamp_ms: 0,
            });
        }
        self.detect_events(&events, source_lang, fa_layout, ctx, exceptions)
    }

    /// Fallback invoked ONLY when full-token guards passed and full-token lexicon lookup missed
    /// (`NoLexiconMatch`). Peels up to 2 leading/trailing neutral wrapper or sentence punctuation
    /// keys (such as `()`, `«»`, `""`, `?`/`؟`, `!`, `.`, `:`), evaluates the inner core through
    /// the full guard + lexicon pipeline, and re-attaches the outer marks with script-appropriate
    /// punctuation mapping (`?` <-> `؟`).
    fn try_detect_wrapped_punctuation(
        &self,
        events: &[KeyEvent],
        source_lang: Lang,
        fa_layout: PersianLayoutKind,
        ctx: &GuardContext,
        exceptions: &ExceptionStore,
    ) -> Option<Decision> {
        if events.len() < 2 {
            return None;
        }
        let mut lead_n = 0usize;
        let mut lead_out = String::new();
        while lead_n < 2 && lead_n < events.len() {
            let Some(mapped) = leading_edge_punct_for_target(&events[lead_n], source_lang, fa_layout)
            else {
                break;
            };
            lead_out.push(mapped);
            lead_n += 1;
        }

        let mut trail_n = 0usize;
        let mut trail_rev = Vec::with_capacity(2);
        while trail_n < 2 && lead_n + trail_n < events.len() {
            let idx = events.len() - 1 - trail_n;
            let Some(mapped) = trailing_edge_punct_for_target(&events[idx], source_lang, fa_layout)
            else {
                break;
            };
            trail_rev.push(mapped);
            trail_n += 1;
        }

        if lead_n == 0 && trail_n == 0 {
            return None;
        }
        let core_events = &events[lead_n..events.len() - trail_n];
        if core_events.is_empty() {
            return None;
        }

        let core_decoded = decode_events(core_events, fa_layout, &self.cfg);
        let mut core_dec = self.decide_decoded(&core_decoded, source_lang, ctx, exceptions);
        if !matches!(core_dec.tier, ActionTier::AutoFix | ActionTier::OfferTab) {
            return None;
        }

        let core_repl = core_dec.replacement.take()?;
        let mut full_repl =
            String::with_capacity(lead_out.len() + core_repl.len() + trail_rev.len() * 3);
        full_repl.push_str(&lead_out);
        full_repl.push_str(&core_repl);
        for ch in trail_rev.into_iter().rev() {
            full_repl.push(ch);
        }
        core_dec.replacement = Some(full_repl);
        Some(core_dec)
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
                if letter_count == 2
                    && !(target_lang == Lang::Fa
                        && is_unambiguous_leading_punct_fa_2char(decoded, tz))
                {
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

/// Top-frequency 2-letter Persian words starting with unshifted `;` or `]` (or `[;`), such as
/// `;i` (`که`), `;d` (`کی`), `]d` (`چی`), `]i` (`چه`), `;k` (`کن`), `;l` (`کم`), `];` (`چک`), `[;` (`جک`).
/// Pure ASCII 2-letter CLI tokens (`fn`, `ls`), trailing-comma/semicolon code/math tokens
/// (`v,`, `k,`, `d;`), and shifted emoticons (`;D`, `;P`) remain excluded from silent `AutoFix`.
#[inline]
fn is_unambiguous_leading_punct_fa_2char(decoded: &core_types::DecodedPair, tz: u16) -> bool {
    if tz < 5000 || !decoded.en.is_ascii() || decoded.en.len() != 2 {
        return false;
    }
    if decoded.shift_flags.iter().any(|&s| s) {
        return false;
    }
    let b = decoded.en.as_bytes();
    (matches!(b[0], b';' | b']') && (b[1].is_ascii_lowercase() || b[1] == b';'))
        || (b[0] == b'[' && b[1] == b';')
}

/// Maps a leading wrapper punctuation key (produced in `source_lang`) to the corresponding
/// punctuation char to preserve in the target language.
#[inline]
fn leading_edge_punct_for_target(
    ev: &KeyEvent,
    source_lang: Lang,
    fa_layout: PersianLayoutKind,
) -> Option<char> {
    if ev.ctrl || ev.alt || ev.alt_gr || ev.is_zwnj {
        return None;
    }
    match source_lang {
        Lang::En => match (ev.code, ev.shift) {
            (KeyCode::Char('9'), true) => Some('('),
            (KeyCode::Char('\''), true) => Some('"'),
            _ => None,
        },
        Lang::Fa => match (ev.code, ev.shift, fa_layout) {
            (KeyCode::Char('0'), true, _) => Some('('),
            (KeyCode::Char('9'), true, _) => Some(')'),
            (KeyCode::Char('l'), true, PersianLayoutKind::Standard)
            | (KeyCode::Char('k'), true, PersianLayoutKind::Legacy) => Some('«'),
            (KeyCode::Char('k'), true, PersianLayoutKind::Standard)
            | (KeyCode::Char('l'), true, PersianLayoutKind::Legacy) => Some('»'),
            (KeyCode::Char('\''), true, PersianLayoutKind::Legacy) => Some('"'),
            (KeyCode::Char('\''), true, PersianLayoutKind::Standard) => Some('؛'),
            _ => None,
        },
    }
}

/// Maps a trailing wrapper/sentence punctuation key (produced in `source_lang`) to the
/// corresponding punctuation char in the target language (`?` <-> `؟`).
#[inline]
fn trailing_edge_punct_for_target(
    ev: &KeyEvent,
    source_lang: Lang,
    fa_layout: PersianLayoutKind,
) -> Option<char> {
    if ev.ctrl || ev.alt || ev.alt_gr || ev.is_zwnj {
        return None;
    }
    match source_lang {
        Lang::En => match (ev.code, ev.shift) {
            (KeyCode::Char('0'), true) => Some(')'),
            (KeyCode::Char('\''), true) => Some('"'),
            (KeyCode::Char('/'), true) => Some('؟'),
            (KeyCode::Char('1'), true) => Some('!'),
            (KeyCode::Char('.'), false) => Some('.'),
            (KeyCode::Char(';'), true) => Some(':'),
            _ => None,
        },
        Lang::Fa => match (ev.code, ev.shift, fa_layout) {
            (KeyCode::Char('9'), true, _) => Some(')'),
            (KeyCode::Char('0'), true, _) => Some('('),
            (KeyCode::Char('k'), true, PersianLayoutKind::Standard)
            | (KeyCode::Char('l'), true, PersianLayoutKind::Legacy) => Some('»'),
            (KeyCode::Char('l'), true, PersianLayoutKind::Standard)
            | (KeyCode::Char('k'), true, PersianLayoutKind::Legacy) => Some('«'),
            (KeyCode::Char('/'), true, _) => Some('?'),
            (KeyCode::Char('1'), true, _) => Some('!'),
            (KeyCode::Char('.'), false, _) => Some('.'),
            (KeyCode::Char(';'), true, _) => Some(':'),
            (KeyCode::Char('\''), true, PersianLayoutKind::Legacy) => Some('"'),
            (KeyCode::Char('\''), true, PersianLayoutKind::Standard) => Some(';'),
            (KeyCode::Char('7'), true, PersianLayoutKind::Standard)
            | (KeyCode::Char('t'), true, PersianLayoutKind::Legacy) => Some(','),
            _ => None,
        },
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
            "hello\t6500\nof\t7090\nan\t6301\nhi\t5645\ndo\t6785\nid\t4366\nis\t6900\nfad\t3500\nand\t7164\nfun\t5359\nleg\t4746\nlock\t4747\ndocker\t4200\ngithub\t4300\niphone\t4900\napi\t4600\nlinux\t4500\ndeadline\t3769\nhello\t6600\n",
        )
        .unwrap();
        fs::write(
            &fa_tsv,
            "سلام\t6700\nچطوری\t5400\nشکل\t5500\nخوبی\t5800\nپشت\t5200\nمیخوام\t5900\nپروژه\t4900\nرژیم\t4600\nقرآن\t4700\nمسئله\t5100\nخب\t6538\nشد\t6234\nاه\t5445\nیخ\t4872\nهی\t6177\nهس\t4100\nبشی\t5000\nشدی\t5701\nبعد\t6065\nمثل\t6197\nمخزن\t4063\nو\t7000\nبد\t5900\nمس\t4500\nمد\t4425\nحس\t5300\nپی\t5100\nپر\t5000\nبه\t7232\nکی\t6145\nکه\t7370\nچی\t6713\nرو\t7305\nتو\t7164\nیک\t6397\nهست\t6212\n",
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

    #[test]
    fn test_wrapping_and_trailing_punctuation_recovers_both_directions_safely() {
        let det = test_detector("punct");
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();

        // EN -> FA trailing ? / ! / . and wrapping () / ""
        let q = det.detect_ascii("isj?", Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
        assert_eq!(q.tier, ActionTier::AutoFix, "isj? should AutoFix: {q:?}");
        assert_eq!(q.replacement.as_deref(), Some("هست؟"));

        let bang = det.detect_ascii("sghl!", Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
        assert_eq!(bang.tier, ActionTier::AutoFix);
        assert_eq!(bang.replacement.as_deref(), Some("سلام!"));

        let dot = det.detect_ascii("sghl.", Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
        assert_eq!(dot.tier, ActionTier::AutoFix);
        assert_eq!(dot.replacement.as_deref(), Some("سلام."));

        let parens_fa = det.detect_ascii("(sghl)", Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
        assert_eq!(parens_fa.tier, ActionTier::AutoFix);
        assert_eq!(parens_fa.replacement.as_deref(), Some("(سلام)"));

        // FA -> EN guillemets «اثممخ» (Shift+L='«', hello, Shift+K='»' on ISIRI 9147) and parens (اثممخ) (Shift+0='(', hello, Shift+9=')')
        let guil = det.detect_ascii("LhelloK", Lang::Fa, PersianLayoutKind::Standard, &ctx, &ex);
        assert_eq!(guil.tier, ActionTier::AutoFix, "«اثممخ» should AutoFix: {guil:?}");
        assert_eq!(guil.target, Some(Lang::En));
        assert_eq!(guil.replacement.as_deref(), Some("«hello»"));

        let parens_en = det.detect_ascii(")hello(", Lang::Fa, PersianLayoutKind::Standard, &ctx, &ex);
        assert_eq!(parens_en.tier, ActionTier::AutoFix, "(اثممخ) should AutoFix: {parens_en:?}");
        assert_eq!(parens_en.replacement.as_deref(), Some("(hello)"));

        let fa_q = det.detect_ascii("hello?", Lang::Fa, PersianLayoutKind::Standard, &ctx, &ex);
        assert_eq!(fa_q.tier, ActionTier::AutoFix);
        assert_eq!(fa_q.replacement.as_deref(), Some("hello?"));

        // Full-token Linux (`«هدعء` = Shift+L + inux on FA) MUST NOT strip '«' — must recover "Linux"!
        let linux = det.detect_ascii("Linux", Lang::Fa, PersianLayoutKind::Standard, &ctx, &ex);
        assert_eq!(linux.tier, ActionTier::AutoFix);
        assert_eq!(linux.replacement.as_deref(), Some("Linux"));

        // Valid words with punctuation & code/secrets stay PassThrough!
        for safe in ["hello?", "(hello)", "P@ssw0rd!", "https://github.com", "github.com", "v1.2.3", "myFunc."] {
            let d = det.detect_ascii(safe, Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
            assert_ne!(d.tier, ActionTier::AutoFix, "{safe:?} must NEVER AutoFix: {d:?}");
        }
        let valid_fa_guil = det.detect_ascii("LsghlK", Lang::Fa, PersianLayoutKind::Standard, &ctx, &ex);
        assert_eq!(valid_fa_guil.tier, ActionTier::PassThrough);
    }

    #[test]
    fn test_leading_semicolon_bracket_2char_fa_autofixes_while_trailing_comma_and_emoticons_do_not() {
        let det = test_detector("twochar_punct");
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();

        // Unambiguous leading ';' / ']' 2-char Persian words (کی، که، چی) AutoFix cleanly.
        for (raw, expected) in [(";d", "کی"), (";i", "که"), ("]d", "چی")] {
            let d = det.detect_ascii(raw, Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
            assert_eq!(d.tier, ActionTier::AutoFix, "{raw:?} should AutoFix to {expected}: {d:?}");
            assert_eq!(d.replacement.as_deref(), Some(expected));
        }

        // Trailing comma/semicolon (for k, v / return d;) and winking emoticon `;D` MUST NOT AutoFix!
        for unsafe_tok in ["v,", "j,", "d;", ";D", "fn", "ls"] {
            let d = det.detect_ascii(unsafe_tok, Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
            assert_ne!(d.tier, ActionTier::AutoFix, "{unsafe_tok:?} must NOT AutoFix: {d:?}");
        }
    }
}
