# capture-views.ps1 - launch the app once per contracted view, capture each, stop it.
#
#   .\capture-views.ps1                                   # every contract view
#   .\capture-views.ps1 -Views review,history,settings.writing
#   .\capture-views.ps1 -Tag baseline -Views review        # pre-change baseline
#   .\capture-views.ps1 -DataRoot .runtime/verify/data/seeded
#
# Each view is a separate launch driven by the section-15 verification contract
# (STET_VERIFY_VIEW); no input is injected and only the pid this script launched
# is stopped. A view whose launch or capture fails is recorded as failed and the
# remaining views still run. Writes manifest.json with every image hash.
# Exit code 0 only when every requested view produced an image.

[CmdletBinding()]
param(
    [string[]]$Views = @(
        'review',
        'history',
        'settings',
        'settings.general',
        'settings.shortcuts',
        'settings.writing',
        'settings.models',
        'settings.chat',
        'settings.about',
        'chat',
        'about',
        'welcome'
    ),
    [string]$DataRoot = '.runtime/verify/data/seeded',
    [string]$OutDir = '.runtime/verify/views',
    [string]$Tag,
    [switch]$SkipBuild,
    [int]$TimeoutSec = 60,
    [int]$SettleMs = 1200,
    # Merge into an existing manifest.json instead of replacing it, so several
    # runs (for example a seeded-welcome run) build one honest inventory.
    [switch]$AppendManifest,
    # Require the settings document to exist under the requested data root after
    # launch (the section-15 override proof). On by default in this harness; a
    # build that ignored STET_DATA_ROOT would otherwise capture another profile.
    [switch]$NoDataRootProof
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\window.ps1"

Assert-InteractiveDesktop
# PowerShell's -File argument binding passes "-Views a,b" as one string; accept
# both that and a real array so the documented command lines work as written.
if ($Views.Count -eq 1 -and $Views[0].Contains(',')) {
    $Views = @($Views[0].Split(',') | ForEach-Object { $_.Trim() } | Where-Object { $_ })
}
if ($Views.Count -eq 0) { throw 'No views requested.' }
$outPath = Resolve-VerifyPath $OutDir
New-Item -ItemType Directory -Force -Path $outPath | Out-Null
$launchFile = Join-Path $outPath '.launch.json'
$skip = [bool]$SkipBuild
$results = @()
$allOk = $true

foreach ($view in $Views) {
    if ($view -notmatch '^[A-Za-z0-9._-]+$') {
        throw "View name '$view' is not a simple identifier; refusing to build an output path from it."
    }
    $name = if ([string]::IsNullOrWhiteSpace($Tag)) { $view } else { "$Tag-$view" }
    Write-Host "[capture] view=$view name=$name"
    $result = [ordered]@{
        view             = $view
        view_requested   = $view
        view_observed    = $null
        data_root        = $null
        data_root_proven = $null
        exe_sha256       = $null
        capture_size     = 'frozen'
        frozen_size_capture = $true
        name             = $name
        status      = 'failed'
        png         = $null
        bytes       = $null
        sha256      = $null
        width       = $null
        height      = $null
        title       = $null
        pid         = $null
        error       = $null
        captured_at = $null
    }
    $processId = $null
    try {
        & "$PSScriptRoot\launch.ps1" -DataRoot $DataRoot -View $view -TimeoutSec $TimeoutSec -SettleMs $SettleMs -OutFile $launchFile -SkipBuild:$skip -RequireDataRoot:(-not $NoDataRootProof)
        $launched = Get-Content -LiteralPath $launchFile -Raw | ConvertFrom-Json
        $processId = [int]$launched.pid
        $result.pid = $processId
        $result.data_root = $launched.data_root
        $result.data_root_proven = $launched.data_root_proven
        $result.exe_sha256 = $launched.exe_sha256
        $result.width = $launched.width
        $result.height = $launched.height
        $result.title = $launched.title

        & "$PSScriptRoot\screenshot.ps1" -ProcessId $processId -OutDir $outPath -Name $name -TimeoutSec $TimeoutSec
        $shot = Get-Content -LiteralPath (Join-Path $outPath ("$name.json")) -Raw | ConvertFrom-Json
        $result.status = 'captured'
        $result.png = $shot.png
        $result.bytes = $shot.bytes
        $result.sha256 = $shot.sha256
        $result.width = $shot.width
        $result.height = $shot.height
        $result.title = $shot.title
        $result.captured_at = $shot.captured_at
    } catch {
        $result.error = $_.Exception.Message
        $allOk = $false
        Write-Warning "[capture] $view failed: $($_.Exception.Message)"
    } finally {
        # Never leave the app running, and never stop a pid we did not launch.
        if ($null -ne $processId) {
            try {
                [void](Stop-AppByPid -ProcessId $processId)
            } catch {
                Write-Warning ("[capture] could not stop pid {0}: {1}" -f $processId, $_.Exception.Message)
            }
        }
        # Only a successful capture proves the binary was rebuilt from this tree.
        # If the first (building) launch fails we must NOT fall through to
        # -SkipBuild and screenshot the previous release binary as if it were
        # the current source: every later view retries the build and fails loudly.
        if ($result.status -eq 'captured') { $skip = $true }
    }
    $results += [pscustomobject]$result
}

$exePath = Resolve-VerifyPath 'target/release/stet-v2-desktop.exe'
$exeHash = if (Test-Path -LiteralPath $exePath) { (Get-FileHash -LiteralPath $exePath -Algorithm SHA256).Hash.ToLowerInvariant() } else { $null }
$manifestPath = Join-Path $outPath 'manifest.json'
$mergedViews = @($results)
if ($AppendManifest -and (Test-Path -LiteralPath $manifestPath)) {
    $previous = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
    $mergedViews = @($previous.views)
    foreach ($entry in $results) {
        $mergedViews = @($mergedViews | Where-Object { $_.name -ne $entry.name })
        $mergedViews += $entry
    }
}
$mergedViews = @($mergedViews | Sort-Object name)
# One binary per evidence set: the set is only trustworthy when every view was
# captured from the same exe. A rebuild mid-run shows up here as MIXED.
$hashes = @($mergedViews | ForEach-Object { $_.exe_sha256 } | Where-Object { $_ } | Sort-Object -Unique)
$roots = @($mergedViews | ForEach-Object { $_.data_root } | Where-Object { $_ } | Sort-Object -Unique)
$manifest = [pscustomobject]@{
    generated_at = (Get-Date).ToString('o')
    capture_set  = [pscustomobject]@{
        exe_sha256 = if ($hashes.Count -eq 1) { $hashes[0] } else { 'MIXED' }
        exe        = $exePath
        data_roots = $roots
        frozen_client_size = '760x560 client (776x599 outer in the frozen-size captures)'
        capture_size = 'frozen'
    }
    views        = $mergedViews
}
$manifest | ConvertTo-Json -Depth 7 | Set-Content -LiteralPath $manifestPath -Encoding utf8
$results | Format-Table view, status, width, height, bytes -AutoSize | Out-String | Write-Host
Write-Host "[capture] manifest -> $(Join-Path $outPath 'manifest.json')"
if (-not $allOk) { exit 1 }