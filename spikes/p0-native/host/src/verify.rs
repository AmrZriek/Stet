//! Post-injection verification (§6) and the single-use undo token.
//!
//! Native verification requires a complete document: exact unchanged prefix
//! and suffix, with permitted line-ending conversion only in the replacement.
//! A matching selected substring or a matching total length is not proof.
//!
//! Only `verified` creates an in-memory undo token: single use, ≤5 minutes,
//! and the live range must still match before the undo text is returned.

use crate::sha256;
use crate::state::{Resolution, UncertainReason};
use crate::token::SelectionRange;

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

/// Complete-document expectation, built only from a proved UTF-16 selection.
pub struct DocumentExpectation<'a> {
    pub original: &'a str,
    pub replacement: &'a str,
    prefix: &'a str,
    suffix: &'a str,
    pub original_units: usize,
    pub expected_units: usize,
}

impl<'a> DocumentExpectation<'a> {
    pub fn new(
        document: &'a str,
        range: SelectionRange,
        selected: &str,
        replacement: &'a str,
    ) -> Option<Self> {
        let start = usize::try_from(range.start).ok()?;
        let end = usize::try_from(range.end).ok()?;
        if start >= end {
            return None;
        }
        let mut start_byte = None;
        let mut end_byte = None;
        let mut units = 0usize;
        for (byte, ch) in document.char_indices() {
            if units == start {
                start_byte = Some(byte);
            }
            if units == end {
                end_byte = Some(byte);
            }
            units += ch.len_utf16();
        }
        if units == end {
            end_byte = Some(document.len());
        }
        let (start_byte, end_byte) = (start_byte?, end_byte?);
        if document.get(start_byte..end_byte)? != selected {
            return None;
        }
        Some(Self {
            original: document,
            replacement,
            prefix: &document[..start_byte],
            suffix: &document[end_byte..],
            original_units: units,
            expected_units: units
                .checked_sub(end - start)?
                .checked_add(replacement.encode_utf16().count())?,
        })
    }

    pub fn matches(&self, observed: &str) -> bool {
        observed
            .strip_prefix(self.prefix)
            .and_then(|middle| middle.strip_suffix(self.suffix))
            .is_some_and(|middle| crate::clip::paste_text_matches(self.replacement, middle))
    }

    pub fn expected_document(&self) -> String {
        let mut text =
            String::with_capacity(self.prefix.len() + self.replacement.len() + self.suffix.len());
        text.push_str(self.prefix);
        text.push_str(self.replacement);
        text.push_str(self.suffix);
        text
    }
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
    fn whole_document_proof_preserves_context_and_uses_utf16_offsets() {
        let original = "prefix 😀 hello\r\nsuffix";
        let expected =
            DocumentExpectation::new(original, SelectionRange::new(10, 15), "hello", "HELLO")
                .unwrap();
        assert!(expected.matches("prefix 😀 HELLO\r\nsuffix"));
        for wrong in [
            "PREFIX 😀 HELLO\r\nsuffix",
            "prefix 😀 HELLO\r\nSUFFIX",
            "prefix 😀 HELLO\nsuffix",
            "prefix 😀 HELLO HELLO\r\nsuffix",
        ] {
            assert!(!expected.matches(wrong), "{wrong:?}");
        }
        assert!(
            DocumentExpectation::new(original, SelectionRange::new(8, 15), "hello", "HELLO",)
                .is_none()
        );
        assert!(
            DocumentExpectation::new(original, SelectionRange::new(10, 14), "hello", "HELLO",)
                .is_none()
        );
    }

    #[test]
    fn only_replacement_line_endings_may_change() {
        let expected = DocumentExpectation::new(
            "p\r\nfirst\r\nsecond\r\ns",
            SelectionRange::new(3, 16),
            "first\r\nsecond",
            "FIRST\r\nSECOND",
        )
        .unwrap();
        assert!(expected.matches("p\r\nFIRST\nSECOND\r\ns"));
        assert!(!expected.matches("p\nFIRST\nSECOND\r\ns"));
        assert!(!expected.matches("p\r\nFIRST\nSECOND\ns"));
    }

    #[test]
    fn repeated_text_unicode_expansion_and_invalid_ranges_do_not_guess() {
        let expected = DocumentExpectation::new(
            "hello 😀 hello ß end",
            SelectionRange::new(9, 16),
            "hello ß",
            "HELLO SS",
        )
        .unwrap();
        assert!(expected.matches("hello 😀 HELLO SS end"));
        assert!(!expected.matches("HELLO 😀 hello SS end"));
        assert_eq!(expected.expected_units, expected.original_units + 1);
        for range in [
            SelectionRange::new(-1, 2),
            SelectionRange::new(2, 1),
            SelectionRange::new(6, 7),
            SelectionRange::new(0, 100),
        ] {
            assert!(DocumentExpectation::new("hello 😀", range, "hello", "HELLO").is_none());
        }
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
