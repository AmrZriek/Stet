# Minimum window size measurement, 2026-10-26

## Question

The 2026-10-25 UI review recorded a native minimum of 604 × 471 while the
configured minimum is 620 × 480. It was not clear whether the window code, the
WebView viewport, or the emulated layout harness produced the smaller number.

## Method

The development binary was launched with an isolated verification profile:

```powershell
$env:STET_VERIFY = "1"
$env:STET_VERIFY_VIEW = "review"
$env:STET_DATA_ROOT = "<workspace>/.runtime/verify/min-size/profile"
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9333"
target\debug\stet-v2-desktop.exe --start-in-tray
```

The main window (`Stet V2`) was located with `EnumWindows`. Its user-resize
floor was read with `WM_GETMINMAXINFO`; its outer and client rectangles were
read with `GetWindowRect` and `GetClientRect`. The page reported its own viewport
over CDP (`innerWidth`, `innerHeight`, `documentElement.clientWidth`,
`clientHeight`, `devicePixelRatio`). The process was stopped after the readings;
the owner profile and shortcut registrations were not touched.

## Results

| Reading | Value |
| --- | --- |
| Configured window size | 760 × 560 |
| Outer rectangle at configured size | 760 × 560 |
| Client rectangle at configured size | 760 × 560 |
| `WM_GETMINMAXINFO` minimum track size | **620 × 480** |
| WebView viewport at configured size | 760 × 560, DPR 1 |
| WebView viewport at 620 × 480 | **620 × 480**, DPR 1 |
| Client rectangle at 620 × 480 | 620 × 480 |

`MoveWindow` to 200 × 150 does resize the window below the floor; Windows applies
the minimum track size to interactive resizing, not to a programmatic
`MoveWindow`/`SetWindowPos`. That is expected Win32 behavior and is not a Stet
window bug.

## Conclusion

The configured 620 × 480 minimum is the value Windows enforces for interactive
resizing, and the WebView viewport at that size is 620 × 480. The earlier
604 × 471 figure was the emulated layout-harness viewport, not the native
minimum. The emulated size is still useful as a deliberately narrower layout
check, but it must not be reported as the application's actual minimum.

The window code did not need a change.
