//! Resolve saved launch requests without mistaking import provenance for a runtime measurement.
use crate::settings_store::SettingsDocument;
use serde_json::Value;
use stet_v2_engine::{BackendDevice, FlashAttention, LaunchHardware, LaunchRequest};
#[cfg(windows)]
mod platform {
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows_sys::Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                DBT_DEVNODES_CHANGED, DEVICE_NOTIFY_WINDOW_HANDLE, PBT_APMRESUMEAUTOMATIC,
                PBT_APMRESUMESUSPEND, WM_DEVICECHANGE, WM_NCDESTROY, WM_POWERBROADCAST,
            },
        },
    };

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterSuspendResumeNotification(
            hrecipient: HANDLE,
            flags: u32,
        ) -> *mut core::ffi::c_void;
        fn UnregisterSuspendResumeNotification(handle: *mut core::ffi::c_void) -> i32;
    }

    pub(super) static DEVICE_CHANGE: AtomicBool = AtomicBool::new(false);

    pub(super) fn needs_recheck(message: u32, event: WPARAM) -> bool {
        (message == WM_POWERBROADCAST
            && (event == PBT_APMRESUMEAUTOMATIC as WPARAM
                || event == PBT_APMRESUMESUSPEND as WPARAM))
            || (message == WM_DEVICECHANGE && event == DBT_DEVNODES_CHANGED as WPARAM)
    }

    unsafe extern "system" fn device_notifications(
        window: HWND,
        message: u32,
        event: WPARAM,
        data: LPARAM,
        subclass: usize,
        ref_data: usize,
    ) -> LRESULT {
        if needs_recheck(message, event) {
            DEVICE_CHANGE.store(true, Ordering::Relaxed);
        }
        // The window thread owns this callback. Forward every message to the existing chain.
        unsafe {
            if message == WM_NCDESTROY {
                if ref_data != 0 {
                    UnregisterSuspendResumeNotification(ref_data as *mut core::ffi::c_void);
                }
                RemoveWindowSubclass(window, Some(device_notifications), subclass);
            }
            DefSubclassProc(window, message, event, data)
        }
    }

    pub fn watch_device_changes(window: &tauri::WebviewWindow) -> Result<(), String> {
        let handle = window.hwnd().map_err(|error| error.to_string())?.0 as HWND;
        let power_notify = unsafe {
            RegisterSuspendResumeNotification(handle as HANDLE, DEVICE_NOTIFY_WINDOW_HANDLE)
        };
        if power_notify.is_null() {
            return Err("Windows suspend/resume notifications could not be attached.".into());
        }
        // Tauri setup runs on the window's thread. The callback has no borrowed data.
        const DEVICE_SUBCLASS_ID: usize = 0x5354_4554;
        if unsafe {
            SetWindowSubclass(
                handle,
                Some(device_notifications),
                DEVICE_SUBCLASS_ID,
                power_notify as usize,
            )
        } == 0
        {
            unsafe {
                UnregisterSuspendResumeNotification(power_notify);
            }
            return Err("Windows device change notifications could not be attached.".into());
        }
        Ok(())
    }

    pub fn take_device_change() -> bool {
        DEVICE_CHANGE.swap(false, Ordering::Relaxed)
    }
}

#[cfg(windows)]
pub use platform::{take_device_change, watch_device_changes};

/// macOS has no Win32 suspend/device message hook; CUDA residency rechecks are
/// Windows-specific, so watching is a no-op there.
#[cfg(not(windows))]
pub fn watch_device_changes(_window: &tauri::WebviewWindow) -> Result<(), String> {
    Ok(())
}

#[cfg(not(windows))]
pub fn take_device_change() -> bool {
    false
}

fn gpu(value: &Value) -> Result<Option<u32>, String> {
    let imported = value.get("v1_value");
    let raw = imported.unwrap_or(value);
    if raw.is_null() {
        return Ok(None);
    }
    let count = raw
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or("GPU layers must be Auto or a non-negative 32-bit integer.")?;
    // This is the recorded V2 policy for preserved V1 requests, not a V1 sentinel.
    Ok(if imported.is_some() && matches!(count, 99 | 999) {
        None
    } else {
        Some(count)
    })
}

fn flash(value: &Value) -> Result<FlashAttention, String> {
    if let Some(raw) = value.get("v1_value") {
        return match raw.as_bool() {
            Some(true) => Ok(FlashAttention::Auto),
            Some(false) => Ok(FlashAttention::Off),
            None => Err("The imported flash-attention request is not a boolean.".into()),
        };
    }
    match value {
        Value::Null => Ok(FlashAttention::Auto),
        Value::Bool(true) => Ok(FlashAttention::On),
        Value::Bool(false) => Ok(FlashAttention::Off),
        Value::String(text) if text == "auto" => Ok(FlashAttention::Auto),
        _ => Err("Flash attention must be Auto, On or Off.".into()),
    }
}

/// A separate chat model inherits each shared leaf unless an explicit override exists.
/// A shared correction/chat backend always retains its correction launch request.
pub fn requested(
    settings: &SettingsDocument,
    separate_chat: bool,
) -> Result<LaunchRequest, String> {
    let shared = &settings.body()["models"]["shared_hardware"];
    let overrides = &settings.body()["models"]["chat"]["hardware_overrides"];
    let leaf = |key: &str| {
        if separate_chat {
            overrides.get(key).unwrap_or(&shared[key])
        } else {
            &shared[key]
        }
    };
    let device = BackendDevice::from_setting(settings.backend_device().map_err(|_| {
        "The stored backend device is not text. It was preserved; choose Auto, CPU or CUDA."
    })?)
    .ok_or(
        "The stored backend device is not Auto, CPU or CUDA. The unknown value was preserved; choose a supported device.",
    )?;
    Ok(LaunchRequest {
        hardware: LaunchHardware {
            gpu_layers: gpu(leaf("gpu_layers"))?,
            flash_attention: flash(leaf("flash_attn"))?,
        },
        device,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[cfg(windows)]
    #[test]
    fn resume_and_device_topology_changes_request_a_backend_check() {
        use windows_sys::Win32::Foundation::WPARAM;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DBT_DEVNODES_CHANGED, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, WM_DEVICECHANGE,
            WM_NCDESTROY, WM_POWERBROADCAST,
        };
        assert!(platform::needs_recheck(
            WM_POWERBROADCAST,
            PBT_APMRESUMEAUTOMATIC as WPARAM
        ));
        assert!(platform::needs_recheck(
            WM_POWERBROADCAST,
            PBT_APMRESUMESUSPEND as WPARAM
        ));
        assert!(platform::needs_recheck(
            WM_DEVICECHANGE,
            DBT_DEVNODES_CHANGED as WPARAM
        ));
        assert!(!platform::needs_recheck(WM_POWERBROADCAST, 0));
        assert!(!platform::needs_recheck(
            WM_NCDESTROY,
            DBT_DEVNODES_CHANGED as WPARAM
        ));
    }

    #[test]
    fn imported_policy_is_resolved_without_changing_explicit_v2_requests() {
        assert_eq!(gpu(&json!({"v1_value":999,"effective":"auto"})), Ok(None));
        assert_eq!(gpu(&json!({"v1_value":99})), Ok(None));
        assert_eq!(gpu(&json!(999)), Ok(Some(999)));
        assert_eq!(gpu(&json!({"v1_value":12})), Ok(Some(12)));
        assert_eq!(
            flash(&json!({"v1_value":true,"requested":"auto"})),
            Ok(FlashAttention::Auto)
        );
        assert_eq!(flash(&json!(true)), Ok(FlashAttention::On));
        assert_eq!(flash(&json!(false)), Ok(FlashAttention::Off));
        assert_eq!(flash(&json!("auto")), Ok(FlashAttention::Auto));
        for invalid in [json!(-1), json!(1.5), json!(u64::MAX), json!("12")] {
            assert!(gpu(&invalid).is_err());
        }
        assert!(flash(&json!("maybe")).is_err());
    }

    #[test]
    fn a_separate_chat_model_inherits_per_leaf_and_shared_chat_keeps_correction_settings() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stet-hardware-{stamp}"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join(crate::settings_store::DOCUMENT),
            serde_json::to_vec(&json!({
                "schema":1,"models":{
                    "shared_hardware":{"gpu_layers":12,"flash_attn":true},
                    "chat":{"hardware_overrides":{"gpu_layers":{"v1_value":999,"effective":"auto"}}}
                }
            }))
            .unwrap(),
        )
        .unwrap();
        let settings = SettingsDocument::open(root);
        assert_eq!(
            requested(&settings, false).unwrap(),
            LaunchRequest {
                hardware: LaunchHardware {
                    gpu_layers: Some(12),
                    flash_attention: FlashAttention::On
                },
                device: BackendDevice::Auto
            }
        );
        assert_eq!(
            requested(&settings, true).unwrap(),
            LaunchRequest {
                hardware: LaunchHardware {
                    gpu_layers: None,
                    flash_attention: FlashAttention::On
                },
                device: BackendDevice::Auto
            }
        );
    }

    #[test]
    fn device_is_shared_and_unknown_stored_shapes_are_preserved_and_refused() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("stet-device-{stamp}"));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join(crate::settings_store::DOCUMENT);
        std::fs::write(
            &path,
            serde_json::to_vec(&json!({
                "schema":1,
                "backend":{
                    "device":"cuda",
                    "preference":{"requested":"metal","active_on_this_platform":false}
                },
                "models":{"shared_hardware":{"gpu_layers":12,"flash_attn":true}}
            }))
            .unwrap(),
        )
        .unwrap();
        let settings = SettingsDocument::open(&root);
        assert_eq!(
            requested(&settings, false).unwrap().device,
            BackendDevice::Cuda
        );
        assert_eq!(
            requested(&settings, true).unwrap().device,
            BackendDevice::Cuda
        );
        assert_eq!(
            settings.body()["backend"]["preference"]["requested"],
            "metal"
        );

        std::fs::write(
            &path,
            serde_json::to_vec(&json!({"schema":1,"backend":{"device":"vulkan"}})).unwrap(),
        )
        .unwrap();
        let settings = SettingsDocument::open(&root);
        assert!(requested(&settings, false).is_err());
        assert_eq!(
            settings.body()["backend"]["device"],
            "vulkan",
            "an unknown new leaf is preserved, not coerced"
        );
        let stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored["backend"]["device"], "vulkan");

        for shape in [
            json!({"future": "shape"}),
            json!(17),
            json!(false),
            Value::Null,
        ] {
            std::fs::write(
                &path,
                serde_json::to_vec(&json!({"schema":1,"backend":{"device":shape}})).unwrap(),
            )
            .unwrap();
            let settings = SettingsDocument::open(&root);
            assert!(requested(&settings, false).is_err(), "{shape}");
            assert_eq!(
                settings.body()["backend"]["device"],
                shape,
                "a present non-text shape is preserved, not replaced by Auto"
            );
            let stored: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!(stored["backend"]["device"], shape);
        }

        std::fs::write(&path, serde_json::to_vec(&json!({"schema":1})).unwrap()).unwrap();
        assert_eq!(
            SettingsDocument::open(&root).backend_device().unwrap(),
            "auto",
            "only an absent leaf receives the default"
        );
    }
}
