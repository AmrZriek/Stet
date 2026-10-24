# WM_GETMINMAXINFO probe for P0-04 failure B (title-bar Maximize clipping).
# Standalone throwaway Win32 probe window via a WinForms Form subclass:
# no fixture edit, no hook, no OS setting change, no synthetic input to any
# existing process. Per-monitor-v2 aware so all coordinates are true
# physical pixels.
#
# Variant 1 mimics winit 0.30.13 (event_loop.rs:2190-2213): handle
# WM_GETMINMAXINFO by logging the pre-initialised values and swallow it
# WITHOUT reaching DefWindowProc. Variant 2 logs the same values then lets
# DefWindowProc see it (normal Windows behaviour).
#
# Both variants are placed on the 150% secondary monitor and maximized via
# ShowWindow(SW_MAXIMIZE) -- the same route the 2026-09-27 evidence used to
# reproduce the overflow. Result rectangle + DPI are recorded after settle.
# Run:
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\minmax-probe.ps1
param(
    [int]$Variant = 0,          # 0 = run both 1 and 2
    [int]$PlaceX = 2660,        # physical px on DISPLAY1 (2560,0 2560x1440)
    [int]$PlaceY = 100,
    [int]$Width = 800,
    [int]$Height = 600
)
Add-Type -AssemblyName System.Windows.Forms
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Drawing -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Windows.Forms;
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
public class MinMaxForm : Form {
    public int Variant;
    public List<string> Log = new List<string>();
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool GetWindowPlacement(IntPtr h, ref WindowPlacement p);
    [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr h, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern bool GetMonitorInfoW(IntPtr h, ref MonInfoW m);
    [DllImport("user32.dll")]
    static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);

    protected override void WndProc(ref Message m) {
        if (m.Msg == 0x0024) { // WM_GETMINMAXINFO
            IntPtr p = m.LParam;
            Pt maxSize = (Pt)Marshal.PtrToStructure(p, typeof(Pt));
            Pt maxPos  = (Pt)Marshal.PtrToStructure(new IntPtr(p.ToInt64() + 8), typeof(Pt));
            Pt minTrk  = (Pt)Marshal.PtrToStructure(new IntPtr(p.ToInt64() + 16), typeof(Pt));
            Pt maxTrk  = (Pt)Marshal.PtrToStructure(new IntPtr(p.ToInt64() + 24), typeof(Pt));
            Log.Add(String.Format(
                "WM_GETMINMAXINFO pre-init ptMaxSize=({0},{1}) ptMaxPosition=({2},{3}) ptMinTrack=({4},{5}) ptMaxTrack=({6},{7}) variant={8}",
                maxSize.X, maxSize.Y, maxPos.X, maxPos.Y, minTrk.X, minTrk.Y, maxTrk.X, maxTrk.Y, Variant));
            if (Variant == 1) {
                Log.Add("variant=1 -> swallowed, DefWindowProc NOT reached (winit behaviour)");
                return;
            }
            Log.Add("variant=2 -> passed to DefWindowProc");
        }
        else if (m.Msg == 0x02E0) { // WM_DPICHANGED
            Rect suggested = (Rect)Marshal.PtrToStructure(m.LParam, typeof(Rect));
            Log.Add(String.Format("WM_DPICHANGED dpi={0} suggested_rect=({1},{2},{3},{4})",
                (int)m.WParam & 0xFFFF, suggested.L, suggested.T, suggested.R, suggested.B));
            // winit re-applies its own rect instead (event_loop.rs:2392-2418);
            // the probe adopts the suggested one like DefWindowProc would.
            SetWindowPos(Handle, IntPtr.Zero, suggested.L, suggested.T,
                suggested.R - suggested.L, suggested.B - suggested.T,
                0x0004 | 0x0010); // NOZORDER | NOACTIVATE
        }
        base.WndProc(ref m);
    }

    public string Describe() {
        Rect r;
        GetWindowRect(Handle, out r);
        IntPtr hm = MonitorFromWindow(Handle, 2);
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
        GetWindowPlacement(Handle, ref wp);
        return String.Format("rect=({0},{1},{2},{3}) w={4} h={5} dpi={6} showCmd={7} {8}",
            r.L, r.T, r.R, r.B, r.R - r.L, r.B - r.T, GetDpiForWindow(Handle), wp.showCmd, dev);
    }
}
public static class ProbeHost {
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int cmd);
    [DllImport("shcore.dll")]
    public static extern int SetProcessDpiAwareness(int v);
    [DllImport("user32.dll")]
    public static extern IntPtr SetProcessDpiAwarenessContext(IntPtr ctx);

    public static List<string> Run(int variant, int x, int y, int w, int h) {
        try { SetProcessDpiAwarenessContext(new IntPtr(-4)); } // PER_MONITOR_AWARE_V2
        catch { SetProcessDpiAwareness(2); }
        MinMaxForm f = new MinMaxForm();
        f.Variant = variant;
        f.Text = "minmax-probe-v" + variant;
        f.StartPosition = FormStartPosition.Manual;
        f.FormBorderStyle = FormBorderStyle.Sizable;
        f.Location = new System.Drawing.Point(x, y);
        f.Size = new System.Drawing.Size(w, h);
        f.Show();
        Application.DoEvents();
        f.Log.Add("created at " + f.Describe());
        ShowWindow(f.Handle, 3); // SW_MAXIMIZE
        Application.DoEvents();
        f.Log.Add("after SW_MAXIMIZE: " + f.Describe());
        f.Close();
        Application.DoEvents();
        return f.Log;
    }
}
'@

foreach ($v in $(if ($Variant -ne 0) { @($Variant) } else { @(1, 2) })) {
    Write-Host "=== variant $v ==="
    foreach ($line in [ProbeHost]::Run($v, $PlaceX, $PlaceY, $Width, $Height)) {
        Write-Host $line
    }
}
