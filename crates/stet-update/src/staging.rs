//! Versioned install layout: stage, verify, switch, and roll back without losing
//! the previous version.
//!
//! ```text
//! <install root>/
//!   current                     pointer file naming the version to run
//!   versions/<version>/         one folder per installed version
//!   staging/<version>-<nonce>/  an update being prepared; never read by the host
//! ```
//!
//! The host starts from [`InstallRoot::current_version`], so a staging folder or a
//! verified-but-unswitched folder is invisible to it. The switch renames the staged
//! folder into `versions/<version>` and only then moves the pointer; if the pointer
//! cannot be written the rename is undone. Nothing in this module deletes a version
//! folder: a rollback and a failed update both leave the previous folder in place.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::UpdateError;
use crate::extract::{ExtractionPolicy, extract_archive};
use crate::fsutil::link_metadata;
use crate::manifest::{MANIFEST_FILE_NAME, PayloadManifest};
use crate::pointer;
use crate::verify::{SignatureStatus, VerificationPolicy, VerificationReport, verify_payload};
use crate::version::{Version, require_upgrade};

/// Folder that holds one directory per installed version.
pub const VERSIONS_DIR_NAME: &str = "versions";
/// Folder that holds updates being prepared.
pub const STAGING_DIR_NAME: &str = "staging";

static STAGING_COUNTER: AtomicU64 = AtomicU64::new(0);

/// An install root: the folder whose `versions` and `staging` children this crate
/// manages. It owns nothing else, so profile and model data are untouched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallRoot {
    root: PathBuf,
}

/// Result of a switch or a rollback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchOutcome {
    /// Version the pointer now names.
    pub installed: Version,
    /// Version that was current before, kept on disk.
    pub previous: Option<Version>,
}

/// A staged update that has extracted but not necessarily verified yet.
#[derive(Debug)]
pub struct StagedUpdate {
    root: PathBuf,
    version: Version,
    staging_path: PathBuf,
    report: Option<VerificationReport>,
}

/// What a recovered install root looks like after an interruption.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryReport {
    /// Version the pointer names, when the pointer is readable.
    pub current: Option<Version>,
    /// Whether the folder for [`Self::current`] exists.
    pub current_directory_present: bool,
    /// Installed versions the pointer does not name. Kept, not deleted.
    pub unreferenced_versions: Vec<Version>,
    /// Staging folders left by an interrupted update. Kept, not deleted.
    pub interrupted_staging: Vec<String>,
    /// Why nothing was removed.
    pub note: &'static str,
}

impl InstallRoot {
    /// Wrap an install root path.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The install root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Folder holding installed versions.
    pub fn versions_dir(&self) -> PathBuf {
        self.root.join(VERSIONS_DIR_NAME)
    }

    /// Folder holding staged updates.
    pub fn staging_dir(&self) -> PathBuf {
        self.root.join(STAGING_DIR_NAME)
    }

    /// Folder one installed version lives in.
    pub fn version_dir(&self, version: &Version) -> PathBuf {
        self.versions_dir().join(version.as_str())
    }

    /// The version the host should run, or `None` when nothing is installed.
    pub fn current_version(&self) -> Result<Option<Version>, UpdateError> {
        pointer::read_pointer(&self.root)
    }

    /// Resolve the host selected by the current pointer for a shortcut launch.
    /// The launcher must never pin the version that created the shortcut.
    pub fn launch_target(&self) -> Result<PathBuf, UpdateError> {
        let version = self
            .current_version()?
            .ok_or(UpdateError::NoCurrentVersion)?;
        let directory = self.version_dir(&version);
        for path in [self.root.clone(), self.versions_dir(), directory.clone()] {
            let metadata = link_metadata(&path, "inspect the launch directory")?;
            if crate::fsutil::is_reparse_point(&metadata) || !metadata.is_dir() {
                return Err(UpdateError::EntryRefused {
                    entry: path.display().to_string(),
                    rule: "launch directory is not an ordinary folder",
                });
            }
        }
        let executable = directory.join("stet-v2-desktop.exe");
        let metadata = link_metadata(&executable, "inspect the selected host")?;
        if crate::fsutil::is_reparse_point(&metadata) || !metadata.is_file() {
            return Err(UpdateError::EntryRefused {
                entry: executable.display().to_string(),
                rule: "selected host is not an ordinary file",
            });
        }
        Ok(executable)
    }

    /// Create the layout folders when they do not exist yet.
    pub fn prepare(&self) -> Result<(), UpdateError> {
        fs::create_dir_all(&self.root)
            .map_err(|error| UpdateError::from_io("create the install root", &self.root, error))?;
        let metadata = link_metadata(&self.root, "inspect the install root")?;
        if crate::fsutil::is_reparse_point(&metadata) || !metadata.is_dir() {
            return Err(UpdateError::EntryRefused {
                entry: self.root.display().to_string(),
                rule: "install root is not an ordinary folder",
            });
        }
        for directory in [self.staging_dir(), self.versions_dir()] {
            crate::fsutil::ensure_directory(&self.root, &directory)?;
        }
        Ok(())
    }

    // A staged handle outlives prepare(). Recheck every managed ancestor before
    // reading through it or publishing a payload; checking only the leaf misses
    // a staging/versions junction substituted since the handle was created.
    fn validate_layout(&self) -> Result<(), UpdateError> {
        for directory in [self.root.clone(), self.staging_dir(), self.versions_dir()] {
            let metadata = link_metadata(&directory, "inspect the update layout")?;
            if crate::fsutil::is_reparse_point(&metadata) || !metadata.is_dir() {
                return Err(UpdateError::EntryRefused {
                    entry: directory.display().to_string(),
                    rule: "update layout is not an ordinary folder",
                });
            }
        }
        Ok(())
    }

    /// Installed versions, sorted oldest first. Names that are not versions are
    /// left alone and not reported as installed.
    pub fn installed_versions(&self) -> Result<Vec<Version>, UpdateError> {
        let directory = self.versions_dir();
        match link_metadata(&directory, "inspect installed versions directory") {
            Ok(metadata) if crate::fsutil::is_reparse_point(&metadata) || !metadata.is_dir() => {
                return Err(UpdateError::EntryRefused {
                    entry: directory.display().to_string(),
                    rule: "installed versions directory is not an ordinary folder",
                });
            }
            Err(UpdateError::PathUnavailable { source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                return Ok(Vec::new());
            }
            Err(error) => return Err(error),
            _ => {}
        }
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(UpdateError::from_io(
                    "list installed versions",
                    &directory,
                    error,
                ));
            }
        };
        let mut versions = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| {
                UpdateError::from_io("read an installed version folder", &directory, error)
            })?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let Ok(version) = Version::parse(name) else {
                continue;
            };
            let path = entry.path();
            let metadata = link_metadata(&path, "inspect an installed version")?;
            if crate::fsutil::is_reparse_point(&metadata) {
                return Err(UpdateError::ReparsePointInPayload {
                    path: name.to_owned(),
                });
            }
            if metadata.is_dir() {
                versions.push(version);
            }
        }
        versions.sort();
        Ok(versions)
    }

    /// Start a staged update for `candidate`.
    pub fn begin_staging(&self, candidate: &Version) -> Result<StagedUpdate, UpdateError> {
        self.prepare()?;
        let staging_dir = self.staging_dir();
        for _ in 0..8 {
            let path = staging_dir.join(format!("{}-{}", candidate.as_str(), staging_nonce()));
            match fs::create_dir(&path) {
                Ok(()) => {
                    return Ok(StagedUpdate {
                        root: self.root.clone(),
                        version: candidate.clone(),
                        staging_path: path,
                        report: None,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(UpdateError::from_io(
                        "create the staging folder",
                        &path,
                        error,
                    ));
                }
            }
        }
        Err(UpdateError::from_io(
            "create the staging folder",
            &staging_dir,
            std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "could not allocate a unique staging folder name",
            ),
        ))
    }

    /// Move a verified staged update into `versions/<version>` and repoint.
    pub fn switch(&self, mut staged: StagedUpdate) -> Result<SwitchOutcome, UpdateError> {
        if staged.root != self.root {
            return Err(UpdateError::EntryRefused {
                entry: staged.staging_path.display().to_string(),
                rule: "staged update belongs to another install root",
            });
        }
        let verified = staged.report.take().ok_or(UpdateError::NotVerified)?;
        // The payload directory is exposed for extraction and can change after
        // verification. Recheck its bytes, manifest identity and upgrade policy
        // immediately before publishing, including any intervening installation.
        let policy = VerificationPolicy {
            require_signature: !verified.unsigned_accepted_for_development,
        };
        let fresh = staged.verify(&policy)?;
        if fresh.payload_digest != verified.payload_digest {
            return Err(UpdateError::ManifestInvalid {
                line: 1,
                rule: "payload manifest changed after verification",
            });
        }
        let previous = self.current_version()?;
        let target = self.version_dir(&staged.version);
        match link_metadata(&target, "inspect the version folder") {
            Ok(_) => {
                return Err(UpdateError::VersionAlreadyInstalled {
                    version: staged.version.as_str().to_string(),
                });
            }
            Err(UpdateError::PathUnavailable { .. }) => {}
            Err(error) => return Err(error),
        }

        fs::rename(&staged.staging_path, &target).map_err(|error| {
            UpdateError::from_io("move the verified update into place", &target, error)
        })?;
        match pointer::write_pointer(&self.root, &staged.version) {
            Ok(()) => Ok(SwitchOutcome {
                installed: staged.version.clone(),
                previous,
            }),
            Err(error) => {
                // Put the verified folder back under staging so the install root
                // looks exactly as it did before the switch was attempted.
                let _ = fs::rename(&target, &staged.staging_path);
                Err(error)
            }
        }
    }

    /// Return the pointer to the newest installed version older than the current one.
    ///
    /// The version being left is kept on disk and stays runnable.
    pub fn rollback_to_previous(&self) -> Result<SwitchOutcome, UpdateError> {
        let current = self
            .current_version()?
            .ok_or(UpdateError::NoCurrentVersion)?;
        let installed = self.installed_versions()?;
        let previous = installed
            .into_iter()
            .filter(|version| version < &current)
            .max()
            .ok_or(UpdateError::NoPreviousVersion)?;
        let payload = self.version_dir(&previous);
        let manifest_path = payload.join(MANIFEST_FILE_NAME);
        let metadata = link_metadata(&manifest_path, "inspect the rollback manifest")?;
        if crate::fsutil::is_reparse_point(&metadata) || !metadata.is_file() {
            return Err(UpdateError::ReparsePointInPayload {
                path: MANIFEST_FILE_NAME.to_owned(),
            });
        }
        let manifest = PayloadManifest::read(&manifest_path)?;
        if manifest.version() != &previous {
            return Err(UpdateError::ManifestInvalid {
                line: 2,
                rule: "rollback manifest version does not match its directory",
            });
        }
        // Retained payloads can change after installation. Current installation
        // support accepts only explicit unsigned development payloads; signature
        // support remains a separate release gate, unchanged by rollback.
        verify_payload(
            &payload,
            &manifest,
            &VerificationPolicy::development_unsigned(),
        )?;
        pointer::write_pointer(&self.root, &previous)?;
        Ok(SwitchOutcome {
            installed: previous,
            previous: Some(current),
        })
    }

    /// Report what an interrupted update left behind, without deleting anything.
    pub fn recover(&self) -> Result<RecoveryReport, UpdateError> {
        let current = self.current_version()?;
        let installed = self.installed_versions()?;
        let current_directory_present = match &current {
            Some(version) => self.version_dir(version).is_dir(),
            None => false,
        };
        let unreferenced_versions = installed
            .into_iter()
            .filter(|version| Some(version) != current.as_ref())
            .collect();
        let mut interrupted_staging = Vec::new();
        if let Ok(entries) = fs::read_dir(self.staging_dir()) {
            for entry in entries.flatten() {
                interrupted_staging.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        interrupted_staging.sort();
        Ok(RecoveryReport {
            current,
            current_directory_present,
            unreferenced_versions,
            interrupted_staging,
            note: "Recovery reports leftovers and keeps every folder: a version folder is never deleted by an update or a rollback.",
        })
    }

    /// Full pipeline: stage the archive, extract it, verify it, switch to it.
    ///
    /// The version comes from the caller's release metadata; the payload manifest
    /// must agree with it. On any failure the pointer is untouched and the staged
    /// folder is left for [`Self::recover`] to report.
    pub fn install_archive(
        &self,
        archive_bytes: &[u8],
        candidate: &Version,
        extraction: &ExtractionPolicy,
        verification: &VerificationPolicy,
    ) -> Result<SwitchOutcome, UpdateError> {
        let mut staged = self.begin_staging(candidate)?;
        extract_archive(archive_bytes, staged.payload_dir(), extraction)?;
        staged.verify(verification)?;
        self.switch(staged)
    }
}

impl StagedUpdate {
    /// The version being staged.
    pub fn version(&self) -> &Version {
        &self.version
    }

    /// Folder the payload is extracted into; it becomes `versions/<version>`.
    pub fn payload_dir(&self) -> &Path {
        &self.staging_path
    }

    /// The verification report, once [`Self::verify`] succeeded.
    pub fn verification(&self) -> Option<&VerificationReport> {
        self.report.as_ref()
    }

    /// Read the staged manifest, refuse a downgrade, and verify every file.
    pub fn verify(
        &mut self,
        policy: &VerificationPolicy,
    ) -> Result<&VerificationReport, UpdateError> {
        // Every verification attempt revokes the old grant, including a stricter
        // policy refusal or an unreadable or changed manifest.
        self.report = None;
        let root = InstallRoot::new(self.root.clone());
        root.validate_layout()?;
        let manifest_path = self.staging_path.join(MANIFEST_FILE_NAME);
        let manifest = match PayloadManifest::read(&manifest_path) {
            Ok(manifest) => manifest,
            Err(UpdateError::PathUnavailable { source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                return Err(UpdateError::MissingFile {
                    path: MANIFEST_FILE_NAME.to_string(),
                });
            }
            Err(error) => return Err(error),
        };
        if manifest.version() != &self.version {
            return Err(UpdateError::ManifestInvalid {
                line: 2,
                rule: "manifest version does not match the requested version",
            });
        }
        if let Some(current) = root.current_version()? {
            require_upgrade(&current, &self.version)?;
        }
        let report = verify_payload(&self.staging_path, &manifest, policy)?;
        self.report = Some(report);
        Ok(self.report.as_ref().expect("report was just stored"))
    }
}

fn staging_nonce() -> String {
    let counter = STAGING_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{}-{nanos}-{counter}", std::process::id())
}

impl SwitchOutcome {
    /// True when this switch left a previous version installed.
    pub fn kept_previous(&self) -> bool {
        self.previous.is_some()
    }
}

/// The only signature state this crate can report for a switched payload.
///
/// It is always [`SignatureStatus::Unsigned`]: a real signature stays an owner step,
/// and this constant exists so a caller does not invent one.
pub const REPORTED_SIGNATURE_STATUS: SignatureStatus = SignatureStatus::Unsigned;
