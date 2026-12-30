use crate::popup::{compute_popup_anchor, monitor_work_area_for, scale_px, PopupAnchorRect, PopupSize};
use core::ffi::c_void;
use core_types::Lang;
use platform_win::{query_is_fullscreen_game, PasswordFlag};
use std::cell::Cell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    FillRect, InvalidateRect, RoundRect, SelectObject, SetBkMode, SetTextColor, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_QUALITY, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    FF_DONTCARE, FW_BOLD, HGDIOBJ, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
    OUT_DEFAULT_PRECIS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, RegisterClassExW,
    SetLayeredWindowAttributes, SetWindowPos, ShowWindow, HWND_TOPMOST, LWA_ALPHA, MA_NOACTIVATE,
    SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WM_MOUSEACTIVATE, WM_PAINT, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const DEFAULT_DPI: u32 = 96;
const PWHINT_CLASS: PCWSTR = w!("AklPwHintWindow");

/// Formats the password-field language/CapsLock indicator strictly without any keystroke input.
pub fn format_pwhint_label(lang: Lang, caps_lock: bool) -> &'static str {
    match (lang, caps_lock) {
        (Lang::Fa, true) => "FA · CAPS",
        (Lang::En, true) => "EN · CAPS",
        (Lang::Fa, false) => "FA",
        (Lang::En, false) => "EN",
    }
}

pub fn should_show_pwhint(flag: PasswordFlag, is_fullscreen_game: bool) -> bool {
    matches!(flag, PasswordFlag::Password) && !is_fullscreen_game
}

#[derive(Clone, Copy)]
struct PwHintState {
    lang: Lang,
    caps_lock: bool,
    dpi: u32,
}

thread_local! {
    static PWHINT_STATE: Cell<PwHintState> = const {
        Cell::new(PwHintState {
            lang: Lang::En,
            caps_lock: false,
            dpi: DEFAULT_DPI,
        })
    };
}

/// Non-activating, layered click-through (`WS_EX_LAYERED | WS_EX_TRANSPARENT`) badge displayed
/// beside password fields. Displays only `"FA"`, `"EN"`, `"FA · CAPS"`, or `"EN · CAPS"` — never
/// keystroke content.
pub struct PwHintWindow {
    hwnd: HWND,
}

impl PwHintWindow {
    pub fn create(hinstance: HINSTANCE) -> Option<Self> {
        let wc = WNDCLASSEXW {
            cbSize: core::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(pwhint_wnd_proc),
            hInstance: hinstance,
            lpszClassName: PWHINT_CLASS,
            ..Default::default()
        };
        // SAFETY: Registers a window class with a panic-free `extern "system"` procedure.
        unsafe {
            let _ = RegisterClassExW(&wc);
        }

        // SAFETY: Non-activating, layered click-through, topmost tool window
        // (`WS_EX_LAYERED | WS_EX_TRANSPARENT` ensures clicks pass through across processes).
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT,
                PWHINT_CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                84,
                24,
                None,
                None,
                Some(hinstance),
                None,
            )
        }
        .ok()?;

        // SAFETY: `hwnd` was created with `WS_EX_LAYERED`; setting full-alpha attributes
        // enables DWM/Win32 cross-process click-through with `WS_EX_TRANSPARENT`.
        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        }

        Some(Self { hwnd })
    }

    pub fn update(
        &self,
        lang: Lang,
        caps_lock: bool,
        flag: PasswordFlag,
        anchor: Option<PopupAnchorRect>,
        dpi: u32,
    ) {
        if !should_show_pwhint(flag, query_is_fullscreen_game()) {
            self.hide();
            return;
        }
        let Some(anchor_rect) = anchor else {
            self.hide();
            return;
        };

        let eff_dpi = dpi.max(DEFAULT_DPI);
        let width_96 = if caps_lock { 88 } else { 42 };
        let size = PopupSize {
            width: scale_px(width_96, eff_dpi),
            height: scale_px(24, eff_dpi),
        };
        let work_area = monitor_work_area_for(anchor_rect);
        let pos = compute_popup_anchor(anchor_rect, work_area, size, Lang::En, eff_dpi);

        PWHINT_STATE.with(|slot| {
            slot.set(PwHintState {
                lang,
                caps_lock,
                dpi: eff_dpi,
            });
        });

        // SAFETY: Runs on the tray UI thread owning `self.hwnd` with non-activating flags.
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
        }
    }

    pub fn hide(&self) {
        // SAFETY: Runs on the tray UI thread owning `self.hwnd`.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

impl Drop for PwHintWindow {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            // SAFETY: `self.hwnd` was created on this thread and destroyed once on Drop.
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn pwhint_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_PAINT => {
            paint_pwhint(hwnd);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn paint_pwhint(hwnd: HWND) {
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

    let st = PWHINT_STATE
        .try_with(|slot| slot.get())
        .unwrap_or(PwHintState {
            lang: Lang::En,
            caps_lock: false,
            dpi: DEFAULT_DPI,
        });
    let label = format_pwhint_label(st.lang, st.caps_lock);
    let bg_color = if st.caps_lock {
        COLORREF(0x001D_56A8) // muted amber-brown (BGR) when CapsLock is active
    } else {
        COLORREF(0x0046_392F) // neutral slate (BGR)
    };
    let border_color = if st.caps_lock {
        COLORREF(0x003D_9BFF)
    } else {
        COLORREF(0x008A_7564)
    };

    let bg_brush = unsafe { CreateSolidBrush(bg_color) };
    let border_pen = unsafe { CreatePen(PS_SOLID, 1, border_color) };
    let radius = scale_px(5, st.dpi);
    let font_h = -scale_px(11, st.dpi);
    let font = unsafe {
        CreateFontW(
            font_h,
            0,
            0,
            0,
            FW_BOLD.0 as i32,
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

    let mut wide: Vec<u16> = label.encode_utf16().collect();
    unsafe {
        let _ = FillRect(hdc, &rc, bg_brush);
        let old_brush = SelectObject(hdc, HGDIOBJ(bg_brush.0 as *mut c_void));
        let old_pen = SelectObject(hdc, HGDIOBJ(border_pen.0 as *mut c_void));
        let _ = RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, radius, radius);
        let old_font = SelectObject(hdc, HGDIOBJ(font.0 as *mut c_void));
        let _ = SetBkMode(hdc, TRANSPARENT);
        let _ = SetTextColor(hdc, COLORREF(0x00FF_FFFF));
        let _ = DrawTextW(
            hdc,
            &mut wide,
            &mut rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        let _ = SelectObject(hdc, old_font);
        let _ = SelectObject(hdc, old_pen);
        let _ = SelectObject(hdc, old_brush);
        let _ = DeleteObject(HGDIOBJ(font.0 as *mut c_void));
        let _ = DeleteObject(HGDIOBJ(border_pen.0 as *mut c_void));
        let _ = DeleteObject(HGDIOBJ(bg_brush.0 as *mut c_void));
        let _ = EndPaint(hwnd, &ps);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pwhint_label_formats_without_keystroke_text() {
        assert_eq!(format_pwhint_label(Lang::Fa, true), "FA · CAPS");
        assert_eq!(format_pwhint_label(Lang::En, true), "EN · CAPS");
        assert_eq!(format_pwhint_label(Lang::Fa, false), "FA");
        assert_eq!(format_pwhint_label(Lang::En, false), "EN");

        assert!(should_show_pwhint(PasswordFlag::Password, false));
        assert!(!should_show_pwhint(PasswordFlag::Password, true));
        assert!(!should_show_pwhint(PasswordFlag::Pending, false));
        assert!(!should_show_pwhint(PasswordFlag::Safe, false));
    }
}
