use core::ffi::c_void;
use core_types::{KeyCode, KeyEvent, Lang, PersianLayoutKind};
use std::collections::HashMap;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    ERROR_INVALID_WINDOW_HANDLE, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, HWND, LPARAM, WPARAM,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
    REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, GetKeyboardLayoutList, MapVirtualKeyExW, ToUnicodeEx, HKL,
    MAPVK_VK_TO_VSC, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE,
    VK_HOME, VK_LEFT, VK_MENU, VK_NEXT, VK_OEM_1, VK_OEM_102, VK_OEM_2, VK_OEM_3, VK_OEM_4,
    VK_OEM_5, VK_OEM_6, VK_OEM_7, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS,
    VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, PostMessageW,
    GA_ROOT, GUITHREADINFO, WM_INPUTLANGCHANGEREQUEST,
};

const LANG_ID_FA: u16 = 0x0429;
const TO_UNICODE_NO_STATE_CHANGE: u32 = 0x4;
const TO_UNICODE_BUF_LEN: usize = 16;
const MAX_CACHE_ENTRIES: usize = 2048;
const MAX_REG_KEY_UTF16: usize = 256;
const MAX_REG_VAL_UTF16: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledPersianLayout {
    pub hkl: isize,
    pub klid: String,
    pub kind: PersianLayoutKind,
}

#[derive(Debug, Clone)]
struct RegistryLayoutEntry {
    klid: String,
    layout_id: String,
    layout_file: String,
    layout_text: String,
}

struct OwnedHkey(HKEY);

impl Drop for OwnedHkey {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0.0.is_null() {
            // SAFETY: `self.0` was opened by `RegOpenKeyExW` and is closed once on Drop.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

#[inline]
fn hwnd_from_isize(hwnd: isize) -> HWND {
    HWND(hwnd as *mut c_void)
}

#[inline]
fn parse_hex_u32(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if stripped.is_empty() {
        return None;
    }
    u32::from_str_radix(stripped, 16).ok()
}

#[inline]
fn win32_error_from_error(err: &windows::core::Error) -> u32 {
    let hr = err.code().0 as u32;
    if (hr & 0xFFFF_0000) == 0x8007_0000 {
        hr & 0xFFFF
    } else {
        hr
    }
}

#[inline]
fn infer_kind_from_hkl(hkl: isize) -> PersianLayoutKind {
    let hi = ((hkl as u32) >> 16) as u16;
    if (hi & 0xF000) == 0xF000 {
        PersianLayoutKind::Standard
    } else {
        PersianLayoutKind::Legacy
    }
}

/// Classifies a `0x0429` registry entry into `Standard` (ISIRI 9147) or `Legacy`.
fn classify_persian_layout_kind(klid: &str, layout_file: &str, layout_text: &str) -> PersianLayoutKind {
    let klid_lower = klid.trim().to_ascii_lowercase();
    let file_lower = layout_file.trim().to_ascii_lowercase();
    let text_lower = layout_text.trim().to_ascii_lowercase();

    if klid_lower == "00050429"
        || file_lower == "kbdfar.dll"
        || text_lower.contains("standard")
        || text_lower.contains("isiri")
        || text_lower.contains("9147")
    {
        PersianLayoutKind::Standard
    } else if klid_lower == "00000429" || file_lower == "kbdfa.dll" || text_lower.contains("legacy") {
        PersianLayoutKind::Legacy
    } else {
        PersianLayoutKind::Standard
    }
}

/// Matches a Win32 `HKL` against a registry keyboard-layout entry's `Layout Id` (`REG_SZ`, e.g.
/// `"003a"` / `"0005"`) and `KLID` (e.g. `"00050429"`, `"00000429"`, or custom MSKLC `"a0000429"`).
///
/// On Windows 10/11, substituted layouts such as `ISIRI 9147` (`00050429`) expose an `HKL` high
/// word of `0xF000 | (Layout Id & 0x0FFF)` rather than the `KLID` high word (`0x0005`).
pub fn match_hkl_to_layout_id(hkl: isize, layout_id_hex: &str, klid: &str) -> bool {
    let hkl_u32 = hkl as u32;
    let lang_id = (hkl_u32 & 0xFFFF) as u16;
    let hi = (hkl_u32 >> 16) as u16;

    let Some(klid_val) = parse_hex_u32(klid) else {
        return false;
    };
    let klid_lang = (klid_val & 0xFFFF) as u16;
    let klid_hi = (klid_val >> 16) as u16;

    if lang_id != klid_lang {
        return false;
    }

    if (hi & 0xF000) == 0xF000 {
        let hkl_sub_id = hi & 0x0FFF;
        if let Some(layout_id) = parse_hex_u32(layout_id_hex) {
            return hkl_sub_id == (layout_id as u16 & 0x0FFF);
        }
        return klid_hi != 0 && hkl_sub_id == (klid_hi & 0x0FFF);
    }

    if hi == lang_id {
        return klid_hi == 0 && layout_id_hex.trim().is_empty();
    }

    klid_hi != 0 && hi == klid_hi
}

/// Discovers loaded Persian (`0x0429`) keyboard layouts in the current session by combining
/// `GetKeyboardLayoutList` with `HKLM\SYSTEM\CurrentControlSet\Control\Keyboard Layouts`.
pub fn detect_installed_persian_layouts() -> Vec<InstalledPersianLayout> {
    let hkls = query_loaded_hkls();
    if hkls.is_empty() {
        return Vec::new();
    }

    let reg_entries = enumerate_persian_registry_layouts();
    let mut out = Vec::new();

    for hkl in hkls {
        let hkl_u32 = hkl as u32;
        if (hkl_u32 & 0xFFFF) as u16 != LANG_ID_FA {
            continue;
        }
        if out.iter().any(|existing: &InstalledPersianLayout| existing.hkl as u32 == hkl_u32) {
            continue;
        }

        if let Some(entry) = reg_entries
            .iter()
            .find(|e| match_hkl_to_layout_id(hkl, &e.layout_id, &e.klid))
        {
            out.push(InstalledPersianLayout {
                hkl,
                klid: entry.klid.clone(),
                kind: classify_persian_layout_kind(&entry.klid, &entry.layout_file, &entry.layout_text),
            });
        } else {
            let hi = (hkl_u32 >> 16) as u16;
            let kind = infer_kind_from_hkl(hkl);
            let klid = if (hi & 0xF000) == 0xF000 {
                format!("{hi:04X}0429")
            } else {
                "00000429".to_owned()
            };
            out.push(InstalledPersianLayout { hkl, klid, kind });
        }
    }

    out
}

fn query_loaded_hkls() -> Vec<isize> {
    // SAFETY: Passing `None` queries the count of active keyboard layout handles.
    let count = unsafe { GetKeyboardLayoutList(None) };
    if count <= 0 {
        return Vec::new();
    }
    let mut buf = vec![HKL::default(); count as usize];
    // SAFETY: `buf` is valid writable memory for `count` `HKL` handles.
    let written = unsafe { GetKeyboardLayoutList(Some(&mut buf)) };
    if written <= 0 {
        return Vec::new();
    }
    let len = (written as usize).min(buf.len());
    buf[..len].iter().map(|h| h.0 as isize).collect()
}

fn enumerate_persian_registry_layouts() -> Vec<RegistryLayoutEntry> {
    let mut root = HKEY::default();
    // SAFETY: Opens well-known read-only system key; wrapped immediately in RAII `OwnedHkey`.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            w!(r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts"),
            Some(0),
            KEY_READ,
            &mut root,
        )
    };
    if status != ERROR_SUCCESS {
        return Vec::new();
    }
    let _root_guard = OwnedHkey(root);

    let mut entries = Vec::new();
    let mut index: u32 = 0;
    let mut name_buf = [0u16; MAX_REG_KEY_UTF16];

    loop {
        let mut name_len = name_buf.len() as u32;
        // SAFETY: `root` is an open registry key and `name_buf` has capacity `name_len` UTF-16 units.
        let status = unsafe {
            RegEnumKeyExW(
                root,
                index,
                Some(windows::core::PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                None,
                None,
                None,
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        index = index.wrapping_add(1);
        if status != ERROR_SUCCESS {
            continue;
        }

        let slice_len = (name_len as usize).min(name_buf.len());
        let klid = String::from_utf16_lossy(&name_buf[..slice_len]);
        let Some(klid_val) = parse_hex_u32(&klid) else {
            continue;
        };
        if (klid_val & 0xFFFF) as u16 != LANG_ID_FA {
            continue;
        }

        let mut sub_key_utf16 = Vec::with_capacity(slice_len + 1);
        sub_key_utf16.extend_from_slice(&name_buf[..slice_len]);
        sub_key_utf16.push(0);

        let mut sub = HKEY::default();
        // SAFETY: `sub_key_utf16` is NUL-terminated and opened strictly read-only.
        let open_status = unsafe {
            RegOpenKeyExW(
                root,
                PCWSTR(sub_key_utf16.as_ptr()),
                Some(0),
                KEY_READ,
                &mut sub,
            )
        };
        if open_status != ERROR_SUCCESS {
            continue;
        }
        let _sub_guard = OwnedHkey(sub);

        entries.push(RegistryLayoutEntry {
            klid,
            layout_id: read_reg_sz(sub, w!("Layout Id")),
            layout_file: read_reg_sz(sub, w!("Layout File")),
            layout_text: read_reg_sz(sub, w!("Layout Text")),
        });
    }

    entries
}

fn read_reg_sz(hkey: HKEY, value_name: PCWSTR) -> String {
    let mut buf = [0u16; MAX_REG_VAL_UTF16];
    let mut val_type = REG_VALUE_TYPE::default();
    let mut byte_len = (buf.len() * core::mem::size_of::<u16>()) as u32;
    // SAFETY: `buf` is valid writable memory of size `byte_len` bytes.
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            value_name,
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr().cast::<u8>()),
            Some(&mut byte_len),
        )
    };
    if status != ERROR_SUCCESS || val_type != REG_SZ {
        return String::new();
    }
    let units = (byte_len as usize / core::mem::size_of::<u16>()).min(buf.len());
    let trimmed = &buf[..units];
    let end = trimmed.iter().position(|&c| c == 0).unwrap_or(trimmed.len());
    String::from_utf16_lossy(&trimmed[..end])
}

/// Resolves `(hwnd_focus_or_fg, hwnd_fg)` via `GetGUIThreadInfo`, falling back to `hwnd_fg` when
/// `hwndFocus` is null (as in Chromium/Electron/UWP windows or across UIPI boundaries).
pub fn resolve_target_hwnd() -> (isize, isize) {
    // SAFETY: `GetForegroundWindow` takes no arguments.
    let fg = unsafe { GetForegroundWindow() };
    let hwnd_fg = fg.0 as isize;
    if hwnd_fg == 0 {
        return (0, 0);
    }

    // SAFETY: `GetWindowThreadProcessId` validates `fg`.
    let tid = unsafe { GetWindowThreadProcessId(fg, None) };
    if tid == 0 {
        return (hwnd_fg, hwnd_fg);
    }

    let mut gti = GUITHREADINFO {
        cbSize: core::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `cbSize` matches `GUITHREADINFO` and `gti` is valid writable stack memory.
    let ok = unsafe { GetGUIThreadInfo(tid, &mut gti) };
    if ok.is_ok() && !gti.hwndFocus.0.is_null() {
        (gti.hwndFocus.0 as isize, hwnd_fg)
    } else {
        (hwnd_fg, hwnd_fg)
    }
}

/// Pure selector behind `active_lang_and_fa_layout`: maps `active_hkl` to `(Lang, target FA
/// layout)` while preserving the user's chosen `Standard` or `Legacy` `HKL` across EN switches.
pub fn select_active_lang_and_fa_layout(
    active_hkl: isize,
    installed: &[InstalledPersianLayout],
    last_fa_hkl: isize,
) -> (Lang, Option<InstalledPersianLayout>) {
    let active_u32 = active_hkl as u32;
    if (active_u32 & 0xFFFF) as u16 == LANG_ID_FA {
        let layout = installed
            .iter()
            .find(|l| l.hkl as u32 == active_u32)
            .cloned()
            .unwrap_or_else(|| {
                let hi = (active_u32 >> 16) as u16;
                InstalledPersianLayout {
                    hkl: active_hkl,
                    klid: if (hi & 0xF000) == 0xF000 {
                        format!("{hi:04X}0429")
                    } else {
                        "00000429".to_owned()
                    },
                    kind: infer_kind_from_hkl(active_hkl),
                }
            });
        return (Lang::Fa, Some(layout));
    }

    let preferred = if last_fa_hkl != 0 {
        let last_u32 = last_fa_hkl as u32;
        installed.iter().find(|l| l.hkl as u32 == last_u32).cloned()
    } else {
        None
    };

    let target = preferred.or_else(|| {
        installed
            .iter()
            .find(|l| l.kind == PersianLayoutKind::Standard)
            .or_else(|| installed.first())
            .cloned()
    });
    (Lang::En, target)
}

/// Queries the active keyboard layout for `hwnd`'s thread once and returns
/// `(Lang, active_hkl, preferred_fa_layout)`.
pub fn active_lang_hkl_and_fa_layout(
    hwnd: isize,
    installed: &[InstalledPersianLayout],
    last_fa_hkl: isize,
) -> (Lang, isize, Option<InstalledPersianLayout>) {
    let tid = if hwnd != 0 {
        // SAFETY: `GetWindowThreadProcessId` validates `hwnd`.
        unsafe { GetWindowThreadProcessId(hwnd_from_isize(hwnd), None) }
    } else {
        0
    };
    // SAFETY: `GetKeyboardLayout(tid)` accepts 0 (current thread) or a valid thread ID.
    let active_hkl = unsafe { GetKeyboardLayout(tid) }.0 as isize;
    let (lang, layout) = select_active_lang_and_fa_layout(active_hkl, installed, last_fa_hkl);
    (lang, active_hkl, layout)
}

/// Queries the active keyboard layout for `hwnd`'s thread and resolves both `Lang` and the
/// preferred Persian layout (preserving `last_fa_hkl` across EN switches).
pub fn active_lang_and_fa_layout(
    hwnd: isize,
    installed: &[InstalledPersianLayout],
    last_fa_hkl: isize,
) -> (Lang, Option<InstalledPersianLayout>) {
    let (lang, _, layout) = active_lang_hkl_and_fa_layout(hwnd, installed, last_fa_hkl);
    (lang, layout)
}

/// Deduplicates `[hwnd_focus, hwnd_fg, hwnd_root]` while preserving order and removing zeros.
pub fn dedup_target_hwnds(hwnd_focus: isize, hwnd_fg: isize, hwnd_root: isize) -> Vec<isize> {
    let mut out = Vec::with_capacity(3);
    for candidate in [hwnd_focus, hwnd_fg, hwnd_root] {
        if candidate != 0 && !out.contains(&candidate) {
            out.push(candidate);
        }
    }
    out
}

/// Posts `WM_INPUTLANGCHANGEREQUEST` non-blockingly via `PostMessageW` to the deduplicated set of
/// `[hwnd_focus, hwnd_fg, GA_ROOT]`. Returns `Ok(())` if at least one target accepted the message,
/// or the first Win32 error code (e.g. `ERROR_ACCESS_DENIED = 5` under UIPI).
pub fn request_hkl(hwnd_focus: isize, hwnd_fg: isize, hkl: isize) -> Result<(), u32> {
    let root_src = if hwnd_focus != 0 { hwnd_focus } else { hwnd_fg };
    let hwnd_root = if root_src != 0 {
        // SAFETY: `GetAncestor` validates the handle and returns null on invalid HWNDs.
        unsafe { GetAncestor(hwnd_from_isize(root_src), GA_ROOT) }.0 as isize
    } else {
        0
    };

    let targets = dedup_target_hwnds(hwnd_focus, hwnd_fg, hwnd_root);
    if targets.is_empty() {
        return Err(ERROR_INVALID_WINDOW_HANDLE.0);
    }

    let mut any_ok = false;
    let mut first_err = None;
    for target in targets {
        // SAFETY: Asynchronous `PostMessageW` never blocks on hung windows; `lParam` carries the
        // explicit target `HKL`.
        let res = unsafe {
            PostMessageW(
                Some(hwnd_from_isize(target)),
                WM_INPUTLANGCHANGEREQUEST,
                WPARAM(0),
                LPARAM(hkl),
            )
        };
        match res {
            Ok(()) => any_ok = true,
            Err(err) => {
                if first_err.is_none() {
                    first_err = Some(win32_error_from_error(&err));
                }
            }
        }
    }

    if any_ok {
        Ok(())
    } else {
        Err(first_err.unwrap_or(ERROR_INVALID_WINDOW_HANDLE.0))
    }
}

#[inline]
fn pack_mod_bits(shift: bool, caps: bool, ctrl: bool, alt_gr: bool) -> u8 {
    (shift as u8) | ((caps as u8) << 1) | ((ctrl as u8) << 2) | ((alt_gr as u8) << 3)
}

#[inline]
fn vk_to_physical_key_code(vk: u32) -> Option<KeyCode> {
    if (b'0' as u32..=b'9' as u32).contains(&vk) {
        return Some(KeyCode::Char(vk as u8 as char));
    }
    if (b'A' as u32..=b'Z' as u32).contains(&vk) {
        return Some(KeyCode::Char((vk as u8 + 32) as char));
    }
    match vk as u16 {
        x if x == VK_OEM_102.0 => Some(KeyCode::Oem102),
        x if x == VK_OEM_3.0 => Some(KeyCode::Char('`')),
        x if x == VK_OEM_MINUS.0 => Some(KeyCode::Char('-')),
        x if x == VK_OEM_PLUS.0 => Some(KeyCode::Char('=')),
        x if x == VK_OEM_4.0 => Some(KeyCode::Char('[')),
        x if x == VK_OEM_6.0 => Some(KeyCode::Char(']')),
        x if x == VK_OEM_5.0 => Some(KeyCode::Char('\\')),
        x if x == VK_OEM_1.0 => Some(KeyCode::Char(';')),
        x if x == VK_OEM_7.0 => Some(KeyCode::Char('\'')),
        x if x == VK_OEM_COMMA.0 => Some(KeyCode::Char(',')),
        x if x == VK_OEM_PERIOD.0 => Some(KeyCode::Char('.')),
        x if x == VK_OEM_2.0 => Some(KeyCode::Char('/')),
        x if x == VK_SPACE.0 => Some(KeyCode::Space),
        x if x == VK_TAB.0 => Some(KeyCode::Tab),
        x if x == VK_RETURN.0 => Some(KeyCode::Enter),
        x if x == VK_BACK.0 => Some(KeyCode::Backspace),
        x if x == VK_DELETE.0 => Some(KeyCode::Delete),
        x if x == VK_ESCAPE.0 => Some(KeyCode::Esc),
        x if x == VK_LEFT.0 => Some(KeyCode::ArrowLeft),
        x if x == VK_RIGHT.0 => Some(KeyCode::ArrowRight),
        x if x == VK_UP.0 => Some(KeyCode::ArrowUp),
        x if x == VK_DOWN.0 => Some(KeyCode::ArrowDown),
        x if x == VK_HOME.0 => Some(KeyCode::Home),
        x if x == VK_END.0 => Some(KeyCode::End),
        x if x == VK_PRIOR.0 => Some(KeyCode::PageUp),
        x if x == VK_NEXT.0 => Some(KeyCode::PageDown),
        _ => None,
    }
}

/// Caches `ToUnicodeEx(..., dwFlags = 0x4, hkl)` translations (Win10 `1607+`) and provides the
/// single authoritative bridge from Win32 raw key events into `core_types::KeyEvent`.
#[derive(Debug, Default)]
pub struct OsKeymapCache {
    cache: HashMap<(u32, u32, u32, u8), Option<String>>,
}

impl OsKeymapCache {
    pub fn new() -> Self {
        Self {
            cache: HashMap::new(),
        }
    }

    fn translate_uncached(
        hkl: isize,
        vk: u32,
        scan: u32,
        shift: bool,
        caps: bool,
        ctrl: bool,
        alt_gr: bool,
    ) -> (Option<String>, i32) {
        let hkl_handle = HKL(hkl as *mut c_void);
        let effective_scan = if scan == 0 {
            // SAFETY: `MapVirtualKeyExW` validates `vk` and `hkl_handle`.
            unsafe { MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC, Some(hkl_handle)) }
        } else {
            scan
        };

        let mut key_state = [0u8; 256];
        if shift {
            key_state[VK_SHIFT.0 as usize] = 0x80;
        }
        if caps {
            // `VK_CAPITAL` toggle state lives in the low bit (0x01), never 0x80.
            key_state[VK_CAPITAL.0 as usize] = 0x01;
        }
        if alt_gr {
            // Windows represents AltGr as simultaneous Ctrl + Alt down in the keyboard state array.
            key_state[VK_CONTROL.0 as usize] = 0x80;
            key_state[VK_MENU.0 as usize] = 0x80;
        } else if ctrl {
            key_state[VK_CONTROL.0 as usize] = 0x80;
        }

        let mut buf = [0u16; TO_UNICODE_BUF_LEN];
        // SAFETY: `dwFlags = 0x4` (Win10 1607+) avoids mutating kernel dead-key state;
        // `key_state` is 256 bytes and `buf` is valid writable UTF-16 memory.
        let ret = unsafe {
            ToUnicodeEx(
                vk,
                effective_scan,
                &key_state,
                &mut buf,
                TO_UNICODE_NO_STATE_CHANGE,
                Some(hkl_handle),
            )
        };

        if ret <= 0 {
            // `ret == 0`: no translation; `ret < 0` (`-1`): dead key (kernel state untouched).
            return (None, ret);
        }

        let len = (ret as usize).min(buf.len());
        let text = String::from_utf16_lossy(&buf[..len]);
        if text.is_empty() {
            (None, ret)
        } else {
            (Some(text), ret)
        }
    }

    /// Translates a raw virtual key under `hkl` using `ToUnicodeEx(..., dwFlags = 0x4)` with
    /// `MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC, hkl)` fallback when `scan == 0`, low-bit
    /// `VK_CAPITAL = 0x01`, full multi-char output (`ret > 1`), and safe dead-key (`ret == -1`)
    /// handling.
    pub fn translate(
        &mut self,
        hkl: isize,
        vk: u32,
        scan: u32,
        shift: bool,
        caps: bool,
        ctrl: bool,
        alt_gr: bool,
    ) -> Option<String> {
        let key = (hkl as u32, vk, scan, pack_mod_bits(shift, caps, ctrl, alt_gr));
        if let Some(cached) = self.cache.get(&key) {
            return cached.clone();
        }
        let (translated, _) = Self::translate_uncached(hkl, vk, scan, shift, caps, ctrl, alt_gr);
        if self.cache.len() >= MAX_CACHE_ENTRIES {
            self.cache.clear();
        }
        self.cache.insert(key, translated.clone());
        translated
    }

    /// Single authoritative bridge from Win32 raw keys to `core_types::KeyEvent`.
    ///
    /// Maps `VK_OEM_102` to `KeyCode::Oem102`, marks `Ctrl+Shift+2` on `Legacy` Persian as
    /// `is_zwnj = true`, and preserves `Shift+Space` on `Standard` Persian as
    /// `(KeyCode::Space, shift = true, is_zwnj = false)` so `layout::decoder` emits ZWNJ in FA
    /// while preserving `' '` and word-boundary behavior in EN.
    #[allow(clippy::too_many_arguments)]
    pub fn raw_to_key_event(
        &mut self,
        vk: u32,
        _scan: u32,
        shift: bool,
        caps: bool,
        ctrl: bool,
        alt: bool,
        alt_gr: bool,
        timestamp_ms: u64,
        fa_layout: PersianLayoutKind,
    ) -> Option<KeyEvent> {
        let code = vk_to_physical_key_code(vk)?;
        let is_legacy_zwnj = fa_layout == PersianLayoutKind::Legacy
            && ctrl
            && shift
            && !alt
            && !alt_gr
            && vk == b'2' as u32;

        Some(KeyEvent {
            code,
            shift,
            caps_lock: caps,
            ctrl,
            alt,
            alt_gr,
            is_zwnj: is_legacy_zwnj,
            timestamp_ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_match_hkl_to_layout_id_handles_substituted_win11_isiri_handles() {
        // Substituted Win10/11 high word (`0xF000 | Layout Id`) matches registry `Layout Id`.
        assert!(match_hkl_to_layout_id(0xF025_0429, "0025", "00050429"));
        assert!(match_hkl_to_layout_id(0xF005_0429, "0005", "00050429"));
        assert!(match_hkl_to_layout_id(0xF03A_0429, "003a", "00050429"));
        assert!(match_hkl_to_layout_id(
            0xFFFF_FFFF_F03A_0429_u64 as isize,
            "003A",
            "00050429"
        ));
        // Wrong `Layout Id` must NOT match a different substituted handle.
        assert!(!match_hkl_to_layout_id(0xF025_0429, "0005", "00050429"));
        // Substituted `ISIRI 9147` handle must NOT match Legacy `00000429`.
        assert!(!match_hkl_to_layout_id(0xF025_0429, "", "00000429"));
        assert!(!match_hkl_to_layout_id(0xF03A_0429, "", "00000429"));
        // Unsubstituted Legacy `0x04290429` matches `00000429`, never `00050429`.
        assert!(match_hkl_to_layout_id(0x0429_0429, "", "00000429"));
        assert!(!match_hkl_to_layout_id(0x0429_0429, "0005", "00050429"));
        assert!(!match_hkl_to_layout_id(0x0429_0429, "003a", "00050429"));
        // Custom MSKLC `xxxx0429` with substituted `Layout Id`.
        assert!(match_hkl_to_layout_id(0xF0C0_0429, "00c0", "a0000429"));
        // Non-Persian `LANGID` must never match Persian entries even if `Layout Id` matches.
        assert!(!match_hkl_to_layout_id(0xF03A_0409, "003a", "00050429"));
        assert!(!match_hkl_to_layout_id(0x0409_0409, "", "00000429"));
        // Direct non-substituted KLID handle (rare legacy/synthetic case).
        assert!(match_hkl_to_layout_id(0x0005_0429, "0005", "00050429"));
        // Invalid KLID safely returns false.
        assert!(!match_hkl_to_layout_id(0xF03A_0429, "003a", ""));
        assert!(!match_hkl_to_layout_id(0xF03A_0429, "003a", "zzzz"));
    }

    #[test]
    fn test_dedup_target_hwnds_removes_duplicates_and_zeros() {
        assert_eq!(dedup_target_hwnds(0, 0, 0), Vec::<isize>::new());
        assert_eq!(dedup_target_hwnds(10, 10, 10), vec![10]);
        assert_eq!(dedup_target_hwnds(0, 20, 20), vec![20]);
        assert_eq!(dedup_target_hwnds(10, 0, 30), vec![10, 30]);
        assert_eq!(dedup_target_hwnds(10, 20, 10), vec![10, 20]);
        assert_eq!(dedup_target_hwnds(10, 20, 20), vec![10, 20]);
        assert_eq!(dedup_target_hwnds(10, 20, 30), vec![10, 20, 30]);
    }

    #[test]
    fn test_select_active_lang_and_fa_layout_preserves_chosen_hkl() {
        let legacy = InstalledPersianLayout {
            hkl: 0x0429_0429,
            klid: "00000429".to_owned(),
            kind: PersianLayoutKind::Legacy,
        };
        let standard = InstalledPersianLayout {
            hkl: 0xF03A_0429,
            klid: "00050429".to_owned(),
            kind: PersianLayoutKind::Standard,
        };
        let both = [legacy.clone(), standard.clone()];

        // Active Legacy FA reports Legacy.
        assert_eq!(
            select_active_lang_and_fa_layout(0x0429_0429, &both, 0xF03A_0429),
            (Lang::Fa, Some(legacy.clone()))
        );
        // Active Standard FA (sign-extended 64-bit HKL) reports Standard.
        assert_eq!(
            select_active_lang_and_fa_layout(0xFFFF_FFFF_F03A_0429_u64 as isize, &both, 0x0429_0429),
            (Lang::Fa, Some(standard.clone()))
        );
        // Switching to EN preserves user's last chosen Legacy HKL.
        assert_eq!(
            select_active_lang_and_fa_layout(0x0409_0409, &both, 0x0429_0429),
            (Lang::En, Some(legacy.clone()))
        );
        // Switching to EN with no prior FA choice prefers Standard regardless of slice order.
        assert_eq!(
            select_active_lang_and_fa_layout(0x0409_0409, &both, 0),
            (Lang::En, Some(standard.clone()))
        );
        // Stale `last_fa_hkl` not in `installed` falls back cleanly to Standard.
        assert_eq!(
            select_active_lang_and_fa_layout(0x0409_0409, &both, 0xF099_0429),
            (Lang::En, Some(standard))
        );
        // Empty installed list yields None on EN, synthesized layout on FA.
        assert_eq!(select_active_lang_and_fa_layout(0x0409_0409, &[], 0), (Lang::En, None));
        let (lang, synth) = select_active_lang_and_fa_layout(0xF03A_0429, &[], 0);
        assert_eq!(lang, Lang::Fa);
        assert_eq!(synth.unwrap().kind, PersianLayoutKind::Standard);

        assert_eq!(
            classify_persian_layout_kind("00050429", "kbdfar.dll", "Persian (Standard)"),
            PersianLayoutKind::Standard
        );
        assert_eq!(
            classify_persian_layout_kind("00000429", "KBDFA.DLL", "Persian"),
            PersianLayoutKind::Legacy
        );
    }

    #[test]
    fn test_raw_to_key_event_maps_oem102_and_zwnj_chords() {
        let mut cache = OsKeymapCache::new();

        let oem102 = cache
            .raw_to_key_event(
                VK_OEM_102.0 as u32,
                0x56,
                true,
                false,
                false,
                false,
                true,
                42,
                PersianLayoutKind::Standard,
            )
            .expect("VK_OEM_102 must map");
        assert_eq!(oem102.code, KeyCode::Oem102);
        assert!(oem102.shift);
        assert!(oem102.alt_gr);
        assert!(!oem102.is_zwnj);
        assert_eq!(oem102.timestamp_ms, 42);

        let legacy_zwnj = cache
            .raw_to_key_event(
                b'2' as u32,
                0x03,
                true,
                false,
                true,
                false,
                false,
                50,
                PersianLayoutKind::Legacy,
            )
            .expect("Legacy Ctrl+Shift+2 must map");
        assert_eq!(legacy_zwnj.code, KeyCode::Char('2'));
        assert!(legacy_zwnj.is_zwnj);

        let std_ctrl_shift_2 = cache
            .raw_to_key_event(
                b'2' as u32,
                0x03,
                true,
                false,
                true,
                false,
                false,
                51,
                PersianLayoutKind::Standard,
            )
            .expect("Standard Ctrl+Shift+2 must map");
        assert_eq!(std_ctrl_shift_2.code, KeyCode::Char('2'));
        assert!(!std_ctrl_shift_2.is_zwnj);

        let std_shift_space = cache
            .raw_to_key_event(
                VK_SPACE.0 as u32,
                0x39,
                true,
                false,
                false,
                false,
                false,
                60,
                PersianLayoutKind::Standard,
            )
            .expect("Standard Shift+Space must map");
        assert_eq!(std_shift_space.code, KeyCode::Space);
        assert!(std_shift_space.shift);
        assert!(!std_shift_space.is_zwnj);

        let backslash = cache
            .raw_to_key_event(
                VK_OEM_5.0 as u32,
                0x2B,
                false,
                false,
                false,
                false,
                false,
                70,
                PersianLayoutKind::Legacy,
            )
            .expect("VK_OEM_5 must map");
        assert_eq!(backslash.code, KeyCode::Char('\\'));

        let letter_a = cache
            .raw_to_key_event(
                b'A' as u32,
                0x1E,
                false,
                true,
                false,
                false,
                false,
                80,
                PersianLayoutKind::Standard,
            )
            .expect("A must map");
        assert_eq!(letter_a.code, KeyCode::Char('a'));
        assert!(letter_a.caps_lock);

        assert_eq!(
            cache.raw_to_key_event(
                VK_SHIFT.0 as u32,
                0x2A,
                true,
                false,
                false,
                false,
                false,
                90,
                PersianLayoutKind::Standard,
            ),
            None
        );
    }

    #[test]
    fn test_os_keymap_cache_translate_uses_capslock_low_bit_and_scan_fallback() {
        let mut cache = OsKeymapCache::new();
        let hkl = 0x0409_0409_isize;
        // `scan = 0` exercises `MapVirtualKeyExW` fallback; `caps = true` exercises low-bit `0x01`.
        assert_eq!(
            cache.translate(hkl, b'A' as u32, 0, false, false, false, false).as_deref(),
            Some("a")
        );
        assert_eq!(
            cache.translate(hkl, b'A' as u32, 0, false, true, false, false).as_deref(),
            Some("A")
        );
        assert_eq!(
            cache.translate(hkl, b'A' as u32, 0, true, true, false, false).as_deref(),
            Some("a")
        );
        // Repeat call hits cache cleanly.
        assert_eq!(
            cache.translate(hkl, b'A' as u32, 0, false, true, false, false).as_deref(),
            Some("A")
        );
    }

    #[test]
    #[ignore = "requires a loaded Windows 0x0429 Persian keyboard layout"]
    fn test_os_keymap_cache_live_driver_probe() {
        let loaded_all = query_loaded_hkls();
        println!(
            "All loaded HKLs ({}): {:?}",
            loaded_all.len(),
            loaded_all
                .iter()
                .map(|h| format!("0x{:08X}", *h as u32))
                .collect::<Vec<_>>()
        );
        let reg_entries = enumerate_persian_registry_layouts();
        println!("Registry 0x0429 entries: {reg_entries:#?}");

        let installed = detect_installed_persian_layouts();
        println!("Detected loaded 0x0429 layouts: {installed:#?}");
        if installed.is_empty() {
            println!("No 0x0429 Persian layout currently loaded in session.");
            return;
        }

        for layout in &installed {
            println!(
                "=== Probing {:?} KLID={} HKL=0x{:08X} ===",
                layout.kind, layout.klid, layout.hkl as u32
            );
            let probes: &[(&str, u32, bool, bool, bool, bool)] = &[
                ("Oem102", VK_OEM_102.0 as u32, false, false, false, false),
                ("Shift+Oem102", VK_OEM_102.0 as u32, true, false, false, false),
                ("AltGr+Oem102", VK_OEM_102.0 as u32, false, false, false, true),
                ("\\ (OEM_5)", VK_OEM_5.0 as u32, false, false, false, false),
                ("Shift+\\", VK_OEM_5.0 as u32, true, false, false, false),
                ("AltGr+\\", VK_OEM_5.0 as u32, false, false, false, true),
                ("m", b'M' as u32, false, false, false, false),
                ("Shift+m", b'M' as u32, true, false, false, false),
                ("Caps+m", b'M' as u32, false, true, false, false),
                ("AltGr+m", b'M' as u32, false, false, false, true),
                ("2", b'2' as u32, false, false, false, false),
                ("Shift+2", b'2' as u32, true, false, false, false),
                ("Ctrl+Shift+2", b'2' as u32, true, false, true, false),
                ("AltGr+2", b'2' as u32, false, false, false, true),
                ("Shift+Space", VK_SPACE.0 as u32, true, false, false, false),
                ("AltGr+Space", VK_SPACE.0 as u32, false, false, false, true),
                ("Shift+Q", b'Q' as u32, true, false, false, false),
                ("Shift+R", b'R' as u32, true, false, false, false),
                ("Shift+4", b'4' as u32, true, false, false, false),
                ("Shift+B", b'B' as u32, true, false, false, false),
                ("AltGr+B", b'B' as u32, false, false, false, true),
                ("OEM_3 (`)", VK_OEM_3.0 as u32, false, false, false, false),
                ("AltGr+A", b'A' as u32, false, false, false, true),
                ("AltGr+4", b'4' as u32, false, false, false, true),
                ("AltGr+Y", b'Y' as u32, false, false, false, true),
                ("AltGr+H", b'H' as u32, false, false, false, true),
                ("AltGr+[", VK_OEM_4.0 as u32, false, false, false, true),
                ("AltGr+,", VK_OEM_COMMA.0 as u32, false, false, false, true),
                ("AltGr+.", VK_OEM_PERIOD.0 as u32, false, false, false, true),
                ("AltGr+-", VK_OEM_MINUS.0 as u32, false, false, false, true),
            ];
            for &(label, vk, shift, caps, ctrl, alt_gr) in probes {
                let (out, ret) =
                    OsKeymapCache::translate_uncached(layout.hkl, vk, 0, shift, caps, ctrl, alt_gr);
                let hex = out.as_ref().map(|s| {
                    s.chars()
                        .map(|c| format!("U+{:04X}", c as u32))
                        .collect::<Vec<_>>()
                        .join(" ")
                });
                println!("  {label:14} ret={ret:2} -> {out:?} ({hex:?})");
            }
            // Scan all printable VKs with AltGr to distinguish unmapped keys from dead/multi-char outputs.
            let mut alt_gr_hits = Vec::new();
            for vk in 0x20u32..=0xDFu32 {
                let (out, ret) =
                    OsKeymapCache::translate_uncached(layout.hkl, vk, 0, false, false, false, true);
                if ret != 0 {
                    alt_gr_hits.push((vk, ret, out));
                }
            }
            println!("  AltGr scan hits (Ctrl+Alt=0x80): {alt_gr_hits:?}");
        }
    }
}
