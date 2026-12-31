use crate::keymap_win::request_hkl;
use crate::RawHookEvent;
use core::ffi::c_void;
use core_types::DeleteSpan;
use crossbeam_channel::Receiver;
use engine::{AppProfile, PENDING_LAYOUT_GRACE_MS};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{
    CreateWaitableTimerExW, CreateWaitableTimerW, SetWaitableTimer, WaitForSingleObject,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_BACK, VK_DELETE,
    VK_DOWN, VK_END, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_NEXT, VK_PRIOR, VK_RCONTROL, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, SendMessageTimeoutW, SMTO_ABORTIFHUNG};
use zeroize::Zeroize;

pub const OWN_KEY_TAG: usize = 0x414B_4C01;
pub const REPLAYED_KEY_TAG: usize = 0x414B_4C02;
pub const VK_MENU_MASK: u16 = 0xE8;
pub const NOTEPAD_DELETE_GAP_MS: u64 = 40;
pub const NOTEPAD_CHAR_PACE_MS: u64 = 1;
pub const CHROMIUM_CHUNK_GAP_MS: u64 = 3;
pub const CHROMIUM_DELETE_GAP_MS: u64 = 12;
pub const GOOGLE_DOCS_PRE_DELETE_MS: u64 = 18;
pub const GOOGLE_DOCS_BACKSPACE_PACE_MS: u64 = 4;
pub const GOOGLE_DOCS_DELETE_GAP_MS: u64 = 25;
pub const SC_BACKSPACE: u16 = 0x0E;
pub const SC_DELETE: u16 = 0x53;
pub const SMTO_ABORTIFHUNG_MS: u32 = 150;

const HKL_REPLAY_SETTLE_MS: u64 = 8;

const EM_GETSEL: u32 = 0x00B0;
const EM_SETSEL: u32 = 0x00B1;
const EM_REPLACESEL: u32 = 0x00C2;
const LLKHF_EXTENDED_FLAG: u32 = 0x01;
const TIMER_DESIRED_ACCESS: u32 = 0x0002 | 0x0010_0000; // TIMER_MODIFY_STATE | SYNCHRONIZE
const MAX_REPLAY_BATCH: usize = 64;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModifierState {
    pub lctrl: bool,
    pub rctrl: bool,
    pub lshift: bool,
    pub rshift: bool,
    pub lalt: bool,
    pub ralt: bool,
    pub lwin: bool,
    pub rwin: bool,
}

impl ModifierState {
    #[inline]
    pub fn any(&self) -> bool {
        self.lctrl
            || self.rctrl
            || self.lshift
            || self.rshift
            || self.lalt
            || self.ralt
            || self.lwin
            || self.rwin
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputItem {
    VirtualKey {
        vk: u16,
        scan: u16,
        key_up: bool,
        extended: bool,
        extra_info: usize,
    },
    Unicode {
        unit: u16,
        key_up: bool,
        extra_info: usize,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputBatch {
    pub items: Vec<InputItem>,
    pub delay_after_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InjectError {
    AbortedStaleSeq {
        expected: u64,
        actual: u64,
    },
    SendInputMismatch {
        expected: usize,
        sent: usize,
        win32_err: u32,
    },
    EmReplaceFailed,
    InvalidTargetWindow,
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            // SAFETY: `self.0` is an owned Win32 kernel handle closed exactly once on Drop.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

#[inline]
pub(crate) fn tick_count_ms() -> u64 {
    // SAFETY: `GetTickCount64` takes no arguments and is monotonic and wrap-free.
    unsafe { GetTickCount64() }
}

#[inline]
pub(crate) fn vk_is_extended(vk: u16) -> bool {
    matches!(
        vk,
        x if x == VK_RCONTROL.0
            || x == VK_RMENU.0
            || x == VK_LWIN.0
            || x == VK_RWIN.0
            || x == VK_DELETE.0
            || x == VK_INSERT.0
            || x == VK_HOME.0
            || x == VK_END.0
            || x == VK_PRIOR.0
            || x == VK_NEXT.0
            || x == VK_LEFT.0
            || x == VK_RIGHT.0
            || x == VK_UP.0
            || x == VK_DOWN.0
    )
}

/// Splits `text` between adjacent identical Unicode scalars so Chromium/Blink/Slate do not
/// coalesce or drop repeated characters (e.g. `rr -> r`) inside a single `SendInput` call.
pub fn build_chromium_split_chunks(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut chunks = Vec::new();
    let mut chunk_start = 0;
    let mut prev: Option<char> = None;

    for (idx, ch) in text.char_indices() {
        if prev == Some(ch) {
            chunks.push(&text[chunk_start..idx]);
            chunk_start = idx;
        }
        prev = Some(ch);
    }
    chunks.push(&text[chunk_start..]);
    chunks
}

/// Emits `VK_MENU_MASK` (0xE8) down+up tagged `OWN_KEY_TAG` before releasing any held modifiers
/// so Windows does not interpret the release as an `Alt+Shift` / `Ctrl+Shift` switch or menu
/// activation.
pub fn build_modifier_release_with_mask(held: ModifierState) -> Vec<InputItem> {
    if !held.any() {
        return Vec::new();
    }

    let mut items = Vec::with_capacity(10);
    items.push(InputItem::VirtualKey {
        vk: VK_MENU_MASK,
        scan: 0,
        key_up: false,
        extended: false,
        extra_info: OWN_KEY_TAG,
    });
    items.push(InputItem::VirtualKey {
        vk: VK_MENU_MASK,
        scan: 0,
        key_up: true,
        extended: false,
        extra_info: OWN_KEY_TAG,
    });

    // Note: `VK_RSHIFT` is intentionally non-extended in Win32 hardware scan codes (extended bit 0),
    // while `VK_RCONTROL`, `VK_RMENU`, `VK_LWIN`, and `VK_RWIN` require `KEYEVENTF_EXTENDEDKEY`.
    let candidates = [
        (held.lctrl, VK_LCONTROL.0),
        (held.rctrl, VK_RCONTROL.0),
        (held.lshift, VK_LSHIFT.0),
        (held.rshift, VK_RSHIFT.0),
        (held.lalt, VK_LMENU.0),
        (held.ralt, VK_RMENU.0),
        (held.lwin, VK_LWIN.0),
        (held.rwin, VK_RWIN.0),
    ];
    for (is_held, vk) in candidates {
        if is_held {
            items.push(InputItem::VirtualKey {
                vk,
                scan: 0,
                key_up: true,
                extended: vk_is_extended(vk),
                extra_info: OWN_KEY_TAG,
            });
        }
    }
    items
}

fn push_char_unicode_items(items: &mut Vec<InputItem>, ch: char) {
    let mut units = [0u16; 2];
    let encoded = ch.encode_utf16(&mut units);
    // Emit both key-downs before key-ups so non-BMP surrogate pairs stay unambiguously paired
    // within a single `SendInput` batch.
    for &unit in encoded.iter() {
        items.push(InputItem::Unicode {
            unit,
            key_up: false,
            extra_info: OWN_KEY_TAG,
        });
    }
    for &unit in encoded.iter() {
        items.push(InputItem::Unicode {
            unit,
            key_up: true,
            extra_info: OWN_KEY_TAG,
        });
    }
}

/// Builds ordered `SendInput` batches honoring `span.vk_back_count`, modifier masking,
/// Win11 Notepad `RichEditD2DPT` delete gap + single-scalar Unicode pacing, and Chromium
/// repeated-character chunk splitting. Never emits RTL `Shift+Left`.
pub fn build_send_input_batches(
    span: DeleteSpan,
    text: &str,
    trailing_space: bool,
    held_mods: ModifierState,
    app: &AppProfile,
) -> Vec<InputBatch> {
    let mut batches = Vec::new();

    let mod_release = build_modifier_release_with_mask(held_mods);
    if !mod_release.is_empty() {
        batches.push(InputBatch {
            items: mod_release,
            delay_after_ms: 0,
        });
    }

    if span.vk_back_count > 0 {
        if app.slow_web_editor {
            // Let canvas editors (Google Docs) finish async Space / auto-capitalize DOM
            // mutations before the first Backspace arrives, and pace each VK_BACK so
            // back-to-back deletes are never collapsed.
            batches.push(InputBatch {
                items: Vec::new(),
                delay_after_ms: GOOGLE_DOCS_PRE_DELETE_MS,
            });
            for i in 0..span.vk_back_count {
                let is_last = i + 1 == span.vk_back_count;
                batches.push(InputBatch {
                    items: vec![
                        InputItem::VirtualKey {
                            vk: VK_BACK.0,
                            scan: SC_BACKSPACE,
                            key_up: false,
                            extended: false,
                            extra_info: OWN_KEY_TAG,
                        },
                        InputItem::VirtualKey {
                            vk: VK_BACK.0,
                            scan: SC_BACKSPACE,
                            key_up: true,
                            extended: false,
                            extra_info: OWN_KEY_TAG,
                        },
                    ],
                    delay_after_ms: if is_last {
                        GOOGLE_DOCS_DELETE_GAP_MS
                    } else {
                        GOOGLE_DOCS_BACKSPACE_PACE_MS
                    },
                });
            }
        } else {
            let emit_drop_completion = app.drop_completion && !trailing_space;
            let mut del_items = Vec::with_capacity(
                span.vk_back_count * 2 + if emit_drop_completion { 2 } else { 0 },
            );
            if emit_drop_completion {
                del_items.push(InputItem::VirtualKey {
                    vk: VK_DELETE.0,
                    scan: SC_DELETE,
                    key_up: false,
                    extended: true,
                    extra_info: OWN_KEY_TAG,
                });
                del_items.push(InputItem::VirtualKey {
                    vk: VK_DELETE.0,
                    scan: SC_DELETE,
                    key_up: true,
                    extended: true,
                    extra_info: OWN_KEY_TAG,
                });
            }
            for _ in 0..span.vk_back_count {
                del_items.push(InputItem::VirtualKey {
                    vk: VK_BACK.0,
                    scan: SC_BACKSPACE,
                    key_up: false,
                    extended: false,
                    extra_info: OWN_KEY_TAG,
                });
                del_items.push(InputItem::VirtualKey {
                    vk: VK_BACK.0,
                    scan: SC_BACKSPACE,
                    key_up: true,
                    extended: false,
                    extra_info: OWN_KEY_TAG,
                });
            }
            batches.push(InputBatch {
                items: del_items,
                delay_after_ms: if app.notepad_d2d_pacing {
                    NOTEPAD_DELETE_GAP_MS
                } else if app.split_chromium_repeats {
                    CHROMIUM_DELETE_GAP_MS
                } else {
                    0
                },
            });
        }
    }

    if app.notepad_d2d_pacing {
        let start_idx = batches.len();
        for ch in text.chars() {
            let mut items = Vec::with_capacity(4);
            push_char_unicode_items(&mut items, ch);
            batches.push(InputBatch {
                items,
                delay_after_ms: NOTEPAD_CHAR_PACE_MS,
            });
        }
        if trailing_space {
            let mut items = Vec::with_capacity(2);
            push_char_unicode_items(&mut items, ' ');
            batches.push(InputBatch {
                items,
                delay_after_ms: 0,
            });
        }
        if batches.len() > start_idx {
            if let Some(last) = batches.last_mut() {
                last.delay_after_ms = 0;
            }
        }
    } else if app.split_chromium_repeats {
        let start_idx = batches.len();
        let chunks = build_chromium_split_chunks(text);
        let append_space_to_last = trailing_space && !chunks.is_empty() && !text.ends_with(' ');

        for (i, chunk) in chunks.iter().enumerate() {
            let mut items = Vec::with_capacity(chunk.len() * 2 + 2);
            for ch in chunk.chars() {
                push_char_unicode_items(&mut items, ch);
            }
            if append_space_to_last && i + 1 == chunks.len() {
                push_char_unicode_items(&mut items, ' ');
            }
            batches.push(InputBatch {
                items,
                delay_after_ms: CHROMIUM_CHUNK_GAP_MS,
            });
        }

        if trailing_space && !append_space_to_last {
            let mut items = Vec::with_capacity(2);
            push_char_unicode_items(&mut items, ' ');
            batches.push(InputBatch {
                items,
                delay_after_ms: 0,
            });
        }

        if batches.len() > start_idx {
            if let Some(last) = batches.last_mut() {
                last.delay_after_ms = 0;
            }
        }
    } else if !text.is_empty() || trailing_space {
        let mut items = Vec::with_capacity(text.len() * 2 + 2);
        for ch in text.chars() {
            push_char_unicode_items(&mut items, ch);
        }
        if trailing_space {
            push_char_unicode_items(&mut items, ' ');
        }
        batches.push(InputBatch {
            items,
            delay_after_ms: 0,
        });
    }

    batches
}

/// Converts a held `RawHookEvent` into a replay `InputItem` tagged `REPLAYED_KEY_TAG`.
pub fn raw_hook_event_to_input_item(ev: RawHookEvent) -> InputItem {
    let extended = (ev.flags & LLKHF_EXTENDED_FLAG) != 0 || vk_is_extended(ev.vk as u16);
    InputItem::VirtualKey {
        vk: ev.vk as u16,
        scan: ev.scan as u16,
        key_up: !ev.is_key_down,
        extended,
        extra_info: REPLAYED_KEY_TAG,
    }
}

fn to_win32_input(item: InputItem) -> INPUT {
    let ki = match item {
        InputItem::VirtualKey {
            vk,
            scan,
            key_up,
            extended,
            extra_info,
        } => {
            let mut flags = KEYBD_EVENT_FLAGS(0);
            if key_up {
                flags |= KEYEVENTF_KEYUP;
            }
            if extended {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: extra_info,
            }
        }
        InputItem::Unicode {
            unit,
            key_up,
            extra_info,
        } => {
            let mut flags = KEYEVENTF_UNICODE;
            if key_up {
                flags |= KEYEVENTF_KEYUP;
            }
            KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: unit,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: extra_info,
            }
        }
    };

    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki },
    }
}

pub(crate) fn send_input_items(items: &[InputItem]) -> Result<(), InjectError> {
    if items.is_empty() {
        return Ok(());
    }
    let mut inputs: Vec<INPUT> = items.iter().copied().map(to_win32_input).collect();
    // SAFETY: `inputs` is a contiguous slice of initialized `INPUT` structs with exact `cbSize`.
    let sent = unsafe { SendInput(&inputs, core::mem::size_of::<INPUT>() as i32) } as usize;
    let err = if sent != inputs.len() {
        // SAFETY: `GetLastError` reads the calling thread's last-error slot immediately.
        unsafe { GetLastError().0 }
    } else {
        0
    };
    // Scrub code units/scan codes from the temporary heap buffer before freeing.
    for input in &mut inputs {
        input.Anonymous.ki.wScan = 0;
        input.Anonymous.ki.wVk = VIRTUAL_KEY(0);
    }
    if sent != inputs.len() {
        return Err(InjectError::SendInputMismatch {
            expected: inputs.len(),
            sent,
            win32_err: err,
        });
    }
    Ok(())
}

thread_local! {
    /// Reusable per-thread high-resolution waitable timer so paced injections (Win11 Notepad,
    /// Google Docs, Chromium) never churn Win32 kernel objects via `CreateWaitableTimerExW`/`CloseHandle`.
    static REUSABLE_WAITABLE_TIMER: core::cell::RefCell<Option<OwnedHandle>> =
        const { core::cell::RefCell::new(None) };
}

fn create_high_res_timer() -> Option<OwnedHandle> {
    // SAFETY: Prefer high-resolution waitable timer (Win10 1803+) and fall back to standard
    // waitable timer on older Win10 1607+ builds.
    let timer = unsafe {
        CreateWaitableTimerExW(
            None,
            None,
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            TIMER_DESIRED_ACCESS,
        )
        .or_else(|_| CreateWaitableTimerW(None, false, None))
    };
    timer.ok().map(OwnedHandle)
}

pub(crate) fn sleep_ms_high_res(ms: u64) {
    if ms == 0 {
        return;
    }
    let due_time: i64 = -(ms.min(60_000) as i64 * 10_000);
    let timeout_ms = ms.saturating_add(50).min(500) as u32;

    let waited = REUSABLE_WAITABLE_TIMER
        .try_with(|cell| {
            let mut slot = cell.borrow_mut();
            if slot.is_none() {
                *slot = create_high_res_timer();
            }
            let Some(ref owned) = *slot else {
                return false;
            };
            // SAFETY: `due_time` is a valid stack slot expressing relative 100 ns intervals, and
            // `owned.0` stays alive across `SetWaitableTimer` + `WaitForSingleObject`.
            if unsafe { SetWaitableTimer(owned.0, &due_time, 0, None, None, false) }.is_err() {
                return false;
            }
            unsafe {
                let _ = WaitForSingleObject(owned.0, timeout_ms);
            }
            true
        })
        .unwrap_or(false);

    if !waited {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

fn mark_pending_and_request_hkl(
    hwnd_focus: isize,
    hwnd_fg: isize,
    target_hkl: isize,
    pending_self_switch_until_ms: Option<&AtomicU64>,
) {
    if target_hkl == 0 {
        return;
    }
    if let Some(slot) = pending_self_switch_until_ms {
        let deadline = tick_count_ms().saturating_add(PENDING_LAYOUT_GRACE_MS);
        slot.fetch_max(deadline, Ordering::AcqRel);
    }
    let _ = request_hkl(hwnd_focus, hwnd_fg, target_hkl);
}

enum EmOutcome {
    Replaced,
    Unsupported,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EmGetSelCheck {
    Ready,
    Unsupported,
    Failed,
}

/// Returns `true` ONLY for classic Win32 `Edit` / `RichEdit` control classes that reliably
/// implement cross-process `EM_GETSEL` + `EM_SETSEL` + `EM_REPLACESEL`. Explicitly excludes
/// `RichEditD2DPT` (Win11 Notepad), Chromium/Electron (`Chrome_WidgetWin_*`), Qt, Mozilla,
/// Scintilla, WPF, and other custom frameworks so foreign windows fall through cleanly to
/// `SendInput`.
pub fn is_win32_edit_class(class_name: &str) -> bool {
    class_name.eq_ignore_ascii_case("Edit")
        || class_name.eq_ignore_ascii_case("RichEdit")
        || class_name.eq_ignore_ascii_case("RichEdit20A")
        || class_name.eq_ignore_ascii_case("RichEdit20W")
        || class_name.eq_ignore_ascii_case("RICHEDIT50W")
        || class_name.eq_ignore_ascii_case("RICHEDIT60W")
}

/// Evaluates an `EM_GETSEL` result before any mutation (`EM_SETSEL` / `EM_REPLACESEL`).
/// - Active non-empty user selection (`sel_start != sel_end`) aborts (`Failed`) to avoid
///   clobbering selected text.
/// - Collapsed caret behind `utf16_len` (e.g. `(0, 0)` on a non-Edit control or an in-flight
///   `Space` that has not yet reached the target UI queue) returns `Unsupported` so the caller
///   falls back cleanly to `SendInput` without dropping the replacement.
#[inline]
pub(crate) fn classify_em_getsel_outcome(
    sel_start: u32,
    sel_end: u32,
    utf16_len: usize,
) -> EmGetSelCheck {
    if sel_start != sel_end {
        return EmGetSelCheck::Failed;
    }
    if (sel_end as usize) < utf16_len {
        return EmGetSelCheck::Unsupported;
    }
    EmGetSelCheck::Ready
}

fn hwnd_is_win32_edit(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    // SAFETY: `GetClassNameW` writes at most `buf.len()` UTF-16 code units into `buf`.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 || (len as usize) >= buf.len() {
        return false;
    }
    let mut ascii = [0u8; 64];
    let slice = &buf[..len as usize];
    for (dst, &unit) in ascii.iter_mut().zip(slice.iter()) {
        if unit > 0x7F {
            return false;
        }
        *dst = unit as u8;
    }
    let Ok(class_name) = core::str::from_utf8(&ascii[..slice.len()]) else {
        return false;
    };
    is_win32_edit_class(class_name)
}

fn try_em_replace(
    hwnd_focus: isize,
    span: DeleteSpan,
    text: &str,
    trailing_space: bool,
) -> EmOutcome {
    let hwnd = HWND(hwnd_focus as *mut c_void);
    if !hwnd_is_win32_edit(hwnd) {
        return EmOutcome::Unsupported;
    }

    let mut sel_start: u32 = 0;
    let mut sel_end: u32 = 0;
    let mut msg_result: usize = 0;

    // SAFETY: `SendMessageTimeoutW` with `SMTO_ABORTIFHUNG` never blocks indefinitely on hung UI
    // threads; `sel_start` and `sel_end` are valid writable `u32` stack slots.
    let ok = unsafe {
        SendMessageTimeoutW(
            hwnd,
            EM_GETSEL,
            WPARAM((&mut sel_start as *mut u32) as usize),
            LPARAM((&mut sel_end as *mut u32) as isize),
            SMTO_ABORTIFHUNG,
            SMTO_ABORTIFHUNG_MS,
            Some(&mut msg_result),
        )
    };
    if ok.0 == 0 {
        return EmOutcome::Unsupported;
    }
    match classify_em_getsel_outcome(sel_start, sel_end, span.utf16_len) {
        EmGetSelCheck::Ready => {}
        EmGetSelCheck::Unsupported => return EmOutcome::Unsupported,
        EmGetSelCheck::Failed => return EmOutcome::Failed,
    }

    let replace_start = sel_end - span.utf16_len as u32;
    let mut set_result: usize = 0;
    // SAFETY: Non-blocking `SendMessageTimeoutW` with `SMTO_ABORTIFHUNG`.
    let set_ok = unsafe {
        SendMessageTimeoutW(
            hwnd,
            EM_SETSEL,
            WPARAM(replace_start as usize),
            LPARAM(sel_end as isize),
            SMTO_ABORTIFHUNG,
            SMTO_ABORTIFHUNG_MS,
            Some(&mut set_result),
        )
    };
    if set_ok.0 == 0 {
        return EmOutcome::Failed;
    }

    let mut replacement: Vec<u16> = text.encode_utf16().collect();
    if trailing_space {
        replacement.push(b' ' as u16);
    }
    replacement.push(0);

    let mut rep_result: usize = 0;
    // SAFETY: `replacement` is NUL-terminated UTF-16 and stays alive for the synchronous timeout
    // call (`SMTO_ABORTIFHUNG`). Zeroized immediately after the call returns.
    let rep_ok = unsafe {
        SendMessageTimeoutW(
            hwnd,
            EM_REPLACESEL,
            WPARAM(1),
            LPARAM(replacement.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            SMTO_ABORTIFHUNG_MS,
            Some(&mut rep_result),
        )
    };
    replacement.zeroize();

    if rep_ok.0 == 0 {
        EmOutcome::Failed
    } else {
        EmOutcome::Replaced
    }
}

fn drain_and_replay_with<F>(
    hold_rx: &Receiver<RawHookEvent>,
    mut send_batch: F,
) -> Result<(), InjectError>
where
    F: FnMut(&[InputItem]) -> Result<(), InjectError>,
{
    let mut items = Vec::with_capacity(MAX_REPLAY_BATCH);
    loop {
        items.clear();
        for ev in hold_rx.try_iter().take(MAX_REPLAY_BATCH) {
            items.push(raw_hook_event_to_input_item(ev));
        }
        if items.is_empty() {
            return Ok(());
        }
        if let Err(err) = send_batch(&items) {
            // Do not leave stale events stranded in `hold_rx` for a later unrelated injection.
            while hold_rx.try_recv().is_ok() {}
            return Err(err);
        }
    }
}

fn finish_inject_with<F>(
    is_injecting: &AtomicBool,
    hold_rx: &Receiver<RawHookEvent>,
    mut send_batch: F,
) -> Result<(), InjectError>
where
    F: FnMut(&[InputItem]) -> Result<(), InjectError>,
{
    // Drain while `is_injecting` is still `true` (replayed keys carry `REPLAYED_KEY_TAG` and
    // bypass the gate) so newly typed real keys cannot jump ahead of held keys.
    let first = drain_and_replay_with(hold_rx, &mut send_batch);
    is_injecting.store(false, Ordering::Release);
    // Drain once more immediately after flipping `false` to catch any straggler enqueued during
    // the atomic transition.
    let second = drain_and_replay_with(hold_rx, &mut send_batch);
    first.and(second)
}

struct InjectGuard<'a> {
    is_injecting: &'a AtomicBool,
    hold_rx: &'a Receiver<RawHookEvent>,
    finished: bool,
}

impl<'a> InjectGuard<'a> {
    fn acquire(is_injecting: &'a AtomicBool, hold_rx: &'a Receiver<RawHookEvent>) -> Self {
        is_injecting.store(true, Ordering::Release);
        Self {
            is_injecting,
            hold_rx,
            finished: false,
        }
    }

    fn finish(mut self) -> Result<(), InjectError> {
        self.finished = true;
        finish_inject_with(self.is_injecting, self.hold_rx, send_input_items)
    }
}

impl Drop for InjectGuard<'_> {
    fn drop(&mut self) {
        if !self.finished {
            let _ = finish_inject_with(self.is_injecting, self.hold_rx, send_input_items);
        }
    }
}

/// Replaces `span` with `text` (+ optional trailing space) safely:
/// 1. Aborts cleanly before deleting anything if `typed_seq != expected_seq`.
/// 2. Raises `is_injecting` (RAII-guarded) so incoming real keys are held in `hold_rx`.
/// 3. Uses `EM_GETSEL`/`EM_SETSEL`/`EM_REPLACESEL` (`SMTO_ABORTIFHUNG = 150 ms`) when enabled,
///    otherwise paced `SendInput` batches with high-res waitable timer and count verification.
/// 4. Updates `pending_self_switch_until_ms` before calling `request_hkl`.
/// 5. Lowers `is_injecting` and replays held keys tagged `REPLAYED_KEY_TAG`.
#[allow(clippy::too_many_arguments)]
pub fn inject_replacement(
    hwnd_focus: isize,
    hwnd_fg: isize,
    span: DeleteSpan,
    text: &str,
    trailing_space: bool,
    target_hkl: isize,
    app: &AppProfile,
    held_mods: ModifierState,
    typed_seq: &AtomicU64,
    expected_seq: u64,
    is_injecting: &AtomicBool,
    pending_self_switch_until_ms: Option<&AtomicU64>,
    hold_rx: &Receiver<RawHookEvent>,
) -> Result<(), InjectError> {
    let actual_seq = typed_seq.load(Ordering::Acquire);
    if actual_seq != expected_seq {
        return Err(InjectError::AbortedStaleSeq {
            expected: expected_seq,
            actual: actual_seq,
        });
    }
    if hwnd_focus == 0 && hwnd_fg == 0 {
        return Err(InjectError::InvalidTargetWindow);
    }

    let guard = InjectGuard::acquire(is_injecting, hold_rx);

    if app.word_prepare_layout {
        mark_pending_and_request_hkl(hwnd_focus, hwnd_fg, target_hkl, pending_self_switch_until_ms);
    }

    let mut remaining_mods = held_mods;
    if app.use_em_replace && hwnd_focus != 0 {
        if remaining_mods.any() {
            let release = build_modifier_release_with_mask(remaining_mods);
            send_input_items(&release)?;
            remaining_mods = ModifierState::default();
        }
        match try_em_replace(hwnd_focus, span, text, trailing_space) {
            EmOutcome::Replaced => {
                if !app.word_prepare_layout {
                    mark_pending_and_request_hkl(
                        hwnd_focus,
                        hwnd_fg,
                        target_hkl,
                        pending_self_switch_until_ms,
                    );
                    if target_hkl != 0 && !hold_rx.is_empty() {
                        sleep_ms_high_res(HKL_REPLAY_SETTLE_MS);
                    }
                }
                return guard.finish();
            }
            EmOutcome::Failed => return Err(InjectError::EmReplaceFailed),
            EmOutcome::Unsupported => {}
        }
    }

    let batches = build_send_input_batches(span, text, trailing_space, remaining_mods, app);
    for batch in &batches {
        if !batch.items.is_empty() {
            send_input_items(&batch.items)?;
        }
        if batch.delay_after_ms > 0 {
            sleep_ms_high_res(batch.delay_after_ms);
        }
    }

    if !app.word_prepare_layout {
        mark_pending_and_request_hkl(hwnd_focus, hwnd_fg, target_hkl, pending_self_switch_until_ms);
        if target_hkl != 0 && !hold_rx.is_empty() {
            sleep_ms_high_res(HKL_REPLAY_SETTLE_MS);
        }
    }

    guard.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossbeam_channel::bounded;
    use engine::AppKind;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_BACK, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU,
        VK_RSHIFT, VK_RWIN,
    };

    #[test]
    fn test_chromium_split_chunks_and_separate_batches() {
        assert_eq!(build_chromium_split_chunks(""), Vec::<&str>::new());
        assert_eq!(build_chromium_split_chunks("سلام"), vec!["سلام"]);
        assert_eq!(build_chromium_split_chunks("hello"), vec!["hel", "lo"]);
        assert_eq!(build_chromium_split_chunks("rr"), vec!["r", "r"]);
        assert_eq!(build_chromium_split_chunks("aaa"), vec!["a", "a", "a"]);
        assert_eq!(
            build_chromium_split_chunks("bookkeeper"),
            vec!["bo", "ok", "ke", "eper"]
        );
        assert_eq!(build_chromium_split_chunks("ممنون"), vec!["م", "منون"]);
        assert_eq!(build_chromium_split_chunks("😀😀"), vec!["😀", "😀"]);

        let chrome = AppProfile::for_kind(AppKind::Chromium);
        let batches = build_send_input_batches(
            DeleteSpan::of("carry"),
            "hello",
            true,
            ModifierState::default(),
            &chrome,
        );
        assert_eq!(batches.len(), 3);
        assert_eq!(batches[0].items.len(), 10);
        assert_eq!(batches[1].delay_after_ms, CHROMIUM_CHUNK_GAP_MS);
        let chunk1_units: Vec<u16> = batches[1]
            .items
            .iter()
            .filter_map(|i| match i {
                InputItem::Unicode {
                    unit,
                    key_up: false,
                    extra_info,
                } => {
                    assert_eq!(*extra_info, OWN_KEY_TAG);
                    Some(*unit)
                }
                _ => None,
            })
            .collect();
        assert_eq!(String::from_utf16_lossy(&chunk1_units), "hel");

        let chunk2_units: Vec<u16> = batches[2]
            .items
            .iter()
            .filter_map(|i| match i {
                InputItem::Unicode {
                    unit,
                    key_up: false,
                    extra_info,
                } => {
                    assert_eq!(*extra_info, OWN_KEY_TAG);
                    Some(*unit)
                }
                _ => None,
            })
            .collect();
        assert_eq!(String::from_utf16_lossy(&chunk2_units), "lo ");
        assert_eq!(batches[2].delay_after_ms, 0);

        let space_split = build_send_input_batches(
            DeleteSpan::of("a "),
            "b ",
            true,
            ModifierState::default(),
            &chrome,
        );
        assert_eq!(space_split.len(), 3);
        assert_eq!(space_split[1].delay_after_ms, CHROMIUM_CHUNK_GAP_MS);
        assert_eq!(space_split[2].delay_after_ms, 0);
    }

    #[test]
    fn test_send_input_uses_vk_back_count_masks_modifiers_never_emits_shift_left_and_sets_notepad_40ms_gap()
    {
        let emoji_span = DeleteSpan::of("😀");
        assert_eq!(emoji_span.utf16_len, 2);
        assert_eq!(emoji_span.vk_back_count, 1);

        let held = ModifierState {
            lctrl: true,
            rctrl: true,
            lshift: true,
            rshift: true,
            lalt: true,
            ralt: true,
            lwin: true,
            rwin: true,
        };
        let mask_items = build_modifier_release_with_mask(held);
        assert!(mask_items.len() >= 10);
        assert_eq!(
            mask_items[0],
            InputItem::VirtualKey {
                vk: VK_MENU_MASK,
                scan: 0,
                key_up: false,
                extended: false,
                extra_info: OWN_KEY_TAG,
            }
        );
        assert_eq!(
            mask_items[1],
            InputItem::VirtualKey {
                vk: VK_MENU_MASK,
                scan: 0,
                key_up: true,
                extended: false,
                extra_info: OWN_KEY_TAG,
            }
        );
        for item in &mask_items[2..] {
            match *item {
                InputItem::VirtualKey {
                    vk,
                    key_up,
                    extended,
                    extra_info,
                    ..
                } => {
                    assert!(key_up);
                    assert_eq!(extra_info, OWN_KEY_TAG);
                    if vk == VK_RCONTROL.0
                        || vk == VK_RMENU.0
                        || vk == VK_LWIN.0
                        || vk == VK_RWIN.0
                    {
                        assert!(extended, "expected extended flag for vk={vk:#x}");
                    }
                    if vk == VK_LCONTROL.0
                        || vk == VK_LMENU.0
                        || vk == VK_LSHIFT.0
                        || vk == VK_RSHIFT.0
                    {
                        assert!(!extended, "expected non-extended flag for vk={vk:#x}");
                    }
                }
                _ => panic!("expected VirtualKey release item"),
            }
        }
        assert!(build_modifier_release_with_mask(ModifierState::default()).is_empty());

        let notepad = AppProfile::for_kind(AppKind::NotepadWin11);
        let batches = build_send_input_batches(emoji_span, "a😀b", true, held, &notepad);
        assert_eq!(batches.len(), 6);
        assert_eq!(batches[0].items.len(), mask_items.len());
        assert_eq!(batches[0].delay_after_ms, 0);

        assert_eq!(
            batches[1].items,
            vec![
                InputItem::VirtualKey {
                    vk: VK_BACK.0,
                    scan: SC_BACKSPACE,
                    key_up: false,
                    extended: false,
                    extra_info: OWN_KEY_TAG,
                },
                InputItem::VirtualKey {
                    vk: VK_BACK.0,
                    scan: SC_BACKSPACE,
                    key_up: true,
                    extended: false,
                    extra_info: OWN_KEY_TAG,
                },
            ]
        );
        assert_eq!(batches[1].delay_after_ms, NOTEPAD_DELETE_GAP_MS);
        assert_eq!(NOTEPAD_DELETE_GAP_MS, 40);

        assert_eq!(batches[2].items.len(), 2);
        assert_eq!(batches[2].delay_after_ms, NOTEPAD_CHAR_PACE_MS);

        let mut expected_emoji_units = [0u16; 2];
        "😀".chars().next().unwrap().encode_utf16(&mut expected_emoji_units);
        assert_eq!(batches[3].items.len(), 4);
        assert!(matches!(
            batches[3].items[0],
            InputItem::Unicode { unit, key_up: false, extra_info: OWN_KEY_TAG } if unit == expected_emoji_units[0]
        ));
        assert!(matches!(
            batches[3].items[1],
            InputItem::Unicode { unit, key_up: false, extra_info: OWN_KEY_TAG } if unit == expected_emoji_units[1]
        ));
        assert!(matches!(
            batches[3].items[2],
            InputItem::Unicode { unit, key_up: true, extra_info: OWN_KEY_TAG } if unit == expected_emoji_units[0]
        ));
        assert!(matches!(
            batches[3].items[3],
            InputItem::Unicode { unit, key_up: true, extra_info: OWN_KEY_TAG } if unit == expected_emoji_units[1]
        ));
        assert_eq!(batches[3].delay_after_ms, NOTEPAD_CHAR_PACE_MS);

        assert_eq!(batches[4].items.len(), 2);
        assert_eq!(batches[4].delay_after_ms, NOTEPAD_CHAR_PACE_MS);
        assert_eq!(batches[5].items.len(), 2);
        assert_eq!(batches[5].delay_after_ms, 0);

        for batch in &batches {
            for item in &batch.items {
                if let InputItem::VirtualKey { vk, .. } = *item {
                    assert_ne!(vk, VK_LEFT.0, "must never emit Shift+Left / VK_LEFT");
                }
            }
        }

        let replayed = raw_hook_event_to_input_item(RawHookEvent {
            vk: VK_RCONTROL.0 as u32,
            scan: 0x1D,
            flags: 0x01,
            is_key_down: true,
            shift: false,
            caps_lock: false,
            ctrl: true,
            alt: false,
            win: false,
            alt_gr: false,
            timestamp_ms: 123,
            typed_seq: 0,
        });
        assert_eq!(
            replayed,
            InputItem::VirtualKey {
                vk: VK_RCONTROL.0,
                scan: 0x1D,
                key_up: false,
                extended: true,
                extra_info: REPLAYED_KEY_TAG,
            }
        );
    }

    #[test]
    fn test_inject_aborts_before_delete_if_typed_seq_moved() {
        let typed_seq = AtomicU64::new(42);
        let is_injecting = AtomicBool::new(false);
        let pending_self_switch = AtomicU64::new(0);
        let (_hold_tx, hold_rx) = bounded::<RawHookEvent>(32);
        let app = AppProfile::for_kind(AppKind::Standard);

        let res = inject_replacement(
            0,
            0,
            DeleteSpan::of("sghl "),
            "سلام",
            true,
            0xF025_0429,
            &app,
            ModifierState::default(),
            &typed_seq,
            41,
            &is_injecting,
            Some(&pending_self_switch),
            &hold_rx,
        );

        assert_eq!(
            res,
            Err(InjectError::AbortedStaleSeq {
                expected: 41,
                actual: 42,
            })
        );
        assert!(!is_injecting.load(Ordering::Acquire));
        assert_eq!(pending_self_switch.load(Ordering::Acquire), 0);

        // Passing an older RawHookEvent.typed_seq captured by KeyGate::evaluate aborts cleanly.
        let gate = crate::keygate::KeyGate::new(core_types::HotkeyConfig::default());
        let ev1 = match gate.evaluate(0x41, 0x1E, 0, 0, true, 10) {
            crate::keygate::GateDecision::ForwardAndEnqueue(ev) => ev,
            other => panic!("expected ForwardAndEnqueue, got {other:?}"),
        };
        let ev2 = match gate.evaluate(0x42, 0x30, 0, 0, true, 11) {
            crate::keygate::GateDecision::ForwardAndEnqueue(ev) => ev,
            other => panic!("expected ForwardAndEnqueue, got {other:?}"),
        };
        assert!(ev2.typed_seq > ev1.typed_seq);
        let stale_res = inject_replacement(
            0,
            0,
            DeleteSpan::of("a "),
            "ش",
            true,
            0xF025_0429,
            &app,
            ModifierState::default(),
            gate.typed_seq(),
            ev1.typed_seq,
            gate.is_injecting(),
            Some(gate.pending_self_switch_until_ms()),
            &hold_rx,
        );
        assert_eq!(
            stale_res,
            Err(InjectError::AbortedStaleSeq {
                expected: ev1.typed_seq,
                actual: ev2.typed_seq,
            })
        );
    }

    fn dummy_hook_event(seq: u32) -> RawHookEvent {
        RawHookEvent {
            vk: 0x41 + (seq % 26),
            scan: seq,
            flags: 0,
            is_key_down: seq % 2 == 0,
            shift: false,
            caps_lock: false,
            ctrl: false,
            alt: false,
            win: false,
            alt_gr: false,
            timestamp_ms: seq as u64,
            typed_seq: seq as u64,
        }
    }

    #[test]
    fn test_finish_inject_drains_over_64_held_events_in_order_while_is_injecting_stays_true() {
        let total = 140u32;
        let (hold_tx, hold_rx) = bounded::<RawHookEvent>(total as usize + 4);
        for i in 0..total {
            hold_tx.send(dummy_hook_event(i)).unwrap();
        }

        let is_injecting = AtomicBool::new(true);
        let mut batch_sizes = Vec::new();
        let mut replayed_scans = Vec::new();
        let mut injecting_states = Vec::new();

        finish_inject_with(&is_injecting, &hold_rx, |batch| {
            let still_injecting = is_injecting.load(Ordering::Acquire);
            injecting_states.push(still_injecting);
            batch_sizes.push(batch.len());
            for item in batch {
                match *item {
                    InputItem::VirtualKey {
                        scan, extra_info, ..
                    } => {
                        assert_eq!(extra_info, REPLAYED_KEY_TAG);
                        replayed_scans.push(scan as u32);
                    }
                    _ => panic!("expected VirtualKey replay item"),
                }
            }
            // Enqueue one straggler after the first batch to verify subsequent drain catches it.
            if batch_sizes.len() == 1 {
                hold_tx.send(dummy_hook_event(total)).unwrap();
            }
            Ok(())
        })
        .expect("finish_inject_with should succeed");

        assert!(!is_injecting.load(Ordering::Acquire));
        assert!(hold_rx.is_empty(), "hold_rx must not retain stranded events");
        assert_eq!(batch_sizes, vec![64, 64, 13]);
        assert!(
            injecting_states.iter().all(|&s| s),
            "held keys must replay before is_injecting flips to false"
        );
        let expected_scans: Vec<u32> = (0..=total).collect();
        assert_eq!(replayed_scans, expected_scans);
    }

    #[test]
    fn test_drain_and_replay_with_discards_remaining_events_on_send_error() {
        let (hold_tx, hold_rx) = bounded::<RawHookEvent>(150);
        for i in 0..100u32 {
            hold_tx.send(dummy_hook_event(i)).unwrap();
        }

        let is_injecting = AtomicBool::new(true);
        let err = finish_inject_with(&is_injecting, &hold_rx, |_batch| {
            Err(InjectError::SendInputMismatch {
                expected: 64,
                sent: 0,
                win32_err: 5,
            })
        });
        assert!(matches!(err, Err(InjectError::SendInputMismatch { .. })));
        assert!(!is_injecting.load(Ordering::Acquire));
        assert!(hold_rx.is_empty(), "must not strand stale events after send error");
    }

    #[test]
    fn test_chromium_drop_completion_emits_leading_vk_delete_only_when_no_trailing_space() {
        let chrome = AppProfile::for_kind(AppKind::Chromium);
        assert!(chrome.drop_completion);

        // Without trailing space: emit one VK_DELETE (extended) before VK_BACK deletes.
        let no_space = build_send_input_batches(
            DeleteSpan::of("of"),
            "خب",
            false,
            ModifierState::default(),
            &chrome,
        );
        assert_eq!(no_space[0].items.len(), 6);
        assert_eq!(
            no_space[0].items[0],
            InputItem::VirtualKey {
                vk: VK_DELETE.0,
                scan: SC_DELETE,
                key_up: false,
                extended: true,
                extra_info: OWN_KEY_TAG,
            }
        );
        assert_eq!(
            no_space[0].items[1],
            InputItem::VirtualKey {
                vk: VK_DELETE.0,
                scan: SC_DELETE,
                key_up: true,
                extended: true,
                extra_info: OWN_KEY_TAG,
            }
        );
        assert_eq!(
            no_space[0].items[2],
            InputItem::VirtualKey {
                vk: VK_BACK.0,
                scan: SC_BACKSPACE,
                key_up: false,
                extended: false,
                extra_info: OWN_KEY_TAG,
            }
        );

        // With trailing space: Space already cleared inline completion, so NO leading VK_DELETE.
        let with_space = build_send_input_batches(
            DeleteSpan::of("of "),
            "خب",
            true,
            ModifierState::default(),
            &chrome,
        );
        assert_eq!(with_space[0].items.len(), 6);
        assert!(with_space[0].items.iter().all(|item| {
            matches!(
                item,
                InputItem::VirtualKey { vk, .. } if *vk == VK_BACK.0
            )
        }));
        assert_eq!(with_space[0].delay_after_ms, CHROMIUM_DELETE_GAP_MS);
    }

    #[test]
    fn test_google_docs_paces_pre_delete_each_backspace_and_sets_hardware_scan_codes() {
        let gdocs = AppProfile::google_docs();
        let batches = build_send_input_batches(
            DeleteSpan::of("sghl "),
            "سلام",
            true,
            ModifierState::default(),
            &gdocs,
        );
        // Batch 0: pre-delete settle (empty items, 18 ms) so Google Docs Space/auto-cap settles.
        assert!(batches[0].items.is_empty());
        assert_eq!(batches[0].delay_after_ms, GOOGLE_DOCS_PRE_DELETE_MS);

        // Batches 1..=5: each VK_BACK sent individually with hardware scan code 0x0E and pacing.
        for (idx, b) in batches[1..=5].iter().enumerate() {
            assert_eq!(b.items.len(), 2);
            assert_eq!(
                b.items[0],
                InputItem::VirtualKey {
                    vk: VK_BACK.0,
                    scan: SC_BACKSPACE,
                    key_up: false,
                    extended: false,
                    extra_info: OWN_KEY_TAG,
                }
            );
            assert_eq!(
                b.items[1],
                InputItem::VirtualKey {
                    vk: VK_BACK.0,
                    scan: SC_BACKSPACE,
                    key_up: true,
                    extended: false,
                    extra_info: OWN_KEY_TAG,
                }
            );
            let expected_delay = if idx == 4 {
                GOOGLE_DOCS_DELETE_GAP_MS
            } else {
                GOOGLE_DOCS_BACKSPACE_PACE_MS
            };
            assert_eq!(b.delay_after_ms, expected_delay);
        }
    }

    #[test]
    fn test_em_replace_gates_to_classic_win32_edit_classes_and_handles_getsel_races() {
        for edit_cls in [
            "Edit",
            "EDIT",
            "RichEdit",
            "RichEdit20A",
            "RichEdit20W",
            "RICHEDIT50W",
            "RICHEDIT60W",
        ] {
            assert!(
                is_win32_edit_class(edit_cls),
                "expected {edit_cls} to allow EM_REPLACESEL"
            );
        }

        for foreign_cls in [
            "RichEditD2DPT",
            "Chrome_WidgetWin_1",
            "Chrome_WidgetWin_0",
            "Chrome_RenderWidgetHostHWND",
            "MozillaWindowClass",
            "Qt5152QWindowIcon",
            "Scintilla",
            "",
        ] {
            assert!(
                !is_win32_edit_class(foreign_cls),
                "expected {foreign_cls} to bypass EM_REPLACESEL and use SendInput"
            );
        }

        // Pre-mutation EM_GETSEL checks:
        assert_eq!(classify_em_getsel_outcome(0, 0, 5), EmGetSelCheck::Unsupported);
        // In-flight Space not yet processed by target Edit control -> safe SendInput fallback.
        assert_eq!(classify_em_getsel_outcome(4, 4, 5), EmGetSelCheck::Unsupported);
        // Active user selection -> abort to avoid clobbering selected text.
        assert_eq!(classify_em_getsel_outcome(2, 5, 3), EmGetSelCheck::Failed);
        // Valid collapsed caret with sufficient preceding text -> ready for EM_REPLACESEL.
        assert_eq!(classify_em_getsel_outcome(5, 5, 5), EmGetSelCheck::Ready);
        assert_eq!(classify_em_getsel_outcome(12, 12, 5), EmGetSelCheck::Ready);
    }
}
