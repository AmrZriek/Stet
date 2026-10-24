<#
.SYNOPSIS
    Root wrapper for Package 2 correctness cutover and regression gate runner.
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

$ToolsDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$RepoRoot = Split-Path -Parent $ToolsDir
$TargetScript = Join-Path $RepoRoot "spikes\p0-native\tools\p2-regression.ps1"

if (-not (Test-Path $TargetScript)) {
    Write-Host "ERROR: Target script not found at '$TargetScript'." -ForegroundColor Red
    exit 1
}

$boundParams = @{}
if ($PSBoundParameters.ContainsKey('SkipLint')) { $boundParams['SkipLint'] = $SkipLint }
if ($PSBoundParameters.ContainsKey('SkipBuild')) { $boundParams['SkipBuild'] = $SkipBuild }
if ($PSBoundParameters.ContainsKey('Mode')) { $boundParams['Mode'] = $Mode }
if ($PSBoundParameters.ContainsKey('Case')) { $boundParams['Case'] = $Case }

& $TargetScript @boundParams
exit $LASTEXITCODE
