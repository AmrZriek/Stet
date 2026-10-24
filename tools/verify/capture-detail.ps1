# capture-detail.ps1 - capture an interaction state inside the launched app window.
#
#   .\capture-detail.ps1 -NameContains "synthetic form" -Name history-detail
#
# Approved interaction fallback: UI Automation Invoke on a text-matched element
# INSIDE the window this harness launched, then a normal window capture. No
# SendInput, no synthetic keystrokes, no other application's window. The manifest
# entry records automation and the invoked element name so the image is never
# mistaken for a pure render state. If the element cannot be invoked the run is
# recorded as failed/unevidenced, never faked.

[CmdletBinding()]
param(
    [string]$View = 'history',
    [Parameter(Mandatory)][string]$NameContains,
    [string]$Name = 'history-detail',
    [string]$DataRoot = '.runtime/verify/data/seeded',
    [string]$OutDir = '.runtime/verify/views',
    [switch]$SkipBuild,
    [int]$TimeoutSec = 60,
    [int]$SettleMs = 1200
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\window.ps1"

Assert-InteractiveDesktop
$outPath = Resolve-VerifyPath $OutDir
New-Item -ItemType Directory -Force -Path $outPath | Out-Null
$launchFile = Join-Path $outPath '.launch-detail.json'
$result = [ordered]@{
    view = $View; view_requested = $View; view_observed = $null; name = $Name; status = 'failed'
    png = $null; bytes = $null; sha256 = $null; width = $null; height = $null
    capture_size = 'frozen'; frozen_size_capture = $true
    automation = 'UIA Invoke on history entry (interaction fallback; no SendInput)'
    interaction_target = $NameContains
    data_root = $null; data_root_proven = $null; exe_sha256 = $null; error = $null
}
$processId = $null
try {
    & "$PSScriptRoot\launch.ps1" -DataRoot $DataRoot -View $View -TimeoutSec $TimeoutSec -SettleMs $SettleMs -OutFile $launchFile -SkipBuild:$SkipBuild -RequireDataRoot
    $launched = Get-Content -LiteralPath $launchFile -Raw | ConvertFrom-Json
    $processId = [int]$launched.pid
    $result.data_root = $launched.data_root
    $result.data_root_proven = $launched.data_root_proven
    $result.exe_sha256 = $launched.exe_sha256
    $invokeOutput = & powershell.exe -NoProfile -File (Join-Path $PSScriptRoot 'uia-invoke.ps1') -ProcessId $processId -NameContains $NameContains
    $invokeExit = $LASTEXITCODE
    $invoked = $null
    if ($invokeOutput) { $invoked = ($invokeOutput | Out-String) | ConvertFrom-Json }
    if ($invokeExit -ne 0 -or -not $invoked.invoked) {
        throw "UI Automation could not activate the target (exit $invokeExit): $(($invokeOutput | Out-String).Trim())"
    }
    $result.interaction_target = $invoked.name
    Start-Sleep -Milliseconds 800
    & "$PSScriptRoot\screenshot.ps1" -ProcessId $processId -OutDir $outPath -Name $Name -TimeoutSec $TimeoutSec
    $shot = Get-Content -LiteralPath (Join-Path $outPath ("$Name.json")) -Raw | ConvertFrom-Json
    $result.status = 'captured'
    $result.png = $shot.png
    $result.bytes = $shot.bytes
    $result.sha256 = $shot.sha256
    $result.width = $shot.width
    $result.height = $shot.height
} catch {
    $result.error = $_.Exception.Message
    Write-Warning "[capture-detail] failed: $($_.Exception.Message)"
} finally {
    if ($null -ne $processId) {
        try { [void](Stop-AppByPid -ProcessId $processId) } catch { Write-Warning $_.Exception.Message }
    }
}

$manifestPath = Join-Path $outPath 'manifest.json'
$mergedViews = @([pscustomobject]$result)
if (Test-Path -LiteralPath $manifestPath) {
    $previous = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
    $mergedViews = @($previous.views)
    $mergedViews = @($mergedViews | Where-Object { $_.name -ne $result.name })
    $mergedViews += [pscustomobject]$result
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
        frozen_client_size = '760x560 client (776x599 outer in the frozen-size captures)'
        capture_size = 'frozen'
    }
    views        = $mergedViews
}
$manifest | ConvertTo-Json -Depth 7 | Set-Content -LiteralPath $manifestPath -Encoding utf8
[pscustomobject]$result | Format-List | Out-String | Write-Host
if ($result.status -ne 'captured') { exit 1 }
