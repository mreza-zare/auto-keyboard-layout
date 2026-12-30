use std::sync::atomic::{compiler_fence, Ordering};

use core_types::{AppConfig, KeyCode, KeyEvent, Lang, PersianLayoutKind};
use layout::decode_events;
use zeroize::Zeroize;

pub const WORD_BUFFER_CAP: usize = 64;

const ZERO_KEY_EVENT: KeyEvent = KeyEvent {
    code: KeyCode::Char('\0'),
    shift: false,
    caps_lock: false,
    ctrl: false,
    alt: false,
    alt_gr: false,
    is_zwnj: false,
    timestamp_ms: 0,
};

#[inline]
fn zeroize_key_slice(slice: &mut [KeyEvent]) {
    for slot in slice.iter_mut() {
        // SAFETY: `slot` is a valid, uniquely borrowed `KeyEvent` (plain `Copy` value).
        // `write_volatile` prevents dead-store elimination on clear/Drop without deriving
        // `Zeroize` on `KeyCode`.
        unsafe {
            std::ptr::write_volatile(slot, ZERO_KEY_EVENT);
        }
    }
    compiler_fence(Ordering::SeqCst);
}

/// Fixed-size keystroke buffer backed by non-moving `Box<[KeyEvent; 64]>` allocations
/// so `VirtualLock` can pin one stable region across the lifetime of the buffer.
pub struct WordBuffer {
    buf: Box<[KeyEvent; WORD_BUFFER_CAP]>,
    len: usize,
    last_buf: Box<[KeyEvent; WORD_BUFFER_CAP]>,
    last_len: usize,
    last_completed_single_space: bool,
    last_was_auto_replaced: bool,
    pub poisoned: bool,
    pub remainder_at_caret: bool,
    pub settled: bool,
    pub context_clean: bool,
}

impl WordBuffer {
    pub fn new() -> Self {
        Self {
            buf: Box::new([ZERO_KEY_EVENT; WORD_BUFFER_CAP]),
            len: 0,
            last_buf: Box::new([ZERO_KEY_EVENT; WORD_BUFFER_CAP]),
            last_len: 0,
            last_completed_single_space: false,
            last_was_auto_replaced: false,
            poisoned: false,
            remainder_at_caret: false,
            settled: false,
            context_clean: true,
        }
    }

    pub fn push(&mut self, ev: KeyEvent) -> bool {
        if self.poisoned {
            return false;
        }
        self.settled = false;
        if self.len >= WORD_BUFFER_CAP {
            self.poisoned = true;
            return false;
        }
        self.buf[self.len] = ev;
        self.len += 1;
        true
    }

    /// Removes one key event from the active word, or restores the last completed
    /// single-space word **only** when `!last_was_auto_replaced`.
    pub fn pop_backspace(&mut self) -> bool {
        if self.poisoned {
            return false;
        }
        if self.len > 0 {
            self.len -= 1;
            zeroize_key_slice(&mut self.buf[self.len..self.len + 1]);
            return true;
        }
        if self.last_completed_single_space && !self.last_was_auto_replaced && self.last_len > 0 {
            self.buf[..self.last_len].copy_from_slice(&self.last_buf[..self.last_len]);
            self.len = self.last_len;
            zeroize_key_slice(&mut self.last_buf[..self.last_len]);
            self.last_len = 0;
            self.last_completed_single_space = false;
            self.settled = false;
            return true;
        }
        false
    }

    /// Finalizes the active word on a boundary. Only a non-poisoned single-space word
    /// that was NOT auto-replaced is saved for backspace restoration or manual fallback.
    pub fn commit_word(&mut self, single_space: bool, auto_replaced: bool) {
        if single_space && !auto_replaced && !self.poisoned && self.len > 0 {
            if self.last_len > self.len {
                zeroize_key_slice(&mut self.last_buf[self.len..self.last_len]);
            }
            self.last_buf[..self.len].copy_from_slice(&self.buf[..self.len]);
            self.last_len = self.len;
            self.last_completed_single_space = true;
            self.last_was_auto_replaced = false;
        } else {
            zeroize_key_slice(&mut self.last_buf[..self.last_len]);
            self.last_len = 0;
            self.last_completed_single_space = false;
            self.last_was_auto_replaced = auto_replaced;
        }

        zeroize_key_slice(&mut self.buf[..self.len]);
        self.len = 0;
        self.poisoned = false;
        self.remainder_at_caret = false;
        self.settled = true;
        self.context_clean = true;
    }

    pub fn mark_last_auto_replaced(&mut self) {
        zeroize_key_slice(&mut self.last_buf[..self.last_len]);
        self.last_len = 0;
        self.last_completed_single_space = false;
        self.last_was_auto_replaced = true;
    }

    pub fn mark_poisoned(&mut self) {
        self.poisoned = true;
    }

    pub fn clear(&mut self) {
        zeroize_key_slice(&mut self.buf[..self.len]);
        self.len = 0;
        zeroize_key_slice(&mut self.last_buf[..self.last_len]);
        self.last_len = 0;
        self.last_completed_single_space = false;
        self.last_was_auto_replaced = false;
        self.poisoned = false;
        self.remainder_at_caret = false;
        self.settled = false;
        self.context_clean = true;
    }

    #[inline]
    pub fn as_raw_slices_mut(&mut self) -> (&mut [KeyEvent], &mut [KeyEvent]) {
        (&mut self.buf[..], &mut self.last_buf[..])
    }

    #[inline]
    pub fn events(&self) -> &[KeyEvent] {
        &self.buf[..self.len]
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns `(raw_word_in_source_lang, trailing_space)` for the active word (`trailing_space = false`)
    /// or last non-replaced single-space word (`trailing_space = true`) for empty-selection manual
    /// conversion fallback. Uses raw `decoded.fa` (not `decoded.fa_normalized`) on `Lang::Fa` so
    /// `DeleteSpan` matches screen characters exactly.
    pub fn last_word_text(
        &self,
        source_lang: Lang,
        fa_layout: PersianLayoutKind,
        cfg: &AppConfig,
    ) -> Option<(String, bool)> {
        if self.poisoned {
            return None;
        }
        let (slice, trailing_space) = if self.len > 0 {
            (&self.buf[..self.len], false)
        } else if self.last_len > 0 {
            (&self.last_buf[..self.last_len], true)
        } else {
            return None;
        };
        let decoded = decode_events(slice, fa_layout, cfg);
        let text = match source_lang {
            Lang::En => decoded.en.clone(),
            Lang::Fa => decoded.fa.clone(),
        };
        if text.is_empty() {
            None
        } else {
            Some((text, trailing_space))
        }
    }
}

impl Default for WordBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl Zeroize for WordBuffer {
    fn zeroize(&mut self) {
        zeroize_key_slice(&mut self.buf[..]);
        zeroize_key_slice(&mut self.last_buf[..]);
        self.len = 0;
        self.last_len = 0;
        self.last_completed_single_space = false;
        self.last_was_auto_replaced = false;
        self.poisoned = false;
        self.remainder_at_caret = false;
        self.settled = false;
        self.context_clean = true;
    }
}

impl Drop for WordBuffer {
    fn drop(&mut self) {
        self.zeroize();
    }
}
