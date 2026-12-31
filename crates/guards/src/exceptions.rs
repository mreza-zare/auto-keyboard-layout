use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::Path;

use core_types::{AppConfig, DecodedPair, Lang};
use layout::{is_already_clean_fa, normalize_fa};

use crate::{check_hard_guards, classify_casing_shield, GuardContext};

#[derive(Debug, Default)]
pub struct ExceptionStore {
    words: BTreeSet<String>,
}

fn normalize_key(word: &str) -> String {
    let trimmed = word.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.is_ascii() {
        trimmed.to_ascii_lowercase()
    } else {
        normalize_fa(trimmed)
    }
}

fn is_plain_single_script_word(s: &str) -> bool {
    let mut has_latin = false;
    let mut has_persian = false;
    let mut has_upper = false;
    if s.is_empty() {
        return false;
    }
    for c in s.chars() {
        if c.is_ascii_lowercase() {
            has_latin = true;
        } else if c.is_ascii_uppercase() {
            has_latin = true;
            has_upper = true;
        } else if matches!(
            c,
            '\u{0621}'..='\u{0655}'
                | '\u{067e}'
                | '\u{0686}'
                | '\u{0698}'
                | '\u{06a9}'
                | '\u{06af}'
                | '\u{06cc}'
                | '\u{06c0}'
                | '\u{200c}'
        ) {
            has_persian = true;
        } else {
            return false;
        }
    }
    !has_upper && (has_latin ^ has_persian)
}

impl ExceptionStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load_from_path(path: &Path) -> io::Result<Self> {
        let text = fs::read_to_string(path)?;
        let list: Vec<String> = serde_json::from_str(&text)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let mut store = Self::new();
        for w in list {
            let norm = normalize_key(&w);
            if !norm.is_empty() {
                store.words.insert(norm);
            }
        }
        Ok(store)
    }

    /// Atomic persistence via temp sibling file + rename.
    pub fn save_to_path(&self, path: &Path) -> io::Result<()> {
        let list: Vec<&String> = self.words.iter().collect();
        let json = serde_json::to_string_pretty(&list)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let tmp = path.with_extension("tmp");
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        fs::write(&tmp, json)?;
        fs::rename(&tmp, path)
    }

    #[inline]
    pub fn contains_normalized(&self, key: &str) -> bool {
        if self.words.is_empty() {
            return false;
        }
        let trimmed = key.trim();
        if trimmed.is_empty() {
            return false;
        }
        if trimmed.is_ascii() {
            if !trimmed.bytes().any(|b| b.is_ascii_uppercase()) {
                return self.words.contains(trimmed);
            }
            if trimmed.len() <= 64 {
                let mut buf = [0u8; 64];
                for (dst, &b) in buf.iter_mut().zip(trimmed.as_bytes().iter()) {
                    *dst = b.to_ascii_lowercase();
                }
                if let Ok(lower) = std::str::from_utf8(&buf[..trimmed.len()]) {
                    return self.words.contains(lower);
                }
            }
            let norm = trimmed.to_ascii_lowercase();
            return self.words.contains(norm.as_str());
        }
        // Fast path: most hot-path Persian lookups pass `decoded.fa_normalized`, which is
        // already normalized; skip heap allocation unless Arabic variants/diacritics/edges exist.
        if is_already_clean_fa(trimmed) {
            return self.words.contains(trimmed);
        }
        let norm = normalize_fa(trimmed);
        !norm.is_empty() && self.words.contains(norm.as_str())
    }

    pub fn list(&self) -> Vec<String> {
        self.words.iter().cloned().collect()
    }

    pub fn add_manual(&mut self, word: &str) -> bool {
        let norm = normalize_key(word);
        if norm.is_empty() {
            return false;
        }
        self.words.insert(norm)
    }

    pub fn edit_manual(&mut self, old: &str, new: &str) -> bool {
        let old_norm = normalize_key(old);
        let new_norm = normalize_key(new);
        if old_norm.is_empty() || new_norm.is_empty() {
            return false;
        }
        if !self.words.remove(&old_norm) {
            return false;
        }
        self.words.insert(new_norm);
        true
    }

    pub fn remove(&mut self, word: &str) -> bool {
        let norm = normalize_key(word);
        !norm.is_empty() && self.words.remove(&norm)
    }

    /// Strictly refuses to persist secrets, passwords, terminal words, guarded tokens,
    /// or mixed-case / non-single-script inputs to the plaintext exception list.
    pub fn record_auto_exception(
        &mut self,
        key_to_store: &str,
        decoded: &DecodedPair,
        source_lang: Lang,
        _fa_lexicon_known: bool,
        ctx: &GuardContext,
        cfg: &AppConfig,
    ) -> bool {
        if ctx.is_terminal || !is_plain_single_script_word(key_to_store) {
            return false;
        }
        // Always evaluate guards strictly (`fa_lexicon_known = false`) before persisting,
        // and check EN casing shields even on `Lang::Fa` so mixed-case/ALL-CAPS secrets never leak.
        if check_hard_guards(decoded, source_lang, false, ctx, self, cfg).is_some()
            || classify_casing_shield(decoded, Lang::En, false).is_some()
        {
            return false;
        }
        self.add_manual(key_to_store)
    }
}
