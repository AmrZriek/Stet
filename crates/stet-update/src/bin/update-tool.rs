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
    match run(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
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
        "extract" => command_extract(rest),
        "install" => command_install(rest),
        "status" => command_status(rest),
        "rollback" => command_rollback(rest),
        "recover" => command_recover(rest),
        "launch" => command_launch(rest),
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
         verify <payload-dir> [--release]                  verify a payload folder\n\
         extract <archive.zip> <destination>               bounded extraction only\n\
         install <install-root> <archive.zip> <version> [--development-unsigned]\n\
         status <install-root>                             what is installed\n\
         rollback <install-root>                           return to the previous version\n\
         recover <install-root>                            report leftovers, delete nothing\n\
         launch <install-root>                             start the host selected by current\n\
         \n\
         Nothing here is signed. These steps stay owner tasks:\n\
         {OWNER_BLOCKED_RELEASE_STEPS:#?}"
    );
    std::process::exit(2);
}

fn command_launch(arguments: &[String]) -> Result<(), UpdateError> {
    let root = match arguments {
        [root] => InstallRoot::new(root),
        _ => usage(),
    };
    let executable = root.launch_target()?;
    let mut command = std::process::Command::new(&executable);
    if let Some(directory) = executable.parent() {
        command.current_dir(directory);
    }
    command.spawn().map_err(|error| {
        UpdateError::from_io("launch the selected Stet version", &executable, error)
    })?;
    Ok(())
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
            "warning: unsigned development install; this build performs no signature verification"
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
    println!("signature status: unsigned (this build performs no signature verification)");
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
    let root = match arguments {
        [root] => PathBuf::from(root),
        _ => usage(),
    };
    let root = InstallRoot::new(root);
    let outcome = root.rollback_to_previous()?;
    println!("current version is now {}", outcome.installed);
    if let Some(previous) = outcome.previous {
        println!("version {previous} is kept on disk");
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
