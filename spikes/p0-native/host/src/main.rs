//! Package-2 host probe entry point (`stet-p0-native`).
//!
//! **Status: incomplete.** Installed and unit-tested so far:
//!
//! * `json` — strict wire/evidence JSON (no serde; the probe has only the
//!   pinned `windows` dependency).
//! * `sha256` — fingerprints for §5 tokens and §10 evidence.
//! * `state` — §6 phases, §4 outcome taxonomy, `SendInput` accounting.
//! * `token` — the §5 target token and the pure pre-injection verification
//!   decision (`keys_held` / `target_lost` / `focus_lost` /
//!   `target_mismatch` / `stale_original`).
//! * `focus` — `focus_epoch` / `input_epoch` tracking and the ≤100 ms
//!   foreground/focused-control poll.
//! * `hotkey` — the §3/§8 thread-scoped hotkey pump (F9, Shift+F9, F10 with
//!   `MOD_NOREPEAT`, documented Ctrl+Alt+F8 fallback, self-ping latency).
//!
//! Still missing, and therefore not wired to a CLI: the sidecar client,
//! the clipboard engine and its materialization helper, injection and
//! read-back verification, the A1–A23 scenario runner, evidence/report
//! writers and `main`'s argument handling. This binary exits with a distinct
//! code and an explicit message rather than pretending to be runnable.

/// Focus/input epochs and the bounded foreground poll.
pub mod focus;
/// §3/§8 thread-scoped global hotkey pump.
pub mod hotkey;
/// Strict JSON value, parser and serializer for the §9 protocols and §10
/// evidence artifacts.
pub mod json;
/// SHA-256 (FIPS 180-4) and hex rendering.
pub mod sha256;
/// §9.1 client for the windowless MTA UIA sidecar.
pub mod sidecar;
/// Transaction phases, outcome taxonomy and injection accounting.
pub mod state;
/// §5 target token plus the pure pre-injection verification decision.
pub mod token;

fn main() {
    eprintln!(
        "stet-p0-native: host implementation incomplete; installed modules: \
         json, sha256, state, token, focus, hotkey, sidecar. Missing: clipboard \
         engine, injection/verification, scenario runner, CLI."
    );
    std::process::exit(2);
}
