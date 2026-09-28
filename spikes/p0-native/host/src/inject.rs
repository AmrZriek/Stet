//! Unicode injection via `SendInput` (§6) and its transform.
//!
//! Injection is one commit attempt with Unicode `KEYBDINPUT` events (UTF-16
//! code units, surrogate-pair safe): two events (key-down + key-up) per
//! code unit. Event accounting goes through [`crate::state`]: 0 inserted
//! events ⇒ `failed(no_input_events)`; fewer than expected ⇒
//! `uncertain(partial_input)`; the full count ⇒ `attempted` only.
//! There is exactly one commit attempt: never a replay, never an alternate
//! chord, never a paste fallback.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput,
    VIRTUAL_KEY,
};

use crate::state::{Accounting, Resolution, account_injection, resolution_for_accounting};

/// §3: `probe-transform v1` — `to_ascii_uppercase` (ASCII letters only;
/// every other code point unchanged).
pub fn probe_transform(text: &str) -> String {
    text.to_ascii_uppercase()
}

/// Key-down + key-up for one UTF-16 code unit.
fn unit_events(unit: u16) -> [INPUT; 2] {
    // `INPUT_0` is a `union` of plain `Copy` payloads; selecting the
    // documented `ki` member per construction is sound.
    let down = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: unit,
                dwFlags: KEYEVENTF_UNICODE,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let up = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: unit,
                dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    [down, up]
}

/// Pure construction of the event array for `text` (2 per UTF-16 unit,
/// surrogate-pair safe by construction since Rust's UTF-16 iterator emits
/// the pair as two units). Empty text needs zero events.
pub fn build_events(text: &str) -> Vec<INPUT> {
    let mut events = Vec::new();
    for unit in text.encode_utf16() {
        events.extend_from_slice(&unit_events(unit));
    }
    events
}

/// Expected event count for `text`.
pub fn expected_event_count(text: &str) -> usize {
    text.encode_utf16().count() * 2
}

/// Judge an insertion count. Thin wrapper over [`account_injection`] so the
/// orchestration layer has one import.
pub fn judge_insertion(expected: usize, inserted: usize) -> Accounting {
    account_injection(expected, inserted)
}

/// Map an insertion count onto the pre-verification resolution: `Some` for
/// the terminal `failed`/`uncertain` cases, `None` when the full count was
/// inserted (the job is `attempted` and proceeds to verification).
pub fn resolution_for_insertion(expected: usize, inserted: usize) -> Option<Resolution> {
    resolution_for_accounting(judge_insertion(expected, inserted))
}

/// Send `text` as Unicode keyboard events (live only). Returns the number
/// of events `SendInput` reports as inserted; the caller judges it with
/// [`resolution_for_insertion`]. Exactly one call: the caller never retries.
pub fn live_send_text(text: &str) -> usize {
    let events = build_events(text);
    if events.is_empty() {
        return 0;
    }
    unsafe { SendInput(&events, std::mem::size_of::<INPUT>() as i32) as usize }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::FailureReason;
    use crate::state::UncertainReason;

    #[test]
    fn transform_uppercases_ascii_only() {
        assert_eq!(probe_transform("Hello world"), "HELLO WORLD");
        assert_eq!(probe_transform("αβγ déjà 123"), "αβγ DéJà 123");
    }

    #[test]
    fn events_are_two_per_unit_and_surrogate_safe() {
        assert_eq!(expected_event_count("AB"), 4);
        assert_eq!(build_events("AB").len(), 4);
        // U+1F600 is a surrogate pair: 2 units, 4 events.
        assert_eq!(expected_event_count("😀"), 4);
        assert_eq!(build_events("😀").len(), 4);
        assert_eq!(expected_event_count(""), 0);
        assert!(build_events("").is_empty());
    }

    #[test]
    fn zero_events_is_failure() {
        assert_eq!(
            resolution_for_insertion(4, 0),
            Some(Resolution::Failed(FailureReason::NoInputEvents))
        );
    }

    #[test]
    fn partial_events_are_uncertain() {
        assert_eq!(
            resolution_for_insertion(4, 2),
            Some(Resolution::Uncertain(UncertainReason::PartialInput))
        );
    }

    #[test]
    fn full_count_proceeds_to_verification() {
        assert_eq!(resolution_for_insertion(4, 4), None);
        assert_eq!(
            resolution_for_insertion(0, 0),
            Some(Resolution::Failed(FailureReason::NoInputEvents))
        );
    }
}
