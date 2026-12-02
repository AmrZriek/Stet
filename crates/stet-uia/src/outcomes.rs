//! Capture outcome taxonomy (P2-SCOPE §4), the probe's policy tables and the
//! integrity-level arithmetic behind the `elevated` refusal.
//!
//! Mapping rules (the issued contract; never invented here):
//!
//! * `selected`        — one contiguous, resolvable selection that fits the byte cap.
//! * `empty`           — UIA positively reports a zero-length selection on a text-capable
//!   element. Never "copy current line", never a clipboard fallback.
//! * `unsupported`     — the control exposes no usable text/selection pattern. This is the
//!   only outcome the host may answer with a clipboard capture.
//! * `ambiguous`       — a text pattern exists but the selection cannot be resolved to
//!   exactly one contiguous range and is not a positive multi-range
//!   result.
//! * `multiple_ranges` — UIA reports more than one selected range.
//! * `truncated`       — the selected range exceeds `MAX_CAPTURE_BYTES` (UTF-8).
//! * `protected`       — UIA `IsPassword` / protected field.
//! * `denied`          — UIA/COM access denied for the target element or process.
//! * `target_lost`     — window/element/process disappeared or the process changed.
//! * `elevated`        — target process integrity level is higher than this process's.
//! * `terminal`        — console host window class, refused before any Ctrl+C is sent.
//! * `timeout`         — the caller's deadline elapsed; no capture result is claimed.

/// Hard cap on one captured selection, in UTF-8 bytes of the selected range (§4).
pub const MAX_CAPTURE_BYTES: usize = 65536;

/// Number of UTF-16 code units requested from `IUIAutomationTextRange::GetText`.
///
/// `GetText(maxLength)` counts characters (UTF-16 code units) while the contract caps
/// UTF-8 bytes. Every UTF-16 code unit encodes to at least one UTF-8 byte, so a text
/// longer than 65536 code units is necessarily over the byte cap: one unit beyond the
/// cap is enough to detect every over-cap selection without reading unbounded text.
pub const MAX_CAPTURE_UNITS: i32 = MAX_CAPTURE_BYTES as i32 + 1;

/// `true` when a range read back by the sidecar exceeds the capture cap.
///
/// `text_units` is the true UTF-16 length reported by the provider; `text_utf8_bytes`
/// the UTF-8 length of the same text. Either being over the cap is a refusal: a
/// selection of 65536 multi-byte characters is over the byte cap even though it never
/// exceeded the unit cap.
pub fn exceeds_capture_cap(text_units: usize, text_utf8_bytes: usize) -> bool {
    text_units > MAX_CAPTURE_BYTES || text_utf8_bytes > MAX_CAPTURE_BYTES
}

/// Console-host window classes refused before any `Ctrl+C` is sent (§4).
///
/// `ConsoleWindowClass` is the classic conhost window class; `CASCADIA_HOSTING_WINDOW_CLASS`
/// is Windows Terminal's host window class (documented window classes of the console hosts).
pub const TERMINAL_WINDOW_CLASSES: &[&str] = &[
    "ConsoleWindowClass",
    "CASCADIA_HOSTING_WINDOW_CLASS",
    "mintty",
    "PuTTY",
    "VirtualConsoleClass",
    "org.wezfurlong.wezterm",
    "com.mitchellh.ghostty",
];

/// Win32 window class names are compared exactly: they are byte strings, not
/// case-folded identifiers.
pub fn is_terminal_window_class(class_name: &str) -> bool {
    TERMINAL_WINDOW_CLASSES.contains(&class_name)
}

/// Focused UIA element markers that identify an embedded terminal control
/// inside a shared host window (such as VS Code's integrated xterm.js panel)
/// without matching code editors in the same window.
pub fn is_terminal_element(class_name: &str, automation_id: &str) -> bool {
    let class = class_name.to_ascii_lowercase();
    let auto_id = automation_id.to_ascii_lowercase();
    class.contains("xterm")
        || class.contains("terminal-input")
        || class.contains("terminal-wrapper")
        || class.contains("terminal-outer-container")
        || class.contains("terminal-canvas")
        || class.contains("integrated-terminal")
        || class.contains("jediterm")
        || auto_id.contains("workbench.panel.terminal")
        || auto_id.contains("workbench.view.terminal")
        || auto_id.contains("terminal.integrated")
        || auto_id.contains("xterm")
        || auto_id.contains("jediterm")
}

/// UIA control-type ids and their documented programmatic names (MSDN "UI Automation
/// Control Types"). Ids are listed numerically because the pinned `windows` crate
/// exports them as separate `UIA_*ControlTypeId` constants; the table is the probe's
/// readable form for evidence and for the target token's control signature.
pub const CONTROL_TYPE_NAMES: &[(i32, &str)] = &[
    (50000, "Button"),
    (50001, "Calendar"),
    (50002, "CheckBox"),
    (50003, "ComboBox"),
    (50004, "Edit"),
    (50005, "Hyperlink"),
    (50006, "Image"),
    (50007, "ListItem"),
    (50008, "List"),
    (50009, "Menu"),
    (50010, "MenuBar"),
    (50011, "MenuItem"),
    (50012, "ProgressBar"),
    (50013, "RadioButton"),
    (50014, "ScrollBar"),
    (50015, "Slider"),
    (50016, "Spinner"),
    (50017, "StatusBar"),
    (50018, "Tab"),
    (50019, "TabItem"),
    (50020, "Text"),
    (50021, "ToolBar"),
    (50022, "ToolTip"),
    (50023, "Tree"),
    (50024, "TreeItem"),
    (50025, "Custom"),
    (50026, "Group"),
    (50027, "Thumb"),
    (50028, "DataGrid"),
    (50029, "DataItem"),
    (50030, "Document"),
    (50031, "SplitButton"),
    (50032, "Window"),
    (50033, "Pane"),
    (50034, "Header"),
    (50035, "HeaderItem"),
    (50036, "Table"),
    (50037, "TitleBar"),
    (50038, "Separator"),
    (50039, "SemanticZoom"),
    (50040, "AppBar"),
];

/// Documented programmatic control-type name, or `"Unknown"` for an id outside the
/// current UIA set (never guessed into a neighbouring type).
pub fn control_type_name(control_type_id: i32) -> &'static str {
    for (id, name) in CONTROL_TYPE_NAMES {
        if *id == control_type_id {
            return name;
        }
    }
    "Unknown"
}

/// COM/UIA status codes used by the mapping below (uiautomationcore.h / winerror.h).
/// They are restated numerically because the pinned crate exports some of them under
/// feature-gated modules only.
pub const E_ACCESSDENIED_HR: i32 = 0x8007_0005u32 as i32;
pub const E_NOINTERFACE_HR: i32 = 0x8000_4002u32 as i32;
pub const E_INVALIDARG_HR: i32 = 0x8007_0057u32 as i32;
pub const UIA_E_ELEMENTNOTAVAILABLE_HR: i32 = 0x8004_0201u32 as i32;

/// Maps a failed HRESULT to the refusal the contract fixes for it.
///
/// Only the two mappings the issued scope names are applied to domain outcomes:
/// access denied and "element not available". A pattern that is not supported is an
/// `unsupported` capture; anything else stays a typed transport failure so the host
/// never mistakes an unexpected provider error for a domain answer.
pub fn classify_hresult(code: i32) -> ErrorCode {
    match code {
        E_ACCESSDENIED_HR => ErrorCode::AccessDenied,
        UIA_E_ELEMENTNOTAVAILABLE_HR => ErrorCode::TargetLost,
        // `GetCurrentPatternAs` casts the pattern to the requested interface, so a
        // missing TextPattern surfaces as E_NOINTERFACE; some providers report
        // E_INVALIDARG for an unavailable pattern.
        E_NOINTERFACE_HR | E_INVALIDARG_HR => ErrorCode::NoTextPattern,
        _ => ErrorCode::UiaError,
    }
}

/// Is this failure the documented "this control does not support the pattern"
/// case?
///
/// A provider that does not support a pattern is not required to fail: it may
/// answer the pattern query with a success HRESULT and no pattern object, which
/// the binding surfaces as an error carrying `S_OK`. "The call succeeded and
/// there is nothing to bind to" is precisely what *unsupported* means, so that
/// HRESULT is a domain answer; every other failure HRESULT stays a real failure.
pub fn is_absent_pattern(code: i32) -> bool {
    code == 0
}

/// Integrity level RIDs from winnt.h (not exported by the pinned crate).
/// MSDN "Mandatory Integrity Control": the RID is the last subauthority of the
/// mandatory label SID.
pub const SECURITY_MANDATORY_UNTRUSTED_RID: u32 = 0x0000;
pub const SECURITY_MANDATORY_LOW_RID: u32 = 0x1000;
pub const SECURITY_MANDATORY_MEDIUM_RID: u32 = 0x2000;
pub const SECURITY_MANDATORY_HIGH_RID: u32 = 0x3000;
pub const SECURITY_MANDATORY_SYSTEM_RID: u32 = 0x4000;
pub const SECURITY_MANDATORY_PROTECTED_PROCESS_RID: u32 = 0x5000;

/// A target is `elevated` only when its measured integrity RID is strictly higher than
/// this process's own RID.
pub fn integrity_is_higher(target_rid: u32, own_rid: u32) -> bool {
    target_rid > own_rid
}

/// Readable label for evidence; ranges are named by their documented lower bound.
pub fn integrity_label(rid: u32) -> &'static str {
    match rid {
        SECURITY_MANDATORY_UNTRUSTED_RID => "untrusted",
        SECURITY_MANDATORY_LOW_RID => "low",
        SECURITY_MANDATORY_MEDIUM_RID => "medium",
        SECURITY_MANDATORY_HIGH_RID => "high",
        SECURITY_MANDATORY_SYSTEM_RID => "system",
        SECURITY_MANDATORY_PROTECTED_PROCESS_RID => "protected",
        _ => "other",
    }
}

/// Domain answer of one capture (§4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Selected,
    Empty,
    Unsupported,
    Timeout,
    Ambiguous,
    Truncated,
    MultipleRanges,
    Protected,
    Denied,
    TargetLost,
    Elevated,
    Terminal,
}

impl Outcome {
    /// Exact wire word from §4; the host maps this, never a paraphrase.
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Selected => "selected",
            Outcome::Empty => "empty",
            Outcome::Unsupported => "unsupported",
            Outcome::Timeout => "timeout",
            Outcome::Ambiguous => "ambiguous",
            Outcome::Truncated => "truncated",
            Outcome::MultipleRanges => "multiple_ranges",
            Outcome::Protected => "protected",
            Outcome::Denied => "denied",
            Outcome::TargetLost => "target_lost",
            Outcome::Elevated => "elevated",
            Outcome::Terminal => "terminal",
        }
    }
}

/// Typed error codes carried in the `error` field of every response (§9.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCode {
    BadRequest,
    OversizeLine,
    UnknownOp,
    InvalidArg,
    DeadlineExceeded,
    UiaError,
    AccessDenied,
    TargetLost,
    ElevatedTarget,
    TerminalTarget,
    ProtectedField,
    EmptySelection,
    NoTextPattern,
    AmbiguousRange,
    MultipleRanges,
    Truncated,
    ResponseTooLarge,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            ErrorCode::BadRequest => "E_BAD_REQUEST",
            ErrorCode::OversizeLine => "E_OVERSIZE_LINE",
            ErrorCode::UnknownOp => "E_UNKNOWN_OP",
            ErrorCode::InvalidArg => "E_INVALID_ARG",
            ErrorCode::DeadlineExceeded => "E_DEADLINE_EXCEEDED",
            ErrorCode::UiaError => "E_UIA_ERROR",
            ErrorCode::AccessDenied => "E_ACCESS_DENIED",
            ErrorCode::TargetLost => "E_TARGET_LOST",
            ErrorCode::ElevatedTarget => "E_ELEVATED_TARGET",
            ErrorCode::TerminalTarget => "E_TERMINAL_TARGET",
            ErrorCode::ProtectedField => "E_PROTECTED_FIELD",
            ErrorCode::EmptySelection => "E_EMPTY_SELECTION",
            ErrorCode::NoTextPattern => "E_NO_TEXT_PATTERN",
            ErrorCode::AmbiguousRange => "E_AMBIGUOUS_RANGE",
            ErrorCode::MultipleRanges => "E_MULTIPLE_RANGES",
            ErrorCode::Truncated => "E_TRUNCATED",
            ErrorCode::ResponseTooLarge => "E_RESPONSE_TOO_LARGE",
        }
    }

    /// Informative code paired with a refusal outcome; `selected` carries none.
    pub fn for_outcome(outcome: Outcome) -> Option<ErrorCode> {
        match outcome {
            Outcome::Selected => None,
            Outcome::Empty => Some(ErrorCode::EmptySelection),
            Outcome::Unsupported => Some(ErrorCode::NoTextPattern),
            Outcome::Timeout => Some(ErrorCode::DeadlineExceeded),
            Outcome::Ambiguous => Some(ErrorCode::AmbiguousRange),
            Outcome::Truncated => Some(ErrorCode::Truncated),
            Outcome::MultipleRanges => Some(ErrorCode::MultipleRanges),
            Outcome::Protected => Some(ErrorCode::ProtectedField),
            Outcome::Denied => Some(ErrorCode::AccessDenied),
            Outcome::TargetLost => Some(ErrorCode::TargetLost),
            Outcome::Elevated => Some(ErrorCode::ElevatedTarget),
            Outcome::Terminal => Some(ErrorCode::TerminalTarget),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcome_words_match_the_issued_taxonomy() {
        let words = [
            Outcome::Selected,
            Outcome::Empty,
            Outcome::Unsupported,
            Outcome::Timeout,
            Outcome::Ambiguous,
            Outcome::Truncated,
            Outcome::MultipleRanges,
            Outcome::Protected,
            Outcome::Denied,
            Outcome::TargetLost,
            Outcome::Elevated,
            Outcome::Terminal,
        ]
        .map(Outcome::as_str);
        assert_eq!(
            words,
            [
                "selected",
                "empty",
                "unsupported",
                "timeout",
                "ambiguous",
                "truncated",
                "multiple_ranges",
                "protected",
                "denied",
                "target_lost",
                "elevated",
                "terminal",
            ]
        );
        for word in words {
            assert!(!word.is_empty() && word.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
        }
    }

    #[test]
    fn refusal_outcomes_carry_a_code_and_selected_does_not() {
        assert_eq!(ErrorCode::for_outcome(Outcome::Selected), None);
        assert_eq!(
            ErrorCode::for_outcome(Outcome::Empty),
            Some(ErrorCode::EmptySelection)
        );
        assert_eq!(
            ErrorCode::for_outcome(Outcome::Unsupported),
            Some(ErrorCode::NoTextPattern)
        );
        assert_eq!(
            ErrorCode::for_outcome(Outcome::Timeout),
            Some(ErrorCode::DeadlineExceeded)
        );
        assert_eq!(
            ErrorCode::for_outcome(Outcome::Ambiguous),
            Some(ErrorCode::AmbiguousRange)
        );
        assert_eq!(
            ErrorCode::for_outcome(Outcome::Truncated),
            Some(ErrorCode::Truncated)
        );
        assert_eq!(
            ErrorCode::for_outcome(Outcome::MultipleRanges),
            Some(ErrorCode::MultipleRanges)
        );
        assert_eq!(
            ErrorCode::for_outcome(Outcome::Protected),
            Some(ErrorCode::ProtectedField)
        );
        assert_eq!(
            ErrorCode::for_outcome(Outcome::Denied),
            Some(ErrorCode::AccessDenied)
        );
        assert_eq!(
            ErrorCode::for_outcome(Outcome::TargetLost),
            Some(ErrorCode::TargetLost)
        );
        assert_eq!(
            ErrorCode::for_outcome(Outcome::Elevated),
            Some(ErrorCode::ElevatedTarget)
        );
        assert_eq!(
            ErrorCode::for_outcome(Outcome::Terminal),
            Some(ErrorCode::TerminalTarget)
        );
    }

    #[test]
    fn hresult_mapping_covers_the_documented_cases() {
        assert_eq!(classify_hresult(E_ACCESSDENIED_HR), ErrorCode::AccessDenied);
        assert_eq!(
            classify_hresult(UIA_E_ELEMENTNOTAVAILABLE_HR),
            ErrorCode::TargetLost
        );
        assert_eq!(classify_hresult(E_NOINTERFACE_HR), ErrorCode::NoTextPattern);
        assert_eq!(classify_hresult(E_INVALIDARG_HR), ErrorCode::NoTextPattern);
        // UIA_E_ELEMENTNOTENABLED and every other failure stay transport-level.
        assert_eq!(classify_hresult(0x8004_0200u32 as i32), ErrorCode::UiaError);
        assert_eq!(classify_hresult(0x8000_4005u32 as i32), ErrorCode::UiaError);
    }

    #[test]
    fn a_success_status_with_no_pattern_object_means_unsupported() {
        // Measured on this build: a list control answers `GetCurrentPattern`
        // with S_OK and no pattern object, and the binding reports that as an
        // error carrying 0. That is a capability answer, not a failure.
        assert!(is_absent_pattern(0));
        // Every other failure keeps its own meaning — in particular a provider
        // that is broken must not be read as merely incapable.
        for code in [
            E_ACCESSDENIED_HR,
            E_NOINTERFACE_HR,
            E_INVALIDARG_HR,
            UIA_E_ELEMENTNOTAVAILABLE_HR,
            0x8004_0200u32 as i32,
        ] {
            assert!(!is_absent_pattern(code), "0x{code:08x} is a real failure");
        }
    }

    #[test]
    fn capture_cap_arithmetic_covers_unit_and_byte_boundaries() {
        // At the cap in both units and bytes: accepted.
        assert!(!exceeds_capture_cap(MAX_CAPTURE_BYTES, MAX_CAPTURE_BYTES));
        // One unit past the cap: necessarily over the byte cap.
        assert!(exceeds_capture_cap(
            MAX_CAPTURE_BYTES + 1,
            MAX_CAPTURE_BYTES + 1
        ));
        // Multi-byte characters: under the unit cap, over the byte cap.
        assert!(exceeds_capture_cap(
            MAX_CAPTURE_BYTES,
            MAX_CAPTURE_BYTES * 2
        ));
        // Empty selection is not over any cap.
        assert!(!exceeds_capture_cap(0, 0));
        // The requested unit limit detects every over-cap selection.
        assert_eq!(MAX_CAPTURE_UNITS, MAX_CAPTURE_BYTES as i32 + 1);
    }

    #[test]
    fn terminal_classes_match_known_hosts_without_blocking_shared_web_classes() {
        assert!(is_terminal_window_class("ConsoleWindowClass"));
        assert!(is_terminal_window_class("CASCADIA_HOSTING_WINDOW_CLASS"));
        assert!(is_terminal_window_class("mintty"));
        assert!(is_terminal_window_class("PuTTY"));
        assert!(is_terminal_window_class("org.wezfurlong.wezterm"));
        assert!(is_terminal_window_class("com.mitchellh.ghostty"));
        assert!(!is_terminal_window_class("Chrome_WidgetWin_1"));
        assert!(!is_terminal_window_class("Notepad"));
        assert!(!is_terminal_window_class("consolewindowclass"));
        assert!(!is_terminal_window_class(""));
    }

    #[test]
    fn terminal_elements_catch_embedded_terminals_without_blocking_editors() {
        assert!(is_terminal_element("xterm-helper-textarea", ""));
        assert!(is_terminal_element("xterm-screen", ""));
        assert!(is_terminal_element("terminal-wrapper", ""));
        assert!(is_terminal_element("Terminal-Input", ""));
        assert!(is_terminal_element("terminal-canvas", ""));
        assert!(is_terminal_element("JediTermPanel", ""));
        assert!(is_terminal_element("", "workbench.panel.terminal"));
        assert!(is_terminal_element("", "workbench.view.terminal"));
        assert!(is_terminal_element("", "terminal.integrated.1"));
        assert!(is_terminal_element("", "jediterm.session"));
        assert!(!is_terminal_element(
            "inputarea monaco-mouse-cursor-text",
            ""
        ));
        assert!(!is_terminal_element(
            "monaco-editor",
            "workbench.parts.editor"
        ));
        assert!(!is_terminal_element("Edit", "editor-main"));
        assert!(!is_terminal_element("", ""));
    }

    #[test]
    fn control_type_table_is_consistent() {
        for (id, name) in CONTROL_TYPE_NAMES {
            assert_eq!(control_type_name(*id), *name);
            assert!(name.chars().all(|c| c.is_ascii_alphanumeric()));
        }
        assert_eq!(control_type_name(50004), "Edit");
        assert_eq!(control_type_name(50030), "Document");
        assert_eq!(control_type_name(50007), "ListItem");
        assert_eq!(control_type_name(49999), "Unknown");
        // Ids are unique and strictly increasing.
        for pair in CONTROL_TYPE_NAMES.windows(2) {
            assert!(pair[0].0 < pair[1].0);
        }
    }

    #[test]
    fn integrity_comparison_is_strict_and_labelled() {
        assert!(!integrity_is_higher(
            SECURITY_MANDATORY_MEDIUM_RID,
            SECURITY_MANDATORY_MEDIUM_RID
        ));
        assert!(integrity_is_higher(
            SECURITY_MANDATORY_HIGH_RID,
            SECURITY_MANDATORY_MEDIUM_RID
        ));
        assert!(!integrity_is_higher(
            SECURITY_MANDATORY_LOW_RID,
            SECURITY_MANDATORY_MEDIUM_RID
        ));
        assert_eq!(integrity_label(SECURITY_MANDATORY_MEDIUM_RID), "medium");
        assert_eq!(integrity_label(SECURITY_MANDATORY_HIGH_RID), "high");
        assert_eq!(integrity_label(0x2100), "other");
        // A medium-plus token is still above medium and below high.
        assert!(integrity_is_higher(0x2100, SECURITY_MANDATORY_MEDIUM_RID));
        assert!(!integrity_is_higher(0x2100, SECURITY_MANDATORY_HIGH_RID));
    }
}
