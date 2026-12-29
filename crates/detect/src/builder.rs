use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::Path;

use fst::MapBuilder;

/// Build an external sorted FST map (`word -> zipf_x1000: u64`) from a TSV file.
/// Deduplicates identical keys keeping the maximum `zipf_x1000`.
pub fn build_fst_from_tsv(tsv_path: &Path, fst_out: &Path) -> io::Result<usize> {
    let text = fs::read_to_string(tsv_path)?;
    let mut entries: BTreeMap<String, u64> = BTreeMap::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let Some((word, score_str)) = line.split_once('\t') else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("invalid TSV row (missing tab): {line}"),
            ));
        };
        let score: u64 = score_str.parse().map_err(|e| {
            io::Error::new(io::ErrorKind::InvalidData, format!("bad zipf value '{score_str}': {e}"))
        })?;
        entries
            .entry(word.to_owned())
            .and_modify(|cur| {
                if score > *cur {
                    *cur = score;
                }
            })
            .or_insert(score);
    }

    if let Some(parent) = fst_out.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let tmp = fst_out.with_extension("fst.tmp");
    let writer = BufWriter::new(File::create(&tmp)?);
    let mut builder = MapBuilder::new(writer)
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
    for (k, v) in &entries {
        builder
            .insert(k.as_bytes(), *v)
            .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
    }
    builder
        .finish()
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e))?;
    fs::rename(&tmp, fst_out)?;
    Ok(entries.len())
}
