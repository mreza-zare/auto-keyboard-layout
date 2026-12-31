use core_types::{AppConfig, KeyCode, KeyEvent, Lang, PersianLayoutKind};
use detect::Detector;
use guards::{ExceptionStore, GuardContext};
use layout::decode_events;
use layout::keymaps::ascii_to_physical;

use crate::profile::{AppKind, AppProfile};
use crate::session::{EngineAction, Phase1Engine};

const SIM_EN_HKL: isize = 0x0409_0409;
const SIM_FA_STD_HKL: isize = 0x0005_0429;
const SIM_FA_LEG_HKL: isize = 0x0000_0429;
const SIM_KEY_STEP_MS: u64 = 25;

/// Outcome of simulating a real user typing sequence through `Phase1Engine`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimResult {
    /// Final visible text on screen after all OS-emitted keys and `AutoReplace` edits.
    pub screen: String,
    /// Active OS keyboard layout at the end of the typing sequence.
    pub final_lang: Lang,
    /// Number of automatic silent replacements performed.
    pub auto_fixes: usize,
    /// Number of times the engine showed a `Tab` offer popup.
    pub tab_offers: usize,
    /// Total extra friction keys beyond actual text characters (e.g., `Tab` accepts).
    pub extra_keys_used: usize,
    /// True if any `AutoReplace` requested more `VK_BACK` deletions than characters on screen.
    pub span_underflow: bool,
}

/// Resolve a regression-archive `app_profile` name into an `AppProfile`.
pub fn app_profile_from_name(name: &str) -> Result<AppProfile, String> {
    match name {
        "standard" => Ok(AppProfile::for_kind(AppKind::Standard)),
        "chat" => Ok(AppProfile::for_kind(AppKind::Chat)),
        "chat_chromium" => Ok(AppProfile::chat_chromium()),
        "chromium" => Ok(AppProfile::for_kind(AppKind::Chromium)),
        "electron" => Ok(AppProfile::electron()),
        "gecko" => Ok(AppProfile::gecko()),
        "google_docs" => Ok(AppProfile::google_docs()),
        "notepad_win11" => Ok(AppProfile::for_kind(AppKind::NotepadWin11)),
        "word" => Ok(AppProfile::for_kind(AppKind::Word)),
        "terminal_or_ide" => Ok(AppProfile::for_kind(AppKind::TerminalOrIde)),
        "spreadsheet" => Ok(AppProfile::for_kind(AppKind::Spreadsheet)),
        "file_dialog" => Ok(AppProfile::for_kind(AppKind::FileDialog)),
        "excluded" => Ok(AppProfile::for_kind(AppKind::Excluded)),
        other => Err(format!("unknown app_profile: {other}")),
    }
}

/// Simulate keystroke-by-keystroke typing of `raw_keys` starting on `start_lang`.
///
/// Tracks the live simulated OS layout (switching on `AutoReplace.target_hkl`, preserving
/// `Auto-Return` when `target_hkl == fa_hkl`), applies `DeleteSpan::vk_back_count` deletions
/// against the screen buffer, and counts every helper key (`Tab` popup accept) as friction in
/// `extra_keys_used`.
pub fn simulate_typing(
    raw_keys: &str,
    start_lang: Lang,
    fa_layout: PersianLayoutKind,
    app: &AppProfile,
    detector: &Detector,
    exceptions: &ExceptionStore,
) -> SimResult {
    let cfg = AppConfig::default();
    let ctx = GuardContext::default();
    let mut engine = Phase1Engine::with_config(cfg.clone());

    let fa_hkl = match fa_layout {
        PersianLayoutKind::Standard => SIM_FA_STD_HKL,
        PersianLayoutKind::Legacy => SIM_FA_LEG_HKL,
    };
    let mut active_lang = start_lang;
    let mut active_hkl = match start_lang {
        Lang::En => SIM_EN_HKL,
        Lang::Fa => fa_hkl,
    };

    let mut screen: Vec<char> = Vec::with_capacity(raw_keys.len() * 2);
    let mut auto_fixes = 0usize;
    let mut tab_offers = 0usize;
    let mut extra_keys_used = 0usize;
    let mut span_underflow = false;

    for (idx, ch) in raw_keys.chars().enumerate() {
        let now_ms = 1_000 + (idx as u64) * SIM_KEY_STEP_MS;
        let (code, shift) = if ch == '\x08' {
            (KeyCode::Backspace, false)
        } else {
            ascii_to_physical(ch)
        };
        let ev = KeyEvent {
            code,
            shift,
            caps_lock: false,
            ctrl: false,
            alt: false,
            alt_gr: false,
            is_zwnj: false,
            timestamp_ms: now_ms,
        };

        // Record what the OS emits on screen under the current active keyboard layout.
        match ev.code {
            KeyCode::Backspace => {
                screen.pop();
            }
            KeyCode::Space => screen.push(' '),
            KeyCode::Enter => screen.push('\n'),
            KeyCode::Tab => screen.push('\t'),
            _ => {
                let decoded = decode_events(&[ev], fa_layout, &cfg);
                let emitted = match active_lang {
                    Lang::En => decoded.en.as_str(),
                    Lang::Fa => decoded.fa.as_str(),
                };
                screen.extend(emitted.chars());
            }
        }

        let action = engine.on_key_event(
            ev,
            active_lang,
            active_hkl,
            fa_hkl,
            fa_layout,
            app,
            &ctx,
            detector,
            exceptions,
            now_ms,
        );

        match action {
            EngineAction::AutoReplace {
                span,
                text,
                target_hkl,
                trailing_space,
                ..
            } => {
                auto_fixes += 1;
                apply_replace(&mut screen, span.vk_back_count, &text, trailing_space, &mut span_underflow);
                apply_hkl_switch(target_hkl, fa_hkl, &mut active_lang, &mut active_hkl);
            }
            EngineAction::ShowTabPopup { .. } => {
                // Accepting a Tab popup costs 1 extra friction key beyond the user's text.
                tab_offers += 1;
                extra_keys_used += 1;
                if let Some(EngineAction::AutoReplace {
                    span,
                    text,
                    target_hkl,
                    trailing_space,
                    ..
                }) = engine.on_tab_accept(now_ms + 5, app)
                {
                    apply_replace(
                        &mut screen,
                        span.vk_back_count,
                        &text,
                        trailing_space,
                        &mut span_underflow,
                    );
                    apply_hkl_switch(target_hkl, fa_hkl, &mut active_lang, &mut active_hkl);
                }
            }
            EngineAction::PassThrough
            | EngineAction::DismissTabPopup
            | EngineAction::UndoReplace { .. }
            | EngineAction::ClearState => {}
        }
    }

    SimResult {
        screen: screen.into_iter().collect(),
        final_lang: active_lang,
        auto_fixes,
        tab_offers,
        extra_keys_used,
        span_underflow,
    }
}

fn apply_replace(
    screen: &mut Vec<char>,
    vk_back_count: usize,
    text: &str,
    trailing_space: bool,
    span_underflow: &mut bool,
) {
    if vk_back_count > screen.len() {
        *span_underflow = true;
        screen.clear();
    } else {
        let new_len = screen.len() - vk_back_count;
        screen.truncate(new_len);
    }
    screen.extend(text.chars());
    if trailing_space {
        screen.push(' ');
    }
}

fn apply_hkl_switch(
    target_hkl: isize,
    fa_hkl: isize,
    active_lang: &mut Lang,
    active_hkl: &mut isize,
) {
    if target_hkl == fa_hkl {
        *active_lang = Lang::Fa;
        *active_hkl = fa_hkl;
    } else {
        *active_lang = Lang::En;
        *active_hkl = SIM_EN_HKL;
    }
}
