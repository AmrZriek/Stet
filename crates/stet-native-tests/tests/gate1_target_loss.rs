//! Gate 1 — lost/recreated target and hwnd reuse by another process.
//!
//! The contract: once the captured window is gone, or its handle now belongs to
//! a different process, the session must refuse (`refused(target_lost)` /
//! `uncertain(...)`) rather than replace into the wrong window. The original is
//! retained and nothing is committed.
//!
//! This is driven entirely through the foreground seam plus the stand-in's
//! capture outcome: injecting the conditions a real lost/reused target would
//! produce, and asserting the production path's verdict. It never creates,
//! focuses, or destroys a real window, and sends no input.

mod common;

use common::{Fixture, GATE_LOCK, StandinScript, session_with};

/// A token whose recorded hwnd now has a different foreground owner: the target
/// was lost. `capture` re-validates liveness (the hwnd must be a real window
/// owned by a live process) before the sidecar is even consulted, so a
/// fabricated/reused hwnd is refused as `target_lost` right there — the
/// original is retained and nothing is committed.
#[test]
fn hwnd_reused_by_another_process_refuses() {
    let _guard = GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // A live second process, so the pid liveness half of the check passes and
    // the refusal comes from the hwnd/foreground identity, not a dead pid.
    let other_pid = common::spawn_live_pid();
    let reused_hwnd: u64 = 0x00AB_CDEE_1234_5678;
    let fixture = Fixture::new(reused_hwnd, other_pid, "hello world", "hello");
    let script = StandinScript::default();
    let mut session = session_with(&fixture, &script);
    // Either capture refuses outright (the hwnd is not a live window), or it
    // captures and replace refuses: both are the contract's refusal, and both
    // retain the original with no commit.
    match session.capture(1, 0x74) {
        Err(err) => assert!(
            err.contains("target_lost"),
            "a reused hwnd must refuse target_lost, got {err}"
        ),
        Ok(mut captured) => {
            assert_eq!(captured.original(), "hello");
            let delivery = session.replace(&mut captured, 1, "HELLO", &Default::default());
            assert!(
                delivery.outcome.starts_with("refused("),
                "a reused/lost target must refuse, got {}",
                delivery.outcome
            );
            assert!(!delivery.undo_available, "a refusal mints no undo token");
            assert_eq!(delivery.clipboard, "untouched", "no clipboard was touched");
        }
    }
}

/// The window no longer exists at all: the sidecar reports the capture as
/// `target_lost`, which is what a live revalidation of a destroyed window
/// produces. If capture itself already refuses, that is the same outcome.
#[test]
fn destroyed_target_refuses() {
    let _guard = GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let other_pid = common::spawn_live_pid();
    let fixture = Fixture::new(0x00AB_CDEE_1234_5678, other_pid, "hello world", "hello");
    let script = StandinScript {
        outcome: "target_lost".to_string(),
        ..Default::default()
    };
    let mut session = session_with(&fixture, &script);
    match session.capture(2, 0x74) {
        Err(err) => assert!(
            err.contains("target_lost"),
            "a destroyed target must refuse target_lost, got {err}"
        ),
        Ok(mut captured) => {
            let delivery = session.replace(&mut captured, 2, "HELLO", &Default::default());
            assert!(
                delivery.outcome.starts_with("refused(")
                    || delivery.outcome.starts_with("uncertain("),
                "a destroyed target must refuse or be uncertain, got {}",
                delivery.outcome
            );
            assert!(!delivery.undo_available);
            assert_eq!(delivery.clipboard, "untouched");
        }
    }
}
