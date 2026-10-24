<#
.SYNOPSIS
    Package 2 correctness cutover and regression gate runner.

.DESCRIPTION
    Executes the verified regression gate for Stet Package 2 across native host,
    UIA sidecar, and UI hotkey workspaces:
    1. Native workspace: cargo fmt, test, clippy, build (--offline --locked)
    2. UI hotkey workspace: cargo fmt, test, clippy, build (--offline --locked)
    3. Non-clipboard process/broker/protocol regressions and a separately bounded
       real interactive hotkey pump (RegisterHotKey + queued Busy/cancel):
       `stet-p0-native regress`
    4. Isolated native clipboard regressions in fresh private window stations:
       `stet-p0-native regress --isolated-clipboard`

    Invariants enforced:
    - Never uses SendInput or mutates interactive WinSta0 clipboard.
    - Interactive pump temporarily registers F9 (Ctrl+Alt+F8 fallback), Shift+F9
      and F10; all three roles must register or this mandatory check fails.
      Close active listeners/conflicting bindings and avoid these keys during it.
    - Private clipboard workers never attach to WinSta0; if a fresh private
      station is unavailable, exit NONZERO without an interactive fallback.
    - PS 5.1 compatible and handles paths with spaces.

.PARAMETER SkipLint
    Skip formatting and Clippy checks.

.PARAMETER SkipBuild
    Skip cargo build steps.

.PARAMETER Mode
    "both" (default) requires non-clipboard broker/protocol/interactive-pump checks
    and private clipboard cases. "broker" includes the pump but omits clipboard;
    "isolated" omits the pump and broker checks. Neither partial mode qualifies
    the full gate.

.PARAMETER Case
    Optional single private clipboard case to run; never selects the interactive
    pump. Use `stet-p0-native regress --case pump_queued_busy_cancel` for that.
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    [switch]$SkipLint,
    [switch]$SkipBuild,
    [ValidateSet("both", "broker", "isolated")]
    [string]$Mode = "both",
    [string]$Case = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
# Resolve canonical roots
if (Test-Path (Join-Path $ScriptDir "..\host\Cargo.toml")) {
    $P2NativeRoot = (Resolve-Path (Join-Path $ScriptDir "..")).Path
    $RepoRoot = (Resolve-Path (Join-Path $P2NativeRoot "..\..")).Path
} elseif (Test-Path (Join-Path $ScriptDir "..\spikes\p0-native\host\Cargo.toml")) {
    $RepoRoot = (Resolve-Path (Join-Path $ScriptDir "..")).Path
    $P2NativeRoot = (Resolve-Path (Join-Path $RepoRoot "spikes\p0-native")).Path
} else {
    throw "Cannot locate the native workspace from script path '$ScriptDir'."
}

$P2UiRoot = Join-Path $RepoRoot "spikes\p0-ui-hotkey"
if (-not (Test-Path (Join-Path $P2UiRoot "Cargo.toml"))) {
    throw "Required UI workspace is missing: '$P2UiRoot'."
}
if ($Case -ne "" -and $Mode -eq "broker") {
    throw "-Case requires -Mode isolated or both."
}

Write-Host "=== Stet Package 2 Correctness Regression Gate ===" -ForegroundColor Cyan
Write-Host "  Native Workspace : $P2NativeRoot"
Write-Host "  UI Workspace     : $P2UiRoot"
Write-Host "  Repository Root  : $RepoRoot"
Write-Host "  Execution Mode   : $Mode"

function Assert-StepSuccess($stepName) {
    if ($LASTEXITCODE -ne 0) {
        Write-Host "FAIL: $stepName failed with exit code $LASTEXITCODE." -ForegroundColor Red
        exit $LASTEXITCODE
    }
    Write-Host "PASS: $stepName" -ForegroundColor Green
}

# 1. Native workspace: cargo fmt check
if (-not $SkipLint) {
    Write-Host "`n[1/8] Native: checking cargo fmt..." -ForegroundColor Cyan
    Push-Location $P2NativeRoot
    try {
        & cargo fmt --all --check
        Assert-StepSuccess "native cargo fmt --check"
    } finally {
        Pop-Location
    }
} else {
    Write-Host "`n[1/8] Native: skipping cargo fmt (--SkipLint specified)." -ForegroundColor Yellow
}

# 2. Native workspace: unit tests
Write-Host "`n[2/8] Native: running workspace unit tests (--offline --locked)..." -ForegroundColor Cyan
Push-Location $P2NativeRoot
try {
    & cargo test --offline --locked --workspace
    Assert-StepSuccess "native cargo test --offline --locked --workspace"
} finally {
    Pop-Location
}

# 3. Native workspace: clippy
if (-not $SkipLint) {
    Write-Host "`n[3/8] Native: running cargo clippy..." -ForegroundColor Cyan
    Push-Location $P2NativeRoot
    try {
        & cargo clippy --offline --locked --workspace --all-targets -- -D warnings
        Assert-StepSuccess "native cargo clippy"
    } finally {
        Pop-Location
    }
} else {
    Write-Host "`n[3/8] Native: skipping cargo clippy (--SkipLint specified)." -ForegroundColor Yellow
}

# 4. Native workspace: build
if (-not $SkipBuild) {
    Write-Host "`n[4/8] Native: building workspace targets (--offline --locked)..." -ForegroundColor Cyan
    Push-Location $P2NativeRoot
    try {
        & cargo build --offline --locked --workspace --manifest-path (Join-Path $P2NativeRoot "Cargo.toml")
        Assert-StepSuccess "native cargo build --offline --locked --workspace"
    } finally {
        Pop-Location
    }
} else {
    Write-Host "`n[4/8] Native: skipping cargo build (--SkipBuild specified)." -ForegroundColor Yellow
}

# 5. UI workspace: fmt, test, clippy, build (if directory exists)
if (Test-Path (Join-Path $P2UiRoot "Cargo.toml")) {
    Write-Host "`n[5/8] UI: running unit tests and clippy..." -ForegroundColor Cyan
    Push-Location $P2UiRoot
    try {
        if (-not $SkipLint) {
            & cargo fmt --all --check
            Assert-StepSuccess "ui cargo fmt --check"
        }
        & cargo test --offline --locked
        Assert-StepSuccess "ui cargo test"
        if (-not $SkipLint) {
            & cargo clippy --offline --locked --all-targets -- -D warnings
            Assert-StepSuccess "ui cargo clippy"
        }
        if (-not $SkipBuild) {
            & cargo build --offline --locked
            Assert-StepSuccess "ui cargo build"
        }
    } finally {
        Pop-Location
    }
} else {
    throw "Required UI workspace is missing: '$P2UiRoot'."
}

$HostExe = Join-Path $P2NativeRoot "target\debug\stet-p0-native.exe"
if (-not (Test-Path $HostExe)) {
    Write-Host "ERROR: Host executable not found at `"$HostExe`"." -ForegroundColor Red
    exit 1
}

# 6. Non-clipboard process/broker checks and bounded interactive hotkey pump
if ($Mode -eq "both" -or $Mode -eq "broker") {
    Write-Host "`n[6/8] Executing broker/protocol suite and bounded interactive hotkey pump..." -ForegroundColor Cyan
    & "$HostExe" regress
    Assert-StepSuccess "stet-p0-native regress"
} else {
    Write-Host "`n[6/8] Skipping broker/protocol/pump checks (Mode=$Mode); partial gate only." -ForegroundColor Yellow
}

# 7. Private clipboard regressions; never includes the interactive pump
if ($Mode -eq "both" -or $Mode -eq "isolated") {
    Write-Host "`n[7/8] Executing isolated clipboard suite in private station..." -ForegroundColor Cyan
    $regressArgs = @("regress", "--isolated-clipboard")
    if ($Case -ne "") {
        $regressArgs += @("--case", $Case)
    }

    & "$HostExe" @regressArgs
    Assert-StepSuccess "stet-p0-native regress --isolated-clipboard"
} else {
    Write-Host "`n[7/8] Skipping isolated clipboard checks (Mode=$Mode)." -ForegroundColor Yellow
}

Write-Host "`n[8/8] Gate evaluation complete." -ForegroundColor Cyan

# Verdict reporting
$isPartial = $SkipLint -or $SkipBuild -or ($Mode -ne "both") -or ($Case -ne "")
if ($isPartial) {
    Write-Host "`n============================================================" -ForegroundColor Yellow
    Write-Host "SELECTED PACKAGE 2 CHECKS PASSED SUCCESSFULLY" -ForegroundColor Yellow
    Write-Host "  (Mode=$Mode, Case=$Case, SkipLint=$SkipLint, SkipBuild=$SkipBuild)" -ForegroundColor Yellow
    Write-Host "============================================================" -ForegroundColor Yellow
} else {
    Write-Host "`n============================================================" -ForegroundColor Green
    Write-Host "ALL PACKAGE 2 REGRESSION GATES PASSED SUCCESSFULLY" -ForegroundColor Green
    Write-Host "============================================================" -ForegroundColor Green
}
exit 0
