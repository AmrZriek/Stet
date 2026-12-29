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
                if entry.backend == BackendKind::Cuda12Runtime || !platform_backend(entry.backend) {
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
            Artifact::Model(entry) => {
                let mut parts = vec![
                    entry
                        .acquisition_entry(directory)
                        .map_err(|error| error.to_string())?,
                ];
                if let Some(draft) = entry.draft {
                    parts.push(
                        draft
                            .acquisition_entry(directory)
                            .map_err(|error| error.to_string())?,
                    );
                }
                Ok(parts)
            }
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
    let mut backends: Vec<&'static BackendArtifact> = artifact_catalog::BACKENDS
        .iter()
        .filter(|entry| {
            entry.backend != BackendKind::Cuda12Runtime && platform_backend(entry.backend)
        })
        .collect();
    backends.sort_by_key(|entry| match entry.backend {
        BackendKind::Cuda12Backend | BackendKind::MacosMetalArm64 => 0,
        BackendKind::Cpu => 1,
        BackendKind::Cuda12Runtime => 2,
    });
    json!({
        "models":artifact_catalog::MODELS.iter().map(|entry| json!({"id":entry.id,"name":entry.file_name,
            "bytes":entry.expected_bytes+entry.draft.map_or(0,|draft| draft.expected_bytes),"license":entry.license_label,"licenseUrl":entry.license_reference,
            "candidate":entry.role==artifact_catalog::ModelRole::Challenger,
            "recommended":entry.role==artifact_catalog::ModelRole::Recommended,
            "draft":entry.draft.map(|draft| json!({"name":draft.file_name,"bytes":draft.expected_bytes})),
            "samplingPreset":artifact_catalog::sampling_preset(entry.id).ok().map(|(temperature,top_k,top_p,min_p)|
                json!({"temperature":temperature,"top_k":top_k,"top_p":top_p,"min_p":min_p}))})).collect::<Vec<_>>(),
        "backends":backends.into_iter()
            .map(|entry| json!({"id":entry.id,"name":match entry.backend {
                    BackendKind::Cpu=>"CPU",
                    BackendKind::MacosMetalArm64=>"macOS Metal (Apple silicon)",
                    _=>"NVIDIA CUDA 12 (GPU)",
                },
                "recommended":matches!(entry.backend, BackendKind::Cuda12Backend | BackendKind::MacosMetalArm64),
                "bytes":entry.expected_bytes+entry.requires.iter().filter_map(|id| artifact_catalog::backend(id).ok()).map(|entry| entry.expected_bytes).sum::<u64>(),
                "licenses":std::iter::once(entry).chain(entry.requires.iter().filter_map(|id| artifact_catalog::backend(id).ok()))
                    .map(|part| json!({"name":part.license_label,"url":part.license_reference})).collect::<Vec<_>>()
            })).collect::<Vec<_>>()
    })
}

/// Which reviewed backend archives belong to the current platform. Windows keeps
/// CPU + CUDA; macOS (Apple silicon) gets the official Metal build.
fn platform_backend(kind: BackendKind) -> bool {
    #[cfg(windows)]
    {
        matches!(kind, BackendKind::Cpu | BackendKind::Cuda12Backend)
    }
    #[cfg(target_os = "macos")]
    {
        matches!(kind, BackendKind::MacosMetalArm64)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        matches!(kind, BackendKind::Cpu)
    }
}

/// Executable file name selected after a reviewed backend archive is extracted.
pub fn backend_executable_name() -> &'static str {
    if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    }
}

/// Separate, exact limits for the reviewed backend archives. App-update defaults
/// stay unchanged. Sizes/counts come from the hash-verified b13368 ZIP inventory.
fn extraction_policy(kind: BackendKind) -> ExtractionPolicy {
    let (max_entries, max_entry_bytes, max_total_bytes) = match kind {
        BackendKind::Cpu => (52, 11_804_160, 71_961_885),
        BackendKind::Cuda12Backend => (53, 796_268_544, 868_230_429),
        BackendKind::Cuda12Runtime => (3, 473_551_360, 574_138_880),
        BackendKind::MacosMetalArm64 => (62, 9_939_960, 45_629_286),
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
            selected = Some(runtime_directory.join(backend_executable_name()));
        } else if index == 0 {
            // The model is the first part; a verified draft companion never becomes the selection.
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
    let mut bytes = Vec::with_capacity(
        usize::try_from(entry.expected_bytes)
            .unwrap_or(0)
            .min(256 * 1024 * 1024),
    );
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
        || !format!("{:x}", digest.finalize()).eq_ignore_ascii_case(&entry.expected_sha256)
    {
        return Err("The downloaded archive failed verification before extraction.".into());
    }
    // Keep the no-follow, share-read file handle alive through extraction.
    #[cfg(target_os = "macos")]
    if kind == BackendKind::MacosMetalArm64 {
        let result = extract_macos_tar(&bytes, destination, kind, cancel);
        drop(file);
        return result;
    }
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

/// Extract the hash-verified official macOS llama.cpp `.tar.gz` into `destination`.
/// Entries are listed and validated before extraction; symlinks must stay inside
/// the destination. System `tar` is used only after the archive's exact bytes and
/// SHA-256 were verified above.
#[cfg(target_os = "macos")]
fn extract_macos_tar(
    bytes: &[u8],
    destination: &Path,
    kind: BackendKind,
    cancel: &CancellationToken,
) -> Result<(), String> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::process::Command;
    if cancel.is_cancelled() {
        return Err("Extraction cancelled; files retained but not selected.".into());
    }
    let policy = extraction_policy(kind);
    std::fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    let parent = destination.parent().unwrap_or(destination);
    let temp = parent.join(format!(
        ".stet-macos-backend-{}-{}.tar.gz",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    ));
    {
        use std::io::Write;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true).mode(0o600);
        let mut file = options.open(&temp).map_err(|error| error.to_string())?;
        file.write_all(bytes).map_err(|error| error.to_string())?;
    }
    let cleanup = |path: &Path| {
        let _ = std::fs::remove_file(path);
    };
    let listed = match Command::new("/usr/bin/tar")
        .args(["-tzf"])
        .arg(&temp)
        .output()
    {
        Ok(output) => output,
        Err(error) => {
            cleanup(&temp);
            return Err(format!("Backend archive could not be listed: {error}"));
        }
    };
    if !listed.status.success() {
        cleanup(&temp);
        return Err("Backend archive could not be listed.".into());
    }
    let listing = String::from_utf8_lossy(&listed.stdout);
    let entries: Vec<&str> = listing.lines().filter(|line| !line.is_empty()).collect();
    if entries.is_empty() || entries.len() > policy.max_entries {
        cleanup(&temp);
        return Err("Backend archive entry count is outside the reviewed bounds.".into());
    }
    for entry in &entries {
        let path = Path::new(entry);
        if path.is_absolute()
            || path.components().any(|component| {
                !matches!(
                    component,
                    std::path::Component::Normal(_) | std::path::Component::CurDir
                )
            })
            || !entry.starts_with("llama-b13368/")
        {
            cleanup(&temp);
            return Err("Backend archive contains an unsafe path.".into());
        }
    }
    if cancel.is_cancelled() {
        cleanup(&temp);
        return Err("Extraction cancelled; files retained but not selected.".into());
    }
    let extracted = Command::new("/usr/bin/tar")
        .args([
            "-xzf",
            &temp.to_string_lossy(),
            "-C",
            &destination.to_string_lossy(),
            "--strip-components",
            "1",
            "--no-same-owner",
            "--no-same-permissions",
        ])
        .output();
    cleanup(&temp);
    let extracted =
        extracted.map_err(|error| format!("Backend archive extraction failed: {error}"))?;
    if !extracted.status.success() {
        return Err("Backend archive extraction failed.".into());
    }
    // Symlinks inside the destination must not escape it, and the total written
    // size must stay inside the reviewed bound.
    let canonical_destination = destination
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let mut total_bytes = 0_u64;
    let mut stack = vec![destination.to_path_buf()];
    while let Some(directory) = stack.pop() {
        for entry in std::fs::read_dir(&directory).map_err(|error| error.to_string())? {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            let metadata = std::fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
            if metadata.file_type().is_symlink() {
                let target = std::fs::read_link(&path).map_err(|error| error.to_string())?;
                if target.is_absolute() {
                    return Err("Backend archive contains an escaping symbolic link.".into());
                }
                let resolved = path.parent().unwrap_or(destination).join(&target);
                let normalized = resolved.canonicalize().unwrap_or_else(|_| resolved.clone());
                if !normalized.starts_with(&canonical_destination) {
                    return Err("Backend archive contains an escaping symbolic link.".into());
                }
            } else if metadata.is_dir() {
                stack.push(path);
            } else {
                if metadata.len() > policy.max_entry_bytes {
                    return Err("Backend archive entry exceeds the reviewed size bound.".into());
                }
                total_bytes = total_bytes.saturating_add(metadata.len());
                if total_bytes > policy.max_total_bytes {
                    return Err("Backend archive exceeds the reviewed total size bound.".into());
                }
            }
        }
    }
    let server = destination.join("llama-server");
    let metadata = std::fs::symlink_metadata(&server)
        .map_err(|_| "Backend archive did not contain llama-server.".to_owned())?;
    if !metadata.is_file() || metadata.file_type().is_symlink() {
        return Err("Backend archive llama-server is not an ordinary file.".into());
    }
    let mut permissions = metadata.permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&server, permissions).map_err(|error| error.to_string())?;
    if cancel.is_cancelled() {
        return Err("Extraction cancelled; files retained but not selected.".into());
    }
    Ok(())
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

    #[test]
    fn lfm3_model_choices_include_the_dflash2_companion_in_the_same_sink() {
        let sink = std::env::temp_dir().join("stet-dflash2-catalog-test");
        let mut checked = 0;
        for entry in crate::artifact_catalog::MODELS {
            let Some(draft) = entry.draft else {
                continue;
            };
            checked += 1;
            let choice = DownloadChoice::from_id("model", entry.id).expect("active catalog model");
            let parts = choice.parts(&sink).expect("model parts");
            assert_eq!(parts.len(), 2);
            assert_eq!(parts[0].file_name, entry.file_name);
            assert_eq!(parts[1].file_name, draft.file_name);
            assert_eq!(parts[1].expected_bytes, draft.expected_bytes);
            assert_eq!(parts[1].expected_sha256, draft.expected_sha256);
            assert_eq!(parts[1].sink_directory, sink);
            assert_eq!(parts[0].sink_directory, parts[1].sink_directory);
        }
        assert!(
            checked > 0,
            "at least one LFM3 catalog model carries DFlash2"
        );
        let view = crate::downloads::catalog_view();
        let first = &view["models"][0];
        assert!(first["draft"].is_object());
        assert_eq!(
            first["bytes"].as_u64().unwrap(),
            crate::artifact_catalog::MODELS[0].expected_bytes
                + crate::artifact_catalog::LFM3_DFLASH2_DRAFT.expected_bytes
        );
    }

    /// These are reviewed inventory bounds, not tunable defaults: widening one
    /// must be a visible policy change, never a convenience edit.
    #[test]
    fn backend_extraction_limits_match_the_reviewed_archives() {
        let defaults = ExtractionPolicy::default();
        assert_eq!(
            extraction_policy(BackendKind::Cpu),
            ExtractionPolicy {
                max_entries: 52,
                max_entry_bytes: 11_804_160,
                max_total_bytes: 71_961_885,
                ..defaults
            }
        );
        assert_eq!(
            extraction_policy(BackendKind::Cuda12Backend),
            ExtractionPolicy {
                max_entries: 53,
                max_entry_bytes: 796_268_544,
                max_total_bytes: 868_230_429,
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
        assert_eq!(
            extraction_policy(BackendKind::MacosMetalArm64),
            ExtractionPolicy {
                max_entries: 62,
                max_entry_bytes: 9_939_960,
                max_total_bytes: 45_629_286,
                ..defaults
            }
        );
    }

    #[test]
    fn catalog_model_downloads_include_the_dflash2_companion_in_the_same_sink() {
        let sink = std::env::temp_dir().join("stet-dflash2-parts-test");
        let mut draft_bearing = 0;
        for entry in artifact_catalog::MODELS {
            let choice = DownloadChoice(Artifact::Model(entry));
            let parts = choice.parts(&sink).unwrap();
            let Some(draft) = entry.draft else {
                assert_eq!(parts.len(), 1, "{} has no companion", entry.id);
                continue;
            };
            draft_bearing += 1;
            assert_eq!(parts.len(), 2, "{} must acquire its companion", entry.id);
            assert_eq!(parts[0].file_name, entry.file_name);
            assert_eq!(parts[0].expected_bytes, entry.expected_bytes);
            assert_eq!(parts[0].expected_sha256, entry.expected_sha256);
            assert_eq!(parts[1].file_name, draft.file_name);
            assert_eq!(parts[1].expected_bytes, draft.expected_bytes);
            assert_eq!(parts[1].expected_sha256, draft.expected_sha256);
            assert!(
                parts.iter().all(|part| part.sink_directory == sink),
                "model and companion share one sink directory"
            );
            assert_eq!(
                parts
                    .iter()
                    .map(|part| part.file_name.as_str())
                    .collect::<Vec<_>>(),
                vec![entry.file_name, draft.file_name]
            );
        }
        assert_eq!(draft_bearing, 2, "both StetLM defaults carry DFlash2");

        let catalog = catalog_view();
        let models = catalog["models"].as_array().unwrap();
        for entry in artifact_catalog::MODELS {
            let view = models
                .iter()
                .find(|model| model["id"] == entry.id)
                .unwrap_or_else(|| panic!("missing {}", entry.id));
            let Some(draft) = entry.draft else {
                panic!("{} has no companion", entry.id);
            };
            assert_eq!(
                view["bytes"].as_u64(),
                Some(entry.expected_bytes + draft.expected_bytes),
                "{} advertised size includes DFlash2",
                entry.id
            );
            assert_eq!(view["draft"]["name"], draft.file_name);
            assert_eq!(view["draft"]["bytes"].as_u64(), Some(draft.expected_bytes));
        }
    }
}
