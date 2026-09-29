//! `stet-p0-native-uia`: windowless multithreaded-apartment UIA capture broker for the
//! package-2 native probe.
//!
//! Protocol: P2-SCOPE §9.1 — one JSON object per line on stdin/stdout, a line at most
//! 1 MiB, stderr for diagnostics only. Test modes: `--hang` never answers any request
//! (the caller's deadline/kill/restart path ends it) and `--slow <ms>` delays every
//! answer so a slow broker can be exercised; a delayed capture still honours the
//! caller's deadline and returns `timeout`.
//!
//! Deadline discipline: the deadline is checked at every step boundary. A single UIA
//! call that blocks inside the provider cannot be interrupted in-process, which is
//! exactly why the host owns the kill/restart path (P2-SCOPE §8).

mod com;
mod outcomes;
mod proto;
mod sha256;
mod uia;

use std::io::{BufReader, Write};
use std::time::{Duration, Instant};

use windows::Win32::System::Threading::GetCurrentProcessId;

use crate::outcomes::ErrorCode;
use crate::proto::{Answer, Json, LineRead, Request, jobj, jstr, juint, response_line};

const USAGE: &str = "usage: stet-p0-native-uia [--hang] [--slow <ms>]";

#[derive(Clone, Copy, Debug, Default)]
struct Options {
    hang: bool,
    slow_ms: u64,
}

fn main() {
    let options = match parse_args(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("stet-p0-native-uia: {message}");
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    let _apartment = match com::init_mta() {
        Ok(apartment) => apartment,
        Err(error) => {
            eprintln!("stet-p0-native-uia: CoInitializeEx(COINIT_MULTITHREADED) failed: {error}");
            std::process::exit(3);
        }
    };
    let automation = match com::create_automation() {
        Ok(automation) => automation,
        Err(error) => {
            eprintln!("stet-p0-native-uia: CUIAutomation could not be created: {error}");
            std::process::exit(3);
        }
    };
    let pid = unsafe { GetCurrentProcessId() };
    let started = Instant::now();
    eprintln!(
        "stet-p0-native-uia: ready pid={pid} mode={} slow_ms={}",
        if options.hang { "hang" } else { "serve" },
        options.slow_ms
    );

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
                eprintln!("stet-p0-native-uia: stdin read failed: {error}");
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
        if options.hang {
            hang_forever();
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
            Request::Slow { ms } => {
                std::thread::sleep(Duration::from_millis(ms));
                Answer::info(jobj(vec![("ms", juint(ms))]))
            }
            Request::Hang => hang_forever(),
            Request::Shutdown => {
                if !emit(&mut writer, id, Answer::info(Json::Null)) {
                    std::process::exit(4);
                }
                running = false;
                Answer::info(Json::Null)
            }
            Request::Capture(args) => {
                slow_pause(options.slow_ms);
                uia::capture(&automation, &args)
            }
            Request::FocusedSignature(args) => {
                slow_pause(options.slow_ms);
                uia::focused_signature(&automation, &args)
            }
            Request::ReadRange(args) => {
                slow_pause(options.slow_ms);
                uia::read_range(&automation, &args)
            }
            Request::DumpElement(args) => {
                slow_pause(options.slow_ms);
                uia::dump_element(&automation, &args)
            }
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

/// `--slow` test mode: a delayed answer still has to respect the caller's deadline, and
/// it does, because the deadline is evaluated inside the capture pipeline after this pause.
fn slow_pause(ms: u64) {
    if ms > 0 {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

/// `--hang` / the `hang` op: never answer again. The process is ended by the caller's
/// deadline, kill and restart path, which is the behaviour under test.
fn hang_forever() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

fn parse_args<I: Iterator<Item = String>>(args: I) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args;
    while let Some(argument) = args.next() {
        let (name, inline) = match argument.split_once('=') {
            Some((name, value)) => (name.to_string(), Some(value.to_string())),
            None => (argument, None),
        };
        match name.as_str() {
            "--hang" => options.hang = true,
            "--slow" => {
                let value = match inline {
                    Some(value) => value,
                    None => args
                        .next()
                        .ok_or_else(|| "--slow requires a millisecond value".to_string())?,
                };
                options.slow_ms = value
                    .parse::<u64>()
                    .map_err(|_| format!("--slow value '{value}' is not a non-negative integer"))?;
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> impl Iterator<Item = String> {
        items.iter().map(|item| item.to_string())
    }

    #[test]
    fn default_mode_serves_requests() {
        let options = parse_args(args(&[])).expect("no arguments is valid");
        assert!(!options.hang);
        assert_eq!(options.slow_ms, 0);
    }

    #[test]
    fn hang_and_slow_flags_are_parsed_in_both_forms() {
        assert!(parse_args(args(&["--hang"])).unwrap().hang);
        assert_eq!(parse_args(args(&["--slow", "400"])).unwrap().slow_ms, 400);
        assert_eq!(parse_args(args(&["--slow=250"])).unwrap().slow_ms, 250);
        let both = parse_args(args(&["--slow", "0", "--hang"])).unwrap();
        assert!(both.hang);
        assert_eq!(both.slow_ms, 0);
    }

    #[test]
    fn malformed_arguments_are_rejected_explicitly() {
        assert!(parse_args(args(&["--slow"])).is_err());
        assert!(parse_args(args(&["--slow", "fast"])).is_err());
        assert!(parse_args(args(&["--slow=-1"])).is_err());
        assert!(parse_args(args(&["--nope"])).is_err());
        assert!(parse_args(args(&["extra"])).is_err());
    }
}
