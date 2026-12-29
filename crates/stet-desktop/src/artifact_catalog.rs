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
//! StetLM 1.7B (`UD-Q4_K_XL`) is the recommended first-run model; `Q8_0` is available
//! as a higher-precision alternative. Both carry the reviewed LFM3 DFlash2 Q8_0
//! drafter as a verified companion download; the engine enables it automatically.
//! Imported local GGUF paths stay untouched.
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
    /// Official llama.cpp macOS arm64 build (Metal + CPU) distributed as a `.tar.gz`.
    MacosMetalArm64,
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
    /// Optional verified companion drafter acquired into the same managed
    /// directory as the model. It never participates in model selection.
    pub draft: Option<&'static ModelArtifact>,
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

pub const STETLM_Q4_MODEL_ID: &str = "stetlm-1.7b-q4";
pub const STETLM_Q8_MODEL_ID: &str = "stetlm-1.7b-q8";

/// Vendor sampling starting points, not correction-quality qualifications.
/// Explicit opt-in only: selecting/downloading a model never overwrites sampling.
/// The ID must be an active `MODELS` entry; a retired or unpublished ID never
/// receives a preset.
pub fn sampling_preset(id: &str) -> Result<(f64, u64, f64, f64), CatalogError> {
    let active = model(id)?;
    match active.id {
        STETLM_Q4_MODEL_ID | STETLM_Q8_MODEL_ID => Ok((0.1, 1, 1.0, 0.0)),
        _ => Err(CatalogError::UnknownArtifact),
    }
}
pub const BACKEND_CPU_ID: &str = "llama-b13368-cpu-x64";
pub const BACKEND_CUDA12_ID: &str = "llama-b13368-cuda-12.4-x64";
pub const BACKEND_CUDART12_ID: &str = "cudart-b13368-cuda-12.4-x64";
pub const BACKEND_MACOS_METAL_ID: &str = "llama-b13368-macos-arm64-metal";

const HF_HOSTS: &[&str] = &["huggingface.co", "us.aws.cdn.hf.co"];
const GITHUB_HOSTS: &[&str] = &["github.com", "release-assets.githubusercontent.com"];

const LLAMA_LICENSE: &str = "https://raw.githubusercontent.com/ggml-org/llama.cpp/b13368/LICENSE";
const LLAMA_RELEASE_ASSETS: &str =
    "https://github.com/ggml-org/llama.cpp/releases/expanded_assets/b13368";
const LLAMA_RELEASE_TAG: &str = "https://github.com/ggml-org/llama.cpp/releases/tag/b13368";
const CUDA_12_4_EULA: &str = "https://docs.nvidia.com/cuda/archive/12.4.0/eula/index.html";

const STETLM_REVISION: &str = "ba76637be529b80e0d1f8cdb8ebf555b8b72b003";
const STETLM_LICENSE_REF: &str = "https://huggingface.co/LiquidAI/LFM3-1.7B/blob/main/LICENSE";

pub const LFM3_DFLASH2_DRAFT_ID: &str = "lfm3-1.7b-dflash2-q8";
const LFM3_DFLASH2_DRAFT_REVISION: &str = "d061c25fbbc1c516a1e0ff077e0195bf860d2277";
const LFM3_DFLASH2_LICENSE_REF: &str = "https://huggingface.co/LiquidAI/LFM3-1.7B-DFlash2-GGUF/blob/d061c25fbbc1c516a1e0ff077e0195bf860d2277/LICENSE";

/// The reviewed LFM3 speculative-decoding companion. It is intentionally
/// outside `MODELS` so it cannot be selected as a standalone correction model.
pub const LFM3_DFLASH2_DRAFT: ModelArtifact = ModelArtifact {
    id: LFM3_DFLASH2_DRAFT_ID,
    role: ModelRole::Challenger,
    repository: "LiquidAI/LFM3-1.7B-DFlash2-GGUF",
    base_model: "LiquidAI/LFM3-1.7B",
    revision: LFM3_DFLASH2_DRAFT_REVISION,
    file_name: stet_v2_engine::LFM3_DFLASH2_DRAFT_FILE_NAME,
    source_url: "https://huggingface.co/LiquidAI/LFM3-1.7B-DFlash2-GGUF/resolve/d061c25fbbc1c516a1e0ff077e0195bf860d2277/LFM3-1.7B-DFlash2-Q8_0.gguf",
    expected_bytes: 368_525_024,
    expected_sha256: "0de5d36399e7d6a81f7c3329a211b6ff2164adb42638ec32d9c4f87947b505c0",
    redirect_hosts: HF_HOSTS,
    license_label: "LFM Open License v1.0",
    license_reference: LFM3_DFLASH2_LICENSE_REF,
    provenance_references: &[
        "https://huggingface.co/LiquidAI/LFM3-1.7B-DFlash2-GGUF/tree/d061c25fbbc1c516a1e0ff077e0195bf860d2277",
        "https://huggingface.co/LiquidAI/LFM3-1.7B-DFlash2",
        "https://huggingface.co/LiquidAI/LFM3-1.7B",
    ],
    draft: None,
};

/// The first-run recommendation (`UD-Q4_K_XL`) is first; `Q8_0` is the higher-precision option.
/// Both currently published LFM3-architecture models download the DFlash2 companion.
pub const MODELS: &[ModelArtifact] = &[
    ModelArtifact {
        id: STETLM_Q4_MODEL_ID,
        role: ModelRole::Recommended,
        repository: "AmrZriek/StetLM-1.7B-GGUF",
        base_model: "LiquidAI/LFM3-1.7B",
        revision: STETLM_REVISION,
        file_name: "StetLM-1.7B-UD-Q4_K_XL.gguf",
        source_url: "https://huggingface.co/AmrZriek/StetLM-1.7B-GGUF/resolve/ba76637be529b80e0d1f8cdb8ebf555b8b72b003/StetLM-1.7B-UD-Q4_K_XL.gguf",
        expected_bytes: 1_349_311_840,
        expected_sha256: "cd2da294baaa801d0f77b08d5cf0b1e12802103517e5155f2ac0dc2c56b0dca5",
        redirect_hosts: HF_HOSTS,
        license_label: "LFM Open License v1.0",
        license_reference: STETLM_LICENSE_REF,
        provenance_references: &[
            "https://huggingface.co/AmrZriek/StetLM-1.7B-GGUF/tree/ba76637be529b80e0d1f8cdb8ebf555b8b72b003",
            "https://huggingface.co/LiquidAI/LFM3-1.7B",
        ],
        draft: Some(&LFM3_DFLASH2_DRAFT),
    },
    ModelArtifact {
        id: STETLM_Q8_MODEL_ID,
        role: ModelRole::Challenger,
        repository: "AmrZriek/StetLM-1.7B-GGUF",
        base_model: "LiquidAI/LFM3-1.7B",
        revision: STETLM_REVISION,
        file_name: "StetLM-1.7B-Q8_0.gguf",
        source_url: "https://huggingface.co/AmrZriek/StetLM-1.7B-GGUF/resolve/ba76637be529b80e0d1f8cdb8ebf555b8b72b003/StetLM-1.7B-Q8_0.gguf",
        expected_bytes: 1_846_243_712,
        expected_sha256: "5fc0ab0cfed885c8db8ad591ace03ad37ab1eef18c3abe8cdd9af659534011a6",
        redirect_hosts: HF_HOSTS,
        license_label: "LFM Open License v1.0",
        license_reference: STETLM_LICENSE_REF,
        provenance_references: &[
            "https://huggingface.co/AmrZriek/StetLM-1.7B-GGUF/tree/ba76637be529b80e0d1f8cdb8ebf555b8b72b003",
            "https://huggingface.co/LiquidAI/LFM3-1.7B",
        ],
        draft: Some(&LFM3_DFLASH2_DRAFT),
    },
];

/// Reviewed backend registry. CUDA 12 requires its separate runtime archive.
pub const BACKENDS: &[BackendArtifact] = &[
    BackendArtifact {
        id: BACKEND_CPU_ID,
        backend: BackendKind::Cpu,
        repository: "ggml-org/llama.cpp",
        source_revision: "b13368",
        source_commit_prefix: "7b923e60a",
        build_label: "1.2.0-dev13368",
        file_name: "llama-b13368-bin-win-cpu-x64.zip",
        source_url: "https://github.com/ggml-org/llama.cpp/releases/download/b13368/llama-b13368-bin-win-cpu-x64.zip",
        expected_bytes: 27_446_602,
        expected_sha256: "6ddc1b22f4d41c191097cb1474e6ccc64d76f006c2b178cb04c61e64cddc103f",
        redirect_hosts: GITHUB_HOSTS,
        license_label: "MIT (llama.cpp project)",
        license_reference: LLAMA_LICENSE,
        provenance_references: &[LLAMA_RELEASE_ASSETS, LLAMA_RELEASE_TAG],
        requires: &[],
    },
    BackendArtifact {
        id: BACKEND_MACOS_METAL_ID,
        backend: BackendKind::MacosMetalArm64,
        repository: "ggml-org/llama.cpp",
        source_revision: "b13368",
        source_commit_prefix: "7b923e60a",
        build_label: "1.2.0-dev13368",
        file_name: "llama-b13368-bin-macos-arm64.tar.gz",
        source_url: "https://github.com/ggml-org/llama.cpp/releases/download/b13368/llama-b13368-bin-macos-arm64.tar.gz",
        expected_bytes: 17_629_551,
        expected_sha256: "615d610946ca893197d29d6fe4fced29db4a65aafc06c6883617902cdf8b066c",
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
        source_revision: "b13368",
        source_commit_prefix: "7b923e60a",
        build_label: "1.2.0-dev13368",
        file_name: "llama-b13368-bin-win-cuda-12.4-x64.zip",
        source_url: "https://github.com/ggml-org/llama.cpp/releases/download/b13368/llama-b13368-bin-win-cuda-12.4-x64.zip",
        expected_bytes: 389_543_210,
        expected_sha256: "3295675782a69300436556f588fc56c3bd09200c6c9a259aca1114c0bcd56654",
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
        source_revision: "b13368",
        source_commit_prefix: "7b923e60a",
        build_label: "1.2.0-dev13368",
        file_name: "cudart-llama-bin-win-cuda-12.4-x64.zip",
        source_url: "https://github.com/ggml-org/llama.cpp/releases/download/b13368/cudart-llama-bin-win-cuda-12.4-x64.zip",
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
