# check-hook.ps1 - prove the section-15 verification overrides behave as contracted.
#
#   .\check-hook.ps1 [-SkipBuild]
#
# Two independent checks, each with a FRESH data root:
#   POSITIVE: STET_VERIFY=1 + STET_DATA_ROOT=<fresh> must create the settings
#             document inside <fresh> (proves the override is honoured).
#   NEGATIVE: STET_DATA_ROOT=<fresh> WITHOUT STET_VERIFY must NOT create it
#             (proves the override is verification-only, contract section 15).
# Exit 0 only when both hold. A violation is reported as a finding, never
# worked around. Roots live under .runtime/verify/data/hook-*; only the pids
# this script launches are stopped.

[CmdletBinding()]
param([switch]$SkipBuild)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\window.ps1"

Assert-InteractiveDesktop
$workspace = Get-WorkspaceRoot
$exePath = Join-Path $workspace 'target/release/stet-v2-desktop.exe'
if (-not (Test-Path -LiteralPath $exePath -PathType Leaf)) {
    throw "Desktop executable not found: $exePath"
}
$stamp = (Get-Date).ToString('yyyyMMdd-HHmmss')
$dataBase = Join-Path $workspace '.runtime/verify/data'
$positiveRoot = Join-Path $dataBase ("hook-positive-" + $stamp)
$negativeRoot = Join-Path $dataBase ("hook-negative-" + $stamp)
$negativeLocal = Join-Path $dataBase ("hook-negative-local-" + $stamp)
New-Item -ItemType Directory -Force -Path $positiveRoot, $negativeRoot | Out-Null
$launchFile = Join-Path $workspace ".runtime/verify/hook-$stamp.json"
$exeHash = (Get-FileHash -LiteralPath $exePath -Algorithm SHA256).Hash.ToLowerInvariant()

$result = [ordered]@{
    exe              = $exePath
    exe_sha256       = $exeHash
    positive_root    = $positiveRoot
    negative_root    = $negativeRoot
    positive         = $null
    negative         = $null
    verdict          = 'failed'
    finding          = $null
}

# POSITIVE: use the harness launcher, which sets STET_VERIFY=1 and the data root.
$positivePid = $null
try {
    $launchArgs = @{
        DataRoot        = $positiveRoot
        TimeoutSec      = 60
        SettleMs        = 1500
        OutFile         = $launchFile
        RequireDataRoot = $true
        SkipBuild       = [bool]$SkipBuild
    }
    & "$PSScriptRoot\launch.ps1" @launchArgs | Out-Null
    $launched = Get-Content -LiteralPath $launchFile -Raw | ConvertFrom-Json
    $positivePid = [int]$launched.pid
    $result.positive = [pscustomobject]@{
        error                   = $null
        pid                     = $positivePid
        config_created          = (Test-Path -LiteralPath (Join-Path $positiveRoot 'config.v2.json'))
        data_root_config_before = $launched.data_root_config_before
        data_root_config_after  = $launched.data_root_config_after
    }
} catch {
    $result.positive = [pscustomobject]@{ error = $_.Exception.Message }
    $result.finding = "positive check failed: $($_.Exception.Message)"
} finally {
    if ($null -ne $positivePid) {
        try { [void](Stop-AppByPid -ProcessId $positivePid) } catch { Write-Warning $_.Exception.Message }
    }
}

# NEGATIVE: the verification override is refused, but the production fallback
# is sandboxed too. Never discover/create the owner's actual release profile.
$negativePid = $null
$savedVerify = [Environment]::GetEnvironmentVariable('STET_VERIFY', 'Process')
$savedRoot = [Environment]::GetEnvironmentVariable('STET_DATA_ROOT', 'Process')
$savedView = [Environment]::GetEnvironmentVariable('STET_VERIFY_VIEW', 'Process')
$savedLocal = [Environment]::GetEnvironmentVariable('LOCALAPPDATA', 'Process')
try {
    Remove-Item Env:STET_VERIFY -ErrorAction SilentlyContinue
    Remove-Item Env:STET_VERIFY_VIEW -ErrorAction SilentlyContinue
    $env:STET_DATA_ROOT = $negativeRoot
    $env:LOCALAPPDATA = $negativeLocal
    $process = Start-Process -FilePath $exePath -WorkingDirectory $workspace -PassThru
    $negativePid = $process.Id
    $null = Wait-MainWindow -Process $process -TimeoutSec 60
    Start-Sleep -Milliseconds 1500
    $negativeConfig = Join-Path $negativeRoot 'config.v2.json'
    $fallbackConfig = Join-Path $negativeLocal 'Stet/V2/config.v2.json'
    $result.negative = [pscustomobject]@{
        error                = $null
        pid                  = $negativePid
        override_root_config = (Test-Path -LiteralPath $negativeConfig)
        sandbox_fallback_config = (Test-Path -LiteralPath $fallbackConfig)
    }
} catch {
    $result.negative = [pscustomobject]@{ error = $_.Exception.Message }
    if (-not $result.finding) { $result.finding = "negative check failed: $($_.Exception.Message)" }
} finally {
    foreach ($name in @('STET_VERIFY', 'STET_DATA_ROOT', 'STET_VERIFY_VIEW')) {
        $saved = [Environment]::GetEnvironmentVariable($name, 'Process')
        Remove-Item "Env:$name" -ErrorAction SilentlyContinue
    }
    if ($null -ne $savedVerify) { $env:STET_VERIFY = $savedVerify }
    if ($null -ne $savedRoot) { $env:STET_DATA_ROOT = $savedRoot }
    if ($null -ne $savedView) { $env:STET_VERIFY_VIEW = $savedView }
    [Environment]::SetEnvironmentVariable('LOCALAPPDATA', $savedLocal, 'Process')
    if ($null -ne $negativePid) {
        try { [void](Stop-AppByPid -ProcessId $negativePid) } catch { Write-Warning $_.Exception.Message }
    }
}

$positiveOk = $result.positive -and $null -eq $result.positive.error -and $result.positive.config_created
$negativeOk = $result.negative -and $null -eq $result.negative.error -and -not $result.negative.override_root_config -and $result.negative.sandbox_fallback_config
if ($positiveOk -and $negativeOk) {
    $result.verdict = 'passed'
} elseif ($positiveOk -and $result.negative -and $result.negative.override_root_config) {
    $result.verdict = 'failed'
    $result.finding = 'STET_DATA_ROOT is honoured without STET_VERIFY=1; the override is not verification-only (contract section 15).'
} else {
    $result.verdict = 'failed'
    if (-not $result.finding) { $result.finding = 'override behaviour did not match the contract.' }
}
$reportPath = Join-Path $workspace ".runtime/verify/hook-check-$stamp.json"
$result | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $reportPath -Encoding utf8
Write-Host "[hook] verdict=$($result.verdict) report=$reportPath"
$result | ConvertTo-Json -Depth 6
if (-not ($positiveOk -and $negativeOk)) { exit 1 }
