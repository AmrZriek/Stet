//! Bounded ingestion of a local artifact from a byte stream.
//!
//! The sink owns integrity and publication, not transport. The caller supplies
//! a [`Read`] source whose transport layer owns its own read deadline and
//! cancellation strategy, a trusted expected SHA-256 and the exact byte length.
//! This module additionally checks a caller-supplied cancellation predicate
//! before creating anything, between completed reads and immediately before
//! publication. A blocked `Read` cannot be interrupted here: the predicate is
//! only observed once the read returns.
//!
//! Publication is one no-replace rename of the held partial handle into the
//! requested final name (Windows `SetFileInformationByHandle`/`FileRenameInfo`;
//! other targets refuse publication rather than use an overwriting rename).
//! An existing final file is never overwritten, even when its bytes would
//! match. Every failure keeps the partial file, reports its path and never
//! presents it as an accepted artifact. A matching digest is
//! evidence that the bytes equal the caller's trusted expectation; it is not
//! authentication of their origin.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};

/// Bytes read from the source per iteration.
const READ_BUFFER_BYTES: usize = 64 * 1024;

/// How many colliding partial names are tried before giving up.
const PARTIAL_NAME_ATTEMPTS: u32 = 64;

/// A managed directory that accepts verified artifacts.
#[derive(Clone, Debug)]
pub struct ArtifactSink {
    directory: PathBuf,
}

/// A published artifact: exact path, byte count and lowercase hex digest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtifactReceipt {
    /// Final path inside the managed directory.
    pub path: PathBuf,
    /// Exact number of bytes written.
    pub bytes: u64,
    /// Lowercase hex SHA-256 of the published bytes.
    pub sha256: String,
}

/// A typed ingestion failure. `partial` is present whenever a partial file was
/// created; that file is deliberately retained for inspection.
#[derive(Debug)]
pub enum ArtifactError {
    /// The requested final name is absolute, traverses, or is a Windows
    /// reserved/special name.
    InvalidName { name: String, detail: String },
    /// The managed directory is not a supported fully qualified Windows path,
    /// or one of its components is normalized as an alias by Windows.
    InvalidDirectory { path: PathBuf, detail: String },
    /// The expected digest or length is missing or malformed.
    InvalidExpectation { detail: String },
    /// The managed directory does not exist.
    MissingDirectory { path: PathBuf },
    /// The managed directory exists but is not a directory.
    NotADirectory { path: PathBuf },
    /// The managed directory is a symbolic link, junction or other reparse
    /// point; following it could leave the managed root.
    RedirectedDirectory { path: PathBuf, detail: String },
    /// The managed directory could not be inspected.
    InspectFailed { path: PathBuf, source: io::Error },
    /// A no-delete directory handle could not be opened before ingestion.
    RootLockFailed { path: PathBuf, source: io::Error },
    /// The caller cancelled before any mutation.
    Cancelled { partial: Option<PathBuf> },
    /// A unique partial file could not be created. `path` is the last candidate
    /// and was not created.
    CreateFailed { path: PathBuf, source: io::Error },
    /// Reading the source failed. Bytes already received remain in `partial`.
    ReadFailed { partial: PathBuf, source: io::Error },
    /// Writing the retained partial failed.
    WriteFailed { partial: PathBuf, source: io::Error },
    /// Flushing the retained partial failed.
    SyncFailed { partial: PathBuf, source: io::Error },
    /// The source ended early or produced more than the exact expected length.
    LengthMismatch {
        expected: u64,
        actual: u64,
        partial: PathBuf,
        detail: &'static str,
    },
    /// The bytes did not match the trusted expected digest.
    HashMismatch {
        expected: String,
        actual: String,
        partial: PathBuf,
    },
    /// The final name is already occupied. It was not overwritten; the verified
    /// copy remains at `partial`.
    AlreadyExists { path: PathBuf, partial: PathBuf },
    /// The no-replace publication failed. The partial remains intact.
    PublishFailed {
        path: PathBuf,
        partial: PathBuf,
        source: io::Error,
    },
}

impl std::fmt::Display for ArtifactError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ArtifactError::InvalidName { name, detail } => {
                write!(formatter, "unsafe artifact name {name:?}: {detail}")
            }
            ArtifactError::InvalidDirectory { path, detail } => {
                write!(
                    formatter,
                    "unsupported artifact directory {}: {detail}",
                    path.display()
                )
            }
            ArtifactError::InvalidExpectation { detail } => {
                write!(formatter, "invalid artifact expectation: {detail}")
            }
            ArtifactError::MissingDirectory { path } => {
                write!(
                    formatter,
                    "artifact directory {} does not exist",
                    path.display()
                )
            }
            ArtifactError::NotADirectory { path } => {
                write!(
                    formatter,
                    "artifact location {} is not a directory",
                    path.display()
                )
            }
            ArtifactError::RedirectedDirectory { path, detail } => write!(
                formatter,
                "artifact directory {} is redirected ({detail}); refusing to follow it",
                path.display()
            ),
            ArtifactError::InspectFailed { path, source } => {
                write!(
                    formatter,
                    "cannot inspect artifact directory {}: {source}",
                    path.display()
                )
            }
            ArtifactError::RootLockFailed { path, source } => write!(
                formatter,
                "cannot hold artifact directory {} against replacement: {source}",
                path.display()
            ),
            ArtifactError::Cancelled { partial } => match partial {
                Some(partial) => write!(
                    formatter,
                    "artifact ingestion cancelled; partial kept at {}",
                    partial.display()
                ),
                None => write!(formatter, "artifact ingestion cancelled before writing"),
            },
            ArtifactError::CreateFailed { path, source } => write!(
                formatter,
                "cannot create partial artifact {}: {source}",
                path.display()
            ),
            ArtifactError::ReadFailed { partial, source } => write!(
                formatter,
                "artifact source failed; partial kept at {}: {source}",
                partial.display()
            ),
            ArtifactError::WriteFailed { partial, source } => write!(
                formatter,
                "cannot write partial artifact {}: {source}",
                partial.display()
            ),
            ArtifactError::SyncFailed { partial, source } => write!(
                formatter,
                "cannot flush partial artifact {}: {source}",
                partial.display()
            ),
            ArtifactError::LengthMismatch {
                expected,
                actual,
                partial,
                detail,
            } => write!(
                formatter,
                "artifact length mismatch: expected {expected} bytes, received {actual} ({detail}); partial kept at {}",
                partial.display()
            ),
            ArtifactError::HashMismatch {
                expected,
                actual,
                partial,
            } => write!(
                formatter,
                "artifact hash mismatch: expected {expected}, received {actual}; partial kept at {}",
                partial.display()
            ),
            ArtifactError::AlreadyExists { path, partial } => write!(
                formatter,
                "artifact {} already exists and was not overwritten; verified copy kept at {}",
                path.display(),
                partial.display()
            ),
            ArtifactError::PublishFailed {
                path,
                partial,
                source,
            } => write!(
                formatter,
                "cannot publish artifact {}; partial kept at {}: {source}",
                path.display(),
                partial.display()
            ),
        }
    }
}

impl std::error::Error for ArtifactError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ArtifactError::InspectFailed { source, .. }
            | ArtifactError::RootLockFailed { source, .. }
            | ArtifactError::CreateFailed { source, .. }
            | ArtifactError::ReadFailed { source, .. }
            | ArtifactError::WriteFailed { source, .. }
            | ArtifactError::SyncFailed { source, .. }
            | ArtifactError::PublishFailed { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl ArtifactSink {
    /// Create a sink for an existing managed directory. Nothing is created or
    /// inspected until [`ArtifactSink::receive`].
    pub fn new(directory: impl Into<PathBuf>) -> ArtifactSink {
        ArtifactSink {
            directory: directory.into(),
        }
    }

    /// The managed directory.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Receive `source` into `file_name`, accepting it only when its exact byte
    /// length and lowercase/uppercase hex SHA-256 match the trusted values.
    ///
    /// `cancelled` is consulted before any mutation, between completed reads and
    /// before publication. It cannot interrupt a blocked read.
    pub fn receive(
        &self,
        file_name: &str,
        expected_sha256: &str,
        expected_bytes: u64,
        source: &mut dyn Read,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<ArtifactReceipt, ArtifactError> {
        validate_file_name(file_name)?;
        let expected_sha256 = normalize_expected_hash(expected_sha256)?;
        if expected_bytes == 0 {
            return Err(ArtifactError::InvalidExpectation {
                detail: "expected byte length must be greater than zero".to_owned(),
            });
        }
        if expected_bytes == u64::MAX {
            return Err(ArtifactError::InvalidExpectation {
                detail: "expected byte length is not representable as a file size".to_owned(),
            });
        }
        if cancelled() {
            return Err(ArtifactError::Cancelled { partial: None });
        }
        // Admit the managed leaf with one root-only handle. The final-path check
        // rejects intermediate junction redirection; no global ancestor locks
        // are taken for an already-existing directory. Once the partial file is
        // open, its held handle pins the nonempty tree for the rest of the
        // transfer, so the root guard can be released.
        let root_guard = admit_directory(&self.directory)?;
        if cancelled() {
            return Err(ArtifactError::Cancelled { partial: None });
        }

        let final_path = self.directory.join(file_name);
        let (partial_path, mut partial) = create_partial(&self.directory, file_name)?;
        drop(root_guard);
        let mut hasher = Sha256::new();
        let mut buffer = vec![0_u8; READ_BUFFER_BYTES];
        let mut received = 0_u64;
        let cap = expected_bytes + 1;

        loop {
            if cancelled() {
                return Err(ArtifactError::Cancelled {
                    partial: Some(partial_path),
                });
            }
            let remaining = cap - received;
            let requested = usize::try_from(remaining.min(READ_BUFFER_BYTES as u64))
                .expect("bounded read request fits usize");
            let read = source.read(&mut buffer[..requested]).map_err(|source| {
                ArtifactError::ReadFailed {
                    partial: partial_path.clone(),
                    source,
                }
            })?;
            if read == 0 {
                break;
            }
            if read > requested {
                return Err(ArtifactError::ReadFailed {
                    partial: partial_path,
                    source: io::Error::other("source returned more bytes than requested"),
                });
            }
            received =
                received
                    .checked_add(read as u64)
                    .ok_or_else(|| ArtifactError::ReadFailed {
                        partial: partial_path.clone(),
                        source: io::Error::other("artifact length overflowed u64"),
                    })?;
            hasher.update(&buffer[..read]);
            partial
                .write_all(&buffer[..read])
                .map_err(|source| ArtifactError::WriteFailed {
                    partial: partial_path.clone(),
                    source,
                })?;
            if received > expected_bytes {
                return Err(ArtifactError::LengthMismatch {
                    expected: expected_bytes,
                    actual: received,
                    partial: partial_path,
                    detail: "source produced more bytes than expected",
                });
            }
        }

        if received != expected_bytes {
            return Err(ArtifactError::LengthMismatch {
                expected: expected_bytes,
                actual: received,
                partial: partial_path,
                detail: "source ended before the expected length",
            });
        }
        let actual_sha256 = format!("{:x}", hasher.finalize());
        if actual_sha256 != expected_sha256 {
            return Err(ArtifactError::HashMismatch {
                expected: expected_sha256,
                actual: actual_sha256,
                partial: partial_path,
            });
        }
        partial
            .sync_all()
            .map_err(|source| ArtifactError::SyncFailed {
                partial: partial_path.clone(),
                source,
            })?;

        if cancelled() {
            return Err(ArtifactError::Cancelled {
                partial: Some(partial_path),
            });
        }

        // The partial handle stays open and is renamed by handle. No pathname
        // lookup or drop-then-reopen can substitute different bytes.
        match publish_open_file(&partial, &final_path) {
            Ok(()) => Ok(ArtifactReceipt {
                path: final_path,
                bytes: received,
                sha256: actual_sha256,
            }),
            Err(PublishFailure::Exists) => Err(ArtifactError::AlreadyExists {
                path: final_path,
                partial: partial_path,
            }),
            Err(PublishFailure::Io(source)) => Err(ArtifactError::PublishFailed {
                path: final_path,
                partial: partial_path,
                source,
            }),
        }
    }
}

/// Reuse the store's component checks, then require a single file name.
fn validate_file_name(name: &str) -> Result<(), ArtifactError> {
    match crate::document::validate_relative_name(name) {
        Ok(()) => {}
        Err(crate::error::StoreError::InvalidPath { detail, .. }) => {
            return Err(ArtifactError::InvalidName {
                name: name.to_owned(),
                detail,
            });
        }
        Err(other) => {
            return Err(ArtifactError::InvalidName {
                name: name.to_owned(),
                detail: other.to_string(),
            });
        }
    }
    if Path::new(name).components().count() != 1 || name.contains(['/', '\\']) {
        return Err(ArtifactError::InvalidName {
            name: name.to_owned(),
            detail: "artifact name must be one file name, not a path".to_owned(),
        });
    }
    Ok(())
}

fn normalize_expected_hash(value: &str) -> Result<String, ArtifactError> {
    if value.is_empty() {
        return Err(ArtifactError::InvalidExpectation {
            detail: "expected SHA-256 must not be empty".to_owned(),
        });
    }
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(ArtifactError::InvalidExpectation {
            detail: "expected SHA-256 must be 64 hexadecimal characters".to_owned(),
        });
    }
    Ok(value.to_ascii_lowercase())
}

/// Reject anything that is not a fully qualified drive or verbatim-drive path,
/// and any ancestor component Windows would normalize as an alias.
pub(crate) fn validate_managed_directory(directory: &Path) -> Result<(), ArtifactError> {
    let invalid = |detail: &str| ArtifactError::InvalidDirectory {
        path: directory.to_path_buf(),
        detail: detail.to_owned(),
    };
    if !directory.is_absolute() {
        return Err(invalid(
            "managed directory must be fully qualified (drive letter or verbatim drive path)",
        ));
    }
    // `Path::components` normalizes interior `.` on ordinary Windows paths.
    // Inspect the spelling too so aliases are refused before any handle opens.
    if directory.as_os_str().to_str().is_some_and(|text| {
        text.split(['\\', '/'])
            .any(|part| matches!(part, "." | ".."))
    }) {
        return Err(invalid(
            "managed directory must not contain '.' or '..' components",
        ));
    }
    let mut components = directory.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return Err(invalid("managed directory must start with a drive prefix"));
    };
    match prefix.kind() {
        Prefix::Disk(_) | Prefix::VerbatimDisk(_) => {}
        Prefix::UNC(..) | Prefix::VerbatimUNC(..) | Prefix::DeviceNS(..) | Prefix::Verbatim(..) => {
            return Err(invalid(
                "only drive-letter and verbatim drive paths are supported",
            ));
        }
    }
    let Some(Component::RootDir) = components.next() else {
        return Err(invalid("managed directory must include a volume root"));
    };
    for component in components {
        match component {
            Component::Normal(name) => validate_directory_component(directory, name)?,
            Component::CurDir | Component::ParentDir => {
                return Err(invalid(
                    "managed directory must not contain '.' or '..' components",
                ));
            }
            Component::Prefix(_) | Component::RootDir => {
                return Err(invalid(
                    "managed directory contains an unexpected path component",
                ));
            }
        }
    }
    Ok(())
}

fn validate_directory_component(
    directory: &Path,
    name: &std::ffi::OsStr,
) -> Result<(), ArtifactError> {
    let invalid = |detail: &str| ArtifactError::InvalidDirectory {
        path: directory.to_path_buf(),
        detail: detail.to_owned(),
    };
    let text = name.to_str().ok_or_else(|| {
        invalid("path component is not valid Unicode and cannot be checked safely")
    })?;
    crate::document::validate_windows_component(text).map_err(invalid)
}

pub(crate) fn is_reparse_point(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

static PARTIAL_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A partial handle that can write, can be renamed by handle (DELETE), and is
/// opened with sharing that refuses every other writer, renamer or deleter.
fn partial_options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const GENERIC_WRITE: u32 = 0x4000_0000;
        const DELETE: u32 = 0x0001_0000;
        const FILE_SHARE_READ: u32 = 0x0000_0001;
        options
            .access_mode(GENERIC_WRITE | DELETE)
            .share_mode(FILE_SHARE_READ);
    }
    options
}

fn create_partial(directory: &Path, file_name: &str) -> Result<(PathBuf, File), ArtifactError> {
    let mut last_error = None;
    for _ in 0..PARTIAL_NAME_ATTEMPTS {
        let counter = PARTIAL_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = directory.join(format!(
            "{file_name}.stet-partial-{}-{counter}",
            std::process::id()
        ));
        match partial_options().open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                last_error = Some((path, error));
            }
            Err(source) => return Err(ArtifactError::CreateFailed { path, source }),
        }
    }
    let (path, source) = last_error.expect("at least one partial creation attempt ran");
    Err(ArtifactError::CreateFailed { path, source })
}

/// Outcome of the no-replace publication.
pub(crate) enum PublishFailure {
    /// The destination name already exists. Nothing was overwritten.
    Exists,
    /// Any other operating-system failure.
    Io(io::Error),
}

#[cfg(windows)]
fn publish_open_file(file: &File, target: &Path) -> Result<(), PublishFailure> {
    rename_open_file(file, target, false)
}

/// Rename a held file identity. The source must have DELETE access. Used by
/// the artifact sink (no replace) and the document store (replace entry).
#[cfg(windows)]
pub(crate) fn rename_open_file(
    file: &File,
    target: &Path,
    replace_existing: bool,
) -> Result<(), PublishFailure> {
    use std::mem::{align_of, offset_of, size_of};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_RENAME_INFO, FILE_RENAME_INFO_0, FileRenameInfo, SetFileInformationByHandle,
    };

    if !target.is_absolute() {
        return Err(PublishFailure::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "artifact target is not a fully qualified path",
        )));
    }
    let mut name: Vec<u16> = target.as_os_str().encode_wide().collect();
    if name.contains(&0) {
        return Err(PublishFailure::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "artifact target contains an embedded NUL",
        )));
    }
    let name_bytes = name.len().checked_mul(2).ok_or_else(|| {
        PublishFailure::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "artifact target is too long",
        ))
    })?;
    // FileNameLength is the UTF-16 byte count, excluding the trailing NUL.
    let name_length = u32::try_from(name_bytes).map_err(|_| {
        PublishFailure::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "artifact target exceeds u32 byte length",
        ))
    })?;
    name.push(0);

    let header = offset_of!(FILE_RENAME_INFO, FileName);
    let required = header
        .checked_add(name_bytes)
        .and_then(|length| length.checked_add(2))
        .ok_or_else(|| {
            PublishFailure::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "artifact rename buffer length overflowed",
            ))
        })?;
    let total = required.max(size_of::<FILE_RENAME_INFO>());
    let buffer_size = u32::try_from(total).map_err(|_| {
        PublishFailure::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "artifact rename buffer exceeds u32 length",
        ))
    })?;
    let words = total.div_ceil(size_of::<usize>());
    let mut storage = vec![0usize; words];
    if align_of::<FILE_RENAME_INFO>() > align_of::<usize>() {
        return Err(PublishFailure::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "FILE_RENAME_INFO alignment exceeds the rename buffer alignment",
        )));
    }
    let base = storage.as_mut_ptr().cast::<u8>();

    // SAFETY: `words` rounds `total` up to a usize multiple, so the allocation
    // is at least `total` bytes. `base` is usize-aligned and FILE_RENAME_INFO's
    // alignment does not exceed usize, so the header pointer is aligned and
    // fully initialized. `header + name_bytes + 2` fits inside `total`; the
    // copy writes the UTF-16 target plus its trailing NUL at that offset.
    unsafe {
        std::ptr::write(
            base.cast::<FILE_RENAME_INFO>(),
            FILE_RENAME_INFO {
                Anonymous: FILE_RENAME_INFO_0 {
                    ReplaceIfExists: replace_existing,
                },
                RootDirectory: std::ptr::null_mut(),
                FileNameLength: name_length,
                FileName: [0],
            },
        );
        std::ptr::copy_nonoverlapping(name.as_ptr(), base.add(header).cast::<u16>(), name.len());
    }

    // SAFETY: `file` is the live partial handle, opened with DELETE access. The
    // buffer is aligned, initialized and `buffer_size` bytes long; the API
    // reads it only for the duration of the call and retains no pointer.
    let renamed = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileRenameInfo,
            base.cast(),
            buffer_size,
        )
    };
    if renamed == 0 {
        let source = io::Error::last_os_error();
        // ERROR_FILE_EXISTS (80) and ERROR_ALREADY_EXISTS (183). ReplaceIfExists
        // is false, so an occupied final name is never replaced.
        if !replace_existing && matches!(source.raw_os_error(), Some(80 | 183)) {
            return Err(PublishFailure::Exists);
        }
        return Err(PublishFailure::Io(source));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn publish_open_file(file: &File, target: &Path) -> Result<(), PublishFailure> {
    rename_open_file_exclusive(file, target)
}

/// macOS no-replace rename driven by the already-open file descriptor. The
/// descriptor's current path is read with `F_GETPATH`, then `renamex_np` with
/// `RENAME_EXCL` refuses covering an existing destination.
#[cfg(target_os = "macos")]
pub(crate) fn rename_open_file_exclusive(file: &File, target: &Path) -> Result<(), PublishFailure> {
    use std::ffi::{CStr, CString};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::io::AsRawFd;
    if target.as_os_str().as_bytes().contains(&0) {
        return Err(PublishFailure::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "destination path contains a NUL byte",
        )));
    }
    let mut buffer = [0_i8; 1024];
    let result = unsafe {
        libc::fcntl(
            file.as_raw_fd(),
            libc::F_GETPATH,
            buffer.as_mut_ptr() as *mut libc::c_void,
        )
    };
    if result != 0 {
        return Err(PublishFailure::Io(io::Error::last_os_error()));
    }
    let source = unsafe { CStr::from_ptr(buffer.as_ptr()) };
    let target_c = CString::new(target.as_os_str().as_bytes())
        .map_err(|error| PublishFailure::Io(io::Error::new(io::ErrorKind::InvalidInput, error)))?;
    let renamed =
        unsafe { libc::renamex_np(source.as_ptr(), target_c.as_ptr(), libc::RENAME_EXCL) };
    if renamed == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if matches!(
        error.raw_os_error(),
        Some(libc::EEXIST) | Some(libc::ENOTEMPTY)
    ) {
        Err(PublishFailure::Exists)
    } else {
        Err(PublishFailure::Io(error))
    }
}

#[cfg(all(not(windows), not(target_os = "macos")))]
fn publish_open_file(_file: &File, _target: &Path) -> Result<(), PublishFailure> {
    // A portable rename overwrites on Unix, which this contract forbids. Refuse
    // rather than emulate a weaker no-replace sequence.
    Err(PublishFailure::Io(io::Error::new(
        io::ErrorKind::Unsupported,
        "no-replace artifact publication requires Windows or macOS",
    )))
}

/// A root-only admission handle held until the caller has pinned a child file.
#[cfg(windows)]
pub(crate) struct DirectoryGuard {
    _file: File,
}

#[cfg(not(windows))]
pub(crate) struct DirectoryGuard;

/// Admit an existing managed directory with one share-READ/no-DELETE handle.
///
/// The handle's own metadata must be an ordinary directory, and its normalized
/// DOS final path must equal the fully qualified lexical path. That rejects a
/// leaf reparse point and any intermediate junction that physically resolves
/// elsewhere. No ancestor handles are opened for an existing directory.
#[cfg(windows)]
pub(crate) fn admit_directory(directory: &Path) -> Result<DirectoryGuard, ArtifactError> {
    use std::os::windows::fs::OpenOptionsExt;

    validate_managed_directory(directory)?;
    const FILE_LIST_DIRECTORY: u32 = 0x0000_0001;
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

    let file = OpenOptions::new()
        .read(true)
        .access_mode(FILE_LIST_DIRECTORY)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(directory)
        .map_err(|source| {
            if source.kind() == io::ErrorKind::NotFound {
                ArtifactError::MissingDirectory {
                    path: directory.to_path_buf(),
                }
            } else {
                ArtifactError::RootLockFailed {
                    path: directory.to_path_buf(),
                    source,
                }
            }
        })?;
    let metadata = file
        .metadata()
        .map_err(|source| ArtifactError::InspectFailed {
            path: directory.to_path_buf(),
            source,
        })?;
    if is_reparse_point(&metadata) {
        return Err(ArtifactError::RedirectedDirectory {
            path: directory.to_path_buf(),
            detail: "symbolic link, junction or other reparse point".to_owned(),
        });
    }
    if !metadata.is_dir() {
        return Err(ArtifactError::NotADirectory {
            path: directory.to_path_buf(),
        });
    }
    let final_path = handle_final_path(&file, directory)?;
    let lexical_path = lexical_dos_path(directory);
    if !ordinal_ignore_case_eq(&final_path, &lexical_path) {
        return Err(ArtifactError::RedirectedDirectory {
            path: directory.to_path_buf(),
            detail: "handle resolves to a different physical path".to_owned(),
        });
    }
    Ok(DirectoryGuard { _file: file })
}

#[cfg(windows)]
pub(crate) fn handle_final_path(file: &File, path: &Path) -> Result<Vec<u16>, ArtifactError> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;

    const FILE_NAME_NORMALIZED: u32 = 0;
    const VOLUME_NAME_DOS: u32 = 0;
    const MAX_FINAL_PATH_UNITS: u32 = 32_768;
    let handle = file.as_raw_handle();
    let mut capacity = 0usize;
    for _ in 0..4 {
        let required = unsafe {
            GetFinalPathNameByHandleW(
                handle,
                std::ptr::null_mut(),
                0,
                FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
            )
        };
        if required == 0 {
            let source = io::Error::last_os_error();
            return Err(ArtifactError::InspectFailed {
                path: path.to_path_buf(),
                source,
            });
        }
        if required > MAX_FINAL_PATH_UNITS {
            return Err(ArtifactError::InspectFailed {
                path: path.to_path_buf(),
                source: io::Error::new(
                    io::ErrorKind::InvalidData,
                    "final path exceeds the supported Windows path bound",
                ),
            });
        }
        capacity = capacity.max(required as usize + 1);
        let mut buffer = vec![0u16; capacity];
        let written = unsafe {
            GetFinalPathNameByHandleW(
                handle,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
            )
        };
        if written == 0 {
            let source = io::Error::last_os_error();
            return Err(ArtifactError::InspectFailed {
                path: path.to_path_buf(),
                source,
            });
        }
        if written > MAX_FINAL_PATH_UNITS {
            return Err(ArtifactError::InspectFailed {
                path: path.to_path_buf(),
                source: io::Error::new(
                    io::ErrorKind::InvalidData,
                    "final path exceeds the supported Windows path bound",
                ),
            });
        }
        if written as usize >= buffer.len() {
            capacity = written as usize + 1;
            continue;
        }
        buffer.truncate(written as usize);
        while buffer.last() == Some(&0) {
            buffer.pop();
        }
        strip_verbatim_prefix(&mut buffer);
        normalize_separators(&mut buffer);
        while buffer.len() > 3 && buffer.last() == Some(&('\\' as u16)) {
            buffer.pop();
        }
        return Ok(buffer);
    }
    Err(ArtifactError::InspectFailed {
        path: path.to_path_buf(),
        source: io::Error::new(
            io::ErrorKind::InvalidData,
            "final path did not stabilize within the buffer bound",
        ),
    })
}

#[cfg(windows)]
pub(crate) fn lexical_dos_path(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;

    let normalized: PathBuf = path.components().collect();
    let mut buffer: Vec<u16> = normalized.as_os_str().encode_wide().collect();
    strip_verbatim_prefix(&mut buffer);
    normalize_separators(&mut buffer);
    while buffer.len() > 3 && buffer.last() == Some(&('\\' as u16)) {
        buffer.pop();
    }
    buffer
}

#[cfg(windows)]
fn strip_verbatim_prefix(buffer: &mut Vec<u16>) {
    if buffer.starts_with(&[b'\\' as u16, b'\\' as u16, b'?' as u16, b'\\' as u16]) {
        buffer.drain(0..4);
    }
}

#[cfg(windows)]
fn normalize_separators(buffer: &mut [u16]) {
    for unit in buffer {
        if *unit == b'/' as u16 {
            *unit = b'\\' as u16;
        }
    }
}

#[cfg(windows)]
pub(crate) fn ordinal_ignore_case_eq(left: &[u16], right: &[u16]) -> bool {
    use windows_sys::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};

    if left.len() > i32::MAX as usize || right.len() > i32::MAX as usize {
        return false;
    }
    unsafe {
        CompareStringOrdinal(
            left.as_ptr(),
            left.len() as i32,
            right.as_ptr(),
            right.len() as i32,
            1,
        ) == CSTR_EQUAL
    }
}

#[cfg(not(windows))]
pub(crate) fn admit_directory(directory: &Path) -> Result<DirectoryGuard, ArtifactError> {
    let invalid = |detail: &str| ArtifactError::InvalidDirectory {
        path: directory.to_path_buf(),
        detail: detail.to_owned(),
    };
    if !directory.is_absolute() {
        return Err(invalid("managed directory must be fully qualified"));
    }
    if directory.as_os_str().to_str().is_some_and(|text| {
        text.split(['\\', '/'])
            .any(|part| matches!(part, "." | ".."))
    }) {
        return Err(invalid(
            "managed directory must not contain '.' or '..' components",
        ));
    }
    let metadata = match fs::symlink_metadata(directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(ArtifactError::MissingDirectory {
                path: directory.to_path_buf(),
            });
        }
        Err(source) => {
            return Err(ArtifactError::InspectFailed {
                path: directory.to_path_buf(),
                source,
            });
        }
    };
    if is_reparse_point(&metadata) {
        return Err(ArtifactError::RedirectedDirectory {
            path: directory.to_path_buf(),
            detail: "symbolic link or other redirect".to_owned(),
        });
    }
    if !metadata.is_dir() {
        return Err(ArtifactError::NotADirectory {
            path: directory.to_path_buf(),
        });
    }
    Ok(DirectoryGuard)
}
