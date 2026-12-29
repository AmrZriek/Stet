//! Versioned staging, verification and bounded extract for Stet V2 updates.
//!
//! This crate owns the hardware-free half of Package 9: the mechanics that move a
//! downloaded payload into a versioned install tree only after it has been
//! verified, keep the previously installed version runnable, and refuse hostile
//! archives before any file reaches disk. It holds no UI, no network code and no
//! process launching.
//!
//! Boundaries:
//! - [`staging`] owns the `versions/<version>` layout, the current-version pointer
//!   and the stage -> verify -> switch sequence.
//! - [`verify`] owns payload digests and the recorded signature status.
//! - [`extract`] owns bounded archive extraction: traversal, absolute paths,
//!   symlinks and size/entry/ratio bombs are typed refusals.
//! - [`error`] owns the user-visible failure surface, including permission and
//!   disk-space failures.
//!
//! Nothing in this crate signs anything. [`verify::SignatureStatus`] reports what
//! actually happened: a manifest signature is marked verified only after strict
//! Ed25519 verification under a caller-pinned key, and successful verification
//! binds the declared payload files by size and SHA-256. Verification remains
//! fail-closed when a release policy has no usable trust anchor. Authenticode on
//! the host, helper and installer is still a separate owner gate; see
//! [`OWNER_BLOCKED_RELEASE_STEPS`].
//!
//! Invariants:
//! - The current-version pointer moves only after the staged payload verified.
//! - A previous version directory is never removed by an update, a rollback or an
//!   interrupted switch.
//! - Every archive refusal names the rule it enforced; no guard is advisory.

mod fsutil;

pub mod archive;
pub mod error;
pub mod extract;
pub mod inflate;
pub mod manifest;
pub mod paths;
pub mod pointer;
pub mod signature;
pub mod staging;
pub mod verify;
pub mod version;

pub use error::{ErrorCategory, UpdateError};
pub use extract::{ExtractionPolicy, ExtractionReport};
pub use manifest::{MANIFEST_FILE_NAME, PayloadFile, PayloadManifest};
pub use paths::SafePath;
pub use signature::{
    MANIFEST_SIGNATURE_ALGORITHM, MANIFEST_SIGNATURE_DOMAIN, MAX_SIGNATURE_SIDECAR_BYTES,
    TrustedUpdateKey, manifest_signing_input,
};
pub use staging::{InstallRoot, RecoveryReport, StagedUpdate, SwitchOutcome};
pub use verify::{SignatureStatus, VerificationPolicy, VerificationReport};

/// Release steps that need the owner's hands, eyes or hardware. This crate does
/// not perform them and must never report them as done.
///
/// They are recorded here so a caller cannot accidentally present an unsigned,
/// developer-installed build as a qualified release.
pub const OWNER_BLOCKED_RELEASE_STEPS: [&str; 4] = [
    "Authenticode-sign the host, helper and installer artifacts with the publisher certificate",
    "Record the signing identity, timestamp authority and the resulting artifact digests",
    "Run install, update, rollback and interrupted-update rehearsals on a clean Windows 10/11 x64 machine",
    "Confirm the clean-machine run on real hardware, including the per-user install location and disk-space/permission failure messages",
];
