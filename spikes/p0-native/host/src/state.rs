//! Transaction state machine, outcome taxonomy and injection accounting.
//!
//! This module is pure: no Win32 calls, no clock, no I/O. Everything the
//! probe reports about a job is decided here from observed facts handed in
//! by the orchestration layer, which keeps the §6 contract ("states:
//! prepared -> injecting -> attempted -> verified | uncertain |
//! refused(reason) | failed(reason)") testable without a desktop.

/// Capture outcomes of P2-SCOPE §4. The sidecar reports these; the host
/// never invents one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureOutcome {
    Selected,
    Empty,
    Unsupported,
    Timeout,
    Ambiguous,
    Truncated,
    MultipleRanges,
    Protected,
    Denied,
    TargetLost,
    Elevated,
    Terminal,
}

impl CaptureOutcome {
    /// Stable lowercase code used on the wire and in evidence.
    pub fn code(self) -> &'static str {
        match self {
            CaptureOutcome::Selected => "selected",
            CaptureOutcome::Empty => "empty",
            CaptureOutcome::Unsupported => "unsupported",
            CaptureOutcome::Timeout => "timeout",
            CaptureOutcome::Ambiguous => "ambiguous",
            CaptureOutcome::Truncated => "truncated",
            CaptureOutcome::MultipleRanges => "multiple_ranges",
            CaptureOutcome::Protected => "protected",
            CaptureOutcome::Denied => "denied",
            CaptureOutcome::TargetLost => "target_lost",
            CaptureOutcome::Elevated => "elevated",
            CaptureOutcome::Terminal => "terminal",
        }
    }

    /// Strict parse of a sidecar `outcome` field (§9.1). Unknown words are
    /// a protocol violation, not a default outcome.
    pub fn parse(word: &str) -> Option<CaptureOutcome> {
        Some(match word {
            "selected" => CaptureOutcome::Selected,
            "empty" => CaptureOutcome::Empty,
            "unsupported" => CaptureOutcome::Unsupported,
            "timeout" => CaptureOutcome::Timeout,
            "ambiguous" => CaptureOutcome::Ambiguous,
            "truncated" => CaptureOutcome::Truncated,
            "multiple_ranges" => CaptureOutcome::MultipleRanges,
            "protected" => CaptureOutcome::Protected,
            "denied" => CaptureOutcome::Denied,
            "target_lost" => CaptureOutcome::TargetLost,
            "elevated" => CaptureOutcome::Elevated,
            "terminal" => CaptureOutcome::Terminal,
            _ => return None,
        })
    }

    /// Whether absence of usable text was *positively* observed, which is
    /// what distinguishes `empty` from the failure modes.
    pub fn is_selected(self) -> bool {
        matches!(self, CaptureOutcome::Selected)
    }
}

/// Why a job stopped before (or instead of) editing anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// UIA positively reported a zero-length selection. Never a
    /// copy-current-line fallback (§4).
    KnownEmpty,
    /// No usable text pattern — the only outcome allowed one clipboard
    /// capture fallback (§4); the refusal fires when the fallback also
    /// fails to produce attributable text.
    Unsupported,
    Truncated,
    Protected,
    MultipleRanges,
    Ambiguous,
    Timeout,
    Denied,
    Elevated,
    Terminal,
    TargetLost,
    /// Foreground/element/control identity no longer matches the token.
    TargetMismatch,
    /// Foreground left the captured window and the single focus restore
    /// attempt did not bring it back.
    FocusLost,
    /// Physical trigger/Shift/Ctrl/Alt still down after the bounded wait.
    KeysHeld,
    /// Live selection no longer equals the captured original.
    StaleOriginal,
    /// Some existing clipboard representation cannot be safely duplicated.
    UnsupportedClipboardFormat,
    /// Aggregate snapshot exceeds the 32 MiB policy cap.
    SnapshotTooLarge,
    /// The user copied something else after the strict snapshot but before publication.
    ClipboardChanged,
    /// Delayed-format materialization exceeded its helper deadline.
    MaterializationTimeout,
    /// Sidecar exhausted its restart budget without answering.
    HungBroker,
    /// A second trigger arrived while a transaction was active (§3).
    Busy,
    /// The operator cancelled with F10 before injection.
    Cancelled,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Refusal::KnownEmpty => "known_empty",
            Refusal::Unsupported => "unsupported",
            Refusal::Truncated => "truncated",
            Refusal::Protected => "protected",
            Refusal::MultipleRanges => "multiple_ranges",
            Refusal::Ambiguous => "ambiguous",
            Refusal::Timeout => "timeout",
            Refusal::Denied => "denied",
            Refusal::Elevated => "elevated",
            Refusal::Terminal => "terminal",
            Refusal::TargetLost => "target_lost",
            Refusal::TargetMismatch => "target_mismatch",
            Refusal::FocusLost => "focus_lost",
            Refusal::KeysHeld => "keys_held",
            Refusal::StaleOriginal => "stale_original",
            Refusal::UnsupportedClipboardFormat => "unsupported_clipboard_format",
            Refusal::SnapshotTooLarge => "snapshot_too_large",
            Refusal::ClipboardChanged => "clipboard_changed",
            Refusal::MaterializationTimeout => "materialization_timeout",
            Refusal::HungBroker => "hung_broker",
            Refusal::Busy => "busy",
            Refusal::Cancelled => "cancelled",
        }
    }

    /// Map a capture outcome onto the refusal it implies, when the outcome
    /// means "nothing was captured". `selected` and `unsupported` are the
    /// two outcomes that are not by themselves terminal refusals here.
    pub fn from_capture_outcome(outcome: CaptureOutcome) -> Option<Refusal> {
        Some(match outcome {
            CaptureOutcome::Selected => return None,
            CaptureOutcome::Unsupported => return None,
            CaptureOutcome::Empty => Refusal::KnownEmpty,
            CaptureOutcome::Timeout => Refusal::Timeout,
            CaptureOutcome::Ambiguous => Refusal::Ambiguous,
            CaptureOutcome::Truncated => Refusal::Truncated,
            CaptureOutcome::MultipleRanges => Refusal::MultipleRanges,
            CaptureOutcome::Protected => Refusal::Protected,
            CaptureOutcome::Denied => Refusal::Denied,
            CaptureOutcome::TargetLost => Refusal::TargetLost,
            CaptureOutcome::Elevated => Refusal::Elevated,
            CaptureOutcome::Terminal => Refusal::Terminal,
        })
    }
}

/// Why a job that reached injection did not reach `verified`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UncertainReason {
    /// Fewer `SendInput` events were inserted than the transformed text
    /// needs; the document may be partially edited.
    PartialInput,
    /// Injection completed but no read-back observation was available.
    NoReadback,
    /// Read-back produced bytes that do not equal the transformed text.
    ReadbackMismatch,
    /// The sidecar died between injection and verification.
    VerifyUnavailable,
}

impl UncertainReason {
    pub fn code(self) -> &'static str {
        match self {
            UncertainReason::PartialInput => "partial_input",
            UncertainReason::NoReadback => "no_readback",
            UncertainReason::ReadbackMismatch => "readback_mismatch",
            UncertainReason::VerifyUnavailable => "verify_unavailable",
        }
    }
}

/// Why a job failed outright.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureReason {
    /// `SendInput` inserted zero events (§6).
    NoInputEvents,
    /// A §9 frame violated the protocol.
    Protocol,
    /// The sidecar could not be started at all.
    SidecarUnavailable,
    /// Clipboard mutation or helper protocol violated its contract.
    Clipboard,
    /// Anything the probe could not attribute to a documented cause; the
    /// evidence carries the detail string.
    Internal,
}

impl FailureReason {
    pub fn code(self) -> &'static str {
        match self {
            FailureReason::NoInputEvents => "no_input_events",
            FailureReason::Protocol => "protocol",
            FailureReason::SidecarUnavailable => "sidecar_unavailable",
            FailureReason::Clipboard => "clipboard",
            FailureReason::Internal => "internal",
        }
    }
}

/// Terminal classification of one job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    Verified,
    Uncertain(UncertainReason),
    Refused(Refusal),
    Failed(FailureReason),
}

impl Resolution {
    /// The §6 outcome word.
    pub fn kind(self) -> &'static str {
        match self {
            Resolution::Verified => "verified",
            Resolution::Uncertain(_) => "uncertain",
            Resolution::Refused(_) => "refused",
            Resolution::Failed(_) => "failed",
        }
    }

    /// `refused(reason)` / `uncertain(reason)` rendering used in evidence.
    pub fn code(self) -> String {
        match self {
            Resolution::Verified => "verified".to_string(),
            Resolution::Uncertain(reason) => format!("uncertain({})", reason.code()),
            Resolution::Refused(reason) => format!("refused({})", reason.code()),
            Resolution::Failed(reason) => format!("failed({})", reason.code()),
        }
    }

    pub fn is_verified(self) -> bool {
        matches!(self, Resolution::Verified)
    }
}

/// Phases of a job. `Idle` is the only phase in which a new job may start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Prepared,
    Injecting,
    Attempted,
    Verified,
    Uncertain,
    Refused,
    Failed,
}

impl Phase {
    pub fn code(self) -> &'static str {
        match self {
            Phase::Idle => "idle",
            Phase::Prepared => "prepared",
            Phase::Injecting => "injecting",
            Phase::Attempted => "attempted",
            Phase::Verified => "verified",
            Phase::Uncertain => "uncertain",
            Phase::Refused => "refused",
            Phase::Failed => "failed",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Phase::Verified | Phase::Uncertain | Phase::Refused | Phase::Failed
        )
    }
}

/// Illegal state transition. Loud by construction: the orchestrator never
/// transitions opportunistically.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransitionError {
    pub from: Phase,
    pub to: Phase,
}

impl std::fmt::Display for TransitionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "illegal transaction transition {} -> {}",
            self.from.code(),
            self.to.code()
        )
    }
}

impl std::error::Error for TransitionError {}

/// A single job's state. Exactly one injection can be performed because
/// `begin` only succeeds from `Idle` and `inject_started` only from
/// `Prepared`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Machine {
    phase: Phase,
}

impl Default for Machine {
    fn default() -> Self {
        Machine { phase: Phase::Idle }
    }
}

impl Machine {
    pub fn new() -> Machine {
        Machine::default()
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Admit a new job. Any trigger while a job is active is `Busy` (§3):
    /// it never enqueues a second capture or a second injection.
    pub fn begin(&mut self) -> Result<(), Refusal> {
        if self.phase != Phase::Idle {
            return Err(Refusal::Busy);
        }
        self.phase = Phase::Prepared;
        Ok(())
    }

    /// Move to injection. Only reachable from `Prepared`.
    pub fn inject_started(&mut self) -> Result<(), TransitionError> {
        self.transition(Phase::Injecting)
    }

    pub fn attempted(&mut self) -> Result<(), TransitionError> {
        self.transition(Phase::Attempted)
    }

    pub fn verified(&mut self) -> Result<(), TransitionError> {
        self.transition(Phase::Verified)
    }

    pub fn uncertain(&mut self) -> Result<(), TransitionError> {
        self.transition(Phase::Uncertain)
    }

    pub fn refused(&mut self) -> Result<(), TransitionError> {
        self.transition(Phase::Refused)
    }

    pub fn failed(&mut self) -> Result<(), TransitionError> {
        self.transition(Phase::Failed)
    }

    /// Complete a job in the terminal phase implied by `resolution`. All
    /// ordering rules live in [`Self::is_legal`], so a resolution the
    /// pipeline could not have reached is a loud `TransitionError`.
    pub fn resolve(&mut self, resolution: Resolution) -> Result<(), TransitionError> {
        let to = match resolution {
            Resolution::Verified => Phase::Verified,
            Resolution::Uncertain(_) => Phase::Uncertain,
            Resolution::Refused(_) => Phase::Refused,
            Resolution::Failed(_) => Phase::Failed,
        };
        self.transition(to)
    }

    /// The complete legal transition table.
    ///
    /// * `Verified` is only reachable from `Attempted`: a full `SendInput`
    ///   count is `attempted` and nothing more (§6).
    /// * `Refused` is only reachable before injection starts — a refusal
    ///   asserts that no edit was attempted.
    /// * `Uncertain` covers the two post-injection observation failures.
    fn is_legal(from: Phase, to: Phase) -> bool {
        matches!(
            (from, to),
            (Phase::Idle, Phase::Prepared)
                | (Phase::Prepared, Phase::Injecting)
                | (Phase::Injecting, Phase::Attempted)
                | (Phase::Attempted, Phase::Verified)
                | (Phase::Injecting, Phase::Uncertain)
                | (Phase::Attempted, Phase::Uncertain)
                | (Phase::Idle, Phase::Refused)
                | (Phase::Prepared, Phase::Refused)
                | (Phase::Prepared, Phase::Failed)
                | (Phase::Injecting, Phase::Failed)
                | (Phase::Attempted, Phase::Failed)
        )
    }

    fn transition(&mut self, to: Phase) -> Result<(), TransitionError> {
        if !Self::is_legal(self.phase, to) {
            return Err(TransitionError {
                from: self.phase,
                to,
            });
        }
        self.phase = to;
        Ok(())
    }
}

/// Result of accounting the `SendInput` return value against the expected
/// event count (§6): "0 inserted events => failed(no_input_events); fewer
/// than expected => uncertain(partial_input); full count => attempted only".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accounting {
    /// 0 of `expected` events were inserted.
    FailedNoEvents,
    /// `inserted < expected`: the document may be partially mutated.
    Partial,
    /// `inserted >= expected`: full count, still only `attempted`.
    Full,
}

/// Pure accounting decision. `expected` is the number of keyboard events
/// the transformed text requires (2 per UTF-16 code unit).
pub fn account_injection(expected: usize, inserted: usize) -> Accounting {
    if inserted == 0 {
        Accounting::FailedNoEvents
    } else if inserted < expected {
        Accounting::Partial
    } else {
        Accounting::Full
    }
}

/// Map accounting onto the pre-verification resolution.
pub fn resolution_for_accounting(accounting: Accounting) -> Option<Resolution> {
    match accounting {
        Accounting::FailedNoEvents => Some(Resolution::Failed(FailureReason::NoInputEvents)),
        Accounting::Partial => Some(Resolution::Uncertain(UncertainReason::PartialInput)),
        Accounting::Full => None,
    }
}

/// Event stages of §10 (`events.jsonl`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Hotkey,
    Snapshot,
    Capture,
    Decision,
    Publish,
    Inject,
    Verify,
    Restore,
    Outcome,
}

impl Stage {
    pub fn code(self) -> &'static str {
        match self {
            Stage::Hotkey => "hotkey",
            Stage::Snapshot => "snapshot",
            Stage::Capture => "capture",
            Stage::Decision => "decision",
            Stage::Publish => "publish",
            Stage::Inject => "inject",
            Stage::Verify => "verify",
            Stage::Restore => "restore",
            Stage::Outcome => "outcome",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn happy_path_reaches_verified() {
        let mut m = Machine::new();
        assert_eq!(m.phase(), Phase::Idle);
        m.begin().unwrap();
        assert_eq!(m.phase(), Phase::Prepared);
        m.inject_started().unwrap();
        assert_eq!(m.phase(), Phase::Injecting);
        m.attempted().unwrap();
        m.verified().unwrap();
        assert_eq!(m.phase(), Phase::Verified);
        assert!(m.phase().is_terminal());
    }

    #[test]
    fn any_trigger_while_active_is_busy() {
        let mut m = Machine::new();
        m.begin().unwrap();
        for _ in 0..5 {
            assert_eq!(m.begin(), Err(Refusal::Busy));
        }
        // Still the same single job: a Busy admission changes nothing.
        assert_eq!(m.phase(), Phase::Prepared);
    }

    #[test]
    fn cannot_inject_twice() {
        let mut m = Machine::new();
        m.begin().unwrap();
        m.inject_started().unwrap();
        m.attempted().unwrap();
        // A second injection is an illegal transition from `attempted`.
        assert_eq!(
            m.inject_started().unwrap_err(),
            TransitionError {
                from: Phase::Attempted,
                to: Phase::Injecting
            }
        );
    }

    #[test]
    fn refusal_only_before_injection() {
        let mut m = Machine::new();
        m.begin().unwrap();
        m.resolve(Resolution::Refused(Refusal::KeysHeld)).unwrap();
        assert_eq!(m.phase(), Phase::Refused);

        let mut m = Machine::new();
        m.begin().unwrap();
        m.inject_started().unwrap();
        // Keys-held after injection has begun would be a mis-ordered
        // pipeline; the machine refuses to record it as a refusal.
        assert!(m.resolve(Resolution::Refused(Refusal::KeysHeld)).is_err());
    }

    #[test]
    fn verified_requires_a_full_injection() {
        let mut m = Machine::new();
        m.begin().unwrap();
        m.resolve(Resolution::Verified).unwrap_err();
        m.inject_started().unwrap();
        m.attempted().unwrap();
        m.resolve(Resolution::Verified).unwrap();
        // Terminal: nothing else is legal afterwards.
        assert!(
            m.resolve(Resolution::Uncertain(UncertainReason::NoReadback))
                .is_err()
        );
        assert!(m.begin().is_err());
    }

    #[test]
    fn accounting_matches_the_contract() {
        assert_eq!(account_injection(10, 0), Accounting::FailedNoEvents);
        assert_eq!(account_injection(10, 9), Accounting::Partial);
        assert_eq!(account_injection(10, 10), Accounting::Full);
        // Full count => attempted only, never verified by accounting alone.
        assert_eq!(resolution_for_accounting(Accounting::Full), None);
        assert_eq!(
            resolution_for_accounting(Accounting::FailedNoEvents),
            Some(Resolution::Failed(FailureReason::NoInputEvents))
        );
        assert_eq!(
            resolution_for_accounting(Accounting::Partial),
            Some(Resolution::Uncertain(UncertainReason::PartialInput))
        );
    }

    #[test]
    fn zero_expected_events_is_still_a_no_input_failure() {
        // An empty transformed text must never be sent; if it were, the
        // accounting would report zero inserted events.
        assert_eq!(account_injection(0, 0), Accounting::FailedNoEvents);
    }

    #[test]
    fn codes_are_stable_strings() {
        assert_eq!(CaptureOutcome::MultipleRanges.code(), "multiple_ranges");
        assert_eq!(Refusal::HungBroker.code(), "hung_broker");
        assert_eq!(
            Resolution::Refused(Refusal::StaleOriginal).code(),
            "refused(stale_original)"
        );
        assert_eq!(
            Resolution::Uncertain(UncertainReason::PartialInput).code(),
            "uncertain(partial_input)"
        );
        assert_eq!(Resolution::Verified.kind(), "verified");
        assert_eq!(Stage::Outcome.code(), "outcome");
    }

    #[test]
    fn capture_outcomes_parse_strictly_and_round_trip() {
        for outcome in [
            CaptureOutcome::Selected,
            CaptureOutcome::Empty,
            CaptureOutcome::Unsupported,
            CaptureOutcome::Timeout,
            CaptureOutcome::Ambiguous,
            CaptureOutcome::Truncated,
            CaptureOutcome::MultipleRanges,
            CaptureOutcome::Protected,
            CaptureOutcome::Denied,
            CaptureOutcome::TargetLost,
            CaptureOutcome::Elevated,
            CaptureOutcome::Terminal,
        ] {
            assert_eq!(CaptureOutcome::parse(outcome.code()), Some(outcome));
        }
        assert_eq!(CaptureOutcome::parse("Selected"), None);
        assert_eq!(CaptureOutcome::parse(""), None);
    }

    #[test]
    fn capture_outcomes_map_to_refusals() {
        assert_eq!(
            Refusal::from_capture_outcome(CaptureOutcome::Empty),
            Some(Refusal::KnownEmpty)
        );
        assert_eq!(
            Refusal::from_capture_outcome(CaptureOutcome::Terminal),
            Some(Refusal::Terminal)
        );
        // `unsupported` is the one outcome that may still be recovered by
        // the single clipboard fallback, so it is not a refusal by itself.
        assert_eq!(
            Refusal::from_capture_outcome(CaptureOutcome::Unsupported),
            None
        );
        assert_eq!(
            Refusal::from_capture_outcome(CaptureOutcome::Selected),
            None
        );
    }
}
