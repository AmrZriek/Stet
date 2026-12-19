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
fn break_runs_normalizes_paragraph_density_drift_back_to_original() {
    let source = "First paragraph.\n\nSecond paragraph.";
    let document = full_correction(source, &[]).unwrap();
    // Model collapses paragraph separation (2 newlines) into 1 newline: restore original \n\n.
    let reply = "First paragraph.\nSecond paragraph.";
    assert_eq!(document.reconstruct(reply), Ok(source.to_string()));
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
fn extreme_newline_counts_10_plus_reduced_to_2_restores_original_separator() {
    let source = "Paragraph one.\n\n\n\n\n\n\n\n\n\n\n\nParagraph two."; // 12 newlines
    let document = full_correction(source, &[]).unwrap();
    let reply = "Paragraph one.\n\nParagraph two."; // 2 newlines
    assert_eq!(document.reconstruct(reply), Ok(source.to_string()));
}

#[test]
fn extreme_newline_counts_10_plus_retained_verbatim_is_admitted() {
    let source = "Paragraph one.\n\n\n\n\n\n\n\n\n\nParagraph two."; // 10 newlines
    let document = full_correction(source, &[]).unwrap();
    assert_eq!(document.reconstruct(source), Ok(source.to_string()));
}

#[test]
fn extreme_newline_counts_10_plus_reduced_to_3_restores_original_separator() {
    let source = "Paragraph one.\n\n\n\n\n\n\n\n\n\nParagraph two."; // 10 newlines
    let document = full_correction(source, &[]).unwrap();
    let reply = "Paragraph one.\n\n\nParagraph two."; // 3 newlines -> drift restores source run
    assert_eq!(document.reconstruct(reply), Ok(source.to_string()));
}

#[test]
fn extreme_newline_counts_10_plus_collapsed_to_1_restores_original_separator() {
    let source = "Paragraph one.\n\n\n\n\n\n\n\n\n\nParagraph two."; // 10 newlines
    let document = full_correction(source, &[]).unwrap();
    let reply = "Paragraph one.\nParagraph two."; // 1 newline -> remapped back to original run
    assert_eq!(document.reconstruct(reply), Ok(source.to_string()));
}

#[test]
fn single_newline_expanded_to_blank_line_normalizes_back_to_single_newline() {
    let source = "Line one.\nLine two."; // 1 newline
    let document = full_correction(source, &[]).unwrap();
    let reply = "Line one.\n\nLine two."; // 2 newlines (L1/L135/L164 line-skip pattern)
    assert_eq!(document.reconstruct(reply), Ok(source.to_string()));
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
    // Model normalizes to standard double LF; drift restores the source's
    // exact CRLF separator run (whitespace-only blank lines included).
    let reply = "Paragraph one.\n\nParagraph two.";
    assert_eq!(document.reconstruct(reply), Ok(source.to_string()));
}

#[test]
fn break_runs_preserves_multi_paragraph_structure_when_middle_normalizes() {
    // P1 (3 lines) -> P2 (4 lines) -> P3 (2 lines) -> P4 (5 lines)
    let source = "P1\n\n\nP2\n\n\n\nP3\n\nP4\n\n\n\n\nP5";
    let document = full_correction(source, &[]).unwrap();
    // Model normalizes all >2 blank lines to exactly 2 blank lines; drift
    // restores each source run exactly.
    let normalized = "P1\n\nP2\n\nP3\n\nP4\n\nP5";
    assert_eq!(document.reconstruct(normalized), Ok(source.to_string()));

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
        Ok("First\n\n\nSecond".into())
    );
    refused_layout(&doc, "\n\nSecond");
    refused_layout(&doc, "   \n\nSecond");

    let two_para = full_correction("First\n\nSecond", &[]).unwrap();
    refused_layout(&two_para, "\n\nSecond");

    let bom_doc = full_correction("\u{feff}First\n\n\nSecond", &[]).unwrap();
    refused_layout(&bom_doc, "\u{feff}\n\nSecond");
    refused_layout(&bom_doc, "\n\nSecond");
}

// ---------------------------------------------------------------------------
// Group 5: Real-log regressions (L164, L190, C-1/C-2/C-7) & negative guards
// ---------------------------------------------------------------------------

#[test]
fn l164_single_newline_list_expanded_to_blank_lines_normalizes_to_original() {
    let source = concat!(
        "I guess you can continue inline.\n",
        "as for the feature recommendations, yeah it needs a startup welcome menu.\n",
        "2. presetnter mode is a good idwea, go ahead\n",
        "3. same for 3.\n",
        "4. yeah thats good too\n",
        "5. good idea too\n",
        "6. yeah that would be nice"
    );
    let doc = full_correction(source, &[]).unwrap();
    // Model turned every single \n into \n\n (the exact L164 "line skip" rejection).
    let model_reply = doc
        .masked()
        .replace('\n', "\n\n")
        .replace("as for", "As for")
        .replace("presetnter", "presenter")
        .replace("idwea", "idea")
        .replace("thats", "that's");
    let reconstructed = doc.reconstruct(&model_reply).unwrap();
    assert_eq!(
        reconstructed,
        concat!(
            "I guess you can continue inline.\n",
            "As for the feature recommendations, yeah it needs a startup welcome menu.\n",
            "2. presenter mode is a good idea, go ahead\n",
            "3. same for 3.\n",
            "4. yeah that's good too\n",
            "5. good idea too\n",
            "6. yeah that would be nice"
        )
    );
}

#[test]
fn l190_fused_numbered_list_keeps_literal_newline_and_admits_split_items() {
    let source = concat!(
        "Praneel:\n",
        "1. 10/102. Very nice looking ppt, good presentation, good data and contents3. could speak a bit louder4. Are the online movements and the free Palestine movements helping or hurting the public's perception?\u{a0}\n\n",
        "Omar:1. 9/102. Good content,\u{a0}identified the key requirement of the presentation3. Most of it was read off of his phone instead of being presented live4. Why do you think Muslim incidents are reported more negatively than any other race?"
    );
    let doc = full_correction(source, &[]).unwrap();
    // The leading newline before `1. ` must NOT be swallowed into the protected atom.
    assert!(
        doc.masked().starts_with("Praneel:\n__STET_"),
        "expected literal newline before list marker, got: {:?}",
        doc.masked()
    );
    for (_, atom) in doc.protected() {
        assert!(
            !atom.starts_with('\n') && !atom.starts_with('\r'),
            "list/gap atom swallowed leading newline: {atom:?}"
        );
    }
    let reply = doc
        .masked()
        .replace(
            "contents3. could speak a bit louder4. Are",
            "contents.\n3. Could you speak a bit louder?\n4. Are",
        )
        .replace(
            "Omar:1. 9/102. Good content,\u{a0}identified the key requirement of the presentation3. Most",
            "Omar:\n1. 9/10\n2. Good content,\u{a0}identified the key requirement of the presentation.\n3. Most",
        )
        .replace("live4. Why", "live.\n4. Why");
    let admitted = doc.reconstruct(&reply).unwrap();
    assert!(admitted.contains("contents.\n3. Could you speak a bit louder?\n4. Are"));
    assert!(admitted.contains("Omar:\n1. 9/10\n2. Good content"));
    assert!(admitted.contains("live.\n4. Why"));

    // Single-speaker fused list with unique `1. ` atom also validates manual review edits cleanly.
    let single_source = "Praneel:\n1. 10/102. Very nice looking ppt, good data and contents3. could speak louder4. Great Q&A";
    let single_doc = full_correction(single_source, &[]).unwrap();
    let single_reply = single_doc.masked().replace(
        "contents3. could speak louder4. Great Q&A",
        "contents.\n3. Could speak louder.\n4. Great Q&A.",
    );
    let single_admitted = single_doc.reconstruct(&single_reply).unwrap();
    single_doc
        .validate_edit(&single_admitted, &single_admitted.replace("ppt", "PPT"))
        .unwrap();
}

#[test]
fn audit_c1_c2_c7_and_prose_punctuation_false_positives_are_admitted() {
    // C-7: unspaced prose comparisons like `a<b` and `a<b and c>d`.
    for source in [
        "Verify teh condition a<b before continuing.",
        "If x<y and z>w then teh loop stops.",
        "Check f(x)<y for teh threshold.",
    ] {
        let doc = full_correction(source, &[]).unwrap_or_else(|e| panic!("{source:?}: {e:?}"));
        assert_eq!(
            doc.reconstruct(&doc.masked().replace("teh", "the")),
            Ok(source.replace("teh", "the")),
            "{source:?}"
        );
    }

    // C-1: URL inside quoted HTML attribute must not swallow `">` and cause UnsupportedSyntax.
    let html = r#"<a href="https://example.com/docs">teh link</a>"#;
    let html_doc = full_correction(html, &[]).unwrap();
    assert!(
        !html_doc.masked().contains("https://example.com/docs"),
        "URL attribute must stay inside protected tag atom"
    );
    assert_eq!(
        html_doc.reconstruct(&html_doc.masked().replace("teh", "the")),
        Ok(r#"<a href="https://example.com/docs">the link</a>"#.into())
    );

    // C-2: literal `[` inside inline code before a valid Markdown link must not fail.
    let code_link = "Use `[` and [teh Docs](https://example.com) for teh guide.";
    let cl_doc = full_correction(code_link, &[]).unwrap();
    assert_eq!(
        cl_doc.reconstruct(&cl_doc.masked().replace("for teh guide", "for the guide")),
        Ok("Use `[` and [teh Docs](https://example.com) for the guide.".into())
    );

    // Prose parentheses/dashes adjacent to emphasis and line-leading year punctuation.
    let paren = "check ( *word* ) — teh test";
    let paren_doc = full_correction(paren, &[]).unwrap();
    let paren_reply = paren_doc
        .masked()
        .replace("( ", "(")
        .replace(" )", ")")
        .replace("teh", "the");
    assert_eq!(
        paren_doc.reconstruct(&paren_reply),
        Ok("check (*word*) — the test".into())
    );

    let year = "He arrived in\n1999 that was great";
    let year_doc = full_correction(year, &[]).unwrap();
    assert_eq!(
        year_doc.reconstruct("He arrived in\n1999. That was great."),
        Ok("He arrived in\n1999. That was great.".into())
    );
}

#[test]
fn negative_guards_still_refuse_hallucinations_collapse_and_marker_tampering() {
    // L158 style heading + bullet + bold restructuring hallucination on plain prose.
    let l158_src = "There's a little issue with Stet now. If you are in settings and press F9, it opens in the wrong menu. Also the edges are yellow.";
    let l158_doc = full_correction(l158_src, &[]).unwrap();
    let l158_hallucination = "# Issues with Stet\n\nThere are two issues:\n\n1. **Wrong menu**: Opens in the last menu.\n\n2. **Yellow edges**: Window edges are yellow.";
    refused_layout(&l158_doc, l158_hallucination);

    // Conversational reply preamble wrapper.
    let prose_doc = full_correction("teh quick brown fox jumps over the lazy dog.", &[]).unwrap();
    refused_layout(
        &prose_doc,
        "Sure, here is the corrected text:\nThe quick brown fox jumps over the lazy dog.",
    );

    // Multi-paragraph collapse into a single blob.
    let multi = full_correction("Para one.\n\nPara two.\n\nPara three.", &[]).unwrap();
    refused_layout(&multi, "Para one. Para two. Para three.");

    // Inventing numbered list markers that did not exist in the original.
    let plain = full_correction("First sentence. Second sentence.", &[]).unwrap();
    refused_syntax(&plain, "1. First sentence.\n2. Second sentence.");

    // Marker tampering (URL, code span, protected term, XML tag) stays strict MarkerMismatch.
    let guarded = full_correction(
        "Check https://ex.test `code_x` Amr <p>teh</p>",
        &["Amr".into()],
    )
    .unwrap();
    for (marker, _) in guarded.protected() {
        assert_eq!(
            guarded.reconstruct(&guarded.masked().replacen(marker, "TAMPERED", 1)),
            Err(ProtectionError::MarkerMismatch)
        );
    }
}

#[test]
fn bom_with_trailing_whitespace_does_not_panic_in_reconstruct() {
    for source in ["\u{feff}\n\n", "\u{feff}\r\n", "\u{feff}   "] {
        let doc = full_correction(source, &[]).unwrap();
        assert_eq!(doc.reconstruct(source), Ok(source.into()));
        assert_eq!(doc.reconstruct("\u{feff}"), Ok(source.into()));
    }
    let bom_blanks = full_correction("\u{feff}\n\n", &[]).unwrap();
    refused_layout(&bom_blanks, "\u{feff}\n\n\n");
}

#[test]
fn c3_blank_line_growth_and_unwanted_splits_are_refused() {
    let double_blank = full_correction("First para.\n\nSecond para.", &[]).unwrap();
    refused_layout(&double_blank, "First para.\n\n\n\n\nSecond para.");
    assert_eq!(
        stet_v2_core::protection::reconcile_chunk_breaks("A.\n\nB.", "A.\n\n\n\nB."),
        None
    );
    assert_eq!(
        stet_v2_core::protection::reconcile_chunk_breaks("A.\r\n\r\nB.", "A.\r\n\r\n\r\nB."),
        None
    );
    assert_eq!(
        stet_v2_core::protection::reconcile_chunk_breaks(
            "Line 1.\r\nLine 2.",
            "Line 1.\n\nLine 2."
        ),
        Some("Line 1.\r\nLine 2.".to_owned())
    );

    let plain_prose = full_correction("Hello. World.", &[]).unwrap();
    refused_layout(&plain_prose, "Hello.\nWorld.");

    let relocated = full_correction("A.\n\nB. C.", &[]).unwrap();
    refused_layout(&relocated, "A.\nB.\n\nC.");
}

#[test]
fn c4_hard_break_spaces_and_backslash_are_preserved() {
    let spaces_doc = full_correction("line one  \nteh second line", &[]).unwrap();
    refused_syntax(&spaces_doc, "line one\nthe second line");
    assert_eq!(
        spaces_doc.validate_edit("line one  \nthe second line", "line one\nthe second line"),
        Err(ProtectionError::SyntaxMismatch)
    );
    assert_eq!(
        spaces_doc.reconstruct(&apply(&spaces_doc, "teh", "the")),
        Ok("line one  \nthe second line".to_owned())
    );

    let backslash_doc = full_correction("line one\\\nteh second line", &[]).unwrap();
    assert_eq!(
        backslash_doc.reconstruct("line one\nthe second line"),
        Err(ProtectionError::MarkerMismatch)
    );
    refused_syntax(
        &backslash_doc,
        &apply(&backslash_doc, "__STET_0_0__\nteh", "__STET_0_0__ \nthe"),
    );
    assert_eq!(
        backslash_doc.reconstruct(&apply(&backslash_doc, "teh", "the")),
        Ok("line one\\\nthe second line".to_owned())
    );
}

#[test]
fn c5_bidi_controls_are_protected_in_reconstruct_and_manual_edits() {
    let source = "Check \u{202E}txt\u{202C} and \u{2066}abc\u{2069} with \u{200F}teh note.";
    let doc = full_correction(source, &[]).unwrap();
    assert_eq!(
        doc.reconstruct(&apply(&doc, "teh", "the")),
        Ok(source.replace("teh", "the"))
    );
    for (marker, _) in doc.protected() {
        assert_eq!(
            doc.reconstruct(&doc.masked().replacen(marker, "", 1)),
            Err(ProtectionError::MarkerMismatch)
        );
    }
    let edited = source.replace("teh", "the");
    for strip in ['\u{202E}', '\u{202C}', '\u{2066}', '\u{2069}', '\u{200F}'] {
        let dropped = edited.replace(strip, "");
        assert_eq!(
            doc.validate_edit(&edited, &dropped),
            Err(ProtectionError::MarkerMismatch),
            "stripping {strip:?} must be refused"
        );
    }
}

#[test]
fn c7_residuals_prose_inequalities_vs_malformed_tags() {
    for prose in [
        "teh x <b in proof",
        "teh x <b and y >c hold",
        "a<b isn't teh whole truth",
    ] {
        let doc = full_correction(prose, &[]).unwrap();
        assert_eq!(
            doc.reconstruct(&apply(&doc, "teh", "the")),
            Ok(prose.replace("teh", "the"))
        );
    }
    assert!(matches!(
        full_correction("<tag a<b", &[]),
        Err(ProtectionError::UnsupportedSyntax)
    ));
    let html_doc = full_correction("see <b class>teh</b>", &[]).unwrap();
    assert_eq!(
        html_doc.reconstruct(&apply(&html_doc, "teh", "the")),
        Ok("see <b class>the</b>".to_owned())
    );
    for (marker, _) in html_doc.protected() {
        assert_eq!(
            html_doc.reconstruct(&html_doc.masked().replacen(marker, "", 1)),
            Err(ProtectionError::MarkerMismatch)
        );
    }
}
