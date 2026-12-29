#![cfg(windows)]

//! Input accounting, certainty and the no-replay / single-attempt invariants.
//!
//! Every case drives the production `NativeSession::capture`/`replace`
//! orchestration against the scripted stand-in. The simulated session stops at
//! the explicit injection boundary (`refused(test_injection_disabled)`), which
//! is exactly where these invariants live: replacement authority is consumed
//! before anything can be attempted, a delivery never claims a replacement it
//! did not observe, and a second commit on the same proof is never admitted.
//! Nothing here injects live input or touches the interactive clipboard.
mod common;
use common::{Fixture, GATE_LOCK, StandinScript, session_with};
use stet_v2_native::Cancellation;

fn fixture() -> Fixture {
    Fixture::new(123, common::fixture_pid(), "hello world", "hello")
}

#[test]
fn a_refused_commit_consumes_authority_and_never_replays() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = fixture();
    let mut session = session_with(&fixture, &StandinScript::default());
    let mut captured = session.capture(1, 0x78).expect("baseline capture");
    assert_eq!(captured.original(), "hello");

    let first = session.replace(&mut captured, 1, "HELLO", &Default::default());
    assert_eq!(first.outcome, "refused(test_injection_disabled)");
    assert_eq!(first.inserted_events, 0);
    assert_eq!(first.clipboard, "untouched");
    assert!(first.proof_consumed);
    assert!(!first.undo_available);
    // The original is retained for the whole proof.
    assert_eq!(captured.original(), "hello");

    // No second attempt is admitted on the same proof, and the retry cannot
    // have reached the target: no events, no clipboard settlement.
    let replay = session.replace(&mut captured, 1, "HELLO", &Default::default());
    assert_eq!(replay.outcome, "refused(stale_job)");
    assert_eq!(replay.inserted_events, 0);
    assert_eq!(replay.clipboard, "untouched");
    assert!(replay.proof_consumed);
}

#[test]
fn authority_is_consumed_even_when_the_target_is_lost() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = fixture();
    let mut session = session_with(&fixture, &StandinScript::default());
    let mut captured = session.capture(1, 0x78).expect("baseline capture");
    fixture.window.lock().unwrap().exists = false;
    let lost = session.replace(&mut captured, 1, "HELLO", &Default::default());
    assert_eq!(lost.outcome, "refused(target_lost)");
    assert_eq!(lost.inserted_events, 0);
    assert_eq!(lost.clipboard, "untouched");
    assert!(lost.proof_consumed);
    assert_eq!(captured.original(), "hello");
    // A lost target is a refusal, not a pause: restoring the target must not
    // let the same proof be retried.
    fixture.window.lock().unwrap().exists = true;
    let retry = session.replace(&mut captured, 1, "HELLO", &Default::default());
    assert_eq!(retry.outcome, "refused(stale_job)");
    assert_eq!(retry.inserted_events, 0);
    assert!(retry.proof_consumed);
}

#[test]
fn a_proof_belongs_to_exactly_one_job() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = fixture();
    let mut session = session_with(&fixture, &StandinScript::default());
    let mut first = session.capture(1, 0x78).expect("capture for job 1");
    let mut second = session.capture(2, 0x78).expect("capture for job 2");
    // A commit naming the other job is refused and does not burn either proof.
    let wrong_first = session.replace(&mut first, 2, "HELLO", &Default::default());
    assert_eq!(wrong_first.outcome, "refused(stale_job)");
    assert!(!wrong_first.proof_consumed);
    let wrong_second = session.replace(&mut second, 1, "HELLO", &Default::default());
    assert_eq!(wrong_second.outcome, "refused(stale_job)");
    assert!(!wrong_second.proof_consumed);
    // Each proof is still usable only by its own job, and each is consumed by
    // that one attempt.
    let consumed = session.replace(&mut first, 1, "HELLO", &Default::default());
    assert_eq!(consumed.outcome, "refused(test_injection_disabled)");
    assert!(consumed.proof_consumed);
    let replay = session.replace(&mut first, 1, "HELLO", &Default::default());
    assert_eq!(replay.outcome, "refused(stale_job)");
    assert!(replay.proof_consumed);
}

#[test]
fn cancellation_before_commit_writes_nothing_and_burns_the_proof() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = fixture();
    let mut session = session_with(&fixture, &StandinScript::default());
    let mut captured = session.capture(1, 0x78).expect("baseline capture");
    let cancel = Cancellation::default();
    cancel.cancel();
    let delivery = session.replace(&mut captured, 1, "HELLO", &cancel);
    assert_eq!(delivery.outcome, "cancelled");
    assert_eq!(delivery.inserted_events, 0);
    assert_eq!(delivery.clipboard, "untouched");
    assert!(delivery.proof_consumed);
    assert!(!delivery.undo_available);
    assert_eq!(captured.original(), "hello");
    // Cancellation is terminal for this proof: no replay even with a fresh
    // cancellation token.
    assert_eq!(
        session
            .replace(&mut captured, 1, "HELLO", &Default::default())
            .outcome,
        "refused(stale_job)"
    );
}

#[test]
fn an_empty_or_oversize_result_never_reaches_an_attempt() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = fixture();
    let mut session = session_with(&fixture, &StandinScript::default());
    let mut empty = session.capture(1, 0x78).expect("capture for job 1");
    let refused = session.replace(&mut empty, 1, "", &Default::default());
    assert_eq!(refused.outcome, "refused(empty_result)");
    assert_eq!(refused.inserted_events, 0);
    assert_eq!(refused.clipboard, "untouched");
    assert_eq!(
        session
            .replace(&mut empty, 1, "HELLO", &Default::default())
            .outcome,
        "refused(stale_job)"
    );

    let mut oversized = session.capture(2, 0x78).expect("capture for job 2");
    let too_large = "a".repeat(100_001);
    let refused = session.replace(&mut oversized, 2, &too_large, &Default::default());
    assert_eq!(refused.outcome, "refused(input_too_large)");
    assert_eq!(refused.inserted_events, 0);
    assert!(!session.undo_available());
}

#[test]
fn no_verified_replacement_means_no_undo_authority() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = fixture();
    let mut session = session_with(&fixture, &StandinScript::default());
    let mut captured = session.capture(1, 0x78).expect("baseline capture");
    let delivery = session.replace(&mut captured, 1, "HELLO", &Default::default());
    assert_ne!(delivery.outcome, "verified");
    assert!(!delivery.undo_available);
    // Only a proven replacement mints a live, expiring undo token.
    assert!(!session.undo_available());
    assert_eq!(session.undo_expires_at_ms(), None);
    let undo = session.undo(&captured, &Default::default());
    assert_eq!(undo.outcome, "refused(undo_not_minted)");
    assert_eq!(undo.inserted_events, 0);
    assert_eq!(undo.clipboard, "untouched");
    assert!(undo.undo_copy_original);
}
