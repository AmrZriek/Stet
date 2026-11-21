//! Trusted static artifact catalog for the explicit backend/model download flow.
//!
//! This module is catalog trust, not transport: it contains reviewed immutable metadata
//! selected by exact artifact ID. A frontend may select an ID, but it cannot supply a URL,
//! byte count, SHA-256, redirect host or license reference. Unknown IDs return a typed
//! error; there is no fallback to another artifact.
//!
//! Nothing here performs network I/O, writes files or changes a profile. Conversion to the
//! existing [`CatalogEntry`](crate::acquisition::CatalogEntry) requires an explicitly
//! provided managed sink directory and copies the reviewed metadata unchanged. Actual
//! acquisition, extraction, compatibility and launch readiness stay outside this catalog:
//! a downloaded artifact is not Ready.
//!
//! Ling 3.0 Tiny is the first-run recommendation; LFM3 1.7B (for lower VRAM) and Qwen3.8 2B/4B remain selectable.
//! This is a product default, not a general quality ranking. Imported paths stay untouched.
//! Backend CPU, CUDA 12 backend and the separate CUDA 12 runtime archive are distinct
//! IDs with an explicit dependency; CUDA never silently falls back to CPU.
//!
//! License labels are metadata, not a legal conclusion. Reference URLs are source evidence;
//! they do not prove that every distribution obligation is met.

use std::fmt;
use std::path::{Component, Path};

use crate::acquisition::{AcquisitionPolicy, CatalogEntry, DEFAULT_MAX_REDIRECTS, PolicyError};

/// The two reviewed artifact classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtifactKind {
    Model,
    Backend,
}

/// Product recommendation, independent of model ownership and saved selections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelRole {
    Recommended,
    Challenger,
}

/// Backend distribution role. CPU and CUDA are explicit choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendKind {
    Cpu,
    Cuda12Backend,
    Cuda12Runtime,
}

/// One reviewed model artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelArtifact {
    pub id: &'static str,
    pub role: ModelRole,
    pub repository: &'static str,
    pub base_model: &'static str,
    /// Exact model repository commit; never `main`.
    pub revision: &'static str,
    pub file_name: &'static str,
    pub source_url: &'static str,
    pub expected_bytes: u64,
    pub expected_sha256: &'static str,
    pub redirect_hosts: &'static [&'static str],
    /// Metadata label, not legal advice or approval.
    pub license_label: &'static str,
    /// Source reference distinct from the label.
    pub license_reference: &'static str,
    pub provenance_references: &'static [&'static str],
}

impl ModelArtifact {
    pub const fn kind(&self) -> ArtifactKind {
        ArtifactKind::Model
    }

    /// Convert the reviewed model metadata to the existing acquisition catalog type.
    /// Only the managed sink directory is caller-supplied.
    pub fn acquisition_entry(&self, sink_directory: &Path) -> Result<CatalogEntry, CatalogError> {
        acquisition_entry(self.metadata(), sink_directory)
    }

    fn metadata(&self) -> StaticMetadata {
        StaticMetadata {
            source_url: self.source_url,
            redirect_hosts: self.redirect_hosts,
            expected_bytes: self.expected_bytes,
            expected_sha256: self.expected_sha256,
            file_name: self.file_name,
            license_reference: self.license_reference,
            provenance_references: self.provenance_references,
        }
    }
}

/// One reviewed backend distribution artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackendArtifact {
    pub id: &'static str,
    pub backend: BackendKind,
    pub repository: &'static str,
    /// Exact release tag (for example `b11669`).
    pub source_revision: &'static str,
    /// Only the published commit prefix, never treated as a full commit hash.
    pub source_commit_prefix: &'static str,
    pub build_label: &'static str,
    pub file_name: &'static str,
    pub source_url: &'static str,
    pub expected_bytes: u64,
    pub expected_sha256: &'static str,
    pub redirect_hosts: &'static [&'static str],
    pub license_label: &'static str,
    pub license_reference: &'static str,
    pub provenance_references: &'static [&'static str],
    /// Exact catalog IDs that must be acquired with this artifact.
    pub requires: &'static [&'static str],
}

impl BackendArtifact {
    pub const fn kind(&self) -> ArtifactKind {
        ArtifactKind::Backend
    }

    pub fn acquisition_entry(&self, sink_directory: &Path) -> Result<CatalogEntry, CatalogError> {
        acquisition_entry(self.metadata(), sink_directory)
    }

    fn metadata(&self) -> StaticMetadata {
        StaticMetadata {
            source_url: self.source_url,
            redirect_hosts: self.redirect_hosts,
            expected_bytes: self.expected_bytes,
            expected_sha256: self.expected_sha256,
            file_name: self.file_name,
            license_reference: self.license_reference,
            provenance_references: self.provenance_references,
        }
    }
}

pub const LING_MODEL_ID: &str = "ling-challenger";
pub const QWEN2B_MODEL_ID: &str = "qwen2b-family";
pub const LFM3_MODEL_ID: &str = "lfm3-1.7b";

/// Vendor sampling starting points, not correction-quality qualifications.
/// Explicit opt-in only: selecting/downloading a model never overwrites sampling.
/// The ID must be an active `MODELS` entry; a retired or unpublished ID never
/// receives a preset.
pub fn sampling_preset(id: &str) -> Result<(f64, u64, f64, f64), CatalogError> {
    let active = model(id)?;
    match active.id {
        QWEN2B_MODEL_ID | "qwen4b-family" => Ok((0.6, 20, 0.95, 0.0)),
        LING_MODEL_ID => Ok((1.0, 20, 0.95, 0.0)),
        // Correction-specific development setting; vendor sampling is measured separately.
        LFM3_MODEL_ID => Ok((0.0, 1, 1.0, 0.0)),
        _ => Err(CatalogError::UnknownArtifact),
    }
}
pub const BACKEND_CPU_ID: &str = "llama-b12359-cpu-x64";
pub const BACKEND_CUDA12_ID: &str = "llama-b12359-cuda-12.4-x64";
pub const BACKEND_CUDART12_ID: &str = "cudart-b12359-cuda-12.4-x64";

const HF_HOSTS: &[&str] = &["huggingface.co", "us.aws.cdn.hf.co"];
const GITHUB_HOSTS: &[&str] = &["github.com", "release-assets.githubusercontent.com"];

const LLAMA_LICENSE: &str = "https://raw.githubusercontent.com/ggml-org/llama.cpp/b12359/LICENSE";
const LLAMA_RELEASE_ASSETS: &str =
    "https://github.com/ggml-org/llama.cpp/releases/expanded_assets/b12359";
const LLAMA_RELEASE_TAG: &str = "https://github.com/ggml-org/llama.cpp/releases/tag/b12359";
const CUDA_12_4_EULA: &str = "https://docs.nvidia.com/cuda/archive/12.4.0/eula/index.html";

/// The first-run recommendation is first; other entries are selectable alternatives.
pub const MODELS: &[ModelArtifact] = &[
    ModelArtifact {
        id: LING_MODEL_ID,
        role: ModelRole::Recommended,
        repository: "bloomer010/Ling-3.0-tiny-GGUF",
        base_model: "inclusionAI/Ling-3.0-tiny",
        revision: "9abc60203407b59a4f22eaeeb09b789717643fb0",
        file_name: "Ling-3.0-tiny-UD-Q4_K_XL.gguf",
        source_url: "https://huggingface.co/bloomer010/Ling-3.0-tiny-GGUF/resolve/9abc60203407b59a4f22eaeeb09b789717643fb0/Ling-3.0-tiny-UD-Q4_K_XL.gguf",
        expected_bytes: 5_340_611_552,
        expected_sha256: "7faee4091379ce1c644e09dd88848a8f0bc3348a216d2ee1c90a5388de6a5b13",
        redirect_hosts: HF_HOSTS,
        license_label: "MIT (model-card label)",
        license_reference: "https://huggingface.co/bloomer010/Ling-3.0-tiny-GGUF/blob/9abc60203407b59a4f22eaeeb09b789717643fb0/README.md",
        provenance_references: &[
            "https://huggingface.co/bloomer010/Ling-3.0-tiny-GGUF/tree/9abc60203407b59a4f22eaeeb09b789717643fb0",
            "https://huggingface.co/inclusionAI/Ling-3.0-tiny",
        ],
    },
    ModelArtifact {
        id: LFM3_MODEL_ID,
        role: ModelRole::Challenger,
        repository: "LiquidAI/LFM3-1.7B-GGUF",
        base_model: "LiquidAI/LFM3-1.7B",
        revision: "cd0c74c575b5c416f3011b5b4c298077f26ca8c2",
        file_name: "LFM3-1.7B-Q8_0.gguf",
        source_url: "https://huggingface.co/LiquidAI/LFM3-1.7B-GGUF/resolve/cd0c74c575b5c416f3011b5b4c298077f26ca8c2/LFM3-1.7B-Q8_0.gguf",
        expected_bytes: 1_846_238_496,
        expected_sha256: "8f6b24182258205e9e01e21f1f24a1f208c1e8115578825d202ce39976af20b6",
        redirect_hosts: HF_HOSTS,
        license_label: "LFM Open License v1.0 (model-card label)",
        license_reference: "https://huggingface.co/LiquidAI/LFM3-1.7B-GGUF/blob/cd0c74c575b5c416f3011b5b4c298077f26ca8c2/LICENSE",
        provenance_references: &[
            "https://huggingface.co/LiquidAI/LFM3-1.7B-GGUF/tree/cd0c74c575b5c416f3011b5b4c298077f26ca8c2",
            "https://huggingface.co/LiquidAI/LFM3-1.7B",
        ],
    },
    ModelArtifact {
        id: QWEN2B_MODEL_ID,
        role: ModelRole::Challenger,
        repository: "empero-ai/Qwen3.8-2B-Distill-GGUF",
        base_model: "empero-ai/Qwen3.8-2B-Distill",
        revision: "f4f73582d0b149595450c719b9a7521a03894f9c",
        file_name: "Qwen3.8-2B-Q8_0.gguf",
        source_url: "https://huggingface.co/empero-ai/Qwen3.8-2B-Distill-GGUF/resolve/f4f73582d0b149595450c719b9a7521a03894f9c/Qwen3.8-2B-Q8_0.gguf",
        expected_bytes: 2_076_674_432,
        expected_sha256: "866773b0d68f09a1db9733555e92daff85b617f9a2e601773dff494c5ca2bbf2",
        redirect_hosts: HF_HOSTS,
        license_label: "Apache-2.0 (model-card label)",
        license_reference: "https://huggingface.co/empero-ai/Qwen3.8-2B-Distill-GGUF/blob/f4f73582d0b149595450c719b9a7521a03894f9c/README.md",
        provenance_references: &[
            "https://huggingface.co/empero-ai/Qwen3.8-2B-Distill-GGUF/tree/f4f73582d0b149595450c719b9a7521a03894f9c",
            "https://huggingface.co/empero-ai/Qwen3.8-2B-Distill",
        ],
    },
    ModelArtifact {
        id: "qwen4b-family",
        role: ModelRole::Challenger,
        repository: "empero-ai/Qwen3.8-4B-Distill-GGUF",
        base_model: "empero-ai/Qwen3.8-4B-Distill",
        revision: "391fc7d103e3942a408def3e4f51c2f85d464417",
        file_name: "Qwen3.8-4B-Q4_K_M.gguf",
        source_url: "https://huggingface.co/empero-ai/Qwen3.8-4B-Distill-GGUF/resolve/391fc7d103e3942a408def3e4f51c2f85d464417/Qwen3.8-4B-Q4_K_M.gguf",
        expected_bytes: 2_783_446_304,
        expected_sha256: "dec96e8cf2e11b613bb46513dec485377f9ca5a351e71712ee0e244f287c6790",
        redirect_hosts: HF_HOSTS,
        license_label: "Apache-2.0 (model-card label)",
        license_reference: "https://huggingface.co/empero-ai/Qwen3.8-4B-Distill-GGUF/blob/391fc7d103e3942a408def3e4f51c2f85d464417/README.md",
        provenance_references: &[
            "https://huggingface.co/empero-ai/Qwen3.8-4B-Distill-GGUF/tree/391fc7d103e3942a408def3e4f51c2f85d464417",
            "https://huggingface.co/empero-ai/Qwen3.8-4B",
        ],
    },
];

/// Reviewed backend registry. CUDA 12 requires its separate runtime archive.
pub const BACKENDS: &[BackendArtifact] = &[
    BackendArtifact {
        id: BACKEND_CPU_ID,
        backend: BackendKind::Cpu,
        repository: "ggml-org/llama.cpp",
        source_revision: "b12359",
        source_commit_prefix: "b1b770d90",
        build_label: "1.0.0-dev12359",
        file_name: "llama-b12359-bin-win-cpu-x64.zip",
        source_url: "https://github.com/ggml-org/llama.cpp/releases/download/b12359/llama-b12359-bin-win-cpu-x64.zip",
        expected_bytes: 25_097_509,
        expected_sha256: "837c1655e87df3b66989f4be33a792a1399c785bf259038dc75c900096683e69",
        redirect_hosts: GITHUB_HOSTS,
        license_label: "MIT (llama.cpp project)",
        license_reference: LLAMA_LICENSE,
        provenance_references: &[LLAMA_RELEASE_ASSETS, LLAMA_RELEASE_TAG],
        requires: &[],
    },
    BackendArtifact {
        id: BACKEND_CUDA12_ID,
        backend: BackendKind::Cuda12Backend,
        repository: "ggml-org/llama.cpp",
        source_revision: "b12359",
        source_commit_prefix: "b1b770d90",
        build_label: "1.0.0-dev12359",
        file_name: "llama-b12359-bin-win-cuda-12.4-x64.zip",
        source_url: "https://github.com/ggml-org/llama.cpp/releases/download/b12359/llama-b12359-bin-win-cuda-12.4-x64.zip",
        expected_bytes: 318_976_332,
        expected_sha256: "e9c0abf442e8339c06728366c1ad2c711332f9939c0c00603fb75d85fd44c914",
        redirect_hosts: GITHUB_HOSTS,
        license_label: "MIT (llama.cpp project)",
        license_reference: LLAMA_LICENSE,
        provenance_references: &[LLAMA_RELEASE_ASSETS, LLAMA_RELEASE_TAG],
        requires: &[BACKEND_CUDART12_ID],
    },
    BackendArtifact {
        id: BACKEND_CUDART12_ID,
        backend: BackendKind::Cuda12Runtime,
        repository: "ggml-org/llama.cpp",
        source_revision: "b12359",
        source_commit_prefix: "b1b770d90",
        build_label: "1.0.0-dev12359",
        file_name: "cudart-llama-bin-win-cuda-12.4-x64.zip",
        source_url: "https://github.com/ggml-org/llama.cpp/releases/download/b12359/cudart-llama-bin-win-cuda-12.4-x64.zip",
        expected_bytes: 391_443_627,
        expected_sha256: "8c79a9b226de4b3cacfd1f83d24f962d0773be79f1e7b75c6af4ded7e32ae1d6",
        redirect_hosts: GITHUB_HOSTS,
        license_label: "NVIDIA CUDA Toolkit 12.4 EULA",
        license_reference: CUDA_12_4_EULA,
        provenance_references: &[LLAMA_RELEASE_ASSETS, LLAMA_RELEASE_TAG],
        requires: &[],
    },
];

/// Exact-ID lookup. No trimming, aliasing or fallback.
pub fn model(id: &str) -> Result<&'static ModelArtifact, CatalogError> {
    MODELS
        .iter()
        .find(|artifact| artifact.id == id)
        .ok_or(CatalogError::UnknownArtifact)
}

/// Exact-ID lookup. No trimming, aliasing or CPU substitution for a CUDA ID.
pub fn backend(id: &str) -> Result<&'static BackendArtifact, CatalogError> {
    BACKENDS
        .iter()
        .find(|artifact| artifact.id == id)
        .ok_or(CatalogError::UnknownArtifact)
}

/// A typed catalog refusal. URL/query values are never echoed in errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogError {
    /// No reviewed artifact has this exact ID.
    UnknownArtifact,
    /// The final file name is not one safe ordinary name.
    InvalidFileName,
    /// The managed sink directory is not absolute.
    InvalidSinkDirectory,
    /// The expected byte count is zero or not representable.
    InvalidExpectedLength,
    /// The expected SHA-256 is not 64 hex characters.
    InvalidExpectedHash,
    /// The license reference is missing.
    MissingLicense,
    /// The provenance list is empty or contains an empty entry.
    MissingProvenance,
    /// The existing acquisition policy refused reviewed metadata.
    Policy(PolicyError),
}

impl fmt::Display for CatalogError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownArtifact => formatter.write_str("unknown artifact id"),
            Self::InvalidFileName => formatter.write_str("catalog file name is unsafe"),
            Self::InvalidSinkDirectory => {
                formatter.write_str("managed sink directory is not absolute")
            }
            Self::InvalidExpectedLength => {
                formatter.write_str("catalog expected byte count is invalid")
            }
            Self::InvalidExpectedHash => formatter.write_str("catalog expected SHA-256 is invalid"),
            Self::MissingLicense => formatter.write_str("catalog license reference is missing"),
            Self::MissingProvenance => {
                formatter.write_str("catalog provenance references are missing")
            }
            Self::Policy(error) => write!(formatter, "acquisition policy refused catalog: {error}"),
        }
    }
}

impl std::error::Error for CatalogError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Policy(error) => Some(error),
            _ => None,
        }
    }
}

impl From<PolicyError> for CatalogError {
    fn from(error: PolicyError) -> Self {
        Self::Policy(error)
    }
}

struct StaticMetadata {
    source_url: &'static str,
    redirect_hosts: &'static [&'static str],
    expected_bytes: u64,
    expected_sha256: &'static str,
    file_name: &'static str,
    license_reference: &'static str,
    provenance_references: &'static [&'static str],
}

fn acquisition_entry(
    metadata: StaticMetadata,
    sink_directory: &Path,
) -> Result<CatalogEntry, CatalogError> {
    if !sink_directory.is_absolute() {
        return Err(CatalogError::InvalidSinkDirectory);
    }
    if !safe_file_name(metadata.file_name) {
        return Err(CatalogError::InvalidFileName);
    }
    if metadata.expected_bytes == 0 || metadata.expected_bytes == u64::MAX {
        return Err(CatalogError::InvalidExpectedLength);
    }
    if metadata.expected_sha256.len() != 64
        || !metadata
            .expected_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(CatalogError::InvalidExpectedHash);
    }
    if metadata.license_reference.trim().is_empty() {
        return Err(CatalogError::MissingLicense);
    }
    if metadata.provenance_references.is_empty()
        || metadata
            .provenance_references
            .iter()
            .any(|reference| reference.trim().is_empty())
    {
        return Err(CatalogError::MissingProvenance);
    }
    let redirect_hosts: Vec<String> = metadata
        .redirect_hosts
        .iter()
        .map(|host| (*host).to_owned())
        .collect();
    let policy = AcquisitionPolicy::new(&redirect_hosts, DEFAULT_MAX_REDIRECTS)?;
    policy.validate_source(metadata.source_url)?;
    Ok(CatalogEntry {
        source_url: metadata.source_url.to_owned(),
        redirect_hosts,
        expected_bytes: metadata.expected_bytes,
        expected_sha256: metadata.expected_sha256.to_owned(),
        sink_directory: sink_directory.to_path_buf(),
        file_name: metadata.file_name.to_owned(),
        license_reference: metadata.license_reference.to_owned(),
        provenance_references: metadata
            .provenance_references
            .iter()
            .map(|reference| (*reference).to_owned())
            .collect(),
    })
}

fn safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.ends_with('.')
        && !name.ends_with(' ')
        && !name
            .chars()
            .any(|character| matches!(character, '/' | '\\' | ':' | '\0'))
        && Path::new(name)
            .components()
            .eq(std::iter::once(Component::Normal(std::ffi::OsStr::new(
                name,
            ))))
}
