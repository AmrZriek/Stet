//! V1 import surface: pick, preview and consented run through stet-v2-import.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use stet_v2_import::{Consent, HistoryChoice, ImportMode, ImportRequest, SourceProfile};

#[derive(Default)]
pub struct ImportState {
    pub source: Option<PathBuf>,
    pub outcome: Option<String>,
    pub counts: Option<Value>,
    pub warnings: Vec<String>,
    preview_id: Option<String>,
}

impl ImportState {
    pub fn pick(&mut self, raw: &str) -> Result<(), String> {
        self.source = None;
        self.counts = None;
        self.preview_id = None;
        self.warnings.clear();
        self.outcome = None;
        let path = PathBuf::from(raw.trim());
        if !path.is_dir() {
            return Err(
                "Choose the folder that holds the V1 config.json and history.jsonl.".into(),
            );
        }
        SourceProfile::select(&path)
            .map_err(|error| format!("That folder is not a readable V1 profile: {error}"))?;
        self.source = Some(path);
        self.outcome = Some(
            "V1 profile selected. Preview it before importing; nothing has been written and the V1 files stay read-only."
                .into(),
        );
        Ok(())
    }

    fn profile(&self) -> Result<SourceProfile, String> {
        let path = self
            .source
            .clone()
            .ok_or("Choose a V1 profile folder first.")?;
        SourceProfile::select(&path).map_err(|error| error.to_string())
    }

    pub fn preview(&mut self) -> Result<(), String> {
        self.counts = None;
        self.preview_id = None;
        self.warnings.clear();
        self.outcome = Some("Preview is unavailable; nothing has been imported.".into());
        let profile = self.profile()?;
        let plan = stet_v2_import::preview(&profile).map_err(|error| error.to_string())?;
        self.preview_id = Some(plan.import_id.clone());
        self.counts = Some(counts(&plan.counts));
        self.warnings = plan.warnings.clone();
        self.outcome = Some(format!(
            "Preview only, nothing written: {} imported, {} transformed, {} derived, {} archived, {} unknown preserved, {} invalid.",
            plan.counts.imported,
            plan.counts.transformed,
            plan.counts.derived,
            plan.counts.archived,
            plan.counts.preserved_unknown,
            plan.counts.invalid
        ));
        Ok(())
    }

    /// Consented import into the live V2 profile. V1 stays read-only; the importer keeps
    /// later V2 edits and surfaces an already-configured destination refusal honestly.
    pub fn run(
        &mut self,
        root: &Path,
        carry_history: bool,
        replace_settings: bool,
    ) -> Result<(), String> {
        let preview_id = self
            .preview_id
            .clone()
            .ok_or("Preview the selected V1 profile before importing it.")?;
        let profile = self.profile()?;
        let history = if carry_history {
            HistoryChoice::Carry
        } else {
            HistoryChoice::Decline
        };
        // The consent object records exactly what the owner chose: settings only, or
        // settings and history.
        let consent = if carry_history {
            Consent::for_settings_and_history()
        } else {
            Consent::for_settings_only()
        };
        let request = ImportRequest::new(root, consent)
            .with_expected_import_id(preview_id)
            .with_history(history)
            .with_mode(if replace_settings {
                ImportMode::ReplaceRequested
            } else {
                ImportMode::PreserveV2Edits
            });
        match stet_v2_import::import(&profile, &request) {
            Ok(outcome) => {
                self.counts = Some(outcome.report["counts"].clone());
                self.warnings = outcome.report["warnings"]
                    .as_array()
                    .map(|warnings| {
                        warnings
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                self.outcome = Some(if outcome.v2_edits_preserved {
                    "Existing V2 settings were preserved. The V1 source was archived; select Replace existing V2 settings if you want to apply it. V1 was not modified.".into()
                } else {
                    format!(
                        "Imported as {}. The V1 profile was not modified.",
                        outcome.import_id
                    )
                });
                Ok(())
            }
            Err(error) => {
                self.preview_id = None;
                self.counts = None;
                let message = format!(
                    "Import did not complete: {error}. Some V2 settings, history or recovery files may already have been written. The V1 files were not modified."
                );
                self.outcome = Some(message.clone());
                Err(message)
            }
        }
    }

    pub fn view(&self) -> Value {
        json!({
            "sourcePath": self.source.as_ref().map(|path| path.to_string_lossy().to_string()),
            "lastOutcome": self.outcome,
            "counts": self.counts,
            "warnings": self.warnings,
            "busy": false
        })
    }
}

fn counts(counts: &stet_v2_import::Counts) -> Value {
    json!({
        "imported": counts.imported,
        "transformed": counts.transformed,
        "derived": counts.derived,
        "archived": counts.archived,
        "preserved_unknown": counts.preserved_unknown,
        "invalid": counts.invalid
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (PathBuf, PathBuf) {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stet-import-ui-{stamp}"));
        let source = root.join("v1");
        std::fs::create_dir_all(&source).unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/v1-profiles/06-legacy-profile/config.json");
        std::fs::copy(fixture, source.join("config.json")).unwrap();
        (source, root.join("v2"))
    }

    #[test]
    fn a_failed_repreview_or_selection_cannot_reuse_an_earlier_preview() {
        let (source, destination) = fixture();
        let mut state = ImportState::default();
        state.pick(source.to_str().unwrap()).unwrap();
        state.preview().unwrap();
        assert!(state.counts.is_some());
        std::fs::write(source.join("config.json"), b"{").unwrap();
        assert!(state.preview().is_err());
        assert!(state.counts.is_none());
        assert!(state.run(&destination, false, false).is_err());
        assert!(!destination.exists());

        let (source, _) = fixture();
        state.pick(source.to_str().unwrap()).unwrap();
        state.preview().unwrap();
        assert!(
            state
                .pick(source.join("missing").to_str().unwrap())
                .is_err()
        );
        assert!(state.source.is_none());
        assert!(state.counts.is_none());
        assert!(state.run(&destination, false, false).is_err());
        assert!(!destination.exists());
    }

    #[test]
    fn changed_config_or_history_requires_another_preview_before_any_write() {
        for change_history in [false, true] {
            let (source, destination) = fixture();
            let mut state = ImportState::default();
            state.pick(source.to_str().unwrap()).unwrap();
            state.preview().unwrap();
            if change_history {
                std::fs::write(source.join("history.jsonl"), b"new history snapshot").unwrap();
            } else {
                let path = source.join("config.json");
                let mut body: Value =
                    serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
                body["additional_instructions"] = json!("Changed after preview");
                std::fs::write(&path, serde_json::to_vec(&body).unwrap()).unwrap();
            }
            let error = state.run(&destination, change_history, false).unwrap_err();
            assert!(error.contains("preview"), "{error}");
            assert!(!destination.exists());
            assert!(state.counts.is_none());
        }
    }
}
