//! macOS update orchestration.
//!
//! The application checks the latest GitHub release for a `Stet-macos-update.zip`
//! asset, downloads it over HTTPS from the release hosts, verifies the archive's
//! Ed25519-signed payload manifest under the compile-time pinned public key,
//! extracts it with the bounded ZIP extractor, checks the bundle's ad-hoc/Developer
//! ID code signature, and atomically swaps the verified `Stet.app` with the
//! installed bundle. The previous bundle is retained as a rollback copy.
//!
//! A release archive contains:
//! ```text
//! Stet.app/Contents/...
//! stet-update-manifest.txt
//! stet-update-signature.txt
//! ```
//! The signature authenticates every file, length and SHA-256 in the manifest.
//! It does not replace Developer ID signing/notarization for Gatekeeper; an
//! ad-hoc signed app can still be updated because the manifest is the trust
//! anchor, and macOS will require Accessibility to be granted again because the
//! ad-hoc CDHash changes.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::ffi::CString;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use stet_v2_update::archive::{self, CompressionMethod};
use stet_v2_update::extract::ExtractionPolicy;
use stet_v2_update::inflate;
use stet_v2_update::manifest::{MANIFEST_FILE_NAME, PayloadManifest};
use stet_v2_update::verify::{SignatureStatus, VerificationPolicy, verify_payload};
use stet_v2_update::version::Version;

const BUNDLE_IDENTIFIER: &str = "local.stet.v2.development";
const BUNDLE_EXECUTABLE: &str = "stet-v2-desktop";
const BUNDLE_NAME: &str = "Stet.app";
const UPDATE_ASSET: &str = "Stet-macos-update.zip";
const LATEST_UPDATE_URL: &str =
    "https://github.com/AmrZriek/Stet/releases/latest/download/Stet-macos-update.zip";
const MAX_DOWNLOAD_BYTES: u64 = 128 * 1024 * 1024;
const MAX_LOCAL_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
const USER_AGENT: &str = concat!("Stet/", env!("CARGO_PKG_VERSION"), " (macOS updater)");
const RELAUNCH_SCRIPT: &str = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done
if /usr/bin/codesign -dv --verbose=4 "$2" 2>&1 | /usr/bin/grep -q '^Signature=adhoc$'; then
  /usr/bin/tccutil reset Accessibility "$3" >/dev/null 2>&1 || true
fi
/usr/bin/open -n "$2"
"#;

static UNIQUE_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
struct AvailableUpdate {
    version: Version,
    url: String,
    bytes: Option<u64>,
}

#[derive(Clone, Debug)]
struct StagedMacUpdate {
    version: Version,
    staging_dir: PathBuf,
    payload_dir: PathBuf,
    bundle_path: PathBuf,
}

#[derive(Clone, Debug)]
struct BackupInfo {
    version: Version,
    app_path: PathBuf,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct UpdateRecord {
    #[serde(default)]
    schema: u32,
    #[serde(default)]
    installed_version: Option<String>,
    #[serde(default)]
    backup_version: Option<String>,
    #[serde(default)]
    backup_path: Option<String>,
    #[serde(default)]
    staged_version: Option<String>,
    #[serde(default)]
    staged_dir: Option<String>,
    #[serde(default)]
    staged_signature: Option<String>,
    #[serde(default)]
    pending: Option<PendingSwap>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PendingSwap {
    new_version: String,
    old_version: String,
    temp_path: String,
    fallback_temp_path: String,
    backup_path: String,
}

/// A network check for the latest macOS update archive.
pub struct CheckJob {
    running: String,
}

/// Outcome of checking the latest GitHub release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckResult {
    Available { version: Version, url: String },
    UpToDate { latest: Version },
    NotPublished,
}

/// Work item for downloading (when needed), verifying and installing an update.
#[derive(Clone)]
pub struct InstallJob {
    updates_dir: PathBuf,
    app_path: PathBuf,
    installed: Version,
    staged: Option<StagedMacUpdate>,
    available: Option<AvailableUpdate>,
    policy: VerificationPolicy,
}

/// A verified update published to the app path, ready for restart.
pub struct SwapReport {
    record: UpdateRecord,
    installed: Version,
    backup: BackupInfo,
    signature: String,
}

/// A failed install; a verified staged copy is retained when one exists so the
/// owner can retry after fixing the local problem (for example, a read-only
/// application folder).
pub struct InstallFailure {
    message: String,
    staged: Option<StagedMacUpdate>,
    signature: Option<String>,
}

impl InstallFailure {
    /// Failure used when the blocking update worker stops before reporting.
    pub fn worker_failed(message: impl Into<String>) -> InstallFailure {
        InstallFailure {
            message: message.into(),
            staged: None,
            signature: None,
        }
    }
}

pub struct UpdateState {
    updates_dir: PathBuf,
    app_path: Option<PathBuf>,
    running: String,
    installed: Option<Version>,
    available: Option<AvailableUpdate>,
    staged: Option<StagedMacUpdate>,
    backup: Option<BackupInfo>,
    pending: Vec<String>,
    interrupted: Vec<String>,
    pointer_partial: Option<String>,
    signature: String,
    error: Option<String>,
    phase: String,
    policy: VerificationPolicy,
    recovered: bool,
    record: UpdateRecord,
}

impl UpdateState {
    /// Production entry point. `profile_root` is the per-user data root; update
    /// staging and rollback copies live under `<profile_root>/updates` and the
    /// installed bundle is derived from the running executable.
    pub fn open(profile_root: impl Into<PathBuf>) -> UpdateState {
        let updates_dir = profile_root.into().join("updates");
        let app_path = current_app_bundle();
        let running = app_path
            .as_deref()
            .and_then(bundle_version)
            .map(|version| version.as_str().to_owned())
            .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned());
        Self::open_with(
            updates_dir,
            app_path,
            running,
            VerificationPolicy::release(),
        )
    }

    fn open_with(
        updates_dir: PathBuf,
        app_path: Option<PathBuf>,
        running: String,
        policy: VerificationPolicy,
    ) -> UpdateState {
        let mut state = UpdateState {
            updates_dir,
            app_path,
            running,
            installed: None,
            available: None,
            staged: None,
            backup: None,
            pending: Vec::new(),
            interrupted: Vec::new(),
            pointer_partial: None,
            signature: "unknown".into(),
            error: None,
            phase: "idle".into(),
            policy,
            recovered: false,
            record: UpdateRecord {
                schema: 1,
                ..UpdateRecord::default()
            },
        };
        state.load_persisted();
        state.refresh();
        state
    }

    fn load_persisted(&mut self) {
        self.record = read_record(&self.updates_dir);
        self.record.schema = 1;
        self.staged = self
            .record
            .staged_version
            .as_deref()
            .and_then(|text| Version::parse(text).ok())
            .and_then(|version| {
                let staging_dir = PathBuf::from(self.record.staged_dir.as_deref()?);
                let payload_dir = staging_dir.join("payload");
                let bundle_path = payload_dir.join(BUNDLE_NAME);
                (payload_dir.is_dir() && bundle_path.is_dir()).then_some(StagedMacUpdate {
                    version,
                    staging_dir,
                    payload_dir,
                    bundle_path,
                })
            });
        self.signature = if self.staged.is_some() {
            self.record
                .staged_signature
                .clone()
                .unwrap_or_else(|| "unknown".into())
        } else {
            "unknown".into()
        };
        self.backup = self
            .record
            .backup_version
            .as_deref()
            .and_then(|text| Version::parse(text).ok())
            .and_then(|version| {
                let app_path = PathBuf::from(self.record.backup_path.as_deref()?);
                app_path
                    .is_dir()
                    .then_some(BackupInfo { version, app_path })
            });
        self.scan_staging();
    }

    fn scan_staging(&mut self) {
        let mut leftovers = Vec::new();
        let current = self
            .staged
            .as_ref()
            .and_then(|staged| staged.staging_dir.file_name())
            .and_then(|name| name.to_str())
            .map(str::to_owned);
        if let Ok(entries) = std::fs::read_dir(self.updates_dir.join("staged")) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if current.as_deref() == Some(name.as_str()) {
                    continue;
                }
                if entry.path().is_dir() {
                    leftovers.push(name);
                }
            }
        }
        leftovers.sort();
        self.interrupted = leftovers.clone();
        self.pending = leftovers;
    }

    fn refresh(&mut self) {
        self.installed = self.app_path.as_deref().and_then(bundle_version);
        if self.app_path.is_none() {
            self.installed = None;
            self.phase = "unavailable".into();
            self.error = Some(
                "Updates are available only when Stet runs from its .app bundle; this build is not installed."
                    .into(),
            );
            return;
        }
        if !self.recovered {
            let _ = self.recover_inner();
            self.recovered = true;
        } else {
            self.installed = self.app_path.as_deref().and_then(bundle_version);
        }
        self.phase = self.computed_phase();
    }

    fn computed_phase(&self) -> String {
        if self.app_path.is_none() || self.installed.is_none() {
            return "unavailable".into();
        }
        let restart_required = match (self.installed.as_ref(), Version::parse(&self.running).ok()) {
            (Some(installed), Some(running)) => *installed != running,
            _ => false,
        };
        if restart_required {
            "restart-required".into()
        } else if self.staged.is_some() {
            "staged".into()
        } else if self.available.is_some() {
            "available".into()
        } else {
            "idle".into()
        }
    }

    fn require_app_path(&self) -> Result<&Path, String> {
        self.app_path
            .as_deref()
            .ok_or_else(|| "This build has no installed .app bundle.".to_owned())
    }

    fn current_version(&self) -> Result<Version, String> {
        self.installed
            .clone()
            .or_else(|| Version::parse(&self.running).ok())
            .ok_or_else(|| "The installed Stet version is not readable.".to_owned())
    }

    pub fn trust_available(&self) -> bool {
        self.policy.trusted_key().is_some()
    }

    /// Begin a non-blocking release check. The returned job is safe to run on a
    /// blocking worker while the UI keeps rendering.
    pub fn begin_check(&mut self) -> CheckJob {
        self.available = None;
        self.error = None;
        self.phase = "checking".into();
        CheckJob {
            running: self.running.clone(),
        }
    }

    /// Apply a completed check. A network or feed failure is stored on the state
    /// for the About surface; it is never reported as "up to date".
    pub fn finish_check(&mut self, result: Result<CheckResult, String>) {
        match result {
            Ok(CheckResult::Available { version, url }) => {
                let bytes = None;
                self.available = Some(AvailableUpdate {
                    version: version.clone(),
                    url,
                    bytes,
                });
                self.error = None;
                self.phase = "available".into();
            }
            Ok(CheckResult::UpToDate { .. }) => {
                self.available = None;
                self.error = None;
                self.phase = "up-to-date".into();
            }
            Ok(CheckResult::NotPublished) => {
                self.available = None;
                self.error = None;
                self.phase = "not-published".into();
            }
            Err(error) => {
                self.available = None;
                self.error = Some(error);
                self.phase = self.computed_phase();
            }
        }
    }

    /// Synchronous check used by the shared action surface; the Tauri command
    /// runs `begin_check` / `check_latest` / `finish_check` on a worker instead.
    pub fn check(&mut self) -> Result<(), String> {
        if matches!(
            self.phase.as_str(),
            "downloading" | "installing" | "restarting" | "checking"
        ) {
            return Err("An update operation is already in progress.".into());
        }
        if self.app_path.is_none() {
            self.available = None;
            self.phase = "unavailable".into();
            self.error = Some(
                "Updates are available only when Stet runs from its .app bundle; this build is not installed."
                    .into(),
            );
            return Ok(());
        }
        let job = self.begin_check();
        let result = check_latest(&job);
        self.finish_check(result);
        Ok(())
    }

    /// Verify and stage a local update archive. Never switches the app bundle.
    pub fn stage(&mut self, archive_path: &Path) -> Result<(), String> {
        if matches!(
            self.phase.as_str(),
            "downloading" | "installing" | "restarting" | "checking"
        ) {
            return Err(
                "Wait for the current update operation to finish before staging an archive.".into(),
            );
        }
        let result = (|| -> Result<(StagedMacUpdate, String), String> {
            let current = self.current_version()?;
            let bytes = read_bounded(archive_path, MAX_LOCAL_ARCHIVE_BYTES)?;
            stage_archive_bytes(&self.updates_dir, &current, &self.policy, &bytes)
        })();
        match result {
            Ok((staged, signature)) => {
                self.signature = signature.clone();
                self.record.staged_version = Some(staged.version.as_str().to_owned());
                self.record.staged_dir = Some(staged.staging_dir.display().to_string());
                self.record.staged_signature = Some(signature);
                self.staged = Some(staged);
                self.error = None;
                self.phase = "staged".into();
                if let Err(error) = save_record(&self.updates_dir, &self.record) {
                    self.error = Some(error.clone());
                    return Err(error);
                }
                self.scan_staging();
                Ok(())
            }
            Err(error) => {
                self.error = Some(error.clone());
                self.phase = self.computed_phase();
                Err(error)
            }
        }
    }

    /// Prepare an install. A verified staged payload installs from disk; an
    /// available release is downloaded and verified first. The network and file
    /// work happen in [`run_install_job`] on a blocking worker.
    pub fn begin_install(&mut self) -> Result<InstallJob, String> {
        if matches!(
            self.phase.as_str(),
            "checking" | "downloading" | "installing" | "restarting"
        ) {
            return Err("An update operation is already in progress.".into());
        }
        if matches!(
            self.installed.as_ref().zip(Version::parse(&self.running).ok()),
            Some((installed, running)) if *installed != running
        ) {
            return Err(
                "Restart Stet or roll back the installed version before installing another update."
                    .into(),
            );
        }
        let app_path = self.require_app_path()?.to_path_buf();
        let installed = self.current_version()?;
        let job = InstallJob {
            updates_dir: self.updates_dir.clone(),
            app_path,
            installed,
            staged: self.staged.clone(),
            available: self.available.clone(),
            policy: self.policy,
        };
        if job.staged.is_none() && job.available.is_none() {
            return Err(
                "No verified update is ready. Check for updates or stage a local archive first."
                    .into(),
            );
        }
        self.error = None;
        self.phase = if job.staged.is_some() {
            "installing".into()
        } else {
            "downloading".into()
        };
        Ok(job)
    }

    /// Apply the outcome of [`run_install_job`].
    pub fn finish_install(&mut self, job: InstallJob, result: Result<SwapReport, InstallFailure>) {
        let InstallJob {
            staged: job_staged,
            available: job_available,
            ..
        } = job;
        match result {
            Ok(report) => {
                self.record = report.record;
                self.installed = Some(report.installed);
                self.backup = Some(report.backup);
                self.staged = None;
                self.available = None;
                self.signature = report.signature;
                self.error = None;
                self.phase = "restart-required".into();
                self.scan_staging();
            }
            Err(failure) => {
                self.error = Some(failure.message);
                if let Some(staged) = failure.staged {
                    if let Some(signature) = failure.signature {
                        self.signature = signature.clone();
                        self.record.staged_signature = Some(signature);
                    }
                    self.record.staged_version = Some(staged.version.as_str().to_owned());
                    self.record.staged_dir = Some(staged.staging_dir.display().to_string());
                    self.staged = Some(staged);
                    let _ = save_record(&self.updates_dir, &self.record);
                    self.phase = "staged".into();
                } else {
                    self.staged = job_staged;
                    self.available = job_available;
                    self.phase = if self.staged.is_some() {
                        "staged".into()
                    } else if self.available.is_some() {
                        "available".into()
                    } else {
                        "failed".into()
                    };
                }
            }
        }
    }

    /// Synchronous install convenience used by the shared action surface/tests.
    pub fn install(&mut self) -> Result<(), String> {
        let job = self.begin_install()?;
        let outcome = run_install_job(job.clone());
        let message = outcome
            .as_ref()
            .err()
            .map(|failure| failure.message.clone());
        self.finish_install(job, outcome);
        match message {
            Some(message) => Err(message),
            None => Ok(()),
        }
    }

    /// Roll back to the retained previous app bundle.
    pub fn rollback(&mut self) -> Result<(), String> {
        let result = self.rollback_inner();
        match &result {
            Ok(()) => {
                self.error = None;
                self.phase =
                    if self.installed.as_ref() == Version::parse(&self.running).ok().as_ref() {
                        "idle".into()
                    } else {
                        "restart-required".into()
                    };
            }
            Err(error) => {
                self.error = Some(error.clone());
                self.phase = self.computed_phase();
            }
        }
        result
    }

    fn rollback_inner(&mut self) -> Result<(), String> {
        let app_path = self.require_app_path()?.to_path_buf();
        let backup = self
            .backup
            .clone()
            .ok_or_else(|| "No previous Stet version is retained for rollback.".to_owned())?;
        validate_bundle(&backup.app_path, &backup.version)?;
        let current = self.current_version()?;
        let record = replace_app_with_bundle(
            &self.updates_dir,
            &app_path,
            &backup.app_path,
            &backup.version,
            &current,
            &self.record,
        )?;
        self.record = record;
        self.installed = Some(backup.version.clone());
        self.backup = Some(BackupInfo {
            version: current,
            app_path: PathBuf::from(self.record.backup_path.clone().unwrap_or_default()),
        });
        self.available = None;
        // The consumed backup is now the app bundle; keep the new previous
        // version copy and remove the duplicate backup source.
        if backup.app_path != app_path
            && backup
                .app_path
                .starts_with(self.updates_dir.join("rollback"))
        {
            let _ = std::fs::remove_dir_all(&backup.app_path);
        }
        Ok(())
    }

    pub fn recover(&mut self) -> Result<(), String> {
        self.recover_inner()
    }

    fn recover_inner(&mut self) -> Result<(), String> {
        let app_path = self.require_app_path()?.to_path_buf();
        self.record = read_record(&self.updates_dir);
        if let Some(pending) = self.record.pending.clone() {
            reconcile_pending(&self.updates_dir, &app_path, &pending)?;
            self.record = read_record(&self.updates_dir);
        }
        self.load_persisted_after_recover();
        Ok(())
    }

    fn load_persisted_after_recover(&mut self) {
        let available = self.available.clone();
        let error = self.error.clone();
        self.record = read_record(&self.updates_dir);
        self.record.schema = 1;
        self.installed = self.app_path.as_deref().and_then(bundle_version);
        self.staged = self
            .record
            .staged_version
            .as_deref()
            .and_then(|text| Version::parse(text).ok())
            .and_then(|version| {
                let staging_dir = PathBuf::from(self.record.staged_dir.as_deref()?);
                let payload_dir = staging_dir.join("payload");
                let bundle_path = payload_dir.join(BUNDLE_NAME);
                (payload_dir.is_dir() && bundle_path.is_dir()).then_some(StagedMacUpdate {
                    version,
                    staging_dir,
                    payload_dir,
                    bundle_path,
                })
            });
        self.signature = if self.staged.is_some() {
            self.record
                .staged_signature
                .clone()
                .unwrap_or_else(|| "unknown".into())
        } else {
            "unknown".into()
        };
        self.backup = self
            .record
            .backup_version
            .as_deref()
            .and_then(|text| Version::parse(text).ok())
            .and_then(|version| {
                let path = PathBuf::from(self.record.backup_path.as_deref()?);
                path.is_dir().then_some(BackupInfo {
                    version,
                    app_path: path,
                })
            });
        self.available = available;
        self.error = error;
        self.scan_staging();
        if self.phase != "up-to-date" && self.phase != "not-published" && self.phase != "checking" {
            self.phase = self.computed_phase();
        }
    }

    /// Spawn the detached relaunch script that waits for this process to exit,
    /// resets only an ad-hoc stale Accessibility grant, and opens the installed
    /// app again. The caller then quits normally so the profile lease releases.
    pub fn restart(&mut self) -> Result<u32, String> {
        let app_path = self.require_app_path()?.to_path_buf();
        let installed = self.current_version()?;
        let running = Version::parse(&self.running).map_err(|error| error.user_message())?;
        if installed == running {
            return Err("Stet is already running the installed version.".into());
        }
        if !app_path.is_dir() {
            return Err("The installed Stet.app is missing; nothing was restarted.".into());
        }
        validate_bundle(&app_path, &installed)?;
        let pid = std::process::id();
        let (program, arguments) = relaunch_command(pid, &app_path);
        let mut command = Command::new(&program);
        command
            .args(&arguments)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(target_os = "macos")]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        command
            .spawn()
            .map_err(|error| format!("The relaunch helper could not start: {error}"))?;
        self.phase = "restarting".into();
        Ok(pid)
    }

    pub fn view(&self) -> Value {
        let restart_required = match (self.installed.as_ref(), Version::parse(&self.running).ok()) {
            (Some(installed), Some(running)) => *installed != running,
            _ => false,
        };
        let busy = matches!(
            self.phase.as_str(),
            "checking" | "downloading" | "installing" | "restarting"
        );
        json!({
            "phase": self.phase,
            "currentVersion": self.running,
            "installedVersion": self.installed.as_ref().map(Version::as_str),
            "availableVersion": self.available.as_ref().map(|update| update.version.as_str()),
            "stagedVersion": self.staged.as_ref().map(|staged| staged.version.as_str()),
            "signatureStatus": self.signature,
            "trustAvailable": self.policy.trusted_key().is_some(),
            "canRollback": self.backup.is_some(),
            "error": self.error,
            "busy": busy,
            "pendingStaging": self.pending,
            "interruptedStaging": self.interrupted,
            "pointerPartial": self.pointer_partial,
            "restartRequired": restart_required,
        })
    }
}

// ---------------------------------------------------------------------------
// Network checks and downloads
// ---------------------------------------------------------------------------

/// Query the latest GitHub release for the macOS update asset. The version tag
/// redirect is parsed and checked against the running version before any asset
/// is downloaded; the signed manifest inside the archive is still the authority
/// for the version that gets installed.
pub fn check_latest(job: &CheckJob) -> Result<CheckResult, String> {
    let running = Version::parse(&job.running)
        .map_err(|_| "The running Stet version is not readable.".to_owned())?;
    let client = no_redirect_client()?;
    let response = client
        .head(LATEST_UPDATE_URL)
        .send()
        .map_err(|error| format!("Could not check for updates: {error}"))?;
    let status = response.status();
    if status.as_u16() == 404 {
        return Ok(CheckResult::NotPublished);
    }
    if !status.is_redirection() {
        return Err(format!(
            "Could not check for updates: the release URL returned HTTP {status}."
        ));
    }
    let location = response
        .headers()
        .get(reqwest::header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| {
            "Could not check for updates: the release redirect had no location.".to_owned()
        })?;
    let direct = reqwest::Url::parse(location).map_err(|_| {
        "Could not check for updates: the release redirect was not a valid URL.".to_owned()
    })?;
    let latest = parse_release_download_url(&direct)?;

    // Confirm the asset exists for that tag before offering an install button.
    let asset = follow_client()?;
    let response = asset
        .head(direct.as_str())
        .send()
        .map_err(|error| format!("Could not check for updates: {error}"))?;
    if response.status().as_u16() == 404 {
        return Ok(CheckResult::NotPublished);
    }
    if !response.status().is_success() {
        return Err(format!(
            "Could not check for updates: the update archive returned HTTP {}.",
            response.status()
        ));
    }
    if latest > running {
        Ok(CheckResult::Available {
            version: latest,
            url: direct.to_string(),
        })
    } else {
        Ok(CheckResult::UpToDate { latest })
    }
}

fn allowed_host(host: &str) -> bool {
    matches!(
        host,
        "github.com"
            | "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
            | "github-releases.githubusercontent.com"
    )
}

fn no_redirect_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| format!("The update HTTP client could not be created: {error}"))
}

fn follow_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(180))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 6 {
                return attempt.error("too many release redirects");
            }
            let url = attempt.url();
            match url.host_str() {
                Some(host) if url.scheme() == "https" && allowed_host(host) => attempt.follow(),
                _ => attempt.error("redirect left the trusted GitHub release hosts"),
            }
        }))
        .build()
        .map_err(|error| format!("The update HTTP client could not be created: {error}"))
}

/// Parse `https://github.com/AmrZriek/Stet/releases/download/<tag>/Stet-macos-update.zip`.
fn parse_release_download_url(url: &reqwest::Url) -> Result<Version, String> {
    if url.scheme() != "https" || url.host_str() != Some("github.com") {
        return Err(
            "Could not check for updates: the release redirect did not stay on github.com.".into(),
        );
    }
    let segments: Vec<&str> = url
        .path_segments()
        .map(|segments| segments.collect())
        .unwrap_or_default();
    if segments.len() != 6
        || segments[0] != "AmrZriek"
        || segments[1] != "Stet"
        || segments[2] != "releases"
        || segments[3] != "download"
        || segments[5] != UPDATE_ASSET
    {
        return Err(
            "Could not check for updates: the latest release does not redirect to the macOS update archive."
                .into(),
        );
    }
    let tag = segments[4]
        .strip_prefix('v')
        .or_else(|| segments[4].strip_prefix('V'))
        .unwrap_or(segments[4]);
    Version::parse(tag).map_err(|_| {
        "Could not check for updates: the latest release tag is not a semantic version.".to_owned()
    })
}

fn download_update(url: &str) -> Result<Vec<u8>, String> {
    let parsed =
        reqwest::Url::parse(url).map_err(|_| "The update download URL is not valid.".to_owned())?;
    if parsed.scheme() != "https" || parsed.host_str() != Some("github.com") {
        return Err("The update download URL is not a GitHub release URL.".into());
    }
    let client = follow_client()?;
    let mut response = client
        .get(parsed)
        .send()
        .map_err(|error| format!("The update could not be downloaded: {error}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "The update could not be downloaded: the server returned HTTP {}.",
            response.status()
        ));
    }
    if let Some(length) = response.content_length()
        && length > MAX_DOWNLOAD_BYTES
    {
        return Err("The update archive exceeds the supported size.".into());
    }
    let mut bytes = Vec::new();
    response
        .by_ref()
        .take(MAX_DOWNLOAD_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("The update could not be downloaded: {error}"))?;
    if bytes.len() as u64 > MAX_DOWNLOAD_BYTES {
        return Err("The update archive exceeds the supported size.".into());
    }
    if bytes.is_empty() {
        return Err("The update archive was empty.".into());
    }
    Ok(bytes)
}

// ---------------------------------------------------------------------------
// Verification, staging and atomic bundle replacement
// ---------------------------------------------------------------------------

fn stage_archive_bytes(
    updates_dir: &Path,
    current: &Version,
    policy: &VerificationPolicy,
    bytes: &[u8],
) -> Result<(StagedMacUpdate, String), String> {
    let manifest = read_manifest(bytes)?;
    let candidate = manifest.version().clone();
    if candidate <= *current {
        return Err(
            "The selected archive is not newer than the installed app; nothing was staged.".into(),
        );
    }
    let staged_root = updates_dir.join("staged");
    std::fs::create_dir_all(&staged_root)
        .map_err(|error| format!("The update staging folder could not be created: {error}"))?;
    let staging_dir = staged_root.join(format!("{}-{}", candidate.as_str(), unique_suffix()));
    let payload_dir = staging_dir.join("payload");
    std::fs::create_dir(&staging_dir)
        .map_err(|error| format!("The update staging folder could not be created: {error}"))?;
    stet_v2_update::extract::extract_archive(bytes, &payload_dir, &ExtractionPolicy::default())
        .map_err(|error| error.user_message())?;
    let manifest_path = payload_dir.join(MANIFEST_FILE_NAME);
    let extracted = PayloadManifest::read(&manifest_path).map_err(|error| error.user_message())?;
    if extracted.version() != &candidate {
        return Err("The extracted update manifest version changed; nothing was staged.".into());
    }
    let report =
        verify_payload(&payload_dir, &extracted, policy).map_err(|error| error.user_message())?;
    if !report.signature.is_signed() && policy.requires_signature() {
        return Err(
            "The update archive is not signed with a key this build trusts; nothing was staged."
                .into(),
        );
    }
    let bundle_path = payload_dir.join(BUNDLE_NAME);
    validate_bundle(&bundle_path, &candidate)?;
    let signature = signature_text(&report.signature);
    Ok((
        StagedMacUpdate {
            version: candidate,
            staging_dir,
            payload_dir,
            bundle_path,
        },
        signature,
    ))
}

/// Run the blocking part of an install: download when needed, verify and stage,
/// then atomically publish the verified app bundle.
pub fn run_install_job(job: InstallJob) -> Result<SwapReport, InstallFailure> {
    let InstallJob {
        updates_dir,
        app_path,
        installed,
        staged,
        available,
        policy,
    } = job;
    let (staged, signature) = if let Some(staged) = staged {
        let signature = staged_signature(&updates_dir, &staged);
        (staged, signature)
    } else {
        let Some(available) = available else {
            return Err(InstallFailure {
                message: "No update archive is available to install.".into(),
                staged: None,
                signature: None,
            });
        };
        let bytes = match download_update(&available.url) {
            Ok(bytes) => bytes,
            Err(message) => {
                return Err(InstallFailure {
                    message,
                    staged: None,
                    signature: None,
                });
            }
        };
        match stage_archive_bytes(&updates_dir, &installed, &policy, &bytes) {
            Ok(staged) => staged,
            Err(message) => {
                return Err(InstallFailure {
                    message,
                    staged: None,
                    signature: None,
                });
            }
        }
    };
    let result = install_staged_bundle(
        &updates_dir,
        &app_path,
        &installed,
        &staged,
        &signature,
        &policy,
    );
    match result {
        Ok(report) => Ok(report),
        Err(message) => Err(InstallFailure {
            message,
            staged: Some(staged),
            signature: Some(signature),
        }),
    }
}

fn staged_signature(updates_dir: &Path, staged: &StagedMacUpdate) -> String {
    let record = read_record(updates_dir);
    if record.staged_version.as_deref() == Some(staged.version.as_str())
        && let Some(signature) = record.staged_signature
    {
        return signature;
    }
    "verified-manifest".into()
}

fn install_staged_bundle(
    updates_dir: &Path,
    app_path: &Path,
    current: &Version,
    staged: &StagedMacUpdate,
    signature: &str,
    policy: &VerificationPolicy,
) -> Result<SwapReport, String> {
    if staged.version <= *current {
        return Err(
            "The staged update is not newer than the installed app; nothing was installed.".into(),
        );
    }
    // Re-verify the entire staged payload immediately before publication. A
    // file changed while staged is refused here even though it verified earlier.
    let manifest_path = staged.payload_dir.join(MANIFEST_FILE_NAME);
    let manifest = PayloadManifest::read(&manifest_path).map_err(|error| error.user_message())?;
    let report = verify_payload(&staged.payload_dir, &manifest, policy)
        .map_err(|error| error.user_message())?;
    if report.version != staged.version {
        return Err("The staged payload manifest version changed; nothing was installed.".into());
    }
    if !report.signature.is_signed() && policy.requires_signature() {
        return Err(
            "The staged update is not signed with a trusted key; nothing was installed.".into(),
        );
    }
    validate_bundle(&staged.bundle_path, &staged.version)?;
    let record = replace_app_with_bundle(
        updates_dir,
        app_path,
        &staged.bundle_path,
        &staged.version,
        current,
        &read_record(updates_dir),
    )?;
    let backup_path = record
        .backup_path
        .as_deref()
        .map(PathBuf::from)
        .ok_or_else(|| "The rollback copy path was not recorded.".to_owned())?;
    // The verified source payload is no longer needed after a successful swap.
    if staged.staging_dir.starts_with(updates_dir.join("staged")) {
        let _ = std::fs::remove_dir_all(&staged.staging_dir);
    }
    Ok(SwapReport {
        record,
        installed: staged.version.clone(),
        backup: BackupInfo {
            version: current.clone(),
            app_path: backup_path,
        },
        signature: signature.to_owned(),
    })
}

/// Copy `source_app` (already verified) beside the installed app, atomically swap
/// it into place, check the published bundle, and retain the previous bundle as
/// the rollback copy. Both an interrupted swap (`pending`) and a failed
/// post-swap check are routed through rollback rather than leaving a half state.
fn replace_app_with_bundle(
    updates_dir: &Path,
    app_path: &Path,
    source_app: &Path,
    new_version: &Version,
    old_version: &Version,
    base_record: &UpdateRecord,
) -> Result<UpdateRecord, String> {
    validate_bundle(source_app, new_version)?;
    let parent = app_path
        .parent()
        .ok_or_else(|| "The installed Stet.app has no parent folder.".to_owned())?;
    if !app_path.is_dir() {
        return Err("The installed Stet.app is missing; nothing was replaced.".to_owned());
    }
    std::fs::create_dir_all(updates_dir.join("rollback"))
        .map_err(|error| format!("The update storage folder could not be created: {error}"))?;
    let nonce = unique_suffix();
    let new_sibling = parent.join(format!(".Stet.app.new-{nonce}"));
    let old_sibling = parent.join(format!(".Stet.app.old-{nonce}"));
    let backup_path = updates_dir
        .join("rollback")
        .join(format!("{}-{nonce}", old_version.as_str()))
        .join(BUNDLE_NAME);

    copy_bundle(source_app, &new_sibling)?;
    if let Err(error) = validate_bundle(&new_sibling, new_version) {
        let _ = std::fs::remove_dir_all(&new_sibling);
        return Err(error);
    }

    let mut pending_record = base_record.clone();
    pending_record.schema = 1;
    pending_record.pending = Some(PendingSwap {
        new_version: new_version.as_str().to_owned(),
        old_version: old_version.as_str().to_owned(),
        temp_path: new_sibling.display().to_string(),
        fallback_temp_path: old_sibling.display().to_string(),
        backup_path: backup_path.display().to_string(),
    });
    if let Err(error) = save_record(updates_dir, &pending_record) {
        let _ = std::fs::remove_dir_all(&new_sibling);
        return Err(error);
    }

    let old_location = match swap_into_app(app_path, &new_sibling, &old_sibling) {
        Ok(location) => location,
        Err(error) => {
            let _ = std::fs::remove_dir_all(&new_sibling);
            let mut cleared = base_record.clone();
            cleared.pending = None;
            let _ = save_record(updates_dir, &cleared);
            return Err(error);
        }
    };
    if let Err(error) = validate_bundle(app_path, new_version) {
        let _ = restore_previous_app(app_path, &old_location);
        let mut cleared = base_record.clone();
        cleared.pending = None;
        let _ = save_record(updates_dir, &cleared);
        return Err(format!(
            "The replaced app did not validate ({error}); the previous version was restored."
        ));
    }
    let backup_location = match move_app_dir(&old_location, &backup_path) {
        Ok(()) => backup_path,
        Err(_) => old_location,
    };
    let mut record = base_record.clone();
    record.schema = 1;
    record.installed_version = Some(new_version.as_str().to_owned());
    record.backup_version = Some(old_version.as_str().to_owned());
    record.backup_path = Some(backup_location.display().to_string());
    record.staged_version = None;
    record.staged_dir = None;
    record.staged_signature = None;
    record.pending = None;
    if let Err(error) = save_record(updates_dir, &record) {
        return Err(format!(
            "Stet {new_version} was installed, but the update record could not be saved: {error}"
        ));
    }
    Ok(record)
}

fn restore_previous_app(app_path: &Path, old_location: &Path) -> Result<(), String> {
    if !old_location.is_dir() {
        return Err("The previous app bundle is missing.".into());
    }
    match atomic_swap(old_location, app_path) {
        Ok(true) => Ok(()),
        Ok(false) | Err(_) => {
            let parent = app_path
                .parent()
                .ok_or_else(|| "The installed Stet.app has no parent folder.".to_owned())?;
            let failed = parent.join(format!(".Stet.app.failed-{}", unique_suffix()));
            std::fs::rename(app_path, &failed)
                .map_err(|error| format!("The rejected app could not be moved aside: {error}"))?;
            if let Err(error) = std::fs::rename(old_location, app_path) {
                let _ = std::fs::rename(&failed, app_path);
                return Err(format!("The previous app could not be restored: {error}"));
            }
            let _ = std::fs::remove_dir_all(&failed);
            Ok(())
        }
    }
}

fn swap_into_app(
    app_path: &Path,
    new_sibling: &Path,
    old_sibling: &Path,
) -> Result<PathBuf, String> {
    match atomic_swap(new_sibling, app_path) {
        Ok(true) => Ok(new_sibling.to_path_buf()),
        Ok(false) | Err(_) => {
            std::fs::rename(app_path, old_sibling).map_err(|error| {
                format!("The installed Stet.app could not be moved aside: {error}")
            })?;
            if let Err(error) = std::fs::rename(new_sibling, app_path) {
                let _ = std::fs::rename(old_sibling, app_path);
                return Err(format!(
                    "The verified update could not be moved into place: {error}"
                ));
            }
            Ok(old_sibling.to_path_buf())
        }
    }
}

/// Atomic directory exchange via `renamex_np(RENAME_SWAP)`. Returns `Ok(false)`
/// when the filesystem does not support an exchange so the caller can use the
/// checked two-rename fallback.
fn atomic_swap(first: &Path, second: &Path) -> Result<bool, String> {
    let first_c = CString::new(first.as_os_str().as_bytes())
        .map_err(|_| "The update path contains a NUL byte.".to_owned())?;
    let second_c = CString::new(second.as_os_str().as_bytes())
        .map_err(|_| "The update path contains a NUL byte.".to_owned())?;
    let result =
        unsafe { libc::renamex_np(first_c.as_ptr(), second_c.as_ptr(), libc::RENAME_SWAP) };
    if result == 0 {
        return Ok(true);
    }
    let code = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
    if [libc::ENOTSUP, libc::EOPNOTSUPP, libc::EINVAL, libc::EXDEV].contains(&code) {
        Ok(false)
    } else {
        Err(format!(
            "The app bundle could not be swapped atomically: {}",
            std::io::Error::from_raw_os_error(code)
        ))
    }
}

fn reconcile_pending(
    updates_dir: &Path,
    app_path: &Path,
    pending: &PendingSwap,
) -> Result<(), String> {
    let Ok(new_version) = Version::parse(&pending.new_version) else {
        return Ok(());
    };
    let Ok(old_version) = Version::parse(&pending.old_version) else {
        return Ok(());
    };
    let current = bundle_version(app_path);
    let backup_path = PathBuf::from(&pending.backup_path);
    let temp_candidates = [
        PathBuf::from(&pending.temp_path),
        PathBuf::from(&pending.fallback_temp_path),
    ];
    let mut record = read_record(updates_dir);
    if current.as_ref() == Some(&new_version) {
        // The swap completed. Finish retaining the old bundle as the rollback copy.
        if !backup_path.is_dir()
            && let Some(old_location) = temp_candidates
                .iter()
                .find(|path| bundle_version(path).as_ref() == Some(&old_version))
        {
            let _ = move_app_dir(old_location, &backup_path);
        }
        if backup_path.is_dir() {
            record.backup_version = Some(old_version.as_str().to_owned());
            record.backup_path = Some(backup_path.display().to_string());
        }
        record.installed_version = Some(new_version.as_str().to_owned());
        record.staged_version = None;
        record.staged_dir = None;
        record.staged_signature = None;
        record.pending = None;
        return save_record(updates_dir, &record);
    }
    if current.as_ref() == Some(&old_version) {
        // The swap never happened. If the verified new bundle is still beside
        // the app, finish the interrupted update; otherwise just clear the intent.
        if let Some(new_location) = temp_candidates
            .iter()
            .find(|path| bundle_version(path).as_ref() == Some(&new_version))
            && validate_bundle(new_location, &new_version).is_ok()
        {
            let old_sibling = PathBuf::from(&pending.fallback_temp_path);
            let source = new_location.clone();
            let nonce = unique_suffix();
            let work_source = if source == old_sibling {
                let copy = app_path
                    .parent()
                    .unwrap_or_else(|| Path::new("/tmp"))
                    .join(format!(".Stet.app.recover-{nonce}"));
                copy_bundle(&source, &copy)?;
                let _ = std::fs::remove_dir_all(&source);
                copy
            } else {
                source
            };
            if let Ok(old_location) = swap_into_app(app_path, &work_source, &old_sibling) {
                if validate_bundle(app_path, &new_version).is_ok() {
                    let backup_location = match move_app_dir(&old_location, &backup_path) {
                        Ok(()) => backup_path,
                        Err(_) => old_location,
                    };
                    record.installed_version = Some(new_version.as_str().to_owned());
                    record.backup_version = Some(old_version.as_str().to_owned());
                    record.backup_path = Some(backup_location.display().to_string());
                    record.staged_version = None;
                    record.staged_dir = None;
                    record.staged_signature = None;
                    record.pending = None;
                    return save_record(updates_dir, &record);
                }
                let _ = restore_previous_app(app_path, &old_location);
            }
        }
    }
    record.pending = None;
    save_record(updates_dir, &record)
}

// ---------------------------------------------------------------------------
// Bundle helpers
// ---------------------------------------------------------------------------

fn current_app_bundle() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let macos = executable.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    (bundle.extension().and_then(|ext| ext.to_str()) == Some("app")
        && bundle.join("Contents").join("Info.plist").is_file())
    .then(|| bundle.to_path_buf())
}

fn bundle_version(app: &Path) -> Option<Version> {
    let info = plist::Value::from_file(app.join("Contents").join("Info.plist")).ok()?;
    let dict = info.as_dictionary()?;
    let text = dict.get("CFBundleShortVersionString")?.as_string()?;
    Version::parse(text).ok()
}

fn validate_bundle(app: &Path, expected: &Version) -> Result<(), String> {
    let metadata = std::fs::symlink_metadata(app)
        .map_err(|_| format!("The update does not contain {BUNDLE_NAME}."))?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(format!(
            "The update's {BUNDLE_NAME} is not an ordinary app bundle."
        ));
    }
    let info_path = app.join("Contents").join("Info.plist");
    let info = plist::Value::from_file(&info_path).map_err(|error| {
        format!("The update's {BUNDLE_NAME} has no readable Info.plist: {error}")
    })?;
    let dict = info
        .as_dictionary()
        .ok_or_else(|| format!("The update's {BUNDLE_NAME} Info.plist is not a dictionary."))?;
    let string = |key: &str| dict.get(key).and_then(|value| value.as_string());
    if string("CFBundleIdentifier") != Some(BUNDLE_IDENTIFIER) {
        return Err(format!(
            "The update's bundle identifier does not match {BUNDLE_IDENTIFIER}; nothing was staged."
        ));
    }
    if string("CFBundleExecutable") != Some(BUNDLE_EXECUTABLE) {
        return Err("The update's bundle executable name is not stet-v2-desktop.".into());
    }
    if string("CFBundlePackageType") != Some("APPL") {
        return Err("The update is not an APPL bundle.".into());
    }
    if string("CFBundleShortVersionString") != Some(expected.as_str()) {
        return Err(format!(
            "The update's Info.plist version does not match the signed manifest version {expected}."
        ));
    }
    let executable = app.join("Contents").join("MacOS").join(BUNDLE_EXECUTABLE);
    let metadata = std::fs::symlink_metadata(&executable)
        .map_err(|_| "The update bundle has no stet-v2-desktop executable.".to_owned())?;
    if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
        return Err("The update bundle's stet-v2-desktop is not an executable file.".into());
    }
    let output = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict", "--verbose=2"])
        .arg(app)
        .output()
        .map_err(|error| format!("codesign could not be run: {error}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        let detail = detail
            .lines()
            .next()
            .unwrap_or("codesign verification failed");
        return Err(format!(
            "The update's Stet.app code signature did not verify: {detail}"
        ));
    }
    Ok(())
}

fn copy_bundle(source: &Path, destination: &Path) -> Result<(), String> {
    if destination.exists() {
        return Err("A temporary update folder already exists; nothing was overwritten.".into());
    }
    let output = Command::new("/usr/bin/ditto")
        .arg(source)
        .arg(destination)
        .output()
        .map_err(|error| format!("The app bundle could not be copied: {error}"))?;
    if !output.status.success() {
        let _ = std::fs::remove_dir_all(destination);
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "The app bundle could not be copied: {}",
            detail.trim()
        ));
    }
    Ok(())
}

fn move_app_dir(source: &Path, destination: &Path) -> Result<(), String> {
    if destination.exists() {
        return Err("The rollback copy destination already exists.".into());
    }
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("The rollback folder could not be created: {error}"))?;
    }
    match std::fs::rename(source, destination) {
        Ok(()) => Ok(()),
        Err(error) if error.raw_os_error() == Some(libc::EXDEV) => {
            copy_bundle(source, destination)?;
            let _ = std::fs::remove_dir_all(source);
            Ok(())
        }
        Err(error) => Err(format!(
            "The previous bundle could not be retained: {error}"
        )),
    }
}

fn relaunch_command(pid: u32, app_path: &Path) -> (String, Vec<String>) {
    (
        "/bin/sh".into(),
        vec![
            "-c".into(),
            RELAUNCH_SCRIPT.into(),
            "stet-update-relaunch".into(),
            pid.to_string(),
            app_path.display().to_string(),
            BUNDLE_IDENTIFIER.into(),
        ],
    )
}

// ---------------------------------------------------------------------------
// Persistent record and archive helpers
// ---------------------------------------------------------------------------

fn record_path(updates_dir: &Path) -> PathBuf {
    updates_dir.join("state.json")
}

fn read_record(updates_dir: &Path) -> UpdateRecord {
    std::fs::read(record_path(updates_dir))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<UpdateRecord>(&bytes).ok())
        .filter(|record| record.schema == 1)
        .unwrap_or_else(|| UpdateRecord {
            schema: 1,
            ..UpdateRecord::default()
        })
}

fn save_record(updates_dir: &Path, record: &UpdateRecord) -> Result<(), String> {
    std::fs::create_dir_all(updates_dir)
        .map_err(|error| format!("The update storage folder could not be created: {error}"))?;
    let path = record_path(updates_dir);
    let temporary = updates_dir.join(format!(".state-{}.tmp", unique_suffix()));
    let bytes = serde_json::to_vec_pretty(record)
        .map_err(|error| format!("The update record could not be encoded: {error}"))?;
    std::fs::write(&temporary, bytes)
        .map_err(|error| format!("The update record could not be written: {error}"))?;
    std::fs::rename(&temporary, &path)
        .map_err(|error| format!("The update record could not be published: {error}"))
}

fn unique_suffix() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|age| age.as_nanos())
        .unwrap_or(0);
    let counter = UNIQUE_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{nanos:x}-{}-{counter}", std::process::id())
}

fn signature_text(status: &SignatureStatus) -> String {
    match status {
        SignatureStatus::Unsigned => "unsigned".into(),
        SignatureStatus::UnverifiedSignature { .. } => "unverified".into(),
        SignatureStatus::VerifiedManifestSignature {
            key_fingerprint, ..
        } => format!("verified-manifest:{key_fingerprint}"),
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
    use ed25519_dalek::{Signer, SigningKey};
    use stet_v2_update::TrustedUpdateKey;
    use stet_v2_update::signature::{SIGNATURE_FILE_NAME, manifest_signing_input};

    fn scratch(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "stet-macos-update-{label}-{}-{}",
            std::process::id(),
            unique_suffix()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn test_key() -> SigningKey {
        SigningKey::from_bytes(&[7u8; 32])
    }

    fn test_policy() -> VerificationPolicy {
        VerificationPolicy::release_with_key(TrustedUpdateKey::from_bytes(
            test_key().verifying_key().to_bytes(),
        ))
    }

    fn write_bundle(app: &Path, version: &str, identifier: &str) {
        let macos = app.join("Contents").join("MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        let executable = macos.join(BUNDLE_EXECUTABLE);
        std::fs::write(&executable, b"#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
        let info = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{identifier}</string>
<key>CFBundleExecutable</key><string>{BUNDLE_EXECUTABLE}</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
<key>CFBundleVersion</key><string>{version}</string>
</dict></plist>
"#
        );
        std::fs::write(app.join("Contents").join("Info.plist"), info).unwrap();
        let status = Command::new("/usr/bin/codesign")
            .args(["--force", "--deep", "--sign", "-"])
            .arg(app)
            .status()
            .unwrap();
        assert!(status.success(), "fixture bundle must sign");
    }

    fn make_update_archive(
        root: &Path,
        label: &str,
        version: &str,
        sign: bool,
        identifier: &str,
    ) -> PathBuf {
        let payload = root.join(format!("payload-{label}"));
        std::fs::create_dir_all(&payload).unwrap();
        write_bundle(&payload.join(BUNDLE_NAME), version, identifier);
        let manifest =
            PayloadManifest::generate(&payload, Version::parse(version).unwrap()).unwrap();
        std::fs::write(payload.join(MANIFEST_FILE_NAME), manifest.render()).unwrap();
        if sign {
            let signature = test_key().sign(&manifest_signing_input(&manifest));
            let hex: String = signature
                .to_bytes()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            std::fs::write(
                payload.join(SIGNATURE_FILE_NAME),
                format!("stet-update-ed25519 1\nsignature {hex}\n"),
            )
            .unwrap();
        }
        let archive = root.join(format!("update-{label}.zip"));
        let status = Command::new("/usr/bin/zip")
            .current_dir(&payload)
            .args(["-qry"])
            .arg(&archive)
            .arg(".")
            .status()
            .unwrap();
        assert!(status.success(), "fixture archive must be created");
        archive
    }

    fn installed_state(root: &Path, version: &str) -> (UpdateState, PathBuf) {
        let app_path = root.join("Applications").join(BUNDLE_NAME);
        std::fs::create_dir_all(app_path.parent().unwrap()).unwrap();
        write_bundle(&app_path, version, BUNDLE_IDENTIFIER);
        let state = UpdateState::open_with(
            root.join("updates"),
            Some(app_path.clone()),
            version.to_owned(),
            test_policy(),
        );
        (state, app_path)
    }

    #[test]
    fn release_redirect_parser_accepts_only_the_macos_update_asset() {
        let good = reqwest::Url::parse(
            "https://github.com/AmrZriek/Stet/releases/download/v2.3.1/Stet-macos-update.zip",
        )
        .unwrap();
        assert_eq!(parse_release_download_url(&good).unwrap().as_str(), "2.3.1");
        for bad in [
            "https://evil.example/AmrZriek/Stet/releases/download/v2.3.1/Stet-macos-update.zip",
            "https://github.com/Other/Stet/releases/download/v2.3.1/Stet-macos-update.zip",
            "https://github.com/AmrZriek/Stet/releases/download/v2.3.1/other.zip",
            "https://github.com/AmrZriek/Stet/releases/download/not-a-version/Stet-macos-update.zip",
        ] {
            assert!(parse_release_download_url(&reqwest::Url::parse(bad).unwrap()).is_err());
        }
    }

    #[test]
    fn signed_archive_stages_installs_restart_requires_and_rolls_back() {
        let root = scratch("flow");
        let (mut state, app_path) = installed_state(&root, "1.0.0");
        let archive = make_update_archive(&root, "2.0.0", "2.0.0", true, BUNDLE_IDENTIFIER);
        state.stage(&archive).unwrap();
        assert_eq!(state.view()["phase"], "staged");
        assert!(
            state.view()["signatureStatus"]
                .as_str()
                .unwrap()
                .starts_with("verified-manifest:")
        );
        state.install().unwrap();
        assert_eq!(state.view()["phase"], "restart-required");
        assert_eq!(state.view()["restartRequired"], true);
        assert_eq!(bundle_version(&app_path).unwrap().as_str(), "2.0.0");
        assert_eq!(state.view()["canRollback"], true);
        assert!(state.view()["stagedVersion"].is_null());

        state.rollback().unwrap();
        // Rolling back to the version that is still running needs no restart.
        assert_eq!(state.view()["phase"], "idle");
        assert_eq!(state.view()["restartRequired"], false);
        assert_eq!(bundle_version(&app_path).unwrap().as_str(), "1.0.0");
        // The rolled-back-from version becomes the next rollback target.
        assert_eq!(state.view()["canRollback"], true);
        assert!(backup_path_for(&state).is_dir());
    }

    fn backup_path_for(state: &UpdateState) -> PathBuf {
        PathBuf::from(state.record.backup_path.clone().unwrap())
    }

    #[test]
    fn unsigned_tampered_downgrade_and_wrong_bundle_archives_are_refused() {
        let root = scratch("refusals");
        let (mut state, app_path) = installed_state(&root, "1.0.0");
        let unsigned = make_update_archive(&root, "unsigned", "2.0.0", false, BUNDLE_IDENTIFIER);
        let error = state.stage(&unsigned).unwrap_err();
        assert!(
            error.to_lowercase().contains("signature") || error.to_lowercase().contains("trust")
        );
        assert_eq!(bundle_version(&app_path).unwrap().as_str(), "1.0.0");

        let same = make_update_archive(&root, "same", "1.0.0", true, BUNDLE_IDENTIFIER);
        let error = state.stage(&same).unwrap_err();
        assert!(error.contains("not newer"));

        let wrong_id = make_update_archive(&root, "wrong-id", "2.0.0", true, "com.example.other");
        let error = state.stage(&wrong_id).unwrap_err();
        assert!(error.contains("bundle identifier"));

        // Tamper with a signed archive after signing: the ZIP CRC/hash verification
        // or manifest verification must refuse it before the app changes.
        let tampered = make_update_archive(&root, "tampered", "2.0.0", true, BUNDLE_IDENTIFIER);
        let mut bytes = std::fs::read(&tampered).unwrap();
        let needle = b"exit 0";
        if let Some(index) = bytes
            .windows(needle.len())
            .rposition(|window| window == needle)
        {
            bytes[index] = b'1';
        }
        let tampered_path = root.join("tampered.zip");
        std::fs::write(&tampered_path, bytes).unwrap();
        assert!(state.stage(&tampered_path).is_err());
        assert_eq!(bundle_version(&app_path).unwrap().as_str(), "1.0.0");
    }

    #[test]
    fn staged_payload_is_reverified_before_install() {
        let root = scratch("reverify");
        let (mut state, app_path) = installed_state(&root, "1.0.0");
        let archive = make_update_archive(&root, "2.0.0", "2.0.0", true, BUNDLE_IDENTIFIER);
        state.stage(&archive).unwrap();
        let staged = state.staged.clone().unwrap();
        // Modify a declared file after staging; install must re-verify and refuse.
        let executable = staged
            .bundle_path
            .join("Contents")
            .join("MacOS")
            .join(BUNDLE_EXECUTABLE);
        let mut mode = std::fs::metadata(&executable).unwrap().permissions();
        mode.set_mode(0o755);
        std::fs::set_permissions(&executable, mode).unwrap();
        std::fs::write(&executable, b"#!/bin/sh\nexit 1\n").unwrap();
        let error = state.install().unwrap_err();
        assert!(
            error.to_lowercase().contains("digest") || error.to_lowercase().contains("mismatch")
        );
        assert_eq!(bundle_version(&app_path).unwrap().as_str(), "1.0.0");
        assert_eq!(state.view()["phase"], "staged");
    }

    #[test]
    #[ignore = "requires built release artifacts; set STET_TEST_MACOS_APP and STET_TEST_MACOS_UPDATE"]
    fn built_release_artifacts_stage_install_and_rollback_under_the_pinned_key() {
        let app_source = PathBuf::from(
            std::env::var("STET_TEST_MACOS_APP")
                .expect("set STET_TEST_MACOS_APP to a built 2.0.0 Stet.app"),
        );
        let update_zip = PathBuf::from(
            std::env::var("STET_TEST_MACOS_UPDATE")
                .expect("set STET_TEST_MACOS_UPDATE to a built 2.0.1 Stet-macos-update.zip"),
        );
        let root = scratch("real-release");
        let applications = root.join("Applications");
        std::fs::create_dir_all(&applications).unwrap();
        let app_path = applications.join(BUNDLE_NAME);
        copy_bundle(&app_source, &app_path).unwrap();
        let current = bundle_version(&app_path).unwrap();
        let mut state = UpdateState::open_with(
            root.join("updates"),
            Some(app_path.clone()),
            current.as_str().to_owned(),
            VerificationPolicy::release(),
        );
        assert!(
            state.trust_available(),
            "release build must pin the update key"
        );
        state.stage(&update_zip).unwrap();
        assert_eq!(state.view()["phase"], "staged");
        state.install().unwrap();
        assert_eq!(state.view()["phase"], "restart-required");
        let installed = bundle_version(&app_path).unwrap();
        assert_eq!(installed.as_str(), "2.0.1");
        // The installed app must still pass the same strict signature check.
        validate_bundle(&app_path, &installed).unwrap();
        state.rollback().unwrap();
        assert_eq!(state.view()["phase"], "idle");
        assert_eq!(state.view()["restartRequired"], false);
        assert_eq!(
            bundle_version(&app_path).unwrap().as_str(),
            current.as_str()
        );
        validate_bundle(&app_path, &current).unwrap();
    }

    #[test]
    #[ignore = "performs a real HTTPS check against the latest GitHub release"]
    fn live_github_release_check_returns_a_typed_outcome() {
        let job = CheckJob {
            running: "2.0.0".into(),
        };
        let result = check_latest(&job)
            .expect("the latest release check must not fail at the network layer");
        match &result {
            CheckResult::Available { version, url } => {
                assert!(version.as_str() > "2.0.0");
                assert!(url.starts_with("https://github.com/AmrZriek/Stet/releases/download/"));
            }
            CheckResult::UpToDate { latest } => assert!(latest.as_str() <= "2.0.0"),
            CheckResult::NotPublished => {}
        }
        println!("live check outcome: {result:?}");
    }

    #[test]
    fn relaunch_script_waits_resets_only_adhoc_grants_and_reopens_the_app() {
        let (program, arguments) = relaunch_command(4242, Path::new("/Applications/Stet.app"));
        assert_eq!(program, "/bin/sh");
        assert!(arguments[1].contains("kill -0"));
        assert!(arguments[1].contains("Signature=adhoc"));
        assert!(arguments[1].contains("tccutil reset Accessibility"));
        assert!(arguments[1].contains("/usr/bin/open -n"));
        assert_eq!(arguments[4], "/Applications/Stet.app");
        let status = Command::new("/bin/sh")
            .args(["-n", "-c", &arguments[1]])
            .status()
            .unwrap();
        assert!(
            status.success(),
            "relaunch script must be valid shell syntax"
        );
    }
}
