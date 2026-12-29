//! Checked directory publication for installed-version folders.
//!
//! A source staging directory and its destination parent are admitted with
//! no-follow handles whose normalized final paths equal their lexical paths.
//! Publication is one `NtSetInformationFile(FileRenameInformation)` call with a
//! held destination `RootDirectory` and a validated single leaf, no replace.
//! The source handle is retained after the move so the published directory's
//! name and identity stay pinned until the caller publishes the pointer.
//!
//! This is a capability, not a general write API: callers receive a mutable
//! directory handle with `DELETE` access only for the source, and can only
//! inspect the path. There is no open/write method here.

use std::fmt;
#[cfg(any(windows, target_os = "macos"))]
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// A checked directory handle retained for publication or held verification.
pub struct HeldDirectory {
    #[cfg(any(windows, target_os = "macos"))]
    file: File,
    path: PathBuf,
}

impl fmt::Debug for HeldDirectory {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HeldDirectory")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl HeldDirectory {
    /// The lexical path this capability was admitted at.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The held directory's volume serial and 128-bit file identity.
    ///
    /// Read through the same no-follow handle that admission checked. No raw
    /// handle escapes; failures preserve the actual operating-system error.
    pub fn file_identity(&self) -> Result<(u64, [u8; 16]), PublicationError> {
        #[cfg(windows)]
        {
            windows_impl::file_identity(&self.file, &self.path)
        }
        #[cfg(target_os = "macos")]
        {
            macos_impl::file_identity(&self.file, &self.path)
        }
        #[cfg(all(not(windows), not(target_os = "macos")))]
        {
            Err(PublicationError::Unsupported {
                path: self.path.clone(),
            })
        }
    }
}

/// Why a checked directory could not be admitted or published.
#[derive(Debug)]
pub enum PublicationError {
    /// The directory does not exist.
    MissingDirectory { path: PathBuf },
    /// The path exists but is not a directory.
    NotADirectory { path: PathBuf },
    /// A link, junction or reparse point would redirect the operation.
    Redirected { path: PathBuf, detail: String },
    /// The leaf is not one safe Windows component.
    InvalidName { name: String, detail: String },
    /// The destination name already exists; nothing was replaced.
    DestinationExists { path: PathBuf, dos: u32 },
    /// The destination became a reparse point that cannot be resolved.
    ReparsePointUnresolved {
        path: PathBuf,
        ntstatus: i32,
        dos: u32,
    },
    /// Another handle's sharing denied the operation.
    SharingViolation {
        path: PathBuf,
        ntstatus: i32,
        dos: u32,
    },
    /// Access was denied.
    AccessDenied {
        path: PathBuf,
        ntstatus: i32,
        dos: u32,
    },
    /// A name or parameter was refused by the kernel.
    InvalidRequest {
        path: PathBuf,
        ntstatus: i32,
        dos: u32,
    },
    /// Any other native refusal, with the actual status preserved.
    Refused {
        path: PathBuf,
        ntstatus: i32,
        dos: u32,
    },
    /// The directory publication primitive is Windows-only.
    Unsupported { path: PathBuf },
    /// Opening or inspecting the directory failed.
    Io { path: PathBuf, source: io::Error },
}

impl fmt::Display for PublicationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingDirectory { path } => {
                write!(formatter, "directory {} does not exist", path.display())
            }
            Self::NotADirectory { path } => {
                write!(formatter, "{} is not an ordinary directory", path.display())
            }
            Self::Redirected { path, detail } => {
                write!(
                    formatter,
                    "directory {} is redirected: {detail}",
                    path.display()
                )
            }
            Self::InvalidName { name, detail } => {
                write!(formatter, "unsafe directory leaf {name:?}: {detail}")
            }
            Self::DestinationExists { path, dos } => write!(
                formatter,
                "destination {} already exists (Win32 {dos}); nothing was replaced",
                path.display()
            ),
            Self::ReparsePointUnresolved {
                path,
                ntstatus,
                dos,
            } => write!(
                formatter,
                "destination {} became a reparse point the rename cannot resolve (NTSTATUS 0x{:08X}, Win32 {dos})",
                path.display(),
                *ntstatus as u32
            ),
            Self::SharingViolation {
                path,
                ntstatus,
                dos,
            } => write!(
                formatter,
                "the directory {} is in use (NTSTATUS 0x{:08X}, Win32 {dos})",
                path.display(),
                *ntstatus as u32
            ),
            Self::AccessDenied {
                path,
                ntstatus,
                dos,
            } => write!(
                formatter,
                "access to directory {} was denied (NTSTATUS 0x{:08X}, Win32 {dos})",
                path.display(),
                *ntstatus as u32
            ),
            Self::InvalidRequest {
                path,
                ntstatus,
                dos,
            } => write!(
                formatter,
                "the directory request for {} was invalid (NTSTATUS 0x{:08X}, Win32 {dos})",
                path.display(),
                *ntstatus as u32
            ),
            Self::Refused {
                path,
                ntstatus,
                dos,
            } => write!(
                formatter,
                "the directory operation on {} was refused (NTSTATUS 0x{:08X}, Win32 {dos})",
                path.display(),
                *ntstatus as u32
            ),
            Self::Unsupported { path } => write!(
                formatter,
                "held-directory publication is not supported on this platform ({})",
                path.display()
            ),
            Self::Io { path, source } => {
                write!(formatter, "directory {} failed: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for PublicationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl HeldDirectory {
    /// Publish this source directory into an admitted destination parent.
    ///
    /// The source handle is consumed into the returned capability, which keeps
    /// the new name pinned. `ReplaceIfExists=false`; an occupied destination is
    /// an error and nothing is replaced.
    pub fn publish_into(
        self,
        destination: &HeldDirectory,
        leaf: &str,
    ) -> Result<HeldDirectory, PublicationError> {
        #[cfg(windows)]
        {
            let path = destination.path.join(leaf);
            windows_impl::rename_relative_no_replace(&self.file, &destination.file, leaf, &path)?;
            Ok(HeldDirectory {
                file: self.file,
                path,
            })
        }
        #[cfg(target_os = "macos")]
        {
            let path = destination.path.join(leaf);
            macos_impl::rename_no_replace(&self.path, &path, leaf)?;
            Ok(HeldDirectory {
                file: self.file,
                path,
            })
        }
        #[cfg(all(not(windows), not(target_os = "macos")))]
        {
            let _ = (destination, leaf);
            Err(PublicationError::Unsupported { path: self.path })
        }
    }
}

/// Admit a profile directory as a lifetime writer guard: `LIST`, share
/// READ|WRITE (no DELETE), no-follow. This is the tested profile-lease access;
/// it permits Stet child publication but denies root rename/replacement.
pub fn admit_profile_guard_directory(directory: &Path) -> Result<HeldDirectory, PublicationError> {
    #[cfg(windows)]
    {
        let (file, path) = windows_impl::open_checked(
            directory,
            windows_impl::FILE_LIST_DIRECTORY,
            windows_impl::FILE_SHARE_READ | windows_impl::FILE_SHARE_WRITE,
        )?;
        Ok(HeldDirectory { file, path })
    }
    #[cfg(target_os = "macos")]
    {
        macos_impl::admit_directory(directory)
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let _ = directory;
        Err(PublicationError::Unsupported {
            path: directory.to_path_buf(),
        })
    }
}

/// Admit the staged source directory with `DELETE|LIST`, share READ, no-follow.
pub fn admit_source_directory(directory: &Path) -> Result<HeldDirectory, PublicationError> {
    #[cfg(windows)]
    {
        let (file, path) = windows_impl::open_checked(
            directory,
            windows_impl::DELETE | windows_impl::FILE_LIST_DIRECTORY,
            windows_impl::FILE_SHARE_READ,
        )?;
        Ok(HeldDirectory { file, path })
    }
    #[cfg(target_os = "macos")]
    {
        macos_impl::admit_directory(directory)
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let _ = directory;
        Err(PublicationError::Unsupported {
            path: directory.to_path_buf(),
        })
    }
}

/// Admit a destination parent for a rename: `LIST|ADD_SUBDIRECTORY`, share
/// READ|WRITE, no DELETE, no-follow.
pub fn admit_destination_directory(directory: &Path) -> Result<HeldDirectory, PublicationError> {
    #[cfg(windows)]
    {
        let (file, path) = windows_impl::open_checked(
            directory,
            windows_impl::FILE_LIST_DIRECTORY | windows_impl::FILE_ADD_SUBDIRECTORY,
            windows_impl::FILE_SHARE_READ | windows_impl::FILE_SHARE_WRITE,
        )?;
        Ok(HeldDirectory { file, path })
    }
    #[cfg(target_os = "macos")]
    {
        macos_impl::admit_directory(directory)
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let _ = directory;
        Err(PublicationError::Unsupported {
            path: directory.to_path_buf(),
        })
    }
}

/// Admit an existing directory for held read verification: `LIST`, share READ,
/// no-follow. Never grants delete or write access.
pub fn admit_read_directory(directory: &Path) -> Result<HeldDirectory, PublicationError> {
    #[cfg(windows)]
    {
        let (file, path) = windows_impl::open_checked(
            directory,
            windows_impl::FILE_LIST_DIRECTORY,
            windows_impl::FILE_SHARE_READ,
        )?;
        Ok(HeldDirectory { file, path })
    }
    #[cfg(target_os = "macos")]
    {
        macos_impl::admit_directory(directory)
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let _ = directory;
        Err(PublicationError::Unsupported {
            path: directory.to_path_buf(),
        })
    }
}

/// macOS capability implementation: every admitted directory is held open with
/// `O_DIRECTORY | O_NOFOLLOW`, its device/inode identity is checked against the
/// lexical path's `lstat`, and publication is `renamex_np(RENAME_EXCL)` so an
/// occupied destination is never replaced.
#[cfg(target_os = "macos")]
mod macos_impl {
    use super::{HeldDirectory, PublicationError};
    use std::ffi::CString;
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::os::unix::io::AsRawFd;
    use std::path::{Component, Path};

    fn map_open_error(path: &Path, error: io::Error) -> PublicationError {
        match error.kind() {
            io::ErrorKind::NotFound => PublicationError::MissingDirectory {
                path: path.to_path_buf(),
            },
            _ if matches!(
                error.raw_os_error(),
                Some(libc::ELOOP) | Some(libc::ENOTDIR)
            ) =>
            {
                PublicationError::Redirected {
                    path: path.to_path_buf(),
                    detail: error.to_string(),
                }
            }
            _ => PublicationError::Io {
                path: path.to_path_buf(),
                source: error,
            },
        }
    }

    pub fn admit_directory(directory: &Path) -> Result<HeldDirectory, PublicationError> {
        if !directory.is_absolute() {
            return Err(PublicationError::InvalidRequest {
                path: directory.to_path_buf(),
                ntstatus: 0,
                dos: libc::EINVAL as u32,
            });
        }
        let before = std::fs::symlink_metadata(directory)
            .map_err(|error| map_open_error(directory, error))?;
        if before.file_type().is_symlink() {
            return Err(PublicationError::Redirected {
                path: directory.to_path_buf(),
                detail: "symbolic link at admitted directory".into(),
            });
        }
        if !before.is_dir() {
            return Err(PublicationError::NotADirectory {
                path: directory.to_path_buf(),
            });
        }
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(directory)
            .map_err(|error| map_open_error(directory, error))?;
        let after = file.metadata().map_err(|source| PublicationError::Io {
            path: directory.to_path_buf(),
            source,
        })?;
        if !after.is_dir() {
            return Err(PublicationError::NotADirectory {
                path: directory.to_path_buf(),
            });
        }
        if before.dev() != after.dev() || before.ino() != after.ino() {
            return Err(PublicationError::Redirected {
                path: directory.to_path_buf(),
                detail: "admitted directory changed identity while opening".into(),
            });
        }
        Ok(HeldDirectory {
            file,
            path: directory.to_path_buf(),
        })
    }

    pub fn file_identity(file: &File, path: &Path) -> Result<(u64, [u8; 16]), PublicationError> {
        let metadata = file.metadata().map_err(|source| PublicationError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let mut identity = [0_u8; 16];
        identity[..8].copy_from_slice(&metadata.ino().to_le_bytes());
        identity[8..].copy_from_slice(&(metadata.dev() as u64).to_le_bytes());
        Ok((metadata.dev() as u64, identity))
    }

    pub fn rename_no_replace(
        source: &Path,
        destination: &Path,
        leaf: &str,
    ) -> Result<(), PublicationError> {
        let mut components = Path::new(leaf).components();
        let single_ordinary = matches!(components.next(), Some(Component::Normal(_)))
            && components.next().is_none()
            && !leaf.contains(['/', '\\', '\0']);
        if !single_ordinary {
            return Err(PublicationError::InvalidName {
                name: leaf.to_owned(),
                detail: "publication leaf is not one safe ordinary directory name".into(),
            });
        }
        let source_c = CString::new(source.as_os_str().as_bytes()).map_err(|_| {
            PublicationError::InvalidRequest {
                path: source.to_path_buf(),
                ntstatus: 0,
                dos: libc::EINVAL as u32,
            }
        })?;
        let destination_c = CString::new(destination.as_os_str().as_bytes()).map_err(|_| {
            PublicationError::InvalidRequest {
                path: destination.to_path_buf(),
                ntstatus: 0,
                dos: libc::EINVAL as u32,
            }
        })?;
        let result = unsafe {
            libc::renamex_np(source_c.as_ptr(), destination_c.as_ptr(), libc::RENAME_EXCL)
        };
        if result == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::EEXIST) | Some(libc::ENOTEMPTY) => {
                Err(PublicationError::DestinationExists {
                    path: destination.to_path_buf(),
                    dos: libc::EEXIST as u32,
                })
            }
            Some(libc::EXDEV) => Err(PublicationError::Refused {
                path: destination.to_path_buf(),
                ntstatus: 0,
                dos: libc::EXDEV as u32,
            }),
            _ => Err(PublicationError::Io {
                path: destination.to_path_buf(),
                source: error,
            }),
        }
    }
}

#[cfg(windows)]
mod windows_impl {
    use super::PublicationError;
    use std::ffi::c_void;
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::mem::{align_of, offset_of, size_of};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::{Path, PathBuf};

    use windows_sys::Wdk::Storage::FileSystem::{
        FILE_RENAME_INFORMATION, FILE_RENAME_INFORMATION_0, FileRenameInformation,
        NtSetInformationFile,
    };
    use windows_sys::Win32::Foundation::{NTSTATUS, RtlNtStatusToDosError};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ID_INFO, FileIdInfo, GetFileInformationByHandleEx,
    };
    use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

    pub(super) const DELETE: u32 = 0x0001_0000;
    pub(super) const FILE_LIST_DIRECTORY: u32 = 0x0000_0001;
    pub(super) const FILE_ADD_SUBDIRECTORY: u32 = 0x0000_0004;
    pub(super) const FILE_SHARE_READ: u32 = 0x0000_0001;
    pub(super) const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;

    const STATUS_ACCESS_DENIED: i32 = 0xC000_0022u32 as i32;
    const STATUS_OBJECT_NAME_COLLISION: i32 = 0xC000_0035u32 as i32;
    const STATUS_SHARING_VIOLATION: i32 = 0xC000_0043u32 as i32;
    const STATUS_REPARSE_POINT_NOT_RESOLVED: i32 = 0xC000_0280u32 as i32;
    const STATUS_OBJECT_NAME_INVALID: i32 = 0xC000_0033u32 as i32;
    const STATUS_INVALID_PARAMETER: i32 = 0xC000_000Du32 as i32;

    pub(super) fn file_identity(
        file: &File,
        path: &Path,
    ) -> Result<(u64, [u8; 16]), PublicationError> {
        let mut info = FILE_ID_INFO::default();
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileIdInfo,
                (&mut info as *mut FILE_ID_INFO).cast::<c_void>(),
                size_of::<FILE_ID_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(PublicationError::Io {
                path: path.to_path_buf(),
                source: io::Error::last_os_error(),
            });
        }
        Ok((info.VolumeSerialNumber, info.FileId.Identifier))
    }

    pub(super) fn open_checked(
        directory: &Path,
        access: u32,
        share: u32,
    ) -> Result<(File, PathBuf), PublicationError> {
        let absolute = std::path::absolute(directory).map_err(|source| PublicationError::Io {
            path: directory.to_path_buf(),
            source,
        })?;
        crate::artifacts::validate_managed_directory(&absolute).map_err(|error| {
            use crate::artifacts::ArtifactError;
            match error {
                ArtifactError::MissingDirectory { path } => {
                    PublicationError::MissingDirectory { path }
                }
                ArtifactError::NotADirectory { path } => PublicationError::NotADirectory { path },
                ArtifactError::RedirectedDirectory { path, detail } => {
                    PublicationError::Redirected { path, detail }
                }
                ArtifactError::InvalidDirectory { path, detail } => {
                    PublicationError::Redirected { path, detail }
                }
                ArtifactError::RootLockFailed { path, source }
                | ArtifactError::InspectFailed { path, source } => {
                    PublicationError::Io { path, source }
                }
                other => PublicationError::Redirected {
                    path: absolute.clone(),
                    detail: other.to_string(),
                },
            }
        })?;
        let file = OpenOptions::new()
            .read(true)
            .access_mode(access)
            .share_mode(share)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(&absolute)
            .map_err(|source| {
                if source.kind() == io::ErrorKind::NotFound {
                    PublicationError::MissingDirectory {
                        path: absolute.clone(),
                    }
                } else {
                    PublicationError::Io {
                        path: absolute.clone(),
                        source,
                    }
                }
            })?;
        let metadata = file.metadata().map_err(|source| PublicationError::Io {
            path: absolute.clone(),
            source,
        })?;
        if crate::artifacts::is_reparse_point(&metadata) {
            return Err(PublicationError::Redirected {
                path: absolute,
                detail: "symbolic link, junction or other reparse point".to_owned(),
            });
        }
        if !metadata.is_dir() {
            return Err(PublicationError::NotADirectory { path: absolute });
        }
        let final_path =
            crate::artifacts::handle_final_path(&file, &absolute).map_err(|error| {
                use crate::artifacts::ArtifactError;
                match error {
                    ArtifactError::InspectFailed { path, source }
                    | ArtifactError::RootLockFailed { path, source } => {
                        PublicationError::Io { path, source }
                    }
                    other => PublicationError::Io {
                        path: absolute.clone(),
                        source: io::Error::other(other.to_string()),
                    },
                }
            })?;
        let lexical = crate::artifacts::lexical_dos_path(&absolute);
        if !crate::artifacts::ordinal_ignore_case_eq(&final_path, &lexical) {
            return Err(PublicationError::Redirected {
                path: absolute,
                detail: "handle resolves to a different physical path".to_owned(),
            });
        }
        Ok((file, absolute))
    }

    fn validate_leaf(leaf: &str) -> Result<Vec<u16>, PublicationError> {
        crate::document::validate_windows_component(leaf).map_err(|detail| {
            PublicationError::InvalidName {
                name: leaf.to_owned(),
                detail: detail.to_owned(),
            }
        })?;
        Ok(leaf.encode_utf16().collect())
    }

    pub(super) fn rename_relative_no_replace(
        source: &File,
        destination_parent: &File,
        leaf: &str,
        destination_path: &Path,
    ) -> Result<(), PublicationError> {
        let name = validate_leaf(leaf)?;
        let name_bytes = name.len() * 2;
        let name_length = u32::try_from(name_bytes).map_err(|_| PublicationError::Io {
            path: destination_path.to_path_buf(),
            source: io::Error::new(
                io::ErrorKind::InvalidInput,
                "directory leaf exceeds the u32 byte length",
            ),
        })?;
        let header = offset_of!(FILE_RENAME_INFORMATION, FileName);
        let required = header + name_bytes;
        let total = required.max(size_of::<FILE_RENAME_INFORMATION>());
        let words = total.div_ceil(size_of::<usize>());
        if align_of::<FILE_RENAME_INFORMATION>() > align_of::<usize>() {
            return Err(PublicationError::Io {
                path: destination_path.to_path_buf(),
                source: io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "FILE_RENAME_INFORMATION alignment exceeds the local buffer alignment",
                ),
            });
        }
        let mut storage = vec![0usize; words];
        let base = storage.as_mut_ptr().cast::<u8>();
        unsafe {
            std::ptr::write(
                base.cast::<FILE_RENAME_INFORMATION>(),
                FILE_RENAME_INFORMATION {
                    Anonymous: FILE_RENAME_INFORMATION_0 {
                        ReplaceIfExists: false,
                    },
                    RootDirectory: destination_parent.as_raw_handle(),
                    FileNameLength: name_length,
                    FileName: [0],
                },
            );
            std::ptr::copy_nonoverlapping(
                name.as_ptr(),
                base.add(header).cast::<u16>(),
                name.len(),
            );
        }
        let mut iosb = std::mem::MaybeUninit::<IO_STATUS_BLOCK>::zeroed();
        let status: NTSTATUS = unsafe {
            NtSetInformationFile(
                source.as_raw_handle(),
                iosb.as_mut_ptr(),
                base.cast::<c_void>(),
                u32::try_from(total).map_err(|_| PublicationError::Io {
                    path: destination_path.to_path_buf(),
                    source: io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "rename buffer exceeds the u32 byte length",
                    ),
                })?,
                FileRenameInformation,
            )
        };
        let iosb = unsafe { iosb.assume_init() };
        let iosb_status = unsafe { iosb.Anonymous.Status };
        // Only a completed synchronous success is accepted. STATUS_PENDING or any
        // nonzero IOSB status is a refusal.
        if status == 0 && iosb_status == 0 {
            return Ok(());
        }
        let effective = if status == 0 { iosb_status } else { status };
        let dos = unsafe { RtlNtStatusToDosError(effective) };
        let path = destination_path.to_path_buf();
        Err(match effective {
            STATUS_OBJECT_NAME_COLLISION => PublicationError::DestinationExists { path, dos },
            STATUS_REPARSE_POINT_NOT_RESOLVED => PublicationError::ReparsePointUnresolved {
                path,
                ntstatus: effective,
                dos,
            },
            STATUS_SHARING_VIOLATION => PublicationError::SharingViolation {
                path,
                ntstatus: effective,
                dos,
            },
            STATUS_ACCESS_DENIED => PublicationError::AccessDenied {
                path,
                ntstatus: effective,
                dos,
            },
            STATUS_OBJECT_NAME_INVALID | STATUS_INVALID_PARAMETER => {
                PublicationError::InvalidRequest {
                    path,
                    ntstatus: effective,
                    dos,
                }
            }
            _ => PublicationError::Refused {
                path,
                ntstatus: effective,
                dos,
            },
        })
    }
}
