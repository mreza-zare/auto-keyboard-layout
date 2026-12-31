#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AppKind {
    Standard,
    Chat,
    TerminalOrIde,
    Spreadsheet,
    NotepadWin11,
    Chromium,
    Word,
    FileDialog,
    Excluded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppProfile {
    pub kind: AppKind,
    pub allow_auto_fix: bool,
    pub allow_tab_popup: bool,
    pub allow_auto_exception: bool,
    pub use_em_replace: bool,
    pub notepad_d2d_pacing: bool,
    pub split_chromium_repeats: bool,
    pub drop_completion: bool,
    pub word_prepare_layout: bool,
    pub slow_web_editor: bool,
}

impl AppProfile {
    pub fn for_kind(kind: AppKind) -> Self {
        match kind {
            AppKind::Standard => Self {
                kind,
                allow_auto_fix: true,
                allow_tab_popup: true,
                allow_auto_exception: true,
                use_em_replace: true,
                notepad_d2d_pacing: false,
                split_chromium_repeats: false,
                drop_completion: false,
                word_prepare_layout: false,
                slow_web_editor: false,
            },
            AppKind::Chat => Self {
                kind,
                allow_auto_fix: true,
                allow_tab_popup: true,
                allow_auto_exception: true,
                use_em_replace: false,
                notepad_d2d_pacing: false,
                split_chromium_repeats: false,
                drop_completion: false,
                word_prepare_layout: false,
                slow_web_editor: false,
            },
            AppKind::TerminalOrIde | AppKind::Spreadsheet | AppKind::FileDialog | AppKind::Excluded => {
                Self {
                    kind,
                    allow_auto_fix: false,
                    allow_tab_popup: false,
                    allow_auto_exception: false,
                    use_em_replace: false,
                    notepad_d2d_pacing: false,
                    split_chromium_repeats: false,
                    drop_completion: false,
                    word_prepare_layout: false,
                    slow_web_editor: false,
                }
            }
            AppKind::NotepadWin11 => Self {
                kind,
                allow_auto_fix: true,
                allow_tab_popup: true,
                allow_auto_exception: true,
                use_em_replace: false,
                notepad_d2d_pacing: true,
                split_chromium_repeats: false,
                drop_completion: false,
                word_prepare_layout: false,
                slow_web_editor: false,
            },
            AppKind::Chromium => Self {
                kind,
                allow_auto_fix: true,
                allow_tab_popup: true,
                allow_auto_exception: true,
                use_em_replace: false,
                notepad_d2d_pacing: false,
                split_chromium_repeats: true,
                drop_completion: true,
                word_prepare_layout: false,
                slow_web_editor: false,
            },
            AppKind::Word => Self {
                kind,
                allow_auto_fix: true,
                allow_tab_popup: true,
                allow_auto_exception: true,
                use_em_replace: false,
                notepad_d2d_pacing: false,
                split_chromium_repeats: false,
                drop_completion: false,
                word_prepare_layout: true,
                slow_web_editor: false,
            },
        }
    }

    /// Profile for Electron / CEF / Chromium-class desktop apps (`Chrome_WidgetWin_*`,
    /// `Chrome_RenderWidgetHostHWND`) such as Antigravity, Notion, and Figma. Disables
    /// `EM_REPLACESEL`, keeps Chromium delete-gap and repeated-character chunk splitting, and
    /// leaves `drop_completion` off since desktop editors have no browser omnibox completion.
    pub fn electron() -> Self {
        Self {
            kind: AppKind::Chromium,
            allow_auto_fix: true,
            allow_tab_popup: true,
            allow_auto_exception: true,
            use_em_replace: false,
            notepad_d2d_pacing: false,
            split_chromium_repeats: true,
            drop_completion: false,
            word_prepare_layout: false,
            slow_web_editor: false,
        }
    }

    /// Profile for Chromium/Electron/WebView2 chat apps (`discord.exe`, `slack.exe`, WebView2
    /// messengers) that use Slate/Quill/Blink editors and need repeated-character chunk splitting
    /// and the `12 ms` delete gap while keeping `AppKind::Chat` semantics.
    pub fn chat_chromium() -> Self {
        Self {
            kind: AppKind::Chat,
            allow_auto_fix: true,
            allow_tab_popup: true,
            allow_auto_exception: true,
            use_em_replace: false,
            notepad_d2d_pacing: false,
            split_chromium_repeats: true,
            drop_completion: false,
            word_prepare_layout: false,
            slow_web_editor: false,
        }
    }

    /// Profile for Gecko-based browsers and mail clients (`firefox.exe`, `zen.exe`,
    /// `librewolf.exe`, `floorp.exe`, `thunderbird.exe`): skips Win32 `EM_REPLACESEL` cleanly
    /// while using fast direct `SendInput` (switching to `google_docs()` on canvas web editors).
    pub fn gecko() -> Self {
        Self {
            kind: AppKind::Standard,
            allow_auto_fix: true,
            allow_tab_popup: true,
            allow_auto_exception: true,
            use_em_replace: false,
            notepad_d2d_pacing: false,
            split_chromium_repeats: false,
            drop_completion: false,
            word_prepare_layout: false,
            slow_web_editor: false,
        }
    }

    /// Profile for canvas-based web editors inside Chromium/Gecko (Google Docs / Sheets / Slides,
    /// Office Online, Canva, Figma, Miro) that auto-capitalize asynchronously on Space and drop
    /// unpaced `VK_BACK` bursts.
    pub fn google_docs() -> Self {
        Self {
            kind: AppKind::Chromium,
            allow_auto_fix: true,
            allow_tab_popup: true,
            allow_auto_exception: true,
            use_em_replace: false,
            notepad_d2d_pacing: false,
            split_chromium_repeats: true,
            drop_completion: false,
            word_prepare_layout: false,
            slow_web_editor: true,
        }
    }
}

impl Default for AppProfile {
    fn default() -> Self {
        Self::for_kind(AppKind::Standard)
    }
}
