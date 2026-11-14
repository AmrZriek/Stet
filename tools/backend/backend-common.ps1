# Shared helpers for the Stet llama.cpp backend release pipeline.
#
# Everything here is read-only except the explicit download/extract/report helpers.
# No function deletes a file. Downloads never overwrite an existing path.

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$script:GitHubApi = "https://api.github.com/repos/ggml-org/llama.cpp"
$script:UserAgent = "Stet-backend-pipeline/1"

function Get-GitHubToken {
    foreach ($name in @("GITHUB_TOKEN", "GH_TOKEN")) {
        $value = [Environment]::GetEnvironmentVariable($name)
        if (-not [string]::IsNullOrWhiteSpace($value)) { return $value.Trim() }
    }
    $gh = Get-Command gh -ErrorAction SilentlyContinue
    if ($gh) {
        try {
            $token = (& $gh.Source auth token 2>$null | Out-String).Trim()
            if ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($token)) { return $token }
        } catch {
            # Unauthenticated local environment: keep public requests unauthenticated.
        }
    }
    return $null
}

function Invoke-GitHubJson {
    param([Parameter(Mandatory = $true)][string] $Uri)
    $headers = @{
        "User-Agent" = $script:UserAgent
        "Accept"     = "application/vnd.github+json"
    }
    $token = Get-GitHubToken
    if ($token) { $headers["Authorization"] = "Bearer $token" }
    try {
        return Invoke-RestMethod -Uri $Uri -Headers $headers -TimeoutSec 45
    } catch {
        $status = $null
        if ($_.Exception.Response) { $status = [int]$_.Exception.Response.StatusCode }
        throw "GitHub request failed ($status) for $Uri : $($_.Exception.Message)"
    }
}

function Get-LlamaReleaseByTag {
    param([Parameter(Mandatory = $true)][string] $Tag)
    return Invoke-GitHubJson "$script:GitHubApi/releases/tags/$Tag"
}

function Get-LlamaLatestRelease {
    param([ValidateSet("release", "nightly")][string] $Channel = "release")

    $latest = Invoke-GitHubJson "$script:GitHubApi/releases/latest"
    $versionTag = [string]$latest.tag_name
    $nightlyTag = $null
    $source = $latest

    if ($Channel -eq "nightly") {
        $list = Invoke-GitHubJson "$script:GitHubApi/releases?per_page=40"
        $candidate = $list | Where-Object {
            $_.tag_name -match '^b\d+$' -and @($_.assets).Count -gt 0
        } | Select-Object -First 1
        if (-not $candidate) { throw "No asset-bearing b<number> nightly release was found." }
        $source = $candidate
        $nightlyTag = [string]$candidate.tag_name
    } elseif ($versionTag -match '^b\d+$') {
        # A nightly was marked latest; use it directly.
        $nightlyTag = $versionTag
    } else {
        $pointer = @($latest.assets) | Where-Object { $_.name -eq "nightly-tag.txt" } | Select-Object -First 1
        if (-not $pointer) {
            throw "Latest release $versionTag has neither Windows assets nor nightly-tag.txt."
        }
        $pointerResponse = Invoke-WebRequest -Uri $pointer.browser_download_url -UseBasicParsing -TimeoutSec 45
        $pointerContent = $pointerResponse.Content
        if ($pointerContent -is [byte[]]) {
            $pointerText = [Text.Encoding]::UTF8.GetString($pointerContent).Trim()
        } else {
            $pointerText = ([string]$pointerContent).Trim()
        }
        if ($pointerText -notmatch '^b\d+$') {
            throw "Latest release $versionTag points at an unexpected nightly tag: '$pointerText'."
        }
        $nightlyTag = $pointerText
        $source = Get-LlamaReleaseByTag $nightlyTag
    }

    return [pscustomobject]@{
        Channel        = $Channel
        LatestTag      = [string]$latest.tag_name
        LatestName     = [string]$latest.name
        VersionTag     = $versionTag
        Tag            = [string]$source.tag_name
        NightlyTag     = $nightlyTag
        Commit         = [string]$source.target_commitish
        PublishedAt    = [string]$source.published_at
        HtmlUrl        = [string]$source.html_url
        Assets         = @($source.assets)
        SourceRelease  = $source
        LatestRelease  = $latest
    }
}

function Get-StetCatalog {
    param([Parameter(Mandatory = $true)][string] $Path)

    $text = [IO.File]::ReadAllText((Resolve-Path -LiteralPath $Path))
    $constants = @{}
    foreach ($match in [regex]::Matches($text, '(?m)^\s*(?:pub\s+)?const\s+(?<name>[A-Z0-9_]+)\s*:\s*&str\s*=\s*"(?<value>[^"]*)"\s*;')) {
        $constants[$match.Groups['name'].Value] = $match.Groups['value'].Value
    }

    $start = $text.IndexOf('pub const BACKENDS')
    if ($start -lt 0) { throw "No pub const BACKENDS block in $Path" }
    $end = $text.IndexOf('];', $start)
    if ($end -lt 0) { throw "Unterminated BACKENDS block in $Path" }
    $block = $text.Substring($start, $end - $start)

    $resolve = {
        param([string] $Raw)
        $value = $Raw.Trim()
        if ($value.StartsWith('"') -and $value.EndsWith('"')) { return $value.Trim('"') }
        if ($constants.ContainsKey($value)) { return $constants[$value] }
        return $value
    }

    $field = {
        param([string] $Body, [string] $Name)
        $match = [regex]::Match($Body, "(?m)^\s*$([regex]::Escape($Name)):\s*(?<value>.+?),\s*$")
        if (-not $match.Success) { throw "Missing field $Name in a BackendArtifact block." }
        return $match.Groups['value'].Value.Trim()
    }

    $backends = @()
    foreach ($match in [regex]::Matches($block, '(?s)BackendArtifact\s*\{(?<body>.*?)\n\s*\},')) {
        $body = $match.Groups['body'].Value
        $kindRaw = & $field $body 'backend'
        $requiresRaw = & $field $body 'requires'
        $requires = @([regex]::Matches($requiresRaw, '(?:"(?<s>[^"]+)"|(?<c>[A-Z0-9_]+))') | ForEach-Object {
            if ($_.Groups['s'].Success) { $_.Groups['s'].Value } else { $constants[$_.Groups['c'].Value] }
        })
        $idRaw = & $field $body 'id'
        $backends += [pscustomobject]@{
            Id                 = (& $resolve $idRaw)
            Backend            = ($kindRaw -replace '^BackendKind::', '')
            SourceRevision     = (& $resolve (& $field $body 'source_revision'))
            SourceCommitPrefix = (& $resolve (& $field $body 'source_commit_prefix'))
            BuildLabel         = (& $resolve (& $field $body 'build_label'))
            FileName           = (& $resolve (& $field $body 'file_name'))
            SourceUrl          = (& $resolve (& $field $body 'source_url'))
            ExpectedBytes      = [uint64](((& $resolve (& $field $body 'expected_bytes')) -replace '_', ''))
            ExpectedSha256     = (& $resolve (& $field $body 'expected_sha256')).ToLowerInvariant()
            LicenseLabel       = (& $resolve (& $field $body 'license_label'))
            LicenseReference   = (& $resolve (& $field $body 'license_reference'))
            Requires           = $requires
        }
    }

    if ($backends.Count -ne 3) { throw "Expected 3 backend artifacts, parsed $($backends.Count)." }
    $pins = @($backends | ForEach-Object { $_.SourceRevision } | Select-Object -Unique)
    if ($pins.Count -ne 1) { throw "Backend artifacts do not share one source revision: $($pins -join ', ')" }

    return [pscustomobject]@{
        Path            = (Resolve-Path -LiteralPath $Path).Path
        Text            = $text
        Constants       = $constants
        Backends        = $backends
        Pin             = $pins[0]
        LicenseUrl      = $constants['LLAMA_LICENSE']
        ReleaseAssets   = $constants['LLAMA_RELEASE_ASSETS']
        ReleaseTagUrl   = $constants['LLAMA_RELEASE_TAG']
    }
}

function Get-RoleForBackend {
    param([Parameter(Mandatory = $true)][string] $Backend)
    switch ($Backend) {
        "Cpu"             { return "Cpu" }
        "Cuda12Backend"   { return "Cuda12Backend" }
        "Cuda12Runtime"   { return "Cuda12Runtime" }
        default           { throw "Unknown backend kind: $Backend" }
    }
}

function Get-StetExpectedAssetName {
    param(
        [Parameter(Mandatory = $true)][string] $Role,
        [Parameter(Mandatory = $true)][string] $Tag
    )
    switch ($Role) {
        "Cpu"           { return "llama-$Tag-bin-win-cpu-x64.zip" }
        "Cuda12Backend" { return "llama-$Tag-bin-win-cuda-12.4-x64.zip" }
        "Cuda12Runtime" { return "cudart-llama-bin-win-cuda-12.4-x64.zip" }
        default         { throw "Unknown asset role: $Role" }
    }
}

function Get-StetAssetPattern {
    param([Parameter(Mandatory = $true)][string] $Role)
    switch ($Role) {
        "Cpu"           { return '^llama-b\d+-bin-win-cpu-x64\.zip$' }
        "Cuda12Backend" { return '^llama-b\d+-bin-win-cuda-12\.4-x64\.zip$' }
        "Cuda12Runtime" { return '^cudart-llama-bin-win-cuda-12\.4-x64\.zip$' }
        default         { throw "Unknown asset role: $Role" }
    }
}

function Find-StetReleaseAsset {
    param(
        [Parameter(Mandatory = $true)] $Assets,
        [Parameter(Mandatory = $true)][string] $Role,
        [Parameter(Mandatory = $true)][string] $Tag
    )
    $expected = Get-StetExpectedAssetName -Role $Role -Tag $Tag
    $exact = @($Assets) | Where-Object { $_.name -eq $expected } | Select-Object -First 1
    if ($exact) { return $exact }
    $pattern = Get-StetAssetPattern -Role $Role
    return @($Assets) | Where-Object { $_.name -match $pattern } | Select-Object -First 1
}

function Get-StetSha256 {
    param([Parameter(Mandatory = $true)][string] $Path)
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Format-RustInt {
    param([Parameter(Mandatory = $true)][uint64] $Value)
    return [regex]::Replace($Value.ToString(), '\B(?=(\d{3})+(?!\d))', '_')
}

function New-StetRunDirectory {
    param([string] $Root = ".runtime/backend-verify")
    $stamp = Get-Date -Format "yyyyMMdd-HHmmss"
    $directory = Join-Path $Root $stamp
    if (Test-Path -LiteralPath $directory) {
        $directory = Join-Path $Root ("{0}-{1}" -f $stamp, [guid]::NewGuid().ToString("N").Substring(0, 6))
    }
    New-Item -ItemType Directory -Path $directory -Force | Out-Null
    return (Resolve-Path -LiteralPath $directory).Path
}

function New-StetFreshDirectory {
    param([Parameter(Mandatory = $true)][string] $Parent, [Parameter(Mandatory = $true)][string] $Stem)
    $candidate = Join-Path $Parent $Stem
    if (Test-Path -LiteralPath $candidate) {
        $candidate = Join-Path $Parent ("{0}-{1}" -f $Stem, [guid]::NewGuid().ToString("N").Substring(0, 8))
    }
    New-Item -ItemType Directory -Path $candidate -Force | Out-Null
    return (Resolve-Path -LiteralPath $candidate).Path
}

function Save-StetJson {
    param(
        [Parameter(Mandatory = $true)] $Value,
        [Parameter(Mandatory = $true)][string] $Path
    )
    $json = $Value | ConvertTo-Json -Depth 32
    [IO.File]::WriteAllText($Path, $json + "`n", [Text.UTF8Encoding]::new($false))
}

function Get-StetHttpStatus {
    param([Parameter(Mandatory = $true)][string] $Url)
    $output = & curl.exe -sS -L -I --max-time 30 -o NUL -w "%{http_code}" $Url 2>$null
    $code = ($output | Select-Object -Last 1)
    if ($LASTEXITCODE -ne 0 -or -not $code -or $code -eq "000") {
        $output = & curl.exe -sS -L --max-time 30 --range 0-0 -o NUL -w "%{http_code}" $Url 2>$null
        $code = ($output | Select-Object -Last 1)
    }
    if ($LASTEXITCODE -ne 0 -or -not $code) { return 0 }
    return [int]$code
}

function Test-StetUrl {
    param([Parameter(Mandatory = $true)][string] $Url)
    $status = Get-StetHttpStatus $Url
    return [pscustomobject]@{
        Url    = $Url
        Status = $status
        Ok     = ($status -ge 200 -and $status -lt 400)
    }
}

function Receive-StetAsset {
    param(
        [Parameter(Mandatory = $true)] $Asset,
        [Parameter(Mandatory = $true)][string] $Directory
    )
    New-Item -ItemType Directory -Path $Directory -Force | Out-Null
    $path = Join-Path $Directory $Asset.name
    if (Test-Path -LiteralPath $path) {
        return [pscustomobject]@{ Path = $path; Downloaded = $false }
    }
    $part = Join-Path $Directory ("{0}.part-{1}" -f $Asset.name, [guid]::NewGuid().ToString("N").Substring(0, 8))
    $url = [string]$Asset.browser_download_url
    & curl.exe --fail --location --retry 3 --no-progress-meter -o $part $url
    if ($LASTEXITCODE -ne 0) {
        throw "Download failed ($LASTEXITCODE) for $($Asset.name); partial file kept at $part"
    }
    if (Test-Path -LiteralPath $path) {
        throw "Refusing to overwrite existing download: $path (new bytes kept at $part)"
    }
    Move-Item -LiteralPath $part -Destination $path
    return [pscustomobject]@{ Path = $path; Downloaded = $true }
}

function Expand-StetZip {
    param(
        [Parameter(Mandatory = $true)][string] $Zip,
        [Parameter(Mandatory = $true)][string] $Parent,
        [Parameter(Mandatory = $true)][string] $Stem
    )
    $destination = New-StetFreshDirectory -Parent $Parent -Stem $Stem
    Expand-Archive -LiteralPath $Zip -DestinationPath $destination -Force
    return $destination
}

function Get-StetZipInventory {
    param([Parameter(Mandatory = $true)][string] $Zip)
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $archive = [IO.Compression.ZipFile]::OpenRead((Resolve-Path -LiteralPath $Zip))
    try {
        $entries = @($archive.Entries | ForEach-Object { [pscustomobject]@{ Name = $_.FullName; Length = [uint64]$_.Length } })
        $maxEntry = [uint64]0
        $total = [uint64]0
        foreach ($entry in $entries) {
            if ($entry.Length -gt $maxEntry) { $maxEntry = $entry.Length }
            $total += $entry.Length
        }
        return [pscustomobject]@{
            Entries  = [int]$entries.Count
            MaxEntry = $maxEntry
            Total    = $total
            Names    = @($entries | ForEach-Object { $_.Name })
        }
    } finally {
        $archive.Dispose()
    }
}

function Get-StetExtractionPolicy {
    param([Parameter(Mandatory = $true)][string] $DownloadsSource)
    $text = [IO.File]::ReadAllText((Resolve-Path -LiteralPath $DownloadsSource))
    $result = @{}
    foreach ($kind in @("Cpu", "Cuda12Backend", "Cuda12Runtime")) {
        $match = [regex]::Match(
            $text,
            "BackendKind::$kind\s*=>\s*\((?<entries>\d+),\s*(?<entry>[\d_]+),\s*(?<total>[\d_]+)\)"
        )
        if (-not $match.Success) { throw "Cannot parse extraction policy for $kind in $DownloadsSource" }
        $result[$kind] = [pscustomobject]@{
            Entries  = [int]$match.Groups['entries'].Value
            MaxEntry = [uint64](($match.Groups['entry'].Value) -replace '_', '')
            Total    = [uint64](($match.Groups['total'].Value) -replace '_', '')
        }
    }
    return $result
}

function Get-StetVerdictExitCode {
    param([Parameter(Mandatory = $true)][string] $Verdict)
    switch ($Verdict) {
        "CURRENT"             { return 0 }
        "UPDATE_AVAILABLE"    { return 1 }
        "CODE_CHANGE_REQUIRED" { return 2 }
        "BLOCKED"             { return 3 }
        default                { return 3 }
    }
}

function Write-StetVerdict {
    param(
        [Parameter(Mandatory = $true)][string] $Verdict,
        [Parameter(Mandatory = $true)][string] $Reason
    )
    Write-Host ""
    Write-Host "================================================================"
    Write-Host " VERDICT: $Verdict"
    Write-Host " $Reason"
    Write-Host "================================================================"
}
