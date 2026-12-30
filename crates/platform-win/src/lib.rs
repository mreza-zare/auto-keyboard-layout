pub mod memory;
pub mod safety;
pub mod uia;
pub mod win_event;

pub use memory::{try_virtual_lock_fixed, virtual_unlock_fixed};
pub use safety::{
    classify_process_and_window, is_shell_or_self_exe, strip_unread_badge, FocusSafetyState,
    PasswordFlag, RecentExeRing, RECENT_EXE_CAP,
};
pub use uia::UiaWorkerHandle;
pub use win_event::{query_is_fullscreen_game, WinEventError, WinEventGuard, WindowSnapshot};
