//! Disposable target scenarios and their Win32 controls (P2-SCOPE §9.2, §11).
//!
//! The fixture is deliberately plain: standard control classes (`EDIT`, `LISTBOX`,
//! `STATIC`) created with `CreateWindowExW`, no subclassing, no hooks, no custom
//! accessibility implementation. That is the point of the probe — it measures what a
//! real application's stock controls expose to UIA, and it gives the clipboard and
//! target-lost scenarios a process that can be driven and destroyed on demand.
//!
//! All control traffic is documented Win32: `SetWindowTextW`/`GetWindowTextW` for text,
//! `EM_SETSEL`/`EM_GETSEL` for edit selection, `LB_*` messages for list selection, and
//! `SetFocus` on the owning thread.

use core::ffi::c_void;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{COLOR_WINDOW, HBRUSH};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, LoadLibraryW};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Controls::RichEdit::{CHARRANGE, EM_EXGETSEL, EM_EXSETSEL};
use windows::Win32::UI::Controls::{EM_GETSEL, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetActiveWindow, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DispatchMessageW,
    ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_PASSWORD, ES_WANTRETURN, GetForegroundWindow,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, HCURSOR, HICON, HMENU,
    IDC_ARROW, LB_ADDSTRING, LB_GETCOUNT, LB_GETSEL, LB_GETTEXT, LB_GETTEXTLEN, LB_SETSEL,
    LBS_EXTENDEDSEL, LBS_NOTIFY, LoadCursorW, MSG, PM_REMOVE, PeekMessageW, PostMessageW,
    RegisterClassW, SW_SHOWNORMAL, SendMessageW, SetForegroundWindow, SetWindowTextW, ShowWindow,
    TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WNDCLASSW, WNDPROC, WS_BORDER,
    WS_CHILD, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};
use windows::core::PCWSTR;
use windows::core::w;

use crate::cmd::{
    CmdError, Command, E_BAD_RANGE, E_FOCUS_FAILED, E_INTERNAL, E_UNKNOWN_CONTROL, Json, jarr,
    jbool, jint, jobj, jstr, juint,
};

/// Window class of the fixture's top-level window; the caller may look the window up by
/// this class or by the `--title` it passed.
pub const WINDOW_CLASS: &str = "StetP0NativeTargetWindow";

/// Top-level window size; child coordinates below stay inside it.
pub const WINDOW_WIDTH: i32 = 520;
pub const WINDOW_HEIGHT: i32 = 400;

/// Control kind decides the stock class and the style bits used to create it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Multiline `EDIT` (`ES_MULTILINE`), the ordinary capture target.
    Edit,
    /// Single-line `EDIT` with `ES_PASSWORD`, the protected-field target.
    Password,
    /// Extended-selection `LISTBOX`, the multi-selection target.
    List,
    /// `STATIC` label, present so a scenario has a focus target that exposes no text
    /// selection at all.
    Label,
}

/// One control of a scenario, including its deterministic geometry so the layout is part
/// of the testable table rather than of the window procedure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlSpec {
    pub name: &'static str,
    pub kind: Kind,
    pub text: &'static str,
    pub items: &'static [&'static str],
    pub rect: (i32, i32, i32, i32),
}

/// One scenario: a stable name plus the controls it creates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scenario {
    pub name: &'static str,
    pub controls: &'static [ControlSpec],
}

const EDIT_MAIN: ControlSpec = ControlSpec {
    name: "edit-main",
    kind: Kind::Edit,
    text: "Hello world",
    items: &[],
    rect: (12, 12, 470, 150),
};
const EDIT_SECOND: ControlSpec = ControlSpec {
    name: "edit-second",
    kind: Kind::Edit,
    text: "Second control text",
    items: &[],
    rect: (12, 172, 470, 60),
};
const EDIT_PASSWORD: ControlSpec = ControlSpec {
    name: "edit-password",
    kind: Kind::Password,
    text: "hunter2",
    items: &[],
    rect: (12, 242, 220, 24),
};
const LIST_MULTI: ControlSpec = ControlSpec {
    name: "list-multi",
    kind: Kind::List,
    text: "",
    items: &["alpha", "bravo", "charlie", "delta", "echo"],
    rect: (12, 276, 220, 96),
};
const LABEL_STATUS: ControlSpec = ControlSpec {
    name: "label-status",
    kind: Kind::Label,
    text: "idle",
    items: &[],
    rect: (248, 276, 234, 24),
};

/// The scenario table (§9.2). Every scenario carries `edit-main` and `label-status`;
/// `destruct` carries every control so one process can serve the adversarial runs.
pub const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "plain",
        controls: &[EDIT_MAIN, LABEL_STATUS],
    },
    Scenario {
        name: "two-controls",
        controls: &[EDIT_MAIN, EDIT_SECOND, LABEL_STATUS],
    },
    Scenario {
        name: "password",
        controls: &[EDIT_MAIN, EDIT_PASSWORD, LABEL_STATUS],
    },
    Scenario {
        name: "multiselect",
        controls: &[EDIT_MAIN, LIST_MULTI, LABEL_STATUS],
    },
    Scenario {
        name: "destruct",
        controls: &[
            EDIT_MAIN,
            EDIT_SECOND,
            EDIT_PASSWORD,
            LIST_MULTI,
            LABEL_STATUS,
        ],
    },
];

/// Looks a scenario up by its exact name.
pub fn scenario(name: &str) -> Option<&'static Scenario> {
    SCENARIOS.iter().find(|scenario| scenario.name == name)
}

/// Scenario names in table order, for diagnostics.
pub fn scenario_names() -> Vec<&'static str> {
    SCENARIOS.iter().map(|scenario| scenario.name).collect()
}

/// A control of the live window.
pub struct LiveControl {
    pub spec: &'static ControlSpec,
    pub hwnd: HWND,
}

/// The live fixture window and its controls, owned by the window's own thread.
pub struct LiveWindow {
    pub hwnd: HWND,
    pub pid: u32,
    pub scenario: &'static Scenario,
    pub controls: Vec<LiveControl>,
}

/// A UTF-16 buffer with the trailing null that the `W` APIs require.
fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn control_class(kind: Kind) -> &'static str {
    match kind {
        // RichEdit 2.0, not a bare `EDIT`: a standard edit exposes no UIA
        // TextPattern, and on this build `EM_GETSEL` reports only the end of
        // a selection, so a bare edit cannot give the probe a range at all.
        // RichEdit does expose TextPattern, which is the documented
        // accessibility selection path the probe implements first.
        Kind::Edit => "RICHEDIT50W",
        Kind::Password => "EDIT",
        Kind::List => "LISTBOX",
        Kind::Label => "STATIC",
    }
}

/// RichEdit 2.0 lives in `Msftedit.dll`, which must be loaded before the first
/// `RICHEDIT50W` window is created and must stay loaded while such a window
/// exists; the module handle is therefore kept for the process lifetime.
fn ensure_richedit() -> Result<(), String> {
    static LIBRARY: std::sync::LazyLock<Result<(), String>> = std::sync::LazyLock::new(|| unsafe {
        LoadLibraryW(w!("Msftedit.dll"))
            .map(|_| ())
            .map_err(|error| format!("LoadLibraryW(Msftedit.dll) failed: {error}"))
    });
    LIBRARY.clone()
}

fn control_style(kind: Kind) -> WINDOW_STYLE {
    let base = WS_CHILD | WS_VISIBLE | WS_BORDER;
    match kind {
        // ES_WANTRETURN keeps Enter inside the edit; ES_AUTOVSCROLL plus WS_VSCROLL gives
        // it a scrollbar so multi-line selections behave like a real editor.
        Kind::Edit => {
            base | WS_VSCROLL
                | WINDOW_STYLE(ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | ES_WANTRETURN as u32)
        }
        // ES_PASSWORD is documented as single-line; ES_AUTOHSCROLL is the pairing the
        // docs name for password edits.
        Kind::Password => base | WINDOW_STYLE((ES_PASSWORD | ES_AUTOHSCROLL) as u32),
        // `WS_TABSTOP` so the list can actually hold keyboard focus: the §4
        // capture resolves the *focused* element, and a control that cannot be
        // focused would only ever be reached by the fallback search.
        Kind::List => {
            base | WS_VSCROLL | WS_TABSTOP | WINDOW_STYLE((LBS_EXTENDEDSEL | LBS_NOTIFY) as u32)
        }
        Kind::Label => WS_CHILD | WS_VISIBLE,
    }
}

impl LiveWindow {
    /// Creates the top-level window and its controls. Must be called on the thread that
    /// will pump messages, because the window procedure and `SetFocus` belong to it.
    pub unsafe fn create(
        scenario: &'static Scenario,
        title: &str,
        procedure: WNDPROC,
    ) -> Result<LiveWindow, String> {
        // RichEdit must be loaded before its first window exists.
        if scenario
            .controls
            .iter()
            .any(|spec| matches!(spec.kind, Kind::Edit))
        {
            ensure_richedit()?;
        }
        let module = unsafe { GetModuleHandleW(None) }
            .map_err(|error| format!("GetModuleHandleW failed: {error}"))?;
        let instance = HINSTANCE(module.0);
        let class = to_wide(WINDOW_CLASS);
        let window_title = to_wide(title);
        let class_definition = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: procedure,
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: HICON(std::ptr::null_mut()),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW) }
                .unwrap_or(HCURSOR(std::ptr::null_mut())),
            // A system colour index + 1 is the documented way to name a stock brush here.
            hbrBackground: HBRUSH(((COLOR_WINDOW.0 + 1) as isize) as *mut c_void),
            lpszMenuName: PCWSTR(std::ptr::null()),
            lpszClassName: PCWSTR(class.as_ptr()),
        };
        if unsafe { RegisterClassW(&class_definition) } == 0 {
            return Err("RegisterClassW failed".to_string());
        }
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class.as_ptr()),
                PCWSTR(window_title.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                WINDOW_WIDTH,
                WINDOW_HEIGHT,
                None,
                None,
                Some(instance),
                None,
            )
        }
        .map_err(|error| format!("CreateWindowExW failed: {error}"))?;

        let mut controls = Vec::new();
        for (index, spec) in scenario.controls.iter().enumerate() {
            let child_class = to_wide(control_class(spec.kind));
            let child_text = to_wide(spec.text);
            let child = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    PCWSTR(child_class.as_ptr()),
                    PCWSTR(child_text.as_ptr()),
                    control_style(spec.kind),
                    spec.rect.0,
                    spec.rect.1,
                    spec.rect.2,
                    spec.rect.3,
                    Some(hwnd),
                    Some(HMENU((1000 + index) as isize as *mut c_void)),
                    Some(instance),
                    None,
                )
            }
            .map_err(|error| {
                format!(
                    "CreateWindowExW failed for control '{}': {error}",
                    spec.name
                )
            })?;
            for item in spec.items {
                let wide = to_wide(item);
                unsafe {
                    SendMessageW(
                        child,
                        LB_ADDSTRING,
                        None,
                        Some(LPARAM(wide.as_ptr() as isize)),
                    );
                }
            }
            controls.push(LiveControl { spec, hwnd: child });
        }
        // `ShowWindow` returns the previous visibility as a BOOL, which the fixture does not use.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNORMAL) };
        Ok(LiveWindow {
            hwnd,
            pid: unsafe { windows::Win32::System::Threading::GetCurrentProcessId() },
            scenario,
            controls,
        })
    }

    pub fn control(&self, name: &str) -> Option<&LiveControl> {
        self.controls
            .iter()
            .find(|control| control.spec.name == name)
    }

    fn require(&self, name: &str) -> Result<&LiveControl, CmdError> {
        self.control(name).ok_or_else(|| {
            CmdError::new(
                E_UNKNOWN_CONTROL,
                format!(
                    "control '{name}' is not present in scenario '{}'",
                    self.scenario.name
                ),
            )
        })
    }

    /// Name of the control that currently has keyboard focus, if it is one of ours.
    pub fn focus_name(&self) -> Option<&'static str> {
        let focused = unsafe { GetFocus() };
        if focused.is_invalid() {
            return None;
        }
        self.controls
            .iter()
            .find(|control| control.hwnd == focused)
            .map(|control| control.spec.name)
    }

    /// Executes one command against the live controls; returns the `data` object of the
    /// response or a typed failure. Control-name validation against the scenario happens
    /// here; name *syntax* was checked while parsing the command.
    pub fn execute(&self, command: &Command) -> Result<Json, CmdError> {
        match command {
            Command::SetText { control, text } => {
                let control = self.require(control)?;
                if !matches!(control.spec.kind, Kind::Edit | Kind::Password) {
                    return Err(CmdError::unsupported_control(
                        control.spec.name,
                        command.op(),
                    ));
                }
                set_text_of(control.hwnd, text)?;
                Ok(jobj(vec![
                    ("control", jstr(control.spec.name)),
                    ("text", jstr(text)),
                ]))
            }
            Command::GetText { control } => {
                let control = self.require(control)?;
                Ok(jobj(vec![
                    ("control", jstr(control.spec.name)),
                    ("text", jstr(combined_text(control))),
                ]))
            }
            Command::Focus { control } => {
                let control = self.require(control)?;
                let _ = unsafe { SetFocus(Some(control.hwnd)) };
                // SetFocus returns the previously focused window, which cannot distinguish
                // "no previous focus" from failure, so the observation is GetFocus itself.
                let actual = self.focus_name();
                if actual != Some(control.spec.name) {
                    return Err(CmdError::new(
                        E_FOCUS_FAILED,
                        format!(
                            "focus did not move to '{}': GetFocus reports {:?}",
                            control.spec.name, actual
                        ),
                    ));
                }
                Ok(jobj(vec![
                    ("control", jstr(control.spec.name)),
                    ("focus", jstr(control.spec.name)),
                ]))
            }
            Command::Select {
                control,
                start,
                end,
            } => {
                let control = self.require(control)?;
                // A selection is only *applied* once the control reports it
                // back; `selection_verified` is what the row's evidence quotes.
                let mut selection_verified = true;
                let mut selection_observed: Option<(i32, i32)> = None;
                match control.spec.kind {
                    // Character range for a text control: `EM_SETSEL`.
                    Kind::Edit | Kind::Password => {
                        let length = unsafe { GetWindowTextLengthW(control.hwnd) } as i64;
                        if *end > length {
                            return Err(CmdError::new(
                                E_BAD_RANGE,
                                format!("end {end} exceeds the control's {length} characters"),
                            ));
                        }
                        // Apply, then *verify*: a selection applied before the
                        // control has processed its activation can be collapsed
                        // by the first message it does process, and a fixture
                        // that answered "done" without looking would hand the
                        // probe an empty capture with no explanation.
                        set_edit_selection_ex(control.hwnd, *start as i32, *end as i32);
                        let mut observed = edit_selection_ex(control.hwnd);
                        for _ in 0..8 {
                            if observed == Some((*start as i32, *end as i32)) {
                                break;
                            }
                            drain_messages();
                            set_edit_selection_ex(control.hwnd, *start as i32, *end as i32);
                            observed = edit_selection_ex(control.hwnd);
                        }
                        selection_verified = observed == Some((*start as i32, *end as i32));
                        selection_observed = observed;
                    }
                    // Item range for the listbox: clear, then select the half-open range.
                    Kind::List => {
                        let count = list_count(control.hwnd) as i64;
                        if *end > count {
                            return Err(CmdError::new(
                                E_BAD_RANGE,
                                format!("end {end} exceeds the list's {count} items"),
                            ));
                        }
                        set_list_selection(control.hwnd, -1, false);
                        for index in *start as i32..*end as i32 {
                            set_list_selection(control.hwnd, index, true);
                        }
                    }
                    Kind::Label => {
                        return Err(CmdError::unsupported_control(
                            control.spec.name,
                            command.op(),
                        ));
                    }
                }
                Ok(jobj(vec![
                    ("control", jstr(control.spec.name)),
                    ("start", jint(*start)),
                    ("end", jint(*end)),
                    ("selection_verified", jbool(selection_verified)),
                    (
                        "selection_observed_start",
                        jint(selection_observed.map_or(-1, |bounds| i64::from(bounds.0))),
                    ),
                    (
                        "selection_observed_end",
                        jint(selection_observed.map_or(-1, |bounds| i64::from(bounds.1))),
                    ),
                ]))
            }
            Command::SelectAll { control } => {
                let control = self.require(control)?;
                match control.spec.kind {
                    // `EM_SETSEL(0, -1)` selects the whole text; `LB_SETSEL(TRUE, -1)`
                    // applies to every item (both documented forms).
                    Kind::Edit | Kind::Password => set_edit_selection(control.hwnd, 0, -1),
                    Kind::List => set_list_selection(control.hwnd, -1, true),
                    Kind::Label => {
                        return Err(CmdError::unsupported_control(
                            control.spec.name,
                            command.op(),
                        ));
                    }
                }
                Ok(jobj(vec![("control", jstr(control.spec.name))]))
            }
            Command::Foreground => {
                // The fixture stands in for the user clicking its window, so it
                // may use the input-queue attach a genuine foreground request
                // needs. The probe itself must not: §5 allows it exactly one
                // plain `SetForegroundWindow`, and a fixture that had to fight
                // for focus would be testing the fixture, not the probe.
                //
                // Windows also applies a foreground lock — a window owned by a
                // process this one did not start, or by whatever the user last
                // interacted with — and that lock is transient, so the request
                // is retried a bounded number of times. When the desktop
                // refuses even then, the fixture says so instead of pretending.
                const ATTEMPTS: u32 = 6;
                const BACKOFF_MS: u64 = 150;
                let mut attempts = 0u32;
                let mut attached_ever = false;
                let mut now_foreground = HWND::default();
                while attempts < ATTEMPTS {
                    attempts += 1;
                    let current = unsafe { GetForegroundWindow() };
                    if !current.is_invalid() && current == self.hwnd {
                        now_foreground = current;
                        break;
                    }
                    let mut owner_pid = 0u32;
                    let foreground_thread =
                        unsafe { GetWindowThreadProcessId(current, Some(&mut owner_pid)) };
                    let own_thread = unsafe { GetCurrentThreadId() };
                    let attached = !current.is_invalid()
                        && foreground_thread != own_thread
                        && unsafe { AttachThreadInput(own_thread, foreground_thread, true) }
                            .as_bool();
                    attached_ever |= attached;
                    let _ = unsafe { SetForegroundWindow(self.hwnd) };
                    let _ = unsafe { BringWindowToTop(self.hwnd) };
                    let _ = unsafe { SetActiveWindow(self.hwnd) };
                    if attached {
                        let _ = unsafe { AttachThreadInput(own_thread, foreground_thread, false) };
                    }
                    now_foreground = unsafe { GetForegroundWindow() };
                    if !now_foreground.is_invalid() && now_foreground == self.hwnd {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(BACKOFF_MS));
                }
                Ok(jobj(vec![
                    (
                        "foreground",
                        jbool(!now_foreground.is_invalid() && now_foreground == self.hwnd),
                    ),
                    ("hwnd", juint(self.hwnd.0 as usize as u64)),
                    ("input_queue_attached", jbool(attached_ever)),
                    ("foreground_attempts", juint(attempts as u64)),
                ]))
            }
            Command::GetDocState => Ok(self.doc_state()),
            Command::CloseSelf { delay_ms } => {
                self.schedule_close(*delay_ms);
                Ok(jobj(vec![("delay_ms", juint(*delay_ms))]))
            }
            Command::Exit => Ok(Json::Null),
        }
    }

    /// All control texts plus focus and selection, for before/after document evidence.
    fn doc_state(&self) -> Json {
        let mut controls: Vec<(String, Json)> = Vec::new();
        for control in &self.controls {
            let entry = match control.spec.kind {
                Kind::Edit | Kind::Password => {
                    let (start, end) = edit_selection(control.hwnd);
                    jobj(vec![
                        ("kind", jstr("edit")),
                        ("text", jstr(text_of(control.hwnd))),
                        ("sel_start", jint(start as i64)),
                        ("sel_end", jint(end as i64)),
                    ])
                }
                Kind::List => {
                    let items: Vec<Json> = (0..list_count(control.hwnd))
                        .map(|index| jstr(list_item_text(control.hwnd, index)))
                        .collect();
                    let selected: Vec<Json> = list_selected_indices(control.hwnd)
                        .into_iter()
                        .map(|index| jint(index as i64))
                        .collect();
                    jobj(vec![
                        ("kind", jstr("list")),
                        ("items", jarr(items)),
                        ("selected", jarr(selected)),
                    ])
                }
                Kind::Label => jobj(vec![
                    ("kind", jstr("label")),
                    ("text", jstr(text_of(control.hwnd))),
                ]),
            };
            controls.push((control.spec.name.to_string(), entry));
        }
        let focus = self.focus_name();
        let selection = match focus.and_then(|name| self.control(name)) {
            Some(control) => match control.spec.kind {
                Kind::Edit | Kind::Password => {
                    let (start, end) = edit_selection(control.hwnd);
                    jobj(vec![
                        ("control", jstr(control.spec.name)),
                        ("kind", jstr("edit")),
                        ("start", jint(start as i64)),
                        ("end", jint(end as i64)),
                    ])
                }
                Kind::List => jobj(vec![
                    ("control", jstr(control.spec.name)),
                    ("kind", jstr("list")),
                    (
                        "indices",
                        jarr(
                            list_selected_indices(control.hwnd)
                                .into_iter()
                                .map(|index| jint(index as i64))
                                .collect(),
                        ),
                    ),
                ]),
                Kind::Label => Json::Null,
            },
            None => Json::Null,
        };
        jobj(vec![
            ("pid", juint(self.pid as u64)),
            ("hwnd", juint(self.hwnd.0 as usize as u64)),
            ("scenario", jstr(self.scenario.name)),
            ("focus", focus.map(jstr).unwrap_or(Json::Null)),
            ("selection", selection),
            ("controls", Json::Obj(controls)),
        ])
    }

    /// `close-self`: a worker posts `WM_CLOSE` after the requested delay, which is the
    /// target-lost trigger. `PostMessageW` is documented as callable from any thread.
    fn schedule_close(&self, delay_ms: u64) {
        let raw = self.hwnd.0 as usize;
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(raw as *mut c_void)),
                    WM_CLOSE,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        });
    }
}

fn text_of(hwnd: HWND) -> String {
    let length = unsafe { GetWindowTextLengthW(hwnd) };
    if length <= 0 {
        return String::new();
    }
    let mut buffer = vec![0u16; length as usize + 1];
    let written = unsafe { GetWindowTextW(hwnd, &mut buffer) };
    if written <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buffer[..written as usize])
}

fn set_text_of(hwnd: HWND, text: &str) -> Result<(), CmdError> {
    let wide = to_wide(text);
    unsafe { SetWindowTextW(hwnd, PCWSTR(wide.as_ptr())) }
        .map_err(|error| CmdError::new(E_INTERNAL, format!("SetWindowTextW failed: {error}")))
}

/// `EM_GETSEL` documents a single pointer to a two-DWORD array in `lParam`
/// (start first, then end); `wParam` is unused. Passing one pointer per
/// parameter would make the control write past the second variable.
fn edit_selection(hwnd: HWND) -> (i32, i32) {
    let mut selection: [u32; 2] = [0, 0];
    unsafe {
        let _ = SendMessageW(
            hwnd,
            EM_GETSEL,
            Some(WPARAM(0)),
            Some(LPARAM(selection.as_mut_ptr() as isize)),
        );
    }
    (selection[0] as i32, selection[1] as i32)
}

/// `EM_SETSEL`: `wParam` is the start and `lParam` the end character position; `-1` as the
/// end means "end of text".
fn set_edit_selection(hwnd: HWND, start: i32, end: i32) {
    unsafe {
        SendMessageW(
            hwnd,
            EM_SETSEL,
            Some(WPARAM(start as usize)),
            Some(LPARAM(end as isize)),
        );
    }
}

/// `EM_EXSETSEL`: the RichEdit selection API that takes *both* bounds in one
/// `CHARRANGE` pair. Applying and reading the selection back through the same
/// documented API is what lets the fixture verify a selection rather than
/// assume it took — `EM_SETSEL`'s two scalar arguments are not observable on
/// this build.
fn set_edit_selection_ex(hwnd: HWND, start: i32, end: i32) {
    let ranges = [CHARRANGE {
        cpMin: start,
        cpMax: end,
    }; 2];
    unsafe {
        SendMessageW(
            hwnd,
            EM_EXSETSEL,
            None,
            Some(LPARAM(ranges.as_ptr() as isize)),
        );
    }
}

/// `EM_EXGETSEL`: both selection bounds as the control currently holds them.
fn edit_selection_ex(hwnd: HWND) -> Option<(i32, i32)> {
    let mut ranges = [CHARRANGE { cpMin: 0, cpMax: 0 }; 2];
    let answered = unsafe {
        SendMessageW(
            hwnd,
            EM_EXGETSEL,
            None,
            Some(LPARAM(ranges.as_mut_ptr() as isize)),
        )
    };
    // `EM_EXGETSEL` answers TRUE on success; a zero LRESULT leaves the buffer
    // untouched, so a failure must not be read as "the selection is 0..0".
    (answered.0 != 0).then_some((ranges[0].cpMin, ranges[1].cpMax))
}

/// Process every already-queued message without blocking. A control that has
/// not yet seen its activation can drop a selection applied to it, so the
/// fixture lets the queue drain before concluding that a selection did not take.
fn drain_messages() {
    unsafe {
        let mut message = MSG::default();
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

fn list_count(hwnd: HWND) -> i32 {
    unsafe { SendMessageW(hwnd, LB_GETCOUNT, None, None).0 as i32 }
}

fn list_item_text(hwnd: HWND, index: i32) -> String {
    let length =
        unsafe { SendMessageW(hwnd, LB_GETTEXTLEN, Some(WPARAM(index as usize)), None).0 as i32 };
    if length <= 0 {
        return String::new();
    }
    let mut buffer = vec![0u16; length as usize + 1];
    let written = unsafe {
        SendMessageW(
            hwnd,
            LB_GETTEXT,
            Some(WPARAM(index as usize)),
            Some(LPARAM(buffer.as_mut_ptr() as isize)),
        )
        .0 as i32
    };
    if written <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buffer[..written as usize])
}

fn list_selected_indices(hwnd: HWND) -> Vec<i32> {
    let count = list_count(hwnd);
    let mut selected = Vec::new();
    for index in 0..count {
        let state = unsafe { SendMessageW(hwnd, LB_GETSEL, Some(WPARAM(index as usize)), None).0 };
        if state != 0 {
            selected.push(index);
        }
    }
    selected
}

/// `LB_SETSEL`: `wParam` is the selection state, `lParam` the item index; `-1` as the index
/// applies to every item, which is the documented select-all/deselect-all form.
fn set_list_selection(hwnd: HWND, index: i32, selected: bool) {
    unsafe {
        SendMessageW(
            hwnd,
            LB_SETSEL,
            Some(WPARAM(usize::from(selected))),
            Some(LPARAM(index as isize)),
        );
    }
}

fn combined_text(control: &LiveControl) -> String {
    match control.spec.kind {
        Kind::List => {
            let count = list_count(control.hwnd);
            (0..count)
                .map(|index| list_item_text(control.hwnd, index))
                .collect::<Vec<_>>()
                .join("\n")
        }
        _ => text_of(control.hwnd),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pure scenario-table lookup used by the integrity tests.
    fn control_in(scenario: &'static Scenario, name: &str) -> Option<&'static ControlSpec> {
        scenario
            .controls
            .iter()
            .find(|control| control.name == name)
    }

    #[test]
    fn scenario_table_matches_the_issued_names() {
        assert_eq!(
            scenario_names(),
            vec![
                "plain",
                "two-controls",
                "password",
                "multiselect",
                "destruct"
            ]
        );
        assert!(scenario("plain").is_some());
        assert!(scenario("destruct").is_some());
        assert!(scenario("Plain").is_none());
        assert!(scenario("").is_none());
    }

    #[test]
    fn every_scenario_carries_edit_main_and_a_status_label() {
        for scenario in SCENARIOS {
            assert!(
                control_in(scenario, "edit-main").is_some(),
                "{} lacks edit-main",
                scenario.name
            );
            assert!(
                control_in(scenario, "label-status").is_some(),
                "{} lacks label-status",
                scenario.name
            );
            assert!(!scenario.controls.is_empty());
        }
    }

    #[test]
    fn control_names_are_unique_and_well_formed() {
        for scenario in SCENARIOS {
            let mut names: Vec<&str> = scenario
                .controls
                .iter()
                .map(|control| control.name)
                .collect();
            let before = names.len();
            names.sort_unstable();
            names.dedup();
            assert_eq!(
                names.len(),
                before,
                "{} has duplicate control names",
                scenario.name
            );
            for control in scenario.controls {
                assert!(!control.name.is_empty());
                assert!(!control.name.contains(char::is_whitespace));
            }
        }
    }

    #[test]
    fn scenario_specific_controls_exist_where_the_cases_need_them() {
        let plain = scenario("plain").unwrap();
        assert!(control_in(plain, "edit-second").is_none());
        assert!(control_in(plain, "list-multi").is_none());
        assert!(control_in(scenario("two-controls").unwrap(), "edit-second").is_some());
        let password =
            control_in(scenario("password").unwrap(), "edit-password").expect("password control");
        assert_eq!(password.kind, Kind::Password);
        assert_eq!(password.text, "hunter2");
        let list =
            control_in(scenario("multiselect").unwrap(), "list-multi").expect("list control");
        assert_eq!(list.kind, Kind::List);
        assert!(
            list.items.len() >= 2,
            "a multi-selection case needs several items"
        );
        // The adversarial scenario carries every control the other scenarios use.
        let destruct = scenario("destruct").unwrap();
        for name in [
            "edit-main",
            "edit-second",
            "edit-password",
            "list-multi",
            "label-status",
        ] {
            assert!(
                control_in(destruct, name).is_some(),
                "destruct lacks {name}"
            );
        }
    }

    #[test]
    fn initial_text_is_deterministic_and_non_empty_where_cases_need_it() {
        let main = control_in(scenario("plain").unwrap(), "edit-main").expect("edit-main");
        assert_eq!(main.kind, Kind::Edit);
        assert_eq!(main.text, "Hello world");
        assert!(
            control_in(scenario("multiselect").unwrap(), "edit-main")
                .unwrap()
                .text
                .len()
                > 10
        );
        assert!(
            control_in(scenario("destruct").unwrap(), "edit-second")
                .unwrap()
                .text
                .len()
                > 10
        );
    }

    #[test]
    fn layout_stays_inside_the_window() {
        for scenario in SCENARIOS {
            for control in scenario.controls {
                let (x, y, width, height) = control.rect;
                assert!(
                    width > 0 && height > 0,
                    "{} has an empty rect",
                    control.name
                );
                assert!(
                    x >= 0 && y >= 0,
                    "{} starts outside the client area",
                    control.name
                );
                assert!(
                    x + width <= WINDOW_WIDTH,
                    "{} exceeds the window width",
                    control.name
                );
                assert!(
                    y + height <= WINDOW_HEIGHT,
                    "{} exceeds the window height",
                    control.name
                );
            }
        }
    }

    #[test]
    fn unknown_control_lookup_is_none_not_a_guess() {
        let plain = scenario("plain").unwrap();
        assert!(control_in(plain, "edit-password").is_none());
        assert!(control_in(plain, "edit_main").is_none());
        assert!(control_in(plain, "").is_none());
    }
}
