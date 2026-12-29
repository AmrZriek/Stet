//! Per-user startup registration for Stet V2.
//!
//! On Windows this is a Run key registration; on macOS it is a per-user
//! LaunchAgent property list in `~/Library/LaunchAgents` with the same verified
//! snapshot/read-back/rollback transaction, mapped onto the [`Registry`] adapter.
//!
//! This module touches only the V2 value name `StetV2` under
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` and
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run`.
//! V1's `Stet` value is neither read nor written, and no other Run value is enumerated.
//!
//! # Integration rules
//!
//! * `general.startup_requested` is a preference, not an instruction. Importing it
//!   (including an imported `true`) must only display a request. Nothing in this
//!   module reads settings or runs automatically, so no import or launch can
//!   register startup; the parent calls [`apply`] only from an explicit user action.
//! * Windows Task Manager and Settings -> Apps -> Startup can disable a `Run\StetV2`
//!   entry via `StartupApproved\Run\StetV2` (`REG_BINARY` with bit 0 of byte 0 set).
//!   Inspection checks both keys so a Windows-disabled entry is never reported as
//!   effective, and an explicit enable resets `StartupApproved\Run\StetV2` to enabled
//!   with snapshot, readback and rollback parity.
//! * Resolve the command before mutating: use [`LaunchCommand::installed`] with the
//!   current version's `stet-v2-update.exe` and the install root for a packaged
//!   install, or [`LaunchCommand::development`] for a development executable. The
//!   installed form runs `stet-v2-update launch <root> --start-in-tray`, following `<root>/current`,
//!   so a later update does not need the Run value rewritten. The parent verifies
//!   those files exist; this module performs no file-system access.
//! * Use [`apply_and_save`] for an explicit toggle. It snapshots the Run and
//!   StartupApproved values, refuses foreign entries, verifies the write before
//!   saving the preference, and restores its own writes on failure only while the
//!   result still matches. Unknown or concurrently changed values are preserved and
//!   reported.
//! * [`apply`] refuses a value it did not expect. Enabling over a foreign `StetV2`
//!   value requires passing that exact value as [`ExpectedCurrent::Exact`] after the
//!   user confirms the conflict. Disabling never deletes a foreign value; it reports
//!   [`StartupError::ForeignValueRefused`] instead.
//! * [`restore`] of a [`RegistryEntry::KeyAbsent`] snapshot deletes the value but
//!   leaves an empty Run key if this module created it. Deleting the key itself is
//!   deliberately out of scope; it can be shared with unrelated software.
//!
//! The command is stored as a quoted Windows command line. Quotes, NULs, relative
//! paths and parent traversal are rejected; Unicode and a trailing directory
//! backslash are quoted using the `CreateProcessW` backslash rules.

use std::fmt;
use std::path::{Component, Path, PathBuf};

/// Per-user Run key, relative to `HKEY_CURRENT_USER`.
pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Per-user Windows Startup Apps approval key for Run entries, relative to `HKEY_CURRENT_USER`.
pub const STARTUP_APPROVED_RUN_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// Canonical 12-byte enabled payload for `StartupApproved\Run\StetV2`.
pub const STARTUP_APPROVED_ENABLED: [u8; 12] = [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// V2-only value name. V1 uses `Stet`; this module never uses that name.
pub const VALUE_NAME: &str = "StetV2";
/// The desktop host executable file name for standalone/development commands.
pub const HOST_FILE_NAME: &str = "stet-v2-desktop.exe";
/// The updater executable is the stable launch entry point for installed builds.
pub const UPDATER_FILE_NAME: &str = "stet-v2-update.exe";
/// Development launches ask the host to start minimized in the tray.
pub const START_IN_TRAY_ARG: &str = "--start-in-tray";
/// Hard bound for the Run value in bytes of UTF-16 data, including the terminator.
pub const MAX_VALUE_BYTES: u32 = 32 * 1024;
/// Hard bound for the StartupApproved binary value in bytes.
pub const MAX_APPROVAL_BYTES: u32 = 256;
/// Hard bound for the Run command in UTF-16 code units (up to 1024 units).
pub const MAX_COMMAND_UNITS: u32 = 1024;

/// A validated, renderable startup command.
///
/// Construction validates every path and the installed directory layout. The
/// rendered string is stored once and is what [`apply`] writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchCommand {
    rendered: String,
    install_root: Option<PathBuf>,
}

impl LaunchCommand {
    /// Installed launch follows `current` and forwards `--start-in-tray`.
    ///
    /// `updater` must be an ordinary absolute path in that exact layout.
    pub fn installed(
        updater: impl AsRef<Path>,
        install_root: impl AsRef<Path>,
    ) -> Result<Self, StartupError> {
        let updater = updater.as_ref().to_path_buf();
        let install_root = install_root.as_ref().to_path_buf();
        let updater_text = validate_path(&updater, true)?;
        let root_text = validate_path(&install_root, false)?;
        if !updater
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case(UPDATER_FILE_NAME))
        {
            return Err(StartupError::Path {
                path: updater,
                rule: PathRule::WrongUpdaterName,
            });
        }
        if !installed_layout(&updater, &install_root) {
            return Err(StartupError::Path {
                path: updater,
                rule: PathRule::NotInstalledLayout,
            });
        }
        let rendered = format!(
            "{} launch {} {}",
            quote(updater_text),
            quote(root_text),
            START_IN_TRAY_ARG
        );
        ensure_command_fits(&rendered)?;
        Ok(Self {
            rendered,
            install_root: Some(install_root),
        })
    }

    /// A development launcher: `"<host>" --start-in-tray`.
    pub fn development(executable: impl AsRef<Path>) -> Result<Self, StartupError> {
        let executable = executable.as_ref().to_path_buf();
        let text = validate_path(&executable, true)?;
        let rendered = format!("{} {}", quote(text), START_IN_TRAY_ARG);
        ensure_command_fits(&rendered)?;
        Ok(Self {
            rendered,
            install_root: None,
        })
    }

    /// The exact value to write.
    pub fn render(&self) -> &str {
        &self.rendered
    }

    /// The install root for an installed command, `None` for development.
    pub fn install_root(&self) -> Option<&Path> {
        self.install_root.as_deref()
    }

    /// Whether `value` is this command or, for an installed command, any
    /// `versions\<version>\stet-v2-update.exe launch "<same root>"` value.
    ///
    /// Accepting any versioned updater is intentional: every installed updater
    /// resolves `<root>/current`, so an entry written before an update still starts
    /// the current version. The root and layout are still checked exactly.
    pub fn accepts(&self, value: &str) -> bool {
        if ensure_command_fits(value).is_err() {
            return false;
        }
        match &self.install_root {
            None => value == self.rendered,
            Some(root) => installed_value_matches(value, root),
        }
    }
}

fn ensure_command_fits(rendered: &str) -> Result<(), StartupError> {
    if rendered.encode_utf16().count() > MAX_COMMAND_UNITS as usize {
        return Err(StartupError::CommandTooLong {
            limit: MAX_COMMAND_UNITS,
        });
    }
    Ok(())
}

fn validate_path(path: &Path, file: bool) -> Result<&str, StartupError> {
    if path.as_os_str().is_empty() {
        return Err(path_error(path, PathRule::Empty));
    }
    let text = path
        .to_str()
        .ok_or_else(|| path_error(path, PathRule::NonUnicode))?;
    if text.contains('\0') {
        return Err(path_error(path, PathRule::Nul));
    }
    if text.contains('"') {
        return Err(path_error(path, PathRule::Quote));
    }
    if !path.is_absolute() {
        return Err(path_error(path, PathRule::Relative));
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir | Component::CurDir))
    {
        return Err(path_error(path, PathRule::ParentTraversal));
    }
    if file && (text.ends_with('\\') || text.ends_with('/')) {
        return Err(path_error(path, PathRule::NotAFile));
    }
    Ok(text)
}

fn path_error(path: &Path, rule: PathRule) -> StartupError {
    StartupError::Path {
        path: path.to_path_buf(),
        rule,
    }
}

fn installed_layout(updater: &Path, install_root: &Path) -> bool {
    let Some(name) = updater.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    if !name.eq_ignore_ascii_case(UPDATER_FILE_NAME) {
        return false;
    }
    let Ok(relative) = updater.strip_prefix(install_root) else {
        return false;
    };
    let parts: Vec<_> = relative.components().collect();
    parts.len() == 3
        && matches!(parts[0], Component::Normal(value)
            if value.to_str().is_some_and(|value| value.eq_ignore_ascii_case("versions")))
        && matches!(parts[1], Component::Normal(value)
            if !value.is_empty() && value.to_str().is_some())
        && matches!(parts[2], Component::Normal(value)
            if value.to_str().is_some_and(|value| value.eq_ignore_ascii_case(UPDATER_FILE_NAME)))
}

/// Quote one argument for `CreateProcessW`.
///
/// Embedded quotes are rejected before this point. A run of trailing backslashes
/// is doubled so the closing quote is not escaped.
fn quote(text: &str) -> String {
    let trailing = text
        .chars()
        .rev()
        .take_while(|character| *character == '\\')
        .count();
    let mut quoted = String::with_capacity(text.len() + trailing + 2);
    quoted.push('"');
    quoted.push_str(text);
    for _ in 0..trailing {
        quoted.push('\\');
    }
    quoted.push('"');
    quoted
}

fn installed_value_matches(value: &str, install_root: &Path) -> bool {
    let Some((updater, rest)) = quoted_prefix(value) else {
        return false;
    };
    let Some(rest) = rest.strip_prefix(" launch ") else {
        return false;
    };
    let Some((root, tail)) = quoted_prefix(rest) else {
        return false;
    };
    if tail != format!(" {START_IN_TRAY_ARG}") {
        return false;
    }
    let Some(updater) = unquote(updater) else {
        return false;
    };
    let Some(root) = unquote(root) else {
        return false;
    };
    let actual_root = Path::new(&root);
    actual_root.is_absolute()
        && components_equal(actual_root, install_root)
        && installed_layout(Path::new(&updater), actual_root)
}

fn quoted_prefix(input: &str) -> Option<(&str, &str)> {
    let rest = input.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some((&rest[..end], &rest[end + 1..]))
}

fn unquote(content: &str) -> Option<String> {
    let trailing = content
        .chars()
        .rev()
        .take_while(|character| *character == '\\')
        .count();
    if trailing % 2 != 0 {
        return None;
    }
    let keep = content.len() - trailing;
    let mut unquoted = String::with_capacity(content.len());
    unquoted.push_str(&content[..keep]);
    for _ in 0..trailing / 2 {
        unquoted.push('\\');
    }
    Some(unquoted)
}

fn components_equal(left: &Path, right: &Path) -> bool {
    #[cfg(windows)]
    {
        let mut l = left.components();
        let mut r = right.components();
        loop {
            match (l.next(), r.next()) {
                (None, None) => return true,
                (Some(a), Some(b)) => {
                    if a.as_os_str().to_string_lossy().to_lowercase()
                        != b.as_os_str().to_string_lossy().to_lowercase()
                    {
                        return false;
                    }
                }
                _ => return false,
            }
        }
    }
    #[cfg(not(windows))]
    {
        left.components().eq(right.components())
    }
}

/// What a bounded registry read found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryEntry {
    /// The Run key itself is absent.
    KeyAbsent,
    /// The key exists but the `StetV2` value does not.
    ValueAbsent,
    /// A `REG_SZ` value, decoded exactly.
    String(String),
    /// A value of another type. It is reported and never overwritten.
    TypeMismatch { kind: u32 },
    /// A `REG_SZ` value that is not valid UTF-16 or contains an embedded NUL.
    InvalidString { detail: &'static str },
}

/// What a bounded read of `HKCU\...\Explorer\StartupApproved\Run\StetV2` found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalEntry {
    /// The `StartupApproved\Run` key itself is absent (Windows allows startup).
    KeyAbsent,
    /// The key exists but the `StetV2` value does not (Windows allows startup).
    ValueAbsent,
    /// A `REG_BINARY` value, decoded verbatim.
    Binary(Vec<u8>),
    /// A value of another type. It is reported and never overwritten.
    TypeMismatch { kind: u32 },
}

impl ApprovalEntry {
    /// Windows disables a Run entry when `StartupApproved\Run\<name>` is a
    /// `REG_BINARY` whose first byte has bit 0 set (odd: e.g. `0x03`, `0x05`, `0x07`).
    pub fn is_disabled(&self) -> bool {
        matches!(self, Self::Binary(bytes) if !bytes.is_empty() && (bytes[0] & 1) == 1)
    }

    /// Whether Windows allows the Run entry to execute at login.
    pub fn is_approved(&self) -> bool {
        match self {
            Self::KeyAbsent | Self::ValueAbsent => true,
            Self::Binary(bytes) => !bytes.is_empty() && (bytes[0] & 1) == 0,
            Self::TypeMismatch { .. } => false,
        }
    }

    /// Whether the approval value is empty or has a non-binary type and must not be overwritten.
    pub fn is_corrupt_or_mismatched(&self) -> bool {
        matches!(self, Self::TypeMismatch { .. })
            || matches!(self, Self::Binary(bytes) if bytes.is_empty())
    }
}

/// A registry adapter. Tests use an in-memory implementation; production uses
/// [`SystemRegistry`].
pub trait Registry {
    fn read(&self) -> Result<RegistryEntry, RegistryError>;
    fn write_string(&self, value: &str) -> Result<(), RegistryError>;
    fn delete_value(&self) -> Result<(), RegistryError>;

    /// Read `HKCU\...\Explorer\StartupApproved\Run\StetV2`.
    /// Default treats approval as absent (Windows default: approved) so fakes
    /// that only model the `Run` value remain compatible.
    fn read_approval(&self) -> Result<ApprovalEntry, RegistryError> {
        Ok(ApprovalEntry::ValueAbsent)
    }

    /// Write `REG_BINARY` bytes to `HKCU\...\Explorer\StartupApproved\Run\StetV2`.
    fn write_approval(&self, _bytes: &[u8]) -> Result<(), RegistryError> {
        Ok(())
    }

    /// Delete `HKCU\...\Explorer\StartupApproved\Run\StetV2`.
    fn delete_approval(&self) -> Result<(), RegistryError> {
        Ok(())
    }
}

/// A Windows registry failure, kept separate from a value-state conflict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryError {
    AccessDenied,
    Windows {
        operation: &'static str,
        code: u32,
    },
    Platform {
        operation: &'static str,
        detail: String,
    },
    ValueTooLarge {
        limit: u32,
    },
    InvalidArgument {
        detail: &'static str,
    },
    UnsupportedPlatform,
}

impl fmt::Display for RegistryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AccessDenied => {
                #[cfg(target_os = "macos")]
                {
                    write!(formatter, "access to the login item was denied")
                }
                #[cfg(not(target_os = "macos"))]
                {
                    write!(formatter, "access to the per-user Run key was denied")
                }
            }
            Self::Windows { operation, code } => {
                write!(
                    formatter,
                    "registry {operation} failed with Windows error {code}"
                )
            }
            Self::Platform { operation, detail } => {
                write!(formatter, "{operation} failed: {detail}")
            }
            Self::ValueTooLarge { limit } => {
                #[cfg(target_os = "macos")]
                {
                    write!(formatter, "the login item exceeds the {limit}-byte limit")
                }
                #[cfg(not(target_os = "macos"))]
                {
                    write!(formatter, "the Run value exceeds the {limit}-byte limit")
                }
            }
            Self::InvalidArgument { detail } => write!(formatter, "{detail}"),
            Self::UnsupportedPlatform => {
                #[cfg(target_os = "macos")]
                {
                    write!(
                        formatter,
                        "login item registration is unavailable on this platform"
                    )
                }
                #[cfg(not(target_os = "macos"))]
                {
                    write!(
                        formatter,
                        "Windows registry access is unavailable on this platform"
                    )
                }
            }
        }
    }
}

impl std::error::Error for RegistryError {}

/// The honest state of the V2 Run value relative to an expected command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistrationState {
    KeyAbsent,
    Disabled,
    Enabled { command: String },
    DisabledByWindows { command: String },
    Conflict { command: String },
    TypeMismatch { kind: u32 },
    InvalidValue { detail: &'static str },
    Unreadable { error: RegistryError },
}

impl RegistrationState {
    /// Whether Windows will start this exact Stet V2 command.
    pub fn effective(&self) -> bool {
        matches!(self, Self::Enabled { .. })
    }

    /// Whether no readable value is registered.
    pub fn is_absent(&self) -> bool {
        matches!(self, Self::KeyAbsent | Self::Disabled)
    }

    /// The readable command, when one is present (including a conflicting or Windows-disabled one).
    pub fn command(&self) -> Option<&str> {
        match self {
            Self::Enabled { command }
            | Self::DisabledByWindows { command }
            | Self::Conflict { command } => Some(command),
            _ => None,
        }
    }
}

/// Requested preference and actual registration, side by side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupInspection {
    /// `None` means the settings preference could not be read; this module never
    /// substitutes `false` for an unknown request.
    pub requested: Option<bool>,
    pub registration: RegistrationState,
}

impl StartupInspection {
    /// Whether the stored value matches the expected command and is approved by Windows.
    pub fn effective(&self) -> bool {
        self.registration.effective()
    }

    /// Whether the requested and effective states disagree, or the state is unknown.
    pub fn needs_attention(&self) -> bool {
        match self.requested {
            None => true,
            Some(true) => !self.registration.effective(),
            Some(false) => !matches!(
                self.registration,
                RegistrationState::KeyAbsent | RegistrationState::Disabled
            ),
        }
    }
}

/// Read the current value and classify it against `expected`.
///
/// This never writes. `requested` should come from
/// `general.startup_requested`; pass `None` when settings could not be read.
pub fn inspect(
    registry: &dyn Registry,
    requested: Option<bool>,
    expected: &LaunchCommand,
) -> StartupInspection {
    let registration = match registry.read() {
        Ok(entry) => {
            if matches!(&entry, RegistryEntry::String(command) if expected.accepts(command)) {
                match registry.read_approval() {
                    Ok(approval) => state_for_with_approval(&entry, &approval, expected),
                    Err(error) => RegistrationState::Unreadable { error },
                }
            } else {
                state_for(&entry, expected)
            }
        }
        Err(error) => RegistrationState::Unreadable { error },
    };
    StartupInspection {
        requested,
        registration,
    }
}

fn state_for(entry: &RegistryEntry, expected: &LaunchCommand) -> RegistrationState {
    match entry {
        RegistryEntry::KeyAbsent => RegistrationState::KeyAbsent,
        RegistryEntry::ValueAbsent => RegistrationState::Disabled,
        RegistryEntry::String(command) if expected.accepts(command) => RegistrationState::Enabled {
            command: command.clone(),
        },
        RegistryEntry::String(command) => RegistrationState::Conflict {
            command: command.clone(),
        },
        RegistryEntry::TypeMismatch { kind } => RegistrationState::TypeMismatch { kind: *kind },
        RegistryEntry::InvalidString { detail } => RegistrationState::InvalidValue { detail },
    }
}

fn state_for_with_approval(
    entry: &RegistryEntry,
    approval: &ApprovalEntry,
    expected: &LaunchCommand,
) -> RegistrationState {
    match state_for(entry, expected) {
        RegistrationState::Enabled { command } => {
            if approval.is_disabled() {
                RegistrationState::DisabledByWindows { command }
            } else if approval.is_approved() {
                RegistrationState::Enabled { command }
            } else {
                match approval {
                    ApprovalEntry::TypeMismatch { kind } => {
                        RegistrationState::TypeMismatch { kind: *kind }
                    }
                    _ => RegistrationState::InvalidValue {
                        detail: "StartupApproved value is empty",
                    },
                }
            }
        }
        other => other,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupAction {
    Enable,
    Disable,
}

/// The exact current state the caller observed and authorizes changing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExpectedCurrent {
    /// The key or value is absent.
    Absent,
    /// The value is this exact command. This is the conflict-confirmation token.
    Exact(String),
}

fn matches_expectation(entry: &RegistryEntry, expected: &ExpectedCurrent) -> bool {
    match (entry, expected) {
        (RegistryEntry::KeyAbsent | RegistryEntry::ValueAbsent, ExpectedCurrent::Absent) => true,
        (RegistryEntry::String(command), ExpectedCurrent::Exact(value)) => command == value,
        _ => false,
    }
}

/// The verified result of an explicit apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyOutcome {
    /// Whether a registry write or delete was performed.
    pub changed: bool,
    /// The state read back after the operation.
    pub registration: RegistrationState,
}

/// Enable or disable the V2 Run value.
///
/// `expected_current` is a compare-and-swap guard. A mismatch returns
/// [`StartupError::Conflict`] with the actual state and performs no write.
///
/// Enabling over a foreign string is allowed only when the caller passes that
/// exact string as [`ExpectedCurrent::Exact`]. Disabling a foreign string is
/// always refused, even with `Exact`; removing another writer's value is not an
/// action this module exposes.
///
/// Enabling also clears a disabled `StartupApproved\Run\StetV2` entry by writing
/// [`STARTUP_APPROVED_ENABLED`] and reading it back.
///
/// The result is based on a fresh read after the write/delete, not on the request.
pub fn apply(
    registry: &dyn Registry,
    expected: &LaunchCommand,
    action: StartupAction,
    expected_current: ExpectedCurrent,
) -> Result<ApplyOutcome, StartupError> {
    let before = registry.read().map_err(StartupError::Registry)?;
    let command = expected.render();
    match action {
        StartupAction::Enable => {
            let before_approval = registry.read_approval().map_err(StartupError::Registry)?;
            let before_state = state_for_with_approval(&before, &before_approval, expected);
            if !matches_expectation(&before, &expected_current) {
                return Err(StartupError::Conflict {
                    expected: expected_current,
                    actual: before_state,
                });
            }
            if before_approval.is_corrupt_or_mismatched() {
                return Err(StartupError::Conflict {
                    expected: expected_current,
                    actual: before_state,
                });
            }
            match &before {
                RegistryEntry::String(value)
                    if value == command && !before_approval.is_disabled() =>
                {
                    return Ok(ApplyOutcome {
                        changed: false,
                        registration: RegistrationState::Enabled {
                            command: value.clone(),
                        },
                    });
                }
                RegistryEntry::String(_)
                | RegistryEntry::KeyAbsent
                | RegistryEntry::ValueAbsent => {}
                RegistryEntry::TypeMismatch { .. } | RegistryEntry::InvalidString { .. } => {
                    return Err(StartupError::Conflict {
                        expected: expected_current,
                        actual: before_state,
                    });
                }
            }
            let need_run_write =
                !matches!(&before, RegistryEntry::String(value) if value == command);
            let need_approval_write = before_approval.is_disabled();
            if need_run_write {
                registry
                    .write_string(command)
                    .map_err(StartupError::Registry)?;
            }
            if need_approval_write
                && let Err(error) = registry.write_approval(&STARTUP_APPROVED_ENABLED)
            {
                if need_run_write
                    && matches!(registry.read(), Ok(RegistryEntry::String(value)) if value == command)
                {
                    let _ = restore(registry, &before);
                }
                return Err(StartupError::Registry(error));
            }
            let after = registry.read().map_err(StartupError::Registry)?;
            let after_approval = registry.read_approval().map_err(StartupError::Registry)?;
            let after_state = state_for_with_approval(&after, &after_approval, expected);
            let run_ok = matches!(&after, RegistryEntry::String(value) if value == command);
            let approval_ok = if need_approval_write {
                matches!(&after_approval, ApprovalEntry::Binary(bytes) if bytes.as_slice() == STARTUP_APPROVED_ENABLED)
            } else {
                after_approval.is_approved()
            };
            if !run_ok || !approval_ok {
                return Err(StartupError::ReadBackMismatch {
                    expected: command.to_owned(),
                    actual: after_state,
                });
            }
            Ok(ApplyOutcome {
                changed: true,
                registration: after_state,
            })
        }
        StartupAction::Disable => {
            let before_state = state_for(&before, expected);
            if !matches_expectation(&before, &expected_current) {
                return Err(StartupError::Conflict {
                    expected: expected_current,
                    actual: before_state,
                });
            }
            match &before {
                RegistryEntry::KeyAbsent | RegistryEntry::ValueAbsent => {
                    return Ok(ApplyOutcome {
                        changed: false,
                        registration: before_state,
                    });
                }
                RegistryEntry::String(value) if expected.accepts(value) => {
                    registry.delete_value().map_err(StartupError::Registry)?;
                }
                RegistryEntry::String(value) => {
                    return Err(StartupError::ForeignValueRefused {
                        command: value.clone(),
                    });
                }
                RegistryEntry::TypeMismatch { .. } | RegistryEntry::InvalidString { .. } => {
                    return Err(StartupError::Conflict {
                        expected: expected_current,
                        actual: before_state,
                    });
                }
            }
            let after = registry.read().map_err(StartupError::Registry)?;
            let after_state = state_for(&after, expected);
            if !after_state.is_absent() {
                return Err(StartupError::ReadBackMismatch {
                    expected: command.to_owned(),
                    actual: after_state,
                });
            }
            Ok(ApplyOutcome {
                changed: true,
                registration: after_state,
            })
        }
    }
}

/// Capture the value before a change so it can be restored if the settings write
/// fails. The snapshot is just the current [`RegistryEntry`].
pub fn snapshot(registry: &dyn Registry) -> Result<RegistryEntry, StartupError> {
    registry.read().map_err(StartupError::Registry)
}

/// Capture the `StartupApproved\Run\StetV2` value before an enable transaction
/// so it can be restored if the settings write fails.
pub fn snapshot_approval(registry: &dyn Registry) -> Result<ApprovalEntry, StartupError> {
    registry.read_approval().map_err(StartupError::Registry)
}

/// Resolve from the running executable, never the working directory. A versioned
/// install follows its current pointer; standalone builds use their exact path.
pub fn resolve_command(executable: &Path) -> Result<LaunchCommand, String> {
    if !executable.is_file() {
        return Err("The running Stet executable is missing.".into());
    }
    let directory = executable
        .parent()
        .ok_or("The executable has no directory.")?;
    let versions = directory.parent().filter(|p| {
        p.file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("versions"))
    });
    if let Some(versions) = versions {
        let root = versions.parent().ok_or("The install root is missing.")?;
        let updater = directory.join(UPDATER_FILE_NAME);
        if !updater.is_file() {
            return Err("The installed startup launcher is missing.".into());
        }
        stet_v2_update::InstallRoot::new(root)
            .launch_target()
            .map_err(|e| e.to_string())?;
        LaunchCommand::installed(updater, root).map_err(|e| e.to_string())
    } else {
        LaunchCommand::development(executable).map_err(|e| e.to_string())
    }
}

fn is_host_executable_name(name: &str) -> bool {
    name.eq_ignore_ascii_case(HOST_FILE_NAME)
        || (cfg!(target_os = "macos") && name == "stet-v2-desktop")
}

fn is_previous_stet_command(value: &str) -> bool {
    if ensure_command_fits(value).is_err() {
        return false;
    }
    if let Some((raw_exe, rest)) = quoted_prefix(value)
        && rest == format!(" {START_IN_TRAY_ARG}")
        && let Some(exe) = unquote(raw_exe)
    {
        let exe_path = Path::new(&exe);
        if validate_path(exe_path, true).is_ok()
            && exe_path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(is_host_executable_name)
        {
            return true;
        }
    }
    if let Some((raw_updater, rest)) = quoted_prefix(value)
        && let Some(rest) = rest.strip_prefix(" launch ")
        && let Some((raw_root, tail)) = quoted_prefix(rest)
        && tail == format!(" {START_IN_TRAY_ARG}")
        && let (Some(updater), Some(root)) = (unquote(raw_updater), unquote(raw_root))
    {
        let updater_path = Path::new(&updater);
        let root_path = Path::new(&root);
        return validate_path(updater_path, true).is_ok()
            && validate_path(root_path, false).is_ok()
            && installed_layout(updater_path, root_path);
    }
    false
}

/// Read-only projection; a registry error is unknown, never a measured false.
pub fn status(
    requested: Option<bool>,
    command: Result<&LaunchCommand, &str>,
    entry: Result<RegistryEntry, RegistryError>,
) -> serde_json::Value {
    status_with_approval(requested, command, entry, Ok(ApprovalEntry::ValueAbsent))
}

/// Read-only projection that reads both `Run\StetV2` and `StartupApproved\Run\StetV2`.
pub fn status_from_registry(
    registry: &dyn Registry,
    requested: Option<bool>,
    command: Result<&LaunchCommand, &str>,
) -> serde_json::Value {
    status_with_approval(
        requested,
        command,
        registry.read(),
        registry.read_approval(),
    )
}

fn startup_off_reason() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "Login startup is off."
    }
    #[cfg(not(target_os = "macos"))]
    {
        "Windows startup is off."
    }
}

fn startup_enabled_reason() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "Registered to start in the tray when you log in."
    }
    #[cfg(not(target_os = "macos"))]
    {
        "Registered to start in the tray with Windows."
    }
}

fn startup_stale_reason(value: &str, suffix: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        let _ = suffix;
        format!(
            "Startup points to a different Stet build ({value}). Use this switch to update startup to this build."
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        format!(
            "Windows startup points to a different Stet build ({value}). Use this switch to update startup to this build.{suffix}"
        )
    }
}

fn startup_conflict_reason(value: &str, current: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        format!(
            "The Stet login item points to a different command and was preserved. Registered: {value}. Current: {current}."
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        format!(
            "The StetV2 startup entry points to a different command and was preserved. Registered: {value}. Current: {current}. An older Stet folder or build can leave this entry behind."
        )
    }
}

fn startup_unreadable_reason(error: &RegistryError) -> String {
    #[cfg(target_os = "macos")]
    {
        format!("Startup could not be checked: {error}.")
    }
    #[cfg(not(target_os = "macos"))]
    {
        format!("Windows startup could not be checked: {error}.")
    }
}

/// Read-only projection combining `Run\StetV2` with `StartupApproved\Run\StetV2`.
pub fn status_with_approval(
    requested: Option<bool>,
    command: Result<&LaunchCommand, &str>,
    entry: Result<RegistryEntry, RegistryError>,
    approval: Result<ApprovalEntry, RegistryError>,
) -> serde_json::Value {
    use serde_json::json;
    let command = match command {
        Ok(command) => command,
        Err(reason) => {
            return json!({"requested":requested,"effective":null,"status":"unavailable","reason":reason});
        }
    };
    let (effective, status, reason, can_replace, registered) = match entry {
        Ok(RegistryEntry::KeyAbsent | RegistryEntry::ValueAbsent) => (
            Some(false),
            "disabled",
            startup_off_reason().to_owned(),
            false,
            None,
        ),
        Ok(RegistryEntry::String(value)) if command.accepts(&value) && command.install_root().is_some() && quoted_prefix(&value).and_then(|(path, _)| unquote(path)).is_none_or(|path| !Path::new(&path).is_file()) => (
            Some(false), "disabled", "The registered startup launcher is missing. Use this switch to register the current launcher.".into(), false, None
        ),
        Ok(RegistryEntry::String(value)) if command.accepts(&value) => match approval {
            Ok(ref a) if a.is_disabled() => (
                Some(false),
                "windows_disabled",
                "Disabled in Windows Startup Apps. Stet is registered, but Windows is blocking it from starting at sign-in. Toggle Start with Windows on to re-enable it.".to_owned(),
                false,
                None,
            ),
            Ok(ApprovalEntry::KeyAbsent | ApprovalEntry::ValueAbsent) => (
                Some(true),
                "enabled",
                startup_enabled_reason().to_owned(),
                false,
                None,
            ),
            Ok(ApprovalEntry::Binary(ref bytes)) if !bytes.is_empty() => (
                Some(true),
                "enabled",
                startup_enabled_reason().to_owned(),
                false,
                None,
            ),
            Ok(ApprovalEntry::TypeMismatch { .. } | ApprovalEntry::Binary(_)) => (
                None,
                "conflict",
                "The Stet Windows Startup Apps approval entry cannot be safely changed; it was preserved.".to_owned(),
                false,
                None,
            ),
            Err(error) => (
                None,
                "unreadable",
                format!("Windows Startup Apps approval could not be checked: {error}."),
                false,
                None,
            ),
        },
        Ok(RegistryEntry::String(value)) if is_previous_stet_command(&value) => {
            let suffix = if matches!(&approval, Ok(a) if a.is_disabled()) {
                " Windows Startup Apps also has Stet disabled; enabling will update and re-enable it."
            } else {
                ""
            };
            (
                Some(false),
                "stale",
                startup_stale_reason(&value, suffix),
                true,
                Some(value),
            )
        }
        Ok(RegistryEntry::String(value)) => (
            Some(false),
            "conflict",
            startup_conflict_reason(&value, command.render()),
            true,
            Some(value),
        ),
        Ok(RegistryEntry::TypeMismatch { .. } | RegistryEntry::InvalidString { .. }) => (
            None,
            "conflict",
            "The Stet startup entry cannot be safely changed; it was preserved.".into(),
            false,
            None,
        ),
        Err(error) => (
            None,
            "unreadable",
            startup_unreadable_reason(&error),
            false,
            None,
        ),
    };
    let reason = if requested == Some(true) && effective == Some(false) && status == "disabled" {
        format!(
            "{reason} The saved request has not been applied. Use this switch to register Stet."
        )
    } else {
        reason
    };
    let mut view = json!({
        "requested": requested,
        "effective": effective,
        "status": status,
        "reason": reason,
        "canReplace": can_replace,
    });
    if let Some(registered) = registered {
        view["registered"] = json!(registered);
    }
    view
}

fn entries_equivalent(expected: &RegistryEntry, actual: &RegistryEntry) -> bool {
    match (expected, actual) {
        (
            RegistryEntry::KeyAbsent | RegistryEntry::ValueAbsent,
            RegistryEntry::KeyAbsent | RegistryEntry::ValueAbsent,
        ) => true,
        (RegistryEntry::String(a), RegistryEntry::String(b)) => a == b,
        _ => false,
    }
}

fn approvals_equivalent(expected: &ApprovalEntry, actual: &ApprovalEntry) -> bool {
    match (expected, actual) {
        (
            ApprovalEntry::KeyAbsent | ApprovalEntry::ValueAbsent,
            ApprovalEntry::KeyAbsent | ApprovalEntry::ValueAbsent,
        ) => true,
        (ApprovalEntry::Binary(a), ApprovalEntry::Binary(b)) => a == b,
        _ => false,
    }
}

fn run_startup_transaction(
    registry: &dyn Registry,
    command: &LaunchCommand,
    action: StartupAction,
    before: &RegistryEntry,
    before_approval: Option<&ApprovalEntry>,
    expected: ExpectedCurrent,
    save: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    use std::cell::Cell;
    struct Tracked<'a> {
        registry: &'a dyn Registry,
        wrote_run: Cell<bool>,
        wrote_approval: Cell<bool>,
    }
    impl Registry for Tracked<'_> {
        fn read(&self) -> Result<RegistryEntry, RegistryError> {
            self.registry.read()
        }
        fn write_string(&self, value: &str) -> Result<(), RegistryError> {
            self.registry.write_string(value)?;
            self.wrote_run.set(true);
            Ok(())
        }
        fn delete_value(&self) -> Result<(), RegistryError> {
            self.registry.delete_value()?;
            self.wrote_run.set(true);
            Ok(())
        }
        fn read_approval(&self) -> Result<ApprovalEntry, RegistryError> {
            self.registry.read_approval()
        }
        fn write_approval(&self, bytes: &[u8]) -> Result<(), RegistryError> {
            self.registry.write_approval(bytes)?;
            self.wrote_approval.set(true);
            Ok(())
        }
        fn delete_approval(&self) -> Result<(), RegistryError> {
            self.registry.delete_approval()?;
            self.wrote_approval.set(true);
            Ok(())
        }
    }
    let tracked = Tracked {
        registry,
        wrote_run: Cell::new(false),
        wrote_approval: Cell::new(false),
    };
    let result = apply(&tracked, command, action, expected)
        .map_err(|e| e.to_string())
        .and_then(|_| save());
    if let Err(error) = result {
        if !tracked.wrote_run.get() && !tracked.wrote_approval.get() {
            return Err(error);
        }
        // A newer/foreign edit must survive a failed transaction. Unknown state
        // is also preserved; the caller publishes a fresh inspection afterwards.
        let mut concurrent = false;
        if tracked.wrote_approval.get()
            && let Some(prior_approval) = before_approval
        {
            let after_approval = registry.read_approval().map_err(|e| {
                format!("{error} Rollback could not inspect the approval entry: {e}.")
            })?;
            if !approvals_equivalent(prior_approval, &after_approval) {
                let ours_approval = matches!(
                    &after_approval,
                    ApprovalEntry::Binary(bytes) if bytes.as_slice() == STARTUP_APPROVED_ENABLED
                );
                if !ours_approval {
                    concurrent = true;
                } else {
                    restore_approval(registry, prior_approval)
                        .map_err(|e| format!("{error} Startup approval rollback failed: {e}."))?;
                }
            }
        }
        if tracked.wrote_run.get() {
            let after = registry
                .read()
                .map_err(|e| format!("{error} Rollback could not inspect the entry: {e}."))?;
            if !entries_equivalent(before, &after) {
                let ours = match action {
                    StartupAction::Enable => {
                        matches!(&after, RegistryEntry::String(value) if value == command.render())
                    }
                    StartupAction::Disable => {
                        matches!(after, RegistryEntry::KeyAbsent | RegistryEntry::ValueAbsent)
                    }
                };
                if !ours {
                    concurrent = true;
                } else {
                    restore(registry, before)
                        .map_err(|e| format!("{error} Startup rollback failed: {e}."))?;
                }
            }
        }
        if concurrent {
            return Err(format!(
                "{error} The startup entry changed concurrently; rollback preserved it."
            ));
        }
        return Err(format!("{error} The previous startup entry was restored."));
    }
    Ok(())
}

/// Only explicit toggles reach this transaction. Registry checks narrow races but
/// are not atomic Windows compare-and-swap operations.
pub fn apply_and_save(
    registry: &dyn Registry,
    command: &LaunchCommand,
    enabled: bool,
    save: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let before = snapshot(registry).map_err(|e| e.to_string())?;
    let before_approval = if enabled {
        Some(snapshot_approval(registry).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let expected =
        match &before {
            RegistryEntry::KeyAbsent | RegistryEntry::ValueAbsent => ExpectedCurrent::Absent,
            RegistryEntry::String(value) if command.accepts(value) => {
                ExpectedCurrent::Exact(value.clone())
            }
            RegistryEntry::String(value) if enabled && is_previous_stet_command(value) => {
                ExpectedCurrent::Exact(value.clone())
            }
            _ => return Err(
                "The existing Stet startup entry conflicts with this build; nothing was changed."
                    .into(),
            ),
        };
    let action = if enabled {
        StartupAction::Enable
    } else {
        StartupAction::Disable
    };
    run_startup_transaction(
        registry,
        command,
        action,
        &before,
        before_approval.as_ref(),
        expected,
        save,
    )
}

/// Replace an explicitly confirmed conflicting string entry with `command`, verifying
/// readback and saving `general.startup_requested = true`.
pub fn replace_and_save(
    registry: &dyn Registry,
    command: &LaunchCommand,
    expected_existing: &str,
    save: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let before = snapshot(registry).map_err(|e| e.to_string())?;
    let before_approval = snapshot_approval(registry).map_err(|e| e.to_string())?;
    if !matches!(&before, RegistryEntry::String(value) if value == expected_existing) {
        return Err(
            "The Stet startup entry changed before replacement; nothing was changed.".into(),
        );
    }
    run_startup_transaction(
        registry,
        command,
        StartupAction::Enable,
        &before,
        Some(&before_approval),
        ExpectedCurrent::Exact(expected_existing.to_owned()),
        save,
    )
}

/// Restore a snapshot and read it back.
///
/// `KeyAbsent` and `ValueAbsent` both delete the value; an empty Run key that this
/// module created is left in place. A type-mismatched or invalid snapshot is not
/// restorable because `apply` never overwrites it.
///
/// This is the undo step for this module's own operation. Call it immediately after
/// a failed settings save; it is not a general compare-and-swap and cannot identify a
/// concurrent writer that changed the value after `apply` read it back.
pub fn restore(registry: &dyn Registry, snapshot: &RegistryEntry) -> Result<(), StartupError> {
    match snapshot {
        RegistryEntry::KeyAbsent | RegistryEntry::ValueAbsent => {
            registry.delete_value().map_err(StartupError::Registry)?;
        }
        RegistryEntry::String(value) => {
            registry
                .write_string(value)
                .map_err(StartupError::Registry)?;
        }
        RegistryEntry::TypeMismatch { .. } | RegistryEntry::InvalidString { .. } => {
            return Err(StartupError::NotRestorable {
                entry: snapshot.clone(),
            });
        }
    }
    let actual = registry.read().map_err(StartupError::Registry)?;
    if !entries_equivalent(snapshot, &actual) {
        return Err(StartupError::RestoreMismatch {
            expected: snapshot.clone(),
            actual,
        });
    }
    Ok(())
}

/// Restore a `StartupApproved\Run\StetV2` snapshot and read it back.
pub fn restore_approval(
    registry: &dyn Registry,
    snapshot: &ApprovalEntry,
) -> Result<(), StartupError> {
    match snapshot {
        ApprovalEntry::KeyAbsent | ApprovalEntry::ValueAbsent => {
            registry.delete_approval().map_err(StartupError::Registry)?;
        }
        ApprovalEntry::Binary(bytes) if !bytes.is_empty() => {
            registry
                .write_approval(bytes)
                .map_err(StartupError::Registry)?;
        }
        ApprovalEntry::Binary(_) | ApprovalEntry::TypeMismatch { .. } => {
            return Err(StartupError::ApprovalNotRestorable {
                entry: snapshot.clone(),
            });
        }
    }
    let actual = registry.read_approval().map_err(StartupError::Registry)?;
    if !approvals_equivalent(snapshot, &actual) {
        return Err(StartupError::ApprovalRestoreMismatch {
            expected: snapshot.clone(),
            actual,
        });
    }
    Ok(())
}

/// Decode a `REG_SZ` byte buffer exactly.
///
/// A single terminator or a run of trailing NUL UTF-16 units is accepted. NUL
/// before the end and malformed UTF-16 are refused rather than repaired.
pub(crate) fn decode_registry_string(bytes: &[u8]) -> Result<String, &'static str> {
    if !bytes.len().is_multiple_of(2) {
        return Err("value data has an odd byte length");
    }
    let (pairs, remainder) = bytes.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err("value data has an odd byte length");
    }
    let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
    let end = units
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(units.len());
    if units[end..].iter().any(|unit| *unit != 0) {
        return Err("value contains an embedded NUL");
    }
    String::from_utf16(&units[..end]).map_err(|_| "value is not valid UTF-16")
}

pub(crate) fn bounded_value_size(size: u32) -> Result<(), RegistryError> {
    if size > MAX_VALUE_BYTES {
        Err(RegistryError::ValueTooLarge {
            limit: MAX_VALUE_BYTES,
        })
    } else {
        Ok(())
    }
}

pub(crate) fn bounded_approval_size(size: u32) -> Result<(), RegistryError> {
    if size > MAX_APPROVAL_BYTES {
        Err(RegistryError::ValueTooLarge {
            limit: MAX_APPROVAL_BYTES,
        })
    } else {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathRule {
    Empty,
    Relative,
    NonUnicode,
    Nul,
    Quote,
    ParentTraversal,
    NotAFile,
    WrongUpdaterName,
    NotInstalledLayout,
}

impl fmt::Display for PathRule {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Self::Empty => "path is empty",
            Self::Relative => "path is not absolute",
            Self::NonUnicode => "path is not valid Unicode",
            Self::Nul => "path contains a NUL",
            Self::Quote => "path contains a double quote",
            Self::ParentTraversal => "path contains a current- or parent-directory component",
            Self::NotAFile => "file path ends with a separator",
            Self::WrongUpdaterName => "the updater must be named stet-v2-update.exe",
            Self::NotInstalledLayout => {
                "the updater must be <install root>\\versions\\<version>\\stet-v2-update.exe"
            }
        };
        formatter.write_str(text)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupError {
    Path {
        path: PathBuf,
        rule: PathRule,
    },
    CommandTooLong {
        limit: u32,
    },
    Registry(RegistryError),
    Conflict {
        expected: ExpectedCurrent,
        actual: RegistrationState,
    },
    ForeignValueRefused {
        command: String,
    },
    ReadBackMismatch {
        expected: String,
        actual: RegistrationState,
    },
    RestoreMismatch {
        expected: RegistryEntry,
        actual: RegistryEntry,
    },
    NotRestorable {
        entry: RegistryEntry,
    },
    ApprovalRestoreMismatch {
        expected: ApprovalEntry,
        actual: ApprovalEntry,
    },
    ApprovalNotRestorable {
        entry: ApprovalEntry,
    },
}

fn startup_subject() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "Startup"
    }
    #[cfg(not(target_os = "macos"))]
    {
        "Windows startup"
    }
}

fn describe_registration_state(state: &RegistrationState) -> String {
    match state {
        RegistrationState::KeyAbsent | RegistrationState::Disabled => "not registered".into(),
        RegistrationState::Enabled { command } => format!("registered as {command}"),
        RegistrationState::DisabledByWindows { command } => {
            format!("disabled in Windows Startup Apps ({command})")
        }
        RegistrationState::Conflict { command } => {
            format!("registered to a different command ({command})")
        }
        RegistrationState::TypeMismatch { kind } => {
            format!("unexpected registry value type ({kind})")
        }
        RegistrationState::InvalidValue { detail } => {
            #[cfg(target_os = "macos")]
            {
                format!("invalid startup entry ({detail})")
            }
            #[cfg(not(target_os = "macos"))]
            {
                format!("invalid registry string ({detail})")
            }
        }
        RegistrationState::Unreadable { error } => format!("unreadable ({error})"),
    }
}

fn describe_expected_current(expected: &ExpectedCurrent) -> String {
    match expected {
        ExpectedCurrent::Absent => "not registered".into(),
        ExpectedCurrent::Exact(command) => format!("registered as {command}"),
    }
}

fn describe_registry_entry(entry: &RegistryEntry) -> String {
    match entry {
        RegistryEntry::KeyAbsent | RegistryEntry::ValueAbsent => "absent".into(),
        RegistryEntry::String(command) => command.clone(),
        RegistryEntry::TypeMismatch { kind } => format!("unexpected registry value type ({kind})"),
        RegistryEntry::InvalidString { detail } => {
            #[cfg(target_os = "macos")]
            {
                format!("invalid startup entry ({detail})")
            }
            #[cfg(not(target_os = "macos"))]
            {
                format!("invalid registry string ({detail})")
            }
        }
    }
}

fn describe_approval_entry(entry: &ApprovalEntry) -> String {
    match entry {
        ApprovalEntry::KeyAbsent | ApprovalEntry::ValueAbsent => {
            "absent (allowed by Windows)".into()
        }
        ApprovalEntry::Binary(_) if entry.is_disabled() => "disabled by Windows".into(),
        ApprovalEntry::Binary(_) => "enabled by Windows".into(),
        ApprovalEntry::TypeMismatch { kind } => format!("unexpected registry value type ({kind})"),
    }
}

impl fmt::Display for StartupError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Path { path, rule } => write!(formatter, "{rule}: {}", path.display()),
            Self::CommandTooLong { limit } => {
                write!(
                    formatter,
                    "the startup command exceeds the {limit}-character Windows Run limit"
                )
            }
            Self::Registry(error) => error.fmt(formatter),
            Self::Conflict { expected, actual } => {
                write!(
                    formatter,
                    "{} registration changed unexpectedly (found {}, expected {})",
                    startup_subject(),
                    describe_registration_state(actual),
                    describe_expected_current(expected),
                )
            }
            Self::ForeignValueRefused { command } => {
                write!(
                    formatter,
                    "refusing to remove a StetV2 value this command did not write: {command}"
                )
            }
            Self::ReadBackMismatch { expected, actual } => {
                write!(
                    formatter,
                    "{} verification failed: found {} after writing {expected}",
                    startup_subject(),
                    describe_registration_state(actual),
                )
            }
            Self::RestoreMismatch { expected, actual } => {
                write!(
                    formatter,
                    "could not restore the previous {} entry (found {}, expected {})",
                    startup_subject(),
                    describe_registry_entry(actual),
                    describe_registry_entry(expected),
                )
            }
            Self::NotRestorable { entry } => {
                write!(
                    formatter,
                    "this {} entry cannot be restored automatically ({})",
                    startup_subject(),
                    describe_registry_entry(entry),
                )
            }
            Self::ApprovalRestoreMismatch { expected, actual } => {
                write!(
                    formatter,
                    "could not restore the previous Windows Startup Apps state (found {}, expected {})",
                    describe_approval_entry(actual),
                    describe_approval_entry(expected),
                )
            }
            Self::ApprovalNotRestorable { entry } => {
                write!(
                    formatter,
                    "this Windows Startup Apps state cannot be restored automatically ({})",
                    describe_approval_entry(entry),
                )
            }
        }
    }
}

impl std::error::Error for StartupError {}

/// Production registry adapter. Construction and use touch the registry; tests
/// must use a fake [`Registry`] instead.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemRegistry;

impl SystemRegistry {
    pub const fn new() -> Self {
        Self
    }
}

#[cfg(windows)]
mod platform {
    use super::{
        ApprovalEntry, MAX_APPROVAL_BYTES, MAX_VALUE_BYTES, RUN_KEY, RegistryEntry, RegistryError,
        STARTUP_APPROVED_RUN_KEY, VALUE_NAME, bounded_approval_size, bounded_value_size,
        decode_registry_string,
    };
    use std::ptr;
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS,
    };
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_BINARY, REG_SZ, RegCloseKey,
        RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };

    struct Key(HKEY);

    impl Drop for Key {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn win_error(operation: &'static str, code: u32) -> RegistryError {
        if code == ERROR_ACCESS_DENIED {
            RegistryError::AccessDenied
        } else {
            RegistryError::Windows { operation, code }
        }
    }

    fn open_key(subkey_name: &str, access: u32) -> Result<Option<Key>, RegistryError> {
        let subkey = wide(subkey_name);
        let mut key: HKEY = ptr::null_mut();
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, access, &mut key) };
        match status {
            ERROR_SUCCESS => Ok(Some(Key(key))),
            ERROR_FILE_NOT_FOUND => Ok(None),
            other => Err(win_error("open", other)),
        }
    }

    fn create_key(subkey_name: &str) -> Result<Key, RegistryError> {
        let subkey = wide(subkey_name);
        let mut key: HKEY = ptr::null_mut();
        let status = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut key) };
        if status == ERROR_SUCCESS {
            Ok(Key(key))
        } else {
            Err(win_error("create", status))
        }
    }

    pub(super) fn read() -> Result<RegistryEntry, RegistryError> {
        let Some(key) = open_key(RUN_KEY, KEY_READ)? else {
            return Ok(RegistryEntry::KeyAbsent);
        };
        let name = wide(VALUE_NAME);
        let mut kind = 0u32;
        let mut size = 0u32;
        let status = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                ptr::null(),
                &mut kind,
                ptr::null_mut(),
                &mut size,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(RegistryEntry::ValueAbsent);
        }
        if status != ERROR_SUCCESS {
            return Err(win_error("read", status));
        }
        if kind != REG_SZ {
            return Ok(RegistryEntry::TypeMismatch { kind });
        }
        bounded_value_size(size)?;

        let mut data = vec![0u8; size as usize];
        let mut read = size;
        let mut status = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                ptr::null(),
                &mut kind,
                data.as_mut_ptr(),
                &mut read,
            )
        };
        if status == ERROR_MORE_DATA {
            bounded_value_size(read)?;
            data.resize(read as usize, 0);
            status = unsafe {
                RegQueryValueExW(
                    key.0,
                    name.as_ptr(),
                    ptr::null(),
                    &mut kind,
                    data.as_mut_ptr(),
                    &mut read,
                )
            };
        }
        if status != ERROR_SUCCESS {
            return Err(win_error("read", status));
        }
        if kind != REG_SZ {
            return Ok(RegistryEntry::TypeMismatch { kind });
        }
        if read as usize > data.len() {
            return Err(RegistryError::Windows {
                operation: "read",
                code: ERROR_MORE_DATA,
            });
        }
        data.truncate(read as usize);
        match decode_registry_string(&data) {
            Ok(value) => Ok(RegistryEntry::String(value)),
            Err(detail) => Ok(RegistryEntry::InvalidString { detail }),
        }
    }

    pub(super) fn write_string(value: &str) -> Result<(), RegistryError> {
        if value.contains('\0') {
            return Err(RegistryError::InvalidArgument {
                detail: "the Run value contains a NUL",
            });
        }
        let mut units: Vec<u16> = value.encode_utf16().collect();
        units.push(0);
        let bytes = units.len().saturating_mul(2);
        if bytes > MAX_VALUE_BYTES as usize {
            return Err(RegistryError::ValueTooLarge {
                limit: MAX_VALUE_BYTES,
            });
        }
        let key = match open_key(RUN_KEY, KEY_READ | KEY_SET_VALUE)? {
            Some(key) => key,
            None => create_key(RUN_KEY)?,
        };
        let name = wide(VALUE_NAME);
        let status = unsafe {
            RegSetValueExW(
                key.0,
                name.as_ptr(),
                0,
                REG_SZ,
                units.as_ptr().cast::<u8>(),
                bytes as u32,
            )
        };
        if status == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(win_error("write", status))
        }
    }

    pub(super) fn delete_value() -> Result<(), RegistryError> {
        let Some(key) = open_key(RUN_KEY, KEY_READ | KEY_SET_VALUE)? else {
            return Ok(());
        };
        let name = wide(VALUE_NAME);
        let status = unsafe { RegDeleteValueW(key.0, name.as_ptr()) };
        if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(win_error("delete", status))
        }
    }

    pub(super) fn read_approval() -> Result<ApprovalEntry, RegistryError> {
        let Some(key) = open_key(STARTUP_APPROVED_RUN_KEY, KEY_READ)? else {
            return Ok(ApprovalEntry::KeyAbsent);
        };
        let name = wide(VALUE_NAME);
        let mut kind = 0u32;
        let mut size = 0u32;
        let status = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                ptr::null(),
                &mut kind,
                ptr::null_mut(),
                &mut size,
            )
        };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(ApprovalEntry::ValueAbsent);
        }
        if status != ERROR_SUCCESS {
            return Err(win_error("read", status));
        }
        if kind != REG_BINARY {
            return Ok(ApprovalEntry::TypeMismatch { kind });
        }
        bounded_approval_size(size)?;
        if size == 0 {
            return Ok(ApprovalEntry::Binary(Vec::new()));
        }

        let mut data = vec![0u8; size as usize];
        let mut read = size;
        let mut status = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                ptr::null(),
                &mut kind,
                data.as_mut_ptr(),
                &mut read,
            )
        };
        if status == ERROR_MORE_DATA {
            bounded_approval_size(read)?;
            data.resize(read as usize, 0);
            status = unsafe {
                RegQueryValueExW(
                    key.0,
                    name.as_ptr(),
                    ptr::null(),
                    &mut kind,
                    data.as_mut_ptr(),
                    &mut read,
                )
            };
        }
        if status != ERROR_SUCCESS {
            return Err(win_error("read", status));
        }
        if kind != REG_BINARY {
            return Ok(ApprovalEntry::TypeMismatch { kind });
        }
        if read as usize > data.len() {
            return Err(RegistryError::Windows {
                operation: "read",
                code: ERROR_MORE_DATA,
            });
        }
        data.truncate(read as usize);
        Ok(ApprovalEntry::Binary(data))
    }

    pub(super) fn write_approval(bytes: &[u8]) -> Result<(), RegistryError> {
        if bytes.is_empty() {
            return Err(RegistryError::InvalidArgument {
                detail: "the StartupApproved value is empty",
            });
        }
        if bytes.len() > MAX_APPROVAL_BYTES as usize {
            return Err(RegistryError::ValueTooLarge {
                limit: MAX_APPROVAL_BYTES,
            });
        }
        let key = match open_key(STARTUP_APPROVED_RUN_KEY, KEY_READ | KEY_SET_VALUE)? {
            Some(key) => key,
            None => create_key(STARTUP_APPROVED_RUN_KEY)?,
        };
        let name = wide(VALUE_NAME);
        let status = unsafe {
            RegSetValueExW(
                key.0,
                name.as_ptr(),
                0,
                REG_BINARY,
                bytes.as_ptr(),
                bytes.len() as u32,
            )
        };
        if status == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(win_error("write", status))
        }
    }

    pub(super) fn delete_approval() -> Result<(), RegistryError> {
        let Some(key) = open_key(STARTUP_APPROVED_RUN_KEY, KEY_READ | KEY_SET_VALUE)? else {
            return Ok(());
        };
        let name = wide(VALUE_NAME);
        let status = unsafe { RegDeleteValueW(key.0, name.as_ptr()) };
        if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(win_error("delete", status))
        }
    }
}

#[cfg(windows)]
impl Registry for SystemRegistry {
    fn read(&self) -> Result<RegistryEntry, RegistryError> {
        platform::read()
    }

    fn write_string(&self, value: &str) -> Result<(), RegistryError> {
        platform::write_string(value)
    }

    fn delete_value(&self) -> Result<(), RegistryError> {
        platform::delete_value()
    }

    fn read_approval(&self) -> Result<ApprovalEntry, RegistryError> {
        platform::read_approval()
    }

    fn write_approval(&self, bytes: &[u8]) -> Result<(), RegistryError> {
        platform::write_approval(bytes)
    }

    fn delete_approval(&self) -> Result<(), RegistryError> {
        platform::delete_approval()
    }
}

/// macOS login items are per-user LaunchAgent property lists. The adapter keeps
/// the same exact-value and read-back contract as the Windows registry: a
/// missing file is absent, an agent that runs anything other than
/// `"<host>" --start-in-tray` is reported verbatim as a conflict, and a
/// malformed or foreign-label file is never overwritten.
#[cfg(target_os = "macos")]
mod macos_platform {
    use super::{
        MAX_COMMAND_UNITS, RegistryEntry, RegistryError, START_IN_TRAY_ARG, quote, quoted_prefix,
        unquote, validate_path,
    };
    use std::fs;
    use std::io::Write;
    use std::path::{Path, PathBuf};

    pub(super) const LABEL: &str = "local.stet.v2.development";
    const MAX_PLIST_BYTES: u64 = 64 * 1024;

    pub(super) fn agent_path() -> Result<PathBuf, RegistryError> {
        let home = std::env::var_os("HOME")
            .filter(|home| !home.is_empty())
            .ok_or(RegistryError::Platform {
                operation: "locate the login item",
                detail: "HOME is not set".into(),
            })?;
        Ok(PathBuf::from(home)
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{LABEL}.plist")))
    }

    fn io_error(operation: &'static str, error: std::io::Error) -> RegistryError {
        if error.kind() == std::io::ErrorKind::PermissionDenied {
            RegistryError::AccessDenied
        } else {
            RegistryError::Platform {
                operation,
                detail: error.to_string(),
            }
        }
    }

    fn render_arguments(arguments: &[String]) -> Result<String, &'static str> {
        if arguments
            .iter()
            .any(|argument| argument.contains('\0') || argument.contains('"'))
        {
            return Err("ProgramArguments contains a control character or quote");
        }
        let rendered = if arguments.len() == 2 && arguments[1] == START_IN_TRAY_ARG {
            format!("{} {}", quote(&arguments[0]), START_IN_TRAY_ARG)
        } else {
            arguments
                .iter()
                .map(|argument| quote(argument))
                .collect::<Vec<_>>()
                .join(" ")
        };
        if rendered.encode_utf16().count() > MAX_COMMAND_UNITS as usize {
            return Err("ProgramArguments exceeds the startup command limit");
        }
        Ok(rendered)
    }

    pub(super) fn read_at(path: &Path) -> Result<RegistryEntry, RegistryError> {
        let metadata = match fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(RegistryEntry::KeyAbsent);
            }
            Err(error) => return Err(io_error("read the login item", error)),
        };
        if metadata.len() > MAX_PLIST_BYTES {
            return Err(RegistryError::ValueTooLarge {
                limit: MAX_PLIST_BYTES as u32,
            });
        }
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(RegistryEntry::KeyAbsent);
            }
            Err(error) => return Err(io_error("read the login item", error)),
        };
        let value = match plist::Value::from_reader(std::io::Cursor::new(bytes.as_slice())) {
            Ok(value) => value,
            Err(_) => {
                return Ok(RegistryEntry::InvalidString {
                    detail: "the login item property list is not valid",
                });
            }
        };
        let Some(dictionary) = value.as_dictionary() else {
            return Ok(RegistryEntry::InvalidString {
                detail: "the login item property list is not a dictionary",
            });
        };
        match dictionary.get("Label").and_then(plist::Value::as_string) {
            Some(label) if label == LABEL => {}
            Some(_) => {
                return Ok(RegistryEntry::InvalidString {
                    detail: "the login item label does not match this app",
                });
            }
            None => {
                return Ok(RegistryEntry::InvalidString {
                    detail: "the login item has no label",
                });
            }
        }
        let Some(arguments) = dictionary.get("ProgramArguments") else {
            return Ok(RegistryEntry::ValueAbsent);
        };
        let Some(items) = arguments.as_array() else {
            return Ok(RegistryEntry::InvalidString {
                detail: "ProgramArguments is not an array",
            });
        };
        let mut arguments = Vec::with_capacity(items.len());
        for item in items {
            let Some(argument) = item.as_string() else {
                return Ok(RegistryEntry::InvalidString {
                    detail: "ProgramArguments contains a non-string value",
                });
            };
            arguments.push(argument.to_owned());
        }
        if arguments.is_empty() {
            return Ok(RegistryEntry::ValueAbsent);
        }
        match render_arguments(&arguments) {
            Ok(rendered) => Ok(RegistryEntry::String(rendered)),
            Err(detail) => Ok(RegistryEntry::InvalidString { detail }),
        }
    }

    fn parse_rendered(value: &str) -> Result<String, RegistryError> {
        let Some((raw_executable, tail)) = quoted_prefix(value) else {
            return Err(RegistryError::InvalidArgument {
                detail: "the startup command does not start with a quoted executable path",
            });
        };
        let Some(executable) = unquote(raw_executable) else {
            return Err(RegistryError::InvalidArgument {
                detail: "the startup executable path is not quoted correctly",
            });
        };
        if tail != format!(" {START_IN_TRAY_ARG}") {
            return Err(RegistryError::InvalidArgument {
                detail: "the startup command must end with --start-in-tray",
            });
        }
        if validate_path(Path::new(&executable), true).is_err() {
            return Err(RegistryError::InvalidArgument {
                detail: "the startup executable path is not an absolute file path",
            });
        }
        Ok(executable)
    }

    pub(super) fn write_at(path: &Path, rendered: &str) -> Result<(), RegistryError> {
        let executable = parse_rendered(rendered)?;
        let mut dictionary = plist::Dictionary::new();
        dictionary.insert("Label".into(), plist::Value::String(LABEL.to_owned()));
        dictionary.insert(
            "ProgramArguments".into(),
            plist::Value::Array(vec![
                plist::Value::String(executable),
                plist::Value::String(START_IN_TRAY_ARG.to_owned()),
            ]),
        );
        dictionary.insert("RunAtLoad".into(), plist::Value::Boolean(true));
        dictionary.insert("KeepAlive".into(), plist::Value::Boolean(false));
        dictionary.insert(
            "LimitLoadToSessionType".into(),
            plist::Value::String("Aqua".into()),
        );
        let mut bytes = Vec::new();
        plist::to_writer_xml(&mut bytes, &plist::Value::Dictionary(dictionary)).map_err(
            |error| RegistryError::Platform {
                operation: "encode the login item",
                detail: error.to_string(),
            },
        )?;
        let Some(directory) = path.parent() else {
            return Err(RegistryError::InvalidArgument {
                detail: "the login item path has no directory",
            });
        };
        fs::create_dir_all(directory)
            .map_err(|error| io_error("create the LaunchAgents folder", error))?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temporary =
            directory.join(format!(".{LABEL}.plist.{}.{stamp}.tmp", std::process::id()));
        let write_result = (|| -> std::io::Result<()> {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            Ok(())
        })();
        if let Err(error) = write_result {
            let _ = fs::remove_file(&temporary);
            return Err(io_error("write the login item", error));
        }
        if let Err(error) = fs::rename(&temporary, path) {
            let _ = fs::remove_file(&temporary);
            return Err(io_error("install the login item", error));
        }
        Ok(())
    }

    pub(super) fn delete_at(path: &Path) -> Result<(), RegistryError> {
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(io_error("remove the login item", error)),
        }
    }
}

#[cfg(target_os = "macos")]
impl Registry for SystemRegistry {
    fn read(&self) -> Result<RegistryEntry, RegistryError> {
        macos_platform::read_at(&macos_platform::agent_path()?)
    }

    fn write_string(&self, value: &str) -> Result<(), RegistryError> {
        macos_platform::write_at(&macos_platform::agent_path()?, value)
    }

    fn delete_value(&self) -> Result<(), RegistryError> {
        macos_platform::delete_at(&macos_platform::agent_path()?)
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
impl Registry for SystemRegistry {
    fn read(&self) -> Result<RegistryEntry, RegistryError> {
        Err(RegistryError::UnsupportedPlatform)
    }

    fn write_string(&self, _value: &str) -> Result<(), RegistryError> {
        Err(RegistryError::UnsupportedPlatform)
    }

    fn delete_value(&self) -> Result<(), RegistryError> {
        Err(RegistryError::UnsupportedPlatform)
    }

    fn read_approval(&self) -> Result<ApprovalEntry, RegistryError> {
        Err(RegistryError::UnsupportedPlatform)
    }

    fn write_approval(&self, _bytes: &[u8]) -> Result<(), RegistryError> {
        Err(RegistryError::UnsupportedPlatform)
    }

    fn delete_approval(&self) -> Result<(), RegistryError> {
        Err(RegistryError::UnsupportedPlatform)
    }
}

#[cfg(all(test, target_os = "macos"))]
mod macos_tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};

    struct ScratchRegistry(PathBuf);

    impl Registry for ScratchRegistry {
        fn read(&self) -> Result<RegistryEntry, RegistryError> {
            macos_platform::read_at(&self.0)
        }

        fn write_string(&self, value: &str) -> Result<(), RegistryError> {
            macos_platform::write_at(&self.0, value)
        }

        fn delete_value(&self) -> Result<(), RegistryError> {
            macos_platform::delete_at(&self.0)
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!("stet-startup-macos-{name}-{stamp}"));
        fs::create_dir_all(&directory).unwrap();
        directory.join("local.stet.v2.development.plist")
    }

    fn command(executable: &str) -> LaunchCommand {
        LaunchCommand::development(executable).unwrap()
    }

    #[test]
    fn missing_agent_is_absent_and_delete_is_idempotent() {
        let path = scratch("missing");
        assert_eq!(
            macos_platform::read_at(&path).unwrap(),
            RegistryEntry::KeyAbsent
        );
        macos_platform::delete_at(&path).unwrap();
        assert_eq!(
            macos_platform::read_at(&path).unwrap(),
            RegistryEntry::KeyAbsent
        );
    }

    #[test]
    fn enable_writes_a_launch_agent_that_round_trips_and_disable_removes_it() {
        let path = scratch("roundtrip");
        let registry = ScratchRegistry(path.clone());
        let executable = "/Applications/My Apps/Stet.app/Contents/MacOS/stet-v2-desktop";
        let expected = command(executable);
        apply_and_save(&registry, &expected, true, || Ok(())).unwrap();
        let written = plist::Value::from_file(&path).unwrap();
        let dictionary = written.as_dictionary().unwrap();
        assert_eq!(
            dictionary.get("Label").and_then(plist::Value::as_string),
            Some("local.stet.v2.development")
        );
        let arguments = dictionary
            .get("ProgramArguments")
            .unwrap()
            .as_array()
            .unwrap();
        assert_eq!(
            arguments
                .iter()
                .filter_map(plist::Value::as_string)
                .collect::<Vec<_>>(),
            vec![executable, "--start-in-tray"]
        );
        assert_eq!(
            dictionary.get("RunAtLoad"),
            Some(&plist::Value::Boolean(true))
        );
        assert_eq!(
            dictionary.get("KeepAlive"),
            Some(&plist::Value::Boolean(false))
        );
        assert_eq!(
            dictionary
                .get("LimitLoadToSessionType")
                .and_then(plist::Value::as_string),
            Some("Aqua")
        );
        assert_eq!(
            macos_platform::read_at(&path).unwrap(),
            RegistryEntry::String(expected.render().to_owned())
        );
        let view = status_from_registry(&registry, Some(true), Ok(&expected));
        assert_eq!(view["effective"], true);
        assert_eq!(view["status"], "enabled");
        assert_eq!(
            view["reason"],
            "Registered to start in the tray when you log in."
        );
        apply_and_save(&registry, &expected, false, || Ok(())).unwrap();
        assert_eq!(
            macos_platform::read_at(&path).unwrap(),
            RegistryEntry::KeyAbsent
        );
        let view = status_from_registry(&registry, Some(false), Ok(&expected));
        assert_eq!(view["effective"], false);
        assert_eq!(view["status"], "disabled");
        assert_eq!(view["reason"], "Login startup is off.");
    }

    #[test]
    fn save_failure_rolls_back_the_launch_agent() {
        let path = scratch("rollback");
        let registry = ScratchRegistry(path.clone());
        let expected = command("/Applications/Stet.app/Contents/MacOS/stet-v2-desktop");
        let error =
            apply_and_save(&registry, &expected, true, || Err("disk full".into())).unwrap_err();
        assert!(error.contains("disk full"));
        assert!(error.contains("previous startup entry was restored"));
        assert_eq!(
            macos_platform::read_at(&path).unwrap(),
            RegistryEntry::KeyAbsent
        );
    }

    #[test]
    fn foreign_agent_is_preserved_until_explicitly_replaced() {
        let path = scratch("foreign");
        let registry = ScratchRegistry(path.clone());
        let mut dictionary = plist::Dictionary::new();
        dictionary.insert(
            "Label".into(),
            plist::Value::String(macos_platform::LABEL.into()),
        );
        dictionary.insert(
            "ProgramArguments".into(),
            plist::Value::Array(vec![plist::Value::String("/usr/bin/true".into())]),
        );
        plist::to_file_xml(&path, &plist::Value::Dictionary(dictionary)).unwrap();
        let before = fs::read(&path).unwrap();
        let expected = command("/Applications/Stet.app/Contents/MacOS/stet-v2-desktop");
        assert!(apply_and_save(&registry, &expected, true, || Ok(())).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        let view = status_from_registry(&registry, Some(true), Ok(&expected));
        assert_eq!(view["status"], "conflict");
        assert_eq!(view["canReplace"], true);
        let registered = view["registered"].as_str().unwrap().to_owned();
        replace_and_save(&registry, &expected, &registered, || Ok(())).unwrap();
        let view = status_from_registry(&registry, Some(true), Ok(&expected));
        assert_eq!(view["status"], "enabled");
        assert_eq!(view["effective"], true);
    }

    #[test]
    fn unreadable_agent_is_preserved() {
        let path = scratch("corrupt");
        fs::write(&path, b"not a property list").unwrap();
        let registry = ScratchRegistry(path.clone());
        let expected = command("/Applications/Stet.app/Contents/MacOS/stet-v2-desktop");
        assert!(apply_and_save(&registry, &expected, true, || Ok(())).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"not a property list");
        let view = status_from_registry(&registry, Some(true), Ok(&expected));
        assert_eq!(view["status"], "conflict");
        assert_eq!(view["effective"], serde_json::Value::Null);
    }

    #[test]
    fn write_refuses_rendered_commands_that_are_not_the_host_launcher() {
        let path = scratch("invalid");
        assert!(macos_platform::write_at(&path, "not quoted").is_err());
        assert!(macos_platform::write_at(&path, "\"/usr/bin/true\" --other").is_err());
        assert!(
            macos_platform::write_at(&path, "\"relative/stet-v2-desktop\" --start-in-tray")
                .is_err()
        );
        assert!(!Path::new(&path).exists());
    }

    #[test]
    fn previous_macos_host_command_is_recognized_as_stale() {
        let current = command("/Applications/Stet.app/Contents/MacOS/stet-v2-desktop");
        let previous = command("/Users/old/Stet.app/Contents/MacOS/stet-v2-desktop");
        assert!(is_previous_stet_command(previous.render()));
        let registry = ScratchRegistry(scratch("stale"));
        apply_and_save(&registry, &previous, true, || Ok(())).unwrap();
        let view = status_from_registry(&registry, Some(true), Ok(&current));
        assert_eq!(view["status"], "stale");
        assert_eq!(view["canReplace"], true);
        assert_eq!(view["registered"], previous.render());
        assert!(
            view["reason"]
                .as_str()
                .unwrap()
                .starts_with("Startup points to a different Stet build")
        );
    }
}

#[cfg(all(test, windows))]
mod approval_tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    struct MockRegistry {
        run: RefCell<RegistryEntry>,
        approval: RefCell<ApprovalEntry>,
        approval_read_error: Option<RegistryError>,
        approval_write_error: Option<RegistryError>,
        corrupt_approval_write: Option<Vec<u8>>,
        run_writes: Cell<usize>,
        run_deletes: Cell<usize>,
        approval_writes: Cell<usize>,
        approval_deletes: Cell<usize>,
    }

    impl MockRegistry {
        fn new(run: RegistryEntry, approval: ApprovalEntry) -> Self {
            Self {
                run: RefCell::new(run),
                approval: RefCell::new(approval),
                approval_read_error: None,
                approval_write_error: None,
                corrupt_approval_write: None,
                run_writes: Cell::new(0),
                run_deletes: Cell::new(0),
                approval_writes: Cell::new(0),
                approval_deletes: Cell::new(0),
            }
        }

        fn run(&self) -> RegistryEntry {
            self.run.borrow().clone()
        }

        fn approval(&self) -> ApprovalEntry {
            self.approval.borrow().clone()
        }
    }

    impl Registry for MockRegistry {
        fn read(&self) -> Result<RegistryEntry, RegistryError> {
            Ok(self.run())
        }

        fn write_string(&self, value: &str) -> Result<(), RegistryError> {
            self.run_writes.set(self.run_writes.get() + 1);
            self.run.replace(RegistryEntry::String(value.to_owned()));
            Ok(())
        }

        fn delete_value(&self) -> Result<(), RegistryError> {
            self.run_deletes.set(self.run_deletes.get() + 1);
            self.run.replace(RegistryEntry::ValueAbsent);
            Ok(())
        }

        fn read_approval(&self) -> Result<ApprovalEntry, RegistryError> {
            match &self.approval_read_error {
                Some(error) => Err(error.clone()),
                None => Ok(self.approval()),
            }
        }

        fn write_approval(&self, bytes: &[u8]) -> Result<(), RegistryError> {
            if let Some(error) = &self.approval_write_error {
                return Err(error.clone());
            }
            self.approval_writes.set(self.approval_writes.get() + 1);
            let stored = self
                .corrupt_approval_write
                .clone()
                .unwrap_or_else(|| bytes.to_vec());
            self.approval.replace(ApprovalEntry::Binary(stored));
            Ok(())
        }

        fn delete_approval(&self) -> Result<(), RegistryError> {
            self.approval_deletes.set(self.approval_deletes.get() + 1);
            self.approval.replace(ApprovalEntry::ValueAbsent);
            Ok(())
        }
    }

    fn dev_command() -> LaunchCommand {
        LaunchCommand::development(
            r"D:\Stet\dist\build-e41a683-20261124T233301\stet-v2-desktop.exe",
        )
        .unwrap()
    }

    fn windows_disabled_bytes(first: u8) -> Vec<u8> {
        vec![
            first, 0, 0, 0, 0xCB, 0x91, 0xFD, 0xCF, 0x9B, 0x75, 0xDD, 0x01,
        ]
    }

    #[test]
    fn startup_approved_odd_first_byte_reports_windows_disabled() {
        let command = dev_command();
        for flag in [0x03u8, 0x05u8, 0x07u8] {
            let registry = MockRegistry::new(
                RegistryEntry::String(command.render().to_owned()),
                ApprovalEntry::Binary(windows_disabled_bytes(flag)),
            );
            let inspected = inspect(&registry, Some(true), &command);
            assert_eq!(
                inspected.registration,
                RegistrationState::DisabledByWindows {
                    command: command.render().to_owned()
                }
            );
            assert!(!inspected.effective());
            assert!(inspected.needs_attention());

            let view = status_from_registry(&registry, Some(true), Ok(&command));
            assert_eq!(view["effective"], false);
            assert_eq!(view["status"], "windows_disabled");
            assert_eq!(view["canReplace"], false);
            assert!(
                view["reason"]
                    .as_str()
                    .unwrap()
                    .contains("Windows Startup Apps")
            );
        }
    }

    #[test]
    fn startup_approved_even_first_byte_or_absent_reports_enabled() {
        let command = dev_command();
        for approval in [
            ApprovalEntry::KeyAbsent,
            ApprovalEntry::ValueAbsent,
            ApprovalEntry::Binary(STARTUP_APPROVED_ENABLED.to_vec()),
            ApprovalEntry::Binary(vec![0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
        ] {
            let registry =
                MockRegistry::new(RegistryEntry::String(command.render().to_owned()), approval);
            let inspected = inspect(&registry, Some(true), &command);
            assert!(inspected.effective());
            assert!(!inspected.needs_attention());
            let view = status_from_registry(&registry, Some(true), Ok(&command));
            assert_eq!(view["effective"], true);
            assert_eq!(view["status"], "enabled");
        }
    }

    #[test]
    fn enable_resets_disabled_approval_even_when_run_value_already_matches() {
        let command = dev_command();
        let disabled = windows_disabled_bytes(0x03);
        let registry = MockRegistry::new(
            RegistryEntry::String(command.render().to_owned()),
            ApprovalEntry::Binary(disabled),
        );
        let outcome = apply(
            &registry,
            &command,
            StartupAction::Enable,
            ExpectedCurrent::Exact(command.render().to_owned()),
        )
        .unwrap();
        assert!(outcome.changed);
        assert!(outcome.registration.effective());
        assert_eq!(registry.run_writes.get(), 0);
        assert_eq!(registry.approval_writes.get(), 1);
        assert_eq!(
            registry.approval(),
            ApprovalEntry::Binary(STARTUP_APPROVED_ENABLED.to_vec())
        );

        let view = status_from_registry(&registry, Some(true), Ok(&command));
        assert_eq!(view["effective"], true);
        assert_eq!(view["status"], "enabled");
    }

    #[test]
    fn enable_from_absent_run_with_disabled_approval_writes_both_and_rolls_back_both_on_save_failure()
     {
        let command = dev_command();
        let disabled = windows_disabled_bytes(0x03);
        let registry = MockRegistry::new(
            RegistryEntry::ValueAbsent,
            ApprovalEntry::Binary(disabled.clone()),
        );
        let error = apply_and_save(&registry, &command, true, || {
            assert_eq!(
                registry.run(),
                RegistryEntry::String(command.render().to_owned())
            );
            assert_eq!(
                registry.approval(),
                ApprovalEntry::Binary(STARTUP_APPROVED_ENABLED.to_vec())
            );
            Err("settings save failed".into())
        })
        .unwrap_err();
        assert!(error.contains("previous startup entry was restored"));
        assert_eq!(registry.run(), RegistryEntry::ValueAbsent);
        assert_eq!(registry.approval(), ApprovalEntry::Binary(disabled));
    }

    #[test]
    fn enable_rolls_back_approval_only_when_run_was_already_present_and_save_fails() {
        let command = dev_command();
        let disabled = windows_disabled_bytes(0x03);
        let registry = MockRegistry::new(
            RegistryEntry::String(command.render().to_owned()),
            ApprovalEntry::Binary(disabled.clone()),
        );
        let error =
            apply_and_save(&registry, &command, true, || Err("save failed".into())).unwrap_err();
        assert!(error.contains("previous startup entry was restored"));
        assert_eq!(registry.run_writes.get(), 0);
        assert_eq!(registry.run_deletes.get(), 0);
        assert_eq!(
            registry.run(),
            RegistryEntry::String(command.render().to_owned())
        );
        assert_eq!(registry.approval(), ApprovalEntry::Binary(disabled));
    }

    #[test]
    fn approval_write_failure_rolls_back_newly_written_run_entry() {
        let command = dev_command();
        let disabled = windows_disabled_bytes(0x03);
        let registry = MockRegistry {
            approval_write_error: Some(RegistryError::AccessDenied),
            ..MockRegistry::new(
                RegistryEntry::ValueAbsent,
                ApprovalEntry::Binary(disabled.clone()),
            )
        };
        let error =
            apply_and_save(&registry, &command, true, || panic!("must not save")).unwrap_err();
        assert!(error.contains("previous startup entry was restored"));
        assert!(!error.contains("concurrently"));
        assert_eq!(registry.run(), RegistryEntry::ValueAbsent);
        assert_eq!(registry.approval(), ApprovalEntry::Binary(disabled));
    }

    #[test]
    fn approval_readback_mismatch_and_concurrent_edit_are_preserved() {
        let command = dev_command();
        let disabled = windows_disabled_bytes(0x03);
        let corrupted = windows_disabled_bytes(0x05);
        let registry = MockRegistry {
            corrupt_approval_write: Some(corrupted.clone()),
            ..MockRegistry::new(
                RegistryEntry::String(command.render().to_owned()),
                ApprovalEntry::Binary(disabled.clone()),
            )
        };
        let error =
            apply_and_save(&registry, &command, true, || panic!("must not save")).unwrap_err();
        assert!(error.contains("concurrently"));
        assert_eq!(registry.approval(), ApprovalEntry::Binary(corrupted));

        // Concurrent edit during save preserves the newer approval while rolling back Run.
        let concurrent_approval = windows_disabled_bytes(0x07);
        let registry =
            MockRegistry::new(RegistryEntry::ValueAbsent, ApprovalEntry::Binary(disabled));
        let error = apply_and_save(&registry, &command, true, || {
            registry
                .approval
                .replace(ApprovalEntry::Binary(concurrent_approval.clone()));
            Err("save failed".into())
        })
        .unwrap_err();
        assert!(error.contains("concurrently"));
        assert_eq!(registry.run(), RegistryEntry::ValueAbsent);
        assert_eq!(
            registry.approval(),
            ApprovalEntry::Binary(concurrent_approval)
        );
    }

    #[test]
    fn approval_type_mismatch_and_read_error_are_reported_and_never_overwritten() {
        let command = dev_command();
        let registry = MockRegistry::new(
            RegistryEntry::String(command.render().to_owned()),
            ApprovalEntry::TypeMismatch { kind: 1 },
        );
        let view = status_from_registry(&registry, Some(true), Ok(&command));
        assert!(view["effective"].is_null());
        assert_eq!(view["status"], "conflict");
        assert!(apply_and_save(&registry, &command, true, || panic!("must not save")).is_err());
        assert_eq!(registry.approval_writes.get(), 0);

        let unreadable = MockRegistry {
            approval_read_error: Some(RegistryError::AccessDenied),
            ..MockRegistry::new(
                RegistryEntry::String(command.render().to_owned()),
                ApprovalEntry::ValueAbsent,
            )
        };
        let view = status_from_registry(&unreadable, Some(true), Ok(&command));
        assert!(view["effective"].is_null());
        assert_eq!(view["status"], "unreadable");
        assert!(unreadable.approval_writes.get() == 0);
    }
}
