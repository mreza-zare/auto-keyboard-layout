# Phase 1: Windows 7★ Core, Safety Guards & Tray App Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver the shippable Windows 10 (`1607+`) / 11 **7★** core of `auto-keyboard-layout`: a permissive `MIT` tech-term supplement closing verified `en_50k.txt` omissions (`api`, `github`, `sdk`, `cfg`, `svg`, `cdn`, `npm`, `vm`, etc.), reverse `FA → EN` conversion for manual selection fixes, an OS-independent `engine` crate (`WordBuffer` fixed-size backing, true 8-word LIFO `UndoStack` with `original_hkl` + `tail_since_entry`, `TabOffer`, quirk profiles, `Phase1Config`/`HotkeyConfig`), `platform-win` (`WH_KEYBOARD_LL` + `WH_MOUSE_LL` button-down + `SetWinEventHook` message-loop thread with `EVENT_OBJECT_FOCUS`, lock-free `KeyGate` `≤ 6.5 µs` with bounded hold-and-replay, fail-closed STA `UIA IsPassword` + separate `is_terminal_element`, registry `Layout Id` dual Persian layout discovery + `ToUnicodeEx(..., 0x4)`, hardened `EM_REPLACESEL`/`SendInput` with Win11 Notepad `RichEditD2DPT` profile, safe `ClipboardSnapshot`), minimal `app-tray` (`akl-tray.exe` Per-Monitor v2 DPI, RTL `Tab` popup, zero-keystroke `pwhint`, `TaskbarCreated`), and `docs/operations.md`.

**Architecture:** Clean 3-layer separation: (1) pure Rust crates (`core-types`, `layout`, `guards`, `detect`, `engine`) hold all OS-independent mapping, detection, `SeedTracker`, and state machines; (2) `platform-win` isolates Win32 hooks (`WH_KEYBOARD_LL` + `WH_MOUSE_LL`), `SetWinEventHook` message-loop thread, dedicated STA COM/UIA worker, `OsKeymapCache` (`ToUnicodeEx(..., 0x4)`), hardened injector with bounded hold-and-replay (`REPLAYED_KEY_TAG`), `ClipboardSnapshot`, and `CaretProbe`; and (3) `app-tray` runs the single-instance tray message loop, non-activating `Tab` popup, and `pwhint` overlay. External `CC BY-SA 4.0` `.fst` files and separate `MIT` data (`en_tech_supplement.tsv`, `bip39_en.txt`) live outside the binary under `<exe_dir>/data/`.

**Tech Stack:** Rust `1.101+` (edition `2024`), `windows = "0.101.0"` (explicit minimal Win32/COM features), `crossbeam-channel = "0.5.17"`, `unicode-segmentation = "1.14.0"`, existing workspace deps (`serde`, `serde_json`, `zeroize`, `fst`, `clap`, `unicode-normalization`).

**Spec:** [docs/architecture.md](../../architecture.md) (plus [docs/product.md](../../product.md), [docs/decisions.md](../../decisions.md) `ADR-001`–`ADR-009`, and [docs/oss-research.md](../../oss-research.md)).

*(Scope boundary: **Phase 1 excludes** `CharGRU-LM`, `ContextGRU-LM`, `back-correction` (Tier 2), `Enter Guard`, `Auto-Return`, `EWMA` calibration, `CapsKey`, `retyped` auto-learning, and `settings-ui`. Exact `EN × FA` collisions stay `PassThrough` and non-collision 2-char words stay `OfferTab` until Phase 2. Phase 1 keeps `AppConfig::default().entropy_threshold_bits == 3.5` paired with `len * H >= 44.0` from Phase 0; Task 8 aligns the stale `3.8` prose in `docs/architecture.md`.)*

## Global Constraints

- **Code & data license boundary:** Source code, `data/en_tech_supplement.tsv`, and `data/bip39_en.txt` (`bitcoin/bips` BIP-0039 `english.txt`, MIT, SHA-256 `2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda`) are **`MIT OR Apache-2.0` / `MIT`**. `FrequencyWords`-derived files (`en_freq.tsv`, `fa_freq.tsv`, `en.fst`, `fa.fst`, `collisions_*.tsv`) remain separate external **`CC BY-SA 4.0`** files — **never `include_bytes!`** them. Replace truncated `LICENSE-APACHE` with full Apache License 2.0 text. Zero code, constants, or tables copied from `GPL-3.0` repos (`keyswitch`, `FluentSwitcher`, `SimpleSwitcher`, `AURA`).
- **OS floor & DPI:** Windows 10 **`1607+`** / Windows 11 (`ToUnicodeEx(..., dwFlags = 0x4, hkl)`). Enable **Per-Monitor v2 DPI awareness** (`DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`) at `app-tray` startup.
- **Hook-thread latency & panic safety:** `WH_KEYBOARD_LL` and `WH_MOUSE_LL` callbacks are **panic-free** (Rust edition 2024 aborts on unwind across `extern "system"` — zero `unwrap()`/unchecked indexing!), **zero heap allocations, zero `Mutex`, zero COM/UIA, zero `GetWindowTextW`, zero `GetAsyncKeyState`, zero file I/O**. Read `Atomic*` flags + `GetTickCount64()` (monotonic, wrap-free) + `try_send`. `KeyGate::evaluate` budget: **avg and `p99 ≤ 6.5 µs`**. Both `IgnoreOwn` and `PassThrough` **always call `CallNextHookEx`**; only `Consume*` / `HoldForReplay` return `1`.
- **Privacy & memory safety:** Zero network calls, zero telemetry, zero raw keystroke logging (even in errors/debug output!). `Zeroize`/`ZeroizeOnDrop` on `DecodedPair`, `WordBuffer` fixed `[KeyEvent; 64]`, `UndoStack` entries (incl. `tail_since_entry`), `TabOffer`, `SeedTracker` stack `[u8; 8]`, `lookup_en_any_case` buffers, and clipboard `Vec<u16>`. `VirtualLock` only on fixed-size non-growable buffers (never a growable `Vec`!).
- **Fail-closed password & secret safety:** `UIA IsPassword` flag **only** (never read field text). Invalidate on `EVENT_SYSTEM_FOREGROUND`, **`EVENT_OBJECT_FOCUS`**, `Tab`, mouse button-down, and `Enter` — **and always dispatch a UIA re-check request** so `Pending` never wedges! Treat `Pending` and `Password` as protected. `is_terminal_element` stays a separate `AtomicBool` (never triggers `pwhint`!). `pwhint` shows `FA · CAPS` / `EN · CAPS` **without reading or buffering any keystroke**. `SeedTracker` guards auto-persistence for `60 s` (does **not** silently disable `AutoFix` for a full minute after normal English prose; active `AutoFix` suppression resets on `Enter`, focus change, or non-BIP-39 word!).
- **Injection & hold-and-replay safety:** Split `utf16_len` (for `EM_SETSEL`) from `vk_back_count` (per-char, non-BMP surrogate pairs = `1`, `ZWNJ` = `1`) + explicit `trailing_space: bool`. Track `is_injecting: AtomicBool` + `typed_seq: AtomicU64`: abort before deleting if `typed_seq` moved; during `is_injecting`, hold incoming real keys in a wait-free bounded channel (`cap = 32`, max `120 ms` watchdog fail-open) and replay via `SendInput` with `REPLAYED_KEY_TAG` after injection finishes. **Never** use RTL `Shift+Left`. **Never** use blocking `SendMessage` (`SendMessageTimeoutW` + `SMTO_ABORTIFHUNG = 150 ms`). Release modifiers using `OWN_KEY_TAG` `VK_MENU_MASK = 0xE8` down+up; set `KEYEVENTF_EXTENDEDKEY` on right/Win mods & `VK_DELETE`; verify `SendInput` return count; Win11 Notepad (`RichEditD2DPT`): `DELETE_GAP = 40 ms` + paced single-unit `KEYEVENTF_UNICODE` (keeping surrogate pairs intact); Chromium: separate `SendInput` call per `rr→r` split chunk with brief wait.
- **Dual Persian layouts & ZWNJ:** Match `HKL` to registry `Layout Id` (`REG_SZ`, e.g. `"0005"` vs `(hkl >> 16) & 0x0FFF`) — never format raw `hkl >> 16` as KLID! Support `Standard` (`ISIRI 9147`, `00050429`, `Shift+Space` = `ZWNJ`, `m` = `پ`, `\` = `\`) and `Legacy` (`00000429`, `Ctrl+Shift+2` = `ZWNJ`, `\` = `پ`, `m` = `ئ`) plus MSKLC custom `LANGID == 0x0429`. Never split on `, ; ' [ ]` or unshifted `\`. Keep `convert_digits: false` default.
- **Undo, hotkeys & `Tab` safety:** Track `ctrl`/`shift`/`alt`/`win`/`alt_gr` directly inside `KeyGate` and handle **`WM_SYSKEYDOWN` / `WM_SYSKEYUP`**. Default hotkeys (configurable via `HotkeyConfig`): `Shift+Backspace` (8-word LIFO Undo with `original_hkl` + `tail_since_entry`), `Ctrl+Shift+Space` and `Pause` (manual selection conversion via clipboard, or last-word fallback if selection empty; handle `E1 1D 45` / `VK_PAUSE = 0x13` & `VK_CANCEL = 0x03`), `Ctrl+Alt+P` (pause/resume, ignoring `AltGr`). `Tab` uses `tab_offer_expires_ms: AtomicU64` with `compare_exchange` to `0` + `consumed_tab_down: AtomicBool`, strictly bypassing `Alt+Tab`/`Ctrl+Tab`/`Shift+Tab` and `!app_allows_tab_popup`.
- **Grace windows & constants:** `SHORTCUT_SWITCH_WINDOW_MS = 700`, `PENDING_LAYOUT_GRACE_MS = 500`, `CORRECTION_GRACE_MS = 1000`, `Tab` popup `TTL = 3500 ms`, `TIMER_LATE_CLIP = 600 ms`, `SMTO_ABORTIFHUNG = 150 ms`, `NOTEPAD_DELETE_GAP_MS = 40`, `HOLD_REPLAY_MAX_MS = 120`, `ALTGR_FAKE_LCTRL_SCAN = 541` (`0x21D`), gamepad VKs `0x07`, `0x88..=0x8F`, `0xC3..=0xDA`, `foreignBurst`: `≥ 2` injected keys (`LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED`) in `≤ 15 ms` → poison buffer + suppress `500 ms`.

## Review Focus

1. **Key interleaving during `40 ms` Win11 Notepad (`RichEditD2DPT`) gap & emoji/ZWNJ backspace counts:** Typing `sghl o,f` fast must yield `سلام خوب` via hold-and-replay (`REPLAYED_KEY_TAG`) without eating `o,f`; `"😀"` must send `1` `VK_BACK` (not `2`!) while `EM_SETSEL` uses `2` UTF-16 units; `"می‌خوام"` sends `7` `VK_BACK`s. *Pinned in Tasks 2, 6, & 7.*
2. **Non-`Edit` password fields, `Tab`/click/`Enter` invalidation without wedge, and `xterm-helper-textarea`:** Clicking or `Tab`bing into `<input type="password">` inside Chrome/Edge/Electron must fire `EVENT_OBJECT_FOCUS`/mouse invalidation + request UIA re-check so `Pending` fails closed *and* resolves promptly; VS Code terminal sets `is_terminal_element` (no `Tab` popup, no `pwhint`!). *Pinned in Tasks 4 & 7.*
3. **Reverse `FA → EN` manual conversion, `ClipboardSnapshot` order, & rich-format preservation:** Selecting `"سلام"` + `Ctrl+Shift+Space` must release `Shift` before `Ctrl+C`, tolerate auto-synthesized `CF_TEXT`/`CF_OEMTEXT`/`CF_LOCALE`, reject pre-existing rich formats (`NotPlainText`) without wiping clipboard, check `IsEditorLineCopy` on the *newly copied* clipboard, fall back to the last `WordBuffer` word on empty selection, refuse password fields, and wait for async paste settle before restoring (`MarkPrivate` + zeroized `Vec<u16>`). *Pinned in Tasks 2 & 6.*
4. **Consecutive `Shift+Backspace` Undo across `Standard` & `Legacy`, `Alt+Tab` safety, & `AltGr`:** Two consecutive `Shift+Backspace` presses must accurately revert word #2 then word #1 using `tail_since_entry` and `original_hkl`; `Alt+Tab`/`Ctrl+Tab`/`Shift+Tab` must never be swallowed by a live `TabOffer`; `scan_code == 541` must not break words or masquerade as `Ctrl`. *Pinned in Tasks 2, 5, & 7.*
5. **Dual-installed `HKL` discovery, `en.fst` precedence, & `sdk`/`cfg`/`svg`/`cdn`/`npm`/`vm` safety:** Registry `Layout Id` (`"0005"`) matches substituted `ISIRI 9147` `HKL`s; `en_tech_supplement.tsv` only holds verified missing words at conservative Zipf `3000..=3800` (`en.fst` wins on hit); `sdk`/`cfg`/`svg`/`cdn`/`vm` never `AutoFix` to Persian nonsense and `API`/`GitHub` recover `FA→EN`. *Pinned in Tasks 1, 5, & 8.*

---

## File Structure

```text
auto-keyboard-layout/
├── Cargo.toml                              # Add members: engine, platform-win, app-tray; pin windows="0.101.0", crossbeam-channel="0.5.17", unicode-segmentation="1.14.0"
├── LICENSE-APACHE                          # Full Apache License 2.0 text
├── THIRD_PARTY_NOTICES.md                  # Add MIT notices for BIP-39 english.txt (SHA-256) & new crates
├── data/
│   ├── en_tech_supplement.tsv              # NEW — MIT OR Apache-2.0 verified missing dev terms (Zipf 3000..=3800)
│   ├── bip39_en.txt                        # NEW — MIT BIP-0039 english.txt (2048 words, SHA-256 verified)
│   ├── golden_cases.json                   # Add FA→EN API/GitHub recovery & Legacy/ZWNJ cases
│   └── zero_fp_corpus.json                 # Add sdk, cfg, svg, cdn, npm, vm + legacy & fa entries
├── crates/
│   ├── core-types/src/lib.rs               # Add HotkeyConfig, Phase1Config, DeleteSpan { utf16_len, vk_back_count }
│   ├── layout/src/{lib,reverse}.rs         # NEW reverse.rs — convert_fa_str_to_en(&str, PersianLayoutKind, &AppConfig) -> String
│   ├── guards/src/{lib,seed_tracker}.rs    # NEW seed_tracker.rs — stack [u8; 8] BIP-39 4-word window (no heap string retention)
│   ├── detect/src/{lib,supplement}.rs      # EnTechSupplement (en.fst.or_else) + zeroize lookup_en_any_case stack & fallback
│   ├── akl-cli/src/main.rs                 # Optional default vs strict explicit --tech-supplement, Result errors, bench --iters 0 guard
│   ├── engine/                             # NEW (OS-independent Phase 1 state machine)
│   │   ├── Cargo.toml
│   │   └── src/{lib,word_buffer,undo_stack,tab_offer,profile,session}.rs
│   ├── platform-win/                       # NEW (all Win32/COM isolated here)
│   │   ├── Cargo.toml
│   │   └── src/{lib,safety,win_event,uia,memory,keymap_win,inject,clipboard,hook,keygate,caret}.rs
│   └── app-tray/                           # NEW (`akl-tray.exe`, windows_subsystem = "windows", Per-Monitor v2 DPI)
│       ├── Cargo.toml
│       └── src/{main,tray,popup,pwhint,paths,runtime}.rs
└── docs/
    ├── index.md                            # Register docs/operations.md as current once created
    ├── architecture.md                     # Record Phase 1 metrics & align entropy_threshold_bits prose (3.5 + len*H>=44)
    └── operations.md                       # NEW — install, hotkeys, UIPI/SmartScreen/quirks, privacy, 8-app live QA matrix
```

---

### Task 1: `MIT` Tech-Term Supplement, `detect` Precedence/Zeroize, `LICENSE-APACHE` & `akl-cli` Hardening

**Files:**
- Modify: `LICENSE-APACHE` (replace with full Apache License 2.0 text)
- Create: `data/en_tech_supplement.tsv` (`MIT OR Apache-2.0`, `<lowercase_word>\t<zipf_x1000>`, strictly missing from `en.fst`)
- Create: `crates/detect/src/supplement.rs`
- Modify: `crates/detect/src/lib.rs`, `crates/akl-cli/src/main.rs`, `data/golden_cases.json`, `data/zero_fp_corpus.json`

**Interfaces:**
- Consumes: `core_types::{AppConfig, Decision, KeyEvent, Lang, PersianLayoutKind}`, `detect::Lexicon`.
- Produces:
  - `pub struct TechSupplement` (`empty() -> Self`, `load_from_tsv(path: &Path) -> io::Result<Self>`, `lookup_lower(&self, lower_word: &str) -> Option<u16>`)
  - `Lexicon::with_tech_supplement(self, supplement: TechSupplement) -> Self`
  - `Lexicon::load_with_supplement(en_fst: &Path, fa_fst: &Path, tech_tsv: Option<&Path>) -> io::Result<Self>` (`en.fst` **strictly authoritative**; supplement queried **only** when `en.fst` returns `None`)
  - `parse_lang(s: &str) -> Result<Lang, String>`, `parse_layout(s: &str) -> Result<PersianLayoutKind, String>` in `akl-cli`.

- [ ] **Step 1: Write failing tests**
  - `crates/detect/src/lib.rs`: `test_tech_supplement_recovers_api_github_prevents_fp_and_respects_en_fst_precedence` (load real `data/en_tech_supplement.tsv` with temp `en.fst`/`fa.fst` containing `docker\t2360`, `سین\t3578`, `زبل\t2997`, `سرل\t2941`, `زید\t2816`, `رپ\t3620`, NOT `api`/`github`/`sdk`/`cfg`/`svg`/`cdn`/`vm`; assert `FA→EN` `API` & `GitHub` → `AutoFix`, `EN→FA` `sdk`/`cfg`/`svg`/`cdn`/`vm` → `PassThrough(ExactCollision)`, and `docker` keeps `en.fst` score `2360` even if present in a test supplement with `3700`).
  - `crates/akl-cli/src/main.rs`: `test_parse_lang_and_layout_return_err_and_zero_iters_rejected` (`parse_lang("xx").is_err()`, `parse_layout("xx").is_err()`, explicit missing `--tech-supplement` path returns `Err`).
- [ ] **Step 2: Run `cargo test -p detect -p akl-cli`** → Expected: FAIL.
- [ ] **Step 3: Implement Task 1**
  - Replace `LICENSE-APACHE` with verbatim Apache License 2.0 text.
  - Create `data/en_tech_supplement.tsv` (`# License: MIT OR Apache-2.0` header) containing **verified missing** lowercase terms at conservative Zipf **`3000..=3800`** (no duplicates of `en.fst`!): `api`, `github`, `gitlab`, `sdk`, `cfg`, `svg`, `cdn`, `vm`, `npm`, `cli`, `sql`, `ssl`, `tls`, `jwt`, `dns`, `tcp`, `udp`, `rpc`, `url`, `ux`, `env`, `pkg`, `src`, `tmp`, `var`, `usr`, `yaml`, `toml`, `json`, `html`, `css`, `jsx`, `tsx`, `wasm`, `grpc`, `k8s`, `nginx`, `redis`, `postgres`, `vscode`, `figma`, `dotnet`, `nextjs`, `rustlang`, `chatgpt`, `openai`, `anthropic`. Do **NOT** modify `data/en.fst` or `data/en_freq.tsv`.
  - In `Lexicon::lookup_en_any_case`, zeroize both stack `buf: [u8; 64]` and heap fallback `low: String` (`zeroize::Zeroize`).
  - Add `sdk`, `cfg`, `svg`, `cdn`, `npm`, `vm` plus `legacy`/`fa` entries to `data/zero_fp_corpus.json`; add `API` & `GitHub` `FA→EN` to `data/golden_cases.json`; wire `--tech-supplement` in `akl-cli` (default `data/en_tech_supplement.tsv` optional if absent; explicit user-supplied path returns `Err` if missing), guard `bench --iters 0`.
- [ ] **Step 4: Run `cargo test --workspace --release; cargo run --release -p akl-cli -- eval; cargo run --release -p akl-cli -- bench --iters 200000`**
  - Expected: All PASS, 0 warnings, `Golden: 56/56+`, `Zero-FP: 92/92+`, `avg ≤ 6.5 µs`, `p99 ≤ 20.0 µs`.
- [ ] **Step 5: Commit** (`feat(detect,data): add MIT tech-term supplement, zeroize lookups, and harden akl-cli`).

---

### Task 2: `core-types` Config/Span Types, `layout` Reverse `FA → EN`, & `crates/engine`

**Files:**
- Modify: `Cargo.toml` (add `"crates/engine"` and `unicode-segmentation = "1.14.0"`)
- Modify: `crates/core-types/src/lib.rs`
- Create: `crates/layout/src/reverse.rs`, modify `crates/layout/src/lib.rs`
- Create: `crates/engine/Cargo.toml`, `crates/engine/src/{lib,word_buffer,undo_stack,tab_offer,profile,session}.rs`

**Interfaces:**
- Consumes: `core_types::{ActionTier, AppConfig, DecodedPair, Decision, KeyCode, KeyEvent, Lang, PersianLayoutKind}`, `layout::{decode_events, is_word_boundary_key, normalize_fa}`, `guards::{ExceptionStore, GuardContext}`, `detect::Detector`.
- Produces:
  - In `core-types`:
    - `pub struct DeleteSpan { pub utf16_len: usize, pub vk_back_count: usize }` *(computed by `DeleteSpan::of(text: &str)`: `utf16_len = text.encode_utf16().count()`, `vk_back_count = text.chars().count()` — note non-BMP emoji `"😀"` yields `utf16_len = 2, vk_back_count = 1`; `"می\u{200c}خوام"` yields `7, 7`!)*
    - `pub struct HotkeyConfig { pub undo_shift_backspace: bool, pub manual_ctrl_shift_space: bool, pub manual_pause: bool, pub pause_ctrl_alt_p: bool }`
    - `pub struct Phase1Config { pub app: AppConfig, pub hotkeys: HotkeyConfig, pub fa_layout_override: Option<PersianLayoutKind>, pub excluded_apps: Vec<String> }`
  - In `layout::reverse`:
    - `pub fn convert_fa_str_to_en(input: &str, fa_layout: PersianLayoutKind, cfg: &AppConfig) -> String` *(normalizes input first, maps `Standard` or `Legacy` Persian letters/shifted symbols + `ZWNJ` (`Shift+B` on `Standard`) back to US-QWERTY characters; respects `cfg.convert_digits` for `۰-۹`!)*
  - In `engine`:
    - `pub enum AppKind { Standard, Chat, TerminalOrIde, Spreadsheet, NotepadWin11, Chromium, Word, FileDialog, Excluded }`
    - `pub struct AppProfile { pub kind: AppKind, pub allow_auto_fix: bool, pub allow_tab_popup: bool, pub allow_auto_exception: bool, pub use_em_replace: bool, pub notepad_d2d_pacing: bool, pub split_chromium_repeats: bool, pub drop_completion: bool, pub word_prepare_layout: bool }`
    - `pub const WORD_BUFFER_CAP: usize = 64;`
    - `pub struct WordBuffer` *(**fixed-size** `Box<[KeyEvent; 64]>` + `len: usize` so `VirtualLock` locks one non-moving allocation! 4 flags: `poisoned`, `remainder_at_caret`, `settled`, `context_clean`, plus `Zeroize` on `clear`/`Drop`)*:
      - `pub fn push(&mut self, ev: KeyEvent) -> bool` *(poisons if overflow > 64)*
      - `pub fn pop_backspace(&mut self) -> bool` *(restores last completed single-space word **only** when `!last_was_auto_replaced`!)*
      - `pub fn as_raw_slice_mut(&mut self) -> &mut [KeyEvent]` *(for `VirtualLock`)*
      - `pub fn events(&self) -> &[KeyEvent]`
      - `pub fn last_word_text(&self, source_lang: Lang, fa_layout: PersianLayoutKind, cfg: &AppConfig) -> Option<String>` *(for empty-selection manual conversion fallback!)*
    - `pub struct UndoEntry { pub original_text: String, pub replaced_text: String, pub original_lang: Lang, pub applied_lang: Lang, pub original_hkl: isize, pub fa_layout: PersianLayoutKind, pub trailing_space: bool, pub tail_since_entry: String, pub applied_at_ms: u64 }` *(derives `Zeroize`, `ZeroizeOnDrop`)*
    - `pub struct UndoStack` *(max `8`, strict `LIFO`; tracks `tail_since_entry` on each live entry so consecutive `Shift+Backspace` reverts word #2 then word #1 cleanly — and clears stack if intervening untyped/non-matching edits break alignment!)*
    - `pub struct TabOffer { pub replacement: String, pub target_lang: Lang, pub span: DeleteSpan, pub trailing_space: bool, pub target_hkl: isize, pub created_at_ms: u64, pub ttl_ms: u64 }` *(default `ttl_ms = 3500`, `ZeroizeOnDrop`)*
    - `pub enum EngineAction { PassThrough, AutoReplace { span: DeleteSpan, text: String, target_lang: Lang, target_hkl: isize, trailing_space: bool }, ShowTabPopup { offer: TabOffer }, DismissTabPopup, UndoReplace { span: DeleteSpan, text: String, restore_lang: Lang, restore_hkl: isize, trailing_space: bool }, ClearState }`
    - `pub struct Phase1Engine` (`SHORTCUT_SWITCH_WINDOW_MS = 700`, `PENDING_LAYOUT_GRACE_MS = 500`, `CORRECTION_GRACE_MS = 1000`):
      - `pub fn on_key_event(&mut self, ev: KeyEvent, source_lang: Lang, source_hkl: isize, fa_hkl: isize, fa_layout: PersianLayoutKind, app: &AppProfile, ctx: &GuardContext, detector: &Detector, exceptions: &ExceptionStore, now_ms: u64) -> EngineAction`
      - `pub fn on_manual_switch(&mut self, now_ms: u64)` *(protects next word `700 ms`, clears `UndoStack` & `TabOffer`)*
      - `pub fn on_focus_or_click_or_selection(&mut self)`
      - `pub fn on_tab_accept(&mut self, now_ms: u64, app: &AppProfile) -> Option<EngineAction>`
      - `pub fn on_undo_hotkey(&mut self) -> Option<EngineAction>`
      - `pub fn convert_manual_text(&self, selected: &str, active_lang: Lang, fa_layout: PersianLayoutKind, cfg: &AppConfig) -> Option<(String, Lang)>` *(uses `decode_physical_ascii` for EN→FA or `convert_fa_str_to_en` for FA→EN!)*
      - `pub fn on_toggle_pause(&mut self) -> bool`

- [ ] **Step 1: Write failing tests**
  - `core-types`: `delete_span_splits_utf16_and_vk_back_for_emoji_and_zwnj` (`"😀"` → `(2, 1)`, `"می\u{200c}خوام"` → `(7, 7)`).
  - `layout::reverse`: `test_convert_fa_str_to_en_roundtrips_standard_legacy_and_zwnj` (`"سلام"` → `"sghl"`, `"چطوری"` → `"]x,vd"`, `Legacy "پشت"` → `"\\aj"`, `Standard "پشت"` → `"maj"`, `"می\u{200c}خوام"` → `"ldBo,hl"`).
  - `engine`: `test_word_buffer_fixed_64_flags_and_no_restore_after_autofix`, `test_undo_stack_consecutive_lifo_with_original_hkl_and_clears_on_backspace_enter_ctrl_v`, `test_tab_offer_3500ms_ttl_and_terminal_suppress`, `test_manual_switch_700ms_grace_and_correction_grace_1000ms_file_dialog`, `test_phase1_autofix_collision_2char_and_last_word_manual_fallback`.
- [ ] **Step 2: Run `cargo test -p core-types -p layout -p engine`** → Expected: FAIL.
- [ ] **Step 3: Implement `core-types` additions, `layout::reverse`, and `crates/engine`**
  - Keep `Phase1Engine` deterministic (`now_ms: u64` passed by caller).
  - `FileDialog` (`#32770`) enforces `CORRECTION_GRACE_MS = 1000` suppression after dialog appears.
  - Note: `KeyEvent` is already translated by `OsKeymapCache` before reaching `Phase1Engine` when an OS overlay differs from base tables (wired cleanly in Tasks 5 & 8).
- [ ] **Step 4: Run `cargo test -p core-types -p layout -p engine`** → Expected: PASS, 0 warnings.
- [ ] **Step 5: Commit** (`feat(engine,layout,core-types): add DeleteSpan, FA->EN reverse mapper, and Phase 1 state machine`).

---

### Task 3: Zero-Allocation `SeedTracker` (MIT BIP-0039) in `crates/guards`

**Files:**
- Create: `data/bip39_en.txt` (canonical `bitcoin/bips` `bip-0039/english.txt`, 2048 lines, verify SHA-256 `2f5eed53a4727b4bf8880d8f3f199efc90e58503646d9ff8eff3a2ed3b24dbda`)
- Create: `crates/guards/src/seed_tracker.rs`
- Modify: `crates/guards/src/lib.rs`, `THIRD_PARTY_NOTICES.md`

**Interfaces:**
- Consumes: `core_types::DecodedPair`.
- Produces:
  - `pub struct SeedTracker` (loads static 2048-word public list; stores **only** `consecutive: u8` and `persistence_veto_until_ms: u64` — **zero** user words retained!):
    - `pub fn from_wordlist_str(content: &str) -> Result<Self, String>`
    - `pub fn empty() -> Self`
    - `pub fn observe(&mut self, decoded: &DecodedPair, now_ms: u64) -> SeedStatus`
    - `pub fn is_persistence_vetoed(&self, now_ms: u64) -> bool` *(60 s latch for auto-persistence veto!)*
    - `pub fn on_sentence_or_focus_reset(&mut self)` *(clears `consecutive` streak immediately on `Enter`/focus change!)*
  - `pub struct SeedStatus { pub active_word_run: bool, pub persistence_vetoed: bool }` *(cleanly separates active-sentence protection from the `60 s` auto-persistence veto so normal English prose never disables `AutoFix` for a full minute!)*

- [ ] **Step 1: Write failing tests in `crates/guards/src/seed_tracker.rs`**
  - `test_seed_tracker_4word_run_separates_sentence_state_from_60s_persistence_veto` (`abandon`, `ability`, `able`, `about` → `active_word_run == true && persistence_vetoed == true`; then `"hello"` or `on_sentence_or_focus_reset()` clears `active_word_run` while `persistence_vetoed` remains `true` until `now_ms + 60_000`!).
  - `test_seed_tracker_checks_wrong_layout_decoded_en_with_zero_heap_alloc_for_long_words` (9+ char tokens skip lookup immediately).
- [ ] **Step 2: Run `cargo test -p guards seed_tracker`** → Expected: FAIL.
- [ ] **Step 3: Download/verify `data/bip39_en.txt` (SHA-256 `2f5eed53...dbda`, 2048 lines), add MIT attribution to `THIRD_PARTY_NOTICES.md`, implement `SeedTracker`**
  - Lowercase ASCII tokens `3..=8` bytes into a **stack `[u8; 8]`** buffer, zeroized before returning; **never** call `to_ascii_lowercase()`.
- [ ] **Step 4: Run `cargo test -p guards`** → Expected: PASS, 0 warnings.
- [ ] **Step 5: Commit** (`feat(guards): add stack-only MIT BIP-39 SeedTracker separating persistence veto`).

---

### Task 4: `crates/platform-win` — Safety, `SetWinEventHook` Thread (`EVENT_OBJECT_FOCUS`), `recentExe`, `VirtualLock` & STA UIA `IsPassword`

**Files:**
- Modify: `Cargo.toml` (add `"crates/platform-win"`, `crossbeam-channel = "0.5.17"`, `windows = "0.101.0"` with explicit minimal features)
- Create: `crates/platform-win/Cargo.toml`
- Create: `crates/platform-win/src/{lib,safety,win_event,uia,memory}.rs`

**Interfaces:**
- Consumes: `engine::{AppKind, AppProfile}`.
- Produces:
  - `pub fn strip_unread_badge(title: &str) -> &str`
  - `pub fn is_shell_or_self_exe(exe_lower: &str) -> bool` *(excludes `akl-tray.exe`, `explorer.exe`, `dwm.exe`, `shellexperiencehost.exe`, `searchhost.exe`, `startmenuexperiencehost.exe`, `lockapp.exe`, `textinputhost.exe`, `applicationframehost.exe` from `RecentExeRing`!)*
  - `pub fn classify_process_and_window(exe_lower: &str, class_name: &str, title_in_ram: &str, is_fullscreen_game: bool, extra_excluded: &[String]) -> AppProfile`
    - Expanded hard excludes: `keepass`, `keepassxc`, `1password`, `bitwarden`, `lastpass`, `dashlane`, `enpass`, `protonpass`, `mstsc`, `msrdc`, `vmware`, `virtualbox`, `anydesk`, `teamviewer`, `rustdesk`, `parsec`, `#32770` (`FileDialog`), `is_fullscreen_game` (`QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE`).
    - Terminals/IDEs/Spreadsheets (`wt.exe`, `cmd.exe`, `powershell.exe`, `pwsh.exe`, `conhost.exe`, `mintty.exe`, `alacritty.exe`, `wezterm-gui.exe`, `code.exe`, `devenv.exe`, `excel.exe`, or **`xterm-helper-textarea`**).
    - `notepad.exe` + `RichEditD2DPT` → `AppKind::NotepadWin11` (`notepad_d2d_pacing = true`, `use_em_replace = false`).
    - `chrome.exe`/`msedge.exe`/`brave.exe` → `AppKind::Chromium` (`split_chromium_repeats = true`, `drop_completion = true`).
    - `winword.exe` → `AppKind::Word` (`word_prepare_layout = true`).
  - `pub struct RecentExeRing` (cap `6`, skips `is_shell_or_self_exe` and excluded apps, deduplicated most-recent-first).
  - `pub enum PasswordFlag { Safe, Password, Pending }`
  - `pub struct FocusSafetyState` (pure lock-free atomics: `password_flag: AtomicU8`, `generation: AtomicU64`, **`is_terminal_element: AtomicBool`** separate from password flag!):
    - `pub fn is_protected(&self) -> bool` (`Pending || Password`)
    - `pub fn is_terminal_element(&self) -> bool`
    - `pub fn mark_pending_focus_change(&self) -> u64` *(bumps `generation` and returns it for immediate UIA dispatch!)*
    - `pub fn set_resolved(&self, gen: u64, flag: PasswordFlag, is_xterm: bool)` *(rejects stale `gen < current`!)*
  - `pub struct UiaWorkerHandle`:
    - `pub fn request_check(&self, hwnd: isize, gen: u64)` *(called on **every** `EVENT_SYSTEM_FOREGROUND`, `EVENT_OBJECT_FOCUS`, `Tab`, mouse button-down, and `Enter` — guaranteeing `Pending` always resolves and never wedges! Bounded channel + timeout fallback.)*
    - `pub fn query_focus_bounds(&self, hwnd: isize) -> Option<(i32, i32, i32, i32)>` *(for `pwhint` fallback when caret rect is unavailable!)*
    - `Drop` stops thread cleanly with bounded join.
  - `pub struct WinEventGuard` *(owns its **own dedicated message-loop thread** calling `SetWinEventHook` for `EVENT_SYSTEM_FOREGROUND`, **`EVENT_OBJECT_FOCUS`**, and `EVENT_OBJECT_NAMECHANGE` filtered strictly to `hwnd == fg_hwnd`; skips duplicate `AppProfile` notifications; calls `UnhookWinEvent` on that exact same thread before exiting on `Drop`!)*
  - `pub fn try_virtual_lock_fixed<T>(buf: &mut [T]) -> bool` / `virtual_unlock_fixed<T>(buf: &mut [T])` *(documented safe only for dedicated fixed-size non-moving allocations like `WordBuffer`'s `Box<[KeyEvent; 64]>` or `VirtualAlloc` pages)*.

- [ ] **Step 1: Write failing unit tests in `safety.rs`**
  - `test_strip_unread_badge_and_recent_exe_filters_shell_and_self`
  - `test_classify_process_and_window_profiles_notepad_chrome_xterm_rdp_pm_and_file_dialog`
  - `test_focus_safety_state_fails_closed_rejects_stale_gen_and_separates_terminal_flag`
- [ ] **Step 2: Run `cargo test -p platform-win --lib`** → Expected: FAIL.
- [ ] **Step 3: Implement `safety.rs`, `win_event.rs`, `uia.rs`, `memory.rs`**
  - Use `windows = "0.101.0"` wrapped cleanly (`HWND`/`HKL` converted explicitly at module edges via `hwnd.0 as isize`, `BOOL::as_bool()`).
  - Never read UIA `ValuePattern` or `TextPattern` text — **only** `UIA_IsPasswordPropertyId`, `UIA_ClassNamePropertyId` (checking `xterm-helper-textarea`), and `BoundingRectangle` (for `pwhint`).
- [ ] **Step 4: Run `cargo test -p platform-win --lib`** → Expected: PASS, 0 warnings.
- [ ] **Step 5: Commit** (`feat(platform-win): add fail-closed UIA worker, WinEvent thread, quirk classifier, and fixed VirtualLock`).

---

### Task 5: `crates/platform-win` — Registry `Layout Id` Persian Discovery, `ToUnicodeEx(..., 0x4)` & `request_hkl`

**Files:**
- Create: `crates/platform-win/src/keymap_win.rs`
- Modify: `crates/platform-win/src/lib.rs`

**Interfaces:**
- Consumes: `core_types::{KeyCode, KeyEvent, Lang, PersianLayoutKind}`.
- Produces:
  - `pub struct InstalledPersianLayout { pub hkl: isize, pub klid: String, pub kind: PersianLayoutKind }`
  - `pub fn match_hkl_to_layout_id(hkl: isize, layout_id_hex: &str, klid: &str) -> bool` *(matches substituted Win10/11 high word `(hkl >> 16) & 0x0FFF` against registry `Layout Id` `REG_SZ`, e.g. `"0005"` for `ISIRI 9147`, OR base `LANGID == 0x0429`!)*
  - `pub fn detect_installed_persian_layouts() -> Vec<InstalledPersianLayout>` *(reads `GetKeyboardLayoutList` + enumerates `HKLM\SYSTEM\CurrentControlSet\Control\Keyboard Layouts` matching `Layout Id` / `00000429` / `00050429` / custom MSKLC `xxxx0429`)*
  - `pub fn resolve_target_hwnd() -> (isize, isize)` *(`(hwnd_focus_or_fg, hwnd_fg)` via `GetGUIThreadInfo` with Electron null-focus fallback)*
  - `pub fn active_lang_and_fa_layout(hwnd: isize, installed: &[InstalledPersianLayout], last_fa_hkl: isize) -> (Lang, Option<InstalledPersianLayout>)` *(preserves user's chosen `Standard` or `Legacy` HKL across EN switches!)*
  - `pub struct OsKeymapCache`:
    - `pub fn translate(&mut self, hkl: isize, vk: u32, scan: u32, shift: bool, caps: bool, ctrl: bool, alt_gr: bool) -> Option<String>` *(passes `MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC, hkl)` fallback when `scan == 0`, sets `VK_CAPITAL` low bit `0x01`, handles `n > 1` multi-char outputs and `ret == -1` dead keys safely with `dwFlags = 0x4`!)*
    - `pub fn raw_to_key_event(&mut self, vk: u32, scan: u32, shift: bool, caps: bool, ctrl: bool, alt: bool, alt_gr: bool, timestamp_ms: u64, fa_layout: PersianLayoutKind) -> Option<KeyEvent>` *(single authoritative bridge from Win32 raw keys to `core_types::KeyEvent`, mapping `VK_OEM_102`, `Ctrl+Shift+2` `Legacy` ZWNJ, and `Shift+Space` `Standard` ZWNJ cleanly!)*
  - `pub fn request_hkl(hwnd_focus: isize, hwnd_fg: isize, hkl: isize) -> Result<(), u32>` *(deduplicates `[hwnd_focus, hwnd_fg, GA_ROOT]`, posts `WM_INPUTLANGCHANGEREQUEST` via `PostMessageW`, surfaces UIPI error code without blocking)*

- [ ] **Step 1: Write failing unit tests in `keymap_win.rs`**
  - `test_match_hkl_to_layout_id_handles_substituted_win11_isiri_handles` (e.g. `hkl = 0xF0250429`, `layout_id = "0005"` vs `0x04290429` Legacy!)
  - `test_dedup_target_hwnds_removes_duplicates_and_zeros`
  - `test_os_keymap_cache_live_driver_probe` (`#[ignore]`: probes live `0x0429` layout with `ToUnicodeEx(..., 0x4)` for `Oem102`, `AltGr`, `\`, `m`, and `Ctrl+Shift+2` — resolves Phase 0 `Declined to judge #1`!)
- [ ] **Step 2: Run `cargo test -p platform-win keymap_win`** → Expected: FAIL.
- [ ] **Step 3: Implement `keymap_win.rs`**
- [ ] **Step 4: Run `cargo test -p platform-win --lib` (plus `-- --ignored keymap_win` if Persian layout installed on host)** → Expected: PASS, 0 warnings.
- [ ] **Step 5: Commit** (`feat(platform-win): add Layout-Id Persian discovery, ToUnicodeEx 0x4 bridge, and dedup request_hkl`).

---

### Task 6: `crates/platform-win` — Hardened Injector (`Hold-and-Replay`, `RichEditD2DPT`, `rr→r`) & Safe `ClipboardSnapshot`

**Files:**
- Create: `crates/platform-win/src/{inject,clipboard}.rs`
- Modify: `crates/platform-win/src/lib.rs`

**Interfaces:**
- Consumes: `core_types::DeleteSpan`, `engine::AppProfile`, `platform_win::{keymap_win::request_hkl, safety::FocusSafetyState}`.
- Produces:
  - `pub const OWN_KEY_TAG: usize = 0x414B_4C01`, `pub const REPLAYED_KEY_TAG: usize = 0x414B_4C02`
  - `pub const VK_MENU_MASK: u16 = 0xE8`
  - `pub const NOTEPAD_DELETE_GAP_MS: u64 = 40`
  - `pub fn build_chromium_split_chunks(text: &str) -> Vec<&str>` *(each chunk sent in a **separate `SendInput` call** with a short wait!)*
  - `pub fn build_modifier_release_with_mask(held: ModifierState) -> Vec<InputItem>` *(emits `VK_MENU_MASK` down+up tagged `OWN_KEY_TAG` before releasing held `Alt`/`Ctrl`/`Shift`/`Win` so Windows never triggers `Alt+Shift` layout switch!)*
  - `pub fn build_send_input_batches(span: DeleteSpan, text: &str, trailing_space: bool, held_mods: ModifierState, app: &AppProfile) -> Vec<InputBatch>` *(uses `span.vk_back_count` for `VK_BACK`s, `KEYEVENTF_EXTENDEDKEY` on right/Win mods & `VK_DELETE`, **paced single-unit `KEYEVENTF_UNICODE` keeping surrogate pairs together** with `40 ms` gap after deletes on `notepad_d2d_pacing`, separate chunk batches on `split_chromium_repeats`, zero RTL `Shift+Left`!)*
  - `pub fn inject_replacement(hwnd_focus: isize, hwnd_fg: isize, span: DeleteSpan, text: &str, trailing_space: bool, target_hkl: isize, app: &AppProfile, typed_seq: &AtomicU64, expected_seq: u64, is_injecting: &AtomicBool, hold_rx: &crossbeam_channel::Receiver<HeldKey>) -> Result<(), InjectError>`:
    - Aborts cleanly if `typed_seq.load(Acquire) != expected_seq` **before** deleting anything.
    - Raises `is_injecting = true` (guarded by RAII drop!), runs `EM_GETSEL`/`EM_SETSEL`/`EM_REPLACESEL` (using `span.utf16_len` + `SMTO_ABORTIFHUNG = 150 ms`) OR `SendInput` with `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION` (fallback `CreateWaitableTimerW`), verifies `SendInput` count == batch len, updates `pending_self_switch` before `request_hkl`, lowers `is_injecting = false`, and **drains `hold_rx` replaying held keys tagged `REPLAYED_KEY_TAG`**!
  - `pub enum ClipboardPolicy { PlainTextOnly, HasRichFormats, Empty, EditorLineCopy }`
  - `pub fn classify_clipboard_formats(format_ids: &[u32], msdev_line_id: u32, vscode_editor_id: u32) -> ClipboardPolicy` *(**allows** auto-synthesized `CF_TEXT`, `CF_OEMTEXT`, `CF_LOCALE` alongside `CF_UNICODETEXT`! Flags `MSDEVLineSelect` / `vscode-editor-data` as `EditorLineCopy`, and rejects images/HTML/RTF/HDROP as `HasRichFormats`!)*
  - `pub fn convert_selection_via_clipboard<F>(hwnd_focus: isize, hwnd_fg: isize, safety: &FocusSafetyState, held_mods: ModifierState, fallback_last_word: Option<(&str, Lang)>, convert: F) -> Result<(), ClipboardGuardError>` *(exact safe sequence: **1.** veto if `safety.is_protected()`, **2.** retry `OpenClipboard` (5×10 ms), **3.** reject pre-existing `HasRichFormats` (`NotPlainText`), snapshot `CF_UNICODETEXT` + `seq_before`, **4.** release held modifiers with `VK_MENU_MASK`, **5.** send `Ctrl+C` (`OWN_KEY_TAG`), wait for `seq` change (up to `250 ms` pumping `QS_SENDMESSAGE`), **6.** check `EditorLineCopy` on the **newly copied** clipboard! If empty/unchanged and `fallback_last_word` present, convert last word via `inject_replacement`, **7.** write `MarkPrivate()` (`DWORD 0` payload in `GMEM_MOVEABLE`, **never `GlobalFree` after `SetClipboardData` succeeds!**) + converted `CF_UNICODETEXT`, send `Ctrl+V`, **8.** wait for async paste settle (`150 ms` + `QS_SENDMESSAGE` up to `TIMER_LATE_CLIP = 600 ms`), **9.** restore snapshot + `Zeroize` all temporary `Vec<u16>` buffers!)*

- [ ] **Step 1: Write failing unit tests in `inject.rs` & `clipboard.rs`**
  - `test_chromium_split_chunks_and_separate_batches`
  - `test_send_input_uses_vk_back_count_masks_modifiers_never_emits_shift_left_and_sets_notepad_40ms_gap` (`"😀"` emits **1** `VK_BACK`; `EM_SETSEL` uses `2` UTF-16 units)
  - `test_clipboard_policy_allows_synthesized_text_formats_and_detects_editor_line_copy_and_rich_formats`
  - `test_inject_aborts_before_delete_if_typed_seq_moved`
- [ ] **Step 2: Run `cargo test -p platform-win --lib`** → Expected: FAIL.
- [ ] **Step 3: Implement `inject.rs` and `clipboard.rs`**
- [ ] **Step 4: Run `cargo test -p platform-win --lib`** → Expected: PASS, 0 warnings.
- [ ] **Step 5: Commit** (`feat(platform-win): add hold-and-replay injector and hardened ClipboardSnapshot`).

---

### Task 7: `crates/platform-win` — Panic-Free `WH_KEYBOARD_LL` + `WH_MOUSE_LL`, Lock-Free `KeyGate` (`≤ 6.5 µs`) & `CaretProbe`

**Files:**
- Create: `crates/platform-win/src/{hook,keygate,caret}.rs`
- Modify: `crates/platform-win/src/lib.rs`

**Interfaces:**
- Consumes: `core_types::HotkeyConfig`, `platform_win::{safety::FocusSafetyState, inject::{OWN_KEY_TAG, REPLAYED_KEY_TAG}}`.
- Produces:
  - `pub const ALTGR_FAKE_LCTRL_SCAN: u32 = 541`, `pub const FOREIGN_BURST_COUNT: u8 = 2`, `pub const FOREIGN_BURST_WINDOW_MS: u64 = 15`, `pub const HOLD_REPLAY_MAX_MS: u64 = 120`
  - `pub enum GateDecision { PassThrough, IgnoreOwn, HoldForReplay, ForwardAndEnqueue(RawHookEvent), ConsumeTabAccept, ConsumeHotkey(HotkeyKind), ManualSwitchDetected }`
  - `pub enum HotkeyKind { Undo, ManualConvert, TogglePause }`
  - `pub struct KeyGate` *(tracks `ctrl`/`shift`/`alt`/`win`/`alt_gr` atomically; `tab_offer_expires_ms: AtomicU64` w/ `CAS` to `0`; `consumed_tab_down: AtomicBool`; `app_allows_tab_popup: AtomicBool`; `is_injecting: AtomicBool` + `inject_started_ms: AtomicU64`; `typed_seq: AtomicU64`; `pending_self_switch_until_ms: AtomicU64`; `foreign_suppress_until_ms: AtomicU64`)*:
    - `pub fn evaluate(&self, vk: u32, scan: u32, flags: u32, extra_info: usize, is_key_down: bool, now_ms: u64) -> GateDecision`
    - Handles **`WM_SYSKEYDOWN` / `WM_SYSKEYUP`**; checks `flags & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED)` for `foreignBurst` (suppressing `500 ms`); ignores `VK_PACKET (0xE7)`, `OWN_KEY_TAG`, `REPLAYED_KEY_TAG`, `scan == 541`, gamepad VKs; never consumes `Alt+Tab`/`Ctrl+Tab`/`Shift+Tab`; handles `Pause` (`0x13`) / `Ctrl+Break` (`0x03`) & `Ctrl+Alt+P` (ignoring `AltGr`); detects manual `Alt+Shift`/`Ctrl+Shift`/`Win+Space` (suppressing if `now_ms < pending_self_switch_until_ms`!).
  - `pub struct HookHandle` *(dedicated high-priority message-loop thread installing **both** `WH_KEYBOARD_LL` and button-down-only **`WH_MOUSE_LL`**; panic-free `extern "system"` callbacks using `GetTickCount64()`; `IgnoreOwn` and `PassThrough` **always** call `CallNextHookEx`; `Drop` posts `WM_QUIT` and unhooks both cleanly on the same thread)*.
  - `pub struct CaretRect { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32, pub dpi: u32 }`
  - `pub fn filter_caret_rect(raw: CaretRect, class_name: &str) -> Option<CaretRect>` *(rejects Telegram `≤ 2 px` bogus carets and empty/off-screen rects)*
  - `pub fn probe_caret(hwnd_focus: isize, hwnd_fg: isize, class_name: &str) -> Option<CaretRect>` *(`GetGUIThreadInfo().rcCaret` → UIA `TextPattern` / `-1 char` → MSAA w/ `SMTO_ABORTIFHUNG = 150 ms`; DPI scaled; WinUI3 `FocusInWindow` & Chromium `ComboOfItem` guards)*.

- [ ] **Step 1: Write failing tests in `keygate.rs` and `caret.rs`**
  - `test_keygate_filters_own_replayed_vk_packet_scan541_gamepad_and_foreign_burst_500ms`
  - `test_keygate_holds_keys_during_injection_and_fails_open_after_120ms`
  - `test_keygate_tab_cas_no_double_consume_and_bypasses_alt_ctrl_shift_tab`
  - `test_keygate_hotkeys_syskeydown_pause_altgr_and_manual_switch_self_suppression`
  - `test_caret_filter_rejects_telegram_2px_and_zero_rects`
  - `test_keygate_latency_budget_under_6_5_us` (200,000 iterations in `--release`: assert **`avg ≤ 6.5 µs` AND `p99 ≤ 6.5 µs`**!)
- [ ] **Step 2: Run `cargo test -p platform-win --lib`** → Expected: FAIL.
- [ ] **Step 3: Implement `keygate.rs`, `hook.rs`, `caret.rs`**
- [ ] **Step 4: Run `cargo test -p platform-win --release`** → Expected: PASS, `KeyGate` `avg`/`p99 ≤ 6.5 µs`, 0 warnings.
- [ ] **Step 5: Commit** (`feat(platform-win): add panic-free keyboard/mouse hooks, hold-and-replay KeyGate, and CaretProbe`).

---

### Task 8: `crates/app-tray` (`akl-tray.exe`), RTL `Tab` Popup, `pwhint`, `docs/operations.md` & Exit Gate

**Files:**
- Modify: `Cargo.toml` (add `"crates/app-tray"`)
- Create: `crates/app-tray/Cargo.toml`
- Create: `crates/app-tray/src/{main,tray,popup,pwhint,paths,runtime}.rs`
- Create: `docs/operations.md`
- Modify: `docs/index.md`, `docs/architecture.md`, `README.md`

**Interfaces:**
- Consumes: `core_types::Phase1Config`, `detect::{Lexicon, TechSupplement}`, `guards::{ExceptionStore, SeedTracker}`, `engine::Phase1Engine`, `platform_win::*`.
- Produces:
  - **`akl-tray.exe`** (`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`):
    - **Per-Monitor v2 DPI awareness** (`SetProcessDpiAwarenessContext`) before creating any window.
    - Single-instance `CreateMutexW(Local\AutoKeyboardLayout_SingleInstance)` checking `GetLastError() == ERROR_ALREADY_EXISTS`.
    - `paths.rs`: `<exe_dir>/data/{en.fst,fa.fst,en_tech_supplement.tsv,bip39_en.txt}`; `./data/` fallback allowed **only** under `cfg(debug_assertions)` or explicit `--dev-data` flag (prevents untrusted data loading in release download folders!). User writable files in `%APPDATA%\auto-keyboard-layout\{config.json,exceptions.json}` (auto-creates empty `[]` `exceptions.json` before `"Open Exceptions File..."`).
    - `tray.rs`: registers **`TaskbarCreated`** to restore icon after `explorer.exe` restart; handles `WM_QUERYENDSESSION` (`TRUE`) + bounded STA UIA / hook / WinEvent shutdown; menu: `Pause / Resume (Ctrl+Alt+P)`, `Layout: Auto / ISIRI 9147 / Legacy`, `Open Exceptions File...`, `Exclude Recent App` (last 6 from `RecentExeRing`), `Quit`. Graceful sleep mode if zero `0x0429` layouts installed.
    - `popup.rs`: `SW_SHOWNOACTIVATE`, `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST`, `WM_MOUSEACTIVATE => MA_NOACTIVATE`, **RTL right-edge anchoring** for `Lang::Fa`, **vertical flip-above-caret** near screen bottom, `SetTimer` for `3500 ms` TTL, hidden during fullscreen games (`SHQueryUserNotificationState`).
    - `pwhint.rs`: same non-activating styles + **`WS_EX_TRANSPARENT`**, formats `"FA · CAPS"` / `"EN · CAPS"` / `"FA"` / `"EN"` **with zero keystroke input**, immediately hides on `Pending`/`Safe`/focus loss, refreshes live on `CapsLock` or layout change, uses `UiaWorkerHandle::query_focus_bounds` fallback when `probe_caret` returns `None`.
    - `runtime.rs`: ties `crossbeam_channel` worker thread, `OsKeymapCache`, `Phase1Engine`, `SeedTracker`, `WordBuffer` fixed `VirtualLock`, `inject_replacement` (with `hold_rx` replay!), and `convert_selection_via_clipboard` (with `last_word_text` fallback!) together.

- [ ] **Step 1: Write failing unit tests in `crates/app-tray/src/{paths,popup,pwhint}.rs`**
  - `test_resolve_data_dir_restricts_cwd_fallback_to_debug_or_dev_flag`
  - `test_popup_anchor_rtl_right_edge_clamps_and_flips_above_near_bottom`
  - `test_pwhint_label_formats_without_keystroke_text`
- [ ] **Step 2: Run `cargo test -p app-tray`** → Expected: FAIL.
- [ ] **Step 3: Implement `app-tray` and `docs/operations.md`**
  - `docs/operations.md` documents: install/run, external `CC BY-SA 4.0` vs `MIT` data files, hotkeys, dual Persian layouts, UIPI/elevated apps, SmartScreen note, Notepad/Electron/VS Code quirks, exact `KeyGate::evaluate` vs full hook-callback benchmark caveat, privacy guarantees, and the **8-app live Windows QA checklist** (Win11 Notepad `RichEditD2DPT`, Chrome/Edge + password `pwhint`, Telegram Desktop fake `2px` caret, WhatsApp WinUI3, Word, Obsidian, VS Code + `xterm-helper-textarea`, Windows Terminal `wt.exe`).
- [ ] **Step 4: Run full automated suite & release build**
  - Run: `cargo test --workspace --release; python -m unittest model/test_pipeline.py -v; cargo run --release -p akl-cli -- eval; cargo run --release -p akl-cli -- bench --iters 200000; cargo build --release -p app-tray`
  - Expected: All PASS, 0 warnings, `KeyGate` `avg`/`p99 ≤ 6.5 µs`, `akl bench` `avg ≤ 6.5 µs` / `p99 ≤ 20.0 µs`, zero `include_bytes!` of `CC BY-SA 4.0` data, `target/release/akl-tray.exe` built.
- [ ] **Step 5: Update `docs/index.md`, `docs/architecture.md` (incl. aligning `entropy_threshold_bits = 3.5` + `len * H >= 44.0`), and `README.md` with measured results; commit** (`feat(app-tray): complete Phase 1 Windows 7-star tray app and operations docs`).

---

## Self-Review Checklist (Passed)

1. **Adversarial review findings resolved:** All 8 Criticals (hold-and-replay + `REPLAYED_KEY_TAG`, `DeleteSpan` UTF-16 vs `VK_BACK`, `UndoStack` `tail_since_entry` + `original_hkl`, reverse `FA→EN`, 5 `ClipboardSnapshot` fixes, `EVENT_OBJECT_FOCUS` + `WH_MOUSE_LL` + `request_check` + separate `is_terminal_element` + `WinEvent` message thread, `KeyGate` modifiers/`CAS`/Alt+Tab/`WM_SYSKEYDOWN`/`GetTickCount64`/panic-free, `Layout Id` `HKL` matching + `OsKeymapCache` bridge) and all 7 Importants (empirical `TechSupplement` Zipf `3000..=3800` + `cdn`/`npm`/`vm`, `SeedTracker` MIT/SHA-256/`[u8; 8]`/split veto, `pending_self_switch` + `CORRECTION_GRACE_MS`, `RichEditD2DPT` single-unit Unicode pacing + `VK_MENU_MASK`, Per-Monitor v2 DPI + `SW_SHOWNOACTIVATE`/`MA_NOACTIVATE`/`WS_EX_TRANSPARENT` + bottom flip + `TaskbarCreated` + `ERROR_ALREADY_EXISTS`, `RecentExeRing` shell/self filter + fixed `VirtualLock`, pinned `windows="0.101.0"` + `Phase1Config`/`HotkeyConfig`) are baked directly into Tasks 1–8.
2. **Type consistency:** `DeleteSpan`, `HotkeyConfig`, `Phase1Config`, `TechSupplement`, `SeedTracker`, `SeedStatus`, `AppKind`, `AppProfile`, `WordBuffer`, `UndoEntry`, `UndoStack`, `TabOffer`, `EngineAction`, `Phase1Engine`, `PasswordFlag`, `FocusSafetyState`, `RecentExeRing`, `InstalledPersianLayout`, `OsKeymapCache`, `ClipboardPolicy`, `KeyGate`, `GateDecision`, `CaretRect` match across all tasks.
3. **License & privacy integrity:** `CC BY-SA 4.0` external data stays untouched; `MIT` supplement & `MIT` BIP-0039 stay separate; zero network calls; zero raw keystroke logging.
