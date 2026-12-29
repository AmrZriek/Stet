//! Proof Workbench on-screen status display.
//!
//! A small, frameless, always-on-top tool window at the bottom-center of the work area
//! holding the pointer. It never takes focus, never appears in the taskbar and has no
//! editing, clipboard or undo authority: the page only renders the text it is given.
//!
//! Visual contract: the same flat `#181b20` app-bar surface, `#383e46` rule and
//! `stet-lockup.svg` wordmark used across the rest of the desktop UI, followed by a quiet
//! rule divider, a flat 7 px square status lamp and one regular-weight sans-serif message.
//! No colored edge stripe, glassy gradient or halo. The 40 px card is hugging its content
//! inside a 54 px logical window (`4 px / 10 px / 10 px` transparent shadow gutter); 160 ms
//! fade in, 2.5 s hold (4.5 s for warnings), 400 ms fade out. A `Loading` message stays visible until replaced.
//! A replacement bumps a sequence number, so a dismissal timer started by an older message
//! can never hide a newer one.
//!
//! The host declares this module and gives the `osd` window event capability.
//! Its local page loads external scripts/styles under the existing self-only CSP.
//!
//! [`show`] reports setup errors immediately and calls its fallback asynchronously if the
//! page never acknowledges the message. Rendering never holds the operation worker.

use serde_json::{Value, json};
use std::{
    sync::{
        Mutex, MutexGuard, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tauri::{
    AppHandle, Emitter, Listener, LogicalSize, Manager, PhysicalPosition, PhysicalRect, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, webview::PageLoadEvent,
};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

/// Label of the dedicated status window.
pub const OSD_WINDOW_LABEL: &str = "osd";
/// Event carrying `{ seq, kind, message }` to the status page.
pub const OSD_EVENT: &str = "stet://osd";
/// Handshake emitted by the page after its listener is registered.
pub const OSD_READY_EVENT: &str = "stet://osd-ready";
pub const OSD_APPLIED_EVENT: &str = "stet://osd-applied";

const FADE_IN_MS: u64 = 160;
const HOLD_MS: u64 = 2500;
const WARNING_HOLD_MS: u64 = 4500;
const FADE_OUT_MS: u64 = 400;
/// A loading message with no page to render it must not leave an invisible topmost window.
const PAGE_LOAD_WATCHDOG_MS: u64 = 5000;

/// 40 px card matching `#app-bar` plus 4 px top / 10 px bottom transparent shadow gutter.
const WINDOW_HEIGHT: f64 = 54.0;
const BOTTOM_GAP: f64 = 52.0;
const MIN_WIDTH: f64 = 196.0;
const MAX_WIDTH: f64 = 720.0;
/// Transparent shadow gutter (20 px) plus card borders, padding, lockup, divider,
/// gaps and status lamp at 1x: 161.27 px measured in Chromium; keep 0.73 px headroom.
const FIXED_CHROME_WIDTH: f64 = 162.0;

/// The three V1 states plus `Info` for guidance and empty-selection hints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsdKind {
    /// Amber dot; remains until replaced.
    ///
    /// Only a progress card owned by the worker may use this kind: the settle that ends its
    /// operation replaces it, and that settle's tidy-up clears it. A state report such as
    /// "busy" must own its dismissal instead, because the state can end before the card is
    /// shown and nothing would then replace a sticky one.
    Loading,
    /// Green dot; auto-dismisses.
    Success,
    /// Red dot; auto-dismisses after a longer readable hold.
    Warning,
    /// Blue dot; auto-dismisses.
    Info,
}

impl OsdKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Loading => "loading",
            Self::Success => "success",
            Self::Warning => "warning",
            Self::Info => "info",
        }
    }

    /// Only loading is sticky; every settled result fades out after its hold window.
    pub fn auto_dismisses(self) -> bool {
        !matches!(self, Self::Loading)
    }

    /// Total time before hiding the native OSD window. Warnings hold longer so the user
    /// has time to shift gaze from their editor and read a refusal or failure message.
    pub fn dismiss_after_ms(self) -> u64 {
        let hold = match self {
            Self::Warning => WARNING_HOLD_MS,
            _ => HOLD_MS,
        };
        // Keep a 100 ms buffer so the CSS fade-out finishes before the native window hides.
        FADE_IN_MS + hold + FADE_OUT_MS + 100
    }
}

impl std::fmt::Display for OsdKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A failure to create, position or update the status surface.
///
/// Callers must surface a visible fallback (for example the existing status line) when
/// this is returned. The OSD is an enhancement, never the only evidence of an outcome.
#[derive(Debug)]
pub enum OsdError {
    /// No monitor could be identified for the pointer.
    NoMonitor,
    /// The status window could not be created, positioned, sized or shown.
    Window(tauri::Error),
    /// The status payload could not be delivered to the page.
    Event(tauri::Error),
}

impl std::fmt::Display for OsdError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoMonitor => {
                formatter.write_str("no monitor is available for the status display")
            }
            Self::Window(error) => write!(formatter, "status window unavailable: {error}"),
            Self::Event(error) => {
                write!(formatter, "status message could not be delivered: {error}")
            }
        }
    }
}

impl std::error::Error for OsdError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NoMonitor => None,
            Self::Window(error) | Self::Event(error) => Some(error),
        }
    }
}

/// Monotonic message generation shared by consecutive `show` calls and their timers.
#[derive(Debug)]
pub(crate) struct Sequence(AtomicU64);

impl Sequence {
    pub(crate) const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    pub(crate) fn next(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub(crate) fn is_current(&self, sequence: u64) -> bool {
        self.0.load(Ordering::SeqCst) == sequence
    }
}

static SEQUENCE: Sequence = Sequence::new();
/// Serializes `show`/`hide` with the check-and-hide step of an older dismissal timer.
static DISMISS_GATE: Mutex<()> = Mutex::new(());
/// Latest payload, replayed when the page (re)loads and signals readiness.
static CURRENT: Mutex<Option<Value>> = Mutex::new(None);
static APPLIED: AtomicU64 = AtomicU64::new(0);
static APPLIED_CHANGED: Notify = Notify::const_new();
static TIMER: Mutex<Option<CancellationToken>> = Mutex::new(None);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Placement {
    pub(crate) position: PhysicalPosition<i32>,
    /// Logical (DPI-independent) card size.
    ///
    /// The size must stay logical. Windows sends `WM_DPICHANGED` when the window crosses
    /// onto a display with a different factor, and tao answers it by re-deriving the inner
    /// size from the *physical* one — old factor up to logical, new factor back down — so a
    /// physical size chosen for the target display is scaled twice. Measured on the owner's
    /// 100% → 150% pair: a 330×66 card read 497×100 (1.5×, plus the frame offset). The
    /// re-derivation only runs while "Show window contents while dragging" is enabled; with
    /// it off tao keeps the physical size instead, which the position-before-size ordering
    /// in `show` covers. A logical size is the value that survives either branch.
    pub(crate) size: LogicalSize<f64>,
}

/// Show `message`, replacing any current status and resetting its dismissal timer.
///
/// A `Loading` message remains until another `show` or [`hide`] call. This function never
/// focuses the status window and never touches the clipboard or the focused document.
///
/// Call this from the worker/command side, not from the Tauri event-loop thread: creating
/// the first webview window is a blocking runtime operation.
#[cfg(windows)]
fn is_fullscreen_suppressed(kind: OsdKind) -> bool {
    if !matches!(kind, OsdKind::Info | OsdKind::Success) {
        return false;
    }
    const QUNS_RUNNING_D3D_FULL_SCREEN: i32 = 3;
    const QUNS_PRESENTATION_MODE: i32 = 4;
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHQueryUserNotificationState(pquns: *mut i32) -> i32;
    }
    let mut state: i32 = 0;
    let hr = unsafe { SHQueryUserNotificationState(&mut state) };
    hr >= 0 && matches!(state, QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
}

#[cfg(not(windows))]
fn is_fullscreen_suppressed(_kind: OsdKind) -> bool {
    false
}

pub fn show(
    app: &AppHandle,
    message: &str,
    kind: OsdKind,
    on_not_rendered: impl FnOnce() + Send + 'static,
) -> Result<(), OsdError> {
    // Hold the gate across generation, delivery and show. A dismissal timer therefore
    // either hides the previous message before this call starts or observes a stale
    // sequence and does nothing; it can never hide this newer message.
    let _gate = lock_gate();
    if is_fullscreen_suppressed(kind) {
        SEQUENCE.next();
        cancel_timer();
        *lock_current() = None;
        if let Some(window) = app.get_webview_window(OSD_WINDOW_LABEL) {
            let _ = window.hide();
        }
        return Ok(());
    }
    let sequence = SEQUENCE.next();
    cancel_timer();
    ensure_ready_listener(app);
    let window = ensure_window(app, message)?;
    let placement = place(app, message)?;

    // Position first, then size. Moving the window is what makes Windows send
    // `WM_DPICHANGED`, and tao answers that by resizing the window itself; a size applied
    // after the move is the one the owner sees, and tao converts it with the scale factor it
    // has just updated.
    window
        .set_position(placement.position)
        .map_err(OsdError::Window)?;
    window.set_size(placement.size).map_err(OsdError::Window)?;
    // Re-assert the focus contract on every show, even if another surface changed it.
    window.set_focusable(false).map_err(OsdError::Window)?;
    window.set_always_on_top(true).map_err(OsdError::Window)?;

    let payload = payload(sequence, message, kind);
    *lock_current() = Some(payload.clone());
    if let Err(error) = window.emit_to(OSD_WINDOW_LABEL, OSD_EVENT, payload) {
        *lock_current() = None;
        let _ = window.hide();
        return Err(OsdError::Event(error));
    }
    // `focusable(false)` makes this a SW_SHOWNOACTIVATE-equivalent show on Windows.
    if let Err(error) = window.show() {
        *lock_current() = None;
        let _ = window.hide();
        return Err(OsdError::Window(error));
    }
    let cancel = CancellationToken::new();
    *TIMER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(cancel.clone());
    tauri::async_runtime::spawn(async move {
        tokio::select! {
            _ = cancel.cancelled() => {},
            _ = async {
                let rendered = wait_for_applied(&APPLIED, &APPLIED_CHANGED, sequence,
                    Duration::from_millis(PAGE_LOAD_WATCHDOG_MS)).await;
                if rendered && !kind.auto_dismisses() {
                    return;
                }
                if rendered {
                    tokio::time::sleep(Duration::from_millis(kind.dismiss_after_ms())).await;
                }
                let gate = lock_gate();
                if !SEQUENCE.is_current(sequence) {
                    return;
                }
                let _ = window.hide();
                *lock_current() = None;
                // Serialize the fallback with a newer show so an expired status cannot
                // reopen the main window after that newer message has taken over.
                if !rendered {
                    on_not_rendered();
                }
                drop(gate);
            } => {},
        }
    });
    Ok(())
}

pub(crate) async fn wait_for_applied(
    applied: &AtomicU64,
    changed: &Notify,
    sequence: u64,
    budget: Duration,
) -> bool {
    tokio::time::timeout(budget, async {
        loop {
            let notified = changed.notified();
            if applied.load(Ordering::SeqCst) >= sequence {
                return;
            }
            notified.await;
        }
    })
    .await
    .is_ok()
}

pub(crate) fn record_applied(applied: &AtomicU64, changed: &Notify, sequence: u64) {
    applied.fetch_max(sequence, Ordering::SeqCst);
    changed.notify_waiters();
}

fn cancel_timer() {
    if let Some(timer) = TIMER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take()
    {
        timer.cancel();
    }
}

/// Whether a tidy-up may clear the current status. A loading status has no timer of its own
/// and must be cleared; every other kind is dismissed by its own timer and must be left alone.
pub(crate) fn clears_on_tidy(payload: &Option<Value>) -> bool {
    payload
        .as_ref()
        .map(|payload| payload["kind"] == "loading")
        .unwrap_or(true)
}

/// Hide only a status that has no dismissal of its own.
///
/// A `Loading` message stays until it is replaced, so a worker tidying up after an unrelated
/// operation must clear it. Every other kind owns its timer: cutting it short is how a
/// delivered silent-copy notice used to disappear before anyone could read it.
pub fn hide_transient(app: &AppHandle) -> Result<(), OsdError> {
    let _gate = lock_gate();
    if !clears_on_tidy(&lock_current()) {
        return Ok(());
    }
    SEQUENCE.next();
    cancel_timer();
    *lock_current() = None;
    if let Some(window) = app.get_webview_window(OSD_WINDOW_LABEL) {
        window.hide().map_err(OsdError::Window)?;
    }
    Ok(())
}

fn ensure_window(app: &AppHandle, message: &str) -> Result<WebviewWindow, OsdError> {
    if let Some(window) = app.get_webview_window(OSD_WINDOW_LABEL) {
        return Ok(window);
    }

    WebviewWindowBuilder::new(app, OSD_WINDOW_LABEL, WebviewUrl::App("osd.html".into()))
        .title("Stet status")
        .inner_size(estimated_width(message), WINDOW_HEIGHT)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .shadow(false)
        // The card itself must fade against the desktop; the window is invisible outside it.
        .transparent(true)
        .on_page_load(|window, payload| {
            // A reload replays the latest payload; the page ignores duplicate sequences.
            if matches!(payload.event(), PageLoadEvent::Finished) {
                emit_current(&window);
            }
        })
        .build()
        .map_err(OsdError::Window)
}

/// Once per app, answer the page's ready handshake with the latest payload. The listener
/// is global but the reply is targeted at the status window only.
fn ensure_ready_listener(app: &AppHandle) {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    if INSTALLED.get().is_some() {
        return;
    }
    let handle = app.clone();
    app.listen(OSD_APPLIED_EVENT, |event| {
        if let Ok(sequence) = serde_json::from_str::<u64>(event.payload()) {
            record_applied(&APPLIED, &APPLIED_CHANGED, sequence);
        }
    });
    app.listen(OSD_READY_EVENT, move |_| {
        if let Some(window) = handle.get_webview_window(OSD_WINDOW_LABEL) {
            emit_current(&window);
        }
    });
    let _ = INSTALLED.set(());
}

fn emit_current(window: &WebviewWindow) {
    let Some(payload) = lock_current().clone() else {
        return;
    };
    let _ = window.emit_to(OSD_WINDOW_LABEL, OSD_EVENT, payload);
}

fn place(app: &AppHandle, message: &str) -> Result<Placement, OsdError> {
    let monitor = target_monitor(app).ok_or(OsdError::NoMonitor)?;
    Ok(placement(
        *monitor.work_area(),
        monitor.scale_factor(),
        message,
    ))
}

/// The monitor under the pointer, then the primary monitor, then any monitor.
fn target_monitor(app: &AppHandle) -> Option<tauri::Monitor> {
    if let Ok(cursor) = app.cursor_position()
        && let Ok(Some(monitor)) = app.monitor_from_point(cursor.x, cursor.y)
    {
        return Some(monitor);
    }
    if let Ok(Some(monitor)) = app.primary_monitor() {
        return Some(monitor);
    }
    app.available_monitors()
        .ok()
        .and_then(|monitors| monitors.into_iter().next())
}

pub(crate) fn placement(
    work: PhysicalRect<i32, u32>,
    scale_factor: f64,
    message: &str,
) -> Placement {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    // The card is sized in logical units so it looks the same on every display; the work
    // area is physical, so it is converted only to bound the card on a small display.
    let work_logical_width = f64::from(work.size.width) / scale;
    let work_logical_height = f64::from(work.size.height) / scale;
    let size = LogicalSize::new(
        estimated_width(message).min(work_logical_width.max(1.0)),
        WINDOW_HEIGHT.min(work_logical_height.max(1.0)),
    );

    // Centring stays physical: the work area and the card's own origin are physical px.
    let window_width = ((size.width * scale).round().max(1.0) as u32).min(work.size.width.max(1));
    let window_height =
        ((size.height * scale).round().max(1.0) as u32).min(work.size.height.max(1));
    let gap = (BOTTOM_GAP * scale).round() as i32;

    let work_width = i32::try_from(work.size.width).unwrap_or(i32::MAX);
    let work_height = i32::try_from(work.size.height).unwrap_or(i32::MAX);
    let window_width = i32::try_from(window_width).unwrap_or(i32::MAX);
    let window_height = i32::try_from(window_height).unwrap_or(i32::MAX);

    let min_x = work.position.x;
    let max_x = min_x
        .saturating_add(work_width)
        .saturating_sub(window_width)
        .max(min_x);
    let centered = min_x.saturating_add((work_width.saturating_sub(window_width)) / 2);

    let min_y = work.position.y;
    let max_y = min_y
        .saturating_add(work_height)
        .saturating_sub(window_height)
        .max(min_y);
    let preferred_y = max_y.saturating_sub(gap);

    Placement {
        position: PhysicalPosition::new(
            centered.clamp(min_x, max_x),
            preferred_y.clamp(min_y, max_y),
        ),
        size,
    }
}

/// Conservative sans-serif estimate so the frameless window hugs short messages and
/// stops growing on long ones. The card itself hugs its content; the page ellipsizes
/// anything that still does not fit.
pub(crate) fn estimated_width(message: &str) -> f64 {
    let text: f64 = message.chars().map(estimated_advance).sum();
    (FIXED_CHROME_WIDTH + text).clamp(MIN_WIDTH, MAX_WIDTH)
}

/// Upper-bound Segoe UI 12.5 px advances measured in Chromium, rounded up so the
/// frameless window never clips a message before its own ellipsis at `MAX_WIDTH`.
/// The card itself hugs its content, so any small overestimate is invisible gutter.
fn estimated_advance(character: char) -> f64 {
    match character {
        '\t' => 28.0,
        ' ' => 3.8,
        'i' | 'j' | 'l' | 'I' | '.' | ',' | ':' | ';' | '\'' => 3.6,
        'f' | 'r' | 't' | 'J' => 4.8,
        's' => 5.7,
        'c' | 'x' | 'v' | 'y' | 'z' => 6.5,
        'm' => 11.2,
        'w' => 9.5,
        'M' | 'W' | '@' | '%' | '&' => 12.3,
        'A' | 'B' | 'D' | 'E' | 'F' | 'G' | 'H' | 'K' | 'N' | 'O' | 'P' | 'Q' | 'R' | 'U' => 9.8,
        'C' | 'L' | 'S' | 'T' | 'V' | 'X' | 'Y' | 'Z' => 8.2,
        '0'..='9' | '+' | '=' | '<' | '>' | '^' | '~' => 9.0,
        'a'..='z' => 7.8,
        character if character.is_ascii() => 9.0,
        '·' | '•' => 4.5,
        '…' | '—' | '–' => 11.0,
        '\u{0600}'..='\u{06FF}' => 8.5,
        _ => 15.0,
    }
}

pub(crate) fn payload(sequence: u64, message: &str, kind: OsdKind) -> Value {
    json!({
        "seq": sequence,
        "kind": kind.as_str(),
        "message": message,
    })
}

fn lock_gate() -> MutexGuard<'static, ()> {
    DISMISS_GATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn lock_current() -> MutexGuard<'static, Option<Value>> {
    CURRENT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tidy_up_clears_only_a_status_that_cannot_dismiss_itself() {
        assert!(clears_on_tidy(&None));
        assert!(clears_on_tidy(&Some(payload(
            1,
            "Correcting selection",
            OsdKind::Loading
        ))));
        // A notice carries its own timer. The worker used to hide the window on the way out,
        // which is why a delivered silent copy looked like nothing had happened at all.
        assert!(!clears_on_tidy(&Some(payload(
            2,
            "Copied the corrected text",
            OsdKind::Success
        ))));
        assert!(!clears_on_tidy(&Some(payload(
            3,
            "Silent mode copied nothing",
            OsdKind::Warning
        ))));
    }
}
