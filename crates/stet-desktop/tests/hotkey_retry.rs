#![cfg(windows)]

use std::time::{Duration, Instant};
use stet_v2_desktop::hotkeys::{self, BindingRequest};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
};

#[test]
fn a_launch_conflict_recovers_after_the_real_windows_timer_fires() {
    struct HeldKey;
    impl Drop for HeldKey {
        fn drop(&mut self) {
            unsafe { UnregisterHotKey(std::ptr::null_mut(), 0xBC00) };
        }
    }
    assert_ne!(
        unsafe {
            RegisterHotKey(
                std::ptr::null_mut(),
                0xBC00,
                MOD_ALT | MOD_CONTROL | MOD_SHIFT,
                0x87,
            )
        },
        0,
        "the owned Ctrl+Alt+Shift+F24 fixture must be available"
    );
    let held = HeldKey;
    let pump = hotkeys::start(vec![BindingRequest {
        id: "review".into(),
        binding: "Ctrl+Alt+Shift+F24".into(),
    }]);
    let controller = pump.controller();
    assert!(controller.registration().1[0].conflict.is_some());
    drop(held);
    let deadline = Instant::now() + Duration::from_secs(6);
    while controller.registration().1[0].conflict.is_some() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        controller.registration().1[0].conflict.is_none(),
        "the pump must recover a released startup conflict without an explicit edit"
    );
    drop(pump);
    assert_ne!(
        unsafe {
            RegisterHotKey(
                std::ptr::null_mut(),
                0xBC00,
                MOD_ALT | MOD_CONTROL | MOD_SHIFT,
                0x87,
            )
        },
        0,
        "dropping the pump must release its owned registration"
    );
    drop(HeldKey);
}
