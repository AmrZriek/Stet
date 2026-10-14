//! Gate 3 — sidecar crash/hang during capture or injection.
//!
//! The contract: if the sidecar dies (parent/child crash) or stops answering
//! (hung broker), the delivery must report `uncertain` — never a false
//! `verified` — the original is retained, and nothing is committed to the
//! document.
//!
//! The stand-in drives both conditions directly:
//! - `crash_after_ping`: answers the readiness ping then exits, so every later
//!   op hits a dead child.
//! - `hang`: answers nothing, so the client's budget expires and it exercises
//!   its kill/restart/hung-broker path. This replaces the `--slow`/`--hang` CLI
//!   flags, which the real sidecar rejects outright (`crates/stet-uia` exits 2
//!   on any argument), so those flags cannot be used against production.

mod common;

use common::{Fixture, GATE_LOCK, StandinScript, session_with};

/// The sidecar dies right after the readiness ping. `start` succeeds (the ping
/// was answered), so the failure lands during capture. The session must refuse
/// or report uncertain — never claim a delivery it could not verify.
#[test]
fn sidecar_crash_never_claims_verified() {
    let _guard = GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new(
        0x00AB_CDEE_1234_5678,
        common::spawn_live_pid(),
        "hello world",
        "hello",
    );
    let script = StandinScript {
        crash_after_ping: true,
        ..Default::default()
    };
    let mut session = session_with(&fixture, &script);
    match session.capture(1, 0x74) {
        Err(_) => {
            // Capture already reported the dead child: nothing was delivered.
        }
        Ok(mut captured) => {
            let delivery = session.replace(&mut captured, 1, "HELLO", &Default::default());
            assert_ne!(
                delivery.outcome, "verified",
                "a crashed sidecar must never report verified"
            );
            assert!(!delivery.undo_available, "no undo is minted without proof");
        }
    }
}

/// The sidecar stops answering entirely. The client's per-request budget
/// expires, it kills and restarts the child up to its bound, and then reports
/// `refused(hung_broker)`. The session must surface that as a refusal — never
/// as a delivery, and never by blocking forever.
#[test]
fn hung_broker_refuses_within_its_bound() {
    let _guard = GATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fixture = Fixture::new(
        0x00AB_CDEE_1234_5678,
        common::spawn_live_pid(),
        "hello world",
        "hello",
    );
    let script = StandinScript {
        hang: true,
        // A short first-response budget would make `start` fail on the ping; the
        // hang begins after the ping, so keep the readiness budget generous and
        // let the capture request hit the hang.
        ..Default::default()
    };
    // The stand-in answers the ping before hanging (crash/hang both begin after
    // ping), so the session starts and capture is where it stalls.
    let mut session = session_with(&fixture, &script);
    let started = std::time::Instant::now();
    let result = session.capture(2, 0x74);
    // The client must give up within its bounded budget, not hang the test.
    assert!(
        started.elapsed() < std::time::Duration::from_secs(30),
        "capture must be bounded, took {:?}",
        started.elapsed()
    );
    match result {
        Ok(_) => panic!("a hung sidecar must refuse, but capture succeeded"),
        Err(err) => assert!(
            err.contains("hung_broker") || err.contains("target_lost") || err.contains("broker"),
            "the refusal should name the hung broker, got {err}"
        ),
    }
}
