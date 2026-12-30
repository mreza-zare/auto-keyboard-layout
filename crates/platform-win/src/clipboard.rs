use crate::inject::{
    build_modifier_release_with_mask, inject_replacement, send_input_items, sleep_ms_high_res,
    tick_count_ms, InjectError, InputItem, ModifierState, OWN_KEY_TAG,
};
use crate::keymap_win::request_hkl;
use crate::safety::FocusSafetyState;
use crate::RawHookEvent;
use core_types::{DeleteSpan, Lang};
use crossbeam_channel::Receiver;
use engine::{AppProfile, PENDING_LAYOUT_GRACE_MS};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GetLastError, GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, GetOpenClipboardWindow, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_LCONTROL;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, MsgWaitForMultipleObjects, PeekMessageW, HWND_MESSAGE, MSG,
    PM_NOREMOVE, QS_SENDMESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
};
use zeroize::{Zeroize, ZeroizeOnDrop};

pub const CLIPBOARD_COPY_WAIT_MS: u64 = 250;
pub const PASTE_SETTLE_MS: u64 = 150;
pub const TIMER_LATE_CLIP_MS: u64 = 600;

const CF_TEXT: u32 = 1;
const CF_OEMTEXT: u32 = 7;
const CF_UNICODETEXT: u32 = 13;
const CF_LOCALE: u32 = 16;

const OPEN_CLIPBOARD_RETRIES: usize = 5;
const OPEN_CLIPBOARD_RETRY_MS: u64 = 10;
const MAX_CLIPBOARD_UTF16_UNITS: usize = 16 * 1024 * 1024;
const VK_C: u16 = b'C' as u16;
const VK_V: u16 = b'V' as u16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardPolicy {
    PlainTextOnly,
    HasRichFormats,
    Empty,
    EditorLineCopy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardGuardError {
    ProtectedFocus,
    OpenClipboardFailed(u32),
    NotPlainText,
    EditorLineCopy,
    EmptySelection,
    Unconvertible,
    ClipboardWriteFailed(u32),
    Inject(InjectError),
}

pub struct ClipboardInjectCtx<'a> {
    pub app: &'a AppProfile,
    pub en_hkl: isize,
    pub fa_hkl: isize,
    pub typed_seq: &'a AtomicU64,
    pub expected_seq: u64,
    pub is_injecting: &'a AtomicBool,
    pub hold_rx: &'a Receiver<RawHookEvent>,
    pub pending_self_switch_until_ms: Option<&'a AtomicU64>,
}

#[derive(Zeroize, ZeroizeOnDrop)]
struct ClipboardTextBuf(Vec<u16>);

impl ClipboardTextBuf {
    fn from_str_nul(text: &str) -> Self {
        let mut units: Vec<u16> = text.encode_utf16().collect();
        units.push(0);
        Self(units)
    }

    fn is_empty_text(&self) -> bool {
        self.0.iter().copied().take_while(|&u| u != 0).next().is_none()
    }

    fn to_string_lossy(&self) -> String {
        let end = self.0.iter().position(|&u| u == 0).unwrap_or(self.0.len());
        String::from_utf16_lossy(&self.0[..end])
    }
}

struct MessageOnlyOwner(HWND);

impl MessageOnlyOwner {
    fn new() -> Option<Self> {
        // SAFETY: Creates a transient invisible message-only window (`HWND_MESSAGE`) owned by
        // this thread so `EmptyClipboard()` + `SetClipboardData()` always has a valid owner HWND.
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .ok()?;
        Some(Self(hwnd))
    }

    fn hwnd(&self) -> HWND {
        self.0
    }
}

impl Drop for MessageOnlyOwner {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            // SAFETY: `self.0` was created by `CreateWindowExW` on this thread and destroyed once.
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }
}

struct ClipboardGuard;

impl ClipboardGuard {
    fn open_with_retry(owner: Option<HWND>) -> Result<Self, ClipboardGuardError> {
        let mut last_err = 0u32;
        for attempt in 0..OPEN_CLIPBOARD_RETRIES {
            // SAFETY: Paired with `CloseClipboard()` in `Drop`.
            match unsafe { OpenClipboard(owner) } {
                Ok(()) => return Ok(Self),
                Err(_) => {
                    // SAFETY: Reads calling thread's last Win32 error immediately after failure.
                    last_err = unsafe { GetLastError().0 };
                    if attempt + 1 < OPEN_CLIPBOARD_RETRIES {
                        sleep_ms_high_res(OPEN_CLIPBOARD_RETRY_MS);
                    }
                }
            }
        }
        Err(ClipboardGuardError::OpenClipboardFailed(last_err))
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        // SAFETY: Only constructed after `OpenClipboard` returned `Ok(())`.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// Classifies clipboard format IDs:
/// - Allows auto-synthesized `CF_TEXT`, `CF_OEMTEXT`, and `CF_LOCALE` alongside `CF_UNICODETEXT`.
/// - Flags `MSDEVLineSelect` / `vscode-editor-data` as `EditorLineCopy`.
/// - Rejects any other format (HTML, RTF, images, `CF_HDROP`, password-manager markers, etc.) as
///   `HasRichFormats`.
pub fn classify_clipboard_formats(
    format_ids: &[u32],
    msdev_line_id: u32,
    vscode_editor_id: u32,
) -> ClipboardPolicy {
    if format_ids.is_empty() {
        return ClipboardPolicy::Empty;
    }

    let mut has_text = false;
    let mut has_rich = false;
    for &id in format_ids {
        if id != 0 && (id == msdev_line_id || id == vscode_editor_id) {
            return ClipboardPolicy::EditorLineCopy;
        }
        match id {
            CF_UNICODETEXT | CF_TEXT | CF_OEMTEXT => has_text = true,
            CF_LOCALE => {}
            _ => has_rich = true,
        }
    }

    if has_rich {
        ClipboardPolicy::HasRichFormats
    } else if has_text {
        ClipboardPolicy::PlainTextOnly
    } else {
        ClipboardPolicy::Empty
    }
}

fn register_format(name: PCWSTR) -> u32 {
    // SAFETY: Caller passes static NUL-terminated UTF-16 string literals.
    unsafe { RegisterClipboardFormatW(name) }
}

fn enumerate_open_clipboard_formats() -> Vec<u32> {
    let mut ids = Vec::new();
    let mut current = 0u32;
    loop {
        // SAFETY: Caller holds an open clipboard via `ClipboardGuard`.
        let next = unsafe { EnumClipboardFormats(current) };
        if next == 0 {
            break;
        }
        ids.push(next);
        current = next;
    }
    ids
}

fn read_unicode_text_from_open_clipboard() -> Option<ClipboardTextBuf> {
    // SAFETY: Caller holds an open clipboard via `ClipboardGuard`.
    let handle = unsafe { GetClipboardData(CF_UNICODETEXT) }.ok()?;
    let hglobal = HGLOBAL(handle.0);
    if hglobal.0.is_null() {
        return None;
    }
    // SAFETY: Clipboard owns `hglobal` until `CloseClipboard`; lock read-only, copy bounded
    // UTF-16 units into our zeroizing buffer, then unlock before returning.
    let byte_len = unsafe { GlobalSize(hglobal) };
    let unit_len = (byte_len / core::mem::size_of::<u16>()).min(MAX_CLIPBOARD_UTF16_UNITS);
    if unit_len == 0 {
        return None;
    }
    let ptr = unsafe { GlobalLock(hglobal) };
    if ptr.is_null() {
        return None;
    }
    let mut out = vec![0u16; unit_len];
    unsafe {
        let src = core::slice::from_raw_parts(ptr.cast::<u16>(), unit_len);
        out.copy_from_slice(src);
        let _ = GlobalUnlock(hglobal);
    }
    if let Some(nul_pos) = out.iter().position(|&u| u == 0) {
        out.truncate(nul_pos + 1);
    } else {
        out.push(0);
    }
    Some(ClipboardTextBuf(out))
}

fn set_clipboard_bytes(format_id: u32, bytes: &[u8]) -> Result<(), ClipboardGuardError> {
    // SAFETY: Allocates movable zero-initialized global memory sized to `bytes.len()`.
    let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len()) }.map_err(|_| {
        // SAFETY: Reads calling thread's last Win32 error immediately after failure.
        ClipboardGuardError::ClipboardWriteFailed(unsafe { GetLastError().0 })
    })?;
    // SAFETY: `hmem` was just allocated with `bytes.len()` writable bytes.
    let ptr = unsafe { GlobalLock(hmem) };
    if ptr.is_null() {
        // SAFETY: Reads error then frees `hmem` because ownership never transferred to Windows.
        let err = unsafe { GetLastError().0 };
        unsafe {
            let _ = GlobalFree(Some(hmem));
        }
        return Err(ClipboardGuardError::ClipboardWriteFailed(err));
    }
    unsafe {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len());
        let _ = GlobalUnlock(hmem);
    }

    // SAFETY: Caller holds an open clipboard via `ClipboardGuard`.
    // CRITICAL: Never call `GlobalFree` after `SetClipboardData` succeeds — Windows owns `hmem`.
    if unsafe { SetClipboardData(format_id, Some(HANDLE(hmem.0))) }.is_err() {
        let err = unsafe { GetLastError().0 };
        unsafe {
            let _ = GlobalFree(Some(hmem));
        }
        return Err(ClipboardGuardError::ClipboardWriteFailed(err));
    }
    Ok(())
}

fn set_unicode_text_in_open_clipboard(buf: &ClipboardTextBuf) -> Result<(), ClipboardGuardError> {
    if buf.0.last() == Some(&0) {
        let byte_len = buf.0.len() * core::mem::size_of::<u16>();
        // SAFETY: `u16` has no padding bytes and `buf.0` is live across the slice borrow.
        let bytes = unsafe { core::slice::from_raw_parts(buf.0.as_ptr().cast::<u8>(), byte_len) };
        return set_clipboard_bytes(CF_UNICODETEXT, bytes);
    }
    let mut owned = buf.0.clone();
    owned.push(0);
    let byte_len = owned.len() * core::mem::size_of::<u16>();
    // SAFETY: `u16` has no padding bytes and `owned` is live across the slice borrow.
    let bytes = unsafe { core::slice::from_raw_parts(owned.as_ptr().cast::<u8>(), byte_len) };
    let res = set_clipboard_bytes(CF_UNICODETEXT, bytes);
    owned.zeroize();
    res
}

fn set_dword_zero_format(name: PCWSTR) {
    let fmt = register_format(name);
    if fmt == 0 {
        return;
    }
    let payload = 0u32.to_ne_bytes();
    let _ = set_clipboard_bytes(fmt, &payload);
}

/// Marks transient clipboard entries private (`DWORD 0` in `GMEM_MOVEABLE`, never `GlobalFree`
/// after `SetClipboardData` succeeds) so Win+V history, cloud sync, and monitors skip them.
fn mark_private_in_open_clipboard() {
    set_dword_zero_format(w!("ExcludeClipboardContentFromMonitorProcessing"));
    set_dword_zero_format(w!("CanIncludeInClipboardHistory"));
    set_dword_zero_format(w!("CanUploadToCloudClipboard"));
}

fn send_ctrl_key(vk: u16) -> Result<(), InjectError> {
    let items = [
        InputItem::VirtualKey {
            vk: VK_LCONTROL.0,
            scan: 0,
            key_up: false,
            extended: false,
            extra_info: OWN_KEY_TAG,
        },
        InputItem::VirtualKey {
            vk,
            scan: 0,
            key_up: false,
            extended: false,
            extra_info: OWN_KEY_TAG,
        },
        InputItem::VirtualKey {
            vk,
            scan: 0,
            key_up: true,
            extended: false,
            extra_info: OWN_KEY_TAG,
        },
        InputItem::VirtualKey {
            vk: VK_LCONTROL.0,
            scan: 0,
            key_up: true,
            extended: false,
            extra_info: OWN_KEY_TAG,
        },
    ];
    send_input_items(&items)
}

fn pump_send_messages_until(deadline_ms: u64, mut stop: impl FnMut() -> bool) {
    loop {
        if stop() {
            return;
        }
        let now = tick_count_ms();
        if now >= deadline_ms {
            return;
        }
        let remaining = (deadline_ms - now).min(25) as u32;
        // SAFETY: Waits briefly for incoming cross-thread `SendMessage` traffic (`QS_SENDMESSAGE`)
        // without busy-spinning, then uses `PM_NOREMOVE` so sent messages are dispatched without
        // stealing unrelated queued messages from the caller's thread.
        unsafe {
            let _ = MsgWaitForMultipleObjects(None, false, remaining, QS_SENDMESSAGE);
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        }
    }
}

fn restore_snapshot(owner: Option<HWND>, snapshot: Option<&ClipboardTextBuf>, expected_seq: u32) {
    let Ok(_guard) = ClipboardGuard::open_with_retry(owner) else {
        return;
    };
    // Check sequence number INSIDE the open clipboard lock immediately before EmptyClipboard
    // to prevent TOCTOU races with other processes modifying the clipboard.
    // SAFETY: Takes no arguments.
    if unsafe { GetClipboardSequenceNumber() } != expected_seq {
        return;
    }
    // SAFETY: Caller holds an open clipboard via `ClipboardGuard`.
    if unsafe { EmptyClipboard() }.is_err() {
        return;
    }
    if let Some(buf) = snapshot {
        let _ = set_unicode_text_in_open_clipboard(buf);
    }
}

fn run_fallback_last_word<F>(
    hwnd_focus: isize,
    hwnd_fg: isize,
    fallback_last_word: Option<(&str, Lang)>,
    inject_ctx: &ClipboardInjectCtx<'_>,
    convert: F,
) -> Result<(), ClipboardGuardError>
where
    F: FnOnce(&str, Lang) -> Option<(String, Lang)>,
{
    let Some((word, lang)) = fallback_last_word else {
        return Err(ClipboardGuardError::EmptySelection);
    };
    let Some((mut converted, target_lang)) = convert(word, lang) else {
        return Err(ClipboardGuardError::Unconvertible);
    };
    let target_hkl = match target_lang {
        Lang::En => inject_ctx.en_hkl,
        Lang::Fa => inject_ctx.fa_hkl,
    };
    let res = inject_replacement(
        hwnd_focus,
        hwnd_fg,
        DeleteSpan::of(word),
        &converted,
        false,
        target_hkl,
        inject_ctx.app,
        ModifierState::default(),
        inject_ctx.typed_seq,
        inject_ctx.expected_seq,
        inject_ctx.is_injecting,
        inject_ctx.pending_self_switch_until_ms,
        inject_ctx.hold_rx,
    )
    .map_err(ClipboardGuardError::Inject);
    converted.zeroize();
    res
}

/// Converts the currently selected text via a hardened clipboard round-trip:
/// 1. Veto immediately if `safety.is_protected()`.
/// 2. Retry `OpenClipboard` (5×10 ms).
/// 3. Reject pre-existing `HasRichFormats` / `EditorLineCopy` (`NotPlainText`); snapshot
///    `CF_UNICODETEXT` + `seq_before`.
/// 4. Release held modifiers with `VK_MENU_MASK`.
/// 5. Send `Ctrl+C` (`OWN_KEY_TAG`) and wait up to `250 ms` pumping `QS_SENDMESSAGE` for a
///    sequence-number change.
/// 6. Check `EditorLineCopy` on the **newly copied** clipboard. If empty/unchanged and
///    `fallback_last_word` is provided, convert last word via `inject_replacement`.
/// 7. Write `MarkPrivate()` (`DWORD 0` payloads in `GMEM_MOVEABLE`, never `GlobalFree` after
///    `SetClipboardData` succeeds) + converted `CF_UNICODETEXT`, then send `Ctrl+V`.
/// 8. Wait for async paste settle (`150 ms` + `QS_SENDMESSAGE` up to `TIMER_LATE_CLIP_MS = 600 ms`).
/// 9. Restore snapshot (if nobody else changed the clipboard) and zeroize all temporary `Vec<u16>`
///    buffers on drop.
#[allow(clippy::too_many_arguments)]
pub fn convert_selection_via_clipboard<F>(
    hwnd_focus: isize,
    hwnd_fg: isize,
    safety: &FocusSafetyState,
    held_mods: ModifierState,
    fallback_last_word: Option<(&str, Lang)>,
    inject_ctx: &ClipboardInjectCtx<'_>,
    convert: F,
) -> Result<(), ClipboardGuardError>
where
    F: FnOnce(&str, Lang) -> Option<(String, Lang)>,
{
    // 1. Fail-closed focus safety veto.
    if safety.is_protected() {
        return Err(ClipboardGuardError::ProtectedFocus);
    }

    let owner_window = MessageOnlyOwner::new();
    let owner = owner_window.as_ref().map(MessageOnlyOwner::hwnd);
    let msdev_line_id = register_format(w!("MSDEVLineSelect"));
    let vscode_editor_id = register_format(w!("vscode-editor-data"));

    // 2 & 3. Open clipboard with retry, reject pre-existing rich/editor-line formats, snapshot.
    let (snapshot, seq_before) = {
        let _guard = ClipboardGuard::open_with_retry(owner)?;
        let formats = enumerate_open_clipboard_formats();
        match classify_clipboard_formats(&formats, msdev_line_id, vscode_editor_id) {
            ClipboardPolicy::HasRichFormats | ClipboardPolicy::EditorLineCopy => {
                return Err(ClipboardGuardError::NotPlainText);
            }
            ClipboardPolicy::PlainTextOnly => {
                let snap = read_unicode_text_from_open_clipboard();
                // SAFETY: Takes no arguments.
                let seq = unsafe { GetClipboardSequenceNumber() };
                (snap, seq)
            }
            ClipboardPolicy::Empty => {
                let seq = unsafe { GetClipboardSequenceNumber() };
                (None, seq)
            }
        }
    };

    // 4. Release held modifiers with VK_MENU_MASK before sending Ctrl+C.
    let mod_release = build_modifier_release_with_mask(held_mods);
    if !mod_release.is_empty() {
        send_input_items(&mod_release).map_err(ClipboardGuardError::Inject)?;
    }

    // 5. Send Ctrl+C tagged OWN_KEY_TAG and wait up to 250 ms pumping QS_SENDMESSAGE.
    let start_seq = inject_ctx.typed_seq.load(Ordering::Acquire);
    send_ctrl_key(VK_C).map_err(ClipboardGuardError::Inject)?;
    let copy_deadline = tick_count_ms().saturating_add(CLIPBOARD_COPY_WAIT_MS);
    pump_send_messages_until(copy_deadline, || {
        // SAFETY: Takes no arguments.
        unsafe { GetClipboardSequenceNumber() != seq_before }
    });

    // SAFETY: Takes no arguments.
    let seq_after_copy = unsafe { GetClipboardSequenceNumber() };
    if seq_after_copy == seq_before {
        return run_fallback_last_word(hwnd_focus, hwnd_fg, fallback_last_word, inject_ctx, convert);
    }

    // 6. Inspect the NEWLY copied clipboard for EditorLineCopy markers and read CF_UNICODETEXT.
    let copied_buf = {
        let _guard = ClipboardGuard::open_with_retry(owner)?;
        let formats = enumerate_open_clipboard_formats();
        if classify_clipboard_formats(&formats, msdev_line_id, vscode_editor_id)
            == ClipboardPolicy::EditorLineCopy
        {
            drop(_guard);
            restore_snapshot(owner, snapshot.as_ref(), seq_after_copy);
            return Err(ClipboardGuardError::EditorLineCopy);
        }
        read_unicode_text_from_open_clipboard()
    };

    let Some(copied_buf) = copied_buf else {
        restore_snapshot(owner, snapshot.as_ref(), seq_after_copy);
        return run_fallback_last_word(hwnd_focus, hwnd_fg, fallback_last_word, inject_ctx, convert);
    };
    if copied_buf.is_empty_text() {
        drop(copied_buf);
        restore_snapshot(owner, snapshot.as_ref(), seq_after_copy);
        return run_fallback_last_word(hwnd_focus, hwnd_fg, fallback_last_word, inject_ctx, convert);
    }

    let actual_seq = inject_ctx.typed_seq.load(Ordering::Acquire);
    if actual_seq != start_seq {
        drop(copied_buf);
        restore_snapshot(owner, snapshot.as_ref(), seq_after_copy);
        return Err(ClipboardGuardError::Inject(InjectError::AbortedStaleSeq {
            expected: start_seq,
            actual: actual_seq,
        }));
    }

    let mut selected_text = copied_buf.to_string_lossy();
    drop(copied_buf);

    let source_lang = if selected_text
        .chars()
        .any(|c| ('\u{0600}'..='\u{06FF}').contains(&c) || c == '\u{200c}')
    {
        Lang::Fa
    } else {
        Lang::En
    };

    let converted_opt = convert(&selected_text, source_lang);
    selected_text.zeroize();

    let Some((mut converted, target_lang)) = converted_opt else {
        restore_snapshot(owner, snapshot.as_ref(), seq_after_copy);
        return Err(ClipboardGuardError::Unconvertible);
    };

    let converted_buf = ClipboardTextBuf::from_str_nul(&converted);
    converted.zeroize();

    // 7. Write MarkPrivate() + converted CF_UNICODETEXT, then send Ctrl+V.
    let mut last_seq = seq_after_copy;
    let write_res = (|| -> Result<u32, ClipboardGuardError> {
        let _guard = ClipboardGuard::open_with_retry(owner)?;
        // SAFETY: Caller holds an open clipboard via `ClipboardGuard`.
        if unsafe { EmptyClipboard() }.is_err() {
            let err = unsafe { GetLastError().0 };
            return Err(ClipboardGuardError::ClipboardWriteFailed(err));
        }
        last_seq = unsafe { GetClipboardSequenceNumber() };
        mark_private_in_open_clipboard();
        last_seq = unsafe { GetClipboardSequenceNumber() };
        if let Err(err) = set_unicode_text_in_open_clipboard(&converted_buf) {
            last_seq = unsafe { GetClipboardSequenceNumber() };
            return Err(err);
        }
        Ok(unsafe { GetClipboardSequenceNumber() })
    })();
    drop(converted_buf);

    let seq_written = match write_res {
        Ok(seq) => seq,
        Err(err) => {
            restore_snapshot(owner, snapshot.as_ref(), last_seq);
            return Err(err);
        }
    };

    let actual_seq = inject_ctx.typed_seq.load(Ordering::Acquire);
    if actual_seq != start_seq {
        restore_snapshot(owner, snapshot.as_ref(), seq_written);
        return Err(ClipboardGuardError::Inject(InjectError::AbortedStaleSeq {
            expected: start_seq,
            actual: actual_seq,
        }));
    }

    if let Err(err) = send_ctrl_key(VK_V) {
        restore_snapshot(owner, snapshot.as_ref(), seq_written);
        return Err(ClipboardGuardError::Inject(err));
    }

    // 8. Async paste settle: 150 ms base + pump QS_SENDMESSAGE up to TIMER_LATE_CLIP_MS (600 ms)
    //    if the target still holds the clipboard open.
    let start_ms = tick_count_ms();
    let base_deadline = start_ms.saturating_add(PASTE_SETTLE_MS);
    let late_deadline = start_ms.saturating_add(TIMER_LATE_CLIP_MS);
    pump_send_messages_until(base_deadline, || {
        unsafe { GetClipboardSequenceNumber() != seq_written }
    });
    if unsafe { GetClipboardSequenceNumber() } == seq_written
        && unsafe { GetOpenClipboardWindow() }.is_ok_and(|h| !h.0.is_null())
    {
        pump_send_messages_until(late_deadline, || {
            let seq_now = unsafe { GetClipboardSequenceNumber() };
            let open_hwnd = unsafe { GetOpenClipboardWindow() };
            seq_now != seq_written || open_hwnd.map_or(true, |h| h.0.is_null())
        });
    }

    // 9. Restore snapshot only if no other app replaced our transient clipboard content.
    restore_snapshot(owner, snapshot.as_ref(), seq_written);

    let target_hkl = match target_lang {
        Lang::En => inject_ctx.en_hkl,
        Lang::Fa => inject_ctx.fa_hkl,
    };
    if target_hkl != 0 {
        if let Some(slot) = inject_ctx.pending_self_switch_until_ms {
            let deadline = tick_count_ms().saturating_add(PENDING_LAYOUT_GRACE_MS);
            slot.fetch_max(deadline, Ordering::AcqRel);
        }
        let _ = request_hkl(hwnd_focus, hwnd_fg, target_hkl);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CF_BITMAP: u32 = 2;
    const CF_DIB: u32 = 8;
    const CF_HDROP: u32 = 15;

    #[test]
    fn test_clipboard_policy_allows_synthesized_text_formats_and_detects_editor_line_copy_and_rich_formats()
    {
        let msdev_id = 0xC100;
        let vscode_id = 0xC101;
        let html_id = 0xC200;
        let rtf_id = 0xC201;

        assert_eq!(
            classify_clipboard_formats(&[], msdev_id, vscode_id),
            ClipboardPolicy::Empty
        );
        assert_eq!(
            classify_clipboard_formats(&[CF_LOCALE], msdev_id, vscode_id),
            ClipboardPolicy::Empty
        );

        assert_eq!(
            classify_clipboard_formats(
                &[CF_UNICODETEXT, CF_TEXT, CF_OEMTEXT, CF_LOCALE],
                msdev_id,
                vscode_id
            ),
            ClipboardPolicy::PlainTextOnly
        );
        assert_eq!(
            classify_clipboard_formats(&[CF_UNICODETEXT], msdev_id, vscode_id),
            ClipboardPolicy::PlainTextOnly
        );
        assert_eq!(
            classify_clipboard_formats(&[CF_TEXT], msdev_id, vscode_id),
            ClipboardPolicy::PlainTextOnly
        );

        assert_eq!(
            classify_clipboard_formats(
                &[CF_UNICODETEXT, CF_TEXT, CF_LOCALE, msdev_id],
                msdev_id,
                vscode_id
            ),
            ClipboardPolicy::EditorLineCopy
        );
        assert_eq!(
            classify_clipboard_formats(
                &[CF_UNICODETEXT, CF_OEMTEXT, vscode_id],
                msdev_id,
                vscode_id
            ),
            ClipboardPolicy::EditorLineCopy
        );

        assert_eq!(
            classify_clipboard_formats(&[CF_UNICODETEXT], 0, 0),
            ClipboardPolicy::PlainTextOnly
        );

        for rich in [CF_BITMAP, CF_DIB, CF_HDROP, html_id, rtf_id] {
            assert_eq!(
                classify_clipboard_formats(&[CF_UNICODETEXT, rich], msdev_id, vscode_id),
                ClipboardPolicy::HasRichFormats,
                "expected HasRichFormats for format id {rich:#x}"
            );
        }
    }
}
