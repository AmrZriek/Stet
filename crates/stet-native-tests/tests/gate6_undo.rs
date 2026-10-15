//! Production undo orchestration with a different-length Unicode correction.
//! The simulated session must reach the explicit no-injection boundary; stale
//! original comparisons or reused pre-replacement authority fail this test.
mod common;
use common::{Fixture, GATE_LOCK, StandinScript, session_with};

#[test]
fn verified_undo_uses_live_corrected_range_and_is_single_use() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = Fixture::new(
        123,
        common::fixture_pid(),
        "prefix the big 😀 cat suffix",
        "the big 😀 cat",
    );
    let mut session = session_with(&fixture, &StandinScript::default());
    let captured = session.seed_verified_undo_for_test("teh cat").unwrap();
    assert!(session.undo_available());
    let delivery = session.undo(&captured, &Default::default());
    assert_eq!(delivery.outcome, "refused(test_injection_disabled)");
    assert_eq!(delivery.inserted_events, 0);
    assert_eq!(delivery.clipboard, "untouched");
    assert!(delivery.undo_copy_original);
    assert!(!session.undo_available());
    assert_eq!(
        session.undo(&captured, &Default::default()).outcome,
        "refused(undo_not_minted)"
    );
}

#[test]
fn lost_target_cannot_undo_even_with_a_verified_grant() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = Fixture::new(
        123,
        common::fixture_pid(),
        "prefix the cat suffix",
        "the cat",
    );
    let mut session = session_with(&fixture, &StandinScript::default());
    let captured = session.seed_verified_undo_for_test("teh cat").unwrap();
    fixture.window.lock().unwrap().exists = false;
    let delivery = session.undo(&captured, &Default::default());
    assert_eq!(delivery.outcome, "refused(target_lost)");
    assert_eq!(delivery.inserted_events, 0);
    assert_eq!(delivery.clipboard, "untouched");
}
