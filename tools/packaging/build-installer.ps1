<#
.SYNOPSIS
    Build the Stet V2 per-user installer and the staged-update archive, and refuse to
    pretend when a piece of the release chain is missing.

.DESCRIPTION
    What this script does, in order:

      0. Guards, always, in both modes:
         - refuses a version whose version directory already exists in the install root
           (a previous version directory is never overwritten or reused);
         - refuses to reuse an existing stage folder for the same version;
         - lints tools/packaging/stet-v2.iss for the install contract and for any write
           under the profile root (%LOCALAPPDATA%\Stet\V2);
         - fingerprints the profile folder and refuses if the build changes it;
         - checks the payload binaries for the build machine's checkout path and for the
           development WebView data directory, which would make a clean-machine install
           write into a developer folder.
      1. Builds the release artifacts with cargo (host, UIA helper, clipboard helper,
         updater CLI).
      2. Stages them as versions/<version> payload, adds
         payload/licenses/{dependency-inventory.json,THIRD-PARTY-NOTICES.txt,GPL-3.0.txt},
         writes the update manifest and the updater archive through
         new-update-archive.ps1. A notice scanner exit 1/2, missing Python/script/root
         LICENSE, schema/blocker hash mismatch or lock-digest mismatch refuses before the
         archive or setup exists.
      3. Invokes Inno Setup's ISCC.exe when it exists. When it does not, it says exactly
         what is missing and what the owner has to install - it never fabricates a setup.

    Without -Release this produces unsigned development artifacts. The release
    path verifies Authenticode and update signatures. Clean-machine verification
    is a separate step in the packaging guide.

.PARAMETER Version
    Version to package, for example 0.1.0. Defaults to the version in
    crates/stet-desktop/tauri.conf.json and must match the workspace version in the root
    Cargo.toml. A mismatch is refused.

.PARAMETER OutputRoot
    Where the stage folder, update archive and (when ISCC exists) the setup file go.
    Default: <repo>\target\packaging. Never written in -VerifyOnly mode.

.PARAMETER InstallRoot
    Install root to check for a version-directory collision.
    Default: %LOCALAPPDATA%\Programs\StetV2.

.PARAMETER IsccPath
    Explicit path to ISCC.exe. Otherwise ISCC.exe is looked up on PATH and in the usual
    Inno Setup 6 install locations.

.PARAMETER IssPath
    Installer script to lint and compile. Default: tools/packaging/stet-v2.iss.

.PARAMETER VerifyOnly
    Run every check this machine can run, print the report, write nothing, build nothing.

.PARAMETER SkipBuild
    Reuse the existing target\release binaries instead of running cargo.

.PARAMETER AllowDevelopmentBuild
    Permit a development-only setup even though the payload still contains the build
    machine's paths. Such a setup is NOT a release candidate and must not be published.

.PARAMETER Release
    Build with the pinned public key, sign, and verify the release artifacts.

.PARAMETER ManifestSigningKey
    Ed25519 private PEM outside the payload, used only by OpenSSL.

.PARAMETER AuthenticodeSigner
    PowerShell script taking one executable path and returning a nonzero exit on failure.

.PARAMETER OpenSslPath
    OpenSSL executable or command name. Defaults to openssl.

.PARAMETER PythonPath
    Optional Python executable used only for the offline dependency notice inventory.
    Defaults to python on PATH. There is no skip-notices switch.

.EXAMPLE
    pwsh -File tools/packaging/build-installer.ps1 -VerifyOnly

.EXAMPLE
    pwsh -File tools/packaging/build-installer.ps1 -Version 0.1.0

.NOTES
    Exit codes: 0 = every check passed (an installer was built only in build mode with
    ISCC present); 2 = checks ran, an open blocker or missing tool prevented building and
    nothing was faked; 1 = invalid input or a failed guard/build step.
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    [string]$Version = "",
    [string]$OutputRoot = "",
    [string]$InstallRoot = "",
    [string]$IsccPath = "",
    [string]$IssPath = "",
    [string]$ProfileRoot = "",
    [string]$PythonPath = "",
    [switch]$VerifyOnly,
    [switch]$SkipBuild,
    [switch]$AllowDevelopmentBuild,
    [switch]$Release,
    [string]$ManifestSigningKey,
    [string]$AuthenticodeSigner,
    [string]$OpenSslPath = "openssl"
)

$ErrorActionPreference = "Stop"
$nl = [Environment]::NewLine

$PackagingDir = $PSScriptRoot
$RepoRoot = Split-Path -Parent (Split-Path -Parent $PackagingDir)
if (-not $OutputRoot) { $OutputRoot = Join-Path $RepoRoot "target\packaging" }
if (-not $InstallRoot) { $InstallRoot = Join-Path $env:LOCALAPPDATA "Programs\StetV2" }
if (-not $IssPath) { $IssPath = Join-Path $PackagingDir "stet-v2.iss" }
$ReadmePath = Join-Path $PackagingDir "README.md"
$ArchiveScript = Join-Path $PackagingDir "new-update-archive.ps1"
$NoticeScriptPath = Join-Path $PackagingDir "write-dependency-notices.py"
$RootLicensePath = Join-Path $RepoRoot "LICENSE"
$LockPath = Join-Path $RepoRoot "Cargo.lock"
$ExpectedGplSha256 = "3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986"
$TauriConfigPath = Join-Path $RepoRoot "crates\stet-desktop\tauri.conf.json"
$SettingsSourcePath = Join-Path $RepoRoot "crates\stet-desktop\src\settings.rs"
$RootManifestPath = Join-Path $RepoRoot "Cargo.toml"
$ReleaseDir = Join-Path $RepoRoot "target\release"
if (-not $ProfileRoot) { $ProfileRoot = Join-Path $env:LOCALAPPDATA "Stet" }
$ProfileDataRoot = Join-Path $ProfileRoot "V2"

# Exactly these four artifacts ship. The list is an allow-list, so test doubles that
# happen to sit in target\release (standin_sidecar.exe, stet-owner-report-repro.exe)
# can never be swept into a release payload.
$RequiredArtifacts = @(
    "stet-v2-desktop.exe",
    "stet-v2-uia.exe",
    "stet-v2-clipboard.exe",
    "stet-v2-update.exe"
)

$findings = New-Object System.Collections.ArrayList
$checks = New-Object System.Collections.ArrayList

function Add-Check([string]$text) { [void]$checks.Add($text) }
function Add-Finding([string]$text) { [void]$findings.Add($text) }

function Write-Section([string]$title) {
    Write-Host ""
    Write-Host ("== " + $title + " ==")
}

function Get-ProfileFingerprint() {
    $parts = New-Object System.Collections.ArrayList
    foreach ($path in @($ProfileRoot, $ProfileDataRoot)) {
        if (Test-Path -LiteralPath $path -PathType Container) {
            $items = @(Get-ChildItem -LiteralPath $path -Recurse -Force -ErrorAction SilentlyContinue)
            $files = @($items | Where-Object { -not $_.PSIsContainer })
            $bytes = 0
            foreach ($file in $files) { $bytes = $bytes + $file.Length }
            $stamp = (Get-Item -LiteralPath $path).LastWriteTimeUtc.Ticks
            [void]$parts.Add(($path + "|present|" + $items.Count + "|" + $bytes + "|" + $stamp))
        }
        else {
            [void]$parts.Add(($path + "|absent"))
        }
    }
    return ($parts -join ";")
}

function Get-JsonVersion([string]$path) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { return "" }
    $document = Get-Content -LiteralPath $path -Raw | ConvertFrom-Json
    if ($null -eq $document.version) { return "" }
    return [string]$document.version
}

function Get-WorkspaceVersion([string]$path) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { return "" }
    $inWorkspacePackage = $false
    foreach ($line in Get-Content -LiteralPath $path) {
        if ($line -match '^\s*\[workspace\.package\]\s*$') { $inWorkspacePackage = $true; continue }
        if ($inWorkspacePackage -and $line -match '^\s*\[') { $inWorkspacePackage = $false; continue }
        if ($inWorkspacePackage -and $line -match '^\s*version\s*=\s*"([^"]+)"\s*$') { return $Matches[1] }
    }
    return ""
}

function Get-VersionQuad([string]$version) {
    $parts = @($version.Split("."))
    while ($parts.Count -lt 4) { $parts += "0" }
    return ($parts -join ".")
}

function Test-IssContract([string]$path) {
    $problems = New-Object System.Collections.ArrayList
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        [void]$problems.Add("installer script not found: " + $path)
        return $problems
    }
    $lines = Get-Content -LiteralPath $path
    $text = $lines -join $nl

    $required = @(
        @("versioned install directory", 'DestDir: "{app}\versions\{#AppVersion}"'),
        @("per-user install root", '{localappdata}\Programs\StetV2'),
        @("no elevation", 'PrivilegesRequired=lowest'),
        @("stable application id", 'AppId={{'),
        @("updater staging directory", 'Name: "{app}\staging"'),
        @("current-version pointer format", 'stet-update-pointer 1'),
        @("pointer written after files", 'ssPostInstall'),
        @("uninstall pointer cleanup", 'CurUninstallStepChanged'),
        @("runtime existing-version guard", 'function PrepareToInstall'),
        @("atomic pointer publication", 'MoveFileEx(TemporaryPath, PointerPath, 9)'),
        @("pointer-based shortcut launcher", 'Parameters: "launch ""{app}"""'),
        @("recursive payload inclusion", 'recursesubdirs createallsubdirs')
    )
    foreach ($pair in $required) {
        if ($text.IndexOf($pair[1], [System.StringComparison]::Ordinal) -lt 0) {
            [void]$problems.Add(("installer script is missing the " + $pair[0] + " marker: " + $pair[1]))
        }
    }

    foreach ($line in $lines) {
        $trimmed = $line.Trim()
        if ($trimmed -eq "[UninstallDelete]") {
            [void]$problems.Add("installer script has an [UninstallDelete] section; uninstall must stay limited to the files it installed")
        }
        if ($trimmed.StartsWith(";")) { continue }
        if ($line -match '\{userappdata\}' -or $line -match '\{commonappdata\}') {
            [void]$problems.Add("installer script references a roaming or machine-wide data path: " + $trimmed)
        }
        if ($line -match '\{localappdata\}') {
            if ($line.IndexOf('{localappdata}\Programs\StetV2', [System.StringComparison]::Ordinal) -lt 0) {
                [void]$problems.Add("installer script writes outside the install root: " + $trimmed)
            }
        }
        if ($line -match '^\s*(DestDir|Name)\s*:' -and $line -match '\\Stet\\') {
            [void]$problems.Add("installer script writes under the profile root: " + $trimmed)
        }
    }
    return $problems
}

function Get-PayloadDevPathFindings([string]$directory) {
    $results = New-Object System.Collections.ArrayList
    $needles = @()
    if ($RepoRoot) {
        $needles += $RepoRoot
        $needles += ($RepoRoot -replace '\\', '/')
    }
    $needles += ".runtime/p3-desktop"
    $needles += ".runtime\p3-desktop"
    foreach ($name in $RequiredArtifacts) {
        $path = Join-Path $directory $name
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { continue }
        $bytes = [System.IO.File]::ReadAllBytes($path)
        $text = [System.Text.Encoding]::GetEncoding(28591).GetString($bytes)
        foreach ($needle in $needles) {
            if ($text.IndexOf($needle, [System.StringComparison]::OrdinalIgnoreCase) -ge 0) {
                [void]$results.Add($name + " embeds the build-machine path: " + $needle)
            }
        }
    }
    if (Test-Path -LiteralPath $TauriConfigPath -PathType Leaf) {
        $config = Get-Content -LiteralPath $TauriConfigPath -Raw | ConvertFrom-Json
        foreach ($window in @($config.app.windows)) {
            $dataDirectory = [string]$window.dataDirectory
            if ($dataDirectory -and ($dataDirectory -match '^[A-Za-z]:')) {
                [void]$results.Add("tauri.conf.json window dataDirectory is an absolute development path: " + $dataDirectory)
            }
        }
    }
    if (Test-Path -LiteralPath $SettingsSourcePath -PathType Leaf) {
        $source = Get-Content -LiteralPath $SettingsSourcePath -Raw
        if ($source.IndexOf('CARGO_MANIFEST_DIR', [System.StringComparison]::Ordinal) -ge 0) {
            [void]$results.Add("crates/stet-desktop/src/settings.rs still resolves the data root through CARGO_MANIFEST_DIR, which bakes the build machine's checkout path into the binary")
        }
    }
    return $results
}

function Find-Iscc([string]$explicitPath) {
    $searched = New-Object System.Collections.ArrayList
    $candidates = New-Object System.Collections.ArrayList
    if ($explicitPath) { [void]$candidates.Add($explicitPath) }
    $command = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($command) { [void]$candidates.Add($command.Source) }
    if ($env:ProgramFiles) { [void]$candidates.Add((Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe")) }
    $programFilesX86 = [Environment]::GetEnvironmentVariable("ProgramFiles(x86)")
    if ($programFilesX86) { [void]$candidates.Add((Join-Path $programFilesX86 "Inno Setup 6\ISCC.exe")) }
    if ($env:LOCALAPPDATA) { [void]$candidates.Add((Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe")) }
    foreach ($candidate in $candidates) {
        if (-not $candidate) { continue }
        [void]$searched.Add([string]$candidate)
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {
            return [pscustomobject]@{ Path = [string]$candidate; Searched = $searched }
        }
    }
    return [pscustomobject]@{ Path = ""; Searched = $searched }
}

function Find-Python([string]$explicitPath) {
    if ($explicitPath) {
        if (Test-Path -LiteralPath $explicitPath -PathType Leaf) { return [string]$explicitPath }
        return ""
    }
    $command = Get-Command python -CommandType Application -ErrorAction SilentlyContinue |
        Select-Object -First 1
    if ($command) { return [string]$command.Source }
    return ""
}

function Invoke-NoticeCheck([string]$python, [string]$script, [string]$workspace) {
    $arguments = @($script, "--workspace-root", $workspace, "--check")
    $output = & $python @arguments 2>&1 | Out-String
    $exitCode = $LASTEXITCODE
    $report = $null
    if (($exitCode -eq 0) -or ($exitCode -eq 2)) {
        try { $report = $output | ConvertFrom-Json } catch { $report = $null }
    }
    return [pscustomobject]@{ ExitCode = $exitCode; Output = $output; Report = $report }
}

# Relative paths are resolved from the repository root so the output is predictable
# regardless of the caller's working directory.
foreach ($named in @("OutputRoot", "InstallRoot", "IssPath", "IsccPath", "PythonPath", "ManifestSigningKey", "AuthenticodeSigner")) {
    $value = Get-Variable -Name $named -ValueOnly
    if ($value -and -not [System.IO.Path]::IsPathRooted($value)) {
        Set-Variable -Name $named -Value (Join-Path $RepoRoot $value)
    }
}

Write-Host "Stet V2 installer build"
Write-Host ("repository:   " + $RepoRoot)
Write-Host ("install root: " + $InstallRoot)
Write-Host ("output root:  " + $OutputRoot)
Write-Host ("mode:         " + @{ $true = "verify only (writes nothing)"; $false = "build" }[[bool]$VerifyOnly])

# --- version ---------------------------------------------------------------
[void]$checks.Add("read the version from tauri.conf.json and the workspace manifest")
$tauriVersion = Get-JsonVersion $TauriConfigPath
$workspaceVersion = Get-WorkspaceVersion $RootManifestPath
if ($tauriVersion -and $workspaceVersion -and ($tauriVersion -ne $workspaceVersion)) {
    throw ("version mismatch: crates/stet-desktop/tauri.conf.json says " + $tauriVersion + " but the workspace manifest says " + $workspaceVersion + "; fix the mismatch before packaging")
}
if (-not $Version) { $Version = $tauriVersion }
if (-not $Version) { throw "no version available; pass -Version" }
if ($Version -notmatch '^\d+(\.\d+){0,3}$') { throw ("'" + $Version + "' is not a dotted numeric version") }
if ($tauriVersion -and ($Version -ne $tauriVersion)) {
    throw ("requested version " + $Version + " does not match the application version " + $tauriVersion + "; a mismatched installer would install a folder name the binary does not report")
}
$versionQuad = Get-VersionQuad $Version
Write-Host ("version:      " + $Version + " (VersionInfoVersion " + $versionQuad + ")")

# --- guards ---------------------------------------------------------------
Write-Section "guards"
if ($Release) {
    if ($SkipBuild -or $AllowDevelopmentBuild) {
        throw "release packaging requires a fresh build without -AllowDevelopmentBuild"
    }
    if ($env:STET_UPDATE_PUBLIC_KEY_HEX -cnotmatch '^[0-9a-f]{64}$') {
        Add-Finding "release packaging requires STET_UPDATE_PUBLIC_KEY_HEX (the public Ed25519 key)"
    }
    if (-not $ManifestSigningKey -or -not (Test-Path -LiteralPath $ManifestSigningKey -PathType Leaf)) {
        Add-Finding "release packaging requires an existing Ed25519 PEM file with -ManifestSigningKey"
    }
    if (-not $AuthenticodeSigner -or -not (Test-Path -LiteralPath $AuthenticodeSigner -PathType Leaf)) {
        Add-Finding "release packaging requires an Authenticode signing script with -AuthenticodeSigner"
    }
    if (-not (Get-Command $OpenSslPath -CommandType Application -ErrorAction SilentlyContinue)) {
        Add-Finding "release packaging requires OpenSSL, available via -OpenSslPath"
    }
    if (-not $VerifyOnly -and $findings.Count -gt 0) {
        throw ("release signing prerequisites are missing: " + ($findings -join "; "))
    }
} elseif ($ManifestSigningKey -or $AuthenticodeSigner) {
    throw "pass -Release to use signing inputs"
}

function Sign-ReleaseExecutable([string]$path) {
    & pwsh -NoProfile -File $AuthenticodeSigner $path
    if ($LASTEXITCODE -ne 0) {
        throw ("Authenticode signer failed for " + (Split-Path -Leaf $path))
    }
    $signature = Get-AuthenticodeSignature -LiteralPath $path
    if ($signature.Status -ne "Valid") {
        throw ("Authenticode verification failed for " + (Split-Path -Leaf $path) + ": " + $signature.Status)
    }
}


$installedVersionDir = Join-Path (Join-Path $InstallRoot "versions") $Version
if (Test-Path -LiteralPath $installedVersionDir) {
    throw ("refusing to package version " + $Version + ": " + $installedVersionDir + " already exists. A previous version directory is never overwritten or reused; raise the version instead")
}
[void]$checks.Add("no existing version directory at " + $installedVersionDir)

$stageRoot = Join-Path $OutputRoot ("stage-" + $Version)
if (Test-Path -LiteralPath $stageRoot) {
    if ($VerifyOnly) {
        Add-Finding ("a stage folder for this version already exists and would be refused in a build: " + $stageRoot)
    }
    else {
        throw ("refusing to reuse the existing stage folder " + $stageRoot + "; choose a different version or move that folder away by hand (this script deletes nothing)")
    }
}
[void]$checks.Add("stage folder is not reused: " + $stageRoot)

foreach ($document in @($IssPath, $ReadmePath, $ArchiveScript)) {
    if (-not (Test-Path -LiteralPath $document -PathType Leaf)) { throw ("required packaging file is missing: " + $document) }
}
[void]$checks.Add("packaging files present: stet-v2.iss, README.md, new-update-archive.ps1")

$issProblems = Test-IssContract $IssPath
if ($issProblems.Count -gt 0) {
    foreach ($problem in $issProblems) { Add-Finding $problem }
    if (-not $VerifyOnly) { throw ("installer script failed the install-contract lint: " + ($issProblems -join "; ")) }
}
else {
    [void]$checks.Add("installer script passes the install-contract lint (versioned directory, per-user root, pointer format, no profile writes)")
}

$readmeText = Get-Content -LiteralPath $ReadmePath -Raw
foreach ($token in @("unsigned", "ISCC", "clean machine")) {
    if ($readmeText.IndexOf($token, [System.StringComparison]::OrdinalIgnoreCase) -lt 0) {
        Add-Finding ("README.md does not state the " + $token + " status")
    }
}
if ($findings.Count -eq 0) { [void]$checks.Add("README.md states the unsigned status and the owner steps") }

$noticeCheck = $null
$noticeBlocked = $false
$pythonExe = Find-Python $PythonPath
if (-not $pythonExe) {
    Add-Finding "Python executable not found; dependency notices cannot be generated or verified. Install Python or pass -PythonPath."
    $noticeBlocked = $true
}
elseif (-not (Test-Path -LiteralPath $NoticeScriptPath -PathType Leaf)) {
    Add-Finding ("dependency notice script is missing: " + $NoticeScriptPath)
    $noticeBlocked = $true
}
else {
    $noticeCheck = Invoke-NoticeCheck $pythonExe $NoticeScriptPath $RepoRoot
    if ($noticeCheck.ExitCode -ne 0) {
        $noticeBlocked = $true
        Add-Finding ("dependency notice check failed with exit " + $noticeCheck.ExitCode)
        if ($noticeCheck.Report -and $noticeCheck.Report.blockers) {
            foreach ($blocker in @($noticeCheck.Report.blockers)) {
                Add-Finding ("notice blocker [" + [string]$blocker.kind + "] " + [string]$blocker.package + ": " + [string]$blocker.detail)
            }
        }
        else {
            $detail = (@($noticeCheck.Output -split "`r?`n" | Where-Object { $_.Trim() } | Select-Object -First 2) -join " ")
            if ($detail) { Add-Finding ("dependency notice check output: " + $detail) }
        }
    }
    elseif (-not $noticeCheck.Report) {
        $noticeBlocked = $true
        Add-Finding "dependency notice check returned success without a readable report"
    }
    elseif (@($noticeCheck.Report.blockers).Count -ne 0) {
        $noticeBlocked = $true
        Add-Finding "dependency notice check returned success while reporting blockers"
    }
    else {
        [void]$checks.Add("dependency notices verified read-only: " + [string]$noticeCheck.Report.packages + " package(s), " + [string]$noticeCheck.Report.supplemented_packages + " supplemental, inventory sha256=" + [string]$noticeCheck.Report.inventory_sha256 + ", notices sha256=" + [string]$noticeCheck.Report.notices_sha256)
    }
}

if (Test-Path -LiteralPath $RootLicensePath -PathType Leaf) {
    $licenseItem = Get-Item -LiteralPath $RootLicensePath -Force
    if (($licenseItem.Attributes -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) {
        Add-Finding "root LICENSE is a link or reparse point"
        $noticeBlocked = $true
    }
    else {
        $licenseText = Get-Content -LiteralPath $RootLicensePath -Raw
        if (($licenseText.IndexOf("GNU GENERAL PUBLIC LICENSE", [System.StringComparison]::Ordinal) -lt 0) -or
            ($licenseText.IndexOf("Version 3, 29 June 2007", [System.StringComparison]::Ordinal) -lt 0)) {
            Add-Finding "root LICENSE is not the expected GPL-3.0 text"
            $noticeBlocked = $true
        }
        else {
            $licenseBytes = $licenseItem.Length
            $licenseHash = (Get-FileHash -LiteralPath $RootLicensePath -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($licenseHash -ne $ExpectedGplSha256) {
                Add-Finding "root LICENSE does not match the verified official GPL-3.0 bytes"
                $noticeBlocked = $true
            }
            else {
                [void]$checks.Add("first-party GPL-3.0 LICENSE present: " + $licenseBytes + " bytes, sha256=" + $licenseHash)
            }
        }
    }
}
else {
    Add-Finding "root LICENSE is missing; the first-party GPL-3.0 text cannot be bundled"
    $noticeBlocked = $true
}

$profileFingerprintBefore = Get-ProfileFingerprint
[void]$checks.Add("profile fingerprint recorded: " + $profileFingerprintBefore)

$devFindings = Get-PayloadDevPathFindings $ReleaseDir
foreach ($devFinding in $devFindings) { Add-Finding $devFinding }
if ($devFindings.Count -eq 0) { [void]$checks.Add("payload binaries embed no build-machine or development data path") }

$artifactProblems = New-Object System.Collections.ArrayList
foreach ($name in $RequiredArtifacts) {
    $path = Join-Path $ReleaseDir $name
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        [void]$artifactProblems.Add("missing release artifact: " + $path)
    }
    elseif ((Get-Item -LiteralPath $path).Length -lt 65536) {
        [void]$artifactProblems.Add("release artifact looks too small to be a real binary: " + $path)
    }
}
foreach ($problem in $artifactProblems) { Add-Finding $problem }
if ($artifactProblems.Count -eq 0) { [void]$checks.Add("all four release artifacts exist in target\release") }

$iscc = Find-Iscc $IsccPath
if ($iscc.Path) {
    [void]$checks.Add("ISCC.exe found: " + $iscc.Path)
}
else {
    Add-Finding ("ISCC.exe was not found; no installer can be built. Looked in: " + ($iscc.Searched -join "; "))
}

# --- report ---------------------------------------------------------------
Write-Section "checks that passed"
foreach ($check in $checks) { Write-Host ("[ok]   " + $check) }

Write-Section "open findings"
if ($findings.Count -eq 0) {
    Write-Host "[none]"
}
else {
    foreach ($finding in $findings) { Write-Host ("[blocked] " + $finding) }
}

Write-Host ""
if ($Release) {
    Write-Host "signing mode: release. Payload signatures are checked before packaging."
} else {
    Write-Host "signing status: UNSIGNED. Development artifacts only."
}
Write-Host "No SHA-256 value printed here is a digital signature; do not label checksums 'signed'."
Write-Host "Clean-machine install/update/rollback on Windows 10/11 x64 and Authenticode signing are owner steps; see tools/packaging/README.md."

if ($VerifyOnly) {
    Write-Section "result"
    Write-Host "Verify-only mode: nothing was built, nothing was written, no file was deleted."
    if ($findings.Count -eq 0) {
        Write-Host "RESULT: VERIFIED - every check this machine can run passed."
        exit 0
    }
    Write-Host ("RESULT: VERIFIED WITH " + $findings.Count + " OPEN FINDING(S) - nothing was faked.")
    exit 2
}

if ($noticeBlocked) {
    throw "dependency notice qualification failed; refusing to build an archive or installer without complete notices"
}

# --- build ----------------------------------------------------------------
Write-Section "release artifacts"
if (-not $SkipBuild) {
    Write-Host "building: cargo build --release --locked -p stet-v2-desktop -p stet-v2-native -p stet-v2-uia -p stet-v2-update"
    Push-Location $RepoRoot
    try {
        & cargo build --release --locked -p stet-v2-desktop -p stet-v2-native -p stet-v2-uia -p stet-v2-update
        $buildExit = $LASTEXITCODE
    }
    finally {
        Pop-Location
    }
    if ($buildExit -ne 0) { throw ("cargo build failed with exit code " + $buildExit) }
    [void]$checks.Add("cargo release build succeeded")
}
else {
    Write-Host "skipping the cargo build because -SkipBuild was passed"
}

foreach ($name in $RequiredArtifacts) {
    $path = Join-Path $ReleaseDir $name
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw ("release artifact missing after the build step: " + $path) }
}

if ($devFindings.Count -gt 0 -and -not $AllowDevelopmentBuild) {
    throw ("refusing to build a setup that would write into a developer folder on the owner's machine: " + ($devFindings -join "; ") + ". Fix the data paths in the desktop crate, or pass -AllowDevelopmentBuild for a clearly-marked development-only setup that must not be published")
}

Write-Section "stage"
if (-not (Test-Path -LiteralPath $OutputRoot -PathType Container)) {
    New-Item -ItemType Directory -Path $OutputRoot -Force | Out-Null
}
$payloadDir = Join-Path $stageRoot "payload"
New-Item -ItemType Directory -Path $payloadDir -Force | Out-Null
foreach ($name in $RequiredArtifacts) {
    $source = Join-Path $ReleaseDir $name
    $target = Join-Path $payloadDir $name
    Copy-Item -LiteralPath $source -Destination $target
    if (-not (Test-Path -LiteralPath $target -PathType Leaf)) { throw ("failed to stage " + $name) }
    if ($Release) { Sign-ReleaseExecutable $target }
    $size = (Get-Item -LiteralPath $target).Length
    Write-Host ("staged " + $name + " (" + $size + " bytes)")
}
Write-Host ("payload: " + $payloadDir)

Write-Section "dependency notices"
$noticesDir = Join-Path $payloadDir "licenses"
$noticeArguments = @($NoticeScriptPath, "--workspace-root", $RepoRoot, "--output", $noticesDir)
& $pythonExe @noticeArguments
if ($LASTEXITCODE -ne 0) { throw ("dependency notice generation failed with exit code " + $LASTEXITCODE) }
$inventoryPath = Join-Path $noticesDir "dependency-inventory.json"
$thirdPartyPath = Join-Path $noticesDir "THIRD-PARTY-NOTICES.txt"
$gplPath = Join-Path $noticesDir "GPL-3.0.txt"
foreach ($path in @($inventoryPath, $thirdPartyPath)) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw ("dependency notice output is missing: " + $path) }
}
Copy-Item -LiteralPath $RootLicensePath -Destination $gplPath
if (-not (Test-Path -LiteralPath $gplPath -PathType Leaf)) { throw ("failed to bundle the first-party GPL-3.0 text: " + $gplPath) }

$inventoryData = Get-Content -LiteralPath $inventoryPath -Raw | ConvertFrom-Json
if ($inventoryData.schema -ne "stet-v2-dependency-inventory-1") {
    throw ("dependency inventory schema is not the expected version: " + [string]$inventoryData.schema)
}
if (@($inventoryData.blockers).Count -ne 0) {
    throw ("dependency inventory still contains " + @($inventoryData.blockers).Count + " blocker(s)")
}
$currentLockHash = (Get-FileHash -LiteralPath $LockPath -Algorithm SHA256).Hash.ToLowerInvariant()
if ([string]$inventoryData.cargo_lock_sha256 -ne $currentLockHash) {
    throw "dependency inventory Cargo.lock digest does not match the current Cargo.lock"
}
$inventoryHash = (Get-FileHash -LiteralPath $inventoryPath -Algorithm SHA256).Hash.ToLowerInvariant()
$thirdPartyHash = (Get-FileHash -LiteralPath $thirdPartyPath -Algorithm SHA256).Hash.ToLowerInvariant()
$gplHash = (Get-FileHash -LiteralPath $gplPath -Algorithm SHA256).Hash.ToLowerInvariant()
$rootLicenseHash = (Get-FileHash -LiteralPath $RootLicensePath -Algorithm SHA256).Hash.ToLowerInvariant()
if ($inventoryHash -ne [string]$noticeCheck.Report.inventory_sha256) {
    throw "dependency inventory changed between the read-only check and the bundled output"
}
if ($thirdPartyHash -ne [string]$noticeCheck.Report.notices_sha256) {
    throw "third-party notices changed between the read-only check and the bundled output"
}
if ($gplHash -ne $rootLicenseHash) {
    throw "bundled GPL-3.0 text does not match the root LICENSE"
}
if ((Get-Item -LiteralPath $thirdPartyPath).Length -le 0) { throw "third-party notices are empty" }
[void]$checks.Add("dependency notices bundled under payload/licenses: inventory sha256=" + $inventoryHash + ", notices sha256=" + $thirdPartyHash + ", GPL-3.0 sha256=" + $gplHash)
Write-Host ("licenses: " + $noticesDir)
Write-Host "dependency notices bundled under payload/licenses"
Write-Host ("dependency inventory sha256: " + $inventoryHash)
Write-Host ("third-party notices sha256: " + $thirdPartyHash)
Write-Host ("first-party GPL-3.0 sha256: " + $gplHash)

Write-Section "update archive"
$archivePath = Join-Path $stageRoot ("stet-v2-" + $Version + ".zip")
$archiveArguments = @("-PayloadDir", $payloadDir, "-Version", $Version, "-OutputArchive", $archivePath)
if ($Release) {
    $archiveArguments += @("-Release", "-ManifestSigningKey", $ManifestSigningKey, "-OpenSslPath", $OpenSslPath)
}
& pwsh -NoProfile -File $ArchiveScript @archiveArguments
if ($LASTEXITCODE -ne 0) { throw ("update archive step failed with exit code " + $LASTEXITCODE) }
if (-not (Test-Path -LiteralPath $archivePath -PathType Leaf)) { throw ("update archive was not created: " + $archivePath) }

$manifestPath = Join-Path $payloadDir "stet-update-manifest.txt"
if (-not (Test-Path -LiteralPath $manifestPath -PathType Leaf)) { throw ("update manifest was not created: " + $manifestPath) }
$manifestLines = Get-Content -LiteralPath $manifestPath
$licenseManifestEntries = @(
    @("licenses/dependency-inventory.json", $inventoryPath, $inventoryHash),
    @("licenses/THIRD-PARTY-NOTICES.txt", $thirdPartyPath, $thirdPartyHash),
    @("licenses/GPL-3.0.txt", $gplPath, $gplHash)
)
foreach ($entry in $licenseManifestEntries) {
    $relative = [string]$entry[0]
    $path = [string]$entry[1]
    $expectedHash = [string]$entry[2]
    $expectedSize = (Get-Item -LiteralPath $path).Length
    $line = $manifestLines | Where-Object { $_ -match ('^file [0-9a-f]{64} [0-9]+ ' + [regex]::Escape($relative) + '$') } | Select-Object -First 1
    if (-not $line) { throw ("update manifest does not list " + $relative) }
    $parts = $line -split ' ', 4
    if (($parts[1] -ne $expectedHash) -or ([int64]$parts[2] -ne $expectedSize)) {
        throw ("update manifest hash or size does not match " + $relative)
    }
}
[void]$checks.Add("update manifest lists notices with matching hashes and sizes")

Add-Type -AssemblyName System.IO.Compression.FileSystem
$archive = [System.IO.Compression.ZipFile]::OpenRead($archivePath)
try {
    foreach ($entry in $licenseManifestEntries) {
        $relative = [string]$entry[0]
        $path = [string]$entry[1]
        $expectedHash = [string]$entry[2]
        $expectedSize = (Get-Item -LiteralPath $path).Length
        $zipEntry = $archive.Entries | Where-Object { ($_.FullName -replace '\\', '/') -eq $relative } | Select-Object -First 1
        if (-not $zipEntry) { throw ("update archive does not contain " + $relative) }
        if ($zipEntry.Length -ne $expectedSize) { throw ("update archive size does not match " + $relative) }
        $stream = $zipEntry.Open()
        try {
            $sha = [System.Security.Cryptography.SHA256]::Create()
            try { $hashBytes = $sha.ComputeHash($stream) }
            finally { $sha.Dispose() }
        }
        finally {
            $stream.Dispose()
        }
        $actualHash = ($hashBytes | ForEach-Object { $_.ToString("x2") }) -join ""
        if ($actualHash -ne $expectedHash) { throw ("update archive hash does not match " + $relative) }
    }
}
finally {
    $archive.Dispose()
}
[void]$checks.Add("update archive entries match dependency inventory, third-party notices and GPL-3.0 hashes")

$profileFingerprintAfter = Get-ProfileFingerprint
if ($profileFingerprintAfter -ne $profileFingerprintBefore) {
    throw ("the build changed profile or model data under " + $ProfileRoot + "; that must never happen. Before: " + $profileFingerprintBefore + " After: " + $profileFingerprintAfter)
}
[void]$checks.Add("profile fingerprint unchanged by the build: " + $profileFingerprintAfter)

Write-Section "installer"
if (-not $iscc.Path) {
    Write-Host "ISCC.exe is missing, so NO INSTALLER WAS BUILT."
    Write-Host ("Searched: " + ($iscc.Searched -join "; "))
    Write-Host "Owner step (requires network, so this script does not do it):"
    Write-Host "  winget install --id JRSoftware.InnoSetup --source winget"
    Write-Host ("Then re-run: pwsh -File tools/packaging/build-installer.ps1 -Version " + $Version)
    Write-Host ""
    Write-Host ("Archive already produced for the update path: " + $archivePath)
    Write-Host ("Archive sha256: " + (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash.ToLowerInvariant())
    exit 2
}

$isccArguments = @(
    ("/DAppVersion=" + $Version),
    ("/DVersionInfoVersion=" + $versionQuad),
    ("/DStageDir=" + $payloadDir),
    ("/O" + $stageRoot),
    $IssPath
)
Write-Host ("running: " + $iscc.Path + " " + ($isccArguments -join " "))
& $iscc.Path @isccArguments
$isccExit = $LASTEXITCODE
if ($isccExit -ne 0) { throw ("ISCC.exe failed with exit code " + $isccExit) }

$setupPath = Join-Path $stageRoot ("stet-v2-" + $Version + "-x64-unsigned.exe")
if (-not (Test-Path -LiteralPath $setupPath -PathType Leaf)) {
    throw ("ISCC.exe reported success but the expected setup file is missing: " + $setupPath)
}
if ($Release) {
    Sign-ReleaseExecutable $setupPath
    $signedPath = Join-Path $stageRoot ("stet-v2-" + $Version + "-x64-signed.exe")
    if (Test-Path -LiteralPath $signedPath) { throw "signed setup output already exists" }
    Move-Item -LiteralPath $setupPath -Destination $signedPath
    $setupPath = $signedPath
}
$setupSize = (Get-Item -LiteralPath $setupPath).Length
$setupHash = (Get-FileHash -LiteralPath $setupPath -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Host ""
Write-Host ("installer:      " + $setupPath)
Write-Host ("installer size: " + $setupSize + " bytes")
Write-Host ("installer sha256: " + $setupHash)
Write-Host ("update archive: " + $archivePath)
Write-Host ("update archive sha256: " + (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash.ToLowerInvariant())
Write-Host ""
if ($Release) {
    Write-Host "Authenticode signatures and the update manifest signature were verified."
} else {
    Write-Host "This setup is an unsigned development artifact."
}
Write-Host "A clean Windows 10/11 x64 install/update/rollback run remains an owner step."
exit 0
