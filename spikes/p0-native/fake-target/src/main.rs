//! `stet-p0-native-target`: the package-2 disposable target fixture.
//!
//! Startup (§9.2): `stet-p0-native-target --scenario plain|two-controls|password|multiselect|destruct
//! [--title <t>] [--stdio]`. `--stdio` is accepted and ignored: the stdio command loop is
//! always on. Unknown arguments are fatal (exit 2) with usage on stderr.
//!
//! Threading: the window and its controls are created on, and owned by, the main thread,
//! which pumps messages. A reader thread parses stdin commands and hands each one to the
//! window procedure with a synchronous `SendMessageW(WM_APP + 1)`; the window procedure
//! executes it on the owning thread (so `SetFocus` and control messages are legal) and
//! writes the response line back into the job. Responses are written and flushed by the
//! reader thread, giving exactly one response line per command in order.
//!
//! The process ends on `exit`, on stdin EOF, or after a `close-self` delay posts
//! `WM_CLOSE`; the reader thread is left parked in its stdin read and the process exit
//! terminates it.

mod cmd;
mod controls;

use std::cell::RefCell;
use std::io::{BufReader, Write};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG, PostMessageW,
    PostQuitMessage, TranslateMessage, WM_APP, WM_CLOSE, WM_DESTROY,
};

use crate::cmd::{Command, Json};
use crate::controls::{LiveWindow, WINDOW_CLASS, scenario, scenario_names};

const USAGE: &str = "usage: stet-p0-native-target --scenario plain|two-controls|password|multiselect|destruct [--title <text>] [--stdio]";

/// Private window message carrying one boxed command job to the owning thread.
const WM_COMMAND_JOB: u32 = WM_APP + 1;

/// One command handed to the window procedure; the reader thread owns the box and reads
/// the response back out after the synchronous send returns.
struct Job {
    id: Option<u64>,
    command: Command,
    response: Option<String>,
}

thread_local! {
    /// The live fixture, owned by the window's thread.
    static WINDOW: RefCell<Option<LiveWindow>> = const { RefCell::new(None) };
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Arguments {
    scenario: String,
    title: String,
}

fn parse_args<I: Iterator<Item = String>>(args: I) -> Result<Arguments, String> {
    let mut parsed = Arguments {
        scenario: "plain".to_string(),
        title: "Stet P0 target".to_string(),
    };
    let mut args = args;
    while let Some(argument) = args.next() {
        let (name, inline) = match argument.split_once('=') {
            Some((name, value)) => (name.to_string(), Some(value.to_string())),
            None => (argument, None),
        };
        match name.as_str() {
            "--scenario" => {
                parsed.scenario = match inline {
                    Some(value) => value,
                    None => args
                        .next()
                        .ok_or_else(|| "--scenario requires a name".to_string())?,
                };
            }
            "--title" => {
                parsed.title = match inline {
                    Some(value) => value,
                    None => args
                        .next()
                        .ok_or_else(|| "--title requires text".to_string())?,
                };
            }
            // The host passes this flag; stdio framing is unconditional, so it is a no-op.
            "--stdio" => {}
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    Ok(parsed)
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_COMMAND_JOB => {
            // Safety: the sender keeps the boxed `Job` alive across the synchronous
            // `SendMessageW` call, so this pointer is valid for the whole call and the box
            // is never moved or freed here.
            let job = unsafe { &mut *(lparam.0 as *mut Job) };
            let line = WINDOW.with(|slot| {
                let borrowed = slot.borrow();
                match borrowed.as_ref() {
                    Some(window) => match window.execute(&job.command) {
                        Ok(data) => cmd::ok_line(job.id, Some(data)),
                        Err(error) => cmd::error_line(job.id, error.code, &error.detail),
                    },
                    None => cmd::error_line(
                        job.id,
                        cmd::E_INTERNAL,
                        "the fixture window is not initialised",
                    ),
                }
            });
            job.response = Some(line);
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn write_line(writer: &mut impl Write, line: &str) -> bool {
    writer
        .write_all(line.as_bytes())
        .and_then(|()| writer.flush())
        .is_ok()
}

/// Reads one command per line and executes it on the window's thread.
fn serve_stdin(hwnd_raw: usize) {
    let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
    let stdin = std::io::stdin();
    let mut reader = BufReader::new(stdin.lock());
    let stdout = std::io::stdout();
    let mut writer = stdout.lock();
    loop {
        let bytes = match cmd::read_line_capped(&mut reader, cmd::MAX_MESSAGE_BYTES) {
            Ok(cmd::LineRead::Eof) => {
                let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                return;
            }
            Ok(cmd::LineRead::Oversized) => {
                let line = cmd::error_line(
                    None,
                    cmd::E_BAD_REQUEST,
                    &format!(
                        "command line exceeded the {}-byte limit and was discarded",
                        cmd::MAX_MESSAGE_BYTES
                    ),
                );
                if !write_line(&mut writer, &line) {
                    return;
                }
                continue;
            }
            Ok(cmd::LineRead::Line(bytes)) => bytes,
            Err(_) => return,
        };
        let text = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(_) => {
                let line =
                    cmd::error_line(None, cmd::E_BAD_REQUEST, "command line is not valid UTF-8");
                if !write_line(&mut writer, &line) {
                    return;
                }
                continue;
            }
        };
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let value = match Json::parse(text) {
            Ok(value) => value,
            Err(error) => {
                let line = cmd::error_line(
                    None,
                    cmd::E_BAD_REQUEST,
                    &format!("invalid JSON at byte {}: {}", error.offset, error.reason),
                );
                if !write_line(&mut writer, &line) {
                    return;
                }
                continue;
            }
        };
        let envelope = match cmd::parse_command(&value) {
            Ok(envelope) => envelope,
            Err(error) => {
                let line = cmd::error_line(cmd::id_of(&value), error.code, &error.detail);
                if !write_line(&mut writer, &line) {
                    return;
                }
                continue;
            }
        };
        let mut job = Box::new(Job {
            id: envelope.id,
            command: envelope.command,
            response: None,
        });
        let pointer = &mut *job as *mut Job;
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::SendMessageW(
                hwnd,
                WM_COMMAND_JOB,
                Some(WPARAM(0)),
                Some(LPARAM(pointer as isize)),
            );
        }
        let line = job.response.take().unwrap_or_else(|| {
            cmd::error_line(
                job.id,
                cmd::E_INTERNAL,
                "the fixture did not answer the command",
            )
        });
        if !write_line(&mut writer, &line) {
            return;
        }
        if job.command == Command::Exit {
            let _ = unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            return;
        }
    }
}

fn main() {
    let arguments = match parse_args(std::env::args().skip(1)) {
        Ok(arguments) => arguments,
        Err(message) => {
            eprintln!("stet-p0-native-target: {message}");
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    let scenario = match scenario(&arguments.scenario) {
        Some(scenario) => scenario,
        None => {
            eprintln!(
                "stet-p0-native-target: unknown scenario '{}'; expected one of {}",
                arguments.scenario,
                scenario_names().join(", ")
            );
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    let window = match unsafe { LiveWindow::create(scenario, &arguments.title, Some(wnd_proc)) } {
        Ok(window) => window,
        Err(message) => {
            eprintln!("stet-p0-native-target: {message}");
            std::process::exit(3);
        }
    };
    let hwnd_raw = window.hwnd.0 as usize;
    let pid = window.pid;
    eprintln!(
        "stet-p0-native-target: ready scenario={} title={:?} class={} hwnd={} pid={}",
        scenario.name, arguments.title, WINDOW_CLASS, hwnd_raw, pid
    );
    WINDOW.with(|slot| *slot.borrow_mut() = Some(window));
    std::thread::spawn(move || serve_stdin(hwnd_raw));

    let mut message = MSG::default();
    loop {
        let result = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if result.0 == -1 || !result.as_bool() {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> impl Iterator<Item = String> {
        items.iter().map(|item| item.to_string())
    }

    #[test]
    fn defaults_match_the_issued_startup_contract() {
        let parsed = parse_args(args(&[])).expect("no arguments is valid");
        assert_eq!(parsed.scenario, "plain");
        assert_eq!(parsed.title, "Stet P0 target");
    }

    #[test]
    fn scenario_title_and_stdio_flags_are_parsed() {
        let parsed = parse_args(args(&[
            "--scenario",
            "two-controls",
            "--title",
            "Stet P0 target",
        ]))
        .unwrap();
        assert_eq!(parsed.scenario, "two-controls");
        assert_eq!(parsed.title, "Stet P0 target");
        let inline = parse_args(args(&[
            "--scenario=destruct",
            "--title=multi word title",
            "--stdio",
        ]))
        .unwrap();
        assert_eq!(inline.scenario, "destruct");
        assert_eq!(inline.title, "multi word title");
        assert!(scenario(&inline.scenario).is_some());
    }

    #[test]
    fn malformed_arguments_and_unknown_scenarios_are_rejected() {
        assert!(parse_args(args(&["--scenario"])).is_err());
        assert!(parse_args(args(&["--title"])).is_err());
        assert!(parse_args(args(&["--nope"])).is_err());
        let parsed = parse_args(args(&["--scenario", "nope"])).unwrap();
        assert!(scenario(&parsed.scenario).is_none());
    }
}
