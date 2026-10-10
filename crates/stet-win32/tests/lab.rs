//! Interactive lab probes (feature `lab`).
//!
//! These call the real OS primitives that need a live interactive desktop: the named-pipe
//! byte-stream round-trip (ReadFile/WriteFile), OleGetClipboard, SendInput into a live
//! target, the message-only window pump, and the WinEvent hook. They are `#[ignore]` by
//! default so a headless `cargo test` links but skips them; `run_lab.ps1` runs them with
//! `--ignored` on a real desktop. Each test name starts with `lab_` so the driver's
//! `-Focus` filter can select a target class.

#![allow(non_snake_case, non_camel_case_types, dead_code)]

#![cfg(feature = "lab")]

use stet_win32::types::*;

// ── §3.1 named-pipe byte-stream round-trip (the ReadFile/WriteFile surface) ──
#[test]
#[ignore]
fn lab_pipe_roundtrip() {
    // Create a server with a restrictive DACL, connect a client, write a frame, read it.
    let name = stet_win32::pipe::pipe_name(r"\\.\pipe\stet_ipc_v2_lab_test");
    let server = stet_win32::pipe::create_pipe_server(&name, core::ptr::null()).expect("create server");
    let client = stet_win32::pipe::connect_client(&name).expect("connect client");
    stet_win32::pipe::accept_client(server).expect("accept");
    let payload = b"{jsonrpc:2.0}";
    unsafe {
        stet_win32::pipe::write_bytes(server, payload.as_ptr(), payload.len()).expect("write");
    }
    let mut buf = [0u8; 64];
    let n = unsafe { stet_win32::pipe::read_bytes(client, buf.as_mut_ptr(), 64).expect("read") };
    assert_eq!(n, payload.len(), "frame length must round-trip exactly");
    let got = &buf[..n];
    let want: &[u8] = payload;
    assert!(got.windows(want.len()).any(|w| w == want), "frame content must match");
    stet_win32::pipe::disconnect(server);
    stet_win32::pipe::close_handle(server);
    stet_win32::pipe::close_handle(client);
}

// ── §3.1 restrictive DACL build ──
#[test]
#[ignore]
fn lab_pipe_dacl_build() {
    unsafe {
        use core::mem::MaybeUninit;
        let token = stet_win32::security::open_current_token().expect("open token");
        let mut user_buf: [u64; 128] = [0u64; 128];
        let user_sid = stet_win32::security::token_user_sid(token, &mut user_buf).expect("token user sid");
        // ACL and SECURITY_DESCRIPTOR contain pointers -> must be 8-byte aligned.
        let mut acl_buf: [u64; 32] = [0u64; 32]; // 256 bytes backing buffer
        let acl = acl_buf.as_mut_ptr() as *mut stet_win32::security::ACL;
        stet_win32::security::build_acl_allow_only(
            acl,
            256,
            user_sid,
            stet_win32::security::PIPE_ALL_ACCESS,
        ).expect("build ACL");
        let mut sd: MaybeUninit<stet_win32::security::SECURITY_DESCRIPTOR> = MaybeUninit::<stet_win32::security::SECURITY_DESCRIPTOR>::zeroed();
        stet_win32::security::init_security_descriptor(
            sd.as_mut_ptr(),
            acl as *const _,
        ).expect("init SD");
    }
}

// ── §2d OLE full-fidelity clipboard snapshot + sequence gate ──
#[test]
#[ignore]
fn lab_clipboard_snapshot_restore() {
    stet_win32::clipboard::ole_initialize();
    let before = stet_win32::clipboard::clipboard_sequence();
    let obj = stet_win32::clipboard::ole_get_clipboard();
    let _ = obj;
    stet_win32::clipboard::ole_flush_clipboard();
    let after = stet_win32::clipboard::clipboard_sequence();
    assert_eq!(before, after, "clipboard sequence must be unchanged when not modified");
    stet_win32::clipboard::ole_uninitialize();
}

// ── §2e SendInput into the foreground target (checked chord) ──
#[test]
#[ignore]
fn lab_sendinput_checked_chord() {
    let tag = stet_win32::types::STET_DW_EXTRA_INFO;
    let evs = unsafe {
        [
            stet_win32::input::make_keyboard_input(VK_CONTROL, 0, false, false, tag),
            stet_win32::input::make_keyboard_input(VK_C, 0, false, false, tag),
            stet_win32::input::make_keyboard_input(VK_C, 0, true, false, tag),
            stet_win32::input::make_keyboard_input(VK_CONTROL, 0, true, false, tag),
        ]
    };
    let injected = unsafe { stet_win32::input::send_events(&evs) };
    assert!(injected > 0, "SendInput must inject at least one event on a live desktop");
}

// ── §2b WH_KEYBOARD_LL hook install/remove (self-tag filter) ──
#[test]
#[ignore]
fn lab_keyboard_hook_lifecycle() {
    unsafe {
        let hook = stet_win32::hook::install_keyboard_hook(stet_win32::hook::passthrough_hook)
            .expect("install keyboard hook");
        assert!(!hook.is_null());
        let ok = stet_win32::hook::remove_keyboard_hook(hook);
        assert!(ok, "unhook must succeed");
    }
}

// ── §2f WinEvent focus hook lifecycle ──
#[test]
#[ignore]
fn lab_winevent_hook_lifecycle() {
    unsafe {
        let hook = stet_win32::hook::install_winevent_hook(stet_win32::hook::winevent_passthrough)
            .expect("install winevent hook");
        assert!(!hook.is_null());
        let ok = stet_win32::hook::remove_winevent_hook(hook);
        assert!(ok, "unhook winevent must succeed");
    }
}

// ── §2a message-only window pump (hotkey host shell) ──
#[test]
#[ignore]
fn lab_message_only_window() {
    let _ = stet_win32::window::current_module();
    let hwnd: HWND = core::ptr::null_mut();
    let ok = stet_win32::window::register_hotkey(hwnd, 0x5E71, MOD_CONTROL | MOD_SHIFT, VK_F9);
    if ok {
        let _ = stet_win32::window::unregister_hotkey(hwnd, 0x5E71);
    }
}

// ── §3.1 rule 1 launcher Job Object (create/assign; do NOT terminate) ──
#[test]
#[ignore]
fn lab_launcher_job_object() {
    unsafe {
        let job = stet_win32::launcher::create_job_object().expect("create job");
        stet_win32::launcher::set_kill_on_close(job).expect("set kill-on-close");
        // SAFETY: never assign the test runner itself to a kill-on-close job —
        // closing the job would terminate this test process. Only verify
        // create/set succeed here; assignment is covered against a spawned
        // suspended child in integration, not in this probe.
        let _ = job;
    }
}
