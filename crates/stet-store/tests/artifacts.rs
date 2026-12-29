//! Contract tests for streamed artifact ingestion and no-replace publication.
//!
//! Every case uses an owned scratch directory. Fixtures are left in place; no
//! test reads or writes a user profile or any live system location.

mod common;

use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};
use stet_v2_store::artifacts::{ArtifactError, ArtifactSink};

use common::temp_root;

fn sha256_hex(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

type ProbeResults = Arc<Mutex<Vec<(&'static str, io::Result<()>)>>>;

fn payload(length: usize) -> Vec<u8> {
    (0..length).map(|index| (index % 251) as u8).collect()
}

fn managed(label: &str) -> PathBuf {
    let root = temp_root(label);
    fs::create_dir_all(&root).unwrap();
    root
}

fn partials(directory: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().contains(".stet-partial-"))
        })
        .collect();
    found.sort();
    found
}

fn only_partial(directory: &Path) -> PathBuf {
    let found = partials(directory);
    assert_eq!(found.len(), 1, "exactly one partial should be retained");
    found.into_iter().next().unwrap()
}

/// A source that yields at most `chunk` bytes per read.
struct Chunked<'a> {
    data: &'a [u8],
    offset: usize,
    chunk: usize,
}

impl Read for Chunked<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self
            .chunk
            .min(buffer.len())
            .min(self.data.len() - self.offset);
        buffer[..count].copy_from_slice(&self.data[self.offset..self.offset + count]);
        self.offset += count;
        Ok(count)
    }
}

/// A source that raises cancellation once the requested prefix is delivered.
struct CancelAfter<'a> {
    data: &'a [u8],
    offset: usize,
    chunk: usize,
    cancel_at: usize,
    cancelled: Arc<AtomicBool>,
}

impl Read for CancelAfter<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.offset >= self.cancel_at {
            self.cancelled.store(true, Ordering::SeqCst);
            return Ok(0);
        }
        let end = (self.offset + self.chunk)
            .min(self.data.len())
            .min(self.cancel_at);
        let count = end - self.offset;
        buffer[..count].copy_from_slice(&self.data[self.offset..end]);
        self.offset = end;
        if self.offset >= self.cancel_at {
            self.cancelled.store(true, Ordering::SeqCst);
        }
        Ok(count)
    }
}

/// Inserts a competing final file when the source reaches end of stream, after
/// the sink has already read and hashed everything.
struct InsertAtEof<'a> {
    data: &'a [u8],
    offset: usize,
    target: PathBuf,
    competitor: &'a [u8],
    inserted: bool,
}

impl Read for InsertAtEof<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.offset < self.data.len() {
            let count = buffer.len().min(self.data.len() - self.offset);
            buffer[..count].copy_from_slice(&self.data[self.offset..self.offset + count]);
            self.offset += count;
            return Ok(count);
        }
        if !self.inserted {
            fs::write(&self.target, self.competitor).unwrap();
            self.inserted = true;
        }
        Ok(0)
    }
}

/// Returns a fixed prefix, then a permission error.
struct FailAfter<'a> {
    data: &'a [u8],
    offset: usize,
    chunk: usize,
}

impl Read for FailAfter<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.offset >= self.data.len() {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"));
        }
        let count = self
            .chunk
            .min(buffer.len())
            .min(self.data.len() - self.offset);
        buffer[..count].copy_from_slice(&self.data[self.offset..self.offset + count]);
        self.offset += count;
        Ok(count)
    }
}

/// Attempts to rename the managed directory on the first read and records the
/// operating system's answer.
struct RenameDuringRead<'a> {
    data: &'a [u8],
    offset: usize,
    from: PathBuf,
    to: PathBuf,
    outcome: Arc<Mutex<Option<io::Result<()>>>>,
    attempted: bool,
}

impl Read for RenameDuringRead<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if !self.attempted {
            self.attempted = true;
            let outcome = fs::rename(&self.from, &self.to);
            *self.outcome.lock().unwrap() = Some(outcome);
        }
        let count = buffer.len().min(self.data.len() - self.offset);
        buffer[..count].copy_from_slice(&self.data[self.offset..self.offset + count]);
        self.offset += count;
        Ok(count)
    }
}

/// Runs a probe once on the first read, while all guards are held.
struct ProbeDuringRead<'a, F> {
    data: &'a [u8],
    offset: usize,
    probe: F,
}

impl<F: FnMut()> Read for ProbeDuringRead<'_, F> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.offset == 0 {
            (self.probe)();
        }
        let count = buffer.len().min(self.data.len() - self.offset);
        buffer[..count].copy_from_slice(&self.data[self.offset..self.offset + count]);
        self.offset += count;
        Ok(count)
    }
}

#[test]
fn verified_stream_is_published_exactly() {
    let root = managed("artifact-success");
    let bytes = payload(150_000);
    let expected = sha256_hex(&bytes);
    let sink = ArtifactSink::new(&root);
    let mut source = Chunked {
        data: &bytes,
        offset: 0,
        chunk: 7_919,
    };

    let receipt = sink
        .receive(
            "model.gguf",
            &expected,
            bytes.len() as u64,
            &mut source,
            &|| false,
        )
        .unwrap();

    assert_eq!(receipt.path, root.join("model.gguf"));
    assert_eq!(receipt.bytes, bytes.len() as u64);
    assert_eq!(receipt.sha256, expected);
    assert_eq!(fs::read(&receipt.path).unwrap(), bytes);
    assert!(
        partials(&root).is_empty(),
        "successful publish leaves no partial"
    );
}

#[test]
fn changed_hash_keeps_partial_and_never_publishes() {
    let root = managed("artifact-hash-mismatch");
    let bytes = payload(4096);
    let sink = ArtifactSink::new(&root);
    let mut source = Chunked {
        data: &bytes,
        offset: 0,
        chunk: 333,
    };

    let error = sink
        .receive(
            "model.gguf",
            &sha256_hex(b"different"),
            bytes.len() as u64,
            &mut source,
            &|| false,
        )
        .unwrap_err();

    match error {
        ArtifactError::HashMismatch {
            expected,
            actual,
            partial,
        } => {
            assert_eq!(expected, sha256_hex(b"different"));
            assert_eq!(actual, sha256_hex(&bytes));
            assert_eq!(fs::read(&partial).unwrap(), bytes);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(!root.join("model.gguf").exists());
    assert_eq!(fs::read(only_partial(&root)).unwrap(), bytes);
}

#[test]
fn short_source_keeps_partial() {
    let root = managed("artifact-short");
    let bytes = payload(1000);
    let sink = ArtifactSink::new(&root);
    let mut source = Chunked {
        data: &bytes,
        offset: 0,
        chunk: 64,
    };

    let error = sink
        .receive(
            "model.gguf",
            &sha256_hex(&bytes),
            bytes.len() as u64 + 7,
            &mut source,
            &|| false,
        )
        .unwrap_err();

    match error {
        ArtifactError::LengthMismatch {
            expected,
            actual,
            partial,
            detail,
        } => {
            assert_eq!(expected, bytes.len() as u64 + 7);
            assert_eq!(actual, bytes.len() as u64);
            assert!(detail.contains("ended before"));
            assert_eq!(fs::read(&partial).unwrap(), bytes);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(!root.join("model.gguf").exists());
}

#[test]
fn oversized_source_is_refused_after_one_extra_byte() {
    let root = managed("artifact-oversized");
    let bytes = payload(5000);
    let sink = ArtifactSink::new(&root);
    let mut source = Chunked {
        data: &bytes,
        offset: 0,
        chunk: 512,
    };

    let error = sink
        .receive(
            "model.gguf",
            &sha256_hex(&bytes),
            bytes.len() as u64 - 1,
            &mut source,
            &|| false,
        )
        .unwrap_err();

    match error {
        ArtifactError::LengthMismatch {
            expected,
            actual,
            partial,
            detail,
        } => {
            assert_eq!(expected, bytes.len() as u64 - 1);
            assert_eq!(actual, bytes.len() as u64);
            assert!(detail.contains("more bytes"));
            assert_eq!(fs::metadata(&partial).unwrap().len(), actual);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(!root.join("model.gguf").exists());
}

#[test]
fn cancellation_before_mutation_creates_nothing() {
    let root = managed("artifact-cancel-before");
    let bytes = payload(100);
    let sink = ArtifactSink::new(&root);
    let mut source = Chunked {
        data: &bytes,
        offset: 0,
        chunk: 10,
    };

    let error = sink
        .receive(
            "model.gguf",
            &sha256_hex(&bytes),
            bytes.len() as u64,
            &mut source,
            &|| true,
        )
        .unwrap_err();

    assert!(matches!(error, ArtifactError::Cancelled { partial: None }));
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    assert_eq!(
        source.offset, 0,
        "cancellation is observed before the first read"
    );
}

#[test]
fn cancellation_during_stream_keeps_partial() {
    let root = managed("artifact-cancel-during");
    let bytes = payload(1000);
    let cancelled = Arc::new(AtomicBool::new(false));
    let check = {
        let cancelled = Arc::clone(&cancelled);
        move || cancelled.load(Ordering::SeqCst)
    };
    let sink = ArtifactSink::new(&root);
    let mut source = CancelAfter {
        data: &bytes,
        offset: 0,
        chunk: 100,
        cancel_at: 400,
        cancelled: Arc::clone(&cancelled),
    };

    let error = sink
        .receive(
            "model.gguf",
            &sha256_hex(&bytes),
            bytes.len() as u64,
            &mut source,
            &check,
        )
        .unwrap_err();

    match error {
        ArtifactError::Cancelled {
            partial: Some(partial),
        } => {
            assert_eq!(fs::read(&partial).unwrap(), &bytes[..400]);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(cancelled.load(Ordering::SeqCst));
    assert!(!root.join("model.gguf").exists());
}

#[test]
fn existing_final_is_preserved() {
    let root = managed("artifact-existing");
    let bytes = payload(2048);
    let final_path = root.join("model.gguf");
    fs::write(&final_path, b"original").unwrap();
    let sink = ArtifactSink::new(&root);
    let mut source = Chunked {
        data: &bytes,
        offset: 0,
        chunk: 128,
    };

    let error = sink
        .receive(
            "model.gguf",
            &sha256_hex(&bytes),
            bytes.len() as u64,
            &mut source,
            &|| false,
        )
        .unwrap_err();

    match error {
        ArtifactError::AlreadyExists { path, partial } => {
            assert_eq!(path, final_path);
            assert_eq!(fs::read(&partial).unwrap(), bytes);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert_eq!(fs::read(&final_path).unwrap(), b"original");
}

#[test]
fn concurrent_final_insertion_before_publish_is_preserved() {
    let root = managed("artifact-race");
    let bytes = payload(1024);
    let final_path = root.join("model.gguf");
    let competitor = b"competing writer";
    let sink = ArtifactSink::new(&root);
    let mut source = InsertAtEof {
        data: &bytes,
        offset: 0,
        target: final_path.clone(),
        competitor,
        inserted: false,
    };

    let error = sink
        .receive(
            "model.gguf",
            &sha256_hex(&bytes),
            bytes.len() as u64,
            &mut source,
            &|| false,
        )
        .unwrap_err();

    match error {
        ArtifactError::AlreadyExists { path, partial } => {
            assert_eq!(path, final_path);
            assert_eq!(fs::read(&partial).unwrap(), bytes);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert_eq!(fs::read(&final_path).unwrap(), competitor);
}

#[cfg(windows)]
#[test]
fn managed_directory_cannot_be_renamed_during_ingestion() {
    let root = managed("artifact-directory-race");
    let moved = temp_root("artifact-directory-race-moved");
    let bytes = payload(4096);
    let outcome = Arc::new(Mutex::new(None));
    let sink = ArtifactSink::new(&root);
    let mut source = RenameDuringRead {
        data: &bytes,
        offset: 0,
        from: root.clone(),
        to: moved.clone(),
        outcome: Arc::clone(&outcome),
        attempted: false,
    };

    let receipt = sink
        .receive(
            "model.gguf",
            &sha256_hex(&bytes),
            bytes.len() as u64,
            &mut source,
            &|| false,
        )
        .unwrap();

    let attempted = outcome
        .lock()
        .unwrap()
        .take()
        .expect("the source attempted the rename");
    assert!(
        attempted.is_err(),
        "the open directory guard must block a rename, got {attempted:?}"
    );
    assert_eq!(fs::read(&receipt.path).unwrap(), bytes);
    assert!(!moved.exists());
}

#[cfg(windows)]
#[test]
fn ancestor_guards_block_rename_and_in_place_redirection_during_ingestion() {
    let outer = temp_root("artifact-ancestor-guard");
    let managed_dir = outer.join("managed");
    fs::create_dir_all(&managed_dir).unwrap();
    let inner_moved = temp_root("artifact-ancestor-guard-inner-moved");
    let outer_moved = temp_root("artifact-ancestor-guard-outer-moved");
    let outside = managed("artifact-ancestor-reparse-target");
    let control = managed("artifact-ancestor-reparse-control");
    set_junction_on_existing_directory(&control, &outside).unwrap();
    let unrelated = outer.join("unrelated");
    fs::create_dir(&unrelated).unwrap();
    let renamed_unrelated = outer.join("unrelated-renamed");
    let bytes = payload(8192);
    let results: ProbeResults = Arc::new(Mutex::new(Vec::new()));
    let sink = ArtifactSink::new(&managed_dir);
    let probe_results = Arc::clone(&results);
    let probe_managed = managed_dir.clone();
    let probe_inner_moved = inner_moved.clone();
    let probe_outer = outer.clone();
    let probe_outer_moved = outer_moved.clone();
    let mut source = ProbeDuringRead {
        data: &bytes,
        offset: 0,
        probe: move || {
            let mut results = probe_results.lock().unwrap();
            results.push((
                "rename managed directory",
                fs::rename(&probe_managed, &probe_inner_moved),
            ));
            results.push((
                "rename outer ancestor",
                fs::rename(&probe_outer, &probe_outer_moved),
            ));
            // The root-only design intentionally does not hold ancestor handles,
            // so a separate DELETE open is expected to succeed; the actual rename
            // and in-place conversion below must still fail.
            results.push(("open outer ancestor for delete/replacement", {
                use std::os::windows::fs::OpenOptionsExt;
                const DELETE: u32 = 0x0001_0000;
                const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
                const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
                OpenOptions::new()
                    .write(true)
                    .access_mode(DELETE)
                    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
                    .open(&probe_outer)
                    .map(|_| ())
            }));
            // Test the actual redirection operation, rather than assuming all
            // write handles must be forbidden to protect a nonempty ancestor.
            results.push((
                "convert outer ancestor to a junction",
                set_junction_on_existing_directory(&probe_outer, &outside),
            ));
            fs::rename(&unrelated, &renamed_unrelated)
                .expect("unrelated sibling rename remains usable");
        },
    };

    let receipt = sink
        .receive(
            "model.gguf",
            &sha256_hex(&bytes),
            bytes.len() as u64,
            &mut source,
            &|| false,
        )
        .unwrap();

    let results = results.lock().unwrap();
    assert_eq!(results.len(), 4);
    for (name, outcome) in results.iter() {
        if *name == "open outer ancestor for delete/replacement" {
            assert!(
                outcome.is_ok(),
                "the root-only design should not hold ancestor handles"
            );
        } else {
            assert!(
                outcome.is_err(),
                "{name} unexpectedly succeeded while guarded"
            );
        }
    }
    assert_eq!(fs::read(&receipt.path).unwrap(), bytes);
    assert!(!inner_moved.exists());
    assert!(!outer_moved.exists());
}

#[cfg(windows)]
#[test]
fn partial_guards_block_tampering_and_publication_uses_open_handle() {
    let root = managed("artifact-partial-guard");
    let replacement = root.join("replacement.bin");
    let bytes = payload(4096);
    let results: ProbeResults = Arc::new(Mutex::new(Vec::new()));
    let sink = ArtifactSink::new(&root);
    let probe_results = Arc::clone(&results);
    let probe_root = root.clone();
    let probe_replacement = replacement.clone();
    let mut source = ProbeDuringRead {
        data: &bytes,
        offset: 0,
        probe: move || {
            let found = partials(&probe_root);
            let partial = found
                .first()
                .cloned()
                .expect("the partial exists before the first read");
            let mut results = probe_results.lock().unwrap();
            results.push((
                "open partial for write",
                OpenOptions::new().write(true).open(&partial).map(|_| ()),
            ));
            results.push(("open partial for delete", {
                use std::os::windows::fs::OpenOptionsExt;
                const DELETE: u32 = 0x0001_0000;
                OpenOptions::new()
                    .write(true)
                    .access_mode(DELETE)
                    .open(&partial)
                    .map(|_| ())
            }));
            results.push(("rename partial", fs::rename(&partial, &probe_replacement)));
            results.push(("truncate partial", fs::write(&partial, b"tampered")));
        },
    };

    let receipt = sink
        .receive(
            "model.gguf",
            &sha256_hex(&bytes),
            bytes.len() as u64,
            &mut source,
            &|| false,
        )
        .unwrap();

    let results = results.lock().unwrap();
    assert_eq!(results.len(), 4);
    for (name, outcome) in results.iter() {
        assert!(
            outcome.is_err(),
            "{name} unexpectedly succeeded while guarded"
        );
    }
    assert_eq!(fs::read(&receipt.path).unwrap(), bytes);
    assert!(!replacement.exists());
    assert!(
        partials(&root).is_empty(),
        "the held partial was moved to the final name"
    );
}

#[test]
fn invalid_file_names_are_refused_before_creation() {
    let root = managed("artifact-names");
    let bytes = b"abc";
    let sink = ArtifactSink::new(&root);
    let names = [
        "",
        ".",
        "..",
        "../escape.bin",
        "C:\\escape.bin",
        "/tmp/escape.bin",
        "sub\\file.bin",
        "sub/file.bin",
        "CON",
        "con.txt",
        "NUL.bin",
        "COM1.log",
        "LPT9",
        "CLOCK$",
        "trailing.",
        "trailing ",
        "a:b",
        "a*b",
        "a?b",
        "a<b",
        "a>b",
        "a|b",
        "a\"b",
        "nul\0x",
    ];
    for name in names {
        let mut source = Chunked {
            data: bytes,
            offset: 0,
            chunk: 3,
        };
        let error = sink
            .receive(
                name,
                &sha256_hex(bytes),
                bytes.len() as u64,
                &mut source,
                &|| false,
            )
            .unwrap_err();
        assert!(
            matches!(error, ArtifactError::InvalidName { .. }),
            "name {name:?} produced {error:?}"
        );
    }
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
}

#[test]
fn invalid_expectations_are_refused_before_creation() {
    let root = managed("artifact-expectations");
    let bytes = b"abc";
    let sink = ArtifactSink::new(&root);
    let valid = sha256_hex(bytes);
    let cases = [
        (String::new(), bytes.len() as u64),
        ("abc".to_owned(), bytes.len() as u64),
        ("z".repeat(64), bytes.len() as u64),
        (valid.clone(), 0),
    ];
    for (hash, length) in cases {
        let mut source = Chunked {
            data: bytes,
            offset: 0,
            chunk: 3,
        };
        let error = sink
            .receive("model.gguf", &hash, length, &mut source, &|| false)
            .unwrap_err();
        assert!(
            matches!(error, ArtifactError::InvalidExpectation { .. }),
            "expectation {hash:?}/{length} produced {error:?}"
        );
    }
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
}

#[test]
fn missing_and_non_directory_roots_are_refused() {
    let missing = temp_root("artifact-missing-root");
    let bytes = b"abc";
    let sink = ArtifactSink::new(&missing);
    let mut source = Chunked {
        data: bytes,
        offset: 0,
        chunk: 3,
    };
    let error = sink
        .receive("model.gguf", &sha256_hex(bytes), 3, &mut source, &|| false)
        .unwrap_err();
    assert!(matches!(error, ArtifactError::MissingDirectory { .. }));

    let file_root = temp_root("artifact-file-root");
    fs::write(&file_root, b"not a directory").unwrap();
    let sink = ArtifactSink::new(&file_root);
    let mut source = Chunked {
        data: bytes,
        offset: 0,
        chunk: 3,
    };
    let error = sink
        .receive("model.gguf", &sha256_hex(bytes), 3, &mut source, &|| false)
        .unwrap_err();
    assert!(matches!(error, ArtifactError::NotADirectory { .. }));
}

#[cfg(windows)]
#[test]
fn unsupported_and_alias_managed_paths_are_refused() {
    let bytes = b"abc";
    let hash = sha256_hex(bytes);
    let paths = [
        "relative\\dir",
        ".\\dir",
        "C:relative",
        "\\rooted-without-prefix",
        "\\\\server\\share\\dir",
        "\\\\.\\C:\\dir",
        "\\\\?\\UNC\\server\\share\\dir",
        "\\\\?\\Volume{00000000-0000-0000-0000-000000000000}\\dir",
        "C:\\foo\\..\\bar",
        "C:\\foo.\\bar",
        "C:\\foo \\bar",
        "C:\\foo:bar\\baz",
        "C:\\CON\\baz",
        "\\\\?\\C:\\foo\\..\\bar",
        "\\\\?\\C:\\foo.\\bar",
        "\\\\?\\C:\\foo:bar",
    ];
    for path in paths {
        let sink = ArtifactSink::new(path);
        let mut source = Chunked {
            data: bytes,
            offset: 0,
            chunk: 3,
        };
        let error = sink
            .receive(
                "model.gguf",
                &hash,
                bytes.len() as u64,
                &mut source,
                &|| false,
            )
            .unwrap_err();
        assert!(
            matches!(error, ArtifactError::InvalidDirectory { .. }),
            "path {path:?} produced {error:?}"
        );
    }
}

#[cfg(windows)]
#[test]
fn canonical_verbatim_drive_path_is_accepted() {
    let root = managed("artifact-verbatim");
    let verbatim = PathBuf::from(format!("\\\\?\\{}", root.display()));
    let bytes = payload(2048);
    let sink = ArtifactSink::new(&verbatim);
    let mut source = Chunked {
        data: &bytes,
        offset: 0,
        chunk: 137,
    };

    let receipt = sink
        .receive(
            "model.gguf",
            &sha256_hex(&bytes),
            bytes.len() as u64,
            &mut source,
            &|| false,
        )
        .unwrap();

    assert_eq!(receipt.path, verbatim.join("model.gguf"));
    assert_eq!(receipt.sha256, sha256_hex(&bytes));
    assert_eq!(fs::read(&receipt.path).unwrap(), bytes);
}

#[cfg(windows)]
#[test]
fn reparse_ancestor_above_leaf_is_refused() {
    let target = managed("artifact-reparse-ancestor-target");
    let child = target.join("managed");
    fs::create_dir(&child).unwrap();
    let link = temp_root("artifact-reparse-ancestor-link");
    if let Err(error) = std::os::windows::fs::symlink_dir(&target, &link) {
        eprintln!("skipping reparse-ancestor case: {error}");
        return;
    }
    let bytes = b"abc";
    let sink = ArtifactSink::new(link.join("managed"));
    let mut source = Chunked {
        data: bytes,
        offset: 0,
        chunk: 3,
    };

    let error = sink
        .receive(
            "model.gguf",
            &sha256_hex(bytes),
            bytes.len() as u64,
            &mut source,
            &|| false,
        )
        .unwrap_err();

    assert!(
        matches!(error, ArtifactError::RedirectedDirectory { .. }),
        "unexpected error: {error:?}"
    );
    assert_eq!(fs::read_dir(&child).unwrap().count(), 0);
}

#[test]
fn read_error_keeps_partial_and_preserves_io_kind() {
    let root = managed("artifact-read-error");
    let bytes = payload(700);
    let sink = ArtifactSink::new(&root);
    let mut source = FailAfter {
        data: &bytes,
        offset: 0,
        chunk: 100,
    };

    let error = sink
        .receive(
            "model.gguf",
            &sha256_hex(&bytes),
            bytes.len() as u64,
            &mut source,
            &|| false,
        )
        .unwrap_err();

    match error {
        ArtifactError::ReadFailed { partial, source } => {
            assert_eq!(source.kind(), io::ErrorKind::PermissionDenied);
            assert_eq!(fs::read(&partial).unwrap(), bytes);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(!root.join("model.gguf").exists());
    assert_eq!(fs::read(only_partial(&root)).unwrap(), bytes);
}

#[cfg(windows)]
#[test]
fn redirected_managed_directory_is_refused() {
    let target = managed("artifact-reparse-target");
    let link = temp_root("artifact-reparse-link");
    if let Err(error) = std::os::windows::fs::symlink_dir(&target, &link) {
        // Creating a directory symbolic link needs Developer Mode or elevation.
        // The case is skipped where the host refuses it; the fixture is retained.
        eprintln!("skipping reparse-point case: {error}");
        return;
    }
    let bytes = b"abc";
    let sink = ArtifactSink::new(&link);
    let mut source = Chunked {
        data: bytes,
        offset: 0,
        chunk: 3,
    };

    let error = sink
        .receive("model.gguf", &sha256_hex(bytes), 3, &mut source, &|| false)
        .unwrap_err();

    assert!(
        matches!(error, ArtifactError::RedirectedDirectory { .. }),
        "unexpected error: {error:?}"
    );
    assert!(!target.join("model.gguf").exists());
}

#[cfg(windows)]
fn set_junction_on_existing_directory(directory: &Path, target: &Path) -> io::Result<()> {
    use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::System::{IO::DeviceIoControl, Ioctl::FSCTL_SET_REPARSE_POINT};

    let print: Vec<u16> = target.as_os_str().encode_wide().collect();
    let substitute: Vec<u16> = "\\??\\"
        .encode_utf16()
        .chain(print.iter().copied())
        .collect();
    let substitute_bytes = u16::try_from(substitute.len() * 2).unwrap();
    let print_bytes = u16::try_from(print.len() * 2).unwrap();
    let print_offset = substitute_bytes + 2;
    let data_length = 8 + print_offset + print_bytes + 2;
    // REPARSE_DATA_BUFFER, MountPointReparseBuffer: fixed-width little-endian
    // header followed by the substitute and print UTF-16 names, each terminated.
    let mut buffer = Vec::new();
    buffer.extend_from_slice(&0xA000_0003_u32.to_le_bytes());
    for value in [
        data_length,
        0,
        0,
        substitute_bytes,
        print_offset,
        print_bytes,
    ] {
        buffer.extend_from_slice(&value.to_le_bytes());
    }
    for value in substitute.into_iter().chain([0]).chain(print).chain([0]) {
        buffer.extend_from_slice(&value.to_le_bytes());
    }
    let directory = OpenOptions::new()
        .write(true)
        .access_mode(0x4000_0000)
        .custom_flags(0x0020_0000 | 0x0200_0000)
        .open(directory)?;
    let mut returned = 0;
    // SAFETY: the input is a complete bounded mount-point buffer; its bytes and
    // output count remain live during this synchronous call. No output buffer
    // or OVERLAPPED operation is requested. The fixture paths are test-owned.
    let result = unsafe {
        DeviceIoControl(
            directory.as_raw_handle(),
            FSCTL_SET_REPARSE_POINT,
            buffer.as_ptr().cast(),
            u32::try_from(buffer.len()).unwrap(),
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(windows)]
#[test]
fn an_open_partial_prevents_in_place_leaf_junction_conversion() {
    let target = managed("artifact-junction-target");
    let control = managed("artifact-junction-positive-control");
    // A successful positive control proves this host supports the operation and
    // that failure during ingestion is not a malformed buffer/privilege result.
    set_junction_on_existing_directory(&control, &target).unwrap();
    assert!(
        std::fs::symlink_metadata(&control)
            .unwrap()
            .file_type()
            .is_symlink()
    );

    let root = managed("artifact-junction-during-read");
    let attempted = Arc::new(Mutex::new(None));
    let observed = Arc::clone(&attempted);
    let leaf = root.clone();
    let outside = target.clone();
    let bytes = b"abc";
    let mut source = ProbeDuringRead {
        data: bytes,
        offset: 0,
        probe: move || {
            *observed.lock().unwrap() = Some(set_junction_on_existing_directory(&leaf, &outside));
        },
    };
    let receipt = ArtifactSink::new(&root)
        .receive("model.gguf", &sha256_hex(bytes), 3, &mut source, &|| false)
        .unwrap();
    let result = attempted
        .lock()
        .unwrap()
        .take()
        .expect("conversion was attempted");
    assert!(
        result.is_err(),
        "in-place conversion unexpectedly succeeded"
    );
    assert_eq!(fs::read(receipt.path).unwrap(), bytes);
    assert!(fs::read_dir(target).unwrap().next().is_none());
    assert!(!fs::symlink_metadata(root).unwrap().file_type().is_symlink());
}

#[cfg(windows)]
#[test]
fn case_variant_managed_path_is_admitted() {
    let root = managed("artifact-case-variant");
    let upper = PathBuf::from(root.to_string_lossy().to_ascii_uppercase());
    let bytes = payload(4096);
    let sink = ArtifactSink::new(&upper);
    let mut source = Chunked {
        data: &bytes,
        offset: 0,
        chunk: 333,
    };

    let receipt = sink
        .receive(
            "model.gguf",
            &sha256_hex(&bytes),
            bytes.len() as u64,
            &mut source,
            &|| false,
        )
        .unwrap();

    assert_eq!(fs::read(&receipt.path).unwrap(), bytes);
    assert_eq!(fs::read(root.join("model.gguf")).unwrap(), bytes);
}

#[cfg(windows)]
#[test]
fn ordinary_separator_spellings_keep_the_same_managed_directory() {
    for repeated in [false, true] {
        let root = managed("artifact-separators");
        let separator = if repeated { "//" } else { "/" };
        let spelled = PathBuf::from(root.to_str().unwrap().replace('\\', separator));
        let bytes = b"verified artifact";
        let receipt = ArtifactSink::new(spelled)
            .receive(
                "model.gguf",
                &sha256_hex(bytes),
                bytes.len() as u64,
                &mut io::Cursor::new(bytes),
                &|| false,
            )
            .unwrap();
        assert_eq!(fs::read(receipt.path).unwrap(), bytes);
        assert_eq!(fs::read(root.join("model.gguf")).unwrap(), bytes);
    }
}

#[test]
fn superscript_device_names_are_refused_before_any_source_read() {
    let root = managed("artifact-device-aliases");
    for name in [
        "COM¹",
        "com².gguf",
        "COM³.bin",
        "LPT¹",
        "lpt².zip",
        "LPT³ .gguf",
    ] {
        let mut source = io::Cursor::new(b"abc");
        assert!(
            matches!(
                ArtifactSink::new(&root).receive(
                    name,
                    &sha256_hex(b"abc"),
                    3,
                    &mut source,
                    &|| false
                ),
                Err(ArtifactError::InvalidName { .. })
            ),
            "{name}"
        );
        assert_eq!(source.position(), 0);
    }
    assert!(fs::read_dir(root).unwrap().next().is_none());
}

#[test]
fn a_normalized_dot_component_is_still_refused() {
    let root = managed("artifact-dot-component");
    let spelling = root.join(".").join("child");
    fs::create_dir(root.join("child")).unwrap();
    let mut source = io::Cursor::new(b"abc");
    assert!(matches!(
        ArtifactSink::new(spelling).receive(
            "model.gguf",
            &sha256_hex(b"abc"),
            3,
            &mut source,
            &|| false
        ),
        Err(ArtifactError::InvalidDirectory { .. })
    ));
    assert_eq!(source.position(), 0);
    assert!(fs::read_dir(root.join("child")).unwrap().next().is_none());
}
