# Calls ShowWindow(SW_MAXIMIZE) on an existing fixture window from a
# separate process, to test whether the caller's DPI awareness context
# changes the maximized geometry (P0-04 failure B diagnosis). No input
# injection; window-only API call. Prints child awareness + rect as seen
# from the child process.
param([long]$Hwnd)
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public struct Rect { public int L, T, R, B; }
public static class W {
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetThreadDpiAwarenessContext();
    [DllImport("user32.dll")] public static extern int GetAwarenessFromDpiAwarenessContext(IntPtr ctx);
}
'@
$h = [IntPtr]$Hwnd
$aware = [W]::GetAwarenessFromDpiAwarenessContext([W]::GetThreadDpiAwarenessContext())
"child awareness={0} (0=unaware,1=system,2=permonitor) dpi={1}" -f $aware, [W]::GetDpiForWindow($h)
[W]::ShowWindow($h, 3) | Out-Null
Start-Sleep -Milliseconds 800
$r = New-Object Rect
[W]::GetWindowRect($h, [ref]$r) | Out-Null
"child sees rect=({0},{1},{2},{3}) w={4} h={5} dpi={6}" -f $r.L, $r.T, $r.R, $r.B, ($r.R - $r.L), ($r.B - $r.T), [W]::GetDpiForWindow($h)
