use std::io::{Cursor, Read};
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
