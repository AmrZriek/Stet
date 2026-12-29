#![cfg(windows)]

//! Pure foreign-owner policy and an explicitly enabled REAL same-text re-copy.
#[test]
fn foreign_owner_policy_never_claims_restoration() {
    use stet_v2_native::{OwnerClaim, RestoreDecision, decide_restore};
    assert_eq!(
        decide_restore(10, 10, true, OwnerClaim::Foreign),
        RestoreDecision::SkipNewerCopy
    );
}
#[test]
#[ignore = "mutates clipboard; requires STET_GATE_CLIPBOARD=1 and the built clipboard helper"]
fn live_same_text_copy_preserves_newer_publication() {
    stet_v2_native::test_support::same_text_copy().unwrap();
}
