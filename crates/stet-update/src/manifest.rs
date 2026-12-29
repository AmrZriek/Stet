//! The payload manifest: which files an update contains and what they must hash to.
//!
//! The manifest is plain text so a person can read it in a release folder and a
//! reviewer can diff it:
//!
//! ```text
//! stet-update-manifest 1
//! version 1.2.3
//! file <sha256-hex> <size-bytes> <relative/path>
//! ```
//!
//! Lines beginning with `#` and empty lines are comments. The manifest file itself
//! is never listed in its own file set; it is covered by the archive's own digest.

use crate::UpdateError;
use crate::fsutil::{sha256_file, sha256_hex, walk_files};
use crate::paths::SafePath;
use crate::version::Version;
use std::io::Read;
use std::path::Path;

/// File name a payload carries its manifest under, at the payload root.
pub const MANIFEST_FILE_NAME: &str = "stet-update-manifest.txt";
/// The same manifest byte limit enforced by the desktop archive preview.
pub const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

const MANIFEST_HEADER: &str = "stet-update-manifest 1";
const VERSION_PREFIX: &str = "version ";
const FILE_PREFIX: &str = "file ";
const DIGEST_LEN: usize = 64;

/// One file the payload declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayloadFile {
    /// Relative path, validated by [`SafePath`].
    pub path: SafePath,
    /// Exact size in bytes.
    pub size: u64,
    /// Lower-case SHA-256 hex digest.
    pub digest: String,
}

/// A parsed payload manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayloadManifest {
    version: Version,
    files: Vec<PayloadFile>,
}

impl PayloadManifest {
    /// Read an ordinary manifest file with a limit before and during the read.
    pub fn read(path: &Path) -> Result<Self, UpdateError> {
        let metadata = crate::fsutil::link_metadata(path, "inspect the update manifest")?;
        if crate::fsutil::is_reparse_point(&metadata) || !metadata.is_file() {
            return Err(UpdateError::EntryRefused {
                entry: path.display().to_string(),
                rule: "update manifest is not an ordinary file",
            });
        }
        let file = crate::fsutil::open_ordinary_read(path, "read the update manifest")?;
        let size = file
            .metadata()
            .map_err(|error| UpdateError::from_io("inspect the update manifest", path, error))?
            .len();
        let too_large = |declared| UpdateError::EntryTooLarge {
            entry: MANIFEST_FILE_NAME.to_owned(),
            declared,
            limit: MAX_MANIFEST_BYTES,
        };
        if size > MAX_MANIFEST_BYTES {
            return Err(too_large(size));
        }
        let mut bytes = Vec::new();
        file.take(MAX_MANIFEST_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| UpdateError::from_io("read the update manifest", path, error))?;
        if bytes.len() as u64 > MAX_MANIFEST_BYTES {
            return Err(too_large(bytes.len() as u64));
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| UpdateError::ManifestInvalid {
            line: 1,
            rule: "manifest is not UTF-8",
        })?;
        Self::parse(text)
    }

    /// The version this payload installs.
    pub fn version(&self) -> &Version {
        &self.version
    }

    /// Declared files, in manifest order.
    pub fn files(&self) -> &[PayloadFile] {
        &self.files
    }

    /// Look up one declared file by relative path.
    pub fn file(&self, path: &str) -> Option<&PayloadFile> {
        self.files.iter().find(|file| file.path.as_str() == path)
    }

    /// Total bytes the manifest declares.
    pub fn declared_total_bytes(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }

    /// SHA-256 over the canonical manifest text; identifies the payload contents.
    pub fn payload_digest(&self) -> String {
        sha256_hex(self.render().as_bytes())
    }

    /// Parse manifest text, refusing anything ambiguous.
    pub fn parse(text: &str) -> Result<Self, UpdateError> {
        if text.len() as u64 > MAX_MANIFEST_BYTES {
            return Err(UpdateError::EntryTooLarge {
                entry: MANIFEST_FILE_NAME.to_owned(),
                declared: text.len() as u64,
                limit: MAX_MANIFEST_BYTES,
            });
        }
        let mut header_seen = false;
        let mut version: Option<Version> = None;
        let mut files: Vec<PayloadFile> = Vec::new();
        let mut seen_paths = std::collections::HashSet::<String>::new();
        let mut total_bytes = 0u64;
        let mut last_line = 0usize;

        for (index, raw) in text.lines().enumerate() {
            let line_number = index + 1;
            last_line = line_number;
            let line = raw.trim_end_matches('\r');
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let invalid = |rule: &'static str| UpdateError::ManifestInvalid {
                line: line_number,
                rule,
            };
            if !header_seen {
                if line != MANIFEST_HEADER {
                    return Err(invalid("missing `stet-update-manifest 1` header"));
                }
                header_seen = true;
                continue;
            }
            if let Some(rest) = line.strip_prefix(VERSION_PREFIX) {
                if version.is_some() {
                    return Err(invalid("version is declared twice"));
                }
                if !files.is_empty() {
                    return Err(invalid("version must come before the file list"));
                }
                version =
                    Some(Version::parse(rest.trim()).map_err(|_| invalid("invalid version"))?);
                continue;
            }
            if let Some(rest) = line.strip_prefix(FILE_PREFIX) {
                if version.is_none() {
                    return Err(invalid("file line before the version line"));
                }
                let mut parts = rest.splitn(3, ' ');
                let digest = parts.next().unwrap_or_default();
                let size_text = parts.next().ok_or_else(|| invalid("missing size"))?;
                let path_text = parts.next().ok_or_else(|| invalid("missing path"))?;
                if digest.len() != DIGEST_LEN
                    || !digest
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                {
                    return Err(invalid("digest is not 64 lower-case hex characters"));
                }
                let size = size_text
                    .parse::<u64>()
                    .map_err(|_| invalid("size is not a decimal byte count"))?;
                let path = SafePath::parse(path_text).map_err(|error| invalid(error.rule()))?;
                if path.is_directory() {
                    return Err(invalid("file entry is a directory"));
                }
                if !seen_paths.insert(path.as_str().to_owned()) {
                    return Err(invalid("duplicate file path"));
                }
                total_bytes = total_bytes
                    .checked_add(size)
                    .ok_or_else(|| invalid("total size exceeds the supported byte count"))?;
                files.push(PayloadFile {
                    path,
                    size,
                    digest: digest.to_string(),
                });
                continue;
            }
            return Err(invalid("unknown manifest line"));
        }

        if !header_seen {
            return Err(UpdateError::ManifestInvalid {
                line: last_line.max(1),
                rule: "manifest is empty",
            });
        }
        let version = version.ok_or(UpdateError::ManifestInvalid {
            line: last_line.max(1),
            rule: "manifest has no version line",
        })?;
        if files.is_empty() {
            return Err(UpdateError::ManifestInvalid {
                line: last_line.max(1),
                rule: "manifest lists no files",
            });
        }
        Ok(Self { version, files })
    }

    /// Render the canonical manifest text.
    pub fn render(&self) -> String {
        let mut text = String::new();
        text.push_str(MANIFEST_HEADER);
        text.push('\n');
        text.push_str(VERSION_PREFIX);
        text.push_str(self.version.as_str());
        text.push('\n');
        for file in &self.files {
            text.push_str(FILE_PREFIX);
            text.push_str(&file.digest);
            text.push(' ');
            text.push_str(&file.size.to_string());
            text.push(' ');
            text.push_str(file.path.as_str());
            text.push('\n');
        }
        text
    }

    /// Build a manifest by hashing every file under `root`.
    ///
    /// The manifest file itself is skipped when present, so regenerating over a
    /// payload folder is idempotent.
    pub fn generate(root: &std::path::Path, version: Version) -> Result<Self, UpdateError> {
        let mut files = Vec::new();
        for relative in walk_files(root)? {
            if relative == MANIFEST_FILE_NAME {
                continue;
            }
            let path = SafePath::parse(&relative).map_err(|error| UpdateError::EntryRefused {
                entry: relative.clone(),
                rule: error.rule(),
            })?;
            let full = path.join_to(root);
            let (digest, size) = sha256_file(&full)?;
            files.push(PayloadFile { path, size, digest });
        }
        if files.is_empty() {
            return Err(UpdateError::ManifestInvalid {
                line: 1,
                rule: "payload folder holds no files to publish",
            });
        }
        Ok(Self { version, files })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest_text() -> String {
        [
            "# a comment",
            "stet-update-manifest 1",
            "version 1.2.3",
            "file e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 0 placeholder.txt",
        ]
        .join("\n")
    }

    #[test]
    fn parses_a_canonical_manifest() {
        let manifest = PayloadManifest::parse(&manifest_text()).expect("manifest parses");
        assert_eq!(manifest.version().as_str(), "1.2.3");
        assert_eq!(manifest.files().len(), 1);
        assert_eq!(manifest.files()[0].path.as_str(), "placeholder.txt");
        assert_eq!(manifest.files()[0].size, 0);
        assert_eq!(manifest.declared_total_bytes(), 0);
    }

    #[test]
    fn refuses_manifest_sizes_that_overflow_the_total() {
        let digest = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        let text = format!(
            "stet-update-manifest 1\nversion 1.0\nfile {digest} {} a.txt\nfile {digest} 1 b.txt\n",
            u64::MAX
        );
        assert!(matches!(
            PayloadManifest::parse(&text),
            Err(UpdateError::ManifestInvalid { .. })
        ));
    }

    #[test]
    fn renders_what_it_parsed() {
        let manifest = PayloadManifest::parse(&manifest_text()).expect("manifest parses");
        let rendered = manifest.render();
        assert!(rendered.starts_with("stet-update-manifest 1\nversion 1.2.3\n"));
        let reparsed = PayloadManifest::parse(&rendered).expect("rendered manifest parses");
        assert_eq!(manifest, reparsed);
        assert_eq!(manifest.payload_digest(), reparsed.payload_digest());
    }

    #[test]
    fn refuses_missing_header_and_version() {
        assert!(matches!(
            PayloadManifest::parse("version 1.0\n"),
            Err(UpdateError::ManifestInvalid { .. })
        ));
        assert!(matches!(
            PayloadManifest::parse("stet-update-manifest 1\n"),
            Err(UpdateError::ManifestInvalid { .. })
        ));
        assert!(matches!(
            PayloadManifest::parse(""),
            Err(UpdateError::ManifestInvalid { .. })
        ));
    }

    #[test]
    fn refuses_unsafe_and_duplicate_paths() {
        let traversal = "stet-update-manifest 1\nversion 1.0\nfile e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 0 ../evil.exe\n";
        assert!(matches!(
            PayloadManifest::parse(traversal),
            Err(UpdateError::ManifestInvalid { .. })
        ));
        let duplicate = [
            "stet-update-manifest 1",
            "version 1.0",
            "file e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 0 a.txt",
            "file e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 0 a.txt",
        ]
        .join("\n");
        assert!(matches!(
            PayloadManifest::parse(&duplicate),
            Err(UpdateError::ManifestInvalid { .. })
        ));
    }

    #[test]
    fn refuses_malformed_digests_and_sizes() {
        let upper = "stet-update-manifest 1\nversion 1.0\nfile E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855 0 a.txt\n";
        assert!(matches!(
            PayloadManifest::parse(upper),
            Err(UpdateError::ManifestInvalid { .. })
        ));
        let short = "stet-update-manifest 1\nversion 1.0\nfile abc 0 a.txt\n";
        assert!(matches!(
            PayloadManifest::parse(short),
            Err(UpdateError::ManifestInvalid { .. })
        ));
        let bad_size = "stet-update-manifest 1\nversion 1.0\nfile e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 many a.txt\n";
        assert!(matches!(
            PayloadManifest::parse(bad_size),
            Err(UpdateError::ManifestInvalid { .. })
        ));
    }

    #[test]
    fn refuses_a_file_line_before_the_version() {
        let text = "stet-update-manifest 1\nfile e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 0 a.txt\nversion 1.0\n";
        assert!(matches!(
            PayloadManifest::parse(text),
            Err(UpdateError::ManifestInvalid { .. })
        ));
    }
}
