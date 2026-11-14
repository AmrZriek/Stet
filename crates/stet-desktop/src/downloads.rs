//! Explicit catalog downloads. Verified files are selected only by the caller
//! after this operation settles; acquiring a file never grants model readiness.
use crate::acquisition::{self, AcquisitionLimits, AcquisitionProgress, CatalogEntry};
use crate::artifact_catalog::{self, BackendArtifact, BackendKind, ModelArtifact};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use stet_v2_store::{Store, publication::admit_profile_guard_directory};
use stet_v2_update::extract::ExtractionPolicy;
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy)]
enum Artifact {
    Model(&'static ModelArtifact),
    Backend(&'static BackendArtifact),
}

#[derive(Clone, Copy)]
pub struct DownloadChoice(Artifact);

impl DownloadChoice {
    pub fn from_id(kind: &str, id: &str) -> Result<Self, String> {
        match kind {
            "model" => artifact_catalog::model(id).map(|entry| Self(Artifact::Model(entry))),
            "backend" => artifact_catalog::backend(id).and_then(|entry| {
                if entry.backend == BackendKind::Cuda12Runtime {
                    Err(artifact_catalog::CatalogError::UnknownArtifact)
                } else {
                    Ok(Self(Artifact::Backend(entry)))
                }
            }),
            _ => return Err("Choose a backend or a model from the download list.".into()),
        }
        .map_err(|_| "This download is not in Stet's reviewed catalog.".into())
    }

    pub fn is_model(self) -> bool {
        matches!(self.0, Artifact::Model(_))
    }

    fn parts(self, directory: &Path) -> Result<Vec<CatalogEntry>, String> {
        match self.0 {
            Artifact::Model(entry) => Ok(vec![
                entry
                    .acquisition_entry(directory)
                    .map_err(|error| error.to_string())?,
            ]),
            Artifact::Backend(entry) => std::iter::once(entry.id)
                .chain(entry.requires.iter().copied())
                .map(|id| {
                    artifact_catalog::backend(id)
                        .and_then(|entry| entry.acquisition_entry(directory))
                        .map_err(|error| error.to_string())
                })
                .collect(),
        }
    }
}

/// Polled by inspect; the atomic counter never requires per-chunk UI messages.
#[derive(Clone, Debug, Default)]
pub struct DownloadState {
    pub status: &'static str,
    pub name: String,
    pub part: usize,
    pub parts: usize,
    pub total_bytes: u64,
    pub completed_bytes: u64,
    pub progress: AcquisitionProgress,
    pub error: Option<String>,
}

impl DownloadState {
    pub fn view(&self) -> Value {
        json!({"status":if self.status.is_empty() {"idle"} else {self.status},
            "name":self.name,"part":self.part,"parts":self.parts,"totalBytes":self.total_bytes,
            "receivedBytes":self.completed_bytes.saturating_add(self.progress.received_bytes()),"error":self.error})
    }
}

pub fn catalog_view() -> Value {
    json!({
        "models":artifact_catalog::MODELS.iter().map(|entry| json!({"id":entry.id,"name":entry.file_name,
            "bytes":entry.expected_bytes,"license":entry.license_label,"licenseUrl":entry.license_reference,
            "candidate":entry.role==artifact_catalog::ModelRole::Challenger,
            "recommended":entry.role==artifact_catalog::ModelRole::Recommended,
            "samplingPreset":artifact_catalog::sampling_preset(entry.id).ok().map(|(temperature,top_k,top_p,min_p)|
                json!({"temperature":temperature,"top_k":top_k,"top_p":top_p,"min_p":min_p}))})).collect::<Vec<_>>(),
        "backends":artifact_catalog::BACKENDS.iter().filter(|entry| entry.backend!=BackendKind::Cuda12Runtime)
            .map(|entry| json!({"id":entry.id,"name":match entry.backend {BackendKind::Cpu=>"CPU",_=>"NVIDIA CUDA 12"},
                "bytes":entry.expected_bytes+entry.requires.iter().filter_map(|id| artifact_catalog::backend(id).ok()).map(|entry| entry.expected_bytes).sum::<u64>(),
                "licenses":std::iter::once(entry).chain(entry.requires.iter().filter_map(|id| artifact_catalog::backend(id).ok()))
                    .map(|part| json!({"name":part.license_label,"url":part.license_reference})).collect::<Vec<_>>()
            })).collect::<Vec<_>>()
    })
}

/// Separate, exact limits for the reviewed backend archives. App-update defaults
/// stay unchanged. Sizes/counts come from the hash-verified b12359 ZIP inventory.
fn extraction_policy(kind: BackendKind) -> ExtractionPolicy {
    let (max_entries, max_entry_bytes, max_total_bytes) = match kind {
        BackendKind::Cpu => (52, 11_473_920, 64_618_781),
        BackendKind::Cuda12Backend => (53, 681_820_672, 746_439_453),
        BackendKind::Cuda12Runtime => (3, 473_551_360, 574_138_880),
    };
    ExtractionPolicy {
        max_entries,
        max_entry_bytes,
        max_total_bytes,
        ..ExtractionPolicy::default()
    }
}

static NEXT_ATTEMPT: AtomicU64 = AtomicU64::new(0);

pub async fn download(
    root: &Path,
    choice: DownloadChoice,
    cancel: CancellationToken,
    mut publish: impl FnMut(DownloadState),
) -> Result<PathBuf, String> {
    if cancel.is_cancelled() {
        return Err("Download cancelled before writing.".into());
    }
    let base = root.join("downloads");
    Store::new(&base)
        .ensure_root()
        .map_err(|error| error.to_string())?;
    let _base_guard = admit_profile_guard_directory(&base).map_err(|error| error.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let attempt = base.join(format!(
        "{}-{stamp}-{}",
        std::process::id(),
        NEXT_ATTEMPT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&attempt)
        .map_err(|error| format!("Cannot create the download folder: {error}"))?;
    let _attempt_guard =
        admit_profile_guard_directory(&attempt).map_err(|error| error.to_string())?;
    let archives = attempt.join("files");
    std::fs::create_dir(&archives).map_err(|error| error.to_string())?;
    let parts = choice.parts(&archives)?;
    let total_bytes = parts.iter().map(|part| part.expected_bytes).sum();
    let runtime_directory = attempt.join("runtime");
    let _runtime_guard = if choice.is_model() {
        None
    } else {
        Store::new(&runtime_directory)
            .ensure_root()
            .map_err(|error| error.to_string())?;
        Some(admit_profile_guard_directory(&runtime_directory).map_err(|error| error.to_string())?)
    };
    let mut completed_bytes = 0;
    let mut selected = None;
    for (index, entry) in parts.iter().enumerate() {
        let mut state = DownloadState {
            status: "downloading",
            name: entry.file_name.clone(),
            part: index + 1,
            parts: parts.len(),
            total_bytes,
            completed_bytes,
            ..DownloadState::default()
        };
        publish(state.clone());
        let receipt = acquisition::acquire_https_with_progress(
            entry,
            &AcquisitionLimits::default(),
            cancel.clone(),
            state.progress.clone(),
        )
        .await
        .map_err(|error| error.to_string())?;
        if cancel.is_cancelled() {
            return Err(
                "Download cancelled. Verified files were retained but not selected.".into(),
            );
        }
        if !choice.is_model() {
            state.status = "extracting";
            publish(state);
            let entry = entry.clone();
            let output = runtime_directory.clone();
            let extraction_cancel = cancel.clone();
            let backend = match choice.0 {
                Artifact::Backend(entry) if index == 0 => entry.backend,
                _ => BackendKind::Cuda12Runtime,
            };
            // Join extraction even after cancellation; no detached task may later
            // select a partial backend. Decoding and writes observe cancellation.
            tokio::task::spawn_blocking(move || {
                extract_verified_backend(&entry, &output, backend, &extraction_cancel)
            })
            .await
            .map_err(|_| "Backend extraction worker failed.".to_owned())??;
            selected = Some(runtime_directory.join("llama-server.exe"));
        } else {
            selected = Some(receipt.artifact.path);
        }
        completed_bytes += entry.expected_bytes;
    }
    if cancel.is_cancelled() {
        return Err("Setup cancelled. Files were retained but not selected.".into());
    }
    let selected = selected.ok_or("The download contained no selectable file.")?;
    let metadata = std::fs::symlink_metadata(&selected)
        .map_err(|error| format!("Downloaded file is missing: {error}"))?;
    if !ordinary_file(&metadata) {
        return Err("The downloaded file is not an ordinary file.".into());
    }
    publish(DownloadState {
        status: "verified",
        name: selected
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        total_bytes,
        completed_bytes,
        part: parts.len(),
        parts: parts.len(),
        ..DownloadState::default()
    });
    Ok(selected)
}

/// Extraction seam used by the catalog download driver. The caller supplies
/// reviewed metadata; this reopens without following reparse points and checks
/// exact bytes/hash again while holding a read-only file handle.
#[doc(hidden)]
pub fn extract_verified_backend(
    entry: &CatalogEntry,
    destination: &Path,
    kind: BackendKind,
    cancel: &CancellationToken,
) -> Result<(), String> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        options
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let mut file = options
        .open(entry.sink_directory.join(&entry.file_name))
        .map_err(|error| error.to_string())?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !ordinary_file(&metadata) || metadata.len() != entry.expected_bytes {
        return Err("The downloaded archive changed before extraction.".into());
    }
    let mut digest = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    let mut bytes = Vec::new();
    loop {
        if cancel.is_cancelled() {
            return Err("Extraction cancelled; files retained but not selected.".into());
        }
        let count = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        if bytes.len() as u64 + count as u64 > entry.expected_bytes {
            return Err("The downloaded archive grew before extraction.".into());
        }
        digest.update(&buffer[..count]);
        bytes.extend_from_slice(&buffer[..count]);
    }
    if bytes.len() as u64 != entry.expected_bytes
        || format!("{:x}", digest.finalize()) != entry.expected_sha256
    {
        return Err("The downloaded archive failed verification before extraction.".into());
    }
    // Keep the no-follow, share-read file handle alive through extraction.
    let result = stet_v2_update::extract::extract_archive_cancelable(
        &bytes,
        destination,
        &extraction_policy(kind),
        &|| cancel.is_cancelled(),
    )
    .map_err(|error| error.to_string());
    drop(file);
    result.map(|_| ())
}

fn ordinary_file(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return false;
        }
    }
    metadata.is_file() && !metadata.file_type().is_symlink()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// These are reviewed inventory bounds, not tunable defaults: widening one
    /// must be a visible policy change, never a convenience edit.
    #[test]
    fn backend_extraction_limits_match_the_reviewed_archives() {
        let defaults = ExtractionPolicy::default();
        assert_eq!(
            extraction_policy(BackendKind::Cpu),
            ExtractionPolicy {
                max_entries: 52,
                max_entry_bytes: 11_473_920,
                max_total_bytes: 64_618_781,
                ..defaults
            }
        );
        assert_eq!(
            extraction_policy(BackendKind::Cuda12Backend),
            ExtractionPolicy {
                max_entries: 53,
                max_entry_bytes: 681_820_672,
                max_total_bytes: 746_439_453,
                ..defaults
            }
        );
        assert_eq!(
            extraction_policy(BackendKind::Cuda12Runtime),
            ExtractionPolicy {
                max_entries: 3,
                max_entry_bytes: 473_551_360,
                max_total_bytes: 574_138_880,
                ..defaults
            }
        );
    }
}
