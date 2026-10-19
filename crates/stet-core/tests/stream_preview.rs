use stet_v2_core::protection::full_correction;

#[test]
fn every_split_marker_is_hidden_then_restored_without_admitting_a_document() {
    let original = "Amr received [[Order|the order]] at https://example.test/a 🎯.";
    let document = full_correction(original, &["Amr".into()]).unwrap();
    let preview = document.stream_preview();
    for (marker, atom) in document.protected() {
        for split in 1..marker.len() {
            assert_eq!(
                preview.render(&format!("prefix {}", &marker[..split])),
                "prefix "
            );
        }
        assert_eq!(
            preview.render(&format!("prefix {marker}!")),
            format!("prefix {atom}!")
        );
    }
    assert_eq!(preview.render(document.masked()), original);
    // A display preview does not relax missing-marker admission.
    assert!(document.reconstruct("Amr received the order.").is_err());
}

#[test]
fn unicode_plain_text_and_source_marker_lookalikes_survive_presentation() {
    let original = "literal __STET_0_0__ and café مرحبا 🎯";
    let document = full_correction(original, &[]).unwrap();
    let preview = document.stream_preview();
    assert_eq!(preview.render(document.masked()), original);
    assert_eq!(preview.render("مرحبا café 🎯"), "مرحبا café 🎯");
}
