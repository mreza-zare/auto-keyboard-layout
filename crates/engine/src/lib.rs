pub mod profile;
pub mod session;
pub mod sim;
pub mod tab_offer;
pub mod undo_stack;
pub mod word_buffer;

pub use profile::{AppKind, AppProfile};
pub use session::{
    EngineAction, Phase1Engine, CORRECTION_GRACE_MS, PENDING_LAYOUT_GRACE_MS,
    SHORTCUT_SWITCH_WINDOW_MS,
};
pub use sim::{app_profile_from_name, simulate_typing, SimResult};
pub use tab_offer::{TabOffer, TAB_OFFER_TTL_MS};
pub use undo_stack::{UndoEntry, UndoStack, MAX_UNDO_TAIL_BYTES, UNDO_STACK_CAP};
pub use word_buffer::{WordBuffer, WORD_BUFFER_CAP};

#[cfg(test)]
mod tests {
    use super::*;
    use core_types::{AppConfig, DeleteSpan, KeyCode, KeyEvent, Lang, PersianLayoutKind};
    use detect::{build_fst_from_tsv, Detector, Lexicon};
    use guards::{ExceptionStore, GuardContext};
    use std::fs;
    use zeroize::Zeroize;

    fn test_detector(tag: &str) -> Detector {
        let dir = std::env::temp_dir().join(format!("akl_engine_test_{tag}"));
        let _ = fs::create_dir_all(&dir);
        let en_tsv = dir.join("en.tsv");
        let fa_tsv = dir.join("fa.tsv");
        let en_fst = dir.join("en.fst");
        let fa_fst = dir.join("fa.fst");

        fs::write(
            &en_tsv,
            "hello\t6500\nof\t7090\nan\t6301\ndeadline\t3769\ntomorrow\t4100\n",
        )
        .unwrap();
        fs::write(
            &fa_tsv,
            "سلام\t6700\nخوب\t6400\nبه\t7232\nو\t7000\nاز\t6800\nآن\t6500\nپشت\t5200\nکی\t6145\nهست\t6212\n",
        )
        .unwrap();

        build_fst_from_tsv(&en_tsv, &en_fst).expect("build en fst");
        build_fst_from_tsv(&fa_tsv, &fa_fst).expect("build fa fst");
        let lex = Lexicon::load_from_paths(&en_fst, &fa_fst).expect("load fst");
        Detector::new(lex, AppConfig::default())
    }

    fn key_ascii(c: char, ts: u64) -> KeyEvent {
        let (code, shift) = layout::keymaps::ascii_to_physical(c);
        KeyEvent {
            code,
            shift,
            caps_lock: false,
            ctrl: false,
            alt: false,
            alt_gr: false,
            is_zwnj: false,
            timestamp_ms: ts,
        }
    }

    fn ctrl_key(c: char, ts: u64) -> KeyEvent {
        KeyEvent {
            code: KeyCode::Char(c),
            shift: false,
            caps_lock: false,
            ctrl: true,
            alt: false,
            alt_gr: false,
            is_zwnj: false,
            timestamp_ms: ts,
        }
    }

    fn feed_str(
        engine: &mut Phase1Engine,
        s: &str,
        source_lang: Lang,
        source_hkl: isize,
        fa_hkl: isize,
        fa_layout: PersianLayoutKind,
        app: &AppProfile,
        ctx: &GuardContext,
        det: &Detector,
        ex: &ExceptionStore,
        start_ms: u64,
    ) -> EngineAction {
        let mut last = EngineAction::PassThrough;
        for (i, ch) in s.chars().enumerate() {
            let ev = key_ascii(ch, start_ms + i as u64 * 10);
            last = engine.on_key_event(
                ev,
                source_lang,
                source_hkl,
                fa_hkl,
                fa_layout,
                app,
                ctx,
                det,
                ex,
                start_ms + i as u64 * 10,
            );
        }
        last
    }

    #[test]
    fn test_word_buffer_fixed_64_flags_and_no_restore_after_autofix() {
        let mut wb = WordBuffer::new();
        {
            let (raw_buf, raw_last) = wb.as_raw_slices_mut();
            assert_eq!(raw_buf.len(), WORD_BUFFER_CAP);
            assert_eq!(raw_last.len(), WORD_BUFFER_CAP);
        }
        assert!(!wb.poisoned);
        assert!(!wb.remainder_at_caret);
        assert!(!wb.settled);
        assert!(wb.context_clean);

        for i in 0..WORD_BUFFER_CAP {
            assert!(wb.push(key_ascii('a', i as u64)));
        }
        assert!(!wb.poisoned);
        assert!(!wb.push(key_ascii('b', 64)));
        assert!(wb.poisoned);
        assert!(!wb.pop_backspace());

        wb.clear();
        assert!(!wb.poisoned);
        assert!(wb.events().is_empty());

        // Active word returns trailing_space = false.
        for c in "sghl".chars() {
            assert!(wb.push(key_ascii(c, 0)));
        }
        assert_eq!(
            wb.last_word_text(Lang::En, PersianLayoutKind::Standard, &AppConfig::default()),
            Some(("sghl".to_owned(), false))
        );
        // Single-space completed word without auto-replace returns trailing_space = true and restores on backspace.
        wb.commit_word(true, false);
        assert!(wb.settled);
        assert!(wb.events().is_empty());
        assert_eq!(
            wb.last_word_text(Lang::En, PersianLayoutKind::Standard, &AppConfig::default()),
            Some(("sghl".to_owned(), true))
        );
        assert!(wb.pop_backspace());
        assert_eq!(wb.events().len(), 4);

        // Raw un-normalized Persian length is preserved on Lang::Fa (e.g. trailing ZWNJ "ب\u{200c}"
        // has 2 screen chars while `fa_normalized` strips trailing ZWNJ to 1 char).
        wb.clear();
        assert!(wb.push(key_ascii('f', 0)));
        assert!(wb.push(key_ascii('B', 1)));
        assert_eq!(
            wb.last_word_text(Lang::Fa, PersianLayoutKind::Standard, &AppConfig::default()),
            Some(("ب\u{200c}".to_owned(), false))
        );
        wb.commit_word(true, false);
        assert_eq!(
            wb.last_word_text(Lang::Fa, PersianLayoutKind::Standard, &AppConfig::default()),
            Some(("ب\u{200c}".to_owned(), true))
        );
        assert!(wb.pop_backspace());

        // Auto-replaced word must NOT restore on backspace.
        wb.commit_word(true, true);
        assert!(!wb.pop_backspace());
        assert!(wb.events().is_empty());
        assert!(wb
            .last_word_text(Lang::En, PersianLayoutKind::Standard, &AppConfig::default())
            .is_none());

        // Zeroize wipes both active and last-word backings cleanly.
        assert!(wb.push(key_ascii('x', 1)));
        wb.commit_word(true, false);
        assert!(wb.push(key_ascii('y', 2)));
        wb.zeroize();
        assert!(wb.events().is_empty());
        let (raw_buf, raw_last) = wb.as_raw_slices_mut();
        assert_eq!(raw_buf[0].code, KeyCode::Char('\0'));
        assert_eq!(raw_last[0].code, KeyCode::Char('\0'));
    }

    #[test]
    fn test_undo_stack_consecutive_lifo_with_original_hkl_and_clears_on_backspace_enter_ctrl_v() {
        let det = test_detector("undo_lifo");
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();
        let app = AppProfile::for_kind(AppKind::Standard);
        let mut engine = Phase1Engine::new();

        let en_hkl: isize = 0x0409_0409;
        let fa_hkl: isize = 0xF025_0429;

        // Word #1: "sghl " -> "سلام "
        let a1 = feed_str(
            &mut engine,
            "sghl ",
            Lang::En,
            en_hkl,
            fa_hkl,
            PersianLayoutKind::Standard,
            &app,
            &ctx,
            &det,
            &ex,
            100,
        );
        assert_eq!(
            a1,
            EngineAction::AutoReplace {
                span: DeleteSpan::of("sghl "),
                text: "سلام".to_owned(),
                target_lang: Lang::Fa,
                target_hkl: fa_hkl,
                trailing_space: true,
            }
        );

        // Word #2: "o,f " -> "خوب " (different original_hkl to prove per-entry restore!)
        let en_hkl_2: isize = 0x0809_0809;
        let a2 = feed_str(
            &mut engine,
            "o,f ",
            Lang::En,
            en_hkl_2,
            fa_hkl,
            PersianLayoutKind::Standard,
            &app,
            &ctx,
            &det,
            &ex,
            200,
        );
        assert_eq!(
            a2,
            EngineAction::AutoReplace {
                span: DeleteSpan::of("o,f "),
                text: "خوب".to_owned(),
                target_lang: Lang::Fa,
                target_hkl: fa_hkl,
                trailing_space: true,
            }
        );

        // Undo #1 reverts word #2 using en_hkl_2.
        assert_eq!(
            engine.on_undo_hotkey(),
            Some(EngineAction::UndoReplace {
                span: DeleteSpan::of("خوب "),
                text: "o,f".to_owned(),
                restore_lang: Lang::En,
                restore_hkl: en_hkl_2,
                trailing_space: true,
            })
        );
        // Undo #2 reverts word #1 including updated tail_since_entry ("o,f ") using en_hkl.
        assert_eq!(
            engine.on_undo_hotkey(),
            Some(EngineAction::UndoReplace {
                span: DeleteSpan::of("سلام o,f "),
                text: "sghl o,f".to_owned(),
                restore_lang: Lang::En,
                restore_hkl: en_hkl,
                trailing_space: true,
            })
        );
        assert_eq!(engine.on_undo_hotkey(), None);

        // Verify LIFO cap = 8.
        let mut stack = UndoStack::new();
        for i in 0..10u64 {
            stack.push(UndoEntry {
                original_text: format!("o{i}"),
                replaced_text: format!("r{i}"),
                original_lang: Lang::En,
                applied_lang: Lang::Fa,
                original_hkl: i as isize,
                fa_layout: PersianLayoutKind::Standard,
                trailing_space: true,
                tail_since_entry: String::new(),
                applied_at_ms: i,
            });
        }
        assert_eq!(stack.len(), UNDO_STACK_CAP);
        assert_eq!(stack.pop_undo().unwrap().original_hkl, 9);

        // Verify clears on plain Backspace, Enter, arrows, Home/End/PgUp/PgDn/Delete, Ctrl+V/Z/A/Backspace, focus.
        let clear_events = [
            KeyEvent { code: KeyCode::Backspace, ..key_ascii(' ', 0) },
            KeyEvent { code: KeyCode::Enter, ..key_ascii(' ', 0) },
            KeyEvent { code: KeyCode::ArrowLeft, ..key_ascii(' ', 0) },
            KeyEvent { code: KeyCode::Home, ..key_ascii(' ', 0) },
            KeyEvent { code: KeyCode::End, ..key_ascii(' ', 0) },
            KeyEvent { code: KeyCode::PageUp, ..key_ascii(' ', 0) },
            KeyEvent { code: KeyCode::PageDown, ..key_ascii(' ', 0) },
            KeyEvent { code: KeyCode::Delete, ..key_ascii(' ', 0) },
            ctrl_key('v', 0),
            ctrl_key('z', 0),
            ctrl_key('a', 0),
            KeyEvent { code: KeyCode::Backspace, ctrl: true, ..key_ascii(' ', 0) },
        ];
        for ev in clear_events {
            feed_str(
                &mut engine,
                "sghl ",
                Lang::En,
                en_hkl,
                fa_hkl,
                PersianLayoutKind::Standard,
                &app,
                &ctx,
                &det,
                &ex,
                500,
            );
            assert!(!engine.undo_stack().is_empty());
            engine.on_key_event(
                ev,
                Lang::En,
                en_hkl,
                fa_hkl,
                PersianLayoutKind::Standard,
                &app,
                &ctx,
                &det,
                &ex,
                560,
            );
            assert!(engine.undo_stack().is_empty(), "expected undo clear on {ev:?}");
        }

        feed_str(
            &mut engine,
            "sghl ",
            Lang::En,
            en_hkl,
            fa_hkl,
            PersianLayoutKind::Standard,
            &app,
            &ctx,
            &det,
            &ex,
            700,
        );
        engine.on_focus_or_click_or_selection();
        assert!(engine.undo_stack().is_empty());
    }

    #[test]
    fn test_tab_offer_3500ms_ttl_and_terminal_suppress() {
        let det = test_detector("tab_offer");
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();
        let std_app = AppProfile::for_kind(AppKind::Standard);
        let term_app = AppProfile::for_kind(AppKind::TerminalOrIde);
        let mut engine = Phase1Engine::new();

        // 2-letter word "fBi" -> "ب\u{200c}ه" triggers OfferTab (TTL 3500 ms).
        let action = feed_str(
            &mut engine,
            "fBi ",
            Lang::En,
            0x0409_0409,
            0x0005_0429,
            PersianLayoutKind::Standard,
            &std_app,
            &ctx,
            &det,
            &ex,
            1000,
        );
        match action {
            EngineAction::ShowTabPopup { offer } => {
                assert_eq!(offer.replacement, "ب\u{200c}ه");
                assert_eq!(offer.target_lang, Lang::Fa);
                assert_eq!(offer.span, DeleteSpan::of("fBi "));
                assert!(offer.trailing_space);
                assert_eq!(offer.ttl_ms, 3500);
            }
            other => panic!("expected ShowTabPopup, got {other:?}"),
        }

        // Accepting at created_at + 3500 ms expires and dismisses!
        assert_eq!(
            engine.on_tab_accept(1030 + 3500, &std_app),
            Some(EngineAction::DismissTabPopup)
        );
        assert_eq!(engine.on_tab_accept(1030 + 100, &std_app), None);

        // Fresh offer accepted within TTL produces AutoReplace and records UndoEntry.
        let _ = feed_str(
            &mut engine,
            "fBi ",
            Lang::En,
            0x0409_0409,
            0x0005_0429,
            PersianLayoutKind::Standard,
            &std_app,
            &ctx,
            &det,
            &ex,
            2000,
        );
        let accepted = engine.on_tab_accept(2500, &std_app);
        assert_eq!(
            accepted,
            Some(EngineAction::AutoReplace {
                span: DeleteSpan::of("fBi "),
                text: "ب\u{200c}ه".to_owned(),
                target_lang: Lang::Fa,
                target_hkl: 0x0005_0429,
                trailing_space: true,
            })
        );
        assert!(!engine.undo_stack().is_empty());

        // Terminal suppresses Tab popup entirely.
        let term_action = feed_str(
            &mut engine,
            "fBi ",
            Lang::En,
            0x0409_0409,
            0x0005_0429,
            PersianLayoutKind::Standard,
            &term_app,
            &ctx,
            &det,
            &ex,
            3000,
        );
        assert_eq!(term_action, EngineAction::PassThrough);
        assert!(engine.active_tab_offer().is_none());
    }

    #[test]
    fn test_manual_switch_700ms_grace_and_correction_grace_1000ms_file_dialog() {
        let det = test_detector("graces");
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();
        let std_app = AppProfile::for_kind(AppKind::Standard);
        let dlg_app = AppProfile {
            kind: AppKind::FileDialog,
            allow_auto_fix: true,
            ..AppProfile::for_kind(AppKind::FileDialog)
        };
        let mut engine = Phase1Engine::new();

        // Manual switch protects next word for 700 ms and clears undo/tab.
        let _ = feed_str(
            &mut engine,
            "sghl ",
            Lang::En,
            0x0409_0409,
            0x0005_0429,
            PersianLayoutKind::Standard,
            &std_app,
            &ctx,
            &det,
            &ex,
            100,
        );
        assert!(!engine.undo_stack().is_empty());
        engine.on_manual_switch(1000);
        assert!(engine.undo_stack().is_empty());
        assert_eq!(
            feed_str(
                &mut engine,
                "sghl ",
                Lang::En,
                0x0409_0409,
                0x0005_0429,
                PersianLayoutKind::Standard,
                &std_app,
                &ctx,
                &det,
                &ex,
                1200,
            ),
            EngineAction::PassThrough
        );
        // After 700 ms window expires, AutoFix resumes.
        assert!(matches!(
            feed_str(
                &mut engine,
                "sghl ",
                Lang::En,
                0x0409_0409,
                0x0005_0429,
                PersianLayoutKind::Standard,
                &std_app,
                &ctx,
                &det,
                &ex,
                1700,
            ),
            EngineAction::AutoReplace { .. }
        ));

        // FileDialog (#32770) enforces CORRECTION_GRACE_MS = 1000 after appearing.
        assert_eq!(
            feed_str(
                &mut engine,
                "sghl ",
                Lang::En,
                0x0409_0409,
                0x0005_0429,
                PersianLayoutKind::Standard,
                &dlg_app,
                &ctx,
                &det,
                &ex,
                5000,
            ),
            EngineAction::PassThrough
        );
        assert!(matches!(
            feed_str(
                &mut engine,
                "sghl ",
                Lang::En,
                0x0409_0409,
                0x0005_0429,
                PersianLayoutKind::Standard,
                &dlg_app,
                &ctx,
                &det,
                &ex,
                6000,
            ),
            EngineAction::AutoReplace { .. }
        ));

        // Pause toggle clears state and returns new paused flag.
        assert!(engine.on_toggle_pause());
        assert!(engine.undo_stack().is_empty());
        assert_eq!(
            feed_str(
                &mut engine,
                "sghl ",
                Lang::En,
                0x0409_0409,
                0x0005_0429,
                PersianLayoutKind::Standard,
                &std_app,
                &ctx,
                &det,
                &ex,
                7000,
            ),
            EngineAction::PassThrough
        );
        assert!(!engine.on_toggle_pause());
    }

    #[test]
    fn test_phase1_autofix_collision_2char_and_last_word_manual_fallback() {
        let det = test_detector("autofix_manual");
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();
        let app = AppProfile::for_kind(AppKind::Standard);
        let cfg = AppConfig::default();
        let mut engine = Phase1Engine::new();

        // Exact collision "of" stays PassThrough AND remains available via last_word_text.
        assert_eq!(
            feed_str(
                &mut engine,
                "of ",
                Lang::En,
                0x0409_0409,
                0x0005_0429,
                PersianLayoutKind::Standard,
                &app,
                &ctx,
                &det,
                &ex,
                100,
            ),
            EngineAction::PassThrough
        );
        assert_eq!(
            engine
                .word_buffer()
                .last_word_text(Lang::En, PersianLayoutKind::Standard, &cfg),
            Some(("of".to_owned(), true))
        );

        // Manual conversion EN -> FA and FA -> EN.
        assert_eq!(
            engine.convert_manual_text("sghl", Lang::En, PersianLayoutKind::Standard, &cfg),
            Some(("سلام".to_owned(), Lang::Fa))
        );
        assert_eq!(
            engine.convert_manual_text("سلام", Lang::Fa, PersianLayoutKind::Standard, &cfg),
            Some(("sghl".to_owned(), Lang::En))
        );
        assert_eq!(
            engine.convert_manual_text("پشت", Lang::Fa, PersianLayoutKind::Legacy, &cfg),
            Some(("\\aj".to_owned(), Lang::En))
        );
        assert_eq!(
            engine.convert_manual_text("   ", Lang::En, PersianLayoutKind::Standard, &cfg),
            None
        );
        assert_eq!(
            engine.convert_manual_text("سلام\r\nخوب", Lang::Fa, PersianLayoutKind::Standard, &cfg),
            Some(("sghl\r\no,f".to_owned(), Lang::En))
        );
        assert_eq!(
            engine.convert_manual_text(" سلام ", Lang::Fa, PersianLayoutKind::Standard, &cfg),
            Some((" sghl ".to_owned(), Lang::En))
        );
        assert_eq!(
            engine.convert_manual_text("sghl\r\no,f", Lang::En, PersianLayoutKind::Standard, &cfg),
            Some(("سلام\r\nخوب".to_owned(), Lang::Fa))
        );
        assert_eq!(
            engine.convert_manual_text("\tsghl ", Lang::En, PersianLayoutKind::Standard, &cfg),
            Some(("\tسلام ".to_owned(), Lang::Fa))
        );

        // 2-char non-collision "fBi" -> OfferTab (never silent AutoFix).
        assert!(matches!(
            feed_str(
                &mut engine,
                "fBi ",
                Lang::En,
                0x0409_0409,
                0x0005_0429,
                PersianLayoutKind::Standard,
                &app,
                &ctx,
                &det,
                &ex,
                200,
            ),
            EngineAction::ShowTabPopup { .. }
        ));
    }

    #[test]
    fn test_non_space_boundary_pipe_passes_through_and_clears_undo() {
        let det = test_detector("pipe_boundary");
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();
        let app = AppProfile::for_kind(AppKind::Standard);
        let cfg = AppConfig::default();
        let mut engine = Phase1Engine::new();

        // Typing "sghl|" must NEVER overwrite '|' with ' ' or auto-replace across '|'.
        assert_eq!(
            feed_str(
                &mut engine,
                "sghl|",
                Lang::En,
                0x0409_0409,
                0x0005_0429,
                PersianLayoutKind::Standard,
                &app,
                &ctx,
                &det,
                &ex,
                100,
            ),
            EngineAction::PassThrough
        );
        assert!(engine
            .word_buffer()
            .last_word_text(Lang::En, PersianLayoutKind::Standard, &cfg)
            .is_none());

        // Non-space boundary '|' after a live undo entry clears undo so tails cannot desync.
        assert!(matches!(
            feed_str(
                &mut engine,
                "sghl ",
                Lang::En,
                0x0409_0409,
                0x0005_0429,
                PersianLayoutKind::Standard,
                &app,
                &ctx,
                &det,
                &ex,
                200,
            ),
            EngineAction::AutoReplace { .. }
        ));
        assert!(!engine.undo_stack().is_empty());
        assert_eq!(
            feed_str(
                &mut engine,
                "o,f|",
                Lang::En,
                0x0409_0409,
                0x0005_0429,
                PersianLayoutKind::Standard,
                &app,
                &ctx,
                &det,
                &ex,
                300,
            ),
            EngineAction::PassThrough
        );
        assert!(engine.undo_stack().is_empty());
        assert_eq!(engine.on_undo_hotkey(), None);
    }

    #[test]
    fn test_undo_tail_fixed_256_cap_never_reallocates_and_evicts_overflow() {
        let mut stack = UndoStack::new();
        stack.push(UndoEntry {
            original_text: "sghl".to_owned(),
            replaced_text: "سلام".to_owned(),
            original_lang: Lang::En,
            applied_lang: Lang::Fa,
            original_hkl: 0x0409_0409,
            fa_layout: PersianLayoutKind::Standard,
            trailing_space: true,
            tail_since_entry: String::new(),
            applied_at_ms: 1,
        });

        let ptr_before = stack.peek().unwrap().tail_since_entry.as_ptr();
        assert_eq!(
            stack.peek().unwrap().tail_since_entry.capacity(),
            MAX_UNDO_TAIL_BYTES
        );

        let chunk_240 = "a".repeat(240);
        stack.append_tail(&chunk_240);
        assert_eq!(stack.peek().unwrap().tail_since_entry.as_ptr(), ptr_before);
        assert_eq!(stack.peek().unwrap().tail_since_entry.len(), 240);

        // Push a second newer entry; appending 17 bytes evicts the older entry (257 > 256)
        // while keeping the newer entry intact without reallocation.
        stack.push(UndoEntry {
            original_text: "o,f".to_owned(),
            replaced_text: "خوب".to_owned(),
            original_lang: Lang::En,
            applied_lang: Lang::Fa,
            original_hkl: 0x0409_0409,
            fa_layout: PersianLayoutKind::Standard,
            trailing_space: true,
            tail_since_entry: String::new(),
            applied_at_ms: 2,
        });
        let ptr_second = stack.peek().unwrap().tail_since_entry.as_ptr();
        stack.append_tail(&"b".repeat(17));
        assert_eq!(stack.len(), 1);
        assert_eq!(stack.peek().unwrap().original_text, "o,f");
        assert_eq!(stack.peek().unwrap().tail_since_entry.as_ptr(), ptr_second);
        assert_eq!(stack.peek().unwrap().tail_since_entry.len(), 17);

        // In-place rewrite (shrinking and growing) never reallocates the fixed buffer.
        assert!(stack.rewrite_tail_suffix("bbbbb", "xy"));
        assert_eq!(stack.peek().unwrap().tail_since_entry.as_ptr(), ptr_second);
        assert_eq!(stack.peek().unwrap().tail_since_entry.len(), 14);
        assert!(stack.rewrite_tail_suffix("xy", "سلام "));
        assert_eq!(stack.peek().unwrap().tail_since_entry.as_ptr(), ptr_second);

        // Pushing past 256 bytes evicts and zeroes the remaining entry.
        stack.append_tail(&"c".repeat(MAX_UNDO_TAIL_BYTES));
        assert!(stack.is_empty());
    }

    #[test]
    fn test_closing_punctuation_triggers_immediate_autofix_without_space() {
        let det = test_detector("closing_punct");
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();
        let app = AppProfile::for_kind(AppKind::Standard);
        let mut eng = Phase1Engine::new();

        for (i, c) in "isj".chars().enumerate() {
            assert_eq!(
                eng.on_key_event(
                    key_ascii(c, 100 + i as u64),
                    Lang::En,
                    0x0409_0409,
                    0x0429_0429,
                    PersianLayoutKind::Standard,
                    &app,
                    &ctx,
                    &det,
                    &ex,
                    100 + i as u64,
                ),
                EngineAction::PassThrough
            );
        }
        let act_q = eng.on_key_event(
            key_ascii('?', 110),
            Lang::En,
            0x0409_0409,
            0x0429_0429,
            PersianLayoutKind::Standard,
            &app,
            &ctx,
            &det,
            &ex,
            110,
        );
        assert_eq!(
            act_q,
            EngineAction::AutoReplace {
                span: DeleteSpan::of("isj?"),
                text: "هست؟".to_owned(),
                target_lang: Lang::Fa,
                target_hkl: 0x0429_0429,
                trailing_space: false,
            }
        );

        let undo = eng.on_undo_hotkey().expect("undo closing punct");
        assert_eq!(
            undo,
            EngineAction::UndoReplace {
                span: DeleteSpan::of("هست؟"),
                text: "isj?".to_owned(),
                restore_lang: Lang::En,
                restore_hkl: 0x0409_0409,
                trailing_space: false,
            }
        );

        // Typing «اثممخ» (Shift+L, h, e, l, l, o, Shift+K) on FA triggers immediate AutoReplace("«hello»") on '»'!
        for (i, c) in "Lhello".chars().enumerate() {
            assert_eq!(
                eng.on_key_event(
                    key_ascii(c, 200 + i as u64),
                    Lang::Fa,
                    0x0429_0429,
                    0x0429_0429,
                    PersianLayoutKind::Standard,
                    &app,
                    &ctx,
                    &det,
                    &ex,
                    200 + i as u64,
                ),
                EngineAction::PassThrough
            );
        }
        let act_guil = eng.on_key_event(
            key_ascii('K', 210),
            Lang::Fa,
            0x0429_0429,
            0x0429_0429,
            PersianLayoutKind::Standard,
            &app,
            &ctx,
            &det,
            &ex,
            210,
        );
        assert_eq!(
            act_guil,
            EngineAction::AutoReplace {
                span: DeleteSpan::of("«اثممخ»"),
                text: "«hello»".to_owned(),
                target_lang: Lang::En,
                target_hkl: 0,
                trailing_space: false,
            }
        );
    }

    #[test]
    fn test_auto_return_keeps_fa_layout_after_single_embedded_en_word_and_releases_on_second() {
        let det = test_detector("auto_return");
        let ex = ExceptionStore::new();
        let ctx = GuardContext::default();
        let app = AppProfile::for_kind(AppKind::Standard);
        let mut eng = Phase1Engine::new();
        let fa_hkl = 0x0429_0429;

        // 1. Valid Persian word "سلام " on FA establishes FA base sentence.
        for c in "sghl".chars() {
            eng.on_key_event(
                key_ascii(c, 100),
                Lang::Fa,
                fa_hkl,
                fa_hkl,
                PersianLayoutKind::Standard,
                &app,
                &ctx,
                &det,
                &ex,
                100,
            );
        }
        assert_eq!(
            eng.on_key_event(
                key_ascii(' ', 110),
                Lang::Fa,
                fa_hkl,
                fa_hkl,
                PersianLayoutKind::Standard,
                &app,
                &ctx,
                &det,
                &ex,
                110,
            ),
            EngineAction::PassThrough
        );

        // 2. Embedded English word "deadline " on FA -> Auto-Return keeps fa_hkl!
        for c in "deadline".chars() {
            eng.on_key_event(
                key_ascii(c, 200),
                Lang::Fa,
                fa_hkl,
                fa_hkl,
                PersianLayoutKind::Standard,
                &app,
                &ctx,
                &det,
                &ex,
                200,
            );
        }
        let act1 = eng.on_key_event(
            key_ascii(' ', 210),
            Lang::Fa,
            fa_hkl,
            fa_hkl,
            PersianLayoutKind::Standard,
            &app,
            &ctx,
            &det,
            &ex,
            210,
        );
        assert_eq!(
            act1,
            EngineAction::AutoReplace {
                span: DeleteSpan::of("یثشیمهدث "),
                text: "deadline".to_owned(),
                target_lang: Lang::En,
                target_hkl: fa_hkl,
                trailing_space: true,
            }
        );

        // 3. Second consecutive EN word "tomorrow " releases Auto-Return -> switches to EN (0)!
        for c in "tomorrow".chars() {
            eng.on_key_event(
                key_ascii(c, 300),
                Lang::Fa,
                fa_hkl,
                fa_hkl,
                PersianLayoutKind::Standard,
                &app,
                &ctx,
                &det,
                &ex,
                300,
            );
        }
        let act2 = eng.on_key_event(
            key_ascii(' ', 310),
            Lang::Fa,
            fa_hkl,
            fa_hkl,
            PersianLayoutKind::Standard,
            &app,
            &ctx,
            &det,
            &ex,
            310,
        );
        assert_eq!(
            act2,
            EngineAction::AutoReplace {
                span: DeleteSpan::of("فخپخققخص "),
                text: "tomorrow".to_owned(),
                target_lang: Lang::En,
                target_hkl: 0,
                trailing_space: true,
            }
        );
    }
}
