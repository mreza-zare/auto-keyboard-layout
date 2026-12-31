use crate::safety::{
    classify_process_and_window, is_chromium_window_class, is_terminal_window_class,
    FocusSafetyState, RecentExeRing,
};
use crate::uia::UiaWorkerHandle;
use crossbeam_channel::bounded;
use core::ffi::c_void;
use engine::AppProfile;
use std::cell::RefCell;
use std::sync::{Arc, RwLock};
use std::thread::{self, JoinHandle};
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetAncestor, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo,
    GetMessageW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, PeekMessageW,
    PostThreadMessageW, TranslateMessage, CHILDID_SELF, EVENT_OBJECT_FOCUS,
    EVENT_OBJECT_NAMECHANGE, EVENT_SYSTEM_FOREGROUND, GA_ROOT, GUITHREADINFO, MSG, OBJID_CLIENT,
    OBJID_WINDOW, PM_NOREMOVE, WINEVENT_OUTOFCONTEXT, WM_QUIT, WM_USER,
};

const MAX_TITLE_UTF16: usize = 512;
const MAX_CLASS_UTF16: usize = 256;
const MAX_EXE_UTF16: usize = 520;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowSnapshot {
    pub hwnd_fg: isize,
    pub exe_lower: String,
    pub class_name: String,
    pub title_in_ram: String,
    pub profile: AppProfile,
    pub is_fullscreen_game: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WinEventError {
    SpawnFailed(String),
    HookInstallFailed(u32),
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            // SAFETY: `self.0` was returned by `OpenProcess` and is closed exactly once on Drop.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct WinEventCtx {
    safety: Arc<FocusSafetyState>,
    uia: Arc<UiaWorkerHandle>,
    extra_excluded: Arc<RwLock<Vec<String>>>,
    recent_exes: Arc<RwLock<RecentExeRing>>,
    on_change: Box<dyn FnMut(WindowSnapshot) + Send>,
    fg_hwnd: isize,
    last_exe_lower: String,
    last_fg_class: String,
    last_focus_hwnd: isize,
    last_focus_class: String,
    last_notified_hwnd: isize,
    last_notified_profile: Option<AppProfile>,
}

thread_local! {
    static WIN_EVENT_CTX: RefCell<Option<WinEventCtx>> = const { RefCell::new(None) };
}

/// Returns `true` when Windows reports a fullscreen game or presentation state
/// (`QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE`).
pub fn query_is_fullscreen_game() -> bool {
    // SAFETY: `SHQueryUserNotificationState` takes no pointers and reports shell state.
    match unsafe { SHQueryUserNotificationState() } {
        Ok(state) => matches!(
            state,
            QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE
        ),
        Err(_) => false,
    }
}

/// Owns a dedicated message-loop thread running out-of-context `SetWinEventHook` listeners for
/// `EVENT_SYSTEM_FOREGROUND`, `EVENT_OBJECT_FOCUS`, and `EVENT_OBJECT_NAMECHANGE` (strictly
/// filtered to `hwnd == fg_hwnd`). Calls `UnhookWinEvent` on that exact thread before exiting.
pub struct WinEventGuard {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl WinEventGuard {
    pub fn start<F>(
        safety: Arc<FocusSafetyState>,
        uia: Arc<UiaWorkerHandle>,
        extra_excluded: Arc<RwLock<Vec<String>>>,
        recent_exes: Arc<RwLock<RecentExeRing>>,
        on_change: F,
    ) -> Result<Self, WinEventError>
    where
        F: FnMut(WindowSnapshot) + Send + 'static,
    {
        let (ready_tx, ready_rx) = bounded::<Result<u32, WinEventError>>(1);

        let thread = thread::Builder::new()
            .name("akl-winevent".to_owned())
            .spawn(move || {
                // SAFETY: `GetCurrentThreadId` and `PeekMessageW` with `PM_NOREMOVE` force
                // creation of this thread's message queue before signaling readiness so `Drop`'s
                // `PostThreadMessageW(..., WM_QUIT, ...)` cannot race ahead of queue creation.
                let tid = unsafe { GetCurrentThreadId() };
                let mut msg = MSG::default();
                unsafe {
                    let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);
                }

                // SAFETY: `GetForegroundWindow` takes no arguments and returns an HWND (or null).
                let initial_fg = unsafe { GetForegroundWindow() }.0 as isize;
                let initial_exe = if initial_fg != 0 {
                    query_exe_lower(initial_fg)
                } else {
                    String::new()
                };
                let initial_class = if initial_fg != 0 {
                    query_class_name(initial_fg)
                } else {
                    String::new()
                };

                let ctx = WinEventCtx {
                    safety,
                    uia,
                    extra_excluded,
                    recent_exes,
                    on_change: Box::new(on_change),
                    fg_hwnd: initial_fg,
                    last_exe_lower: initial_exe,
                    last_fg_class: initial_class.clone(),
                    last_focus_hwnd: initial_fg,
                    last_focus_class: initial_class,
                    last_notified_hwnd: 0,
                    last_notified_profile: None,
                };
                WIN_EVENT_CTX.with(|slot| {
                    *slot.borrow_mut() = Some(ctx);
                });

                // Install three single-event hooks rather than a broad event range.
                let events = [
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_OBJECT_FOCUS,
                    EVENT_OBJECT_NAMECHANGE,
                ];
                let mut hooks: [HWINEVENTHOOK; 3] = [HWINEVENTHOOK(core::ptr::null_mut()); 3];
                for (idx, &ev) in events.iter().enumerate() {
                    // SAFETY: Out-of-context hook on this thread's active message loop; `hmod` is
                    // `None` per Win32 docs for `WINEVENT_OUTOFCONTEXT`. Callback is panic-free.
                    let hook = unsafe {
                        SetWinEventHook(
                            ev,
                            ev,
                            None,
                            Some(win_event_proc),
                            0,
                            0,
                            WINEVENT_OUTOFCONTEXT,
                        )
                    };
                    if hook.0.is_null() {
                        unhook_all(&hooks);
                        clear_thread_ctx();
                        let _ = ready_tx.send(Err(WinEventError::HookInstallFailed(ev)));
                        return;
                    }
                    hooks[idx] = hook;
                }

                // Trigger initial classification + UIA check for the current foreground window.
                if initial_fg != 0 {
                    WIN_EVENT_CTX.with(|slot| {
                        if let Ok(mut guard) = slot.try_borrow_mut() {
                            if let Some(ctx) = guard.as_mut() {
                                handle_foreground(ctx, initial_fg);
                            }
                        }
                    });
                }

                let _ = ready_tx.send(Ok(tid));

                loop {
                    // SAFETY: Standard Win32 message loop for out-of-context WinEvent delivery.
                    // Checking `ret.0 <= 0` exits cleanly on both `WM_QUIT` (0) and error (-1).
                    let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                    if ret.0 <= 0 {
                        break;
                    }
                    unsafe {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }

                // Unhook on the exact thread that called `SetWinEventHook`.
                unhook_all(&hooks);
                clear_thread_ctx();
            })
            .map_err(|e| WinEventError::SpawnFailed(e.to_string()))?;

        match ready_rx.recv() {
            Ok(Ok(thread_id)) => Ok(Self {
                thread_id,
                thread: Some(thread),
            }),
            Ok(Err(err)) => {
                let _ = thread.join();
                Err(err)
            }
            Err(err) => {
                let _ = thread.join();
                Err(WinEventError::SpawnFailed(err.to_string()))
            }
        }
    }
}

impl Drop for WinEventGuard {
    fn drop(&mut self) {
        // SAFETY: `thread_id` belongs to this guard's dedicated message-loop thread whose queue
        // was initialized before `start` returned `Ok`.
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn unhook_all(hooks: &[HWINEVENTHOOK]) {
    for &hook in hooks {
        if !hook.0.is_null() {
            // SAFETY: Hook handle was created by `SetWinEventHook` on this exact thread and is
            // unhooked once on this thread.
            unsafe {
                let _ = UnhookWinEvent(hook);
            }
        }
    }
}

fn clear_thread_ctx() {
    let _ = WIN_EVENT_CTX.try_with(|slot| {
        if let Ok(mut guard) = slot.try_borrow_mut() {
            *guard = None;
        }
    });
}

#[inline]
fn effective_class<'a>(fg_class: &'a str, focus_class: &'a str) -> &'a str {
    if fg_class == "#32770" {
        return fg_class;
    }
    if focus_class.is_empty() {
        return fg_class;
    }
    if is_terminal_window_class(focus_class) || focus_class.eq_ignore_ascii_case("RichEditD2DPT") {
        return focus_class;
    }
    // Preserve Chromium/Electron top-level class when focus lands on an internal child helper
    // HWND (e.g. `Intermediate D3D Window` or `LegacyRenderWidgetHostHWND`) so Electron apps
    // never degrade back to `AppKind::Standard`.
    if is_chromium_window_class(fg_class) && !is_chromium_window_class(focus_class) {
        return fg_class;
    }
    focus_class
}

fn query_focused_child_hwnd(hwnd_fg: isize) -> isize {
    if hwnd_fg == 0 {
        return 0;
    }
    // SAFETY: `GetWindowThreadProcessId` validates `hwnd_fg`.
    let tid = unsafe { GetWindowThreadProcessId(hwnd_from_isize(hwnd_fg), None) };
    if tid == 0 {
        return 0;
    }
    let mut gti = GUITHREADINFO {
        cbSize: core::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `cbSize` is initialized and `gti` is valid writable stack memory.
    if unsafe { GetGUIThreadInfo(tid, &mut gti) }.is_ok() && !gti.hwndFocus.0.is_null() {
        gti.hwndFocus.0 as isize
    } else {
        0
    }
}

#[inline]
fn should_handle_name_change(id_object: i32, id_child: i32, hwnd: isize, fg_hwnd: isize) -> bool {
    hwnd != 0
        && hwnd == fg_hwnd
        && id_child == CHILDID_SELF as i32
        && (id_object == OBJID_WINDOW.0 || id_object == OBJID_CLIENT.0)
}

// Panic-free `extern "system"` callback: edition 2024 aborts on unwind across FFI boundaries.
unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _id_event_thread: u32,
    _event_time_ms: u32,
) {
    let hwnd_val = hwnd.0 as isize;
    let _ = WIN_EVENT_CTX.try_with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            return;
        };
        let Some(ctx) = guard.as_mut() else {
            return;
        };
        match event {
            EVENT_SYSTEM_FOREGROUND => {
                if hwnd_val != 0 {
                    handle_foreground(ctx, hwnd_val);
                }
            }
            EVENT_OBJECT_FOCUS => {
                handle_focus(ctx, hwnd_val);
            }
            EVENT_OBJECT_NAMECHANGE => {
                if should_handle_name_change(id_object, id_child, hwnd_val, ctx.fg_hwnd) {
                    handle_name_change(ctx, hwnd_val);
                }
            }
            _ => {}
        }
    });
}

fn handle_foreground(ctx: &mut WinEventCtx, hwnd_fg: isize) {
    ctx.fg_hwnd = hwnd_fg;
    let focus_hwnd = query_focused_child_hwnd(hwnd_fg);
    let check_hwnd = if focus_hwnd != 0 { focus_hwnd } else { hwnd_fg };
    let generation = ctx.safety.mark_pending_focus_change();
    ctx.uia.request_check(check_hwnd, generation);

    let exe_lower = query_exe_lower(hwnd_fg);
    let fg_class = query_class_name(hwnd_fg);
    let focus_class = if focus_hwnd != 0 && focus_hwnd != hwnd_fg {
        query_class_name(focus_hwnd)
    } else {
        fg_class.clone()
    };
    let class_name = effective_class(&fg_class, &focus_class).to_owned();
    let title_in_ram = query_title_in_ram(hwnd_fg);
    let is_fullscreen_game = query_is_fullscreen_game();
    let profile = classify_with_ctx(ctx, &exe_lower, &class_name, &title_in_ram, is_fullscreen_game);

    ctx.last_exe_lower = exe_lower.clone();
    ctx.last_fg_class = fg_class;
    ctx.last_focus_hwnd = check_hwnd;
    ctx.last_focus_class = focus_class;

    if let Ok(mut ring) = ctx.recent_exes.write() {
        ring.record(&exe_lower, &profile);
    }

    if ctx.last_notified_profile != Some(profile) || ctx.last_notified_hwnd != hwnd_fg {
        ctx.last_notified_profile = Some(profile);
        ctx.last_notified_hwnd = hwnd_fg;
        (ctx.on_change)(WindowSnapshot {
            hwnd_fg,
            exe_lower,
            class_name,
            title_in_ram,
            profile,
            is_fullscreen_game,
        });
    }
}

/// Updates `(last_focus_hwnd, last_focus_class)` on `EVENT_OBJECT_FOCUS`.
/// When `hwnd_focus == 0` (windowless UIA focus change inside the foreground window), keeps the
/// previously known focus HWND and class intact (e.g. `RichEditD2DPT`) so it is never overwritten
/// with the top-level frame class (e.g. `"Notepad"`).
fn update_focus_class_tracking(
    last_focus_hwnd: &mut isize,
    last_focus_class: &mut String,
    hwnd_focus: isize,
    query_class: impl FnOnce(isize) -> String,
) {
    if hwnd_focus != 0 {
        *last_focus_hwnd = hwnd_focus;
        *last_focus_class = query_class(hwnd_focus);
    }
}

fn handle_focus(ctx: &mut WinEventCtx, hwnd_focus: isize) {
    let fg = ctx.fg_hwnd;
    if fg == 0 {
        return;
    }
    let belongs_to_fg =
        hwnd_focus == 0 || hwnd_focus == fg || query_root_hwnd(hwnd_focus) == fg;
    if !belongs_to_fg {
        return;
    }

    let check_hwnd = if hwnd_focus != 0 { hwnd_focus } else { fg };
    let generation = ctx.safety.mark_pending_focus_change();
    ctx.uia.request_check(check_hwnd, generation);

    update_focus_class_tracking(
        &mut ctx.last_focus_hwnd,
        &mut ctx.last_focus_class,
        hwnd_focus,
        query_class_name,
    );
    let class_name = effective_class(&ctx.last_fg_class, &ctx.last_focus_class).to_owned();

    let title_in_ram = query_title_in_ram(fg);
    let is_fullscreen_game = query_is_fullscreen_game();
    let profile = classify_with_ctx(
        ctx,
        &ctx.last_exe_lower,
        &class_name,
        &title_in_ram,
        is_fullscreen_game,
    );

    if ctx.last_notified_profile != Some(profile) {
        ctx.last_notified_profile = Some(profile);
        ctx.last_notified_hwnd = fg;
        (ctx.on_change)(WindowSnapshot {
            hwnd_fg: fg,
            exe_lower: ctx.last_exe_lower.clone(),
            class_name,
            title_in_ram,
            profile,
            is_fullscreen_game,
        });
    }
}

fn handle_name_change(ctx: &mut WinEventCtx, hwnd_fg: isize) {
    let focus_class = if ctx.last_focus_hwnd != 0 && query_root_hwnd(ctx.last_focus_hwnd) == hwnd_fg
    {
        ctx.last_focus_class.clone()
    } else {
        query_class_name(hwnd_fg)
    };
    let class_name = effective_class(&ctx.last_fg_class, &focus_class).to_owned();
    let title_in_ram = query_title_in_ram(hwnd_fg);
    let is_fullscreen_game = query_is_fullscreen_game();
    let profile = classify_with_ctx(
        ctx,
        &ctx.last_exe_lower,
        &class_name,
        &title_in_ram,
        is_fullscreen_game,
    );

    if ctx.last_notified_profile != Some(profile) {
        ctx.last_notified_profile = Some(profile);
        ctx.last_notified_hwnd = hwnd_fg;
        (ctx.on_change)(WindowSnapshot {
            hwnd_fg,
            exe_lower: ctx.last_exe_lower.clone(),
            class_name,
            title_in_ram,
            profile,
            is_fullscreen_game,
        });
    }
}

fn classify_with_ctx(
    ctx: &WinEventCtx,
    exe_lower: &str,
    class_name: &str,
    title_in_ram: &str,
    is_fullscreen_game: bool,
) -> AppProfile {
    let extra = ctx.extra_excluded.read();
    match extra {
        Ok(list) => {
            classify_process_and_window(exe_lower, class_name, title_in_ram, is_fullscreen_game, &list)
        }
        Err(_) => {
            classify_process_and_window(exe_lower, class_name, title_in_ram, is_fullscreen_game, &[])
        }
    }
}

#[inline]
fn hwnd_from_isize(hwnd: isize) -> HWND {
    HWND(hwnd as *mut c_void)
}

fn query_root_hwnd(hwnd: isize) -> isize {
    if hwnd == 0 {
        return 0;
    }
    // SAFETY: `GetAncestor` safely validates the HWND and returns null on invalid handles.
    unsafe { GetAncestor(hwnd_from_isize(hwnd), GA_ROOT) }.0 as isize
}

fn query_exe_lower(hwnd: isize) -> String {
    if hwnd == 0 {
        return String::new();
    }
    let mut pid: u32 = 0;
    // SAFETY: `pid` is a valid stack slot; `GetWindowThreadProcessId` validates `hwnd`.
    unsafe {
        let _ = GetWindowThreadProcessId(hwnd_from_isize(hwnd), Some(&mut pid));
    }
    if pid == 0 {
        return String::new();
    }
    // SAFETY: Requests minimal `PROCESS_QUERY_LIMITED_INFORMATION` rights and wraps handle in RAII.
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return String::new();
    };
    let _guard = OwnedHandle(handle);

    let mut buf = [0u16; MAX_EXE_UTF16];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` is valid writable UTF-16 memory of length `len`.
    let ok = unsafe {
        QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
    };
    if ok.is_err() || len == 0 {
        return String::new();
    }
    let full = String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]);
    full.rsplit(['\\', '/'])
        .next()
        .unwrap_or(&full)
        .to_ascii_lowercase()
}

fn query_class_name(hwnd: isize) -> String {
    if hwnd == 0 {
        return String::new();
    }
    let mut buf = [0u16; MAX_CLASS_UTF16];
    // SAFETY: `GetClassNameW` writes at most `buf.len()` UTF-16 units and validates `hwnd`.
    let len = unsafe { GetClassNameW(hwnd_from_isize(hwnd), &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())])
}

/// Reads the active window title strictly in RAM (never logged or persisted).
fn query_title_in_ram(hwnd: isize) -> String {
    if hwnd == 0 {
        return String::new();
    }
    // SAFETY: `GetWindowTextLengthW` validates `hwnd`; cap allocation to `MAX_TITLE_UTF16`.
    let raw_len = unsafe { GetWindowTextLengthW(hwnd_from_isize(hwnd)) };
    if raw_len <= 0 {
        return String::new();
    }
    let cap = (raw_len as usize + 1).min(MAX_TITLE_UTF16);
    let mut buf = vec![0u16; cap];
    // SAFETY: `GetWindowTextW` writes at most `buf.len()` UTF-16 units and validates `hwnd`.
    let written = unsafe { GetWindowTextW(hwnd_from_isize(hwnd), &mut buf) };
    if written <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..(written as usize).min(buf.len())])
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::AppKind;

    #[test]
    fn test_effective_class_preserves_file_dialog_on_child_focus() {
        let eff = effective_class("#32770", "Edit");
        assert_eq!(eff, "#32770");
        assert_eq!(
            classify_process_and_window("notepad.exe", eff, "Save As", false, &[]).kind,
            AppKind::FileDialog
        );
        assert_eq!(
            classify_process_and_window("chrome.exe", eff, "Open", false, &[]).kind,
            AppKind::FileDialog
        );
        // Non-dialog foreground windows continue to honor focused child classes.
        assert_eq!(effective_class("Notepad", "RichEditD2DPT"), "RichEditD2DPT");
        assert_eq!(
            effective_class("Chrome_WidgetWin_1", "xterm-helper-textarea"),
            "xterm-helper-textarea"
        );
        // Electron/Chromium internal helper child windows must NOT drop the Chromium class.
        assert_eq!(
            effective_class("Chrome_WidgetWin_1", "Intermediate D3D Window"),
            "Chrome_WidgetWin_1"
        );
        assert_eq!(
            effective_class("Chrome_WidgetWin_1", "LegacyRenderWidgetHostHWND"),
            "Chrome_WidgetWin_1"
        );
        assert_eq!(effective_class("Olk Host", "Chrome_WidgetWin_1"), "Chrome_WidgetWin_1");
    }

    #[test]
    fn test_should_handle_name_change_accepts_window_and_client_and_filters_others() {
        let self_child = CHILDID_SELF as i32;
        assert!(should_handle_name_change(OBJID_WINDOW.0, self_child, 100, 100));
        assert!(should_handle_name_change(OBJID_CLIENT.0, self_child, 100, 100));

        // Reject zero HWND, non-foreground HWND, non-CHILDID_SELF, and unrelated object IDs.
        assert!(!should_handle_name_change(OBJID_WINDOW.0, self_child, 0, 0));
        assert!(!should_handle_name_change(OBJID_WINDOW.0, self_child, 200, 100));
        assert!(!should_handle_name_change(OBJID_CLIENT.0, self_child, 200, 100));
        assert!(!should_handle_name_change(OBJID_WINDOW.0, 1, 100, 100));
        assert!(!should_handle_name_change(OBJID_CLIENT.0, 1, 100, 100));
        assert!(!should_handle_name_change(-1, self_child, 100, 100));
        assert!(!should_handle_name_change(1, self_child, 100, 100));
    }

    #[test]
    fn test_win_event_guard_starts_and_unhooks_cleanly() {
        let safety = Arc::new(FocusSafetyState::new());
        let uia = Arc::new(UiaWorkerHandle::new(Arc::clone(&safety)));
        let extra = Arc::new(RwLock::new(Vec::new()));
        let recent = Arc::new(RwLock::new(RecentExeRing::new()));

        let guard = WinEventGuard::start(safety, uia, extra, recent, |_snapshot| {})
            .expect("WinEventGuard should start and install hooks");
        drop(guard);
    }

    #[test]
    fn test_windowless_focus_preserves_richedit_class() {
        let mut last_focus_hwnd: isize = 0x1234;
        let mut last_focus_class = "RichEditD2DPT".to_owned();

        // Windowless EVENT_OBJECT_FOCUS (hwnd_focus == 0) must NOT overwrite RichEditD2DPT.
        update_focus_class_tracking(&mut last_focus_hwnd, &mut last_focus_class, 0, |_| {
            "Notepad".to_owned()
        });
        assert_eq!(last_focus_hwnd, 0x1234);
        assert_eq!(last_focus_class, "RichEditD2DPT");
        let eff = effective_class("Notepad", &last_focus_class);
        assert_eq!(
            classify_process_and_window("notepad.exe", eff, "Untitled", false, &[]).kind,
            AppKind::NotepadWin11
        );

        // Non-zero hwnd_focus updates both HWND and class normally.
        update_focus_class_tracking(&mut last_focus_hwnd, &mut last_focus_class, 0x5678, |_| {
            "Edit".to_owned()
        });
        assert_eq!(last_focus_hwnd, 0x5678);
        assert_eq!(last_focus_class, "Edit");
    }
}
