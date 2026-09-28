# Read-only window timeline sampler for P0-04 mixed-DPI diagnosis.
# Records timestamp, cursor position, fixture window rectangle, nearest
# monitor identity, monitor DPI and window DPI while a physical operator
# drags the window between monitors or uses title-bar Maximize/restore.
# Changes no setting, installs no hook, does not touch the sampled process.
# Run (before starting the drag):
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\drag-timeline.ps1 -Seconds 30 -Out evidence\drag-timeline.csv
# Then drag the fixture window between the two monitors both directions,
# or double-click its title bar to Maximize and restore. Ctrl+C stops early.
param(
    [int]$Seconds = 30,
    [int]$IntervalMs = 50,
    [string]$ProcessName = "stet-p0-ui-hotkey",
    [string]$Out = "drag-timeline.csv"
)
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public struct Pt { public int X; public int Y; }
public struct Rect { public int L, T, R, B; }
[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
public struct MonInfoW {
    public int cbSize;
    public Rect rcMonitor;
    public Rect rcWork;
    public int dwFlags;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string szDevice;
}
public static class WinQ {
    [DllImport("shcore.dll")]
    public static extern int SetProcessDpiAwareness(int value);
    [DllImport("user32.dll")]
    public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")]
    public static extern bool GetCursorPos(out Pt p);
    [DllImport("user32.dll")]
    public static extern IntPtr MonitorFromWindow(IntPtr h, uint flags);
    [DllImport("user32.dll")]
    public static extern IntPtr MonitorFromPoint(Pt p, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern bool GetMonitorInfoW(IntPtr h, ref MonInfoW m);
    [DllImport("shcore.dll")]
    public static extern int GetDpiForMonitor(IntPtr h, int type, out uint x, out uint y);
    [DllImport("user32.dll")]
    public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr SendMessageTimeoutW(IntPtr h, uint msg, IntPtr wp, IntPtr lp, uint flags, uint timeout, out IntPtr res);
    [DllImport("user32.dll")]
    public static extern short GetAsyncKeyState(int vKey);
}
'@
$null = [WinQ]::SetProcessDpiAwareness(2)

$proc = Get-Process $ProcessName -ErrorAction SilentlyContinue
if (-not $proc) {
    Write-Error "Process '$ProcessName' not running. Launch target\debug\stet-p0-ui-hotkey.exe first."
    exit 1
}
$hwnd = $proc.MainWindowHandle
if ($hwnd -eq [IntPtr]::Zero) {
    Write-Error "Process '$ProcessName' has no main window yet."
    exit 1
}
$outPath = Join-Path (Split-Path $PSScriptRoot -Parent) $Out
$dir = Split-Path $outPath -Parent
if ($dir -and -not (Test-Path $dir)) { New-Item -ItemType Directory -Path $dir | Out-Null }

$sw = [Diagnostics.Stopwatch]::StartNew()
$deadline = [TimeSpan]::FromSeconds($Seconds)
Write-Host "Sampling $ProcessName (hwnd=$hwnd) every ${IntervalMs}ms for ${Seconds}s -> $outPath"
$writer = New-Object System.IO.StreamWriter($outPath, $false, [System.Text.Encoding]::UTF8)
function Write-Line([string]$s) { $writer.WriteLine($s) }
Write-Line "utc,elapsed_ms,cursor_x,cursor_y,win_l,win_t,win_r,win_b,win_w,win_h,monitor,mon_dpi,mon_scale_pct,win_dpi,ping_ms,lmb_down"
try {
while ($sw.Elapsed -lt $deadline) {
    $proc.Refresh()
    if ($proc.HasExited) { Write-Host "Process exited; stopping."; break }
    $r = New-Object Rect
    $c = New-Object Pt
    $null = [WinQ]::GetWindowRect($hwnd, [ref]$r)
    $null = [WinQ]::GetCursorPos([ref]$c)
    $res = [IntPtr]::Zero
    $t0 = [Environment]::TickCount
    $null = [WinQ]::SendMessageTimeoutW($hwnd, 0, [IntPtr]::Zero, [IntPtr]::Zero, 2, 200, [ref]$res)
    $ping = [Environment]::TickCount - $t0
    $lmb = if (([WinQ]::GetAsyncKeyState(0x01) -band 0x8000) -ne 0) { 1 } else { 0 }
    $hm = [WinQ]::MonitorFromWindow($hwnd, 2) # MONITOR_DEFAULTTONEAREST
    $mi = New-Object MonInfoW
    $mi.cbSize = [Runtime.InteropServices.Marshal]::SizeOf($mi)
    $mon = "?"
    if ([WinQ]::GetMonitorInfoW($hm, [ref]$mi)) { $mon = $mi.szDevice }
    $dx = [uint32]0
    $dy = [uint32]0
    $null = [WinQ]::GetDpiForMonitor($hm, 0, [ref]$dx, [ref]$dy)
    $wdpi = [WinQ]::GetDpiForWindow($hwnd)
    Write-Line ("{0},{1},{2},{3},{4},{5},{6},{7},{8},{9},{10},{11},{12},{13},{14},{15}" -f `
        (Get-Date -Format o), [int]$sw.ElapsedMilliseconds, $c.X, $c.Y, `
        $r.L, $r.T, $r.R, $r.B, ($r.R - $r.L), ($r.B - $r.T), `
        $mon, $dx, [int](100 * $dx / 96), $wdpi, $ping, $lmb)
    Start-Sleep -Milliseconds $IntervalMs
}
} finally {
    $writer.Dispose()
}
Write-Host "Done. Samples in $outPath"
