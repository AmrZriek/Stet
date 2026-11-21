//! Adversarial stress test probes for Stet native selection and non-UIA fallback.
mod common;

use common::{Fixture, GATE_LOCK, StandinScript, fixture_pid, session_with_clipboard};

#[test]
fn queued_shortcut_without_its_original_window_refuses_before_capture() {
    let _guard = GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new(123, fixture_pid(), "another editor", "another");
    let mut session = common::session_with(&fixture, &StandinScript::default());
    // No real window can match this deliberately impossible press-time identity.
    let result = session.capture_from(1, 0x78, Some((0, 0, 0)));
    assert_eq!(
        result.err().as_deref(),
        Some("refused(shortcut_target_changed)")
    );
}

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
fn witnessed_fallback_refuses_when_fresh_selection_cannot_be_read() {
    let _guard = GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new(123, fixture_pid(), "hello world", "hello");
    let clipboard = &[
        "pre=old clipboard",
        "copy=hello",
        "restored=old clipboard",
        "inserted=10",
    ];

    // The regular capture is unsupported, then two witness reads prove the selection.
    // The next witness read must succeed before Replace can touch the clipboard.
    for (label, hang_after, crash_after) in [("hang", Some(3), None), ("crash", None, Some(3))] {
        let script = StandinScript {
            outcome: "selected".to_string(),
            hang_after,
            crash_after,
            ..Default::default()
        };
        let mut session = session_with_clipboard(&fixture, &script, clipboard);
        let mut captured = session
            .capture(1, 0x78)
            .expect("capture with a complete witness must succeed");
        let delivery = session.replace(&mut captured, 1, "HELLO", &Default::default());
        assert_ne!(
            delivery.outcome, "refused(test_injection_disabled)",
            "{label}: {delivery:?}"
        );
        assert_eq!(delivery.inserted_events, 0, "{label}: {delivery:?}");
        assert_eq!(delivery.clipboard, "untouched", "{label}: {delivery:?}");
        assert!(!delivery.undo_available, "{label}: {delivery:?}");
    }
}

#[test]
fn clipboard_only_capture_preserves_review_but_cannot_replace() {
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
        .expect("clipboard capture for review");
    assert_eq!(captured.original(), "hello");
    assert_eq!(captured.provenance_summary()["replaceable"], false);
    let delivery = session.replace(&mut captured, 1, "HELLO", &Default::default());
    assert_eq!(delivery.outcome, "refused(selection_unverifiable)");
    assert_eq!(delivery.clipboard, "untouched");
    assert_eq!(delivery.inserted_events, 0);
    assert!(!delivery.undo_available);
}
