use engine::{AppKind, AppProfile};
use std::sync::atomic::{AtomicU64, Ordering};

pub const RECENT_EXE_CAP: usize = 6;

const SHELL_OR_SELF_EXES: &[&str] = &[
    "akl-tray.exe",
    "explorer.exe",
    "dwm.exe",
    "shellexperiencehost.exe",
    "searchhost.exe",
    "startmenuexperiencehost.exe",
    "lockapp.exe",
    "textinputhost.exe",
    "applicationframehost.exe",
];

const HARD_EXCLUDE_PATTERNS: &[&str] = &[
    "keepass",
    "keepassxc",
    "1password",
    "bitwarden",
    "lastpass",
    "dashlane",
    "enpass",
    "protonpass",
    "mstsc",
    "msrdc",
    "vmware",
    "virtualbox",
    "anydesk",
    "teamviewer",
    "rustdesk",
    "parsec",
];

const TERMINAL_OR_IDE_EXES: &[&str] = &[
    "wt.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "conhost.exe",
    "mintty.exe",
    "alacritty.exe",
    "wezterm-gui.exe",
    "code.exe",
    "devenv.exe",
];

const CHROMIUM_EXES: &[&str] = &["chrome.exe", "msedge.exe", "brave.exe", "obsidian.exe"];

const CHAT_EXES: &[&str] = &[
    "telegram.exe",
    "whatsapp.exe",
    "whatsapp.root.exe",
    "discord.exe",
    "slack.exe",
];

#[inline]
fn exe_basename(exe: &str) -> &str {
    exe.rsplit(['\\', '/']).next().unwrap_or(exe)
}

/// Strips leading unread notification counters such as `"(3) "` or `"(99+) "` from window titles
/// without allocating. Non-numeric parenthesized prefixes like `"(Draft) "` are preserved.
pub fn strip_unread_badge(title: &str) -> &str {
    let mut rest = title;
    loop {
        let trimmed = rest.trim_start();
        let Some(after_open) = trimmed.strip_prefix('(') else {
            break;
        };
        let Some(close_idx) = after_open.find(')') else {
            break;
        };
        let inside = &after_open[..close_idx];
        let digits_part = inside.strip_suffix('+').unwrap_or(inside);
        let has_digit = digits_part
            .chars()
            .any(|c| c.is_ascii_digit() || matches!(c, '۰'..='۹'));
        let valid_chars = digits_part
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '۰'..='۹' | ',' | '.'));
        if !has_digit || !valid_chars {
            break;
        }
        let after_close = &after_open[close_idx + 1..];
        let next = after_close.trim_start();
        if next.len() == after_close.len() {
            // Require separating whitespace after `)` so titles like `(2)foo` aren't clipped.
            break;
        }
        rest = next;
    }
    rest
}

/// Returns `true` for `akl-tray.exe` and Windows shell/host processes that should never appear
/// in `RecentExeRing`.
pub fn is_shell_or_self_exe(exe_lower: &str) -> bool {
    let base = exe_basename(exe_lower);
    SHELL_OR_SELF_EXES
        .iter()
        .any(|s| base.eq_ignore_ascii_case(s))
}

fn matches_extra_excluded(exe_base_lower: &str, extra_excluded: &[String]) -> bool {
    let stem = exe_base_lower
        .strip_suffix(".exe")
        .unwrap_or(exe_base_lower);
    extra_excluded.iter().any(|raw| {
        let pat = raw.trim().to_ascii_lowercase();
        !pat.is_empty() && (exe_base_lower == pat || stem == pat)
    })
}

/// In-RAM detection of Google Docs / Sheets / Slides tabs inside Chromium browsers
/// (zero storage or logging of window titles).
#[inline]
pub fn is_google_docs_title(title_clean: &str) -> bool {
    let lower = title_clean.to_ascii_lowercase();
    lower.contains("google docs")
        || lower.contains("google sheets")
        || lower.contains("google slides")
}

/// Classifies a foreground/focused process and window into an `AppProfile`.
/// `title_in_ram` is stripped via `strip_unread_badge` strictly in RAM (never logged or stored).
pub fn classify_process_and_window(
    exe_lower: &str,
    class_name: &str,
    title_in_ram: &str,
    is_fullscreen_game: bool,
    extra_excluded: &[String],
) -> AppProfile {
    let title_clean = strip_unread_badge(title_in_ram);

    if is_fullscreen_game {
        return AppProfile::for_kind(AppKind::Excluded);
    }

    let exe = exe_basename(exe_lower).to_ascii_lowercase();

    if matches_extra_excluded(&exe, extra_excluded)
        || HARD_EXCLUDE_PATTERNS.iter().any(|pat| exe.contains(pat))
    {
        return AppProfile::for_kind(AppKind::Excluded);
    }

    if class_name == "#32770" {
        return AppProfile::for_kind(AppKind::FileDialog);
    }

    if class_name.eq_ignore_ascii_case("xterm-helper-textarea")
        || TERMINAL_OR_IDE_EXES.iter().any(|t| exe == *t)
    {
        return AppProfile::for_kind(AppKind::TerminalOrIde);
    }

    if exe == "excel.exe" {
        return AppProfile::for_kind(AppKind::Spreadsheet);
    }

    if exe == "notepad.exe" && class_name.eq_ignore_ascii_case("RichEditD2DPT") {
        return AppProfile::for_kind(AppKind::NotepadWin11);
    }

    if CHROMIUM_EXES.iter().any(|c| exe == *c) {
        if is_google_docs_title(title_clean) {
            return AppProfile::google_docs();
        }
        return AppProfile::for_kind(AppKind::Chromium);
    }

    if exe == "winword.exe" {
        return AppProfile::for_kind(AppKind::Word);
    }

    if CHAT_EXES.iter().any(|c| exe == *c) {
        return AppProfile::for_kind(AppKind::Chat);
    }

    AppProfile::for_kind(AppKind::Standard)
}

/// Deduplicated most-recent-first ring of up to 6 non-shell, non-excluded executables for the tray
/// "Exclude Recent App" menu.
#[derive(Debug, Clone, Default)]
pub struct RecentExeRing {
    items: Vec<String>,
}

impl RecentExeRing {
    pub fn new() -> Self {
        Self {
            items: Vec::with_capacity(RECENT_EXE_CAP),
        }
    }

    pub fn record(&mut self, exe_lower: &str, profile: &AppProfile) {
        if profile.kind == AppKind::Excluded {
            return;
        }
        let base = exe_basename(exe_lower).trim();
        if base.is_empty() || is_shell_or_self_exe(base) {
            return;
        }
        let normalized = base.to_ascii_lowercase();
        if let Some(pos) = self.items.iter().position(|existing| *existing == normalized) {
            self.items.remove(pos);
        }
        self.items.insert(0, normalized);
        self.items.truncate(RECENT_EXE_CAP);
    }

    pub fn items(&self) -> &[String] {
        &self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordFlag {
    Safe = 0,
    Password = 1,
    Pending = 2,
}

impl PasswordFlag {
    #[inline]
    fn from_bits(bits: u64) -> Self {
        match bits & FLAG_MASK {
            0 => Self::Safe,
            1 => Self::Password,
            _ => Self::Pending,
        }
    }
}

const FLAG_MASK: u64 = 0b11;
const TERMINAL_BIT: u64 = 1 << 2;
const GEN_SHIFT: u32 = 3;

#[inline]
fn pack_state(generation: u64, flag: PasswordFlag, is_terminal: bool) -> u64 {
    (generation << GEN_SHIFT)
        | if is_terminal { TERMINAL_BIT } else { 0 }
        | (flag as u64 & FLAG_MASK)
}

#[inline]
fn unpack_gen(packed: u64) -> u64 {
    packed >> GEN_SHIFT
}

/// Lock-free fail-closed focus safety state shared between hooks, workers, and UIA.
///
/// Packs `(generation: 61b, is_terminal_element: 1b, PasswordFlag: 2b)` into a single `AtomicU64`
/// so focus invalidation and generation-checked resolution are linearizable without a `Mutex` or
/// torn-store races. `is_terminal_element` stays strictly separate from `PasswordFlag` and never
/// triggers `pwhint`.
pub struct FocusSafetyState {
    packed: AtomicU64,
}

impl FocusSafetyState {
    pub fn new() -> Self {
        Self {
            packed: AtomicU64::new(pack_state(1, PasswordFlag::Pending, false)),
        }
    }

    #[inline]
    pub fn flag(&self) -> PasswordFlag {
        PasswordFlag::from_bits(self.packed.load(Ordering::Acquire))
    }

    #[inline]
    pub fn generation(&self) -> u64 {
        unpack_gen(self.packed.load(Ordering::Acquire))
    }

    /// Returns `true` when focus safety is `Pending` or positively `Password` (fail-closed).
    #[inline]
    pub fn is_protected(&self) -> bool {
        !matches!(self.flag(), PasswordFlag::Safe)
    }

    /// Separate from `PasswordFlag`: `true` when the focused UIA element is `xterm-helper-textarea`.
    #[inline]
    pub fn is_terminal_element(&self) -> bool {
        (self.packed.load(Ordering::Acquire) & TERMINAL_BIT) != 0
    }

    /// Atomically bumps generation, resets state to fail-closed `Pending`, clears
    /// `is_terminal_element`, and returns the new generation for immediate UIA dispatch.
    pub fn mark_pending_focus_change(&self) -> u64 {
        let mut cur = self.packed.load(Ordering::Acquire);
        loop {
            let next_gen = unpack_gen(cur).wrapping_add(1);
            let next = pack_state(next_gen, PasswordFlag::Pending, false);
            match self
                .packed
                .compare_exchange_weak(cur, next, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return next_gen,
                Err(actual) => cur = actual,
            }
        }
    }

    /// Applies a UIA result only if `generation` matches the current generation (rejecting stale
    /// or mismatched updates).
    pub fn set_resolved(&self, generation: u64, flag: PasswordFlag, is_xterm: bool) {
        let mut cur = self.packed.load(Ordering::Acquire);
        loop {
            if unpack_gen(cur) != generation {
                return;
            }
            let next = pack_state(generation, flag, is_xterm);
            match self
                .packed
                .compare_exchange_weak(cur, next, Ordering::AcqRel, Ordering::Acquire)
            {
                Ok(_) => return,
                Err(actual) => cur = actual,
            }
        }
    }
}

impl Default for FocusSafetyState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strip_unread_badge_and_recent_exe_filters_shell_and_self() {
        assert_eq!(strip_unread_badge("(3) WhatsApp"), "WhatsApp");
        assert_eq!(strip_unread_badge("(12) Telegram"), "Telegram");
        assert_eq!(strip_unread_badge("(99+) Discord"), "Discord");
        assert_eq!(strip_unread_badge("(1,234) Gmail"), "Gmail");
        assert_eq!(strip_unread_badge("  (2) Slack"), "Slack");
        assert_eq!(strip_unread_badge("(2) (5) Multi"), "Multi");
        assert_eq!(strip_unread_badge("(۳) تلگرام"), "تلگرام");
        assert_eq!(
            strip_unread_badge("(Draft) Document.docx"),
            "(Draft) Document.docx"
        );
        assert_eq!(strip_unread_badge("(2)NoSpace"), "(2)NoSpace");
        assert_eq!(strip_unread_badge("Plain Title"), "Plain Title");
        assert_eq!(strip_unread_badge(""), "");

        let shell_and_self = [
            "akl-tray.exe",
            "explorer.exe",
            "dwm.exe",
            "shellexperiencehost.exe",
            "searchhost.exe",
            "startmenuexperiencehost.exe",
            "lockapp.exe",
            "textinputhost.exe",
            "applicationframehost.exe",
        ];
        for exe in shell_and_self {
            assert!(is_shell_or_self_exe(exe), "expected {exe} to be filtered");
        }
        assert!(is_shell_or_self_exe(r"C:\Windows\explorer.exe"));
        assert!(!is_shell_or_self_exe("notepad.exe"));
        assert!(!is_shell_or_self_exe("chrome.exe"));

        let mut ring = RecentExeRing::new();
        let std_profile = AppProfile::for_kind(AppKind::Standard);
        let excl_profile = AppProfile::for_kind(AppKind::Excluded);

        for exe in shell_and_self {
            ring.record(exe, &std_profile);
        }
        ring.record("keepassxc.exe", &excl_profile);
        ring.record("", &std_profile);
        assert!(ring.is_empty());

        for exe in [
            "app1.exe", "app2.exe", "app3.exe", "app4.exe", "app5.exe", "app6.exe", "app7.exe",
        ] {
            ring.record(exe, &std_profile);
        }
        assert_eq!(ring.len(), RECENT_EXE_CAP);
        assert_eq!(
            ring.items(),
            &[
                "app7.exe", "app6.exe", "app5.exe", "app4.exe", "app3.exe", "app2.exe"
            ]
        );

        // Re-recording an existing item moves it to the front without duplicating.
        ring.record("app3.exe", &std_profile);
        assert_eq!(ring.len(), RECENT_EXE_CAP);
        assert_eq!(
            ring.items(),
            &[
                "app3.exe", "app7.exe", "app6.exe", "app5.exe", "app4.exe", "app2.exe"
            ]
        );
    }

    #[test]
    fn test_classify_process_and_window_profiles_notepad_chrome_xterm_rdp_pm_and_file_dialog() {
        let extra = vec!["CustomSecretApp.exe".to_owned(), "mytool".to_owned()];

        let hard_excluded = [
            "keepass.exe",
            "keepassxc.exe",
            "1password.exe",
            "bitwarden.exe",
            "lastpass.exe",
            "dashlane.exe",
            "enpass.exe",
            "protonpass.exe",
            "mstsc.exe",
            "msrdc.exe",
            "vmware.exe",
            "vmware-vmx.exe",
            "virtualbox.exe",
            "anydesk.exe",
            "teamviewer.exe",
            "rustdesk.exe",
            "parsec.exe",
            "customsecretapp.exe",
            "mytool.exe",
        ];
        for exe in hard_excluded {
            let prof = classify_process_and_window(exe, "Edit", "Title", false, &extra);
            assert_eq!(prof.kind, AppKind::Excluded, "expected Excluded for {exe}");
            assert!(!prof.allow_auto_fix);
            assert!(!prof.allow_tab_popup);
        }

        // Password manager dialog stays Excluded even if class is #32770.
        assert_eq!(
            classify_process_and_window("keepassxc.exe", "#32770", "Unlock", false, &[]).kind,
            AppKind::Excluded
        );

        // Fullscreen game overrides everything.
        assert_eq!(
            classify_process_and_window("chrome.exe", "Chrome_WidgetWin_1", "Game", true, &[])
                .kind,
            AppKind::Excluded
        );

        // #32770 -> FileDialog.
        assert_eq!(
            classify_process_and_window("notepad.exe", "#32770", "Save As", false, &[]).kind,
            AppKind::FileDialog
        );

        // Terminals, IDEs, Spreadsheets, and xterm-helper-textarea.
        for exe in [
            "wt.exe",
            "cmd.exe",
            "powershell.exe",
            "pwsh.exe",
            "conhost.exe",
            "mintty.exe",
            "alacritty.exe",
            "wezterm-gui.exe",
            "code.exe",
            "devenv.exe",
        ] {
            let prof = classify_process_and_window(exe, "AnyClass", "Title", false, &[]);
            assert_eq!(
                prof.kind,
                AppKind::TerminalOrIde,
                "expected TerminalOrIde for {exe}"
            );
            assert!(!prof.allow_auto_fix);
            assert!(!prof.allow_tab_popup);
        }
        assert_eq!(
            classify_process_and_window("excel.exe", "XLMAIN", "Book1", false, &[]).kind,
            AppKind::Spreadsheet
        );
        assert_eq!(
            classify_process_and_window(
                "custom-electron.exe",
                "xterm-helper-textarea",
                "Shell",
                false,
                &[]
            )
            .kind,
            AppKind::TerminalOrIde
        );

        // Win11 Notepad (RichEditD2DPT) vs classic Edit.
        let win11_np =
            classify_process_and_window("notepad.exe", "RichEditD2DPT", "Untitled", false, &[]);
        assert_eq!(win11_np.kind, AppKind::NotepadWin11);
        assert!(win11_np.notepad_d2d_pacing);
        assert!(!win11_np.use_em_replace);

        let win10_np = classify_process_and_window("notepad.exe", "Edit", "Untitled", false, &[]);
        assert_eq!(win10_np.kind, AppKind::Standard);
        assert!(win10_np.use_em_replace);

        // Chromium family (including Electron apps such as Obsidian).
        for exe in ["chrome.exe", "msedge.exe", "brave.exe", "obsidian.exe"] {
            let prof = classify_process_and_window(
                exe,
                "Chrome_WidgetWin_1",
                "(3) WhatsApp Web",
                false,
                &[],
            );
            assert_eq!(prof.kind, AppKind::Chromium, "expected Chromium for {exe}");
            assert!(prof.split_chromium_repeats);
            assert!(prof.drop_completion);
        }

        // Word.
        let word = classify_process_and_window("winword.exe", "OpusApp", "Doc1", false, &[]);
        assert_eq!(word.kind, AppKind::Word);
        assert!(word.word_prepare_layout);

        // Google Docs inside Chrome gets slow_web_editor pacing and drop_completion = false.
        let gdocs = classify_process_and_window(
            "chrome.exe",
            "Chrome_WidgetWin_1",
            "Untitled document - Google Docs - Google Chrome",
            false,
            &[],
        );
        assert_eq!(gdocs.kind, AppKind::Chromium);
        assert!(gdocs.slow_web_editor);
        assert!(!gdocs.drop_completion);
        assert!(gdocs.split_chromium_repeats);
    }

    #[test]
    fn test_focus_safety_state_fails_closed_rejects_stale_gen_and_separates_terminal_flag() {
        let state = FocusSafetyState::new();
        // Starts fail-closed (Pending).
        assert_eq!(state.flag(), PasswordFlag::Pending);
        assert!(state.is_protected());
        assert!(!state.is_terminal_element());

        let g1 = state.generation();
        let g2 = state.mark_pending_focus_change();
        assert!(g2 > g1);
        assert_eq!(state.flag(), PasswordFlag::Pending);
        assert!(state.is_protected());

        // Stale generation is ignored.
        state.set_resolved(g1, PasswordFlag::Safe, false);
        assert_eq!(state.flag(), PasswordFlag::Pending);
        assert!(state.is_protected());

        // Terminal element resolves Safe (never triggers password flag / pwhint) while setting is_terminal_element.
        state.set_resolved(g2, PasswordFlag::Safe, true);
        assert_eq!(state.flag(), PasswordFlag::Safe);
        assert!(!state.is_protected());
        assert!(state.is_terminal_element());

        // New focus change resets both to Pending and false.
        let g3 = state.mark_pending_focus_change();
        assert!(g3 > g2);
        assert_eq!(state.flag(), PasswordFlag::Pending);
        assert!(state.is_protected());
        assert!(!state.is_terminal_element());

        // Password resolution marks protected without setting terminal flag.
        state.set_resolved(g3, PasswordFlag::Password, false);
        assert_eq!(state.flag(), PasswordFlag::Password);
        assert!(state.is_protected());
        assert!(!state.is_terminal_element());

        // Stale safe update for g2 cannot unmask g3 password state.
        state.set_resolved(g2, PasswordFlag::Safe, false);
        assert_eq!(state.flag(), PasswordFlag::Password);
        assert!(state.is_protected());

        // Future bogus generation is also ignored.
        state.set_resolved(g3 + 99, PasswordFlag::Safe, false);
        assert_eq!(state.flag(), PasswordFlag::Password);
        assert!(state.is_protected());
    }
}
