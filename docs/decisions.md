# Architecture & Product Decisions (ADR)

- **Status:** `current`
- **Audience:** Engineers and coding agents
- **Rule:** Record durable decisions here with their context, rationale, and consequences. If a decision changes, do not delete the previous record; add a new ADR and mark the previous one `superseded`.

---

## ADR-001: Rust workspace with `MIT OR Apache-2.0` code license
- **Date:** 2026-12-29 · **Status:** `accepted`
- **Context:** The project owner set absolute priority on the smoothest, fastest, most accurate, fewest-error, and most `frictionless` experience. Based on component-level analysis ([oss-research.md](oss-research.md)), the strongest existing building blocks (`RightType`, `retype`, `PolterType`) are all written in Rust under `MIT`/`Apache-2.0` licenses.
- **Decision:** Build the core in **Rust** (lightweight binary, no GC, native `Zeroize`, pure-Rust inference without heavy `ONNX Runtime` DLLs) under the **`MIT OR Apache-2.0`** code license.
- **Consequences:** Maximum speed and control over `WH_KEYBOARD_LL`; ability to contribute improvements (PRs) back to upstream `MIT`/`Apache-2.0` projects; clean Rust port of compact Persian layout logic from `HomiKey` and `LayoutFixer` (`MIT`).

## ADR-002: Strict clean-room for `GPL-3.0` and separate data licensing
- **Date:** 2026-12-29 · **Status:** `accepted`
- **Context:** Several strong references (`KeySwitch`, `FluentSwitcher`, `SimpleSwitcher`, `AURA Switcher`) are licensed under `GPL-3.0`, and the `en_50k.txt`/`fa_50k.txt` wordlists used by `LayoutFixer` come from `FrequencyWords` (OpenSubtitles) under **`CC BY-SA 4.0`**.
- **Decision:** Use `GPL-3.0` repositories strictly **clean-room** (high-level ideas and public behavior only; zero copied code, constants, or tables). Separate `FrequencyWords`-derived data files under **`CC BY-SA 4.0`** in `data/LICENSE-DATA.md` and record all attributions in `THIRD_PARTY_NOTICES.md`.
- **Consequences:** Core code stays clean and compatible with `MIT OR Apache-2.0`; every new corpus in Phase 0 and Phase 2 requires a license audit before use.

## ADR-003: Three-tier confidence UX & `Enter Guard`
- **Date:** 2026-12-29 · **Status:** `accepted`
- **Context:** Real collisions between Persian and English (`of`/`خب`, `an`/`شد`, `hi`/`اه`) cause disruptive False Positives if corrected aggressively, whereas constantly asking for confirmation introduces unacceptable friction.
- **Decision:** Adopt a three-tier UX: (1) high confidence → silent auto-fix + `LIFO` stacked Undo; (2) ambiguous → defer and back-correct (at most 2 words / 24 chars); (3) still borderline → subtle `Tab` suggestion (short TTL, disabled in Tab-heavy apps) + `Enter Guard` that never blindly replays `Enter`.
- **Consequences:** Optimal balance between `frictionless` typing speed and zero destructive errors.

## ADR-004: Non-blocking hook (`≤ 6.5 µs`) & flag-only `UIA IsPassword` check
- **Date:** 2026-12-29 · **Status:** `accepted`
- **Context:** Latency inside `WH_KEYBOARD_LL` causes typing lag or causes Windows to unhook the callback, while exe-list filtering alone misses short passwords typed in browser fields.
- **Decision:** Pass ordinary keys through immediately (`≤ 6.5 µs`); run neural models on a worker thread; tag synthetic input with `dwExtraInfo` + `LLKHF_INJECTED`; drive `Enter Guard` from pre-computed verdicts; query only the `UIA IsPassword` flag on the focused element inside a cached STA worker **without ever reading field text**.
- **Consequences:** Genuine password protection inside browsers with zero keystroke logging and zero typing lag.

## ADR-005: Plaintext user-editable exception store with secret veto
- **Date:** 2026-12-29 · **Status:** `accepted`
- **Context:** The project owner requires users to be able to inspect and **add / edit / delete** their exception word list (both learned and manual entries).
- **Decision:** Store the local exception list as plaintext, **subject to a hard secret veto**: no token typed inside a password field, password manager, seed-phrase run, or with `Entropy ≥ 3.8 bits/char` may ever be auto-persisted into this file.
- **Consequences:** Full user transparency and control while safeguarding passwords and tokens; the UI presents a clear privacy explanation.

## ADR-006: In-RAM window-title check for web chats
- **Date:** 2026-12-29 · **Status:** `accepted`
- **Context:** Checking only `chrome.exe`/`msedge.exe` cannot distinguish `Telegram Web` or `WhatsApp Web` from Google Search or ordinary web forms.
- **Decision:** Inspect the active window title **strictly transiently in RAM** (never stored, logged, or transmitted) to enable `Enter Guard` specifically on web-based chat tabs.
- **Consequences:** Accurate coverage for web chats without interfering with other browser tabs.

## ADR-007: Keep ASCII digits untouched & dual manual hotkeys
- **Date:** 2026-12-29 · **Status:** `accepted`
- **Context:** Automatically converting `123` to `۱۲۳` breaks code, ports, and numeric input, and many modern laptops lack a dedicated `Pause` key.
- **Decision:** Default `convert_digits: false`; default shortcuts: `Shift + Backspace` (8-word stacked Undo), `Ctrl + Shift + Space` **and** `Pause` (manual conversion), and `Ctrl + Alt + P` (quick pause/resume) — all user-configurable in settings.
- **Consequences:** Minimal errors on numeric/technical input and convenient manual access across all laptops.

## ADR-008: Layout-safe boundaries, dual Persian layouts & 3-class `Finglish` model
- **Date:** 2026-12-29 · **Status:** `accepted`
- **Context:** On Persian keyboards, `, ; ' [ ]` are letters (`]x,vd` = `چطوری`); `Persian Legacy` places `پ` on `\` and `ئ` on `m` (unlike `ISIRI 9147`); and intentional Finglish (`salam`) must not corrupt sentence momentum.
- **Decision:** Never split tokens on ASCII `, ; ' [ ]` or `Shift+Space` (`ZWNJ`); switch `EN ⇄ last active Persian HKL` with exact support for both Persian layouts; add a third **`Finglish` (pass-through)** class in Phase 2 models; enforce `ي/ك/ة/أ/إ` normalization across dictionaries and runtime inputs.
- **Consequences:** Eliminates the root causes of Persian failures common in foreign keyboard switchers.

## ADR-009: Pre-implementation audit & 11-repo dissection hardening
- **Date:** 2026-12-29 · **Status:** `accepted` *(refines ADR-002, ADR-004, ADR-005, ADR-006, ADR-008)*
- **Context:** Adversarial audit and line-by-line dissection of all 11 OSS repos ([oss-research.md](oss-research.md)) uncovered critical bugs that would break Persian, security, licensing, or Windows hooks if unfixed.
- **Decision:**
  1. **License boundary (refines ADR-002):** Never `include_bytes!` `CC BY-SA 4.0` artifacts (`en.fst`, `fa.fst`, `FrequencyWords`-trained weights) inside `MIT OR Apache-2.0` binaries; ship them as separate external files with full §3(a) attribution (incl. OpenSubtitles + modification notice) and audit Phase 2 training corpora before bundling weights.
  2. **Persian key model & boundaries (refines ADR-008):** Represent keys with a `KeyCode` enum (`Char`, `Oem102`, non-char nav/control keys) + `caps_lock` + `alt_gr` + `is_zwnj`. `Shift+Space` is `ZWNJ` **only** on `Fa + Standard (ISIRI 9147)`; **`Ctrl+Shift+2`** is `ZWNJ` on `Fa + Legacy (00000429)`; `Shift+Space` on `En`/`Legacy` remains a normal boundary. `normalize_fa` runs NFC and composes `هٔ`/`یٔ`/`آ` *before* stripping vowel diacritics, preserves internal `ZWNJ`, and uses a ZWNJ-stripped lookup fallback for subtitle-derived lexicons.
  3. **`source_lang`-aware shields & secret veto (refines ADR-005):** Skip EN `camelCase`/`ALL-CAPS` shields when `source_lang == Fa` (so `iPhone`/`API` recover) and defer them on `source_lang == En` when the Shift-layer sequence forms a valid FA word (`می‌خوام`, `پروژه`, `رژیم`, `قرآن`, `مسئله`). Secret veto combines `len * H` (stack-only `[u16; 128]`), format/class checks (`hex ≥ 16`, `Base32 ≥ 16`, `UUID`, token prefixes, 3+ char classes `len ≥ 8`, `len > 24`), and **strictly refuses to auto-persist** any guarded/mixed-case/non-single-script/terminal token. Delay auto-persistence past BIP-39 `SeedTracker` (4-word run across raw + mapped keys).
  4. **Hook, UIA, title cache & Undo safety (refines ADR-004, ADR-006):** Minimum OS **Windows 10 1607+** (`ToUnicodeEx(..., 0x4)`). Separate hook-thread budget (`≤ 6.5 µs` incl. `p99`) from worker budget (`< 1 ms`). Invalidate `UIA IsPassword` on `FocusChanged`/`Tab`/click/`Enter` and **fail closed** while pending. Cache window titles asynchronously via `SetWinEventHook` (unread-badge stripped, never `GetWindowTextW` in hook), attach `token_seq` to `Enter Guard` verdicts, and skip standalone collision greetings (`hi`, `is`, `do`, `id`) without prior FA context. Clear Undo & `back-correction` on **plain `Backspace` and `Enter`** too.
  5. **No silent 2-char `AutoFix` in Phase 0/1:** High-Zipf 2-letter FA words collide with CLI/dev tokens (`fn`, `ls`, `ln`, `ps`, `md`, `fd`, `mv`, `cv`, `ng`, `ld`, `fi`); route them to `OfferTab`/`DeferAmbiguous` until context models arrive.
- **Consequences:** Eliminates catastrophic correctness, privacy, latency, and ShareAlike issues before writing Phase 0 code; slightly widens Phase 0 `core-types`/`layout`/`guards` interfaces to prevent Phase 0→1 rework.
