# Read-only window survey: foreground window + every visible top-level
# window with rectangle, monitor device, DPI and title. Used to establish
# what occupies which physical display during P0-04 capture diagnostics.
# Awareness is per-monitor-v2, so coordinates are true physical pixels.
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public struct Rect { public int L, T, R, B; }
[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
public struct MI {
    public int cbSize;
    public Rect rcMonitor;
    public Rect rcWork;
    public int dwFlags;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string szDevice;
}
public static class EQ {
    public delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr l);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int GetWindowTextW(IntPtr h, StringBuilder s, int m);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern int GetClassNameW(IntPtr h, StringBuilder s, int m);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern IntPtr MonitorFromWindow(IntPtr h, uint f);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern bool GetMonitorInfoW(IntPtr h, ref MI m);
    [DllImport("user32.dll")] public static extern IntPtr SetProcessDpiAwarenessContext(IntPtr ctx);
    [DllImport("shcore.dll")] public static extern int SetProcessDpiAwareness(int v);
    public static void Aware() {
        try { SetProcessDpiAwarenessContext(new IntPtr(-4)); }
        catch { SetProcessDpiAwareness(2); }
    }
    public static List<string> Go() {
        List<string> o = new List<string>();
        IntPtr fg = GetForegroundWindow();
        o.Add("foreground=" + fg.ToInt64());
        EnumWindows(delegate (IntPtr h, IntPtr l) {
            if (!IsWindowVisible(h)) return true;
            StringBuilder t = new StringBuilder(256);
            StringBuilder c = new StringBuilder(256);
            GetWindowTextW(h, t, 256);
            GetClassNameW(h, c, 256);
            if (t.Length == 0 && c.ToString().IndexOf("IME", StringComparison.Ordinal) >= 0) return true;
            Rect r;
            GetWindowRect(h, out r);
            IntPtr m = MonitorFromWindow(h, 2);
            MI mi = new MI();
            mi.cbSize = Marshal.SizeOf(typeof(MI));
            GetMonitorInfoW(m, ref mi);
            o.Add(String.Format(
                "hwnd={0} class={1} title=\"{2}\" rect=({3},{4},{5},{6}) w={7} h={8} dpi={9} mon={10} fg={11}",
                h.ToInt64(), c, t, r.L, r.T, r.R, r.B, r.R - r.L, r.B - r.T,
                GetDpiForWindow(h), mi.szDevice, h == fg));
            return true;
        }, IntPtr.Zero);
        return o;
    }
}
'@
[EQ]::Aware()
foreach ($line in [EQ]::Go()) { Write-Host $line }
