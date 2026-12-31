# Changelog

All notable changes to `auto-keyboard-layout` are documented in this file.
This project follows [Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-12-31

**Phase 1 Milestone — Windows `EN ⇄ FA` Frictionless Core (`akl-tray.exe`)**

First public portable milestone release for Windows 10 (`1607+`) and Windows 11 (`x86_64`), delivering automatic English ⇄ Persian keyboard layout detection and switching with zero telemetry, strict privacy guards, and sub-microsecond hot-path hook decisions.

### Highlights

- **Zero-Friction Bilingual Typing (`EN ⇄ FA`):**
  - Dual Persian layout support: **ISIRI 9147 (Standard)** (`00050429`, including Win10/11 substituted `0xF0xx0429` `HKL` detection via registry `Layout Id`) and **Persian Legacy** (`00000429`), with tray override (`Auto` / `ISIRI 9147` / `Legacy`).
  - **Auto-Return:** single embedded English words inside a Persian sentence (`سلام deadline کی هست؟`) auto-fix to English while keeping the Persian layout active so the next Persian word types natively with zero manual `Alt+Shift`.
  - **Punctuation & Wrappers:** immediate closing-punctuation conversion without `Space` for `?`/`؟`, `!`, `(...)`, `«...»`, `"..."`, plus Persian comma (`،`) and trailing `...`/`!!!`.
  - **Hybrid & Compound Recovery:** Persian-inflected English words (`startupها`, `mindsetی`, `toolمان`, `repeatableتر`, `thinترین`, `AntiGravityها`), CamelCase & unhyphenated English compounds (`AntiGravity`, `PullRequest`, `DarkMode`, `codebase`, `subagent`), English contractions (`don't`, `I'm`, `wouldn't`), hyphenated compounds (`Multi-Agent`, `Self-host`), ZWNJ compounds (`متن‌باز`, `ثبت‌نام`), slash pairs (`نظرت/تصمیمت`), and Persian `#hashtags`.
  - **Lexicon Coverage:** external `CC BY-SA 4.0` FST maps (`en.fst`, `fa.fst`, never embedded) + permissive `MIT OR Apache-2.0` supplements (`193` tech/AI terms in `en_tech_supplement.tsv` and `5,425` modern Persian words in `fa_modern_supplement.tsv` incorporating `MIT` `Hazm` data).
- **Broad Windows App & Web Editor Compatibility:**
  - **Browsers:** Chromium (`Chrome`, `Edge`, `Brave`, `Vivaldi`, `Opera`, `Arc`, `Thorium`) with repeated-character chunk splitting and `12 ms` delete gap, plus Gecko (`Firefox`, `Zen`, `LibreWolf`, `Floorp`, `Thunderbird`).
  - **Electron / CEF / WebView2:** automatic `Chrome_WidgetWin_*` / `Chrome_RenderWidgetHostHWND` classification (`Antigravity`, `Notion`, `Figma`, `New Outlook`, `Teams`, `Discord`, `Slack`, `Obsidian`, etc.) with `EM_REPLACESEL` gated strictly to classic Win32 `Edit`/`RichEdit*` controls.
  - **Canvas & Slow Web Editors (in-RAM tab detection across Chromium & Gecko):** Google Docs/Sheets/Slides (EN & FA UI), Microsoft Office Online, Canva, Figma, Miro, and Excalidraw receive paced deletion (`slow_web_editor`).
  - **Desktop Suites & Chat:** Win11 Notepad (`RichEditD2DPT`, `40 ms` delete gap + `1 ms` char pacing), Microsoft Office (`Word`, classic `Outlook`, `PowerPoint`, `OneNote` with `word_prepare_layout`), and native/regional chat apps (`Telegram`, `WhatsApp`, `Bale`, `Eitaa`, `Rubika`, `Soroush`).
- **Privacy, Safety & Recovery:**
  - Zero network calls, zero telemetry, zero raw keystroke logging (optional `--diag` logs metadata only).
  - Fail-closed STA UIA password detection (`CurrentIsPassword` only) + non-stealing `pwhint` pill (`EN`/`FA`/`CAPS`) + hard exclusions for password managers, crypto wallets, VMs, remote desktop tools, terminals, code IDEs, and spreadsheets (`xterm-helper-textarea` also disables auto-fix in embedded terminals).
  - Zero-allocation `SeedTracker` (BIP-0039 4-word run shield + `60 s` exception persistence veto), `VirtualLock` + `ZeroizeOnDrop` word buffers, and safe clipboard snapshot (`Win+V`/cloud history opt-out) for manual conversion.
  - Shortcuts: `Shift+Backspace` (8-level LIFO Undo restoring original `HKL`), `Ctrl+Shift+Space` / `Pause` (manual selection/last-word convert), `Ctrl+Alt+P` (Pause/Resume), `Tab` (ambiguous 2-char popup accept).

### Verified Quality & Performance

- **Rust workspace tests:** `94 passed, 0 failed` (`1 ignored` live-driver probe)
- **Python pipeline tests:** `5/5 passed`
- **`akl eval`:** `Golden: 64/64` · `Zero-FP: 101/101` · `User-Regressions: 11/11 fixed (1 planned)` · `Scenarios: 57/57 active (4 planned)` · `Extra-Keys: 0`
- **Hot-path latency (`200,000` iters Release):** `KeyGate::evaluate` `avg = 0.068 µs` (`p99 = 0.100 µs`) · `akl bench` `avg = 1.492 µs` (`p50 = 1.200 µs`, `p99 = 4.000 µs`)

### Known Limitations & Next (Phase 2)

- **Unsigned Binary:** `akl-tray.exe` is not code-signed yet; Windows SmartScreen may show a warning on first run — verify `SHA256SUMS.txt` before launching.
- **UIPI:** Runs non-elevated by default; Windows blocks synthetic input into Administrator windows.
- **Planned for Phase 2:** `Enter Guard` (`sghl + Enter`), lightweight context/character neural disambiguation (`CharGRU-LM` / `ContextGRU-LM`) for exact collisions and back-correction, and `settings-ui` in Phase 3.

### Licensing

- Source code & project-authored supplements: `MIT OR Apache-2.0` (`LICENSE-MIT`, `LICENSE-APACHE`, `THIRD_PARTY_NOTICES.md`).
- External frequency maps (`data/en.fst`, `data/fa.fst`): separately licensed under `CC BY-SA 4.0` (`data/LICENSE-DATA.md`, derived from `FrequencyWords` / OpenSubtitles).
