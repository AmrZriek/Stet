#![cfg(windows)]

//! Real helper snapshot/publication/restore, including structured formats.
#[test]
#[ignore = "mutates clipboard; requires STET_GATE_CLIPBOARD=1 and the built clipboard helper"]
fn live_text_dib_and_hdrop_roundtrip_exact_bytes() {
    for kind in ["text", "dib", "hdrop"] {
        stet_v2_native::test_support::clipboard_roundtrip(kind).unwrap();
    }
}
