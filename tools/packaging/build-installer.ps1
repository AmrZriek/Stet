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
      2. Stages them as versions/<version> payload, writes the update manifest and the
         updater archive through new-update-archive.ps1.
      3. Invokes Inno Setup's ISCC.exe when it exists. When it does not, it says exactly
         what is missing and what the owner has to install - it never fabricates a setup.

    Nothing is signed here and no clean-machine run happens here. Those stay owner steps;
    tools/packaging/README.md lists them.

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
    [switch]$VerifyOnly,
    [switch]$SkipBuild,
    [switch]$AllowDevelopmentBuild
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
        @("pointer-based shortcut launcher", 'Parameters: "launch ""{app}"""')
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

# Relative paths are resolved from the repository root so the output is predictable
# regardless of the caller's working directory.
foreach ($named in @("OutputRoot", "InstallRoot", "IssPath", "IsccPath")) {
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
Write-Host "signing status: UNSIGNED. This script produces no signature and verifies none."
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
    $size = (Get-Item -LiteralPath $target).Length
    Write-Host ("staged " + $name + " (" + $size + " bytes)")
}
Write-Host ("payload: " + $payloadDir)

Write-Section "update archive"
$archivePath = Join-Path $stageRoot ("stet-v2-" + $Version + ".zip")
& pwsh -NoProfile -File $ArchiveScript -PayloadDir $payloadDir -Version $Version -OutputArchive $archivePath
if ($LASTEXITCODE -ne 0) { throw ("update archive step failed with exit code " + $LASTEXITCODE) }
if (-not (Test-Path -LiteralPath $archivePath -PathType Leaf)) { throw ("update archive was not created: " + $archivePath) }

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
$setupSize = (Get-Item -LiteralPath $setupPath).Length
$setupHash = (Get-FileHash -LiteralPath $setupPath -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Host ""
Write-Host ("installer:      " + $setupPath)
Write-Host ("installer size: " + $setupSize + " bytes")
Write-Host ("installer sha256: " + $setupHash)
Write-Host ("update archive: " + $archivePath)
Write-Host ("update archive sha256: " + (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash.ToLowerInvariant())
Write-Host ""
Write-Host "This setup is UNSIGNED. Authenticode signing is an owner step:"
Write-Host "  signtool sign /fd SHA256 /tr <timestamp-url> /td SHA256 /a <setup file>"
Write-Host "  then re-run: pwsh -File tools/packaging/build-installer.ps1 -VerifyOnly and record the digests"
Write-Host "A clean Windows 10/11 x64 install/update/rollback run remains an owner step."
exit 0
