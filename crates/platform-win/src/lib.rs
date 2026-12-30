pub mod keymap_win;
pub mod memory;
pub mod safety;
pub mod uia;
pub mod win_event;

pub use keymap_win::{
    active_lang_and_fa_layout, dedup_target_hwnds, detect_installed_persian_layouts,
    match_hkl_to_layout_id, request_hkl, resolve_target_hwnd, InstalledPersianLayout,
    OsKeymapCache,
};
pub use memory::{try_virtual_lock_fixed, virtual_unlock_fixed};
pub use safety::{
    classify_process_and_window, is_shell_or_self_exe, strip_unread_badge, FocusSafetyState,
    PasswordFlag, RecentExeRing, RECENT_EXE_CAP,
};
pub use uia::UiaWorkerHandle;
pub use win_event::{query_is_fullscreen_game, WinEventError, WinEventGuard, WindowSnapshot};
