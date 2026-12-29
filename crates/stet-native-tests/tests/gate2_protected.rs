#![cfg(windows)]

//! Password/elevation outcomes must be reached; target_lost is a test failure.
mod common;
use common::{Fixture, GATE_LOCK, StandinScript, session_with};

#[test]
fn password_and_elevation_refuse_with_the_specific_reason() {
    let _guard = GATE_LOCK.lock().unwrap();
    for password in [true, false] {
        let fixture = Fixture::new(123, common::fixture_pid(), "secret text", "secret");
        let script = StandinScript {
            is_password: password,
            outcome: if password { "selected" } else { "elevated" }.into(),
            ..Default::default()
        };
        let mut session = session_with(&fixture, &script);
        let err = match session.capture(1, 0x78) {
            Err(err) => err,
            Ok(_) => panic!("protected capture admitted"),
        };
        assert!(
            err.contains(if password {
                "refused(protected)"
            } else {
                "refused(elevated)"
            }),
            "{err}"
        );
        assert!(
            !err.contains("target_lost"),
            "the intended guard was never reached"
        );
    }
}
