# Phase 2: Context Disambiguation, Neural LMs, Mid-Word Recovery & Enter Guard Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Elevate `auto-keyboard-layout` from the Phase 1 **7★** Windows core to the Phase 2 **10★ (`10x Better`)** bilingual `EN ⇄ FA` experience: a zero-alloc CSR prefix `Trie` with per-node `(count, max_zipf)`, pure-Rust 3-class `CharGRU-LM` (`EN`/`FA`/`Finglish` pass-through) and `ContextGRU-LM` (`GruScratch`, 8-wide `dot_f32`, `prefix_cache`, `score_candidate_deconfounded`), subtoken splitting (`. - @ #`, `API-کلید`, `HyphenHead`/`HyphenTail`, `NumberFix`), Tier 2 deferred back-correction (`2 words / 24 chars`, `5 s` TTL), symmetric `layout_back` (with Backspace layout restore), mid-word early detection (`Early::NotYet`, `note_unconfirmed_switch`, `dirty_late_stroke_plan`, `re-eval origin`), and desktop/web `Enter Guard` (`SetWinEventHook` in-RAM web-chat titles + lock-free `KeyClaims` with `token_seq` and `10 s` TTL + `Ctrl+L`/`F`/`K` suppression), closing `BUG-005` and `SCEN-P2-001`–`SCEN-P2-004` with `0` errors and `0` extra friction keys.

**Architecture:** Extends the existing 3-layer Rust workspace without breaking Phase 1's strict isolation: (1) `core-types` and `detect` add OS-independent `PrefixTrie`, optional external pure-Rust `CharGruModel` (`AKLC` v1) and `ContextGruModel` (`AKLX` v1), `ContextTracker` (`i16` momentum + `Sandwich`/`DualRatio`/`name_reading`), and post-shield subtoken splitting; (2) `engine` evolves `Phase1Engine` (kept backward-compatible via type alias / extended methods) with `DeferBuffer`, symmetric `LayoutBackState`, `EarlySwitchTracker` (`origin_events` + `re-eval origin`), and `EnterGuardEvaluator`; and (3) `platform-win` + `app-tray` add lock-free `KeyClaims` (`token_seq` + `typed_seq` + `TTL = 10 s`) in `KeyGate` (`≤ 6.5 µs` avg and p99), in-RAM web-chat classification via `WinEventGuard`, and pre-armed worker-to-hook `Enter Guard` orchestration. External neural weights remain strictly outside the binary under `<exe_dir>/data/` with graceful deterministic fallback when absent.

**Tech Stack:** Rust `1.101+` (edition `2024`), existing workspace deps (`serde`, `serde_json`, `zeroize`, `fst`, `clap`, `unicode-normalization`, `crossbeam-channel = "0.5.17"`, `windows = "0.101.0"`), Python `3.14+` with `torch` (`2.13+`) and `numpy` (`2.4+`) strictly offline in `model/` for deterministic local weight training and binary export. Zero `ONNX Runtime` DLLs, zero network calls at runtime.

**Spec:** [docs/architecture.md](../../architecture.md) (plus [docs/product.md](../../product.md), [docs/decisions.md](../../decisions.md) `ADR-001`–`ADR-009`, [docs/oss-research.md](../../oss-research.md), and [data/LICENSE-DATA.md](../../../data/LICENSE-DATA.md)).

*(Scope boundary: **Phase 2 builds on completed Phase 0 + Phase 1 (`v0.1.0`)** — including existing `Auto-Return`, `fa_modern_supplement.tsv` (`5,425` MIT entries), `en_tech_supplement.tsv`, hybrid EN+FA morphology, punctuation/wrapper conversion, Electron/Gecko/canvas profiles, and `data/user_bug_regressions.json` / `data/typing_scenarios.json`. **Phase 2 excludes Phase 3 items:** `EWMA` silent calibration, `retyped` auto-exception learning, `CapsKey` Language Peek, single-char typo correction (`keyboard_align`/`TypoMLP`), crash-isolated `settings-ui`, and code-signing/WinGet/Scoop packaging.)*

## Global Constraints

- **Code & data license boundary (`ADR-001`, `ADR-002`, `ADR-009`):** All Rust source code, Python training/export scripts, and project-authored supplements/tests are **`MIT OR Apache-2.0`**. Before bundling any trained weights (`data/char_gru.aklm`, `data/ctx_gru.aklm`), complete a mandatory corpus license audit in `data/LICENSE-DATA.md` and `data/model_manifest.json`. External `CC BY-SA 4.0` artifacts (`en.fst`, `fa.fst`, and any `FrequencyWords`/OpenSubtitles/CC-BY-SA-trained weights) must **never** be embedded via `include_bytes!` into `MIT OR Apache-2.0` binaries and must be distributed as separate external files with full §3(a) attribution and SHA-256 verification.
- **Strict clean-room for `GPL-3.0` (`ADR-002`):** Zero code, weights, constants, or heuristic tables copied from `GPL-3.0` repositories (`KeySwitch`, `FluentSwitcher`, `SimpleSwitcher`, `AURA Switcher`). Architectural ideas (`re-eval origin`, symmetric `layout_back`, `Early::NotYet`, `note_unconfirmed_switch`, `dirty_late_stroke_plan`, `NumberFix`, `HyphenHead`/`HyphenTail`) must be designed and implemented clean-room in idiomatic Rust. Permissive `MIT`/`Apache-2.0` patterns (`retype` GRU scratch/deconfounding, `PolterType` lock-free `KeyClaims`, `KeyFlip` `DualRatio`/`Sandwich`, `RightType` `i16` momentum/`name_reading`) retain attribution in `THIRD_PARTY_NOTICES.md`.
- **Two North-Star Metrics (`AGENTS.md`, `product.md` §3):** (1) **Errors & regressions → `0`** across `golden_cases.json`, `zero_fp_corpus.json`, `user_bug_regressions.json`, and `typing_scenarios.json`; (2) **Extra friction keys → `0`** (`extra_keys_used <= max_extra_keys`) — every key beyond actual text characters (`Alt+Shift`, `Win+Space`, `Tab`, `Shift+Backspace`, retyping) counts as friction.
- **Latency budgets (`ADR-004`, `ADR-009`):**
  - **Hook thread (`KeyGate::evaluate` incl. `KeyClaims` + `token_seq` + `Ctrl+L/F/K`):** panic-free, zero heap alloc, zero `Mutex`, zero COM/UIA, zero `GetWindowTextW`, zero file I/O; **`avg ≤ 6.5 µs` AND `p99 ≤ 6.5 µs`** (`200,000` iters `--release`).
  - **Worker thread (Stage 3 + Stage 4 combined: `PrefixTrie` + `CharGRU-LM` + `ContextGRU-LM` + `ContextTracker` + subtokens):** **`< 1_000 µs` (`< 1 ms`)** (`avg` and `p99` in `--release`); zero heap allocations inside GRU inner loops (`CharGruScratch`, `GruScratch`, 8-wide `dot_f32`).
- **Privacy & memory hygiene (`ADR-004`, `ADR-005`, `ADR-006`, `ADR-009`):** Zero runtime network calls or telemetry; zero raw keystroke, typed text, or window-title logging (even in `--diag` or errors!). `Zeroize`/`ZeroizeOnDrop` on `DeferBuffer`, `EarlySwitchTracker::origin_events`, `ContextTracker` token history & `name_reading: [u8; 48]`, and any temporary decode/subtoken strings. Window titles for web-chat `Enter Guard` are inspected strictly in RAM inside `WinEventGuard` with unread badges stripped.
- **Persian & ZWNJ fidelity (`ADR-007`, `ADR-008`, `ADR-009`):** Never strip internal `\u{200c}` (`ZWNJ`) in `CharGRU-LM`, `ContextGRU-LM`, `PrefixTrie`, or subtokenizers. Never call `char::is_lowercase()` in `layout_back` (always `false` for Persian!). Keep `convert_digits: false` default (`NumberFix` keeps ASCII digits untouched). Support both `ISIRI 9147 (Standard)` and `Persian Legacy`.
- **`Enter Guard` & Undo invariants (`ADR-003`, `ADR-009`):** Never blindly replay `Enter` inside `EnterMode::ChatGuard` (desktop/web chat): pressing `Tab` applies the fix leaving the message unsent until the user presses a second `Enter`. Only `EnterMode::DocumentNewline` (non-submit document editors such as Google Docs, Notepad, Word) may replace + emit a single newline (`OWN_KEY_TAG`) when `typed_seq` is unchanged. Clear & `Zeroize` `DeferBuffer`, `EarlySwitchTracker`, and `UndoStack` on plain `Backspace`, `Enter`, navigation keys, mouse click, `Ctrl+V`/`Z`/`A`/`Backspace`, focus change, or manual `Alt+Shift`.
- **Binary model safety:** External `.aklm` files (`AKLC` v1, `AKLX` v1) must validate magic bytes, version, tensor dimensions, finite `f32` values (no `NaN`/`Inf`), and CRC32 checksum before loading — malformed or missing files fail safely to deterministic fallback without panicking.

## Review Focus

1. **Stale `Enter Guard` race, accidental chat send, & `Ctrl+L`/`F`/`K` browser suppression:** Fast `sghl<Enter>` in chat must match the exact `(token_seq, typed_seq)` in `KeyClaims` (TTL `10 s`) and withhold `Enter` without ever blindly replaying it; pressing `Ctrl+L`, `Ctrl+F`, or `Ctrl+K` in a browser web-chat tab must suppress `Enter Guard` until `Enter`/`Esc`/focus/click; standalone ambiguous greetings (`hi`, `is`, `do`, `id`, `ha`) or cold `of` without prior FA context must pass through untouched. *Pinned in Tasks 8 & 9.*
2. **Back-correction span alignment, `Backspace`/click/5 s invalidation, Electron BiDi fallback, & atomic Undo:** Deferring `of ` then typing `sghl ` must emit one atomic replacement (`of sghl ` → `خب سلام `) with exact `DeleteSpan` (zero underflow) and push one atomic `UndoEntry` so `Shift+Backspace` reverts cleanly; plain `Backspace`, arrows, focus loss, sentence-end punctuation, or `> 5_000 ms` silence must clear & `Zeroize` `DeferBuffer`; Electron/WebView apps with `allow_multiword_back_correct = false` must fall back to `OfferTab` instead of corrupting multi-word BiDi text. *Pinned in Tasks 6 & 9.*
3. **Mid-word early switch false triggers, `dirty_late_stroke_plan`, & `re-eval origin` revert:** Firing an early switch at prefix len `≥ 4` must preserve `origin_events` (`ZeroizeOnDrop`), normalize 1–2 keys arriving before Windows finishes switching HKL (`note_unconfirmed_switch`), and automatically revert to the original text & HKL on boundary if the completed word is valid in the original language, `Finglish`, or shielded; early switch must stay strictly disabled on `TerminalOrIde`, `Spreadsheet`, `FileDialog`, `Excluded`, and `slow_web_editor` (Google Docs). *Pinned in Tasks 7 & 9.*
4. **`ZWNJ` preservation in neural LMs, `Finglish` momentum isolation, & `CC BY-SA 4.0` external separation:** Neither `CharGRU-LM` nor `ContextGRU-LM` may drop `\u{200c}` (`می‌خوام`, `متن‌باز`); intentional Finglish (`salam chetori khoobi?`) must classify as `Finglish` pass-through without shifting integer `i16` momentum or triggering FA auto-fix; `.aklm` weights must load only from `<exe_dir>/data/` in release builds (never `include_bytes!`) and reject corrupted headers cleanly. *Pinned in Tasks 1, 3, 4, & 9.*
5. **Subtoken splitting `Zero-FP` safety & symmetric `layout_back` Backspace recovery:** Subtoken splitting (`. - @ #`, `API-کلید`, `NumberFix`) must run strictly AFTER hard format shields so `example.com/sign`, `user@example.com`, `v1.2.3`, `0xdeadbeef`, `@sample_channel`, `#define`, `#123`, `13-14`, `systemd` remain 100% untouched while `API-;gdn ` → `API-کلید `, `123sghl ` → `123سلام `, `sghl.o,fd ` → `سلام.خوبی ` succeed; pressing `Backspace` immediately after an Auto-Returned English word (`docker `) must switch back to `EN` so editing never appends Persian letters to `docker`. *Pinned in Tasks 5, 6, & 10.*

---

## File Structure

```text
auto-keyboard-layout/
├── THIRD_PARTY_NOTICES.md                   # Add Phase 2 permissive training corpus / algorithm attributions
├── data/
│   ├── LICENSE-DATA.md                      # Add Phase 2 neural model weight license & separation rules
│   ├── model_manifest.json                  # NEW — audited corpora, licenses, hyperparams, SHA-256 of .aklm files
│   ├── char_gru.aklm                        # NEW — external binary 3-class CharGRU-LM weights (NEVER include_bytes!)
│   ├── ctx_gru.aklm                         # NEW — external binary ContextGRU-LM weights (NEVER include_bytes!)
│   ├── finglish_corpus.tsv                  # NEW — MIT OR Apache-2.0 project-authored Finglish training/eval list
│   ├── user_bug_regressions.json            # Promote BUG-005 -> fixed; add Phase 2 regression cases
│   └── typing_scenarios.json                # Promote SCEN-P2-001..004 -> active; add Enter Guard/subtoken/early/Finglish cases
├── model/
│   ├── train_char_gru.py                    # NEW — deterministic local PyTorch trainer + AKLC v1 exporter (preserves ZWNJ)
│   ├── train_context_gru.py                 # NEW — deterministic local PyTorch trainer + AKLX v1 exporter (preserves ZWNJ)
│   └── test_pipeline.py                     # Add binary format round-trip, ZWNJ vocab, and CRC32 tests
├── crates/
│   ├── core-types/src/lib.rs                # Add EnterMode, EnterVerdict, EarlyDecision, CharClassScores, Phase2Options, new DecisionReasons
│   ├── detect/src/
│   │   ├── lib.rs                           # Wire PrefixTrie, CharGruModel, ContextGruModel, ContextTracker, and subtoken splitter
│   │   ├── trie.rs                          # NEW — flat CSR PrefixTrie with per-node (exact_zipf, subtree_count, subtree_max_zipf)
│   │   ├── math.rs                          # NEW — 8-wide unrolled dot_f32, sigmoid/tanh, CRC32 & binary reader helpers
│   │   ├── char_gru.rs                      # NEW — Pure Rust 3-class CharGRU-LM (EN/FA/Finglish) + zero-alloc CharGruScratch
│   │   ├── context_gru.rs                   # NEW — Pure Rust ContextGRU-LM + GruScratch + PrefixCache + score_candidate_deconfounded
│   │   ├── context.rs                       # NEW — i16 momentum [-50,+50], Sandwich/DualRatio, PreviousShortTokens, name_reading [u8;48]
│   │   └── subtoken.rs                      # NEW — post-shield . - @ # splitter (API-کلید, HyphenHead/Tail, NumberFix, dot-prose)
│   ├── engine/src/
│   │   ├── lib.rs                           # Export new Phase 2 modules
│   │   ├── profile.rs                       # Add enter_mode: EnterMode, allow_early_switch: bool, allow_multiword_back_correct: bool, web_chat()
│   │   ├── defer_buffer.rs                  # NEW — Tier 2 DeferBuffer (max 2 words / 24 chars, 5 s TTL, ZeroizeOnDrop)
│   │   ├── layout_back.rs                   # NEW — symmetric LayoutBackState (FA<->EN, Backspace restore, EnglishNext, zero is_lowercase)
│   │   ├── early.rs                         # NEW — EarlySwitchTracker (Early::NotYet, note_unconfirmed_switch, dirty_late_stroke_plan, re-eval origin)
│   │   ├── enter_guard.rs                   # NEW — EnterGuardEvaluator (ChatGuard vs DocumentNewline, standalone greeting bypass)
│   │   ├── session.rs                       # Integrate DeferBuffer, LayoutBackState, EarlySwitchTracker, EnterGuardEvaluator, ContextTracker
│   │   └── sim.rs                           # Simulate Enter Guard, back-correction, symmetric layout_back, early switch + re-eval origin
│   ├── engine/tests/user_regressions.rs     # Enforce 0 planned regressions, 0 errors, 0 extra keys on all active Phase 2 cases
│   ├── platform-win/src/
│   │   ├── lib.rs                           # Export claims module and add RawHookEvent::token_seq: u64
│   │   ├── claims.rs                        # NEW — lock-free KeyClaims (AtomicU64 packed verdict + token_seq + typed_seq + 10 s TTL)
│   │   ├── safety.rs                        # Add in-RAM is_web_chat_title() + web_chat() classification
│   │   ├── win_event.rs                     # Emit web-chat AppProfile transitions on EVENT_OBJECT_NAMECHANGE (in RAM only)
│   │   ├── keygate.rs                       # Add token_seq, KeyClaims Enter claim, Ctrl+L/F/K suppression, ConsumeEnterGuard (<= 6.5 us)
│   │   └── hook.rs                          # Handle ConsumeEnterGuard + HookControlEvent::EnterGuarded
│   ├── app-tray/src/
│   │   ├── paths.rs                         # Resolve optional external data/{char_gru,ctx_gru}.aklm under strict release dir boundary
│   │   └── runtime.rs                       # Load optional .aklm models, pre-arm KeyClaims per keystroke, handle EnterGuarded & early switch
│   └── akl-cli/src/main.rs                  # Add --char-gru / --ctx-gru flags, collision recall report, and < 1 ms worker benchmark gate
└── docs/
    ├── index.md                             # Register Phase 2 plan (and update statuses on Phase 2 completion)
    ├── architecture.md                      # Update Phase 2 status & measured metrics on completion
    ├── product.md                           # Update implemented status on completion
    └── operations.md                        # Add Phase 2 external .aklm paths, Enter Guard behavior, and live QA checklist
```

## Task Overview

| Task | Deliverable | Crate(s) / Paths | Primary Verification Gate |
| --- | --- | --- | --- |
| **1** | Phase 2 core types, config & mandatory corpus/model license audit | `core-types`, `data/LICENSE-DATA.md`, `data/model_manifest.json` | `cargo test -p core-types` |
| **2** | Zero-alloc CSR `PrefixTrie` with per-node `(count, max_zipf)` | `detect` | `cargo test -p detect trie` |
| **3** | Pure Rust 3-class `CharGRU-LM` (`EN`/`FA`/`Finglish`) + trainer | `detect`, `model/`, `data/` | `cargo test -p detect --release char_gru` (`< 150 µs`) |
| **4** | Pure Rust `ContextGRU-LM` (`GruScratch`/`prefix_cache`/deconfounded) + `ContextTracker` | `detect`, `model/`, `data/` | `cargo test -p detect --release context` (Stage 3+4 `< 1 ms`) |
| **5** | Post-shield subtoken splitter (`. - @ #`, `API-کلید`, `NumberFix`) | `detect`, `guards` | `cargo test -p detect -p guards` + Zero-FP |
| **6** | Tier 2 `DeferBuffer` back-correction + symmetric `layout_back` | `engine` | `cargo test -p engine` (`SCEN-P2-001..004` green) |
| **7** | Mid-word early detection (`Early::NotYet`) + `re-eval origin` | `engine` | `cargo test -p engine early` |
| **8** | `Enter Guard` policy + lock-free `KeyClaims` (`token_seq`) + web-chat `WinEvent` + `Ctrl+L/F/K` | `engine`, `platform-win` | `cargo test -p platform-win --release` (`KeyGate ≤ 6.5 µs`) |
| **9** | `app-tray` runtime wiring for neural LMs, `KeyClaims`, `EnterGuarded`, & early switch | `app-tray` | `cargo test -p app-tray; cargo build --release -p app-tray` |
| **10** | Promote `BUG-005` & `SCEN-P2-*`, `sim.rs`, `akl eval`/`bench` gates, & living docs | `engine`, `akl-cli`, `data/`, `docs/` | Full `cargo test --workspace --release` + `akl eval` + `akl bench` |

---

### Task 1: Phase 2 Core Types, Backward-Compatible Config & Mandatory Corpus/Model License Audit

**Files:**
- Modify: `crates/core-types/src/lib.rs`
- Modify: `data/LICENSE-DATA.md`, `THIRD_PARTY_NOTICES.md`
- Create: `data/model_manifest.json`

**Interfaces:**
- Consumes: existing `core_types::{ActionTier, AppConfig, Decision, DecisionReason, DeleteSpan, HotkeyConfig, KeyCode, KeyEvent, Lang, PersianLayoutKind, Phase1Config, ShieldReason}`.
- Produces:
  - `pub enum EnterMode { PassThrough, DocumentNewline, ChatGuard }` *(derives `Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize`)*
  - `pub enum EnterVerdict { None, HoldChatGuard, AutoFixAndNewline }` *(derives `Debug, Clone, Copy, PartialEq, Eq, Hash`; `to_u8(self) -> u8` / `from_u8(v: u8) -> Self` for lock-free atomics)*
  - `pub enum EarlyDecision { NotYet, TriggerEarly { target: Lang, confidence: f32 }, Blocked }`
  - `pub struct CharClassScores { pub p_en: f32, pub p_fa: f32, pub p_finglish: f32 }`
  - `DecisionReason` new variants: `ContextualDisambiguation`, `NeuralCharLm`, `FinglishPassThrough`, `SubtokenSplit`, `EarlyMidWordSwitch`, `ReEvalOriginRevert`
  - `pub struct Phase2Options { pub enable_neural_lm: bool, pub enable_back_correction: bool, pub enable_early_switch: bool, pub enable_enter_guard: bool, pub enable_symmetric_layout_back: bool }` *(all `true` by default; embedded as `#[serde(default)] pub phase2: Phase2Options` inside `Phase1Config` so existing Phase 1 `%APPDATA%\auto-keyboard-layout\config.json` files deserialize without breaking!)*
  - Audited `data/model_manifest.json` documenting every training corpus URL, license, SHA-256, and resulting external `.aklm` license boundary (`ADR-002` + `ADR-009`).

- [ ] **Step 1: Write failing tests in `crates/core-types/src/lib.rs`**

```rust
#[test]
fn phase2_types_round_trip_and_phase1_config_json_stays_backward_compatible() {
    let legacy_json = r#"{"app":{"convert_digits":false,"entropy_threshold_bits":3.5},"hotkeys":{"undo_shift_backspace":true,"manual_ctrl_shift_space":true,"manual_pause":true,"pause_ctrl_alt_p":true},"fa_layout_override":null,"excluded_apps":[]}"#;
    let cfg: Phase1Config = serde_json::from_str(legacy_json).expect("legacy v0.1.0 config must parse");
    assert!(cfg.phase2.enable_neural_lm);
    assert!(cfg.phase2.enable_back_correction);
    assert!(cfg.phase2.enable_early_switch);
    assert!(cfg.phase2.enable_enter_guard);
    assert!(cfg.phase2.enable_symmetric_layout_back);

    for v in [EnterVerdict::None, EnterVerdict::HoldChatGuard, EnterVerdict::AutoFixAndNewline] {
        assert_eq!(EnterVerdict::from_u8(v.to_u8()), v);
    }
    assert_eq!(EnterVerdict::from_u8(255), EnterVerdict::None);
}
```

- [ ] **Step 2: Run test to verify it fails**
  - Run: `cargo test -p core-types`
  - Expected: FAIL (`Phase2Options`, `EnterVerdict`, `EnterMode` not found).

- [ ] **Step 3: Implement Phase 2 types in `crates/core-types/src/lib.rs` and complete the `ADR-009` license audit**
  - Add `EnterMode`, `EnterVerdict` (`None = 0`, `HoldChatGuard = 1`, `AutoFixAndNewline = 2`), `EarlyDecision`, `CharClassScores`, `Phase2Options`, new `DecisionReason` variants, and `#[serde(default)] pub phase2: Phase2Options` on `Phase1Config`.
  - Create `data/model_manifest.json` listing exact upstream datasets & licenses used for `char_gru.aklm` and `ctx_gru.aklm`:
    - `data/en_freq.tsv` & `data/fa_freq.tsv` (`FrequencyWords` / OpenSubtitles — `CC BY-SA 4.0`)
    - `data/en_tech_supplement.tsv` & `data/fa_modern_supplement.tsv` (`MIT OR Apache-2.0`, incl. `Hazm` `MIT`)
    - `data/finglish_corpus.tsv` (project-authored — `MIT OR Apache-2.0`)
    - Any optional sentence-context dataset (`UD_Persian-PerDT` / `UD_Persian-Seraji` — `CC BY-SA 4.0`, or project-authored bilingual templates — `MIT OR Apache-2.0`).
  - Update `data/LICENSE-DATA.md`: explicitly state that `char_gru.aklm` and `ctx_gru.aklm` (when trained on `FrequencyWords` / `CC BY-SA 4.0` corpora) are distributed strictly as **external `CC BY-SA 4.0` data files**, never embedded via `include_bytes!`, with full §3(a) attribution, modification notice, and no DRM. Update `THIRD_PARTY_NOTICES.md` with `retype` (`MIT`: GRU scratch/deconfounded scoring inspiration) and `PolterType` (`MIT`: lock-free `KeyClaims` inspiration).

- [ ] **Step 4: Run test to verify it passes**
  - Run: `cargo test -p core-types`
  - Expected: PASS, 0 warnings.

- [ ] **Step 5: Commit**
  - `git add crates/core-types/src/lib.rs data/LICENSE-DATA.md data/model_manifest.json THIRD_PARTY_NOTICES.md`
  - `git commit -m "feat(core-types,docs): add Phase 2 types/config and complete neural weight license audit"`

---

### Task 2: Zero-Alloc CSR Prefix `Trie` with Per-Node `(count, max_zipf)`

**Files:**
- Create: `crates/detect/src/trie.rs`
- Modify: `crates/detect/src/lib.rs` (export `trie`, build & expose `en_prefix_stats` / `fa_prefix_stats` on `Lexicon`)

**Interfaces:**
- Consumes: `fst::Map<Vec<u8>>` (`fst::Streamer`), `detect::TechSupplement`, `layout::strip_zwnj`.
- Produces:
  - `pub struct PrefixStats { pub exact_zipf: u16, pub count: u32, pub max_zipf: u16 }` *(zero-value `PrefixStats::EMPTY` when prefix absent)*
  - `pub struct PrefixTrie` *(flat CSR byte-edge array `nodes: Vec<TrieNode>` + `edges: Vec<(u8, u32)>`, binary-search per node, zero `HashMap`, zero runtime allocation)*:
    - `pub fn empty() -> Self`
    - `pub fn from_entries(entries: Vec<(Vec<u8>, u16)>) -> Self` *(sorts & deduplicates keeping higher Zipf if FST wins, builds flat CSR tree in `O(total_bytes)`, propagates bottom-up `subtree_count: u32` and `subtree_max_zipf: u16` — eliminating `keyswitch`'s alphabetical `completions_limit` bug!)*
    - `pub fn prefix_stats(&self, prefix_bytes: &[u8]) -> PrefixStats` *(O(len) binary search over child bytes; zero heap allocations)*
    - `pub fn node_count(&self) -> usize`
  - On `Lexicon`:
    - `pub fn en_prefix_stats(&self, raw_en: &str) -> PrefixStats` *(lowercases ASCII into stack `[u8; 64]`, zeroized before return!)*
    - `pub fn fa_prefix_stats(&self, norm_fa: &str) -> PrefixStats` *(queries `fa_trie` on `norm_fa`; if `norm_fa` contains `\u{200c}` and misses, retries ZWNJ-stripped stack `[u8; 96]` zeroized before return!)*

- [ ] **Step 1: Write failing tests in `crates/detect/src/trie.rs`**

```rust
#[test]
fn prefix_trie_tracks_exact_count_and_true_max_zipf_not_alphabetical_order() {
    let trie = PrefixTrie::from_entries(vec![
        (b"aaa_rare".to_vec(), 1200),
        (b"aab_rare".to_vec(), 1300),
        (b"aaz_common".to_vec(), 6400),
        (b"aa".to_vec(), 2500),
    ]);
    let s = trie.prefix_stats(b"aa");
    assert_eq!(s.exact_zipf, 2500);
    assert_eq!(s.count, 4);
    assert_eq!(s.max_zipf, 6400); // NOT 1200 from first alphabetical completion!

    let miss = trie.prefix_stats(b"zz");
    assert_eq!(miss, PrefixStats::EMPTY);
}

#[test]
fn lexicon_prefix_stats_cover_real_fsts_supplements_and_zwnj_fallback() {
    // Load real external data/en.fst + data/fa.fst + MIT supplements and assert:
    // - "dock" -> en_prefix_stats.count >= 5 && max_zipf >= 2300
    // - "sghl" -> en_prefix_stats.count == 0 (no English word starts with "sghl")
    // - "سلا"  -> fa_prefix_stats.count >= 3 && max_zipf >= 5000 ("سلام")
    // - "می\u{200c}خوا" -> fa_prefix_stats.count >= 1 via exact or ZWNJ-stripped fallback
    // - "githu" -> en_prefix_stats.count >= 1 via en_tech_supplement.tsv
}
```

- [ ] **Step 2: Run test to verify it fails**
  - Run: `cargo test -p detect trie`
  - Expected: FAIL (`trie` module not found).

- [ ] **Step 3: Implement `crates/detect/src/trie.rs` and wire into `Lexicon`**
  - Represent `TrieNode { edge_start: u32, edge_len: u16, exact_zipf: u16, subtree_count: u32, subtree_max_zipf: u16 }` (16 bytes/node, compact cache-friendly layout).
  - Build `en_trie` and `fa_trie` in `Lexicon` from `fst::Map::stream()` merged with `TechSupplement::iter()` (keeping `en.fst`/`fa.fst` authoritative on key collisions!). Add `pub fn iter(&self) -> impl Iterator<Item = (&str, u16)>` to `TechSupplement` in `crates/detect/src/supplement.rs`.
  - Keep `Lexicon` lookup latency (`akl bench`) unchanged (`avg ≤ 6.5 µs`) because single-word exact lookups still hit `fst::Map::get` directly while mid-word early detection calls `prefix_stats`.

- [ ] **Step 4: Run tests and verify zero regression**
  - Run: `cargo test -p detect --release; cargo run --release -p akl-cli -- eval`
  - Expected: All PASS, `Golden: 64/64`, `Zero-FP: 101/101`, 0 warnings.

- [ ] **Step 5: Commit**
  - `git add crates/detect/src/trie.rs crates/detect/src/supplement.rs crates/detect/src/lib.rs`
  - `git commit -m "feat(detect): add zero-alloc CSR PrefixTrie with per-node count and max_zipf"`

---

### Task 3: Pure Rust 3-Class `CharGRU-LM` (`EN`/`FA`/`Finglish`) & Deterministic Trainer

**Files:**
- Create: `crates/detect/src/math.rs`
- Create: `crates/detect/src/char_gru.rs`
- Create: `data/finglish_corpus.tsv` (`MIT OR Apache-2.0`, curated Finglish vocabulary for training/eval)
- Create: `model/train_char_gru.py`
- Create (generated by trainer, external — NEVER `include_bytes!`): `data/char_gru.aklm`
- Modify: `crates/detect/src/lib.rs`, `model/test_pipeline.py`, `data/model_manifest.json`

**Interfaces:**
- Consumes: `core_types::{ActionTier, CharClassScores, Decision, DecisionReason, DecodedPair, Lang}`, `detect::{Detector, Lexicon}`.
- Produces:
  - In `detect::math`:
    - `pub fn dot_f32(a: &[f32], b: &[f32]) -> f32` *(8-wide unrolled inner product)*
    - `pub fn dot_i8_f32(q: &[i8], scale: f32, x: &[f32]) -> f32` *(8-wide unrolled row-scaled `i8` dot product)*
    - `pub fn gru_cell_step(x: &[f32], h_in: &[f32], w_ih: &[f32], b_ih: &[f32], w_hh: &[f32], b_hh: &[f32], h_out: &mut [f32], tmp_x: &mut [f32], tmp_h: &mut [f32])` *(exact PyTorch `nn.GRUCell` parity: `r`, `z`, `n` gates)*
    - `pub fn crc32_ieee(data: &[u8]) -> u32`
    - `pub fn softmax3(logits: [f32; 3]) -> [f32; 3]`
  - In `detect::char_gru`:
    - `pub const CHAR_GRU_MAGIC: [u8; 4] = *b"AKLC";`
    - `pub const CHAR_GRU_VERSION: u16 = 1;`
    - `pub struct CharGruScratch` *(pre-allocated `h`, `h_next`, `tmp_x`, `tmp_h`, `ids: [u16; 64]` — zero heap allocs per `predict()` call; derives `Zeroize`, `ZeroizeOnDrop`)*
    - `pub struct CharGruModel`:
      - `pub fn load_from_path(path: &Path) -> io::Result<Self>`
      - `pub fn from_bytes(bytes: &[u8]) -> io::Result<Self>` *(validates magic, version, CRC32, dimensions `<= 256`, finite weights, and presence of `\u{200c}` ZWNJ token ID)*
      - `pub fn zwnj_token_id(&self) -> Option<u16>`
      - `pub fn predict_text(&self, text: &str, scratch: &mut CharGruScratch) -> CharClassScores`
      - `pub fn classify_pair(&self, decoded: &DecodedPair, source_lang: Lang, scratch: &mut CharGruScratch) -> CharClassScores` *(evaluates EN string for `EN`/`Finglish` vs normalized FA string preserving `\u{200c}` for `FA`, combining into calibrated 3-class probabilities)*
  - On `Detector`:
    - `pub fn with_char_gru(self, model: CharGruModel) -> Self` *(optional: when absent, Phase 1 behavior is 100% preserved!)*
    - `pub fn classify_char_lm(&self, decoded: &DecodedPair, source_lang: Lang, scratch: &mut CharGruScratch) -> Option<CharClassScores>`

- [ ] **Step 1: Write failing tests in `crates/detect/src/char_gru.rs` and `model/test_pipeline.py`**

```rust
#[test]
fn char_gru_validates_crc_rejects_corrupt_weights_and_preserves_zwnj_token() {
    // 1. Corrupt magic / truncated buffer / bad CRC32 / NaN weight all return Err (never panic).
    // 2. Valid synthetic AKLC v1 model encodes '\u{200c}' to a dedicated non-UNK token ID.
    // 3. PyTorch reference parity vector matches gru_cell_step within 1e-5.
}

#[test]
fn char_gru_protects_finglish_and_meets_150_us_latency_budget() {
    // Load real external data/char_gru.aklm (skip gracefully only if env var AKL_SKIP_MODELS=1).
    // Assert:
    // - "salam", "chetori", "khoobi", "mamnoon", "farda" -> p_finglish >= 0.65 (DecisionReason::FinglishPassThrough)
    // - "sghl" (EN->FA, decoded.fa="سلام") -> p_fa > p_en && p_finglish < 0.25
    // - "می\u{200c}خوام" -> zwnj_token_id().is_some(), classified as FA
    // - 10,000 iters in --release: avg < 150 us, p99 < 250 us.
}
```

- [ ] **Step 2: Run tests to verify they fail**
  - Run: `cargo test -p detect char_gru; python -m unittest model/test_pipeline.py -v`
  - Expected: FAIL (`char_gru` module and trainer tests missing).

- [ ] **Step 3: Implement `math.rs`, `char_gru.rs`, `data/finglish_corpus.tsv`, `model/train_char_gru.py`, and wire into `Detector`**
  - `data/finglish_corpus.tsv`: `MIT OR Apache-2.0` project-authored list (`~1,200+` everyday colloquial Iranian Finglish words & inflections: `salam`, `chetori`, `khoobi`, `mersi`, `mamnoon`, `khoda`, `farda`, `dirooz`, `emrooz`, `khaste`, `khune`, `babam`, `maman`, `dadash`, `chikar`, `koja`, `kojayi`, `chera`, `are`, `na`, `bale`, `bash`, `bashe`, `dorost`, `ghalat`, `zood`, `dir`, `hichi`, `hame`, `yeki`, etc. — audited to have **0** overlap with valid high-Zipf English words in `en.fst`!).
  - `model/train_char_gru.py`: deterministic seed (`torch.manual_seed(42)`), compact single-layer GRU (`embed_dim = 24`, `hidden_dim = 48`, vocab ~110 chars explicitly including `\u{200c}`, `<PAD>`, `<UNK>`, `<BOS>`, `<EOS>`), trained on `data/en_freq.tsv` + `data/en_tech_supplement.tsv` (class 0: `EN`), `data/fa_freq.tsv` + `data/fa_modern_supplement.tsv` (class 1: `FA`), and `data/finglish_corpus.tsv` + rule-transliterated FA stems (class 2: `Finglish`), exported to external `data/char_gru.aklm` (`< 150 KB`) with CRC32 and SHA-256 written into `data/model_manifest.json`.
  - In `Detector::decide_decoded`:
    - When `source_lang == Lang::En` and `CharGruModel` flags `p_finglish >= 0.65` (with `fa_zipf.is_none()` or exact collision), immediately return `Decision::pass_through(DecisionReason::FinglishPassThrough, en_zipf, fa_zipf)` so Finglish is never converted AND never corrupts context momentum!
    - When `NoLexiconMatch` occurs on OOV words (`len >= 4`, hard guards passed, NOT Finglish), allow `AutoFix` (`DecisionReason::NeuralCharLm`) only when target class probability `>= 0.92` and source class probability `<= 0.06` (precision-first!).
    - On `ExactCollision` or borderline 2-char words (`DeferAmbiguous` in Phase 2), attach `CharClassScores` signal so Stage 4 (`ContextTracker` / `DeferBuffer`) can resolve them without hard-skipping.

- [ ] **Step 4: Train local model & verify all tests + latency + Zero-FP**
  - Run: `python model/train_char_gru.py; python -m unittest model/test_pipeline.py -v; cargo test -p detect --release; cargo run --release -p akl-cli -- eval`
  - Expected: All PASS, `CharGRU-LM` avg `< 150 µs`, `Zero-FP: 101/101`, `Golden: 64/64`, 0 warnings.

- [ ] **Step 5: Commit**
  - `git add crates/detect/src/{math,char_gru,lib}.rs data/finglish_corpus.tsv data/char_gru.aklm data/model_manifest.json model/train_char_gru.py model/test_pipeline.py`
  - `git commit -m "feat(detect,model): add pure-Rust 3-class CharGRU-LM (EN/FA/Finglish) and trainer"`

---

### Task 4: Pure Rust `ContextGRU-LM` (`GruScratch`, `prefix_cache`, `score_candidate_deconfounded`) & `ContextTracker`

**Files:**
- Create: `crates/detect/src/context_gru.rs`
- Create: `crates/detect/src/context.rs`
- Create: `model/train_context_gru.py`
- Create (generated by trainer, external — NEVER `include_bytes!`): `data/ctx_gru.aklm`
- Modify: `crates/detect/src/lib.rs`, `model/test_pipeline.py`, `data/model_manifest.json`

**Interfaces:**
- Consumes: `core_types::{ActionTier, CharClassScores, Decision, DecisionReason, DecodedPair, Lang}`, `detect::math::{dot_f32, dot_i8_f32, gru_cell_step, crc32_ieee}`, `detect::char_gru::CharGruModel`.
- Produces:
  - In `detect::context_gru`:
    - `pub const CTX_GRU_MAGIC: [u8; 4] = *b"AKLX";`
    - `pub const CTX_GRU_VERSION: u16 = 1;`
    - `pub struct PrefixCache` *(caches `(prefix_hash: u64, hidden: Vec<f32>)` for the preceding 1..=6 context tokens so scoring candidate `en` vs `fa` never recomputes the prefix GRU steps! Zeroized on `clear()`/`Drop`)*
    - `pub struct GruScratch` *(reusable zero-alloc scratch buffers `h`, `h_next`, `tmp_x`, `tmp_h`, `piece_ids: [u16; 32]`; `ZeroizeOnDrop`)*
    - `pub struct ContextGruModel`:
      - `pub fn load_from_path(path: &Path) -> io::Result<Self>`
      - `pub fn from_bytes(bytes: &[u8]) -> io::Result<Self>` *(validates magic, version, CRC32, dimensions, row-scaled `i8` projection/embedding bounds, and `\u{200c}` preservation in subword tokenizer!)*
      - `pub fn score_candidate_deconfounded(&self, prefix_tokens: &[&str], candidate: &str, next_token: Option<&str>, cache: &mut PrefixCache, scratch: &mut GruScratch) -> f32` *(reuses `PrefixCache` for `prefix_tokens`, tokenizes `candidate` preserving `\u{200c}`, applies subword-piece-count deconfounding normalization `total_logp / (pieces as f32).powf(alpha)` so multi-piece Persian tokens aren't penalized against single-piece English words, and adds `next_token` lookahead log-prob when resolving deferred back-correction!)*
  - In `detect::context`:
    - `pub const MOMENTUM_MIN: i16 = -50;` (`EN`) · `pub const MOMENTUM_MAX: i16 = 50;` (`FA`)
    - `pub const DUAL_RATIO_THRESHOLD: f32 = 30.0;` · `pub const SANDWICH_MIN_ZIPF: u16 = 4500;`
    - `pub struct ContextVerdict { pub preferred_lang: Option<Lang>, pub tier: ActionTier, pub confidence: f32, pub margin: f32 }`
    - `pub struct ContextTracker` *(holds `momentum: i16`, `recent_tokens: Ring<[String; 6]>` zeroized on clear/drop, `prev_short_tokens: [Option<Lang>; 3]`, `name_reading: [u8; 48]` zeroized on drop, `PrefixCache`, `GruScratch`)*:
      - `pub fn new() -> Self`
      - `pub fn clear(&mut self)` *(zeroizes `recent_tokens`, `name_reading`, `PrefixCache`, resets `momentum = 0`)*
      - `pub fn momentum(&self) -> i16`
      - `pub fn observe_committed(&mut self, token: &str, lang: Lang, is_finglish: bool, zipf: Option<u16>)` *(when `is_finglish == true`, does **NOT** shift `momentum` toward EN or FA! Tracks `name_reading` for capitalized names inside EN/FA prose)*
      - `pub fn resolve_ambiguous(&mut self, en_cand: &str, fa_cand: &str, en_zipf: Option<u16>, fa_zipf: Option<u16>, source_lang: Lang, next_hint: Option<(&str, Lang, u16)>, char_scores: Option<CharClassScores>, ctx_model: Option<&ContextGruModel>) -> ContextVerdict` *(combines `ContextGruModel::score_candidate_deconfounded` when loaded with `momentum`, `DualRatio`, `Sandwich`, and `next_hint` lookahead — calibrated single-signal decision without contradictory secondary heuristic vetoes!)*
  - On `Detector`:
    - `pub fn with_context_gru(self, model: ContextGruModel) -> Self`
    - `pub fn context_gru(&self) -> Option<&ContextGruModel>`

- [ ] **Step 1: Write failing tests in `crates/detect/src/context_gru.rs` and `crates/detect/src/context.rs`**

```rust
#[test]
fn context_gru_prefix_cache_matches_uncached_and_deconfounds_bpe_piece_counts() {
    // 1. Corrupt AKLX header / CRC returns Err.
    // 2. score_candidate_deconfounded with warm PrefixCache equals cold pass within 1e-6.
    // 3. Candidate containing '\u{200c}' retains ZWNJ in piece tokenization.
    // 4. Multi-piece FA candidate is not unfairly penalized vs 1-piece EN candidate.
}

#[test]
fn context_tracker_resolves_collisions_isolates_finglish_and_meets_1ms_worker_budget() {
    // 1. Finglish observation ("salam", is_finglish=true) leaves momentum == 0.
    // 2. Cold "of"/"خب" with no next_hint -> ActionTier::DeferAmbiguous.
    // 3. "of"/"خب" with next_hint=("سلام", Lang::Fa, 6100) -> AutoFix to Lang::Fa!
    // 4. "of"/"خب" with next_hint=("course", Lang::En, 5800) -> PassThrough (stays EN)!
    // 5. Combined Stage 3 + Stage 4 (Detector + CharGruModel + ContextGruModel) over 5,000 iters
    //    in --release: avg < 1_000 us AND p99 < 1_000 us (< 1 ms)!
}
```

- [ ] **Step 2: Run tests to verify they fail**
  - Run: `cargo test -p detect context; python -m unittest model/test_pipeline.py -v`
  - Expected: FAIL (`context_gru` and `context` modules not found).

- [ ] **Step 3: Implement `context_gru.rs`, `context.rs`, `model/train_context_gru.py`, and wire into `Detector`**
  - `model/train_context_gru.py`: deterministic PyTorch trainer (`embed_dim = 32`, `hidden_dim = 64`, compact word+subword vocab `~4096` pieces preserving `\u{200c}`, trained on audited EN/FA sentence & bigram/trigram context pairs including collision contexts like `خب سلام`, `of course`, `شد امروز`, `an apple`, `من امروز میام`, `بیا pull request رو چک کنیم`), exporting row-quantized `i8` embeddings/output weights + `f32` GRU weights to external `data/ctx_gru.aklm` (`< 650 KB`) with CRC32 and SHA-256 recorded in `data/model_manifest.json`.
  - Guarantee **zero heap allocations** inside `score_candidate_deconfounded` by keeping `PrefixCache` and `GruScratch` pre-sized at construction time.
  - Zeroize `recent_tokens`, `name_reading`, and `PrefixCache` on `ContextTracker::clear()` and `Drop`.

- [ ] **Step 4: Train local model & verify tests + `< 1 ms` Stage 3+4 latency**
  - Run: `python model/train_context_gru.py; python -m unittest model/test_pipeline.py -v; cargo test -p detect --release`
  - Expected: All PASS, combined Stage 3 + Stage 4 `< 1 ms` (`avg` and `p99`), 0 warnings.

- [ ] **Step 5: Commit**
  - `git add crates/detect/src/{context_gru,context,lib}.rs data/ctx_gru.aklm data/model_manifest.json model/train_context_gru.py model/test_pipeline.py`
  - `git commit -m "feat(detect,model): add pure-Rust ContextGRU-LM (GruScratch, prefix_cache, deconfounded) and ContextTracker"`

---

### Task 5: Post-Shield Subtoken Splitter (`. - @ #`, `API-کلید`, `HyphenHead`/`HyphenTail`, `NumberFix`)

**Files:**
- Create: `crates/detect/src/subtoken.rs`
- Modify: `crates/detect/src/lib.rs` (integrate `try_detect_subtoken_split` strictly after hard guards, wrapped punctuation, slash pairs, and EN+FA hybrids)

**Interfaces:**
- Consumes: `core_types::{ActionTier, AppConfig, Decision, DecisionReason, DecodedPair, KeyCode, KeyEvent, Lang, PersianLayoutKind, ShieldReason}`, `guards::{classify_format_shield, is_hard_secret_format, ExceptionStore, GuardContext}`, `detect::Detector`.
- Produces:
  - `pub struct SubtokenDecision { pub decision: Decision, pub keep_layout: bool }` *(when `keep_layout == true` — e.g., numeric-anchored `NumberFix` such as `123sghl` → `123سلام` when trailing digits remain, or `API-کلید` with EN tail `کلید-API` — `engine` preserves the appropriate layout without unwanted layout flapping!)*
  - `pub fn try_detect_subtoken_split(detector: &Detector, events: &[KeyEvent], full_dec: &DecodedPair, source_lang: Lang, fa_layout: PersianLayoutKind, ctx: &GuardContext, exceptions: &ExceptionStore) -> Option<SubtokenDecision>`:
    - **Hard pre-conditions (Zero-FP gate):** aborts immediately if `ctx.is_password_field || ctx.is_password_manager || ctx.manual_switch_protected || ctx.seed_phrase_window`, or if `exceptions.contains_normalized(&full_dec.en)` / `fa_normalized`, or if `is_hard_secret_format(&full_dec.en)`, or if `classify_format_shield(full_dec, source_lang).is_some()` (`Url`, `Email`, `Path`, `HexLiteral`, `VersionLiteral`, `BareDomain`, `DigitsOnly`).
    - **Rule A — Hyphenated bilingual & Persian compounds (`HyphenHead`/`HyphenTail`):** splits on ASCII `-` (`2..=3` parts, never leading/trailing `-`, never CLI `--flag`, never pure numeric ranges `13-14`). Evaluates each part independently: preserves already-valid `EN` acronyms/words (`API`, `docker`, `config`) while fixing wrong-layout `FA` parts (`API-;gdn` → `API-کلید`, `docker-sv,ds` → `docker-سرویس`, `;gdn-API` → `کلید-API`, `thdg-config` → `فایل-config`) and pure-FA hyphen compounds (`mv,Ci-hdk` → `پروژه-این`).
    - **Rule B — `NumberFix` (alphanumeric head/tail with `ADR-007` untouched digits):** separates a leading or trailing ASCII digit run (`123sghl` → `123سلام`, `sghl2026` → `سلام2026`) ONLY when the alphabetic part is `>= 3` letters, is NOT a known technical alphanumeric token (`utf8`, `base64`, `sha256`, `win11`, `h264`, `mp4`, `es2020`, `k8s`, `v2`), has zero mixed-case password entropy, and resolves cleanly to the opposite language (`AutoFix`). Sets `keep_layout = true` when digits are at the end (`sghl2026`) or numeric-list prefix.
    - **Rule C — Dot-joined missing-space prose (`.`):** splits on a single ASCII `.` ONLY when neither side is empty, both sides are `>= 3` letters, full token did NOT trigger `BareDomain`/TLD/`VersionLiteral`/`Url`/`Email`, and **both** sides resolve cleanly to the same target language (`sghl.o,fd` → `سلام.خوبی`).
    - **Rule D — Multi-part `#hashtags` & `@mention` protection:** `#` followed by hyphen/ZWNJ Persian segments (`#mv,Ci-hdk` → `#پروژه-این`) converts ONLY when the tag is not a C/C++/code directive (`#define`, `#include`, `#pragma`, `#ifdef`, `#endif`) or numeric (`#123`). Tokens starting with `@` (`@sample_channel`, `@user`) remain `PassThrough` on `EN` (`Zero-FP` preserved!).

- [ ] **Step 1: Write failing tests in `crates/detect/src/subtoken.rs`**

```rust
#[test]
fn subtoken_splitter_fixes_bilingual_hyphens_numberfix_dot_prose_and_hashtags() {
    // Load real external lexicons + supplements.
    // Assert AutoFix + DecisionReason::SubtokenSplit:
    // - "API-;gdn" (EN)  -> "API-کلید"
    // - "docker-sv,ds" (EN) -> "docker-سرویس"
    // - "thdg-config" (EN) -> "فایل-config"
    // - "123sghl" (EN) -> "123سلام" (ASCII digits untouched!)
    // - "sghl2026" (EN) -> "سلام2026" (keep_layout == true)
    // - "sghl.o,fd" (EN) -> "سلام.خوبی"
    // - "#mv,Ci-hdk" (EN) -> "#پروژه-این"
}

#[test]
fn subtoken_splitter_preserves_zero_fp_on_code_urls_handles_ranges_and_tech_tokens() {
    // Assert PassThrough (zero AutoFix) for:
    // "example.com/sign", "user@example.com", "@sample_channel", "#define", "#123",
    // "13-14", "v1.2.3", "0xdeadbeef", "utf8", "base64", "sha256", "win11", "--flag", "api.json".
}
```

- [ ] **Step 2: Run test to verify it fails**
  - Run: `cargo test -p detect subtoken`
  - Expected: FAIL (`subtoken` module not found).

- [ ] **Step 3: Implement `crates/detect/src/subtoken.rs` and wire into `Detector::detect_events_with_decoded`**
  - Zeroize temporary per-part `DecodedPair` buffers (`ZeroizeOnDrop`).
  - Preserve full Phase 1 `Zero-FP` behavior on `zero_fp_corpus.json` and `SCEN-SAFE-001`..`006`.

- [ ] **Step 4: Run tests and full offline eval**
  - Run: `cargo test -p detect -p guards --release; cargo run --release -p akl-cli -- eval`
  - Expected: All PASS, `Zero-FP: 101/101`, `Golden: 64/64`, 0 warnings.

- [ ] **Step 5: Commit**
  - `git add crates/detect/src/{subtoken,lib}.rs`
  - `git commit -m "feat(detect): add post-shield subtoken splitting (API-کلید, NumberFix, dot-prose, hashtags)"`

---

### Task 6: Tier 2 `DeferBuffer` Back-Correction (`2 words / 24 chars`, `5 s` TTL) & Symmetric `layout_back`

**Files:**
- Create: `crates/engine/src/defer_buffer.rs`
- Create: `crates/engine/src/layout_back.rs`
- Modify: `crates/engine/src/{lib,profile,session,sim}.rs`, `crates/engine/tests/user_regressions.rs`, `crates/app-tray/src/runtime.rs` (match arm for `SwitchLayoutOnly`)

**Interfaces:**
- Consumes: `core_types::{ActionTier, AppConfig, CharClassScores, DecisionReason, DeleteSpan, EnterMode, KeyCode, KeyEvent, Lang, PersianLayoutKind, Phase2Options}`, `detect::{ContextTracker, ContextVerdict, Detector}`, `engine::{AppKind, AppProfile, EngineAction, TabOffer, UndoEntry, UndoStack, WordBuffer}`.
- Produces:
  - On `AppProfile` (`crates/engine/src/profile.rs`):
    - `pub enter_mode: EnterMode` (`PassThrough`, `DocumentNewline`, or `ChatGuard`)
    - `pub allow_early_switch: bool` (`false` for `TerminalOrIde`, `Spreadsheet`, `FileDialog`, `Excluded`, `google_docs`/`slow_web_editor`)
    - `pub allow_multiword_back_correct: bool` (`true` for `Standard`, `Chat`, `NotepadWin11`, `Word`, `gecko`; `false` for `electron()` / `chat_chromium()` where multi-word BiDi cursor jumps degrade cleanly to `OfferTab`!)
    - `pub fn web_chat() -> Self` (`kind: AppKind::Chat`, `enter_mode: EnterMode::ChatGuard`, `split_chromium_repeats: true`, `drop_completion: false`, `allow_multiword_back_correct: false`)
  - In `engine::defer_buffer`:
    - `pub const DEFER_MAX_WORDS: usize = 2;`
    - `pub const DEFER_MAX_CHARS: usize = 24;`
    - `pub const DEFER_TTL_MS: u64 = 5_000;`
    - `pub struct DeferredWord` *(derives `Zeroize`, `ZeroizeOnDrop`: `original_text`, `candidate_text`, `source_lang`, `target_lang`, `source_hkl`, `fa_layout`, `en_zipf`, `fa_zipf`, `char_scores`, `trailing_space`, `created_at_ms`)*
    - `pub struct DeferBuffer` *(derives `ZeroizeOnDrop`)*:
      - `pub fn push(&mut self, word: DeferredWord, now_ms: u64) -> bool` *(drops/flushes if expired `> 5_000 ms`, enforces `<= 2` words and `<= 24` total Unicode scalar chars)*
      - `pub fn expire_if_needed(&mut self, now_ms: u64) -> bool`
      - `pub fn clear(&mut self)` *(zeroizes every `DeferredWord`!)*
      - `pub fn is_empty(&self) -> bool` / `pub fn words(&self) -> &[DeferredWord]`
      - `pub fn build_atomic_back_correction(&self, resolving_orig: &str, resolving_repl: &str, trailing_space: bool) -> (DeleteSpan, String, String)` *(returns `(full_span, full_original_joined, full_replacement_joined)` covering deferred words + spaces + resolving word so `AutoReplace` and `UndoEntry` are 100% atomic!)*
  - In `engine::layout_back`:
    - `pub const LAYOUT_BACK_TIMEOUT_MS: u64 = 15_000;`
    - `pub struct LayoutBackState` *(strictly `Lang`-enum driven — **zero `char::is_lowercase()` calls**!)*:
      - `pub fn reset(&mut self)`
      - `pub fn observe_valid_source(&mut self, lang: Lang, now_ms: u64)`
      - `pub fn resolve_autofix_hkl(&mut self, target_lang: Lang, fa_hkl: isize, en_hkl: isize, symmetric: bool, now_ms: u64) -> isize` *(supports `FA -> 1 EN -> FA` AND `EN -> 1 FA -> EN` when `symmetric == true`; releases on 2 consecutive opposite-language words!)*
      - `pub fn on_backspace_at_word_start(&mut self, now_ms: u64) -> Option<(Lang, isize)>` *(clean-room Backspace revert: if user immediately presses `Backspace` after an Auto-Returned word boundary to edit that embedded word, restores `(embedded_lang, embedded_hkl)`!)*
  - On `Phase1Engine` (`crates/engine/src/session.rs` — add `pub type Engine = Phase1Engine;` alias for clean Phase 2 callers while preserving 100% Phase 1 API compatibility!):
    - `pub fn with_phase2_options(cfg: AppConfig, opts: Phase2Options) -> Self`
    - `pub fn context_tracker(&self) -> &ContextTracker` / `pub fn defer_buffer(&self) -> &DeferBuffer`
    - New `EngineAction::SwitchLayoutOnly { target_lang: Lang, target_hkl: isize }` *(used by `layout_back` Backspace restore when no text deletion is needed!)*

- [ ] **Step 1: Write failing tests in `crates/engine/src/defer_buffer.rs`, `layout_back.rs`, and `session.rs`**

```rust
#[test]
fn defer_buffer_back_corrects_collisions_enforces_2word_24char_5s_and_clears_on_backspace() {
    // 1. "of sghl " (EN start, Chat) -> deferred "of", then atomic AutoReplace "of sghl " -> "خب سلام " + 1 atomic UndoEntry!
    // 2. "of course " (EN start, Chat) -> deferred "of" cleared untouched (0 AutoFix, 0 extra keys).
    // 3. "an hlv,c " -> "شد امروز "; "lk hlv,c ldhl " -> "من امروز میام ".
    // 4. "fdh pull request v, ]; ;kdl " (FA start, Chat) -> "بیا pull request رو چک کنیم " (0 extra keys!).
    // 5. Plain Backspace, arrow key, sentence-end '.', focus loss, manual Alt+Shift, or >5_000 ms silence clears & zeroizes DeferBuffer.
    // 6. Electron profile (allow_multiword_back_correct == false) degrades cleanly to OfferTab instead of multi-word jump.
}

#[test]
fn symmetric_layout_back_supports_both_directions_and_backspace_restore_without_is_lowercase() {
    // 1. FA base + single EN "docker " -> returns FA HKL; Backspace right after space emits SwitchLayoutOnly(Lang::En, en_hkl)!
    // 2. EN base + single FA "سلام " (symmetric=true) -> returns EN HKL; 2nd consecutive FA word switches permanently to FA.
    // 3. 2 consecutive EN words in FA base release layout_back into EN ("سلام please check this file ").
    // 4. Resets on Enter, focus change, >15_000 ms pause, or manual Alt+Shift.
}
```

- [ ] **Step 2: Run test to verify it fails**
  - Run: `cargo test -p engine`
  - Expected: FAIL (`defer_buffer`, `layout_back`, `SwitchLayoutOnly` not found).

- [ ] **Step 3: Implement `defer_buffer.rs`, `layout_back.rs`, `AppProfile` fields, and wire into `session.rs`**
  - In `Phase1Engine::on_key_event_with_decoded`:
    - Route `ExactCollision` and ambiguous 2-char words (`OfferTab` / `DeferAmbiguous`) through `ContextTracker::resolve_ambiguous` first:
      - If context is already decisive (`AutoFix`) → apply immediately.
      - Else if `phase2.enable_back_correction && app.allow_multiword_back_correct` → push into `DeferBuffer` (leave screen untouched!).
      - Else if `app.allow_tab_popup` → fall back cleanly to Tier 3 `OfferTab`.
    - When a resolving word completes (`AutoFix` or `AlreadyValidSource`) while `!defer_buffer.is_empty()`, evaluate `ContextTracker` with `next_hint` and either emit ONE atomic back-correction `AutoReplace` + ONE atomic `UndoEntry` or commit & clear `DeferBuffer`.
    - Clear & zeroize `DeferBuffer` on plain `Backspace`, `Enter`, nav keys, focus/click, manual switch, sentence-end `.`/`؟`/`?`/`!`, or `> 5_000 ms` gap.
    - Replace Phase 1's asymmetric `base_fa_sentence` fields with `LayoutBackState`.
    - Handle `EngineAction::SwitchLayoutOnly` in `crates/engine/src/sim.rs` and `crates/app-tray/src/runtime.rs` so the full workspace compiles cleanly at this commit, and point `test_friction_meter_counts_tab_helper_key_as_extra_key` in `crates/engine/tests/user_regressions.rs` to `"electron"` (where `allow_multiword_back_correct = false` still emits Tier 3 `OfferTab`).

- [ ] **Step 4: Run tests and verify zero regression across workspace**
  - Run: `cargo test -p engine --release; cargo test --workspace --release`
  - Expected: All PASS, 0 warnings.

- [ ] **Step 5: Commit**
  - `git add crates/engine/src/{defer_buffer,layout_back,profile,session,sim,lib}.rs crates/engine/tests/user_regressions.rs crates/app-tray/src/runtime.rs`
  - `git commit -m "feat(engine): add Tier 2 DeferBuffer back-correction and symmetric layout_back"`

---

### Task 7: Mid-Word Early Detection (`Early::NotYet`), `note_unconfirmed_switch`, `dirty_late_stroke_plan` & `re-eval origin`

**Files:**
- Create: `crates/engine/src/early.rs`
- Modify: `crates/engine/src/{lib,session}.rs`

**Interfaces:**
- Consumes: `core_types::{AppConfig, CharClassScores, DecisionReason, DeleteSpan, EarlyDecision, KeyCode, KeyEvent, Lang, PersianLayoutKind, Phase2Options}`, `detect::{CharGruScratch, Detector, PrefixStats}`, `engine::{AppProfile, EngineAction, UndoEntry, WordBuffer}`, `guards::{classify_format_shield, is_hard_secret_format, ExceptionStore, GuardContext}`.
- Produces:
  - In `engine::early`:
    - `pub const EARLY_MIN_KEYS: usize = 4;`
    - `pub const EARLY_MIN_TARGET_MAX_ZIPF: u16 = 4200;`
    - `pub const UNCONFIRMED_SWITCH_GRACE_MS: u64 = 350;`
    - `pub struct EarlyOriginState` *(fixed `[KeyEvent; 64]` + `len: usize` + `original_lang` + `original_hkl` + `switched_lang` + `switched_hkl` + `switched_at_ms` + `unconfirmed_switch: bool` + `late_strokes_seen: u8` + `emitted_on_screen: String`; implements `Zeroize` & `Drop` with volatile key zeroing identical to `WordBuffer`!)*
    - `pub struct EarlySwitchTracker`:
      - `pub fn new() -> Self`
      - `pub fn clear(&mut self)` *(zeroizes `EarlyOriginState`!)*
      - `pub fn is_active(&self) -> bool`
      - `pub fn evaluate_mid_word(&self, events: &[KeyEvent], source_lang: Lang, fa_layout: PersianLayoutKind, app: &AppProfile, ctx: &GuardContext, detector: &Detector, exceptions: &ExceptionStore, char_scratch: &mut CharGruScratch, cfg: &AppConfig) -> EarlyDecision`:
        - Returns `EarlyDecision::Blocked` if `!app.allow_early_switch` (disabled on `TerminalOrIde`, `Spreadsheet`, `FileDialog`, `Excluded`, `google_docs`/`slow_web_editor`), `ctx.is_password_field`, `ctx.manual_switch_protected`, `ctx.seed_phrase_window`, or hard format/secret shield matches prefix.
        - Returns `EarlyDecision::NotYet` if `events.len() < EARLY_MIN_KEYS`, OR if the **trailing** key is an ambiguous punctuation/sign key (`,`, `;`, `'`, `[`, `]`, `\`, `.`, `-`, `/`, `Shift+key` — clean-room rule: punctuation-letter key *inside* word allowed, *trailing* waits!).
        - Queries `Lexicon::en_prefix_stats` & `Lexicon::fa_prefix_stats`: fires `EarlyDecision::TriggerEarly { target, confidence }` ONLY when `source_stats.count == 0 && target_stats.count > 0 && target_stats.max_zipf >= EARLY_MIN_TARGET_MAX_ZIPF` AND (when `CharGruModel` loaded) `p_finglish < 0.40`.
      - `pub fn note_unconfirmed_switch(&mut self, origin_events: &[KeyEvent], original_lang: Lang, original_hkl: isize, switched_lang: Lang, switched_hkl: isize, emitted_text: String, now_ms: u64)`
      - `pub fn record_post_switch_key(&mut self, ev: KeyEvent, observed_os_lang: Lang, fa_layout: PersianLayoutKind, cfg: &AppConfig, now_ms: u64) -> Option<(DeleteSpan, String)>` *(implements **`dirty_late_stroke_plan`**: appends `ev` to `origin_events`; if `observed_os_lang == original_lang` within `UNCONFIRMED_SWITCH_GRACE_MS` because Windows has not finished applying `WM_INPUTLANGCHANGEREQUEST` yet, computes the 1-char catch-up fix into `switched_lang` and clears `unconfirmed_switch` once `observed_os_lang == switched_lang`!)*
      - `pub fn reeval_on_boundary(&mut self, fa_layout: PersianLayoutKind, ctx: &GuardContext, detector: &Detector, exceptions: &ExceptionStore, cfg: &AppConfig) -> Option<ReEvalRevert>` *(implements **`re-eval origin`**: decodes full `origin_events`, runs `Detector::detect_events` against `original_lang`; if the complete word is `AlreadyValidSource`, `FinglishPassThrough`, or `Guard(_)`, returns `Some(ReEvalRevert { span, original_text, restore_lang, restore_hkl })` so `Phase1Engine` automatically reverts cleanly!)*

- [ ] **Step 1: Write failing tests in `crates/engine/src/early.rs`**

```rust
#[test]
fn early_switch_waits_on_trailing_sign_key_triggers_on_unmistakable_prefix_and_blocks_slow_editors() {
    // 1. "sghl" (EN, Standard) -> TriggerEarly { target: Lang::Fa, .. } (en_prefix_stats.count == 0, fa "سلام" max_zipf >= 5000).
    // 2. Trailing sign key "]x," (trailing ',') -> EarlyDecision::NotYet; "]x,v" (',' now mid-word) -> TriggerEarly(Lang::Fa).
    // 3. Finglish prefix "sala" / "chet" -> NOT TriggerEarly (protected by en_prefix_stats or CharGRU Finglish).
    // 4. AppProfile::google_docs() / TerminalOrIde / Excluded -> EarlyDecision::Blocked.
}

#[test]
fn early_switch_dirty_late_stroke_plan_and_reeval_origin_revert_false_early_switch() {
    // 1. After early switch EN->FA on prefix, 1 key arriving while OS still reports Lang::En
    //    within 350 ms produces catch-up replacement and tracks full origin_events.
    // 2. Synthetic rare-EN / URL / Finglish word whose 4-char prefix triggered early switch:
    //    on Space boundary, reeval_on_boundary detects full origin word is valid EN or shielded
    //    and returns ReEvalRevert restoring exact original text & original_hkl!
    // 3. Plain Backspace or focus change clears and zeroizes EarlyOriginState.
}
```

- [ ] **Step 2: Run test to verify it fails**
  - Run: `cargo test -p engine early`
  - Expected: FAIL (`early` module not found).

- [ ] **Step 3: Implement `crates/engine/src/early.rs` and wire into `Phase1Engine` (`crates/engine/src/session.rs`)**
  - Integrate `EarlySwitchTracker` into `on_key_event_with_decoded` (gated by `phase2.enable_early_switch && app.allow_early_switch && self.defer_buffer.is_empty()`).
  - On `Space` / closing punctuation while `early_tracker.is_active()`: run `reeval_on_boundary` FIRST; if revert needed, emit `EngineAction::AutoReplace` with `restore_hkl` (and do NOT pollute `UndoStack` with a broken pair); if confirmed, push one complete `UndoEntry` (`original_full_text` ↔ `final_switched_text`) and commit cleanly.
  - Clear & zeroize `EarlySwitchTracker` on plain `Backspace`, `Enter`, nav keys, focus/click, or manual switch.

- [ ] **Step 4: Run tests and verify zero regression**
  - Run: `cargo test -p engine --release`
  - Expected: All PASS, 0 warnings.

- [ ] **Step 5: Commit**
  - `git add crates/engine/src/{early,session,lib}.rs`
  - `git commit -m "feat(engine): add mid-word early detection (Early::NotYet), dirty late-stroke plan, and re-eval origin"`

---

### Task 8: `Enter Guard` Engine Policy + Lock-Free `KeyClaims` (`token_seq`, `TTL = 10 s`) + Web-Chat `SetWinEventHook` + `Ctrl+L/F/K` Suppression

**Files:**
- Create: `crates/engine/src/enter_guard.rs`
- Create: `crates/platform-win/src/claims.rs`
- Modify: `crates/engine/src/{lib,session,sim}.rs`
- Modify: `crates/platform-win/src/{lib,safety,win_event,keygate,hook}.rs` (add `RawHookEvent::token_seq: u64` in `lib.rs`!)
- Modify: `crates/app-tray/src/runtime.rs` (exhaustive match arms for `AutoReplaceWithNewline` / `EnterGuarded` stub until Task 9)

**Interfaces:**
- Consumes: `core_types::{ActionTier, DecisionReason, DeleteSpan, EnterMode, EnterVerdict, KeyCode, KeyEvent, Lang, PersianLayoutKind, Phase2Options}`, `detect::{ContextTracker, Detector}`, `engine::{AppProfile, DeferBuffer, EngineAction, TabOffer, WordBuffer}`, `platform_win::{KeyGate, GateDecision, HookControlEvent, FocusSafetyState, WinEventGuard}`.
- Produces:
  - In `engine::enter_guard`:
    - `pub const STANDALONE_CHAT_BYPASS_EN: &[&str]` *(includes `"hi"`, `"is"`, `"do"`, `"id"`, `"ha"`, `"of"`, `"an"`, `"ok"`, `"no"`, `"so"`, `"go"`, `"to"`, `"in"`, `"on"`, `"me"`, `"my"`, `"we"`, `"he"`, `"up"`, `"at"`, `"by"`, `"or"`, `"as"`, `"if"`)*
    - `pub struct PreparedEnterAction { pub verdict: EnterVerdict, pub span: DeleteSpan, pub replacement: String, pub target_lang: Lang, pub target_hkl: isize, pub original_text: String }` *(derives `Zeroize`, `ZeroizeOnDrop`)*
    - `pub fn evaluate_enter_guard(word_events: &[KeyEvent], defer_buf: &DeferBuffer, source_lang: Lang, source_hkl: isize, fa_hkl: isize, fa_layout: PersianLayoutKind, app: &AppProfile, ctx: &GuardContext, detector: &Detector, exceptions: &ExceptionStore, context: &mut ContextTracker, opts: &Phase2Options, cfg: &AppConfig, now_ms: u64) -> Option<PreparedEnterAction>`:
      - `EnterMode::PassThrough` or `!opts.enable_enter_guard` → `None`.
      - `EnterMode::DocumentNewline` (`NotepadWin11`, `Word`, `google_docs`, `Standard`): returns `Some(PreparedEnterAction { verdict: EnterVerdict::AutoFixAndNewline, .. })` when active word (+ optional `DeferBuffer`) resolves to `AutoFix` (covers `BUG-005` `"sghl\n"` → `"سلام\n"`!).
      - `EnterMode::ChatGuard` (desktop & web chat apps):
        - If standalone word matches `STANDALONE_CHAT_BYPASS_EN` and `context.momentum() <= 0 && defer_buf.is_empty()` → returns `None` (never blocks standalone `hi`, `is`, `do`, `id`, `ha`, cold `of`!).
        - If active word (e.g. `sghl`, or `of` WITH prior FA context `momentum > 0`, or `defer_buf` + word) resolves to `AutoFix` → returns `Some(PreparedEnterAction { verdict: EnterVerdict::HoldChatGuard, .. })`!
  - On `Phase1Engine` (`crates/engine/src/session.rs`):
    - `pub fn precompute_enter_verdict(&mut self, source_lang: Lang, source_hkl: isize, fa_hkl: isize, fa_layout: PersianLayoutKind, app: &AppProfile, ctx: &GuardContext, detector: &Detector, exceptions: &ExceptionStore, now_ms: u64) -> EnterVerdict` *(stores `PreparedEnterAction` internally and returns the atomic `EnterVerdict` to arm into `KeyClaims`!)*
    - `pub fn on_enter_guarded(&mut self, verdict: EnterVerdict, app: &AppProfile, now_ms: u64) -> EngineAction`:
      - For `EnterVerdict::HoldChatGuard`: creates a `TabOffer` (`trailing_space = false`) and returns `EngineAction::ShowTabPopup { offer }` — **NEVER emits/replays `Enter`**! Pressing `Tab` applies the fix leaving the message unsent until the user presses a second `Enter`; pressing a second `Enter` immediately passes through because `KeyClaims` already atomically consumed the claim!
      - For `EnterVerdict::AutoFixAndNewline`: returns `EngineAction::AutoReplaceWithNewline { span, text, target_lang, target_hkl }` (pushing `UndoEntry` and clearing `WordBuffer`/`DeferBuffer`)!
  - In `platform-win::claims`:
    - `pub const CLAIM_TTL_MS: u64 = 10_000;`
    - `pub struct KeyClaims` *(lock-free: `packed_verdict_expiry: AtomicU64`, `armed_token_seq: AtomicU64`, `armed_typed_seq: AtomicU64`)*:
      - `pub fn new() -> Self`
      - `pub fn arm_enter(&self, verdict: EnterVerdict, token_seq: u64, typed_seq: u64, now_ms: u64)`
      - `pub fn clear(&self)`
      - `pub fn try_claim_enter(&self, token_seq: u64, typed_seq: u64, now_ms: u64) -> Option<EnterVerdict>` *(single-winner CAS to `0`, enforces `now_ms <= expires_ms` AND exact `(token_seq, typed_seq)` match!)*
  - In `platform-win::safety` & `win_event`:
    - `pub fn is_web_chat_title(title_clean: &str) -> bool` *(zero-alloc in-RAM matching of `Telegram Web`, `WhatsApp`, `Slack`, `Discord`, `Microsoft Teams`, `Bale`, `Eitaa`, `Rubika`, `Soroush`, `Google Chat`, `Messenger`; browser tabs matching this classify as `AppProfile::web_chat()`!)*
  - In `platform-win::keygate` & `hook`:
    - `KeyGate` adds `token_seq: AtomicU64`, `claims: KeyClaims`, `consumed_enter_down: AtomicBool`, `enter_guard_suppressed: AtomicBool`.
    - `KeyGate::current_token_seq(&self) -> u64`, `bump_token_seq(&self) -> u64`, `arm_enter_claim(&self, verdict: EnterVerdict, token_seq: u64, typed_seq: u64, now_ms: u64)`, `clear_enter_claim(&self)`, `reset_enter_guard_suppression(&self)`.
    - `Ctrl+L` (`VK_L = 0x4C`), `Ctrl+F` (`VK_F = 0x46`), `Ctrl+K` (`VK_K = 0x4B`) (without `Alt`/`Shift`/`Win`/`AltGr`) set `enter_guard_suppressed = true` and clear active claims so browser address bar / find / quick-switcher `Enter` is never intercepted; cleared on `VK_ESCAPE`, `VK_RETURN` key-up, or focus/click!
    - Plain `VK_RETURN` (`!ctrl && !alt_raw && !shift && !win`) queries `claims.try_claim_enter(tok_seq, seq_before_enter, now_ms)`: on hit sets `consumed_enter_down = true` and returns `GateDecision::ConsumeEnterGuard(verdict)` (`LRESULT(1)` in `keyboard_proc`, emitting `HookControlEvent::EnterGuarded { verdict, token_seq, typed_seq, timestamp_ms }`)! `Shift+Enter` always passes through untouched.

- [ ] **Step 1: Write failing tests in `crates/engine/src/enter_guard.rs`, `crates/platform-win/src/claims.rs`, `safety.rs`, and `keygate.rs`**

```rust
// In crates/platform-win/src/claims.rs:
#[test]
fn key_claims_enforces_exact_token_and_typed_seq_10s_ttl_and_single_winner_cas() {
    let claims = KeyClaims::new();
    claims.arm_enter(EnterVerdict::HoldChatGuard, 7, 42, 1_000);
    assert_eq!(claims.try_claim_enter(6, 42, 1_050), None);  // wrong token_seq
    assert_eq!(claims.try_claim_enter(7, 43, 1_050), None);  // stale typed_seq
    assert_eq!(claims.try_claim_enter(7, 42, 11_001), None); // expired > 10s
    assert_eq!(claims.try_claim_enter(7, 42, 2_000), Some(EnterVerdict::HoldChatGuard));
    assert_eq!(claims.try_claim_enter(7, 42, 2_001), None);  // single-winner CAS consumed!
}

// In crates/platform-win/src/keygate.rs:
#[test]
fn keygate_enter_guard_consumes_down_and_up_respects_shift_enter_and_ctrl_l_f_k_suppression() {
    // 1. Armed HoldChatGuard consumes plain VK_RETURN down+up; 2nd Enter passes through!
    // 2. Shift+Enter passes through untouched even while armed.
    // 3. Ctrl+L, Ctrl+F, Ctrl+K suppress Enter Guard until Esc or Enter key-up.
    // 4. Re-run test_keygate_latency_budget_under_6_5_us (200,000 iters --release): avg <= 6.5 us AND p99 <= 6.5 us!
}
```

- [ ] **Step 2: Run tests to verify they fail**
  - Run: `cargo test -p engine enter_guard; cargo test -p platform-win --lib`
  - Expected: FAIL (`enter_guard`, `claims`, `is_web_chat_title`, `ConsumeEnterGuard` not found).

- [ ] **Step 3: Implement `enter_guard.rs`, `claims.rs`, `safety.rs` web-chat classifier, `keygate.rs`, and `hook.rs`**
  - Verify `keyboard_proc` keeps `should_invalidate_focus_on_key` returning `false` when `GateDecision::ConsumeEnterGuard(_)` swallows `Enter` (focus did not leave the chat box!).
  - Verify `KeyGate::evaluate` performs zero heap allocations, zero locks, zero Win32 UI/COM calls.

- [ ] **Step 4: Run tests and verify `KeyGate` `≤ 6.5 µs` latency gate**
  - Run: `cargo test -p engine --release; cargo test -p platform-win --release`
  - Expected: All PASS, `KeyGate::evaluate` `avg ≤ 6.5 µs` AND `p99 ≤ 6.5 µs`, 0 warnings.

- [ ] **Step 5: Commit**
  - `git add crates/engine/src/{enter_guard,session,sim,lib}.rs crates/platform-win/src/{claims,safety,win_event,keygate,hook,lib}.rs crates/app-tray/src/runtime.rs`
  - `git commit -m "feat(engine,platform-win): add Enter Guard policy, lock-free KeyClaims (token_seq), and in-RAM web-chat WinEvent detection"`

---

### Task 9: `app-tray` Runtime Integration (External `.aklm` Loading, `KeyClaims` Pre-Arming, `EnterGuarded`, & Early Switch)

**Files:**
- Modify: `crates/platform-win/src/inject.rs` (add `pub fn send_single_enter_own() -> Result<(), InjectError>` for `DocumentNewline` only)
- Modify: `crates/app-tray/src/{paths,runtime}.rs`

**Interfaces:**
- Consumes: `core_types::{EnterMode, EnterVerdict, Phase1Config, Phase2Options}`, `detect::{CharGruModel, ContextGruModel, Detector, Lexicon}`, `engine::{EngineAction, Phase1Engine}`, `platform_win::{HookControlEvent, KeyGate, RawHookEvent, inject_replacement, request_hkl, send_single_enter_own}`.
- Produces:
  - On `AppPaths` (`crates/app-tray/src/paths.rs`):
    - `pub char_gru_aklm: PathBuf` (`data_dir.join("char_gru.aklm")`)
    - `pub ctx_gru_aklm: PathBuf` (`data_dir.join("ctx_gru.aklm")`)
    - Both strictly obey `resolve_data_dir` (release builds load ONLY from `<exe_dir>/data/`, never untrusted CWD; missing or invalid `.aklm` falls back gracefully to deterministic Stage 3/4 without crashing!).
  - In `platform-win::inject`:
    - `pub fn send_single_enter_own() -> Result<(), InjectError>` *(sends `VK_RETURN` down+up tagged `OWN_KEY_TAG` and verifies `SendInput` count == 2; called **exclusively** for `EngineAction::AutoReplaceWithNewline` in non-chat `EnterMode::DocumentNewline` editors — NEVER in `ChatGuard`!)*
  - In `app-tray::runtime`:
    - Loads optional `CharGruModel` + `ContextGruModel` when `initial_cfg.phase2.enable_neural_lm` is true and wires them onto `Detector` (`with_char_gru`, `with_context_gru`); creates `Phase1Engine::with_phase2_options(app_cfg.clone(), cfg.phase2.clone())`.
    - Handles all new `EngineAction` variants:
      - `EngineAction::SwitchLayoutOnly { target_lang, target_hkl }`: marks `gate.mark_pending_self_switch(now_ms + PENDING_LAYOUT_GRACE_MS)` and posts `request_hkl(...)` (used by `layout_back` Backspace restore!).
      - `EngineAction::AutoReplaceWithNewline { span, text, target_lang, target_hkl }`: runs `inject_replacement(...)` with `expected_seq = ev.typed_seq`; ONLY if `inject_replacement` succeeds AND `gate.current_typed_seq() == expected_seq`, calls `send_single_enter_own()`.
    - Pre-arms `KeyClaims` after every non-boundary keystroke processed in `run_worker_loop`: if `current_profile.enter_mode != EnterMode::PassThrough && !safety.is_protected()`, computes `verdict = engine.precompute_enter_verdict(...)` and calls `gate.arm_enter_claim(verdict, ev.token_seq, ev.typed_seq, now_ms)` (or `gate.clear_enter_claim()` on `EnterVerdict::None` / boundary / password / focus change / click / manual switch).
    - Handles `HookControlEvent::EnterGuarded { verdict, token_seq, typed_seq, timestamp_ms }`:
      - Invokes `engine.on_enter_guarded(verdict, &current_profile, timestamp_ms)`.
      - On `ShowTabPopup { offer }` (`ChatGuard`): probes caret, arms `gate.set_tab_offer(expires_ms)`, shows `Tab` popup — **NEVER sends `Enter`!**
      - On `AutoReplaceWithNewline` (`DocumentNewline`): executes safe replacement + `send_single_enter_own()`.
    - Metadata-only `--diag` logging for `ENTER_GUARD`, `BACK_CORRECT`, `EARLY_SWITCH`, `REEVAL_REVERT`, and model load status (**ZERO raw keystrokes, typed words, replacements, or window titles!**).

- [ ] **Step 1: Write failing tests in `crates/app-tray/src/paths.rs` and `crates/platform-win/src/inject.rs`**

```rust
// In crates/app-tray/src/paths.rs:
#[test]
fn app_paths_resolves_optional_aklm_models_inside_strict_data_dir_only() {
    // Assert paths.char_gru_aklm == data_dir.join("char_gru.aklm")
    // and paths.ctx_gru_aklm == data_dir.join("ctx_gru.aklm"),
    // never falling back to CWD in release without --dev-data.
}

// In crates/platform-win/src/inject.rs:
#[test]
fn build_single_enter_own_batch_tags_own_key_and_emits_down_up() {
    // Assert 2 InputItems (VK_RETURN down + up), both tagged OWN_KEY_TAG, zero Shift/Ctrl/Alt.
}
```

- [ ] **Step 2: Run tests to verify they fail**
  - Run: `cargo test -p app-tray -p platform-win`
  - Expected: FAIL (`char_gru_aklm`, `ctx_gru_aklm`, `send_single_enter_own` not found).

- [ ] **Step 3: Implement `paths.rs`, `inject.rs` helper, and `runtime.rs` wiring**
  - Ensure `WindowSnapshot`, `MouseClick`, `ManualSwitch`, and `TogglePause` all call `gate.clear_enter_claim()`, `gate.reset_enter_guard_suppression()`, and `gate.bump_token_seq()`.
  - Keep `VirtualLock` / `VirtualUnlock` and `Zeroize` lifecycle intact on `shutdown()`.

- [ ] **Step 4: Run tests and release build**
  - Run: `cargo test -p platform-win -p app-tray --release; cargo build --release -p app-tray`
  - Expected: All PASS, 0 warnings, `target/release/akl-tray.exe` compiles cleanly with zero `include_bytes!` of external data/models.

- [ ] **Step 5: Commit**
  - `git add crates/platform-win/src/inject.rs crates/app-tray/src/{paths,runtime}.rs`
  - `git commit -m "feat(app-tray,platform-win): wire Phase 2 neural LMs, KeyClaims Enter Guard, and early switch into runtime"`

---

### Task 10: Regression & Scenario Promotion (`BUG-005`, `SCEN-P2-*`), `sim.rs` + `akl eval`/`bench` Gates & Living Docs

**Files:**
- Modify: `crates/engine/src/sim.rs`
- Modify: `crates/engine/tests/user_regressions.rs`
- Modify: `crates/akl-cli/src/main.rs`
- Modify: `data/user_bug_regressions.json`, `data/typing_scenarios.json`
- Modify: `docs/architecture.md`, `docs/product.md`, `docs/operations.md`, `docs/index.md`

**Interfaces:**
- Consumes: complete Phase 2 `Detector` (`PrefixTrie` + `CharGruModel` + `ContextGruModel` + subtokens), `Phase1Engine` (`DeferBuffer` + `LayoutBackState` + `EarlySwitchTracker` + `EnterGuardEvaluator`), and external `data/{en,fa}.fst`, `data/{en_tech,fa_modern}_supplement.tsv`, `data/{char_gru,ctx_gru}.aklm`.
- Produces:
  - Extended `SimResult` (`crates/engine/src/sim.rs`): adds `pub enter_guard_holds: usize`, `pub back_corrections: usize`, `pub early_switches: usize`, `pub reeval_reverts: usize`; simulates `KeyClaims` pre-arming, `EnterMode::ChatGuard` vs `EnterMode::DocumentNewline`, `AutoReplaceWithNewline`, `SwitchLayoutOnly`, and `"web_chat"` profile!
  - Updated `data/user_bug_regressions.json`: **`BUG-005`** promoted `"planned_phase_2"` → `"fixed"` (`0` planned remaining).
  - Updated `data/typing_scenarios.json`: **`SCEN-P2-001`..`SCEN-P2-004`** promoted `"planned_phase_2"` → `"active"` (`0` planned remaining), plus new active Phase 2 scenarios **`SCEN-P2-005`..`SCEN-P2-014`**:
    - `SCEN-P2-005`: NotepadWin11 `Enter` (`]x,vd\n` → `چطوری\n`, `0` extra keys)
    - `SCEN-P2-006`: Chat standalone English greetings (`hi\n`, `is\n`, `do\n`, `id\n` pass through untouched, `0` holds, `0` AutoFix)
    - `SCEN-P2-007`: Chat `Enter Guard` withholds `sghl\n` without sending (`enter_guard_holds == 1`, `'\n'` NOT emitted!)
    - `SCEN-P2-008`: Bilingual hyphen subtokens (`API-;gdn docker-sv,ds thdg-config ` → `API-کلید docker-سرویس فایل-config `, `0` extra keys)
    - `SCEN-P2-009`: `NumberFix` (`123sghl sghl2026 ` → `123سلام سلام2026 `, `0` extra keys, ASCII digits untouched)
    - `SCEN-P2-010`: Dot-joined prose (`sghl.o,fd ` → `سلام.خوبی `, `0` extra keys)
    - `SCEN-P2-011`: Multi-part Persian hashtag (`#mv,Ci-hdk ` → `#پروژه-این `, `0` extra keys)
    - `SCEN-P2-012`: Extended Finglish chat (`salam chetori khoobi? farda miram khune mamnoon azat ` stays 100% untouched, `max_auto_fixes: 0`)
    - `SCEN-P2-013`: Symmetric `layout_back` Backspace restore (`sghl docker\x08s ` edits `docker` cleanly in EN!)
    - `SCEN-P2-014`: Ambiguous collisions inside English prose (`of course an apple is fun ` stays 100% untouched, `max_auto_fixes: 0`)
  - Extended `akl-cli`:
    - Optional `--char-gru` (defaults to `data/char_gru.aklm` if present) and `--ctx-gru` (defaults to `data/ctx_gru.aklm` if present) on `test`, `eval`, `bench`.
    - `akl eval` prints collision recall metrics alongside `Golden`, `Zero-FP`, `User-Regressions`, `Scenarios`, and `Extra-Keys: 0`.
    - `akl bench` runs BOTH fast single-word `Detector` (`avg ≤ 6.5 µs`, `p99 ≤ 20 µs`) AND Phase 2 neural Stage 3+4 benchmark (`avg < 1_000 µs` AND `p99 < 1_000 µs`!).

- [ ] **Step 1: Promote `BUG-005` & `SCEN-P2-001`..`004`, add `SCEN-P2-005`..`014`, and tighten assertions in `crates/engine/tests/user_regressions.rs`**
  - Update `user_regressions.rs` to assert `planned_count == 0` in both archives, load optional external `.aklm` models, assert optional `expected_enter_guard_holds` on chat-guard scenarios, and switch `test_friction_meter_counts_tab_helper_key_as_extra_key` to `"electron"` profile (where `allow_multiword_back_correct = false` still exercises Tier 3 `OfferTab` friction counting!).

- [ ] **Step 2: Run tests to verify `sim.rs` / `akl-cli` gaps fail before wiring**
  - Run: `cargo test -p engine --test user_regressions`
  - Expected: FAIL until `sim.rs` simulates `Enter Guard` and `SwitchLayoutOnly`.

- [ ] **Step 3: Implement `sim.rs` Phase 2 simulation and `akl-cli` Phase 2 flags/metrics/bench gate**

- [ ] **Step 4: Run complete automated Phase 2 verification gate**
  - Run:
    ```powershell
    cargo test --workspace --release
    python -m unittest model/test_pipeline.py -v
    cargo run --release -p akl-cli -- eval
    cargo run --release -p akl-cli -- bench --iters 200000
    cargo build --release -p app-tray
    ```
  - Expected: All Rust + Python tests PASS, `0` warnings, `Golden: 64/64+`, `Zero-FP: 101/101+`, `User-Regressions: 12/12 fixed (0 planned)`, `Scenarios: 71/71 active (0 planned)`, `Extra-Keys: 0`, `KeyGate::evaluate` `avg` & `p99 ≤ 6.5 µs`, Stage 3+4 worker inference `avg` & `p99 < 1 ms`.

- [ ] **Step 5: Update living docs & commit**
  - Update `docs/architecture.md` (Phase 2 status & measured metrics), `docs/product.md` (implemented Phase 2 capabilities), `docs/operations.md` (external `char_gru.aklm`/`ctx_gru.aklm` paths, `Enter Guard` rules, and Phase 2 live QA checklist), and `docs/index.md` (mark Phase 2 plan `completed` once implemented).
  - `git add crates/engine/src/sim.rs crates/engine/tests/user_regressions.rs crates/akl-cli/src/main.rs data/user_bug_regressions.json data/typing_scenarios.json docs/`
  - `git commit -m "feat(engine,cli,docs): complete Phase 2 verification gate, promote BUG-005 & SCEN-P2-*, and update docs"`

---

## Verification & QA Checklist

### 1. Automated Verification Commands (PowerShell, Release Profile)

```powershell
# Full Rust workspace unit + integration + regression tests (including KeyGate <= 6.5 us & worker < 1 ms)
cargo test --workspace --release

# Python training, ZWNJ vocab, and binary CRC32 format tests
python -m unittest model/test_pipeline.py -v

# Offline North-Star evaluation (Golden, Zero-FP, User-Regressions, Scenarios, Collision Recall, Extra-Keys)
cargo run --release -p akl-cli -- eval

# Latency gate: fast Detector (avg <= 6.5 us, p99 <= 20 us) + Stage 3+4 neural worker (< 1 ms)
cargo run --release -p akl-cli -- bench --iters 200000

# Release binary build check
cargo build --release -p app-tray

# Static guardrail audit: zero include_bytes! of external CC BY-SA 4.0 data/models, zero is_lowercase() in layout_back
Select-String -Path crates\**\*.rs -Pattern 'include_bytes!'
Select-String -Path crates\engine\src\layout_back.rs -Pattern 'is_lowercase'
```

### 2. Live Windows QA Checklist (Phase 2 Additions)

- [ ] **Telegram Desktop & WhatsApp Desktop (`EnterMode::ChatGuard`):**
  - Type `sghl` + `Enter`: verify `Enter` is withheld (message NOT sent), `Tab` popup appears; pressing `Tab` converts to `سلام` while staying unsent; pressing `Enter` a 2nd time sends cleanly.
  - Type standalone `hi` + `Enter`, `is` + `Enter`, `do` + `Enter`, `id` + `Enter` (no prior Persian context): verify `Enter` sends immediately with zero interruption.
  - Type `sghl ` then `of` + `Enter` (prior FA context): verify `Enter Guard` withholds `Enter` and offers `خب`.
  - Verify `Shift+Enter` always inserts a newline untouched.
- [ ] **Web Chats in Chrome / Edge / Firefox (`Telegram Web`, `WhatsApp Web`, `Slack Web`, `Discord Web`):**
  - Verify `SetWinEventHook` (`EVENT_OBJECT_NAMECHANGE`) activates `EnterMode::ChatGuard` strictly in RAM (confirm zero window titles appear in `%TEMP%\akl-diag.log` with `--diag`).
  - Press `Ctrl+L` (address bar), `Ctrl+F` (find), or `Ctrl+K` (quick switcher), type a query, press `Enter`: verify `Enter Guard` is suppressed and never intercepts browser navigation/search.
- [ ] **Google Docs (`BUG-005`) & Windows 11 Notepad (`EnterMode::DocumentNewline`):**
  - Type `sghl` + `Enter`: verify atomic conversion to `سلام\n` with `0` extra keys and no stray characters.
- [ ] **Back-Correction & Undo (`Standard` / `Chat` vs `Electron`):**
  - Type `of sghl ` → `خب سلام ` and `lk hlv,c ldhl ` → `من امروز میام ` (`0` extra keys); press `Shift+Backspace` and verify atomic Undo.
  - Type `of ` then press plain `Backspace` (or arrow key, or wait `> 5 s`): verify `DeferBuffer` clears cleanly.
  - In Obsidian / Antigravity (`Electron`), verify multi-word risky jumps degrade cleanly to `OfferTab` rather than corrupting BiDi cursor positions.
- [ ] **Symmetric `layout_back` & Mid-Word Early Switch (`re-eval origin`):**
  - Type `سلام docker ` then immediately press `Backspace`: verify layout switches back to `EN` so editing `docker` stays Latin.
  - Type unmistakable 4+ char wrong-layout Persian prefix in Notepad/Chat: verify early switch + seamless continuation; test a rare English/URL token and verify `re-eval origin` restores original text & HKL on `Space`.
- [ ] **Terminals / IDEs / Password Fields:**
  - In `wt.exe`, VS Code (`xterm-helper-textarea`), and `<input type="password">`: verify `EnterMode::PassThrough`, `EarlyDecision::Blocked`, zero back-correction, and `pwhint` zero-keystroke safety remain 100% intact.

---

## Phase 2 Exit Criteria

Phase 2 is complete ONLY when **every** criterion below is verified with fresh command output:

1. **North-Star Metric #1 — Zero Errors & Zero Regressions:**
   - `Golden: 64/64+` (100%), `Zero-FP: 101/101+` (100%, `0%` FP on `zero_fp_corpus.json`), `User-Regressions: 12/12 fixed (0 planned)` (including `BUG-005`), `Scenarios: 71/71 active (0 planned)` (including `SCEN-P2-001`–`SCEN-P2-014`).
   - Measurable collision disambiguation recall jump on real `EN × FA` collisions (`of`/`خب`, `an`/`شد`, `lk`/`من`, `v,`/`رو`) while holding `Zero-FP` at `0%`.
2. **North-Star Metric #2 — Zero Extra Friction Keys:**
   - `Extra-Keys: 0` across all zero-friction regression & scenario cases (`extra_keys_used <= max_extra_keys`).
3. **Strict Latency Budgets (`--release`):**
   - Hook `KeyGate::evaluate` (with `KeyClaims` + `token_seq` + `Ctrl+L/F/K`): **`avg ≤ 6.5 µs` AND `p99 ≤ 6.5 µs`** (`200,000` iters).
   - Worker Stage 3 + Stage 4 combined (`PrefixTrie` + `CharGRU-LM` + `ContextGRU-LM` + `ContextTracker` + subtokens): **`avg < 1 ms` AND `p99 < 1 ms`**.
4. **License, Clean-Room & Privacy Integrity:**
   - `data/model_manifest.json` & `data/LICENSE-DATA.md` audited and complete with SHA-256 hashes; **zero `include_bytes!`** of `CC BY-SA 4.0` files (`en.fst`, `fa.fst`, `char_gru.aklm`, `ctx_gru.aklm`) in `MIT OR Apache-2.0` Rust crates; zero code/constants copied from `GPL-3.0` repos; zero network calls; zero raw keystroke/title logging; graceful startup when `.aklm` files are absent.
5. **All Automated Suites Green:**
   - `cargo test --workspace --release` passes with `0` failures and `0` compiler warnings; `python -m unittest model/test_pipeline.py -v` passes; `target/release/akl-tray.exe` builds cleanly.

---

## Self-Review Checklist

1. **Spec coverage:** Every Phase 2 deliverable in `docs/architecture.md`, `docs/product.md`, `ADR-001`–`ADR-009`, and `docs/oss-research.md` maps directly to a task: mandatory license audit (Task 1), CSR `PrefixTrie` with `(count, max_zipf)` (Task 2), 3-class `CharGRU-LM` (`EN`/`FA`/`Finglish`) (Task 3), `ContextGRU-LM` (`GruScratch`, 8-wide `dot_f32`, `PrefixCache`, `score_candidate_deconfounded`) + `ContextTracker` (`i16` momentum, `Sandwich`/`DualRatio`, `name_reading`) (Task 4), post-shield `. - @ #` / `API-کلید` / `NumberFix` subtokens (Task 5), `DeferBuffer` (`2 words / 24 chars`, `5 s` TTL) + symmetric `layout_back` (Task 6), mid-word early switch (`Early::NotYet`, `note_unconfirmed_switch`, `dirty_late_stroke_plan`, `re-eval origin`) (Task 7), `Enter Guard` + lock-free `KeyClaims` (`token_seq`, `10 s` TTL) + in-RAM web-chat `SetWinEventHook` + `Ctrl+L/F/K` suppression (Task 8), `app-tray` runtime wiring (Task 9), and `BUG-005`/`SCEN-P2-*` promotion + `akl eval`/`bench` + living docs (Task 10).
2. **Type & boundary consistency:** All cross-task types (`EnterMode`, `EnterVerdict`, `EarlyDecision`, `CharClassScores`, `Phase2Options`, `PrefixStats`, `PrefixTrie`, `CharGruModel`, `CharGruScratch`, `ContextGruModel`, `GruScratch`, `PrefixCache`, `ContextTracker`, `SubtokenDecision`, `DeferBuffer`, `LayoutBackState`, `EarlySwitchTracker`, `PreparedEnterAction`, `KeyClaims`, `RawHookEvent::token_seq`, `GateDecision::ConsumeEnterGuard`, `HookControlEvent::EnterGuarded`, `EngineAction::SwitchLayoutOnly`, `EngineAction::AutoReplaceWithNewline`) align identically from producer to consumer across Tasks 1–10.
3. **Review Focus pinned:** All 5 high-risk failure modes (Enter Guard race & `Ctrl+L/F/K`, back-correction span/invalidation/Electron BiDi/atomic Undo, mid-word early switch + late-stroke + `re-eval origin`, ZWNJ preservation + Finglish momentum + external `.aklm` license separation, and subtoken Zero-FP + `layout_back` Backspace restore) have explicit failing tests pinned to their owning tasks.
