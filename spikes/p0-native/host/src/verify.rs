//! Post-injection verification (§6) and the single-use undo token.
//!
//! Verification observes the live range through the sidecar's `read_range`
//! (sending `expected_sha256`; the returned text is compared locally):
//! observed bytes equal to the expected transformed bytes ⇒ `verified`;
//! otherwise `uncertain` with the observed bytes recorded. Never a replay.
//!
//! Only `verified` creates an in-memory undo token: single use, ≤5 minutes,
//! and the live range must still match before the undo text is returned.

use crate::sha256;
use crate::sidecar::ReadRangeReply;
use crate::state::{Resolution, UncertainReason};

/// §6: undo tokens expire after 5 minutes.
pub const UNDO_TTL_MS: u64 = 5 * 60 * 1000;

/// Pure verification decision: byte equality on the observed text.
/// `None` (no read-back) and mismatches are `uncertain`, never `verified`.
pub fn decide_verification(observed: Option<&str>, expected: &str) -> Resolution {
    match observed {
        Some(text) if text == expected => Resolution::Verified,
        Some(_) => Resolution::Uncertain(UncertainReason::ReadbackMismatch),
        None => Resolution::Uncertain(UncertainReason::NoReadback),
    }
}

/// Judge a sidecar `read_range` reply against `expected`. The child's own
/// `matches_expected` is evidence only; the comparison is on the returned
/// text, locally.
pub fn decide_read_range(reply: &ReadRangeReply, expected: &str) -> Resolution {
    decide_verification(reply.text.as_deref(), expected)
}

/// Map a verification transport failure onto `uncertain`: the sidecar dying
/// between injection and verification is `verify_unavailable`, never a
/// silent pass.
pub fn decide_unavailable() -> Resolution {
    Resolution::Uncertain(UncertainReason::VerifyUnavailable)
}

/// Expected transformed bytes and their fingerprint, for evidence.
pub fn expectation(transformed: &str) -> (usize, String) {
    (transformed.len(), sha256::hex_digest_str(transformed))
}

/// A single-use in-memory undo token, created only on `verified`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UndoToken {
    original_text: String,
    created_at_ms: u64,
    consumed: bool,
}

impl UndoToken {
    /// Create the token. `verified` must be true — construction refuses
    /// (`None`) otherwise, so an unverified job can never mint one.
    pub fn issue(verified: bool, original_text: &str, now_ms: u64) -> Option<UndoToken> {
        if !verified {
            return None;
        }
        Some(UndoToken {
            original_text: original_text.to_string(),
            created_at_ms: now_ms,
            consumed: false,
        })
    }

    /// Consume the token: returns the original text only once, only within
    /// [`UNDO_TTL_MS`], and only when the live range still matches
    /// `expected_live` (the transformed text still present).
    pub fn consume(&mut self, live_text: &str, expected_live: &str, now_ms: u64) -> Option<String> {
        if self.consumed {
            return None;
        }
        if now_ms.saturating_sub(self.created_at_ms) > UNDO_TTL_MS {
            return None;
        }
        if live_text != expected_live {
            return None;
        }
        self.consumed = true;
        Some(self.original_text.clone())
    }

    pub fn is_consumed(&self) -> bool {
        self.consumed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_is_verified_mismatch_is_uncertain() {
        assert_eq!(
            decide_verification(Some("HELLO"), "HELLO"),
            Resolution::Verified
        );
        assert_eq!(
            decide_verification(Some("HELLO!"), "HELLO"),
            Resolution::Uncertain(UncertainReason::ReadbackMismatch)
        );
        assert_eq!(
            decide_verification(None, "HELLO"),
            Resolution::Uncertain(UncertainReason::NoReadback)
        );
    }

    #[test]
    fn read_range_reply_compared_locally() {
        let reply = ReadRangeReply {
            text: Some("HELLO".to_string()),
            text_utf8_len: 5,
            text_sha256: String::new(),
            matches_expected: Some(false),
            read_source: Some("range_matches_document".to_string()),
            provider_text_len: Some(5),
            text_units: Some(5),
            document_units_total: Some(11),
            provider_text_units: Some(5),
        };
        // The child's verdict is ignored; the bytes match.
        assert_eq!(decide_read_range(&reply, "HELLO"), Resolution::Verified);
        let missing = ReadRangeReply {
            text: None,
            text_utf8_len: 0,
            text_sha256: String::new(),
            matches_expected: None,
            read_source: None,
            provider_text_len: None,
            text_units: None,
            document_units_total: None,
            provider_text_units: None,
        };
        assert_eq!(
            decide_read_range(&missing, "HELLO"),
            Resolution::Uncertain(UncertainReason::NoReadback)
        );
    }

    #[test]
    fn unavailable_is_uncertain() {
        assert_eq!(
            decide_unavailable(),
            Resolution::Uncertain(UncertainReason::VerifyUnavailable)
        );
    }

    #[test]
    fn undo_token_single_use_bounded_and_gated() {
        assert!(UndoToken::issue(false, "hi", 0).is_none());
        let mut token = UndoToken::issue(true, "hi", 1000).expect("verified issues");
        assert_eq!(
            token.consume("HELLO", "HELLO", 1000 + UNDO_TTL_MS),
            Some("hi".to_string())
        );
        assert!(token.is_consumed());
        // Second use fails.
        assert_eq!(token.consume("HELLO", "HELLO", 1001), None);
        // Expired token fails.
        let mut stale = UndoToken::issue(true, "hi", 0).expect("verified issues");
        assert_eq!(stale.consume("HELLO", "HELLO", UNDO_TTL_MS + 1), None);
        // Live range moved on: no undo.
        let mut moved = UndoToken::issue(true, "hi", 5000).expect("verified issues");
        assert_eq!(moved.consume("OTHER", "HELLO", 5001), None);
    }
}
