use std::io::{Cursor, Read};
use stet_v2_core::correction::CorrectionError;
use stet_v2_engine::{EngineError, stream};

fn event(content: &str, finish: &str) -> String {
    format!(
        "data: {{\"choices\":[{{\"index\":0,\"delta\":{{\"content\":{content}}},\"finish_reason\":{finish}}}]}}\n\n"
    )
}
#[test]
fn complete_utf8_stream_and_usage_reaches_stop_then_done() {
    let wire = event("\"مرحبا 🧑🏽‍💻\"", "null")
        + &event("\"!\"", "\"stop\"")
        + "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":9}}\n\ndata: [DONE]\n\n";
    let mut display = String::new();
    let result = stream::read(Cursor::new(wire), 4096, |s| {
        display.push_str(s);
        true
    })
    .unwrap();
    assert_eq!(result.text, "مرحبا 🧑🏽‍💻!");
    assert_eq!(display, result.text);
    assert_eq!(result.usage["prompt_tokens"], 9);
}
#[test]
fn a_complete_empty_stop_is_not_a_broken_transport() {
    for content in ["\"\"", "null"] {
        let wire = event(content, "\"stop\"") + "data: [DONE]\n\n";
        let output = stream::read(Cursor::new(wire), 4096, |_| true).unwrap();
        assert_eq!(output.text, "");
        assert_eq!(output.finish, "stop");
    }
}

#[test]
fn truncated_eof_unknown_finish_malformed_utf8_and_duplicate_finish_refuse() {
    for wire in [
        event("\"hello\"", "null"),
        event("\"hello\"", "\"unsupported\"") + "data: [DONE]\n\n",
        event("\"hello\"", "\"stop\"") + &event("\"extra\"", "\"stop\"") + "data: [DONE]\n\n",
        "data: [DONE]\n\n".into(),
        "data: not-json\n\n".into(),
        event("\"hello\"", "\"stop\"") + "data: [DONE]\n",
    ] {
        assert!(stream::read(Cursor::new(wire), 4096, |_| true).is_err());
    }
    assert!(stream::read(Cursor::new([0xff]), 4096, |_| true).is_err());
}
#[test]
fn token_limit_finish_is_incomplete_output_not_a_protocol_fault() {
    let wire = event("\"unfinished\"", "\"length\"") + "data: [DONE]\n\n";
    assert!(matches!(
        stream::read(Cursor::new(wire), 4096, |_| true),
        Err(EngineError::Admission(
            stet_v2_core::correction::CorrectionError::IncompleteOutput
        ))
    ));
}
#[test]
fn unexpected_reasoning_tool_role_and_nontext_content_refuse() {
    for delta in [
        "{\"reasoning_content\":\"think\"}",
        "{\"tool_calls\":[{}]}",
        "{\"role\":\"user\"}",
        "{\"content\":[]} ",
    ] {
        let wire = format!(
            "data: {{\"choices\":[{{\"index\":0,\"delta\":{delta},\"finish_reason\":null}}]}}\n\n"
        );
        assert!(stream::read(Cursor::new(wire), 4096, |_| true).is_err());
    }
}
#[test]
fn cancelled_or_oversized_stream_never_becomes_complete() {
    let wire = event("\"hello\"", "\"stop\"") + "data: [DONE]\n\n";
    assert!(matches!(
        stream::read(Cursor::new(&wire), 4096, |_| false),
        Err(EngineError::Cancelled)
    ));
    assert!(matches!(
        stream::read(Cursor::new(&wire), 10, |_| true),
        Err(EngineError::ResponseTooLarge)
    ));
}

#[test]
fn http_chunk_boundaries_can_split_every_utf8_byte_and_sse_delimiter() {
    struct Bytewise(Cursor<Vec<u8>>);
    impl Read for Bytewise {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let count = buffer.len().min(1);
            self.0.read(&mut buffer[..count])
        }
    }
    let wire = (event("\"مرحبا café 🧑🏽‍💻\"", "\"stop\"") + "data: [DONE]\n\n").replace('\n', "\r\n");
    let output = stream::read(Bytewise(Cursor::new(wire.into_bytes())), 4096, |_| true).unwrap();
    assert_eq!(output.text, "مرحبا café 🧑🏽‍💻");
}
#[test]
fn every_backend_finish_reason_has_an_explicit_non_admitted_outcome() {
    for (finish, expected) in [
        ("length", CorrectionError::IncompleteOutput),
        ("content_filter", CorrectionError::IncompleteOutput),
        ("tool_calls", CorrectionError::ProtocolFailure),
        ("function_call", CorrectionError::ProtocolFailure),
        ("eos", CorrectionError::ProtocolFailure),
    ] {
        let wire = event("\"partial\"", &format!("\"{finish}\"")) + "data: [DONE]\n\n";
        assert_eq!(
            stream::read(Cursor::new(wire), 4096, |_| true).err(),
            Some(EngineError::Admission(expected)),
            "finish reason {finish}"
        );
    }
}
#[test]
fn content_or_a_duplicate_finish_after_the_finish_reason_refuses() {
    let after_finish = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"extra\"},\"finish_reason\":null}]}\n\n";
    let wire = event("\"hello\"", "\"stop\"") + after_finish + "data: [DONE]\n\n";
    assert_eq!(
        stream::read(Cursor::new(wire), 4096, |_| true).err(),
        Some(EngineError::Protocol)
    );
}
#[test]
fn comments_are_ignored_while_unknown_sse_fields_refuse() {
    let wire = ": keep-alive\n\n".to_owned() + &event("\"hello\"", "\"stop\"") + "data: [DONE]\n\n";
    let output = stream::read(Cursor::new(wire), 4096, |_| true).unwrap();
    assert_eq!(output.text, "hello");
    for field in ["event: message\n", "id: 7\n", "retry: 1000\n"] {
        let wire = field.to_owned() + &event("\"hello\"", "\"stop\"") + "data: [DONE]\n\n";
        assert_eq!(
            stream::read(Cursor::new(wire), 4096, |_| true).err(),
            Some(EngineError::Protocol),
            "field {field:?}"
        );
    }
}
#[test]
fn malformed_payloads_and_unsupported_choice_shapes_refuse() {
    for wire in [
        "data: {nope}\n\n",
        "data: {\"error\":{\"message\":\"x\"}}\n\n",
        "data: []\n\n",
        "data: {\"choices\":[]}\n\n",
        "data: {\"choices\":[{\"index\":1,\"delta\":{\"content\":\"x\"},\"finish_reason\":\"stop\"}]}\n\n",
        "data: {\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"},{\"index\":1,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":1}}\n\n",
    ] {
        assert_eq!(
            stream::read(Cursor::new(wire.to_owned()), 4096, |_| true).err(),
            Some(EngineError::Protocol),
            "wire {wire:?}"
        );
    }
}
#[test]
fn unrequested_reasoning_or_tool_envelopes_are_job_protocol_failures() {
    for delta in ["{\"reasoning_content\":\"think\"}", "{\"tool_calls\":[{}]}"] {
        let wire = format!(
            "data: {{\"choices\":[{{\"index\":0,\"delta\":{delta},\"finish_reason\":null}}]}}\n\n"
        );
        assert_eq!(
            stream::read(Cursor::new(wire), 4096, |_| true).err(),
            Some(EngineError::Admission(CorrectionError::ProtocolFailure)),
            "delta {delta}"
        );
    }
}
#[test]
fn a_dropped_read_and_a_frame_without_its_terminator_refuse() {
    struct Dropped {
        first: Option<Vec<u8>>,
    }
    impl Read for Dropped {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            match self.first.take() {
                Some(bytes) => {
                    let count = bytes.len().min(buffer.len());
                    buffer[..count].copy_from_slice(&bytes[..count]);
                    Ok(count)
                }
                None => Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionReset,
                    "dropped",
                )),
            }
        }
    }
    // A complete JSON event line without its blank-line terminator then a socket reset.
    let partial = b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hel";
    assert_eq!(
        stream::read(
            Dropped {
                first: Some(partial.to_vec())
            },
            4096,
            |_| true
        )
        .err(),
        Some(EngineError::Protocol)
    );
    // A well-formed frame that never receives its blank-line terminator.
    let wire = "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"hello\"},\"finish_reason\":\"stop\"}]}\n";
    assert_eq!(
        stream::read(Cursor::new(wire), 4096, |_| true).err(),
        Some(EngineError::Protocol)
    );
}
