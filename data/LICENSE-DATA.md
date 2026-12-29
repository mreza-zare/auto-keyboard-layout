# Data License Notice (`CC BY-SA 4.0`)

The source code of `auto-keyboard-layout` is licensed under `MIT OR Apache-2.0`.

That code license **does NOT apply** to the derived word-frequency and collision artifacts in this directory:

- `en_freq.tsv`
- `fa_freq.tsv`
- `en.fst`
- `fa.fst`
- `collisions_isiri9147.tsv`
- `collisions_legacy.tsv`

## Upstream Sources & Attribution

These files are adapted from **FrequencyWords** by **Hermit Dave**:
- Repository: https://github.com/hermitdave/FrequencyWords
- Files: `content/2018/en/en_50k.txt` and `content/2018/fa/fa_50k.txt`
- Underlying corpus: **OpenSubtitles** (http://www.opensubtitles.org/)

## License

Licensed under the **Creative Commons Attribution-ShareAlike 4.0 International License (CC BY-SA 4.0)**:
https://creativecommons.org/licenses/by-sa/4.0/

## Modifications Made

1. Unicode NFC normalization and Persian/Arabic orthography unification (`ي/ى → ی`, `ك → ک`, `ة → ه`, `أ/إ/ٱ → ا`, explicit composition of `هٔ`/`یٔ`/`آ`/`ؤ`, removal of tatweel, vowel diacritics, and invisible BiDi control marks; trimming edge `ZWNJ` while preserving internal `ZWNJ`).
2. Lowercasing and merging duplicate English entries, plus merging Arabic/Persian duplicate entries after normalization.
3. Strict per-script filtering (removing punctuation entries, subtitle joins with internal punctuation, and stray Latin tokens in Persian; retaining English contraction heads and short words such as `won`, `don`, and `ain` so they remain protected against false EN→FA auto-corrections).
4. Converting raw counts to clamped `zipf_x1000` (`u16` range `0..=9000`) relative to the full raw corpus count per language.
5. Serializing sorted word-to-`zipf_x1000` maps to compact external `.fst` files.
6. Computing dual-layout shift-aware `EN × FA` collision tables (`collisions_isiri9147.tsv`, `collisions_legacy.tsv`).

## Distribution & Technical Separation Rules

- These files are distributed **separately as external data files**.
- They must **never** be embedded via `include_bytes!` into `MIT OR Apache-2.0` Rust binaries or crates.
- No DRM or technical restriction may be applied to restrict access to these `CC BY-SA 4.0` files.
- Before training any Phase 2 neural model weights on these files, a dedicated license review of the resulting model distribution is required (see `docs/decisions.md` `ADR-009`).
