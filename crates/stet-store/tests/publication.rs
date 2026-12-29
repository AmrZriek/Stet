//! Checked directory publication and its post-admission reparse behavior.
//!
//! Fixtures live under cargo's target temp directory; nothing outside them is
//! opened for mutation and no fixture is deleted.

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;
    use std::fs;
    use std::io;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::{Path, PathBuf};

    use stet_v2_store::PublicationError;
    use stet_v2_store::publication::{admit_destination_directory, admit_source_directory};
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::FSCTL_SET_REPARSE_POINT;
    use windows_sys::Win32::System::SystemServices::IO_REPARSE_TAG_MOUNT_POINT;

    const FILE_LIST_DIRECTORY: u32 = 0x0000_0001;
    const FILE_WRITE_DATA: u32 = 0x0000_0002;
    const FILE_SHARE_READ: u32 = 0x0000_0001;
    const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    const FILE_SHARE_DELETE: u32 = 0x0000_0004;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

    #[repr(C)]
    struct MountPointHeader {
        tag: u32,
        data_length: u16,
        reserved: u16,
        substitute_offset: u16,
        substitute_length: u16,
        print_offset: u16,
        print_length: u16,
    }

    fn scratch(label: &str) -> PathBuf {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("stet-publication-tests")
            .join(format!(
                "{label}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn set_mount_point(target: &Path, junction_target: &Path) -> io::Result<()> {
        // `CARGO_TARGET_TMPDIR` can mix separators when `--target-dir` is relative.
        let junction_target = junction_target.to_string_lossy().replace('/', "\\");
        let substitute: Vec<u16> = format!(r"\??\{}", junction_target).encode_utf16().collect();
        let print: Vec<u16> = junction_target.encode_utf16().collect();
        let names: Vec<u16> = substitute
            .iter()
            .copied()
            .chain(std::iter::once(0))
            .chain(print.iter().copied())
            .chain(std::iter::once(0))
            .collect();
        let path_bytes = names.len() * 2;
        let total = 16 + path_bytes;
        let header = MountPointHeader {
            tag: IO_REPARSE_TAG_MOUNT_POINT,
            data_length: (8 + path_bytes) as u16,
            reserved: 0,
            substitute_offset: 0,
            substitute_length: (substitute.len() * 2) as u16,
            print_offset: ((substitute.len() + 1) * 2) as u16,
            print_length: (print.len() * 2) as u16,
        };
        let mut buffer = vec![0u32; total.div_ceil(4)];
        let base = buffer.as_mut_ptr() as *mut u8;
        unsafe {
            std::ptr::write(base as *mut MountPointHeader, header);
            let destination = base.add(16) as *mut u16;
            for (index, value) in names.iter().enumerate() {
                *destination.add(index) = *value;
            }
        }
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .access_mode(FILE_LIST_DIRECTORY | FILE_WRITE_DATA)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(target)?;
        let mut returned = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                file.as_raw_handle(),
                FSCTL_SET_REPARSE_POINT,
                base as *const c_void,
                total as u32,
                std::ptr::null_mut(),
                0,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    fn make_source(base: &Path, name: &str) -> PathBuf {
        let source = base.join(name);
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("payload.txt"), b"PAYLOAD").unwrap();
        source
    }

    #[test]
    fn relative_publish_succeeds_and_pins_the_new_name() {
        let base = scratch("publish");
        let source = make_source(&base, "staging");
        let versions = base.join("versions");
        fs::create_dir_all(&versions).unwrap();
        let destination = admit_destination_directory(&versions).unwrap();
        let source_handle = admit_source_directory(&source).unwrap();
        let published = source_handle.publish_into(&destination, "1.0.0").unwrap();
        assert_eq!(published.path(), versions.join("1.0.0"));
        assert!(!source.exists());
        assert_eq!(
            fs::read(versions.join("1.0.0/payload.txt")).unwrap(),
            b"PAYLOAD"
        );
        // The published name is pinned by the returned capability.
        assert!(fs::rename(versions.join("1.0.0"), versions.join("moved")).is_err());
        // A declared child can be opened/read while the parent capability lives.
        assert_eq!(
            fs::read(versions.join("1.0.0/payload.txt")).unwrap(),
            b"PAYLOAD"
        );
        drop(published);
    }

    #[test]
    fn existing_empty_and_nonempty_targets_are_not_replaced() {
        let base = scratch("targets");
        let versions = base.join("versions");
        fs::create_dir_all(versions.join("2.0.0")).unwrap();
        fs::create_dir_all(versions.join("3.0.0")).unwrap();
        fs::write(versions.join("3.0.0/marker.txt"), b"KEEP").unwrap();

        for label in ["2.0.0", "3.0.0"] {
            let source = make_source(&base, &format!("staging-{label}"));
            let destination = admit_destination_directory(&versions).unwrap();
            let source_handle = admit_source_directory(&source).unwrap();
            let error = source_handle
                .publish_into(&destination, label)
                .expect_err("existing target is refused");
            assert!(
                matches!(error, PublicationError::DestinationExists { .. }),
                "unexpected error: {error:?}"
            );
            assert!(source.join("payload.txt").is_file());
            assert!(versions.join(label).is_dir());
        }
        assert_eq!(
            fs::read(versions.join("3.0.0/marker.txt")).unwrap(),
            b"KEEP"
        );
        assert!(
            fs::read_dir(versions.join("2.0.0"))
                .unwrap()
                .next()
                .is_none()
        );
    }

    #[test]
    fn post_admission_conversion_is_refused_and_outside_bytes_survive() {
        let base = scratch("conversion");
        let versions = base.join("versions");
        let outside = base.join("outside");
        fs::create_dir_all(&versions).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("marker.txt"), b"OUTSIDE-KEEP").unwrap();

        let destination = admit_destination_directory(&versions).unwrap();
        // Positive control: an ordinary empty directory is convertible.
        let control = base.join("control");
        fs::create_dir(&control).unwrap();
        set_mount_point(&control, &outside).expect("positive control conversion");
        assert_eq!(
            fs::read(control.join("marker.txt")).unwrap(),
            b"OUTSIDE-KEEP"
        );

        set_mount_point(&versions, &outside).expect("admitted directory conversion succeeds");
        let source = make_source(&base, "staging");
        let source_handle = admit_source_directory(&source).unwrap();
        let error = source_handle
            .publish_into(&destination, "1.0.0")
            .expect_err("rename must not follow the new reparse point");
        assert!(
            matches!(
                error,
                PublicationError::ReparsePointUnresolved { .. } | PublicationError::Refused { .. }
            ),
            "unexpected error: {error:?}"
        );
        assert!(
            format!("{error}").contains("NTSTATUS 0x"),
            "native status text is preserved: {error}"
        );
        assert!(!outside.join("1.0.0").exists());
        assert!(source.join("payload.txt").is_file());
        assert_eq!(
            fs::read(outside.join("marker.txt")).unwrap(),
            b"OUTSIDE-KEEP"
        );
    }

    #[test]
    fn conversion_after_publish_is_refused_because_the_parent_is_nonempty() {
        let base = scratch("post-publish");
        let versions = base.join("versions");
        let outside = base.join("outside");
        fs::create_dir_all(&versions).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("marker.txt"), b"OUTSIDE-KEEP").unwrap();
        let source = make_source(&base, "staging");
        let destination = admit_destination_directory(&versions).unwrap();
        let published = admit_source_directory(&source)
            .unwrap()
            .publish_into(&destination, "1.0.0")
            .unwrap();
        let error = set_mount_point(&versions, &outside)
            .expect_err("nonempty published parent must refuse conversion");
        assert_eq!(error.raw_os_error(), Some(145));
        assert_eq!(
            fs::read(versions.join("1.0.0/payload.txt")).unwrap(),
            b"PAYLOAD"
        );
        assert_eq!(
            fs::read(outside.join("marker.txt")).unwrap(),
            b"OUTSIDE-KEEP"
        );
        drop(published);
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
#[test]
fn publication_is_windows_and_macos_only() {
    let error = stet_v2_store::publication::admit_source_directory(std::path::Path::new("."))
        .expect_err("publication is unsupported here");
    assert!(matches!(
        error,
        stet_v2_store::PublicationError::Unsupported { .. }
    ));
}

#[cfg(target_os = "macos")]
#[test]
fn macos_publication_admits_and_publishes_without_replacing() {
    use stet_v2_store::PublicationError;
    use stet_v2_store::publication::{
        admit_destination_directory, admit_read_directory, admit_source_directory,
    };
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "stet-macos-publication-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let versions = root.join("versions");
    let staging = root.join("staging");
    std::fs::create_dir_all(&versions).unwrap();
    std::fs::create_dir_all(&staging).unwrap();
    std::fs::write(staging.join("payload.txt"), b"PAYLOAD").unwrap();
    let destination = admit_destination_directory(&versions).expect("destination admission");
    let source = admit_source_directory(&staging).expect("source admission");
    let (serial, identity) = source.file_identity().expect("directory identity");
    assert_ne!(serial, 0);
    assert_ne!(identity, [0_u8; 16]);
    let published = source
        .publish_into(&destination, "1.0.0")
        .expect("no-replace publication");
    assert_eq!(published.path(), versions.join("1.0.0"));
    assert_eq!(
        std::fs::read(published.path().join("payload.txt")).unwrap(),
        b"PAYLOAD"
    );
    let held = admit_read_directory(published.path()).expect("held read admission");
    assert_eq!(held.path(), published.path());
    drop(held);

    // A second publication to the same occupied leaf must be refused and must
    // leave the first published payload untouched.
    let staging2 = root.join("staging2");
    std::fs::create_dir_all(&staging2).unwrap();
    std::fs::write(staging2.join("payload.txt"), b"SECOND").unwrap();
    let destination = admit_destination_directory(&versions).unwrap();
    let source2 = admit_source_directory(&staging2).unwrap();
    let error = source2
        .publish_into(&destination, "1.0.0")
        .expect_err("occupied destination is refused");
    assert!(matches!(error, PublicationError::DestinationExists { .. }));
    assert_eq!(
        std::fs::read(versions.join("1.0.0/payload.txt")).unwrap(),
        b"PAYLOAD"
    );

    // A symlink root is refused instead of followed.
    let link = root.join("link");
    std::os::unix::fs::symlink(&versions, &link).unwrap();
    let error = admit_destination_directory(&link).expect_err("symlink refused");
    assert!(matches!(error, PublicationError::Redirected { .. }));
}
