use crate::safety::{FocusSafetyState, PasswordFlag};
use crossbeam_channel::{bounded, select, Sender};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};

const BOUNDS_QUEUE_CAP: usize = 4;
const BOUNDS_TIMEOUT: Duration = Duration::from_millis(120);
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
        let shutdown = Arc::new(AtomicBool::new(false));
        let (wake_tx, wake_rx) = bounded::<()>(1);
        let (bounds_tx, bounds_rx) = bounded::<BoundsRequest>(BOUNDS_QUEUE_CAP);
        let (done_tx, done_rx) = bounded::<()>(1);

        let w_gen = Arc::clone(&latest_gen);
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
                    unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok() }
                } else {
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
                        if let Some(ref uia) = automation {
                            check_focused_element(uia, &safety, pending_gen, &w_shutdown, &w_gen);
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
            shutdown,
            wake_tx,
            bounds_tx,
            done_rx,
            thread,
        }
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

fn check_focused_element(
    uia: &IUIAutomation,
    safety: &FocusSafetyState,
    target_gen: u64,
    shutdown: &AtomicBool,
    latest_gen: &AtomicU64,
) {
    for attempt in 0..2u8 {
        if shutdown.load(Ordering::Acquire) || latest_gen.load(Ordering::Acquire) != target_gen {
            return;
        }
        match inspect_focused_flags(uia) {
            Some((is_password, is_xterm)) => {
                let flag = if is_password {
                    PasswordFlag::Password
                } else {
                    PasswordFlag::Safe
                };
                safety.set_resolved(target_gen, flag, is_xterm);
                return;
            }
            None if attempt == 0 => {
                // Brief retry handles WinUI3/Electron focus-settlement races.
                thread::sleep(RETRY_DELAY);
            }
            None => {
                // Leave fail-closed `Pending` so protected fields stay guarded without falsely
                // flashing `pwhint`.
                return;
            }
        }
    }
}

fn inspect_focused_flags(uia: &IUIAutomation) -> Option<(bool, bool)> {
    // SAFETY: `uia` is a valid STA `IUIAutomation` owned exclusively by this worker thread.
    // We query ONLY `UIA_IsPasswordPropertyId` and `UIA_ClassNamePropertyId` (never ValuePattern
    // or TextPattern text).
    let element = unsafe { uia.GetFocusedElement().ok()? };
    let is_password = unsafe { element.CurrentIsPassword().ok()? }.as_bool();
    let is_xterm = unsafe { element.CurrentClassName().ok() }
        .map(|bstr| eq_utf16_ascii_case(&bstr, XTERM_CLASS))
        .unwrap_or(false);
    Some((is_password, is_xterm))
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
}
