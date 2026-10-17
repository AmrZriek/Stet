# capture-scrolled.ps1 - capture the below-fold part of long views.
#
#   .\capture-scrolled.ps1 -Views settings.writing,settings.models,about -Scrolls 2
#
# For each view: launch with STET_VERIFY_VIEW, scroll the view's content with UIA
# (approved interaction fallback inside the launched window only), capture, stop.
# Images are named "<view>-scrolled.png" and marked automation-assisted in the
# manifest (scroll_increments). If no scrollable element exists the run records a
# failure for that view instead of pretending the content is absent.

[CmdletBinding()]
param(
    [string[]]$Views = @('settings.writing', 'settings.models', 'about'),
    [string]$DataRoot = '.runtime/verify/data/seeded',
    [string]$OutDir = '.runtime/verify/views',
    [int]$Scrolls = 2,
    [switch]$SkipBuild,
    [int]$TimeoutSec = 60,
    [int]$SettleMs = 1200
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\window.ps1"

Assert-InteractiveDesktop
if ($Views.Count -eq 1 -and $Views[0].Contains(',')) {
    $Views = @($Views[0].Split(',') | ForEach-Object { $_.Trim() } | Where-Object { $_ })
}
$outPath = Resolve-VerifyPath $OutDir
New-Item -ItemType Directory -Force -Path $outPath | Out-Null
$launchFile = Join-Path $outPath '.launch-scrolled.json'
$results = @()
$allOk = $true

foreach ($view in $Views) {
    if ($view -notmatch '^[A-Za-z0-9._-]+$') { throw "View name '$view' is not a simple identifier." }
    $name = "$view-scrolled"
    $result = [ordered]@{ view = $view; name = $name; status = 'failed'; png = $null; bytes = $null; sha256 = $null; scroll_increments = $Scrolls; scroll_percent = $null; error = $null }
    $processId = $null
    try {
        & "$PSScriptRoot\launch.ps1" -DataRoot $DataRoot -View $view -TimeoutSec $TimeoutSec -SettleMs $SettleMs -OutFile $launchFile -SkipBuild:$SkipBuild
        $launched = Get-Content -LiteralPath $launchFile -Raw | ConvertFrom-Json
        $processId = [int]$launched.pid
        $scrollOutput = & powershell.exe -NoProfile -File (Join-Path $PSScriptRoot 'scroll.ps1') -ProcessId $processId -Increments $Scrolls
        $scrollExit = $LASTEXITCODE
        $scroll = $null
        if ($scrollOutput) { $scroll = ($scrollOutput | Out-String) | ConvertFrom-Json }
        if ($scrollExit -ne 0 -or -not $scroll.scrolled) {
            throw "content did not scroll (exit $scrollExit): $(($scrollOutput | Out-String).Trim())"
        }
        $result.scroll_percent = $scroll.percent_after
        Start-Sleep -Milliseconds 400
        & "$PSScriptRoot\screenshot.ps1" -ProcessId $processId -OutDir $outPath -Name $name -TimeoutSec $TimeoutSec
        $shot = Get-Content -LiteralPath (Join-Path $outPath ("$name.json")) -Raw | ConvertFrom-Json
        $result.status = 'captured'
        $result.png = $shot.png
        $result.bytes = $shot.bytes
        $result.sha256 = $shot.sha256
    } catch {
        $result.error = $_.Exception.Message
        $allOk = $false
        Write-Warning "[capture-scrolled] $view failed: $($_.Exception.Message)"
    } finally {
        if ($null -ne $processId) {
            try { [void](Stop-AppByPid -ProcessId $processId) } catch { Write-Warning $_.Exception.Message }
        }
        if ($result.status -eq 'captured') { $SkipBuild = [switch]$true }
    }
    $results += [pscustomobject]$result
}

$manifestPath = Join-Path $outPath 'manifest.json'
$base = [pscustomobject]@{ generated_at = (Get-Date).ToString('o'); data_root = (Resolve-VerifyPath $DataRoot); views = @() }
if (Test-Path -LiteralPath $manifestPath) {
    $base = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
}
$merged = @($base.views)
foreach ($entry in $results) {
    $merged = @($merged | Where-Object { $_.name -ne $entry.name })
    $merged += $entry
}
$base.views = @($merged | Sort-Object name)
$base.generated_at = (Get-Date).ToString('o')
$base | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $manifestPath -Encoding utf8
$results | Format-Table view, status, scroll_percent, bytes -AutoSize | Out-String | Write-Host
if (-not $allOk) { exit 1 }
