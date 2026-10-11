//! `stet-v2-uia`: windowless multithreaded-apartment UIA capture broker for the
//! production native adapter promoted from the qualified Package 2 broker.
//!
//! Production binary accepts no fixture flags or hang/slow/dump commands.
//! Wire requests stay private, bounded, and deadline checked.
//!
//! Deadline discipline: the deadline is checked at every step boundary. A single UIA
//! call that blocks inside the provider cannot be interrupted in-process, which is
//! exactly why the host owns the kill/restart path (P2-SCOPE §8).

mod com;
mod outcomes;
// Wire variants from the qualified protocol stay decodable so fixture-only
// commands can be explicitly refused instead of accepted in production.
#[allow(dead_code)]
mod proto;
mod sha256;
#[allow(dead_code)]
mod uia;

use std::io::{BufReader, Write};
use std::time::Instant;

use windows::Win32::System::Threading::GetCurrentProcessId;

use crate::outcomes::ErrorCode;
use crate::proto::{Answer, Json, LineRead, Request, jobj, jstr, juint, response_line};

fn main() {
    if std::env::args().nth(1).is_some() {
        std::process::exit(2);
    }
    let _apartment = match com::init_mta() {
        Ok(apartment) => apartment,
        Err(error) => {
            eprintln!("stet-v2-uia: CoInitializeEx(COINIT_MULTITHREADED) failed: {error}");
            std::process::exit(3);
        }
    };
    let automation = match com::create_automation() {
        Ok(automation) => automation,
        Err(error) => {
            eprintln!("stet-v2-uia: CUIAutomation could not be created: {error}");
            std::process::exit(3);
        }
    };
    let pid = unsafe { GetCurrentProcessId() };
    let started = Instant::now();
    let stdin = std::io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    let stdout = std::io::stdout();
    let mut writer = stdout.lock();
    let mut running = true;
    while running {
        let bytes = match proto::read_line_capped(&mut reader, proto::MAX_MESSAGE_BYTES) {
            Ok(LineRead::Eof) => break,
            Ok(LineRead::Oversized) => {
                let answer = Answer::failed(
                    ErrorCode::OversizeLine,
                    Some(jobj(vec![(
                        "detail",
                        jstr(format!(
                            "request line exceeded the {}-byte limit and was discarded",
                            proto::MAX_MESSAGE_BYTES
                        )),
                    )])),
                );
                if !emit(&mut writer, None, answer) {
                    std::process::exit(4);
                }
                continue;
            }
            Ok(LineRead::Line(bytes)) => bytes,
            Err(error) => {
                eprintln!("stet-v2-uia: stdin read failed: {error}");
                break;
            }
        };
        let text = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => {
                let answer = Answer::failed(
                    ErrorCode::BadRequest,
                    Some(jobj(vec![(
                        "detail",
                        jstr("request line is not valid UTF-8"),
                    )])),
                );
                if !emit(&mut writer, None, answer) {
                    std::process::exit(4);
                }
                continue;
            }
        };
        let text = text.trim();
        if text.is_empty() {
            // Blank keepalive lines carry no request and get no response.
            continue;
        }
        let value = match Json::parse(text) {
            Ok(value) => value,
            Err(error) => {
                let answer = Answer::failed(
                    ErrorCode::BadRequest,
                    Some(jobj(vec![(
                        "detail",
                        jstr(format!(
                            "invalid JSON at byte {}: {}",
                            error.offset, error.reason
                        )),
                    )])),
                );
                if !emit(&mut writer, None, answer) {
                    std::process::exit(4);
                }
                continue;
            }
        };
        let id = proto::request_id(&value);
        let request = match Request::parse(&value) {
            Ok(request) => request,
            Err(error) => {
                let answer =
                    Answer::failed(error.code, Some(jobj(vec![("detail", jstr(error.detail))])));
                if !emit(&mut writer, id, answer) {
                    std::process::exit(4);
                }
                continue;
            }
        };
        let answer = match request {
            Request::Ping => Answer::info(jobj(vec![
                ("pid", juint(pid as u64)),
                ("uptime_ms", juint(started.elapsed().as_millis() as u64)),
            ])),
            Request::Slow { .. } | Request::Hang => Answer::failed(ErrorCode::BadRequest, None),
            Request::Shutdown => {
                if !emit(&mut writer, id, Answer::info(Json::Null)) {
                    std::process::exit(4);
                }
                running = false;
                Answer::info(Json::Null)
            }
            Request::Capture(args) => uia::capture(&automation, &args),
            Request::FocusedSignature(args) => uia::focused_signature(&automation, &args),
            Request::ReadRange(args) => uia::read_range(&automation, &args),
            Request::DumpElement(_) => Answer::failed(ErrorCode::BadRequest, None),
        };
        if running && !emit(&mut writer, id, answer) {
            std::process::exit(4);
        }
    }
}

fn emit(writer: &mut impl Write, id: Option<u64>, answer: Answer) -> bool {
    let line = response_line(id, answer.ok, answer.outcome, answer.error, answer.data);
    writer
        .write_all(line.as_bytes())
        .and_then(|()| writer.flush())
        .is_ok()
}
