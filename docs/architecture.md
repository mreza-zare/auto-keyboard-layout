# Architecture & Roadmap

- **Status:** `current` (Phase 0 and the Phase 1 core are implemented; Phase 1 live 8-app QA is pending, and Phases 2–3 are **approved / planned**)
- **Audience:** Engineers and coding agents
- **See also:** Product and UX rules in [product.md](product.md) · Durable decisions in [decisions.md](decisions.md) · Open-source component selection in [oss-research.md](oss-research.md)

---

## 1. Current Repository State

**Phase 0 (`core-types`, `layout`, `guards`, `detect`, `akl-cli`, `model/`, `data/`) and the Phase 1 core (`engine`, `platform-win`, `app-tray` / `akl-tray.exe`, permissive `MIT` tech and Persian supplements, `bip39_en.txt`, punctuation/parenthesis/guillemet conversion, unambiguous `;`/`]` 2-char Persian words, and `Auto-Return`) are implemented and verified on `main`** (live 8-app Windows QA is pending; Phases 2 and 3 remain `planned`).

- **Measured Phase 0 & Phase 1 snapshot results:**
  - Lexicons (external under `CC BY-SA 4.0`, zero `include_bytes!`): `en.fst` **46,693** entries · `fa.fst` **37,407** entries (`19,703` Arabic/dirty fixes, `11,792` duplicate merges, `801` noise removals) + separate `MIT OR Apache-2.0` supplements (`data/en_tech_supplement.tsv` with **142** entries at initial snapshot, expanded to **193** in `v0.1.0`, and `data/fa_modern_supplement.tsv` with **5,425** entries incorporating `MIT` `Hazm` data) + `data/bip39_en.txt` (`MIT`, `2048` words)
  - Verified real `EN × FA` collisions: **`ISIRI 9147`: 370** (`342` unshifted, `44` Standard-only) · **`Legacy`: 330** (`310` unshifted, `4` Legacy-only)
  - Offline evaluation & tests (`--release`, see [CHANGELOG.md](../CHANGELOG.md) for latest `v0.1.0` counts): **`Golden: 64/64` · `Zero-FP: 101/101` · `User-Regressions: 11/11 fixed (1 planned)` · `Scenarios: 57/57 active (4 planned)` · `Extra-Keys: 0`** (`data/user_bug_regressions.json` + `data/typing_scenarios.json` + `crates/engine/tests/user_regressions.rs`) · **Rust tests `94 passed, 1 ignored`** (live `0x0429` driver probe) · **Python tests `5/5`**
  - Benchmarks (`--release` with `thin LTO`, `200,000` iterations):
    - **`KeyGate::evaluate` (lock-free decision inside `platform-win`, excluding OS hook dispatch / `try_send` / `CallNextHookEx`):** `avg = 0.068 µs` · `p99 = 0.100 µs` (budget: `avg` and `p99 ≤ 6.5 µs`)
    - **`akl bench --iters 200000` (`Detector::detect_events` on worker thread, incl. decode + normalizer + guards + FST + supplements):** `avg = 1.492 µs` · `p50 = 1.200 µs` · `p95 = 2.900 µs` · `p99 = 4.000 µs` (budget: `avg ≤ 6.5 µs`, `p99 ≤ 20.0 µs`)
  - Release binary: `target\release\akl-tray.exe` (`1,050,112` bytes ≈ `1.00 MiB`, zero `include_bytes!`).
  - Usage instructions, benchmark interpretation notes, and the 8-app live QA checklist live in [operations.md](operations.md).

---

## 2. Core Persian-English Challenges

### A) Verified Real Collisions
Based on standard Persian keymaps (letter keys are shared between `Legacy` and `ISIRI 9147` except `\` and `m` for `پ`/`ئ`):

| Keys | English | Persian | Why it is dangerous |
| --- | --- | --- | --- |
| `o` `f` | `of` | `خب` | Top-10 English preposition and top-20 colloquial Persian word |
| `a` `n` | `an` | `شد` | English article and one of the highest-frequency Persian verbs |
| `h` `i` | `hi` | `اه` | Common English greeting and frequent Persian interjection |
| `d` `o` | `do` | `یخ` | Basic English verb and common Persian noun |
| `i` `d` | `id` | `هی` | Common technical identifier and colloquial Persian interjection/pronoun |
| `i` `s` | `is` | `هس` | English verb and colloquial form of `هست` |
| `h` `a` | `ha` | `اش` | English interjection and Persian suffix/clitic |
| `f` `a` `d` | `fad` | `بشی` | English word and frequent Persian verb |
| `f` `a` `n` | `fan` | `بشد` | English word and Persian verb |
| `l` `a` `d` | `lad` | `مشی` | English word and Persian noun/adjective |

> **Phase 0:** Automatic extraction of the complete `en_50k × fa_50k` collision matrix across **both** `ISIRI 9147` and `Legacy` layouts.

### B) Word-Boundary Trap & Dual Persian Layouts
- On Persian keyboards, `,`, `;`, `'`, `[`, and `]` are **letters** (`و`, `ک`, `گ`, `ج`, `چ` — e.g. `]x,vd` = `چطوری`). Word boundaries are strictly determined by semantic/control keys (`Space`, `Enter`, `Tab`, `Esc`, arrows, mouse click, focus change) ([ADR-008](decisions.md#adr-008-layout-safe-boundaries-dual-persian-layouts--3-class-finglish-model)).
- **`Persian Legacy` (`00000429`, `kbdfa.dll`)** places `پ` on `\`, `ئ` on `m`, and **`ZWNJ` on `Ctrl+Shift+2`** (`Shift+Space` on `Legacy` and `EN` is an ordinary space). **`ISIRI 9147` (`00050429`, `kbdfar.dll`)** places `پ` on `m` and **`ZWNJ` on `Shift+B` and `Shift+Space`**. ISO keyboards (102/105 keys) also have a dedicated `VK_OEM_102` key. The key buffer retains raw events `(KeyCode, scan_code, shift, caps_lock, alt_gr, is_zwnj, timestamp, hkl)` in locked memory (`VirtualLock`) so `Shift` on Persian/English keys (`iPhone`/`API` and `آ`/`ژ`/`ئ`/`ZWNJ`) is preserved without loss.
- Windows Persian layout discovery: based on `LANGID == 0x0429` (plus scanning `HKLM\SYSTEM\CurrentControlSet\Control\Keyboard Layouts` for substituted Win10/11 `Layout Id` handles and custom MSKLC layouts such as `a0000429`) + `GetKeyboardLayoutName` on our own thread (`HomiKey` `InputLanguages.DetectPersianLayout`) + `os_keymap` overlay.
- **Minimum OS:** **Windows 10 (1607+) / Windows 11** (required for `ToUnicodeEx(..., dwFlags = 0x4, hkl)` with a synthetic 256-byte `lpKeyState` and safe handling of multi-char `n > 1` and dead-key `-1` returns).
- All Persian dictionaries and runtime inputs pass through one unified **Persian Normalizer**: `NFC` and explicit composition of `ه+\u{0654}→ۀ`, `ی+\u{0654}→ئ`, `ا+\u{0653}→آ` **before** stripping vowel diacritics (`\u{064B}..=\u{0652}, \u{0656}..=\u{065F}, \u{0670}`), mapping `ي/ى→ی`, `ك→ک`, `ة→ه`, `أ/إ/ٱ→ا`, stripping `tatweel (\u{0640})` and invisible BiDi/ZW controls (`\u{200B}`, `\u{200E}`, `\u{200F}`, `\u{202A}..=\u{202E}`, `\u{2066}..=\u{2069}`, `\u{FEFF}`) while **preserving internal `\u{200C}`** and trimming leading/trailing `\u{200C}` + ZWNJ-stripped fallback lookup in `fa.fst` (for subtitle-derived `fa_50k.txt`).

---

## 3. Six-Stage Pipeline (`planned` full target)

```mermaid
flowchart TD
    K["Raw Keystroke Event\n(vk, scan, shift, hkl, ts)"] --> S0["Stage 0: KeyGate & Hook\n(<= 6.5 us hot path, Enter Guard)"]
    S0 --> S1["Stage 1: Hard Safety & Context Shields\n(UIA IsPassword, H >= 3.5 & len*H >= 44, Code/URL, Terminal, Game)"]
    S1 -->|Blocked| PASS["Pass Through"]
    S1 -->|Safe| S2["Stage 2: Dual-Layout Decoder & FA Normalizer\n(GUITHREADINFO + ToUnicodeEx 0x4 + Shift Flag + ZWNJ)"]
    S2 --> S3["Stage 3: Single-Word Triage\n(FST + Zipf + Collision Check + 3-class CharGRU-LM)"]
    S3 -->|Clear| S5
    S3 -->|Ambiguous / Borderline| S4["Stage 4: Context & Ambiguity Resolver\n(Momentum, Neighbors, Defer Buffer, ContextGRU-LM, EWMA)"]
    S4 --> S5["Stage 5: 3-Tier Action Router"]
    S5 -->|Tier 1| T1["Silent Auto-Fix + OS Switch\n+ 8-word Undo Stack + Auto-Return"]
    S5 -->|Tier 2| T2["Defer (Leave Untouched)\nBack-Correct on Next 1-2 Words"]
    S5 -->|Tier 3| T3["Subtle Caret Popup (Tab/Esc)\n+ Enter Guard Hold"]
```

| Stage | Core Responsibility | Thread / Latency Budget |
| --- | --- | --- |
| **Stage 0: Hook & KeyGate** | Immediate pass-through for ordinary keys, 3-way `dwExtraInfo` tagging (`OWN_KEY` / `REPLAYED_KEY` / ignore foreign injection & `VK_PACKET=0xE7`), filter `scan_code == 541` (`AltGr` fake `LCtrl`) and gamepad VKs (`0x07`, `0x88..8F`, `0xC3..DA`), `foreignBurst` detection (`≥ 2` in `≤ 15 ms`), lock-free `KeyClaims` with `token_seq` + `TTL = 10 s` for `Enter Guard`. | **Hook thread: entire sync path ≤ `6.5 µs` (incl. `p99`)** |
| **Stage 1: Hard Shields** | **`source_lang`-aware!** (skips `camelCase`/`ALL-CAPS` on `FA→EN` and defers them on `EN→FA` when Shift-layer keys form a valid Persian word such as `می‌خوام`/`پروژه`/`قرآن`/`مسئله`); exclusions for password managers/RDP/VMs/terminals/`xterm-helper-textarea`/fullscreen games (`SHQueryUserNotificationState` + `recentExe`); **fail-closed** `UIA IsPassword` invalidated on `FocusChanged`/`Tab`/click/`Enter`; secret shield (`entropy_threshold_bits = 3.5` paired with `len * H >= 44.0` on `[u16; 128]` + hex/UUID/Base32/prefix/3+ char classes/`len > 24`) + `SeedTracker` (4-word BIP-39 run on raw + mapped); URL/email/path/`0x`/version/domain; manual-switch protection (`SHORTCUT_SWITCH_WINDOW = 700 ms`). | **Hook/Fast path (zero heap alloc, `< 1.5 µs`)** |
| **Stage 2: Decoder & Normalizer** | Decodes `(text_en, text_fa)` across `EN ⇄ last active Persian HKL` using `GUITHREADINFO.hwndFocus` + `ToUnicodeEx(..., 0x4, hkl)` (cached per `HKL`), `KeyCode`/`caps_lock`/`alt_gr`/`is_zwnj`, preserving `Shift` flags, `ZeroizeOnDrop` on `DecodedPair`, and `lookup_fa_normalized` without redundant normalization. | **Hook/Fast path (`< 2.5 µs` warm cache)** |
| **Stage 3: Single-Word Triage** | `FST`/prefix `trie` storing `(count, max_freq)` per node + `Zipf × 1000` + exact collision detection + Phase 2 **3-class `CharGRU-LM` (`EN`/`FA`/`Finglish` pass-through)** + ZWNJ-stripped fallback in `fa.fst`. | **Worker thread: `< 200 µs`** |
| **Stage 4: Context & Ambiguity** | Integer momentum `i16` (`[-50, +50]`) + `lookback`/`Sandwich`/`DualRatio` + `name_reading` (`[u8; 48]`) + defer buffer (`2 words / 24 chars`) + **`ContextGRU-LM`** (`GruScratch`, `prefix_cache`, `score_candidate_deconfounded`) + **symmetric `layout_back`** (zero `is_lowercase()`) + asymmetric `base+delta` `EWMA` (Phase 3). | **Worker thread: `< 1 ms` (Stage 3+4 combined `< 1 ms`)** |
| **Stage 5: Action Router & Injector** | Fast `EM_SETSEL`/`EM_REPLACESEL` in classic Win32 `Edit`/`RichEdit` · `SendInput` with `VK_MENU_MASK = 0xE8`, `KEYEVENTF_EXTENDEDKEY` on right/Win mods and arrows, `dropCompletion` (`VK_DELETE`), `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`, **Win11 Notepad (`RichEditD2DPT`) profile (`DELETE_GAP = 40 ms` + real-key pacing)**, Chromium `rr→r` repeat chunk splitting, `prepare_layout_for` (Word), **never RTL `Shift+Left`** · Manual selection: `ClipboardSnapshot` (`MarkPrivate`, `IsEditorLineCopy`, `GetClipboardSequenceNumber`, fail-closed rich formats, `QS_SENDMESSAGE` + `TIMER_LATE_CLIP`) · `request_hkl` to `hwndFocus` + `foreground` + `GA_ROOT` with `note_unconfirmed_switch`. | **Async worker (off Hook thread)** |

---

## 4. Repository Structure (Rust Workspace)

*(Compact multi-MB binary, Pure Rust without `ONNX Runtime` DLLs, idle RAM `< 30 MB`; **`CC BY-SA 4.0` lexicons and artifacts are NEVER embedded via `include_bytes!` inside `MIT OR Apache-2.0` binaries** and ship as separate external data files with full attribution.)*

```text
auto-keyboard-layout/
├── Cargo.toml
├── LICENSE-MIT / LICENSE-APACHE
├── THIRD_PARTY_NOTICES.md   # Attribution for MIT/Apache-2.0 components & clean-room GPL note
├── data/                    # LICENSE-DATA.md (CC BY-SA 4.0), lexicons, collisions, vectors/golden/zero_fp/regressions/scenarios
├── model/                   # Python scripts: corpus normalization, collision extraction, local model training
├── crates/
│   ├── core-types/          # KeyEvent, Token, Lang, Decision, ActionTier, ShieldReason, AppConfig, HotkeyConfig, Phase1Config
│   ├── layout/              # Dual Persian keymaps (ISIRI 9147 & Legacy), Shift/ZWNJ, FA Normalizer, FA->EN reverse
│   ├── guards/              # Entropy Shield, BIP-39 SeedTracker, token shields, Zeroize, plaintext ExceptionStore
│   ├── detect/              # FST+Zipf, MIT supplements, collision check, PrefixTrie & CharGRU-LM/ContextGRU-LM (Phase 2)
│   ├── engine/              # 3-Tier Router, Auto-Return / layout_back, 8-word LIFO Undo, DeferBuffer (Phase 2), EWMA (Phase 3)
│   ├── platform-win/        # WH_KEYBOARD_LL, KeyGate/KeyClaims/Enter Guard, UIA flag, SendInput, ClipboardSnapshot, CaretProbe
│   ├── app-tray/            # System tray, caret Tab popup, pwhint, runtime worker
│   ├── settings-ui/         # Crash-isolated settings process (Phase 3: Win11 style, FA RTL Vazirmatn)
│   └── akl-cli/             # Offline sandbox: build-fst, test, eval, collisions, bench
└── benches/                 # policy_latency (<= 6.5 us), false_positive_audit, ambiguity_eval (planned)
```

---

## 5. Trust, Error, License Boundaries, and Why There Is No `database.md`

- **Trust & Privacy Boundaries:** Zero network calls in Rust crates, zero raw keystroke logging on disk (even on internal errors), `Zeroize`/`ZeroizeOnDrop` on `DecodedPair` and sensitive buffers + `VirtualLock` on `WordBuffer`, async RAM-only window-title cache via `SetWinEventHook` with unread badge `(N) ` stripping (never `GetWindowTextW` in hook), hard secret veto in `ExceptionStore` with atomic writes (temp + rename) + IPC ownership in Phase 3 (`app-tray`) ([ADR-004](decisions.md#adr-004-non-blocking-hook--65-µs--flag-only-uia-ispassword-check), [ADR-005](decisions.md#adr-005-plaintext-user-editable-exception-store-with-secret-veto), [ADR-006](decisions.md#adr-006-in-ram-window-title-check-for-web-chats), [ADR-009](decisions.md#adr-009-pre-implementation-audit--11-repo-dissection-hardening)).
- **License Boundaries:** Code is `MIT OR Apache-2.0`; `FrequencyWords`-derived data ships separately under `CC BY-SA 4.0` with full OpenSubtitles credit and modification notice (§3(a)); before training Phase 2 weights on `CC BY-SA` data a mandatory license audit is required; `GPL-3.0` repos are strictly clean-room ([ADR-002](decisions.md#adr-002-strict-clean-room-for-gpl-30-and-separate-data-licensing), [ADR-009](decisions.md#adr-009-pre-implementation-audit--11-repo-dissection-hardening)).
- **Failure Handling:**
  - Elevated / UIPI window → do not force Admin elevation; surface transparently in UI.
  - Slow/unresponsive `UIA` → fall back to `exe` exclusion list + `Entropy Shield` + `SeedTracker`.
  - No Persian keyboard layout installed → enter silent sleep mode with short guidance in tray tooltip.
  - BiDi cursor jump in Electron/Telegram → fall back via app quirk profile to Space-boundary or `Tab` popup.
  - Any error or caret movement/click/focus change → immediate `Zeroize` of Undo buffer and cancellation of pending back-correction.
- **Risks & Mitigations:** SmartScreen warning on unsigned hooks (reproducible GitHub Actions builds with SHA-256; code signing or Store in Phase 3) · Low quality of non-colloquial Persian subtitle data (combining written + colloquial corpora with strict cleaning) · Hook removal by Windows on slow callbacks (CI benchmark `≤ 6.5 µs` with zero I/O inside hook callbacks).
- **Why there is no `docs/database.md`:** The project manages no database, schema, or migrations; persistent state consists solely of local user config/exception files and external lexicon/model artifacts.

---

## 6. Phased Roadmap & Exit Criteria

| Phase | Scope | Exit Criteria |
| --- | --- | --- |
| **Phase 0 — Groundwork & Offline Sandbox** *(completed)* | Workspace and licenses, `core-types`/`layout`/`guards`/`detect`/`akl-cli`, data license audit (`CC BY-SA 4.0`), full dual-layout collision tables, `vectors.json` / `golden_cases.json` / `zero_fp_corpus.json`. | Zero FP on `zero_fp_corpus`, 100% dual-layout vectors passing, `avg ≤ 6.5 µs`, statistical collision report. |
| **Phase 1 — Windows Safe Core (7★)** *(core completed; live 8-app QA pending)* | `platform-win` + `app-tray` (`akl-tray.exe`) + fail-closed `UIA IsPassword` + `pwhint` + hardened `EM_REPLACESEL`/`SendInput` (Notepad profile & `SendInput` count check) + safe `ClipboardSnapshot` & manual hotkey + 8-word stacked Undo + caret `Tab` popup (`CaretProbe`) + compact `MIT` technical & Persian supplements separate from `CC BY-SA 4.0`; space/control boundaries; exact collisions remain `hard-skip` / `OfferTab`. | `KeyGate::evaluate` `avg = 0.068 µs` / `p99 = 0.100 µs`, `akl bench` `avg = 1.492 µs` / `p99 = 4.000 µs`, `Golden 64/64`, `Zero-FP 101/101`, `User-Regressions 11/11`, `Scenarios 57/57`, `Extra-Keys: 0`, `akl-tray.exe` built; live 8-app manual QA in [operations.md](operations.md). |
| **Phase 2 — Ambiguity & Context (10★)** *(planned — [Phase 2 plan](superpowers/plans/2026-12-31-phase-2-context-disambiguation-and-enter-guard.md))* | 3-class `CharGRU-LM` (`EN`/`FA`/`Finglish`) + pure-Rust `ContextGRU-LM` (`GruScratch`, `score_candidate_deconfounded`), prefix `trie` with `(count, max_freq)` per node, back-correction (`2 words / 24 chars`), `re-eval origin`, desktop/web `Enter Guard` with `SetWinEventHook` + `token_seq`, symmetric `layout_back`, subtoken splitting `. - @ #` (`API-کلید`, `NumberFix`), and mid-word detection. | Worker inference `< 1 ms`, clear recall jump on collisions while keeping FP at `0%` on `zero_fp_corpus`, training data license audit, `BUG-005` and `SCEN-P2-001`–`004` green with `0` extra keys. |
| **Phase 3 — Adaptive & Release-Ready (11★)** *(planned)* | Silent `EWMA` calibration, automatic erase-and-retype exception learning, isolated `settings-ui` (Windows 11 RTL `Vazirmatn` + exception CRUD + aim picker + test box), optional single-char typo correction, packaging & SHA-256 / WinGet / Scoop release (+ optional upstream PRs to `MIT`/`Apache-2.0` repos). | Reproducible builds, end-to-end UX testing, complete `operations.md`. |

*(Deferred to implementation time: final `settings-ui` toolkit choice at Phase 3 start, exact binary model hyperparameters tuned during Phase 2 training.)*
