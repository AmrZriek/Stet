//! Isolated development settings. No V1 discovery or owner profile import.
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Default)]
pub struct Settings {
    pub server: PathBuf,
    pub model: PathBuf,
}

pub fn directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.runtime/p3-desktop")
}

fn decode(path: &Path) -> Result<Settings, String> {
    let metadata = fs::metadata(path).map_err(|error| error.to_string())?;
    if metadata.len() > 16 * 1024 {
        return Err("Settings file exceeds schema size".into());
    }
    let value: Value = serde_json::from_slice(&fs::read(path).map_err(|error| error.to_string())?)
        .map_err(|error| format!("Settings JSON: {error}"))?;
    if value["schema"] != 1 {
        return Err("Unsupported settings schema".into());
    }
    Ok(Settings {
        server: value["server"]
            .as_str()
            .ok_or("Missing server path")?
            .into(),
        model: value["model"].as_str().ok_or("Missing model path")?.into(),
    })
}

pub fn load() -> (Settings, Option<String>) {
    let root = directory();
    load_from(&root)
}

fn load_from(root: &Path) -> (Settings, Option<String>) {
    let current = root.join("settings.json");
    if !current.exists() {
        return (Settings::default(), None);
    }
    match decode(&current) {
        Ok(settings) => (settings, None),
        Err(error) => match decode(&root.join("settings.previous.json")) {
            Ok(settings) => (
                settings,
                Some(format!(
                    "Recovered previous settings. Current file retained: {error}"
                )),
            ),
            Err(_) => (
                Settings::default(),
                Some(format!(
                    "Settings unavailable; select files again. Files retained: {error}"
                )),
            ),
        },
    }
}

pub fn save(settings: &Settings) -> Result<(), String> {
    let root = directory();
    save_to(&root, settings)
}

fn save_to(root: &Path, settings: &Settings) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|error| error.to_string())?;
    let current = root.join("settings.json");
    // Keep the last readable schema, rather than overwriting recovery with corruption.
    if decode(&current).is_ok() {
        fs::copy(&current, root.join("settings.previous.json"))
            .map_err(|error| error.to_string())?;
    } else if current.exists() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        fs::copy(
            &current,
            root.join(format!("settings.rejected-{stamp}.json")),
        )
        .map_err(|error| error.to_string())?;
    }
    let pending = root.join("settings.next.json");
    let bytes = serde_json::to_vec_pretty(
        &json!({"schema":1, "server":settings.server, "model":settings.model}),
    )
    .map_err(|error| error.to_string())?;
    let mut file = fs::File::create(&pending).map_err(|error| error.to_string())?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|error| error.to_string())?;
    drop(file);
    let from: Vec<u16> = pending.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = current.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        if windows_sys::Win32::Storage::FileSystem::MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            windows_sys::Win32::Storage::FileSystem::MOVEFILE_REPLACE_EXISTING
                | windows_sys::Win32::Storage::FileSystem::MOVEFILE_WRITE_THROUGH,
        ) == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
    }
    Ok(())
}

use std::os::windows::ffi::OsStrExt;

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = directory()
            .join("test-fixtures")
            .join(format!("{name}-{stamp}"));
        fs::create_dir_all(&root).unwrap();
        root
    }
    fn config(model: &str) -> Settings {
        Settings {
            server: "owned-server.exe".into(),
            model: model.into(),
        }
    }

    #[test]
    fn corruption_recovers_previous_and_explicit_save_preserves_rejected_bytes() {
        let root = fixture("corrupt");
        save_to(&root, &config("first.gguf")).unwrap();
        save_to(&root, &config("second.gguf")).unwrap();
        fs::write(root.join("settings.json"), b"{partial").unwrap();
        let (recovered, warning) = load_from(&root);
        assert_eq!(recovered.model, PathBuf::from("first.gguf"));
        assert!(warning.unwrap().contains("Recovered previous"));
        save_to(&root, &config("third.gguf")).unwrap();
        let rejected = fs::read_dir(&root)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("settings.rejected-")
            })
            .unwrap();
        assert_eq!(fs::read(rejected).unwrap(), b"{partial");
        assert_eq!(load_from(&root).0.model, PathBuf::from("third.gguf"));
    }

    #[test]
    fn future_schema_and_interrupted_stage_do_not_replace_readable_settings() {
        let root = fixture("stage");
        save_to(&root, &config("first.gguf")).unwrap();
        fs::write(root.join("settings.next.json"), b"{unfinished").unwrap();
        assert_eq!(load_from(&root).0.model, PathBuf::from("first.gguf"));
        save_to(&root, &config("second.gguf")).unwrap();
        fs::write(
            root.join("settings.json"),
            br#"{"schema":2,"server":"future.exe","model":"future.gguf"}"#,
        )
        .unwrap();
        let (recovered, warning) = load_from(&root);
        assert_eq!(recovered.model, PathBuf::from("first.gguf"));
        assert!(warning.unwrap().contains("Unsupported settings schema"));
    }
}
