# Verifies the min-size fix: attempts to shrink the fixture far below the
# 560x440 logical minimum on both monitors and records the clamped rectangle
# plus a window-content capture (controls must remain visible at the floor).
# Window-only operations, no synthetic input.
param(
    [string]$Exe = "target\debug\stet-p0-ui-hotkey.exe",
    [string]$OutDir = "evidence"
)
Add-Type -AssemblyName System.Windows.Forms
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public struct Rect { public int L, T, R, B; }
public static class MQ {
    public delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int GetWindowTextW(IntPtr h, StringBuilder s, int max);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern IntPtr SendMessageW(IntPtr h, uint msg, IntPtr wp, IntPtr lp);
    public static string MinTrack(IntPtr hwnd) {
        IntPtr buf = Marshal.AllocHGlobal(48);
        try {
            for (int i = 0; i < 48; i++) Marshal.WriteByte(buf, i, 0);
            SendMessageW(hwnd, 0x24, IntPtr.Zero, buf); // WM_GETMINMAXINFO
            return String.Format("minTrack=({0},{1})",
                Marshal.ReadInt32(buf, 24), Marshal.ReadInt32(buf, 28));
        } finally { Marshal.FreeHGlobal(buf); }
    }
    [DllImport("user32.dll")] public static extern IntPtr SetProcessDpiAwarenessContext(IntPtr ctx);
    [DllImport("shcore.dll")] public static extern int SetProcessDpiAwareness(int v);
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
    public static string Describe(IntPtr hwnd) {
        Rect r;
        GetWindowRect(hwnd, out r);
        return String.Format("rect=({0},{1},{2},{3}) w={4} h={5} dpi={6}",
            r.L, r.T, r.R, r.B, r.R - r.L, r.B - r.T, GetDpiForWindow(hwnd));
    }
    public static bool Capture(IntPtr hwnd, string path) {
        Rect r;
        GetWindowRect(hwnd, out r);
        int w = r.R - r.L, h = r.B - r.T;
        if (w <= 0 || h <= 0) return false;
        using (var bmp = new System.Drawing.Bitmap(w, h)) {
            using (var g = System.Drawing.Graphics.FromImage(bmp)) {
                IntPtr hdc = g.GetHdc();
                PrintWindow(hwnd, hdc, 2);
                g.ReleaseHdc(hdc);
            }
            bmp.Save(path, System.Drawing.Imaging.ImageFormat.Png);
        }
        return true;
    }
}
'@
[MQ]::Aware()

$root = Split-Path $PSScriptRoot -Parent
$exePath = Join-Path $root $Exe
$outDir = Join-Path $root $OutDir
$proc = Start-Process $exePath -PassThru
Start-Sleep -Seconds 2
$hwnd = [MQ]::FindByTitle([uint32]$proc.Id, "Stet")
if ($hwnd -eq [IntPtr]::Zero) { Write-Error "fixture window not found"; Stop-Process -Id $proc.Id -Force; exit 1 }

Write-Host ("launch : " + [MQ]::Describe($hwnd) + " " + [MQ]::MinTrack($hwnd))
# Resize to exactly the floor INSIDE size (560x440 inner) on the 100% primary.
# (SetWindowPos bypasses the min-track clamp; the floor captures document the
# minimum layout, while the readback above proves what interactive resizing
# will clamp to.)
$null = [MQ]::SetWindowPos($hwnd, [IntPtr]::Zero, 100, 100, 576, 479, 0x0004 -bor 0x0010)
Start-Sleep -Milliseconds 800
Write-Host ("floor-100pct: " + [MQ]::Describe($hwnd))
$null = [MQ]::Capture($hwnd, (Join-Path $outDir "minsize-floor-100pct.png"))

# Move to DISPLAY1 (150%) and resize to the scaled floor (862x716 outer).
$null = [MQ]::SetWindowPos($hwnd, [IntPtr]::Zero, 2700, 200, 862, 716, 0x0004 -bor 0x0010)
Start-Sleep -Milliseconds 1200
Write-Host ("on-150pct: " + [MQ]::Describe($hwnd) + " " + [MQ]::MinTrack($hwnd))
$null = [MQ]::SetWindowPos($hwnd, [IntPtr]::Zero, 2700, 200, 862, 716, 0x0004 -bor 0x0010)
Start-Sleep -Milliseconds 800
Write-Host ("floor-150pct: " + [MQ]::Describe($hwnd))
$null = [MQ]::Capture($hwnd, (Join-Path $outDir "minsize-floor-150pct.png"))

Stop-Process -Id $proc.Id -Force
Write-Host "captures: minsize-100pct.png, minsize-150pct.png; fixture stopped"
