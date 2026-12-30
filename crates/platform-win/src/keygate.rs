use crate::inject::{ModifierState, OWN_KEY_TAG, REPLAYED_KEY_TAG};
use crate::RawHookEvent;
use core_types::HotkeyConfig;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};

pub const ALTGR_FAKE_LCTRL_SCAN: u32 = 541;
pub const FOREIGN_BURST_COUNT: u8 = 2;
pub const FOREIGN_BURST_WINDOW_MS: u64 = 15;
pub const HOLD_REPLAY_MAX_MS: u64 = 120;

const FOREIGN_SUPPRESS_MS: u64 = 500;
const LLKHF_LOWER_IL_INJECTED: u32 = 0x02;
const LLKHF_INJECTED: u32 = 0x10;
const LLKHF_ALTDOWN: u32 = 0x20;
const FOREIGN_INJECT_MASK: u32 = LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED;

const VK_CANCEL: u32 = 0x03;
const VK_BACK: u32 = 0x08;
const VK_TAB: u32 = 0x09;
const VK_PAUSE: u32 = 0x13;
const VK_CAPITAL: u32 = 0x14;
const VK_SPACE: u32 = 0x20;
const VK_P: u32 = 0x50;
const VK_LWIN: u32 = 0x5B;
const VK_RWIN: u32 = 0x5C;
const VK_LSHIFT: u32 = 0xA0;
const VK_RSHIFT: u32 = 0xA1;
const VK_LCONTROL: u32 = 0xA2;
const VK_RCONTROL: u32 = 0xA3;
const VK_LMENU: u32 = 0xA4;
const VK_RMENU: u32 = 0xA5;
const VK_PACKET: u32 = 0xE7;

const HK_UNDO_SHIFT_BS: u8 = 1 << 0;
const HK_MANUAL_CSS: u8 = 1 << 1;
const HK_MANUAL_PAUSE: u8 = 1 << 2;
const HK_PAUSE_CAP: u8 = 1 << 3;

const BURST_COUNT_MASK: u64 = 0xFFFF;
const BURST_START_SHIFT: u32 = 16;

#[inline]
fn encode_hotkeys(cfg: HotkeyConfig) -> u8 {
    let mut bits = 0u8;
    if cfg.undo_shift_backspace {
        bits |= HK_UNDO_SHIFT_BS;
    }
    if cfg.manual_ctrl_shift_space {
        bits |= HK_MANUAL_CSS;
    }
    if cfg.manual_pause {
        bits |= HK_MANUAL_PAUSE;
    }
    if cfg.pause_ctrl_alt_p {
        bits |= HK_PAUSE_CAP;
    }
    bits
}

#[inline]
fn is_gamepad_or_reserved_vk(vk: u32) -> bool {
    vk == 0x07 || (0x88..=0x8F).contains(&vk) || (0xC3..=0xDA).contains(&vk)
}

#[inline]
fn is_modifier_vk(vk: u32) -> bool {
    matches!(
        vk,
        VK_LSHIFT | VK_RSHIFT | VK_LCONTROL | VK_RCONTROL | VK_LMENU | VK_RMENU | VK_LWIN | VK_RWIN
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyKind {
    Undo,
    ManualConvert,
    TogglePause,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateDecision {
    PassThrough,
    IgnoreOwn,
    HoldForReplay,
    ForwardAndEnqueue(RawHookEvent),
    ConsumeTabAccept,
    ConsumeHotkey(HotkeyKind),
    ManualSwitchDetected,
}

/// Lock-free hot-path keyboard event gate designed for `WH_KEYBOARD_LL` (`≤ 6.5 µs` avg and p99).
///
/// Zero heap allocations, zero `Mutex`, zero Win32 UI/COM calls. Uses atomic modifier tracking,
/// `CAS`-to-`0` `Tab` acceptance, packed linearizable `foreignBurst` suppression, and a `120 ms`
/// fail-open guard on `is_injecting`.
pub struct KeyGate {
    hotkeys: AtomicU8,
    lctrl: AtomicBool,
    rctrl: AtomicBool,
    lshift: AtomicBool,
    rshift: AtomicBool,
    lalt: AtomicBool,
    ralt: AtomicBool,
    lwin: AtomicBool,
    rwin: AtomicBool,
    alt_gr: AtomicBool,
    caps_lock: AtomicBool,
    caps_down: AtomicBool,
    tab_offer_expires_ms: AtomicU64,
    consumed_tab_down: AtomicBool,
    app_allows_tab_popup: AtomicBool,
    is_injecting: AtomicBool,
    inject_started_ms: AtomicU64,
    typed_seq: AtomicU64,
    pending_self_switch_until_ms: AtomicU64,
    foreign_suppress_until_ms: AtomicU64,
    foreign_burst_packed: AtomicU64,
}

impl KeyGate {
    pub fn new(hotkeys: HotkeyConfig) -> Self {
        Self {
            hotkeys: AtomicU8::new(encode_hotkeys(hotkeys)),
            lctrl: AtomicBool::new(false),
            rctrl: AtomicBool::new(false),
            lshift: AtomicBool::new(false),
            rshift: AtomicBool::new(false),
            lalt: AtomicBool::new(false),
            ralt: AtomicBool::new(false),
            lwin: AtomicBool::new(false),
            rwin: AtomicBool::new(false),
            alt_gr: AtomicBool::new(false),
            caps_lock: AtomicBool::new(false),
            caps_down: AtomicBool::new(false),
            tab_offer_expires_ms: AtomicU64::new(0),
            consumed_tab_down: AtomicBool::new(false),
            app_allows_tab_popup: AtomicBool::new(false),
            is_injecting: AtomicBool::new(false),
            inject_started_ms: AtomicU64::new(0),
            typed_seq: AtomicU64::new(0),
            pending_self_switch_until_ms: AtomicU64::new(0),
            foreign_suppress_until_ms: AtomicU64::new(0),
            foreign_burst_packed: AtomicU64::new(0),
        }
    }

    #[inline]
    pub fn set_hotkeys(&self, hotkeys: HotkeyConfig) {
        self.hotkeys.store(encode_hotkeys(hotkeys), Ordering::Release);
    }

    #[inline]
    pub fn set_tab_offer(&self, expires_ms: u64) {
        self.tab_offer_expires_ms.store(expires_ms, Ordering::Release);
    }

    #[inline]
    pub fn clear_tab_offer(&self) {
        self.tab_offer_expires_ms.store(0, Ordering::Release);
    }

    #[inline]
    pub fn set_app_allows_tab_popup(&self, allow: bool) {
        self.app_allows_tab_popup.store(allow, Ordering::Release);
    }

    #[inline]
    pub fn set_caps_lock(&self, on: bool) {
        self.caps_lock.store(on, Ordering::Release);
    }

    /// Marks injection active and records `now_ms` for the `120 ms` fail-open timeout.
    #[inline]
    pub fn begin_inject(&self, now_ms: u64) {
        self.inject_started_ms.store(now_ms, Ordering::Release);
        self.is_injecting.store(true, Ordering::Release);
    }

    /// Clears both `inject_started_ms` and `is_injecting` cleanly (e.g., on early-abort error
    /// paths before `inject_replacement` completes).
    #[inline]
    pub fn end_inject(&self) {
        self.inject_started_ms.store(0, Ordering::Release);
        self.is_injecting.store(false, Ordering::Release);
    }

    /// Shared injection flag for `inject::inject_replacement`. Callers should invoke
    /// `begin_inject(now_ms)` immediately prior to injection so `inject_started_ms` is refreshed
    /// for the `120 ms` fail-open guard.
    #[inline]
    pub fn is_injecting(&self) -> &AtomicBool {
        &self.is_injecting
    }

    #[inline]
    pub fn typed_seq(&self) -> &AtomicU64 {
        &self.typed_seq
    }

    #[inline]
    pub fn current_typed_seq(&self) -> u64 {
        self.typed_seq.load(Ordering::Acquire)
    }

    #[inline]
    pub fn pending_self_switch_until_ms(&self) -> &AtomicU64 {
        &self.pending_self_switch_until_ms
    }

    #[inline]
    pub fn mark_pending_self_switch(&self, until_ms: u64) {
        self.pending_self_switch_until_ms
            .fetch_max(until_ms, Ordering::AcqRel);
    }

    #[inline]
    pub fn held_modifiers(&self) -> ModifierState {
        ModifierState {
            lctrl: self.lctrl.load(Ordering::Acquire),
            rctrl: self.rctrl.load(Ordering::Acquire),
            lshift: self.lshift.load(Ordering::Acquire),
            rshift: self.rshift.load(Ordering::Acquire),
            lalt: self.lalt.load(Ordering::Acquire),
            ralt: self.ralt.load(Ordering::Acquire),
            lwin: self.lwin.load(Ordering::Acquire),
            rwin: self.rwin.load(Ordering::Acquire),
        }
    }

    #[inline]
    pub fn snapshot_raw_event(
        &self,
        vk: u32,
        scan: u32,
        flags: u32,
        is_key_down: bool,
        timestamp_ms: u64,
    ) -> RawHookEvent {
        let ctrl = self.lctrl.load(Ordering::Acquire) || self.rctrl.load(Ordering::Acquire);
        let shift = self.lshift.load(Ordering::Acquire) || self.rshift.load(Ordering::Acquire);
        let alt_gr = self.alt_gr.load(Ordering::Acquire);
        let alt = self.lalt.load(Ordering::Acquire)
            || self.ralt.load(Ordering::Acquire)
            || ((flags & LLKHF_ALTDOWN) != 0 && !alt_gr);
        let win = self.lwin.load(Ordering::Acquire) || self.rwin.load(Ordering::Acquire);
        let caps_lock = self.caps_lock.load(Ordering::Acquire);
        RawHookEvent {
            vk,
            scan,
            flags,
            is_key_down,
            shift,
            caps_lock,
            ctrl,
            alt,
            win,
            alt_gr,
            timestamp_ms,
            typed_seq: self.current_typed_seq(),
        }
    }

    #[inline]
    fn record_foreign_key_down(&self, now_ms: u64) {
        let mut cur = self.foreign_burst_packed.load(Ordering::Acquire);
        loop {
            let prev_start = cur >> BURST_START_SHIFT;
            let prev_count = (cur & BURST_COUNT_MASK) as u8;
            let (next_start, next_count) = if prev_count > 0
                && now_ms.saturating_sub(prev_start) <= FOREIGN_BURST_WINDOW_MS
            {
                (prev_start, prev_count.saturating_add(1))
            } else {
                (now_ms, 1)
            };
            let next = (next_start << BURST_START_SHIFT) | (next_count as u64);
            match self.foreign_burst_packed.compare_exchange_weak(
                cur,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    if next_count >= FOREIGN_BURST_COUNT {
                        let until = now_ms.saturating_add(FOREIGN_SUPPRESS_MS);
                        self.foreign_suppress_until_ms
                            .fetch_max(until, Ordering::AcqRel);
                    }
                    return;
                }
                Err(actual) => cur = actual,
            }
        }
    }

    /// Evaluates one raw low-level keyboard event without blocking or allocating.
    ///
    /// Both `WM_KEYDOWN`/`WM_SYSKEYDOWN` pass `is_key_down = true`; both `WM_KEYUP`/`WM_SYSKEYUP`
    /// pass `is_key_down = false`.
    pub fn evaluate(
        &self,
        vk: u32,
        scan: u32,
        flags: u32,
        extra_info: usize,
        is_key_down: bool,
        now_ms: u64,
    ) -> GateDecision {
        // 1a. Own synthetic keystrokes (deletes, Unicode replacement, modifier release) bypass
        //     `is_injecting` and foreign suppression and are ignored.
        if extra_info == OWN_KEY_TAG {
            return GateDecision::IgnoreOwn;
        }

        // 1b. Replayed held keys also bypass `is_injecting` and foreign suppression and NEVER
        //     swallow (`LRESULT(1)`), update modifier tracking so replayed chords (e.g. Shift+A)
        //     stay accurate, and enqueue non-modifier key-downs (with bumped `typed_seq`) so
        //     `WordBuffer` and `UndoStack::tail_since_entry` stay synchronized.
        if extra_info == REPLAYED_KEY_TAG {
            if vk == VK_PACKET || is_gamepad_or_reserved_vk(vk) {
                return GateDecision::IgnoreOwn;
            }
            if scan == ALTGR_FAKE_LCTRL_SCAN {
                self.alt_gr.store(is_key_down, Ordering::Release);
                return GateDecision::IgnoreOwn;
            }
            let is_mod = is_modifier_vk(vk);
            match vk {
                VK_LCONTROL => {
                    self.lctrl.store(is_key_down, Ordering::Release);
                }
                VK_RCONTROL => {
                    self.rctrl.store(is_key_down, Ordering::Release);
                }
                VK_LSHIFT => {
                    self.lshift.store(is_key_down, Ordering::Release);
                }
                VK_RSHIFT => {
                    self.rshift.store(is_key_down, Ordering::Release);
                }
                VK_LMENU => {
                    self.lalt.store(is_key_down, Ordering::Release);
                }
                VK_RMENU => {
                    self.ralt.store(is_key_down, Ordering::Release);
                    if !is_key_down {
                        self.alt_gr.store(false, Ordering::Release);
                    }
                }
                VK_LWIN => {
                    self.lwin.store(is_key_down, Ordering::Release);
                }
                VK_RWIN => {
                    self.rwin.store(is_key_down, Ordering::Release);
                }
                _ => {}
            }
            if !is_key_down || is_mod {
                return GateDecision::IgnoreOwn;
            }
            let seq = if vk != VK_CAPITAL {
                self.typed_seq.fetch_add(1, Ordering::AcqRel).wrapping_add(1)
            } else {
                self.typed_seq.load(Ordering::Acquire)
            };
            let ctrl = self.lctrl.load(Ordering::Acquire) || self.rctrl.load(Ordering::Acquire);
            let shift = self.lshift.load(Ordering::Acquire) || self.rshift.load(Ordering::Acquire);
            let alt_gr = self.alt_gr.load(Ordering::Acquire);
            let alt_raw = self.lalt.load(Ordering::Acquire)
                || self.ralt.load(Ordering::Acquire)
                || (flags & LLKHF_ALTDOWN) != 0;
            let alt_eff = alt_raw && !alt_gr;
            let win = self.lwin.load(Ordering::Acquire) || self.rwin.load(Ordering::Acquire);
            return GateDecision::ForwardAndEnqueue(RawHookEvent {
                vk,
                scan,
                flags,
                is_key_down,
                shift,
                caps_lock: self.caps_lock.load(Ordering::Acquire),
                ctrl,
                alt: alt_eff,
                win,
                alt_gr,
                timestamp_ms: now_ms,
                typed_seq: seq,
            });
        }

        // 2. Ignore synthetic Unicode packets and gamepad/reserved virtual keys.
        if vk == VK_PACKET || is_gamepad_or_reserved_vk(vk) {
            return GateDecision::PassThrough;
        }

        // 3. Ignore AltGr's fake LCtrl (scan 541 / 0x21D) so it never latches `lctrl` or triggers
        //    `Ctrl+Alt+P` / `Ctrl+Shift`. Track `alt_gr` so `AltGr+P` stays cleanly excluded.
        if scan == ALTGR_FAKE_LCTRL_SCAN {
            self.alt_gr.store(is_key_down, Ordering::Release);
            return GateDecision::PassThrough;
        }

        // 4. External synthetic keystrokes: count bursts of key-downs within 15 ms and suppress
        //    for 500 ms. Always pass foreign events straight through.
        if (flags & FOREIGN_INJECT_MASK) != 0 {
            if is_key_down {
                self.record_foreign_key_down(now_ms);
            }
            return GateDecision::PassThrough;
        }

        // 5. Update modifier and CapsLock state on every real event (even during suppression or
        //    injection hold) so modifier tracking never drifts.
        let mut mod_was_down = false;
        let is_mod = is_modifier_vk(vk);
        match vk {
            VK_LCONTROL => mod_was_down = self.lctrl.swap(is_key_down, Ordering::AcqRel),
            VK_RCONTROL => mod_was_down = self.rctrl.swap(is_key_down, Ordering::AcqRel),
            VK_LSHIFT => mod_was_down = self.lshift.swap(is_key_down, Ordering::AcqRel),
            VK_RSHIFT => mod_was_down = self.rshift.swap(is_key_down, Ordering::AcqRel),
            VK_LMENU => mod_was_down = self.lalt.swap(is_key_down, Ordering::AcqRel),
            VK_RMENU => {
                mod_was_down = self.ralt.swap(is_key_down, Ordering::AcqRel);
                if !is_key_down {
                    self.alt_gr.store(false, Ordering::Release);
                }
            }
            VK_LWIN => mod_was_down = self.lwin.swap(is_key_down, Ordering::AcqRel),
            VK_RWIN => mod_was_down = self.rwin.swap(is_key_down, Ordering::AcqRel),
            VK_CAPITAL => {
                let was_down = self.caps_down.swap(is_key_down, Ordering::AcqRel);
                if is_key_down && !was_down {
                    let prev = self.caps_lock.load(Ordering::Acquire);
                    self.caps_lock.store(!prev, Ordering::Release);
                }
            }
            _ => {}
        }

        let ctrl = self.lctrl.load(Ordering::Acquire) || self.rctrl.load(Ordering::Acquire);
        let shift = self.lshift.load(Ordering::Acquire) || self.rshift.load(Ordering::Acquire);
        let alt_gr = self.alt_gr.load(Ordering::Acquire);
        let alt_raw = self.lalt.load(Ordering::Acquire)
            || self.ralt.load(Ordering::Acquire)
            || (flags & LLKHF_ALTDOWN) != 0;
        let alt_eff = alt_raw && !alt_gr;
        let win = self.lwin.load(Ordering::Acquire) || self.rwin.load(Ordering::Acquire);

        // 5b. Consume the matching key-up for an already-accepted Tab press before foreign-burst
        //     suppression or `is_injecting` hold so an injection started right after Tab down
        //     never holds/replays an orphaned Tab key-up or leaves `consumed_tab_down` latched.
        if vk == VK_TAB && !is_key_down && self.consumed_tab_down.swap(false, Ordering::AcqRel) {
            return GateDecision::ConsumeTabAccept;
        }

        // 6. Foreign burst suppression window.
        if now_ms < self.foreign_suppress_until_ms.load(Ordering::Acquire) {
            return GateDecision::PassThrough;
        }

        // 7. Bump `typed_seq` on real non-modifier, non-CapsLock key-downs so stale queued
        //    injections abort before deleting anything, and capture the exact `seq` for this event.
        let seq = if is_key_down && !is_mod && vk != VK_CAPITAL {
            self.typed_seq.fetch_add(1, Ordering::AcqRel).wrapping_add(1)
        } else {
            self.typed_seq.load(Ordering::Acquire)
        };

        // 8. Hold-and-replay during active injection with a 120 ms fail-open timeout.
        if self.is_injecting.load(Ordering::Acquire) {
            let started = self.inject_started_ms.load(Ordering::Acquire);
            if started != 0 && now_ms.saturating_sub(started) > HOLD_REPLAY_MAX_MS {
                // CAS `inject_started_ms` before clearing `is_injecting` so a concurrent
                // `begin_inject(new_now)` cannot be clobbered by a stale timeout clear.
                match self.inject_started_ms.compare_exchange(
                    started,
                    0,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                ) {
                    Ok(_) => self.is_injecting.store(false, Ordering::Release),
                    Err(actual) if actual != 0 => return GateDecision::HoldForReplay,
                    Err(_) => {}
                }
            } else {
                return GateDecision::HoldForReplay;
            }
        }

        // 9. Tab acceptance: single-winner CAS to 0, never consume
        //    Alt+Tab / Ctrl+Tab / Shift+Tab / Win+Tab.
        if vk == VK_TAB {
            if !is_key_down {
                return GateDecision::PassThrough;
            }
            if ctrl || alt_raw || shift || win {
                return GateDecision::PassThrough;
            }
            if self.app_allows_tab_popup.load(Ordering::Acquire) {
                let expires = self.tab_offer_expires_ms.load(Ordering::Acquire);
                if expires != 0 {
                    if now_ms <= expires {
                        if self
                            .tab_offer_expires_ms
                            .compare_exchange(expires, 0, Ordering::AcqRel, Ordering::Acquire)
                            .is_ok()
                        {
                            self.consumed_tab_down.store(true, Ordering::Release);
                            return GateDecision::ConsumeTabAccept;
                        }
                    } else {
                        let _ = self.tab_offer_expires_ms.compare_exchange(
                            expires,
                            0,
                            Ordering::AcqRel,
                            Ordering::Acquire,
                        );
                    }
                }
            }
        }

        // 10. Hotkeys (key-down only so key-up never double-fires toggle actions).
        if is_key_down {
            let hk = self.hotkeys.load(Ordering::Acquire);
            if (hk & HK_UNDO_SHIFT_BS) != 0
                && vk == VK_BACK
                && shift
                && !ctrl
                && !alt_eff
                && !win
                && !alt_gr
            {
                return GateDecision::ConsumeHotkey(HotkeyKind::Undo);
            }
            if (hk & HK_MANUAL_CSS) != 0
                && vk == VK_SPACE
                && ctrl
                && shift
                && !alt_eff
                && !win
                && !alt_gr
            {
                return GateDecision::ConsumeHotkey(HotkeyKind::ManualConvert);
            }
            if (hk & HK_MANUAL_PAUSE) != 0
                && !alt_eff
                && !win
                && (vk == VK_PAUSE || (vk == VK_CANCEL && ctrl))
            {
                return GateDecision::ConsumeHotkey(HotkeyKind::ManualConvert);
            }
            if (hk & HK_PAUSE_CAP) != 0
                && vk == VK_P
                && ctrl
                && alt_eff
                && !alt_gr
                && !shift
                && !win
            {
                return GateDecision::ConsumeHotkey(HotkeyKind::TogglePause);
            }

            // 11. Manual OS layout switch detection (Alt+Shift / Ctrl+Shift / Win+Space),
            //     suppressed while `now_ms < pending_self_switch_until_ms`.
            let is_manual_mod_chord = is_mod
                && !mod_was_down
                && !win
                && !alt_gr
                && ((matches!(vk, VK_LSHIFT | VK_RSHIFT) && !ctrl && alt_eff)
                    || (matches!(vk, VK_LMENU | VK_RMENU) && !ctrl && shift)
                    || (matches!(vk, VK_LSHIFT | VK_RSHIFT) && ctrl && !alt_eff)
                    || (matches!(vk, VK_LCONTROL | VK_RCONTROL) && shift && !alt_eff));
            let is_win_space = vk == VK_SPACE && win && !ctrl && !alt_raw && !shift;
            if is_manual_mod_chord || is_win_space {
                return if now_ms < self.pending_self_switch_until_ms.load(Ordering::Acquire) {
                    GateDecision::PassThrough
                } else {
                    GateDecision::ManualSwitchDetected
                };
            }
        }

        // 12. Pure modifier transitions and non-Tab key-ups pass through without queue churn.
        if !is_key_down || is_mod {
            return GateDecision::PassThrough;
        }

        GateDecision::ForwardAndEnqueue(RawHookEvent {
            vk,
            scan,
            flags,
            is_key_down,
            shift,
            caps_lock: self.caps_lock.load(Ordering::Acquire),
            ctrl,
            alt: alt_eff,
            win,
            alt_gr,
            timestamp_ms: now_ms,
            typed_seq: seq,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const LLKHF_EXTENDED: u32 = 0x01;
    const LLKHF_UP: u32 = 0x80;
    const VK_A: u32 = 0x41;

    #[test]
    fn test_keygate_filters_own_replayed_vk_packet_scan541_gamepad_and_foreign_burst_500ms() {
        let gate = KeyGate::new(HotkeyConfig::default());
        gate.begin_inject(100);

        // Own tag MUST bypass `is_injecting` and return IgnoreOwn.
        assert_eq!(
            gate.evaluate(VK_A, 0x1E, LLKHF_INJECTED, OWN_KEY_TAG, true, 101),
            GateDecision::IgnoreOwn
        );
        // Replayed tag MUST bypass `is_injecting` and enqueue on key-down (IgnoreOwn on key-up).
        assert!(matches!(
            gate.evaluate(VK_A, 0x1E, LLKHF_INJECTED, REPLAYED_KEY_TAG, true, 102),
            GateDecision::ForwardAndEnqueue(_)
        ));
        assert_eq!(
            gate.evaluate(VK_A, 0x1E, LLKHF_INJECTED | LLKHF_UP, REPLAYED_KEY_TAG, false, 103),
            GateDecision::IgnoreOwn
        );

        let gate = KeyGate::new(HotkeyConfig::default());

        // VK_PACKET (0xE7)
        assert_eq!(
            gate.evaluate(VK_PACKET, 0, 0, 0, true, 100),
            GateDecision::PassThrough
        );

        // Fake AltGr LCtrl (scan == 541)
        assert_eq!(
            gate.evaluate(VK_LCONTROL, ALTGR_FAKE_LCTRL_SCAN, 0, 0, true, 105),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_LCONTROL, ALTGR_FAKE_LCTRL_SCAN, LLKHF_UP, 0, false, 110),
            GateDecision::PassThrough
        );

        // Gamepad / reserved VKs (0x07, 0x88..=0x8F, 0xC3..=0xDA)
        for vk in [0x07u32, 0x88, 0x8F, 0xC3, 0xDA] {
            assert_eq!(
                gate.evaluate(vk, 0, 0, 0, true, 120),
                GateDecision::PassThrough,
                "expected PassThrough for gamepad/reserved VK {vk:#x}"
            );
        }

        // Single foreign injected event (keydown + keyup) does NOT trigger 500ms suppression.
        assert_eq!(
            gate.evaluate(VK_A, 0x1E, LLKHF_INJECTED, 0, true, 200),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_A, 0x1E, LLKHF_INJECTED | LLKHF_UP, 0, false, 202),
            GateDecision::PassThrough
        );
        assert!(matches!(
            gate.evaluate(VK_A, 0x1E, 0, 0, true, 220),
            GateDecision::ForwardAndEnqueue(_)
        ));

        // Two foreign injected key-downs within <= 15 ms (incl. LLKHF_LOWER_IL_INJECTED) suppress 500 ms.
        assert_eq!(
            gate.evaluate(VK_A, 0x1E, LLKHF_INJECTED, 0, true, 300),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_A, 0x1E, LLKHF_LOWER_IL_INJECTED, 0, true, 315),
            GateDecision::PassThrough
        );
        // Suppressed during [315, 815)
        assert_eq!(
            gate.evaluate(VK_A, 0x1E, 0, 0, true, 500),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_A, 0x1E, 0, 0, true, 814),
            GateDecision::PassThrough
        );
        // Resumes at 815
        assert!(matches!(
            gate.evaluate(VK_A, 0x1E, 0, 0, true, 815),
            GateDecision::ForwardAndEnqueue(_)
        ));
    }

    #[test]
    fn test_keygate_holds_keys_during_injection_and_fails_open_after_120ms() {
        let gate = KeyGate::new(HotkeyConfig::default());
        gate.begin_inject(1000);

        // Within <= 120 ms, real keys are held for replay.
        assert_eq!(
            gate.evaluate(VK_A, 0x1E, 0, 0, true, 1000),
            GateDecision::HoldForReplay
        );
        assert_eq!(
            gate.evaluate(VK_A, 0x1E, 0, 0, true, 1120),
            GateDecision::HoldForReplay
        );
        // Own keys pass straight through as IgnoreOwn; replayed key-downs enqueue even while injecting.
        assert_eq!(
            gate.evaluate(VK_A, 0x1E, LLKHF_INJECTED, OWN_KEY_TAG, true, 1050),
            GateDecision::IgnoreOwn
        );
        assert!(matches!(
            gate.evaluate(VK_A, 0x1E, LLKHF_INJECTED, REPLAYED_KEY_TAG, true, 1055),
            GateDecision::ForwardAndEnqueue(_)
        ));
        assert_eq!(
            gate.evaluate(VK_A, 0x1E, LLKHF_INJECTED | LLKHF_UP, REPLAYED_KEY_TAG, false, 1056),
            GateDecision::IgnoreOwn
        );

        // After 120 ms, KeyGate fails open and forwards normally without wedging.
        assert!(matches!(
            gate.evaluate(VK_A, 0x1E, 0, 0, true, 1121),
            GateDecision::ForwardAndEnqueue(_)
        ));
        assert!(matches!(
            gate.evaluate(VK_A, 0x1E, 0, 0, true, 1130),
            GateDecision::ForwardAndEnqueue(_)
        ));

        // After timeout clear, a fresh `begin_inject(new_now)` holds again cleanly.
        assert!(!gate.is_injecting().load(Ordering::Acquire));
        assert_eq!(gate.inject_started_ms.load(Ordering::Acquire), 0);
        gate.begin_inject(2000);
        assert_eq!(
            gate.evaluate(VK_A, 0x1E, 0, 0, true, 2050),
            GateDecision::HoldForReplay
        );
        // `end_inject()` clears both atomics cleanly for early-error paths.
        gate.end_inject();
        assert!(!gate.is_injecting().load(Ordering::Acquire));
        assert_eq!(gate.inject_started_ms.load(Ordering::Acquire), 0);
        assert!(matches!(
            gate.evaluate(VK_A, 0x1E, 0, 0, true, 2060),
            GateDecision::ForwardAndEnqueue(_)
        ));

        // `started == 0` while `is_injecting == true` never triggers a bogus timeout clear.
        gate.is_injecting().store(true, Ordering::Release);
        assert_eq!(
            gate.evaluate(VK_A, 0x1E, 0, 0, true, 5000),
            GateDecision::HoldForReplay
        );
        assert!(gate.is_injecting().load(Ordering::Acquire));
        gate.end_inject();
    }

    #[test]
    fn test_keygate_consumed_tab_keyup_swallowed_during_inject_and_does_not_stick() {
        let gate = KeyGate::new(HotkeyConfig::default());
        gate.set_app_allows_tab_popup(true);
        gate.set_tab_offer(2000);

        // User presses Tab down to accept suggestion.
        assert_eq!(
            gate.evaluate(VK_TAB, 0x0F, 0, 0, true, 1000),
            GateDecision::ConsumeTabAccept
        );
        // Worker immediately enters injection (e.g., Win11 Notepad 40ms gap) before Tab key-up arrives.
        gate.begin_inject(1005);
        // Matching Tab key-up MUST be consumed (not HoldForReplay!) and clear `consumed_tab_down`.
        assert_eq!(
            gate.evaluate(VK_TAB, 0x0F, LLKHF_UP, 0, false, 1020),
            GateDecision::ConsumeTabAccept
        );
        // Other keys during injection are still held as expected.
        assert_eq!(
            gate.evaluate(VK_A, 0x1E, 0, 0, true, 1025),
            GateDecision::HoldForReplay
        );
        gate.end_inject();

        // Next unrelated Tab key-down and key-up MUST pass normally (no sticky `consumed_tab_down`).
        assert!(matches!(
            gate.evaluate(VK_TAB, 0x0F, 0, 0, true, 1100),
            GateDecision::ForwardAndEnqueue(_)
        ));
        assert_eq!(
            gate.evaluate(VK_TAB, 0x0F, LLKHF_UP, 0, false, 1110),
            GateDecision::PassThrough
        );
    }

    #[test]
    fn test_keygate_tab_cas_no_double_consume_and_bypasses_alt_ctrl_shift_tab() {
        let gate = KeyGate::new(HotkeyConfig::default());
        gate.set_app_allows_tab_popup(true);
        gate.set_tab_offer(2000);

        // Alt+Tab (including WM_SYSKEYDOWN with LLKHF_ALTDOWN) must bypass.
        assert_eq!(
            gate.evaluate(VK_LMENU, 0x38, LLKHF_ALTDOWN, 0, true, 1000),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_TAB, 0x0F, LLKHF_ALTDOWN, 0, true, 1010),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_LMENU, 0x38, LLKHF_UP, 0, false, 1020),
            GateDecision::PassThrough
        );

        // Ctrl+Tab must bypass.
        assert_eq!(
            gate.evaluate(VK_LCONTROL, 0x1D, 0, 0, true, 1030),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_TAB, 0x0F, 0, 0, true, 1040),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_LCONTROL, 0x1D, LLKHF_UP, 0, false, 1050),
            GateDecision::PassThrough
        );

        // Shift+Tab must bypass.
        assert_eq!(
            gate.evaluate(VK_LSHIFT, 0x2A, 0, 0, true, 1060),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_TAB, 0x0F, 0, 0, true, 1070),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_LSHIFT, 0x2A, LLKHF_UP, 0, false, 1080),
            GateDecision::PassThrough
        );

        // Plain Tab consumes once via CAS to 0, swallows matching key-up, and refuses double-consume.
        assert_eq!(
            gate.evaluate(VK_TAB, 0x0F, 0, 0, true, 1100),
            GateDecision::ConsumeTabAccept
        );
        // Key-repeat before key-up MUST NOT double-consume.
        assert!(matches!(
            gate.evaluate(VK_TAB, 0x0F, 0, 0, true, 1110),
            GateDecision::ForwardAndEnqueue(_)
        ));
        // Matching key-up of the consumed Tab press is swallowed.
        assert_eq!(
            gate.evaluate(VK_TAB, 0x0F, LLKHF_UP, 0, false, 1120),
            GateDecision::ConsumeTabAccept
        );
        // Next Tab passes normally because CAS already zeroed the offer.
        assert!(matches!(
            gate.evaluate(VK_TAB, 0x0F, 0, 0, true, 1130),
            GateDecision::ForwardAndEnqueue(_)
        ));

        // Disallowed app never consumes Tab even with active offer.
        gate.set_app_allows_tab_popup(false);
        gate.set_tab_offer(3000);
        assert!(matches!(
            gate.evaluate(VK_TAB, 0x0F, 0, 0, true, 1200),
            GateDecision::ForwardAndEnqueue(_)
        ));

        // Expired offer never consumes Tab.
        gate.set_app_allows_tab_popup(true);
        gate.set_tab_offer(1500);
        assert!(matches!(
            gate.evaluate(VK_TAB, 0x0F, 0, 0, true, 1501),
            GateDecision::ForwardAndEnqueue(_)
        ));
    }

    #[test]
    fn test_keygate_hotkeys_syskeydown_pause_altgr_and_manual_switch_self_suppression() {
        let gate = KeyGate::new(HotkeyConfig::default());

        // Shift+Backspace -> Undo
        assert_eq!(
            gate.evaluate(VK_LSHIFT, 0x2A, 0, 0, true, 100),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_BACK, 0x0E, 0, 0, true, 105),
            GateDecision::ConsumeHotkey(HotkeyKind::Undo)
        );
        assert_eq!(
            gate.evaluate(VK_LSHIFT, 0x2A, LLKHF_UP, 0, false, 110),
            GateDecision::PassThrough
        );

        // Ctrl+Shift+Space -> ManualConvert (Shift after Ctrl triggers ManualSwitchDetected, passed through)
        assert_eq!(
            gate.evaluate(VK_LCONTROL, 0x1D, 0, 0, true, 200),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_LSHIFT, 0x2A, 0, 0, true, 205),
            GateDecision::ManualSwitchDetected
        );
        assert_eq!(
            gate.evaluate(VK_SPACE, 0x39, 0, 0, true, 210),
            GateDecision::ConsumeHotkey(HotkeyKind::ManualConvert)
        );
        assert_eq!(
            gate.evaluate(VK_LSHIFT, 0x2A, LLKHF_UP, 0, false, 215),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_LCONTROL, 0x1D, LLKHF_UP, 0, false, 220),
            GateDecision::PassThrough
        );

        // Pause (0x13) and Ctrl+Break (0x03) -> ManualConvert (ADR-007)
        assert_eq!(
            gate.evaluate(VK_PAUSE, 0x45, 0, 0, true, 300),
            GateDecision::ConsumeHotkey(HotkeyKind::ManualConvert)
        );
        assert_eq!(
            gate.evaluate(VK_LCONTROL, 0x1D, 0, 0, true, 310),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_CANCEL, 0x46, LLKHF_EXTENDED, 0, true, 315),
            GateDecision::ConsumeHotkey(HotkeyKind::ManualConvert)
        );
        assert_eq!(
            gate.evaluate(VK_LCONTROL, 0x1D, LLKHF_UP, 0, false, 320),
            GateDecision::PassThrough
        );

        // Real Ctrl+Alt+P (WM_SYSKEYDOWN style) -> TogglePause
        assert_eq!(
            gate.evaluate(VK_LCONTROL, 0x1D, 0, 0, true, 400),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_LMENU, 0x38, LLKHF_ALTDOWN, 0, true, 405),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_P, 0x19, LLKHF_ALTDOWN, 0, true, 410),
            GateDecision::ConsumeHotkey(HotkeyKind::TogglePause)
        );
        assert_eq!(
            gate.evaluate(VK_LMENU, 0x38, LLKHF_UP, 0, false, 415),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_LCONTROL, 0x1D, LLKHF_UP, 0, false, 420),
            GateDecision::PassThrough
        );

        // AltGr+P (fake LCtrl scan 541 + RMENU) MUST NOT toggle pause!
        assert_eq!(
            gate.evaluate(VK_LCONTROL, ALTGR_FAKE_LCTRL_SCAN, 0, 0, true, 500),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_RMENU, 0x38, LLKHF_EXTENDED | LLKHF_ALTDOWN, 0, true, 501),
            GateDecision::PassThrough
        );
        assert!(matches!(
            gate.evaluate(VK_P, 0x19, LLKHF_ALTDOWN, 0, true, 505),
            GateDecision::ForwardAndEnqueue(ev) if ev.alt_gr && !ev.ctrl
        ));
        assert_eq!(
            gate.evaluate(VK_RMENU, 0x38, LLKHF_EXTENDED | LLKHF_UP, 0, false, 510),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_LCONTROL, ALTGR_FAKE_LCTRL_SCAN, LLKHF_UP, 0, false, 511),
            GateDecision::PassThrough
        );

        // Manual Alt+Shift and Win+Space detected when not self-switching, suppressed when < pending_self_switch_until_ms.
        assert_eq!(
            gate.evaluate(VK_LMENU, 0x38, LLKHF_ALTDOWN, 0, true, 600),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_LSHIFT, 0x2A, LLKHF_ALTDOWN, 0, true, 605),
            GateDecision::ManualSwitchDetected
        );
        assert_eq!(
            gate.evaluate(VK_LSHIFT, 0x2A, LLKHF_UP, 0, false, 610),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_LMENU, 0x38, LLKHF_UP, 0, false, 615),
            GateDecision::PassThrough
        );

        gate.mark_pending_self_switch(900);
        assert_eq!(
            gate.evaluate(VK_LMENU, 0x38, LLKHF_ALTDOWN, 0, true, 700),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_LSHIFT, 0x2A, LLKHF_ALTDOWN, 0, true, 705),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_LSHIFT, 0x2A, LLKHF_UP, 0, false, 710),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_LMENU, 0x38, LLKHF_UP, 0, false, 715),
            GateDecision::PassThrough
        );

        // Win+Space suppressed inside window, detected after window expires.
        assert_eq!(
            gate.evaluate(VK_LWIN, 0x5B, LLKHF_EXTENDED, 0, true, 800),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_SPACE, 0x39, 0, 0, true, 805),
            GateDecision::PassThrough
        );
        assert_eq!(
            gate.evaluate(VK_SPACE, 0x39, 0, 0, true, 900),
            GateDecision::ManualSwitchDetected
        );
        assert_eq!(
            gate.evaluate(VK_LWIN, 0x5B, LLKHF_EXTENDED | LLKHF_UP, 0, false, 905),
            GateDecision::PassThrough
        );
    }

    #[test]
    fn test_keygate_latency_budget_under_6_5_us() {
        const ITERS: usize = 200_000;
        let gate = KeyGate::new(HotkeyConfig::default());
        let mut samples_ns = Vec::with_capacity(ITERS);

        for i in 0..ITERS {
            let vk = if i % 5 == 0 {
                VK_SPACE
            } else {
                VK_A + (i % 26) as u32
            };
            let start = Instant::now();
            let d = gate.evaluate(vk, 0x1E, 0, 0, true, i as u64);
            let elapsed_ns = start.elapsed().as_nanos() as u64;
            std::hint::black_box(d);
            samples_ns.push(elapsed_ns);
        }

        let total_ns: u128 = samples_ns.iter().map(|&v| v as u128).sum();
        let avg_us = (total_ns as f64) / (ITERS as f64) / 1000.0;
        samples_ns.sort_unstable();
        let p99_ns = samples_ns[(ITERS * 99) / 100];
        let p99_us = (p99_ns as f64) / 1000.0;

        eprintln!("KeyGate::evaluate ({ITERS} iters): avg = {avg_us:.3} us, p99 = {p99_us:.3} us");
        assert!(
            matches!(
                gate.evaluate(VK_A, 0x1E, 0, 0, true, ITERS as u64 + 1),
                GateDecision::ForwardAndEnqueue(_)
            ),
            "KeyGate must return ForwardAndEnqueue on normal key-down"
        );
        if !cfg!(debug_assertions) {
            assert!(avg_us <= 6.5, "KeyGate avg {avg_us:.3} us exceeded 6.5 us");
            assert!(p99_us <= 6.5, "KeyGate p99 {p99_us:.3} us exceeded 6.5 us");
        }
    }

    #[test]
    fn test_keygate_typed_seq_monotonic_and_replayed_key_enqueues_during_inject() {
        let gate = KeyGate::new(HotkeyConfig::default());

        // Two back-to-back real key-downs capture strictly increasing typed_seq values.
        let ev1 = match gate.evaluate(VK_A, 0x1E, 0, 0, true, 100) {
            GateDecision::ForwardAndEnqueue(ev) => ev,
            other => panic!("expected ForwardAndEnqueue, got {other:?}"),
        };
        let ev2 = match gate.evaluate(VK_A + 1, 0x30, 0, 0, true, 105) {
            GateDecision::ForwardAndEnqueue(ev) => ev,
            other => panic!("expected ForwardAndEnqueue, got {other:?}"),
        };
        assert_eq!(ev1.typed_seq, 1);
        assert_eq!(ev2.typed_seq, 2);
        assert_eq!(gate.current_typed_seq(), 2);

        // During active injection, REPLAYED_KEY_TAG updates replayed modifiers and enqueues
        // non-modifier key-downs with bumped typed_seq (never HoldForReplay or swallowed).
        gate.begin_inject(200);
        assert_eq!(
            gate.evaluate(VK_LSHIFT, 0x2A, LLKHF_INJECTED, REPLAYED_KEY_TAG, true, 201),
            GateDecision::IgnoreOwn
        );
        let replayed = match gate.evaluate(VK_A, 0x1E, LLKHF_INJECTED, REPLAYED_KEY_TAG, true, 202)
        {
            GateDecision::ForwardAndEnqueue(ev) => ev,
            other => panic!("expected ForwardAndEnqueue for replayed key-down, got {other:?}"),
        };
        assert!(replayed.shift, "replayed key-down should reflect replayed Shift");
        assert_eq!(replayed.typed_seq, 3);
        assert_eq!(gate.current_typed_seq(), 3);
        assert_eq!(
            gate.evaluate(
                VK_A,
                0x1E,
                LLKHF_INJECTED | LLKHF_UP,
                REPLAYED_KEY_TAG,
                false,
                203
            ),
            GateDecision::IgnoreOwn
        );
        assert_eq!(
            gate.evaluate(
                VK_LSHIFT,
                0x2A,
                LLKHF_INJECTED | LLKHF_UP,
                REPLAYED_KEY_TAG,
                false,
                204
            ),
            GateDecision::IgnoreOwn
        );
        assert!(!gate.held_modifiers().lshift);
        gate.end_inject();
    }
}
