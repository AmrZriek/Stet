#Requires -Version 7.0
<#
.SYNOPSIS
    Fast, download-free check of the pinned llama.cpp backend against upstream.

.DESCRIPTION
    Resolves the newest release for the chosen channel (a versioned release such as
    v0.7.0 delegates to the nightly tag in its nightly-tag.txt), then audits the
    reviewed catalog in crates/stet-desktop/src/artifact_catalog.rs:

      * three backend artifacts, one shared pin, exact reviewed IDs and URLs
      * asset names still follow llama-<tag>-bin-win-<cpu|cuda-12.4>-x64.zip
      * CUDA backend still requires the separate CUDA 12 runtime artifact
      * GitHub's published SHA-256 digest still matches the reviewed hash
      * every catalog URL answers, and the pinned release still exists

    No artifact is downloaded and nothing is written outside the report directory.
    A catalog change is never applied here; -UpdateCatalog lives in
    verify-backend-release.ps1, which requires matrix evidence.

    Exit codes: 0 CURRENT, 1 UPDATE_AVAILABLE, 2 CODE_CHANGE_REQUIRED, 3 BLOCKED.
#>
[CmdletBinding()]
param(
    [ValidateSet("release", "nightly")]
    [string] $Channel = "release",

    [string] $CatalogPath,
    [string] $DownloadsSource,

    # Where the JSON report is written. Defaults to .runtime/backend-verify/<timestamp>.
    [string] $ReportRoot = ".runtime/backend-verify",

    [switch] $NoReport,
    [switch] $Quiet
)

. (Join-Path $PSScriptRoot "backend-common.ps1")

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "../..")).Path
if (-not $CatalogPath) { $CatalogPath = Join-Path $repoRoot "crates/stet-desktop/src/artifact_catalog.rs" }
if (-not $DownloadsSource) { $DownloadsSource = Join-Path $repoRoot "crates/stet-desktop/src/downloads.rs" }
if (-not [IO.Path]::IsPathRooted($ReportRoot)) { $ReportRoot = Join-Path $repoRoot $ReportRoot }

$script:checks = [System.Collections.Generic.List[object]]::new()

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

function Add-Failures {
    param(
        [Parameter(Mandatory = $true)] $Failures,
        [Parameter(Mandatory = $true)][string] $Name,
        [string] $Severity = "code"
    )
    foreach ($failure in @($Failures)) {
        Add-Check -Name $Name -Ok $false -Detail ([string]$failure) -Severity $Severity
    }
    if (@($Failures).Count -eq 0) {
        Add-Check -Name $Name -Ok $true -Detail "ok"
    }
}

function Get-CatalogPolicyFailures {
    param([Parameter(Mandatory = $true)] $Catalog)

    $failures = [System.Collections.Generic.List[string]]::new()
    $pin = $Catalog.Pin
    $suffix = @{
        Cpu           = "cpu-x64"
        Cuda12Backend = "cuda-12.4-x64"
        Cuda12Runtime = "cuda-12.4-x64"
    }
    $prefix = @{
        Cpu           = "llama"
        Cuda12Backend = "llama"
        Cuda12Runtime = "cudart"
    }

    foreach ($artifact in $Catalog.Backends) {
        $role = Get-RoleForBackend $artifact.Backend
        $expectedId = "$($prefix[$role])-$pin-$($suffix[$role])"
        if ($artifact.Id -ne $expectedId) {
            $failures.Add("artifact id '$($artifact.Id)' should be '$expectedId' (artifact_catalog.rs)")
        }

        $expectedFile = Get-StetExpectedAssetName -Role $role -Tag $pin
        if ($artifact.FileName -ne $expectedFile) {
            $failures.Add("file_name '$($artifact.FileName)' should be '$expectedFile' (artifact_catalog.rs)")
        }

        $expectedUrl = "https://github.com/ggml-org/llama.cpp/releases/download/$pin/$($artifact.FileName)"
        if ($artifact.SourceUrl -ne $expectedUrl) {
            $failures.Add("source_url for $($artifact.Id) is not the exact pinned release URL (artifact_catalog.rs)")
        }

        if ($artifact.ExpectedSha256 -notmatch '^[0-9a-f]{64}$') {
            $failures.Add("expected_sha256 for $($artifact.Id) is not 64 lowercase hex characters")
        }
        if ($artifact.ExpectedBytes -eq 0) {
            $failures.Add("expected_bytes for $($artifact.Id) is zero")
        }
        if ($artifact.SourceCommitPrefix -notmatch '^[0-9a-f]{9}$') {
            $failures.Add("source_commit_prefix for $($artifact.Id) is not a 9-character commit prefix")
        }
        if ($artifact.BuildLabel -notmatch "^[0-9]+\.[0-9]+\.[0-9]+-dev$($pin.Substring(1))$") {
            $failures.Add("build_label '$($artifact.BuildLabel)' does not match '<major>.<minor>.<patch>-dev$($pin.Substring(1))'")
        }

        if ($role -eq "Cuda12Backend") {
            $runtimeId = ($Catalog.Backends | Where-Object { $_.Backend -eq "Cuda12Runtime" }).Id
            if (-not ($artifact.Requires -contains $runtimeId)) {
                $failures.Add("CUDA 12 backend must require the CUDA 12 runtime catalog id")
            }
        } elseif (@($artifact.Requires).Count -ne 0) {
            $failures.Add("$($artifact.Id) must not declare required catalog ids")
        }
    }

    foreach ($artifact in $Catalog.Backends) {
        if ($artifact.LicenseLabel -notmatch '^MIT') { continue }
        $url = $artifact.LicenseReference
        if ($url -notmatch "/$([regex]::Escape($pin))/LICENSE$") {
            $failures.Add("license_reference '$url' does not point at the pinned source revision")
        }
    }

    foreach ($url in @($Catalog.ReleaseAssets, $Catalog.ReleaseTagUrl)) {
        if (-not $url.EndsWith("/$pin")) {
            $failures.Add("release reference '$url' does not end with the pinned tag $pin")
        }
    }

    if (-not $Catalog.Text.Contains('redirect_hosts: GITHUB_HOSTS')) {
        $failures.Add("backend redirect hosts are no longer the reviewed GITHUB_HOSTS constant")
    }
    foreach ($hostName in @("github.com", "release-assets.githubusercontent.com")) {
        if (-not $Catalog.Text.Contains("`"$hostName`"")) {
            $failures.Add("GITHUB_HOSTS no longer contains $hostName")
        }
    }

    $policy = Get-StetExtractionPolicy -DownloadsSource $DownloadsSource
    foreach ($role in @("Cpu", "Cuda12Backend", "Cuda12Runtime")) {
        if ($policy[$role].Entries -le 0 -or $policy[$role].MaxEntry -eq 0 -or $policy[$role].Total -eq 0) {
            $failures.Add("extraction policy for $role is empty in downloads.rs")
        }
        if ($policy[$role].MaxEntry -gt $policy[$role].Total) {
            $failures.Add("extraction policy for $role allows an entry larger than its total in downloads.rs")
        }
    }

    return $failures
}

function Get-AssetDigest {
    param($Asset)
    if (-not $Asset) { return $null }
    if (-not $Asset.PSObject.Properties['digest']) { return $null }
    $digest = [string]$Asset.digest
    if ($digest -match '^sha256:([0-9a-fA-F]{64})$') { return $Matches[1].ToLowerInvariant() }
    return $null
}

# ---------------------------------------------------------------- catalog

$catalog = $null
try {
    $catalog = Get-StetCatalog -Path $CatalogPath
    Add-Check -Name "catalog parses" -Ok $true `
        -Detail "$($catalog.Backends.Count) backends pinned to $($catalog.Pin)"
} catch {
    Add-Check -Name "catalog parses" -Ok $false -Detail $_.Exception.Message -Severity "code"
}

if ($catalog) {
    try {
        $catalogFailures = @(Get-CatalogPolicyFailures -Catalog $catalog)
        Add-Failures -Failures $catalogFailures -Name "catalog policy" -Severity "code"
    } catch {
        Add-Check -Name "catalog policy" -Ok $false -Detail $_.Exception.Message -Severity "code"
    }
}

# ---------------------------------------------------------------- upstream

$latest = $null
try {
    $latest = Get-LlamaLatestRelease -Channel $Channel
    $designation = if ($latest.Tag -ne $latest.VersionTag) {
        "release $($latest.VersionTag) -> nightly $($latest.Tag)"
    } else {
        "release $($latest.Tag)"
    }
    Add-Check -Name "upstream resolves" -Ok $true `
        -Detail "$designation, published $($latest.PublishedAt), commit $($latest.Commit)"
} catch {
    Add-Check -Name "upstream resolves" -Ok $false -Detail $_.Exception.Message -Severity "block"
}

# ---------------------------------------------------------------- compare

$suggested = @()
if ($catalog -and $latest) {
    $pin = $catalog.Pin
    Add-Check -Name "pin is latest designated build" -Ok ($pin -eq $latest.Tag) `
        -Detail "catalog $pin vs upstream $($latest.Tag)" -Severity "update"

    $roles = @("Cpu", "Cuda12Backend", "Cuda12Runtime")
    for ($index = 0; $index -lt $roles.Count; $index++) {
        $role = $roles[$index]
        $artifact = $catalog.Backends[$index]
        $expectedName = Get-StetExpectedAssetName -Role $role -Tag $latest.Tag
        $asset = Find-StetReleaseAsset -Assets $latest.Assets -Role $role -Tag $latest.Tag
        if (-not $asset) {
            Add-Check -Name "asset present: $role" -Ok $false `
                -Detail "no asset matching $expectedName in $($latest.Tag)" -Severity "code"
            continue
        }
        $namingOk = ($asset.name -eq $expectedName)
        Add-Check -Name "asset naming: $role" -Ok $namingOk `
            -Detail $(if ($namingOk) { $asset.name } else { "expected $expectedName, found $($asset.name) (artifact_catalog.rs)" }) `
            -Severity "code"

        $digest = Get-AssetDigest $asset
        $suggestedAsset = [pscustomobject]@{
            role     = $role
            id       = $artifact.Id
            name     = [string]$asset.name
            bytes    = [uint64]$asset.size
            sha256   = $digest
            url      = [string]$asset.browser_download_url
            released = [string]$latest.PublishedAt
        }
        $suggested += $suggestedAsset

        if ($pin -eq $latest.Tag) {
            Add-Check -Name "asset size: $role" -Ok ([uint64]$asset.size -eq $artifact.ExpectedBytes) `
                -Detail "catalog $($artifact.ExpectedBytes) bytes vs GitHub $($asset.size) bytes (artifact_catalog.rs)" `
                -Severity "code"
            if ($digest) {
                Add-Check -Name "asset digest: $role" -Ok ($digest -eq $artifact.ExpectedSha256) `
                    -Detail "catalog $($artifact.ExpectedSha256) vs GitHub $digest (artifact_catalog.rs)" `
                    -Severity "code"
            } else {
                Add-Check -Name "asset digest: $role" -Ok $true `
                    -Detail "GitHub published no digest; verify-backend-release.ps1 must hash the download" -Severity "info"
            }
        }
    }

    if ($pin -eq $latest.Tag) {
        $commitOk = ([string]$latest.Commit).StartsWith($catalog.Backends[0].SourceCommitPrefix)
        Add-Check -Name "commit prefix" -Ok $commitOk `
            -Detail "catalog $($catalog.Backends[0].SourceCommitPrefix) vs upstream $($latest.Commit)" -Severity "code"
    }

    $policy = Get-StetExtractionPolicy -DownloadsSource $DownloadsSource
    foreach ($entry in $suggested) {
        $entry | Add-Member -NotePropertyName reviewed_max_entry -NotePropertyValue $policy[$entry.role].MaxEntry
        $entry | Add-Member -NotePropertyName reviewed_total -NotePropertyValue $policy[$entry.role].Total
    }

    if ($pin -ne $latest.Tag) {
        Add-Check -Name "catalog refresh available" -Ok $true `
            -Detail "run verify-backend-release.ps1 to download, hash and exercise $($latest.Tag)" -Severity "info"
    }
}

# ---------------------------------------------------------------- urls

if ($latest) {
    $urls = [System.Collections.Generic.List[object]]::new()
    if ($catalog) {
        foreach ($artifact in $catalog.Backends) { $urls.Add($artifact.SourceUrl) }
        foreach ($artifact in $catalog.Backends) { $urls.Add($artifact.LicenseReference) }
        $urls.Add($catalog.ReleaseAssets)
        $urls.Add($catalog.ReleaseTagUrl)
    }
    $urls.Add($latest.HtmlUrl)

    foreach ($url in @($urls | Select-Object -Unique)) {
        $result = Test-StetUrl $url
        $severity = if ($catalog -and @($catalog.Backends | Where-Object { $_.SourceUrl -eq $url -or $_.LicenseReference -eq $url }).Count -gt 0) { "code" } else { "block" }
        Add-Check -Name "url: $url" -Ok $result.Ok `
            -Detail "HTTP $($result.Status)" -Severity $severity
    }
}

# ---------------------------------------------------------------- verdict

$failed = @($script:checks | Where-Object { -not $_.ok })
$verdict = "CURRENT"
if (@($failed | Where-Object severity -eq "block").Count -gt 0) {
    $verdict = "BLOCKED"
} elseif (@($failed | Where-Object severity -eq "code").Count -gt 0) {
    $verdict = "CODE_CHANGE_REQUIRED"
} elseif (@($failed | Where-Object severity -eq "update").Count -gt 0) {
    $verdict = "UPDATE_AVAILABLE"
}
$reason = if ($failed.Count -eq 0) {
    "catalog pin matches the latest $Channel build and every reviewed control holds"
} else {
    (@($failed | ForEach-Object { $_.name }) | Select-Object -Unique) -join "; "
}

# ---------------------------------------------------------------- report

$report = [pscustomobject]@{
    tool          = "check-backend-release"
    generated_utc = (Get-Date).ToUniversalTime().ToString("o")
    channel       = $Channel
    catalog       = $catalog.Path
    downloads     = (Resolve-Path -LiteralPath $DownloadsSource).Path
    pin           = if ($catalog) { $catalog.Pin } else { $null }
    latest        = if ($latest) {
        [pscustomobject]@{
            version_tag  = $latest.VersionTag
            designated   = $latest.Tag
            commit       = $latest.Commit
            published_at = $latest.PublishedAt
            url          = $latest.HtmlUrl
        }
    } else { $null }
    assets        = $suggested
    checks        = $script:checks
    verdict       = $verdict
    reason        = $reason
}

$reportPath = $null
if (-not $NoReport) {
    $runDirectory = New-StetRunDirectory -Root $ReportRoot
    $reportPath = Join-Path $runDirectory "check.json"
    Save-StetJson -Value $report -Path $reportPath
    $report | Add-Member -NotePropertyName report -NotePropertyValue $reportPath
}

if (-not $Quiet) {
    Write-Host ""
    Write-Host "backend fast check" -ForegroundColor Cyan
    Write-Host "  catalog : $($report.pin)"
    Write-Host "  upstream: $(if ($latest) { "$($latest.Tag) ($Channel)" } else { 'unresolved' })"
    Write-Host ""
    foreach ($check in $script:checks) {
        $mark = if ($check.ok) { "PASS" } else { "FAIL" }
        $color = if ($check.ok) { "DarkGray" } else { "Red" }
        Write-Host ("  [{0}] {1}" -f $mark, $check.name) -ForegroundColor $color
        if (-not $check.ok) { Write-Host ("         {0}" -f $check.detail) -ForegroundColor Red }
    }
    if ($reportPath) { Write-Host ""; Write-Host "  report  : $reportPath" }
}

Write-StetVerdict -Verdict $verdict -Reason $reason
exit (Get-StetVerdictExitCode $verdict)
