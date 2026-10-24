# tray-capture.ps1 - native Stet tray-menu evidence on ONE binary.
#
#   pwsh -NoProfile -File tools/verify/tray-capture.ps1                 # capture current release exe
#   pwsh -NoProfile -File tools/verify/tray-capture.ps1 -Build          # build first, then capture
#   pwsh -NoProfile -File tools/verify/tray-capture.ps1 -NoSubmenus     # top-level menu only
#   pwsh -NoProfile -File tools/verify/tray-capture.ps1 -Label selftest-pre-final
#
# What it does, in order: refuse to run while a build or another Stet instance is
# active; archive the previous tray set (move, never delete); record the binary
# sha256; record the binary/source tray inventory; launch the app with the
# section-15 verification environment and a dedicated data root under
# .runtime/verify/data; let tray-menu-capture.ps1 locate the notification icon,
# right-click it, capture the native menu (and submenus) and read the menu items
# through MSAA; quit the app with WM_CLOSE and verify the process exited; re-pin
# the binary hash; write tray-menu.json and tray-menu.md next to the images.
#
# Input disclosure: this is the ONE harness path that synthesizes desktop input.
# It moves the cursor to the notification icon / menu rows, sends a single
# right-click on the Stet icon (and left-clicks the taskbar Show Hidden Icons
# chevron only when the icon is in the overflow), and restores the cursor. It
# never sends global keystrokes: Escape is posted to the menu window itself. If
# the icon cannot be reached, the run is recorded as "not captured - reason" with
# the exact attempt log; no image is fabricated.
#
# Everything this script writes lives under .runtime/verify/ (local, not committed).

[CmdletBinding()]
param(
    [switch]$Build,
    [string]$OutDir = '.runtime/verify/tray',
    [string]$DataRoot = '.runtime/verify/data/tray',
    [string]$View = 'review',
    [switch]$NoSubmenus,
    [switch]$NoInventory,
    [string]$Label,
    [int]$TimeoutSec = 60
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\window.ps1"

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class VQuit {
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr hWnd, uint msg, IntPtr wParam, IntPtr lParam);
}
'@

Assert-InteractiveDesktop
$workspace = Get-WorkspaceRoot
$exePath = Join-Path $workspace 'target/release/stet-v2-desktop.exe'
$outPath = [System.IO.Path]::GetFullPath((Resolve-VerifyPath $OutDir)).TrimEnd('\')
$dataPath = [System.IO.Path]::GetFullPath((Resolve-VerifyPath $DataRoot)).TrimEnd('\')
$verifyBase = [System.IO.Path]::GetFullPath((Join-Path $workspace '.runtime/verify')).TrimEnd('\')
$dataBase = [System.IO.Path]::GetFullPath((Join-Path $workspace '.runtime/verify/data')).TrimEnd('\')
if (-not $outPath.StartsWith($verifyBase, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "Refusing to write outside .runtime/verify: $outPath"
}
if (-not $dataPath.StartsWith($dataBase, [System.StringComparison]::OrdinalIgnoreCase)) {
    throw "Refusing a data root outside .runtime/verify/data: $dataPath"
}
if (-not (Test-Path -LiteralPath $exePath -PathType Leaf)) { throw "Desktop executable not found: $exePath" }

$running = @(Get-Process -Name stet-v2-desktop -ErrorAction SilentlyContinue)
if ($running.Count -gt 0) {
    throw "A stet-v2-desktop process is already running (pid $($running[0].Id)); refusing to capture while another instance could own the tray icon."
}
$busy = @(Get-Process cargo, rustc -ErrorAction SilentlyContinue)
if ($busy.Count -gt 0 -and -not $Build) {
    throw ("A cargo/rustc process is running ($(($busy | ForEach-Object { $_.ProcessName }) -join ', ')). Refusing to launch the app while the release binary may be rebuilt under it; wait for the build to finish and re-run.")
}

if ($Build) {
    Write-Host '[tray] cargo build --release -p stet-v2-desktop --locked'
    Push-Location $workspace
    try { $buildOutput = & cargo build --release -p stet-v2-desktop --locked 2>&1; $buildExit = $LASTEXITCODE } finally { Pop-Location }
    if ($buildExit -ne 0) {
        throw ("Release build failed (exit $buildExit); no tray evidence captured. Tail:" + [Environment]::NewLine + (($buildOutput | Select-Object -Last 20 | Out-String).Trim()))
    }
}

New-Item -ItemType Directory -Force -Path $outPath, $dataPath | Out-Null
# Never delete: stale files from a previous set move into archive/ first.
$existing = @(Get-ChildItem -LiteralPath $outPath -File -ErrorAction SilentlyContinue)
if ($existing.Count -gt 0) {
    $stamp = (Get-Date).ToString('yyyyMMdd-HHmmss')
    $oldDir = Join-Path $workspace (".runtime/verify/archive/09-pre-tray-" + $stamp)
    New-Item -ItemType Directory -Force -Path $oldDir | Out-Null
    foreach ($file in $existing) { Move-Item -LiteralPath $file.FullName -Destination $oldDir -Force }
    Write-Host "[tray] archived $($existing.Count) previous tray files -> $oldDir"
}

$hashBefore = (Get-FileHash -LiteralPath $exePath -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Host "[tray] binary sha256=$hashBefore"

# Binary/source inventory (no launch, no input).
$inventory = $null
$inventoryPath = Join-Path $outPath 'binary-inventory.json'
$inventoryError = $null
if (-not $NoInventory) {
    try {
        & "$PSScriptRoot\tray-inventory.ps1" -Exe $exePath -OutFile $inventoryPath | Out-Null
        if (Test-Path -LiteralPath $inventoryPath) { $inventory = Get-Content -LiteralPath $inventoryPath -Raw | ConvertFrom-Json }
    } catch { $inventoryError = $_.Exception.Message; Write-Warning "[tray] inventory failed: $inventoryError" }
}

$launchFile = Join-Path $outPath '.launch.json'
$helperResultFile = Join-Path $outPath 'tray-menu-helper-result.json'
$helperExit = 1
$helper = $null
$helperStdout = ''
$quitMethod = $null
$launched = $null
$capturedAt = $null
try {
    & "$PSScriptRoot\launch.ps1" -DataRoot $dataPath -View $View -TimeoutSec $TimeoutSec -SettleMs 1500 -OutFile $launchFile -SkipBuild -RequireDataRoot
    $launched = Get-Content -LiteralPath $launchFile -Raw | ConvertFrom-Json
    Write-Host "[tray] pid=$($launched.pid) data_root=$($launched.data_root) proven=$($launched.data_root_proven)"
    $helperScript = Join-Path $PSScriptRoot 'tray-menu-capture.ps1'
    $helperArgList = @(
        '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $helperScript,
        '-ProcessId', [string][int]$launched.pid,
        '-OutDir', $outPath,
        '-ResultFile', $helperResultFile
    )
    if ($NoSubmenus) { $helperArgList += '-SkipSubmenus' }
    $helperStdout = & powershell.exe @helperArgList 2>&1
    $helperExit = $LASTEXITCODE
    $capturedAt = (Get-Date).ToString('o')
} catch {
    $helperStdout = $_.Exception.Message
    Write-Warning "[tray] launch/capture failed: $($_.Exception.Message)"
} finally {
    if ($null -ne $launched) {
        $appPid = [int]$launched.pid
        $mainHwnd = [IntPtr][int64]$launched.hwnd
        try { [void][VQuit]::PostMessageW($mainHwnd, 0x0010, [IntPtr]::Zero, [IntPtr]::Zero) } catch {}
        $exited = $false
        $deadline = (Get-Date).AddSeconds(8)
        do {
            Start-Sleep -Milliseconds 250
            $still = @(Get-Process -Id $appPid -ErrorAction SilentlyContinue)
            if ($still.Count -eq 0) { $exited = $true }
        } while (-not $exited -and (Get-Date) -lt $deadline)
        if ($exited) { $quitMethod = 'WM_CLOSE posted to the main window; the process exited on its own' }
        else {
            try {
                [void](Stop-AppByPid -ProcessId $appPid)
                $quitMethod = 'WM_CLOSE did not exit within 8 s; the harness terminated the pid it launched (Stop-AppByPid)'
            } catch {
                $quitMethod = "clean quit failed: $($_.Exception.Message)"
                Write-Warning "[tray] $quitMethod"
            }
        }
    }
}

if (Test-Path -LiteralPath $helperResultFile) {
    try { $helper = Get-Content -LiteralPath $helperResultFile -Raw | ConvertFrom-Json } catch { $helper = $null }
}
$hashAfter = (Get-FileHash -LiteralPath $exePath -Algorithm SHA256).Hash.ToLowerInvariant()
$binaryUnchanged = ($hashAfter -eq $hashBefore)
$captured = ($null -ne $helper) -and ($helper.status -eq 'captured') -and ($helperExit -eq 0) -and $binaryUnchanged
$status = if ($captured) { 'captured' } elseif (-not $binaryUnchanged) { 'failed' } else { 'not_captured' }
$reason = if ($captured) { $null } elseif (-not $binaryUnchanged) {
    "the release binary changed during the capture ($hashBefore -> $hashAfter); the tray set is stale and must be recaptured"
} elseif ($null -eq $helper) {
    "the capture helper produced no result (exit $helperExit): $((($helperStdout | Out-String)).Trim())"
} else { [string]$helper.reason }

# Host unit-test names for the pure id->action mapping (documentation only; not executed).
$traySource = Join-Path $workspace 'crates/stet-desktop/src/tray.rs'
$testNames = @()
if (Test-Path -LiteralPath $traySource) {
    $sourceText = Get-Content -LiteralPath $traySource -Raw
    $testNames = @([regex]::Matches($sourceText, '#\[test\]\s*(?:\r?\n)\s*fn\s+([a-z0-9_]+)\s*\(') | ForEach-Object { $_.Groups[1].Value })
}

$captureGen = [ordered]@{
    tool            = 'tools/verify/tray-capture.ps1'
    helper          = 'tools/verify/tray-menu-capture.ps1'
    generated_at    = (Get-Date).ToString('o')
    label           = if ([string]::IsNullOrWhiteSpace($Label)) { $null } else { $Label }
    status          = $status
    reason          = $reason
    capture_set     = [ordered]@{
        exe_sha256      = if ($binaryUnchanged) { $hashBefore } else { 'MIXED' }
        exe             = $exePath
        single_binary   = $binaryUnchanged
        binary_unchanged_during_capture = $binaryUnchanged
        data_root       = if ($null -ne $launched) { $launched.data_root } else { $dataPath }
        data_root_proven = if ($null -ne $launched) { $launched.data_root_proven } else { $null }
        view_requested  = $View
    }
    quit_method     = $quitMethod
    captured_at     = $capturedAt
    helper_exit     = $helperExit
    icon            = if ($null -ne $helper) { $helper.icon } else { $null }
    menu            = if ($null -ne $helper) { $helper.menu } else { $null }
    menu_items      = if ($null -ne $helper) { @($helper.menu_items) } else { @() }
    submenus        = if ($null -ne $helper) { @($helper.submenus) } else { @() }
    images          = if ($null -ne $helper) { @($helper.images) } else { @() }
    attempts        = if ($null -ne $helper) { @($helper.attempts) } else { @() }
    cursor          = if ($null -ne $helper) { [ordered]@{ before = $helper.cursor_before; restored_to = $helper.cursor_restored_to; restored = $helper.cursor_restored } } else { $null }
    flyout          = if ($null -ne $helper) { [ordered]@{ opened_by_script = $helper.flyout_opened_by_script; closed = $helper.flyout_closed } } else { $null }
    inventory       = $inventory
    inventory_error = if ($null -ne $inventory) { $null } else { $inventoryError }
    host_tests      = [ordered]@{
        source  = 'crates/stet-desktop/src/tray.rs'
        names   = $testNames
        command = 'cargo test -p stet-desktop tray::'
        note    = 'Names are read from the current source (not executed here). The native menu ids and the id->action mapping are unit-tested there; MSAA exposes labels/enabled/submenu only, not command ids.'
    }
    input_disclosure = 'One synthesized mouse right-click on the Stet notification icon; a left-click on the taskbar Show Hidden Icons chevron only when the icon is in the overflow; cursor position saved and restored. Escape is posted to the menu window (no global keystrokes).'
}
$captureGenPath = Join-Path $outPath 'tray-menu.json'
$captureGen | ConvertTo-Json -Depth 12 | Set-Content -LiteralPath $captureGenPath -Encoding utf8

# Human note next to the image.
$md = New-Object System.Collections.Generic.List[string]
$md.Add('# Native tray-menu evidence' + $(if ([string]::IsNullOrWhiteSpace($Label)) { '' } else { " - $Label" }))
$md.Add('')
$md.Add("- Status: **$status**" + $(if ($reason) { " - $reason" } else { '' }))
$md.Add("- Binary: $exePath")
$md.Add("- Binary sha256: $hashBefore (re-pinned after capture: $hashAfter; unchanged: **$binaryUnchanged**)")
if ($null -ne $launched) {
    $md.Add("- Verification environment: STET_VERIFY=1, STET_DATA_ROOT=$($launched.data_root) (data root proof: $($launched.data_root_proven)), STET_VERIFY_VIEW=$View")
}
$md.Add("- Generated: $($captureGen.generated_at)")
$md.Add("- Quit: $quitMethod")
$md.Add('')
$md.Add('## How this image was obtained')
$md.Add('')
$md.Add('1. The app was launched by tools/verify/launch.ps1 (release binary above, dedicated verification data root; no owner profile).')
if ($null -ne $helper) {
    $route = if ($null -ne $helper.icon) { [string]$helper.icon.route } else { 'unknown' }
    $md.Add("2. Notification icon route: $route.")
    foreach ($attempt in @($helper.attempts)) { $md.Add("   - $attempt") }
    if ($null -ne $helper.menu) {
        $md.Add("3. Menu window: class #32768, owner pid $($helper.menu.owner_pid) (the Stet process), rectangle $($helper.menu.rect); opened by: $($helper.menu.opened_by).")
    }
    $md.Add('4. The image is a screen capture (CopyFromScreen) of exactly that menu rectangle, not a reconstruction. A uniform/blank bitmap is refused.')
    $md.Add('5. Menus were dismissed with a posted WM_KEYDOWN/WM_KEYUP VK_ESCAPE to the menu window; the overflow flyout (if used) was closed with the chevron; the cursor was restored.')
}
$md.Add('')
$md.Add('## Images')
$md.Add('')
if ($null -ne $helper -and @($helper.images).Count -gt 0) {
    $md.Add('| Kind | File | Size | sha256 |')
    $md.Add('|---|---|---|---|')
    foreach ($img in @($helper.images)) {
        $d = $img.data
        $md.Add("| $($img.kind) | $($d.path) | $($d.width)x$($d.height) | $($d.sha256) |")
    }
    $md.Add('')
    $md.Add('Notes: tray-menu.png is the top-level native menu. tray-submenu-*.png is the parent menu plus the open submenu, captured as one rectangle. tray-overflow-flyout.png (when present) is the Windows 11 overflow flyout that contained the Stet icon, captured as supporting evidence; it shows system tray UI, not application content.')
    $clipped = @($helper.images | Where-Object { $_.data.clipped -eq $true })
    if ($clipped.Count -gt 0) {
        $md.Add('')
        $md.Add('Screen clipping: ' + (($clipped | ForEach-Object { $_.kind }) -join ', ') + ' touched a screen edge and was clipped to the visible desktop. The clipped rectangle is recorded in tray-menu.json (captured_region); no pixels are invented.')
    }
} else {
    $md.Add('No image was captured. Nothing is recorded as evidence for this run.')
}
$md.Add('')
$md.Add('## Menu structure read from the live native menu (MSAA)')
$md.Add('')
if ($null -ne $helper -and @($helper.menu_items).Count -gt 0) {
    $md.Add('| # | Label | Enabled | Submenu | Checked | Separator |')
    $md.Add('|---|---|---|---|---|---|')
    foreach ($item in @($helper.menu_items)) {
        $md.Add("| $($item.index) | $($item.name) | $($item.enabled) | $($item.has_submenu) | $($item.checked) | $($item.separator) |")
    }
} else {
    $md.Add('Not available: ' + $(if ($null -ne $helper -and $helper.inventory_error) { $helper.inventory_error } else { 'the MSAA inventory returned no items for this menu.' }))
}
$md.Add('')
if ($null -ne $helper -and @($helper.submenus).Count -gt 0) {
    $md.Add('### Submenus')
    $md.Add('')
    foreach ($sub in @($helper.submenus)) {
        $md.Add("#### $($sub.label)")
        $md.Add('')
        $md.Add("- Status: $($sub.status)" + $(if ($sub.reason) { " - $($sub.reason)" } else { '' }))
        if ($null -ne $sub.png) { $md.Add("- Image: $($sub.png)") }
        if (@($sub.items).Count -gt 0) {
            $md.Add('')
            $md.Add('| # | Label | Enabled | Submenu | Checked | Separator |')
            $md.Add('|---|---|---|---|---|---|')
            foreach ($item in @($sub.items)) {
                $md.Add("| $($item.index) | $($item.name) | $($item.enabled) | $($item.has_submenu) | $($item.checked) | $($item.separator) |")
            }
        }
        $md.Add('')
    }
}
$md.Add('')
$md.Add('## Binary/source inventory (no UI injection)')
$md.Add('')
if ($null -ne $inventory) {
    $md.Add("- Inventory file: $inventoryPath")
    $md.Add('- The scan proves which tray label/id literals the current binary contains and compares them with the labels the current tray.rs declares. It does not prove the constructed menu; the constructed mapping is unit-tested.')
    if ($null -ne $inventory.summary) {
        $md.Add("- Source labels checked: $($inventory.summary.source_labels), found in binary: $($inventory.summary.labels_found), missing: $($inventory.summary.labels_missing)")
        if (@($inventory.labels_missing).Count -gt 0) { $md.Add('- Missing from the binary: ' + ((@($inventory.labels_missing) | ForEach-Object { $_ }) -join ', ') + ' (a stale binary, or labels changed after the build)') }
    }
} else {
    $md.Add('Not run: ' + $inventoryError)
}
$md.Add('')
$md.Add('## Host tests that own the id -> action mapping')
$md.Add('')
$md.Add('Command: cargo test -p stet-desktop tray:: (not executed by this capture script).')
if ($testNames.Count -gt 0) {
    $md.Add('')
    $md.Add('Tests found in the current source:')
    foreach ($t in $testNames) { $md.Add("- $t") }
}
$md.Add('')
$md.Add('## What this evidence does not prove')
$md.Add('')
$md.Add('- The menu is native Windows UI: MSAA exposes labels, enabled/checked state and submenu presence, but not the menu command ids or the action each id runs.')
$md.Add('- Only first-level submenus of the top-level menu are opened and captured. A nested submenu (for example a model-file list under Model -> Recent models) is not expanded here; those rows are dynamic state and their ids are unit-tested.')
$md.Add('- When the icon route used the overflow flyout, the flyout can stay visible at the edge of a parent+submenu union crop. That is Windows system tray UI, not application content; the menu itself is unobstructed.')
$md.Add('- Native rendering, focus behaviour and shell hit-testing on a real display remain owner-observed (docs/OWNER-VERIFICATION.md section 14, OV-TRAY-01..11).')
if ($null -ne $helper -and $null -ne $helper.icon -and $helper.icon.in_overflow -eq $true) {
    $md.Add('- The Stet icon was in the Windows 11 overflow flyout during this capture. The right-click therefore went through the overflow flyout. To exercise the direct taskbar right-click path, drag the Stet icon out of the overflow (owner step) and re-run; the script records which route it used.')
}
$md.Add('- A single capture proves one rendered state of one binary hash; the live enabled/checked states depend on the verification data root used.')
$md.Add('')
if ($status -ne 'captured') {
    $md.Add('## Owner step (this run did not capture)')
    $md.Add('')
    $md.Add('1. Confirm the app runs and its notification icon exists: launch target/release/stet-v2-desktop.exe and look in the taskbar notification area; if new icons are hidden, open the overflow arrow and find Stet V2.')
    $md.Add('2. Drag Stet V2 out of the overflow onto the taskbar notification area (OWNER-VERIFICATION.md section 14 asks for this before the owner check).')
    $md.Add('3. Re-run: pwsh -NoProfile -File tools/verify/tray-capture.ps1 -Label owner-observed')
    $md.Add('4. If it still fails, keep the produced tray-menu.json attempt log: it names the exact step (icon lookup, menu open, capture, close) that failed.')
}
$mdPath = Join-Path $outPath 'tray-menu.md'
$md | Set-Content -LiteralPath $mdPath -Encoding utf8

Write-Host "[tray] status=$status"
if ($reason) { Write-Host "[tray] reason: $reason" }
Write-Host "[tray] json: $captureGenPath"
Write-Host "[tray] note: $mdPath"
if ($null -ne $helper -and @($helper.images).Count -gt 0) {
    @($helper.images) | ForEach-Object { Write-Host "[tray] image: $($_.data.path) ($($_.data.width)x$($_.data.height))" }
}
if (-not $captured) { exit 1 }
exit 0
