# Controlled maximize repro for P0-04 failure B. Launches the exact built
# fixture, moves it to the 150% secondary via SetWindowPos, maximizes via
# ShowWindow(SW_MAXIMIZE) (same route as the 2026-09-27 evidence; no
# synthetic mouse/keyboard input), records rectangle + DPI per stage in
# TRUE physical pixels (per-monitor-v2 aware), and captures a physical
# screenshot of DISPLAY1 for the visible-clipping check.
# Changes no OS setting. Run from the fixture dir:
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\maximize-repro.ps1
param(
    [string]$Exe = "target\debug\stet-p0-ui-hotkey.exe",
    [int]$SettleMs = 1500,
    [int]$PlaceX = 2660,
    [int]$PlaceY = 100,
    [ValidateSet("aware", "unaware")]
    [string]$Caller = "aware",
    [int]$MaximizeDelayMs = 1500,
    [string]$Out = "evidence\maximize-repro-2026-09-28.png",
    [string]$Log = "evidence\maximize-repro-2026-09-28.txt"
)
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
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
[StructLayout(LayoutKind.Sequential)]
public struct WindowPlacement {
    public uint length, flags; public int showCmd;
    public Pt ptMin, ptMax; public Rect rcNormal;
}
public static class WinQ {
    public delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int GetWindowTextW(IntPtr h, System.Text.StringBuilder s, int max);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int max);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    public static List<string> WindowsOf(uint pid) {
        List<string> found = new List<string>();
        EnumWindows(delegate (IntPtr h, IntPtr l) {
            uint wpid;
            GetWindowThreadProcessId(h, out wpid);
            if (wpid != pid) return true;
            System.Text.StringBuilder cls = new System.Text.StringBuilder(256);
            System.Text.StringBuilder txt = new System.Text.StringBuilder(512);
            GetClassNameW(h, cls, cls.Capacity);
            GetWindowTextW(h, txt, txt.Capacity);
            Rect r;
            GetWindowRect(h, out r);
            found.Add(String.Format("hwnd={0} class={1} title=\"{2}\" visible={3} rect=({4},{5},{6},{7})",
                h.ToInt64(), cls, txt, IsWindowVisible(h), r.L, r.T, r.R, r.B));
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static IntPtr FindByTitle(uint pid, string needle) {
        IntPtr match = IntPtr.Zero;
        EnumWindows(delegate (IntPtr h, IntPtr l) {
            uint wpid;
            GetWindowThreadProcessId(h, out wpid);
            if (wpid != pid) return true;
            System.Text.StringBuilder txt = new System.Text.StringBuilder(512);
            GetWindowTextW(h, txt, txt.Capacity);
            if (txt.ToString().IndexOf(needle, StringComparison.OrdinalIgnoreCase) >= 0) {
                match = h;
                return false;
            }
            return true;
        }, IntPtr.Zero);
        return match;
    }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetWindowPlacement(IntPtr h, ref WindowPlacement p);
    [DllImport("user32.dll")] public static extern IntPtr MonitorFromWindow(IntPtr h, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern bool GetMonitorInfoW(IntPtr h, ref MonInfoW m);
    [DllImport("user32.dll")]
    public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
    public static bool CaptureWindow(IntPtr hwnd, string path) {
        Rect r;
        GetWindowRect(hwnd, out r);
        int w = r.R - r.L, h = r.B - r.T;
        if (w <= 0 || h <= 0) return false;
        using (var bmp = new System.Drawing.Bitmap(w, h)) {
            using (var g = System.Drawing.Graphics.FromImage(bmp)) {
                IntPtr hdc = g.GetHdc();
                bool ok = PrintWindow(hwnd, hdc, 2); // PW_RENDERFULLCONTENT
                g.ReleaseHdc(hdc);
            }
            bmp.Save(path, System.Drawing.Imaging.ImageFormat.Png);
        }
        return true;
    }
    [DllImport("user32.dll")]
    public static extern IntPtr SetProcessDpiAwarenessContext(IntPtr ctx);
    [DllImport("shcore.dll")]
    public static extern int SetProcessDpiAwareness(int v);
    public static string Describe(IntPtr hwnd) {
        Rect r;
        GetWindowRect(hwnd, out r);
        IntPtr hm = MonitorFromWindow(hwnd, 2);
        MonInfoW mi = new MonInfoW();
        mi.cbSize = Marshal.SizeOf(typeof(MonInfoW));
        string dev = "?";
        if (GetMonitorInfoW(hm, ref mi)) {
            dev = String.Format("{0} monitor=({1},{2},{3},{4}) work=({5},{6},{7},{8})",
                mi.szDevice, mi.rcMonitor.L, mi.rcMonitor.T, mi.rcMonitor.R, mi.rcMonitor.B,
                mi.rcWork.L, mi.rcWork.T, mi.rcWork.R, mi.rcWork.B);
        }
        WindowPlacement wp = new WindowPlacement();
        wp.length = (uint)Marshal.SizeOf(typeof(WindowPlacement));
        GetWindowPlacement(hwnd, ref wp);
        return String.Format("rect=({0},{1},{2},{3}) w={4} h={5} dpi={6} showCmd={7} {8}",
            r.L, r.T, r.R, r.B, r.R - r.L, r.B - r.T, GetDpiForWindow(hwnd), wp.showCmd, dev);
    }
}
'@
try { $null = [WinQ]::SetProcessDpiAwarenessContext([IntPtr](-4)) } catch { $null = [WinQ]::SetProcessDpiAwareness(2) }

$root = Split-Path $PSScriptRoot -Parent
$exePath = Join-Path $root $Exe
$outPath = Join-Path $root $Out
$logPath = Join-Path $root $Log
$lines = New-Object System.Collections.Generic.List[string]
function Log($s) { Write-Host $s; $lines.Add($s) }

if (-not (Test-Path $exePath)) { Write-Error "missing exe $exePath"; exit 1 }
Log ("captured=" + (Get-Date -Format o) + " exe=" + $exePath)
$hash = (Get-FileHash $exePath -Algorithm SHA256).Hash.ToLower()
Log ("exe_sha256=" + $hash)

$proc = Start-Process $exePath -PassThru
Start-Sleep -Milliseconds $SettleMs
$hwnd = [WinQ]::FindByTitle([uint32]$proc.Id, "Stet")
foreach ($w in [WinQ]::WindowsOf([uint32]$proc.Id)) { Log ("window   : " + $w) }
if ($hwnd -eq [IntPtr]::Zero) { Log "fixture window (title containing 'Stet') not found"; $lines | Set-Content $logPath; exit 1 }
Log ("bound    : hwnd=" + $hwnd.ToInt64())
Log ("launch   : " + [WinQ]::Describe($hwnd))

# Fit onto DISPLAY1 with an ordinary non-maximized move (fixture-only window op).
[WinQ]::SetWindowPos($hwnd, [IntPtr]::Zero, $PlaceX, $PlaceY, 0, 0, 0x0001 -bor 0x0004 -bor 0x0010) | Out-Null # NOSIZE|NOZORDER|NOACTIVATE
Start-Sleep -Milliseconds $SettleMs
Log ("moved    : " + [WinQ]::Describe($hwnd))

# The same maximize route the 2026-09-27 evidence used, with selectable
# caller so the caller's DPI awareness context can be tested. The delay
# controls the gap after the cross-monitor move (0 = race the DPI change).
Start-Sleep -Milliseconds $MaximizeDelayMs
if ($Caller -eq "aware") {
    [WinQ]::ShowWindow($hwnd, 3) | Out-Null # SW_MAXIMIZE from this per-monitor-v2 process
} else {
    $child = Join-Path $PSScriptRoot "showwin-child.ps1"
    & powershell -NoProfile -ExecutionPolicy Bypass -File $child -Hwnd $hwnd.ToInt64() 2>&1 |
        ForEach-Object { Log ("child_out: " + $_) }
}
Start-Sleep -Milliseconds $SettleMs
Log ("maximized: caller=" + $Caller + " " + [WinQ]::Describe($hwnd))

# Bring the fixture to the top of the z-order for the capture. HWND_TOPMOST
# guarantees it is above the foreground terminal on DISPLAY1; the process is
# stopped immediately after the capture, so the topmost flag cannot persist.
$null = [WinQ]::SetForegroundWindow($hwnd)
[WinQ]::SetWindowPos($hwnd, [IntPtr]::new(-1), 0, 0, 0, 0, 0x0001 -bor 0x0002 -bor 0x0010) | Out-Null # HWND_TOPMOST, NOSIZE|NOMOVE|NOACTIVATE
Start-Sleep -Milliseconds 700

# Capture the window content directly (independent of occlusion).
$winPath = $outPath -replace '\.png$', '-window.png'
$null = [WinQ]::CaptureWindow($hwnd, $winPath)
Log ("window_capture=" + $winPath)

# Physical screenshot of DISPLAY1 (2560,0)-(5120,1440).
$bmp = New-Object System.Drawing.Bitmap 2560, 1440
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen(2560, 0, 0, 0, $bmp.Size)
$bmp.Save($outPath, [System.Drawing.Imaging.ImageFormat]::Png)
$g.Dispose(); $bmp.Dispose()
Log ("screenshot=" + $outPath)

Stop-Process -Id $proc.Id -Force
Log "fixture stopped"
$lines | Set-Content -Path $logPath -Encoding utf8
Write-Host "log=$logPath"
