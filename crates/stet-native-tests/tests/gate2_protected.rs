//! Gate 2 — password/elevated target refused before any injection.
//!
//! The contract: a password (or elevated) control must be refused before the
//! paste chord is sent, and nothing is written to the document or the clipboard.
//! The stand-in reports the captured control as a password control
//! (`is_password:true`, `protected` refusal on the revalidation capture), which
//! is exactly what the real sidecar's UIA `IsPassword` check produces.

mod common;

use common::{Fixture, GATE_LOCK, StandinScript, session_with};

/// A password control is refused before injection: the session never reaches
/// `live_send_paste_chord`, the original is retained, and the clipboard is
/// untouched. Whether `capture` refuses outright or `replace` refuses, both are
/// the contract's pre-injection refusal.
#[test]
fn password_target_refused_before_injection() {
    let _guard = GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new(
        0x00AB_CDEE_1234_5678,
        common::spawn_live_pid(),
        "hunter2",
        "hunter2",
    );
    let script = StandinScript {
        is_password: true,
        ..Default::default()
    };
    let mut session = session_with(&fixture, &script);
    match session.capture(1, 0x74) {
        Err(err) => assert!(
            err.contains("protected") || err.contains("target_lost"),
            "a password control must be refused, got {err}"
        ),
        Ok(mut captured) => {
            let delivery = session.replace(&mut captured, 1, "CORRECTED", &Default::default());
            assert!(
                delivery.outcome.starts_with("refused("),
                "a password control must refuse before injection, got {}",
                delivery.outcome
            );
            assert_eq!(delivery.inserted_events, 0, "no input was sent");
            assert!(!delivery.undo_available);
            assert_eq!(delivery.clipboard, "untouched", "clipboard untouched");
        }
    }
}

/// An elevated target is refused on the same pre-injection path. The stand-in
/// reports the capture as `elevated`; the session must refuse rather than
/// attempt an injection into a window it may not own.
#[test]
fn elevated_target_refused_before_injection() {
    let _guard = GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new(
        0x00AB_CDEE_1234_5678,
        common::spawn_live_pid(),
        "secret text",
        "secret",
    );
    let script = StandinScript {
        outcome: "elevated".to_string(),
        ..Default::default()
    };
    let mut session = session_with(&fixture, &script);
    match session.capture(2, 0x74) {
        Err(err) => assert!(
            err.contains("elevated") || err.contains("target_lost") || err.contains("denied"),
            "an elevated target must be refused, got {err}"
        ),
        Ok(mut captured) => {
            let delivery = session.replace(&mut captured, 2, "CORRECTED", &Default::default());
            assert!(
                delivery.outcome.starts_with("refused("),
                "an elevated target must refuse before injection, got {}",
                delivery.outcome
            );
            assert_eq!(delivery.inserted_events, 0);
            assert_eq!(delivery.clipboard, "untouched");
        }
    }
}
