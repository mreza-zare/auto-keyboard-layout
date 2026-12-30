use crate::keygate::{GateDecision, HotkeyKind, KeyGate};
use crate::safety::FocusSafetyState;
use crate::uia::UiaWorkerHandle;
use crate::RawHookEvent;
use crossbeam_channel::{bounded, Sender};
use std::cell::Cell;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CAPITAL};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, MSG,
    PM_NOREMOVE, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
    WM_MBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_USER, WM_XBUTTONDOWN,
};

const VK_TAB: u32 = 0x09;
const VK_RETURN: u32 = 0x0D;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookControlEvent {
    TabAccepted { timestamp_ms: u64, typed_seq: u64 },
    Hotkey { kind: HotkeyKind, timestamp_ms: u64, typed_seq: u64 },
    ManualSwitch { timestamp_ms: u64 },
    MouseClick { generation: u64, timestamp_ms: u64 },
}

/// Returns `true` when a key-down on `Tab` or `Enter` may move focus to another control (e.g. a
/// password field) and must invalidate `FocusSafetyState` + trigger an async UIA re-check.
#[inline]
pub(crate) fn should_invalidate_focus_on_key(
    vk: u32,
    is_key_down: bool,
    decision: &GateDecision,
) -> bool {
    is_key_down
        && matches!(vk, VK_TAB | VK_RETURN)
        && !matches!(decision, GateDecision::IgnoreOwn | GateDecision::ConsumeTabAccept)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookError {
    SpawnFailed(String),
    KeyboardHookFailed(u32),
    MouseHookFailed(u32),
}

struct HookCtx {
    gate: Arc<KeyGate>,
    safety: Arc<FocusSafetyState>,
    uia: Arc<UiaWorkerHandle>,
    tx: Sender<RawHookEvent>,
    hold_tx: Sender<RawHookEvent>,
    ctrl_tx: Sender<HookControlEvent>,
}

thread_local! {
    static HOOK_CTX: Cell<*const HookCtx> = const { Cell::new(core::ptr::null()) };
}

/// Owns a dedicated high-priority Win32 message-loop thread running both `WH_KEYBOARD_LL` and
/// button-down-only `WH_MOUSE_LL`.
///
/// Both hook callbacks are panic-free, allocation-free, lock-free, and use `GetTickCount64()`
/// (zero COM/UIA, zero `GetWindowTextW`, zero `GetAsyncKeyState`, zero file I/O).
/// `Drop` posts `WM_QUIT` and unhooks both handles on that exact thread before joining.
pub struct HookHandle {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl HookHandle {
    pub fn start(
        gate: Arc<KeyGate>,
        safety: Arc<FocusSafetyState>,
        uia: Arc<UiaWorkerHandle>,
        tx: Sender<RawHookEvent>,
        hold_tx: Sender<RawHookEvent>,
        ctrl_tx: Sender<HookControlEvent>,
    ) -> Result<Self, HookError> {
        let (ready_tx, ready_rx) = bounded::<Result<u32, HookError>>(1);

        let thread = thread::Builder::new()
            .name("akl-ll-hook".to_owned())
            .spawn(move || {
                // SAFETY: Raise hook thread priority so OS key delivery never starves behind
                // background work. Failure is non-fatal.
                unsafe {
                    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                }

                // Initialize CapsLock toggle state once outside the hook callback.
                // SAFETY: `GetKeyState` is valid on this thread before installing hooks.
                let initial_caps = unsafe { (GetKeyState(VK_CAPITAL.0 as i32) & 0x0001) != 0 };
                gate.set_caps_lock(initial_caps);

                // SAFETY: Force creation of this thread's message queue before signaling readiness
                // so `Drop`'s `PostThreadMessageW(..., WM_QUIT, ...)` cannot race ahead of it.
                let tid = unsafe { GetCurrentThreadId() };
                let mut msg = MSG::default();
                unsafe {
                    let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE);
                }

                let ctx = Box::new(HookCtx {
                    gate,
                    safety,
                    uia,
                    tx,
                    hold_tx,
                    ctrl_tx,
                });
                let ctx_ptr = Box::into_raw(ctx);
                HOOK_CTX.with(|slot| slot.set(ctx_ptr));

                // SAFETY: Installs global low-level keyboard hook on this thread's active message
                // loop. `hmod` is `None` for current executable hooks on Win10/11.
                let kb_hook = match unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0) } {
                    Ok(h) if !h.0.is_null() => h,
                    Err(err) => {
                        let code = (err.code().0 as u32) & 0xFFFF;
                        cleanup_ctx(ctx_ptr);
                        let _ = ready_tx.send(Err(HookError::KeyboardHookFailed(code)));
                        return;
                    }
                    Ok(_) => {
                        cleanup_ctx(ctx_ptr);
                        let _ = ready_tx.send(Err(HookError::KeyboardHookFailed(0)));
                        return;
                    }
                };

                // SAFETY: Installs global low-level mouse hook (button-down only) on this exact
                // thread's active message loop.
                let mouse_hook = match unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0) } {
                    Ok(h) if !h.0.is_null() => h,
                    Err(err) => {
                        let code = (err.code().0 as u32) & 0xFFFF;
                        unhook_safe(kb_hook);
                        cleanup_ctx(ctx_ptr);
                        let _ = ready_tx.send(Err(HookError::MouseHookFailed(code)));
                        return;
                    }
                    Ok(_) => {
                        unhook_safe(kb_hook);
                        cleanup_ctx(ctx_ptr);
                        let _ = ready_tx.send(Err(HookError::MouseHookFailed(0)));
                        return;
                    }
                };

                let _ = ready_tx.send(Ok(tid));

                loop {
                    // SAFETY: Standard Win32 message loop for low-level hook delivery. Exiting on
                    // `ret.0 <= 0` handles both `WM_QUIT` (0) and error (-1).
                    let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                    if ret.0 <= 0 {
                        break;
                    }
                    unsafe {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }

                // Unhook both handles on the exact thread that installed them before freeing `ctx`.
                unhook_safe(mouse_hook);
                unhook_safe(kb_hook);
                cleanup_ctx(ctx_ptr);
            })
            .map_err(|e| HookError::SpawnFailed(e.to_string()))?;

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
                Err(HookError::SpawnFailed(err.to_string()))
            }
        }
    }
}

impl Drop for HookHandle {
    fn drop(&mut self) {
        // SAFETY: `thread_id` belongs to this handle's dedicated message-loop thread whose queue
        // was initialized via `PeekMessageW(..., PM_NOREMOVE)` before `start` returned `Ok`.
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

#[inline]
fn unhook_safe(hook: HHOOK) {
    if !hook.0.is_null() {
        // SAFETY: Hook handle was created by `SetWindowsHookExW` on this exact thread.
        unsafe {
            let _ = UnhookWindowsHookEx(hook);
        }
    }
}

#[inline]
fn cleanup_ctx(ctx_ptr: *mut HookCtx) {
    let _ = HOOK_CTX.try_with(|slot| slot.set(core::ptr::null()));
    // SAFETY: Both hooks have already been unhooked on this thread (or failed to install), so no
    // further hook callback can read `ctx_ptr`.
    unsafe {
        drop(Box::from_raw(ctx_ptr));
    }
}

// Panic-free `extern "system"` callback: Rust edition 2024 aborts on unwind across FFI.
unsafe extern "system" fn keyboard_proc(n_code: i32, w_param: WPARAM, l_param: LPARAM) -> LRESULT {
    if n_code < 0 {
        return unsafe { CallNextHookEx(None, n_code, w_param, l_param) };
    }
    let msg = w_param.0 as u32;
    let is_key_down = match msg {
        WM_KEYDOWN | WM_SYSKEYDOWN => true,
        WM_KEYUP | WM_SYSKEYUP => false,
        _ => return unsafe { CallNextHookEx(None, n_code, w_param, l_param) },
    };
    let kb_ptr = l_param.0 as *const KBDLLHOOKSTRUCT;
    if kb_ptr.is_null() {
        return unsafe { CallNextHookEx(None, n_code, w_param, l_param) };
    }
    // SAFETY: Windows provides a valid `KBDLLHOOKSTRUCT` pointer for `n_code >= 0`.
    let kb = unsafe { &*kb_ptr };

    let ctx_ptr = match HOOK_CTX.try_with(|slot| slot.get()) {
        Ok(p) if !p.is_null() => p,
        _ => return unsafe { CallNextHookEx(None, n_code, w_param, l_param) },
    };
    // SAFETY: `ctx_ptr` stays valid on this thread until both hooks are unhooked on exit.
    let ctx = unsafe { &*ctx_ptr };

    // SAFETY: `GetTickCount64` takes no arguments, never allocates, and never blocks.
    let now_ms = unsafe { GetTickCount64() };
    let decision = ctx.gate.evaluate(
        kb.vkCode,
        kb.scanCode,
        kb.flags.0,
        kb.dwExtraInfo,
        is_key_down,
        now_ms,
    );

    if should_invalidate_focus_on_key(kb.vkCode, is_key_down, &decision) {
        let generation = ctx.safety.mark_pending_focus_change();
        ctx.uia.request_check(0, generation);
    }

    match decision {
        GateDecision::IgnoreOwn | GateDecision::PassThrough => {
            unsafe { CallNextHookEx(None, n_code, w_param, l_param) }
        }
        GateDecision::HoldForReplay => {
            let ev = ctx
                .gate
                .snapshot_raw_event(kb.vkCode, kb.scanCode, kb.flags.0, is_key_down, now_ms);
            if ctx.hold_tx.try_send(ev).is_ok() {
                LRESULT(1)
            } else {
                // Fail open rather than silently dropping a real keystroke if the bounded queue is full.
                unsafe { CallNextHookEx(None, n_code, w_param, l_param) }
            }
        }
        GateDecision::ForwardAndEnqueue(ev) => {
            // Forward through the hook chain first so the OS dispatches the triggering key
            // (e.g. Space) before the worker thread wakes up and calls SendInput.
            let res = unsafe { CallNextHookEx(None, n_code, w_param, l_param) };
            let _ = ctx.tx.try_send(ev);
            res
        }
        GateDecision::ConsumeTabAccept => {
            if is_key_down {
                let _ = ctx.ctrl_tx.try_send(HookControlEvent::TabAccepted {
                    timestamp_ms: now_ms,
                    typed_seq: ctx.gate.current_typed_seq(),
                });
            }
            LRESULT(1)
        }
        GateDecision::ConsumeHotkey(kind) => {
            let _ = ctx.ctrl_tx.try_send(HookControlEvent::Hotkey {
                kind,
                timestamp_ms: now_ms,
                typed_seq: ctx.gate.current_typed_seq(),
            });
            LRESULT(1)
        }
        GateDecision::ManualSwitchDetected => {
            let _ = ctx
                .ctrl_tx
                .try_send(HookControlEvent::ManualSwitch { timestamp_ms: now_ms });
            unsafe { CallNextHookEx(None, n_code, w_param, l_param) }
        }
    }
}

// Panic-free button-down-only `WH_MOUSE_LL` callback.
unsafe extern "system" fn mouse_proc(n_code: i32, w_param: WPARAM, l_param: LPARAM) -> LRESULT {
    if n_code >= 0 {
        let msg = w_param.0 as u32;
        if matches!(
            msg,
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
        ) {
            if let Ok(ctx_ptr) = HOOK_CTX.try_with(|slot| slot.get()) {
                if !ctx_ptr.is_null() {
                    // SAFETY: `ctx_ptr` stays valid on this thread until both hooks are unhooked.
                    let ctx = unsafe { &*ctx_ptr };
                    let generation = ctx.safety.mark_pending_focus_change();
                    ctx.uia.request_check(0, generation);
                    // SAFETY: `GetTickCount64` takes no arguments, never allocates, and never blocks.
                    let now_ms = unsafe { GetTickCount64() };
                    let _ = ctx.ctrl_tx.try_send(HookControlEvent::MouseClick {
                        generation,
                        timestamp_ms: now_ms,
                    });
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, n_code, w_param, l_param) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_types::HotkeyConfig;

    #[test]
    fn test_hook_handle_starts_and_unhooks_cleanly() {
        let gate = Arc::new(KeyGate::new(HotkeyConfig::default()));
        let safety = Arc::new(FocusSafetyState::new());
        let uia = Arc::new(UiaWorkerHandle::new(Arc::clone(&safety)));
        let (tx, _rx) = bounded(64);
        let (hold_tx, _hold_rx) = bounded(64);
        let (ctrl_tx, _ctrl_rx) = bounded(16);

        let handle = HookHandle::start(gate, safety, uia, tx, hold_tx, ctrl_tx)
            .expect("HookHandle should install both WH_KEYBOARD_LL and WH_MOUSE_LL cleanly");
        drop(handle);
    }

    #[test]
    fn test_should_invalidate_focus_on_tab_and_enter_key_down() {
        let dummy_ev = RawHookEvent {
            vk: VK_TAB,
            scan: 0x0F,
            flags: 0,
            is_key_down: true,
            shift: false,
            caps_lock: false,
            ctrl: false,
            alt: false,
            win: false,
            alt_gr: false,
            timestamp_ms: 1,
            typed_seq: 1,
        };
        // Plain Tab, Shift+Tab (PassThrough), and Enter key-downs invalidate focus safety.
        assert!(should_invalidate_focus_on_key(
            VK_TAB,
            true,
            &GateDecision::ForwardAndEnqueue(dummy_ev)
        ));
        assert!(should_invalidate_focus_on_key(
            VK_TAB,
            true,
            &GateDecision::PassThrough
        ));
        assert!(should_invalidate_focus_on_key(
            VK_RETURN,
            true,
            &GateDecision::ForwardAndEnqueue(RawHookEvent {
                vk: VK_RETURN,
                ..dummy_ev
            })
        ));

        // IgnoreOwn, ConsumeTabAccept, key-up, and ordinary letter keys must NOT invalidate.
        assert!(!should_invalidate_focus_on_key(
            VK_TAB,
            true,
            &GateDecision::IgnoreOwn
        ));
        assert!(!should_invalidate_focus_on_key(
            VK_RETURN,
            true,
            &GateDecision::IgnoreOwn
        ));
        assert!(!should_invalidate_focus_on_key(
            VK_TAB,
            true,
            &GateDecision::ConsumeTabAccept
        ));
        assert!(!should_invalidate_focus_on_key(
            VK_TAB,
            false,
            &GateDecision::PassThrough
        ));
        assert!(!should_invalidate_focus_on_key(
            VK_RETURN,
            false,
            &GateDecision::PassThrough
        ));
        assert!(!should_invalidate_focus_on_key(
            0x41,
            true,
            &GateDecision::ForwardAndEnqueue(RawHookEvent {
                vk: 0x41,
                ..dummy_ev
            })
        ));
    }
}
