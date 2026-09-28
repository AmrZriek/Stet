# Read-only monitor layout / work area / per-monitor DPI capture.
# Machine-reported facts for the P0 physical worksheet ("Before the session")
# and for P0-04 mixed-DPI diagnosis. Changes no setting. Run:
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\monitor-layout.ps1
Add-Type -AssemblyName System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public struct Pt { public int X; public int Y; }
[StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
public struct DevModeW {
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string dmDeviceName;
    public short dmSpecVersion, dmDriverVersion, dmSize, dmDriverExtra;
    public int dmFields;
    public int dmPositionX, dmPositionY, dmDisplayOrientation, dmDisplayFixedOutput;
    public short dmColor, dmDuplex, dmYResolution, dmTTOption, dmCollate;
    [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string dmFormName;
    public short dmLogPixels;
    public int dmBitsPerPel, dmPelsWidth, dmPelsHeight, dmDisplayFlags, dmDisplayFrequency;
    public int dmICMMethod, dmICMIntent, dmMediaType, dmDitherType;
    public int dmReserved1, dmReserved2, dmPanningWidth, dmPanningHeight;
}
public static class DpiQ {
    // PROCESS_PER_MONITOR_DPI_AWARE: without this the DPI readout is virtualized.
    [DllImport("shcore.dll")]
    public static extern int SetProcessDpiAwareness(int value);
    [DllImport("shcore.dll")]
    public static extern int GetDpiForMonitor(IntPtr h, int type, out uint x, out uint y);
    [DllImport("user32.dll")]
    public static extern IntPtr MonitorFromPoint(Pt p, uint flags);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern bool EnumDisplaySettingsW(string device, int mode, ref DevModeW dm);
}
'@
$null = [DpiQ]::SetProcessDpiAwareness(2) # failure = already set; readout stays correct

"OS=" + [System.Environment]::OSVersion.VersionString
"captured=" + (Get-Date -Format o)
"dpi-awareness=per-monitor"
foreach ($screen in [System.Windows.Forms.Screen]::AllScreens) {
    $b = $screen.Bounds
    $wa = $screen.WorkingArea
    $pt = New-Object Pt
    $pt.X = [int]($b.X + $b.Width / 2)
    $pt.Y = [int]($b.Y + $b.Height / 2)
    $h = [DpiQ]::MonitorFromPoint($pt, 2) # MONITOR_DEFAULTTONEAREST
    $dx = [uint32]0
    $dy = [uint32]0
    $hr = [DpiQ]::GetDpiForMonitor($h, 0, [ref]$dx, [ref]$dy) # MDT_EFFECTIVE_DPI
    $dm = New-Object DevModeW
    $dm.dmSize = [Runtime.InteropServices.Marshal]::SizeOf($dm)
    $native = "unknown"
    if ([DpiQ]::EnumDisplaySettingsW($screen.DeviceName, -1, [ref]$dm)) {
        $native = "{0}x{1}" -f $dm.dmPelsWidth, $dm.dmPelsHeight
    }
    "{0} native={1} bounds=({2},{3} {4}x{5}) workarea=({6},{7} {8}x{9}) primary={10} dpi={11} scale={12}% hresult={13}" -f `
        $screen.DeviceName, $native, $b.X, $b.Y, $b.Width, $b.Height, `
        $wa.X, $wa.Y, $wa.Width, $wa.Height, $screen.Primary, `
        $dx, [int](100 * $dx / 96), $hr
}
