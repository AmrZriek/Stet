<#
.SYNOPSIS
  Publish one release build into dist/ as an immutable, hashed artifact.

.DESCRIPTION
  dist/ is the single obvious place a runnable build lives. A build directory is
  never rebuilt in place: a new build is a new directory, and dist/current.json
  is flipped atomically to point at it. That is what makes an artifact identity
  (commit + built_at + SHA-256 set) survive later work; rebuilding target/release
  in place is what silently invalidated two committed hashes already.

  The script validates, copies byte-identically into a staging directory, re-hashes
  every copy, and only then moves the directory into place and flips current.json.
  It never deletes or overwrites an existing build directory.

.PARAMETER BuiltDir
  Directory holding the four release executables produced by
  cargo build --release --workspace --locked.

.PARAMETER Commit
  Source commit the build corresponds to (7-40 lowercase hex characters).

.PARAMETER BuiltAt
  ISO-8601 timestamp of the build, with offset. Used for the directory name.

.PARAMETER ApprovedBy
  Optional. Who accepted this build as the current one.

.PARAMETER AllowDirty
  Publish even though the git tree has uncommitted changes. The modified paths are
  recorded in MANIFEST.json as source.dirty_paths so the artifact is never mistaken
  for a clean-commit build.

.PARAMETER DryRun
  Validate and hash only. Writes nothing, moves nothing.

.EXAMPLE
  pwsh -NoProfile -File tools/release/publish-build.ps1 -BuiltDir ".runtime/repair-2026-10-23/candidate-target/release" -Commit de0e65f -BuiltAt "2026-10-23T17:09:00+04:00" -AllowDirty

.NOTES
  Exit 0 = published (or dry run validated). 1 = validation failed.
  2 = copied hash did not match source. 3 = destination already exists.
#>
[CmdletBinding()]
param(
  [Parameter(Mandatory = $true)][string] $BuiltDir,
  [Parameter(Mandatory = $true)][string] $Commit,
  [Parameter(Mandatory = $true)][string] $BuiltAt,
  [string] $ApprovedBy = "",
  [string] $BuildCommand = "cargo build --release --workspace --locked",
  [string] $Branch = "",
  [string] $ProfileRelease = "%LOCALAPPDATA%/Stet/V2",
  [string] $ProfileDevelopment = ".runtime/profiles/p3-desktop",
  [string] $BackendCatalogId = "llama-b12359-cuda-12.4-x64",
  [string] $Verified = "not verified",
  [switch] $AllowDirty,
  [switch] $DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$DesktopName = "stet-v2-desktop.exe"
$HelperNames = @("stet-v2-uia.exe", "stet-v2-clipboard.exe", "stet-v2-update.exe")
$Required = @($DesktopName) + $HelperNames

function Fail([string]$message, [int]$code = 1) {
  [Console]::Error.WriteLine("publish-build: FAILED - $message")
  exit $code
}
function Note([string]$message) { Write-Output $message }
function Get-Sha256([string]$path) {
  (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash.ToLowerInvariant()
}

# ---- Resolve the repository root from this script own location ------------------
$repoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot "..\..")).Path
$distRoot = Join-Path $repoRoot "dist"
Note "repository : $repoRoot"
Note "dist       : $distRoot"

# ---- Validate inputs ------------------------------------------------------------
if ($Commit -notmatch "^[0-9a-f]{7,40}$") { Fail "Commit must be 7-40 lowercase hex characters, got [$Commit]." }
$builtAtValue = [DateTimeOffset]::MinValue
if (-not [DateTimeOffset]::TryParse($BuiltAt, [ref]$builtAtValue)) {
  Fail "BuiltAt must be an ISO-8601 timestamp with offset, got [$BuiltAt]."
}

$builtDirFull = (Resolve-Path -LiteralPath $BuiltDir -ErrorAction SilentlyContinue)
if (-not $builtDirFull) { Fail "BuiltDir does not exist: $BuiltDir" }
$builtDirFull = $builtDirFull.Path
Note "source dir : $builtDirFull"

$missing = @()
foreach ($name in $Required) {
  $candidate = Join-Path $builtDirFull $name
  if (-not (Test-Path -LiteralPath $candidate -PathType Leaf)) { $missing += $name; continue }
  if ((Get-Item -LiteralPath $candidate).Length -le 0) { $missing += "$name (0 bytes)" }
}
if ($missing.Count -gt 0) { Fail ("missing or empty required executables: " + ($missing -join ", ")) }

# ---- Git identity: refuse a dirty tree unless the caller says so -----------------
$dirtyPaths = @()
Push-Location $repoRoot
try {
  $null = & git rev-parse --is-inside-work-tree 2>$null
  if ($LASTEXITCODE -ne 0) { Fail "not inside a git work tree; artifact identity cannot be established." }
  $statusLines = @(& git status --porcelain 2>$null)
  foreach ($line in $statusLines) {
    if ([string]::IsNullOrWhiteSpace($line)) { continue }
    $dirtyPaths += $line.Substring(2).Trim()
  }
  if (-not $Branch) { $Branch = (& git rev-parse --abbrev-ref HEAD).Trim() }
} finally { Pop-Location }

$dirty = $dirtyPaths.Count -gt 0
if ($dirty -and -not $AllowDirty) {
  Fail ("git tree is dirty ({0} path(s)); commit or pass -AllowDirty. First: {1}" -f $dirtyPaths.Count, $dirtyPaths[0])
}
if ($dirty) { Note "WARNING    : publishing a DIRTY tree; dirty paths are recorded in MANIFEST.json" }

# ---- Compute identity and destination -------------------------------------------
$shortSha = $Commit.Substring(0, 7)
$stamp = $builtAtValue.ToString("yyyyMMddTHHmmss")
$buildId = "build-$shortSha-$stamp"
$destination = Join-Path $distRoot $buildId
if (Test-Path -LiteralPath $destination) {
  Fail "destination already exists and is never overwritten: $destination" 3
}

# ---- Hash the sources -----------------------------------------------------------
$sources = [ordered]@{}
foreach ($name in $Required) {
  $path = Join-Path $builtDirFull $name
  $sources[$name] = @{ path = $path; bytes = (Get-Item -LiteralPath $path).Length; sha256 = (Get-Sha256 $path) }
}

Note ""
Note "source SHA-256:"
foreach ($name in $Required) { Note ("  {0,-26} {1,10} B  {2}" -f $name, $sources[$name].bytes, $sources[$name].sha256) }

if ($DryRun) {
  Note ""
  Note "DRY RUN   : would create $destination"
  Note "DRY RUN   : would write $destination\MANIFEST.json"
  Note "DRY RUN   : would write $distRoot\current.json pointing at $buildId"
  Note "DRY RUN   : nothing was written"
  exit 0
}

# ---- Stage, verify, then move into place ----------------------------------------
if (-not (Test-Path -LiteralPath $distRoot)) { New-Item -ItemType Directory -Path $distRoot | Out-Null }
$staging = Join-Path $distRoot (".staging-$buildId")
if (Test-Path -LiteralPath $staging) { Fail "staging directory left behind by an earlier run: $staging" }
New-Item -ItemType Directory -Path $staging | Out-Null

foreach ($name in $Required) {
  Copy-Item -LiteralPath $sources[$name].path -Destination (Join-Path $staging $name)
}

$mismatch = @()
foreach ($name in $Required) {
  $copied = Join-Path $staging $name
  if (-not (Test-Path -LiteralPath $copied)) { $mismatch += "$name (missing)"; continue }
  $copiedHash = Get-Sha256 $copied
  if ($copiedHash -ne $sources[$name].sha256) { $mismatch += "$name ($copiedHash != $($sources[$name].sha256))" }
}
if ($mismatch.Count -gt 0) {
  Fail ("copied bytes do not match source; staging left at $staging for inspection: " + ($mismatch -join "; ")) 2
}

$manifest = [ordered]@{
  schema        = 1
  product       = "Stet V2"
  build_id      = $buildId
  source        = [ordered]@{
    commit      = $Commit
    branch      = $Branch
    dirty       = $dirty
    dirty_paths = @($dirtyPaths)
  }
  built_at      = $builtAtValue.ToString("yyyy-MM-ddTHH:mm:ssK")
  build_command = $BuildCommand
  built_from    = $builtDirFull
  exe           = [ordered]@{ path = $DesktopName; bytes = $sources[$DesktopName].bytes; sha256 = $sources[$DesktopName].sha256 }
  helpers       = @(
    foreach ($name in $HelperNames) {
      [ordered]@{ path = $name; bytes = $sources[$name].bytes; sha256 = $sources[$name].sha256 }
    }
  )
  backend       = [ordered]@{
    catalog_id         = $BackendCatalogId
    shipped_beside_exe = $false
    resolved_by        = "app artifact catalog; resolved into the profile runtime directory at first load"
  }
  profile       = [ordered]@{ release = $ProfileRelease; development = $ProfileDevelopment }
  command       = "$buildId/$DesktopName"
  verified      = $Verified
  approved_by   = $ApprovedBy
}
$manifestPath = Join-Path $staging "MANIFEST.json"
$manifest | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $manifestPath -Encoding UTF8

# Move staging -> final. Same volume, so this is a rename, not a copy.
Move-Item -LiteralPath $staging -Destination $destination

# Write current.json atomically: temp file, then a single move over the target.
$currentRecord = [ordered]@{
  schema      = 1
  build       = $buildId
  desktop     = "$buildId/$DesktopName"
  manifest    = "$buildId/MANIFEST.json"
  commit      = $Commit
  built_at    = $builtAtValue.ToString("yyyy-MM-ddTHH:mm:ssK")
  updated_at  = [DateTimeOffset]::Now.ToString("yyyy-MM-ddTHH:mm:ssK")
  approved_by = $ApprovedBy
}
$currentPath = Join-Path $distRoot "current.json"
$tempPath = Join-Path $distRoot ".current.json.tmp"
$currentRecord | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $tempPath -Encoding UTF8
Move-Item -LiteralPath $tempPath -Destination $currentPath -Force

# ---- Report ---------------------------------------------------------------------
Note ""
Note "published  : $destination"
Note "current    : $currentPath -> $buildId"
Note ""
Note "published SHA-256 (re-verified after copy):"
foreach ($name in $Required) {
  Note ("  {0,-26} {1,10} B  {2}" -f $name, $sources[$name].bytes, (Get-Sha256 (Join-Path $destination $name)))
}
if ($dirty) {
  Note ""
  Note "NOTE       : source tree was dirty at publish time; MANIFEST.json records $($dirtyPaths.Count) path(s)."
  Note "             This executable cannot be attributed to a clean commit for this build."
}
exit 0
