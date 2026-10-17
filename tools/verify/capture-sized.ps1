# capture-sized.ps1 - capture a view at a verification-only window size.
#
#   # below-fold content (taller than the frozen 760x560 client)
#   .\capture-sized.ps1 -Views settings.writing,settings.models,about -OuterWidth 776 -OuterHeight 1000 -Suffix tall
#   # minimum supported size 620x480 client (outer 636x519)
#   .\capture-sized.ps1 -Views review,settings.general -OuterWidth 636 -OuterHeight 519 -Suffix min
#
# This is NOT the acceptance capture: the frozen window is 760x560 client. These
# images exist so below-fold controls and the minimum-size layout can be judged
# without faking a scroll (the WebView2 accessibility tree exposes no
# ScrollPattern). The window is resized with SetWindowPos; no input is sent, no
# other application's window is touched, and only the launched pid is stopped.
# Every manifest entry carries verification_outer_size and
# frozen_size_capture=false so it cannot be mistaken for the frozen-size image.

[CmdletBinding()]
param(
    [string[]]$Views = @('settings.writing', 'settings.models', 'about'),
    [Parameter(Mandatory)][int]$OuterWidth,
    [Parameter(Mandatory)][int]$OuterHeight,
    [Parameter(Mandatory)][string]$Suffix,
    [string]$DataRoot = '.runtime/verify/data/seeded',
    [string]$OutDir = '.runtime/verify/views',
    [switch]$SkipBuild,
    [int]$TimeoutSec = 60,
    [int]$SettleMs = 1200
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\window.ps1"

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class VResize {
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr after, int x, int y, int cx, int cy, uint flags);
}
'@

Assert-InteractiveDesktop
if ($Views.Count -eq 1 -and $Views[0].Contains(',')) {
    $Views = @($Views[0].Split(',') | ForEach-Object { $_.Trim() } | Where-Object { $_ })
}
$outPath = Resolve-VerifyPath $OutDir
New-Item -ItemType Directory -Force -Path $outPath | Out-Null
$launchFile = Join-Path $outPath '.launch-sized.json'
$results = @()
$allOk = $true
$SWP_NOMOVE = 0x0002
$SWP_NOZORDER = 0x0004
$SWP_NOACTIVATE = 0x0010
$outerLabel = ($OuterWidth.ToString() + 'x' + $OuterHeight.ToString())

foreach ($view in $Views) {
    if ($view -notmatch '^[A-Za-z0-9._-]+$') { throw "View name '$view' is not a simple identifier." }
    $name = "$view-$Suffix"
    $result = [ordered]@{
        view = $view; view_requested = $view; view_observed = $null; name = $name; status = 'failed'
        png = $null; bytes = $null; sha256 = $null
        width = $null; height = $null; verification_outer_size = $outerLabel
        frozen_size_capture = $false
        capture_size = if ($Suffix -eq 'min') { 'minimum-size (verification-only)' } else { 'tall-window (verification-only)' }
        data_root = $null; data_root_proven = $null; exe_sha256 = $null
        automation = 'window-resize only (no scroll, no input)'; error = $null
    }
    $processId = $null
    try {
        & "$PSScriptRoot\launch.ps1" -DataRoot $DataRoot -View $view -TimeoutSec $TimeoutSec -SettleMs $SettleMs -OutFile $launchFile -SkipBuild:$SkipBuild -RequireDataRoot
        $launched = Get-Content -LiteralPath $launchFile -Raw | ConvertFrom-Json
        $processId = [int]$launched.pid
        $result.data_root = $launched.data_root
        $result.data_root_proven = $launched.data_root_proven
        $result.exe_sha256 = $launched.exe_sha256
        $hwnd = [IntPtr][int64]$launched.hwnd
        $ok = [VResize]::SetWindowPos($hwnd, [IntPtr]::Zero, 0, 0, $OuterWidth, $OuterHeight, ($SWP_NOMOVE -bor $SWP_NOZORDER -bor $SWP_NOACTIVATE))
        if (-not $ok) { throw 'SetWindowPos failed for the launched window.' }
        Start-Sleep -Milliseconds 600
        & "$PSScriptRoot\screenshot.ps1" -ProcessId $processId -OutDir $outPath -Name $name -TimeoutSec $TimeoutSec
        $shot = Get-Content -LiteralPath (Join-Path $outPath ("$name.json")) -Raw | ConvertFrom-Json
        $result.status = 'captured'
        $result.png = $shot.png
        $result.bytes = $shot.bytes
        $result.sha256 = $shot.sha256
        $result.width = $shot.width
        $result.height = $shot.height
    } catch {
        $result.error = $_.Exception.Message
        $allOk = $false
        Write-Warning "[capture-sized] $view failed: $($_.Exception.Message)"
    } finally {
        if ($null -ne $processId) {
            try { [void](Stop-AppByPid -ProcessId $processId) } catch { Write-Warning $_.Exception.Message }
        }
        if ($result.status -eq 'captured') { $SkipBuild = [switch]$true }
    }
    $results += [pscustomobject]$result
}

$manifestPath = Join-Path $outPath 'manifest.json'
$mergedViews = @($results)
if (Test-Path -LiteralPath $manifestPath) {
    $previous = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
    $mergedViews = @($previous.views)
    foreach ($entry in $results) {
        $mergedViews = @($mergedViews | Where-Object { $_.name -ne $entry.name })
        $mergedViews += $entry
    }
}
$mergedViews = @($mergedViews | Sort-Object name)
$exePath = Join-Path (Get-WorkspaceRoot) 'target/release/stet-v2-desktop.exe'
$hashes = @($mergedViews | ForEach-Object { $_.exe_sha256 } | Where-Object { $_ } | Sort-Object -Unique)
$roots = @($mergedViews | ForEach-Object { $_.data_root } | Where-Object { $_ } | Sort-Object -Unique)
$manifest = [pscustomobject]@{
    generated_at = (Get-Date).ToString('o')
    capture_set  = [pscustomobject]@{
        exe_sha256 = if ($hashes.Count -eq 1) { $hashes[0] } else { 'MIXED' }
        exe        = $exePath
        data_roots = $roots
        capture_size = 'mixed set: frozen 776x599 (760x560 client) plus labelled tall/min verification-only entries'
    }
    views        = $mergedViews
}
$manifest | ConvertTo-Json -Depth 7 | Set-Content -LiteralPath $manifestPath -Encoding utf8
$results | Format-Table view, status, width, height, bytes -AutoSize | Out-String | Write-Host
if (-not $allOk) { exit 1 }