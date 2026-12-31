use crate::paths::{save_config_atomic, AppPaths};
use crate::popup::PopupAnchorRect;
use core::ffi::c_void;
use core_types::{Lang, PersianLayoutKind, Phase1Config};
use crossbeam_channel::{bounded, select, Receiver, Sender};
use detect::{Detector, Lexicon, TechSupplement};
use engine::{AppKind, AppProfile, EngineAction, Phase1Engine};
use guards::{ExceptionStore, GuardContext, SeedTracker};
use layout::decode_events;
use platform_win::{
    active_lang_and_fa_layout, active_lang_hkl_and_fa_layout, convert_selection_via_clipboard,
    detect_installed_persian_layouts, inject_replacement, probe_caret, try_virtual_lock_fixed,
    virtual_unlock_fixed, ClipboardInjectCtx, FocusSafetyState, HookControlEvent, HookHandle,
    HotkeyKind, InstalledPersianLayout, KeyGate, OsKeymapCache, PasswordFlag, RawHookEvent,
    RecentExeRing, UiaWorkerHandle, WinEventGuard, WindowSnapshot,
};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use zeroize::Zeroize;

pub const WM_APP_UI_CMD: u32 = WM_APP + 20;

const KEY_QUEUE_CAP: usize = 256;
const HOLD_QUEUE_CAP: usize = 128;
const CTRL_QUEUE_CAP: usize = 64;
const SNAP_QUEUE_CAP: usize = 32;
const RUNTIME_CMD_CAP: usize = 32;
const UI_CMD_CAP: usize = 64;
const MANUAL_SAVED_WORD_TTL_MS: u64 = 1000;
const VK_CAPITAL: u32 = 0x14;

#[derive(Debug, Clone)]
pub enum UiCommand {
    ShowTabPopup {
        text: String,
        lang: Lang,
        anchor: PopupAnchorRect,
        dpi: u32,
        ttl_ms: u64,
    },
    HideTabPopup,
    UpdatePwHint {
        lang: Lang,
        caps_lock: bool,
        flag: PasswordFlag,
        anchor: Option<PopupAnchorRect>,
        dpi: u32,
    },
    HidePwHint,
    SetPaused(bool),
}

#[derive(Debug, Clone)]
pub enum RuntimeCommand {
    TogglePause,
    SetLayoutOverride(Option<PersianLayoutKind>),
    Shutdown,
}

#[derive(Clone)]
struct SharedUiNotifier {
    hwnd: isize,
    tx: Sender<UiCommand>,
}

impl SharedUiNotifier {
    fn send(&self, cmd: UiCommand) {
        let _ = self.tx.try_send(cmd);
        if self.hwnd != 0 {
            // SAFETY: Asynchronous `PostMessageW` wakes the tray thread's `GetMessageW` loop.
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut c_void)),
                    WM_APP_UI_CMD,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
}

struct SavedManualWord {
    text: String,
    lang: Lang,
    trailing_space: bool,
    saved_at_ms: u64,
}

impl SavedManualWord {
    fn clear(&mut self) {
        self.text.zeroize();
        self.trailing_space = false;
        self.saved_at_ms = 0;
    }
}

impl Drop for SavedManualWord {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Opt-in metadata-only diagnostic log (`--diag`), writing to `%TEMP%\akl-diag.log`.
/// NEVER logs raw keystrokes, typed text, replacements, clipboard contents, or window titles.
struct DiagSink {
    file: Option<fs::File>,
}

impl DiagSink {
    fn open(path: Option<&Path>) -> Self {
        let file = path.and_then(|p| fs::File::create(p).ok());
        Self { file }
    }

    #[inline]
    fn is_enabled(&self) -> bool {
        self.file.is_some()
    }

    fn log(&mut self, args: std::fmt::Arguments<'_>) {
        if let Some(ref mut f) = self.file {
            let _ = writeln!(f, "[{}ms] {}", now_ms(), args);
            let _ = f.flush();
        }
    }
}

pub struct RuntimeStatus {
    pub sleeping_no_fa_layout: bool,
    pub startup_error: Option<String>,
}

pub struct RuntimeHandle {
    pub status: RuntimeStatus,
    pub config: Arc<RwLock<Phase1Config>>,
    pub extra_excluded: Arc<RwLock<Vec<String>>>,
    pub recent_exes: Arc<RwLock<RecentExeRing>>,
    pub ui_rx: Receiver<UiCommand>,
    cmd_tx: Sender<RuntimeCommand>,
    shutdown: Arc<AtomicBool>,
    hook: Option<HookHandle>,
    win_event: Option<WinEventGuard>,
    worker: Option<JoinHandle<()>>,
    uia: Option<Arc<UiaWorkerHandle>>,
}

impl RuntimeHandle {
    pub fn start(paths: &AppPaths, notify_hwnd: isize) -> Self {
        let initial_cfg = crate::paths::load_config(&paths.config_json);
        let config = Arc::new(RwLock::new(initial_cfg.clone()));
        let extra_excluded = Arc::new(RwLock::new(initial_cfg.excluded_apps.clone()));
        let recent_exes = Arc::new(RwLock::new(RecentExeRing::new()));
        let (ui_tx, ui_rx) = bounded::<UiCommand>(UI_CMD_CAP);
        let (cmd_tx, cmd_rx) = bounded::<RuntimeCommand>(RUNTIME_CMD_CAP);
        let shutdown = Arc::new(AtomicBool::new(false));
        let notifier = SharedUiNotifier {
            hwnd: notify_hwnd,
            tx: ui_tx,
        };

        let installed_fa = detect_installed_persian_layouts();
        if installed_fa.is_empty() {
            return Self {
                status: RuntimeStatus {
                    sleeping_no_fa_layout: true,
                    startup_error: None,
                },
                config,
                extra_excluded,
                recent_exes,
                ui_rx,
                cmd_tx,
                shutdown,
                hook: None,
                win_event: None,
                worker: None,
                uia: None,
            };
        }

        let tech_opt = paths.tech_supplement.is_file().then_some(paths.tech_supplement.as_path());
        let lexicon = match Lexicon::load_with_supplement(&paths.en_fst, &paths.fa_fst, tech_opt) {
            Ok(lex) => {
                if paths.fa_supplement.is_file() {
                    match TechSupplement::load_from_tsv(&paths.fa_supplement) {
                        Ok(fa_supp) => lex.with_fa_supplement(fa_supp),
                        Err(_) => lex,
                    }
                } else {
                    lex
                }
            }
            Err(err) => {
                return Self {
                    status: RuntimeStatus {
                        sleeping_no_fa_layout: false,
                        startup_error: Some(format!(
                            "Failed to load data files from {}: {err}",
                            paths.data_dir.display()
                        )),
                    },
                    config,
                    extra_excluded,
                    recent_exes,
                    ui_rx,
                    cmd_tx,
                    shutdown,
                    hook: None,
                    win_event: None,
                    worker: None,
                    uia: None,
                };
            }
        };

        let seed_tracker = load_seed_tracker(&paths.bip39_en);
        let exceptions = load_exceptions(&paths.exceptions_json);
        let exceptions_mtime = file_mtime(&paths.exceptions_json);
        let exceptions_path = paths.exceptions_json.clone();

        let gate = Arc::new(KeyGate::new(initial_cfg.hotkeys));
        let safety = Arc::new(FocusSafetyState::new());
        let uia = Arc::new(UiaWorkerHandle::new(Arc::clone(&safety)));

        let (key_tx, key_rx) = bounded::<RawHookEvent>(KEY_QUEUE_CAP);
        let (hold_tx, hold_rx) = bounded::<RawHookEvent>(HOLD_QUEUE_CAP);
        let (ctrl_tx, ctrl_rx) = bounded::<HookControlEvent>(CTRL_QUEUE_CAP);
        let (snap_tx, snap_rx) = bounded::<WindowSnapshot>(SNAP_QUEUE_CAP);

        let win_event = match WinEventGuard::start(
            Arc::clone(&safety),
            Arc::clone(&uia),
            Arc::clone(&extra_excluded),
            Arc::clone(&recent_exes),
            move |snap| {
                let _ = snap_tx.try_send(snap);
            },
        ) {
            Ok(guard) => guard,
            Err(err) => {
                return Self {
                    status: RuntimeStatus {
                        sleeping_no_fa_layout: false,
                        startup_error: Some(format!("WinEvent hook failed: {err:?}")),
                    },
                    config,
                    extra_excluded,
                    recent_exes,
                    ui_rx,
                    cmd_tx,
                    shutdown,
                    hook: None,
                    win_event: None,
                    worker: None,
                    uia: Some(uia),
                };
            }
        };

        let hook = match HookHandle::start(
            Arc::clone(&gate),
            Arc::clone(&safety),
            Arc::clone(&uia),
            key_tx,
            hold_tx,
            ctrl_tx,
        ) {
            Ok(h) => h,
            Err(err) => {
                drop(win_event);
                return Self {
                    status: RuntimeStatus {
                        sleeping_no_fa_layout: false,
                        startup_error: Some(format!("Keyboard/mouse hook failed: {err:?}")),
                    },
                    config,
                    extra_excluded,
                    recent_exes,
                    ui_rx,
                    cmd_tx,
                    shutdown,
                    hook: None,
                    win_event: None,
                    worker: None,
                    uia: Some(uia),
                };
            }
        };

        let worker_cfg = initial_cfg.clone();
        let worker_gate = Arc::clone(&gate);
        let worker_safety = Arc::clone(&safety);
        let worker_uia = Arc::clone(&uia);
        let worker_shutdown = Arc::clone(&shutdown);
        let mut diag = DiagSink::open(paths.diag_log.as_deref());
        if diag.is_enabled() {
            let fa_summary: Vec<String> = installed_fa
                .iter()
                .map(|l| format!("{:?}:0x{:08X}", l.kind, l.hkl as u32))
                .collect();
            diag.log(format_args!(
                "START data_dir={} installed_fa={:?} override={:?}",
                paths.data_dir.display(),
                fa_summary,
                initial_cfg.fa_layout_override
            ));
        }

        let worker = thread::Builder::new()
            .name("akl-worker".to_owned())
            .spawn(move || {
                run_worker_loop(
                    worker_cfg,
                    lexicon,
                    seed_tracker,
                    exceptions,
                    exceptions_mtime,
                    exceptions_path,
                    installed_fa,
                    worker_gate,
                    worker_safety,
                    worker_uia,
                    worker_shutdown,
                    key_rx,
                    hold_rx,
                    ctrl_rx,
                    snap_rx,
                    cmd_rx,
                    notifier,
                    diag,
                );
            })
            .ok();

        Self {
            status: RuntimeStatus {
                sleeping_no_fa_layout: false,
                startup_error: None,
            },
            config,
            extra_excluded,
            recent_exes,
            ui_rx,
            cmd_tx,
            shutdown,
            hook: Some(hook),
            win_event: Some(win_event),
            worker,
            uia: Some(uia),
        }
    }

    pub fn toggle_pause(&self) {
        let _ = self.cmd_tx.try_send(RuntimeCommand::TogglePause);
    }

    pub fn set_layout_override(&self, paths: &AppPaths, kind: Option<PersianLayoutKind>) {
        if let Ok(mut cfg) = self.config.write() {
            cfg.fa_layout_override = kind;
            let _ = save_config_atomic(&paths.config_json, &cfg);
        }
        let _ = self.cmd_tx.try_send(RuntimeCommand::SetLayoutOverride(kind));
    }

    pub fn exclude_app(&self, paths: &AppPaths, exe: &str) {
        let norm = exe.trim().to_ascii_lowercase();
        if norm.is_empty() {
            return;
        }
        if let Ok(mut cfg) = self.config.write() {
            if !cfg.excluded_apps.iter().any(|e| e.eq_ignore_ascii_case(&norm)) {
                cfg.excluded_apps.push(norm.clone());
                let _ = save_config_atomic(&paths.config_json, &cfg);
            }
        }
        if let Ok(mut ex) = self.extra_excluded.write() {
            if !ex.iter().any(|e| e.eq_ignore_ascii_case(&norm)) {
                ex.push(norm);
            }
        }
    }

    pub fn shutdown(&mut self) {
        // Order: unhook LL hooks -> unhook WinEvents -> stop worker (VirtualUnlock + Zeroize)
        // -> bounded STA UIA shutdown.
        self.hook.take();
        self.win_event.take();
        self.shutdown.store(true, Ordering::Release);
        let _ = self.cmd_tx.try_send(RuntimeCommand::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.uia.take();
    }
}

impl Drop for RuntimeHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[inline]
fn now_ms() -> u64 {
    // SAFETY: `GetTickCount64` takes no arguments and is monotonic.
    unsafe { GetTickCount64() }
}

fn file_mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok().and_then(|m| m.modified().ok())
}

fn load_seed_tracker(path: &Path) -> SeedTracker {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| SeedTracker::from_wordlist_str(&text).ok())
        .unwrap_or_else(SeedTracker::empty)
}

fn load_exceptions(path: &Path) -> ExceptionStore {
    ExceptionStore::load_from_path(path).unwrap_or_else(|_| ExceptionStore::new())
}

fn resolve_preferred_en_hkl(last_en_hkl: isize) -> isize {
    if last_en_hkl != 0 && ((last_en_hkl as u32) & 0xFFFF) != 0x0429 {
        return last_en_hkl;
    }
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayoutList, HKL};
    // Stack buffer avoids heap allocation and a second syscall for systems with <= 16 layouts.
    let mut stack_buf = [HKL::default(); 16];
    // SAFETY: `stack_buf` is valid writable memory for 16 `HKL` handles.
    let written = unsafe { GetKeyboardLayoutList(Some(&mut stack_buf)) };
    if written <= 0 {
        return 0;
    }
    let slice = &stack_buf[..(written as usize).min(stack_buf.len())];
    if let Some(us) = slice
        .iter()
        .find(|h| ((h.0 as isize as u32) & 0xFFFF) == 0x0409)
    {
        return us.0 as isize;
    }
    slice
        .iter()
        .map(|h| h.0 as isize)
        .find(|&h| ((h as u32) & 0xFFFF) != 0x0429)
        .unwrap_or(0)
}

fn resolve_fa_layout(
    installed: &[InstalledPersianLayout],
    layout_override: Option<PersianLayoutKind>,
    detected: Option<InstalledPersianLayout>,
    last_fa_hkl: isize,
) -> (PersianLayoutKind, isize) {
    if let Some(kind) = layout_override {
        if let Some(found) = installed.iter().find(|l| l.kind == kind) {
            return (kind, found.hkl);
        }
        let hkl = detected
            .map(|d| d.hkl)
            .or_else(|| (last_fa_hkl != 0).then_some(last_fa_hkl))
            .or_else(|| installed.first().map(|l| l.hkl))
            .unwrap_or(0);
        return (kind, hkl);
    }
    if let Some(d) = detected {
        return (d.kind, d.hkl);
    }
    if last_fa_hkl != 0 {
        if let Some(found) = installed.iter().find(|l| l.hkl == last_fa_hkl) {
            return (found.kind, found.hkl);
        }
    }
    if let Some(std_l) = installed.iter().find(|l| l.kind == PersianLayoutKind::Standard) {
        return (std_l.kind, std_l.hkl);
    }
    if let Some(first) = installed.first() {
        return (first.kind, first.hkl);
    }
    (PersianLayoutKind::Standard, 0)
}

fn query_caret_or_focus_anchor(
    hwnd_focus: isize,
    hwnd_fg: isize,
    class_name: &str,
    uia: &UiaWorkerHandle,
    allow_uia_bounds_fallback: bool,
) -> Option<(PopupAnchorRect, u32)> {
    // Strictly called on the worker thread, never on the hook or tray UI thread.
    if let Some(caret) = probe_caret(hwnd_focus, hwnd_fg, class_name) {
        return Some((
            PopupAnchorRect {
                left: caret.left,
                top: caret.top,
                right: caret.right,
                bottom: caret.bottom,
            },
            caret.dpi,
        ));
    }
    if allow_uia_bounds_fallback {
        let target = if hwnd_focus != 0 { hwnd_focus } else { hwnd_fg };
        if let Some((left, top, right, bottom)) = uia.query_focus_bounds(target) {
            // SAFETY: `GetDpiForWindow` returns 0 on invalid HWND.
            let dpi = unsafe {
                windows::Win32::UI::HiDpi::GetDpiForWindow(HWND(target as *mut c_void))
            };
            let eff_dpi = if dpi == 0 { 96 } else { dpi };
            return Some((
                PopupAnchorRect {
                    left,
                    top,
                    right,
                    bottom,
                },
                eff_dpi,
            ));
        }
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PwHintSnapshot {
    flag: PasswordFlag,
    lang: Lang,
    caps_lock: bool,
    anchor: Option<PopupAnchorRect>,
    dpi: u32,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct PwHintTracker {
    last: Option<PwHintSnapshot>,
}

impl PwHintTracker {
    fn reset(&mut self) {
        self.last = None;
    }

    fn record_hidden(&mut self, flag: PasswordFlag) {
        self.last = Some(PwHintSnapshot {
            flag,
            lang: Lang::En,
            caps_lock: false,
            anchor: None,
            dpi: 96,
        });
    }

    fn was_password(&self) -> bool {
        matches!(self.last, Some(prev) if prev.flag == PasswordFlag::Password)
    }

    /// Transitions out of `PasswordFlag::Password` (e.g. `Password -> Safe`), clearing any
    /// cached anchor and returning `true` so the caller immediately hides `pwhint`.
    fn hide_if_leaving_password(&mut self, flag: PasswordFlag) -> bool {
        if self.was_password() {
            self.record_hidden(flag);
            true
        } else {
            false
        }
    }

    /// Records hidden state when `flag != Password || fullscreen` inside `refresh_pwhint`.
    fn hide_if_inactive(&mut self, flag: PasswordFlag) -> bool {
        let recorded_flag = if flag == PasswordFlag::Password {
            PasswordFlag::Safe
        } else {
            flag
        };
        let next = PwHintSnapshot {
            flag: recorded_flag,
            lang: Lang::En,
            caps_lock: false,
            anchor: None,
            dpi: 96,
        };
        if self.last != Some(next) {
            self.last = Some(next);
            true
        } else {
            false
        }
    }

    /// Returns `true` only if a password keystroke needs a COM/UIA probe (i.e. `pwhint` is not
    /// already shown for `(Password, lang, caps_lock)`).
    fn needs_key_refresh(
        &self,
        flag: PasswordFlag,
        lang: Lang,
        caps_lock: bool,
        fullscreen: bool,
    ) -> bool {
        if flag != PasswordFlag::Password {
            return false;
        }
        if fullscreen {
            return self.was_password();
        }
        !matches!(
            self.last,
            Some(prev)
                if prev.flag == PasswordFlag::Password
                    && prev.lang == lang
                    && prev.caps_lock == caps_lock
        )
    }

    /// Deduplicates `UpdatePwHint` sends when `(flag, lang, caps_lock, anchor, dpi)` is unchanged.
    fn should_send_update(&mut self, next: PwHintSnapshot) -> bool {
        if self.last == Some(next) {
            return false;
        }
        self.last = Some(next);
        true
    }
}

fn apply_tab_popup_offer(
    gate: &KeyGate,
    expires_ms: u64,
    anchor_and_dpi: Option<(PopupAnchorRect, u32)>,
) -> Option<(PopupAnchorRect, u32)> {
    if let Some((anchor, dpi)) = anchor_and_dpi {
        gate.set_tab_offer(expires_ms);
        Some((anchor, dpi))
    } else {
        gate.clear_tab_offer();
        None
    }
}

fn resolve_target_hkl(
    target_lang: Lang,
    requested_hkl: isize,
    fa_hkl: isize,
    last_en_hkl: isize,
) -> isize {
    if requested_hkl != 0 {
        return requested_hkl;
    }
    match target_lang {
        Lang::En => resolve_preferred_en_hkl(last_en_hkl),
        Lang::Fa => fa_hkl,
    }
}

#[allow(clippy::too_many_arguments)]
fn run_worker_loop(
    cfg: Phase1Config,
    lexicon: Lexicon,
    mut seed_tracker: SeedTracker,
    mut exceptions: ExceptionStore,
    mut exceptions_mtime: Option<SystemTime>,
    exceptions_path: std::path::PathBuf,
    installed_fa: Vec<InstalledPersianLayout>,
    gate: Arc<KeyGate>,
    safety: Arc<FocusSafetyState>,
    uia: Arc<UiaWorkerHandle>,
    shutdown: Arc<AtomicBool>,
    key_rx: Receiver<RawHookEvent>,
    hold_rx: Receiver<RawHookEvent>,
    ctrl_rx: Receiver<HookControlEvent>,
    snap_rx: Receiver<WindowSnapshot>,
    cmd_rx: Receiver<RuntimeCommand>,
    notifier: SharedUiNotifier,
    mut diag: DiagSink,
) {
    let app_cfg = cfg.app.clone();
    let detector = Detector::new(lexicon, app_cfg.clone());
    // Contract 1: construct Phase1Engine::with_config(config.app.clone()) so convert_digits matches Detector.
    let mut engine = Phase1Engine::with_config(app_cfg.clone());
    let mut keymap_cache = OsKeymapCache::new();
    let mut layout_override = cfg.fa_layout_override;

    // Contract 6: pin both WordBuffer slices via as_raw_slices_mut() + try_virtual_lock_fixed.
    let (locked_buf, locked_last) = {
        let (raw_buf, raw_last) = engine.word_buffer_mut().as_raw_slices_mut();
        (try_virtual_lock_fixed(raw_buf), try_virtual_lock_fixed(raw_last))
    };

    let mut current_profile = AppProfile::for_kind(AppKind::Standard);
    let mut current_fg: isize = 0;
    let mut current_class = String::new();
    let mut current_fullscreen = false;
    let mut last_fa_hkl: isize = 0;
    let mut last_en_hkl: isize = 0;
    let mut tab_popup_visible = false;
    let mut pwhint_tracker = PwHintTracker::default();
    let hide_tab_popup = |visible: &mut bool, notifier: &SharedUiNotifier| {
        if *visible {
            *visible = false;
            notifier.send(UiCommand::HideTabPopup);
        }
    };
    let mut saved_manual_word = SavedManualWord {
        text: String::new(),
        lang: Lang::En,
        trailing_space: false,
        saved_at_ms: 0,
    };

    let refresh_pwhint = |flag: PasswordFlag,
                          fg: isize,
                          class_name: &str,
                          fullscreen: bool,
                          paused: bool,
                          last_fa: isize,
                          tracker: &mut PwHintTracker,
                          uia: &UiaWorkerHandle,
                          notifier: &SharedUiNotifier| {
        if flag != PasswordFlag::Password || fullscreen || paused {
            if tracker.hide_if_inactive(flag) {
                notifier.send(UiCommand::HidePwHint);
            }
            return;
        }
        let (hwnd_focus, hwnd_fg) = platform_win::resolve_target_hwnd();
        let target_hwnd = if hwnd_focus != 0 {
            hwnd_focus
        } else if hwnd_fg != 0 {
            hwnd_fg
        } else {
            fg
        };
        let (active_lang, _) = if target_hwnd != 0 {
            active_lang_and_fa_layout(target_hwnd, &installed_fa, last_fa)
        } else {
            (Lang::En, None)
        };
        let caps = gate.snapshot_raw_event(0, 0, 0, false, 0).caps_lock;
        let anchor = query_caret_or_focus_anchor(hwnd_focus, hwnd_fg, class_name, uia, true);
        let (anchor_opt, dpi) = match anchor {
            Some((rect, d)) => (Some(rect), d),
            None => (None, 96),
        };
        let next = PwHintSnapshot {
            flag,
            lang: active_lang,
            caps_lock: caps,
            anchor: anchor_opt,
            dpi,
        };
        if tracker.should_send_update(next) {
            notifier.send(UiCommand::UpdatePwHint {
                lang: active_lang,
                caps_lock: caps,
                flag,
                anchor: anchor_opt,
                dpi,
            });
        }
    };

    let do_inject = |hwnd_focus: isize,
                     hwnd_fg: isize,
                     span,
                     text: &str,
                     trailing_space: bool,
                     target_lang: Lang,
                     requested_hkl: isize,
                     fa_hkl: isize,
                     last_en: isize,
                     profile: &AppProfile,
                     expected_seq: u64| {
        let resolved_hkl = resolve_target_hkl(target_lang, requested_hkl, fa_hkl, last_en);
        let held_mods = gate.held_modifiers();
        // Contract 3: always pair gate.begin_inject(now_ms) with gate.end_inject() even on early abort.
        gate.begin_inject(now_ms());
        let res = inject_replacement(
            hwnd_focus,
            hwnd_fg,
            span,
            text,
            trailing_space,
            resolved_hkl,
            profile,
            held_mods,
            gate.typed_seq(),
            expected_seq,
            gate.is_injecting(),
            Some(gate.pending_self_switch_until_ms()),
            &hold_rx,
        );
        gate.end_inject();
        res
    };

    while !shutdown.load(Ordering::Acquire) {
        let tick_ms = if safety.flag() == PasswordFlag::Password {
            250
        } else {
            500
        };

        select! {
            recv(cmd_rx) -> msg => {
                match msg {
                    Ok(RuntimeCommand::TogglePause) => {
                        let paused = engine.on_toggle_pause();
                        gate.clear_tab_offer();
                        gate.set_app_allows_tab_popup(
                            current_profile.allow_tab_popup && !current_fullscreen && !paused,
                        );
                        saved_manual_word.clear();
                        hide_tab_popup(&mut tab_popup_visible, &notifier);
                        notifier.send(UiCommand::HidePwHint);
                        pwhint_tracker.reset();
                        notifier.send(UiCommand::SetPaused(paused));
                    }
                    Ok(RuntimeCommand::SetLayoutOverride(kind)) => {
                        layout_override = kind;
                    }
                    Ok(RuntimeCommand::Shutdown) | Err(_) => break,
                }
            }
            recv(snap_rx) -> msg => {
                let Ok(snap) = msg else { break; };
                if snap.hwnd_fg != current_fg {
                    engine.on_focus_or_click_or_selection();
                    seed_tracker.on_sentence_or_focus_reset();
                    gate.clear_tab_offer();
                    saved_manual_word.clear();
                    hide_tab_popup(&mut tab_popup_visible, &notifier);
                    notifier.send(UiCommand::HidePwHint);
                    pwhint_tracker.reset();
                }
                current_fg = snap.hwnd_fg;
                current_class = snap.class_name;
                current_profile = snap.profile;
                current_fullscreen = snap.is_fullscreen_game;
                if diag.is_enabled() {
                    diag.log(format_args!(
                        "SNAP hwnd_fg=0x{:X} exe={} class={} kind={:?} allow_auto={} use_em={} slow_web={} fs={} flag={:?} xterm={} gen={} uia_hr=0x{:08X}",
                        current_fg,
                        snap.exe_lower,
                        current_class,
                        current_profile.kind,
                        current_profile.allow_auto_fix,
                        current_profile.use_em_replace,
                        current_profile.slow_web_editor,
                        current_fullscreen,
                        safety.flag(),
                        safety.is_terminal_element(),
                        safety.generation(),
                        uia.last_hr() as u32
                    ));
                }
                gate.set_app_allows_tab_popup(
                    current_profile.allow_tab_popup && !current_fullscreen && !engine.is_paused(),
                );
                let flag = safety.flag();
                if flag == PasswordFlag::Password {
                    refresh_pwhint(
                        flag,
                        current_fg,
                        &current_class,
                        current_fullscreen,
                        engine.is_paused(),
                        last_fa_hkl,
                        &mut pwhint_tracker,
                        &uia,
                        &notifier,
                    );
                } else {
                    notifier.send(UiCommand::HidePwHint);
                    pwhint_tracker.record_hidden(flag);
                }
            }
            recv(ctrl_rx) -> msg => {
                let Ok(ctrl_ev) = msg else { break; };
                match ctrl_ev {
                    HookControlEvent::MouseClick { .. } => {
                        engine.on_focus_or_click_or_selection();
                        seed_tracker.on_sentence_or_focus_reset();
                        gate.clear_tab_offer();
                        saved_manual_word.clear();
                        hide_tab_popup(&mut tab_popup_visible, &notifier);
                        notifier.send(UiCommand::HidePwHint);
                        pwhint_tracker.reset();
                    }
                    HookControlEvent::ManualSwitch { timestamp_ms } => {
                        // Contract 5: preserve the immediately preceding word briefly so a
                        // Shift-down ManualSwitch during Ctrl+Shift+Space does not prevent
                        // empty-selection ManualConvert on the following Space-down.
                        if !safety.is_protected() && current_profile.kind != AppKind::Excluded {
                            let (hwnd_focus, _) = platform_win::resolve_target_hwnd();
                            let target_hwnd = if hwnd_focus != 0 { hwnd_focus } else { current_fg };
                            let (source_lang, detected_fa) = if target_hwnd != 0 {
                                active_lang_and_fa_layout(target_hwnd, &installed_fa, last_fa_hkl)
                            } else {
                                (Lang::En, None)
                            };
                            let (fa_kind, _) = resolve_fa_layout(&installed_fa, layout_override, detected_fa, last_fa_hkl);
                            if let Some((word, trailing_space)) =
                                engine.word_buffer().last_word_text(source_lang, fa_kind, &app_cfg)
                            {
                                saved_manual_word.clear();
                                saved_manual_word.text = word;
                                saved_manual_word.lang = source_lang;
                                saved_manual_word.trailing_space = trailing_space;
                                saved_manual_word.saved_at_ms = timestamp_ms;
                            }
                        } else {
                            saved_manual_word.clear();
                        }
                        engine.on_manual_switch(timestamp_ms);
                        gate.clear_tab_offer();
                        hide_tab_popup(&mut tab_popup_visible, &notifier);
                        if safety.flag() == PasswordFlag::Password {
                            refresh_pwhint(
                                PasswordFlag::Password,
                                current_fg,
                                &current_class,
                                current_fullscreen,
                                engine.is_paused(),
                                last_fa_hkl,
                                &mut pwhint_tracker,
                                &uia,
                                &notifier,
                            );
                        }
                    }
                    HookControlEvent::TabAccepted {
                        timestamp_ms,
                        typed_seq,
                    } => {
                        gate.clear_tab_offer();
                        hide_tab_popup(&mut tab_popup_visible, &notifier);
                        if safety.is_protected() || safety.is_terminal_element() || current_fullscreen {
                            continue;
                        }
                        if let Some(EngineAction::AutoReplace {
                            span,
                            mut text,
                            target_lang,
                            target_hkl,
                            trailing_space,
                        }) = engine.on_tab_accept(timestamp_ms, &current_profile)
                        {
                            let (hwnd_focus, hwnd_fg) = platform_win::resolve_target_hwnd();
                            let target_hwnd = if hwnd_focus != 0 { hwnd_focus } else { hwnd_fg };
                            let (_, detected_fa) = if target_hwnd != 0 {
                                active_lang_and_fa_layout(target_hwnd, &installed_fa, last_fa_hkl)
                            } else {
                                (Lang::En, None)
                            };
                            let (_, fa_hkl) = resolve_fa_layout(&installed_fa, layout_override, detected_fa, last_fa_hkl);
                            let _ = do_inject(
                                hwnd_focus,
                                hwnd_fg,
                                span,
                                &text,
                                trailing_space,
                                target_lang,
                                target_hkl,
                                fa_hkl,
                                last_en_hkl,
                                &current_profile,
                                typed_seq,
                            );
                            text.zeroize();
                        }
                    }
                    HookControlEvent::Hotkey {
                        kind,
                        timestamp_ms,
                        typed_seq,
                    } => {
                        match kind {
                            HotkeyKind::TogglePause => {
                                let paused = engine.on_toggle_pause();
                                gate.clear_tab_offer();
                                gate.set_app_allows_tab_popup(
                                    current_profile.allow_tab_popup && !current_fullscreen && !paused,
                                );
                                saved_manual_word.clear();
                                hide_tab_popup(&mut tab_popup_visible, &notifier);
                                notifier.send(UiCommand::HidePwHint);
                                pwhint_tracker.reset();
                                notifier.send(UiCommand::SetPaused(paused));
                            }
                            HotkeyKind::Undo => {
                                gate.clear_tab_offer();
                                hide_tab_popup(&mut tab_popup_visible, &notifier);
                                if safety.is_protected() || current_profile.kind == AppKind::Excluded {
                                    continue;
                                }
                                if let Some(EngineAction::UndoReplace {
                                    span,
                                    mut text,
                                    restore_lang,
                                    restore_hkl,
                                    trailing_space,
                                }) = engine.on_undo_hotkey()
                                {
                                    let (hwnd_focus, hwnd_fg) = platform_win::resolve_target_hwnd();
                                    let _ = do_inject(
                                        hwnd_focus,
                                        hwnd_fg,
                                        span,
                                        &text,
                                        trailing_space,
                                        restore_lang,
                                        restore_hkl,
                                        last_fa_hkl,
                                        last_en_hkl,
                                        &current_profile,
                                        typed_seq,
                                    );
                                    text.zeroize();
                                }
                            }
                            HotkeyKind::ManualConvert => {
                                gate.clear_tab_offer();
                                hide_tab_popup(&mut tab_popup_visible, &notifier);
                                if engine.is_paused()
                                    || safety.is_protected()
                                    || current_profile.kind == AppKind::Excluded
                                {
                                    saved_manual_word.clear();
                                    continue;
                                }
                                let (hwnd_focus, hwnd_fg) = platform_win::resolve_target_hwnd();
                                let target_hwnd = if hwnd_focus != 0 { hwnd_focus } else { hwnd_fg };
                                let (source_lang, detected_fa) = if target_hwnd != 0 {
                                    active_lang_and_fa_layout(target_hwnd, &installed_fa, last_fa_hkl)
                                } else {
                                    (Lang::En, None)
                                };
                                let (fa_kind, fa_hkl) =
                                    resolve_fa_layout(&installed_fa, layout_override, detected_fa, last_fa_hkl);
                                let en_hkl = resolve_preferred_en_hkl(last_en_hkl);
                                let mut fallback_text = None;
                                let mut fallback_lang = source_lang;
                                let mut fallback_trailing_space = false;
                                if let Some((word, trailing_space)) = engine
                                    .word_buffer()
                                    .last_word_text(source_lang, fa_kind, &app_cfg)
                                {
                                    fallback_text = Some(word);
                                    fallback_trailing_space = trailing_space;
                                } else if !saved_manual_word.text.is_empty()
                                    && timestamp_ms.saturating_sub(saved_manual_word.saved_at_ms)
                                        <= MANUAL_SAVED_WORD_TTL_MS
                                {
                                    fallback_text = Some(saved_manual_word.text.clone());
                                    fallback_lang = saved_manual_word.lang;
                                    fallback_trailing_space = saved_manual_word.trailing_space;
                                }
                                saved_manual_word.clear();
                                let fallback_ref = fallback_text
                                    .as_deref()
                                    .map(|w| (w, fallback_lang, fallback_trailing_space));
                                let inject_ctx = ClipboardInjectCtx {
                                    app: &current_profile,
                                    en_hkl,
                                    fa_hkl,
                                    expected_seq: typed_seq,
                                    gate: &gate,
                                    hold_rx: &hold_rx,
                                };
                                let held_mods = gate.held_modifiers();
                                if convert_selection_via_clipboard(
                                    hwnd_focus,
                                    hwnd_fg,
                                    &safety,
                                    held_mods,
                                    fallback_ref,
                                    &inject_ctx,
                                    |selected, lang| {
                                        engine.convert_manual_text(selected, lang, fa_kind, &app_cfg)
                                    },
                                )
                                .is_ok()
                                {
                                    engine.word_buffer_mut().clear();
                                }
                                gate.end_inject();
                                if let Some(ref mut ft) = fallback_text {
                                    ft.zeroize();
                                }
                            }
                        }
                    }
                }
            }
            recv(key_rx) -> msg => {
                let Ok(raw_ev) = msg else { break; };
                if raw_ev.vk == VK_CAPITAL {
                    if safety.flag() == PasswordFlag::Password && !engine.is_paused() {
                        refresh_pwhint(
                            PasswordFlag::Password,
                            current_fg,
                            &current_class,
                            current_fullscreen,
                            engine.is_paused(),
                            last_fa_hkl,
                            &mut pwhint_tracker,
                            &uia,
                            &notifier,
                        );
                    }
                    continue;
                }

                // Fail-closed: never buffer or replace while focus safety is Pending/Password
                // or in a terminal element (`xterm-helper-textarea`).
                let flag = safety.flag();
                if flag == PasswordFlag::Password {
                    engine.on_focus_or_click_or_selection();
                    gate.clear_tab_offer();
                    saved_manual_word.clear();
                    hide_tab_popup(&mut tab_popup_visible, &notifier);
                    if engine.is_paused() {
                        continue;
                    }
                    let (hwnd_focus, hwnd_fg) = platform_win::resolve_target_hwnd();
                    let target_hwnd = if hwnd_focus != 0 {
                        hwnd_focus
                    } else if hwnd_fg != 0 {
                        hwnd_fg
                    } else {
                        current_fg
                    };
                    let (active_lang, _) = if target_hwnd != 0 {
                        active_lang_and_fa_layout(target_hwnd, &installed_fa, last_fa_hkl)
                    } else {
                        (Lang::En, None)
                    };
                    if pwhint_tracker.needs_key_refresh(
                        flag,
                        active_lang,
                        raw_ev.caps_lock,
                        current_fullscreen,
                    ) {
                        refresh_pwhint(
                            flag,
                            current_fg,
                            &current_class,
                            current_fullscreen,
                            engine.is_paused(),
                            last_fa_hkl,
                            &mut pwhint_tracker,
                            &uia,
                            &notifier,
                        );
                    }
                    continue;
                }
                if flag == PasswordFlag::Pending || safety.is_terminal_element() {
                    if diag.is_enabled() {
                        diag.log(format_args!(
                            "KEY_BLOCKED flag={:?} xterm={} gen={} uia_hr=0x{:08X} kind={:?}",
                            flag,
                            safety.is_terminal_element(),
                            safety.generation(),
                            uia.last_hr() as u32,
                            current_profile.kind
                        ));
                    }
                    engine.on_focus_or_click_or_selection();
                    gate.clear_tab_offer();
                    saved_manual_word.clear();
                    hide_tab_popup(&mut tab_popup_visible, &notifier);
                    if pwhint_tracker.hide_if_inactive(flag) {
                        notifier.send(UiCommand::HidePwHint);
                    }
                    continue;
                }
                if pwhint_tracker.hide_if_leaving_password(flag) {
                    notifier.send(UiCommand::HidePwHint);
                }
                if engine.is_paused() || current_fullscreen || current_profile.kind == AppKind::Excluded {
                    if diag.is_enabled() {
                        diag.log(format_args!(
                            "KEY_SKIPPED paused={} fs={} kind={:?}",
                            engine.is_paused(),
                            current_fullscreen,
                            current_profile.kind
                        ));
                    }
                    continue;
                }

                let (hwnd_focus, hwnd_fg) = platform_win::resolve_target_hwnd();
                let target_hwnd = if hwnd_focus != 0 { hwnd_focus } else { hwnd_fg };
                // Single Win32 HKL lookup per keystroke (replaces 3 duplicate GetWindowThreadProcessId + GetKeyboardLayout pairs).
                let (source_lang, source_hkl, detected_fa) = if target_hwnd != 0 {
                    active_lang_hkl_and_fa_layout(target_hwnd, &installed_fa, last_fa_hkl)
                } else {
                    (Lang::En, 0, None)
                };
                if source_hkl != 0 {
                    if ((source_hkl as u32) & 0xFFFF) == 0x0429 {
                        last_fa_hkl = source_hkl;
                    } else {
                        last_en_hkl = source_hkl;
                    }
                }
                let (fa_kind, fa_hkl) =
                    resolve_fa_layout(&installed_fa, layout_override, detected_fa, last_fa_hkl);
                if fa_hkl != 0 && layout_override.is_none() && source_lang == Lang::Fa {
                    last_fa_hkl = fa_hkl;
                }

                let Some(key_ev) = keymap_cache.raw_to_key_event(
                    raw_ev.vk,
                    raw_ev.scan,
                    raw_ev.shift,
                    raw_ev.caps_lock,
                    raw_ev.ctrl,
                    raw_ev.alt,
                    raw_ev.alt_gr,
                    raw_ev.timestamp_ms,
                    fa_kind,
                ) else {
                    continue;
                };

                // Clear any stale pre-ManualSwitch word once typing resumes.
                saved_manual_word.clear();

                // Feed SeedTracker on Space word boundary and reuse the exact `DecodedPair`
                // inside `Phase1Engine` so a word is decoded ONCE instead of 3 times.
                let is_space = matches!(key_ev.code, core_types::KeyCode::Space);
                let mut seed_active = false;
                let mut predecoded = None;
                if is_space && !engine.word_buffer().is_empty() && !engine.word_buffer().poisoned {
                    let decoded = decode_events(engine.word_buffer().events(), fa_kind, &app_cfg);
                    let status = seed_tracker.observe(&decoded, raw_ev.timestamp_ms);
                    seed_active = status.active_word_run;
                    predecoded = Some(decoded);
                } else if matches!(key_ev.code, core_types::KeyCode::Enter) {
                    seed_tracker.on_sentence_or_focus_reset();
                }

                let ctx = GuardContext {
                    is_password_field: false,
                    is_password_manager: current_profile.kind == AppKind::Excluded,
                    is_terminal: current_profile.kind == AppKind::TerminalOrIde
                        || safety.is_terminal_element(),
                    manual_switch_protected: false,
                    seed_phrase_window: seed_active,
                };
                let expected_seq = raw_ev.typed_seq;

                let buf_len_before = engine.word_buffer().events().len();
                let buf_poisoned_before = engine.word_buffer().poisoned;
                let action = engine.on_key_event_with_decoded(
                    key_ev,
                    predecoded.as_ref(),
                    source_lang,
                    source_hkl,
                    fa_hkl,
                    fa_kind,
                    &current_profile,
                    &ctx,
                    &detector,
                    &exceptions,
                    raw_ev.timestamp_ms,
                );

                if diag.is_enabled() && (is_space || !matches!(action, EngineAction::PassThrough)) {
                    let action_tag = match &action {
                        EngineAction::PassThrough => "PassThrough".to_owned(),
                        EngineAction::AutoReplace {
                            span,
                            target_lang,
                            target_hkl,
                            trailing_space,
                            ..
                        } => format!(
                            "AutoReplace(target={target_lang:?},hkl=0x{:08X},back={},space={trailing_space})",
                            *target_hkl as u32, span.vk_back_count
                        ),
                        EngineAction::ShowTabPopup { offer } => format!(
                            "ShowTabPopup(target={:?},back={})",
                            offer.target_lang, offer.span.vk_back_count
                        ),
                        EngineAction::DismissTabPopup => "DismissTabPopup".to_owned(),
                        EngineAction::UndoReplace { span, .. } => {
                            format!("UndoReplace(back={})", span.vk_back_count)
                        }
                        EngineAction::ClearState => "ClearState".to_owned(),
                    };
                    diag.log(format_args!(
                        "STEP space={} buf_len={} poisoned={} src={:?}:0x{:08X} fa={:?}:0x{:08X} kind={:?} allow_auto={} hwnd_focus=0x{:X} hwnd_fg=0x{:X} -> {}",
                        is_space,
                        buf_len_before,
                        buf_poisoned_before,
                        source_lang,
                        source_hkl as u32,
                        fa_kind,
                        fa_hkl as u32,
                        current_profile.kind,
                        current_profile.allow_auto_fix,
                        hwnd_focus,
                        hwnd_fg,
                        action_tag
                    ));
                }

                match action {
                    EngineAction::PassThrough => {}
                    EngineAction::ClearState | EngineAction::DismissTabPopup => {
                        gate.clear_tab_offer();
                        hide_tab_popup(&mut tab_popup_visible, &notifier);
                    }
                    EngineAction::AutoReplace {
                        span,
                        mut text,
                        target_lang,
                        target_hkl,
                        trailing_space,
                    } => {
                        gate.clear_tab_offer();
                        hide_tab_popup(&mut tab_popup_visible, &notifier);
                        let res = do_inject(
                            hwnd_focus,
                            hwnd_fg,
                            span,
                            &text,
                            trailing_space,
                            target_lang,
                            target_hkl,
                            fa_hkl,
                            last_en_hkl,
                            &current_profile,
                            expected_seq,
                        );
                        if diag.is_enabled() {
                            diag.log(format_args!(
                                "INJECT use_em={} target={:?} target_hkl=0x{:08X} back={} -> {:?}",
                                current_profile.use_em_replace,
                                target_lang,
                                resolve_target_hkl(target_lang, target_hkl, fa_hkl, last_en_hkl) as u32,
                                span.vk_back_count,
                                res
                            ));
                        }
                        text.zeroize();
                    }
                    EngineAction::ShowTabPopup { offer } => {
                        let expires = offer.created_at_ms.saturating_add(offer.ttl_ms);
                        gate.set_app_allows_tab_popup(
                            current_profile.allow_tab_popup && !current_fullscreen && !engine.is_paused(),
                        );
                        let anchor_and_dpi = query_caret_or_focus_anchor(
                            hwnd_focus,
                            hwnd_fg,
                            &current_class,
                            &uia,
                            false,
                        );
                        if let Some((anchor, dpi)) =
                            apply_tab_popup_offer(&gate, expires, anchor_and_dpi)
                        {
                            tab_popup_visible = true;
                            notifier.send(UiCommand::ShowTabPopup {
                                text: offer.replacement.clone(),
                                lang: offer.target_lang,
                                anchor,
                                dpi,
                                ttl_ms: offer.ttl_ms,
                            });
                        } else {
                            hide_tab_popup(&mut tab_popup_visible, &notifier);
                        }
                    }
                    EngineAction::UndoReplace {
                        span,
                        mut text,
                        restore_lang,
                        restore_hkl,
                        trailing_space,
                    } => {
                        let _ = do_inject(
                            hwnd_focus,
                            hwnd_fg,
                            span,
                            &text,
                            trailing_space,
                            restore_lang,
                            restore_hkl,
                            fa_hkl,
                            last_en_hkl,
                            &current_profile,
                            expected_seq,
                        );
                        text.zeroize();
                    }
                }
            }
            default(Duration::from_millis(tick_ms)) => {
                let flag = safety.flag();
                if flag == PasswordFlag::Password {
                    refresh_pwhint(
                        flag,
                        current_fg,
                        &current_class,
                        current_fullscreen,
                        engine.is_paused(),
                        last_fa_hkl,
                        &mut pwhint_tracker,
                        &uia,
                        &notifier,
                    );
                } else if pwhint_tracker.hide_if_leaving_password(flag) {
                    notifier.send(UiCommand::HidePwHint);
                }

                // Cold reload of user-edited exceptions.json when idle (zero I/O on typing path).
                let next_mtime = file_mtime(&exceptions_path);
                if next_mtime != exceptions_mtime {
                    if let Ok(reloaded) = ExceptionStore::load_from_path(&exceptions_path) {
                        exceptions = reloaded;
                        exceptions_mtime = next_mtime;
                    }
                }
            }
        }
    }

    // Unlock pinned WordBuffer pages cleanly before exiting thread (WordBuffer::drop zeroizes).
    let (raw_buf, raw_last) = engine.word_buffer_mut().as_raw_slices_mut();
    if locked_buf {
        virtual_unlock_fixed(raw_buf);
    }
    if locked_last {
        virtual_unlock_fixed(raw_last);
    }
    saved_manual_word.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_types::HotkeyConfig;
    use platform_win::GateDecision;

    fn sample_anchor() -> PopupAnchorRect {
        PopupAnchorRect {
            left: 200,
            top: 300,
            right: 202,
            bottom: 320,
        }
    }

    #[test]
    fn test_pwhint_password_to_safe_immediately_hides_and_clears_cached_anchor() {
        let mut tracker = PwHintTracker::default();
        let shown = PwHintSnapshot {
            flag: PasswordFlag::Password,
            lang: Lang::Fa,
            caps_lock: true,
            anchor: Some(sample_anchor()),
            dpi: 144,
        };
        assert!(tracker.should_send_update(shown));
        assert!(tracker.was_password());

        // Transition Password -> Safe must trigger immediate hide and clear cached anchor.
        assert!(tracker.hide_if_leaving_password(PasswordFlag::Safe));
        assert!(!tracker.was_password());
        assert_eq!(
            tracker.last,
            Some(PwHintSnapshot {
                flag: PasswordFlag::Safe,
                lang: Lang::En,
                caps_lock: false,
                anchor: None,
                dpi: 96,
            })
        );

        // Subsequent Safe keystrokes do not re-emit HidePwHint.
        assert!(!tracker.hide_if_leaving_password(PasswordFlag::Safe));

        // Re-entering Password with the same anchor sends UpdatePwHint again (anchor was cleared).
        assert!(tracker.should_send_update(shown));
    }

    #[test]
    fn test_pwhint_password_keystrokes_skip_probe_when_state_unchanged() {
        let mut tracker = PwHintTracker::default();

        // First password keystroke before pwhint is shown triggers a refresh/probe.
        assert!(tracker.needs_key_refresh(PasswordFlag::Password, Lang::En, false, false));

        // Once shown for (Password, En, false), typing password chars skips COM/UIA probe.
        assert!(tracker.should_send_update(PwHintSnapshot {
            flag: PasswordFlag::Password,
            lang: Lang::En,
            caps_lock: false,
            anchor: Some(sample_anchor()),
            dpi: 96,
        }));
        assert!(!tracker.needs_key_refresh(PasswordFlag::Password, Lang::En, false, false));

        // Layout or CapsLock change triggers a refresh.
        assert!(tracker.needs_key_refresh(PasswordFlag::Password, Lang::Fa, false, false));
        assert!(tracker.needs_key_refresh(PasswordFlag::Password, Lang::En, true, false));

        // Recording Pending clears cached state so returning to Password refreshes again.
        tracker.record_hidden(PasswordFlag::Pending);
        assert!(tracker.needs_key_refresh(PasswordFlag::Password, Lang::En, false, false));
    }

    #[test]
    fn test_pwhint_unchanged_snapshot_skips_redundant_update() {
        let mut tracker = PwHintTracker::default();
        let snap = PwHintSnapshot {
            flag: PasswordFlag::Password,
            lang: Lang::En,
            caps_lock: false,
            anchor: Some(sample_anchor()),
            dpi: 96,
        };
        assert!(tracker.should_send_update(snap));
        // Unchanged 250 ms tick skips UpdatePwHint (no SetWindowPos / GDI repaint).
        assert!(!tracker.should_send_update(snap));

        // Any field change (anchor, dpi, caps_lock, or lang) emits UpdatePwHint.
        let moved = PwHintSnapshot {
            anchor: Some(PopupAnchorRect {
                left: 240,
                top: 300,
                right: 242,
                bottom: 320,
            }),
            ..snap
        };
        assert!(tracker.should_send_update(moved));
        assert!(!tracker.should_send_update(moved));

        let dpi_changed = PwHintSnapshot { dpi: 144, ..moved };
        assert!(tracker.should_send_update(dpi_changed));

        let caps_changed = PwHintSnapshot {
            caps_lock: true,
            ..dpi_changed
        };
        assert!(tracker.should_send_update(caps_changed));
    }

    #[test]
    fn test_apply_tab_popup_offer_does_not_arm_gate_when_anchor_is_none() {
        const VK_TAB: u32 = 0x09;
        let gate = KeyGate::new(HotkeyConfig::default());
        gate.set_app_allows_tab_popup(true);
        // Even if a prior offer was armed, a None anchor must clear it so Tab is not hijacked.
        gate.set_tab_offer(5_000);

        let res = apply_tab_popup_offer(&gate, 5_000, None);
        assert!(res.is_none());
        let decision = gate.evaluate(VK_TAB, 0x0F, 0, 0, true, 1_000);
        assert!(
            !matches!(decision, GateDecision::ConsumeTabAccept),
            "KeyGate must not hijack Tab when popup anchor is None, got {decision:?}"
        );

        // When anchor is present, Tab offer is armed and accepted.
        let anchor = sample_anchor();
        let armed = apply_tab_popup_offer(&gate, 5_000, Some((anchor, 96)));
        assert_eq!(armed, Some((anchor, 96)));
        assert_eq!(
            gate.evaluate(VK_TAB, 0x0F, 0, 0, true, 1_000),
            GateDecision::ConsumeTabAccept
        );
    }
}
