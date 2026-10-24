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
//! verified-but-unswitched folder is invisible to it. The switch publishes the staged
//! folder with a checked no-replace directory rename and only then moves the pointer;
//! verified handles stay open until that publication completes. If the pointer cannot
//! be written, the published candidate folder and the exclusive pointer entry are
//! retained for recovery and the current version is not changed. Nothing in this
//! module deletes a version folder: a rollback and a failed update both leave the
//! previous folder in place.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::UpdateError;
use crate::extract::{ExtractionPolicy, extract_archive};
use crate::fsutil::link_metadata;
use crate::manifest::{MANIFEST_FILE_NAME, PayloadManifest};
use crate::pointer;
use crate::verify::{
    VerificationPolicy, VerificationReport, open_and_verify_payload, verify_payload,
};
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
    // The exact policy that granted the report. It is preserved across the final
    // pre-switch verification so a verified payload is never downgraded to a
    // weaker policy reconstructed from report fields.
    policy: Option<VerificationPolicy>,
}

/// What a retained pointer staging entry looks like.
///
/// The report is built from no-follow metadata only: the entry is never opened,
/// read, moved, truncated or deleted, and a link target is never followed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PointerPartial {
    /// Exact path of the retained entry (`<install root>/current.new`).
    pub path: PathBuf,
    /// The directory entry as found, without following links.
    pub kind: PointerPartialKind,
    /// Byte length for an ordinary file; `None` for links and other entries.
    pub bytes: Option<u64>,
}

/// The directory-entry kind of a retained [`PointerPartial`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerPartialKind {
    /// An ordinary file left by an interrupted pointer publication.
    OrdinaryFile,
    /// A symbolic link, junction or other reparse point. Its target was not
    /// inspected or followed.
    LinkOrReparsePoint,
    /// A directory occupying the staging name.
    Directory,
    /// Any other filesystem entry kind.
    Other,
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
    /// A retained exclusive `current.new` entry, reported without being opened
    /// or changed. `None` means the name is absent.
    pub pointer_partial: Option<PointerPartial>,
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
                        policy: None,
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
    ///
    /// The early path verification is advisory. The authoritative bytes are the
    /// handles opened after the directory has been published, retained through
    /// pointer commit. Any failure after the move leaves the candidate
    /// unreferenced for `recover`; it is never pathname-moved back.
    pub fn switch(&self, mut staged: StagedUpdate) -> Result<SwitchOutcome, UpdateError> {
        if staged.root != self.root {
            return Err(UpdateError::EntryRefused {
                entry: staged.staging_path.display().to_string(),
                rule: "staged update belongs to another install root",
            });
        }
        let verified = staged.report.take().ok_or(UpdateError::NotVerified)?;
        let policy = staged.policy.take().ok_or(UpdateError::NotVerified)?;
        // Advisory early verification and digest identity. The decision lock is
        // taken after this gate but before reading the authoritative current
        // version or publishing the directory.
        let fresh = staged.verify(&policy)?;
        if fresh.payload_digest != verified.payload_digest {
            return Err(UpdateError::ManifestInvalid {
                line: 1,
                rule: "payload manifest changed after verification",
            });
        }
        let transaction = pointer::begin_pointer_entry(&self.root)?;
        let previous = self.current_version()?;
        if let Some(current) = &previous {
            require_upgrade(current, &staged.version)?;
        }
        let destination = stet_v2_store::publication::admit_destination_directory(
            &self.versions_dir(),
        )
        .map_err(|error| {
            crate::fsutil::publication_error(error, "admit the installed-versions directory")
        })?;
        let source = stet_v2_store::publication::admit_source_directory(&staged.staging_path)
            .map_err(|error| {
                crate::fsutil::publication_error(error, "admit the staged version directory")
            })?;
        let published = source
            .publish_into(&destination, staged.version.as_str())
            .map_err(|error| match error {
                stet_v2_store::PublicationError::DestinationExists { .. } => {
                    UpdateError::VersionAlreadyInstalled {
                        version: staged.version.as_str().to_string(),
                    }
                }
                other => {
                    crate::fsutil::publication_error(other, "publish the staged version directory")
                }
            })?;
        // Authoritative verification through retained handles. The source
        // capability pins the published name; these handles pin declared bytes.
        let held = open_and_verify_payload(
            &published,
            &staged.version,
            Some(&verified.payload_digest),
            &policy,
        )?;
        if held.report.payload_digest != verified.payload_digest {
            return Err(UpdateError::ManifestInvalid {
                line: 1,
                rule: "held payload manifest digest changed after verification",
            });
        }
        transaction.commit(&staged.version)?;
        drop(held);
        drop(published);
        drop(destination);
        Ok(SwitchOutcome {
            installed: staged.version.clone(),
            previous,
        })
    }

    /// Return the pointer to the newest installed version older than the current one.
    ///
    /// The version being left is kept on disk and stays runnable. The retained
    /// previous payload is re-read and verified under [`VerificationPolicy::release`]
    /// immediately before the pointer moves; a missing pin, missing signature,
    /// invalid signature or changed bytes refuses the rollback and leaves the
    /// current pointer untouched.
    pub fn rollback_to_previous(&self) -> Result<SwitchOutcome, UpdateError> {
        self.rollback_to_previous_with_policy(&VerificationPolicy::release())
    }

    /// Return to the previous version under an explicit verification policy.
    ///
    /// Development fixtures that were installed unsigned can pass
    /// [`VerificationPolicy::development_unsigned`]. Every other guard (version
    /// identity, manifest/version match, declared file sizes and digests, reparse
    /// points and ancestor layout checks) is the same as
    /// [`Self::rollback_to_previous`].
    pub fn rollback_to_previous_with_policy(
        &self,
        policy: &VerificationPolicy,
    ) -> Result<SwitchOutcome, UpdateError> {
        // A known unavailable rollback must not leave a retained transaction
        // that blocks future updates. Recheck the decision after acquiring it.
        let advisory_current = self
            .current_version()?
            .ok_or(UpdateError::NoCurrentVersion)?;
        if !self
            .installed_versions()?
            .iter()
            .any(|version| version < &advisory_current)
        {
            return Err(UpdateError::NoPreviousVersion);
        }
        // Decision lock before reading the authoritative current version.
        let transaction = pointer::begin_pointer_entry(&self.root)?;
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
        let version_guard =
            stet_v2_store::publication::admit_read_directory(&payload).map_err(|error| {
                crate::fsutil::publication_error(error, "admit the retained version directory")
            })?;
        // The default release policy cannot be reconstructed or downgraded here;
        // the caller's exact policy verifies the held manifest and bytes.
        let held = open_and_verify_payload(&version_guard, &previous, None, policy)?;
        transaction.commit(&previous)?;
        drop(held);
        drop(version_guard);
        Ok(SwitchOutcome {
            installed: previous,
            previous: Some(current),
        })
    }

    /// Report what an interrupted update left behind, without deleting anything.
    ///
    /// A retained `current.new` entry is reported from no-follow metadata. It is
    /// never opened, moved or changed: the owner decides whether to inspect or
    /// move it aside after confirming no updater is running. A missing entry is
    /// reported as `None`; any other inspection failure is returned as an error.
    pub fn recover(&self) -> Result<RecoveryReport, UpdateError> {
        let current = self.current_version()?;
        let installed = self.installed_versions()?;
        let pointer_partial = self.pointer_partial()?;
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
            pointer_partial,
            note: "Recovery reports leftovers and keeps every folder and retained current.new entry: a version folder is never deleted by an update or a rollback.",
        })
    }

    /// Inspect the exclusive pointer staging name without following or changing it.
    fn pointer_partial(&self) -> Result<Option<PointerPartial>, UpdateError> {
        let path = pointer::pointer_temp_path(&self.root);
        let metadata = match link_metadata(&path, "inspect the retained pointer partial") {
            Ok(metadata) => metadata,
            Err(UpdateError::PathUnavailable { source, .. })
                if source.kind() == std::io::ErrorKind::NotFound =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        let kind = if crate::fsutil::is_reparse_point(&metadata) {
            PointerPartialKind::LinkOrReparsePoint
        } else if metadata.is_file() {
            PointerPartialKind::OrdinaryFile
        } else if metadata.is_dir() {
            PointerPartialKind::Directory
        } else {
            PointerPartialKind::Other
        };
        let bytes = match kind {
            PointerPartialKind::OrdinaryFile => Some(metadata.len()),
            _ => None,
        };
        Ok(Some(PointerPartial { path, kind, bytes }))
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
        self.policy = None;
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
        self.policy = Some(*policy);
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
