//! macOS native capture/replace backend.
//!
//! Uses the macOS Accessibility API (`AXUIElement`) for selection capture,
//! guarded replacement and read-back verification, `CGEvent` for the
//! clipboard-capture fallback chord and paste fallback, and `pbcopy`/`pbpaste`
//! for plain-text clipboard snapshots. The transaction invariants mirror the
//! Windows adapter: a target is single-use, replacement first re-verifies the
//! focused process and the live selected text, and `proof_consumed` is true
//! only after an insertion was attempted.

use serde_json::{Value, json};
use std::ffi::{c_char, c_void};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CFAllocatorRef = *const c_void;
type CFDictionaryRef = *const c_void;
type AXUIElementRef = *const c_void;
type AXValueRef = *const c_void;
type CGEventRef = *const c_void;
type CGEventSourceRef = *const c_void;

const CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const AX_VALUE_TYPE_CF_RANGE: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
struct CFRange {
    location: isize,
    length: isize,
}

#[allow(dead_code)]
#[repr(C)]
struct EventTypeSpec {
    event_class: u32,
    event_kind: u32,
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: CFTypeRef);
    fn CFGetTypeID(value: CFTypeRef) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFStringCreateWithCString(
        allocator: CFAllocatorRef,
        text: *const c_char,
        encoding: u32,
    ) -> CFStringRef;
    fn CFStringGetLength(string: CFStringRef) -> isize;
    fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
    fn CFStringGetCString(
        string: CFStringRef,
        buffer: *mut c_char,
        buffer_size: isize,
        encoding: u32,
    ) -> u8;
    fn CFDictionaryCreate(
        allocator: CFAllocatorRef,
        keys: *const *const c_void,
        values: *const *const c_void,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CFDictionaryRef;
    static kCFBooleanTrue: CFTypeRef;
    static kCFBooleanFalse: CFTypeRef;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> bool;
    fn AXUIElementCreateSystemWide() -> AXUIElementRef;
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementSetAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: CFTypeRef,
    ) -> i32;
    fn AXUIElementGetPid(element: AXUIElementRef, pid: *mut i32) -> i32;
    fn AXValueGetValue(value: AXValueRef, kind: u32, output: *mut c_void) -> bool;
    fn AXValueCreate(kind: u32, value: *const c_void) -> AXValueRef;
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

struct AutoreleasePool(*mut c_void);

impl AutoreleasePool {
    fn new() -> Self {
        Self(unsafe { objc_autoreleasePoolPush() })
    }
}

impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { objc_autoreleasePoolPop(self.0) };
        }
    }
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceCreate(state_id: i32) -> CGEventSourceRef;
    fn CGEventCreateKeyboardEvent(
        source: CGEventSourceRef,
        virtual_key: u16,
        key_down: bool,
    ) -> CGEventRef;
    fn CGEventSetFlags(event: CGEventRef, flags: u64);
    fn CGEventPost(tap: u32, event: CGEventRef);
}

const KEY_C: u16 = 8;
const KEY_V: u16 = 9;
const CG_FLAG_MASK_COMMAND: u64 = 1 << 20;

struct AxElement(AXUIElementRef);

impl AxElement {
    fn as_raw(&self) -> AXUIElementRef {
        self.0
    }
}

impl Drop for AxElement {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

fn cf_string(text: &str) -> Option<CFStringRef> {
    let c = std::ffi::CString::new(text).ok()?;
    let value =
        unsafe { CFStringCreateWithCString(std::ptr::null(), c.as_ptr(), CF_STRING_ENCODING_UTF8) };
    (!value.is_null()).then_some(value)
}

fn cf_string_to_rust(value: CFStringRef) -> Option<String> {
    if value.is_null() {
        return None;
    }
    unsafe {
        if CFGetTypeID(value) != CFStringGetTypeID() {
            return None;
        }
        let length = CFStringGetLength(value);
        let max = CFStringGetMaximumSizeForEncoding(length.max(0), CF_STRING_ENCODING_UTF8);
        if max <= 0 || max > 16 * 1024 * 1024 {
            return None;
        }
        let mut buffer = vec![0_u8; max as usize + 1];
        if CFStringGetCString(
            value,
            buffer.as_mut_ptr() as *mut c_char,
            buffer.len() as isize,
            CF_STRING_ENCODING_UTF8,
        ) == 0
        {
            return None;
        }
        let end = buffer
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(buffer.len());
        String::from_utf8(buffer[..end].to_vec()).ok()
    }
}

/// True when this process holds Accessibility permission (TCC). With `prompt`, the
/// normal macOS permission dialog is requested; TCC is never bypassed.
pub fn accessibility_trusted(prompt: bool) -> bool {
    unsafe {
        if !prompt {
            return AXIsProcessTrusted();
        }
        let key_c = cf_string("AXTrustedCheckOptionPrompt");
        let Some(key) = key_c else {
            return AXIsProcessTrusted();
        };
        let keys: [*const c_void; 1] = [key as *const c_void];
        let values: [*const c_void; 1] = [kCFBooleanTrue as *const c_void];
        let options = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &kCFTypeDictionaryKeyCallBacks as *const c_void,
            &kCFTypeDictionaryValueCallBacks as *const c_void,
        );
        CFRelease(key as CFTypeRef);
        if options.is_null() {
            return AXIsProcessTrusted();
        }
        let trusted = AXIsProcessTrustedWithOptions(options);
        CFRelease(options);
        trusted
    }
}

fn copy_attr(element: AXUIElementRef, attribute: &str) -> Option<CFTypeRef> {
    let attr = cf_string(attribute)?;
    let mut value: CFTypeRef = std::ptr::null();
    let error = unsafe { AXUIElementCopyAttributeValue(element, attr, &mut value) };
    unsafe { CFRelease(attr as CFTypeRef) };
    if error != 0 || value.is_null() {
        if !value.is_null() {
            unsafe { CFRelease(value) };
        }
        return None;
    }
    Some(value)
}

fn attr_string(element: AXUIElementRef, attribute: &str) -> Option<String> {
    let value = copy_attr(element, attribute)?;
    let text = cf_string_to_rust(value);
    unsafe { CFRelease(value) };
    text
}

fn set_attr_string(element: AXUIElementRef, attribute: &str, text: &str) -> bool {
    let (Some(attr), Some(value)) = (cf_string(attribute), cf_string(text)) else {
        return false;
    };
    let error = unsafe { AXUIElementSetAttributeValue(element, attr, value as CFTypeRef) };
    unsafe {
        CFRelease(attr as CFTypeRef);
        CFRelease(value as CFTypeRef);
    }
    error == 0
}

/// Set a CF-range valued Accessibility attribute such as `AXSelectedTextRange`.
fn set_attr_range(element: AXUIElementRef, attribute: &str, range: CFRange) -> bool {
    let Some(attr) = cf_string(attribute) else {
        return false;
    };
    let value = unsafe {
        AXValueCreate(
            AX_VALUE_TYPE_CF_RANGE,
            &range as *const CFRange as *const c_void,
        )
    };
    if value.is_null() {
        unsafe { CFRelease(attr as CFTypeRef) };
        return false;
    }
    let error = unsafe { AXUIElementSetAttributeValue(element, attr, value as CFTypeRef) };
    unsafe {
        CFRelease(attr as CFTypeRef);
        CFRelease(value as CFTypeRef);
    }
    error == 0
}

fn set_attr_boolean(element: AXUIElementRef, attribute: &str, value: bool) -> bool {
    let Some(attr) = cf_string(attribute) else {
        return false;
    };
    let raw = if value {
        unsafe { kCFBooleanTrue }
    } else {
        unsafe { kCFBooleanFalse }
    };
    let error = unsafe { AXUIElementSetAttributeValue(element, attr, raw) };
    unsafe { CFRelease(attr as CFTypeRef) };
    error == 0
}

/// Process id of the frontmost GUI application from NSWorkspace. Unlike the
/// system-wide Accessibility `AXFocusedApplication` query, this does not
/// depend on the frontmost application's accessibility server responding:
/// Chromium/Electron apps disable their accessibility tree until an assistive
/// client asks for it, which makes the system-wide query fail with
/// `kAXErrorCannotComplete`.
fn frontmost_application_pid() -> Option<i32> {
    let _pool = AutoreleasePool::new();
    unsafe {
        let class = objc_getClass(c"NSWorkspace".as_ptr());
        if class.is_null() {
            return None;
        }
        let send_object: extern "C" fn(*const c_void, *const c_void) -> *const c_void =
            std::mem::transmute::<*const (), _>(objc_msgSend as *const ());
        let shared = send_object(class, sel_registerName(c"sharedWorkspace".as_ptr()));
        if shared.is_null() {
            return None;
        }
        let frontmost = send_object(shared, sel_registerName(c"frontmostApplication".as_ptr()));
        if frontmost.is_null() {
            return None;
        }
        let send_i32: extern "C" fn(*const c_void, *const c_void) -> i32 =
            std::mem::transmute::<*const (), _>(objc_msgSend as *const ());
        let pid = send_i32(frontmost, sel_registerName(c"processIdentifier".as_ptr()));
        (pid > 0).then_some(pid)
    }
}

fn focused_app_pid() -> Option<i32> {
    if let Some(pid) = frontmost_application_pid() {
        return Some(pid);
    }
    let system = unsafe { AXUIElementCreateSystemWide() };
    if system.is_null() {
        ax_debug("focused_app_pid: AXUIElementCreateSystemWide returned null");
        return None;
    }
    let app = copy_attr(system, "AXFocusedApplication");
    unsafe { CFRelease(system) };
    let Some(app) = app else {
        ax_debug("focused_app_pid: AXFocusedApplication unavailable");
        return None;
    };
    let mut pid: i32 = 0;
    let error = unsafe { AXUIElementGetPid(app, &mut pid) };
    unsafe { CFRelease(app) };
    if error != 0 || pid <= 0 {
        ax_debug(&format!(
            "focused_app_pid: AXUIElementGetPid error={error} pid={pid}"
        ));
    }
    (error == 0 && pid > 0).then_some(pid)
}

/// Bring the captured application back to the front so the guarded replacement
/// targets the same focused control the owner selected. Focus restoration uses
/// the normal Accessibility `AXFrontmost` attribute and never bypasses TCC.
fn activate_pid(pid: i32) -> bool {
    if focused_app_pid() == Some(pid) {
        return true;
    }
    let app = unsafe { AXUIElementCreateApplication(pid) };
    if app.is_null() {
        return false;
    }
    let Some(attribute) = cf_string("AXFrontmost") else {
        unsafe { CFRelease(app) };
        return false;
    };
    let error = unsafe { AXUIElementSetAttributeValue(app, attribute, kCFBooleanTrue) };
    unsafe {
        CFRelease(attribute as CFTypeRef);
        CFRelease(app);
    }
    if error != 0 {
        return false;
    }
    for _ in 0..25 {
        if focused_app_pid() == Some(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    focused_app_pid() == Some(pid)
}

fn ax_debug(fields: &str) {
    if std::env::var_os("STET_AX_DEBUG").is_some() {
        eprintln!("[stet-ax] {fields}");
    }
}

fn focused_element() -> Option<AxElement> {
    // Prefer the frontmost application's own AX tree. Chromium/Electron apps expose
    // no focused element (and break system-wide queries) until an assistive client
    // activates their accessibility tree; setting AXManualAccessibility on the
    // application element asks for it through the documented Accessibility API.
    if let Some(pid) = focused_app_pid() {
        let app = unsafe { AXUIElementCreateApplication(pid) };
        if !app.is_null() {
            let mut requested = false;
            for attempt in 0..20 {
                if let Some(raw) = copy_attr(app, "AXFocusedUIElement") {
                    unsafe { CFRelease(app) };
                    return Some(AxElement(raw));
                }
                if !requested || attempt == 8 {
                    let enabled = set_attr_boolean(app, "AXManualAccessibility", true);
                    ax_debug(&format!(
                        "focused_element pid={pid}: requested AXManualAccessibility ok={enabled}"
                    ));
                    requested = true;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            unsafe { CFRelease(app) };
        }
    }
    let system = unsafe { AXUIElementCreateSystemWide() };
    if system.is_null() {
        return None;
    }
    let element = copy_attr(system, "AXFocusedUIElement");
    unsafe { CFRelease(system) };
    element.map(|raw| AxElement(raw))
}

fn selected_range(element: AXUIElementRef) -> Option<CFRange> {
    let value = copy_attr(element, "AXSelectedTextRange")?;
    let mut range = CFRange::default();
    let ok = unsafe {
        AXValueGetValue(
            value,
            AX_VALUE_TYPE_CF_RANGE,
            &mut range as *mut CFRange as *mut c_void,
        )
    };
    unsafe { CFRelease(value) };
    ok.then_some(range)
}

fn replace_in_utf16(haystack: &str, range: CFRange, replacement: &str) -> Option<String> {
    if range.location < 0 || range.length < 0 {
        return None;
    }
    let units: Vec<u16> = haystack.encode_utf16().collect();
    let start = range.location as usize;
    let end = start.checked_add(range.length as usize)?;
    if end > units.len() {
        return None;
    }
    let mut output: Vec<u16> = Vec::with_capacity(units.len() + replacement.len());
    output.extend_from_slice(&units[..start]);
    output.extend(replacement.encode_utf16());
    output.extend_from_slice(&units[end..]);
    String::from_utf16(&output).ok()
}

fn utf16_slice(text: &str, range: CFRange) -> Option<String> {
    if range.location < 0 || range.length < 0 {
        return None;
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let start = range.location as usize;
    let end = start.checked_add(range.length as usize)?;
    if end > units.len() {
        return None;
    }
    String::from_utf16(&units[start..end]).ok()
}

static EPOCH: OnceLock<Instant> = OnceLock::new();

/// Monotonic milliseconds since the process first asked for the clock. Shared
/// with native undo deadlines, mirroring the Windows uptime clock.
pub fn monotonic_ms() -> u64 {
    EPOCH
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

const UNDO_TTL_MS: u64 = 5 * 60 * 1000;

/// Atomic epoch counters shared between the pump/poller and the host.
#[derive(Debug, Default)]
pub struct NativeEpochs {
    focus: AtomicU64,
    input: AtomicU64,
}

impl NativeEpochs {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }
    pub fn focus(&self) -> u64 {
        self.focus.load(Ordering::SeqCst)
    }
    pub fn input(&self) -> u64 {
        self.input.load(Ordering::SeqCst)
    }
    pub fn activation(&self) -> u64 {
        self.input.fetch_add(1, Ordering::SeqCst) + 1
    }
}

/// Coarse focus snapshot compatible with the hotkey pump's origin hand-off.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FocusSnapshot {
    pub foreground_hwnd: u64,
    pub foreground_pid: u32,
    pub focus_hwnd: u64,
    pub focus_class: String,
}

impl FocusSnapshot {
    pub fn unknown() -> Self {
        Self {
            foreground_hwnd: 0,
            foreground_pid: 0,
            focus_hwnd: 0,
            focus_class: String::new(),
        }
    }
}

/// Current frontmost application identity (pid in both window slots).
pub fn poll_focus() -> Option<FocusSnapshot> {
    let pid = focused_app_pid()? as u32;
    Some(FocusSnapshot {
        foreground_hwnd: u64::from(pid),
        foreground_pid: pid,
        focus_hwnd: u64::from(pid),
        focus_class: "macos_ax".into(),
    })
}

#[derive(Clone, Default)]
pub struct Cancellation(Arc<std::sync::atomic::AtomicU8>);

impl Cancellation {
    pub fn cancel(&self) {
        let _ = self
            .0
            .compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst) == 1
    }
    fn claim_attempt(&self) -> bool {
        self.0
            .compare_exchange(0, 2, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureMethod {
    /// Accessibility selected-text attribute answered directly.
    Uia,
    /// Snapshot + Cmd+C + sentinel attribution fallback.
    ClipboardCapture,
}

impl CaptureMethod {
    pub fn code(self) -> &'static str {
        match self {
            Self::Uia => "uia",
            Self::ClipboardCapture => "clipboard_capture",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestoreDecision {
    Restore,
    SkipNewerCopy,
    DeferUnobserved,
}

struct UndoGrant {
    target: CapturedTarget,
    replacement: String,
    /// UTF-16 range of the inserted replacement in the post-replacement document.
    replacement_range: Option<CFRange>,
    /// Document contents (`AXValue`) observed immediately after the verified write.
    document_after: Option<String>,
    expires_at_ms: u64,
}

pub struct CapturedTarget {
    job: u64,
    original: String,
    captured_html: Option<String>,
    method: CaptureMethod,
    selection_proven: bool,
    control_type: String,
    class_name: String,
    pid: i32,
    consumed: bool,
}

impl CapturedTarget {
    pub fn original(&self) -> &str {
        &self.original
    }
    pub fn job_id(&self) -> u64 {
        self.job
    }
    pub fn capture_method(&self) -> CaptureMethod {
        self.method
    }
    pub fn selection_proven(&self) -> bool {
        self.selection_proven
    }
    pub fn has_rich_html(&self) -> bool {
        self.captured_html.is_some()
    }
    pub fn control_type(&self) -> &str {
        &self.control_type
    }
    pub fn selection_units(&self) -> u64 {
        self.original.encode_utf16().count() as u64
    }
    pub fn provenance_summary(&self) -> Value {
        json!({
            "method": self.method.code(),
            "controlType": self.control_type,
            "className": self.class_name,
            "replaceable": true,
            "selectionVerified": self.selection_proven,
            "verificationMode": if self.selection_proven { "accessibility_readback" } else { "window_only" },
            "selectionUnits": self.selection_units(),
            "richHtmlCaptured": self.captured_html.is_some(),
            "platform": "macos",
        })
    }
}

#[derive(Debug, Clone)]
pub struct Delivery {
    pub outcome: String,
    pub clipboard: String,
    pub inserted_events: usize,
    pub receipt: bool,
    pub proof_consumed: bool,
    pub undo_available: bool,
    pub undo_copy_original: bool,
    pub partial_clipboard_restore: bool,
}

impl Delivery {
    pub fn inserted_nothing(&self) -> bool {
        self.inserted_events == 0
    }
}

fn refused(code: &str) -> Delivery {
    Delivery {
        outcome: format!("refused({code})"),
        clipboard: "untouched".into(),
        inserted_events: 0,
        receipt: false,
        proof_consumed: false,
        undo_available: false,
        undo_copy_original: true,
        partial_clipboard_restore: false,
    }
}

// ---------------------------------------------------------------------------
// Plain-text clipboard helpers (pbcopy / pbpaste)
// ---------------------------------------------------------------------------

pub fn pbpaste() -> Option<String> {
    let output = Command::new("/usr/bin/pbpaste").output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

pub fn pbcopy(text: &str) -> Result<(), String> {
    let mut child = Command::new("/usr/bin/pbcopy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("Clipboard helper unavailable: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|error| format!("Clipboard write failed: {error}"))?;
    }
    let status = child
        .wait()
        .map_err(|error| format!("Clipboard write failed: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("Clipboard write failed".into())
    }
}

/// Explicit user copy intentionally becomes the current clipboard.
pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    pbcopy(text)
}

fn send_command_key(keycode: u16) {
    unsafe {
        let source = CGEventSourceCreate(1);
        for down in [true, false] {
            let event = CGEventCreateKeyboardEvent(source, keycode, down);
            if !event.is_null() {
                CGEventSetFlags(event, CG_FLAG_MASK_COMMAND);
                CGEventPost(0, event);
                CFRelease(event);
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        if !source.is_null() {
            CFRelease(source);
        }
    }
}

struct OwnedCfString(CFStringRef);

impl OwnedCfString {
    fn new(text: &str) -> Option<Self> {
        cf_string(text).map(Self)
    }

    fn as_raw(&self) -> CFStringRef {
        self.0
    }
}

impl Drop for OwnedCfString {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0 as CFTypeRef) };
        }
    }
}

/// Read `public.html` from the general `NSPasteboard` when present and bounded
/// at [`crate::rich_html::MAX_RICH_HTML_BYTES`].
fn pasteboard_html() -> Option<String> {
    let _pool = AutoreleasePool::new();
    let html_type = OwnedCfString::new("public.html")?;
    unsafe {
        let class = objc_getClass(c"NSPasteboard".as_ptr());
        if class.is_null() {
            return None;
        }
        let send_object: extern "C" fn(*const c_void, *const c_void) -> *const c_void =
            std::mem::transmute::<*const (), _>(objc_msgSend as *const ());
        let send_with_arg: extern "C" fn(
            *const c_void,
            *const c_void,
            *const c_void,
        ) -> *const c_void = std::mem::transmute::<*const (), _>(objc_msgSend as *const ());
        let pb = send_object(class, sel_registerName(c"generalPasteboard".as_ptr()));
        if pb.is_null() {
            return None;
        }
        let ns_str = send_with_arg(
            pb,
            sel_registerName(c"stringForType:".as_ptr()),
            html_type.as_raw() as *const c_void,
        );
        if ns_str.is_null() {
            return None;
        }
        cf_string_to_rust(ns_str as CFStringRef)
            .filter(|html| !html.is_empty() && html.len() <= crate::rich_html::MAX_RICH_HTML_BYTES)
    }
}

/// Publish both `public.utf8-plain-text` and patched `public.html` on the
/// general `NSPasteboard` (without stale editor-private formats).
fn pasteboard_write_text_and_html(text: &str, html: &str) -> Result<(), String> {
    let _pool = AutoreleasePool::new();
    let write_both = || -> Option<bool> {
        let plain_type = OwnedCfString::new("public.utf8-plain-text")?;
        let html_type = OwnedCfString::new("public.html")?;
        let ns_text = OwnedCfString::new(text)?;
        let ns_html = OwnedCfString::new(html)?;
        unsafe {
            let class = objc_getClass(c"NSPasteboard".as_ptr());
            if class.is_null() {
                return None;
            }
            let send_object: extern "C" fn(*const c_void, *const c_void) -> *const c_void =
                std::mem::transmute::<*const (), _>(objc_msgSend as *const ());
            let send_clear: extern "C" fn(*const c_void, *const c_void) -> isize =
                std::mem::transmute::<*const (), _>(objc_msgSend as *const ());
            let send_set: extern "C" fn(
                *const c_void,
                *const c_void,
                *const c_void,
                *const c_void,
            ) -> i8 = std::mem::transmute::<*const (), _>(objc_msgSend as *const ());
            let pb = send_object(class, sel_registerName(c"generalPasteboard".as_ptr()));
            if pb.is_null() {
                return None;
            }
            let _ = send_clear(pb, sel_registerName(c"clearContents".as_ptr()));
            let sel = sel_registerName(c"setString:forType:".as_ptr());
            let wrote_plain = send_set(
                pb,
                sel,
                ns_text.as_raw() as *const c_void,
                plain_type.as_raw() as *const c_void,
            ) != 0;
            let wrote_html = send_set(
                pb,
                sel,
                ns_html.as_raw() as *const c_void,
                html_type.as_raw() as *const c_void,
            ) != 0;
            Some(wrote_plain && wrote_html)
        }
    };
    if write_both() == Some(true) {
        Ok(())
    } else {
        pbcopy(text)
    }
}

/// Sentinel-attributed Cmd+C capture. Any clipboard change away from the
/// sentinel must have come from our copy chord. The prior plain-text snapshot
/// is restored only while the clipboard still holds what we published.
fn capture_via_clipboard() -> Result<(String, Option<String>), String> {
    let before = pbpaste();
    let sentinel = format!("stet-capture-{}-{}", std::process::id(), monotonic_ms());
    pbcopy(&sentinel)?;
    send_command_key(KEY_C);
    let deadline = Instant::now() + Duration::from_millis(700);
    let mut captured: Option<String> = None;
    let mut captured_html: Option<String> = None;
    while Instant::now() < deadline {
        if let Some(text) = pbpaste()
            && text != sentinel
        {
            captured_html = pasteboard_html();
            captured = Some(text);
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let current = pbpaste();
    let still_ours = matches!(current.as_deref(), Some(text) if text == sentinel || Some(text) == captured.as_deref());
    if still_ours {
        match before {
            Some(old) => {
                let _ = pbcopy(&old);
            }
            None => {
                let _ = pbcopy("");
            }
        }
    }
    captured
        .map(|text| (text, captured_html))
        .ok_or_else(|| "refused(empty) during capture".to_owned())
}

// ---------------------------------------------------------------------------
// Retained clipboard recovery
// ---------------------------------------------------------------------------

static RETAINED: Mutex<Option<String>> = Mutex::new(None);

/// An unresolved prior clipboard is retained in RAM. The host offers an
/// explicit recovery/keep-current choice before allowing another publication.
pub fn clipboard_recovery_available() -> bool {
    RETAINED.lock().is_ok_and(|slot| slot.is_some())
}

/// The macOS clipboard recovery path can always retry pbcopy, so a retained
/// prior clipboard is reported as restorable whenever it exists.
pub fn clipboard_recovery_state() -> (bool, bool) {
    let available = clipboard_recovery_available();
    (available, available)
}

pub fn restore_clipboard_recovery() -> Result<RestoreDecision, String> {
    let prior = RETAINED
        .lock()
        .map_err(|_| "Clipboard recovery unavailable".to_owned())?
        .clone();
    let Some(prior) = prior else {
        return Ok(RestoreDecision::SkipNewerCopy);
    };
    match pbcopy(&prior) {
        Ok(()) => {
            if let Ok(mut slot) = RETAINED.lock() {
                *slot = None;
            }
            Ok(RestoreDecision::Restore)
        }
        Err(error) => Err(error),
    }
}

pub fn keep_current_clipboard() -> bool {
    RETAINED
        .lock()
        .map(|mut slot| slot.take().is_some())
        .unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Native session
// ---------------------------------------------------------------------------

pub struct NativeSession {
    epochs: Arc<NativeEpochs>,
    undo: Option<UndoGrant>,
    replacement_check: Value,
    prompted_permission: bool,
}

impl NativeSession {
    /// `sidecar` is accepted for interface parity with Windows; the macOS
    /// backend runs in-process and has no helper executable.
    pub fn start(_sidecar: PathBuf) -> Result<Self, String> {
        Ok(Self {
            epochs: NativeEpochs::new(),
            undo: None,
            replacement_check: Value::Null,
            prompted_permission: false,
        })
    }

    pub fn epoch_recorder(&self) -> Arc<NativeEpochs> {
        Arc::clone(&self.epochs)
    }

    pub fn capture(&mut self, job: u64, trigger: u32) -> Result<CapturedTarget, String> {
        self.capture_from(job, trigger, None)
    }

    /// Capture the live selection from the foreground application. `origin` is
    /// the pid triple recorded by the hotkey pump; its pid must still be frontmost.
    pub fn capture_from(
        &mut self,
        job: u64,
        _trigger: u32,
        origin: Option<(u64, u32, u64)>,
    ) -> Result<CapturedTarget, String> {
        let frontmost =
            focused_app_pid().ok_or_else(|| "refused(target_lost) during capture".to_owned())?;
        ax_debug(&format!(
            "capture_from job={job} own_pid={} trusted={} origin={origin:?} frontmost={frontmost}",
            std::process::id(),
            accessibility_trusted(false),
        ));
        if frontmost == std::process::id() as i32 {
            return Err("refused(own_window) during capture".into());
        }
        if let Some((_, expected_pid, _)) = origin
            && expected_pid != 0
            && i32::try_from(expected_pid).ok() != Some(frontmost)
        {
            return Err("refused(shortcut_target_changed) during capture".into());
        }
        if !accessibility_trusted(!self.prompted_permission) {
            self.prompted_permission = true;
            return Err(
                "Stet needs Accessibility permission. Open System Settings → Privacy & Security → Device Control and Data Access (called Accessibility on older macOS), enable Stet, then press F9 again."
                    .into(),
            );
        }
        let element =
            focused_element().ok_or_else(|| "refused(unsupported) during capture".to_owned())?;
        let role = attr_string(element.as_raw(), "AXRole").unwrap_or_else(|| "AXUnknown".into());

        // Direct Accessibility read first.
        if let Some(text) = attr_string(element.as_raw(), "AXSelectedText") {
            if text.is_empty() {
                // Fall back to the clipboard chord only when the element is
                // editable; an empty answer on a non-editable control is empty.
                let (selected, captured_html) = capture_via_clipboard()?;
                if selected.is_empty() {
                    return Err("refused(empty) during capture".into());
                }
                self.undo = None;
                return Ok(CapturedTarget {
                    job,
                    original: selected,
                    captured_html,
                    method: CaptureMethod::ClipboardCapture,
                    selection_proven: false,
                    control_type: role.clone(),
                    class_name: "macos_ax".into(),
                    pid: frontmost,
                    consumed: false,
                });
            }
            self.undo = None;
            return Ok(CapturedTarget {
                job,
                original: text,
                captured_html: None,
                method: CaptureMethod::Uia,
                selection_proven: true,
                control_type: role,
                class_name: "macos_ax".into(),
                pid: frontmost,
                consumed: false,
            });
        }

        // Attribute absent: bounded clipboard fallback with sentinel attribution.
        drop(element);
        let (selected, captured_html) = capture_via_clipboard()?;
        if selected.is_empty() {
            return Err("refused(empty) during capture".into());
        }
        self.undo = None;
        Ok(CapturedTarget {
            job,
            original: selected,
            captured_html,
            method: CaptureMethod::ClipboardCapture,
            selection_proven: false,
            control_type: "AXUnknown".into(),
            class_name: "macos_ax".into(),
            pid: frontmost,
            consumed: false,
        })
    }

    pub fn replacement_check(&self) -> Value {
        self.replacement_check.clone()
    }

    /// Replace the live selection only after re-verifying the focused process
    /// and the exact selected text (double read). Returns a typed verdict.
    pub fn replace(
        &mut self,
        captured: &mut CapturedTarget,
        job_id: u64,
        text: &str,
        cancellation: &Cancellation,
    ) -> Delivery {
        if captured.job != job_id || captured.consumed {
            return Delivery {
                proof_consumed: captured.consumed,
                ..refused("stale_job")
            };
        }
        if cancellation.is_cancelled() {
            return Delivery {
                outcome: "cancelled".into(),
                ..refused("cancelled")
            };
        }
        if !accessibility_trusted(false) {
            return refused("denied");
        }
        // Focus moved to Stet's Review window when the owner clicked Replace.
        // Restore the captured editor as the frontmost application first, then
        // revalidate its process identity before any selection check or edit.
        if focused_app_pid() != Some(captured.pid) && !activate_pid(captured.pid) {
            return refused("shortcut_target_changed");
        }
        std::thread::sleep(Duration::from_millis(60));
        let frontmost = match focused_app_pid() {
            Some(pid) => pid,
            None => return refused("target_lost"),
        };
        if frontmost != captured.pid {
            return refused("shortcut_target_changed");
        }
        let element = match focused_element() {
            Some(element) => element,
            None => return refused("target_lost"),
        };
        if captured.selection_proven {
            // Double-read the live selection before any edit.
            let first = attr_string(element.as_raw(), "AXSelectedText");
            std::thread::sleep(Duration::from_millis(10));
            let second = attr_string(element.as_raw(), "AXSelectedText");
            match (first.as_deref(), second.as_deref()) {
                (Some(a), Some(b)) if a == captured.original && b == captured.original => {}
                (Some(a), Some(b)) if a == captured.original || b == captured.original => {
                    return refused("stale_original");
                }
                (Some(_), Some(_)) | (None, None) | (Some(_), None) | (None, Some(_)) => {
                    ax_debug(&format!(
                        "replace selection mismatch pid={} first={:?} second={:?} orig_len={}",
                        captured.pid,
                        first
                            .as_ref()
                            .map(|s| (s.encode_utf16().count(), s == &captured.original)),
                        second
                            .as_ref()
                            .map(|s| (s.encode_utf16().count(), s == &captured.original)),
                        captured.original.encode_utf16().count(),
                    ));
                    return refused("target_mismatch");
                }
            }
        } else if let Some(live) = attr_string(element.as_raw(), "AXSelectedText")
            && !live.is_empty()
            && live != captured.original
        {
            ax_debug(&format!(
                "replace clipboard-capture mismatch pid={} live_len={} orig_len={}",
                captured.pid,
                live.encode_utf16().count(),
                captured.original.encode_utf16().count(),
            ));
            return refused("target_mismatch");
        }
        if cancellation.is_cancelled() || !cancellation.claim_attempt() {
            return Delivery {
                outcome: "cancelled".into(),
                ..refused("cancelled")
            };
        }

        let value_before = attr_string(element.as_raw(), "AXValue");
        let range = selected_range(element.as_raw());

        // Attempt 1: Accessibility selected-text write (does not touch clipboard).
        // Skip directly to clipboard paste when capture had to use ClipboardCapture
        // because AXSelectedText was unavailable or empty in this target.
        let mut outcome = "unverified";
        let mut clipboard = "untouched";
        let partial_clipboard_restore = false;
        let mut inserted_events = 0_usize;
        captured.consumed = true;

        let written = if captured.selection_proven {
            set_attr_string(element.as_raw(), "AXSelectedText", text)
        } else {
            false
        };
        let mut ax_write_was_noop = false;
        if written {
            inserted_events = 1;
            std::thread::sleep(Duration::from_millis(25));
            let after_selected = attr_string(element.as_raw(), "AXSelectedText");
            let after_value = attr_string(element.as_raw(), "AXValue");
            if after_selected.as_deref() == Some(text) {
                outcome = "verified";
            } else if let (Some(before), Some(after), Some(range)) =
                (value_before.as_deref(), after_value.as_deref(), range)
                && replace_in_utf16(before, range, text).as_deref() == Some(after)
            {
                outcome = "verified";
            }
            if outcome != "verified" {
                // Some applications (Chromium/Electron web text areas) accept
                // AXSelectedText writes with kAXErrorSuccess as a silent no-op.
                // Only when the selection range and document are provably unchanged
                // may the clipboard paste fallback run; otherwise the write may have
                // edited something and a paste could double-apply.
                let range_after = selected_range(element.as_raw());
                let document_unchanged = match (value_before.as_deref(), after_value.as_deref()) {
                    (Some(before), Some(after)) => before == after,
                    (None, None) => true,
                    _ => false,
                };
                let selection_unchanged = match (after_selected.as_deref(), value_before.as_deref())
                {
                    (Some(selected), _) => selected == captured.original,
                    (None, Some(_)) => document_unchanged && range_after == range,
                    (None, None) => false,
                };
                ax_write_was_noop =
                    document_unchanged && range_after == range && selection_unchanged;
            }
            ax_debug(&format!(
                "replace pid={} role={:?} written={written} outcome={} noop={ax_write_was_noop} after_sel_len={:?} after_val_len={:?} before_val_len={:?} orig_len={} text_len={} sel_range={range:?}",
                captured.pid,
                captured.control_type,
                outcome,
                after_selected.as_ref().map(|s| s.encode_utf16().count()),
                after_value.as_ref().map(|s| s.encode_utf16().count()),
                value_before.as_ref().map(|s| s.encode_utf16().count()),
                captured.original.encode_utf16().count(),
                text.encode_utf16().count(),
            ));
        } else {
            ax_debug(&format!(
                "replace pid={} role={:?} AXSelectedText write failed (written=false) orig_len={} text_len={} sel_range={range:?}",
                captured.pid,
                captured.control_type,
                captured.original.encode_utf16().count(),
                text.encode_utf16().count(),
            ));
        }

        // Attempt 2: clipboard paste fallback with snapshot/restore. Runs when the
        // Accessibility write was refused (inserted_events == 0) or silently did
        // nothing (ax_write_was_noop).
        let mut rich_html_patched = false;
        if outcome != "verified" && (inserted_events == 0 || ax_write_was_noop) {
            let snapshot = pbpaste();
            let patched_html = captured.captured_html.as_deref().and_then(|raw_html| {
                crate::rich_html::patch_html_document(raw_html, &captured.original, text)
            });
            rich_html_patched = patched_html.is_some();
            let publish_result = match patched_html.as_deref() {
                Some(html) => pasteboard_write_text_and_html(text, html),
                None => pbcopy(text),
            };
            if publish_result.is_ok() {
                send_command_key(KEY_V);
                inserted_events = 1;
                std::thread::sleep(Duration::from_millis(120));
                let after_selected = attr_string(element.as_raw(), "AXSelectedText");
                let after_value = attr_string(element.as_raw(), "AXValue");
                ax_debug(&format!(
                    "replace-paste pid={} role={:?} after_sel_len={:?} after_val_len={:?} before_val_len={:?} orig_len={} text_len={} sel_range={:?} sel_unchanged={:?} rich_html_patched={rich_html_patched}",
                    captured.pid,
                    captured.control_type,
                    after_selected.as_ref().map(|s| s.encode_utf16().count()),
                    after_value.as_ref().map(|s| s.encode_utf16().count()),
                    value_before.as_ref().map(|s| s.encode_utf16().count()),
                    captured.original.encode_utf16().count(),
                    text.encode_utf16().count(),
                    range,
                    after_selected.as_deref() == Some(captured.original.as_str()),
                ));
                let document_provably_unchanged = value_before.is_some()
                    && after_value == value_before
                    && text != captured.original;
                if after_selected.as_deref() == Some(text) {
                    outcome = "verified";
                } else if let (Some(before), Some(after), Some(range)) =
                    (value_before.as_deref(), after_value.as_deref(), range)
                    && replace_in_utf16(before, range, text).as_deref() == Some(after)
                {
                    outcome = "verified";
                } else if (!captured.selection_proven
                    || captured.method == CaptureMethod::ClipboardCapture)
                    && after_selected.as_deref() != Some(captured.original.as_str())
                    && !document_provably_unchanged
                {
                    // Mirror Windows `applied` semantics when Accessibility
                    // readback is unavailable on a fallback-captured editor
                    // (e.g. Google Docs in Chrome/Safari) after Cmd+V ran.
                    outcome = "applied";
                }
                let current = pbpaste();
                if current.as_deref() == Some(text) || current == snapshot {
                    match snapshot {
                        Some(old) => match pbcopy(&old) {
                            Ok(()) => clipboard = "restored",
                            Err(_) => {
                                if let Ok(mut slot) = RETAINED.lock() {
                                    *slot = Some(old);
                                }
                                clipboard = "deferred_unobserved";
                            }
                        },
                        None => {
                            let _ = pbcopy("");
                            clipboard = "restored";
                        }
                    }
                } else {
                    clipboard = "newer_copy_preserved";
                }
            }
        }

        let verified = outcome == "verified";
        let settled = verified || outcome == "applied";
        if verified {
            let document_after = attr_string(element.as_raw(), "AXValue");
            let replacement_range = range.map(|range| CFRange {
                location: range.location,
                length: text.encode_utf16().count() as isize,
            });
            self.undo = Some(UndoGrant {
                target: CapturedTarget {
                    job: captured.job,
                    original: captured.original.clone(),
                    captured_html: None,
                    method: captured.method,
                    selection_proven: captured.selection_proven,
                    control_type: captured.control_type.clone(),
                    class_name: captured.class_name.clone(),
                    pid: captured.pid,
                    consumed: false,
                },
                replacement: text.to_owned(),
                replacement_range,
                document_after,
                expires_at_ms: monotonic_ms().saturating_add(UNDO_TTL_MS),
            });
        }
        self.replacement_check = json!({
            "path": "macos_accessibility",
            "job": job_id,
            "verified": verified,
            "applied": outcome == "applied",
            "rich_html_captured": captured.captured_html.is_some(),
            "rich_html_patched": rich_html_patched,
            "inserted_events": inserted_events,
            "clipboard": clipboard,
            "at_ms": monotonic_ms(),
        });
        Delivery {
            outcome: outcome.into(),
            clipboard: clipboard.into(),
            inserted_events,
            receipt: settled,
            proof_consumed: true,
            undo_available: verified,
            undo_copy_original: !settled,
            partial_clipboard_restore,
        }
    }

    pub fn clear_undo(&mut self) {
        self.undo = None;
    }

    pub fn undo_available(&self) -> bool {
        self.undo
            .as_ref()
            .is_some_and(|grant| monotonic_ms() <= grant.expires_at_ms)
    }

    pub fn undo_expires_at_ms(&self) -> Option<u64> {
        self.undo.as_ref().map(|grant| grant.expires_at_ms)
    }

    pub fn undo(&mut self, _captured: &CapturedTarget, cancellation: &Cancellation) -> Delivery {
        let stale = || {
            let mut delivery = refused("undo_stale_original");
            delivery.undo_copy_original = true;
            delivery
        };
        let Some(grant) = self.undo.take() else {
            let mut delivery = refused("undo_not_minted");
            delivery.undo_copy_original = true;
            return delivery;
        };
        if monotonic_ms() > grant.expires_at_ms {
            let mut delivery = refused("undo_not_minted");
            delivery.undo_copy_original = true;
            return delivery;
        }
        if !accessibility_trusted(false) {
            let mut delivery = refused("denied");
            delivery.undo_copy_original = true;
            return delivery;
        }
        if focused_app_pid() != Some(grant.target.pid) && !activate_pid(grant.target.pid) {
            return stale();
        }
        std::thread::sleep(Duration::from_millis(60));
        if focused_app_pid() != Some(grant.target.pid) {
            return stale();
        }
        let Some(element) = focused_element() else {
            return stale();
        };
        if cancellation.is_cancelled() || !cancellation.claim_attempt() {
            let mut delivery = refused("undo_not_minted");
            delivery.undo_copy_original = true;
            return delivery;
        }

        let document_before = attr_string(element.as_raw(), "AXValue");
        // When the control exposes its document, undo is bound to the exact
        // post-replacement document and the replaced range (mirroring the Windows
        // post-replacement grant) so an unrelated edit, or focus moving to another
        // control with different text, refuses instead of editing the wrong span.
        // A control without `AXValue` may only undo while the replacement is still
        // the live selection.
        let (range, expected_after) = match (
            grant.replacement_range,
            grant.document_after.as_deref(),
            document_before.as_deref(),
        ) {
            (Some(range), Some(after), Some(document)) => {
                if document != after
                    || utf16_slice(document, range).as_deref() != Some(grant.replacement.as_str())
                {
                    return stale();
                }
                let Some(expected) = replace_in_utf16(document, range, &grant.target.original)
                else {
                    return stale();
                };
                (range, Some(expected))
            }
            _ => {
                let live = attr_string(element.as_raw(), "AXSelectedText");
                if live.as_deref() != Some(grant.replacement.as_str()) {
                    return stale();
                }
                let Some(range) = selected_range(element.as_raw()) else {
                    return stale();
                };
                (range, None)
            }
        };

        if selected_range(element.as_raw()) != Some(range) {
            if !set_attr_range(element.as_raw(), "AXSelectedTextRange", range) {
                return stale();
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        if selected_range(element.as_raw()) != Some(range) {
            return stale();
        }
        if let Some(before) = document_before.as_deref()
            && attr_string(element.as_raw(), "AXValue").as_deref() != Some(before)
        {
            // The document changed while the range was being selected; do not write.
            return stale();
        }
        if let Some(replacement) = expected_after.as_ref().and_then(|_| {
            document_before
                .as_deref()
                .and_then(|before| utf16_slice(before, range))
        }) && replacement != grant.replacement
        {
            return stale();
        }

        let verify = || -> bool {
            let after_selected = attr_string(element.as_raw(), "AXSelectedText");
            let after_value = attr_string(element.as_raw(), "AXValue");
            match (expected_after.as_deref(), after_value.as_deref()) {
                (Some(expected), Some(after)) => after == expected,
                _ => {
                    after_selected.as_deref() == Some(grant.target.original.as_str())
                        || match (document_before.as_deref(), after_value.as_deref()) {
                            (Some(before), Some(after)) => {
                                replace_in_utf16(before, range, &grant.target.original).as_deref()
                                    == Some(after)
                            }
                            _ => false,
                        }
                }
            }
        };

        let mut verified = false;
        let mut clipboard = "untouched";
        let mut inserted_events = 0_usize;
        let written = set_attr_string(element.as_raw(), "AXSelectedText", &grant.target.original);
        let mut ax_write_was_noop = false;
        if written {
            inserted_events = 1;
            std::thread::sleep(Duration::from_millis(25));
            verified = verify();
            if !verified {
                // Chromium/Electron web text areas accept AXSelectedText writes as a
                // silent no-op. Only when the range and document are provably unchanged
                // may the clipboard paste fallback run.
                let after_value = attr_string(element.as_raw(), "AXValue");
                let document_unchanged = match (document_before.as_deref(), after_value.as_deref())
                {
                    (Some(before), Some(after)) => before == after,
                    (None, None) => true,
                    _ => false,
                };
                ax_write_was_noop =
                    document_unchanged && selected_range(element.as_raw()) == Some(range);
            }
            ax_debug(&format!(
                "undo pid={} role={:?} written={written} verified={verified} noop={ax_write_was_noop} sel_range={range:?}",
                grant.target.pid, grant.target.control_type,
            ));
        }
        // Clipboard paste fallback when the Accessibility write was refused or a no-op.
        if !verified && (inserted_events == 0 || ax_write_was_noop) {
            let original = grant.target.original.as_str();
            let snapshot = pbpaste();
            if pbcopy(original).is_ok() {
                send_command_key(KEY_V);
                inserted_events = 1;
                std::thread::sleep(Duration::from_millis(120));
                verified = verify();
                ax_debug(&format!(
                    "undo-paste pid={} role={:?} verified={verified} sel_range={range:?}",
                    grant.target.pid, grant.target.control_type,
                ));
                let current = pbpaste();
                if current.as_deref() == Some(original) || current == snapshot {
                    match snapshot {
                        Some(old) => match pbcopy(&old) {
                            Ok(()) => clipboard = "restored",
                            Err(_) => {
                                if let Ok(mut slot) = RETAINED.lock() {
                                    *slot = Some(old);
                                }
                                clipboard = "deferred_unobserved";
                            }
                        },
                        None => {
                            let _ = pbcopy("");
                            clipboard = "restored";
                        }
                    }
                } else {
                    clipboard = "newer_copy_preserved";
                }
            }
        }
        Delivery {
            outcome: if verified { "verified" } else { "unverified" }.into(),
            clipboard: clipboard.into(),
            inserted_events,
            receipt: verified,
            proof_consumed: true,
            undo_available: false,
            undo_copy_original: !verified,
            partial_clipboard_restore: false,
        }
    }
}

// Keep the event type spec referenced on all builds for a future Carbon hotkey path.
#[allow(dead_code)]
const _EVENT_TYPE_SPEC_SIZE: usize = std::mem::size_of::<EventTypeSpec>();

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_range_replacement_preserves_surrounding_text_and_emoji() {
        let original = "Hello 😀 world";
        let prefix = "Hello ".encode_utf16().count() as isize;
        let emoji = "😀".encode_utf16().count() as isize;
        let range = CFRange {
            location: prefix,
            length: emoji,
        };
        assert_eq!(
            replace_in_utf16(original, range, "🌍").as_deref(),
            Some("Hello 🌍 world")
        );
        assert_eq!(
            replace_in_utf16(
                original,
                CFRange {
                    location: 0,
                    length: 99
                },
                "x"
            ),
            None
        );
        assert_eq!(
            replace_in_utf16(
                original,
                CFRange {
                    location: -1,
                    length: 1
                },
                "x"
            ),
            None
        );
    }

    #[test]
    fn utf16_slice_reads_exact_range_and_rejects_out_of_bounds() {
        let text = "A😀B";
        let emoji = CFRange {
            location: 1,
            length: 2,
        };
        assert_eq!(utf16_slice(text, emoji).as_deref(), Some("😀"));
        assert_eq!(
            utf16_slice(
                text,
                CFRange {
                    location: 1,
                    length: 1
                }
            ),
            None
        );
        assert_eq!(
            utf16_slice(
                text,
                CFRange {
                    location: 4,
                    length: 1
                }
            ),
            None
        );
    }

    #[test]
    fn monotonic_clock_is_non_decreasing() {
        let first = monotonic_ms();
        let second = monotonic_ms();
        assert!(second >= first);
    }

    #[test]
    fn cancellation_states_and_epoch_activation_are_stable() {
        let cancel = Cancellation::default();
        assert!(!cancel.is_cancelled());
        cancel.cancel();
        assert!(cancel.is_cancelled());
        let epochs = NativeEpochs::new();
        assert_eq!(epochs.activation(), 1);
        assert_eq!(epochs.activation(), 2);
        assert_eq!(epochs.input(), 2);
    }
}
