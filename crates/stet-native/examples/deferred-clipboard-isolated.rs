//! Explicit opt-in private-window-station clipboard regression. Never run on WinSta0.
#[cfg(all(windows, feature = "test-support"))]
fn main() {
    if let Err(error) = stet_v2_native::test_support::deferred_isolated_entry() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[cfg(not(all(windows, feature = "test-support")))]
fn main() {
    eprintln!("Requires Windows and explicit --features test-support; no clipboard accessed.");
    std::process::exit(2);
}
