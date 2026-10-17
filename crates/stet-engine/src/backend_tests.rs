//! Owned-backend lifecycle, stale-result, streaming and finish-reason tests.
//!
//! Every server here is a scripted loopback fixture. No test in this module reaches a
//! network beyond 127.0.0.1, loads a model, or writes the clipboard.
use super::*;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::JoinHandle;

const REQUEST_WAIT: Duration = Duration::from_secs(5);

#[test]
#[ignore = "spawned only as an owned process fixture"]
fn owned_child() {
    std::thread::sleep(Duration::from_secs(60));
}

#[test]
#[ignore = "spawned only as an owned process fixture"]
fn exit_fixture() {
    std::process::exit(7);
}

/// One scripted HTTP response. The fixture serves exactly one response per request, in
/// order, and fails the test on a missing or unexpected request.
enum Reply {
    /// A complete HTTP/1.1 response; the connection closes after it is written.
    Raw(String),
    /// A well-formed JSON body.
    Json(Value),
    /// A response that promises more bytes than it writes, then closes the socket.
    Truncated(String),
}

fn http(status: u16, content_type: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status} Test\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn sse(wire: &str) -> Reply {
    Reply::Raw(http(200, "text/event-stream", wire))
}

/// A body the server stops writing early: the transport fails after any delivered bytes.
fn truncated_sse(wire: &str) -> Reply {
    Reply::Truncated(wire.to_owned())
}

fn content_event(content: &str, finish: &str) -> String {
    format!(
        "data: {}\n\n",
        json!({"choices":[{"index":0,"delta":{"content":content},"finish_reason":finish}]})
    )
}

/// A content delta with no finish reason yet.
fn delta_event(content: &str) -> String {
    format!(
        "data: {}\n\n",
        json!({"choices":[{"index":0,"delta":{"content":content},"finish_reason":null}]})
    )
}

fn complete_wire(output: &str) -> String {
    content_event(output, "stop") + "data: [DONE]\n\n"
}

struct Fixture {
    address: SocketAddr,
    requests: Arc<AtomicUsize>,
    server: Option<JoinHandle<()>>,
}

impl Fixture {
    fn serve(replies: Vec<Reply>) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let requests = Arc::new(AtomicUsize::new(0));
        let counter = requests.clone();
        let server = std::thread::spawn(move || {
            for reply in replies {
                let deadline = Instant::now() + REQUEST_WAIT;
                let mut socket = loop {
                    match listener.accept() {
                        Ok((socket, _)) => break socket,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(Instant::now() < deadline, "fixture: missing request");
                            std::thread::sleep(Duration::from_millis(1));
                        }
                        Err(error) => panic!("fixture accept: {error}"),
                    }
                };
                socket.set_nonblocking(false).unwrap();
                socket.set_read_timeout(Some(REQUEST_WAIT)).unwrap();
                read_request(&mut socket);
                counter.fetch_add(1, Ordering::SeqCst);
                let bytes = match reply {
                    Reply::Raw(response) => response,
                    Reply::Json(body) => http(200, "application/json", &body.to_string()),
                    // Promises more bytes than it writes, then the socket closes.
                    Reply::Truncated(wire) => format!(
                        "HTTP/1.1 200 Test\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{wire}",
                        wire.len() + 64
                    ),
                };
                socket.write_all(bytes.as_bytes()).unwrap();
                socket.flush().unwrap();
            }
            // Every scripted request was served. A request that was not scripted (an
            // unbounded retry, a second job, a stray probe) is a bound violation.
            let grace = Instant::now() + Duration::from_millis(300);
            while Instant::now() < grace {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        counter.fetch_add(1, Ordering::SeqCst);
                        let _ = socket.write_all(
                            b"HTTP/1.1 500 Unscripted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            address,
            requests,
            server: Some(server),
        }
    }

    /// Wait for the scripted conversation and report how many requests the engine made.
    fn requests(mut self) -> usize {
        self.server.take().unwrap().join().unwrap();
        self.requests.load(Ordering::SeqCst)
    }
}

fn read_request(socket: &mut TcpStream) {
    let mut headers = Vec::new();
    let mut byte = [0_u8; 1];
    while !headers.ends_with(b"\r\n\r\n") {
        socket.read_exact(&mut byte).unwrap();
        headers.push(byte[0]);
    }
    let text = String::from_utf8_lossy(&headers).into_owned();
    let length = text
        .lines()
        .find_map(|line| {
            line.to_ascii_lowercase()
                .strip_prefix("content-length: ")
                .and_then(|value| value.trim().parse::<usize>().ok())
        })
        .unwrap_or(0);
    let mut body = vec![0_u8; length];
    socket.read_exact(&mut body).unwrap();
}

fn job(number: u64, original: &str) -> CorrectionJob {
    CorrectionJob::new(
        Identity {
            job: number,
            model: 1,
            config: 1,
        },
        stet_v2_core::protection::full_correction(original, &[]).unwrap(),
    )
}

/// The four setup requests a correction makes before its completion request.
fn setup_replies(job: &CorrectionJob, capacity: usize) -> Vec<Reply> {
    let messages = job.messages();
    vec![
        Reply::Json(json!({"prompt": format!("{}\n{}", messages.system, messages.user)})),
        Reply::Json(json!({"tokens":[1]})),
        Reply::Json(json!({"tokens":[1]})),
        Reply::Json(json!([{"n_ctx":capacity}])),
    ]
}

fn success_replies(job: &CorrectionJob, capacity: usize, output: &str) -> Vec<Reply> {
    let mut replies = setup_replies(job, capacity);
    replies.push(sse(&complete_wire(output)));
    replies
}

fn test_backend(address: SocketAddr, state: BackendState, budget: Duration) -> OwnedBackend {
    let executable = std::env::current_exe().unwrap();
    let process = process::OwnedProcess::spawn(
        &executable,
        &[
            "--exact".into(),
            "backend_tests::owned_child".into(),
            "--ignored".into(),
        ],
        "fixture",
    )
    .unwrap();
    OwnedBackend {
        process: Some(process),
        state,
        _model_file: None,
        template_sha256: "fixture".into(),
        client: backend_client(budget).unwrap(),
        url: format!("http://{address}"),
        secret: "fixture".into(),
        config: BackendConfig {
            executable,
            model: PathBuf::new(),
            context: 8192,
            loading_budget: Duration::from_secs(5),
            request_budget: budget,
        },
        properties: Value::Null,
        last_run: None,
        retries: 0,
    }
}

fn ready_backend(fixture: &Fixture) -> OwnedBackend {
    test_backend(fixture.address, BackendState::Ready, Duration::from_secs(5))
}

#[tokio::test]
async fn availability_names_missing_artifacts_without_spawning() {
    let executable = std::env::current_exe().unwrap();
    let present = BackendConfig {
        executable: executable.clone(),
        model: executable.clone(),
        context: 8192,
        loading_budget: Duration::from_secs(5),
        request_budget: Duration::from_secs(5),
    };
    assert_eq!(availability(&present), BackendState::Unloaded);
    let missing_model = BackendConfig {
        model: std::env::temp_dir().join("stet-v2-engine-absent-model.gguf"),
        ..present.clone()
    };
    assert_eq!(availability(&missing_model), BackendState::Missing);
    let missing_executable = BackendConfig {
        executable: std::env::temp_dir().join("stet-v2-engine-absent-server.exe"),
        ..present.clone()
    };
    assert_eq!(availability(&missing_executable), BackendState::Missing);
    // Absent artifacts are refused before any child is spawned. The public start error is
    // unchanged so existing hosts keep their configuration guidance.
    for config in [missing_model, missing_executable] {
        assert_eq!(
            OwnedBackend::start_cancelable(config, CancellationToken::new())
                .await
                .err(),
            Some(EngineError::Configuration)
        );
    }
}

#[tokio::test]
async fn loading_state_refuses_without_transport_and_drops_the_previous_proof() {
    let fixture = Fixture::serve(vec![]);
    let mut backend = test_backend(
        fixture.address,
        BackendState::Loading,
        Duration::from_secs(5),
    );
    let mut job = job(1, "teh package");
    job.complete(job.identity(), "the package", "stop", false)
        .unwrap();
    assert_eq!(job.corrected(), Some("the package"));
    let identity = job.identity();
    let mut displays = 0;
    assert_eq!(
        backend
            .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| {
                displays += 1;
                true
            })
            .await,
        Err(EngineError::Configuration)
    );
    assert_eq!(backend.state(), BackendState::Loading);
    assert_eq!(job.corrected(), None);
    assert_eq!(backend.last_run, None);
    assert_eq!(displays, 0);
    assert_eq!(fixture.requests(), 0);
    backend.stop();
}

#[tokio::test]
async fn stopping_is_observable_refuses_work_and_finishes_unloaded() {
    let fixture = Fixture::serve(vec![]);
    let mut backend = ready_backend(&fixture);
    assert_eq!(backend.state(), BackendState::Ready);
    backend.begin_stop();
    assert_eq!(backend.state(), BackendState::Stopping);
    assert!(backend.process.is_some());
    let mut job = job(1, "teh package");
    let identity = job.identity();
    assert_eq!(
        backend
            .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| true)
            .await,
        Err(EngineError::Configuration)
    );
    backend.finish_stop();
    assert_eq!(backend.state(), BackendState::Unloaded);
    assert!(backend.process.is_none());
    assert_eq!(fixture.requests(), 0);
}

#[test]
fn ready_reports_an_owned_child_exit_and_never_reattaches() {
    let executable = std::env::current_exe().unwrap();
    let process = process::OwnedProcess::spawn(
        &executable,
        &[
            "--exact".into(),
            "backend_tests::exit_fixture".into(),
            "--ignored".into(),
        ],
        "fixture",
    )
    .unwrap();
    let mut backend = OwnedBackend {
        process: Some(process),
        state: BackendState::Ready,
        _model_file: None,
        template_sha256: "fixture".into(),
        client: backend_client(Duration::from_secs(1)).unwrap(),
        url: "http://127.0.0.1:9".into(),
        secret: "fixture".into(),
        config: BackendConfig {
            executable,
            model: PathBuf::new(),
            context: 8192,
            loading_budget: Duration::from_secs(5),
            request_budget: Duration::from_secs(1),
        },
        properties: Value::Null,
        last_run: None,
        retries: 0,
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while backend.state() == BackendState::Ready {
        assert!(Instant::now() < deadline, "fixture child did not exit");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(backend.state(), BackendState::Error(EngineError::Exited(7)));
    // A dead owned child is never replaced by whatever may answer on the port.
    assert_eq!(backend.state(), BackendState::Error(EngineError::Exited(7)));
    backend.stop();
    assert_eq!(backend.state(), BackendState::Unloaded);
}

#[tokio::test]
async fn stale_identity_is_refused_before_transport_or_display() {
    let fixture = Fixture::serve(vec![]);
    let mut backend = ready_backend(&fixture);
    let mut job = job(1, "teh package");
    let stale = Identity {
        job: 2,
        model: 1,
        config: 1,
    };
    let mut displays = 0;
    assert_eq!(
        backend
            .correct_cancelable(&mut job, stale, CancellationToken::new(), |_| {
                displays += 1;
                true
            })
            .await,
        Err(EngineError::Admission(CorrectionError::StaleResult))
    );
    assert_eq!(displays, 0);
    assert_eq!(job.corrected(), None);
    assert_eq!(backend.state(), BackendState::Ready);
    assert_eq!(fixture.requests(), 0);
    backend.stop();
}

#[tokio::test]
async fn callback_cancel_mid_stream_reaps_the_child_and_admits_nothing() {
    let mut job = job(1, "teh package");
    let mut replies = setup_replies(&job, 8192);
    replies.push(sse(&delta_event("the ")));
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    let identity = job.identity();
    let mut displays = 0;
    assert_eq!(
        backend
            .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| {
                displays += 1;
                false
            })
            .await,
        Err(EngineError::Cancelled)
    );
    assert_eq!(displays, 1);
    assert_eq!(backend.state(), BackendState::Unloaded);
    assert!(backend.process.is_none());
    assert_eq!(backend.last_run, None);
    assert_eq!(job.corrected(), None);
    assert_eq!(
        job.take_replacement(identity),
        Err(CorrectionError::Cancelled)
    );
    assert_eq!(fixture.requests(), 5);
}

#[tokio::test]
async fn restart_retains_no_previous_report_and_a_stale_epoch_cannot_commit() {
    let mut first = job(1, "teh package");
    let first_identity = first.identity();
    let fixture = Fixture::serve(success_replies(&first, 8192, "the package"));
    let mut backend = ready_backend(&fixture);
    assert!(
        backend
            .correct_cancelable(&mut first, first_identity, CancellationToken::new(), |_| {
                true
            })
            .await
            .is_ok()
    );
    assert_eq!(first.corrected(), Some("the package"));
    assert_eq!(
        backend.last_run.as_ref().unwrap()["raw_output"],
        "the package"
    );
    assert_eq!(fixture.requests(), 5);

    // Restart: the previous epoch's report never survives, and nothing is admitted.
    backend.stop();
    assert_eq!(backend.state(), BackendState::Unloaded);
    assert_eq!(backend.last_run, None);

    // A result carrying the new epoch's revision can never complete the old job.
    let new_epoch = Identity {
        job: 2,
        model: 2,
        config: 2,
    };
    let mut stale = job(2, "teh package");
    assert_eq!(
        stale.complete(new_epoch, "the package", "stop", false),
        Err(CorrectionError::StaleResult)
    );
    assert_eq!(stale.corrected(), None);

    // A fresh backend for the new epoch runs its own job and keeps only its own report.
    let mut second = job(3, "teh package");
    let fixture = Fixture::serve(success_replies(&second, 8192, "the package"));
    let mut backend = ready_backend(&fixture);
    let identity = second.identity();
    assert!(
        backend
            .correct_cancelable(&mut second, identity, CancellationToken::new(), |_| true)
            .await
            .is_ok()
    );
    assert_eq!(second.corrected(), Some("the package"));
    assert_eq!(
        backend.last_run.as_ref().unwrap()["raw_output"],
        "the package"
    );
    assert_eq!(fixture.requests(), 5);
    backend.stop();
}

#[tokio::test]
async fn content_filter_keeps_the_backend_ready_for_the_next_job() {
    let mut refused = job(1, "teh package");
    let mut next = job(2, "teh package");
    let mut replies = setup_replies(&refused, 8192);
    replies.push(sse(
        &(content_event("the ", "content_filter") + "data: [DONE]\n\n")
    ));
    replies.extend(success_replies(&next, 8192, "the package"));
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    let identity = refused.identity();
    assert_eq!(
        backend
            .correct_cancelable(&mut refused, identity, CancellationToken::new(), |_| true)
            .await,
        Err(EngineError::Admission(CorrectionError::IncompleteOutput))
    );
    assert_eq!(backend.state(), BackendState::Ready);
    assert_eq!(backend.last_run, None);
    assert_eq!(refused.corrected(), None);
    assert_eq!(
        refused.take_replacement(identity),
        Err(CorrectionError::NotComplete)
    );
    let identity = next.identity();
    assert!(
        backend
            .correct_cancelable(&mut next, identity, CancellationToken::new(), |_| true)
            .await
            .is_ok()
    );
    assert_eq!(next.corrected(), Some("the package"));
    assert_eq!(backend.state(), BackendState::Ready);
    assert_eq!(fixture.requests(), 10);
    backend.stop();
}

#[tokio::test]
async fn tool_or_unknown_finish_is_a_job_failure_not_a_backend_fault() {
    for wire in [
        content_event("the package", "tool_calls"),
        content_event("the package", "function_call"),
        content_event("the package", "eos"),
    ] {
        let mut job = job(1, "teh package");
        let mut replies = setup_replies(&job, 8192);
        replies.push(sse(&wire));
        let fixture = Fixture::serve(replies);
        let mut backend = ready_backend(&fixture);
        let identity = job.identity();
        assert_eq!(
            backend
                .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| true)
                .await,
            Err(EngineError::Admission(CorrectionError::ProtocolFailure)),
            "wire {wire:?}"
        );
        assert_eq!(backend.state(), BackendState::Ready, "wire {wire:?}");
        assert_eq!(job.corrected(), None);
        assert_eq!(
            job.take_replacement(identity),
            Err(CorrectionError::NotComplete)
        );
        assert_eq!(fixture.requests(), 5);
        backend.stop();
    }
}

#[tokio::test]
async fn malformed_stream_marks_the_backend_error_and_admits_nothing() {
    let mut job = job(1, "teh package");
    let mut replies = setup_replies(&job, 8192);
    replies.push(sse("data: not-json\n\n"));
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    let identity = job.identity();
    assert_eq!(
        backend
            .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| true)
            .await,
        Err(EngineError::Protocol)
    );
    assert_eq!(backend.state(), BackendState::Error(EngineError::Protocol));
    assert_eq!(job.corrected(), None);
    assert_eq!(
        job.take_replacement(identity),
        Err(CorrectionError::NotComplete)
    );
    assert_eq!(fixture.requests(), 5);
    backend.stop();
}

#[tokio::test]
async fn one_transient_pre_stream_failure_is_retried_once() {
    let mut job = job(1, "teh package");
    let mut replies = setup_replies(&job, 8192);
    // First fresh completion attempt fails before any response body; the one bounded
    // retry then redoes the attempt and succeeds.
    replies.push(Reply::Raw(http(503, "text/plain", "busy")));
    replies.extend(success_replies(&job, 8192, "the package"));
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    let identity = job.identity();
    let mut displays = 0;
    assert!(
        backend
            .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| {
                displays += 1;
                true
            })
            .await
            .is_ok()
    );
    assert_eq!(job.corrected(), Some("the package"));
    assert_eq!(backend.state(), BackendState::Ready);
    assert_eq!(displays, 1);
    // Four setup requests, the failed completion, then the retried attempt's four setup
    // requests and its completion.
    assert_eq!(fixture.requests(), 10);
    backend.stop();
}

#[tokio::test]
async fn transient_retry_is_bounded_to_one() {
    let mut job = job(1, "teh package");
    let mut replies = setup_replies(&job, 8192);
    replies.push(Reply::Raw(http(503, "text/plain", "busy")));
    replies.extend(success_replies(&job, 8192, "unused"));
    // The retried attempt's completion also fails; there is no third attempt.
    replies[9] = Reply::Raw(http(503, "text/plain", "busy"));
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    let identity = job.identity();
    assert_eq!(
        backend
            .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| true)
            .await,
        Err(EngineError::Http)
    );
    assert_eq!(backend.state(), BackendState::Error(EngineError::Http));
    assert_eq!(job.corrected(), None);
    // Exactly two completion attempts: the original and the single retry, never a third.
    assert_eq!(fixture.requests(), 10);
    backend.stop();
}

#[tokio::test]
async fn no_retry_after_streamed_output_started() {
    let mut job = job(1, "teh package");
    let mut replies = setup_replies(&job, 8192);
    // One complete content event, then the transport fails mid-stream.
    replies.push(truncated_sse(&delta_event("the ")));
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    let identity = job.identity();
    let mut displays = 0;
    let result = backend
        .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| {
            displays += 1;
            true
        })
        .await;
    assert!(matches!(
        &result,
        Err(EngineError::Http | EngineError::Protocol)
    ));
    assert!(displays <= 1, "display callback ran {displays} times");
    assert_eq!(backend.state(), BackendState::Error(result.unwrap_err()));
    assert_eq!(job.corrected(), None);
    // No retry can follow started output, so the completion request happened once.
    assert_eq!(fixture.requests(), 5);
    backend.stop();
}
