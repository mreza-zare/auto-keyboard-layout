# Product & UX Compass

- **Status:** `current` (Phase 0 and the Phase 1 core are implemented; Phase 2 and Phase 3 capabilities remain **planned / approved**)
- **Audience:** Project owner, UX designers, contributors, and coding agents
- **Profile:** `Standard`

---

## 1. Current State (Implemented)

- **Phase 0 (offline core and `akl` sandbox)** and the **Phase 1 core (`engine`, `platform-win`, `akl-tray.exe`, `Auto-Return`, punctuation/parenthesis/guillemet conversion, and the user bug regression archive)** are implemented and verified.
- Live 8-app QA for Phase 1 is pending manual execution, and Phase 2 and Phase 3 capabilities (neural context models, `Enter Guard`, `EWMA`, and `settings-ui`) remain **`planned`**.

---

## 2. Core Product Vision (Translated from the Project Owner)

> "Let's decompose each existing repository into smaller building blocks.
> Then, across the combined set of components from all repositories at once, select the best component for each job.
>
> Ultimately, by combining the best-selected components from different repositories + solving problems unsolved so far + updating, developing, and refining them, let's deliver the best possible experience for users.
>
> It is essential to follow Design Thinking and UX principles, craft an 11-star experience, and be 10x better."

- **Absolute technical and product priority:** Always choose the option that produces the **smoothest, fastest, highest-quality, most accurate, fewest-error, and most `frictionless`** outcome for the user.
- **Problem:** Repeated manual switching between Persian and English keyboards on Windows creates constant mental and physical friction. A physical key sequence usually forms a meaningful word in only one of the two languages; for ambiguous cases (valid in both languages such as `of`/`خب` and `an`/`شد` — full table in [architecture.md](architecture.md#2-core-persian-english-challenges)), decisions must rely on context and respectful UX.
- **Target audience:** Bilingual Windows 10/11 users (especially developers, chat users, and writers who frequently switch mid-sentence between Persian and English technical terms).

---

## 3. Design Thinking Principles & Frictionless-First Standard

| Principle | Practical translation |
| --- | --- |
| **Empathize (with Iranian bilingual users)** | Users jump mid-sentence between Persian and English (e.g., typing `بیا docker رو روی prod بالا بیاریم`), use either `Legacy` or `ISIRI 9147`, deal with ZWNJ and `ی/ک` normalization, and hate sudden false fixes in code, passwords, or chat. |
| **Frictionless-First** | Every feature, dialog, setting, popup, or key must reduce user friction: zero-config on day one, eliminating repetitive manual work, no "Add to dictionary?" prompts, and silent popup dismissal on continued typing. |
| **Precision-First** | A wrong correction (False Positive) is far more destructive than a missed correction. When uncertain, never corrupt text; wait for context or offer an unobtrusive suggestion. |
| **Zero Cognitive Load** | Users should never have to wonder "which language is my keyboard on right now?". Zero focus stealing, zero intrusive dialogs, and zero complex initial setup. |
| **Reversibility & Trust** | Every automatic action is reversible with a single shortcut even several words later; users can trust that no raw text ever leaves their machine. |
| **Progressive Disclosure** | Normal operation shows only a subtle tray icon; advanced tools (offline test box, exceptions, aim picker) stay accessible without cluttering the base experience. |
| **Adaptive Respect** | Silent learning from Undo, erase-and-retype, and manual switches — without nagging prompts or fighting the user. |

### Two North-Star Success Metrics

Product success is measured by two direct numerical targets, both driven toward **zero**:

1. **Errors & Unwanted Corrections → `0` (`Zero Errors & Zero Regressions`):**
   - Both wrong corrections (`False Positive`) and missed or broken corrections in real-world scenarios must approach zero.
   - Every user-reported bug is immediately recorded in the regression archive [data/user_bug_regressions.json](../data/user_bug_regressions.json), and everyday bilingual typing patterns live in [data/typing_scenarios.json](../data/typing_scenarios.json); both are locked automatically in `cargo test` and `akl eval` so fixing one issue never regresses another.
2. **Extra Friction Keys → `0` (`Extra Keys → 0`):**
   - **Every key pressed beyond the actual text characters the user intended to write is one unit of friction** — including manual layout switches (`Alt+Shift` / `Win+Space`), helper keys like `Tab` (popup acceptance), `Shift+Backspace` (`Undo`), manual convert hotkeys, or backspacing to retype.
   - The ultimate goal is for users to type fluently without manual layout switching and with minimal (target: `0`) helper keys such as `Tab`.

### 11-Star Experience Ladder

| Level | Experience |
| --- | --- |
| **★☆☆ (3-Star — Baseline)** | User manually presses `Alt+Shift`, and if they forget, erases and retypes the text. |
| **★★★★★ (5-Star — Good)** | A manual hotkey converts the mistyped word (like `HomiKey`). |
| **★★★★★★★ (7-Star — Very Good)** | Automatic detection and fix on Space without focus stealing, dual Persian layout support, instant Undo, and hard safety guards for code and passwords. |
| **★★★★★★★★★★ (10-Star — 10x Better)** | Forgetting `Alt+Shift` entirely: mid-word detection and back-correction, `Enter Guard`, temporary embedded English words with automatic return, contextual collision disambiguation, preserved `Shift`, ZWNJ, typo tolerance, and hyphenated bilingual compounds (`API-کلید`). |
| **★★★★★★★★★★★ (11-Star — Magical)** | Zero config, silent adaptation to personal typing style, natural separation of Persian / English / Finglish / tech terms, invisible microsecond-level operation across all Windows apps — without ever surprising or frustrating the user. |

### Decision Scoring Rubric

$$\text{Score} = 0.30 \times \text{Impact} + 0.25 \times \text{Precision \& Trust} + 0.20 \times \text{Persian/RTL Fit} + 0.15 \times \text{Latency \& Weight} + 0.10 \times \text{Maintainability \& License}$$

**Hard Veto Gates (Immediate rejection regardless of score):**
- Any privacy violation (sending typed text to a server or persisting raw keystrokes/typing history on disk; the only plaintext user file on disk is the user-editable exception list, which never stores passwords or high-entropy strings).
- Touching passwords, API keys, or password-manager/encrypted windows.
- Noticeable lag or risk of dropped keys in the hot keyboard hook path (`WH_KEYBOARD_LL`).
- Any incompatible or unexamined licensing choice.

---

## 4. Planned UX Behavior & Rules (`planned`)

1. **Confidence-Tiered 3-Level UX:**
   - **Tier 1 (High confidence):** Silent auto-fix + OS layout switch + instant stacked Undo + subtle tray icon micro-pulse (`FA / EN`).
   - **Tier 2 (Ambiguous — valid in both languages with weak context):** Leave untouched for now (at most 2 words / 24 chars in the defer buffer) and perform **back-correction** as soon as the following word clarifies the language (e.g., `of ` + `sghl` → `خب سلام`; `of ` + `course` → left untouched). In Electron/WebView apps where multi-word cursor jumps are unsafe, fall back to the `Tab` popup.
   - **Tier 3 (Still borderline):** Subtle caret-anchored `Tab` popup (TTL ~`3.5 s`, disabled in terminals/IDEs/Excel; dismissed silently on `Esc`, click, focus change, or continued typing).
2. **`Enter Guard` in Desktop & Web Chats:**
   - On `of` + `Enter` (with prior Persian context) or a mistyped chat message (including `Telegram Web`, `WhatsApp Web`, `Slack Web`, and `Discord Web` via an async RAM-only window-title cache — [ADR-006](decisions.md#adr-006-in-ram-window-title-check-for-web-chats), with smart suppression after `Ctrl+L`/`Ctrl+F`/`Ctrl+K`), prevents accidental sending of gibberish.
   - Does not interrupt standalone ambiguous greetings/words without prior Persian context (`hi`, `is`, `do`, `id`).
   - Pressing `Tab` applies the fix while keeping the message **unsent** until the user presses a second `Enter`. Never blindly replays `Enter`.
3. **Intentional English Word Inside a Persian Sentence (`Auto-Return`):**
   - After an **automatic fix** of a single embedded English word inside a Persian base sentence, smartly keeps/returns the Persian layout after Space (e.g., `بیا docker رو نصب کنیم`).
   - Resets on **2 consecutive English words**, `Enter`, focus change, pause `> 15 s`, or a **manual `Alt+Shift` switch**.
4. **Reversibility & Silent Learning:**
   - `Shift + Backspace`: Word-by-word stacked Undo (up to 8 recent words, **strictly `LIFO` from caret end**; cleared and `Zeroize`d immediately on **plain `Backspace`**, **`Enter`**, arrows, `Home`/`End`/`PgUp`/`PgDn`/`Delete`, mouse click, `Ctrl+V`/`Ctrl+Z`/`Ctrl+Backspace`/`Ctrl+A`, focus change, manual switch, or app close).
   - The `back-correction` defer buffer is likewise canceled on **plain `Backspace`**, **`Enter`**, arrows, `Home`/`End`/`PgUp`/`PgDn`/`Delete`, click, `Ctrl+V`/`Z`/`A`/`Backspace`, focus change, pause `> 5 s`, sentence end, or manual `Alt+Shift`.
   - Undo or erase-and-retype (with a human reaction-time filter so self-corrected typos are not mistaken for rejected fixes) → adds to the exception list (subject to hard secret veto and disabled in terminals/excluded apps) and adjusts `EWMA` more conservatively (Phase 3).
   - After a manual `Alt+Shift`, the next word is protected so the tool never fights the user.
5. **Per-App Quirk Profiles, `pwhint`, and UI:**
   - Password managers and RDP/VMs: completely disabled · Safe indicator inside password fields **`pwhint`** (`FA · CAPS` / `EN · CAPS` **without reading even a single keystroke**) · Terminals/IDEs/Spreadsheets: no `Tab` popup, no automatic exception learning, strict guards · Chat apps: enabled + `Enter Guard` + BiDi handling · Fullscreen games: automatic pause + `recentExe` (last 6 apps) in the tray menu for post-exit exclusion.
   - Optional in Phase 3: **`CapsKey` Language Peek** (tap `CapsLock` = switch language, hold = real CapsLock, type 2+ keys while holding = temporary switch back).
   - Settings in a separate crash-isolated process with Windows 11 styling and Persian RTL (`Vazirmatn`): full exception-list management (**view / add / edit / delete**), offline test box, window-exclusion aim picker, and local stats without raw text.

### Default Keyboard Shortcuts (`planned`, all user-configurable)

- **`Shift + Backspace`:** Stacked Undo (up to 8 words back)
- **`Ctrl + Shift + Space` and `Pause`:** Manual conversion of selected text (or last word)
- **`Ctrl + Alt + P`:** Quick Pause / Resume toggle

---

## 5. Goals, Constraints & Anti-Goals

- **Core goals:** Windows **10 (`1607+`) and 11**, unified `ISIRI 9147` and `Legacy` support (including `ZWNJ` via `Shift+Space` on `Standard` and `Ctrl+Shift+2` on `Legacy`), contextual collision resolution, Persian-English code-switching, zero FP on code/URLs/emails/paths/secrets/Finglish, **Hook thread decision `≤ 6.5 µs` (with `p99` control)**, neural inference **on worker `< 1 ms`**, 100% offline with zero telemetry.
- **Non-Goals:** Other languages in Phases 1–3, macOS/Linux in MVP, mutual `Legacy ⇄ Standard` conversion in v1, automatic Finglish conversion, automatic conversion of ASCII digits `123` to `۱۲۳` (opt-in only).
- **Anti-Goals:** Internet/cloud LLM dependency for everyday typing, hidden telemetry or raw keystroke logging, feature bloat unrelated to typing (e.g., reminders), aggressive rewriting of short ambiguous words without context.
