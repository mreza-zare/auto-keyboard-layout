use crate::safety::{FocusSafetyState, PasswordFlag};
use crossbeam_channel::{bounded, select, Receiver, RecvTimeoutError, Sender};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};

const BOUNDS_QUEUE_CAP: usize = 4;
const BOUNDS_TIMEOUT: Duration = Duration::from_millis(120);
const PRE_DISPATCH_SETTLE_DELAY: Duration = Duration::from_millis(18);
const RETRY_DELAY: Duration = Duration::from_millis(20);
const JOIN_TIMEOUT: Duration = Duration::from_millis(500);
const XTERM_CLASS: &str = "xterm-helper-textarea";

struct BoundsRequest {
    reply_tx: Sender<Option<(i32, i32, i32, i32)>>,
}

/// Dedicated STA COM thread querying **only** `UIA_IsPasswordPropertyId`,
/// `UIA_ClassNamePropertyId` (strictly comparing against `"xterm-helper-textarea"`), and
/// `BoundingRectangle` (for `pwhint` placement). Never reads `ValuePattern` or `TextPattern`.
pub struct UiaWorkerHandle {
    latest_hwnd: Arc<AtomicIsize>,
    latest_gen: Arc<AtomicU64>,
    last_hr: Arc<AtomicI32>,
    shutdown: Arc<AtomicBool>,
    wake_tx: Sender<()>,
    bounds_tx: Sender<BoundsRequest>,
    done_rx: crossbeam_channel::Receiver<()>,
    thread: Option<JoinHandle<()>>,
}

impl UiaWorkerHandle {
    pub fn new(safety: Arc<FocusSafetyState>) -> Self {
        let latest_hwnd = Arc::new(AtomicIsize::new(0));
        let latest_gen = Arc::new(AtomicU64::new(0));
        let last_hr = Arc::new(AtomicI32::new(0));
        let shutdown = Arc::new(AtomicBool::new(false));
        let (wake_tx, wake_rx) = bounded::<()>(1);
        let (bounds_tx, bounds_rx) = bounded::<BoundsRequest>(BOUNDS_QUEUE_CAP);
        let (done_tx, done_rx) = bounded::<()>(1);

        let w_hwnd = Arc::clone(&latest_hwnd);
        let w_gen = Arc::clone(&latest_gen);
        let w_hr = Arc::clone(&last_hr);
        let w_shutdown = Arc::clone(&shutdown);

        let thread = thread::Builder::new()
            .name("akl-uia-sta".to_owned())
            .spawn(move || {
                // SAFETY: Freshly spawned dedicated thread initializing STA COM once; we balance
                // with `CoUninitialize` only when `CoInitializeEx` returned `S_OK` or `S_FALSE`.
                let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                let com_initialized = hr.is_ok();

                let automation: Option<IUIAutomation> = if com_initialized {
                    // SAFETY: STA COM is initialized on this thread; instantiates standard UIA.
                    match unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) } {
                        Ok(u) => Some(u),
                        Err(e) => {
                            w_hr.store(e.code().0, Ordering::Release);
                            None
                        }
                    }
                } else {
                    w_hr.store(hr.0, Ordering::Release);
                    None
                };

                let mut last_processed_gen: u64 = 0;

                loop {
                    if w_shutdown.load(Ordering::Acquire) {
                        break;
                    }

                    // Handle at most one queued `pwhint` bounds request per loop tick so neither
                    // bounds queries nor focus checks can starve each other.
                    if let Ok(req) = bounds_rx.try_recv() {
                        let bounds = automation.as_ref().and_then(query_focused_bounds_uia);
                        let _ = req.reply_tx.send(bounds);
                    }

                    let pending_gen = w_gen.load(Ordering::Acquire);
                    if pending_gen > last_processed_gen {
                        let hwnd = w_hwnd.load(Ordering::Acquire);
                        if let Some(ref uia) = automation {
                            check_focused_element(
                                uia,
                                &safety,
                                &w_hr,
                                hwnd,
                                pending_gen,
                                &w_shutdown,
                                &w_gen,
                                &wake_rx,
                            );
                        }
                        // If UIA init failed or element query returned Err, state remains
                        // fail-closed `Pending` (protected, `pwhint` hidden).
                        last_processed_gen = pending_gen;
                        continue;
                    }

                    select! {
                        recv(wake_rx) -> msg => {
                            if msg.is_err() {
                                break;
                            }
                        }
                        recv(bounds_rx) -> msg => {
                            match msg {
                                Ok(req) => {
                                    let bounds = automation.as_ref().and_then(query_focused_bounds_uia);
                                    let _ = req.reply_tx.send(bounds);
                                }
                                Err(_) => break,
                            }
                        }
                    }
                }

                // Release COM interface before `CoUninitialize`.
                drop(automation);
                if com_initialized {
                    // SAFETY: Balanced with successful `CoInitializeEx` on this exact thread.
                    unsafe { CoUninitialize() };
                }
                let _ = done_tx.try_send(());
            })
            .ok();

        Self {
            latest_hwnd,
            latest_gen,
            last_hr,
            shutdown,
            wake_tx,
            bounds_tx,
            done_rx,
            thread,
        }
    }

    /// Returns the last Win32/COM `HRESULT` observed by the STA UIA worker (`0` = `S_OK`).
    #[inline]
    pub fn last_hr(&self) -> i32 {
        self.last_hr.load(Ordering::Acquire)
    }

    /// Requests an asynchronous UIA safety check for generation `generation`.
    /// Non-blocking and coalescing: rapid focus changes always advance to the newest generation.
    pub fn request_check(&self, hwnd: isize, generation: u64) {
        self.latest_hwnd.store(hwnd, Ordering::Release);
        self.latest_gen.fetch_max(generation, Ordering::AcqRel);
        let _ = self.wake_tx.try_send(());
    }

    /// Queries the focused element's bounding rectangle `(left, top, right, bottom)` for `pwhint`
    /// fallback placement when caret coordinates are unavailable. Bounded timeout prevents stalls.
    pub fn query_focus_bounds(&self, _hwnd: isize) -> Option<(i32, i32, i32, i32)> {
        if self.shutdown.load(Ordering::Acquire) {
            return None;
        }
        let (reply_tx, reply_rx) = bounded(1);
        self.bounds_tx.try_send(BoundsRequest { reply_tx }).ok()?;
        reply_rx.recv_timeout(BOUNDS_TIMEOUT).ok().flatten()
    }
}

impl Drop for UiaWorkerHandle {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        let _ = self.wake_tx.try_send(());
        if let Some(handle) = self.thread.take() {
            if self.done_rx.recv_timeout(JOIN_TIMEOUT).is_ok() {
                let _ = handle.join();
            }
            // If an unresponsive target app hung UIA past JOIN_TIMEOUT, detach instead of
            // blocking process shutdown indefinitely.
        }
    }
}

/// Waits up to `delay`, waking immediately if `shutdown` is set or `latest_gen` advances past
/// `target_gen`. Ignores stale wakeup tokens left in `wake_rx` from `target_gen` itself.
/// Returns `true` when interrupted (superseded or shutting down).
fn wait_interruptible(
    wake_rx: &Receiver<()>,
    delay: Duration,
    shutdown: &AtomicBool,
    latest_gen: &AtomicU64,
    target_gen: u64,
) -> bool {
    let deadline = Instant::now() + delay;
    loop {
        if shutdown.load(Ordering::Acquire) || latest_gen.load(Ordering::Acquire) != target_gen {
            return true;
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return shutdown.load(Ordering::Acquire)
                || latest_gen.load(Ordering::Acquire) != target_gen;
        };
        match wake_rx.recv_timeout(remaining) {
            Ok(()) => continue,
            Err(RecvTimeoutError::Timeout) => {
                return shutdown.load(Ordering::Acquire)
                    || latest_gen.load(Ordering::Acquire) != target_gen;
            }
            Err(RecvTimeoutError::Disconnected) => return true,
        }
    }
}

fn check_focused_element(
    uia: &IUIAutomation,
    safety: &FocusSafetyState,
    last_hr: &AtomicI32,
    hwnd: isize,
    target_gen: u64,
    shutdown: &AtomicBool,
    latest_gen: &AtomicU64,
    wake_rx: &Receiver<()>,
) {
    // Pre-dispatch hook triggers (`WM_LBUTTONDOWN` / `Tab` / `Enter`) pass `hwnd == 0` before the
    // target window has processed the focus change. Wait briefly via interruptible `recv_timeout`
    // so an arriving `EVENT_OBJECT_FOCUS` / `EVENT_SYSTEM_FOREGROUND` supersedes immediately.
    if hwnd == 0
        && wait_interruptible(
            wake_rx,
            PRE_DISPATCH_SETTLE_DELAY,
            shutdown,
            latest_gen,
            target_gen,
        )
    {
        return;
    }

    for attempt in 0..2u8 {
        if shutdown.load(Ordering::Acquire) || latest_gen.load(Ordering::Acquire) != target_gen {
            return;
        }
        match inspect_focused_flags(uia) {
            Ok((is_password, is_xterm)) => {
                last_hr.store(0, Ordering::Release);
                let flag = if is_password {
                    PasswordFlag::Password
                } else {
                    PasswordFlag::Safe
                };
                safety.set_resolved(target_gen, flag, is_xterm);
                return;
            }
            Err(hr) if attempt == 0 => {
                last_hr.store(hr, Ordering::Release);
                // Brief interruptible retry handles WinUI3/Electron focus-settlement races.
                if wait_interruptible(wake_rx, RETRY_DELAY, shutdown, latest_gen, target_gen) {
                    return;
                }
            }
            Err(hr) => {
                last_hr.store(hr, Ordering::Release);
                // Leave fail-closed `Pending` so protected fields stay guarded without falsely
                // flashing `pwhint`.
                return;
            }
        }
    }
}

fn inspect_focused_flags(uia: &IUIAutomation) -> Result<(bool, bool), i32> {
    // SAFETY: `uia` is a valid STA `IUIAutomation` owned exclusively by this worker thread.
    // We query ONLY `UIA_IsPasswordPropertyId` and `UIA_ClassNamePropertyId` (never ValuePattern
    // or TextPattern text).
    let element = unsafe { uia.GetFocusedElement() }.map_err(|e| e.code().0)?;
    let is_password = unsafe { element.CurrentIsPassword() }
        .map_err(|e| e.code().0)?
        .as_bool();
    let is_xterm = unsafe { element.CurrentClassName().ok() }
        .map(|bstr| eq_utf16_ascii_case(&bstr, XTERM_CLASS))
        .unwrap_or(false);
    Ok((is_password, is_xterm))
}

fn query_focused_bounds_uia(uia: &IUIAutomation) -> Option<(i32, i32, i32, i32)> {
    // SAFETY: `uia` is a valid STA `IUIAutomation` owned exclusively by this worker thread.
    // Queries ONLY `BoundingRectangle`.
    let element = unsafe { uia.GetFocusedElement().ok()? };
    let rect = unsafe { element.CurrentBoundingRectangle().ok()? };
    if rect.right > rect.left && rect.bottom > rect.top {
        Some((rect.left, rect.top, rect.right, rect.bottom))
    } else {
        None
    }
}

#[inline]
fn eq_utf16_ascii_case(wide: &[u16], ascii: &str) -> bool {
    let bytes = ascii.as_bytes();
    if wide.len() != bytes.len() {
        return false;
    }
    wide.iter()
        .zip(bytes.iter())
        .all(|(&w, &b)| w <= 0x7F && (w as u8).eq_ignore_ascii_case(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_eq_utf16_ascii_case_matches_xterm_without_alloc() {
        let exact: Vec<u16> = "xterm-helper-textarea".encode_utf16().collect();
        let mixed: Vec<u16> = "XTerm-Helper-Textarea".encode_utf16().collect();
        let other: Vec<u16> = "Edit".encode_utf16().collect();
        assert!(eq_utf16_ascii_case(&exact, XTERM_CLASS));
        assert!(eq_utf16_ascii_case(&mixed, XTERM_CLASS));
        assert!(!eq_utf16_ascii_case(&other, XTERM_CLASS));
    }

    #[test]
    fn test_uia_worker_starts_and_drops_cleanly() {
        let safety = Arc::new(FocusSafetyState::new());
        let handle = UiaWorkerHandle::new(Arc::clone(&safety));
        let generation = safety.mark_pending_focus_change();
        handle.request_check(0, generation);
        drop(handle);
    }

    #[test]
    fn test_wait_interruptible_wakes_immediately_on_gen_bump_and_ignores_stale_token() {
        let (wake_tx, wake_rx) = bounded::<()>(1);
        let shutdown = Arc::new(AtomicBool::new(false));
        let latest_gen = Arc::new(AtomicU64::new(5));

        // A stale wakeup token for the same generation must NOT cancel the settle window early.
        let _ = wake_tx.try_send(());
        let t0 = Instant::now();
        let interrupted = wait_interruptible(
            &wake_rx,
            Duration::from_millis(20),
            &shutdown,
            &latest_gen,
            5,
        );
        assert!(!interrupted);
        assert!(t0.elapsed() >= Duration::from_millis(12));

        // A newer generation arriving mid-wait wakes immediately instead of blocking 500 ms.
        let gen_clone = Arc::clone(&latest_gen);
        let tx_clone = wake_tx.clone();
        let notifier = thread::spawn(move || {
            thread::sleep(Duration::from_millis(15));
            gen_clone.store(6, Ordering::Release);
            let _ = tx_clone.try_send(());
        });
        let t1 = Instant::now();
        let interrupted = wait_interruptible(
            &wake_rx,
            Duration::from_millis(500),
            &shutdown,
            &latest_gen,
            5,
        );
        notifier.join().unwrap();
        assert!(interrupted);
        assert!(t1.elapsed() < Duration::from_millis(250));
    }
}
