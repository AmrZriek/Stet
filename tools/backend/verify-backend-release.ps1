#Requires -Version 7.0
<#
.SYNOPSIS
    Download, hash, extract and exercise a llama.cpp Windows backend release.

.DESCRIPTION
    This is the slow half of the backend pipeline. It resolves one release, downloads
    the reviewed CPU, CUDA 12 and CUDA 12 runtime archives into a per-tag cache,
    verifies every byte against GitHub's published digest and the catalog, extracts
    into fresh directories, measures the ZIP inventory against the extraction policy
    in downloads.rs, and runs tools/backend/matrix.py against the real binaries.

    Reports are written to .runtime/backend-verify/<timestamp>/ as JSON and Markdown.
    Nothing is ever deleted or overwritten. A repeated run downloads only what is
    missing and extracts into a new directory.

    -UpdateCatalog rewrites the reviewed pin, IDs, URLs, hashes and build label in
    crates/stet-desktop/src/artifact_catalog.rs, but only after the matrix passed and
    every archive was hash-verified. -AcceptExtractionBounds additionally rewrites
    the reviewed inventory limits in downloads.rs and its test. The edit is validated
    by re-parsing the candidate file before it is written. Nothing is staged/committed.

    Exit codes: 0 CURRENT, 1 UPDATE_AVAILABLE, 2 CODE_CHANGE_REQUIRED, 3 BLOCKED.
#>
[CmdletBinding()]
param(
    [ValidateSet("release", "nightly")]
    [string] $Channel = "release",

    # Exact b<number> tag. Defaults to the newest build designated by the channel.
    [string] $Tag,

    [switch] $SkipDownload,
    [switch] $SkipMatrix,
    [switch] $UpdateCatalog,
    [switch] $AcceptExtractionBounds,

    [string] $BuildLabel,
    [string] $ModelPath,
    [string] $BaselineHelp,

    [string] $CatalogPath,
    [string] $DownloadsSource,
    [string] $Workspace = ".runtime/scratch/backend-verify",
    [string] $ReportRoot = ".runtime/backend-verify",
    [switch] $Quiet
)

. (Join-Path $PSScriptRoot "backend-common.ps1")

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "../..")).Path
if (-not $CatalogPath) { $CatalogPath = Join-Path $repoRoot "crates/stet-desktop/src/artifact_catalog.rs" }
if (-not $DownloadsSource) { $DownloadsSource = Join-Path $repoRoot "crates/stet-desktop/src/downloads.rs" }
if (-not [IO.Path]::IsPathRooted($Workspace)) { $Workspace = Join-Path $repoRoot $Workspace }
if (-not [IO.Path]::IsPathRooted($ReportRoot)) { $ReportRoot = Join-Path $repoRoot $ReportRoot }

$modelUrl = "https://huggingface.co/ggml-org/models/resolve/main/tinyllamas/stories260K.gguf"
$modelBytes = [uint64]1185376
$modelSha256 = "270cba1bd5109f42d03350f60406024560464db173c0e387d91f0426d3bd256d"

$script:checks = [System.Collections.Generic.List[object]]::new()
$runDirectory = New-StetRunDirectory -Root $ReportRoot

function Add-Check {
    param(
        [Parameter(Mandatory = $true)][string] $Name,
        [Parameter(Mandatory = $true)][bool] $Ok,
        [string] $Detail = "",
        [ValidateSet("block", "code", "update", "info")]
        [string] $Severity = "code"
    )
    $script:checks.Add([pscustomobject]@{
        name     = $Name
        ok       = $Ok
        severity = $Severity
        detail   = $Detail
    })
}

function Add-AssetCheck {
    param(
        [Parameter(Mandatory = $true)][string] $Name,
        [Parameter(Mandatory = $true)][bool] $Ok,
        [string] $Detail = "",
        [ValidateSet("block", "code", "info")]
        [string] $Severity = "code"
    )
    Add-Check -Name $Name -Ok $Ok -Detail $Detail -Severity $Severity
}

function Get-DigestFromAsset {
    param($Asset)
    if (-not $Asset) { return $null }
    if (-not $Asset.PSObject.Properties['digest']) { return $null }
    if ([string]$Asset.digest -match '^sha256:([0-9a-fA-F]{64})$') { return $Matches[1].ToLowerInvariant() }
    return $null
}

function Set-RustField {
    param(
        [Parameter(Mandatory = $true)][string] $Body,
        [Parameter(Mandatory = $true)][string] $Field,
        [Parameter(Mandatory = $true)][string] $Literal
    )
    $pattern = "(?m)^(?<lead>\s*$([regex]::Escape($Field)):\s*).*?(?<tail>,?)[ \t]*$"
    return [regex]::Replace($Body, $pattern, {
            param($match) $match.Groups['lead'].Value + $Literal + $match.Groups['tail'].Value
        })
}

function Get-BuildLabelFor {
    param([string] $Explicit, $MatrixReport, [string] $TargetTag)
    if ($Explicit) { return $Explicit }
    if (-not $MatrixReport -or $TargetTag -notmatch '^b(\d+)$') { return $null }
    $digits = $Matches[1]
    $version = [string]$MatrixReport.version.version
    if ($version -match '^(?<base>\d+\.\d+\.\d+)-dev$') {
        return "$($Matches['base'])-dev$digits"
    }
    return $null
}

function Get-RoleArtifact {
    param($Catalog, [string] $Role)
    $kind = if ($Role -eq "Cudart") { "Cuda12Runtime" } else { $Role }
    return @($Catalog.Backends | Where-Object { $_.Backend -eq $kind })[0]
}

function Get-RoleAsset {
    param($Release, [string] $Role, [string] $Tag)
    return Find-StetReleaseAsset -Assets $Release.Assets -Role $Role -Tag $Tag
}

function Read-MatrixReport {
    param([string] $Path)
    if (-not (Test-Path -LiteralPath $Path)) { return $null }
    return Get-Content -LiteralPath $Path -Raw | ConvertFrom-Json
}

function Write-VerifyMarkdown {
    param(
        [Parameter(Mandatory = $true)] $Report,
        [Parameter(Mandatory = $true)][string] $Path
    )

    $escape = { param([string] $Value) ($Value -replace '\|', '\|' -replace "`r?`n", ' ') }
    $lines = [System.Collections.Generic.List[string]]::new()
    $lines.Add("# Backend release verification: $($Report.tag)")
    $lines.Add("")
    $lines.Add("- Verdict: **$($Report.verdict)**")
    $lines.Add("- Reason: $($Report.reason)")
    $lines.Add("- Generated: $($Report.generated_utc)")
    $lines.Add("- Channel: $($Report.channel)")
    $lines.Add("- Catalog pin: $($Report.catalog_pin)")
    if ($Report.release) {
        $lines.Add("- Release: $($Report.release.version_tag) designates $($Report.release.tag), commit $($Report.release.commit), published $($Report.release.published_at)")
    }
    if ($Report.matrix) {
        $lines.Add("- Matrix report: ``$($Report.matrix.report)``")
    }
    $lines.Add("")
    $lines.Add("## Checks")
    $lines.Add("")
    $lines.Add("| Result | Severity | Check | Detail |")
    $lines.Add("|---|---|---|---|")
    foreach ($check in $Report.checks) {
        $mark = if ($check.ok) { "PASS" } else { "FAIL" }
        $lines.Add("| $mark | $($check.severity) | $(& $escape $check.name) | $(& $escape $check.detail) |")
    }
    if ($Report.update -and $Report.update.applied) {
        $lines.Add("")
        $lines.Add("FAIL rows above describe the catalog before this run applied its reviewed update; the post-update fast check result is reported separately.")
    }
    $lines.Add("")
    $lines.Add("## Assets")
    $lines.Add("")
    $lines.Add("| Role | File | Bytes | SHA-256 | GitHub digest | Catalog |")
    $lines.Add("|---|---|---|---|---|---|")
    foreach ($asset in $Report.assets) {
        $catalogState = if ($asset.PSObject.Properties['catalog_state']) { $asset.catalog_state } else { "" }
        $lines.Add("| $($asset.role) | $($asset.name) | $($asset.bytes) | ``$($asset.sha256)`` | ``$($asset.github_digest)`` | $catalogState |")
    }
    $lines.Add("")
    $lines.Add("## Extraction policy")
    $lines.Add("")
    $lines.Add("| Role | Entries | Max entry | Total | Limit entries | Limit max entry | Limit total | Result |")
    $lines.Add("|---|---|---|---|---|---|---|---|")
    foreach ($row in $Report.extraction) {
        $lines.Add("| $($row.role) | $($row.entries) | $($row.max_entry) | $($row.total) | $($row.limit_entries) | $($row.limit_max_entry) | $($row.limit_total) | $($row.result) |")
    }
    $lines.Add("")
    if ($Report.matrix) {
        $lines.Add("## Matrix")
        $lines.Add("")
        $lines.Add("- Scenarios: $($Report.matrix.scenarios)")
        $lines.Add("- Checks: $($Report.matrix.passed_checks) passed, $($Report.matrix.failed_checks) failed")
        $lines.Add("- CUDA: $($Report.matrix.cuda_status)")
        $lines.Add("")
        $lines.Add("| Scenario | Result | Checks | Failed |")
        $lines.Add("|---|---|---|---|")
        foreach ($scenario in $Report.matrix.detail) {
            $lines.Add("| $($scenario.name) | $($scenario.result) | $($scenario.checks) | $($scenario.failed) |")
        }
        $lines.Add("")
        $lines.Add("## Required flags")
        $lines.Add("")
        $lines.Add("- Present: $($Report.flags.present)")
        $lines.Add("- Missing: $($Report.flags.missing -join ', ')")
        $lines.Add("- Added vs baseline ($($Report.flags.baseline_pin)): $($Report.flags.added -join ', ')")
        $lines.Add("- Removed vs baseline ($($Report.flags.baseline_pin)): $($Report.flags.removed -join ', ')")
        $lines.Add("")
    }
    $lines.Add("## Files changed")
    $lines.Add("")
    if (@($Report.changed).Count -eq 0) {
        $lines.Add("None.")
    } else {
        foreach ($changedPath in $Report.changed) { $lines.Add("- ``$changedPath``") }
    }
    $lines.Add("")
    $lines.Add("## Next")
    $lines.Add("")
    foreach ($line in $Report.next) { $lines.Add("- $line") }
    $lines.Add("")

    [IO.File]::WriteAllText($Path, ($lines -join "`n"), [Text.UTF8Encoding]::new($false))
}

# ---------------------------------------------------------------- catalog

$catalog = $null
try {
    $catalog = Get-StetCatalog -Path $CatalogPath
    Add-Check -Name "catalog parses" -Ok $true -Detail "$($catalog.Backends.Count) backends pinned to $($catalog.Pin)"
} catch {
    Add-Check -Name "catalog parses" -Ok $false -Detail $_.Exception.Message -Severity "code"
}

$oldPin = if ($catalog) { $catalog.Pin } else { $null }

# The working tree can already carry the candidate pin, for example right after
# -UpdateCatalog. Diffing that pin against itself would report "no flags changed"
# for every bump, so the evolution baseline is the last committed pin instead.
$baselinePin = $oldPin
$baselineSource = "working tree"
try {
    $headCatalog = (& git -C $repoRoot show "HEAD:crates/stet-desktop/src/artifact_catalog.rs" 2>$null) -join "`n"
    if ($LASTEXITCODE -eq 0 -and $headCatalog -match 'source_revision:\s*"(b\d+)"') {
        $baselinePin = $Matches[1]
        $baselineSource = "HEAD"
    }
} catch {
    # A repository without a committed catalog still has the working-tree pin.
}

# ---------------------------------------------------------------- target

if (-not $catalog) {
    $report = [pscustomobject]@{
        schema = "stet.backend.verify.v1"; tool = "verify-backend-release"
        generated_utc = (Get-Date).ToUniversalTime().ToString("o"); channel = $Channel
        tag = $Tag; catalog_pin = $null; release = $null; assets = @(); extraction = @()
        matrix = $null; flags = $null; checks = $script:checks
        verdict = "CODE_CHANGE_REQUIRED"; reason = "catalog parses"
        changed = @(); next = @("Fix crates/stet-desktop/src/artifact_catalog.rs, then re-run.")
    }
    Save-StetJson -Value $report -Path (Join-Path $runDirectory "verify.json")
    Write-VerifyMarkdown -Report $report -Path (Join-Path $runDirectory "verify.md")
    Write-StetVerdict -Verdict $report.verdict -Reason $report.reason
    exit (Get-StetVerdictExitCode $report.verdict)
}

$release = $null
$designated = $null
$latestDesignated = $null
try {
    $channelInfo = Get-LlamaLatestRelease -Channel $Channel
    $latestDesignated = $channelInfo.Tag
    if ($Tag) {
        if ($Tag -notmatch '^b\d+$') { throw "-Tag must be a build tag such as b11669, got '$Tag'." }
        $release = Get-LlamaReleaseByTag $Tag
        $designated = $Tag
        Add-Check -Name "target resolves" -Ok $true `
            -Detail "explicit $Tag, commit $($release.target_commitish), published $($release.published_at)"
    } else {
        $release = $channelInfo.SourceRelease
        $designated = $channelInfo.Tag
        $how = if ($channelInfo.VersionTag -ne $channelInfo.Tag) {
            "release $($channelInfo.VersionTag) designates nightly $($channelInfo.Tag)"
        } else {
            "release $($channelInfo.Tag)"
        }
        Add-Check -Name "target resolves" -Ok $true `
            -Detail "$how, commit $($release.target_commitish), published $($release.published_at)"
    }
} catch {
    Add-Check -Name "target resolves" -Ok $false -Detail $_.Exception.Message -Severity "block"
}

# Reports must be written even when resolution fails.
if (-not $release) {
    $failed = @($script:checks | Where-Object { -not $_.ok })
    $verdict = if (@($failed | Where-Object severity -eq "block").Count -gt 0) { "BLOCKED" } else { "CODE_CHANGE_REQUIRED" }
    $report = [pscustomobject]@{
        schema = "stet.backend.verify.v1"; tool = "verify-backend-release"
        generated_utc = (Get-Date).ToUniversalTime().ToString("o"); channel = $Channel
        tag = $Tag; catalog_pin = $oldPin; release = $null; assets = @(); extraction = @()
        matrix = $null; flags = $null; checks = $script:checks
        verdict = $verdict; reason = (($failed | ForEach-Object { $_.name }) -join "; ")
        changed = @(); next = @("Resolve the upstream failure and re-run.")
    }
    Save-StetJson -Value $report -Path (Join-Path $runDirectory "verify.json")
    Write-VerifyMarkdown -Report $report -Path (Join-Path $runDirectory "verify.md")
    Write-StetVerdict -Verdict $verdict -Reason $report.reason
    exit (Get-StetVerdictExitCode $verdict)
}

$tag = [string]$release.tag_name
$tagNumber = if ($tag -match '^b(\d+)$') { [int]$Matches[1] } else { 0 }
$tagRoot = Join-Path $Workspace $tag
New-Item -ItemType Directory -Path $tagRoot -Force | Out-Null

# ---------------------------------------------------------------- assets

$roles = @("Cpu", "Cuda12Backend", "Cuda12Runtime")
$assets = @()
$assetFailures = [System.Collections.Generic.List[string]]::new()

foreach ($role in $roles) {
    $expectedName = Get-StetExpectedAssetName -Role $role -Tag $tag
    $asset = Get-RoleAsset -Release $release -Role $role -Tag $tag
    if (-not $asset) {
        $assetFailures.Add("$tag has no asset matching $expectedName")
        continue
    }
    if ($asset.name -ne $expectedName) {
        $assetFailures.Add("asset naming changed: expected $expectedName, found $($asset.name) (artifact_catalog.rs)")
    }
    $assets += [pscustomobject]@{
        Role = $role; Asset = $asset; Name = [string]$asset.name
        Bytes = [uint64]$asset.size; GithubDigest = Get-DigestFromAsset $asset
    }
}
if ($assetFailures.Count -eq 0) {
    Add-Check -Name "release assets" -Ok $true -Detail "all three reviewed assets are present with the expected names"
} else {
    foreach ($failure in $assetFailures) {
        Add-Check -Name "release assets" -Ok $false -Detail $failure -Severity "code"
    }
}
if ($assets.Count -ne 3) {
    $reason = "cannot continue without all three archived assets"
    foreach ($missing in $assetFailures) { Write-Host "  $missing" -ForegroundColor Red }
    $report = [pscustomobject]@{
        schema = "stet.backend.verify.v1"; tool = "verify-backend-release"
        generated_utc = (Get-Date).ToUniversalTime().ToString("o"); channel = $Channel
        tag = $tag; catalog_pin = $oldPin
        release = [pscustomobject]@{ version_tag = $channelInfo.VersionTag; tag = $tag; commit = [string]$release.target_commitish; published_at = [string]$release.published_at }
        assets = @(); extraction = @(); matrix = $null; flags = $null
        checks = $script:checks; verdict = "CODE_CHANGE_REQUIRED"; reason = $reason
        changed = @(); next = @("Update the asset naming or supply the missing release asset.")
    }
    Save-StetJson -Value $report -Path (Join-Path $runDirectory "verify.json")
    Write-VerifyMarkdown -Report $report -Path (Join-Path $runDirectory "verify.md")
    Write-StetVerdict -Verdict $report.verdict -Reason $reason
    exit (Get-StetVerdictExitCode $report.verdict)
}

# ---------------------------------------------------------------- download
# Skipped entirely by -SkipDownload; cached archives are re-hashed regardless.

$downloadDirectory = Join-Path $tagRoot "assets"
$verified = @()
foreach ($entry in $assets) {
    $cachedPath = Join-Path $downloadDirectory $entry.Name
    $path = $null
    $downloaded = $false
    if (Test-Path -LiteralPath $cachedPath) {
        $path = $cachedPath
    } elseif ($SkipDownload) {
        Add-AssetCheck -Name "cached archive: $($entry.Role)" -Ok $false `
            -Detail "missing $cachedPath; run without -SkipDownload" -Severity "block"
        continue
    } else {
        try {
            $received = Receive-StetAsset -Asset $entry.Asset -Directory $downloadDirectory
            $path = $received.Path
            $downloaded = $received.Downloaded
        } catch {
            Add-AssetCheck -Name "download: $($entry.Role)" -Ok $false -Detail $_.Exception.Message -Severity "block"
            continue
        }
    }

    $actualBytes = [uint64](Get-Item -LiteralPath $path).Length
    $actualHash = Get-StetSha256 -Path $path
    $sizeOk = ($actualBytes -eq $entry.Bytes)
    Add-AssetCheck -Name "size: $($entry.Role)" -Ok $sizeOk `
        -Detail "$actualBytes bytes on disk vs $($entry.Bytes) published" `
        -Severity $(if ($sizeOk) { "info" } else { "block" })
    $digest = $entry.GithubDigest
    if ($digest) {
        $hashOk = ($actualHash -eq $digest)
        Add-AssetCheck -Name "sha256: $($entry.Role)" -Ok $hashOk `
            -Detail "$actualHash vs GitHub $digest" `
            -Severity $(if ($hashOk) { "info" } else { "block" })
    } else {
        Add-AssetCheck -Name "sha256: $($entry.Role)" -Ok $true `
            -Detail "$actualHash (GitHub published no digest to compare)" -Severity "info"
    }

    if ($oldPin -eq $tag) {
        $artifact = Get-RoleArtifact -Catalog $catalog -Role $entry.Role
        $bytesOk = ($actualBytes -eq $artifact.ExpectedBytes)
        Add-AssetCheck -Name "catalog bytes: $($entry.Role)" -Ok $bytesOk `
            -Detail "catalog $($artifact.ExpectedBytes) vs $actualBytes (artifact_catalog.rs)"
        $hashOk = ($actualHash -eq $artifact.ExpectedSha256)
        Add-AssetCheck -Name "catalog sha256: $($entry.Role)" -Ok $hashOk `
            -Detail "catalog $($artifact.ExpectedSha256) vs $actualHash (artifact_catalog.rs)"
    }

    $verified += [pscustomobject]@{
        Role = $entry.Role; Path = $path; Name = $entry.Name; Bytes = $actualBytes
        Sha256 = $actualHash; GithubDigest = $digest; Downloaded = $downloaded
        ExpectedBytes = $entry.Bytes
    }
}

if ($verified.Count -ne 3) {
    $failed = @($script:checks | Where-Object { -not $_.ok })
    $verdict = if (@($failed | Where-Object severity -eq "block").Count -gt 0) { "BLOCKED" } else { "CODE_CHANGE_REQUIRED" }
    $report = [pscustomobject]@{
        schema = "stet.backend.verify.v1"; tool = "verify-backend-release"
        generated_utc = (Get-Date).ToUniversalTime().ToString("o"); channel = $Channel
        tag = $tag; catalog_pin = $oldPin
        release = [pscustomobject]@{ version_tag = $channelInfo.VersionTag; tag = $tag; commit = [string]$release.target_commitish; published_at = [string]$release.published_at }
        assets = @($verified); extraction = @(); matrix = $null; flags = $null
        checks = $script:checks; verdict = $verdict
        reason = "only $($verified.Count)/3 archives were available"; changed = @()
        next = @("Make all three archives available, then re-run.")
    }
    Save-StetJson -Value $report -Path (Join-Path $runDirectory "verify.json")
    Write-VerifyMarkdown -Report $report -Path (Join-Path $runDirectory "verify.md")
    Write-StetVerdict -Verdict $verdict -Reason $report.reason
    exit (Get-StetVerdictExitCode $verdict)
}

# ---------------------------------------------------------------- inventory

$policy = Get-StetExtractionPolicy -DownloadsSource $DownloadsSource
$inventory = @()
foreach ($entry in $verified) {
    $zip = Get-StetZipInventory -Zip $entry.Path
    $limit = $policy[$entry.Role]
    $entriesOk = ($zip.Entries -le $limit.Entries)
    $maxOk = ($zip.MaxEntry -le $limit.MaxEntry)
    $totalOk = ($zip.Total -le $limit.Total)
    $ok = ($entriesOk -and $maxOk -and $totalOk)
    $detail = "entries $($zip.Entries)/$($limit.Entries), max entry $($zip.MaxEntry)/$($limit.MaxEntry), total $($zip.Total)/$($limit.Total)"
    Add-AssetCheck -Name "extraction policy: $($entry.Role)" -Ok $ok -Detail $detail
    if (-not $ok) {
        Add-Check -Name "extraction bounds need review" -Ok $false `
            -Detail "$($entry.Name) exceeds downloads.rs (artifact_catalog.rs + downloads.rs): $detail" -Severity "code"
    }
    $inventory += [pscustomobject]@{
        role = $entry.Role; file = $entry.Name; entries = $zip.Entries
        max_entry = $zip.MaxEntry; total = $zip.Total
        limit_entries = $limit.Entries; limit_max_entry = $limit.MaxEntry; limit_total = $limit.Total
        result = if ($ok) { "PASS" } else { "FAIL" }
    }
}

# ---------------------------------------------------------------- extract

$extractRoot = New-StetFreshDirectory -Parent $tagRoot -Stem ("extract-" + (Get-Date -Format "yyyyMMdd-HHmmss"))
$paths = @{}
foreach ($entry in $verified) {
    $stem = if ($entry.Role -eq "Cuda12Backend") { "cuda" } elseif ($entry.Role -eq "Cuda12Runtime") { "cudart" } else { "cpu" }
    try {
        $paths[$entry.Role] = Expand-StetZip -Zip $entry.Path -Parent $extractRoot -Stem $stem
    } catch {
        Add-Check -Name "extract: $($entry.Role)" -Ok $false -Detail $_.Exception.Message -Severity "block"
    }
}
$cpuServer = Join-Path $paths["Cpu"] "llama-server.exe"
$serveExe = Join-Path $paths["Cpu"] "llama.exe"
$cudaServer = Join-Path $paths["Cuda12Backend"] "llama-server.exe"
$cudartDirectory = $paths["Cuda12Runtime"]
foreach ($path in @($cpuServer, $serveExe, $cudaServer)) {
    $present = $path -and (Test-Path -LiteralPath $path)
    Add-AssetCheck -Name "executable: $(Split-Path -Leaf (Split-Path -Parent $path))/$(Split-Path -Leaf $path)" -Ok $present `
        -Detail $path -Severity $(if ($present) { "info" } else { "block" })
}

# ---------------------------------------------------------------- model

$model = $null
if ($ModelPath) {
    $model = (Resolve-Path -LiteralPath $ModelPath).Path
    Add-Check -Name "model" -Ok $true -Detail "caller supplied $model" -Severity "info"
} else {
    $modelDirectory = Join-Path $tagRoot "models"
    New-Item -ItemType Directory -Path $modelDirectory -Force | Out-Null
    $model = Join-Path $modelDirectory "stories260K.gguf"
    if (-not (Test-Path -LiteralPath $model)) {
        try {
            $part = "$model.part"
            & curl.exe --fail --location --retry 3 --no-progress-meter -o $part $modelUrl
            if ($LASTEXITCODE -ne 0) { throw "curl failed ($LASTEXITCODE) for $modelUrl; partial kept at $part" }
            if (Test-Path -LiteralPath $model) { throw "model appeared while downloading; new bytes kept at $part" }
            Move-Item -LiteralPath $part -Destination $model
        } catch {
            Add-Check -Name "model" -Ok $false -Detail $_.Exception.Message -Severity "block"
        }
    }
    if (Test-Path -LiteralPath $model) {
        $modelHash = Get-StetSha256 -Path $model
        $modelOk = ($modelHash -eq $modelSha256)
        Add-Check -Name "model" -Ok $modelOk `
            -Detail "$model ($((Get-Item -LiteralPath $model).Length) bytes, sha256 $modelHash)" `
            -Severity $(if ($modelOk) { "info" } else { "block" })
    }
}

# ---------------------------------------------------------------- baseline

if (-not $BaselineHelp -and $baselinePin) {
    foreach ($candidate in @(
            (Join-Path $Workspace "$baselinePin/help.txt"),
            (Join-Path $Workspace "$baselinePin/cpu/help.txt")
        )) {
        if (Test-Path -LiteralPath $candidate) { $BaselineHelp = (Resolve-Path -LiteralPath $candidate).Path; break }
    }
}
if ($BaselineHelp) {
    $exists = Test-Path -LiteralPath $BaselineHelp
    Add-Check -Name "baseline help" -Ok $exists -Detail $BaselineHelp -Severity $(if ($exists) { "info" } else { "block" })
}

# ---------------------------------------------------------------- matrix

$matrix = $null
$matrixPassed = $false
$matrixPath = Join-Path $runDirectory "matrix.json"

if ($SkipMatrix) {
    Add-Check -Name "matrix" -Ok $true -Detail "skipped by -SkipMatrix; catalog update is disabled" -Severity "info"
} elseif (-not (Test-Path -LiteralPath $cpuServer)) {
    Add-Check -Name "matrix" -Ok $false -Detail "CPU llama-server.exe is missing at $cpuServer" -Severity "block"
} elseif (-not (Test-Path -LiteralPath $model)) {
    Add-Check -Name "matrix" -Ok $false -Detail "matrix model is missing at $model" -Severity "block"
} else {
    $work = New-StetFreshDirectory -Parent $runDirectory -Stem "matrix-work"
    $matrixArgs = @(
        (Join-Path $PSScriptRoot "matrix.py"),
        "--server", $cpuServer,
        "--model", $model,
        "--out", $matrixPath,
        "--work", $work
    )
    if (Test-Path -LiteralPath $cudaServer) { $matrixArgs += @("--cuda-server", $cudaServer) }
    if ($cudartDirectory -and (Test-Path -LiteralPath $cudartDirectory)) { $matrixArgs += @("--cudart", $cudartDirectory) }
    if (Test-Path -LiteralPath $serveExe) { $matrixArgs += @("--serve-exe", $serveExe) }
    if ($BaselineHelp -and (Test-Path -LiteralPath $BaselineHelp)) { $matrixArgs += @("--baseline-help", $BaselineHelp) }
    $matrixArgs += "--cuda-expected"

    $matrixLog = Join-Path $runDirectory "matrix.log"
    Write-Host "  running matrix against $cpuServer ..." -ForegroundColor DarkGray
    $matrixOutput = & python @matrixArgs 2>&1
    $matrixExit = $LASTEXITCODE
    $matrixOutput | Set-Content -LiteralPath $matrixLog -Encoding utf8
    $matrix = Read-MatrixReport -Path $matrixPath

    if ($matrixExit -eq 3 -or -not $matrix) {
        $tail = @($matrixOutput | Select-Object -Last 12) -join "`n"
        Add-Check -Name "matrix" -Ok $false -Detail "harness could not run (exit $matrixExit): $tail" -Severity "block"
    } else {
        $summary = $matrix.summary
        $matrixPassed = ($matrixExit -eq 0 -and $summary.failed_checks -eq 0)
        $failedText = (@($matrix.failed_checks) | ForEach-Object {
                if ($_ -is [string]) { $_ } else { "$($_.name): $($_.detail)" }
            }) -join "; "
        Add-Check -Name "matrix" -Ok $matrixPassed `
            -Detail "$($summary.passed_checks) passed, $($summary.failed_checks) failed, $($summary.scenarios) scenarios; $(if ($failedText) { $failedText } else { 'matrix.json' })" `
            -Severity $(if ($matrixPassed) { "info" } else { "code" })

        $missing = @($summary.missing_required_flags)
        Add-Check -Name "required flags" -Ok ($missing.Count -eq 0) `
            -Detail $(if ($missing.Count -eq 0) { "all required flags present" } else { "missing: $($missing -join ', ') (crates/stet-engine/src/hardware.rs)" })

        $buildOk = ($matrix.version.build -eq $tagNumber) -and ($matrix.version.parsed -eq $true)
        Add-Check -Name "binary build matches tag" -Ok $buildOk `
            -Detail "binary build $($matrix.version.build) ($($matrix.version.version)) vs tag $tag"

        $reportedFlags = @($matrix.flags.removed_options)
        Add-Check -Name "required flags not removed by upstream" -Ok ($reportedFlags.Count -eq 0) `
            -Detail $(if ($reportedFlags.Count -eq 0) { "no reviewed flag disappeared; added: $((@($matrix.flags.added_options)) -join ', ')" } else { "removed: $($reportedFlags -join ', ') (crates/stet-engine/src/lib.rs)" }) `
            -Severity $(if ($reportedFlags.Count -eq 0) { "info" } else { "code" })
    }
}

# ---------------------------------------------------------------- urls

$urlsToCheck = @($catalog.ReleaseAssets) + @($catalog.ReleaseTagUrl) +
    @($catalog.Backends | Where-Object { $_.LicenseLabel -match '^MIT' } | ForEach-Object { $_.LicenseReference })
foreach ($url in @($urlsToCheck | Select-Object -Unique)) {
    if (-not $url) { continue }
    $result = Test-StetUrl -Url $url
    Add-Check -Name "url: $url" -Ok $result.Ok -Detail "HTTP $($result.Status)" -Severity $(if ($result.Ok) { "info" } else { "code" })
}

# ---------------------------------------------------------------- verdict

function Get-Verdict {
    param($Checks)
    $failed = @($Checks | Where-Object { -not $_.ok })
    if (@($failed | Where-Object severity -eq "block").Count -gt 0) { return "BLOCKED" }
    if (@($failed | Where-Object severity -eq "code").Count -gt 0) { return "CODE_CHANGE_REQUIRED" }
    if (@($failed | Where-Object severity -eq "update").Count -gt 0) { return "UPDATE_AVAILABLE" }
    return "CURRENT"
}

$pinIsLatest = ($oldPin -eq $latestDesignated)
Add-Check -Name "pin is latest designated build" -Ok $pinIsLatest `
    -Detail "catalog $oldPin vs upstream $latestDesignated" -Severity "update"
Add-Check -Name "target is latest designated build" -Ok ($tag -eq $latestDesignated) `
    -Detail "verified $tag vs latest $latestDesignated" -Severity "update"

$preUpdateVerdict = Get-Verdict -Checks $script:checks
$failed = @($script:checks | Where-Object { -not $_.ok })
$reason = if ($failed.Count -eq 0) {
    "every reviewed control holds for $tag"
} else {
    (@($failed | ForEach-Object { $_.name }) | Select-Object -Unique) -join "; "
}

$changed = [System.Collections.Generic.List[string]]::new()
$updateReport = $null
$postUpdateVerdict = $null
$preUpdateCheckCount = $script:checks.Count

# ---------------------------------------------------------------- update

if ($UpdateCatalog) {
    $buildLabel = Get-BuildLabelFor -Explicit $BuildLabel -MatrixReport $matrix -TargetTag $tag
    $commit = [string]$release.target_commitish
    if ($commit -notmatch '^[0-9a-f]{9,40}$' -and $matrix) { $commit = [string]$matrix.version.commit }
    $commitPrefix = if ($commit -match '^[0-9a-f]{9,40}$') { $commit.Substring(0, 9) } else { $null }

    $refusals = [System.Collections.Generic.List[string]]::new()
    if ($preUpdateVerdict -eq "BLOCKED") { $refusals.Add("verification is blocked; nothing was written") }
    if (-not $matrixPassed) { $refusals.Add("-UpdateCatalog requires a passing matrix run") }
    if (-not $buildLabel -or $buildLabel -notmatch '^\d+\.\d+\.\d+-dev\d+$') {
        $refusals.Add("cannot derive the build label; pass -BuildLabel (for example 0.7.0-dev11669)")
    }
    if (-not $commitPrefix) { $refusals.Add("cannot derive the 9-character commit prefix from '$commit'") }
    if ($oldPin -eq $tag) { $refusals.Add("catalog is already pinned to $tag") }
    $pinNumber = if ($oldPin -match '^b(\d+)$') { [int]$Matches[1] } else { 0 }
    if ($tagNumber -lt $pinNumber) { $refusals.Add("target $tag is older than the current pin $oldPin; refusing to downgrade") }

    $needsBounds = @($inventory | Where-Object result -eq "FAIL")
    if ($needsBounds.Count -gt 0 -and -not $AcceptExtractionBounds) {
        foreach ($row in $needsBounds) {
            $refusals.Add("$($row.file) exceeds the extraction policy in downloads.rs (entries $($row.entries)/$($row.limit_entries), max entry $($row.max_entry)/$($row.limit_max_entry), total $($row.total)/$($row.limit_total)); pass -AcceptExtractionBounds to review and widen it")
        }
    }

    if ($refusals.Count -gt 0) {
        foreach ($refusal in $refusals) {
            Add-Check -Name "catalog update refused" -Ok $false -Detail $refusal -Severity "code"
        }
        $preUpdateVerdict = Get-Verdict -Checks $script:checks
        if (@($refusals | Where-Object { $_ -match 'blocked' }).Count -gt 0) { $preUpdateVerdict = "BLOCKED" }
        $updateReport = [pscustomobject]@{ applied = $false; refusals = $refusals; changed = @() }
    } else {
        $idMap = @{
            Cpu           = "llama-$tag-cpu-x64"
            Cuda12Backend = "llama-$tag-cuda-12.4-x64"
            Cuda12Runtime = "cudart-$tag-cuda-12.4-x64"
        }
        $text = [IO.File]::ReadAllText((Resolve-Path -LiteralPath $CatalogPath))
        $startMarker = 'pub const BACKEND_CPU_ID'
        $endMarker = '/// Exact-ID lookup. No trimming'
        $start = $text.IndexOf($startMarker)
        $end = $text.IndexOf($endMarker, $start)
        if ($start -lt 0 -or $end -lt 0) { throw "cannot locate the reviewed BACKENDS block in $CatalogPath" }

        $prefixText = $text.Substring(0, $start)
        $suffixText = $text.Substring($end)
        $region = $text.Substring($start, $end - $start)
        $region = $region.Replace($oldPin, $tag)
        $region = $region.Replace('hash-verified ' + $oldPin, 'hash-verified ' + $tag)

        $byRole = @{
            Cpu           = @($verified | Where-Object Role -eq "Cpu")[0]
            Cuda12Backend = @($verified | Where-Object Role -eq "Cuda12Backend")[0]
            Cuda12Runtime = @($verified | Where-Object Role -eq "Cuda12Runtime")[0]
        }
        $blockPattern = '(?s)BackendArtifact \{(?<body>.*?)\n    \},'
        $region = [regex]::Replace($region, $blockPattern, {
                param($match)
                $body = $match.Groups['body'].Value
                $role = $null
                if ($body -match 'id:\s*BACKEND_CPU_ID') { $role = "Cpu" }
                elseif ($body -match 'id:\s*BACKEND_CUDA12_ID') { $role = "Cuda12Backend" }
                elseif ($body -match 'id:\s*BACKEND_CUDART12_ID') { $role = "Cuda12Runtime" }
                if (-not $role) { return $match.Value }

                $asset = $byRole[$role]
                $body = Set-RustField -Body $body -Field "source_revision" -Literal "`"$tag`""
                $body = Set-RustField -Body $body -Field "source_commit_prefix" -Literal "`"$commitPrefix`""
                $body = Set-RustField -Body $body -Field "build_label" -Literal "`"$buildLabel`""
                $body = Set-RustField -Body $body -Field "file_name" -Literal "`"$($asset.Name)`""
                $body = Set-RustField -Body $body -Field "source_url" -Literal "`"https://github.com/ggml-org/llama.cpp/releases/download/$tag/$($asset.Name)`""
                $body = Set-RustField -Body $body -Field "expected_bytes" -Literal (Format-RustInt $asset.Bytes)
                $body = Set-RustField -Body $body -Field "expected_sha256" -Literal "`"$($asset.Sha256)`""
                return "BackendArtifact {" + $body + "`n    },"
            })

        $candidateText = $prefixText + $region + $suffixText
        $candidatePath = Join-Path $runDirectory "artifact_catalog.candidate.rs"
        [IO.File]::WriteAllText($candidatePath, $candidateText, [Text.UTF8Encoding]::new($false))

        $validation = [System.Collections.Generic.List[string]]::new()
        $candidate = $null
        try {
            $candidate = Get-StetCatalog -Path $candidatePath
        } catch {
            $validation.Add("candidate does not parse: $($_.Exception.Message)")
        }
        if ($candidate) {
            if ($candidate.Pin -ne $tag) { $validation.Add("pin is $($candidate.Pin), expected $tag") }
            foreach ($role in $roles) {
                $artifact = Get-RoleArtifact -Catalog $candidate -Role $role
                $asset = $byRole[$role]
                if ($artifact.Id -ne $idMap[$role]) { $validation.Add("$role id is $($artifact.Id)") }
                if ($artifact.FileName -ne $asset.Name) { $validation.Add("$role file_name is $($artifact.FileName)") }
                if ($artifact.ExpectedBytes -ne $asset.Bytes) { $validation.Add("$role bytes are $($artifact.ExpectedBytes)") }
                if ($artifact.ExpectedSha256 -ne $asset.Sha256) { $validation.Add("$role hash is $($artifact.ExpectedSha256)") }
                if ($artifact.BuildLabel -ne $buildLabel) { $validation.Add("$role build_label is $($artifact.BuildLabel)") }
                if ($artifact.SourceCommitPrefix -ne $commitPrefix) { $validation.Add("$role commit prefix is $($artifact.SourceCommitPrefix)") }
            }
            if ($prefixText -ne $text.Substring(0, $start)) { $validation.Add("model section changed unexpectedly") }
            if ($suffixText -ne $text.Substring($end)) { $validation.Add("lookup section changed unexpectedly") }
        }

        if ($validation.Count -gt 0) {
            foreach ($message in $validation) {
                Add-Check -Name "catalog candidate" -Ok $false -Detail "$message (candidate kept at $candidatePath)" -Severity "code"
            }
            $preUpdateVerdict = Get-Verdict -Checks $script:checks
            $updateReport = [pscustomobject]@{ applied = $false; refusals = $validation; changed = @(); candidate = $candidatePath }
        } else {
            [IO.File]::WriteAllText($CatalogPath, $candidateText, [Text.UTF8Encoding]::new($false))
            $changed.Add($CatalogPath)
            Add-Check -Name "catalog updated" -Ok $true `
                -Detail "$oldPin -> $tag, label $buildLabel, commit $commitPrefix" -Severity "info"

            $policyChanged = $false
            if ($AcceptExtractionBounds) {
                $downloadsText = [IO.File]::ReadAllText((Resolve-Path -LiteralPath $DownloadsSource))
                $downloadsOld = $downloadsText
                foreach ($role in $roles) {
                    $row = @($inventory | Where-Object role -eq $role)[0]
                    $kind = $role
                    $downloadsText = [regex]::Replace(
                        $downloadsText,
                        "(BackendKind::$kind\s*=>\s*\()\d+,\s*[\d_]+,\s*[\d_]+(\))",
                        "`${1}$($row.entries), $(Format-RustInt $row.max_entry), $(Format-RustInt $row.total)`${2}"
                    )
                    $testPattern = "(extraction_policy\(BackendKind::$kind\).*?max_entries:\s*)\d+(,\s*max_entry_bytes:\s*)[\d_]+(,\s*max_total_bytes:\s*)[\d_]+"
                    $downloadsText = [regex]::Replace(
                        $downloadsText,
                        $testPattern,
                        "`${1}$($row.entries)`${2}$(Format-RustInt $row.max_entry)`${3}$(Format-RustInt $row.total)",
                        [Text.RegularExpressions.RegexOptions]::Singleline
                    )
                }
                $downloadsText = $downloadsText.Replace("hash-verified $oldPin ZIP inventory", "hash-verified $tag ZIP inventory")
                $downloadsText = $downloadsText.Replace("hash-verified $oldPin", "hash-verified $tag")
                if ($downloadsText -ne $downloadsOld) {
                    $downloadsCandidate = Join-Path $runDirectory "downloads.candidate.rs"
                    [IO.File]::WriteAllText($downloadsCandidate, $downloadsText, [Text.UTF8Encoding]::new($false))
                    $parsed = $null
                    $parseError = ""
                    try {
                        $parsed = Get-StetExtractionPolicy -DownloadsSource $downloadsCandidate
                    } catch {
                        $parseError = $_.Exception.Message
                    }
                    $mismatches = @()
                    if (-not $parsed) {
                        $mismatches += "candidate does not parse: $parseError"
                    } else {
                        foreach ($role in $roles) {
                            $row = @($inventory | Where-Object role -eq $role)[0]
                            if ($parsed[$role].Entries -ne $row.entries -or
                                $parsed[$role].MaxEntry -ne $row.max_entry -or
                                $parsed[$role].Total -ne $row.total) {
                                $mismatches += "$role policy is $($parsed[$role].Entries)/$($parsed[$role].MaxEntry)/$($parsed[$role].Total), expected $($row.entries)/$($row.max_entry)/$($row.total)"
                            }
                        }
                    }
                    if ($mismatches.Count -gt 0) {
                        foreach ($message in $mismatches) {
                            Add-Check -Name "extraction policy candidate" -Ok $false -Detail "$message (candidate kept at $downloadsCandidate)" -Severity "code"
                        }
                    } else {
                        [IO.File]::WriteAllText($DownloadsSource, $downloadsText, [Text.UTF8Encoding]::new($false))
                        $changed.Add($DownloadsSource)
                        $policyChanged = $true
                        Add-Check -Name "extraction policy updated" -Ok $true `
                            -Detail "reviewed inventory limits replaced with the measured $tag values" -Severity "info"
                    }
                }
            }

            $updateReport = [pscustomobject]@{
                applied = $true; refusals = @(); changed = @($changed)
                build_label = $buildLabel; commit_prefix = $commitPrefix
                id_map = $idMap; policy_changed = $policyChanged
            }
        }
    }

    if ($updateReport -and $updateReport.applied) {
        # Confirm the edited catalog with the download-free checker in a child process.
        $checkScript = Join-Path $PSScriptRoot "check-backend-release.ps1"
        $checkOutput = & pwsh -NoProfile -File $checkScript -Channel $Channel -NoReport 2>&1
        $checkExit = $LASTEXITCODE
        if ($checkOutput) {
            $checkOutput | Set-Content -LiteralPath (Join-Path $runDirectory "post-update-check.log") -Encoding utf8
        } else {
            "no output" | Set-Content -LiteralPath (Join-Path $runDirectory "post-update-check.log") -Encoding utf8
        }
        $postUpdateVerdict = switch ($checkExit) {
            0 { "CURRENT" } 1 { "UPDATE_AVAILABLE" } 2 { "CODE_CHANGE_REQUIRED" } default { "BLOCKED" }
        }
        Add-Check -Name "post-update fast check" -Ok ($checkExit -eq 0) `
            -Detail "exit $checkExit ($postUpdateVerdict)" -Severity $(if ($checkExit -eq 0) { "info" } else { "code" })
    }
}

# ---------------------------------------------------------------- report

$finalVerdict = if ($postUpdateVerdict) {
    $postFailures = @($script:checks | Select-Object -Skip $preUpdateCheckCount | Where-Object { -not $_.ok })
    if (@($postFailures | Where-Object severity -eq "block").Count -gt 0) {
        "BLOCKED"
    } elseif ($postFailures.Count -gt 0) {
        "CODE_CHANGE_REQUIRED"
    } else {
        $postUpdateVerdict
    }
} else {
    $preUpdateVerdict
}
$finalReason = if ($postUpdateVerdict -and $postUpdateVerdict -eq "CURRENT") {
    "catalog now matches $tag and the post-update fast check passed"
} else {
    $reason
}
$failed = @($script:checks | Where-Object { -not $_.ok })
if (-not $postUpdateVerdict -and $failed.Count -gt 0) {
    $finalReason = (@($failed | ForEach-Object { $_.name }) | Select-Object -Unique) -join "; "
}

$assetRows = @()
foreach ($asset in $verified) {
    $artifact = Get-RoleArtifact -Catalog $catalog -Role $asset.Role
    $state = if ($oldPin -eq $tag) {
        if ($artifact.ExpectedBytes -eq $asset.Bytes -and $artifact.ExpectedSha256 -eq $asset.Sha256) { "matches pin" }
        else { "MISMATCH" }
    } else {
        "$($artifact.ExpectedBytes) reviewed at $oldPin"
    }
    $assetRows += [pscustomobject]@{
        role = $asset.Role; name = $asset.Name; bytes = $asset.Bytes; sha256 = $asset.Sha256
        github_digest = $asset.GithubDigest; catalog_state = $state; path = $asset.Path
    }
}

$matrixSummary = $null
$flagSummary = $null
if ($matrix) {
    $scenarioRows = @($matrix.scenarios | ForEach-Object {
            [pscustomobject]@{
                name = $_.name; result = if ($_.ok) { "PASS" } else { "FAIL" }
                checks = @($_.checks).Count
                failed = @($_.checks | Where-Object { -not $_.ok }).Count
            }
        })
    $matrixSummary = [pscustomobject]@{
        report = $matrixPath
        scenarios = $matrix.summary.scenarios
        passed_checks = $matrix.summary.passed_checks
        failed_checks = $matrix.summary.failed_checks
        cuda_status = $matrix.summary.cuda.status
        cuda_device = $matrix.summary.cuda.device
        version = $matrix.version.version
        build = $matrix.version.build
        commit = $matrix.version.commit
        detail = $scenarioRows
        failed = @($matrix.failed_checks)
    }
    $flagSummary = [pscustomobject]@{
        present = $matrix.flags.option_count
        missing = @($matrix.summary.missing_required_flags)
        baseline_pin = $baselinePin
        added = @($matrix.flags.added_options)
        removed = @($matrix.flags.removed_options)
        stored_not_emitted = @($matrix.flags.stored_not_emitted | ForEach-Object { $_.flag })
    }
}

$next = [System.Collections.Generic.List[string]]::new()
if ($finalVerdict -eq "CODE_CHANGE_REQUIRED") {
    $next.Add("Read every failed check above; each names the exact file that must change.")
}
if ($UpdateCatalog -and -not $updateReport.applied) {
    $next.Add("Resolve each refusal, then re-run with -UpdateCatalog -AcceptExtractionBounds.")
}
if ($updateReport -and $updateReport.applied) {
    $next.Add("Run: cargo test -p stet-desktop -p stet-engine (with CARGO_TARGET_DIR under .runtime/scratch).")
    $next.Add("Review the fixture IDs in web/dev-mock.js, web/tests/actions.test.mjs, tests/artifact_catalog.rs and tools/release/publish-build.ps1.")
}
if ($finalVerdict -eq "UPDATE_AVAILABLE") {
    $next.Add("Review the new build, then re-run with -UpdateCatalog -AcceptExtractionBounds to move the pin.")
}
if ($finalVerdict -eq "CURRENT") {
    $next.Add("No action required; keep this pin until the fast check reports a newer designated build.")
}
$next.Add("Reports are regenerated under .runtime/backend-verify; nothing is staged or committed.")

$report = [pscustomobject]@{
    schema = "stet.backend.verify.v1"
    tool = "verify-backend-release"
    generated_utc = (Get-Date).ToUniversalTime().ToString("o")
    channel = $Channel
    tag = $tag
    catalog_pin = $oldPin
    baseline_pin = $baselinePin
    release = [pscustomobject]@{
        version_tag = $channelInfo.VersionTag
        tag = $tag
        commit = [string]$release.target_commitish
        published_at = [string]$release.published_at
        url = [string]$release.html_url
    }
    assets = $assetRows
    extraction = $inventory
    matrix = $matrixSummary
    flags = $flagSummary
    checks = $script:checks
    verdict = $finalVerdict
    pre_update_verdict = $preUpdateVerdict
    reason = $finalReason
    update = $updateReport
    changed = @($changed)
    next = @($next)
    report_paths = [pscustomobject]@{
        json = (Join-Path $runDirectory "verify.json")
        markdown = (Join-Path $runDirectory "verify.md")
    }
}

Save-StetJson -Value $report -Path (Join-Path $runDirectory "verify.json")
Write-VerifyMarkdown -Report $report -Path (Join-Path $runDirectory "verify.md")

if (-not $Quiet) {
    Write-Host ""
    Write-Host "backend verification: $tag" -ForegroundColor Cyan
    Write-Host "  catalog : $oldPin"
    Write-Host "  report  : $(Join-Path $runDirectory 'verify.md')"
    foreach ($check in $script:checks) {
        $mark = if ($check.ok) { "PASS" } else { "FAIL" }
        $color = if ($check.ok) { "DarkGray" } else { "Red" }
        Write-Host ("  [{0}] {1}" -f $mark, $check.name) -ForegroundColor $color
        if (-not $check.ok) { Write-Host ("         {0}" -f $check.detail) -ForegroundColor Red }
    }
}

Write-StetVerdict -Verdict $finalVerdict -Reason $finalReason
exit (Get-StetVerdictExitCode $finalVerdict)
