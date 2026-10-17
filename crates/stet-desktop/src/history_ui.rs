//! History surface: consent-gated records through stet-store, previews and read-only detail.
use serde_json::{Value, json};
use std::path::Path;
use stet_v2_store::history::{Consent, DeliveryState, History, HistoryEntry};

pub struct HistoryUi {
    history: History,
    detail: Option<Value>,
    warning: Option<String>,
}

impl HistoryUi {
    pub fn open(root: impl AsRef<Path>) -> HistoryUi {
        let history = History::new(root.as_ref()).expect("the static history document is valid");
        let mut ui = HistoryUi {
            history,
            detail: None,
            warning: None,
        };
        if let Err(error) = ui.history.load() {
            ui.warning = Some(format!(
                "History could not be read; no records were changed: {error}"
            ));
        }
        ui
    }

    pub fn enabled(&self) -> bool {
        self.history.is_enabled()
    }

    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    /// Enabling is the explicit local-history consent; disabling stops recording and keeps
    /// every record visible.
    pub fn set_enabled(&mut self, enabled: bool) -> Result<(), String> {
        let result = if enabled {
            self.history.enable(Consent::owner_granted())
        } else {
            self.history.disable()
        };
        result.map_err(|error| error.to_string())
    }

    pub fn set_cap(&mut self, requested: usize) -> usize {
        self.history.set_cap(requested)
    }

    pub fn clear(&mut self) -> Result<(), String> {
        self.detail = None;
        self.history.clear().map_err(|error| error.to_string())
    }

    /// Record one correction. A disabled profile writes nothing.
    pub fn record(
        &mut self,
        id: &str,
        task_id: &str,
        original: &str,
        corrected: &str,
    ) -> Result<(), String> {
        let mut entry = HistoryEntry::new(id, original);
        entry.task_id = Some(task_id.to_owned());
        entry.corrected = Some(corrected.to_owned());
        self.history
            .record(entry)
            .map(|_| ())
            .map_err(|error| error.to_string())
    }

    pub fn transition(&mut self, id: &str, delivery: DeliveryState) {
        let _ = self.history.transition(id, delivery);
    }

    pub fn mark_undone(&mut self, id: &str) {
        let _ = self.history.mark_undone(id);
    }

    pub fn open_detail(&mut self, id: &str) -> Result<(), String> {
        let entry = self
            .history
            .entries()
            .iter()
            .find(|entry| entry.id == id)
            .ok_or("That history record is not available.")?;
        self.detail = Some(json!({
            "id": entry.id,
            "ts": millis(entry.timestamp),
            "taskId": entry.task_id,
            // The store records a task identity, not a strength; null is honest.
            "strengthId": Value::Null,
            "delivery": entry.delivery.as_str(),
            "imported": entry.imported,
            "undone": entry.undone,
            "undoAuthority": entry.is_undo_authority(),
            "original": entry.original,
            "corrected": entry.corrected
        }));
        Ok(())
    }

    pub fn close_detail(&mut self) {
        self.detail = None;
    }

    /// The contract §3 block: enabled/count/cap/entries/detail. Entries are newest first and
    /// carry a char-bounded preview; the full text exists only while a detail is open.
    pub fn view(&self) -> Value {
        let mut entries: Vec<Value> = self
            .history
            .entries()
            .iter()
            .map(|entry| {
                json!({
                    "id": entry.id,
                    "ts": millis(entry.timestamp),
                    "taskId": entry.task_id,
                    "strengthId": Value::Null,
                    "delivery": entry.delivery.as_str(),
                    "preview": preview(entry.corrected.as_deref().unwrap_or(&entry.original)),
                    "undone": entry.undone,
                    "undoAuthority": entry.is_undo_authority()
                })
            })
            .collect();
        entries.reverse();
        json!({
            "enabled": self.history.is_enabled(),
            "count": self.history.entries().len(),
            "cap": self.history.cap(),
            "entries": entries,
            "detail": self.detail
        })
    }
}

fn millis(seconds: i64) -> i64 {
    seconds.saturating_mul(1000)
}

/// First 120 Unicode scalars; never a byte slice.
pub fn preview(text: &str) -> String {
    const LIMIT: usize = 120;
    let mut preview: String = text.chars().take(LIMIT).collect();
    if text.chars().count() > LIMIT {
        preview.push('…');
    }
    preview
}

pub fn delivery_from_outcome(outcome: &str) -> DeliveryState {
    if outcome == "verified" {
        DeliveryState::Verified
    } else if outcome.starts_with("uncertain") {
        DeliveryState::Uncertain
    } else if outcome.starts_with("refused") || outcome.starts_with("failed") {
        DeliveryState::Failed
    } else if outcome.starts_with("attempted") {
        DeliveryState::Attempted
    } else {
        DeliveryState::Generated
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> std::path::PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stet-history-{name}-{stamp}"));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn a_fresh_profile_records_nothing_until_consent_and_writes_no_file() {
        let root = fixture("fresh");
        let mut ui = HistoryUi::open(&root);
        ui.record("one", "full", "teh text", "the text").unwrap();
        assert_eq!(ui.view()["count"], 0);
        assert!(!root.join("history.v2.jsonl").exists());
        assert_eq!(ui.view()["enabled"], false);
    }

    #[test]
    fn enabling_records_disabling_retains_and_clear_removes() {
        let root = fixture("lifecycle");
        let mut ui = HistoryUi::open(&root);
        ui.set_enabled(true).unwrap();
        ui.record("one", "full", "teh text", "the text").unwrap();
        assert_eq!(ui.view()["count"], 1);
        let view = ui.view();
        assert_eq!(view["entries"][0]["delivery"], "generated");
        assert_eq!(view["entries"][0]["undoAuthority"], false);
        assert_eq!(view["entries"][0]["ts"], view["entries"][0]["ts"]);
        assert!(
            view["entries"][0]["ts"].as_i64().unwrap() > 1_000_000_000_000,
            "timestamps are published in milliseconds"
        );
        ui.set_enabled(false).unwrap();
        assert_eq!(ui.view()["count"], 1, "disabling retains records");
        ui.record("two", "full", "other", "better").unwrap();
        assert_eq!(ui.view()["count"], 1, "disabled history records nothing");
        ui.clear().unwrap();
        assert_eq!(ui.view()["count"], 0);
        assert!(ui.view()["detail"].is_null());
    }

    #[test]
    fn detail_carries_the_text_only_while_open_and_close_clears_it() {
        let root = fixture("detail");
        let mut ui = HistoryUi::open(&root);
        ui.set_enabled(true).unwrap();
        ui.record("one", "full", "teh text", "the text").unwrap();
        assert!(ui.view()["detail"].is_null());
        ui.open_detail("one").unwrap();
        let detail = ui.view()["detail"].clone();
        assert_eq!(detail["original"], "teh text");
        assert_eq!(detail["corrected"], "the text");
        assert_eq!(detail["undoAuthority"], false);
        assert_eq!(detail["imported"], false);
        ui.close_detail();
        assert!(ui.view()["detail"].is_null());
        assert!(ui.open_detail("missing").is_err());
    }

    #[test]
    fn preview_truncates_on_scalars_not_bytes() {
        let text = "🧑🏽‍💻".repeat(200);
        let snippet = preview(&text);
        assert_eq!(snippet.chars().count(), 121);
        assert!(snippet.ends_with('…'));
        assert_eq!(preview(&"a".repeat(10)), "a".repeat(10));
    }

    #[test]
    fn delivery_transitions_are_truthful() {
        assert_eq!(delivery_from_outcome("verified"), DeliveryState::Verified);
        assert_eq!(
            delivery_from_outcome("uncertain(no_receipt)"),
            DeliveryState::Uncertain
        );
        assert_eq!(
            delivery_from_outcome("refused(stale_original)"),
            DeliveryState::Failed
        );
        assert_eq!(delivery_from_outcome("attempted"), DeliveryState::Attempted);
    }
}
