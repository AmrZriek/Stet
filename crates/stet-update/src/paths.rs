//! Entry and manifest paths that are provably safe to write under an install root.
//!
//! An archive entry name is hostile input. [`SafePath`] accepts only a relative,
//! forward-slash path whose components cannot escape the destination folder on
//! Windows: no parent traversal, no absolute or drive-relative path, no drive
//! letter or alternate data stream, no backslash separator, no reserved device
//! name, no trailing dot or space, and no control characters.

use std::fmt;
use std::path::{Path, PathBuf};

const MAX_COMPONENT_LEN: usize = 255;
const MAX_TOTAL_LEN: usize = 1_024;
const MAX_COMPONENTS: usize = 64;
const RESERVED_NAMES: [&str; 25] = [
    "con", "prn", "aux", "nul", "conin$", "conout$", "clock$", "com1", "com2", "com3", "com4",
    "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7",
    "lpt8", "lpt9",
];

/// Why a path was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafePathError {
    /// The path is empty or only slashes.
    Empty,
    /// The path starts with a separator, a drive letter or a UNC prefix.
    Absolute,
    /// A component is `..` and would leave the destination folder.
    Traversal,
    /// A component is empty or `.`.
    EmptyComponent,
    /// A component contains `:` (a drive letter or alternate data stream).
    DriveOrStream,
    /// A component contains a character Windows does not allow in a file name.
    ForbiddenCharacter,
    /// A component is a Windows reserved device name.
    ReservedDeviceName,
    /// A component ends with a dot or a space, which Windows silently rewrites.
    TrailingDotOrSpace,
    /// A component is longer than 255 bytes.
    ComponentTooLong,
    /// The path has more than 64 components or is longer than 1024 bytes.
    PathTooLong,
}

impl SafePathError {
    /// The rule that was enforced, for a typed refusal message.
    pub fn rule(self) -> &'static str {
        match self {
            Self::Empty => "entry path is empty",
            Self::Absolute => "entry path is absolute",
            Self::Traversal => "entry path contains a parent traversal",
            Self::EmptyComponent => "entry path has an empty or dot component",
            Self::DriveOrStream => "entry path contains a drive letter or alternate data stream",
            Self::ForbiddenCharacter => "entry path contains a character Windows forbids in names",
            Self::ReservedDeviceName => "entry path names a reserved Windows device",
            Self::TrailingDotOrSpace => "entry path component ends with a dot or space",
            Self::ComponentTooLong => "entry path component is longer than 255 bytes",
            Self::PathTooLong => "entry path is longer or deeper than this release accepts",
        }
    }
}

impl fmt::Display for SafePathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.rule())
    }
}

impl std::error::Error for SafePathError {}

/// A relative path that is safe to join to an install root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafePath {
    text: String,
    components: Vec<String>,
    is_directory: bool,
}

impl SafePath {
    /// Validate an archive entry or manifest path.
    ///
    /// A single trailing slash marks a directory entry; it is accepted and
    /// [`Self::is_directory`] reports it.
    pub fn parse(raw: &str) -> Result<Self, SafePathError> {
        if raw.is_empty() {
            return Err(SafePathError::Empty);
        }
        let (body, is_directory) = match raw.strip_suffix('/') {
            Some(body) => (body, true),
            None => (raw, false),
        };
        if body.is_empty() {
            return Err(SafePathError::Empty);
        }
        if body.starts_with('/') || body.starts_with('\\') {
            return Err(SafePathError::Absolute);
        }
        // A drive-qualified path ("C:...") is absolute or drive-relative; both escape.
        if body.len() >= 2 && body.as_bytes()[1] == b':' {
            return Err(SafePathError::Absolute);
        }
        if body.len() > MAX_TOTAL_LEN {
            return Err(SafePathError::PathTooLong);
        }
        let mut components = Vec::new();
        for component in body.split('/') {
            validate_component(component)?;
            components.push(component.to_string());
        }
        if components.len() > MAX_COMPONENTS {
            return Err(SafePathError::PathTooLong);
        }
        Ok(Self {
            text: body.to_string(),
            components,
            is_directory,
        })
    }

    /// The validated path with forward slashes and no trailing slash.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// True when the archive entry marks this path as a directory.
    pub fn is_directory(&self) -> bool {
        self.is_directory
    }

    /// One-component-at-a-time view, used to create parents safely.
    pub fn components(&self) -> &[String] {
        &self.components
    }

    /// Join this path to a destination root.
    pub fn join_to(&self, root: &Path) -> PathBuf {
        let mut path = root.to_path_buf();
        for component in &self.components {
            path.push(component);
        }
        path
    }
}

impl fmt::Display for SafePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

fn validate_component(component: &str) -> Result<(), SafePathError> {
    if component.is_empty() || component == "." {
        return Err(SafePathError::EmptyComponent);
    }
    if component == ".." {
        return Err(SafePathError::Traversal);
    }
    if component.len() > MAX_COMPONENT_LEN {
        return Err(SafePathError::ComponentTooLong);
    }
    if component.contains(':') {
        return Err(SafePathError::DriveOrStream);
    }
    if component.ends_with('.') || component.ends_with(' ') {
        return Err(SafePathError::TrailingDotOrSpace);
    }
    for byte in component.bytes() {
        let forbidden = matches!(
            byte,
            b'<' | b'>' | b'"' | b'|' | b'?' | b'*' | b'\\' | 0x00..=0x1f | 0x7f
        );
        if forbidden {
            return Err(SafePathError::ForbiddenCharacter);
        }
    }
    let stem = match component.split_once('.') {
        Some((stem, _)) => stem,
        None => component,
    };
    let lowered = stem.trim_end_matches(' ').to_ascii_lowercase();
    if RESERVED_NAMES.contains(&lowered.as_str()) {
        return Err(SafePathError::ReservedDeviceName);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_ordinary_relative_paths() {
        for text in [
            "app.exe",
            "versions/1.2.3/stet-v2-desktop.exe",
            "assets/model.gguf",
            "a b/c d/e.txt",
            "nested/deep/dir/file.json",
        ] {
            let path = SafePath::parse(text).expect("path is safe");
            assert_eq!(path.as_str(), text);
            assert!(!path.is_directory());
        }
    }

    #[test]
    fn refuses_parent_traversal() {
        for text in [
            "../evil.exe",
            "a/../../evil.exe",
            "a/..",
            "..\\evil",
            "../../../../windows/system32/cmd.exe",
        ] {
            assert!(
                matches!(
                    SafePath::parse(text),
                    Err(SafePathError::Traversal | SafePathError::ForbiddenCharacter)
                ),
                "{text:?} must be refused"
            );
        }
    }

    #[test]
    fn refuses_absolute_and_drive_qualified_paths() {
        for text in [
            "/etc/passwd",
            r"\\server\share\x",
            "C:/Windows/x.exe",
            "c:relative",
        ] {
            assert!(
                matches!(
                    SafePath::parse(text),
                    Err(SafePathError::Absolute | SafePathError::DriveOrStream)
                ),
                "{text:?} must be refused"
            );
        }
    }

    #[test]
    fn refuses_alternate_data_streams_and_forbidden_characters() {
        for text in [
            "file.txt:stream",
            "a:b",
            "bad|name",
            "bad*name",
            "bad?name",
            "tab\there",
        ] {
            // "a:b" is drive-relative by shape, so the absolute rule catches it first;
            // both refusals keep the path out of the destination folder.
            assert!(
                matches!(
                    SafePath::parse(text),
                    Err(SafePathError::Absolute
                        | SafePathError::DriveOrStream
                        | SafePathError::ForbiddenCharacter)
                ),
                "{text:?} must be refused"
            );
        }
    }

    #[test]
    fn refuses_reserved_device_names() {
        for text in ["CON", "con.txt", "nul", "aux.json", "COM1", "lpt9.log"] {
            assert_eq!(
                SafePath::parse(text),
                Err(SafePathError::ReservedDeviceName),
                "{text:?} must be refused"
            );
        }
        // A reserved prefix inside a longer name is ordinary.
        assert!(SafePath::parse("console.txt").is_ok());
    }

    #[test]
    fn refuses_trailing_dots_and_spaces() {
        for text in ["dir./file", "dir /file", "file. ", "a/b."] {
            assert_eq!(
                SafePath::parse(text),
                Err(SafePathError::TrailingDotOrSpace),
                "{text:?} must be refused"
            );
        }
    }

    #[test]
    fn refuses_empty_components_and_empty_paths() {
        assert_eq!(SafePath::parse(""), Err(SafePathError::Empty));
        assert_eq!(SafePath::parse("/"), Err(SafePathError::Empty));
        assert_eq!(SafePath::parse("a//b"), Err(SafePathError::EmptyComponent));
        assert_eq!(SafePath::parse("a/./b"), Err(SafePathError::EmptyComponent));
    }

    #[test]
    fn refuses_overlong_paths() {
        let long_component = "a".repeat(256);
        assert_eq!(
            SafePath::parse(&long_component),
            Err(SafePathError::ComponentTooLong)
        );
        let deep = std::iter::repeat_n("d", 65).collect::<Vec<_>>().join("/");
        assert_eq!(SafePath::parse(&deep), Err(SafePathError::PathTooLong));
    }

    #[test]
    fn a_trailing_slash_marks_a_directory_entry() {
        let directory = SafePath::parse("assets/").expect("directory entry");
        assert!(directory.is_directory());
        assert_eq!(directory.as_str(), "assets");
        assert_eq!(directory.components(), ["assets".to_string()]);
    }

    #[test]
    fn joins_only_inside_the_root() {
        let root = Path::new("C:/installed/StetV2");
        let path = SafePath::parse("versions/1.0.0/app.exe").expect("safe");
        assert_eq!(
            path.join_to(root),
            Path::new("C:/installed/StetV2/versions/1.0.0/app.exe")
        );
    }
}
