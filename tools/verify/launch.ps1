# launch.ps1 - build and launch the Stet V2 desktop app for verification.
#
#   .\launch.ps1                         # build + launch Review, dev data root
#   .\launch.ps1 -View history           # launch with the History view selected
#   .\launch.ps1 -DataRoot .runtime/verify/data/seeded -View settings.writing
#   .\launch.ps1 -SkipBuild              # reuse the current release binary
#
# The script starts the app, waits for its main window, and prints a JSON object
# {pid, hwnd, title, width, height, ...} for the caller (screenshot.ps1 /
# capture-views.ps1). It does NOT stop the app: the caller owns that, and every
# caller in this harness stops the exact pid it launched. On any failure the
# process this script started is stopped before the error is rethrown.
#
# View selection uses the verification contract (UI-CONTRACT.md section 15):
#   STET_VERIFY=1  STET_DATA_ROOT=<dir>  STET_VERIFY_VIEW=<view>
# Those overrides are only honoured by builds that implement that section; older
# builds ignore them and the window shows the default Review view. That is
# reported, not assumed: the caller compares the captured pixels with the view
# it asked for.

[CmdletBinding()]
param(
    [string]$Exe = 'target/release/stet-v2-desktop.exe',
    [switch]$SkipBuild,
    [string]$DataRoot = '.runtime/verify/data/default',
    [string]$View,
    [int]$TimeoutSec = 60,
    [int]$SettleMs = 1500,
    [string]$OutFile = '.runtime/verify/launch.json',
    # The host's verification hook logs one stderr line naming the effective
    # overrides. Redirect it so a launch record can show it arrived.
    [string]$StderrFile = '',
    # Integrity guard: prove this build honoured STET_DATA_ROOT by requiring it
    # to create/update its settings document inside the requested root. Use it
    # with a FRESH root for a one-time hook proof; a build that ignores the
    # override would otherwise capture the dev profile and look like a pass.
    [switch]$RequireDataRoot
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\window.ps1"

$root = Get-WorkspaceRoot
$exePath = Resolve-VerifyPath $Exe
if (-not (Test-Path -LiteralPath $exePath -PathType Leaf)) {
    throw "Desktop executable not found: $exePath (build it or pass -Exe)."
}
$dataRootPath = Resolve-VerifyPath $DataRoot
New-Item -ItemType Directory -Force -Path $dataRootPath | Out-Null
$outPath = Resolve-VerifyPath $OutFile
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $outPath) | Out-Null

Assert-InteractiveDesktop

$configPath = Join-Path $dataRootPath 'config.v2.json'
$configBefore = Test-Path -LiteralPath $configPath

if (-not $SkipBuild) {
    Write-Host "[launch] cargo build --release -p stet-v2-desktop --locked"
    Push-Location $root
    try {
        $buildOutput = & cargo build --release -p stet-v2-desktop --locked 2>&1
        $buildExit = $LASTEXITCODE
    } finally {
        Pop-Location
    }
    if ($buildExit -ne 0) {
        $tail = ($buildOutput | Select-Object -Last 20 | Out-String).Trim()
        throw ("Release build failed (exit $buildExit). No app was launched. Tail: " + [Environment]::NewLine + $tail)
    }
    if (-not (Test-Path -LiteralPath $exePath -PathType Leaf)) {
        throw "Build reported success but $exePath does not exist."
    }
}

# Hand the verification contract to the child only. Save/restore so one launch
# in this shell cannot leak its view into the next.
$saved = @{}
foreach ($name in 'STET_VERIFY', 'STET_DATA_ROOT', 'STET_VERIFY_VIEW') {
    $saved[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
}
$env:STET_VERIFY = '1'
$env:STET_DATA_ROOT = $dataRootPath
if ([string]::IsNullOrWhiteSpace($View)) {
    Remove-Item Env:STET_VERIFY_VIEW -ErrorAction SilentlyContinue
} else {
    $env:STET_VERIFY_VIEW = $View
}

if ([string]::IsNullOrWhiteSpace($StderrFile)) {
    $StderrFile = Join-Path (Split-Path -Parent $outPath) 'launch.stderr.log'
}
$stderrPath = Resolve-VerifyPath $StderrFile
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $stderrPath) | Out-Null
$stdoutPath = [System.IO.Path]::ChangeExtension($stderrPath, '.stdout.log')

$process = $null
try {
    $process = Start-Process -FilePath $exePath -WorkingDirectory $root -PassThru -RedirectStandardError $stderrPath -RedirectStandardOutput $stdoutPath
} finally {
    foreach ($name in $saved.Keys) {
        if ($null -eq $saved[$name]) {
            Remove-Item "Env:$name" -ErrorAction SilentlyContinue
        } else {
            Set-Item "Env:$name" $saved[$name]
        }
    }
}
Write-Host "[launch] pid=$($process.Id) exe=$exePath view=$View dataRoot=$dataRootPath"

try {
    $hwnd = Wait-MainWindow -Process $process -TimeoutSec $TimeoutSec
    Start-Sleep -Milliseconds $SettleMs
    $configAfter = Test-Path -LiteralPath $configPath
    if ($RequireDataRoot -and -not $configAfter) {
        throw "STET_DATA_ROOT was not honoured: the app did not create its settings document under $dataRootPath. Refusing this capture rather than accepting a screenshot of another profile."
    }
    $info = Get-WindowInfo -Handle $hwnd
    $exeHash = (Get-FileHash -LiteralPath $exePath -Algorithm SHA256).Hash.ToLowerInvariant()
    $record = [pscustomobject]@{
        pid         = $process.Id
        hwnd        = [int64]$hwnd
        title       = $info.title
        left        = $info.left
        top         = $info.top
        right       = $info.right
        bottom      = $info.bottom
        width       = $info.width
        height      = $info.height
        visible     = $info.visible
        view        = $View
        data_root   = $dataRootPath
        data_root_config_before = $configBefore
        data_root_config_after  = $configAfter
        # Only a fresh-root launch that asked for the proof can claim the
        # override was honoured; a seeded root that already has a document
        # proves nothing either way, so the field stays null (unknown).
        data_root_proven = if ($RequireDataRoot) { $configAfter } else { $null }
        stderr_log           = $stderrPath
        stderr_tail          = @(if (Test-Path -LiteralPath $stderrPath) { Get-Content -LiteralPath $stderrPath -ErrorAction SilentlyContinue }) -join ' | '
        exe         = $exePath
        exe_sha256  = $exeHash
        launched_at = (Get-Date).ToString('o')
    }
    $record | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $outPath -Encoding utf8
    Write-Host "[launch] window '$($info.title)' $($info.width)x$($info.height) -> $outPath"
    $record | ConvertTo-Json -Depth 4
} catch {
    if ($null -ne $process -and -not $process.HasExited) {
        [void](Stop-LaunchedApp -Process $process)
    }
    throw
}
