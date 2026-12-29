//! History retention, consent, retention cap and undo-authority contract.
//!
//! Every case runs in its own temporary profile root; nothing reads or writes a
//! real user profile.

mod common;

use std::fs;
use std::path::Path;

use serde_json::Value;
use stet_v2_store::history::{
    Consent, DeliveryState, HISTORY_CAP, HISTORY_DOCUMENT, HISTORY_MAX_BYTES, History,
    HistoryEntry, UndoRedeem,
};

use common::temp_root;

fn journal_header(enabled: bool) -> String {
    format!(
        "# quarantined {{\"count\":0,\"lines\":[],\"reasons\":[]}}\n# stet-history {{\"schema\":1,\"enabled\":{enabled},\"consent\":{enabled}}}\n"
    )
}

fn record_line(id: &str, delivery: &str, original: &str, corrected: &str) -> String {
    format!(
        "{{\"schema\":1,\"id\":\"{id}\",\"timestamp\":1,\"delivery\":\"{delivery}\",\"original\":\"{original}\",\"corrected\":\"{corrected}\",\"undone\":false,\"imported\":false}}\n"
    )
}

fn enabled_history(root: &Path) -> History {
    let mut history = History::new(root).unwrap();
    history.load().unwrap();
    history.enable(Consent::owner_granted()).unwrap();
    history
}

#[test]
fn history_cap_counts_escaped_bytes_and_leaves_room_to_disable() {
    let root = temp_root("history-escaped-byte-cap");
    let mut history = enabled_history(&root);
    for i in 0..5 {
        let mut entry = HistoryEntry::new(format!("escaped-{i}"), "\"".repeat(450_000));
        entry.corrected = Some("\\".repeat(450_000));
        assert!(history.record(entry).unwrap());
    }
    assert_eq!(history.entries().len(), 4);
    assert_eq!(history.entries()[0].id, "escaped-1");
    assert!(fs::metadata(root.join(HISTORY_DOCUMENT)).unwrap().len() <= HISTORY_MAX_BYTES as u64);
    history.disable().unwrap();
    history.load().unwrap();
    assert!(!history.is_enabled());
    assert_eq!(history.entries().len(), 4);
}

fn entry(id: &str, delivery: DeliveryState) -> HistoryEntry {
    let mut entry = HistoryEntry::new(id, format!("original {id}"));
    entry.delivery = delivery;
    entry.corrected = Some(format!("corrected {id}"));
    entry
}

#[test]
fn an_invalid_provenance_header_cannot_authorize_verified_history() {
    let root = temp_root("history-invalid-provenance");
    fs::create_dir_all(&root).unwrap();
    let text = format!(
        "# stet-history {{broken\n{}",
        record_line("one", "verified", "original", "corrected")
    );
    fs::write(root.join(HISTORY_DOCUMENT), text).unwrap();
    let mut history = History::new(&root).unwrap();
    history.load().unwrap();
    assert!(!history.can_undo("one"));
    assert!(history.entries()[0].imported);
    assert_eq!(history.entries()[0].delivery, DeliveryState::LegacyUnknown);
    history.enable(Consent::owner_granted()).unwrap();
    assert_eq!(history.grant_undo("one", 1, 10), None);
}

#[test]
fn future_history_is_refused_on_load_and_write_without_changing_bytes() {
    for future in [
        "# stet-history {\"schema\":2,\"enabled\":true,\"consent\":true}\n".to_owned(),
        format!(
            "{}{}",
            journal_header(true),
            record_line("one", "verified", "original", "corrected")
                .replace("\"schema\":1", "\"schema\":2")
        ),
    ] {
        let root = temp_root("history-future");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join(HISTORY_DOCUMENT), &future).unwrap();
        let mut history = History::new(&root).unwrap();
        assert!(matches!(
            history.load(),
            Err(stet_v2_store::StoreError::FutureSchema { .. })
        ));
        assert!(matches!(
            history.enable(Consent::owner_granted()),
            Err(stet_v2_store::StoreError::FutureSchema { .. })
        ));
        assert_eq!(
            fs::read(root.join(HISTORY_DOCUMENT)).unwrap(),
            future.as_bytes()
        );
    }
}

#[test]
fn a_fresh_profile_records_nothing_without_explicit_consent() {
    let root = temp_root("history-fresh");
    let mut history = History::new(&root).unwrap();
    history.load().unwrap();
    assert!(!history.is_enabled());
    assert!(history.entries().is_empty());
    assert!(history.quarantine().is_empty());

    assert!(
        !history
            .record(entry("one", DeliveryState::Generated))
            .unwrap()
    );
    assert!(!root.join(HISTORY_DOCUMENT).exists());
    assert!(!history.exists());
}

#[test]
fn enabling_is_explicit_and_survives_a_restart_through_stored_provenance() {
    let root = temp_root("history-enable");
    let mut history = enabled_history(&root);
    history
        .record(entry("one", DeliveryState::Verified))
        .unwrap();
    assert!(root.join(HISTORY_DOCUMENT).is_file());

    let mut restarted = History::new(&root).unwrap();
    restarted.load().unwrap();
    assert!(restarted.is_enabled());
    assert_eq!(restarted.entries().len(), 1);

    // A different profile root is still off.
    let mut other = History::new(temp_root("history-enable-other")).unwrap();
    other.load().unwrap();
    assert!(!other.is_enabled());
}

#[test]
fn the_cap_evicts_the_oldest_record_deterministically() {
    let root = temp_root("history-cap");
    let mut history = enabled_history(&root);
    assert_eq!(history.cap(), HISTORY_CAP);
    assert_eq!(history.set_cap(3), 3);
    for index in 0..5 {
        history
            .record(entry(&format!("id-{index}"), DeliveryState::Generated))
            .unwrap();
    }
    let ids: Vec<&str> = history
        .entries()
        .iter()
        .map(|record| record.id.as_str())
        .collect();
    assert_eq!(ids, ["id-2", "id-3", "id-4"]);

    let mut restarted = History::new(&root).unwrap();
    restarted.load().unwrap();
    assert_eq!(restarted.entries().len(), 3);
    assert_eq!(restarted.entries()[0].id, "id-2");
}

#[test]
fn the_hard_cap_can_never_be_widened() {
    let root = temp_root("history-cap-max");
    let mut history = enabled_history(&root);
    assert_eq!(history.set_cap(10_000), HISTORY_CAP);
    assert_eq!(history.set_cap(0), 1);
}

#[test]
fn entry_201_keeps_recording_and_retains_whole_text_after_restart() {
    let root = temp_root("history-201");
    let mut history = enabled_history(&root);
    let original = "Long original é 👩🏽‍💻 مرحبا. ".repeat(400);
    let corrected = original.replace("original", "correction");
    for index in 0..=HISTORY_CAP {
        let mut record = entry(&format!("id-{index}"), DeliveryState::Generated);
        if index == HISTORY_CAP {
            record.original = original.clone();
            record.corrected = Some(corrected.clone());
        }
        assert!(history.record(record).unwrap());
    }
    assert_eq!(history.entries().len(), HISTORY_CAP);
    assert_eq!(history.entries()[0].id, "id-1");
    assert_eq!(history.entries().last().unwrap().id, "id-200");

    let mut restarted = History::new(&root).unwrap();
    restarted.load().unwrap();
    assert_eq!(restarted.entries().len(), HISTORY_CAP);
    assert_eq!(restarted.entries()[0].id, "id-1");
    assert_eq!(restarted.entries().last().unwrap().id, "id-200");
    let latest = restarted.entries().last().unwrap();
    assert_eq!(latest.original, original);
    assert_eq!(latest.corrected.as_deref(), Some(corrected.as_str()));
}

#[test]
fn disabling_stops_recording_and_retains_the_records_visibly() {
    let root = temp_root("history-disable");
    let mut history = enabled_history(&root);
    history
        .record(entry("one", DeliveryState::Verified))
        .unwrap();
    history.disable().unwrap();
    assert!(!history.is_enabled());
    assert_eq!(
        history.entries().len(),
        1,
        "records are retained, not deleted"
    );
    assert!(
        !history
            .record(entry("two", DeliveryState::Generated))
            .unwrap()
    );

    let mut restarted = History::new(&root).unwrap();
    restarted.load().unwrap();
    assert!(!restarted.is_enabled());
    assert_eq!(restarted.entries().len(), 1);
}

#[test]
fn explicit_clear_removes_records_and_the_ram_undo_state() {
    let root = temp_root("history-clear");
    let mut history = enabled_history(&root);
    history
        .record(entry("one", DeliveryState::Verified))
        .unwrap();
    let token = history.grant_undo("one", 100, 60).expect("verified record");
    assert_eq!(history.redeem_undo("one", token, 101), UndoRedeem::Granted);

    history.clear().unwrap();
    assert!(history.entries().is_empty());
    assert_eq!(history.redeem_undo("one", token, 102), UndoRedeem::NoGrant);
    let mut restarted = History::new(&root).unwrap();
    restarted.load().unwrap();
    assert!(restarted.entries().is_empty());
    assert!(
        restarted.is_enabled(),
        "clear removes records; withdrawing consent is a separate disable action"
    );
}

#[test]
fn clearing_a_fresh_profile_creates_nothing() {
    let root = temp_root("history-clear-fresh");
    let mut history = History::new(&root).unwrap();
    history.load().unwrap();
    history.clear().unwrap();
    assert!(!root.join(HISTORY_DOCUMENT).exists());
}

#[test]
fn history_is_never_edit_authority() {
    let root = temp_root("history-authority");
    let mut history = enabled_history(&root);
    let record = entry("one", DeliveryState::Verified);
    assert!(!record.is_undo_authority());
    assert!(!History::is_edit_authority("one"));
    history.record(record).unwrap();
    assert!(!history.entries()[0].is_undo_authority());
    assert!(history.can_undo("one"));
}

#[test]
fn imported_records_carry_no_undo_authority_and_cannot_be_laundered() {
    let root = temp_root("history-imported");
    let mut history = enabled_history(&root);
    let mut legacy = HistoryEntry::new("legacy", "old text");
    legacy.corrected = Some("old correction".to_owned());
    history.record_imported(legacy).unwrap();
    assert!(history.entries()[0].imported);
    assert_eq!(history.entries()[0].delivery, DeliveryState::LegacyUnknown);
    assert!(!history.can_undo("legacy"));
    assert_eq!(history.grant_undo("legacy", 0, 60), None);
    assert!(
        !history
            .transition("legacy", DeliveryState::Verified)
            .unwrap()
    );
    assert!(!history.entries()[0].is_verified());

    // Even an imported record that claims a verified delivery keeps no authority.
    let mut claimed = HistoryEntry::new("claimed", "old text");
    claimed.delivery = DeliveryState::Verified;
    history.record_imported(claimed).unwrap();
    assert!(!history.can_undo("claimed"));
    assert_eq!(history.grant_undo("claimed", 0, 60), None);
}

#[test]
fn undo_grants_are_single_use_and_expire() {
    let root = temp_root("history-undo");
    let mut history = enabled_history(&root);
    history
        .record(entry("one", DeliveryState::Verified))
        .unwrap();
    let token = history.grant_undo("one", 1_000, 60).expect("live grant");
    assert_eq!(
        history.redeem_undo("one", token + 1, 1_001),
        UndoRedeem::WrongToken
    );
    assert_eq!(
        history.redeem_undo("one", token, 1_059),
        UndoRedeem::Granted
    );
    assert_eq!(
        history.redeem_undo("one", token, 1_060),
        UndoRedeem::AlreadyUsed
    );

    let second = history.grant_undo("one", 2_000, 60).expect("fresh grant");
    assert_eq!(
        history.redeem_undo("one", second, 2_061),
        UndoRedeem::Expired
    );
    assert_eq!(
        history.redeem_undo("one", second, 2_062),
        UndoRedeem::NoGrant
    );
}

#[test]
fn transitions_update_one_record_and_never_downgrade_a_verified_delivery() {
    let root = temp_root("history-transition");
    let mut history = enabled_history(&root);
    history
        .record(entry("one", DeliveryState::Generated))
        .unwrap();
    assert!(history.transition("one", DeliveryState::Copied).unwrap());
    assert!(history.transition("one", DeliveryState::Attempted).unwrap());
    assert!(history.transition("one", DeliveryState::Verified).unwrap());
    assert!(!history.transition("one", DeliveryState::Uncertain).unwrap());
    assert_eq!(history.entries().len(), 1);
    assert_eq!(history.entries()[0].delivery, DeliveryState::Verified);

    let mut restarted = History::new(&root).unwrap();
    restarted.load().unwrap();
    assert_eq!(restarted.entries()[0].delivery, DeliveryState::Verified);
}

#[test]
fn empty_and_identical_no_op_records_are_refused() {
    let root = temp_root("history-noop");
    let mut history = enabled_history(&root);
    assert!(!history.record(HistoryEntry::new("", "")).unwrap());

    let mut identical = HistoryEntry::new("identical", "same text");
    identical.corrected = Some("same text".to_owned());
    assert!(!history.record(identical).unwrap());
    assert!(history.entries().is_empty());
}

#[test]
fn unreadable_lines_are_counted_with_line_numbers_and_valid_records_survive() {
    let root = temp_root("history-quarantine");
    fs::create_dir_all(&root).unwrap();
    let mut document = journal_header(true);
    document.push_str(&record_line(
        "one",
        "generated",
        "original one",
        "corrected one",
    ));
    document.push_str("{this is not json}\n");
    document.push_str(
        "{\"schema\":\"invalid\",\"id\":\"malformed\",\"timestamp\":1,\"delivery\":\"generated\",\"original\":\"x\"}\n",
    );
    fs::write(root.join(HISTORY_DOCUMENT), document).unwrap();

    let mut history = History::new(&root).unwrap();
    history.load().unwrap();
    assert!(history.is_enabled());
    assert_eq!(history.entries().len(), 1);
    assert_eq!(history.entries()[0].id, "one");
    let quarantine = history.quarantine();
    assert_eq!(quarantine.count(), 2);
    assert_eq!(quarantine.lines, vec![4, 5]);
    assert!(quarantine.reasons[1].contains("omits a schema version"));
}

#[test]
fn a_journal_without_provenance_is_not_treated_as_consent() {
    let root = temp_root("history-no-provenance");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join(HISTORY_DOCUMENT),
        record_line("one", "verified", "a", "b"),
    )
    .unwrap();

    let mut history = History::new(&root).unwrap();
    history.load().unwrap();
    assert!(!history.is_enabled());
    assert_eq!(history.entries().len(), 1);
    assert!(history.entries()[0].imported);
    assert_eq!(history.entries()[0].delivery, DeliveryState::LegacyUnknown);
    assert!(!history.can_undo("one"));
    assert!(
        !history
            .record(entry("two", DeliveryState::Generated))
            .unwrap()
    );
}

#[test]
fn an_unrecognised_journal_is_quarantined_before_the_first_rewrite() {
    let root = temp_root("history-unrecognised");
    fs::create_dir_all(&root).unwrap();
    let foreign = b"{\"not\":\"our journal\"}\nplain text that is not JSON\n";
    fs::write(root.join(HISTORY_DOCUMENT), foreign).unwrap();

    let mut history = History::new(&root).unwrap();
    history.load().unwrap();
    assert!(!history.is_enabled());
    history.enable(Consent::owner_granted()).unwrap();

    let retained: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().contains(".rejected-"))
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(retained.len(), 1, "unreadable bytes are retained");
    assert_eq!(fs::read(&retained[0]).unwrap(), foreign.to_vec());
    assert!(history.is_enabled());
}

#[test]
fn each_rewrite_keeps_the_previous_whole_journal() {
    let root = temp_root("history-previous");
    let mut history = enabled_history(&root);
    history
        .record(entry("one", DeliveryState::Generated))
        .unwrap();
    history
        .record(entry("two", DeliveryState::Generated))
        .unwrap();
    let previous = root.join("history.v2.previous.jsonl");
    assert!(previous.is_file());
    let text = fs::read_to_string(previous).unwrap();
    assert!(text.contains("\"id\":\"one\""));
    assert!(!text.contains("\"id\":\"two\""));
}

#[test]
fn a_host_write_cannot_launder_an_imported_record() {
    let root = temp_root("history-launder");
    let mut history = enabled_history(&root);
    let mut legacy = HistoryEntry::new("legacy", "old");
    legacy.corrected = Some("new".to_owned());
    history.record_imported(legacy).unwrap();

    let mut overwrite = HistoryEntry::new("legacy", "old");
    overwrite.corrected = Some("new".to_owned());
    overwrite.delivery = DeliveryState::Verified;
    assert!(!history.record(overwrite).unwrap());
    assert!(history.entries()[0].imported);
    assert!(!history.entries()[0].is_verified());
}

#[test]
fn the_journal_is_valid_json_lines_with_a_counting_header() {
    let root = temp_root("history-lines");
    let mut history = enabled_history(&root);
    history
        .record(entry("one", DeliveryState::Generated))
        .unwrap();
    let text = fs::read_to_string(root.join(HISTORY_DOCUMENT)).unwrap();
    let mut parsed = 0;
    for line in text.lines() {
        if let Some(payload) = line
            .strip_prefix("# quarantined ")
            .or_else(|| line.strip_prefix("# stet-history "))
        {
            serde_json::from_str::<Value>(payload).expect("header is JSON");
        } else if line.starts_with('#') {
            panic!("unexpected header line: {line}");
        } else {
            let value: Value = serde_json::from_str(line).expect("record line is JSON");
            assert_eq!(value["schema"], 1);
            parsed += 1;
        }
    }
    assert_eq!(parsed, 1);
}
