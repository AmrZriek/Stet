//! Installed update orchestration: pointer-derived layout, fail-closed release
//! verification, staged install, rollback, recovery and relaunch.
//!
//! The app never accepts an unsigned payload in production, never invents a feed
//! or trust key, and never deletes a version or staging folder. A development
//! build that is not installed has no update authority and says so.
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use stet_v2_update::archive::{self, CompressionMethod};
use stet_v2_update::extract::ExtractionPolicy;
use stet_v2_update::inflate;
use stet_v2_update::manifest::{MANIFEST_FILE_NAME, PayloadManifest};
use stet_v2_update::staging::{InstallRoot, StagedUpdate};
use stet_v2_update::verify::{SignatureStatus, VerificationPolicy};
use stet_v2_update::version::Version;

const MAX_MANIFEST_BYTES: usize = 1024 * 1024;
const COMPANION_EXECUTABLES: [&str; 4] = [
    "stet-v2-desktop.exe",
    "stet-v2-uia.exe",
    "stet-v2-clipboard.exe",
    "stet-v2-update.exe",
];

pub struct UpdateState {
    layout: Option<InstallRoot>,
    running: String,
    installed: Option<Version>,
    available: Option<String>,
    staged: Option<StagedUpdate>,
    pending: Vec<String>,
    interrupted: Vec<String>,
    pointer_partial: Option<String>,
    signature: String,
    error: Option<String>,
    phase: String,
    policy: VerificationPolicy,
    recovered: bool,
}

impl UpdateState {
    /// Production entry point: discover the install layout from this executable.
    /// The profile root is accepted for call-site compatibility but never used as
    /// an install root.
    pub fn open(_profile_root: impl Into<PathBuf>) -> UpdateState {
        let root = std::env::current_exe()
            .ok()
            .and_then(|exe| installed_root(&exe));
        let mut state = UpdateState {
            layout: root.clone().map(InstallRoot::new),
            running: env!("CARGO_PKG_VERSION").to_owned(),
            installed: None,
            available: None,
            staged: None,
            pending: Vec::new(),
            interrupted: Vec::new(),
            pointer_partial: None,
            signature: "unknown".into(),
            error: None,
            phase: if root.is_some() {
                "idle"
            } else {
                "unavailable"
            }
            .into(),
            policy: VerificationPolicy::release(),
            recovered: false,
        };
        state.refresh();
        state
    }

    /// Explicit layout for tests; `policy` must be a synthetic release policy.
    pub fn open_at(
        root: impl Into<PathBuf>,
        running: impl Into<String>,
        policy: VerificationPolicy,
    ) -> UpdateState {
        let mut state = UpdateState {
            layout: Some(InstallRoot::new(root.into())),
            running: running.into(),
            installed: None,
            available: None,
            staged: None,
            pending: Vec::new(),
            interrupted: Vec::new(),
            pointer_partial: None,
            signature: "unknown".into(),
            error: None,
            phase: "idle".into(),
            policy,
            recovered: false,
        };
        state.refresh();
        state
    }

    fn restart_required_by_versions(&self) -> bool {
        let Some(installed) = self.installed.as_ref() else {
            return false;
        };
        Version::parse(&self.running)
            .ok()
            .is_some_and(|running| *installed != running)
    }

    fn refresh(&mut self) {
        let Some(root) = self.layout.as_ref() else {
            self.phase = "unavailable".into();
            self.error = Some(
                "Updates are available only from an installed Stet layout; this build is not installed."
                    .into(),
            );
            return;
        };
        match root.current_version() {
            Ok(current) => {
                self.installed = current;
                self.phase = if self.restart_required_by_versions() {
                    "restart-required".into()
                } else if self.staged.is_some() {
                    "staged".into()
                } else {
                    "idle".into()
                };
                self.error = None;
            }
            Err(error) => {
                self.installed = None;
                self.phase = "unavailable".into();
                self.error = Some(error.user_message());
            }
        }
        if !self.recovered {
            let _ = self.recover_inner();
            self.recovered = true;
        }
    }

    fn require_layout(&self) -> Result<&InstallRoot, String> {
        self.layout
            .as_ref()
            .ok_or_else(|| "This build has no installed update layout.".to_owned())
    }

    pub fn check(&mut self) -> Result<(), String> {
        let local_phase = matches!(self.phase.as_str(), "staged" | "restart-required")
            .then(|| self.phase.clone());
        self.refresh();
        // No production feed/key is configured. This is an honest unavailable
        // state, never an “up to date” claim and never a network call.
        self.available = None;
        if let Some(phase) = local_phase.or_else(|| {
            self.restart_required_by_versions()
                .then(|| "restart-required".to_owned())
        }) {
            self.phase = phase;
            self.error = None;
        } else {
            self.phase = "unavailable".into();
            self.error =
                Some("No update feed is configured for this build; no update was checked.".into());
        }
        Ok(())
    }

    pub fn trust_available(&self) -> bool {
        self.policy.trusted_key().is_some()
    }

    /// Stage and verify a local update archive. Never switches, never touches profiles.
    pub fn stage(&mut self, archive_path: &Path) -> Result<(), String> {
        let result = self.stage_inner(archive_path);
        match &result {
            Ok(()) => {
                self.error = None;
            }
            Err(error) => {
                self.phase = "failed".into();
                self.error = Some(error.clone());
            }
        }
        result
    }

    fn stage_inner(&mut self, archive_path: &Path) -> Result<(), String> {
        let root = self.require_layout()?.clone();
        let bytes = read_bounded(archive_path, ExtractionPolicy::default().max_total_bytes)?;
        let manifest = read_manifest(&bytes)?;
        let candidate = manifest.version().clone();
        missing_companions(&manifest)?;
        let current = self
            .installed
            .clone()
            .or_else(|| Version::parse(&self.running).ok())
            .ok_or_else(|| "The running version is not readable; nothing was staged.".to_owned())?;
        if candidate <= current {
            return Err(
                "The selected archive is not newer than the installed app; nothing was staged."
                    .into(),
            );
        }
        let mut staged = root
            .begin_staging(&candidate)
            .map_err(|error| error.user_message())?;
        stet_v2_update::extract::extract_archive(
            &bytes,
            staged.payload_dir(),
            &ExtractionPolicy::default(),
        )
        .map_err(|error| error.user_message())?;
        let report = staged
            .verify(&self.policy)
            .map_err(|error| error.user_message())?;
        self.signature = signature_text(&report.signature);
        self.staged = Some(staged);
        self.pending.retain(|version| version != candidate.as_str());
        self.phase = "staged".into();
        Ok(())
    }

    pub fn install(&mut self) -> Result<(), String> {
        let root = self.require_layout()?.clone();
        let staged = self
            .staged
            .take()
            .ok_or_else(|| "No verified staged update is held in this session.".to_owned())?;
        let version = staged.version().clone();
        match root.switch(staged) {
            Ok(outcome) => {
                self.installed = Some(outcome.installed.clone());
                self.signature = "verified".into();
                self.error = None;
                self.phase = "restart-required".into();
                let _ = self.recover_inner();
                Ok(())
            }
            Err(error) => {
                let primary = error.user_message();
                self.phase = "failed".into();
                self.error = Some(primary.clone());
                let _ = self.recover_inner();
                self.error = Some(primary.clone());
                Err(format!(
                    "The verified update {} could not be published: {}",
                    version.as_str(),
                    primary
                ))
            }
        }
    }

    pub fn rollback(&mut self) -> Result<(), String> {
        let root = self.require_layout()?.clone();
        match root.rollback_to_previous_with_policy(&self.policy) {
            Ok(outcome) => {
                self.staged = None;
                self.installed = Some(outcome.installed.clone());
                self.error = None;
                self.phase = if outcome.installed.as_str() == self.running {
                    "idle".into()
                } else {
                    "restart-required".into()
                };
                let _ = self.recover_inner();
                Ok(())
            }
            Err(error) => {
                self.phase = "failed".into();
                self.error = Some(error.user_message());
                Err(error.user_message())
            }
        }
    }

    pub fn recover(&mut self) -> Result<(), String> {
        self.refresh();
        self.recover_inner()
    }

    fn recover_inner(&mut self) -> Result<(), String> {
        let Some(root) = self.layout.as_ref() else {
            return Ok(());
        };
        match root.recover() {
            Ok(report) => {
                self.interrupted = report.interrupted_staging.clone();
                self.pointer_partial = report
                    .pointer_partial
                    .as_ref()
                    .map(|partial| partial.path.display().to_string());
                self.pending = report
                    .interrupted_staging
                    .iter()
                    .filter_map(|name| Version::parse(name.split('-').next().unwrap_or(name)).ok())
                    .map(|version| version.as_str().to_owned())
                    .collect();
                if self.phase == "unavailable" && report.current.is_some() {
                    self.phase = "idle".into();
                }
                Ok(())
            }
            Err(error) => {
                self.error = Some(error.user_message());
                Err(error.user_message())
            }
        }
    }

    /// Spawn the updater's relaunch helper, which waits for this process to exit
    /// before starting the pointer-selected host. The caller then quits normally
    /// so the profile lease is released on the main thread.
    pub fn restart(&mut self) -> Result<u32, String> {
        let root = self.require_layout()?.clone();
        let version = root
            .current_version()
            .map_err(|error| error.user_message())?
            .ok_or_else(|| "No installed version is selected; nothing was restarted.".to_owned())?;
        let version_dir = root.version_dir(&version);
        let updater = version_dir.join("stet-v2-update.exe");
        // The install root is per-user; installation writes only a verified
        // payload there. Relaunch still refuses a symlink, reparse point or a
        // target outside the selected version directory before spawning.
        let metadata = std::fs::symlink_metadata(&updater).map_err(|_| {
            "The selected version has no updater executable; nothing was restarted.".to_owned()
        })?;
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes()
                & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
                != 0
            {
                return Err("The updater is a reparse point; nothing was restarted.".into());
            }
        }
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err(
                "The selected version has no regular updater executable; nothing was restarted."
                    .into(),
            );
        }
        let canonical = updater
            .canonicalize()
            .map_err(|_| "The updater path cannot be resolved; nothing was restarted.")?;
        let canonical_dir = version_dir.canonicalize().map_err(
            |_| "The selected version directory cannot be resolved; nothing was restarted.",
        )?;
        if !canonical.starts_with(&canonical_dir) {
            return Err(
                "The updater resolves outside the selected version; nothing was restarted.".into(),
            );
        }
        let pid = std::process::id();
        std::process::Command::new(&canonical)
            .arg("relaunch")
            .arg(root.root())
            .arg("--wait-pid")
            .arg(pid.to_string())
            .spawn()
            .map_err(|error| format!("The relaunch helper could not start: {error}"))?;
        self.phase = "restarting".into();
        Ok(pid)
    }

    pub fn view(&self) -> Value {
        json!({
            "phase": self.phase,
            "currentVersion": self.running,
            "installedVersion": self.installed.as_ref().map(Version::as_str),
            "availableVersion": self.available,
            "stagedVersion": self.staged.as_ref().map(|staged| staged.version().as_str()),
            "signatureStatus": self.signature,
            "trustAvailable": self.policy.trusted_key().is_some(),
            "error": self.error,
            "busy": false,
            "pendingStaging": self.pending,
            "interruptedStaging": self.interrupted,
            "pointerPartial": self.pointer_partial,
            "restartRequired": self.phase == "restart-required",
        })
    }
}

fn installed_root(executable: &Path) -> Option<PathBuf> {
    let version_dir = executable.parent()?;
    let versions_dir = version_dir.parent()?;
    let root = versions_dir.parent()?;
    if versions_dir.file_name()?.to_str()? != "versions" {
        return None;
    }
    Version::parse(version_dir.file_name()?.to_str()?).ok()?;
    root.is_dir().then(|| root.to_path_buf())
}

fn required_companion(path: &str) -> bool {
    let normalized = path.replace('\\', "/");
    COMPANION_EXECUTABLES.contains(&normalized.as_str())
}

fn missing_companions(manifest: &PayloadManifest) -> Result<(), String> {
    let present: Vec<&str> = manifest
        .files()
        .iter()
        .map(|file| file.path.as_str())
        .collect();
    let missing: Vec<&str> = COMPANION_EXECUTABLES
        .iter()
        .copied()
        .filter(|name| {
            !present
                .iter()
                .any(|path| required_companion(path) && *path == *name)
        })
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "The verified payload is incomplete (missing {}); nothing was staged.",
            missing.join(", ")
        ))
    }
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

    fn scratch(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "stet-update-orchestration-{label}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn installed_layout_must_be_versions_version_host() {
        let root = scratch("layout");
        let version = root.join("versions").join("1.2.3");
        std::fs::create_dir_all(&version).unwrap();
        let host = version.join("stet-v2-desktop.exe");
        std::fs::write(&host, b"host").unwrap();
        assert_eq!(installed_root(&host), Some(root.clone()));
        let stray = root.join("stet-v2-desktop.exe");
        std::fs::write(&stray, b"host").unwrap();
        assert_eq!(installed_root(&stray), None);
    }

    #[test]
    fn uninstalled_build_refuses_stage_install_and_restart() {
        let root = scratch("uninstalled");
        let mut update = UpdateState::open_at(
            root.join("not-an-install"),
            "1.0.0",
            VerificationPolicy::release(),
        );
        let archive = root.join("missing.zip");
        assert!(update.stage(&archive).is_err());
        assert!(update.install().is_err());
        assert!(update.restart().is_err());
        assert_eq!(update.view()["restartRequired"], false);
        assert!(update.view()["installedVersion"].is_null());
    }

    #[test]
    fn verified_staged_payload_is_published_and_requires_restart() {
        let root = scratch("install");
        let version = Version::parse("2.0.0").unwrap();
        let install = InstallRoot::new(&root);
        let mut staged = install.begin_staging(&version).unwrap();
        for name in COMPANION_EXECUTABLES {
            std::fs::write(staged.payload_dir().join(name), b"fixture").unwrap();
        }
        let manifest = PayloadManifest::generate(staged.payload_dir(), version.clone()).unwrap();
        std::fs::write(
            staged.payload_dir().join(MANIFEST_FILE_NAME),
            manifest.render(),
        )
        .unwrap();
        staged
            .verify(&VerificationPolicy::development_unsigned())
            .unwrap();
        let mut update =
            UpdateState::open_at(&root, "1.0.0", VerificationPolicy::development_unsigned());
        update.staged = Some(staged);
        update.phase = "staged".into();
        update.check().unwrap();
        assert_eq!(update.view()["phase"], "staged");
        assert_eq!(update.view()["stagedVersion"], "2.0.0");
        update.install().unwrap();
        assert_eq!(install.current_version().unwrap(), Some(version));
        update.check().unwrap();
        assert_eq!(update.view()["phase"], "restart-required");
        assert_eq!(update.view()["restartRequired"], true);
    }

    #[test]
    fn relaunch_refuses_a_non_regular_updater() {
        let root = scratch("install-bad-updater");
        let version = Version::parse("2.0.0").unwrap();
        let install = InstallRoot::new(&root);
        let mut staged = install.begin_staging(&version).unwrap();
        for name in COMPANION_EXECUTABLES {
            std::fs::write(staged.payload_dir().join(name), b"fixture").unwrap();
        }
        let manifest = PayloadManifest::generate(staged.payload_dir(), version.clone()).unwrap();
        std::fs::write(
            staged.payload_dir().join(MANIFEST_FILE_NAME),
            manifest.render(),
        )
        .unwrap();
        staged
            .verify(&VerificationPolicy::development_unsigned())
            .unwrap();
        let mut update =
            UpdateState::open_at(&root, "1.0.0", VerificationPolicy::development_unsigned());
        update.staged = Some(staged);
        update.install().unwrap();
        let updater = install.version_dir(&version).join("stet-v2-update.exe");
        std::fs::rename(&updater, updater.with_extension("preserved")).unwrap();
        std::fs::create_dir(&updater).unwrap();
        assert!(update.restart().is_err());
    }

    #[test]
    fn missing_companions_are_refused() {
        let manifest = PayloadManifest::parse(
            "stet-update-manifest 1\nversion 2.0.0\nfile e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 1 stet-v2-desktop.exe\n",
        )
        .unwrap();
        let error = missing_companions(&manifest).unwrap_err();
        assert!(error.contains("stet-v2-uia.exe"));
        assert!(error.contains("stet-v2-clipboard.exe"));
        assert!(error.contains("stet-v2-update.exe"));
    }

    #[test]
    fn check_and_recover_preserve_restart_required_when_installed_differs_from_running() {
        let root = scratch("restart-required-preserved");
        let version = Version::parse("2.0.0").unwrap();
        let install = InstallRoot::new(&root);
        let mut staged = install.begin_staging(&version).unwrap();
        for name in COMPANION_EXECUTABLES {
            std::fs::write(staged.payload_dir().join(name), b"fixture").unwrap();
        }
        let manifest = PayloadManifest::generate(staged.payload_dir(), version.clone()).unwrap();
        std::fs::write(
            staged.payload_dir().join(MANIFEST_FILE_NAME),
            manifest.render(),
        )
        .unwrap();
        staged
            .verify(&VerificationPolicy::development_unsigned())
            .unwrap();
        let mut update =
            UpdateState::open_at(&root, "1.0.0", VerificationPolicy::development_unsigned());
        update.staged = Some(staged);
        update.install().unwrap();
        assert_eq!(update.view()["phase"], "restart-required");
        assert_eq!(update.view()["restartRequired"], true);

        update.check().unwrap();
        assert_eq!(update.view()["phase"], "restart-required");
        assert_eq!(update.view()["restartRequired"], true);
        assert!(update.view()["error"].is_null());

        update.recover().unwrap();
        assert_eq!(update.view()["phase"], "restart-required");
        assert_eq!(update.view()["restartRequired"], true);
    }
}
