//! Package-2 host probe entry point (`stet-p0-native`).
//!
//! Installed modules:
//!
//! * `json` — serde_json wire/evidence adapter with bounded strict decoding.
//! * `sha256` — fingerprints for §5 tokens and §10 evidence.
//! * `state` — §6 phases, §4 outcome taxonomy, `SendInput` accounting.
//! * `token` — the §5 target token and the pure pre-injection verification
//!   decision (`keys_held` / `target_lost` / `focus_lost` /
//!   `target_mismatch` / `stale_original`).
//! * `focus` — `focus_epoch` / `input_epoch` tracking and the ≤100 ms
//!   foreground/focused-control poll.
//! * `hotkey` — the §3/§8 thread-scoped hotkey pump (F9, Shift+F9, F10 with
//!   `MOD_NOREPEAT`, documented Ctrl+Alt+F8 fallback, self-ping latency).
//! * `sidecar` — §9.1 client for the windowless MTA UIA sidecar.
//! * `clip` — the §7 clipboard snapshot/publish/restore engine on its own
//!   OLE STA thread (pure policy unit-tested without a clipboard).
//! * `clip_materialize` — the `clip-materialize` helper-process entry for
//!   delayed-render materialization (caller-enforced 1000 ms budget).
//! * `inject` — one native paste chord, Unicode fixture input, event
//!   accounting, `probe-transform v1`.
//! * `verify` — post-injection read-back verification plus the single-use
//!   in-memory undo token.
//! * `scenario` — the automatable §11 rows A1–A23 with fake-target driving
//!   over the §9.2 stdio protocol.
//! * `report` — the five §10 evidence artifacts with never-upgraded
//!   `pass|fail|unverified` verdicts.
//! * `cli` — the §8 command line with the `--live` acknowledgement gate.
//!
//! Argument handling lives in [`cli`]; any subcommand that creates windows,
//! sends input, or mutates the real clipboard requires `--live`.

/// The §8 CLI with the `--live` acknowledgement gate.
pub mod cli;
/// The §7 clipboard snapshot/publish/restore engine.
pub mod clip;
/// The `clip-materialize` helper-process entry (§7).
pub mod clip_materialize;
/// Focus/input epochs and the bounded foreground poll.
pub mod focus;
/// §3/§8 thread-scoped global hotkey pump.
pub mod hotkey;
/// Native paste chord and Unicode fixture input (§6a/§6).
pub mod inject;
/// Strict JSON value, parser and serializer for the §9 protocols and §10
/// evidence artifacts.
pub mod json;
/// Hotkey-listening probe entry (`listen`, owner cases B1–B8).
pub mod listen;
/// Package-2 correctness regression suite and private station isolation (§8, §11).
pub mod regression;
/// The five §10 evidence artifacts.
pub mod report;
/// The automatable §11 scenario rows A1–A23.
pub mod scenario;
/// SHA-256 (FIPS 180-4) and hex rendering.
pub mod sha256;
/// §9.1 client for the windowless MTA UIA sidecar.
pub mod sidecar;
/// Transaction phases, outcome taxonomy and injection accounting.
pub mod state;
/// §5 target token plus the pure pre-injection verification decision.
pub mod token;
/// Post-injection verification and the single-use undo token.
pub mod verify;

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.iter().any(|arg| arg == "-h" || arg == "--help")
        && !matches!(
            argv.first().map(String::as_str),
            Some(
                "scenarios"
                    | "clip-seed"
                    | "clip-dump"
                    | "clip-publish"
                    | "clip-restore"
                    | "clip-materialize"
                    | "target-launch"
                    | "uia-ping"
                    | "listen"
                    | "regress"
            )
        )
    {
        print!("{}", cli::USAGE);
        return;
    }
    let invocation = match cli::parse(&argv) {
        Ok(invocation) => invocation,
        Err(detail) => {
            eprintln!("stet-p0-native: {detail}");
            eprintln!("{cli_usage}", cli_usage = cli::USAGE);
            std::process::exit(2);
        }
    };
    std::process::exit(cli::run(&invocation));
}
