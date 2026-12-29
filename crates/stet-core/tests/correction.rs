use stet_v2_core::correction::{
    CorrectionError, CorrectionJob, Identity, Options, Task, check_output_length_integrity,
    messages,
};
use stet_v2_core::protection::{ProtectedDocument, ProtectionError, full_correction};

fn id() -> Identity {
    Identity {
        job: 1,
        model: 2,
        config: 3,
    }
}
fn job(text: &str) -> CorrectionJob {
    CorrectionJob::new(id(), full_correction(text, &[]).unwrap())
}

#[test]
fn exact_original_restoration_handles_ambiguous_atoms_without_relaxing_manual_edits() {
    let original = "Amr and Amrish recieved teh package.\r\nمرحبا café 🎯  \r\n";
    let document = full_correction(original, &["Amr".into()]).unwrap();
    let response = document
        .masked()
        .replace("recieved", "received")
        .replace("teh", "the");
    let corrected = document.reconstruct(&response).unwrap();
    assert_eq!(
        document.validate_edit(&corrected, original),
        Err(ProtectionError::AmbiguousEdit),
        "ordinary visible edits must still refuse ambiguous atom positions"
    );
    let mut job = CorrectionJob::new(id(), document);
    job.complete(id(), &response, "stop", false).unwrap();
    for stale in [
        Identity { job: 9, ..id() },
        Identity { model: 9, ..id() },
        Identity { config: 9, ..id() },
    ] {
        assert_eq!(
            job.restore_original_proof(stale),
            Err(CorrectionError::StaleResult)
        );
        assert_eq!(job.corrected(), Some(corrected.as_str()));
    }
    job.restore_original_proof(id()).unwrap();
    assert_eq!(job.corrected(), Some(original));
    assert_eq!(
        job.take_replacement(id()).unwrap().as_bytes(),
        original.as_bytes()
    );
}

#[test]
fn original_restoration_never_revives_missing_cancelled_or_consumed_proofs() {
    let mut missing = job("teh package");
    assert_eq!(
        missing.restore_original_proof(id()),
        Err(CorrectionError::NotComplete)
    );
    missing
        .complete(id(), "the package", "stop", false)
        .unwrap();
    missing.begin_generation(id()).unwrap();
    assert_eq!(
        missing.restore_original_proof(id()),
        Err(CorrectionError::NotComplete)
    );
    assert!(missing.corrected().is_none());

    let mut cancelled = job("teh package");
    cancelled
        .complete(id(), "the package", "stop", false)
        .unwrap();
    cancelled.cancel();
    assert_eq!(
        cancelled.restore_original_proof(id()),
        Err(CorrectionError::Cancelled)
    );
    assert!(cancelled.corrected().is_none());

    let mut consumed = job("teh package");
    consumed
        .complete(id(), "the package", "stop", false)
        .unwrap();
    consumed.take_replacement(id()).unwrap();
    consumed.edit_proof(id(), "the parcel").unwrap();
    assert_eq!(consumed.corrected(), Some("the parcel"));
    consumed.restore_original_proof(id()).unwrap();
    assert_eq!(consumed.corrected(), Some("teh package"));
    assert_eq!(
        consumed.take_replacement(id()),
        Err(CorrectionError::AlreadyAttempted)
    );

    let mut refused = job("teh `code`");
    refused
        .complete(id(), "the __STET_0_0__", "stop", false)
        .unwrap();
    assert!(refused.edit_proof(id(), "the changed code").is_err());
    assert_eq!(
        refused.restore_original_proof(id()),
        Err(CorrectionError::NotComplete)
    );
    assert!(refused.corrected().is_none());
}

#[test]
fn exact_ranges_restore_unicode_crlf_trailing_spaces_and_overlap() {
    let source = "مرحبا café 🧑🏽‍💻\r\nURL  ";
    let start = source.find("café").unwrap();
    let document = ProtectedDocument::from_spans(
        source,
        vec![start..source.len(), start..start + "café".len()],
    )
    .unwrap();
    assert_eq!(document.reconstruct(document.masked()).unwrap(), source);
    assert!(matches!(
        ProtectedDocument::from_spans(source, std::iter::once(1..3).collect()),
        Err(ProtectionError::InvalidSpan)
    ));
}

#[test]
fn protects_whole_links_code_paths_and_original_case_terms() {
    let source = "teh [[Page|wrong lable]] ![[img|width]] [link](https://example.test/a) `bad_code` C:\\dir\\file.txt /usr/local/bin AMR amr AMRish a@b.test";
    let document = full_correction(source, &["Amr".into()]).unwrap();
    for atom in [
        "wrong lable",
        "https://",
        "bad_code",
        "file.txt",
        "/usr/local/bin",
        " AMR ",
        " amr ",
        "a@b.test",
    ] {
        assert!(!document.masked().contains(atom), "{atom}");
    }
    assert!(document.masked().contains("AMRish"));
    assert_eq!(
        document
            .reconstruct(&document.masked().replacen("teh", "the", 1))
            .unwrap(),
        source.replacen("teh", "the", 1)
    );
}

#[test]
fn a_shorter_valid_term_is_not_hidden_by_a_longer_boundary_failure() {
    let source = "AMR!next";
    let document = full_correction(source, &["Amr".into(), "Amr!".into()]).unwrap();
    assert!(document.protected().any(|(_, original)| original == "AMR"));
    assert_eq!(document.reconstruct(document.masked()).unwrap(), source);
}

#[test]
fn overlapping_valid_terms_protect_their_entire_union() {
    let source = "A!B!C";
    let document = full_correction(source, &["A!B".into(), "B!C".into()]).unwrap();
    assert!(document.protected().any(|(_, original)| original == source));
    assert_eq!(document.reconstruct(document.masked()).unwrap(), source);
}

#[test]
fn unicode_case_folding_does_not_hide_a_longer_valid_term() {
    let source = "K!";
    let document = full_correction(source, &["K".into(), "K!".into()]).unwrap();
    assert!(document.protected().any(|(_, original)| original == source));
    assert_eq!(document.reconstruct(document.masked()).unwrap(), source);
}

#[test]
fn a_later_overlapping_term_survives_a_failed_first_match() {
    let source = "a!a!a!";
    let document = full_correction(source, &["a!a!".into()]).unwrap();
    assert!(document.masked().starts_with("a!"));
    assert!(document.protected().any(|(_, original)| original == "a!a!"));
    assert_eq!(document.reconstruct(document.masked()).unwrap(), source);
}

#[test]
fn line_breaks_are_literal_and_the_structure_must_survive() {
    let source = "teh first line.\nThe second line.\n";
    let document = full_correction(source, &[]).unwrap();
    // Breaks reach the model as real breaks, never as a token it can delete.
    assert_eq!(document.masked(), source);
    // A chat template trims the trailing break run; the original's own run is known text.
    assert_eq!(
        document
            .reconstruct("The first line.\nThe second line.")
            .unwrap(),
        "The first line.\nThe second line.\n"
    );
    // A merged, split or invented break changes the document and is refused, not repaired.
    for bad in [
        "The first line. The second line.\n",
        "The first line.\nThe second line.\n\n",
        "The first line.\nThe\nsecond line.\n",
    ] {
        assert_eq!(
            document.reconstruct(bad),
            Err(ProtectionError::LayoutMismatch),
            "{bad}"
        );
    }
    // Spacing around a marker is the model's own business: the syntax fingerprint tracks
    // tokens, not the whitespace between them.
    let atoms = full_correction(
        "See teh guide at https://example.test/a for this.\n\n`my_variable` stays put.\n",
        &[],
    )
    .unwrap();
    assert_eq!(
        atoms.masked(),
        "See teh guide at __STET_0_0__ for this.\n\n__STET_0_1__ stays put.\n"
    );
    assert_eq!(
        atoms
            .reconstruct("See the guide at __STET_0_0__ for this. \n\n__STET_0_1__ stays put.\n")
            .unwrap(),
        "See the guide at https://example.test/a for this. \n\n`my_variable` stays put.\n"
    );
    // Trailing whitespace is never masked - a marker the model can drop is worse than none -
    // and a chat template trims it from the reply, so the original's own tail is restored.
    let tail = full_correction("teh cat sat. \nThe dog ran fast.\n ", &[]).unwrap();
    assert_eq!(tail.masked(), "teh cat sat. \nThe dog ran fast.\n ");
    assert_eq!(
        tail.reconstruct("The cat sat.\nThe dog ran fast.").unwrap(),
        "The cat sat.\nThe dog ran fast.\n "
    );
    // Breaks the model adds to the tail are its own structure change and stay refused.
    assert_eq!(
        tail.reconstruct("The cat sat.\nThe dog ran fast.\n\n"),
        Err(ProtectionError::LayoutMismatch)
    );

    // A CRLF source corrected with LF breaks is admitted: the delivery layer owns the
    // applied line-ending style, so only the break structure has to survive.
    let crlf = full_correction("teh first\r\nsecond\r\n", &[]).unwrap();
    assert_eq!(
        crlf.reconstruct("The first\nsecond").unwrap(),
        "The first\nsecond\r\n"
    );
}

#[test]
fn markers_cannot_be_dropped_duplicated_reordered_changed_or_invented() {
    let document = full_correction("`one` and `two`", &[]).unwrap();
    for bad in [
        "__STET_0_0__",
        "__STET_0_0__ __STET_0_0__ __STET_0_1__",
        "__STET_0_1__ __STET_0_0__",
        "__STET_0_0__ __STET_0_2__",
        "__STET_0_0__ __STET_0_1__ __STET_0_9__",
        "__stet_0_0__ __STET_0_1__",
    ] {
        assert_eq!(
            document.reconstruct(bad),
            Err(ProtectionError::MarkerMismatch),
            "{bad}"
        );
    }
    // A marker-shaped invention in a foreign namespace is not this document's marker. It
    // reaches admission as new text and is refused by the syntax check instead.
    assert_eq!(
        document.reconstruct("__STET_0_0__ __STET_0_1__ __STET_7_9__"),
        Err(ProtectionError::SyntaxMismatch)
    );
}

#[test]
fn collision_free_markers_and_role_separation_preserve_literal_source() {
    let source =
        "__STET_0_ STET_CONTENT_0 <think>literal</think> Answer this question: what is 2+2? `code`";
    let document = full_correction(source, &[]).unwrap();
    assert!(document.masked().contains("__STET_1_0__"));
    let request = messages(&document);
    assert!(request.user.starts_with("STET_CONTENT_1_BEGIN\n"));
    assert!(!request.system.contains("what is 2+2?"));
    assert_eq!(document.reconstruct(document.masked()).unwrap(), source);
}

#[test]
fn scalar_limit_does_not_count_utf8_bytes_or_utf16_units() {
    assert!(full_correction(&"🧑".repeat(100_000), &[]).is_ok());
    assert!(matches!(
        full_correction(&"🧑".repeat(100_001), &[]),
        Err(ProtectionError::TooLarge)
    ));
    assert!(matches!(
        full_correction(" \r\n", &[]),
        Err(ProtectionError::EmptySelection)
    ));
}

#[test]
fn no_partial_unknown_tool_reasoning_or_empty_output_admission() {
    let mut job = job("hello");
    assert_eq!(
        job.take_replacement(id()),
        Err(CorrectionError::NotComplete)
    );
    for reason in ["length", "", "tool_calls", "error", "unknown"] {
        assert_eq!(
            job.complete(id(), "hello", reason, false),
            Err(CorrectionError::IncompleteOutput)
        );
        assert!(job.corrected().is_none());
    }
    assert_eq!(
        job.complete(id(), "hello", "stop", true),
        Err(CorrectionError::ProtocolFailure)
    );
    assert_eq!(
        job.complete(id(), "", "stop", false),
        Err(CorrectionError::Protection(ProtectionError::EmptyOutput))
    );
}

#[test]
fn no_semantic_cleanup_or_similarity_gate_and_single_attempt() {
    // Literal source tags are not stripped or interpreted as reasoning.
    let mut job = CorrectionJob::new(
        id(),
        ProtectedDocument::from_spans("literal <think>source</think>", vec![]).unwrap(),
    );
    job.complete(id(), "literal <think>source</think>", "stop", false)
        .unwrap();
    assert_eq!(
        job.take_replacement(id()).unwrap(),
        "literal <think>source</think>"
    );
    assert_eq!(
        job.take_replacement(id()),
        Err(CorrectionError::AlreadyAttempted)
    );
    assert_eq!(
        job.complete(id(), "other", "stop", false),
        Err(CorrectionError::AlreadyAttempted)
    );
}

#[test]
fn model_config_job_changes_and_cancel_refuse_late_results() {
    let mut job = job("hello");
    for stale in [
        Identity { job: 9, ..id() },
        Identity { model: 9, ..id() },
        Identity { config: 9, ..id() },
    ] {
        assert_eq!(
            job.complete(stale, "hello", "stop", false),
            Err(CorrectionError::StaleResult)
        );
        assert_eq!(
            job.take_replacement(stale),
            Err(CorrectionError::StaleResult)
        );
    }
    job.cancel();
    assert_eq!(
        job.complete(id(), "hello", "stop", false),
        Err(CorrectionError::Cancelled)
    );
    assert_eq!(job.take_replacement(id()), Err(CorrectionError::Cancelled));
}

#[test]
fn failed_recompletion_invalidates_previous_eligibility() {
    let mut job = job("hello `code`");
    job.complete(id(), "hello __STET_0_0__", "stop", false)
        .unwrap();
    assert!(job.complete(id(), "incomplete", "length", false).is_err());
    assert_eq!(
        job.take_replacement(id()),
        Err(CorrectionError::NotComplete)
    );
}

#[test]
fn rerun_transport_failure_cannot_leave_an_older_proof_eligible() {
    let mut job = job("hello");
    job.complete(id(), "Hello", "stop", false).unwrap();
    job.begin_generation(id()).unwrap();
    // No complete call occurs when transport fails or the stream is cancelled.
    assert_eq!(
        job.take_replacement(id()),
        Err(CorrectionError::NotComplete)
    );
    job.cancel();
    assert!(matches!(
        job.begin_generation(id()),
        Err(CorrectionError::Cancelled)
    ));
}

#[test]
fn edited_proof_cannot_change_reorder_duplicate_or_drop_protected_bytes() {
    for visible in [
        "Hello `changed` and `two`",
        "Hello `two` and `one`",
        "Hello `one` `one` and `two`",
        "Hello `one`",
    ] {
        let mut correction = job("Helo `one` and `two`");
        correction
            .complete(id(), "Hello __STET_0_0__ and __STET_0_1__", "stop", false)
            .unwrap();
        assert!(correction.edit_proof(id(), visible).is_err());
        assert_eq!(
            correction.take_replacement(id()),
            Err(CorrectionError::NotComplete)
        );
        assert!(correction.begin_generation(id()).is_ok());
        assert_eq!(correction.original(), "Helo `one` and `two`");
    }
    let mut correction = job("Helo `one` and `two`");
    correction
        .complete(id(), "Hello __STET_0_0__ and __STET_0_1__", "stop", false)
        .unwrap();
    correction
        .edit_proof(id(), "Hello! `one` and `two`")
        .unwrap();
    assert_eq!(
        correction.take_replacement(id()).unwrap(),
        "Hello! `one` and `two`"
    );
}

#[test]
fn markdown_xml_and_frontmatter_are_exact_source_atoms() {
    let source = "---\r\nkey: Teh\r\n---\r\n# Helo\r\n- [x] Teh [[Note|label]]\r\n<p a='teh'>Helo &amp; world</p><!--teh--><![CDATA[teh]]>";
    let document = full_correction(source, &[]).unwrap();
    let edited = document
        .masked()
        .replace("Helo", "Hello")
        .replace("Teh", "The");
    assert_eq!(
        document.reconstruct(&edited).unwrap(),
        source
            .replace("# Helo", "# Hello")
            .replace("- [x] Teh", "- [x] The")
            .replace(">Helo &amp;", ">Hello &amp;")
    );
    let fragment = full_correction("</p><p a='x'>Helo", &[]).unwrap();
    assert_eq!(
        fragment
            .reconstruct(&fragment.masked().replace("Helo", "Hello"))
            .unwrap(),
        "</p><p a='x'>Hello"
    );
    assert!(matches!(
        full_correction("<p a='unfinished", &[]),
        Err(ProtectionError::UnsupportedSyntax)
    ));
    assert!(full_correction("code `<p a='unfinished` & ordinary prose", &[]).is_ok());
}

#[test]
fn partial_xml_may_not_gain_invented_structure_after_marker_restoration() {
    let document = full_correction("<p id='x'>helo", &[]).unwrap();
    let raw = document.masked().replace("helo", "hello");
    assert_eq!(document.reconstruct(&raw).unwrap(), "<p id='x'>hello");
    assert!(document.reconstruct(&(raw + "</p>")).is_err());
    let plain = full_correction("hello world", &[]).unwrap();
    assert!(plain.reconstruct("<p>hello world</p>").is_err());
}

#[test]
fn commonmark_links_and_code_use_whole_original_byte_ranges() {
    let source = "Helo [wrong lable](foo(bar) \"bad title\") after.\n\n    indented_bad_code\n\n``multi `bad` code``\n\n````rust\n``` nested_code\n````\n";
    let document = full_correction(source, &[]).unwrap();
    for atom in [
        "wrong lable",
        "foo(bar)",
        "bad title",
        "indented_bad_code",
        "multi `bad` code",
        "nested_code",
    ] {
        assert!(!document.masked().contains(atom), "{atom}");
    }
    assert_eq!(
        document
            .reconstruct(&document.masked().replace("Helo", "Hello"))
            .unwrap(),
        source.replacen("Helo", "Hello", 1)
    );
    assert!(matches!(
        full_correction("hello [label](unfinished", &[]),
        Err(ProtectionError::UnsupportedSyntax)
    ));
}

#[test]
fn generated_framing_boundaries_are_not_admitted_as_document_content() {
    let mut correction = job("hello");
    let framed = correction.messages().user;
    assert_eq!(
        correction.complete(id(), &framed, "stop", false),
        Err(CorrectionError::ProtocolFailure)
    );
    assert_eq!(
        correction.take_replacement(id()),
        Err(CorrectionError::NotComplete)
    );
}

#[test]
fn retry_requires_new_job_same_configuration_and_retains_review_once() {
    let mut proof = job("I recieved it.");
    proof
        .complete(id(), "I received it.", "stop", false)
        .unwrap();
    let next = Identity { job: 2, ..id() };
    assert!(proof.rebind_retry(next).is_err());
    assert_eq!(proof.replacement_text(id()), Ok("I received it."));
    assert_eq!(
        proof.replacement_text(next),
        Err(CorrectionError::StaleResult)
    );
    assert_eq!(proof.replacement_text(id()), Ok("I received it."));
    assert_eq!(proof.take_replacement(id()).unwrap(), "I received it.");
    assert_eq!(
        proof.replacement_text(id()),
        Err(CorrectionError::AlreadyAttempted)
    );
    assert_eq!(proof.rebind_retry(id()), Err(CorrectionError::StaleResult));
    assert_eq!(
        proof.rebind_retry(Identity { model: 9, ..next }),
        Err(CorrectionError::StaleResult)
    );
    proof.rebind_retry(next).unwrap();
    assert_eq!(proof.original(), "I recieved it.");
    assert_eq!(proof.take_replacement(next).unwrap(), "I received it.");
    assert_eq!(
        proof.take_replacement(next),
        Err(CorrectionError::AlreadyAttempted)
    );
}

#[test]
fn relocated_paragraph_breaks_are_refused_and_blank_run_bytes_are_restored() {
    let doc = full_correction("Alpha one Alpha two.\n\nBeta.\n\nGamma.", &[]).unwrap();
    // Same total newlines (4) and the same run counts (2, 2), but a blank line was moved from
    // between Beta/Gamma into the first paragraph. Equal counts alone must not admit this.
    assert_eq!(
        doc.reconstruct("Alpha one.\n\nAlpha two.\n\nBeta Gamma."),
        Err(ProtectionError::LayoutMismatch)
    );
    // A model that genuinely keeps the paragraph boundaries gets its collapsed density fixed.
    assert_eq!(
        doc.reconstruct("Alpha one Alpha two.\nBeta.\n\nGamma."),
        Ok("Alpha one Alpha two.\n\nBeta.\n\nGamma.".to_owned())
    );
    // Whitespace inside a blank line is part of the source separator and cannot be normalized.
    let spaced = full_correction("A\n  \nB", &[]).unwrap();
    assert_eq!(spaced.reconstruct("A\n\nB").unwrap(), "A\n  \nB");
    // CRLF blank runs come back byte-exact even when the model replies with LF.
    let crlf_source = "Alpha one Alpha two.\r\n\r\nBeta.\r\n\r\nGamma.";
    let crlf = full_correction(crlf_source, &[]).unwrap();
    assert_eq!(
        crlf.reconstruct("Alpha one Alpha two.\n\nBeta.\n\nGamma.")
            .unwrap(),
        crlf_source
    );
}

#[test]
fn logical_breaks_and_paragraph_separator_order_are_preserved() {
    // Extra CR/CRLF density drift between existing blocks restores the original separator.
    let doc = full_correction("first line.\nsecond line.", &[]).unwrap();
    assert_eq!(
        doc.reconstruct("first line.\r\r\nsecond line."),
        Ok("first line.\nsecond line.".into())
    );
    let doc = full_correction("first line.\rsecond line.", &[]).unwrap();
    assert_eq!(
        doc.reconstruct("first line.\nsecond line.").unwrap(),
        "first line.\nsecond line."
    );
    // Swapped blank-line density restores the original separator order instead of rejecting.
    let doc = full_correction("one.\n\ntwo.\nthree.", &[]).unwrap();
    assert_eq!(
        doc.reconstruct("one.\ntwo.\n\nthree."),
        Ok("one.\n\ntwo.\nthree.".into())
    );
    // Dropping a separator (merging lines into one) still triggers LayoutMismatch.
    assert_eq!(
        doc.reconstruct("one. two.\nthree."),
        Err(ProtectionError::LayoutMismatch)
    );
}

#[test]
fn output_length_integrity_rejects_catastrophic_truncation_and_hallucination_bloat() {
    // Entry #99 style: 658 chars truncated down to 117 chars on Full Correction.
    let long_orig = "Either I didn't truly re-run the build and I'm working on an old version or something is wrong because it still does not output token by token. It occasionally just ignores fixing and just outputs the same text back. I think we might need to remove that line in the prompt that says give the text back exactly as is because it seems to be clashing instructions and forcing it to ignore some mistakes. Also, the Enter key no longer works but the Replace Selection does work, which is very weird. What's going on there? Could you check that and fix it? That's a regression that wasn't there before, so clearly the test coverage is not expansive full enough.";
    let truncated_reply = "Enter key no longer works but the Replace Selection does work, which is very weird. Could you check that and fix it?";
    let mut trunc_job = job(long_orig);
    assert_eq!(
        trunc_job.complete(id(), truncated_reply, "stop", false),
        Err(CorrectionError::OutputLengthAnomaly)
    );
    assert!(trunc_job.corrected().is_none());

    // Entry #108 style: 6-char label expanded into a 170-char prompt leak.
    let mut bloat_job = job("Elias:");
    let bloat_reply = "Elias: This is an example of proper formatting. Ensure each line starts with a capital letter and ends with punctuation unless a protected token already ends the sentence.";
    assert_eq!(
        bloat_job.complete(id(), bloat_reply, "stop", false),
        Err(CorrectionError::OutputLengthAnomaly)
    );
    assert!(bloat_job.corrected().is_none());

    // Legitimate short fixes, flexible tightening/expansion, and NotesProse summaries stay admitted.
    let mut short_job = job("ok");
    short_job.complete(id(), "Okay.", "stop", false).unwrap();
    assert_eq!(short_job.corrected(), Some("Okay."));

    let mut rewrite_job = CorrectionJob::with_task(
        id(),
        full_correction(&"word ".repeat(50), &[]).unwrap(),
        Task::Rewrite,
    );
    let tightened = "word ".repeat(24);
    rewrite_job
        .complete(id(), tightened.trim_end(), "stop", false)
        .unwrap();

    let mut pro_job = CorrectionJob::with_task(
        id(),
        full_correction("need this today", &[]).unwrap(),
        Task::Professional,
    );
    pro_job
        .complete(
            id(),
            "Could you please share this today? I would appreciate it.",
            "stop",
            false,
        )
        .unwrap();

    let mut notes_job = CorrectionJob::with_task(
        id(),
        full_correction(&"Sentence one is long and detailed. ".repeat(12), &[]).unwrap(),
        Task::NotesProse,
    );
    notes_job
        .complete(id(), "- Short summary bullet", "stop", false)
        .unwrap();

    // Custom tasks (and jobs with free-text additional instructions) may intentionally
    // summarize well below 25%, while empty output for non-empty input is still rejected.
    let mut custom_summarize = CorrectionJob::with_options(
        id(),
        full_correction(&"Sentence one is long and detailed. ".repeat(12), &[]).unwrap(),
        Options::custom("Summarize in one sentence.").unwrap(),
    );
    custom_summarize
        .complete(id(), "Short one-sentence summary.", "stop", false)
        .unwrap();

    assert_eq!(
        check_output_length_integrity("Non-empty source prose.", "   ", None, true, false),
        Err(CorrectionError::OutputLengthAnomaly)
    );
    let mut custom_empty = CorrectionJob::with_options(
        id(),
        full_correction("Non-empty source prose.", &[]).unwrap(),
        Options::custom("Summarize in one sentence.").unwrap(),
    );
    assert_eq!(
        custom_empty.complete(id(), "   ", "stop", false),
        Err(CorrectionError::Protection(ProtectionError::EmptyOutput))
    );
}

#[test]
fn chunk_length_integrity_relaxes_short_and_flexible_chunks_while_blocking_bloat() {
    use stet_v2_core::correction::check_chunk_length_integrity;

    // Short FullCorrection chunk (150 chars) condensed slightly stays admitted at chunk level.
    let short_full = "word ".repeat(30); // 150 chars
    assert_eq!(
        check_chunk_length_integrity(
            &short_full,
            &"word ".repeat(14),
            Some(Task::FullCorrection),
            false,
            false
        ),
        Ok(())
    );
    // Heavy Dictation filler cleanup on a single chunk (~20% of 240 chars) stays admitted.
    let dictation_chunk = "um uh like basically you know ".repeat(8); // 240 chars
    assert_eq!(
        check_chunk_length_integrity(
            &dictation_chunk,
            "We should meet on Wednesday at three.",
            Some(Task::Dictation),
            false,
            false
        ),
        Ok(())
    );
    // Rewrite tightening on a 220-char chunk (~22%) stays admitted.
    let rewrite_chunk = "very wordy phrasing ".repeat(11); // 220 chars
    assert_eq!(
        check_chunk_length_integrity(
            &rewrite_chunk,
            "Concise summary of the core point in one line.",
            Some(Task::Rewrite),
            false,
            false
        ),
        Ok(())
    );
    // Catastrophic chunk truncation on a long FullCorrection chunk (>=200 chars, <35%) still fails.
    let long_chunk = "This sentence has meaningful content. ".repeat(8); // 304 chars
    assert_eq!(
        check_chunk_length_integrity(
            &long_chunk,
            "Meaningful content.",
            Some(Task::FullCorrection),
            false,
            false
        ),
        Err(CorrectionError::OutputLengthAnomaly)
    );
    // Entry #108 prompt-leak bloat on a short label ("Elias:" -> 170 chars) still fails.
    assert_eq!(
        check_chunk_length_integrity(
            "Elias:",
            "Elias: This is an example of proper formatting. Ensure each line starts with a capital letter and ends with punctuation unless a protected token already ends the sentence.",
            Some(Task::FullCorrection),
            false,
            false
        ),
        Err(CorrectionError::OutputLengthAnomaly)
    );
}

#[test]
fn c6_catastrophic_short_truncation_floor_blocks_24_plus_scalar_collapses() {
    let exact_119 = "a".repeat(119);
    let exact_80 = "word ".repeat(16); // 80 chars
    let exact_24 = "This sentence has typos."; // 24 chars
    for orig in [exact_119.as_str(), exact_80.as_str(), exact_24] {
        assert_eq!(
            check_output_length_integrity(orig, "x", Some(Task::FullCorrection), false, false),
            Err(CorrectionError::OutputLengthAnomaly),
            "expected truncation refusal for len {}",
            orig.chars().count()
        );
    }
    assert_eq!(
        check_output_length_integrity("ok", "Okay.", Some(Task::FullCorrection), false, false),
        Ok(())
    );
    assert_eq!(
        check_output_length_integrity(
            "This is a slightly wordy note for review.",
            "This is a concise review note.",
            Some(Task::FullCorrection),
            false,
            false
        ),
        Ok(())
    );
    let chunk_60 = "word ".repeat(12); // 60 chars
    assert_eq!(
        stet_v2_core::correction::check_chunk_length_integrity(
            &chunk_60,
            "Hi.",
            Some(Task::FullCorrection),
            false,
            false
        ),
        Err(CorrectionError::OutputLengthAnomaly)
    );
    assert_eq!(
        stet_v2_core::correction::check_chunk_length_integrity(
            "Short sentence under forty bytes.",
            "Short.",
            Some(Task::FullCorrection),
            false,
            false
        ),
        Ok(())
    );
}

#[test]
fn single_source_line_reflows_model_inserted_prose_breaks_without_relaxing_documents() {
    use stet_v2_core::protection::reconcile_chunk_breaks;
    let source = "As for the about sections, I am not sure how to position myself. I need to think about photography and apps.";
    let reply = "As for the about sections, I am not sure how to position myself.\n\nI need to think about photography and apps.";
    let joined = "As for the about sections, I am not sure how to position myself. I need to think about photography and apps.";
    assert_eq!(
        reconcile_chunk_breaks(source, reply).as_deref(),
        Some(joined)
    );
    // The same normalization applies to a single source line that ends in preserved whitespace.
    assert_eq!(
        reconcile_chunk_breaks("First sentence recieved.\n", "First sentence received.\r\n")
            .as_deref(),
        Some("First sentence received.\n")
    );
    // Invented document structure and excessive rewriting are still refused.
    for reply in [
        "# Notes\n\nFirst sentence.",
        "- First sentence.\n- Second sentence.",
        "As for the about sections:\n1. First item\n2. Second item",
        "Sure, here is the corrected text.\nAs for the about sections.",
        "As for the about sections, I am not sure how to position myself. I need to think about photography and apps.\n\nThis is an invented extra sentence that was not in the source at all and adds unrelated padding.",
    ] {
        assert_eq!(reconcile_chunk_breaks(source, reply), None, "{reply:?}");
    }
    // Existing breaks are a real document boundary: reflow never flattens them.
    assert_eq!(
        reconcile_chunk_breaks(
            "First line.\nSecond line.",
            "First line.\nSecond line.\nThird line."
        ),
        None
    );
    assert_eq!(
        reconcile_chunk_breaks("First line.\nSecond line.", "First line.\n\nSecond line.")
            .as_deref(),
        Some("First line.\nSecond line.")
    );
    // Whole-document admission remains strict; only engine chunk reconciliation reflows.
    let doc = full_correction("Hello. World.", &[]).unwrap();
    assert_eq!(
        doc.reconstruct("Hello.\nWorld."),
        Err(ProtectionError::LayoutMismatch)
    );
}
