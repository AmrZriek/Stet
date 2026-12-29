#![cfg(windows)]

//! Policy and adapter tests for startup registration.
//!
//! Every test uses the in-memory [`FakeRegistry`]; no test opens HKCU or touches
//! the real Run key. The production adapter is compiled on Windows but is not
//! exercised here.

#[path = "../src/startup.rs"]
#[allow(dead_code)]
mod startup;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

use startup::{
    ApplyOutcome, ExpectedCurrent, LaunchCommand, PathRule, RegistrationState, Registry,
    RegistryEntry, RegistryError, StartupAction, StartupError, StartupInspection,
    UPDATER_FILE_NAME, apply, bounded_value_size, decode_registry_string, inspect, restore,
    snapshot,
};

#[test]
fn transaction_saves_only_after_readback_and_restores_on_save_failure() {
    let command = installed("1.2.3");
    let registry = FakeRegistry::new(RegistryEntry::ValueAbsent);
    let saved = Cell::new(false);
    startup::apply_and_save(&registry, &command, true, || {
        assert_eq!(
            registry.entry(),
            RegistryEntry::String(command.render().into())
        );
        saved.set(true);
        Err("settings save failed".into())
    })
    .unwrap_err();
    assert!(saved.get());
    assert_eq!(registry.entry(), RegistryEntry::ValueAbsent);
    assert_eq!((registry.writes.get(), registry.deletes.get()), (1, 1));
}

#[test]
fn transaction_never_overwrites_a_foreign_value_or_rolls_back_a_newer_writer() {
    let command = installed("1.2.3");
    let foreign = RegistryEntry::String("foreign command".into());
    let registry = FakeRegistry::new(foreign.clone());
    startup::apply_and_save(&registry, &command, true, || panic!("must not save")).unwrap_err();
    assert_eq!((registry.writes.get(), registry.deletes.get()), (0, 0));
    *registry.entry.borrow_mut() = RegistryEntry::ValueAbsent;
    let error = startup::apply_and_save(&registry, &command, true, || {
        *registry.entry.borrow_mut() = foreign.clone();
        Err("save failed".into())
    })
    .unwrap_err();
    assert!(error.contains("concurrently"));
    assert_eq!(registry.entry(), foreign);
    assert_eq!(registry.deletes.get(), 0);
}

#[test]
fn transaction_keeps_a_foreign_readback_and_restores_a_failed_disable() {
    let command = installed("1.2.3");
    let registry = FakeRegistry {
        corrupt_write: Some("foreign command"),
        ..FakeRegistry::new(RegistryEntry::ValueAbsent)
    };
    startup::apply_and_save(&registry, &command, true, || panic!("readback failed")).unwrap_err();
    assert_eq!(
        registry.entry(),
        RegistryEntry::String("foreign command".into())
    );
    assert_eq!(registry.deletes.get(), 0);
    let prior = RegistryEntry::String(command.render().into());
    let registry = FakeRegistry::new(prior.clone());
    startup::apply_and_save(&registry, &command, false, || Err("save failed".into())).unwrap_err();
    assert_eq!(registry.entry(), prior);
}

#[test]
fn status_distinguishes_imported_requests_from_registration_and_unknown() {
    let command = installed("1.2.3");
    let view = startup::status(Some(true), Ok(&command), Ok(RegistryEntry::ValueAbsent));
    assert_eq!(view["requested"], true);
    assert_eq!(view["effective"], false);
    assert!(
        view["reason"]
            .as_str()
            .unwrap()
            .contains("has not been applied")
    );
    let view = startup::status(Some(true), Ok(&command), Err(RegistryError::AccessDenied));
    assert!(view["effective"].is_null());
    assert_eq!(view["status"], "unreadable");
    let view = startup::status(
        Some(false),
        Err("launcher missing"),
        Ok(RegistryEntry::ValueAbsent),
    );
    assert!(view["effective"].is_null());
    assert_eq!(view["status"], "unavailable");
    let view = startup::status(
        Some(true),
        Ok(&command),
        Ok(RegistryEntry::String("foreign command".into())),
    );
    assert_eq!(view["status"], "conflict");
    assert_eq!(view["canReplace"], true);
    assert_eq!(view["registered"], "foreign command");
    assert!(!view["reason"].as_str().unwrap().contains("Use this switch"));
    let previous_stet =
        r#""D:\Stet\dist\build-1234567-20261115T000000\stet-v2-desktop.exe" --start-in-tray"#;
    let stale_view = startup::status(
        Some(true),
        Ok(&command),
        Ok(RegistryEntry::String(previous_stet.into())),
    );
    assert_eq!(stale_view["status"], "stale");
    assert_eq!(stale_view["effective"], false);
    assert_eq!(stale_view["canReplace"], true);
    assert_eq!(stale_view["registered"], previous_stet);
    assert!(
        stale_view["reason"]
            .as_str()
            .unwrap()
            .contains("Use this switch")
    );
}

#[test]
fn stale_stet_entry_retargets_on_enable_but_foreign_or_disable_refuses_and_replace_requires_match()
{
    let command = installed("1.2.3");
    let previous_stet =
        r#""D:\Stet\dist\build-1234567-20261115T000000\stet-v2-desktop.exe" --start-in-tray"#;
    // Disabling over a stale build's entry refuses rather than removing another build's entry.
    let registry = FakeRegistry::new(RegistryEntry::String(previous_stet.into()));
    assert!(
        startup::apply_and_save(&registry, &command, false, || panic!("must not save")).is_err()
    );
    assert_eq!(
        registry.entry(),
        RegistryEntry::String(previous_stet.into())
    );
    // Enabling over a stale build's entry atomically retargets it to the current build.
    startup::apply_and_save(&registry, &command, true, || Ok(())).unwrap();
    assert_eq!(
        registry.entry(),
        RegistryEntry::String(command.render().into())
    );

    // Explicitly replacing a foreign command requires exact compare-and-swap match.
    let foreign = "foreign command";
    let registry = FakeRegistry::new(RegistryEntry::String(foreign.into()));
    assert!(
        startup::replace_and_save(&registry, &command, "different command", || {
            panic!("must not save on stale expected token")
        })
        .is_err()
    );
    assert_eq!(registry.entry(), RegistryEntry::String(foreign.into()));
    startup::replace_and_save(&registry, &command, foreign, || Ok(())).unwrap();
    assert_eq!(
        registry.entry(),
        RegistryEntry::String(command.render().into())
    );

    // Concurrent save failure restores the replaced foreign entry.
    let registry = FakeRegistry::new(RegistryEntry::String(foreign.into()));
    assert!(
        startup::replace_and_save(&registry, &command, foreign, || Err("save failed".into()))
            .is_err()
    );
    assert_eq!(registry.entry(), RegistryEntry::String(foreign.into()));
}

fn profile(name: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("stet-startup-{name}-{stamp}"));
    std::fs::create_dir_all(&root).unwrap();
    root
}

#[test]
fn host_explicit_toggle_reopens_exact_preference_and_generic_action_cannot_bypass_it() {
    use stet_v2_desktop::state::Host;
    // Use the exported module's trait for the real host integration seam.
    struct Adapter<'a>(&'a FakeRegistry);
    impl stet_v2_desktop::startup::Registry for Adapter<'_> {
        fn read(
            &self,
        ) -> Result<stet_v2_desktop::startup::RegistryEntry, stet_v2_desktop::startup::RegistryError>
        {
            Ok(match self.0.entry() {
                RegistryEntry::String(s) => stet_v2_desktop::startup::RegistryEntry::String(s),
                _ => stet_v2_desktop::startup::RegistryEntry::ValueAbsent,
            })
        }
        fn write_string(&self, value: &str) -> Result<(), stet_v2_desktop::startup::RegistryError> {
            self.0.write_string(value).unwrap();
            Ok(())
        }
        fn delete_value(&self) -> Result<(), stet_v2_desktop::startup::RegistryError> {
            self.0.delete_value().unwrap();
            Ok(())
        }
    }
    let root = profile("host");
    let registry = FakeRegistry::new(RegistryEntry::ValueAbsent);
    let command =
        stet_v2_desktop::startup::LaunchCommand::development(r"C:\Stet\stet-v2-desktop.exe")
            .unwrap();
    let mut host = Host::open(root.clone(), None);
    let mut view = serde_json::json!({});
    assert!(
        host.action(
            &mut view,
            "settings_set",
            &serde_json::json!({"path":"general.startup_requested","value":true})
        )
        .is_err()
    );
    assert_eq!(registry.writes.get(), 0);
    host.set_startup(&Adapter(&registry), &command, true)
        .unwrap();
    assert_eq!(host.startup["effective"], true);
    assert_eq!(
        Host::open(root.clone(), None)
            .settings
            .boolean("general.startup_requested"),
        Some(true)
    );
    host.settings.reset_section("general").unwrap();
    assert_eq!(
        host.settings.boolean("general.startup_requested"),
        Some(true)
    );
    host.set_startup(&Adapter(&registry), &command, false)
        .unwrap();
    assert_eq!(
        Host::open(root.clone(), None)
            .settings
            .boolean("general.startup_requested"),
        Some(false)
    );
    *registry.entry.borrow_mut() = RegistryEntry::String("foreign command".into());
    assert!(
        host.action(
            &mut view,
            "startup_replace",
            &serde_json::json!({"expected":"foreign command"})
        )
        .is_err()
    );
    assert_eq!(
        registry.entry(),
        RegistryEntry::String("foreign command".into())
    );
    host.replace_startup(&Adapter(&registry), &command, "foreign command")
        .unwrap();
    assert_eq!(host.startup["effective"], true);
    assert_eq!(
        Host::open(root, None)
            .settings
            .boolean("general.startup_requested"),
        Some(true)
    );
}

#[test]
fn command_resolution_refuses_missing_launcher_and_follows_installed_current_pointer() {
    let root = profile("resolve");
    let version = root.join("versions/1.2.3");
    std::fs::create_dir_all(&version).unwrap();
    let executable = version.join("stet-v2-desktop.exe");
    assert!(startup::resolve_command(&executable).is_err());
    std::fs::write(&executable, b"fixture").unwrap();
    assert!(
        startup::resolve_command(&executable)
            .unwrap_err()
            .contains("launcher")
    );
    std::fs::write(version.join(UPDATER_FILE_NAME), b"fixture").unwrap();
    assert!(
        startup::resolve_command(&executable).is_err(),
        "no current pointer"
    );
    std::fs::write(
        root.join("current"),
        b"stet-update-pointer 1\nversion 1.2.3\n",
    )
    .unwrap();
    let command = startup::resolve_command(&executable).unwrap();
    assert_eq!(command.install_root(), Some(root.as_path()));
    assert!(command.render().ends_with(" --start-in-tray"));
    let standalone = root.join("stet-v2-desktop.exe");
    std::fs::write(&standalone, b"fixture").unwrap();
    assert!(
        startup::resolve_command(&standalone)
            .unwrap()
            .install_root()
            .is_none()
    );
}

struct FakeRegistry {
    entry: RefCell<RegistryEntry>,
    read_error: Option<RegistryError>,
    write_error: Option<RegistryError>,
    delete_error: Option<RegistryError>,
    corrupt_write: Option<&'static str>,
    writes: Cell<usize>,
    deletes: Cell<usize>,
}

impl FakeRegistry {
    fn new(entry: RegistryEntry) -> Self {
        Self {
            entry: RefCell::new(entry),
            read_error: None,
            write_error: None,
            delete_error: None,
            corrupt_write: None,
            writes: Cell::new(0),
            deletes: Cell::new(0),
        }
    }

    fn entry(&self) -> RegistryEntry {
        self.entry.borrow().clone()
    }
}

impl Registry for FakeRegistry {
    fn read(&self) -> Result<RegistryEntry, RegistryError> {
        match &self.read_error {
            Some(error) => Err(error.clone()),
            None => Ok(self.entry()),
        }
    }

    fn write_string(&self, value: &str) -> Result<(), RegistryError> {
        if let Some(error) = &self.write_error {
            return Err(error.clone());
        }
        self.writes.set(self.writes.get() + 1);
        let stored = self.corrupt_write.unwrap_or(value);
        self.entry.replace(RegistryEntry::String(stored.to_owned()));
        Ok(())
    }

    fn delete_value(&self) -> Result<(), RegistryError> {
        if let Some(error) = &self.delete_error {
            return Err(error.clone());
        }
        self.deletes.set(self.deletes.get() + 1);
        self.entry.replace(RegistryEntry::ValueAbsent);
        Ok(())
    }
}

fn install_root() -> PathBuf {
    PathBuf::from(r"C:\Users\Amr\AppData\Local\Programs\StetV2")
}

fn updater(root: &Path, version: &str) -> PathBuf {
    root.join("versions")
        .join(version)
        .join("stet-v2-update.exe")
}

fn installed(version: &str) -> LaunchCommand {
    LaunchCommand::installed(updater(&install_root(), version), install_root()).unwrap()
}

fn inspect_entry(entry: RegistryEntry, requested: Option<bool>) -> StartupInspection {
    let expected = installed("1.2.3");
    let registry = FakeRegistry::new(entry);
    inspect(&registry, requested, &expected)
}

#[test]
fn development_command_quotes_spaces_and_unicode() {
    let command =
        LaunchCommand::development(r"C:\Program Files\Stet V2\vérsion\stet-v2-desktop.exe")
            .unwrap();
    assert_eq!(
        command.render(),
        "\"C:\\Program Files\\Stet V2\\vérsion\\stet-v2-desktop.exe\" --start-in-tray"
    );
    assert!(command.accepts(command.render()));
    assert!(command.install_root().is_none());
}

#[test]
fn installed_command_quotes_root_and_accepts_previous_updater_version() {
    let expected = installed("1.2.3");
    assert_eq!(
        expected.render(),
        format!(
            "\"{}\" launch \"{}\" --start-in-tray",
            updater(&install_root(), "1.2.3").display(),
            install_root().display()
        )
    );
    assert_eq!(expected.install_root(), Some(install_root().as_path()));

    let older = installed("1.1.0").render().to_owned();
    assert!(expected.accepts(&older));

    let different_root = updater(&PathBuf::from(r"C:\Other\StetV2"), "1.2.3");
    let foreign = format!(
        "\"{}\" launch \"{}\"",
        different_root.display(),
        r"C:\Other\StetV2"
    );
    assert!(!expected.accepts(&foreign));
}

#[test]
fn installed_command_doubles_trailing_directory_backslash() {
    let root = PathBuf::from(r"C:\Program Files\Stet V2\");
    let command = LaunchCommand::installed(updater(&root, "1.2.3"), &root).unwrap();
    assert!(
        command
            .render()
            .ends_with("\" launch \"C:\\Program Files\\Stet V2\\\\\" --start-in-tray"),
        "unexpected render: {}",
        command.render()
    );
    assert!(command.accepts(command.render()));
}

#[test]
fn rejects_relative_nul_quote_and_traversal_paths() {
    let relative = LaunchCommand::development(r"relative\stet-v2-desktop.exe").unwrap_err();
    assert!(matches!(
        relative,
        StartupError::Path {
            rule: PathRule::Relative,
            ..
        }
    ));

    let with_nul = LaunchCommand::development("C:\\bad\0name\\stet-v2-desktop.exe").unwrap_err();
    assert!(matches!(
        with_nul,
        StartupError::Path {
            rule: PathRule::Nul,
            ..
        }
    ));

    let with_quote = LaunchCommand::development("C:\\bad\"name\\stet-v2-desktop.exe").unwrap_err();
    assert!(matches!(
        with_quote,
        StartupError::Path {
            rule: PathRule::Quote,
            ..
        }
    ));

    let traversal =
        LaunchCommand::development("C:\\Program Files\\..\\stet-v2-desktop.exe").unwrap_err();
    assert!(matches!(
        traversal,
        StartupError::Path {
            rule: PathRule::ParentTraversal,
            ..
        }
    ));
}

#[test]
fn rejects_updater_outside_installer_layout() {
    let root = install_root();
    let wrong_name = root
        .join("versions")
        .join("1.2.3")
        .join("stet-v2-desktop.exe");
    let error = LaunchCommand::installed(wrong_name, &root).unwrap_err();
    assert!(matches!(
        error,
        StartupError::Path {
            rule: PathRule::WrongUpdaterName,
            ..
        }
    ));

    let beside_versions = root.join(UPDATER_FILE_NAME);
    let error = LaunchCommand::installed(beside_versions, &root).unwrap_err();
    assert!(matches!(
        error,
        StartupError::Path {
            rule: PathRule::NotInstalledLayout,
            ..
        }
    ));
}

#[test]
fn inspection_separates_requested_effective_and_conflict() {
    let expected = installed("1.2.3");
    let ours = expected.render().to_owned();

    let absent = inspect_entry(RegistryEntry::KeyAbsent, Some(true));
    assert_eq!(absent.registration, RegistrationState::KeyAbsent);
    assert!(!absent.effective());
    assert!(absent.needs_attention());

    let disabled = inspect_entry(RegistryEntry::ValueAbsent, Some(true));
    assert_eq!(disabled.registration, RegistrationState::Disabled);
    assert!(disabled.needs_attention());

    let enabled = inspect_entry(RegistryEntry::String(ours.clone()), Some(true));
    assert_eq!(
        enabled.registration,
        RegistrationState::Enabled {
            command: ours.clone()
        }
    );
    assert!(enabled.effective());
    assert!(!enabled.needs_attention());

    let enabled_not_requested = inspect_entry(RegistryEntry::String(ours), Some(false));
    assert!(enabled_not_requested.effective());
    assert!(enabled_not_requested.needs_attention());

    let conflict = inspect_entry(
        RegistryEntry::String(r"C:\Other\stet-v2-desktop.exe".into()),
        Some(true),
    );
    assert!(matches!(
        conflict.registration,
        RegistrationState::Conflict { .. }
    ));
    assert!(conflict.needs_attention());

    let type_mismatch = inspect_entry(RegistryEntry::TypeMismatch { kind: 2 }, Some(false));
    assert_eq!(
        type_mismatch.registration,
        RegistrationState::TypeMismatch { kind: 2 }
    );
    assert!(type_mismatch.needs_attention());

    let invalid = inspect_entry(
        RegistryEntry::InvalidString {
            detail: "value contains an embedded NUL",
        },
        Some(true),
    );
    assert!(matches!(
        invalid.registration,
        RegistrationState::InvalidValue { .. }
    ));

    let unknown_request = inspect_entry(RegistryEntry::ValueAbsent, None);
    assert!(unknown_request.requested.is_none());
    assert!(unknown_request.needs_attention());

    let unreadable = FakeRegistry {
        read_error: Some(RegistryError::AccessDenied),
        ..FakeRegistry::new(RegistryEntry::ValueAbsent)
    };
    let unreadable = inspect(&unreadable, Some(false), &expected);
    assert!(matches!(
        unreadable.registration,
        RegistrationState::Unreadable {
            error: RegistryError::AccessDenied
        }
    ));
    assert!(unreadable.needs_attention());
}

#[test]
fn installed_inspection_accepts_an_older_updater_for_the_same_root() {
    let expected = installed("1.2.3");
    let older = installed("1.1.0").render().to_owned();
    let registry = FakeRegistry::new(RegistryEntry::String(older));
    let result = inspect(&registry, Some(true), &expected);
    assert!(result.effective());
    assert!(matches!(
        result.registration,
        RegistrationState::Enabled { .. }
    ));
}

#[test]
fn enable_absent_writes_exact_command_and_verifies_readback() {
    let expected = installed("1.2.3");
    let registry = FakeRegistry::new(RegistryEntry::KeyAbsent);
    let outcome = apply(
        &registry,
        &expected,
        StartupAction::Enable,
        ExpectedCurrent::Absent,
    )
    .unwrap();
    assert!(outcome.changed);
    assert_eq!(
        outcome.registration,
        RegistrationState::Enabled {
            command: expected.render().to_owned()
        }
    );
    assert_eq!(registry.writes.get(), 1);
    assert_eq!(
        registry.entry(),
        RegistryEntry::String(expected.render().to_owned())
    );
}

#[test]
fn enable_is_idempotent_when_the_expected_value_is_already_present() {
    let expected = installed("1.2.3");
    let registry = FakeRegistry::new(RegistryEntry::String(expected.render().to_owned()));
    let outcome = apply(
        &registry,
        &expected,
        StartupAction::Enable,
        ExpectedCurrent::Exact(expected.render().to_owned()),
    )
    .unwrap();
    assert!(!outcome.changed);
    assert_eq!(registry.writes.get(), 0);
    assert!(outcome.registration.effective());
}

#[test]
fn unexpected_value_is_not_overwritten_without_exact_confirmation() {
    let expected = installed("1.2.3");
    let foreign = r"C:\Other\stet-v2-desktop.exe".to_owned();
    let registry = FakeRegistry::new(RegistryEntry::String(foreign.clone()));
    let error = apply(
        &registry,
        &expected,
        StartupAction::Enable,
        ExpectedCurrent::Absent,
    )
    .unwrap_err();
    assert!(matches!(
        error,
        StartupError::Conflict {
            actual: RegistrationState::Conflict { .. },
            ..
        }
    ));
    assert_eq!(registry.writes.get(), 0);
    assert_eq!(registry.entry(), RegistryEntry::String(foreign));
}

#[test]
fn exact_foreign_confirmation_allows_enable_replacement() {
    let expected = installed("1.2.3");
    let foreign = r"C:\Other\stet-v2-desktop.exe".to_owned();
    let registry = FakeRegistry::new(RegistryEntry::String(foreign.clone()));
    let outcome = apply(
        &registry,
        &expected,
        StartupAction::Enable,
        ExpectedCurrent::Exact(foreign),
    )
    .unwrap();
    assert!(outcome.changed);
    assert_eq!(registry.writes.get(), 1);
    assert_eq!(
        registry.entry(),
        RegistryEntry::String(expected.render().to_owned())
    );
}

#[test]
fn type_mismatch_is_never_written_even_with_a_string_confirmation() {
    let expected = installed("1.2.3");
    let registry = FakeRegistry::new(RegistryEntry::TypeMismatch { kind: 2 });
    let error = apply(
        &registry,
        &expected,
        StartupAction::Enable,
        ExpectedCurrent::Exact(expected.render().to_owned()),
    )
    .unwrap_err();
    assert!(matches!(error, StartupError::Conflict { .. }));
    assert_eq!(registry.writes.get(), 0);
    assert_eq!(registry.entry(), RegistryEntry::TypeMismatch { kind: 2 });
}

#[test]
fn disable_removes_only_the_verified_own_command() {
    let expected = installed("1.2.3");
    let registry = FakeRegistry::new(RegistryEntry::String(expected.render().to_owned()));
    let outcome = apply(
        &registry,
        &expected,
        StartupAction::Disable,
        ExpectedCurrent::Exact(expected.render().to_owned()),
    )
    .unwrap();
    assert!(outcome.changed);
    assert_eq!(registry.deletes.get(), 1);
    assert_eq!(outcome.registration, RegistrationState::Disabled);
    assert_eq!(registry.entry(), RegistryEntry::ValueAbsent);
}

#[test]
fn disable_refuses_a_foreign_value_even_with_its_exact_text() {
    let expected = installed("1.2.3");
    let foreign = r"C:\Other\stet-v2-desktop.exe".to_owned();
    let registry = FakeRegistry::new(RegistryEntry::String(foreign.clone()));
    let error = apply(
        &registry,
        &expected,
        StartupAction::Disable,
        ExpectedCurrent::Exact(foreign.clone()),
    )
    .unwrap_err();
    assert!(matches!(
        error,
        StartupError::ForeignValueRefused { command } if command == foreign
    ));
    assert_eq!(registry.deletes.get(), 0);
}

#[test]
fn disable_absent_is_a_verified_no_op() {
    let expected = installed("1.2.3");
    let registry = FakeRegistry::new(RegistryEntry::ValueAbsent);
    let outcome = apply(
        &registry,
        &expected,
        StartupAction::Disable,
        ExpectedCurrent::Absent,
    )
    .unwrap();
    assert!(!outcome.changed);
    assert_eq!(registry.deletes.get(), 0);
    assert_eq!(outcome.registration, RegistrationState::Disabled);
}

#[test]
fn disable_removes_an_older_installed_updater_for_the_same_root() {
    let expected = installed("1.2.3");
    let older = installed("1.1.0").render().to_owned();
    let registry = FakeRegistry::new(RegistryEntry::String(older.clone()));
    let outcome = apply(
        &registry,
        &expected,
        StartupAction::Disable,
        ExpectedCurrent::Exact(older),
    )
    .unwrap();
    assert!(outcome.changed);
    assert_eq!(registry.deletes.get(), 1);
    assert_eq!(outcome.registration, RegistrationState::Disabled);
}

#[test]
fn explicit_enable_refreshes_an_older_installed_updater() {
    let expected = installed("1.2.3");
    let older = installed("1.1.0").render().to_owned();
    let registry = FakeRegistry::new(RegistryEntry::String(older.clone()));
    let outcome = apply(
        &registry,
        &expected,
        StartupAction::Enable,
        ExpectedCurrent::Exact(older.clone()),
    )
    .unwrap();
    assert!(outcome.changed);
    assert_eq!(registry.writes.get(), 1);
    assert_eq!(
        outcome.registration,
        RegistrationState::Enabled {
            command: expected.render().into()
        }
    );
}

#[test]
fn inspect_and_snapshot_are_read_only() {
    let expected = installed("1.2.3");
    let registry = FakeRegistry::new(RegistryEntry::ValueAbsent);
    let inspection = inspect(&registry, Some(true), &expected);
    assert_eq!(inspection.registration, RegistrationState::Disabled);
    let _ = snapshot(&registry).unwrap();
    assert_eq!(registry.writes.get(), 0);
    assert_eq!(registry.deletes.get(), 0);
}

#[test]
fn command_length_is_bounded_before_write() {
    let root = PathBuf::from(format!(r"C:\{}", "a".repeat(20_000)));
    let updater = updater(&root, "1.2.3");
    let error = LaunchCommand::installed(updater, root).unwrap_err();
    assert!(matches!(
        error,
        StartupError::CommandTooLong { limit } if limit == startup::MAX_COMMAND_UNITS
    ));
}

#[test]
fn run_command_limit_counts_utf16_including_quotes_and_arguments() {
    let base = LaunchCommand::development(r"C:\a.exe")
        .unwrap()
        .render()
        .encode_utf16()
        .count();
    let path = format!(
        "C:\\{}a.exe",
        "x".repeat(startup::MAX_COMMAND_UNITS as usize - base)
    );
    assert_eq!(
        LaunchCommand::development(&path)
            .unwrap()
            .render()
            .encode_utf16()
            .count(),
        startup::MAX_COMMAND_UNITS as usize
    );
    assert!(LaunchCommand::development(path.replace("a.exe", "😀a.exe")).is_err());
}

#[test]
fn rejects_an_updater_outside_the_supplied_install_root() {
    let other_root = PathBuf::from(r"C:\Other\StetV2");
    let error =
        LaunchCommand::installed(updater(&install_root(), "1.2.3"), other_root).unwrap_err();
    assert!(matches!(
        error,
        StartupError::Path {
            rule: PathRule::NotInstalledLayout,
            ..
        }
    ));
}

#[test]
fn readback_mismatch_is_reported_instead_of_claiming_success() {
    let expected = installed("1.2.3");
    let registry = FakeRegistry {
        corrupt_write: Some(r"C:\Other\stet-v2-desktop.exe"),
        ..FakeRegistry::new(RegistryEntry::KeyAbsent)
    };
    let error = apply(
        &registry,
        &expected,
        StartupAction::Enable,
        ExpectedCurrent::Absent,
    )
    .unwrap_err();
    assert!(matches!(
        error,
        StartupError::ReadBackMismatch {
            actual: RegistrationState::Conflict { .. },
            ..
        }
    ));
}

#[test]
fn snapshot_and_restore_return_the_prior_string() {
    let expected = installed("1.2.3");
    let prior = r"C:\Other\stet-v2-desktop.exe".to_owned();
    let registry = FakeRegistry::new(RegistryEntry::String(prior.clone()));
    let previous = snapshot(&registry).unwrap();
    apply(
        &registry,
        &expected,
        StartupAction::Enable,
        ExpectedCurrent::Exact(prior.clone()),
    )
    .unwrap();
    assert_eq!(
        registry.entry(),
        RegistryEntry::String(expected.render().to_owned())
    );
    restore(&registry, &previous).unwrap();
    assert_eq!(registry.entry(), RegistryEntry::String(prior));
}

#[test]
fn snapshot_and_restore_absent_states() {
    let expected = installed("1.2.3");

    let registry = FakeRegistry::new(RegistryEntry::ValueAbsent);
    let previous = snapshot(&registry).unwrap();
    apply(
        &registry,
        &expected,
        StartupAction::Enable,
        ExpectedCurrent::Absent,
    )
    .unwrap();
    restore(&registry, &previous).unwrap();
    assert_eq!(registry.entry(), RegistryEntry::ValueAbsent);

    let registry = FakeRegistry::new(RegistryEntry::KeyAbsent);
    let previous = snapshot(&registry).unwrap();
    apply(
        &registry,
        &expected,
        StartupAction::Enable,
        ExpectedCurrent::Absent,
    )
    .unwrap();
    restore(&registry, &previous).unwrap();
    assert_eq!(registry.entry(), RegistryEntry::ValueAbsent);
    assert_eq!(registry.deletes.get(), 1);
}

#[test]
fn non_restorable_snapshot_is_rejected() {
    let available = FakeRegistry::new(RegistryEntry::TypeMismatch { kind: 3 });
    let before = snapshot(&available).unwrap();
    let error = restore(&available, &before).unwrap_err();
    assert!(matches!(error, StartupError::NotRestorable { .. }));

    let invalid = FakeRegistry::new(RegistryEntry::InvalidString {
        detail: "value is not valid UTF-16",
    });
    let before = snapshot(&invalid).unwrap();
    let error = restore(&invalid, &before).unwrap_err();
    assert!(matches!(error, StartupError::NotRestorable { .. }));
}

#[test]
fn restore_verifies_the_readback() {
    let prior = RegistryEntry::String(r"C:\Other\stet-v2-desktop.exe".into());
    let registry = FakeRegistry {
        corrupt_write: Some(r"C:\Different\stet-v2-desktop.exe"),
        ..FakeRegistry::new(prior.clone())
    };
    let error = restore(&registry, &prior).unwrap_err();
    assert!(matches!(error, StartupError::RestoreMismatch { .. }));
}

#[test]
fn registry_failures_are_preserved_as_registry_errors() {
    let expected = installed("1.2.3");
    let registry = FakeRegistry {
        write_error: Some(RegistryError::AccessDenied),
        ..FakeRegistry::new(RegistryEntry::ValueAbsent)
    };
    let error = apply(
        &registry,
        &expected,
        StartupAction::Enable,
        ExpectedCurrent::Absent,
    )
    .unwrap_err();
    assert!(matches!(
        error,
        StartupError::Registry(RegistryError::AccessDenied)
    ));
}

#[test]
fn registry_string_decoding_is_exact_and_bounded() {
    let encode =
        |units: &[u16]| -> Vec<u8> { units.iter().flat_map(|unit| unit.to_le_bytes()).collect() };

    let stet = encode(&[b'S' as u16, b't' as u16, b'e' as u16, b't' as u16, 0]);
    assert_eq!(decode_registry_string(&stet), Ok("Stet".into()));

    let trailing_zeros = encode(&[b'A' as u16, 0, 0]);
    assert_eq!(decode_registry_string(&trailing_zeros), Ok("A".into()));

    let odd = [0x41u8];
    assert_eq!(
        decode_registry_string(&odd),
        Err("value data has an odd byte length")
    );

    let embedded_nul = encode(&[b'A' as u16, 0, b'B' as u16, 0]);
    assert_eq!(
        decode_registry_string(&embedded_nul),
        Err("value contains an embedded NUL")
    );

    let unpaired_surrogate = encode(&[0xD800, 0]);
    assert_eq!(
        decode_registry_string(&unpaired_surrogate),
        Err("value is not valid UTF-16")
    );

    assert!(bounded_value_size(startup::MAX_VALUE_BYTES).is_ok());
    assert!(matches!(
        bounded_value_size(startup::MAX_VALUE_BYTES + 1),
        Err(RegistryError::ValueTooLarge { .. })
    ));
}

#[test]
fn apply_outcome_is_the_verified_state_not_the_request() {
    let expected = installed("1.2.3");
    let registry = FakeRegistry::new(RegistryEntry::ValueAbsent);
    let ApplyOutcome {
        changed,
        registration,
    } = apply(
        &registry,
        &expected,
        StartupAction::Enable,
        ExpectedCurrent::Absent,
    )
    .unwrap();
    assert!(changed);
    assert_eq!(
        registration,
        RegistrationState::Enabled {
            command: expected.render().to_owned()
        }
    );
}
