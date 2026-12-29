#![cfg(windows)]

mod common;
use common::{Fixture, GATE_LOCK, StandinScript, session_with};
use stet_v2_core::{
    correction::{CorrectionJob, Identity, Task},
    protection::full_correction,
};
use stet_v2_desktop::state::RunSelection;

#[test]
fn rerunning_changes_generation_but_keeps_unused_native_capture_authority() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = Fixture::new(123, common::fixture_pid(), "hello world", "hello");
    let mut native = session_with(&fixture, &StandinScript::default());
    let mut capture = native.capture(1, 0x78).unwrap();
    let original_id = Identity {
        job: 1,
        model: 9,
        config: 17,
    };
    let mut first = CorrectionJob::new(original_id, full_correction("hello", &[]).unwrap());
    first.complete(original_id, "HELLO", "stop", false).unwrap();
    let selection = RunSelection {
        task: Task::Spelling,
        task_id: "spelling".into(),
        strength_id: "spelling".into(),
        template_id: None,
        instructions: None,
        additional: String::new(),
        terms: vec![],
    };
    let mut rerun = selection.prepare_rerun(&first, 2).unwrap();
    let current_id = rerun.identity();
    assert!(
        rerun
            .complete(original_id, "old output", "stop", false)
            .is_err(),
        "a previous generation must not complete the new proof"
    );
    rerun.complete(current_id, "Hello", "stop", false).unwrap();
    let text = rerun.take_replacement(current_id).unwrap();
    let delivery = native.replace(&mut capture, current_id.job, &text, &Default::default());
    assert_eq!(
        delivery.outcome, "refused(test_injection_disabled)",
        "a rerun must reach the guarded injection boundary, not stale_job"
    );
    assert_eq!(delivery.inserted_events, 0);
    assert_eq!(delivery.clipboard, "untouched");
    assert_eq!(
        current_id,
        Identity {
            job: 1,
            model: 9,
            config: 18
        }
    );
    let replay = native.replace(&mut capture, current_id.job, &text, &Default::default());
    assert_eq!(replay.outcome, "refused(stale_job)");
}
