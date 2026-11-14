//! Adversarial stress test probes for Stet core protection.
//! Tests break_runs paragraph blank line clamping and signature_token markdown delimiter handling.

use stet_v2_core::protection::{ProtectedDocument, ProtectionError, full_correction};

fn apply(document: &ProtectedDocument, from: &str, to: &str) -> String {
    let masked = document.masked();
    assert!(masked.contains(from), "{from:?} not in {masked:?}");
    masked.replace(from, to)
}

fn refused_layout(document: &ProtectedDocument, reply: &str) {
    assert_eq!(
        document.reconstruct(reply),
        Err(ProtectionError::LayoutMismatch),
        "Expected LayoutMismatch for reply: {reply:?}"
    );
}

fn refused_syntax(document: &ProtectedDocument, reply: &str) {
    assert_eq!(
        document.reconstruct(reply),
        Err(ProtectionError::SyntaxMismatch),
        "Expected SyntaxMismatch for reply: {reply:?}"
    );
}

// ---------------------------------------------------------------------------
// Group 1: break_runs paragraph blank line clamping & text deletion checks
// ---------------------------------------------------------------------------

#[test]
fn break_runs_rejects_dropping_middle_paragraph() {
    let source = "First paragraph.\n\nSecond paragraph to delete.\n\nThird paragraph.";
    let document = full_correction(source, &[]).unwrap();
    // Model deletes the second paragraph entirely
    let reply = "First paragraph.\n\nThird paragraph.";
    refused_layout(&document, reply);
}

#[test]
fn break_runs_rejects_dropping_first_paragraph() {
    let source = "First paragraph to delete.\n\nSecond paragraph.\n\nThird paragraph.";
    let document = full_correction(source, &[]).unwrap();
    let reply = "Second paragraph.\n\nThird paragraph.";
    refused_layout(&document, reply);
}

#[test]
fn break_runs_rejects_dropping_last_paragraph() {
    let source = "First paragraph.\n\nSecond paragraph.\n\nThird paragraph to delete.";
    let document = full_correction(source, &[]).unwrap();
    let reply = "First paragraph.\n\nSecond paragraph.";
    refused_layout(&document, reply);
}

#[test]
fn break_runs_rejects_replacing_middle_paragraph_with_blank_lines() {
    let source = "First paragraph.\n\nSecond paragraph to delete.\n\nThird paragraph.";
    let document = full_correction(source, &[]).unwrap();
    // Model deletes the second paragraph and leaves 4 blank line breaks
    let reply = "First paragraph.\n\n\n\nThird paragraph.";
    refused_layout(&document, reply);
}

#[test]
fn break_runs_rejects_merging_paragraphs_into_single_line_break() {
    let source = "First paragraph.\n\nSecond paragraph.";
    let document = full_correction(source, &[]).unwrap();
    // Model collapses paragraph separation (2 newlines) into a soft break (1 newline)
    let reply = "First paragraph.\nSecond paragraph.";
    refused_layout(&document, reply);
}

#[test]
fn break_runs_rejects_merging_paragraphs_into_space() {
    let source = "First paragraph.\n\nSecond paragraph.";
    let document = full_correction(source, &[]).unwrap();
    let reply = "First paragraph. Second paragraph.";
    refused_layout(&document, reply);
}

#[test]
fn break_runs_rejects_internal_line_break_deletion_in_multiline_paragraph() {
    let source = "Line one\nLine two\nLine three\n\nNext paragraph.";
    let document = full_correction(source, &[]).unwrap();
    // Model drops the line break between Line two and Line three
    let reply = "Line one\nLine two Line three\n\nNext paragraph.";
    refused_layout(&document, reply);
}

// ---------------------------------------------------------------------------
// Group 2: Extreme newline counts (10+), single newlines, trailing & leading
// ---------------------------------------------------------------------------

#[test]
fn extreme_newline_counts_10_plus_normalized_to_2_is_admitted() {
    let source = "Paragraph one.\n\n\n\n\n\n\n\n\n\n\n\nParagraph two."; // 12 newlines
    let document = full_correction(source, &[]).unwrap();
    let reply = "Paragraph one.\n\nParagraph two."; // 2 newlines
    assert_eq!(document.reconstruct(reply), Ok(reply.to_string()));
}

#[test]
fn extreme_newline_counts_10_plus_retained_verbatim_is_admitted() {
    let source = "Paragraph one.\n\n\n\n\n\n\n\n\n\nParagraph two."; // 10 newlines
    let document = full_correction(source, &[]).unwrap();
    assert_eq!(document.reconstruct(source), Ok(source.to_string()));
}

#[test]
fn extreme_newline_counts_10_plus_reduced_to_3_is_admitted() {
    let source = "Paragraph one.\n\n\n\n\n\n\n\n\n\nParagraph two."; // 10 newlines
    let document = full_correction(source, &[]).unwrap();
    let reply = "Paragraph one.\n\n\nParagraph two."; // 3 newlines -> clamped to 2
    assert_eq!(document.reconstruct(reply), Ok(reply.to_string()));
}

#[test]
fn extreme_newline_counts_10_plus_collapsed_to_1_is_refused() {
    let source = "Paragraph one.\n\n\n\n\n\n\n\n\n\nParagraph two."; // 10 newlines (clamped to 2)
    let document = full_correction(source, &[]).unwrap();
    let reply = "Paragraph one.\nParagraph two."; // 1 newline (clamped to 1) -> 1 != 2
    refused_layout(&document, reply);
}

#[test]
fn single_newline_split_into_paragraph_is_refused() {
    let source = "Line one.\nLine two."; // 1 newline
    let document = full_correction(source, &[]).unwrap();
    let reply = "Line one.\n\nLine two."; // 2 newlines
    refused_layout(&document, reply);
}

#[test]
fn trailing_blank_lines_in_original_restored_when_model_trims() {
    let source = "Paragraph text.\n\n\n\n\n"; // 5 trailing newlines
    let document = full_correction(source, &[]).unwrap();
    let reply = "Paragraph text."; // model trimmed tail
    assert_eq!(document.reconstruct(reply), Ok(source.to_string()));
}

#[test]
fn trailing_blank_lines_added_by_model_is_refused() {
    let source = "Paragraph text.\n\n";
    let document = full_correction(source, &[]).unwrap();
    let reply = "Paragraph text.\n\n\n\n\n\n"; // model added 4 extra trailing newlines
    refused_layout(&document, reply);
}

#[test]
fn leading_blank_lines_restored_when_model_trims() {
    let source = "\n\n\nParagraph text.";
    let document = full_correction(source, &[]).unwrap();
    let reply = "Paragraph text."; // model trimmed leading blank lines
    assert_eq!(document.reconstruct(reply), Ok(source.to_string()));
}

#[test]
fn leading_blank_lines_added_by_model_is_refused() {
    let source = "Paragraph text.";
    let document = full_correction(source, &[]).unwrap();
    let reply = "\n\nParagraph text."; // model added leading blank lines
    refused_layout(&document, reply);
}

// ---------------------------------------------------------------------------
// Group 3: Complex Markdown formatting & punctuation trimming
// ---------------------------------------------------------------------------

#[test]
fn markdown_bold_with_trailing_comma_refinement_is_admitted() {
    let source = "hello **world** , next";
    let document = full_correction(source, &[]).unwrap();
    let reply = apply(&document, " , next", ", next");
    assert_eq!(
        document.reconstruct(&reply),
        Ok("hello **world**, next".to_string())
    );
}

#[test]
fn markdown_italic_with_exclamation_refinement_is_admitted() {
    let source = "look at *this* ! wow";
    let document = full_correction(source, &[]).unwrap();
    let reply = apply(&document, " ! wow", "! wow");
    assert_eq!(
        document.reconstruct(&reply),
        Ok("look at *this*! wow".to_string())
    );
}

#[test]
fn markdown_nested_bold_italic_with_punctuation_is_admitted() {
    let source = "here is _*test*_ ! done";
    let document = full_correction(source, &[]).unwrap();
    let reply = apply(&document, " ! done", "! done");
    assert_eq!(
        document.reconstruct(&reply),
        Ok("here is _*test*_! done".to_string())
    );
}

#[test]
fn markdown_link_with_trailing_colon_refinement_is_admitted() {
    // In Stet, links matching [text](url) are protected hazards (__STET_0_0__)
    let source = "visit [Docs](https://example.com) : now";
    let document = full_correction(source, &[]).unwrap();
    let reply = apply(&document, " : now", ": now");
    assert_eq!(
        document.reconstruct(&reply),
        Ok("visit [Docs](https://example.com): now".to_string())
    );
}

#[test]
fn markdown_delimiter_mutation_is_refused() {
    let source = "here is **bold** text";
    let document = full_correction(source, &[]).unwrap();
    // The markdown delimiters are protected atoms (__STET_0_0__ and __STET_0_1__).
    // If the model alters or drops them, it triggers MarkerMismatch.
    let raw_reply = "here is *bold* text";
    assert_eq!(
        document.reconstruct(raw_reply),
        Err(ProtectionError::MarkerMismatch)
    );

    // If the model preserves the delimiter markers but injects unauthorized delimiters into prose:
    let injected_reply = apply(&document, "bold", "~bold~");
    refused_syntax(&document, &injected_reply);
}

#[test]
fn markdown_inventing_delimiters_in_prose_is_refused() {
    let source = "hello world";
    let document = full_correction(source, &[]).unwrap();
    let reply = "hello **world**";
    refused_syntax(&document, reply);
}

#[test]
fn markdown_inline_code_preserves_internal_punctuation() {
    let source = "use `fn test(a: i32, b: i32) -> bool;` here.";
    let document = full_correction(source, &[]).unwrap();
    // Code block is a protected atom; model cannot alter it
    for (_, atom) in document.protected() {
        assert!(atom.contains("fn test(a: i32, b: i32) -> bool;"));
    }
}

// ---------------------------------------------------------------------------
// Group 4: Adversarial edge cases on punctuation and mixed newline runs
// ---------------------------------------------------------------------------

#[test]
fn markdown_various_prose_punctuation_adjacent_to_formatting_is_admitted() {
    // Tests: quotes, semicolon, colon, question mark, exclamation, etc.
    let cases = [
        (
            "see **important** ; note",
            " ; note",
            "; note",
            "see **important**; note",
        ),
        (
            "is this *really* ? yes",
            " ? yes",
            "? yes",
            "is this *really*? yes",
        ),
    ];

    for (src, from, to, expected) in cases {
        let doc = full_correction(src, &[]).unwrap();
        let reply = apply(&doc, from, to);
        assert_eq!(
            doc.reconstruct(&reply),
            Ok(expected.to_string()),
            "Failed case: {src} -> {reply}"
        );
    }

    // Adjustment of quote spacing around formatted words
    let quote_src = "quoted: \" *word* \" end";
    let doc = full_correction(quote_src, &[]).unwrap();
    let reply = doc
        .masked()
        .replace("quoted: \" ", "quoted: \"")
        .replace(" \" end", "\" end");
    assert_eq!(
        doc.reconstruct(&reply),
        Ok("quoted: \"*word*\" end".to_string())
    );
}

#[test]
fn break_runs_handles_crlf_and_whitespace_only_blank_lines() {
    // Blank lines containing spaces or tabs should still be recognized as blank lines
    let source = "Paragraph one.\r\n   \r\n\t  \r\nParagraph two.";
    let document = full_correction(source, &[]).unwrap();
    // Model normalizes to standard double LF
    let reply = "Paragraph one.\n\nParagraph two.";
    assert_eq!(document.reconstruct(reply), Ok(reply.to_string()));
}

#[test]
fn break_runs_preserves_multi_paragraph_structure_when_middle_normalizes() {
    // P1 (3 lines) -> P2 (4 lines) -> P3 (2 lines) -> P4 (5 lines)
    let source = "P1\n\n\nP2\n\n\n\nP3\n\nP4\n\n\n\n\nP5";
    let document = full_correction(source, &[]).unwrap();
    // Model normalizes all >2 blank lines to exactly 2 blank lines
    let normalized = "P1\n\nP2\n\nP3\n\nP4\n\nP5";
    assert_eq!(document.reconstruct(normalized), Ok(normalized.to_string()));

    // Model tries to drop P3 in the middle:
    let dropped_p3 = "P1\n\nP2\n\nP4\n\nP5";
    refused_layout(&document, dropped_p3);

    // Model tries to drop P5 at the end:
    let dropped_p5 = "P1\n\nP2\n\nP3\n\nP4";
    refused_layout(&document, dropped_p5);
}

#[test]
fn markdown_syntax_signature_rejects_ordered_list_and_image_marker_mutations() {
    let list_doc = full_correction("1. Teh first\n2. Teh second", &[]).unwrap();
    let list_masked = list_doc.masked().to_owned();
    assert_eq!(
        list_doc.reconstruct(&list_masked.replace("Teh", "The")),
        Ok("1. The first\n2. The second".to_owned())
    );
    // Injecting an invented ordered-list marker on a segment must be refused.
    refused_syntax(&list_doc, &list_masked.replace("Teh first", "2. The first"));

    // Stripping `!` in prose punctuation must never conflate link `[alt](u)` with image `![alt](u)`.
    let link_doc = full_correction("See [a](https://ex.test) teh note.", &[]).unwrap();
    let link_masked = link_doc.masked().to_owned();
    refused_syntax(
        &link_doc,
        &link_masked.replace("teh note", "![img](https://ex.test)"),
    );
    assert_eq!(
        link_doc.reconstruct(&link_masked.replace("teh note.", "the note!")),
        Ok("See [a](https://ex.test) the note!".to_owned())
    );
}

#[test]
fn markdown_signature_preserves_image_bang_across_inline_and_reference_links() {
    // Converting inline link `[a](url)` -> `![a](url)` via adjacent `!` must be refused.
    let link_doc = full_correction("See [a](https://ex.test) here.", &[]).unwrap();
    let link_masked = link_doc.masked().to_owned();
    let bang_marker = link_masked.replace("__STET_0_0__", "!__STET_0_0__");
    refused_syntax(&link_doc, &bang_marker);

    // Converting `"Look ! [a](url)"` -> `"Look ![a](url)"` must be refused.
    let spaced_doc = full_correction("Look ! [a](https://ex.test)", &[]).unwrap();
    let spaced_reply = apply(&spaced_doc, "! __STET_0_0__", "!__STET_0_0__");
    refused_syntax(&spaced_doc, &spaced_reply);

    // Manual edit toggling between link and image must also be refused.
    assert_eq!(
        link_doc.validate_edit(
            "See [a](https://ex.test) here.",
            "See ![a](https://ex.test) here."
        ),
        Err(ProtectionError::SyntaxMismatch)
    );
    let image_doc = full_correction("See ![a](https://ex.test) here.", &[]).unwrap();
    assert_eq!(
        image_doc.validate_edit(
            "See ![a](https://ex.test) here.",
            "See [a](https://ex.test) here."
        ),
        Err(ProtectionError::MarkerMismatch)
    );

    // Reference links/images `![a][r]` <-> `[a][r]` must never conflate.
    let ref_link_doc = full_correction("See [a][r]\n\nBody.\n\n[r]: https://ex.test", &[]).unwrap();
    let ref_link_masked = ref_link_doc.masked().to_owned();
    refused_syntax(
        &ref_link_doc,
        &ref_link_masked.replacen("__STET_0_0__", "!__STET_0_0__", 1),
    );
    assert_eq!(
        ref_link_doc.validate_edit(
            "See [a][r]\n\nBody.\n\n[r]: https://ex.test",
            "See ![a][r]\n\nBody.\n\n[r]: https://ex.test",
        ),
        Err(ProtectionError::SyntaxMismatch)
    );
    let ref_image_doc =
        full_correction("See ![a][r]\n\nBody.\n\n[r]: https://ex.test", &[]).unwrap();
    assert_eq!(
        ref_image_doc.validate_edit(
            "See ![a][r]\n\nBody.\n\n[r]: https://ex.test",
            "See [a][r]\n\nBody.\n\n[r]: https://ex.test",
        ),
        Err(ProtectionError::MarkerMismatch)
    );
}

#[test]
fn break_runs_rejects_dropping_leading_paragraph_when_boundary_is_empty_or_bom_only() {
    let doc = full_correction("First\n\n\nSecond", &[]).unwrap();
    assert_eq!(
        doc.reconstruct("First\n\nSecond"),
        Ok("First\n\nSecond".into())
    );
    refused_layout(&doc, "\n\nSecond");
    refused_layout(&doc, "   \n\nSecond");

    let two_para = full_correction("First\n\nSecond", &[]).unwrap();
    refused_layout(&two_para, "\n\nSecond");

    let bom_doc = full_correction("\u{feff}First\n\n\nSecond", &[]).unwrap();
    refused_layout(&bom_doc, "\u{feff}\n\nSecond");
    refused_layout(&bom_doc, "\n\nSecond");
}
