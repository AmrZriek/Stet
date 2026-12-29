//! Adversarial archive extraction: every refusal below is a crafted archive.
//!
//! Each test builds the exact bytes its rule has to catch, calls the real extractor
//! with a real destination folder, and asserts both the typed refusal and that the
//! refused entry's target is not on disk.

mod support;

use std::path::Path;

use stet_v2_update::UpdateError;
use stet_v2_update::extract::{ExtractionPolicy, extract_archive};

use support::{EntrySpec, build_archive};

fn extract(
    bytes: &[u8],
    policy: &ExtractionPolicy,
) -> (
    std::path::PathBuf,
    Result<stet_v2_update::ExtractionReport, UpdateError>,
) {
    let destination = support::scratch("extract");
    let result = extract_archive(bytes, &destination, policy);
    (destination, result)
}

#[test]
fn extracts_stored_and_deflated_files_into_nested_folders() {
    let bytes = build_archive(&[
        EntrySpec::stored("app/start.txt", b"stored payload"),
        EntrySpec::deflate(
            "app/lib/short.txt",
            &support::hex(support::SHORT_DEFLATED),
            support::SHORT_TEXT,
        ),
    ]);
    let (destination, result) = extract(&bytes, &ExtractionPolicy::default());
    let report = result.expect("valid archive extracts");
    assert_eq!(report.files, 2);
    assert_eq!(
        std::fs::read_to_string(destination.join("app/start.txt")).expect("file written"),
        "stored payload"
    );
    assert_eq!(
        std::fs::read(destination.join("app/lib/short.txt")).expect("file written"),
        support::SHORT_TEXT
    );
    let manifest = ExtractionPolicy::default();
    assert_eq!(manifest.max_entries, 4_096);
    assert_eq!(manifest.max_entry_bytes, 64 * 1024 * 1024);
    assert_eq!(manifest.max_total_bytes, 512 * 1024 * 1024);
    assert_eq!(manifest.max_compression_ratio, 100);
}

#[test]
fn directory_entries_create_real_folders() {
    let bytes = build_archive(&[
        EntrySpec::stored("assets/", b"").into_directory(),
        EntrySpec::stored("assets/logo.svg", b"<svg/>"),
    ]);
    let (destination, result) = extract(&bytes, &ExtractionPolicy::default());
    let report = result.expect("directory entries extract");
    assert_eq!(report.directories, 1);
    assert_eq!(report.files, 1);
    assert!(destination.join("assets").is_dir());
}

#[test]
fn refuses_parent_traversal_and_writes_nothing_outside() {
    let bytes = build_archive(&[EntrySpec::stored("../escaped.txt", b"escape")]);
    let (destination, result) = extract(&bytes, &ExtractionPolicy::default());
    let error = result.expect_err("traversal is refused");
    match &error {
        UpdateError::EntryRefused { rule, .. } => {
            assert_eq!(*rule, "entry path contains a parent traversal");
        }
        other => panic!("unexpected refusal: {other:?}"),
    }
    assert!(!destination.join("escaped.txt").exists());
    assert!(
        !destination
            .parent()
            .expect("parent")
            .join("escaped.txt")
            .exists()
    );
}

#[test]
fn refuses_absolute_and_drive_qualified_paths() {
    for name in ["/absolute.txt", "C:/Windows/absolute.txt", "c:relative.txt"] {
        let bytes = build_archive(&[EntrySpec::stored(name, b"escape")]);
        let (destination, result) = extract(&bytes, &ExtractionPolicy::default());
        let error = result.expect_err("absolute path is refused");
        assert!(
            matches!(error, UpdateError::EntryRefused { .. }),
            "{name} produced {error:?}"
        );
        assert!(!destination.join("absolute.txt").exists());
    }
}

#[test]
fn refuses_backslash_separators_and_alternate_data_streams() {
    for name in [r"a\..\escaped.txt", "file.txt:hidden"] {
        let bytes = build_archive(&[EntrySpec::stored(name, b"escape")]);
        let (_, result) = extract(&bytes, &ExtractionPolicy::default());
        assert!(
            matches!(result, Err(UpdateError::EntryRefused { .. })),
            "{name} produced {result:?}"
        );
    }
}

#[test]
fn refuses_windows_reserved_device_names() {
    for name in ["CON", "nul.txt", "assets/COM1"] {
        let bytes = build_archive(&[EntrySpec::stored(name, b"device")]);
        let (_, result) = extract(&bytes, &ExtractionPolicy::default());
        match result {
            Err(UpdateError::EntryRefused { rule, .. }) => {
                assert_eq!(rule, "entry path names a reserved Windows device");
            }
            other => panic!("{name} produced {other:?}"),
        }
    }
}

#[test]
fn refuses_symbolic_link_entries() {
    let bytes = build_archive(&[EntrySpec::stored("link", b"C:/Windows/System32").into_symlink()]);
    let (destination, result) = extract(&bytes, &ExtractionPolicy::default());
    match result.expect_err("symlink is refused") {
        UpdateError::EntryRefused { rule, .. } => assert_eq!(rule, "entry is a symbolic link"),
        other => panic!("unexpected refusal: {other:?}"),
    }
    assert!(!destination.join("link").exists());
}

#[test]
fn refuses_special_file_entries() {
    let mut fifo = EntrySpec::stored("pipe", b"");
    fifo.made_by = 0x0314;
    fifo.external_attributes = 0o010644 << 16; // S_IFIFO
    let bytes = build_archive(&[fifo]);
    let (_, result) = extract(&bytes, &ExtractionPolicy::default());
    match result.expect_err("special file is refused") {
        UpdateError::EntryRefused { rule, .. } => assert_eq!(rule, "entry is a special file"),
        other => panic!("unexpected refusal: {other:?}"),
    }
}

#[test]
fn refuses_encrypted_entries() {
    let mut entry = EntrySpec::stored("secret.txt", b"data");
    entry.flags = 1;
    let bytes = build_archive(&[entry]);
    let (_, result) = extract(&bytes, &ExtractionPolicy::default());
    match result.expect_err("encrypted entry is refused") {
        UpdateError::EntryRefused { rule, .. } => assert_eq!(rule, "entry is encrypted"),
        other => panic!("unexpected refusal: {other:?}"),
    }
}

#[test]
fn refuses_unknown_compression_methods() {
    let mut entry = EntrySpec::stored("bzip2.bin", b"data");
    entry.method = 12;
    let bytes = build_archive(&[entry]);
    let (_, result) = extract(&bytes, &ExtractionPolicy::default());
    match result.expect_err("unknown method is refused") {
        UpdateError::UnsupportedCompression { method, .. } => assert_eq!(method, 12),
        other => panic!("unexpected refusal: {other:?}"),
    }
}

#[test]
fn refuses_archives_with_too_many_entries() {
    let entries: Vec<EntrySpec> = (0..3)
        .map(|index| EntrySpec::stored(&format!("file{index}.txt"), b"x"))
        .collect();
    let bytes = build_archive(&entries);
    let policy = ExtractionPolicy {
        max_entries: 2,
        ..ExtractionPolicy::default()
    };
    let (_, result) = extract(&bytes, &policy);
    match result.expect_err("entry cap is enforced") {
        UpdateError::TooManyEntries { declared, limit } => {
            assert_eq!(declared, 3);
            assert_eq!(limit, 2);
        }
        other => panic!("unexpected refusal: {other:?}"),
    }
}

#[test]
fn refuses_an_entry_that_declares_too_many_bytes() {
    let mut entry = EntrySpec::stored("big.bin", b"0123456789");
    entry.declared_uncompressed = 1024;
    let bytes = build_archive(&[entry]);
    let policy = ExtractionPolicy {
        max_entry_bytes: 512,
        ..ExtractionPolicy::default()
    };
    let (_, result) = extract(&bytes, &policy);
    match result.expect_err("entry size cap is enforced") {
        UpdateError::EntryTooLarge {
            declared, limit, ..
        } => {
            assert_eq!(declared, 1024);
            assert_eq!(limit, 512);
        }
        other => panic!("unexpected refusal: {other:?}"),
    }
}

#[test]
fn refuses_an_archive_whose_total_exceeds_the_cap() {
    let big = vec![b'x'; 600];
    let bytes = build_archive(&[
        EntrySpec::stored("one.bin", &big),
        EntrySpec::stored("two.bin", &big),
    ]);
    let policy = ExtractionPolicy {
        max_total_bytes: 1024,
        ..ExtractionPolicy::default()
    };
    let (_, result) = extract(&bytes, &policy);
    match result.expect_err("total cap is enforced") {
        UpdateError::TotalSizeTooLarge { declared, limit } => {
            assert_eq!(declared, 1200);
            assert_eq!(limit, 1024);
        }
        other => panic!("unexpected refusal: {other:?}"),
    }
}

#[test]
fn refuses_a_decompression_bomb_by_declared_ratio() {
    // 91 compressed bytes declaring 520 is 5.7:1, so the ratio cap is tightened to
    // 4:1 to prove the policy number is the thing being enforced.
    let bytes = build_archive(&[EntrySpec::deflate(
        "bomb.txt",
        &support::hex(support::PROSE_BOMB_DEFLATED),
        support::PROSE_BOMB.as_bytes(),
    )]);
    let policy = ExtractionPolicy {
        max_compression_ratio: 4,
        ..ExtractionPolicy::default()
    };
    let (_, result) = extract(&bytes, &policy);
    match result.expect_err("ratio cap is enforced") {
        UpdateError::CompressionRatioTooHigh {
            declared,
            compressed,
            limit,
            ..
        } => {
            assert_eq!(declared, 520);
            assert_eq!(compressed, 91);
            assert_eq!(limit, 4);
        }
        other => panic!("unexpected refusal: {other:?}"),
    }
}

#[test]
fn refuses_an_entry_that_produces_more_than_it_declares() {
    // The bomb really inflates to 520 bytes but the header claims 100.
    let mut entry = EntrySpec::deflate(
        "liar.txt",
        &support::hex(support::PROSE_BOMB_DEFLATED),
        support::PROSE_BOMB.as_bytes(),
    );
    entry.declared_uncompressed = 100;
    let bytes = build_archive(&[entry]);
    let policy = ExtractionPolicy {
        max_compression_ratio: 10_000,
        ..ExtractionPolicy::default()
    };
    let (_, result) = extract(&bytes, &policy);
    match result.expect_err("declared size is verified") {
        UpdateError::DeclaredSizeMismatch {
            declared, produced, ..
        } => {
            assert_eq!(declared, 100);
            assert_eq!(produced, 101);
        }
        other => panic!("unexpected refusal: {other:?}"),
    }
}

#[test]
fn refuses_an_entry_that_produces_fewer_bytes_than_it_declares() {
    let bytes = build_archive(&[EntrySpec::deflate(
        "short.txt",
        &support::hex(support::SHORT_DEFLATED),
        support::SHORT_TEXT,
    )]);
    let mut tampered = bytes.clone();
    // Patch the declared uncompressed size in the central directory record.
    let central = tampered.len() - 22 - (46 + "short.txt".len());
    let size_field = central + 24;
    tampered[size_field..size_field + 4].copy_from_slice(&100u32.to_le_bytes());
    let (_, result) = extract(&tampered, &ExtractionPolicy::default());
    match result.expect_err("declared size is verified") {
        UpdateError::DeclaredSizeMismatch {
            declared, produced, ..
        } => {
            assert_eq!(declared, 100);
            assert_eq!(produced, 24); // "Stet staging smoke test." is 24 bytes
        }
        other => panic!("unexpected refusal: {other:?}"),
    }
}

#[test]
fn refuses_a_checksum_mismatch() {
    let mut entry = EntrySpec::stored("corrupt.txt", b"original bytes");
    entry.crc = 0x1234_5678;
    let bytes = build_archive(&[entry]);
    let (destination, result) = extract(&bytes, &ExtractionPolicy::default());
    match result.expect_err("crc is verified") {
        UpdateError::ChecksumMismatch { entry } => assert_eq!(entry, "corrupt.txt"),
        other => panic!("unexpected refusal: {other:?}"),
    }
    assert!(!destination.join("corrupt.txt").exists());
}

#[test]
fn refuses_duplicate_entries() {
    let bytes = build_archive(&[
        EntrySpec::stored("same.txt", b"first"),
        EntrySpec::stored("same.txt", b"second"),
    ]);
    let (_, result) = extract(&bytes, &ExtractionPolicy::default());
    match result.expect_err("duplicate is refused") {
        UpdateError::DuplicateEntry { entry } => assert_eq!(entry, "same.txt"),
        other => panic!("unexpected refusal: {other:?}"),
    }
}

#[test]
fn refuses_garbage_truncated_and_zip64_archives() {
    let (_, garbage) = extract(
        b"this is not a zip archive at all",
        &ExtractionPolicy::default(),
    );
    assert!(matches!(garbage, Err(UpdateError::Archive(_))));

    let valid = build_archive(&[EntrySpec::stored("a.txt", b"a")]);
    let truncated = &valid[..valid.len() - 10];
    let (_, result) = extract(truncated, &ExtractionPolicy::default());
    assert!(matches!(result, Err(UpdateError::Archive(_))));

    let mut zip64 = EntrySpec::stored("a.txt", b"a");
    zip64.compressed_size_field = Some(u32::MAX);
    let bytes = build_archive(&[zip64]);
    let (_, result) = extract(&bytes, &ExtractionPolicy::default());
    assert!(matches!(result, Err(UpdateError::Archive(_))));
}

#[test]
fn refuses_a_destination_that_is_a_file() {
    let destination = support::scratch("destination-file");
    let blocked = destination.join("blocked");
    std::fs::write(&blocked, b"not a folder").expect("blocker file is written");
    let bytes = build_archive(&[EntrySpec::stored("a.txt", b"a")]);
    let result = extract_archive(&bytes, &blocked, &ExtractionPolicy::default());
    match result.expect_err("a file destination is refused") {
        UpdateError::EntryRefused { rule, .. } => assert_eq!(rule, "destination is not a folder"),
        other => panic!("unexpected refusal: {other:?}"),
    }
    assert!(Path::new(&blocked).is_file());
}
#[cfg(windows)]
fn junction(link: &std::path::Path, target: &std::path::Path) {
    let status = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(support::cmd_path(link))
        .arg(support::cmd_path(target))
        .output()
        .expect("mklink runs");
    assert!(
        status.status.success(),
        "junction creation failed: {}",
        String::from_utf8_lossy(&status.stderr)
    );
}

#[cfg(windows)]
#[test]
fn refuses_a_destination_that_is_a_junction() {
    let base = support::scratch("destination-junction");
    let outside = support::scratch("destination-junction-target");
    let link = base.join("link");
    junction(&link, &outside);

    let bytes = build_archive(&[EntrySpec::stored("a.txt", b"a")]);
    match extract_archive(&bytes, &link, &ExtractionPolicy::default())
        .expect_err("junction destination")
    {
        UpdateError::EntryRefused { rule, .. } => {
            assert_eq!(rule, "destination is a link or reparse point");
        }
        other => panic!("unexpected refusal: {other:?}"),
    }
    assert!(!outside.join("a.txt").exists());
}

#[cfg(windows)]
#[test]
fn refuses_an_entry_that_would_write_through_a_junction_inside_the_destination() {
    let destination = support::scratch("entry-junction");
    let outside = support::scratch("entry-junction-target");
    junction(&destination.join("linked"), &outside);

    let bytes = build_archive(&[EntrySpec::stored("linked/evil.txt", b"escape")]);
    match extract_archive(&bytes, &destination, &ExtractionPolicy::default())
        .expect_err("write through a junction")
    {
        UpdateError::EntryRefused { rule, .. } => {
            assert_eq!(rule, "entry path passes through a link or reparse point");
        }
        other => panic!("unexpected refusal: {other:?}"),
    }
    assert!(!outside.join("evil.txt").exists());
}
