//! COM apartment ownership for the sidecar (P2-SCOPE §8; MSDN "Understanding
//! Threading Issues" / "UI Automation Threading").
//!
//! The UIA client lives in a *windowless* multithreaded apartment: the sidecar calls
//! `CoInitializeEx(NULL, COINIT_MULTITHREADED)` exactly once on its thread and creates
//! the `CUIAutomation` object there. `CoUninitialize` must be called once per
//! successful initialization — including the `S_FALSE` "already initialized with the
//! same model" result — so the apartment is owned by a value that balances it on drop.

use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
use windows::core::Error;

/// Owns one successful `CoInitializeEx` on the current thread.
pub struct Apartment {
    _not_constructible_outside: (),
}

/// Initializes the current thread as a multithreaded apartment.
pub fn init_mta() -> Result<Apartment, Error> {
    // `CoInitializeEx` returns S_FALSE for an already-initialized thread; windows-rs
    // maps both S_OK and S_FALSE to `Ok`, and `CoUninitialize` still has to balance it.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
    Ok(Apartment {
        _not_constructible_outside: (),
    })
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

/// Creates the UIA entry point object (`CUIAutomation`, CLSID_CLSID_CUIAutomation).
/// `CLSCTX_ALL` covers the in-process local server that provides it.
pub fn create_automation() -> Result<IUIAutomation, Error> {
    unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL) }
}
