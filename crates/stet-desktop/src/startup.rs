//! Per-user Windows startup registration for Stet V2.
//!
//! The only registration this module can touch is
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\StetV2`. V1's `Stet` value is
//! neither read nor written, and no other Run value is enumerated.
//!
//! # Integration rules
//!
//! * `general.startup_requested` is a preference, not an instruction. Importing it
//!   (including an imported `true`) must only display a request. Nothing in this
//!   module reads settings or runs automatically, so no import or launch can
//!   register startup; the parent calls [`apply`] only from an explicit user action.
//! * Resolve the command before mutating: use [`LaunchCommand::installed`] with the
//!   current version's `stet-v2-update.exe` and the install root for a packaged
//!   install, or [`LaunchCommand::development`] for a development executable. The
//!   installed form runs `stet-v2-update launch <root> --start-in-tray`, following `<root>/current`,
//!   so a later update does not need the Run value rewritten. The parent verifies
//!   those files exist; this module performs no file-system access.
//! * Use [`apply_and_save`] for an explicit toggle. It snapshots the Run value,
//!   refuses foreign entries, verifies the write before saving the preference,
//!   and restores its own write on failure only while the result still matches.
//!   Unknown or concurrently changed values are preserved and reported.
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
    left.components().eq(right.components())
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

/// A registry adapter. Tests use an in-memory implementation; production uses
/// [`SystemRegistry`].
pub trait Registry {
    fn read(&self) -> Result<RegistryEntry, RegistryError>;
    fn write_string(&self, value: &str) -> Result<(), RegistryError>;
    fn delete_value(&self) -> Result<(), RegistryError>;
}

/// A Windows registry failure, kept separate from a value-state conflict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryError {
    AccessDenied,
    Windows { operation: &'static str, code: u32 },
    ValueTooLarge { limit: u32 },
    InvalidArgument { detail: &'static str },
    UnsupportedPlatform,
}

impl fmt::Display for RegistryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AccessDenied => write!(formatter, "access to the per-user Run key was denied"),
            Self::Windows { operation, code } => {
                write!(
                    formatter,
                    "registry {operation} failed with Windows error {code}"
                )
            }
            Self::ValueTooLarge { limit } => {
                write!(formatter, "the Run value exceeds the {limit}-byte limit")
            }
            Self::InvalidArgument { detail } => write!(formatter, "{detail}"),
            Self::UnsupportedPlatform => {
                write!(
                    formatter,
                    "Windows registry access is unavailable on this platform"
                )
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

    /// The readable command, when one is present (including a conflicting one).
    pub fn command(&self) -> Option<&str> {
        match self {
            Self::Enabled { command } | Self::Conflict { command } => Some(command),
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
    /// Whether the stored value matches the expected command.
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
        Ok(entry) => state_for(&entry, expected),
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
/// The result is based on a fresh read after the write/delete, not on the request.
pub fn apply(
    registry: &dyn Registry,
    expected: &LaunchCommand,
    action: StartupAction,
    expected_current: ExpectedCurrent,
) -> Result<ApplyOutcome, StartupError> {
    let before = registry.read().map_err(StartupError::Registry)?;
    let before_state = state_for(&before, expected);
    if !matches_expectation(&before, &expected_current) {
        return Err(StartupError::Conflict {
            expected: expected_current,
            actual: before_state,
        });
    }

    let command = expected.render();
    match action {
        StartupAction::Enable => match &before {
            RegistryEntry::String(value) if value == command => {
                return Ok(ApplyOutcome {
                    changed: false,
                    registration: RegistrationState::Enabled {
                        command: value.clone(),
                    },
                });
            }
            RegistryEntry::String(_) | RegistryEntry::KeyAbsent | RegistryEntry::ValueAbsent => {
                registry
                    .write_string(command)
                    .map_err(StartupError::Registry)?
            }
            RegistryEntry::TypeMismatch { .. } | RegistryEntry::InvalidString { .. } => {
                return Err(StartupError::Conflict {
                    expected: expected_current,
                    actual: before_state,
                });
            }
        },
        StartupAction::Disable => match &before {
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
        },
    }

    let after = registry.read().map_err(StartupError::Registry)?;
    let after_state = state_for(&after, expected);
    let verified = match action {
        StartupAction::Enable => matches!(&after, RegistryEntry::String(value) if value == command),
        StartupAction::Disable => after_state.is_absent(),
    };
    if !verified {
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

/// Capture the value before a change so it can be restored if the settings write
/// fails. The snapshot is just the current [`RegistryEntry`].
pub fn snapshot(registry: &dyn Registry) -> Result<RegistryEntry, StartupError> {
    registry.read().map_err(StartupError::Registry)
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
                .is_some_and(|name| name.eq_ignore_ascii_case(HOST_FILE_NAME))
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
            "Windows startup is off.".to_owned(),
            false,
            None,
        ),
        Ok(RegistryEntry::String(value)) if command.accepts(&value) && command.install_root().is_some() && quoted_prefix(&value).and_then(|(path, _)| unquote(path)).is_none_or(|path| !Path::new(&path).is_file()) => (
            Some(false), "disabled", "The registered startup launcher is missing. Use this switch to register the current launcher.".into(), false, None
        ),
        Ok(RegistryEntry::String(value)) if command.accepts(&value) => (
            Some(true),
            "enabled",
            "Registered to start in the tray with Windows.".to_owned(),
            false,
            None,
        ),
        Ok(RegistryEntry::String(value)) if is_previous_stet_command(&value) => (
            Some(false),
            "stale",
            format!("Windows startup points to a different Stet build ({value}). Use this switch to update startup to this build."),
            true,
            Some(value),
        ),
        Ok(RegistryEntry::String(value)) => (
            Some(false),
            "conflict",
            format!("The StetV2 startup entry points to a different command and was preserved. Registered: {value}. Current: {}. An older Stet folder or build can leave this entry behind.", command.render()),
            true,
            Some(value),
        ),
        Ok(RegistryEntry::TypeMismatch { .. } | RegistryEntry::InvalidString { .. }) => (
            None,
            "conflict",
            "The Stet V2 startup entry cannot be safely changed; it was preserved.".into(),
            false,
            None,
        ),
        Err(error) => (
            None,
            "unreadable",
            format!("Windows startup could not be checked: {error}."),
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

fn run_startup_transaction(
    registry: &dyn Registry,
    command: &LaunchCommand,
    action: StartupAction,
    before: &RegistryEntry,
    expected: ExpectedCurrent,
    save: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    use std::cell::Cell;
    struct Tracked<'a> {
        registry: &'a dyn Registry,
        wrote: Cell<bool>,
    }
    impl Registry for Tracked<'_> {
        fn read(&self) -> Result<RegistryEntry, RegistryError> {
            self.registry.read()
        }
        fn write_string(&self, value: &str) -> Result<(), RegistryError> {
            self.registry.write_string(value)?;
            self.wrote.set(true);
            Ok(())
        }
        fn delete_value(&self) -> Result<(), RegistryError> {
            self.registry.delete_value()?;
            self.wrote.set(true);
            Ok(())
        }
    }
    let tracked = Tracked {
        registry,
        wrote: Cell::new(false),
    };
    let result = apply(&tracked, command, action, expected)
        .map_err(|e| e.to_string())
        .and_then(|_| save());
    if let Err(error) = result {
        if !tracked.wrote.get() {
            return Err(error);
        }
        // A newer/foreign edit must survive a failed transaction. Unknown state
        // is also preserved; the caller publishes a fresh inspection afterwards.
        let after = registry
            .read()
            .map_err(|e| format!("{error} Rollback could not inspect the entry: {e}."))?;
        let ours = match action {
            StartupAction::Enable => {
                matches!(&after, RegistryEntry::String(value) if value == command.render())
            }
            StartupAction::Disable => {
                matches!(after, RegistryEntry::KeyAbsent | RegistryEntry::ValueAbsent)
            }
        };
        if !ours {
            return Err(format!(
                "{error} The startup entry changed concurrently; rollback preserved it."
            ));
        }
        restore(registry, before).map_err(|e| format!("{error} Startup rollback failed: {e}."))?;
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
    let expected = match &before {
        RegistryEntry::KeyAbsent | RegistryEntry::ValueAbsent => ExpectedCurrent::Absent,
        RegistryEntry::String(value) if command.accepts(value) => {
            ExpectedCurrent::Exact(value.clone())
        }
        RegistryEntry::String(value) if enabled && is_previous_stet_command(value) => {
            ExpectedCurrent::Exact(value.clone())
        }
        _ => return Err(
            "The existing Stet V2 startup entry conflicts with this build; nothing was changed."
                .into(),
        ),
    };
    let action = if enabled {
        StartupAction::Enable
    } else {
        StartupAction::Disable
    };
    run_startup_transaction(registry, command, action, &before, expected, save)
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
    if !matches!(&before, RegistryEntry::String(value) if value == expected_existing) {
        return Err(
            "The Stet V2 startup entry changed before replacement; nothing was changed.".into(),
        );
    }
    run_startup_transaction(
        registry,
        command,
        StartupAction::Enable,
        &before,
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
    let matches = match (snapshot, &actual) {
        (
            RegistryEntry::KeyAbsent | RegistryEntry::ValueAbsent,
            RegistryEntry::KeyAbsent | RegistryEntry::ValueAbsent,
        ) => true,
        (RegistryEntry::String(expected), RegistryEntry::String(actual)) => expected == actual,
        _ => false,
    };
    if !matches {
        return Err(StartupError::RestoreMismatch {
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
                    "the Run value changed or was not expected; actual state: {actual:?}; expected: {expected:?}"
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
                    "the Run value read back as {actual:?} after writing {expected}"
                )
            }
            Self::RestoreMismatch { expected, actual } => {
                write!(
                    formatter,
                    "restore read back as {actual:?}, expected {expected:?}"
                )
            }
            Self::NotRestorable { entry } => {
                write!(
                    formatter,
                    "this Run value state cannot be restored: {entry:?}"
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
        MAX_VALUE_BYTES, RUN_KEY, RegistryEntry, RegistryError, VALUE_NAME, bounded_value_size,
        decode_registry_string,
    };
    use std::ptr;
    use windows_sys::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS,
    };
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegCreateKeyW,
        RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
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

    fn open_key(access: u32) -> Result<Option<Key>, RegistryError> {
        let subkey = wide(RUN_KEY);
        let mut key: HKEY = ptr::null_mut();
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, access, &mut key) };
        match status {
            ERROR_SUCCESS => Ok(Some(Key(key))),
            ERROR_FILE_NOT_FOUND => Ok(None),
            other => Err(win_error("open", other)),
        }
    }

    fn create_key() -> Result<Key, RegistryError> {
        let subkey = wide(RUN_KEY);
        let mut key: HKEY = ptr::null_mut();
        let status = unsafe { RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut key) };
        if status == ERROR_SUCCESS {
            Ok(Key(key))
        } else {
            Err(win_error("create", status))
        }
    }

    pub(super) fn read() -> Result<RegistryEntry, RegistryError> {
        let Some(key) = open_key(KEY_READ)? else {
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
        let key = match open_key(KEY_READ | KEY_SET_VALUE)? {
            Some(key) => key,
            None => create_key()?,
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
        let Some(key) = open_key(KEY_READ | KEY_SET_VALUE)? else {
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
}

#[cfg(not(windows))]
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
}
