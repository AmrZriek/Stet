//! Protection breadth: the deliverable set for Package 5 exact reconstruction.
//!
//! Every case is an assertion about observable protection behavior: what reaches the model
//! as a marker, what survives reconstruction byte-for-byte, and which structural changes are
//! refused with the original retained.
use stet_v2_core::correction::{CorrectionError, CorrectionJob, Identity, Task, messages};
use stet_v2_core::protection::{ProtectedDocument, ProtectionError, full_correction};

fn id() -> Identity {
    Identity {
        job: 1,
        model: 2,
        config: 3,
    }
}

/// Every protected atom is gone from the masked text and comes back verbatim after an
/// identity reconstruction: that is the exact-reconstruction contract.
fn assert_exact(original: &str) {
    let document = full_correction(original, &[]).unwrap();
    for (marker, atom) in document.protected() {
        assert!(
            !document.masked().contains(atom),
            "atom {atom:?} still editable under {marker}"
        );
    }
    assert_eq!(document.reconstruct(document.masked()).unwrap(), original);
}

/// The masked text with `from` rewritten to `to`, as a model reply would come back.
fn apply(document: &ProtectedDocument, from: &str, to: &str) -> String {
    let masked = document.masked();
    assert!(masked.contains(from), "{from:?} not in {masked:?}");
    masked.replace(from, to)
}

fn refused(document: &ProtectedDocument, reply: &str) {
    assert_eq!(
        document.reconstruct(reply),
        Err(ProtectionError::MarkerMismatch),
        "{reply:?}"
    );
}

fn refused_layout(document: &ProtectedDocument, reply: &str) {
    assert_eq!(
        document.reconstruct(reply),
        Err(ProtectionError::LayoutMismatch),
        "{reply:?}"
    );
}

fn refused_syntax(document: &ProtectedDocument, reply: &str) {
    assert_eq!(
        document.reconstruct(reply),
        Err(ProtectionError::SyntaxMismatch),
        "{reply:?}"
    );
}

#[test]
fn frontmatter_at_document_start_is_one_exact_block() {
    let source = "---\ntitle: Teh Note\nid: ab_12\n---\nteh body here.";
    let document = full_correction(source, &[]).unwrap();
    let masked = document.masked();
    assert!(masked.starts_with("__STET_0_0__"), "{masked:?}");
    for atom in ["title: Teh Note", "id: ab_12", "---"] {
        assert!(!masked.contains(atom), "{atom}");
    }
    assert_eq!(
        document.reconstruct(&apply(&document, "teh body here.", "the body here.")),
        Ok("---\ntitle: Teh Note\nid: ab_12\n---\nthe body here.".into())
    );
    // The block is one indivisible atom: deleting it leaves the body unanchored.
    refused(&document, &masked.replacen("__STET_0_0__", "", 1));
    // Metadata is metadata: its own text is not editable prose.
    refused(
        &document,
        &masked.replace("__STET_0_0__", "---\ntitle: The Note\nid: ab_12\n---\n"),
    );
    // CRLF documents and the `...` closing marker are the same exact block.
    let crlf = full_correction("---\r\nkey: Teh\r\n---\r\nteh body", &[]).unwrap();
    assert!(
        crlf.masked().starts_with("__STET_0_0__"),
        "{:?}",
        crlf.masked()
    );
    let dots = full_correction("---\nkey: Teh\n...\nteh body", &[]).unwrap();
    assert!(
        dots.masked().starts_with("__STET_0_0__"),
        "{:?}",
        dots.masked()
    );
    assert_exact("---\nkey: Teh\n---\nteh body");
}

#[test]
fn frontmatter_after_a_document_level_boundary_is_still_metadata() {
    // A leading UTF-8 BOM or leading blank lines are a document-level boundary, not
    // content: the frontmatter after them is still an exact block the model may not edit.
    for source in [
        "\u{FEFF}---\nkey: Teh\n---\nteh body",
        "\n---\nkey: Teh\n---\nteh body",
        "\r\n\r\n---\r\nkey: Teh\r\n---\r\nteh body",
        "\u{FEFF}\n---\nkey: Teh\n---\nteh body",
    ] {
        let document =
            full_correction(source, &[]).unwrap_or_else(|error| panic!("{source:?}: {error:?}"));
        let masked = document.masked();
        for atom in ["key: Teh", "---"] {
            assert!(!masked.contains(atom), "{source:?} -> {masked:?}");
        }
        assert_eq!(document.reconstruct(masked).unwrap(), source);
        assert_eq!(
            document.reconstruct(&apply(&document, "teh body", "the body")),
            Ok(source.replace("teh body", "the body"))
        );
    }
    // An unclosed block at the true document start is not a document we can edit safely.
    assert!(matches!(
        full_correction("---\nkey: Teh", &[]),
        Err(ProtectionError::UnsupportedSyntax)
    ));
    // After a boundary the same bytes could be an ordinary thematic break followed by prose,
    // so nothing is refused there and the text stays editable as ordinary Markdown.
    let unclosed = full_correction("\n---\nkey: Teh", &[]).unwrap();
    assert_eq!(
        unclosed.reconstruct(unclosed.masked()).unwrap(),
        "\n---\nkey: Teh"
    );
}

#[test]
fn fenced_code_including_unclosed_and_marker_shaped_text_is_literal() {
    let source = "teh first.\n```rust\nlet bad = 1;\n```\nteh last.";
    let document = full_correction(source, &[]).unwrap();
    for atom in ["```rust", "let bad = 1;"] {
        assert!(!document.masked().contains(atom), "{atom}");
    }
    assert_eq!(
        document.reconstruct(&apply(&document, "teh", "the")),
        Ok("the first.\n```rust\nlet bad = 1;\n```\nthe last.".into())
    );
    // An unclosed fence runs to the end of the selection: still one literal atom.
    let unclosed = full_correction("teh\n```rust\nlet bad = 1;\n", &[]).unwrap();
    assert!(
        !unclosed.masked().contains("let bad = 1;"),
        "{:?}",
        unclosed.masked()
    );
    assert_exact("teh\n```rust\nlet bad = 1;\n");
    // A tilde fence is an atom for the same reason.
    assert_exact("~~~\nteh bad\n~~~\nteh");
    // Fence content that looks like a marker namespace is still content, so the real
    // markers pick a nonce the literal text does not occupy.
    let shaped = full_correction("```\n__STET_0_0__\n```\nteh end", &[]).unwrap();
    assert!(
        shaped.masked().starts_with("__STET_1_0__"),
        "{:?}",
        shaped.masked()
    );
    assert_eq!(
        shaped.reconstruct(&shaped.masked().replace("teh end", "the end")),
        Ok("```\n__STET_0_0__\n```\nthe end".into())
    );
    // A longer fence keeps a shorter fence inside it literal.
    assert!(
        !full_correction("````rust\n``` nested\n````\nteh", &[])
            .unwrap()
            .masked()
            .contains("nested")
    );
}

#[test]
fn whole_links_and_embeds_including_code_in_visible_text() {
    for (source, atom) in [
        (
            "[see `bad_code` here](https://example.test/a) teh",
            "[see `bad_code` here](https://example.test/a)",
        ),
        (
            "![alt `bad`](img.png \"bad title\") teh",
            "![alt `bad`](img.png \"bad title\")",
        ),
        ("[[Note|bad lable]] teh", "[[Note|bad lable]]"),
        ("![[img|width]] teh", "![[img|width]]"),
        ("[multi `a` and *em*](<a b.md>) teh", "<a b.md>"),
    ] {
        let document = full_correction(source, &[]).unwrap();
        assert!(!document.masked().contains(atom), "{source:?}");
        assert_eq!(
            document.reconstruct(&apply(&document, "teh", "the")),
            Ok(source.replace("teh", "the"))
        );
    }
    // The complete link, display label included, is one atom: a label edit is not admitted
    // as prose because the model cannot see a separate label span.
    assert_exact("[see `bad_code` here](https://example.test/a) teh");
}

#[test]
fn comparison_operators_inside_markup_never_repair_malformed_tag_syntax() {
    for source in [
        r#"<tag attr="x < 3">text</tag>"#,
        r#"<tag attr="<">text</tag>"#,
        "<tag < 3>",
        "<tag <3>",
        "</tag < 3>",
    ] {
        assert!(
            matches!(
                full_correction(source, &[]),
                Err(ProtectionError::UnsupportedSyntax)
            ),
            "{source:?}"
        );
    }
    for source in [
        "<!-- x < 3 -->teh",
        "<![CDATA[x < 3]]>teh",
        "<?test x < 3 ?>teh",
    ] {
        let document = full_correction(source, &[]).unwrap();
        assert_eq!(
            document.reconstruct(&document.masked().replace("teh", "the")),
            Ok(source.replace("teh", "the"))
        );
    }
}

#[test]
fn mathematical_less_than_is_prose_even_beside_real_xml() {
    for source in [
        "teh latency < 100ms",
        "teh value x<3 and y<=5",
        "teh value <-3 and << 2",
        "teh comparison ends with <",
        "<p>teh latency < 100ms</p>",
        "teh x < y; <étiquette>teh</étiquette>",
    ] {
        let document =
            full_correction(source, &[]).unwrap_or_else(|error| panic!("{source:?}: {error:?}"));
        assert_eq!(
            document.reconstruct(&document.masked().replace("teh", "the")),
            Ok(source.replace("teh", "the")),
            "{source:?}"
        );
    }
    for source in ["<p a='unfinished", "<p>teh</unfinished", "teh <unfinished"] {
        assert!(
            matches!(
                full_correction(source, &[]),
                Err(ProtectionError::UnsupportedSyntax)
            ),
            "{source:?}"
        );
    }
}

#[test]
fn xml_and_html_syntax_is_preserved_without_reserializing_text() {
    let source = "<p class=\"bad\" id='x'>teh helo</p>";
    let document = full_correction(source, &[]).unwrap();
    for atom in ["<p class", "id='x'", "</p>"] {
        assert!(!document.masked().contains(atom), "{atom}");
    }
    // Attribute text is not prose; element text is.
    assert_eq!(
        document.reconstruct(&apply(&document, "teh", "the")),
        Ok("<p class=\"bad\" id='x'>the helo</p>".into())
    );
    // Entities are atoms: an adjacent `<` or `&` in prose cannot become new syntax.
    let escaped = full_correction("<p>teh &amp; helo</p>", &[]).unwrap();
    assert!(
        !escaped.masked().contains("&amp;"),
        "{:?}",
        escaped.masked()
    );
    assert_eq!(
        escaped.reconstruct(&apply(&escaped, "helo", "hello")),
        Ok("<p>teh &amp; hello</p>".into())
    );
    refused_syntax(&escaped, &apply(&escaped, "helo", "helo &amp; bye"));
    refused_syntax(&escaped, &escaped.masked().replace("teh ", "teh &lt; "));
    // Comments, CDATA, declarations, processing instructions and self-closing tags are
    // source syntax, not text the model may rewrite.
    for source in [
        "<!--bad-->teh",
        "<![CDATA[bad]]>teh",
        "<?xml version=\"1.0\"?><r>teh</r>",
        "<?php teh ?>teh",
        "<!DOCTYPE html><p>teh</p>",
        "line<br/>teh",
    ] {
        assert_exact(source);
    }
    // A camelCase element name is still markup: it is parsed as a tag, never left as prose
    // that could swallow a following element (this is the regression the XML lexical view
    // and the plain-hazard split exist for).
    let camel = full_correction("<srcMainFile a><p>teh</p></srcMainFile>", &[]).unwrap();
    assert!(!camel.masked().contains("<p>"), "{:?}", camel.masked());
    assert!(
        !camel.masked().contains("srcMainFile"),
        "{:?}",
        camel.masked()
    );
    assert_exact("<srcMainFile a><p>teh</p></srcMainFile>");
    // Malformed token syntax stays an unsupported selection; nothing is guessed.
    assert!(matches!(
        full_correction("<p a='unfinished", &[]),
        Err(ProtectionError::UnsupportedSyntax)
    ));
}

#[test]
fn identifiers_paths_urls_emails_versions_and_task_markers() {
    let source = concat!(
        "Call srcMainFile and snake_case_var with SOME_CONST.\n",
        "Open src/main.rs, C:\\dir\\file.txt, /usr/local/bin and a/b/c.\n",
        "Version 1.2.3, tag v2.0.0-beta.1, host 10.0.0.1, mail a@b.test.\n",
        "See https://example.test/a?b=1 for details.\n",
        "Names like AMRish stay prose."
    );
    let document = full_correction(source, &[]).unwrap();
    let masked = document.masked();
    for atom in [
        "srcMainFile",
        "snake_case_var",
        "SOME_CONST",
        "src/main.rs",
        "C:\\dir\\file.txt",
        "/usr/local/bin",
        "a/b/c",
        "1.2.3",
        "v2.0.0-beta.1",
        "10.0.0.1",
        "a@b.test",
        "https://example.test/a?b=1",
    ] {
        assert!(!masked.contains(atom), "{atom} in {masked:?}");
    }
    // Ordinary prose is not swept up: capitalised words, single decimals and prose slashes
    // are still the model's to correct.
    for prose in ["Call", "Names", "AMRish", "Version", "details"] {
        assert!(masked.contains(prose), "{prose} in {masked:?}");
    }
    let plain = full_correction("pi is 3.14 and 2.5, yes and/or no", &[]).unwrap();
    assert_eq!(plain.masked(), "pi is 3.14 and 2.5, yes and/or no");
    assert_exact(source);
    // A model reply that rewrites an identifier or a version can only do so by replacing
    // the marker, and that is refused even though the bytes look like ordinary text.
    let mut rewritten = 0;
    for (marker, atom) in document.protected() {
        if atom == "srcMainFile" || atom == "1.2.3" {
            refused(&document, &masked.replace(marker, "rewritten_bad"));
            rewritten += 1;
        }
    }
    assert_eq!(rewritten, 2);
    // Task markers are exact: the checkbox state is not prose the model may flip.
    assert_exact("- [ ] teh item\n- [x] done\n- [X] also done");
    let tasks = full_correction("- [ ] teh item", &[]).unwrap();
    assert!(!tasks.masked().contains("[ ]"), "{:?}", tasks.masked());
    assert_eq!(
        tasks.reconstruct(&apply(&tasks, "teh", "the")),
        Ok("- [ ] the item".into())
    );
}

#[test]
fn admitted_normalization_is_provably_content_preserving() {
    // The only normalization the protection path admits is a difference in whitespace
    // *between* syntax tokens: `signature_token` folds it and `break_runs` verifies the
    // line structure separately. Content bytes are never normalized.
    let document = full_correction("<p  class=\"a\"   id='b'>teh helo</p>", &[]).unwrap();
    let padded = apply(&document, "teh helo", "the  hello");
    assert_eq!(
        document.reconstruct(&padded),
        Ok("<p  class=\"a\"   id='b'>the  hello</p>".into())
    );
    // The tag, its unusual spacing and its quoting are one atom: the model never receives
    // them, so its own spacing cannot replace the original's bytes.
    for atom in ["<p", "class=\"a\"", "id='b'", "</p>"] {
        assert!(!document.masked().contains(atom), "{atom}");
    }
    // The fingerprint folds only whitespace between tokens, never a token itself: text the
    // model adds as fresh syntax is refused.
    refused_syntax(&document, &apply(&document, "teh helo", "the helo &amp;"));
    // Trailing whitespace is restored from the original's known bytes, never invented.
    let tail = full_correction("teh cat sat. \nThe dog ran fast.\n ", &[]).unwrap();
    assert_eq!(tail.masked(), "teh cat sat. \nThe dog ran fast.\n ");
    assert_eq!(
        tail.reconstruct("The cat sat.\nThe dog ran fast.").unwrap(),
        "The cat sat.\nThe dog ran fast.\n "
    );
    // Unicode scalars, combining marks and literal marker-shaped text round-trip
    // byte-for-byte: no normalization pass can strip them.
    for source in [
        "teh \u{200d}zero\u{200d}width 🧑🏽‍💻 combining e\u{301} \n",
        "literal <think>teh</think> STET_CONTENT_0 __STET_0_0__\n",
    ] {
        assert_exact(source);
    }
}

#[test]
fn plain_text_indentation_and_soft_breaks_are_not_syntax() {
    // The owner's refusal: a plain-text passage whose first line carried a 2-space indent.
    // pulldown-cmark reports that indent and each soft break as source gaps outside its
    // text events, so the signature turned them into empty tokens; a model trimming the
    // indent then looked like a markup change on text that has no markup at all.
    let source = "  teh first line of hte passage\nand teh second line stays here.";
    let document = full_correction(source, &[]).unwrap();
    assert_eq!(document.masked(), source);
    assert_eq!(
        document.reconstruct("The first line of the passage\nand the second line stays here."),
        Ok("The first line of the passage\nand the second line stays here.".into())
    );
    // Reindentation is spacing the model owns, as long as the line structure survives.
    assert_eq!(
        document.reconstruct("   The first line\n  and the second line stays here."),
        Ok("   The first line\n  and the second line stays here.".into())
    );
    // Four spaces would make the first line a code block: that is a real syntax change.
    refused_syntax(
        &document,
        "    The first line\n  and the second line stays here.",
    );
    // Indented continuation lines and blank-line-separated paragraphs round-trip exactly.
    for source in [
        "  teh item\n   deeper teh item\n\nteh final",
        "teh one\r\nteh two",
    ] {
        assert_exact(source);
    }
    // Blank-line density drift (\n -> \n\n) normalizes back to the original's exact single break.
    assert_eq!(
        document.reconstruct("The first line\n\nand the second line stays here."),
        Ok("The first line\nand the second line stays here.".into())
    );
    // Merging lines into a single line is still a structure change and stays refused.
    refused_layout(&document, "The first line and the second line stays here.");
}

#[test]
fn the_document_boundary_is_restored_not_refused() {
    // A BOM and leading blank lines are a document-level boundary, not content: a model
    // that trims or echoes them gets the original bytes back instead of a refusal.
    for source in [
        "\u{FEFF}teh cat sat.",
        "\n\nteh cat sat.",
        "\u{FEFF}\n\nteh cat sat.",
        "\r\n\r\nteh cat sat.",
    ] {
        let document = full_correction(source, &[]).unwrap();
        let boundary = &source[..source.len() - "teh cat sat.".len()];
        let corrected = "The cat sat.";
        assert_eq!(
            document.reconstruct(corrected),
            Ok(format!("{boundary}{corrected}")),
            "{source:?}"
        );
        assert_eq!(
            document.reconstruct(&format!("{boundary}{corrected}")),
            Ok(format!("{boundary}{corrected}")),
            "{source:?}"
        );
    }
    // Blank lines the model adds before the first word are its own structure change.
    let plain = full_correction("teh cat sat.", &[]).unwrap();
    refused_layout(&plain, "\n\nthe cat sat.");
    // A model may echo the BOM while dropping the boundary's blank lines; the BOM is not
    // whitespace, so without an explicit strip it would be prepended twice.
    let bom_and_blanks = full_correction("\u{FEFF}\n\nteh cat sat.", &[]).unwrap();
    for reply in ["\u{FEFF}The cat sat.", " \u{FEFF}The cat sat."] {
        assert_eq!(
            bom_and_blanks.reconstruct(reply),
            Ok("\u{FEFF}\n\nThe cat sat.".into()),
            "{reply:?}"
        );
    }
}

#[test]
fn deleted_duplicated_or_reordered_markers_are_refused_with_the_original_retained() {
    let source = "---\nkey: Teh\n---\nteh `one` [l](https://ex.test) 1.2.3 done";
    let document = full_correction(source, &[]).unwrap();
    let masked = document.masked();
    let markers: Vec<&str> = document.protected().map(|(marker, _)| marker).collect();
    assert!(markers.len() >= 4, "{markers:?}");
    let mut replies = Vec::new();
    replies.push(masked.replacen(markers[0], "", 1));
    replies.push(masked.replacen(markers[1], "", 1));
    replies.push(format!("{masked} {}", markers[0]));
    replies.push(masked.replace(markers[1], markers[2]));
    replies.push(format!("{} {}", markers[0], masked));
    let (first, rest) = masked.split_once(markers[1]).unwrap();
    replies.push(format!("{}{first}{rest}", markers[1]));
    replies.push(masked.replace(markers[0], "__STET_9_0__"));
    for reply in replies {
        refused(&document, &reply);
    }
    // The captured original is untouched by any refusal.
    assert_eq!(document.original(), source);
    assert_eq!(document.reconstruct(masked).unwrap(), source);
    // The job layer keeps the original too and produces no verdict.
    let mut job = CorrectionJob::new(id(), full_correction(source, &[]).unwrap());
    assert_eq!(
        job.complete(id(), &masked.replacen(markers[0], "", 1), "stop", false),
        Err(CorrectionError::Protection(ProtectionError::MarkerMismatch))
    );
    assert_eq!(
        job.take_replacement(id()),
        Err(CorrectionError::NotComplete)
    );
    assert_eq!(job.original(), source);
}

#[test]
fn merged_split_and_added_line_breaks_are_refused() {
    let source = "# Heading\n\nteh first line.\nThe second `code` line.\n\n- [ ] task";
    let document = full_correction(source, &[]).unwrap();
    let good = document.masked().replace("teh first", "the first");
    assert_eq!(
        document.reconstruct(&good),
        Ok(source.replace("teh first", "the first"))
    );
    for reply in [
        good.replace(".\nThe", ". The"),
        good.replace("first line.", "first\nline."),
        format!("{good}\n"),
    ] {
        refused_layout(&document, &reply);
    }
    // Blank-line density drift (\n <-> \n\n) normalizes back to the original's exact breaks.
    assert_eq!(
        document.reconstruct(&good.replace("first line.\n", "first line.\n\n")),
        Ok(source.replace("teh first", "the first"))
    );
    refused_layout(&document, &good.replace("line.\n", "line.\n\n"));
    assert_eq!(
        document.reconstruct(&good.replace("\n\n", "\n")),
        Ok(source.replace("teh first", "the first"))
    );
}

#[test]
fn every_breadth_case_reaches_the_model_as_markers_in_the_user_role() {
    let source = concat!(
        "\u{FEFF}---\nkey: Teh\n---\n",
        "# Teh heading\n",
        "- [ ] a task with 1.2.3 and srcMainFile\n",
        "```\nlet bad = 1;\n```\n",
        "[lable `c`](https://example.test/a) ![[img|w]] <p a='b'>teh &amp; helo</p>\n",
        "see src/main.rs or a@b.test"
    );
    let document = full_correction(source, &[]).unwrap();
    let request = messages(&document);
    for atom in [
        "key: Teh",
        "let bad = 1;",
        "https://example.test/a",
        "img|w",
        "<p a='b'>",
        "&amp;",
        "src/main.rs",
        "a@b.test",
        "srcMainFile",
        "1.2.3",
        "[ ]",
    ] {
        assert!(!request.user.contains(atom), "{atom} reached the model");
    }
    assert_eq!(
        request.user.lines().count(),
        document.masked().lines().count() + 2
    );
    assert_eq!(document.reconstruct(document.masked()).unwrap(), source);
    // A protected original round-trips through a real correction job end to end.
    let mut job = CorrectionJob::with_task(
        id(),
        full_correction(source, &[]).unwrap(),
        Task::ExistingNotes,
    );
    let good = document.masked().replace("heading", "Heading");
    job.complete(id(), &good, "stop", false).unwrap();
    assert_eq!(
        job.take_replacement(id()).unwrap(),
        source.replace("heading", "Heading")
    );
    assert_eq!(job.original(), source);
    // The same job refuses a reply that loses a protected atom and keeps the original.
    let mut refused_job = CorrectionJob::with_task(
        id(),
        full_correction(source, &[]).unwrap(),
        Task::ExistingNotes,
    );
    assert!(
        refused_job
            .complete(
                id(),
                &document.masked().replacen("__STET_0_0__", "", 1),
                "stop",
                false
            )
            .is_err()
    );
    assert_eq!(
        refused_job.take_replacement(id()),
        Err(CorrectionError::NotComplete)
    );
    assert_eq!(refused_job.original(), source);
}

#[test]
fn paragraph_blank_line_normalization_is_admitted() {
    // Consecutive blank lines > 2 clamped to 2 (run.min(2)) allows LLM blank line normalization
    // between paragraphs (e.g. 3 newlines normalized to 2) without triggering LayoutMismatch.
    let source = "First paragraph.\n\n\nSecond paragraph.\n\n\n\nThird paragraph.";
    let document = full_correction(source, &[]).unwrap();
    let normalized = "First paragraph.\n\nSecond paragraph.\n\nThird paragraph.";
    assert_eq!(document.reconstruct(normalized), Ok(normalized.into()));

    // Single-newline density drift restores the original's exact paragraph breaks.
    assert_eq!(
        document.reconstruct("First paragraph.\nSecond paragraph.\n\nThird paragraph."),
        Ok(source.into())
    );
    // Collapsing paragraphs into spaces (dropping a break) is still refused.
    refused_layout(
        &document,
        "First paragraph. Second paragraph.\n\nThird paragraph.",
    );
}

#[test]
fn markdown_punctuation_refinement_adjacent_to_emphasis_is_admitted() {
    // Punctuation adjustments adjacent to Markdown tags (e.g. "*word* ," -> "*word*,")
    // must not trigger SyntaxMismatch because prose punctuation is excluded from delimiter tokens.
    let source = "hello *world* , test";
    let document = full_correction(source, &[]).unwrap();
    let fixed = apply(&document, " , test", ", test");
    assert_eq!(
        document.reconstruct(&fixed),
        Ok("hello *world*, test".into())
    );

    // Inventing new markdown delimiters in editable prose triggers SyntaxMismatch.
    refused_syntax(&document, &apply(&document, "test", "~test~"));
}
