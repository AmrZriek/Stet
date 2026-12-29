//! Dotted numeric versions and the upgrade comparison the switch relies on.
//!
//! A version is one to four dot-separated decimal components ("1", "1.4",
//! "1.4.2", "1.4.2.7"). Components are compared numerically, shorter versions pad
//! with zeros. Pre-release tags, build metadata and wildcards are refused rather
//! than guessed at, because a guessed order could let a downgrade through.

use std::cmp::Ordering;
use std::fmt;

use crate::UpdateError;

const MAX_COMPONENTS: usize = 4;
const MAX_TEXT_LEN: usize = 64;

/// A validated dotted numeric version.
#[derive(Debug, Clone)]
pub struct Version {
    text: String,
    components: Vec<u64>,
}

impl Version {
    /// Parse and validate a version string.
    pub fn parse(text: &str) -> Result<Self, UpdateError> {
        let invalid = || UpdateError::InvalidVersion {
            text: text.to_string(),
        };
        if text.is_empty() || text.len() > MAX_TEXT_LEN {
            return Err(invalid());
        }
        let mut components = Vec::new();
        for part in text.split('.') {
            if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(invalid());
            }
            if part.len() > 1 && part.starts_with('0') {
                return Err(invalid());
            }
            components.push(part.parse::<u64>().map_err(|_| invalid())?);
        }
        if components.is_empty() || components.len() > MAX_COMPONENTS {
            return Err(invalid());
        }
        Ok(Self {
            text: text.to_string(),
            components,
        })
    }

    /// The version exactly as it was written.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    fn padded(&self, len: usize) -> impl Iterator<Item = u64> + '_ {
        self.components
            .iter()
            .copied()
            .chain(std::iter::repeat(0))
            .take(len)
    }
}

impl PartialEq for Version {
    /// Equality follows the same zero-padded numeric order used for comparison, so
    /// "1.0" and "1.0.0" are the same version rather than an inconsistent pair.
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Version {}

impl std::hash::Hash for Version {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        // Hash the padded four-component form so equal versions hash equally.
        for component in self.padded(MAX_COMPONENTS) {
            state.write_u64(component);
        }
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let len = self.components.len().max(other.components.len());
        self.padded(len).cmp(other.padded(len))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// Refuse a candidate that is not strictly newer than `current`.
pub fn require_upgrade(current: &Version, candidate: &Version) -> Result<(), UpdateError> {
    if candidate > current {
        Ok(())
    } else {
        Err(UpdateError::NotAnUpgrade {
            current: current.to_string(),
            candidate: candidate.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).expect("fixture version parses")
    }

    #[test]
    fn parses_and_prints_dotted_versions() {
        for text in ["1", "1.0", "1.4.2", "1.4.2.7", "0.0.1", "10.20.30"] {
            assert_eq!(version(text).as_str(), text);
        }
    }

    #[test]
    fn refuses_malformed_versions() {
        for text in [
            "",
            "1.",
            ".1",
            "1..2",
            "v1",
            "1.0-beta",
            "1.0+build",
            "1.0.0.0.0",
            "01",
            "1.-1",
            "1.2.x",
            " 1",
        ] {
            assert!(
                matches!(
                    Version::parse(text),
                    Err(UpdateError::InvalidVersion { .. })
                ),
                "{text:?} should be refused"
            );
        }
    }

    #[test]
    fn orders_numerically_with_zero_padding() {
        assert!(version("1.10") > version("1.9"));
        assert!(version("1.0.1") > version("1.0"));
        assert_eq!(version("1.0"), version("1.0.0"));
        assert_eq!(version("1"), version("1.0.0.0"));
        assert!(version("2") > version("1.99.99.99"));
    }

    #[test]
    fn equality_follows_the_same_order_as_comparison() {
        assert_eq!(version("1.0"), version("1.0.0"));
        assert_eq!(version("1"), version("1.0.0.0"));
        assert_ne!(version("1.0"), version("1.0.1"));
        let mut set = std::collections::HashSet::new();
        set.insert(version("1.0"));
        set.insert(version("1.0.0"));
        assert_eq!(set.len(), 1, "equal versions must hash equally");
    }

    #[test]
    fn equal_version_is_not_an_upgrade() {
        assert!(matches!(
            require_upgrade(&version("1.2.3"), &version("1.2.3")),
            Err(UpdateError::NotAnUpgrade { .. })
        ));
    }

    #[test]
    fn older_version_is_refused_as_a_downgrade() {
        let error = require_upgrade(&version("1.2.3"), &version("1.2.2")).expect_err("downgrade");
        assert!(matches!(error, UpdateError::NotAnUpgrade { .. }));
    }

    #[test]
    fn newer_version_is_accepted() {
        require_upgrade(&version("1.2.3"), &version("1.2.4")).expect("newer candidate");
        require_upgrade(&version("1.2.3"), &version("1.3")).expect("newer candidate");
    }
}
