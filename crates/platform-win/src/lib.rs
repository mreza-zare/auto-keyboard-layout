pub mod caret;
pub mod clipboard;
pub mod hook;
pub mod inject;
pub mod keygate;
pub mod keymap_win;
pub mod memory;
pub mod safety;
pub mod uia;
pub mod win_event;

/// Raw keyboard event captured by `WH_KEYBOARD_LL` and shared between `KeyGate`, `HookHandle`,
/// and the injector's hold-and-replay queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawHookEvent {
    pub vk: u32,
    pub scan: u32,
    pub flags: u32,
    pub is_key_down: bool,
    pub shift: bool,
    pub caps_lock: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub win: bool,
    pub alt_gr: bool,
    pub timestamp_ms: u64,
    pub typed_seq: u64,
}

pub use caret::{filter_caret_rect, probe_caret, CaretRect};
pub use clipboard::{
    classify_clipboard_formats, convert_selection_via_clipboard, is_vscode_empty_selection_payload,
    ClipboardGuardError, ClipboardInjectCtx, ClipboardPolicy, CLIPBOARD_COPY_WAIT_MS,
    PASTE_SETTLE_MS, TIMER_LATE_CLIP_MS,
};
pub use hook::{HookControlEvent, HookError, HookHandle};
pub use inject::{
    build_chromium_split_chunks, build_modifier_release_with_mask, build_send_input_batches,
    inject_replacement, raw_hook_event_to_input_item, InjectError, InputBatch, InputItem,
    ModifierState, CHROMIUM_CHUNK_GAP_MS, NOTEPAD_CHAR_PACE_MS, NOTEPAD_DELETE_GAP_MS,
    OWN_KEY_TAG, REPLAYED_KEY_TAG, SMTO_ABORTIFHUNG_MS, VK_MENU_MASK,
};
pub use keygate::{
    GateDecision, HotkeyKind, KeyGate, ALTGR_FAKE_LCTRL_SCAN, FOREIGN_BURST_COUNT,
    FOREIGN_BURST_WINDOW_MS, HOLD_REPLAY_MAX_MS,
};
pub use keymap_win::{
    active_lang_and_fa_layout, active_lang_hkl_and_fa_layout, dedup_target_hwnds,
    detect_installed_persian_layouts, match_hkl_to_layout_id, request_hkl, resolve_target_hwnd,
    InstalledPersianLayout, OsKeymapCache,
};
pub use memory::{try_virtual_lock_fixed, virtual_unlock_fixed};
pub use safety::{
    classify_process_and_window, is_shell_or_self_exe, strip_unread_badge, FocusSafetyState,
    PasswordFlag, RecentExeRing, RECENT_EXE_CAP,
};
pub use uia::UiaWorkerHandle;
pub use win_event::{query_is_fullscreen_game, WinEventError, WinEventGuard, WindowSnapshot};
