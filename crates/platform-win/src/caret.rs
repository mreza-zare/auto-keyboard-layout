use crate::inject::SMTO_ABORTIFHUNG_MS;
use core::ffi::c_void;
use windows::core::Interface;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, SAFEARRAY,
};
use windows::Win32::System::Ole::{
    SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetLBound, SafeArrayGetUBound,
    SafeArrayUnaccessData,
};
use windows::Win32::System::Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_I4};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IAccessible, IUIAutomation, IUIAutomationTextPattern, ObjectFromLresult,
    TextPatternRangeEndpoint_Start, TextUnit_Character, UIA_TextPatternId,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    GetGUIThreadInfo, GetWindowThreadProcessId, SendMessageTimeoutW, CHILDID_SELF, GUITHREADINFO,
    OBJID_CARET, SMTO_ABORTIFHUNG, WM_GETOBJECT,
};

const DEFAULT_DPI: u32 = 96;
const MIN_CARET_HEIGHT_EXCLUSIVE: i32 = 2;
const MAX_CARET_HEIGHT: i32 = 500;
const MIN_SCREEN_COORD: i32 = -30_000;
const MAX_SCREEN_COORD: i32 = 32_768;
const RPC_E_CHANGED_MODE_HR: i32 = 0x8001_0106u32 as i32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaretRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub dpi: u32,
}

#[inline]
fn contains_ascii_case_insensitive(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || h.len() < n.len() {
        return false;
    }
    h.windows(n.len()).any(|w| {
        w.iter()
            .zip(n.iter())
            .all(|(&a, &b)| a.eq_ignore_ascii_case(&b))
    })
}

#[inline]
fn is_telegram_or_qt(class_name: &str) -> bool {
    contains_ascii_case_insensitive(class_name, "telegram")
        || contains_ascii_case_insensitive(class_name, "qt")
}

#[inline]
fn contains_utf16_ascii_case_insensitive(haystack: &[u16], needle: &str) -> bool {
    let n = needle.as_bytes();
    if n.is_empty() || haystack.len() < n.len() {
        return false;
    }
    haystack.windows(n.len()).any(|w| {
        w.iter()
            .zip(n.iter())
            .all(|(&a, &b)| a <= 0x7F && (a as u8).eq_ignore_ascii_case(&b))
    })
}

#[inline]
fn is_guarded_uia_class_utf16(class_name: &[u16]) -> bool {
    contains_utf16_ascii_case_insensitive(class_name, "focusinwindow")
        || contains_utf16_ascii_case_insensitive(class_name, "comboofitem")
}

#[inline]
fn is_guarded_uia_class(class_name: &str) -> bool {
    contains_ascii_case_insensitive(class_name, "focusinwindow")
        || contains_ascii_case_insensitive(class_name, "comboofitem")
}

/// Rejects empty, inverted, off-screen/minimized (`-32000`), giant, and bogus Telegram/Qt `≤ 2 px`
/// caret rectangles while keeping real `1 px`-wide carets and negative multi-monitor coordinates.
pub fn filter_caret_rect(raw: CaretRect, class_name: &str) -> Option<CaretRect> {
    let width = raw.right.checked_sub(raw.left)?;
    let height = raw.bottom.checked_sub(raw.top)?;
    if width <= 0 || height <= MIN_CARET_HEIGHT_EXCLUSIVE || height > MAX_CARET_HEIGHT {
        return None;
    }
    if raw.left <= MIN_SCREEN_COORD
        || raw.top <= MIN_SCREEN_COORD
        || raw.right > MAX_SCREEN_COORD
        || raw.bottom > MAX_SCREEN_COORD
    {
        return None;
    }
    if is_telegram_or_qt(class_name) && raw.left == 0 && raw.top == 0 {
        return None;
    }
    Some(raw)
}

#[inline]
fn hwnd_from_isize(hwnd: isize) -> HWND {
    HWND(hwnd as *mut c_void)
}

#[inline]
fn get_dpi_or_default(hwnd: isize) -> u32 {
    if hwnd == 0 {
        return DEFAULT_DPI;
    }
    // SAFETY: `GetDpiForWindow` returns 0 on invalid HWND, which we normalize to 96 DPI.
    let dpi = unsafe { GetDpiForWindow(hwnd_from_isize(hwnd)) };
    if dpi == 0 {
        DEFAULT_DPI
    } else {
        dpi
    }
}

/// Probes the caret screen rectangle via `GetGUIThreadInfo().rcCaret` → UIA `TextPattern`
/// (selection or `-1 char` fallback, never reading text content) → MSAA `OBJID_CARET` with
/// `SMTO_ABORTIFHUNG = 150 ms`. Applies WinUI3 `FocusInWindow` and Chromium `ComboOfItem` guards.
pub fn probe_caret(hwnd_focus: isize, hwnd_fg: isize, class_name: &str) -> Option<CaretRect> {
    let target_hwnd = if hwnd_focus != 0 { hwnd_focus } else { hwnd_fg };
    if target_hwnd == 0 {
        return None;
    }

    if let Some(rect) = probe_via_gui_thread_info(hwnd_focus, hwnd_fg, class_name) {
        return Some(rect);
    }

    if is_guarded_uia_class(class_name) {
        return None;
    }

    if let Some(rect) = probe_via_uia_text_pattern(target_hwnd, class_name) {
        return Some(rect);
    }

    probe_via_msaa(target_hwnd, class_name)
}

fn probe_via_gui_thread_info(
    hwnd_focus: isize,
    hwnd_fg: isize,
    class_name: &str,
) -> Option<CaretRect> {
    let mut tid = if hwnd_focus != 0 {
        // SAFETY: Validates `hwnd_focus` and returns 0 on invalid handles.
        unsafe { GetWindowThreadProcessId(hwnd_from_isize(hwnd_focus), None) }
    } else {
        0
    };
    if tid == 0 && hwnd_fg != 0 {
        // SAFETY: Validates `hwnd_fg` and returns 0 on invalid handles.
        tid = unsafe { GetWindowThreadProcessId(hwnd_from_isize(hwnd_fg), None) };
    }
    if tid == 0 {
        return None;
    }

    let mut gui = GUITHREADINFO {
        cbSize: core::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `cbSize` is initialized and `gui` is valid writable stack memory.
    if unsafe { GetGUIThreadInfo(tid, &mut gui) }.is_err() || gui.hwndCaret.0.is_null() {
        return None;
    }

    let mut tl = POINT {
        x: gui.rcCaret.left,
        y: gui.rcCaret.top,
    };
    let mut br = POINT {
        x: gui.rcCaret.right,
        y: gui.rcCaret.bottom,
    };
    // SAFETY: `gui.hwndCaret` was just returned by `GetGUIThreadInfo`; both points are stack-owned.
    if !unsafe { ClientToScreen(gui.hwndCaret, &mut tl) }.as_bool()
        || !unsafe { ClientToScreen(gui.hwndCaret, &mut br) }.as_bool()
    {
        return None;
    }

    let raw = CaretRect {
        left: tl.x,
        top: tl.y,
        right: br.x,
        bottom: br.y,
        dpi: get_dpi_or_default(gui.hwndCaret.0 as isize),
    };
    filter_caret_rect(raw, class_name)
}

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init_sta() -> Option<Self> {
        // SAFETY: Initializes STA COM on the calling thread if not already initialized.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_ok() {
            Some(Self {
                should_uninit: true,
            })
        } else if hr.0 == RPC_E_CHANGED_MODE_HR {
            // Thread already initialized as MTA; usable without calling `CoUninitialize`.
            Some(Self {
                should_uninit: false,
            })
        } else {
            None
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Balanced with `CoInitializeEx` returning `S_OK`/`S_FALSE` on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

struct SafeArrayGuard(*mut SAFEARRAY);

impl Drop for SafeArrayGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is an owned `SAFEARRAY` returned by UIA `GetBoundingRectangles`.
            unsafe {
                let _ = SafeArrayDestroy(self.0);
            }
        }
    }
}

fn read_first_rect_from_safearray(psa: *mut SAFEARRAY, dpi: u32) -> Option<CaretRect> {
    if psa.is_null() {
        return None;
    }
    let _guard = SafeArrayGuard(psa);
    // SAFETY: `psa` is a valid 1-D `SAFEARRAY` of `f64` quads `(left, top, width, height)`.
    let lb = unsafe { SafeArrayGetLBound(psa, 1) }.ok()?;
    let ub = unsafe { SafeArrayGetUBound(psa, 1) }.ok()?;
    if ub < lb || (ub - lb + 1) < 4 {
        return None;
    }
    let mut data_ptr: *mut c_void = core::ptr::null_mut();
    unsafe { SafeArrayAccessData(psa, &mut data_ptr) }.ok()?;
    let vals = if data_ptr.is_null() {
        None
    } else {
        // SAFETY: At least 4 `f64` values are locked by `SafeArrayAccessData`.
        let slice = unsafe { core::slice::from_raw_parts(data_ptr as *const f64, 4) };
        Some([slice[0], slice[1], slice[2], slice[3]])
    };
    unsafe {
        let _ = SafeArrayUnaccessData(psa);
    }
    let [x, y, w, h] = vals?;
    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() {
        return None;
    }
    let left = x.round() as i32;
    let top = y.round() as i32;
    let width = w.round().max(1.0) as i32;
    let height = h.round() as i32;
    Some(CaretRect {
        left,
        top,
        right: left.saturating_add(width),
        bottom: top.saturating_add(height),
        dpi,
    })
}

fn probe_via_uia_text_pattern(target_hwnd: isize, class_name: &str) -> Option<CaretRect> {
    let _com = ComGuard::init_sta()?;
    let dpi = get_dpi_or_default(target_hwnd);

    // SAFETY: Queries ONLY geometry (`CurrentClassName` for WinUI3/Chromium guards and
    // `TextPattern` `GetBoundingRectangles` for caret coordinates). Never calls `GetText` or reads
    // any document/keystroke text content.
    let result = (|| -> Option<CaretRect> {
        let uia: IUIAutomation =
            unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.ok()?;
        let element = unsafe { uia.GetFocusedElement() }.ok()?;
        if let Ok(elem_class) = unsafe { element.CurrentClassName() } {
            if is_guarded_uia_class_utf16(&elem_class) {
                return None;
            }
        }
        let pattern: IUIAutomationTextPattern =
            unsafe { element.GetCurrentPatternAs(UIA_TextPatternId) }.ok()?;
        let sel = unsafe { pattern.GetSelection() }.ok()?;
        if unsafe { sel.Length() }.ok()? <= 0 {
            return None;
        }
        let range = unsafe { sel.GetElement(0) }.ok()?;

        // 1. Direct selection bounding rect (works when UIA reports collapsed caret rect).
        if let Ok(psa) = unsafe { range.GetBoundingRectangles() } {
            if let Some(raw) = read_first_rect_from_safearray(psa, dpi) {
                if let Some(ok) = filter_caret_rect(raw, class_name) {
                    return Some(ok);
                }
            }
        }

        // 2. `-1 char` fallback (for collapsed carets returning empty rect arrays).
        if let Ok(prev) = unsafe { range.Clone() } {
            let moved = unsafe {
                prev.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -1)
            }
            .unwrap_or(0);
            if moved != 0 {
                if let Ok(psa) = unsafe { prev.GetBoundingRectangles() } {
                    if let Some(raw) = read_first_rect_from_safearray(psa, dpi) {
                        if let Some(ok) = filter_caret_rect(raw, class_name) {
                            return Some(ok);
                        }
                    }
                }
            }
        }

        // 3. Enclosing character fallback.
        if let Ok(expanded) = unsafe { range.Clone() } {
            if unsafe { expanded.ExpandToEnclosingUnit(TextUnit_Character) }.is_ok() {
                if let Ok(psa) = unsafe { expanded.GetBoundingRectangles() } {
                    if let Some(raw) = read_first_rect_from_safearray(psa, dpi) {
                        if let Some(ok) = filter_caret_rect(raw, class_name) {
                            return Some(ok);
                        }
                    }
                }
            }
        }

        None
    })();

    // `result` holds only Copy `CaretRect`; all COM interfaces were dropped before `_com` drops.
    result
}

fn variant_childid_self() -> VARIANT {
    VARIANT {
        Anonymous: VARIANT_0 {
            Anonymous: core::mem::ManuallyDrop::new(VARIANT_0_0 {
                vt: VT_I4,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: VARIANT_0_0_0 {
                    lVal: CHILDID_SELF as i32,
                },
            }),
        },
    }
}

fn probe_via_msaa(target_hwnd: isize, class_name: &str) -> Option<CaretRect> {
    let mut lres_val: usize = 0;
    // SAFETY: `SendMessageTimeoutW` with `SMTO_ABORTIFHUNG` prevents stalling on hung UI threads.
    let ok = unsafe {
        SendMessageTimeoutW(
            hwnd_from_isize(target_hwnd),
            WM_GETOBJECT,
            WPARAM(0),
            LPARAM(OBJID_CARET.0 as isize),
            SMTO_ABORTIFHUNG,
            SMTO_ABORTIFHUNG_MS,
            Some(&mut lres_val),
        )
    };
    if ok.0 == 0 || lres_val == 0 {
        return None;
    }

    let _com = ComGuard::init_sta()?;
    let mut ptr: *mut c_void = core::ptr::null_mut();
    // SAFETY: `ObjectFromLresult` resolves the `LRESULT` returned by `WM_GETOBJECT` into an
    // owned `IAccessible` interface pointer on success.
    unsafe {
        ObjectFromLresult(
            windows::Win32::Foundation::LRESULT(lres_val as isize),
            &IAccessible::IID,
            WPARAM(0),
            &mut ptr,
        )
    }
    .ok()?;
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `ObjectFromLresult` succeeded and transferred one COM reference for `IAccessible`.
    let acc = unsafe { IAccessible::from_raw(ptr) };

    let mut left: i32 = 0;
    let mut top: i32 = 0;
    let mut width: i32 = 0;
    let mut height: i32 = 0;
    let child = variant_childid_self();
    let loc_res = unsafe { acc.accLocation(&mut left, &mut top, &mut width, &mut height, &child) };
    drop(acc);
    loc_res.ok()?;

    let raw = CaretRect {
        left,
        top,
        right: left.saturating_add(width),
        bottom: top.saturating_add(height),
        dpi: get_dpi_or_default(target_hwnd),
    };
    filter_caret_rect(raw, class_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_caret_filter_rejects_telegram_2px_and_zero_rects() {
        // Zero and inverted rects rejected.
        assert_eq!(
            filter_caret_rect(
                CaretRect {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                    dpi: 96,
                },
                "Edit"
            ),
            None
        );
        assert_eq!(
            filter_caret_rect(
                CaretRect {
                    left: 100,
                    top: 100,
                    right: 100,
                    bottom: 120,
                    dpi: 96,
                },
                "Edit"
            ),
            None
        );
        assert_eq!(
            filter_caret_rect(
                CaretRect {
                    left: 100,
                    top: 120,
                    right: 102,
                    bottom: 100,
                    dpi: 96,
                },
                "Edit"
            ),
            None
        );

        // Telegram / Qt bogus <= 2px rects rejected.
        assert_eq!(
            filter_caret_rect(
                CaretRect {
                    left: 200,
                    top: 300,
                    right: 202,
                    bottom: 302,
                    dpi: 96,
                },
                "Qt5152QWindowIcon"
            ),
            None
        );
        assert_eq!(
            filter_caret_rect(
                CaretRect {
                    left: 200,
                    top: 300,
                    right: 220,
                    bottom: 302,
                    dpi: 96,
                },
                "TelegramDesktop"
            ),
            None
        );
        assert_eq!(
            filter_caret_rect(
                CaretRect {
                    left: 0,
                    top: 0,
                    right: 2,
                    bottom: 18,
                    dpi: 96,
                },
                "Qt5152QWindowIcon"
            ),
            None
        );

        // Off-screen / minimized (-32000) sentinel rejected.
        assert_eq!(
            filter_caret_rect(
                CaretRect {
                    left: -32000,
                    top: -32000,
                    right: -31999,
                    bottom: -31982,
                    dpi: 96,
                },
                "Edit"
            ),
            None
        );

        // Valid 1px-wide, 18px-tall caret on primary and left secondary monitor accepted.
        let primary = CaretRect {
            left: 420,
            top: 310,
            right: 421,
            bottom: 328,
            dpi: 120,
        };
        assert_eq!(filter_caret_rect(primary, "Edit"), Some(primary));

        let secondary = CaretRect {
            left: -800,
            top: 250,
            right: -798,
            bottom: 270,
            dpi: 96,
        };
        assert_eq!(
            filter_caret_rect(secondary, "Chrome_WidgetWin_1"),
            Some(secondary)
        );
    }

    #[test]
    fn test_caret_uia_guards_match_winui3_and_chromium_classes() {
        assert!(is_guarded_uia_class("FocusInWindow"));
        assert!(is_guarded_uia_class("WinUI3.FocusInWindowHost"));
        assert!(is_guarded_uia_class("ComboOfItem"));
        assert!(!is_guarded_uia_class("Edit"));
        assert!(!is_guarded_uia_class("Chrome_WidgetWin_1"));
    }
}
