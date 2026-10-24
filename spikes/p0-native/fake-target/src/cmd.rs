//! Line framing, JSON codec and command grammar for `stet-p0-native-target`
//! (P2-SCOPE §9.2).
//!
//! Wire contract: startup is `--scenario <name> [--title <t>]`, then one JSON object per
//! stdin line with a response line per command, on stdout, at most 1 MiB per line; stderr
//! carries diagnostics only. Commands use the same `"op"` key as the sidecar protocol and
//! may carry an `"id"` that is echoed back.
//!
//! Response shape (one line each): `{"id":<u64|null>,"ok":<bool>,"error":<string|null>,"data":<object|null>}`.
//! `ok:false` means the command was not executed; `error` is a short machine code and
//! `detail` (inside `data` for parse failures, beside `error` in the fixture's error
//! responses) explains it for the runbook.

use std::io::{self, BufRead};

/// §9.2: one JSON object per line, ≤1 MiB.
pub const MAX_MESSAGE_BYTES: usize = 1024 * 1024;

/// Result of reading one framed line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineRead {
    /// One line without its terminator (a trailing `\r` is tolerated).
    Line(Vec<u8>),
    /// A line longer than the cap; it was drained and discarded.
    Oversized,
    /// stdin reached end of file.
    Eof,
}

/// Reads one newline-terminated line without ever buffering more than `max_bytes`
/// of it. An over-long line is drained to its terminator and reported as
/// `Oversized`, so framing resynchronizes on the next line instead of desynchronizing
/// on a partial object.
pub fn read_line_capped<R: BufRead>(reader: &mut R, max_bytes: usize) -> io::Result<LineRead> {
    let mut line: Vec<u8> = Vec::new();
    let mut oversized = false;
    loop {
        let chunk = reader.fill_buf()?;
        if chunk.is_empty() {
            if oversized {
                return Ok(LineRead::Oversized);
            }
            if line.is_empty() {
                return Ok(LineRead::Eof);
            }
            trim_carriage_return(&mut line);
            return Ok(LineRead::Line(line));
        }
        match chunk.iter().position(|byte| *byte == b'\n') {
            Some(newline) => {
                if !oversized {
                    if line.len() + newline > max_bytes {
                        oversized = true;
                        line = Vec::new();
                    } else {
                        line.extend_from_slice(&chunk[..newline]);
                    }
                }
                reader.consume(newline + 1);
                if oversized {
                    return Ok(LineRead::Oversized);
                }
                trim_carriage_return(&mut line);
                return Ok(LineRead::Line(line));
            }
            None => {
                let taken = chunk.len();
                if !oversized {
                    if line.len() + taken > max_bytes {
                        oversized = true;
                        line = Vec::new();
                    } else {
                        line.extend_from_slice(chunk);
                    }
                }
                reader.consume(taken);
            }
        }
    }
}

fn trim_carriage_return(line: &mut Vec<u8>) {
    if line.last() == Some(&b'\r') {
        line.pop();
    }
}

#[path = "../../integer_json.rs"]
mod integer_json;
pub use integer_json::{Json, jarr, jbool, jint, jobj, jstr, juint};

pub const MAX_CONTROL_NAME_BYTES: usize = 64;

pub const E_BAD_REQUEST: &str = "E_BAD_REQUEST";
pub const E_UNKNOWN_OP: &str = "E_UNKNOWN_OP";
pub const E_UNKNOWN_CONTROL: &str = "E_UNKNOWN_CONTROL";
pub const E_UNSUPPORTED_CONTROL: &str = "E_UNSUPPORTED_CONTROL";
pub const E_BAD_RANGE: &str = "E_BAD_RANGE";
pub const E_FOCUS_FAILED: &str = "E_FOCUS_FAILED";
pub const E_INTERNAL: &str = "E_INTERNAL";
pub const E_RESPONSE_TOO_LARGE: &str = "E_RESPONSE_TOO_LARGE";

/// One command from the caller (§9.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    SetText {
        control: String,
        text: String,
    },
    GetText {
        control: String,
    },
    Focus {
        control: String,
    },
    Select {
        control: String,
        start: i64,
        end: i64,
    },
    SelectAll {
        control: String,
    },
    /// Bring the fixture's own window to the foreground. The fixture stands in
    /// for the user, so the probe never has to steal focus (§3).
    Foreground,
    GetDocState,
    CloseSelf {
        delay_ms: u64,
    },
    Exit,
}

impl Command {
    /// Wire name, used in diagnostics and tests.
    pub fn op(&self) -> &'static str {
        match self {
            Command::SetText { .. } => "set-text",
            Command::GetText { .. } => "get-text",
            Command::Focus { .. } => "focus",
            Command::Select { .. } => "select",
            Command::SelectAll { .. } => "select-all",
            Command::Foreground => "foreground",
            Command::GetDocState => "get-doc-state",
            Command::CloseSelf { .. } => "close-self",
            Command::Exit => "exit",
        }
    }
}

/// A parsed command plus the caller's correlation id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandEnvelope {
    pub id: Option<u64>,
    pub command: Command,
}

/// Typed execution failure: `code` is the wire code, `detail` the runbook explanation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CmdError {
    pub code: &'static str,
    pub detail: String,
}

impl CmdError {
    pub fn new(code: &'static str, detail: impl Into<String>) -> CmdError {
        CmdError {
            code,
            detail: detail.into(),
        }
    }

    pub fn unsupported_control(control: &str, op: &str) -> CmdError {
        CmdError::new(
            E_UNSUPPORTED_CONTROL,
            format!("'{op}' does not apply to control '{control}'"),
        )
    }
}

/// Control-name syntax: a non-empty, bounded, control-character-free identifier. Whether
/// the name exists in the scenario is answered by the scenario table, not here.
pub fn validate_control_name(name: &str) -> Result<(), CmdError> {
    if name.is_empty() {
        return Err(CmdError::new(E_BAD_REQUEST, "control name is empty"));
    }
    if name.len() > MAX_CONTROL_NAME_BYTES {
        return Err(CmdError::new(
            E_BAD_REQUEST,
            format!("control name exceeds {MAX_CONTROL_NAME_BYTES} bytes"),
        ));
    }
    if name
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(CmdError::new(
            E_BAD_REQUEST,
            format!("control name '{name}' contains whitespace or control characters"),
        ));
    }
    Ok(())
}

/// Best-effort id extraction so a rejected request can still be correlated.
pub fn id_of(value: &Json) -> Option<u64> {
    value.get("id").and_then(Json::as_u64)
}

/// Parses one command line.
pub fn parse_command(value: &Json) -> Result<CommandEnvelope, CmdError> {
    let id = id_of(value);
    let op = value
        .get("op")
        .and_then(Json::as_str)
        .ok_or_else(|| CmdError::new(E_BAD_REQUEST, "missing string field 'op'"))?;
    let command = match op {
        "set-text" => {
            let control = required_control(value)?;
            let text = value
                .get("text")
                .and_then(Json::as_str)
                .ok_or_else(|| CmdError::new(E_BAD_REQUEST, "missing string field 'text'"))?;
            Command::SetText {
                control,
                text: text.to_string(),
            }
        }
        "get-text" => Command::GetText {
            control: required_control(value)?,
        },
        "focus" => Command::Focus {
            control: required_control(value)?,
        },
        "foreground" => Command::Foreground,
        "select" => {
            let control = required_control(value)?;
            let start = required_i64(value, "start")?;
            let end = required_i64(value, "end")?;
            if start < 0 || end < start {
                return Err(CmdError::new(
                    E_BAD_RANGE,
                    format!("range {start}..{end} is not a forward range of non-negative offsets"),
                ));
            }
            Command::Select {
                control,
                start,
                end,
            }
        }
        "select-all" => Command::SelectAll {
            control: required_control(value)?,
        },
        "get-doc-state" => Command::GetDocState,
        "close-self" => Command::CloseSelf {
            delay_ms: match value.get("delay_ms") {
                Some(field) => field.as_u64().ok_or_else(|| {
                    CmdError::new(
                        E_BAD_REQUEST,
                        "field 'delay_ms' must be a non-negative integer",
                    )
                })?,
                None => 0,
            },
        },
        "exit" => Command::Exit,
        other => return Err(CmdError::new(E_UNKNOWN_OP, format!("unknown op '{other}'"))),
    };
    Ok(CommandEnvelope { id, command })
}

fn required_control(value: &Json) -> Result<String, CmdError> {
    let name = value
        .get("control")
        .and_then(Json::as_str)
        .ok_or_else(|| CmdError::new(E_BAD_REQUEST, "missing string field 'control'"))?;
    validate_control_name(name)?;
    Ok(name.to_string())
}

fn required_i64(value: &Json, key: &str) -> Result<i64, CmdError> {
    value.get(key).and_then(Json::as_i64).ok_or_else(|| {
        CmdError::new(
            E_BAD_REQUEST,
            format!("missing or invalid integer field '{key}'"),
        )
    })
}

/// Success response line; the trailing newline is part of the framing.
pub fn ok_line(id: Option<u64>, data: Option<Json>) -> String {
    finish(jobj(vec![
        ("id", id.map(juint).unwrap_or(Json::Null)),
        ("ok", jbool(true)),
        ("error", Json::Null),
        ("data", data.unwrap_or(Json::Null)),
    ]))
}

/// Failure response line. The reason string is carried in the `error` field as a short
/// code; `detail` is added so a runbook reader sees the exact reason.
pub fn error_line(id: Option<u64>, code: &str, detail: &str) -> String {
    finish(jobj(vec![
        ("id", id.map(juint).unwrap_or(Json::Null)),
        ("ok", jbool(false)),
        ("error", jstr(code)),
        ("detail", jstr(detail)),
        ("data", Json::Null),
    ]))
}

/// Serializes a response, guaranteeing the 1 MiB line limit by replacing an oversized
/// payload instead of truncating it into invalid JSON.
fn finish(value: Json) -> String {
    let mut line = value.to_json();
    if line.len() + 1 > MAX_MESSAGE_BYTES {
        line = jobj(vec![
            ("id", value.get("id").cloned().unwrap_or(Json::Null)),
            ("ok", jbool(false)),
            ("error", jstr(E_RESPONSE_TOO_LARGE)),
            (
                "detail",
                jstr(format!(
                    "response exceeded the {MAX_MESSAGE_BYTES}-byte line limit"
                )),
            ),
            ("data", Json::Null),
        ])
        .to_json();
    }
    line.push('\n');
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn read_all(input: &[u8], cap: usize) -> Vec<LineRead> {
        let mut reader = Cursor::new(input.to_vec());
        let mut out = Vec::new();
        loop {
            let item = read_line_capped(&mut reader, cap).expect("cursor framing cannot fail");
            let done = item == LineRead::Eof;
            out.push(item);
            if done {
                return out;
            }
        }
    }

    #[test]
    fn framing_round_trip_oversize_and_eof() {
        let reads = read_all(b"{\"op\":\"exit\"}\n{\"op\":\"exit\"}\r\n", 1024);
        assert_eq!(reads[0], LineRead::Line(b"{\"op\":\"exit\"}".to_vec()));
        assert_eq!(reads[1], LineRead::Line(b"{\"op\":\"exit\"}".to_vec()));
        assert_eq!(reads[2], LineRead::Eof);
        let mut oversize = vec![b'x'; 32];
        oversize.push(b'\n');
        oversize.extend_from_slice(b"{\"op\":\"exit\"}\n");
        assert_eq!(
            // cap 20: the 32-byte junk line is drained and reported, while the
            // 13-byte exit line still fits and proves the reader resynchronized.
            read_all(&oversize, 20),
            vec![
                LineRead::Oversized,
                LineRead::Line(b"{\"op\":\"exit\"}".to_vec()),
                LineRead::Eof
            ]
        );
    }

    #[test]
    fn every_documented_command_parses_with_its_id_echoed() {
        let cases: &[(&str, Command)] = &[
            (
                r#"{"id":1,"op":"set-text","control":"edit-main","text":"Hello world"}"#,
                Command::SetText {
                    control: "edit-main".to_string(),
                    text: "Hello world".to_string(),
                },
            ),
            (
                r#"{"id":2,"op":"get-text","control":"edit-main"}"#,
                Command::GetText {
                    control: "edit-main".to_string(),
                },
            ),
            (
                r#"{"id":3,"op":"focus","control":"edit-second"}"#,
                Command::Focus {
                    control: "edit-second".to_string(),
                },
            ),
            (
                r#"{"id":4,"op":"select","control":"edit-main","start":0,"end":11}"#,
                Command::Select {
                    control: "edit-main".to_string(),
                    start: 0,
                    end: 11,
                },
            ),
            (
                r#"{"id":5,"op":"select-all","control":"list-multi"}"#,
                Command::SelectAll {
                    control: "list-multi".to_string(),
                },
            ),
            (r#"{"id":6,"op":"get-doc-state"}"#, Command::GetDocState),
            (
                r#"{"id":7,"op":"close-self","delay_ms":500}"#,
                Command::CloseSelf { delay_ms: 500 },
            ),
            (
                r#"{"id":8,"op":"close-self"}"#,
                Command::CloseSelf { delay_ms: 0 },
            ),
            (r#"{"id":9,"op":"exit"}"#, Command::Exit),
        ];
        for (text, expected) in cases {
            let value = Json::parse(text).expect("command must parse as JSON");
            let envelope = parse_command(&value).expect("command must parse");
            assert_eq!(envelope.command, *expected, "{text}");
            assert!(envelope.id.is_some(), "{text}");
        }
        assert_eq!(Command::GetDocState.op(), "get-doc-state");
        assert_eq!(
            Command::SetText {
                control: "x".into(),
                text: String::new()
            }
            .op(),
            "set-text"
        );
    }

    #[test]
    fn malformed_commands_are_rejected_with_typed_codes() {
        let cases: &[(&str, &str)] = &[
            (r#"{}"#, E_BAD_REQUEST),
            (r#"{"id":1}"#, E_BAD_REQUEST),
            (r#"{"op":"nope"}"#, E_UNKNOWN_OP),
            (r#"{"op":"set-text","control":"edit-main"}"#, E_BAD_REQUEST),
            (r#"{"op":"set-text","text":"x"}"#, E_BAD_REQUEST),
            (
                r#"{"op":"set-text","control":"","text":"x"}"#,
                E_BAD_REQUEST,
            ),
            (
                r#"{"op":"set-text","control":"edit main","text":"x"}"#,
                E_BAD_REQUEST,
            ),
            (
                r#"{"op":"select","control":"edit-main","start":5,"end":2}"#,
                E_BAD_RANGE,
            ),
            (
                r#"{"op":"select","control":"edit-main","start":-1,"end":2}"#,
                E_BAD_RANGE,
            ),
            (
                r#"{"op":"select","control":"edit-main","start":0}"#,
                E_BAD_REQUEST,
            ),
            (r#"{"op":"close-self","delay_ms":"soon"}"#, E_BAD_REQUEST),
        ];
        for (text, expected) in cases {
            let Ok(value) = Json::parse(text) else {
                panic!("test fixture must be valid JSON: {text}");
            };
            // `{"id":null}` is valid JSON and simply yields no id.
            let error = parse_command(&value).expect_err("command must be rejected");
            assert_eq!(error.code, *expected, "{text}");
        }
        // A syntactically valid but unknown name is an execution-time E_UNKNOWN_CONTROL,
        // not a parse failure.
        let unknown = parse_command(&Json::parse(r#"{"op":"focus","control":"nope"}"#).unwrap())
            .expect("parses");
        assert_eq!(
            unknown.command,
            Command::Focus {
                control: "nope".to_string()
            }
        );
        // A null id is simply no id, not an error.
        let no_id =
            parse_command(&Json::parse(r#"{"op":"exit","id":null}"#).unwrap()).expect("parses");
        assert_eq!(no_id.id, None);
        assert!(validate_control_name("edit-main").is_ok());
        assert!(validate_control_name("").is_err());
        assert!(validate_control_name(&"x".repeat(MAX_CONTROL_NAME_BYTES + 1)).is_err());
        assert!(validate_control_name("edit\nmain").is_err());
    }

    #[test]
    fn response_lines_match_the_wire_contract() {
        let line = ok_line(Some(3), Some(jobj(vec![("control", jstr("edit-main"))])));
        assert!(line.ends_with('\n'));
        let parsed = Json::parse(line.trim_end()).expect("response must be valid JSON");
        assert_eq!(parsed.get("id").and_then(Json::as_u64), Some(3));
        assert_eq!(parsed.get("ok"), Some(&Json::Bool(true)));
        assert_eq!(parsed.get("error"), Some(&Json::Null));
        assert_eq!(
            parsed
                .get("data")
                .and_then(|data| data.get("control"))
                .and_then(Json::as_str),
            Some("edit-main")
        );

        let line = error_line(
            None,
            E_UNKNOWN_CONTROL,
            "control 'nope' is not present in scenario 'plain'",
        );
        let parsed = Json::parse(line.trim_end()).expect("response must be valid JSON");
        assert_eq!(parsed.get("id"), Some(&Json::Null));
        assert_eq!(parsed.get("ok"), Some(&Json::Bool(false)));
        assert_eq!(
            parsed.get("error").and_then(Json::as_str),
            Some(E_UNKNOWN_CONTROL)
        );
        assert!(
            parsed
                .get("detail")
                .and_then(Json::as_str)
                .unwrap()
                .contains("nope")
        );
    }

    #[test]
    fn oversized_responses_are_replaced_not_truncated() {
        let line = ok_line(
            Some(1),
            Some(jobj(vec![("text", jstr("a".repeat(MAX_MESSAGE_BYTES)))])),
        );
        assert!(line.len() <= MAX_MESSAGE_BYTES);
        let parsed = Json::parse(line.trim_end()).expect("replacement must be valid JSON");
        assert_eq!(parsed.get("ok"), Some(&Json::Bool(false)));
        assert_eq!(
            parsed.get("error").and_then(Json::as_str),
            Some(E_RESPONSE_TOO_LARGE)
        );
        assert_eq!(parsed.get("id").and_then(Json::as_u64), Some(1));
    }
}
