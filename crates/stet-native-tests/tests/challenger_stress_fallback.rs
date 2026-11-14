//! Adversarial stress test probes for Stet native selection and non-UIA fallback.
mod common;

use common::{Fixture, GATE_LOCK, StandinScript, fixture_pid, session_with_clipboard};

#[test]
fn non_uia_empty_copied_text_is_refused_known_empty() {
    let _guard = GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new(123, fixture_pid(), "hello world", "hello");
    let script = StandinScript {
        outcome: "unsupported".to_string(),
        ..Default::default()
    };
    let mut session = session_with_clipboard(
        &fixture,
        &script,
        &["pre=old clipboard", "copy=", "inserted=4"],
    );
    let error = match session.capture(1, 0x78) {
        Err(error) => error,
        Ok(_) => panic!("empty copy in non-uia fallback must be refused"),
    };
    assert!(
        error.contains("refused(known_empty)"),
        "Expected refused(known_empty), got: {error}"
    );
}

#[test]
fn fallback_with_witness_password_is_refused_protected() {
    let _guard = GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new(123, fixture_pid(), "secret password", "secret");
    let script = StandinScript {
        outcome: "selected".to_string(),
        is_password: true,
        ..Default::default()
    };
    let mut session = session_with_clipboard(
        &fixture,
        &script,
        &["pre=old clipboard", "copy=secret", "inserted=4"],
    );
    let error = match session.capture(1, 0x78) {
        Err(error) => error,
        Ok(_) => panic!("password control in fallback must be refused"),
    };
    assert!(
        error.contains("refused(protected)"),
        "Expected refused(protected), got: {error}"
    );
}

#[test]
fn non_uia_target_loss_when_foreground_window_changes() {
    let _guard = GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
    // Simulate user switching away from window during capture
    {
        let mut win = fixture.window.lock().unwrap();
        win.foreground = false;
    }
    let error = match session.capture(1, 0x78) {
        Err(error) => error,
        Ok(_) => panic!("target loss when foreground changed must be refused"),
    };
    assert!(
        error.contains("refused(target_lost)"),
        "Expected refused(target_lost), got: {error}"
    );
}

#[test]
fn non_uia_target_loss_when_process_exits() {
    let _guard = GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
    // Simulate target process exiting/killed before or during capture
    {
        let mut win = fixture.window.lock().unwrap();
        win.exists = false;
    }
    let error = match session.capture(1, 0x78) {
        Err(error) => error,
        Ok(_) => panic!("target loss when process exits must be refused"),
    };
    assert!(
        error.contains("refused(target_lost)"),
        "Expected refused(target_lost), got: {error}"
    );
}

#[test]
fn non_uia_fallback_records_correct_signature_and_provenance() {
    let _guard = GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
    let captured = session.capture(1, 0x78).expect("capture should succeed");
    assert_eq!(captured.original(), "hello");
    assert!(captured.capture_method().is_fallback());
    let prov = captured.provenance_summary();
    assert_eq!(prov["method"].as_str(), Some("clipboard_capture"));
    assert_eq!(session.capture_clipboard_verdict(), "restored");
}

#[test]
fn non_uia_fallback_timeout_when_copy_fails() {
    let _guard = GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new(123, fixture_pid(), "hello world", "hello");
    let script = StandinScript {
        outcome: "unsupported".to_string(),
        ..Default::default()
    };
    // No "copy=..." in clipboard script simulates application not responding to Ctrl+C
    let mut session =
        session_with_clipboard(&fixture, &script, &["pre=old clipboard", "inserted=4"]);
    let error = match session.capture(1, 0x78) {
        Err(error) => error,
        Ok(_) => panic!("copy timeout must be refused"),
    };
    assert!(
        error.contains("refused(timeout)"),
        "Expected refused(timeout), got: {error}"
    );
}

#[test]
fn non_uia_fallback_refuses_when_sidecar_hangs_or_crashes_mid_transaction() {
    let _guard = GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new(123, fixture_pid(), "hello world", "hello");
    let clipboard = &[
        "pre=old clipboard",
        "copy=hello",
        "restored=old clipboard",
        "inserted=10",
    ];

    // Initial fallback capture sends `capture` (#1), `capture` witness (#2),
    // and preflight `read_range` (#3); `replace()` sends the verification
    // `read_range` (#4) where the hang or crash occurs.
    for (label, hang_after, crash_after) in [("hang", Some(3), None), ("crash", None, Some(3))] {
        let script = StandinScript {
            outcome: "unsupported".to_string(),
            hang_after,
            crash_after,
            ..Default::default()
        };
        let mut session = session_with_clipboard(&fixture, &script, clipboard);
        let mut captured = session
            .capture(1, 0x78)
            .expect("initial unsupported fallback capture before failure must succeed");
        let delivery = session.replace(&mut captured, 1, "HELLO", &Default::default());
        assert_ne!(delivery.outcome, "verified", "{label}: {delivery:?}");
        assert_eq!(delivery.inserted_events, 0, "{label}: {delivery:?}");
        assert_eq!(delivery.clipboard, "untouched", "{label}: {delivery:?}");
        assert!(!delivery.undo_available, "{label}: {delivery:?}");
    }
}

#[test]
fn non_uia_fallback_records_window_only_evidence_and_refuses_on_focus_loss() {
    let _guard = GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
    let mut captured = session
        .capture(1, 0x78)
        .expect("non-uia capture should succeed");
    let first = session.replacement_check();
    assert_eq!(first["admitted_on_window_only"], true, "check={first}");
    assert_eq!(first["content_carried_from_capture"], true, "check={first}");
    assert_eq!(first["document_reread"], false, "check={first}");
    assert_eq!(first["selection_reread"], false, "check={first}");
    // A control with no text pattern was never read, so nothing may claim a fresh comparison.
    for unread in [
        "document_matches",
        "selected_text_matches",
        "selection_range_matches",
        "runtime_identity_matches",
        "control_signature_matches",
        "window_stable",
    ] {
        assert!(first.get(unread).is_none(), "{unread} in {first}");
    }

    let delivery = session.replace(&mut captured, 1, "HELLO", &Default::default());
    assert_eq!(delivery.outcome, "refused(test_injection_disabled)");
    let check = session.replacement_check();
    assert_eq!(check["admitted_on_window_only"], true, "check={check}");
    assert_eq!(check["foreground_window_matches"], true, "check={check}");
    assert_eq!(check["process_lifetime_matches"], true, "check={check}");

    // The only identity this control can prove is its window and process, so losing focus
    // must still refuse and must say that nothing was admitted.
    let mut session_lost = session_with_clipboard(
        &fixture,
        &script,
        &["pre=old clipboard", "copy=hello", "inserted=4"],
    );
    let mut captured_lost = session_lost
        .capture(2, 0x78)
        .expect("initial capture should succeed");
    {
        let mut win = fixture.window.lock().unwrap();
        win.foreground = false;
    }
    let delivery_lost = session_lost.replace(&mut captured_lost, 2, "HELLO", &Default::default());
    assert_eq!(delivery_lost.outcome, "refused(target_mismatch)");
    let lost = session_lost.replacement_check();
    assert_eq!(lost["admitted_on_window_only"], false, "check={lost}");
    assert_eq!(lost["foreground_window_matches"], false, "check={lost}");
}
