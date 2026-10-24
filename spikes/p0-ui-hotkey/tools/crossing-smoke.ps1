# Programmatic cross-monitor crossing smoke for P0-04a tooling validation.
# Moves the fixture window across the 100%/150% boundary in small steps
# (SetWindowPos only, no synthetic input, no modal move loop) while sampling
# rectangle, monitor, DPI and UI-thread responsiveness (WM_NULL ping).
# This does NOT replace the physical drag measurement; it validates the
# sampler and records what a healthy API-driven crossing looks like.
# Run from the fixture dir:
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\crossing-smoke.ps1
param(
    [string]$Exe = "target\debug\stet-p0-ui-hotkey.exe",
    [string]$Out = "evidence\crossing-smoke-2026-09-28.csv",
    [int]$PingTimeoutMs = 200,
    [int]$StepMs = 150
)
Add-Type -AssemblyName System.Windows.Forms
Add-Type -ReferencedAssemblies System.Windows.Forms -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public struct Pt { public int X, Y; }
public struct Rect { public int L, T, R, B; }
[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
public struct MonInfoW {
    public int cbSize;
    public Rect rcMonitor;
    public Rect rcWork;
    public int dwFlags;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string szDevice;
}
public static class XQ {
    public delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int GetWindowTextW(IntPtr h, StringBuilder s, int max);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr MonitorFromWindow(IntPtr h, uint f);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern bool GetMonitorInfoW(IntPtr h, ref MonInfoW m);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr SendMessageTimeoutW(IntPtr h, uint msg, IntPtr wp, IntPtr lp, uint flags, uint timeout, out IntPtr res);
    [DllImport("user32.dll")]
    public static extern IntPtr SetProcessDpiAwarenessContext(IntPtr ctx);
    [DllImport("shcore.dll")]
    public static extern int SetProcessDpiAwareness(int v);
    public static void Aware() {
        try { SetProcessDpiAwarenessContext(new IntPtr(-4)); }
        catch { SetProcessDpiAwareness(2); }
    }
    public static IntPtr FindByTitle(uint pid, string needle) {
        IntPtr match = IntPtr.Zero;
        EnumWindows(delegate (IntPtr h, IntPtr l) {
            uint wpid;
            GetWindowThreadProcessId(h, out wpid);
            if (wpid != pid) return true;
            StringBuilder txt = new StringBuilder(512);
            GetWindowTextW(h, txt, txt.Capacity);
            if (txt.ToString().IndexOf(needle, StringComparison.OrdinalIgnoreCase) >= 0) {
                match = h; return false;
            }
            return true;
        }, IntPtr.Zero);
        return match;
    }
    public static string Sample(IntPtr hwnd) {
        Rect r;
        GetWindowRect(hwnd, out r);
        IntPtr hm = MonitorFromWindow(hwnd, 2);
        MonInfoW mi = new MonInfoW();
        mi.cbSize = Marshal.SizeOf(typeof(MonInfoW));
        string dev = "?";
        if (GetMonitorInfoW(hm, ref mi)) dev = mi.szDevice.Replace("\\\\.\\", "");
        IntPtr res;
        long t0 = Environment.TickCount;
        SendMessageTimeoutW(hwnd, 0, IntPtr.Zero, IntPtr.Zero, 2 /*ABORTIFHUNG*/, (uint)200, out res);
        long ping = Environment.TickCount - t0;
        return String.Format("{0},{1},{2},{3},{4},{5},{6},{7}",
            r.L, r.T, r.R, r.B, dev, GetDpiForWindow(hwnd), ping, Environment.TickCount);
    }
}
'@
[XQ]::Aware()

$root = Split-Path $PSScriptRoot -Parent
$exePath = Join-Path $root $Exe
$outPath = Join-Path $root $Out
$proc = Start-Process $exePath -PassThru
Start-Sleep -Seconds 2
$hwnd = [XQ]::FindByTitle([uint32]$proc.Id, "Stet")
if ($hwnd -eq [IntPtr]::Zero) { Write-Error "fixture window not found"; Stop-Process -Id $proc.Id -Force; exit 1 }

$sw = [Diagnostics.Stopwatch]::StartNew()
"seq,x,y,r,b,monitor,dpi,ping_ms,tick" | Set-Content -Path $outPath -Encoding utf8
$i = 0
function TakeSample([string]$tag) {
    $line = [XQ]::Sample($hwnd)
    Add-Content -Path $outPath -Value ($tag + "," + $line) -Encoding utf8
    $script:i++
}
function MoveTo([int]$x, [int]$y) {
    $null = [XQ]::SetWindowPos($hwnd, [IntPtr]::Zero, $x, $y, 0, 0, 0x0001 -bor 0x0004 -bor 0x0010) # NOSIZE|NOZORDER|NOACTIVATE
}

# Baseline on DISPLAY6 (100%).
MoveTo 1200 100
Start-Sleep -Milliseconds 500
for ($k = 0; $k -lt 6; $k++) { TakeSample "base6"; Start-Sleep -Milliseconds 50 }

# Cross to DISPLAY1 (150%) in steps of 100 px.
$x = 1200
for ($k = 0; $k -lt 20; $k++) {
    $x += 100
    MoveTo $x 100
    TakeSample ("step" + $k)
    Start-Sleep -Milliseconds $StepMs
}
Start-Sleep -Milliseconds 500
for ($k = 0; $k -lt 6; $k++) { TakeSample "settle1"; Start-Sleep -Milliseconds 50 }

# Cross back to DISPLAY6.
$x = 3200
for ($k = 0; $k -lt 20; $k++) {
    $x -= 100
    MoveTo $x 100
    TakeSample ("back" + $k)
    Start-Sleep -Milliseconds $StepMs
}
Start-Sleep -Milliseconds 500
for ($k = 0; $k -lt 6; $k++) { TakeSample "settle6"; Start-Sleep -Milliseconds 50 }

Stop-Process -Id $proc.Id -Force
Write-Host ("samples=" + $i + " elapsed_ms=" + $sw.ElapsedMilliseconds + " out=" + $outPath)
