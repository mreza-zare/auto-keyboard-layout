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
    // Password managers, authenticators, and crypto wallets.
    "keepass",
    "keepassxc",
    "1password",
    "bitwarden",
    "lastpass",
    "dashlane",
    "enpass",
    "protonpass",
    "nordpass",
    "roboform",
    "keeper",
    "vaultwarden",
    "buttercup",
    "authy",
    "exodus",
    "electrum",
    "ledger",
    "trezor",
    // Remote desktop, VNC, VMs, screen-sharing, and device mirroring.
    "mstsc",
    "msrdc",
    "vmware",
    "virtualbox",
    "vmconnect",
    "qemu",
    "anydesk",
    "teamviewer",
    "rustdesk",
    "parsec",
    "vncviewer",
    "tvnviewer",
    "tightvnc",
    "realvnc",
    "ultravnc",
    "nomachine",
    "nxplayer",
    "moonlight",
    "splashtop",
    "ammyy",
    "supremo",
    "scrcpy",
    "wfica32",
    "citrix",
];

const TERMINAL_OR_IDE_EXES: &[&str] = &[
    // Terminals, shells, and SSH clients.
    "wt.exe",
    "windowsterminal.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "conhost.exe",
    "mintty.exe",
    "alacritty.exe",
    "wezterm-gui.exe",
    "hyper.exe",
    "tabby.exe",
    "kitty.exe",
    "rio.exe",
    "ghostty.exe",
    "putty.exe",
    "mobaxterm.exe",
    "securecrt.exe",
    "xshell.exe",
    "termius.exe",
    "bash.exe",
    "wsl.exe",
    "ubuntu.exe",
    "git-bash.exe",
    "cmder.exe",
    "conemu.exe",
    "conemu64.exe",
    // Dedicated code IDEs and modal editors.
    "code.exe",
    "code-insiders.exe",
    "devenv.exe",
    "idea64.exe",
    "pycharm64.exe",
    "webstorm64.exe",
    "clion64.exe",
    "rustrover64.exe",
    "goland64.exe",
    "rider64.exe",
    "phpstorm64.exe",
    "datagrip64.exe",
    "studio64.exe",
    "eclipse.exe",
    "sublime_text.exe",
    "nvim-qt.exe",
    "gvim.exe",
    "emacs.exe",
    "zed.exe",
];

const CHROMIUM_EXES: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "brave.exe",
    "vivaldi.exe",
    "opera.exe",
    "opera_gx.exe",
    "arc.exe",
    "chromium.exe",
    "thorium.exe",
    "obsidian.exe",
];

const GECKO_BROWSER_EXES: &[&str] = &[
    "firefox.exe",
    "librewolf.exe",
    "waterfox.exe",
    "zen.exe",
    "floorp.exe",
    "mullvadbrowser.exe",
    "thunderbird.exe",
];

const WEBVIEW2_OR_ELECTRON_EXES: &[&str] = &[
    "antigravity.exe",
    "olk.exe",
    "ms-teams.exe",
    "teams.exe",
    "notion.exe",
    "figma.exe",
    "claude.exe",
    "chatgpt.exe",
    "postman.exe",
    "linear.exe",
    "spotify.exe",
];

const OFFICE_WORD_EXES: &[&str] = &[
    "winword.exe",
    "outlook.exe",
    "powerpnt.exe",
    "onenote.exe",
];

const SPREADSHEET_EXES: &[&str] = &["excel.exe", "scalc.exe"];

const CHAT_EXES: &[&str] = &[
    "telegram.exe",
    "whatsapp.exe",
    "whatsapp.root.exe",
    "discord.exe",
    "slack.exe",
    "bale.exe",
    "eitaa.exe",
    "rubika.exe",
    "soroush.exe",
    "viber.exe",
    "signal.exe",
];

const CHROMIUM_CHAT_EXES: &[&str] = &["discord.exe", "slack.exe", "signal.exe"];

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

#[inline]
fn contains_ascii_case_insensitive(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || h.len() < n.len() {
        return false;
    }
    let first = n[0].to_ascii_lowercase();
    let end = h.len() - n.len();
    for i in 0..=end {
        if h[i].to_ascii_lowercase() == first && h[i..i + n.len()].eq_ignore_ascii_case(n) {
            return true;
        }
    }
    false
}

#[inline]
fn strip_exe_suffix(name: &str) -> &str {
    if name.len() >= 4 && name[name.len() - 4..].eq_ignore_ascii_case(".exe") {
        &name[..name.len() - 4]
    } else {
        name
    }
}

fn matches_extra_excluded(exe_base: &str, extra_excluded: &[String]) -> bool {
    let stem = strip_exe_suffix(exe_base);
    extra_excluded.iter().any(|raw| {
        let pat = raw.trim();
        !pat.is_empty() && (exe_base.eq_ignore_ascii_case(pat) || stem.eq_ignore_ascii_case(pat))
    })
}

/// Zero-allocation in-RAM detection of canvas / heavy virtualized web editors inside Chromium or
/// Gecko browsers (Google Docs / Sheets / Slides in EN or FA UI, Microsoft Office Online, Canva,
/// Figma, Miro, Excalidraw). Zero storage or logging of window titles.
#[inline]
pub fn is_slow_web_editor_title(title_clean: &str) -> bool {
    contains_ascii_case_insensitive(title_clean, "google docs")
        || contains_ascii_case_insensitive(title_clean, "google sheets")
        || contains_ascii_case_insensitive(title_clean, "google slides")
        || title_clean.contains("اسناد Google")
        || title_clean.contains("کاربرگ‌های Google")
        || title_clean.contains("اسلایدهای Google")
        || title_clean.contains("گوگل داکس")
        || contains_ascii_case_insensitive(title_clean, ".docx")
        || contains_ascii_case_insensitive(title_clean, ".pptx")
        || contains_ascii_case_insensitive(title_clean, "microsoft word")
        || contains_ascii_case_insensitive(title_clean, "powerpoint")
        || contains_ascii_case_insensitive(title_clean, "onenote")
        || contains_ascii_case_insensitive(title_clean, " - canva")
        || title_clean.contains(" – Figma")
        || contains_ascii_case_insensitive(title_clean, " - figma")
        || contains_ascii_case_insensitive(title_clean, " - miro")
        || contains_ascii_case_insensitive(title_clean, "excalidraw")
}

/// Backward-compatible alias for `is_slow_web_editor_title`.
#[inline]
pub fn is_google_docs_title(title_clean: &str) -> bool {
    is_slow_web_editor_title(title_clean)
}

/// Returns `true` for Chromium / Electron / CEF / WebView2 window classes (`Chrome_WidgetWin_*`
/// and `Chrome_RenderWidgetHostHWND`).
#[inline]
pub fn is_chromium_window_class(class_name: &str) -> bool {
    const PREFIX: &str = "chrome_widgetwin_";
    let is_widget_win = class_name.len() >= PREFIX.len()
        && class_name
            .get(..PREFIX.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(PREFIX));
    is_widget_win || class_name.eq_ignore_ascii_case("Chrome_RenderWidgetHostHWND")
}

/// Returns `true` for Gecko / Firefox / Zen / Thunderbird window classes.
#[inline]
pub fn is_gecko_window_class(class_name: &str) -> bool {
    class_name.eq_ignore_ascii_case("MozillaWindowClass")
}

/// Returns `true` for known terminal / console window classes.
#[inline]
pub fn is_terminal_window_class(class_name: &str) -> bool {
    class_name.eq_ignore_ascii_case("xterm-helper-textarea")
        || class_name.eq_ignore_ascii_case("ConsoleWindowClass")
        || class_name.eq_ignore_ascii_case("CASCADIA_HOSTING_WINDOW_CLASS")
        || class_name.eq_ignore_ascii_case("mintty")
        || class_name.eq_ignore_ascii_case("PuTTY")
        || class_name.eq_ignore_ascii_case("VirtualConsoleClass")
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

    let exe = exe_basename(exe_lower);

    if matches_extra_excluded(exe, extra_excluded)
        || HARD_EXCLUDE_PATTERNS
            .iter()
            .any(|pat| contains_ascii_case_insensitive(exe, pat))
    {
        return AppProfile::for_kind(AppKind::Excluded);
    }

    if class_name == "#32770" {
        return AppProfile::for_kind(AppKind::FileDialog);
    }

    if is_terminal_window_class(class_name)
        || TERMINAL_OR_IDE_EXES
            .iter()
            .any(|t| exe.eq_ignore_ascii_case(t))
    {
        return AppProfile::for_kind(AppKind::TerminalOrIde);
    }

    if SPREADSHEET_EXES
        .iter()
        .any(|s| exe.eq_ignore_ascii_case(s))
    {
        return AppProfile::for_kind(AppKind::Spreadsheet);
    }

    if exe.eq_ignore_ascii_case("notepad.exe") && class_name.eq_ignore_ascii_case("RichEditD2DPT") {
        return AppProfile::for_kind(AppKind::NotepadWin11);
    }

    if CHROMIUM_EXES.iter().any(|c| exe.eq_ignore_ascii_case(c)) {
        if is_slow_web_editor_title(title_clean) {
            return AppProfile::google_docs();
        }
        return AppProfile::for_kind(AppKind::Chromium);
    }

    if GECKO_BROWSER_EXES
        .iter()
        .any(|g| exe.eq_ignore_ascii_case(g))
        || is_gecko_window_class(class_name)
    {
        if is_slow_web_editor_title(title_clean) {
            return AppProfile::google_docs();
        }
        return AppProfile::gecko();
    }

    if OFFICE_WORD_EXES
        .iter()
        .any(|o| exe.eq_ignore_ascii_case(o))
    {
        return AppProfile::for_kind(AppKind::Word);
    }

    if CHAT_EXES.iter().any(|c| exe.eq_ignore_ascii_case(c)) {
        if CHROMIUM_CHAT_EXES
            .iter()
            .any(|c| exe.eq_ignore_ascii_case(c))
            || is_chromium_window_class(class_name)
        {
            return AppProfile::chat_chromium();
        }
        return AppProfile::for_kind(AppKind::Chat);
    }

    if WEBVIEW2_OR_ELECTRON_EXES
        .iter()
        .any(|e| exe.eq_ignore_ascii_case(e))
        || is_chromium_window_class(class_name)
    {
        if is_slow_web_editor_title(title_clean) {
            return AppProfile::google_docs();
        }
        return AppProfile::electron();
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

        // Electron / CEF / Chromium-class apps not listed in CHROMIUM_EXES (e.g. Antigravity,
        // Notion, Figma) must classify as Electron/Chromium (never Standard with EM_REPLACESEL).
        for (exe, class) in [
            ("antigravity.exe", "Chrome_WidgetWin_1"),
            ("antigravity.exe", "Chrome_RenderWidgetHostHWND"),
            ("notion.exe", "Chrome_WidgetWin_1"),
            ("figma.exe", "Chrome_WidgetWin_0"),
        ] {
            let prof = classify_process_and_window(exe, class, "Chat", false, &[]);
            assert_eq!(
                prof.kind,
                AppKind::Chromium,
                "expected Chromium/Electron for {exe} ({class})"
            );
            assert!(prof.allow_auto_fix);
            assert!(!prof.use_em_replace);
            assert!(prof.split_chromium_repeats);
            assert!(!prof.drop_completion);
            assert!(!prof.slow_web_editor);
        }

        // Google Docs inside an unlisted Chromium browser (e.g. Vivaldi) still gets slow_web_editor.
        let vivaldi_gdocs = classify_process_and_window(
            "vivaldi.exe",
            "Chrome_WidgetWin_1",
            "Draft - Google Docs - Vivaldi",
            false,
            &[],
        );
        assert_eq!(vivaldi_gdocs.kind, AppKind::Chromium);
        assert!(vivaldi_gdocs.slow_web_editor);
        assert!(!vivaldi_gdocs.use_em_replace);
        assert!(!vivaldi_gdocs.drop_completion);

        // Security & IDE precedence must hold even when the window class is Chrome_WidgetWin_1.
        assert_eq!(
            classify_process_and_window("1password.exe", "Chrome_WidgetWin_1", "Vault", false, &[])
                .kind,
            AppKind::Excluded
        );
        assert_eq!(
            classify_process_and_window("code.exe", "Chrome_WidgetWin_1", "main.rs", false, &[])
                .kind,
            AppKind::TerminalOrIde
        );
        assert_eq!(
            classify_process_and_window(
                "antigravity.exe",
                "xterm-helper-textarea",
                "Terminal",
                false,
                &[]
            )
            .kind,
            AppKind::TerminalOrIde
        );

        // Gecko browsers (Firefox, Zen, LibreWolf) skip EM_REPLACESEL and activate slow_web_editor
        // on Google Docs (EN/FA), Office Online, Canva, Figma, and Miro.
        for (exe, title, expect_slow) in [
            ("firefox.exe", "GitHub - Mozilla Firefox", false),
            ("zen.exe", "Untitled document - Google Docs - Zen Browser", true),
            ("firefox.exe", "سند بدون عنوان - اسناد Google - Mozilla Firefox", true),
            ("librewolf.exe", "Proposal.docx - Microsoft Word - LibreWolf", true),
            ("chrome.exe", "Poster - Canva - Google Chrome", true),
            ("msedge.exe", "Architecture - Miro - Microsoft Edge", true),
        ] {
            let class = if exe == "chrome.exe" || exe == "msedge.exe" {
                "Chrome_WidgetWin_1"
            } else {
                "MozillaWindowClass"
            };
            let prof = classify_process_and_window(exe, class, title, false, &[]);
            assert!(!prof.use_em_replace, "{exe} must not use EM_REPLACESEL");
            assert_eq!(
                prof.slow_web_editor, expect_slow,
                "unexpected slow_web_editor for {exe} ({title})"
            );
        }

        // Electron/WebView2 chat apps (Discord, Slack, WebView2 WhatsApp) get Chromium repeat-split
        // while keeping AppKind::Chat; native Qt Telegram keeps Chat without Chromium repeat-split.
        let discord =
            classify_process_and_window("discord.exe", "Chrome_WidgetWin_1", "General", false, &[]);
        assert_eq!(discord.kind, AppKind::Chat);
        assert!(discord.split_chromium_repeats);
        assert!(!discord.use_em_replace);

        let slack =
            classify_process_and_window("slack.exe", "Chrome_WidgetWin_1", "Slack", false, &[]);
        assert_eq!(slack.kind, AppKind::Chat);
        assert!(slack.split_chromium_repeats);

        let telegram = classify_process_and_window(
            "telegram.exe",
            "Qt5152QWindowIcon",
            "(3) Telegram",
            false,
            &[],
        );
        assert_eq!(telegram.kind, AppKind::Chat);
        assert!(!telegram.split_chromium_repeats);
        assert!(!telegram.use_em_replace);

        // New Outlook (WebView2) -> Electron; Classic Outlook / PowerPoint / OneNote -> Word;
        // LibreOffice Calc -> Spreadsheet; JetBrains / PuTTY / ConsoleWindowClass -> TerminalOrIde;
        // VNC / scrcpy / Hyper-V / crypto wallets -> Excluded.
        let new_outlook =
            classify_process_and_window("olk.exe", "Olk Host", "Inbox - Outlook", false, &[]);
        assert_eq!(new_outlook.kind, AppKind::Chromium);
        assert!(new_outlook.split_chromium_repeats);
        assert!(!new_outlook.use_em_replace);

        for office_exe in ["outlook.exe", "powerpnt.exe", "onenote.exe"] {
            let prof = classify_process_and_window(office_exe, "NetUIHWND", "Doc", false, &[]);
            assert_eq!(prof.kind, AppKind::Word);
            assert!(prof.word_prepare_layout);
        }
        assert_eq!(
            classify_process_and_window("scalc.exe", "SALFRAME", "Sheet1", false, &[]).kind,
            AppKind::Spreadsheet
        );
        for (exe, cls) in [
            ("idea64.exe", "SunAwtFrame"),
            ("pycharm64.exe", "SunAwtFrame"),
            ("putty.exe", "PuTTY"),
            ("customshell.exe", "ConsoleWindowClass"),
            ("customterm.exe", "CASCADIA_HOSTING_WINDOW_CLASS"),
        ] {
            assert_eq!(
                classify_process_and_window(exe, cls, "Work", false, &[]).kind,
                AppKind::TerminalOrIde,
                "expected TerminalOrIde for {exe} ({cls})"
            );
        }
        for excl_exe in ["vncviewer.exe", "scrcpy.exe", "vmconnect.exe", "exodus.exe", "nordpass.exe"] {
            assert_eq!(
                classify_process_and_window(excl_exe, "Any", "Any", false, &[]).kind,
                AppKind::Excluded,
                "expected Excluded for {excl_exe}"
            );
        }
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
