#![cfg(windows)]

//! Real child transport faults after readiness, reached through production capture.
mod common;
use common::{Fixture, GATE_LOCK, StandinScript, session_with};

#[test]
fn crashed_sidecar_is_a_transport_error_not_target_loss() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = Fixture::new(123, common::fixture_pid(), "hello world", "hello");
    let mut session = session_with(
        &fixture,
        &StandinScript {
            crash_after_ping: true,
            ..Default::default()
        },
    );
    let err = match session.capture(1, 0x78) {
        Err(err) => err,
        Ok(_) => panic!("dead child captured"),
    };
    assert!(!err.contains("target_lost"), "{err}");
    assert!(
        err.contains("io")
            || err.contains("closed")
            || err.contains("reader")
            || err.contains("writing"),
        "{err}"
    );
}

#[test]
fn hung_sidecar_exhausts_the_real_request_and_restart_budgets() {
    let _guard = GATE_LOCK.lock().unwrap();
    let fixture = Fixture::new(123, common::fixture_pid(), "hello world", "hello");
    let mut session = session_with(
        &fixture,
        &StandinScript {
            hang: true,
            ..Default::default()
        },
    );
    let started = std::time::Instant::now();
    let mut last = String::new();
    for _ in 0..4 {
        last = match session.capture(1, 0x78) {
            Err(err) => err,
            Ok(_) => panic!("hung child captured"),
        };
        assert!(!last.contains("target_lost"), "{last}");
        if last.contains("hung_broker") {
            break;
        }
        assert!(last.contains("exceeded its 2500 ms budget"), "{last}");
    }
    assert!(
        last.contains("hung_broker"),
        "circuit breaker did not trip: {last}"
    );
    assert!(started.elapsed() >= std::time::Duration::from_millis(2500));
    assert!(started.elapsed() < std::time::Duration::from_secs(20));
}
