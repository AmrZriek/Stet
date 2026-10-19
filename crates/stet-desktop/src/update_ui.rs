//! Update surface: installed version, staged-payload discovery and local archive staging.
//!
//! This pass never switches to an update: staging and verification are the floor, the
//! pointer switch remains an owner step (contract §14, plan Task 5).
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use stet_v2_update::archive::{self, CompressionMethod};
use stet_v2_update::extract::ExtractionPolicy;
use stet_v2_update::inflate;
use stet_v2_update::manifest::{MANIFEST_FILE_NAME, PayloadManifest};
use stet_v2_update::staging::InstallRoot;
use stet_v2_update::verify::{SignatureStatus, VerificationPolicy};
use stet_v2_update::version::Version;

const MAX_MANIFEST_BYTES: usize = 1024 * 1024;

pub struct UpdateState {
    root: InstallRoot,
    current: String,
    available: Option<String>,
    staged: Option<String>,
    pending: Vec<String>,
    signature: String,
    error: Option<String>,
}

impl UpdateState {
    pub fn open(root: impl Into<PathBuf>) -> UpdateState {
        let root = InstallRoot::new(root.into().join("update"));
        let mut state = UpdateState {
            root,
            current: env!("CARGO_PKG_VERSION").to_owned(),
            available: None,
            staged: None,
            pending: Vec::new(),
            signature: "unsigned".into(),
            error: None,
        };
        state.discover();
        state
    }

    fn discover(&mut self) {
        let mut staged: Vec<Version> = Vec::new();
        if let Ok(entries) = std::fs::read_dir(self.root.staging_dir()) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let Some(prefix) = name.split('-').next() else {
                    continue;
                };
                if let Ok(version) = Version::parse(prefix) {
                    staged.push(version);
                }
            }
        }
        staged.sort();
        // Folders from an interrupted run are reported, never presented as a verified
        // staged update; only a verified stage in this session fills stagedVersion.
        self.pending = staged
            .iter()
            .filter(|version| Some(version.as_str()) != self.staged.as_deref())
            .map(|version| version.as_str().to_owned())
            .collect();
        // availableVersion stays null this pass: no network check exists.
        self.available = None;
    }

    pub fn check(&mut self) -> Result<(), String> {
        self.discover();
        self.error = None;
        Ok(())
    }

    /// Stage and verify a local update archive. Never switches, never touches profiles.
    pub fn stage(&mut self, archive_path: &Path) -> Result<(), String> {
        self.staged = None;
        let result = self.stage_inner(archive_path);
        self.error = result.as_ref().err().cloned();
        result
    }

    fn stage_inner(&mut self, archive_path: &Path) -> Result<(), String> {
        let bytes = read_bounded(archive_path, ExtractionPolicy::default().max_total_bytes)?;
        let manifest = read_manifest(&bytes)?;
        let candidate = manifest.version().clone();
        let current = Version::parse(&self.current).map_err(|error| error.user_message())?;
        if candidate <= current {
            return Err(
                "The selected archive is not newer than this app; nothing was staged.".into(),
            );
        }
        let mut staged = self
            .root
            .begin_staging(&candidate)
            .map_err(|error| error.user_message())?;
        stet_v2_update::extract::extract_archive(
            &bytes,
            staged.payload_dir(),
            &ExtractionPolicy::default(),
        )
        .map_err(|error| error.user_message())?;
        let report = staged
            .verify(&VerificationPolicy::development_unsigned())
            .map_err(|error| error.user_message())?;
        self.signature = match &report.signature {
            SignatureStatus::Unsigned => "unsigned".into(),
            SignatureStatus::UnverifiedSignature { .. } => "unverified".into(),
            SignatureStatus::VerifiedManifestSignature {
                key_fingerprint, ..
            } => {
                format!("verified-manifest:{key_fingerprint}")
            }
        };
        self.staged = Some(candidate.as_str().to_owned());
        self.pending.retain(|version| version != candidate.as_str());
        self.error = None;
        Ok(())
    }

    pub fn view(&self) -> Value {
        json!({
            "currentVersion": self.current,
            "availableVersion": self.available,
            "stagedVersion": self.staged,
            "signatureStatus": self.signature,
            "error": self.error,
            "busy": false,
            "pendingStaging": self.pending
        })
    }
}

fn read_manifest(bytes: &[u8]) -> Result<PayloadManifest, String> {
    let entries = archive::parse(bytes).map_err(|error| format!("{error}"))?;
    let entry = entries
        .iter()
        .find(|entry| entry.name == MANIFEST_FILE_NAME)
        .ok_or("The archive has no update manifest; nothing was staged.")?;
    let text = match entry.method {
        CompressionMethod::Stored => {
            if entry.compressed.len() > MAX_MANIFEST_BYTES {
                return Err("The update manifest exceeds the size limit.".into());
            }
            entry.compressed.to_vec()
        }
        CompressionMethod::Deflate => {
            inflate::inflate_bounded(entry.compressed, MAX_MANIFEST_BYTES)
                .map_err(|error| format!("The update manifest could not be decoded: {error}"))?
                .output
        }
        CompressionMethod::Other(method) => {
            return Err(format!(
                "The update manifest uses unsupported compression method {method}."
            ));
        }
    };
    let text = String::from_utf8(text)
        .map_err(|_| "The update manifest is not valid UTF-8.".to_owned())?;
    PayloadManifest::parse(&text).map_err(|error| error.user_message())
}

fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path)
        .map_err(|error| format!("The update archive could not be read: {error}"))?;
    if file.metadata().map_err(|error| error.to_string())?.len() > limit {
        return Err("The update archive exceeds the supported size.".into());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > limit {
        return Err("The update archive exceeds the supported size.".into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_archives_are_refused_before_reading_and_stage_errors_are_visible() {
        let root = std::env::temp_dir().join(format!(
            "stet-update-ui-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let archive = root.join("archive.zip");
        std::fs::write(&archive, [0_u8; 40]).unwrap();
        assert!(read_bounded(&archive, 32).is_err());
        let mut update = UpdateState::open(&root);
        update.staged = Some("2.0".into());
        assert!(update.stage(&archive).is_err());
        assert!(update.view()["stagedVersion"].is_null());
        assert!(update.view()["error"].is_string());
    }
}
