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

    /// Profile for canvas-based web editors inside Chromium (Google Docs / Sheets / Slides)
    /// that auto-capitalize asynchronously on Space and drop unpaced `VK_BACK` bursts.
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
