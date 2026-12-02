//! Post-injection verification (§6) and the single-use undo token.
//!
//! Native verification requires a complete document: exact unchanged prefix
//! and suffix, with the replacement matching the inserted text modulo the
//! line-ending style a clipboard paste legitimately rewrites. A matching
//! selected substring or a matching total length is
//! not proof, and no caller may re-derive the verdict: [`decide_verification`]
//! is the only place it is made.
//!
//! Only `verified` creates an in-memory undo token: single use, ≤5 minutes,
//! and the live range must still match before the undo text is returned.

use crate::sha256;
use crate::state::{Resolution, UncertainReason};
use crate::token::SelectionRange;

/// §6: undo tokens expire after 5 minutes.
pub const UNDO_TTL_MS: u64 = 5 * 60 * 1000;

/// Pure verification decision for one complete-document read-back.
///
/// This is the *single* place the verdict is made: a caller compares an
/// observed document with [`DocumentExpectation`] and reads the resolution
/// here, rather than re-deriving it from substring or length checks.
///
/// The document must match the expectation apart from the line-ending style
/// a clipboard paste legitimately rewrites: `CF_UNICODETEXT` carries CRLF
/// ([`crate::clip::clipboard_text`]), so a replacement written with LF or CR
/// may read back as CRLF and must still verify. `None` (no read-back) is
/// `NoReadback` and every other difference — a changed prefix or suffix, a
/// dropped, duplicated or re-cased unit, or growth outside the replaced
/// range — is `ReadbackMismatch`. Neither ever returns `Verified`.
pub fn decide_verification(
    observed: Option<&str>,
    expected: &DocumentExpectation<'_>,
) -> Resolution {
    let Some(middle) = observed.and_then(|document| {
        document
            .strip_prefix(expected.prefix)
            .and_then(|rest| rest.strip_suffix(expected.suffix))
    }) else {
        // No read-back at all, or a prefix/suffix that is not the document's.
        return match observed {
            Some(_) => Resolution::Uncertain(UncertainReason::ReadbackMismatch),
            None => Resolution::Uncertain(UncertainReason::NoReadback),
        };
    };
    // The prefix and suffix above are byte-identical, so nothing outside the
    // replacement changed. Inside it, the middle must carry the replacement's
    // characters, allowing only the line-ending style differences a clipboard
    // paste legitimately causes.
    if crate::clip::paste_text_matches(expected.replacement, middle) {
        Resolution::Verified
    } else {
        Resolution::Uncertain(UncertainReason::ReadbackMismatch)
    }
}

/// Content-free readback diagnostics recorded on `uncertain(readback_mismatch)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadbackDiagnostic {
    pub prefix_matched: bool,
    pub suffix_matched: bool,
    pub middle_matched: bool,
    pub doc_changed_from_original: bool,
    pub observed_units: usize,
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

    /// Whether this read-back proves the edit. Not a decision the caller may
    /// re-derive: the verdict is made once, in [`decide_verification`].
    pub fn matches(&self, observed: &str) -> bool {
        decide_verification(Some(observed), self).is_verified()
    }

    pub fn replacement_in<'b>(&self, observed: &'b str) -> Option<&'b str> {
        observed
            .strip_prefix(self.prefix)?
            .strip_suffix(self.suffix)
    }

    /// Content-free boundary and change diagnostics for `uncertain(readback_mismatch)`.
    pub fn diagnose(&self, observed: &str) -> ReadbackDiagnostic {
        let after_prefix = observed.strip_prefix(self.prefix);
        let prefix_matched = after_prefix.is_some();
        let suffix_matched = match after_prefix {
            Some(rest) => rest.ends_with(self.suffix),
            None => observed.ends_with(self.suffix),
        };
        let middle_matched = after_prefix
            .and_then(|rest| rest.strip_suffix(self.suffix))
            .is_some_and(|middle| crate::clip::paste_text_matches(self.replacement, middle));
        ReadbackDiagnostic {
            prefix_matched,
            suffix_matched,
            middle_matched,
            doc_changed_from_original: observed != self.original,
            observed_units: observed.encode_utf16().count(),
        }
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

    pub fn expires_at_ms(&self) -> u64 {
        self.created_at_ms.saturating_add(UNDO_TTL_MS)
    }
    pub fn is_live(&self, now_ms: u64) -> bool {
        !self.consumed && now_ms <= self.expires_at_ms()
    }

    pub fn is_consumed(&self) -> bool {
        self.consumed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_single_decision_accepts_only_line_endings_inside_the_replacement() {
        // The captured document is Windows-native CRLF: the clipboard rewrite
        // adds nothing. The replacement carries one break, so the paste may
        // read back with that break as CRLF and nothing else may differ.
        let expected = DocumentExpectation::new(
            "p\r\nfirst\r\nsecond\r\ns",
            SelectionRange::new(3, 16),
            "first\r\nsecond",
            "FIRST\r\nSECOND",
        )
        .unwrap();
        for accepted in ["p\r\nFIRST\r\nSECOND\r\ns", "p\r\nFIRST\rSECOND\r\ns"] {
            assert_eq!(
                decide_verification(Some(accepted), &expected),
                Resolution::Verified,
                "{accepted:?}"
            );
            assert!(expected.matches(accepted), "{accepted:?}");
        }
        // The same growth in the prefix or the suffix is outside the range.
        for wrong in ["p\r\r\nFIRST\r\nSECOND\r\ns", "p\r\nFIRST\r\nSECOND\r\r\ns"] {
            assert_eq!(
                decide_verification(Some(wrong), &expected),
                Resolution::Uncertain(UncertainReason::ReadbackMismatch),
                "{wrong:?}"
            );
            assert!(!expected.matches(wrong), "{wrong:?}");
        }
        // A duplicated break inside the replacement is a different logical
        // text, not a CRLF rewrite.
        for wrong in [
            "p\r\nFIRST\r\r\nSECOND\r\ns",
            "p\r\nFIRST\r\n\r\nSECOND\r\ns",
        ] {
            assert_eq!(
                decide_verification(Some(wrong), &expected),
                Resolution::Uncertain(UncertainReason::ReadbackMismatch),
                "{wrong:?}"
            );
            assert!(!expected.matches(wrong), "{wrong:?}");
        }
        // No read-back is uncertain, never verified.
        assert_eq!(
            decide_verification(None, &expected),
            Resolution::Uncertain(UncertainReason::NoReadback)
        );
        // A dropped replacement is still a mismatch.
        assert_eq!(
            decide_verification(Some("p\r\nFIRST\r\ns"), &expected),
            Resolution::Uncertain(UncertainReason::ReadbackMismatch)
        );
    }

    #[test]
    fn line_endings_may_change_for_every_break_in_the_replacement() {
        // Two breaks in the replacement: each may read back as CRLF.
        let wide = DocumentExpectation::new(
            "x\r\nA\r\nB\r\nC\r\ny",
            SelectionRange::new(3, 10),
            "A\r\nB\r\nC",
            "P\r\nQ\r\nR",
        )
        .unwrap();
        assert_eq!(
            decide_verification(Some("x\r\nP\rQ\rR\r\ny"), &wide),
            Resolution::Verified
        );
        // An extra break in the suffix's line ending is a real difference.
        assert_eq!(
            decide_verification(Some("x\r\nP\rQ\rR\r\r\ny"), &wide),
            Resolution::Uncertain(UncertainReason::ReadbackMismatch)
        );
        assert!(!wide.matches("x\r\nP\rQ\rR\r\r\ny"));
    }

    #[test]
    fn every_other_document_difference_still_refuses() {
        let expected = DocumentExpectation::new(
            "prefix 😀 hello\r\nsuffix",
            SelectionRange::new(10, 15),
            "hello",
            "Hello",
        )
        .unwrap();
        assert_eq!(
            decide_verification(Some("prefix 😀 Hello\r\nsuffix"), &expected),
            Resolution::Verified
        );
        for wrong in [
            // The replacement was not applied.
            "prefix 😀 hello\r\nsuffix",
            // A changed prefix or suffix.
            "Prefix 😀 Hello\r\nsuffix",
            "prefix 😀 Hello\r\nSuffix",
            // A dropped or duplicated unit.
            "prefix 😀 Hllo\r\nsuffix",
            "prefix 😀 Hello Hello\r\nsuffix",
            // A re-cased unit.
            "prefix 😀 hELLO\r\nsuffix",
            // Line-ending growth outside the replacement.
            "prefix 😀 Hello\nsuffix",
        ] {
            assert_eq!(
                decide_verification(Some(wrong), &expected),
                Resolution::Uncertain(UncertainReason::ReadbackMismatch),
                "{wrong:?}"
            );
            assert!(!expected.matches(wrong), "{wrong:?}");
        }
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

    #[test]
    fn middle_tolerates_nbsp_and_bom_while_prefix_and_suffix_stay_exact() {
        let expected = DocumentExpectation::new(
            "prefix hello world suffix",
            SelectionRange::new(7, 18),
            "hello world",
            "Hello world!",
        )
        .unwrap();
        assert_eq!(
            decide_verification(Some("prefix Hello\u{a0}world!\u{feff} suffix"), &expected),
            Resolution::Verified
        );
        // Same NBSP or BOM outside the replaced middle in prefix/suffix still mismatches.
        assert_eq!(
            decide_verification(Some("prefix\u{a0}Hello world! suffix"), &expected),
            Resolution::Uncertain(UncertainReason::ReadbackMismatch)
        );
        assert_eq!(
            decide_verification(Some("prefix Hello world!\u{feff}suffix"), &expected),
            Resolution::Uncertain(UncertainReason::ReadbackMismatch)
        );
        // Real case/content drift inside the middle still mismatches.
        assert_eq!(
            decide_verification(Some("prefix hello world! suffix"), &expected),
            Resolution::Uncertain(UncertainReason::ReadbackMismatch)
        );
    }

    #[test]
    fn diagnostic_reports_prefix_suffix_middle_and_document_change() {
        let expected =
            DocumentExpectation::new("pre foo suf", SelectionRange::new(4, 7), "foo", "bar")
                .unwrap();
        let matched = expected.diagnose("pre bar suf");
        assert_eq!(
            matched,
            ReadbackDiagnostic {
                prefix_matched: true,
                suffix_matched: true,
                middle_matched: true,
                doc_changed_from_original: true,
                observed_units: 11,
            }
        );
        let unchanged = expected.diagnose("pre foo suf");
        assert_eq!(
            unchanged,
            ReadbackDiagnostic {
                prefix_matched: true,
                suffix_matched: true,
                middle_matched: false,
                doc_changed_from_original: false,
                observed_units: 11,
            }
        );
        let prefix_shifted = expected.diagnose("PRE bar suf");
        assert_eq!(
            prefix_shifted,
            ReadbackDiagnostic {
                prefix_matched: false,
                suffix_matched: true,
                middle_matched: false,
                doc_changed_from_original: true,
                observed_units: 11,
            }
        );
    }
}
