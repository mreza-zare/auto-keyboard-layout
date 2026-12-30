#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod paths;
mod popup;
mod pwhint;
mod runtime;
mod tray;

use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};

struct OwnedMutex(HANDLE);

impl Drop for OwnedMutex {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            // SAFETY: Owned single-instance mutex handle closed exactly once on process exit.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn acquire_single_instance_mutex() -> Option<OwnedMutex> {
    // SAFETY: Creates a session-local named mutex checked immediately via `GetLastError()`.
    let handle = unsafe {
        CreateMutexW(None, false, w!("Local\\AutoKeyboardLayout_SingleInstance"))
    }
    .ok()?;
    let guard = OwnedMutex(handle);
    // SAFETY: Reads the calling thread's last-error slot immediately after `CreateMutexW`.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return None;
    }
    Some(guard)
}

fn main() {
    // Enable Per-Monitor v2 DPI awareness before creating any window.
    // SAFETY: Process-wide call executed at startup before any Win32 UI object exists.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let Some(_instance_guard) = acquire_single_instance_mutex() else {
        return;
    };

    let args: Vec<String> = std::env::args().collect();
    let app_paths = paths::AppPaths::resolve(&args);
    tray::run_tray_app(app_paths);
}
