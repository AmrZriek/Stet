//! Catalog selection and the actual verified backend extraction path.
#[path = "../../stet-update/tests/support/mod.rs"]
mod support;

use sha2::{Digest, Sha256};
use std::path::Path;
use stet_v2_desktop::acquisition::CatalogEntry;
use stet_v2_desktop::artifact_catalog::{self, BackendKind};
use stet_v2_desktop::downloads::{
    DownloadChoice, DownloadState, download, extract_verified_backend,
};
use tokio_util::sync::CancellationToken;

fn entry(root: &Path, bytes: &[u8]) -> CatalogEntry {
    std::fs::write(root.join("backend.zip"), bytes).unwrap();
    CatalogEntry {
        source_url: "https://example.com/backend.zip".into(),
        redirect_hosts: vec!["example.com".into()],
        expected_bytes: bytes.len() as u64,
        expected_sha256: format!("{:x}", Sha256::digest(bytes)),
        sink_directory: root.into(),
        file_name: "backend.zip".into(),
        license_reference: "https://example.com/license".into(),
        provenance_references: vec!["https://example.com/release".into()],
    }
}

#[test]
fn selection_refuses_unknown_mismatched_and_runtime_only_ids() {
    assert!(
        DownloadChoice::from_id("model", artifact_catalog::STETLM_Q4_MODEL_ID)
            .unwrap()
            .is_model()
    );
    #[cfg(windows)]
    assert!(
        !DownloadChoice::from_id("backend", artifact_catalog::BACKEND_CUDA12_ID)
            .unwrap()
            .is_model()
    );
    #[cfg(target_os = "macos")]
    {
        assert!(
            !DownloadChoice::from_id("backend", artifact_catalog::BACKEND_MACOS_METAL_ID)
                .unwrap()
                .is_model()
        );
        assert!(DownloadChoice::from_id("backend", artifact_catalog::BACKEND_CUDA12_ID).is_err());
        assert!(DownloadChoice::from_id("backend", artifact_catalog::BACKEND_CPU_ID).is_err());
    }
    for (kind, id) in [
        ("model", artifact_catalog::BACKEND_CPU_ID),
        ("backend", artifact_catalog::STETLM_Q4_MODEL_ID),
        ("backend", artifact_catalog::BACKEND_CUDART12_ID),
        ("backend", "unknown"),
        ("url", "https://example.com/file"),
    ] {
        assert!(DownloadChoice::from_id(kind, id).is_err());
    }
    assert_eq!(DownloadState::default().view()["status"], "idle");
}

#[test]
fn first_run_catalog_recommends_stetlm_q4_and_keeps_q8_selectable() {
    let catalog = stet_v2_desktop::downloads::catalog_view();
    let models = catalog["models"].as_array().unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(models[0]["id"], artifact_catalog::STETLM_Q4_MODEL_ID);
    assert_eq!(models[1]["id"], artifact_catalog::STETLM_Q8_MODEL_ID);
    assert_eq!(
        models.iter().filter(|m| m["recommended"] == true).count(),
        1
    );
    for entry in models {
        assert!(
            DownloadChoice::from_id("model", entry["id"].as_str().unwrap())
                .unwrap()
                .is_model()
        );
    }

    let backends = catalog["backends"].as_array().unwrap();
    #[cfg(windows)]
    {
        assert_eq!(backends.len(), 2);
        assert_eq!(backends[0]["id"], artifact_catalog::BACKEND_CUDA12_ID);
        assert_eq!(backends[0]["recommended"], true);
        assert_eq!(backends[1]["id"], artifact_catalog::BACKEND_CPU_ID);
        assert_eq!(backends[1]["recommended"], false);
    }
    #[cfg(target_os = "macos")]
    {
        assert_eq!(backends.len(), 1);
        assert_eq!(backends[0]["id"], artifact_catalog::BACKEND_MACOS_METAL_ID);
        assert_eq!(backends[0]["recommended"], true);
    }
}

#[test]
fn verified_extraction_refuses_changed_bytes_before_creating_output() {
    let root = support::scratch("download-extract");
    let bytes = support::build_archive(&[support::EntrySpec::stored(
        "llama-server.exe",
        b"MZ-fixture",
    )]);
    let mut selected = entry(&root, &bytes);
    selected.expected_sha256 = "0".repeat(64);
    let destination = root.join("refused");
    assert!(
        extract_verified_backend(
            &selected,
            &destination,
            BackendKind::Cpu,
            &CancellationToken::new()
        )
        .is_err()
    );
    assert!(!destination.exists());
    selected.expected_sha256 = format!("{:x}", Sha256::digest(&bytes));
    selected.expected_bytes += 1;
    assert!(
        extract_verified_backend(
            &selected,
            &destination,
            BackendKind::Cpu,
            &CancellationToken::new()
        )
        .is_err()
    );
    assert!(!destination.exists());
    selected.expected_bytes -= 1;
    extract_verified_backend(
        &selected,
        &destination,
        BackendKind::Cpu,
        &CancellationToken::new(),
    )
    .unwrap();
    assert_eq!(
        std::fs::read(destination.join("llama-server.exe")).unwrap(),
        b"MZ-fixture"
    );
    assert!(
        extract_verified_backend(
            &selected,
            &destination,
            BackendKind::Cpu,
            &CancellationToken::new()
        )
        .is_err()
    );
    assert_eq!(
        std::fs::read(destination.join("llama-server.exe")).unwrap(),
        b"MZ-fixture"
    );
}

#[tokio::test]
async fn cancellation_before_download_leaves_profile_and_selection_untouched() {
    let root = support::scratch("download-cancel").join("profile-not-created");
    let cancel = CancellationToken::new();
    cancel.cancel();
    let choice = DownloadChoice::from_id("model", artifact_catalog::STETLM_Q4_MODEL_ID).unwrap();
    assert!(
        download(&root, choice, cancel, |_| panic!("cancelled before work"))
            .await
            .is_err()
    );
    assert!(!root.exists());
}

#[test]
fn cancellation_between_archive_files_retains_only_completed_files() {
    let destination = support::scratch("backend-extract-cancel");
    let bytes = support::build_archive(&[
        support::EntrySpec::stored("first.dll", b"first"),
        support::EntrySpec::stored("second.dll", b"second"),
    ]);
    let result = stet_v2_update::extract::extract_archive_cancelable(
        &bytes,
        &destination,
        &Default::default(),
        &|| std::fs::metadata(destination.join("first.dll")).is_ok_and(|file| file.len() == 5),
    );
    assert!(result.is_err());
    assert_eq!(
        std::fs::read(destination.join("first.dll")).unwrap(),
        b"first"
    );
    assert!(!destination.join("second.dll").exists());
}

#[test]
fn cancellation_during_writing_retains_a_partial_file_without_success() {
    let destination = support::scratch("backend-write-cancel");
    let payload = vec![b'x'; 200_000];
    let bytes = support::build_archive(&[support::EntrySpec::stored("large.dll", &payload)]);
    let result = stet_v2_update::extract::extract_archive_cancelable(
        &bytes,
        &destination,
        &Default::default(),
        &|| std::fs::metadata(destination.join("large.dll")).is_ok_and(|file| file.len() >= 65_536),
    );
    assert!(result.is_err());
    assert_eq!(
        std::fs::read(destination.join("large.dll")).unwrap(),
        payload[..65_536]
    );
}

#[test]
#[ignore = "requires hash-verified large backend archives in STET_BACKEND_ARCHIVES; retains extracted files"]
fn real_cuda_bundle_extracts_through_catalog_limits() {
    let directory = std::env::var_os("STET_BACKEND_ARCHIVES").expect("set STET_BACKEND_ARCHIVES");
    let destination = support::scratch("real-cuda-download");
    for id in [
        artifact_catalog::BACKEND_CUDA12_ID,
        artifact_catalog::BACKEND_CUDART12_ID,
    ] {
        let artifact = artifact_catalog::backend(id).unwrap();
        let entry = artifact.acquisition_entry(Path::new(&directory)).unwrap();
        extract_verified_backend(
            &entry,
            &destination,
            artifact.backend,
            &CancellationToken::new(),
        )
        .unwrap();
    }
    for name in [
        "llama-server.exe",
        "ggml-cuda.dll",
        "cublas64_12.dll",
        "cublasLt64_12.dll",
        "cudart64_12.dll",
    ] {
        assert!(destination.join(name).is_file(), "{name}");
    }
    println!("DESTINATION={}", destination.display());
}

#[tokio::test]
#[ignore = "explicit live HTTPS CPU backend download; retains files; no model load"]
async fn live_cpu_download_composes_catalog_transport_and_extraction() {
    assert_eq!(
        std::env::var("STET_DOWNLOAD_LIVE").ok().as_deref(),
        Some("1")
    );
    let root = support::scratch("live-cpu-download");
    let choice = DownloadChoice::from_id("backend", artifact_catalog::BACKEND_CPU_ID).unwrap();
    let mut events = Vec::new();
    let selected = download(&root, choice, CancellationToken::new(), |event| {
        events.push(event)
    })
    .await
    .unwrap();
    assert!(selected.is_file());
    assert_eq!(std::fs::metadata(&selected).unwrap().len(), 9728);
    assert_eq!(events.last().unwrap().status, "verified");
    assert!(events.iter().any(
        |event| event.status == "downloading" && event.progress.received_bytes() == 25_097_509
    ));
    assert!(events.iter().any(|event| event.status == "extracting"));
    assert_eq!(events.last().unwrap().completed_bytes, 25_097_509);
    println!("SELECTED={}", selected.display());
}
