use core_types::{DeleteSpan, Lang, PersianLayoutKind};
use zeroize::{Zeroize, ZeroizeOnDrop};

pub const UNDO_STACK_CAP: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct UndoEntry {
    pub original_text: String,
    pub replaced_text: String,
    #[zeroize(skip)]
    pub original_lang: Lang,
    #[zeroize(skip)]
    pub applied_lang: Lang,
    pub original_hkl: isize,
    #[zeroize(skip)]
    pub fa_layout: PersianLayoutKind,
    pub trailing_space: bool,
    pub tail_since_entry: String,
    pub applied_at_ms: u64,
}

impl UndoEntry {
    fn full_replaced(&self) -> String {
        let mut s = String::with_capacity(
            self.replaced_text.len() + usize::from(self.trailing_space),
        );
        s.push_str(&self.replaced_text);
        if self.trailing_space {
            s.push(' ');
        }
        s
    }

    fn full_original(&self) -> String {
        let mut s = String::with_capacity(
            self.original_text.len() + usize::from(self.trailing_space),
        );
        s.push_str(&self.original_text);
        if self.trailing_space {
            s.push(' ');
        }
        s
    }

    /// Computes the full delete span (replaced word + optional space + tail typed since entry)
    /// and restoration text preserving `tail_since_entry`.
    pub fn delete_and_restore(&self) -> (DeleteSpan, String, bool) {
        let mut on_screen = self.full_replaced();
        on_screen.push_str(&self.tail_since_entry);
        let span = DeleteSpan::of(&on_screen);
        on_screen.zeroize();

        let mut restored = self.full_original();
        restored.push_str(&self.tail_since_entry);
        let trailing_space = restored.ends_with(' ');
        if trailing_space {
            restored.pop();
        }
        (span, restored, trailing_space)
    }
}

/// Bounded 8-entry strict LIFO undo stack tracking `tail_since_entry` on each live entry
/// so consecutive `Shift+Backspace` undos accurately revert word #2 then word #1.
pub struct UndoStack {
    entries: Vec<UndoEntry>,
}

impl UndoStack {
    pub fn new() -> Self {
        Self {
            entries: Vec::with_capacity(UNDO_STACK_CAP),
        }
    }

    pub fn push(&mut self, entry: UndoEntry) {
        if self.entries.len() == UNDO_STACK_CAP {
            self.entries.remove(0);
        }
        self.entries.push(entry);
    }

    pub fn append_tail(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        for entry in &mut self.entries {
            entry.tail_since_entry.push_str(text);
        }
    }

    /// Rewrites the trailing `old_suffix` of every live entry's `tail_since_entry` to `new_text`.
    /// Clears the stack and returns `false` if any entry is out of alignment.
    pub fn rewrite_tail_suffix(&mut self, old_suffix: &str, new_text: &str) -> bool {
        if self.entries.is_empty() {
            return true;
        }
        if !self
            .entries
            .iter()
            .all(|e| e.tail_since_entry.ends_with(old_suffix))
        {
            self.clear();
            return false;
        }
        for entry in &mut self.entries {
            replace_tail_suffix(&mut entry.tail_since_entry, old_suffix.len(), new_text);
        }
        true
    }

    /// Pops the newest undo entry and rewrites surviving entries' tails so the next
    /// `Shift+Backspace` deletes the reverted `original_text` instead of `replaced_text`.
    pub fn pop_undo(&mut self) -> Option<UndoEntry> {
        let entry = self.entries.pop()?;
        if !self.entries.is_empty() {
            let mut replaced_full = entry.full_replaced();
            let mut original_full = entry.full_original();
            if self
                .entries
                .iter()
                .all(|e| e.tail_since_entry.ends_with(&replaced_full))
            {
                for older in &mut self.entries {
                    replace_tail_suffix(
                        &mut older.tail_since_entry,
                        replaced_full.len(),
                        &original_full,
                    );
                }
            } else {
                self.clear();
            }
            replaced_full.zeroize();
            original_full.zeroize();
        }
        Some(entry)
    }

    pub fn clear(&mut self) {
        for entry in &mut self.entries {
            entry.zeroize();
        }
        self.entries.clear();
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[inline]
    pub fn peek(&self) -> Option<&UndoEntry> {
        self.entries.last()
    }
}

impl Default for UndoStack {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for UndoStack {
    fn drop(&mut self) {
        self.clear();
    }
}

fn replace_tail_suffix(tail: &mut String, old_len: usize, new_text: &str) {
    let keep_len = tail.len() - old_len;
    let mut updated = String::with_capacity(keep_len + new_text.len());
    updated.push_str(&tail[..keep_len]);
    updated.push_str(new_text);
    tail.zeroize();
    *tail = updated;
}
