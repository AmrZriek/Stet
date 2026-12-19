//! Fixtures shared by this crate's integration tests.
//!
//! The ZIP writer is deliberately small and explicit: a test builds exactly the
//! bytes its refusal depends on, including a lying size field or a Unix symlink
//! mode. The deflate fixtures were produced with .NET's
//! `System.IO.Compression.DeflateStream` (raw deflate) and are embedded so the
//! tests need no compression dependency and no network.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use stet_v2_update::archive::crc32;
use stet_v2_update::manifest::{MANIFEST_FILE_NAME, PayloadManifest};
use stet_v2_update::version::Version;

static SCRATCH_COUNTER: AtomicU64 = AtomicU64::new(0);

#[cfg(windows)]
pub fn cmd_path(path: &Path) -> String {
    // Cargo can embed a relative `--target-dir` with mixed separators in
    // `CARGO_TARGET_TMPDIR`; `cmd /c mklink` treats forward slashes as switches.
    path.to_string_lossy().replace('/', "\\")
}

/// A fresh, unique scratch folder under cargo's target temp folder.
pub fn scratch(label: &str) -> PathBuf {
    let counter = SCRATCH_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("stet-v2-update-tests");
    let path = root.join(format!("{label}-{}-{counter}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&path).expect("scratch folder is created");
    path
}

/// Decode a hex fixture into bytes.
pub fn hex(text: &str) -> Vec<u8> {
    let compact: Vec<u8> = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        b'A'..=b'F' => byte - b'A' + 10,
        _ => panic!("invalid hex digit in fixture"),
    };
    compact
        .chunks(2)
        .map(|pair| (digit(pair[0]) << 4) | digit(pair[1]))
        .collect()
}

/// .NET `DeflateStream` over "Stet staging smoke test." (24 bytes, 26 deflated).
pub const SHORT_DEFLATED: &str = "0b2e492d51282e494ccfcc4b5728cecdcf4e5528492d2ed10300";
/// Plaintext behind [`SHORT_DEFLATED`].
pub const SHORT_TEXT: &[u8] = b"Stet staging smoke test.";

/// Plaintext behind [`PROSE_BOMB_DEFLATED`]: 520 bytes, repeated five times.
pub const PROSE_BOMB: &str = "The staged update is verified before the version pointer moves and the previous version stays runnable. \
    The staged update is verified before the version pointer moves and the previous version stays runnable. \
    The staged update is verified before the version pointer moves and the previous version stays runnable. \
    The staged update is verified before the version pointer moves and the previous version stays runnable. \
    The staged update is verified before the version pointer moves and the previous version stays runnable. ";

/// .NET `DeflateStream` over [`PROSE_BOMB`] (520 bytes, 91 deflated).
pub const PROSE_BOMB_DEFLATED: &str = "ed90c109c3400c045bd90a528d1b90b9b52d88a543d21da4fb903c5c831ffeee0c0cec721059b2b361f42645686232745336acdc3c883af8db52ddd05dad18387d3221d6feb407a7fac84bcb924f228699ac6fbeb03c1dbdf36f5f";

/// One entry a test wants in the crafted archive.
#[derive(Clone)]
pub struct EntrySpec {
    pub name: Vec<u8>,
    pub method: u16,
    pub flags: u16,
    pub crc: u32,
    pub compressed: Vec<u8>,
    pub declared_uncompressed: u32,
    /// Override the compressed-size field (to craft a lying or ZIP64 entry).
    pub compressed_size_field: Option<u32>,
    pub central_extra: Vec<u8>,
    pub local_extra: Vec<u8>,
    pub external_attributes: u32,
    /// "Made by" host: 0x0014 is DOS, 0x0314 is Unix.
    pub made_by: u16,
}

impl EntrySpec {
    /// A stored entry whose declared sizes and CRC are internally consistent.
    pub fn stored(name: &str, data: &[u8]) -> Self {
        Self {
            name: name.as_bytes().to_vec(),
            method: 0,
            flags: 0,
            crc: crc32(data),
            compressed: data.to_vec(),
            declared_uncompressed: data.len() as u32,
            compressed_size_field: None,
            central_extra: Vec::new(),
            local_extra: Vec::new(),
            external_attributes: 0,
            made_by: 0x0014,
        }
    }

    /// A deflate entry with a correct CRC and declared size.
    pub fn deflate(name: &str, compressed: &[u8], plaintext: &[u8]) -> Self {
        Self {
            name: name.as_bytes().to_vec(),
            method: 8,
            flags: 0,
            crc: crc32(plaintext),
            compressed: compressed.to_vec(),
            declared_uncompressed: plaintext.len() as u32,
            compressed_size_field: None,
            central_extra: Vec::new(),
            local_extra: Vec::new(),
            external_attributes: 0,
            made_by: 0x0014,
        }
    }

    /// Mark the entry as a Unix symbolic link.
    pub fn into_symlink(mut self) -> Self {
        self.made_by = 0x0314;
        self.external_attributes = 0o120777 << 16;
        self
    }

    /// Mark the entry as a Unix directory.
    pub fn into_directory(mut self) -> Self {
        self.made_by = 0x0314;
        self.external_attributes = 0o040755 << 16;
        self
    }
}

/// Build the bytes of a real ZIP archive from the given entries.
pub fn build_archive(entries: &[EntrySpec]) -> Vec<u8> {
    const LOCAL_SIGNATURE: u32 = 0x0403_4b50;
    const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
    const EOCD_SIGNATURE: u32 = 0x0605_4b50;

    let mut out = Vec::new();
    let mut central = Vec::new();
    for entry in entries {
        let local_offset = out.len() as u32;
        let declared_size = entry
            .compressed_size_field
            .unwrap_or(entry.compressed.len() as u32);
        out.extend_from_slice(&LOCAL_SIGNATURE.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&entry.flags.to_le_bytes());
        out.extend_from_slice(&entry.method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // modification time
        out.extend_from_slice(&0u16.to_le_bytes()); // modification date
        out.extend_from_slice(&entry.crc.to_le_bytes());
        out.extend_from_slice(&declared_size.to_le_bytes());
        out.extend_from_slice(&entry.declared_uncompressed.to_le_bytes());
        out.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entry.local_extra.len() as u16).to_le_bytes());
        out.extend_from_slice(&entry.name);
        out.extend_from_slice(&entry.local_extra);
        out.extend_from_slice(&entry.compressed);

        central.extend_from_slice(&CENTRAL_SIGNATURE.to_le_bytes());
        central.extend_from_slice(&entry.made_by.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&entry.flags.to_le_bytes());
        central.extend_from_slice(&entry.method.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&entry.crc.to_le_bytes());
        central.extend_from_slice(&declared_size.to_le_bytes());
        central.extend_from_slice(&entry.declared_uncompressed.to_le_bytes());
        central.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
        central.extend_from_slice(&(entry.central_extra.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // comment length
        central.extend_from_slice(&0u16.to_le_bytes()); // disk number start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attributes
        central.extend_from_slice(&entry.external_attributes.to_le_bytes());
        central.extend_from_slice(&local_offset.to_le_bytes());
        central.extend_from_slice(&entry.name);
        central.extend_from_slice(&entry.central_extra);
    }
    let central_offset = out.len() as u32;
    let central_size = central.len() as u32;
    out.extend_from_slice(&central);
    let count = entries.len() as u16;
    out.extend_from_slice(&EOCD_SIGNATURE.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Build a payload folder holding `files` plus a manifest, then return an archive
/// of the whole payload. Stored entries keep the bytes identical, so the digests the
/// manifest publishes describe the extracted payload exactly.
pub fn payload_archive(version: &str, files: &[(&str, &[u8])]) -> Vec<u8> {
    let folder = scratch("payload");
    for (name, data) in files {
        let path = folder.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("payload folder is created");
        }
        std::fs::write(&path, data).expect("payload file is written");
    }
    let manifest =
        PayloadManifest::generate(&folder, Version::parse(version).expect("version fixture"))
            .expect("manifest generates");
    let manifest_text = manifest.render();
    std::fs::write(folder.join(MANIFEST_FILE_NAME), &manifest_text)
        .expect("manifest file is written");

    let mut entries: Vec<EntrySpec> = files
        .iter()
        .map(|(name, data)| EntrySpec::stored(name, data))
        .collect();
    entries.push(EntrySpec::stored(
        MANIFEST_FILE_NAME,
        manifest_text.as_bytes(),
    ));
    build_archive(&entries)
}

/// The manifest text [`payload_archive`] would publish for `files`.
pub fn payload_manifest_text(version: &str, files: &[(&str, &[u8])]) -> String {
    let folder = scratch("payload-manifest");
    for (name, data) in files {
        let path = folder.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("payload folder is created");
        }
        std::fs::write(&path, data).expect("payload file is written");
    }
    PayloadManifest::generate(&folder, Version::parse(version).expect("version fixture"))
        .expect("manifest generates")
        .render()
}
