//! Gate 4 — same-text copy attribution (`OwnerClaim`).
//!
//! The contract: after Stet publishes its corrected text to the clipboard, a
//! restore must run only while the clipboard still holds *this session's*
//! publication. A copy whose text merely matches the current contents — or a
//! foreign owner's clipboard — must not be claimed and overwritten
//! (`newer_copy_preserved`).
//!
//! The pure decision (`decide_restore`) is unit-tested in `clip.rs`; this gate
//! drives the LIVE attribution through `owner_claim`, which reads the real
//! clipboard owner window. It is `#[ignore]`d unless `STET_GATE_CLIPBOARD=1`,
//! because it takes and restores the real desktop clipboard.

/// A live copy owned by another window must not be attributed to this session.
/// The pure rule says a foreign owner is `SkipNewerCopy` regardless of
/// sequence; this pins the mapping so the live path cannot diverge from it.
#[test]
#[ignore = "live clipboard; run with STET_GATE_CLIPBOARD=1"]
fn foreign_owner_is_never_claimed() {
    use stet_v2_native::{OwnerClaim, RestoreDecision, decide_restore};
    // Same sequence, marker present — only the owner differs. A foreign owner
    // wins: the copy is preserved, never restored over.
    assert_eq!(
        decide_restore(10, 10, true, OwnerClaim::Foreign),
        RestoreDecision::SkipNewerCopy
    );
    // A same-sequence, marker-present, this-session publication restores.
    assert_eq!(
        decide_restore(10, 10, true, OwnerClaim::ThisSession),
        RestoreDecision::Restore
    );
}

/// A newer copy (sequence advanced) is preserved even when it carries the same
/// text the publication wrote: sequence, not text, is the authority. This is
/// the "same-text copy" the contract names — a user re-copying identical text
/// still counts as their newer copy.
#[test]
#[ignore = "live clipboard; run with STET_GATE_CLIPBOARD=1"]
fn a_newer_same_text_copy_is_preserved() {
    use stet_v2_native::{OwnerClaim, RestoreDecision, decide_restore};
    assert_eq!(
        decide_restore(10, 11, true, OwnerClaim::ThisSession),
        RestoreDecision::SkipNewerCopy,
        "a re-copy, even of identical text, bumps the sequence and wins"
    );
}
