use core_types::DecodedPair;
use zeroize::Zeroize;

pub const SEED_PERSISTENCE_VETO_MS: u64 = 60_000;
pub const SEED_RUN_THRESHOLD: u8 = 4;

const MIN_WORD_LEN: usize = 3;
const MAX_WORD_LEN: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SeedStatus {
    pub active_word_run: bool,
    pub persistence_vetoed: bool,
}

/// Zero-allocation BIP-0039 seed-phrase detector.
///
/// Loads only the static public wordlist and tracks `consecutive` matched tokens
/// plus a 60 s `persistence_veto_until_ms` timestamp — zero user words are ever retained.
#[derive(Debug, Clone, Default)]
pub struct SeedTracker {
    words: Vec<[u8; MAX_WORD_LEN]>,
    consecutive: u8,
    persistence_veto_until_ms: u64,
}

impl SeedTracker {
    /// Parses a newline-separated BIP-0039 English wordlist (3..=8 lowercase ASCII letters).
    pub fn from_wordlist_str(content: &str) -> Result<Self, String> {
        let mut words = Vec::with_capacity(2048);
        for (idx, raw_line) in content.lines().enumerate() {
            let word = raw_line.trim();
            if word.is_empty() {
                continue;
            }
            let bytes = word.as_bytes();
            if !(MIN_WORD_LEN..=MAX_WORD_LEN).contains(&bytes.len())
                || !bytes.iter().all(u8::is_ascii_lowercase)
            {
                return Err(format!("invalid BIP-0039 word at line {}", idx + 1));
            }
            let mut slot = [0u8; MAX_WORD_LEN];
            slot[..bytes.len()].copy_from_slice(bytes);
            words.push(slot);
        }
        if words.is_empty() {
            return Err(String::from("empty BIP-0039 wordlist"));
        }
        words.sort_unstable();
        words.dedup();
        Ok(Self {
            words,
            consecutive: 0,
            persistence_veto_until_ms: 0,
        })
    }

    pub fn empty() -> Self {
        Self::default()
    }

    #[inline]
    pub fn word_count(&self) -> usize {
        self.words.len()
    }

    /// Checks `decoded.en` against the static wordlist using a zeroized stack `[u8; 8]` buffer.
    #[inline]
    fn contains_en_token(&self, token: &str) -> bool {
        if self.words.is_empty() {
            return false;
        }
        let bytes = token.as_bytes();
        if !(MIN_WORD_LEN..=MAX_WORD_LEN).contains(&bytes.len()) {
            return false;
        }
        let mut buf = [0u8; MAX_WORD_LEN];
        for (dst, &b) in buf.iter_mut().zip(bytes.iter()) {
            if b.is_ascii_lowercase() {
                *dst = b;
            } else if b.is_ascii_uppercase() {
                *dst = b + 32;
            } else {
                buf.zeroize();
                return false;
            }
        }
        let found = self.words.binary_search(&buf).is_ok();
        buf.zeroize();
        found
    }

    /// Observes the current word's `DecodedPair` at `now_ms`.
    ///
    /// A 4-word consecutive BIP-0039 run sets `active_word_run = true` (until a non-BIP-39
    /// word or `on_sentence_or_focus_reset`) and latches `persistence_vetoed` for `60_000 ms`.
    pub fn observe(&mut self, decoded: &DecodedPair, now_ms: u64) -> SeedStatus {
        if self.contains_en_token(&decoded.en) {
            self.consecutive = self.consecutive.saturating_add(1);
            if self.consecutive >= SEED_RUN_THRESHOLD {
                let veto_until = now_ms.saturating_add(SEED_PERSISTENCE_VETO_MS);
                if veto_until > self.persistence_veto_until_ms {
                    self.persistence_veto_until_ms = veto_until;
                }
            }
        } else {
            self.consecutive = 0;
        }

        SeedStatus {
            active_word_run: self.consecutive >= SEED_RUN_THRESHOLD,
            persistence_vetoed: self.is_persistence_vetoed(now_ms),
        }
    }

    #[inline]
    pub fn is_persistence_vetoed(&self, now_ms: u64) -> bool {
        now_ms < self.persistence_veto_until_ms
    }

    /// Clears the active consecutive-word streak immediately on `Enter` or focus change
    /// without clearing the 60 s auto-persistence veto latch.
    #[inline]
    pub fn on_sentence_or_focus_reset(&mut self) {
        self.consecutive = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_types::{AppConfig, PersianLayoutKind};
    use layout::decode_physical_ascii;
    use std::path::Path;

    fn dec(raw: &str) -> DecodedPair {
        decode_physical_ascii(raw, PersianLayoutKind::Standard, &AppConfig::default())
    }

    #[test]
    fn test_seed_tracker_4word_run_separates_sentence_state_from_60s_persistence_veto() {
        let mut tracker = SeedTracker::from_wordlist_str(
            "abandon\nability\nable\nabout\nabove\nabsent\nabsorb\nabstract\n",
        )
        .expect("valid wordlist");

        let t0 = 10_000u64;
        assert_eq!(
            tracker.observe(&dec("abandon"), t0),
            SeedStatus {
                active_word_run: false,
                persistence_vetoed: false,
            }
        );
        assert_eq!(
            tracker.observe(&dec("ability"), t0 + 100),
            SeedStatus {
                active_word_run: false,
                persistence_vetoed: false,
            }
        );
        assert_eq!(
            tracker.observe(&dec("able"), t0 + 200),
            SeedStatus {
                active_word_run: false,
                persistence_vetoed: false,
            }
        );

        let fourth_ts = t0 + 300;
        assert_eq!(
            tracker.observe(&dec("about"), fourth_ts),
            SeedStatus {
                active_word_run: true,
                persistence_vetoed: true,
            }
        );
        assert!(tracker.is_persistence_vetoed(fourth_ts + 59_999));

        // Non-BIP-39 word clears active_word_run immediately, while 60 s persistence veto stays latched.
        assert_eq!(
            tracker.observe(&dec("hello"), fourth_ts + 500),
            SeedStatus {
                active_word_run: false,
                persistence_vetoed: true,
            }
        );
        assert!(tracker.is_persistence_vetoed(fourth_ts + 59_999));
        assert!(!tracker.is_persistence_vetoed(fourth_ts + 60_000));

        // Re-trigger 4-word run, then verify on_sentence_or_focus_reset clears active run but keeps 60 s veto.
        let t1 = 100_000u64;
        for (i, w) in ["abandon", "ability", "able", "about"].iter().enumerate() {
            let st = tracker.observe(&dec(w), t1 + (i as u64) * 50);
            if i == 3 {
                assert!(st.active_word_run && st.persistence_vetoed);
            }
        }
        tracker.on_sentence_or_focus_reset();
        assert!(tracker.is_persistence_vetoed(t1 + 150 + 59_999));
        assert!(!tracker.is_persistence_vetoed(t1 + 150 + 60_000));
        // Streak was reset, so a single BIP-39 word must not re-activate active_word_run.
        assert_eq!(
            tracker.observe(&dec("above"), t1 + 500),
            SeedStatus {
                active_word_run: false,
                persistence_vetoed: true,
            }
        );
    }

    #[test]
    fn test_seed_tracker_checks_wrong_layout_decoded_en_with_zero_heap_alloc_for_long_words() {
        let mut tracker = SeedTracker::from_wordlist_str(
            "abandon\nability\nable\nabout\nabove\nabsent\n",
        )
        .expect("valid wordlist");

        // Simulates typing BIP-39 words while active layout was Persian: `fa` has Persian chars,
        // while `decoded.en` holds the physical US-QWERTY keystrokes (mixed case included).
        let wrong_layout_words = ["Abandon", "ability", "ABLE", "about"];
        for (i, raw) in wrong_layout_words.iter().enumerate() {
            let pair = dec(raw);
            assert_ne!(pair.fa, pair.en);
            let status = tracker.observe(&pair, 5_000 + (i as u64) * 10);
            if i < 3 {
                assert!(!status.active_word_run);
            } else {
                assert!(status.active_word_run);
                assert!(status.persistence_vetoed);
            }
        }

        // 9+ char and <3 char tokens must skip lookup and break the active run without heap alloc.
        let long_status = tracker.observe(&dec("supercalifragilistic"), 5_100);
        assert!(!long_status.active_word_run);
        assert!(long_status.persistence_vetoed);

        // Streak broken by long word, so next 1 BIP-39 word is count 1, not 5.
        let after_long = tracker.observe(&dec("above"), 5_200);
        assert!(!after_long.active_word_run);

        let short_status = tracker.observe(&dec("ab"), 5_300);
        assert!(!short_status.active_word_run);
    }

    #[test]
    fn test_seed_tracker_loads_canonical_2048_wordlist_and_handles_empty_and_invalid() {
        assert!(SeedTracker::from_wordlist_str("   \n\n").is_err());
        assert!(SeedTracker::from_wordlist_str("toolongword\n").is_err());
        assert!(SeedTracker::from_wordlist_str("ab\n").is_err());
        assert!(SeedTracker::from_wordlist_str("Abandon\n").is_err());

        let mut empty = SeedTracker::empty();
        assert_eq!(empty.word_count(), 0);
        assert_eq!(
            empty.observe(&dec("abandon"), 0),
            SeedStatus {
                active_word_run: false,
                persistence_vetoed: false,
            }
        );

        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/bip39_en.txt");
        let content = std::fs::read_to_string(&path).expect("read data/bip39_en.txt");
        let mut tracker = SeedTracker::from_wordlist_str(&content).expect("parse 2048 BIP-39 words");
        assert_eq!(tracker.word_count(), 2048);

        // Boundary 3-char ("act") and 8-char ("abstract") words plus first ("abandon") & last ("zoo").
        for (i, w) in ["abandon", "act", "abstract", "zoo"].iter().enumerate() {
            let st = tracker.observe(&dec(w), i as u64 * 100);
            assert_eq!(st.active_word_run, i == 3);
            assert_eq!(st.persistence_vetoed, i == 3);
        }
        // Non-alpha token inside 3..=8 byte window breaks the run cleanly.
        let non_alpha = tracker.observe(&dec("ab12"), 400);
        assert!(!non_alpha.active_word_run);
        assert!(non_alpha.persistence_vetoed);
    }
}
