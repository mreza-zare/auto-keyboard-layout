use core::ffi::c_void;
use core_types::Lang;
use platform_win::query_is_fullscreen_game;
use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    FillRect, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, RoundRect, SelectObject, SetBkMode, SetTextColor,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_QUALITY, DT_LEFT, DT_NOPREFIX, DT_RIGHT,
    DT_RTLREADING, DT_SINGLELINE, DT_VCENTER, FF_DONTCARE, FW_SEMIBOLD, HGDIOBJ, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, KillTimer,
    RegisterClassExW, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, MA_NOACTIVATE,
    SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WM_MOUSEACTIVATE, WM_PAINT, WM_TIMER,
    WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use zeroize::Zeroize;

const POPUP_TIMER_ID: usize = 1;
const DEFAULT_DPI: u32 = 96;
const POPUP_CLASS: PCWSTR = w!("AklTabPopupWindow");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PopupAnchorRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorWorkArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PopupSize {
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PopupPosition {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub flipped_above: bool,
    pub rtl_right_anchored: bool,
}

#[inline]
pub fn scale_px(px_at_96: i32, dpi: u32) -> i32 {
    let eff_dpi = dpi.max(DEFAULT_DPI) as i64;
    ((px_at_96 as i64 * eff_dpi) / DEFAULT_DPI as i64) as i32
}

/// Computes non-activating popup placement:
/// - Anchors right edge to `caret.right` for RTL (`Lang::Fa`), left edge to `caret.left` for EN.
/// - Clamps horizontally into the monitor work area.
/// - Flips above `caret.top` with a DPI-scaled gap when placing below would clip the bottom edge.
pub fn compute_popup_anchor(
    caret: PopupAnchorRect,
    work_area: MonitorWorkArea,
    size: PopupSize,
    lang: Lang,
    dpi: u32,
) -> PopupPosition {
    let gap = scale_px(4, dpi).max(2);
    let rtl_right_anchored = lang == Lang::Fa;

    let raw_x = if rtl_right_anchored {
        caret.right.saturating_sub(size.width)
    } else {
        caret.left
    };
    let max_x = work_area.right.saturating_sub(size.width).max(work_area.left);
    let x = raw_x.clamp(work_area.left, max_x);

    let below_y = caret.bottom.saturating_add(gap);
    let (y, flipped_above) = if below_y.saturating_add(size.height) <= work_area.bottom {
        (below_y.max(work_area.top), false)
    } else {
        let above_y = caret.top.saturating_sub(gap).saturating_sub(size.height);
        let max_y = work_area
            .bottom
            .saturating_sub(size.height)
            .max(work_area.top);
        (above_y.clamp(work_area.top, max_y), true)
    };

    PopupPosition {
        x,
        y,
        width: size.width,
        height: size.height,
        flipped_above,
        rtl_right_anchored,
    }
}

struct PopupPaintState {
    text: String,
    lang: Lang,
    dpi: u32,
}

impl Default for PopupPaintState {
    fn default() -> Self {
        Self {
            text: String::new(),
            lang: Lang::En,
            dpi: DEFAULT_DPI,
        }
    }
}

thread_local! {
    static POPUP_STATE: RefCell<PopupPaintState> = RefCell::new(PopupPaintState::default());
}

pub fn monitor_work_area_for(anchor: PopupAnchorRect) -> MonitorWorkArea {
    let pt = POINT {
        x: anchor.left,
        y: anchor.top,
    };
    // SAFETY: `MonitorFromPoint` returns a valid monitor handle with `MONITOR_DEFAULTTONEAREST`.
    let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: core::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `cbSize` matches `MONITORINFO` and `info` is valid writable stack memory.
    if unsafe { GetMonitorInfoW(hmon, &mut info) }.as_bool() {
        MonitorWorkArea {
            left: info.rcWork.left,
            top: info.rcWork.top,
            right: info.rcWork.right,
            bottom: info.rcWork.bottom,
        }
    } else {
        MonitorWorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        }
    }
}

pub struct TabPopupWindow {
    hwnd: HWND,
}

impl TabPopupWindow {
    pub fn create(hinstance: HINSTANCE) -> Option<Self> {
        let wc = WNDCLASSEXW {
            cbSize: core::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(popup_wnd_proc),
            hInstance: hinstance,
            lpszClassName: POPUP_CLASS,
            ..Default::default()
        };
        // SAFETY: Registers a window class with a panic-free `extern "system"` procedure.
        unsafe {
            let _ = RegisterClassExW(&wc);
        }

        // SAFETY: Non-activating, topmost, tool-window popup (never steals keyboard focus).
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                POPUP_CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                140,
                32,
                None,
                None,
                Some(hinstance),
                None,
            )
        }
        .ok()?;

        Some(Self { hwnd })
    }

    pub fn show(&self, replacement: &str, lang: Lang, anchor: PopupAnchorRect, dpi: u32, ttl_ms: u64) {
        if query_is_fullscreen_game() || replacement.is_empty() {
            self.hide();
            return;
        }

        let eff_dpi = dpi.max(DEFAULT_DPI);
        let char_count = replacement.chars().count().clamp(2, 28) as i32;
        let width_96 = (char_count * 10 + 78).clamp(112, 340);
        let size = PopupSize {
            width: scale_px(width_96, eff_dpi),
            height: scale_px(32, eff_dpi),
        };
        let work_area = monitor_work_area_for(anchor);
        let pos = compute_popup_anchor(anchor, work_area, size, lang, eff_dpi);

        POPUP_STATE.with(|slot| {
            let mut st = slot.borrow_mut();
            st.text.zeroize();
            st.text.push_str(replacement);
            st.text.push_str("  [Tab]");
            st.lang = lang;
            st.dpi = eff_dpi;
        });

        let timer_ms = ttl_ms.clamp(100, u32::MAX as u64) as u32;
        // SAFETY: Runs on the tray UI thread owning `self.hwnd`; uses `SWP_NOACTIVATE` and
        // `SW_SHOWNOACTIVATE` so focus never leaves the target editor.
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                pos.x,
                pos.y,
                pos.width,
                pos.height,
                SWP_NOACTIVATE,
            );
            let _ = InvalidateRect(Some(self.hwnd), None, true);
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            let _ = SetTimer(Some(self.hwnd), POPUP_TIMER_ID, timer_ms, None);
        }
    }

    pub fn hide(&self) {
        // SAFETY: Runs on the tray UI thread owning `self.hwnd`.
        unsafe {
            let _ = KillTimer(Some(self.hwnd), POPUP_TIMER_ID);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        POPUP_STATE.with(|slot| {
            slot.borrow_mut().text.zeroize();
        });
    }
}

impl Drop for TabPopupWindow {
    fn drop(&mut self) {
        POPUP_STATE.with(|slot| {
            slot.borrow_mut().text.zeroize();
        });
        if !self.hwnd.0.is_null() {
            // SAFETY: `self.hwnd` was created on this thread and destroyed once on Drop.
            unsafe {
                let _ = KillTimer(Some(self.hwnd), POPUP_TIMER_ID);
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER => {
            if wparam.0 == POPUP_TIMER_ID {
                unsafe {
                    let _ = KillTimer(Some(hwnd), POPUP_TIMER_ID);
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                let _ = POPUP_STATE.try_with(|slot| {
                    if let Ok(mut st) = slot.try_borrow_mut() {
                        st.text.zeroize();
                    }
                });
            }
            LRESULT(0)
        }
        WM_PAINT => {
            paint_popup(hwnd);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn paint_popup(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    // SAFETY: Standard paired `BeginPaint`/`EndPaint` inside `WM_PAINT`.
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    if hdc.0.is_null() {
        return;
    }

    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }

    let (text, lang, dpi) = POPUP_STATE
        .try_with(|slot| {
            slot.try_borrow()
                .map(|st| (st.text.clone(), st.lang, st.dpi))
                .unwrap_or_else(|_| (String::new(), Lang::En, DEFAULT_DPI))
        })
        .unwrap_or_else(|_| (String::new(), Lang::En, DEFAULT_DPI));

    let bg_brush = unsafe { CreateSolidBrush(COLORREF(0x002B_2420)) };
    let border_pen = unsafe { CreatePen(PS_SOLID, 1, COLORREF(0x006A_5C52)) };
    let radius = scale_px(6, dpi);
    let font_h = -scale_px(13, dpi);
    let font = unsafe {
        CreateFontW(
            font_h,
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            DEFAULT_QUALITY,
            FF_DONTCARE.0 as u32,
            w!("Segoe UI"),
        )
    };

    unsafe {
        let _ = FillRect(hdc, &rc, bg_brush);
        let old_brush = SelectObject(hdc, HGDIOBJ(bg_brush.0 as *mut c_void));
        let old_pen = SelectObject(hdc, HGDIOBJ(border_pen.0 as *mut c_void));
        let _ = RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, radius, radius);
        let old_font = SelectObject(hdc, HGDIOBJ(font.0 as *mut c_void));
        let _ = SetBkMode(hdc, TRANSPARENT);
        let _ = SetTextColor(hdc, COLORREF(0x00F6_F4F2));

        let pad = scale_px(8, dpi);
        let mut text_rc = RECT {
            left: rc.left + pad,
            top: rc.top,
            right: rc.right - pad,
            bottom: rc.bottom,
        };
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let flags = if lang == Lang::Fa {
            DT_RTLREADING | DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX
        } else {
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX
        };
        let _ = DrawTextW(hdc, &mut wide, &mut text_rc, flags);
        wide.zeroize();

        let _ = SelectObject(hdc, old_font);
        let _ = SelectObject(hdc, old_pen);
        let _ = SelectObject(hdc, old_brush);
        let _ = DeleteObject(HGDIOBJ(font.0 as *mut c_void));
        let _ = DeleteObject(HGDIOBJ(border_pen.0 as *mut c_void));
        let _ = DeleteObject(HGDIOBJ(bg_brush.0 as *mut c_void));
        let _ = EndPaint(hwnd, &ps);
    }
    let mut text_mut = text;
    text_mut.zeroize();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_popup_anchor_rtl_right_edge_clamps_and_flips_above_near_bottom() {
        let work = MonitorWorkArea {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        let size = PopupSize {
            width: 140,
            height: 36,
        };

        // RTL (Lang::Fa) anchors popup right edge to caret.right and places below caret normally.
        let caret_mid = PopupAnchorRect {
            left: 800,
            top: 400,
            right: 802,
            bottom: 420,
        };
        let fa_mid = compute_popup_anchor(caret_mid, work, size, Lang::Fa, 96);
        assert!(fa_mid.rtl_right_anchored);
        assert!(!fa_mid.flipped_above);
        assert_eq!(fa_mid.x + fa_mid.width, caret_mid.right);
        assert_eq!(fa_mid.x, 662);
        assert_eq!(fa_mid.y, 424);

        // RTL near left edge clamps x to work.left (never negative off-screen).
        let caret_left = PopupAnchorRect {
            left: 30,
            top: 200,
            right: 32,
            bottom: 220,
        };
        let fa_left = compute_popup_anchor(caret_left, work, size, Lang::Fa, 96);
        assert!(fa_left.rtl_right_anchored);
        assert_eq!(fa_left.x, work.left);

        // Near bottom edge flips above caret with DPI-scaled gap (192 DPI => 8 px gap).
        let caret_bottom = PopupAnchorRect {
            left: 1850,
            top: 1015,
            right: 1852,
            bottom: 1035,
        };
        let en_bottom = compute_popup_anchor(caret_bottom, work, size, Lang::En, 192);
        assert!(!en_bottom.rtl_right_anchored);
        assert!(en_bottom.flipped_above);
        assert_eq!(en_bottom.x, work.right - size.width);
        assert_eq!(en_bottom.y, 1015 - 8 - size.height);

        // RTL near bottom edge combines right-edge anchor and flip-above-caret.
        let fa_bottom = compute_popup_anchor(
            PopupAnchorRect {
                left: 600,
                top: 1010,
                right: 602,
                bottom: 1030,
            },
            work,
            size,
            Lang::Fa,
            96,
        );
        assert!(fa_bottom.rtl_right_anchored);
        assert!(fa_bottom.flipped_above);
        assert_eq!(fa_bottom.x + fa_bottom.width, 602);
        assert_eq!(fa_bottom.y, 1010 - 4 - size.height);
    }
}
