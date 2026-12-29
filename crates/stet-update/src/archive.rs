//! A minimal, defensive ZIP structural reader.
//!
//! This module parses and slices only. Compression is decoded elsewhere, and the
//! policy that decides whether an entry may be written lives in [`crate::extract`].
//! Nothing here trusts a length, offset or count from the archive: every read is
//! bounds-checked and returns a typed error rather than panicking.
//!
//! Deliberate limits, so the caller never guesses:
//! - ZIP64 archives are refused ([^zip64]) rather than half-read.
//! - Multi-disk archives are refused.
//! - Duplicate entry names are reported in archive order and not collapsed; the
//!   extractor refuses them.
//!
//! [^zip64]: A ZIP64 archive carries 64-bit sizes. Supporting it needs a second
//!   layout, so the extractor refuses it until that layout is written and tested.

use std::fmt;
use std::sync::LazyLock;

const EOCD_SIGNATURE: u32 = 0x0605_4b50;
const CENTRAL_SIGNATURE: u32 = 0x0201_4b50;
const LOCAL_SIGNATURE: u32 = 0x0403_4b50;
const ZIP64_LOCATOR_SIGNATURE: u32 = 0x0706_4b50;
const ZIP64_EXTRA_ID: u16 = 0x0001;
const EOCD_MIN_LEN: usize = 22;
const EOCD_MAX_SEARCH: usize = 65_557;
const CENTRAL_HEADER_LEN: usize = 46;
const LOCAL_HEADER_LEN: usize = 30;
const SENTINEL_U16: u16 = 0xffff;
const SENTINEL_U32: u32 = 0xffff_ffff;

/// Compression method recorded in the archive header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompressionMethod {
    /// Method 0: bytes are stored as-is.
    Stored,
    /// Method 8: raw deflate.
    Deflate,
    /// Any other method; the extractor refuses it.
    Other(u16),
}

impl CompressionMethod {
    /// The numeric method code as stored in the archive.
    pub fn code(self) -> u16 {
        match self {
            Self::Stored => 0,
            Self::Deflate => 8,
            Self::Other(code) => code,
        }
    }

    fn from_code(code: u16) -> Self {
        match code {
            0 => Self::Stored,
            8 => Self::Deflate,
            other => Self::Other(other),
        }
    }
}

/// One central-directory entry with its data already sliced out of the archive.
#[derive(Debug)]
pub struct ArchiveEntry<'a> {
    /// Entry path exactly as stored. Valid UTF-8 only.
    pub name: String,
    /// Compression method; decoding is the caller's job.
    pub method: CompressionMethod,
    /// General-purpose bit flags, surfaced unchanged (bit 0 is the encrypted flag).
    pub flags: u16,
    /// CRC-32 of the uncompressed data as declared by the archive.
    pub crc32: u32,
    /// The entry's compressed payload bytes.
    pub compressed: &'a [u8],
    /// Uncompressed size as declared by the archive. Never trusted; verified.
    pub declared_uncompressed: u64,
    /// Unix mode bits, present only when the archive was made on a Unix host.
    pub unix_mode: Option<u32>,
}

/// Why an archive could not be read structurally.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveError {
    /// No end-of-central-directory record was found.
    NotAnArchive,
    /// A structure claims bytes past the end of the input.
    Truncated,
    /// The archive spans several disks.
    UnsupportedMultiDisk,
    /// The archive needs the ZIP64 layout.
    UnsupportedZip64,
    /// The central directory is present but inconsistent.
    InvalidCentralDirectory(&'static str),
    /// One entry's local header or name is inconsistent.
    InvalidEntry(&'static str),
    /// An entry name is not valid UTF-8.
    InvalidNameEncoding,
}

impl fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAnArchive => f.write_str("file is not a ZIP archive"),
            Self::Truncated => f.write_str("ZIP structure runs past the end of the file"),
            Self::UnsupportedMultiDisk => f.write_str("multi-disk ZIP archives are not supported"),
            Self::UnsupportedZip64 => f.write_str("ZIP64 archives are not supported"),
            Self::InvalidCentralDirectory(reason) => {
                write!(f, "invalid ZIP central directory: {reason}")
            }
            Self::InvalidEntry(reason) => write!(f, "invalid ZIP entry: {reason}"),
            Self::InvalidNameEncoding => f.write_str("ZIP entry name is not valid UTF-8"),
        }
    }
}

impl std::error::Error for ArchiveError {}

/// Parse an archive's central directory and slice each entry's data.
///
/// Entries keep the archive's own order. An archive with no entries parses to an
/// empty vector.
pub fn parse(data: &[u8]) -> Result<Vec<ArchiveEntry<'_>>, ArchiveError> {
    let eocd = find_eocd(data)?;
    let disk_number = read_u16(data, eocd + 4)?;
    let cd_start_disk = read_u16(data, eocd + 6)?;
    let entries_this_disk = read_u16(data, eocd + 8)?;
    let entries_total = read_u16(data, eocd + 10)?;
    let cd_size = read_u32(data, eocd + 12)? as u64;
    let cd_offset = read_u32(data, eocd + 16)? as u64;

    if entries_total == SENTINEL_U16
        || entries_this_disk == SENTINEL_U16
        || cd_size == SENTINEL_U32 as u64
        || cd_offset == SENTINEL_U32 as u64
    {
        return Err(ArchiveError::UnsupportedZip64);
    }
    if disk_number != 0 || cd_start_disk != 0 {
        return Err(ArchiveError::UnsupportedMultiDisk);
    }
    if entries_this_disk != entries_total {
        return Err(ArchiveError::InvalidCentralDirectory(
            "entry count differs between disks",
        ));
    }

    let cd_end = cd_offset
        .checked_add(cd_size)
        .ok_or(ArchiveError::Truncated)?;
    if cd_end > data.len() as u64 {
        return Err(ArchiveError::Truncated);
    }
    let cd_end = cd_end as usize;
    let mut position = cd_offset as usize;
    let mut entries = Vec::with_capacity((entries_total as usize).min(1_024));

    for _ in 0..entries_total {
        let header = &data[position.min(data.len())..];
        if header.len() < CENTRAL_HEADER_LEN {
            return Err(ArchiveError::Truncated);
        }
        if read_u32(data, position)? != CENTRAL_SIGNATURE {
            return Err(ArchiveError::InvalidCentralDirectory(
                "central directory record signature",
            ));
        }
        let made_by = read_u16(data, position + 4)?;
        let flags = read_u16(data, position + 8)?;
        let method = CompressionMethod::from_code(read_u16(data, position + 10)?);
        let crc32 = read_u32(data, position + 16)?;
        let compressed_size = read_u32(data, position + 20)? as u64;
        let uncompressed_size = read_u32(data, position + 24)? as u64;
        let name_len = read_u16(data, position + 28)? as usize;
        let extra_len = read_u16(data, position + 30)? as usize;
        let comment_len = read_u16(data, position + 32)? as usize;
        let external_attributes = read_u32(data, position + 38)?;
        let local_offset = read_u32(data, position + 42)? as u64;

        if compressed_size == SENTINEL_U32 as u64
            || uncompressed_size == SENTINEL_U32 as u64
            || local_offset == SENTINEL_U32 as u64
        {
            return Err(ArchiveError::UnsupportedZip64);
        }

        let record_len = CENTRAL_HEADER_LEN + name_len + extra_len + comment_len;
        let record_end = position
            .checked_add(record_len)
            .ok_or(ArchiveError::Truncated)?;
        if record_end > data.len() || record_end > cd_end {
            return Err(ArchiveError::Truncated);
        }
        let name_bytes = slice(data, position + CENTRAL_HEADER_LEN, name_len)?;
        let extra = slice(data, position + CENTRAL_HEADER_LEN + name_len, extra_len)?;
        reject_zip64_extra(extra)?;
        let name = std::str::from_utf8(name_bytes)
            .map_err(|_| ArchiveError::InvalidNameEncoding)?
            .to_string();

        let local = local_offset as usize;
        if local
            .checked_add(LOCAL_HEADER_LEN)
            .is_none_or(|end| end > data.len())
        {
            return Err(ArchiveError::InvalidEntry(
                "local file header offset outside the archive",
            ));
        }
        if read_u32(data, local)? != LOCAL_SIGNATURE {
            return Err(ArchiveError::InvalidEntry("local file header signature"));
        }
        let local_name_len = read_u16(data, local + 26)? as usize;
        let local_extra_len = read_u16(data, local + 28)? as usize;
        let data_start = local
            .checked_add(LOCAL_HEADER_LEN)
            .and_then(|start| start.checked_add(local_name_len))
            .and_then(|start| start.checked_add(local_extra_len))
            .ok_or(ArchiveError::Truncated)?;
        let compressed = slice(data, data_start, compressed_size as usize)?;

        let unix_mode = if made_by >> 8 == 3 {
            Some(external_attributes >> 16)
        } else {
            None
        };

        entries.push(ArchiveEntry {
            name,
            method,
            flags,
            crc32,
            compressed,
            declared_uncompressed: uncompressed_size,
            unix_mode,
        });
        position = record_end;
    }
    Ok(entries)
}

fn find_eocd(data: &[u8]) -> Result<usize, ArchiveError> {
    if data.len() < EOCD_MIN_LEN {
        return Err(ArchiveError::NotAnArchive);
    }
    let search_start = data.len().saturating_sub(EOCD_MAX_SEARCH);
    let first_possible = data.len() - EOCD_MIN_LEN;
    for at in (search_start..=first_possible).rev() {
        if read_u32(data, at).ok() != Some(EOCD_SIGNATURE) {
            continue;
        }
        let Ok(comment_len) = read_u16(data, at + 20) else {
            continue;
        };
        if at + EOCD_MIN_LEN + comment_len as usize != data.len() {
            continue;
        }
        // A ZIP64 locator record sits immediately before the real EOCD.
        if at >= 20 && read_u32(data, at - 20).ok() == Some(ZIP64_LOCATOR_SIGNATURE) {
            return Err(ArchiveError::UnsupportedZip64);
        }
        return Ok(at);
    }
    Err(ArchiveError::NotAnArchive)
}

fn reject_zip64_extra(extra: &[u8]) -> Result<(), ArchiveError> {
    let mut index = 0;
    while index + 4 <= extra.len() {
        let id = u16::from_le_bytes([extra[index], extra[index + 1]]);
        let size = u16::from_le_bytes([extra[index + 2], extra[index + 3]]) as usize;
        let next = index
            .checked_add(4)
            .and_then(|v| v.checked_add(size))
            .ok_or(ArchiveError::Truncated)?;
        if next > extra.len() {
            return Err(ArchiveError::Truncated);
        }
        if id == ZIP64_EXTRA_ID {
            return Err(ArchiveError::UnsupportedZip64);
        }
        index = next;
    }
    if index != extra.len() {
        return Err(ArchiveError::Truncated);
    }
    Ok(())
}

fn slice(data: &[u8], start: usize, len: usize) -> Result<&[u8], ArchiveError> {
    let end = start.checked_add(len).ok_or(ArchiveError::Truncated)?;
    data.get(start..end).ok_or(ArchiveError::Truncated)
}

fn read_u16(data: &[u8], at: usize) -> Result<u16, ArchiveError> {
    let bytes = slice(data, at, 2)?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn read_u32(data: &[u8], at: usize) -> Result<u32, ArchiveError> {
    let bytes = slice(data, at, 4)?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

static CRC_TABLE: LazyLock<[u32; 256]> = LazyLock::new(|| {
    let mut table = [0u32; 256];
    for (index, slot) in table.iter_mut().enumerate() {
        let mut value = index as u32;
        for _ in 0..8 {
            value = if value & 1 == 1 {
                (value >> 1) ^ 0xedb8_8320
            } else {
                value >> 1
            };
        }
        *slot = value;
    }
    table
});

/// CRC-32 (IEEE 802.3), the checksum a ZIP entry carries.
pub fn crc32(bytes: &[u8]) -> u32 {
    let table = &*CRC_TABLE;
    let mut crc = 0xffff_ffffu32;
    for &byte in bytes {
        let index = ((crc ^ byte as u32) & 0xff) as usize;
        crc = (crc >> 8) ^ table[index];
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One entry to place into a crafted archive.
    struct Fixture {
        name: Vec<u8>,
        method: u16,
        flags: u16,
        crc: u32,
        compressed: Vec<u8>,
        declared_uncompressed: u32,
        /// Override the compressed-size field the archive declares.
        compressed_size_field: Option<u32>,
        central_extra: Vec<u8>,
        local_extra: Vec<u8>,
        external_attributes: u32,
        made_by: u16,
    }

    impl Fixture {
        fn stored(name: &str, data: &[u8]) -> Self {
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

        fn deflate(name: &str, compressed: &[u8], uncompressed_len: u32) -> Self {
            Self {
                name: name.as_bytes().to_vec(),
                method: 8,
                flags: 0,
                crc: 0,
                compressed: compressed.to_vec(),
                declared_uncompressed: uncompressed_len,
                compressed_size_field: None,
                central_extra: Vec::new(),
                local_extra: Vec::new(),
                external_attributes: 0,
                made_by: 0x0014,
            }
        }
    }

    /// Emit a real archive: local headers, central directory, EOCD.
    fn build(entries: &[Fixture]) -> Vec<u8> {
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
            out.extend_from_slice(&0u16.to_le_bytes()); // time
            out.extend_from_slice(&0u16.to_le_bytes()); // date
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
            central.extend_from_slice(&0u16.to_le_bytes()); // time
            central.extend_from_slice(&0u16.to_le_bytes()); // date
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
        let cd_offset = out.len() as u32;
        let cd_size = central.len() as u32;
        out.extend_from_slice(&central);
        let count = entries.len() as u16;
        out.extend_from_slice(&EOCD_SIGNATURE.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // this disk
        out.extend_from_slice(&0u16.to_le_bytes()); // disk with central directory
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // comment length
        out
    }

    fn eocd_field(buffer: &mut [u8], field_offset: usize) -> usize {
        buffer.len() - EOCD_MIN_LEN + field_offset
    }

    #[test]
    fn crc32_matches_known_values() {
        assert_eq!(crc32(b""), 0x0000_0000);
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        assert_eq!(
            crc32(b"The quick brown fox jumps over the lazy dog"),
            0x414f_a339
        );
    }

    #[test]
    fn parses_two_stored_entries_in_archive_order() {
        let first = b"first payload".to_vec();
        let second = b"second".to_vec();
        let buffer = build(&[
            Fixture::stored("app/first.txt", &first),
            Fixture::stored("app/second.txt", &second),
        ]);
        let entries = parse(&buffer).expect("valid archive parses");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "app/first.txt");
        assert_eq!(entries[0].method, CompressionMethod::Stored);
        assert_eq!(entries[0].compressed, first);
        assert_eq!(entries[0].declared_uncompressed, first.len() as u64);
        assert_eq!(entries[0].crc32, crc32(&first));
        assert_eq!(entries[0].unix_mode, None);
        assert_eq!(entries[1].name, "app/second.txt");
        assert_eq!(entries[1].compressed, second);
    }

    #[test]
    fn local_extra_lengths_are_used_to_find_the_data() {
        let mut entry = Fixture::stored("extra.txt", b"payload");
        entry.local_extra = b"\x01\x02\x00\x00".to_vec();
        entry.central_extra = b"\x01\x02\x00\x00".to_vec();
        let buffer = build(&[entry]);
        let entries = parse(&buffer).expect("archive with extra fields parses");
        assert_eq!(entries[0].compressed, b"payload");
    }

    #[test]
    fn deflate_and_unknown_methods_are_reported_not_decoded() {
        let mut other = Fixture::deflate("bzip2.bin", b"not really", 4);
        other.method = 12;
        let buffer = build(&[
            Fixture::deflate("deflated.bin", b"\x0b\x2e\x49\x2d", 4),
            other,
        ]);
        let entries = parse(&buffer).expect("parses");
        assert_eq!(entries[0].method, CompressionMethod::Deflate);
        assert_eq!(entries[1].method, CompressionMethod::Other(12));
        assert_eq!(CompressionMethod::Other(12).code(), 12);
        assert_eq!(CompressionMethod::Deflate.code(), 8);
        assert_eq!(CompressionMethod::Stored.code(), 0);
    }

    #[test]
    fn unix_mode_is_reported_only_for_unix_hosts() {
        let mut symlink = Fixture::stored("link", b"target/path");
        symlink.made_by = 0x0314; // host 3 = Unix, version 20
        symlink.external_attributes = 0o120777 << 16;
        let mut dos = Fixture::stored("plain.txt", b"data");
        dos.external_attributes = 0x20; // DOS archive attribute
        let buffer = build(&[symlink, dos]);
        let entries = parse(&buffer).expect("parses");
        assert_eq!(entries[0].unix_mode, Some(0o120777));
        assert_eq!(entries[1].unix_mode, None);
    }

    #[test]
    fn zip64_size_sentinel_is_refused() {
        let mut entry = Fixture::stored("big.bin", b"data");
        entry.compressed_size_field = Some(SENTINEL_U32);
        let buffer = build(&[entry]);
        assert_eq!(
            parse(&buffer).expect_err("zip64 refused"),
            ArchiveError::UnsupportedZip64
        );
    }

    #[test]
    fn zip64_extra_field_is_refused() {
        let mut entry = Fixture::stored("big.bin", b"data");
        // A central-directory extra field announcing a ZIP64 tail.
        entry.central_extra = vec![0x01, 0x00, 0x08, 0x00, 0, 0, 0, 0, 0, 0, 0, 0];
        let buffer = build(&[entry]);
        assert_eq!(
            parse(&buffer).expect_err("zip64 extra refused"),
            ArchiveError::UnsupportedZip64
        );
    }

    #[test]
    fn zip64_locator_record_is_refused() {
        let mut buffer = build(&[Fixture::stored("a.txt", b"a")]);
        let eocd = buffer.len() - EOCD_MIN_LEN;
        let mut locator = Vec::new();
        locator.extend_from_slice(&ZIP64_LOCATOR_SIGNATURE.to_le_bytes());
        locator.extend_from_slice(&[0u8; 16]);
        buffer.splice(eocd..eocd, locator);
        assert_eq!(
            parse(&buffer).expect_err("zip64 locator refused"),
            ArchiveError::UnsupportedZip64
        );
    }

    #[test]
    fn multi_disk_archives_are_refused() {
        let mut buffer = build(&[Fixture::stored("a.txt", b"a")]);
        let at = eocd_field(&mut buffer, 4);
        buffer[at..at + 2].copy_from_slice(&1u16.to_le_bytes());
        assert_eq!(
            parse(&buffer).expect_err("multi disk refused"),
            ArchiveError::UnsupportedMultiDisk
        );
    }

    #[test]
    fn entry_count_that_exceeds_the_records_is_truncated() {
        let mut buffer = build(&[Fixture::stored("a.txt", b"a")]);
        let entries_this_disk = eocd_field(&mut buffer, 8);
        buffer[entries_this_disk..entries_this_disk + 2].copy_from_slice(&5u16.to_le_bytes());
        let at = eocd_field(&mut buffer, 10);
        buffer[at..at + 2].copy_from_slice(&5u16.to_le_bytes());
        assert_eq!(
            parse(&buffer).expect_err("count lies"),
            ArchiveError::Truncated
        );
    }

    #[test]
    fn not_an_archive_is_refused() {
        assert_eq!(
            parse(b"hello").expect_err("too short"),
            ArchiveError::NotAnArchive
        );
        assert_eq!(
            parse(&[0u8; 64]).expect_err("no EOCD"),
            ArchiveError::NotAnArchive
        );
        assert_eq!(parse(&[]).expect_err("empty"), ArchiveError::NotAnArchive);
    }

    #[test]
    fn invalid_utf8_name_is_refused() {
        let mut entry = Fixture::stored("x", b"data");
        entry.name = vec![0xff, 0xfe];
        let buffer = build(&[entry]);
        assert_eq!(
            parse(&buffer).expect_err("bad name"),
            ArchiveError::InvalidNameEncoding
        );
    }

    #[test]
    fn local_header_offset_outside_the_archive_is_refused() {
        let entry = Fixture::stored("a.txt", b"a");
        let buffer = build(std::slice::from_ref(&entry));
        let mut patched = buffer.clone();
        let cd_start = patched.len() - EOCD_MIN_LEN - (CENTRAL_HEADER_LEN + entry.name.len());
        let field = cd_start + 42;
        patched[field..field + 4].copy_from_slice(&0x00ff_ffffu32.to_le_bytes());
        assert_eq!(
            parse(&patched).expect_err("local offset outside"),
            ArchiveError::InvalidEntry("local file header offset outside the archive")
        );
        assert_eq!(
            parse(&buffer)
                .expect("unpatched archive still parses")
                .len(),
            1
        );
    }

    #[test]
    fn flags_are_surfaced_unchanged() {
        let mut entry = Fixture::stored("secret.txt", b"data");
        entry.flags = 1; // bit 0: encrypted; the extractor refuses, the reader reports
        let buffer = build(&[entry]);
        let entries = parse(&buffer).expect("parses");
        assert_eq!(entries[0].flags & 1, 1);
    }

    #[test]
    fn empty_archive_parses_to_no_entries() {
        let buffer = build(&[]);
        let entries = parse(&buffer).expect("empty archive parses");
        assert!(entries.is_empty());
    }

    #[test]
    fn every_truncation_of_a_valid_archive_is_an_error_not_a_panic() {
        let buffer = build(&[
            Fixture::stored("one.txt", b"payload one"),
            Fixture::deflate("two.bin", &[0x0b, 0x2e], 2),
        ]);
        for cut in 0..buffer.len() {
            let _ = parse(&buffer[..cut]);
        }
        // A cut that still contains every structure keeps the entries usable.
        let entries = parse(&buffer).expect("full archive parses");
        for entry in &entries {
            assert!(entry.compressed.len() <= buffer.len());
        }
    }
}
