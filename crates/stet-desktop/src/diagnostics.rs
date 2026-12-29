//! Explicit session diagnostics. No settings persistence and no routine content log.
use serde_json::Value;
use std::{fs, io::Write, path::Path};

pub const MAX_BYTES: usize = 2 * 1024 * 1024;

pub fn append(path: &Path, entry: &Value, limit: usize) -> Result<(), String> {
    let mut bytes = serde_json::to_vec(entry).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    if bytes.len() > limit {
        return Err("This diagnostic record exceeds the 2 MiB limit; no text was saved.".into());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let length = match fs::metadata(path) {
        Ok(m) => m.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
        Err(e) => return Err(e.to_string()),
    };
    if length.saturating_add(bytes.len() as u64) > limit as u64 {
        // Preserve existing diagnostic content: rotate into an unused slot;
        // stop visibly at three files instead of deleting an owner's records.
        let archive = (1..=2).map(|n| path.with_file_name(format!("corrections.{n}.jsonl"))).find(|p| !p.exists())
            .ok_or("Diagnostic storage is full (three 2 MiB files). Logging stopped; existing records were retained.")?;
        fs::rename(path, archive).map_err(|e| e.to_string())?;
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    file.write_all(&bytes).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotation_is_bounded_and_never_overwrites_previous_records() {
        let id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../.runtime/diagnostics-tests/{id}/corrections.jsonl"
        ));
        let first = serde_json::json!({"synthetic":"first"});
        let second = serde_json::json!({"synthetic":"second"});
        append(&path, &first, 40).unwrap();
        append(&path, &second, 40).unwrap();
        assert_eq!(
            fs::read_to_string(path.with_file_name("corrections.1.jsonl")).unwrap(),
            format!("{first}\n")
        );
        append(&path, &first, 40).unwrap();
        assert!(append(&path, &second, 40).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), format!("{first}\n"));
    }
}
