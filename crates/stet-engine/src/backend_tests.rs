//! Owned-backend lifecycle, stale-result, streaming and finish-reason tests.
//!
//! Every server here is a scripted loopback fixture. No test in this module reaches a
//! network beyond 127.0.0.1, loads a model, or writes the clipboard.
use super::*;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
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
    /// Renders the incoming `/apply-template` `messages` array into `{"prompt": ...}`.
    EchoTemplate,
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
    /// Every request body, parsed, in the order the engine sent it.
    bodies: Arc<Mutex<Vec<Value>>>,
    server: Option<JoinHandle<()>>,
}

impl Fixture {
    fn serve(replies: Vec<Reply>) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let requests = Arc::new(AtomicUsize::new(0));
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let counter = requests.clone();
        let captured = bodies.clone();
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
                let body = read_request(&mut socket);
                let echoed_prompt = body["messages"]
                    .as_array()
                    .map(|turns| {
                        turns
                            .iter()
                            .filter_map(|turn| turn["content"].as_str())
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default();
                captured.lock().unwrap().push(body);
                counter.fetch_add(1, Ordering::SeqCst);
                let bytes = match reply {
                    Reply::Raw(response) => response,
                    Reply::Json(body) => http(200, "application/json", &body.to_string()),
                    Reply::EchoTemplate => http(
                        200,
                        "application/json",
                        &json!({"prompt": echoed_prompt}).to_string(),
                    ),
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
            bodies,
            server: Some(server),
        }
    }

    /// Wait for the scripted conversation and report how many requests the engine made.
    fn requests(mut self) -> usize {
        self.server.take().unwrap().join().unwrap();
        self.requests.load(Ordering::SeqCst)
    }

    /// Wait for the scripted conversation and report every parsed request body in order.
    fn bodies(mut self) -> Vec<Value> {
        self.server.take().unwrap().join().unwrap();
        std::mem::take(&mut *self.bodies.lock().unwrap())
    }
}

/// Read one request, including its JSON body; the raw shape is what a wire assertion needs.
fn read_request(socket: &mut TcpStream) -> Value {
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
    serde_json::from_slice(&body).unwrap_or(Value::Null)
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

fn structured_payload(job: &CorrectionJob, output: &str) -> String {
    if job.structured_notes() {
        json!({"notes": output}).to_string()
    } else {
        json!({"corrected": output}).to_string()
    }
}

fn structured_wire(job: &CorrectionJob, output: &str) -> String {
    complete_wire(&structured_payload(job, output))
}

/// The five setup requests a single-chunk unified correction makes before its completion request:
/// `/tokenize` (selection), `/slots`, `/apply-template`, `/tokenize` (prompt), `/tokenize` (chunk).
fn setup_replies(_job: &CorrectionJob, capacity: usize) -> Vec<Reply> {
    vec![
        Reply::Json(json!({"tokens":[1]})),
        Reply::Json(json!([{"n_ctx":capacity}])),
        Reply::EchoTemplate,
        Reply::Json(json!({"tokens":[1]})),
        Reply::Json(json!({"tokens":[1]})),
        Reply::Json(json!({"tokens":[1]})),
    ]
}

fn success_replies(job: &CorrectionJob, capacity: usize, output: &str) -> Vec<Reply> {
    let mut replies = setup_replies(job, capacity);
    replies.push(sse(&structured_wire(job, output)));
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
        fell_back_to_cpu: false,
        requests: Arc::new(std::sync::Mutex::new(Vec::new())),
        backend_help: String::new(),
        arguments: Vec::new(),
        startup_requests: Vec::new(),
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
        hardware: LaunchHardware::default(),
        properties: Value::Null,
        last_run: None,
        retries: 0,
    }
}

fn ready_backend(fixture: &Fixture) -> OwnedBackend {
    test_backend(fixture.address, BackendState::Ready, Duration::from_secs(5))
}

fn each_line_replies(correction: &CorrectionJob, outputs: &[&str]) -> Vec<Reply> {
    let mut replies = vec![
        Reply::Json(json!({"tokens":[1]})),
        Reply::Json(json!([{"n_ctx":8192}])),
    ];
    let plan = chunk::each_line(correction.masked_original());
    for (_, output) in plan
        .iter()
        .filter(|part| !part.content.is_empty())
        .zip(outputs)
    {
        replies.extend([
            Reply::EchoTemplate,
            Reply::Json(json!({"tokens":[1]})),
            Reply::Json(json!({"tokens":[1]})),
            Reply::Json(json!({"tokens":[1]})),
            sse(&structured_wire(correction, output)),
        ]);
    }
    replies
}

#[tokio::test]
async fn explicit_each_line_recovery_corrects_without_sending_or_losing_source_separators() {
    let source = "\n \r\nI recieved.\r\n\r\nIt arived.\r\n";
    let mut correction = job(1, source);
    let fixture = Fixture::serve(each_line_replies(
        &correction,
        &["I received.", "It arrived."],
    ));
    let mut backend = ready_backend(&fixture);
    let identity = correction.identity();
    let report = backend
        .correct_each_line_cancelable_sampled_with_reset(
            &mut correction,
            identity,
            Sampling::default(),
            CancellationToken::new(),
            |_| true,
            |_| true,
        )
        .await
        .unwrap();
    let expected = "\n \r\nI received.\r\n\r\nIt arrived.\r\n";
    assert_eq!(correction.corrected(), Some(expected));
    assert_eq!(report["correction_route"], "each_line");
    assert_eq!(fixture.requests(), 12);
    assert_eq!(correction.take_replacement(identity).unwrap(), expected);
    assert_eq!(
        correction.take_replacement(identity),
        Err(CorrectionError::AlreadyAttempted)
    );
    backend.stop();
}

#[tokio::test]
async fn explicit_each_line_recovery_refuses_added_layout_and_dropped_protection() {
    for marker_failure in [false, true] {
        let source = if marker_failure {
            "I recieved https://example.test/a.\nIt arived."
        } else {
            "I recieved.\nIt arived."
        };
        let mut correction = job(1, source);
        let outputs = if marker_failure {
            vec!["I received."]
        } else {
            vec!["I received.\nAdded line.", "It arrived."]
        };
        let fixture = Fixture::serve(each_line_replies(&correction, &outputs));
        let mut backend = ready_backend(&fixture);
        let identity = correction.identity();
        let result = backend
            .correct_each_line_cancelable_sampled_with_reset(
                &mut correction,
                identity,
                Sampling::default(),
                CancellationToken::new(),
                |_| true,
                |_| true,
            )
            .await;
        let expected = if marker_failure {
            stet_v2_core::protection::ProtectionError::MarkerMismatch
        } else {
            stet_v2_core::protection::ProtectionError::LayoutMismatch
        };
        assert_eq!(
            result,
            Err(EngineError::Admission(CorrectionError::Protection(
                expected
            )))
        );
        assert!(correction.corrected().is_none());
        assert_eq!(correction.original(), source);
        assert!(
            backend.last_run.is_some(),
            "a refused model response remains diagnosable"
        );
        assert_eq!(backend.state(), BackendState::Ready);
        backend.stop();
    }
}

#[tokio::test]
async fn structured_notes_reaches_the_same_complete_stream_and_native_authority_gates() {
    let identity = Identity {
        job: 1,
        model: 1,
        config: 1,
    };
    let source = "The budget is due Friday. Amr owns the vendor call.";
    let mut notes = CorrectionJob::with_task(
        identity,
        stet_v2_core::protection::full_correction(source, &[]).unwrap(),
        stet_v2_core::correction::Task::NotesProse,
    );
    let draft = "# Meeting\n\n- The budget is due Friday.\n- Amr owns the vendor call.";
    let fixture = Fixture::serve(success_replies(&notes, 8192, draft));
    let mut backend = ready_backend(&fixture);
    backend
        .correct_cancelable(&mut notes, identity, CancellationToken::new(), |_| true)
        .await
        .unwrap();
    assert_eq!(notes.corrected(), Some(draft));
    assert_eq!(notes.original(), source);
    assert_eq!(notes.take_replacement(identity).unwrap(), draft);
    assert_eq!(
        notes.take_replacement(identity),
        Err(CorrectionError::AlreadyAttempted)
    );
    let trace = backend.requests.lock().unwrap().clone();
    let bodies = fixture.bodies();
    assert_eq!(bodies.len(), 7);
    // GET /slots has no body; every outgoing POST is captured from the same value
    // handed to reqwest, including all exact message and tokenization text.
    let posted: Vec<_> = bodies.into_iter().filter(|body| !body.is_null()).collect();
    assert_eq!(
        trace
            .iter()
            .filter(|request| !request["body"].is_null())
            .map(|request| request["body"].clone())
            .collect::<Vec<_>>(),
        posted
    );
    assert!(trace.iter().any(|request| {
        request["rendered_prompt"]
            .as_str()
            .is_some_and(|prompt| prompt.contains(source))
    }));
    assert_eq!(
        trace.last().unwrap()["body"]["stream_options"]["include_usage"],
        true
    );
    backend.stop();
}

#[tokio::test]
async fn length_retry_increases_reservation_and_resets_the_partial_presentation() {
    let mut source = job(1, "teh package");
    let identity = source.identity();
    let mut replies = setup_replies(&source, 8192);
    replies.extend([
        sse(&(content_event("{\"corrected\":\"unfinished", "length") + "data: [DONE]\n\n")),
        Reply::Json(json!([{"n_ctx":8192}])),
        sse(&structured_wire(&source, "the package")),
    ]);
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    let displayed = std::cell::RefCell::new(String::new());
    let resets = std::cell::Cell::new(0);
    let report = backend
        .correct_cancelable_sampled_with_reset(
            &mut source,
            identity,
            Sampling::default(),
            CancellationToken::new(),
            |delta| {
                displayed.borrow_mut().push_str(delta);
                true
            },
            |prefix| {
                *displayed.borrow_mut() = prefix.to_owned();
                resets.set(resets.get() + 1);
                true
            },
        )
        .await
        .unwrap();
    assert_eq!(source.corrected(), Some("the package"));
    assert_eq!(*displayed.borrow(), "the package");
    assert_eq!(resets.get(), 1);
    assert_eq!(
        report["chunk_reports"][0]["completion_attempts"][0]["raw_output"],
        "{\"corrected\":\"unfinished"
    );
    assert_eq!(report["requested"]["output_tokens"], 512);
    let bodies = fixture.bodies();
    assert_eq!(bodies.len(), 9);
    assert_eq!(bodies[6]["max_tokens"], 256);
    assert_eq!(bodies[8]["max_tokens"], 512);
    assert_eq!(bodies[6]["messages"], bodies[8]["messages"]);
    backend.stop();
}

#[tokio::test]
async fn length_retry_is_single_use_and_a_filtered_result_never_retries() {
    for finish in ["length", "content_filter"] {
        let mut source = job(1, "teh package");
        let identity = source.identity();
        let mut replies = setup_replies(&source, 8192);
        replies.push(sse(
            &(content_event("unfinished", finish) + "data: [DONE]\n\n")
        ));
        if finish == "length" {
            replies.push(Reply::Json(json!([{"n_ctx":8192}])));
            replies.push(sse(
                &(content_event("still unfinished", "length") + "data: [DONE]\n\n")
            ));
        }
        let fixture = Fixture::serve(replies);
        let mut backend = ready_backend(&fixture);
        assert_eq!(
            backend
                .correct_cancelable(&mut source, identity, CancellationToken::new(), |_| true)
                .await,
            Err(EngineError::Admission(CorrectionError::IncompleteOutput))
        );
        assert_eq!(source.corrected(), None);
        assert_eq!(
            source.take_replacement(identity),
            Err(CorrectionError::NotComplete)
        );
        assert_eq!(backend.state(), BackendState::Ready);
        assert_eq!(fixture.requests(), if finish == "length" { 9 } else { 7 });
        backend.stop();
    }
}

#[tokio::test]
async fn length_retry_refuses_without_capacity_and_reset_can_cancel_before_regeneration() {
    for capacity in [321, 8192] {
        let mut source = job(1, "teh package");
        let identity = source.identity();
        let mut replies = setup_replies(&source, 8192);
        replies.push(sse(
            &(content_event("unfinished", "length") + "data: [DONE]\n\n")
        ));
        replies.push(Reply::Json(json!([{"n_ctx":capacity}])));
        let fixture = Fixture::serve(replies);
        let mut backend = ready_backend(&fixture);
        let result = backend
            .correct_cancelable_sampled_with_reset(
                &mut source,
                identity,
                Sampling::default(),
                CancellationToken::new(),
                |_| true,
                |_| false,
            )
            .await;
        assert_eq!(
            result,
            Err(if capacity == 321 {
                EngineError::Admission(CorrectionError::IncompleteOutput)
            } else {
                EngineError::Cancelled
            })
        );
        assert_eq!(source.corrected(), None);
        assert!(source.take_replacement(identity).is_err());
        assert_eq!(fixture.requests(), 8);
        backend.stop();
    }
}

#[tokio::test]
async fn length_without_done_is_a_protocol_failure_with_no_regeneration() {
    let mut source = job(1, "teh package");
    let identity = source.identity();
    let mut replies = setup_replies(&source, 8192);
    replies.push(sse(&content_event("unfinished", "length")));
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    assert_eq!(
        backend
            .correct_cancelable(&mut source, identity, CancellationToken::new(), |_| true)
            .await,
        Err(EngineError::Protocol)
    );
    assert_eq!(source.corrected(), None);
    assert_eq!(fixture.requests(), 7);
    backend.stop();
}

#[tokio::test]
async fn transport_failure_after_an_empty_length_attempt_cannot_restart_the_job() {
    let mut source = job(1, "teh package");
    let identity = source.identity();
    let mut replies = setup_replies(&source, 8192);
    replies.extend([
        sse("data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"length\"}]}\n\ndata: [DONE]\n\n"),
        Reply::Json(json!([{"n_ctx":8192}])),
        Reply::Raw(http(500, "application/json", "{}")),
    ]);
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    assert_eq!(
        backend
            .correct_cancelable(&mut source, identity, CancellationToken::new(), |_| true)
            .await,
        Err(EngineError::BackendStatus {
            endpoint: "/v1/chat/completions",
            status: 500,
        })
    );
    assert_eq!(source.corrected(), None);
    assert_eq!(backend.retries, 0);
    assert_eq!(fixture.requests(), 9);
    backend.stop();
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
        fell_back_to_cpu: false,
        requests: Arc::new(std::sync::Mutex::new(Vec::new())),
        backend_help: String::new(),
        arguments: Vec::new(),
        startup_requests: Vec::new(),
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
        hardware: LaunchHardware::default(),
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
async fn callback_cancel_mid_stream_keeps_the_backend_ready_and_admits_nothing() {
    let mut job_first = job(1, "teh package");
    let mut next = job(2, "teh package");
    let mut replies = setup_replies(&job_first, 8192);
    replies.push(sse(&delta_event("{\"corrected\":\"the ")));
    replies.extend(success_replies(&next, 8192, "the package"));
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    let identity = job_first.identity();
    let mut displays = 0;
    assert_eq!(
        backend
            .correct_cancelable(&mut job_first, identity, CancellationToken::new(), |_| {
                displays += 1;
                false
            })
            .await,
        Err(EngineError::Cancelled)
    );
    assert_eq!(displays, 1);
    assert_eq!(backend.state(), BackendState::Ready);
    assert!(backend.process.is_some());
    assert_eq!(backend.last_run, None);
    assert_eq!(job_first.corrected(), None);
    assert_eq!(
        job_first.take_replacement(identity),
        Err(CorrectionError::Cancelled)
    );
    let next_id = next.identity();
    assert!(
        backend
            .correct_cancelable(&mut next, next_id, CancellationToken::new(), |_| true)
            .await
            .is_ok()
    );
    assert_eq!(next.corrected(), Some("the package"));
    assert_eq!(fixture.requests(), 14);
    backend.stop();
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
    assert_eq!(fixture.requests(), 7);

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
    assert_eq!(fixture.requests(), 7);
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
    assert_eq!(fixture.requests(), 14);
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
        assert_eq!(fixture.requests(), 7);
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
    assert_eq!(fixture.requests(), 7);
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
    // Five setup requests, the failed completion, then the retried attempt's five setup
    // requests and its completion.
    assert_eq!(fixture.requests(), 14);
    backend.stop();
}

#[tokio::test]
async fn transient_retry_is_bounded_to_one() {
    let mut job = job(1, "teh package");
    let mut replies = setup_replies(&job, 8192);
    replies.push(Reply::Raw(http(503, "text/plain", "busy")));
    replies.extend(success_replies(&job, 8192, "unused"));
    // The retried attempt's completion also fails; there is no third attempt.
    replies[13] = Reply::Raw(http(503, "text/plain", "busy"));
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    let identity = job.identity();
    assert_eq!(
        backend
            .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| true)
            .await,
        Err(EngineError::BackendStatus {
            endpoint: "/v1/chat/completions",
            status: 503,
        })
    );
    assert_eq!(
        backend.state(),
        BackendState::Error(EngineError::BackendStatus {
            endpoint: "/v1/chat/completions",
            status: 503,
        })
    );
    assert_eq!(job.corrected(), None);
    // Exactly two completion attempts: the original and the single retry, never a third.
    assert_eq!(fixture.requests(), 14);
    backend.stop();
}

#[tokio::test]
async fn no_retry_after_streamed_output_started() {
    let mut job = job(1, "teh package");
    let mut replies = setup_replies(&job, 8192);
    // One complete content event, then the transport fails mid-stream.
    replies.push(truncated_sse(&delta_event("{\"corrected\":\"the ")));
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
    assert_eq!(fixture.requests(), 7);
    backend.stop();
}

#[tokio::test]
async fn invalid_tokenizer_ids_refuse_admission_before_generation() {
    for tokens in [
        json!([]),
        json!([null]),
        json!([-1]),
        json!([1.5]),
        json!(["1"]),
    ] {
        for invalid_index in [0, 3, 4] {
            let mut job = job(1, "teh package");
            let mut replies = setup_replies(&job, 8192);
            replies[invalid_index] = Reply::Json(json!({"tokens": tokens}));
            replies.truncate(invalid_index + 1);
            let fixture = Fixture::serve(replies);
            let mut backend = ready_backend(&fixture);
            let identity = job.identity();
            let mut displayed = false;
            assert_eq!(
                backend
                    .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| {
                        displayed = true;
                        true
                    })
                    .await,
                Err(EngineError::Protocol),
            );
            assert!(!displayed);
            assert_eq!(job.corrected(), None);
            assert_eq!(fixture.requests(), invalid_index + 1);
            backend.stop();
        }
    }
}

#[tokio::test]
async fn chat_token_cancellation_keeps_the_backend_ready_for_a_fresh_turn() {
    let messages = json!([{"role":"user","content":"Say something long."}]);
    let mut replies = chat_setup(&messages, 4096);
    replies.push(sse(&complete_wire("Cancelled answer.")));
    replies.extend(chat_setup(&messages, 4096));
    replies.push(sse(&complete_wire("Fresh answer.")));
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    let cancel = CancellationToken::new();
    let signal = cancel.clone();
    assert_eq!(
        backend
            .converse_cancelable_sampled(&messages, Sampling::default(), cancel, |_| {
                signal.cancel();
                true
            })
            .await,
        Err(EngineError::Cancelled),
    );
    assert_eq!(backend.state(), BackendState::Ready);
    let report = backend
        .converse_cancelable_sampled(
            &messages,
            Sampling::default(),
            CancellationToken::new(),
            |_| true,
        )
        .await
        .unwrap();
    assert_eq!(report["raw_output"], "Fresh answer.");
    assert_eq!(fixture.requests(), 8);
    backend.stop();
}

#[tokio::test]
async fn correction_cancel_during_last_display_never_leaves_an_eligible_proof() {
    let mut job = job(1, "teh package");
    let fixture = Fixture::serve(success_replies(&job, 8192, "the package"));
    let mut backend = ready_backend(&fixture);
    let identity = job.identity();
    let cancel = CancellationToken::new();
    let signal = cancel.clone();
    let result = backend
        .correct_cancelable(&mut job, identity, cancel, |_| {
            signal.cancel();
            true
        })
        .await;
    assert_eq!(result.map(|_| ()), Err(EngineError::Cancelled));
    assert_eq!(job.corrected(), None);
    assert_eq!(
        job.take_replacement(identity),
        Err(CorrectionError::Cancelled)
    );
    assert_eq!(backend.state(), BackendState::Ready);
    assert_eq!(fixture.requests(), 7);
    backend.stop();
}
/// The three setup requests a chat request makes before its completion request.
fn chat_setup(messages: &Value, capacity: usize) -> Vec<Reply> {
    let prompt = messages
        .as_array()
        .expect("array turns")
        .iter()
        .map(|turn| turn["content"].as_str().expect("text turn"))
        .collect::<Vec<_>>()
        .join("\n");
    vec![
        Reply::Json(json!({"prompt": prompt})),
        Reply::Json(json!({"tokens":[1]})),
        Reply::Json(json!([{"n_ctx": capacity}])),
    ]
}

#[test]
fn chat_route_streams_a_reply_through_the_owned_backend() {
    let messages = json!([
        {"role":"system","content":"Answer only."},
        {"role":"user","content":"What is Stet?"}
    ]);
    let mut replies = chat_setup(&messages, 4096);
    replies.push(sse(&complete_wire("A local corrector.")));
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    let mut streamed = String::new();
    let report = backend
        .converse(&messages, 0.2, 5, |chunk| {
            streamed.push_str(chunk);
            true
        })
        .unwrap();
    assert_eq!(report["chat"], true);
    assert_eq!(report["raw_output"], "A local corrector.");
    assert_eq!(report["finish_reason"], "stop");
    assert_eq!(report["effective"]["temperature"], 0.2);
    assert_eq!(report["effective"]["top_k"], 5);
    assert_eq!(streamed, "A local corrector.");
    // The reply is text: no correction document or replacement eligibility exists.
    assert!(report.get("selected_content_tokens").is_none());
    assert_eq!(backend.state(), BackendState::Ready);
    assert_eq!(fixture.requests(), 4);
    backend.stop();
}

#[test]
fn an_empty_chat_reply_refuses_without_poisoning_the_next_turn() {
    let messages = json!([{"role":"user", "content":"Say something."}]);
    let mut replies = chat_setup(&messages, 4096);
    replies.push(sse(&complete_wire("")));
    replies.extend(chat_setup(&messages, 4096));
    replies.push(sse(&complete_wire("A reply.")));
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    assert_eq!(
        backend.converse(&messages, 0.0, 1, |_| true),
        Err(EngineError::Admission(CorrectionError::Protection(
            stet_v2_core::protection::ProtectionError::EmptyOutput
        )))
    );
    assert_eq!(backend.state(), BackendState::Ready);
    let report = backend.converse(&messages, 0.0, 1, |_| true).unwrap();
    assert_eq!(report["raw_output"], "A reply.");
    assert_eq!(backend.state(), BackendState::Ready);
    backend.stop();
}

#[test]
fn chat_cancel_mid_stream_keeps_the_backend_ready_and_admits_no_reply() {
    let messages = json!([{"role":"user","content":"Say something long."}]);
    let mut replies = chat_setup(&messages, 4096);
    replies.push(sse(&delta_event("partial reply")));
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    let mut displays = 0;
    let result = backend.converse(&messages, 0.0, 1, |_| {
        displays += 1;
        false
    });
    assert_eq!(result, Err(EngineError::Cancelled));
    assert_eq!(displays, 1);
    // Cancelling a chat turn never reaps the shared backend and grants no reply.
    assert_eq!(backend.state(), BackendState::Ready);
    assert!(backend.process.is_some());
    assert_eq!(backend.last_run, None);
    assert_eq!(fixture.requests(), 4);
    backend.stop();
}

#[tokio::test]
async fn unset_sampling_inherits_model_defaults_and_enforces_repeat_penalty_one() {
    let mut job = job(1, "teh package");
    let fixture = Fixture::serve(success_replies(&job, 8192, "the package"));
    let mut backend = ready_backend(&fixture);
    let identity = job.identity();
    assert!(
        backend
            .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| true)
            .await
            .is_ok()
    );
    let bodies = fixture.bodies();
    assert_eq!(bodies.len(), 7);
    // Unset sampling omits temperature/top_k/top_p/min_p so llama-server applies the model's
    // own defaults, while universally enforcing repeat_penalty=1.0 and strict JSON schema.
    let completion = &bodies[6];
    assert_eq!(completion["stream"], true);
    assert_eq!(completion["cache_prompt"], true);
    assert_eq!(completion["repeat_penalty"], 1.0);
    assert_eq!(completion["max_tokens"], 256);
    assert_eq!(completion["stream_options"]["include_usage"], true);
    assert!(completion.get("temperature").is_none());
    assert!(completion.get("top_k").is_none());
    assert!(completion.get("top_p").is_none());
    assert!(completion.get("min_p").is_none());
    assert_eq!(
        completion["response_format"]["json_schema"]["schema"]["required"],
        json!(["corrected"])
    );
    let requested = &backend.last_run.as_ref().unwrap()["requested"];
    assert_eq!(requested["repeat_penalty"], 1.0);
    assert!(requested.get("temperature").is_none());
    assert!(requested.get("top_k").is_none());
    assert!(requested.get("top_p").is_none());
    assert!(requested.get("min_p").is_none());
    backend.stop();
}

#[tokio::test]
async fn supplied_sampling_reaches_the_request_body_and_the_report() {
    let mut job = job(1, "teh package");
    let fixture = Fixture::serve(success_replies(&job, 8192, "the package"));
    let mut backend = ready_backend(&fixture);
    let sampling = Sampling {
        temperature: Some(0.7),
        top_k: Some(40),
        top_p: Some(0.9),
        min_p: Some(0.05),
    };
    let identity = job.identity();
    assert!(
        backend
            .correct_cancelable_sampled(
                &mut job,
                identity,
                sampling,
                CancellationToken::new(),
                |_| true
            )
            .await
            .is_ok()
    );
    let bodies = fixture.bodies();
    // The scripted loopback server received the caller's values exactly as supplied.
    assert_eq!(bodies[6]["temperature"], 0.7);
    assert_eq!(bodies[6]["top_k"], 40);
    assert_eq!(bodies[6]["top_p"], 0.9);
    assert_eq!(bodies[6]["min_p"], 0.05);
    assert_eq!(bodies[6]["repeat_penalty"], 1.0);
    // Nothing was clamped or rewritten: the report names the values that were sent.
    let requested = &backend.last_run.as_ref().unwrap()["requested"];
    assert_eq!(requested["temperature"], 0.7);
    assert_eq!(requested["top_k"], 40);
    assert_eq!(requested["top_p"], 0.9);
    assert_eq!(requested["min_p"], 0.05);
    assert_eq!(job.corrected(), Some("the package"));
    backend.stop();
}

#[tokio::test]
async fn diagnostics_report_requested_launch_hardware_without_effective_claims() {
    let mut job = job(1, "teh package");
    let fixture = Fixture::serve(success_replies(&job, 8192, "the package"));
    let mut backend = ready_backend(&fixture);
    backend.hardware = LaunchHardware {
        gpu_layers: Some(99),
        flash_attention: FlashAttention::Off,
    };
    let identity = job.identity();
    assert!(
        backend
            .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| true)
            .await
            .is_ok()
    );
    let last_run = backend.last_run.as_ref().unwrap();
    let hardware = &last_run["requested"]["launch_hardware"];
    assert_eq!(hardware["status"], "requested");
    assert_eq!(hardware["gpu_layers"], 99);
    assert_eq!(hardware["flash_attention"], "off");
    assert!(hardware.get("effective").is_none());
    assert!(last_run.get("effective_gpu_layers").is_none());
    assert!(last_run.get("effective_flash_attention").is_none());
    backend.stop();
}

#[tokio::test]
async fn invalid_sampling_is_a_typed_error_before_transport_or_state_change() {
    for (sampling, expected) in [
        (
            Sampling {
                temperature: Some(-0.1),
                ..Sampling::default()
            },
            SamplingError::Temperature,
        ),
        (
            Sampling {
                temperature: Some(2.1),
                ..Sampling::default()
            },
            SamplingError::Temperature,
        ),
        (
            Sampling {
                temperature: Some(f64::NAN),
                ..Sampling::default()
            },
            SamplingError::Temperature,
        ),
        (
            Sampling {
                temperature: Some(f64::INFINITY),
                ..Sampling::default()
            },
            SamplingError::Temperature,
        ),
        (
            Sampling {
                top_k: Some(0),
                ..Sampling::default()
            },
            SamplingError::TopK,
        ),
        (
            Sampling {
                top_k: Some(65_537),
                ..Sampling::default()
            },
            SamplingError::TopK,
        ),
        (
            Sampling {
                top_p: Some(f64::NAN),
                ..Sampling::default()
            },
            SamplingError::TopP,
        ),
        (
            Sampling {
                top_p: Some(1.5),
                ..Sampling::default()
            },
            SamplingError::TopP,
        ),
        (
            Sampling {
                min_p: Some(-0.5),
                ..Sampling::default()
            },
            SamplingError::MinP,
        ),
        (
            Sampling {
                min_p: Some(f64::NAN),
                ..Sampling::default()
            },
            SamplingError::MinP,
        ),
    ] {
        let mut job = job(1, "teh package");
        job.complete(job.identity(), "the package", "stop", false)
            .unwrap();
        let fixture = Fixture::serve(vec![]);
        let mut backend = ready_backend(&fixture);
        let identity = job.identity();
        assert_eq!(
            backend
                .correct_cancelable_sampled(
                    &mut job,
                    identity,
                    sampling,
                    CancellationToken::new(),
                    |_| true
                )
                .await,
            Err(EngineError::Sampling(expected))
        );
        // Refused before any transport, with the previous proof and the state table intact.
        assert_eq!(fixture.requests(), 0);
        assert_eq!(backend.state(), BackendState::Ready);
        assert_eq!(job.corrected(), Some("the package"));
        assert_eq!(job.take_replacement(identity).unwrap(), "the package");
        backend.stop();
    }
}

#[tokio::test]
async fn chat_sampling_reaches_the_request_body_and_the_report() {
    let messages = json!([{"role":"user","content":"Say hi."}]);
    let mut replies = chat_setup(&messages, 4096);
    replies.push(sse(&complete_wire("Hi.")));
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    let sampling = Sampling {
        temperature: Some(0.8),
        top_k: Some(40),
        top_p: Some(0.95),
        min_p: Some(0.05),
    };
    let report = backend
        .converse_cancelable_sampled(&messages, sampling, CancellationToken::new(), |_| true)
        .await
        .unwrap();
    let bodies = fixture.bodies();
    assert_eq!(bodies[3]["temperature"], 0.8);
    assert_eq!(bodies[3]["top_k"], 40);
    assert_eq!(bodies[3]["top_p"], 0.95);
    assert_eq!(bodies[3]["min_p"], 0.05);
    assert_eq!(report["effective"]["temperature"], 0.8);
    assert_eq!(report["effective"]["top_k"], 40);
    assert_eq!(report["effective"]["top_p"], 0.95);
    assert_eq!(report["effective"]["min_p"], 0.05);
    assert_eq!(report["raw_output"], "Hi.");
    assert_eq!(backend.state(), BackendState::Ready);
    backend.stop();
}

#[tokio::test]
async fn chat_unset_sampling_keeps_the_previous_request_and_invalid_values_are_typed() {
    let messages = json!([{"role":"user","content":"Say hi."}]);
    let mut replies = chat_setup(&messages, 4096);
    replies.push(sse(&complete_wire("Hi.")));
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    assert!(
        backend
            .converse_cancelable(&messages, 0.0, 1, CancellationToken::new(), |_| true)
            .await
            .is_ok()
    );
    // The un-sampled chat request is exactly the previous bytes: temperature 0.0, top_k 1
    // and no top_p/min_p key.
    assert_eq!(
        fixture.bodies()[3],
        json!({"messages": messages, "stream": true,
            "temperature": 0.0, "top_k": 1, "max_tokens": 1024})
    );
    backend.stop();

    // An invalid sampler value never reaches the wire and never moves the state table.
    let messages = json!([{"role":"user","content":"Say hi."}]);
    let fixture = Fixture::serve(vec![]);
    let mut backend = ready_backend(&fixture);
    assert_eq!(
        backend
            .converse_cancelable_sampled(
                &messages,
                Sampling {
                    temperature: Some(f64::NAN),
                    ..Sampling::default()
                },
                CancellationToken::new(),
                |_| true
            )
            .await,
        Err(EngineError::Sampling(SamplingError::Temperature))
    );
    assert_eq!(fixture.requests(), 0);
    assert_eq!(backend.state(), BackendState::Ready);
    backend.stop();
}

#[tokio::test]
async fn recover_if_healthy_recovers_ready_when_health_200_and_child_live() {
    let fixture = Fixture::serve(vec![Reply::Raw(http(
        200,
        "application/json",
        "{\"status\":\"ok\"}",
    ))]);
    let mut backend = ready_backend(&fixture);
    backend.state = BackendState::Error(EngineError::Http);
    assert!(backend.recover_if_healthy().await);
    assert_eq!(backend.state(), BackendState::Ready);
    // Already Ready returns true without sending another /health probe.
    assert!(backend.recover_if_healthy().await);
    assert_eq!(fixture.requests(), 1);
    backend.stop();
}

#[tokio::test]
async fn recover_if_healthy_transitions_to_exited_when_child_exited() {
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
    while process.exit_code().unwrap().is_none() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let fixture = Fixture::serve(vec![]);
    let mut backend = ready_backend(&fixture);
    backend.stop();
    backend.process = Some(process);
    for state in [BackendState::Ready, BackendState::Error(EngineError::Http)] {
        backend.state = state;
        assert!(!backend.recover_if_healthy().await);
        assert!(matches!(
            backend.state(),
            BackendState::Error(EngineError::Exited(_))
        ));
    }
    assert_eq!(fixture.requests(), 0);
}

#[tokio::test]
async fn recover_if_healthy_returns_false_when_health_fails() {
    let fixture = Fixture::serve(vec![Reply::Raw(http(503, "text/plain", "loading"))]);
    let mut backend = ready_backend(&fixture);
    backend.state = BackendState::Error(EngineError::Protocol);
    assert!(!backend.recover_if_healthy().await);
    assert_eq!(backend.state(), BackendState::Error(EngineError::Protocol));
    assert_eq!(fixture.requests(), 1);
    backend.stop();
}

#[tokio::test]
async fn recheck_cuda_device_stops_and_errors_when_gpu_residency_lost_despite_alive_child() {
    let fixture = Fixture::serve(Vec::new());
    let mut backend = ready_backend(&fixture);
    let process = backend.process.as_mut().unwrap();
    process.set_hardware_context(true, BackendDevice::Auto);
    process.mark_gpu_compute();
    process.set_gpu_probe_override(Some(Some(false)));

    assert!(backend.recheck_cuda_device().await);
    assert_eq!(
        backend.state(),
        BackendState::Error(EngineError::DeviceUnavailable)
    );
    assert!(backend.process.is_none());
}

#[tokio::test]
async fn recheck_cuda_device_preserves_ready_when_nvml_probe_inconclusive() {
    let fixture = Fixture::serve(Vec::new());
    let mut backend = ready_backend(&fixture);
    let process = backend.process.as_mut().unwrap();
    process.set_hardware_context(true, BackendDevice::Auto);
    process.mark_gpu_compute();
    process.set_gpu_probe_override(Some(None));

    assert!(!backend.recheck_cuda_device().await);
    assert_eq!(backend.state(), BackendState::Ready);
    backend.stop();
}

#[tokio::test]
async fn recover_if_healthy_refuses_health_200_when_gpu_residency_lost() {
    let fixture = Fixture::serve(vec![Reply::Json(json!({"status": "ok"}))]);
    let mut backend = ready_backend(&fixture);
    backend.state = BackendState::Error(EngineError::Http);
    let process = backend.process.as_mut().unwrap();
    process.set_hardware_context(true, BackendDevice::Auto);
    process.mark_gpu_compute();
    process.set_gpu_probe_override(Some(Some(false)));

    assert!(!backend.recover_if_healthy().await);
    assert_eq!(
        backend.state(),
        BackendState::Error(EngineError::DeviceUnavailable)
    );
    assert!(backend.process.is_none());
    assert_eq!(fixture.requests(), 1);

    let ready_fixture = Fixture::serve(Vec::new());
    let mut ready_gpu_lost = ready_backend(&ready_fixture);
    let process = ready_gpu_lost.process.as_mut().unwrap();
    process.set_hardware_context(true, BackendDevice::Cuda);
    process.mark_gpu_compute();
    process.set_gpu_probe_override(Some(Some(false)));

    assert!(!ready_gpu_lost.recover_if_healthy().await);
    assert_eq!(
        ready_gpu_lost.state(),
        BackendState::Error(EngineError::DeviceUnavailable)
    );
}

#[tokio::test]
async fn recover_if_healthy_recovers_when_nvml_probe_inconclusive() {
    let fixture = Fixture::serve(vec![Reply::Json(json!({"status": "ok"}))]);
    let mut backend = ready_backend(&fixture);
    backend.state = BackendState::Error(EngineError::Http);
    let process = backend.process.as_mut().unwrap();
    process.set_hardware_context(true, BackendDevice::Auto);
    process.mark_gpu_compute();
    process.set_gpu_probe_override(Some(None));

    assert!(backend.recover_if_healthy().await);
    assert_eq!(backend.state(), BackendState::Ready);
    assert_eq!(fixture.requests(), 1);
    backend.stop();
}

#[test]
fn host_has_cuda_is_cpu_degraded_and_hardware_observation_additive_keys() {
    let fixture = Fixture::serve(Vec::new());
    let mut backend = ready_backend(&fixture);
    assert!(!backend.host_has_cuda());
    assert!(!backend.is_cpu_degraded());
    let initial = backend.hardware_observation();
    assert_eq!(initial["placement"], "unknown");
    assert_eq!(initial["fell_back_to_cpu"], false);
    assert_eq!(initial["live_gpu_active"], Value::Null);

    {
        let process = backend.process.as_mut().unwrap();
        process.set_hardware_context(true, BackendDevice::Auto);
        process.set_gpu_probe_override(Some(Some(false)));
    }
    assert!(backend.host_has_cuda());
    assert!(backend.is_cpu_degraded());
    let degraded = backend.hardware_observation();
    assert_eq!(degraded["live_gpu_active"], false);

    {
        let process = backend.process.as_mut().unwrap();
        process.set_gpu_probe_override(Some(Some(true)));
    }
    assert!(!backend.is_cpu_degraded());
    assert_eq!(backend.hardware_observation()["live_gpu_active"], true);

    {
        let process = backend.process.as_mut().unwrap();
        process.set_hardware_context(true, BackendDevice::Cpu);
        process.set_gpu_probe_override(Some(Some(false)));
    }
    assert!(!backend.is_cpu_degraded());
    assert_eq!(
        backend.hardware_observation()["live_gpu_active"],
        Value::Null
    );

    backend.fell_back_to_cpu = true;
    assert!(backend.is_cpu_degraded());
    let fallback = backend.hardware_observation();
    assert_eq!(fallback["placement"], "cpu");
    assert_eq!(fallback["fell_back_to_cpu"], true);
    assert_eq!(fallback["live_gpu_active"], false);

    backend.stop();
    let unloaded = backend.hardware_observation();
    assert_eq!(unloaded["placement"], "cpu");
    assert_eq!(unloaded["fell_back_to_cpu"], true);
    assert_eq!(unloaded["live_gpu_active"], Value::Null);
}

#[tokio::test]
async fn generic_multiline_layout_mismatch_falls_back_to_each_line() {
    let source = "I recieved.\nIt arived.";
    let mut correction = job(1, source);
    let mut replies = success_replies(&correction, 8192, "I received. It arrived.");
    replies.extend(
        each_line_replies(&correction, &["I received.", "It arrived."])
            .into_iter()
            .skip(2),
    );
    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    let identity = correction.identity();
    let mut resets = 0_usize;
    let report = backend
        .correct_cancelable_sampled_with_reset(
            &mut correction,
            identity,
            Sampling::default(),
            CancellationToken::new(),
            |_| true,
            |_| {
                resets += 1;
                true
            },
        )
        .await
        .unwrap();
    assert_eq!(resets, 1);
    assert_eq!(correction.corrected(), Some("I received.\nIt arrived."));
    assert_eq!(report["correction_route"], "each_line");
    assert_eq!(backend.state(), BackendState::Ready);
    backend.stop();
}

#[tokio::test]
async fn multiline_fallback_reflows_paragraph_breaks_inserted_into_one_long_line() {
    let source = "First line recieved.\nSecond line arived.\nAs for the about sections, im really not sure how to position myself. I do not know if I should prioritize photography or my apps.\nLast line arived.";
    let mut correction = job(1, source);
    let long = "As for the about sections, I'm really not sure how to position myself.\n\nI don't know if I should prioritize photography or my apps.";
    let whole = format!("First line received.\nSecond line arrived.\n{long}\n\nLast line arrived.");
    let mut replies = success_replies(&correction, 8192, &whole);
    replies.extend(
        each_line_replies(
            &correction,
            &[
                "First line received.",
                "Second line arrived.",
                long,
                "Last line arrived.",
            ],
        )
        .into_iter()
        .skip(2),
    );

    let fixture = Fixture::serve(replies);
    let mut backend = ready_backend(&fixture);
    let identity = correction.identity();
    let mut resets = 0_usize;
    let report = backend
        .correct_cancelable_sampled_with_reset(
            &mut correction,
            identity,
            Sampling::default(),
            CancellationToken::new(),
            |_| true,
            |_| {
                resets += 1;
                true
            },
        )
        .await
        .unwrap();
    assert_eq!(resets, 2);
    assert_eq!(report["correction_route"], "each_line");
    assert_eq!(report["chunk_reports"].as_array().unwrap().len(), 5);
    let expected = "First line received.\nSecond line arrived.\nAs for the about sections, I'm really not sure how to position myself. I don't know if I should prioritize photography or my apps.\nLast line arrived.";
    assert_eq!(correction.corrected(), Some(expected));
    assert_eq!(backend.state(), BackendState::Ready);
    backend.stop();
}

#[tokio::test]
async fn whole_single_line_reflows_paragraph_breaks_without_regeneration() {
    let source = "As for the about sections, im really not sure how to position myself. I do not know if I should prioritize photography or my apps.";
    let reply = "As for the about sections, I'm really not sure how to position myself.\n\nI don't know if I should prioritize photography or my apps.";
    let mut correction = job(1, source);
    let fixture = Fixture::serve(success_replies(&correction, 8192, reply));
    let mut backend = ready_backend(&fixture);
    let identity = correction.identity();
    let mut resets = 0_usize;
    let report = backend
        .correct_cancelable_sampled_with_reset(
            &mut correction,
            identity,
            Sampling::default(),
            CancellationToken::new(),
            |_| true,
            |_| {
                resets += 1;
                true
            },
        )
        .await
        .unwrap();
    assert_eq!(resets, 1);
    let expected_raw = json!({"corrected": reply}).to_string();
    assert_eq!(
        report["chunk_reports"][0]["raw_output"], expected_raw,
        "model evidence keeps the actual reply"
    );
    assert_eq!(
        correction.corrected(),
        Some(
            "As for the about sections, I'm really not sure how to position myself. I don't know if I should prioritize photography or my apps."
        )
    );
    assert_eq!(
        backend.last_run.as_ref().unwrap()["chunk_reports"][0]["raw_output"],
        expected_raw
    );
    backend.stop();
}
