#[path = "../src/proof.rs"]
mod proof;

use proof::{Fixture, Proof};

#[test]
fn editing_then_restoring_separate_changes_preserves_order_and_ids() {
    let mut proof = Proof::new(Fixture::small());
    let ids = proof
        .changes()
        .iter()
        .map(|change| change.id)
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![1, 2]);

    proof.edit(2, "éclair 🧑🏽‍💻").unwrap();
    proof.restore(1).unwrap();
    assert_eq!(proof.copy_all(), "I recieved a note. مرحبا éclair 🧑🏽‍💻!");
    assert_eq!(
        proof
            .changes()
            .iter()
            .map(|change| change.id)
            .collect::<Vec<_>>(),
        ids
    );
    assert_eq!(proof.copy_change(2).unwrap(), "éclair 🧑🏽‍💻");

    proof.edit(1, "received").unwrap();
    assert_eq!(proof.copy_all(), "I received a note. مرحبا éclair 🧑🏽‍💻!");
    proof.restore(2).unwrap();
    assert_eq!(proof.copy_all(), "I received a note. مرحبا café!");
}

#[test]
fn copy_payload_is_exact_and_never_uses_system_clipboard() {
    let mut proof = Proof::new(Fixture::small());
    assert_eq!(proof.copy_all(), "I received a note. مرحبا café!");
    assert_eq!(proof.copy_change(1).unwrap(), "received");
    assert_eq!(proof.copy_change(2).unwrap(), "café");
    assert!(proof.copy_change(99).is_none());
    proof.restore(2).unwrap();
    assert_eq!(proof.copy_change(2).unwrap(), "café");
}

#[test]
fn large_fixture_is_exactly_one_hundred_thousand_unicode_scalars() {
    let proof = Proof::new(Fixture::large());
    assert_eq!(proof.original().chars().count(), 100_000);
    assert_eq!(proof.copy_all().chars().count(), 100_000);
    assert!(proof.copy_all().contains("مرحبا"));
    assert!(proof.copy_all().contains("🧑🏽‍💻"));
}

#[test]
fn editing_empty_replacement_and_restoring_does_not_move_other_changes() {
    let mut proof = Proof::new(Fixture::small());
    proof.edit(1, "").unwrap();
    assert_eq!(proof.copy_all(), "I  a note. مرحبا café!");
    proof.restore(1).unwrap();
    assert_eq!(proof.copy_all(), "I recieved a note. مرحبا café!");
    assert_eq!(proof.copy_change(2).unwrap(), "café");
}

#[test]
fn review_inline_text_is_exact_with_unicode() {
    let proof = Proof::new(Fixture::small());
    let (text, _) = proof.render_review();
    // Original keeps the decomposed "cafe" + U+0301; the replacement is precomposed U+00E9.
    assert_eq!(
        text,
        "I recieved → received a note. مرحبا cafe\u{301} → caf\u{e9}!"
    );

    let mut edited = Proof::new(Fixture::small());
    edited.edit(1, "receIVED 🧑🏽‍💻").unwrap();
    let (text, _) = edited.render_review();
    assert_eq!(
        text,
        "I recieved → receIVED 🧑🏽‍💻 a note. مرحبا cafe\u{301} → caf\u{e9}!"
    );

    let (text, spans) = edited.render_review();
    assert!(text.is_char_boundary(spans[0].1) && text.is_char_boundary(spans[0].2));
    assert!(text.is_char_boundary(spans[2].1) && text.is_char_boundary(spans[2].2));
}

#[test]
fn review_spans_slice_to_originals_and_replacements() {
    let mut proof = Proof::new(Fixture::small());
    proof.edit(1, "").unwrap();
    let (text, spans) = proof.render_review();
    assert_eq!(spans.len(), 4);

    assert_eq!(
        (spans[0].0, &text[spans[0].1..spans[0].2], spans[0].3),
        (1, "recieved", true)
    );
    assert_eq!(
        (spans[1].0, text[spans[1].1..spans[1].2].len(), spans[1].3),
        (1, 0, false)
    );
    assert_eq!(
        (spans[2].0, &text[spans[2].1..spans[2].2], spans[2].3),
        (2, "cafe\u{301}", true)
    );
    assert_eq!(
        (spans[3].0, &text[spans[3].1..spans[3].2], spans[3].3),
        (2, "caf\u{e9}", false)
    );

    // The old span is always the original text, so it permits restoring the change.
    for (id, start, end, _) in spans.iter().filter(|span| span.3) {
        assert_eq!(&text[*start..*end], proof.original_change(*id).unwrap());
    }
}

#[test]
fn review_ids_stay_stable_across_edits_restores_and_empty_replacement() {
    let mut proof = Proof::new(Fixture::small());
    let ids =
        |spans: &Vec<(usize, usize, usize, bool)>| spans.iter().map(|s| s.0).collect::<Vec<_>>();

    assert_eq!(ids(&proof.render_review().1), vec![1, 1, 2, 2]);
    proof.edit(1, "received").unwrap();
    proof.edit(2, "tea").unwrap();
    assert_eq!(ids(&proof.render_review().1), vec![1, 1, 2, 2]);
    proof.restore(1).unwrap();
    assert_eq!(ids(&proof.render_review().1), vec![1, 2, 2]);
    assert_eq!(
        &proof.render_review().0[proof.render_review().1[0].1..proof.render_review().1[0].2],
        "recieved"
    );
    proof.edit(1, "").unwrap();
    assert_eq!(ids(&proof.render_review().1), vec![1, 1, 2, 2]);
    assert_eq!(proof.render_review().1[1].1, proof.render_review().1[1].2);
    assert_eq!(proof.changes()[0].id, 1);
}

#[test]
fn review_render_leaves_corrected_copy_payload_unchanged() {
    let mut proof = Proof::new(Fixture::small());
    let before = proof.copy_all();
    let (review, _) = proof.render_review();
    assert_ne!(review, before);
    assert_eq!(proof.copy_all(), before);
    assert_eq!(before, "I received a note. مرحبا café!");

    proof.restore(1).unwrap();
    let (review, _) = proof.render_review();
    assert!(!review.contains("→ received"));
    assert_eq!(proof.copy_all(), "I recieved a note. مرحبا café!");
}
