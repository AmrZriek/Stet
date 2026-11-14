<#
.SYNOPSIS
    Black-box tests for the packaging guards in build-installer.ps1.

.DESCRIPTION
    Each case runs build-installer.ps1 as a child process against a scratch fixture and
    asserts the exact loud failure the release process depends on:

      1. an existing version directory in the install root is refused;
      2. an installer script that would write under the profile root is refused;
      3. an existing stage folder is never reused;
      4. -VerifyOnly writes nothing at all and runs the read-only notice check;
      5. the real stet-v2.iss passes the install-contract lint;
      6. a notice-scanner failure or missing Python refuses before archive/setup;
      7. an actual -SkipBuild staging exercise bundles the notices when the
         existing release binaries and ISCC are present (packaging exercise only;
         those binaries may predate current source);
      8. the profile folder is unchanged by every case in this file.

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
$AppVersion = [string](Get-Content -LiteralPath (Join-Path $RepoRoot "crates/stet-desktop/tauri.conf.json") -Raw | ConvertFrom-Json).version
if ($AppVersion -notmatch "^\d+\.\d+\.\d+$") { throw "Invalid application version for packaging fixtures" }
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
New-Item -ItemType Directory -Path (Join-Path $installOne "versions\$AppVersion") -Force | Out-Null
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
$caseTwo = Invoke-Build @("-Version", $AppVersion, "-IssPath", $unsafeIss, "-InstallRoot", $installTwo, "-OutputRoot", (Join-Path $RunRoot "out-two"), "-SkipBuild")
Assert-Case "profile-root write in the installer script is refused" (($caseTwo.ExitCode -eq 1) -and ($caseTwo.Output -match "install-contract lint") -and ($caseTwo.Output -match "profile root")) ($caseTwo.Output)

# Case 3: an existing stage folder must never be reused.
$outThree = Join-Path $RunRoot "out-three"
New-Item -ItemType Directory -Path (Join-Path $outThree "stage-$AppVersion") -Force | Out-Null
$installThree = Join-Path $RunRoot "install-three"
$caseThree = Invoke-Build @("-Version", $AppVersion, "-InstallRoot", $installThree, "-OutputRoot", $outThree, "-SkipBuild")
Assert-Case "existing stage folder is never reused" (($caseThree.ExitCode -eq 1) -and ($caseThree.Output -match "refusing to reuse")) ($caseThree.Output)

# Case 4: -VerifyOnly must write nothing.
$outFour = Join-Path $RunRoot "out-four"
$installFour = Join-Path $RunRoot "install-four"
$caseFour = Invoke-Build @("-VerifyOnly", "-InstallRoot", $installFour, "-OutputRoot", $outFour)
$wroteSomething = (Test-Path -LiteralPath $outFour) -or (Test-Path -LiteralPath $installFour)
Assert-Case "verify-only writes nothing and runs the read-only notice check" ((-not $wroteSomething) -and (($caseFour.ExitCode -eq 0) -or ($caseFour.ExitCode -eq 2)) -and ($caseFour.Output -match "nothing was written") -and ($caseFour.Output -match "dependency notices verified read-only")) ($caseFour.Output)

# Case 5: the real installer script must pass the install-contract lint.
$installFive = Join-Path $RunRoot "install-five"
$caseFive = Invoke-Build @("-VerifyOnly", "-InstallRoot", $installFive, "-OutputRoot", (Join-Path $RunRoot "out-five"))
Assert-Case "real stet-v2.iss passes the install-contract lint" ($caseFive.Output -match "installer script passes the install-contract lint") ($caseFive.Output)

# Case 6: a notice-scanner failure must refuse before archive or installer.
$fakePython = Join-Path $RunRoot "fake-python.cmd"
Set-Content -LiteralPath $fakePython -Value "@echo off`r`nexit /b 2`r`n"
$outBlocked = Join-Path $RunRoot "out-blocked"
$installBlocked = Join-Path $RunRoot "install-blocked"
$caseBlocked = Invoke-Build @("-Version", $AppVersion, "-SkipBuild", "-PythonPath", $fakePython, "-InstallRoot", $installBlocked, "-OutputRoot", $outBlocked)
$blockedWroteNothing = (-not (Test-Path -LiteralPath $outBlocked)) -and (-not (Test-Path -LiteralPath $installBlocked))
Assert-Case "notice scanner failure refuses before archive/setup" (($caseBlocked.ExitCode -eq 1) -and ($caseBlocked.Output -match "dependency notice check failed") -and ($caseBlocked.Output -match "refusing to build an archive or installer") -and $blockedWroteNothing) ($caseBlocked.Output)

# Case 7: a missing Python executable must fail closed, not skip notices.
$missingPython = Join-Path $RunRoot "missing-python.exe"
$outMissing = Join-Path $RunRoot "out-missing-tool"
$installMissing = Join-Path $RunRoot "install-missing-tool"
$caseMissing = Invoke-Build @("-Version", $AppVersion, "-SkipBuild", "-PythonPath", $missingPython, "-InstallRoot", $installMissing, "-OutputRoot", $outMissing)
$missingWroteNothing = (-not (Test-Path -LiteralPath $outMissing)) -and (-not (Test-Path -LiteralPath $installMissing))
Assert-Case "missing Python fails closed before archive/setup" (($caseMissing.ExitCode -eq 1) -and ($caseMissing.Output -match "Python executable not found") -and ($caseMissing.Output -match "refusing to build an archive or installer") -and $missingWroteNothing) ($caseMissing.Output)

# Case 8: actual staging exercise when the existing binaries and ISCC are present.
# The binaries may predate current source; this proves packaging flow, not source freshness.
$releaseArtifactsPresent = $true
foreach ($name in @("stet-v2-desktop.exe", "stet-v2-uia.exe", "stet-v2-clipboard.exe", "stet-v2-update.exe")) {
    if (-not (Test-Path -LiteralPath (Join-Path $RepoRoot ("target\release\" + $name)) -PathType Leaf)) {
        $releaseArtifactsPresent = $false
    }
}
$isccKnown = Test-Path -LiteralPath (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe") -PathType Leaf
if ($releaseArtifactsPresent -and $isccKnown) {
    Write-Host "[info] running a -SkipBuild packaging exercise with existing release binaries; not a source-fresh release claim"
    $outBuild = Join-Path $RunRoot "out-build"
    $installBuild = Join-Path $RunRoot "install-build"
    $caseBuild = Invoke-Build @("-Version", $AppVersion, "-SkipBuild", "-InstallRoot", $installBuild, "-OutputRoot", $outBuild)
    $payloadBuild = Join-Path $outBuild "stage-$AppVersion\payload"
    $licensesBuild = Join-Path $payloadBuild "licenses"
    $inventoryBuild = Join-Path $licensesBuild "dependency-inventory.json"
    $thirdPartyBuild = Join-Path $licensesBuild "THIRD-PARTY-NOTICES.txt"
    $gplBuild = Join-Path $licensesBuild "GPL-3.0.txt"
    $manifestBuild = Join-Path $payloadBuild "stet-update-manifest.txt"
    $archiveBuild = Join-Path $outBuild "stage-$AppVersion\stet-v2-$AppVersion.zip"
    $setupBuild = Join-Path $outBuild "stage-$AppVersion\stet-v2-$AppVersion-x64-unsigned.exe"
    $inventoryOk = $false
    if (Test-Path -LiteralPath $inventoryBuild -PathType Leaf) {
        try {
            $inventoryData = Get-Content -LiteralPath $inventoryBuild -Raw | ConvertFrom-Json
            $lockHashBuild = (Get-FileHash -LiteralPath (Join-Path $RepoRoot "Cargo.lock") -Algorithm SHA256).Hash.ToLowerInvariant()
            $inventoryOk = ($inventoryData.schema -eq "stet-v2-dependency-inventory-1") -and (@($inventoryData.blockers).Count -eq 0) -and ([string]$inventoryData.cargo_lock_sha256 -eq $lockHashBuild)
        }
        catch { $inventoryOk = $false }
    }
    $manifestOk = $false
    if (Test-Path -LiteralPath $manifestBuild -PathType Leaf) {
        $manifestLines = Get-Content -LiteralPath $manifestBuild
        $manifestOk = $true
        $licensePaths = @{
            "licenses/dependency-inventory.json" = $inventoryBuild
            "licenses/THIRD-PARTY-NOTICES.txt" = $thirdPartyBuild
            "licenses/GPL-3.0.txt" = $gplBuild
        }
        foreach ($relative in $licensePaths.Keys) {
            $line = $manifestLines | Where-Object { $_ -match ('^file [0-9a-f]{64} [0-9]+ ' + [regex]::Escape($relative) + '$') } | Select-Object -First 1
            if (-not $line) { $manifestOk = $false; continue }
            $parts = $line -split ' ', 4
            $actualHash = (Get-FileHash -LiteralPath $licensePaths[$relative] -Algorithm SHA256).Hash.ToLowerInvariant()
            $actualSize = (Get-Item -LiteralPath $licensePaths[$relative]).Length
            if (($parts[1] -ne $actualHash) -or ([int64]$parts[2] -ne $actualSize)) { $manifestOk = $false }
        }
    }
    $zipOk = $false
    if (Test-Path -LiteralPath $archiveBuild -PathType Leaf) {
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $archive = [System.IO.Compression.ZipFile]::OpenRead($archiveBuild)
        try { $zipNames = @($archive.Entries | ForEach-Object { $_.FullName -replace '\\', '/' }) }
        finally { $archive.Dispose() }
        $zipOk = $true
        foreach ($relative in @("licenses/dependency-inventory.json", "licenses/THIRD-PARTY-NOTICES.txt", "licenses/GPL-3.0.txt")) {
            if ($zipNames -notcontains $relative) { $zipOk = $false }
        }
    }
    $bundleOk = (Test-Path -LiteralPath $thirdPartyBuild -PathType Leaf) -and (Test-Path -LiteralPath $gplBuild -PathType Leaf)
    $setupOk = Test-Path -LiteralPath $setupBuild -PathType Leaf
    $isccIncludedNotices = ($caseBuild.Output -match [regex]::Escape("licenses\THIRD-PARTY-NOTICES.txt")) -and
        ($caseBuild.Output -match [regex]::Escape("licenses\GPL-3.0.txt")) -and
        ($caseBuild.Output -match [regex]::Escape("licenses\dependency-inventory.json"))
    Assert-Case "packaging exercise bundles notices in payload, manifest, archive and setup" (($caseBuild.ExitCode -eq 0) -and $bundleOk -and $inventoryOk -and $manifestOk -and $zipOk -and $setupOk -and $isccIncludedNotices -and ($caseBuild.Output -match "dependency notices bundled under payload/licenses")) ($caseBuild.Output)
}
else {
    Write-Host "[skip] packaging exercise requires target\release binaries and ISCC.exe"
}

# Case 9: no case may have touched profile or model data.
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
