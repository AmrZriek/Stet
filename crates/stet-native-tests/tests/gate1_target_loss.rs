#![cfg(windows)]

//! Lost/reused target AFTER a successful production capture, using simulated OS facts.
mod common;
use common::{Fixture, GATE_LOCK, StandinScript, session_with};

#[test]
fn target_lost_or_reused_after_capture_refuses_before_publication() {
    let _guard = GATE_LOCK.lock().unwrap();
    for reused in [false, true] {
        let fixture = Fixture::new(123, common::fixture_pid(), "hello world", "hello");
        let mut session = session_with(&fixture, &StandinScript::default());
        let mut captured = session
            .capture(1, 0x78)
            .expect("baseline capture must reach the sidecar and succeed");
        assert_eq!(captured.original(), "hello");
        if reused {
            fixture.window.lock().unwrap().pid += 1;
        } else {
            fixture.window.lock().unwrap().exists = false;
        }
        let delivery = session.replace(&mut captured, 1, "HELLO", &Default::default());
        assert_eq!(delivery.outcome, "refused(target_lost)");
        assert_eq!(delivery.clipboard, "untouched");
        assert_eq!(delivery.inserted_events, 0);
    }
}
