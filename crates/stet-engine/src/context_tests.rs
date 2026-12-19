//! Context accounting, capacity derivation and sequential chunking tests.
//!
//! The fixture server reports whatever token count the test selects, so an engine that
//! counted characters, bytes or UTF-16 units instead of asking the tokenizer would make a
//! different admission decision. No test loads a model or reaches a network beyond
//! 127.0.0.1.
use super::*;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::JoinHandle;

const WAIT: Duration = Duration::from_secs(10);

#[test]
#[ignore = "spawned only as an owned process fixture"]
fn owned_child() {
    std::thread::sleep(Duration::from_secs(60));
}

/// How the fixture's tokenizer counts a request body. Real tokenizers do not follow any
/// character, byte or UTF-16 rule, which is exactly why the engine must ask.
enum Tokens {
    /// One token per four characters, plus one.
    Quarter,
    /// A fixed count whenever the content contains the marker.
    Marker(&'static str, usize),
}

fn token_count(tokens: &Tokens, content: &str) -> usize {
    match tokens {
        Tokens::Quarter => content.chars().count() / 4 + 1,
        Tokens::Marker(marker, count) => {
            if content.contains(marker) {
                *count
            } else {
                content.chars().count() / 4 + 1
            }
        }
    }
}

type Correct = fn(&str) -> String;

#[derive(Clone, Copy)]
enum Limit {
    After(usize),
    Once(usize),
    TransientOnce(usize),
}

fn identity(text: &str) -> String {
    text.to_owned()
}

/// A correction plus template-trimmed trailing whitespace, so a chunk's source separator
/// must be restored rather than taken from the model reply.
fn fixed(text: &str) -> String {
    format!(
        "{}  ",
        text.replace("recieved", "received").replace("teh", "the")
    )
}

fn adds_blank_line(text: &str) -> String {
    format!("{text}\n\n")
}

struct Server {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    requests: Arc<AtomicUsize>,
    completions: Arc<AtomicUsize>,
    deltas_sent: Arc<AtomicUsize>,
    server: Option<JoinHandle<()>>,
}

impl Server {
    fn start(
        capacity: usize,
        tokens: Tokens,
        correct: Correct,
        slots: Option<Value>,
        fail_after: Option<Limit>,
    ) -> Self {
        Self::launch(capacity, tokens, correct, slots, fail_after, 1)
    }

    /// Serve the same completion as `deltas` separate SSE events, so a test can observe what
    /// the engine does while a reply is still arriving.
    fn start_split(deltas: usize, capacity: usize, tokens: Tokens, correct: Correct) -> Self {
        Self::launch(capacity, tokens, correct, None, None, deltas)
    }

    fn launch(
        capacity: usize,
        tokens: Tokens,
        correct: Correct,
        slots: Option<Value>,
        fail_after: Option<Limit>,
        deltas: usize,
    ) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(AtomicUsize::new(0));
        let completions = Arc::new(AtomicUsize::new(0));
        let deltas_sent = Arc::new(AtomicUsize::new(0));
        let fixture = Fixture {
            capacity,
            tokens,
            correct,
            slots,
            fail_after,
            deltas,
            deltas_sent: deltas_sent.clone(),
        };
        let running = stop.clone();
        let counted = requests.clone();
        let completed = completions.clone();
        let server = std::thread::spawn(move || {
            while !running.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        socket.set_nonblocking(false).unwrap();
                        socket.set_read_timeout(Some(WAIT)).unwrap();
                        counted.fetch_add(1, Ordering::SeqCst);
                        serve(&mut socket, &fixture, &completed);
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
            stop,
            requests,
            completions,
            deltas_sent,
            server: Some(server),
        }
    }

    fn address(&self) -> SocketAddr {
        self.address
    }

    /// Stop serving and report (requests, completion requests).
    fn stop(mut self) -> (usize, usize) {
        self.stop.store(true, Ordering::SeqCst);
        self.server.take().unwrap().join().unwrap();
        (
            self.requests.load(Ordering::SeqCst),
            self.completions.load(Ordering::SeqCst),
        )
    }
}

fn read_request(socket: &mut TcpStream) -> (String, Value) {
    let mut headers = Vec::new();
    let mut byte = [0_u8; 1];
    while !headers.ends_with(b"\r\n\r\n") {
        socket.read_exact(&mut byte).unwrap();
        headers.push(byte[0]);
    }
    let text = String::from_utf8_lossy(&headers).into_owned();
    let path = text
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_owned();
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
    let body = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap()
    };
    (path, body)
}

fn respond(socket: &mut TcpStream, content_type: &str, body: &Value) {
    respond_raw(socket, content_type, &body.to_string());
}

fn respond_raw(socket: &mut TcpStream, content_type: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 200 Test\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    socket.write_all(response.as_bytes()).unwrap();
    socket.flush().unwrap();
}

fn messages(body: &Value) -> (String, String) {
    let messages = body["messages"].as_array().unwrap();
    (
        messages[0]["content"].as_str().unwrap().to_owned(),
        messages[1]["content"].as_str().unwrap().to_owned(),
    )
}

/// The SSE body for one completion. `deltas > 1` sends the same reply as that many events,
/// cutting at arbitrary character boundaries the way a real tokenizer does.
fn completion_wire(content: &str, finish: &str, deltas: usize) -> String {
    let mut pieces = Vec::new();
    let mut start = 0;
    for part in 1..deltas {
        let mut at = content.len() * part / deltas;
        while at < content.len() && !content.is_char_boundary(at) {
            at += 1;
        }
        if at <= start {
            continue;
        }
        pieces.push(content[start..at].to_owned());
        start = at;
    }
    pieces.push(content[start..].to_owned());
    let mut wire = String::new();
    for (index, piece) in pieces.iter().enumerate() {
        let reason = if index + 1 == pieces.len() {
            Value::String(finish.to_owned())
        } else {
            Value::Null
        };
        wire.push_str(&format!(
            "data: {}\n\n",
            json!({"choices":[{"index":0,"delta":{"content":piece},"finish_reason":reason}]})
        ));
    }
    wire.push_str("data: [DONE]\n\n");
    wire
}

/// Everything one fixture server answers with, and how it cuts the reply up.
struct Fixture {
    capacity: usize,
    tokens: Tokens,
    correct: Correct,
    slots: Option<Value>,
    fail_after: Option<Limit>,
    deltas: usize,
    deltas_sent: Arc<AtomicUsize>,
}

fn serve(socket: &mut TcpStream, fixture: &Fixture, completions: &AtomicUsize) {
    let (path, body) = read_request(socket);
    match path.as_str() {
        "/apply-template" => {
            let (system, user) = messages(&body);
            respond(
                socket,
                "application/json",
                &json!({"prompt": format!("{system}\n{user}")}),
            );
        }
        "/tokenize" => {
            let content = body["content"].as_str().unwrap_or_default();
            let count = token_count(&fixture.tokens, content);
            respond(
                socket,
                "application/json",
                &json!({"tokens": vec![1_u64; count]}),
            );
        }
        "/slots" => {
            let reply = fixture
                .slots
                .clone()
                .unwrap_or_else(|| json!([{"n_ctx": fixture.capacity}]));
            respond(socket, "application/json", &reply);
        }
        "/v1/chat/completions" => {
            let served = completions.fetch_add(1, Ordering::SeqCst);
            if matches!(fixture.fail_after, Some(Limit::TransientOnce(limit)) if served == limit) {
                let _ = socket.write_all(
                    b"HTTP/1.1 503 Busy\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbusy",
                );
                let _ = socket.flush();
                return;
            }
            let (_, user) = messages(&body);
            let masked = if body.get("response_format").is_some() {
                user.as_str()
            } else {
                user.split_once('\n')
                    .and_then(|(_, rest)| rest.rsplit_once('\n'))
                    .map(|(masked, _)| masked)
                    .unwrap()
            };
            let (content, finish) = if fixture.fail_after.is_some_and(|limit| match limit {
                Limit::After(limit) => served >= limit,
                Limit::Once(limit) => served == limit,
                Limit::TransientOnce(_) => false,
            }) {
                (String::new(), "length")
            } else {
                ((fixture.correct)(masked), "stop")
            };
            let wire = completion_wire(&content, finish, fixture.deltas);
            if fixture.deltas > 1 {
                let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
                let _ = socket.write_all(header.as_bytes());
                for event in wire.split("\n\n") {
                    if event.is_empty() {
                        continue;
                    }
                    let _ = socket.write_all(format!("{event}\n\n").as_bytes());
                    let _ = socket.flush();
                    fixture.deltas_sent.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(2));
                }
            } else {
                respond_raw(socket, "text/event-stream", &wire);
            }
        }
        _ => respond(socket, "application/json", &json!({"error": "unsupported"})),
    }
}

fn backend(address: SocketAddr) -> OwnedBackend {
    let executable = std::env::current_exe().unwrap();
    let process = process::OwnedProcess::spawn(
        &executable,
        &[
            "--exact".into(),
            "context_tests::owned_child".into(),
            "--ignored".into(),
        ],
        "fixture",
    )
    .unwrap();
    OwnedBackend {
        fell_back_to_cpu: false,
        requests: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
        backend_help: String::new(),
        arguments: Vec::new(),
        startup_requests: Vec::new(),
        process: Some(process),
        state: BackendState::Ready,
        _model_file: None,
        template_sha256: "fixture".into(),
        client: backend_client(Duration::from_secs(5)).unwrap(),
        url: format!("http://{address}"),
        secret: "fixture".into(),
        config: BackendConfig {
            executable,
            model: PathBuf::new(),
            context: 8192,
            loading_budget: Duration::from_secs(5),
            request_budget: Duration::from_secs(5),
        },
        hardware: LaunchHardware::default(),
        properties: Value::Null,
        last_run: None,
        retries: 0,
    }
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

fn structured_review(user: &str) -> String {
    let value: Value = serde_json::from_str(user).unwrap();
    json!({"corrected":value["draft"].as_str().unwrap().replace("recieved", "received")})
        .to_string()
}

fn structured_text_only(user: &str) -> String {
    let value: Value = serde_json::from_str(user).unwrap();
    json!({"corrected":value["draft"].as_str().unwrap().replace("recieved", "received")})
        .to_string()
}

fn structured_notes(_user: &str) -> String {
    json!({"notes":"- Budget due Friday\n- Amr calls vendor"}).to_string()
}

fn structured_words(user: &str) -> String {
    let value: Value = serde_json::from_str(user).unwrap();
    let context = value.get("quotation").is_some();
    let keys: Vec<String> = if let Some(arr) = value.get("words").and_then(Value::as_array) {
        arr.iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    } else {
        value
            .get("words")
            .unwrap_or(&value)
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect()
    };
    Value::Object(
        keys.into_iter()
            .map(|word| {
                let replacement = match word.as_str() {
                    "comming" => "coming",
                    "was" if context => "were",
                    _ => word.as_str(),
                }
                .to_owned();
                (word, json!(replacement))
            })
            .collect(),
    )
    .to_string()
}

#[tokio::test]
async fn lfm3_sends_the_measured_schema_and_only_previews_decoded_text() {
    let server = Server::start(8192, Tokens::Quarter, structured_review, None, None);
    let mut backend = backend(server.address());
    backend.template_sha256 = lfm3::TEMPLATE.into();
    let mut job = job(1, "I recieved `my_variable`.\r\n\r\nI recieved it.  \r\n");
    let id = job.identity();
    let mut preview = String::new();
    let sampling = Sampling {
        top_p: Some(1.0),
        min_p: Some(0.0),
        ..Sampling::default()
    };
    let report = backend
        .correct_cancelable_sampled(&mut job, id, sampling, CancellationToken::new(), |text| {
            preview.push_str(text);
            true
        })
        .await
        .unwrap();
    assert_eq!(
        job.corrected(),
        Some("I received `my_variable`.\r\n\r\nI received it.  \r\n")
    );
    assert!(!preview.contains("corrected"));
    assert!(!preview.contains("errors"));
    assert!(!preview.contains("{\""));
    assert_eq!(report["adapter"], lfm3::ID);
    assert!(report["input_tokens"].as_u64().unwrap() > 0);
    let requests = backend.requests.lock().unwrap();
    let completions: Vec<_> = requests
        .iter()
        .filter(|r| r["endpoint"] == "/v1/chat/completions")
        .collect();
    assert_eq!(completions.len(), 1);
    assert_eq!(report["correction_route"], "whole");
    for request in completions {
        assert_eq!(
            request["body"]["response_format"]["json_schema"]["schema"]["required"],
            json!(["corrected"])
        );
        assert_eq!(request["body"]["top_p"], 1.0);
        assert_eq!(request["body"]["min_p"], 0.0);
        assert_eq!(request["body"]["repeat_penalty"], 1.0);
        assert!(requests.iter().any(|r| r["endpoint"] == "/apply-template"
            && r["body"]["response_format"] == request["body"]["response_format"]));
    }
    assert!(requests.iter().any(|r| {
        r["endpoint"] == "/tokenize"
            && r["body"]["content"]
                .as_str()
                .is_some_and(|s| s.starts_with("{\"corrected\":"))
    }));
    drop(requests);
    server.stop();
    backend.stop();
}

/// Run one correction and collect every preview frame it hands the host.
async fn preview_frames(
    backend: &mut OwnedBackend,
    job: &mut CorrectionJob,
    each_line: bool,
) -> (Vec<String>, String) {
    let id = job.identity();
    let sampling = Sampling {
        top_p: Some(1.0),
        min_p: Some(0.0),
        ..Sampling::default()
    };
    let mut frames: Vec<String> = Vec::new();
    if each_line {
        backend
            .correct_each_line_cancelable_sampled_with_reset(
                job,
                id,
                sampling,
                CancellationToken::new(),
                |text| {
                    frames.push(text.to_owned());
                    true
                },
                |_| true,
            )
            .await
            .unwrap();
    } else {
        backend
            .correct_cancelable_sampled(&mut *job, id, sampling, CancellationToken::new(), |text| {
                frames.push(text.to_owned());
                true
            })
            .await
            .unwrap();
    }
    let corrected = job.corrected().expect("admitted output").to_owned();
    (frames, corrected)
}

/// The host appends every frame to one preview and renders the protected markers back to
/// their atoms, so what the reader sees must always be a prefix of the admitted text. The
/// first frame has to be a partial `first_unit`, not a finished unit that arrived whole.
fn assert_progressively_previewed(
    frames: &[String],
    corrected: &str,
    preview: &stet_v2_core::protection::StreamPreview,
    first_unit: &str,
) {
    assert!(
        frames.len() > 1,
        "the preview arrived as {} frame(s): the reader sees one lump",
        frames.len()
    );
    let mut shown = String::new();
    for frame in frames {
        shown.push_str(frame);
        assert!(
            corrected.starts_with(&preview.render(&shown)),
            "frame overshot the admitted text: {frame:?}"
        );
    }
    assert_eq!(preview.render(&shown), corrected);
    let head = preview.render(&frames[0]);
    assert!(
        first_unit.starts_with(&head) && head.len() < first_unit.len(),
        "the first preview frame was not a partial reply: {head:?}"
    );
}

/// The preview has to reach the host while the object is still arriving. One lump at the end
/// is exactly what a reader experiences as a stall, then the whole reply at once.
#[tokio::test]
async fn lfm3_preview_arrives_in_frames_that_only_ever_append() {
    let server = Server::start_split(9, 8192, Tokens::Quarter, structured_review);
    let mut backend = backend(server.address());
    backend.template_sha256 = lfm3::TEMPLATE.into();
    let mut job = job(1, "I recieved `my_variable` and it stayed.");
    let (frames, corrected) = preview_frames(&mut backend, &mut job, false).await;
    assert_progressively_previewed(
        &frames,
        &corrected,
        &job.stream_preview(),
        "I received `my_variable` and it stayed.",
    );
    server.stop();
    backend.stop();
}

/// The line route is what the desktop uses for any multi-line selection, so its first line has
/// to arrive in pieces too rather than whole.
#[tokio::test]
async fn lfm3_line_route_previews_before_the_reply_completes() {
    let server = Server::start_split(9, 8192, Tokens::Quarter, structured_review);
    let mut backend = backend(server.address());
    backend.template_sha256 = lfm3::TEMPLATE.into();
    let mut job = job(1, "I recieved `my_variable`.\r\n\r\nI recieved it.  \r\n");
    let (frames, corrected) = preview_frames(&mut backend, &mut job, true).await;
    assert_progressively_previewed(
        &frames,
        &corrected,
        &job.stream_preview(),
        "I received `my_variable`.",
    );
    server.stop();
    backend.stop();
}

#[tokio::test]
async fn lfm3_multiline_text_only_and_notes_routes_preview_progressively() {
    {
        let server = Server::start_split(9, 8192, Tokens::Quarter, structured_text_only);
        let mut backend = backend(server.address());
        backend.template_sha256 = lfm3::TEMPLATE.into();
        let mut job = job(1, "I recieved `my_variable`.\r\n\r\nShe recieved it too.");
        let (frames, corrected) = preview_frames(&mut backend, &mut job, false).await;
        assert_progressively_previewed(
            &frames,
            &corrected,
            &job.stream_preview(),
            "I received `my_variable`.\r\n\r\nShe received it too.",
        );
        server.stop();
        backend.stop();
    }

    let server = Server::start_split(9, 8192, Tokens::Quarter, structured_notes);
    let mut backend = backend(server.address());
    backend.template_sha256 = lfm3::TEMPLATE.into();
    let mut job = CorrectionJob::with_task(
        Identity {
            job: 1,
            model: 1,
            config: 1,
        },
        stet_v2_core::protection::full_correction("budget due friday and amr calls vendor", &[])
            .unwrap(),
        stet_v2_core::correction::Task::NotesProse,
    );
    let (frames, corrected) = preview_frames(&mut backend, &mut job, false).await;
    assert_progressively_previewed(
        &frames,
        &corrected,
        &job.stream_preview(),
        "- Budget due Friday\n- Amr calls vendor",
    );
    server.stop();
    backend.stop();
}

#[tokio::test]
async fn lfm3_spelling_runs_both_views_without_applying_context_only_grammar_edits() {
    let server = Server::start(8192, Tokens::Quarter, structured_words, None, None);
    let mut backend = backend(server.address());
    backend.template_sha256 = lfm3::TEMPLATE.into();
    let mut job = CorrectionJob::with_task(
        Identity {
            job: 1,
            model: 1,
            config: 1,
        },
        stet_v2_core::protection::full_correction("They was comming.", &[]).unwrap(),
        stet_v2_core::correction::Task::Spelling,
    );
    let id = job.identity();
    backend
        .correct_cancelable(&mut job, id, CancellationToken::new(), |_| true)
        .await
        .unwrap();
    assert_eq!(job.corrected(), Some("They was coming."));
    let requests = backend.requests.lock().unwrap();
    let completions: Vec<_> = requests
        .iter()
        .filter(|r| r["endpoint"] == "/v1/chat/completions")
        .collect();
    assert_eq!(completions.len(), 2);
    let confirmation: Value = serde_json::from_str(
        completions[1]["body"]["messages"][1]["content"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(confirmation["words"], json!({"comming": null}));
    assert_eq!(confirmation["quotation"], "They was comming.");
    for request in completions {
        assert!(request["body"].get("repeat_penalty").is_none());
    }
    drop(requests);
    assert_eq!(server.stop().1, 2);
    backend.stop();
}

#[tokio::test]
async fn lfm3_spelling_skips_confirmation_when_no_independent_word_changes() {
    let server = Server::start(8192, Tokens::Quarter, structured_words, None, None);
    let mut backend = backend(server.address());
    backend.template_sha256 = lfm3::TEMPLATE.into();
    let source = "They was early.";
    let mut job = CorrectionJob::with_task(
        Identity {
            job: 1,
            model: 1,
            config: 1,
        },
        stet_v2_core::protection::full_correction(source, &[]).unwrap(),
        stet_v2_core::correction::Task::Spelling,
    );
    let id = job.identity();
    backend
        .correct_cancelable(&mut job, id, CancellationToken::new(), |_| true)
        .await
        .unwrap();
    assert_eq!(job.corrected(), Some(source));
    assert_eq!(server.stop().1, 1);
    backend.stop();
}

#[tokio::test]
async fn ling_spelling_uses_single_pass_contextual_review_route() {
    let server = Server::start(8192, Tokens::Quarter, structured_review, None, None);
    let mut backend = backend(server.address());
    backend.template_sha256 = lfm3::LING_TEMPLATE.into();
    let mut job = CorrectionJob::with_task(
        Identity {
            job: 1,
            model: 1,
            config: 1,
        },
        stet_v2_core::protection::full_correction("They was recieved; im sure.", &[]).unwrap(),
        stet_v2_core::correction::Task::Spelling,
    );
    let id = job.identity();
    backend
        .correct_cancelable(&mut job, id, CancellationToken::new(), |_| true)
        .await
        .unwrap();
    assert_eq!(job.corrected(), Some("They was received; im sure."));
    let requests = backend.requests.lock().unwrap();
    let completions: Vec<_> = requests
        .iter()
        .filter(|r| r["endpoint"] == "/v1/chat/completions")
        .collect();
    assert_eq!(completions.len(), 1);
    let system = completions[0]["body"]["messages"][0]["content"]
        .as_str()
        .unwrap();
    assert!(system.contains("missing apostrophes in contractions"));
    let payload: Value = serde_json::from_str(
        completions[0]["body"]["messages"][1]["content"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(payload, json!({"draft": "They was recieved; im sure."}));
    drop(requests);
    assert_eq!(server.stop().1, 1);
    backend.stop();
}

fn breaks_layout_multiline(user: &str) -> String {
    let value: Value = serde_json::from_str(user).unwrap();
    let text = value["draft"].as_str().unwrap();
    if text.contains('\n') {
        json!({"corrected":text.replace('\n', " ").replace("recieved", "received")}).to_string()
    } else {
        json!({"corrected":text.replace("recieved", "received")}).to_string()
    }
}

#[tokio::test]
async fn lfm3_multiline_preview_streams_in_multiple_frames() {
    let server = Server::start_split(9, 8192, Tokens::Quarter, structured_review);
    let mut backend = backend(server.address());
    backend.template_sha256 = lfm3::TEMPLATE.into();
    let mut job = job(
        1,
        "First paragraph recieved.\n\nSecond paragraph recieved.\n\nThird paragraph recieved.",
    );
    let (frames, corrected) = preview_frames(&mut backend, &mut job, false).await;
    assert_progressively_previewed(
        &frames,
        &corrected,
        &job.stream_preview(),
        "First paragraph received.",
    );
    assert!(
        frames.len() > 1,
        "the multi-paragraph preview must arrive in multiple frames"
    );
    server.stop();
    backend.stop();
}

#[tokio::test]
async fn lfm3_fallback_resets_preview_to_admitted_prefix() {
    let server = Server::start_split(9, 8192, Tokens::Quarter, breaks_layout_multiline);
    let mut backend = backend(server.address());
    backend.template_sha256 = lfm3::TEMPLATE.into();
    let mut job = job(1, "First line recieved.\nSecond line recieved.");
    let id = job.identity();
    let sampling = Sampling::default();
    let mut frames = Vec::new();
    let mut reset_called_with = Vec::new();
    let mut display = |frame: &str| {
        frames.push(frame.to_owned());
        true
    };
    let mut reset = |prefix: &str| {
        reset_called_with.push(prefix.to_owned());
        true
    };
    backend
        .correct_cancelable_sampled_with_reset(
            &mut job,
            id,
            sampling,
            CancellationToken::new(),
            &mut display,
            &mut reset,
        )
        .await
        .unwrap();
    assert_eq!(
        reset_called_with,
        vec![""],
        "reset must be called once with the admitted prefix when whole-object layout breaks"
    );
    assert_eq!(
        job.corrected(),
        Some("First line received.\nSecond line received.")
    );
    server.stop();
    backend.stop();
}

fn collapses_blank_line_density(user: &str) -> String {
    let value: Value = serde_json::from_str(user).unwrap();
    let text = value["draft"].as_str().unwrap();
    json!({"corrected":text.replace("recieved", "received").replace("\n\n\n\n", "\n\n")})
        .to_string()
}

#[tokio::test]
async fn lfm3_model_merging_paragraphs_fallback_preserves_blank_lines() {
    // Regression: a model that merges paragraphs (all breaks -> spaces) must
    // not strip the source blank lines from the admitted correction; the
    // layout refusal falls back per-line and restores the \n\n separators.
    {
        let server = Server::start_split(9, 8192, Tokens::Quarter, breaks_layout_multiline);
        let mut backend = backend(server.address());
        backend.template_sha256 = lfm3::TEMPLATE.into();
        let mut job = job(1, "First paragraph recieved.\n\nSecond paragraph recieved.");
        let id = job.identity();
        let mut display = |_frame: &str| true;
        let mut reset = |_prefix: &str| true;
        backend
            .correct_cancelable_sampled_with_reset(
                &mut job,
                id,
                Sampling::default(),
                CancellationToken::new(),
                &mut display,
                &mut reset,
            )
            .await
            .unwrap();
        assert_eq!(
            job.corrected(),
            Some("First paragraph received.\n\nSecond paragraph received.")
        );
        server.stop();
        backend.stop();
    }

    // Density drift (\n\n\n\n -> \n\n) must restore the source run exactly
    // instead of admitting the collapsed blank lines.
    let server = Server::start_split(9, 8192, Tokens::Quarter, collapses_blank_line_density);
    let mut backend = backend(server.address());
    backend.template_sha256 = lfm3::TEMPLATE.into();
    let mut job2 = job(
        1,
        "First paragraph recieved.\n\n\n\nSecond paragraph recieved.",
    );
    let id = job2.identity();
    let mut display = |_frame: &str| true;
    let mut reset = |_prefix: &str| true;
    backend
        .correct_cancelable_sampled_with_reset(
            &mut job2,
            id,
            Sampling::default(),
            CancellationToken::new(),
            &mut display,
            &mut reset,
        )
        .await
        .unwrap();
    assert_eq!(
        job2.corrected(),
        Some("First paragraph received.\n\n\n\nSecond paragraph received.")
    );
    server.stop();
    backend.stop();
}

#[tokio::test]
async fn lfm3_first_text_frame_precedes_completion() {
    let server = Server::start_split(12, 8192, Tokens::Quarter, structured_review);
    let mut backend = backend(server.address());
    backend.template_sha256 = lfm3::TEMPLATE.into();
    let mut job = job(1, "I recieved the long test package for verification.");
    let id = job.identity();
    let sampling = Sampling::default();
    let mut first_frame_delta = None;
    let mut frames_count = 0;
    let deltas_sent = server.deltas_sent.clone();
    let mut display = |_frame: &str| {
        frames_count += 1;
        if first_frame_delta.is_none() {
            first_frame_delta = Some(deltas_sent.load(Ordering::SeqCst));
        }
        true
    };
    backend
        .correct_cancelable_sampled_with_reset(
            &mut job,
            id,
            sampling,
            CancellationToken::new(),
            &mut display,
            |_| true,
        )
        .await
        .unwrap();
    assert!(frames_count > 1, "must stream in multiple frames");
    let first_delta = first_frame_delta.expect("first frame arrived");
    assert!(
        first_delta < 12,
        "first text frame must arrive at an early delta before the completion finishes, got delta {first_delta} of 12"
    );
    assert!(
        first_delta > 0,
        "first text frame must be measured after stream deltas start"
    );
    server.stop();
    backend.stop();
}

fn invalid_structured(_: &str) -> String {
    r#"{"invalid":"received"}"#.into()
}
fn changes_structure(_: &str) -> String {
    r#"{"corrected":"received\nnew line"}"#.into()
}

#[tokio::test]
async fn lfm3_never_admits_malformed_or_structurally_changed_json() {
    for reply in [invalid_structured as Correct, changes_structure] {
        let server = Server::start(8192, Tokens::Quarter, reply, None, None);
        let mut backend = backend(server.address());
        backend.template_sha256 = lfm3::TEMPLATE.into();
        let mut job = job(1, "recieved");
        let id = job.identity();
        assert!(
            backend
                .correct_cancelable(&mut job, id, CancellationToken::new(), |_| true)
                .await
                .is_err()
        );
        assert_eq!(job.corrected(), None);
        assert_eq!(job.take_replacement(id), Err(CorrectionError::NotComplete));
        server.stop();
        backend.stop();
    }
}

#[tokio::test]
async fn lfm3_cancellation_and_token_overflow_cannot_produce_partial_replacement() {
    for overflow in [false, true] {
        let tokens = if overflow {
            Tokens::Marker("recieved", 9000)
        } else {
            Tokens::Quarter
        };
        let server = Server::start(8192, tokens, structured_review, None, None);
        let mut backend = backend(server.address());
        backend.template_sha256 = lfm3::TEMPLATE.into();
        let mut job = job(1, "recieved\nrecieved");
        let id = job.identity();
        let result = backend
            .correct_cancelable(&mut job, id, CancellationToken::new(), |_| false)
            .await;
        assert_eq!(
            result,
            Err(if overflow {
                EngineError::ContextOverflow
            } else {
                EngineError::Cancelled
            })
        );
        assert_eq!(job.corrected(), None);
        assert_eq!(
            job.take_replacement(id),
            Err(if overflow {
                CorrectionError::NotComplete
            } else {
                CorrectionError::Cancelled
            })
        );
        assert_eq!(server.stop().1, usize::from(!overflow));
        backend.stop();
    }
}
#[tokio::test]
async fn astral_token_count_governs_admission_not_character_count() {
    let original = "🎯🎯🎯🎯\n🎯🎯🎯🎯";
    let mut refused = job(1, original);
    let server = Server::start(1000, Tokens::Marker("🎯", 5000), identity, None, None);
    let mut backend = backend(server.address());
    let identity = refused.identity();
    assert_eq!(
        backend
            .correct_cancelable(&mut refused, identity, CancellationToken::new(), |_| true)
            .await,
        Err(EngineError::ContextOverflow)
    );
    assert_eq!(refused.corrected(), None);
    assert_eq!(
        refused.take_replacement(identity),
        Err(CorrectionError::NotComplete)
    );
    assert_eq!(backend.state(), BackendState::Ready);
    let run = backend.last_run.as_ref().unwrap();
    assert_eq!(run["input_tokens"], 5000);
    assert_eq!(run["slot_capacity"], 1000);
    assert_eq!(run["admission"], "context_overflow");
    assert_eq!(run["chunking"], "no_admissible_split");
    // A character-count heuristic would have admitted this selection.
    assert!(original.chars().count() < 100);
    let (_, completions) = server.stop();
    assert_eq!(completions, 0);
    backend.stop();
}

#[tokio::test]
async fn cheap_server_token_count_is_admitted_although_characters_exceed_capacity() {
    let original = format!("{}🎯", "x".repeat(3000));
    let mut job = job(1, &original);
    let server = Server::start(1000, Tokens::Marker("🎯", 5), identity, None, None);
    let mut backend = backend(server.address());
    let identity = job.identity();
    assert!(
        backend
            .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| true)
            .await
            .is_ok()
    );
    assert_eq!(job.corrected(), Some(original.as_str()));
    let run = backend.last_run.as_ref().unwrap();
    assert_eq!(run["input_tokens"], 5);
    assert_eq!(run["selected_content_tokens"], 5);
    assert_eq!(run["requested"]["output_tokens"], 256);
    // A character-count heuristic would have refused this selection.
    assert!(original.len() > 1000);
    let (_, completions) = server.stop();
    assert_eq!(completions, 1);
    backend.stop();
}

#[tokio::test]
async fn per_slot_capacity_is_measured_or_refused_never_guessed() {
    for slots in [
        json!([{"n_ctx":1000},{"n_ctx":1000}]),
        json!([{}]),
        json!({"n_ctx":1000}),
    ] {
        let mut job = job(1, "I recieved teh package.");
        let server = Server::start(1000, Tokens::Quarter, identity, Some(slots), None);
        let mut backend = backend(server.address());
        let identity = job.identity();
        assert_eq!(
            backend
                .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| true)
                .await,
            Err(EngineError::Protocol)
        );
        assert_eq!(job.corrected(), None);
        assert_eq!(backend.state(), BackendState::Error(EngineError::Protocol));
        server.stop();
        backend.stop();
    }
}

#[tokio::test]
async fn a_request_that_fits_is_never_split() {
    let original = "I recieved teh package.\n".repeat(20);
    let mut job = job(1, &original);
    let server = Server::start(2000, Tokens::Quarter, identity, None, None);
    let mut backend = backend(server.address());
    let identity = job.identity();
    assert!(
        backend
            .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| true)
            .await
            .is_ok()
    );
    assert_eq!(job.corrected(), Some(original.as_str()));
    let run = backend.last_run.as_ref().unwrap();
    assert!(run.get("chunks").is_none(), "a fitting request was chunked");
    let (_, completions) = server.stop();
    assert_eq!(completions, 1);
    backend.stop();
}

#[tokio::test]
async fn overflow_splits_sequentially_and_reassembles_byte_exact() {
    let original = "I recieved teh package yesterday.\n".repeat(500);
    let mut job = job(1, &original);
    let server = Server::start(2000, Tokens::Quarter, fixed, None, None);
    let mut backend = backend(server.address());
    let identity = job.identity();
    assert!(
        backend
            .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| true)
            .await
            .is_ok()
    );
    let corrected = job.corrected().unwrap();
    let expected = original
        .replace("recieved", "received")
        .replace("teh", "the");
    assert_eq!(corrected, expected);
    assert_eq!(
        corrected.matches('\n').count(),
        original.matches('\n').count()
    );
    let run = backend.last_run.as_ref().unwrap();
    assert_eq!(run["finish_reason"], "stop");
    let chunks = run["chunks"].as_u64().unwrap() as usize;
    assert!(chunks > 1, "measured overflow was not chunked");
    let reports = run["chunk_reports"].as_array().unwrap();
    assert_eq!(reports.len(), chunks);
    for report in reports {
        let selected = report["selected_content_tokens"].as_u64().unwrap() as usize;
        assert_eq!(
            report["requested_output_tokens"].as_u64().unwrap() as usize,
            (selected * 2).max(256),
            "the output reservation is not derived from the measured selected tokens"
        );
    }
    let (_, completions) = server.stop();
    assert_eq!(completions, chunks);
    backend.stop();
}

#[tokio::test]
async fn overflow_splits_standalone_cr_lines_and_preserves_logical_breaks() {
    let original = "I recieved teh package yesterday.\r".repeat(500);
    let mut job = job(1, &original);
    let server = Server::start(2000, Tokens::Quarter, fixed, None, None);
    let mut backend = backend(server.address());
    let identity = job.identity();
    let result = backend
        .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| true)
        .await;
    let (_, completions) = server.stop();
    backend.stop();
    assert!(
        result.is_ok(),
        "standalone CR lines were refused: {result:?}"
    );
    assert!(completions > 1);
    // Model-facing chunks use LF; untouched separators between chunks retain CR.
    let corrected = job
        .corrected()
        .unwrap()
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let expected = original
        .replace("recieved", "received")
        .replace("teh", "the")
        .replace('\r', "\n");
    assert_eq!(corrected, expected);
    assert_eq!(job.original(), original);
    assert_eq!(corrected.matches('\n').count(), 500);
}

#[tokio::test]
async fn overflow_normalizes_trailing_chunk_newline_drift_and_rejects_dropped_lines() {
    let original = "I recieved teh package yesterday.\n".repeat(500);
    let mut job = job(1, &original);
    let server = Server::start(2000, Tokens::Quarter, adds_blank_line, None, None);
    let mut first_backend = backend(server.address());
    let identity = job.identity();
    first_backend
        .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| true)
        .await
        .expect("trailing chunk newline drift should normalize back to original separator");
    let corrected = job.corrected().unwrap();
    assert_eq!(corrected, original);
    assert_eq!(first_backend.state(), BackendState::Ready);
    let (_, completions) = server.stop();
    assert!(completions > 1);
    first_backend.stop();

    // Dropping lines inside a chunk must still fail immediately with LayoutMismatch.
    let mut drop_job = crate::context_tests::job(2, &original);
    let drop_server = Server::start(
        2000,
        Tokens::Quarter,
        |text| text.replace('\n', " "),
        None,
        None,
    );
    let mut drop_backend = backend(drop_server.address());
    let drop_id = drop_job.identity();
    assert_eq!(
        drop_backend
            .correct_cancelable(&mut drop_job, drop_id, CancellationToken::new(), |_| true)
            .await
            .map(|_| ()),
        Err(EngineError::Admission(CorrectionError::Protection(
            stet_v2_core::protection::ProtectionError::LayoutMismatch,
        )))
    );
    assert_eq!(drop_job.corrected(), None);
    let (_, drop_completions) = drop_server.stop();
    assert_eq!(
        drop_completions, 1,
        "dropped-line first chunk must stop the transaction"
    );
    drop_backend.stop();
}

#[tokio::test]
async fn indivisible_input_refuses_without_a_partial_document() {
    let original = "word ".repeat(4000);
    let mut job = job(1, &original);
    let server = Server::start(2000, Tokens::Quarter, identity, None, None);
    let mut backend = backend(server.address());
    let identity = job.identity();
    assert_eq!(
        backend
            .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| true)
            .await,
        Err(EngineError::ContextOverflow)
    );
    assert_eq!(job.original(), original);
    assert_eq!(job.corrected(), None);
    assert_eq!(
        job.take_replacement(identity),
        Err(CorrectionError::NotComplete)
    );
    assert_eq!(backend.state(), BackendState::Ready);
    let run = backend.last_run.as_ref().unwrap();
    assert_eq!(run["admission"], "context_overflow");
    assert_eq!(run["chunking"], "no_admissible_split");
    assert_eq!(run["raw_output"], Value::Null);
    let (_, completions) = server.stop();
    assert_eq!(completions, 0);
    backend.stop();
}

#[tokio::test]
async fn astral_selection_above_the_byte_count_but_under_the_scalar_limit_chunks_exactly() {
    let original = "🎯🎯🎯🎯🎯\n".repeat(5000);
    // The selection is larger than the scalar cap measured in bytes, but its scalar count
    // is under it. A byte-based or UTF-16-based limit would refuse it.
    assert!(original.len() > stet_v2_core::protection::MAX_INPUT_SCALARS);
    assert!(original.chars().count() < stet_v2_core::protection::MAX_INPUT_SCALARS);
    assert!(original.encode_utf16().count() < stet_v2_core::protection::MAX_INPUT_SCALARS);
    let mut job = job(1, &original);
    let server = Server::start(2000, Tokens::Quarter, identity, None, None);
    let mut backend = backend(server.address());
    let identity = job.identity();
    assert!(
        backend
            .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| true)
            .await
            .is_ok()
    );
    assert_eq!(job.corrected(), Some(original.as_str()));
    let run = backend.last_run.as_ref().unwrap();
    let chunks = run["chunks"].as_u64().unwrap();
    assert!(chunks > 1);
    let (_, completions) = server.stop();
    assert!(completions > 1);
    backend.stop();
}

#[tokio::test]
async fn incomplete_chunk_output_never_commits_a_partial_document() {
    let original = "I recieved teh package yesterday.\n".repeat(500);
    let mut job = job(1, &original);
    let server = Server::start(2000, Tokens::Quarter, fixed, None, Some(Limit::After(1)));
    let mut backend = backend(server.address());
    let identity = job.identity();
    assert_eq!(
        backend
            .correct_cancelable(&mut job, identity, CancellationToken::new(), |_| true)
            .await,
        Err(EngineError::Admission(CorrectionError::IncompleteOutput))
    );
    assert_eq!(job.original(), original);
    assert_eq!(job.corrected(), None);
    assert_eq!(
        job.take_replacement(identity),
        Err(CorrectionError::NotComplete)
    );
    assert_eq!(backend.state(), BackendState::Ready);
    assert_eq!(
        backend.last_run.as_ref().unwrap()["admission_error"],
        "IncompleteOutput"
    );
    assert_eq!(
        backend.last_run.as_ref().unwrap()["completion_attempts"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let (_, completions) = server.stop();
    // The first chunk completed; the second exhausted the one larger-budget attempt.
    assert_eq!(completions, 3);
    backend.stop();
}

#[tokio::test]
async fn chunk_retry_resets_to_completed_prefix_and_admits_only_the_whole_document() {
    let original = "I recieved teh package yesterday.\n".repeat(500);
    let mut job = job(1, &original);
    let server = Server::start(2000, Tokens::Quarter, identity, None, Some(Limit::Once(1)));
    let mut backend = backend(server.address());
    let identity = job.identity();
    let prefixes = std::cell::RefCell::new(Vec::new());
    let report = backend
        .correct_cancelable_sampled_with_reset(
            &mut job,
            identity,
            Sampling::default(),
            CancellationToken::new(),
            |_| true,
            |prefix| {
                prefixes.borrow_mut().push(prefix.to_owned());
                true
            },
        )
        .await
        .unwrap();
    assert_eq!(job.corrected(), Some(original.as_str()));
    assert_eq!(prefixes.borrow().len(), 1);
    assert!(!prefixes.borrow()[0].is_empty());
    assert!(original.starts_with(prefixes.borrow()[0].as_str()));
    assert_eq!(
        report["chunk_reports"][1]["completion_attempts"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let non_empty_chunks = report["chunk_reports"].as_array().unwrap().len() as u64;
    let (_, completions) = server.stop();
    assert_eq!(completions as u64, non_empty_chunks + 1);
    backend.stop();
}

#[tokio::test]
async fn chunked_job_retries_pre_stream_transient_error_on_second_chunk_without_losing_first() {
    let original = "I recieved teh package yesterday.\n".repeat(500);
    let mut job = job(1, &original);
    let server = Server::start(
        2000,
        Tokens::Quarter,
        fixed,
        None,
        Some(Limit::TransientOnce(1)),
    );
    let mut backend = backend(server.address());
    let identity = job.identity();
    let mut resets = 0_usize;
    let report = backend
        .correct_cancelable_sampled_with_reset(
            &mut job,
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
    let expected = original
        .replace("recieved", "received")
        .replace("teh", "the");
    assert_eq!(job.corrected(), Some(expected.as_str()));
    assert_eq!(resets, 0);
    assert_eq!(backend.state(), BackendState::Ready);
    let non_empty_chunks = report["chunk_reports"].as_array().unwrap().len() as u64;
    let (_, completions) = server.stop();
    assert_eq!(completions as u64, non_empty_chunks + 1);
    backend.stop();
}

#[tokio::test]
async fn lfm3_chunked_job_queries_slots_once_and_retries_transient_error_on_second_chunk() {
    let original = format!(
        "{}\n\n{}",
        "I recieved teh first paragraph. ".repeat(15),
        "I recieved teh second paragraph. ".repeat(15)
    );
    let mut job = job(1, &original);
    let server = Server::start(
        8192,
        Tokens::Quarter,
        structured_review,
        None,
        Some(Limit::TransientOnce(1)),
    );
    let mut backend = backend(server.address());
    backend.template_sha256 = lfm3::TEMPLATE.into();
    let identity = job.identity();
    let mut resets = 0_usize;
    let report = backend
        .correct_cancelable_sampled_with_reset(
            &mut job,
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
    assert_eq!(
        job.corrected(),
        Some(original.replace("recieved", "received").as_str())
    );
    assert_eq!(resets, 0);
    assert_eq!(backend.state(), BackendState::Ready);
    assert!(report["chunks"].as_u64().unwrap() >= 2);
    let slots_requests = backend
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|r| r["endpoint"] == "/slots")
        .count();
    assert_eq!(slots_requests, 1);
    let non_empty_chunks = report["chunk_reports"].as_array().unwrap().len() as u64;
    let (_, completions) = server.stop();
    assert_eq!(completions as u64, non_empty_chunks + 1);
    backend.stop();
}

#[tokio::test]
async fn c9_preview_desync_on_reconciled_chunk_breaks_resets_without_duplication() {
    fn expand_newline(user: &str) -> String {
        let value: Value = serde_json::from_str(user).unwrap();
        let expanded = value["draft"]
            .as_str()
            .unwrap()
            .replace('\n', "\n\n")
            .replace("recieved", "received");
        json!({"corrected": expanded}).to_string()
    }

    let server = Server::start_split(7, 8192, Tokens::Quarter, expand_newline);
    let mut backend = backend(server.address());
    backend.template_sha256 = lfm3::TEMPLATE.into();
    let mut job = job(1, "Line one recieved.\nLine two recieved.");
    let id = job.identity();
    let live_preview = std::cell::RefCell::new(String::new());
    let mut reset_prefixes = Vec::new();
    let mut display = |frame: &str| {
        live_preview.borrow_mut().push_str(frame);
        true
    };
    let mut reset = |prefix: &str| {
        reset_prefixes.push(prefix.to_owned());
        *live_preview.borrow_mut() = prefix.to_owned();
        true
    };
    let report = backend
        .correct_cancelable_sampled_with_reset(
            &mut job,
            id,
            Sampling::default(),
            CancellationToken::new(),
            &mut display,
            &mut reset,
        )
        .await
        .unwrap();
    assert_eq!(
        reset_prefixes,
        vec!["Line one received.\nLine two received."]
    );
    assert_eq!(
        job.corrected(),
        Some("Line one received.\nLine two received.")
    );
    assert_eq!(
        job.stream_preview().render(&live_preview.borrow()),
        "Line one received.\nLine two received."
    );
    assert_eq!(report["correction_route"], "whole");
    server.stop();
    backend.stop();
}

#[tokio::test]
async fn lfm3_c4_and_multiline_fallback_records_each_line_route() {
    fn drop_hard_break_when_multiline(user: &str) -> String {
        let value: Value = serde_json::from_str(user).unwrap();
        let draft = value["draft"].as_str().unwrap();
        let text = if draft.contains('\n') {
            draft.replace("  \n", "\n")
        } else {
            draft.to_owned()
        }
        .replace("recieved", "received");
        json!({"corrected": text}).to_string()
    }

    let server_c4 = Server::start_split(7, 8192, Tokens::Quarter, drop_hard_break_when_multiline);
    let mut backend_c4 = backend(server_c4.address());
    backend_c4.template_sha256 = lfm3::TEMPLATE.into();
    let mut job_c4 = job(1, "Line one recieved  \nLine two recieved.");
    let id_c4 = job_c4.identity();
    let mut resets_c4 = Vec::new();
    let report_c4 = backend_c4
        .correct_cancelable_sampled_with_reset(
            &mut job_c4,
            id_c4,
            Sampling::default(),
            CancellationToken::new(),
            |_| true,
            |prefix| {
                resets_c4.push(prefix.to_owned());
                true
            },
        )
        .await
        .unwrap();
    assert_eq!(resets_c4, vec![""]);
    assert_eq!(
        job_c4.corrected(),
        Some("Line one received  \nLine two received.")
    );
    assert_eq!(report_c4["correction_route"], "each_line");
    server_c4.stop();
    backend_c4.stop();

    let server_layout = Server::start_split(9, 8192, Tokens::Quarter, breaks_layout_multiline);
    let mut backend_layout = backend(server_layout.address());
    backend_layout.template_sha256 = lfm3::TEMPLATE.into();
    let mut job_layout = job(2, "First line recieved.\nSecond line recieved.");
    let id_layout = job_layout.identity();
    let report_layout = backend_layout
        .correct_cancelable_sampled_with_reset(
            &mut job_layout,
            id_layout,
            Sampling::default(),
            CancellationToken::new(),
            |_| true,
            |_| true,
        )
        .await
        .unwrap();
    assert_eq!(
        job_layout.corrected(),
        Some("First line received.\nSecond line received.")
    );
    assert_eq!(report_layout["correction_route"], "each_line");
    server_layout.stop();
    backend_layout.stop();
}

#[tokio::test]
async fn lfm3_notes_overflow_subdivides_chunk_to_fit_slot_capacity() {
    let source = "Note sentence with enough text to split across smaller budgets. ".repeat(16); // ~1024 bytes
    let doc = stet_v2_core::protection::full_correction(&source, &[]).unwrap();
    let mut job = CorrectionJob::with_task(
        Identity {
            job: 1,
            model: 2,
            config: 3,
        },
        doc,
        stet_v2_core::correction::Task::NotesProse,
    );
    let server = Server::start(1150, Tokens::Quarter, structured_notes, None, None);
    let mut backend = backend(server.address());
    backend.template_sha256 = lfm3::TEMPLATE.into();
    let id = job.identity();
    let report = backend
        .correct_cancelable_sampled_with_reset(
            &mut job,
            id,
            Sampling::default(),
            CancellationToken::new(),
            |_| true,
            |_| true,
        )
        .await
        .unwrap();
    assert!(report["chunks"].as_u64().unwrap() >= 2);
    assert!(job.corrected().is_some());
    server.stop();
    backend.stop();
}
