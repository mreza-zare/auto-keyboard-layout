use core_types::{AppConfig, DecodedPair, KeyCode, KeyEvent, Lang, PersianLayoutKind};

use crate::keymaps::{
    ascii_to_physical, key_index, lookup_en_char_by_idx, lookup_fa_str, lookup_fa_str_by_idx,
};
use crate::normalize::normalize_fa;

#[inline]
fn is_legacy_zwnj_chord(ev: &KeyEvent, fa_layout: PersianLayoutKind) -> bool {
    fa_layout == PersianLayoutKind::Legacy
        && ev.ctrl
        && ev.shift
        && !ev.alt
        && matches!(ev.code, KeyCode::Char('2'))
}

pub fn decode_events(
    events: &[KeyEvent],
    fa_layout: PersianLayoutKind,
    cfg: &AppConfig,
) -> DecodedPair {
    let mut en = String::with_capacity(events.len());
    let mut fa = String::with_capacity(events.len() * 2);
    let mut shift_flags = Vec::with_capacity(events.len());

    for ev in events {
        if is_legacy_zwnj_chord(ev, fa_layout) || ev.is_zwnj {
            fa.push('\u{200c}');
            shift_flags.push(ev.shift);
            continue;
        }

        // Skip Ctrl/Alt shortcuts unless AltGr is active.
        if (ev.ctrl || ev.alt) && !ev.alt_gr {
            continue;
        }

        match ev.code {
            KeyCode::Char(base) => {
                let is_alpha = base.is_ascii_lowercase();
                // CapsLock flips EN ASCII letter case, NEVER Persian Shift-layer symbols!
                let en_shift = if is_alpha {
                    ev.shift ^ ev.caps_lock
                } else {
                    ev.shift
                };
                if let Some(idx) = key_index(base) {
                    en.push(lookup_en_char_by_idx(idx, en_shift));
                    if !cfg.convert_digits && base.is_ascii_digit() && !ev.shift {
                        fa.push(base);
                    } else {
                        fa.push_str(lookup_fa_str_by_idx(idx, ev.shift, fa_layout));
                    }
                } else {
                    en.push(if en_shift {
                        base.to_ascii_uppercase()
                    } else {
                        base
                    });
                    fa.push(base);
                }
                shift_flags.push(ev.shift);
            }
            KeyCode::Oem102 => {
                // ISO 102/105 extra key next to Left Shift (best-effort fallback until Win32 ToUnicodeEx in Phase 1).
                en.push(if ev.shift { '|' } else { '\\' });
                if let Some(mapped) = lookup_fa_str('\\', ev.shift, fa_layout) {
                    fa.push_str(mapped);
                } else {
                    fa.push(if ev.shift { '|' } else { '\\' });
                }
                shift_flags.push(ev.shift);
            }
            KeyCode::Space => {
                en.push(' ');
                if fa_layout == PersianLayoutKind::Standard && ev.shift {
                    fa.push('\u{200c}');
                } else {
                    fa.push(' ');
                }
                shift_flags.push(ev.shift);
            }
            _ => {}
        }
    }

    let fa_normalized = normalize_fa(&fa);
    DecodedPair {
        en,
        fa,
        fa_normalized,
        shift_flags,
    }
}

pub fn decode_physical_ascii(
    raw: &str,
    fa_layout: PersianLayoutKind,
    cfg: &AppConfig,
) -> DecodedPair {
    let mut events = Vec::with_capacity(raw.len());
    for c in raw.chars() {
        let (code, shift) = ascii_to_physical(c);
        events.push(KeyEvent {
            code,
            shift,
            caps_lock: false,
            ctrl: false,
            alt: false,
            alt_gr: false,
            is_zwnj: false,
            timestamp_ms: 0,
        });
    }
    decode_events(&events, fa_layout, cfg)
}

pub fn is_word_boundary_key(ev: &KeyEvent, source_lang: Lang, fa_layout: PersianLayoutKind) -> bool {
    if ev.is_zwnj {
        return false;
    }
    if source_lang == Lang::Fa && is_legacy_zwnj_chord(ev, fa_layout) {
        return false;
    }
    // Non-AltGr Ctrl/Alt chords end the current word token (never stay glued across shortcuts).
    if (ev.ctrl || ev.alt) && !ev.alt_gr {
        return true;
    }
    match ev.code {
        KeyCode::Space => !(source_lang == Lang::Fa && fa_layout == PersianLayoutKind::Standard && ev.shift),
        KeyCode::Tab
        | KeyCode::Enter
        | KeyCode::Esc
        | KeyCode::Backspace
        | KeyCode::Delete
        | KeyCode::ArrowLeft
        | KeyCode::ArrowRight
        | KeyCode::ArrowUp
        | KeyCode::ArrowDown
        | KeyCode::Home
        | KeyCode::End
        | KeyCode::PageUp
        | KeyCode::PageDown => true,
        // Never treat ASCII `, ; ' [ ]` or unshifted `\` (Windows paths on Standard, `پ` on Legacy) as word boundaries.
        KeyCode::Char(',' | ';' | '\'' | '[' | ']') => false,
        KeyCode::Char('\\') => ev.shift,
        KeyCode::Char(_) | KeyCode::Oem102 => false,
    }
}
