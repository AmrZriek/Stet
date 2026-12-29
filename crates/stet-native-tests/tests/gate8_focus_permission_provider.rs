#![cfg(windows)]

//! Focus/permission/provider coverage: multi-selection, terminal, elevated and
//! password classification, a hung provider, and a child that dies mid-transaction.
//!
//! Each case drives the production `NativeSession` orchestration against the
//! scripted stand-in. The stand-in is the existing test-only sidecar, extended
//! with three scripted modes: a second candidate selection range, and a hang or
//! crash after a set number of answered capture-ish requests. The default test
//! set still injects no input and never touches the interactive clipboard.
mod common;
use common::{Fixture, GATE_LOCK, StandinScript, session_with};
use std::time::{Duration, Instant};

fn make_fixture() -> Fixture {
    Fixture::new(123, common::fixture_pid(), "hello world", "hello")
}

/// A capture that must be refused; returns the honest error string.
fn refuse_capture(session: &mut stet_v2_native::NativeSession, what: &str) -> String {
    match session.capture(1, 0x78) {
        Err(err) => err,
        Ok(_) => panic!("{what}"),
    }
}

#[test]
fn every_provider_refusal_reaches_its_own_reason_and_never_target_lost() {
    let _guard = GATE_LOCK.lock().unwrap();
    for (outcome, expected) in [
        ("empty", "refused(empty)"),
        ("unsupported", "refused(unsupported)"),
        ("timeout", "refused(timeout)"),
        ("ambiguous", "refused(ambiguous)"),
        ("multiple_ranges", "refused(multiple_ranges)"),
        ("denied", "refused(denied)"),
        ("truncated", "refused(truncated)"),
        ("terminal", "refused(terminal)"),
        ("elevated", "refused(elevated)"),
        ("protected", "refused(protected)"),
    ] {
        let fixture = make_fixture();
        let script = StandinScript {
            outcome: outcome.to_string(),
            ..Default::default()
        };
        let mut session = session_with(&fixture, &script);
        let err = match session.capture(1, 0x78) {
            Err(err) => err,
            Ok(_) => panic!("a {outcome} provider was captured"),
        };
        assert!(err.contains(expected), "{outcome}: {err}");
        assert!(
            !err.contains("target_lost"),
            "{outcome} fell through to the generic loss reason: {err}"
        );
    }
}

#[test]
fn password_and_elevated_classification_names_the_specific_reason() {
    let _guard = GATE_LOCK.lock().unwrap();
    // A password/protected control is identified by the element, not by an
    // outcome word: the reply still claims "selected".
    let fixture = make_fixture();
    let script = StandinScript {
        is_password: true,
        ..Default::default()
    };
    let mut session = session_with(&fixture, &script);
    let err = refuse_capture(&mut session, "password control admitted");
    assert!(err.contains("refused(protected)"), "{err}");
    assert!(!err.contains("target_lost"), "{err}");

    // A higher-integrity target reports the decision-level elevated refusal.
    let fixture = make_fixture();
    let script = StandinScript {
        outcome: "elevated".to_string(),
        ..Default::default()
    };
    let mut session = session_with(&fixture, &script);
    let err = refuse_capture(&mut session, "elevated target captured");
    assert!(err.contains("refused(elevated)"), "{err}");
    assert!(!err.contains("target_lost"), "{err}");
}

#[test]
fn a_selected_reply_naming_two_ranges_is_refused_instead_of_guessed() {
    let _guard = GATE_LOCK.lock().unwrap();
    // The provider claims "selected" but names two candidate ranges. Picking
    // either one would be a wrong edit, so the host must refuse.
    let fixture = make_fixture();
    let script = StandinScript {
        multi_range: Some((6, 11)),
        ..Default::default()
    };
    let mut session = session_with(&fixture, &script);
    let err = refuse_capture(
        &mut session,
        "a two-range selection was resolved to one range",
    );
    assert!(err.contains("refused(multiple_ranges)"), "{err}");
    assert!(!err.contains("target_lost"), "{err}");
    // No proof exists, so no undo authority can appear either.
    assert!(!session.undo_available());
}

#[test]
fn a_provider_that_hangs_after_capture_times_out_and_exhausts_the_restart_budget() {
    let _guard = GATE_LOCK.lock().unwrap();
    // The initial capture answers both of its requests (capture + its own
    // revalidation); the next request, inside replace, hangs.
    let fixture = make_fixture();
    let script = StandinScript {
        hang_after: Some(2),
        ..Default::default()
    };
    let mut session = session_with(&fixture, &script);
    let started = Instant::now();
    let mut last = String::new();
    let mut exhausted = false;
    for round in 0..4 {
        let mut captured = session
            .capture(1, 0x78)
            .expect("the capture before the hang must succeed");
        let delivery = session.replace(&mut captured, 1, "HELLO", &Default::default());
        // A hang is never a success and never a claimed edit.
        assert_ne!(delivery.outcome, "attempted", "round {round}: {delivery:?}");
        assert_ne!(delivery.outcome, "verified", "round {round}: {delivery:?}");
        assert_ne!(
            delivery.clipboard, "restored",
            "round {round}: {delivery:?}"
        );
        assert_eq!(delivery.inserted_events, 0, "round {round}");
        assert!(!delivery.undo_available, "round {round}");
        assert!(!session.undo_available(), "round {round}");
        last = delivery.outcome;
        if last.contains("hung_broker") {
            exhausted = true;
            break;
        }
        assert_eq!(last, "refused(timeout)", "round {round}: {last}");
    }
    assert!(
        exhausted,
        "the three-restart circuit breaker never tripped: {last}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "the breaker looped: {:?}",
        started.elapsed()
    );
}

#[test]
fn a_child_that_dies_mid_transaction_refuses_without_committing_or_replaying() {
    let _guard = GATE_LOCK.lock().unwrap();
    // Capture answers both requests, then the child exits on the revalidation
    // request issued by replace.
    let fixture = make_fixture();
    let script = StandinScript {
        crash_after: Some(2),
        ..Default::default()
    };
    let mut session = session_with(&fixture, &script);
    let mut captured = session
        .capture(1, 0x78)
        .expect("the capture before the crash must succeed");
    assert_eq!(captured.original(), "hello");
    let delivery = session.replace(&mut captured, 1, "HELLO", &Default::default());
    // Nothing was injected, so the honest classification is a refusal/failure.
    // "uncertain" would claim a possible edit; the pre-injection crash cannot
    // have made one.
    assert!(!delivery.outcome.starts_with("attempted"), "{delivery:?}");
    assert!(!delivery.outcome.starts_with("verified"), "{delivery:?}");
    assert!(!delivery.outcome.starts_with("uncertain"), "{delivery:?}");
    assert_eq!(delivery.inserted_events, 0);
    assert_eq!(delivery.clipboard, "untouched");
    assert!(!delivery.undo_available);
    // The original is retained, and the proof's single attempt was consumed by
    // the refusal: no replay against the dead (or a replacement) child.
    assert_eq!(captured.original(), "hello");
    assert_eq!(
        session
            .replace(&mut captured, 1, "HELLO", &Default::default())
            .outcome,
        "refused(stale_job)"
    );
    assert!(!session.undo_available());
    assert_eq!(session.undo_expires_at_ms(), None);

    // The failed proof stays spent, but an explicit fresh capture must recover
    // using a new child. A fatal EOF table must not poison the app until exit.
    let fresh = session
        .capture(2, 0x78)
        .expect("fresh capture restarts the crashed sidecar");
    assert_eq!(fresh.original(), "hello");
    assert_eq!(fresh.job_id(), 2);
}

#[test]
fn repeated_child_crashes_exhaust_the_shared_lifetime_restart_budget() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = make_fixture();
    let script = StandinScript {
        crash_after: Some(2),
        ..Default::default()
    };
    let mut session = session_with(&fixture, &script);
    for job in 1..=4 {
        let mut captured = session.capture(job, 0x78).expect("fresh child capture");
        let failed = session.replace(&mut captured, job, "HELLO", &Default::default());
        assert_eq!(failed.inserted_events, 0);
        assert_ne!(failed.outcome, "verified");
        assert_eq!(failed.clipboard, "untouched");
    }
    let error = refuse_capture(&mut session, "crash restart budget must be bounded");
    assert!(error.contains("hung_broker"), "{error}");
    let repeated = refuse_capture(&mut session, "exhaustion must remain refused");
    assert!(repeated.contains("hung_broker"), "{repeated}");
}

#[test]
fn slow_sidecar_cold_start_warmup_survives_past_250ms_and_recovers_transient_ambiguous() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = make_fixture();
    let _ = session_with(&fixture, &StandinScript::default());
    unsafe {
        std::env::set_var("STET_STANDIN_PING_DELAY_MS", "400");
        std::env::set_var("STET_STANDIN_AMBIGUOUS_FIRST", "1");
    }
    let config = stet_v2_native::SidecarConfig {
        exe: common::standin_exe(),
        args: Vec::new(),
        first_response_budget_ms: 250,
    };
    let mut session = stet_v2_native::NativeSession::start_for_test(
        config,
        std::sync::Arc::clone(&fixture.window),
    )
    .expect("cold-start warmup pings must survive a 400ms startup delay");
    let captured = session
        .capture(1, 0x78)
        .expect("transient first-capture ambiguous must succeed after settle retry");
    assert_eq!(captured.original(), "hello");
}
