//! Legacy development settings.json reader.
//!
//! Package 6 moved the product settings to config.v2.json (see settings_store). This module
//! is read-only now: it exists so a first dev run can seed the new document with the old
//! server/model paths. It never writes, and the old file is never deleted.
use serde_json::Value;
use std::{
    io::Read,
    path::{Path, PathBuf},
};

const MAX_LEGACY_BYTES: u64 = 16 * 1024;

pub const LEGACY_FILE: &str = "settings.json";

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct LegacyPaths {
    pub server: PathBuf,
    pub model: PathBuf,
}

/// Read the legacy document from a profile root, when a readable one exists.
pub fn load(root: &Path) -> Option<LegacyPaths> {
    read(&root.join(LEGACY_FILE)).ok()
}

pub fn read(path: &Path) -> Result<LegacyPaths, String> {
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_LEGACY_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_LEGACY_BYTES {
        return Err("Legacy settings file exceeds the schema size".into());
    }
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|error| format!("Legacy settings JSON: {error}"))?;
    if value["schema"] != 1 {
        return Err("Unsupported legacy settings schema".into());
    }
    let server = value["server"]
        .as_str()
        .filter(|path| !path.is_empty())
        .ok_or("Missing legacy server path")?;
    let model = value["model"]
        .as_str()
        .filter(|path| !path.is_empty())
        .ok_or("Missing legacy model path")?;
    Ok(LegacyPaths {
        server: server.into(),
        model: model.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stet-legacy-{name}-{stamp}"));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn a_readable_legacy_file_yields_paths_and_is_left_untouched() {
        let root = fixture("read");
        let path = root.join(LEGACY_FILE);
        std::fs::write(
            &path,
            br#"{"schema":1,"server":"C:\\tools\\server.exe","model":"C:\\models\\a.gguf"}"#,
        )
        .unwrap();
        let before = std::fs::read(&path).unwrap();
        let paths = load(&root).unwrap();
        assert_eq!(paths.server, PathBuf::from("C:\\tools\\server.exe"));
        assert_eq!(paths.model, PathBuf::from("C:\\models\\a.gguf"));
        assert_eq!(std::fs::read(&path).unwrap(), before, "read-only");
    }

    #[test]
    fn corrupt_future_or_typed_legacy_documents_are_not_guessed() {
        let root = fixture("refuse");
        for bytes in [
            &br#"{partial"#[..],
            br#"{"schema":2,"server":"s","model":"m"}"#,
            br#"{"schema":1,"server":7,"model":"m"}"#,
            br#"{"schema":1,"server":"s"}"#,
            br#"{"schema":1,"server":"","model":"m"}"#,
        ] {
            std::fs::write(root.join(LEGACY_FILE), bytes).unwrap();
            assert!(load(&root).is_none(), "must refuse {bytes:?}");
        }
        assert!(load(&root.join("absent")).is_none());
    }

    #[test]
    fn legacy_reads_enforce_the_limit_on_the_bytes_actually_read() {
        let root = fixture("bounded");
        let path = root.join(LEGACY_FILE);
        let mut bytes = br#"{"schema":1,"server":"s","model":"m"}"#.to_vec();
        bytes.resize(MAX_LEGACY_BYTES as usize, b' ');
        std::fs::write(&path, &bytes).unwrap();
        assert!(read(&path).is_ok());
        bytes.push(b' ');
        std::fs::write(&path, &bytes).unwrap();
        assert!(read(&path).unwrap_err().contains("size"));
    }
}
