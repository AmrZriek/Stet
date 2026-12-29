//! Contract tests for the bounded HTTPS acquisition foundation.
//!
//! These tests use the narrow source seam, never the network. They exercise the
//! real `ArtifactSink` publication path, including partial retention and no
//! overwrite.

use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use stet_v2_desktop::acquisition::{
    AcquisitionError, AcquisitionLimits, AcquisitionPolicy, AcquisitionProgress, AcquisitionSource,
    CatalogEntry, MAX_CHUNK_BYTES, PolicyError, SourceError, SourceSender, TransportErrorKind,
    acquire_https, acquire_with_source, acquire_with_source_and_progress,
};
use stet_v2_store::artifacts::ArtifactError;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

const PAYLOAD_LEN: usize = 200_000;
const PAYLOAD_SHA256: &str = "05ece9bde690bf39239aca4213a06d0a5ddb2eb6ec9ce0c2a5593bb1832f5b2a";

#[tokio::test]
async fn progress_is_visible_before_completion_and_cancellation_never_publishes() {
    let root = scratch("progress-cancel");
    let payload = vec![b'A'; PAYLOAD_LEN];
    let entry = catalog_entry(&root, &payload, PAYLOAD_SHA256);
    let progress = AcquisitionProgress::default();
    let monitor = progress.clone();
    let cancel = CancellationToken::new();
    let operation_cancel = cancel.clone();
    let operation = tokio::spawn(async move {
        acquire_with_source_and_progress(
            &entry,
            &limits(),
            fake(
                vec![payload[..1024].to_vec()],
                Arc::new(AtomicBool::new(false)),
                Behavior::WaitCancel,
            ),
            operation_cancel,
            progress,
        )
        .await
    });
    tokio::time::timeout(Duration::from_secs(2), async {
        while monitor.received_bytes() == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("live transfer progress");
    assert_eq!(monitor.received_bytes(), 1024);
    assert!(!operation.is_finished());
    assert!(!root.join("model.bin").exists());
    cancel.cancel();
    let result = operation.await.unwrap();
    assert!(matches!(result, Err(AcquisitionError::Cancelled { .. })));
    assert_eq!(monitor.received_bytes(), 1024);
    assert!(!root.join("model.bin").exists());
}

#[tokio::test]
async fn full_transfer_counter_does_not_substitute_for_hash_verification() {
    for (label, hash, succeeds) in [
        ("progress-valid", PAYLOAD_SHA256, true),
        (
            "progress-bad-hash",
            "0000000000000000000000000000000000000000000000000000000000000000",
            false,
        ),
    ] {
        let root = scratch(label);
        let payload = vec![b'A'; PAYLOAD_LEN];
        let progress = AcquisitionProgress::default();
        let result = acquire_with_source_and_progress(
            &catalog_entry(&root, &payload, hash),
            &limits(),
            fake(
                payload.chunks(MAX_CHUNK_BYTES).map(Vec::from).collect(),
                Arc::new(AtomicBool::new(false)),
                Behavior::Complete,
            ),
            CancellationToken::new(),
            progress.clone(),
        )
        .await;
        assert_eq!(progress.received_bytes(), PAYLOAD_LEN as u64);
        assert_eq!(result.is_ok(), succeeds);
        assert_eq!(root.join("model.bin").exists(), succeeds);
        if !succeeds {
            assert!(matches!(
                result,
                Err(AcquisitionError::Sink(ArtifactError::HashMismatch { .. }))
            ));
        }
    }
}

#[test]
fn policy_rejects_non_https_hosts_ports_credentials_fragments_and_wildcards() {
    let policy = AcquisitionPolicy::new(&["example.com".into()], 2).expect("policy");
    assert!(
        policy
            .validate_source("https://example.com/model.bin")
            .is_ok()
    );
    assert_eq!(
        policy.validate_source("http://example.com/model.bin"),
        Err(PolicyError::SchemeNotHttps)
    );
    assert_eq!(
        policy.validate_source("https://sub.example.com/model.bin"),
        Err(PolicyError::HostNotAllowed)
    );
    assert_eq!(
        policy.validate_source("https://example.com.evil/model.bin"),
        Err(PolicyError::HostNotAllowed)
    );
    assert_eq!(
        policy.validate_source("https://example.com:8443/model.bin"),
        Err(PolicyError::PortNotAllowed)
    );
    assert!(
        policy
            .validate_source("https://example.com:443/model.bin")
            .is_ok()
    );
    assert_eq!(
        policy.validate_source("https://user:pass@example.com/model.bin"),
        Err(PolicyError::UserInfoNotAllowed)
    );
    assert_eq!(
        policy.validate_source("https://example.com/model.bin#fragment"),
        Err(PolicyError::FragmentNotAllowed)
    );
    assert_eq!(
        policy.validate_source("not a url"),
        Err(PolicyError::InvalidUrl)
    );

    assert_eq!(
        AcquisitionPolicy::new(&[], 2).expect_err("empty allowlist"),
        PolicyError::EmptyRedirectAllowlist
    );
    assert_eq!(
        AcquisitionPolicy::new(&["*.example.com".into()], 2).expect_err("wildcard"),
        PolicyError::InvalidRedirectHost
    );

    assert_eq!(
        policy.validate_redirect("https://other.example/model.bin", 1),
        Err(PolicyError::HostNotAllowed)
    );
    assert_eq!(
        policy.validate_redirect("http://example.com/model.bin", 1),
        Err(PolicyError::SchemeNotHttps)
    );
    assert_eq!(
        policy.validate_redirect("https://user:pass@example.com/model.bin", 1),
        Err(PolicyError::UserInfoNotAllowed)
    );
    assert_eq!(
        policy.validate_redirect("https://example.com:8443/model.bin", 1),
        Err(PolicyError::PortNotAllowed)
    );
    assert_eq!(
        policy.validate_redirect("https://example.com/model.bin#fragment", 1),
        Err(PolicyError::FragmentNotAllowed)
    );
    assert_eq!(
        policy.validate_redirect("https://example.com/next", 3),
        Err(PolicyError::TooManyRedirects)
    );
}

#[tokio::test]
async fn invalid_metadata_is_refused_before_the_source_runs() {
    let root = scratch("invalid-metadata");
    let source_flag = Arc::new(AtomicBool::new(false));

    let mut entry = catalog_entry(&root, &[1, 2, 3], PAYLOAD_SHA256);
    entry.source_url = "http://example.com/model.bin".into();
    let error = acquire_with_source(
        &entry,
        &limits(),
        fake(Vec::new(), Arc::clone(&source_flag), Behavior::Complete),
        CancellationToken::new(),
    )
    .await
    .expect_err("HTTP source refused");
    assert_eq!(error_policy(error), PolicyError::SchemeNotHttps);
    assert!(!source_flag.load(Ordering::SeqCst));

    let source_flag = Arc::new(AtomicBool::new(false));
    let mut entry = catalog_entry(&root, &[1, 2, 3], PAYLOAD_SHA256);
    entry.expected_bytes = 0;
    let error = acquire_with_source(
        &entry,
        &limits(),
        fake(Vec::new(), Arc::clone(&source_flag), Behavior::Complete),
        CancellationToken::new(),
    )
    .await
    .expect_err("zero length refused");
    assert_eq!(error_policy(error), PolicyError::InvalidExpectedLength);
    assert!(!source_flag.load(Ordering::SeqCst));

    let source_flag = Arc::new(AtomicBool::new(false));
    let mut entry = catalog_entry(&root, &[1, 2, 3], PAYLOAD_SHA256);
    entry.license_reference.clear();
    let error = acquire_with_source(
        &entry,
        &limits(),
        fake(Vec::new(), Arc::clone(&source_flag), Behavior::Complete),
        CancellationToken::new(),
    )
    .await
    .expect_err("missing license refused");
    assert_eq!(error_policy(error), PolicyError::MissingLicense);
    assert!(!source_flag.load(Ordering::SeqCst));

    let source_flag = Arc::new(AtomicBool::new(false));
    let mut entry = catalog_entry(&root, &[1, 2, 3], PAYLOAD_SHA256);
    entry.provenance_references.clear();
    let error = acquire_with_source(
        &entry,
        &limits(),
        fake(Vec::new(), Arc::clone(&source_flag), Behavior::Complete),
        CancellationToken::new(),
    )
    .await
    .expect_err("missing provenance refused");
    assert_eq!(error_policy(error), PolicyError::MissingProvenance);
    assert!(!source_flag.load(Ordering::SeqCst));
}

#[tokio::test]
async fn successful_composition_writes_exact_bytes_and_a_trusted_metadata_receipt() {
    let root = scratch("success");
    let source_flag = Arc::new(AtomicBool::new(false));
    let payload = vec![b'A'; PAYLOAD_LEN];
    let entry = catalog_entry(&root, &payload, PAYLOAD_SHA256);
    let receipt = acquire_with_source(
        &entry,
        &limits(),
        fake(
            payload.chunks(MAX_CHUNK_BYTES).map(Vec::from).collect(),
            Arc::clone(&source_flag),
            Behavior::Complete,
        ),
        CancellationToken::new(),
    )
    .await
    .expect("composition succeeds");

    assert!(source_flag.load(Ordering::SeqCst));
    assert_eq!(receipt.artifact.bytes, PAYLOAD_LEN as u64);
    assert_eq!(receipt.artifact.sha256, PAYLOAD_SHA256);
    assert_eq!(receipt.source_origin, "https://example.com");
    assert_eq!(receipt.license_reference, "LicenseRef-Test");
    assert_eq!(receipt.provenance_references, vec!["catalog:test"]);
    assert_eq!(
        fs::read(&receipt.artifact.path).expect("published bytes"),
        payload
    );
    assert_eq!(receipt.artifact.path, root.join("model.bin"));
}

#[tokio::test]
async fn too_long_too_short_and_hash_mismatch_keep_a_partial_and_never_publish() {
    let root = scratch("length-and-hash");
    let payload = vec![b'A'; PAYLOAD_LEN];

    let mut short_expectation = catalog_entry(&root, &payload, PAYLOAD_SHA256);
    short_expectation.expected_bytes = (PAYLOAD_LEN - 1) as u64;
    let error = acquire_with_source(
        &short_expectation,
        &limits(),
        fake(
            payload.chunks(MAX_CHUNK_BYTES).map(Vec::from).collect(),
            Arc::new(AtomicBool::new(false)),
            Behavior::Complete,
        ),
        CancellationToken::new(),
    )
    .await
    .expect_err("too long for expectation refused");
    match error {
        AcquisitionError::Sink(ArtifactError::LengthMismatch {
            expected,
            actual,
            partial,
            ..
        }) => {
            assert_eq!(expected, (PAYLOAD_LEN - 1) as u64);
            assert!(actual > expected);
            assert!(partial.exists());
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(!root.join("model.bin").exists());

    let root = scratch("too-short");
    let mut long_expectation = catalog_entry(&root, &payload, PAYLOAD_SHA256);
    long_expectation.expected_bytes = (PAYLOAD_LEN + 1) as u64;
    let error = acquire_with_source(
        &long_expectation,
        &limits(),
        fake(
            payload.chunks(MAX_CHUNK_BYTES).map(Vec::from).collect(),
            Arc::new(AtomicBool::new(false)),
            Behavior::Complete,
        ),
        CancellationToken::new(),
    )
    .await
    .expect_err("too short for expectation refused");
    match error {
        AcquisitionError::Sink(ArtifactError::LengthMismatch {
            expected,
            actual,
            partial,
            ..
        }) => {
            assert_eq!(expected, (PAYLOAD_LEN + 1) as u64);
            assert_eq!(actual, PAYLOAD_LEN as u64);
            assert!(partial.exists());
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(!root.join("model.bin").exists());

    let root = scratch("hash-mismatch");
    let mut wrong_hash = catalog_entry(&root, &payload, PAYLOAD_SHA256);
    wrong_hash.expected_sha256 = "0".repeat(64);
    let error = acquire_with_source(
        &wrong_hash,
        &limits(),
        fake(
            payload.chunks(MAX_CHUNK_BYTES).map(Vec::from).collect(),
            Arc::new(AtomicBool::new(false)),
            Behavior::Complete,
        ),
        CancellationToken::new(),
    )
    .await
    .expect_err("wrong digest refused");
    match error {
        AcquisitionError::Sink(ArtifactError::HashMismatch { partial, .. }) => {
            assert!(partial.exists());
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(!root.join("model.bin").exists());
}

#[tokio::test]
async fn a_completed_producer_cannot_hide_an_already_rejected_sink_as_cancellation() {
    struct FinishAfterRejection;
    impl AcquisitionSource for FinishAfterRejection {
        fn stream(
            self: Box<Self>,
            _: CancellationToken,
            sender: SourceSender,
        ) -> Pin<Box<dyn Future<Output = Result<(), SourceError>> + Send>> {
            Box::pin(async move {
                // Backpressure guarantees the sink has closed before this source
                // reports success; no sleeps or scheduler timing assumptions.
                for _ in 0..8 {
                    if sender.send_data(vec![b'A'; MAX_CHUNK_BYTES]).await.is_err() {
                        return Ok(());
                    }
                }
                Err(SourceError::TestFailure)
            })
        }
    }
    let root = scratch("sink-rejection-before-complete");
    let mut entry = catalog_entry(&root, b"A", PAYLOAD_SHA256);
    entry.expected_bytes = 1;
    let error = acquire_with_source(
        &entry,
        &limits(),
        Box::new(FinishAfterRejection),
        CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(
            error,
            AcquisitionError::Sink(ArtifactError::LengthMismatch { .. })
        ),
        "{error:?}"
    );
    assert!(!root.join("model.bin").exists());
}

#[tokio::test]
async fn timeout_keeps_partial_and_never_publishes() {
    let root = scratch("timeout");
    let payload = vec![b'A'; PAYLOAD_LEN];
    let started = Arc::new(AtomicBool::new(false));
    let started_at = Instant::now();
    let error = acquire_with_source(
        &catalog_entry(&root, &payload, PAYLOAD_SHA256),
        &AcquisitionLimits {
            connect_timeout: Duration::from_millis(50),
            total_timeout: Duration::from_millis(150),
            max_redirects: 1,
        },
        fake(
            vec![payload[..1024].to_vec()],
            Arc::clone(&started),
            Behavior::Hang,
        ),
        CancellationToken::new(),
    )
    .await
    .expect_err("timeout refused");
    assert!(started.load(Ordering::SeqCst));
    assert!(started_at.elapsed() < Duration::from_secs(5));
    match error {
        AcquisitionError::Transport {
            kind: TransportErrorKind::Timeout,
            partial: Some(partial),
        } => assert!(partial.exists()),
        other => panic!("unexpected timeout error: {other:?}"),
    }
    assert!(!root.join("model.bin").exists());
}

#[tokio::test]
async fn cancellation_keeps_partial_and_never_publishes() {
    let root = scratch("cancel");
    let payload = vec![b'A'; PAYLOAD_LEN];
    let error = acquire_with_source(
        &catalog_entry(&root, &payload, PAYLOAD_SHA256),
        &limits(),
        fake(
            vec![payload[..1024].to_vec()],
            Arc::new(AtomicBool::new(false)),
            Behavior::CancelAfterFirst,
        ),
        CancellationToken::new(),
    )
    .await
    .expect_err("cancellation refused");
    match error {
        AcquisitionError::Cancelled {
            partial: Some(partial),
        } => assert!(partial.exists()),
        other => panic!("unexpected cancellation error: {other:?}"),
    }
    assert!(!root.join("model.bin").exists());
}

#[tokio::test]
async fn an_existing_final_name_is_never_overwritten() {
    let root = scratch("no-overwrite");
    let payload = vec![b'A'; PAYLOAD_LEN];
    let final_path = root.join("model.bin");
    fs::write(&final_path, b"original-bytes").expect("existing final");
    let error = acquire_with_source(
        &catalog_entry(&root, &payload, PAYLOAD_SHA256),
        &limits(),
        fake(
            payload.chunks(MAX_CHUNK_BYTES).map(Vec::from).collect(),
            Arc::new(AtomicBool::new(false)),
            Behavior::Complete,
        ),
        CancellationToken::new(),
    )
    .await
    .expect_err("existing final refused");
    match error {
        AcquisitionError::Sink(ArtifactError::AlreadyExists { path, partial }) => {
            assert_eq!(path, final_path);
            assert!(partial.exists());
        }
        other => panic!("unexpected no-overwrite error: {other:?}"),
    }
    assert_eq!(
        fs::read(&final_path).expect("existing final remains"),
        b"original-bytes"
    );
}

#[tokio::test]
async fn an_invalid_sink_directory_does_not_start_the_source() {
    let root = scratch("invalid-sink");
    let started = Arc::new(AtomicBool::new(false));
    let mut entry = catalog_entry(&root, &[1, 2, 3], PAYLOAD_SHA256);
    entry.sink_directory = root.join("missing").join("nested");
    let error = acquire_with_source(
        &entry,
        &limits(),
        fake(Vec::new(), Arc::clone(&started), Behavior::Complete),
        CancellationToken::new(),
    )
    .await
    .expect_err("missing sink directory refused");
    assert!(!started.load(Ordering::SeqCst));
    assert!(matches!(error, AcquisitionError::Sink(_)));
}

#[tokio::test]
async fn debug_output_redacts_signed_queries_and_credentials() {
    let root = scratch("redaction");
    let payload = vec![b'A'; PAYLOAD_LEN];
    let mut entry = catalog_entry(&root, &payload, PAYLOAD_SHA256);
    entry.source_url = "https://user:pass@example.com/download?token=secret#fragment".into();
    let debug = format!("{entry:?}");
    assert!(!debug.contains("token=secret"));
    assert!(!debug.contains("user:pass"));
    assert!(!debug.contains("fragment"));
    assert!(debug.contains("https://example.com"));

    let receipt = acquire_with_source(
        &entry,
        &limits(),
        fake(
            payload.chunks(MAX_CHUNK_BYTES).map(Vec::from).collect(),
            Arc::new(AtomicBool::new(false)),
            Behavior::Complete,
        ),
        CancellationToken::new(),
    )
    .await
    .expect_err("credentials in source are refused before source");
    assert_eq!(error_policy(receipt), PolicyError::UserInfoNotAllowed);
}

#[tokio::test]
async fn invalid_limits_are_refused_before_the_source_runs() {
    let root = scratch("limits");
    let started = Arc::new(AtomicBool::new(false));
    let error = acquire_with_source(
        &catalog_entry(&root, &[1, 2, 3], PAYLOAD_SHA256),
        &AcquisitionLimits {
            connect_timeout: Duration::ZERO,
            total_timeout: Duration::from_secs(1),
            max_redirects: 1,
        },
        fake(Vec::new(), Arc::clone(&started), Behavior::Complete),
        CancellationToken::new(),
    )
    .await
    .expect_err("zero connect timeout refused");
    assert_eq!(error_policy(error), PolicyError::InvalidLimits);
    assert!(!started.load(Ordering::SeqCst));
}

#[tokio::test]
async fn source_error_after_data_never_publishes() {
    let root = scratch("source-error");
    let payload = vec![b'A'; PAYLOAD_LEN];
    let error = acquire_with_source(
        &catalog_entry(&root, &payload, PAYLOAD_SHA256),
        &limits(),
        fake(
            payload.chunks(MAX_CHUNK_BYTES).map(Vec::from).collect(),
            Arc::new(AtomicBool::new(false)),
            Behavior::FailAfterData,
        ),
        CancellationToken::new(),
    )
    .await
    .expect_err("failed source refused");
    match error {
        AcquisitionError::Transport {
            kind: TransportErrorKind::Body,
            partial: Some(partial),
        } => assert!(partial.exists()),
        other => panic!("unexpected source failure: {other:?}"),
    }
    assert!(!root.join("model.bin").exists());
}

#[tokio::test]
async fn oversized_source_chunks_are_refused_without_publishing() {
    let root = scratch("oversized-chunk");
    let payload = vec![b'A'; PAYLOAD_LEN];
    let error = acquire_with_source(
        &catalog_entry(&root, &payload, PAYLOAD_SHA256),
        &limits(),
        fake(
            vec![Vec::new(), vec![0_u8; MAX_CHUNK_BYTES + 1]],
            Arc::new(AtomicBool::new(false)),
            Behavior::Complete,
        ),
        CancellationToken::new(),
    )
    .await
    .expect_err("oversized seam chunk refused");
    match error {
        AcquisitionError::Transport {
            kind: TransportErrorKind::Source,
            partial: Some(partial),
        } => assert!(partial.exists()),
        other => panic!("unexpected chunk failure: {other:?}"),
    }
    assert!(!root.join("model.bin").exists());
}

#[tokio::test]
async fn aborting_the_acquisition_cancels_work_and_never_publishes() {
    let root = scratch("abort");
    let payload = vec![b'A'; PAYLOAD_LEN];
    let entry = catalog_entry(&root, &payload, PAYLOAD_SHA256);
    let owner_cancel = CancellationToken::new();
    let task_cancel = owner_cancel.clone();
    let handle = tokio::spawn(async move {
        acquire_with_source(
            &entry,
            &limits(),
            fake(
                vec![payload[..1024].to_vec()],
                Arc::new(AtomicBool::new(false)),
                Behavior::Hang,
            ),
            task_cancel,
        )
        .await
    });
    let partial = wait_for_partial(&root, 1024, Duration::from_secs(2))
        .await
        .expect("partial was created and written");
    let before = fs::read(&partial).expect("partial bytes before abort");
    handle.abort();
    let _ = handle.await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    let after = fs::read(&partial).unwrap_or_default();
    assert_eq!(before, after, "partial must stop changing after abort");
    assert!(
        !owner_cancel.is_cancelled(),
        "aborting acquisition must not cancel the caller's shared token"
    );
    assert!(!root.join("model.bin").exists());
}

#[tokio::test]
async fn panicking_source_never_publishes() {
    let root = scratch("source-panic");
    let payload = vec![b'A'; PAYLOAD_LEN];
    let error = acquire_with_source(
        &catalog_entry(&root, &payload, PAYLOAD_SHA256),
        &limits(),
        fake(
            payload.chunks(MAX_CHUNK_BYTES).map(Vec::from).collect(),
            Arc::new(AtomicBool::new(false)),
            Behavior::Panic,
        ),
        CancellationToken::new(),
    )
    .await
    .expect_err("panicking source refused");
    assert!(matches!(error, AcquisitionError::Infrastructure));
    assert!(!root.join("model.bin").exists());
}

#[tokio::test]
async fn a_retained_sender_does_not_hang_after_source_error() {
    let root = scratch("retained-error");
    let payload = vec![b'A'; PAYLOAD_LEN];
    let (release_rx, done_tx, retained) = retained_channels();
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        acquire_with_source(
            &catalog_entry(&root, &payload, PAYLOAD_SHA256),
            &limits(),
            retained_fake(
                payload.chunks(MAX_CHUNK_BYTES).map(Vec::from).collect(),
                Arc::new(AtomicBool::new(false)),
                Behavior::FailAfterData,
                release_rx,
                done_tx,
            ),
            CancellationToken::new(),
        ),
    )
    .await;
    // Release the retained sender even if the assertion below is about to fail,
    // so a lifecycle regression cannot leak a task into the test runtime.
    finish_retained(retained).await;
    let error = result
        .expect("retained sender must not block the sink after source error")
        .expect_err("source error refused");
    match error {
        AcquisitionError::Transport {
            kind: TransportErrorKind::Body,
            partial: Some(partial),
        } => assert!(partial.exists()),
        other => panic!("unexpected source failure: {other:?}"),
    }
    assert!(!root.join("model.bin").exists());
}

#[tokio::test]
async fn a_retained_sender_does_not_hang_after_source_panic() {
    let root = scratch("retained-panic");
    let payload = vec![b'A'; PAYLOAD_LEN];
    let (release_rx, done_tx, retained) = retained_channels();
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        acquire_with_source(
            &catalog_entry(&root, &payload, PAYLOAD_SHA256),
            &limits(),
            retained_fake(
                payload.chunks(MAX_CHUNK_BYTES).map(Vec::from).collect(),
                Arc::new(AtomicBool::new(false)),
                Behavior::Panic,
                release_rx,
                done_tx,
            ),
            CancellationToken::new(),
        ),
    )
    .await;
    finish_retained(retained).await;
    let error = result
        .expect("retained sender must not block the sink after source panic")
        .expect_err("panic refused");
    assert!(matches!(error, AcquisitionError::Infrastructure));
    assert!(!root.join("model.bin").exists());
}

#[tokio::test]
async fn a_retained_sender_does_not_hang_after_total_timeout() {
    let root = scratch("retained-timeout");
    let payload = vec![b'A'; PAYLOAD_LEN];
    let (release_rx, done_tx, retained) = retained_channels();
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        acquire_with_source(
            &catalog_entry(&root, &payload, PAYLOAD_SHA256),
            &AcquisitionLimits {
                connect_timeout: Duration::from_millis(50),
                total_timeout: Duration::from_millis(150),
                max_redirects: 1,
            },
            retained_fake(
                vec![payload[..1024].to_vec()],
                Arc::new(AtomicBool::new(false)),
                Behavior::Hang,
                release_rx,
                done_tx,
            ),
            CancellationToken::new(),
        ),
    )
    .await;
    finish_retained(retained).await;
    let error = result
        .expect("retained sender must not block the sink after timeout")
        .expect_err("timeout refused");
    match error {
        AcquisitionError::Transport {
            kind: TransportErrorKind::Timeout,
            partial: Some(partial),
        } => assert!(partial.exists()),
        other => panic!("unexpected timeout error: {other:?}"),
    }
    assert!(!root.join("model.bin").exists());
}

#[tokio::test]
async fn a_retained_sender_does_not_hang_after_cancellation() {
    let root = scratch("retained-cancel");
    let payload = vec![b'A'; PAYLOAD_LEN];
    let (release_rx, done_tx, retained) = retained_channels();
    let cancel = CancellationToken::new();
    let cancel_task = cancel.clone();
    let canceller = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(50)).await;
        cancel_task.cancel();
    });
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        acquire_with_source(
            &catalog_entry(&root, &payload, PAYLOAD_SHA256),
            &limits(),
            retained_fake(
                vec![payload[..1024].to_vec()],
                Arc::new(AtomicBool::new(false)),
                Behavior::WaitCancel,
                release_rx,
                done_tx,
            ),
            cancel,
        ),
    )
    .await;
    let _ = canceller.await;
    finish_retained(retained).await;
    let error = result
        .expect("retained sender must not block the sink after cancellation")
        .expect_err("cancellation refused");
    assert!(matches!(error, AcquisitionError::Cancelled { .. }));
    assert!(!root.join("model.bin").exists());
}

#[tokio::test]
async fn a_retained_sender_does_not_prevent_abort() {
    let root = scratch("retained-abort");
    let payload = vec![b'A'; PAYLOAD_LEN];
    let (release_rx, done_tx, retained) = retained_channels();
    let entry = catalog_entry(&root, &payload, PAYLOAD_SHA256);
    let owner = CancellationToken::new();
    let task_cancel = owner.clone();
    let handle = tokio::spawn(async move {
        acquire_with_source(
            &entry,
            &limits(),
            retained_fake(
                vec![payload[..1024].to_vec()],
                Arc::new(AtomicBool::new(false)),
                Behavior::Hang,
                release_rx,
                done_tx,
            ),
            task_cancel,
        )
        .await
    });
    let partial = wait_for_partial(&root, 1024, Duration::from_secs(2))
        .await
        .expect("partial was created and written");
    let before = fs::read(&partial).expect("partial bytes before abort");
    handle.abort();
    let _ = handle.await;
    let after = fs::read(&partial).unwrap_or_default();
    finish_retained(retained).await;
    assert_eq!(before, after, "partial must stop changing after abort");
    assert!(!owner.is_cancelled(), "abort must not cancel caller token");
    assert!(!root.join("model.bin").exists());
}

#[tokio::test]
async fn a_retained_sender_still_allows_legitimate_success_after_publication() {
    let root = scratch("retained-success");
    let payload = vec![b'A'; PAYLOAD_LEN];
    let (release_rx, done_tx, retained) = retained_channels();
    let receipt = tokio::time::timeout(
        Duration::from_secs(2),
        acquire_with_source(
            &catalog_entry(&root, &payload, PAYLOAD_SHA256),
            &limits(),
            retained_fake(
                payload.chunks(MAX_CHUNK_BYTES).map(Vec::from).collect(),
                Arc::new(AtomicBool::new(false)),
                Behavior::Complete,
                release_rx,
                done_tx,
            ),
            CancellationToken::new(),
        ),
    )
    .await
    .expect("retained sender must not prevent successful completion")
    .expect("successful acquisition");
    finish_retained(retained).await;
    assert_eq!(receipt.artifact.bytes, PAYLOAD_LEN as u64);
    assert_eq!(
        fs::read(&receipt.artifact.path).expect("published bytes"),
        payload
    );
}

#[tokio::test]
async fn receipt_debug_redacts_license_and_provenance_url_secrets() {
    let root = scratch("receipt-refs");
    let payload = vec![b'A'; PAYLOAD_LEN];
    let mut entry = catalog_entry(&root, &payload, PAYLOAD_SHA256);
    entry.license_reference = "https://user:pass@example.com/license?token=license-secret".into();
    entry.provenance_references =
        vec!["https://example.com/provenance?token=provenance-secret".into()];
    let receipt = acquire_with_source(
        &entry,
        &limits(),
        fake(
            payload.chunks(MAX_CHUNK_BYTES).map(Vec::from).collect(),
            Arc::new(AtomicBool::new(false)),
            Behavior::Complete,
        ),
        CancellationToken::new(),
    )
    .await
    .expect("composition succeeds");
    assert_eq!(receipt.license_reference, entry.license_reference);
    assert_eq!(receipt.provenance_references, entry.provenance_references);
    let debug = format!("{receipt:?}");
    assert!(!debug.contains("license-secret"));
    assert!(!debug.contains("provenance-secret"));
    assert!(!debug.contains("user:pass"));
    assert!(debug.contains("https://example.com"));
}

#[derive(Clone)]
enum Behavior {
    Complete,
    Hang,
    CancelAfterFirst,
    FailAfterData,
    Panic,
    WaitCancel,
}

struct FakeSource {
    chunks: Vec<Vec<u8>>,
    started: Arc<AtomicBool>,
    behavior: Behavior,
    retention: Option<Retention>,
}

struct Retention {
    release: oneshot::Receiver<()>,
    done: oneshot::Sender<()>,
}

impl AcquisitionSource for FakeSource {
    fn stream(
        self: Box<Self>,
        cancel: CancellationToken,
        sender: SourceSender,
    ) -> Pin<Box<dyn Future<Output = Result<(), SourceError>> + Send>> {
        Box::pin(async move {
            self.started.store(true, Ordering::SeqCst);
            for (index, chunk) in self.chunks.into_iter().enumerate() {
                if cancel.is_cancelled() {
                    return Err(SourceError::Cancelled);
                }
                sender.send_data(chunk).await?;
                if matches!(self.behavior, Behavior::CancelAfterFirst) && index == 0 {
                    cancel.cancel();
                    return Err(SourceError::Cancelled);
                }
            }
            if let Some(retention) = self.retention {
                tokio::spawn(async move {
                    let _held = sender;
                    if retention.release.await.is_ok() {
                        let _ = retention.done.send(());
                    }
                });
            }
            if matches!(self.behavior, Behavior::Hang) {
                tokio::select! {
                    _ = cancel.cancelled() => return Err(SourceError::Cancelled),
                    _ = tokio::time::sleep(Duration::from_secs(10)) => return Err(SourceError::Timeout),
                }
            }
            if matches!(self.behavior, Behavior::WaitCancel) {
                tokio::select! {
                    _ = cancel.cancelled() => return Err(SourceError::Cancelled),
                    _ = tokio::time::sleep(Duration::from_secs(10)) => return Err(SourceError::Timeout),
                }
            }
            if matches!(self.behavior, Behavior::FailAfterData) {
                return Err(SourceError::Body);
            }
            if matches!(self.behavior, Behavior::Panic) {
                panic!("fake source panic after data");
            }
            Ok(())
        })
    }
}

fn fake(
    chunks: Vec<Vec<u8>>,
    started: Arc<AtomicBool>,
    behavior: Behavior,
) -> Box<dyn AcquisitionSource> {
    Box::new(FakeSource {
        chunks,
        started,
        behavior,
        retention: None,
    })
}

fn retained_fake(
    chunks: Vec<Vec<u8>>,
    started: Arc<AtomicBool>,
    behavior: Behavior,
    release: oneshot::Receiver<()>,
    done: oneshot::Sender<()>,
) -> Box<dyn AcquisitionSource> {
    Box::new(FakeSource {
        chunks,
        started,
        behavior,
        retention: Some(Retention { release, done }),
    })
}

struct RetainedHandle {
    release: oneshot::Sender<()>,
    done: oneshot::Receiver<()>,
}

fn retained_channels() -> (oneshot::Receiver<()>, oneshot::Sender<()>, RetainedHandle) {
    let (release, release_rx) = oneshot::channel();
    let (done_tx, done) = oneshot::channel();
    (release_rx, done_tx, RetainedHandle { release, done })
}

async fn finish_retained(handle: RetainedHandle) {
    let _ = handle.release.send(());
    let _ = tokio::time::timeout(Duration::from_secs(2), handle.done)
        .await
        .expect("retained sender was released after assertion");
}

fn catalog_entry(root: &Path, payload: &[u8], sha256: &str) -> CatalogEntry {
    CatalogEntry {
        source_url: "https://example.com/model.bin".into(),
        redirect_hosts: vec!["example.com".into()],
        expected_bytes: payload.len() as u64,
        expected_sha256: sha256.into(),
        sink_directory: root.to_path_buf(),
        file_name: "model.bin".into(),
        license_reference: "LicenseRef-Test".into(),
        provenance_references: vec!["catalog:test".into()],
    }
}

fn limits() -> AcquisitionLimits {
    AcquisitionLimits {
        connect_timeout: Duration::from_secs(1),
        total_timeout: Duration::from_secs(10),
        max_redirects: 2,
    }
}

fn error_policy(error: AcquisitionError) -> PolicyError {
    match error {
        AcquisitionError::Policy(policy) => policy,
        other => panic!("unexpected non-policy error: {other:?}"),
    }
}

fn scratch(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let path = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("acquisition-contract")
        .join(format!("{label}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&path).expect("scratch directory");
    path
}

#[tokio::test]
#[ignore = "real HTTPS smoke; run explicitly"]
async fn real_https_pinned_alloc_license_smoke() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("repository root")
        .join(".runtime/remaining-2026-10-18/license-acquisition-smoke")
        .join(format!("run-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&root).expect("smoke sink directory");
    let entry = CatalogEntry {
        source_url: "https://raw.githubusercontent.com/dropbox/rust-alloc-no-stdlib/ae42d22078b98549e987d2f03d12df7b984fde47/LICENSE".into(),
        redirect_hosts: vec!["raw.githubusercontent.com".into()],
        expected_bytes: 1483,
        expected_sha256:
            "c0c56f26d9c051cac4d200c34c84e7ae9aaa853e01a982a1df08b09931e518ae".into(),
        sink_directory: root.clone(),
        file_name: "LICENSE-alloc-no-stdlib".into(),
        license_reference: "BSD-3-Clause".into(),
        provenance_references: vec![
            "dropbox/rust-alloc-no-stdlib@ae42d22078b98549e987d2f03d12df7b984fde47".into(),
            "license-upstream-01/supplement-manifest.json".into(),
        ],
    };
    let receipt = acquire_https(
        &entry,
        &AcquisitionLimits {
            connect_timeout: Duration::from_secs(15),
            total_timeout: Duration::from_secs(60),
            max_redirects: 3,
        },
        CancellationToken::new(),
    )
    .await
    .expect("real pinned HTTPS acquisition succeeds");
    assert_eq!(receipt.artifact.bytes, 1483);
    assert_eq!(
        receipt.artifact.sha256,
        "c0c56f26d9c051cac4d200c34c84e7ae9aaa853e01a982a1df08b09931e518ae"
    );
    let bytes = fs::read(&receipt.artifact.path).expect("downloaded license bytes");
    assert_eq!(bytes.len(), 1483);
    assert!(String::from_utf8_lossy(&bytes).contains("Copyright (c) 2016 Dropbox"));
}

async fn wait_for_partial(root: &Path, min_len: u64, timeout: Duration) -> Option<PathBuf> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(entries) = fs::read_dir(root) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if name.to_string_lossy().contains(".stet-partial-") {
                    let path = entry.path();
                    if fs::metadata(&path)
                        .map(|metadata| metadata.len() >= min_len)
                        .unwrap_or(false)
                    {
                        return Some(path);
                    }
                }
            }
        }
        if Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
