//! Ctrl+V paste chord injection via `SendInput` (§6a).
//!
//! Injection is one commit attempt with a four-event Ctrl+V chord (Ctrl down,
//! V down, V up, Ctrl up) executed in a single `SendInput` call. Event accounting
//! goes through [`crate::state`]: 0 inserted events ⇒ `failed(no_input_events)`;
//! fewer than 4 events ⇒ `uncertain(partial_input)`; all 4 events ⇒ `attempted` only.
//! There is exactly one commit attempt: never a replay, never an alternate
//! chord, never a paste fallback.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    VIRTUAL_KEY, VK_CONTROL,
};

use crate::state::{Accounting, Resolution, account_injection, resolution_for_accounting};

/// Virtual-key code for 'V' (ASCII 0x56).
pub const VK_V: VIRTUAL_KEY = VIRTUAL_KEY(0x56);

/// Virtual-key code for 'C' (ASCII 0x43), used only by the copy chord.
pub const VK_C: VIRTUAL_KEY = VIRTUAL_KEY(0x43);

/// Helper to build a single virtual-key `INPUT` record (key-down or key-up).
fn key_event(vk: VIRTUAL_KEY, keyup: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if keyup {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Pure construction of the 4-event Ctrl+V paste chord:
/// 1. Ctrl down
/// 2. V down
/// 3. V up
/// 4. Ctrl up
pub fn build_paste_chord_events() -> [INPUT; 4] {
    [
        key_event(VK_CONTROL, false),
        key_event(VK_V, false),
        key_event(VK_V, true),
        key_event(VK_CONTROL, true),
    ]
}

/// Expected event count for the Ctrl+V paste chord (exactly 4 events).
pub fn expected_paste_event_count() -> usize {
    4
}

/// Pure construction of the single Ctrl+C copy chord the §6 fallback may send:
/// Ctrl down, C down, C up, Ctrl up. There is no alternate chord and no retry.
pub fn build_copy_chord_events() -> [INPUT; 4] {
    [
        key_event(VK_CONTROL, false),
        key_event(VK_C, false),
        key_event(VK_C, true),
        key_event(VK_CONTROL, true),
    ]
}

/// Expected event count for the Ctrl+C copy chord (exactly 4 events).
pub fn expected_copy_event_count() -> usize {
    4
}

fn release_partial_chord(key: VIRTUAL_KEY, inserted: usize) {
    let mut release = Vec::with_capacity(2);
    if inserted == 2 {
        release.push(key_event(key, true));
    }
    if (1..=3).contains(&inserted) {
        release.push(key_event(VK_CONTROL, true));
    }
    if !release.is_empty() {
        let _ = unsafe { SendInput(&release, std::mem::size_of::<INPUT>() as i32) };
    }
}

/// Send the one permitted Ctrl+C chord as a single `SendInput` batch (live
/// only). The caller judges the inserted count and never calls this again.
pub fn live_send_copy_chord() -> usize {
    let events = build_copy_chord_events();
    let inserted = unsafe { SendInput(&events, std::mem::size_of::<INPUT>() as i32) as usize };
    if (1..=3).contains(&inserted) {
        release_partial_chord(VK_C, inserted);
    }
    inserted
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

/// Send the Ctrl+V paste chord as a single `SendInput` batch (live only).
/// Returns the number of events `SendInput` reports as inserted (0..=4);
/// the caller judges it with [`resolution_for_insertion`]. Exactly one call:
/// the caller never retries.
pub fn live_send_paste_chord() -> usize {
    let events = build_paste_chord_events();
    let inserted = unsafe { SendInput(&events, std::mem::size_of::<INPUT>() as i32) as usize };
    if (1..=3).contains(&inserted) {
        release_partial_chord(VK_V, inserted);
    }
    inserted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::FailureReason;
    use crate::state::UncertainReason;

    #[test]
    fn paste_chord_events_are_four_virtual_keys_in_order() {
        let events = build_paste_chord_events();
        assert_eq!(events.len(), 4);
        assert_eq!(expected_paste_event_count(), 4);

        unsafe {
            // Event 0: Ctrl down
            assert_eq!(events[0].r#type, INPUT_KEYBOARD);
            assert_eq!(events[0].Anonymous.ki.wVk, VK_CONTROL);
            assert_eq!(events[0].Anonymous.ki.dwFlags, KEYBD_EVENT_FLAGS(0));

            // Event 1: V down
            assert_eq!(events[1].r#type, INPUT_KEYBOARD);
            assert_eq!(events[1].Anonymous.ki.wVk, VK_V);
            assert_eq!(events[1].Anonymous.ki.dwFlags, KEYBD_EVENT_FLAGS(0));

            // Event 2: V up
            assert_eq!(events[2].r#type, INPUT_KEYBOARD);
            assert_eq!(events[2].Anonymous.ki.wVk, VK_V);
            assert_eq!(events[2].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);

            // Event 3: Ctrl up
            assert_eq!(events[3].r#type, INPUT_KEYBOARD);
            assert_eq!(events[3].Anonymous.ki.wVk, VK_CONTROL);
            assert_eq!(events[3].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
        }
    }

    #[test]
    fn copy_chord_events_are_four_virtual_keys_in_order() {
        let events = build_copy_chord_events();
        assert_eq!(expected_copy_event_count(), 4);
        unsafe {
            assert_eq!(events[0].Anonymous.ki.wVk, VK_CONTROL);
            assert_eq!(events[0].Anonymous.ki.dwFlags, KEYBD_EVENT_FLAGS(0));
            assert_eq!(events[1].Anonymous.ki.wVk, VK_C);
            assert_eq!(events[1].Anonymous.ki.dwFlags, KEYBD_EVENT_FLAGS(0));
            assert_eq!(events[2].Anonymous.ki.wVk, VK_C);
            assert_eq!(events[2].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
            assert_eq!(events[3].Anonymous.ki.wVk, VK_CONTROL);
            assert_eq!(events[3].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
        }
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
            resolution_for_insertion(4, 1),
            Some(Resolution::Uncertain(UncertainReason::PartialInput))
        );
        assert_eq!(
            resolution_for_insertion(4, 2),
            Some(Resolution::Uncertain(UncertainReason::PartialInput))
        );
        assert_eq!(
            resolution_for_insertion(4, 3),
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
