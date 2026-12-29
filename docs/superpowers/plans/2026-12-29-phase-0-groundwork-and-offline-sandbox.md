# Phase 0: Groundwork, Corpus Audit & Offline Sandbox Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the license-clean Rust workspace, verified dual Persian↔English layout & normalization engine, hard safety guards, normalized CC-BY-SA-audited `EN`/`FA` lexicons, complete `EN × FA` collision report, `golden_cases.json` / `zero_fp_corpus.json` test suites, and an offline `akl` CLI sandbox (`test`, `collisions`, `bench`) enforcing `≤ 6.5 µs` average decision latency — before writing any Windows keyboard hook.

**Architecture:** A multi-crate Rust workspace (`core-types`, `layout`, `guards`, `detect`, `akl-cli`) with zero Win32 hook dependencies so Phase 0 runs and tests deterministically anywhere. A companion `model/` Python toolchain audits corpus licenses, normalizes Arabic/Persian orthography and `ZWNJ`, builds compact FST/frequency artifacts (`en_50k` / `fa_50k` separated under `CC BY-SA 4.0`), and computes the complete real collision matrix for both `ISIRI 9147` and `Legacy`.

**Tech Stack:** Rust `1.101+` (`fst`, `serde`, `serde_json`, `zeroize`, `clap`, `criterion` or custom monotonic bench harness), Python `3.14+` (stdlib only for normalization/collision scripts), Git.

**Spec:** [docs/architecture.md](../../architecture.md) (plus [docs/product.md](../../product.md), [docs/decisions.md](../../decisions.md), and [docs/oss-research.md](../../oss-research.md)).

*(Scope note: Per the master plan, Phases 1, 2, and 3 will each get their own plan after Phase 0 produces real collision statistics and validates the offline baseline.)*

## Global Constraints

- Code license: **`MIT OR Apache-2.0`**; derived `FrequencyWords` data files (`en_50k`, `fa_50k`, and FST/freq artifacts built from them) are explicitly excluded from MIT/Apache and documented under **`CC BY-SA 4.0`** in `data/LICENSE-DATA.md` and `THIRD_PARTY_NOTICES.md`.
- Clean-room rule: Zero code, constants, or heuristic tables copied from `GPL-3.0` repos (`KeySwitch`, `FluentSwitcher`, `SimpleSwitcher`, `AURA Switcher`). Direct attributions required for any adapted `MIT`/`Apache-2.0` design/vectors (`HomiKey`, `LayoutFixer`, `RightType`, `retype`, `PolterType`, `KeyboardSwitcher`).
- Privacy rule: Zero network calls in Rust crates; zero raw keystroke logging to disk; sensitive memory buffers scrubbed with `zeroize::Zeroize` / `Zeroizing`.
- Plaintext exception store rule: User-viewable/editable exceptions list (add/edit/delete) may be stored locally on disk, **except** tokens flagged by `UIA IsPassword` (Phase 1), password-manager context, seed phrases, or `Entropy Shield ≥ 3.8 bits/char` must **never** be persisted automatically.
- Digits default: ASCII digits (`0-9`) are **never** auto-converted to Persian digits (`۰-۹`) by default (`convert_digits: false`).
- Dual Persian layouts: Both `PersianStandard` (`ISIRI 9147`) and `PersianLegacy` (Microsoft) must be supported; note `\` = `پ` and `m` = `ئ` on `Legacy`, whereas `m` = `پ` and `\` = `\` on `ISIRI 9147`.
- Layout-safe boundaries: Never split tokens on ASCII `,`, `;`, `'`, `[`, `]` — those keys produce Persian letters (`و`, `ک`, `گ`, `ج`, `چ`).
- Decision latency ceiling: `≤ 6.5 µs` average per token decision in `--release` on the Phase 0 deterministic pipeline (excluding CLI I/O).
- No Phase 1 Windows hooks (`WH_KEYBOARD_LL`), `SendInput`, or GUI code in Phase 0.
- Working codename / CLI binary: `akl` (`auto-keyboard-layout`).
- Toolchain on machine: `rustc 1.101.0`, `cargo 1.101.0`, `Python 3.14.5`, `git`.

## Review Focus

1. **Persian words containing ASCII punctuation keys (`]x,vd` → `چطوری`, `a;g` → `شکل`, `'d` → `گی`):** A naive word splitter cuts them in half. *Pinned in Task 2 & Task 5 tests.*
2. **`Legacy` vs `ISIRI 9147` divergence on `m`, `\`, `Shift+B`, `Shift+C`, `Shift+T/Y/K/L`:** Mapping `پ` (`\` vs `m`) or `ZWNJ` with the wrong layout silently mangles words like `پشت` or `می‌خوام`. *Pinned in Task 2 tests & Task 4 dual collision report.*
3. **Arabic `ي`/`ك`/`ة`/`أ`/`إ` and missing/extra `ZWNJ` in Persian lexicons & inputs:** Unnormalized entries cause false misses and inconsistent collision detection (lesson learned from `AURA Switcher`'s `lang/fa.txt`). *Pinned in Task 2 normalizer tests & Task 4 corpus audit test.*
4. **High-entropy secrets & short dictionary passwords leaking into the plaintext exception file:** Calling `record_rejection()` on an API key (`sk-proj-...` / entropy ≥ 3.8) or password-context token must refuse to persist it to disk. *Pinned in Task 3 tests.*
5. **Exact dual-valid collisions (`of`/`خب`, `an`/`شد`, `hi`/`اه`, `do`/`یخ`, `id`/`هی`, `is`/`هس`, `fad`/`بشی`) + Finglish (`salam`, `chetori`):** Phase 0/1 must hard-skip exact dual-valid collisions (never silently auto-convert them) and never falsely convert intentional Finglish or ASCII digits (`123`, `port 8080`). *Pinned in Task 5 & Task 6 tests.*

---

## File Structure

```text
auto-keyboard-layout/
├── Cargo.toml                         # Workspace root (resolver = "2", shared deps, MIT OR Apache-2.0)
├── LICENSE-MIT                        # MIT license text
├── LICENSE-APACHE                     # Apache-2.0 license text
├── THIRD_PARTY_NOTICES.md             # Attribution for HomiKey, LayoutFixer, RightType, retype, PolterType, KeyboardSwitcher, FrequencyWords
├── data/
│   ├── LICENSE-DATA.md                # Explicitly documents CC BY-SA 4.0 status of FrequencyWords-derived files
│   ├── raw/                           # (gitignored if large, or pinned downloaded inputs with SHA-256 manifest)
│   ├── raw_manifest.json              # URLs, commit/tag, license, SHA-256 for en_50k.txt & fa_50k.txt
│   ├── en_freq.tsv                    # Normalized word<TAB>zipf_x100
│   ├── fa_freq.tsv                    # Normalized (ي/ك/ة/أ/إ -> FA) word<TAB>zipf_x100
│   ├── en.fst / fa.fst                # Built compact FST word sets (with Zipf payload u64)
│   ├── collisions_isiri9147.tsv       # Complete EN x FA-Standard collisions
│   ├── collisions_legacy.tsv          # Complete EN x FA-Legacy collisions
│   ├── vectors.json                   # Dual-layout physical-key parity test vectors
│   ├── golden_cases.json              # End-to-end offline decision test cases
│   └── zero_fp_corpus.json            # Code, CLI, URLs, emails, paths, brands, Persian names, Finglish, digits
├── model/
│   ├── normalize_corpus.py            # Normalizes en_50k / fa_50k -> en_freq.tsv / fa_freq.tsv + audit report
│   ├── extract_collisions.py          # Computes complete EN x FA collisions for ISIRI 9147 & Legacy
│   └── test_pipeline.py               # unittest suite for normalization & collision extraction
├── crates/
│   ├── core-types/
│   │   ├── Cargo.toml
│   │   └── src/lib.rs                 # PersianLayoutKind, KeyEvent, Token, Lang, Decision, ActionTier, ShieldReason, AppConfig
│   ├── layout/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs                 # Public API + KeymapDecoder trait
│   │       ├── keymaps.rs             # UsQwerty, PersianStandard (ISIRI 9147), PersianLegacy static tables
│   │       ├── decoder.rs             # decode_en / decode_fa with Shift flag & ZWNJ handling (no digit conversion by default)
│   │       └── normalize.rs           # normalize_fa (ي/ك/ة/أ/إ/tatweel/ZWNJ rules) & is_boundary_key
│   ├── guards/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs                 # check_hard_guards()
│   │       ├── entropy.rs             # shannon_entropy_bits() & is_high_entropy_secret() (>= 3.8 bits/char)
│   │       ├── token_shields.rs       # URL, email, path, camelCase, snake_case, ALL-CAPS, digits, hex, seed-phrase guard
│   │       └── exceptions.rs          # Plaintext ExceptionStore (TOML/JSON, add/edit/delete) with secret veto
│   ├── detect/
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs                 # Detector, FST+Zipf index, detect_token()
│   │       ├── builder.rs             # TSV -> FST builder helper (used by CLI `build-fst` and tests)
│   │       └── collision.rs           # Dual-valid collision check + Phase 0 hard-skip policy
│   └── akl-cli/
│       ├── Cargo.toml
│       └── src/main.rs                # `akl test`, `akl build-fst`, `akl collisions`, `akl bench`
└── .gitignore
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
  - `enum ShieldReason { PasswordField, PasswordManager, HighEntropy, SeedPhrase, Url, Email, Path, CodeIdentifier, AllCaps, DigitsOnly, MixedScript, UserException, ManualSwitchProtected }`
  - `struct KeyEvent { pub key_char: char, pub shift: bool, pub ctrl: bool, pub alt: bool, pub is_zwnj: bool, pub timestamp_ms: u64 }` *(Note: `key_char` represents the canonical US-QWERTY base physical key, e.g. `'a'`, `']'`, `','`, `'\\'`, `' '`; Phase 1 adds Win32 `vk`/`scan_code`/`hkl` wrapper converting into `KeyEvent` or implementing `KeymapDecoder`.)*
  - `struct Token { pub events: Vec<KeyEvent>, pub source_lang: Lang, pub fa_layout: PersianLayoutKind }` (derives `Zeroize` / `ZeroizeOnDrop` on sensitive helper wrapper `SensitiveToken`.)
  - `struct DecodedPair { pub en: String, pub fa: String, pub fa_normalized: String, pub shift_flags: Vec<bool> }`
  - `struct Decision { pub tier: ActionTier, pub target: Option<Lang>, pub replacement: Option<String>, pub reason: DecisionReason }`
  - `enum DecisionReason { Guard(ShieldReason), ExactCollision, SingleLangLexiconMatch, BorderlineCandidate, NoLexiconMatch, AlreadyValidSource }`
  - `struct AppConfig { pub convert_digits: bool, pub entropy_threshold_bits: f64 }` (Default: `convert_digits: false`, `entropy_threshold_bits: 3.8`).

- [ ] **Step 1: Initialize git repo (if not yet initialized) and create workspace root files**

  Create `.gitignore` (ignoring `/target`, `data/raw/*.tmp`, `*.pyc`, `__pycache__`), `LICENSE-MIT`, `LICENSE-APACHE`, `THIRD_PARTY_NOTICES.md` (crediting MIT/Apache-2.0 references `HomiKey`, `LayoutFixer`, `RightType`, `retype`, `PolterType`, `KeyboardSwitcher`, and stating `GPL-3.0` repos are clean-room idea references only), and `data/LICENSE-DATA.md` (explicitly stating `en_50k.txt`/`fa_50k.txt` and derived TSV/FST artifacts originate from Hermit Dave's `FrequencyWords`/OpenSubtitles under `CC BY-SA 4.0`, NOT `MIT OR Apache-2.0`).

- [ ] **Step 2: Create `Cargo.toml` and `crates/core-types/Cargo.toml` + `src/lib.rs`**

  Workspace members: `crates/core-types`, `crates/layout`, `crates/guards`, `crates/detect`, `crates/akl-cli`. Shared workspace dependencies: `serde = { version = "1", features = ["derive"] }`, `serde_json = "1"`, `zeroize = { version = "1", features = ["derive"] }`, `fst = "0.4"`, `clap = { version = "4", features = ["derive"] }`.

- [ ] **Step 3: Write unit test in `crates/core-types/src/lib.rs`**

  Assert `AppConfig::default().convert_digits == false`, `(AppConfig::default().entropy_threshold_bits - 3.8).abs() < 1e-9`, and `Token::events` serialization round-trips cleanly.

- [ ] **Step 4: Run test to verify compilation and pass**

  Run: `cargo test -p core-types`
  Expected: PASS (1+ tests ok, zero warnings).

- [ ] **Step 5: Commit**

  ```bash
  git init
  git add .gitignore Cargo.toml LICENSE-MIT LICENSE-APACHE THIRD_PARTY_NOTICES.md data/LICENSE-DATA.md crates/core-types
  git commit -m "chore: initialize Rust workspace, licenses, and core-types"
  ```

---

### Task 2: `layout` Crate — Dual Persian Keymaps, `Shift` Flag, `ZWNJ` & Persian Normalizer

**Files:**
- Create: `crates/layout/Cargo.toml`, `crates/layout/src/lib.rs`, `crates/layout/src/keymaps.rs`, `crates/layout/src/decoder.rs`, `crates/layout/src/normalize.rs`
- Create: `data/vectors.json` (adapted/authored parity vectors referencing `HomiKey` `MIT` layout mappings for both `ISIRI 9147` and `Legacy`!)

**Interfaces:**
- Consumes: `core_types::{KeyEvent, Lang, PersianLayoutKind, DecodedPair, AppConfig}`.
- Produces:
  - `pub fn decode_events(events: &[KeyEvent], fa_layout: PersianLayoutKind, cfg: &AppConfig) -> DecodedPair`
  - `pub fn decode_physical_ascii(raw: &str, fa_layout: PersianLayoutKind, cfg: &AppConfig) -> DecodedPair` *(convenience for CLI/tests: uppercase ASCII letters set `shift = true` and lowercase base key!)*
  - `pub fn decode_fa_text_to_en(fa_text: &str, fa_layout: PersianLayoutKind, cfg: &AppConfig) -> String` *(maps Persian output back to US-QWERTY for tests & reverse direction!)*
  - `pub fn normalize_fa(input: &str) -> String`
  - `pub fn is_word_boundary_key(ev: &KeyEvent) -> bool` *(returns `true` for `' '`, `'\t'`, `'\n'`, `'\r'` ONLY when `!ev.is_zwnj && !(ev.key_char == ' ' && ev.shift)`; returns `false` for `,`, `;`, `'`, `[`, `]`!)*

- [ ] **Step 1: Create `data/vectors.json` with verified dual-layout parity cases**

  Include at least 20 vectors covering:
  - Basic words on both layouts: `sghl` ↔ `سلام`, `]x,vd` ↔ `چطوری`, `a;g` ↔ `شکل`, `اثممخ` ↔ `hello`
  - `Legacy` vs `ISIRI 9147` divergence: `\` ↔ `پ` (Legacy) vs `\` ↔ `\` (Standard); `m` ↔ `ئ` (Legacy) vs `m` ↔ `پ` (Standard); `Shift+B` = `ZWNJ` (Standard) vs `إ` (Legacy); `Shift+Space` = `ZWNJ` (both, never boundary!)
  - Shift/case preservation on caseless Persian: `Ghbd` / `iPhone` / `API` typed with `shift=true` flags preserved in `DecodedPair.shift_flags` and `DecodedPair.en`
  - Digits default: `123` stays `"123"` in both `en` and `fa` when `convert_digits == false`, and becomes `"۱۲۳"` in `fa` only when `convert_digits == true`
  - Normalization vectors: `"اين"` → `"این"`, `"كتاب"` → `"کتاب"`, `"مدرسة"` → `"مدرسه"`, `"أحمد"` → `"احمد"`, `"سلام\u{0640}\u{0640}خوبی"` (tatweel stripped), `"می  ‌خوام"` (collapsed spaces around ZWNJ → `"می‌خوام"`).

- [ ] **Step 2: Write failing tests in `crates/layout/src/lib.rs`**

  Load `../../data/vectors.json` and test:
  - `test_vectors_isiri9147_and_legacy`
  - `test_punctuation_keys_are_not_boundaries` (assert `is_word_boundary_key` is `false` for `,`, `;`, `'`, `[`, `]`, and for `Shift+Space` / `is_zwnj=true`, and `true` for plain `' '`, `'\n'`, `'\t'`)
  - `test_shift_flag_preserved_for_caseless_persian` (typing `iPhone` key sequence with `shift=true` on `'p'` yields `en == "iPhone"` and `shift_flags == [false, true, false, false, false, false]`)
  - `test_digits_untouched_by_default`
  - `test_normalize_fa_arabic_variants_and_zwnj`

- [ ] **Step 3: Run tests to verify failure**

  Run: `cargo test -p layout`
  Expected: FAIL (unimplemented functions).

- [ ] **Step 4: Implement `keymaps.rs`, `decoder.rs`, `normalize.rs`, and `lib.rs`**

  Verify every single key entry of `PersianStandard` (`ISIRI 9147`) and `PersianLegacy` directly against `HomiKey`'s MIT `Layouts.cs` table (exact `unshifted` and `shifted` arrays for `` ` ``..`=`, `q`..`\`, `a`..`'`, `z`..`/`). In `normalize_fa`, map `ي`/`ى`→`ی`, `ك`→`ک`, `ة`→`ه`, `أ`/`إ`/`ٱ`→`ا`, `ؤ`→`و`? **No** — keep `ؤ`/`ئ`/`ء`/`آ` distinct (valid Persian orthography!); strip tatweel `\u{0640}` and diacritics `\u{064B}..=\u{065F}`, trim spaces adjacent to `\u{200C}`, collapse multiple `\u{200C}`.

- [ ] **Step 5: Run tests to verify pass**

  Run: `cargo test -p layout`
  Expected: PASS (all vectors and unit tests green).

- [ ] **Step 6: Commit**

  ```bash
  git add data/vectors.json crates/layout
  git commit -m "feat(layout): add dual Persian keymaps, Shift/ZWNJ decoder, and normalizer"
  ```

---

### Task 3: `guards` Crate — Entropy Shield, Token Shields, Seed Phrases & Safe Plaintext Exceptions

**Files:**
- Create: `crates/guards/Cargo.toml`, `crates/guards/src/lib.rs`, `crates/guards/src/entropy.rs`, `crates/guards/src/token_shields.rs`, `crates/guards/src/exceptions.rs`

**Interfaces:**
- Consumes: `core_types::{AppConfig, DecodedPair, ShieldReason}`.
- Produces:
  - `pub struct GuardContext { pub is_password_field: bool, pub is_password_manager: bool, pub manual_switch_protected: bool, pub seed_phrase_window: bool }`
  - `pub fn shannon_entropy_bits(s: &str) -> f64`
  - `pub fn is_high_entropy_secret(s: &str, threshold_bits: f64) -> bool` *(returns `true` only when `s.chars().count() >= 10` AND `shannon_entropy_bits(s) >= threshold_bits` — short normal words like `"hello"` or `"keyboard"` must NOT trip it!)*
  - `pub fn check_hard_guards(decoded: &DecodedPair, ctx: &GuardContext, exceptions: &ExceptionStore, cfg: &AppConfig) -> Option<ShieldReason>`
  - `pub struct ExceptionStore` with:
    - `pub fn new() -> Self`
    - `pub fn load_from_path(path: &Path) -> io::Result<Self>`
    - `pub fn save_to_path(&self, path: &Path) -> io::Result<()>`
    - `pub fn contains(&self, key: &str) -> bool` *(case-folded & `normalize_fa`-normalized)*
    - `pub fn list(&self) -> Vec<String>`
    - `pub fn add_manual(&mut self, word: &str)`
    - `pub fn edit_manual(&mut self, old: &str, new: &str) -> bool`
    - `pub fn remove(&mut self, word: &str) -> bool`
    - `pub fn record_auto_exception(&mut self, decoded: &DecodedPair, ctx: &GuardContext, cfg: &AppConfig) -> bool` *(returns `false` and refuses to store if `ctx.is_password_field || ctx.is_password_manager || ctx.seed_phrase_window || is_high_entropy_secret(&decoded.en, cfg.entropy_threshold_bits)`!)*

- [ ] **Step 1: Write failing tests in `crates/guards/src/lib.rs`**

  Test cases:
  - `test_entropy_shield_blocks_api_key_not_normal_words`: `"sk-Ab9xQ2mZ7pL4vR1w"` → `HighEntropy`; `"programming"` / `"سلامتی"` → `None`
  - `test_url_email_path_shields`: `"https://example.com"`, `"user@domain.com"`, `"C:\\Users\\a\\b.rs"`, `"/usr/local/bin"` → blocked with matching `ShieldReason`
  - `test_code_identifiers_and_allcaps`: `"myFunc"`, `"user_id"`, `"HTTP"`, `"API"`, `"12345"`, `"0xdeadbeef"` → blocked; note `"sghl"` (plain lowercase) and `"]x,vd"` (Persian letter keys!) → `None`!
  - `test_manual_switch_and_password_field_block`: `is_password_field=true` → `PasswordField`; `manual_switch_protected=true` → `ManualSwitchProtected`
  - `test_exception_store_crud_and_persistence`: add/edit/remove/save/load round-trip in `std::env::temp_dir()`
  - `test_auto_exception_vetoes_secrets_and_passwords`: `record_auto_exception` returns `false` on high-entropy token or `is_password_field=true` or `seed_phrase_window=true`, and stores nothing!
  - `test_persian_words_with_bracket_comma_not_blocked_as_code`: verify `]x,vd` and `a;g` and `'d` return `None` from `check_hard_guards`!

- [ ] **Step 2: Run tests to verify failure**

  Run: `cargo test -p guards`
  Expected: FAIL.

- [ ] **Step 3: Implement `entropy.rs`, `token_shields.rs`, `exceptions.rs`, and `lib.rs`**

  Use `zeroize::Zeroizing` for temporary copies when checking secret strings in `entropy.rs`. For `token_shields.rs`, run URL/email/path checks on `decoded.en` (checking `"://"`, `"@"`, `"C:\\"`, leading `'/'` with another `'/'`, etc.), `camelCase` (internal uppercase after lowercase), `snake_case` (internal `'_'` between alphanumerics), `ALL-CAPS` (≥ 2 ASCII uppercase letters with no lowercase), `DigitsOnly`. Never treat `,`, `;`, `'`, `[`, `]` as code punctuation when checking plain alphabetic runs!

- [ ] **Step 4: Run tests to verify pass**

  Run: `cargo test -p guards`
  Expected: PASS.

- [ ] **Step 5: Commit**

  ```bash
  git add crates/guards
  git commit -m "feat(guards): add entropy shield, token shields, and secret-safe exception store"
  ```

---

### Task 4: `model/` Python Pipeline — Corpus Audit, Normalization & Complete `EN × FA` Collision Extractor

**Files:**
- Create: `model/normalize_corpus.py`, `model/extract_collisions.py`, `model/test_pipeline.py`
- Create: `data/raw_manifest.json`
- Generated (committed if compact < 3 MB total, else generated reproducibly): `data/en_freq.tsv`, `data/fa_freq.tsv`, `data/collisions_isiri9147.tsv`, `data/collisions_legacy.tsv`

**Interfaces:**
- `normalize_corpus.py --en-in <path> --fa-in <path> --en-out data/en_freq.tsv --fa-out data/fa_freq.tsv`:
  - Reads Hermit Dave `FrequencyWords` lines (`<word> <count>`).
  - Applies exact same `normalize_fa` rules as Task 2 (`ي`/`ى`→`ی`, `ك`→`ک`, `ة`→`ه`, `أ`/`إ`/`ٱ`→`ا`, strip tatweel/diacritics, collapse ZWNJ).
  - Aggregates counts after normalization (so `"اين"` + `"این"` merge cleanly!), converts to `zipf_x100 = round(100 * (log10(freq_per_billion)))` (`u16` range `0..=900`).
  - Filters out single-char noise (except valid Persian/English 1-letter words allowlist: `a`, `i`, `و`), non-script garbage, and prints JSON summary (input count, merged duplicate count, Arabic-char entries fixed, output count).
- `extract_collisions.py --en data/en_freq.tsv --fa data/fa_freq.tsv --vectors data/vectors.json --out-dir data/`:
  - Uses exact `ISIRI 9147` and `Legacy` maps (verified against `data/vectors.json` or shared table).
  - Outputs TSV sorted by `min(en_zipf, fa_zipf)` descending: `keys\ten_word\ten_zipf\tfa_word\tfa_zipf\tfreq_ratio`.
  - Prints total collision counts, top 30 most dangerous collisions (both high Zipf), and specifically flags `Legacy`-only vs `ISIRI`-only collisions (`m`/`\` divergence).

- [ ] **Step 1: Write `model/test_pipeline.py` with failing synthetic tests**

  Test:
  - Merging `"اين 100\nاین 200\n"` yields single normalized `"این"` with summed count `300`.
  - `"كتاب"` + `"کتاب"` merge; tatweel & Arabic diacritics stripped.
  - Collision extractor finds exact verified pairs `("of", "خب")`, `("an", "شد")`, `("hi", "اه")`, `("do", "یخ")`, `("id", "هی")`, `("is", "هس")`, `("fad", "بشی")` on synthetic inputs, and catches `\` (`پ` on Legacy) vs `m` (`پ` on Standard) divergence.

- [ ] **Step 2: Run tests to verify failure**

  Run: `python -m unittest model/test_pipeline.py`
  Expected: FAIL (`ModuleNotFoundError` / file missing).

- [ ] **Step 3: Implement `model/normalize_corpus.py` and `model/extract_collisions.py`**

  Stdlib only (`argparse`, `collections`, `json`, `math`, `re`, `pathlib`, `unicodedata`). Cross-check mapping constants directly against `crates/layout/src/keymaps.rs`!

- [ ] **Step 4: Run unit tests**

  Run: `python -m unittest model/test_pipeline.py`
  Expected: PASS.

- [ ] **Step 5: Fetch `en_50k.txt` & `fa_50k.txt` (from Hermit Dave `FrequencyWords`, `CC BY-SA 4.0`), record SHA-256 in `data/raw_manifest.json`, and run pipeline**

  Verify network fetch is only performed in this dev data-prep step (never in runtime app!). Record exact source URL, license `CC BY-SA 4.0`, and SHA-256 hashes in `data/raw_manifest.json`.
  Run:
  ```powershell
  python model/normalize_corpus.py --en-in data/raw/en_50k.txt --fa-in data/raw/fa_50k.txt --en-out data/en_freq.tsv --fa-out data/fa_freq.tsv
  python model/extract_collisions.py --en data/en_freq.tsv --fa data/fa_freq.tsv --out-dir data/
  ```
  Expected: `data/en_freq.tsv`, `data/fa_freq.tsv`, `data/collisions_isiri9147.tsv`, `data/collisions_legacy.tsv` created with printed summary of Arabic-variant merges and top real collisions.

- [ ] **Step 6: Commit**

  ```bash
  git add model data/raw_manifest.json data/en_freq.tsv data/fa_freq.tsv data/collisions_isiri9147.tsv data/collisions_legacy.tsv
  git commit -m "feat(model): add CC-BY-SA audited corpus normalizer and ENxFA collision extractor"
  ```

---

### Task 5: `detect` Crate — `FST` + `Zipf` Lookup, Collision Hard-Skip & Phase 0 Baseline Detector

**Files:**
- Create: `crates/detect/Cargo.toml`, `crates/detect/src/lib.rs`, `crates/detect/src/builder.rs`, `crates/detect/src/collision.rs`

**Interfaces:**
- Consumes: `core_types::*`, `layout::{decode_events, decode_physical_ascii, normalize_fa}`, `guards::{check_hard_guards, ExceptionStore, GuardContext}`.
- Produces:
  - `pub fn build_fst_from_tsv(tsv_path: &Path, fst_out: &Path) -> io::Result<usize>` *(stores sorted lowercase/normalized UTF-8 key → `zipf_x100: u64` in `fst::Map`)*
  - `pub struct Lexicon { en: fst::Map<Vec<u8>>, fa: fst::Map<Vec<u8>> }`
    - `pub fn load_from_paths(en_fst: &Path, fa_fst: &Path) -> io::Result<Self>`
    - `pub fn lookup_en(&self, word: &str) -> Option<u16>` *(lowercased)*
    - `pub fn lookup_fa(&self, word: &str) -> Option<u16>` *(via `normalize_fa`)*
  - `pub struct Detector { ... }`
    - `pub fn new(lexicon: Lexicon, cfg: AppConfig) -> Self`
    - `pub fn detect_events(&self, events: &[KeyEvent], source_lang: Lang, fa_layout: PersianLayoutKind, ctx: &GuardContext, exceptions: &ExceptionStore) -> Decision`
    - `pub fn detect_ascii(&self, raw: &str, source_lang: Lang, fa_layout: PersianLayoutKind, ctx: &GuardContext, exceptions: &ExceptionStore) -> Decision`
  - **Phase 0 exact decision rules:**
    1. Run `check_hard_guards` → if blocked, `PassThrough` with `DecisionReason::Guard(r)`.
    2. Look up `en_zipf = lexicon.lookup_en(&decoded.en)` and `fa_zipf = lexicon.lookup_fa(&decoded.fa_normalized)`.
    3. If **both** `Some` → **`ActionTier::PassThrough`, `DecisionReason::ExactCollision`** (Phase 0/1 hard-skip!).
    4. If **only target** (`source_lang == En && fa_zipf.is_some()` or `source_lang == Fa && en_zipf.is_some()`) → `ActionTier::AutoFix` with `replacement = Some(decoded_target)` (`SingleLangLexiconMatch`), **except** if token length is `1` → `PassThrough` (`BorderlineCandidate`) to avoid noisy single-letter flips! *(Short 2-char non-collision words with high Zipf ≥ 450 may `AutoFix`, lower Zipf → `OfferTab`.)*
    5. If **only source** is `Some` → `PassThrough` (`AlreadyValidSource`).
    6. If **neither** is `Some` → `PassThrough` (`NoLexiconMatch`). *(Neural `CharGRU-LM` enters in Phase 2!)*

- [ ] **Step 1: Write failing tests in `crates/detect/src/lib.rs`**

  Build small in-memory temp FSTs containing `hello`, `of`, `an`, `hi`, `do`, `id`, `is`, `fad`, `salam`, `docker`, `github` (EN) and `سلام`, `چطوری`, `شکل`, `خب`, `شد`, `اه`, `یخ`, `هی`, `هس`, `بشی`, `پشت`, `خوبی` (FA). Assert:
  - `test_wrong_layout_persian_with_bracket_and_comma`: `detect_ascii("]x,vd", Lang::En, Standard, ...)` → `AutoFix`, target `Some(Lang::Fa)`, replacement `Some("چطوری")`
  - `test_wrong_layout_persian_legacy_vs_standard_pe`: `detect_ascii("\\aj", Lang::En, Legacy, ...)` → `AutoFix` `"پشت"`, while `Standard` does NOT produce `"پشت"`!
  - `test_wrong_layout_english_on_persian_preserves_shift`: typing `hello` key sequence with `shift=true` on `'h'` while `source_lang=Lang::Fa` → `AutoFix`, replacement `Some("Hello")`
  - `test_exact_collisions_hard_skipped`: `"of"`, `"an"`, `"hi"`, `"do"`, `"id"`, `"is"`, `"fad"` all return `PassThrough` with `ExactCollision`!
  - `test_valid_finglish_and_code_untouched`: `"salam"` → `AlreadyValidSource` or `NoLexiconMatch` (never `AutoFix`!); `"https://github.com"` → `Guard(Url)`; `"sk-Ab9xQ2mZ7pL4vR1w"` → `Guard(HighEntropy)`
  - `test_single_char_not_auto_fixed`: `"a"`, `"f"`, `"s"` → `PassThrough`
  - `test_user_exception_blocks_autofix`: adding `"sghl"` to `ExceptionStore` turns it into `Guard(UserException)`.

- [ ] **Step 2: Run tests to verify failure**

  Run: `cargo test -p detect`
  Expected: FAIL.

- [ ] **Step 3: Implement `builder.rs`, `collision.rs`, and `lib.rs`**

  Sort keys before inserting into `fst::MapBuilder` (required by `fst`). Reuse `normalize_fa` on both builder side (for FA) and lookup side. Keep `detect_events` zero-allocation on blocked guard paths where possible.

- [ ] **Step 4: Run tests to verify pass**

  Run: `cargo test -p detect`
  Expected: PASS.

- [ ] **Step 5: Commit**

  ```bash
  git add crates/detect
  git commit -m "feat(detect): add FST+Zipf lexicon detector with dual-collision hard-skip"
  ```

---

### Task 6: Curated Evaluation Corpora & `akl` Offline CLI Sandbox

**Files:**
- Create: `data/golden_cases.json`, `data/zero_fp_corpus.json`
- Create: `crates/akl-cli/Cargo.toml`, `crates/akl-cli/src/main.rs`
- Generated: `data/en.fst`, `data/fa.fst`

**Interfaces:**
- Consumes: `core_types`, `layout`, `guards`, `detect`.
- Produces CLI subcommands:
  - `akl build-fst --en-tsv data/en_freq.tsv --fa-tsv data/fa_freq.tsv --en-out data/en.fst --fa-out data/fa.fst`
  - `akl test "<phrase>" [--from en|fa] [--layout standard|legacy]` → prints per-token `raw | en | fa | tier | reason | replacement`
  - `akl eval [--golden data/golden_cases.json] [--zero-fp data/zero_fp_corpus.json]` → exits non-zero if any `zero_fp` case triggers `AutoFix` or any `golden` case mismatches!
  - `akl collisions [--top 30] [--layout standard|legacy]` → summarizes `collisions_*.tsv`
  - `akl bench [--iters 200000]` → measures average & p95 `detect_events` latency in `µs` and exits non-zero if avg > **`6.5 µs`**.

- [ ] **Step 1: Author `data/golden_cases.json` and `data/zero_fp_corpus.json`**

  - `golden_cases.json` (≥ 40 cases): clear wrong-layout FA words (`sghl`, `]x,vd`, `a;g`, `o,fd`, `]x,v`), `Legacy` `\`=`پ` cases (`\aj` → `پشت`), wrong-layout EN words (`اثممخ`, `یخزنثق`), Shift-preserved (`iPhone` key sequence), exact collisions (`of`, `an`, `hi`, `do`, `id`, `is`, `fad` → `PassThrough / ExactCollision`), low-freq 2-letter borderline (`OfferTab`), `ZWNJ` words (`می‌خوام`).
  - `zero_fp_corpus.json` (≥ 60 cases): URLs, emails, Windows/Unix paths, `camelCase`, `snake_case`, ALL-CAPS acronyms (`API`, `JSON`, `HTML`, `CSS`, `URL`, `SQL`, `RAM`), API keys/high-entropy strings, standalone numbers/ports/versions (`123`, `8080`, `v1.2.3`), developer terms (`docker`, `git`, `cargo`, `npm`, `python`, `github`, `figma`), common Persian names in Latin (`ali`, `reza`, `sara`, `mohammad`), and **Finglish words** (`salam`, `chetori`, `khoobi`, `mersi`, `khodafez`, `dadash`).

- [ ] **Step 2: Write `crates/akl-cli/src/main.rs` implementing all 5 subcommands**

  Keep CLI pure offline; print clear Persian-friendly UTF-8 tables.

- [ ] **Step 3: Build FSTs and run full Phase 0 evaluation**

  Run:
  ```powershell
  cargo run --release -p akl-cli -- build-fst --en-tsv data/en_freq.tsv --fa-tsv data/fa_freq.tsv --en-out data/en.fst --fa-out data/fa.fst
  cargo run --release -p akl-cli -- eval
  cargo run --release -p akl-cli -- test "of sghl ]x,vd salam docker 123"
  cargo run --release -p akl-cli -- collisions --top 20
  ```
  Expected:
  - `build-fst` produces compact `data/en.fst` and `data/fa.fst`.
  - `eval` exits `0` with **0 false positives** on `zero_fp_corpus.json` and 100% pass on `golden_cases.json`.
  - `collisions` displays real top collisions (verifying `of`/`خب`, `an`/`شد`, etc.).

- [ ] **Step 4: Commit**

  ```bash
  git add data/golden_cases.json data/zero_fp_corpus.json data/en.fst data/fa.fst crates/akl-cli
  git commit -m "feat(cli): add offline evaluation corpora and akl sandbox CLI"
  ```

---

### Task 7: Latency Gate Verification (`≤ 6.5 µs`) & Phase 0 Exit Audit

**Files:**
- Modify: `docs/architecture.md` (update Phase 0 section with measured collision & latency results; no scope creep)

- [ ] **Step 1: Run full Rust + Python test suites**

  Run:
  ```powershell
  cargo test --workspace --release
  python -m unittest model/test_pipeline.py
  ```
  Expected: All tests PASS with zero errors.

- [ ] **Step 2: Run release latency benchmark**

  Run: `cargo run --release -p akl-cli -- bench --iters 200000`
  Expected: **average decision latency ≤ `6.5 µs`**, exit code `0`. *(If > `6.5 µs`, profile hot allocations in `detect_events` / `normalize_fa` / `decode_events` and optimize before closing Phase 0.)*

- [ ] **Step 3: Audit repo hygiene & licenses**

  Verify:
  - `git status` clean except intentional files
  - `THIRD_PARTY_NOTICES.md` and `data/LICENSE-DATA.md` accurately reflect every external file used
  - Zero GPL-3.0 code copied; zero Win32 hook code present in Phase 0.

- [ ] **Step 4: Record Phase 0 exit metrics and commit**

  Update Phase 0 status note in `docs/architecture.md` (and `docs/index.md` / `docs/product.md` status markers as appropriate) with exact measured counts (EN/FA lexicon sizes, collision counts for both layouts, `golden`/`zero_fp` pass rates, avg/p95 latency) and commit:
  ```bash
  git add docs/architecture.md docs/index.md docs/product.md
  git commit -m "docs: record Phase 0 exit audit and benchmark results"
  ```

---

## Self-Review Checklist (Passed)
1. **Spec coverage:** Workspace & `MIT OR Apache-2.0` + `CC BY-SA 4.0` data separation (Tasks 1, 4), dual Persian `ISIRI 9147` & `Legacy` + `Shift` flag + `ZWNJ` + FA normalization (Task 2), `Entropy Shield` + `Zeroize` + hard guards + plaintext exception store with secret veto (Task 3), complete `EN × FA` collision table (Task 4), FST/Zipf + hard-skip on collisions (Task 5), `golden_cases.json` + `zero_fp_corpus.json` + offline `akl` CLI (Task 6), `≤ 6.5 µs` gate (Task 7). Zero gaps.
2. **Step scan:** Every step is concrete and unambiguously checkable; verified all Persian↔English keystroke examples (`sghl`=`سلام`, `]x,vd`=`چطوری`, `]x,v`=`چطور`, `a;g`=`شکل`, `o,fd`=`خوبی`, `اثممخ`=`hello`, `یخزنثق`=`docker`, Legacy `\aj`=`پشت`).
3. **Type consistency:** `PersianLayoutKind`, `Lang`, `ActionTier`, `ShieldReason`, `KeyEvent`, `DecodedPair`, `Decision`, `DecisionReason`, `AppConfig`, `GuardContext`, `ExceptionStore`, `Lexicon`, `Detector` match identically across Tasks 1–6.
4. **Review Focus:** All 5 failure modes pinned to owning tasks (Task 2, 3, 4, 5, 6).
5. **Proportion:** Concise task plan, zero full-function code transcripts.
