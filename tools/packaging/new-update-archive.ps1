<#
.SYNOPSIS
    Build a staged-update archive for Stet V2 from a built payload folder.

.DESCRIPTION
    Generate and verify the payload manifest before archiving. With -Release,
    sign the canonical manifest using the supplied Ed25519 PEM key and verify
    against the public key pinned by STET_UPDATE_PUBLIC_KEY_HEX at compilation.
    Sign the payload executables with Authenticode before calling this script.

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
    [Parameter(Mandatory = $true)][string]$OutputArchive,
    [switch]$Release,
    [string]$ManifestSigningKey,
    [string]$OpenSslPath = "openssl"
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

$signaturePath = Join-Path $PayloadDir "stet-update-signature.txt"
if (Test-Path -LiteralPath $signaturePath) {
    throw "refusing to overwrite an existing update signature"
}
if ($Release) {
    if ($env:STET_UPDATE_PUBLIC_KEY_HEX -cnotmatch '^[0-9a-f]{64}$') {
        throw "release packaging requires STET_UPDATE_PUBLIC_KEY_HEX"
    }
    if (-not $ManifestSigningKey -or -not (Test-Path -LiteralPath $ManifestSigningKey -PathType Leaf)) {
        throw "release packaging requires an existing Ed25519 PEM file"
    }
    $key = (Resolve-Path -LiteralPath $ManifestSigningKey).Path
    $payloadRoot = (Resolve-Path -LiteralPath $PayloadDir).Path.TrimEnd('\') + '\'
    if ([IO.Path]::GetFullPath($OutputArchive).StartsWith($payloadRoot, [StringComparison]::OrdinalIgnoreCase)) {
        throw "the output archive must be outside the payload directory"
    }
    if ($key.StartsWith($payloadRoot, [StringComparison]::OrdinalIgnoreCase)) {
        throw "the manifest signing key must be outside the payload directory"
    }
} elseif ($ManifestSigningKey) {
    throw "pass -Release to use a manifest signing key"
}
$manifestPath = Join-Path $PayloadDir $ManifestName
Write-Host "step 1/3: write the payload manifest"
& cargo run --quiet --locked --manifest-path (Join-Path $RepoRoot "Cargo.toml") -p stet-v2-update -- manifest $PayloadDir $Version $manifestPath
if ($LASTEXITCODE -ne 0) { throw "manifest generation failed (exit $LASTEXITCODE)" }

Write-Host "step 2/3: verify the payload folder"
$verification = @()
if ($Release) {
    $signingInput = [IO.Path]::GetFullPath($OutputArchive) + ".manifest-input"
    $rawSignature = [IO.Path]::GetFullPath($OutputArchive) + ".manifest-signature"
    if (Test-Path -LiteralPath $rawSignature) { throw "raw signature output already exists" }
    & cargo run --quiet --locked --manifest-path (Join-Path $RepoRoot "Cargo.toml") -p stet-v2-update -- signing-input $manifestPath $signingInput
    if ($LASTEXITCODE -ne 0) { throw "could not prepare the signing input (exit $LASTEXITCODE)" }
    & $OpenSslPath pkeyutl -sign -rawin -inkey $key -in $signingInput -out $rawSignature
    if ($LASTEXITCODE -ne 0) { throw "update manifest signing failed (exit $LASTEXITCODE)" }
    $signature = [IO.File]::ReadAllBytes($rawSignature)
    if ($signature.Length -ne 64) { throw "expected a 64-byte Ed25519 signature" }
    $hex = ([BitConverter]::ToString($signature)).Replace("-", "").ToLowerInvariant()
    [IO.File]::WriteAllText([IO.Path]::GetFullPath($signaturePath), "stet-update-ed25519 1`nsignature $hex`n")
    $verification += "--release"
}
& cargo run --quiet --locked --manifest-path (Join-Path $RepoRoot "Cargo.toml") -p stet-v2-update -- verify $PayloadDir @verification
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
if ($Release) {
    Write-Host "manifest signature: verified against the compiled release key"
} else {
    Write-Host "signature: unsigned development archive"
}
