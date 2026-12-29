#![cfg(windows)]

//! Gate 9: the single clipboard fallback. UIA is scripted `unsupported`; the
//! witness and read_range still answer from the same synthetic document. No
//! real clipboard, input or user document is touched.
mod common;

use common::{Fixture, GATE_LOCK, StandinScript, fixture_pid, session_with_clipboard};

#[test]
fn unsupported_capture_with_witness_uses_the_copy_and_restores() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = Fixture::new(123, fixture_pid(), "hello world", "hello");
    let script = StandinScript {
        outcome: "selected".to_string(),
        ..Default::default()
    };
    let mut session = session_with_clipboard(
        &fixture,
        &script,
        &["pre=old clipboard", "copy=hello", "inserted=4"],
    );
    let captured = session.capture(1, 0x78).expect("fallback capture");
    assert_eq!(captured.original(), "hello");
    assert!(
        captured.capture_method().is_fallback(),
        "the token must record the clipboard method"
    );
    assert_eq!(session.capture_clipboard_verdict(), "restored");
}

#[test]
fn copied_text_that_does_not_match_the_witness_slice_is_refused() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = Fixture::new(123, fixture_pid(), "hello world", "hello");
    let script = StandinScript {
        outcome: "selected".to_string(),
        ..Default::default()
    };
    let mut session = session_with_clipboard(
        &fixture,
        &script,
        &["pre=old clipboard", "copy=not-the-selection", "inserted=4"],
    );
    let error = match session.capture(1, 0x78) {
        Err(error) => error,
        Ok(_) => panic!("mismatch must refuse"),
    };
    assert!(error.contains("refused(ambiguous)"), "{error}");
}

#[test]
fn an_empty_copied_text_is_refused() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = Fixture::new(123, fixture_pid(), "hello world", "hello");
    let script = StandinScript {
        outcome: "selected".to_string(),
        ..Default::default()
    };
    let mut session = session_with_clipboard(
        &fixture,
        &script,
        &["pre=old clipboard", "copy=", "inserted=4"],
    );
    let error = match session.capture(1, 0x78) {
        Err(error) => error,
        Ok(_) => panic!("empty copy must refuse"),
    };
    assert!(error.contains("refused(known_empty)"), "{error}");
}

#[test]
fn a_scripted_newer_copy_is_preserved_and_not_overwritten() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = Fixture::new(123, fixture_pid(), "hello world", "hello");
    let script = StandinScript {
        outcome: "selected".to_string(),
        ..Default::default()
    };
    let mut session = session_with_clipboard(
        &fixture,
        &script,
        &[
            "pre=old clipboard",
            "copy=hello",
            "inserted=4",
            "newer_before_restore=true",
        ],
    );
    let captured = session.capture(1, 0x78).expect("fallback capture");
    assert_eq!(captured.original(), "hello");
    assert_eq!(session.capture_clipboard_verdict(), "newer_copy_preserved");
}

#[test]
fn unsupported_capture_with_windowless_uia_element_hwnd_zero_succeeds() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = Fixture::new(123, fixture_pid(), "hello world", "hello");
    let script = StandinScript {
        outcome: "selected".to_string(),
        ..Default::default()
    };
    // Real Chromium / Electron / WebView2 / WPF elements have no own native HWND
    // (`CurrentNativeWindowHandle() == 0`) while residing inside top-level `hwnd == 123`.
    let config = stet_v2_native::SidecarConfig {
        exe: common::standin_exe(),
        args: Vec::new(),
        first_response_budget_ms: 250,
    };
    let _ = session_with_clipboard(
        &fixture,
        &script,
        &["pre=old clipboard", "copy=hello", "inserted=4"],
    );
    unsafe {
        std::env::set_var("STET_STANDIN_ELEMENT_HWND", "0");
    }
    let mut session = stet_v2_native::NativeSession::start_for_test_with_clipboard(
        config,
        std::sync::Arc::clone(&fixture.window),
        &["pre=old clipboard", "copy=hello", "inserted=4"],
    )
    .expect("test session starts");
    let captured = session
        .capture(1, 0x78)
        .expect("windowless UIA element fallback capture should succeed");
    assert_eq!(captured.original(), "hello");
    assert!(captured.capture_method().is_fallback());
    assert_eq!(
        captured.provenance_summary()["method"].as_str(),
        Some("clipboard_capture")
    );
}

#[test]
fn gate9_non_uia_fallback_with_unsupported_witness_succeeds() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = Fixture::new(123, fixture_pid(), "hello world", "hello");
    let script = StandinScript {
        outcome: "unsupported".to_string(),
        ..Default::default()
    };
    let mut session = session_with_clipboard(
        &fixture,
        &script,
        &["pre=old clipboard", "copy=hello", "inserted=4"],
    );
    let captured = session.capture(1, 0x78).expect("non-uia fallback capture");
    assert_eq!(captured.original(), "hello");
    assert!(captured.capture_method().is_fallback());
    assert_eq!(session.capture_clipboard_verdict(), "restored");
}
