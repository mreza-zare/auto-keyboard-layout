# Operations & Live QA Guide (`akl-tray.exe`)

- **Status:** `current` (Phase 1 implemented; live 8-app Windows QA pending manual execution)
- **Audience:** End users, QA testers, and coding agents
- **See also:** Architecture in [architecture.md](architecture.md) · Durable decisions in [decisions.md](decisions.md) · External data license in [../data/LICENSE-DATA.md](../data/LICENSE-DATA.md)

---

## 1. Installation, Runtime & Configuration Files

- Phase 1 binary: `target\release\akl-tray.exe` (built with `windows_subsystem = "windows"` in Release builds — no console window).
- **DPI Awareness:** `SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)` is enabled at startup in `main()` before creating any window.
- **Single-Instance Guard:** Uses `CreateMutexW("Local\\AutoKeyboardLayout_SingleInstance")` and checks `GetLastError() == ERROR_ALREADY_EXISTS` to prevent two concurrent instances.
- **Tray Icon Recovery:** Registers the Windows broadcast message `TaskbarCreated` (`RegisterWindowMessageW`) so the tray icon automatically reappears after `explorer.exe` restarts.
- **Clean Session Shutdown:** `WM_QUERYENDSESSION` returns `TRUE`, and `WM_ENDSESSION` performs bounded, ordered teardown (`HookHandle` → `WinEventGuard` → worker thread with `VirtualUnlock` and `Zeroize` → `UiaWorkerHandle`).
- **Silent Sleep Mode:** If no Persian keyboard layout with `LANGID == 0x0429` is installed on the system, the app stays dormant without installing hooks and displays brief setup guidance in the tray tooltip.

### File Paths

| Path | Role | License |
| --- | --- | --- |
| `<exe_dir>\data\en.fst`, `fa.fst` | Frequency lexicons derived from `FrequencyWords` / OpenSubtitles | `CC BY-SA 4.0` (external to binary; never `include_bytes!`) |
| `<exe_dir>\data\en_tech_supplement.tsv` | Technical English supplement (e.g., `api`, `github`, `cursor`, `typescript`, `pdf`) | `MIT OR Apache-2.0` |
| `<exe_dir>\data\fa_modern_supplement.tsv` | Modern written and colloquial Persian supplement (`5,425` entries; includes `MIT` `Hazm` data) | `MIT OR Apache-2.0` |
| `<exe_dir>\data\bip39_en.txt` | 2048-word BIP-0039 wordlist for `SeedTracker` | `MIT` (`bitcoin/bips`) |
| `%APPDATA%\auto-keyboard-layout\config.json` | User settings (`fa_layout_override`, `excluded_apps`, hotkeys) | Local user data |
| `%APPDATA%\auto-keyboard-layout\exceptions.json` | Plaintext user exception list (atomically initialized to `[]` before opening if missing) | Local user data |

> **Security restriction on `data\` resolution:** Release builds read **only** `<exe_dir>\data\` so untrusted files in a downloads folder (`CWD`) are never loaded. Fallback to `.\data\` is enabled strictly in `debug` builds or when `--dev-data` is explicitly passed.

```powershell
# Build Release binary
cargo build --release -p app-tray

# Run alongside the data/ folder (standard production mode)
.\target\release\akl-tray.exe

# Run from the repository root using ./data/
.\target\release\akl-tray.exe --dev-data

# Opt-in metadata-only diagnostic mode (never logs keys, words, text, or window titles; writes to %TEMP%\akl-diag.log)
.\target\release\akl-tray.exe --dev-data --diag
```

---

## 2. Default Shortcuts & Tray Menu

| Shortcut / Menu Item | Action |
| --- | --- |
| `Shift+Backspace` | Stacked Undo up to 8 recent auto-fixes (restores each entry's `original_hkl`) |
| `Ctrl+Shift+Space` and `Pause` / `Ctrl+Break` | Manual conversion of selected text via safe clipboard (`ClipboardSnapshot`); falls back to the last unconverted word if selection is empty |
| `Ctrl+Alt+P` | Pause / Resume toggle |
| `Tab` (while popup is active) | Accept 2-char suggestion via single-winner `CAS` (`Alt+Tab` / `Ctrl+Tab` / `Shift+Tab` remain untouched) |
| `Esc` or continued typing | Dismiss `Tab` popup (automatic `3500 ms` TTL) |
| Tray menu → `Layout` | `Auto` / `ISIRI 9147` / `Legacy` |
| Tray menu → `Open Exceptions File...` | Atomically creates `[]` if missing and opens `exceptions.json` |
| Tray menu → `Exclude Recent App` | Quickly exclude one of the last 6 apps (`RecentExeRing`) |

---

## 3. Dual Persian Layouts & Windows 10/11 Compatibility

- **`ISIRI 9147` (`00050429`, `kbdfar.dll`):** `پ` on `m`, `ZWNJ` on `Shift+B` and `Shift+Space`. On Windows 10/11, substituted `HKL` handles (`0xF0xx0429`) are identified by matching registry `Layout Id` under `HKLM\SYSTEM\CurrentControlSet\Control\Keyboard Layouts`.
- **`Persian Legacy` (`00000429`, `kbdfa.dll`):** `پ` on `\`, `ئ` on `m`, `ZWNJ` on `Ctrl+Shift+2` (`Shift+Space` is an ordinary space).
- When both layouts are installed, the app preserves the user's last active Persian `HKL` across `EN ⇄ FA` switches, and the tray menu allows locking to `Auto` / `ISIRI 9147` / `Legacy`.
- On `FA→EN` when `target_hkl == 0`, the app selects the last active English `HKL` (or `0x0409` if installed).

---

## 4. Windows Constraints: UIPI, SmartScreen & Per-App Quirks

- **Elevated / Administrator Windows (UIPI):** `akl-tray.exe` runs non-elevated by default. Windows blocks synthetic `SendInput` and `WM_INPUTLANGCHANGEREQUEST` targeting higher-integrity windows (`ERROR_ACCESS_DENIED = 5`). In elevated windows, switch layout manually or consciously run at matching elevation (recommended default: non-admin).
- **SmartScreen Warning:** Unsigned binaries may trigger a Windows Defender SmartScreen prompt. Verify `SHA-256` checksums before running Release builds (code signing / Store distribution is planned for Phase 3).
- **Application Quirks:**
  - **Windows 11 Notepad (`RichEditD2DPT`):** Uses `notepad_d2d_pacing` (`40 ms` post-delete gap + `1 ms` per-char pacing) instead of `EM_REPLACESEL` (and inspects the focused child class via `GetGUIThreadInfo` on `Alt+Tab`). `EM_GETSEL`/`EM_SETSEL`/`EM_REPLACESEL` with `SMTO_ABORTIFHUNG = 150 ms` is gated strictly to classic Win32 `Edit` / `RichEdit*` classes (`is_win32_edit_class`); all other windows use `SendInput`.
  - **Chromium & Gecko Browsers (`chrome.exe`, `msedge.exe`, `brave.exe`, `vivaldi.exe`, `opera.exe`, `arc.exe`, `chromium.exe`, `thorium.exe`, `firefox.exe`, `zen.exe`, `librewolf.exe`, `floorp.exe`, `waterfox.exe`, `thunderbird.exe`):** Chromium splits adjacent repeated characters (e.g., `rr`) into separate chunks with a `3 ms` pause (`build_chromium_split_chunks`), applies a `12 ms` gap after `VK_BACK` (with hardware scan code `0x0E`), and uses `drop_completion` when there is no trailing space. Gecko (`MozillaWindowClass`) uses direct `SendInput` without `EM_REPLACESEL`.
  - **Electron / CEF / WebView2 Apps (`Chrome_WidgetWin_*` / `Chrome_RenderWidgetHostHWND` and hosts such as `antigravity.exe`, `olk.exe` New Outlook, `ms-teams.exe`, `notion.exe`, `figma.exe`, `claude.exe`, `chatgpt.exe`, `postman.exe`, `linear.exe`, `spotify.exe`, `discord.exe`, `slack.exe`):** Disable `EM_REPLACESEL` and `drop_completion`, keep `split_chromium_repeats` and the `12 ms` delete gap (and focus on child windows such as `Intermediate D3D Window` preserves the Chromium classification).
  - **Canvas / Heavy Web Editors Across All Browsers (detected strictly in RAM from tab title):** Google Docs / Sheets / Slides (English and Persian UI titles: `اسناد Google`, `کاربرگ‌های Google`, `اسلایدهای Google`, `گوگل داکس`), Microsoft Office Online (`.docx`/`.pptx`/`Microsoft Word`/`PowerPoint`/`OneNote`), Canva, Figma, Miro, and Excalidraw receive `slow_web_editor` pacing (`18 ms` pre-delete settle + `4 ms` per-`VK_BACK` pacing + `25 ms` post-delete gap, no `drop_completion`). *(Auto-fix on `Enter` is intentionally deferred to Phase 2 `Enter Guard` to avoid accidental chat/form submission.)*
  - **Microsoft Office (`winword.exe`, `outlook.exe`, `powerpnt.exe`, `onenote.exe`) & Spreadsheets (`excel.exe`, `scalc.exe`):** Office uses `word_prepare_layout` to post `WM_INPUTLANGCHANGEREQUEST` before injecting text; spreadsheets disable `AutoFix` so formulas remain untouched.
  - **Terminals & Code IDEs (`wt.exe`, `windowsterminal.exe`, `powershell.exe`, `pwsh.exe`, `putty.exe`, `tabby.exe`, `alacritty.exe`, `wezterm-gui.exe`, `termius.exe`, `wsl.exe`, window classes `ConsoleWindowClass`/`CASCADIA_HOSTING_WINDOW_CLASS`/`xterm-helper-textarea`, and IDEs `code.exe`, `code-insiders.exe`, `devenv.exe`, JetBrains suite, `sublime_text.exe`, `zed.exe`):** Both `AutoFix` and `Tab` popup are disabled so code and CLI commands are never disrupted. In AI chat hosts like `antigravity.exe`, auto-switching stays active in chat inputs and turns off only inside embedded terminals (`xterm-helper-textarea`).
  - **Privacy & Remote Control (`HARD_EXCLUDE_PATTERNS`):** Password managers and crypto wallets (`keepass*`, `1password`, `bitwarden`, `nordpass`, `keeper`, `authy`, `exodus`, `electrum`, `ledger`, `trezor`, etc.) and remote/VM tools (`mstsc`, `vmware`, `virtualbox`, `vmconnect`, `qemu`, `anydesk`, `teamviewer`, `rustdesk`, `vncviewer`, `moonlight`, `scrcpy`, `citrix`, etc.) are hard-excluded.
  - **File Dialogs (`#32770`):** Enforces `1000 ms` grace suppression upon opening and disables `AutoFix`.
  - **Telegram Desktop / Qt:** Fake `≤ 2 px` caret rects (notably at `200%` DPI) are rejected by `filter_caret_rect`.
  - **WinUI3 `FocusInWindow` & Chromium `ComboOfItem`:** Excluded from UIA `TextPattern` caret probing to avoid app crashes/hangs.

---

## 5. Interpreting Benchmarks Correctly

Three distinct measurements exist and must not be conflated:

1. **`KeyGate::evaluate` (in `crates/platform-win`):** Pure lock-free atomic hot-path decision on a raw event (`avg = 0.068 µs`, `p99 = 0.100 µs` over `200,000` Release iterations; ceiling `≤ 6.5 µs`). Excludes OS hook dispatch overhead, `GetTickCount64()`, channel `try_send`, and `CallNextHookEx`.
2. **Full `WH_KEYBOARD_LL` Callback:** Includes `KeyGate::evaluate` plus Windows dispatch overhead, reading `KBDLLHOOKSTRUCT`, `GetTickCount64()`, non-blocking `crossbeam_channel::try_send`, and `CallNextHookEx`. Contains zero I/O, zero UIA, zero `GetWindowTextW`, zero `Mutex`, and zero heap allocations.
3. **`akl bench --iters 200000` (offline):** Worker-thread word detection pipeline (`Detector::detect_events`: decode + normalizer + hard guards + FST + supplements) (`avg = 1.492 µs`, `p50 = 1.200 µs`, `p95 = 2.900 µs`, `p99 = 4.000 µs`; ceilings `avg ≤ 6.5 µs`, `p99 ≤ 20.0 µs`).

---

## 6. Privacy Guarantees

- **Zero Network Calls:** No networking or telemetry code exists anywhere in the workspace.
- **Zero Raw Keystroke Logging:** No typed character, word, or window title is ever written to disk or console.
- **Memory Zeroization & Locking:** `DecodedPair`, `TabOffer`, clipboard buffers, and `WordBuffer` use `Zeroize`/`ZeroizeOnDrop`, and both fixed slices of `WordBuffer` are pinned via `VirtualLock` at runtime start and unlocked via `VirtualUnlock` on exit.
- **Flag-Only UIA:** `UiaWorkerHandle` queries only `CurrentIsPassword`, `CurrentClassName` (solely compared against `"xterm-helper-textarea"`), and `BoundingRectangle` (for `pwhint` placement), and never calls `ValuePattern` or `TextPattern.GetText`.
- **Zero-Keystroke `pwhint`:** Displays strictly `"FA"`, `"EN"`, `"FA · CAPS"`, or `"EN · CAPS"` with `WS_EX_TRANSPARENT | WS_EX_NOACTIVATE` so it never steals focus or clicks.
- **Safe Clipboard & `SeedTracker`:** Manual selection conversion protects clipboard data with `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory`, `CanUploadToCloudClipboard` (`DWORD 0`), and `GetClipboardSequenceNumber` checks inside the open clipboard lock. `SeedTracker` checks BIP-0039 words using a zeroized stack `[u8; 8]` buffer without retaining any user words (4 consecutive words → active shield and `60 s` persistence veto).
- **Secret Veto in `ExceptionStore`:** High-entropy tokens, secrets, terminal inputs, and mixed-case/all-caps tokens are never auto-persisted.

---

## 7. Live 8-App Windows QA Checklist

> Designed for manual execution on Windows 10/11 (including high-DPI scaling) and intentionally left unchecked until run on a live Windows desktop.

- [ ] **1. Windows 11 Notepad (`RichEditD2DPT`)**
  - Type `sghl ` (EN→FA) with no dropped or transposed characters; verify `Shift+Backspace` Undo and `HKL` restoration.
  - Type `fBi ` and accept with `Tab` (verify `Tab` leaves no stray tab character or orphaned key-up).
  - Verify classic Notepad (`Edit`) on Windows 10 if available (`EM_REPLACESEL`).
- [ ] **2. Google Chrome / Microsoft Edge (+ Password Field & `pwhint`)**
  - Type words with repeated letters (e.g., `bookkeeper` / `hello` / `ممنون`) with zero dropped characters during injection.
  - Focus an `<input type="password">`: verify immediate `pwhint` pill showing only `"EN"`/`"FA"`, updating live on `CapsLock` and `Alt+Shift`.
  - Verify zero focus stealing, click-through (`WS_EX_TRANSPARENT`) on `pwhint`, and immediate hide on leaving the password field or entering fullscreen.
- [ ] **3. Telegram Desktop (Fake `≤ 2 px` Caret at `200%` DPI)**
  - At `200%` display scaling, type `fBi ` and verify the `Tab` popup does not appear at `(0, 0)` or on a bogus `2 px` caret, and right-aligns to the caret in RTL.
  - Verify unread counters in the window title (`(3) Telegram`) are stripped strictly in RAM without interfering.
- [ ] **4. WhatsApp WinUI3**
  - Verify UI stability without hangs/crashes under the `FocusInWindow` guard.
  - Type `sghl `, `]x,vd `, and `ldBo,hl ` (`می‌خوام`) and verify ZWNJ and RTL preservation.
- [ ] **5. Microsoft Word (`winword.exe`)**
  - Verify `word_prepare_layout` when converting `sghl ` and continuing in Persian (first subsequent letter must not type in English).
  - Verify `Ctrl+Shift+Space` on a multi-word selection and confirm nothing enters `Win+V` clipboard history.
- [ ] **6. Obsidian (Electron)**
  - Type in the Markdown editor (verify repeated letters are intact and two consecutive `Shift+Backspace` Undos revert cleanly).
  - Verify `api`, `github`, `sdk`, `cfg`, and `svg` never falsely `AutoFix` from EN→FA.
- [ ] **7. VS Code + Integrated Terminal (`xterm-helper-textarea`)**
  - Verify `AutoFix` and `Tab` popup stay disabled in both the editor and embedded terminal (`xterm-helper-textarea`), with no false `pwhint`.
  - Test manual `Ctrl+Shift+Space` on a **real selection** and with **no selection** (`vscode-editor-data` with `isFromEmptySelection: true` must never replace the whole line).
- [ ] **8. Windows Terminal (`wt.exe`)**
  - Type 2- and 3-letter commands (`ls`, `cd`, `git`, `sdk`, `cfg`, `sghl`) with zero `AutoFix`, zero `Tab` popup, and zero false `pwhint`.
  - Verify manual `Ctrl+Shift+Space` / `Pause` / `Ctrl+Break` operates only on real selections, and `Ctrl+Alt+P` pauses/resumes cleanly.
- [ ] **Additional System Checks:** Restart `explorer.exe` (tray icon restored via `TaskbarCreated`), press `AltGr+P` (must not trigger Pause), and test `Log out / Shutdown` (`WM_QUERYENDSESSION`).
