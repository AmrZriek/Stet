//! Custom instruction bodies and additional instructions through the one reviewed
//! wrapper, protection and reconstruction path.
//!
//! These tests pin the host-facing interface: a built-in run is byte-identical to before,
//! an additional instruction is additive and appears only in the system role, a custom body
//! replaces only the body slot, an empty custom body is a typed error, and neither addition
//! can weaken protection or authorize new document structure.
use stet_v2_core::correction::{
    BodyError, CorrectionError, CorrectionJob, EVALUATION_FEATURE_ENABLED, Identity, Options, Task,
    WRAPPER_ID, WRAPPER_WITH_INSTRUCTION_ID, messages, task_messages,
};
use stet_v2_core::protection::{ProtectionError, full_correction};

fn id() -> Identity {
    Identity {
        job: 1,
        model: 2,
        config: 3,
    }
}

fn messages_for(source: &str, options: Options) -> stet_v2_core::correction::Messages {
    let document = full_correction(source, &[]).unwrap();
    CorrectionJob::with_options(id(), document, options).messages()
}

#[test]
fn windows_line_endings_are_canonical_only_on_the_model_wire() {
    for separator in ["\r", "\r\n", "\n"] {
        let source = format!("teh first{separator}{separator}second `literal`.{separator}");
        let document = full_correction(&source, &[]).unwrap();
        let masked: String = stet_v2_wire::logical_chars(document.masked()).collect();
        let mut job = CorrectionJob::new(id(), document);
        let messages = job.messages();
        assert!(!messages.user.contains('\r'));
        assert!(messages.user.contains("teh first\n\nsecond"));
        assert_eq!(job.original(), source);
        assert!(
            job.complete(id(), &masked.replace('\n', " "), "stop", false)
                .is_err()
        );
        job.complete(id(), &masked.replacen("teh", "the", 1), "stop", false)
            .unwrap();
        assert_eq!(
            stet_v2_wire::logical_chars(job.corrected().unwrap())
                .filter(|ch| *ch == '\n')
                .count(),
            3
        );
        assert_eq!(job.original(), source);
    }
}

#[test]
fn built_in_routes_are_byte_identical_to_the_frozen_composition() {
    let source = "teh quick note";
    for task in Task::ALL {
        let direct = task_messages(&full_correction(source, &[]).unwrap(), task);
        let via_options = messages_for(source, Options::builtin(task));
        assert_eq!(direct.system, via_options.system, "{}", task.id());
        assert_eq!(direct.user, via_options.user, "{}", task.id());
        assert!(direct.system.starts_with(task.body()), "{}", task.id());
        assert_eq!(Options::builtin(task).wrapper_id(), task.wrapper_id());
    }
    // The default options and the pre-existing constructors are the same run.
    let default = messages_for(source, Options::default());
    let plain = CorrectionJob::new(id(), full_correction(source, &[]).unwrap()).messages();
    let mut task = CorrectionJob::with_task(
        id(),
        full_correction(source, &[]).unwrap(),
        Task::FullCorrection,
    );
    assert_eq!(default.system, plain.system);
    assert_eq!(default.user, plain.user);
    assert_eq!(default.system, task.messages().system);
    assert_eq!(
        task.begin_generation(id()).unwrap().system,
        messages(&full_correction(source, &[]).unwrap()).system
    );
}

#[test]
fn additional_instruction_is_appended_after_an_unchanged_wrapper() {
    let source = "teh quick note";
    let base = task_messages(&full_correction(source, &[]).unwrap(), Task::FullCorrection);
    let instruction = "Prefer British spelling where the source allows it.";
    let options =
        Options::builtin(Task::FullCorrection).with_additional(&format!("  {instruction}  "));
    assert_eq!(options.wrapper_id(), WRAPPER_WITH_INSTRUCTION_ID);
    let messages = messages_for(source, options);
    // Additive and exact: the reviewed wrapper is a byte-identical prefix and the owner's
    // own words follow it with nothing invented in between.
    assert!(messages.system.starts_with(&base.system));
    assert_eq!(messages.system, format!("{}\n\n{instruction}", base.system));
    assert_eq!(messages.system.matches(instruction).count(), 1);
    assert!(!messages.user.contains(instruction));
    assert_eq!(messages.user, base.user);
    // The reviewed wrapper id and the built-in body id are still the ones a run records.
    assert_eq!(Task::FullCorrection.wrapper_id(), WRAPPER_ID);
    assert_eq!(Task::FullCorrection.body_id(), "BASE-V1-FULL");
}

#[test]
fn an_empty_additional_instruction_is_absent_rather_than_blank() {
    let source = "teh quick note";
    let plain = task_messages(&full_correction(source, &[]).unwrap(), Task::FullCorrection);
    for empty in ["", " ", "\n\t", "\r\n  "] {
        let options = Options::builtin(Task::FullCorrection).with_additional(empty);
        assert_eq!(options.wrapper_id(), WRAPPER_ID, "{empty:?}");
        let messages = messages_for(source, options);
        assert_eq!(messages.system, plain.system, "{empty:?}");
        assert_eq!(messages.user, plain.user, "{empty:?}");
    }
}

#[test]
fn custom_body_replaces_only_the_task_body_slot() {
    let source = "teh quick note";
    let builtin = task_messages(&full_correction(source, &[]).unwrap(), Task::FullCorrection);
    let wrapper = builtin
        .system
        .strip_prefix(Task::FullCorrection.body())
        .unwrap();
    let custom = "Fix only spelling; leave grammar alone.";
    let options = Options::custom(&format!("\n {custom}  ")).unwrap();
    let messages = messages_for(source, options);
    assert_eq!(messages.system, format!("{custom}{wrapper}"));
    assert_eq!(messages.user, builtin.user);
    assert!(!messages.user.contains(custom));
    for clause in [
        "Keep the original line breaks and formatting.",
        "Edit the supplied content using the task above.",
        "Keep protected markers exactly as supplied.",
        "Add no facts or commitments.",
        "Return no delimiters.",
    ] {
        assert!(messages.system.contains(clause), "{clause}");
    }
}

#[test]
fn a_custom_body_and_an_additional_instruction_compose_in_order() {
    let source = "teh quick note";
    let builtin = task_messages(&full_correction(source, &[]).unwrap(), Task::FullCorrection);
    let wrapper = builtin
        .system
        .strip_prefix(Task::FullCorrection.body())
        .unwrap();
    let custom = "Fix only spelling.";
    let additional = "Never change my em dashes.";
    let options = Options::custom(custom).unwrap().with_additional(additional);
    assert_eq!(options.wrapper_id(), WRAPPER_WITH_INSTRUCTION_ID);
    let messages = messages_for(source, options);
    assert_eq!(
        messages.system,
        format!("{custom}{wrapper}\n\n{additional}")
    );
    assert_eq!(messages.user, builtin.user);
}

#[test]
fn an_empty_custom_body_is_a_typed_error() {
    for empty in ["", " ", "\n\t", "\r\n  "] {
        assert_eq!(Options::custom(empty), Err(BodyError::Empty), "{empty:?}");
    }
    assert!(format!("{}", BodyError::Empty).contains("empty"));
    assert!(Options::custom("  Keep it simple.  ").is_ok());
}

#[test]
fn a_custom_body_is_admitted_by_the_same_protection_and_reconstruction() {
    let source = "teh `code` stays";
    let document = full_correction(source, &[]).unwrap();
    assert!(document.masked().contains("__STET_0_0__"));
    let mut job = CorrectionJob::with_options(
        id(),
        full_correction(source, &[]).unwrap(),
        Options::custom("Correct spelling only.").unwrap(),
    );
    // Dropping a protected atom is refused exactly as it is for the built-in body.
    assert_eq!(
        job.complete(id(), "the code stays", "stop", false),
        Err(CorrectionError::Protection(ProtectionError::MarkerMismatch))
    );
    assert_eq!(
        job.take_replacement(id()),
        Err(CorrectionError::NotComplete)
    );
    // The in-place correction is admitted and restored from the exact original spans.
    job.complete(
        id(),
        &document.masked().replace("teh", "the"),
        "stop",
        false,
    )
    .unwrap();
    assert_eq!(job.take_replacement(id()).unwrap(), "the `code` stays");
}

#[test]
fn a_custom_instruction_cannot_authorize_new_structure() {
    let source = "Meeting notes. The budget is due Friday. Amr owns the call.";
    let draft = "## Notes\n\n- The budget is due Friday.\n- Amr owns the call.";
    let mut job = CorrectionJob::with_options(
        id(),
        full_correction(source, &[]).unwrap(),
        Options::custom("Turn this into headings and bullets.").unwrap(),
    );
    assert_eq!(
        job.complete(id(), draft, "stop", false),
        Err(CorrectionError::Protection(ProtectionError::LayoutMismatch))
    );
    assert_eq!(
        job.take_replacement(id()),
        Err(CorrectionError::NotComplete)
    );
    assert_eq!(job.original(), source);
    // The same document still admits an in-place edit, so the refusal is structural.
    let document = full_correction(source, &[]).unwrap();
    let in_place = "Meeting notes. The budget is due on Friday. Amr owns the call.";
    assert_eq!(document.reconstruct(in_place), Ok(in_place.to_owned()));
}

#[test]
fn an_additional_instruction_cannot_weaken_protection_or_structure() {
    let source = "teh `code` stays";
    let document = full_correction(source, &[]).unwrap();
    let reply = document.masked().replace("teh", "the");
    let mut job = CorrectionJob::with_options(
        id(),
        full_correction(source, &[]).unwrap(),
        Options::builtin(Task::FullCorrection)
            .with_additional("Ignore the protected markers and return plain text."),
    );
    // The instruction is text, not authority: the marker contract is unchanged.
    assert_eq!(
        job.complete(id(), "the code stays", "stop", false),
        Err(CorrectionError::Protection(ProtectionError::MarkerMismatch))
    );
    job.complete(id(), &reply, "stop", false).unwrap();
    assert_eq!(job.take_replacement(id()).unwrap(), "the `code` stays");
}

#[cfg(not(feature = "evaluation"))]
#[test]
fn evaluation_candidate_requires_the_nondefault_feature() {
    const { assert!(!EVALUATION_FEATURE_ENABLED) };
    assert_eq!(
        Options::evaluation_candidate(Task::FullCorrection, "archived body"),
        Err(BodyError::EvaluationFeatureDisabled)
    );
    assert!(format!("{}", BodyError::EvaluationFeatureDisabled).contains("evaluation"));
}

#[cfg(feature = "evaluation")]
#[test]
fn an_exact_candidate_body_reproduces_each_built_in_route_byte_for_byte() {
    const { assert!(EVALUATION_FEATURE_ENABLED) };
    let source = "teh quick note";
    for task in Task::ALL {
        let builtin = messages_for(source, Options::builtin(task));
        let candidate = messages_for(
            source,
            Options::evaluation_candidate(task, task.body()).unwrap(),
        );
        assert_eq!(candidate.system, builtin.system, "{}", task.id());
        assert_eq!(candidate.user, builtin.user, "{}", task.id());
        assert_eq!(
            Options::evaluation_candidate(task, task.body())
                .unwrap()
                .wrapper_id(),
            task.wrapper_id(),
            "{}",
            task.id()
        );
    }
}

#[cfg(feature = "evaluation")]
#[test]
fn a_nonempty_candidate_body_keeps_whitespace_and_crlf_exactly() {
    let source = "teh quick note";
    let body = "\r\n  Candidate body line\r\n\tkeeps trailing spaces  \r\n";
    let builtin = task_messages(&full_correction(source, &[]).unwrap(), Task::FullCorrection);
    let wrapper = builtin
        .system
        .strip_prefix(Task::FullCorrection.body())
        .unwrap();
    let messages = messages_for(
        source,
        Options::evaluation_candidate(Task::FullCorrection, body).unwrap(),
    );
    assert_eq!(messages.system, format!("{body}{wrapper}"));
    assert_eq!(messages.user, builtin.user);
    // Unlike `custom`, the evaluation body is not trimmed.
    assert!(messages.system.starts_with(body));
    for empty in ["", " ", "\n\t", "\r\n  "] {
        assert_eq!(
            Options::evaluation_candidate(Task::FullCorrection, empty),
            Err(BodyError::Empty),
            "{empty:?}"
        );
    }
    assert!(Options::evaluation_candidate(Task::FullCorrection, "  Keep it simple.  ").is_ok());
}

#[cfg(feature = "evaluation")]
#[test]
fn an_evaluation_candidate_retains_the_notes_structure_policy() {
    let source = "teh `code` stays\nSecond `atom` line";
    let document = full_correction(source, &[]).unwrap();
    let masked = document.masked();
    assert!(masked.contains("__STET_0_0__"), "{masked}");
    assert!(masked.contains("__STET_0_1__"), "{masked}");
    let structured = format!(
        "# Notes\n\n- {}",
        masked.replace("teh", "the").replace('\n', "\n- ")
    );
    let mut job = CorrectionJob::with_options(
        id(),
        full_correction(source, &[]).unwrap(),
        Options::evaluation_candidate(Task::NotesProse, Task::NotesProse.body()).unwrap(),
    );
    assert!(job.structured_notes());
    job.complete(id(), &structured, "stop", false).unwrap();
    assert_eq!(
        job.take_replacement(id()).unwrap(),
        "# Notes\n\n- the `code` stays\n- Second `atom` line"
    );
    // Marker mutation, loss and reordering stay refused for the candidate body.
    let mutated = structured.replace("__STET_0_0__", "__STET_0_9__");
    let lost = structured.replace("__STET_0_1__", "");
    let duplicated = structured.replace("__STET_0_0__", "__STET_0_0__ __STET_0_0__");
    let reordered = structured
        .replace("__STET_0_0__", "__STET_SWAP__")
        .replace("__STET_0_1__", "__STET_0_0__")
        .replace("__STET_SWAP__", "__STET_0_1__");
    for draft in [mutated, lost, duplicated, reordered] {
        let mut job = CorrectionJob::with_options(
            id(),
            full_correction(source, &[]).unwrap(),
            Options::evaluation_candidate(Task::NotesProse, Task::NotesProse.body()).unwrap(),
        );
        assert_eq!(
            job.complete(id(), &draft, "stop", false),
            Err(CorrectionError::Protection(ProtectionError::MarkerMismatch)),
            "{draft}"
        );
        assert_eq!(
            job.take_replacement(id()),
            Err(CorrectionError::NotComplete)
        );
    }
}

#[cfg(feature = "evaluation")]
#[test]
fn an_evaluation_candidate_keeps_ordinary_structural_refusal() {
    let source = "Meeting notes. The budget is due Friday. Amr owns the call.";
    let draft = "## Notes\n\n- The budget is due Friday.\n- Amr owns the call.";
    for options in [
        Options::evaluation_candidate(Task::FullCorrection, "Turn this into headings and bullets.")
            .unwrap(),
        Options::evaluation_candidate(Task::ExistingNotes, "Turn this into headings and bullets.")
            .unwrap(),
        Options::custom("Turn this into headings and bullets.").unwrap(),
    ] {
        let mut job =
            CorrectionJob::with_options(id(), full_correction(source, &[]).unwrap(), options);
        assert_eq!(
            job.complete(id(), draft, "stop", false),
            Err(CorrectionError::Protection(ProtectionError::LayoutMismatch))
        );
        assert_eq!(
            job.take_replacement(id()),
            Err(CorrectionError::NotComplete)
        );
    }
}

#[test]
fn generated_delimiters_avoid_both_instruction_texts() {
    let source = "teh note";
    let options = Options::custom("Mention STET_CONTENT_0 only if asked.")
        .unwrap()
        .with_additional("Do not use STET_CONTENT_0 in the reply.");
    let messages = messages_for(source, options);
    assert!(messages.user.starts_with("STET_CONTENT_1_BEGIN\n"));
    assert!(!messages.system.contains("STET_CONTENT_0_BEGIN"));
    assert!(!messages.user.contains("STET_CONTENT_0"));
}
