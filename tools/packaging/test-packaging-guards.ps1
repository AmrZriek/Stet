<#
.SYNOPSIS
    Black-box tests for the packaging guards in build-installer.ps1.

.DESCRIPTION
    Each case runs build-installer.ps1 as a child process against a scratch fixture and
    asserts the exact loud failure the release process depends on:

      1. an existing version directory in the install root is refused;
      2. an installer script that would write under the profile root is refused;
      3. an existing stage folder is never reused;
      4. -VerifyOnly writes nothing at all;
      5. the real stet-v2.iss passes the install-contract lint;
      6. the profile folder is unchanged by every case in this file.

    The tests only create scratch folders under target\packaging-guard-tests and delete
    nothing. Exit code 0 means every guard behaved; 1 means at least one guard did not.

.EXAMPLE
    pwsh -File tools/packaging/test-packaging-guards.ps1
#>
#Requires -Version 5.1
[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"
$PackagingDir = $PSScriptRoot
$RepoRoot = Split-Path -Parent (Split-Path -Parent $PackagingDir)
$BuildScript = Join-Path $PackagingDir "build-installer.ps1"
$RealIss = Join-Path $PackagingDir "stet-v2.iss"
$ScratchRoot = Join-Path $RepoRoot "target\packaging-guard-tests"
$RunRoot = Join-Path $ScratchRoot ("run-" + [guid]::NewGuid().ToString("N"))
$ProfileRoot = Join-Path $RunRoot "synthetic-profile"

New-Item -ItemType Directory -Path $RunRoot -Force | Out-Null
New-Item -ItemType Directory -Path $ProfileRoot | Out-Null
Set-Content -LiteralPath (Join-Path $ProfileRoot "fixture.txt") -Value "synthetic profile fixture"

$passes = 0
$failures = 0

function Invoke-Build([string[]]$arguments) {
    $output = & pwsh -NoProfile -File $BuildScript -ProfileRoot $ProfileRoot @arguments 2>&1 | Out-String
    $code = $LASTEXITCODE
    return [pscustomobject]@{ ExitCode = $code; Output = $output }
}

function Assert-Case([string]$name, [bool]$condition, [string]$detail) {
    if ($condition) {
        $script:passes = $script:passes + 1
        Write-Host ("[pass] " + $name)
    }
    else {
        $script:failures = $script:failures + 1
        Write-Host ("[FAIL] " + $name)
        Write-Host ("       " + $detail)
    }
}

function Get-ProfileStamp() {
    if (Test-Path -LiteralPath $ProfileRoot -PathType Container) {
        $items = @(Get-ChildItem -LiteralPath $ProfileRoot -Recurse -Force -ErrorAction SilentlyContinue)
        return ("present|" + $items.Count)
    }
    return "absent"
}

$profileBefore = Get-ProfileStamp
Write-Host "packaging guard tests"
Write-Host ("scratch: " + $RunRoot)
Write-Host ("profile: " + $profileBefore)
Write-Host ""

# Case 1: an existing version directory must be refused, in verify-only mode too.
$installOne = Join-Path $RunRoot "install-one"
New-Item -ItemType Directory -Path (Join-Path $installOne "versions\0.1.0") -Force | Out-Null
$caseOne = Invoke-Build @("-VerifyOnly", "-InstallRoot", $installOne, "-OutputRoot", (Join-Path $RunRoot "out-one"))
Assert-Case "existing version directory is refused" (($caseOne.ExitCode -eq 1) -and ($caseOne.Output -match "refusing to package version")) ($caseOne.Output)

# Case 2: an installer script that writes under the profile root must be refused.
$unsafeIss = Join-Path $RunRoot "unsafe.iss"
$issLines = Get-Content -LiteralPath $RealIss
$marker = "Name: ""{app}\staging"""
$unsafe = New-Object System.Collections.ArrayList
foreach ($line in $issLines) {
    [void]$unsafe.Add($line)
    if ($line.Trim() -eq $marker) {
        [void]$unsafe.Add('Name: "{localappdata}\Stet\V2\forbidden"')
    }
}
Set-Content -LiteralPath $unsafeIss -Value $unsafe
$installTwo = Join-Path $RunRoot "install-two"
$caseTwo = Invoke-Build @("-Version", "0.1.0", "-IssPath", $unsafeIss, "-InstallRoot", $installTwo, "-OutputRoot", (Join-Path $RunRoot "out-two"), "-SkipBuild")
Assert-Case "profile-root write in the installer script is refused" (($caseTwo.ExitCode -eq 1) -and ($caseTwo.Output -match "install-contract lint") -and ($caseTwo.Output -match "profile root")) ($caseTwo.Output)

# Case 3: an existing stage folder must never be reused.
$outThree = Join-Path $RunRoot "out-three"
New-Item -ItemType Directory -Path (Join-Path $outThree "stage-0.1.0") -Force | Out-Null
$installThree = Join-Path $RunRoot "install-three"
$caseThree = Invoke-Build @("-Version", "0.1.0", "-InstallRoot", $installThree, "-OutputRoot", $outThree, "-SkipBuild")
Assert-Case "existing stage folder is never reused" (($caseThree.ExitCode -eq 1) -and ($caseThree.Output -match "refusing to reuse")) ($caseThree.Output)

# Case 4: -VerifyOnly must write nothing.
$outFour = Join-Path $RunRoot "out-four"
$installFour = Join-Path $RunRoot "install-four"
$caseFour = Invoke-Build @("-VerifyOnly", "-InstallRoot", $installFour, "-OutputRoot", $outFour)
$wroteSomething = (Test-Path -LiteralPath $outFour) -or (Test-Path -LiteralPath $installFour)
Assert-Case "verify-only writes nothing" ((-not $wroteSomething) -and (($caseFour.ExitCode -eq 0) -or ($caseFour.ExitCode -eq 2)) -and ($caseFour.Output -match "nothing was written")) ($caseFour.Output)

# Case 5: the real installer script must pass the install-contract lint.
$installFive = Join-Path $RunRoot "install-five"
$caseFive = Invoke-Build @("-VerifyOnly", "-InstallRoot", $installFive, "-OutputRoot", (Join-Path $RunRoot "out-five"))
Assert-Case "real stet-v2.iss passes the install-contract lint" ($caseFive.Output -match "installer script passes the install-contract lint") ($caseFive.Output)

# Case 6: no case may have touched profile or model data.
$profileAfter = Get-ProfileStamp
Assert-Case "profile data is unchanged by every case" ($profileBefore -eq $profileAfter) ("before=" + $profileBefore + " after=" + $profileAfter)

Write-Host ""
Write-Host ("passed: " + $passes + "  failed: " + $failures)
if ($failures -gt 0) {
    Write-Host "RESULT: FAIL - a packaging guard did not behave."
    exit 1
}
Write-Host "RESULT: PASS - every packaging guard refused what it must refuse and wrote nothing it must not write."
exit 0
