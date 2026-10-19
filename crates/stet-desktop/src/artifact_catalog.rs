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
//! Model roles are deliberately separated. Gemma is the owner-selected provisional
//! fresh-install option only; it is not a quality winner and never overwrites an imported
//! local model. Ling and Qwen are challengers, and Swift is a development control retained
//! with its custom license. Backend CPU, CUDA 12 backend and the separate CUDA 12 runtime
//! archive are distinct IDs with an explicit dependency; a CUDA request is never silently
//! satisfied by the CPU archive.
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

/// Model selection role. Only Gemma is provisional.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelRole {
    /// Owner-selected fresh-install download option; not a measured quality winner.
    ProvisionalFreshInstall,
    /// Development challenger with verified provenance.
    Challenger,
    /// Stronger development control retained with its own license/access terms.
    DevelopmentControl,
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
    /// Exact release tag (for example `b10944`).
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

pub const PROVISIONAL_MODEL_ID: &str = "gemma-provisional";
pub const BACKEND_CPU_ID: &str = "llama-b10944-cpu-x64";
pub const BACKEND_CUDA12_ID: &str = "llama-b10944-cuda-12.4-x64";
pub const BACKEND_CUDART12_ID: &str = "cudart-b10944-cuda-12.4-x64";

const HF_HOSTS: &[&str] = &["huggingface.co", "us.aws.cdn.hf.co"];
const GITHUB_HOSTS: &[&str] = &["github.com", "release-assets.githubusercontent.com"];

const LLAMA_LICENSE: &str = "https://raw.githubusercontent.com/ggml-org/llama.cpp/b10944/LICENSE";
const LLAMA_RELEASE_ASSETS: &str =
    "https://github.com/ggml-org/llama.cpp/releases/expanded_assets/b10944";
const LLAMA_RELEASE_TAG: &str = "https://github.com/ggml-org/llama.cpp/releases/tag/b10944";
const CUDA_12_4_EULA: &str = "https://docs.nvidia.com/cuda/archive/12.4.0/eula/index.html";

/// Reviewed model registry. Gemma is provisional; the others are challengers/controls.
pub const MODELS: &[ModelArtifact] = &[
    ModelArtifact {
        id: PROVISIONAL_MODEL_ID,
        role: ModelRole::ProvisionalFreshInstall,
        repository: "unsloth/gemma-4-E2B-it-GGUF",
        base_model: "google/gemma-4-E2B-it",
        revision: "0314792d7f1f7e229411f620751375812bb9faf2",
        file_name: "gemma-4-E2B-it-UD-Q4_K_XL.gguf",
        source_url: "https://huggingface.co/unsloth/gemma-4-E2B-it-GGUF/resolve/0314792d7f1f7e229411f620751375812bb9faf2/gemma-4-E2B-it-UD-Q4_K_XL.gguf",
        expected_bytes: 3_184_496_736,
        expected_sha256: "b52f438017efaec5debf1c0d8be690571e212a07c312f1102bbce927258cfc32",
        redirect_hosts: HF_HOSTS,
        license_label: "Apache-2.0 (model-card label)",
        license_reference: "https://ai.google.dev/gemma/apache_2",
        provenance_references: &[
            "https://huggingface.co/unsloth/gemma-4-E2B-it-GGUF/tree/0314792d7f1f7e229411f620751375812bb9faf2",
            "https://huggingface.co/unsloth/gemma-4-E2B-it-GGUF/blob/0314792d7f1f7e229411f620751375812bb9faf2/README.md",
            "https://ai.google.dev/gemma/docs/gemma_4_license",
        ],
    },
    ModelArtifact {
        id: "ling-challenger",
        role: ModelRole::Challenger,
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
        id: "qwen4b-family",
        role: ModelRole::Challenger,
        repository: "empero-ai/Qwen3.8-4B-Distill-GGUF",
        base_model: "empero-ai/Qwen3.8-4B",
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
    ModelArtifact {
        id: "swift-control",
        role: ModelRole::DevelopmentControl,
        repository: "ukisai/Swift-Qwen3.8-27B-GGUF",
        base_model: "ukisai/Swift-Qwen3.8-27b",
        revision: "98a6100719e3aafa186041089b71c7b48390dbe1",
        file_name: "Swift-Qwen3.8-27B-Q5_K_M.gguf",
        source_url: "https://huggingface.co/ukisai/Swift-Qwen3.8-27B-GGUF/resolve/98a6100719e3aafa186041089b71c7b48390dbe1/Swift-Qwen3.8-27B-Q5_K_M.gguf",
        expected_bytes: 20_199_745_696,
        expected_sha256: "8803944ed95e724f0d9864aea99c92383277a9d00de1b2ede9744e5e6193cc01",
        redirect_hosts: HF_HOSTS,
        license_label: "Swift Open License 1.0 (custom; model-card label)",
        license_reference: "https://huggingface.co/ukisai/Swift-Qwen3.8-27b#license-and-access",
        provenance_references: &[
            "https://huggingface.co/ukisai/Swift-Qwen3.8-27B-GGUF/tree/98a6100719e3aafa186041089b71c7b48390dbe1",
            "https://huggingface.co/ukisai/Swift-Qwen3.8-27b",
        ],
    },
];

/// Reviewed backend registry. CUDA 12 requires its separate runtime archive.
pub const BACKENDS: &[BackendArtifact] = &[
    BackendArtifact {
        id: BACKEND_CPU_ID,
        backend: BackendKind::Cpu,
        repository: "ggml-org/llama.cpp",
        source_revision: "b10944",
        source_commit_prefix: "b6b003d2c",
        build_label: "0.4.0-dev10944",
        file_name: "llama-b10944-bin-win-cpu-x64.zip",
        source_url: "https://github.com/ggml-org/llama.cpp/releases/download/b10944/llama-b10944-bin-win-cpu-x64.zip",
        expected_bytes: 18_426_343,
        expected_sha256: "5965cb7c66a16526d1d1c3a0e7a6acd942f87415f6dc14b6a9fa528ad67f276a",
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
        source_revision: "b10944",
        source_commit_prefix: "b6b003d2c",
        build_label: "0.4.0-dev10944",
        file_name: "llama-b10944-bin-win-cuda-12.4-x64.zip",
        source_url: "https://github.com/ggml-org/llama.cpp/releases/download/b10944/llama-b10944-bin-win-cuda-12.4-x64.zip",
        expected_bytes: 254_064_751,
        expected_sha256: "e8a2065e8a9349a98caa4068155162b3d2d160e8c9d5f6f2cd92726e6e4b1e95",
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
        source_revision: "b10944",
        source_commit_prefix: "b6b003d2c",
        build_label: "0.4.0-dev10944",
        file_name: "cudart-llama-bin-win-cuda-12.4-x64.zip",
        source_url: "https://github.com/ggml-org/llama.cpp/releases/download/b10944/cudart-llama-bin-win-cuda-12.4-x64.zip",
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
