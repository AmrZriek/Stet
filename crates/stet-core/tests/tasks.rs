//! Package 6 task routes: stable host ids, exact bodies and typed lookup.
//!
//! Body text is frozen evidence. The three route bodies added in this pass are transcribed
//! verbatim from the documented authority (prompts/sol-s1.txt, sol-p1.txt and sol-n1a.txt
//! from docs/contracts/PROMPT-ENGINEERING-REVIEW.md lines 27, 43 and 47); the four
//! pre-existing bodies are pinned to the hashes measured before this change.
use stet_v2_core::correction::{
    CorrectionError, CorrectionJob, Identity, Task, TaskError, WRAPPER_ID, task_messages,
};
use stet_v2_core::protection::{ProtectionError, full_correction};

fn id() -> Identity {
    Identity {
        job: 1,
        model: 2,
        config: 3,
    }
}

/// sha256 in test-local form: no crate dependency is allowed, and the pin must be a real
/// cryptographic digest rather than a Rust-internal hash that may change between releases.
fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut message = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in message.chunks(64) {
        let mut w = [0u32; 64];
        for (index, word) in chunk.chunks(4).enumerate() {
            w[index] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7)
                ^ w[index - 15].rotate_right(18)
                ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17)
                ^ w[index - 2].rotate_right(19)
                ^ (w[index - 2] >> 10);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let mut t = state;
        for index in 0..64 {
            let s1 = t[4].rotate_right(6) ^ t[4].rotate_right(11) ^ t[4].rotate_right(25);
            let ch = (t[4] & t[5]) ^ (!t[4] & t[6]);
            let temp1 = t[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[index])
                .wrapping_add(w[index]);
            let s0 = t[0].rotate_right(2) ^ t[0].rotate_right(13) ^ t[0].rotate_right(22);
            let maj = (t[0] & t[1]) ^ (t[0] & t[2]) ^ (t[1] & t[2]);
            let temp2 = s0.wrapping_add(maj);
            t[7] = t[6];
            t[6] = t[5];
            t[5] = t[4];
            t[4] = t[3].wrapping_add(temp1);
            t[3] = t[2];
            t[2] = t[1];
            t[1] = t[0];
            t[0] = temp1.wrapping_add(temp2);
        }
        for index in 0..8 {
            state[index] = state[index].wrapping_add(t[index]);
        }
    }
    state.iter().map(|word| format!("{word:08x}")).collect()
}

#[test]
fn sha256_helper_matches_known_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

/// (task id, body id, frozen sha256 of the exact body bytes)
const FROZEN: [(&str, &str, &str); 7] = [
    (
        "spelling",
        "SOL-S1",
        "9be58f7874a044753180fc3fb167814911cfc24accc1c6b450fe5c3afda16d10",
    ),
    (
        "full",
        "BASE-V1-FULL",
        "c8b2bb047ceca3c1e679127743d17571386d720af2200236320741e1dce3cf3c",
    ),
    (
        "rewrite",
        "BASE-V1-REWRITE",
        "163402d0eb9cae5f319ceaea1ae59158b232f39e274fb8d490df98745e194e59",
    ),
    (
        "dictation",
        "BASE-V1-DICTATION",
        "9cceedac0e95f47200aa77e51c97b1891ca42b67158280b4f769b831571b4848",
    ),
    (
        "notes_prose",
        "SOL-N1A",
        "01945e6a6d9d0b2a71c46fc9a36acadbd02dd9ce0d88fa94cb707b9b5b21962d",
    ),
    (
        "notes_existing",
        "SOL-N1B",
        "505311db5a7fff0462c3fd968c45961845aba42c34e01ff3243c2434d8a1b123",
    ),
    (
        "professional",
        "SOL-P1",
        "76911c0844e36bba35dee7a651ab4d85ea0dac67d4b89cfc7f6ee8ff9942a95c",
    ),
];

#[test]
fn stable_ids_resolve_in_the_frozen_order() {
    let ids: Vec<&str> = Task::ALL.iter().map(|task| task.id()).collect();
    assert_eq!(
        ids,
        vec![
            "spelling",
            "full",
            "rewrite",
            "dictation",
            "notes_prose",
            "notes_existing",
            "professional"
        ]
    );
    for id in ids {
        assert_eq!(Task::from_id(id).map(Task::id), Ok(id));
    }
    let names: Vec<&str> = Task::ALL.iter().map(|task| task.name()).collect();
    assert_eq!(
        names,
        vec![
            "Spelling Only",
            "Full Correction",
            "Rewrite & Polish",
            "Dictation Cleanup",
            "Notes from prose",
            "Edit existing notes",
            "Professional Tone"
        ]
    );
}

#[test]
fn unknown_ids_are_typed_errors_without_panicking() {
    for unknown in [
        "",
        "DICTATION",
        "notes",
        "notes_existing ",
        " professional",
        "spell",
        "FULL",
        "\u{feff}full",
    ] {
        assert_eq!(
            Task::from_id(unknown),
            Err(TaskError::UnknownTask),
            "{unknown:?}"
        );
    }
    assert!(format!("{}", TaskError::UnknownTask).contains("unknown"));
}

#[test]
fn every_body_is_non_empty_and_byte_frozen() {
    for (task_id, body_id, expected) in FROZEN {
        let task = Task::from_id(task_id).unwrap();
        assert_eq!(task.body_id(), body_id, "{task_id}");
        let body = task.body();
        assert!(!body.trim().is_empty(), "{task_id}");
        assert!(
            !body.ends_with('\n'),
            "{task_id} body carries no trailing newline"
        );
        assert!(
            !body.starts_with(' '),
            "{task_id} body starts at the first word"
        );
        assert_eq!(sha256_hex(body.as_bytes()), expected, "{task_id} body hash");
        assert_eq!(
            task.wrapper_id(),
            if task == Task::NotesProse {
                stet_v2_core::correction::NOTES_WRAPPER_ID
            } else {
                WRAPPER_ID
            },
            "{task_id} wrapper"
        );
    }
}

#[test]
fn the_four_existing_bodies_are_unchanged() {
    // FullCorrection removes the trailing unchanged-text escape hatch; the other three match git HEAD.
    assert_eq!(
        sha256_hex(Task::FullCorrection.body().as_bytes()),
        "c8b2bb047ceca3c1e679127743d17571386d720af2200236320741e1dce3cf3c"
    );
    assert_eq!(
        sha256_hex(Task::Rewrite.body().as_bytes()),
        "163402d0eb9cae5f319ceaea1ae59158b232f39e274fb8d490df98745e194e59"
    );
    assert_eq!(
        sha256_hex(Task::Dictation.body().as_bytes()),
        "9cceedac0e95f47200aa77e51c97b1891ca42b67158280b4f769b831571b4848"
    );
    assert_eq!(
        sha256_hex(Task::ExistingNotes.body().as_bytes()),
        "505311db5a7fff0462c3fd968c45961845aba42c34e01ff3243c2434d8a1b123"
    );
}

#[test]
fn spelling_and_dictation_are_distinct_documented_bodies() {
    // Revised frozen mapping (Lead 2026-10-17): "spelling" carries SOL-S1 from the
    // authority document, while "dictation" keeps the pre-existing V1 dictation body.
    let spelling = Task::from_id("spelling").unwrap();
    let dictation = Task::from_id("dictation").unwrap();
    assert_eq!(spelling.body_id(), "SOL-S1");
    assert_eq!(dictation.body_id(), "BASE-V1-DICTATION");
    assert_ne!(spelling.body(), dictation.body());
    assert_eq!(
        sha256_hex(dictation.body().as_bytes()),
        "9cceedac0e95f47200aa77e51c97b1891ca42b67158280b4f769b831571b4848"
    );
}

#[test]
fn documented_new_bodies_match_the_authority_text_exactly() {
    // docs/contracts/PROMPT-ENGINEERING-REVIEW.md, SOL-S1 (line 27), SOL-P1 (line 43) and
    // SOL-N1A (line 47).
    const SOL_S1: &str = "Fix spelling and obvious typing errors only. Keep every other word, punctuation mark, line break, and formatting mark in place. Do not change grammar, word choice, tone, or sentence structure. If a word could be intentional, leave it. Return the text unchanged when nothing needs fixing.";
    const SOL_P1: &str = "Make this suitable for workplace communication: clear, courteous, direct, and natural. Fix errors and awkward wording. Change casual or abrasive phrasing only as needed for that tone. Keep the message, facts, uncertainty, urgency, requests, commitments, boundaries, and disagreements. Avoid stiff language. Add no greeting, sign-off, apology, or promise.";
    const SOL_N1A: &str = "Turn this prose into clear Markdown notes. Group related points; use headings and bullets where helpful. Keep every fact, qualification, action, owner, deadline, and technical detail. Keep the source language. Do not invent tasks, conclusions, or missing details.";
    assert_eq!(Task::from_id("spelling").unwrap().body(), SOL_S1);
    assert_eq!(Task::from_id("professional").unwrap().body(), SOL_P1);
    assert_eq!(Task::from_id("notes_prose").unwrap().body(), SOL_N1A);
}

#[test]
fn every_route_composes_through_the_one_message_and_protection_path() {
    let source = "teh note about src/main.rs and version 1.2.3";
    let document = full_correction(source, &[]).unwrap();
    for task in Task::ALL {
        let request = task_messages(&document, task);
        assert!(request.system.starts_with(task.body()), "{:?}", task.id());
        assert!(
            request
                .system
                .contains("Keep protected markers exactly as supplied.")
        );
        assert!(request.system.contains(
            "The user content is bounded by STET_CONTENT_0_BEGIN and STET_CONTENT_0_END."
        ));
        assert!(request.user.starts_with("STET_CONTENT_0_BEGIN\n"));
        assert!(request.user.ends_with("\nSTET_CONTENT_0_END"));
        assert!(
            !request.user.contains(task.body()),
            "{:?} body leaked into user role",
            task.id()
        );
        assert!(
            !request.user.contains("src/main.rs"),
            "{:?} protected atom reached the model",
            task.id()
        );
        let mut job = CorrectionJob::with_task(id(), full_correction(source, &[]).unwrap(), task);
        let reply = document.masked().replace("teh note", "the note");
        job.complete(id(), &reply, "stop", false).unwrap();
        assert_eq!(
            job.take_replacement(id()).unwrap(),
            source.replace("teh note", "the note"),
            "{:?}",
            task.id()
        );
    }
}
#[test]
fn notes_prose_can_generate_structure_while_corrections_keep_their_layout_contract() {
    let source = "Meeting notes. The budget is due Friday. Amr owns the vendor call. Priya reviews the draft.";
    let draft = "## Meeting notes\n\n- The budget is due Friday.\n- Amr owns the vendor call.\n- Priya reviews the draft.";
    let document = full_correction(source, &[]).unwrap();
    assert_eq!(
        document.reconstruct(draft),
        Err(ProtectionError::LayoutMismatch)
    );
    assert_eq!(document.original(), source);
    assert_eq!(document.reconstruct(document.masked()).unwrap(), source);
    // Only the explicitly selected Notes route admits structural generation.
    let mut job = CorrectionJob::with_task(
        id(),
        full_correction(source, &[]).unwrap(),
        Task::NotesProse,
    );
    assert!(
        !job.messages()
            .system
            .contains("Keep the original line breaks and formatting.")
    );
    assert_eq!(job.complete(id(), draft, "stop", false), Ok(()));
    assert_eq!(job.take_replacement(id()), Ok(draft.to_owned()));
    assert_eq!(job.original(), source);
    // In-place notes editing stays admitted, so the route is usable without restructure.
    let in_place = "Meeting notes. The budget is due on Friday. Amr owns the vendor call. Priya reviews the draft.";
    assert_eq!(document.reconstruct(in_place), Ok(in_place.to_owned()));
}

#[test]
fn notes_generation_preserves_exact_atoms_and_all_complete_single_attempt_gates() {
    let original = "Amr owns [[Order|the order]] at https://example.test/a. The code is `a_b`.";
    let make = || {
        CorrectionJob::with_task(
            id(),
            full_correction(original, &["Amr".into()]).unwrap(),
            Task::NotesProse,
        )
    };
    let document = full_correction(original, &["Amr".into()]).unwrap();
    let notes = format!("## Orders\n\n- {}\n", document.masked());
    let mut valid = make();
    valid.complete(id(), &notes, "stop", false).unwrap();
    let expected = format!("## Orders\n\n- {original}\n");
    assert_eq!(valid.corrected(), Some(expected.as_str()));
    let edited = expected.replace("## Orders", "# Orders and references");
    valid.edit_proof(id(), &edited).unwrap();
    assert_eq!(valid.corrected(), Some(edited.as_str()));
    valid.restore_original_proof(id()).unwrap();
    assert_eq!(valid.corrected(), Some(original));
    valid.complete(id(), &notes, "stop", false).unwrap();
    assert_eq!(valid.take_replacement(id()).unwrap(), expected);
    assert_eq!(
        valid.take_replacement(id()),
        Err(CorrectionError::AlreadyAttempted)
    );
    let markers: Vec<_> = document.protected().map(|(marker, _)| marker).collect();
    for broken in [
        notes.replace(markers[0], ""),
        notes.replace(markers[0], &format!("{0}{0}", markers[0])),
        notes.replace(markers[0], markers[1]),
        format!("{notes}__STET_0_999__"),
    ] {
        let mut invalid = make();
        assert!(invalid.complete(id(), &broken, "stop", false).is_err());
        assert_eq!(invalid.corrected(), None);
        assert_eq!(
            invalid.take_replacement(id()),
            Err(CorrectionError::NotComplete)
        );
    }
    for finish in ["length", "content_filter"] {
        let mut incomplete = make();
        assert_eq!(
            incomplete.complete(id(), &notes, finish, false),
            Err(CorrectionError::IncompleteOutput)
        );
        assert_eq!(incomplete.corrected(), None);
    }
    let mut cancelled = make();
    cancelled.cancel();
    assert_eq!(
        cancelled.complete(id(), &notes, "stop", false),
        Err(CorrectionError::Cancelled)
    );
    let mut stale = make();
    assert_eq!(
        stale.complete(Identity { job: 99, ..id() }, &notes, "stop", false),
        Err(CorrectionError::StaleResult)
    );
    let mut changed_atom = make();
    changed_atom.complete(id(), &notes, "stop", false).unwrap();
    assert!(
        changed_atom
            .edit_proof(id(), &expected.replace("Amr", "Another person"))
            .is_err()
    );
    assert_eq!(changed_atom.corrected(), None);
}

#[test]
fn full_correction_body_has_no_unchanged_escape_hatch() {
    assert!(
        !Task::FullCorrection
            .body()
            .to_ascii_lowercase()
            .contains("return it unchanged")
    );
}
