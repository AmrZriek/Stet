//! When a loaded model may be released, and whether one loads at startup.
//!
//! This module is policy only: it never launches, stops or watches a process. The worker in
//! `main.rs` owns the backend slots and asks these functions for a decision, so the rules can
//! be tested without a server, a model file or a clock.
//!
//! The idle clock belongs to a backend, not to the window. Correction and a separate Chat
//! backend each have one; a Chat that inherits the correction model shares the correction
//! clock because it shares the process. The clock starts when the backend becomes `Ready`,
//! restarts on every use, and restarts when the policy changes so time accrued under a
//! different rule is never inherited.

use std::time::{Duration, Instant};

use crate::settings_store::{MAX_IDLE_SECONDS, MIN_IDLE_SECONDS};

/// How long a loaded backend may sit unused before it is released.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    pub keep_loaded: bool,
    pub idle: Duration,
}

impl Policy {
    /// Build a policy from the stored leaves. The period is clamped here as well as in the
    /// settings accessor so a policy built by hand cannot release a model almost immediately.
    pub fn new(keep_loaded: bool, idle_seconds: u64) -> Self {
        Self {
            keep_loaded,
            idle: Duration::from_secs(idle_seconds.clamp(MIN_IDLE_SECONDS, MAX_IDLE_SECONDS)),
        }
    }
}

/// The moment a loaded backend last became ready or was last used, under one policy.
#[derive(Clone, Copy, Debug)]
pub struct IdleClock {
    policy: Policy,
    since: Instant,
}

impl IdleClock {
    pub fn new(policy: Policy, now: Instant) -> Self {
        Self { policy, since: now }
    }

    pub fn policy(&self) -> Policy {
        self.policy
    }

    /// Adopt a changed policy and restart the clock. Returns whether anything changed, so the
    /// worker only pays for a mutation when a setting actually moved.
    pub fn retune(&mut self, policy: Policy, now: Instant) -> bool {
        if self.policy == policy {
            return false;
        }
        self.policy = policy;
        self.since = now;
        true
    }

    /// Record a use: the idle period starts again from here.
    pub fn touch(&mut self, now: Instant) {
        self.since = now;
    }

    fn elapsed(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.since)
    }
}

/// Whether an idle backend should be released now.
///
/// `in_use` covers a correction job or a Chat turn still streaming: a long run must not be
/// killed because it outlived the idle period. `deferred` covers an open proof while the
/// review window is visible: the clock keeps running so no deadline is silently lost, and
/// dismissing/hiding the window or completing a verified replace restarts the clock from
/// the interaction time in `main.rs` so a model does not unload the instant you close it.
pub fn release_due(clock: &IdleClock, now: Instant, in_use: bool, deferred: bool) -> bool {
    !clock.policy.keep_loaded && !in_use && !deferred && clock.elapsed(now) >= clock.policy.idle
}

/// Whether startup should enqueue a correction load before the first capture.
///
/// `configured` means a server and a model path are both present. `requested` is the stored
/// choice; `verify` marks a `STET_VERIFY=1` run, which must never launch a model on its own.
pub fn autoload_on_startup(configured: bool, requested: bool, verify: bool) -> bool {
    configured && requested && !verify
}

/// A short, human phrase for a stored idle period. Used in status text, never as a countdown.
pub fn idle_phrase(seconds: u64) -> String {
    let (count, unit) = if seconds >= 3600 && seconds.is_multiple_of(3600) {
        (seconds / 3600, "hour")
    } else if seconds >= 60 && seconds.is_multiple_of(60) {
        (seconds / 60, "minute")
    } else {
        (seconds, "second")
    };
    if count == 1 {
        format!("1 {unit}")
    } else {
        format!("{count} {unit}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(keep_loaded: bool, idle_seconds: u64) -> (IdleClock, Instant) {
        let now = Instant::now();
        (
            IdleClock::new(Policy::new(keep_loaded, idle_seconds), now),
            now,
        )
    }

    #[test]
    fn a_kept_model_never_releases_however_long_it_sits() {
        let (clock, now) = clock(true, 300);
        assert!(!release_due(
            &clock,
            now + Duration::from_secs(86_400),
            false,
            false
        ));
    }

    #[test]
    fn an_idle_model_releases_at_the_period_and_not_before() {
        let (clock, now) = clock(false, 300);
        assert!(!release_due(
            &clock,
            now + Duration::from_secs(299),
            false,
            false
        ));
        assert!(release_due(
            &clock,
            now + Duration::from_secs(300),
            false,
            false
        ));
    }

    #[test]
    fn use_restarts_the_period() {
        let (mut clock, now) = clock(false, 300);
        let used = now + Duration::from_secs(250);
        clock.touch(used);
        assert!(!release_due(
            &clock,
            used + Duration::from_secs(299),
            false,
            false
        ));
        assert!(release_due(
            &clock,
            used + Duration::from_secs(300),
            false,
            false
        ));
    }

    #[test]
    fn a_long_run_is_never_released_while_it_is_still_in_use() {
        let (clock, now) = clock(false, 30);
        assert!(!release_due(
            &clock,
            now + Duration::from_secs(600),
            true,
            false
        ));
    }

    #[test]
    fn an_open_proof_defers_release_but_does_not_stop_the_clock() {
        let (clock, now) = clock(false, 300);
        let closed = now + Duration::from_secs(400);
        // Still open: the period has elapsed, but the proof owns the backend.
        assert!(!release_due(&clock, closed, false, true));
        // Closed after the period elapsed: the very next tick releases, no second wait.
        assert!(release_due(&clock, closed, false, false));
    }

    #[test]
    fn changing_the_policy_restarts_the_clock() {
        let (mut clock, now) = clock(false, 300);
        let changed = now + Duration::from_secs(299);
        assert!(clock.retune(Policy::new(false, 30), changed));
        assert!(!release_due(&clock, changed, false, false));
        assert!(release_due(
            &clock,
            changed + Duration::from_secs(30),
            false,
            false
        ));
        // The same policy is not a change, so a poll does not keep pushing the clock out.
        assert!(!clock.retune(Policy::new(false, 30), changed + Duration::from_secs(29)));
        assert!(release_due(
            &clock,
            changed + Duration::from_secs(30),
            false,
            false
        ));
    }

    #[test]
    fn an_out_of_range_period_is_clamped_in_both_directions() {
        assert_eq!(
            Policy::new(false, 0).idle,
            Duration::from_secs(MIN_IDLE_SECONDS)
        );
        assert_eq!(
            Policy::new(false, u64::MAX).idle,
            Duration::from_secs(MAX_IDLE_SECONDS)
        );
    }

    #[test]
    fn startup_load_needs_a_configured_model_a_request_and_a_real_run() {
        assert!(autoload_on_startup(true, true, false));
        assert!(!autoload_on_startup(true, false, false));
        assert!(!autoload_on_startup(false, true, false));
        assert!(!autoload_on_startup(true, true, true));
    }

    #[test]
    fn idle_phrases_read_as_whole_units() {
        assert_eq!(idle_phrase(30), "30 seconds");
        assert_eq!(idle_phrase(60), "1 minute");
        assert_eq!(idle_phrase(300), "5 minutes");
        assert_eq!(idle_phrase(3600), "1 hour");
        assert_eq!(idle_phrase(86_400), "24 hours");
    }
}
