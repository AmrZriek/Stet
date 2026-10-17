<#
.SYNOPSIS
    Build a staged-update archive for Stet V2 from a built payload folder.

.DESCRIPTION
    Two steps, both reviewable:
      1. The payload manifest is written by 'stet-v2-update manifest', which is the
         only implementation of the manifest format. Do not hand-edit it.
      2. The folder is archived with Compress-Archive, so the extraction tests and
         this release step agree about what a real upload looks like.

    Nothing here signs anything. A produced archive is unsigned, and 'verify' says
    so. Authenticode signing and the clean-machine Windows 10/11 run remain owner
    steps; this script prints them rather than implying they happened.

.PARAMETER PayloadDir
    Folder holding the built host/helper files that belong in versions/<version>/.

.PARAMETER Version
    Version the payload installs, for example 1.2.3.

.PARAMETER OutputArchive
    Archive file to create. An existing file is never overwritten.

.EXAMPLE
    pwsh -NoProfile -File tools/packaging/new-update-archive.ps1 -PayloadDir .runtime/dist/payload -Version 1.2.3 -OutputArchive .runtime/dist/stet-1.2.3.zip
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$PayloadDir,
    [Parameter(Mandatory = $true)][string]$Version,
    [Parameter(Mandatory = $true)][string]$OutputArchive
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$ManifestName = "stet-update-manifest.txt"

if (-not (Test-Path -LiteralPath $PayloadDir -PathType Container)) {
    throw "payload folder not found: $PayloadDir"
}
if (Test-Path -LiteralPath $OutputArchive) {
    throw "refusing to overwrite an existing archive: $OutputArchive"
}
$archiveFolder = Split-Path -Parent $OutputArchive
if ($archiveFolder -and -not (Test-Path -LiteralPath $archiveFolder)) {
    New-Item -ItemType Directory -Path $archiveFolder | Out-Null
}

$manifestPath = Join-Path $PayloadDir $ManifestName
Write-Host "step 1/3: write the payload manifest"
& cargo run --quiet --manifest-path (Join-Path $RepoRoot "Cargo.toml") -p stet-v2-update -- manifest $PayloadDir $Version $manifestPath
if ($LASTEXITCODE -ne 0) { throw "manifest generation failed (exit $LASTEXITCODE)" }

Write-Host "step 2/3: verify the payload folder"
& cargo run --quiet --manifest-path (Join-Path $RepoRoot "Cargo.toml") -p stet-v2-update -- verify $PayloadDir
if ($LASTEXITCODE -ne 0) { throw "payload verification failed (exit $LASTEXITCODE)" }

Write-Host "step 3/3: archive the payload"
$items = Get-ChildItem -LiteralPath $PayloadDir -Force | Select-Object -ExpandProperty FullName
Compress-Archive -Path $items -DestinationPath $OutputArchive -CompressionLevel Optimal
if (-not (Test-Path -LiteralPath $OutputArchive -PathType Leaf)) {
    throw "archive was not created: $OutputArchive"
}
$hash = (Get-FileHash -LiteralPath $OutputArchive -Algorithm SHA256).Hash.ToLowerInvariant()
$size = (Get-Item -LiteralPath $OutputArchive).Length
Write-Host ""
Write-Host "archive:       $OutputArchive"
Write-Host "size:          $size bytes"
Write-Host "sha256:        $hash"
Write-Host "version:       $Version"
Write-Host "signature:     none. This archive is unsigned and no signature was produced."
Write-Host ""
Write-Host "owner steps still open (this script does none of them):"
Write-Host "  - Authenticode-sign the host, helper and installer artifacts"
Write-Host "  - Record the signing identity, timestamp authority and artifact digests"
Write-Host "  - Run install, update, rollback and interrupted-update rehearsals on a clean Windows 10/11 x64 machine"
Write-Host ""
Write-Host "checksums are integrity evidence, not a digital signature: do not label SHA256SUMS as signed."
