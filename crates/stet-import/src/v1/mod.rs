//! V1 knowledge the source files do not state.
//!
//! Three things live here that a JSON file cannot tell us:
//!
//! - the map's per-key verdict and V2 destination ([`KEY_TABLE`], generated);
//! - which stored prompt body is a built-in and which version of it, identified
//!   by body digest rather than by display name;
//! - the values V1 derived at load time (slot math, legacy defaults) that a
//!   faithful import has to resolve the same way.

mod key_table;

pub use key_table::KEY_TABLE;

use sha2::{Digest, Sha256};

use crate::v1::BodyClass::{CurrentBuiltin, KnownNonDefault, OldBuiltinVersion};

/// Lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest.iter() {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// The map's disposition for one V1 key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Valid value preservation.
    Keep,
    /// Preservation through the stated rule, not blanket equality.
    Transform,
    /// Inactive in V2; the original value is archived, never executed.
    DropRuntime,
}

/// The map's verdict and destination for one V1 key.
pub fn classify_key(key: &str) -> Option<(Verdict, &'static str)> {
    KEY_TABLE
        .iter()
        .find(|(known, _, _)| *known == key)
        .map(|(_, verdict, destination)| (*verdict, *destination))
}

/// Which known body a stored prompt matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyClass {
    /// Byte-identical to a built-in body that ships in this V1 revision.
    CurrentBuiltin,
    /// A built-in body from an older V1 revision (V1 rewrites these at load).
    OldBuiltinVersion,
    /// A shipped non-builtin row, such as the default "Custom Patch" mode.
    KnownNonDefault,
    /// Not a known body: user-authored content, preserved verbatim.
    UserContent,
}

/// What kind of row a body belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyRole {
    /// A `custom_templates` row.
    Template,
    /// A `correction_modes` row.
    Mode,
}

/// One known prompt body, identified by digest only.
///
/// The bodies themselves are not copied into V2: a digest is enough to answer
/// "is this a built-in, and which version", and keeping the text out of this
/// crate avoids a second copy of product prompt content that could drift.
pub struct KnownBody {
    /// SHA-256 of the body string.
    pub sha256: &'static str,
    /// The display name V1 shipped with this body.
    pub name: &'static str,
    /// Which kind of row carries it.
    pub role: BodyRole,
    /// How this body relates to the current build.
    pub class: BodyClass,
}

/// Digests of the built-in and known-version bodies in V1 `c220ed6d`.
pub const KNOWN_BODIES: &[KnownBody] = &[
    KnownBody {
        sha256: "9cceedac0e95f47200aa77e51c97b1891ca42b67158280b4f769b831571b4848",
        name: "Clean Up Dictation",
        role: BodyRole::Template,
        class: CurrentBuiltin,
    },
    KnownBody {
        sha256: "7489e328c5c945ec175c988dfff4d84c52f30d821bb8d124a9acdbc4977d67a7",
        name: "Professional Tone",
        role: BodyRole::Template,
        class: CurrentBuiltin,
    },
    KnownBody {
        sha256: "49edce4519e60544b9b59b60974d4fb54a9c157c8a9dfc6eed4114f9e0de6cab",
        name: "Academic & Scholarly",
        role: BodyRole::Template,
        class: CurrentBuiltin,
    },
    KnownBody {
        sha256: "ed28d4874a982d78857f3053cfaeb6667a2648c93c8f2e78e53883ede8a6bda8",
        name: "Notes Assistant",
        role: BodyRole::Template,
        class: CurrentBuiltin,
    },
    KnownBody {
        sha256: "2168bc0cc4c128483da677a10ca280143fe81a8d97b7dd459bcd4a091c659e43",
        name: "Professional Tone (pre-1.3 body)",
        role: BodyRole::Template,
        class: OldBuiltinVersion,
    },
    KnownBody {
        sha256: "a2b3a219be8a211508a9827df0c388a1cda1bc3b989d1eb442071c380c149905",
        name: "Spelling Only",
        role: BodyRole::Mode,
        class: CurrentBuiltin,
    },
    KnownBody {
        sha256: "c97d7927fa04d5d251dc28f483f3ff659f2a16022fe8a941e803cdb03dd40d14",
        name: "Full Correction",
        role: BodyRole::Mode,
        class: CurrentBuiltin,
    },
    KnownBody {
        sha256: "163402d0eb9cae5f319ceaea1ae59158b232f39e274fb8d490df98745e194e59",
        name: "Rewrite & Polish",
        role: BodyRole::Mode,
        class: CurrentBuiltin,
    },
    KnownBody {
        sha256: "576ce2ed804d02a588754e9ba64d83ea52c67d24167897426df8c4bd74deaec5",
        name: "Custom Patch",
        role: BodyRole::Mode,
        class: KnownNonDefault,
    },
    KnownBody {
        sha256: "4a64854caeba8d6507df0d5189b9f25acf6d8c325401ba9f10984918de62cbfa",
        name: "Rewrite & Polish (pre-1.3 body)",
        role: BodyRole::Mode,
        class: OldBuiltinVersion,
    },
    KnownBody {
        sha256: "1f2757b8b01375fb7345c32b9e7188b0ed4d17eb7055dad2f5f3251d94d25518",
        name: "Rewrite & Polish (pre-1.4 body)",
        role: BodyRole::Mode,
        class: OldBuiltinVersion,
    },
];

/// Old Spelling Only bodies are recognised by prefix because that is how V1
/// detects them (a startswith test, not an equality test).
pub const OLD_SPELLING_ONLY_PREFIXES: &[&str] = &[
    "Fix spelling mistakes. Change nothing else.",
    "You are a precise spellchecker.",
];

/// What a stored body is, and the digest that proved it.
#[derive(Clone, Debug)]
pub struct BodyIdentity {
    /// How the body relates to the known set.
    pub class: BodyClass,
    /// The known name, when the body matched one.
    pub known_name: Option<&'static str>,
    /// SHA-256 of the body as stored.
    pub sha256: String,
}

/// Identify a stored prompt body without trusting its display name.
pub fn identify_body(role: BodyRole, prompt: &str) -> BodyIdentity {
    let digest = sha256_hex(prompt.as_bytes());
    for known in KNOWN_BODIES {
        if known.role == role && known.sha256 == digest {
            return BodyIdentity {
                class: known.class,
                known_name: Some(known.name),
                sha256: digest,
            };
        }
    }
    if role == BodyRole::Mode
        && OLD_SPELLING_ONLY_PREFIXES
            .iter()
            .any(|prefix| prompt.starts_with(prefix))
    {
        return BodyIdentity {
            class: OldBuiltinVersion,
            known_name: Some("Spelling Only (pre-1.4 body)"),
            sha256: digest,
        };
    }
    BodyIdentity {
        class: BodyClass::UserContent,
        known_name: None,
        sha256: digest,
    }
}

/// V1's default divergence thresholds, indexed by built-in mode row.
pub const DEFAULT_THRESHOLDS: [f64; 4] = [0.45, 0.75, 0.97, 1.0];

/// Threshold values V1 resets on load, indexed by built-in mode row.
pub const DRIFTED_THRESHOLDS: [&[f64]; 3] = [&[0.35, 0.4, 0.55, 0.7], &[0.65, 1.0], &[0.90, 1.0]];

/// How a stored threshold relates to V1's own drift handling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ThresholdProvenance {
    /// The value the current default carries.
    Current,
    /// A value V1 itself would reset on load. **Not applied by the importer.**
    Drifted,
    /// Not a finite number in [0, 1].
    Invalid,
    /// The row carried no threshold.
    Missing,
}

/// Classify a stored threshold for reporting, without changing it.
pub fn threshold_provenance(row: usize, value: Option<f64>) -> ThresholdProvenance {
    let Some(value) = value else {
        return ThresholdProvenance::Missing;
    };
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return ThresholdProvenance::Invalid;
    }
    let current = DEFAULT_THRESHOLDS.get(row).copied().unwrap_or(1.0);
    if (value - current).abs() < 1e-9 {
        return ThresholdProvenance::Current;
    }
    if let Some(drifted) = DRIFTED_THRESHOLDS.get(row)
        && drifted.iter().any(|known| (value - known).abs() < 1e-9)
    {
        return ThresholdProvenance::Drifted;
    }
    ThresholdProvenance::Current
}

/// V1's default `context_size`; used to derive the auto flag V1 derives.
pub const DEFAULT_CONTEXT_SIZE: i64 = 12800;

/// Layer counts V1 users typed to mean "as many as possible".
///
/// V1 has no sentinel branch for these values; V2 policy reinterprets them as
/// Auto. The raw number is always preserved in the import report.
pub const FULL_OFFLOAD_SENTINELS: &[i64] = &[999, 99];

/// V1's Windows default hotkey triple, used to recognise an untouched default set.
pub const DEFAULT_HOTKEYS: [(&str, &str, &str); 3] = [
    ("f9", "panel", "full_correction"),
    ("f10", "silent", "spelling_only"),
    ("shift+f9", "panel", "rewrite_polish"),
];

/// Stable V2 task ids for the three built-in strengths.
pub const BUILTIN_MODE_IDS: [&str; 3] = ["spelling_only", "full_correction", "rewrite_polish"];

/// The built-in strength display names V1 ships.
pub const BUILTIN_MODE_NAMES: [&str; 3] = ["Spelling Only", "Full Correction", "Rewrite & Polish"];

/// V1 silently kept only this many protected terms.
pub const PROTECTED_TERM_CAP: usize = 200;

/// V1 silently truncated each protected term to this many characters.
pub const PROTECTED_TERM_CHARS: usize = 60;

/// Template names V1 treats as its old built-in starter set.
///
/// V1 replaces the whole template list with the shipped defaults when every
/// stored name is in this set. The importer never does that: it preserves rows
/// and reports the difference.
pub const LEGACY_TEMPLATE_NAMES: &[&str] = &[
    "Email",
    "Social",
    "Formal",
    "Tighten",
    "Headline",
    "Executive Email",
    "Team Chat",
    "Customer Support",
    "Product Update",
    "Decision Memo",
    "Social Post",
    "Email Polish",
    "Executive Briefing",
    "Fix Grammar",
    "Rewrite & Polish",
    "Polish and Refine",
    "Fix Grammar Only",
    "Simplify",
    "Clean Up Dictation",
    "Professional Tone",
    "Fix Note Formatting",
    "Convert to Notes",
    "Notes Assistant",
];

/// A stable id fragment: lowercase ascii alphanumerics joined by single dashes.
pub fn slug(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last_dash = true;
    for character in text.chars() {
        if character.is_ascii_alphanumeric() {
            out.push(character.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "item".to_owned()
    } else {
        out
    }
}
