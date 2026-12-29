//! Contract tests for the trusted static artifact catalog.

use stet_v2_desktop::{acquisition, artifact_catalog};

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use acquisition::{AcquisitionPolicy, DEFAULT_MAX_REDIRECTS};
use artifact_catalog::{
    ArtifactKind, BACKEND_CPU_ID, BACKEND_CUDA12_ID, BACKEND_CUDART12_ID, BACKENDS, BackendKind,
    CatalogError, LFM3_DFLASH2_DRAFT, LFM3_DFLASH2_DRAFT_ID, MODELS, ModelRole, STETLM_Q4_MODEL_ID,
    STETLM_Q8_MODEL_ID, backend, model, sampling_preset,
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
        if let Some(draft) = artifact.draft {
            let converted = draft
                .acquisition_entry(&sink_directory)
                .expect("draft conversion");
            assert_converted_model(draft, &converted, &sink_directory);
        }
    }
    let draft = LFM3_DFLASH2_DRAFT
        .acquisition_entry(&sink_directory)
        .expect("draft conversion");
    assert_converted_model(&LFM3_DFLASH2_DRAFT, &draft, &sink_directory);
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
    let q4 = model(STETLM_Q4_MODEL_ID).expect("StetLM Q4");
    assert_eq!(q4.expected_bytes, 1_349_311_840);
    assert_eq!(
        q4.expected_sha256,
        "cd2da294baaa801d0f77b08d5cf0b1e12802103517e5155f2ac0dc2c56b0dca5"
    );
    let q8 = model(STETLM_Q8_MODEL_ID).expect("StetLM Q8");
    assert_eq!(q8.expected_bytes, 1_846_243_712);
    assert_eq!(
        q8.expected_sha256,
        "5fc0ab0cfed885c8db8ad591ace03ad37ab1eef18c3abe8cdd9af659534011a6"
    );
    let cpu = backend(BACKEND_CPU_ID).expect("CPU");
    assert_eq!(cpu.expected_bytes, 27_446_602);
    assert_eq!(
        cpu.expected_sha256,
        "6ddc1b22f4d41c191097cb1474e6ccc64d76f006c2b178cb04c61e64cddc103f"
    );
    let runtime = backend(BACKEND_CUDART12_ID).expect("CUDA runtime");
    assert_eq!(runtime.expected_bytes, 391_443_627);
    assert_eq!(
        runtime.expected_sha256,
        "8c79a9b226de4b3cacfd1f83d24f962d0773be79f1e7b75c6af4ded7e32ae1d6"
    );
    assert_eq!(LFM3_DFLASH2_DRAFT.expected_bytes, 368_525_024);
    assert_eq!(
        LFM3_DFLASH2_DRAFT.expected_sha256,
        "0de5d36399e7d6a81f7c3329a211b6ff2164adb42638ec32d9c4f87947b505c0"
    );
    assert_eq!(
        LFM3_DFLASH2_DRAFT.file_name,
        stet_v2_engine::LFM3_DFLASH2_DRAFT_FILE_NAME
    );
    assert_eq!(
        LFM3_DFLASH2_DRAFT.revision,
        "d061c25fbbc1c516a1e0ff077e0195bf860d2277"
    );
}

#[test]
fn lfm3_models_carry_the_dflash2_companion_but_it_is_not_selectable() {
    assert!(model(LFM3_DFLASH2_DRAFT_ID).is_err());
    assert!(LFM3_DFLASH2_DRAFT.draft.is_none());
    for artifact in MODELS {
        if artifact.base_model == "LiquidAI/LFM3-1.7B" {
            let draft = artifact.draft.expect("LFM3 model must carry DFlash2");
            assert_eq!(draft.id, LFM3_DFLASH2_DRAFT_ID);
            assert_eq!(
                draft.file_name,
                stet_v2_engine::LFM3_DFLASH2_DRAFT_FILE_NAME
            );
        }
    }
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
    for id in [
        "gemma-provisional",
        "swift-control",
        "qwen3b-family",
        "ling-challenger",
        "qwen2b-family",
        "qwen4b-family",
        "lfm3-1.7b",
        "",
    ] {
        assert_eq!(sampling_preset(id), Err(CatalogError::UnknownArtifact));
    }
    assert_eq!(sampling_preset(STETLM_Q4_MODEL_ID), Ok((0.1, 1, 1.0, 0.0)));
    assert_eq!(sampling_preset(STETLM_Q8_MODEL_ID), Ok((0.1, 1, 1.0, 0.0)));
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
        backend("llama-b13368-cuda-x64"),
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
fn ids_are_unique_and_stetlm_q4_is_the_only_first_run_recommendation() {
    let ids: BTreeSet<&str> = MODELS
        .iter()
        .map(|artifact| artifact.id)
        .chain(BACKENDS.iter().map(|artifact| artifact.id))
        .collect();
    assert_eq!(ids.len(), MODELS.len() + BACKENDS.len());
    assert!(!ids.contains(LFM3_DFLASH2_DRAFT_ID));
    assert!(!ids.contains(LFM3_DFLASH2_DRAFT.id));
    assert_eq!(
        MODELS.iter().map(|entry| entry.id).collect::<BTreeSet<_>>(),
        BTreeSet::from([STETLM_Q4_MODEL_ID, STETLM_Q8_MODEL_ID])
    );
    assert!(!ids.contains(LFM3_DFLASH2_DRAFT_ID));
    for artifact in MODELS {
        assert_eq!(artifact.kind(), ArtifactKind::Model);
        assert_eq!(
            artifact.role,
            if artifact.id == STETLM_Q4_MODEL_ID {
                ModelRole::Recommended
            } else {
                ModelRole::Challenger
            }
        );
    }
    for retired in [
        "gemma-provisional",
        "swift-control",
        "ling-challenger",
        "qwen2b-family",
        "qwen4b-family",
        "lfm3-1.7b",
    ] {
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
fn stetlm_models_carry_the_pinned_dflash2_companion_that_is_not_selectable_as_a_model() {
    let draft = &LFM3_DFLASH2_DRAFT;
    assert_eq!(draft.id, LFM3_DFLASH2_DRAFT_ID);
    assert_eq!(LFM3_DFLASH2_DRAFT_ID, "lfm3-1.7b-dflash2-q8");
    assert_eq!(draft.role, ModelRole::Challenger);
    assert_eq!(draft.repository, "LiquidAI/LFM3-1.7B-DFlash2-GGUF");
    assert_eq!(draft.base_model, "LiquidAI/LFM3-1.7B");
    assert_eq!(draft.revision, "d061c25fbbc1c516a1e0ff077e0195bf860d2277");
    assert_eq!(draft.file_name, "LFM3-1.7B-DFlash2-Q8_0.gguf");
    assert_eq!(
        draft.source_url,
        "https://huggingface.co/LiquidAI/LFM3-1.7B-DFlash2-GGUF/resolve/d061c25fbbc1c516a1e0ff077e0195bf860d2277/LFM3-1.7B-DFlash2-Q8_0.gguf"
    );
    assert_eq!(draft.expected_bytes, 368_525_024);
    assert_eq!(
        draft.expected_sha256,
        "0de5d36399e7d6a81f7c3329a211b6ff2164adb42638ec32d9c4f87947b505c0"
    );
    assert_eq!(draft.license_label, "LFM Open License v1.0");
    assert_eq!(
        draft.license_reference,
        "https://huggingface.co/LiquidAI/LFM3-1.7B-DFlash2-GGUF/blob/d061c25fbbc1c516a1e0ff077e0195bf860d2277/LICENSE"
    );
    assert!(draft.draft.is_none());

    assert_eq!(
        model(LFM3_DFLASH2_DRAFT_ID),
        Err(CatalogError::UnknownArtifact),
        "the companion is not a selectable model"
    );
    assert_eq!(
        sampling_preset(LFM3_DFLASH2_DRAFT_ID),
        Err(CatalogError::UnknownArtifact)
    );
    assert!(!MODELS.iter().any(|entry| entry.id == LFM3_DFLASH2_DRAFT_ID));
    assert!(
        !BACKENDS
            .iter()
            .any(|entry| entry.id == LFM3_DFLASH2_DRAFT_ID)
    );

    for id in [STETLM_Q4_MODEL_ID, STETLM_Q8_MODEL_ID] {
        let entry = model(id).unwrap();
        assert_eq!(entry.base_model, "LiquidAI/LFM3-1.7B");
        assert_eq!(
            entry.draft,
            Some(&LFM3_DFLASH2_DRAFT),
            "{id} must download its DFlash2 companion"
        );
    }
}

#[test]
fn active_license_references_stay_pinned_and_cuda_terms_distinct() {
    for id in [STETLM_Q4_MODEL_ID, STETLM_Q8_MODEL_ID] {
        let entry = model(id).unwrap();
        assert!(entry.license_label.contains("LFM Open License"));
        assert!(entry.license_reference.contains("LiquidAI/LFM3-1.7B"));
        assert_eq!(entry.base_model, "LiquidAI/LFM3-1.7B");
        assert_eq!(entry.repository, "AmrZriek/StetLM-1.7B-GGUF");
    }
    assert!(LFM3_DFLASH2_DRAFT.license_reference.contains(
        "LiquidAI/LFM3-1.7B-DFlash2-GGUF/blob/d061c25fbbc1c516a1e0ff077e0195bf860d2277/LICENSE"
    ));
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
    let q4 = model(STETLM_Q4_MODEL_ID).expect("StetLM Q4");
    let a = q4.acquisition_entry(&first).expect("first conversion");
    let b = q4.acquisition_entry(&second).expect("second conversion");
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
        q4.acquisition_entry(Path::new("relative-sink"))
            .unwrap_err(),
        CatalogError::InvalidSinkDirectory
    );
}
