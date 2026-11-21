#![cfg_attr(windows, windows_subsystem = "windows")]
//! Command-line surface for release staging.
//!
//! This tool exists so the packaging steps are runnable and reviewable rather than
//! described. It performs no signing and no network access; `install` refuses an
//! unsigned payload unless the development flag is passed, in which case it says so.

use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;

use stet_v2_update::extract::extract_archive;
use stet_v2_update::manifest::{MANIFEST_FILE_NAME, PayloadManifest};
use stet_v2_update::version::Version;
use stet_v2_update::{
    ExtractionPolicy, InstallRoot, OWNER_BLOCKED_RELEASE_STEPS, UpdateError, VerificationPolicy,
};

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    // Login launches stay invisible. Interactive commands retain their parent's
    // console; explicit redirected stdout/stderr remain inherited Windows handles.
    #[cfg(windows)]
    if !arguments.iter().any(|arg| arg == "--start-in-tray") {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn AttachConsole(process: u32) -> i32;
        }
        unsafe {
            AttachConsole(u32::MAX);
        }
    }
    match run(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            #[cfg(windows)]
            show_unobserved_launch_error(&arguments, &error.to_string());
            ExitCode::FAILURE
        }
    }
}

#[cfg(windows)]
fn show_unobserved_launch_error(arguments: &[String], message: &str) {
    if arguments.first().map(String::as_str) != Some("launch") {
        return;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(kind: u32) -> *mut std::ffi::c_void;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            window: *mut std::ffi::c_void,
            message: *const u16,
            title: *const u16,
            flags: u32,
        ) -> i32;
    }
    let stderr = unsafe { GetStdHandle((-12i32) as u32) };
    if !stderr.is_null() && stderr as isize != -1 {
        return;
    }
    // Explorer/login launches have no console or pipe to carry the failure.
    let message: Vec<_> = format!("Stet could not start.\n\n{message}")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let title: Vec<_> = "Stet startup".encode_utf16().chain(Some(0)).collect();
    unsafe {
        MessageBoxW(std::ptr::null_mut(), message.as_ptr(), title.as_ptr(), 0x10);
    }
}

fn run(arguments: &[String]) -> Result<(), UpdateError> {
    let Some(command) = arguments.first().map(String::as_str) else {
        usage();
    };
    let rest = &arguments[1..];
    match command {
        "manifest" => command_manifest(rest),
        "verify" => command_verify(rest),
        "signing-input" => command_signing_input(rest),
        "extract" => command_extract(rest),
        "install" => command_install(rest),
        "status" => command_status(rest),
        "rollback" => command_rollback(rest),
        "recover" => command_recover(rest),
        "launch" => command_launch(rest),
        "relaunch" => command_relaunch(rest),
        "help" | "--help" | "-h" => {
            usage();
        }
        other => {
            eprintln!("error: unknown command '{other}'\n");
            usage();
        }
    }
}

fn usage() -> ! {
    eprintln!(
        "stet-v2-update <command>\n\
         \n\
         Commands:\n\
         manifest <payload-dir> <version> [manifest-file]  write a payload manifest\n\
         signing-input <manifest> <output>                write bytes for the offline signer\n\
         verify <payload-dir> [--release]                  verify a payload folder\n\
         extract <archive.zip> <destination>               bounded extraction only\n\
         install <install-root> <archive.zip> <version> [--development-unsigned]\n\
         status <install-root>                             what is installed\n\
         rollback <install-root> [--development-unsigned]  return to the previous version\n\
         recover <install-root>                            report leftovers including current.new, change nothing\n\
         launch <install-root> [--start-in-tray]             start the host selected by current\n\
         relaunch <install-root> --wait-pid <pid> [--start-in-tray]\n\
         \x20                                                    wait for the old host, then launch current\n\
         \n\
         This tool does not sign. These steps stay owner tasks:\n\
         {OWNER_BLOCKED_RELEASE_STEPS:#?}"
    );
    std::process::exit(2);
}

fn command_launch(arguments: &[String]) -> Result<(), UpdateError> {
    let (root, start_in_tray) = match arguments {
        [root] => (InstallRoot::new(root), false),
        [root, flag] if flag == "--start-in-tray" => (InstallRoot::new(root), true),
        _ => usage(),
    };
    let executable = root.launch_target()?;
    let mut command = launch_command(&executable, start_in_tray);
    command.spawn().map_err(|error| {
        UpdateError::from_io("launch the selected Stet version", &executable, error)
    })?;
    Ok(())
}

fn command_relaunch(arguments: &[String]) -> Result<(), UpdateError> {
    let mut root = None;
    let mut wait_pid = None;
    let mut start_in_tray = false;
    let mut index = 0;
    while index < arguments.len() {
        match arguments[index].as_str() {
            "--wait-pid" => {
                let value = arguments.get(index + 1).unwrap_or_else(|| usage());
                wait_pid = Some(value.parse::<u32>().unwrap_or_else(|_| usage()));
                index += 2;
            }
            "--start-in-tray" => {
                start_in_tray = true;
                index += 1;
            }
            value if root.is_none() && !value.starts_with('-') => {
                root = Some(value.to_owned());
                index += 1;
            }
            _ => usage(),
        }
    }
    let root = InstallRoot::new(root.unwrap_or_else(|| usage()));
    let pid = wait_pid.unwrap_or_else(|| usage());
    wait_for_process_exit(pid, std::time::Duration::from_secs(30));
    let executable = root.launch_target()?;
    let mut command = launch_command(&executable, start_in_tray);
    command.spawn().map_err(|error| {
        UpdateError::from_io("relaunch the selected Stet version", &executable, error)
    })?;
    Ok(())
}

/// Bounded wait for the old host before the new one starts. A process that is
/// already gone or not inspectable does not block relaunch forever; the host's
/// profile lease remains the final authority if the old process is still alive.
fn wait_for_process_exit(pid: u32, budget: std::time::Duration) {
    let deadline = std::time::Instant::now() + budget;
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut std::ffi::c_void;
            fn WaitForSingleObject(handle: *mut std::ffi::c_void, milliseconds: u32) -> u32;
            fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
        }
        const SYNCHRONIZE: u32 = 0x0010_0000;
        const WAIT_OBJECT_0: u32 = 0;
        loop {
            let handle = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
            if handle.is_null() {
                // The process is gone or the handle is inaccessible. Give the
                // old process a short grace period rather than spinning.
                std::thread::sleep(std::time::Duration::from_millis(250));
                return;
            }
            let remaining = deadline
                .saturating_duration_since(std::time::Instant::now())
                .as_millis()
                .min(u32::MAX as u128) as u32;
            let wait = unsafe { WaitForSingleObject(handle, remaining) };
            unsafe { CloseHandle(handle) };
            if wait == WAIT_OBJECT_0 || std::time::Instant::now() >= deadline {
                return;
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, deadline);
    }
}

fn launch_command(executable: &std::path::Path, start_in_tray: bool) -> std::process::Command {
    let mut command = std::process::Command::new(executable);
    if let Some(directory) = executable.parent() {
        command.current_dir(directory);
    }
    if start_in_tray {
        command.arg("--start-in-tray");
    }
    command
}

#[cfg(test)]
mod launch_tests {
    #[test]
    fn startup_forwards_only_the_explicit_tray_flag() {
        let executable = std::path::Path::new("C:/Stet/versions/1.2.3/stet-v2-desktop.exe");
        let normal = super::launch_command(executable, false);
        assert_eq!(normal.get_args().count(), 0);
        let startup = super::launch_command(executable, true);
        assert_eq!(startup.get_args().collect::<Vec<_>>(), ["--start-in-tray"]);
        assert_eq!(startup.get_program(), executable.as_os_str());
        assert_eq!(startup.get_current_dir(), executable.parent());
    }
}

fn command_manifest(arguments: &[String]) -> Result<(), UpdateError> {
    let (payload_dir, version_text, output) = match arguments {
        [payload, version] => (PathBuf::from(payload), version.as_str(), None),
        [payload, version, output] => (
            PathBuf::from(payload),
            version.as_str(),
            Some(PathBuf::from(output)),
        ),
        _ => usage(),
    };
    let version = Version::parse(version_text)?;
    let manifest = PayloadManifest::generate(&payload_dir, version)?;
    let rendered = manifest.render();
    match output {
        Some(path) => {
            std::fs::write(&path, &rendered)
                .map_err(|error| UpdateError::from_io("write the manifest", &path, error))?;
            println!(
                "wrote {} ({} files)",
                path.display(),
                manifest.files().len()
            );
        }
        None => print!("{rendered}"),
    }
    Ok(())
}

fn command_signing_input(arguments: &[String]) -> Result<(), UpdateError> {
    let [manifest, output] = arguments else {
        usage()
    };
    let manifest = PayloadManifest::read(std::path::Path::new(manifest))?;
    let output = std::path::Path::new(output);
    let bytes = stet_v2_update::signature::manifest_signing_input(&manifest);
    use std::io::Write;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .and_then(|mut file| file.write_all(&bytes))
        .map_err(|error| UpdateError::from_io("write the manifest signing input", output, error))
}

fn command_verify(arguments: &[String]) -> Result<(), UpdateError> {
    let release = arguments.iter().any(|argument| argument == "--release");
    let payload_dir = arguments
        .iter()
        .find(|argument| !argument.starts_with("--"))
        .map(PathBuf::from)
        .unwrap_or_else(|| usage());
    let manifest_path = payload_dir.join(MANIFEST_FILE_NAME);
    let manifest = PayloadManifest::read(&manifest_path)?;
    let policy = if release {
        VerificationPolicy::release()
    } else {
        VerificationPolicy::development_unsigned()
    };
    let report = stet_v2_update::verify::verify_payload(&payload_dir, &manifest, &policy)?;
    println!("version: {}", report.version);
    println!("files: {}", report.file_count);
    println!("bytes: {}", report.total_bytes);
    println!("payload digest: {}", report.payload_digest);
    println!("signature: {}", report.signature.describe());
    if report.unsigned_accepted_for_development {
        println!(
            "note: accepted unsigned under the development policy; a release install refuses this state"
        );
    }
    Ok(())
}

fn command_extract(arguments: &[String]) -> Result<(), UpdateError> {
    let (archive, destination) = match arguments {
        [archive, destination] => (PathBuf::from(archive), PathBuf::from(destination)),
        _ => usage(),
    };
    let bytes = read_archive(&archive, ExtractionPolicy::default().max_total_bytes)?;
    let report = extract_archive(&bytes, &destination, &ExtractionPolicy::default())?;
    println!(
        "extracted {} files into {} directories ({} bytes)",
        report.files, report.directories, report.bytes
    );
    Ok(())
}

fn command_install(arguments: &[String]) -> Result<(), UpdateError> {
    let development = arguments
        .iter()
        .any(|argument| argument == "--development-unsigned");
    let positional: Vec<&String> = arguments
        .iter()
        .filter(|argument| !argument.starts_with("--"))
        .collect();
    let (root, archive, version_text) = match positional.as_slice() {
        [root, archive, version] => (
            PathBuf::from(root.as_str()),
            PathBuf::from(archive.as_str()),
            version.as_str(),
        ),
        _ => usage(),
    };
    let candidate = Version::parse(version_text)?;
    let bytes = read_archive(&archive, ExtractionPolicy::default().max_total_bytes)?;
    let policy = if development {
        VerificationPolicy::development_unsigned()
    } else {
        VerificationPolicy::release()
    };
    let root = InstallRoot::new(root);
    let outcome =
        root.install_archive(&bytes, &candidate, &ExtractionPolicy::default(), &policy)?;
    println!("installed version {}", outcome.installed);
    if let Some(previous) = outcome.previous {
        println!("previous version {previous} is still installed");
    }
    if development {
        println!(
            "warning: unsigned development install; manifest signature verification was skipped for this install"
        );
    }
    Ok(())
}

fn command_status(arguments: &[String]) -> Result<(), UpdateError> {
    let root = match arguments {
        [root] => PathBuf::from(root),
        _ => usage(),
    };
    let root = InstallRoot::new(root);
    match root.current_version()? {
        Some(version) => println!("current version: {version}"),
        None => println!("current version: none installed"),
    }
    println!("installed versions:");
    for version in root.installed_versions()? {
        println!("  {version}");
    }
    println!("signature status: not recorded for installed versions");
    let release = VerificationPolicy::release();
    match release.trusted_key() {
        Some(key) => println!("release trust key fingerprint: {}", key.fingerprint()),
        None => println!(
            "release trust key: unavailable ({}); release install and rollback refuse",
            release
                .trust_configuration_error()
                .unwrap_or("no usable pinned key")
        ),
    }
    println!("owner steps still open:");
    for step in OWNER_BLOCKED_RELEASE_STEPS {
        println!("  - {step}");
    }
    Ok(())
}

fn read_archive(path: &std::path::Path, limit: u64) -> Result<Vec<u8>, UpdateError> {
    let file = std::fs::File::open(path)
        .map_err(|error| UpdateError::from_io("read the update archive", path, error))?;
    let size = file
        .metadata()
        .map_err(|error| UpdateError::from_io("inspect the update archive", path, error))?
        .len();
    let too_large = |declared| UpdateError::EntryTooLarge {
        entry: path.display().to_string(),
        declared,
        limit,
    };
    if size > limit {
        return Err(too_large(size));
    }
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| UpdateError::from_io("read the update archive", path, error))?;
    if bytes.len() as u64 > limit {
        return Err(too_large(bytes.len() as u64));
    }
    Ok(bytes)
}

fn command_rollback(arguments: &[String]) -> Result<(), UpdateError> {
    let mut development = false;
    let mut root = None;
    for argument in arguments {
        match argument.as_str() {
            "--development-unsigned" if !development => development = true,
            value if value.starts_with("--") => usage(),
            value if root.is_none() => root = Some(value),
            _ => usage(),
        }
    }
    let root = InstallRoot::new(root.unwrap_or_else(|| usage()));
    let outcome = if development {
        root.rollback_to_previous_with_policy(&VerificationPolicy::development_unsigned())?
    } else {
        root.rollback_to_previous()?
    };
    println!("current version is now {}", outcome.installed);
    if let Some(previous) = outcome.previous {
        println!("version {previous} is kept on disk");
    }
    if development {
        println!(
            "warning: development rollback; manifest signature verification was skipped for the retained version"
        );
    }
    Ok(())
}

fn command_recover(arguments: &[String]) -> Result<(), UpdateError> {
    let root = match arguments {
        [root] => PathBuf::from(root),
        _ => usage(),
    };
    let root = InstallRoot::new(root);
    let report = root.recover()?;
    match report.current {
        Some(version) => println!("current version: {version}"),
        None => println!("current version: none installed"),
    }
    println!(
        "current version folder present: {}",
        report.current_directory_present
    );
    println!(
        "unreferenced version folders: {:?}",
        report.unreferenced_versions
    );
    println!(
        "interrupted staging folders: {:?}",
        report.interrupted_staging
    );
    match &report.pointer_partial {
        Some(partial) => {
            println!("retained pointer partial: {}", partial.path.display());
            match partial.kind {
                stet_v2_update::staging::PointerPartialKind::OrdinaryFile => {
                    println!(
                        "  entry: ordinary file ({} bytes)",
                        partial.bytes.unwrap_or(0)
                    );
                }
                stet_v2_update::staging::PointerPartialKind::LinkOrReparsePoint => {
                    println!("  entry: link or reparse point (target not followed)");
                }
                stet_v2_update::staging::PointerPartialKind::Directory => {
                    println!("  entry: directory");
                }
                stet_v2_update::staging::PointerPartialKind::Other => {
                    println!("  entry: other file-system entry");
                }
            }
            println!("  The installed-version pointer was not changed, and nothing was deleted.");
            println!(
                "  Check that no updater is running, inspect this entry, then move it aside before retrying (keep it for diagnosis)."
            );
            println!(
                "  Do not delete it while an update may still be running; recover never moves it for you."
            );
        }
        None => println!("retained pointer partial: none"),
    }
    println!("{}", report.note);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_read_enforces_the_input_quota_and_preserves_bytes() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp/update-cli-read")
            .join(format!("{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("archive.zip");
        std::fs::write(&path, b"fixture bytes").unwrap();
        assert!(matches!(
            read_archive(&path, 4),
            Err(UpdateError::EntryTooLarge { .. })
        ));
        assert_eq!(read_archive(&path, 13).unwrap(), b"fixture bytes");
        assert_eq!(std::fs::read(path).unwrap(), b"fixture bytes");
    }
}
