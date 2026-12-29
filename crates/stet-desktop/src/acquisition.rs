//! Bounded HTTPS artifact acquisition composed with the existing artifact sink.
//!
//! This module owns transport policy, not catalog trust: the caller supplies the
//! exact source URL, redirect-host allowlist, byte length, SHA-256, sink directory,
//! final name and license/provenance references. Hashes are never discovered or
//! trusted from the network. The resulting receipt records trusted caller metadata
//! and the sink receipt; it is not an authenticity claim about the publisher.
//!
//! The HTTP producer and the blocking [`ArtifactSink`] are joined on every exit.
//! The producer waits for the sink's first read before making a request, so invalid
//! sink metadata or a missing directory cannot trigger network activity. The sink
//! enforces the exact length and hash even when `Content-Length` is absent or lies.
//! Cancellation and both timeouts close the bounded channel, which unblocks the
//! sink reader; a partial file is retained by the sink and never reported as ready.

use std::fmt;
use std::future::Future;
use std::io;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use reqwest::Url;
use stet_v2_store::artifacts::{ArtifactError, ArtifactReceipt, ArtifactSink};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

/// Maximum bytes in one channel chunk.
pub const MAX_CHUNK_BYTES: usize = 64 * 1024;
/// Bounded backpressure between the HTTP producer and the blocking sink.
const CHANNEL_CAPACITY: usize = 2;
/// Default connection establishment budget.
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Default whole-response budget.
pub const DEFAULT_TOTAL_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// Default redirect hop limit.
pub const DEFAULT_MAX_REDIRECTS: usize = 5;
/// Hard upper bound a caller may request.
pub const MAX_REDIRECTS_LIMIT: usize = 10;

/// Bytes accepted by the bounded transport channel. This is transfer progress,
/// not verification or publication: only an acquisition receipt proves those.
#[derive(Clone, Debug, Default)]
pub struct AcquisitionProgress(Arc<AtomicU64>);

impl AcquisitionProgress {
    pub fn received_bytes(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// Trusted caller metadata for one catalog artifact.
///
/// The source URL may contain a signed query. It is never included in this type's
/// `Debug` output or in an acquisition error.
#[derive(Clone)]
pub struct CatalogEntry {
    /// Exact HTTPS source supplied by the trusted catalog.
    pub source_url: String,
    /// Exact host literals allowed for the initial URL and every redirect.
    pub redirect_hosts: Vec<String>,
    /// Exact number of bytes the caller expects.
    pub expected_bytes: u64,
    /// Exact lower/upper-case 64-hex SHA-256 the caller trusts.
    pub expected_sha256: String,
    /// Existing managed directory the artifact sink owns.
    pub sink_directory: PathBuf,
    /// Final file name inside the managed directory.
    pub file_name: String,
    /// License reference recorded in the receipt.
    pub license_reference: String,
    /// Provenance references recorded in the receipt.
    pub provenance_references: Vec<String>,
}

impl fmt::Debug for CatalogEntry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CatalogEntry")
            .field("source_origin", &redacted_origin(&self.source_url))
            .field("redirect_hosts", &self.redirect_hosts)
            .field("expected_bytes", &self.expected_bytes)
            .field("expected_sha256", &self.expected_sha256)
            .field("sink_directory", &self.sink_directory)
            .field("file_name", &self.file_name)
            .field(
                "license_reference",
                &redacted_reference(&self.license_reference),
            )
            .field(
                "provenance_references",
                &self
                    .provenance_references
                    .iter()
                    .map(|reference| redacted_reference(reference))
                    .collect::<Vec<_>>(),
            )
            .finish()
    }
}

/// Time and redirect budgets for one acquisition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcquisitionLimits {
    /// Connection establishment budget.
    pub connect_timeout: Duration,
    /// Whole response/read budget.
    pub total_timeout: Duration,
    /// Redirect hops allowed after the initial URL.
    pub max_redirects: usize,
}

impl Default for AcquisitionLimits {
    fn default() -> Self {
        Self {
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            total_timeout: DEFAULT_TOTAL_TIMEOUT,
            max_redirects: DEFAULT_MAX_REDIRECTS,
        }
    }
}

impl AcquisitionLimits {
    fn validate(&self) -> Result<(), PolicyError> {
        if self.connect_timeout.is_zero()
            || self.total_timeout.is_zero()
            || self.connect_timeout > self.total_timeout
            || self.max_redirects > MAX_REDIRECTS_LIMIT
        {
            return Err(PolicyError::InvalidLimits);
        }
        Ok(())
    }
}

/// Successful acquisition. Source, license and provenance are the caller's
/// trusted metadata; the sink receipt carries the actual local bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct AcquisitionReceipt {
    /// The sink's published path, byte count and digest.
    pub artifact: ArtifactReceipt,
    /// Initial source origin (scheme + host + port only; no path/query/fragment).
    pub source_origin: String,
    /// Caller-supplied license reference.
    pub license_reference: String,
    /// Caller-supplied provenance references.
    pub provenance_references: Vec<String>,
}

impl fmt::Debug for AcquisitionReceipt {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AcquisitionReceipt")
            .field("artifact", &self.artifact)
            .field("source_origin", &self.source_origin)
            .field(
                "license_reference",
                &redacted_reference(&self.license_reference),
            )
            .field(
                "provenance_references",
                &self
                    .provenance_references
                    .iter()
                    .map(|reference| redacted_reference(reference))
                    .collect::<Vec<_>>(),
            )
            .finish()
    }
}

/// A pure policy refusal. No URL is retained or displayed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicyError {
    /// The value is not a valid absolute URL.
    InvalidUrl,
    /// The scheme is not exactly `https`.
    SchemeNotHttps,
    /// The URL has no host.
    MissingHost,
    /// The host is not an exact allowlist member.
    HostNotAllowed,
    /// The port is neither implicit nor 443.
    PortNotAllowed,
    /// A username or password is present.
    UserInfoNotAllowed,
    /// A fragment is present.
    FragmentNotAllowed,
    /// The redirect allowlist is empty.
    EmptyRedirectAllowlist,
    /// An allowlist entry is not a literal host.
    InvalidRedirectHost,
    /// The redirect hop limit was exceeded.
    TooManyRedirects,
    /// A redirect was refused by transport policy.
    RedirectRefused,
    /// The license reference is empty.
    MissingLicense,
    /// The provenance reference list is empty or contains an empty entry.
    MissingProvenance,
    /// The expected byte length is zero or not representable.
    InvalidExpectedLength,
    /// The expected SHA-256 is not 64 hex characters.
    InvalidExpectedHash,
    /// The final file name is empty.
    InvalidFileName,
    /// The managed sink directory is not absolute.
    InvalidSinkDirectory,
    /// A timeout/redirect limit is invalid.
    InvalidLimits,
}

impl fmt::Display for PolicyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::InvalidUrl => "source is not a valid absolute URL",
            Self::SchemeNotHttps => "source is not HTTPS",
            Self::MissingHost => "source has no host",
            Self::HostNotAllowed => "source host is not in the exact redirect allowlist",
            Self::PortNotAllowed => "source port is neither implicit nor 443",
            Self::UserInfoNotAllowed => "source URL contains user information",
            Self::FragmentNotAllowed => "source URL contains a fragment",
            Self::EmptyRedirectAllowlist => "redirect host allowlist is empty",
            Self::InvalidRedirectHost => "redirect allowlist contains a non-literal host",
            Self::TooManyRedirects => "redirect hop limit exceeded",
            Self::RedirectRefused => "redirect was refused by transport policy",
            Self::MissingLicense => "license reference is missing",
            Self::MissingProvenance => "provenance references are missing",
            Self::InvalidExpectedLength => "expected byte length is invalid",
            Self::InvalidExpectedHash => "expected SHA-256 is not 64 hex characters",
            Self::InvalidFileName => "final file name is empty",
            Self::InvalidSinkDirectory => "managed sink directory is not absolute",
            Self::InvalidLimits => "acquisition timeout or redirect limit is invalid",
        })
    }
}

impl std::error::Error for PolicyError {}

/// Pure URL policy used for the initial URL, every redirect and the final URL.
///
/// It performs no network, filesystem or OS operation. Hosts are compared as
/// exact lower-case literals; no wildcard or subdomain rule exists.
#[derive(Clone, Debug)]
pub struct AcquisitionPolicy {
    redirect_hosts: Vec<String>,
    max_redirects: usize,
}

impl AcquisitionPolicy {
    /// Build a policy from exact host literals and a finite redirect hop limit.
    pub fn new(redirect_hosts: &[String], max_redirects: usize) -> Result<Self, PolicyError> {
        if redirect_hosts.is_empty() {
            return Err(PolicyError::EmptyRedirectAllowlist);
        }
        if max_redirects > MAX_REDIRECTS_LIMIT {
            return Err(PolicyError::InvalidLimits);
        }
        let mut hosts = Vec::with_capacity(redirect_hosts.len());
        for host in redirect_hosts {
            let host = host.trim();
            if host.is_empty()
                || host.contains('*')
                || host.contains('/')
                || host.contains('\\')
                || host.contains('@')
                || host.contains(':')
                || host.chars().any(char::is_whitespace)
                || host.starts_with('.')
                || host.ends_with('.')
            {
                return Err(PolicyError::InvalidRedirectHost);
            }
            hosts.push(host.to_ascii_lowercase());
        }
        Ok(Self {
            redirect_hosts: hosts,
            max_redirects,
        })
    }

    /// Validate the initial catalog URL. No network is performed.
    pub fn validate_source(&self, source: &str) -> Result<(), PolicyError> {
        let url = Url::parse(source).map_err(|_| PolicyError::InvalidUrl)?;
        self.validate_url(&url, None)
    }

    /// Validate a redirect target and the number of previous URLs in the chain.
    ///
    /// `previous_count` includes the initial URL, matching reqwest's attempt.
    pub fn validate_redirect(&self, next: &str, previous_count: usize) -> Result<(), PolicyError> {
        if previous_count.saturating_sub(1) >= self.max_redirects {
            return Err(PolicyError::TooManyRedirects);
        }
        let url = Url::parse(next).map_err(|_| PolicyError::InvalidUrl)?;
        self.validate_url(&url, Some(previous_count))
    }

    fn validate_url(&self, url: &Url, previous_count: Option<usize>) -> Result<(), PolicyError> {
        if let Some(previous) = previous_count
            && previous.saturating_sub(1) >= self.max_redirects
        {
            return Err(PolicyError::TooManyRedirects);
        }
        if url.scheme() != "https" {
            return Err(PolicyError::SchemeNotHttps);
        }
        let host = url.host_str().ok_or(PolicyError::MissingHost)?;
        if url.port().is_some_and(|port| port != 443) {
            return Err(PolicyError::PortNotAllowed);
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(PolicyError::UserInfoNotAllowed);
        }
        if url.fragment().is_some() {
            return Err(PolicyError::FragmentNotAllowed);
        }
        let host = host.to_ascii_lowercase();
        if !self.redirect_hosts.iter().any(|allowed| allowed == &host) {
            return Err(PolicyError::HostNotAllowed);
        }
        Ok(())
    }

    fn origin(&self, source: &str) -> Result<String, PolicyError> {
        let url = Url::parse(source).map_err(|_| PolicyError::InvalidUrl)?;
        self.validate_url(&url, None)?;
        Ok(url.origin().ascii_serialization())
    }
}

/// Transport failure classes. No URL or raw reqwest error is retained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportErrorKind {
    /// Connection or TLS setup failed.
    Connect,
    /// The request could not be sent or read.
    Request,
    /// The response body failed while streaming.
    Body,
    /// The total timeout elapsed.
    Timeout,
    /// The server returned a non-success status.
    Status(u16),
    /// A redirect target failed a specific policy rule.
    Policy(PolicyError),
    /// A test/source seam failed.
    Source,
}

impl fmt::Display for TransportErrorKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect => formatter.write_str("connect failure"),
            Self::Request => formatter.write_str("request failure"),
            Self::Body => formatter.write_str("response body failure"),
            Self::Timeout => formatter.write_str("timeout"),
            Self::Status(code) => write!(formatter, "unexpected HTTP status {code}"),
            Self::Policy(error) => write!(formatter, "redirect refused: {error}"),
            Self::Source => formatter.write_str("source failure"),
        }
    }
}

/// Typed acquisition failure. Partial paths come from the artifact sink; source
/// URLs and raw reqwest errors are never rendered.
#[derive(Debug)]
pub enum AcquisitionError {
    /// Trusted metadata or redirect policy refused before publication.
    Policy(PolicyError),
    /// Transport failed after the sink began; the partial is retained when present.
    Transport {
        /// Safe failure class.
        kind: TransportErrorKind,
        /// Retained partial path, when the sink created one.
        partial: Option<PathBuf>,
    },
    /// The artifact sink refused the bytes or publication.
    Sink(ArtifactError),
    /// Cancellation stopped the transfer; a partial is retained when present.
    Cancelled {
        /// Retained partial path, when the sink created one.
        partial: Option<PathBuf>,
    },
    /// A spawned producer or sink task failed unexpectedly.
    Infrastructure,
}

impl fmt::Display for AcquisitionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Policy(error) => write!(formatter, "acquisition policy refused: {error}"),
            Self::Transport { kind, partial } => match partial {
                Some(partial) => write!(
                    formatter,
                    "artifact transport failed ({kind}); partial kept at {}",
                    partial.display()
                ),
                None => write!(formatter, "artifact transport failed ({kind})"),
            },
            Self::Sink(error) => write!(formatter, "artifact sink refused the download: {error}"),
            Self::Cancelled { partial } => match partial {
                Some(partial) => write!(
                    formatter,
                    "artifact acquisition cancelled; partial kept at {}",
                    partial.display()
                ),
                None => formatter.write_str("artifact acquisition cancelled"),
            },
            Self::Infrastructure => formatter.write_str("artifact acquisition task failed"),
        }
    }
}

impl std::error::Error for AcquisitionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Policy(error) => Some(error),
            Self::Sink(error) => Some(error),
            Self::Transport { .. } | Self::Cancelled { .. } | Self::Infrastructure => None,
        }
    }
}

impl From<PolicyError> for AcquisitionError {
    fn from(error: PolicyError) -> Self {
        Self::Policy(error)
    }
}

/// Failure reported by a source seam. Production always uses [`HttpSource`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceError {
    /// The caller cancelled.
    Cancelled,
    /// The total timeout elapsed.
    Timeout,
    /// The server returned a non-success status.
    Status(u16),
    /// Connection or TLS setup failed.
    Connect,
    /// The response body failed while streaming.
    Body,
    /// The request could not be sent or read.
    Request,
    /// Redirect or final URL policy refused.
    Redirect(PolicyError),
    /// The seam produced an empty/oversized item.
    InvalidChunk,
    /// The sink closed before accepting more data.
    SinkClosed,
    /// Deterministic test failure.
    TestFailure,
}

/// One bounded channel item. Only the orchestration may append `Complete`.
#[derive(Debug)]
enum ChannelItem {
    Data(Vec<u8>),
    Complete,
}

/// Producer lifecycle signal for the blocking reader. It is separate from the
/// bounded data channel so a retained `SourceSender` cannot keep the reader
/// blocked after the producer fails, times out, panics, or is cancelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TerminalStatus {
    Completed,
    Failed,
}

struct TerminalGuard {
    sender: Option<oneshot::Sender<TerminalStatus>>,
}

impl TerminalGuard {
    fn new(sender: oneshot::Sender<TerminalStatus>) -> Self {
        Self {
            sender: Some(sender),
        }
    }

    fn completed(&mut self) {
        if let Some(sender) = self.sender.take() {
            let _ = sender.send(TerminalStatus::Completed);
        }
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        if let Some(sender) = self.sender.take() {
            let _ = sender.send(TerminalStatus::Failed);
        }
    }
}

/// Sender handed to a source seam. It cannot signal completion or be cloned; the
/// orchestration sends `Complete` only after the source future returns success.
/// A source that moves this value into a retained task is still covered by the
/// terminal signal/cancellation bridge below.
#[doc(hidden)]
pub struct SourceSender {
    inner: mpsc::Sender<ChannelItem>,
    progress: AcquisitionProgress,
}

impl SourceSender {
    /// Send one non-empty chunk of at most [`MAX_CHUNK_BYTES`].
    pub async fn send_data(&self, chunk: Vec<u8>) -> Result<(), SourceError> {
        if chunk.is_empty() {
            return Ok(());
        }
        if chunk.len() > MAX_CHUNK_BYTES {
            return Err(SourceError::InvalidChunk);
        }
        let bytes = chunk.len() as u64;
        self.inner
            .send(ChannelItem::Data(chunk))
            .await
            .map_err(|_| SourceError::SinkClosed)?;
        self.progress.0.fetch_add(bytes, Ordering::Relaxed);
        Ok(())
    }
}

/// Narrow internal producer seam for controlled offline contract tests.
///
/// Production acquisition uses [`acquire_https`], which always builds the real
/// native-TLS reqwest client. The seam may only send bounded data; the
/// orchestration appends completion after this future returns `Ok(())`.
#[doc(hidden)]
pub trait AcquisitionSource: Send + 'static {
    /// Stream bytes into `sender`, observing `cancel` before and during sends.
    fn stream(
        self: Box<Self>,
        cancel: CancellationToken,
        sender: SourceSender,
    ) -> Pin<Box<dyn Future<Output = Result<(), SourceError>> + Send>>;
}

/// Acquire one catalog artifact over HTTPS into the existing artifact sink.
///
/// The caller's metadata is validated before any network request. The sink gets
/// first say: its blocking reader signals readiness only after validation and
/// partial creation, so a bad sink cannot trigger a download. Both tasks are
/// joined; cancellation and timeouts close the channel and leave the sink's
/// partial in place.
pub async fn acquire_https(
    entry: &CatalogEntry,
    limits: &AcquisitionLimits,
    cancel: CancellationToken,
) -> Result<AcquisitionReceipt, AcquisitionError> {
    acquire_https_with_progress(entry, limits, cancel, AcquisitionProgress::default()).await
}

/// HTTPS acquisition with a pollable counter; the receipt remains authoritative.
/// Use a fresh counter per acquisition and retain a clone for the UI.
pub async fn acquire_https_with_progress(
    entry: &CatalogEntry,
    limits: &AcquisitionLimits,
    cancel: CancellationToken,
    progress: AcquisitionProgress,
) -> Result<AcquisitionReceipt, AcquisitionError> {
    let policy = AcquisitionPolicy::new(&entry.redirect_hosts, limits.max_redirects)?;
    policy.validate_source(&entry.source_url)?;
    validate_catalog(entry, limits)?;
    let source = Box::new(HttpSource {
        source_url: entry.source_url.clone(),
        policy,
        limits: limits.clone(),
        #[cfg(test)]
        request_override: None,
    });
    run_acquisition(entry, limits, source, cancel, progress).await
}

/// Test seam for deterministic offline composition; production always uses
/// [`acquire_https`] and its native-TLS client.
#[doc(hidden)]
pub async fn acquire_with_source(
    entry: &CatalogEntry,
    limits: &AcquisitionLimits,
    source: Box<dyn AcquisitionSource>,
    cancel: CancellationToken,
) -> Result<AcquisitionReceipt, AcquisitionError> {
    acquire_with_source_and_progress(
        entry,
        limits,
        source,
        cancel,
        AcquisitionProgress::default(),
    )
    .await
}

/// Offline source seam with the same transfer counter as production HTTPS.
#[doc(hidden)]
pub async fn acquire_with_source_and_progress(
    entry: &CatalogEntry,
    limits: &AcquisitionLimits,
    source: Box<dyn AcquisitionSource>,
    cancel: CancellationToken,
    progress: AcquisitionProgress,
) -> Result<AcquisitionReceipt, AcquisitionError> {
    let policy = AcquisitionPolicy::new(&entry.redirect_hosts, limits.max_redirects)?;
    policy.validate_source(&entry.source_url)?;
    validate_catalog(entry, limits)?;
    run_acquisition(entry, limits, source, cancel, progress).await
}

fn validate_catalog(entry: &CatalogEntry, limits: &AcquisitionLimits) -> Result<(), PolicyError> {
    limits.validate()?;
    if entry.expected_bytes == 0 || entry.expected_bytes == u64::MAX {
        return Err(PolicyError::InvalidExpectedLength);
    }
    if entry.expected_sha256.len() != 64
        || !entry
            .expected_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(PolicyError::InvalidExpectedHash);
    }
    if entry.file_name.trim().is_empty() {
        return Err(PolicyError::InvalidFileName);
    }
    if !entry.sink_directory.is_absolute() {
        return Err(PolicyError::InvalidSinkDirectory);
    }
    if entry.license_reference.trim().is_empty() {
        return Err(PolicyError::MissingLicense);
    }
    if entry.provenance_references.is_empty()
        || entry
            .provenance_references
            .iter()
            .any(|reference| reference.trim().is_empty())
    {
        return Err(PolicyError::MissingProvenance);
    }
    Ok(())
}

async fn run_acquisition(
    entry: &CatalogEntry,
    limits: &AcquisitionLimits,
    source: Box<dyn AcquisitionSource>,
    cancel: CancellationToken,
    progress: AcquisitionProgress,
) -> Result<AcquisitionReceipt, AcquisitionError> {
    // A child token lets this future cancel its own work on abort/drop without
    // cancelling the caller's shared token. Parent cancellation still propagates.
    let child_cancel = cancel.child_token();
    let _cancel_on_drop = child_cancel.clone().drop_guard();
    let (sender, receiver) = mpsc::channel::<ChannelItem>(CHANNEL_CAPACITY);
    let source_sender = SourceSender {
        inner: sender.clone(),
        progress,
    };
    let (terminal_sender, terminal_receiver) = oneshot::channel::<TerminalStatus>();
    let reader_handle = tokio::runtime::Handle::current();
    let (ready_sender, ready_receiver) = oneshot::channel::<()>();
    let sink_directory = entry.sink_directory.clone();
    let file_name = entry.file_name.clone();
    let expected_sha256 = entry.expected_sha256.clone();
    let expected_bytes = entry.expected_bytes;
    let sink_cancel = child_cancel.clone();

    let sink_task = tokio::task::spawn_blocking(move || {
        let sink = ArtifactSink::new(sink_directory);
        let mut reader = ChannelReader {
            receiver,
            ready: Some(ready_sender),
            current: Vec::new(),
            offset: 0,
            finished: false,
            cancel: sink_cancel.clone(),
            terminal: Some(terminal_receiver),
            handle: reader_handle,
        };
        sink.receive(
            &file_name,
            &expected_sha256,
            expected_bytes,
            &mut reader,
            &|| sink_cancel.is_cancelled(),
        )
    });

    let producer_cancel = child_cancel.clone();
    let producer_limits = limits.clone();
    let producer_task = tokio::spawn(async move {
        let mut terminal = TerminalGuard::new(terminal_sender);
        let work = async {
            // Do not create a client or send a request until the sink's blocking
            // reader has validated metadata and created its partial.
            let ready = tokio::select! {
                _ = producer_cancel.cancelled() => return Err(SourceError::Cancelled),
                result = ready_receiver => result.is_ok(),
            };
            if !ready {
                // The sink refused before reading; its typed error is authoritative.
                return Ok(());
            }
            if producer_cancel.is_cancelled() {
                return Err(SourceError::Cancelled);
            }
            match source.stream(producer_cancel.clone(), source_sender).await {
                Ok(()) => {
                    // Completion is appended only after the source future reports
                    // actual success. A seam cannot publish by sending it itself.
                    tokio::select! {
                        _ = producer_cancel.cancelled() => Err(SourceError::Cancelled),
                        result = sender.send(ChannelItem::Complete) => match result {
                            Ok(()) => {
                                terminal.completed();
                                Ok(())
                            }
                            // A sink rejection closes the channel without cancelling
                            // the caller. Preserve its typed length/hash/write error.
                            Err(_) => Err(SourceError::SinkClosed),
                        },
                    }
                }
                Err(error) => Err(error),
            }
        };
        match tokio::time::timeout(producer_limits.total_timeout, work).await {
            Ok(result) => result,
            Err(_) => Err(SourceError::Timeout),
        }
    });

    let producer = match producer_task.await {
        Ok(result) => result,
        Err(_) => {
            // Still join the sink so a task failure cannot leave a detached reader.
            let _ = sink_task.await;
            return Err(AcquisitionError::Infrastructure);
        }
    };
    let sink = match sink_task.await {
        Ok(result) => result,
        Err(_) => return Err(AcquisitionError::Infrastructure),
    };

    match (producer, sink) {
        // If the sink published, it saw the orchestration's success-only
        // `Complete` and the exact expected bytes/hash. A producer timeout or
        // cancellation racing after that point must not turn a published ready
        // artifact into a reported failure.
        (_, Ok(artifact)) => {
            let policy = AcquisitionPolicy::new(&entry.redirect_hosts, limits.max_redirects)?;
            let source_origin = policy.origin(&entry.source_url)?;
            Ok(AcquisitionReceipt {
                artifact,
                source_origin,
                license_reference: entry.license_reference.clone(),
                provenance_references: entry.provenance_references.clone(),
            })
        }
        (_, Err(ArtifactError::Cancelled { partial })) => {
            Err(AcquisitionError::Cancelled { partial })
        }
        (Err(SourceError::Cancelled), sink_error) => Err(AcquisitionError::Cancelled {
            partial: sink_error.err().as_ref().and_then(artifact_partial),
        }),
        (Err(SourceError::SinkClosed), Err(error)) => Err(AcquisitionError::Sink(error)),
        (Err(source_error), sink_error) => {
            let partial = sink_error.as_ref().err().and_then(artifact_partial);
            Err(map_source_error(source_error, partial))
        }
        (Ok(()), Err(error)) => Err(AcquisitionError::Sink(error)),
    }
}

fn map_source_error(error: SourceError, partial: Option<PathBuf>) -> AcquisitionError {
    match error {
        SourceError::Cancelled => AcquisitionError::Cancelled { partial },
        SourceError::Timeout => AcquisitionError::Transport {
            kind: TransportErrorKind::Timeout,
            partial,
        },
        SourceError::Status(status) => AcquisitionError::Transport {
            kind: TransportErrorKind::Status(status),
            partial,
        },
        SourceError::Connect => AcquisitionError::Transport {
            kind: TransportErrorKind::Connect,
            partial,
        },
        SourceError::Body => AcquisitionError::Transport {
            kind: TransportErrorKind::Body,
            partial,
        },
        SourceError::Request => AcquisitionError::Transport {
            kind: TransportErrorKind::Request,
            partial,
        },
        SourceError::Redirect(policy) => AcquisitionError::Transport {
            kind: TransportErrorKind::Policy(policy),
            partial,
        },
        SourceError::InvalidChunk => AcquisitionError::Transport {
            kind: TransportErrorKind::Source,
            partial,
        },
        SourceError::SinkClosed => AcquisitionError::Transport {
            kind: TransportErrorKind::Source,
            partial,
        },
        SourceError::TestFailure => AcquisitionError::Transport {
            kind: TransportErrorKind::Source,
            partial,
        },
    }
}

fn artifact_partial(error: &ArtifactError) -> Option<PathBuf> {
    match error {
        ArtifactError::Cancelled { partial } => partial.clone(),
        ArtifactError::ReadFailed { partial, .. }
        | ArtifactError::WriteFailed { partial, .. }
        | ArtifactError::SyncFailed { partial, .. }
        | ArtifactError::LengthMismatch { partial, .. }
        | ArtifactError::HashMismatch { partial, .. }
        | ArtifactError::AlreadyExists { partial, .. }
        | ArtifactError::PublishFailed { partial, .. } => Some(partial.clone()),
        ArtifactError::InvalidName { .. }
        | ArtifactError::InvalidDirectory { .. }
        | ArtifactError::InvalidExpectation { .. }
        | ArtifactError::MissingDirectory { .. }
        | ArtifactError::NotADirectory { .. }
        | ArtifactError::RedirectedDirectory { .. }
        | ArtifactError::InspectFailed { .. }
        | ArtifactError::RootLockFailed { .. }
        | ArtifactError::CreateFailed { .. } => None,
    }
}

/// Blocking [`std::io::Read`] adapter over the bounded async channel.
///
/// The first read signals readiness to the producer. Dropping the sender on
/// cancellation/error closes the channel and returns EOF, so the sink never
/// blocks forever on a dead producer.
struct ChannelReader {
    receiver: mpsc::Receiver<ChannelItem>,
    ready: Option<oneshot::Sender<()>>,
    current: Vec<u8>,
    offset: usize,
    finished: bool,
    cancel: CancellationToken,
    terminal: Option<oneshot::Receiver<TerminalStatus>>,
    handle: tokio::runtime::Handle,
}

enum ReadWait {
    Item(Option<ChannelItem>),
    Terminal(Option<TerminalStatus>),
    Cancelled,
}

impl std::io::Read for ChannelReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.cancel.is_cancelled() {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "acquisition cancelled",
            ));
        }
        if self.finished {
            return Ok(0);
        }
        if self.offset == self.current.len() {
            if let Some(ready) = self.ready.take() {
                let _ = ready.send(());
            }
            loop {
                if self.cancel.is_cancelled() {
                    return Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "acquisition cancelled",
                    ));
                }
                let handle = self.handle.clone();
                let wait = {
                    let receiver = &mut self.receiver;
                    let terminal = self.terminal.as_mut();
                    let cancel = &self.cancel;
                    handle.block_on(async {
                        if let Some(terminal) = terminal {
                            tokio::select! {
                                biased;
                                _ = cancel.cancelled() => ReadWait::Cancelled,
                                result = terminal => ReadWait::Terminal(result.ok()),
                                item = receiver.recv() => ReadWait::Item(item),
                            }
                        } else {
                            tokio::select! {
                                biased;
                                _ = cancel.cancelled() => ReadWait::Cancelled,
                                item = receiver.recv() => ReadWait::Item(item),
                            }
                        }
                    })
                };
                match wait {
                    ReadWait::Cancelled => {
                        return Err(io::Error::new(
                            io::ErrorKind::Interrupted,
                            "acquisition cancelled",
                        ));
                    }
                    ReadWait::Terminal(Some(TerminalStatus::Completed)) => {
                        self.terminal = None;
                        continue;
                    }
                    ReadWait::Terminal(_) => {
                        return Err(io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            "source ended without a completion item",
                        ));
                    }
                    ReadWait::Item(Some(ChannelItem::Data(chunk))) => {
                        if chunk.is_empty() {
                            continue;
                        }
                        if chunk.len() > MAX_CHUNK_BYTES {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "source chunk exceeds the bounded chunk size",
                            ));
                        }
                        self.current = chunk;
                        self.offset = 0;
                        break;
                    }
                    ReadWait::Item(Some(ChannelItem::Complete)) => {
                        self.finished = true;
                        return Ok(0);
                    }
                    ReadWait::Item(None) => {
                        return Err(io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            "source ended without a completion item",
                        ));
                    }
                }
            }
        }
        let available = self.current.len() - self.offset;
        let written = available.min(buffer.len());
        buffer[..written].copy_from_slice(&self.current[self.offset..self.offset + written]);
        self.offset += written;
        Ok(written)
    }
}

/// Real HTTPS producer. Built only after sink readiness.
struct HttpSource {
    source_url: String,
    policy: AcquisitionPolicy,
    limits: AcquisitionLimits,
    #[cfg(test)]
    request_override: Option<RequestOverride>,
}

#[cfg(test)]
type RequestOverride = Box<
    dyn FnOnce(
            reqwest::Client,
            Url,
            CancellationToken,
        )
            -> Pin<Box<dyn Future<Output = Result<reqwest::Response, SourceError>> + Send>>
        + Send,
>;

impl AcquisitionSource for HttpSource {
    fn stream(
        self: Box<Self>,
        cancel: CancellationToken,
        sender: SourceSender,
    ) -> Pin<Box<dyn Future<Output = Result<(), SourceError>> + Send>> {
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(SourceError::Cancelled);
            }
            let violation = Arc::new(Mutex::new(None::<PolicyError>));
            let redirect_policy = self.policy.clone();
            let redirect_violation = Arc::clone(&violation);
            let redirect = reqwest::redirect::Policy::custom(move |attempt| {
                let previous = attempt.previous().len();
                match redirect_policy.validate_url(attempt.url(), Some(previous)) {
                    Ok(()) => attempt.follow(),
                    Err(reason) => {
                        if let Ok(mut slot) = redirect_violation.lock() {
                            *slot = Some(reason);
                        }
                        attempt.error(io::Error::other(
                            "artifact redirect refused by acquisition policy",
                        ))
                    }
                }
            });

            if cancel.is_cancelled() {
                return Err(SourceError::Cancelled);
            }
            let client = reqwest::Client::builder()
                .use_native_tls()
                .https_only(true)
                .referer(false)
                .connect_timeout(self.limits.connect_timeout)
                .timeout(self.limits.total_timeout)
                .redirect(redirect)
                .build()
                .map_err(|_| SourceError::Connect)?;
            if cancel.is_cancelled() {
                return Err(SourceError::Cancelled);
            }

            #[cfg(test)]
            let test_request = self.request_override;
            let source_url = self.source_url.as_str();
            let violation_ref = &violation;
            let request_cancel = cancel.clone();
            let request = async move {
                #[cfg(test)]
                if let Some(request) = test_request {
                    let url = Url::parse(source_url).map_err(|_| SourceError::Request)?;
                    return request(client, url, request_cancel).await;
                }
                tokio::select! {
                    _ = request_cancel.cancelled() => Err(SourceError::Cancelled),
                    result = client.get(source_url).send() => {
                        result.map_err(|error| map_reqwest(error, violation_ref))
                    }
                }
            };
            let response = tokio::select! {
                _ = cancel.cancelled() => return Err(SourceError::Cancelled),
                result = request => result?,
            };
            if !response.status().is_success() {
                return Err(SourceError::Status(response.status().as_u16()));
            }
            self.policy
                .validate_url(response.url(), None)
                .map_err(SourceError::Redirect)?;

            let mut response = response;
            loop {
                if cancel.is_cancelled() {
                    return Err(SourceError::Cancelled);
                }
                let next = tokio::select! {
                    _ = cancel.cancelled() => return Err(SourceError::Cancelled),
                    result = response.chunk() => result.map_err(|error| map_reqwest(error, &violation))?,
                };
                let Some(bytes) = next else {
                    break;
                };
                for piece in bytes.chunks(MAX_CHUNK_BYTES) {
                    if cancel.is_cancelled() {
                        return Err(SourceError::Cancelled);
                    }
                    let sent = tokio::select! {
                        _ = cancel.cancelled() => return Err(SourceError::Cancelled),
                        result = sender.send_data(piece.to_vec()) => result,
                    };
                    sent?;
                }
            }
            Ok(())
        })
    }
}

fn map_reqwest(error: reqwest::Error, violation: &Arc<Mutex<Option<PolicyError>>>) -> SourceError {
    if let Ok(slot) = violation.lock()
        && let Some(reason) = *slot
    {
        return SourceError::Redirect(reason);
    }
    if error.is_timeout() {
        SourceError::Timeout
    } else if error.is_connect() {
        SourceError::Connect
    } else if error.is_body() || error.is_decode() {
        SourceError::Body
    } else if error.is_status() {
        error
            .status()
            .map(|status| SourceError::Status(status.as_u16()))
            .unwrap_or(SourceError::Request)
    } else if error.is_redirect() {
        SourceError::Redirect(PolicyError::RedirectRefused)
    } else {
        SourceError::Request
    }
}

fn redacted_origin(source: &str) -> String {
    Url::parse(source)
        .map(|url| url.origin().ascii_serialization())
        .unwrap_or_else(|_| "<invalid-url>".to_owned())
}

fn redacted_reference(reference: &str) -> String {
    match Url::parse(reference) {
        Ok(url) if url.host().is_some() => url.origin().ascii_serialization(),
        Ok(url)
            if url.query().is_some() || !url.username().is_empty() || url.password().is_some() =>
        {
            "<redacted-reference>".to_owned()
        }
        _ => reference.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn http_source_cancels_while_waiting_for_response_headers() {
        let policy = AcquisitionPolicy::new(&["example.com".into()], 1).expect("policy");
        let source = HttpSource {
            source_url: "https://example.com/model.bin".into(),
            policy,
            limits: AcquisitionLimits {
                connect_timeout: Duration::from_secs(5),
                total_timeout: Duration::from_secs(30),
                max_redirects: 1,
            },
            request_override: Some(Box::new(
                |_client: reqwest::Client,
                 _url: Url,
                 _cancel: CancellationToken|
                 -> Pin<
                    Box<dyn Future<Output = Result<reqwest::Response, SourceError>> + Send>,
                > { Box::pin(std::future::pending()) },
            )),
        };
        let (sender, _receiver) = mpsc::channel::<ChannelItem>(CHANNEL_CAPACITY);
        let cancel = CancellationToken::new();
        let task = tokio::spawn(Box::new(source).stream(
            cancel.clone(),
            SourceSender {
                inner: sender,
                progress: AcquisitionProgress::default(),
            },
        ));
        tokio::time::sleep(Duration::from_millis(50)).await;
        cancel.cancel();
        let result = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("request cancellation must not wait for connect/headers")
            .expect("producer task");
        assert_eq!(result, Err(SourceError::Cancelled));
    }
}
