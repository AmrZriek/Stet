<#
.SYNOPSIS
    Automated scenario runner for the Stet Package 2 native feasibility probe.

.DESCRIPTION
    Runs the automated test scenarios (A1-A23) for stet-p0-native.
    Optionally builds the package-2 workspace crates, passes scenario filters,
    invokes stet-p0-native with the explicit --live flag, and displays summary
    results and verdicts.

    A9 (focus-lost) needs a window that denies the probe's single documented
    `SetForegroundWindow` restore. That is mutually exclusive with the rows whose
    fixture must reach the foreground, because the probe and its fixture inherit
    foreground rights from the same parent: when the fixture can foreground
    itself, the probe's restore can too. A9 therefore reports
    `unverified(focus_lost-restore-succeeded)` in a normal run and passes when
    another window holds the foreground lock (observed with a UWP Settings
    window in front). That is an honest result, never a forced pass.

.PARAMETER Build
    If specified, runs `cargo build --offline --locked --workspace` in spikes/p0-native before running tests.

.PARAMETER Filter
    List of scenario names to run (e.g. "success-verified", "A1", "hung-broker"). If omitted or empty, runs all scenarios.

.PARAMETER EvidenceRoot
    Directory where evidence run folders should be written. Defaults to spikes/p0-native/evidence.

.PARAMETER TimeoutMs
    Optional timeout in milliseconds passed to stet-p0-native.

.EXAMPLE
    .\p2-automated.ps1 -Build
    .\p2-automated.ps1 -Filter "success-verified", "password" -EvidenceRoot "D:\evidence"
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    [switch]$Build,

    [string[]]$Filter = @(),

    [string]$EvidenceRoot,

    [int]$TimeoutMs = 0
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$ToolsDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$P2Root = Split-Path -Parent $ToolsDir

if (-not $EvidenceRoot) {
    $EvidenceRoot = Join-Path $P2Root "evidence"
}

if ($Build) {
    Write-Host "[p2-automated] Building Package 2 workspace (--offline --locked)..." -ForegroundColor Cyan
    Push-Location $P2Root
    try {
        & cargo build --offline --locked --workspace
        if ($LASTEXITCODE -ne 0) {
            throw "Cargo workspace build failed with exit code $LASTEXITCODE"
        }
    }
    finally {
        Pop-Location
    }
}

$HostExe = Join-Path $P2Root "target\debug\stet-p0-native.exe"
if (-not (Test-Path -Path $HostExe -PathType Leaf)) {
    # Check if target is at workspace root instead
    $WorkspaceRoot = Split-Path -Parent (Split-Path -Parent $P2Root)
    $AltHostExe = Join-Path $WorkspaceRoot "target\debug\stet-p0-native.exe"
    if (Test-Path -Path $AltHostExe -PathType Leaf) {
        $HostExe = $AltHostExe
    }
    else {
        Write-Error "[p2-automated] Missing required executable: $HostExe`nPlease build the project first with -Build or run 'cargo build -p stet-p0-native-host'."
        exit 1
    }
}

# Ensure Evidence directory exists
if (-not (Test-Path -Path $EvidenceRoot -PathType Container)) {
    New-Item -Path $EvidenceRoot -ItemType Directory -Force | Out-Null
}

$ScenariosToRun = @()
if ($Filter -and $Filter.Count -gt 0) {
    $ScenariosToRun = $Filter
}

$TotalFailures = 0
$TotalRuns = 0

# A path with a space (this repository's own root has one) would otherwise be
# split into several arguments and be rejected as a stray positional, so every
# argument is quoted before the list is joined into a command line.
function Format-Arg([string]$value) {
    if ($value -match '[\s"]') {
        return '"' + ($value -replace '"', '\"') + '"'
    }
    return $value
}

function Join-ArgLine([string[]]$values) {
    return (($values | ForEach-Object { Format-Arg $_ }) -join ' ')
}


Write-Host "=== Stet Package 2 Automated Scenario Runner ===" -ForegroundColor Green
Write-Host "Host executable: $HostExe"
Write-Host "Evidence root:   $EvidenceRoot"

if ($ScenariosToRun.Count -eq 0) {
    # Run all automated scenarios
    $ArgsList = @("scenarios", "run-all", "--live", "--evidence-dir", $EvidenceRoot)
    if ($TimeoutMs -gt 0) {
        $ArgsList += @("--timeout-ms", $TimeoutMs.ToString())
    }

    Write-Host "`n[p2-automated] Executing: $HostExe $($ArgsList -join ' ')" -ForegroundColor Yellow
    
    $OutputBuffer = [System.Collections.Generic.List[string]]::new()
    $ProcStartInfo = New-Object System.Diagnostics.ProcessStartInfo
    $ProcStartInfo.FileName = $HostExe
    $ProcStartInfo.Arguments = Join-ArgLine $ArgsList
    $ProcStartInfo.RedirectStandardOutput = $true
    $ProcStartInfo.RedirectStandardError = $true
    $ProcStartInfo.UseShellExecute = $false
    $ProcStartInfo.CreateNoWindow = $true

    $Proc = New-Object System.Diagnostics.Process
    $Proc.StartInfo = $ProcStartInfo

    $OutputHandler = {
        param($sender, $e)
        if ($null -ne $e.Data) {
            $OutputBuffer.Add($e.Data)
            [Console]::WriteLine($e.Data)
        }
    }
    Register-ObjectEvent -InputObject $Proc -EventName "OutputDataReceived" -Action $OutputHandler | Out-Null
    Register-ObjectEvent -InputObject $Proc -EventName "ErrorDataReceived" -Action $OutputHandler | Out-Null

    $Proc.Start() | Out-Null
    $Proc.BeginOutputReadLine()
    $Proc.BeginErrorReadLine()
    $Proc.WaitForExit()

    $ExitCode = $Proc.ExitCode

    if ($ExitCode -ne 0) {
        Write-Host "`n[p2-automated] Run failed with exit code: $ExitCode" -ForegroundColor Red
        Write-Host "[p2-automated] Last 10 lines of output:" -ForegroundColor Magenta
        $StartIdx = [Math]::Max(0, $OutputBuffer.Count - 10)
        for ($i = $StartIdx; $i -lt $OutputBuffer.Count; $i++) {
            Write-Host "  $($OutputBuffer[$i])"
        }
        exit $ExitCode
    }
}
else {
    # Run each filtered scenario individually
    foreach ($Scenario in $ScenariosToRun) {
        $ArgsList = @("scenarios", "run", $Scenario, "--live", "--evidence-dir", $EvidenceRoot)
        if ($TimeoutMs -gt 0) {
            $ArgsList += @("--timeout-ms", $TimeoutMs.ToString())
        }

        Write-Host "`n[p2-automated] Executing: $HostExe $($ArgsList -join ' ')" -ForegroundColor Yellow
        
        $OutputBuffer = [System.Collections.Generic.List[string]]::new()
        $ProcStartInfo = New-Object System.Diagnostics.ProcessStartInfo
        $ProcStartInfo.FileName = $HostExe
        $ProcStartInfo.Arguments = Join-ArgLine $ArgsList
        $ProcStartInfo.RedirectStandardOutput = $true
        $ProcStartInfo.RedirectStandardError = $true
        $ProcStartInfo.UseShellExecute = $false
        $ProcStartInfo.CreateNoWindow = $true

        $Proc = New-Object System.Diagnostics.Process
        $Proc.StartInfo = $ProcStartInfo

        $OutputHandler = {
            param($sender, $e)
            if ($null -ne $e.Data) {
                $OutputBuffer.Add($e.Data)
                [Console]::WriteLine($e.Data)
            }
        }
        Register-ObjectEvent -InputObject $Proc -EventName "OutputDataReceived" -Action $OutputHandler | Out-Null
        Register-ObjectEvent -InputObject $Proc -EventName "ErrorDataReceived" -Action $OutputHandler | Out-Null

        $Proc.Start() | Out-Null
        $Proc.BeginOutputReadLine()
        $Proc.BeginErrorReadLine()
        $Proc.WaitForExit()

        $ExitCode = $Proc.ExitCode
        $TotalRuns++

        if ($ExitCode -ne 0) {
            $TotalFailures++
            Write-Host "[p2-automated] Scenario $Scenario failed with exit code: $ExitCode" -ForegroundColor Red
            Write-Host "[p2-automated] Last 10 lines of output:" -ForegroundColor Magenta
            $StartIdx = [Math]::Max(0, $OutputBuffer.Count - 10)
            for ($i = $StartIdx; $i -lt $OutputBuffer.Count; $i++) {
                Write-Host "  $($OutputBuffer[$i])"
            }
        }
    }
}

# Scan EvidenceRoot for recent summary.json files to print parsed verdicts
Write-Host "`n=== Scenario Verdict Summaries ===" -ForegroundColor Green
$SummaryFiles = Get-ChildItem -Path $EvidenceRoot -Filter "summary.json" -Recurse -File | Sort-Object LastWriteTime -Descending

if ($SummaryFiles.Count -eq 0) {
    Write-Host "No summary.json files found in $EvidenceRoot" -ForegroundColor Yellow
}
else {
    $Count = 0
    foreach ($File in $SummaryFiles) {
        if ($ScenariosToRun.Count -gt 0 -and $Count -ge $ScenariosToRun.Count) {
            break
        }
        try {
            $Content = Get-Content -Path $File.FullName -Raw | ConvertFrom-Json
            $VerdictColor = "Green"
            if ($Content.verdict -eq "fail") {
                $VerdictColor = "Red"
            }
            elseif ($Content.verdict -eq "unverified") {
                $VerdictColor = "Yellow"
            }

            Write-Host ("  Scenario: {0,-25} Verdict: {1,-10} Expected: {2,-20} Observed: {3}" -f $Content.scenario, $Content.verdict, $Content.expected, $Content.observed) -ForegroundColor $VerdictColor
            Write-Host ("    Evidence: {0}" -f $File.DirectoryName) -ForegroundColor Gray
            $Count++
        }
        catch {
            Write-Warning "Could not parse JSON in $($File.FullName): $_"
        }
    }
}

if ($TotalFailures -gt 0) {
    Write-Host "`n[p2-automated] Finished with $TotalFailures failed scenario(s)." -ForegroundColor Red
    exit 1
}

Write-Host "`n[p2-automated] All executed scenarios completed." -ForegroundColor Green
exit 0
