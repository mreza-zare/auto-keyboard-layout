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
    ActionTier, AppConfig, Decision, DecisionReason, DecodedPair, KeyCode, KeyEvent, Lang,
    PersianLayoutKind, ShieldReason,
};
use fst::Map;
use guards::{check_hard_guards, is_hard_secret_format, ExceptionStore, GuardContext};
use layout::keymaps::{ascii_to_physical, lookup_fa_str};
use layout::{decode_events, strip_zwnj};
use zeroize::Zeroize;

/// External FST-backed EN and FA lexicons loaded from disk (never `include_bytes!`).
/// Optional permissive `TechSupplement`s serve strictly as fallbacks when primary FSTs miss.
pub struct Lexicon {
    en: Map<Vec<u8>>,
    fa: Map<Vec<u8>>,
    tech_supplement: TechSupplement,
    fa_supplement: TechSupplement,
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
            fa_supplement: TechSupplement::empty(),
        })
    }

    pub fn with_tech_supplement(mut self, supplement: TechSupplement) -> Self {
        self.tech_supplement = supplement;
        self
    }

    pub fn with_fa_supplement(mut self, supplement: TechSupplement) -> Self {
        self.fa_supplement = supplement;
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
        let len = word.len();
        if word.is_ascii() && len <= 64 {
            let mut buf = [0u8; 64];
            let mut has_apostrophe = false;
            let mut has_hyphen = false;
            let mut has_upper = false;
            let mut all_alpha = true;
            for (i, b) in word.bytes().enumerate() {
                if b.is_ascii_lowercase() {
                    buf[i] = b;
                } else if b.is_ascii_uppercase() {
                    has_upper = true;
                    buf[i] = b + 32;
                } else {
                    all_alpha = false;
                    if b == b'\'' {
                        has_apostrophe = true;
                    } else if b == b'-' {
                        has_hyphen = true;
                    }
                    buf[i] = b;
                }
            }
            let lower = std::str::from_utf8(&buf[..len]).ok();
            let res = self
                .en
                .get(&buf[..len])
                .map(|v| v as u16)
                .or_else(|| lower.and_then(|s| self.tech_supplement.lookup_lower(s)))
                .or_else(|| {
                    if has_apostrophe {
                        lower.and_then(|s| self.lookup_en_contraction(s))
                    } else {
                        None
                    }
                })
                .or_else(|| {
                    if has_hyphen {
                        lower.and_then(|s| self.lookup_en_hyphenated(s))
                    } else {
                        None
                    }
                })
                .or_else(|| {
                    if all_alpha && has_upper && len >= 6 {
                        self.lookup_en_camel_compound(word)
                    } else {
                        None
                    }
                })
                .or_else(|| {
                    if all_alpha && (7..=28).contains(&len) {
                        lower.and_then(|s| self.lookup_en_prefix_or_two_word_compound(s))
                    } else {
                        None
                    }
                });
            buf.zeroize();
            return res;
        }
        let mut low = word.to_ascii_lowercase();
        let res = self
            .en
            .get(low.as_bytes())
            .map(|v| v as u16)
            .or_else(|| self.tech_supplement.lookup_lower(&low))
            .or_else(|| self.lookup_en_contraction(&low))
            .or_else(|| self.lookup_en_hyphenated(&low))
            .or_else(|| self.lookup_en_camel_compound(word))
            .or_else(|| self.lookup_en_prefix_or_two_word_compound(&low));
        low.zeroize();
        res
    }

    /// Recognizes 2- or 3-part CamelCase / PascalCase English compounds (`AntiGravity`,
    /// `PullRequest`, `DarkMode`, `FastAPI`, `AutoLayout`, `SubAgent`, `OpenCode`, `VoiceBox`,
    /// `StackOverflow`, `OpenAI`, `GitHub`) in O(1) stack memory with zero heap allocations.
    /// Requires total length `>= 6`, every part `>= 2` chars, and either all parts `>= 3` chars or
    /// at least one part `>= 4` chars so 4-char Persian Shift-layer words such as `rvHk` (`قرآن`)
    /// never falsely match 2-letter abbreviations (`rv` + `hk`).
    #[inline]
    fn lookup_en_camel_compound(&self, word: &str) -> Option<u16> {
        let b = word.as_bytes();
        if b.len() < 6 || b.len() > 48 || !b.iter().all(|c| c.is_ascii_alphabetic()) {
            return None;
        }
        // Quick O(1) check: must contain at least one internal case boundary (`aG` or `APIKey`).
        let mut bounds = [0usize; 4];
        let mut n_parts = 0usize;
        let mut start = 0usize;
        for i in 1..b.len() {
            let prev_lower = b[i - 1].is_ascii_lowercase();
            let cur_upper = b[i].is_ascii_uppercase();
            let acronym_to_word = b[i - 1].is_ascii_uppercase()
                && cur_upper
                && i + 1 < b.len()
                && b[i + 1].is_ascii_lowercase();
            if (prev_lower && cur_upper) || acronym_to_word {
                if n_parts >= 2 {
                    return None;
                }
                bounds[n_parts] = i;
                n_parts += 1;
                start = i;
            }
        }
        if n_parts == 0 || start >= b.len() {
            return None;
        }
        bounds[n_parts] = b.len();
        n_parts += 1;

        let mut min_zipf = u16::MAX;
        let mut seg_buf = [0u8; 48];
        let mut seg_start = 0usize;
        let mut has_len_ge4 = false;
        let mut all_len_ge3 = true;
        for &seg_end in &bounds[..n_parts] {
            let seg = &b[seg_start..seg_end];
            if seg.len() < 2 {
                return None;
            }
            if seg.len() < 3 {
                all_len_ge3 = false;
            }
            if seg.len() >= 4 {
                has_len_ge4 = true;
            }
            for (dst, &ch) in seg_buf.iter_mut().zip(seg.iter()) {
                *dst = ch.to_ascii_lowercase();
            }
            let seg_str = std::str::from_utf8(&seg_buf[..seg.len()]).ok()?;
            let z = self.lookup_en_lower(seg_str)?;
            let min_required = if seg.len() == 2 { 3600 } else { 3200 };
            if z < min_required {
                return None;
            }
            if z < min_zipf {
                min_zipf = z;
            }
            seg_start = seg_end;
        }
        if !(all_len_ge3 || has_len_ge4) {
            return None;
        }
        Some(min_zipf)
    }

    /// Recognizes unhyphenated lowercase English compounds (`antigravity`, `autofix`,
    /// `autolayout`, `subagent`, `codebase`, `worktree`, `opencode`, `openhands`, `deepmind`,
    /// `deepseek`, `smartscreen`, `microfrontend`):
    /// - Rule 2a: audited productive English prefix (`3..=7` chars, O(1) first-byte dispatch) +
    ///   known EN stem (`len >= 3`, `zipf >= 3200`).
    /// - Rule 2b: two strong known EN words (`len >= 4` each, total `len >= 8`, both `zipf >= 3800`).
    /// Audited empirically across all 42,832 Persian words (ISIRI 9147 Standard + Legacy): 0 collisions.
    #[inline]
    fn lookup_en_prefix_or_two_word_compound(&self, lower: &str) -> Option<u16> {
        let len = lower.len();
        if !(7..=28).contains(&len) || !lower.bytes().all(|b| b.is_ascii_lowercase()) {
            return None;
        }
        // Rule 2a: O(1) first-byte dispatch over productive English morphological prefixes.
        let prefixes: &[&str] = match lower.as_bytes()[0] {
            b'a' => &["anti", "auto"],
            b'c' => &["counter", "cross", "cyber"],
            b'h' => &["hyper"],
            b'i' => &["inter", "intra"],
            b'm' => &["micro", "macro", "multi", "meta", "mono"],
            b'n' => &["non"],
            b'o' => &["over", "omni"],
            b'p' => &["pseudo", "post", "poly", "pre"],
            b's' => &["super", "semi", "sub"],
            b't' => &["tele"],
            b'u' => &["under", "ultra"],
            _ => &[],
        };
        for &p in prefixes {
            if let Some(rest) = lower.strip_prefix(p) {
                if rest.len() >= 3 {
                    if let Some(z) = self.lookup_en_lower(rest) {
                        if z >= 3200 {
                            return Some(z.min(4200));
                        }
                    }
                }
            }
        }
        // Rule 2b: two strong `len >= 4` English words concatenated (`codebase`, `worktree`, `deepseek`).
        if len >= 8 {
            for split in 4..=(len - 4) {
                let Some(lz) = self.lookup_en_lower(&lower[..split]) else {
                    continue;
                };
                if lz < 3800 {
                    continue;
                }
                if let Some(rz) = self.lookup_en_lower(&lower[split..]) {
                    if rz >= 3800 {
                        return Some(lz.min(rz).min(4200));
                    }
                }
            }
        }
        None
    }

    /// Recognizes 2- or 3-part hyphenated English compounds (`multi-agent`, `self-host`,
    /// `open-source`, `real-time`, `end-to-end`) when every part is an ASCII alphabetic word
    /// of length `>= 2` present in `en.fst` or `tech_supplement`.
    #[inline]
    fn lookup_en_hyphenated(&self, lower: &str) -> Option<u16> {
        if !lower.contains('-') {
            return None;
        }
        let mut count = 0usize;
        let mut min_zipf = u16::MAX;
        for part in lower.split('-') {
            count += 1;
            if count > 3 || part.len() < 2 || !part.bytes().all(|b| b.is_ascii_lowercase()) {
                return None;
            }
            let z = self.lookup_en_lower(part)?;
            if z < min_zipf {
                min_zipf = z;
            }
        }
        (count >= 2).then_some(min_zipf)
    }

    /// Recognizes standard English apostrophe contractions (`don't`, `i'm`, `it's`, `you're`,
    /// `we've`, `they'll`, `he'd`, and `len >= 3` possessives like `john's`) using closed stem
    /// lists audited against all 37,407 `fa_freq.tsv` entries so Persian words containing `گ`
    /// (`همگی`, `شدگی`, `خنگی`, `فرگس`, `دیگه`, `اگر`, `بگو`) never falsely collide.
    #[inline]
    fn lookup_en_contraction(&self, lower: &str) -> Option<u16> {
        let (stem, suf) = lower.split_once('\'')?;
        if stem.is_empty() || suf.is_empty() || suf.contains('\'') {
            return None;
        }
        let valid = match suf {
            "t" => matches!(
                stem,
                "don"
                    | "can"
                    | "won"
                    | "didn"
                    | "doesn"
                    | "isn"
                    | "aren"
                    | "wasn"
                    | "weren"
                    | "haven"
                    | "hasn"
                    | "hadn"
                    | "wouldn"
                    | "couldn"
                    | "shouldn"
                    | "mustn"
                    | "needn"
                    | "ain"
            ),
            "m" => stem == "i",
            "re" => matches!(stem, "you" | "we" | "they" | "who" | "what" | "where" | "there"),
            "ve" => matches!(
                stem,
                "i" | "you" | "we" | "they" | "would" | "could" | "should" | "might" | "must" | "who"
            ),
            "ll" => matches!(
                stem,
                "i" | "you" | "he" | "she" | "it" | "we" | "they" | "that" | "there" | "who" | "what"
            ),
            "d" => matches!(
                stem,
                "you" | "he" | "she" | "it" | "we" | "they" | "that" | "there" | "who" | "what"
            ),
            "s" => {
                matches!(
                    stem,
                    "it" | "that"
                        | "he"
                        | "she"
                        | "let"
                        | "what"
                        | "where"
                        | "who"
                        | "there"
                        | "here"
                        | "how"
                        | "when"
                        | "why"
                        | "one"
                ) || (stem.len() >= 3
                    && stem.bytes().all(|b| b.is_ascii_lowercase())
                    && self.lookup_en_lower(stem).is_some_and(|z| z >= 3500))
            }
            _ => false,
        };
        if valid {
            let base_zipf = self.lookup_en_lower(stem).unwrap_or(5000);
            Some(base_zipf.max(4500))
        } else {
            None
        }
    }

    #[inline]
    fn lookup_fa_exact(&self, word: &str) -> Option<u16> {
        self.fa
            .get(word.as_bytes())
            .map(|v| v as u16)
            .or_else(|| self.fa_supplement.lookup_lower(word))
    }

    /// Lookup an already-normalized Persian word:
    /// 1. Exact lookup (`fa.fst` -> `fa_supplement`),
    /// 2. ZWNJ-stripped fallback (for subtitle corpora such as OpenSubtitles `fa_50k.txt`),
    /// 3. ZWNJ compound split (2-3 parts, e.g. `متن‌باز`, `ثبت‌نام`, `پروژه‌ها`, `دیدگاه‌هاتون`),
    /// 4. Audited Persian plural/possessive suffix fallback (`اسلایدها`, `قراردادهاتون`, `اکانتتون`).
    #[inline]
    pub fn lookup_fa_normalized(&self, norm_word: &str) -> Option<u16> {
        if let Some(v) = self.lookup_fa_exact(norm_word) {
            return Some(v);
        }
        if norm_word.contains('\u{200c}') {
            if norm_word.len() <= 96 {
                let mut buf = [0u8; 96];
                let mut len = 0usize;
                for c in norm_word.chars() {
                    if c != '\u{200c}' {
                        let encoded = c.encode_utf8(&mut buf[len..]);
                        len += encoded.len();
                    }
                }
                if let Ok(stripped) = std::str::from_utf8(&buf[..len]) {
                    if let Some(v) = self.lookup_fa_exact(stripped) {
                        return Some(v);
                    }
                }
            } else {
                let stripped = strip_zwnj(norm_word);
                if let Some(v) = self.lookup_fa_exact(&stripped) {
                    return Some(v);
                }
            }
            if let Some(v) = self.lookup_fa_zwnj_compound(norm_word) {
                return Some(v);
            }
        }
        self.lookup_fa_suffixed(norm_word)
    }

    fn lookup_fa_zwnj_compound(&self, norm_word: &str) -> Option<u16> {
        let mut parts = 0usize;
        let mut has_real_stem = false;
        let mut min_zipf = u16::MAX;
        for part in norm_word.split('\u{200c}') {
            parts += 1;
            if parts > 3 || part.is_empty() {
                return None;
            }
            if let Some(z) = self.lookup_fa_exact(part) {
                if part.chars().count() >= 2 {
                    has_real_stem = true;
                }
                if z < min_zipf {
                    min_zipf = z;
                }
            } else if is_persian_zwnj_affix(part) {
                if 4000 < min_zipf {
                    min_zipf = 4000;
                }
            } else {
                return None;
            }
        }
        (parts >= 2 && has_real_stem).then_some(min_zipf)
    }

    #[inline]
    fn lookup_fa_suffixed(&self, norm_word: &str) -> Option<u16> {
        // Fast last-char reject: all 12 suffixes end in one of {'ی', 'ن', 'ش', 'م', 'ت', 'ا'}.
        if !matches!(
            norm_word.chars().next_back(),
            Some('ی' | 'ن' | 'ش' | 'م' | 'ت' | 'ا')
        ) {
            return None;
        }
        const SUFFIXES: [&str; 12] = [
            "هایی", "هاتون", "هاشون", "هامون", "های", "هاش", "هام", "هات", "ها", "تون", "شون",
            "مون",
        ];
        for suf in SUFFIXES {
            if let Some(stem_raw) = norm_word.strip_suffix(suf) {
                let stem = stem_raw.trim_end_matches('\u{200c}');
                if stem.chars().count() >= 3 {
                    if let Some(z) = self.lookup_fa_exact(stem) {
                        return Some(z.min(4500));
                    }
                }
            }
        }
        None
    }
}

#[inline]
fn is_persian_zwnj_affix(part: &str) -> bool {
    matches!(
        part,
        "می" | "نمی"
            | "ها"
            | "های"
            | "هایی"
            | "هاتون"
            | "هاشون"
            | "هامون"
            | "هاش"
            | "هام"
            | "هات"
            | "تر"
            | "ترین"
            | "ام"
            | "ات"
            | "اش"
            | "ای"
            | "ایم"
            | "اید"
            | "اند"
            | "ش"
            | "ت"
            | "م"
            | "و"
    )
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
        self.detect_events_with_decoded(events, &decoded, source_lang, fa_layout, ctx, exceptions)
    }

    /// Runs the full detection pipeline reusing an already-decoded `DecodedPair` for `events`
    /// so callers (such as `Phase1Engine` / `app-tray`) never decode the same word multiple times.
    pub fn detect_events_with_decoded(
        &self,
        events: &[KeyEvent],
        decoded: &DecodedPair,
        source_lang: Lang,
        fa_layout: PersianLayoutKind,
        ctx: &GuardContext,
        exceptions: &ExceptionStore,
    ) -> Decision {
        let full = self.decide_decoded(decoded, source_lang, ctx, exceptions);
        let allow_wrapped_retry = full.reason == DecisionReason::NoLexiconMatch
            || (full.reason == DecisionReason::Guard(ShieldReason::HighEntropy)
                && !is_hard_secret_format(&decoded.en))
            || (source_lang == Lang::En
                && full.reason == DecisionReason::Guard(ShieldReason::CodeIdentifier)
                && decoded.en.contains('B'));
        if allow_wrapped_retry {
            if let Some(wrapped) =
                self.try_detect_wrapped_punctuation(events, source_lang, fa_layout, ctx, exceptions)
            {
                return wrapped;
            }
        }
        if full.reason == DecisionReason::NoLexiconMatch {
            if let Some(slashed) =
                self.try_detect_slash_pair(events, source_lang, fa_layout, ctx, exceptions)
            {
                return slashed;
            }
        }
        let allow_hybrid = full.reason == DecisionReason::NoLexiconMatch
            || (source_lang == Lang::En
                && full.reason == DecisionReason::Guard(ShieldReason::CodeIdentifier)
                && decoded.en.contains('B'))
            || (source_lang == Lang::Fa
                && full.reason == DecisionReason::Guard(ShieldReason::HighEntropy)
                && !is_hard_secret_format(&decoded.en));
        if allow_hybrid {
            if let Some(hybrid) = self.try_detect_en_fa_hybrid(
                events,
                decoded,
                source_lang,
                fa_layout,
                ctx,
                exceptions,
            ) {
                return hybrid;
            }
        }
        full
    }

    /// Detects bilingual Persian-inflected English words (`startupها`, `mindsetی`, `toolمان`,
    /// `repeatableتر`, `thinترین`, and ZWNJ variants like `startup‌ها` / `mindset‌ی`) in O(1)
    /// time with zero heap allocations on misses.
    ///
    /// Safety rules:
    /// - Runs ONLY after full-token lookup and hard-secret/format guards.
    /// - Unambiguous multi-letter suffixes (`ها/های/هایی/هام/هات/هاش/هامون/هاتون/هاشون`,
    ///   `مان/تان/شان/مون/تون/شون`, `تر/ترین/تری`) apply on both `Lang::Fa` and `Lang::En`.
    /// - Single-letter / vowel-initial suffixes (`ی/م/ت/ش`, `ام/ات/اش/ای/ایم/اید/اند`) apply ONLY
    ///   on `Lang::Fa` or when separated by an explicit ZWNJ, preventing EN false positives such as
    ///   `systemd`, `dockerd`, or `fullhd`.
    /// - Always returns `target: Some(Lang::Fa)` so `Auto-Return` keeps the Persian layout active.
    fn try_detect_en_fa_hybrid(
        &self,
        events: &[KeyEvent],
        full_dec: &DecodedPair,
        source_lang: Lang,
        fa_layout: PersianLayoutKind,
        ctx: &GuardContext,
        exceptions: &ExceptionStore,
    ) -> Option<Decision> {
        if events.len() < 4
            || ctx.is_password_field
            || ctx.is_password_manager
            || ctx.manual_switch_protected
            || ctx.seed_phrase_window
        {
            return None;
        }
        if exceptions.contains_normalized(&full_dec.en)
            || exceptions.contains_normalized(&full_dec.fa_normalized)
            || is_hard_secret_format(&full_dec.en)
            || guards::classify_format_shield(full_dec, source_lang).is_some()
        {
            return None;
        }

        // Max Persian suffix is 5 keys (`هامون`/`هاتون`/`هاشون`) + 1 optional ZWNJ key = 6 keys.
        // Check suffix first (zero heap alloc, stack buffer) before any FST lookup!
        let min_split = events.len().saturating_sub(6).max(3);
        let one_to_one_ascii = full_dec.en.is_ascii() && full_dec.en.len() == events.len();
        let mut suf_buf = [0u8; 32];

        for split in (min_split..events.len()).rev() {
            let Some((has_zwnj, suf_len)) =
                decode_fa_suffix_stack(&events[split..], fa_layout, &mut suf_buf)
            else {
                continue;
            };
            let Ok(fa_suf) = std::str::from_utf8(&suf_buf[..suf_len]) else {
                continue;
            };
            let allowed = is_unambiguous_hybrid_fa_suffix(fa_suf)
                || ((source_lang == Lang::Fa || has_zwnj) && is_fa_only_hybrid_suffix(fa_suf));
            if !allowed {
                continue;
            }

            let left_owned;
            let stem_en: &str = if one_to_one_ascii {
                &full_dec.en[..split]
            } else {
                left_owned = decode_events(&events[..split], fa_layout, &self.cfg);
                left_owned.en.as_str()
            };
            if stem_en.len() < 3
                || !is_valid_hybrid_en_stem(stem_en)
                || exceptions.contains_normalized(stem_en)
            {
                continue;
            }
            let Some(en_z) = self.lexicon.lookup_en_any_case(stem_en) else {
                continue;
            };
            if en_z < 2200 {
                continue;
            }

            let mut combined =
                String::with_capacity(stem_en.len() + fa_suf.len() + if has_zwnj { 3 } else { 0 });
            combined.push_str(stem_en);
            if has_zwnj {
                combined.push('\u{200c}');
            }
            combined.push_str(fa_suf);
            return Some(Decision {
                tier: ActionTier::AutoFix,
                target: Some(Lang::Fa),
                replacement: Some(combined),
                reason: DecisionReason::SingleLangLexiconMatch,
                en_zipf: Some(en_z),
                fa_zipf: None,
                confidence: Some((en_z as f32) / 9000.0),
            });
        }
        None
    }

    /// Fallback for single-slash bilingual/paired tokens (`نظرت/تصمیمت`, `پروژه/فایل`, `input/output`)
    /// invoked ONLY after full-token guards (`Url`, `Path`, `Email`, `BareDomain`, etc.), full-token
    /// lookup, and wrapped-punctuation lookup all returned `NoLexiconMatch`.
    fn try_detect_slash_pair(
        &self,
        events: &[KeyEvent],
        source_lang: Lang,
        fa_layout: PersianLayoutKind,
        ctx: &GuardContext,
        exceptions: &ExceptionStore,
    ) -> Option<Decision> {
        let mut slash_pos: Option<usize> = None;
        for (i, ev) in events.iter().enumerate() {
            if ev.ctrl || ev.alt || ev.alt_gr || ev.is_zwnj {
                return None;
            }
            if matches!(ev.code, KeyCode::Char('.')) && !ev.shift {
                return None;
            }
            if matches!(ev.code, KeyCode::Char('/')) && !ev.shift {
                if slash_pos.is_some() {
                    return None;
                }
                slash_pos = Some(i);
            }
        }
        let pos = slash_pos?;
        if pos < 2 || pos + 2 >= events.len() {
            return None;
        }
        let left_events = &events[..pos];
        let right_events = &events[pos + 1..];
        let left_dec = self.decide_decoded(
            &decode_events(left_events, fa_layout, &self.cfg),
            source_lang,
            ctx,
            exceptions,
        );
        let right_dec = self.decide_decoded(
            &decode_events(right_events, fa_layout, &self.cfg),
            source_lang,
            ctx,
            exceptions,
        );
        if left_dec.reason == DecisionReason::AlreadyValidSource
            && right_dec.reason == DecisionReason::AlreadyValidSource
        {
            return Some(Decision::pass_through(
                DecisionReason::AlreadyValidSource,
                left_dec.en_zipf,
                left_dec.fa_zipf,
            ));
        }
        if left_dec.tier != ActionTier::AutoFix
            || right_dec.tier != ActionTier::AutoFix
            || left_dec.target != right_dec.target
        {
            return None;
        }
        let left_repl = left_dec.replacement?;
        let right_repl = right_dec.replacement?;
        let mut combined = String::with_capacity(left_repl.len() + 1 + right_repl.len());
        combined.push_str(&left_repl);
        combined.push('/');
        combined.push_str(&right_repl);
        Some(Decision {
            tier: ActionTier::AutoFix,
            target: left_dec.target,
            replacement: Some(combined),
            reason: DecisionReason::SingleLangLexiconMatch,
            en_zipf: left_dec.en_zipf.or(right_dec.en_zipf),
            fa_zipf: left_dec.fa_zipf.or(right_dec.fa_zipf),
            confidence: left_dec.confidence,
        })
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
    /// (`NoLexiconMatch`). Peels up to 2 leading and up to 3 trailing neutral wrapper or sentence
    /// punctuation keys (such as `()`, `«»`, `""`, `?`/`؟`, `!`, `...`, `.`, `:`, `،`), evaluates
    /// the inner core through the full guard + lexicon pipeline, propagates `AlreadyValidSource`
    /// (so `Auto-Return` stays active after punctuated Persian words like `سلام،` or `ببین:`),
    /// and re-attaches the outer marks with script-appropriate punctuation mapping.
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
        let has_leading_quote = lead_out.contains('"');

        let mut trail_n = 0usize;
        let mut trail_rev = Vec::with_capacity(3);
        while trail_n < 3 && lead_n + trail_n < events.len() {
            let idx = events.len() - 1 - trail_n;
            let Some(mapped) = trailing_edge_punct_for_target(
                &events[idx],
                source_lang,
                fa_layout,
                has_leading_quote,
            ) else {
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
        if core_dec.reason == DecisionReason::AlreadyValidSource {
            return Some(core_dec);
        }
        if !matches!(core_dec.tier, ActionTier::AutoFix | ActionTier::OfferTab) {
            if let Some(hybrid) = self.try_detect_en_fa_hybrid(
                core_events,
                &core_decoded,
                source_lang,
                fa_layout,
                ctx,
                exceptions,
            ) {
                core_dec = hybrid;
            } else {
                return None;
            }
        }

        // Re-map trailing punctuation when a hybrid EN+FA word typed on `Lang::Fa` targets `Lang::Fa`
        // so `startupها؟` keeps Persian `؟` and `startupها،` keeps Persian `،`.
        let effective_target = core_dec.target.unwrap_or(match source_lang {
            Lang::En => Lang::Fa,
            Lang::Fa => Lang::En,
        });
        if source_lang == Lang::Fa && effective_target == Lang::Fa && trail_n > 0 {
            trail_rev.clear();
            for offset in 0..trail_n {
                let idx = events.len() - 1 - offset;
                let mapped = trailing_edge_punct_keep_fa(&events[idx], fa_layout, has_leading_quote)?;
                trail_rev.push(mapped);
            }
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

        let target_lexicon_known = match source_lang {
            Lang::En => fa_zipf.is_some(),
            Lang::Fa => en_zipf.is_some(),
        };
        if let Some(reason) = check_hard_guards(
            decoded,
            source_lang,
            target_lexicon_known,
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
/// opening punctuation char to preserve in the target language.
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
            (KeyCode::Char('3'), true) => Some('#'),
            _ => None,
        },
        Lang::Fa => match (ev.code, ev.shift, fa_layout) {
            // Both Shift+0 ('(' on FA) and Shift+9 ('(' on EN) are opening parentheses at word start.
            (KeyCode::Char('0'), true, _) | (KeyCode::Char('9'), true, _) => Some('('),
            (KeyCode::Char('l'), true, PersianLayoutKind::Standard)
            | (KeyCode::Char('k'), true, PersianLayoutKind::Legacy) => Some('«'),
            (KeyCode::Char('k'), true, PersianLayoutKind::Standard)
            | (KeyCode::Char('l'), true, PersianLayoutKind::Legacy) => Some('«'),
            // Leading Shift+' is always opening '"' (Persian '؛' is strictly trailing).
            (KeyCode::Char('\''), true, _) => Some('"'),
            _ => None,
        },
    }
}

/// Maps a trailing wrapper/sentence punctuation key (produced in `source_lang`) to the
/// corresponding punctuation char in the target language (`?` <-> `؟`, `&` -> `،` on Standard).
#[inline]
fn trailing_edge_punct_for_target(
    ev: &KeyEvent,
    source_lang: Lang,
    fa_layout: PersianLayoutKind,
    has_leading_quote: bool,
) -> Option<char> {
    if ev.ctrl || ev.alt || ev.alt_gr || ev.is_zwnj {
        return None;
    }
    match source_lang {
        Lang::En => match (ev.code, ev.shift, fa_layout) {
            (KeyCode::Char('0'), true, _) => Some(')'),
            (KeyCode::Char('\''), true, _) => Some('"'),
            (KeyCode::Char('/'), true, _) => Some('؟'),
            (KeyCode::Char('1'), true, _) => Some('!'),
            (KeyCode::Char('.'), false, _) => Some('.'),
            (KeyCode::Char(';'), true, _) => Some(':'),
            // Shift+7 is Persian comma '،' on ISIRI 9147 Standard (`sghl& ` -> `سلام، `).
            (KeyCode::Char('7'), true, PersianLayoutKind::Standard) => Some('،'),
            _ => None,
        },
        Lang::Fa => match (ev.code, ev.shift, fa_layout) {
            // Both Shift+9 (')' on FA) and Shift+0 (')' on EN) are closing parentheses at word end.
            (KeyCode::Char('9'), true, _) | (KeyCode::Char('0'), true, _) => Some(')'),
            (KeyCode::Char('k'), true, PersianLayoutKind::Standard)
            | (KeyCode::Char('l'), true, PersianLayoutKind::Legacy) => Some('»'),
            (KeyCode::Char('l'), true, PersianLayoutKind::Standard)
            | (KeyCode::Char('k'), true, PersianLayoutKind::Legacy) => Some('»'),
            (KeyCode::Char('/'), true, _) => Some('?'),
            (KeyCode::Char('1'), true, _) => Some('!'),
            (KeyCode::Char('.'), false, _) => Some('.'),
            (KeyCode::Char(';'), true, _) => Some(':'),
            (KeyCode::Char('\''), true, PersianLayoutKind::Legacy) => Some('"'),
            (KeyCode::Char('\''), true, PersianLayoutKind::Standard) => {
                if has_leading_quote {
                    Some('"')
                } else {
                    Some(';')
                }
            }
            (KeyCode::Char('7'), true, PersianLayoutKind::Standard)
            | (KeyCode::Char('t'), true, PersianLayoutKind::Legacy) => Some(','),
            _ => None,
        },
    }
}

/// Maps trailing punctuation when both `source_lang` and `target_lang` are `Lang::Fa`
/// (e.g., hybrid `startupها؟`, `(repeatableتر)`, `startupها،`).
#[inline]
fn trailing_edge_punct_keep_fa(
    ev: &KeyEvent,
    fa_layout: PersianLayoutKind,
    has_leading_quote: bool,
) -> Option<char> {
    if ev.ctrl || ev.alt || ev.alt_gr || ev.is_zwnj {
        return None;
    }
    match (ev.code, ev.shift, fa_layout) {
        (KeyCode::Char('9'), true, _) | (KeyCode::Char('0'), true, _) => Some(')'),
        (KeyCode::Char('k'), true, PersianLayoutKind::Standard)
        | (KeyCode::Char('l'), true, PersianLayoutKind::Legacy)
        | (KeyCode::Char('l'), true, PersianLayoutKind::Standard)
        | (KeyCode::Char('k'), true, PersianLayoutKind::Legacy) => Some('»'),
        (KeyCode::Char('/'), true, _) => Some('؟'),
        (KeyCode::Char('1'), true, _) => Some('!'),
        (KeyCode::Char('.'), false, _) => Some('.'),
        (KeyCode::Char(';'), true, _) => Some(':'),
        (KeyCode::Char('\''), true, PersianLayoutKind::Legacy) => Some('"'),
        (KeyCode::Char('\''), true, PersianLayoutKind::Standard) => {
            Some(if has_leading_quote { '"' } else { '؛' })
        }
        (KeyCode::Char('7'), true, PersianLayoutKind::Standard)
        | (KeyCode::Char('t'), true, PersianLayoutKind::Legacy) => Some('،'),
        _ => None,
    }
}

#[inline]
fn is_valid_hybrid_en_stem(stem: &str) -> bool {
    let bytes = stem.as_bytes();
    if bytes.is_empty() || bytes[0] == b'-' || bytes[bytes.len() - 1] == b'-' {
        return false;
    }
    bytes.iter().all(|&b| b.is_ascii_alphabetic() || b == b'-')
}

/// Zero-allocation Persian suffix decoder into a 32-byte stack buffer for `try_detect_en_fa_hybrid`.
/// Handles optional leading ZWNJ (`ev.is_zwnj`, Standard `Shift+B`/`Shift+Space`, Legacy `Ctrl+Shift+2`).
#[inline]
fn decode_fa_suffix_stack(
    events: &[KeyEvent],
    fa_layout: PersianLayoutKind,
    buf: &mut [u8; 32],
) -> Option<(bool, usize)> {
    if events.is_empty() || events.len() > 6 {
        return None;
    }
    let first = &events[0];
    let is_first_zwnj = first.is_zwnj
        || (fa_layout == PersianLayoutKind::Standard
            && ((first.shift && matches!(first.code, KeyCode::Char('b') | KeyCode::Space))
                && !first.ctrl
                && !first.alt))
        || (fa_layout == PersianLayoutKind::Legacy
            && first.ctrl
            && first.shift
            && !first.alt
            && matches!(first.code, KeyCode::Char('2')));
    let (has_zwnj, rest) = if is_first_zwnj {
        (true, &events[1..])
    } else {
        (false, events)
    };
    if rest.is_empty() || rest.len() > 5 {
        return None;
    }
    let mut len = 0usize;
    for ev in rest {
        if ev.ctrl || ev.alt || ev.alt_gr || ev.is_zwnj || ev.shift {
            return None;
        }
        let KeyCode::Char(base) = ev.code else {
            return None;
        };
        let mapped = lookup_fa_str(base, false, fa_layout)?;
        let bytes = mapped.as_bytes();
        if len + bytes.len() > buf.len() {
            return None;
        }
        buf[len..len + bytes.len()].copy_from_slice(bytes);
        len += bytes.len();
    }
    Some((has_zwnj, len))
}

/// Multi-letter Persian suffixes that never collide with valid English word endings.
#[inline]
fn is_unambiguous_hybrid_fa_suffix(suf: &str) -> bool {
    matches!(
        suf,
        "ها" | "های"
            | "هایی"
            | "هام"
            | "هات"
            | "هاش"
            | "هامون"
            | "هاتون"
            | "هاشون"
            | "مان"
            | "تان"
            | "شان"
            | "مون"
            | "تون"
            | "شون"
            | "تر"
            | "ترین"
            | "تری"
    )
}

/// Single-letter or vowel-initial Persian suffixes restricted to `Lang::Fa` or explicit ZWNJ
/// to keep English daemons/abbreviations (`systemd`, `dockerd`, `fullhd`) 100% Zero-FP.
#[inline]
fn is_fa_only_hybrid_suffix(suf: &str) -> bool {
    matches!(
        suf,
        "ی" | "م" | "ت" | "ش" | "ام" | "ات" | "اش" | "ای" | "ایم" | "اید" | "اند"
    )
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

    #[test]
    fn test_english_contractions_recover_on_fa_without_colliding_with_persian_gaf_words() {
        let dir = std::env::temp_dir().join("akl_detect_test_contractions");
        let _ = fs::create_dir_all(&dir);
        let en_tsv = dir.join("en.tsv");
        let fa_tsv = dir.join("fa.tsv");
        let en_fst = dir.join("en.fst");
        let fa_fst = dir.join("fa.fst");

        fs::write(
            &en_tsv,
            "don\t5000\ncan\t6500\nwon\t5200\nit\t7200\nyou\t7500\nwe\t7000\nthey\t6800\nhe\t7100\nil\t3727\nan\t6301\nok\t5729\ntv\t4997\njohn\t5500\n",
        )
        .unwrap();
        fs::write(
            &fa_tsv,
            "همگی\t5010\nشدگی\t3277\nخنگی\t3198\nفرگس\t2783\nدیگه\t6200\nاگر\t6500\nبگو\t5900\n",
        )
        .unwrap();
        build_fst_from_tsv(&en_tsv, &en_fst).unwrap();
        build_fst_from_tsv(&fa_tsv, &fa_fst).unwrap();
        let lex = Lexicon::load_from_paths(&en_fst, &fa_fst).unwrap();
        let det = Detector::new(lex, AppConfig::default());
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();

        for contr in ["don't", "can't", "I'm", "it's", "you're", "we've", "they'll", "he'd", "John's"] {
            let d = det.detect_ascii(contr, Lang::Fa, PersianLayoutKind::Standard, &ctx, &ex);
            assert_eq!(d.tier, ActionTier::AutoFix, "{contr:?} should AutoFix on FA: {d:?}");
            assert_eq!(d.replacement.as_deref(), Some(contr));
        }

        // Persian words containing 'گ' (ASCII ') MUST still AutoFix cleanly from EN!
        for (raw, expected) in [
            ("il'd", "همگی"),
            ("an'd", "شدگی"),
            ("ok'd", "خنگی"),
            ("tv's", "فرگس"),
            ("nd'i", "دیگه"),
            ("h'v", "اگر"),
            ("f',", "بگو"),
        ] {
            let d = det.detect_ascii(raw, Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
            assert_eq!(
                d.tier,
                ActionTier::AutoFix,
                "Persian word {expected} ({raw:?}) must AutoFix without false contraction collision: {d:?}"
            );
            assert_eq!(d.replacement.as_deref(), Some(expected));
        }
    }

    #[test]
    fn test_compounds_suffixes_slash_pairs_and_hashtags_safely_recover() {
        let dir = std::env::temp_dir().join("akl_detect_test_compounds");
        let _ = fs::create_dir_all(&dir);
        let en_tsv = dir.join("en.tsv");
        let fa_tsv = dir.join("fa.tsv");
        let en_fst = dir.join("en.fst");
        let fa_fst = dir.join("fa.fst");

        fs::write(&en_tsv, "multi\t4500\nagent\t5000\nself\t5200\nhost\t4600\ninput\t4200\noutput\t4100\ndefine\t4300\n").unwrap();
        fs::write(&fa_tsv, "متن\t5000\nباز\t5800\nاسلاید\t4100\nپروژه\t5200\nفایل\t5100\nبورس\t4500\nنظرت\t5100\nتصمیمت\t4600\n").unwrap();
        build_fst_from_tsv(&en_tsv, &en_fst).unwrap();
        build_fst_from_tsv(&fa_tsv, &fa_fst).unwrap();
        let lex = Lexicon::load_from_paths(&en_fst, &fa_fst).unwrap();
        let det = Detector::new(lex, AppConfig::default());
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();

        // Hyphenated EN compounds on FA
        for raw in ["Multi-Agent", "Self-host", ")Multi-Agent("] {
            let d = det.detect_ascii(raw, Lang::Fa, PersianLayoutKind::Standard, &ctx, &ex);
            assert_eq!(d.tier, ActionTier::AutoFix, "{raw:?} should AutoFix: {d:?}");
        }
        assert_eq!(
            det.detect_ascii(")Multi-Agent(", Lang::Fa, PersianLayoutKind::Standard, &ctx, &ex)
                .replacement
                .as_deref(),
            Some("(Multi-Agent)")
        );

        // ZWNJ compound + plural suffix + slash pair + hashtag on EN
        for (raw, expected) in [
            ("ljkBfhc", "متن\u{200c}باز"),
            ("hsghdnih", "اسلایدها"),
            ("kzvj/jwldlj", "نظرت/تصمیمت"),
            ("#f,vs", "#بورس"),
        ] {
            let d = det.detect_ascii(raw, Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
            assert_eq!(d.tier, ActionTier::AutoFix, "{raw:?} should AutoFix: {d:?}");
            assert_eq!(d.replacement.as_deref(), Some(expected));
        }

        // Slash-joined EN pair on FA
        let en_slash = det.detect_ascii("input/output", Lang::Fa, PersianLayoutKind::Standard, &ctx, &ex);
        assert_eq!(en_slash.tier, ActionTier::AutoFix);
        assert_eq!(en_slash.replacement.as_deref(), Some("input/output"));

        // Safe code/URL tokens MUST stay PassThrough!
        for safe in ["example.com/sign", "#define", "#123", "src/main.rs", ":)"] {
            let d = det.detect_ascii(safe, Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
            assert_ne!(d.tier, ActionTier::AutoFix, "{safe:?} must NOT AutoFix: {d:?}");
        }
    }

    #[test]
    fn test_hybrid_english_stem_with_persian_suffixes_and_zero_fp_guards() {
        let dir = std::env::temp_dir().join("akl_detect_test_hybrid");
        let _ = fs::create_dir_all(&dir);
        let en_tsv = dir.join("en.tsv");
        let fa_tsv = dir.join("fa.tsv");
        let en_fst = dir.join("en.fst");
        let fa_fst = dir.join("fa.fst");

        fs::write(
            &en_tsv,
            "startup\t2649\nmindset\t2946\ntool\t4069\nrepeatable\t3500\nthin\t4324\nsystem\t5000\nfull\t5200\n",
        )
        .unwrap();
        fs::write(&fa_tsv, "سلام\t6700\n").unwrap();
        build_fst_from_tsv(&en_tsv, &en_fst).unwrap();
        build_fst_from_tsv(&fa_tsv, &fa_fst).unwrap();
        let lex = Lexicon::load_from_paths(&en_fst, &fa_fst).unwrap();
        let det = Detector::new(lex, AppConfig::default());
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();

        // All 4 Persian-inflected English patterns on Lang::Fa
        for (raw, expected) in [
            ("startupih", "startupها"),
            ("startupBih", "startup\u{200c}ها"),
            ("mindsetd", "mindsetی"),
            ("mindsetBd", "mindset\u{200c}ی"),
            ("toollhk", "toolمان"),
            ("repeatablejv", "repeatableتر"),
            ("thinjvdk", "thinترین"),
            ("startupih?", "startupها؟"),
            (")repeatablejv(", "(repeatableتر)"),
        ] {
            let d = det.detect_ascii(raw, Lang::Fa, PersianLayoutKind::Standard, &ctx, &ex);
            assert_eq!(d.tier, ActionTier::AutoFix, "FA {raw:?} should AutoFix: {d:?}");
            assert_eq!(d.target, Some(Lang::Fa), "hybrid must keep Lang::Fa for Persian sentence");
            assert_eq!(d.replacement.as_deref(), Some(expected));
        }

        // Unambiguous multi-letter suffixes & explicit ZWNJ variants also recover from Lang::En
        for (raw, expected) in [
            ("startupih", "startupها"),
            ("startupBih", "startup\u{200c}ها"),
            ("mindsetBd", "mindset\u{200c}ی"),
            ("toollhk", "toolمان"),
            ("repeatablejv", "repeatableتر"),
            ("thinjvdk", "thinترین"),
        ] {
            let d = det.detect_ascii(raw, Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
            assert_eq!(d.tier, ActionTier::AutoFix, "EN {raw:?} should AutoFix: {d:?}");
            assert_eq!(d.target, Some(Lang::Fa));
            assert_eq!(d.replacement.as_deref(), Some(expected));
        }

        // Zero-FP on Lang::En: daemons & abbreviations (`systemd`, `fullhd`) MUST NOT turn into `systemی`/`fullای`!
        for safe_en in ["systemd", "fullhd", "myFunc", "fooBar"] {
            let d = det.detect_ascii(safe_en, Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
            assert_ne!(d.tier, ActionTier::AutoFix, "EN {safe_en:?} must NOT AutoFix: {d:?}");
        }
    }

    #[test]
    fn test_english_camelcase_and_unhyphenated_compounds_recover_safely() {
        let dir = std::env::temp_dir().join("akl_detect_test_en_compounds");
        let _ = fs::create_dir_all(&dir);
        let en_tsv = dir.join("en.tsv");
        let fa_tsv = dir.join("fa.tsv");
        let en_fst = dir.join("en.fst");
        let fa_fst = dir.join("fa.fst");

        fs::write(
            &en_tsv,
            "anti\t4200\ngravity\t4083\nauto\t4300\nlayout\t3435\nfix\t4913\nsub\t4100\nagent\t4908\ncode\t4692\nbase\t4610\npull\t5200\nrequest\t4800\ndark\t5100\nmode\t4500\nfast\t5400\napi\t3800\n",
        )
        .unwrap();
        fs::write(&fa_tsv, "سلام\t6700\n").unwrap();
        build_fst_from_tsv(&en_tsv, &en_fst).unwrap();
        build_fst_from_tsv(&fa_tsv, &fa_fst).unwrap();
        let lex = Lexicon::load_from_paths(&en_fst, &fa_fst).unwrap();
        let det = Detector::new(lex, AppConfig::default());
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();

        // Both CamelCase (`AntiGravity`, `PullRequest`, `FastAPI`) and lowercase compounds
        // (`antigravity`, `autolayout`, `autofix`, `subagent`, `codebase`) recover cleanly on FA.
        for word in [
            "AntiGravity",
            "antigravity",
            "PullRequest",
            "DarkMode",
            "FastAPI",
            "AutoLayout",
            "autolayout",
            "autofix",
            "subagent",
            "codebase",
        ] {
            let d = det.detect_ascii(word, Lang::Fa, PersianLayoutKind::Standard, &ctx, &ex);
            assert_eq!(d.tier, ActionTier::AutoFix, "FA {word:?} should AutoFix: {d:?}");
            assert_eq!(d.target, Some(Lang::En));
            assert_eq!(d.replacement.as_deref(), Some(word));
        }

        // Hybrid Persian suffix on compound EN stem (`AntiGravityها`, `antigravityها`) also works.
        for (raw, expected) in [("AntiGravityih", "AntiGravityها"), ("antigravityih", "antigravityها")] {
            let d = det.detect_ascii(raw, Lang::Fa, PersianLayoutKind::Standard, &ctx, &ex);
            assert_eq!(d.tier, ActionTier::AutoFix, "FA hybrid {raw:?} should AutoFix: {d:?}");
            assert_eq!(d.target, Some(Lang::Fa));
            assert_eq!(d.replacement.as_deref(), Some(expected));
        }

        // On Lang::En, valid English compounds stay PassThrough (AlreadyValidSource / CodeIdentifier).
        for word in ["AntiGravity", "antigravity", "codebase", "PullRequest"] {
            let d = det.detect_ascii(word, Lang::En, PersianLayoutKind::Standard, &ctx, &ex);
            assert_eq!(d.tier, ActionTier::PassThrough, "EN {word:?} must PassThrough: {d:?}");
        }
    }
}
