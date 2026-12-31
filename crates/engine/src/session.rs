use core_types::{
    ActionTier, AppConfig, DecisionReason, DecodedPair, DeleteSpan, KeyCode, KeyEvent, Lang,
    PersianLayoutKind,
};
use detect::Detector;
use guards::{ExceptionStore, GuardContext};
use layout::{convert_fa_str_to_en, decode_events, decode_physical_ascii, is_word_boundary_key};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::profile::{AppKind, AppProfile};
use crate::tab_offer::TabOffer;
use crate::undo_stack::{UndoEntry, UndoStack, MAX_UNDO_TAIL_BYTES};
use crate::word_buffer::WordBuffer;

pub const SHORTCUT_SWITCH_WINDOW_MS: u64 = 700;
pub const PENDING_LAYOUT_GRACE_MS: u64 = 500;
pub const CORRECTION_GRACE_MS: u64 = 1000;
pub const AUTO_RETURN_TIMEOUT_MS: u64 = 15_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineAction {
    PassThrough,
    AutoReplace {
        span: DeleteSpan,
        text: String,
        target_lang: Lang,
        target_hkl: isize,
        trailing_space: bool,
    },
    ShowTabPopup {
        offer: TabOffer,
    },
    DismissTabPopup,
    UndoReplace {
        span: DeleteSpan,
        text: String,
        restore_lang: Lang,
        restore_hkl: isize,
        trailing_space: bool,
    },
    ClearState,
}

#[derive(Zeroize, ZeroizeOnDrop)]
struct PendingTabMeta {
    original_text: String,
    #[zeroize(skip)]
    original_lang: Lang,
    original_hkl: isize,
    #[zeroize(skip)]
    fa_layout: PersianLayoutKind,
    emitted_text: String,
}

/// Deterministic, OS-independent Phase 1 state machine.
/// All timestamps (`now_ms`) are supplied by the caller; zero wall-clock or Win32 deps.
pub struct Phase1Engine {
    cfg: AppConfig,
    word_buffer: WordBuffer,
    undo_stack: UndoStack,
    tab_offer: Option<TabOffer>,
    pending_tab_meta: Option<PendingTabMeta>,
    current_word_emitted: String,
    current_word_manual_protected: bool,
    manual_switch_until_ms: u64,
    correction_grace_until_ms: u64,
    last_app_kind: Option<AppKind>,
    base_fa_sentence: bool,
    last_fa_activity_ms: u64,
    consecutive_en_words: u8,
    paused: bool,
}

impl Phase1Engine {
    pub fn new() -> Self {
        Self::with_config(AppConfig::default())
    }

    pub fn with_config(cfg: AppConfig) -> Self {
        Self {
            cfg,
            word_buffer: WordBuffer::new(),
            undo_stack: UndoStack::new(),
            tab_offer: None,
            pending_tab_meta: None,
            current_word_emitted: String::with_capacity(MAX_UNDO_TAIL_BYTES),
            current_word_manual_protected: false,
            manual_switch_until_ms: 0,
            correction_grace_until_ms: 0,
            last_app_kind: None,
            base_fa_sentence: false,
            last_fa_activity_ms: 0,
            consecutive_en_words: 0,
            paused: false,
        }
    }

    #[inline]
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    #[inline]
    pub fn word_buffer(&self) -> &WordBuffer {
        &self.word_buffer
    }

    #[inline]
    pub fn word_buffer_mut(&mut self) -> &mut WordBuffer {
        &mut self.word_buffer
    }

    #[inline]
    pub fn undo_stack(&self) -> &UndoStack {
        &self.undo_stack
    }

    #[inline]
    pub fn active_tab_offer(&self) -> Option<&TabOffer> {
        self.tab_offer.as_ref()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_key_event(
        &mut self,
        ev: KeyEvent,
        source_lang: Lang,
        source_hkl: isize,
        fa_hkl: isize,
        fa_layout: PersianLayoutKind,
        app: &AppProfile,
        ctx: &GuardContext,
        detector: &Detector,
        exceptions: &ExceptionStore,
        now_ms: u64,
    ) -> EngineAction {
        self.on_key_event_with_decoded(
            ev,
            None,
            source_lang,
            source_hkl,
            fa_hkl,
            fa_layout,
            app,
            ctx,
            detector,
            exceptions,
            now_ms,
        )
    }

    /// Same as [`Self::on_key_event`], but reuses an optional caller-decoded `DecodedPair` for
    /// the current word buffer on `Space` boundaries (eliminating redundant `decode_events` work
    /// when `SeedTracker` already decoded the word).
    #[allow(clippy::too_many_arguments)]
    pub fn on_key_event_with_decoded(
        &mut self,
        ev: KeyEvent,
        predecoded_word: Option<&DecodedPair>,
        source_lang: Lang,
        source_hkl: isize,
        fa_hkl: isize,
        fa_layout: PersianLayoutKind,
        app: &AppProfile,
        ctx: &GuardContext,
        detector: &Detector,
        exceptions: &ExceptionStore,
        now_ms: u64,
    ) -> EngineAction {
        if self.paused {
            return EngineAction::PassThrough;
        }

        if app.kind == AppKind::FileDialog && self.last_app_kind != Some(AppKind::FileDialog) {
            self.correction_grace_until_ms = now_ms.saturating_add(CORRECTION_GRACE_MS);
        }
        self.last_app_kind = Some(app.kind);

        if app.kind == AppKind::Excluded {
            self.clear_all_state();
            return EngineAction::ClearState;
        }

        let mut dismissed_tab = self.expire_tab_offer_if_needed(now_ms);
        let in_manual_switch = now_ms < self.manual_switch_until_ms;
        let in_correction_grace =
            app.kind == AppKind::FileDialog && now_ms < self.correction_grace_until_ms;

        // Preserve Legacy Persian ZWNJ chord (`Ctrl+Shift+2`) as a non-boundary key.
        let is_legacy_zwnj = fa_layout == PersianLayoutKind::Legacy
            && source_lang == Lang::Fa
            && ev.ctrl
            && ev.shift
            && !ev.alt
            && matches!(ev.code, KeyCode::Char('2'));

        if (ev.ctrl || ev.alt) && !ev.alt_gr && !is_legacy_zwnj && !ev.is_zwnj {
            self.clear_all_state();
            return EngineAction::ClearState;
        }

        match ev.code {
            KeyCode::Backspace => {
                dismissed_tab |= self.dismiss_tab_offer();
                self.undo_stack.clear();
                self.current_word_emitted.zeroize();
                self.current_word_manual_protected = false;
                self.word_buffer.pop_backspace();
                return if dismissed_tab {
                    EngineAction::DismissTabPopup
                } else {
                    EngineAction::PassThrough
                };
            }
            KeyCode::Enter
            | KeyCode::Esc
            | KeyCode::Delete
            | KeyCode::ArrowLeft
            | KeyCode::ArrowRight
            | KeyCode::ArrowUp
            | KeyCode::ArrowDown
            | KeyCode::Home
            | KeyCode::End
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::Tab => {
                self.clear_all_state();
                return EngineAction::ClearState;
            }
            _ => {}
        }

        if is_word_boundary_key(&ev, source_lang, fa_layout) {
            dismissed_tab |= self.dismiss_tab_offer();
            if !matches!(ev.code, KeyCode::Space) {
                // Non-Space boundaries (e.g. Shift+\ '|') pass through untouched and clear
                // undo so the unrecorded boundary char can never desync undo tails.
                self.undo_stack.clear();
                self.word_buffer.commit_word(false, false);
                self.current_word_emitted.zeroize();
                self.current_word_manual_protected = false;
                return if dismissed_tab {
                    EngineAction::DismissTabPopup
                } else {
                    EngineAction::PassThrough
                };
            }
            if !self.undo_stack.is_empty() {
                self.record_undo_tail(" ");
            }

            if self.word_buffer.is_empty()
                || self.word_buffer.poisoned
                || self.word_buffer.remainder_at_caret
            {
                self.word_buffer.commit_word(false, false);
                self.current_word_emitted.zeroize();
                self.current_word_manual_protected = false;
                return if dismissed_tab {
                    EngineAction::DismissTabPopup
                } else {
                    EngineAction::PassThrough
                };
            }

            if in_correction_grace {
                self.word_buffer.commit_word(true, false);
                self.current_word_emitted.zeroize();
                self.current_word_manual_protected = false;
                return if dismissed_tab {
                    EngineAction::DismissTabPopup
                } else {
                    EngineAction::PassThrough
                };
            }

            let mut effective_ctx = *ctx;
            if in_manual_switch || self.current_word_manual_protected {
                effective_ctx.manual_switch_protected = true;
            }

            let owned_decoded;
            let decoded: &DecodedPair = match predecoded_word {
                Some(d) => d,
                None => {
                    owned_decoded = decode_events(self.word_buffer.events(), fa_layout, &self.cfg);
                    &owned_decoded
                }
            };
            let decision = detector.detect_events_with_decoded(
                self.word_buffer.events(),
                decoded,
                source_lang,
                fa_layout,
                &effective_ctx,
                exceptions,
            );
            match (decision.tier, decision.target, decision.replacement) {
                (ActionTier::AutoFix, Some(target_lang), Some(replacement))
                    if app.allow_auto_fix =>
                {
                    let original_text = match source_lang {
                        Lang::En => decoded.en.clone(),
                        Lang::Fa => decoded.fa.clone(),
                    };
                    let mut orig_full = original_text.clone();
                    orig_full.push(' ');
                    let mut repl_full = replacement.clone();
                    repl_full.push(' ');
                    let span = DeleteSpan::of(&orig_full);
                    let target_hkl =
                        self.resolve_autofix_hkl(target_lang, fa_hkl, now_ms);
                    self.undo_stack
                        .rewrite_tail_suffix(&self.current_word_emitted, &repl_full);
                    self.undo_stack.push(UndoEntry {
                        original_text,
                        replaced_text: replacement.clone(),
                        original_lang: source_lang,
                        applied_lang: target_lang,
                        original_hkl: source_hkl,
                        fa_layout,
                        trailing_space: true,
                        tail_since_entry: String::new(),
                        applied_at_ms: now_ms,
                    });
                    orig_full.zeroize();
                    repl_full.zeroize();
                    self.word_buffer.commit_word(true, true);
                    self.current_word_emitted.zeroize();
                    self.current_word_manual_protected = false;
                    EngineAction::AutoReplace {
                        span,
                        text: replacement,
                        target_lang,
                        target_hkl,
                        trailing_space: true,
                    }
                }
                (ActionTier::OfferTab, Some(target_lang), Some(replacement))
                    if app.allow_tab_popup =>
                {
                    let original_text = match source_lang {
                        Lang::En => decoded.en.clone(),
                        Lang::Fa => decoded.fa.clone(),
                    };
                    let mut orig_full = original_text.clone();
                    orig_full.push(' ');
                    let span = DeleteSpan::of(&orig_full);
                    orig_full.zeroize();
                    let target_hkl = match target_lang {
                        Lang::Fa => fa_hkl,
                        Lang::En => 0,
                    };
                    let offer =
                        TabOffer::new(replacement, target_lang, span, true, target_hkl, now_ms);
                    let emitted_text = if self.undo_stack.is_empty() {
                        String::new()
                    } else {
                        let s = self.current_word_emitted.clone();
                        self.current_word_emitted.zeroize();
                        s
                    };
                    self.tab_offer = Some(offer.clone());
                    self.pending_tab_meta = Some(PendingTabMeta {
                        original_text,
                        original_lang: source_lang,
                        original_hkl: source_hkl,
                        fa_layout,
                        emitted_text,
                    });
                    self.word_buffer.commit_word(true, false);
                    self.current_word_manual_protected = false;
                    EngineAction::ShowTabPopup { offer }
                }
                _ => {
                    if decision.reason == DecisionReason::AlreadyValidSource {
                        self.observe_valid_source_word(source_lang, now_ms);
                    }
                    self.word_buffer.commit_word(true, false);
                    self.current_word_emitted.zeroize();
                    self.current_word_manual_protected = false;
                    if dismissed_tab {
                        EngineAction::DismissTabPopup
                    } else {
                        EngineAction::PassThrough
                    }
                }
            }
        } else {
            // Typing a new character dismisses any pending TabOffer.
            dismissed_tab |= self.dismiss_tab_offer();
            if in_manual_switch {
                self.current_word_manual_protected = true;
            }
            if self.word_buffer.push(ev) {
                if !self.undo_stack.is_empty() {
                    self.append_key_to_undo_tail(ev, source_lang, fa_layout);
                }

                // Immediate AutoFix on unambiguous closing punctuation (`?`/`؟`, `!`, `)`,
                // or closing `»` matching a leading `«`) so sentence-final or wrapped words
                // like `isj?` -> `هست؟` and `«اثممخ»` -> `«hello»` convert without needing Space.
                if app.allow_auto_fix
                    && !in_correction_grace
                    && !self.word_buffer.poisoned
                    && !self.word_buffer.remainder_at_caret
                    && is_immediate_closing_punct(
                        ev,
                        source_lang,
                        fa_layout,
                        self.word_buffer.events(),
                    )
                {
                    let mut effective_ctx = *ctx;
                    if in_manual_switch || self.current_word_manual_protected {
                        effective_ctx.manual_switch_protected = true;
                    }
                    let decoded = decode_events(self.word_buffer.events(), fa_layout, &self.cfg);
                    let decision = detector.detect_events_with_decoded(
                        self.word_buffer.events(),
                        &decoded,
                        source_lang,
                        fa_layout,
                        &effective_ctx,
                        exceptions,
                    );
                    if let (ActionTier::AutoFix, Some(target_lang), Some(replacement)) =
                        (decision.tier, decision.target, decision.replacement)
                    {
                        let original_text = match source_lang {
                            Lang::En => decoded.en.clone(),
                            Lang::Fa => decoded.fa.clone(),
                        };
                        drop(decoded);
                        let span = DeleteSpan::of(&original_text);
                        let target_hkl = self.resolve_autofix_hkl(target_lang, fa_hkl, now_ms);
                        self.undo_stack
                            .rewrite_tail_suffix(&self.current_word_emitted, &replacement);
                        self.undo_stack.push(UndoEntry {
                            original_text,
                            replaced_text: replacement.clone(),
                            original_lang: source_lang,
                            applied_lang: target_lang,
                            original_hkl: source_hkl,
                            fa_layout,
                            trailing_space: false,
                            tail_since_entry: String::new(),
                            applied_at_ms: now_ms,
                        });
                        self.word_buffer.commit_word(false, true);
                        self.current_word_emitted.zeroize();
                        self.current_word_manual_protected = false;
                        return EngineAction::AutoReplace {
                            span,
                            text: replacement,
                            target_lang,
                            target_hkl,
                            trailing_space: false,
                        };
                    }
                }
            } else {
                // Overflow poisoned the buffer; undo tail alignment can no longer be trusted.
                self.undo_stack.clear();
                self.current_word_emitted.zeroize();
            }
            if dismissed_tab {
                EngineAction::DismissTabPopup
            } else {
                EngineAction::PassThrough
            }
        }
    }

    pub fn on_manual_switch(&mut self, now_ms: u64) {
        self.manual_switch_until_ms = now_ms.saturating_add(SHORTCUT_SWITCH_WINDOW_MS);
        self.clear_all_state();
    }

    pub fn on_focus_or_click_or_selection(&mut self) {
        self.clear_all_state();
        self.last_app_kind = None;
    }

    pub fn on_tab_accept(&mut self, now_ms: u64, app: &AppProfile) -> Option<EngineAction> {
        let offer = self.tab_offer.take()?;
        let meta = self.pending_tab_meta.take();
        if !app.allow_tab_popup || offer.is_expired(now_ms) {
            return Some(EngineAction::DismissTabPopup);
        }
        let replacement = offer.replacement.clone();
        let span = offer.span;
        let target_lang = offer.target_lang;
        let target_hkl = offer.target_hkl;
        let trailing_space = offer.trailing_space;

        if let Some(meta) = meta {
            let mut repl_full = replacement.clone();
            if trailing_space {
                repl_full.push(' ');
            }
            self.undo_stack
                .rewrite_tail_suffix(&meta.emitted_text, &repl_full);
            repl_full.zeroize();
            self.undo_stack.push(UndoEntry {
                original_text: meta.original_text.clone(),
                replaced_text: replacement.clone(),
                original_lang: meta.original_lang,
                applied_lang: target_lang,
                original_hkl: meta.original_hkl,
                fa_layout: meta.fa_layout,
                trailing_space,
                tail_since_entry: String::new(),
                applied_at_ms: now_ms,
            });
        }
        self.word_buffer.mark_last_auto_replaced();
        Some(EngineAction::AutoReplace {
            span,
            text: replacement,
            target_lang,
            target_hkl,
            trailing_space,
        })
    }

    pub fn on_undo_hotkey(&mut self) -> Option<EngineAction> {
        self.dismiss_tab_offer();
        let entry = self.undo_stack.pop_undo()?;
        let (span, text, trailing_space) = entry.delete_and_restore();
        self.word_buffer.clear();
        self.current_word_emitted.zeroize();
        self.current_word_manual_protected = false;
        self.reset_auto_return();
        Some(EngineAction::UndoReplace {
            span,
            text,
            restore_lang: entry.original_lang,
            restore_hkl: entry.original_hkl,
            trailing_space,
        })
    }

    pub fn convert_manual_text(
        &self,
        selected: &str,
        active_lang: Lang,
        fa_layout: PersianLayoutKind,
        cfg: &AppConfig,
    ) -> Option<(String, Lang)> {
        if selected.trim().is_empty() {
            return None;
        }
        let (target_lang, out) = match active_lang {
            Lang::En => {
                let mut out = String::with_capacity(selected.len() * 2);
                let mut seg_start: Option<usize> = None;
                for (idx, ch) in selected.char_indices() {
                    if matches!(ch, ' ' | '\t' | '\r' | '\n') {
                        if let Some(start) = seg_start.take() {
                            let decoded = decode_physical_ascii(&selected[start..idx], fa_layout, cfg);
                            out.push_str(&decoded.fa_normalized);
                        }
                        out.push(ch);
                    } else if seg_start.is_none() {
                        seg_start = Some(idx);
                    }
                }
                if let Some(start) = seg_start {
                    let decoded = decode_physical_ascii(&selected[start..], fa_layout, cfg);
                    out.push_str(&decoded.fa_normalized);
                }
                (Lang::Fa, out)
            }
            Lang::Fa => (Lang::En, convert_fa_str_to_en(selected, fa_layout, cfg)),
        };
        if out.trim().is_empty() {
            None
        } else {
            Some((out, target_lang))
        }
    }

    pub fn on_toggle_pause(&mut self) -> bool {
        self.paused = !self.paused;
        if self.paused {
            self.clear_all_state();
        }
        self.paused
    }

    fn clear_all_state(&mut self) {
        self.word_buffer.clear();
        self.undo_stack.clear();
        self.dismiss_tab_offer();
        self.current_word_emitted.zeroize();
        self.current_word_manual_protected = false;
        self.reset_auto_return();
    }

    #[inline]
    fn reset_auto_return(&mut self) {
        self.base_fa_sentence = false;
        self.last_fa_activity_ms = 0;
        self.consecutive_en_words = 0;
    }

    fn observe_valid_source_word(&mut self, source_lang: Lang, now_ms: u64) {
        match source_lang {
            Lang::Fa => {
                self.base_fa_sentence = true;
                self.last_fa_activity_ms = now_ms;
                self.consecutive_en_words = 0;
            }
            Lang::En => {
                if self.base_fa_sentence {
                    self.consecutive_en_words = self.consecutive_en_words.saturating_add(1);
                    if self.consecutive_en_words >= 2 {
                        self.reset_auto_return();
                    }
                }
            }
        }
    }

    /// Computes the target OS `HKL` after an `AutoFix`:
    /// - `EN -> FA`: always switches to `fa_hkl` and marks an active Persian base sentence.
    /// - `FA -> EN`: if inside an active Persian base sentence (within 15 s), keeps `fa_hkl`
    ///   for a single embedded English word (Auto-Return), and switches to EN (`0`) once two
    ///   consecutive English words are typed.
    fn resolve_autofix_hkl(&mut self, target_lang: Lang, fa_hkl: isize, now_ms: u64) -> isize {
        match target_lang {
            Lang::Fa => {
                self.base_fa_sentence = true;
                self.last_fa_activity_ms = now_ms;
                self.consecutive_en_words = 0;
                fa_hkl
            }
            Lang::En => {
                let fa_recent = self.base_fa_sentence
                    && fa_hkl != 0
                    && now_ms.saturating_sub(self.last_fa_activity_ms) <= AUTO_RETURN_TIMEOUT_MS;
                if fa_recent {
                    self.consecutive_en_words = self.consecutive_en_words.saturating_add(1);
                    if self.consecutive_en_words == 1 {
                        return fa_hkl;
                    }
                }
                self.reset_auto_return();
                0
            }
        }
    }

    fn append_key_to_undo_tail(
        &mut self,
        ev: KeyEvent,
        source_lang: Lang,
        fa_layout: PersianLayoutKind,
    ) {
        if !(ev.ctrl || ev.alt) && !ev.is_zwnj {
            match (source_lang, ev.code) {
                (Lang::En, KeyCode::Char(base)) => {
                    let en_shift = if base.is_ascii_lowercase() {
                        ev.shift ^ ev.caps_lock
                    } else {
                        ev.shift
                    };
                    let ch = layout::keymaps::lookup_en_char(base, en_shift);
                    let mut utf8 = [0u8; 4];
                    self.record_undo_tail(ch.encode_utf8(&mut utf8));
                    return;
                }
                (Lang::En, KeyCode::Oem102) => {
                    self.record_undo_tail(if ev.shift { "|" } else { "\\" });
                    return;
                }
                (Lang::En, KeyCode::Space) => {
                    self.record_undo_tail(" ");
                    return;
                }
                (Lang::Fa, KeyCode::Char(base)) => {
                    if !self.cfg.convert_digits && base.is_ascii_digit() && !ev.shift {
                        let mut utf8 = [0u8; 4];
                        self.record_undo_tail(base.encode_utf8(&mut utf8));
                        return;
                    }
                    if let Some(mapped) = layout::keymaps::lookup_fa_str(base, ev.shift, fa_layout) {
                        self.record_undo_tail(mapped);
                        return;
                    }
                    let mut utf8 = [0u8; 4];
                    self.record_undo_tail(base.encode_utf8(&mut utf8));
                    return;
                }
                (Lang::Fa, KeyCode::Oem102) => {
                    let mapped = layout::keymaps::lookup_fa_str('\\', ev.shift, fa_layout)
                        .unwrap_or(if ev.shift { "|" } else { "\\" });
                    self.record_undo_tail(mapped);
                    return;
                }
                (Lang::Fa, KeyCode::Space) => {
                    let text = if fa_layout == PersianLayoutKind::Standard && ev.shift {
                        "\u{200c}"
                    } else {
                        " "
                    };
                    self.record_undo_tail(text);
                    return;
                }
                _ => {}
            }
        }
        let single = decode_events(&[ev], fa_layout, &self.cfg);
        let text = match source_lang {
            Lang::En => single.en.as_str(),
            Lang::Fa => single.fa.as_str(),
        };
        self.record_undo_tail(text);
    }

    fn record_undo_tail(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.undo_stack.append_tail(text);
        if self.undo_stack.is_empty() {
            self.current_word_emitted.zeroize();
            return;
        }
        let next_len = self.current_word_emitted.len().saturating_add(text.len());
        if next_len > MAX_UNDO_TAIL_BYTES || next_len > self.current_word_emitted.capacity() {
            self.undo_stack.clear();
            self.current_word_emitted.zeroize();
            return;
        }
        self.current_word_emitted.push_str(text);
    }

    fn dismiss_tab_offer(&mut self) -> bool {
        let had_offer = self.tab_offer.take().is_some();
        self.pending_tab_meta = None;
        had_offer
    }

    fn expire_tab_offer_if_needed(&mut self, now_ms: u64) -> bool {
        if self
            .tab_offer
            .as_ref()
            .is_some_and(|offer| offer.is_expired(now_ms))
        {
            self.dismiss_tab_offer();
            return true;
        }
        false
    }
}

impl Default for Phase1Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Phase1Engine {
    fn drop(&mut self) {
        self.current_word_emitted.zeroize();
    }
}

/// Returns `true` when `ev` is an unambiguous closing sentence/wrapper punctuation key
/// that should trigger an immediate `AutoFix` check without waiting for `Space`:
/// - `EN`: `?`, `!`, `)`, or closing `"` matching a leading `"`
/// - `FA`: `؟`, `!`, `)` (`Shift+9`), closing `Shift+0` matching leading `Shift+9` (EN-style
///   `(...)` typed while stuck on `FA`), closing `"` matching leading `"`, or closing `»` ONLY
///   when the buffered token starts with opening `«` (so words like `Kubernetes` / `OK` starting
///   with `Shift+K` never trigger prematurely).
#[inline]
fn is_immediate_closing_punct(
    ev: KeyEvent,
    source_lang: Lang,
    fa_layout: PersianLayoutKind,
    events: &[KeyEvent],
) -> bool {
    if events.len() < 2 || ev.ctrl || ev.alt || ev.alt_gr || ev.is_zwnj {
        return false;
    }
    let first = events[0];
    if matches!((ev.code, ev.shift), (KeyCode::Char('\''), true))
        && matches!((first.code, first.shift), (KeyCode::Char('\''), true))
        && events.len() >= 3
    {
        return true;
    }
    match source_lang {
        Lang::En => matches!(
            (ev.code, ev.shift),
            (KeyCode::Char('/'), true) | (KeyCode::Char('1'), true) | (KeyCode::Char('0'), true)
        ),
        Lang::Fa => {
            if matches!(
                (ev.code, ev.shift),
                (KeyCode::Char('/'), true)
                    | (KeyCode::Char('1'), true)
                    | (KeyCode::Char('9'), true)
            ) {
                return true;
            }
            if matches!((ev.code, ev.shift), (KeyCode::Char('0'), true))
                && matches!((first.code, first.shift), (KeyCode::Char('9'), true))
                && events.len() >= 3
            {
                return true;
            }
            let is_close_guil = match fa_layout {
                PersianLayoutKind::Standard => matches!((ev.code, ev.shift), (KeyCode::Char('k'), true)),
                PersianLayoutKind::Legacy => matches!((ev.code, ev.shift), (KeyCode::Char('l'), true)),
            };
            if is_close_guil {
                let starts_with_open_guil = match fa_layout {
                    PersianLayoutKind::Standard => {
                        matches!((first.code, first.shift), (KeyCode::Char('l'), true))
                    }
                    PersianLayoutKind::Legacy => {
                        matches!((first.code, first.shift), (KeyCode::Char('k'), true))
                    }
                };
                return starts_with_open_guil && events.len() >= 3;
            }
            false
        }
    }
}
