use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use fst::{Map, MapBuilder};

/// Permissive (`MIT OR Apache-2.0`) lowercase English technical-term supplement.
/// Queried only as a fallback when the primary external `en.fst` returns `None`.
#[derive(Debug, Default)]
pub struct TechSupplement {
    map: Option<Map<Vec<u8>>>,
}

impl TechSupplement {
    pub fn empty() -> Self {
        Self { map: None }
    }

    pub fn load_from_tsv(path: &Path) -> io::Result<Self> {
        let text = fs::read_to_string(path)?;
        let mut entries: BTreeMap<String, u16> = BTreeMap::new();
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((word, score_str)) = line.split_once('\t') else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("invalid tech supplement TSV row (missing tab): {line}"),
                ));
            };
            let word = word.trim().to_ascii_lowercase();
            if word.is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "empty word in tech supplement TSV",
                ));
            }
            let score: u16 = score_str.trim().parse().map_err(|e| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("bad zipf_x1000 '{score_str}' in tech supplement TSV: {e}"),
                )
            })?;
            entries
                .entry(word)
                .and_modify(|cur| {
                    if score > *cur {
                        *cur = score;
                    }
                })
                .or_insert(score);
        }

        if entries.is_empty() {
            return Ok(Self::empty());
        }

        let mut builder = MapBuilder::memory();
        for (k, v) in &entries {
            builder
                .insert(k.as_bytes(), *v as u64)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        }
        let bytes = builder
            .into_inner()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let map = Map::new(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(Self { map: Some(map) })
    }

    #[inline]
    pub fn lookup_lower(&self, lower_word: &str) -> Option<u16> {
        self.map
            .as_ref()?
            .get(lower_word.as_bytes())
            .map(|v| v as u16)
    }
}
