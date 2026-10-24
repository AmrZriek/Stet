# window.ps1 - shared Win32 helpers for the Stet V2 verification harness.
#
# Dot-source this from launch.ps1 / screenshot.ps1 / capture-views.ps1:
#   . "$PSScriptRoot\window.ps1"
#
# It only observes the window of a process this harness started and captures
# its pixels with PrintWindow(PW_RENDERFULLCONTENT). It never injects input,
# never activates another application's window and never writes outside the
# paths it is asked to write.

Add-Type -AssemblyName System.Drawing

if (-not ('VCap' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class VCap {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    public delegate bool EnumProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr hWnd, StringBuilder text, int max);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr hWnd, StringBuilder sb, int max);
    public static List<IntPtr> TopLevelForProcess(uint pid) {
        var list = new List<IntPtr>();
        EnumWindows(delegate(IntPtr h, IntPtr l) {
            uint owner; GetWindowThreadProcessId(h, out owner);
            if (owner == pid) { list.Add(h); }
            return true;
        }, IntPtr.Zero);
        return list;
    }
}
'@
}

# Print the whole window including content that is not in front of it.
# PW_RENDERFULLCONTENT (0x2) is what makes WebView2/Chromium content render
# into the bitmap at all; a plain PrintWindow call returns an empty frame.
$script:PrintWindowRenderFullContent = 0x2

try { [void][VCap]::SetProcessDPIAware() } catch { }

function Get-WorkspaceRoot {
    <#  The workspace root is two levels above tools/verify. #>
    return (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
}

function Resolve-VerifyPath {
    param([Parameter(Mandatory)][string]$Path)
    if ([System.IO.Path]::IsPathRooted($Path)) { return $Path }
    return (Join-Path (Get-WorkspaceRoot) $Path)
}

function Assert-InteractiveDesktop {
    <#  Screenshot capture needs the same interactive desktop as the app. #>
    if (-not [Environment]::UserInteractive) {
        throw 'No interactive desktop: this harness must run in the signed-in user session, not a service session.'
    }
}

function Find-AppMainWindow {
    <#  Return the process's real application window by enumerating its own
        top-level windows. Process.MainWindowHandle is a race: tao creates a
        visible 16x16 "Tao Thread Event Target" helper before the real window,
        and MainWindowHandle can return that helper (a 16x16 "capture" would be
        recorded as evidence). Prefer a visible 'Tauri Window' with a title and a
        non-trivial size; fall back to another titled visible window, then to
        MainWindowHandle. #>
    param(
        [Parameter(Mandatory)][System.Diagnostics.Process]$Process,
        [int]$TimeoutSec = 60
    )
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    $fallback = [IntPtr]::Zero
    do {
        Start-Sleep -Milliseconds 250
        $Process.Refresh()
        if ($Process.HasExited) {
            throw "The application exited before showing a window (exit code $($Process.ExitCode))."
        }
        foreach ($handle in [VCap]::TopLevelForProcess([uint32]$Process.Id)) {
            if (-not [VCap]::IsWindowVisible($handle)) { continue }
            $titleBuffer = New-Object System.Text.StringBuilder 512
            [void][VCap]::GetWindowTextW($handle, $titleBuffer, 512)
            $title = $titleBuffer.ToString()
            $classBuffer = New-Object System.Text.StringBuilder 256
            [void][VCap]::GetClassNameW($handle, $classBuffer, 256)
            $class = $classBuffer.ToString()
            $rect = New-Object VCap+RECT
            if (-not [VCap]::GetWindowRect($handle, [ref]$rect)) { continue }
            $width = $rect.Right - $rect.Left
            $height = $rect.Bottom - $rect.Top
            if (-not [string]::IsNullOrWhiteSpace($title) -and $width -gt 100 -and $height -gt 100) {
                if ($class -eq 'Tauri Window') { return $handle }
                if ($fallback -eq [IntPtr]::Zero) { $fallback = $handle }
            }
        }
    } while ((Get-Date) -lt $deadline)
    if ($fallback -ne [IntPtr]::Zero) { return $fallback }
    $Process.Refresh()
    if ($Process.MainWindowHandle -ne [IntPtr]::Zero) { return $Process.MainWindowHandle }
    throw "No main window after $TimeoutSec s. The app is running but did not show a window; capture is refused rather than faked."
}

function Wait-MainWindow {
    <#  Poll a process we started until it owns a visible main window. #>
    param(
        [Parameter(Mandatory)][System.Diagnostics.Process]$Process,
        [int]$TimeoutSec = 60
    )
    return (Find-AppMainWindow -Process $Process -TimeoutSec $TimeoutSec)
}

function Get-WindowInfo {
    param([Parameter(Mandatory)][IntPtr]$Handle)
    $sb = New-Object System.Text.StringBuilder 512
    [void][VCap]::GetWindowTextW($Handle, $sb, 512)
    $rect = New-Object VCap+RECT
    if (-not [VCap]::GetWindowRect($Handle, [ref]$rect)) {
        throw 'GetWindowRect failed for the application window.'
    }
    $width = $rect.Right - $rect.Left
    $height = $rect.Bottom - $rect.Top
    if ($width -le 0 -or $height -le 0) {
        throw "The application window has an empty rectangle: $width x $height."
    }
    [pscustomobject]@{
        title  = $sb.ToString()
        left   = $rect.Left
        top    = $rect.Top
        right  = $rect.Right
        bottom = $rect.Bottom
        width  = $width
        height = $height
        visible = [VCap]::IsWindowVisible($Handle)
    }
}

function Save-WindowPng {
    <#  Capture one window to a PNG and report what was written. #>
    param(
        [Parameter(Mandatory)][IntPtr]$Handle,
        [Parameter(Mandatory)][string]$Path
    )
    $info = Get-WindowInfo -Handle $Handle
    $parent = Split-Path -Parent $Path
    if (-not [string]::IsNullOrEmpty($parent)) {
        New-Item -ItemType Directory -Force -Path $parent | Out-Null
    }
    $bitmap = New-Object System.Drawing.Bitmap($info.width, $info.height)
    $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
    $hdc = $graphics.GetHdc()
    try {
        $ok = [VCap]::PrintWindow($Handle, $hdc, $script:PrintWindowRenderFullContent)
    } finally {
        $graphics.ReleaseHdc($hdc)
        $graphics.Dispose()
    }
    try {
        if (-not $ok) {
            throw 'PrintWindow returned false; the window bitmap was not captured. No screenshot is recorded.'
        }
        $bitmap.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
    } finally {
        $bitmap.Dispose()
    }
    $bytes = (Get-Item -LiteralPath $Path).Length
    if ($bytes -le 0) {
        throw "The screenshot file is empty: $Path"
    }
    $sha = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    [pscustomobject]@{
        path        = $Path
        bytes       = $bytes
        sha256      = $sha
        width       = $info.width
        height      = $info.height
        title       = $info.title
        captured_at = (Get-Date).ToString('o')
    }
}

function Stop-AppByPid {
    <#  Stop a pid this harness launched, after verifying it is the Stet app.
        A recycled pid must never be killed by mistake. #>
    param([Parameter(Mandatory)][int]$ProcessId)
    $process = Get-Process -Id $ProcessId -ErrorAction Stop
    if ($process.ProcessName -ne 'stet-v2-desktop') {
        throw "Refusing to stop process ${ProcessId}: it is '$($process.ProcessName)', not the Stet desktop app."
    }
    return (Stop-LaunchedApp -Process $process)
}

function Stop-LaunchedApp {
    <#  Stop only the exact process this harness launched, and confirm it. #>
    param([Parameter(Mandatory)][System.Diagnostics.Process]$Process)
    $Process.Refresh()
    if (-not $Process.HasExited) {
        $Process.Kill()
        if (-not $Process.WaitForExit(10000)) {
            throw "Process $($Process.Id) did not exit within 10 s of Kill()."
        }
        $Process.Refresh()
    }
    return $Process.HasExited
}