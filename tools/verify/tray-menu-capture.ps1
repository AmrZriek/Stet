# tray-menu-capture.ps1 - capture Stet's NATIVE tray menu honestly (Windows PowerShell 5.1).
#
#   powershell.exe -NoProfile -File tools/verify/tray-menu-capture.ps1 -ProcessId <pid> -OutDir <abs dir>
#
# Called by tray-capture.ps1 (which owns the app launch, the JSON/MD note and the
# clean quit). This script only does the in-desktop interaction and capture:
#
#   1. Locate the Stet notification icon:
#        a. directly in a taskbar notification area (UIA button in Shell_TrayWnd /
#           Shell_SecondaryTrayWnd whose accessible name is "Stet V2"), else
#        b. inside the Windows 11 overflow flyout: click the taskbar's
#           "Show Hidden Icons" button, then read the flyout's UIA tree.
#      Both routes are recorded in the result; the script never assumes one.
#   2. Right-click the icon with one synthesized mouse right-click at the icon
#      rectangle the UI Automation tree reported (cursor position saved and
#      restored; no keystrokes are injected). If the click fails to open the menu,
#      it falls back to posting the shell's own tray callback message
#      (WM_USER_TRAYICON / WM_RBUTTONUP) to the app's hidden tray window, which is
#      the same message the shell sends; that fallback is recorded as such.
#   3. Wait for the app-owned native popup menu (class #32768, same pid), read its
#      items through MSAA (IAccessible), and screen-capture the menu rectangle.
#   4. Optionally hover each submenu row and capture the parent+submenu union.
#   5. Close every menu with a posted VK_ESCAPE to the menu window (not a global
#      keystroke), close the overflow flyout if this script opened it, and always
#      restore the cursor.
#
# Output: JSON on stdout AND, when -ResultFile is given, the same JSON written
# there. Exit codes: 0 captured; 2 no tray icon; 3 menu did not open; 4 capture
# failed/blank; 5 menus could not be closed. No image is ever recorded unless the
# menu window was really open and the captured bitmap has content.

param(
    [Parameter(Mandatory)][int]$ProcessId,
    [Parameter(Mandatory)][string]$OutDir,
    [switch]$SkipSubmenus,
    [int]$MaxSubmenus = 8,
    [string]$ResultFile,
    [int]$MenuTimeoutSec = 8,
    [int]$PollMs = 200
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName Accessibility
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class TrayCap {
    public delegate bool EnumProc(IntPtr hWnd, IntPtr lParam);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] public struct MOUSEINPUT { public int dx; public int dy; public uint mouseData; public uint dwFlags; public uint time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Sequential)] public struct INPUT { public uint type; public MOUSEINPUT mi; }
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc cb, IntPtr lParam);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetClassNameW(IntPtr hWnd, StringBuilder sb, int max);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowTextW(IntPtr hWnd, StringBuilder sb, int max);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool GetCursorPos(out POINT p);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern uint SendInput(uint nInputs, INPUT[] pInputs, int cbSize);
    [DllImport("user32.dll")] public static extern int GetSystemMetrics(int index);
    [DllImport("oleacc.dll")] static extern int AccessibleObjectFromWindow(IntPtr hwnd, uint dwObjectID, ref Guid riid, [MarshalAs(UnmanagedType.Interface)] out object ppvObject);
    public static List<string> Windows() {
        var list = new List<string>();
        EnumWindows(delegate(IntPtr h, IntPtr l) {
            uint pid; GetWindowThreadProcessId(h, out pid);
            var cls = new StringBuilder(256); GetClassNameW(h, cls, 256);
            var txt = new StringBuilder(256); GetWindowTextW(h, txt, 256);
            var r = new RECT(); GetWindowRect(h, out r);
            list.Add(h.ToInt64() + "|" + pid + "|" + cls + "|" + txt + "|" + (IsWindowVisible(h) ? "vis" : "hid") + "|" + r.Left + "," + r.Top + "," + r.Right + "," + r.Bottom);
            return true;
        }, IntPtr.Zero);
        return list;
    }
    public static bool LeftClick() {
        INPUT[] i = new INPUT[2];
        i[0].type = 0; i[0].mi.dwFlags = 0x0002;
        i[1].type = 0; i[1].mi.dwFlags = 0x0004;
        return SendInput(2, i, Marshal.SizeOf(typeof(INPUT))) == 2;
    }
    public static bool RightClick() {
        INPUT[] i = new INPUT[2];
        i[0].type = 0; i[0].mi.dwFlags = 0x0008;
        i[1].type = 0; i[1].mi.dwFlags = 0x0010;
        return SendInput(2, i, Marshal.SizeOf(typeof(INPUT))) == 2;
    }
    public static string ItemDump(IntPtr hwnd) {
        Guid iid = new Guid("618736E0-3C3D-11CF-810C-00AA00389B71");
        object o = null;
        int hr = AccessibleObjectFromWindow(hwnd, unchecked((uint)-4), ref iid, out o);
        if (hr != 0 || o == null) { return "HRESULT=" + hr; }
        Accessibility.IAccessible acc = (Accessibility.IAccessible)o;
        int count = acc.accChildCount;
        if (count <= 0) { return "CHILDREN=0"; }
        StringBuilder sb = new StringBuilder();
        for (int i = 1; i <= count; i++) {
            string name = ""; string role = ""; string state = "";
            try { name = acc.get_accName(i); } catch {}
            try { object r = acc.get_accRole(i); role = (r == null) ? "" : r.ToString(); } catch {}
            try { object s = acc.get_accState(i); state = (s == null) ? "" : s.ToString(); } catch {}
            int l = 0, t = 0, w = 0, h = 0;
            try { acc.accLocation(out l, out t, out w, out h, i); } catch {}
            sb.Append(i + "|" + name + "|" + role + "|" + state + "|" + l + "," + t + "," + (l + w) + "," + (t + h) + "\n");
        }
        return sb.ToString();
    }
}
'@ -ReferencedAssemblies Accessibility
try { [void][TrayCap]::SetProcessDPIAware() } catch {}

$WM_USER_TRAYICON = 6002
$WM_RBUTTONUP = 0x0205
$WM_KEYDOWN = 0x0100
$WM_KEYUP = 0x0101
$VK_ESCAPE = 0x1B
$STATE_UNAVAILABLE = 0x1
$STATE_CHECKED = 0x10
$STATE_HASPOPUP = 0x40000000
$ROLE_MENUITEM = 12
$ROLE_SEPARATOR = 21
$NL = [char]10

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
function Get-Win {
    @([TrayCap]::Windows() | ForEach-Object {
        $p = $_.Split('|')
        [pscustomobject]@{ hwnd=[int64]$p[0]; pid=[int]$p[1]; cls=$p[2]; title=$p[3]; state=$p[4]; rect=$p[5] }
    })
}
function Get-Menus([int]$procId) { @(Get-Win | Where-Object { $_.pid -eq $procId -and $_.cls -eq '#32768' -and $_.state -eq 'vis' }) }
function Get-Island { @(Get-Win | Where-Object { $_.cls -eq 'TopLevelWindowForOverflowXamlIsland' -and $_.state -eq 'vis' }) | Select-Object -First 1 }
function Get-ScreenBounds {
    [pscustomobject]@{
        left = [TrayCap]::GetSystemMetrics(76); top = [TrayCap]::GetSystemMetrics(77)
        width = [TrayCap]::GetSystemMetrics(78); height = [TrayCap]::GetSystemMetrics(79)
    }
}
function In-Screen([int]$x, [int]$y) {
    $bounds = Get-ScreenBounds
    ($x -ge $bounds.left -and $y -ge $bounds.top -and $x -lt ($bounds.left + $bounds.width) -and $y -lt ($bounds.top + $bounds.height))
}
function Uia-Elements($root) {
    $res = @()
    try {
        $all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
        foreach ($el in $all) {
            try {
                $c = $el.Current
                $res += [pscustomobject]@{
                    name = $c.Name; type = $c.ControlType.ProgrammaticName; cls = $c.ClassName
                    x = [int]$c.BoundingRectangle.X; y = [int]$c.BoundingRectangle.Y
                    w = [int]$c.BoundingRectangle.Width; h = [int]$c.BoundingRectangle.Height
                    offscreen = $c.IsOffscreen
                }
            } catch {}
        }
    } catch {}
    $res
}
function Capture-Rect([int]$L,[int]$T,[int]$R,[int]$B,[string]$Path) {
    # NOTE: PowerShell variables are case-insensitive: the screen-bounds object must
    # NOT be called $b here, because it would overwrite the [int]$B (bottom) parameter.
    $bounds = Get-ScreenBounds
    $cl = [Math]::Max($L, $bounds.left); $ct = [Math]::Max($T, $bounds.top)
    $cr = [Math]::Min($R, $bounds.left + $bounds.width); $cb = [Math]::Min($B, $bounds.top + $bounds.height)
    $clipped = ($cl -ne $L -or $ct -ne $T -or $cr -ne $R -or $cb -ne $B)
    $w = $cr - $cl; $h = $cb - $ct
    if ($w -le 0 -or $h -le 0) { throw "capture rectangle is empty after screen clipping: $L,$T,$R,$B" }
    $bmp = New-Object System.Drawing.Bitmap($w, $h)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.CopyFromScreen($cl, $ct, 0, 0, (New-Object System.Drawing.Size($w, $h)))
    $g.Dispose()
    try { $bmp.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png) } finally { $bmp.Dispose() }
    $probe = New-Object System.Drawing.Bitmap($Path)
    $colors = New-Object 'System.Collections.Generic.HashSet[int]'
    $sx = [Math]::Max(1, [int]($w / 48)); $sy = [Math]::Max(1, [int]($h / 48))
    for ($y = 0; $y -lt $h; $y += $sy) { for ($x = 0; $x -lt $w; $x += $sx) { [void]$colors.Add($probe.GetPixel($x, $y).ToArgb()) } }
    $probe.Dispose()
    [pscustomobject]@{
        path = $Path; bytes = (Get-Item -LiteralPath $Path).Length
        sha256 = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
        width = $w; height = $h; clipped = $clipped; distinct_colors = $colors.Count
        captured_region = "$cl,$ct,$cr,$cb"
    }
}
function Parse-Items([string]$text) {
    $items = @()
    foreach ($line in ($text -split $NL)) {
        if ([string]::IsNullOrWhiteSpace($line)) { continue }
        $f = $line.Split('|')
        if ($f.Count -lt 5) { $items += [pscustomobject]@{ raw = $line; name = $line }; continue }
        $state = [int64]$f[3]
        $items += [pscustomobject]@{
            index = [int]$f[0]
            name = $f[1]
            role = [int]$f[2]
            state = $state
            enabled = (($state -band $STATE_UNAVAILABLE) -eq 0)
            checked = (($state -band $STATE_CHECKED) -ne 0)
            has_submenu = (($state -band $STATE_HASPOPUP) -ne 0)
            separator = ([int]$f[2] -eq $ROLE_SEPARATOR)
            rect = $f[4]
        }
    }
    $items
}
function Close-OpenMenus([int]$procId, [int]$Attempts = 3) {
    for ($a = 0; $a -lt $Attempts; $a++) {
        $open = @(Get-Menus $procId)
        if ($open.Count -eq 0) { return $true }
        foreach ($m in $open) {
            [void][TrayCap]::PostMessageW([IntPtr][int64]$m.hwnd, $WM_KEYDOWN, [IntPtr]$VK_ESCAPE, [IntPtr]::Zero)
            [void][TrayCap]::PostMessageW([IntPtr][int64]$m.hwnd, $WM_KEYUP, [IntPtr]$VK_ESCAPE, [IntPtr]::Zero)
        }
        Start-Sleep -Milliseconds 450
    }
    return (@(Get-Menus $procId).Count -eq 0)
}
function Item-Center([string]$rect) {
    $p = $rect.Split(',')
    [pscustomobject]@{ x = [int](([int]$p[0] + [int]$p[2]) / 2); y = [int](([int]$p[1] + [int]$p[3]) / 2) }
}
function Slug([string]$text) {
    $s = ($text -replace '[^A-Za-z0-9]+', '-').Trim('-').ToLowerInvariant()
    if ([string]::IsNullOrWhiteSpace($s)) { $s = 'item' }
    $s
}
function Click-At([int]$x, [int]$y, [switch]$Right) {
    if (-not (In-Screen $x $y)) { throw "refusing to click outside the screen: $x,$y" }
    [void][TrayCap]::SetCursorPos($x, $y)
    Start-Sleep -Milliseconds 180
    if ($Right) { return [TrayCap]::RightClick() } else { return [TrayCap]::LeftClick() }
}
function Find-Chevron($elements) {
    @($elements | Where-Object { $_.name -eq 'Show Hidden Icons' -and $_.type -eq 'ControlType.Button' }) | Select-Object -First 1
}
function Find-StetIcon($elements) {
    @($elements | Where-Object {
        $_.type -eq 'ControlType.Button' -and
        $_.name -match '^Stet(\s+V2)?(\s|$)' -and
        $_.cls -notmatch 'TaskListButton' -and
        $_.name -notmatch 'running window' -and
        -not $_.offscreen -and $_.w -gt 0 -and $_.h -gt 0
    }) | Select-Object -First 1
}
function Wait-Menu([int]$procId, [int]$seconds) {
    $deadline = (Get-Date).AddSeconds($seconds)
    do {
        Start-Sleep -Milliseconds $PollMs
        $found = @(Get-Menus $procId) | Select-Object -First 1
    } while ($null -eq $found -and (Get-Date) -lt $deadline)
    $found
}

$result = [ordered]@{
    status = 'not_captured'
    reason = $null
    pid = $ProcessId
    out_dir = (Resolve-Path $OutDir).Path
    generated_at = (Get-Date).ToString('o')
    cursor_before = $null
    cursor_restored_to = $null
    screen = $null
    tray_window = $null
    main_window = $null
    icon = [ordered]@{ route = $null; element_name = $null; element_class = $null; x = $null; y = $null; w = $null; h = $null; in_overflow = $null; chevron_rect = $null }
    attempts = @()
    menu = $null
    menu_items = @()
    inventory_error = $null
    submenus = @()
    flyout_opened_by_script = $false
    flyout_closed = $null
    menus_closed = $null
    images = @()
}
$pointer = New-Object TrayCap+POINT
[void][TrayCap]::GetCursorPos([ref]$pointer)
$result.cursor_before = "$($pointer.X),$($pointer.Y)"
$screen = Get-ScreenBounds
$result.screen = "$($screen.left),$($screen.top),$($screen.width),$($screen.height)"
$exitCode = 1
$flyoutOpened = $false
try {
    $process = Get-Process -Id $ProcessId -ErrorAction Stop
    if ($process.ProcessName -ne 'stet-v2-desktop') {
        throw "process $ProcessId is '$($process.ProcessName)', not the Stet desktop app"
    }
    # Wait (briefly) for the tray icon window: it is created during setup.
    $trayWin = $null; $mainWin = $null
    $deadline = (Get-Date).AddSeconds(15)
    do {
        $wins = @(Get-Win | Where-Object { $_.pid -eq $ProcessId })
        $trayWin = $wins | Where-Object { $_.cls -eq 'tray_icon_app' } | Select-Object -First 1
        $mainWin = $wins | Where-Object { $_.cls -eq 'Tauri Window' -and $_.state -eq 'vis' } | Select-Object -First 1
        if ($trayWin -and $mainWin) { break }
        Start-Sleep -Milliseconds 300
    } while ((Get-Date) -lt $deadline)
    if (-not $trayWin) { throw 'the app has no tray_icon_app window; no notification icon was registered' }
    $result.tray_window = [int64]$trayWin.hwnd
    if ($mainWin) { $result.main_window = [int64]$mainWin.hwnd }

    # --- locate the icon -----------------------------------------------------
    $taskbars = @(Get-Win | Where-Object { $_.cls -eq 'Shell_TrayWnd' -or $_.cls -eq 'Shell_SecondaryTrayWnd' })
    $stetDirect = $null
    foreach ($tb in $taskbars) {
        try {
            $el = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr][int64]$tb.hwnd)
            $found = Find-StetIcon (Uia-Elements $el)
            if ($found) { $stetDirect = $found; break }
        } catch { $result.attempts += "taskbar UIA $($tb.cls) failed: $($_.Exception.Message)" }
    }
    $iconElement = $null
    if ($stetDirect) {
        $iconElement = $stetDirect
        $result.icon.route = 'notification area (direct UIA button)'
    } else {
        $result.attempts += 'no Stet button in the taskbar UIA tree; checking the Windows 11 overflow flyout'
        $chevron = $null
        foreach ($tb in $taskbars) {
            try {
                $el = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr][int64]$tb.hwnd)
                $chevron = Find-Chevron (Uia-Elements $el)
                if ($chevron) { break }
            } catch {}
        }
        if (-not $chevron) { throw 'no "Show Hidden Icons" button in the taskbar UIA tree; cannot reach the overflow' }
        $result.icon.chevron_rect = "$($chevron.x),$($chevron.y),$($chevron.w),$($chevron.h)"
        $cx = [int]($chevron.x + $chevron.w / 2); $cy = [int]($chevron.y + $chevron.h / 2)
        if (-not (Click-At $cx $cy)) { throw 'SendInput failed while opening the overflow flyout' }
        $result.attempts += "left-clicked Show Hidden Icons at $cx,$cy"
        $island = $null; $deadline = (Get-Date).AddSeconds(6)
        do { Start-Sleep -Milliseconds 250; $island = Get-Island } while ($null -eq $island -and (Get-Date) -lt $deadline)
        if (-not $island) { throw 'the overflow flyout did not open after clicking Show Hidden Icons' }
        $flyoutOpened = $true
        $result.flyout_opened_by_script = $true
        $result.attempts += "overflow flyout visible at $($island.rect)"
        $islandEl = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr][int64]$island.hwnd)
        $islandElements = @(Uia-Elements $islandEl)
        $result.icon.flyout_element_count = $islandElements.Count
        $iconElement = Find-StetIcon $islandElements
        if (-not $iconElement) {
            # Supporting evidence of what the flyout does expose, then fail honestly.
            $named = @($islandElements | Where-Object { $_.name } | ForEach-Object { $_.name })
            $result.icon.flyout_names = $named
            $ir = $island.rect.Split(',')
            try {
                $support = Capture-Rect ([int]$ir[0]) ([int]$ir[1]) ([int]$ir[2]) ([int]$ir[3]) (Join-Path $OutDir 'tray-overflow-flyout.png')
                $result.images += ([pscustomobject]@{ kind='tray-overflow-flyout'; note='Windows 11 overflow flyout as opened; does not contain a Stet entry, so no menu capture follows'; data=$support })
            } catch {}
            throw 'the overflow flyout exposes no Stet icon button'
        }
        $result.icon.in_overflow = $true
        $result.icon.route = 'Windows 11 overflow flyout (UIA SystemTray button)'
        $ir = $island.rect.Split(',')
        try {
            $support = Capture-Rect ([int]$ir[0]) ([int]$ir[1]) ([int]$ir[2]) ([int]$ir[3]) (Join-Path $OutDir 'tray-overflow-flyout.png')
            $result.images += ([pscustomobject]@{ kind='tray-overflow-flyout'; note='Windows 11 overflow flyout with the Stet icon (system UI only; other hidden icons visible)'; data=$support })
        } catch { $result.attempts += "flyout supporting image failed: $($_.Exception.Message)" }
    }
    if (-not $iconElement) { throw 'could not locate the Stet notification icon' }
    $result.icon.element_name = $iconElement.name
    $result.icon.element_class = $iconElement.cls
    $result.icon.x = $iconElement.x; $result.icon.y = $iconElement.y
    $result.icon.w = $iconElement.w; $result.icon.h = $iconElement.h

    # --- open the menu -------------------------------------------------------
    $ix = [int]($iconElement.x + $iconElement.w / 2); $iy = [int]($iconElement.y + $iconElement.h / 2)
    $clicked = Click-At $ix $iy -Right
    $result.attempts += "right-clicked the Stet icon at $ix,$iy (SendInput sent=$clicked)"
    $menu = Wait-Menu $ProcessId $MenuTimeoutSec
    $openedBy = if ($menu) { 'physical right-click on the notification icon' } else { $null }
    if (-not $menu) {
        $result.attempts += 'right-click did not open an app-owned popup; falling back to the shell callback message'
        [void][TrayCap]::PostMessageW([IntPtr][int64]$trayWin.hwnd, $WM_USER_TRAYICON, [IntPtr]::Zero, [IntPtr]$WM_RBUTTONUP)
        $menu = Wait-Menu $ProcessId $MenuTimeoutSec
        if ($menu) { $openedBy = 'posted shell tray message WM_USER_TRAYICON/WM_RBUTTONUP to the app hidden tray window' }
    }
    if (-not $menu) { throw 'no app-owned native popup menu (#32768) appeared after the right-click or the posted tray message' }
    $result.attempts += $openedBy
    $result.menu = [ordered]@{
        hwnd = $menu.hwnd; window_class = '#32768'; owner_pid = $menu.pid
        rect = $menu.rect; opened_by = $openedBy
    }
    $mp = $menu.rect.Split(',')
    $menuImage = Capture-Rect ([int]$mp[0]) ([int]$mp[1]) ([int]$mp[2]) ([int]$mp[3]) (Join-Path $OutDir 'tray-menu.png')
    if ($menuImage.distinct_colors -lt 8) { throw "the menu capture looks blank ($($menuImage.distinct_colors) sampled colours); refusing to record it" }
    $result.images += ([pscustomobject]@{ kind='tray-menu'; note='native Stet tray menu, top level'; data=$menuImage })

    # --- structural inventory (MSAA) ---------------------------------------
    try {
        $dump = [TrayCap]::ItemDump([IntPtr][int64]$menu.hwnd)
        $items = @(Parse-Items $dump)
        if ($items.Count -eq 0 -or ($items.Count -eq 1 -and $items[0].PSObject.Properties['raw'])) {
            $result.inventory_error = "MSAA returned no menu items: $dump"
        } else {
            $result.menu_items = $items
        }
    } catch { $result.inventory_error = $_.Exception.Message }

    # --- submenus (hover, capture parent+submenu union) ---------------------
    if (-not $SkipSubmenus -and $result.menu_items.Count -gt 0) {
        $subItems = @($result.menu_items | Where-Object { $_.has_submenu -and $_.name })
        $count = 0
        foreach ($item in $subItems) {
            if ($count -ge $MaxSubmenus) { break }
            $count++
            $entry = [ordered]@{ label = $item.name; status = 'not_captured'; reason = $null; png = $null; items = @() }
            try {
                if (@(Get-Menus $ProcessId).Count -eq 0) { throw 'the top-level menu closed before this submenu could be opened' }
                $c = Item-Center $item.rect
                [void][TrayCap]::SetCursorPos($c.x, $c.y)
                Start-Sleep -Milliseconds 1200
                $subs = @(Get-Menus $ProcessId | Where-Object { $_.rect -ne $menu.rect })
                if ($subs.Count -eq 0) { throw 'no submenu popup appeared while hovering this row' }
                $sub = $subs[0]
                $entry.submenu_rect = $sub.rect
                try {
                    $subDump = [TrayCap]::ItemDump([IntPtr][int64]$sub.hwnd)
                    $subItemsParsed = @(Parse-Items $subDump)
                    if ($subItemsParsed.Count -gt 0 -and -not ($subItemsParsed.Count -eq 1 -and $subItemsParsed[0].PSObject.Properties['raw'])) {
                        $entry.items = $subItemsParsed
                    }
                } catch { $entry.inventory_error = $_.Exception.Message }
                $sp = $sub.rect.Split(',')
                $uL = [Math]::Min([int]$mp[0], [int]$sp[0]) - 3
                $uT = [Math]::Min([int]$mp[1], [int]$sp[1]) - 3
                $uR = [Math]::Max([int]$mp[2], [int]$sp[2]) + 3
                $uB = [Math]::Max([int]$mp[3], [int]$sp[3]) + 3
                $slug = Slug $item.name
                $name = "tray-submenu-$slug.png"
                $img = Capture-Rect $uL $uT $uR $uB (Join-Path $OutDir $name)
                if ($img.distinct_colors -lt 8) { throw "submenu capture looks blank ($($img.distinct_colors) sampled colours)" }
                $entry.status = 'captured'
                $entry.png = $img.path
                $result.images += ([pscustomobject]@{ kind="tray-submenu:$($item.name)"; note="parent menu with the '$($item.name)' submenu open"; data=$img })
            } catch { $entry.reason = $_.Exception.Message }
            $result.submenus += [pscustomobject]$entry
        }
    }

    # --- close ---------------------------------------------------------------
    $result.menus_closed = Close-OpenMenus $ProcessId
    if (-not $result.menus_closed) { throw 'the native menu could not be closed with a posted Escape' }
    if ($flyoutOpened) {
        $island = Get-Island
        if ($island) {
            if (-not (Click-At $cx $cy)) { throw 'SendInput failed while closing the overflow flyout' }
            Start-Sleep -Milliseconds 600
        }
        $result.flyout_closed = ($null -eq (Get-Island))
        if (-not $result.flyout_closed) { throw 'the overflow flyout could not be closed' }
    }
    $result.status = 'captured'
    $exitCode = 0
} catch {
    $result.status = 'not_captured'
    $result.reason = $_.Exception.Message
    $result.attempts += "error: $($result.reason)"
    $exitCode = if ($result.reason -match 'icon|overflow flyout|Show Hidden Icons') { 2 } else { 3 }
} finally {
    try { [void](Close-OpenMenus $ProcessId 4) } catch {}
    try {
        if ($flyoutOpened) {
            if (Get-Island) {
                $chevronNow = $null
                foreach ($tb in @(Get-Win | Where-Object { $_.cls -eq 'Shell_TrayWnd' -or $_.cls -eq 'Shell_SecondaryTrayWnd' })) {
                    try {
                        $el = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr][int64]$tb.hwnd)
                        $chevronNow = Find-Chevron (Uia-Elements $el)
                        if ($chevronNow) { break }
                    } catch {}
                }
                if ($chevronNow) {
                    $cx2 = [int]($chevronNow.x + $chevronNow.w / 2); $cy2 = [int]($chevronNow.y + $chevronNow.h / 2)
                    if (In-Screen $cx2 $cy2) { [void](Click-At $cx2 $cy2) }
                }
            }
        }
    } catch {}
    try {
        [void][TrayCap]::SetCursorPos($pointer.X, $pointer.Y)
        $p2 = New-Object TrayCap+POINT
        [void][TrayCap]::GetCursorPos([ref]$p2)
        $result.cursor_restored_to = "$($p2.X),$($p2.Y)"
    } catch {}
    $result.cursor_restored = ($result.cursor_restored_to -eq $result.cursor_before)
    try {
        $result | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath (Join-Path $OutDir 'tray-menu-helper.json') -Encoding utf8
        if (-not [string]::IsNullOrWhiteSpace($ResultFile)) {
            New-Item -ItemType Directory -Force -Path (Split-Path -Parent $ResultFile) | Out-Null
            $result | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath $ResultFile -Encoding utf8
        }
    } catch { Write-Warning "could not write helper JSON: $($_.Exception.Message)" }
}
$result | ConvertTo-Json -Depth 12
exit $exitCode