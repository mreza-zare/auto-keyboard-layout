# Phase 0: Groundwork, Corpus Audit & Offline Sandbox Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the license-clean Rust workspace, verified dual Persian↔English layout & normalization engine, `source_lang`-aware hard safety guards, normalized CC-BY-SA-audited external `EN`/`FA` lexicons, complete `EN × FA` collision report (both `ISIRI 9147` and `Legacy`), `golden_cases.json` / `zero_fp_corpus.json` test suites, and an offline `akl` CLI sandbox (`build-fst`, `test`, `eval`, `collisions`, `bench`) enforcing `avg ≤ 6.5 µs` (plus `p99` tail reporting) — before writing any Windows keyboard hook.

**Architecture:** A multi-crate Rust workspace (`core-types`, `layout`, `guards`, `detect`, `akl-cli`) with zero Win32 hook dependencies so Phase 0 runs and tests deterministically anywhere. A companion `model/` Python toolchain audits corpus licenses, normalizes Arabic/Persian orthography and `ZWNJ`, builds external compact `FST` artifacts (`zipf_x1000`, separated under `CC BY-SA 4.0` — never `include_bytes!`), and computes the complete shift-aware collision matrix for both `ISIRI 9147` and `Legacy`.

**Tech Stack:** Rust `1.101+` (`fst`, `serde`, `serde_json`, `zeroize`, `clap`, `unicode-normalization`), Python `3.14+` (stdlib only), Git.

**Spec:** [docs/architecture.md](../../architecture.md) (plus [docs/product.md](../../product.md), [docs/decisions.md](../../decisions.md) incl. `ADR-009`, and [docs/oss-research.md](../../oss-research.md)).

*(Scope note: Phases 1, 2, and 3 each get their own plan after Phase 0 produces real collision statistics and validates the offline baseline.)*

## Global Constraints

- Code license: **`MIT OR Apache-2.0`**; derived `FrequencyWords` data files (`en_freq.tsv`, `fa_freq.tsv`, `en.fst`, `fa.fst`, `collisions_*.tsv`) are **external files** explicitly excluded from MIT/Apache and documented under **`CC BY-SA 4.0`** with full §3(a) attribution (incl. **OpenSubtitles** credit, license URL, and list of modifications) in `data/LICENSE-DATA.md` and `THIRD_PARTY_NOTICES.md`. **Never use `include_bytes!`** on `CC BY-SA 4.0` files inside `MIT OR Apache-2.0` crates.
- Clean-room rule: Zero code, constants, or heuristic tables copied from `GPL-3.0` repos (`KeySwitch`, `FluentSwitcher`, `SimpleSwitcher`, `AURA Switcher`). Direct attributions (incl. MIT copyright/permission text) for any adapted `MIT`/`Apache-2.0` vectors/designs (`HomiKey`, `LayoutFixer`, `RightType`, `retype`, `PolterType`, `KeyboardSwitcher`, `KeyFlip`).
- Privacy rule: Zero network calls in Rust crates; zero raw keystroke logging to disk; `Zeroize`/`ZeroizeOnDrop` on `DecodedPair` and sensitive temporary buffers.
- Plaintext exception store rule: User-viewable/editable exceptions list (add/edit/delete, atomic temp+rename write) may live on disk, **except** `record_auto_exception` must strictly veto any token flagged by `check_hard_guards`, password-field/manager/terminal context, seed-phrase window, secret/entropy check, or non-single-script/mixed-case input.
- Digits default: ASCII digits (`0-9`) are **never** auto-converted to Persian digits (`۰-۹`) by default (`convert_digits: false`).
- Dual Persian layouts: Both `PersianStandard` (`ISIRI 9147`, `00050429`) and `PersianLegacy` (Microsoft, `00000429`) supported: `\` = `پ` and `m` = `ئ` on `Legacy`; `m` = `پ` and `\` = `\` on `ISIRI 9147`; `Shift+C` = `ژ` on **both**; `Shift+Space` = `ZWNJ` **only** on `Fa + Standard`; **`Ctrl+Shift+2`** = `ZWNJ` on `Fa + Legacy` (`Shift+Space` on `En`/`Legacy` is a normal space boundary!).
- Layout-safe boundaries: Never split tokens on ASCII `,`, `;`, `'`, `[`, `]` — those keys produce Persian letters (`و`, `ک`, `گ`, `ج`, `چ`).
- Phase 0/1 2-char safety: **Never** silently `AutoFix` 2-char words on `zipf` alone (`fn`→`بد`, `ls`→`مس`, `ln`→`مد`, `ps`→`حس`, `md`→`پی`, `fd`→`بی`, `mv`→`پر`, `cv`→`زر`, `ng`→`دل`, `ld`→`می`, `fi`→`به`, `gh`→`لا`, `vi`→`ره`). Route non-collision 2-char words to `OfferTab` or `PassThrough`.
- Decision latency ceiling: `avg ≤ 6.5 µs` (and report `p95`/`p99`, gate `p99 ≤ 20 µs`) in `--release` over a varied realistic corpus.
- No Phase 1 Windows hooks (`WH_KEYBOARD_LL`), `SendInput`, or GUI code in Phase 0.
- Target OS floor (Phase 1+): Windows 10 `1607+` / Windows 11 (`ToUnicodeEx(..., 0x4)`).
- Toolchain on machine: `rustc 1.101.0`, `cargo 1.101.0`, `Python 3.14.5`, `git`.

## Review Focus

1. **Persian Shift-layer words (`می‌خوام`/`ldBo,hl`, `پروژه`/`mv,Ci`, `رژیم`/`vCdl`, `قرآن`/`rvHk`, `مسئله`/`lsSgi`) & FA→EN `iPhone`/`API` recovery:** `source_lang`-blind `camelCase`/`ALL-CAPS` shields kill all of them. *Pinned in Tasks 3 & 5.*
2. **Entropy math (`log2(10..13) < 3.8`), UUID/hex/Base32/AWS secrets, & plaintext `ExceptionStore` leaks:** `len * H` + format/class checks + strict `record_auto_exception` veto (including `ZeroizeOnDrop` on `DecodedPair`). *Pinned in Task 3.*
3. **`Shift+Space` on `EN`/`Legacy` vs `ISIRI 9147`, `Ctrl+Shift+2` on `Legacy`, `CapsLock`, `AltGr`, `VK_OEM_102`, and shifted ASCII symbols (`:`, `?`, `{`, `}`, `"`):** Prevents Phase 0→1 `KeyEvent` rework and glued words like `"APIdocker"`. *Pinned in Task 2.*
4. **Unicode corruption (`هٔ`, `یٔ`, `آ` decomposed `\u{0653}`–`\u{0655}`), BiDi noise, `fa_50k.txt` noise (`،`, `متاسفم.من`), missing ZWNJ forms, & OpenSubtitles EN contraction fragments (`ain`→`شهد`, `ll`, `ve`, `re`, `don`, `isn`):** *Pinned in Tasks 2, 4, & 5.*
5. **Dual-valid collisions (`of`/`خب`, `an`/`شد`, `hi`/`اه`, `do`/`یخ`, `id`/`هی`, `is`/`هس`, `fad`/`بشی`), 2-char CLI/dev collisions (`fn`/`ls`/`ln`/`ps`/`md`/`mv`), & `Finglish` (`salam`, `chetori`):** Must never falsely `AutoFix`. *Pinned in Tasks 5 & 6.*

---

## File Structure

```text
auto-keyboard-layout/
├── Cargo.toml                         # Workspace root (resolver = "2", shared deps, MIT OR Apache-2.0)
├── .gitignore                         # Ignores /target, data/raw/* (!data/raw_manifest.json), *.pyc, __pycache__
├── LICENSE-MIT / LICENSE-APACHE       # Dual license texts
├── THIRD_PARTY_NOTICES.md             # Full MIT/Apache-2.0 notices + GPL-3.0 clean-room note + FrequencyWords/OpenSubtitles credit
├── data/
│   ├── LICENSE-DATA.md                # Full CC BY-SA 4.0 §3(a) license + OpenSubtitles credit + modification notice + no-include_bytes rule
│   ├── raw_manifest.json              # URLs, license, SHA-256 for en_50k.txt & fa_50k.txt
│   ├── en_freq.tsv                    # Normalized lowercase merged word<TAB>zipf_x1000 (u16 0..=9000)
│   ├── fa_freq.tsv                    # Normalized FA word<TAB>zipf_x1000 (u16 0..=9000)
│   ├── en.fst / fa.fst                # External compact FST maps (word -> zipf_x1000: u64); NEVER include_bytes!
│   ├── collisions_isiri9147.tsv       # Shift-aware EN x FA-Standard collisions (linear freq_ratio)
│   ├── collisions_legacy.tsv          # Shift-aware EN x FA-Legacy collisions (linear freq_ratio)
│   ├── vectors.json                   # Dual-layout physical-key parity vectors (adapted from HomiKey MIT)
│   ├── golden_cases.json              # End-to-end offline decision tests (incl. Shift-layer FA & iPhone/API!)
│   └── zero_fp_corpus.json            # Code, CLI, 2-char dev tokens, URLs, hex, versions, bare domains, Finglish, digits
├── model/
│   ├── normalize_corpus.py            # Corpus cleaner, strict script filter, EN lowercase merge, zipf_x1000
│   ├── extract_collisions.py          # Shift-aware dual-layout collision extractor (linear freq_ratio)
│   └── test_pipeline.py               # unittest suite
└── crates/
    ├── core-types/src/lib.rs          # PersianLayoutKind, KeyCode, KeyEvent, Lang, DecodedPair (ZeroizeOnDrop), Decision, ActionTier, ShieldReason, AppConfig
    ├── layout/src/{lib,keymaps,decoder,normalize}.rs
    ├── guards/src/{lib,entropy,token_shields,exceptions}.rs
    ├── detect/src/{lib,builder,collision}.rs
    └── akl-cli/src/main.rs            # build-fst, test, eval, collisions, bench (avg + p95/p99)
```

---

### Task 1: Workspace Scaffold, Dual License, Notices & `core-types` Crate

**Files:**
- Create: `Cargo.toml`, `.gitignore`, `LICENSE-MIT`, `LICENSE-APACHE`, `THIRD_PARTY_NOTICES.md`, `data/LICENSE-DATA.md`
- Create: `crates/core-types/Cargo.toml`, `crates/core-types/src/lib.rs`

**Interfaces:**
- Produces:
  - `enum PersianLayoutKind { Standard, Legacy }`
  - `enum Lang { En, Fa }`
  - `enum ActionTier { PassThrough, AutoFix, DeferAmbiguous, OfferTab }`
  - `enum ShieldReason { PasswordField, PasswordManager, TerminalContext, HighEntropy, SeedPhrase, Url, Email, Path, CodeIdentifier, AllCaps, HexLiteral, VersionLiteral, BareDomain, DigitsOnly, MixedScript, UserException, ManualSwitchProtected }`
  - `enum KeyCode { Char(char), Oem102, Space, Tab, Enter, Backspace, Delete, Esc, ArrowLeft, ArrowRight, ArrowUp, ArrowDown, Home, End, PageUp, PageDown }` *(US-QWERTY base physical key, never assuming 1:1 char count with decoded output!)*
  - `struct KeyEvent { pub code: KeyCode, pub shift: bool, pub caps_lock: bool, pub ctrl: bool, pub alt: bool, pub alt_gr: bool, pub is_zwnj: bool, pub timestamp_ms: u64 }`
  - `struct DecodedPair { pub en: String, pub fa: String, pub fa_normalized: String, pub shift_flags: Vec<bool> }` *(derives `Zeroize`, `ZeroizeOnDrop`; note `shift_flags` aligns with input key events, NOT output UTF-8 chars!)*
  - `struct Decision { pub tier: ActionTier, pub target: Option<Lang>, pub replacement: Option<String>, pub reason: DecisionReason, pub en_zipf: Option<u16>, pub fa_zipf: Option<u16>, pub confidence: Option<f32> }`
  - `enum DecisionReason { Guard(ShieldReason), ExactCollision, SingleLangLexiconMatch, BorderlineShortWord, NoLexiconMatch, AlreadyValidSource }`
  - `struct AppConfig { pub convert_digits: bool, pub entropy_threshold_bits: f64 }` *(Default: `convert_digits: false`, `entropy_threshold_bits: 3.5`, paired with `total_bits` + format/class checks in Task 3.)*

- [ ] **Step 1: Create root config, `.gitignore`, dual licenses, `THIRD_PARTY_NOTICES.md`, and `data/LICENSE-DATA.md`**
  - `.gitignore` must ignore `/target`, `data/raw/*`, `!data/raw_manifest.json`, `*.pyc`, `__pycache__`.
  - `data/LICENSE-DATA.md` states `CC BY-SA 4.0` URL, credits **Hermit Dave `FrequencyWords` and OpenSubtitles**, documents modifications (normalization, deduplication, noise filtering, `zipf_x1000`, FST conversion), forbids DRM/restriction, and explicitly forbids `include_bytes!` into `MIT OR Apache-2.0` binaries.
  - `THIRD_PARTY_NOTICES.md` includes full MIT copyright/permission text for `HomiKey` (for adapted layout tables/vectors), credits `LayoutFixer`, `RightType`, `retype`, `PolterType`, `KeyboardSwitcher`, `KeyFlip`, and marks `GPL-3.0` repos as clean-room idea references only.
- [ ] **Step 2: Create `Cargo.toml` and `crates/core-types`**
  - Shared deps: `serde`, `serde_json`, `zeroize` (`derive`), `fst = "0.4"`, `clap` (`derive`), `unicode-normalization = "0.1"`.
- [ ] **Step 3: Write unit test in `crates/core-types/src/lib.rs`**
  - Assert `AppConfig::default().convert_digits == false`, `KeyEvent` with `KeyCode::Oem102`/`caps_lock`/`alt_gr` round-trips via `serde_json`, and `DecodedPair` drops cleanly with `ZeroizeOnDrop`.
- [ ] **Step 4: Run `cargo test -p core-types`** → Expected: PASS, zero warnings.
- [ ] **Step 5: Commit** (`chore: initialize Rust workspace, CC-BY-SA data separation, and core-types`).

---

### Task 2: `layout` Crate — Dual Persian Keymaps, `CapsLock`/`AltGr`/`ZWNJ` & NFC-Safe Normalizer

**Files:**
- Create: `crates/layout/Cargo.toml`, `crates/layout/src/{lib,keymaps,decoder,normalize}.rs`
- Create: `data/vectors.json` (adapted from `HomiKey` MIT `tests/vectors.json` + new dual-layout/edge cases)

**Interfaces:**
- Consumes: `core_types::{KeyCode, KeyEvent, Lang, PersianLayoutKind, DecodedPair, AppConfig}`.
- Produces:
  - `pub fn decode_events(events: &[KeyEvent], fa_layout: PersianLayoutKind, cfg: &AppConfig) -> DecodedPair`
    - Handles `caps_lock ^ shift` for EN ASCII letters (`a..=z`) while keeping `shift` (NOT `caps_lock`!) for Persian Shift-layer characters (`ژ`, `آ`, `ئ`, `ZWNJ` on `Shift+B`, `ريال` on `Legacy Shift+R`, mirrored `(`↔`)`).
    - When `ev.ctrl && !ev.alt_gr` or `ev.alt && !ev.alt_gr`, skip emitting normal letters (except `Legacy` `Ctrl+Shift+2` → `ZWNJ`).
  - `pub fn decode_physical_ascii(raw: &str, fa_layout: PersianLayoutKind, cfg: &AppConfig) -> DecodedPair`
    - Maps **both** uppercase ASCII letters (`A-Z`) AND shifted US-QWERTY symbols (`~ ! @ # $ % ^ & * ( ) _ + { } | : " < > ?`) to `(base_key, shift = true)`!
  - `pub fn normalize_fa(input: &str) -> String`
    - Runs `NFC` first; explicitly maps `ه+\u{0654}→ۀ`, `ی+\u{0654}→ئ`, `ا+\u{0653}→آ`, `و+\u{0654}→ؤ`, `ي/ى→ی`, `ك→ک`, `ة→ه`, `أ/إ/ٱ→ا`; strips **vowel diacritics only** (`\u{064B}..=\u{0652}`, `\u{0656}..=\u{065F}`, `\u{0670}` — preserving `\u{0653}`–`\u{0655}` composition!), strips `tatweel` (`\u{0640}`) and invisible BiDi/ZW noise (`\u{200B}`, `\u{200D}`, `\u{200E}`, `\u{200F}`, `\u{202A}..=\u{202E}`, `\u{2066}..=\u{2069}`, `\u{FEFF}`); collapses spaces adjacent to `\u{200C}`, collapses repeated `\u{200C}`, and **trims leading/trailing `\u{200C}`**.
  - `pub fn strip_zwnj(normalized_fa: &str) -> String` *(for ZWNJ-stripped fallback lookup against subtitle-derived `fa.fst`!)*
  - `pub fn is_word_boundary_key(ev: &KeyEvent, source_lang: Lang, fa_layout: PersianLayoutKind) -> bool`
    - `false` for `,`, `;`, `'`, `[`, `]`, `\` (on `Legacy`), `ev.is_zwnj`, `(source_lang == Fa && fa_layout == Standard && ev.code == Space && ev.shift)`, and `(source_lang == Fa && fa_layout == Legacy && ev.ctrl && ev.shift && matches!(ev.code, Char('2')))`.
    - `true` for `Space` (on `En` or `Legacy` even when `shift == true`!), `Tab`, `Enter`, `Esc`, `Backspace`, `Delete`, nav/arrow keys.

- [ ] **Step 1: Author `data/vectors.json`**
  - Include `HomiKey` MIT cases (`sghl`↔`سلام`, `اثممخ`↔`hello`, `ldBo,hil`↔`می‌خواهم`, `mnv`↔`پدر` Std, `C`→`ژ`, `?`→`؟`, `&`→`،`, `"`→`؛`, `L`→`«`, `K`→`»`, `(hi)`→`)اه(`) + `Legacy` cases (`\aj`→`پشت`, `\nv`→`پدر`, `100R`→`۱۰۰ريال`, `m`→`ئ`) + `]x,vd`→`چطوری` + `a;g`→`شکل` + `'d`→`گی` + `iPhone` / `API` + digits default `123`→`"123"` vs `convert_digits:true`→`"۱۲۳"` + normalization cases (`اين`, `كتاب`, `مدرسة`, `أحمد`, `ه\u{0654}`→`ۀ`, `ا\u{0653}`→`آ`, `\u{200C}می  \u{200C}\u{200C}خوام\u{200C}`→`می‌خوام`, BiDi marks stripped).
  - *(Note: removed old invalid Russian `Ghbd` example and clarified `Shift+C` = `ژ` on **both** layouts!)*
- [ ] **Step 2: Write failing tests in `crates/layout/src/lib.rs`**
  - Cover all `vectors.json` cases, `CapsLock` (`caps_lock=true` on `sghl` → `en="SGHL"`, `fa="سلام"` without Shift-layer corruption!), `is_word_boundary_key` for `EN + Shift+Space` (`true`!), `Legacy + Shift+Space` (`true`!), `Legacy + Ctrl+Shift+2` (`false`!), `Standard + Shift+Space` (`false`!), `, ; ' [ ]` (`false`!), `decode_physical_ascii` for `https://example.com` and `foo_bar?` (shifted `:`, `?`, `_`!).
- [ ] **Step 3: Run `cargo test -p layout`** → Expected: FAIL.
- [ ] **Step 4: Implement `keymaps.rs`, `decoder.rs`, `normalize.rs`, `lib.rs`** (exact 47-key tables verified against `HomiKey` `Layouts.cs`, plus `KeyCode::Oem102` mapped cleanly).
- [ ] **Step 5: Run `cargo test -p layout`** → Expected: PASS.
- [ ] **Step 6: Commit** (`feat(layout): add dual Persian keymaps, CapsLock/AltGr/ZWNJ decoder, and NFC normalizer`).

---

### Task 3: `guards` Crate — `source_lang`-Aware Shields, Hardened Entropy/Format Veto & Atomic `ExceptionStore`

**Files:**
- Create: `crates/guards/Cargo.toml`, `crates/guards/src/{lib,entropy,token_shields,exceptions}.rs`

**Interfaces:**
- Consumes: `core_types::{AppConfig, DecodedPair, Lang, ShieldReason}`.
- Produces:
  - `pub struct GuardContext { pub is_password_field: bool, pub is_password_manager: bool, pub is_terminal: bool, pub manual_switch_protected: bool, pub seed_phrase_window: bool }`
  - `pub fn shannon_entropy_bits(s: &str) -> f64` *(stack-only `[u16; 128]` for ASCII, zero heap alloc!)*
  - `pub fn is_high_entropy_secret(s: &str, threshold_bits: f64) -> bool`
    - Returns `true` if ANY of:
      - known secret prefix (`sk-`, `ghp_`, `github_pat_`, `glpat-`, `xoxb-`, `xoxp-`, `AKIA`)
      - UUID format (`8-4-4-4-12` hex)
      - hex string `len >= 16` (`0-9a-fA-F`, or `0x`-prefixed `>= 6` hex chars → `HexLiteral`)
      - Base32-like `len >= 16` (`A-Z2-7` with digits)
      - `len > 24` single token
      - `len >= 8` with `>= 3` char classes (lower, upper, digit, symbol)
      - `total_bits = len * H >= 44.0` (catches length-10..13 high-randomness secrets that `H >= 3.8` mathematically missed!) OR (`len >= 14 && H >= threshold_bits` when not pure single-script alpha — sparing English words like `"uncopyrightable"`!)
  - `pub fn check_hard_guards(decoded: &DecodedPair, source_lang: Lang, fa_lexicon_known: bool, ctx: &GuardContext, exceptions: &ExceptionStore, cfg: &AppConfig) -> Option<ShieldReason>`
    - Always runs: `PasswordField`, `PasswordManager`, `ManualSwitchProtected`, `UserException`, `HighEntropy`/`HexLiteral`, `SeedPhrase`, `Url`, `Email`, `Path`, `DigitsOnly`, `VersionLiteral` (`v1.2.3` / `1.2.3`), `BareDomain` (`github.com` when `source_lang == En` and `.` is NOT a letter key!).
    - **Crucial `source_lang`-aware rule (fixes C1!):**
      - When `source_lang == Lang::Fa`: **skip** `camelCase` and `ALL-CAPS` shields (so `iPhone` / `API` / `GitHub` recover!).
      - When `source_lang == Lang::En`: trigger `CodeIdentifier` (`camelCase`/`snake_case`) or `AllCaps` **only when `!fa_lexicon_known`** (so `می‌خوام`/`ldBo,hl`, `پروژه`/`mv,Ci`, `رژیم`/`vCdl`, `قرآن`/`rvHk`, `مسئله`/`lsSgi` are never killed!).
  - `pub struct ExceptionStore` with `new`, `load_from_path`, `save_to_path` (**atomic write: temp file + rename**), `contains_normalized(&self, key: &str)`, `list`, `add_manual` (rejects empty/whitespace!), `edit_manual` (rejects empty/whitespace!), `remove`, and `record_auto_exception(&mut self, key_to_store: &str, decoded: &DecodedPair, source_lang: Lang, fa_lexicon_known: bool, ctx: &GuardContext, cfg: &AppConfig) -> bool` (**strictly returns `false` if `ctx.is_terminal` OR `check_hard_guards(...)` is `Some(_)` OR `key_to_store` is not plain single-script lowercase/normalized word!**).

- [ ] **Step 1: Write failing tests in `crates/guards/src/lib.rs`**
  - Test `is_high_entropy_secret`: catches `xK9mP2qR7tW4z` (len 13!), UUID `550e8400-e29b-41d4-a716-446655440000`, MD5 `d41d8cd98f00b204e9800998ecf8427e`, Base32 `JBSWY3DPEHPK3PXP`, AWS `AKIAIOSFODNN7EXAMPLE`, `sk-Ab9xQ2mZ7pL4vR1w`, `P@ssw0rd!`, `0xdeadbeef`; does **NOT** block `"programming"`, `"سلامتی"`, or `"uncopyrightable"`.
  - Test `source_lang`-aware shields:
    - `ldBo,hl` (`می‌خوام`), `mv,Ci` (`پروژه`), `vCdl` (`رژیم`), `rvHk` (`قرآن`), `lsSgi` (`مسئله`) with `source_lang=En, fa_lexicon_known=true` → `None`!
    - `myFunc`, `user_id`, `HTTP` with `source_lang=En, fa_lexicon_known=false` → blocked!
    - `iPhone`, `API` with `source_lang=Fa` → `None`!
  - Test `v1.2.3`, `github.com`, `https://example.com`, `user@domain.com`, `C:\Users\a\b.rs`, `]x,vd`, `a;g`, `'d`.
  - Test `ExceptionStore`: CRUD + reject empty/whitespace + atomic temp-file save/load + `record_auto_exception` vetoes `Url`, `CodeIdentifier`, `TerminalContext`, `PasswordField`, `SeedPhrase`, `P@ssw0rd!`, UUID, and mixed-case tokens.
- [ ] **Step 2: Run `cargo test -p guards`** → Expected: FAIL.
- [ ] **Step 3: Implement `entropy.rs`, `token_shields.rs`, `exceptions.rs`, `lib.rs`**.
- [ ] **Step 4: Run `cargo test -p guards`** → Expected: PASS.
- [ ] **Step 5: Commit** (`feat(guards): add source-aware shields, hardened entropy/format veto, and atomic exception store`).

---

### Task 4: `model/` Python Pipeline — License-Audited Normalization (`zipf_x1000`) & Shift-Aware `EN × FA` Collisions

**Files:**
- Create: `model/normalize_corpus.py`, `model/extract_collisions.py`, `model/test_pipeline.py`
- Create: `data/raw_manifest.json`
- Generated external `CC BY-SA 4.0` files: `data/en_freq.tsv`, `data/fa_freq.tsv`, `data/collisions_isiri9147.tsv`, `data/collisions_legacy.tsv`

**Interfaces:**
- `normalize_corpus.py --en-in <path> --fa-in <path> --en-out data/en_freq.tsv --fa-out data/fa_freq.tsv`:
  - Computes `total_count` over the **full raw corpus sum per language before filtering** (guarded against `<= 0`).
  - Converts `zipf_x1000 = max(0, min(9000, round(1000 * (log10(count / total_count) + 9.0))))` (fits safely in `u16`!).
  - **EN:** lowercases & aggregates counts (`"May"` + `"may"` merge!), enforces `^[a-z]+$`, drops known OpenSubtitles contraction fragments (`ll`, `ve`, `re`, `don`, `isn`, `ain`, `didn`, `doesn`, `wouldn`, `shouldn`, `couldn`, `won`, `shan`, `aren`, `weren`, `hasn`, `haven`, `hadn`), keeps 1-letter allowlist `{"a", "i"}`.
  - **FA:** applies exact Task 2 `normalize_fa` (NFC + `هٔ`/`یٔ`/`آ` before vowel stripping, `ي/ك/ة/أ/إ`, tatweel, BiDi cleanup, trim edge `ZWNJ`, keep internal `ZWNJ`), enforces strict Persian script regex (`^[\u0621-\u0655\u067e\u0686\u0698\u06a9\u06af\u06cc\u06c0\u200c]+$` — drops `،`, `متاسفم.من`, Latin junk, trailing empty lines!), merges normalized counts (`اين`+`این`!), keeps 1-letter allowlist `{"و"}`.
  - Prints JSON audit summary (raw count, filtered noise, contraction fragments dropped, Arabic variants merged, final count).
- `extract_collisions.py --en data/en_freq.tsv --fa data/fa_freq.tsv --vectors data/vectors.json --out-dir data/`:
  - Self-verifies layout tables against `data/vectors.json` on startup!
  - Computes **linear** `freq_ratio = 10 ** ((en_zipf - fa_zipf) / 1000.0)` (zero `ZeroDivisionError` risk!).
  - Emits column `shift_sensitive` (`0` = pure unshifted collision, `1` = requires Shift-layer key such as `Shift+H=آ`/`Shift+C=ژ`), sorted by `min(en_zipf, fa_zipf)` desc: `keys\tshift_sensitive\ten_word\ten_zipf\tfa_word\tfa_zipf\tfreq_ratio`.
  - Prints top 30 pure collisions + count of `Legacy`-only vs `ISIRI`-only collisions (`\`/`m`).

- [ ] **Step 1: Write failing `model/test_pipeline.py`**
  - Verify EN lowercase merge (`May`+`may`), contraction drop (`ain`, `don`), FA punctuation/dot drop (`،`, `متاسفم.من`), FA Arabic merge (`اين`+`این`), `ه+\u{0654}`→`ۀ`, `zipf_x1000` clamping (`0..=9000`), linear `freq_ratio`, exact collisions (`of`/`خب`, `an`/`شد`, `hi`/`اه`, `do`/`یخ`, `id`/`هی`, `is`/`هس`, `fad`/`بشی`), `shift_sensitive` tagging (`Ha`/`آش`), and `Legacy` `\` vs `Standard` `m` divergence.
- [ ] **Step 2: Run `python -m unittest model/test_pipeline.py`** → Expected: FAIL.
- [ ] **Step 3: Implement `normalize_corpus.py` and `extract_collisions.py`** (stdlib only).
- [ ] **Step 4: Run `python -m unittest model/test_pipeline.py`** → Expected: PASS.
- [ ] **Step 5: Fetch `en_50k.txt` & `fa_50k.txt` (from Hermit Dave `FrequencyWords`, `CC BY-SA 4.0`) into gitignored `data/raw/`, record URLs + SHA-256 in `data/raw_manifest.json`, and run both scripts**
  ```powershell
  python model/normalize_corpus.py --en-in data/raw/en_50k.txt --fa-in data/raw/fa_50k.txt --en-out data/en_freq.tsv --fa-out data/fa_freq.tsv
  python model/extract_collisions.py --en data/en_freq.tsv --fa data/fa_freq.tsv --vectors data/vectors.json --out-dir data/
  ```
- [ ] **Step 6: Commit** (`feat(model): add CC-BY-SA audited corpus normalizer and shift-aware ENxFA collision extractor`).

---

### Task 5: `detect` Crate — External `FST` (`zipf_x1000`), Normalized Lookup & Safe Phase 0 Rules

**Files:**
- Create: `crates/detect/Cargo.toml`, `crates/detect/src/{lib,builder,collision}.rs`

**Interfaces:**
- Consumes: `core_types::*`, `layout::{decode_events, decode_physical_ascii, normalize_fa, strip_zwnj}`, `guards::{check_hard_guards, ExceptionStore, GuardContext}`.
- Produces:
  - `pub fn build_fst_from_tsv(tsv_path: &Path, fst_out: &Path) -> io::Result<usize>` *(deduplicates keys keeping **max** `zipf_x1000`, sorts strictly, writes `fst::Map` to external file — never `include_bytes!`!)*
  - `pub struct Lexicon { en: fst::Map<Vec<u8>>, fa: fst::Map<Vec<u8>> }`
    - `pub fn load_from_paths(en_fst: &Path, fa_fst: &Path) -> io::Result<Self>`
    - `pub fn lookup_en_lower(&self, lower_word: &str) -> Option<u16>` *(zero alloc when already lowercase!)*
    - `pub fn lookup_fa_normalized(&self, norm_word: &str) -> Option<u16>` *(checks exact normalized key first, then `strip_zwnj(norm_word)` fallback when `\u{200C}` is present!)*
  - `pub struct Detector { ... }`
    - `pub fn new(lexicon: Lexicon, cfg: AppConfig) -> Self`
    - `pub fn detect_events(&self, events: &[KeyEvent], source_lang: Lang, fa_layout: PersianLayoutKind, ctx: &GuardContext, exceptions: &ExceptionStore) -> Decision`
    - `pub fn detect_ascii(&self, raw: &str, source_lang: Lang, fa_layout: PersianLayoutKind, ctx: &GuardContext, exceptions: &ExceptionStore) -> Decision`
  - **Exact Phase 0 decision order (zero redundant `normalize_fa`!):**
    1. Decode events → `decoded` (`ZeroizeOnDrop`).
    2. Compute `en_zipf` and `fa_zipf` (with ZWNJ-stripped fallback for `fa`!).
    3. Call `check_hard_guards(&decoded, source_lang, fa_zipf.is_some(), ctx, exceptions, &self.cfg)` → if `Some(r)`, `PassThrough` with `Guard(r)`.
    4. Use **`letter_count = decoded.fa_normalized.chars().count()`** (or `events.len()` / `.chars().count()`, **never** UTF-8 byte `.len()`!).
    5. Both `en_zipf.is_some() && fa_zipf.is_some()` → `PassThrough`, `ExactCollision`.
    6. Only target matched:
       - `letter_count <= 1` → `PassThrough`, `BorderlineShortWord`.
       - **`letter_count == 2` → `OfferTab`, `BorderlineShortWord`** *(no silent 2-char `AutoFix` in Phase 0/1!)*
       - `letter_count >= 3` → `AutoFix`, `SingleLangLexiconMatch`.
    7. Only source matched → `PassThrough`, `AlreadyValidSource`.
    8. Neither → `PassThrough`, `NoLexiconMatch`.

- [ ] **Step 1: Write failing tests in `crates/detect/src/lib.rs`**
  - Cover `]x,vd`→`چطوری`, `Legacy` `\aj`→`پشت` (vs `Standard` non-match), `FA→EN` `iPhone`/`API` Shift recovery, `EN→FA` Shift-layer words (`می‌خوام` via ZWNJ-stripped fallback, `پروژه`, `رژیم`, `قرآن`, `مسئله`), exact collisions (`of`/`an`/`hi`/`do`/`id`/`is`/`fad` → `ExactCollision`), 2-char CLI tokens (`fn`/`ls`/`ln`/`ps`/`md`/`mv` → NOT `AutoFix`!), single-char UTF-8 `"و"` (`chars().count()==1`, byte len 2 → `BorderlineShortWord`!), `salam` / `https://github.com` / `sk-Ab9xQ2mZ7pL4vR1w` / `ExceptionStore`.
- [ ] **Step 2: Run `cargo test -p detect`** → Expected: FAIL.
- [ ] **Step 3: Implement `builder.rs`, `collision.rs`, `lib.rs`**.
- [ ] **Step 4: Run `cargo test -p detect`** → Expected: PASS.
- [ ] **Step 5: Commit** (`feat(detect): add external FST+zipf_x1000 detector with Shift-aware guards and 2-char safety`).

---

### Task 6: Curated Corpora & `akl` Offline CLI Sandbox (`avg ≤ 6.5 µs`, `p99 ≤ 20 µs`)

**Files:**
- Create: `data/golden_cases.json`, `data/zero_fp_corpus.json`
- Create: `crates/akl-cli/Cargo.toml`, `crates/akl-cli/src/main.rs`
- Generated external `CC BY-SA 4.0` files: `data/en.fst`, `data/fa.fst`

**Interfaces:**
- Subcommands: `build-fst`, `test "<phrase>" [--from en|fa] [--layout standard|legacy]`, `eval`, `collisions [--top 30] [--layout standard|legacy]`, `bench [--iters 200000]`.
- `akl bench` runs across a **varied realistic corpus** (EN words, FA-on-EN incl. `]x,vd`, EN-on-FA incl. `iPhone`, collisions, URLs, secrets, ZWNJ words) and prints `avg`, `p50`, `p95`, `p99` in `µs`; exits non-zero if `avg > 6.5 µs` OR `p99 > 20.0 µs`.

- [ ] **Step 1: Author `data/golden_cases.json` (≥ 50 cases) and `data/zero_fp_corpus.json` (≥ 80 cases)**
  - `golden_cases.json` adds `ldBo,hl` (`می‌خوام`), `mv,Ci` (`پروژه`), `vCdl` (`رژیم`), `rvHk` (`قرآن`), `lsSgi` (`مسئله`), `iPhone`, `API`, `Legacy` `\aj` (`پشت`), exact collisions, and 2-char `OfferTab` cases.
  - `zero_fp_corpus.json` includes `fn`, `ls`, `ln`, `ps`, `md`, `fd`, `mv`, `cv`, `ng`, `ld`, `fi`, `gh`, `vi`, `ain`, `v1.2.3`, `github.com`, `0xdeadbeef`, UUID, MD5, Base32, AWS key, `P@ssw0rd!`, `123`, `8080`, `docker`, `git`, `cargo`, Persian names, and Finglish (`salam`, `chetori`, `khoobi`, `mersi`, `khodafez`, `dadash`).
- [ ] **Step 2: Implement `crates/akl-cli/src/main.rs`**.
- [ ] **Step 3: Build FSTs & run `eval`, `test`, `collisions`**
  ```powershell
  cargo run --release -p akl-cli -- build-fst --en-tsv data/en_freq.tsv --fa-tsv data/fa_freq.tsv --en-out data/en.fst --fa-out data/fa.fst
  cargo run --release -p akl-cli -- eval
  cargo run --release -p akl-cli -- test "of sghl ]x,vd salam docker ls 123"
  cargo run --release -p akl-cli -- collisions --top 25
  ```
  Expected: exit `0`, **0 FP** on `zero_fp_corpus.json`, **100% pass** on `golden_cases.json`.
- [ ] **Step 4: Commit** (`feat(cli): add hardened evaluation corpora and akl offline sandbox`).

---

### Task 7: Latency Gate (`avg ≤ 6.5 µs`, `p99 ≤ 20 µs`) & Phase 0 Exit Audit

**Files:**
- Modify: `docs/architecture.md`, `docs/index.md`, `docs/product.md` (record verified Phase 0 exit metrics and register `data/LICENSE-DATA.md` + `THIRD_PARTY_NOTICES.md` in `docs/index.md`).

- [ ] **Step 1: Run `cargo test --workspace --release` and `python -m unittest model/test_pipeline.py`** → Expected: all PASS.
- [ ] **Step 2: Run `cargo run --release -p akl-cli -- bench --iters 200000`** → Expected: `avg ≤ 6.5 µs`, `p99 ≤ 20 µs`, exit `0`.
- [ ] **Step 3: Audit hygiene & licenses** (`git status`, no `include_bytes!` of `CC BY-SA` data, no `GPL-3.0` code, no Win32 hooks, `data/raw/*` ignored except `raw_manifest.json`).
- [ ] **Step 4: Update docs with measured numbers and commit** (`docs: record Phase 0 exit audit and benchmark results`).

---

## Self-Review Checklist (Passed)
1. Every audit item (`C1`–`C5`, `H1`–`H6`, `M1`–`M3`) is fixed directly in the owning task or recorded in `docs/architecture.md` + `ADR-009` for Phase 1+.
2. Types/signatures (`KeyCode`, `KeyEvent`, `DecodedPair`, `Decision`, `ShieldReason`, `GuardContext`, `ExceptionStore`, `Lexicon`, `Detector`) match identically across Tasks 1–6.
3. All Persian keystroke examples verified (`sghl`=`سلام`, `]x,vd`=`چطوری`, `a;g`=`شکل`, `o,fd`=`خوبی`, `'d`=`گی`, `ldBo,hl`=`می‌خوام`, `mv,Ci`=`پروژه`, `vCdl`=`رژیم`, `rvHk`=`قرآن`, `lsSgi`=`مسئله`, `Legacy \aj`=`پشت`, `اثممخ`=`hello`, `یخزنثق`=`docker`, `Shift+C`=`ژ` on both layouts).
4. Zero `include_bytes!` on `CC BY-SA 4.0` files; zero network calls at runtime; `data/raw/*` gitignored except manifest.
