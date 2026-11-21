//! Contract tests for the trusted static artifact catalog.

use stet_v2_desktop::{acquisition, artifact_catalog};

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use acquisition::{AcquisitionPolicy, DEFAULT_MAX_REDIRECTS};
use artifact_catalog::{
    ArtifactKind, BACKEND_CPU_ID, BACKEND_CUDA12_ID, BACKEND_CUDART12_ID, BACKENDS, BackendKind,
    CatalogError, LFM3_MODEL_ID, LING_MODEL_ID, MODELS, ModelRole, QWEN2B_MODEL_ID, backend, model,
    sampling_preset,
};

fn sink(label: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.runtime/remaining-2026-10-18/artifact-catalog-1017")
        .join(label)
}

fn assert_clean_source(source_url: &str) {
    assert!(!source_url.contains('?'), "{source_url}");
    assert!(!source_url.contains("resolve/main"), "{source_url}");
}

fn assert_converted_model(
    artifact: &artifact_catalog::ModelArtifact,
    converted: &acquisition::CatalogEntry,
    sink_directory: &Path,
) {
    assert_eq!(converted.source_url, artifact.source_url);
    assert_eq!(converted.expected_bytes, artifact.expected_bytes);
    assert_eq!(converted.expected_sha256, artifact.expected_sha256);
    assert_eq!(converted.file_name, artifact.file_name);
    assert_eq!(converted.license_reference, artifact.license_reference);
    assert_eq!(
        converted.provenance_references,
        artifact
            .provenance_references
            .iter()
            .map(|reference| (*reference).to_owned())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        converted.redirect_hosts,
        artifact
            .redirect_hosts
            .iter()
            .map(|host| (*host).to_owned())
            .collect::<Vec<_>>()
    );
    assert_eq!(converted.sink_directory, sink_directory);
    let policy =
        AcquisitionPolicy::new(&converted.redirect_hosts, DEFAULT_MAX_REDIRECTS).expect("policy");
    policy
        .validate_source(&converted.source_url)
        .expect("reviewed model URL passes policy");
    assert!(
        converted
            .source_url
            .contains(&format!("/resolve/{}/", artifact.revision))
    );
    assert_clean_source(&converted.source_url);
}

fn assert_converted_backend(
    artifact: &artifact_catalog::BackendArtifact,
    converted: &acquisition::CatalogEntry,
    sink_directory: &Path,
) {
    assert_eq!(converted.source_url, artifact.source_url);
    assert_eq!(converted.expected_bytes, artifact.expected_bytes);
    assert_eq!(converted.expected_sha256, artifact.expected_sha256);
    assert_eq!(converted.file_name, artifact.file_name);
    assert_eq!(converted.license_reference, artifact.license_reference);
    assert_eq!(
        converted.provenance_references,
        artifact
            .provenance_references
            .iter()
            .map(|reference| (*reference).to_owned())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        converted.redirect_hosts,
        artifact
            .redirect_hosts
            .iter()
            .map(|host| (*host).to_owned())
            .collect::<Vec<_>>()
    );
    assert_eq!(converted.sink_directory, sink_directory);
    let policy =
        AcquisitionPolicy::new(&converted.redirect_hosts, DEFAULT_MAX_REDIRECTS).expect("policy");
    policy
        .validate_source(&converted.source_url)
        .expect("reviewed backend URL passes policy");
    assert!(
        converted
            .source_url
            .contains(&format!("/download/{}/", artifact.source_revision))
    );
    assert_clean_source(&converted.source_url);
}

#[test]
fn every_reviewed_entry_converts_and_passes_the_existing_acquisition_policy() {
    let sink_directory = sink("conversion");
    assert!(!sink_directory.exists());
    for artifact in MODELS {
        let converted = artifact
            .acquisition_entry(&sink_directory)
            .expect("model conversion");
        assert_converted_model(artifact, &converted, &sink_directory);
    }
    for artifact in BACKENDS {
        let converted = artifact
            .acquisition_entry(&sink_directory)
            .expect("backend conversion");
        assert_converted_backend(artifact, &converted, &sink_directory);
    }
    assert!(!sink_directory.exists());
}

#[test]
fn reviewed_provenance_anchors_match_the_retained_receipts() {
    let qwen2b = model(QWEN2B_MODEL_ID).expect("Qwen2B");
    assert_eq!(qwen2b.expected_bytes, 2_076_674_432);
    assert_eq!(
        qwen2b.expected_sha256,
        "866773b0d68f09a1db9733555e92daff85b617f9a2e601773dff494c5ca2bbf2"
    );
    let cpu = backend(BACKEND_CPU_ID).expect("CPU");
    assert_eq!(cpu.expected_bytes, 25_097_509);
    assert_eq!(
        cpu.expected_sha256,
        "837c1655e87df3b66989f4be33a792a1399c785bf259038dc75c900096683e69"
    );
    let runtime = backend(BACKEND_CUDART12_ID).expect("CUDA runtime");
    assert_eq!(runtime.expected_bytes, 391_443_627);
    assert_eq!(
        runtime.expected_sha256,
        "8c79a9b226de4b3cacfd1f83d24f962d0773be79f1e7b75c6af4ded7e32ae1d6"
    );
}

#[test]
fn sampling_presets_exist_only_for_active_catalog_models() {
    for artifact in MODELS {
        assert!(
            sampling_preset(artifact.id).is_ok(),
            "{} must have a preset",
            artifact.id
        );
    }
    for id in ["gemma-provisional", "swift-control", "qwen3b-family", ""] {
        assert_eq!(sampling_preset(id), Err(CatalogError::UnknownArtifact));
    }
    assert_eq!(sampling_preset(QWEN2B_MODEL_ID), Ok((0.6, 20, 0.95, 0.0)));
    assert_eq!(sampling_preset("ling-challenger"), Ok((1.0, 20, 0.95, 0.0)));
    assert_eq!(sampling_preset(LFM3_MODEL_ID), Ok((0.0, 1, 1.0, 0.0)));
}

#[test]
fn unknown_ids_are_typed_and_never_fall_back_to_another_artifact() {
    assert_eq!(model("no-such-model"), Err(CatalogError::UnknownArtifact));
    assert_eq!(
        model("Qwen2B-provisional"),
        Err(CatalogError::UnknownArtifact)
    );
    assert_eq!(
        backend("no-such-backend"),
        Err(CatalogError::UnknownArtifact)
    );
    assert_eq!(
        backend("llama-b12359-cuda-x64"),
        Err(CatalogError::UnknownArtifact)
    );
    assert_eq!(
        backend(BACKEND_CUDA12_ID).expect("CUDA backend").backend,
        BackendKind::Cuda12Backend
    );
    assert_eq!(
        backend(BACKEND_CPU_ID).expect("CPU backend").backend,
        BackendKind::Cpu
    );
}

#[test]
fn ids_are_unique_and_ling_is_the_only_first_run_recommendation() {
    let ids: BTreeSet<&str> = MODELS
        .iter()
        .map(|artifact| artifact.id)
        .chain(BACKENDS.iter().map(|artifact| artifact.id))
        .collect();
    assert_eq!(ids.len(), MODELS.len() + BACKENDS.len());
    assert_eq!(
        MODELS.iter().map(|entry| entry.id).collect::<BTreeSet<_>>(),
        BTreeSet::from([
            LING_MODEL_ID,
            LFM3_MODEL_ID,
            QWEN2B_MODEL_ID,
            "qwen4b-family"
        ])
    );
    for artifact in MODELS {
        assert_eq!(artifact.kind(), ArtifactKind::Model);
        assert_eq!(
            artifact.role,
            if artifact.id == LING_MODEL_ID {
                ModelRole::Recommended
            } else {
                ModelRole::Challenger
            }
        );
    }
    for retired in ["gemma-provisional", "swift-control"] {
        assert_eq!(model(retired), Err(CatalogError::UnknownArtifact));
    }
    for artifact in BACKENDS {
        assert_eq!(artifact.kind(), ArtifactKind::Backend);
    }
}

#[test]
fn backend_dependencies_are_explicit_and_acyclic() {
    let cpu = backend(BACKEND_CPU_ID).expect("CPU");
    let cuda = backend(BACKEND_CUDA12_ID).expect("CUDA");
    let runtime = backend(BACKEND_CUDART12_ID).expect("CUDA runtime");
    assert_eq!(cpu.backend, BackendKind::Cpu);
    assert!(cpu.requires.is_empty());
    assert_eq!(cuda.backend, BackendKind::Cuda12Backend);
    assert_eq!(cuda.requires, &[BACKEND_CUDART12_ID]);
    assert_eq!(runtime.backend, BackendKind::Cuda12Runtime);
    assert!(runtime.requires.is_empty());

    fn has_cycle(
        id: &'static str,
        visiting: &mut Vec<&'static str>,
        done: &mut BTreeSet<&'static str>,
    ) -> bool {
        if visiting.contains(&id) {
            return true;
        }
        if done.contains(id) {
            return false;
        }
        visiting.push(id);
        for dependency in backend(id).expect("dependency target").requires {
            if has_cycle(dependency, visiting, done) {
                return true;
            }
        }
        visiting.pop();
        done.insert(id);
        false
    }

    let mut visiting = Vec::new();
    let mut done = BTreeSet::new();
    for artifact in BACKENDS {
        assert!(!has_cycle(artifact.id, &mut visiting, &mut done));
    }
}

#[test]
fn active_license_references_stay_pinned_and_cuda_terms_distinct() {
    for id in [QWEN2B_MODEL_ID, "qwen4b-family"] {
        let entry = model(id).unwrap();
        assert!(entry.license_label.contains("Apache-2.0"));
        assert!(entry.license_reference.contains(entry.revision));
    }
    let ling = model("ling-challenger").unwrap();
    assert!(ling.license_label.contains("MIT"));
    assert!(ling.license_reference.contains(ling.revision));
    // LFM3's bytes and digest were measured against the downloaded file and the pinned
    // repository tree; the license is the model card's own, not a guessed SPDX label.
    let lfm3 = model(LFM3_MODEL_ID).unwrap();
    assert_eq!(lfm3.expected_bytes, 1_846_238_496);
    assert_eq!(
        lfm3.expected_sha256,
        "8f6b24182258205e9e01e21f1f24a1f208c1e8115578825d202ce39976af20b6"
    );
    assert!(lfm3.license_label.contains("LFM Open License"));
    assert!(lfm3.license_reference.contains(lfm3.revision));
    assert_eq!(lfm3.base_model, "LiquidAI/LFM3-1.7B");
    let runtime = backend(BACKEND_CUDART12_ID).unwrap();
    assert!(
        runtime
            .license_reference
            .contains("docs.nvidia.com/cuda/archive/12.4.0/eula")
    );
    assert_eq!(runtime.license_label, "NVIDIA CUDA Toolkit 12.4 EULA");
}

#[test]
fn conversion_keeps_reviewed_metadata_and_accepts_only_the_sink() {
    let first = sink("first-sink");
    let second = sink("second-sink");
    let qwen2b = model(QWEN2B_MODEL_ID).expect("Qwen2B");
    let a = qwen2b.acquisition_entry(&first).expect("first conversion");
    let b = qwen2b
        .acquisition_entry(&second)
        .expect("second conversion");
    assert_eq!(a.source_url, b.source_url);
    assert_eq!(a.redirect_hosts, b.redirect_hosts);
    assert_eq!(a.expected_bytes, b.expected_bytes);
    assert_eq!(a.expected_sha256, b.expected_sha256);
    assert_eq!(a.file_name, b.file_name);
    assert_eq!(a.license_reference, b.license_reference);
    assert_eq!(a.provenance_references, b.provenance_references);
    assert_eq!(a.sink_directory, first);
    assert_eq!(b.sink_directory, second);

    assert_eq!(
        qwen2b
            .acquisition_entry(Path::new("relative-sink"))
            .unwrap_err(),
        CatalogError::InvalidSinkDirectory
    );
}
