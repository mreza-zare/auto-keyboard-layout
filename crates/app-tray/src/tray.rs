use crate::paths::{ensure_exceptions_file, AppPaths};
use crate::popup::TabPopupWindow;
use crate::pwhint::PwHintWindow;
use crate::runtime::{RuntimeHandle, UiCommand, WM_APP_UI_CMD};
use core_types::PersianLayoutKind;
use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetCursorPos, GetMessageW, LoadIconW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SetForegroundWindow, TrackPopupMenu, TranslateMessage, IDI_APPLICATION,
    MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG, SW_SHOWNORMAL, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_DESTROY,
    WM_ENDSESSION, WM_QUERYENDSESSION, WM_RBUTTONUP, WNDCLASSEXW,
};

const WM_TRAY_ICON: u32 = WM_APP + 1;
const TRAY_UID: u32 = 1;
const TRAY_CLASS: PCWSTR = w!("AklTrayHiddenWindow");

const CMD_TOGGLE_PAUSE: usize = 1001;
const CMD_LAYOUT_AUTO: usize = 1010;
const CMD_LAYOUT_ISIRI: usize = 1011;
const CMD_LAYOUT_LEGACY: usize = 1012;
const CMD_OPEN_EXCEPTIONS: usize = 1020;
const CMD_QUIT: usize = 1099;
const CMD_EXCLUDE_BASE: usize = 2000;

struct TrayState {
    hwnd: HWND,
    taskbar_created_msg: u32,
    paths: AppPaths,
    runtime: RuntimeHandle,
    popup: TabPopupWindow,
    pwhint: PwHintWindow,
    paused: bool,
}

thread_local! {
    static TRAY_STATE: RefCell<Option<TrayState>> = const { RefCell::new(None) };
}

fn copy_wide_tip(dst: &mut [u16; 128], text: &str) {
    dst.fill(0);
    for (i, u) in text.encode_utf16().take(dst.len() - 1).enumerate() {
        dst[i] = u;
    }
}

fn build_nid(hwnd: HWND, tooltip: &str) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: core::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_UID,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY_ICON,
        // SAFETY: Standard shared system application icon (does not need DestroyIcon).
        hIcon: unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or_default(),
        ..Default::default()
    };
    copy_wide_tip(&mut nid.szTip, tooltip);
    nid
}

fn tooltip_for(state: &TrayState) -> &'static str {
    if state.runtime.status.sleeping_no_fa_layout {
        "Auto Keyboard Layout — No Persian (0x0429) layout installed (sleeping)"
    } else if state.runtime.status.startup_error.is_some() {
        "Auto Keyboard Layout — Startup error (see data/ folder)"
    } else if state.paused {
        "Auto Keyboard Layout — Paused (Ctrl+Alt+P to resume)"
    } else {
        "Auto Keyboard Layout — Active (EN ⇄ FA)"
    }
}

fn add_or_update_tray_icon(state: &TrayState, add: bool) {
    let nid = build_nid(state.hwnd, tooltip_for(state));
    // SAFETY: `nid.cbSize` is initialized and `state.hwnd` is valid on the UI thread.
    unsafe {
        let _ = Shell_NotifyIconW(if add { NIM_ADD } else { NIM_MODIFY }, &nid);
    }
}

fn delete_tray_icon(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: core::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_UID,
        ..Default::default()
    };
    // SAFETY: Removes our owned tray icon cleanly on exit or session end.
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

fn to_wide_nul(s: &str) -> Vec<u16> {
    let mut v: Vec<u16> = s.encode_utf16().collect();
    v.push(0);
    v
}

fn open_exceptions_file(state: &TrayState) {
    if ensure_exceptions_file(&state.paths.exceptions_json).is_err() {
        return;
    }
    let path_str = state.paths.exceptions_json.to_string_lossy();
    let wide_path = to_wide_nul(&path_str);
    // SAFETY: Opens the local plaintext JSON file with the user's default editor.
    unsafe {
        let _ = ShellExecuteW(
            Some(state.hwnd),
            w!("open"),
            PCWSTR(wide_path.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

struct MenuSnapshot {
    hwnd: HWND,
    paused: bool,
    current_override: Option<PersianLayoutKind>,
    recent_items: Vec<String>,
}

fn dispatch_menu_command(state: &mut TrayState, selected: usize, recent_items: &[String]) -> bool {
    match selected {
        0 => false,
        CMD_TOGGLE_PAUSE => {
            state.runtime.toggle_pause();
            false
        }
        CMD_LAYOUT_AUTO => {
            state.runtime.set_layout_override(&state.paths, None);
            false
        }
        CMD_LAYOUT_ISIRI => {
            state
                .runtime
                .set_layout_override(&state.paths, Some(PersianLayoutKind::Standard));
            false
        }
        CMD_LAYOUT_LEGACY => {
            state
                .runtime
                .set_layout_override(&state.paths, Some(PersianLayoutKind::Legacy));
            false
        }
        CMD_OPEN_EXCEPTIONS => {
            open_exceptions_file(state);
            false
        }
        CMD_QUIT => {
            delete_tray_icon(state.hwnd);
            state.popup.hide();
            state.pwhint.hide();
            state.runtime.shutdown();
            // SAFETY: Signals the UI thread message loop to exit cleanly.
            unsafe { PostQuitMessage(0) };
            true
        }
        id if id >= CMD_EXCLUDE_BASE => {
            if let Some(exe) = recent_items.get(id - CMD_EXCLUDE_BASE) {
                state.runtime.exclude_app(&state.paths, exe);
            }
            false
        }
        _ => false,
    }
}

fn show_context_menu() {
    // Snapshot menu state inside a short borrow block and drop the RefCell borrow BEFORE
    // calling modal `TrackPopupMenu`, so re-entrant `WM_APP_UI_CMD`, `TaskbarCreated`, and
    // `WM_ENDSESSION` messages can borrow `TRAY_STATE` cleanly during the modal loop.
    let snapshot = TRAY_STATE
        .try_with(|slot| {
            let guard = slot.try_borrow().ok()?;
            let state = guard.as_ref()?;
            let current_override = state
                .runtime
                .config
                .read()
                .ok()
                .and_then(|c| c.fa_layout_override);
            let recent_items = state
                .runtime
                .recent_exes
                .read()
                .ok()
                .map(|r| r.items().to_vec())
                .unwrap_or_default();
            Some(MenuSnapshot {
                hwnd: state.hwnd,
                paused: state.paused,
                current_override,
                recent_items,
            })
        })
        .ok()
        .flatten();

    let Some(snap) = snapshot else {
        return;
    };

    // SAFETY: Creates temporary popup menu destroyed before returning; no `TRAY_STATE` borrow held.
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
        return;
    };
    let Ok(layout_menu) = (unsafe { CreatePopupMenu() }) else {
        unsafe {
            let _ = DestroyMenu(menu);
        }
        return;
    };
    let Ok(recent_menu) = (unsafe { CreatePopupMenu() }) else {
        unsafe {
            let _ = DestroyMenu(layout_menu);
            let _ = DestroyMenu(menu);
        }
        return;
    };

    let selected = unsafe {
        let pause_label = if snap.paused {
            w!("Resume (Ctrl+Alt+P)")
        } else {
            w!("Pause (Ctrl+Alt+P)")
        };
        let pause_flags = if snap.paused {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        };
        let _ = AppendMenuW(menu, pause_flags, CMD_TOGGLE_PAUSE, pause_label);

        let _ = AppendMenuW(
            layout_menu,
            if snap.current_override.is_none() {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            },
            CMD_LAYOUT_AUTO,
            w!("Auto"),
        );
        let _ = AppendMenuW(
            layout_menu,
            if snap.current_override == Some(PersianLayoutKind::Standard) {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            },
            CMD_LAYOUT_ISIRI,
            w!("ISIRI 9147"),
        );
        let _ = AppendMenuW(
            layout_menu,
            if snap.current_override == Some(PersianLayoutKind::Legacy) {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            },
            CMD_LAYOUT_LEGACY,
            w!("Legacy"),
        );
        let _ = AppendMenuW(menu, MF_POPUP, layout_menu.0 as usize, w!("Layout"));

        let _ = AppendMenuW(
            menu,
            MF_STRING,
            CMD_OPEN_EXCEPTIONS,
            w!("Open Exceptions File..."),
        );

        if snap.recent_items.is_empty() {
            let _ = AppendMenuW(recent_menu, MF_STRING | MF_GRAYED, 0, w!("(none yet)"));
        } else {
            for (idx, exe) in snap.recent_items.iter().enumerate() {
                let wide = to_wide_nul(exe);
                let _ = AppendMenuW(
                    recent_menu,
                    MF_STRING,
                    CMD_EXCLUDE_BASE + idx,
                    PCWSTR(wide.as_ptr()),
                );
            }
        }
        let _ = AppendMenuW(
            menu,
            MF_POPUP,
            recent_menu.0 as usize,
            w!("Exclude Recent App"),
        );

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT, w!("Quit"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        // Required by Win32 tray-menu rules so clicking outside dismisses the popup menu cleanly.
        let _ = SetForegroundWindow(snap.hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_NONOTIFY | TPM_RETURNCMD,
            pt.x,
            pt.y,
            Some(0),
            snap.hwnd,
            None,
        )
        .0 as usize;
        // DestroyMenu destroys attached submenus automatically.
        let _ = DestroyMenu(menu);
        cmd
    };

    let _ = TRAY_STATE.try_with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            return;
        };
        let Some(ref mut state) = *guard else {
            return;
        };
        let quitting = dispatch_menu_command(state, selected, &snap.recent_items);
        if !quitting {
            drain_ui_commands(state);
        }
    });
}

fn drain_ui_commands(state: &mut TrayState) {
    while let Ok(cmd) = state.runtime.ui_rx.try_recv() {
        match cmd {
            UiCommand::ShowTabPopup {
                text,
                lang,
                anchor,
                dpi,
                ttl_ms,
            } => state.popup.show(&text, lang, anchor, dpi, ttl_ms),
            UiCommand::HideTabPopup => state.popup.hide(),
            UiCommand::UpdatePwHint {
                lang,
                caps_lock,
                flag,
                anchor,
                dpi,
            } => state.pwhint.update(lang, caps_lock, flag, anchor, dpi),
            UiCommand::HidePwHint => state.pwhint.hide(),
            UiCommand::SetPaused(paused) => {
                state.paused = paused;
                add_or_update_tray_icon(state, false);
            }
        }
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Handle session shutdown cleanly (`WM_QUERYENDSESSION => TRUE`).
    if msg == WM_QUERYENDSESSION {
        return LRESULT(1);
    }
    if msg == WM_ENDSESSION {
        if wparam.0 != 0 {
            let _ = TRAY_STATE.try_with(|slot| {
                if let Ok(mut guard) = slot.try_borrow_mut() {
                    if let Some(ref mut state) = *guard {
                        delete_tray_icon(state.hwnd);
                        state.popup.hide();
                        state.pwhint.hide();
                        state.runtime.shutdown();
                    }
                }
            });
            unsafe { PostQuitMessage(0) };
        }
        return LRESULT(0);
    }

    if msg == WM_TRAY_ICON {
        if lparam.0 as u32 == WM_RBUTTONUP {
            show_context_menu();
        }
        return LRESULT(0);
    }

    let handled = TRAY_STATE.try_with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            return None;
        };
        let Some(ref mut state) = *guard else {
            return None;
        };
        if state.taskbar_created_msg != 0 && msg == state.taskbar_created_msg {
            add_or_update_tray_icon(state, true);
            return Some(LRESULT(0));
        }
        match msg {
            WM_APP_UI_CMD => {
                drain_ui_commands(state);
                Some(LRESULT(0))
            }
            WM_DESTROY => {
                delete_tray_icon(state.hwnd);
                state.popup.hide();
                state.pwhint.hide();
                state.runtime.shutdown();
                unsafe { PostQuitMessage(0) };
                Some(LRESULT(0))
            }
            _ => None,
        }
    });

    if let Ok(Some(res)) = handled {
        return res;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub fn run_tray_app(paths: AppPaths) {
    // SAFETY: Current process module handle is always valid for the lifetime of the process.
    let hmod = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let hinstance = HINSTANCE(hmod.0);

    // SAFETY: Register hidden top-level window class (not HWND_MESSAGE) so we receive
    // broadcast `TaskbarCreated` and `WM_QUERYENDSESSION` messages.
    let wc = WNDCLASSEXW {
        cbSize: core::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(tray_wnd_proc),
        hInstance: hinstance,
        lpszClassName: TRAY_CLASS,
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassExW(&wc);
    }

    let Ok(hwnd) = (unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            TRAY_CLASS,
            w!("akl-tray"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinstance),
            None,
        )
    }) else {
        return;
    };

    let Some(popup) = TabPopupWindow::create(hinstance) else {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    };
    let Some(pwhint) = PwHintWindow::create(hinstance) else {
        drop(popup);
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    };

    // SAFETY: Registers the shell broadcast message emitted when `explorer.exe` restarts.
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    let runtime = RuntimeHandle::start(&paths, hwnd.0 as isize);

    let state = TrayState {
        hwnd,
        taskbar_created_msg,
        paths,
        runtime,
        popup,
        pwhint,
        paused: false,
    };
    add_or_update_tray_icon(&state, true);

    TRAY_STATE.with(|slot| {
        *slot.borrow_mut() = Some(state);
    });

    let mut msg = MSG::default();
    loop {
        // SAFETY: Standard Win32 UI thread message loop. Exits on WM_QUIT (0) or error (-1).
        let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if ret.0 <= 0 {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let dropped = TRAY_STATE.with(|slot| slot.borrow_mut().take());
    if let Some(mut st) = dropped {
        delete_tray_icon(st.hwnd);
        st.runtime.shutdown();
        let hwnd_to_destroy = st.hwnd;
        drop(st.popup);
        drop(st.pwhint);
        unsafe {
            let _ = DestroyWindow(hwnd_to_destroy);
        }
    }
}
