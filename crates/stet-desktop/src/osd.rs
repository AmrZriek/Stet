//! V1-style on-screen status display.
//!
//! A small, frameless, always-on-top tool window at the bottom-center of the work area
//! holding the pointer. It never takes focus, never appears in the taskbar and has no
//! editing, clipboard or undo authority: the page only renders the text it is given.
//!
//! Visual contract (from V1 `stet/ui/osd.py`): dark card, `STET` label, colored dot and
//! one short message; 160 ms fade in, 2.5 s hold, 400 ms fade out. A `Loading` message
//! stays visible until replaced. A replacement bumps a sequence number, so a dismissal
//! timer started by an older message can never hide a newer one.
//!
//! The host declares this module and gives the `osd` window event capability.
//! Its local page loads external scripts/styles under the existing self-only CSP.
//!
//! [`show`] returns an error when the surface cannot be created or updated. The caller
//! must then fall back to an already-visible status path; this module never fails silently.

use serde_json::{Value, json};
use std::{
    sync::{
        Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Emitter, Listener, Manager, PhysicalPosition, PhysicalRect, PhysicalSize,
    WebviewUrl, WebviewWindow, WebviewWindowBuilder, webview::PageLoadEvent,
};

/// Label of the dedicated status window.
pub const OSD_WINDOW_LABEL: &str = "osd";
/// Event carrying `{ seq, kind, message }` to the status page.
pub const OSD_EVENT: &str = "stet://osd";
/// Handshake emitted by the page after its listener is registered.
pub const OSD_READY_EVENT: &str = "stet://osd-ready";
pub const OSD_APPLIED_EVENT: &str = "stet://osd-applied";

const FADE_IN_MS: u64 = 160;
const HOLD_MS: u64 = 2500;
const FADE_OUT_MS: u64 = 400;
const DISMISS_AFTER_MS: u64 = FADE_IN_MS + HOLD_MS + FADE_OUT_MS;
/// How long a first-paint message may wait for the page before a fallback hide.
const PAGE_LOAD_GRACE_MS: u64 = 2000;
/// A loading message with no page to render it must not leave an invisible topmost window.
const PAGE_LOAD_WATCHDOG_MS: u64 = 5000;

const WINDOW_HEIGHT: f64 = 44.0;
const BOTTOM_GAP: f64 = 52.0;
const MIN_WIDTH: f64 = 220.0;
const MAX_WIDTH: f64 = 720.0;
/// Left/right padding, label and dot, at 1x.
const FIXED_CHROME_WIDTH: f64 = 100.0;
const MONO_ADVANCE: f64 = 7.4;
const WIDE_ADVANCE: f64 = 12.0;

/// The three V1 states plus `Info` for guidance and empty-selection hints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsdKind {
    /// Amber dot, pulsing; remains until replaced.
    Loading,
    /// Green dot; auto-dismisses.
    Success,
    /// Red dot; auto-dismisses.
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

    /// Only loading is sticky; every settled result fades out after the V1 hold.
    pub fn auto_dismisses(self) -> bool {
        !matches!(self, Self::Loading)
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
    NotRendered,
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
            Self::NotRendered => {
                formatter.write_str("the on-screen status did not acknowledge its message")
            }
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
            Self::NoMonitor | Self::NotRendered => None,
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
/// Set when the page has registered its listener; reset on navigation and new windows.
static PAGE_READY: AtomicBool = AtomicBool::new(false);
static APPLIED: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Placement {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// Show `message`, replacing any current status and resetting its dismissal timer.
///
/// A `Loading` message remains until another `show` or [`hide`] call. This function never
/// focuses the status window and never touches the clipboard or the focused document.
///
/// Call this from the worker/command side, not from the Tauri event-loop thread: creating
/// the first webview window is a blocking runtime operation.
pub fn show(app: &AppHandle, message: &str, kind: OsdKind) -> Result<(), OsdError> {
    // Hold the gate across generation, delivery and show. A dismissal timer therefore
    // either hides the previous message before this call starts or observes a stale
    // sequence and does nothing; it can never hide this newer message.
    let _gate = lock_gate();
    let sequence = SEQUENCE.next();
    ensure_ready_listener(app);
    let window = ensure_window(app, message)?;
    let placement = place(app, message)?;

    window
        .set_size(PhysicalSize::new(placement.width, placement.height))
        .map_err(OsdError::Window)?;
    window
        .set_position(PhysicalPosition::new(placement.x, placement.y))
        .map_err(OsdError::Window)?;
    // Re-assert the focus contract on every show, even if another surface changed it.
    window.set_focusable(false).map_err(OsdError::Window)?;
    window.set_always_on_top(true).map_err(OsdError::Window)?;

    let payload = payload(sequence, message, kind);
    *lock_current() = Some(payload.clone());
    window
        .emit_to(OSD_WINDOW_LABEL, OSD_EVENT, payload)
        .map_err(OsdError::Event)?;
    // `focusable(false)` makes this a SW_SHOWNOACTIVATE-equivalent show on Windows.
    window.show().map_err(OsdError::Window)?;
    // An emitted event alone does not prove the status page was ready to receive it.
    // The caller runs on the worker, leaving the event-loop free to acknowledge the DOM update.
    let deadline = Instant::now() + Duration::from_millis(PAGE_LOAD_WATCHDOG_MS);
    while APPLIED.load(Ordering::SeqCst) < sequence {
        if Instant::now() >= deadline {
            let _ = window.hide();
            *lock_current() = None;
            return Err(OsdError::NotRendered);
        }
        thread::sleep(Duration::from_millis(10));
    }

    if kind.auto_dismisses() {
        // If the page already has a listener the message is applied immediately and the
        // V1 clock starts now. On first paint the ready/load replay schedules the real
        // dismissal; this longer fallback only prevents a window that never renders from
        // lingering.
        let delay = if PAGE_READY.load(Ordering::SeqCst) {
            DISMISS_AFTER_MS
        } else {
            DISMISS_AFTER_MS + PAGE_LOAD_GRACE_MS
        };
        schedule_dismiss(app.clone(), sequence, delay);
    } else if !PAGE_READY.load(Ordering::SeqCst) {
        // Loading is sticky once rendered, but an unrendered loading state must not leave
        // an invisible always-on-top surface intercepting the work area.
        let app = app.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(PAGE_LOAD_WATCHDOG_MS));
            let _gate = lock_gate();
            if PAGE_READY.load(Ordering::SeqCst) || !SEQUENCE.is_current(sequence) {
                return;
            }
            if let Some(window) = app.get_webview_window(OSD_WINDOW_LABEL) {
                let _ = window.hide();
            }
        });
    }
    Ok(())
}

fn schedule_dismiss(app: AppHandle, sequence: u64, delay_ms: u64) {
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(delay_ms));
        let _gate = lock_gate();
        if !SEQUENCE.is_current(sequence) {
            return;
        }
        if let Some(window) = app.get_webview_window(OSD_WINDOW_LABEL) {
            // A failed hide is retried by the next show/hide; nothing is reported as
            // visible-only and no fallback is needed for a dismissal.
            let _ = window.hide();
        }
    });
}

/// Hide the status surface and supersede any pending dismissal timer.
pub fn hide(app: &AppHandle) -> Result<(), OsdError> {
    let _gate = lock_gate();
    // Bump even when the window is absent so an old timer cannot act later.
    SEQUENCE.next();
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

    PAGE_READY.store(false, Ordering::SeqCst);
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
            match payload.event() {
                PageLoadEvent::Started => PAGE_READY.store(false, Ordering::SeqCst),
                // Fallback for the ready handshake: a page load always replays the latest
                // payload. The sequence guard in the page makes a duplicate delivery harmless.
                PageLoadEvent::Finished => emit_current(&window),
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
            APPLIED.fetch_max(sequence, Ordering::SeqCst);
        }
    });
    app.listen(OSD_READY_EVENT, move |_| {
        PAGE_READY.store(true, Ordering::SeqCst);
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
    let sequence = payload["seq"].as_u64();
    let settled = payload["kind"].as_str() != Some(OsdKind::Loading.as_str());
    let _ = window.emit_to(OSD_WINDOW_LABEL, OSD_EVENT, payload);
    if settled && let Some(sequence) = sequence {
        // The page applies the payload synchronously in this event, so the V1 hold can
        // start here instead of when a hidden window was first requested.
        schedule_dismiss(window.app_handle().clone(), sequence, DISMISS_AFTER_MS);
    }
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
    let width =
        ((estimated_width(message) * scale).round().max(1.0) as u32).min(work.size.width.max(1));
    let height = ((WINDOW_HEIGHT * scale).round().max(1.0) as u32).min(work.size.height.max(1));
    let gap = (BOTTOM_GAP * scale).round() as i32;

    let work_width = i32::try_from(work.size.width).unwrap_or(i32::MAX);
    let work_height = i32::try_from(work.size.height).unwrap_or(i32::MAX);
    let window_width = i32::try_from(width).unwrap_or(i32::MAX);
    let window_height = i32::try_from(height).unwrap_or(i32::MAX);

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
        x: centered.clamp(min_x, max_x),
        y: preferred_y.clamp(min_y, max_y),
        width,
        height,
    }
}

/// Conservative monospace estimate so the frameless window hugs short messages and
/// stops growing on long ones. The page ellipsizes anything that still does not fit.
pub(crate) fn estimated_width(message: &str) -> f64 {
    let text: f64 = message
        .chars()
        .map(|character| match character {
            '\t' => MONO_ADVANCE * 4.0,
            character if character.is_ascii() => MONO_ADVANCE,
            _ => WIDE_ADVANCE,
        })
        .sum();
    (FIXED_CHROME_WIDTH + text).clamp(MIN_WIDTH, MAX_WIDTH)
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
